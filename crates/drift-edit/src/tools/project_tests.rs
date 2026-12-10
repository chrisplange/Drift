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
            && i.kind == LineKind::Construction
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
