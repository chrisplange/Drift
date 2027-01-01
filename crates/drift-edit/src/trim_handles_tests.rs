//! Handles of a picked sweep: on the trim, and what a drag of each does; and trim lined up by
//! the Align tool.

use drift_core::{Bounds, Side};
use drift_geom::SnapOptions;

use super::*;
use crate::align::{Aligned, Ask, Edge, Source};
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, Tool, ToolKind};
use crate::trim_profiles::{Starter, TrimProfile};

const TOL: f64 = 5.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Trim drawn with the tool through `pts` (level and plumb runs held so), picked.
fn drawn(ed: &mut Editor, starter: Starter, pts: &[DVec2]) -> SweepId {
    ed.choose_trim_profile(TrimProfile::Starter(starter));
    let mut tool = ToolKind::Sweep.create();
    for at in pts {
        tool.handle(Input::Hover(Pointer::new(*at, TOL)), ed);
        tool.handle(
            Input::Click(Pointer::new(*at, TOL), Modifiers::default()),
            ed,
        );
    }
    tool.handle(Input::Finish, ed);
    let id = ed.doc.sweeps().last().unwrap().0;
    let source = ed.doc.sweep(id).unwrap().source.clone();
    ed.doc.begin();
    for c in source {
        let Some(Shape::Line { a, b }) = ed.doc.shape(c) else {
            continue;
        };
        if ed.doc.constraints_on(c).next().is_some() {
            continue;
        }
        if a.y == b.y {
            ed.doc
                .add_constraint(Constraint::Horizontal { line: c })
                .unwrap();
        } else if a.x == b.x {
            ed.doc
                .add_constraint(Constraint::Vertical { line: c })
                .unwrap();
        }
    }
    ed.commit("Held");
    ed.selection = ed.sweep_pick_set(id);
    id
}

fn casing(ed: &mut Editor) -> SweepId {
    drawn(
        ed,
        Starter::Casing,
        &[v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)],
    )
}

fn bounds(ed: &Editor, id: SweepId) -> Bounds {
    let shapes = ed
        .sweep_curves(id)
        .into_iter()
        .filter_map(|c| ed.doc.shape(c));
    shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()))
}

fn close(a: DVec2, b: DVec2) {
    assert!(a.distance(b) < 1e-6, "{a} is not {b}");
}

/// Drag with Select from `from` to `to`, snapping as the canvas does.
fn drag(ed: &mut Editor, from: DVec2, to: DVec2) {
    let mut tool = ToolKind::Select.create();
    let ptr = |ed: &Editor, tool: &dyn Tool, at: DVec2| {
        let mut p = Pointer::new(at, TOL);
        if tool.wants_snap() {
            let options = SnapOptions {
                tolerance: TOL,
                grid: None,
                from: None,
            };
            p.snap = ed.index.snap(at, options, |id| tool.snap_excludes(ed, id));
        }
        p
    };
    tool.handle(
        Input::DragStart(Pointer::new(from, TOL), Modifiers::default()),
        ed,
    );
    for k in 1..=4 {
        let at = from + (to - from) * (f64::from(k) / 4.0);
        let p = ptr(ed, tool.as_ref(), at);
        tool.handle(Input::Drag(p), ed);
    }
    let p = ptr(ed, tool.as_ref(), to);
    tool.handle(Input::DragEnd(p, Modifiers::default()), ed);
}

#[test]
fn every_handle_is_on_the_trim_and_there_is_no_box() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let all = ed.trim_handles(TOL);
    let n = |spot| all.iter().filter(|h| h.spot == spot).count();
    // On both edges: two corners, two ends, three legs.
    assert_eq!(
        [TrimSpot::Corner, TrimSpot::End, TrimSpot::Leg].map(n),
        [4, 4, 6]
    );
    let shapes: Vec<Shape> = (ed.sweep_curves(id).into_iter())
        .filter_map(|c| ed.doc.shape(c))
        .collect();
    for h in &all {
        let off = shapes.iter().map(|s| drift_geom::distance(s, h.at));
        assert!(off.fold(f64::INFINITY, f64::min) < 1e-6, "{h:?}");
    }
    assert!(ed.transform_box().is_none());
    // Seen from far off, those of the two edges are one; none are on each other.
    let far = ed.trim_handles(80.0);
    assert_eq!(far.len(), 7);
    // With something else picked too, it is all moved and scaled as before.
    ed.doc.begin();
    let p = [v(3000., 0.), v(4000., 0.)].map(|p| ed.doc.add_point(p));
    let other = ed.doc.add_line(p[0], p[1]).unwrap();
    ed.commit("Line");
    ed.selection.insert(other);
    assert!(ed.trim_handles(TOL).is_empty() && ed.transform_box().is_some());
}

#[test]
fn a_leg_goes_square_to_itself_and_lands_on_what_it_snaps_to() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    // A point to reach, off to the side of where the leg goes.
    ed.doc.begin();
    ed.doc.add_point(v(-300., 1400.));
    ed.commit("Point");
    ed.selection = ed.sweep_pick_set(id);
    let was = bounds(&ed, id);
    let outer = (ed.trim_handles(TOL).into_iter())
        .find(|h| h.spot == TrimSpot::Leg && h.at.x < -1.0)
        .unwrap();
    let steps = ed.history.recorded();
    drag(&mut ed, outer.at + v(1.0, 2.0), v(-298.0, 1401.0));
    assert_eq!(ed.history.recorded(), steps + 1);
    let now = bounds(&ed, id);
    close(now.min, v(-300.0, was.min.y));
    close(now.max, was.max);
    assert_eq!(ed.selected_sweeps(), [id].into(), "still picked");
    ed.undo();
    close(bounds(&ed, id).min, was.min);
}

#[test]
fn an_end_only_makes_its_run_longer() {
    let mut ed = Editor::default();
    let id = drawn(&mut ed, Starter::Baseboard, &[v(0., 0.), v(1000., 0.)]);
    let was = bounds(&ed, id);
    let top = (ed.trim_handles(TOL).into_iter())
        .find(|h| h.spot == TrimSpot::End && h.at.x > 500.0 && h.at.y > 1.0)
        .unwrap();
    drag(&mut ed, top.at, top.at + v(400.0, 90.0));
    let now = bounds(&ed, id);
    close(now.min, was.min);
    close(now.max, v(1400.0, was.max.y));
}

#[test]
fn an_outer_corner_lands_where_it_is_dragged() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let was = bounds(&ed, id);
    let corner = v(was.min.x, was.max.y);
    drag(&mut ed, corner, v(-250.0, 2300.0));
    let now = bounds(&ed, id);
    close(v(now.min.x, now.max.y), v(-250.0, 2300.0));
    close(v(now.max.x, now.min.y), v(was.max.x, was.min.y));
}

#[test]
fn a_free_corner_lands_by_either_edge_and_escape_puts_it_back() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let id = drawn(
        &mut ed,
        Starter::Casing,
        &[v(0., 0.), v(300., 900.), v(900., 1000.)],
    );
    let corners: Vec<_> = (ed.trim_handles(TOL).into_iter())
        .filter(|h| h.spot == TrimSpot::Corner)
        .collect();
    assert_eq!(corners.len(), 2);
    close(corners[0].at, v(300., 900.));
    // Its runs turn as the corner goes; the outer one still lands just where it is taken.
    for by in [v(-90.0, 120.0), v(200.0, 60.0), v(0.0, -300.0)] {
        let to = corners[1].at + by;
        drag(&mut ed, corners[1].at, to);
        let now = ed.trim_handles(TOL);
        assert!(
            now.iter().any(|h| h.at.distance(to) < 1e-6),
            "{to}: {now:?}"
        );
        up_to_date(&ed);
        ed.undo();
    }
    // An outer end too.
    let end = (ed.trim_handles(TOL).into_iter())
        .find(|h| h.spot == TrimSpot::End && matches!(h.how, TrimMove::Corner { .. }))
        .unwrap();
    let to = end.at + v(-70.0, -110.0);
    drag(&mut ed, end.at, to);
    let now = ed.trim_handles(TOL);
    assert!(
        now.iter().any(|h| h.at.distance(to) < 1e-6),
        "{to}: {now:?}"
    );
    ed.undo();
    let was = ed.doc.clone();
    let mut tool = ToolKind::Select.create();
    let at = corners[0].at;
    tool.handle(
        Input::DragStart(Pointer::new(at, TOL), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Drag(Pointer::new(at + v(50., 70.), TOL)), &mut ed);
    assert!(ed.doc != was);
    assert!(tool.cancel(&mut ed));
    assert!(ed.doc == was);
    drag(&mut ed, at, at + v(50.0, 70.0));
    let s = ed.doc.sweep(id).unwrap();
    let on = |c: EntityId| match ed.doc.shape(c) {
        Some(Shape::Line { b, .. }) => b,
        _ => DVec2::NAN,
    };
    close(on(s.source[0]), v(350.0, 970.0));
}

/// `s` as if it followed a path that was there.
fn not_its_own(ed: &mut Editor, id: SweepId) {
    let s = Sweep {
        own_path: false,
        ..ed.doc.sweep(id).unwrap().clone()
    };
    ed.doc.begin();
    ed.doc.set_sweep(id, s).unwrap();
    ed.commit("Not its own");
    ed.selection = ed.sweep_pick_set(id);
}

fn outer_leg(ed: &Editor) -> TrimHandle {
    let legs = ed.trim_handles(TOL).into_iter();
    legs.filter(|h| h.spot == TrimSpot::Leg)
        .min_by(|a, b| a.at.x.total_cmp(&b.at.x))
        .unwrap()
}

#[test]
fn along_a_path_that_is_there_the_path_goes_with_it() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let n = ed.trim_handles(TOL).len();
    not_its_own(&mut ed, id);
    assert_eq!(ed.trim_handles(TOL).len(), n);
    let was = bounds(&ed, id);
    let path = ed.doc.sweep(id).unwrap().source.clone();
    let from = outer_leg(&ed).at;
    drag(&mut ed, from, from + v(-150.0, 30.0));
    close(bounds(&ed, id).min, was.min - v(150.0, 0.0));
    assert!((ed.doc.shape(path[0]).unwrap().bounds().min.x + 150.0).abs() < 1e-6);
    // By a line of one run, and by one with all of it picked.
    ed.selection = ed
        .trim_run_set(ed.sweep_curves(id).into_iter().next().unwrap())
        .unwrap();
    let from = v(bounds(&ed, id).min.x, 700.0);
    ed.selection.clear();
    drag(&mut ed, from, from + v(50.0, 0.0));
    close(bounds(&ed, id).min, was.min - v(100.0, 0.0));
    ed.selection = ed.sweep_pick_set(id);
    let now = bounds(&ed, id);
    let from = v(now.min.x, 700.0);
    drag(&mut ed, from, from + v(40.0, 60.0));
    close(bounds(&ed, id).min, now.min + v(40.0, 60.0));
    close(bounds(&ed, id).max, now.max + v(40.0, 60.0));
}

#[test]
fn along_what_cannot_move_a_drag_sets_the_reveal() {
    for flip in [false, true] {
        for side in [Side::Left, Side::Right] {
            for start in [0.0, -65.0] {
                let mut ed = Editor::default();
                let id = casing(&mut ed);
                not_its_own(&mut ed, id);
                ed.edit_sweeps(&[id], "Way", |s| {
                    (s.flip, s.side) = (flip, side);
                    s.reveal = drift_core::Amount::new(start);
                })
                .unwrap();
                // The path goes to a layer of its own, locked.
                let path = ed.doc.sweep(id).unwrap().source.clone();
                ed.doc.begin();
                let layer = ed.doc.add_layer(drift_core::Layer {
                    locked: true,
                    ..drift_core::Layer::new("Openings")
                });
                for c in &path {
                    ed.doc.set_entity_layer(*c, layer).unwrap();
                }
                ed.commit("Lock");
                ed.selection = ed.sweep_pick_set(id);
                let was: Vec<_> = path.iter().map(|c| ed.doc.shape(*c)).collect();
                let all = ed.trim_handles(TOL);
                assert!(!all.is_empty() && all.iter().all(|h| h.spot == TrimSpot::Leg));
                let before = bounds(&ed, id);
                let from = outer_leg(&ed).at;
                let steps = ed.history.recorded();
                drag(&mut ed, from, from + v(-12.0, 5.0));
                assert_eq!(ed.history.recorded(), steps + 1);
                close(bounds(&ed, id).min, v(before.min.x - 12.0, before.min.y));
                let reveal = ed.doc.sweep(id).unwrap().reveal.value;
                let out = if side == Side::Left { 12.0 } else { -12.0 };
                assert!((reveal - start - out).abs() < 1e-6, "{reveal}");
                let now: Vec<_> = path.iter().map(|c| ed.doc.shape(*c)).collect();
                assert_eq!(now, was);
                ed.undo();
                close(bounds(&ed, id).min, before.min);
            }
        }
    }
}

/// Casing along the arc from `a` through `m` to `b`, after a jamb up to `a` from `foot`.
fn arched(ed: &mut Editor, foot: DVec2, a: DVec2, m: DVec2, b: DVec2, end: DVec2) -> SweepId {
    ed.choose_trim_profile(TrimProfile::Starter(Starter::Casing));
    let mut tool = ToolKind::Sweep.create();
    let mut click = |ed: &mut Editor, at: DVec2| {
        tool.handle(Input::Hover(Pointer::new(at, TOL)), ed);
        tool.handle(
            Input::Click(Pointer::new(at, TOL), Modifiers::default()),
            ed,
        );
    };
    click(ed, foot);
    click(ed, a);
    ed.prefs.sweep.arc = true;
    click(ed, b);
    click(ed, m);
    ed.prefs.sweep.arc = false;
    click(ed, end);
    tool.handle(Input::Finish, ed);
    let id = ed.doc.sweeps().last().unwrap().0;
    ed.selection = ed.sweep_pick_set(id);
    id
}

fn top_leg(ed: &Editor) -> TrimHandle {
    let legs = ed.trim_handles(TOL).into_iter();
    legs.filter(|h| h.spot == TrimSpot::Leg)
        .max_by(|a, b| a.at.y.total_cmp(&b.at.y))
        .unwrap()
}

#[test]
fn the_middle_of_an_arc_bends_it_between_its_ends() {
    for by in [70.0, -60.0, 700.0] {
        let mut ed = Editor::default();
        ed.prefs.auto_relations = false;
        let id = arched(
            &mut ed,
            v(0., 0.),
            v(0., 2000.),
            v(500., 2150.),
            v(1000., 2000.),
            v(1000., 0.),
        );
        let path = ed.doc.sweep(id).unwrap().source.clone();
        let jambs = |ed: &Editor| [0, 2].map(|k| ed.doc.shape(path[k]));
        let (was, sides) = (bounds(&ed, id), jambs(&ed));
        let top = top_leg(&ed);
        assert_eq!(top.how, TrimMove::Bend);
        close(top.at, v(500.0, was.max.y));
        drag(&mut ed, top.at, top.at + v(40.0, by));
        assert!((bounds(&ed, id).max.y - was.max.y - by).abs() < 1e-5);
        assert_eq!(jambs(&ed), sides, "its ends stay");
        up_to_date(&ed);
    }
    // Never through flat to the other side.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let (a, m, b) = (v(0., 2000.), v(500., 2150.), v(1000., 2000.));
    let id = arched(&mut ed, v(0., 0.), a, m, b, v(1000., 0.));
    let at = top_leg(&ed).at;
    drag(&mut ed, at, at - v(0.0, 500.0));
    let arc = ed.doc.shape(ed.doc.sweep(id).unwrap().source[1]).unwrap();
    assert!(arc.bounds().max.y > 2000.0);
}

#[test]
fn a_round_arch_is_raised_off_its_jambs_and_stays_smooth() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let (a, m, b) = (v(0., 2000.), v(500., 2500.), v(1000., 2000.));
    let id = arched(&mut ed, v(0., 0.), a, m, b, v(1000., 0.));
    let was = bounds(&ed, id);
    let top = top_leg(&ed);
    assert_eq!(top.how, TrimMove::Along);
    drag(&mut ed, top.at, top.at + v(30.0, 120.0));
    close(bounds(&ed, id).max, was.max + v(0.0, 120.0));
    close(bounds(&ed, id).min, was.min);
}

#[test]
fn trim_round_a_circle_is_sized_by_its_handle_and_its_line() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let profile = ed.doc.sweep(id).unwrap().profile;
    ed.doc.begin();
    let c = ed.doc.add_point(v(3000., 0.));
    let circle = ed.doc.add_circle(c, 300.0).unwrap();
    let s = ed
        .doc
        .add_sweep(Sweep::new(vec![circle], Side::Left, profile))
        .unwrap();
    drift_geom::sweeps::regenerate(&mut ed.doc);
    ed.commit("Round window");
    ed.selection = ed.sweep_pick_set(s);
    let radius = |ed: &Editor| drift_solver::radius_of(&ed.doc, circle).unwrap();
    let h = ed.trim_handles(TOL).pop().unwrap();
    drag(&mut ed, h.at, h.at + v(25.0, 9.0));
    assert!((radius(&ed) - 325.0).abs() < 1e-6, "{}", radius(&ed));
    let top = v(3000.0, bounds(&ed, s).max.y);
    drag(&mut ed, top, top + v(0.0, 25.0));
    assert!((radius(&ed) - 350.0).abs() < 1e-6, "{}", radius(&ed));
}

#[test]
fn along_a_walls_face_it_sets_the_reveal_and_the_wall_stays() {
    let mut ed = Editor::default();
    let mut tool = ToolKind::Wall.create();
    for at in [v(0., 0.), v(3000., 0.)] {
        tool.handle(Input::Hover(Pointer::new(at, TOL)), &mut ed);
        tool.handle(
            Input::Click(Pointer::new(at, TOL), Modifiers::default()),
            &mut ed,
        );
    }
    tool.handle(Input::Finish, &mut ed);
    let top = ed.doc.iter().filter(|(id, _)| ed.is_made(*id));
    let shapes = top.filter_map(|(id, _)| match ed.doc.shape(id)? {
        Shape::Line { a, b } if a.y == b.y => Some((id, a.y)),
        _ => None,
    });
    let face = shapes.max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
    ed.doc.begin();
    let stock = crate::trim_profiles::Starter::Baseboard.block(true);
    let profile = ed.doc.add_block(stock);
    let s = ed
        .doc
        .add_sweep(Sweep::new(vec![face], Side::Left, profile))
        .unwrap();
    drift_geom::sweeps::regenerate(&mut ed.doc);
    ed.commit("Trim");
    ed.selection = ed.sweep_pick_set(s);
    let (wall, was) = (ed.doc.shape(face), bounds(&ed, s));
    let h = ed.trim_handles(TOL).pop().unwrap();
    assert!(matches!(h.how, TrimMove::Reveal { .. }));
    let up = if was.center().y > wall.unwrap().bounds().max.y {
        20.0
    } else {
        -20.0
    };
    drag(&mut ed, h.at, h.at + v(3.0, up));
    assert_eq!(ed.doc.shape(face), wall);
    close(bounds(&ed, s).min, was.min + v(0.0, up));
    assert!((ed.doc.sweep(s).unwrap().reveal.value - 20.0).abs() < 1e-6);
}

// ----- Align ---------------------------------------------------------------------------------

fn edge(ed: &Editor, id: EntityId) -> Edge {
    let Some(Shape::Line { a, b }) = ed.doc.shape(id) else {
        panic!("{id:?} is no line");
    };
    Edge {
        a,
        b,
        of: Source::Entity(id),
    }
}

/// The trim's line under `at`.
fn under(ed: &Editor, at: DVec2) -> Edge {
    let edges = ed.edges_at(at, 1.0);
    let made = |e: &&Edge| matches!(e.of, Source::Entity(id) if ed.sweep_of(id).is_some());
    *edges.iter().find(made).expect("a line of the trim there")
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> EntityId {
    ed.doc.begin();
    let p = [a, b].map(|p| ed.doc.add_point(p));
    let id = ed.doc.add_line(p[0], p[1]).unwrap();
    ed.commit("Line");
    id
}

#[test]
fn a_leg_of_trim_is_put_flush_and_the_rest_stays() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let was = bounds(&ed, id);
    let on = line(&mut ed, v(-400., -100.), v(-400., 900.));
    let (on, outer) = (edge(&ed, on), under(&ed, v(was.min.x, 700.0)));
    let plan = ed.plan_align(&on, &outer, Ask::default()).unwrap();
    assert_eq!(plan.name, "Trim");
    assert!(plan.ghost(&ed).len() > 1, "its lines, not only its path");
    let steps = ed.history.recorded();
    assert_eq!(ed.align(&on, &outer, Ask::default()), Ok(Aligned::Moved));
    assert_eq!(ed.history.recorded(), steps + 1);
    let now = bounds(&ed, id);
    close(now.min, v(-400.0, was.min.y));
    close(now.max, was.max);
    let again = under(&ed, v(-400.0, 700.0));
    assert_eq!(ed.align(&on, &again, Ask::default()), Ok(Aligned::Already));
}

#[test]
fn the_end_of_trim_is_brought_to_a_line() {
    let mut ed = Editor::default();
    let id = drawn(&mut ed, Starter::Baseboard, &[v(0., 0.), v(1000., 0.)]);
    let was = bounds(&ed, id);
    let on = line(&mut ed, v(1300., 0.), v(1300., 900.));
    let slanted = line(&mut ed, v(1500., 0.), v(1600., 900.));
    let end = under(&ed, v(1000.0, was.max.y / 3.0));
    let refused = ed
        .align(&edge(&ed, slanted), &end, Ask::default())
        .unwrap_err();
    assert!(refused.why.contains("square"), "{}", refused.why);
    let reference = edge(&ed, on);
    assert_eq!(
        ed.align(&reference, &end, Ask::default()),
        Ok(Aligned::Moved)
    );
    let now = bounds(&ed, id);
    close(now.min, was.min);
    close(now.max, v(1300.0, was.max.y));
    // And its start, the other way.
    let on = line(&mut ed, v(-70., 0.), v(-70., 900.));
    let on = edge(&ed, on);
    let start = under(&ed, v(0.0, was.max.y / 3.0));
    assert_eq!(ed.align(&on, &start, Ask::default()), Ok(Aligned::Moved));
    close(bounds(&ed, id).min, v(-70.0, was.min.y));
}

#[test]
fn trim_is_lined_up_with_trim_and_no_farther_than_it_fits() {
    let mut ed = Editor::default();
    let door = casing(&mut ed);
    let board = drawn(&mut ed, Starter::Baseboard, &[v(1200., 30.), v(2000., 30.)]);
    let outer = bounds(&ed, door).max.x;
    let on = under(&ed, v(outer, 700.0));
    let start = under(&ed, v(1200.0, 40.0));
    assert_eq!(ed.align(&on, &start, Ask::default()), Ok(Aligned::Moved));
    assert!((bounds(&ed, board).min.x - outer).abs() < 1e-6);
    // The miters take no part.
    let miter = (ed.doc.sweep(door).unwrap().made.curves.iter())
        .find(|(p, _)| matches!(p, SweepPart::Mitre { .. }))
        .map(|(_, c)| *c)
        .unwrap();
    let miter = edge(&ed, miter);
    assert!(ed.align(&on, &miter, Ask::default()).is_err());
}

#[test]
fn trim_that_cannot_follow_is_refused_and_nothing_moves() {
    let mut ed = Editor::default();
    // A frame, its trim inside: a leg brought too near the one across from it has no room.
    let id = drawn(
        &mut ed,
        Starter::Casing,
        &[
            v(0., 0.),
            v(400., 0.),
            v(400., 600.),
            v(0., 600.),
            v(0., 0.),
        ],
    );
    let closes = ed.sweep_closes(id);
    assert!(closes, "drawn back to its start");
    let on = line(&mut ed, v(340., -200.), v(340., -100.));
    let on = edge(&ed, on);
    let path = ed.doc.sweep(id).unwrap().source[3];
    let made = (ed.doc.sweep(id).unwrap().made.curves.iter())
        .find(|(p, c)| {
            matches!(p, SweepPart::Along { of, .. } if *of == path)
                && matches!(
                    ed.doc.get(**c).map(|e| e.kind),
                    Some(EntityKind::Line { .. })
                )
        })
        .map(|(_, c)| *c)
        .unwrap();
    let was = ed.doc.clone();
    let side = Ask {
        side: true,
        ..Ask::default()
    };
    let target = edge(&ed, made);
    let refused = ed.align(&on, &target, side).unwrap_err();
    assert!(refused.why.contains("too wide"), "{}", refused.why);
    assert!(ed.doc == was);
}

#[test]
fn locked_trim_is_not_lined_up() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let on = line(&mut ed, v(-400., 0.), v(-400., 900.));
    let on = edge(&ed, on);
    let outer = under(&ed, v(bounds(&ed, id).min.x, 700.0));
    let ids: BTreeSet<EntityId> = ed.sweep_pick_set(id);
    let layer = ed.doc.get(*ids.first().unwrap()).unwrap().layer;
    ed.doc.begin();
    let locked = drift_core::Layer {
        locked: true,
        ..ed.doc.layer(layer).unwrap().clone()
    };
    ed.doc.set_layer(layer, locked);
    ed.commit("Lock");
    let refused = ed.align(&on, &outer, Ask::default()).unwrap_err();
    assert!(refused.why.contains("locked"));
}

// ----- Picking a run ---------------------------------------------------------------------------

fn click(ed: &mut Editor, at: DVec2, mods: Modifiers) {
    let mut tool = ToolKind::Select.create();
    tool.handle(Input::Hover(Pointer::new(at, TOL)), ed);
    tool.handle(Input::Click(Pointer::new(at, TOL), mods), ed);
}

#[test]
fn a_click_picks_one_run_shift_adds_one_and_a_double_click_picks_it_all() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let b = bounds(&ed, id);
    let path = ed.doc.sweep(id).unwrap().source.clone();
    let runs = |ed: &Editor| ed.picked_runs().remove(&id).unwrap_or_default();
    ed.selection.clear();
    let left = v(b.min.x, 900.0);
    click(&mut ed, left, Modifiers::default());
    assert_eq!(runs(&ed), [path[0]].into());
    assert!(ed.selection.contains(&path[0]) && !ed.selection.contains(&path[1]));
    assert!(ed.selection.len() < ed.sweep_pick_set(id).len() / 2);
    // Only its handles.
    let legs = ed.trim_handles(TOL);
    assert!(legs.iter().all(|h| h.at.x < 400.0), "{legs:?}");
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    click(&mut ed, v(300.0, b.max.y), shift);
    assert_eq!(runs(&ed), [path[0], path[1]].into());
    // The Inspector's edits keep the pick.
    ed.edit_sweeps(&[id], "Miters", |s| s.mitres = false)
        .unwrap();
    assert_eq!(runs(&ed), [path[0], path[1]].into());
    let mut tool = ToolKind::Select.create();
    tool.handle(Input::DoubleClick(Pointer::new(left, TOL)), &mut ed);
    assert_eq!(ed.selection, ed.sweep_pick_set(id));
}

#[test]
fn a_run_is_dragged_by_its_line_square_to_itself() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    ed.selection.clear();
    let was = bounds(&ed, id);
    let from = v(was.min.x, 700.0);
    drag(&mut ed, from, from + v(-120.0, 45.0));
    let now = bounds(&ed, id);
    close(now.min, was.min - v(120.0, 0.0));
    close(now.max, was.max);
    assert_eq!(ed.picked_runs()[&id].len(), 1, "that run is picked");
    // Picked whole, it all goes.
    ed.selection = ed.sweep_pick_set(id);
    let from = v(now.min.x, 500.0);
    drag(&mut ed, from, from + v(33.0, 44.0));
    close(bounds(&ed, id).min, now.min + v(33.0, 44.0));
    close(bounds(&ed, id).max, now.max + v(33.0, 44.0));
}

/// Everything made as it would be made now.
fn up_to_date(ed: &Editor) {
    let mut again = ed.doc.clone();
    let r = drift_geom::sweeps::regenerate(&mut again);
    assert_eq!((r.rebuilt, r.created, r.deleted), (0, 0, 0));
    for (_, s) in ed.doc.sweeps() {
        assert!(
            s.made
                .entities()
                .chain(s.source.clone())
                .all(|e| ed.doc.contains(e))
        );
    }
    let loose = ed
        .doc
        .iter()
        .filter(|(p, e)| e.kind.is_point() && ed.doc.users_of(*p).next().is_none());
    assert_eq!(loose.count(), 0, "no points left over");
}

#[test]
fn a_run_deleted_leaves_the_rest_as_trim() {
    for own in [true, false] {
        for gone in 0..3 {
            let mut ed = Editor::default();
            let id = casing(&mut ed);
            let mut s = ed.doc.sweep(id).unwrap().clone();
            s.own_path = own;
            ed.doc.begin();
            ed.doc.set_sweep(id, s).unwrap();
            ed.commit("Its path");
            let path = ed.doc.sweep(id).unwrap().source.clone();
            let was = ed.doc.clone();
            let b = bounds(&ed, id);
            ed.selection = ed.runs_set(id, &[path[gone]].into());
            ed.delete_selection();
            up_to_date(&ed);
            assert_eq!(ed.doc.contains(path[gone]), !own);
            let left: Vec<SweepId> = ed.doc.sweeps().map(|(id, _)| id).collect();
            assert_eq!(left.len(), if gone == 1 { 2 } else { 1 });
            // On the side it was, capped where it was cut.
            for id in left {
                let now = bounds(&ed, id);
                assert!(now.min.cmpge(b.min - 1e-6).all() && now.max.cmple(b.max + 1e-6).all());
                assert!(now.min.x < -1.0 || now.max.x > 801.0);
                let made = &ed.doc.sweep(id).unwrap().made.curves;
                let caps = made.keys().filter(|p| matches!(p, SweepPart::Cap { .. }));
                assert_eq!(caps.count(), 2);
            }
            ed.undo();
            assert!(ed.doc == was);
        }
    }
}

#[test]
fn a_run_of_a_frame_deleted_leaves_the_other_three() {
    for gone in 0..4 {
        let mut ed = Editor::default();
        let id = drawn(
            &mut ed,
            Starter::Casing,
            &[
                v(0., 0.),
                v(800., 0.),
                v(800., 600.),
                v(0., 600.),
                v(0., 0.),
            ],
        );
        let b = bounds(&ed, id);
        let path = ed.doc.sweep(id).unwrap().source.clone();
        ed.selection = ed.runs_set(id, &[path[gone]].into());
        ed.delete_selection();
        up_to_date(&ed);
        assert_eq!(ed.doc.sweeps().count(), 1);
        assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 3);
        let now = bounds(&ed, id);
        assert!(now.min.cmpge(b.min - 1e-6).all() && now.max.cmple(b.max + 1e-6).all());
        // And the two either side of the middle one of those: a lone run keeps its side.
        let path = ed.doc.sweep(id).unwrap().source.clone();
        ed.selection = ed.runs_set(id, &[path[1]].into());
        ed.delete_selection();
        up_to_date(&ed);
        assert_eq!(ed.doc.sweeps().count(), 2);
        for (id, _) in ed.doc.sweeps() {
            let now = bounds(&ed, id);
            assert!(now.min.cmpge(b.min - 1e-6).all() && now.max.cmple(b.max + 1e-6).all());
        }
    }
}

#[test]
fn a_run_copied_is_trim_of_its_own() {
    for run in 0..3 {
        let mut ed = Editor::default();
        let id = casing(&mut ed);
        let path = ed.doc.sweep(id).unwrap().source.clone();
        ed.selection = ed.runs_set(id, &[path[run]].into());
        let (n, own) = (ed.selection.len(), bounds(&ed, id));
        ed.duplicate_selection();
        assert_eq!(ed.doc.sweeps().count(), 2);
        let copy = ed
            .doc
            .sweeps()
            .map(|(id, _)| id)
            .find(|s| *s != id)
            .unwrap();
        assert_eq!(ed.doc.sweep(copy).unwrap().source.len(), 1);
        let b = bounds(&ed, copy);
        assert!(b.min.cmpge(own.min - 1e-6).all() && b.max.cmple(own.max + 1e-6).all());
        assert!(n >= 4);
        let mut again = ed.doc.clone();
        let r = drift_geom::sweeps::regenerate(&mut again);
        assert_eq!((r.rebuilt, r.created, r.deleted), (0, 0, 0));
    }
}

// ----- Found by a review -----------------------------------------------------------------------

fn pick_run(ed: &mut Editor, id: SweepId, k: usize) -> EntityId {
    let path = ed.doc.sweep(id).unwrap().source.clone();
    ed.selection = ed.runs_set(id, &[path[k]].into());
    path[k]
}

#[test]
fn a_run_mirrored_or_arrayed_is_trim_and_its_path_alone_is_not() {
    for k in 0..3 {
        for how in 0..2 {
            let mut ed = Editor::default();
            let id = casing(&mut ed);
            let run = pick_run(&mut ed, id, k);
            let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
            let made = |ed: &mut Editor, ids: &[EntityId]| {
                if how == 0 {
                    let axis = line(ed, v(2000., 0.), v(2000., 100.));
                    ed.mirror(ids, axis).unwrap();
                } else {
                    ed.linear_array(ids, 2, v(2000.0, 0.0)).unwrap();
                }
            };
            made(&mut ed, &ids);
            assert_eq!(ed.doc.sweeps().count(), 2, "run {k}, {how}");
            up_to_date(&ed);
            let copy = ed.doc.sweeps().last().unwrap();
            assert_eq!(copy.1.source.len(), 1);
            // Square at both its ends: as long as its path, and as wide as the trim.
            let size = bounds(&ed, copy.0);
            let size = size.max - size.min;
            let Some(Shape::Line { a, b }) = ed.doc.shape(run) else {
                panic!("a straight run");
            };
            let wide = ed.doc.sweep(id).unwrap().lines.values().copied();
            let wide = wide.fold(0.0, f64::max);
            assert!((size.max_element() - a.distance(b)).abs() < 1e-6);
            assert!((size.min_element() - wide).abs() < 1e-6);
            made(&mut ed, &[run]);
            assert_eq!(ed.doc.sweeps().count(), 2);
        }
    }
}

#[test]
fn a_live_array_of_a_run_is_of_that_run() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    pick_run(&mut ed, id, 0);
    let ids: BTreeSet<EntityId> = ed.selection.clone();
    let of = |ed: &Editor| -> BTreeSet<EntityId> {
        let a = ed.doc.arrays().next().unwrap().1;
        a.source.iter().copied().collect()
    };
    array(&mut ed, &ids);
    assert_eq!(of(&ed), ids);
    // Of all of it, still all of it.
    ed.undo();
    let all = ed.sweep_pick_set(id);
    array(&mut ed, &all);
    assert_eq!(of(&ed), all);
}

fn array(ed: &mut Editor, ids: &BTreeSet<EntityId>) {
    let ids: Vec<EntityId> = ids.iter().copied().collect();
    let ring = drift_core::ArrayLayout::Circular {
        center: [5000.0.into(), 0.0.into()],
        count: 3.0.into(),
        angle: 360.0.into(),
    };
    let draft = ed.array_draft(&ids, &[], ring, Default::default());
    ed.make_array(draft).unwrap();
}

#[test]
fn a_typed_distance_goes_the_way_trim_is_dragged() {
    for (by, typed, x) in [
        (-30.0, 50.0, -50.0),
        (30.0, 20.0, 20.0),
        (-30.0, -20.0, 20.0),
    ] {
        let mut ed = Editor::default();
        let id = casing(&mut ed);
        let was = bounds(&ed, id);
        let at = outer_leg(&ed).at;
        let mut tool = ToolKind::Select.create();
        let to = Pointer::new(at + v(by, 3.0), TOL);
        tool.handle(
            Input::DragStart(Pointer::new(at, TOL), Modifiers::default()),
            &mut ed,
        );
        tool.handle(Input::Drag(to), &mut ed);
        tool.set_typed([Some(typed), None]);
        tool.handle(Input::Drag(to), &mut ed);
        tool.handle(Input::DragEnd(to, Modifiers::default()), &mut ed);
        close(bounds(&ed, id).min, was.min + v(x, 0.0));
    }
}

#[test]
fn the_edge_on_the_path_picks_and_drags_its_run_and_a_click_again_the_path() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let path = ed.doc.sweep(id).unwrap().source.clone();
    let run = ed.runs_set(id, &[path[0]].into());
    for y in [700.0, 1000.0] {
        ed.selection.clear();
        ed.pick_cycle.reset();
        let mut tool = ToolKind::Select.create();
        let p = Pointer::new(v(0.0, y), TOL);
        tool.handle(Input::Hover(p), &mut ed);
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        assert_eq!(ed.selection, run);
        assert!(ed.selected_midpoints.is_empty());
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        assert_eq!(ed.selection, [path[0]].into());
    }
    ed.pick_cycle.reset();
    ed.selection.clear();
    let was = bounds(&ed, id);
    drag(&mut ed, v(0.0, 800.0), v(-50.0, 890.0));
    close(bounds(&ed, id).min, was.min - v(50.0, 0.0));
    close(bounds(&ed, id).max, was.max);
}

#[test]
fn a_path_line_deleted_takes_its_run_from_all_trim_along_it() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let s = ed.doc.sweep(id).unwrap().clone();
    ed.doc.begin();
    let other = Sweep {
        side: s.side.flipped(),
        ..Sweep::new(s.source.clone(), s.side, s.profile)
    };
    ed.doc.add_sweep(other).unwrap();
    drift_geom::sweeps::regenerate(&mut ed.doc);
    ed.commit("Inside too");
    let was = ed.doc.clone();
    for path_alone in [true, false] {
        let run = pick_run(&mut ed, id, 1);
        if path_alone {
            ed.selection = [run].into();
        }
        ed.delete_selection();
        assert_eq!(ed.doc.sweeps().count(), 4);
        up_to_date(&ed);
        ed.undo();
        assert!(ed.doc == was);
    }
}

#[test]
fn a_run_deleted_goes_while_the_trim_has_no_room() {
    let mut ed = Editor::default();
    let id = drawn(
        &mut ed,
        Starter::Casing,
        &[
            v(0., 0.),
            v(900., 0.),
            v(900., 400.),
            v(300., 400.),
            v(300., 1200.),
        ],
    );
    let path = ed.doc.sweep(id).unwrap().source.clone();
    // The run back comes too near the first for the trim between.
    let points: Vec<EntityId> = ed.doc.defining_points([path[2]]).into_iter().collect();
    let params: Vec<_> = points.iter().flat_map(|p| Param::point(*p)).collect();
    ed.doc.begin();
    ed.drag(&points, v(0.0, -360.0), &params);
    ed.commit("Too near");
    let s = ed.doc.sweep(id).unwrap();
    assert!(!drift_geom::sweeps::can_be_made(&ed.doc, s), "no room");
    let was = ed.doc.clone();
    pick_run(&mut ed, id, 3);
    let gone = ed.selection.clone();
    ed.delete_selection();
    assert!(gone.iter().all(|c| !ed.doc.contains(*c)));
    for (_, s) in ed.doc.sweeps() {
        assert!(
            s.made
                .entities()
                .chain(s.source.clone())
                .all(|e| ed.doc.contains(e))
        );
        assert!(!s.source.contains(&path[3]) && s.source.len() == 3);
    }
    ed.undo();
    assert!(ed.doc == was);
}

#[test]
fn a_miter_is_picked_with_its_two_runs_and_ctrl_takes_a_run_off() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let path = ed.doc.sweep(id).unwrap().source.clone();
    let b = bounds(&ed, id);
    let miter = (v(b.min.x, b.max.y) + v(0.0, 2000.0)) / 2.0;
    ed.selection.clear();
    let ctrl = Modifiers {
        command: true,
        ..Modifiers::default()
    };
    click(&mut ed, miter, ctrl);
    assert_eq!(ed.picked_runs()[&id], [path[0]].into());
    click(&mut ed, miter, ctrl);
    assert!(ed.selection.is_empty());
    let line = ed.doc.sweep(id).unwrap().made.curves[&SweepPart::Mitre {
        after: path[0],
        n: 0,
    }];
    ed.selection = ed.runs_set(id, &[path[0], path[1]].into());
    assert!(ed.selection.contains(&line));
    click(&mut ed, v(400.0, b.max.y), ctrl);
    assert_eq!(ed.selection, ed.runs_set(id, &[path[0]].into()));
}

// ----- One run, changed every other way ----------------------------------------------------------

/// Everything there is of sweeps is there, made as it would be made now.
fn whole(ed: &Editor) {
    let mut again = ed.doc.clone();
    let r = drift_geom::sweeps::regenerate(&mut again);
    assert_eq!((r.rebuilt, r.created, r.deleted), (0, 0, 0));
}

#[test]
fn a_run_put_on_a_layer_or_restyled_stays_so_and_the_rest_as_it_was() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let old = ed.doc.current_layer();
    let layer = ed.add_layer("Trim");
    ed.set_current_layer(old);
    let path = pick_run(&mut ed, id, 0);
    let run = ed.selection.clone();
    let steps = ed.history.recorded();
    ed.move_selection_to_layer(layer);
    assert_eq!(ed.history.recorded(), steps + 1);
    let on = |ed: &Editor, c: EntityId| ed.doc.get(c).unwrap().layer;
    let check = |ed: &Editor| {
        for c in ed.sweep_pick_set(id) {
            assert_eq!(on(ed, c) == layer, run.contains(&c), "{c:?}");
        }
        whole(ed);
    };
    check(&ed);
    assert_eq!(ed.selection, run);
    // Its look too, and both last as the trim is made again.
    let red = drift_core::Appearance {
        color: Some(drift_core::Rgb([200, 0, 0])),
        ..Default::default()
    };
    ed.doc.begin();
    for c in &run {
        ed.doc.set_appearance(*c, red).unwrap();
    }
    ed.commit("Red");
    let from = outer_leg(&ed).at;
    drag(&mut ed, from, from - v(90.0, 0.0));
    ed.edit_sweeps(&[id], "Reveal", |s| s.reveal = drift_core::Amount::new(4.0))
        .unwrap();
    check(&ed);
    for c in ed.sweep_curves(id) {
        assert_eq!(ed.doc.get(c).unwrap().appearance == red, run.contains(&c));
    }
    // A copy of it looks the same; the layer locked holds it, and only it.
    ed.selection = run.clone();
    ed.duplicate_selection();
    let copy = ed.doc.sweeps().last().unwrap().0;
    assert!(
        ed.sweep_curves(copy)
            .iter()
            .all(|c| on(&ed, *c) == layer || {
                // (Its second cap is new: there was a miter there.)
                ed.doc
                    .sweep(copy)
                    .unwrap()
                    .made
                    .curves
                    .iter()
                    .any(|(p, e)| e == c && matches!(p, SweepPart::Cap { .. }))
            })
    );
    ed.undo();
    let shut = drift_core::Layer {
        locked: true,
        ..ed.doc.layer(layer).unwrap().clone()
    };
    ed.doc.begin();
    ed.doc.set_layer(layer, shut);
    ed.commit("Lock");
    let was = bounds(&ed, id);
    ed.selection = ed.sweep_pick_set(id);
    assert!(ed.trim_handles(TOL).is_empty());
    drag(&mut ed, v(was.min.x, 700.0), v(was.min.x - 50.0, 700.0));
    assert!((bounds(&ed, id).min.x - was.min.x).abs() < 1e-6);
    let _ = path;
}

#[test]
fn a_view_that_hides_trim_hides_what_is_cut_from_it() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let crop = Bounds {
        min: v(-500., -500.),
        max: v(3000., 3000.),
    };
    let view = ed
        .doc
        .add_view(drift_core::View::new("Elevation", crop, 10.0));
    // One run picked names the trim, as one thing.
    pick_run(&mut ed, id, 1);
    let things = ed.picked_things();
    assert!(
        things.contains(&drift_core::ViewThing::Sweep(id)),
        "{things:?}"
    );
    assert!(ed.hide_in_view(view, &things, true));
    let seen = |ed: &Editor| {
        let v = ed.doc.view(view).unwrap();
        let out = ed.left_out(&v.hidden_layers, &v.hidden_things);
        let all = ed.doc.sweeps().flat_map(|(id, _)| ed.sweep_curves(id));
        all.filter(|c| !out.hides(*c)).count()
    };
    assert_eq!(seen(&ed), 0);
    ed.delete_selection();
    assert_eq!(ed.doc.sweeps().count(), 2);
    assert_eq!(seen(&ed), 0, "both that are left");
    ed.undo();
    assert_eq!(seen(&ed), 0);
    ed.selection = ed.sweep_pick_set(id);
    assert!(ed.detach_sweeps(&[id]));
    let v = ed.doc.view(view).unwrap();
    let out = ed.left_out(&v.hidden_layers, &v.hidden_things);
    assert!(ed.selection.iter().all(|c| out.hides(*c)));
}

#[test]
fn a_run_is_moved_turned_and_scaled_by_the_keys() {
    use crate::tools::ToolKey;
    for key in [ToolKey::G, ToolKey::R, ToolKey::Scale] {
        for k in 0..3 {
            let mut ed = Editor::default();
            ed.prefs.auto_relations = false;
            let id = {
                ed.choose_trim_profile(TrimProfile::Starter(Starter::Casing));
                let mut tool = ToolKind::Sweep.create();
                for at in [v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)] {
                    let p = Pointer::new(at, TOL);
                    tool.handle(Input::Hover(p), &mut ed);
                    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
                }
                tool.handle(Input::Finish, &mut ed);
                ed.doc.sweeps().last().unwrap().0
            };
            pick_run(&mut ed, id, k);
            let was = ed.doc.clone();
            let mut tool = ToolKind::Select.create();
            let from = Pointer::new(v(1500., 900.), TOL);
            assert!(tool.key(key, Some(&from), &mut ed), "{key:?}");
            let to = Pointer::new(v(1560., 1650.), TOL);
            tool.handle(Input::Hover(to), &mut ed);
            whole(&ed);
            assert!(tool.cancel(&mut ed));
            assert!(ed.doc == was, "{key:?} {k}");
            assert!(tool.key(key, Some(&from), &mut ed));
            tool.handle(Input::Hover(to), &mut ed);
            tool.handle(Input::Click(to, Modifiers::default()), &mut ed);
            assert!(ed.doc != was, "{key:?} {k}");
            whole(&ed);
            ed.undo();
            assert!(ed.doc == was);
        }
    }
}

#[test]
fn undo_in_the_middle_of_a_drag_and_other_edits_leave_it_sound() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let at = outer_leg(&ed).at;
    drag(&mut ed, at, at - v(50.0, 0.0));
    let was = ed.doc.clone();
    let at = outer_leg(&ed).at;
    let mut tool = ToolKind::Select.create();
    tool.handle(
        Input::DragStart(Pointer::new(at, TOL), Modifiers::default()),
        &mut ed,
    );
    tool.handle(Input::Drag(Pointer::new(at - v(40.0, 0.0), TOL)), &mut ed);
    // (As the app does: what is half done is called off first.)
    assert!(tool.cancel(&mut ed));
    assert!(ed.doc == was);
    ed.undo();
    tool.handle(Input::Drag(Pointer::new(at - v(80.0, 0.0), TOL)), &mut ed);
    tool.handle(
        Input::DragEnd(Pointer::new(at, TOL), Modifiers::default()),
        &mut ed,
    );
    whole(&ed);
    assert_eq!(ed.doc.sweeps().count(), 1);
    assert!(ed.doc.sweep(id).is_some());
}

#[test]
fn a_run_detached_is_all_of_it_and_its_temporary_dimensions_do_no_harm() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    pick_run(&mut ed, id, 0);
    let dims = ed.temp_dims();
    assert!(dims.len() < 20);
    let all = ed.sweep_curves(id);
    assert!(ed.detach_sweeps(&[id]));
    assert!(!ed.doc.has_sweeps());
    assert!(all.iter().all(|c| ed.doc.contains(*c)));
}

#[test]
fn align_turns_a_free_run_and_takes_a_group_or_a_wall_with_its_trim() {
    // Turned: a free run goes flush with a slanted line.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let mut tool = ToolKind::Sweep.create();
    ed.choose_trim_profile(TrimProfile::Starter(Starter::Casing));
    for at in [v(0., 0.), v(0., 2000.), v(800., 2000.)] {
        let p = Pointer::new(at, TOL);
        tool.handle(Input::Hover(p), &mut ed);
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    }
    tool.handle(Input::Finish, &mut ed);
    let id = ed.doc.sweeps().last().unwrap().0;
    let on = line(&mut ed, v(-400., 0.), v(-300., 2000.));
    let (on, outer) = (edge(&ed, on), under(&ed, v(bounds(&ed, id).min.x, 700.0)));
    assert_eq!(ed.align(&on, &outer, Ask::default()), Ok(Aligned::Moved));
    let Source::Entity(moved) = outer.of else {
        panic!()
    };
    let now = edge(&ed, moved);
    let u = (on.b - on.a).normalize();
    for p in [now.a, now.b] {
        assert!(u.perp_dot(p - on.a).abs() < 1e-6, "on the line");
    }
    whole(&ed);
    // In a group: the group goes, as by any other line of it.
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let near = line(&mut ed, v(100., 100.), v(100., 300.));
    ed.selection = ed.sweep_pick_set(id);
    ed.selection.insert(near);
    ed.make_group().unwrap();
    let on = line(&mut ed, v(-400., 0.), v(-400., 900.));
    let on = edge(&ed, on);
    let was = bounds(&ed, id);
    let outer = under(&ed, v(was.min.x, 700.0));
    assert_eq!(ed.align(&on, &outer, Ask::default()), Ok(Aligned::Moved));
    close(bounds(&ed, id).min, v(-400.0, was.min.y));
    close(bounds(&ed, id).max, was.max + v(-400.0 - was.min.x, 0.0));
    whole(&ed);
}

#[test]
fn trim_being_moved_is_not_caught_by_its_own_lines() {
    use crate::tools::ToolKey;
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    ed.duplicate_selection();
    let copy = ed.doc.sweeps().last().unwrap().0;
    assert_ne!(copy, id);
    assert_eq!(
        ed.selection,
        ed.sweep_pick_set(copy),
        "copied, it is picked"
    );
    ed.undo();
    ed.selection = ed.sweep_pick_set(id);
    let x = bounds(&ed, id).min.x;
    let mut tool = ToolKind::Select.create();
    assert!(tool.key(ToolKey::G, Some(&Pointer::new(v(x, 500.0), TOL)), &mut ed));
    // Resting on a line of it, and a little off one: where it is once, it is.
    for at in [
        v(x, 500.0),
        v(x + 3.0, 503.0),
        v(3.0, 900.0),
        v(x - 2.0, 700.0),
    ] {
        let mut places = Vec::new();
        for _ in 0..4 {
            let options = SnapOptions {
                tolerance: TOL,
                grid: None,
                from: None,
            };
            let mut p = Pointer::new(at, TOL);
            p.snap = ed.index.snap(at, options, |c| tool.snap_excludes(&ed, c));
            assert!(p.snap.is_none(), "{at}: caught on itself");
            tool.handle(Input::Hover(p), &mut ed);
            places.push(bounds(&ed, id).min);
        }
        assert!(places.iter().all(|p| *p == places[0]), "{places:?}");
    }
    assert!(tool.cancel(&mut ed));
}
