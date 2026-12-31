use drift_core::{Document, EntityKind};
use drift_geom::{SnapKind, SnapOptions};

use super::*;

const TOL: f64 = 0.5;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A snapped pointer at `at`, as the canvas would produce it.
fn ptr(ed: &Editor, tool: &dyn Tool, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    if tool.wants_snap() {
        p.snap = ed.index.snap(
            at,
            SnapOptions {
                tolerance: TOL,
                grid: None,
                from: None,
            },
            |id| tool.snap_excludes(ed, id),
        );
    }
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn count(doc: &Document, pred: impl Fn(&EntityKind) -> bool) -> usize {
    doc.iter().filter(|(_, e)| pred(&e.kind)).count()
}

fn lines(doc: &Document) -> usize {
    count(doc, |k| matches!(k, EntityKind::Line { .. }))
}

fn points(doc: &Document) -> usize {
    count(doc, EntityKind::is_point)
}

#[test]
fn polyline_shares_points_and_closes_on_start() {
    let mut ed = Editor::default();
    let mut tool = LineTool::default();
    for at in [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.1, 0.2)] {
        click(&mut ed, &mut tool, at);
    }
    // The last click snapped to the start point and closed a triangle.
    assert_eq!(lines(&ed.doc), 3);
    assert_eq!(points(&ed.doc), 3);
    assert!(tool.last.is_none(), "chain finished after closing");
    // Each segment is its own undo step.
    assert!(ed.undo());
    assert_eq!(lines(&ed.doc), 2);
}

fn line_relations(ed: &Editor) -> Vec<Constraint> {
    ed.doc
        .constraints()
        .map(|(_, c)| *c)
        .filter(|c| {
            matches!(
                c,
                Constraint::Horizontal { .. } | Constraint::Vertical { .. }
            )
        })
        .collect()
}

#[test]
fn axis_locks_apply_per_segment() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    assert!(
        !tool.lock_axis(Axis::X),
        "nothing to lock before the first point"
    );
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.lock_axis(Axis::X));
    assert_eq!(tool.axis_lock(), Some((v(0.0, 0.0), Axis::X)));
    // Far off the axis: the end is projected onto it.
    click(&mut ed, &mut tool, v(30.0, 17.0));
    assert_eq!(tool.axis_lock(), None, "the lock ends with the segment");
    assert!(tool.lock_axis(Axis::Y));
    click(&mut ed, &mut tool, v(12.0, -20.0));
    // A third, unlocked segment gets no relation.
    click(&mut ed, &mut tool, v(50.0, 3.0));
    tool.handle(Input::Finish, &mut ed);
    let ends: Vec<_> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Line { a, b } => Some((ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap())),
            _ => None,
        })
        .collect();
    assert_eq!(ends[0], (v(0.0, 0.0), v(30.0, 0.0)));
    assert_eq!(ends[1], (v(30.0, 0.0), v(30.0, -20.0)));
    assert_eq!(ends[2].1, v(50.0, 3.0));
    assert!(matches!(
        line_relations(&ed)[..],
        [Constraint::Horizontal { .. }, Constraint::Vertical { .. }]
    ));
}

#[test]
fn an_axis_lock_adds_no_relation_when_automatic_relations_are_off() {
    let mut ed = Editor::default();
    assert!(!ed.prefs.auto_relations);
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.lock_axis(Axis::X));
    click(&mut ed, &mut tool, v(30.0, 17.0));
    assert!(tool.lock_axis(Axis::Y));
    // A typed length along the locked axis, too.
    let p = ptr(&ed, &tool, v(34.0, 9.0));
    tool.set_typed([Some(25.0), None]);
    tool.commit_typed(&p, &mut ed);
    tool.handle(Input::Finish, &mut ed);
    // The segments are still drawn exactly along their axes...
    let ends: Vec<_> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Line { a, b } => Some((ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap())),
            _ => None,
        })
        .collect();
    assert_eq!(ends[0], (v(0.0, 0.0), v(30.0, 0.0)));
    assert_eq!(ends[1], (v(30.0, 0.0), v(30.0, 25.0)));
    // ...but nothing holds them there: only the typed length is recorded.
    assert!(line_relations(&ed).is_empty());
}

#[test]
fn axis_lock_toggles_and_works_with_typed_lengths() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(10.0, 10.0));
    tool.lock_axis(Axis::Y);
    tool.lock_axis(Axis::Y);
    assert_eq!(tool.axis_lock(), None, "pressing the key again unlocks");
    tool.lock_axis(Axis::X);
    tool.lock_axis(Axis::Y);
    assert_eq!(
        tool.axis_lock().map(|l| l.1),
        Some(Axis::Y),
        "the other key switches"
    );
    // Pointer below and to the side: a typed length goes straight down.
    let p = ptr(&ed, &tool, v(14.0, 2.0));
    tool.set_typed([Some(25.0), None]);
    tool.commit_typed(&p, &mut ed);
    let b = ed
        .doc
        .iter()
        .find_map(|(_, e)| match e.kind {
            EntityKind::Line { b, .. } => Some(b),
            _ => None,
        })
        .unwrap();
    assert_eq!(ed.doc.point(b).unwrap(), v(10.0, -15.0));
    assert!(matches!(
        line_relations(&ed)[..],
        [Constraint::Vertical { .. }]
    ));
}

#[test]
fn a_locked_end_lines_up_with_a_snapped_point() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let marker = ed.doc.add_point(v(40.0, 25.0));
    ed.commit("Point");
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    tool.lock_axis(Axis::X);
    let p = ptr(&ed, &tool, v(40.1, 25.1)); // snaps to the marker point
    assert_eq!(p.pos(), v(40.0, 0.0));
    assert_eq!(p.snapped_point(), None, "an off-axis point isn't reused");
    assert_eq!(p.guide.unwrap().from[1], Some(v(40.0, 25.0)));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!(ed.doc.contains(marker));
    assert_eq!(points(&ed.doc), 3);
}

/// A selected line from (0, 0) to (10, 0) and an unselected one ending at (30, 20):
/// (editor, selected line's end points).
fn grab_fixture() -> (Editor, [EntityId; 2]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    let c = ed.doc.add_point(v(50.0, 50.0));
    let d = ed.doc.add_point(v(30.0, 20.0));
    ed.doc.add_line(c, d).unwrap();
    ed.commit("Setup");
    ed.selection = [line].into();
    (ed, [a, b])
}

fn grab(ed: &mut Editor, tool: &mut SelectTool, at: DVec2) {
    let p = ptr(ed, tool, at);
    assert!(tool.key(ToolKey::G, Some(&p), ed));
    assert!(tool.is_modal());
}

fn hover(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
}

fn ends(ed: &Editor, [a, b]: [EntityId; 2]) -> [DVec2; 2] {
    [ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap()]
}

#[test]
fn grab_follows_the_pointer_and_confirms_in_one_undo_step() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(5.0, 0.0));
    hover(&mut ed, &mut tool, v(8.0, 3.0));
    assert_eq!(ends(&ed, pts), [v(3.0, 3.0), v(13.0, 3.0)], "live preview");
    click(&mut ed, &mut tool, v(8.0, 3.0));
    assert!(!tool.is_modal());
    assert_eq!(ends(&ed, pts), [v(3.0, 3.0), v(13.0, 3.0)]);
    assert!(ed.undo());
    assert_eq!(ends(&ed, pts), [v(0.0, 0.0), v(10.0, 0.0)]);
}

#[test]
fn grab_takes_axis_locks_and_typed_offsets() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::Y, None, &mut ed));
    assert_eq!(tool.fields(), ["Distance"]);
    hover(&mut ed, &mut tool, v(9.0, 7.0));
    assert_eq!(ends(&ed, pts)[0], v(0.0, 7.0), "locked to Y");
    tool.set_typed([Some(-4.25), None]);
    let p = ptr(&ed, &tool, v(9.0, 7.0));
    tool.commit_typed(&p, &mut ed);
    assert_eq!(ends(&ed, pts), [v(0.0, -4.25), v(10.0, -4.25)]);

    // Unlocked: dX and dY.
    grab(&mut ed, &mut tool, v(5.0, 0.0));
    assert_eq!(tool.fields(), ["dX", "dY"]);
    tool.set_typed([Some(0.1), Some(0.2)]);
    let p = ptr(&ed, &tool, v(40.0, 40.0));
    tool.commit_typed(&p, &mut ed);
    assert_eq!(ends(&ed, pts)[1], v(10.0 + 0.1, -4.25 + 0.2));
}

#[test]
fn grab_from_a_picked_base_point_lands_exactly_on_a_snap() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(4.0, 1.0));
    hover(&mut ed, &mut tool, v(20.0, 9.0));
    assert!(tool.key(ToolKey::B, None, &mut ed));
    // Picking the base point puts the geometry back and can snap to the selection's own end.
    hover(&mut ed, &mut tool, v(10.1, 0.1));
    assert_eq!(ends(&ed, pts), [v(0.0, 0.0), v(10.0, 0.0)]);
    click(&mut ed, &mut tool, v(10.1, 0.1));
    assert!(tool.is_modal(), "picking the base doesn't place the move");
    // Moving snaps to the other line's end, but not to the moving line.
    hover(&mut ed, &mut tool, v(30.2, 19.9));
    click(&mut ed, &mut tool, v(30.2, 19.9));
    assert_eq!(ends(&ed, pts), [v(20.0, 20.0), v(30.0, 20.0)]);
}

#[test]
fn cancelling_a_grab_restores_the_geometry() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(5.0, 0.0));
    hover(&mut ed, &mut tool, v(25.0, 13.0));
    assert!(tool.cancel(&mut ed));
    assert!(!tool.is_modal());
    assert_eq!(ends(&ed, pts), [v(0.0, 0.0), v(10.0, 0.0)]);
    // The selection survives the cancel.
    assert!(!ed.selection.is_empty());
    // No move was recorded: one undo removes the setup itself.
    assert!(ed.undo());
    assert_eq!(ed.doc.iter().count(), 0);
    // G with nothing selected only explains.
    let p = ptr(&ed, &tool, v(0.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    assert!(!tool.is_modal());
    assert!(ed.out.notice.take().is_some());
}

/// The single arc in the document: (centre, start, end) positions.
/// Line A from (0, 0) to (100, 0), slightly tilted, and line B standing on it from A's
/// midpoint, 50 long, with B ⟂ A; nothing fixed. A is selected: (editor, A's ends, B's ends).
fn tee_fixture() -> (Editor, [EntityId; 2], [EntityId; 2]) {
    let u = DVec2::from_angle(0.3);
    let mut ed = Editor::default();
    ed.doc.begin();
    let a0 = ed.doc.add_point(v(0.0, 0.0));
    let a1 = ed.doc.add_point(u * 100.0);
    let a = ed.doc.add_line(a0, a1).unwrap();
    let b0 = ed.doc.add_point(u * 50.0);
    let b1 = ed.doc.add_point(u * 50.0 + u.perp() * 50.0);
    let b = ed.doc.add_line(b0, b1).unwrap();
    ed.doc
        .add_constraint(Constraint::Midpoint { point: b0, line: a })
        .unwrap();
    ed.doc
        .add_constraint(Constraint::Perpendicular { a, b })
        .unwrap();
    ed.commit("Setup");
    ed.selection = [a].into();
    (ed, [a0, a1], [b0, b1])
}

#[test]
fn moving_a_line_carries_the_line_on_it_without_stretching_it() {
    // #90: B hangs from A's midpoint. Moving A drags B's foot along; B mustn't stretch to
    // keep its far end still, but follow at its length (it may turn).
    let (mut ed, a, b) = tee_fixture();
    let mut tool = SelectTool::default();
    let start = ends(&ed, a)[0].lerp(ends(&ed, a)[1], 0.25);
    grab(&mut ed, &mut tool, start);
    for i in 1..=20 {
        let t = f64::from(i) / 20.0;
        hover(&mut ed, &mut tool, start + v(150.0, 100.0) * t);
        let [b0, b1] = ends(&ed, b);
        assert!(((b1 - b0).length() - 50.0).abs() < 1e-3, "live: {b0} {b1}");
    }
    click(&mut ed, &mut tool, start + v(150.0, 100.0));
    let [a0, a1] = ends(&ed, a);
    let [b0, b1] = ends(&ed, b);
    assert!(((a1 - a0).length() - 100.0).abs() < 1e-6, "A moved rigidly");
    assert!(
        ((b1 - b0).length() - 50.0).abs() < 1e-3,
        "B keeps its length: {}",
        (b1 - b0).length()
    );
    // The relations still hold.
    assert!(
        (b0 - (a0 + a1) / 2.0).length() < 1e-6,
        "B's foot at A's midpoint"
    );
    assert!(
        (a1 - a0).normalize().dot((b1 - b0).normalize()).abs() < 1e-6,
        "B ⟂ A"
    );
}

#[test]
fn a_carried_line_still_stretches_where_its_relations_say() {
    // Keeping the length is only a preference: with its far end fixed, B has to stretch.
    let (mut ed, a, b) = tee_fixture();
    let far = ends(&ed, b)[1];
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Fix {
            point: b[1],
            at: far,
        })
        .unwrap();
    ed.commit("Fix");
    let mut tool = SelectTool::default();
    let start = ends(&ed, a)[0];
    grab(&mut ed, &mut tool, start);
    let shift = (far - ends(&ed, b)[0]).normalize() * -20.0;
    hover(&mut ed, &mut tool, start + shift);
    click(&mut ed, &mut tool, start + shift);
    let [b0, b1] = ends(&ed, b);
    assert!((b1 - far).length() < 1e-9, "B's far end stays fixed");
    assert!(((b1 - b0).length() - 70.0).abs() < 1e-6, "{b0} {b1}");
    // A lands exactly where it was moved.
    assert!((ends(&ed, a)[0] - (start + shift)).length() < 1e-6);
}

#[test]
fn dragging_an_end_still_stretches_its_line() {
    // Keeping lengths is for lines carried along by a move: grabbing an end reshapes its line.
    let (mut ed, _, b) = tee_fixture();
    let [_, far] = b;
    ed.selection = [far].into();
    let at = ends(&ed, b)[1];
    let out = (at - ends(&ed, b)[0]).normalize() * 30.0;
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, at);
    hover(&mut ed, &mut tool, at + out);
    click(&mut ed, &mut tool, at + out);
    let [b0, b1] = ends(&ed, b);
    assert!(((b1 - b0).length() - 80.0).abs() < 1e-3, "{b0} {b1}");
}

fn the_arc(ed: &Editor) -> (EntityId, [DVec2; 3]) {
    let arcs: Vec<_> = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Arc { center, start, end } => {
                Some((id, [center, start, end].map(|q| ed.doc.point(q).unwrap())))
            }
            _ => None,
        })
        .collect();
    assert_eq!(arcs.len(), 1, "expected one arc");
    arcs[0]
}

fn close(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-9
}

#[test]
fn three_point_arc_bulges_through_the_third_point() {
    for (third, center, start, end) in [
        // Above the chord: counter-clockwise from the end back to the start.
        (v(10.0, 5.0), v(10.0, -7.5), v(20.0, 0.0), v(0.0, 0.0)),
        // Below: counter-clockwise from the start.
        (v(10.0, -5.0), v(10.0, 7.5), v(0.0, 0.0), v(20.0, 0.0)),
    ] {
        let mut ed = Editor::default();
        let mut tool = ThreePointArcTool::default();
        click(&mut ed, &mut tool, v(0.0, 0.0));
        click(&mut ed, &mut tool, v(20.0, 0.0));
        click(&mut ed, &mut tool, third);
        let (_, [c, s, e]) = the_arc(&ed);
        assert!(
            close(c, center) && close(s, start) && close(e, end),
            "{c} {s} {e}"
        );
        assert!(!tool.is_busy());
    }
}

#[test]
fn three_point_arc_takes_typed_values_and_refuses_collinear_points() {
    let mut ed = with_auto_relations();
    let mut tool = ThreePointArcTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = ptr(&ed, &tool, v(3.0, 1.0));
    tool.set_typed([Some(20.0), Some(0.0)]);
    tool.commit_typed(&p, &mut ed);
    // Collinear third point: refused, still waiting.
    click(&mut ed, &mut tool, v(40.0, 0.0));
    assert!(ed.out.notice.take().is_some());
    assert!(tool.is_busy());
    // Typed radius, bulging towards the pointer (above).
    let p = ptr(&ed, &tool, v(8.0, 30.0));
    tool.set_typed([Some(12.5), None]);
    tool.commit_typed(&p, &mut ed);
    let (arc, [c, ..]) = the_arc(&ed);
    assert!(close(c, v(10.0, -7.5)), "{c}");
    assert!(ed.doc.constraints().any(|(_, k)| *k
        == Constraint::Radius {
            curve: arc,
            value: 12.5
        }));
}

/// A line from (0, 0) to (10, 0): (editor, its end point).
fn line_end_fixture() -> (Editor, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    (ed, b)
}

fn tangents(ed: &Editor) -> usize {
    ed.doc
        .constraints()
        .filter(|(_, c)| matches!(c, Constraint::Tangent { .. }))
        .count()
}

#[test]
fn tangent_arcs_continue_lines_and_chain() {
    let (mut ed, end) = line_end_fixture();
    ed.prefs.auto_relations = true;
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(10.1, 0.1)); // snaps to the line's end
    assert_eq!(tool.chain_end(), Some(end));
    click(&mut ed, &mut tool, v(20.0, 10.0));
    let (_, [c, s, e]) = the_arc(&ed);
    // Leaves along +X, turning left: a quarter circle about (10, 10).
    assert!(close(c, v(10.0, 10.0)) && close(s, v(10.0, 0.0)) && close(e, v(20.0, 10.0)));
    assert_eq!(tangents(&ed), 1);
    // Chained: the next arc leaves the first one's end going up, and turns right.
    click(&mut ed, &mut tool, v(30.0, 20.0));
    let centers: Vec<DVec2> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Arc { center, .. } => Some(ed.doc.point(center).unwrap()),
            _ => None,
        })
        .collect();
    assert!(
        centers.iter().any(|c| close(*c, v(30.0, 10.0))),
        "{centers:?}"
    );
    assert_eq!(tangents(&ed), 2);
    assert!(ed.analysis().conflicts.is_empty());
    tool.handle(Input::Finish, &mut ed);
    assert!(!tool.is_busy());
}

#[test]
fn tangent_arc_takes_a_typed_radius_and_sweep() {
    let (mut ed, _) = line_end_fixture();
    ed.prefs.auto_relations = true;
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(10.0, 0.0));
    let p = ptr(&ed, &tool, v(14.0, 3.0));
    tool.set_typed([Some(5.0), Some(-90.0)]); // right turn
    tool.commit_typed(&p, &mut ed);
    let (arc, [c, s, e]) = the_arc(&ed);
    assert!(close(c, v(10.0, -5.0)), "{c}");
    // Clockwise from the line's end, so stored counter-clockwise from the far end.
    assert!(close(s, v(15.0, -5.0)) && close(e, v(10.0, 0.0)), "{s} {e}");
    assert!(ed.doc.constraints().any(|(_, k)| *k
        == Constraint::Radius {
            curve: arc,
            value: 5.0
        }));
}

/// #500: Space cycles a chained arc tangent, reverse tangent, free and back to tangent,
/// and the hint names the mode. Space does nothing before the arc has a start.
#[test]
fn tangent_arc_space_cycles_its_mode() {
    let (mut ed, _) = line_end_fixture();
    let mut tool = TangentArcTool::default();
    assert!(!tool.key(ToolKey::Space, None, &mut ed));
    click(&mut ed, &mut tool, v(10.0, 0.0));
    assert_eq!(tool.mode, ArcMode::Tangent);
    assert!(tool.hint().starts_with("Tangent arc"));
    for (mode, hint) in [
        (ArcMode::Reverse, "Reverse tangent arc"),
        (ArcMode::Free, "Free arc"),
        (ArcMode::Tangent, "Tangent arc"),
    ] {
        assert!(tool.key(ToolKey::Space, None, &mut ed));
        assert_eq!(tool.mode, mode);
        assert!(tool.hint().starts_with(hint), "{}", tool.hint());
    }
}

/// #500: reverse tangent leaves back along the line, so the arc to the same point bulges
/// the other way round the same circle; it is still tangent, and the next arc in the chain
/// is reverse tangent too.
#[test]
fn reverse_tangent_arc_bulges_the_other_way_and_is_remembered() {
    let (mut ed, _) = line_end_fixture();
    ed.prefs.auto_relations = true;
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(10.0, 0.0));
    tool.key(ToolKey::Space, None, &mut ed);
    // The preview is the reverse arc at once: a quarter turn from the line's end.
    let p = ptr(&ed, &tool, v(0.0, 10.0));
    assert!(tool.preview(Some(&p)).len() == 3);
    click(&mut ed, &mut tool, v(0.0, 10.0));
    let (_, [c, s, e]) = the_arc(&ed);
    // Clockwise from (10, 0) about (10, 10): stored counter-clockwise from (0, 10). The
    // tangent arc to the same point would go three quarters of the way round.
    assert!(close(c, v(10.0, 10.0)), "{c}");
    assert!(close(s, v(0.0, 10.0)) && close(e, v(10.0, 0.0)), "{s} {e}");
    assert_eq!(tangents(&ed), 1);
    assert!(ed.analysis().conflicts.is_empty());
    assert_eq!(tool.mode, ArcMode::Reverse);
    assert!(tool.is_busy());
}

/// #500: a free arc takes its end, then a point it passes through, and makes no tangent
/// relation; the chain goes on, still free.
#[test]
fn free_arc_takes_an_end_and_a_through_point_without_tangency() {
    let (mut ed, end) = line_end_fixture();
    ed.prefs.auto_relations = true;
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(10.0, 0.0));
    tool.key(ToolKey::Space, None, &mut ed);
    tool.key(ToolKey::Space, None, &mut ed);
    assert_eq!(tool.mode, ArcMode::Free);
    assert!(tool.fields().is_empty());
    click(&mut ed, &mut tool, v(30.0, 0.0));
    assert_eq!(count(&ed.doc, |k| matches!(k, EntityKind::Arc { .. })), 0);
    assert!(tool.hint().contains("passes through"));
    // Through (20, 10): a half circle about (20, 0) over the top, from (10, 0) to (30, 0).
    click(&mut ed, &mut tool, v(20.0, 10.0));
    let (arc, [c, s, e]) = the_arc(&ed);
    assert!(close(c, v(20.0, 0.0)), "{c}");
    assert!(close(s, v(30.0, 0.0)) && close(e, v(10.0, 0.0)), "{s} {e}");
    assert_eq!(tangents(&ed), 0);
    let EntityKind::Arc { end: joined, .. } = ed.doc.get(arc).unwrap().kind else {
        panic!("not an arc")
    };
    assert_eq!(joined, end, "the arc starts on the line's end");
    assert_eq!(tool.mode, ArcMode::Free);
    assert!(tool.chain_end().is_some_and(|p| p != end));
}

#[test]
fn tangent_arc_needs_a_curve_end_to_start_from() {
    let mut ed = Editor::default();
    ed.doc.begin();
    ed.doc.add_point(v(0.0, 0.0));
    ed.commit("Point");
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(!tool.is_busy());
    assert!(ed.out.notice.take().is_some());
}

#[test]
fn starting_a_line_on_an_existing_end_point_connects_to_it() {
    let mut ed = Editor::default();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.0));
    tool.handle(Input::Finish, &mut ed);
    click(&mut ed, &mut tool, v(10.2, 0.1)); // snaps to the end point
    click(&mut ed, &mut tool, v(10.0, 5.0));
    assert_eq!(lines(&ed.doc), 2);
    assert_eq!(points(&ed.doc), 3);
}

#[test]
fn rectangle_is_four_connected_lines_in_one_undo_step() {
    let mut ed = Editor::default();
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(30.0, 20.0));
    assert_eq!((lines(&ed.doc), points(&ed.doc)), (4, 4));
    assert_eq!(ed.bounds().max, v(30.0, 20.0));
    assert!(ed.undo());
    assert!(ed.doc.is_empty());
}

#[test]
fn press_drag_release_draws_a_circle() {
    let mut ed = Editor::default();
    let mut tool = CircleTool::default();
    let m = Modifiers::default();
    let start = ptr(&ed, &tool, v(5.0, 5.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    let end = ptr(&ed, &tool, v(8.0, 9.0));
    tool.handle(Input::Drag(end), &mut ed);
    tool.handle(Input::DragEnd(end, m), &mut ed);
    let (_, circle) = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. }))
        .unwrap();
    assert_eq!(
        circle.kind,
        EntityKind::Circle {
            center: drift_core::EntityId(1),
            radius: 5.0
        }
    );
}

#[test]
fn arc_direction_follows_the_pointer() {
    for (path, expect_ccw) in [
        (vec![v(7.0, 7.0), v(0.0, 10.0)], true), // up and over: counter-clockwise
        (vec![v(7.0, -7.0), v(0.0, -10.0)], false), // down: clockwise
    ] {
        let mut ed = Editor::default();
        let mut tool = ArcTool::default();
        click(&mut ed, &mut tool, v(0.0, 0.0));
        click(&mut ed, &mut tool, v(10.0, 0.0));
        for at in &path[..path.len() - 1] {
            let p = ptr(&ed, &tool, *at);
            tool.handle(Input::Hover(p), &mut ed);
        }
        click(&mut ed, &mut tool, *path.last().unwrap());
        let (id, _) = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Arc { .. }))
            .unwrap();
        let Some(Shape::Arc { start, sweep, .. }) = ed.doc.shape(id) else {
            panic!()
        };
        assert!((sweep - PI / 2.0).abs() < 1e-9, "quarter arc, got {sweep}");
        let expected_start = if expect_ccw { 0.0 } else { -PI / 2.0 };
        assert!((start - expected_start).abs() < 1e-9, "start {start}");
    }
}

#[test]
fn select_click_box_and_move() {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(10.0, 10.0));
    let mut sel = SelectTool::default();
    let m = Modifiers::default();

    // Click the bottom edge.
    click(&mut ed, &mut sel, v(3.0, 0.1));
    assert_eq!(ed.selection.len(), 1);

    // Window-select everything (drag right).
    let a = ptr(&ed, &sel, v(-1.0, -1.0));
    sel.handle(Input::DragStart(a, m), &mut ed);
    let b = ptr(&ed, &sel, v(11.0, 11.0));
    sel.handle(Input::Drag(b), &mut ed);
    sel.handle(Input::DragEnd(b, m), &mut ed);
    assert_eq!(ed.selection.len(), 4);

    // Drag an edge: the whole selection moves as one undo step.
    let grab = ptr(&ed, &sel, v(5.0, 0.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let to = ptr(&ed, &sel, v(8.0, 4.0));
    sel.handle(Input::Drag(to), &mut ed);
    sel.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(ed.bounds().min, v(3.0, 4.0));
    assert!(ed.undo());
    assert_eq!(ed.bounds().min, v(0.0, 0.0));
}

#[test]
fn dragging_an_end_point_onto_another_joins_them() {
    let mut ed = Editor::default();
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(0.0, 0.0));
    click(&mut ed, &mut line, v(10.0, 0.0));
    line.handle(Input::Finish, &mut ed);
    click(&mut ed, &mut line, v(20.0, 0.0));
    click(&mut ed, &mut line, v(20.0, 10.0));
    assert_eq!(points(&ed.doc), 4);

    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &sel, v(20.0, 0.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let to = ptr(&ed, &sel, v(10.3, 0.2)); // snaps onto the first line's end
    sel.handle(Input::Drag(to), &mut ed);
    sel.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(points(&ed.doc), 3, "points merged");
    assert!(ed.undo());
    assert_eq!(points(&ed.doc), 4);
}

/// A line's end dropped on its other end, a corner of an offset chain: the offset had a point
/// that wasn't a number, and the drawing couldn't be saved.
#[test]
fn an_end_dropped_on_the_corner_of_an_offset_chain_leaves_only_numbers() {
    for merge in [true, false] {
        let mut ed = Editor::default();
        let mut line = LineTool::default();
        for at in [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0)] {
            click(&mut ed, &mut line, at);
        }
        line.handle(Input::Finish, &mut ed);
        let first = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .map(|(id, _)| id)
            .unwrap();
        ed.offset(first, 5.0, v(50.0, 5.0)).unwrap();

        let mut sel = SelectTool::default();
        let m = Modifiers::default();
        let at = |ed: &Editor, sel: &SelectTool, y: f64| {
            let mut p = ptr(ed, sel, v(100.0, y));
            p.merge = merge;
            p
        };
        let grab = at(&ed, &sel, 50.0);
        sel.handle(Input::DragStart(grab, m), &mut ed);
        for y in [30.0, 10.0, 0.0] {
            let to = at(&ed, &sel, y);
            sel.handle(Input::Drag(to), &mut ed);
        }
        let drop = at(&ed, &sel, 0.0);
        sel.handle(Input::DragEnd(drop, m), &mut ed);
        let squeezed = ed.doc.iter().any(
            |(id, _)| matches!(ed.doc.shape(id), Some(drift_core::Shape::Line { a, b }) if a == b),
        );
        assert!(squeezed, "merge {merge}: the end went onto the corner");
        assert_eq!(ed.doc.first_non_finite(), None, "merge {merge}");
    }
}

/// A guide's end dropped on another line's end stays where it is, joined to nothing, and the
/// other line's end dropped on it joins it (PR #725's review: the drop's merge, outside any
/// solve, put the guide's end at the other line's).
#[test]
fn a_drop_never_moves_a_guide() {
    let mut ed = Editor::default();
    let mut line = LineTool::default();
    for (a, b) in [(v(0.0, 0.0), v(0.0, 20.0)), (v(30.0, 20.0), v(60.0, 25.0))] {
        click(&mut ed, &mut line, a);
        click(&mut ed, &mut line, b);
        line.handle(Input::Finish, &mut ed);
    }
    let guide = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .unwrap();
    ed.doc.set_constants([guide]);
    let shape = ed.doc.shape(guide);
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    for (from, to, left) in [
        (v(0.0, 20.0), v(30.0, 20.0), 4),
        (v(30.0, 20.0), v(0.0, 20.0), 3),
    ] {
        let grab = ptr(&ed, &sel, from);
        sel.handle(Input::DragStart(grab, m), &mut ed);
        let to = ptr(&ed, &sel, to);
        sel.handle(Input::Drag(to), &mut ed);
        sel.handle(Input::DragEnd(to, m), &mut ed);
        assert_eq!(ed.doc.shape(guide), shape, "dropped from {from}");
        assert_eq!(points(&ed.doc), left, "dropped from {from}");
    }
}

/// A pointer as the app makes it with Auto merge off (and Ctrl not held).
fn ptr_no_merge(ed: &Editor, tool: &dyn Tool, at: DVec2) -> Pointer {
    let mut p = ptr(ed, tool, at);
    p.merge = false;
    p
}

fn click_no_merge(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr_no_merge(ed, tool, at);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

#[test]
fn without_auto_merge_an_open_path_end_dropped_on_a_rectangle_corner_stays_its_own() {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(10.0, 10.0));
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(20.0, 0.0));
    click(&mut ed, &mut line, v(30.0, 0.0));
    line.handle(Input::Finish, &mut ed);
    let before = points(&ed.doc);
    let constraints = ed.doc.constraints().count();

    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr_no_merge(&ed, &sel, v(20.0, 0.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let to = ptr_no_merge(&ed, &sel, v(10.2, 10.1)); // snaps onto the corner
    assert!(to.snapped_point().is_some());
    assert!(sel.joins_points());
    assert_eq!(to.merge_point(), None);
    sel.handle(Input::Drag(to), &mut ed);
    sel.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(points(&ed.doc), before, "nothing merged");
    assert_eq!(
        ed.doc.constraints().count(),
        constraints,
        "nothing attached"
    );
    // It landed on the corner all the same.
    let ends: Vec<DVec2> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| ed.doc.point(id).ok())
        .filter(|at| at.distance(v(10.0, 10.0)) < 1e-6)
        .collect();
    assert_eq!(ends.len(), 2, "the corner and the dropped end, apart");
}

#[test]
fn without_auto_merge_a_line_drawn_from_a_corner_is_its_own_but_still_closes_its_loop() {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(10.0, 10.0));
    let rect_points = points(&ed.doc);
    let mut line = LineTool::default();
    for at in [v(10.0, 10.0), v(20.0, 10.0), v(20.0, 20.0), v(10.1, 10.1)] {
        click_no_merge(&mut ed, &mut line, at);
    }
    // Three new points: the chain's start is its own (not the corner), and the last
    // click closed the loop on that start.
    assert_eq!(points(&ed.doc), rect_points + 3);
    assert!(line.last.is_none(), "chain closed");
}

#[test]
fn escape_during_move_restores_geometry() {
    let mut ed = Editor::default();
    let mut tool = CircleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(5.0, 0.0));
    let before = ed.doc.clone();
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &sel, v(5.0, 0.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    sel.handle(Input::Drag(ptr(&ed, &sel, v(15.0, 3.0))), &mut ed);
    assert_ne!(ed.doc, before);
    assert!(sel.cancel(&mut ed));
    assert_eq!(ed.doc, before);
    assert!(!ed.history.can_undo() || ed.history.undo_label() == Some("Circle"));
}

// ---- M3: automatic relations, typed input, Smart Dimension ----

fn constraints(ed: &Editor) -> Vec<Constraint> {
    ed.doc.constraints().map(|(_, c)| *c).collect()
}

fn with_auto_relations() -> Editor {
    Editor::new(Document::new())
}

#[test]
fn near_horizontal_line_snaps_and_gets_a_relation() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.3)); // within tolerance of horizontal
    let (_, line) = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .unwrap();
    let EntityKind::Line { a, b } = line.kind else {
        panic!("not a line")
    };
    assert_eq!(ed.doc.point(b).unwrap().y, ed.doc.point(a).unwrap().y);
    assert!(matches!(
        constraints(&ed)[..],
        [Constraint::Horizontal { .. }]
    ));
    // Without automatic relations the line is still drawn straight, but unconstrained.
    let mut ed = Editor::default();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.3));
    assert_eq!(ed.doc.constraint_count(), 0);
}

#[test]
fn typed_length_and_angle_make_an_exact_dimensioned_line() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    tool.set_typed([Some(25.0), Some(90.0)]);
    let p = ptr(&ed, &tool, v(3.0, 3.0));
    tool.commit_typed(&p, &mut ed);
    assert_eq!(lines(&ed.doc), 1);
    let end = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) if p != v(0.0, 0.0) => Some(p),
            _ => None,
        })
        .next()
        .unwrap();
    assert_eq!(end, v(0.0, 25.0));
    assert!(
        ed.doc
            .iter()
            .any(|(_, e)| e.kind == EntityKind::Point(v(0.0, 0.0)))
    );
    let cs = constraints(&ed);
    assert!(cs.iter().any(|c| matches!(c, Constraint::Vertical { .. })));
    assert!(
        cs.iter()
            .any(|c| matches!(c, Constraint::Distance { value, .. } if *value == 25.0))
    );
    // The chain continues from the new end.
    assert!(tool.is_busy());
}

#[test]
fn typed_coordinates_place_points_exactly() {
    let mut ed = Editor::default();
    let mut tool = PointTool::default();
    tool.set_typed([Some(12.5), Some(-3.25)]);
    let p = ptr(&ed, &tool, v(100.0, 100.0));
    tool.commit_typed(&p, &mut ed);
    let (_, point) = ed.doc.iter().next().unwrap();
    assert_eq!(point.kind, EntityKind::Point(v(12.5, -3.25)));
}

#[test]
fn rectangle_is_constrained_square_and_typed_size_is_dimensioned() {
    let mut ed = with_auto_relations();
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    tool.set_typed([Some(40.0), Some(25.0)]);
    let p = ptr(&ed, &tool, v(10.0, 10.0));
    tool.commit_typed(&p, &mut ed);
    assert_eq!(ed.bounds().max, v(40.0, 25.0));
    let cs = constraints(&ed);
    assert_eq!(
        cs.iter()
            .filter(|c| matches!(c, Constraint::Horizontal { .. }))
            .count(),
        2
    );
    assert_eq!(
        cs.iter()
            .filter(|c| matches!(c, Constraint::Vertical { .. }))
            .count(),
        2
    );
    assert_eq!(
        cs.iter()
            .filter(|c| matches!(c, Constraint::Distance { .. }))
            .count(),
        2
    );
    // Only the position is left free.
    assert_eq!(ed.analysis().dof, Some(2));
}

#[test]
fn smart_dimension_picks_the_type_from_the_label_position() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 5.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let mut tool = DimensionTool::default();
    let on_line = v(2.0, 1.0); // on the line, away from its midpoint

    // Label above the line, within its x range: horizontal distance.
    click(&mut ed, &mut tool, on_line);
    click(&mut ed, &mut tool, v(5.0, 20.0));
    assert!(matches!(
        constraints(&ed)[..],
        [Constraint::HorizontalDistance { value, .. }] if value == 10.0
    ));
    let id = ed.out.pending_edit.take().expect("value editor requested");
    assert_eq!(ed.doc.placement(id), Some(v(0.0, 17.5)));

    // Label to the right, within its y range: vertical distance.
    click(&mut ed, &mut tool, on_line);
    click(&mut ed, &mut tool, v(30.0, 2.0));
    assert!(matches!(
        constraints(&ed)[1],
        Constraint::VerticalDistance { value, .. } if value == 5.0
    ));

    // Now the length is implied: an aligned dimension is refused as redundant.
    click(&mut ed, &mut tool, on_line);
    click(&mut ed, &mut tool, v(12.0, -4.0));
    assert_eq!(ed.doc.constraint_count(), 2);
    assert!(
        ed.out
            .notice
            .take()
            .is_some_and(|n| n.contains("already implied"))
    );
    // ...and offered as a driven dimension instead.
    let (driven, placement) = ed.out.pending_driven.take().expect("driven prompt");
    assert!(matches!(driven, Constraint::Distance { .. }));
    let id = ed.add_driven_dimension(driven, placement).unwrap();
    assert!(ed.doc.is_driven(id));
    assert!((driven.value().unwrap() - 125f64.sqrt()).abs() < 1e-9);
}

#[test]
fn smart_dimension_angles_diameters_and_point_line_distances() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let o = ed.doc.add_point(v(0.0, 0.0));
    let x = ed.doc.add_point(v(20.0, 0.0));
    let y = ed.doc.add_point(v(10.0, 10.0));
    let l1 = ed.doc.add_line(o, x).unwrap();
    let l2 = ed.doc.add_line(o, y).unwrap();
    let c = ed.doc.add_point(v(50.0, 0.0));
    let circle = ed.doc.add_circle(c, 4.0).unwrap();
    let q = ed.doc.add_point(v(30.0, 7.0));
    ed.commit("Setup");
    let mut tool = DimensionTool::default();

    click(&mut ed, &mut tool, v(14.0, 0.0)); // on l1
    click(&mut ed, &mut tool, v(7.0, 7.0)); // on l2
    click(&mut ed, &mut tool, v(8.0, 3.0)); // place
    assert!(constraints(&ed).iter().any(|c| matches!(c,
        Constraint::Angle { a, b, degrees } if *a == l1 && *b == l2 && (degrees - 45.0).abs() < 1e-9)));

    click(&mut ed, &mut tool, v(54.0, 0.0)); // on the circle
    click(&mut ed, &mut tool, v(60.0, 6.0));
    assert!(constraints(&ed).iter().any(|cc| matches!(cc,
        Constraint::Diameter { curve, value } if *curve == circle && *value == 8.0)));

    click(&mut ed, &mut tool, v(30.0, 7.0)); // the point
    click(&mut ed, &mut tool, v(16.0, 0.0)); // l1
    click(&mut ed, &mut tool, v(35.0, 3.0));
    assert!(constraints(&ed).iter().any(|cc| matches!(cc,
        Constraint::PointLineDistance { point, line, value } if *point == q && *line == l1 && *value == 7.0)));
}

// ---- Midpoints ----

/// A horizontal line 0..20 and a separate slanted line; returns (base, base midpoint pos,
/// slanted line's end points).
fn midpoint_fixture() -> (Editor, EntityId, [EntityId; 2]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(20.0, 0.0));
    let base = ed.doc.add_line(a, b).unwrap();
    let c = ed.doc.add_point(v(13.0, 6.0));
    let d = ed.doc.add_point(v(25.0, 14.0));
    ed.doc.add_line(c, d).unwrap();
    ed.commit("Setup");
    (ed, base, [c, d])
}

#[test]
fn midpoints_can_be_hovered_picked_and_constrained() {
    let (mut ed, base, [c, _]) = midpoint_fixture();
    let mut sel = SelectTool::default();
    let near_mid = v(10.1, 0.1);
    sel.handle(Input::Hover(ptr(&ed, &sel, near_mid)), &mut ed);
    assert_eq!(ed.hovered_midpoint, Some(base));
    assert_eq!(ed.hovered, None);
    click(&mut ed, &mut sel, near_mid);
    assert_eq!(ed.selected_midpoints, [base].into());
    // Shift-click the other line's end point.
    let p = ptr(&ed, &sel, v(13.1, 6.1));
    sel.handle(
        Input::Click(
            p,
            Modifiers {
                shift: true,
                ..Default::default()
            },
        ),
        &mut ed,
    );
    assert_eq!(ed.selection, [c].into());
    let midpoint = ed
        .relation_options()
        .into_iter()
        .find(|o| o.label == "Midpoint")
        .expect("Midpoint offered");
    ed.add_constraints("Midpoint", &midpoint.constraints)
        .unwrap();
    // Nothing is fixed, so the smallest change moves both: check the relation holds.
    let EntityKind::Line { a, b } = ed.doc.get(base).unwrap().kind else {
        panic!("not a line")
    };
    let mid = (ed.doc.point(a).unwrap() + ed.doc.point(b).unwrap()) * 0.5;
    // (To the solver's bar, 1e-9 of a quarter of the part's size, some 30 mm here: where the
    // solve keeps the lines' shapes it stops there.)
    assert!((ed.doc.point(c).unwrap() - mid).length() < 1e-9 * 30.0 / 4.0);
    // Esc clears both kinds of selection.
    assert!(sel.cancel(&mut ed));
    assert!(ed.selection.is_empty() && ed.selected_midpoints.is_empty());
}

#[test]
fn starting_a_line_on_a_midpoint_adds_the_relation() {
    let (mut ed, base, _) = midpoint_fixture();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(10.1, 0.2)); // snaps to the base's midpoint
    click(&mut ed, &mut tool, v(10.0, -15.0));
    let Some(Constraint::Midpoint { point, line }) = ed
        .doc
        .constraints()
        .map(|(_, c)| *c)
        .find(|c| matches!(c, Constraint::Midpoint { .. }))
    else {
        panic!("no midpoint relation")
    };
    assert_eq!(line, base);
    // Dragging the base (weighting its points, as the select tool does) carries the new
    // line's start along with its midpoint.
    let EntityKind::Line { a, b } = ed.doc.get(base).unwrap().kind else {
        panic!("not a line")
    };
    let dragged: Vec<Param> = [a, b].into_iter().flat_map(Param::point).collect();
    ed.doc.begin();
    assert!(ed.drag(&[base], v(4.0, 0.0), &dragged));
    ed.commit("Move");
    let mid = (ed.doc.point(a).unwrap() + ed.doc.point(b).unwrap()) * 0.5;
    assert!((mid - v(14.0, 0.0)).length() < 1e-5, "{mid}");
    assert!((ed.doc.point(point).unwrap() - mid).length() < 1e-9);
}

/// A circle of radius 10 at the origin: (editor, circle).
fn circle_fixture() -> (Editor, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let circle = ed.doc.add_circle(c, 10.0).unwrap();
    ed.commit("Circle");
    (ed, circle)
}

fn on_curve_relations(ed: &Editor) -> Vec<(EntityId, EntityId)> {
    ed.doc
        .constraints()
        .filter_map(|(_, c)| match *c {
            Constraint::PointOnCurve { point, curve } => Some((point, curve)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_line_ending_on_a_curve_stays_on_it() {
    let (mut ed, circle) = circle_fixture();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(30.0, 0.0));
    click(&mut ed, &mut tool, v(6.1, 8.1)); // near (6, 8) on the circle
    tool.handle(Input::Finish, &mut ed);
    let [(point, curve)] = on_curve_relations(&ed)[..] else {
        panic!("expected one on-curve relation")
    };
    assert_eq!(curve, circle);
    assert!((ed.doc.point(point).unwrap().length() - 10.0).abs() < 1e-9);
    // Growing the circle carries the end along.
    ed.doc.begin();
    let _ = ed.doc.add_constraint(Constraint::Radius {
        curve: circle,
        value: 15.0,
    });
    ed.commit("Radius");
    let EntityKind::Circle { center, radius } = ed.doc.get(circle).unwrap().kind else {
        panic!("not a circle")
    };
    // (Within the solver's bar: a billionth of a quarter of the sketch's size.)
    assert!((radius - 15.0).abs() < 1e-7);
    let from_centre = ed.doc.point(point).unwrap() - ed.doc.point(center).unwrap();
    assert!((from_centre.length() - 15.0).abs() < 1e-7);

    // Without automatic relations the point is only placed there.
    let (mut ed, _) = circle_fixture();
    ed.prefs.auto_relations = false;
    let mut tool = LineTool::default();
    let mut p = ptr(&ed, &tool, v(30.0, 0.0));
    p.relations = false;
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let mut p = ptr(&ed, &tool, v(6.1, 8.1));
    p.relations = false;
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!(on_curve_relations(&ed).is_empty());
}

#[test]
fn dropping_a_point_on_a_curve_constrains_it() {
    let (mut ed, circle) = circle_fixture();
    ed.doc.begin();
    let p = ed.doc.add_point(v(20.0, 20.0));
    ed.commit("Point");
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &sel, v(20.0, 20.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let to = ptr(&ed, &sel, v(-6.1, 8.1));
    assert_eq!(to.on_curve(), Some(circle));
    sel.handle(Input::Drag(to), &mut ed);
    sel.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(on_curve_relations(&ed), [(p, circle)]);
    assert!((ed.doc.point(p).unwrap().length() - 10.0).abs() < 1e-9);
}

#[test]
fn dropping_an_end_point_on_a_midpoint_constrains_it() {
    let (mut ed, base, [c, _]) = midpoint_fixture();
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &sel, v(13.0, 6.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let to = ptr(&ed, &sel, v(10.2, 0.2));
    assert_eq!(to.midpoint_of(), Some(base));
    sel.handle(Input::Drag(to), &mut ed);
    sel.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(ed.doc.point(c).unwrap(), v(10.0, 0.0));
    assert!(ed.doc.constraints().any(|(_, k)| *k
        == Constraint::Midpoint {
            point: c,
            line: base
        }));
}

#[test]
fn smart_dimension_measures_to_midpoints() {
    // Base 0..20 on the x axis (midpoint (10, 0)); a second line from (13, 6) to (25, 14),
    // midpoint (19, 10).
    let (mut ed, base, [c, _]) = midpoint_fixture();
    let other = ed
        .doc
        .iter()
        .find(|(id, e)| matches!(e.kind, EntityKind::Line { .. }) && *id != base)
        .map(|(id, _)| id)
        .unwrap();
    let mut tool = DimensionTool::default();
    let base_mid = v(10.1, 0.1);

    // Midpoint -> point, label above both (inside their x range): horizontal distance.
    click(&mut ed, &mut tool, base_mid);
    assert_eq!(
        ed.selected_midpoints,
        [base].into(),
        "picked midpoint is marked"
    );
    click(&mut ed, &mut tool, v(13.1, 6.1));
    click(&mut ed, &mut tool, v(11.0, 20.0));
    assert!(constraints(&ed).contains(&Constraint::HorizontalDistance {
        a: base,
        b: c,
        value: 3.0
    }));
    assert!(
        ed.selected_midpoints.is_empty(),
        "pick marks cleared after placing"
    );

    // Midpoint -> midpoint, aligned.
    click(&mut ed, &mut tool, base_mid);
    click(&mut ed, &mut tool, v(19.05, 10.05));
    click(&mut ed, &mut tool, v(25.0, -5.0)); // outside both ranges: aligned
    let expected = v(10.0, 0.0).distance(v(19.0, 10.0));
    assert!(constraints(&ed).iter().any(|k| matches!(k,
        Constraint::Distance { a, b, value } if *a == base && *b == other
            && (value - expected).abs() < 1e-12)));

    // Midpoint -> another line: perpendicular distance.
    click(&mut ed, &mut tool, v(19.05, 10.05)); // other's midpoint
    click(&mut ed, &mut tool, v(4.0, 0.0)); // the base line (away from its midpoint)
    click(&mut ed, &mut tool, v(25.0, 5.0));
    assert!(constraints(&ed).iter().any(|k| matches!(k,
        Constraint::PointLineDistance { point, line, value } if *point == other
            && *line == base && (value - 10.0).abs() < 1e-12)));
}

#[test]
fn panel_offers_distances_to_selected_midpoints() {
    let (mut ed, base, [c, _]) = midpoint_fixture();
    ed.selected_midpoints = [base].into();
    ed.selection = [c].into();
    let labels: Vec<_> = ed.dimension_options().iter().map(|o| o.label).collect();
    assert_eq!(
        labels,
        ["Distance", "Horizontal distance", "Vertical distance"]
    );
    let distance = &ed.dimension_options()[0].constraints[0];
    assert_eq!(distance.value(), Some(v(10.0, 0.0).distance(v(13.0, 6.0))));
}

// ----- Modify tools -------------------------------------------------------------------------

/// Lines between point pairs, committed as one step.
fn modify_fixture(lines: &[(DVec2, DVec2)]) -> (Editor, Vec<EntityId>) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let ids = lines
        .iter()
        .map(|(a, b)| {
            let pa = ed.doc.add_point(*a);
            let pb = ed.doc.add_point(*b);
            ed.doc.add_line(pa, pb).unwrap()
        })
        .collect();
    ed.commit("Setup");
    (ed, ids)
}

fn line_ends(ed: &Editor, id: EntityId) -> (DVec2, DVec2) {
    match ed.doc.shape(id) {
        Some(Shape::Line { a, b }) => (a, b),
        other => panic!("{other:?}"),
    }
}

#[test]
fn trim_tool_previews_and_trims_pieces() {
    let (mut ed, ids) = modify_fixture(&[
        (v(0.0, 0.0), v(30.0, 0.0)),
        (v(10.0, -5.0), v(10.0, 5.0)),
        (v(20.0, -5.0), v(20.0, 5.0)),
    ]);
    let mut tool = TrimTool::default();
    let p = ptr(&ed, &tool, v(15.0, 0.2));
    tool.handle(Input::Hover(p), &mut ed);
    let removal = tool.editor_preview(&ed);
    assert!(
        matches!(removal[..], [SketchItem { shape: Shape::Line { a, b }, emphasis: Emphasis::Remove, .. }]
        if a == v(10.0, 0.0) && b == v(20.0, 0.0))
    );
    click(&mut ed, &mut tool, v(15.0, 0.2));
    assert_eq!(line_ends(&ed, ids[0]), (v(0.0, 0.0), v(10.0, 0.0)));
    // Drag across the two verticals below the bar: both lower pieces go.
    let m = Modifiers::default();
    let start = ptr(&ed, &tool, v(8.0, -3.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    for x in [10.0, 15.0, 20.0] {
        let p = ptr(&ed, &tool, v(x, -3.0));
        tool.handle(Input::Drag(p), &mut ed);
    }
    tool.handle(Input::DragEnd(ptr(&ed, &tool, v(22.0, -3.0)), m), &mut ed);
    assert_eq!(line_ends(&ed, ids[1]).0, v(10.0, 0.0));
    assert_eq!(line_ends(&ed, ids[2]).0, v(20.0, 0.0));
}

#[test]
fn extend_and_split_tools() {
    let (mut ed, ids) =
        modify_fixture(&[(v(0.0, 0.0), v(5.0, 0.0)), (v(10.0, -5.0), v(10.0, 5.0))]);
    let mut tool = ExtendTool::default();
    let p = ptr(&ed, &tool, v(4.0, 0.1));
    tool.handle(Input::Hover(p), &mut ed);
    assert!(
        matches!(tool.preview(None)[..], [SketchItem { shape: Shape::Line { a, b }, .. }]
        if a == v(5.0, 0.0) && b == v(10.0, 0.0))
    );
    click(&mut ed, &mut tool, v(4.0, 0.1));
    assert_eq!(line_ends(&ed, ids[0]).1, v(10.0, 0.0));
    let mut split = SplitTool::default();
    click(&mut ed, &mut split, v(10.0, 2.0));
    assert_eq!(lines(&ed.doc), 3);
}

/// Drag the Trim tool from `from` to `to` in steps of 5 along x.
fn drag_trim(ed: &mut Editor, tool: &mut TrimTool, from: DVec2, to: DVec2) {
    let m = Modifiers::default();
    let start = ptr(ed, tool, from);
    tool.handle(Input::DragStart(start, m), ed);
    let steps = ((to.x - from.x) / 5.0).abs().ceil().max(1.0) as usize;
    for k in 1..=steps {
        let p = ptr(ed, tool, from.lerp(to, k as f64 / steps as f64));
        tool.handle(Input::Drag(p), ed);
    }
    tool.handle(Input::DragEnd(ptr(ed, tool, to), m), ed);
}

/// A bar along y = 0 and three uprights crossing it.
fn bar_and_uprights() -> (Editor, Vec<EntityId>) {
    modify_fixture(&[
        (v(0.0, 0.0), v(40.0, 0.0)),
        (v(10.0, -5.0), v(10.0, 5.0)),
        (v(20.0, -5.0), v(20.0, 5.0)),
        (v(30.0, -5.0), v(30.0, 5.0)),
    ])
}

#[test]
fn a_drag_trim_is_one_undo_step() {
    let (mut ed, ids) = bar_and_uprights();
    let before = geometry(&ed);
    let depth = ed.history.undo_depth();
    let mut tool = TrimTool::default();
    // It starts on the first upright's lower piece and crosses the other two.
    drag_trim(&mut ed, &mut tool, v(10.0, -3.0), v(32.0, -3.0));
    for &id in &ids[1..] {
        assert_eq!(line_ends(&ed, id).0.y, 0.0, "{id}'s lower piece went");
    }
    assert_eq!(ed.history.undo_depth(), depth + 1, "one step");
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.starts_with("Trim: 3 pieces")),
        "{:?}",
        ed.out.info
    );
    assert!(ed.undo());
    assert_eq!(geometry(&ed), before, "one Ctrl+Z brings every piece back");
}

/// #312: a drag across pieces says what each trim did (a relation taken off) in its summary,
/// shown plainly; it isn't lost to the summary.
#[test]
fn a_drag_trim_keeps_what_its_trims_said() {
    let (mut ed, ids) = bar_and_uprights();
    // The first upright held equal to a line apart: trimmed shorter, that comes off.
    ed.doc.begin();
    let a = ed.doc.add_point(v(50.0, -5.0));
    let b = ed.doc.add_point(v(50.0, 5.0));
    let apart = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.add_constraints(
        "Equal",
        &[Constraint::Equal {
            a: ids[1],
            b: apart,
        }],
    )
    .unwrap();
    let mut tool = TrimTool::default();
    drag_trim(&mut ed, &mut tool, v(10.0, -3.0), v(32.0, -3.0));
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    let said = ed.out.info.take().unwrap_or_default();
    assert!(said.starts_with("Trim: 3 pieces"), "{said}");
    assert!(said.contains("took off a relation"), "{said}");
}

#[test]
fn a_drag_trim_reports_the_pieces_it_skipped() {
    let (mut ed, ids) = bar_and_uprights();
    // A circle cut once only (a line ending inside it) can't be trimmed.
    ed.doc.begin();
    let c = ed.doc.add_point(v(20.0, -20.0));
    ed.doc.add_circle(c, 4.0).unwrap();
    let a = ed.doc.add_point(v(20.0, -30.0));
    let b = ed.doc.add_point(v(20.0, -21.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Circle");
    let before = geometry(&ed);
    let depth = ed.history.undo_depth();
    let mut tool = TrimTool::default();
    // Across the circle's top, where nothing cuts it but the line's crossing below.
    drag_trim(&mut ed, &mut tool, v(14.0, -19.0), v(26.0, -19.0));
    assert_eq!(
        ed.history.undo_depth(),
        depth,
        "nothing was trimmed: no step"
    );
    assert_eq!(geometry(&ed), before);
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("2 pieces weren't trimmed")
                && n.contains("crossed in two places to trim a piece; it's crossed in 1 here")),
        "{:?}",
        ed.out.notice
    );
    assert_eq!(line_ends(&ed, ids[1]), (v(10.0, -5.0), v(10.0, 5.0)));
}

/// Every entity as it is (points with their positions).
fn geometry(ed: &Editor) -> Vec<(EntityId, EntityKind)> {
    ed.doc.iter().map(|(id, e)| (id, e.kind)).collect()
}

/// Two overlapping circles and a long line across both.
fn circles_and_line() -> (Editor, [EntityId; 3]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let ca = ed.doc.add_circle(a, 10.0).unwrap();
    let b = ed.doc.add_point(v(12.0, 0.0));
    let cb = ed.doc.add_circle(b, 10.0).unwrap();
    let p = ed.doc.add_point(v(-20.0, 0.0));
    let q = ed.doc.add_point(v(32.0, 0.0));
    let line = ed.doc.add_line(p, q).unwrap();
    ed.commit("Setup");
    (ed, [ca, cb, line])
}

fn arc_ends(ed: &Editor, id: EntityId) -> [DVec2; 2] {
    match ed.doc.get(id).map(|e| e.kind) {
        Some(EntityKind::Arc { start, end, .. }) => {
            [ed.doc.point(start).unwrap(), ed.doc.point(end).unwrap()]
        }
        other => panic!("{other:?}"),
    }
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

/// Trim cuts against every curve, whatever is picked (as a power trim): picking the two
/// circles doesn't stop the line across them from cutting, the selection is left alone, and
/// Esc just leaves the tool.
#[test]
fn trim_cuts_against_every_curve_whatever_is_picked() {
    let (mut ed, [ca, cb, _]) = circles_and_line();
    ed.selection = [ca, cb].into();
    let mut tool = TrimTool::default();
    tool.handle(Input::Hover(ptr(&ed, &tool, v(0.0, 30.0))), &mut ed);
    assert!(!tool.hint().contains("picked"), "{}", tool.hint());
    click(&mut ed, &mut tool, v(9.0, 19f64.sqrt()));
    // Only up to the line: the piece between the other circle and the line went.
    let ends = arc_ends(&ed, ca);
    assert!(ends.iter().any(|p| near(*p, v(10.0, 0.0))), "{ends:?}");
    assert_eq!(ed.selection, [ca, cb].into(), "the selection is left alone");
    assert!(!tool.cancel(&mut ed), "Esc leaves the tool");
}

#[test]
fn with_nothing_picked_everything_cuts() {
    let (mut ed, [ca, ..]) = circles_and_line();
    let mut tool = TrimTool::default();
    click(&mut ed, &mut tool, v(9.0, 19f64.sqrt()));
    // Only up to the line: the piece between the other circle and the line went.
    let ends = arc_ends(&ed, ca);
    assert!(ends.iter().any(|p| near(*p, v(10.0, 0.0))), "{ends:?}");
}

#[test]
fn a_selection_with_no_curves_is_nothing_picked() {
    let (mut ed, ids) = bar_and_uprights();
    let point = ed.doc.get(ids[0]).and_then(|e| e.kind.ends()).unwrap()[0];
    ed.selection = [point].into();
    let mut tool = TrimTool::default();
    click(&mut ed, &mut tool, v(15.0, 0.2));
    assert_eq!(line_ends(&ed, ids[0]), (v(0.0, 0.0), v(10.0, 0.0)));
    assert!(!tool.hint().contains("picked"));
}

/// Extend reaches the next curve in its way, whatever is picked (as Trim): picking a farther
/// line doesn't make it the boundary, the selection is left alone, and Esc just leaves the
/// tool.
#[test]
fn extend_reaches_the_next_curve_whatever_is_picked() {
    let (mut ed, ids) = modify_fixture(&[
        (v(0.0, 0.0), v(5.0, 0.0)),
        (v(10.0, -5.0), v(10.0, 5.0)),
        (v(20.0, -5.0), v(20.0, 5.0)),
    ]);
    ed.selection = [ids[0], ids[2]].into();
    let mut tool = ExtendTool::default();
    tool.handle(Input::Hover(ptr(&ed, &tool, v(4.0, 0.1))), &mut ed);
    assert!(!tool.hint().contains("picked"), "{}", tool.hint());
    click(&mut ed, &mut tool, v(4.0, 0.1));
    assert_eq!(line_ends(&ed, ids[0]).1, v(10.0, 0.0), "to the nearer line");
    assert_eq!(
        ed.selection,
        [ids[0], ids[2]].into(),
        "the selection is left alone"
    );
    assert!(!tool.cancel(&mut ed), "Esc leaves the tool");
}

/// Two lines meeting at the origin.
fn corner_fixture() -> Editor {
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(20.0, 0.0));
    let b = ed.doc.add_point(v(0.0, 10.0));
    ed.doc.add_line(p, a).unwrap();
    ed.doc.add_line(p, b).unwrap();
    ed.commit("Corner");
    ed
}

#[test]
fn fillet_and_chamfer_tools_use_typed_sizes() {
    let mut ed = corner_fixture();
    let mut tool = FilletTool::default();
    tool.set_typed([Some(4.0), None]);
    let p = ptr(&ed, &tool, v(0.1, 0.1));
    tool.commit_typed(&p, &mut ed);
    tool.handle(Input::Hover(p), &mut ed);
    assert!(
        matches!(tool.editor_preview(&ed)[..], [SketchItem { shape: Shape::Arc { radius, .. }, .. }]
        if (radius - 4.0).abs() < 1e-12)
    );
    // The first click picks the corner (sizing begins at the last radius); a second click
    // without moving applies it.
    click(&mut ed, &mut tool, v(0.1, 0.1));
    assert!(tool.is_modal() && arcs(&ed.doc) == 0);
    click(&mut ed, &mut tool, v(0.1, 0.1));
    assert!(!tool.is_busy());
    let arc = ed
        .doc
        .iter()
        .find_map(|(_, e)| match e.kind {
            EntityKind::Arc { center, .. } => Some(ed.doc.point(center).unwrap()),
            _ => None,
        })
        .expect("a fillet arc");
    assert!(arc.distance(v(4.0, 4.0)) < 1e-9);
    // Not a corner: explained.
    click(&mut ed, &mut tool, v(10.0, 0.0));
    assert!(ed.out.notice.take().is_some());

    let mut ed = corner_fixture();
    let mut tool = ChamferTool::default();
    tool.set_typed([Some(2.0), None]);
    let p = ptr(&ed, &tool, v(0.0, 0.0));
    tool.commit_typed(&p, &mut ed);
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert_eq!(lines(&ed.doc), 3);
    assert!(
        !ed.doc
            .iter()
            .any(|(_, e)| e.kind == EntityKind::Point(v(0.0, 0.0)))
    );
}

#[test]
fn fillet_and_chamfer_size_with_the_pointer_in_steps() {
    let radius = |ed: &Editor| {
        ed.doc.iter().find_map(|(id, e)| match e.kind {
            EntityKind::Arc { .. } => match ed.doc.shape(id) {
                Some(Shape::Arc { radius, .. }) => Some(radius),
                _ => None,
            },
            _ => None,
        })
    };
    let mut ed = corner_fixture();
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    // The arc passes under the pointer: at a right angle its middle is r(sqrt 2 - 1) from
    // the corner, so 1.3 mm out is a radius near 3.14, stepped to a round 3.
    let p = ptr(&ed, &tool, v(0.92, 0.92));
    assert!(p.snap.is_none(), "no snapping while sizing");
    tool.handle(Input::Hover(p), &mut ed);
    let shown = tool.editor_preview(&ed);
    assert!(
        matches!(shown[..], [SketchItem { shape: Shape::Arc { radius, .. }, .. }]
            if (radius - 3.0).abs() < 1e-9),
        "{shown:?}"
    );
    assert_eq!(tool.measurement(&p).as_deref(), Some("R 3.000 mm"));
    // Alt sizes freely; far out, the size stops where the shorter line runs out.
    let mut free = ptr(&ed, &tool, v(0.92, 0.92));
    free.alt = true;
    tool.handle(Input::Hover(free), &mut ed);
    let r = match tool.editor_preview(&ed)[..] {
        [
            SketchItem {
                shape: Shape::Arc { radius, .. },
                ..
            },
        ] => radius,
        _ => panic!("a preview"),
    };
    assert!((r - 0.92 * 2f64.sqrt() / (2f64.sqrt() - 1.0)).abs() < 1e-9);
    let far = ptr(&ed, &tool, v(40.0, 40.0));
    tool.handle(Input::Hover(far), &mut ed);
    assert!(!tool.editor_preview(&ed).is_empty(), "still fits the lines");
    // Esc leaves the corner alone; the tool stays.
    assert!(tool.cancel(&mut ed));
    assert!(radius(&ed).is_none() && !tool.is_modal());
    // Press on the corner, drag out and release: one gesture. The radius is remembered.
    let p = ptr(&ed, &tool, v(0.0, 0.0));
    tool.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
    let p = ptr(&ed, &tool, v(1.5, 1.5));
    tool.handle(Input::Drag(p), &mut ed);
    tool.handle(Input::DragEnd(p, Modifiers::default()), &mut ed);
    assert!((radius(&ed).unwrap() - 5.0).abs() < 1e-9);
    assert_eq!(tool.measurement(&p).as_deref(), Some("R 5.000 mm"));
    // A radius typed while sizing goes on that corner.
    let mut ed = corner_fixture();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    tool.set_typed([Some(2.5), None]);
    let p = ptr(&ed, &tool, v(3.0, 3.0));
    tool.commit_typed(&p, &mut ed);
    assert!((radius(&ed).unwrap() - 2.5).abs() < 1e-9);

    // The chamfer's cut passes under the pointer: both distances the same round number.
    let mut ed = corner_fixture();
    let mut tool = ChamferTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = ptr(&ed, &tool, v(1.45, 1.45));
    tool.handle(Input::Hover(p), &mut ed);
    click(&mut ed, &mut tool, v(1.45, 1.45));
    let cut = ed
        .doc
        .iter()
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Line { a, b }) if a.x != b.x && a.y != b.y => Some((a, b)),
            _ => None,
        })
        .next()
        .expect("the chamfer");
    let (on_x, on_y) = if cut.0.y == 0.0 { cut } else { (cut.1, cut.0) };
    assert!(on_x.distance(v(3.0, 0.0)) < 1e-9 && on_y.distance(v(0.0, 3.0)) < 1e-9);
}

/// The corner fixture, filleted at radius 4: the arc, and a point on its middle.
fn filleted_fixture(relations: bool) -> (Editor, EntityId, DVec2) {
    let mut ed = corner_fixture();
    ed.prefs.auto_relations = relations;
    let corner = ed
        .doc
        .iter()
        .find(|(_, e)| e.kind == EntityKind::Point(v(0.0, 0.0)))
        .map(|(id, _)| id)
        .unwrap();
    let arc = ed.fillet(corner, 4.0).unwrap();
    let middle = v(4.0, 4.0) - DVec2::splat(4.0 / 2f64.sqrt());
    (ed, arc, middle)
}

/// The fillet arc's centre and radius, and the far ends of the two lines.
fn fillet_state(ed: &Editor, arc: EntityId) -> (DVec2, f64, Vec<DVec2>) {
    let Some(Shape::Arc { center, radius, .. }) = ed.doc.shape(arc) else {
        panic!("an arc");
    };
    let mut far: Vec<DVec2> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Line { a, b }) => Some(if a.length() > b.length() { a } else { b }),
            _ => None,
        })
        .collect();
    far.sort_by(|a, b| a.x.total_cmp(&b.x));
    (center, radius, far)
}

#[test]
fn a_fillet_is_resized_in_place() {
    for relations in [false, true] {
        let (mut ed, arc, middle) = filleted_fixture(relations);
        let relations_before = ed.doc.constraint_count();
        assert!(ed.fillet_at(arc).is_some());
        // The fillet tool on a fillet that is already there: sizing starts from its radius.
        let mut tool = FilletTool::default();
        let p = ptr(&ed, &tool, middle);
        tool.handle(Input::Hover(p), &mut ed);
        assert_eq!(ed.hovered, Some(arc), "the fillet lights up");
        click(&mut ed, &mut tool, middle);
        assert!(tool.is_modal());
        assert_eq!(tool.measurement(&p).as_deref(), Some("R 4.000 mm"));
        // Out to where a radius-5 arc would pass, and click.
        let p = ptr(&ed, &tool, v(1.5, 1.5));
        tool.handle(Input::Hover(p), &mut ed);
        assert!(
            matches!(tool.editor_preview(&ed)[..], [SketchItem { shape: Shape::Arc { radius, .. }, .. }]
                if (radius - 5.0).abs() < 1e-9)
        );
        click(&mut ed, &mut tool, v(1.5, 1.5));
        assert!(!tool.is_busy());
        // The arc is still tangent to both lines, which haven't turned or moved their far
        // ends; no relation was added, and a radius dimension took the new value.
        let (centre, radius, far) = fillet_state(&ed, arc);
        assert!(centre.distance(v(5.0, 5.0)) < 1e-7 && (radius - 5.0).abs() < 1e-7);
        assert_eq!(far, vec![v(0.0, 10.0), v(20.0, 0.0)]);
        assert_eq!(ed.doc.constraint_count(), relations_before);
        assert_eq!(lines(&ed.doc), 2);
        assert_eq!(arcs(&ed.doc), 1);
        if relations {
            assert!(ed.doc.constraints().any(
                |(_, c)| matches!(c, Constraint::Radius { value, .. } if (*value - 5.0).abs() < 1e-9)
            ));
            assert!(ed.analysis().conflicts.is_empty());
        }
        // One undo step.
        ed.undo();
        assert!((fillet_state(&ed, arc).1 - 4.0).abs() < 1e-9);

        // With the select tool, dragging the arc does the same.
        let mut select = SelectTool::default();
        let p = ptr(&ed, &select, middle);
        select.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
        for at in [v(1.0, 1.0), v(0.7, 0.7), v(0.85, 0.85)] {
            let p = ptr(&ed, &select, at);
            select.handle(Input::Drag(p), &mut ed);
        }
        let p = ptr(&ed, &select, v(0.85, 0.85));
        select.handle(Input::DragEnd(p, Modifiers::default()), &mut ed);
        let (centre, radius, far) = fillet_state(&ed, arc);
        assert!((radius - 3.0).abs() < 1e-7, "{radius}");
        assert!(centre.distance(v(3.0, 3.0)) < 1e-7);
        assert_eq!(far, vec![v(0.0, 10.0), v(20.0, 0.0)]);
        ed.undo();
        assert!((fillet_state(&ed, arc).1 - 4.0).abs() < 1e-9);
        // A radius the lines have no room for is refused, with nothing changed.
        assert!(ed.refillet(arc, 12.0).is_err());
        assert!((fillet_state(&ed, arc).1 - 4.0).abs() < 1e-9);
    }
}

#[test]
fn an_arc_that_is_not_a_fillet_is_left_to_the_usual_tools() {
    // An arc on its own, and one that meets a line at an angle.
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(5.0, 0.0));
    let b = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    assert!(ed.fillet_at(arc).is_none());
    ed.doc.begin();
    let far_a = ed.doc.add_point(v(12.0, 3.0));
    let far_b = ed.doc.add_point(v(-6.0, 5.0));
    ed.doc.add_line(a, far_a).unwrap();
    ed.doc.add_line(b, far_b).unwrap();
    ed.commit("Lines");
    assert!(ed.fillet_at(arc).is_none(), "the first line isn't tangent");
    assert!(ed.refillet(arc, 2.0).is_err());
}

#[test]
fn a_chamfer_is_resized_in_place_and_corners_can_be_put_back() {
    let corner_point = |ed: &Editor| {
        ed.doc
            .iter()
            .find(|(_, e)| e.kind == EntityKind::Point(v(0.0, 0.0)))
            .map(|(id, _)| id)
    };
    // The corner fixture, cut 4 along x and 2 along y.
    let mut ed = corner_fixture();
    let cut = ed.chamfer(corner_point(&ed).unwrap(), 4.0, 2.0).unwrap();
    let c = ed.chamfer_at(cut).expect("a chamfer");
    assert!(c.corner.length() < 1e-9);
    let mut legs = c.legs;
    legs.sort_by(f64::total_cmp);
    assert!((legs[0] - 2.0).abs() < 1e-9 && (legs[1] - 4.0).abs() < 1e-9);
    // A side of a plain triangle is not a chamfer: its neighbours already meet.
    let mut tri = Editor::default();
    tri.doc.begin();
    let p = [v(0.0, 0.0), v(10.0, 0.0), v(0.0, 10.0)].map(|at| tri.doc.add_point(at));
    let sides = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| tri.doc.add_line(p[a], p[b]).unwrap());
    tri.commit("Triangle");
    assert!(sides.iter().all(|s| tri.chamfer_at(*s).is_none()));

    // The chamfer tool on it: it starts as it is; moved, both distances become the same.
    let mut tool = ChamferTool::default();
    let middle = v(2.0, 1.0);
    let p = ptr(&ed, &tool, middle);
    tool.handle(Input::Hover(p), &mut ed);
    assert_eq!(ed.hovered, Some(cut), "the chamfer lights up");
    click(&mut ed, &mut tool, middle);
    assert!(tool.is_modal());
    let p = ptr(&ed, &tool, v(2.5, 2.5));
    tool.handle(Input::Hover(p), &mut ed);
    click(&mut ed, &mut tool, v(2.5, 2.5));
    let c = ed.chamfer_at(cut).expect("still a chamfer");
    assert!(
        (c.legs[0] - 5.0).abs() < 1e-7 && (c.legs[1] - 5.0).abs() < 1e-7,
        "{:?}",
        c.legs
    );
    assert!(c.corner.length() < 1e-7);
    let mut far = c.far;
    far.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(
        far,
        [v(0.0, 10.0), v(20.0, 0.0)],
        "the lines' far ends stay"
    );
    assert_eq!(lines(&ed.doc), 3);
    // Too large for the shorter line: refused, nothing changed.
    assert!(ed.rechamfer(cut, 5.0, 12.0).is_err() || ed.rechamfer(cut, 12.0, 5.0).is_err());

    // Remove chamfer: the two lines run on to the corner again.
    ed.remove_corner_cut(cut).unwrap();
    assert_eq!(lines(&ed.doc), 2);
    let corner = corner_point(&ed).expect("the corner is back");
    assert!(ed.corner(corner).is_ok(), "two lines meet there");
    ed.undo();
    assert!(ed.chamfer_at(cut).is_some());

    // Remove fillet, with and without its relations.
    for relations in [false, true] {
        let (mut ed, arc, _) = filleted_fixture(relations);
        ed.selection = [arc].into();
        ed.remove_corner_cut(arc).unwrap();
        assert_eq!((lines(&ed.doc), arcs(&ed.doc)), (2, 0));
        assert_eq!(
            ed.doc.constraint_count(),
            0,
            "its tangents and radius went with it"
        );
        assert!(ed.selection.is_empty());
        let corner = corner_point(&ed).expect("the corner is back");
        assert!(ed.corner(corner).is_ok());
        // Only the lines' four ends are left (three points: the corner is shared).
        let points = ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
        assert_eq!(points, 3);
        ed.undo();
        assert!(ed.fillet_at(arc).is_some());
    }
    // An arc on its own has no corner to put back.
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(5.0, 0.0));
    let b = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    assert!(ed.remove_corner_cut(arc).is_err());
}

#[test]
fn typed_sizes_leave_no_dimension_when_automatic_relations_are_off() {
    for relations in [false, true] {
        let mut ed = Editor::default();
        ed.prefs.auto_relations = relations;
        let mut tool = LineTool::default();
        click(&mut ed, &mut tool, v(0.0, 0.0));
        let p = ptr(&ed, &tool, v(8.0, 0.2));
        tool.set_typed([Some(25.0), Some(0.0)]);
        tool.commit_typed(&p, &mut ed);
        tool.handle(Input::Finish, &mut ed);
        // The line is 25 long either way.
        let line = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .map(|(id, _)| id)
            .unwrap();
        assert_eq!(line_ends(&ed, line), (v(0.0, 0.0), v(25.0, 0.0)));
        // Only with automatic relations is it held there, by a length (and a horizontal).
        let held = ed.doc.constraint_count();
        assert_eq!(held, if relations { 2 } else { 0 });

        // The inspector's length field: off, it resizes and keeps nothing; on, it adds the
        // dimension. One undo step either way.
        let EntityKind::Line { a, b } = ed.doc.get(line).unwrap().kind else {
            panic!("not a line")
        };
        let wanted = Constraint::Distance { a, b, value: 0.0 };
        if relations {
            assert!(
                ed.size_dimension(&wanted).is_some(),
                "the typed length is there to edit"
            );
        } else {
            ed.resize_once(wanted, "40").unwrap();
            assert_eq!(ed.doc.constraint_count(), 0);
            let (p, q) = line_ends(&ed, line);
            assert!((p.distance(q) - 40.0).abs() < 1e-7);
            ed.undo();
            let (p, q) = line_ends(&ed, line);
            assert!((p.distance(q) - 25.0).abs() < 1e-9);
            assert!(
                ed.resize_once(wanted, "-3").is_err(),
                "a bad size is refused"
            );
            assert_eq!(ed.doc.constraint_count(), 0);
        }
    }
}

#[test]
fn two_lines_dimension_by_distance_when_they_run_alongside() {
    use crate::tools::dimension::DimBase;
    use crate::tools::picking::Target;
    let mut ed = Editor::default();
    ed.doc.begin();
    let line = |ed: &mut Editor, a: DVec2, b: DVec2| {
        let (pa, pb) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(pa, pb).unwrap()
    };
    let base = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    // Drawn by eye as parallel (a third of a degree off), exactly parallel but reversed,
    // and clearly at an angle.
    let nearly = line(&mut ed, v(0.0, 10.0), v(40.0, 10.25));
    let reversed = line(&mut ed, v(40.0, 20.0), v(0.0, 20.0));
    let skew = line(&mut ed, v(0.0, 30.0), v(40.0, 38.0));
    ed.commit("Lines");
    let pair =
        |ed: &Editor, other| DimensionTool::pair(ed, Target::Entity(base), Target::Entity(other));
    for other in [nearly, reversed] {
        match pair(&ed, other) {
            Some(DimBase::PointLine(point, to)) => {
                assert_eq!(to, other);
                assert_eq!(ed.doc.point(point).unwrap(), v(0.0, 0.0));
            }
            got => panic!("{got:?}"),
        }
    }
    assert!(matches!(pair(&ed, skew), Some(DimBase::Angle(..))));
    // The distance it measures is the gap between the lines.
    let Some(base_dim) = pair(&ed, reversed) else {
        panic!("no dimension base")
    };
    let c = DimensionTool::dimension(&ed, base_dim, v(20.0, 10.0)).unwrap();
    assert!(
        matches!(c, Constraint::PointLineDistance { value, .. } if (value - 20.0).abs() < 1e-9)
    );
}

#[test]
fn the_origin_is_a_snap_target() {
    use drift_geom::SnapKind;
    let mut ed = Editor::default();
    let options = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    // An empty sketch: near the origin snaps to it; further away, nothing.
    let s = ed
        .snap(v(0.2, -0.3), options, |_| false)
        .expect("the origin");
    assert_eq!(
        (s.at, s.kind, s.entity),
        (DVec2::ZERO, SnapKind::Origin, None)
    );
    assert!(ed.snap(v(3.0, 0.0), options, |_| false).is_none());
    // A line through it: the origin wins over a point along the line.
    ed.doc.begin();
    let a = ed.doc.add_point(v(-10.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let s = ed.snap(v(0.2, 0.1), options, |_| false).unwrap();
    assert_eq!(s.kind, SnapKind::Origin);
    // A point of the sketch at the origin comes first: it can be joined to.
    ed.doc.begin();
    let o = ed.doc.add_point(DVec2::ZERO);
    ed.commit("Point");
    let s = ed.snap(v(0.2, 0.1), options, |_| false).unwrap();
    assert_eq!((s.kind, s.entity), (SnapKind::Point, Some(o)));
    // A line drawn to it lands exactly on (0, 0).
    let mut ed = Editor::default();
    let mut tool = LineTool::default();
    let click_snapped = |ed: &mut Editor, tool: &mut LineTool, at: DVec2| {
        let mut p = Pointer::new(at, TOL);
        p.snap = ed.snap(at, options, |_| false);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    };
    click_snapped(&mut ed, &mut tool, v(20.0, 15.0));
    click_snapped(&mut ed, &mut tool, v(0.3, -0.2));
    tool.handle(Input::Finish, &mut ed);
    let line = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .unwrap();
    assert_eq!(line_ends(&ed, line), (v(20.0, 15.0), DVec2::ZERO));
}

#[test]
fn lines_turn_in_steps_with_angle_snapping() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let aim = |ed: &Editor, tool: &LineTool, at: DVec2, step: Option<f64>| {
        let mut p = Pointer::new(at, TOL);
        p.angle_step = step;
        if tool.wants_snap() {
            p.snap = ed.index.snap(
                at,
                SnapOptions {
                    tolerance: TOL,
                    grid: None,
                    from: None,
                },
                |id| tool.snap_excludes(ed, id),
            );
        }
        tool.refine_pointer(&mut p);
        p
    };
    // 28 degrees up: with 15 degree steps the line goes at 30, as long as the pointer is
    // far along that direction.
    let at = DVec2::from_angle(28f64.to_radians()) * 20.0;
    let p = aim(&ed, &tool, at, Some(15.0));
    let got = p.pos();
    assert!(
        (got.y.atan2(got.x).to_degrees() - 30.0).abs() < 1e-9,
        "{got:?}"
    );
    assert!((got.length() - 20.0 * 2f64.to_radians().cos()).abs() < 1e-9);
    assert_eq!(p.auto_relation(), None, "30 degrees is no relation");
    // 45 degree steps from 50 degrees: 45. Off: where the pointer is.
    let at = DVec2::from_angle(50f64.to_radians()) * 20.0;
    let got = aim(&ed, &tool, at, Some(45.0)).pos();
    assert!((got.x - got.y).abs() < 1e-9 && got.x > 0.0);
    assert_eq!(aim(&ed, &tool, at, None).pos(), at);
    // 1 degree steps: 28.4 degrees goes at exactly 28.
    let at = DVec2::from_angle(28.4f64.to_radians()) * 20.0;
    let got = aim(&ed, &tool, at, Some(1.0)).pos();
    assert!(
        (got.y.atan2(got.x).to_degrees() - 28.0).abs() < 1e-9,
        "{got:?}"
    );
    // A step that lands on an axis is exactly on it, and gets its relation.
    let p = aim(&ed, &tool, v(-30.0, 1.0), Some(5.0));
    assert_eq!(p.pos().y, 0.0);
    assert!((p.pos().x + 30.0).abs() < 1e-9);
    assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!(matches!(
        line_relations(&ed)[..],
        [Constraint::Horizontal { .. }]
    ));
    // An exact snap still wins: the next line goes to the point, off the steps.
    ed.doc.begin();
    let target = ed.doc.add_point(v(-20.0, 13.0));
    ed.commit("Point");
    let p = aim(&ed, &tool, v(-20.1, 13.1), Some(45.0));
    assert_eq!(p.snapped_point(), Some(target));
    assert_eq!(p.pos(), v(-20.0, 13.0));
}

#[test]
fn sizing_steps_are_round_numbers() {
    use super::corners::round_step;
    for (min, step) in [
        (0.07, 0.1),
        (0.11, 0.2),
        (0.3, 0.5),
        (0.6, 1.0),
        (1.0, 1.0),
        (40.0, 50.0),
    ] {
        assert!((round_step(min, true) - step).abs() < 1e-12, "{min}");
    }
    let inch = drift_core::units::MM_PER_INCH;
    for (min, step) in [
        (0.1, 1.0 / 64.0),
        (3.0, 0.125),
        (7.0, 0.5),
        (300.0, 12.0),
        (2000.0, 120.0),
    ] {
        assert!((round_step(min, false) - step * inch).abs() < 1e-9, "{min}");
    }
}

#[test]
fn offset_tool_picks_a_chain_then_the_side() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let ps = [v(0.0, 0.0), v(20.0, 0.0), v(20.0, 10.0)].map(|p| ed.doc.add_point(p));
    ed.doc.add_line(ps[0], ps[1]).unwrap();
    ed.doc.add_line(ps[1], ps[2]).unwrap();
    ed.commit("Chain");
    let mut tool = OffsetTool::default();
    click(&mut ed, &mut tool, v(10.0, 0.0));
    assert!(tool.is_busy());
    assert_eq!(ed.highlight.len(), 2, "the chain is highlighted");
    // The pointer 3 mm inside sets side and distance; the preview follows.
    let p = ptr(&ed, &tool, v(10.0, 3.0));
    tool.handle(Input::Hover(p), &mut ed);
    assert_eq!(tool.preview(None).len(), 2);
    // A typed distance wins.
    tool.set_typed([Some(2.0), None]);
    tool.commit_typed(&p, &mut ed);
    assert!(!tool.is_busy());
    assert_eq!(lines(&ed.doc), 4);
    assert!(
        ed.doc
            .iter()
            .any(|(_, e)| e.kind == EntityKind::Point(v(18.0, 2.0)))
    );
}

#[test]
fn mirror_tool_mirrors_the_selection() {
    let (mut ed, ids) =
        modify_fixture(&[(v(2.0, 1.0), v(5.0, 4.0)), (v(0.0, -10.0), v(0.0, 10.0))]);
    let mut tool = MirrorTool::default();
    // Nothing selected: explained.
    click(&mut ed, &mut tool, v(0.0, 5.0));
    assert!(ed.out.notice.take().is_some());
    ed.selection = [ids[0]].into();
    click(&mut ed, &mut tool, v(0.0, 5.0));
    assert_eq!(lines(&ed.doc), 3);
    assert!(
        ed.doc
            .iter()
            .any(|(_, e)| e.kind == EntityKind::Point(v(-5.0, 4.0)))
    );
}

// ----- Move base points and snapping -------------------------------------------------------

/// A pointer snapped like the canvas does, optionally to a grid.
fn ptr_grid(ed: &Editor, tool: &dyn Tool, at: DVec2, grid: Option<f64>) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    if tool.wants_snap() {
        p.snap = ed.index.snap(
            at,
            SnapOptions {
                tolerance: TOL,
                grid,
                from: None,
            },
            |id| tool.snap_excludes(ed, id),
        );
    }
    crate::guides::decide(&mut p, tool, ed, grid);
    p
}

/// A line from (0, 0) to (10, 0) and a separate target point at (30, 20).
fn move_fixture() -> (Editor, EntityId, [EntityId; 2], EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    let target = ed.doc.add_point(v(30.0, 20.0));
    ed.commit("Setup");
    (ed, line, [a, b], target)
}

#[test]
fn grab_bases_a_line_on_its_midpoint_and_lands_it_on_snaps() {
    let (mut ed, line, [a, b], _) = move_fixture();
    ed.selection = [line].into();
    let mut tool = SelectTool::default();
    // G with the cursor well away from the line.
    let p = ptr(&ed, &tool, v(40.0, -15.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    assert_eq!(tool.grab.as_ref().unwrap().base, v(5.0, 0.0));
    // Unsnapped, the line follows the cursor's motion.
    let p = ptr(&ed, &tool, v(42.0, -14.0));
    tool.handle(Input::Hover(p), &mut ed);
    assert_eq!(ed.doc.point(a).unwrap(), v(2.0, 1.0));
    // Snapped to the target point, the midpoint lands exactly on it.
    click(&mut ed, &mut tool, v(30.1, 19.9));
    assert_eq!(ed.doc.point(a).unwrap(), v(25.0, 20.0));
    assert_eq!(ed.doc.point(b).unwrap(), v(35.0, 20.0));
}

#[test]
fn grab_bases_a_point_on_itself() {
    let (mut ed, _, [a, _], _) = move_fixture();
    ed.selection = [a].into();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(-20.0, 7.0));
    tool.key(ToolKey::G, Some(&p), &mut ed);
    assert_eq!(tool.grab.as_ref().unwrap().base, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(29.9, 20.2));
    assert_eq!(ed.doc.point(a).unwrap(), v(30.0, 20.0));
}

#[test]
fn grab_moves_a_selected_region_from_its_centroid() {
    let mut ed = Editor::default();
    // Empty areas pick (not the default rule).
    ed.change_rules(|r| r.regions_need_fill = false);
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap();
    }
    let target = ed.doc.add_point(v(50.0, 50.0));
    ed.commit("Setup");
    let mut tool = SelectTool::default();
    click(&mut ed, &mut tool, v(2.0, 2.0));
    assert!(ed.region().is_some());
    let p = ptr(&ed, &tool, v(2.0, 2.0));
    tool.key(ToolKey::G, Some(&p), &mut ed);
    assert_eq!(tool.grab.as_ref().unwrap().base, v(5.0, 3.0));
    assert_eq!(tool.grab.as_ref().unwrap().ids.len(), 4);
    click(&mut ed, &mut tool, v(50.2, 49.9));
    // The centroid lands on the target; the region stays selected.
    assert_eq!(ed.doc.point(c[0]).unwrap(), v(45.0, 47.0));
    let region = ed.region().expect("still selected");
    assert!(region.centroid.distance(ed.doc.point(target).unwrap()) < 1e-9);
}

#[test]
fn a_selected_region_stays_lit_while_it_moves() {
    let mut ed = Editor::default();
    // Empty areas pick (not the default rule).
    ed.change_rules(|r| r.regions_need_fill = false);
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap();
    }
    ed.commit("Setup");
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    let centroid = |ed: &mut Editor| ed.region().expect("still lit").centroid;
    // Where the outline's middle is now.
    let middle = |ed: &Editor| ed.doc.point(c[0]).unwrap() + v(5.0, 3.0);
    click(&mut ed, &mut tool, v(2.0, 2.0));
    assert_eq!(centroid(&mut ed), v(5.0, 3.0));

    // G: well clear of where it was, the region is still picked, where it now is.
    let p = ptr(&ed, &tool, v(2.0, 2.0));
    tool.key(ToolKey::G, Some(&p), &mut ed);
    let to = ptr(&ed, &tool, v(40.0, 30.0));
    tool.handle(Input::Hover(to), &mut ed);
    assert!(middle(&ed).distance(v(5.0, 3.0)) > 30.0, "moved well clear");
    assert!(centroid(&mut ed).distance(middle(&ed)) < 1e-9);
    // Esc puts it back, still picked.
    tool.cancel(&mut ed);
    assert_eq!(centroid(&mut ed), v(5.0, 3.0));

    // Dragging its outline: the same, and it stays picked where it lands.
    let start = ptr(&ed, &tool, v(5.0, 0.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    let to = ptr(&ed, &tool, v(65.0, 0.0));
    tool.handle(Input::Drag(to), &mut ed);
    assert!(middle(&ed).distance(v(5.0, 3.0)) > 30.0, "moved well clear");
    assert!(centroid(&mut ed).distance(middle(&ed)) < 1e-9);
    tool.handle(Input::DragEnd(to, m), &mut ed);
    assert!(ed.region_motion.is_none());
    let landed = middle(&ed);
    assert!(centroid(&mut ed).distance(landed) < 1e-9);

    // R: it turns with its outline.
    let p = ptr(&ed, &tool, landed - v(3.0, 1.0));
    tool.key(ToolKey::R, Some(&p), &mut ed);
    let spin = tool.spin.as_mut().unwrap();
    spin.typed = Some(90.0);
    let pivot = spin.pivot;
    spin.apply(&mut ed);
    let turned = pivot + DVec2::from_angle(90f64.to_radians()).rotate(landed - pivot);
    assert!(centroid(&mut ed).distance(turned) < 1e-6);
    tool.confirm_spin(&mut ed);
    assert!(ed.region_motion.is_none());
    assert!(centroid(&mut ed).distance(turned) < 1e-6);
}

/// Drag from `from` to `to` with the select tool, holding (Shift, Ctrl, Alt) on the way.
fn drag_with(
    ed: &mut Editor,
    tool: &mut SelectTool,
    from: DVec2,
    to: DVec2,
    keys: (bool, bool, bool),
) {
    let m = Modifiers::default();
    let start = ptr(ed, tool, from);
    tool.handle(Input::DragStart(start, m), ed);
    let mut end = ptr(ed, tool, to);
    (end.shift, end.command, end.alt) = keys;
    tool.handle(Input::Drag(end), ed);
    tool.handle(Input::DragEnd(end, m), ed);
}

#[test]
fn transform_handles_scale_stretch_and_turn() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    for (i, line) in l.iter().enumerate() {
        let r = if i % 2 == 0 {
            Constraint::Horizontal { line: *line }
        } else {
            Constraint::Vertical { line: *line }
        };
        ed.doc.add_constraint(r).unwrap();
    }
    ed.commit("Setup");
    ed.selection = l.iter().copied().collect();
    let mut tool = SelectTool::default();
    let at = |ed: &Editor, i: usize| ed.doc.point(c[i]).unwrap();
    let none = (false, false, false);
    // The handles sit a pick tolerance outside the geometry (TOL here).
    let (right, corner) = (v(10.5, 3.0), v(10.5, 6.5));

    // The right side stretches sideways, from the left side; still a rectangle.
    drag_with(&mut ed, &mut tool, right, v(15.5, 3.0), none);
    let sx = 15.5 / 10.5;
    assert!(
        at(&ed, 2).distance(v(10.0 * sx, 6.0)) < 1e-6,
        "{:?}",
        at(&ed, 2)
    );
    assert_eq!(at(&ed, 0), v(0.0, 0.0));
    assert!(
        (at(&ed, 1).x - at(&ed, 2).x).abs() < 1e-9,
        "the side stays vertical"
    );
    ed.undo();
    assert_eq!(at(&ed, 2), v(10.0, 6.0), "one undo step");

    // A corner with Shift keeps the shape (the larger factor).
    drag_with(
        &mut ed,
        &mut tool,
        corner,
        v(21.0, 7.0),
        (true, false, false),
    );
    assert!(
        at(&ed, 2).distance(v(20.0, 12.0)) < 1e-6,
        "{:?}",
        at(&ed, 2)
    );
    ed.undo();
    // With Ctrl, about the middle.
    drag_with(
        &mut ed,
        &mut tool,
        corner,
        v(16.0, 9.5),
        (false, true, false),
    );
    let sy = 6.5 / 3.5;
    assert!(
        at(&ed, 2).distance(v(15.0, 3.0 + 3.0 * sy)) < 1e-6,
        "{:?}",
        at(&ed, 2)
    );
    assert!(
        at(&ed, 0).distance(v(-5.0, 3.0 - 3.0 * sy)) < 1e-6,
        "{:?}",
        at(&ed, 0)
    );
    ed.undo();

    // A dimensioned width holds; with Alt it scales too.
    ed.doc.begin();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: c[0],
            b: c[1],
            value: 10.0,
        })
        .unwrap();
    ed.commit("Width");
    drag_with(&mut ed, &mut tool, corner, v(21.0, 13.0), none);
    assert!(
        at(&ed, 2).distance(v(10.0, 12.0)) < 1e-6,
        "{:?}",
        at(&ed, 2)
    );
    assert_eq!(ed.doc.constraint(width).unwrap().value(), Some(10.0));
    ed.undo();
    drag_with(
        &mut ed,
        &mut tool,
        corner,
        v(21.0, 13.0),
        (false, false, true),
    );
    assert!(
        at(&ed, 2).distance(v(20.0, 12.0)) < 1e-6,
        "{:?}",
        at(&ed, 2)
    );
    assert_eq!(ed.doc.constraint(width).unwrap().value(), Some(20.0));
    ed.undo();

    // Esc mid-drag puts it back.
    let start = ptr(&ed, &tool, corner);
    tool.handle(Input::DragStart(start, Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(ptr(&ed, &tool, v(30.0, 30.0))), &mut ed);
    assert_ne!(at(&ed, 2), v(10.0, 6.0));
    tool.cancel(&mut ed);
    assert_eq!(at(&ed, 2), v(10.0, 6.0));

    // Just outside a corner turns about the middle; letting go places it.
    let from = v(11.2, 7.2);
    let to = v(5.0, 3.0) + DVec2::from_angle(90f64.to_radians()).rotate(from - v(5.0, 3.0));
    drag_with(&mut ed, &mut tool, from, to, none);
    assert!(tool.spin.is_none(), "placed on letting go");
    assert!(at(&ed, 0).distance(v(8.0, -2.0)) < 1e-6, "{:?}", at(&ed, 0));
    ed.undo();
    assert_eq!(at(&ed, 0), v(0.0, 0.0));
}

#[test]
fn a_held_stretch_keeps_the_area_picked_and_alt_scales_only_along_it() {
    let mut ed = Editor::default();
    // Empty areas pick (not the default rule).
    ed.change_rules(|r| r.regions_need_fill = false);
    ed.doc.begin();
    let c =
        [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(0.0, 100.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    for (i, line) in l.iter().enumerate() {
        let r = if i % 2 == 0 {
            Constraint::Horizontal { line: *line }
        } else {
            Constraint::Vertical { line: *line }
        };
        ed.doc.add_constraint(r).unwrap();
    }
    let width = ed
        .doc
        .add_constraint(Constraint::HorizontalDistance {
            a: c[0],
            b: c[1],
            value: 100.0,
        })
        .unwrap();
    let height = ed
        .doc
        .add_constraint(Constraint::VerticalDistance {
            a: c[1],
            b: c[2],
            value: 100.0,
        })
        .unwrap();
    ed.commit("Setup");
    let mut tool = SelectTool::default();
    // Picked near its right side, so a stretch that the width holds back would leave the
    // point it is remembered by far outside it.
    click(&mut ed, &mut tool, v(90.0, 50.0));
    assert!(ed.region().is_some());
    let side = v(100.5, 50.0);

    // Held: drag the right side far out. It stays 100 wide, and stays picked throughout.
    let m = Modifiers::default();
    let start = ptr(&ed, &tool, side);
    tool.handle(Input::DragStart(start, m), &mut ed);
    let far = ptr(&ed, &tool, v(400.0, 50.0));
    tool.handle(Input::Drag(far), &mut ed);
    assert!(ed.region().is_some(), "lit while dragging");
    tool.handle(Input::DragEnd(far, m), &mut ed);
    assert!(ed.region().is_some(), "still picked after");
    assert!((ed.doc.point(c[1]).unwrap().x - 100.0).abs() < 1e-6);

    // With Alt, the width follows the stretch and the height doesn't.
    drag_with(
        &mut ed,
        &mut tool,
        side,
        v(300.0, 50.0),
        (false, false, true),
    );
    // A round width (whole millimetres at this zoom), not 298.507.
    let w = ed.doc.constraint(width).unwrap().value().unwrap();
    assert!((w - 299.0).abs() < 1e-6, "{w}");
    assert_eq!(ed.doc.constraint(height).unwrap().value(), Some(100.0));
    assert!((ed.doc.point(c[2]).unwrap().y - 100.0).abs() < 1e-6);
    assert!(ed.region().is_some(), "picked where it landed");

    // With round sizes turned off, the width is whatever the pointer makes it.
    ed.undo();
    let start = ptr(&ed, &tool, side);
    tool.handle(Input::DragStart(start, m), &mut ed);
    let mut end = ptr(&ed, &tool, v(300.0, 50.0));
    end.alt = true;
    end.round_scale = false;
    tool.handle(Input::Drag(end), &mut ed);
    tool.handle(Input::DragEnd(end, m), &mut ed);
    let w = ed.doc.constraint(width).unwrap().value().unwrap();
    assert!((w - 100.0 * 300.0 / 100.5).abs() < 1e-6, "{w}");
}

#[test]
fn dragging_inside_a_picked_area_moves_it() {
    let mut ed = Editor::default();
    // Empty areas pick (not the default rule).
    ed.change_rules(|r| r.regions_need_fill = false);
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap();
    }
    ed.commit("Setup");
    let mut tool = SelectTool::default();
    // Not picked: a drag inside box-selects (and moves nothing).
    drag_with(
        &mut ed,
        &mut tool,
        v(3.0, 3.0),
        v(13.0, 3.0),
        (false, false, false),
    );
    assert_eq!(ed.doc.point(c[0]).unwrap(), v(0.0, 0.0));
    // Picked: the drag moves it, and it stays picked.
    click(&mut ed, &mut tool, v(2.0, 2.0));
    assert!(ed.region().is_some());
    drag_with(
        &mut ed,
        &mut tool,
        v(3.0, 3.0),
        v(13.0, 3.0),
        (false, false, false),
    );
    assert_eq!(ed.doc.point(c[0]).unwrap(), v(10.0, 0.0));
    assert!(
        ed.region()
            .expect("still picked")
            .centroid
            .distance(v(15.0, 3.0))
            < 1e-9
    );
    ed.undo();
    assert_eq!(ed.doc.point(c[0]).unwrap(), v(0.0, 0.0));
}

#[test]
fn dragging_a_line_snaps_the_end_nearest_the_grab() {
    let (mut ed, line, [_, b], _) = move_fixture();
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    // Grab near the right end, drag so the cursor snaps to the target point.
    let start = ptr(&ed, &tool, v(9.0, 0.1));
    tool.handle(Input::DragStart(start, m), &mut ed);
    assert_eq!(ed.selection, [line].into());
    let to = ptr(&ed, &tool, v(30.2, 20.1));
    assert!(to.snap.is_some());
    tool.handle(Input::Drag(to), &mut ed);
    tool.handle(Input::DragEnd(to, m), &mut ed);
    assert_eq!(ed.doc.point(b).unwrap(), v(30.0, 20.0));
}

#[test]
fn dragging_with_grid_snapping_puts_the_base_on_the_grid() {
    let (mut ed, line, [a, _], _) = move_fixture();
    ed.selection = [line].into();
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    let start = ptr_grid(&ed, &tool, v(0.4, 0.1), Some(5.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    let to = ptr_grid(&ed, &tool, v(13.3, 6.6), Some(5.0));
    tool.handle(Input::Drag(to), &mut ed);
    tool.handle(Input::DragEnd(to, m), &mut ed);
    // The end nearest the grab (a) is on the grid point nearest the cursor.
    assert_eq!(ed.doc.point(a).unwrap(), v(15.0, 5.0));
}

#[test]
fn exact_snaps_win_over_inference_guides() {
    use crate::editor::{Guide, GuideKind};
    use drift_geom::{Snap, SnapKind};

    let mut p = Pointer::new(v(5.2, 0.3), TOL);
    p.snap = Some(Snap {
        at: v(5.0, 0.0),
        kind: SnapKind::Midpoint,
        entity: None,
    });
    p.guide = Some(Guide {
        at: v(5.2, 3.0),
        kind: GuideKind::Horizontal,
        from: [None, None],
    });
    assert_eq!(p.pos(), v(5.0, 0.0), "the midpoint, as the marker shows");
    assert_eq!(p.auto_relation(), None);
    // A grid snap combines with the guide (the guide decides).
    p.snap = Some(Snap {
        at: v(5.0, 0.0),
        kind: SnapKind::Grid,
        entity: None,
    });
    assert_eq!(p.pos(), v(5.2, 3.0));
    assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
}

fn shift_click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    tool.handle(Input::Click(p, shift), ed);
}

#[test]
fn chain_and_baseline_dimensions_continue_a_row() {
    let mut doc = Document::new();
    let pts: Vec<EntityId> = [0.0, 10.0, 25.0, 45.0]
        .iter()
        .map(|x| doc.add_point(v(*x, 0.0)))
        .collect();
    let mut ed = Editor::new(doc);
    let mut tool = DimensionTool::default();
    // A horizontal dimension 0 → 10 with its label below.
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.0));
    click(&mut ed, &mut tool, v(5.0, -8.0));
    let horizontal = |ed: &Editor| -> Vec<(EntityId, EntityId, f64, bool)> {
        ed.doc
            .constraints()
            .filter_map(|(id, c)| match *c {
                Constraint::HorizontalDistance { a, b, value } => {
                    Some((a, b, value, ed.doc.is_driven(id)))
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(horizontal(&ed).len(), 1);
    // Chain: Shift+click 25 for 10 → 25, on the same line.
    shift_click(&mut ed, &mut tool, v(25.0, 0.0));
    let dims = horizontal(&ed);
    assert_eq!(dims.len(), 2);
    assert_eq!((dims[1].0, dims[1].1), (pts[1], pts[2]));
    assert!((dims[1].2 - 15.0).abs() < 1e-12);
    // Baseline: 0 → 45, a row further out.
    assert!(tool.key(ToolKey::B, None, &mut ed));
    shift_click(&mut ed, &mut tool, v(45.0, 0.0));
    let dims = horizontal(&ed);
    assert_eq!(dims.len(), 3);
    assert_eq!((dims[2].0, dims[2].1), (pts[0], pts[3]));
    let (first, last) = (
        ed.doc
            .constraints()
            .find(|(_, c)| matches!(c, Constraint::HorizontalDistance { b, .. } if *b == pts[1]))
            .unwrap()
            .0,
        ed.doc
            .constraints()
            .find(|(_, c)| matches!(c, Constraint::HorizontalDistance { b, .. } if *b == pts[3]))
            .unwrap()
            .0,
    );
    let label_y = |id| {
        let c = *ed.doc.constraint(id).unwrap();
        crate::labels::dimension_anchor(&ed.doc, &c).unwrap().y + ed.doc.placement(id).unwrap().y
    };
    assert!(
        label_y(last) < label_y(first) - 1.0,
        "baseline rows step outward"
    );
    // A plain click starts a new dimension instead.
    click(&mut ed, &mut tool, v(25.0, 0.0));
    assert!(tool.run.is_none());
    assert_eq!(horizontal(&ed).len(), 3);
}

#[test]
fn chained_dimensions_over_a_defined_sketch_become_reference() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(10.0, 0.0));
    let c = doc.add_point(v(20.0, 0.0));
    doc.add_constraint(Constraint::Fix {
        point: a,
        at: v(0.0, 0.0),
    })
    .unwrap();
    doc.add_constraint(Constraint::Fix {
        point: c,
        at: v(20.0, 0.0),
    })
    .unwrap();
    doc.add_constraint(Constraint::HorizontalPoints { a, b })
        .unwrap();
    let mut ed = Editor::new(doc);
    let mut tool = DimensionTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.0));
    click(&mut ed, &mut tool, v(5.0, -8.0));
    // 10 → 20 is now implied: it's added as a driven dimension, without a prompt.
    shift_click(&mut ed, &mut tool, v(20.0, 0.0));
    let driven = ed
        .doc
        .constraints()
        .filter(|(id, _)| ed.doc.is_driven(*id))
        .count();
    assert_eq!(driven, 1);
    assert!(ed.out.pending_driven.is_none());
}

#[test]
fn a_drawn_circle_takes_a_diameter_dimension() {
    let mut ed = Editor::default();
    let mut circle = CircleTool::default();
    click(&mut ed, &mut circle, v(0.0, 0.0));
    click(&mut ed, &mut circle, v(10.0, 0.0));
    let id = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. }))
        .map(|(id, _)| id)
        .expect("circle");
    let mut dim = DimensionTool::default();
    click(&mut ed, &mut dim, v(0.0, 10.0));
    assert_eq!(
        dim.base,
        Some(dimension::DimBase::Circular(id, true)),
        "{:?}",
        dim.first
    );
    click(&mut ed, &mut dim, v(15.0, 15.0));
    let d = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(c, Constraint::Diameter { .. }))
        .map(|(id, _)| id)
        .expect("diameter dimension");
    ed.set_dimension(d, 30.0).unwrap();
    // (Within the solver's bar: a billionth of a quarter of the circle's size.)
    let r = drift_solver::radius_of(&ed.doc, id).unwrap();
    assert!((r - 15.0).abs() < 1e-8, "{r}");
}

fn rotated_rectangle_fixture() -> (Editor, Vec<EntityId>) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(20.0, 10.0));
    let ids: Vec<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    ed.select_all();
    (ed, ids)
}

fn hv_count(ed: &Editor) -> (usize, usize) {
    let h = ed
        .doc
        .constraints()
        .filter(|(_, c)| matches!(c, Constraint::Horizontal { .. }))
        .count();
    let v_ = ed
        .doc
        .constraints()
        .filter(|(_, c)| matches!(c, Constraint::Vertical { .. }))
        .count();
    (h, v_)
}

#[test]
fn rotate_turns_the_selection_about_its_centre() {
    let (mut ed, ids) = rotated_rectangle_fixture();
    assert_eq!(hv_count(&ed), (2, 2));
    let mut tool = SelectTool::default();
    // R with the pointer to the right of the centre (10, 5); turn to 30° up.
    let start = ptr(&ed, &tool, v(30.0, 5.0));
    assert!(tool.key(ToolKey::R, Some(&start), &mut ed));
    assert!(tool.is_modal());
    let to = v(10.0, 5.0) + DVec2::from_angle(30f64.to_radians()) * 20.0;
    tool.handle(Input::Hover(ptr(&ed, &tool, to)), &mut ed);
    tool.handle(
        Input::Click(ptr(&ed, &tool, to), Modifiers::default()),
        &mut ed,
    );
    assert!(!tool.is_modal());
    // The corner (0, 0) turned 30° about (10, 5); sizes kept; H/V relations gone.
    let expected = v(10.0, 5.0) + DVec2::from_angle(30f64.to_radians()).rotate(v(-10.0, -5.0));
    assert!(
        ids.iter()
            .filter_map(|id| ed.doc.point(*id).ok())
            .any(|p| p.distance(expected) < 1e-6),
        "the corner (0, 0) lands at {expected:?}"
    );
    assert_eq!(hv_count(&ed), (0, 0));
    assert!(ed.out.info.take().is_some_and(|n| n.contains("removed")));
    // One undo step puts it back, relations and all.
    ed.undo();
    assert_eq!(hv_count(&ed), (2, 2));
}

#[test]
fn quarter_turns_keep_relations_and_typed_angles_are_exact() {
    let (mut ed, ids) = rotated_rectangle_fixture();
    let mut tool = SelectTool::default();
    let start = ptr(&ed, &tool, v(30.0, 5.0));
    tool.key(ToolKey::R, Some(&start), &mut ed);
    tool.set_typed([Some(90.0), None]);
    tool.commit_typed(&start, &mut ed);
    // Horizontal and vertical swapped, so the rectangle is still constrained square.
    assert_eq!(hv_count(&ed), (2, 2));
    assert!(
        ed.doc
            .constraints()
            .all(|(id, _)| !ed.analysis().conflicts.contains(&id))
    );
    let pts: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    // Now 10 wide and 20 tall, about the same centre, exactly.
    assert!(
        pts.contains(&v(15.0, -5.0)) && pts.contains(&v(5.0, 15.0)),
        "{pts:?}"
    );

    // B picks a pivot; Esc cancels everything.
    let before: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    tool.key(ToolKey::R, Some(&start), &mut ed);
    tool.key(ToolKey::B, None, &mut ed);
    tool.handle(
        Input::Click(ptr(&ed, &tool, v(5.0, -5.0)), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Hover(ptr(&ed, &tool, v(40.0, 0.0))), &mut ed);
    assert!(tool.cancel(&mut ed));
    let after: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    assert_eq!(before, after);
}

#[test]
fn groups_pick_together_and_open_for_editing() {
    let (mut ed, _) = rotated_rectangle_fixture();
    let lines: BTreeSet<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .collect();
    // Grouping the selection keeps the curves (their points ride along).
    let g = ed.make_group().expect("grouped");
    assert_eq!(ed.doc.group(g).unwrap().members, lines);
    assert_eq!(ed.selected_group(), Some(g));
    let mut tool = SelectTool::default();
    // Clicking one edge picks the whole group.
    ed.selection.clear();
    click(&mut ed, &mut tool, v(4.0, 0.0));
    assert_eq!(ed.selection, lines);
    // Double-click opens it: now one edge at a time.
    tool.handle(Input::DoubleClick(ptr(&ed, &tool, v(4.0, 0.0))), &mut ed);
    assert_eq!(ed.open_group, Some(g));
    click(&mut ed, &mut tool, v(20.0, 2.0));
    assert_eq!(ed.selection.len(), 1);
    // Esc leaves the group and picks it whole again.
    assert!(tool.cancel(&mut ed));
    assert_eq!(ed.open_group, None);
    assert_eq!(ed.selection, lines);
    // Rotating the group turns all of it.
    let start = ptr(&ed, &tool, v(30.0, 5.0));
    tool.key(ToolKey::R, Some(&start), &mut ed);
    tool.set_typed([Some(180.0), None]);
    tool.commit_typed(&start, &mut ed);
    let pts: Vec<DVec2> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) => Some(p),
            _ => None,
        })
        .collect();
    assert!(
        pts.contains(&v(20.0, 10.0)) && pts.contains(&v(0.0, 0.0)),
        "{pts:?}"
    );
    // Ungroup dissolves it; one undo brings it back.
    ed.ungroup();
    assert!(ed.doc.groups().next().is_none());
    ed.undo();
    assert_eq!(ed.doc.group(g).unwrap().members, lines);
}

#[test]
fn a_note_leader_can_point_at_a_line_anywhere_along_it() {
    let (mut ed, _) = rotated_rectangle_fixture();
    ed.selection.clear();
    ed.prefs.auto_relations = false;
    let mut tool = NoteTool::default();
    // On the bottom edge, away from its ends and middle.
    let on_edge = ptr(&ed, &tool, v(6.0, 0.3));
    tool.handle(Input::Hover(on_edge), &mut ed);
    tool.handle(Input::Click(on_edge, Modifiers::default()), &mut ed);
    assert!(tool.is_busy(), "a leader started on the line");
    let text = ptr(&ed, &tool, v(6.0, -20.0));
    tool.handle(Input::Hover(text), &mut ed);
    tool.handle(Input::Click(text, Modifiers::default()), &mut ed);
    let (_, note) = ed.doc.annotations().next().expect("a note");
    let drift_core::Annotation::Note { leaders, .. } = note else {
        panic!("a note");
    };
    let tip = ed.doc.anchor_pos(&leaders[0].to).unwrap();
    assert!(matches!(leaders[0].to, drift_core::Anchor::Curve { .. }));
    assert!((tip - v(6.0, 0.0)).length() < 1e-9, "{tip:?}");
}

#[test]
fn the_note_tool_takes_several_leaders() {
    let (mut ed, _) = rotated_rectangle_fixture();
    ed.selection.clear();
    let mut tool = NoteTool::default();
    // A corner, then Shift+another corner, then the text in open space.
    let first = ptr(&ed, &tool, v(0.0, 0.0));
    tool.handle(Input::Hover(first), &mut ed);
    tool.handle(Input::Click(first, Modifiers::default()), &mut ed);
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let second = ptr(&ed, &tool, v(20.0, 0.0));
    tool.handle(Input::Hover(second), &mut ed);
    tool.handle(Input::Click(second, shift), &mut ed);
    assert!(tool.is_busy());
    let text = ptr(&ed, &tool, v(10.0, -15.0));
    tool.handle(Input::Hover(text), &mut ed);
    tool.handle(Input::Click(text, Modifiers::default()), &mut ed);
    let (_, note) = ed.doc.annotations().next().expect("a note");
    let drift_core::Annotation::Note { leaders, at, .. } = note else {
        panic!("a note");
    };
    assert_eq!(leaders.len(), 2);
    assert!(
        leaders
            .iter()
            .all(|l| matches!(l.to, drift_core::Anchor::Point(_)))
    );
    assert_eq!(ed.doc.note_text_pos(*at, leaders), Some(v(10.0, -15.0)));
    assert!(!tool.is_busy());
}

#[test]
fn the_fill_tools_eyedropper_picks_up_a_style() {
    use drift_core::FillKind;
    let (mut ed, _) = rotated_rectangle_fixture();
    ed.selection.clear();
    if let FillKind::Hatch(h) = &mut ed.prefs.fill_style.kind {
        h.angle = 45.0;
    }
    let hatched = ed.prefs.fill_style.clone();
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    ed.prefs.fill_style.kind = FillKind::Solid;
    let mut tool = FillTool::default();
    // Alt+click a fill: its style, and nothing filled.
    let p = ptr(&ed, &tool, v(5.0, 5.0));
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    tool.handle(Input::Click(p, alt), &mut ed);
    assert_eq!(ed.prefs.fill_style, hatched);
    assert_eq!(ed.doc.fills().count(), 1);
    // The eyedropper button: the next click picks up a style, then filling resumes.
    ed.prefs.fill_style.kind = FillKind::Solid;
    ed.fill_eyedropper = true;
    click(&mut ed, &mut tool, v(500.0, 500.0));
    assert!(ed.out.notice.take().is_some(), "nothing there");
    assert!(ed.fill_eyedropper, "still picking");
    click(&mut ed, &mut tool, v(5.0, 5.0));
    assert_eq!(ed.prefs.fill_style, hatched);
    assert!(!ed.fill_eyedropper);
    // Escape leaves it.
    ed.fill_eyedropper = true;
    assert!(tool.cancel(&mut ed));
    assert!(!ed.fill_eyedropper);
}

/// A 20 × 10 rectangle at the origin with a tail line from its corner (20, 10) out to
/// (40, 10), and a hatch in the rectangle (picked).
fn hatched_rectangle_with_tail(auto_relations: bool) -> (Editor, EntityId) {
    let mut doc = Document::new();
    let p =
        [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].map(|(x, y)| doc.add_point(v(x, y)));
    for i in 0..4 {
        doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
    }
    let end = doc.add_point(v(40.0, 10.0));
    let tail = doc.add_line(p[2], end).unwrap();
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = auto_relations;
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    (ed, tail)
}

fn grab_by(ed: &mut Editor, offset: DVec2) {
    let mut tool = SelectTool::default();
    let start = ptr(ed, &tool, v(5.0, 5.0));
    assert!(tool.key(ToolKey::G, Some(&start), ed));
    tool.set_typed([Some(offset.x), Some(offset.y)]);
    tool.commit_typed(&start, ed);
}

fn tail_ends(ed: &Editor, tail: EntityId) -> (DVec2, DVec2) {
    match ed.doc.shape(tail) {
        Some(Shape::Line { a, b }) => (a, b),
        _ => panic!("the tail is a line"),
    }
}

#[test]
fn a_hatch_on_a_locked_outline_does_not_move_it() {
    let (mut ed, tail) = hatched_rectangle_with_tail(false);
    let layer = ed.add_layer("Walls");
    let curves: Vec<EntityId> = ed
        .doc
        .iter()
        .filter(|(id, e)| !e.kind.is_point() && *id != tail)
        .map(|(id, _)| id)
        .collect();
    ed.doc.begin();
    for c in &curves {
        ed.doc.set_entity_layer(*c, layer).unwrap();
    }
    ed.commit("Layer");
    let mut locked = ed.doc.layer(layer).cloned().unwrap();
    locked.locked = true;
    ed.update_layer(layer, locked);
    let before: Vec<_> = ed.doc.iter().map(|(id, e)| (id, *e)).collect();
    // G refuses, and says why.
    grab_by(&mut ed, v(30.0, 0.0));
    assert!(ed.out.notice.take().is_some_and(|n| n.contains("locked")));
    // Dragging inside the picked hatch refuses too.
    let mut tool = SelectTool::default();
    tool.handle(
        Input::DragStart(ptr(&ed, &tool, v(5.0, 5.0)), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Drag(ptr(&ed, &tool, v(25.0, 5.0))), &mut ed);
    tool.handle(
        Input::DragEnd(ptr(&ed, &tool, v(25.0, 5.0)), Modifiers::default()),
        &mut ed,
    );
    let after: Vec<_> = ed.doc.iter().map(|(id, e)| (id, *e)).collect();
    assert_eq!(before, after, "nothing moved");
    assert!(ed.transform_box().is_none() || !ed.selection.is_empty());
}

#[test]
fn a_moved_hatch_lets_go_of_neighbours_with_auto_relations_off() {
    // Off: the rectangle moves, the tail stays where it was.
    let (mut ed, tail) = hatched_rectangle_with_tail(false);
    grab_by(&mut ed, v(0.0, 30.0));
    assert_eq!(tail_ends(&ed, tail), (v(20.0, 10.0), v(40.0, 10.0)));
    let shape = ed.fill_shapes().values().next().cloned().unwrap();
    assert!((shape.region.centroid - v(10.0, 35.0)).length() < 1e-6);
    // One undo puts it back, joined.
    ed.undo();
    let corner = ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
    assert_eq!(corner, 5, "the split corner is gone again");
    // On: the join holds and the tail stretches.
    let (mut ed, tail) = hatched_rectangle_with_tail(true);
    grab_by(&mut ed, v(0.0, 30.0));
    let (a, b) = tail_ends(&ed, tail);
    assert!((a - v(20.0, 40.0)).length() < 1e-6 && b == v(40.0, 10.0));
}

#[test]
fn moving_a_picked_hatch_moves_its_area() {
    let (mut ed, _) = rotated_rectangle_fixture();
    ed.selection.clear();
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    assert!(ed.selection.is_empty() && ed.selected_fills.len() == 1);
    let mut tool = SelectTool::default();
    // G with only the hatch picked moves the rectangle around it.
    let start = ptr(&ed, &tool, v(5.0, 5.0));
    assert!(tool.key(ToolKey::G, Some(&start), &mut ed));
    tool.set_typed([Some(30.0), Some(0.0)]);
    tool.commit_typed(&start, &mut ed);
    let xs: Vec<f64> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) => Some(p.x),
            _ => None,
        })
        .collect();
    assert!(xs.iter().all(|x| *x >= 30.0 - 1e-9), "{xs:?}");
    let shape = ed.fill_shapes().values().next().cloned().unwrap();
    assert!(!shape.lost && (shape.region.centroid.x - 40.0).abs() < 1e-6);
    // Dragging inside the picked hatch moves it too.
    let from = ptr(&ed, &tool, v(40.0, 5.0));
    tool.handle(Input::DragStart(from, Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(ptr(&ed, &tool, v(40.0, 25.0))), &mut ed);
    tool.handle(
        Input::DragEnd(ptr(&ed, &tool, v(40.0, 25.0)), Modifiers::default()),
        &mut ed,
    );
    let shape = ed.fill_shapes().values().next().cloned().unwrap();
    assert!(
        (shape.region.centroid.y - 25.0).abs() < 1e-6,
        "{:?}",
        shape.region.centroid
    );
}

#[test]
fn rotate_pivot_from_b_and_absolute_angles() {
    let (mut ed, ids) = rotated_rectangle_fixture();
    let mut tool = SelectTool::default();
    // R with the pointer anywhere: nothing turns until the pointer moves, and then the angle
    // is the pointer's direction from 0° (here straight right of the centre: no turn).
    let start = ptr(&ed, &tool, v(13.0, 27.0));
    tool.key(ToolKey::R, Some(&start), &mut ed);
    assert_eq!(tool.spin.as_ref().unwrap().pivot, v(10.0, 5.0));
    tool.handle(Input::Hover(ptr(&ed, &tool, v(40.0, 5.5))), &mut ed);
    let flat: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    assert!(
        flat.contains(&v(20.0, 10.0)),
        "near 0° sticks to 0°: {flat:?}"
    );
    // B, then pick the corner (0, 0) as the pivot; point straight up: a quarter turn.
    tool.key(ToolKey::B, None, &mut ed);
    tool.handle(Input::Hover(ptr(&ed, &tool, v(0.0, 0.0))), &mut ed);
    tool.handle(
        Input::Click(ptr(&ed, &tool, v(0.0, 0.0)), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Hover(ptr(&ed, &tool, v(0.0, 30.0))), &mut ed);
    tool.handle(
        Input::Click(ptr(&ed, &tool, v(0.0, 30.0)), Modifiers::default()),
        &mut ed,
    );
    let turned: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    assert!(
        turned.iter().any(|p| p.distance(v(0.0, 20.0)) < 1e-6)
            && turned.iter().any(|p| p.distance(v(-10.0, 20.0)) < 1e-6),
        "{turned:?}"
    );
}

#[test]
fn a_rotates_new_pivot_snaps_to_geometry_and_the_grid() {
    let (mut ed, _) = rotated_rectangle_fixture();
    let mut tool = SelectTool::default();
    let start = ptr(&ed, &tool, v(13.0, 27.0));
    tool.key(ToolKey::R, Some(&start), &mut ed);
    // Near a corner of the selection: onto the corner.
    tool.key(ToolKey::B, None, &mut ed);
    let near = ptr(&ed, &tool, v(0.3, -0.2));
    tool.handle(Input::Hover(near), &mut ed);
    tool.handle(Input::Click(near, Modifiers::default()), &mut ed);
    assert_eq!(tool.spin.as_ref().unwrap().pivot, v(0.0, 0.0));
    // In open space with grid snapping: onto the grid.
    tool.key(ToolKey::B, None, &mut ed);
    let open = ptr_grid(&ed, &tool, v(31.2, 18.6), Some(5.0));
    tool.handle(Input::Hover(open), &mut ed);
    tool.handle(Input::Click(open, Modifiers::default()), &mut ed);
    assert_eq!(tool.spin.as_ref().unwrap().pivot, v(30.0, 20.0));
    // Turning follows the pointer itself, not the grid.
    let turn = ptr_grid(&ed, &tool, v(31.0, 31.0), Some(5.0));
    tool.handle(Input::Hover(turn), &mut ed);
    let angle = tool.spin.as_ref().unwrap().angle;
    let raw = DVec2::X.angle_to(v(1.0, 11.0)).to_degrees();
    assert!((angle - raw).abs() < 1e-9, "{angle} vs {raw}");
}

#[test]
fn rotate_by_reference_turns_an_edge_onto_a_line() {
    // The 20 × 10 rectangle, and a target line from its corner (0, 0) out to (-10, 40).
    let (mut ed, ids) = rotated_rectangle_fixture();
    ed.doc.begin();
    let o = ed.doc.add_point(v(0.0, -0.0001));
    let far = ed.doc.add_point(v(-10.0, 40.0));
    ed.doc.add_line(o, far).unwrap();
    ed.commit("Target");
    let mut tool = SelectTool::default();
    let start = ptr(&ed, &tool, v(13.0, 27.0));
    tool.key(ToolKey::R, Some(&start), &mut ed);
    // B: the pivot at the corner.
    tool.key(ToolKey::B, None, &mut ed);
    let at = ptr(&ed, &tool, v(0.2, 0.2));
    tool.handle(Input::Click(at, Modifiers::default()), &mut ed);
    assert_eq!(tool.spin.as_ref().unwrap().pivot, v(0.0, 0.0));
    // R again: the reference is the far corner (20, 10), along the diagonal.
    assert!(tool.key(ToolKey::R, None, &mut ed));
    assert!(tool.spin.as_ref().unwrap().picking_reference);
    let reference = ptr(&ed, &tool, v(19.8, 10.1));
    tool.handle(Input::Hover(reference), &mut ed);
    tool.handle(Input::Click(reference, Modifiers::default()), &mut ed);
    // Turn onto the target line's end: the diagonal now lies along the line.
    let target = ptr(&ed, &tool, v(-9.9, 39.8));
    tool.handle(Input::Hover(target), &mut ed);
    tool.handle(Input::Click(target, Modifiers::default()), &mut ed);
    let corner = v(-10.0, 40.0).normalize() * v(20.0, 10.0).length();
    let points: Vec<DVec2> = ids.iter().filter_map(|id| ed.doc.point(*id).ok()).collect();
    assert!(
        points.iter().any(|p| p.distance(corner) < 1e-6),
        "{corner:?} in {points:?}"
    );
}

#[test]
fn clicking_inside_a_closed_area_picks_its_outline() {
    let (mut ed, _) = rotated_rectangle_fixture();
    // Empty areas pick (not the default rule).
    ed.change_rules(|r| r.regions_need_fill = false);
    ed.selection.clear();
    let lines: BTreeSet<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .collect();
    let mut tool = SelectTool::default();
    click(&mut ed, &mut tool, v(5.0, 5.0));
    assert!(ed.selected_region.is_some());
    assert_eq!(ed.selection, lines);
    // Moving it takes the region along.
    let start = ptr(&ed, &tool, v(5.0, 5.0));
    tool.key(ToolKey::G, Some(&start), &mut ed);
    tool.set_typed([Some(0.0), Some(50.0)]);
    tool.commit_typed(&start, &mut ed);
    let r = ed.region().expect("still picked");
    assert!(
        (r.centroid - v(10.0, 55.0)).length() < 1e-6,
        "{:?}",
        r.centroid
    );
}

#[test]
fn tab_selects_a_chain_of_connected_curves() {
    let mut ed = Editor::default();
    let mut line = LineTool::default();
    // An L-shaped polyline, a separate line, and a circle touching the end.
    for at in [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)] {
        click(&mut ed, &mut line, at);
    }
    line.handle(Input::Finish, &mut ed);
    for at in [v(30.0, 0.0), v(40.0, 0.0)] {
        click(&mut ed, &mut line, at);
    }
    line.handle(Input::Finish, &mut ed);
    let lines: Vec<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(lines.len(), 3);
    let c = ed.doc.add_point(v(10.0, 10.0));
    ed.doc.add_circle(c, 2.0).unwrap();
    ed.sync();
    // Pointing at the first segment, Tab picks both segments of the L (not the others).
    ed.hovered = Some(lines[0]);
    assert_eq!(ed.select_chain(), 2);
    assert_eq!(ed.selection, [lines[0], lines[1]].into());
    // With nothing under the pointer, it widens the selection instead.
    ed.hovered = None;
    ed.selection = [lines[2]].into();
    assert_eq!(ed.select_chain(), 1);
}

/// Draw a polyline through `at` with the line tool, as one operation (snapping as the canvas
/// does), and return the curves it made.
fn polyline(ed: &mut Editor, at: &[DVec2]) -> BTreeSet<EntityId> {
    let before: BTreeSet<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    let mut line = LineTool::default();
    for p in at {
        click(ed, &mut line, *p);
    }
    line.handle(Input::Finish, ed);
    ed.doc
        .iter()
        .filter(|(id, e)| !before.contains(id) && !e.kind.is_point())
        .map(|(id, _)| id)
        .collect()
}

/// The line from `a` to `b` among `lines`.
fn line_between(ed: &Editor, lines: &BTreeSet<EntityId>, a: DVec2, b: DVec2) -> EntityId {
    let at = |p: EntityId| ed.doc.point(p).unwrap();
    *lines
        .iter()
        .find(|id| match ed.doc.get(**id).unwrap().kind {
            EntityKind::Line { a: p, b: q } => {
                (at(p).distance(a) < 1e-9 && at(q).distance(b) < 1e-9)
                    || (at(p).distance(b) < 1e-9 && at(q).distance(a) < 1e-9)
            }
            _ => false,
        })
        .expect("a line there")
}

/// A 4-sided shape, then as a separate operation a triangle with two corners snapped onto
/// two of its corners, so one side of each lies on the other.
fn square_and_triangle() -> (Editor, BTreeSet<EntityId>, BTreeSet<EntityId>) {
    let mut ed = Editor::default();
    let square = polyline(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(20.0, 0.0),
            v(20.0, 20.0),
            v(0.0, 20.0),
            v(0.0, 0.0),
        ],
    );
    let triangle = polyline(
        &mut ed,
        &[v(20.0, 0.0), v(35.0, 10.0), v(20.0, 20.0), v(20.0, 0.0)],
    );
    assert_eq!((square.len(), triangle.len()), (4, 3));
    (ed, square, triangle)
}

/// #439: shapes drawn separately keep their own curves, though snapping made them share
/// corners: Tab on a side they both have chains only the shape the clicked line is in.
#[test]
fn tab_chains_only_the_shape_drawn_separately() {
    let (ed, square, triangle) = square_and_triangle();
    // The snapped corners are shared points.
    assert_eq!(points(&ed.doc), 5, "two corners shared");
    let side = line_between(&ed, &triangle, v(20.0, 0.0), v(20.0, 20.0));
    assert_eq!(
        ed.chain_of(side),
        triangle,
        "the triangle's overlapping side"
    );
    let square_side = line_between(&ed, &square, v(20.0, 0.0), v(20.0, 20.0));
    assert_ne!(side, square_side);
    assert_eq!(
        ed.chain_of(square_side),
        square,
        "the square's side under it"
    );
    for id in &square {
        assert_eq!(ed.chain_of(*id), square);
    }
}

/// #439: copied and pasted, the two shapes are still two.
#[test]
fn pasted_shapes_keep_their_own_curves() {
    let (mut ed, square, triangle) = square_and_triangle();
    ed.selection = square.union(&triangle).copied().collect();
    let text = ed.copy_selection().expect("copied");
    assert_eq!(ed.paste(&text, Some(v(100.0, 0.0))), Ok(7));
    let pasted: BTreeSet<EntityId> = ed
        .selection
        .iter()
        .copied()
        .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
        .collect();
    assert_eq!(pasted.len(), 7);
    let mut chains: Vec<usize> = pasted.iter().map(|id| ed.chain_of(*id).len()).collect();
    chains.sort_unstable();
    assert_eq!(chains, [3, 3, 3, 4, 4, 4, 4], "a triangle and a square");
    // Not the originals' figures.
    assert!(pasted.iter().all(|c| ed.doc.figure_of(*c)
        != ed.doc.figure_of(*square.first().unwrap())
        && ed.doc.figure_of(*c) != ed.doc.figure_of(*triangle.first().unwrap())));
}

/// #439: starting a new path on an open end of an existing one joins it to that shape, as in
/// Illustrator.
#[test]
fn a_path_started_from_an_open_end_joins_that_shape() {
    let mut ed = Editor::default();
    let first = polyline(&mut ed, &[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)]);
    let second = polyline(&mut ed, &[v(10.0, 10.0), v(0.0, 10.0), v(0.0, 20.0)]);
    let both: BTreeSet<EntityId> = first.union(&second).copied().collect();
    assert_eq!(both.len(), 4);
    for id in &both {
        assert_eq!(ed.chain_of(*id), both, "Tab on {id} chains both");
    }
    // Starting on a point in the middle of that path keeps the new one separate.
    let third = polyline(&mut ed, &[v(10.0, 0.0), v(20.0, 0.0)]);
    assert_eq!(ed.chain_of(*third.first().unwrap()), third);
    assert_eq!(ed.chain_of(*first.first().unwrap()), both);
}

/// #439: a shape that only touches the triangle at a corner, with nothing overlapping, isn't
/// chained to it.
#[test]
fn a_shape_touching_at_a_corner_is_not_chained() {
    let (mut ed, square, triangle) = square_and_triangle();
    let touching = polyline(
        &mut ed,
        &[
            v(35.0, 10.0),
            v(45.0, 10.0),
            v(45.0, 20.0),
            v(35.0, 20.0),
            v(35.0, 10.0),
        ],
    );
    assert_eq!(touching.len(), 4);
    assert_eq!(points(&ed.doc), 8, "the triangle's tip is shared");
    for id in &touching {
        assert_eq!(ed.chain_of(*id), touching);
    }
    for id in &triangle {
        assert_eq!(ed.chain_of(*id), triangle);
    }
    for id in &square {
        assert_eq!(ed.chain_of(*id), square);
    }
}

/// #439: trimming one shape against another joins what is left of both into one shape.
#[test]
fn trimming_shapes_against_each_other_joins_them() {
    let mut ed = Editor::default();
    let a = polyline(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(20.0, 0.0),
            v(20.0, 20.0),
            v(0.0, 20.0),
            v(0.0, 0.0),
        ],
    );
    let b = polyline(
        &mut ed,
        &[
            v(10.0, 10.0),
            v(30.0, 10.0),
            v(30.0, 30.0),
            v(10.0, 30.0),
            v(10.0, 10.0),
        ],
    );
    assert_eq!(
        ed.chain_of(*a.first().unwrap()),
        a,
        "separate before the trim"
    );
    // Trim each square's pieces inside the other: their outline is left.
    let trims = [
        (
            line_between(&ed, &a, v(20.0, 0.0), v(20.0, 20.0)),
            v(20.0, 15.0),
        ),
        (
            line_between(&ed, &a, v(20.0, 20.0), v(0.0, 20.0)),
            v(15.0, 20.0),
        ),
        (
            line_between(&ed, &b, v(10.0, 10.0), v(30.0, 10.0)),
            v(15.0, 10.0),
        ),
        (
            line_between(&ed, &b, v(10.0, 30.0), v(10.0, 10.0)),
            v(10.0, 15.0),
        ),
    ];
    for (i, (id, at)) in trims.into_iter().enumerate() {
        ed.trim_at_against(id, at, None)
            .unwrap_or_else(|e| panic!("trim {i}: {e:?}"));
        if i == 0 {
            // A cut held on the middle of the other square's side joins nothing yet.
            assert_ne!(ed.doc.figure_of(id), ed.doc.figure_of(*b.first().unwrap()));
        }
    }
    let remains: BTreeSet<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(remains.len(), 8, "the outline of the two");
    for id in &remains {
        assert_eq!(
            ed.chain_of(*id),
            remains,
            "Tab on {id} chains the remains of both"
        );
    }
}

/// #439: which shape each curve is in survives save and reopen.
#[test]
fn shapes_drawn_separately_survive_save_and_reopen() {
    let (ed, square, triangle) = square_and_triangle();
    let text = drift_io::save(&ed.doc, &Default::default());
    assert!(text.contains(r#""figures""#), "{text}");
    let (doc, _) = drift_io::load(&text).expect("reads back");
    assert_eq!(doc, ed.doc);
    let ed = Editor::new(doc);
    let side = line_between(&ed, &triangle, v(20.0, 0.0), v(20.0, 20.0));
    assert_eq!(ed.chain_of(side), triangle);
    let square_side = line_between(&ed, &square, v(20.0, 0.0), v(20.0, 20.0));
    assert_eq!(ed.chain_of(square_side), square);
    // A file from before figures chains whatever meets end to end, as Tab always did.
    let mut old = ed.doc.clone();
    for id in square.iter().chain(&triangle) {
        old.set_figure(*id, None);
    }
    let all: BTreeSet<EntityId> = square.union(&triangle).copied().collect();
    let text = drift_io::save(&old, &Default::default());
    assert!(!text.contains(r#""figures""#));
    let ed = Editor::new(drift_io::load(&text).unwrap().0);
    assert_eq!(ed.chain_of(side), all);
}

/// A square drawn as in a file saved before figures: its sides in no figure.
fn old_square(at: DVec2) -> (Editor, BTreeSet<EntityId>) {
    let mut doc = Document::new();
    let p = [v(0.0, 0.0), v(20.0, 0.0), v(20.0, 20.0), v(0.0, 20.0)].map(|c| doc.add_point(c + at));
    let sides: BTreeSet<EntityId> = (0..4)
        .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    assert!(sides.iter().all(|s| doc.figure_of(*s).is_none()));
    (Editor::new(doc), sides)
}

/// #439 review: in a drawing from before figures, a shape drawn onto the old geometry stays
/// separate from it, and the old curves still chain together as they did.
#[test]
fn a_shape_drawn_onto_an_old_drawing_stays_separate() {
    let (mut ed, square) = old_square(v(0.0, 0.0));
    let triangle = polyline(
        &mut ed,
        &[v(20.0, 0.0), v(35.0, 10.0), v(20.0, 20.0), v(20.0, 0.0)],
    );
    for id in &triangle {
        assert_eq!(ed.chain_of(*id), triangle);
    }
    for id in &square {
        assert_eq!(ed.chain_of(*id), square, "the old square, whichever side");
    }
    assert!(
        square.iter().all(|s| ed.doc.figure_of(*s).is_none()),
        "left as it was"
    );
}

/// #439 review: continuing an old open path from its end takes it into the new shape.
#[test]
fn continuing_an_old_path_joins_it() {
    let mut doc = Document::new();
    let p = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)].map(|c| doc.add_point(c));
    let old: BTreeSet<EntityId> = [
        doc.add_line(p[0], p[1]).unwrap(),
        doc.add_line(p[1], p[2]).unwrap(),
    ]
    .into();
    let mut ed = Editor::new(doc);
    let more = polyline(&mut ed, &[v(10.0, 10.0), v(0.0, 10.0)]);
    let all: BTreeSet<EntityId> = old.union(&more).copied().collect();
    for id in &all {
        assert_eq!(ed.chain_of(*id), all);
    }
}

/// #439 review: splitting a side keeps both pieces in their shape, and doesn't take in a
/// line drawn separately from the side's corner.
#[test]
fn splitting_a_side_keeps_a_separate_line_out() {
    let mut ed = Editor::default();
    let square = polyline(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(20.0, 0.0),
            v(20.0, 20.0),
            v(0.0, 20.0),
            v(0.0, 0.0),
        ],
    );
    let line = polyline(&mut ed, &[v(20.0, 0.0), v(30.0, -10.0)]);
    let bottom = line_between(&ed, &square, v(0.0, 0.0), v(20.0, 0.0));
    ed.split_at(bottom, v(10.0, 0.0)).expect("split");
    let now: BTreeSet<EntityId> = ed
        .doc
        .iter()
        .filter(|(id, e)| !e.kind.is_point() && !line.contains(id))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(now.len(), 5);
    for id in &now {
        assert_eq!(ed.chain_of(*id), now, "the square's 5 sides");
    }
    assert_eq!(ed.chain_of(*line.first().unwrap()), line);
}

/// The end point of curve `id` at `at`.
fn end_at(ed: &Editor, id: EntityId, at: DVec2) -> EntityId {
    ed.doc
        .get(id)
        .unwrap()
        .kind
        .ends()
        .unwrap()
        .into_iter()
        .find(|p| ed.doc.point(*p).unwrap().distance(at) < 1e-9)
        .unwrap()
}

/// #439 review: joining two open ends into one point (dragging an end onto another) joins
/// the shapes, as Tab chained them before; a closed corner keeps its shape separate.
#[test]
fn merging_open_ends_joins_the_shapes() {
    let mut ed = Editor::default();
    let a = polyline(&mut ed, &[v(0.0, 0.0), v(10.0, 0.0)]);
    let b = polyline(&mut ed, &[v(10.0, 1.0), v(10.0, 10.0)]);
    let pa = end_at(&ed, *a.first().unwrap(), v(10.0, 0.0));
    let pb = end_at(&ed, *b.first().unwrap(), v(10.0, 1.0));
    ed.doc.begin();
    ed.doc.merge_points(pb, pa).unwrap();
    assert!(ed.commit("Join"));
    let both: BTreeSet<EntityId> = a.union(&b).copied().collect();
    assert_eq!(ed.chain_of(*a.first().unwrap()), both);
    // An open end merged onto a closed square's corner stays its own.
    let square = polyline(
        &mut ed,
        &[
            v(50.0, 0.0),
            v(70.0, 0.0),
            v(70.0, 20.0),
            v(50.0, 20.0),
            v(50.0, 0.0),
        ],
    );
    let c = polyline(&mut ed, &[v(80.0, 0.0), v(90.0, 0.0)]);
    let corner = end_at(
        &ed,
        line_between(&ed, &square, v(50.0, 0.0), v(70.0, 0.0)),
        v(70.0, 0.0),
    );
    let pc = end_at(&ed, *c.first().unwrap(), v(80.0, 0.0));
    ed.doc.begin();
    ed.doc.merge_points(pc, corner).unwrap();
    assert!(ed.commit("Join"));
    assert_eq!(ed.chain_of(*c.first().unwrap()), c);
    assert_eq!(ed.chain_of(*square.first().unwrap()), square);
}

/// #439 review: applying a whole-sketch option puts its curves back as they were (in no
/// figure, from an older drawing), and the option then shows as the one in use.
#[test]
fn applying_a_whole_sketch_option_keeps_its_curves_as_they_were() {
    let (mut ed, square) = old_square(v(0.0, 0.0));
    ed.doc.begin();
    let option = drift_core::Variant::sketch("As found", &ed.doc);
    let id = ed.doc.add_variant(option);
    assert!(ed.commit("Add option"));
    assert_eq!(ed.active_variant(), Some(id));
    ed.selection = square.clone();
    ed.delete_selection();
    assert_eq!(ed.active_variant(), None);
    ed.apply_variant(id).expect("applied");
    assert_eq!(ed.active_variant(), Some(id), "the option is in use");
    assert!(ed.doc.iter().all(|(_, e)| e.figure.is_none()));
}

/// #267: a Tab chain stays on the layer of the curve it starts from, even where curves on
/// other layers share its end points, and there is none on a hidden layer.
#[test]
fn tab_chain_stays_on_its_layer() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let p: Vec<EntityId> = [v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0), v(30.0, 0.0)]
        .iter()
        .map(|at| ed.doc.add_point(*at))
        .collect();
    let lines: Vec<EntityId> = (0..3)
        .map(|i| ed.doc.add_line(p[i], p[i + 1]).unwrap())
        .collect();
    ed.commit("Three lines");
    let all: BTreeSet<EntityId> = lines.iter().copied().collect();
    assert_eq!(ed.chain_of(lines[0]), all, "one layer: the whole run");
    // The middle one on another layer: each end is a chain of its own.
    let other = ed.add_layer("Other");
    ed.selection = [lines[1]].into();
    ed.move_selection_to_layer(other);
    ed.selection.clear();
    assert_eq!(ed.chain_of(lines[0]), [lines[0]].into());
    assert_eq!(ed.chain_of(lines[1]), [lines[1]].into());
    ed.hovered = Some(lines[0]);
    assert_eq!(ed.preview_chain(), Some(0), "no chain to preview");
    // Tab with nothing under the pointer: each seed's chain on its own layer.
    ed.hovered = None;
    ed.selection = [lines[0], lines[2]].into();
    assert_eq!(ed.select_chain(), 2);
    assert_eq!(ed.selection, [lines[0], lines[2]].into());
    // Back on one layer, the run chains again; on a hidden layer, nothing does.
    ed.selection = [lines[1]].into();
    let first = ed.doc.get(lines[0]).unwrap().layer;
    ed.move_selection_to_layer(first);
    assert_eq!(ed.chain_of(lines[2]), all);
    let mut hidden = ed.doc.layer(first).unwrap().clone();
    hidden.visible = false;
    ed.update_layer(first, hidden);
    assert!(ed.chain_of(lines[0]).is_empty());
}

#[test]
fn drawing_inside_an_open_group_adds_to_it() {
    let (mut ed, _) = rotated_rectangle_fixture();
    let g = ed.make_group().expect("grouped");
    let before = ed.doc.group(g).unwrap().members.len();
    // Open the group and draw a line and a point: both join it, in the same undo step.
    ed.open_group = Some(g);
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(2.0, 2.0));
    click(&mut ed, &mut line, v(8.0, 8.0));
    line.handle(Input::Finish, &mut ed);
    let mut point = PointTool::default();
    click(&mut ed, &mut point, v(15.0, 3.0));
    let members = ed.doc.group(g).unwrap().members.clone();
    assert_eq!(members.len(), before + 2, "{members:?}");
    // The line's own end points aren't members; the standalone point is.
    assert!(
        members
            .iter()
            .filter(|id| ed.doc.get(**id).is_some_and(|e| e.kind.is_point()))
            .count()
            == 1
    );
    ed.undo();
    assert_eq!(ed.doc.group(g).unwrap().members.len(), before + 1);
    // Closed again, new geometry stays out of it.
    ed.open_group = None;
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(50.0, 0.0));
    click(&mut ed, &mut line, v(60.0, 0.0));
    assert_eq!(ed.doc.group(g).unwrap().members.len(), before + 1);
}

/// #265 #298 #299: a block made of a 20 × 10 rectangle and a short line above it (15, 20)–
/// (18, 20), its copy where it was made and a second copy 100 to the right; outside them a
/// loose line crossing the rectangle at x = 10 (from y −5 to 25) and a text. Returns the
/// editor, the first copy, the second, the loose line and the text.
fn block_edit_fixture() -> (
    Editor,
    drift_core::InstanceId,
    drift_core::InstanceId,
    EntityId,
    drift_core::TextId,
) {
    let mut doc = Document::new();
    let p =
        [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].map(|(x, y)| doc.add_point(v(x, y)));
    let mut block: BTreeSet<EntityId> = (0..4)
        .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    let (a, b) = (doc.add_point(v(15.0, 20.0)), doc.add_point(v(18.0, 20.0)));
    block.insert(doc.add_line(a, b).unwrap());
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    ed.selection = block;
    let copy = ed.make_block("Box").unwrap();
    let i = *ed.doc.instance(copy).unwrap();
    ed.place_instance(i.block, i.at + v(100.0, 0.0), 0.0, false);
    let other = ed
        .doc
        .instances()
        .map(|(id, _)| id)
        .find(|id| *id != copy)
        .unwrap();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(10.0, -5.0)),
        ed.doc.add_point(v(10.0, 25.0)),
    );
    let loose = ed.doc.add_line(a, b).unwrap();
    let text = ed
        .doc
        .add_text(drift_core::SketchText::new("Note", v(50.0, -30.0), 5.0));
    ed.commit("Outside");
    ed.selection.clear();
    ed.selected_instances.clear();
    (ed, copy, other, loose, text)
}

/// The line of the group being edited from `a` to `b` (either way round).
fn member_line(ed: &Editor, a: DVec2, b: DVec2) -> EntityId {
    let g = ed.edit_group().expect("editing");
    ed.doc
        .group(g)
        .unwrap()
        .members
        .iter()
        .copied()
        .find(|id| {
            matches!(ed.doc.shape(*id), Some(Shape::Line { a: p, b: q })
                if (p.distance(a) < 1e-9 && q.distance(b) < 1e-9)
                    || (p.distance(b) < 1e-9 && q.distance(a) < 1e-9))
        })
        .expect("a member line")
}

/// The curves of the group being edited.
fn member_curves(ed: &Editor) -> BTreeSet<EntityId> {
    let g = ed.edit_group().expect("editing");
    ed.doc
        .group(g)
        .unwrap()
        .members
        .iter()
        .copied()
        .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
        .collect()
}

/// What's picked is all inside the group being edited (no copies, texts or outside fills).
fn picks_stay_inside(ed: &Editor) {
    let scope = ed.edit_scope().expect("editing");
    assert!(
        ed.selection.iter().all(|id| scope.contains(id)),
        "{:?}",
        ed.selection
    );
    assert!(
        ed.selected_instances.is_empty(),
        "{:?}",
        ed.selected_instances
    );
    assert!(ed.selected_texts.is_empty(), "{:?}", ed.selected_texts);
    assert!(ed.selected_fills.iter().all(|f| ed.fill_in_scope(*f)));
}

#[test]
fn select_all_in_block_edit_picks_only_the_block() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    ed.edit_block(copy);
    let curves = member_curves(&ed);
    assert_eq!(curves.len(), 5);
    ed.select_all();
    assert_eq!(ed.selection, curves);
    assert!(!ed.selection.contains(&loose));
    picks_stay_inside(&ed);
    // A box round everything picks the block's curves alone too.
    ed.selection.clear();
    let mut tool = SelectTool::default();
    box_select(
        &mut ed,
        &mut tool,
        v(-40.0, -40.0),
        v(160.0, 60.0),
        Modifiers::default(),
    );
    assert_eq!(ed.selection, curves);
    picks_stay_inside(&ed);
    // So does picking a layer's curves, and the Blocks panel can't pick copies.
    let layer = ed.doc.get(loose).unwrap().layer;
    ed.select_layer(layer);
    assert_eq!(ed.selection, curves);
    let block = ed.doc.instance(copy).unwrap().block;
    ed.select_copies(block);
    picks_stay_inside(&ed);
}

#[test]
fn select_all_in_an_open_group_picks_only_its_members() {
    let (mut ed, _) = rotated_rectangle_fixture();
    let g = ed.make_group().expect("grouped");
    let members = ed.doc.group(g).unwrap().members.clone();
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(40.0, 0.0));
    click(&mut ed, &mut line, v(50.0, 0.0));
    line.handle(Input::Finish, &mut ed);
    ed.doc
        .add_text(drift_core::SketchText::new("Note", v(50.0, 30.0), 5.0));
    ed.open_group = Some(g);
    ed.select_all();
    assert_eq!(ed.selection, members);
    picks_stay_inside(&ed);
    ed.selection.clear();
    let mut tool = SelectTool::default();
    box_select(
        &mut ed,
        &mut tool,
        v(-20.0, -20.0),
        v(80.0, 50.0),
        Modifiers::default(),
    );
    assert_eq!(ed.selection, members);
    picks_stay_inside(&ed);
}

#[test]
fn a_click_outside_an_open_group_or_block_keeps_editing() {
    let (mut ed, copy, other, loose, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let items = ed.doc.block(block).unwrap().items.clone();
    ed.edit_block(copy);
    let mut tool = SelectTool::default();
    let side = member_line(&ed, v(0.0, 10.0), v(0.0, 0.0));
    // Empty canvas, the loose line, the other copy's edge, the text: still editing, nothing
    // outside picked, the block as it was.
    for at in [v(60.0, 40.0), v(10.0, -3.0), v(100.0, 5.0), v(51.0, -28.0)] {
        click(&mut ed, &mut tool, v(0.0, 2.0));
        assert_eq!(ed.selection, [side].into());
        click(&mut ed, &mut tool, at);
        assert!(ed.block_edit.is_some(), "a click at {at} finished the edit");
        assert!(ed.open_group.is_some());
        assert!(!ed.selection.contains(&loose));
        picks_stay_inside(&ed);
        assert_eq!(
            ed.doc.block(block).unwrap().items,
            items,
            "not written back"
        );
    }
    // The empty canvas let go of the pick inside the block.
    click(&mut ed, &mut tool, v(0.0, 2.0));
    click(&mut ed, &mut tool, v(60.0, 40.0));
    assert!(ed.selection.is_empty());
    // Esc finishes it.
    assert!(tool.cancel(&mut ed));
    assert!(ed.block_edit.is_none() && ed.open_group.is_none());
    assert!(ed.doc.contains(loose));
    // Double-clicking another copy while editing edits that one instead; a double-click on
    // outside geometry does nothing.
    ed.edit_block(copy);
    tool.handle(Input::DoubleClick(ptr(&ed, &tool, v(10.0, -3.0))), &mut ed);
    assert_eq!(ed.block_edit.map(|e| e.instance), Some(copy));
    tool.handle(Input::DoubleClick(ptr(&ed, &tool, v(100.0, 5.0))), &mut ed);
    assert_eq!(ed.block_edit.map(|e| e.instance), Some(other));
    assert!(tool.cancel(&mut ed));
    assert!(ed.block_edit.is_none());

    // The same in a plain open group, with another group's filled shape and a line outside.
    let (mut ed, _) = rotated_rectangle_fixture();
    let g = ed.make_group().expect("grouped");
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(40.0, 40.0));
    click(&mut ed, &mut rect, v(60.0, 50.0));
    ed.add_fill_at(v(50.0, 45.0)).expect("filled");
    ed.select_all();
    ed.selection.retain(|id| ed.doc.group_of(*id).is_none());
    let other_group = ed.make_group().expect("the other group");
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(30.0, -5.0));
    click(&mut ed, &mut line, v(30.0, 15.0));
    line.handle(Input::Finish, &mut ed);
    ed.selection.clear();
    ed.selected_fills.clear();
    ed.open_group = Some(g);
    for at in [v(80.0, 30.0), v(30.0, 0.0), v(40.0, 45.0), v(50.0, 45.0)] {
        click(&mut ed, &mut tool, v(4.0, 0.0));
        assert_eq!(ed.selection.len(), 1);
        click(&mut ed, &mut tool, at);
        assert_eq!(ed.open_group, Some(g), "a click at {at} left the group");
        picks_stay_inside(&ed);
    }
    assert_ne!(Some(other_group), ed.open_group);
    assert!(tool.cancel(&mut ed));
    assert_eq!(ed.open_group, None);
}

#[test]
fn block_edit_fill_sees_only_the_block() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    let loose_shape = ed.doc.shape(loose);
    let block = ed.doc.instance(copy).unwrap().block;
    ed.edit_block(copy);
    let rect: BTreeSet<EntityId> = [
        member_line(&ed, v(0.0, 0.0), v(20.0, 0.0)),
        member_line(&ed, v(20.0, 0.0), v(20.0, 10.0)),
        member_line(&ed, v(20.0, 10.0), v(0.0, 10.0)),
        member_line(&ed, v(0.0, 10.0), v(0.0, 0.0)),
    ]
    .into();
    // The area left of the loose line is the whole rectangle: the loose line isn't there.
    let region = ed.visible_region_at(v(5.0, 5.0)).expect("an area");
    assert!((region.area - 200.0).abs() < 1e-6, "{}", region.area);
    assert_eq!(
        ed.region_curves(&region)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        rect
    );
    // The Fill tool fills it, bounded by the rectangle alone.
    let mut tool = ToolKind::Fill.create();
    click(&mut ed, tool.as_mut(), v(5.0, 5.0));
    let (f, fill) = ed.doc.fills().next().expect("a fill");
    assert_eq!(fill.boundary.iter().copied().collect::<BTreeSet<_>>(), rect);
    let area = ed.fill_shapes().get(&f).map(|s| s.region.area);
    assert!(area.is_some_and(|a| (a - 200.0).abs() < 1e-6), "{area:?}");
    assert!(ed.fill_in_scope(f));
    // Finishing takes it into the block; the loose line is as it was.
    ed.finish_block_edit();
    assert_eq!(ed.doc.block(block).unwrap().fills.len(), 1);
    assert_eq!(ed.doc.shape(loose), loose_shape);
}

#[test]
fn block_edit_trim_and_extend_see_only_the_block() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    let loose_shape = ed.doc.shape(loose);
    let constraints = ed.doc.constraints().count();
    ed.edit_block(copy);
    let bottom = member_line(&ed, v(0.0, 0.0), v(20.0, 0.0));
    let short = member_line(&ed, v(15.0, 20.0), v(18.0, 20.0));
    // Trimming the bottom side next to the loose line takes the whole side: nothing in the
    // block cuts it.
    let mut trim = ToolKind::Trim.create();
    click(&mut ed, trim.as_mut(), v(14.0, 0.0));
    assert!(!ed.doc.contains(bottom), "the whole side went");
    assert_eq!(member_curves(&ed).len(), 4);
    assert_eq!(ed.doc.shape(loose), loose_shape);
    assert_eq!(
        ed.doc.constraints().count(),
        constraints,
        "nothing kept on the loose line"
    );
    // Extending the short line to the left finds nothing in the block to reach.
    assert!(
        ed.extend_target_against(short, v(15.0, 20.0), None)
            .is_err()
    );
    let mut extend = ToolKind::Extend.create();
    click(&mut ed, extend.as_mut(), v(15.5, 20.0));
    assert!(matches!(ed.doc.shape(short), Some(Shape::Line { a, .. }) if a.x >= 15.0 - 1e-9));
    // The tools can't reach the loose line, nor can a split or trim by id.
    assert!(ed.split_at(loose, v(10.0, 0.0)).is_err());
    assert!(ed.trim_at_against(loose, v(10.0, 0.0), None).is_err());
    assert_eq!(ed.doc.shape(loose), loose_shape);
}

#[test]
fn a_curve_drawn_in_a_block_edit_is_in_scope_at_once() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    ed.edit_block(copy);
    // (The scope as it is before the line, kept: the line must still join it.)
    assert!(ed.edit_scope().is_some());
    // A line across the rectangle at x = 5, drawn in the edit.
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(5.0, -2.0));
    click(&mut ed, &mut line, v(5.0, 12.0));
    line.handle(Input::Finish, &mut ed);
    let drawn = member_line(&ed, v(5.0, -2.0), v(5.0, 12.0));
    assert!(ed.in_scope(drawn));
    // It divides the rectangle's area, and the bottom side trims at it.
    let region = ed.visible_region_at(v(2.0, 5.0)).expect("an area");
    assert!((region.area - 50.0).abs() < 1e-6, "{}", region.area);
    let bottom = member_line(&ed, v(0.0, 0.0), v(20.0, 0.0));
    let mut trim = ToolKind::Trim.create();
    ed.selection.clear();
    click(&mut ed, trim.as_mut(), v(2.0, 0.0));
    assert!(
        matches!(ed.doc.shape(bottom), Some(Shape::Line { a, b })
            if (a.x - 5.0).abs() < 1e-9 || (b.x - 5.0).abs() < 1e-9),
        "{:?}",
        ed.doc.shape(bottom)
    );
}

#[test]
fn moving_a_region_in_a_block_edit_finds_its_areas_once() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    ed.edit_block(copy);
    // The rectangle's area, picked, and moved by its outline in twelve frames.
    ed.selected_region = Some(v(5.0, 5.0));
    let r = ed.region().expect("the rectangle's area");
    let ids = ed.region_curves(&r);
    ed.selection = ids.iter().copied().collect();
    let found = ed.scoped_regions_found;
    ed.doc.begin();
    let mut offset = DVec2::ZERO;
    for _ in 0..12 {
        let step = v(0.5, 0.25);
        assert!(ed.drag(&ids, step, &[]));
        offset += step;
        ed.region_motion = Some(crate::editor::RegionMotion::Move(offset));
        ed.sync();
        // The area moves along with its outline.
        let now = ed.region().expect("still picked");
        assert!((now.area - r.area).abs() < 1e-9);
        assert!(now.centroid.distance(r.centroid + offset) < 1e-9);
    }
    assert!(
        ed.scoped_regions_found - found <= 1,
        "found {} times in 12 frames",
        ed.scoped_regions_found - found
    );
    // Landed: found afresh where it is now.
    ed.commit("Move");
    ed.region_motion = None;
    ed.selected_region = Some(v(5.0, 5.0) + offset);
    let landed = ed.region().expect("found again");
    assert!(landed.centroid.distance(r.centroid + offset) < 1e-9);
    assert!(ed.region_moving.is_none());
    // Finishing the edit lets go of the block's areas.
    assert!(ed.scoped_regions.is_some());
    ed.finish_block_edit();
    assert!(ed.scoped_regions.is_none(), "kept after the edit ended");
}

/// A 20 × 10 rectangle with a line across it at x = 10, and its left half picked (#321).
fn halved_rectangle() -> (Editor, drift_geom::regions::Region, Vec<EntityId>) {
    let mut doc = Document::new();
    let p =
        [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].map(|(x, y)| doc.add_point(v(x, y)));
    for i in 0..4 {
        doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
    }
    let (a, b) = (doc.add_point(v(10.0, 0.0)), doc.add_point(v(10.0, 10.0)));
    doc.add_line(a, b).unwrap();
    let mut ed = Editor::new(doc);
    ed.selected_region = Some(v(5.0, 5.0));
    let r = ed.region().expect("the left half");
    let ids = ed.region_curves(&r);
    ed.selection = ids.iter().copied().collect();
    (ed, r, ids)
}

#[test]
fn moving_a_region_finds_the_drawings_areas_once() {
    let (mut ed, r, ids) = halved_rectangle();
    let found = ed.regions_found;
    ed.doc.begin();
    let mut offset = DVec2::ZERO;
    for _ in 0..12 {
        let step = v(0.5, 0.25);
        assert!(ed.drag(&ids, step, &[]));
        offset += step;
        ed.region_motion = Some(crate::editor::RegionMotion::Move(offset));
        ed.sync();
        // The area moves along with its outline: as found afresh where it is now.
        let now = ed.region().expect("still picked");
        assert!((now.area - r.area).abs() < 1e-9);
        assert!(now.centroid.distance(r.centroid + offset) < 1e-9);
    }
    assert!(
        ed.regions_found - found <= 1,
        "found {} times in 12 frames",
        ed.regions_found - found
    );
    // Landed: found afresh where it is now.
    ed.commit("Move");
    ed.region_motion = None;
    ed.selected_region = Some(v(5.0, 5.0) + offset);
    let landed = ed.region().expect("found again");
    assert!(landed.centroid.distance(r.centroid + offset) < 1e-9);
    assert!(ed.region_moving.is_none());
}

#[test]
fn moving_a_region_along_a_long_line_it_sits_on_finds_the_areas_once() {
    // A 20 × 10 area whose bottom is part of a line 200 long: the line isn't one of the
    // area's picked curves, so it stays while its other three sides slide along it.
    let mut doc = Document::new();
    let line = |doc: &mut Document, a: DVec2, b: DVec2| {
        let (a, b) = (doc.add_point(a), doc.add_point(b));
        doc.add_line(a, b).unwrap()
    };
    let bottom = line(&mut doc, v(0.0, 0.0), v(200.0, 0.0));
    line(&mut doc, v(0.0, 0.0), v(0.0, 10.0));
    line(&mut doc, v(20.0, 0.0), v(20.0, 10.0));
    line(&mut doc, v(0.0, 10.0), v(20.0, 10.0));
    let mut ed = Editor::new(doc);
    ed.selected_region = Some(v(5.0, 5.0));
    let r = ed.region().expect("the area");
    let ids = ed.region_curves(&r);
    assert_eq!(ids.len(), 3);
    assert!(!ids.contains(&bottom));
    ed.selection = ids.iter().copied().collect();
    let found = ed.regions_found;
    ed.doc.begin();
    let mut offset = DVec2::ZERO;
    for _ in 0..12 {
        let step = v(0.5, 0.0);
        assert!(ed.drag(&ids, step, &[]));
        offset += step;
        ed.region_motion = Some(crate::editor::RegionMotion::Move(offset));
        ed.sync();
        let now = ed.region().expect("still picked");
        assert!((now.area - r.area).abs() < 1e-9);
        assert!(now.centroid.distance(r.centroid + offset) < 1e-9);
    }
    assert!(
        ed.regions_found - found <= 1,
        "found {} times in 12 frames",
        ed.regions_found - found
    );
    ed.doc.rollback();
    ed.region_motion = None;
    ed.sync();
}

/// The smallest area around `p` as the drawing's areas are found now.
fn fresh_area_at(ed: &mut Editor, p: DVec2) -> drift_geom::regions::Region {
    ed.regions()
        .iter()
        .filter(|r| r.contains(p))
        .min_by(|a, b| a.area.total_cmp(&b.area))
        .cloned()
        .expect("an area")
}

#[test]
fn an_earlier_moves_area_is_not_carried_into_the_next() {
    let (mut ed, a, _) = halved_rectangle();
    // The left half, found as a move of it began (nothing moved yet), and the move let go
    // of with no frame after it.
    ed.region_motion = Some(crate::editor::RegionMotion::Move(DVec2::ZERO));
    assert!(ed.region().is_some());
    assert!(ed.region_moving.is_some());
    ed.region_motion = None;
    // The right half picked and moved: it shares the line across and the top and bottom
    // with the left one, which stays where it was.
    ed.selected_region = Some(v(15.0, 5.0));
    let b = ed.visible_region_at(v(15.0, 5.0)).expect("the right half");
    assert!(b.centroid.distance(a.centroid) > 5.0);
    let ids = ed.region_curves(&b);
    ed.selection = ids.iter().copied().collect();
    ed.doc.begin();
    let step = v(0.5, 0.0);
    assert!(ed.drag(&ids, step, &[]));
    ed.region_motion = Some(crate::editor::RegionMotion::Move(step));
    ed.sync();
    let now = ed.region().expect("still picked");
    let fresh = fresh_area_at(&mut ed, v(15.0, 5.0) + step);
    assert!(
        now.centroid.distance(fresh.centroid) < 1e-9,
        "{:?}, found afresh {:?}",
        now.centroid,
        fresh.centroid
    );
    assert!((now.area - fresh.area).abs() < 1e-9);
    ed.doc.rollback();
    ed.region_motion = None;
    ed.sync();
}

#[test]
fn an_area_whose_outline_did_not_move_is_not_moved() {
    let (mut ed, r, ids) = halved_rectangle();
    ed.doc.begin();
    let step = v(0.5, 0.25);
    assert!(ed.drag(&ids, step, &[]));
    ed.region_motion = Some(crate::editor::RegionMotion::Move(step));
    ed.sync();
    assert!(ed.region().is_some());
    // The pick let go mid-move, and the move's offset grows while nothing moves.
    ed.selection.clear();
    ed.region_motion = Some(crate::editor::RegionMotion::Move(step * 4.0));
    let now = ed.region().expect("still picked");
    // Where its curves are: moved by the one step.
    assert!(
        now.centroid.distance(r.centroid + step) < 1e-9,
        "{:?}",
        now.centroid
    );
    ed.doc.rollback();
    ed.region_motion = None;
    ed.sync();
}

#[test]
fn a_region_whose_outline_bends_mid_move_is_found_again() {
    let (mut ed, r, ids) = halved_rectangle();
    // Only the line across moves: the outline stretches, so the area as found at the start
    // can't be carried along.
    let across = *ids
        .iter()
        .find(|id| matches!(ed.doc.shape(**id), Some(Shape::Line { a, b }) if a.x == 10.0 && b.x == 10.0))
        .unwrap();
    ed.doc.begin();
    let mut offset = DVec2::ZERO;
    for k in 0..6 {
        let step = v(1.0, 0.0);
        assert!(ed.drag(&[across], step, &[]));
        offset += step;
        ed.region_motion = Some(crate::editor::RegionMotion::Move(offset));
        ed.sync();
        let now = ed.region().expect("still picked");
        // As big as the left part is now, as a fresh look finds it.
        let fresh = ed
            .regions()
            .iter()
            .filter(|f| f.contains(v(5.0, 5.0)))
            .min_by(|a, b| a.area.total_cmp(&b.area))
            .cloned()
            .unwrap();
        assert!((now.area - fresh.area).abs() < 1e-9, "frame {k}");
        assert!(
            (now.area - r.area - 10.0 * offset.x).abs() < 1e-9,
            "frame {k}"
        );
    }
    ed.doc.rollback();
    ed.region_motion = None;
    ed.sync();
}

#[test]
fn editing_a_block_snaps_only_to_the_block() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let opts = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    ed.edit_block(copy);
    let scope = ed.edit_scope().unwrap();
    // The loose line's end and the other copy's corner aren't snapped to; the block's own
    // corner is.
    let near = |ed: &Editor, at: DVec2| ed.snap(at, opts, |_| false).map(|s| (s.at, s.entity));
    assert!(near(&ed, v(10.1, 25.1)).is_none_or(|(_, e)| e.is_none_or(|e| scope.contains(&e))));
    assert!(near(&ed, v(100.1, 0.1)).is_none_or(|(at, _)| at.distance(v(100.0, 0.0)) > 1e-9));
    let corner = near(&ed, v(0.1, 0.1)).expect("the block's corner");
    assert!(corner.1.is_some_and(|e| scope.contains(&e)));
    // In a plain open group, the drawing around it still snaps.
    ed.finish_block_edit();
    let (mut ed, _) = rotated_rectangle_fixture();
    let g = ed.make_group().unwrap();
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(40.0, 0.0));
    click(&mut ed, &mut line, v(50.0, 0.0));
    line.handle(Input::Finish, &mut ed);
    ed.open_group = Some(g);
    let s = ed
        .snap(v(40.1, 0.1), opts, |_| false)
        .expect("the outside end");
    assert!(s.entity.is_some_and(|e| !ed.in_scope(e)));
}

/// What a sheet snaps to through a view is the drawing as the sheet shows it, the block
/// edited in place as finished: the drawing around the block snaps there, the edit's
/// temporary geometry (not drawn on the sheet, deleted when the edit finishes) doesn't.
#[test]
fn sketch_snap_reaches_past_a_block_edit() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    let opts = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    ed.edit_block(copy);
    let at = v(10.1, 25.1);
    let scope = ed.edit_scope().unwrap();
    assert!(
        ed.snap(at, opts, |_| false)
            .is_none_or(|s| s.entity.is_none_or(|e| scope.contains(&e)))
    );
    let s = ed
        .sketch_snap(at, opts, |_| false)
        .expect("the loose line's end");
    assert_eq!((s.kind, s.at), (SnapKind::Endpoint, v(10.0, 25.0)));
    let end = s.entity.expect("the end point");
    assert!(!scope.contains(&end));
    assert!(ed.doc.users_of(end).any(|u| u == loose));
    // The box's corner: the edit snaps to its own temporary corner, the sheet never does.
    let corner = v(20.1, 10.1);
    let s = ed.snap(corner, opts, |_| false).expect("the edited corner");
    assert!(s.entity.is_some_and(|e| scope.contains(&e)));
    assert!(
        ed.sketch_snap(corner, opts, |_| false)
            .is_none_or(|s| s.entity.is_none_or(|e| !scope.contains(&e)))
    );
    // Nor anywhere else on the edited box.
    for at in [v(0.1, 0.1), v(10.0, 0.1), v(20.1, 5.0), v(16.5, 20.1)] {
        assert!(
            ed.sketch_snap(at, opts, |_| false)
                .is_none_or(|s| s.entity.is_none_or(|e| !scope.contains(&e))),
            "{at:?}"
        );
    }
}

/// On a copy of a block, a snap kind turned off gives way to the next best that is on, as on
/// the sketch.
#[test]
fn block_snaps_keep_to_the_snap_kinds() {
    let (mut ed, _, other, _, _) = block_edit_fixture();
    let opts = SnapOptions {
        tolerance: 2.0,
        grid: None,
        from: None,
    };
    // The other copy's short line (3 long, above its box's top).
    let (a, b) = ed
        .doc
        .instance_items(other)
        .into_iter()
        .find_map(|item| match item.shape {
            Shape::Line { a, b } if (a.distance(b) - 3.0).abs() < 1e-9 => Some((a, b)),
            _ => None,
        })
        .expect("the copy's short line");
    let at = a + (b - a).normalize() * 0.3;
    let s = ed.snap(at, opts, |_| false).expect("the line's end");
    assert_eq!((s.kind, s.at), (SnapKind::Endpoint, a));
    ed.prefs.snap_kinds = drift_geom::SnapKinds::ALL.with(SnapKind::Endpoint, false);
    let s = ed.snap(at, opts, |_| false).expect("the line's middle");
    assert_eq!(s.kind, SnapKind::Midpoint);
    assert!(s.at.distance((a + b) * 0.5) < 1e-9, "{}", s.at);
}

#[test]
fn grouping_inside_a_block_edit_keeps_editing() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    ed.edit_block(copy);
    let g = ed.open_group;
    ed.select_all();
    assert!(ed.make_group().is_none());
    ed.ungroup();
    assert!(ed.block_edit.is_some());
    assert_eq!(ed.open_group, g);
    assert_eq!(ed.edit_group(), g);
}

#[test]
fn undo_past_entering_a_block_edit_leaves_it() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let items = ed.doc.block(block).unwrap().items.clone();
    let at = ed.doc.instance(copy).unwrap().at;
    ed.edit_block(copy);
    // The copy is hidden while it is edited.
    assert_eq!(ed.instance_at(v(0.0, 5.0), TOL), None);
    let mut tool = ToolKind::Fill.create();
    click(&mut ed, tool.as_mut(), v(5.0, 5.0));
    assert_eq!(ed.doc.fills().count(), 1);
    // Undo the fill: still editing.
    assert!(ed.undo());
    assert_eq!(ed.doc.fills().count(), 0);
    assert!(ed.block_edit.is_some() && ed.edit_scope().is_some());
    // Undo entering: nothing is open, the copy picks again, the block is as it was.
    assert!(ed.undo());
    assert!(ed.block_edit.is_none(), "no edit left without its group");
    assert!(ed.open_group.is_none());
    assert!(ed.edit_scope().is_none());
    assert_eq!(ed.instance_at(v(0.0, 5.0), TOL), Some(copy));
    assert_eq!(ed.doc.block(block).unwrap().items, items);
    assert_eq!(ed.doc.instance(copy).unwrap().at, at);
    // Redo puts the exploded geometry back, being edited again (#319).
    assert!(ed.redo());
    assert!(ed.block_edit.is_some());
    assert!(ed.doc.contains(loose));
    assert!(ed.undo());
    assert_eq!(ed.instance_at(v(0.0, 5.0), TOL), Some(copy));
}

/// The curves copy `copy` shows, in the world.
fn copy_shapes(ed: &Editor, copy: drift_core::InstanceId) -> Vec<Shape> {
    ed.doc
        .instance_items(copy)
        .into_iter()
        .map(|i| i.shape)
        .filter(|s| !matches!(s, Shape::Point(_)))
        .collect()
}

/// Whether `shapes` hold the line from `a` to `b` (either way round).
fn has_line(shapes: &[Shape], a: DVec2, b: DVec2) -> bool {
    shapes.iter().any(|s| {
        matches!(s, Shape::Line { a: p, b: q }
            if (p.distance(a) < 1e-6 && q.distance(b) < 1e-6)
                || (p.distance(b) < 1e-6 && q.distance(a) < 1e-6))
    })
}

#[test]
fn an_offset_made_in_a_block_edit_goes_into_the_block() {
    let (mut ed, copy, other, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let entities = ed.doc.len();
    ed.edit_block(copy);
    // The short line above the rectangle, offset 2 up.
    let short = member_line(&ed, v(15.0, 20.0), v(18.0, 20.0));
    let x = ed.offset(short, 2.0, v(16.0, 25.0)).expect("offset");
    assert!(ed.in_scope(ed.offset_curves(x)[0]));
    ed.finish_block_edit();
    assert!(ed.block_edit.is_none());
    assert_eq!(ed.doc.block(block).unwrap().items.len(), 6);
    // Every copy shows it: the second, 100 to the right, too.
    assert!(has_line(
        &copy_shapes(&ed, copy),
        v(15.0, 22.0),
        v(18.0, 22.0)
    ));
    assert!(has_line(
        &copy_shapes(&ed, other),
        v(115.0, 22.0),
        v(118.0, 22.0)
    ));
    // Nothing of the edit is left in the drawing (the offset's distance went, and is told).
    assert_eq!(ed.doc.len(), entities);
    assert_eq!(ed.doc.offsets().count(), 0);
    assert_eq!(ed.doc.groups().count(), 0);
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.contains("1 left out")),
        "{:?}",
        ed.out.info
    );
}

#[test]
fn a_fill_on_an_offset_in_a_block_edit_goes_into_the_block() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    ed.edit_block(copy);
    // The rectangle offset 2 inwards, and the area inside the offset filled (its outline is
    // all offset pieces).
    let side = member_line(&ed, v(0.0, 0.0), v(20.0, 0.0));
    ed.offset(side, 2.0, v(10.0, 5.0)).expect("offset");
    let mut tool = ToolKind::Fill.create();
    click(&mut ed, tool.as_mut(), v(5.0, 5.0));
    assert_eq!(ed.doc.fills().count(), 1);
    ed.finish_block_edit();
    let b = ed.doc.block(block).unwrap();
    assert_eq!(b.items.len(), 9);
    assert_eq!(b.fills.len(), 1);
    assert_eq!(ed.doc.fills().count(), 0);
}

#[test]
fn a_copy_pasted_in_a_block_edit_becomes_block_curves() {
    let (mut ed, copy, other, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    ed.selected_instances = [other].into();
    let clip = ed.copy_selection().expect("copied");
    ed.edit_block(copy);
    let before = member_curves(&ed);
    ed.paste(&clip, Some(v(10.0, 50.0))).expect("pasted");
    // No copy inside a block: the pasted one is the block's curves, picked.
    assert_eq!(ed.doc.instances().count(), 2);
    assert!(ed.selected_instances.is_empty());
    let now = member_curves(&ed);
    assert_eq!(now.len(), before.len() + 5);
    assert_eq!(ed.selection.len(), 5);
    assert!(
        ed.selection
            .iter()
            .all(|id| now.contains(id) && !before.contains(id))
    );
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.contains("plain curves"))
    );
    // The copy and its curves are one step.
    assert!(ed.undo());
    assert!(ed.block_edit.is_some());
    assert_eq!(ed.doc.instances().count(), 2);
    assert_eq!(member_curves(&ed), before);
    assert!(ed.redo());
    assert!(ed.block_edit.is_some());
    assert_eq!(ed.doc.instances().count(), 2);
    assert_eq!(member_curves(&ed).len(), before.len() + 5);
    ed.finish_block_edit();
    assert_eq!(ed.doc.block(block).unwrap().items.len(), 10);
    assert_eq!(ed.doc.instances().count(), 2);
}

#[test]
fn a_copy_mirrored_in_a_block_edit_becomes_block_curves() {
    let (mut ed, copy, other, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    ed.edit_block(copy);
    let before = member_curves(&ed);
    // (As a script could: the other copy mirrored about the rectangle's top.)
    let top = member_line(&ed, v(0.0, 10.0), v(20.0, 10.0));
    let (_, made, _) = ed
        .mirror_with(&[], &[other], top, &Default::default())
        .expect("mirrored");
    assert_eq!(made.len(), 1);
    assert!(ed.doc.instance(made[0]).is_none());
    assert_eq!(ed.doc.instances().count(), 2);
    assert_eq!(member_curves(&ed).len(), before.len() + 5);
    ed.finish_block_edit();
    assert_eq!(ed.doc.block(block).unwrap().items.len(), 10);
}

#[test]
fn placing_a_block_in_a_block_edit_places_curves() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    ed.edit_block(copy);
    let before = member_curves(&ed).len();
    ed.place_block = Some(block);
    let mut tool = ToolKind::Block.create();
    click(&mut ed, tool.as_mut(), v(40.0, 40.0));
    assert_eq!(ed.doc.instances().count(), 2);
    assert_eq!(member_curves(&ed).len(), before + 5);
    assert_eq!(ed.selection.len(), 5);
    // The tool keeps placing; its cancel doesn't end the edit.
    click(&mut ed, tool.as_mut(), v(40.0, 80.0));
    assert_eq!(member_curves(&ed).len(), before + 10);
    tool.cancel(&mut ed);
    assert!(ed.block_edit.is_some());
    // A block can't be made inside one.
    assert!(ed.make_block("Inner").is_err());
}

#[test]
fn a_text_made_in_a_block_edit_stays_and_is_told() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let items = ed.doc.block(block).unwrap().items.clone();
    ed.edit_block(copy);
    let t = ed.add_text(drift_core::SketchText::new("Label", v(2.0, 2.0), 2.0));
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.contains("stays in the drawing")),
        "{:?}",
        ed.out.info
    );
    ed.finish_block_edit();
    assert!(ed.doc.text(t).is_some());
    assert_eq!(ed.doc.block(block).unwrap().items, items);
}

#[test]
fn a_wall_drawn_in_a_block_edit_goes_in_as_plain_geometry() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    ed.edit_block(copy);
    ed.prefs.wall_thickness = 2.0;
    let mut wall = ToolKind::Wall.create();
    for at in [v(30.0, 0.0), v(50.0, 0.0)] {
        click(&mut ed, wall.as_mut(), at);
    }
    wall.handle(Input::Finish, &mut ed);
    let (_, w) = ed.doc.walls().next().expect("a wall");
    let centre = ed.doc.path(w.centre).unwrap().curves.clone();
    let faces = w.made.curves.len();
    let poche = w.made.fills.len();
    assert!(faces > 0 && poche > 0, "{faces} faces, {poche} pochés");
    assert!(centre.iter().all(|c| ed.in_scope(*c)));
    ed.finish_block_edit();
    let b = ed.doc.block(block).unwrap();
    assert_eq!(b.items.len(), 5 + faces);
    assert_eq!(b.fills.len(), poche);
    // The centreline isn't one of them; nothing of the wall is left.
    assert!(!has_line(
        &copy_shapes(&ed, copy),
        v(30.0, 0.0),
        v(50.0, 0.0)
    ));
    assert_eq!(ed.doc.walls().count(), 0);
}

#[test]
fn finish_tells_what_a_block_leaves_out() {
    let (mut ed, copy, _, loose, _) = block_edit_fixture();
    // A dimension outside the block: the loose line's length.
    let EntityKind::Line { a: la, b: lb } = ed.doc.get(loose).unwrap().kind else {
        panic!("not a line")
    };
    let outside = ed
        .add_dimension(
            drift_core::Constraint::Distance {
                a: la,
                b: lb,
                value: 30.0,
            },
            None,
        )
        .unwrap();
    // Nothing added: no notice.
    ed.edit_block(copy);
    ed.out.notice = None;
    ed.finish_block_edit();
    assert_eq!(ed.out.notice, None);
    // A dimension on the rectangle's bottom goes into the block (#607: the copy isn't
    // turned, so the block keeps how it was drawn): nothing is left out.
    ed.edit_block(copy);
    let bottom = member_line(&ed, v(0.0, 0.0), v(20.0, 0.0));
    let EntityKind::Line { a, b } = ed.doc.get(bottom).unwrap().kind else {
        panic!("not a line")
    };
    ed.add_dimension(drift_core::Constraint::Distance { a, b, value: 20.0 }, None)
        .unwrap();
    ed.out.info = None;
    ed.finish_block_edit();
    assert_eq!(ed.out.info, None);
    let block = ed.doc.instance(copy).unwrap().block;
    let sketch = ed.doc.block(block).unwrap().sketch.clone().expect("kept");
    assert_eq!(sketch.constraint_count(), 1);
    // A dimension from the block to the loose line outside it: that one is left out.
    ed.edit_block(copy);
    let bottom = member_line(&ed, v(0.0, 0.0), v(20.0, 0.0));
    let EntityKind::Line { a, .. } = ed.doc.get(bottom).unwrap().kind else {
        panic!("not a line")
    };
    let gap = ed.doc.point(a).unwrap().distance(ed.doc.point(la).unwrap());
    ed.add_dimension(
        drift_core::Constraint::Distance {
            a,
            b: la,
            value: gap,
        },
        None,
    )
    .unwrap();
    ed.out.info = None;
    ed.finish_block_edit();
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.ends_with(": 1 left out")),
        "{:?}",
        ed.out.info
    );
    let sketch = ed.doc.block(block).unwrap().sketch.clone().expect("kept");
    assert_eq!(sketch.constraint_count(), 1);
    assert!(
        ed.doc.constraint(outside).is_some(),
        "the outside dimension stays"
    );
}

#[test]
fn undo_and_redo_of_edit_block_keep_edit_mode() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    ed.edit_block(copy);
    let edit = ed.block_edit;
    let members = member_curves(&ed);
    assert!(ed.undo());
    assert!(ed.block_edit.is_none());
    assert!(ed.redo());
    assert_eq!(ed.block_edit, edit);
    assert_eq!(ed.open_group, edit.map(|e| e.group));
    assert_eq!(member_curves(&ed), members);
    // The copy is hidden again, and Ctrl+A picks the block's curves alone.
    assert_eq!(ed.instance_at(v(0.0, 5.0), TOL), None);
    ed.select_all();
    assert_eq!(ed.selection.len(), 5);
    picks_stay_inside(&ed);
}

#[test]
fn undo_of_finish_returns_to_edit_mode() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let original = ed.doc.block(block).unwrap().clone();
    let copies: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
    ed.edit_block(copy);
    let edit = ed.block_edit;
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(2.0, 2.0));
    click(&mut ed, &mut line, v(8.0, 2.0));
    line.handle(Input::Finish, &mut ed);
    let members = member_curves(&ed);
    assert_eq!(members.len(), 6);
    ed.finish_block_edit();
    let finished = ed.doc.block(block).unwrap().clone();
    assert_eq!(finished.items.len(), 6);
    // Undo: editing again, the copy hidden and not picked, one group, the drawing's copies.
    assert!(ed.undo());
    assert_eq!(ed.block_edit, edit);
    assert_eq!(member_curves(&ed), members);
    assert!(ed.selected_instances.is_empty());
    assert_eq!(ed.instance_at(v(0.0, 5.0), TOL), None);
    assert_eq!(ed.doc.groups().count(), 1);
    let now: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
    assert_eq!(now, copies);
    assert_eq!(ed.doc.block(block), Some(&original));
    // Redo finishes again, the same.
    assert!(ed.redo());
    assert!(ed.block_edit.is_none() && ed.open_group.is_none());
    assert_eq!(ed.doc.block(block), Some(&finished));
    assert_eq!(ed.doc.groups().count(), 0);
    let now: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
    assert_eq!(now, copies);
}

#[test]
fn undo_across_switching_edits() {
    let (mut ed, a, b, _, _) = block_edit_fixture();
    ed.edit_block(a);
    let edit_a = ed.block_edit;
    // Double-clicking the other copy finishes this edit and edits that one.
    ed.edit_block(b);
    let edit_b = ed.block_edit;
    assert_eq!(edit_b.map(|e| e.instance), Some(b));
    assert!(ed.undo());
    assert!(ed.block_edit.is_none() && ed.open_group.is_none());
    assert!(ed.undo());
    assert_eq!(ed.block_edit, edit_a);
    assert!(ed.redo());
    assert!(ed.block_edit.is_none() && ed.open_group.is_none());
    assert!(ed.redo());
    assert_eq!(ed.block_edit, edit_b);
    assert_eq!(ed.doc.groups().count(), 1);
}

#[test]
fn saving_in_a_block_edit_writes_it_finished() {
    let (mut ed, copy, _, _, _) = block_edit_fixture();
    let block = ed.doc.instance(copy).unwrap().block;
    let entities = ed.doc.len();
    let copies: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
    ed.edit_block(copy);
    // A line drawn and the short line offset, in the block.
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(2.0, 2.0));
    click(&mut ed, &mut line, v(8.0, 2.0));
    line.handle(Input::Finish, &mut ed);
    let short = member_line(&ed, v(15.0, 20.0), v(18.0, 20.0));
    ed.offset(short, 2.0, v(16.0, 25.0)).expect("offset");
    let (revision, undo) = (
        ed.doc.revision(),
        ed.history.undo_label().map(str::to_owned),
    );
    let (edit, members) = (ed.block_edit, member_curves(&ed));
    let text = drift_io::save(&ed.doc_as_saved(), &Default::default());
    // Read back: the block as it stands, its copies, no group, nothing of the edit loose.
    let (saved, _) = drift_io::load(&text).expect("reads back");
    assert_eq!(saved.block(block).unwrap().items.len(), 7);
    let now: Vec<_> = saved.instances().map(|(id, i)| (id, *i)).collect();
    assert_eq!(now, copies);
    assert_eq!(saved.groups().count(), 0);
    assert_eq!(saved.offsets().count(), 0);
    assert_eq!(saved.len(), entities);
    // The edit goes on, untouched.
    assert_eq!(ed.block_edit, edit);
    assert_eq!(member_curves(&ed), members);
    assert_eq!(ed.doc.revision(), revision);
    assert_eq!(ed.history.undo_label().map(str::to_owned), undo);
    // And finishing gives the block that was saved.
    let as_saved = saved.block(block).unwrap().clone();
    ed.finish_block_edit();
    assert_eq!(ed.doc.block(block), Some(&as_saved));
    // Outside an edit, the drawing itself (no copy made).
    assert!(matches!(ed.doc_as_saved(), std::borrow::Cow::Borrowed(_)));
}

#[test]
fn generated_geometry_is_in_the_scope_through_its_record() {
    // A wall ring in an open group: its faces bound the room, which fills.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0;
    let mut wall = ToolKind::Wall.create();
    for at in [
        v(0.0, 0.0),
        v(100.0, 0.0),
        v(100.0, 60.0),
        v(0.0, 60.0),
        v(0.0, 0.0),
    ] {
        click(&mut ed, wall.as_mut(), at);
    }
    let w = ed.doc.walls().next().unwrap().1.clone();
    let centre = ed.doc.path(w.centre).unwrap().curves.clone();
    ed.selection = centre.iter().copied().collect();
    let g = ed.make_group().expect("grouped");
    // And a loose line beside it, offset.
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(200.0, 0.0));
    click(&mut ed, &mut line, v(250.0, 0.0));
    line.handle(Input::Finish, &mut ed);
    ed.open_group = Some(g);
    assert!(w.made.entities().all(|e| ed.in_scope(e)));
    let floor = ed.add_fill_at(v(50.0, 30.0)).expect("the room fills");
    let area = ed.fill_shapes().get(&floor).map(|s| s.region.area);
    assert!(
        area.is_some_and(|a| (a - 90.0 * 50.0).abs() < 1e-6),
        "{area:?}"
    );
    // An offset of a member is in the scope; one of the outside line isn't.
    let side = centre[0];
    let x = ed.offset(side, 3.0, v(50.0, 20.0)).expect("offset");
    assert!(ed.offset_curves(x).iter().all(|c| ed.in_scope(*c)));
}

#[test]
fn only_annotations_inside_an_open_group_pick() {
    let (mut ed, _) = rotated_rectangle_fixture();
    let g = ed.make_group().unwrap();
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(40.0, 0.0));
    click(&mut ed, &mut line, v(40.0, 20.0));
    line.handle(Input::Finish, &mut ed);
    click(&mut ed, &mut line, v(50.0, 0.0));
    click(&mut ed, &mut line, v(50.0, 20.0));
    line.handle(Input::Finish, &mut ed);
    let outside: Vec<EntityId> = ed
        .doc
        .iter()
        .filter(|(id, e)| !e.kind.is_point() && ed.doc.group_of(*id).is_none())
        .map(|(id, _)| id)
        .collect();
    let inside: Vec<EntityId> = ed.doc.group(g).unwrap().members.iter().copied().collect();
    let between = Constraint::Distance {
        a: outside[0],
        b: outside[1],
        value: 10.0,
    };
    let own = Constraint::Distance {
        a: inside[0],
        b: inside[2],
        value: 10.0,
    };
    assert!(ed.constraint_in_scope(&between) && ed.constraint_in_scope(&own));
    ed.open_group = Some(g);
    assert!(!ed.constraint_in_scope(&between));
    assert!(ed.constraint_in_scope(&own));
}

#[test]
fn duplicate_copies_curves_and_their_relations_then_grabs_the_copy() {
    let (mut ed, line, [a, b], _) = move_fixture();
    ed.doc.begin();
    ed.doc
        .add_constraint(drift_core::Constraint::Horizontal { line })
        .unwrap();
    // A fixed original: its copy isn't pinned there too.
    ed.doc
        .add_constraint(drift_core::Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        })
        .unwrap();
    ed.commit("Relate");
    ed.selection = [line].into();
    assert_eq!(ed.duplicate_selection(), 1);
    assert_eq!(lines(&ed.doc), 2);
    assert_eq!(
        ed.doc.constraints().count(),
        3,
        "the relation came along, not the fix"
    );
    let copy = *ed.selection.iter().next().unwrap();
    assert_ne!(copy, line);
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    click(&mut ed, &mut tool, v(5.0, 40.0));
    // The original stays; the copy moved.
    assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 0.0));
    assert_eq!(ed.doc.point(b).unwrap(), v(10.0, 0.0));
    let EntityKind::Line { a: ca, .. } = ed.doc.get(copy).unwrap().kind else {
        panic!()
    };
    assert_eq!(ed.doc.point(ca).unwrap(), v(0.0, 40.0));
    // One undo step removes the duplicate entirely.
    ed.undo();
    ed.undo();
    assert_eq!(lines(&ed.doc), 1);
}

/// #498: a copy made by Shift+D starts on top of its original. While the copy moves, the
/// original's points still start alignment guides (only the copy's own spots don't).
#[test]
fn a_duplicate_moving_off_its_original_still_gets_guides_from_it() {
    let (mut ed, line, [a, _], _) = move_fixture();
    ed.selection = [line].into();
    assert_eq!(ed.duplicate_selection(), 1);
    let copy = *ed.selection.iter().next().unwrap();
    let EntityKind::Line { a: ca, .. } = ed.doc.get(copy).unwrap().kind else {
        panic!()
    };
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let moved = ptr(&ed, &tool, v(5.0, 20.0));
    tool.handle(Input::Hover(moved), &mut ed);
    let now = ed.doc.point(ca).unwrap();
    assert!(now.distance(v(0.0, 0.0)) > 1.0, "{now:?}");
    assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 0.0));
    assert!(
        !tool.guide_excludes(&ed, v(0.0, 0.0), 1e-6),
        "the original's end still starts a guide"
    );
    assert!(!tool.snap_excludes(&ed, a) && !tool.snap_excludes(&ed, line));
    assert!(
        tool.guide_excludes(&ed, now, 1e-6),
        "the copy's end doesn't"
    );
    assert!(tool.snap_excludes(&ed, ca) && tool.snap_excludes(&ed, copy));
}

/// #264: Esc during the move Shift+D starts removes the copy (it was never moved, so it would
/// sit stacked on the original), picks the originals again, and leaves the copy on Redo.
#[test]
fn duplicate_then_esc_removes_the_copy_and_picks_the_originals_again() {
    let (mut ed, line, _, _) = move_fixture();
    ed.selection = [line].into();
    let originals = ed.picked();
    assert_eq!(ed.duplicate_selection(), 1);
    assert_eq!(lines(&ed.doc), 2);
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    tool.grab_from_copy(originals);
    // The copy follows the pointer, then Esc.
    let moved = ptr(&ed, &tool, v(5.0, 20.0));
    tool.handle(Input::Hover(moved), &mut ed);
    assert!(tool.cancel(&mut ed));
    assert_eq!(lines(&ed.doc), 1, "the copy is gone");
    assert_eq!(ed.selection, [line].into(), "the original is picked again");
    assert_eq!(ed.history.redo_label(), Some("Duplicate"));
    // (#312: it says what was done, not an error.)
    assert!(ed.out.notice.is_none());
    assert!(
        ed.out
            .info
            .take()
            .is_some_and(|n| n.contains("Copy removed"))
    );
    assert!(ed.redo());
    assert_eq!(lines(&ed.doc), 2, "Redo brings the copy back");
    // A plain G is still cancelled by putting things back, nothing undone.
    ed.selection = [line].into();
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    assert!(tool.cancel(&mut ed));
    assert_eq!(lines(&ed.doc), 2);
}

/// #264: the same for Paste, which has no originals to pick again.
#[test]
fn paste_then_esc_removes_the_pasted_copy() {
    let (mut ed, line, _, _) = move_fixture();
    ed.selection = [line].into();
    let fragment = ed.copy_fragment().unwrap();
    assert_eq!(ed.paste_fragment(&fragment, Some(v(50.0, 50.0))), Ok(1));
    assert_eq!(lines(&ed.doc), 2);
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(50.0, 50.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    tool.grab_from_copy(Default::default());
    assert!(tool.cancel(&mut ed));
    assert_eq!(lines(&ed.doc), 1);
    assert!(ed.selection.is_empty());
    assert_eq!(ed.history.redo_label(), Some("Paste"));
    assert!(ed.redo());
    assert_eq!(lines(&ed.doc), 2);
}

#[test]
fn duplicate_brings_the_fill_of_a_copied_area_and_it_follows_the_copy() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    let edges: Vec<EntityId> = (0..4)
        .map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Setup");
    let fill = ed.add_fill_at(v(5.0, 3.0)).unwrap();
    // Drawing on another layer now: the copy stays on the fill's own layer.
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    // The fill and its outline are picked, as clicking the hatched area does.
    ed.selection = edges.iter().copied().collect();
    ed.selected_fills = [fill].into();
    ed.duplicate_selection();
    assert_eq!(ed.doc.fills().count(), 2);
    let copy = *ed.selected_fills.iter().next().unwrap();
    assert_ne!(copy, fill);
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(5.0, 3.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    click(&mut ed, &mut tool, v(45.0, 3.0));
    let shapes = ed.fill_shapes();
    assert!(
        shapes[&fill].region.contains(v(5.0, 3.0)),
        "the original stays"
    );
    assert!(!shapes[&copy].lost);
    assert!(
        shapes[&copy].region.contains(v(45.0, 3.0)),
        "the copy's fill moved"
    );
    assert_eq!(
        ed.doc.fill(copy).unwrap().layer,
        ed.doc.fill(fill).unwrap().layer
    );
}

fn arcs(doc: &Document) -> usize {
    count(doc, |k| matches!(k, EntityKind::Arc { .. }))
}

#[test]
fn polygon_is_regular_with_four_freedoms() {
    let mut ed = with_auto_relations();
    let mut tool = PolygonTool::default();
    // Default: six sides, inscribed; the pointer off any 15° step.
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let corner = v(10.0, 0.0).rotate(DVec2::from_angle(0.3));
    click(&mut ed, &mut tool, corner);
    assert_eq!(lines(&ed.doc), 6);
    assert_eq!(ed.analysis().dof, Some(4), "centre, size and turn");
    let circle = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. }))
        .map(|(id, e)| (id, e.style))
        .unwrap();
    assert_eq!(circle.1, drift_core::LineKind::Construction);
    // Every side is the same length and every corner on the circle.
    let shapes: Vec<_> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| ed.doc.shape(id))
        .collect();
    for s in &shapes {
        if let Shape::Line { a, b } = s {
            assert!((a.distance(*b) - 10.0).abs() < 1e-6);
            assert!((a.length() - 10.0).abs() < 1e-6);
        }
    }

    // Circumscribed square with a typed radius (the apothem): sides 20 long, dimensioned.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.prefs.polygon_circumscribed = true;
    let mut tool = PolygonTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = ptr(&ed, &tool, v(0.0, 7.0));
    tool.handle(Input::Hover(p), &mut ed);
    tool.set_typed([Some(10.0), Some(4.0)]);
    tool.commit_typed(&p, &mut ed);
    assert_eq!(lines(&ed.doc), 4);
    assert_eq!(ed.prefs.polygon_sides, 4, "remembered");
    for (id, _) in ed.doc.iter() {
        if let Some(Shape::Line { a, b }) = ed.doc.shape(id) {
            assert!((a.distance(b) - 20.0).abs() < 1e-6);
        }
    }
    // Straight up from the centre: the top side is level, so it gets Horizontal.
    let kinds: Vec<_> = ed.doc.constraints().map(|(_, c)| c.type_name()).collect();
    assert_eq!(
        ed.analysis().dof,
        Some(2),
        "only the centre moves: {kinds:?}"
    );
}

/// A slot made by the Slot tool, its length and width typed (40 and 8), its width typed
/// again: wider and narrower alike, the ends' radii follow it (half the width). Their
/// radii are the width's, through the tangent relations, so a typed width that grows them
/// isn't one that grows a held round (#522's first build refused 8 to 12).
#[test]
fn a_slots_width_typed_again_resizes_its_ends() {
    for mode in [SlotMode::Straight, SlotMode::Centre] {
        for width in [12.0, 4.8] {
            let mut ed = with_auto_relations();
            ed.prefs.slot_mode = mode;
            let mut tool = SlotTool::default();
            click(&mut ed, &mut tool, v(0.0, 0.0));
            let p = ptr(&ed, &tool, v(20.0, 0.0));
            tool.handle(Input::Hover(p), &mut ed);
            tool.set_typed([Some(40.0), None]);
            tool.commit_typed(&p, &mut ed);
            let p = ptr(&ed, &tool, v(5.0, 3.0));
            tool.handle(Input::Hover(p), &mut ed);
            tool.set_typed([Some(8.0), None]);
            tool.commit_typed(&p, &mut ed);
            let dim = ed
                .doc
                .constraints()
                .find_map(|(id, c)| {
                    matches!(c, Constraint::PointLineDistance { value, .. } if (*value - 8.0).abs() < 1e-9)
                        .then_some(id)
                })
                .expect("the width");
            ed.set_dimension(dim, width).unwrap();
            let radii: Vec<f64> = ed
                .doc
                .iter()
                .filter(|(_, e)| matches!(e.kind, EntityKind::Arc { .. }))
                .map(|(id, _)| drift_solver::radius_of(&ed.doc, id).unwrap())
                .collect();
            assert_eq!(radii.len(), 2);
            assert!(
                radii.iter().all(|r| (r - width / 2.0).abs() < 1e-6),
                "{mode:?} {width}: {radii:?}"
            );
        }
    }
}

#[test]
fn slots_keep_their_shape_and_freedoms() {
    // Straight: two end centres, then the width.
    let mut ed = with_auto_relations();
    let mut tool = SlotTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(30.0, 10.0));
    click(&mut ed, &mut tool, v(15.0, 9.0));
    assert_eq!(
        (lines(&ed.doc), arcs(&ed.doc)),
        (3, 2),
        "two sides, an axis, two ends"
    );
    assert_eq!(ed.analysis().dof, Some(5), "two centres and a width");

    // Centre slot, horizontal, typed length and width: only the middle moves.
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.prefs.slot_mode = SlotMode::Centre;
    let mut tool = SlotTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = ptr(&ed, &tool, v(20.0, 0.0));
    tool.handle(Input::Hover(p), &mut ed);
    tool.set_typed([Some(40.0), None]);
    tool.commit_typed(&p, &mut ed);
    let p = ptr(&ed, &tool, v(5.0, 3.0));
    tool.handle(Input::Hover(p), &mut ed);
    tool.set_typed([Some(8.0), None]);
    tool.commit_typed(&p, &mut ed);
    assert_eq!((lines(&ed.doc), arcs(&ed.doc)), (3, 2));
    assert_eq!(ed.analysis().dof, Some(2), "{:?}", ed.analysis());
    let ends: Vec<DVec2> = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Arc { center, .. } => ed.doc.point(center).ok().map(|c| (id, c)),
            _ => None,
        })
        .map(|(_, c)| c)
        .collect();
    assert!(
        ends.iter().any(|c| c.distance(v(-20.0, 0.0)) < 1e-6),
        "{ends:?}"
    );
    assert!(
        ends.iter().any(|c| c.distance(v(20.0, 0.0)) < 1e-6),
        "{ends:?}"
    );

    // Arc slot: centre, start, end (drawn clockwise), width.
    let mut ed = with_auto_relations();
    ed.prefs.slot_mode = SlotMode::Arc;
    let mut tool = SlotTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(0.0, 50.0));
    click(&mut ed, &mut tool, v(40.0, 30.0));
    click(&mut ed, &mut tool, v(0.0, 54.0));
    assert_eq!((lines(&ed.doc), arcs(&ed.doc)), (0, 4));
    assert_eq!(
        ed.analysis().dof,
        Some(6),
        "centre, radius, two angles and a width"
    );
    // The short way round: no arc sweeps more than half a turn.
    for (id, _) in ed.doc.iter() {
        if let Some(Shape::Arc { sweep, .. }) = ed.doc.shape(id) {
            assert!(sweep <= PI + 1e-9, "{sweep}");
        }
    }
}

#[test]
fn ellipses_draw_snap_and_fill() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    let mut tool = EllipseTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(20.0, 0.0));
    click(&mut ed, &mut tool, v(7.0, 10.0));
    let (id, shape) = ed
        .doc
        .iter()
        .find_map(|(id, e)| {
            matches!(e.kind, EntityKind::Ellipse { .. }).then(|| (id, ed.doc.shape(id).unwrap()))
        })
        .expect("an ellipse");
    let Shape::Ellipse {
        major,
        minor,
        sweep,
        ..
    } = shape
    else {
        panic!()
    };
    assert_eq!((major, minor, sweep), (v(20.0, 0.0), 10.0, TAU));
    // Five freedoms, less one for the level axis.
    assert_eq!(ed.analysis().dof, Some(4));
    // The far end of the minor axis snaps (as a quadrant of the ellipse).
    let p = ptr(&ed, &tool, v(0.1, -9.9));
    let s = p.snap.unwrap();
    assert_eq!(
        (s.kind, s.entity),
        (drift_geom::SnapKind::Quadrant, Some(id))
    );
    assert!(s.at.distance(v(0.0, -10.0)) < 1e-9);
    // Fill inside it.
    let fill = ed
        .add_fill_at(v(5.0, 2.0))
        .expect("an area inside the ellipse");
    let shapes = ed.fill_shapes();
    assert!(!shapes[&fill].lost);
    assert!(
        !shapes[&fill].region.contains(v(19.0, 9.0)),
        "outside the curve"
    );

    // A partial ellipse, counter-clockwise from t = 0.3 to t = 2.5 (clicks on the curve).
    let mut ed = Editor::default();
    let mut tool = EllipseTool::partial();
    let on = |t: f64| v(30.0 * t.cos(), 12.0 * t.sin());
    for at in [v(0.0, 0.0), v(30.0, 0.0), v(0.0, 12.0), on(0.3), on(2.5)] {
        click(&mut ed, &mut tool, at);
    }
    let shape = ed
        .doc
        .iter()
        .find_map(|(id, e)| {
            matches!(e.kind, EntityKind::EllipseArc { .. }).then(|| ed.doc.shape(id).unwrap())
        })
        .expect("an elliptical arc");
    let Shape::Ellipse { start, sweep, .. } = shape else {
        panic!()
    };
    assert!(
        (start - 0.3).abs() < 1e-9 && (sweep - 2.2).abs() < 1e-9,
        "{start} {sweep}"
    );
    assert_eq!(ed.analysis().dof, Some(7));
}

fn beziers(doc: &Document) -> Vec<[DVec2; 4]> {
    doc.iter()
        .filter_map(|(id, _)| match doc.shape(id) {
            Some(Shape::Bezier { p }) => Some(p),
            _ => None,
        })
        .collect()
}

/// Press at `at`, drag to `to` (Alt held if `alt`), release.
fn pen_drag(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2, to: DVec2, alt: bool) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::DragStart(p, Modifiers::default()), ed);
    let mut q = Pointer::new(to, TOL);
    q.alt = alt;
    tool.handle(Input::Drag(q), ed);
    tool.handle(Input::DragEnd(q, Modifiers::default()), ed);
}

#[test]
fn pen_paths_chain_with_tab_and_their_areas_move() {
    // A closed pen path: a corner, a smooth point dragged out, another, and back to the start.
    let mut ed = Editor::default();
    ed.change_rules(|r| r.regions_need_fill = false);
    let mut tool = PenTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    pen_drag(&mut ed, &mut tool, v(20.0, 12.0), v(28.0, 12.0), false);
    pen_drag(&mut ed, &mut tool, v(40.0, 0.0), v(40.0, -6.0), false);
    click(&mut ed, &mut tool, v(0.1, 0.1));
    assert!(!tool.is_busy(), "closed");
    let curves: BTreeSet<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    assert!(beziers(&ed.doc).len() >= 2);
    // Tab's chain: the whole path, from any of its curves.
    for c in &curves {
        assert_eq!(&ed.chain_of(*c), &curves);
    }
    // Pick the area inside it, then G: it moves.
    let mut select = SelectTool::default();
    click(&mut ed, &mut select, v(20.0, 4.0));
    let region = ed.region().expect("the area is picked");
    assert_eq!(
        ed.region_curves(&region)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        curves
    );
    let start = ptr(&ed, &select, v(20.0, 4.0));
    assert!(select.key(ToolKey::G, Some(&start), &mut ed));
    select.set_typed([Some(0.0), Some(30.0)]);
    select.commit_typed(&start, &mut ed);
    let ys: Vec<f64> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) => Some(p.y),
            _ => None,
        })
        .collect();
    assert!(ys.iter().all(|y| *y >= 23.0), "{ys:?}");
}

#[test]
fn shapes_drawn_onto_another_shapes_points_stay_distinct() {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(40.0, 20.0));
    let corners = count(&ed.doc, |k| k.is_point());
    assert_eq!(corners, 4);
    let corner = ed
        .doc
        .iter()
        .find(|(id, e)| e.kind.is_point() && ed.doc.point(*id).ok() == Some(v(40.0, 20.0)))
        .map(|(id, _)| id)
        .unwrap();
    // A circle centred on the corner (the pointer snaps onto it) gets a centre of its own.
    let mut circle = CircleTool::default();
    let m = Modifiers::default();
    let start = ptr(&ed, &circle, v(40.0, 20.0));
    assert_eq!(
        start.snapped_point(),
        Some(corner),
        "the pointer snapped to the corner"
    );
    circle.handle(Input::DragStart(start, m), &mut ed);
    let end = ptr(&ed, &circle, v(50.0, 20.0));
    circle.handle(Input::Drag(end), &mut ed);
    circle.handle(Input::DragEnd(end, m), &mut ed);
    let (circle_id, centre) = ed
        .doc
        .iter()
        .find_map(|(id, e)| match e.kind {
            EntityKind::Circle { center, .. } => Some((id, center)),
            _ => None,
        })
        .unwrap();
    assert_ne!(centre, corner);
    assert_eq!(ed.doc.point(centre).ok(), Some(v(40.0, 20.0)));
    // A rectangle from the corner, a pen path started on it, and a slot ending on it too.
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(40.0, 20.0));
    click(&mut ed, &mut rect, v(60.0, 30.0));
    let mut pen = PenTool::default();
    for at in [v(40.0, 20.0), v(70.0, 50.0), v(40.0, 50.0), v(40.1, 20.1)] {
        click(&mut ed, &mut pen, at);
    }
    let mut slot = SlotTool::default();
    click(&mut ed, &mut slot, v(0.0, 20.0));
    click(&mut ed, &mut slot, v(40.0, 20.0));
    click(&mut ed, &mut slot, v(20.0, 22.0));
    let at_corner = ed
        .doc
        .iter()
        .filter(|(id, e)| e.kind.is_point() && ed.doc.point(*id).ok() == Some(v(40.0, 20.0)))
        .count();
    assert_eq!(
        at_corner, 5,
        "the corner, the centre, a corner, a path point, a slot end"
    );
    // Moving the circle leaves the first rectangle where it was.
    ed.doc.begin();
    ed.doc.translate([circle_id, centre], v(100.0, 0.0));
    ed.commit("Move");
    assert_eq!(ed.doc.point(corner).ok(), Some(v(40.0, 20.0)));
    assert_eq!(ed.doc.point(centre).ok(), Some(v(140.0, 20.0)));
    // Lines still continue from a point they start on.
    let mut line = LineTool::default();
    click(&mut ed, &mut line, v(40.0, 20.0));
    click(&mut ed, &mut line, v(40.0, -20.0));
    line.cancel(&mut ed);
    let shares = ed.doc.iter().any(|(_, e)| match e.kind {
        EntityKind::Line { a, b } => a == corner || b == corner,
        _ => false,
    });
    assert!(shares, "a line drawn from the corner shares it");
}

#[test]
fn closed_shapes_come_out_filled_when_asked() {
    use drift_core::{FillKind, Rgb};
    let mut ed = Editor::default();
    ed.prefs.fill_new_shapes = true;
    ed.prefs.fill_style = crate::fills::FillStyle {
        kind: FillKind::Solid,
        color: Some(Rgb([10, 20, 30])),
        opacity: 0.5,
        weight: None,
    };
    let fills = |ed: &Editor| ed.doc.fills().count();
    // A rectangle: filled in the same undo step.
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(40.0, 20.0));
    assert_eq!(fills(&ed), 1);
    let (id, fill) = ed.doc.fills().next().map(|(i, f)| (i, f.clone())).unwrap();
    assert_eq!(fill.boundary.len(), 4);
    assert_eq!(fill.color, Some(Rgb([10, 20, 30])));
    assert!((ed.fill_shapes()[&id].region.area - 800.0).abs() < 1e-6);
    assert!(ed.undo());
    assert_eq!(
        (fills(&ed), lines(&ed.doc)),
        (0, 0),
        "one step with the rectangle"
    );
    assert!(ed.redo());
    assert_eq!(fills(&ed), 1);
    // A circle (dragged out), a polygon, a slot and a closed pen path each get one.
    let mut tool = CircleTool::default();
    let m = Modifiers::default();
    let start = ptr(&ed, &tool, v(100.0, 0.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    let end = ptr(&ed, &tool, v(110.0, 0.0));
    tool.handle(Input::Drag(end), &mut ed);
    tool.handle(Input::DragEnd(end, m), &mut ed);
    assert_eq!(fills(&ed), 2);
    let mut tool = PolygonTool::default();
    click(&mut ed, &mut tool, v(200.0, 0.0));
    click(&mut ed, &mut tool, v(210.0, 0.0));
    assert_eq!(fills(&ed), 3);
    let mut tool = SlotTool::default();
    click(&mut ed, &mut tool, v(300.0, 0.0));
    click(&mut ed, &mut tool, v(330.0, 0.0));
    click(&mut ed, &mut tool, v(315.0, 4.0));
    assert_eq!(fills(&ed), 4);
    let mut tool = PenTool::default();
    for at in [v(400.0, 0.0), v(430.0, 0.0), v(415.0, 20.0), v(400.1, 0.1)] {
        click(&mut ed, &mut tool, at);
    }
    assert_eq!(fills(&ed), 5);
    assert!(!tool.is_busy());
    // Each is bounded by its own shape's curves alone, and shown whole.
    let shapes = ed.fill_shapes();
    assert_eq!(shapes.len(), 5);
    assert!(shapes.values().all(|s| !s.lost && !s.crossed));
    let mut sides: Vec<usize> = ed.doc.fills().map(|(_, f)| f.boundary.len()).collect();
    sides.sort_unstable();
    assert_eq!(
        sides,
        [1, 3, 4, 4, 6],
        "circle, pen path, rectangle, slot, hexagon"
    );
    // An open path gets none, nor does a shape drawn with the setting off.
    let mut tool = PenTool::default();
    for at in [v(500.0, 0.0), v(530.0, 0.0), v(515.0, 20.0)] {
        click(&mut ed, &mut tool, at);
    }
    tool.cancel(&mut ed);
    assert_eq!(fills(&ed), 5);
    ed.prefs.fill_new_shapes = false;
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(600.0, 0.0));
    click(&mut ed, &mut tool, v(640.0, 20.0));
    assert_eq!(fills(&ed), 5);
}

#[test]
fn pen_clicks_make_corners_and_drags_make_smooth_points() {
    let mut ed = Editor::default();
    let mut tool = PenTool::default();
    // Corner, smooth (dragged right), corner.
    click(&mut ed, &mut tool, v(0.0, 0.0));
    pen_drag(&mut ed, &mut tool, v(20.0, 10.0), v(28.0, 10.0), false);
    click(&mut ed, &mut tool, v(40.0, 0.0));
    tool.handle(Input::Finish, &mut ed);
    let curves = beziers(&ed.doc);
    assert_eq!(curves.len(), 2);
    assert_eq!(lines(&ed.doc), 0);
    // The first curve arrives along the mirrored handle; the second leaves along the drag.
    let first = curves.iter().find(|p| p[0] == v(0.0, 0.0)).unwrap();
    let second = curves.iter().find(|p| p[0] == v(20.0, 10.0)).unwrap();
    assert_eq!(first[2], v(12.0, 10.0));
    assert_eq!(second[1], v(28.0, 10.0));
    assert_eq!(first[3], second[0], "they share the point");
    let smooth = ed
        .doc
        .constraints()
        .filter(|(_, c)| matches!(c, Constraint::Smooth { .. }))
        .count();
    assert_eq!(smooth, 1);
    assert!(!tool.is_busy());

    // Straight clicks are lines; clicking the first point closes the path.
    let mut ed = Editor::default();
    let mut tool = PenTool::default();
    for at in [v(0.0, 0.0), v(30.0, 0.0), v(15.0, 20.0), v(0.1, 0.1)] {
        click(&mut ed, &mut tool, at);
    }
    assert_eq!(lines(&ed.doc), 3);
    assert_eq!(
        count(&ed.doc, |k| k.is_point()),
        3,
        "closed onto the first point"
    );
    assert!(!tool.is_busy(), "closing ends the path");
}

#[test]
fn pen_alt_breaks_handles_and_toggles_points() {
    let mut ed = Editor::default();
    let mut tool = PenTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    // Alt during the drag: the incoming handle stays where it was, a corner.
    pen_drag(&mut ed, &mut tool, v(20.0, 0.0), v(20.0, 10.0), true);
    click(&mut ed, &mut tool, v(40.0, 0.0));
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(
        beziers(&ed.doc).len(),
        1,
        "the first segment has no handles: a line"
    );
    assert_eq!(lines(&ed.doc), 1);
    assert!(
        ed.doc
            .constraints()
            .all(|(_, c)| !matches!(c, Constraint::Smooth { .. })),
        "a broken handle isn't smooth"
    );

    // An S-curve's middle point: Alt-click makes it a corner, and again smooth.
    let mut ed = Editor::default();
    let mut tool = PenTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    pen_drag(&mut ed, &mut tool, v(20.0, 0.0), v(25.0, 5.0), false);
    click(&mut ed, &mut tool, v(40.0, 0.0));
    tool.handle(Input::Finish, &mut ed);
    let middle = ed
        .doc
        .iter()
        .find(|(_, e)| e.kind == EntityKind::Point(v(20.0, 0.0)))
        .unwrap()
        .0;
    assert!(ed.smooth_at(middle).is_some());
    let mut p = ptr(&ed, &tool, v(20.0, 0.0));
    p.alt = true;
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!(ed.smooth_at(middle).is_none());
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!(ed.smooth_at(middle).is_some());
}

/// Click at `at` as the canvas would: snapped, then steered by the tool, with the document's
/// angle step.
fn click_steered(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2, step: Option<f64>) {
    let mut p = ptr(ed, tool, at);
    p.angle_step = step;
    tool.refine_pointer(&mut p);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn last_mark(ed: &Editor) -> drift_core::Annotation {
    ed.doc.annotations().last().map(|(_, a)| a.clone()).unwrap()
}

#[test]
fn section_lines_follow_axis_locks_and_angle_snap() {
    use super::annotate::SectionTool;
    use drift_core::Annotation;
    let mut ed = Editor::default();
    let mut tool = SectionTool::default();
    let ends = |ed: &Editor| match last_mark(ed) {
        Annotation::Section { a, b, .. } => (a, b),
        other => panic!("{other:?}"),
    };
    // X before the first click isn't claimed (it keeps its usual meaning).
    assert!(!tool.key(ToolKey::X, None, &mut ed));
    // X: the cutting line runs along X, wherever the pointer is.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    assert!(tool.key(ToolKey::X, None, &mut ed));
    assert_eq!(tool.axis_lock(), Some((v(0.0, 0.0), Axis::X)));
    click_steered(&mut ed, &mut tool, v(40.0, 13.0), None);
    assert_eq!(ends(&ed), (v(0.0, 0.0), v(40.0, 0.0)));
    assert_eq!(tool.axis_lock(), None, "the lock ends with the mark");
    // Y.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    tool.key(ToolKey::Y, None, &mut ed);
    click_steered(&mut ed, &mut tool, v(7.0, -30.0), None);
    assert_eq!(ends(&ed), (v(0.0, 0.0), v(0.0, -30.0)));
    // With angle snapping at 45°, a cut drawn at about 40° lands on 45°.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), Some(45.0));
    click_steered(&mut ed, &mut tool, v(30.0, 25.0), Some(45.0));
    let (a, b) = ends(&ed);
    let d = b - a;
    assert!((d.y.atan2(d.x).to_degrees() - 45.0).abs() < 1e-9, "{d:?}");
    // Without it, the cut goes where it is clicked.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    click_steered(&mut ed, &mut tool, v(30.0, 25.0), None);
    assert_eq!(ends(&ed), (v(0.0, 0.0), v(30.0, 25.0)));
}

#[test]
fn shift_clicks_jog_a_section_line() {
    use super::annotate::SectionTool;
    let mut ed = Editor::default();
    let mut tool = SectionTool::default();
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let click = |ed: &mut Editor, tool: &mut SectionTool, at: DVec2, mods| {
        tool.handle(Input::Click(Pointer::new(at, 0.5), mods), ed);
    };
    let plain = Modifiers::default();
    click(&mut ed, &mut tool, v(0.0, 0.0), plain);
    click(&mut ed, &mut tool, v(50.0, 0.0), shift);
    // Y runs from the corner, not from the start.
    assert!(tool.key(ToolKey::Y, None, &mut ed));
    assert_eq!(tool.axis_lock(), Some((v(50.0, 0.0), Axis::Y)));
    tool.key(ToolKey::Y, None, &mut ed);
    click(&mut ed, &mut tool, v(50.0, 90.0), shift);
    // Backspace takes that corner back.
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    click(&mut ed, &mut tool, v(50.0, 20.0), shift);
    assert_eq!(ed.doc.annotations().count(), 0, "nothing until it ends");
    click(&mut ed, &mut tool, v(100.0, 20.0), plain);
    assert!(!tool.is_busy());
    assert_eq!(
        last_mark(&ed).cutting_line(),
        [v(0.0, 0.0), v(50.0, 0.0), v(50.0, 20.0), v(100.0, 20.0)]
    );
    // The next starts afresh, and Esc gives up its corners with it.
    click(&mut ed, &mut tool, v(0.0, 50.0), plain);
    click(&mut ed, &mut tool, v(10.0, 50.0), shift);
    assert!(tool.cancel(&mut ed) && !tool.is_busy());
    click(&mut ed, &mut tool, v(0.0, 60.0), plain);
    click(&mut ed, &mut tool, v(30.0, 60.0), plain);
    assert_eq!(last_mark(&ed).cutting_line(), [v(0.0, 60.0), v(30.0, 60.0)]);
}

#[test]
fn elevations_aim_along_axis_locks_and_angle_snap() {
    use super::annotate::ElevationTool;
    use drift_core::Annotation;
    let mut ed = Editor::default();
    let mut tool = ElevationTool::default();
    let angle = |ed: &Editor| match last_mark(ed) {
        Annotation::Elevation { angle, .. } => angle,
        other => panic!("{other:?}"),
    };
    // Y: it looks straight down, though aimed well off it.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    assert!(tool.key(ToolKey::Y, None, &mut ed));
    click_steered(&mut ed, &mut tool, v(9.0, -20.0), None);
    assert_eq!(angle(&ed), -90.0);
    // X, aimed left.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    tool.key(ToolKey::X, None, &mut ed);
    click_steered(&mut ed, &mut tool, v(-20.0, 6.0), None);
    assert_eq!(angle(&ed).abs(), 180.0);
    // The document's angle step: 30° steps take 40° to 30°.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), Some(30.0));
    let toward = DVec2::from_angle(40f64.to_radians()) * 20.0;
    click_steered(&mut ed, &mut tool, toward, Some(30.0));
    assert!((angle(&ed) - 30.0).abs() < 1e-6, "{}", angle(&ed));
    // With angle snapping off, it aims where it is pointed.
    click_steered(&mut ed, &mut tool, v(0.0, 0.0), None);
    click_steered(&mut ed, &mut tool, toward, None);
    assert!((angle(&ed) - 40.0).abs() < 0.05, "{}", angle(&ed));
}

#[test]
fn a_fixed_panel_stretches_by_drag_and_by_dimension() {
    use super::rectangle::RectangleTool;
    // A 4 ft × 8 ft 11 1/16 in panel drawn from the origin (horizontal and vertical sides),
    // its corner fixed there and its height dimensioned.
    let mut ed = with_auto_relations();
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(1219.2, 2725.7));
    let point_at = |ed: &Editor, p: DVec2| {
        ed.doc
            .iter()
            .find(|(id, e)| e.kind.is_point() && ed.doc.point(*id).unwrap().distance(p) < 1e-6)
            .unwrap()
            .0
    };
    let (a, b, c, d) = (
        point_at(&ed, v(0.0, 0.0)),
        point_at(&ed, v(1219.2, 0.0)),
        point_at(&ed, v(1219.2, 2725.7)),
        point_at(&ed, v(0.0, 2725.7)),
    );
    let line = |ed: &Editor, p: EntityId, q: EntityId| {
        ed.doc
            .iter()
            .find(|(_, e)| {
                matches!(e.kind, EntityKind::Line { a, b } if (a, b) == (p, q) || (a, b) == (q, p))
            })
            .unwrap()
            .0
    };
    ed.add_constraints(
        "Fix",
        &[Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        }],
    )
    .unwrap();
    ed.add_constraints(
        "Height",
        &[Constraint::Distance {
            a: d,
            b: a,
            value: 2725.7,
        }],
    )
    .unwrap();

    // Dragging the right side half a metre in one go, the pointer also 150 mm higher (as a
    // snap to a coarse imperial grid can take it): the side can only slide sideways, and
    // does.
    let right = line(&ed, b, c);
    let mut select = SelectTool::default();
    let m = Modifiers::default();
    let start = ptr(&ed, &select, v(1219.2, 1200.0));
    select.handle(Input::DragStart(start, m), &mut ed);
    let to = ptr(&ed, &select, v(1719.2, 1350.0));
    select.handle(Input::Drag(to), &mut ed);
    select.handle(Input::DragEnd(to, m), &mut ed);
    assert!(
        (ed.doc.point(b).unwrap().x - 1719.2).abs() < 1e-6,
        "{:?}",
        ed.doc.point(b)
    );
    assert_eq!(
        ed.doc.point(a).unwrap(),
        v(0.0, 0.0),
        "the fixed corner stays"
    );
    let _ = right;

    // A width dimension of 1500 takes it there.
    ed.add_constraints(
        "Width",
        &[Constraint::HorizontalDistance {
            a,
            b,
            value: 1500.0,
        }],
    )
    .expect("a width from the fixed corner");
    assert!((ed.doc.point(c).unwrap().x - 1500.0).abs() < 1e-6);
    assert!((ed.doc.point(c).unwrap().y - 2725.7).abs() < 1e-6);
}

#[test]
fn collinear_between_level_lines_is_not_taken_as_implied() {
    use super::rectangle::RectangleTool;
    use crate::editor::EditError;
    // Two rectangles with level sides, the left one held: its corner fixed and its height
    // dimensioned. Their tops are level but at different heights.
    let mut ed = with_auto_relations();
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(40.0, 30.0));
    let mut tool = RectangleTool::default();
    click(&mut ed, &mut tool, v(60.0, 0.0));
    click(&mut ed, &mut tool, v(90.0, 50.0));
    let point_at = |ed: &Editor, p: DVec2| {
        ed.doc
            .iter()
            .find(|(id, e)| e.kind.is_point() && ed.doc.point(*id).unwrap().distance(p) < 1e-6)
            .unwrap()
            .0
    };
    let line_between = |ed: &Editor, p: EntityId, q: EntityId| {
        ed.doc
            .iter()
            .find(|(_, e)| {
                matches!(e.kind, EntityKind::Line { a, b } if (a, b) == (p, q) || (a, b) == (q, p))
            })
            .unwrap()
            .0
    };
    let (a, d) = (point_at(&ed, v(0.0, 0.0)), point_at(&ed, v(0.0, 30.0)));
    let left_top = line_between(&ed, point_at(&ed, v(40.0, 30.0)), d);
    let right_top = line_between(
        &ed,
        point_at(&ed, v(90.0, 50.0)),
        point_at(&ed, v(60.0, 50.0)),
    );
    ed.add_constraints(
        "Fix",
        &[Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        }],
    )
    .unwrap();
    ed.add_constraints(
        "Height",
        &[Constraint::Distance {
            a: d,
            b: a,
            value: 30.0,
        }],
    )
    .unwrap();
    let collinear = Constraint::Collinear {
        a: left_top,
        b: right_top,
    };
    ed.add_constraints("Collinear", &[collinear])
        .expect("collinear holds something new: the heights");
    let p = point_at(&ed, v(90.0, 30.0));
    assert!((ed.doc.point(p).unwrap().y - 30.0).abs() < 1e-6);
    // Now it is implied.
    assert!(matches!(
        ed.add_constraints("Collinear", &[collinear]),
        Err(EditError::Redundant)
    ));
}

#[test]
fn selection_filters_pick_only_edges_or_only_points() {
    use crate::editor::PickFilter;
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    ed.commit("Setup");
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    let boxed = |ed: &mut Editor, tool: &mut SelectTool| {
        ed.selection.clear();
        let start = ptr(ed, tool, v(-2.0, -2.0));
        tool.handle(Input::DragStart(start, m), ed);
        let end = ptr(ed, tool, v(12.0, 8.0));
        tool.handle(Input::Drag(end), ed);
        tool.handle(Input::DragEnd(end, m), ed);
        ed.selection.clone()
    };
    // Anything: a box takes the curves (their end points come with them).
    assert_eq!(boxed(&mut ed, &mut tool), l.iter().copied().collect());
    // Edges only: the box takes the four lines; a click on a corner takes a line, not the
    // point; a click inside picks no area.
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Edges);
    let picked = boxed(&mut ed, &mut tool);
    assert_eq!(picked, l.iter().copied().collect());
    ed.selection.clear();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(ed.selection.len() == 1 && l.iter().any(|id| ed.selection.contains(id)));
    click(&mut ed, &mut tool, v(5.0, 3.0));
    assert!(ed.selected_region.is_none(), "no areas with a filter on");
    // Points only: the box takes the four corners; a click on a line takes nothing.
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Points);
    let picked = boxed(&mut ed, &mut tool);
    assert_eq!(picked, c.iter().copied().collect());
    ed.selection.clear();
    click(&mut ed, &mut tool, v(5.0, 0.0));
    assert!(ed.selection.is_empty());
    click(&mut ed, &mut tool, v(10.0, 6.0));
    assert_eq!(ed.selection, [c[2]].into());
    // A grouped rectangle: a click takes the whole group, with Blocks & groups off too
    // (#261), and so does a box round one of its lines.
    ed.selection = l.iter().copied().collect();
    ed.prefs.pick_filter = PickFilter::ALL;
    ed.make_group();
    ed.selection.clear();
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Edges);
    click(&mut ed, &mut tool, v(5.0, 0.0));
    assert_eq!(ed.selection, l.iter().copied().collect());
    ed.selection.clear();
    let start = ptr(&ed, &tool, v(-1.0, -1.0));
    tool.handle(Input::DragStart(start, m), &mut ed);
    let end = ptr(&ed, &tool, v(11.0, 1.0));
    tool.handle(Input::Drag(end), &mut ed);
    tool.handle(Input::DragEnd(end, m), &mut ed);
    assert_eq!(
        ed.selection,
        l.iter().copied().collect(),
        "a box round one line"
    );
    ed.prefs.pick_filter = ed
        .prefs
        .pick_filter
        .with(crate::editor::PickKind::Blocks, true);
    click(&mut ed, &mut tool, v(5.0, 0.0));
    assert_eq!(ed.selection, l.iter().copied().collect());
    // Blocks & groups alone: a click on a grouped line still takes the group's curves.
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Blocks);
    ed.selection.clear();
    click(&mut ed, &mut tool, v(5.0, 0.0));
    assert_eq!(ed.selection, l.iter().copied().collect());
}

/// #261: a click on the fill of a shape in a group picks the whole group with the filter's
/// Blocks & groups off too.
#[test]
fn a_grouped_shapes_fill_picks_the_group_with_blocks_off() {
    use crate::editor::{PickFilter, PickKind};
    let mut ed = Editor::default();
    ed.prefs.fill_new_shapes = true;
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    let fill = ed.fill_new_shape(&l).unwrap();
    // A loose line beside it, in the same group.
    let a = ed.doc.add_point(v(20.0, 0.0));
    let b = ed.doc.add_point(v(30.0, 0.0));
    let loose = ed.doc.add_line(a, b).unwrap();
    ed.commit("Setup");
    ed.selection = l.iter().copied().chain([loose]).collect();
    ed.make_group().unwrap();
    ed.selection.clear();
    ed.selected_fills.clear();
    ed.prefs.pick_filter = PickFilter::ALL.with(PickKind::Blocks, false);
    let mut tool = SelectTool::default();
    click(&mut ed, &mut tool, v(5.0, 3.0));
    assert!(ed.selection.contains(&loose), "{:?}", ed.selection);
    assert!(l.iter().all(|s| ed.selection.contains(s)));
    assert!(ed.selected_fills.contains(&fill));
}

/// #261: a wall in a group picks the whole group with the filter's Blocks & groups off too.
#[test]
fn a_grouped_wall_picks_the_group_with_blocks_off() {
    use crate::editor::{PickFilter, PickKind};
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = [
        v(0.0, 0.0),
        v(4000.0, 0.0),
        v(0.0, 2000.0),
        v(1000.0, 2000.0),
    ]
    .map(|at| ed.doc.add_point(at));
    let centre = ed.doc.add_line(p[0], p[1]).unwrap();
    let loose = ed.doc.add_line(p[2], p[3]).unwrap();
    ed.commit("Lines");
    let w = ed.walls_from_curves(&[centre]).unwrap()[0];
    ed.selection = ed.wall_curves(w).into_iter().chain([loose]).collect();
    ed.make_group().unwrap();
    ed.selection.clear();
    ed.prefs.pick_filter = PickFilter::ALL.with(PickKind::Blocks, false);
    assert!(ed.wall_pick_set(w).contains(&loose));
    let face = *ed.doc.wall(w).unwrap().made.curves.values().next().unwrap();
    assert!(
        ed.pick_set(face).contains(&loose),
        "a face picks the wall's group"
    );
}

#[test]
fn chain_mode_runs_dimensions_along_a_row_and_ends_with_an_overall() {
    use super::dimension::DimensionTool;
    use crate::editor::DimMode;
    // Three wall ends along y = 0, and a wall standing at x = 40.
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = [0.0, 10.0, 25.0].map(|x| ed.doc.add_point(v(x, 0.0)));
    let (foot, top) = (
        ed.doc.add_point(v(40.0, 0.0)),
        ed.doc.add_point(v(40.0, 20.0)),
    );
    ed.doc.add_line(foot, top).unwrap();
    ed.commit("Setup");
    let rows = |ed: &Editor| -> Vec<(EntityId, EntityId, f64, bool)> {
        ed.doc
            .constraints()
            .filter_map(|(id, c)| match *c {
                Constraint::HorizontalDistance { a, b, value } => {
                    Some((a, b, value, ed.doc.is_driven(id)))
                }
                _ => None,
            })
            .collect()
    };
    ed.prefs.dim_mode = DimMode::Chain;
    ed.prefs.dim_overall = true;
    let mut tool = DimensionTool::default();
    // The first: two points, placed above them.
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(10.0, 0.0));
    click(&mut ed, &mut tool, v(5.0, 8.0));
    ed.out.pending_edit = None;
    assert_eq!(rows(&ed), vec![(p[0], p[1], 10.0, false)]);
    // Plain clicks go on along the row: a point, then the wall (its nearer end, the foot).
    click(&mut ed, &mut tool, v(25.0, 0.0));
    click(&mut ed, &mut tool, v(40.0, 3.0));
    assert_eq!(
        rows(&ed)[1..],
        [(p[1], p[2], 15.0, false), (p[2], foot, 15.0, false)]
    );
    // A click on nothing is let go: the row goes on. Esc ends it, with the overall
    // outside the row, as a reference.
    click(&mut ed, &mut tool, v(20.0, -30.0));
    assert_eq!(rows(&ed).len(), 3);
    assert!(tool.run.is_some(), "still chaining");
    tool.cancel(&mut ed);
    let all = rows(&ed);
    assert_eq!(all.len(), 4, "{all:?}");
    assert_eq!(all[3], (p[0], foot, 40.0, true));
    let overall = ed.doc.constraints().last().unwrap().0;
    let chain = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(c, Constraint::HorizontalDistance { .. }))
        .unwrap()
        .0;
    let (oy, cy) = (
        ed.doc.placement(overall).unwrap().y,
        ed.doc.placement(chain).unwrap().y,
    );
    assert!(oy > cy, "outside the chain: {oy} {cy}");
    assert!(tool.run.is_none());

    // Baseline: each from the first point, each a step further out; no overall.
    let mut ed2 = Editor::default();
    ed2.doc.begin();
    let q = [0.0, 10.0, 25.0, 40.0].map(|x| ed2.doc.add_point(v(x, 0.0)));
    ed2.commit("Setup");
    ed2.prefs.dim_mode = DimMode::Baseline;
    ed2.prefs.dim_overall = true;
    let mut tool = DimensionTool::default();
    click(&mut ed2, &mut tool, v(0.0, 0.0));
    click(&mut ed2, &mut tool, v(10.0, 0.0));
    click(&mut ed2, &mut tool, v(5.0, 8.0));
    click(&mut ed2, &mut tool, v(25.0, 0.0));
    click(&mut ed2, &mut tool, v(40.0, 0.0));
    tool.handle(Input::Finish, &mut ed2);
    let all = rows(&ed2);
    assert_eq!(
        all.iter().map(|r| (r.0, r.1, r.2)).collect::<Vec<_>>(),
        vec![(q[0], q[1], 10.0), (q[0], q[2], 25.0), (q[0], q[3], 40.0)]
    );

    // Single: a plain click starts afresh (Shift+click still goes on).
    let mut ed3 = Editor::default();
    ed3.doc.begin();
    for x in [0.0, 10.0, 25.0] {
        ed3.doc.add_point(v(x, 0.0));
    }
    ed3.commit("Setup");
    let mut tool = DimensionTool::default();
    click(&mut ed3, &mut tool, v(0.0, 0.0));
    click(&mut ed3, &mut tool, v(10.0, 0.0));
    click(&mut ed3, &mut tool, v(5.0, 8.0));
    click(&mut ed3, &mut tool, v(25.0, 0.0));
    assert_eq!(rows(&ed3).len(), 1, "a new pick, not a chain");
}

#[test]
fn closed_areas_can_be_found_per_layer() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let other = ed.doc.add_layer(drift_core::Layer::new("Furniture"));
    // A 20 × 10 room, and a line across it on another layer.
    let c = [v(0.0, 0.0), v(20.0, 0.0), v(20.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap();
    }
    let (a, b) = (
        ed.doc.add_point(v(10.0, -5.0)),
        ed.doc.add_point(v(10.0, 15.0)),
    );
    let across = ed.doc.add_line(a, b).unwrap();
    ed.doc.set_entity_layer(across, other).unwrap();
    ed.commit("Setup");
    // All together, the line cuts the room in two.
    assert_eq!(ed.regions().len(), 2);
    // Per layer, the room is whole.
    ed.change_rules(|r| r.regions_by_layer = true);
    let regions = ed.regions();
    assert_eq!(regions.len(), 1);
    assert!((regions[0].area - 200.0).abs() < 1e-6);
    // Its outline is the room's four lines (the curve indices still name the right ones).
    let outline = ed.region_curves(&regions[0]);
    assert_eq!(outline.len(), 4);
    assert!(!outline.contains(&across));
    // A wall moved to the other layer leaves the room open.
    let wall = ed
        .doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Line { a, .. } if a == c[0]))
        .unwrap()
        .0;
    ed.doc.begin();
    ed.doc.set_entity_layer(wall, other).unwrap();
    ed.commit("Layer");
    assert!(ed.regions().is_empty());
    ed.change_rules(|r| r.regions_by_layer = false);
    assert_eq!(ed.regions().len(), 2);
}

#[test]
fn fractional_inches_read_write_and_save() {
    use drift_core::{LengthFormat, Units};
    let mut ed = Editor::default();
    let units = Units {
        length: LengthFormat::FractionalInch,
        ..Units::default()
    };
    ed.set_units(units);
    let inch = drift_core::units::MM_PER_INCH;
    for (typed, inches) in [
        ("35 1/2", 35.5),
        ("108", 108.0),
        ("3/8", 0.375),
        ("9'", 108.0),
    ] {
        let v = ed
            .evaluate_text(typed, drift_core::Kind::Length)
            .unwrap_or_else(|e| panic!("{typed}: {e:?}"))
            .value;
        assert!((v - inches * inch).abs() < 1e-9, "{typed}: {v}");
    }
    assert_eq!(ed.doc.units().format_length(35.5 * inch), "35 1/2\"");
    let saved = drift_io::save(&ed.doc, &Default::default());
    assert!(saved.contains("fractional_in"), "{saved}");
    let (loaded, _) = drift_io::load(&saved).unwrap();
    assert_eq!(loaded.units().length, LengthFormat::FractionalInch);
}

#[test]
fn areas_are_picked_only_where_filled_when_asked() {
    let mut ed = Editor::default();
    ed.doc.begin();
    // Two rooms side by side; the right one hatched.
    let p = [
        v(0.0, 0.0),
        v(10.0, 0.0),
        v(20.0, 0.0),
        v(20.0, 10.0),
        v(10.0, 10.0),
        v(0.0, 10.0),
    ]
    .map(|q| ed.doc.add_point(q));
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0), (1, 4)] {
        ed.doc.add_line(p[a], p[b]).unwrap();
    }
    ed.commit("Setup");
    ed.add_fill_at(v(15.0, 5.0)).unwrap();
    ed.change_rules(|r| r.regions_need_fill = true);
    let mut tool = SelectTool::default();
    // The empty room: nothing.
    click(&mut ed, &mut tool, v(5.0, 5.0));
    assert!(ed.selected_region.is_none() && ed.selected_fills.is_empty());
    // The filled one: its fill.
    click(&mut ed, &mut tool, v(15.0, 5.0));
    assert_eq!(ed.selected_fills.len(), 1);
    // Off: the empty room's area.
    ed.change_rules(|r| r.regions_need_fill = false);
    click(&mut ed, &mut tool, v(5.0, 5.0));
    assert!(ed.region().is_some());
}

#[test]
fn copies_of_blocks_offer_snap_points() {
    use drift_core::{Block, BlockItem, Instance};
    use drift_geom::SnapKind;
    let mut ed = Editor::default();
    // A table: a 20 × 10 top with a round sink, placed at (100, 50) turned a quarter turn.
    let line = |a: DVec2, b: DVec2| BlockItem {
        hidden: false,
        under: false,
        shape: Shape::Line { a, b },
        style: drift_core::LineKind::Solid,
        appearance: Default::default(),
    };
    ed.doc.begin();
    let block = ed.doc.add_block(Block {
        name: "Table".into(),
        fills: Vec::new(),
        profile: false,
        items: vec![
            line(v(0.0, 0.0), v(20.0, 0.0)),
            line(v(20.0, 0.0), v(20.0, 10.0)),
            line(v(20.0, 10.0), v(0.0, 10.0)),
            line(v(0.0, 10.0), v(0.0, 0.0)),
            BlockItem {
                hidden: false,
                under: false,
                shape: Shape::Circle {
                    center: v(14.0, 5.0),
                    radius: 2.0,
                },
                style: drift_core::LineKind::Solid,
                appearance: Default::default(),
            },
        ],
        ..Default::default()
    });
    ed.doc
        .add_instance(Instance {
            block,
            at: v(100.0, 50.0),
            angle: 90.0,
            scale: 1.0,
            mirror: false,
            layer: Default::default(),
            set: drift_core::blocks::AS_DRAWN,
        })
        .unwrap();
    ed.commit("Setup");
    let options = SnapOptions {
        tolerance: 1.0,
        grid: None,
        from: None,
    };
    let snap = |ed: &Editor, p: DVec2| ed.snap(p, options, |_| false);
    // Turned a quarter turn about its base point: the top runs from (90, 50) to (100, 70).
    let b = ed.instance_bounds(ed.doc.instances().next().unwrap().0);
    assert!(b.min.distance(v(90.0, 50.0)) < 1e-9 && b.max.distance(v(100.0, 70.0)) < 1e-9);
    // A corner of the box (and of the top), the middle of a side, the centre, the sink's
    // centre.
    let s = snap(&ed, v(90.4, 69.7)).expect("a corner");
    assert!(s.at.distance(v(90.0, 70.0)) < 1e-9 && s.kind == SnapKind::Endpoint);
    let s = snap(&ed, v(95.3, 69.6)).expect("a side's middle");
    assert!(s.at.distance(v(95.0, 70.0)) < 1e-9 && s.kind == SnapKind::Midpoint);
    let s = snap(&ed, v(95.4, 59.7)).expect("the centre");
    assert!(s.at.distance(v(95.0, 60.0)) < 1e-9);
    let sink = v(95.0, 64.0);
    let s = snap(&ed, sink + v(0.3, 0.2)).expect("the sink's centre");
    assert!(s.at.distance(sink) < 1e-9 && s.kind == SnapKind::Center);
    // Away from it: nothing.
    assert!(snap(&ed, v(130.0, 30.0)).is_none());
}

/// Two circles' outer arcs, meeting at notches top and bottom: (0, ±8).
fn notched_fixture() -> (Editor, EntityId, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let top = ed.doc.add_point(v(0.0, 8.0));
    let bottom = ed.doc.add_point(v(0.0, -8.0));
    let ca = ed.doc.add_point(v(-6.0, 0.0));
    let cb = ed.doc.add_point(v(6.0, 0.0));
    ed.doc.add_arc(ca, top, bottom).unwrap();
    ed.doc.add_arc(cb, bottom, top).unwrap();
    ed.commit("Arcs");
    (ed, top, bottom)
}

#[test]
fn two_arcs_meeting_at_a_notch_are_filleted() {
    let (mut ed, top, _) = notched_fixture();
    assert!(ed.corner(top).is_err(), "not two lines");
    let arc = ed.fillet(top, 2.0).unwrap();
    // Tangent outside both circles: 10 + 2 from each centre.
    let Some(Shape::Arc { center, radius, .. }) = ed.doc.shape(arc) else {
        panic!("an arc");
    };
    let expect = v(0.0, (144.0f64 - 36.0).sqrt());
    assert!(center.distance(expect) < 1e-9, "{center}");
    assert!((radius - 2.0).abs() < 1e-9);
    assert_eq!(arcs(&ed.doc), 3);
    // Still one closed outline.
    assert_eq!(ed.regions().len(), 1);
    // It is a fillet: re-sized in place, and its corner put back.
    let f = ed.fillet_at(arc).expect("a fillet");
    assert!(f.corner.distance(v(0.0, 8.0)) < 1e-9, "{}", f.corner);
    ed.refillet(arc, 3.0).unwrap();
    let Some(Shape::Arc { center, radius, .. }) = ed.doc.shape(arc) else {
        panic!("an arc");
    };
    assert!(
        center.distance(v(0.0, (169.0f64 - 36.0).sqrt())) < 1e-7,
        "{center}"
    );
    assert!((radius - 3.0).abs() < 1e-7);
    ed.remove_corner_cut(arc).unwrap();
    assert_eq!(arcs(&ed.doc), 2);
    assert_eq!(ed.regions().len(), 1);
    let corner = ed
        .doc
        .iter()
        .find(|(id, e)| {
            e.kind.is_point()
                && ed
                    .doc
                    .point(*id)
                    .is_ok_and(|p| p.distance(v(0.0, 8.0)) < 1e-9)
        })
        .map(|(id, _)| id)
        .expect("the corner is back");
    assert!(ed.fillet_corner(corner).is_ok());
}

#[test]
fn a_line_meeting_an_arc_is_filleted_with_the_tool() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(10.0, 0.0));
    let corner = ed.doc.add_point(v(0.0, 10.0));
    let far = ed.doc.add_point(v(-10.0, 20.0));
    let quarter = ed.doc.add_arc(c, s, corner).unwrap();
    let line = ed.doc.add_line(corner, far).unwrap();
    ed.commit("Line and arc");
    // Click the corner, move out, click: a fillet the size the pointer gives.
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 10.0));
    assert!(tool.is_modal(), "the corner is taken");
    tool.handle(Input::Finish, &mut ed);
    let arc = ed
        .doc
        .iter()
        .find(|(id, e)| matches!(e.kind, EntityKind::Arc { .. }) && *id != quarter)
        .map(|(id, _)| id)
        .expect("a fillet");
    let Some(Shape::Arc { center, radius, .. }) = ed.doc.shape(arc) else {
        panic!("an arc");
    };
    // Tangent to both: the line's distance, and outside the quarter circle.
    let Some(Shape::Line { a, b }) = ed.doc.shape(line) else {
        panic!("a line");
    };
    let to_line = (center - a).perp_dot((b - a).normalize()).abs();
    assert!((to_line - radius).abs() < 1e-7, "{to_line} vs {radius}");
    assert!((center.length() - (10.0 + radius)).abs() < 1e-7);
    assert!(ed.fillet_at(arc).is_some());
    assert!(ed.analysis().conflicts.is_empty());
    // One undo step.
    ed.undo();
    assert_eq!(arcs(&ed.doc), 1);
}

#[test]
fn a_smooth_join_has_nothing_to_round() {
    // A line running on tangent from an arc's end.
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(10.0, 0.0));
    let corner = ed.doc.add_point(v(0.0, 10.0));
    let far = ed.doc.add_point(v(-10.0, 10.0));
    ed.doc.add_arc(c, s, corner).unwrap();
    ed.doc.add_line(corner, far).unwrap();
    ed.commit("Smooth");
    assert!(ed.fillet(corner, 1.0).is_err());
}

fn relate_all(ed: &mut Editor, label: &str) -> usize {
    let option = ed
        .relation_options()
        .into_iter()
        .find(|o| o.label == label)
        .unwrap_or_else(|| panic!("no {label} option"));
    // As the menus do: only what isn't there yet.
    let missing = ed.missing_relations(&option);
    ed.add_constraints(label, &missing).unwrap();
    missing.len()
}

/// Lines at (x0, y0)–(x1, y1).
fn some_lines(ed: &mut Editor, ends: &[[f64; 4]]) -> Vec<EntityId> {
    ed.doc.begin();
    let ids = ends
        .iter()
        .map(|[x0, y0, x1, y1]| {
            let a = ed.doc.add_point(v(*x0, *y0));
            let b = ed.doc.add_point(v(*x1, *y1));
            ed.doc.add_line(a, b).unwrap()
        })
        .collect();
    ed.commit("Lines");
    ids
}

fn direction(ed: &Editor, line: EntityId) -> DVec2 {
    let Some(Shape::Line { a, b }) = ed.doc.shape(line) else {
        panic!("a line");
    };
    (b - a).normalize()
}

#[test]
fn three_lines_are_made_parallel_or_collinear_at_once() {
    let mut ed = Editor::default();
    let lines = some_lines(
        &mut ed,
        &[
            [0.0, 0.0, 10.0, 1.0],
            [0.0, 5.0, 10.0, 4.0],
            [0.0, 9.0, 10.0, 11.0],
        ],
    );
    ed.selection = lines.iter().copied().collect();
    let labels: Vec<_> = ed.relation_options().iter().map(|o| o.label).collect();
    assert!(labels.contains(&"Parallel") && labels.contains(&"Collinear"));
    assert!(
        !labels.contains(&"Perpendicular"),
        "three lines can't all be"
    );
    assert_eq!(relate_all(&mut ed, "Parallel"), 2);
    let d0 = direction(&ed, lines[0]);
    assert!(
        lines
            .iter()
            .all(|l| direction(&ed, *l).perp_dot(d0).abs() < 1e-9)
    );
    ed.undo();

    // With two already parallel, only the third is tied in, so nothing is said twice.
    ed.selection = [lines[1], lines[2]].into();
    relate_all(&mut ed, "Parallel");
    ed.selection = lines.iter().copied().collect();
    assert_eq!(relate_all(&mut ed, "Parallel"), 1);
    assert!(ed.analysis().conflicts.is_empty());
    // All parallel now: shown as on (the pie lights it, and choosing it takes all three off).
    let parallel = ed
        .relation_options()
        .into_iter()
        .find(|o| o.label == "Parallel")
        .unwrap();
    assert!(ed.has_relations(&parallel));
    assert_eq!(ed.existing_relations(&parallel).len(), 2);

    ed.undo();
    ed.undo();
    assert_eq!(relate_all(&mut ed, "Collinear"), 2);
    let Some(Shape::Line { a, .. }) = ed.doc.shape(lines[0]) else {
        panic!()
    };
    let d0 = direction(&ed, lines[0]);
    for l in &lines {
        let Some(Shape::Line { a: p, b: q }) = ed.doc.shape(*l) else {
            panic!()
        };
        assert!((p - a).perp_dot(d0).abs() < 1e-7 && (q - a).perp_dot(d0).abs() < 1e-7);
    }
}

#[test]
fn several_points_and_curves_are_related_at_once() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let points: Vec<_> = [v(0.0, 0.0), v(5.0, 1.0), v(9.0, -2.0)]
        .map(|p| ed.doc.add_point(p))
        .into();
    let c = ed.doc.add_point(v(5.0, 20.0));
    let circle = ed.doc.add_circle(c, 4.0).unwrap();
    ed.commit("Points");
    // Three points level.
    ed.selection = points.iter().copied().collect();
    assert_eq!(relate_all(&mut ed, "Horizontal"), 2);
    let y = ed.doc.point(points[0]).unwrap().y;
    assert!(
        points
            .iter()
            .all(|p| (ed.doc.point(*p).unwrap().y - y).abs() < 1e-9)
    );
    ed.undo();
    // All three on the circle.
    ed.selection = points.iter().copied().chain([circle]).collect();
    assert_eq!(relate_all(&mut ed, "On curve"), 3);
    let (centre, r) = (ed.doc.point(c).unwrap(), 4.0);
    let r_now = drift_solver::radius_of(&ed.doc, circle).unwrap_or(r);
    assert!(
        points
            .iter()
            .all(|p| (ed.doc.point(*p).unwrap().distance(centre) - r_now).abs() < 1e-7)
    );
    // Two lines tangent to the circle at once.
    ed.undo();
    let lines = some_lines(
        &mut ed,
        &[[-10.0, 10.0, 20.0, 12.0], [-10.0, 30.0, 20.0, 29.0]],
    );
    ed.selection = lines.iter().copied().chain([circle]).collect();
    assert_eq!(relate_all(&mut ed, "Tangent"), 2);
    assert!(ed.analysis().conflicts.is_empty());
}

/// Three level lines held equal and parallel, the middle one joined by an arc to the top
/// one's left end, as drawn: (editor, [bottom, middle, top]).
fn equal_ladder() -> (Editor, [EntityId; 3]) {
    let mut ed = Editor::default();
    let lines = some_lines(
        &mut ed,
        &[
            [0.0, 0.0, 80.0, 0.0],
            [-20.0, 25.0, 60.0, 25.0],
            [50.0, 60.0, 130.0, 60.0],
        ],
    );
    let [bottom, middle, top] = [lines[0], lines[1], lines[2]];
    ed.doc.begin();
    let ends = |ed: &Editor, l| match ed.doc.get(l).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) => (a, b),
        _ => panic!(),
    };
    let (_, middle_end) = ends(&ed, middle);
    let (top_start, _) = ends(&ed, top);
    // An arc from the middle line's right end (60, 25) up to the top line's left end
    // (50, 60), its centre as far from each.
    let c = ed.doc.add_point(v(10.0, 2075.0 / 70.0));
    ed.doc.add_arc(c, middle_end, top_start).unwrap();
    for (a, b) in [(bottom, middle), (middle, top)] {
        ed.doc.add_constraint(Constraint::Equal { a, b }).unwrap();
        ed.doc
            .add_constraint(Constraint::Parallel { a, b })
            .unwrap();
    }
    ed.doc
        .add_constraint(Constraint::Horizontal { line: bottom })
        .unwrap();
    ed.commit("Ladder");
    (ed, [bottom, middle, top])
}

fn ends_at(ed: &Editor, line: EntityId) -> (DVec2, DVec2) {
    let Some(Shape::Line { a, b }) = ed.doc.shape(line) else {
        panic!("a line");
    };
    (a, b)
}

#[test]
fn trimming_a_line_held_equal_leaves_the_rest_where_it_is() {
    let (mut ed, [bottom, middle, top]) = equal_ladder();
    // Something to cut the middle line at x = 20.
    ed.doc.begin();
    let p = ed.doc.add_point(v(20.0, 10.0));
    let q = ed.doc.add_point(v(20.0, 40.0));
    ed.doc.add_line(p, q).unwrap();
    ed.commit("Cutter");
    let before = (ends_at(&ed, bottom), ends_at(&ed, top));
    // Trim the middle line's left piece.
    ed.trim_at(middle, v(0.0, 25.0)).unwrap();
    // The others haven't moved, and the middle line is cut where it was clicked.
    assert_eq!((ends_at(&ed, bottom), ends_at(&ed, top)), before);
    let (a, b) = ends_at(&ed, middle);
    assert!(
        a.distance(v(20.0, 25.0)) < 1e-9 && b.distance(v(60.0, 25.0)) < 1e-9,
        "{a} {b}"
    );
    // Its equal lengths came off (it's shorter now); parallel stays, since it still holds.
    let on_middle = |ed: &Editor, f: fn(&Constraint) -> bool| {
        ed.doc
            .constraints_on(middle)
            .filter(|id| ed.doc.constraint(*id).is_some_and(f))
            .count()
    };
    assert_eq!(on_middle(&ed, |c| matches!(c, Constraint::Equal { .. })), 0);
    assert_eq!(
        on_middle(&ed, |c| matches!(c, Constraint::Parallel { .. })),
        2
    );
    assert!(
        ed.out
            .info
            .as_deref()
            .is_some_and(|n| n.contains("Equal ×2")),
        "{:?}",
        ed.out.info
    );
    // One undo brings the line and its relations back.
    ed.undo();
    assert_eq!(on_middle(&ed, |c| matches!(c, Constraint::Equal { .. })), 2);
}

#[test]
fn a_dimension_that_a_reshape_would_break_refuses_it() {
    let mut ed = Editor::default();
    let lines = some_lines(&mut ed, &[[0.0, 0.0, 10.0, 0.0], [20.0, -5.0, 20.0, 5.0]]);
    let (a, b) = match ed.doc.get(lines[0]).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) => (a, b),
        _ => panic!(),
    };
    ed.add_dimension(Constraint::Distance { a, b, value: 10.0 }, None)
        .unwrap();
    let err = ed.extend_at(lines[0], v(9.0, 0.0)).unwrap_err();
    assert!(err.to_string().contains("distance"), "{err}");
    assert_eq!(ends_at(&ed, lines[0]).1, v(10.0, 0.0), "nothing changed");
}

// ---- Perpendicular and tangent snaps and guides ----

/// A pointer as the canvas makes it with perpendicular and tangent snaps on.
fn ptr_square(ed: &Editor, tool: &dyn Tool, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.directions = true;
    p.snap = ed.index.snap(
        at,
        SnapOptions {
            tolerance: TOL,
            grid: None,
            from: tool.snap_from(),
        },
        |id| tool.snap_excludes(ed, id),
    );
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

fn click_square(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr_square(ed, tool, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

/// The newest line's id and end points.
fn newest_line(ed: &Editor) -> (EntityId, DVec2, DVec2) {
    let (id, a, b) = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { a, b } => Some((id, a, b)),
            _ => None,
        })
        .max_by_key(|(id, ..)| *id)
        .unwrap();
    (id, ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap())
}

fn base_line(ed: &mut Editor, a: DVec2, b: DVec2) -> EntityId {
    ed.doc.begin();
    let (pa, pb) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let line = ed.doc.add_line(pa, pb).unwrap();
    ed.commit("Line");
    line
}

#[test]
fn lines_snap_square_onto_a_line_and_keep_it() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    let base = base_line(&mut ed, v(0.0, 0.0), v(20.0, 0.0));
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(5.0, 10.0));
    let p = ptr_square(&ed, &tool, v(5.2, 0.3));
    let snap = p.snap.unwrap();
    assert_eq!(
        (snap.kind, snap.entity, snap.at),
        (drift_geom::SnapKind::Perpendicular, Some(base), v(5.0, 0.0))
    );
    assert_eq!(p.auto_relation(), Some(GuideKind::Perpendicular(base)));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, a, b) = newest_line(&ed);
    assert!(close(a, v(5.0, 10.0)) && close(b, v(5.0, 0.0)));
    let cs = constraints(&ed);
    assert!(cs.contains(&Constraint::Perpendicular { a: line, b: base }));
    assert!(
        cs.iter()
            .any(|c| matches!(c, Constraint::PointOnCurve { curve, .. } if *curve == base)),
        "the end is kept on the line: {cs:?}"
    );
    // Square, not vertical: no axis relation as well.
    assert!(line_relations(&ed).is_empty());
}

#[test]
fn lines_snap_tangent_and_radial_to_circles() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let circle = ed.doc.add_circle(c, 5.0).unwrap();
    ed.commit("Circle");
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(10.0, 0.0));
    // From (10, 0) the line touches the circle at 60 degrees.
    let touch = DVec2::from_angle(60f64.to_radians()) * 5.0;
    let p = ptr_square(&ed, &tool, touch + v(0.2, 0.2));
    assert_eq!(p.snap.map(|s| s.kind), Some(drift_geom::SnapKind::Tangent));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, _, b) = newest_line(&ed);
    assert!(close(b, touch), "{b:?}");
    assert!(constraints(&ed).contains(&Constraint::Tangent { a: line, b: circle }));

    // On from the touching point, square onto the circle: along the radius, through the centre.
    let far = DVec2::from_angle(240f64.to_radians()) * 5.0;
    let p = ptr_square(&ed, &tool, far + v(0.2, -0.1));
    assert_eq!(
        p.snap.map(|s| s.kind),
        Some(drift_geom::SnapKind::Perpendicular)
    );
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, _, b) = newest_line(&ed);
    assert!(close(b, far), "{b:?}");
    assert!(constraints(&ed).contains(&Constraint::PointOnCurve {
        point: c,
        curve: line
    }));
}

#[test]
fn without_auto_relations_the_snaps_only_place_points() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = false;
    base_line(&mut ed, v(0.0, 0.0), v(20.0, 0.0));
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(5.0, 10.0));
    let mut p = ptr_square(&ed, &tool, v(5.2, 0.3));
    p.relations = false;
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (_, _, b) = newest_line(&ed);
    assert!(close(b, v(5.0, 0.0)));
    assert!(constraints(&ed).is_empty(), "{:?}", constraints(&ed));
}

#[test]
fn drawing_on_from_a_line_follows_a_square_guide() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(0.0, 0.0));
    click_square(&mut ed, &mut tool, v(10.0, 5.0));
    let (first, ..) = newest_line(&ed);
    // Square to (10, 5) from its end: along (-1, 2).
    let dir = v(-1.0, 2.0).normalize();
    let on_guide = v(10.0, 5.0) + dir * 10.0;
    let p = ptr_square(&ed, &tool, on_guide + dir.perp() * 0.3);
    let guide = p.guide.unwrap();
    assert_eq!(guide.kind, GuideKind::Perpendicular(first));
    assert!(close(p.pos(), on_guide), "{:?}", p.pos());
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (second, _, b) = newest_line(&ed);
    assert!(close(b, on_guide));
    assert!(constraints(&ed).contains(&Constraint::Perpendicular {
        a: second,
        b: first
    }));

    // Turned off: no guide, the point goes where the pointer is.
    let mut p = Pointer::new(on_guide, TOL);
    p.directions = false;
    tool.refine_pointer(&mut p);
    assert_eq!(p.guide, None);
}

#[test]
fn square_to_a_level_line_stays_a_vertical_relation() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(0.0, 0.0));
    click_square(&mut ed, &mut tool, v(10.0, 0.0));
    let p = ptr_square(&ed, &tool, v(10.2, 8.0));
    assert_eq!(p.auto_relation(), Some(GuideKind::Vertical));
}

#[test]
fn drawing_on_from_an_arc_follows_its_tangent() {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(5.0, 0.0));
    let e = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    ed.commit("Arc");
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(0.1, 5.1)); // the arc's end
    assert_eq!(tool.chain_end(), Some(e));
    // A slanting tangent: from (5, 0) the arc leaves straight up, so use the end at (0, 5),
    // which leaves along -X. Off to the side of it by less than the tolerance.
    let p = ptr_square(&ed, &tool, v(-8.0, 5.3));
    assert_eq!(p.guide.map(|g| g.kind), Some(GuideKind::Tangent(arc)));
    assert!(close(p.pos(), v(-8.0, 5.0)));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, ..) = newest_line(&ed);
    assert!(constraints(&ed).contains(&Constraint::Tangent { a: line, b: arc }));
    assert!(
        line_relations(&ed).is_empty(),
        "tangent rather than horizontal"
    );
}

/// A partial ellipse about the origin (semi-axes 8 along X and 4), counter-clockwise from
/// -30° to 135°: (editor, arc, its start and end points, its major-axis point).
fn ellipse_arc_fixture() -> (Editor, EntityId, [EntityId; 2], EntityId) {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let major = ed.doc.add_point(v(8.0, 0.0));
    let minor = ed.doc.add_point(v(0.0, 4.0));
    let at = |degrees: f64| {
        let t = degrees.to_radians();
        v(8.0 * t.cos(), 4.0 * t.sin())
    };
    let s = ed.doc.add_point(at(-30.0));
    let e = ed.doc.add_point(at(135.0));
    let arc = ed.doc.add_ellipse_arc(c, major, minor, s, e).unwrap();
    ed.commit("Partial ellipse");
    (ed, arc, [s, e], major)
}

/// A pen curve from (0, 0) to (10, 0) arching up; with `flat_end`, its second handle sits on
/// its end (no length): (editor, curve, its anchors, its handles).
fn pen_curve_fixture(flat_end: bool) -> (Editor, EntityId, [EntityId; 2], [EntityId; 2]) {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let c1 = ed.doc.add_point(v(2.0, 6.0));
    let c2 = ed
        .doc
        .add_point(if flat_end { v(10.0, 0.0) } else { v(9.0, 4.0) });
    let b = ed.doc.add_point(v(10.0, 0.0));
    let curve = ed.doc.add_bezier(a, c1, c2, b).unwrap();
    ed.commit("Curve");
    (ed, curve, [a, b], [c1, c2])
}

/// The direction `curve` leaves its end `point` in.
fn end_dir(ed: &Editor, curve: EntityId, point: EntityId) -> DVec2 {
    tangent_arc::tangents_at(&ed.doc, point)
        .into_iter()
        .find(|(id, _)| *id == curve)
        .map(|(_, d)| d)
        .expect("curve ends at the point")
}

/// The newest entity other than a point.
fn newest_curve(ed: &Editor) -> EntityId {
    ed.doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .max()
        .unwrap()
}

/// `new` leaves `point` straight back along `old`: tangent there, not a corner.
fn assert_tangent_at(ed: &Editor, old: EntityId, new: EntityId, point: EntityId) {
    let (d_old, d_new) = (end_dir(ed, old, point), end_dir(ed, new, point));
    assert!(
        (d_old + d_new).length() < 1e-7,
        "{d_old} vs {d_new}: not tangent"
    );
}

/// Start a tangent arc on `point` and end it at `to`: the new arc.
fn tangent_arc_from(ed: &mut Editor, point: EntityId, to: DVec2) -> EntityId {
    let mut tool = TangentArcTool::default();
    let from = ed.doc.point(point).unwrap();
    click(ed, &mut tool, from);
    assert_eq!(tool.chain_end(), Some(point), "started on the end");
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    click(ed, &mut tool, to);
    assert!(ed.out.notice.is_none(), "{:?} at {to}", ed.out.notice);
    let arc = newest_curve(ed);
    assert!(matches!(
        ed.doc.get(arc).unwrap().kind,
        EntityKind::Arc { .. }
    ));
    arc
}

#[test]
fn tangent_arcs_start_on_partial_ellipses() {
    for end in 0..2 {
        let (mut ed, ellipse, ends, major) = ellipse_arc_fixture();
        let point = ends[end];
        let from = ed.doc.point(point).unwrap();
        let dir = end_dir(&ed, ellipse, point);
        // Off to the left of the way it leaves.
        let arc = tangent_arc_from(&mut ed, point, from + dir * 6.0 + dir.perp() * 3.0);
        assert_tangent_at(&ed, ellipse, arc, point);
        assert!(constraints(&ed).contains(&Constraint::Tangent { a: arc, b: ellipse }));
        assert!(ed.analysis().conflicts.is_empty());
        // Turn and stretch the ellipse: the arc stays tangent to it.
        assert!(ed.move_point_to(major, v(7.0, 3.0)));
        assert!(ed.doc.point(major).unwrap().distance(v(7.0, 3.0)) < 1e-6);
        assert_tangent_at(&ed, ellipse, arc, point);
    }
}

#[test]
fn tangent_arcs_start_on_pen_curves() {
    for flat_end in [false, true] {
        for end in 0..2 {
            let (mut ed, curve, ends, handles) = pen_curve_fixture(flat_end);
            let point = ends[end];
            let from = ed.doc.point(point).unwrap();
            let dir = end_dir(&ed, curve, point);
            if flat_end && end == 1 {
                // No handle at the end: along the other handle.
                assert!((dir - (v(10.0, 0.0) - v(2.0, 6.0)).normalize()).length() < 1e-12);
            }
            let arc = tangent_arc_from(&mut ed, point, from + dir * 6.0 - dir.perp() * 3.0);
            assert_tangent_at(&ed, curve, arc, point);
            assert!(constraints(&ed).contains(&Constraint::Tangent { a: arc, b: curve }));
            assert!(ed.analysis().conflicts.is_empty());
            // Swing the handle that sets the direction: the arc follows.
            let handle = if end == 0 || flat_end {
                handles[0]
            } else {
                handles[1]
            };
            let to = ed.doc.point(handle).unwrap() + v(-1.5, 1.0);
            assert!(ed.move_point_to(handle, to));
            assert_tangent_at(&ed, curve, arc, point);
            if flat_end && end == 1 {
                // Pulled out, the handle at the end takes over the direction (turned a
                // little from the other handle's).
                let back = DVec2::from_angle(0.3).rotate(-end_dir(&ed, curve, point));
                let out = ed.doc.point(point).unwrap() + back * 2.0;
                assert!(ed.move_point_to(handles[1], out));
                assert!(ed.doc.point(handles[1]).unwrap().distance(out) < 1e-6);
                assert_tangent_at(&ed, curve, arc, point);
                let dir = end_dir(&ed, curve, point);
                let now = ed.doc.point(point).unwrap() - ed.doc.point(handles[1]).unwrap();
                assert!(dir.dot(now.normalize()) > 1.0 - 1e-9, "{dir}");
                // Swung right round in one go, it doesn't fold the arc back into a cusp.
                let round = ed.doc.point(point).unwrap() + v(2.0, 1.0);
                ed.move_point_to(handles[1], round);
                assert_tangent_at(&ed, curve, arc, point);
            }
        }
    }
}

#[test]
fn tangent_arcs_chain_on_from_a_curve() {
    let (mut ed, curve, [_, b], _) = pen_curve_fixture(false);
    let mut tool = TangentArcTool::default();
    click(&mut ed, &mut tool, v(10.0, 0.0));
    let dir = end_dir(&ed, curve, b);
    click(
        &mut ed,
        &mut tool,
        v(10.0, 0.0) + dir * 5.0 + dir.perp() * 2.0,
    );
    let first = newest_curve(&ed);
    let joint = tool.chain_end().unwrap();
    let next = ed.doc.point(joint).unwrap() + v(3.0, -6.0);
    click(&mut ed, &mut tool, next);
    let second = newest_curve(&ed);
    assert_ne!(first, second);
    assert_tangent_at(&ed, first, second, joint);
    assert_eq!(tangents(&ed), 2);
}

#[test]
fn lines_draw_on_tangent_from_partial_ellipses_and_curves() {
    let ellipse = {
        let (ed, arc, [_, e], major) = ellipse_arc_fixture();
        (ed, arc, e, major)
    };
    let pen = {
        let (ed, curve, [a, _], [c1, _]) = pen_curve_fixture(false);
        (ed, curve, a, c1)
    };
    for (mut ed, curve, point, mover) in [ellipse, pen] {
        let from = ed.doc.point(point).unwrap();
        let mut tool = LineTool::default();
        click_square(&mut ed, &mut tool, from + v(0.1, 0.1));
        assert_eq!(tool.chain_end(), Some(point));
        let dir = end_dir(&ed, curve, point);
        let on_guide = from + dir * 8.0;
        let p = ptr_square(&ed, &tool, on_guide + dir.perp() * 0.3);
        assert_eq!(p.guide.map(|g| g.kind), Some(GuideKind::Tangent(curve)));
        assert!(close(p.pos(), on_guide), "{:?}", p.pos());
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        let (line, ..) = newest_line(&ed);
        assert_tangent_at(&ed, curve, line, point);
        assert!(constraints(&ed).contains(&Constraint::Tangent { a: line, b: curve }));
        // Editing the curve keeps the line along it.
        let to = ed.doc.point(mover).unwrap() + v(-1.0, 2.0);
        assert!(ed.move_point_to(mover, to));
        assert_tangent_at(&ed, curve, line, point);

        // A in a polyline carries on with a tangent arc from the line's end, as before.
        let mut arcs = TangentArcTool::default();
        arcs.continue_from(tool.chain_end().unwrap(), &mut ed);
        assert!(arcs.is_busy());
    }
}

#[test]
fn tangency_to_a_partial_ellipse_or_curve_needs_a_shared_end() {
    let (mut ed, curve, [a, _], _) = pen_curve_fixture(false);
    ed.doc.begin();
    let p = ed.doc.add_point(v(0.0, 0.0));
    let q = ed.doc.add_point(v(-5.0, 0.0));
    let apart = ed.doc.add_line(p, q).unwrap();
    let r = ed.doc.add_point(v(-3.0, -5.0));
    let joined = ed.doc.add_line(a, r).unwrap();
    ed.commit("Lines");
    let tangent = |a, b| Constraint::Tangent { a, b };
    assert!(ed.doc.validate(&tangent(apart, curve)).is_err());
    assert!(ed.doc.validate(&tangent(joined, curve)).is_ok());
    // Selected together, the joined line and curve are offered Tangent; the other isn't.
    let offered = |ed: &Editor| {
        ed.relation_options()
            .into_iter()
            .find(|o| o.label == "Tangent")
    };
    ed.selection = [apart, curve].into();
    assert!(offered(&ed).is_none());
    ed.selection = [joined, curve].into();
    let option = offered(&ed).expect("Tangent offered");
    // Applied, it turns the line to leave along the curve's first handle.
    ed.add_constraints("Tangent", &option.constraints).unwrap();
    assert_tangent_at(&ed, curve, joined, a);
}

/// A square whose top-left corner is an arc's centre point (the rectangle snapped to it) and
/// whose bottom-left corner sits on another arc's centre without sharing it, as in a D-shaped
/// outline with a square drawn against where its rounded end begins.
fn corners_on_centres_fixture() -> (Editor, EntityId, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let top = ed.doc.add_point(v(0.0, 0.0));
    let s1 = ed.doc.add_point(v(30.0, 0.0));
    let e1 = ed.doc.add_point(v(0.0, 30.0));
    ed.doc.add_arc(top, s1, e1).unwrap();
    let centre2 = ed.doc.add_point(v(0.0, -20.0));
    let s2 = ed.doc.add_point(v(0.0, -50.0));
    let e2 = ed.doc.add_point(v(30.0, -20.0));
    ed.doc.add_arc(centre2, s2, e2).unwrap();
    let right_top = ed.doc.add_point(v(15.0, 0.0));
    let right_bottom = ed.doc.add_point(v(15.0, -20.0));
    let bottom = ed.doc.add_point(v(0.0, -20.0));
    let corners = [top, right_top, right_bottom, bottom];
    for i in 0..4 {
        ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap();
    }
    ed.commit("Arcs and square");
    (ed, top, centre2)
}

#[test]
fn corners_on_arc_centres_are_filleted() {
    let (mut ed, top, centre2) = corners_on_centres_fixture();
    let mut tool = FilletTool::default();
    // On the centre the square shares, and on the one it only sits on.
    for at in [v(0.0, 0.0), v(0.0, -20.0)] {
        click(&mut ed, &mut tool, at);
        assert!(
            tool.is_modal(),
            "the corner at {at} is taken: {:?}",
            ed.out.notice
        );
        tool.handle(Input::Finish, &mut ed);
        assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    }
    assert_eq!(arcs(&ed.doc), 4, "two fillets");
    assert_eq!(lines(&ed.doc), 4);
    // The arcs keep their centres.
    assert!(ed.doc.contains(top) && ed.doc.contains(centre2));
    assert_eq!(ed.doc.users_of(top).count(), 1);
    assert_eq!(ed.regions().len(), 1, "the square is still closed");
}

#[test]
fn corners_on_arc_centres_are_chamfered() {
    let (mut ed, _, _) = corners_on_centres_fixture();
    let mut tool = ChamferTool::default();
    for at in [v(0.0, 0.0), v(0.0, -20.0)] {
        click(&mut ed, &mut tool, at);
        assert!(
            tool.is_modal(),
            "the corner at {at} is taken: {:?}",
            ed.out.notice
        );
        tool.handle(Input::Finish, &mut ed);
    }
    assert_eq!(lines(&ed.doc), 6, "two cuts");
}

#[test]
fn a_corner_that_cant_be_filleted_says_why() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let hub = ed.doc.add_point(v(0.0, 0.0));
    for to in [v(10.0, 0.0), v(0.0, 10.0), v(-10.0, -10.0)] {
        let p = ed.doc.add_point(to);
        ed.doc.add_line(hub, p).unwrap();
    }
    ed.commit("Three lines");
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(!tool.is_modal());
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(notice.contains("3 curves meet here"), "{notice}");
    // An open end: only one curve.
    ed.out.notice = None;
    click(&mut ed, &mut tool, v(10.0, 0.0));
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(notice.contains("only one curve ends here"), "{notice}");
}

#[test]
fn the_fillet_readout_says_default_before_a_size_is_set() {
    let ed = Editor::default();
    let tool = FilletTool::default();
    let mut p = ptr(&ed, &tool, v(0.0, 0.0));
    p.units.length = drift_core::units::LengthFormat::FractionalInch;
    assert_eq!(tool.measurement(&p).as_deref(), Some("R default"));
}

/// A line from (0, 0) to (10, 0), a text at (0, 20), a free note at (30, 0), a leader note on
/// the line's start with its text at (-10, 10), and a section mark from (40, -5) to (40, 5).
fn mixed_fixture() -> (
    Editor,
    EntityId,
    drift_core::TextId,
    [drift_core::AnnotationId; 3],
) {
    use drift_core::{Anchor, Annotation, Leader, NoteStyle};
    let mut ed = Editor::default();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(10.0, 0.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    let text = ed
        .doc
        .add_text(drift_core::SketchText::new("Hall", v(0.0, 20.0), 3.0));
    let note = |at, leaders| Annotation::Note {
        text: "Note".into(),
        at,
        leaders,
        style: NoteStyle::default(),
    };
    let free = ed
        .doc
        .add_annotation(note(v(30.0, 0.0), Vec::new()))
        .unwrap();
    let leadered = ed
        .doc
        .add_annotation(note(v(-10.0, 10.0), vec![Leader::to(Anchor::Point(a))]))
        .unwrap();
    let section = ed
        .doc
        .add_annotation(Annotation::Section {
            set: Default::default(),
            via: Vec::new(),
            a: v(40.0, -5.0),
            b: v(40.0, 5.0),
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: None,
        })
        .unwrap();
    ed.commit("Setup");
    (ed, line, text, [free, leadered, section])
}

fn box_select(ed: &mut Editor, tool: &mut SelectTool, from: DVec2, to: DVec2, m: Modifiers) {
    let start = ptr(ed, tool, from);
    tool.handle(Input::DragStart(start, m), ed);
    let end = ptr(ed, tool, to);
    tool.handle(Input::Drag(end), ed);
    tool.handle(Input::DragEnd(end, m), ed);
}

fn note_label(ed: &Editor, id: drift_core::AnnotationId) -> DVec2 {
    crate::labels::label_world(&ed.doc, ed.doc.annotation(id).unwrap()).unwrap()
}

#[test]
fn boxes_pick_text_and_hand_annotations_to_the_app() {
    use crate::editor::PickFilter;
    let (mut ed, line, text, _) = mixed_fixture();
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    // All: a window takes the line and the text, and leaves the annotations to the app.
    box_select(&mut ed, &mut tool, v(-20.0, -10.0), v(50.0, 30.0), m);
    assert!(ed.selection.contains(&line));
    assert_eq!(ed.selected_texts, [text].into());
    let b = ed.out.box_pick.take().expect("the box, for the app");
    assert!(!b.crossing && b.mode == crate::picks::BoxMode::Replace);
    // A window round only part of the text doesn't take it; a crossing box does.
    let o = ed.text_outline(text).unwrap().bounds;
    let mid = (o.min + o.max) * 0.5;
    box_select(&mut ed, &mut tool, o.min - v(1.0, 1.0), mid, m);
    assert!(ed.selected_texts.is_empty());
    ed.out.box_pick = None;
    // (From beside the text: a drag that starts on it moves it.)
    let beside = v(o.max.x + 1.0, o.max.y + 1.0);
    box_select(&mut ed, &mut tool, beside, mid, m);
    assert_eq!(ed.selected_texts, [text].into());
    assert!(ed.out.box_pick.take().unwrap().crossing);
    // Text only: the same window takes the text and no geometry; a click on the line picks
    // nothing.
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Text);
    box_select(&mut ed, &mut tool, v(-20.0, -10.0), v(50.0, 30.0), m);
    assert!(ed.selection.is_empty());
    assert_eq!(ed.selected_texts, [text].into());
    click(&mut ed, &mut tool, v(5.0, 0.0));
    assert!(ed.selection.is_empty() && ed.selected_texts.is_empty());
    // Annotations only: no geometry or text, only the box for the app.
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Annotations);
    box_select(&mut ed, &mut tool, v(-20.0, -10.0), v(50.0, 30.0), m);
    assert!(ed.selection.is_empty() && ed.selected_texts.is_empty());
    assert!(ed.out.box_pick.is_some());
    click(&mut ed, &mut tool, mid);
    assert!(
        ed.selected_texts.is_empty(),
        "text isn't picked with Annotations"
    );
    // Edges: a box takes no text; Shift adds to what is picked.
    ed.prefs.pick_filter = PickFilter::ALL;
    box_select(&mut ed, &mut tool, v(-20.0, 15.0), v(50.0, 30.0), m);
    assert_eq!(ed.selected_texts, [text].into());
    ed.prefs.pick_filter = PickFilter::only(crate::editor::PickKind::Edges);
    let shift = Modifiers { shift: true, ..m };
    box_select(&mut ed, &mut tool, v(-20.0, -10.0), v(50.0, 30.0), shift);
    assert!(ed.selection.contains(&line));
    assert_eq!(ed.selected_texts, [text].into(), "kept: Shift adds");
}

#[test]
fn text_and_annotations_move_with_the_geometry() {
    use drift_core::{Annotation, AnnotationRef};
    let (mut ed, line, text, [free, leadered, section]) = mixed_fixture();
    ed.selection = [line].into();
    ed.selected_texts = [text].into();
    ed.annotation_picks = [free, leadered, section]
        .map(AnnotationRef::Annotation)
        .to_vec();
    let before = note_label(&ed, leadered);
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(5.0, 0.0));
    tool.set_typed([Some(5.0), Some(2.0)]);
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    tool.commit_typed(&p, &mut ed);
    let d = v(5.0, 2.0);
    assert_eq!(ed.doc.text(text).unwrap().at, v(0.0, 20.0) + d);
    assert!((note_label(&ed, free) - (v(30.0, 0.0) + d)).length() < 1e-9);
    assert!((note_label(&ed, leadered) - (before + d)).length() < 1e-6);
    match ed.doc.annotation(section) {
        Some(Annotation::Section { a, b, .. }) => {
            assert_eq!((*a, *b), (v(40.0, -5.0) + d, v(40.0, 5.0) + d));
        }
        _ => panic!("not a section mark"),
    }
    // One undo step puts it all back.
    ed.undo();
    assert_eq!(ed.doc.text(text).unwrap().at, v(0.0, 20.0));
    assert!((note_label(&ed, free) - v(30.0, 0.0)).length() < 1e-9);

    // Only the leader note picked: its text moves, its tip stays on the line's end.
    ed.selection.clear();
    ed.selected_texts.clear();
    ed.annotation_picks = vec![AnnotationRef::Annotation(leadered)];
    assert_eq!(ed.nudge(v(0.0, 3.0)), Some(true));
    assert!((note_label(&ed, leadered) - (before + v(0.0, 3.0))).length() < 1e-6);
    let start = ed.doc.get(line).unwrap().kind.ends().unwrap()[0];
    assert_eq!(ed.doc.point(start).unwrap(), v(0.0, 0.0));
}

#[test]
fn text_and_annotations_turn_with_the_geometry() {
    use drift_core::{Annotation, AnnotationRef};
    let (mut ed, _, text, [free, _, section]) = mixed_fixture();
    ed.selected_texts = [text].into();
    ed.annotation_picks = vec![
        AnnotationRef::Annotation(free),
        AnnotationRef::Annotation(section),
    ];
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(0.0, 0.0));
    assert!(tool.key(ToolKey::R, Some(&p), &mut ed));
    // About the pick's middle, a quarter turn.
    let pivot = tool.spin.as_ref().unwrap().pivot;
    tool.set_typed([Some(90.0), None]);
    tool.commit_typed(&p, &mut ed);
    let turn = |q: DVec2| pivot + (q - pivot).perp();
    let t = ed.doc.text(text).unwrap();
    assert!((t.at - turn(v(0.0, 20.0))).length() < 1e-9);
    assert!((t.angle - 90.0).abs() < 1e-9);
    assert!((note_label(&ed, free) - turn(v(30.0, 0.0))).length() < 1e-9);
    let Some(Annotation::Section { a, .. }) = ed.doc.annotation(section) else {
        panic!("not a section mark")
    };
    assert!((*a - turn(v(40.0, -5.0))).length() < 1e-9);
}

#[test]
fn mirror_copy_and_delete_take_text_and_annotations_along() {
    use drift_core::{Annotation, AnnotationRef};
    let (mut ed, line, text, [free, leadered, section]) = mixed_fixture();
    // A vertical axis at x = 50.
    ed.doc.begin();
    let (p, q) = (
        ed.doc.add_point(v(50.0, -50.0)),
        ed.doc.add_point(v(50.0, 50.0)),
    );
    let axis = ed.doc.add_line(p, q).unwrap();
    ed.commit("Axis");
    let pick_all = |ed: &mut Editor| {
        ed.selection = [line].into();
        ed.selected_texts = [text].into();
        ed.annotation_picks = [free, leadered, section]
            .map(AnnotationRef::Annotation)
            .to_vec();
    };
    pick_all(&mut ed);
    let riders = ed.riders();
    let (_, _, (texts, notes)) = ed.mirror_with(&[line], &[], axis, &riders).unwrap();
    assert_eq!((texts.len(), notes.len()), (1, 3));
    assert_eq!(ed.doc.texts().count(), 2);
    // The free note lands mirrored; the section mark looks the other way.
    assert!((note_label(&ed, notes[0]) - v(70.0, 0.0)).length() < 1e-9);
    let Some(Annotation::Section { a, flip, .. }) = ed.doc.annotation(notes[2]) else {
        panic!("not a section mark")
    };
    assert!((*a - v(60.0, -5.0)).length() < 1e-9 && *flip);
    // The leader note's copy points at the mirrored line's end.
    let Some(Annotation::Note { leaders, .. }) = ed.doc.annotation(notes[1]) else {
        panic!("not a note")
    };
    let tip = ed.doc.anchor_pos(&leaders[0].to).unwrap();
    assert!((tip - v(100.0, 0.0)).length() < 1e-6, "{tip}");
    // The copied text still reads forwards.
    assert_eq!(ed.doc.text(texts[0]).unwrap().angle, 0.0);
    ed.undo();
    assert_eq!(ed.doc.annotations().count(), 3);

    // Shift+D copies them too, and the copies become the pick.
    pick_all(&mut ed);
    let n = ed.duplicate_selection();
    assert_eq!(n, 5, "the line, the text and three annotations");
    assert_eq!(ed.doc.annotations().count(), 6);
    assert_eq!(ed.picked_notes().len(), 3);
    assert!(!ed.picked_notes().contains(&free));
    ed.undo();

    // Delete takes all of it, with a picked dimension, in one step.
    ed.doc.begin();
    let dim = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: p,
            b: q,
            value: 100.0,
        })
        .unwrap();
    ed.commit("Dimension");
    pick_all(&mut ed);
    ed.annotation_picks.push(AnnotationRef::Dimension(dim));
    ed.delete_selection_with(&[]);
    assert_eq!(ed.doc.annotations().count(), 0);
    assert_eq!(ed.doc.texts().count(), 0);
    assert!(ed.doc.constraint(dim).is_none());
    assert!(ed.doc.get(line).is_none());
    assert!(ed.annotation_picks.is_empty() && ed.selected_texts.is_empty());
    ed.undo();
    assert_eq!(ed.doc.annotations().count(), 3);
    assert!(ed.doc.constraint(dim).is_some());
}

/// Dragging a filled circle away from one it overlapped (2026-10-21): its fill follows it,
/// growing from the crescent it was found as into the whole disc, and neither jumps into
/// the other circle nor is left behind; the other circle's fill stays put. Whichever
/// circle is dragged, and whether the fill came with the circle or from a click in it.
#[test]
fn a_fill_follows_its_circle_dragged_off_one_it_overlapped() {
    for (fill_on_create, drag_b) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(v(0.0, 0.0));
        let ca = ed.doc.add_circle(a, 40.0).unwrap();
        ed.commit("Circle a");
        ed.prefs.fill_new_shapes = fill_on_create;
        ed.doc.begin();
        let b = ed.doc.add_point(v(70.0, 0.0));
        let cb = ed.doc.add_circle(b, 45.0).unwrap();
        let made = ed.fill_new_shape(&[cb]);
        ed.commit("Circle b");
        // With the circles overlapping, a click in either finds a crescent.
        let fb = made.unwrap_or_else(|| ed.add_fill_at(v(90.0, 0.0)).unwrap());
        let fa = ed.add_fill_at(v(-20.0, 0.0)).unwrap();
        let _ = ed.fill_shapes();
        let (moved, centre, step) = if drag_b {
            (cb, b, v(10.0, 2.0))
        } else {
            (ca, a, v(-10.0, 2.0))
        };
        let dragged: Vec<Param> = [centre].into_iter().flat_map(Param::point).collect();
        ed.doc.begin();
        for k in 1..=12 {
            assert!(ed.drag(&[moved], step, &dragged));
            // (The canvas looks at the fills every frame.)
            let shapes = ed.fill_shapes();
            for (f, c, r) in [(fb, b, 45.0), (fa, a, 40.0)] {
                let shape = &shapes[&f];
                let at = ed.doc.point(c).unwrap();
                assert!(
                    !shape.lost && shape.region.contains(at),
                    "create {fill_on_create} drag_b {drag_b} step {k}: fill {f} at {:?}, circle at {at:?}",
                    shape.region.centroid
                );
                if k >= 3 {
                    assert!(
                        (shape.region.area - PI * r * r).abs() < 1e-6,
                        "the whole disc"
                    );
                }
            }
        }
        ed.commit("Move");
        for (f, c) in [(fb, cb), (fa, ca)] {
            let fill = ed.doc.fill(f).unwrap().clone();
            assert_eq!(
                fill.boundary,
                vec![c],
                "create {fill_on_create} drag_b {drag_b}"
            );
            let shapes = ed.fill_shapes();
            assert!(shapes[&f].region.contains(fill.seed), "its seed is inside");
        }
        assert!(ed.undo());
        let shapes = ed.fill_shapes();
        assert!(shapes.values().all(|s| !s.lost));
    }
}

/// With automatic relations off, moving an arc piece away from the pieces it shares a
/// centre with lets go of the centre (the piece takes a copy of the point). Confirming the
/// move applies it again from the original geometry, with another copy: the drag's cached
/// solver scope, keyed on counts alone, still held the first (2026-10-21: a crash in the
/// solver on confirming the move).
#[test]
fn a_move_confirmed_after_letting_go_of_a_shared_centre_solves() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(50.0, 0.0));
    let e = ed.doc.add_point(v(-50.0, 0.0));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    ed.commit("Arc");
    ed.split_at(arc, v(-30.0, 40.0)).unwrap();
    ed.split_at(arc, v(30.0, 40.0)).unwrap();
    let middle = ed
        .doc
        .iter()
        .find(|(_, en)| match en.kind {
            EntityKind::Arc { start, end, .. } => {
                ed.doc.point(start).unwrap().y > 1.0 && ed.doc.point(end).unwrap().y > 1.0
            }
            _ => false,
        })
        .map(|(id, _)| id)
        .expect("the middle piece");
    let ids = vec![middle];
    let dragged = |ed: &Editor| -> Vec<Param> {
        ed.doc
            .defining_points(ids.iter().copied())
            .iter()
            .copied()
            .flat_map(Param::point)
            .collect()
    };
    // The interactive drag, then the confirm: rolled back and applied again.
    ed.doc.begin();
    ed.detach_for_move(&ids);
    assert!(ed.drag(&ids, v(0.0, 10.0), &dragged(&ed)));
    ed.doc.rollback();
    ed.doc.begin();
    ed.detach_for_move(&ids);
    assert!(ed.drag(&ids, v(0.0, 30.0), &dragged(&ed)));
    ed.commit("Move");
    let EntityKind::Arc { center, .. } = ed.doc.get(middle).unwrap().kind else {
        panic!("not an arc")
    };
    assert_ne!(center, c, "the piece took its own centre");
    assert_eq!(ed.doc.point(center).unwrap(), v(0.0, 30.0));
    assert_eq!(
        ed.doc.point(c).unwrap(),
        v(0.0, 0.0),
        "the others kept theirs"
    );
}

/// Moving one side of an open outline (a narrow leg hanging from it, its foot kept
/// horizontal) carries the leg along, however few frames the drag takes or whatever grid it
/// snaps to: never turns the foot round (it keeps its length either way) or squeezes it to a
/// point, which a big step can land on as the nearer fit.
#[test]
fn fast_drag_carries_a_hanging_leg_without_turning_it() {
    use drift_core::Constraint;
    for (grid, frames) in [
        (None, 1),
        (None, 2),
        (None, 3),
        (Some(10.0), 2),
        (Some(10.0), 4),
    ] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let pts = [
            v(0.0, 52.6),
            v(0.0, 0.0),
            v(240.0, 0.0),
            v(240.0, -108.8),
            v(256.7, -108.8),
            v(256.7, 14.0),
            v(56.7, 14.0),
            v(-23.0, 35.7),
        ]
        .map(|p| ed.doc.add_point(p));
        let l: Vec<_> = (0..7)
            .map(|i| ed.doc.add_line(pts[i], pts[i + 1]).unwrap())
            .collect();
        for (i, &line) in l.iter().take(6).enumerate() {
            ed.doc
                .add_constraint(if i % 2 == 0 {
                    Constraint::Vertical { line }
                } else {
                    Constraint::Horizontal { line }
                })
                .unwrap();
        }
        let angle = Constraint::Angle {
            a: l[6],
            b: l[0],
            degrees: 0.0,
        };
        let degrees = drift_solver::measure(&ed.doc, &angle).unwrap();
        ed.doc.add_constraint(angle.with_value(degrees)).unwrap();
        ed.commit("Setup");
        let foot = |ed: &Editor| ed.doc.point(pts[4]).unwrap() - ed.doc.point(pts[3]).unwrap();
        let was = foot(&ed);
        ed.selection = [l[5]].into();
        let mut tool = SelectTool::default();
        let m = Modifiers::default();
        let from = v(150.0, 14.0);
        tool.handle(
            Input::DragStart(ptr_grid(&ed, &tool, from, grid), m),
            &mut ed,
        );
        for k in 1..=frames {
            let to = from + v(-52.0, 9.0) * (f64::from(k) / f64::from(frames));
            tool.handle(Input::Drag(ptr_grid(&ed, &tool, to, grid)), &mut ed);
        }
        let now = foot(&ed);
        assert!(
            now.distance(was) < 1e-9,
            "{grid:?} in {frames}: the foot went from {was} to {now}"
        );
    }
}

/// Moving one side of an outline, with a wobble on the way (or the grab snapping to a grid
/// row), stretches the lines in the way rather than tilting them: the far side, kept only
/// tangent to a round, stays upright in every frame of the drag.
#[test]
fn moving_a_side_keeps_the_other_lines_straight() {
    use drift_core::Constraint as C;
    let paths: [(&str, Vec<DVec2>); 4] = [
        (
            "straight",
            (1..=11).map(|k| v(5.0 * k as f64, 0.0)).collect(),
        ),
        (
            "wobble",
            vec![
                v(3.0, 2.0),
                v(8.0, 4.0),
                v(14.0, 3.0),
                v(22.0, 1.0),
                v(31.0, 0.0),
                v(42.0, 0.0),
                v(53.8, 0.0),
            ],
        ),
        (
            "down",
            vec![
                v(3.0, -3.0),
                v(9.0, -4.0),
                v(20.0, -2.0),
                v(35.0, 0.0),
                v(53.8, 0.0),
            ],
        ),
        ("fast", vec![v(20.0, 3.0), v(53.8, 0.0)]),
    ];
    for grid in [None, Some(5.0), Some(10.0)] {
        for (name, path) in &paths {
            let mut ed = Editor::default();
            ed.doc.begin();
            let d = &mut ed.doc;
            let p = |d: &mut Document, x: f64, y: f64| d.add_point(v(x, y));
            let ltop = p(d, 0.0, 90.0);
            let t0 = p(d, 24.25, 90.0);
            let t1 = p(d, 24.25, 125.25);
            let t2 = p(d, 44.15, 125.25);
            let t3 = p(d, 44.15, 90.0);
            let r1 = p(d, 66.05, 90.0);
            let r2 = p(d, 66.05, 0.0);
            let b1 = p(d, 39.97, 0.0);
            let b2 = p(d, 39.97, 39.8);
            let ae = p(d, 5.0, 39.8);
            let ac = p(d, 5.0, 44.8);
            let as_ = p(d, 0.0, 44.8);
            let top_left = d.add_line(ltop, t0).unwrap();
            let tl = d.add_line(t0, t1).unwrap();
            let _tab = d.add_line(t1, t2).unwrap();
            let tr = d.add_line(t2, t3).unwrap();
            let top_right = d.add_line(t3, r1).unwrap();
            let right = d.add_line(r1, r2).unwrap();
            let _bottom = d.add_line(r2, b1).unwrap();
            let inner = d.add_line(b1, b2).unwrap();
            let bl = d.add_line(b2, ae).unwrap();
            let arc = d.add_arc(ac, as_, ae).unwrap();
            let left = d.add_line(as_, ltop).unwrap();
            for c in [
                C::Horizontal { line: top_left },
                C::Parallel {
                    a: top_left,
                    b: top_right,
                },
                C::Vertical { line: tl },
                C::Vertical { line: tr },
                C::Vertical { line: right },
                C::Vertical { line: inner },
                C::Horizontal { line: bl },
                C::Tangent { a: bl, b: arc },
                C::Tangent { a: left, b: arc },
                C::Radius {
                    curve: arc,
                    value: 5.0,
                },
                C::Distance {
                    a: r1,
                    b: r2,
                    value: 90.0,
                },
            ] {
                d.add_constraint(c).unwrap();
            }
            ed.commit("Setup");
            ed.selection = [right].into();
            let mut tool = SelectTool::default();
            let m = Modifiers::default();
            let from = v(66.05, 45.0);
            tool.handle(
                Input::DragStart(ptr_grid(&ed, &tool, from, grid), m),
                &mut ed,
            );
            let mut worst: f64 = 0.0;
            for &step in path {
                tool.handle(
                    Input::Drag(ptr_grid(&ed, &tool, from + step, grid)),
                    &mut ed,
                );
                let (a, b) = (ed.doc.point(as_).unwrap(), ed.doc.point(ltop).unwrap());
                worst = worst.max((b.x - a.x).abs());
            }
            assert!(
                worst < 1e-9,
                "{grid:?} {name}: the far side tilted by {worst}"
            );
        }
    }
}

/// A point held 3.5 above a corner of a rectangle (by horizontal and vertical distances) stays
/// above it while a side is dragged up with grid snapping: the grid's big steps would otherwise
/// land it 3.5 below, where the distance holds as well.
#[test]
fn grid_snapped_drag_keeps_a_dimensioned_point_on_its_side() {
    use drift_core::Constraint;
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = [v(0.3, 0.2), v(10.3, 0.2), v(10.3, 7.9), v(0.3, 7.9)].map(|p| ed.doc.add_point(p));
    let lines: Vec<_> = (0..4)
        .map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap())
        .collect();
    let tail = ed.doc.add_point(v(16.1, 11.4));
    ed.doc.add_line(c[2], tail).unwrap();
    for (i, &line) in lines.iter().enumerate() {
        ed.doc
            .add_constraint(if i % 2 == 0 {
                Constraint::Horizontal { line }
            } else {
                Constraint::Vertical { line }
            })
            .unwrap();
    }
    for c in [
        Constraint::HorizontalDistance {
            a: c[2],
            b: tail,
            value: 5.8,
        },
        Constraint::VerticalDistance {
            a: c[2],
            b: tail,
            value: 3.5,
        },
    ] {
        ed.doc.add_constraint(c).unwrap();
    }
    ed.commit("Setup");
    ed.selection = [lines[2]].into();
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    let from = v(5.1, 7.9);
    let grid = Some(5.0);
    tool.handle(
        Input::DragStart(ptr_grid(&ed, &tool, from, grid), m),
        &mut ed,
    );
    for to in [v(5.6, 8.4), v(7.7, 10.6), v(9.2, 12.8), v(11.6, 14.1)] {
        tool.handle(Input::Drag(ptr_grid(&ed, &tool, to, grid)), &mut ed);
        let rise = ed.doc.point(tail).unwrap().y - ed.doc.point(c[2]).unwrap().y;
        assert!(
            (rise - 3.5).abs() < 1e-9,
            "at {to} the point is {rise} above"
        );
    }
}

fn horizontals(doc: &Document) -> usize {
    doc.constraints()
        .filter(|(_, c)| matches!(c, Constraint::Horizontal { .. }))
        .count()
}

#[test]
fn closing_a_loop_a_hair_off_level_makes_the_side_level() {
    // #204: the end-point snap used to replace the Horizontal the closing side comes out
    // with; within the snap tolerance it is added, and the solve makes the side level.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    let mut tool = LineTool::default();
    for at in [v(0.0, 0.0), v(0.0, 10.0), v(20.0, 10.0), v(20.0, 0.3)] {
        click(&mut ed, &mut tool, at);
    }
    let p = ptr(&ed, &tool, v(0.1, 0.1));
    assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
    click(&mut ed, &mut tool, v(0.1, 0.1));
    assert!(tool.last.is_none(), "closed");
    assert_eq!(horizontals(&ed.doc), 2);
    assert_eq!(ed.out.notice, None);
    let ys: Vec<f64> = ed
        .doc
        .iter()
        .filter_map(|(_, e)| match e.kind {
            EntityKind::Point(p) if p.y < 5.0 => Some(p.y),
            _ => None,
        })
        .collect();
    assert_eq!(ys.len(), 2);
    assert!((ys[0] - ys[1]).abs() < 1e-9, "the bottom is level: {ys:?}");
}

#[test]
fn a_direction_already_implied_is_left_out_and_said() {
    // #204: a line between two points fixed on one level would get a Horizontal they already
    // imply; it is left out, the line is drawn, and the notice says why.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(20.0, 0.0));
    for (point, at) in [(a, v(0.0, 0.0)), (b, v(20.0, 0.0))] {
        ed.doc
            .add_constraint(Constraint::Fix { point, at })
            .unwrap();
    }
    ed.commit("Points");
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = ptr(&ed, &tool, v(20.0, 0.0));
    assert_eq!(p.snapped_point(), Some(b));
    assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
    click(&mut ed, &mut tool, v(20.0, 0.0));
    assert_eq!(lines(&ed.doc), 1, "the line is drawn");
    assert_eq!(horizontals(&ed.doc), 0);
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Horizontal not added: already implied by existing constraints")
    );
}

/// A quarter arc about the origin ending at (0, 5), where it leaves along -X, a line `other`
/// from (`from`) to (`to`) already there, and the Line tool drawing on from the arc's end:
/// (editor, tool, arc, `other`).
fn drawing_on_from_an_arc(
    from: DVec2,
    to: DVec2,
    tangent: bool,
) -> (Editor, LineTool, EntityId, EntityId) {
    let mut ed = with_auto_relations();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(5.0, 0.0));
    let e = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    let a = if from == v(0.0, 5.0) {
        e
    } else {
        ed.doc.add_point(from)
    };
    let b = ed.doc.add_point(to);
    let other = ed.doc.add_line(a, b).unwrap();
    if tangent {
        ed.doc
            .add_constraint(Constraint::Tangent { a: other, b: arc })
            .unwrap();
    }
    assert!(ed.commit("Arc"));
    let mut tool = LineTool::default();
    click_square(&mut ed, &mut tool, v(0.1, 5.1)); // the arc's end
    assert_eq!(tool.chain_end(), Some(e));
    (ed, tool, arc, other)
}

#[test]
fn a_tangent_already_implied_is_left_out_and_said() {
    // #306: a line already tangent at the arc's end; drawing on along the tangent onto it,
    // the new segment lies along it, so its Tangent is implied. Left out, as #204 leaves out
    // a relation implied when a segment ends on an existing point, and said.
    let (mut ed, mut tool, arc, other) = drawing_on_from_an_arc(v(0.0, 5.0), v(-20.0, 5.0), true);
    let p = ptr_square(&ed, &tool, v(-8.0, 5.0));
    assert_eq!(p.on_curve(), Some(other));
    assert_eq!(p.auto_relation(), Some(GuideKind::Tangent(arc)));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert_eq!(lines(&ed.doc), 2, "the line is drawn");
    assert_eq!(tangents(&ed), 1, "only the first line's");
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Tangent not added: already implied by existing constraints")
    );
    assert!(ed.analysis().redundant.is_empty());
    assert_eq!(ed.analysis().dependent_equations, 0);
}

#[test]
fn a_tangent_not_yet_implied_is_kept() {
    // #306: the same snap onto a line crossing the tangent (not tangent itself): checked, as
    // the end is held on that line, and kept, as nothing else makes the segment tangent.
    let (mut ed, mut tool, arc, other) =
        drawing_on_from_an_arc(v(-10.0, 0.0), v(-4.0, 15.0), false);
    let p = ptr_square(&ed, &tool, v(-8.0, 5.0));
    assert_eq!(p.on_curve(), Some(other));
    assert_eq!(p.auto_relation(), Some(GuideKind::Tangent(arc)));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, ..) = newest_line(&ed);
    assert!(constraints(&ed).contains(&Constraint::Tangent { a: line, b: arc }));
    assert_eq!(ed.out.info, None);
    assert_eq!(ed.out.notice, None);
}

// ---- #293: Fillet and Chamfer on several corners at once ----

/// A `w` × `h` rectangle drawn with the Rectangle tool, and its four sides.
fn corners_rect(w: f64, h: f64) -> (Editor, Vec<EntityId>) {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(w, h));
    let sides = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .collect();
    (ed, sides)
}

fn radii(ed: &Editor) -> Vec<f64> {
    ed.doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Arc { .. } => match ed.doc.shape(id) {
                Some(Shape::Arc { radius, .. }) => Some((radius * 1e9).round() / 1e9),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The radius the fillet tool's preview shows (the same at every corner of its set).
fn previewed_radius(tool: &FilletTool, ed: &Editor) -> f64 {
    let r: Vec<f64> = tool
        .editor_preview(ed)
        .iter()
        .filter_map(|i| match i.shape {
            Shape::Arc { radius, .. } => Some(radius),
            _ => None,
        })
        .collect();
    assert!(r.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-12), "{r:?}");
    r[0]
}

fn type_and_enter(ed: &mut Editor, tool: &mut dyn Tool, values: [Option<f64>; 2]) {
    tool.set_typed(values);
    let p = Pointer::new(v(1000.0, 1000.0), TOL);
    tool.commit_typed(&p, ed);
}

#[test]
fn fillet_tool_rounds_several_shift_clicked_corners_in_one_undo() {
    let (mut ed, _) = corners_rect(30.0, 20.0);
    let mut tool = FilletTool::default();
    for at in [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0)] {
        shift_click(&mut ed, &mut tool, at);
    }
    assert!(!tool.is_busy(), "Shift+click only picks");
    assert!(tool.hint().starts_with("3 corners"), "{}", tool.hint());
    // Three marks and their fillets at the kept size.
    assert_eq!(tool.editor_preview(&ed).len(), 6);
    click(&mut ed, &mut tool, v(0.0, 20.0));
    assert!(tool.is_modal());
    assert!(tool.hint().contains("4 fillets"), "{}", tool.hint());
    type_and_enter(&mut ed, &mut tool, [Some(5.0), None]);
    assert_eq!(radii(&ed), [5.0; 4], "{:?}", ed.out.notice);
    assert!(!tool.is_busy());
    // One undo step for all four.
    assert!(ed.undo());
    assert_eq!((arcs(&ed.doc), lines(&ed.doc), points(&ed.doc)), (0, 4, 4));
}

#[test]
fn fillet_tool_takes_every_corner_of_a_picked_shape() {
    let (mut ed, sides) = corners_rect(30.0, 20.0);
    ed.selection = sides.iter().copied().collect();
    // Picked, F, type 3, Enter: no pointer input at all.
    let mut tool = FilletTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(3.0), None]);
    assert_eq!(radii(&ed), [3.0; 4]);
    // Used up: the picks (still there) don't bring the corners back.
    type_and_enter(&mut ed, &mut tool, [Some(2.0), None]);
    assert_eq!(arcs(&ed.doc), 4);
    // Taken up again, a fresh tool reads the picks again.
    assert!(ed.undo());
    let mut tool = FilletTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(2.0), None]);
    assert_eq!(radii(&ed), [2.0; 4]);

    // One side picked brings no corner; two sides, the one between them.
    assert!(ed.undo());
    let away = Pointer::new(v(99.0, 99.0), TOL);
    ed.selection = [sides[0]].into();
    let mut tool = FilletTool::default();
    tool.handle(Input::Hover(away), &mut ed);
    assert!(tool.hint().starts_with("Click a corner"), "{}", tool.hint());
    let next = sides[1..]
        .iter()
        .copied()
        .find(|s| {
            let ends = |id: EntityId| ed.doc.get(id).and_then(|e| e.kind.ends()).unwrap();
            ends(*s).iter().any(|p| ends(sides[0]).contains(p))
        })
        .unwrap();
    ed.selection = [sides[0], next].into();
    let mut tool = FilletTool::default();
    tool.handle(Input::Hover(away), &mut ed);
    assert!(tool.hint().starts_with("1 corner "), "{}", tool.hint());
}

#[test]
fn fillet_tool_takes_the_corners_of_a_picked_area() {
    let (mut ed, _) = corners_rect(30.0, 20.0);
    ed.selection.clear();
    ed.selected_region = Some(v(15.0, 10.0));
    assert!(ed.region().is_some());
    let mut tool = FilletTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(3.0), None]);
    assert_eq!(radii(&ed), [3.0; 4]);
}

#[test]
fn fillet_tool_seeding_skips_where_a_fillet_meets_its_lines() {
    let (mut ed, _) = corners_rect(30.0, 20.0);
    let corner = ed
        .doc
        .iter()
        .find(|(_, e)| e.kind == EntityKind::Point(v(0.0, 0.0)))
        .map(|(id, _)| id)
        .unwrap();
    ed.fillet(corner, 4.0).unwrap();
    ed.selection = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    let mut tool = FilletTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(2.0), None]);
    assert_eq!(arcs(&ed.doc), 4, "{:?}", ed.out.notice);
    let mut r = radii(&ed);
    r.sort_by(f64::total_cmp);
    assert_eq!(r, [2.0, 2.0, 2.0, 4.0]);
}

#[test]
fn fillet_tool_refuses_all_when_one_corner_has_no_room() {
    // The short sides are 6: two fillets of 5 don't fit along one.
    let (mut ed, sides) = corners_rect(30.0, 6.0);
    ed.selection = sides.iter().copied().collect();
    let steps = ed.history.undo_label().map(str::to_owned);
    let mut tool = FilletTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(5.0), None]);
    assert_eq!(arcs(&ed.doc), 0);
    assert_eq!(ed.history.undo_label().map(str::to_owned), steps, "no step");
    let notice = ed.out.notice.take().unwrap();
    assert!(notice.contains("the corner marked"), "{notice}");
    assert!(
        notice.contains("(R 2.950 mm fits every corner)"),
        "{notice}"
    );
    let id =
        |w: &str| w.len() > 1 && w.starts_with('e') && w[1..].bytes().all(|c| c.is_ascii_digit());
    assert!(!notice.split(' ').any(id), "no ids: {notice}");
    // The corner and its two sides are lit.
    assert_eq!(ed.highlight.len(), 3);
    // The size it says fits does.
    type_and_enter(&mut ed, &mut tool, [Some(2.95), None]);
    assert_eq!(radii(&ed), [2.95; 4], "{:?}", ed.out.notice);
    assert!(ed.highlight.is_empty());

    // One corner alone: no id there either, and its size.
    let (mut ed, _) = corners_rect(30.0, 6.0);
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    type_and_enter(&mut ed, &mut tool, [Some(9.0), None]);
    let notice = ed.out.notice.take().unwrap();
    assert!(
        notice.starts_with("Fillet: the radius is too large"),
        "{notice}"
    );
    assert!(notice.contains("(R 5.900 mm fits)"), "{notice}");
}

#[test]
fn fillet_tool_drag_largest_is_the_tightest_corners_room() {
    let (mut ed, sides) = corners_rect(30.0, 6.0);
    ed.selection = sides.iter().copied().collect();
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.is_modal());
    let mut far = ptr(&ed, &tool, v(-40.0, -40.0));
    far.alt = true;
    tool.handle(Input::Hover(far), &mut ed);
    // Each short side shared by two corners: 3 apiece, not the 6 each has alone.
    let size = previewed_radius(&tool, &ed);
    assert!(size < 3.0 && size > 2.99, "{size}");
    tool.handle(Input::Click(far, Modifiers::default()), &mut ed);
    assert_eq!(arcs(&ed.doc), 4, "{:?}", ed.out.notice);
}

/// Sized past what a corner has room for, a fillet holds at exactly the most (not a round
/// step short of it), and applied there it takes the shorter side whole.
#[test]
fn fillet_tool_clamps_at_the_whole_side() {
    let (mut ed, sides) = corners_rect(30.0, 6.0);
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let far = ptr(&ed, &tool, v(-40.0, -40.0));
    tool.handle(Input::Hover(far), &mut ed);
    let size = previewed_radius(&tool, &ed);
    assert!((size - 6.0).abs() < 1e-9, "{size}");
    tool.handle(Input::Click(far, Modifiers::default()), &mut ed);
    assert_eq!(arcs(&ed.doc), 1, "{:?}", ed.out.notice);
    let gone = sides.iter().filter(|id| !ed.doc.contains(**id)).count();
    assert_eq!(gone, 1, "the short side at the corner is taken whole");
}

#[test]
fn fillet_tool_set_of_arc_corners_applies_at_the_drag_cap() {
    // A D: a line and a half circle over it, meeting square at both ends.
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(20.0, 0.0));
    let c = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    let arc = ed.doc.add_arc(c, b, a).unwrap();
    ed.commit("D");
    ed.selection = [line, arc].into();
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.hint().contains("2 fillets"), "{}", tool.hint());
    let mut far = ptr(&ed, &tool, v(5.0, 40.0));
    far.alt = true;
    tool.handle(Input::Hover(far), &mut ed);
    // Both fillets are previewed at the cap, where they are one circle's two halves.
    for item in tool.editor_preview(&ed) {
        if let Shape::Arc { radius, .. } = item.shape {
            assert!((radius - 5.0).abs() < 1e-9, "{radius}");
        }
    }
    tool.handle(Input::Click(far, Modifiers::default()), &mut ed);
    // At the cap the two fillets meet on both curves and take them whole: a circle of two
    // arcs, with no sliver of either curve left between them.
    assert_eq!(radii(&ed), vec![5.0, 5.0], "{:?}", ed.out.notice);
    assert_eq!(lines(&ed.doc), 0);
    assert!(no_sliver(&ed));
}

/// Whether every line and arc in the drawing is longer than a curve a fillet may take whole
/// would be.
fn no_sliver(ed: &Editor) -> bool {
    ed.doc.iter().all(|(id, _)| match ed.doc.shape(id) {
        Some(Shape::Line { a, b }) => a.distance(b) > 1e-6,
        Some(Shape::Arc { radius, sweep, .. }) => radius * sweep > 1e-6,
        _ => true,
    })
}

#[test]
fn fillet_tool_set_sharing_a_short_arc_applies_at_the_drag_cap() {
    // Two lines up from the ends of a short arc: both corners eat into the arc.
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = ed.doc.add_point(v(0.0, 0.0));
    let q = ed.doc.add_point(v(2.0, 0.0));
    let c = ed.doc.add_point(v(1.0, -1.0));
    let (p2, q2) = (
        ed.doc.add_point(v(0.0, 20.0)),
        ed.doc.add_point(v(2.0, 20.0)),
    );
    let arc = ed.doc.add_arc(c, q, p).unwrap();
    let l1 = ed.doc.add_line(p, p2).unwrap();
    let l2 = ed.doc.add_line(q, q2).unwrap();
    ed.commit("U");
    ed.selection = [arc, l1, l2].into();
    let mut tool = FilletTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    assert!(tool.hint().contains("2 fillets"), "{}", tool.hint());
    let mut far = ptr(&ed, &tool, v(-30.0, 40.0));
    far.alt = true;
    tool.handle(Input::Hover(far), &mut ed);
    tool.handle(Input::Click(far, Modifiers::default()), &mut ed);
    // The two fillets meet on the arc and take it whole, leaving no sliver of it.
    assert_eq!(radii(&ed).len(), 2, "{:?}", ed.out.notice);
    assert!(!ed.doc.contains(arc));
    assert_eq!(lines(&ed.doc), 2);
    assert!(no_sliver(&ed));
}

#[test]
fn esc_takes_the_clicked_corner_then_clears_the_set() {
    let (mut ed, _) = corners_rect(30.0, 20.0);
    let mut tool = FilletTool::default();
    shift_click(&mut ed, &mut tool, v(0.0, 0.0));
    shift_click(&mut ed, &mut tool, v(30.0, 0.0));
    // Shift+click again takes one out.
    shift_click(&mut ed, &mut tool, v(30.0, 0.0));
    assert!(tool.hint().starts_with("1 corner "), "{}", tool.hint());
    click(&mut ed, &mut tool, v(30.0, 20.0));
    assert!(tool.hint().contains("2 fillets"), "{}", tool.hint());
    // Esc: the sizing, and the corner its click added.
    assert!(tool.cancel(&mut ed));
    assert!(tool.hint().starts_with("1 corner "), "{}", tool.hint());
    // Esc: the set.
    assert!(tool.cancel(&mut ed));
    assert!(tool.hint().starts_with("Click a corner"), "{}", tool.hint());
    assert!(
        !tool.cancel(&mut ed),
        "then nothing (the app goes back to Select)"
    );
    assert_eq!(arcs(&ed.doc), 0);
}

#[test]
fn a_corner_undone_away_leaves_the_set() {
    // Three sides in one step, the fourth (closing two corners) in the next.
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0), v(0.0, 20.0)].map(|q| ed.doc.add_point(q));
    for w in p.windows(2) {
        ed.doc.add_line(w[0], w[1]).unwrap();
    }
    ed.commit("Three sides");
    ed.doc.begin();
    ed.doc.add_line(p[3], p[0]).unwrap();
    ed.commit("Fourth side");
    let mut tool = FilletTool::default();
    for at in [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0), v(0.0, 20.0)] {
        shift_click(&mut ed, &mut tool, at);
    }
    assert!(tool.hint().starts_with("4 corners"), "{}", tool.hint());
    assert!(ed.undo());
    type_and_enter(&mut ed, &mut tool, [Some(2.0), None]);
    assert_eq!(radii(&ed), [2.0; 2], "{:?}", ed.out.notice);
    assert!(ed.out.notice.is_none());
}

#[test]
fn chamfer_tool_cuts_several_shift_clicked_corners_in_one_undo() {
    let (mut ed, _) = corners_rect(30.0, 20.0);
    let mut tool = ChamferTool::default();
    for at in [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0)] {
        shift_click(&mut ed, &mut tool, at);
    }
    click(&mut ed, &mut tool, v(0.0, 20.0));
    assert!(tool.hint().contains("4 chamfers"), "{}", tool.hint());
    type_and_enter(&mut ed, &mut tool, [Some(2.0), None]);
    assert_eq!(lines(&ed.doc), 8, "{:?}", ed.out.notice);
    assert!(ed.undo());
    assert_eq!((lines(&ed.doc), points(&ed.doc)), (4, 4));
}

#[test]
fn chamfer_tool_takes_every_corner_of_a_picked_shape() {
    let (mut ed, sides) = corners_rect(30.0, 20.0);
    ed.selection = sides.iter().copied().collect();
    let mut tool = ChamferTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(3.0), None]);
    assert_eq!(lines(&ed.doc), 8, "{:?}", ed.out.notice);
}

#[test]
fn chamfer_tool_refuses_all_when_one_corner_has_no_room() {
    let (mut ed, sides) = corners_rect(30.0, 6.0);
    ed.selection = sides.iter().copied().collect();
    let mut tool = ChamferTool::default();
    type_and_enter(&mut ed, &mut tool, [Some(4.0), None]);
    assert_eq!(lines(&ed.doc), 4);
    let notice = ed.out.notice.take().unwrap();
    assert!(notice.contains("the corner marked"), "{notice}");
    assert!(notice.contains("(2.950 mm fits every corner)"), "{notice}");
    assert_eq!(ed.highlight.len(), 3);
}

#[test]
fn chamfer_tool_takes_one_distance_for_a_set() {
    let (mut ed, sides) = corners_rect(30.0, 20.0);
    ed.selection = sides.iter().copied().collect();
    let mut tool = ChamferTool::default();
    // Which line the first distance goes along is only clear at one corner.
    type_and_enter(&mut ed, &mut tool, [Some(2.0), Some(3.0)]);
    assert_eq!(lines(&ed.doc), 4);
    assert_eq!(
        ed.out.notice.take().as_deref(),
        Some("Chamfer: two distances work on one corner at a time")
    );
    // The same distance twice is one distance.
    type_and_enter(&mut ed, &mut tool, [Some(2.0), Some(2.0)]);
    assert_eq!(lines(&ed.doc), 8, "{:?}", ed.out.notice);
    // One corner takes two.
    assert!(ed.undo());
    ed.selection.clear();
    let mut tool = ChamferTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    type_and_enter(&mut ed, &mut tool, [Some(2.0), Some(3.0)]);
    assert_eq!(lines(&ed.doc), 5, "{:?}", ed.out.notice);
}

// ---- drift-releases#25: a typed distance along a mouse drag ----

fn drag_from(ed: &mut Editor, tool: &mut SelectTool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::DragStart(p, Modifiers::default()), ed);
}

fn drag_to(ed: &mut Editor, tool: &mut SelectTool, at: DVec2) {
    let p = ptr(ed, tool, at);
    tool.handle(Input::Drag(p), ed);
}

#[test]
fn mouse_drag_takes_a_typed_distance_along_the_drag() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(5.0, 0.0));
    assert!(
        tool.fields().is_empty(),
        "nothing to type on the base point"
    );
    assert!(
        tool.hint().starts_with("Moving selection"),
        "{}",
        tool.hint()
    );
    drag_to(&mut ed, &mut tool, v(8.0, 4.0));
    assert_eq!(tool.fields(), ["Distance"]);
    assert!(
        tool.hint()
            .starts_with("Moving · 5.000 mm · type a distance"),
        "{}",
        tool.hint()
    );
    tool.set_typed([Some(10.0), None]);
    drag_to(&mut ed, &mut tool, v(8.0, 4.0));
    assert!(
        tool.hint().starts_with("Moving · 10.000 mm typed"),
        "{}",
        tool.hint()
    );
    let p = ptr(&ed, &tool, v(8.0, 4.0));
    tool.commit_typed(&p, &mut ed);
    let [a, b] = ends(&ed, pts);
    assert!(
        a.distance(v(6.0, 8.0)) < 1e-9 && b.distance(v(16.0, 8.0)) < 1e-9,
        "{a} {b}"
    );
    assert!(ed.undo());
    assert_eq!(ends(&ed, pts), [v(0.0, 0.0), v(10.0, 0.0)]);
}

#[test]
fn mouse_drag_typed_distance_can_go_back_through_the_base() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(5.0, 0.0));
    drag_to(&mut ed, &mut tool, v(8.0, 4.0));
    tool.set_typed([Some(-10.0), None]);
    // Back over the base point: still the way it was heading.
    drag_to(&mut ed, &mut tool, v(5.0, 0.0));
    assert_eq!(tool.fields(), ["Distance"]);
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    tool.handle(Input::DragEnd(p, Modifiers::default()), &mut ed);
    let [a, _] = ends(&ed, pts);
    assert!(a.distance(v(-6.0, -8.0)) < 1e-9, "{a}");
}

#[test]
fn mouse_drag_axis_lock_still_takes_its_distance() {
    let (mut ed, pts) = grab_fixture();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(5.0, 0.0));
    drag_to(&mut ed, &mut tool, v(8.0, 4.0));
    assert!(tool.key(ToolKey::X, None, &mut ed));
    assert_eq!(tool.fields(), ["Distance"]);
    assert!(
        tool.hint().contains("X locked: type a distance"),
        "{}",
        tool.hint()
    );
    tool.set_typed([Some(7.0), None]);
    drag_to(&mut ed, &mut tool, v(8.0, 4.0));
    let p = ptr(&ed, &tool, v(8.0, 4.0));
    tool.commit_typed(&p, &mut ed);
    assert_eq!(ends(&ed, pts), [v(7.0, 0.0), v(17.0, 0.0)]);
}

#[test]
fn a_typed_drag_distance_released_over_a_point_does_not_join() {
    let drawn = || {
        let mut ed = Editor::default();
        let mut line = LineTool::default();
        click(&mut ed, &mut line, v(0.0, 0.0));
        click(&mut ed, &mut line, v(10.0, 0.0));
        line.handle(Input::Finish, &mut ed);
        click(&mut ed, &mut line, v(20.0, 0.0));
        click(&mut ed, &mut line, v(20.0, 10.0));
        ed
    };
    let at = |ed: &Editor, q: DVec2| {
        ed.doc
            .iter()
            .any(|(_, e)| matches!(e.kind, EntityKind::Point(p) if p.distance(q) < 1e-9))
    };
    // Typed: moved 4 towards the other end, and not joined to it.
    let mut ed = drawn();
    let mut sel = SelectTool::default();
    drag_from(&mut ed, &mut sel, v(20.0, 0.0));
    drag_to(&mut ed, &mut sel, v(10.3, 0.2));
    sel.set_typed([Some(4.0), None]);
    assert!(!sel.hint().contains("join"), "{}", sel.hint());
    let to = ptr(&ed, &sel, v(10.3, 0.2));
    assert!(to.snapped_point().is_some());
    sel.handle(Input::DragEnd(to, Modifiers::default()), &mut ed);
    assert_eq!(points(&ed.doc), 4, "not joined");
    assert!(at(&ed, v(16.0, 0.0)));
    // Nothing typed: joined, as before.
    let mut ed = drawn();
    let mut sel = SelectTool::default();
    drag_from(&mut ed, &mut sel, v(20.0, 0.0));
    drag_to(&mut ed, &mut sel, v(10.3, 0.2));
    assert!(
        sel.hint().contains("drop on another point to join them"),
        "{}",
        sel.hint()
    );
    let to = ptr(&ed, &sel, v(10.3, 0.2));
    sel.handle(Input::DragEnd(to, Modifiers::default()), &mut ed);
    assert_eq!(points(&ed.doc), 3, "joined");
}

/// #317: picking many things at once widens them as picking each alone would: walls, an
/// opening, an offset and groups (one of them open), with and without a pick filter.
#[test]
fn pick_sets_are_what_each_pick_set_gives_together() {
    use drift_core::{LayerId, LineKind, Offset, Opening, Path, Side, Wall};
    let mut doc = Document::new();
    // Walls along three runs of a 2 × 1 grid of 4 m rooms, with a door in the first.
    let grid: Vec<Vec<EntityId>> = (0..3)
        .map(|i| {
            (0..2)
                .map(|j| doc.add_point(v(f64::from(i) * 4000.0, f64::from(j) * 4000.0)))
                .collect()
        })
        .collect();
    let mut first_wall = None;
    for run in [
        vec![grid[0][0], grid[1][0], grid[2][0]],
        vec![grid[0][1], grid[1][1], grid[2][1]],
        vec![grid[1][0], grid[1][1]],
    ] {
        let curves: Vec<EntityId> = run
            .windows(2)
            .map(|w| {
                let l = doc.add_line(w[0], w[1]).unwrap();
                doc.set_style(l, LineKind::Construction);
                l
            })
            .collect();
        let path = doc
            .add_path(Path {
                curves,
                closed: false,
            })
            .unwrap();
        let w = doc
            .add_wall(Wall::new(path, 200.0, LayerId::DEFAULT))
            .unwrap();
        first_wall.get_or_insert(w);
    }
    let mut o = Opening::new(first_wall.unwrap(), 0, 970.0);
    o.leaf = 900.0;
    doc.add_opening(o).unwrap();
    // An offset rectangle, and loose lines.
    let ps = [(10e3, 0.0), (10.06e3, 0.0), (10.06e3, 40.0), (10e3, 40.0)]
        .map(|(x, y)| doc.add_point(v(x, y)));
    let rect: Vec<EntityId> = (0..4)
        .map(|k| doc.add_line(ps[k], ps[(k + 1) % 4]).unwrap())
        .collect();
    doc.add_offset(Offset::new(rect, Side::Right, 3.0)).unwrap();
    let loose: Vec<EntityId> = (0..12)
        .map(|k| {
            let a = doc.add_point(v(20e3 + f64::from(k) * 10.0, 0.0));
            let b = doc.add_point(v(20e3 + f64::from(k) * 10.0, 5.0));
            doc.add_line(a, b).unwrap()
        })
        .collect();
    let mut ed = Editor::new(doc);
    ed.sync();
    // Groups: three of loose lines (with a standalone point in one), one holding a wall's
    // centreline and the offset's source.
    let lone = ed.doc.add_point(v(21e3, 50.0));
    let mut groups = Vec::new();
    for members in [
        loose[0..4]
            .iter()
            .copied()
            .chain([lone])
            .collect::<BTreeSet<_>>(),
        loose[4..8].iter().copied().collect(),
        loose[8..12].iter().copied().collect(),
    ] {
        ed.selection = members;
        groups.push(ed.make_group().unwrap());
    }
    let everything: Vec<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    let mut seed = 11u64;
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    let mut cases = 0;
    for open in [None, Some(groups[1])] {
        for filter in [
            crate::editor::PickFilter::ALL,
            crate::editor::PickFilter::only(crate::editor::PickKind::Edges),
        ] {
            ed.open_group = open;
            ed.prefs.pick_filter = filter;
            for _ in 0..60 {
                let n = 1 + rnd() % 20;
                let ids: Vec<EntityId> = (0..n)
                    .map(|_| everything[rnd() % everything.len()])
                    .collect();
                let each: BTreeSet<EntityId> = ids.iter().flat_map(|id| ed.pick_set(*id)).collect();
                assert_eq!(ed.pick_sets(ids.iter().copied()), each, "{ids:?}");
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 240);
    // Many groups (an index of their members is used past a few): the same.
    let more: Vec<EntityId> = (0..40)
        .map(|k| {
            let a = ed.doc.add_point(v(30e3 + f64::from(k) * 10.0, 0.0));
            let b = ed.doc.add_point(v(30e3 + f64::from(k) * 10.0, 5.0));
            ed.doc.add_line(a, b).unwrap()
        })
        .collect();
    ed.open_group = None;
    ed.prefs.pick_filter = crate::editor::PickFilter::ALL;
    for pair in more.chunks(2) {
        ed.selection = pair.iter().copied().collect();
        ed.make_group().unwrap();
    }
    assert!(ed.doc.groups().count() > 8);
    let everything: Vec<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    for _ in 0..60 {
        let n = 1 + rnd() % 30;
        let ids: Vec<EntityId> = (0..n)
            .map(|_| everything[rnd() % everything.len()])
            .collect();
        let each: BTreeSet<EntityId> = ids.iter().flat_map(|id| ed.pick_set(*id)).collect();
        assert_eq!(ed.pick_sets(ids.iter().copied()), each, "{ids:?}");
    }
}

#[test]
fn space_cycles_a_wall_through_every_orientation_including_centre() {
    use drift_core::Justify;
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0;
    ed.prefs.wall_justify = Justify::Left;
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    click(&mut ed, tool.as_mut(), v(100.0, 0.0));
    let w = ed.doc.walls().next().unwrap().0;
    assert_eq!(ed.doc.wall(w).unwrap().justify, Justify::Left);
    let mut seen = vec![];
    for _ in 0..3 {
        assert!(tool.key(ToolKey::Space, None, &mut ed));
        let now = ed.doc.wall(w).unwrap().justify;
        assert_eq!(now, ed.prefs.wall_justify, "the run follows the tool bar");
        seen.push(now);
    }
    assert_eq!(seen, [Justify::Right, Justify::Centre, Justify::Left]);
    tool.handle(Input::Finish, &mut ed);
}

#[test]
fn space_from_the_default_centre_steps_to_left_then_right_then_centre() {
    use drift_core::Justify;
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0;
    assert_eq!(ed.prefs.wall_justify, Justify::Centre, "the default");
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    click(&mut ed, tool.as_mut(), v(100.0, 0.0));
    let w = ed.doc.walls().next().unwrap().0;
    let mut seen = vec![];
    for _ in 0..3 {
        tool.key(ToolKey::Space, None, &mut ed);
        seen.push(ed.doc.wall(w).unwrap().justify);
    }
    assert_eq!(seen, [Justify::Left, Justify::Right, Justify::Centre]);
    tool.handle(Input::Finish, &mut ed);
}

/// Two concentric circles take a gap dimension across the ring: picked one then the other,
/// it measures the difference of their radii, and typed it sets it. Circles round different
/// centres don't.
#[test]
fn two_concentric_circles_take_a_gap_dimension() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let inner = ed.doc.add_circle(c, 40.0).unwrap();
    let outer = ed.doc.add_circle(c, 65.0).unwrap();
    let off = ed.doc.add_point(v(200.0, 0.0));
    let apart = ed.doc.add_circle(off, 20.0).unwrap();
    ed.commit("Rings");
    let mut dim = DimensionTool::default();
    click(&mut ed, &mut dim, v(40.0, 0.0));
    click(&mut ed, &mut dim, v(65.0, 0.0));
    assert_eq!(dim.base, Some(dimension::DimBase::RadialGap(inner, outer)));
    click(&mut ed, &mut dim, v(52.0, 10.0));
    let (id, c) = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(c, Constraint::RadialGap { .. }))
        .map(|(id, c)| (id, *c))
        .expect("gap dimension");
    assert!((c.value().unwrap() - 25.0).abs() < 1e-9, "{c:?}");
    ed.set_dimension(id, 30.0).unwrap();
    let r = |id| drift_solver::radius_of(&ed.doc, id).unwrap();
    assert!(
        (r(outer) - r(inner) - 30.0).abs() < 1e-8,
        "{} {}",
        r(inner),
        r(outer)
    );
    // (Round different centres: no gap.)
    assert_eq!(
        DimensionTool::pair(
            &ed,
            picking::Target::Entity(inner),
            picking::Target::Entity(apart),
        ),
        None
    );
}

/// A gap typed across a ring with its inner circle sized moves the outer circle alone.
#[test]
fn a_typed_gap_moves_the_circle_its_size_leaves_free() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let inner = ed.doc.add_circle(c, 40.0).unwrap();
    let outer = ed.doc.add_circle(c, 65.0).unwrap();
    ed.commit("Rings");
    ed.add_constraints(
        "Diameter",
        &[Constraint::Diameter {
            curve: inner,
            value: 80.0,
        }],
    )
    .unwrap();
    let gap = ed
        .add_constraints(
            "Gap",
            &[Constraint::RadialGap {
                a: inner,
                b: outer,
                value: 25.0,
            }],
        )
        .unwrap()[0];
    ed.set_dimension(gap, 30.0).unwrap();
    let r = |id| drift_solver::radius_of(&ed.doc, id).unwrap();
    assert!((r(inner) - 40.0).abs() < 1e-8, "inner {}", r(inner));
    assert!((r(outer) - 70.0).abs() < 1e-8, "outer {}", r(outer));
}

/// A ring round (500, 300): an inner circle r40 and an outer r65 on one centre point, the
/// gap between them dimensioned (picked `inner_first` or not); the outer sized by a radius
/// where `sized`.
fn ring(inner_first: bool, sized: bool) -> (Editor, EntityId, EntityId, ConstraintId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(500.0, 300.0));
    let inner = ed.doc.add_circle(c, 40.0).unwrap();
    let outer = ed.doc.add_circle(c, 65.0).unwrap();
    ed.commit("Ring");
    if sized {
        ed.add_constraints(
            "Radius",
            &[Constraint::Radius {
                curve: outer,
                value: 65.0,
            }],
        )
        .unwrap();
    }
    let (a, b) = if inner_first {
        (inner, outer)
    } else {
        (outer, inner)
    };
    let gap = ed
        .add_dimension(Constraint::RadialGap { a, b, value: 25.0 }, None)
        .unwrap();
    (ed, inner, outer, gap)
}

fn radius(ed: &Editor, id: EntityId) -> f64 {
    drift_solver::radius_of(&ed.doc, id).unwrap()
}

/// A gap that would take the inner circle's radius to zero or through it is refused, the
/// ring as it was (it was taken, the gap left unmet and the drawing red: reviews of #521).
#[test]
fn a_gap_past_the_inner_circle_is_refused() {
    for typed in [65.0, 66.0, 80.0] {
        let (mut ed, inner, outer, gap) = ring(true, true);
        assert!(ed.set_dimension(gap, typed).is_err(), "gap {typed} taken");
        assert!(
            (radius(&ed, inner) - 40.0).abs() < 1e-9,
            "{typed}: inner {}",
            radius(&ed, inner)
        );
        assert!((radius(&ed, outer) - 65.0).abs() < 1e-9);
        assert!(
            ed.analysis().conflicts.is_empty(),
            "{typed}: {:?}",
            ed.analysis().conflicts
        );
    }
    // (Nor the outer typed down past the gap.)
    let (mut ed, inner, outer, _) = ring(true, true);
    let size = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(c, Constraint::Radius { .. }))
        .map(|(id, _)| id)
        .unwrap();
    assert!(ed.set_dimension(size, 20.0).is_err());
    assert!((radius(&ed, inner) - 40.0).abs() < 1e-9 && (radius(&ed, outer) - 65.0).abs() < 1e-9);
}

/// The owner's rule (#521): whichever circle was picked first, the gap is kept inner first
/// and reads outer less inner; with neither circle held, typed it moves the outer circle
/// and the inner stays. A gap of zero or less is refused.
#[test]
fn a_typed_gap_moves_the_outer_circle_whichever_was_picked_first() {
    for inner_first in [true, false] {
        let (mut ed, inner, outer, gap) = ring(inner_first, false);
        assert!(matches!(
            ed.doc.constraint(gap),
            Some(Constraint::RadialGap { a, b, .. }) if *a == inner && *b == outer
        ));
        for (typed, want) in [(30.0, 70.0), (10.0, 50.0)] {
            ed.set_dimension(gap, typed).unwrap();
            assert!(
                (radius(&ed, inner) - 40.0).abs() < 1e-8,
                "{inner_first} {typed}: inner {}",
                radius(&ed, inner)
            );
            assert!(
                (radius(&ed, outer) - want).abs() < 1e-8,
                "{inner_first} {typed}: outer {}",
                radius(&ed, outer)
            );
        }
        for bad in [0.0, -5.0] {
            assert!(ed.set_dimension(gap, bad).is_err(), "gap {bad} taken");
        }
        assert!((radius(&ed, outer) - 50.0).abs() < 1e-8);
    }
}

/// Dragged, a circle changes size and the other follows to keep the gap, whichever is
/// dragged; a drag can't turn the ring inside out (one frame carrying the outer inside the
/// inner left inner 55 / outer 30) nor crush the inner circle (stepped in, it went to zero
/// and the drag went on): it stops at the last shape that holds.
#[test]
fn a_dragged_ring_neither_turns_inside_out_nor_crushes_its_inner_circle() {
    // The inner dragged out: the outer follows.
    let (mut ed, inner, outer, _) = ring(true, false);
    ed.doc.begin();
    assert!(ed.drag_radius(inner, 50.0));
    ed.commit("Drag");
    assert!((radius(&ed, inner) - 50.0).abs() < 1e-8 && (radius(&ed, outer) - 75.0).abs() < 1e-8);
    // The outer dragged in past the inner in one frame: the inner follows, still inside.
    let (mut ed, inner, outer, _) = ring(true, false);
    ed.doc.begin();
    let ok = ed.drag_radius(outer, 30.0);
    ed.commit("Drag");
    let (ri, ro) = (radius(&ed, inner), radius(&ed, outer));
    assert!(ro > ri, "inside out: inner {ri}, outer {ro} (ok {ok})");
    assert!((ro - ri - 25.0).abs() < 1e-8);
    // Stepped in: it stops before the inner circle is gone.
    let (mut ed, inner, outer, _) = ring(true, false);
    ed.doc.begin();
    let mut last = 65.0;
    for k in 0..60 {
        let r = 65.0 - f64::from(k);
        if ed.drag_radius(outer, r) {
            last = r;
        }
    }
    ed.commit("Drag");
    assert!(
        radius(&ed, inner) > 0.0 && last > 25.0,
        "inner {} at outer {last}",
        radius(&ed, inner)
    );
    assert!((radius(&ed, outer) - radius(&ed, inner) - 25.0).abs() < 1e-8);
    // The follower held (the outer's radius set): dragging the inner is refused, held.
    let (mut ed, inner, outer, _) = ring(true, true);
    ed.doc.begin();
    assert!(!ed.drag_radius(inner, 50.0));
    ed.commit("Drag");
    assert!((radius(&ed, inner) - 40.0).abs() < 1e-8 && (radius(&ed, outer) - 65.0).abs() < 1e-8);
}

/// Picked with centres that are two points drawn together, the gap holds them concentric
/// too, in the same step: moving one centre takes the other with it.
#[test]
fn a_gap_between_circles_on_two_centre_points_holds_them_concentric() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (c1, c2) = (ed.doc.add_point(v(0.0, 0.0)), ed.doc.add_point(v(0.0, 0.0)));
    let inner = ed.doc.add_circle(c1, 40.0).unwrap();
    let outer = ed.doc.add_circle(c2, 65.0).unwrap();
    ed.commit("Rings");
    let gap = ed
        .add_dimension(
            Constraint::RadialGap {
                a: inner,
                b: outer,
                value: 25.0,
            },
            None,
        )
        .unwrap();
    assert!(
        ed.doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Concentric { .. })),
        "no concentric"
    );
    assert!(matches!(
        ed.doc.constraint(gap),
        Some(Constraint::RadialGap { .. })
    ));
    ed.undo();
    assert_eq!(ed.doc.constraints().count(), 0, "one step");
    // (One centre point already: nothing added.)
    let (ed, ..) = ring(true, false);
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Concentric { .. }))
    );
}

/// Two centre points each fixed at the same spot are concentric already: the gap adds no
/// Concentric the analysis would then list as redundant (#523). Nor where only a chain of
/// other relations holds them.
#[test]
fn a_gap_adds_no_concentric_the_sketch_already_implies() {
    for fixed_both in [true, false] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let (c1, c2) = (ed.doc.add_point(v(0.0, 0.0)), ed.doc.add_point(v(0.0, 0.0)));
        let inner = ed.doc.add_circle(c1, 40.0).unwrap();
        let outer = ed.doc.add_circle(c2, 65.0).unwrap();
        ed.commit("Rings");
        let fix = |point| Constraint::Fix {
            point,
            at: v(0.0, 0.0),
        };
        ed.add_constraints("Fix", &[fix(c1)]).unwrap();
        if fixed_both {
            ed.add_constraints("Fix", &[fix(c2)]).unwrap();
        }
        let gap = Constraint::RadialGap {
            a: inner,
            b: outer,
            value: 25.0,
        };
        ed.add_constraints("Gap", &[gap]).unwrap();
        let concentric = ed
            .doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Concentric { .. }));
        assert_eq!(concentric, !fixed_both);
        assert!(ed.analysis().redundant.is_empty());
        ed.undo();
        assert!(
            !ed.doc.constraints().any(|(_, c)| matches!(
                c,
                Constraint::RadialGap { .. } | Constraint::Concentric { .. }
            )),
            "one step"
        );
    }
}

/// Centres held together one way only (both level by a Fix Y, or both on one level line) are
/// not concentric yet: the gap adds the Concentric, and they stay together (the late review
/// of #860: it was left out, and a drag took them 30 mm apart with the gap still on them).
#[test]
fn a_gap_holds_centres_the_sketch_holds_only_one_way() {
    for on_a_line in [false, true] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let (c1, c2) = (ed.doc.add_point(v(0.0, 0.0)), ed.doc.add_point(v(0.0, 0.0)));
        let inner = ed.doc.add_circle(c1, 40.0).unwrap();
        let outer = ed.doc.add_circle(c2, 65.0).unwrap();
        let ends = [v(-200.0, 0.0), v(200.0, 0.0)].map(|p| ed.doc.add_point(p));
        let l = ed.doc.add_line(ends[0], ends[1]).unwrap();
        ed.commit("Rings");
        let held: Vec<Constraint> = if on_a_line {
            ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: l }])
                .unwrap();
            [c1, c2]
                .map(|point| Constraint::PointOnCurve { point, curve: l })
                .into()
        } else {
            [c1, c2]
                .map(|point| Constraint::FixY { point, y: 0.0 })
                .into()
        };
        for c in held {
            ed.add_constraints("Held", &[c]).unwrap();
        }
        let gap = Constraint::RadialGap {
            a: inner,
            b: outer,
            value: 25.0,
        };
        ed.add_constraints("Gap", &[gap]).unwrap();
        assert!(
            ed.doc
                .constraints()
                .any(|(_, c)| matches!(c, Constraint::Concentric { .. })),
            "on a line {on_a_line}"
        );
        let to = ed.doc.point(c2).unwrap() + v(30.0, 0.0);
        ed.move_point_to(c2, to);
        let apart = (ed.doc.point(c1).unwrap()).distance(ed.doc.point(c2).unwrap());
        assert!(apart < 1e-6, "on a line {on_a_line}: {apart} apart");
        assert!(ed.analysis().conflicts.is_empty());
    }
}

/// A gap made a reference, its circles dragged past each other, then made driving again
/// holds them as they are now, inner first: nothing moves (their sizes swapped: re-review
/// of #521, #523).
#[test]
fn a_gap_made_driving_after_its_circles_crossed_holds_them_as_drawn() {
    let (mut ed, inner, outer, gap) = ring(true, false);
    ed.set_driven(gap, true).unwrap();
    ed.doc.begin();
    assert!(ed.drag_radius(inner, 80.0));
    ed.commit("Drag");
    ed.set_driven(gap, false).unwrap();
    let r = (radius(&ed, inner), radius(&ed, outer));
    assert!(
        (r.0 - 80.0).abs() < 1e-8 && (r.1 - 65.0).abs() < 1e-8,
        "{r:?}"
    );
    assert!(matches!(
        ed.doc.constraint(gap),
        Some(Constraint::RadialGap { a, b, value }) if *a == outer && *b == inner && (value - 15.0).abs() < 1e-8
    ));
    ed.set_dimension(gap, 20.0).unwrap();
    assert!((radius(&ed, inner) - radius(&ed, outer) - 20.0).abs() < 1e-8);
    ed.undo();
    ed.undo();
    assert!(ed.doc.is_driven(gap));
    assert!(matches!(ed.doc.constraint(gap), Some(Constraint::RadialGap { a, .. }) if *a == inner));
}

/// A gap the drawing already has unmet (red, as a file can hold it) is the drawing's: it
/// doesn't block every other edit (it did: an unrelated Horizontal was refused, Fable
/// re-review of #521).
#[test]
fn a_gap_already_unmet_blocks_no_other_edit() {
    let mut doc = Document::new();
    let c = doc.add_point(v(0.0, 0.0));
    let inner = doc.add_circle(c, 40.0).unwrap();
    let outer = doc.add_circle(c, 65.0).unwrap();
    for k in [
        Constraint::Radius {
            curve: inner,
            value: 40.0,
        },
        Constraint::Radius {
            curve: outer,
            value: 65.0,
        },
        Constraint::RadialGap {
            a: inner,
            b: outer,
            value: 30.0,
        },
    ] {
        doc.add_constraint(k).unwrap();
    }
    let (p, q) = (doc.add_point(v(200.0, 0.0)), doc.add_point(v(260.0, 10.0)));
    let line = doc.add_line(p, q).unwrap();
    let mut ed = Editor::new(doc);
    assert!(!ed.analysis().conflicts.is_empty(), "the ring is red");
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line }])
        .unwrap();
    ed.add_constraints(
        "Distance",
        &[Constraint::Distance {
            a: p,
            b: q,
            value: 120.0,
        }],
    )
    .unwrap();
}

/// An inner arc round the origin can't be typed to nothing through the gap (its radius
/// went to 2.6e-8: the degeneracy check scales with the centre's coordinates, 0 there).
#[test]
fn a_gap_squeezes_no_arc_round_the_origin_to_nothing() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let (s, e) = (
        ed.doc.add_point(v(40.0, 0.0)),
        ed.doc.add_point(v(0.0, 40.0)),
    );
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    let outer = ed.doc.add_circle(c, 65.0).unwrap();
    ed.commit("Arc and circle");
    ed.add_constraints(
        "Radius",
        &[Constraint::Radius {
            curve: outer,
            value: 65.0,
        }],
    )
    .unwrap();
    let gap = ed
        .add_dimension(
            Constraint::RadialGap {
                a: arc,
                b: outer,
                value: 25.0,
            },
            None,
        )
        .unwrap();
    assert!(ed.set_dimension(gap, 65.0).is_err());
    let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
    assert!((r - 40.0).abs() < 1e-9, "R {r}");
}

/// #498: in a point drag, what the solve pulls along with the dragged point (a neighbour kept
/// vertical, and its other line) is no snap target, nor a guide's start, where it is or where
/// it was; what stays put still is. Once the drag ends, nothing is passed over.
#[test]
fn what_a_drag_pulls_along_is_no_snap_target() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let p0 = ed.doc.add_point(v(0.0, 0.0));
    let p1 = ed.doc.add_point(v(10.0, 0.0));
    let p2 = ed.doc.add_point(v(10.0, 10.0));
    let a = ed.doc.add_line(p0, p1).unwrap();
    let b = ed.doc.add_line(p1, p2).unwrap();
    ed.commit("Corner");
    ed.add_constraints(
        "Relations",
        &[
            Constraint::Horizontal { line: a },
            Constraint::Vertical { line: b },
            // The far end stays put, so it stays a snap target and a guide start.
            Constraint::Fix {
                point: p0,
                at: v(0.0, 0.0),
            },
        ],
    )
    .unwrap();
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &sel, v(10.0, 10.0));
    sel.handle(Input::DragStart(grab, m), &mut ed);
    let p = ptr(&ed, &sel, v(5.0, 10.0));
    sel.handle(Input::Drag(p), &mut ed);
    // The corner below followed, to keep its line upright.
    let pulled = ed.doc.point(p1).unwrap();
    assert!(pulled.distance(v(10.0, 0.0)) > 1.0, "{pulled:?}");
    assert!(sel.snap_excludes(&ed, p2) && sel.snap_excludes(&ed, b));
    assert!(sel.snap_excludes(&ed, p1), "pulled along");
    assert!(sel.snap_excludes(&ed, a), "its line changed with it");
    assert!(sel.guide_excludes(&ed, v(10.0, 0.0), 1e-6), "where it was");
    assert!(sel.guide_excludes(&ed, pulled, 1e-6), "where it is");
    assert_eq!(ed.doc.point(p0).unwrap(), v(0.0, 0.0));
    assert!(
        !sel.snap_excludes(&ed, p0),
        "what stays put is still a snap target"
    );
    assert!(
        !sel.guide_excludes(&ed, v(0.0, 0.0), 1e-6),
        "and a guide start"
    );
    sel.handle(Input::DragEnd(p, m), &mut ed);
    let hover = ptr(&ed, &sel, v(30.0, 30.0));
    sel.handle(Input::Hover(hover), &mut ed);
    assert!(!sel.snap_excludes(&ed, p1) && !sel.snap_excludes(&ed, a));
    assert!(!sel.guide_excludes(&ed, v(10.0, 0.0), 1e-6));
}

/// Two rectangles drawn overlapping, the second one picked (all four sides, or three of
/// them): a trim dragged across the second one's top and the first one's right side.
fn trim_across_picked_rectangle(pick_top: bool) -> Vec<Shape> {
    let mut ed = Editor::default();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(0.0, 0.0));
    click(&mut ed, &mut rect, v(50.0, 30.0));
    let first: Vec<EntityId> = ed.curve_ids().into_iter().collect();
    let mut rect = RectangleTool::default();
    click(&mut ed, &mut rect, v(40.0, 8.0));
    click(&mut ed, &mut rect, v(80.0, 22.0));
    let top = |ed: &Editor, id: EntityId| matches!(ed.doc.shape(id), Some(Shape::Line { a, b }) if a.y == 22.0 && b.y == 22.0);
    ed.selection = ed
        .curve_ids()
        .into_iter()
        .filter(|c| !first.contains(c) && (pick_top || !top(&ed, *c)))
        .collect();
    assert_eq!(ed.selection.len(), if pick_top { 4 } else { 3 });
    let mut tool = TrimTool::default();
    drag_trim(&mut ed, &mut tool, v(45.0, 26.0), v(55.0, 12.0));
    ed.curve_ids()
        .into_iter()
        .filter_map(|c| ed.doc.shape(c))
        .collect()
}

/// A trim drag across a picked rectangle trims its side back to the curve that crosses it,
/// not taken whole: the selection isn't the cutting set (its own sides meet only at its
/// corners).
#[test]
fn a_trim_drag_across_a_picked_rectangle_keeps_its_side() {
    for pick_top in [true, false] {
        let shapes = trim_across_picked_rectangle(pick_top);
        let at_top = |x0: f64, x1: f64| {
            shapes.iter().any(|s| match *s {
                Shape::Line { a, b } => {
                    a.y == 22.0
                        && b.y == 22.0
                        && near(DVec2::new(a.x.min(b.x), 0.0), DVec2::new(x0, 0.0))
                        && near(DVec2::new(a.x.max(b.x), 0.0), DVec2::new(x1, 0.0))
                }
                _ => false,
            })
        };
        assert!(
            at_top(50.0, 80.0),
            "pick_top {pick_top}: the top stays from the first rectangle's side: {shapes:?}"
        );
        assert!(!at_top(40.0, 80.0), "pick_top {pick_top}: {shapes:?}");
        // The first rectangle's right side lost its piece inside the picked one.
        let on_side = |y: f64| {
            shapes.iter().any(|s| match *s {
                Shape::Line { a, b } => {
                    a.x == 50.0 && b.x == 50.0 && (a.y.min(b.y) < y && y < a.y.max(b.y))
                }
                _ => false,
            })
        };
        assert!(!on_side(15.0), "pick_top {pick_top}: {shapes:?}");
        assert!(
            on_side(4.0) && on_side(26.0),
            "pick_top {pick_top}: {shapes:?}"
        );
    }
}

// ---- Smart guides that show are true (docs/smart-guides-design.md, slices 1 and 2) ----

/// An alignment guide at `at`, plumb with `x` and level with `y`.
fn aligned(at: DVec2, x: Option<DVec2>, y: Option<DVec2>) -> Guide {
    Guide {
        at,
        kind: GuideKind::Aligned,
        from: [x, y],
    }
}

/// The pointer at `at` with a guide plumb with `x`, as the canvas makes it for `tool`.
fn plumb_with(tool: &dyn Tool, at: DVec2, x: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    let q = tool.guided_point(at);
    assert!((q.x - x.x).abs() <= TOL, "within reach of the guide");
    p.guide = Some(aligned(v(x.x, q.y), Some(x), None));
    tool.refine_pointer(&mut p);
    p
}

/// G, and a mouse drag: the base point lands on the guide, grabbed beside it or not, and goes
/// on following the pointer the other way.
#[test]
fn a_move_lands_on_the_guide_it_shows() {
    for by_mouse in [false, true] {
        let (mut ed, line, [a, b], _) = move_fixture();
        ed.selection = [line].into();
        let mut tool = SelectTool::default();
        let p = ptr(&ed, &tool, v(4.0, 0.1));
        if by_mouse {
            tool.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
        } else {
            assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
        }
        let (base, start) = {
            let g = tool.grab.as_ref().expect("moving");
            (g.base, g.start)
        };
        let source = v(30.0, 20.0);
        let to = v(start.x + (29.7 - base.x), start.y + 12.0);
        let p = plumb_with(&tool, to, source);
        tool.handle(
            if by_mouse {
                Input::Drag(p)
            } else {
                Input::Hover(p)
            },
            &mut ed,
        );
        let landed = v(30.0, base.y + 12.0);
        let moved = ed.doc.point(a).unwrap();
        assert!(
            moved.distance(landed - base) < 1e-9,
            "{by_mouse}: {moved:?}"
        );
        assert!(tool.reached_guide(&ed, &p.guide.unwrap()));
        let end = if by_mouse {
            Input::DragEnd(p, Modifiers::default())
        } else {
            Input::Click(p, Modifiers::default())
        };
        tool.handle(end, &mut ed);
        let moved = ed.doc.point(b).unwrap();
        assert!(moved.distance(v(10.0, 0.0) + landed - base) < 1e-9);
    }
}

#[test]
fn a_locked_or_typed_move_shows_only_a_guide_that_counts() {
    let (mut ed, line, _, _) = move_fixture();
    ed.selection = [line].into();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(5.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let source = v(30.0, 20.0);
    tool.key(ToolKey::X, Some(&p), &mut ed);
    let p = plumb_with(&tool, v(29.7, 4.0), source);
    assert_eq!(p.guide.unwrap().at, v(30.0, 0.0), "where it lands");
    tool.handle(Input::Hover(p), &mut ed);
    assert!(tool.reached_guide(&ed, &p.guide.unwrap()));
    // Locked to Y, being plumb with something does nothing.
    tool.key(ToolKey::Y, Some(&p), &mut ed);
    assert_eq!(plumb_with(&tool, v(29.7, 4.0), source).guide, None);
    tool.key(ToolKey::Y, Some(&p), &mut ed);
    tool.set_typed([Some(3.0), None]);
    assert_eq!(plumb_with(&tool, v(29.7, 4.0), source).guide, None);
}

/// A line's end held by its length can't reach the guide: the guide isn't drawn.
#[test]
fn a_move_stopped_short_shows_no_guide() {
    let (mut ed, _, [a, b], _) = move_fixture();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        })
        .unwrap();
    ed.doc
        .add_constraint(Constraint::Distance { a, b, value: 10.0 })
        .unwrap();
    assert!(ed.commit("Hold"));
    ed.selection = [b].into();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(10.0, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let p = plumb_with(&tool, v(29.7, 4.0), v(30.0, 20.0));
    tool.handle(Input::Hover(p), &mut ed);
    assert!(!tool.reached_guide(&ed, &p.guide.unwrap()));
}

#[test]
fn rotating_shows_no_alignment_guide() {
    let (mut ed, line, _, _) = move_fixture();
    ed.selection = [line].into();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(9.0, 3.0));
    assert!(tool.key(ToolKey::R, Some(&p), &mut ed));
    assert_eq!(plumb_with(&tool, v(29.7, 4.0), v(30.0, 20.0)).guide, None);
}

#[test]
fn a_vertical_line_shows_the_guide_that_sets_its_length() {
    let (beside, above) = (v(40.0, 10.1), v(0.1, 50.0));
    let mut p = Pointer::new(v(0.2, 10.0), TOL);
    (p.sources[0], p.sources[1]) = (Some(above), Some(beside));
    line::steer(v(0.0, 0.0), None, false, &mut p);
    let g = p.guide.unwrap();
    assert_eq!((g.kind, g.at), (GuideKind::Vertical, v(0.0, 10.1)));
    assert_eq!(g.from[1], Some(beside));
    // Level, the one plumb with its end.
    let mut p = Pointer::new(v(39.8, 0.2), TOL);
    p.sources[0] = Some(beside);
    line::steer(v(0.0, 0.0), None, false, &mut p);
    assert_eq!(p.guide.unwrap().from[1], Some(beside));
}

#[test]
fn a_locked_line_shows_what_it_is_level_with() {
    let source = v(40.0, 25.0);
    let mut p = Pointer::new(v(40.2, 9.0), TOL);
    p.sources[0] = Some(source);
    let lock = DrawLock::toggle(None, Axis::X, None, v(0.0, 0.0));
    line::steer(v(0.0, 0.0), lock, false, &mut p);
    let g = p.guide.unwrap();
    assert_eq!((g.at, g.from[1]), (v(40.0, 0.0), Some(source)));
}

/// A corner its side keeps level with the one dragged starts no guide: the two are level
/// wherever they go. One joined by a plain line does.
#[test]
fn a_point_kept_level_with_what_moves_starts_no_guide() {
    for level in [false, true] {
        let (mut ed, line, [a, b], _) = move_fixture();
        if level {
            ed.doc.begin();
            ed.doc
                .add_constraint(Constraint::Horizontal { line })
                .unwrap();
            ed.commit("Level");
        }
        ed.selection = [b].into();
        let mut tool = SelectTool::default();
        let p = ptr(&ed, &tool, v(10.0, 0.0));
        assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
        let hover = ptr(&ed, &tool, v(10.0, 0.0));
        tool.handle(Input::Hover(hover), &mut ed);
        let from = ed.doc.point(a).unwrap();
        assert_eq!(tool.guide_excludes(&ed, from, 1e-6), level);
    }
}

// ---- Guides work with geometry (docs/smart-guides-design.md, slice 4) ----

/// The pointer at `at` as the canvas decides it, with guides from `sources`, on from `held`.
fn guided(
    ed: &Editor,
    tool: &dyn Tool,
    at: DVec2,
    sources: &[DVec2],
    grid: Option<f64>,
    held: Option<Guide>,
) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    let options = SnapOptions {
        tolerance: TOL,
        grid,
        from: None,
    };
    p.snap = ed.snap_excluding(at, options, |id| tool.snap_excludes(ed, id), |_| false);
    for (slot, q) in p.sources.iter_mut().zip(sources) {
        *slot = Some(*q);
    }
    p.held = held;
    crate::guides::decide(&mut p, tool, ed, grid);
    p
}

/// A slanted line, crossing y = 0 at (40, 0).
fn slanted() -> Editor {
    let mut ed = with_auto_relations();
    ed.doc.begin();
    let a = ed.doc.add_point(v(30.0, -20.0));
    let b = ed.doc.add_point(v(60.0, 40.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Wall");
    ed.sync();
    ed
}

#[test]
fn a_level_line_stops_where_it_meets_a_wall_face() {
    for relations in [true, false] {
        for locked in [false, true] {
            let mut ed = slanted();
            ed.prefs.auto_relations = relations;
            let mut tool = LineTool::default();
            click(&mut ed, &mut tool, v(0.0, 0.0));
            if locked {
                assert!(tool.lock_axis(Axis::X));
            }
            let p = guided(&ed, &tool, v(40.0 - 0.3 * TOL, 0.4 * TOL), &[], None, None);
            assert!(p.pos().distance(v(40.0, 0.0)) < 1e-9, "{:?}", p.pos());
            assert_eq!(p.pos().y, 0.0);
            assert_eq!(p.snap.map(|s| s.kind), Some(drift_geom::SnapKind::OnCurve));
            assert_eq!(p.guide.map(|g| g.kind), Some(GuideKind::Horizontal));
            // Well off it, the line is level and goes by.
            let p = guided(&ed, &tool, v(30.0, 0.4 * TOL), &[], None, None);
            assert_eq!(p.pos(), v(30.0, 0.0));
        }
    }
}

#[test]
fn a_guide_crosses_a_curve_where_the_point_goes() {
    let ed = slanted();
    // Level with a source, before the first click.
    let tool = LineTool::default();
    let source = v(0.0, 16.0);
    let p = guided(&ed, &tool, v(48.2, 16.3), &[source], None, None);
    assert!(p.pos().distance(v(48.0, 16.0)) < 1e-9, "{:?}", p.pos());
    assert!(p.on_curve().is_some());
    assert_eq!(p.guide.unwrap().from, [None, Some(source)]);
}

#[test]
fn a_45_degree_line_stops_level_with_a_source() {
    let mut ed = with_auto_relations();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let source = v(50.0, 20.0);
    let mut p = Pointer::new(v(20.3, 19.6), TOL);
    p.angle_step = Some(45.0);
    p.sources[0] = Some(source);
    crate::guides::decide(&mut p, &tool, &ed, None);
    assert!(p.pos().distance(v(20.0, 20.0)) < 1e-9, "{:?}", p.pos());
    assert_eq!(p.pos().y, 20.0);
    let g = p.guide.unwrap();
    assert_eq!((g.kind, g.from[1]), (GuideKind::Direction, Some(source)));
    assert_eq!(p.auto_relation(), None);
}

#[test]
fn a_guide_holds_on_small_moves() {
    let ed = Editor::default();
    let tool = LineTool::default();
    let source = [v(50.0, 20.0)];
    let at = |d: f64| v(0.0, 20.0 + d * TOL);
    let fresh = |d| guided(&ed, &tool, at(d), &source, None, None).guide;
    let held = fresh(0.5);
    assert!(held.is_some());
    assert!(
        fresh(0.7).is_none(),
        "a guide alone is lighter than a point"
    );
    let on = guided(&ed, &tool, at(0.7), &source, None, held);
    assert_eq!(on.pos().y, 20.0, "held");
    assert!(
        guided(&ed, &tool, at(0.9), &source, None, held)
            .guide
            .is_none()
    );
}

#[test]
fn an_off_grid_source_still_guides_with_grid_snap() {
    let ed = Editor::default();
    let tool = LineTool::default();
    let source = v(12.4 * TOL, 0.0);
    let grid = Some(5.0 * TOL);
    let p = guided(&ed, &tool, v(12.1 * TOL, 50.3 * TOL), &[source], grid, None);
    assert!(p.pos().distance(v(source.x, 50.0 * TOL)) < 1e-9);
}

/// Along a level wall the line stays on it, held to it.
#[test]
fn a_guide_along_a_curve_keeps_to_it() {
    let mut ed = with_auto_relations();
    ed.doc.begin();
    let a = ed.doc.add_point(v(10.0, 0.0));
    let b = ed.doc.add_point(v(60.0, 0.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Wall");
    ed.sync();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    let p = guided(&ed, &tool, v(47.0, 0.3 * TOL), &[], None, None);
    assert_eq!(p.pos(), v(47.0, 0.0));
    assert!(p.on_curve().is_some());
}

/// An arc's end goes where a guide crosses its circle, or shows none.
#[test]
fn an_arcs_end_goes_where_a_guide_crosses_its_circle() {
    let mut ed = Editor::default();
    let mut tool = ArcTool::default();
    click(&mut ed, &mut tool, v(0.0, 0.0));
    click(&mut ed, &mut tool, v(50.0, 0.0));
    let source = v(100.0, 30.0);
    let p = guided(&ed, &tool, v(40.1, 30.2), &[source], None, None);
    assert!(p.pos().distance(v(40.0, 30.0)) < 1e-9, "{:?}", p.pos());
    let p = guided(&ed, &tool, v(20.0, 30.2), &[source], None, None);
    assert_eq!(p.guide, None, "off the circle it says nothing");
}

/// A point dragged to where a guide meets a wall face lands there, held to the face.
#[test]
fn a_dragged_point_lands_where_a_guide_meets_a_face() {
    let mut ed = slanted();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 30.0));
    let b = ed.doc.add_point(v(10.0, 35.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.sync();
    let mut tool = SelectTool::default();
    let m = Modifiers::default();
    let grab = ptr(&ed, &tool, v(10.0, 35.0));
    tool.handle(Input::DragStart(grab, m), &mut ed);
    let p = guided(&ed, &tool, v(48.1, 16.2), &[v(90.0, 16.0)], None, None);
    assert!(p.pos().distance(v(48.0, 16.0)) < 1e-9, "{:?}", p.pos());
    tool.handle(Input::Drag(p), &mut ed);
    assert!(tool.reached_guide(&ed, &p.guide.unwrap()));
    tool.handle(Input::DragEnd(p, m), &mut ed);
    assert!(ed.doc.point(b).unwrap().distance(v(48.0, 16.0)) < 1e-6);
    let held = ed
        .doc
        .constraints()
        .any(|(_, c)| matches!(c, Constraint::PointOnCurve { point, .. } if *point == b));
    assert!(held);
}

// ---- Relations never move what was there (docs/smart-guides-design.md, slice 5) ----

/// Two loose lines whose near ends are a hair off level, and off plumb, with the origin.
fn near_level() -> (Editor, Vec<(EntityId, DVec2)>) {
    let mut ed = with_auto_relations();
    ed.doc.begin();
    let mut all = Vec::new();
    for at in [v(20.0, 0.45), v(30.0, 9.0), v(0.4, 20.0), v(9.0, 30.0)] {
        all.push((ed.doc.add_point(at), at));
    }
    ed.doc.add_line(all[0].0, all[1].0).unwrap();
    ed.doc.add_line(all[2].0, all[3].0).unwrap();
    ed.commit("Lines");
    ed.sync();
    (ed, all)
}

#[test]
fn a_relation_never_moves_the_geometry_it_lands_on() {
    // Onto an end and a middle, level and plumb, each way round.
    for (to, free) in [
        (v(20.0, 0.45), v(0.0, 0.0)),
        (v(0.4, 20.0), v(0.0, 0.0)),
        (v(25.0, 4.725), v(0.0, 4.3)),
        (v(4.7, 25.0), v(4.3, 0.0)),
    ] {
        for back in [false, true] {
            let (mut ed, all) = near_level();
            let mut tool = LineTool::default();
            let (from, end) = if back { (to, free) } else { (free, to) };
            click(&mut ed, &mut tool, from);
            let p = ptr(&ed, &tool, end);
            if !back {
                assert_eq!(p.auto_relation(), None, "the label promises none: {to:?}");
            }
            click(&mut ed, &mut tool, end);
            for &(id, at) in &all {
                assert_eq!(ed.doc.point(id).unwrap(), at, "{to:?} {back}");
            }
            assert_eq!(lines(&ed.doc), 3, "the line is drawn");
        }
    }
}

/// On a point that is exactly level the relation is added, and nothing moves.
#[test]
fn an_exactly_level_end_on_other_geometry_gets_its_relation() {
    let (mut ed, all) = near_level();
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(-10.0, 0.45));
    let p = ptr(&ed, &tool, v(20.1, 0.4));
    assert_eq!(p.snapped_point(), Some(all[0].0));
    assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert_eq!(horizontals(&ed.doc), 1);
    for (id, at) in all {
        assert!(ed.doc.point(id).unwrap().distance(at) < 1e-9);
    }
}

#[test]
fn closing_your_own_loop_keeps_its_horizontal() {
    // Begun on other geometry, the loop leaves that where it is: no relation a hair off.
    for joined in [false, true] {
        let mut ed = with_auto_relations();
        let mut was = None;
        if joined {
            ed.doc.begin();
            let a = ed.doc.add_point(v(0.0, 0.0));
            let b = ed.doc.add_point(v(-9.0, -9.0));
            ed.doc.add_line(a, b).unwrap();
            ed.commit("Line");
            ed.sync();
            was = Some((a, b));
        }
        let mut tool = LineTool::default();
        for at in [v(0.0, 0.0), v(0.0, 10.0), v(20.0, 10.0), v(20.0, 0.3)] {
            click(&mut ed, &mut tool, at);
        }
        let label = ptr(&ed, &tool, v(0.1, 0.1)).auto_relation();
        click(&mut ed, &mut tool, v(0.1, 0.1));
        assert!(tool.last.is_none(), "closed");
        assert_eq!(horizontals(&ed.doc), if joined { 1 } else { 2 });
        assert_eq!(label, (!joined).then_some(GuideKind::Horizontal));
        if let Some((a, b)) = was {
            assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 0.0));
            assert_eq!(ed.doc.point(b).unwrap(), v(-9.0, -9.0));
        }
    }
}

/// A wall run ending a hair off level on another wall, or on its corner, leaves that wall be.
#[test]
fn a_wall_joined_to_another_never_moves_it() {
    for end in [v(5000.0, 60.0), v(5000.0, 3000.0)] {
        let mut ed = with_auto_relations();
        let mut tool = WallTool::default();
        for at in [v(5000.0, 60.0), v(5000.0, 6000.0)] {
            click(&mut ed, &mut tool, at);
        }
        tool.handle(Input::Finish, &mut ed);
        ed.sync();
        let was: Vec<(EntityId, DVec2)> = ed
            .doc
            .iter()
            .filter_map(|(id, e)| match e.kind {
                EntityKind::Point(p) if !ed.is_made(id) => Some((id, p)),
                _ => None,
            })
            .collect();
        let mut tool = WallTool::default();
        let mut go = |at: DVec2, ed: &mut Editor| {
            let mut p = Pointer::new(at, 80.0);
            p.snap = ed.index.snap(
                at,
                SnapOptions {
                    tolerance: 80.0,
                    grid: None,
                    from: None,
                },
                |_| false,
            );
            crate::guides::decide(&mut p, &tool, ed, None);
            tool.handle(Input::Hover(p), ed);
            tool.handle(Input::Click(p, Modifiers::default()), ed);
        };
        go(v(0.0, end.y - 50.0), &mut ed);
        go(end, &mut ed);
        assert_eq!(ed.doc.walls().count(), 2, "drawn");
        for (id, at) in was {
            assert!(
                ed.doc.point(id).unwrap().distance(at) < 1e-9,
                "{end:?}: {at:?} went to {:?}",
                ed.doc.point(id)
            );
        }
    }
}

// ---- Whole objects line up (docs/smart-guides-design.md, slice 8) ----

/// A rectangle from `min` to `max`, its sides in order from the bottom, none related.
fn box_of(ed: &mut Editor, min: DVec2, max: DVec2) -> Vec<EntityId> {
    ed.doc.begin();
    let c = [min, v(max.x, min.y), max, v(min.x, max.y)].map(|p| ed.doc.add_point(p));
    let sides = (0..4)
        .map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Box");
    ed.sync();
    sides
}

const VIEW: Bounds = Bounds {
    min: DVec2::splat(-200.0),
    max: DVec2::splat(200.0),
};

/// The pointer at `at` as the canvas decides it, after `tool` looked around.
fn around(ed: &Editor, tool: &mut dyn Tool, at: DVec2, last: Option<Pointer>) -> Pointer {
    tool.look_around(ed, VIEW);
    let mut p = Pointer::new(at, TOL);
    if let Some(last) = last {
        (p.held, p.held_objects) = (last.guide, last.objects);
    }
    let options = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    p.snap = ed.snap_excluding(
        at,
        options,
        |id| tool.snap_excludes(ed, id),
        |c| tool.snap_excludes_copy(c),
    );
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

#[test]
fn a_shape_lines_up_its_edges_and_middle_with_anothers() {
    let start = [v(0.0, 0.0), v(10.0, 6.0)];
    // Another, 20 wide and 8 high, its middle at (50, 24).
    for (to, lands) in [
        // Left edges, middles, and the moved one's right with the other's left.
        (v(40.2, 60.0), v(40.0, 60.0)),
        (v(44.8, 60.0), v(45.0, 60.0)),
        (v(30.2, 60.0), v(30.0, 60.0)),
        // Level: the bottoms, beside it.
        (v(90.0, 20.2), v(90.0, 20.0)),
        // Both at once.
        (v(44.8, 50.0), v(45.0, 50.0)),
        // Near nothing.
        (v(80.0, 61.0), v(80.0, 61.0)),
    ] {
        let mut ed = Editor::default();
        let sides = box_of(&mut ed, start[0], start[1]);
        box_of(&mut ed, v(40.0, 20.0), v(60.0, 28.0));
        ed.selection = sides.iter().copied().collect();
        let mut tool = SelectTool::default();
        let p = ptr(&ed, &tool, v(3.3, 2.2));
        assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
        let p = around(&ed, &mut tool, v(3.3, 2.2) + to, None);
        tool.handle(Input::Hover(p), &mut ed);
        let corner = ed.doc.shape(sides[0]).unwrap().bounds().min;
        assert!(corner.distance(lands) < 1e-9, "{to:?} landed {corner:?}");
        let moved = lands != to;
        assert_eq!(p.objects.iter().any(Option::is_some), moved);
        if moved {
            assert!(tool.reached_guide(&ed, &p.guide.unwrap()));
        }
        let before = ed.doc.constraints().count();
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        assert_eq!(ed.doc.constraints().count(), before, "no relation added");
        let corner = ed.doc.shape(sides[0]).unwrap().bounds().min;
        assert!(corner.distance(lands) < 1e-9);
    }
}

#[test]
fn nothing_moving_is_a_source() {
    // A shape joined by a line to another point, alone: wherever it goes, it lines up with
    // nothing, not where it was, nor what it pulls along.
    let mut ed = Editor::default();
    let sides = box_of(&mut ed, v(0.0, 0.0), v(10.0, 6.0));
    ed.selection = sides.iter().copied().collect();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(3.3, 2.2));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    for d in [v(0.2, 0.1), v(0.1, 30.0), v(10.1, 0.2), v(5.1, 3.1)] {
        let p = around(&ed, &mut tool, v(3.3, 2.2) + d, None);
        assert_eq!(p.objects, [None; 2], "{d:?}");
        tool.handle(Input::Hover(p), &mut ed);
    }
}

#[test]
fn an_alignment_holds_and_a_lock_keeps_what_is_across_it() {
    let mut ed = Editor::default();
    let sides = box_of(&mut ed, v(0.0, 0.0), v(10.0, 6.0));
    box_of(&mut ed, v(40.0, 20.0), v(60.0, 28.0));
    ed.selection = sides.iter().copied().collect();
    let mut tool = SelectTool::default();
    let from = v(3.3, 2.2);
    let p = ptr(&ed, &tool, from);
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let at = |d: f64| from + v(40.0 + d * TOL, 60.0);
    let on = around(&ed, &mut tool, at(0.5), None);
    assert!(on.objects[0].is_some());
    assert!(around(&ed, &mut tool, at(0.7), None).objects[0].is_none());
    assert!(around(&ed, &mut tool, at(0.7), Some(on)).objects[0].is_some());
    // Along X, what is level with it says nothing.
    tool.key(ToolKey::X, Some(&on), &mut ed);
    let p = around(&ed, &mut tool, from + v(40.2, 20.2), None);
    assert!(p.objects[0].is_some() && p.objects[1].is_none());
    tool.handle(Input::Hover(p), &mut ed);
    let corner = ed.doc.shape(sides[0]).unwrap().bounds().min;
    assert!(corner.distance(v(40.0, 0.0)) < 1e-9, "{corner:?}");
}

#[test]
fn a_groups_edge_lines_up_with_a_wall_face() {
    let mut ed = Editor::default();
    let mut members = box_of(&mut ed, v(0.0, 0.0), v(10.0, 6.0));
    members.extend(box_of(&mut ed, v(12.0, 0.0), v(15.0, 4.0)));
    ed.selection = members.iter().copied().collect();
    ed.make_group().expect("a group");
    // A lone plumb line: a face.
    ed.doc.begin();
    let a = ed.doc.add_point(v(70.0, -50.0));
    let b = ed.doc.add_point(v(70.0, 50.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Face");
    ed.sync();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(3.3, 2.2));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    // Its right edge, 15 from its left.
    let p = around(&ed, &mut tool, v(3.3, 2.2) + v(55.2, 12.0), None);
    tool.handle(Input::Hover(p), &mut ed);
    let corner = ed.doc.shape(members[0]).unwrap().bounds().min;
    assert!(corner.distance(v(55.0, 12.0)) < 1e-9, "{corner:?}");
}

/// A block copy, moved and placed, lines up its middle with another's.
#[test]
fn a_copy_lines_up_its_middle_with_anothers() {
    let mut ed = Editor::default();
    let sides = box_of(&mut ed, v(0.0, 0.0), v(10.0, 6.0));
    ed.selection = sides.iter().copied().collect();
    let first = ed.make_block("Chair").expect("a block");
    ed.sync();
    let middle = |ed: &Editor, id| ed.instance_bounds(id).center();
    let was = middle(&ed, first);
    ed.place_block = ed.doc.instance(first).map(|i| i.block);
    let offset = ed.doc.instance(first).unwrap().at - was;
    let mut tool = BlockTool::default();
    // Placed above it, and off to the side by a hair.
    let p = around(&ed, &mut tool, was + offset + v(0.2, 40.0), None);
    tool.handle(Input::Hover(p), &mut ed);
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    ed.sync();
    let second = ed
        .doc
        .instances()
        .map(|(id, _)| id)
        .find(|id| *id != first)
        .expect("placed");
    assert!((middle(&ed, second) - was).distance(v(0.0, 40.0)) < 1e-9);
    // Then moved beside it.
    ed.selection.clear();
    ed.selected_instances = [second].into();
    let mut tool = SelectTool::default();
    let from = middle(&ed, second) + offset;
    let p = ptr(&ed, &tool, from);
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let p = around(&ed, &mut tool, from + v(50.0, -39.8), None);
    tool.handle(Input::Hover(p), &mut ed);
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert!((middle(&ed, second) - was).distance(v(50.0, 0.0)) < 1e-9);
}

/// Before the pointer moves, nothing does: a copy pasted near another stays where it landed.
#[test]
fn a_move_that_has_gone_nowhere_lines_up_with_nothing() {
    let mut ed = Editor::default();
    let sides = box_of(&mut ed, v(0.2, 0.0), v(10.2, 6.0));
    box_of(&mut ed, v(0.0, 30.0), v(20.0, 38.0));
    ed.selection = sides.iter().copied().collect();
    let mut tool = SelectTool::default();
    let from = v(3.3, 2.2);
    let p = ptr(&ed, &tool, from);
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    assert_eq!(around(&ed, &mut tool, from, None).objects, [None; 2]);
    assert!(around(&ed, &mut tool, from + v(0.0, 2.0), None).objects[0].is_some());
}

// ---- Crossings, extensions and parallels (docs/smart-guides-design.md, slice 11) ----

/// The pointer at `at` with guides from the lines `lines`, drawn in `ed`.
fn beside_lines(ed: &Editor, tool: &dyn Tool, at: DVec2, lines: &[EntityId]) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    let options = SnapOptions {
        tolerance: TOL,
        grid: None,
        from: None,
    };
    p.snap = ed.snap_excluding(at, options, |id| tool.snap_excludes(ed, id), |_| false);
    for (slot, id) in p.lines.iter_mut().zip(lines) {
        if let Some(Shape::Line { a, b }) = ed.doc.shape(*id) {
            *slot = Some(crate::guides::LineSource {
                a,
                b,
                entity: Some(*id),
            });
        }
    }
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

/// Lines between the points given, each alone.
fn loose_lines(lines: &[(DVec2, DVec2)]) -> (Editor, Vec<EntityId>) {
    let mut ed = with_auto_relations();
    ed.doc.begin();
    let ids = lines
        .iter()
        .map(|&(a, b)| {
            let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
            ed.doc.add_line(a, b).unwrap()
        })
        .collect();
    ed.commit("Lines");
    ed.sync();
    (ed, ids)
}

#[test]
fn two_crossing_lines_snap_where_they_cross() {
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(30.0, 30.0)), (v(0.0, 20.0), v(50.0, 0.0))]);
    let cross = 100.0 / 7.0;
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(-20.0, 40.0));
    let p = ptr(&ed, &tool, v(cross + 0.2, cross - 0.1));
    assert_eq!(p.snap.unwrap().kind, drift_geom::SnapKind::Intersection);
    assert!(p.pos().distance(v(cross, cross)) < 1e-9);
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    // Held to both.
    for id in ids {
        let held =
            |c: &Constraint| matches!(c, Constraint::PointOnCurve { curve, .. } if *curve == id);
        assert!(constraints(&ed).iter().any(held));
    }
    let (_, _, b) = newest_line(&ed);
    assert!(b.distance(v(cross, cross)) < 1e-9);
}

#[test]
fn a_marked_line_is_extended_past_its_ends() {
    // Along (1, 2), ending at (10, 20).
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0)), (v(60.0, 0.0), v(50.0, 5.0))]);
    let mut tool = LineTool::default();
    let p = beside_lines(&ed, &tool, v(20.2, 39.9), &ids[..1]);
    let at = p.pos();
    assert!((at.y - 2.0 * at.x).abs() < 1e-9 && at.distance(v(20.2, 39.9)) < TOL);
    let g = p.guide.unwrap();
    assert_eq!(
        (g.kind, g.from[0]),
        (GuideKind::Direction, Some(v(10.0, 20.0)))
    );
    assert_eq!(p.line_guide_name(), Some("Extension"));
    // Not marked: nothing.
    assert_eq!(beside_lines(&ed, &tool, v(20.2, 39.9), &[]).guide, None);
    // Two of them meet, though the lines don't: at (12, 24).
    let p = beside_lines(&ed, &tool, v(12.2, 23.9), &ids);
    assert!(p.pos().distance(v(12.0, 24.0)) < 1e-9, "{:?}", p.pos());
    assert!(p.guide.unwrap().from.iter().all(Option::is_some));
    // A level line stops on it, free or locked, and gets its own relation only.
    click(&mut ed, &mut tool, v(-30.0, 40.0));
    for locked in [false, true] {
        if locked {
            assert!(tool.lock_axis(Axis::X));
        }
        let p = beside_lines(&ed, &tool, v(20.2, 40.2), &ids[..1]);
        assert!(p.pos().distance(v(20.0, 40.0)) < 1e-9, "{:?}", p.pos());
        assert_eq!(p.auto_relation(), Some(GuideKind::Horizontal));
        assert_eq!(p.guide.unwrap().from[1], Some(v(10.0, 20.0)));
    }
    let p = beside_lines(&ed, &tool, v(20.2, 40.2), &ids[..1]);
    let before = ed.doc.constraints().count();
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    assert_eq!(ed.doc.constraints().count(), before + 1, "Horizontal");
}

#[test]
fn an_extension_stops_on_a_curve_it_meets() {
    let (ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0)), (v(0.0, 60.0), v(70.0, 60.0))]);
    let tool = LineTool::default();
    let p = beside_lines(&ed, &tool, v(30.2, 60.1), &ids[..1]);
    assert!(p.pos().distance(v(30.0, 60.0)) < 1e-9, "{:?}", p.pos());
    assert_eq!(p.on_curve(), Some(ids[1]));
}

#[test]
fn a_line_beside_a_marked_one_comes_out_parallel() {
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0))]);
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(50.0, 0.0));
    let p = beside_lines(&ed, &tool, v(60.2, 19.9), &ids);
    assert_eq!(p.auto_relation(), Some(GuideKind::Parallel(ids[0])));
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let (line, a, b) = newest_line(&ed);
    assert!((b - a).normalize().perp_dot(v(1.0, 2.0)).abs() < 1e-9);
    assert!(constraints(&ed).contains(&Constraint::Parallel { a: line, b: ids[0] }));
    assert_eq!(ed.doc.shape(ids[0]).unwrap().bounds().max, v(10.0, 20.0));
}

/// Square to a line rested on, from anywhere beside it and from a place along it.
#[test]
fn a_line_drawn_near_square_to_a_marked_one_comes_out_square() {
    for from in [v(50.0, 0.0), v(5.0, 10.0)] {
        let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0))]);
        let mut tool = LineTool::default();
        click(&mut ed, &mut tool, from);
        let near = from + v(20.1, -9.9);
        // Not marked: nothing.
        assert_eq!(beside_lines(&ed, &tool, near, &[]).guide, None);
        let p = beside_lines(&ed, &tool, near, &ids);
        assert_eq!(p.auto_relation(), Some(GuideKind::Perpendicular(ids[0])));
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        let (line, a, b) = newest_line(&ed);
        assert!((b - a).normalize().dot(v(1.0, 2.0)).abs() < 1e-9);
        assert!(constraints(&ed).contains(&Constraint::Perpendicular { a: line, b: ids[0] }));
        assert_eq!(ed.doc.shape(ids[0]).unwrap().bounds().max, v(10.0, 20.0));
    }
}

/// A marked line that takes no relation (a block's) still says which way it steers.
#[test]
fn a_line_without_an_entity_says_how_it_steers() {
    use crate::editor::Steer;
    let (mut ed, _) = loose_lines(&[]);
    let steer = |ed: &Editor, tool: &LineTool, at| {
        let mut p = Pointer::new(at, TOL);
        p.lines[0] = Some(crate::guides::LineSource {
            a: v(0.0, 0.0),
            b: v(10.0, 20.0),
            entity: None,
        });
        crate::guides::decide(&mut p, tool, ed, None);
        (p.steered(), p.line_guide_name())
    };
    let mut tool = LineTool::default();
    click(&mut ed, &mut tool, v(50.0, 0.0));
    assert_eq!(
        steer(&ed, &tool, v(70.1, -9.9)).0,
        Some(Steer::Perpendicular)
    );
    assert_eq!(steer(&ed, &tool, v(60.2, 19.9)).0, Some(Steer::Parallel));
    tool.finish();
    // On from its end: along it is its extension, not parallel to it.
    click(&mut ed, &mut tool, v(10.0, 20.0));
    assert_eq!(steer(&ed, &tool, v(20.1, 39.9)), (None, Some("Extension")));
    assert_eq!(
        steer(&ed, &tool, v(30.1, 10.1)).0,
        Some(Steer::Perpendicular)
    );
}

/// With automatic relations off the guides still steer, and leave nothing behind.
#[test]
fn without_auto_relations_the_guides_only_place_points() {
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0))]);
    ed.prefs.auto_relations = false;
    // Square to the marked line, along it, then square to the line drawn on from.
    for (from, to) in [
        (v(50.0, 0.0), v(70.1, -9.9)),
        (v(50.0, 50.0), v(60.2, 69.9)),
    ] {
        let mut tool = LineTool::default();
        click(&mut ed, &mut tool, from);
        let mut p = beside_lines(&ed, &tool, to, &ids);
        p.relations = false;
        assert!(p.guide.is_some());
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        let (_, a, b) = newest_line(&ed);
        let on = b + (b - a).perp() + v(0.1, 0.0);
        let mut p = ptr_square(&ed, &tool, on);
        p.relations = false;
        assert!(matches!(p.guide.unwrap().kind, GuideKind::Perpendicular(_)));
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    }
    assert!(constraints(&ed).is_empty(), "{:?}", constraints(&ed));
}

/// What is moved lines its base point up with a line extended.
#[test]
fn a_move_lands_on_a_line_extended() {
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(10.0, 20.0)), (v(60.0, 0.0), v(70.0, 0.0))]);
    ed.selection = [ids[1]].into();
    let mut tool = SelectTool::default();
    let from = v(65.0, 0.0);
    let p = ptr(&ed, &tool, from);
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    let base = tool.grab.as_ref().unwrap().base;
    let to = v(30.1, 60.1);
    let p = beside_lines(&ed, &tool, to, &ids[..1]);
    tool.handle(Input::Hover(p), &mut ed);
    let at = base + tool.grab.as_ref().unwrap().applied;
    assert!(
        (at.y - 2.0 * at.x).abs() < 1e-9 && at.distance(to) < TOL,
        "{at:?}"
    );
}

/// Every way two things meet is marked as an intersection, and nothing else is.
#[test]
fn intersections_are_marked_however_they_come_about() {
    // Two lines crossing at (15, 15), one pointing on past (20, 20), and a level one.
    let (mut ed, ids) = loose_lines(&[
        (v(0.0, 0.0), v(20.0, 20.0)),
        (v(5.0, 25.0), v(20.0, 10.0)),
        (v(90.0, 10.0), v(70.0, 20.0)),
        (v(0.0, 60.0), v(90.0, 60.0)),
    ]);
    let mut tool = LineTool::default();
    let at = |tool: &LineTool, ed: &Editor, at, lines: &[EntityId]| {
        beside_lines(ed, tool, at, lines).at_intersection()
    };
    assert!(at(&tool, &ed, v(15.1, 15.1), &[]), "two lines");
    let meet = v(110.0 / 3.0, 110.0 / 3.0);
    let pair = [ids[0], ids[2]];
    assert!(at(&tool, &ed, meet + v(0.2, 0.0), &pair), "two extended");
    assert!(at(&tool, &ed, v(60.1, 60.1), &pair), "one, and a line");
    assert!(!at(&tool, &ed, v(50.1, 50.0), &pair), "along one");
    assert!(!at(&tool, &ed, v(7.0, 7.1), &pair), "along a line");
    assert!(!at(&tool, &ed, v(20.0, 20.1), &pair), "an end");
    let both = [v(120.0, 80.0), v(130.0, 90.0)];
    let p = guided(&ed, &tool, v(120.1, 90.1), &both, None, None);
    assert!(p.at_intersection(), "two points' guides");
    let p = guided(&ed, &tool, v(120.1, 100.0), &both, None, None);
    assert!(!p.at_intersection(), "one's alone");
    // A level line: where it meets one, not along one it lies on.
    click(&mut ed, &mut tool, v(-30.0, 60.0));
    assert!(!at(&tool, &ed, v(40.0, 60.1), &[]), "along the level line");
    tool.finish();
    click(&mut ed, &mut tool, v(-30.0, 12.0));
    assert!(at(&tool, &ed, v(12.1, 12.1), &[]), "level onto a line");
    assert!(!at(&tool, &ed, v(-10.0, 12.1), &[]), "only level");
}

/// A line's own end or middle is never an intersection, however near the pointer passes it,
/// though the guides from it and from the others cross the line right there.
#[test]
fn a_lines_own_points_are_never_intersections() {
    let sets: [&[(DVec2, DVec2)]; 4] = [
        &[(v(0.0, 0.0), v(60.0, 0.0))],
        &[(v(0.0, 0.0), v(50.0, 41.0))],
        // A corner, and a side level with the other's end.
        &[(v(0.0, 0.0), v(60.0, 0.0)), (v(60.0, 0.0), v(60.0, 40.0))],
        &[(v(0.0, 0.0), v(40.0, 30.0)), (v(90.0, 30.0), v(130.0, 0.0))],
    ];
    let mut wrong = std::collections::BTreeMap::<String, usize>::new();
    for (k, set) in sets.iter().enumerate() {
        let (mut ed, ids) = loose_lines(set);
        let spots: Vec<DVec2> = set
            .iter()
            .flat_map(|&(a, b)| [a, b, (a + b) / 2.0])
            .collect();
        for from in [None, Some(v(-40.0, 0.0)), Some(v(-35.0, 77.0))] {
            let mut tool = LineTool::default();
            if let Some(from) = from {
                click(&mut ed, &mut tool, from);
            }
            for marked in [&spots[..], &spots[..1], &spots[2..3], &[]] {
                for (i, spot) in spots.iter().enumerate() {
                    let mut last = None;
                    // In and out again round it, as a hand does.
                    for n in 0..600 {
                        let t = f64::from(n) * 0.11;
                        let at = *spot + DVec2::from_angle(t) * TOL * 3.0 * (0.23 * t).sin().abs();
                        let mut p = Pointer::new(at, TOL);
                        p.directions = true;
                        let options = SnapOptions {
                            tolerance: TOL,
                            grid: None,
                            from: tool.snap_from(),
                        };
                        p.snap = ed.snap_excluding(at, options, |_| false, |_| false);
                        for (slot, q) in p.sources.iter_mut().zip(marked) {
                            *slot = Some(*q);
                        }
                        if !marked.is_empty() {
                            for (slot, (id, &(a, b))) in
                                p.lines.iter_mut().zip(ids.iter().zip(*set))
                            {
                                let entity = Some(*id);
                                *slot = Some(crate::guides::LineSource { a, b, entity });
                            }
                        }
                        p.hold(last);
                        crate::guides::decide(&mut p, &tool, &ed, None);
                        last = Some(p);
                        if p.at_intersection() && spots.iter().any(|s| s.distance(p.pos()) < 1e-6) {
                            let what = format!(
                                "set {k} spot {i} from {from:?} marked {} {:?} {:?}",
                                marked.len(),
                                p.snap.map(|s| s.kind),
                                p.guide.map(|g| (g.kind, g.from))
                            );
                            *wrong.entry(what).or_default() += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// With the pointer moving about inside the mark round an intersection (a ring 1.1 capture
/// radii wide), it stays the intersection, in one place: two lines crossing under a line being
/// drawn, a level or 45° line onto another, and two lines extended. Only a perpendicular point
/// nearer by may take over.
#[test]
fn an_intersection_stays_put_while_the_pointer_moves_inside_its_mark() {
    let mut seed = 7_u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1_000_003) as f64 / 1_000_003.0
    };
    for mode in ["across", "extended", "level", "45"] {
        let mut tried = 0;
        while tried < 40 {
            let tol = 0.2 + 3.0 * random();
            let c = v(200.0 * random() - 100.0, 200.0 * random() - 100.0);
            let (u, w) = (
                DVec2::from_angle(3.1 * random()),
                DVec2::from_angle(3.1 * random()),
            );
            let onto = match mode {
                "level" => DVec2::X,
                "45" => DVec2::ONE.normalize(),
                _ => w,
            };
            // (Not too shallow to say where they cross, nor on the origin, a point of its own.)
            if u.perp_dot(onto).abs() < 0.35 || c.length() < 20.0 {
                continue;
            }
            tried += 1;
            let (set, from) = match mode {
                "across" => (
                    vec![(c - u * 61.0, c + u * 97.0), (c - w * 53.0, c + w * 88.0)],
                    c + v(37.0, -120.0),
                ),
                "extended" => (
                    vec![(c + u * 40.0, c + u * 97.0), (c + w * 35.0, c + w * 88.0)],
                    c + v(37.0, -120.0),
                ),
                _ => (vec![(c - u * 61.0, c + u * 97.0)], c - onto * 70.0),
            };
            let (mut ed, _) = loose_lines(&set);
            let mut tool = LineTool::default();
            click(&mut ed, &mut tool, from);
            let (mut last, mut foot) = (None, false);
            for k in 0..200 {
                let t = f64::from(k) * 0.21;
                let at = c + DVec2::from_angle(t) * tol * 1.1 * (0.37 * t).sin().abs();
                let mut p = Pointer::new(at, tol);
                p.directions = true;
                p.angle_step = (mode == "45").then_some(45.0);
                let options = SnapOptions {
                    tolerance: tol,
                    grid: None,
                    from: tool.snap_from(),
                };
                p.snap = ed.snap_excluding(at, options, |_| false, |_| false);
                if mode == "extended" {
                    for (slot, &(a, b)) in p.lines.iter_mut().zip(&set) {
                        *slot = Some(crate::guides::LineSource { a, b, entity: None });
                    }
                }
                p.hold(last);
                crate::guides::decide(&mut p, &tool, &ed, None);
                last = Some(p);
                foot |= p
                    .snap
                    .is_some_and(|s| s.kind == drift_geom::SnapKind::Perpendicular);
                if foot && matches!(mode, "level" | "45") {
                    break;
                }
                assert!(
                    p.at_intersection(),
                    "{mode} {k}: {:?} {:?}",
                    p.snap,
                    p.guide
                );
                assert!(p.pos().distance(c) < 1e-6, "{mode} {k}: at {:?}", p.pos());
            }
        }
    }
}

// ---- A line pulled by its end keeps its direction ----

/// A line from (0, 0) to (30, 10), its end being dragged, with the lines `others` there too:
/// (editor, tool, end).
fn end_dragged(others: &[(DVec2, DVec2)]) -> (Editor, SelectTool, EntityId) {
    let mut lines = vec![(v(0.0, 0.0), v(30.0, 10.0))];
    lines.extend(others);
    let (mut ed, ids) = loose_lines(&lines);
    let Some(EntityKind::Line { b, .. }) = ed.doc.get(ids[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    let mut tool = SelectTool::default();
    let grab = ptr(&ed, &tool, v(30.0, 10.0));
    tool.handle(Input::DragStart(grab, Modifiers::default()), &mut ed);
    assert_eq!(tool.grab.as_ref().unwrap().ids, [b]);
    (ed, tool, b)
}

#[test]
fn a_dragged_end_keeps_its_lines_direction_until_pulled_off_it() {
    let (mut ed, mut tool, end) = end_dragged(&[]);
    let u = v(3.0, 1.0).normalize();
    // Longer and shorter, `off` capture radii to the side.
    let mut last = None;
    for (along, off, sticks) in [
        (50.0, 0.5, true),
        (12.0, -0.5, true),
        (45.0, 0.7, true), // Held a little further...
        (45.0, 0.9, false),
        (45.0, 0.7, false), // ...than it takes to catch.
        (45.0, 0.5, true),
    ] {
        let at = u * along + u.perp() * (off * TOL);
        let p = around(&ed, &mut tool, at, last);
        tool.handle(Input::Drag(p), &mut ed);
        last = Some(p);
        assert_eq!(p.along.is_some(), sticks, "{along} {off}");
        let name = if along > 32.0 {
            "Extension"
        } else {
            "Along line"
        };
        assert_eq!(p.line_guide_name(), sticks.then_some(name));
        let now = ed.doc.point(end).unwrap();
        let want = if sticks { u * along } else { at };
        assert!(now.distance(want) < 1e-9, "{along} {off}: {now:?}");
        assert!(!sticks || tool.reached_guide(&ed, &p.guide.unwrap()));
    }
    let before = ed.doc.constraints().count();
    tool.handle(Input::DragEnd(last.unwrap(), Modifiers::default()), &mut ed);
    assert_eq!(ed.doc.constraints().count(), before, "no relation");
}

#[test]
fn a_coordinate_base_gives_way_to_points_and_stops_where_it_meets_things() {
    let (mut ed, mut tool, _) = end_dragged(&[
        (v(60.0, 20.3), v(60.0, 45.0)),
        (v(90.0, -50.0), v(90.0, 80.0)),
    ]);
    // A point near it wins.
    let p = around(&ed, &mut tool, v(60.0, 20.1), None);
    assert_eq!((p.pos(), p.along), (v(60.0, 20.3), None));
    // A curve across it: where the two meet.
    let p = around(&ed, &mut tool, v(89.8, 30.1), None);
    assert!(p.pos().distance(v(90.0, 30.0)) < 1e-9, "{:?}", p.pos());
    assert!(p.at_intersection());
    // A marked point it comes level with.
    let mut p = Pointer::new(v(45.2, 15.1), TOL);
    p.sources[0] = Some(v(-40.0, 15.0));
    crate::guides::decide(&mut p, &tool, &ed, None);
    assert!(p.pos().distance(v(45.0, 15.0)) < 1e-9, "{:?}", p.pos());
    // Alt, the switch, and X and Y have no use for it.
    let mut p = Pointer::new(v(45.0, 15.1), TOL);
    p.keep_direction = false;
    crate::guides::decide(&mut p, &tool, &ed, None);
    assert_eq!(p.along, None);
    tool.key(ToolKey::X, Some(&p), &mut ed);
    let p = around(&ed, &mut tool, v(45.0, 15.1), None);
    assert_eq!(p.along, None);
}

/// Along it, the end stops level with an edge nearby.
#[test]
fn a_coordinate_base_stops_in_line_with_an_object() {
    let (mut ed, mut tool, end) = end_dragged(&[(v(60.0, 18.0), v(70.0, 18.0))]);
    let p = around(&ed, &mut tool, v(54.2, 18.1), None);
    assert!(p.objects[1].is_some() && p.along.is_some());
    tool.handle(Input::Drag(p), &mut ed);
    assert!(ed.doc.point(end).unwrap().distance(v(54.0, 18.0)) < 1e-9);
}

/// A corner keeps to either of its two lines.
#[test]
fn a_corner_keeps_to_either_line() {
    let mut ed = Editor::default();
    let sides = box_of(&mut ed, v(0.0, 0.0), v(40.0, 20.0));
    let Some(EntityKind::Line { b: corner, .. }) = ed.doc.get(sides[1]).map(|e| e.kind) else {
        panic!("not a line")
    };
    let mut tool = SelectTool::default();
    let grab = ptr(&ed, &tool, v(40.0, 20.0));
    tool.handle(Input::DragStart(grab, Modifiers::default()), &mut ed);
    for (to, lands) in [
        (v(55.0, 20.2), v(55.0, 20.0)),
        (v(40.2, 33.0), v(40.0, 33.0)),
        (v(55.0, 33.0), v(55.0, 33.0)),
    ] {
        let p = around(&ed, &mut tool, to, None);
        tool.handle(Input::Drag(p), &mut ed);
        assert!(
            ed.doc.point(corner).unwrap().distance(lands) < 1e-9,
            "{to:?}"
        );
    }
}

/// A line its relations keep level has no direction to lose: its end moves freely, taking the
/// line with it.
#[test]
fn a_level_line_does_not_hold_its_end_back() {
    let (mut ed, ids) = loose_lines(&[(v(0.0, 0.0), v(30.0, 0.0))]);
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Horizontal { line: ids[0] })
        .unwrap();
    ed.commit("Level");
    let mut tool = SelectTool::default();
    let grab = ptr(&ed, &tool, v(30.0, 0.0));
    tool.handle(Input::DragStart(grab, Modifiers::default()), &mut ed);
    let p = around(&ed, &mut tool, v(40.0, 0.2), None);
    assert_eq!((p.along, p.guide), (None, None));
}

// ---- The centroid of what moves ----

/// A right triangle, its sides joined: its centroid is (20, 10), and the middle of its box
/// (30, 15).
fn triangle(ed: &mut Editor) -> Vec<EntityId> {
    ed.doc.begin();
    let corners = [v(0.0, 0.0), v(60.0, 0.0), v(0.0, 30.0)].map(|p| ed.doc.add_point(p));
    let ids = (0..3)
        .map(|i| ed.doc.add_line(corners[i], corners[(i + 1) % 3]).unwrap())
        .collect();
    ed.commit("Triangle");
    ed.sync();
    ids
}

#[test]
fn several_things_have_a_centroid() {
    let mut ed = Editor::default();
    let ids = triangle(&mut ed);
    let near = |at: Option<DVec2>, to: DVec2| at.unwrap().distance(to) < 1e-9;
    assert!(
        near(ed.picked_centre(&ids, None), v(20.0, 10.0)),
        "its area's"
    );
    // An open chain: the middle of its box. One line alone: none but its own middle.
    assert!(near(ed.picked_centre(&ids[..2], None), v(30.0, 15.0)));
    assert_eq!(ed.picked_centre(&ids[..1], None), None);
    assert_eq!(ed.picked_centre(&[], None), None);
}

#[test]
fn a_selection_moves_by_its_centroid_when_that_is_nearest() {
    for (at, base) in [
        (v(21.0, 11.0), v(20.0, 10.0)),
        (v(57.0, 1.0), v(60.0, 0.0)),
        (v(31.0, 2.0), v(30.0, 0.0)),
    ] {
        let mut ed = Editor::default();
        ed.selection = triangle(&mut ed).into_iter().collect();
        let mut tool = SelectTool::default();
        let p = ptr(&ed, &tool, at);
        assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
        assert!(
            tool.grab.as_ref().unwrap().base.distance(base) < 1e-9,
            "{at:?}"
        );
    }
}

/// B, then a click on the centroid: the move, the turn and the scale are based there.
#[test]
fn the_centroid_is_a_base_point_to_pick() {
    let centre = v(20.0, 10.0);
    for key in [ToolKey::G, ToolKey::R, ToolKey::Scale] {
        let mut ed = Editor::default();
        ed.selection = triangle(&mut ed).into_iter().collect();
        let mut tool = SelectTool::default();
        let p = ptr(&ed, &tool, v(59.0, 1.0));
        assert!(tool.key(key, Some(&p), &mut ed), "{key:?}");
        assert_eq!(tool.own_centre(), None, "only while one is picked");
        assert!(tool.key(ToolKey::B, None, &mut ed));
        assert!(tool.own_centre().unwrap().distance(centre) < 1e-9);
        // Out of reach, or with Alt or Center snaps off: not snapped to.
        assert_eq!(ptr(&ed, &tool, centre + v(0.0, 1.5 * TOL)).snap, None);
        let mut free = Pointer::new(centre + v(0.1, 0.0), TOL);
        free.alt = true;
        crate::guides::decide(&mut free, &tool, &ed, None);
        assert_eq!(free.snap, None);
        ed.prefs.snap_kinds = drift_geom::SnapKinds::ALL.with(drift_geom::SnapKind::Center, false);
        assert_eq!(ptr(&ed, &tool, centre + v(0.1, 0.0)).snap, None);
        ed.prefs.snap_kinds = drift_geom::SnapKinds::ALL;

        let p = ptr(&ed, &tool, centre + v(0.2, -0.1));
        assert_eq!(p.snap.unwrap().kind, drift_geom::SnapKind::Center);
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        let base = match key {
            ToolKey::G => tool.grab.as_ref().unwrap().base,
            ToolKey::R => tool.spin.as_ref().unwrap().pivot,
            _ => tool.sizing.as_ref().unwrap().base,
        };
        assert!(base.distance(centre) < 1e-9, "{key:?} {base:?}");
        assert_eq!(tool.own_centre(), None);
    }
}

/// Moved by its centroid, the centroid is what lands on the snap.
#[test]
fn a_centroid_lands_on_what_it_is_dropped_on() {
    let mut ed = Editor::default();
    let ids = triangle(&mut ed);
    base_line(&mut ed, v(200.0, 100.0), v(260.0, 100.0));
    ed.sync();
    ed.selection = ids.iter().copied().collect();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, v(21.0, 11.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    click(&mut ed, &mut tool, v(200.2, 100.1));
    let at = ed.picked_centre(&ids, None).unwrap();
    assert!(at.distance(v(200.0, 100.0)) < 1e-9, "{at:?}");
}

/// Copies of blocks picked together have one too.
#[test]
fn several_block_copies_move_by_their_centroid() {
    let (mut ed, first, second, _, _) = block_edit_fixture();
    ed.selection.clear();
    ed.selected_instances = [first, second].into();
    let centre = ed.picked_centre(&[], [first, second]).unwrap();
    let mut tool = SelectTool::default();
    let p = ptr(&ed, &tool, centre + v(0.1, 0.0));
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    assert_eq!(tool.grab.as_ref().unwrap().base, centre);
}

// ---- #513: a move that goes nowhere is reported, and leaves no undo step ----

/// A held chain (A fixed, A–B level and 10 long, B–C plumb and 5 long) and a free point D
/// off to the side: (editor, C, D).
fn held_chain() -> (Editor, EntityId, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let c = ed.doc.add_point(v(10.0, 5.0));
    let ab = ed.doc.add_line(a, b).unwrap();
    let bc = ed.doc.add_line(b, c).unwrap();
    for relation in [
        Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        },
        Constraint::Horizontal { line: ab },
        Constraint::Vertical { line: bc },
        Constraint::Distance { a, b, value: 10.0 },
        Constraint::Distance {
            a: b,
            b: c,
            value: 5.0,
        },
    ] {
        ed.doc.add_constraint(relation).unwrap();
    }
    let d = ed.doc.add_point(v(30.0, 12.0));
    let e = ed.doc.add_point(v(40.0, 12.0));
    ed.doc.add_line(d, e).unwrap();
    ed.commit("Setup");
    (ed, c, d)
}

/// A mouse drag that ends where it began: `stuck` says what and which way, and the drag
/// leaves no undo step behind.
#[test]
fn a_held_mouse_drag_is_reported_stuck_and_kept_off_the_undo_list() {
    let (mut ed, c, _) = held_chain();
    let depth = ed.history.undo_depth();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(10.0, 5.0));
    drag_to(&mut ed, &mut tool, v(14.0, 5.0));
    drag_to(&mut ed, &mut tool, v(18.0, 5.0));
    let end = ptr(&ed, &tool, v(18.0, 5.0));
    tool.handle(Input::DragEnd(end, Modifiers::default()), &mut ed);
    let stuck = ed.out.stuck.take().expect("reported stuck");
    assert_eq!(stuck.points, vec![c]);
    assert!(stuck.direction.x > 0.0, "{:?}", stuck.direction);
    assert_eq!(ed.history.undo_depth(), depth, "no empty Move step");
    assert_eq!(ed.doc.point(c).unwrap(), v(10.0, 5.0));
}

/// A G move of held geometry, confirmed: reported too (no drag frame is refused: the solve
/// meets the relations with nothing moved), with a notice, and no undo step.
#[test]
fn a_held_g_move_is_reported_stuck_and_kept_off_the_undo_list() {
    let (mut ed, c, _) = held_chain();
    let depth = ed.history.undo_depth();
    ed.selection = [c].into();
    let mut tool = SelectTool::default();
    grab(&mut ed, &mut tool, v(10.0, 5.0));
    hover(&mut ed, &mut tool, v(18.0, 5.0));
    click(&mut ed, &mut tool, v(18.0, 5.0));
    assert!(!tool.is_modal());
    let stuck = ed.out.stuck.take().expect("reported stuck");
    assert_eq!(stuck.points, vec![c]);
    assert!(ed.out.notice.take().is_some());
    assert_eq!(ed.history.undo_depth(), depth);
}

/// A free point dragged is a move, not stuck; a held point dropped onto another point joins
/// it (an edit of its own), and isn't reported stuck either.
#[test]
fn a_move_that_moves_or_joins_is_not_stuck() {
    let (mut ed, _, d) = held_chain();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(30.0, 12.0));
    drag_to(&mut ed, &mut tool, v(33.0, 14.0));
    let end = ptr(&ed, &tool, v(33.0, 14.0));
    tool.handle(Input::DragEnd(end, Modifiers::default()), &mut ed);
    assert!(ed.out.stuck.is_none());
    assert_ne!(ed.doc.point(d).unwrap(), v(30.0, 12.0));
    // C onto D: the join is made.
    let depth = ed.history.undo_depth();
    let at = ed.doc.point(d).unwrap();
    let mut tool = SelectTool::default();
    drag_from(&mut ed, &mut tool, v(10.0, 5.0));
    drag_to(&mut ed, &mut tool, (v(10.0, 5.0) + at) / 2.0);
    drag_to(&mut ed, &mut tool, at);
    let end = ptr(&ed, &tool, at);
    tool.handle(Input::DragEnd(end, Modifiers::default()), &mut ed);
    assert!(ed.out.stuck.is_none(), "a join isn't stuck");
    assert_eq!(ed.history.undo_depth(), depth + 1, "the join is one step");
}

/// #513: a linked offset's piece is made from its source, never moved by itself: asked why it
/// won't move, the answer says so (not "too large to explain").
#[test]
fn a_linked_offset_piece_is_answered_as_generated() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Setup");
    ed.offset(line, 2.0, v(5.0, 5.0)).unwrap();
    let generated = ed.doc.generated_entities();
    let piece = ed
        .doc
        .iter()
        .find(|(id, e)| generated.contains(id) && !e.kind.is_point())
        .map(|(id, _)| id)
        .expect("an offset piece");
    let points: Vec<EntityId> = ed.doc.defining_points([piece]).into_iter().collect();
    for direction in [None, Some(v(1.0, 0.0))] {
        assert_eq!(
            drift_solver::why_held(&ed.doc, ed.lowering().as_deref(), &points, direction),
            drift_solver::Hold::Generated
        );
    }
    // A line of one's own drawn from the piece's end isn't made from anything: its free end
    // moves, so it can.
    let corner = points[0];
    ed.doc.begin();
    let far = ed.doc.add_point(v(-10.0, 20.0));
    let own = ed.doc.add_line(corner, far).unwrap();
    ed.commit("Own line");
    let own_points: Vec<EntityId> = ed.doc.defining_points([own]).into_iter().collect();
    assert_eq!(
        drift_solver::why_held(
            &ed.doc,
            ed.lowering().as_deref(),
            &own_points,
            Some(v(1.0, 0.0))
        ),
        drift_solver::Hold::Free
    );
}

/// A corner at (0, 0) with a line 40 to the right, a drawn point 30 up, and the tool in Angle
/// mode.
fn angle_mode() -> (Editor, DimensionTool, [EntityId; 3]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [at, a, b] = [v(0.0, 0.0), v(40.0, 0.0), v(0.0, 30.0)].map(|p| ed.doc.add_point(p));
    ed.doc.add_line(at, a).unwrap();
    ed.commit("Points");
    ed.prefs.dim_mode = crate::editor::DimMode::Angle;
    (ed, DimensionTool::default(), [at, a, b])
}

/// The issue's: three picks and a click, on either side, give the angle there, and its value is
/// asked for.
#[test]
fn three_picks_place_the_angle_the_click_is_in() {
    for (to, degrees, turned) in [
        (v(20.0, 20.0), 90.0, false),
        (v(-20.0, 5.0), 270.0, true),
        (v(20.0, -20.0), 270.0, true),
    ] {
        let (mut ed, mut dim, [at, a, b]) = angle_mode();
        let mut said = Vec::new();
        for p in [v(0.0, 0.0), v(40.0, 0.0), v(0.0, 30.0)] {
            hover(&mut ed, &mut dim, p);
            said.push(dim.hint());
            assert!(!dim.editor_preview(&ed).is_empty() || p == v(0.0, 0.0));
            click(&mut ed, &mut dim, p);
        }
        hover(&mut ed, &mut dim, to);
        said.push(dim.hint());
        assert_eq!(
            said,
            [
                "Click the angle's corner point",
                "Click a point on the first side",
                "Click a point on the second side",
                "Click inside or outside the angle to place it",
            ]
        );
        // What is shown is what is placed.
        let mut p = Pointer::new(to, 1.0);
        p.raw = to;
        let (shown, _) = dim.pending_dimension(&ed, Some(&p)).unwrap();
        click(&mut ed, &mut dim, to);
        let (id, c) = ed.doc.constraints().next().map(|(id, c)| (id, *c)).unwrap();
        let (a, b) = if turned { (b, a) } else { (a, b) };
        let want = Constraint::PointAngle { at, a, b, degrees };
        assert!((c.value().unwrap() - degrees).abs() < 1e-9);
        assert_eq!((c.with_value(degrees), shown), (want, c));
        assert_eq!(ed.out.pending_edit, Some(id));
        assert!(
            !dim.is_busy() && dim.hint().contains("corner"),
            "the mode stays"
        );
        assert!(!ed.doc.is_driven(id));
        ed.undo();
        assert_eq!(ed.doc.constraints().count(), 0, "one step");
    }
}

#[test]
fn angle_mode_takes_a_lines_nearer_end_and_says_what_it_cannot_take() {
    let (mut ed, mut dim, [at, a, _]) = angle_mode();
    // On the line, near its start: its start.
    click(&mut ed, &mut dim, v(8.0, 0.0));
    assert_eq!(dim.about, [at]);
    // Its middle isn't a point, and the corner no side; the corner taken stays.
    for (to, why) in [(v(20.0, 0.0), "middle"), (v(0.0, 0.0), "at the corner")] {
        ed.out.notice = None;
        click(&mut ed, &mut dim, to);
        assert!(
            ed.out.notice.as_ref().unwrap().contains(why),
            "{:?}",
            ed.out.notice
        );
        assert_eq!(dim.about, [at]);
    }
    // Nothing there: nothing said.
    ed.out.notice = None;
    click(&mut ed, &mut dim, v(200.0, 200.0));
    assert_eq!((dim.about.len(), &ed.out.notice), (1, &None));
    click(&mut ed, &mut dim, v(33.0, 0.0));
    assert_eq!(dim.about, [at, a]);
    // Esc lets them go and keeps the tool; so does another mode.
    assert!(dim.cancel(&mut ed));
    assert!(!dim.is_busy() && ed.highlight.is_empty());
    assert!(!dim.cancel(&mut ed));
    click(&mut ed, &mut dim, v(0.0, 0.0));
    ed.prefs.dim_mode = crate::editor::DimMode::Single;
    hover(&mut ed, &mut dim, v(60.0, 60.0));
    assert!(
        !dim.is_busy() && dim.editor_preview(&ed).is_empty(),
        "as it is seen, not clicked"
    );
    click(&mut ed, &mut dim, v(40.0, 0.0));
    assert!(dim.about.is_empty() && dim.first.is_some());
    // And the other way.
    ed.prefs.dim_mode = crate::editor::DimMode::Angle;
    hover(&mut ed, &mut dim, v(60.0, 60.0));
    assert!(!dim.is_busy() && dim.base.is_none());
    click(&mut ed, &mut dim, v(40.0, 0.0));
    assert!(dim.first.is_none() && dim.about == [a]);
}

#[test]
fn angle_mode_refuses_points_something_makes() {
    use drift_core::{Block, BlockItem, Instance, Justify, Path, Wall};
    let (mut ed, mut dim, [at, ..]) = angle_mode();
    ed.doc.begin();
    let [p, q] = [v(200.0, 0.0), v(300.0, 0.0)].map(|p| ed.doc.add_point(p));
    let curves = vec![ed.doc.add_line(p, q).unwrap()];
    let path = ed
        .doc
        .add_path(Path {
            curves,
            closed: false,
        })
        .unwrap();
    let mut wall = Wall::new(path, 10.0, ed.doc.current_layer());
    wall.justify = Justify::Centre;
    ed.doc.add_wall(wall).unwrap();
    let block = ed.doc.add_block(Block {
        name: "Bar".into(),
        items: vec![BlockItem {
            hidden: false,
            under: false,
            shape: Shape::Line {
                a: v(0.0, 0.0),
                b: v(40.0, 0.0),
            },
            style: drift_core::LineKind::Solid,
            appearance: Default::default(),
        }],
        ..Default::default()
    });
    ed.doc
        .add_instance(Instance::new(block, v(0.0, 200.0)))
        .unwrap();
    ed.commit("Wall and copy");
    click(&mut ed, &mut dim, v(0.0, 0.0));
    for (to, whose) in [
        (
            v(200.0, 5.0),
            "a wall's points: use Single and click two faces",
        ),
        (
            v(200.0, 0.0),
            "a wall's points: use Single and click two faces",
        ),
        (v(40.0, 200.0), "a block copy's points: use Single"),
    ] {
        ed.out.notice = None;
        click(&mut ed, &mut dim, to);
        let said = ed.out.notice.clone().unwrap();
        assert!(said.contains(whose), "{said}");
        assert_eq!(dim.about, [at]);
    }
    // A line drawn from the wall's end has a point of its own there: that one can be had.
    ed.doc.begin();
    let own = ed.doc.add_point(v(200.0, 0.0));
    let up = ed.doc.add_point(v(200.0, 90.0));
    ed.doc.add_line(own, up).unwrap();
    ed.commit("Line");
    click(&mut ed, &mut dim, v(200.0, 0.0));
    assert_eq!(dim.about, [at, own], "{:?}", ed.out.notice);
    dim.cancel(&mut ed);
    // Nor however else one is added: refused, not made and dropped.
    let points = [at, p, q];
    let [at, a, b] = points;
    let c = Constraint::PointAngle {
        at,
        a,
        b,
        degrees: 0.0,
    };
    let steps = ed.history.undo_depth();
    for made in [ed.add_dimension(c, None), ed.add_driven_dimension(c, None)] {
        let why = made.unwrap_err().to_string();
        assert!(why.contains("a wall's points"), "{why}");
    }
    assert_eq!(
        (ed.history.undo_depth(), ed.doc.constraints().count()),
        (steps, 0)
    );
}

#[test]
fn three_points_picked_offer_the_angle_about_the_last() {
    let (mut ed, _, [at, a, b]) = angle_mode();
    ed.selection = [at, a, b].into();
    ed.set_active(Some(at));
    let offered = |ed: &Editor| ed.dimension_options();
    let [one] = &offered(&ed)[..] else {
        panic!("{:?}", offered(&ed))
    };
    assert_eq!(one.label, "Angle");
    assert!((one.constraints[0].value().unwrap() - 90.0).abs() < 1e-9);
    assert_eq!(one.constraints[0].entities().next(), Some(at));
    ed.set_active(None);
    assert!(offered(&ed).is_empty(), "about none in particular");
}

/// A dimension that a turn by quarters takes off comes back as the same one (#950): with its
/// variable, its note, where its label and extension lines are and how it looks, and one that
/// only measures still only measures. The variable goes on driving it.
#[test]
fn quarter_turns_keep_what_dimensions_say() {
    for degrees in [90.0, 180.0, 270.0, -90.0, 360.0 - 90.0 * 5.0] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(v(10.0, 5.0)),
            ed.doc.add_point(v(40.0, 17.0)),
        );
        ed.doc.add_line(a, b).unwrap();
        let wide = Constraint::HorizontalDistance { a, b, value: 30.0 };
        let tall = Constraint::VerticalDistance { a, b, value: 12.0 };
        let [width, height, measures] =
            [wide, tall, wide].map(|c| ed.doc.add_constraint(c).unwrap());
        ed.doc.set_driven(measures, true).unwrap();
        ed.doc.set_placement(width, v(2.0, -6.0)).unwrap();
        ed.doc.set_placement(measures, v(0.0, 12.0)).unwrap();
        let note = drift_core::DimNote {
            suffix: "TYP".into(),
            ..Default::default()
        };
        ed.doc.set_dim_note(height, Some(note.clone()));
        ed.doc.set_extension_start(height, 1, Some(2.5)).unwrap();
        let spot = drift_core::LabelSpot {
            at: v(3.0, 4.0),
            leader: true,
        };
        ed.doc.set_label_spot(measures, Some(spot)).unwrap();
        let mark = drift_core::AnnotationRef::Dimension(height);
        let shown = drift_core::Shown {
            canvas: true,
            sheets: false,
        };
        ed.doc.set_shown(mark, shown);
        assert!(ed.commit("Draw"));
        ed.sync();
        let w = ed
            .add_variable("w", "10 mm", drift_core::Kind::Length)
            .unwrap();
        ed.set_dimension_text(width, "w * 3").unwrap();
        ed.select_all();

        let mut tool = SelectTool::default();
        let start = ptr(&ed, &tool, v(90.0, 5.0));
        assert!(tool.key(ToolKey::R, Some(&start), &mut ed));
        tool.set_typed([Some(degrees), None]);
        tool.commit_typed(&start, &mut ed);

        let turn = drift_core::blocks::exact_rotor(degrees);
        let swapped = turn.x == 0.0;
        assert_eq!(ed.doc.constraints().count(), 3, "{degrees}");
        for (id, level) in [(width, true), (height, false), (measures, true)] {
            let c = ed.doc.constraint(id).expect("the same dimension");
            let is_level = matches!(c, Constraint::HorizontalDistance { .. });
            assert_eq!(is_level, level != swapped, "{degrees}: {c:?}");
            assert_eq!(ed.doc.is_driven(id), id == measures, "{degrees}");
        }
        assert_eq!(ed.doc.expression(width), Some("w * 3"), "{degrees}");
        assert_eq!(ed.doc.expression(height), None);
        assert_eq!(ed.doc.dim_note(height), Some(&note), "{degrees}");
        assert_eq!(ed.doc.extension_starts(height), [None, Some(2.5)]);
        assert_eq!(ed.doc.label_spot(measures), Some(spot), "{degrees}");
        assert_eq!(ed.doc.shown(mark), shown, "{degrees}");
        for (id, was) in [(width, v(2.0, -6.0)), (measures, v(0.0, 12.0))] {
            let label = ed.doc.placement(id).unwrap();
            assert!(
                label.distance(turn.rotate(was)) < 1e-9,
                "{degrees}: {label}"
            );
        }
        ed.set_variable(w, "12 mm").unwrap();
        let across = (ed.doc.point(b).unwrap() - ed.doc.point(a).unwrap()).abs();
        let (along, other) = if swapped {
            (across.y, across.x)
        } else {
            (across.x, across.y)
        };
        assert!((along - 36.0).abs() < 1e-7, "{degrees}: {across}");
        assert!((other - 12.0).abs() < 1e-7, "{degrees}: {across}");
        let read = ed.doc.constraint(measures).unwrap().value().unwrap();
        assert!((read - 36.0).abs() < 1e-7, "{degrees}: {read}");
    }
}

/// A dimension bent by a hair, but by more than the solver holds a size to, leaves its variable
/// too, at any size: on it still, every change to any variable was refused, and the drawing
/// moved when next opened (Opus's review of #975).
#[test]
fn a_quarter_turn_that_bends_a_hair_leaves_the_variable() {
    for size in [10.0, 10_000.0] {
        for hair in [5e-7, 5e-8, 5e-9] {
            let tall = size * (1.0 + hair);
            let mut ed = Editor::default();
            ed.doc.begin();
            let [a, b, c, d] = [
                v(0.0, 0.0),
                v(size, tall),
                v(-size, 0.0),
                v(3.0 * size, tall),
            ]
            .map(|at| ed.doc.add_point(at));
            let line = ed.doc.add_line(a, b).unwrap();
            let wide = |a, b, value| Constraint::HorizontalDistance { a, b, value };
            let dim = Constraint::VerticalDistance { a, b, value: tall };
            let [_, _, dim] = [wide(c, a, size), wide(b, d, 2.0 * size), dim]
                .map(|c| ed.doc.add_constraint(c).unwrap());
            for point in [c, d] {
                let at = ed.doc.point(point).unwrap();
                let fix = Constraint::Fix { point, at };
                ed.doc.add_constraint(fix).unwrap();
            }
            assert!(ed.commit("Draw"));
            ed.sync();
            let length = drift_core::Kind::Length;
            ed.add_variable("w", &format!("{tall} mm"), length).unwrap();
            let z = ed.add_variable("z", "1 mm", length).unwrap();
            ed.set_dimension_text(dim, "w").unwrap();
            ed.selection = [line].into();

            let mut tool = SelectTool::default();
            let start = ptr(&ed, &tool, v(9.0 * size, 0.5 * size));
            assert!(tool.key(ToolKey::R, Some(&start), &mut ed));
            tool.set_typed([Some(90.0), None]);
            tool.commit_typed(&start, &mut ed);

            let said = ed.out.info.take().unwrap_or_default();
            let told = format!("{size} {hair}: {said}");
            assert!(ed.set_variable(z, "2 mm").is_ok(), "{told}");
            assert_eq!(ed.doc.expression(dim), None, "{told}");
            assert!(said.contains("variable"), "{told}");
            let turned = [a, b].map(|p| ed.doc.point(p).unwrap());
            let again = Editor::new(ed.doc.clone());
            assert!(again.analysis().conflicts.is_empty(), "{told}");
            assert_eq!([a, b].map(|p| again.doc.point(p).unwrap()), turned);
        }
    }
}

/// Where a turn bends a shape, only the dimensions that came out another size leave their
/// variables (Fable's review of #978): the level and plumb relations put back on it aren't met
/// yet, which says nothing of a side that is as long as it was.
#[test]
fn a_quarter_turn_that_bends_one_side_leaves_the_others_on_their_variables() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let at = [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0), v(0.0, 20.0)];
    let p = at.map(|at| ed.doc.add_point(at));
    let sides: Vec<EntityId> = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    for (k, &line) in sides.iter().enumerate() {
        let level = Constraint::Horizontal { line };
        let plumb = Constraint::Vertical { line };
        ed.doc
            .add_constraint(if k % 2 == 0 { level } else { plumb })
            .unwrap();
    }
    let wide = Constraint::HorizontalDistance {
        a: p[0],
        b: p[1],
        value: 30.0,
    };
    let tall = Constraint::VerticalDistance {
        a: p[1],
        b: p[2],
        value: 20.0,
    };
    let dims = [wide, tall].map(|c| ed.doc.add_constraint(c).unwrap());
    let far = v(50.0, 50.0);
    let loose = ed.doc.add_point(far);
    ed.doc.add_line(p[2], loose).unwrap();
    let arm = Constraint::Distance {
        a: p[2],
        b: loose,
        value: far.distance(at[2]),
    };
    for c in [
        arm,
        Constraint::Fix {
            point: loose,
            at: far,
        },
    ] {
        ed.doc.add_constraint(c).unwrap();
    }
    assert!(ed.commit("Draw"));
    ed.sync();
    let length = drift_core::Kind::Length;
    for (name, dim) in ["w", "u"].into_iter().zip(dims) {
        let size = ed.doc.constraint(dim).unwrap().value().unwrap();
        ed.add_variable(name, &format!("{size} mm"), length)
            .unwrap();
        ed.set_dimension_text(dim, name).unwrap();
    }
    let ends = ed.doc.defining_points(sides.iter().copied());
    ed.doc.begin();
    let (ok, removed) = ed.rotate_geometry(&sides, &ends, v(5.0, 40.0), 90.0);
    assert!(ok);
    let across = |ed: &Editor, a, b| (ed.doc.point(b).unwrap() - ed.doc.point(a).unwrap()).abs();
    let came_out = [across(&ed, p[0], p[1]).y, across(&ed, p[1], p[2]).x];
    ed.restore_after_rotation(&removed, 90.0);
    let bent = [30.0, 20.0].map(f64::from);
    let bent = [0, 1].map(|k| (came_out[k] - bent[k]).abs() > 1e-6);
    assert!(
        bent.contains(&true) && bent.contains(&false),
        "{came_out:?}"
    );
    for (k, dim) in dims.into_iter().enumerate() {
        assert_eq!(
            ed.doc.expression(dim).is_none(),
            bent[k],
            "{k}: {came_out:?}"
        );
    }
    let said = ed.out.info.take().unwrap_or_default();
    assert!(said.contains("1 dimension(s) no longer go by"), "{said}");
}

/// A wall turned by quarters keeps its shape where another ends on it, with its length a hair off
/// its variable's: finding out whether it can have that length bent it (Opus's review of #978).
#[test]
fn a_quarter_turn_leaves_a_wall_that_another_ends_on_its_shape() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let mut wall = |at: &[DVec2]| {
        let points: Vec<EntityId> = at.iter().map(|at| ed.doc.add_point(*at)).collect();
        let curves: Vec<EntityId> = points
            .windows(2)
            .map(|p| ed.doc.add_line(p[0], p[1]).unwrap())
            .collect();
        for &line in &curves {
            ed.doc.set_style(line, drift_core::LineKind::Construction);
        }
        let path = drift_core::Path {
            curves: curves.clone(),
            closed: false,
        };
        let path = ed.doc.add_path(path).unwrap();
        let wall = drift_core::Wall::new(path, 100.0, drift_core::LayerId::DEFAULT);
        (ed.doc.add_wall(wall).unwrap(), points, curves)
    };
    let (host, p, run) = wall(&[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let (branch, _, _) = wall(&[v(2000.0, 0.0), v(2000.0, -2000.0)]);
    assert!(ed.commit("Walls"));
    assert!(ed.join_walls(&[host, branch]));
    let tee = ed.doc.wall(branch).unwrap().ends[0].tee;
    assert_eq!(tee.map(|t| t.0), Some(host));
    let wide = Constraint::HorizontalDistance {
        a: p[0],
        b: p[1],
        value: 4000.0,
    };
    ed.add_constraints("Relate", &[wide]).unwrap();
    let dim = ed.doc.constraints().map(|(id, _)| id).last().unwrap();
    let length = drift_core::Kind::Length;
    let w = ed.add_variable("w", "4000 mm", length).unwrap();
    ed.set_dimension_text(dim, "w").unwrap();

    ed.doc.begin();
    ed.doc.set_point(p[1], v(4_000.000_005, 0.0)).unwrap();
    let ends = ed.doc.defining_points(run.iter().copied());
    let (ok, removed) = ed.rotate_geometry(&run, &ends, DVec2::ZERO, 90.0);
    assert!(ok);
    ed.restore_after_rotation(&removed, 90.0);
    assert!(ed.commit("Rotate"), "{:?}", ed.out.notice);
    let at = [0, 1, 2].map(|k| ed.doc.point(p[k]).unwrap());
    let (first, second) = (at[1] - at[0], at[2] - at[1]);
    assert!(first.distance(v(0.0, 4000.0)) < 1e-3, "{at:?}");
    assert!(second.distance(v(-3000.0, 0.0)) < 1e-3, "{at:?}");
    assert_eq!(ed.doc.expression(dim), Some("w"));
    assert!(ed.analysis().conflicts.is_empty());
    assert!(ed.set_variable(w, "4100 mm").is_ok());
}

/// Random drawings turned by quarters. One turned whole keeps every dimension on its variable:
/// a size a few of the solver's bars off is where a solve landed, not bent. However one is
/// turned, a variable that could be changed still can.
#[test]
fn random_quarter_turns_keep_variables_that_can_change() {
    let mut seed = 11u64;
    let mut random = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let length = drift_core::Kind::Length;
    let on_variables = |ed: &Editor| {
        let ids = ed.doc.constraints().map(|(id, _)| id);
        ids.filter(|id| ed.doc.expression(*id).is_some()).count()
    };
    let mut kept = 0;
    for case in 0..300 {
        let size = 10f64.powf(random() * 4.0);
        let from = v(random(), random()) * [0.0, 1e3, 1e8][case % 3];
        let mut ed = Editor::default();
        ed.prefs.auto_relations = false;
        ed.doc.begin();
        let n = 2 + (random() * 5.0) as usize;
        let points: Vec<EntityId> = (0..n)
            .map(|_| ed.doc.add_point(from + v(random(), random()) * size))
            .collect();
        let lines: Vec<EntityId> = points
            .windows(2)
            .map(|p| ed.doc.add_line(p[0], p[1]).unwrap())
            .collect();
        assert!(ed.commit("Draw"));
        ed.sync();
        for name in ["w", "u"] {
            let value = format!("{:.6} mm", size * (0.1 + random()));
            ed.add_variable(name, &value, length).unwrap();
        }
        let free = ed.add_variable("z", "1 mm", length).unwrap();
        for _ in 0..7 {
            let [a, b] = [0; 2].map(|_| points[(random() * n as f64) as usize]);
            let across = (ed.doc.point(b).unwrap() - ed.doc.point(a).unwrap()).abs();
            let (value, which) = (random(), (random() * 6.0) as usize);
            let c = match which {
                0 | 1 => Constraint::HorizontalDistance {
                    a,
                    b,
                    value: across.x,
                },
                2 | 3 => Constraint::VerticalDistance {
                    a,
                    b,
                    value: across.y,
                },
                4 => Constraint::Distance {
                    a,
                    b,
                    value: across.length(),
                },
                _ => Constraint::Fix {
                    point: a,
                    at: ed.doc.point(a).unwrap(),
                },
            };
            let before: BTreeSet<_> = ed.doc.constraints().map(|(id, _)| id).collect();
            if a == b || ed.add_constraints("Relate", &[c]).is_err() || !c.is_dimension() {
                continue;
            }
            let added = ed.doc.constraints().map(|(id, _)| id);
            let added: Vec<_> = added.filter(|id| !before.contains(id)).collect();
            for id in added {
                // (Refused where it can't have that size: then it stays as drawn.)
                let _ = ed.set_dimension_text(id, if value < 0.5 { "w" } else { "u" });
            }
        }
        let had = on_variables(&ed);
        if had == 0 || ed.set_variable(free, "3 mm").is_err() {
            continue;
        }
        let whole = random() < 0.7;
        let turned = if whole { &lines[..] } else { &lines[..1] };
        let ends = ed.doc.defining_points(turned.iter().copied());
        let degrees = [90.0, 180.0, 270.0][(random() * 3.0) as usize];
        ed.doc.begin();
        let (ok, removed) = ed.rotate_geometry(turned, &ends, from, degrees);
        if ok {
            ed.restore_after_rotation(&removed, degrees);
        }
        if !ok || !ed.commit("Rotate") {
            assert!(!whole, "{case}: refused");
            continue;
        }
        if whole {
            assert_eq!(on_variables(&ed), had, "{case}: {:?}", ed.out.info);
            kept += 1;
        }
        assert!(ed.set_variable(free, "2 mm").is_ok(), "{case}, {whole}");
    }
    assert!(kept > 80, "{kept}");
}

/// A dimension that only measures holds nothing, so a turn by quarters always keeps it: with an
/// end that is locked and stays where it was, and measuring nothing across once turned.
#[test]
fn quarter_turns_keep_every_dimension_that_measures() {
    for degrees in [90.0, 180.0, 270.0] {
        for (to, locked) in [(v(40.0, 17.0), true), (v(40.0, 5.0), false)] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let [a, b, far] =
                [v(10.0, 5.0), v(40.0, 17.0), v(10.0, -30.0)].map(|at| ed.doc.add_point(at));
            let line = ed.doc.add_line(a, b).unwrap();
            let wide = Constraint::HorizontalDistance { a, b, value: 30.0 };
            let tall = Constraint::VerticalDistance { a, b, value: 12.0 };
            let dims = [wide, tall].map(|c| ed.doc.add_constraint(c).unwrap());
            for dim in dims {
                ed.doc.set_driven(dim, true).unwrap();
            }
            if locked {
                let held = ed.doc.add_line(a, far).unwrap();
                let layer = ed.doc.add_layer(drift_core::Layer {
                    locked: true,
                    ..drift_core::Layer::new("Locked")
                });
                ed.doc.set_entity_layer(held, layer).unwrap();
            }
            ed.doc.set_point(b, to).unwrap();
            assert!(ed.commit("Draw"));
            ed.sync();
            ed.selection = [line].into();

            let mut tool = SelectTool::default();
            let start = ptr(&ed, &tool, v(90.0, 5.0));
            assert!(tool.key(ToolKey::R, Some(&start), &mut ed));
            tool.set_typed([Some(degrees), None]);
            tool.commit_typed(&start, &mut ed);

            let told = format!("{degrees}, locked {locked}: {:?}", ed.out.info);
            assert_ne!(ed.doc.point(b).unwrap(), to, "{told}");
            for dim in dims {
                assert!(ed.doc.constraint(dim).is_some(), "{told}");
                assert!(ed.doc.is_driven(dim), "{told}");
            }
            assert_eq!(ed.out.info, None, "{told}");
        }
    }
}

/// Where something else holds what is turned, a turn by quarters may bend it: a dimension that
/// comes out another size than its variable leaves it, and says so. (On it still, the drawing
/// would move when next opened, and refuse every change to a variable.)
#[test]
fn a_quarter_turn_that_bends_leaves_the_variable() {
    for between in [false, true] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let mut p = |x, y| ed.doc.add_point(v(x, y));
        let (a, b) = (p(0.0, 0.0), p(10.0, if between { 6.0 } else { 0.0 }));
        let (c, d) = if between {
            (p(-50.0, 0.0), p(50.0, 6.0))
        } else {
            (p(-50.0, 0.0), p(50.0, 0.0))
        };
        let line = ed.doc.add_line(a, b).unwrap();
        let mut add = |c| ed.doc.add_constraint(c).unwrap();
        let dim = if between {
            add(Constraint::HorizontalDistance {
                a: c,
                b: a,
                value: 50.0,
            });
            add(Constraint::HorizontalDistance {
                a: b,
                b: d,
                value: 40.0,
            });
            add(Constraint::VerticalDistance { a, b, value: 6.0 })
        } else {
            add(Constraint::HorizontalDistance { a, b, value: 10.0 })
        };
        for point in [c, d] {
            let at = ed.doc.point(point).unwrap();
            ed.doc
                .add_constraint(Constraint::Fix { point, at })
                .unwrap();
        }
        if !between {
            let rail = ed.doc.add_line(c, d).unwrap();
            let on = Constraint::PointOnCurve {
                point: b,
                curve: rail,
            };
            ed.doc.add_constraint(on).unwrap();
        }
        assert!(ed.commit("Draw"));
        ed.sync();
        let size = if between { "6 mm" } else { "10 mm" };
        let w = ed
            .add_variable("w", size, drift_core::Kind::Length)
            .unwrap();
        ed.set_dimension_text(dim, "w").unwrap();
        ed.selection = [line].into();

        let mut tool = SelectTool::default();
        let start = ptr(&ed, &tool, v(90.0, 5.0));
        assert!(tool.key(ToolKey::R, Some(&start), &mut ed));
        tool.set_typed([Some(90.0), None]);
        tool.commit_typed(&start, &mut ed);

        let value = ed.doc.constraint(dim).and_then(Constraint::value).unwrap();
        assert!(
            (value - if between { 6.0 } else { 10.0 }).abs() > 1.0,
            "{value}"
        );
        assert_eq!(ed.doc.expression(dim), None, "{between}");
        let said = ed.out.info.take().unwrap_or_default();
        assert!(said.contains("variable"), "{between}: {said}");
        // Nothing moves when it is opened again, and variables can be changed.
        let turned = [a, b].map(|p| ed.doc.point(p).unwrap());
        let again = Editor::new(ed.doc.clone());
        for (p, was) in [a, b].into_iter().zip(turned) {
            assert!(
                again.doc.point(p).unwrap().distance(was) < 1e-6,
                "{between}"
            );
        }
        assert!(
            ed.add_variable("z", "1 mm", drift_core::Kind::Length)
                .is_ok()
        );
        assert!(ed.set_variable(w, "7 mm").is_ok(), "{between}");
    }
}

/// Shift-clicking texts one after another picks them all: on empty canvas, and where each
/// stands on a filled shape (lettering on a sign).
#[test]
fn shift_clicking_texts_adds_each_to_the_pick() {
    for filled in [false, true] {
        let mut ed = Editor::default();
        let mut texts = Vec::new();
        for k in 0..4 {
            let x = f64::from(k) * 300.0;
            if filled {
                let mut rect = RectangleTool::default();
                click(&mut ed, &mut rect, v(x, 0.0));
                click(&mut ed, &mut rect, v(x + 250.0, 60.0));
                ed.add_fill_at(v(x + 125.0, 5.0)).expect("a fill");
            }
            let mut t = drift_core::SketchText::new("MADE WITH LOVE", v(x + 125.0, 20.0), 20.0);
            t.align = drift_core::TextAlign::Center;
            texts.push(ed.add_text(t));
        }
        ed.selected_texts.clear();
        ed.selection.clear();
        let mut tool = SelectTool::default();
        click(&mut ed, &mut tool, v(125.0, 30.0));
        assert_eq!(ed.selected_texts.len(), 1, "filled: {filled}");
        for k in 1..4 {
            shift_click(&mut ed, &mut tool, v(f64::from(k) * 300.0 + 125.0, 30.0));
        }
        let picked: Vec<_> = ed.selected_texts.iter().copied().collect();
        assert_eq!(picked, texts, "filled: {filled}");
    }
}
