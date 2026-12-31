//! A drawing with a sweep in it, opened and edited round: it is picked and deleted whole, its
//! lines are never edited by themselves, and it never names a block or a type that isn't there.

use drift_core::blocks::{AS_DRAWN, ValueSet};
use drift_core::{
    Block, BlockItem, Constraint, DVec2, Document, LineKind, Shape, Side, Sweep, SweepId,
};

use super::*;
use crate::walls::Op;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A flat casing `w` wide: a sketch, with a type 20 wider.
fn casing(w: f64) -> Block {
    let face = |w| {
        vec![BlockItem {
            shape: Shape::Line {
                a: v(0.0, 10.0),
                b: v(w, 10.0),
            },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        }]
    };
    let mut sketch = Document::new();
    let ends = [v(0.0, 10.0), v(w, 10.0)].map(|p| sketch.add_point(p));
    sketch.add_line(ends[0], ends[1]).unwrap();
    let wide = ValueSet {
        name: "Wide".into(),
        items: face(w + 20.0),
        ..ValueSet::default()
    };
    Block {
        name: "Casing".into(),
        items: face(w),
        profile: true,
        sketch: Some(sketch.into()),
        sets: [(1, wide)].into(),
        ..Block::default()
    }
}

/// Jambs and a head with a wide casing round them, open in the editor.
fn cased() -> (Editor, SweepId, Vec<EntityId>) {
    let mut doc = Document::new();
    let block = doc.add_block(casing(60.0));
    let p = [v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)].map(|p| doc.add_point(p));
    let path: Vec<EntityId> = (0..3)
        .map(|k| doc.add_line(p[k], p[k + 1]).unwrap())
        .collect();
    let mut s = Sweep::new(path.clone(), Side::Left, block);
    s.set = 1;
    let id = doc.add_sweep(s).unwrap();
    drift_geom::sweeps::regenerate(&mut doc);
    let ed = Editor::new(doc);
    assert!(!ed.out.has_message());
    (ed, id, path)
}

fn line(ed: &Editor, id: SweepId) -> EntityId {
    *ed.sweep_pick_set(id).first().unwrap()
}

#[test]
fn a_click_on_a_line_picks_the_sweep_and_delete_takes_it_whole() {
    let (mut ed, id, path) = cased();
    let all = ed.sweep_pick_set(id);
    assert_eq!(all.len(), 2 * 3 + 2 + 2);
    assert_eq!(ed.pick_set(line(&ed, id)), all);
    assert_eq!(ed.pick_sets([line(&ed, id)]), all);
    ed.selection = [line(&ed, id)].into();
    ed.expand_groups();
    assert_eq!(ed.selection, all);
    let was = ed.doc.clone();
    ed.delete_selection();
    assert!(!ed.doc.has_sweeps());
    assert!(all.iter().all(|e| !ed.doc.contains(*e)));
    assert!(path.iter().all(|e| ed.doc.contains(*e)));
    ed.undo();
    assert!(ed.doc == was);
}

#[test]
fn its_lines_are_not_edited_by_themselves() {
    let (mut ed, id, path) = cased();
    let made = line(&ed, id);
    assert!(ed.is_made(made) && ed.only_follows(made) && !ed.is_made(path[0]));
    for op in [
        Op::Cut,
        Op::Round,
        Op::Construction,
        Op::MakeWalls,
        Op::Move,
    ] {
        assert!(!ed.guard_owned(&[made], op), "{op:?}");
        assert_eq!(ed.out.notice.take().as_deref(), Some(FOLLOWS));
        assert!(ed.guard_owned(&path, op), "{op:?}");
    }
    let level = Constraint::Horizontal { line: made };
    assert_eq!(ed.refused_on_walls(&level).as_deref(), Some(FOLLOWS));
    assert!(ed.only_offset_pieces(&[made]));
    assert_eq!(ed.without_offset_pieces(&[made, path[0]]), [path[0]]);
    assert!(ed.offset(made, 10.0, v(-500.0, 0.0)).is_err());
}

#[test]
fn detached_its_lines_are_plain_and_picked() {
    let (mut ed, id, _) = cased();
    let all = ed.sweep_pick_set(id);
    assert!(ed.detach_sweeps(&[id]));
    assert!(!ed.doc.has_sweeps() && ed.selection == all);
    assert!(!ed.is_made(*all.first().unwrap()));
    ed.undo();
    assert_eq!(ed.sweep_pick_set(id), all);
}

#[test]
fn opening_puts_back_what_an_older_build_edited() {
    let (ed, id, _) = cased();
    let mut doc = ed.doc.clone();
    let made = doc.sweep(id).unwrap().made.clone();
    let p = *made.points.values().next().unwrap();
    let was = doc.point(p).unwrap();
    doc.set_point(p, v(-900.0, 40.0)).unwrap();
    let ed = Editor::new(doc);
    assert_eq!(ed.doc.point(p).unwrap(), was);
    let notice = ed.out.info.clone().unwrap_or_default();
    assert!(notice.contains("Sweeps were repaired"), "{notice}");
}

#[test]
fn purging_keeps_a_profile_in_use() {
    let (mut ed, id, _) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    assert!(!ed.unused_blocks().contains(&profile));
    assert_eq!(ed.purge_unused_blocks(), 0);
    // Deleted by name, its sweeps are detached.
    let all = ed.sweep_pick_set(id);
    ed.delete_block(profile).unwrap();
    assert!(!ed.doc.has_sweeps() && all.iter().all(|e| ed.doc.contains(*e)));
    ed.undo();
    assert_eq!(ed.doc.sweep(id).unwrap().profile, profile);
}

#[test]
fn a_type_deleted_gives_the_one_that_takes_its_place() {
    let (mut ed, id, _) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    let mut b = ed.doc.block(profile).unwrap().clone();
    let mut other = b.sets[&1].clone();
    other.name = "Wider".into();
    b.sets.insert(2, other);
    ed.doc.set_block(profile, b);
    ed.delete_type(profile, 1, Some(2)).unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().set, 2);
    ed.undo();
    assert_eq!(ed.doc.sweep(id).unwrap().set, 1);
    ed.delete_type(profile, 1, None).unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().set, AS_DRAWN);
}

#[test]
fn it_is_no_overlap_of_its_path() {
    let (mut ed, id, _) = cased();
    // (The first line of the casing is on the path.)
    ed.sync();
    assert!(ed.overlapping().is_empty(), "{:?}", ed.overlapping());
    ed.detach_sweeps(&[id]);
    ed.sync();
    assert_eq!(ed.overlapping().len(), 3);
}

#[test]
fn neither_its_lines_nor_its_path_are_used_up_as_walls() {
    let (mut ed, id, _) = cased();
    let was = ed.doc.clone();
    let all: Vec<EntityId> = ed.doc.iter().map(|(e, _)| e).collect();
    let _ = ed.walls_from_lines(&all);
    assert!(ed.doc.sweep(id).is_some() && ed.doc == was);
}

#[test]
fn a_shape_it_follows_is_not_combined() {
    let mut doc = Document::new();
    let block = doc.add_block(casing(60.0));
    let mut rectangle = |x: f64| -> Vec<EntityId> {
        let p =
            [v(x, 0.), v(x, 500.), v(x + 500., 500.), v(x + 500., 0.)].map(|p| doc.add_point(p));
        (0..4)
            .map(|k| doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
            .collect()
    };
    let (one, two) = (rectangle(0.0), rectangle(300.0));
    doc.add_sweep(Sweep::new(one.clone(), Side::Left, block))
        .unwrap();
    drift_geom::sweeps::regenerate(&mut doc);
    let mut ed = Editor::new(doc);
    ed.selection = one.into_iter().chain(two).collect();
    let was = ed.doc.clone();
    let said = ed.combine_shapes(drift_geom::combine::Op::Add);
    assert!(said.is_err_and(|e| e.contains("sweep")));
    assert!(ed.doc == was);
}

#[test]
fn hidden_in_a_view_its_lines_stay_hidden_when_its_profile_goes() {
    let (mut ed, id, _) = cased();
    let view = drift_core::View::new(
        "Elevation",
        drift_core::Bounds {
            min: DVec2::ZERO,
            max: DVec2::splat(500.0),
        },
        10.0,
    );
    let view = ed.doc.add_view(view);
    ed.doc.hide_thing(view, ViewThing::Sweep(id), true);
    let all = ed.sweep_pick_set(id);
    let profile = ed.doc.sweep(id).unwrap().profile;
    ed.delete_block(profile).unwrap();
    let hidden = &ed.doc.view(view).unwrap().hidden_things;
    assert!(all.iter().all(|c| hidden.contains(&ViewThing::Curve(*c))));
}

#[test]
fn what_an_older_build_made_of_its_lines_follows_what_is_put_back() {
    let (ed, id, path) = cased();
    let mut doc = ed.doc.clone();
    let line = ed.doc.sweep(id).unwrap().made.curves.iter();
    let line = *line
        .filter(|(k, _)| {
            matches!(k, drift_core::SweepPart::Along { line: 1, of, .. } if *of == path[0])
        })
        .map(|(_, c)| c)
        .next()
        .unwrap();
    let offset = drift_core::Offset::new(vec![line], Side::Left, 50.0);
    let offset = doc.add_offset(offset).unwrap();
    drift_geom::offsets::regenerate(&mut doc);
    // The path moved there: the sweep didn't follow.
    for p in doc.get(path[0]).unwrap().kind.ends().unwrap() {
        let at = doc.point(p).unwrap();
        doc.set_point(p, at - v(300.0, 0.0)).unwrap();
    }
    let ed = Editor::new(doc);
    let piece = *(ed.doc.offset(offset).unwrap().made.curves.values())
        .next()
        .unwrap();
    let x = |c: EntityId| ed.doc.shape(c).unwrap().bounds().min.x;
    assert!((x(line) - x(piece) - 50.0).abs() < 1e-6);
}

// ----- Following edits ------------------------------------------------------------------------

/// Making every sweep again changes nothing: they are as their paths and profiles have them.
#[track_caller]
fn up_to_date(ed: &Editor) {
    let mut doc = ed.doc.clone();
    let r = drift_geom::sweeps::regenerate(&mut doc);
    assert!(!r.changed && r.notices.is_empty(), "{r:?}");
    assert!(ed.doc.sweeps().all(|(_, s)| !s.made.is_empty()));
}

fn ends(ed: &Editor, c: EntityId) -> [EntityId; 2] {
    ed.doc.get(c).unwrap().kind.ends().unwrap()
}

/// How far across the casing is, by its cap at the foot of the first jamb.
fn width(ed: &Editor, id: SweepId) -> f64 {
    let made = &ed.doc.sweep(id).unwrap().made.curves;
    let cap = made[&drift_core::SweepPart::Cap { last: false }];
    ed.doc.shape(cap).unwrap().length()
}

#[test]
fn it_follows_its_path_in_the_same_step() {
    let (mut ed, id, path) = cased();
    let was = ed.doc.clone();
    let made = ed.sweep_pick_set(id);
    let steps = ed.history.recorded();
    ed.doc.begin();
    ed.doc
        .set_point(ends(&ed, path[1])[1], v(900.0, 2100.0))
        .unwrap();
    assert!(ed.commit("Move"));
    up_to_date(&ed);
    assert_eq!(ed.sweep_pick_set(id), made, "the same curves, moved");
    assert_eq!(ed.history.recorded(), steps + 1);
    ed.undo();
    assert!(ed.doc == was);
    ed.redo();
    up_to_date(&ed);
}

#[test]
fn it_goes_along_with_every_frame_of_a_drag() {
    let (mut ed, _, path) = cased();
    // The head level and 800 long, the jambs upright: a drag solves.
    ed.doc.begin();
    for (c, level) in [(path[0], false), (path[1], true), (path[2], false)] {
        let relation = if level {
            Constraint::Horizontal { line: c }
        } else {
            Constraint::Vertical { line: c }
        };
        ed.doc.add_constraint(relation).unwrap();
    }
    let [a, b] = ends(&ed, path[1]);
    let wide = Constraint::Distance { a, b, value: 800.0 };
    ed.doc.add_constraint(wide).unwrap();
    assert!(ed.commit("Relate"));
    let was = ed.doc.clone();
    // One corner, then the whole path.
    let all: Vec<EntityId> = path.iter().flat_map(|c| ends(&ed, *c)).collect();
    for ids in [vec![a], all] {
        let mut ids = ids;
        ids.sort_unstable();
        ids.dedup();
        let dragged: Vec<_> = ids
            .iter()
            .flat_map(|p| drift_solver::Param::point(*p))
            .collect();
        ed.doc.begin();
        for k in 1..=6 {
            let by = v(20.0, 35.0) * f64::from(k);
            assert!(ed.drag(&ids, by, &dragged));
            up_to_date(&ed);
            // (The index has the trim where it is, to pick and snap to.)
            for c in ed.doc.generated_entities() {
                assert_eq!(ed.index.shape(c).copied(), ed.doc.shape(c));
            }
        }
        assert!(ed.commit("Drag"));
        up_to_date(&ed);
        ed.undo();
        assert!(ed.doc == was);
    }
}

#[test]
fn a_drag_lands_where_it_does_without_the_sweep() {
    let run = |swept: bool| {
        let (mut ed, id, path) = cased();
        if !swept {
            ed.doc.begin();
            let all = ed.sweep_curves(id);
            ed.doc.delete(all);
            ed.commit("Delete");
        }
        ed.doc.begin();
        let [a, b] = ends(&ed, path[1]);
        let long = Constraint::Distance { a, b, value: 800.0 };
        ed.doc.add_constraint(long).unwrap();
        ed.doc
            .add_constraint(Constraint::Vertical { line: path[2] })
            .unwrap();
        ed.commit("Relate");
        ed.doc.begin();
        let dragged = drift_solver::Param::point(a).to_vec();
        for k in 1..=5 {
            assert!(ed.drag(&[a], v(-30.0, 25.0) * f64::from(k), &dragged));
        }
        ed.commit("Drag");
        path.iter()
            .flat_map(|c| ends(&ed, *c))
            .map(|p| ed.doc.point(p).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn it_follows_its_profile_and_its_type() {
    let (mut ed, id, _) = cased();
    assert_eq!(width(&ed, id), 80.0);
    let profile = ed.doc.sweep(id).unwrap().profile;
    ed.doc.begin();
    ed.doc.set_block(profile, casing(100.0));
    assert!(ed.commit("Edit block"));
    assert_eq!(width(&ed, id), 120.0);
    up_to_date(&ed);
    ed.delete_type(profile, 1, None).unwrap();
    assert_eq!(width(&ed, id), 100.0);
    ed.undo();
    ed.undo();
    assert_eq!(width(&ed, id), 80.0);
}

#[test]
fn a_reveal_follows_its_variable_on_the_slider_too() {
    let (mut ed, id, _) = cased();
    let gap = ed
        .add_variable("gap", "5 mm", drift_core::Kind::Length)
        .unwrap();
    ed.doc.begin();
    let mut s = ed.doc.sweep(id).unwrap().clone();
    s.reveal = drift_core::Amount {
        value: 10.0,
        expr: Some("gap * 2".into()),
    };
    ed.doc.set_sweep(id, s).unwrap();
    assert!(ed.commit("Reveal"));
    let inner = |ed: &Editor| {
        let cap = drift_core::SweepPart::Cap { last: false };
        let cap = ed.doc.sweep(id).unwrap().made.curves[&cap];
        -ed.doc.shape(cap).unwrap().bounds().max.x
    };
    assert_eq!(inner(&ed), 10.0);
    ed.set_variable(gap, "15 mm").unwrap();
    assert_eq!(inner(&ed), 30.0);
    up_to_date(&ed);
    for value in [20.0, 25.0, 12.0] {
        assert!(ed.scrub_variable(gap, value));
        assert!((inner(&ed) - 2.0 * value).abs() < 1e-9);
    }
    ed.end_scrub();
    assert!((inner(&ed) - 24.0).abs() < 1e-9);
    up_to_date(&ed);
}

#[test]
fn a_corner_rounded_is_run_round() {
    let (mut ed, id, path) = cased();
    ed.fillet(ends(&ed, path[1])[0], 200.0).unwrap();
    up_to_date(&ed);
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!(s.source.len(), 4, "the round is part of the path");
    let mitres = s.made.curves.keys();
    let mitres = mitres.filter(|k| matches!(k, drift_core::SweepPart::Mitre { .. }));
    assert_eq!(mitres.count(), 1);
}

#[test]
fn too_wide_for_its_path_it_stays_as_it_was_and_says_so() {
    let (mut ed, id, path) = cased();
    ed.doc.begin();
    let mut s = ed.doc.sweep(id).unwrap().clone();
    s.side = Side::Right;
    ed.doc.set_sweep(id, s).unwrap();
    assert!(ed.commit("Turn in"));
    up_to_date(&ed);
    let cap = |ed: &Editor| {
        let made = &ed.doc.sweep(id).unwrap().made.curves;
        ed.doc
            .shape(made[&drift_core::SweepPart::Cap { last: true }])
    };
    let was = cap(&ed);
    // The opening 100 wide, for 80 of casing either side.
    let [_, top] = ends(&ed, path[1]);
    let foot = ends(&ed, path[2])[1];
    ed.doc.begin();
    ed.doc.set_point(top, v(100.0, 2000.0)).unwrap();
    ed.doc.set_point(foot, v(100.0, 0.0)).unwrap();
    assert!(ed.commit("Narrow"), "the edit itself goes ahead");
    let said = ed.out.notice.take().unwrap_or_default();
    assert!(said.contains("too wide"), "{said}");
    assert_eq!(cap(&ed), was);
    // Widened again, it follows again.
    ed.doc.begin();
    ed.doc.set_point(top, v(500.0, 2000.0)).unwrap();
    ed.doc.set_point(foot, v(500.0, 0.0)).unwrap();
    assert!(ed.commit("Widen"));
    up_to_date(&ed);
    assert!(!ed.out.has_message());
}

#[test]
fn one_along_an_offset_follows_what_the_offset_does() {
    let (mut ed, id, path) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    let x = ed.offset(path[0], 300.0, v(-900.0, 100.0)).unwrap();
    ed.doc.begin();
    let along = ed.offset_curves(x);
    let along = drift_geom::offsets::chain_through(&ed.doc, along[0]).0;
    let along = along.into_iter().map(|c| c.0).collect();
    ed.doc
        .add_sweep(Sweep::new(along, Side::Left, profile))
        .unwrap();
    assert!(ed.commit("Sweep"));
    up_to_date(&ed);
    let p = ends(&ed, path[0])[1];
    ed.doc.begin();
    let dragged = drift_solver::Param::point(p).to_vec();
    assert!(ed.drag(&[p], v(-40.0, 60.0), &dragged));
    up_to_date(&ed);
    assert!(ed.commit("Drag"));
    up_to_date(&ed);
}

// ----- Copies ---------------------------------------------------------------------------------

/// The trim on a layer of its own, thick; the path not.
fn trimmed() -> (Editor, SweepId, Vec<EntityId>, drift_core::LayerId) {
    let (mut ed, id, path) = cased();
    ed.doc.begin();
    let layer = ed.doc.add_layer(drift_core::Layer::new("Trim"));
    for c in ed.sweep_curves(id) {
        ed.doc.set_entity_layer(c, layer).unwrap();
        let look = drift_core::Appearance {
            weight: Some(drift_core::LineWeight(70)),
            ..Default::default()
        };
        ed.doc.set_appearance(c, look).unwrap();
    }
    assert!(ed.commit("Layer"));
    (ed, id, path, layer)
}

fn the_other(ed: &Editor, id: SweepId) -> SweepId {
    let mut others = ed.doc.sweeps().map(|(s, _)| s).filter(|s| *s != id);
    let other = others.next().unwrap();
    assert!(others.next().is_none());
    other
}

#[track_caller]
fn looks_as_trim(ed: &Editor, id: SweepId, layer: drift_core::LayerId) {
    for c in ed.sweep_curves(id) {
        let e = ed.doc.get(c).unwrap();
        assert_eq!(
            (e.layer, e.appearance.weight),
            (layer, Some(drift_core::LineWeight(70)))
        );
    }
}

#[test]
fn copied_with_its_path_it_is_a_sweep_that_looks_the_same() {
    let (mut ed, id, path, layer) = trimmed();
    let count = ed.doc.len();
    ed.selection = path.iter().copied().chain(ed.sweep_curves(id)).collect();
    ed.duplicate_selection();
    let copy = the_other(&ed, id);
    up_to_date(&ed);
    looks_as_trim(&ed, copy, layer);
    assert_eq!(ed.doc.len(), 2 * count, "nothing twice");
    // Each goes its own way.
    let c = ed.doc.sweep(copy).unwrap().source[1];
    ed.doc.begin();
    ed.doc
        .set_point(ends(&ed, c)[1], v(1500.0, 2300.0))
        .unwrap();
    assert!(ed.commit("Move"));
    up_to_date(&ed);
    assert_eq!(width(&ed, id), width(&ed, copy));
}

#[test]
fn copied_without_its_path_it_is_plain_lines() {
    let (mut ed, id, _) = cased();
    ed.selection = ed.sweep_pick_set(id);
    let had = ed.selection.len();
    ed.duplicate_selection();
    assert_eq!(ed.doc.sweeps().count(), 1);
    assert_eq!(ed.selection.len(), had);
    assert!(ed.selection.iter().all(|c| !ed.is_made(*c)));
}

#[test]
fn mirrored_and_arrayed_with_its_path_it_is_on_the_right_side() {
    let (mut ed, id, path, layer) = trimmed();
    ed.doc.begin();
    let axis = [v(2000.0, 0.0), v(2000.0, 500.0)].map(|p| ed.doc.add_point(p));
    let axis = ed.doc.add_line(axis[0], axis[1]).unwrap();
    ed.commit("Axis");
    let all: Vec<EntityId> = path.iter().copied().chain(ed.sweep_curves(id)).collect();
    ed.mirror(&all, axis).unwrap();
    let image = the_other(&ed, id);
    up_to_date(&ed);
    looks_as_trim(&ed, image, layer);
    let extent = |ed: &Editor, s: SweepId| {
        let mut b = drift_core::Bounds::EMPTY;
        for c in ed.sweep_curves(s) {
            let shape = ed.doc.shape(c).unwrap().bounds();
            b.include(shape.min);
            b.include(shape.max);
        }
        (b.min, b.max)
    };
    // (80 outside the opening, which is now from 3200 to 4000.)
    let (min, max) = extent(&ed, image);
    assert!((min - v(3120.0, 0.0)).length() < 1e-6 && (max - v(4080.0, 2080.0)).length() < 1e-6);
    ed.undo();
    ed.linear_array(&all, 3, v(3000.0, 0.0)).unwrap();
    assert_eq!(ed.doc.sweeps().count(), 3);
    up_to_date(&ed);
}

#[test]
fn pasted_into_another_drawing_it_brings_its_profile() {
    let (mut ed, id, path, _) = trimmed();
    let gap = drift_core::Kind::Length;
    ed.add_variable("gap", "5 mm", gap).unwrap();
    ed.doc.begin();
    let mut s = ed.doc.sweep(id).unwrap().clone();
    s.reveal = drift_core::Amount {
        value: 5.0,
        expr: Some("gap".into()),
    };
    ed.doc.set_sweep(id, s).unwrap();
    ed.commit("Reveal");
    ed.selection = path.iter().copied().chain(ed.sweep_curves(id)).collect();
    let text = ed.copy_selection().unwrap();
    let mut other = Editor::default();
    other.paste(&text, None).unwrap();
    let (copy, s) = other.doc.sweeps().next().unwrap();
    let block = other.doc.block(s.profile).unwrap();
    assert_eq!((block.name.as_str(), s.set), ("Casing", 1));
    // (It has no such variable: the size stays, and that is said.)
    assert_eq!((s.reveal.value, &s.reveal.expr), (5.0, &None));
    assert_eq!(width(&other, copy), 80.0);
    let trim = other
        .doc
        .layers()
        .find(|(_, l)| l.name == "Trim")
        .unwrap()
        .0;
    looks_as_trim(&other, copy, trim);
    up_to_date(&other);
}

#[test]
fn a_path_drawn_for_it_is_picked_moved_and_deleted_with_it() {
    let (mut ed, id, path) = cased();
    ed.doc.begin();
    let s = ed.doc.sweep(id).unwrap().clone();
    let own = Sweep {
        own_path: true,
        ..s
    };
    ed.doc.set_sweep(id, own).unwrap();
    ed.commit("Own path");
    let trim = *ed.sweep_curves(id).first().unwrap();
    ed.selection = ed.pick_set(trim);
    assert!(path.iter().all(|c| ed.selection.contains(c)));
    assert_eq!(
        ed.pick_set(path[0]),
        [path[0]].into(),
        "its path can be picked alone"
    );
    let at = |ed: &Editor| ed.doc.shape(trim).unwrap().bounds().min;
    let was = at(&ed);
    let points: Vec<EntityId> = ed
        .doc
        .defining_points(path.iter().copied())
        .into_iter()
        .collect();
    let dragged: Vec<_> = points
        .iter()
        .flat_map(|p| drift_solver::Param::point(*p))
        .collect();
    ed.doc.begin();
    assert!(ed.drag(&points, v(50.0, 70.0), &dragged));
    assert!(ed.commit("Move"));
    assert!((at(&ed) - was - v(50.0, 70.0)).length() < 1e-9);
    up_to_date(&ed);
    ed.selection = ed.pick_set(trim);
    ed.duplicate_selection();
    assert_eq!(ed.doc.sweeps().count(), 2);
    ed.undo();
    ed.selection = ed.pick_set(trim);
    ed.delete_selection();
    assert!(!ed.doc.has_sweeps() && path.iter().all(|c| !ed.doc.contains(*c)));
}
