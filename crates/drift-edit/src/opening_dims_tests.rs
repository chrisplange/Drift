//! Driving dimensions on openings (#777).

use drift_core::{Constraint, ConstraintId, DVec2, EntityId, Kind, OpeningId, WallId};
use drift_solver::Param;

use super::{JambIs, OpeningHeld};
use crate::editor::{Editor, Pointer};
use crate::temp_dims::{OpeningEnds, TempDim};
use crate::tools::{Input, Modifiers, ToolKind};

const T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 900.0;
    // Jamb to jamb: an opening's middle has nothing a dimension could name.
    ed.prefs.temp_dims.openings = OpeningEnds::Jambs;
    ed
}

fn run(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        let p = Pointer::new(*at, 5.0);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

/// A wall 8000 long along x, and one teed up from it at 5000.
fn tee() -> (Editor, WallId, WallId) {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(8000.0, 0.0)]);
    let up = run(&mut ed, &[v(5000.0, 0.0), v(5000.0, 2000.0)]);
    (ed, w, up)
}

fn pick(ed: &mut Editor, o: OpeningId) -> Vec<TempDim> {
    ed.selection = ed.opening_pick_set(o);
    ed.temp_dims()
}

fn span(ed: &Editor, o: OpeningId) -> (f64, f64) {
    let (a, b) = ed.opening_span(o).unwrap();
    ((a * 1e6).round() / 1e6, (b * 1e6).round() / 1e6)
}

/// Keep temporary dimension `t` of a picked opening: the dimension, and whether it only
/// measures.
fn keep(ed: &mut Editor, t: &TempDim) -> (ConstraintId, bool) {
    let (id, driven) = ed.keep_temp_dim(t, 200.0).unwrap();
    (id.unwrap(), driven)
}

fn value(ed: &Editor, id: ConstraintId) -> f64 {
    let v = ed.doc.constraint(id).unwrap().value().unwrap();
    (v * 1e6).round() / 1e6
}

fn measured(ed: &Editor, id: ConstraintId) -> f64 {
    let v = drift_solver::measure(&ed.doc, ed.doc.constraint(id).unwrap()).unwrap();
    (v * 1e6).round() / 1e6
}

/// A jamb's corner on its wall's left face.
fn corner(ed: &Editor, o: OpeningId, n: u8) -> EntityId {
    let jambs = ed.jambs();
    let mut found = jambs
        .iter()
        .filter(|(_, j)| j.opening == o && j.n == n && j.is == JambIs::Corner { left: true });
    *found.next().expect("a jamb's corner").0
}

/// The points of a wall's centreline, in order.
fn nodes(ed: &Editor, w: WallId) -> Vec<EntityId> {
    let wall = ed.doc.wall(w).unwrap();
    drift_geom::walls::regen::centreline(&ed.doc, wall)
        .unwrap()
        .1
}

fn select_wall(ed: &mut Editor, w: WallId) {
    let centre = ed.doc.wall(w).unwrap().centre;
    ed.selection = ed
        .doc
        .path(centre)
        .unwrap()
        .curves
        .iter()
        .copied()
        .collect();
}

#[test]
fn where_a_jamb_is_worked_out_is_where_its_wall_made_it() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    let jambs = ed.jambs();
    assert_eq!(jambs.values().filter(|j| j.opening == o).count(), 6);
    let seat = ed.seat(o).unwrap();
    for (e, j) in &jambs {
        let made = ed.doc.ref_point(*e).unwrap();
        assert!(seat.point(*j).distance(made) < 1e-9, "{j:?}");
    }
}

#[test]
fn a_dimension_to_the_walls_end_drives_the_opening_and_holds_as_the_wall_grows() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 500.0).unwrap();
    let dims = pick(&mut ed, o);
    // Its width, then to the wall's free end and to the tee's face.
    let (id, driven) = keep(&mut ed, &dims[1]);
    assert!(!driven, "it holds the opening");
    assert_eq!(ed.opening_dimension(id), Some(OpeningHeld::Place(o)));
    assert_eq!(ed.opening_holders(o), (Some(id), None));
    assert_eq!((value(&ed, id), span(&ed, o)), (500.0, (500.0, 1400.0)));
    // Typed: the opening moves, in one step.
    let depth = ed.history.undo_depth();
    ed.set_dimension_text(id, "800 mm").unwrap();
    assert_eq!(span(&ed, o), (800.0, 1700.0));
    assert_eq!(measured(&ed, id), 800.0);
    assert_eq!(ed.history.undo_depth(), depth + 1);
    ed.undo();
    assert_eq!((value(&ed, id), span(&ed, o)), (500.0, (500.0, 1400.0)));
    ed.redo();
    assert_eq!(span(&ed, o), (800.0, 1700.0));
    // Units and expressions, as other dimensions take them.
    ed.set_dimension_text(id, "1 m").unwrap();
    assert_eq!(span(&ed, o), (1000.0, 1900.0));
    ed.add_variable("A", "600 mm", Kind::Length).unwrap();
    ed.set_dimension_text(id, "A * 2").unwrap();
    assert_eq!(span(&ed, o), (1200.0, 2100.0));
    assert_eq!(ed.dimension_edit_text(id).as_deref(), Some("A * 2"));
    let a = ed.doc.variable_named("A").unwrap();
    ed.set_variable(a, "350 mm").unwrap();
    assert_eq!(span(&ed, o), (700.0, 1600.0));
    // The end it is measured from moves out: it keeps its distance from that end.
    let start = nodes(&ed, w)[0];
    assert!(ed.move_point_to(start, v(-1000.0, 0.0)));
    assert_eq!(span(&ed, o), (700.0, 1600.0));
    assert_eq!(measured(&ed, id), 700.0);
    let jamb = ed.doc.point(corner(&ed, o, 0)).unwrap();
    assert!((jamb.x + 300.0).abs() < 1e-6, "{jamb}");
    // The other end moves: nothing it is measured from did.
    let end = *nodes(&ed, w).last().unwrap();
    assert!(ed.move_point_to(end, v(9000.0, 0.0)));
    let jamb = ed.doc.point(corner(&ed, o, 0)).unwrap();
    assert!((jamb.x + 300.0).abs() < 1e-6, "{jamb}");
    assert_eq!(measured(&ed, id), 700.0);
}

#[test]
fn a_dimension_to_a_walls_face_holds_as_that_wall_moves_or_thickens() {
    let (mut ed, w, up) = tee();
    let o = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, o);
    // To the tee's near face, at 4950.
    let (id, driven) = keep(&mut ed, &dims[2]);
    assert!(!driven);
    assert_eq!(value(&ed, id), 1050.0);
    ed.set_dimension_text(id, "500 mm").unwrap();
    assert_eq!(span(&ed, o), (3550.0, 4450.0));
    // The tee moves along the wall: the opening goes with it.
    select_wall(&mut ed, up);
    assert_eq!(ed.nudge(v(1000.0, 0.0)), Some(true));
    assert_eq!(span(&ed, o), (4550.0, 5450.0));
    assert_eq!(measured(&ed, id), 500.0);
    assert!(!ed.doc.is_driven(id));
    ed.undo();
    assert_eq!(span(&ed, o), (3550.0, 4450.0));
    // Back over where the opening was: it is moved out of the way first.
    select_wall(&mut ed, up);
    assert_eq!(ed.nudge(v(-1200.0, 0.0)), Some(true));
    assert_eq!(span(&ed, o), (2350.0, 3250.0));
    assert_eq!(measured(&ed, id), 500.0);
    ed.undo();
    // Thicker: its face comes nearer, and the opening keeps clear of it.
    ed.set_wall_thickness(&[up], "300 mm").unwrap();
    assert_eq!(span(&ed, o), (3450.0, 4350.0));
    assert_eq!(measured(&ed, id), 500.0);
    // The host grows at its far end: nothing changes for it.
    let end = *nodes(&ed, w).last().unwrap();
    assert!(ed.move_point_to(end, v(9000.0, 0.0)));
    assert_eq!(span(&ed, o), (3450.0, 4350.0));
}

#[test]
fn a_dimension_to_another_opening_drives_and_follows_it() {
    let (mut ed, w, _) = tee();
    let first = ed.place_opening(w, 0, 500.0).unwrap();
    let second = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, second);
    let (id, driven) = keep(&mut ed, &dims[1]);
    assert!(!driven);
    assert_eq!(ed.opening_dimension(id), Some(OpeningHeld::Place(second)));
    assert_eq!(value(&ed, id), 1600.0);
    ed.set_dimension_text(id, "1000 mm").unwrap();
    assert_eq!(span(&ed, second), (2400.0, 3300.0));
    assert_eq!(span(&ed, first), (500.0, 1400.0));
    // The first moves: the second keeps its distance from it.
    ed.set_opening_offset(first, "800 mm").unwrap();
    assert_eq!(span(&ed, first), (800.0, 1700.0));
    assert_eq!(span(&ed, second), (2700.0, 3600.0));
    ed.undo();
    assert_eq!(span(&ed, second), (2400.0, 3300.0));
    // And is pushed along as the first grows (about its middle).
    ed.set_opening_width(first, "1100 mm").unwrap();
    assert_eq!(span(&ed, first), (400.0, 1500.0));
    assert_eq!(span(&ed, second), (2500.0, 3400.0));
    assert_eq!(measured(&ed, id), 1000.0);
}

#[test]
fn a_dimension_across_the_jambs_drives_the_width() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    ed.add_variable("W", "800 mm", Kind::Length).unwrap();
    ed.set_opening_width(o, "W").unwrap();
    assert_eq!(span(&ed, o), (1050.0, 1850.0));
    let dims = pick(&mut ed, o);
    let (id, driven) = keep(&mut ed, &dims[0]);
    assert!(!driven);
    assert_eq!(ed.opening_dimension(id), Some(OpeningHeld::Width(o)));
    // The expression its width came from is the dimension's now.
    assert_eq!(ed.dimension_edit_text(id).as_deref(), Some("W"));
    let var = ed.doc.variable_named("W").unwrap();
    // (From the end it is measured from, as an opening's own width expression grows it.)
    ed.set_variable(var, "1000 mm").unwrap();
    assert_eq!(span(&ed, o), (1050.0, 2050.0));
    // Typed into the dimension: about its middle, the leaf with it.
    ed.set_dimension_text(id, "1200 mm").unwrap();
    assert_eq!(span(&ed, o), (950.0, 2150.0));
    let op = ed.doc.opening(o).unwrap();
    assert_eq!((op.width, op.width_expr.clone()), (1200.0, None));
    assert_eq!(op.leaf, 1200.0);
    ed.undo();
    assert_eq!(span(&ed, o), (1050.0, 2050.0));
    assert_eq!(ed.doc.opening(o).unwrap().width_expr.as_deref(), Some("W"));
    // Typed in the Inspector (or its temporary dimension): the same dimension.
    ed.set_opening_width(o, "W + 100 mm").unwrap();
    assert_eq!(value(&ed, id), 1100.0);
    assert_eq!(span(&ed, o), (1000.0, 2100.0));
    assert_eq!(
        ed.doc.opening(o).unwrap().width_expr.as_deref(),
        ed.doc.expression(id)
    );
    // With a jamb held too, it grows from that jamb.
    let dims = pick(&mut ed, o);
    let (place, driven) = keep(&mut ed, &dims[0]);
    assert!(!driven);
    assert_eq!(ed.opening_holders(o), (Some(place), Some(id)));
    ed.set_dimension_text(id, "900 mm").unwrap();
    assert_eq!(span(&ed, o), (1000.0, 1900.0));
    // No room for it: refused, nothing changed.
    let err = ed.set_dimension_text(id, "9 m").unwrap_err();
    assert!(err.to_string().contains("No room"), "{err}");
    assert_eq!((value(&ed, id), span(&ed, o)), (900.0, (1000.0, 1900.0)));
}

#[test]
fn a_dimension_that_cant_drive_says_why() {
    let (mut ed, w, _) = tee();
    let first = ed.place_opening(w, 0, 500.0).unwrap();
    let second = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, second);
    let (id, _) = keep(&mut ed, &dims[1]);
    // Held already: the other way's only measures.
    ed.out.info = None;
    let dims = pick(&mut ed, second);
    assert_eq!(dims.len(), 2, "the kept one shows for real");
    let (other, driven) = keep(&mut ed, &dims[1]);
    assert!(driven);
    let why = ed.out.info.take().unwrap();
    assert!(
        why.contains(&format!("already held where it is by dimension {id}")),
        "{why}"
    );
    let err = ed.set_driven(other, false).unwrap_err().to_string();
    assert!(err.contains("already held"), "{err}");
    let err = ed.set_dimension_text(other, "2 m").unwrap_err().to_string();
    assert!(err.contains("already held"), "{err}");
    // Each held from the other: the first is free, but it would go round.
    let round = Constraint::Distance {
        a: corner(&ed, first, 0),
        b: corner(&ed, second, 1),
        value: 0.0,
    };
    let c = ed.add_dimension(round, None).unwrap();
    assert!(ed.doc.is_driven(c));
    let why = ed.out.info.take().unwrap();
    assert!(
        why.contains(&format!("conflicts with dimension {id}")),
        "{why}"
    );
    // To sketch geometry: walls and openings relate only to each other.
    ed.doc.begin();
    let p = ed.doc.add_point(v(2000.0, 500.0));
    ed.commit("Point");
    let sketch = Constraint::HorizontalDistance {
        a: corner(&ed, first, 0),
        b: p,
        value: 0.0,
    };
    let c = ed.add_dimension(sketch, None).unwrap();
    assert!(ed.doc.is_driven(c));
    let why = ed.out.info.take().unwrap();
    assert!(why.contains("only to other walls"), "{why}");
    assert_eq!(ed.opening_holders(first), (None, None));
    // Square to the wall: nothing an opening sliding along it changes.
    let along = Constraint::HorizontalDistance {
        a: corner(&ed, first, 0),
        b: nodes(&ed, w)[0],
        value: 0.0,
    };
    assert_eq!(ed.opening_dim_check(&along), Some(Ok(())));
    let up = Constraint::VerticalDistance {
        a: corner(&ed, first, 0),
        b: nodes(&ed, w)[0],
        value: 0.0,
    };
    let why = ed.opening_dim_check(&up).unwrap().unwrap_err();
    assert!(
        why.contains("doesn't change as the opening slides"),
        "{why}"
    );
    // No room: past its neighbour, or off the wall. Nothing changes.
    let before = (span(&ed, first), span(&ed, second), value(&ed, id));
    for text in ["0.5 mm", "7 m"] {
        let err = ed.set_dimension_text(id, text).unwrap_err().to_string();
        assert!(err.contains("no room"), "{err}");
        let now = (span(&ed, first), span(&ed, second), value(&ed, id));
        assert_eq!(now, before);
    }
    assert!(ed.set_dimension_text(id, "0").is_err());
    // What a dimension holds doesn't slide, by typing, nudging or centring.
    let err = ed
        .set_opening_offset(second, "1 m")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(&format!("Dimension {id} holds opening {second}")),
        "{err}"
    );
    assert!(!ed.slide_opening_by(second, v(200.0, 0.0)));
    assert!(!ed.centre_openings(&[second]));
    let now = (span(&ed, first), span(&ed, second), value(&ed, id));
    assert_eq!(now, before);
    // Made a reference, it lets go; made driving again, it holds from what it reads then.
    ed.set_driven(id, true).unwrap();
    assert_eq!(ed.opening_holders(second), (None, None));
    assert!(ed.slide_opening_by(second, v(200.0, 0.0)));
    ed.set_driven(id, false).unwrap();
    assert_eq!(ed.opening_dimension(id), Some(OpeningHeld::Place(second)));
    assert_eq!(value(&ed, id), before.2 + 200.0);
    assert_eq!(span(&ed, second), (before.1.0 + 200.0, before.1.1 + 200.0));
}

#[test]
fn a_dimension_left_no_room_becomes_a_reference() {
    let (mut ed, w, up) = tee();
    let o = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, o);
    // 1050 from the tee's face, with 3000 of wall behind it.
    let (id, _) = keep(&mut ed, &dims[2]);
    assert_eq!(value(&ed, id), 1050.0);
    // The tee goes further than there is wall for the opening to go with it: the opening
    // stays, the dimension lets go, and says so.
    select_wall(&mut ed, up);
    ed.out.info = None;
    assert_eq!(ed.nudge(v(-3500.0, 0.0)), Some(true));
    assert!(ed.doc.is_driven(id), "it only measures now");
    let said = ed.out.info.take().unwrap();
    assert!(
        said.contains(&format!("Dimension {id} is a reference now")),
        "{said}"
    );
    assert!(said.contains("no room"), "{said}");
    assert_eq!(value(&ed, id), measured(&ed, id));
    assert!(ed.opening_span(o).is_some());
    // One step: undo brings the hold back.
    ed.undo();
    assert!(!ed.doc.is_driven(id));
    assert_eq!((value(&ed, id), span(&ed, o)), (1050.0, (3000.0, 3900.0)));
}

#[test]
fn a_held_opening_holds_through_a_drag_of_its_wall() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, o);
    let (id, _) = keep(&mut ed, &dims[2]);
    // The far end dragged out, in steps: it stays 1050 from the tee's face throughout.
    let end = *nodes(&ed, w).last().unwrap();
    ed.selection.clear();
    let dragged = Param::point(end).to_vec();
    ed.doc.begin();
    for _ in 0..3 {
        ed.drag(&[end], v(300.0, 0.0), &dragged);
        assert_eq!(span(&ed, o), (3000.0, 3900.0));
    }
    ed.commit("Move");
    assert_eq!(ed.doc.point(end).unwrap(), v(8900.0, 0.0));
    assert_eq!(measured(&ed, id), 1050.0);
    assert!(!ed.doc.is_driven(id));
}

#[test]
fn a_driving_dimension_on_an_opening_survives_save_and_reopen() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 3000.0).unwrap();
    ed.add_variable("A", "500 mm", Kind::Length).unwrap();
    let dims = pick(&mut ed, o);
    let (place, _) = keep(&mut ed, &dims[2]);
    let (width, _) = keep(&mut ed, &dims[0]);
    ed.set_dimension_text(place, "A").unwrap();
    ed.set_dimension_text(width, "1 m").unwrap();
    assert_eq!(span(&ed, o), (3450.0, 4450.0));
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _, notes) = drift_io::load_with_notes(&text).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(drift_io::save(&doc, &Default::default()), text);
    let mut again = Editor::new(doc);
    assert_eq!(again.opening_holders(o), (Some(place), Some(width)));
    assert_eq!(again.dimension_edit_text(place).as_deref(), Some("A"));
    // And still drives.
    let a = again.doc.variable_named("A").unwrap();
    again.set_variable(a, "800 mm").unwrap();
    assert_eq!(span(&again, o), (3150.0, 4150.0));
    again.set_dimension_text(width, "900 mm").unwrap();
    assert_eq!(span(&again, o), (3250.0, 4150.0));
}

#[test]
fn openings_held_one_from_the_next_move_together() {
    let (mut ed, w, up) = tee();
    // A sidelight 100 from a door, the door 500 from the tee's face.
    let side = ed.place_opening(w, 0, 2000.0).unwrap();
    let door = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, door);
    let (to_tee, _) = keep(&mut ed, &dims[2]);
    let dims = pick(&mut ed, side);
    let (between, driven) = keep(&mut ed, &dims[2]);
    assert!(!driven);
    assert_eq!(
        ed.opening_dimension(between),
        Some(OpeningHeld::Place(side))
    );
    ed.set_dimension_text(between, "100 mm").unwrap();
    ed.set_dimension_text(to_tee, "500 mm").unwrap();
    assert_eq!(
        (span(&ed, side), span(&ed, door)),
        ((2550.0, 3450.0), (3550.0, 4450.0))
    );
    // The door typed past where the sidelight is: the sidelight goes ahead of it.
    ed.set_dimension_text(to_tee, "1200 mm").unwrap();
    assert_eq!(
        (span(&ed, side), span(&ed, door)),
        ((1850.0, 2750.0), (2850.0, 3750.0))
    );
    // And the tee moved by more than the gap between them: both go, both still held.
    select_wall(&mut ed, up);
    assert_eq!(ed.nudge(v(-600.0, 0.0)), Some(true));
    assert_eq!(
        (span(&ed, side), span(&ed, door)),
        ((1250.0, 2150.0), (2250.0, 3150.0))
    );
    assert!(!ed.doc.is_driven(between) && !ed.doc.is_driven(to_tee));
    // No room for the one that follows: the typed value is refused, nothing changed.
    let err = ed
        .set_dimension_text(to_tee, "3 m")
        .unwrap_err()
        .to_string();
    assert!(err.contains("no room"), "{err}");
    assert_eq!(
        (span(&ed, side), span(&ed, door)),
        ((1250.0, 2150.0), (2250.0, 3150.0))
    );
}

#[test]
fn a_hold_isnt_let_go_part_way_through_a_slide() {
    let (mut ed, w, _) = tee();
    let first = ed.place_opening(w, 0, 500.0).unwrap();
    let second = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, second);
    let (id, _) = keep(&mut ed, &dims[1]);
    assert_eq!(value(&ed, id), 1600.0);
    // The first slid toward the tee, frame by frame: the second is pushed to the tee's
    // face and can go no further, then the first comes back before the slide ends.
    ed.doc.begin();
    for to in [900.0, 1400.0, 900.0, 600.0] {
        assert!(ed.slide_opening(first, to));
        assert!(!ed.doc.is_driven(id), "still held at {to}");
    }
    ed.commit("Move opening");
    assert!(!ed.doc.is_driven(id));
    assert_eq!(
        (span(&ed, first), span(&ed, second)),
        ((600.0, 1500.0), (3100.0, 4000.0))
    );
}

#[test]
fn a_second_dimension_between_the_same_ends_only_measures() {
    let (mut ed, w, _) = tee();
    let o = ed.place_opening(w, 0, 3000.0).unwrap();
    let dims = pick(&mut ed, o);
    let (id, _) = keep(&mut ed, &dims[2]);
    let again = *ed.doc.constraint(id).unwrap();
    let depth = ed.history.undo_depth();
    let other = ed.add_dimension(again, None).unwrap();
    assert!(ed.doc.is_driven(other));
    assert!(ed.out.info.take().unwrap().contains("already held"));
    assert_eq!(ed.history.undo_depth(), depth + 1);
    assert!(ed.set_driven(other, false).is_err());
    assert!(!ed.doc.is_driven(id));
    // As a relation among several, it is refused outright.
    assert!(ed.add_constraints("Distance", &[again]).is_err());
}

/// The marks of the openings, in the order they were made.
fn marks(ed: &Editor) -> Vec<String> {
    let marks = ed.doc.openings().map(|(_, o)| o.mark.clone());
    marks.map(Option::unwrap_or_default).collect()
}

/// Two walls, each with a door, marked as said.
fn two_doors(as_marked: [Option<&str>; 2]) -> Editor {
    let mut ed = editor();
    for (y, mark) in [0.0, 3000.0].into_iter().zip(as_marked) {
        let w = run(&mut ed, &[v(0.0, y), v(4000.0, y)]);
        let id = ed.place_opening(w, 0, 1000.0).expect("a door");
        ed.edit_openings(&[id], "Mark", |o| o.mark = mark.map(Into::into));
    }
    ed
}

fn all(ed: &mut Editor) {
    ed.selection = ed.doc.iter().map(|(id, _)| id).collect();
}

/// Cut and pasted together (#805), openings keep the marks no other has, whatever order they
/// come in; a mark typed for two of them too.
#[test]
fn openings_cut_and_pasted_together_keep_their_marks() {
    let cut = |as_marked: [Option<&str>; 2]| {
        let mut ed = two_doors(as_marked);
        all(&mut ed);
        let was = ed.cut_fragment().expect("the walls");
        assert_eq!(ed.doc.openings().count(), 0);
        (ed, was)
    };
    for (as_marked, back) in [
        ([Some("D01"), Some("D02")], ["D01", "D02"]),
        // One from before there were marks doesn't take the other's.
        ([None, Some("D01")], ["D02", "D01"]),
        ([Some("A"), Some("A")], ["A", "A"]),
    ] {
        let (mut ed, was) = cut(as_marked);
        ed.paste_fragment(&was, None).unwrap();
        assert_eq!(marks(&ed), back);
    }
    // A door made meanwhile has the first's: that one alone gets another.
    let (mut ed, was) = cut([Some("D01"), Some("D02")]);
    let w = run(&mut ed, &[v(0.0, 6000.0), v(4000.0, 6000.0)]);
    ed.place_opening(w, 0, 1000.0).expect("a door");
    ed.paste_fragment(&was, None).unwrap();
    assert_eq!(marks(&ed), ["D01", "D03", "D02"]);
    // Copied, with the originals there, each has one of its own.
    let mut ed = two_doors([Some("D01"), Some("D02")]);
    all(&mut ed);
    let copy = ed.copy_fragment().expect("the walls");
    ed.paste_fragment(&copy, Some(v(2000.0, 9000.0))).unwrap();
    assert_eq!(marks(&ed), ["D01", "D02", "D03", "D04"]);
}
