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
