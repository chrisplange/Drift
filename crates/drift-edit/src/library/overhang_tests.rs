//! Chairs tucked under the restaurant tables: the `Overhang` value, and the table top's
//! paper fill that hides what is under it.

use std::collections::BTreeMap;

use drift_core::blocks::SHAPE_FILL;
use drift_core::{Block, BlockItem, Bounds, DVec2, Document, Fill, FillKind, InstanceId};

use super::{Entry, INCH, all, entry};
use crate::editor::Editor;
use crate::stack::FillRef;

fn tables() -> Vec<&'static Entry> {
    all()
        .iter()
        .filter(|e| e.name.starts_with("Dining Table – "))
        .collect()
}

/// The extent of a region's outline.
fn extent(region: &drift_geom::regions::Region) -> Bounds {
    let mut b = Bounds::EMPTY;
    for p in region.outer.polygon(drift_core::tolerance::FLATTEN_MM) {
        b.include(p);
    }
    b
}

/// A drawing with the table placed at the origin, and its copy.
fn placed(e: &Entry) -> (Editor, InstanceId) {
    let mut ed = Editor::new(Document::new());
    ed.place_library(e, DVec2::ZERO, 0.0, false);
    let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
    ed.selected_instances = [copy].into();
    (ed, copy)
}

fn overhang(ed: &Editor) -> drift_core::VariableId {
    ed.copy_values()
        .into_iter()
        .find(|v| v.name == "Overhang")
        .expect("Overhang")
        .variable
}

fn drawn(ed: &Editor, copy: InstanceId) -> (Vec<BlockItem>, Vec<Fill>) {
    let (items, fills) = ed.doc.drawn_block(ed.doc.instance(copy).unwrap()).unwrap();
    (items.to_vec(), fills.to_vec())
}

/// The highest point of the curves under the fill (the chairs) or over it (the top).
fn reach(items: &[BlockItem], under: bool) -> f64 {
    items
        .iter()
        .filter(|i| i.under == under)
        .map(|i| i.shape.bounds().max.y)
        .fold(f64::MIN, f64::max)
}

fn flags(items: &[BlockItem]) -> Vec<bool> {
    items.iter().map(|i| i.under).collect()
}

#[test]
fn every_table_tucks_its_chairs_in_by_the_overhang() {
    let tables = tables();
    assert!(tables.len() >= 8, "{}", tables.len());
    for e in tables {
        let name = &e.name;
        let (mut ed, copy) = placed(e);
        let (flush, fills) = drawn(&ed, copy);
        assert_eq!(fills.len(), 1, "{name}");
        assert_eq!(fills[0].kind, FillKind::Paper, "{name}");
        assert_eq!(fills[0].path, Some(SHAPE_FILL), "{name}");
        assert!(flush.iter().any(|i| i.under), "{name}: no chairs under");
        assert!(flush.iter().any(|i| !i.under), "{name}: no top over");
        let var = overhang(&ed);
        ed.set_copy_value(var, "8 in").unwrap();
        let (tucked, fills) = drawn(&ed, copy);
        assert_eq!(flags(&tucked), flags(&flush), "{name}");
        let moved = (reach(&flush, true) - reach(&tucked, true)) / INCH;
        assert!((moved - 8.0).abs() < 1e-6, "{name}: moved {moved}");
        assert!(
            (reach(&flush, false) - reach(&tucked, false)).abs() < 1e-6,
            "{name}: the top moved"
        );
        // The fill covers the top, and only the top: the chairs don't cut it up.
        let areas = ed.copy_fills();
        assert_eq!(areas.len(), 1, "{name}");
        let area = extent(&areas[0].region);
        assert!((area.max.y - reach(&tucked, false)).abs() < 0.5, "{name}");
        assert!((area.min.y + reach(&tucked, false)).abs() < 0.5, "{name}");
        assert_eq!(fills.len(), 1, "{name}");
    }
}

#[test]
fn a_types_overhang_moves_every_copy_of_it() {
    let (mut ed, first) = placed(entry("Dining Table – 4 Seats 48\" × 30\"").unwrap_or_else(
        || {
            tables()
                .into_iter()
                .find(|e| e.set != super::AS_DRAWN)
                .expect("a sized table")
        },
    ));
    let var = overhang(&ed);
    let i = *ed.doc.instance(first).unwrap();
    let (flush, _) = drawn(&ed, first);
    let ty = ed
        .doc
        .block(i.block)
        .unwrap()
        .type_of(i.set)
        .expect("typed");
    let values = BTreeMap::from([(var, "6 in".to_owned())]);
    assert_eq!(ed.set_type_values(i.block, ty, &values).unwrap(), 0);
    let (tucked, _) = drawn(&ed, first);
    let moved = (reach(&flush, true) - reach(&tucked, true)) / INCH;
    assert!((moved - 6.0).abs() < 1e-6, "moved {moved}");
}

/// The stack puts a copy's chairs below its table top, and the top's curves above it.
#[test]
fn stacked_chairs_lie_under_every_table_top() {
    let e = tables()[0];
    let (mut ed, a) = placed(e);
    ed.place_library(e, DVec2::new(600.0, 0.0), 0.0, false);
    let b = ed
        .doc
        .instances()
        .map(|(id, _)| id)
        .find(|id| *id != a)
        .unwrap();
    let stack = ed.stack();
    let fill = |copy| {
        stack
            .groups
            .iter()
            .position(|g| g.fill == Some(FillRef::Copy(copy, 0)))
            .expect("the top's fill")
    };
    for chairs in [a, b] {
        for top in [a, b] {
            assert!(stack.under[&chairs] < fill(top));
        }
    }
}

/// The number of the exploded drawing's curves ordered under and over its fill, with the
/// fill checked: the paper one, a shape's, whole.
fn exploded(ed: &mut Editor, size: DVec2) {
    let fills: Vec<(drift_core::FillId, Fill)> =
        ed.doc.fills().map(|(id, f)| (id, f.clone())).collect();
    assert_eq!(fills.len(), 1);
    let (id, fill) = &fills[0];
    assert_eq!(fill.kind, FillKind::Paper);
    assert!(fill.path.is_some() && !fill.divided);
    let shape = ed.fill_shapes()[id].clone();
    assert!(!shape.lost && !shape.crossed);
    let area = extent(&shape.region);
    assert!((area.max - area.min - size).length() < 0.5, "{area:?}");
    let curves: Vec<_> = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, e)| (id, e.order))
        .collect();
    assert!(
        curves
            .iter()
            .any(|(_, o)| o.is_some_and(|o| o < fill.order))
    );
    for (curve, order) in curves {
        let outline = shape.curves.contains(&curve);
        assert_eq!(
            !outline,
            order.is_some_and(|o| o < fill.order),
            "{curve:?}: {order:?}"
        );
    }
}

#[test]
fn an_exploded_table_keeps_its_top_over_the_chairs() {
    for round in [false, true] {
        let e = tables()
            .into_iter()
            .find(|e| e.name.contains("Round") == round)
            .unwrap();
        let (mut ed, copy) = placed(e);
        let var = overhang(&ed);
        ed.set_copy_value(var, "8 in").unwrap();
        let (items, _) = drawn(&ed, copy);
        let top = items
            .iter()
            .filter(|i| !i.under)
            .map(|i| i.shape.bounds())
            .reduce(|a, b| a.union(b))
            .unwrap();
        ed.explode_selected();
        exploded(&mut ed, top.max - top.min);
        // Made into a block again, the chairs are under its fill again.
        ed.select_all();
        let again = ed.make_block("Mine").unwrap();
        let (made, fills) = drawn(&ed, again);
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].kind, FillKind::Paper);
        assert_eq!(
            made.iter().filter(|i| i.under).count(),
            items.iter().filter(|i| i.under).count()
        );
    }
}

#[test]
fn a_table_survives_edit_block_and_saving() {
    for e in tables() {
        let name = &e.name;
        let (mut ed, copy) = placed(e);
        let var = overhang(&ed);
        ed.set_copy_value(var, "8 in").unwrap();
        let block = ed.doc.instance(copy).unwrap().block;
        let before: Block = ed.doc.block(block).unwrap().clone();
        let shown = drawn(&ed, copy);
        ed.edit_block(copy);
        assert!(ed.block_edit.is_some(), "{name}: {:?}", ed.out.notice);
        ed.finish_block_edit();
        let after = ed.doc.block(block).unwrap();
        assert_eq!(flags(&after.items), flags(&before.items), "{name}");
        assert_eq!(after.fills.len(), 1, "{name}");
        assert_eq!(after.fills[0].kind, FillKind::Paper, "{name}");
        for (id, set) in &after.sets {
            assert_eq!(flags(&set.items), flags(&before.sets[id].items), "{name}");
        }
        assert_eq!(flags(&drawn(&ed, copy).0), flags(&shown.0), "{name}");

        let text = drift_io::save(&ed.doc, &Default::default());
        let (loaded, _) = drift_io::load(&text).expect("loads");
        let was: Vec<&Block> = ed.doc.blocks().map(|(_, b)| b).collect();
        let now: Vec<&Block> = loaded.blocks().map(|(_, b)| b).collect();
        assert_eq!(flags(&was[0].items), flags(&now[0].items), "{name}");
        assert_eq!(was[0].fills, now[0].fills, "{name}");
        for (id, set) in &was[0].sets {
            assert_eq!(flags(&set.items), flags(&now[0].sets[id].items), "{name}");
            assert_eq!(set.fills, now[0].sets[id].fills, "{name}");
        }
    }
}

/// Making a block keeps each curve's own place under the fill, though the block's sketch
/// lists them in another order (its points first); and a fill on another layer puts nothing
/// under it.
#[test]
fn making_a_block_puts_the_right_curves_under_its_fill() {
    for same_layer in [true, false] {
        let mut doc = Document::new();
        let other = doc.add_layer(drift_core::Layer::new("Other"));
        let middle = doc.add_point(DVec2::new(900.0, 900.0));
        let circle = doc.add_circle(middle, 50.0).unwrap();
        // A point on its own, after the circle: the sketch lists it first.
        doc.add_point(DVec2::new(700.0, 700.0));
        let corners = [(0.0, 0.0), (400.0, 0.0), (400.0, 200.0), (0.0, 200.0)]
            .map(|c| doc.add_point(DVec2::from(c)));
        let sides: Vec<_> = (0..4)
            .map(|k| doc.add_line(corners[k], corners[(k + 1) % 4]).unwrap())
            .collect();
        doc.add_constraint(drift_core::Constraint::Horizontal { line: sides[0] })
            .unwrap();
        doc.set_order(circle, Some(0)).unwrap();
        if !same_layer {
            doc.set_entity_layer(circle, other).unwrap();
        }
        let mut fill = Fill::new(sides, DVec2::new(200.0, 100.0), FillKind::Paper);
        fill.order = 1;
        let fill = doc.add_fill(fill);
        let mut added = doc.fill(fill).unwrap().clone();
        added.order = 1;
        doc.set_fill(fill, added);
        let mut ed = Editor::new(doc);
        ed.select_all();
        let copy = ed.make_block("Mine").unwrap();
        let (items, _) = drawn(&ed, copy);
        let block = ed.doc.instance(copy).unwrap().block;
        assert!(ed.doc.block(block).unwrap().sketch.is_some());
        let under: Vec<_> = items.iter().filter(|i| i.under).collect();
        assert_eq!(under.len(), usize::from(same_layer), "{items:?}");
        assert!(
            under
                .iter()
                .all(|i| matches!(i.shape, drift_core::Shape::Circle { .. }))
        );
    }
}

/// Tables exploded together keep one level for all their chairs and one for all their tops.
#[test]
fn tables_exploded_together_share_their_levels() {
    let e = tables()[0];
    let (mut ed, _) = placed(e);
    ed.place_library(e, DVec2::new(3000.0, 0.0), 0.0, false);
    ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
    ed.explode_selected();
    let tops: std::collections::BTreeSet<i32> = ed.doc.fills().map(|(_, f)| f.order).collect();
    let chairs: std::collections::BTreeSet<i32> =
        ed.doc.iter().filter_map(|(_, e)| e.order).collect();
    assert_eq!(ed.doc.fills().count(), 2);
    assert_eq!((chairs.len(), tops.len()), (1, 1));
    assert!(chairs.first() < tops.first());
}
