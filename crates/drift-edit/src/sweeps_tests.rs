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

// ----- Found by trying to break it --------------------------------------------------------------

/// A line, an arc run smoothly into, and a line, with or without a casing, and what holds them.
fn rounded(swept: bool, relate: impl Fn(&mut Document, [EntityId; 5])) -> (Editor, Vec<EntityId>) {
    let mut doc = Document::new();
    let block = doc.add_block(casing(60.0));
    let [a, b, c, d, m] = [
        v(0., 0.),
        v(0., 800.),
        v(200., 1000.),
        v(1000., 1000.),
        v(200., 800.),
    ]
    .map(|p| doc.add_point(p));
    let path = vec![
        doc.add_line(a, b).unwrap(),
        doc.add_arc(m, c, b).unwrap(),
        doc.add_line(c, d).unwrap(),
    ];
    relate(&mut doc, [a, b, c, d, m]);
    if swept {
        doc.add_sweep(Sweep::new(path, Side::Left, block)).unwrap();
        drift_geom::sweeps::regenerate(&mut doc);
    }
    (Editor::new(doc), vec![a, b, c, d, m])
}

/// Drag `ids` by each of `steps` (from where the drag began) and commit: whether each frame went,
/// and where the path's points are after it.
fn dragged(
    ed: &mut Editor,
    ids: &[EntityId],
    steps: &[DVec2],
    points: &[EntityId],
) -> Vec<(bool, Vec<DVec2>)> {
    let params: Vec<_> = (ids.iter())
        .flat_map(|p| drift_solver::Param::point(*p))
        .collect();
    let at = |ed: &Editor| points.iter().map(|p| ed.doc.point(*p).unwrap()).collect();
    ed.doc.begin();
    let mut out = Vec::new();
    for by in steps {
        let went = ed.drag(ids, *by, &params);
        out.push((went, at(ed)));
        if ed.doc.has_sweeps() {
            let mut doc = ed.doc.clone();
            assert!(!drift_geom::sweeps::regenerate(&mut doc).changed);
        }
    }
    let went = ed.commit("Drag");
    out.push((went, at(ed)));
    out
}

#[test]
fn a_rounded_path_is_dragged_as_it_is_without_the_sweep() {
    let mut x = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = |to: f64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1_u64 << 53) as f64 * to
    };
    for case in 0..120 {
        let which = case % 6;
        let relate = |doc: &mut Document, [a, b, c, d, _]: [EntityId; 5]| {
            let mut hold = |c| {
                doc.add_constraint(c).unwrap();
            };
            if which % 2 == 1 {
                hold(Constraint::VerticalPoints { a, b });
            }
            if which >= 2 {
                hold(Constraint::Distance {
                    a: c,
                    b: d,
                    value: 800.0,
                });
            }
            if which >= 4 {
                hold(Constraint::HorizontalPoints { a: c, b: d });
            }
        };
        let step = v(random(60.0) - 30.0, random(60.0) - 30.0);
        // (Out and back.)
        let steps: Vec<DVec2> = [1., 2., 3., 4., 3., 2., 1., 0.].map(|k| step * k).to_vec();
        let pick = random(6.0) as usize;
        let run = |swept: bool| {
            let (mut ed, points) = rounded(swept, relate);
            let ids = match points.get(pick) {
                Some(p) => vec![*p],
                None => points.clone(),
            };
            dragged(&mut ed, &ids, &steps, &points)
        };
        assert_eq!(
            run(true),
            run(false),
            "case {case}, point {pick}, by {step}"
        );
    }
}

#[test]
fn what_is_tied_to_its_path_goes_as_it_does_without_the_sweep() {
    // A circle touching the path, and a line held on the circle.
    let run = |swept: bool, by: DVec2| {
        let (mut ed, path) = {
            let (ed, _, path) = cased();
            (ed, path)
        };
        ed.doc.begin();
        if !swept {
            let all = ed.doc.generated_entities();
            ed.doc.delete(all);
        }
        let m = ed.doc.add_point(v(300.0, 900.0));
        let ring = ed.doc.add_circle(m, 300.0).unwrap();
        let [p, q] = [v(600.0, 900.0), v(700.0, 300.0)].map(|p| ed.doc.add_point(p));
        ed.doc.add_line(p, q).unwrap();
        for c in [
            Constraint::Tangent {
                a: path[0],
                b: ring,
            },
            Constraint::PointOnCurve {
                point: p,
                curve: ring,
            },
            Constraint::Radius {
                curve: ring,
                value: 300.0,
            },
        ] {
            ed.doc.add_constraint(c).unwrap();
        }
        assert!(ed.commit("Relate"));
        let mut points = vec![m, p, q];
        points.extend(ed.doc.defining_points(path.iter().copied()));
        let steps = [1.0, 2.0, 3.0].map(|k| by * k);
        dragged(&mut ed, &[m], &steps, &points)
    };
    for by in [
        v(70.0, 40.0),
        v(-90.0, 25.0),
        v(15.0, -120.0),
        v(200.0, 230.0),
    ] {
        assert_eq!(run(true, by), run(false, by), "by {by}");
    }
}

/// Points no curve uses.
fn loose_points(doc: &Document) -> usize {
    let point = |e: &drift_core::Entity| e.kind.is_point();
    let all = doc.iter().filter(|(_, e)| point(e));
    all.filter(|(id, _)| doc.users_of(*id).next().is_none())
        .count()
}

#[test]
fn along_a_round_wall_it_leaves_nothing_behind() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [m, a, b] = [v(0., 0.), v(2000., 0.), v(0., 2000.)].map(|p| ed.doc.add_point(p));
    let arc = ed.doc.add_arc(m, a, b).unwrap();
    ed.doc.set_style(arc, LineKind::Construction);
    let path = drift_core::Path {
        curves: vec![arc],
        closed: false,
    };
    let path = ed.doc.add_path(path).unwrap();
    let wall = drift_core::Wall::new(path, 200.0, drift_core::LayerId::DEFAULT);
    let wall = ed.doc.add_wall(wall).unwrap();
    assert!(ed.commit("Wall"));
    let face = *(ed.doc.wall(wall).unwrap().made.curves.values())
        .find(|c| matches!(ed.doc.shape(**c), Some(Shape::Arc { .. })))
        .unwrap();
    ed.doc.begin();
    let block = ed.doc.add_block(casing(60.0));
    ed.doc
        .add_sweep(Sweep::new(vec![face], Side::Left, block))
        .unwrap();
    assert!(ed.commit("Sweep"));
    up_to_date(&ed);
    let (count, loose) = (ed.doc.len(), loose_points(&ed.doc));
    for thick in [250.0, 300.0] {
        ed.doc.begin();
        let mut w = ed.doc.wall(wall).unwrap().clone();
        w.thickness = thick;
        ed.doc.set_wall(wall, w).unwrap();
        assert!(ed.commit("Thickness"));
        assert!(
            !ed.out.has_message(),
            "{:?} {:?}",
            ed.out.notice,
            ed.out.info
        );
        up_to_date(&ed);
        assert_eq!((ed.doc.len(), loose_points(&ed.doc)), (count, loose));
    }
    let opened = Editor::new(ed.doc.clone());
    assert!(!opened.out.has_message());
    assert_eq!(opened.doc.len(), count);
}

#[test]
fn saved_or_printed_in_the_middle_of_editing_its_profile_it_is_as_finished() {
    let (mut ed, id, _) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    ed.doc.begin();
    let at = drift_core::Instance::new(profile, v(5000.0, 0.0));
    let copy = ed.doc.add_instance(at).unwrap();
    ed.commit("Place");
    ed.edit_block(copy);
    let end = (ed.doc.iter())
        .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Point(p) if (p - v(5060.0, 10.0)).length() < 1e-9))
        .unwrap()
        .0;
    ed.doc.begin();
    ed.doc.set_point(end, v(5090.0, 10.0)).unwrap();
    ed.commit("Longer");
    let saved = ed.doc_as_saved().into_owned();
    let mut again = saved.clone();
    assert!(!drift_geom::sweeps::regenerate(&mut again).changed);
    ed.finish_block_edit();
    up_to_date(&ed);
}

#[test]
fn in_a_block_edited_in_place_its_lines_go_into_the_block() {
    let (mut ed, id, path) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    // A block of one line, open, with a casing put along it.
    ed.doc.begin();
    let [a, b] = [v(0.0, 0.0), v(500.0, 0.0)];
    let item = BlockItem {
        shape: Shape::Line { a, b },
        ..casing(1.0).items[0]
    };
    let host = ed.doc.add_block(Block {
        name: "Host".into(),
        items: vec![item],
        ..Block::default()
    });
    let at = drift_core::Instance::new(host, v(9000.0, 0.0));
    let copy = ed.doc.add_instance(at).unwrap();
    ed.commit("Place");
    ed.edit_block(copy);
    let line = (ed.doc.iter())
        .find(|(c, e)| !e.kind.is_point() && !path.contains(c) && !ed.is_made(*c))
        .unwrap()
        .0;
    ed.doc.begin();
    let own = Sweep::new(vec![line], Side::Left, profile);
    let own = ed.doc.add_sweep(own).unwrap();
    assert!(ed.commit("Sweep"));
    let trim = ed.sweep_curves(own);
    assert!(trim.iter().all(|c| ed.in_scope(*c)));
    ed.finish_block_edit();
    assert_eq!(ed.doc.block(host).unwrap().items.len(), 1 + trim.len());
    assert_eq!(ed.doc.sweeps().count(), 1);
}

#[test]
fn too_wide_for_its_path_it_is_copied_as_plain_lines() {
    let (mut ed, id, path) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    ed.doc.begin();
    let mut s = ed.doc.sweep(id).unwrap().clone();
    (s.side, s.set) = (Side::Right, AS_DRAWN);
    ed.doc.set_sweep(id, s).unwrap();
    ed.commit("Turn in");
    ed.doc.begin();
    ed.doc.set_block(profile, casing(700.0));
    ed.commit("Too wide");
    assert!(ed.out.notice.take().is_some());
    let picked: BTreeSet<EntityId> = (path.iter().copied()).chain(ed.sweep_curves(id)).collect();
    ed.selection = picked.clone();
    ed.duplicate_selection();
    assert_eq!(
        (ed.doc.sweeps().count(), ed.selection.len()),
        (1, picked.len())
    );
    ed.undo();
    ed.selection = picked.clone();
    let text = ed.cut_selection().unwrap();
    assert!(!ed.doc.has_sweeps());
    ed.paste(&text, None).unwrap();
    assert_eq!(ed.selection.len(), picked.len());
}

#[test]
fn along_an_offset_copied_too_its_lines_are_not_lost() {
    let (mut ed, id, path) = cased();
    let profile = ed.doc.sweep(id).unwrap().profile;
    let x = ed.offset(path[0], 300.0, v(-900.0, 100.0)).unwrap();
    let along = drift_geom::offsets::chain_through(&ed.doc, ed.offset_curves(x)[0]).0;
    let along = along.into_iter().map(|c| c.0).collect();
    ed.doc.begin();
    let far = ed
        .doc
        .add_sweep(Sweep::new(along, Side::Left, profile))
        .unwrap();
    assert!(ed.commit("Sweep"));
    let curves = |ed: &Editor| ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
    let count = curves(&ed);
    ed.selection = (path.iter().copied())
        .chain(ed.sweep_curves(id))
        .chain(ed.offset_curves(x))
        .chain(ed.sweep_curves(far))
        .collect();
    ed.duplicate_selection();
    assert_eq!(curves(&ed), 2 * count);
}

#[test]
fn mirrored_arcs_have_it_on_the_same_side_of_the_curve() {
    // One arc, open and capped at its start only, and a circle drawn as two arcs.
    for (two, side) in [
        (false, Side::Left),
        (false, Side::Right),
        (true, Side::Left),
        (true, Side::Right),
    ] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let block = ed.doc.add_block(casing(60.0));
        let [m, a, b] = [v(0., 0.), v(500., 0.), v(-500., 0.)].map(|p| ed.doc.add_point(p));
        let mut path = vec![ed.doc.add_arc(m, a, b).unwrap()];
        if two {
            path.push(ed.doc.add_arc(m, b, a).unwrap());
        }
        let mut s = Sweep::new(path.clone(), side, block);
        s.caps = [true, false];
        let id = ed.doc.add_sweep(s).unwrap();
        let axis = [v(2000., -500.), v(2000., 500.)].map(|p| ed.doc.add_point(p));
        let axis = ed.doc.add_line(axis[0], axis[1]).unwrap();
        assert!(ed.commit("Arcs"));
        let radii = |ed: &Editor, id: SweepId, at: DVec2| -> Vec<i64> {
            let mut out: Vec<i64> = ed
                .sweep_curves(id)
                .into_iter()
                .filter_map(|c| match ed.doc.shape(c)? {
                    Shape::Arc { center, radius, .. } if (center - at).length() < 1e-6 => {
                        Some(radius.round() as i64)
                    }
                    _ => None,
                })
                .collect();
            out.sort_unstable();
            out
        };
        let cap = |ed: &Editor, id: SweepId| {
            let made = &ed.doc.sweep(id).unwrap().made.curves;
            let caps = made
                .iter()
                .filter(|(k, _)| matches!(k, drift_core::SweepPart::Cap { .. }));
            let mut caps = caps.map(|(_, c)| ed.doc.shape(*c).unwrap().bounds().min.x);
            caps.next()
        };
        ed.mirror(&path, axis).unwrap();
        let image = the_other(&ed, id);
        up_to_date(&ed);
        assert_eq!(radii(&ed, image, v(4000., 0.)), radii(&ed, id, v(0., 0.)));
        // (The cap at x = 500 to 560 or 440 is at 3500 to 3440 or 3560.)
        if !two {
            let (was, now) = (cap(&ed, id).unwrap(), cap(&ed, image).unwrap());
            assert!((was + 60.0 + now - 4000.0).abs() < 1e-6, "{was} {now}");
        }
    }
}

#[test]
fn mirroring_about_a_line_with_trim_along_it_makes_no_more_trim() {
    let (mut ed, id, path) = cased();
    ed.doc.begin();
    let m = ed.doc.add_point(v(300.0, 500.0));
    let ring = ed.doc.add_circle(m, 50.0).unwrap();
    ed.commit("Ring");
    ed.mirror(&[ring], path[0]).unwrap();
    assert_eq!(ed.doc.sweeps().count(), 1);
    ed.undo();
    // The rest of the path and the trim, about the last of it.
    let mut picked: Vec<EntityId> = path[..2].to_vec();
    picked.extend(ed.sweep_curves(id));
    ed.mirror(&picked, path[2]).unwrap();
    assert_eq!(ed.doc.sweeps().count(), 1);
}

#[test]
fn an_array_of_trim_takes_in_a_line_put_into_the_profile() {
    let (mut ed, id, path) = cased();
    let ids: Vec<EntityId> = path.iter().copied().chain(ed.sweep_curves(id)).collect();
    ed.doc.begin();
    let layout = drift_core::ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: drift_core::Sizing::Spacing {
            count: 3.0.into(),
            spacing: 2000.0.into(),
        },
        clear: false,
        across: None,
    };
    let array = ed
        .doc
        .add_array(drift_core::Array {
            source: ids,
            blocks: Vec::new(),
            layout,
            base: drift_core::ArrayBase::Middle(DVec2::ZERO),
            ties: Default::default(),
            skip: Default::default(),
            made: Default::default(),
        })
        .unwrap();
    assert!(ed.commit("Array"));
    let copies = |ed: &Editor| ed.doc.array(array).unwrap().made.curves.len();
    assert_eq!(copies(&ed), 2 * (3 + 10));
    let was = ed.doc.clone();
    let profile = ed.doc.sweep(id).unwrap().profile;
    let mut b = casing(60.0);
    b.sets.get_mut(&1).unwrap().items.push(BlockItem {
        shape: Shape::Line {
            a: v(30.0, 15.0),
            b: v(80.0, 15.0),
        },
        ..b.items[0]
    });
    ed.doc.begin();
    ed.doc.set_block(profile, b);
    assert!(ed.commit("Step"));
    assert_eq!(copies(&ed), 2 * (3 + 13));
    up_to_date(&ed);
    ed.undo();
    assert!(ed.doc == was);
}

// ----- Found by the solver-tier reviews of #1051 ------------------------------------------------

#[test]
fn a_line_that_shares_a_corner_of_the_trim_can_be_dragged() {
    // (No tool joins to a made point, but a file can have it so.)
    let (mut ed, id, path) = cased();
    let made = ed.doc.sweep(id).unwrap().made.clone();
    let corner = *(made.points.values())
        .max_by(|a, b| {
            let at = |p: &EntityId| ed.doc.point(*p).unwrap();
            (at(a).y - at(a).x).total_cmp(&(at(b).y - at(b).x))
        })
        .unwrap();
    ed.doc.begin();
    let far = ed
        .doc
        .add_point(ed.doc.point(corner).unwrap() - v(400.0, 0.0));
    let line = ed.doc.add_line(corner, far).unwrap();
    ed.doc
        .add_constraint(Constraint::Horizontal { line })
        .unwrap();
    assert!(ed.commit("Line"));
    let top = ends(&ed, path[0])[1];
    for id in [far, top] {
        let dragged = drift_solver::Param::point(id).to_vec();
        ed.doc.begin();
        for k in 1..=4 {
            ed.drag(&[id], v(-10.0, 15.0) * f64::from(k), &dragged);
            up_to_date(&ed);
        }
        ed.commit("Drag");
        up_to_date(&ed);
    }
}

#[test]
fn a_round_one_that_cannot_be_made_stays_whole_as_its_path_moves() {
    let (mut ed, points) = rounded(true, |_, _| {});
    let (id, s) = ed.doc.sweeps().map(|(i, s)| (i, s.clone())).next().unwrap();
    ed.doc.begin();
    let turned = Sweep {
        side: Side::Right,
        ..s
    };
    ed.doc.set_sweep(id, turned).unwrap();
    assert!(ed.commit("Turn in"));
    let shapes = |ed: &Editor| -> Vec<Shape> {
        let curves = ed.sweep_curves(id).into_iter();
        curves.map(|c| ed.doc.shape(c).unwrap()).collect()
    };
    let was = shapes(&ed);
    ed.doc.begin();
    ed.doc.set_block(s.profile, casing(250.0));
    assert!(ed.commit("Too wide"));
    assert_eq!(shapes(&ed), was);
    let dragged: Vec<_> = (points.iter())
        .flat_map(|p| drift_solver::Param::point(*p))
        .collect();
    ed.doc.begin();
    for k in 1..=3 {
        assert!(ed.drag(&points, v(300.0, 100.0) * f64::from(k), &dragged));
        assert_eq!(shapes(&ed), was);
    }
    assert!(ed.commit("Move"));
    assert_eq!(shapes(&ed), was);
    for (c, e) in ed.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
        assert_eq!(ed.index.shape(c).copied(), ed.doc.shape(c), "{e:?}");
    }
    // Room for it again: it goes to where its path is.
    ed.doc.begin();
    ed.doc.set_block(s.profile, casing(60.0));
    assert!(ed.commit("Narrower"));
    up_to_date(&ed);
}

#[test]
fn it_turns_with_its_path_before_the_turn_is_confirmed() {
    let (mut ed, points) = rounded(true, |_, _| {});
    let ids: Vec<EntityId> = ed.doc.sweeps().next().unwrap().1.source.clone();
    ed.doc.begin();
    let all = points.iter().copied().collect();
    ed.rotate_geometry(&ids, &all, v(0.0, 0.0), 30.0);
    up_to_date(&ed);
    assert!(ed.commit("Turn"));
    up_to_date(&ed);
}

/// A line drawn from a corner of the trim, as another program could, is held by its relation in a
/// drag of it or of the path.
#[test]
fn a_line_on_a_corner_of_the_trim_is_dragged_with_its_relation() {
    for which in 0..3 {
        let (mut ed, points) = rounded(true, |_, _| ());
        let made = &ed.doc.sweeps().next().unwrap().1.made;
        let corner = *made.points.values().last().unwrap();
        let at = ed.doc.point(corner).unwrap();
        ed.doc.begin();
        let far = ed.doc.add_point(at + v(-300.0, 0.0));
        let line = ed.doc.add_line(corner, far).unwrap();
        ed.doc
            .add_constraint(Constraint::Horizontal { line })
            .unwrap();
        assert!(ed.commit("Line"));
        let ids = [vec![far], vec![points[2]], points.clone()][which].clone();
        for (went, _) in dragged(&mut ed, &ids, &[v(10.0, 14.0); 3], &points) {
            assert!(went);
        }
        let [a, b] = ends(&ed, line).map(|p| ed.doc.point(p).unwrap());
        assert!((a.y - b.y).abs() < 1e-6, "{a} {b}");
        up_to_date(&ed);
    }
}

#[test]
fn too_wide_for_a_round_it_stays_put_while_its_path_moves() {
    let (mut ed, points) = rounded(true, |_, _| ());
    let (id, s) = ed.doc.sweeps().next().unwrap();
    let (profile, path, mut s) = (s.profile, s.source.clone(), s.clone());
    ed.doc.begin();
    s.side = Side::Right;
    ed.doc.set_sweep(id, s).unwrap();
    assert!(ed.commit("Turn in"));
    up_to_date(&ed);
    let shapes = |ed: &Editor| -> Vec<_> {
        let trim = ed.sweep_curves(id).into_iter();
        trim.map(|c| (c, ed.doc.shape(c))).collect()
    };
    // (A round of 200.)
    ed.doc.begin();
    ed.doc.set_block(profile, casing(300.0));
    assert!(ed.commit("Too wide"));
    assert!(ed.out.notice.take().is_some());
    let (was, trim) = (ed.doc.clone(), shapes(&ed));
    for ids in [points.clone(), vec![points[4]]] {
        dragged(&mut ed, &ids, &[v(90.0, 30.0); 4], &points);
        assert_eq!(shapes(&ed), trim);
        for (c, shape) in &trim {
            assert_eq!(ed.index.shape(*c).copied(), *shape, "found where it is");
        }
        // Again, from there; and opened again.
        ed.selection = path.iter().copied().collect();
        assert_eq!(ed.nudge(v(50.0, 0.0)), Some(true));
        assert_eq!(shapes(&ed), trim);
        assert_eq!(Editor::new(ed.doc.clone()).doc, ed.doc);
        // With a profile that fits it is made again, round its path's centers.
        ed.doc.begin();
        ed.doc.set_block(profile, casing(60.0));
        assert!(ed.commit("Fits"));
        up_to_date(&ed);
        assert_eq!(loose_points(&ed.doc), 0);
        for _ in 0..3 {
            ed.undo();
        }
        assert!(ed.doc == was);
    }
}

#[test]
fn it_turns_with_its_path_before_the_turn_is_placed() {
    let (mut ed, points) = rounded(true, |_, _| ());
    let path = ed.doc.sweeps().next().unwrap().1.source.clone();
    let points: BTreeSet<EntityId> = points.into_iter().collect();
    ed.doc.begin();
    assert!(ed.rotate_geometry(&path, &points, v(300.0, 300.0), 40.0).0);
    up_to_date(&ed);
}

#[test]
fn a_mirrored_offset_of_an_arc_and_a_line_is_of_both() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [m, a, b, c] =
        [v(0., 0.), v(500., 0.), v(0., 500.), v(-600., 500.)].map(|p| ed.doc.add_point(p));
    let path = vec![
        ed.doc.add_arc(m, a, b).unwrap(),
        ed.doc.add_line(b, c).unwrap(),
    ];
    let axis = [v(3000., 0.), v(3000., 900.)].map(|p| ed.doc.add_point(p));
    let axis = ed.doc.add_line(axis[0], axis[1]).unwrap();
    let offset = drift_core::Offset::new(path.clone(), Side::Left, 70.0);
    let id = ed.doc.add_offset(offset).unwrap();
    assert!(ed.commit("Offset"));
    ed.mirror(&path, axis).unwrap();
    let (_, image) = ed.doc.offsets().find(|(x, _)| *x != id).unwrap();
    assert_eq!(image.source.len(), 2);
    let radius = image
        .made
        .curves
        .values()
        .find_map(|c| match ed.doc.shape(*c)? {
            Shape::Arc { radius, .. } => Some(radius),
            _ => None,
        });
    assert!((radius.unwrap() - 430.0).abs() < 1e-6, "{radius:?}");
    assert_eq!(image.made.curves.len(), 2);
}

/// (With one curve, or two that close, nothing but the side says which way round it is.)
#[test]
fn a_mirrored_offset_of_an_arc_or_a_loop_of_two_is_on_the_same_side_of_it() {
    for closed in [false, true] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let [m, a, b] = [v(0., 0.), v(500., 0.), v(-500., 0.)].map(|p| ed.doc.add_point(p));
        let mut path = vec![ed.doc.add_arc(m, a, b).unwrap()];
        if closed {
            path.push(ed.doc.add_arc(m, b, a).unwrap());
        }
        let axis = [v(3000., 0.), v(3000., 900.)].map(|p| ed.doc.add_point(p));
        let axis = ed.doc.add_line(axis[0], axis[1]).unwrap();
        let offset = drift_core::Offset::new(path.clone(), Side::Left, 70.0);
        let id = ed.doc.add_offset(offset).unwrap();
        assert!(ed.commit("Offset"));
        ed.mirror(&path, axis).unwrap();
        let radii = |o: &drift_core::Offset| -> Vec<f64> {
            let made = o.made.curves.values();
            made.filter_map(|c| match ed.doc.shape(*c)? {
                Shape::Arc { radius, .. } => Some(radius),
                _ => None,
            })
            .collect()
        };
        let was = radii(ed.doc.offset(id).unwrap());
        assert_eq!(was.len(), path.len());
        let (_, image) = ed.doc.offsets().find(|(x, _)| *x != id).unwrap();
        let now = radii(image);
        assert_eq!(now.len(), was.len());
        for r in was.iter().chain(&now) {
            assert!((r - 430.0).abs() < 1e-6, "{was:?} {now:?}");
        }
    }
}

// ----- Changing a sweep (the Inspector) ----------------------------------------------------------

#[test]
fn a_picked_sweep_is_changed_in_one_step_and_stays_picked_whole() {
    let (mut ed, id, _) = cased();
    ed.selection = ed.sweep_pick_set(id);
    let was = ed.doc.clone();
    assert!(
        ed.edit_sweeps(&[id], "Miters", |s| s.mitres = false)
            .unwrap()
    );
    assert_eq!(ed.sweep_curves(id).len(), 8);
    assert!(
        ed.edit_sweeps(&[id], "Miters", |s| s.mitres = true)
            .unwrap()
    );
    // (The mitres that came back are other lines, and picked.)
    assert_eq!(ed.selection.len(), ed.sweep_curves(id).len());
    assert_eq!(ed.selected_sweeps(), [id].into());
    ed.undo();
    ed.undo();
    assert!(ed.doc == was);
    assert_eq!(ed.selected_sweeps(), [id].into());
    assert!(
        !ed.edit_sweeps(&[id], "Miters", |s| s.mitres = true)
            .unwrap()
    );
}

#[test]
fn an_edit_that_does_not_fit_is_refused_and_changes_nothing() {
    let (mut ed, id, _) = cased();
    let was = ed.doc.clone();
    let e = ed.edit_sweeps(&[id], "Other side", |s| {
        s.side = Side::Right;
        s.reveal = drift_core::Amount::new(390.0);
    });
    assert!(e.unwrap_err().to_string().contains("too wide"));
    assert!(ed.doc == was);
}

#[test]
fn a_reveal_is_typed_as_a_length_or_a_formula() {
    let (mut ed, id, _) = cased();
    ed.set_sweep_reveal(&[id], "5").unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().reveal.value, 5.0);
    ed.set_sweep_reveal(&[id], "-5").unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().reveal.value, -5.0);
    assert!(ed.set_sweep_reveal(&[id], "wat").is_err());
    up_to_date(&ed);
}

#[test]
fn another_profile_keeps_the_type_of_the_same_name() {
    let (mut ed, id, _) = cased();
    ed.doc.begin();
    let mut other = casing(40.0);
    other.name = "Slim".into();
    let wide = other.sets.remove(&1).unwrap();
    other.sets.insert(7, wide);
    let slim = ed.doc.add_block(other);
    let mut plain = casing(30.0);
    (plain.name, plain.sketch) = ("Plain".into(), None);
    plain.sets.clear();
    let plain = ed.doc.add_block(plain);
    ed.commit("Blocks");
    ed.set_sweep_profile(&[id], slim).unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().set, 7);
    ed.set_sweep_profile(&[id], plain).unwrap();
    assert_eq!(ed.doc.sweep(id).unwrap().set, AS_DRAWN);
    up_to_date(&ed);
    // A starter comes with its block, in one step.
    let was = ed.doc.clone();
    ed.set_sweep_starter(&[id], crate::trim_profiles::Starter::Crown)
        .unwrap();
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!(ed.doc.block(s.profile).unwrap().name, "Crown 90");
    up_to_date(&ed);
    ed.undo();
    assert!(ed.doc == was);
}

#[test]
fn a_type_replaced_by_another_is_in_its_sweeps_too() {
    let (mut ed, id, _) = cased();
    let block = ed.doc.sweep(id).unwrap().profile;
    assert_eq!(ed.sweeps_of_type(block, 1), 1);
    assert_eq!(ed.type_table(block).unwrap().rows[0].sweeps, 1);
    // (No copy of the block is of it.)
    assert_eq!(ed.replace_type(block, Some(1), None).unwrap(), 0);
    assert_eq!(ed.doc.sweep(id).unwrap().set, AS_DRAWN);
    up_to_date(&ed);
    ed.undo();
    assert_eq!(ed.doc.sweep(id).unwrap().set, 1);
}

/// Drawn in a block that is open and detached there, its lines are the block's still.
#[test]
fn detached_in_a_block_edited_in_place_it_stays_in_the_block() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let host = ed.doc.add_block(Block {
        name: "Host".into(),
        items: vec![casing(500.0).items[0]],
        ..Block::default()
    });
    let at = drift_core::Instance::new(host, v(9000.0, 0.0));
    let copy = ed.doc.add_instance(at).unwrap();
    ed.commit("Place");
    ed.edit_block(copy);
    let line = (ed.doc.iter()).find(|(_, e)| !e.kind.is_point()).unwrap().0;
    ed.doc.begin();
    let profile = ed.doc.add_block(casing(60.0));
    let own = Sweep::new(vec![line], Side::Left, profile);
    let own = ed.doc.add_sweep(own).unwrap();
    assert!(ed.commit("Sweep"));
    let trim = ed.sweep_curves(own);
    assert!(ed.detach_sweeps(&[own]));
    assert!(trim.iter().all(|c| ed.in_scope(*c)));
    // An offset likewise.
    ed.offset(line, 200.0, v(9250.0, -900.0)).unwrap();
    let x = ed.doc.offsets().next().unwrap().0;
    let pieces = ed.offset_curves(x);
    assert!(ed.detach_offsets(&[x]));
    assert!(pieces.iter().all(|c| ed.in_scope(*c)));
    ed.finish_block_edit();
    let items = ed.doc.block(host).unwrap().items.len();
    assert_eq!(items, 1 + trim.len() + pieces.len());
    assert_eq!(
        ed.doc.iter().count(),
        0,
        "nothing left behind in the drawing"
    );
}
