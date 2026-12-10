//! The Project tool (prototype on the slice 0 links): aiming, placing square to the source,
//! picking points and jambs, the Esc ladder, undo, Remove guide, snapping on guides, lighting
//! between sources and guides, broken guides, and the refusal of ties to the plan.

use drift_core::{Annotation, LayerId, LineKind, Path, Wall, WallFace, WallId};
use drift_geom::{SnapKind, SnapOptions};

use super::*;
use crate::editor::{GuideMade, LinkFrame, LinkSource, ProjectStart, TIES_PLAN, mark_frame};

const TOL: f64 = 0.5;
const WALL_T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A pointer at `at` snapped as the canvas snaps it (through the editor's snap, which passes
/// over what guides mustn't be snapped to).
fn ptr(ed: &Editor, tool: &dyn Tool, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    if tool.wants_snap() {
        p.snap = ed.snap(
            at,
            SnapOptions {
                tolerance: TOL,
                grid: None,
                from: tool.snap_from(),
            },
            |id| tool.snap_excludes(ed, id),
        );
    }
    tool.refine_pointer(&mut p);
    p
}

fn hover(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn at(ed: &Editor, id: EntityId) -> DVec2 {
    ed.doc.point(id).unwrap()
}

/// A metric drawing, walls 100 thick, doors 970 wide, no automatic relations.
fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = WALL_T;
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.width = 970.0;
    ed.prefs.opening.leaf = 900.0;
    ed
}

/// A straight wall from `a` to `b`, made by its centreline (one undo step).
fn wall(ed: &mut Editor, a: DVec2, b: DVec2) -> WallId {
    ed.doc.begin();
    let pa = ed.doc.add_point(a);
    let pb = ed.doc.add_point(b);
    let l = ed.doc.add_line(pa, pb).unwrap();
    ed.doc.set_style(l, LineKind::Construction);
    let path = ed
        .doc
        .add_path(Path {
            curves: vec![l],
            closed: false,
        })
        .unwrap();
    let w = ed
        .doc
        .add_wall(Wall::new(path, WALL_T, LayerId::DEFAULT))
        .unwrap();
    assert!(ed.commit("Wall"));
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

/// The proof's plan: a 4 m wall along x, a 970 door with its jambs at x 1515 and 2485.
fn door_plan() -> (Editor, drift_core::OpeningId) {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let o = ed.place_opening(w, 0, 1515.0).expect("a door");
    (ed, o)
}

/// The plan's frame: u along +x, looking up +y (the looker below the wall).
const START: ProjectStart = ProjectStart {
    s: DVec2::ZERO,
    u: DVec2::X,
    look: DVec2::Y,
};

/// A Project tool started as Draw linked view would start it, placed square 4 m below the
/// plan, now picking.
fn picking(ed: &mut Editor) -> ProjectTool {
    ed.project_from = Some(START);
    let mut tool = ProjectTool::default();
    click(ed, &mut tool, v(0.2, -4000.0));
    assert_eq!(tool.stage_name(), "pick");
    tool
}

fn live(ed: &Editor) -> usize {
    ed.live_links().count()
}

fn jamb(o: drift_core::OpeningId, n: u8, face: WallFace) -> LinkSource {
    LinkSource::Jamb {
        opening: o,
        n,
        face,
    }
}

/// Test 1: Two points aim, a click places, hovering a line end previews its guide where it will
/// be made, and the click makes it, square to the target direction.
#[test]
fn project_two_point_place_pick() {
    let mut ed = editor();
    let (_, _, end) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = ProjectTool::default();
    assert_eq!(tool.stage_name(), "aim");
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.is_busy(), "the first point is down");
    click(&mut ed, &mut tool, v(1000.0, 0.0));
    assert_eq!(tool.stage_name(), "place");
    click(&mut ed, &mut tool, v(0.2, -2000.0));
    assert_eq!(tool.stage_name(), "pick");
    let f = tool.frame().unwrap();
    assert_eq!(f.u, DVec2::X, "u runs a to b");
    assert_eq!(f.t_origin, v(0.0, -2000.0), "placed square to the source");
    hover(&mut ed, &mut tool, v(900.0, 200.0));
    assert_eq!(tool.offered(), vec![LinkSource::Point(end)]);
    let (ga, gb) = f.guide_ends(v(900.0, 200.0));
    let shown = tool.editor_preview(&ed);
    assert!(
        shown.iter().any(|i| i.emphasis == Emphasis::Preview
            && i.kind == LineKind::Solid
            && i.shape == Shape::Line { a: ga, b: gb }),
        "the guide previewed where it will go: {shown:?}"
    );
    click(&mut ed, &mut tool, v(900.0, 200.0));
    assert_eq!(live(&ed), 1);
    let g = ed.proof_links()[0].guide;
    let (a, b) = (at(&ed, g.a), at(&ed, g.b));
    assert!((b - a).dot(f.v).abs() < 1e-9, "square to v");
    assert!((a.x - 900.0).abs() < 1e-9, "at the source's s");
    assert_eq!(ed.out.info.as_deref(), Some("Added guide"));
}

/// Test 2: Placing snaps square to the source within the tolerance, and is free outside it; R
/// turns the target direction a quarter turn at a time.
#[test]
fn project_place_snaps_square() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    ed.project_from = Some(START);
    let mut tool = ProjectTool::default();
    hover(&mut ed, &mut tool, v(0.5, -3000.0));
    assert_eq!(tool.stage_name(), "place");
    assert_eq!(tool.frame().unwrap().t_origin, v(0.0, -3000.0), "snapped");
    hover(&mut ed, &mut tool, v(40.0, -3000.0));
    assert_eq!(tool.frame().unwrap().t_origin, v(40.0, -3000.0), "free");
    assert_eq!(tool.frame().unwrap().v, DVec2::X);
    assert!(tool.key(ToolKey::R, None, &mut ed));
    hover(&mut ed, &mut tool, v(40.0, -3000.0));
    assert_eq!(tool.frame().unwrap().v, DVec2::Y, "a quarter turn");
    for _ in 0..3 {
        tool.key(ToolKey::R, None, &mut ed);
    }
    hover(&mut ed, &mut tool, v(0.0, -3000.0));
    let f0 = tool.frame().unwrap();
    assert_eq!(f0.v, DVec2::X, "back round");
    // The band stops short of the source.
    let (a, b) = f0.guide_ends(v(500.0, 200.0));
    assert!(a.y.max(b.y) < 200.0, "the guide doesn't cross the source");
}

/// Test 3: A whole door offers both its jambs, on the face the looker sees; the click makes both
/// guides in one undo step.
#[test]
fn project_door_offers_both_jambs() {
    let (mut ed, o) = door_plan();
    let mut tool = picking(&mut ed);
    // Over a jamb's line of the cut, not at a point.
    hover(&mut ed, &mut tool, v(1515.0, 10.0));
    let offered = tool.offered();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(
        offered.contains(&jamb(o, 0, WallFace::Right))
            && offered.contains(&jamb(o, 1, WallFace::Right)),
        "looking up +y, the right face (below) is seen: {offered:?}"
    );
    assert_eq!(
        tool.editor_preview(&ed)
            .iter()
            .filter(|i| i.kind == LineKind::Solid && !matches!(i.shape, Shape::Point(_)))
            .count(),
        2,
        "two guides previewed (the band and baseline drawn too)"
    );
    click(&mut ed, &mut tool, v(1515.0, 10.0));
    assert_eq!(live(&ed), 2);
    assert!(ed.undo());
    assert_eq!(live(&ed), 0, "one undo takes both");
}

/// Test 4: Esc: back a step where there is one, else the tool ends (false).
#[test]
fn project_esc_ladder() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = ProjectTool::default();
    assert!(!tool.cancel(&mut ed), "idle: nothing to cancel");
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.cancel(&mut ed), "the first point goes");
    assert!(!tool.is_busy());
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(1000.0, 0.0));
    assert_eq!(tool.stage_name(), "place");
    assert!(
        tool.cancel(&mut ed),
        "placing from two points: back to aiming"
    );
    assert_eq!(tool.stage_name(), "aim");
    assert_eq!(tool.snap_from(), Some(v(0.0, 0.0)), "the first point kept");
    // From a mark: Esc ends.
    ed.project_from = Some(START);
    let mut tool = ProjectTool::default();
    hover(&mut ed, &mut tool, v(0.0, -2000.0));
    assert_eq!(tool.stage_name(), "place");
    assert!(!tool.cancel(&mut ed));
    // Picking: guides are made already, Esc ends.
    let mut tool = picking(&mut ed);
    assert!(!tool.cancel(&mut ed));
}

/// Test 5: Picking isn't busy, so Undo takes back the last guide and the frame stays; redo brings
/// it back, live, following the next edit.
#[test]
fn project_undo_keeps_frame() {
    let (mut ed, o) = door_plan();
    let mut tool = picking(&mut ed);
    assert!(!tool.is_busy());
    // Jamb 1's point on the seen face (x 2485, y -50).
    click(&mut ed, &mut tool, v(2485.0, -50.0));
    assert_eq!(tool.offered(), Vec::new(), "it has a guide now");
    assert_eq!(live(&ed), 1);
    assert_eq!(ed.proof_links()[0].source, jamb(o, 1, WallFace::Right));
    assert!(ed.undo());
    assert_eq!(live(&ed), 0, "the guide is gone, its link skipped");
    assert_eq!(tool.stage_name(), "pick", "still picking with the frame");
    assert!(ed.redo());
    assert_eq!(live(&ed), 1);
    let g = ed.proof_links()[0].guide;
    ed.set_opening_width(o, "1200").unwrap();
    assert!((at(&ed, g.a).x - 2600.0).abs() < 1e-6, "{}", at(&ed, g.a));
}

/// A plan with a jamb guide, and a target line whose start is held on the guide.
struct TargetDemo {
    ed: Editor,
    o: drift_core::OpeningId,
    g: GuideMade,
    l: (EntityId, EntityId, EntityId),
    c: ConstraintId,
}

fn target_demo() -> TargetDemo {
    let (mut ed, o) = door_plan();
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2485.0, -50.0));
    let g = ed.proof_links()[0].guide;
    let l = line(&mut ed, v(2485.0, -4010.0), v(3000.0, -3600.0));
    let c = ed
        .add_constraints(
            "On curve",
            &[Constraint::PointOnCurve {
                point: l.1,
                curve: g.line,
            }],
        )
        .unwrap()[0];
    TargetDemo { ed, o, g, l, c }
}

/// Test 6: Remove guide takes the relations on it along (the target is free); undo brings guide
/// and relation back, live.
#[test]
fn remove_guide_undo_revives() {
    let TargetDemo {
        mut ed, o, g, l, c, ..
    } = target_demo();
    assert!(ed.remove_guide(0));
    assert_eq!(live(&ed), 0);
    assert!(ed.doc.constraint(c).is_none(), "the relation on it went");
    let start = at(&ed, l.1);
    ed.set_opening_width(o, "1200").unwrap();
    assert_eq!(at(&ed, l.1), start, "nothing follows a removed guide");
    assert!(ed.undo() && ed.undo());
    assert_eq!(live(&ed), 1, "back");
    assert!(ed.doc.constraint(c).is_some(), "with its relation");
    ed.set_opening_width(o, "1200").unwrap();
    assert!((at(&ed, g.a).x - 2600.0).abs() < 1e-6);
    assert!((at(&ed, l.1).x - 2600.0).abs() < 1e-6, "the target follows");
}

/// Test 7: A guide's ends and middle aren't snapped to: only along it.
#[test]
fn guide_ends_and_midpoint_dont_snap() {
    let TargetDemo { mut ed, g, .. } = target_demo();
    ed.sync();
    let options = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    let (a, b) = (at(&ed, g.a), at(&ed, g.b));
    for p in [
        a + v(0.0, 0.1),
        (a + b) * 0.5 + v(0.1, 20.0),
        b - v(0.1, 0.1),
    ] {
        let snap = ed.snap(p, options, |_| false).expect("a snap");
        assert_eq!(snap.kind, SnapKind::OnCurve, "at {p}: {snap:?}");
        assert_eq!(snap.entity, Some(g.line));
    }
    let mid = (a + b) * 0.5 + v(0.1, 0.0);
    let snap = ed.snap(mid, options, |_| false).expect("a snap");
    assert_ne!(snap.kind, SnapKind::Midpoint, "{snap:?}");
}

/// Test 8: A line drawn from a guide holds its end on it, and follows a width edit.
#[test]
fn line_on_guide_follows_width() {
    let (mut ed, o) = door_plan();
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2485.0, -50.0));
    let g = ed.proof_links()[0].guide;
    let mut pen = LineTool::default();
    click(&mut ed, &mut pen, v(2485.2, -4010.0));
    click(&mut ed, &mut pen, v(3000.0, -3700.0));
    pen.handle(Input::Finish, &mut ed);
    let (point, curve) = ed
        .doc
        .constraints()
        .find_map(|(_, c)| match *c {
            Constraint::PointOnCurve { point, curve } => Some((point, curve)),
            _ => None,
        })
        .expect("a PointOnCurve");
    assert_eq!(curve, g.line, "on the guide");
    let before = at(&ed, point);
    ed.set_opening_width(o, "1200").unwrap();
    let after = at(&ed, point);
    assert!(
        (after.x - before.x - 115.0).abs() < 1e-6,
        "{before} {after}"
    );
    let (a, b) = (at(&ed, g.a), at(&ed, g.b));
    assert!(
        (after - a).perp_dot((b - a).normalize()).abs() < 1e-6,
        "still on the guide: {after} {a} {b}"
    );
}

/// Test 9: Lighting both ways: a guide lights its source, a source its guides, an opening its
/// jamb guides.
#[test]
fn link_partners_both_ways() {
    let (mut ed, o) = door_plan();
    let (_, _, end) = line(&mut ed, v(500.0, 600.0), v(800.0, 600.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(800.0, 600.0));
    click(&mut ed, &mut tool, v(2485.0, -50.0));
    assert_eq!(live(&ed), 2);
    let (gp, gj) = (ed.proof_links()[0].guide, ed.proof_links()[1].guide);
    let jp = ed.link_source_id(1).unwrap();
    assert_eq!(ed.link_partners([gp.line]), [end].into());
    assert_eq!(ed.link_partners([gj.a]), [jp].into());
    assert_eq!(ed.link_partners([end]), [gp.line].into());
    assert!(ed.link_partners([jp]).contains(&gj.line));
    // A curve of the opening lights its jamb guides.
    let part = ed
        .doc
        .iter()
        .map(|(id, _)| id)
        .find(|id| ed.opening_of(*id) == Some(o) && !ed.doc.get(*id).unwrap().kind.is_point())
        .unwrap();
    assert!(ed.link_partners([part]).contains(&gj.line));
    assert!(!ed.link_partners([part]).contains(&gp.line));
}

/// Test 10: Deleting a source breaks its guide and says so; the guide stays put; undo mends it.
#[test]
fn deleting_source_breaks_and_tells() {
    let mut ed = editor();
    let (l, _, end) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(900.0, 200.0));
    let g = ed.proof_links()[0].guide;
    let was = (at(&ed, g.a), at(&ed, g.b));
    ed.selection = [l, end].into();
    ed.delete_selection();
    assert!(ed.doc.get(end).is_none());
    assert!(ed.proof_links()[0].broken);
    assert_eq!(ed.broken_guides(), vec![0]);
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("1 guide broken")),
        "{:?}",
        ed.out.notice
    );
    assert_eq!((at(&ed, g.a), at(&ed, g.b)), was, "left where it was");
    assert!(ed.undo());
    assert!(!ed.proof_links()[0].broken, "mended");
    assert!(ed.broken_guides().is_empty());
}

/// Test 11: A mark's frame: an elevation at 90° spaces guides along +x; a flipped section runs b
/// to a; Swap ends (ends swapped, flip turned) leaves it.
#[test]
fn mark_frame_u() {
    let elev = Annotation::Elevation {
        at: v(5.0, 5.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
    };
    let f = mark_frame(&elev).unwrap();
    assert!((f.u - DVec2::X).length() < 1e-12, "{}", f.u);
    assert!((f.u.perp() - f.look).length() < 1e-12);
    let section = |a: DVec2, b: DVec2, flip: bool| Annotation::Section {
        a,
        b,
        label: "A".into(),
        sheet: String::new(),
        flip,
        view: None,
    };
    let (a, b) = (v(0.0, 0.0), v(10.0, 0.0));
    assert_eq!(
        mark_frame(&section(a, b, false)).unwrap().u,
        DVec2::X,
        "a to b"
    );
    assert_eq!(
        mark_frame(&section(a, b, true)).unwrap().u,
        -DVec2::X,
        "flipped: b to a"
    );
    assert_eq!(
        mark_frame(&section(b, a, true)).unwrap().u,
        DVec2::X,
        "Swap ends leaves it"
    );
}

/// Decision 11: a dimension from a held target to the plan is refused, saying why; nothing
/// changes.
#[test]
fn a_dimension_tying_a_target_to_the_plan_is_refused() {
    let TargetDemo { mut ed, l, .. } = target_demo();
    // The wall's centreline start (plan geometry the solver can move).
    let wall_point = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Point(p) if p == DVec2::ZERO))
        .map(|(id, _)| id)
        .unwrap();
    let n = ed.doc.constraints().count();
    let err = ed
        .add_dimension(
            Constraint::Distance {
                a: wall_point,
                b: l.2,
                value: 1000.0,
            },
            None,
        )
        .unwrap_err();
    assert_eq!(err.to_string(), TIES_PLAN);
    assert_eq!(ed.doc.constraints().count(), n, "nothing added");
}

/// Decision 11: a line drawn from a plan point onto the guide that point projects is refused
/// (the proof's open problem 1), and nothing of it is left.
#[test]
fn a_line_from_a_source_onto_its_guide_is_refused() {
    let mut ed = editor();
    let (_, _, end) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(900.0, 200.0));
    let g = ed.proof_links()[0].guide;
    let before = ed.doc.iter().count();
    // From the source point itself to a point on its guide.
    ed.doc.begin();
    let p = ed.doc.add_point(at(&ed, g.a) + v(0.0, 1.0));
    ed.doc.add_line(end, p).unwrap();
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: p,
            curve: g.line,
        })
        .unwrap();
    assert!(!ed.commit("Line"));
    assert_eq!(ed.out.notice.as_deref(), Some(TIES_PLAN));
    assert_eq!(ed.doc.iter().count(), before, "rolled back");
}

/// Decision 11 leaves relations inside a target alone.
#[test]
fn relations_inside_a_target_are_allowed() {
    let TargetDemo { mut ed, l, .. } = target_demo();
    let l2 = line(&mut ed, v(2700.0, -3900.0), v(3200.0, -3500.0));
    ed.add_constraints("Parallel", &[Constraint::Parallel { a: l.0, b: l2.0 }])
        .expect("allowed");
}

/// The frame a link keeps gives the same guide as the link.
#[test]
fn link_frame_matches_the_link() {
    let TargetDemo { ed, .. } = target_demo();
    let link = &ed.proof_links()[0];
    let f: LinkFrame = link.frame();
    let p = ed.link_source_pos(0).unwrap();
    assert_eq!(f.guide_ends(p), link.guide_ends(p));
}

/// Review: after Undo took back a guide, Backspace takes back the guide still there (not the
/// undone one, doing nothing); after Backspace and Undo, the revived guide is the last again.
#[test]
fn backspace_after_undo_takes_back_the_live_guide() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(100.0, 200.0));
    click(&mut ed, &mut tool, v(900.0, 200.0));
    assert_eq!(live(&ed), 2);
    assert!(ed.undo());
    assert_eq!(live(&ed), 1);
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(live(&ed), 0, "the guide still there went");
    assert!(ed.undo());
    assert_eq!(live(&ed), 1, "back");
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(live(&ed), 0, "the revived guide is the last again");
    // Nothing left to take back: still claimed (Backspace never deletes what is picked
    // while picking), and said.
    ed.out.info = None;
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(ed.out.info.as_deref(), Some("No guide to undo"));
}

/// Review: right-click, Enter and Finish never throw the frame away. Placing from a mark, a
/// right-click and Finish leave it placing; from two points a right-click steps back as Esc
/// does. Finish while picking a mark's view ends the tool (back to Select).
#[test]
fn right_click_and_finish_keep_the_frame() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    ed.project_from = Some(START);
    let mut tool = ProjectTool::default();
    hover(&mut ed, &mut tool, v(0.0, -2000.0));
    assert_eq!(tool.stage_name(), "place");
    tool.secondary_click(&mut ed);
    assert_eq!(
        tool.stage_name(),
        "place",
        "right-click kept the mark's frame"
    );
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(tool.stage_name(), "place", "Enter kept the mark's frame");
    assert!(!ed.out.tool_done);
    // Picking a mark's view: right-click (as Enter) finishes, and the tool is done.
    click(&mut ed, &mut tool, v(0.2, -4000.0));
    assert_eq!(tool.stage_name(), "pick");
    tool.secondary_click(&mut ed);
    assert!(std::mem::take(&mut ed.out.tool_done), "back to Select");
    // From two points: right-click while placing steps back to aiming, the first point kept.
    let mut tool = ProjectTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(1000.0, 0.0));
    assert_eq!(tool.stage_name(), "place");
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(tool.stage_name(), "place", "Enter kept the frame");
    tool.secondary_click(&mut ed);
    assert_eq!(tool.stage_name(), "aim");
    assert_eq!(tool.snap_from(), Some(v(0.0, 0.0)), "the first point kept");
    // Finish while picking a two-point view aims anew; the tool isn't done.
    click(&mut ed, &mut tool, v(1000.0, 0.0));
    click(&mut ed, &mut tool, v(500.0, -3000.0));
    assert_eq!(tool.stage_name(), "pick");
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(tool.stage_name(), "aim");
    assert!(!ed.out.tool_done);
}

/// Review: right after a pick the hint doesn't say the source already has a guide (it was just
/// made), even after the pointer crosses empty canvas; back on it after another source, it
/// does.
#[test]
fn hint_after_a_pick_isnt_taken() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(900.0, 200.0));
    assert_eq!(live(&ed), 1);
    assert!(tool.hint().starts_with("Click points"), "{}", tool.hint());
    hover(&mut ed, &mut tool, v(900.0, 200.0));
    assert!(tool.hint().starts_with("Click points"), "{}", tool.hint());
    hover(&mut ed, &mut tool, v(500.0, 900.0));
    hover(&mut ed, &mut tool, v(900.0, 200.0));
    assert!(
        tool.hint().starts_with("Click points"),
        "empty canvas on the way"
    );
    hover(&mut ed, &mut tool, v(100.0, 200.0));
    hover(&mut ed, &mut tool, v(900.0, 200.0));
    assert_eq!(tool.hint(), "This point already has a guide in this view");
}

/// Review: the frame (baseline and band) stays drawn while picking, with nothing hovered.
#[test]
fn frame_stays_drawn_while_picking() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 900.0));
    let items = tool.editor_preview(&ed);
    assert!(
        items.iter().any(|i| i.kind == LineKind::Center),
        "the baseline"
    );
    assert!(
        items
            .iter()
            .filter(|i| i.kind == LineKind::Construction)
            .count()
            >= 4,
        "the band"
    );
}

/// Review: an offset drawn in the linked view (a ceiling offset up from a floor held on
/// guides) is part of the view, not the plan: a line from its end onto a guide stands.
#[test]
fn an_offset_in_the_linked_view_isnt_plan() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(100.0, 200.0));
    click(&mut ed, &mut tool, v(900.0, 200.0));
    let (g0, g1) = (ed.proof_links()[0].guide, ed.proof_links()[1].guide);
    let floor = line(&mut ed, v(100.0, -4000.0), v(900.0, -4000.0));
    ed.add_constraints(
        "On curve",
        &[
            Constraint::PointOnCurve {
                point: floor.1,
                curve: g0.line,
            },
            Constraint::PointOnCurve {
                point: floor.2,
                curve: g1.line,
            },
        ],
    )
    .expect("the floor on its guides");
    ed.offset(floor.0, 300.0, v(500.0, -3600.0))
        .expect("the ceiling");
    let end = ed
        .doc
        .offsets()
        .flat_map(|(_, o)| o.made.entities().collect::<Vec<_>>())
        .find(|id| {
            ed.doc
                .point(*id)
                .is_ok_and(|p| p.distance(v(100.0, -3700.0)) < 1e-6)
        })
        .expect("the ceiling's end");
    ed.out.notice = None;
    ed.doc.begin();
    let p = ed.doc.add_point(v(100.0, -3500.0));
    ed.doc.add_line(end, p).unwrap();
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: p,
            curve: g0.line,
        })
        .unwrap();
    assert!(ed.commit("Line"), "{:?}", ed.out.notice);
    assert_ne!(ed.out.notice.as_deref(), Some(TIES_PLAN));
}

/// Review: a user's own locked layer called "Guides" is theirs: guides go on a layer of
/// their own, known by its id.
#[test]
fn guides_layer_isnt_found_by_name() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    ed.doc.begin();
    let mine = ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Guides")
    });
    assert!(ed.commit("Layer"));
    assert_eq!(ed.guides_layer(), None);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(900.0, 200.0));
    let g = ed.proof_links()[0].guide;
    let layer = ed.doc.get(g.line).unwrap().layer;
    assert_ne!(layer, mine, "the user's layer wasn't taken over");
    assert_eq!(ed.guides_layer(), Some(layer));
    // Its making undone, the layer is gone and no longer the guides' layer.
    assert!(ed.undo());
    assert_eq!(ed.guides_layer(), None);
}

// Wall corners and faces as sources.

/// A wall along `pts` (closed: a ring back to the first), made by its centreline.
fn wall_run(ed: &mut Editor, pts: &[DVec2], closed: bool) -> WallId {
    ed.doc.begin();
    let ids: Vec<EntityId> = pts.iter().map(|p| ed.doc.add_point(*p)).collect();
    let mut ring = ids.clone();
    if closed {
        ring.push(ids[0]);
    }
    let curves: Vec<EntityId> = ring
        .windows(2)
        .map(|w| {
            let l = ed.doc.add_line(w[0], w[1]).unwrap();
            ed.doc.set_style(l, LineKind::Construction);
            l
        })
        .collect();
    let path = ed.doc.add_path(Path { curves, closed }).unwrap();
    let w = ed
        .doc
        .add_wall(Wall::new(path, WALL_T, LayerId::DEFAULT))
        .unwrap();
    assert!(ed.commit("Wall"));
    w
}

fn is_corner(s: &LinkSource) -> bool {
    matches!(s, LinkSource::Corner(_))
}

/// Each live guide's place along the frame's `u` (x for [`START`]), in link order.
fn guide_xs(ed: &Editor) -> Vec<f64> {
    ed.live_links().map(|(_, l)| at(ed, l.guide.a).x).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// A wall's free end: its corner point is a source; the click makes its guide there.
#[test]
fn wall_free_end_corner_is_a_source() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(4000.0, -50.0));
    let offered = tool.offered();
    assert_eq!(offered.len(), 1, "{offered:?}");
    assert!(
        matches!(offered[0], LinkSource::Corner(c) if c.is_end()),
        "{offered:?}"
    );
    assert!(!tool.hint().contains("can't"), "{}", tool.hint());
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    assert_eq!(live(&ed), 1, "{:?}", ed.out.notice);
    assert!(close(guide_xs(&ed)[0], 4000.0));
    assert_eq!(ed.link_source_pos(0), Some(v(4000.0, -50.0)));
    // Lit both ways: the corner point and its guide.
    let corner = ed.link_source_id(0).unwrap();
    let g = ed.proof_links()[0].guide;
    assert_eq!(ed.link_partners([g.line]), [corner].into());
    assert!(ed.link_partners([corner]).contains(&g.line));
}

/// A wall's face offers both its ends, previewed together and made in one undo step.
#[test]
fn wall_face_offers_both_ends_in_one_step() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    // The face below (y -50), the one the looker sees, mid-way.
    hover(&mut ed, &mut tool, v(2000.0, -50.0));
    let offered = tool.offered();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(offered.iter().all(is_corner), "{offered:?}");
    assert_eq!(
        tool.editor_preview(&ed)
            .iter()
            .filter(|i| i.emphasis == Emphasis::Preview
                && i.kind == LineKind::Solid
                && !matches!(i.shape, Shape::Point(_)))
            .count(),
        2,
        "two guides previewed"
    );
    click(&mut ed, &mut tool, v(2000.0, -50.0));
    assert_eq!(live(&ed), 2);
    let mut xs = guide_xs(&ed);
    xs.sort_by(f64::total_cmp);
    assert!(close(xs[0], 0.0) && close(xs[1], 4000.0), "{xs:?}");
    // Hovering the face again: both taken, nothing offered.
    hover(&mut ed, &mut tool, v(2100.0, -50.0));
    assert!(tool.offered().is_empty());
    // The face lights both its guides.
    let face = ed
        .doc
        .wall(ed.doc.walls().next().unwrap().0)
        .unwrap()
        .made
        .curves
        .iter()
        .find(|(k, _)| k.part == drift_core::Part::Right)
        .map(|(_, id)| *id)
        .unwrap();
    assert_eq!(ed.link_partners([face]).len(), 2);
    assert!(ed.undo());
    assert_eq!(live(&ed), 0, "one undo takes both");
    assert!(ed.redo());
    assert_eq!(live(&ed), 2, "one redo brings both");
}

/// A free end's cap seen end on: its two corners would give one guide, so one is offered.
#[test]
fn a_cap_seen_end_on_gives_one_guide() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(0.0, 20.0));
    assert_eq!(tool.offered().len(), 1, "{:?}", tool.offered());
    click(&mut ed, &mut tool, v(0.0, 20.0));
    assert_eq!(live(&ed), 1);
    assert!(close(guide_xs(&ed)[0], 0.0));
}

/// A room's corner: the outer and the inner corner at its faces are each a source. The
/// guides follow a thickness change and a move of the wall; undo and redo put them back.
#[test]
fn room_corner_inner_and_outer_follow_thickness_and_moves() {
    let mut ed = editor();
    let w = wall_run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
        ],
        true,
    );
    let mut tool = picking(&mut ed);
    for p in [v(-50.0, -50.0), v(50.0, 50.0)] {
        hover(&mut ed, &mut tool, p);
        let offered = tool.offered();
        assert!(
            offered.len() == 1 && matches!(offered[0], LinkSource::Corner(c) if !c.is_end()),
            "{p}: {offered:?}"
        );
        click(&mut ed, &mut tool, p);
    }
    assert_eq!(live(&ed), 2);
    assert!(close(guide_xs(&ed)[0], -50.0) && close(guide_xs(&ed)[1], 50.0));
    // Thicker: the faces move out and in.
    let before = guide_xs(&ed);
    ed.set_wall_thickness(&[w], "200").unwrap();
    let xs = guide_xs(&ed);
    assert!(close(xs[0], -100.0) && close(xs[1], 100.0), "{xs:?}");
    assert!(ed.broken_guides().is_empty());
    assert!(ed.undo());
    assert_eq!(guide_xs(&ed), before, "undo puts them back to the bit");
    assert!(ed.redo());
    assert_eq!(guide_xs(&ed), xs, "redo again");
    // Moved 300 along x, with its centreline.
    ed.selection = ed.wall_pick_set(w);
    ed.nudge(v(300.0, 0.0));
    let moved = guide_xs(&ed);
    assert!(
        close(moved[0], 200.0) && close(moved[1], 400.0),
        "{moved:?}"
    );
    assert!(ed.broken_guides().is_empty());
}

/// A door added to the wall, and a wall joined to its face in a T, leave the end corners'
/// guides where they are.
#[test]
fn a_door_and_a_tee_leave_corner_guides_alone() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2000.0, -50.0));
    assert_eq!(live(&ed), 2);
    let xs = guide_xs(&ed);
    ed.place_opening(w, 0, 1515.0).expect("a door");
    assert_eq!(guide_xs(&ed), xs, "a door moves nothing");
    assert!(ed.broken_guides().is_empty());
    // A wall from above ending on the first one's upper face.
    wall(&mut ed, v(3000.0, 2000.0), v(3000.0, 50.0));
    assert!(ed.doc.walls().count() == 2);
    assert_eq!(guide_xs(&ed), xs, "a tee moves nothing");
    assert!(ed.broken_guides().is_empty());
}

/// A jamb's corner point is still the jamb, not a wall corner.
#[test]
fn a_jamb_corner_stays_a_jamb() {
    let (mut ed, o) = door_plan();
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(2485.0, -50.0));
    assert_eq!(tool.offered(), vec![jamb(o, 1, WallFace::Right)]);
}

/// Deleting the wall breaks its corner guides, says so, and leaves them where they were;
/// undo mends them.
#[test]
fn deleting_the_wall_breaks_corner_guides() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2000.0, -50.0));
    let xs = guide_xs(&ed);
    ed.selection = ed.wall_pick_set(w);
    ed.delete_selection();
    assert!(ed.doc.wall(w).is_none());
    assert_eq!(ed.broken_guides().len(), 2);
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("2 guides broken")),
        "{:?}",
        ed.out.notice
    );
    assert_eq!(guide_xs(&ed), xs, "left where they were");
    assert!(ed.undo());
    assert!(ed.broken_guides().is_empty(), "mended");
}

/// Splitting an L-shaped run in two at its corner: every corner guide stays on its own
/// corner (the corner at the cut is still a corner between the two walls), none moves to
/// another; following goes on after the cut.
#[test]
fn splitting_a_run_keeps_corner_guides_on_their_corners() {
    let mut ed = editor();
    let w = wall_run(
        &mut ed,
        &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)],
        false,
    );
    let mut tool = picking(&mut ed);
    // The start's lower corner, the outer corner at the bend, the far end's right corner.
    for p in [v(0.0, -50.0), v(4050.0, -50.0), v(4050.0, 3000.0)] {
        click(&mut ed, &mut tool, p);
    }
    assert_eq!(live(&ed), 3, "{:?}", ed.out.notice);
    let places: Vec<DVec2> = (0..3).map(|i| ed.link_source_pos(i).unwrap()).collect();
    assert!(ed.split_wall(w, 0));
    assert_eq!(ed.doc.walls().count(), 2, "cut in two");
    for (i, was) in places.iter().enumerate() {
        let p = ed.link_source_pos(i).expect("kept");
        assert!(p.distance(*was) < 1e-6, "guide {i} jumped to {p}");
    }
    assert!(ed.broken_guides().is_empty(), "the cut keeps every corner");
    // Still following after the cut: thicker, both walls.
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    ed.set_wall_thickness(&walls, "200").unwrap();
    let xs = guide_xs(&ed);
    assert!(
        close(xs[0], 0.0) && close(xs[1], 4100.0) && close(xs[2], 4100.0),
        "{xs:?}"
    );
    // Undo the thickness and the cut: back on the one wall.
    assert!(ed.undo() && ed.undo());
    assert_eq!(ed.doc.walls().count(), 1);
    assert!(ed.broken_guides().is_empty());
}

/// Opening a ring at a corner (Split wall on a room): its segments are numbered anew, but
/// every corner guide keeps its corner, the one at the cut too, and follows on.
#[test]
fn opening_a_ring_keeps_corner_guides() {
    let mut ed = editor();
    let w = wall_run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
        ],
        true,
    );
    let mut tool = picking(&mut ed);
    // Outer corners at (4000, 0) and (0, 0).
    for p in [v(4050.0, -50.0), v(-50.0, -50.0)] {
        click(&mut ed, &mut tool, p);
    }
    assert_eq!(live(&ed), 2);
    let xs = guide_xs(&ed);
    // The ring opens at the node after segment 0: (4000, 0).
    assert!(ed.split_wall(w, 0));
    // (The open run's two ends still meet there, so it is still a corner, by the same
    // centreline curves and point.)
    assert!(ed.broken_guides().is_empty());
    assert_eq!(guide_xs(&ed), xs);
    assert_eq!(ed.link_source_pos(0), Some(v(4050.0, -50.0)));
    assert_eq!(ed.link_source_pos(1), Some(v(-50.0, -50.0)));
    ed.set_wall_thickness(&[w], "200").unwrap();
    assert_eq!(guide_xs(&ed), vec![4100.0, -100.0]);
    assert!(ed.undo() && ed.undo());
    assert!(ed.broken_guides().is_empty());
    assert_eq!(guide_xs(&ed), xs);
}

/// Decision 11 with a wall corner's guide: a line held on the guide is fine and follows the
/// wall; a relation from that line to the wall is refused, and so is a line drawn from the
/// wall's corner point onto the guide. A dimension to the corner is only a reference.
#[test]
fn a_corner_guide_target_may_not_tie_to_the_wall() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    let g = ed.proof_links()[0].guide;
    let corner = ed.link_source_id(0).unwrap();
    let l = line(&mut ed, v(4000.0, -4010.0), v(4500.0, -3600.0));
    ed.add_constraints(
        "On curve",
        &[Constraint::PointOnCurve {
            point: l.1,
            curve: g.line,
        }],
    )
    .expect("a line on a corner's guide is fine");
    let n = ed.doc.constraints().count();
    // The target's far end onto the wall's face below.
    let face = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .curves
        .iter()
        .find(|(k, _)| k.part == drift_core::Part::Right)
        .map(|(_, id)| *id)
        .unwrap();
    let err = ed
        .add_constraints(
            "On curve",
            &[Constraint::PointOnCurve {
                point: l.2,
                curve: face,
            }],
        )
        .unwrap_err();
    assert_eq!(err.to_string(), TIES_PLAN);
    assert_eq!(ed.doc.constraints().count(), n, "nothing added");
    // A dimension to the corner: a reference, holding nothing.
    let d = ed
        .add_dimension(
            Constraint::Distance {
                a: corner,
                b: l.2,
                value: 1000.0,
            },
            None,
        )
        .expect("a reference dimension");
    assert!(ed.doc.is_driven(d));
    // A line from the corner point itself onto the guide.
    let before = ed.doc.iter().count();
    ed.doc.begin();
    let p = ed.doc.add_point(at(&ed, g.a) + v(0.0, 1.0));
    ed.doc.add_line(corner, p).unwrap();
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: p,
            curve: g.line,
        })
        .unwrap();
    assert!(!ed.commit("Line"));
    assert_eq!(ed.out.notice.as_deref(), Some(TIES_PLAN));
    assert_eq!(ed.doc.iter().count(), before, "rolled back");
    // The held line follows the wall's end.
    ed.selection = ed.wall_pick_set(w);
    ed.nudge(v(250.0, 0.0));
    assert!(close(at(&ed, l.1).x, 4250.0), "{}", at(&ed, l.1));
}

/// Cutting the wall's centreline curve in two (Split on the centreline): the far end's
/// corner guide keeps its corner, never another.
#[test]
fn splitting_the_centreline_keeps_the_far_corner() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2000.0, -50.0));
    assert_eq!(live(&ed), 2);
    let places: Vec<DVec2> = (0..2).map(|i| ed.link_source_pos(i).unwrap()).collect();
    let centre = ed.wall_curves(w)[0];
    ed.split_at(centre, v(1500.0, 0.0)).expect("cut");
    assert_eq!(ed.wall_curves(w).len(), 2, "one wall, two segments");
    // (The piece that keeps the curve's id ends at the cut now: the corner at the far end
    // is found as the one segment ending at the far end's point.)
    for (i, was) in places.iter().enumerate() {
        let p = ed.link_source_pos(i).expect("kept");
        assert!(p.distance(*was) < 1e-6, "guide {i} jumped to {p}");
    }
    assert!(ed.broken_guides().is_empty(), "both corners kept");
    ed.set_wall_thickness(&[w], "300").unwrap();
    let ys: Vec<f64> = (0..2).map(|i| ed.link_source_pos(i).unwrap().y).collect();
    assert!(ys.iter().all(|y| close(*y, -150.0)), "{ys:?}");
    assert!(ed.undo() && ed.undo());
    assert!(ed.broken_guides().is_empty());
}

/// A wall joined at its free end (an L): the cap's corner was where the end's face stopped,
/// and the face now stops at the L's corner, so the guide follows it there (design §6: a
/// wall joined follows by key), unbroken; undo puts it back on the cap.
#[test]
fn joining_at_a_free_end_moves_cap_guides_to_the_faces_new_stop() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    click(&mut ed, &mut tool, v(4000.0, 50.0));
    assert_eq!(live(&ed), 2);
    let xs = guide_xs(&ed);
    // A wall on from the free end, upwards: an L.
    wall(&mut ed, v(4000.0, 0.0), v(4000.0, 3000.0));
    assert_eq!(
        ed.link_source_pos(0),
        Some(v(4050.0, -50.0)),
        "the outer corner"
    );
    assert_eq!(
        ed.link_source_pos(1),
        Some(v(3950.0, 50.0)),
        "the inner corner"
    );
    assert!(ed.broken_guides().is_empty());
    assert_eq!(guide_xs(&ed), vec![4050.0, 3950.0]);
    assert!(ed.undo());
    assert!(ed.broken_guides().is_empty());
    assert_eq!(guide_xs(&ed), xs, "undo puts them back on the cap");
}

// Review round: corner names that a cut or a style change renames.

/// A hover with the pointer's tolerance `tol` (zoomed out: a big one).
fn hover_tol(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2, tol: f64) {
    tool.handle(Input::Hover(Pointer::new(at, tol)), ed);
}

/// Where each offered source is.
fn offered_at(ed: &Editor, tool: &ProjectTool) -> Vec<DVec2> {
    tool.offered()
        .into_iter()
        .map(|s| ed.source_pos(s).unwrap())
        .collect()
}

/// Two walls that end at one point and don't join: a guide on the first one's cap corner
/// there. Cutting the first wall's centreline keeps the corner; deleting the piece that
/// ended there takes the corner away, so the guide breaks; it never moves onto the other
/// wall's cap at the same point.
#[test]
fn a_corner_guide_never_jumps_to_another_walls_corner() {
    let mut ed = editor();
    let a = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let b = wall(&mut ed, v(4000.0, 3000.0), v(4000.0, 0.0));
    assert!(ed.unjoin_walls(&[a, b]), "{:?}", ed.out.notice);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    assert_eq!(live(&ed), 1, "{:?}", ed.out.notice);
    assert_eq!(ed.link_source_pos(0), Some(v(4000.0, -50.0)));
    assert_eq!(ed.wall_of(ed.link_source_id(0).unwrap()), Some(a));
    let c = ed.wall_curves(a)[0];
    ed.split_at(c, v(3000.0, 0.0)).expect("cut");
    assert_eq!(ed.wall_curves(a).len(), 2);
    assert_eq!(
        ed.link_source_pos(0),
        Some(v(4000.0, -50.0)),
        "the cut keeps the cap"
    );
    assert!(ed.broken_guides().is_empty(), "no false break");
    // Delete the piece from the cut to the shared point.
    let piece = *ed
        .wall_curves(a)
        .iter()
        .find(|k| match ed.doc.get(**k).map(|e| e.kind) {
            Some(EntityKind::Line { a: p, b: q }) => at(&ed, p).x.max(at(&ed, q).x) > 3500.0,
            _ => false,
        })
        .expect("the piece at the shared point");
    ed.selection = [piece].into();
    ed.delete_selection();
    assert_eq!(ed.doc.walls().count(), 2);
    assert_eq!(ed.link_source_pos(0), None, "A's cap at the point is gone");
    assert_eq!(ed.broken_guides(), vec![0]);
    assert!(close(guide_xs(&ed)[0], 4000.0), "left where it was");
}

/// After a cut of the centreline, the far corner that has a guide reads as taken (by the
/// point it is now, not by its stored name): no second guide on it.
#[test]
fn a_cut_centreline_doesnt_offer_a_taken_corner_again() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    assert_eq!(live(&ed), 1);
    let centre = ed.wall_curves(w)[0];
    ed.split_at(centre, v(1500.0, 0.0)).expect("cut");
    hover(&mut ed, &mut tool, v(4000.0, -50.0));
    assert!(tool.offered().is_empty(), "{:?}", tool.offered());
    assert!(
        tool.hint().contains("already has a guide"),
        "{}",
        tool.hint()
    );
    click(&mut ed, &mut tool, v(4000.0, -50.0));
    assert_eq!(live(&ed), 1, "no duplicate");
}

/// A host wall with a T at x 3000 and a crossing wall at x 1000: guides on the T's corner
/// and the crossing's corners keep them when the host's centreline is cut, on either side.
#[test]
fn tee_and_cross_corners_survive_a_cut_of_the_host() {
    let mut ed = editor();
    let host = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    wall(&mut ed, v(3000.0, 2000.0), v(3000.0, 0.0));
    wall(&mut ed, v(1000.0, -2000.0), v(1000.0, 2000.0));
    let mut tool = picking(&mut ed);
    let corners = [v(2950.0, 50.0), v(1050.0, -50.0), v(950.0, 50.0)];
    for p in corners {
        hover(&mut ed, &mut tool, p);
        assert_eq!(tool.offered().len(), 1, "{p}: {:?}", tool.offered());
        click(&mut ed, &mut tool, p);
    }
    assert_eq!(live(&ed), 3, "{:?}", ed.out.notice);
    for cut in [2000.0, 500.0] {
        let c = ed.wall_curves(host)[0];
        ed.split_at(c, v(cut, 0.0)).expect("cut");
        for (i, was) in corners.iter().enumerate() {
            assert_eq!(ed.link_source_pos(i), Some(*was), "cut at {cut}: guide {i}");
        }
        assert!(ed.broken_guides().is_empty(), "cut at {cut}");
        // Taken still, by the point.
        hover(&mut ed, &mut tool, corners[0]);
        assert!(
            tool.offered().is_empty(),
            "cut at {cut}: {:?}",
            tool.offered()
        );
        assert!(ed.undo());
        assert!(ed.broken_guides().is_empty());
    }
}

/// A T whose stem gets another poché butts instead of joining: its corners keep their
/// places, and so do their guides; back again, still kept.
#[test]
fn a_tee_stems_poche_change_keeps_its_corner_guides() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let stem = wall(&mut ed, v(2000.0, 2000.0), v(2000.0, 0.0));
    let mut tool = picking(&mut ed);
    for p in [v(1950.0, 50.0), v(2050.0, 50.0)] {
        click(&mut ed, &mut tool, p);
    }
    assert_eq!(live(&ed), 2, "{:?}", ed.out.notice);
    assert!(ed.set_wall_poche(&[stem], None));
    assert_eq!(ed.link_source_pos(0), Some(v(1950.0, 50.0)));
    assert_eq!(ed.link_source_pos(1), Some(v(2050.0, 50.0)));
    assert!(ed.broken_guides().is_empty());
    hover(&mut ed, &mut tool, v(1950.0, 50.0));
    assert!(tool.offered().is_empty(), "taken: {:?}", tool.offered());
    assert!(ed.set_wall_poche(&[stem], Some(drift_core::FillStyle::solid())));
    assert_eq!(ed.link_source_pos(0), Some(v(1950.0, 50.0)));
    assert!(ed.broken_guides().is_empty());
}

/// Zoomed out (a big pick tolerance), the pointer on the outer face near a corner: the face
/// under it wins over the inner corner nearby, so both outer corners are offered.
#[test]
fn zoomed_out_the_face_under_the_pointer_beats_a_nearby_corner() {
    let mut ed = editor();
    wall_run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
        ],
        true,
    );
    let mut tool = picking(&mut ed);
    for tol in [5.0, 60.0, 150.0, 400.0] {
        hover_tol(&mut ed, &mut tool, v(300.0, -50.0), tol);
        let mut xs: Vec<DVec2> = offered_at(&ed, &tool);
        xs.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert_eq!(
            xs,
            vec![v(-50.0, -50.0), v(4050.0, -50.0)],
            "tol {tol}: both outer corners"
        );
    }
    // Right on a corner, the corner alone.
    hover_tol(&mut ed, &mut tool, v(-50.0, -50.0), 400.0);
    assert_eq!(offered_at(&ed, &tool), vec![v(-50.0, -50.0)]);
}

/// Hovering a face lights that face alone (drawn by the tool), not the whole wall: nothing
/// of the wall is the editor's hovered entity, so the wall isn't lit and its centreline
/// stays hidden.
#[test]
fn hovering_a_face_lights_only_that_face() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(2000.0, -50.0));
    assert_eq!(tool.offered().len(), 2);
    assert!(
        ed.hovered.is_none_or(|h| ed.wall_of(h).is_none()),
        "{:?}",
        ed.hovered
    );
    assert_eq!(ed.lit_walls().1, None, "the wall isn't lit whole");
    assert!(ed.hidden_centrelines().contains(&ed.wall_curves(w)[0]));
    let lit: Vec<Shape> = tool
        .editor_preview(&ed)
        .into_iter()
        .filter(|i| {
            i.emphasis == drift_core::Emphasis::Hovered && !matches!(i.shape, Shape::Point(_))
        })
        .map(|i| i.shape)
        .collect();
    assert_eq!(
        lit,
        vec![Shape::Line {
            a: v(0.0, -50.0),
            b: v(4000.0, -50.0)
        }],
        "the face alone"
    );
}

/// The view's frame is drawn apart from guides: its lines aren't previews (the app draws
/// them faint, under the drawing), so a guide on the frame's edge still shows.
#[test]
fn the_frame_isnt_drawn_as_guides() {
    let mut ed = editor();
    wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(2000.0, -50.0));
    let items = tool.editor_preview(&ed);
    let previews = items
        .iter()
        .filter(|i| {
            i.emphasis == drift_core::Emphasis::Preview && !matches!(i.shape, Shape::Point(_))
        })
        .count();
    // Two guides and their two leads from the corners.
    assert_eq!(previews, 4);
    assert!(
        items
            .iter()
            .filter(|i| i.emphasis == drift_core::Emphasis::Normal)
            .count()
            >= 3,
        "the frame's lines"
    );
}

/// Corner guides read the wall index once per make-up of the drawing: resolving many,
/// and moving points (a drag), reuse it.
#[test]
fn the_centre_index_is_reused() {
    let mut ed = editor();
    let w = wall(&mut ed, v(0.0, 0.0), v(4000.0, 0.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(2000.0, -50.0));
    let first = ed.centre_index();
    assert!(ed.link_source_pos(0).is_some() && ed.link_source_pos(1).is_some());
    assert!(std::rc::Rc::ptr_eq(&first, &ed.centre_index()));
    // A point moved in place (as a drag frame does): kept.
    let p = match ed.doc.get(ed.wall_curves(w)[0]).unwrap().kind {
        EntityKind::Line { b, .. } => b,
        _ => unreachable!(),
    };
    ed.doc.set_point(p, v(4100.0, 0.0)).unwrap();
    assert!(std::rc::Rc::ptr_eq(&first, &ed.centre_index()));
    // A new wall: made again.
    wall(&mut ed, v(0.0, 2000.0), v(1000.0, 2000.0));
    assert!(!std::rc::Rc::ptr_eq(&first, &ed.centre_index()));
}
