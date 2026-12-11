//! A linked view's range and its automatic guides (prototype): the owner's sketch (an L of
//! walls in front partly hiding a far room), what the near plane, the far plane and the crop
//! leave out, live updates in the edit's own undo step, what happens to a guide whose face
//! becomes hidden, range drags, the user's curves and offsets, a door's gap, hand-picked
//! guides alongside, a section's default crop, and the cost.

use std::collections::BTreeSet;

use drift_core::{Annotation, AnnotationId, Constraint, LayerId, Path, Wall, WallId};

use super::*;
use crate::tools::{Input, Modifiers, SelectTool, Tool};

const T: f64 = 200.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.width = 970.0;
    ed.prefs.opening.leaf = 900.0;
    ed
}

/// A wall along `pts` (closed: a ring), made by its centreline, one undo step.
fn wall(ed: &mut Editor, pts: &[DVec2], closed: bool) -> WallId {
    ed.doc.begin();
    let ids: Vec<EntityId> = pts.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = ids.len();
    let pairs: Vec<(EntityId, EntityId)> = if closed {
        (0..n).map(|k| (ids[k], ids[(k + 1) % n])).collect()
    } else {
        ids.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let curves: Vec<EntityId> = pairs
        .into_iter()
        .map(|(a, b)| {
            let l = ed.doc.add_line(a, b).unwrap();
            ed.doc.set_style(l, LineKind::Construction);
            l
        })
        .collect();
    let path = ed.doc.add_path(Path { curves, closed }).unwrap();
    let w = ed
        .doc
        .add_wall(Wall::new(path, T, LayerId::DEFAULT))
        .unwrap();
    assert!(ed.commit("Wall"), "{:?}", ed.out.notice);
    w
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> (EntityId, EntityId, EntityId) {
    ed.doc.begin();
    let pa = ed.doc.add_point(a);
    let pb = ed.doc.add_point(b);
    let l = ed.doc.add_line(pa, pb).unwrap();
    assert!(ed.commit("Line"));
    (l, pa, pb)
}

fn circle(ed: &mut Editor, c: DVec2, r: f64) -> EntityId {
    ed.doc.begin();
    let pc = ed.doc.add_point(c);
    let id = ed.doc.add_circle(pc, r).unwrap();
    assert!(ed.commit("Circle"));
    id
}

/// An elevation mark at `at` looking along `angle` degrees.
fn elevation(ed: &mut Editor, at: DVec2, angle: f64) -> AnnotationId {
    ed.doc.begin();
    let id = ed
        .doc
        .add_annotation(Annotation::Elevation {
            at,
            angle,
            label: "1".into(),
            sheet: String::new(),
            view: None,
        })
        .unwrap();
    assert!(ed.commit("Elevation"));
    id
}

/// The frame a mark's view is placed with: the linked drawing 6 m behind the mark (along
/// -look), guides 2 m long.
fn frame_of(ed: &Editor, mark: AnnotationId) -> LinkFrame {
    let start = mark_frame(ed.doc.annotation(mark).unwrap()).unwrap();
    LinkFrame {
        s_origin: start.s,
        u: start.u,
        t_origin: start.s - start.look * 6000.0,
        v: start.u,
        reach: [-1000.0, 1000.0],
    }
}

/// The owner's sketch: an L of walls in front (its run along x from -4000 to 1000 at y 3000,
/// its leg back down to y 1500, towards the mark), and a room behind it (centrelines -3000 to
/// 5000 along x, 6000 to 10000 along y), walls 200 thick; the mark at (0, -1000) looking up.
/// Returns the editor, the mark, the L and the room.
fn sketch() -> (Editor, AnnotationId, WallId, WallId) {
    let mut ed = editor();
    let l = wall(
        &mut ed,
        &[v(-4000.0, 3000.0), v(1000.0, 3000.0), v(1000.0, 1500.0)],
        false,
    );
    let room = wall(
        &mut ed,
        &[
            v(-3000.0, 6000.0),
            v(5000.0, 6000.0),
            v(5000.0, 10000.0),
            v(-3000.0, 10000.0),
        ],
        true,
    );
    let mark = elevation(&mut ed, v(0.0, -1000.0), 90.0);
    (ed, mark, l, room)
}

/// The sketch with its view placed, automatic guides on.
fn sketch_view() -> (Editor, AnnotationId, u32) {
    let (mut ed, mark, _, _) = sketch();
    let f = frame_of(&ed, mark);
    let id = ed.add_view(f, Some(mark), true).expect("a view");
    (ed, mark, id)
}

/// Each live guide's place along x (guides are square to x here), sorted.
fn xs(ed: &Editor) -> Vec<f64> {
    let mut out: Vec<f64> = ed
        .live_links()
        .map(|(_, l)| ed.doc.point(l.guide.a).unwrap().x)
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Each live, unbroken guide's place along x, sorted.
fn seen_xs(ed: &Editor) -> Vec<f64> {
    let mut out: Vec<f64> = ed
        .live_links()
        .filter(|(_, l)| !l.broken)
        .map(|(_, l)| ed.doc.point(l.guide.a).unwrap().x)
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

fn assert_xs(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-6, "{got:?} vs {want:?}");
    }
}

fn has_x(ed: &Editor, x: f64) -> bool {
    xs(ed).iter().any(|g| (g - x).abs() < 1e-6)
}

/// The live link whose guide is at `x`.
fn link_at(ed: &Editor, x: f64) -> usize {
    ed.live_links()
        .find(|(_, l)| (ed.doc.point(l.guide.a).unwrap().x - x).abs() < 1e-6)
        .map(|(i, _)| i)
        .expect("a guide there")
}

/// A point in the linked drawing held on link `i`'s guide by a relation.
fn tie(ed: &mut Editor, i: usize) {
    let g = ed.proof_links()[i].guide;
    let at = ed.doc.point(g.a).unwrap();
    ed.doc.begin();
    let p = ed.doc.add_point(at + v(0.0, 500.0));
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: p,
            curve: g.line,
        })
        .unwrap();
    assert!(ed.commit("On guide"), "{:?}", ed.out.notice);
}

/// Every point's position to the bit, by id, and the live guide lines.
type Snapshot = (Vec<(EntityId, u64, u64)>, BTreeSet<EntityId>);

fn snapshot(ed: &Editor) -> Snapshot {
    let points = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Point(p) => Some((id, p.x.to_bits(), p.y.to_bits())),
            _ => None,
        })
        .collect();
    let guides = ed.live_links().map(|(_, l)| l.guide.line).collect();
    (points, guides)
}

fn view(ed: &Editor, id: u32) -> ProofView {
    ed.proof_view(id).expect("the view")
}

/// Move a straight wall's centreline to `a`..`b`, one step.
fn move_wall(ed: &mut Editor, w: WallId, a: DVec2, b: DVec2) {
    let centre = ed.doc.wall(w).unwrap().centre;
    let ends = ed.curve_end_points(ed.doc.path(centre).unwrap().curves[0]);
    ed.doc.begin();
    ed.doc.set_point(ends[0], a).unwrap();
    ed.doc.set_point(ends[1], b).unwrap();
    assert!(ed.commit("Move wall"), "{:?}", ed.out.notice);
}

/// The default range sees first what the sketch shows: the L's free end seen end on (one
/// guide), its leg's two sides (their corners, the right one where the far room's face starts
/// to show), and the far room's right corner. The room's left corner and every inner corner
/// are hidden; nothing behind the room's front face counts.
#[test]
fn default_range_guides_the_faces_seen_first() {
    let (mut ed, mark, id) = sketch_view();
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
    let v = view(&ed, id);
    assert_eq!(v.mark, Some(mark));
    assert!(v.auto);
    assert_eq!(ed.view_guide_counts(&v), (4, 0));
    assert!(ed.live_links().all(|(_, l)| l.auto && l.view == Some(id)));
    // Wall corners, all of them.
    assert!(
        ed.live_links()
            .all(|(_, l)| matches!(l.source, LinkSource::Corner(_)))
    );
    // (The far room's hidden corners: its left outer one behind the L, its inner ones.)
    for hidden in [-3100.0, -2900.0, 4900.0] {
        assert!(!has_x(&ed, hidden), "{hidden}");
    }
    // The range: through the mark, the crop the plan's span a little wider, the depth to the
    // room's back a little deeper.
    assert_eq!(v.range.near, 0.0);
    assert!(
        v.range.crop[0] < -4000.0 && v.range.crop[1] > 5100.0,
        "{:?}",
        v.range
    );
    assert!(v.range.far() > 11100.0, "{:?}", v.range);
    // One undo takes the view and its guides.
    assert!(ed.undo());
    assert_eq!(ed.live_links().count(), 0);
    assert!(ed.proof_views().is_empty());
    assert!(ed.redo());
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
    assert_eq!(ed.proof_views().len(), 1);
}

/// The near plane: what is behind it doesn't count, and moving it past a line drops the
/// line's guides.
#[test]
fn near_plane_leaves_out_what_is_behind() {
    let mut ed = editor();
    line(&mut ed, v(-500.0, -1500.0), v(-200.0, -1500.0)); // behind the mark
    line(&mut ed, v(300.0, 500.0), v(700.0, 500.0)); // ahead
    let mark = elevation(&mut ed, v(0.0, -1000.0), 90.0);
    let f = frame_of(&ed, mark);
    let id = ed.add_view(f, Some(mark), true).unwrap();
    assert_xs(&xs(&ed), &[300.0, 700.0]);
    let mut r = view(&ed, id).range;
    r.near = 1600.0; // y 600: the line at y 500 is behind it
    assert!(ed.set_view_range(id, r));
    assert_xs(&xs(&ed), &[]);
    assert!(ed.undo());
    assert_xs(&xs(&ed), &[300.0, 700.0]);
}

/// The far plane and the crop leave out what is beyond them, each change one undo step that
/// undo and redo take back and bring back exactly.
#[test]
fn far_plane_and_crop_leave_out_what_is_beyond() {
    let (mut ed, _, id) = sketch_view();
    let before = snapshot(&ed);
    let range0 = view(&ed, id).range;
    let mut r = range0;
    r.depth = 5000.0; // the far plane at y 4000: the room drops out
    assert!(ed.set_view_range(id, r));
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0]);
    let shallow = snapshot(&ed);
    r.crop[1] = 1000.0; // the leg's right side cropped off
    assert!(ed.set_view_range(id, r));
    assert_xs(&xs(&ed), &[-4000.0, 900.0]);
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), shallow);
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before);
    assert_eq!(view(&ed, id).range, range0);
    assert!(ed.redo());
    assert_eq!(snapshot(&ed), shallow);
    assert_eq!(view(&ed, id).range.depth, 5000.0);
}

/// A new wall in range gets its guides in the edit's own step; undo takes both.
#[test]
fn a_new_wall_in_range_gets_guides_in_its_step() {
    let (mut ed, _, _) = sketch_view();
    let before = snapshot(&ed);
    wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 2000.0, 3000.0, 5100.0]);
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before, "one undo: the wall and its guides");
    assert!(ed.redo());
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 2000.0, 3000.0, 5100.0]);
}

/// A wall moved behind the room: its face's guide nothing is drawn on goes; the one a
/// relation holds a point on stays, broken where it was, saying why; undo mends both, and
/// moving it back into sight mends the kept one.
#[test]
fn a_face_hidden_drops_its_untied_guide_and_keeps_a_tied_one() {
    let (mut ed, _, id) = sketch_view();
    let w = wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    let tied = link_at(&ed, 3000.0);
    let g = ed.proof_links()[tied].guide;
    tie(&mut ed, tied);
    let before = snapshot(&ed);
    // Moved into the room, behind its front face.
    move_wall(&mut ed, w, v(2000.0, 8000.0), v(3000.0, 8000.0));
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 3000.0, 5100.0]);
    assert_xs(&seen_xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
    let l = &ed.proof_links()[tied];
    assert!(l.broken && l.unseen == Some(Unseen::Hidden));
    assert_eq!(
        ed.link_broken_why(tied),
        "its face is hidden from this view"
    );
    assert!(
        ed.out.notice.as_deref().is_some_and(|n| n.contains("kept")),
        "{:?}",
        ed.out.notice
    );
    assert!(ed.broken_guides().contains(&tied));
    // (Where it was: the guide didn't follow its hidden corner.)
    assert!((ed.doc.point(g.a).unwrap().x - 3000.0).abs() < 1e-6);
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before);
    assert!(ed.proof_links()[tied].unseen.is_none() && !ed.proof_links()[tied].broken);
    assert!(ed.redo());
    assert_eq!(ed.proof_links()[tied].unseen, Some(Unseen::Hidden));
    // Out to the right of the room (the crop widened to take it in): in sight again, the
    // kept guide follows its corner, and the other end gets a new guide.
    let mut r = view(&ed, id).range;
    r.crop[1] = 8000.0;
    assert!(ed.set_view_range(id, r));
    move_wall(&mut ed, w, v(6000.0, 4500.0), v(7000.0, 4500.0));
    assert!(!ed.proof_links()[tied].broken);
    assert!((ed.doc.point(g.a).unwrap().x - 7000.0).abs() < 1e-6);
    assert_xs(
        &seen_xs(&ed),
        &[-4000.0, 900.0, 1100.0, 5100.0, 6000.0, 7000.0],
    );
}

/// Out of range: a tied guide whose corner the crop leaves out is kept broken, saying so.
#[test]
fn a_tied_guide_cropped_off_says_so() {
    let (mut ed, _, id) = sketch_view();
    let i = link_at(&ed, 5100.0);
    tie(&mut ed, i);
    let mut r = view(&ed, id).range;
    r.crop[1] = 3000.0;
    assert!(ed.set_view_range(id, r));
    assert_eq!(ed.proof_links()[i].unseen, Some(Unseen::OutOfRange));
    assert_eq!(ed.link_broken_why(i), "it is outside the view range");
}

/// The range's handles, dragged with the select tool while the mark is picked: the depth
/// handle pulled in past the L drops the room's guide, as one undo step; the crop's end on
/// the near plane pulled in drops the leg's right side.
#[test]
fn range_handles_drag_as_one_step() {
    let (mut ed, mark, id) = sketch_view();
    ed.selected_annotation = Some(mark);
    assert_eq!(ed.active_view().map(|v| v.id), Some(id));
    let v0 = view(&ed, id);
    let depth = v0
        .handles(&v0.range)
        .into_iter()
        .find(|(h, _)| *h == RangeHandle::Depth)
        .unwrap()
        .1;
    let mut tool = SelectTool::default();
    let ptr = |at: DVec2| Pointer::new(at, 20.0);
    let to = v(depth.x, 4000.0);
    let steps = ed.history.undo_depth();
    tool.handle(Input::DragStart(ptr(depth), Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(ptr(v(depth.x, 6000.0))), &mut ed);
    assert!(ed.view_range_drag.is_some(), "the drag previews the range");
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
    tool.handle(Input::Drag(ptr(to)), &mut ed);
    tool.handle(Input::DragEnd(ptr(to), Modifiers::default()), &mut ed);
    assert!(ed.view_range_drag.is_none());
    assert_eq!(ed.history.undo_depth(), steps + 1, "one undo step");
    assert_eq!(ed.history.undo_label(), Some("Change view range"));
    assert!((view(&ed, id).range.far() - 5000.0).abs() < 1e-9);
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0]);
    // The crop's right end on the near plane.
    let v1 = view(&ed, id);
    let hi = v1
        .handles(&v1.range)
        .into_iter()
        .find(|(h, _)| {
            *h == RangeHandle::Crop {
                hi: true,
                far: false,
            }
        })
        .unwrap()
        .1;
    let to = v(1000.0, hi.y);
    tool.handle(Input::DragStart(ptr(hi), Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(ptr(to)), &mut ed);
    tool.handle(Input::DragEnd(ptr(to), Modifiers::default()), &mut ed);
    assert_xs(&xs(&ed), &[-4000.0, 900.0]);
    assert!(ed.undo());
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0]);
    assert!(ed.undo());
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
}

/// The user's own drawing in range: a line's ends, a circle's edges, an offset's ends, lone
/// points, each unless a wall hides it.
#[test]
fn curves_offsets_and_points_unless_behind_a_wall() {
    let mut ed = editor();
    wall(&mut ed, &[v(-1000.0, 3000.0), v(1000.0, 3000.0)], false);
    circle(&mut ed, v(0.0, 5000.0), 300.0); // behind the wall
    circle(&mut ed, v(2500.0, 5000.0), 300.0); // edges at 2200, 2800
    line(&mut ed, v(1500.0, 1000.0), v(1800.0, 6000.0));
    let (slant, _, _) = line(&mut ed, v(3500.0, 1000.0), v(4500.0, 2000.0));
    ed.offset(slant, 100.0, v(4200.0, 1500.0))
        .expect("an offset");
    ed.doc.begin();
    ed.doc.add_point(v(-500.0, 6000.0)); // behind the wall
    ed.doc.add_point(v(-1500.0, 6000.0)); // beside it
    assert!(ed.commit("Points"));
    let mark = elevation(&mut ed, v(0.0, -1000.0), 90.0);
    let f = frame_of(&ed, mark);
    ed.add_view(f, Some(mark), true).unwrap();
    // The offset's ends are 100 off the slant square to it: x + 70.7 (to its lower right).
    let d = 100.0 / 2f64.sqrt();
    let mut want = vec![
        -1500.0,
        -1000.0,
        1000.0,
        1500.0,
        1800.0,
        2200.0,
        2800.0,
        3500.0,
        4500.0,
        3500.0 + d,
        4500.0 + d,
    ];
    want.sort_by(f64::total_cmp);
    assert_xs(&xs(&ed), &want);
    let kinds: Vec<LinkSource> = ed.live_links().map(|(_, l)| l.source).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|s| matches!(s, LinkSource::OffsetVertex { .. }))
            .count(),
        2,
        "{kinds:?}"
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|s| matches!(s, LinkSource::Edge { .. }))
            .count(),
        2,
        "the hidden circle gives none: {kinds:?}"
    );
}

/// A door is a gap in its wall: what is behind it shows through, and its jambs get guides.
#[test]
fn a_door_shows_what_is_behind_it() {
    let (mut ed, mark, l, _) = sketch();
    line(&mut ed, v(-1500.0, 4500.0), v(-1500.0, 5000.0)); // behind the L's run
    let f = frame_of(&ed, mark);
    ed.add_view(f, Some(mark), true).unwrap();
    assert!(!has_x(&ed, -1500.0));
    // A door in the run, its jambs at -2000 and -1030.
    ed.place_opening(l, 0, 2000.0).expect("a door");
    for x in [-2000.0, -1030.0, -1500.0] {
        assert!(has_x(&ed, x), "{x}: {:?}", xs(&ed));
    }
    let jambs = ed
        .live_links()
        .filter(|(_, l)| matches!(l.source, LinkSource::Jamb { .. }))
        .count();
    assert_eq!(jambs, 2, "one per jamb, on the face seen");
    assert!(ed.undo());
    assert!(!has_x(&ed, -1500.0));
}

/// Hand-picked guides stay through range changes, and a range never makes a second guide
/// where one is.
#[test]
fn hand_picked_guides_survive_range_updates() {
    let (mut ed, _, id) = sketch_view();
    let (_, a, _) = line(&mut ed, v(-6000.0, 2000.0), v(-5500.0, 2000.0)); // cropped off
    let f = view(&ed, id).frame;
    let made = ed
        .add_proof_links(&[LinkSource::Point(a)], f)
        .expect("picked");
    let hand = made[0];
    assert!(!ed.proof_links()[hand].auto);
    assert_eq!(ed.proof_links()[hand].view, Some(id));
    let mut r = view(&ed, id).range;
    r.depth = 3000.0;
    assert!(ed.set_view_range(id, r));
    assert!(ed.live_links().any(|(i, _)| i == hand), "kept");
    // Wide enough to see the line now: its start has a guide by hand, so only its end is
    // added.
    r.crop[0] = -7000.0;
    assert!(ed.set_view_range(id, r));
    let at = |ed: &Editor, x: f64| {
        ed.live_links()
            .filter(|(_, l)| (ed.doc.point(l.guide.a).unwrap().x - x).abs() < 1e-6)
            .count()
    };
    assert_eq!(at(&ed, -6000.0), 1);
    assert_eq!(at(&ed, -5500.0), 1);
    // A wanted automatic guide can't be removed by hand; the hand-picked one can.
    let auto = ed
        .live_links()
        .find(|(_, l)| l.auto)
        .map(|(i, _)| i)
        .unwrap();
    assert_eq!(ed.remove_guides(&[auto]), 0);
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("range"))
    );
    assert_eq!(ed.remove_guides(&[hand]), 1);
}

/// Automatic guides off: those nothing is drawn on go, a tied one stays (and follows as a
/// hand-picked guide does); on again, the set comes back. Undo restores each.
#[test]
fn automatic_guides_off_and_on() {
    let (mut ed, _, id) = sketch_view();
    let i = link_at(&ed, 900.0);
    tie(&mut ed, i);
    let before = snapshot(&ed);
    assert!(ed.set_view_auto(id, false));
    assert_xs(&xs(&ed), &[900.0]);
    assert!(!view(&ed, id).auto);
    // (Off: a new wall makes nothing.)
    wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    assert_xs(&xs(&ed), &[900.0]);
    assert!(ed.undo());
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before);
    assert!(view(&ed, id).auto);
    assert!(ed.set_view_auto(id, false));
    assert!(ed.set_view_auto(id, true));
    assert_xs(&xs(&ed), &[-4000.0, 900.0, 1100.0, 5100.0]);
}

/// A section's view starts cropped to its cut line, its near plane on it.
#[test]
fn a_section_crops_to_its_cut_line() {
    let (mut ed, _, _, _) = sketch();
    // Ahead of the cut, inside its span (the room's face beyond spans it all, its corners
    // outside); behind the cut; ahead but past the span's end.
    line(&mut ed, v(0.0, 5000.0), v(500.0, 5000.0));
    line(&mut ed, v(1000.0, 4000.0), v(1500.0, 4000.0));
    line(&mut ed, v(3500.0, 5000.0), v(3800.0, 5000.0));
    ed.doc.begin();
    let mark = ed
        .doc
        .add_annotation(Annotation::Section {
            a: v(-2000.0, 4500.0),
            b: v(3000.0, 4500.0),
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: None,
        })
        .unwrap();
    assert!(ed.commit("Section"));
    let f = frame_of(&ed, mark);
    let id = ed.add_view(f, Some(mark), true).unwrap();
    let vw = view(&ed, id);
    let r = vw.range;
    let (sa, sb) = (
        vw.local(v(-2000.0, 4500.0)).x,
        vw.local(v(3000.0, 4500.0)).x,
    );
    assert!(
        (r.crop[0] - sa.min(sb)).abs() < 1e-9 && (r.crop[1] - sa.max(sb)).abs() < 1e-9,
        "{r:?}"
    );
    assert_eq!(r.near, 0.0);
    // What it sees: ahead of the cut and within its span.
    assert_xs(&xs(&ed), &[0.0, 500.0]);
    for (i, _) in ed.live_links() {
        let p = ed.link_source_pos(i).unwrap();
        assert!(vw.in_range(p), "{p}");
    }
}

/// A drawing with no views does no view work: no views read, no guides made.
#[test]
fn no_views_no_work() {
    let (mut ed, _, _, _) = sketch();
    assert!(ed.guides_layer().is_none());
    wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    assert_eq!(ed.proof_links().len(), 0);
    assert!(ed.views_cache.borrow().is_none(), "never read");
}

/// The views survive the round trip through the guides layer's name to the bit.
#[test]
fn views_round_trip_to_the_bit() {
    let (ed, _, id) = sketch_view();
    let name = ed
        .doc
        .layer(ed.guides_layer().unwrap())
        .unwrap()
        .name
        .clone();
    assert!(name.starts_with(super::links::GUIDES_LAYER));
    *ed.views_cache.borrow_mut() = None;
    let back = view(&ed, id);
    let mark = mark_frame(ed.doc.annotation(back.mark.unwrap()).unwrap()).unwrap();
    assert!(back.frame.same(&LinkFrame {
        s_origin: mark.s,
        u: mark.u,
        t_origin: mark.s - mark.look * 6000.0,
        v: mark.u,
        reach: [-1000.0, 1000.0],
    }));
}

/// The cost of keeping automatic guides on a drawing of 150 walls: the view's visibility
/// sweep, placing it, and a commit with and without the view (release: `cargo test -p
/// drift-edit --release --lib view_range_cost -- --ignored --nocapture`).
#[test]
#[ignore]
fn view_range_cost() {
    use std::time::Instant;
    let build = || {
        let mut ed = editor();
        // 10 by 5 rooms, each a U of three walls open towards the mark: 150 walls.
        for i in 0..10 {
            for j in 0..5 {
                let (x, y) = (f64::from(i) * 4000.0, 3000.0 + f64::from(j) * 4000.0);
                let (a, b, c, d) = (
                    v(x, y),
                    v(x, y + 3000.0),
                    v(x + 3000.0, y + 3000.0),
                    v(x + 3000.0, y),
                );
                wall(&mut ed, &[a, b], false);
                wall(&mut ed, &[b, c], false);
                wall(&mut ed, &[c, d], false);
            }
        }
        let mark = elevation(&mut ed, v(20000.0, -1000.0), 90.0);
        (ed, mark)
    };
    let (mut plain, _) = build();
    let (mut ed, mark) = build();
    assert_eq!(ed.doc.walls().count(), 150);
    let f = frame_of(&ed, mark);
    let t = Instant::now();
    let id = ed.add_view(f, Some(mark), true).unwrap();
    let placed = t.elapsed();
    let vw = view(&ed, id);
    let n = 20;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(ed.view_wanted(&vw));
    }
    let wanted = t.elapsed() / n;
    let commit = |ed: &mut Editor| {
        let t = Instant::now();
        for k in 0..n {
            let y = f64::from(k) * 10.0;
            line(ed, v(-5000.0, y), v(-4900.0, y));
        }
        t.elapsed() / n
    };
    let without = commit(&mut plain);
    let with = commit(&mut ed);
    println!(
        "150 walls, {} guides: place {placed:?}, view_wanted {wanted:?}, a line's commit \
         with the view {with:?}, without {without:?}",
        ed.live_links().count()
    );
}

// ----- Review findings ----------------------------------------------------------------------

/// A layer added to the drawing, shown or hidden, one undo step.
fn layer(ed: &mut Editor, name: &str, visible: bool) -> LayerId {
    ed.doc.begin();
    let id = ed.doc.add_layer(drift_core::Layer {
        visible,
        ..drift_core::Layer::new(name)
    });
    assert!(ed.commit("Layer"));
    id
}

/// Two corners come to sit at the same place along `u` (walls snapped into line): the guide
/// of the nearer, seen corner keeps following it, and the farther one's tied guide, whose
/// corner is still seen (grazing), keeps following too. Neither is called hidden.
#[test]
fn corners_in_line_keep_following_what_is_seen() {
    let (mut ed, _, _) = sketch_view();
    wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    let b = wall(&mut ed, &[v(3500.0, 2000.0), v(4500.0, 2000.0)], false);
    let ia = link_at(&ed, 3000.0);
    let ib = link_at(&ed, 3500.0);
    tie(&mut ed, ia);
    tie(&mut ed, ib);
    move_wall(&mut ed, b, v(3000.0, 2000.0), v(4000.0, 2000.0));
    for i in [ia, ib] {
        let l = &ed.proof_links()[i];
        assert!(
            !l.broken && l.unseen.is_none(),
            "{i}: {:?} {}",
            l.unseen,
            ed.link_broken_why(i)
        );
    }
    // B's guide followed its corner to 3000.
    let gb = ed.proof_links()[ib].guide;
    assert!((ed.doc.point(gb.a).unwrap().x - 3000.0).abs() < 1e-6);
    assert!(ed.out.notice.as_deref().is_none_or(|n| !n.contains("kept")));
}

/// Picking by hand where an automatic guide is: refused (the view has a guide there), and
/// the automatic guide stays as it was.
#[test]
fn a_hand_pick_on_an_automatic_guide_is_refused() {
    let (mut ed, _, id) = sketch_view();
    let (_, a, _) = line(&mut ed, v(900.0, 500.0), v(600.0, 500.0));
    let auto = link_at(&ed, 900.0);
    tie(&mut ed, auto);
    let n = ed.live_links().count();
    let f = view(&ed, id).frame;
    assert!(ed.add_proof_links(&[LinkSource::Point(a)], f).is_err());
    assert_eq!(ed.live_links().count(), n);
    let l = &ed.proof_links()[auto];
    assert!(!l.broken && l.unseen.is_none());
}

/// Hiding a layer: its untied automatic guides go in the same step, a tied one stays broken
/// saying the layer is hidden (not that a wall hides it); showing it again mends it.
#[test]
fn a_hidden_layer_says_so() {
    let mut ed = editor();
    let furniture = layer(&mut ed, "Furniture", true);
    let (l, _, _) = line(&mut ed, v(-300.0, 4000.0), v(300.0, 4000.0));
    ed.doc.begin();
    for id in ed.doc.defining_points([l]).into_iter().chain([l]) {
        ed.doc.set_entity_layer(id, furniture).unwrap();
    }
    assert!(ed.commit("To layer"));
    let mark = elevation(&mut ed, v(0.0, -1000.0), 90.0);
    let f = frame_of(&ed, mark);
    ed.add_view(f, Some(mark), true).unwrap();
    assert_xs(&xs(&ed), &[-300.0, 300.0]);
    let i = link_at(&ed, 300.0);
    tie(&mut ed, i);
    let before = snapshot(&ed);
    ed.set_layers_visible(&[(furniture, false)], "Hide layer");
    assert_xs(&xs(&ed), &[300.0]);
    assert_eq!(ed.proof_links()[i].unseen, Some(Unseen::LayerHidden));
    assert_eq!(ed.link_broken_why(i), "its layer is hidden");
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before);
    assert!(ed.redo());
    ed.set_layers_visible(&[(furniture, true)], "Show layer");
    assert_xs(&seen_xs(&ed), &[-300.0, 300.0]);
    assert!(!ed.proof_links()[i].broken);
}

/// A line drawn onto the view's own guides: its tied guide says so, not that a wall hides
/// it.
#[test]
fn drawn_on_the_views_guides_says_so() {
    let (mut ed, _, _) = sketch_view();
    let (_, a, _) = line(&mut ed, v(3300.0, 4000.0), v(3600.0, 4000.0));
    let i = link_at(&ed, 3600.0);
    tie(&mut ed, i);
    let g = ed.proof_links()[link_at(&ed, 1100.0)].guide;
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: a,
            curve: g.line,
        })
        .unwrap();
    assert!(ed.commit("On guide"), "{:?}", ed.out.notice);
    assert_eq!(ed.proof_links()[i].unseen, Some(Unseen::OnViewGuides));
    assert_eq!(ed.link_broken_why(i), "it is drawn on this view's guides");
}

/// A wall on a hidden layer neither makes guides nor hides what is behind it.
#[test]
fn a_wall_on_a_hidden_layer_is_not_seen() {
    let mut ed = editor();
    let hidden = layer(&mut ed, "Hidden", false);
    let w = wall(&mut ed, &[v(-1000.0, 2000.0), v(1000.0, 2000.0)], false);
    ed.doc.begin();
    let mut wl = ed.doc.wall(w).unwrap().clone();
    wl.layer = hidden;
    ed.doc.set_wall(w, wl).unwrap();
    assert!(ed.commit("Wall to layer"));
    line(&mut ed, v(-300.0, 4000.0), v(300.0, 4000.0));
    let mark = elevation(&mut ed, v(0.0, -1000.0), 90.0);
    let f = frame_of(&ed, mark);
    ed.add_view(f, Some(mark), true).unwrap();
    assert_xs(&xs(&ed), &[-300.0, 300.0]);
}

/// Three rooms in a row and an interior elevation in the middle one: the default range is
/// that room's (crop to its side walls' faces, depth to the wall it faces), so nothing in
/// the rooms beside it gets a guide.
#[test]
fn an_interior_elevation_crops_to_its_room() {
    let mut ed = editor();
    for x in [0.0, 4000.0, 8000.0] {
        wall(
            &mut ed,
            &[
                v(x, 0.0),
                v(x + 3800.0, 0.0),
                v(x + 3800.0, 4000.0),
                v(x, 4000.0),
            ],
            true,
        );
    }
    line(&mut ed, v(1000.0, 2000.0), v(1500.0, 2000.0));
    line(&mut ed, v(9000.0, 2000.0), v(9500.0, 2000.0));
    let mark = elevation(&mut ed, v(5900.0, 600.0), 90.0);
    let f = frame_of(&ed, mark);
    let id = ed.add_view(f, Some(mark), true).unwrap();
    let r = view(&ed, id).range;
    assert!(
        (r.crop[0] + 1800.0).abs() < 1e-6 && (r.crop[1] - 1800.0).abs() < 1e-6,
        "{r:?}"
    );
    assert!(r.far() >= 3300.0 - 1e-6 && r.far() < 3500.0, "{r:?}");
    assert_xs(&xs(&ed), &[4100.0, 7700.0]);
}

/// The view goes with its mark: deleting the mark takes the view and its untied automatic
/// guides in the same step (a tied one stays, as a guide picked by hand), and nothing comes
/// back on later edits. Undo brings them all back. A mark's view can't be placed twice.
#[test]
fn a_view_goes_with_its_mark() {
    let (mut ed, mark, id) = sketch_view();
    let i = link_at(&ed, 900.0);
    tie(&mut ed, i);
    let before = snapshot(&ed);
    let f = view(&ed, id).frame;
    let again = LinkFrame {
        t_origin: f.t_origin + v(3000.0, 0.0),
        ..f
    };
    assert!(
        ed.add_view(again, Some(mark), true).is_err(),
        "placed twice"
    );
    ed.doc.begin();
    ed.doc.remove_annotation(mark);
    assert!(ed.commit("Delete mark"));
    assert!(ed.proof_views().is_empty());
    assert!(ed.view_of_mark(mark).is_none());
    assert_xs(&xs(&ed), &[900.0]);
    assert!(!ed.auto_guide_wanted(i));
    wall(&mut ed, &[v(2000.0, 4500.0), v(3000.0, 4500.0)], false);
    assert_xs(&xs(&ed), &[900.0]);
    assert!(ed.undo());
    assert!(ed.undo());
    assert_eq!(snapshot(&ed), before);
    assert_eq!(ed.proof_views().len(), 1);
}

/// A line end a hair (0.01 mm) off a wall corner gives no second guide.
#[test]
fn a_hair_apart_is_one_guide() {
    let (mut ed, _, _) = sketch_view();
    line(&mut ed, v(900.01, 1000.0), v(900.01, 1200.0));
    assert_eq!(xs(&ed).len(), 4, "{:?}", xs(&ed));
}

/// The cost on a plan of 150 closed rooms (15 by 10, each one wall), 8 furniture lines in
/// each (1200 lines), with an exterior view and an interior view of a room in the first row:
/// placing each, its sight, a line's commit and an undo (release: `cargo test -p drift-edit
/// --release --lib view_range_cost_rooms -- --ignored --nocapture`).
#[test]
#[ignore]
fn view_range_cost_rooms() {
    use std::time::Instant;
    let build = || {
        let mut ed = editor();
        for i in 0..15 {
            for j in 0..10 {
                let (x, y) = (f64::from(i) * 4000.0, f64::from(j) * 4000.0);
                wall(
                    &mut ed,
                    &[
                        v(x, y),
                        v(x + 3800.0, y),
                        v(x + 3800.0, y + 3800.0),
                        v(x, y + 3800.0),
                    ],
                    true,
                );
                ed.doc.begin();
                for k in 0..8 {
                    let (px, py) = (x + 400.0 + f64::from(k) * 350.0, y + 1500.0);
                    let a = ed.doc.add_point(v(px, py));
                    let b = ed.doc.add_point(v(px + 200.0, py + 300.0));
                    ed.doc.add_line(a, b).unwrap();
                }
                assert!(ed.commit("Furniture"));
            }
        }
        ed
    };
    let n = 10;
    let commit = |ed: &mut Editor| {
        let t = Instant::now();
        for k in 0..n {
            let y = 1000.0 + f64::from(k) * 10.0;
            line(ed, v(28500.0, y), v(28600.0, y));
        }
        t.elapsed() / n
    };
    let mut plain = build();
    let without = commit(&mut plain);
    println!(
        "{} walls, {} entities; a line's commit with no view {without:?}",
        plain.doc.walls().count(),
        plain.doc.iter().count()
    );
    for (name, at, front) in [
        ("exterior", v(30000.0, -2000.0), 0),
        ("interior", v(29900.0, 600.0), 0),
        ("exterior, 300 lines in front", v(30000.0, -3000.0), 300),
    ] {
        let mut ed = build();
        // (Short lines between the mark and the plan, each end a guide.)
        ed.doc.begin();
        for k in 0..front {
            let x = f64::from(k) * 200.0;
            let a = ed.doc.add_point(v(x, -1500.0));
            let b = ed.doc.add_point(v(x + 100.0, -1200.0));
            ed.doc.add_line(a, b).unwrap();
        }
        assert!(ed.commit("Front"));
        let mark = elevation(&mut ed, at, 90.0);
        let f = frame_of(&ed, mark);
        let t = Instant::now();
        let id = ed.add_view(f, Some(mark), true).unwrap();
        let placed = t.elapsed();
        let vw = view(&ed, id);
        let t = Instant::now();
        for _ in 0..n {
            std::hint::black_box(ed.view_sight(&vw));
        }
        let sight = t.elapsed() / n;
        let with = commit(&mut ed);
        let t = Instant::now();
        for _ in 0..n {
            assert!(ed.undo());
        }
        let undo = t.elapsed() / n;
        println!(
            "{name}: {} guides, range {:?}: place {placed:?}, sight {sight:?}, a line's commit \
             {with:?}, undo {undo:?}",
            ed.view_guide_counts(&view(&ed, id)).0,
            vw.range
        );
    }
}
