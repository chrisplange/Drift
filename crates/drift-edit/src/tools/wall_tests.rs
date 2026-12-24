//! The Wall tool: drawing runs, joining walls (L, T), closing rings, arcs and
//! bends, the keys, and undo per segment (docs/walls-design.md §9.3).

use drift_core::{EntityKind, FillKind, Justify, LineKind, Owner, WallId};
use drift_geom::SnapOptions;

use super::*;

const TOL: f64 = 0.5;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn ptr(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.snap = ed.index.snap(
        at,
        SnapOptions {
            tolerance: TOL,
            grid: None,
            from: None,
        },
        |_| false,
    );
    p
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0;
    ed.show_centrelines = true;
    ed
}

/// Draw a run through `pts` and finish it.
fn run(ed: &mut Editor, pts: &[DVec2]) {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        click(ed, tool.as_mut(), *at);
    }
    tool.handle(Input::Finish, ed);
}

fn poche_area(ed: &mut Editor) -> f64 {
    let shapes = ed.fill_shapes();
    shapes.values().map(|s| s.region.area).sum()
}

fn faces(ed: &Editor) -> usize {
    ed.doc
        .iter()
        .filter(|(id, e)| {
            !e.kind.is_point() && matches!(ed.wall_owners().get(*id), Some(Owner::Wall(_)))
        })
        .count()
}

#[test]
fn an_l_wall_is_one_poche_and_undoes_per_segment() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0)]);
    assert_eq!(ed.doc.walls().count(), 1);
    // Two faces of two segments, and a cap at each end: one cluster, one loop.
    assert_eq!(faces(&ed), 6);
    assert_eq!(ed.doc.fills().count(), 1);
    assert!((poche_area(&mut ed) - 150.0 * 10.0).abs() < 1e-6);
    // The centreline is construction, and nothing went through the solver.
    let w = ed.doc.walls().next().unwrap().1.clone();
    for c in &ed.doc.path(w.centre).unwrap().curves {
        assert_eq!(ed.doc.get(*c).unwrap().style, LineKind::Construction);
    }
    assert_eq!(ed.doc.constraint_count(), 0);
    // One undo per segment.
    ed.undo();
    assert_eq!(faces(&ed), 4);
    assert!((poche_area(&mut ed) - 1000.0).abs() < 1e-6);
    ed.undo();
    assert_eq!(ed.doc.walls().count(), 0);
    assert_eq!(ed.doc.len(), 0);
}

#[test]
fn back_on_the_start_closes_a_ring() {
    let mut ed = editor();
    let mut tool = ToolKind::Wall.create();
    for at in [
        v(0.0, 0.0),
        v(100.0, 0.0),
        v(100.0, 60.0),
        v(0.0, 60.0),
        v(0.0, 0.0),
    ] {
        click(&mut ed, tool.as_mut(), at);
    }
    assert!(!tool.is_busy(), "closing finishes the run");
    let w = ed.doc.walls().next().unwrap().1.clone();
    assert!(ed.doc.path(w.centre).unwrap().closed);
    assert_eq!(faces(&ed), 8, "no caps");
    assert!((poche_area(&mut ed) - (110.0 * 70.0 - 90.0 * 50.0)).abs() < 1e-6);
}

#[test]
fn a_wall_started_on_another_makes_a_t_keeping_the_hosts_ids() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    let host = ed.doc.walls().next().unwrap().0;
    let before = ed.doc.wall(host).unwrap().made.clone();
    // From the host's upper face, up.
    run(&mut ed, &[v(100.0, 5.0), v(100.0, 80.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    let branch = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|w| *w != host)
        .unwrap();
    assert_eq!(ed.doc.wall(branch).unwrap().ends[0].tee, Some((host, 0)));
    let now = &ed.doc.wall(host).unwrap().made;
    for (k, id) in &before.curves {
        assert_eq!(now.curves.get(k), Some(id), "the host kept {k:?}");
    }
    assert_eq!(ed.doc.fills().count(), 1, "one poché for the T");
    assert!((poche_area(&mut ed) - (2000.0 + 75.0 * 10.0)).abs() < 1e-6);
    // Moving the host drags the branch's end along.
    let host_curve = ed.wall_curves(host)[0];
    ed.doc.begin();
    ed.doc.translate([host_curve], v(0.0, -20.0));
    ed.commit("Move");
    assert!((poche_area(&mut ed) - (2000.0 + 95.0 * 10.0)).abs() < 1e-6);
}

#[test]
fn a_wall_ending_on_anothers_end_shares_its_point() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    run(&mut ed, &[v(100.0, 0.0), v(100.0, 100.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    assert_eq!(ed.doc.fills().count(), 1, "an L of two walls is one poché");
    assert!((poche_area(&mut ed) - (2000.0)).abs() < 1e-6);
}

/// The centreline points of each wall, in wall order.
fn centre_points(ed: &Editor) -> Vec<Vec<EntityId>> {
    ed.doc
        .walls()
        .map(|(_, w)| drift_geom::walls::regen::centreline(&ed.doc, w).unwrap().1)
        .collect()
}

/// #428: a wall ending on the end of a wall on another layer doesn't take its point (they
/// still join by where they are); on the same layer it does.
#[test]
fn a_wall_ending_on_another_layers_wall_keeps_its_own_point() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    run(&mut ed, &[v(100.0, 0.0), v(100.0, 100.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    let pts = centre_points(&ed);
    assert!(
        pts[0].iter().all(|p| !pts[1].contains(p)),
        "no shared corner: {pts:?}"
    );
    let corner = |i: usize| {
        pts[i]
            .iter()
            .any(|p| ed.doc.point(*p).unwrap().distance(v(100.0, 0.0)) < 1e-6)
    };
    assert!(corner(0) && corner(1), "both still end at the corner");
}

/// #428: with automatic relations, walls meeting at a corner across layers are held there
/// by a Coincident relation: the pochés meet as before, and moving one wall takes the
/// corner along.
#[test]
fn walls_across_layers_are_held_at_their_corner_with_relations() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    run(&mut ed, &[v(100.0, 0.0), v(100.0, 100.0)]);
    let pts = centre_points(&ed);
    assert!(
        pts[0].iter().all(|p| !pts[1].contains(p)),
        "no shared corner"
    );
    // (A poché per layer, as walls on two layers always had, meeting cleanly.)
    assert_eq!(ed.doc.fills().count(), 2);
    assert!((poche_area(&mut ed) - 2000.0).abs() < 1e-6);
    let held = ed.doc.constraints().any(|(_, c)| {
        matches!(*c, drift_core::Constraint::Coincident { a, b }
            if (pts[0].contains(&a) && pts[1].contains(&b))
                || (pts[0].contains(&b) && pts[1].contains(&a)))
    });
    assert!(held, "held by a Coincident relation");
    // Move the first wall down: the second wall's end comes along.
    let w0 = ed.doc.walls().next().unwrap().0;
    let curves = ed.wall_curves(w0);
    // (Dragged whole, as the Select tool moves it.)
    let dragged: Vec<Param> = ed
        .doc
        .defining_points(curves.iter().copied())
        .iter()
        .copied()
        .flat_map(Param::point)
        .collect();
    ed.doc.begin();
    assert!(ed.drag(&curves, v(0.0, -20.0), &dragged));
    ed.commit("Move");
    let pts = centre_points(&ed);
    let at = |p: &EntityId| ed.doc.point(*p).unwrap();
    assert!(
        pts[1]
            .iter()
            .any(|p| at(p).distance(v(100.0, -20.0)) < 1e-6),
        "the corner stays closed: {:?}",
        pts[1].iter().map(at).collect::<Vec<_>>()
    );
    assert_eq!(ed.doc.fills().count(), 2);
    // (The second wall is 20 longer now.)
    assert!(
        (poche_area(&mut ed) - 2200.0).abs() < 1e-6,
        "the corner stays clean"
    );
}

/// #428: a corner hold across layers taken off stays off: a later edit there doesn't put it
/// back.
#[test]
fn a_corner_hold_taken_off_stays_off() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    run(&mut ed, &[v(100.0, 0.0), v(100.0, 100.0)]);
    let hold = |ed: &Editor| {
        ed.doc
            .constraints()
            .find(|(_, c)| matches!(c, drift_core::Constraint::Coincident { .. }))
            .map(|(id, _)| id)
    };
    let id = hold(&ed).expect("held");
    ed.remove_constraint(id);
    assert!(hold(&ed).is_none());
    // Nudge the second wall's corner end a little: still joined there by where it is.
    let pts = centre_points(&ed);
    let end = *pts[1]
        .iter()
        .find(|p| ed.doc.point(**p).unwrap().distance(v(100.0, 0.0)) < 1e-6)
        .unwrap();
    ed.doc.begin();
    assert!(ed.drag(&[end], v(0.0, 1.0), &[]));
    ed.commit("Drag");
    assert!(hold(&ed).is_none(), "not put back");
}

#[test]
fn a_wall_ending_on_a_line_only_lands_there() {
    let mut ed = editor();
    ed.doc.begin();
    let a = ed.doc.add_point(v(-100.0, 50.0));
    let b = ed.doc.add_point(v(100.0, 50.0));
    let grid = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    run(&mut ed, &[v(0.0, 0.0), v(0.0, 50.0)]);
    let w = ed.doc.walls().next().unwrap().1.clone();
    // It is where it was clicked, tied to nothing (#313): the line moves away alone.
    assert_eq!(w.ends[1], drift_core::WallEnd::default());
    assert_eq!(ed.doc.constraints_on(grid).count(), 0);
    assert!((poche_area(&mut ed) - 500.0).abs() < 1e-6);
    ed.doc.begin();
    assert!(ed.drag(&[a, b], v(0.0, 30.0), &[]));
    ed.commit("Drag");
    assert!((poche_area(&mut ed) - 500.0).abs() < 1e-6);
}

#[test]
fn arcs_and_bends() {
    // W again: an arc through a third point.
    let mut ed = editor();
    ed.prefs.wall_arc = true;
    let mut tool = ToolKind::Wall.create();
    for at in [v(50.0, 0.0), v(-50.0, 0.0), v(0.0, 50.0)] {
        click(&mut ed, tool.as_mut(), at);
    }
    tool.handle(Input::Finish, &mut ed);
    let half_ring = std::f64::consts::PI * (55.0f64.powi(2) - 45.0f64.powi(2)) / 2.0;
    assert!((poche_area(&mut ed) - half_ring).abs() < 1e-6);
    // A click-drag bends the next segment: arriving at (100, 0) going down.
    let mut ed = editor();
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    let p = ptr(&ed, v(100.0, 0.0));
    tool.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(ptr(&ed, v(100.0, -30.0))), &mut ed);
    tool.handle(
        Input::DragEnd(ptr(&ed, v(100.0, -30.0)), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Finish, &mut ed);
    let arcs = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Arc { .. }))
        .count();
    assert_eq!(arcs, 3, "the centreline and both faces are arcs");
}

#[test]
fn keys_flip_switch_and_take_back() {
    let mut ed = editor();
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    click(&mut ed, tool.as_mut(), v(100.0, 0.0));
    click(&mut ed, tool.as_mut(), v(100.0, 50.0));
    let w = ed.doc.walls().next().unwrap().0;
    // Space flips the run (in its last undo step).
    ed.prefs.wall_justify = Justify::Left;
    tool.key(ToolKey::Space, None, &mut ed);
    assert_eq!(ed.doc.wall(w).unwrap().justify, Justify::Right);
    // W again: arcs; L: straight again.
    tool.key(ToolKey::Again, None, &mut ed);
    assert!(ed.prefs.wall_arc);
    tool.key(ToolKey::LineNext, None, &mut ed);
    assert!(!ed.prefs.wall_arc);
    // Backspace: the last segment goes.
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(ed.wall_curves(w).len(), 1);
    assert!(tool.is_busy());
    click(&mut ed, tool.as_mut(), v(100.0, -50.0));
    assert_eq!(ed.wall_curves(w).len(), 2);
    tool.handle(Input::Finish, &mut ed);
}

#[test]
fn picking_a_face_or_the_poche_picks_the_segment() {
    let mut ed = editor();
    ed.show_centrelines = false;
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0)]);
    let w = ed.doc.walls().next().unwrap().0;
    let curves: std::collections::BTreeSet<EntityId> = [ed.wall_curves(w)[0]].into();
    let mut select = SelectTool::default();
    // On the outer face.
    click(&mut ed, &mut select, v(50.0, -5.0));
    assert_eq!(ed.selection, curves);
    assert_eq!(ed.selected_walls().into_iter().collect::<Vec<_>>(), vec![w]);
    ed.selection.clear();
    // Inside the poché.
    click(&mut ed, &mut select, v(50.0, 1.0));
    assert_eq!(ed.selection, curves);
    // On a face, just inside the poché: the face and the poché pick the same segment, so a
    // click again there picks it again, and says nothing (PAPERCUTS 2026-11-11).
    ed.out.info = None;
    for _ in 0..2 {
        click(&mut ed, &mut select, v(50.0, -4.8));
        assert_eq!(ed.selection, curves);
        assert_eq!(ed.out.info.take(), None);
    }
    // Trim on a face is refused.
    let face = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .curves
        .values()
        .next()
        .copied()
        .unwrap();
    assert!(!ed.guard_owned(&[face], crate::walls::Op::Cut));
    assert!(
        ed.out
            .notice
            .as_deref()
            .unwrap_or("")
            .contains("follow the wall")
    );
}

#[test]
fn explode_leaves_plain_geometry() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0)]);
    let w = ed.doc.walls().next().unwrap().0;
    assert!(ed.explode_walls(&[w]));
    assert_eq!(ed.doc.walls().count(), 0);
    let lines = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .count();
    assert_eq!(lines, 6, "faces and caps, no centreline");
    assert_eq!(
        ed.doc.fills().count(),
        1,
        "the poché stays, as a shape's fill"
    );
    assert!(matches!(
        ed.doc.fills().next().unwrap().1.kind,
        FillKind::Solid
    ));
}

#[test]
fn walls_from_curves_and_thickness() {
    let mut ed = editor();
    ed.doc.begin();
    let p: Vec<EntityId> = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0)]
        .iter()
        .map(|q| ed.doc.add_point(*q))
        .collect();
    let l1 = ed.doc.add_line(p[0], p[1]).unwrap();
    let l2 = ed.doc.add_line(p[1], p[2]).unwrap();
    ed.commit("Lines");
    let made = ed.walls_from_curves(&[l1, l2]).unwrap();
    assert_eq!(made.len(), 1);
    assert!((poche_area(&mut ed) - 2000.0).abs() < 1e-6);
    ed.set_wall_thickness(&made, "20").unwrap();
    assert!((poche_area(&mut ed) - 4000.0).abs() < 1e-6);
    // A thickness from a variable follows it.
    ed.add_variable("t", "30", drift_core::Kind::Length)
        .unwrap();
    ed.set_wall_thickness(&made, "t").unwrap();
    assert!((poche_area(&mut ed) - 6000.0).abs() < 1e-6);
    let t = ed.doc.variable_named("t").unwrap();
    ed.set_variable(t, "5").unwrap();
    assert!((poche_area(&mut ed) - 1000.0).abs() < 1e-6);
    // Not again: they are walls now.
    assert!(ed.walls_from_curves(&[l1]).is_err());
}

#[test]
fn deleting_a_wall_takes_what_it_made() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0)]);
    let w = ed.doc.walls().next().unwrap().0;
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.delete_selection();
    assert_eq!(ed.doc.walls().count(), 0);
    assert_eq!(ed.doc.len(), 0);
    assert_eq!(ed.doc.fills().count(), 0);
    ed.undo();
    assert_eq!(ed.doc.walls().count(), 1);
    assert_eq!(faces(&ed), 6);
}

/// Outlines and holes of the walls as they are now.
fn loops(ed: &Editor) -> (usize, usize) {
    let (inputs, _) = drift_geom::walls::regen::wall_inputs(&ed.doc);
    let g = drift_geom::walls::generate(&inputs, drift_geom::walls::regen::snap(&ed.doc));
    let outers = g.loops.iter().filter(|l| l.key.hole == 0).count();
    (outers, g.loops.len() - outers)
}

#[test]
fn a_click_in_the_starts_corner_closes_the_room() {
    let mut ed = editor();
    let mut tool = ToolKind::Wall.create();
    // The last click lands inside the first wall, a little along from its start.
    for at in [
        v(0.0, 0.0),
        v(100.0, 0.0),
        v(100.0, -60.0),
        v(8.0, -60.0),
        v(8.0, 1.0),
    ] {
        click(&mut ed, tool.as_mut(), at);
    }
    assert!(!tool.is_busy(), "joining finishes the run");
    assert_eq!(ed.doc.walls().count(), 1);
    assert_eq!(loops(&ed), (1, 1), "a ring: no stub, no notch");
    // The end went on the first wall's centreline where it was clicked: the wall stays square.
    let w = ed.doc.walls().next().unwrap().1.clone();
    let end = *ed
        .doc
        .defining_points(ed.doc.path(w.centre).unwrap().curves.clone())
        .iter()
        .find(|p| ed.doc.point(**p).unwrap().distance(v(8.0, 0.0)) < 1e-9)
        .expect("an end at (8, 0)");
    assert!(ed.doc.contains(end));
    // A ring round 92 × 60 (the first wall's stub before x = 8 taken back): outside
    // 102 × 70 less inside 82 × 50.
    assert!((poche_area(&mut ed) - (102.0 * 70.0 - 82.0 * 50.0)).abs() < 1e-6);
}

#[test]
fn a_click_next_to_the_start_outside_the_wall_closes_too() {
    let mut ed = editor();
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(100.0, 0.0),
            v(100.0, 60.0),
            v(0.0, 60.0),
            v(-3.0, -2.0),
        ],
    );
    assert_eq!(loops(&ed), (1, 1));
}

#[test]
fn a_run_can_tee_into_itself() {
    let mut ed = editor();
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(0.0, 100.0),
            v(50.0, 100.0),
            v(50.0, 50.0),
            v(1.0, 50.0),
        ],
    );
    assert_eq!(ed.doc.walls().count(), 1);
    assert_eq!(loops(&ed), (1, 1), "a P: one outline round a hole");
}

#[test]
fn join_walls_makes_an_l_or_a_t() {
    let mut ed = editor();
    // Two walls whose ends stop short of each other.
    run(&mut ed, &[v(0.0, 0.0), v(80.0, 0.0)]);
    run(&mut ed, &[v(100.0, 20.0), v(100.0, 100.0)]);
    assert_eq!(loops(&ed), (2, 0));
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    assert!(ed.join_walls(&walls));
    assert_eq!(loops(&ed), (1, 0), "an L");
    assert!((poche_area(&mut ed) - (100.0 + 100.0) * 10.0).abs() < 1e-6);
    // They share the corner now: moving it moves both.
    assert_eq!(ed.doc.walls().count(), 2);
    assert!(ed.history.undo(&mut ed.doc));
    ed.sync();
    assert_eq!(loops(&ed), (2, 0), "one undo step");

    // A wall pointing at another's middle runs on to it.
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    run(&mut ed, &[v(100.0, 100.0), v(100.0, 30.0)]);
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    assert!(ed.join_walls(&walls));
    assert_eq!(loops(&ed), (1, 0), "a T");
    let branch = ed.doc.wall(walls[1]).unwrap();
    assert_eq!(branch.ends[1].tee, Some((walls[0], 0)));
    assert!((poche_area(&mut ed) - (2000.0 + 95.0 * 10.0)).abs() < 1e-6);
}

#[test]
fn unjoin_caps_the_ends_and_join_puts_them_back() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    run(&mut ed, &[v(100.0, 0.0), v(100.0, 100.0)]);
    assert_eq!(loops(&ed), (1, 0));
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    assert!(ed.unjoin_walls(&walls));
    assert_eq!(loops(&ed), (2, 0), "capped, overlapping");
    assert!(!ed.unjoin_walls(&walls), "nothing joins now");
    assert!(ed.join_walls(&walls));
    assert_eq!(loops(&ed), (1, 0));
}

#[test]
fn dragging_an_end_into_a_wall_joins_it_as_it_goes() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    run(&mut ed, &[v(100.0, 100.0), v(100.0, 40.0)]);
    assert_eq!(loops(&ed), (2, 0));
    let branch = ed.doc.walls().map(|(id, _)| id).nth(1).unwrap();
    let w = ed.doc.wall(branch).unwrap().clone();
    let end = *ed
        .doc
        .defining_points(ed.doc.path(w.centre).unwrap().curves.clone())
        .iter()
        .find(|p| ed.doc.point(**p).unwrap() == v(100.0, 40.0))
        .unwrap();
    ed.doc.begin();
    assert!(ed.drag(&[end], v(0.0, -20.0), &[]));
    assert_eq!(loops(&ed), (2, 0), "not there yet");
    assert!(ed.drag(&[end], v(0.0, -17.0), &[]));
    assert_eq!(loops(&ed), (1, 0), "inside the wall: a T, while dragging");
    ed.commit("Drag");
    assert_eq!(loops(&ed), (1, 0));
    assert_eq!(
        ed.doc.wall(branch).unwrap().ends[1].tee.map(|t| t.0),
        Some(ed.doc.walls().next().unwrap().0)
    );
    // Dragged back out, it lets go.
    ed.doc.begin();
    assert!(ed.drag(&[end], v(0.0, 40.0), &[]));
    ed.commit("Drag");
    assert_eq!(loops(&ed), (2, 0));
}

#[test]
fn the_preview_shows_the_join_before_the_click() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(100.0, 100.0));
    // Hovering inside the wall, below its centreline: the faces stop on its upper face.
    let p = ptr(&ed, v(100.0, -2.0));
    tool.handle(Input::Hover(p), &mut ed);
    let lowest = tool
        .editor_preview(&ed)
        .iter()
        .filter(|i| i.emphasis == Emphasis::Preview && i.kind != LineKind::Construction)
        .filter_map(|i| match i.shape {
            Shape::Line { a, b } => Some(a.y.min(b.y)),
            _ => None,
        })
        .fold(f64::INFINITY, f64::min);
    assert!((lowest - 5.0).abs() < 1e-9, "the faces end at y = {lowest}");
}

/// What the walls made, to compare two drawings: walls, face lines (curves the walls own),
/// curves nobody owns, fills, and the poché's area.
fn wall_summary(ed: &mut Editor) -> (usize, usize, usize, usize, i64) {
    let owners = ed.wall_owners();
    let curves: Vec<EntityId> = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    let faces = curves.iter().filter(|id| owners.by_wall(**id)).count();
    let loose = curves
        .iter()
        .filter(|id| owners.get(**id).is_none())
        .count();
    let area = poche_area(ed);
    (
        ed.doc.walls().count(),
        faces,
        loose,
        ed.doc.fills().count(),
        area.round() as i64,
    )
}

/// One Trim drag through `pts`.
fn trim_drag(ed: &mut Editor, pts: &[DVec2]) {
    let mut tool = ToolKind::Trim.create();
    let m = Modifiers::default();
    tool.handle(Input::DragStart(Pointer::new(pts[0], TOL), m), ed);
    for at in &pts[1..] {
        tool.handle(Input::Drag(Pointer::new(*at, TOL)), ed);
    }
    let end = Pointer::new(*pts.last().unwrap(), TOL);
    tool.handle(Input::DragEnd(end, m), ed);
}

/// #338: a Trim drag across two opposite walls of a closed room trims the walls whole. Their
/// centrelines are cut (nothing else crosses them, so each crossed segment goes, corner to
/// corner) and the faces, poché and outline follow: what is left is what drawing the two
/// remaining walls from scratch makes, with no fill-less wall and no face lines left behind.
#[test]
fn a_trim_drag_across_walls_trims_them_whole() {
    let mut ed = editor();
    ed.show_centrelines = false;
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(100.0, 0.0),
            v(100.0, 60.0),
            v(0.0, 60.0),
            v(0.0, 0.0),
        ],
    );
    assert_eq!(ed.doc.walls().count(), 1);
    // Across the left wall and the right wall, in a few moves.
    trim_drag(
        &mut ed,
        &[
            v(-30.0, 30.0),
            v(-10.0, 31.0),
            v(20.0, 30.0),
            v(60.0, 30.0),
            v(130.0, 29.0),
        ],
    );
    let got = wall_summary(&mut ed);

    // The same two walls, drawn from scratch.
    let mut fresh = editor();
    run(&mut fresh, &[v(0.0, 0.0), v(100.0, 0.0)]);
    run(&mut fresh, &[v(100.0, 60.0), v(0.0, 60.0)]);
    let want = wall_summary(&mut fresh);
    assert_eq!(want, (2, 8, 0, 2, 2 * 100 * 10));
    assert_eq!(
        got, want,
        "(walls, face lines, loose curves, fills, poché area)"
    );
    // And a full rebuild of what is left changes nothing.
    let before = ed.doc.len();
    drift_geom::walls::regenerate(&mut ed.doc);
    assert_eq!(ed.doc.len(), before);
    assert_eq!(wall_summary(&mut ed), want);
    // One undo step puts the room back.
    ed.undo();
    assert_eq!(ed.doc.walls().count(), 1);
    assert_eq!(faces(&ed), 8);
}

/// A click-trim on the centreline of a closed room's side (with centrelines shown) opens the
/// room there: the wall is the U that is left, as drawn from scratch.
#[test]
fn a_trim_click_on_a_rooms_centreline_opens_the_room() {
    let mut ed = editor();
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(100.0, 0.0),
            v(100.0, 60.0),
            v(0.0, 60.0),
            v(0.0, 0.0),
        ],
    );
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(100.0, 30.0));
    let got = wall_summary(&mut ed);
    // The U, drawn from scratch.
    let mut u = editor();
    run(
        &mut u,
        &[v(100.0, 60.0), v(0.0, 60.0), v(0.0, 0.0), v(100.0, 0.0)],
    );
    assert_eq!(
        got,
        wall_summary(&mut u),
        "(walls, face lines, loose curves, fills, poché area)"
    );
    assert_eq!(got.0, 1);
}

/// A click on a wall's face with the Trim tool trims its centreline (#589): here up to a
/// line across it, where the wall then ends. The faces, which the line crosses too,
/// play no part.
#[test]
fn a_trim_click_on_a_wall_face_trims_the_centreline() {
    let mut ed = editor();
    ed.show_centrelines = false;
    run(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let w = ed.doc.walls().next().unwrap().0;
    let across = ed.doc.add_point(v(50.0, -30.0));
    let to = ed.doc.add_point(v(50.0, 30.0));
    ed.doc.add_line(across, to).unwrap();
    ed.sync();
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(80.0, -5.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(run_points(&ed, w), vec![v(0.0, 0.0), v(50.0, 0.0)]);
    assert_eq!(wall_summary(&mut ed).0, 1);
    assert_rebuilt(&mut ed);
}

/// A Trim drag across walls passes over their faces (#589): it trims the centrelines it
/// crosses, and says nothing of faces it couldn't trim.
#[test]
fn a_trim_drag_skips_wall_faces() {
    let mut ed = editor();
    ed.show_centrelines = false;
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(100.0, 0.0),
            v(100.0, 60.0),
            v(0.0, 60.0),
            v(0.0, 0.0),
        ],
    );
    trim_drag(&mut ed, &[v(-30.0, 30.0), v(130.0, 30.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    let said = format!("{:?} {:?}", ed.out.notice, ed.out.info);
    assert!(!said.contains("trimmed:"), "{said}");
    assert!(!said.contains("Wall faces"), "{said}");
    assert_rebuilt(&mut ed);
}

/// A run's centreline points, start to end, as regeneration walks it.
fn run_points(ed: &Editor, w: WallId) -> Vec<DVec2> {
    let wall = ed.doc.wall(w).unwrap();
    let (_, points, _) = drift_geom::walls::regen::centreline(&ed.doc, wall).unwrap();
    points.iter().map(|p| ed.doc.point(*p).unwrap()).collect()
}

/// The wall whose run starts at `at`.
fn wall_starting_at(ed: &Editor, at: DVec2) -> WallId {
    ed.doc
        .walls()
        .map(|(id, _)| id)
        .find(|w| run_points(ed, *w)[0].distance(at) < 1e-6)
        .unwrap_or_else(|| panic!("a run starting at {at:?}"))
}

/// What is left is what the walls make again: a full rebuild changes nothing.
fn assert_rebuilt(ed: &mut Editor) {
    let before = (ed.doc.len(), wall_summary(ed));
    drift_geom::walls::regenerate(&mut ed.doc);
    assert_eq!((ed.doc.len(), wall_summary(ed)), before);
}

/// #338 review: a run cut in two by deleting a middle segment. The end teeing into a host
/// goes with the piece that ends there; the first piece keeps no end it no longer has.
#[test]
fn a_run_cut_in_two_keeps_each_end_with_its_piece() {
    let mut ed = editor();
    run(&mut ed, &[v(300.0, -50.0), v(300.0, 200.0)]);
    let host = ed.doc.walls().next().unwrap().0;
    run(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(295.0, 100.0)],
    );
    let w = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|w| *w != host)
        .unwrap();
    assert_eq!(ed.doc.wall(w).unwrap().ends[1].tee.map(|t| t.0), Some(host));
    let end = *run_points(&ed, w).last().unwrap();
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(100.0, 50.0));
    assert_eq!(ed.doc.walls().count(), 3);
    let first = wall_starting_at(&ed, v(0.0, 0.0));
    assert_eq!(run_points(&ed, first), vec![v(0.0, 0.0), v(100.0, 0.0)]);
    let ends = &ed.doc.wall(first).unwrap().ends;
    assert_eq!(ends[1].tee, None, "the tee went with the other piece");
    let second = wall_starting_at(&ed, v(100.0, 100.0));
    assert_eq!(run_points(&ed, second), vec![v(100.0, 100.0), end]);
    assert_eq!(
        ed.doc.wall(second).unwrap().ends[1].tee.map(|t| t.0),
        Some(host)
    );
    assert_eq!(ed.doc.wall(second).unwrap().ends[0].tee, None);
    assert_rebuilt(&mut ed);
}

/// #338 review: a branch teeing into the piece a cut leaves on the far side stays where it
/// is, teeing into that piece's wall now.
#[test]
fn a_branch_follows_its_host_segment_to_the_new_piece() {
    let mut ed = editor();
    run(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(300.0, 100.0)],
    );
    let w = ed.doc.walls().next().unwrap().0;
    run(&mut ed, &[v(200.0, 105.0), v(200.0, 200.0)]);
    let branch = ed.doc.walls().map(|(id, _)| id).find(|b| *b != w).unwrap();
    assert_eq!(
        ed.doc.wall(branch).unwrap().ends[0].tee.map(|t| t.0),
        Some(w)
    );
    let before = run_points(&ed, branch);
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(100.0, 50.0));
    assert_eq!(run_points(&ed, branch), before, "the branch didn't move");
    let second = wall_starting_at(&ed, v(100.0, 100.0));
    assert_eq!(ed.doc.wall(branch).unwrap().ends[0].tee, Some((second, 0)));
    assert_rebuilt(&mut ed);
    // A branch whose host segment is deleted lets go where it is.
    let mut ed = editor();
    run(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(300.0, 100.0)],
    );
    let w = ed.doc.walls().next().unwrap().0;
    run(&mut ed, &[v(105.0, 50.0), v(200.0, 50.0)]);
    let branch = ed.doc.walls().map(|(id, _)| id).find(|b| *b != w).unwrap();
    assert_eq!(
        ed.doc.wall(branch).unwrap().ends[0].tee.map(|t| t.0),
        Some(w)
    );
    let before = run_points(&ed, branch);
    let middle = ed.wall_curves(w)[1];
    ed.doc.begin();
    ed.doc.delete([middle]);
    ed.commit("Delete");
    assert_eq!(ed.doc.walls().count(), 3);
    assert_eq!(run_points(&ed, branch), before, "the branch didn't move");
    assert_eq!(ed.doc.wall(branch).unwrap().ends[0].tee, None);
    assert_rebuilt(&mut ed);
}

/// The highest point of the walls' faces.
fn top_of_faces(ed: &Editor) -> f64 {
    let owners = ed.wall_owners();
    ed.doc
        .iter()
        .filter(|(id, e)| !e.kind.is_point() && owners.by_wall(*id))
        .filter_map(|(id, _)| ed.doc.shape(id))
        .map(|s| s.bounds().max.y)
        .fold(f64::MIN, f64::max)
}

/// #338 review: a run whose first curve runs backwards (end to start) keeps its direction,
/// so a Left-justified wall stays on its side.
#[test]
fn a_run_starting_backwards_keeps_its_direction() {
    // From curves: the first line is drawn (100, 0) to (0, 0), but the run starts at (0, 50).
    let mut ed = editor();
    ed.prefs.wall_justify = Justify::Left;
    ed.doc.begin();
    let p: Vec<EntityId> = [v(100.0, 0.0), v(0.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)]
        .iter()
        .map(|q| ed.doc.add_point(*q))
        .collect();
    let l1 = ed.doc.add_line(p[0], p[1]).unwrap();
    let l2 = ed.doc.add_line(p[0], p[2]).unwrap();
    let l3 = ed.doc.add_line(p[2], p[3]).unwrap();
    ed.commit("Lines");
    let w = ed.walls_from_curves(&[l1, l2, l3]).unwrap()[0];
    let points = run_points(&ed, w);
    assert_eq!(points[0], v(0.0, 50.0));
    // Left justified going (0, 50) → (100, 50): the wall is inside the U, below its top.
    assert!((top_of_faces(&ed) - 50.0).abs() < 1e-9);
    ed.set_wall_thickness(&[w], "20").unwrap();
    assert_eq!(run_points(&ed, w), points);
    assert!((top_of_faces(&ed) - 50.0).abs() < 1e-9);

    // The Wall tool: a clockwise arc (stored end to start), then a line.
    let mut ed = editor();
    ed.prefs.wall_justify = Justify::Left;
    ed.prefs.wall_arc = true;
    let mut tool = ToolKind::Wall.create();
    for at in [v(-50.0, 0.0), v(50.0, 0.0), v(0.0, 50.0)] {
        click(&mut ed, tool.as_mut(), at);
    }
    tool.key(ToolKey::LineNext, None, &mut ed);
    click(&mut ed, tool.as_mut(), v(50.0, -100.0));
    tool.handle(Input::Finish, &mut ed);
    let w = ed.doc.walls().next().unwrap().0;
    assert_eq!(run_points(&ed, w)[0], v(-50.0, 0.0));
    // Left justified along a clockwise arc: the wall is inside it.
    assert!((top_of_faces(&ed) - 50.0).abs() < 1e-9);
}

/// #338 re-review (R7): trimming away the end segment of a run that tees into a wall at each
/// end leaves the rest where it was: its new start is free, its far end keeps its tee.
#[test]
fn a_run_losing_its_end_segment_lets_that_tee_go() {
    let mut ed = editor();
    run(&mut ed, &[v(-50.0, -50.0), v(-50.0, 200.0)]);
    run(&mut ed, &[v(300.0, -50.0), v(300.0, 200.0)]);
    let hosts: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    run(
        &mut ed,
        &[
            v(-45.0, 0.0),
            v(100.0, 0.0),
            v(100.0, 100.0),
            v(295.0, 100.0),
        ],
    );
    let w = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|w| !hosts.contains(w))
        .unwrap();
    let ends = ed.doc.wall(w).unwrap().ends.clone();
    assert!(ends[0].tee.is_some() && ends[1].tee.is_some());
    let far = *run_points(&ed, w).last().unwrap();
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(30.0, 0.0));
    assert_eq!(
        run_points(&ed, w),
        vec![v(100.0, 0.0), v(100.0, 100.0), far]
    );
    let now = &ed.doc.wall(w).unwrap().ends;
    assert_eq!(now[0].tee, None, "the start's tee went with its segment");
    assert_eq!(now[1].tee.map(|t| t.0), ends[1].tee.map(|t| t.0));
    assert_rebuilt(&mut ed);
}

/// #338 re-review (R5): a trim that only shortens a run starting on a clockwise arc keeps the
/// run's direction, so a Left-justified wall stays on its side.
#[test]
fn shortening_a_run_starting_backwards_keeps_its_direction() {
    let mut ed = editor();
    ed.prefs.wall_justify = Justify::Left;
    ed.prefs.wall_arc = true;
    let mut tool = ToolKind::Wall.create();
    for at in [v(-50.0, 0.0), v(50.0, 0.0), v(0.0, 50.0)] {
        click(&mut ed, tool.as_mut(), at);
    }
    tool.key(ToolKey::LineNext, None, &mut ed);
    click(&mut ed, tool.as_mut(), v(50.0, -100.0));
    tool.handle(Input::Finish, &mut ed);
    let w = ed.doc.walls().next().unwrap().0;
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, -60.0));
    let b = ed.doc.add_point(v(100.0, -60.0));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let top = top_of_faces(&ed);
    let mut tool = ToolKind::Trim.create();
    click(&mut ed, tool.as_mut(), v(50.0, -80.0));
    let points = run_points(&ed, w);
    assert_eq!(points[0], v(-50.0, 0.0));
    assert!(points.last().unwrap().distance(v(50.0, -60.0)) < 1e-6);
    assert!(
        (top_of_faces(&ed) - top).abs() < 1e-9,
        "the faces kept their side"
    );
    assert_rebuilt(&mut ed);
}

#[test]
fn wall_geometry_is_never_overlapping() {
    let mut ed = editor();
    // Two walls side by side, their faces on one line, and one doubling back on itself.
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0), v(200.0, 100.0)]);
    run(&mut ed, &[v(0.0, 10.0), v(150.0, 10.0)]);
    run(&mut ed, &[v(0.0, 300.0), v(200.0, 300.0), v(100.0, 300.0)]);
    // A plain line along a wall's centreline.
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(200.0, 0.0));
    let _ = ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Line"));
    ed.sync();
    assert!(ed.overlapping().is_empty(), "{:?}", ed.overlapping());
    *ed.overlap_cache.borrow_mut() = None;
    assert!(ed.overlapping().is_empty(), "fresh: {:?}", ed.overlapping());
    // Plain lines on top of each other still are.
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let d = ed.doc.add_point(v(200.0, 0.0));
    let twin = ed.doc.add_line(c, d).unwrap();
    assert!(ed.commit("Line"));
    ed.sync();
    assert_eq!(*ed.overlapping(), vec![twin]);
}

/// Walls taking curves in or letting them go (Make walls, Explode, their undo) change who
/// owns them but not the curves: the overlaps found after each edit are still what a fresh
/// look finds.
#[test]
fn overlaps_follow_walls_taking_and_letting_go_of_curves() {
    let mut ed = editor();
    let line = |ed: &mut Editor, a: DVec2, b: DVec2| {
        let (p, q) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(p, q).unwrap()
    };
    // Enough plain lines, apart, that an edit's few changes are looked at alone.
    ed.doc.begin();
    for k in 0..200 {
        let y = 1000.0 + 20.0 * f64::from(k);
        line(&mut ed, v(0.0, y), v(50.0, y));
    }
    // Two construction lines on top of each other.
    let a = line(&mut ed, v(0.0, -500.0), v(300.0, -500.0));
    let b = line(&mut ed, v(0.0, -500.0), v(300.0, -500.0));
    ed.doc.set_style(a, LineKind::Construction);
    ed.doc.set_style(b, LineKind::Construction);
    assert!(ed.commit("Lines"));
    // A run doubling back on itself.
    run(&mut ed, &[v(0.0, 300.0), v(200.0, 300.0), v(100.0, 300.0)]);
    let check = |ed: &mut Editor, step: &str| -> Vec<EntityId> {
        ed.sync();
        let kept = ed.overlapping().to_vec();
        *ed.overlap_cache.borrow_mut() = None;
        let fresh = ed.overlapping().to_vec();
        assert_eq!(kept, fresh, "{step}");
        kept
    };
    assert_eq!(check(&mut ed, "lines and a wall"), vec![b]);
    // Make walls on the upper construction line: it is the wall's now.
    ed.walls_from_curves(&[b]).unwrap();
    assert!(check(&mut ed, "made a wall").is_empty());
    assert!(ed.undo());
    assert_eq!(check(&mut ed, "undone"), vec![b]);
    assert!(ed.redo());
    assert!(check(&mut ed, "redone").is_empty());
    // Exploding every wall leaves its faces as plain lines, the doubled ones on top.
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    assert!(ed.explode_walls(&walls));
    assert!(!check(&mut ed, "exploded").is_empty());
    assert!(ed.undo());
    assert!(check(&mut ed, "explode undone").is_empty());
}

/// Every wall's run points, in wall order.
fn all_run_points(ed: &Editor) -> Vec<Vec<DVec2>> {
    ed.doc.walls().map(|(w, _)| run_points(ed, w)).collect()
}

fn assert_points(got: &[DVec2], want: &[DVec2]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(g.distance(*w) < 1e-6, "{got:?} vs {want:?}");
    }
}

/// A solving edit that changes nothing (relation `c` set to itself) moves no wall: nothing
/// was left unmet, pins included (which `drift_solver::unmet` can't see).
fn assert_next_solve_moves_nothing(ed: &mut Editor, c: drift_core::ConstraintId) {
    let before = all_run_points(ed);
    let same = *ed.doc.constraint(c).unwrap();
    ed.doc.begin();
    let _ = ed.doc.set_constraint(c, same);
    ed.commit("Same");
    let after = all_run_points(ed);
    for (a, b) in after.iter().zip(&before) {
        assert_points(a, b);
    }
}

/// The centreline point ids of wall `w`, start to end.
fn run_ids(ed: &Editor, w: WallId) -> Vec<EntityId> {
    drift_geom::walls::regen::centreline(&ed.doc, ed.doc.wall(w).unwrap())
        .unwrap()
        .1
}

fn add(ed: &mut Editor, c: drift_core::Constraint) -> drift_core::ConstraintId {
    ed.doc.begin();
    let id = ed.doc.add_constraint(c).unwrap();
    assert!(ed.commit("Relation"));
    id
}

/// A wall joined at the end of one whose length a driving dimension holds: the corner is the
/// held end, where the solve put it, and the new wall comes to it across, staying square. (It was moved to
/// where the centrelines cross, after the solve, so the edit committed the dimension unmet
/// and the next solving edit jumped the wall and its openings back.)
#[test]
fn a_join_keeps_a_dimensioned_walls_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let ids = run_ids(&ed, first);
    let dim = add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        },
    );
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    assert!(drift_solver::unmet(&ed.doc, 1e-9).is_empty());
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let second = wall_starting_at(&ed, v(4000.0, 2000.0));
    assert_points(
        &run_points(&ed, second),
        &[v(4000.0, 2000.0), v(4000.0, 0.0)],
    );
    assert_eq!(run_ids(&ed, second)[1], ids[1], "the corner is one point");
    assert_next_solve_moves_nothing(&mut ed, dim);
}

/// The same with the joined end pinned (a Fix: not a row `unmet` sees).
#[test]
fn a_join_keeps_a_fixed_walls_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let ids = run_ids(&ed, first);
    let fix = add(
        &mut ed,
        drift_core::Constraint::Fix {
            point: ids[0],
            at: v(0.0, 0.0),
        },
    );
    run(&mut ed, &[v(30.0, 2000.0), v(30.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let second = wall_starting_at(&ed, v(0.0, 2000.0));
    assert_points(&run_points(&ed, second), &[v(0.0, 2000.0), v(0.0, 0.0)]);
    assert_next_solve_moves_nothing(&mut ed, fix);
}

/// A join at a dimensioned leg's end moves nothing of the run's other leg.
#[test]
fn a_join_moves_no_untouched_leg() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, -3000.0), v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let ids = run_ids(&ed, first);
    let dim = add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[1],
            b: ids[2],
            value: 4000.0,
        },
    );
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(
        &run_points(&ed, first),
        &[v(0.0, -3000.0), v(0.0, 0.0), v(4000.0, 0.0)],
    );
    assert_next_solve_moves_nothing(&mut ed, dim);
}

/// Two joined ends both held by relations stay where the solve put them, joined by where
/// they are, not one point.
#[test]
fn ends_both_held_stay_apart() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 600.0)]);
    let first = wall_starting_at(&ed, v(0.0, 0.0));
    let second = wall_starting_at(&ed, v(3960.0, 2000.0));
    let a = run_ids(&ed, first)[1];
    let b = run_ids(&ed, second)[1];
    add(
        &mut ed,
        drift_core::Constraint::Fix {
            point: a,
            at: v(4000.0, 0.0),
        },
    );
    let fix = add(
        &mut ed,
        drift_core::Constraint::Fix {
            point: b,
            at: v(3960.0, 600.0),
        },
    );
    // The second wall's end is moved into the first's corner by its pin.
    ed.doc.begin();
    let _ = ed.doc.set_constraint(
        fix,
        drift_core::Constraint::Fix {
            point: b,
            at: v(3960.0, 30.0),
        },
    );
    assert!(ed.commit("Pin"));
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    // (The solve carries the free wall along with its pinned end.)
    assert_points(&run_points(&ed, second)[1..], &[v(3960.0, 30.0)]);
    assert_ne!(run_ids(&ed, first)[1], run_ids(&ed, second)[1]);
    assert_next_solve_moves_nothing(&mut ed, fix);
}

/// A line's end put on a wall's end doesn't hold it (#313): the join moves the wall's end to
/// the crossing, and the line stays.
#[test]
fn a_join_leaves_a_line_put_on_the_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let end = run_ids(&ed, first)[1];
    ed.doc.begin();
    let (p, q) = (
        ed.doc.add_point(v(4000.0, 0.0)),
        ed.doc.add_point(v(4000.0, -1000.0)),
    );
    ed.doc.add_line(p, q).unwrap();
    ed.doc
        .add_constraint(drift_core::Constraint::Coincident { a: p, b: end })
        .unwrap();
    assert!(ed.commit("Line"));
    assert_eq!(ed.doc.constraint_count(), 0, "a wall is held only by walls");
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    assert_eq!(ed.doc.point(p).unwrap(), v(4000.0, 0.0));
}

/// A driven dimension on a joined wall reads what the join left (the corner is shared after
/// the edit's solve; a driven dimension holds nothing, so the end goes to the crossing).
#[test]
fn a_join_updates_a_driven_dimension() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let ids = run_ids(&ed, first);
    ed.doc.begin();
    let dim = ed
        .doc
        .add_constraint(drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        })
        .unwrap();
    ed.doc.set_driven(dim, true).unwrap();
    assert!(ed.commit("Dimension"));
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    let value = ed.doc.constraint(dim).unwrap().value().unwrap();
    assert!(
        (value - 3960.0).abs() < 1e-6,
        "the driven dimension reads {value}"
    );
}

/// Across layers (a Coincident holds the corner instead of one point), a held end stays put
/// and the new wall's end comes to it.
#[test]
fn a_join_across_layers_keeps_a_dimensioned_walls_end() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    ed.prefs.wall_thickness = 200.0;
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let first = ed.doc.walls().next().unwrap().0;
    let ids = run_ids(&ed, first);
    let dim = add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        },
    );
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    run(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let second = wall_starting_at(&ed, v(4000.0, 2000.0));
    let b = run_ids(&ed, second)[1];
    assert_ne!(b, ids[1], "not one point across layers");
    assert_eq!(ed.doc.point(b).unwrap(), v(4000.0, 0.0));
    let held = ed.doc.constraints().any(|(_, c)| {
        matches!(*c, drift_core::Constraint::Coincident { a, b: q }
            if (a, q) == (b, ids[1]) || (a, q) == (ids[1], b))
    });
    assert!(held, "held by a Coincident");
    assert_next_solve_moves_nothing(&mut ed, dim);
}

/// A wall drawn with its end in reach of another wall's end, at its end: run `pts` with the
/// Wall tool and return the new wall.
fn draw(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let before: Vec<WallId> = ed.doc.walls().map(|(w, _)| w).collect();
    run(ed, pts);
    ed.doc
        .walls()
        .map(|(w, _)| w)
        .find(|w| !before.contains(w))
        .unwrap()
}

/// Move centreline point `p` to `to` and commit, as a drag released there does.
fn move_point(ed: &mut Editor, p: EntityId, to: DVec2) {
    ed.doc.begin();
    let _ = ed.doc.set_point(p, to);
    assert!(ed.commit("Move"));
}

/// Relations that only set a line's direction don't hold its end: an L of a horizontal and
/// a vertical wall shares one point where the centrelines cross, and moves together after.
#[test]
fn walls_held_only_square_still_share_their_corner() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let second = draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 600.0)]);
    let line =
        |ed: &Editor, w: WallId| ed.doc.path(ed.doc.wall(w).unwrap().centre).unwrap().curves[0];
    let (l1, l2) = (line(&ed, first), line(&ed, second));
    add(&mut ed, drift_core::Constraint::Horizontal { line: l1 });
    let vertical = add(&mut ed, drift_core::Constraint::Vertical { line: l2 });
    let end = run_ids(&ed, second)[1];
    move_point(&mut ed, end, v(3960.0, 30.0));
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(3960.0, 2000.0), v(3960.0, 0.0)],
    );
    assert_eq!(run_ids(&ed, first)[1], run_ids(&ed, second)[1], "one point");
    assert_next_solve_moves_nothing(&mut ed, vertical);
}

/// A wall held only horizontal joins at the crossing too (nothing it holds moves).
#[test]
fn a_horizontal_wall_joins_at_the_crossing() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let l1 = ed
        .doc
        .path(ed.doc.wall(first).unwrap().centre)
        .unwrap()
        .curves[0];
    let h = add(&mut ed, drift_core::Constraint::Horizontal { line: l1 });
    let second = draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(3960.0, 2000.0), v(3960.0, 0.0)],
    );
    assert_next_solve_moves_nothing(&mut ed, h);
}

/// A run of more than one segment can't move across to a held end without turning its last
/// leg or moving its corner: the ends stay joined by where they are (the Wall tool put the
/// run's end on the held wall's centreline), and nothing turns.
#[test]
fn a_run_ending_near_a_held_end_isnt_turned() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let ids = run_ids(&ed, first);
    let dim = add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        },
    );
    let second = draw(
        &mut ed,
        &[v(0.0, 2000.0), v(3960.0, 2000.0), v(3960.0, 30.0)],
    );
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(0.0, 2000.0), v(3960.0, 2000.0), v(3960.0, 0.0)],
    );
    assert_ne!(run_ids(&ed, second)[2], ids[1]);
    assert_next_solve_moves_nothing(&mut ed, dim);
}

/// A wall that moves across to a held end carries the walls teed onto it: their ends follow
/// it onto its centreline.
#[test]
fn a_wall_moved_across_by_a_join_carries_its_tees() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let ids = run_ids(&ed, first);
    let dim = add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        },
    );
    let second = draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 600.0)]);
    // From the second wall's left face, out to the left.
    let third = draw(&mut ed, &[v(3860.0, 1300.0), v(2000.0, 1300.0)]);
    assert_eq!(
        ed.doc.wall(third).unwrap().ends[0].tee.map(|t| t.0),
        Some(second)
    );
    let end = run_ids(&ed, second)[1];
    move_point(&mut ed, end, v(3960.0, 30.0));
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(4000.0, 2000.0), v(4000.0, 0.0)],
    );
    assert_points(&run_points(&ed, third)[..1], &[v(4000.0, 1300.0)]);
    assert_next_solve_moves_nothing(&mut ed, dim);
}

/// An end on a locked layer is held where it is (the solver pins it): a wall drawn to it
/// on another layer comes to it across, held there by a Coincident.
#[test]
fn a_join_keeps_a_locked_walls_end() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let layer = ed.doc.current_layer();
    let other = ed.add_layer("Other");
    ed.set_current_layer(other);
    let mut l = ed.doc.layer(layer).unwrap().clone();
    l.locked = true;
    ed.doc.begin();
    ed.doc.set_layer(layer, l);
    assert!(ed.commit("Lock"));
    let second = draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(4000.0, 2000.0), v(4000.0, 0.0)],
    );
}

/// Walls whose only holds are tees held on them (a solver-held tee is a point on the host's
/// line, which a corner sliding along that line keeps) still share their corner, and move
/// together after.
#[test]
fn hosts_of_held_tees_share_their_corner() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let h1 = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let h2 = draw(&mut ed, &[v(3960.0, 4000.0), v(3960.0, 1500.0)]);
    // A tee onto each, its length held by a dimension.
    for pts in [
        [v(2000.0, 100.0), v(2000.0, 1000.0)],
        [v(3860.0, 2500.0), v(2500.0, 2500.0)],
    ] {
        let t = draw(&mut ed, &pts);
        assert!(ed.doc.wall(t).unwrap().ends[0].tee.is_some());
        let ids = run_ids(&ed, t);
        let at = run_points(&ed, t);
        add(
            &mut ed,
            drift_core::Constraint::Distance {
                a: ids[0],
                b: ids[1],
                value: at[0].distance(at[1]),
            },
        );
    }
    let end = run_ids(&ed, h2)[1];
    move_point(&mut ed, end, v(3960.0, 30.0));
    assert_eq!(run_ids(&ed, h1)[1], run_ids(&ed, h2)[1], "one point");
    assert_points(&run_points(&ed, h2), &[v(3960.0, 4000.0), v(3960.0, 0.0)]);
    let corner = run_ids(&ed, h1)[1];
    move_point(&mut ed, corner, v(4600.0, 0.0));
    // (The tees' holds have their say in where it lands; the corner stays one point.)
    assert_eq!(run_ids(&ed, h2)[1], corner);
    assert!(ed.doc.point(corner).unwrap().x > 4400.0);
}

/// A wall held square (Vertical) that joins a held end moves across to it, staying square.
#[test]
fn a_square_wall_moves_across_to_a_held_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let ids = run_ids(&ed, first);
    add(
        &mut ed,
        drift_core::Constraint::Distance {
            a: ids[0],
            b: ids[1],
            value: 4000.0,
        },
    );
    let second = draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 600.0)]);
    let l2 = ed
        .doc
        .path(ed.doc.wall(second).unwrap().centre)
        .unwrap()
        .curves[0];
    let vertical = add(&mut ed, drift_core::Constraint::Vertical { line: l2 });
    let end = run_ids(&ed, second)[1];
    move_point(&mut ed, end, v(3960.0, 30.0));
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(4000.0, 0.0)]);
    assert_points(
        &run_points(&ed, second),
        &[v(4000.0, 2000.0), v(4000.0, 0.0)],
    );
    assert_eq!(run_ids(&ed, second)[1], ids[1], "one point");
    assert_next_solve_moves_nothing(&mut ed, vertical);
}

/// A line drawn on from a wall's end has a point of its own there (#313): a join moves the
/// wall's end and not the line, which stays vertical.
#[test]
fn a_join_leaves_a_related_line_at_the_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let end = run_ids(&ed, first)[1];
    ed.doc.begin();
    let q = ed.doc.add_point(v(4000.0, -1000.0));
    let line = ed.doc.add_line(end, q).unwrap();
    let vertical = ed
        .doc
        .add_constraint(drift_core::Constraint::Vertical { line })
        .unwrap();
    assert!(ed.commit("Line"));
    draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    let own = ed.doc.get(line).unwrap().kind.ends().unwrap()[0];
    assert_eq!(ed.doc.point(own).unwrap(), v(4000.0, 0.0));
    assert_next_solve_moves_nothing(&mut ed, vertical);
}

/// So has an arc: a join leaves its end on its circle.
#[test]
fn a_join_leaves_an_arc_at_the_end() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 200.0;
    let first = draw(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let end = run_ids(&ed, first)[1];
    ed.doc.begin();
    let c = ed.doc.add_point(v(4000.0, -1000.0));
    let s = ed.doc.add_point(v(5000.0, -1000.0));
    let arc = ed.doc.add_arc(c, s, end).unwrap();
    let fix = ed
        .doc
        .add_constraint(drift_core::Constraint::Fix {
            point: c,
            at: v(4000.0, -1000.0),
        })
        .unwrap();
    ed.doc
        .add_constraint(drift_core::Constraint::Fix {
            point: s,
            at: v(5000.0, -1000.0),
        })
        .unwrap();
    assert!(ed.commit("Arc"));
    draw(&mut ed, &[v(3960.0, 2000.0), v(3960.0, 30.0)]);
    assert_points(&run_points(&ed, first), &[v(0.0, 0.0), v(3960.0, 0.0)]);
    let own = ed.doc.get(arc).unwrap().kind.ends().unwrap()[1];
    assert_eq!(ed.doc.point(own).unwrap(), v(4000.0, 0.0));
    assert_next_solve_moves_nothing(&mut ed, fix);
}

/// A T, its branch mirrored about its main wall: the main wall, the two others, and the
/// point they share on it.
fn mirrored_t(ed: &mut Editor) -> (WallId, [WallId; 2], EntityId) {
    let host = draw(ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    let up = draw(ed, &[v(100.0, 0.0), v(100.0, 80.0)]);
    let curves = |w| {
        let centre = ed.doc.wall(w).unwrap().centre;
        ed.doc.path(centre).unwrap().curves.clone()
    };
    let (branch, axis) = (curves(up), curves(host)[0]);
    ed.mirror(&branch, axis).unwrap();
    let down = ed
        .doc
        .walls()
        .map(|(w, _)| w)
        .find(|w| ![host, up].contains(w))
        .unwrap();
    let foot = run_ids(ed, up)[0];
    assert!(run_ids(ed, down).contains(&foot), "they share the point");
    (host, [up, down], foot)
}

/// The main wall is open on both sides at `foot`, a four-way junction: one outline, both
/// others teed into it, and the same on a full rebuild.
fn assert_open(ed: &mut Editor, host: WallId, others: [WallId; 2], foot: EntityId) {
    assert_eq!(loops(ed), (1, 0));
    for w in others {
        let i = run_ids(ed, w).iter().position(|p| *p == foot).unwrap();
        let end = &ed.doc.wall(w).unwrap().ends[usize::from(i > 0)];
        assert_eq!(end.tee, Some((host, 0)), "{w}");
    }
    let made = &ed.doc.wall(host).unwrap().made.curves;
    for part in [drift_core::Part::Left, drift_core::Part::Right] {
        assert_eq!(made.keys().filter(|k| k.part == part).count(), 2);
    }
    assert_rebuilt(ed);
}

/// #799: a T mirrored about its main wall opens it on both sides, and undo closes it again.
#[test]
fn a_t_mirrored_about_its_main_wall_opens_both_sides() {
    let mut ed = editor();
    let (host, others, foot) = mirrored_t(&mut ed);
    assert_open(&mut ed, host, others, foot);
    assert!((poche_area(&mut ed) - (200.0 * 10.0 + 2.0 * 75.0 * 10.0)).abs() < 1e-6);
    ed.undo();
    assert_eq!(ed.doc.walls().count(), 2);
    assert_eq!(ed.doc.wall(host).unwrap().made.curves.len(), 5, "a T");
    ed.redo();
    assert_open(&mut ed, host, others, foot);
}

/// #799: the point two walls share on a third, dragged along it, a little off it, clear of
/// it and back, and the third moved: the junction follows, and undo takes each back.
#[test]
fn a_shared_point_on_a_wall_dragged_keeps_the_junction() {
    let mut ed = editor();
    let (host, others, foot) = mirrored_t(&mut ed);
    // Along it, and a little off: it goes back onto the centreline.
    ed.doc.begin();
    for step in [v(-10.0, 0.0), v(-10.0, 2.0), v(0.0, 1.0)] {
        assert!(ed.drag(&[foot], step, &[]));
        assert_eq!(loops(&ed), (1, 0), "open while dragging");
    }
    ed.commit("Drag");
    let at = ed.doc.point(foot).unwrap();
    assert!((at.x - 80.0).abs() < 1.0 && at.y.abs() < 1e-9, "{at:?}");
    assert_open(&mut ed, host, others, foot);
    ed.undo();
    assert_eq!(ed.doc.point(foot).unwrap(), v(100.0, 0.0));
    assert_open(&mut ed, host, others, foot);
    // Past its end: the main wall closes. Back on it, it opens.
    move_point(&mut ed, foot, v(300.0, 0.0));
    assert_eq!(loops(&ed), (2, 0));
    move_point(&mut ed, foot, v(100.0, 0.0));
    assert_open(&mut ed, host, others, foot);
    // The main wall moved: the point goes with it.
    ed.doc.begin();
    for p in run_ids(&ed, host) {
        let at = ed.doc.point(p).unwrap();
        let _ = ed.doc.set_point(p, at + v(0.0, 12.0));
    }
    assert!(ed.commit("Move"));
    assert_eq!(ed.doc.point(foot).unwrap(), v(100.0, 12.0));
    assert_open(&mut ed, host, others, foot);
}
