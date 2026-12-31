//! Handles of a picked sweep: on the trim, and what a drag of each does; and trim lined up by
//! the Align tool.

use drift_core::{Bounds, EntityKind};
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
fn a_free_corner_is_dragged_by_its_path_and_escape_puts_it_back() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let id = drawn(
        &mut ed,
        Starter::Casing,
        &[v(0., 0.), v(300., 900.), v(900., 1000.)],
    );
    // Its runs turn as the corner goes: only the path's own point is sure to land.
    let corners: Vec<_> = (ed.trim_handles(TOL).into_iter())
        .filter(|h| h.spot == TrimSpot::Corner)
        .collect();
    assert_eq!(corners.len(), 1);
    close(corners[0].at, v(300., 900.));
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

#[test]
fn along_a_path_that_is_there_it_has_no_handles() {
    let mut ed = Editor::default();
    let id = casing(&mut ed);
    let mut s = ed.doc.sweep(id).unwrap().clone();
    s.own_path = false;
    ed.doc.begin();
    ed.doc.set_sweep(id, s).unwrap();
    ed.commit("Not its own");
    ed.selection = ed.sweep_pick_set(id);
    assert!(ed.trim_handles(TOL).is_empty());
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
