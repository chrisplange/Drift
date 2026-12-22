//! What temporary dimensions of walls and openings measure to (#777).

use super::*;
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, ToolKind};
use drift_core::Part;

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

/// A room 4000 by 3000 between centrelines, its bottom side the first segment.
fn room() -> (Editor, WallId) {
    let mut ed = editor();
    let pts = [
        (0.0, 0.0),
        (4000.0, 0.0),
        (4000.0, 3000.0),
        (0.0, 3000.0),
        (0.0, 0.0),
    ];
    let w = run(&mut ed, &pts.map(|(x, y)| v(x, y)));
    (ed, w)
}

fn pick_opening(ed: &mut Editor, o: OpeningId) {
    ed.selection = ed.opening_pick_set(o);
    assert_eq!(ed.temp_dims_subject().and_then(|s| s.opening), Some(o));
}

fn click(ed: &mut Editor, at: DVec2) {
    let mut tool = ToolKind::Select.create();
    let p = Pointer::new(at, 5.0);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn values(ed: &Editor, dims: &[TempDim]) -> Vec<f64> {
    let value = |t: &TempDim| t.value(ed).unwrap();
    dims.iter()
        .map(|t| (value(t) * 1e6).round() / 1e6)
        .collect()
}

fn span(ed: &Editor, o: OpeningId) -> (f64, f64) {
    let (a, b) = ed.opening_span(o).unwrap();
    ((a * 1e6).round() / 1e6, (b * 1e6).round() / 1e6)
}

#[test]
fn an_opening_measures_each_way_from_its_middle_to_the_walls_faces() {
    let (mut ed, w) = room();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    pick_opening(&mut ed, o);
    // (1000 to 1900 along 4000, the walls' faces 50 in from the ends.)
    assert_eq!(values(&ed, &ed.temp_dims()), [900.0, 1400.0, 2500.0]);
    // As Preferences has it.
    ed.prefs.temp_dims.openings = OpeningEnds::Jambs;
    assert_eq!(values(&ed, &ed.temp_dims()), [900.0, 950.0, 2050.0]);
    ed.prefs.temp_dims.walls = WallEnds::Centrelines;
    assert_eq!(values(&ed, &ed.temp_dims()), [900.0, 1000.0, 2100.0]);
}

#[test]
fn an_opening_measures_to_the_next_opening_a_tee_and_a_free_end() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(8000.0, 0.0)]);
    run(&mut ed, &[v(5000.0, 0.0), v(5000.0, 2000.0)]);
    let w = ed.doc.wall(w).map(|_| w).unwrap();
    let first = ed.place_opening(w, 0, 500.0).unwrap();
    let second = ed.place_opening(w, 0, 3000.0).unwrap();
    ed.prefs.temp_dims.openings = OpeningEnds::Jambs;
    pick_opening(&mut ed, second);
    // The first's jamb at 1400; the tee's near face at 4950.
    assert_eq!(values(&ed, &ed.temp_dims()), [900.0, 1600.0, 1050.0]);
    pick_opening(&mut ed, first);
    assert_eq!(values(&ed, &ed.temp_dims()), [900.0, 500.0, 1600.0]);
    assert_eq!(ed.temp_dims()[1].far, TempEnd::Stretch(SegEnd::Start));
}

#[test]
fn a_typed_distance_slides_the_opening_in_one_step() {
    let (mut ed, w) = room();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    pick_opening(&mut ed, o);
    let dims = ed.temp_dims();
    ed.type_temp_dim(&dims[1], "1200 mm").unwrap();
    assert_eq!(span(&ed, o), (800.0, 1700.0));
    ed.type_temp_dim(&dims[2], "1200 mm").unwrap();
    assert_eq!(values(&ed, &dims), [900.0, 2700.0, 1200.0]);
    ed.undo();
    assert_eq!(span(&ed, o), (800.0, 1700.0));
    // An expression; and the width, which keeps its own.
    ed.add_variable("W", "800 mm", drift_core::Kind::Length)
        .unwrap();
    ed.type_temp_dim(&dims[1], "W * 2").unwrap();
    assert_eq!(span(&ed, o), (1200.0, 2100.0));
    ed.type_temp_dim(&dims[0], "W").unwrap();
    assert_eq!(span(&ed, o), (1250.0, 2050.0));
    assert_eq!(ed.temp_dim_text(&dims[0]).as_deref(), Some("W"));
    // Never past a neighbour, and nothing changes.
    let n = ed.place_opening(w, 0, 2500.0).unwrap();
    pick_opening(&mut ed, o);
    let before = (span(&ed, o), span(&ed, n));
    assert!(ed.type_temp_dim(&dims[1], "3000 mm").is_err());
    assert_eq!((span(&ed, o), span(&ed, n)), before);
}

#[test]
fn an_openings_ends_step_through_jambs_faces_and_centreline() {
    let (mut ed, w) = room();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    pick_opening(&mut ed, o);
    let mut dims = ed.temp_dims();
    // The wall's: its centreline, its outer face, and round.
    for left in [1450.0, 1500.0, 1400.0] {
        assert!(ed.cycle_temp_end(&mut dims, 1, false));
        assert_eq!(values(&ed, &dims), [900.0, left, 2500.0]);
    }
    // The opening's: far jamb, near jamb, middle; the other way's with it.
    for (left, right) in [(1850.0, 2950.0), (950.0, 2050.0), (1400.0, 2500.0)] {
        assert!(ed.cycle_temp_end(&mut dims, 1, true));
        assert_eq!(values(&ed, &dims), [900.0, left, right]);
    }
    assert!(!ed.cycle_temp_end(&mut dims, 0, true), "not a width's");
    // Typed from another line, the change is the same.
    assert!(ed.cycle_temp_end(&mut dims, 1, false));
    ed.set_temp_dim(&dims[1], 1550.0).unwrap();
    assert_eq!(span(&ed, o), (1100.0, 2000.0));
}

#[test]
fn an_openings_far_end_goes_to_other_geometry() {
    let (mut ed, w) = room();
    let o = ed.place_opening(w, 0, 500.0).unwrap();
    let n = ed.place_opening(w, 0, 2000.0).unwrap();
    pick_opening(&mut ed, o);
    let dims = ed.temp_dims();
    assert_eq!(values(&ed, &dims), [900.0, 900.0, 1050.0]);
    // Past the next opening, onto the wall's outer face.
    let face = |ed: &Editor, part| {
        let made = &ed.doc.wall(w).unwrap().made.curves;
        let mut on = made.iter().filter(|(k, _)| k.seg == 1 && k.part == part);
        *on.next().unwrap().1
    };
    let t = ed
        .retarget_temp_dim(&dims[2], face(&ed, Part::Right))
        .unwrap();
    assert_eq!(values(&ed, &[t]), [4050.0 - 950.0]);
    let t = ed
        .retarget_temp_dim(&dims[2], face(&ed, Part::Left))
        .unwrap();
    assert_eq!(values(&ed, &[t]), [3950.0 - 950.0]);
    let jamb = *ed.opening_pick_set(n).first().unwrap();
    let t = ed.retarget_temp_dim(&t, jamb).unwrap();
    assert_eq!(values(&ed, &[t]), [1050.0]);
    // Its own jamb and its own wall's face are no such place.
    let own = *ed.opening_pick_set(o).first().unwrap();
    assert!(ed.retarget_temp_dim(&dims[2], own).is_none());
    let made = &ed.doc.wall(w).unwrap().made.curves;
    let (_, along) = made
        .iter()
        .find(|(k, _)| k.seg == 0 && k.part == Part::Left)
        .unwrap();
    assert!(ed.retarget_temp_dim(&dims[2], *along).is_none());
}

#[test]
fn an_opening_measured_from_a_jamb_can_be_kept_and_holds_it() {
    let (mut ed, w) = room();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    pick_opening(&mut ed, o);
    let mut dims = ed.temp_dims();
    let keeps = |ed: &Editor, dims: &[TempDim]| -> Vec<bool> {
        dims.iter().map(|t| t.can_keep(ed)).collect()
    };
    assert_eq!(
        keeps(&ed, &dims),
        [true, false, false],
        "nothing is at its middle"
    );
    ed.cycle_temp_end(&mut dims, 1, true);
    ed.cycle_temp_end(&mut dims, 1, true);
    assert_eq!(keeps(&ed, &dims), [true; 3]);
    // Its width and one distance hold it (#777); the other way's then only measures.
    for (t, measures) in dims.iter().zip([false, false, true]) {
        let was = t.value(&ed).unwrap();
        let (id, driven) = ed.keep_temp_dim(t, 200.0).unwrap();
        assert_eq!(driven, measures);
        let kept = *ed.doc.constraint(id.unwrap()).unwrap();
        let now = drift_solver::measure(&ed.doc, &kept).unwrap();
        assert!((now - was).abs() < 1e-6, "{now}, not {was}");
    }
    // Shown for real now: not as temporary ones too.
    ed.prefs.temp_dims.openings = OpeningEnds::Jambs;
    assert!(ed.temp_dims().is_empty());
}

#[test]
fn walls_measure_centreline_to_centreline_where_preferred() {
    let (mut ed, _) = room();
    ed.prefs.temp_dims.walls = WallEnds::Centrelines;
    click(&mut ed, v(4025.0, 1200.0));
    assert_eq!(values(&ed, &ed.temp_dims()), [3000.0, 4000.0, T]);
}

#[test]
fn a_walls_ends_step_through_faces_and_centreline() {
    let (mut ed, _) = room();
    click(&mut ed, v(4025.0, 1200.0));
    let mut dims = ed.temp_dims();
    assert_eq!(values(&ed, &dims), [2900.0, 3900.0, T]);
    for length in [3000.0, 3100.0, 2900.0] {
        assert!(ed.cycle_temp_end(&mut dims, 0, false));
        assert_eq!(values(&ed, &dims), [length, 3900.0, T]);
    }
    for across in [3950.0, 4000.0, 3900.0] {
        assert!(ed.cycle_temp_end(&mut dims, 1, true));
        assert_eq!(values(&ed, &dims), [2900.0, across, T]);
    }
    assert!(ed.cycle_temp_end(&mut dims, 1, false));
    assert!(ed.cycle_temp_end(&mut dims, 1, true));
    assert_eq!(
        values(&ed, &dims),
        [2900.0, 4000.0, T],
        "both on centrelines"
    );
    assert!(!ed.cycle_temp_end(&mut dims, 2, false), "not a thickness");
}

#[test]
fn a_wall_off_its_centreline_is_measured_and_moved_by_its_faces() {
    let mut ed = editor();
    ed.prefs.wall_justify = drift_core::Justify::Left;
    let fixed = run(&mut ed, &[v(0.0, 0.0), v(0.0, 3000.0)]);
    let w = run(&mut ed, &[v(2000.0, 0.0), v(2000.0, 3000.0)]);
    let offsets = |id| ed.doc.wall(id).unwrap().offsets();
    // (Upward, left is -x: the clear width runs from the first's right face to this left.)
    let clear = 2000.0 - offsets(w).0 + offsets(fixed).1;
    let x = 2000.0 - (offsets(w).0 + offsets(w).1) / 2.0;
    ed.selection = ed.wall_pick_set(w);
    let dims = ed.temp_dims();
    assert_eq!(values(&ed, &dims), [3000.0, clear, T], "picked at {x}");
    ed.set_temp_dim(&dims[1], 1500.0).unwrap();
    assert_eq!(values(&ed, &dims), [3000.0, 1500.0, T]);
    let gap = dims[1].gap(&ed, 10.0).unwrap();
    assert!((gap.from.distance(gap.to) - 1500.0).abs() < 1e-6);
    // Type nothing between them: the walls touch.
    ed.set_temp_dim(&dims[1], 0.0).unwrap();
    assert!(dims[1].value(&ed).unwrap().abs() < 1e-6);
}

#[test]
fn a_walls_distance_and_length_are_kept_as_shown_and_hold() {
    let (mut ed, w) = room();
    let sides = ed.wall_curves(w);
    let square: Vec<Constraint> = (sides.iter().zip([true, false, true, false]))
        .map(|(&line, level)| match level {
            true => Constraint::Horizontal { line },
            false => Constraint::Vertical { line },
        })
        .collect();
    ed.add_constraints("Square", &square).unwrap();
    click(&mut ed, v(4025.0, 1200.0));
    let dims = ed.temp_dims();
    for (t, wanted) in [(dims[1], 3500.0), (dims[0], 2500.0)] {
        let was = t.value(&ed).unwrap();
        let (id, driven) = ed.keep_temp_dim(&t, 200.0).unwrap();
        let id = id.unwrap();
        assert!(!driven && !ed.doc.is_driven(id), "it holds the walls");
        let kept = *ed.doc.constraint(id).unwrap();
        assert!((kept.value().unwrap() - was).abs() < 1e-6, "{kept:?}");
        ed.set_dimension_text(id, &format!("{wanted} mm")).unwrap();
        assert!((t.value(&ed).unwrap() - wanted).abs() < 1e-6);
    }
    assert_eq!(values(&ed, &ed.temp_dims()), [T], "both show for real now");
}

/// A length typed inside a corner whose other wall turns with the end moved: the corner on
/// the face shifts as it turns, and the value typed is still what is read.
#[test]
fn a_typed_length_is_met_where_the_wall_it_meets_turns() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(3000.0, 0.0), v(3000.0, 1500.0)]);
    let far = ed.wall_curves(w)[1];
    let Some(EntityKind::Line { a, b }) = ed.doc.get(far).map(|e| e.kind) else {
        panic!("a line");
    };
    let end = [a, b]
        .into_iter()
        .find(|p| ed.doc.point(*p).unwrap().y > 1.0)
        .unwrap();
    let start = ed.wall_curves(w)[0];
    let Some(EntityKind::Line { a, b }) = ed.doc.get(start).map(|e| e.kind) else {
        panic!("a line");
    };
    let start = [a, b]
        .into_iter()
        .find(|p| ed.doc.point(*p).unwrap().x < 1.0)
        .unwrap();
    ed.doc.begin();
    for point in [start, end] {
        let at = ed.doc.point(point).unwrap();
        ed.doc
            .add_constraint(Constraint::Fix { point, at })
            .unwrap();
    }
    ed.commit("Fix");
    click(&mut ed, v(1000.0, 25.0));
    let t = ed.temp_dims()[0];
    assert_eq!(values(&ed, &[t]), [2950.0]);
    ed.set_temp_dim(&t, 3600.0).unwrap();
    assert!((t.value(&ed).unwrap() - 3600.0).abs() < 1e-5);
    ed.undo();
    assert_eq!(values(&ed, &[t]), [2950.0], "one undo step");
}

#[test]
fn a_door_in_a_curved_wall_shows_its_width_and_ends() {
    let mut ed = editor();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(2000.0, 0.0));
    let b = ed.doc.add_point(v(-2000.0, 0.0));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    let w = ed.walls_from_curves(&[arc]).unwrap()[0];
    ed.sync();
    let o = ed.place_opening(w, 0, 1000.0).unwrap();
    pick_opening(&mut ed, o);
    let dims = ed.temp_dims();
    let half = std::f64::consts::PI * 2000.0;
    let want = [900.0, 1450.0, half - 1450.0].map(|v| (v * 1e6).round() / 1e6);
    assert_eq!(values(&ed, &dims), want, "round the centreline");
    ed.set_temp_dim(&dims[1], 1600.0).unwrap();
    assert!((dims[1].value(&ed).unwrap() - 1600.0).abs() < 1e-6);
}

#[test]
fn a_wall_measured_to_a_sketch_line_moves_but_is_kept_only_measuring() {
    let mut ed = editor();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 2000.0)),
        ed.doc.add_point(v(4000.0, 2000.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    ed.doc.commit("Line");
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    click(&mut ed, v(1000.0, 0.0));
    let to_line = |ed: &Editor| {
        let dims = ed.temp_dims();
        *dims.iter().find(|t| t.reference == Some(line)).unwrap()
    };
    let t = to_line(&ed);
    assert!((t.value(&ed).unwrap() - (2000.0 - T / 2.0)).abs() < 1e-6);
    ed.set_temp_dim(&t, 1500.0).unwrap();
    let t = to_line(&ed);
    assert!((t.value(&ed).unwrap() - 1500.0).abs() < 1e-6);
    assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 2000.0), "the line stays");
    // Kept, it says it only measures (#313).
    let (id, driven) = ed.keep_temp_dim(&t, 100.0).unwrap();
    assert!(driven && ed.doc.is_driven(id.unwrap()));
    let kept = ed.doc.constraint(id.unwrap()).unwrap().value().unwrap();
    assert!((kept - 1500.0).abs() < 1e-6);
    assert!(
        ed.out
            .info
            .as_deref()
            .unwrap()
            .contains(crate::sandbox::SANDBOX)
    );
}
