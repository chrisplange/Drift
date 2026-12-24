//! A block replaced from a file (#872).

use super::*;
use drift_core::{BlockRef, BlockSpot, Constraint, InstanceId, Kind, SheetAnnotation};

/// Two copies of the block of `table()`'s drawing besides its first: one of type "Long",
/// turned, scaled and on another layer; one mirrored, as drawn.
fn with_copies() -> (Editor, BlockId, Vec<InstanceId>) {
    let (mut ed, block) = table();
    let first = ed.doc.instances().next().unwrap().0;
    let long = ed.doc.block(block).unwrap().type_named("Long").unwrap();
    ed.doc.begin();
    let layer = ed.doc.add_layer(Layer::new("Furniture"));
    let turned = Instance {
        angle: 30.0,
        scale: 2.0,
        layer,
        set: long,
        ..Instance::new(block, v(5000.0, 700.0))
    };
    let mirrored = Instance {
        mirror: true,
        ..Instance::new(block, v(-3000.0, 0.0))
    };
    let ids = vec![
        first,
        ed.doc.add_instance(turned).unwrap(),
        ed.doc.add_instance(mirrored).unwrap(),
    ];
    // (Placed, a copy takes the set its block is shown by.)
    ed.doc.set_instance(ids[1], turned).unwrap();
    ed.commit("Copies");
    (ed, block, ids)
}

fn placement(ed: &Editor, id: InstanceId) -> Instance {
    Instance {
        set: AS_DRAWN,
        ..*ed.doc.instance(id).unwrap()
    }
}

/// The file `block` is saved to, changed there by `edit`.
fn revised(ed: &Editor, block: BlockId, edit: impl FnOnce(&mut Editor, BlockId)) -> BlockFile {
    let doc = block_drawing(&ed.doc, block, AS_DRAWN).unwrap();
    let mut there = Editor::new(doc);
    let id = there.doc.blocks().next().unwrap().0;
    edit(&mut there, id);
    through_a_file(&there.doc, "table-r2")
}

/// Change the depth of a table block (400) in place.
fn deeper(ed: &mut Editor, by: f64) {
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    let depth = ed
        .doc
        .constraints()
        .find(|(_, c)| c.value().is_some_and(|v| (v - 400.0).abs() < 1e-6))
        .unwrap()
        .0;
    ed.type_dimension_text(depth, &by.to_string()).unwrap();
    ed.finish_block_edit();
}

/// Everything that says what the drawing is.
fn written(ed: &Editor) -> String {
    drift_io::save(&ed.doc, &Default::default())
}

#[test]
fn every_copy_follows_where_it_is() {
    let (mut ed, block, copies) = with_copies();
    let file = revised(&ed, block, |there, _| deeper(there, 500.0));
    let was = written(&ed);
    let places: Vec<Instance> = copies.iter().map(|c| placement(&ed, *c)).collect();
    let steps = ed.history.recorded();

    let which = file.version_of(ed.doc.block(block).unwrap());
    let plan = ed
        .plan_block_replacement(block, &file.blocks[which])
        .unwrap();
    assert_eq!((plan.copies, plan.lost.clone()), (3, Vec::<String>::new()));
    assert_eq!(written(&ed), was, "worked out, nothing changes");
    assert!(ed.replace_block_from_file(&plan).unwrap());

    assert_eq!(ed.history.recorded(), steps + 1);
    assert_eq!(ed.doc.blocks().count(), 1);
    assert_eq!(ed.doc.block(block).unwrap().name, "Table");
    for (c, place) in copies.iter().zip(&places) {
        assert_eq!(placement(&ed, *c), *place);
    }
    // Each still of its type, or with its own value, and 500 deep.
    assert!(near(size(&ed, copies[0]), v(900.0, 500.0)), "its own width");
    let b = ed.doc.block(block).unwrap();
    let long = b.type_named("Long").unwrap();
    assert_eq!(ed.doc.instance(copies[1]).unwrap().set, long);
    assert!(near(b.bounds_of(long).size(), v(1200.0, 500.0)));
    assert!(near(size(&ed, copies[2]), v(600.0, 500.0)));

    // One step back is exactly the old version.
    ed.undo();
    assert_eq!(written(&ed), was);
    ed.redo();
    assert!(near(size(&ed, copies[2]), v(600.0, 500.0)));
    // The same again changes nothing.
    let again = ed
        .plan_block_replacement(block, &file.blocks[which])
        .unwrap();
    assert!(!ed.replace_block_from_file(&again).unwrap());
    assert_eq!(ed.history.recorded(), steps + 1);
}

#[test]
fn what_the_new_version_lacks_is_said_first() {
    let (mut ed, block, copies) = with_copies();
    // The type is gone there, and the width may be 800 at most.
    let file = revised(&ed, block, |there, id| {
        let b = there.doc.block(id).unwrap();
        let (long, w) = (
            b.type_named("Long").unwrap(),
            b.sketch.as_ref().unwrap().variables().next().unwrap().0,
        );
        there.delete_type(id, long, None).unwrap();
        there.set_value_limit(id, w, Limit::Max, "800").unwrap();
    });
    let plan = ed.plan_block_replacement(block, &file.blocks[0]).unwrap();
    assert_eq!(plan.lost.len(), 2, "{:?}", plan.lost);
    assert!(plan.lost[0].contains("Long"), "{:?}", plan.lost);
    assert!(plan.lost[1].contains("Width"), "{:?}", plan.lost);
    ed.replace_block_from_file(&plan).unwrap();
    // (Neither 900 nor 1200 can be: as drawn.)
    assert!(near(size(&ed, copies[0]), v(600.0, 400.0)));
    assert_eq!(ed.doc.instance(copies[1]).unwrap().set, AS_DRAWN);
}

/// A copy of a type the new version lacks keeps the type's values as its own.
#[test]
fn a_copy_of_a_lost_type_keeps_its_size() {
    let (mut ed, block, copies) = with_copies();
    let file = revised(&ed, block, |there, id| {
        let long = there.doc.block(id).unwrap().type_named("Long").unwrap();
        there.delete_type(id, long, None).unwrap();
    });
    let plan = ed.plan_block_replacement(block, &file.blocks[0]).unwrap();
    assert_eq!(plan.lost.len(), 1, "{:?}", plan.lost);
    ed.replace_block_from_file(&plan).unwrap();
    let set = ed.doc.instance(copies[1]).unwrap().set;
    let b = ed.doc.block(block).unwrap();
    assert!(b.has_own_values(set));
    assert!(near(b.bounds_of(set).size(), v(1200.0, 400.0)));
}

/// Values go by their variables' names, whatever their ids are in the file.
#[test]
fn values_go_by_name() {
    let (mut ed, block, copies) = with_copies();
    let file = revised(&ed, block, |_, _| {});
    let mut other = file.blocks[0].clone();
    let sketch = other.block.sketch.as_ref().unwrap();
    let mut there = sketch.sketch_copy();
    let (old, var) = there
        .variables()
        .next()
        .map(|(i, v)| (i, v.clone()))
        .unwrap();
    // Another variable takes the id, and the width has a new one.
    let mut renamed = var.clone();
    renamed.name = "Height".into();
    there.insert_variable(old, renamed).unwrap();
    assert_eq!(there.variable(old).unwrap().name, "Height");
    assert!(there.variables().all(|(_, v)| v.name != "Width"));
    assert_eq!(var.kind, Kind::Length);
    other.block.sketch = Some(there.into());
    let plan = ed.plan_block_replacement(block, &other).unwrap();
    assert!(
        plan.lost.iter().any(|l| l.contains("Width")),
        "not taken for Height's: {:?}",
        plan.lost
    );
    ed.replace_block_from_file(&plan).unwrap();
    assert!(near(size(&ed, copies[0]), v(600.0, 400.0)));
}

/// A plain block of a DXF: a square of lines, 1000 a side, with a circle in it.
fn dxf(side: f64, circle: Option<f64>) -> BlockFile {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    let p = [(0.0, 0.0), (side, 0.0), (side, 1000.0), (0.0, 1000.0)];
    for k in 0..4 {
        let (a, b) = (p[k], p[(k + 1) % 4]);
        text += &format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        );
    }
    if let Some(r) = circle {
        text += &format!("0\nCIRCLE\n8\n0\n10\n300\n20\n300\n40\n{r}\n");
    }
    text += "0\nENDSEC\n0\nEOF\n";
    BlockFile::read("plan.dxf", text.as_bytes(), units(true)).unwrap()
}

/// What is measured on a copy stays on the curves the new version still has, and goes with
/// those it hasn't.
#[test]
fn dimensions_on_a_copy_stay_or_are_said_to_go() {
    let mut ed = editor(true);
    let (block, _) = ed
        .insert_file_block(&dxf(1000.0, Some(50.0)).blocks[0])
        .unwrap();
    let copy = placed(&mut ed, block, AS_DRAWN);
    let other = placed(&mut ed, block, AS_DRAWN);
    let items = ed.doc.block(block).unwrap().items.clone();
    let of = |ed: &mut Editor, k: usize, spot| {
        let curve = ed.doc.block(block).unwrap().curve_id(k);
        ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap()
    };
    let is = |f: &dyn Fn(&Shape) -> bool| items.iter().position(|i| f(&i.shape)).unwrap();
    // The bottom line's length, the left line's, and the circle's radius.
    let bottom = is(&|s| matches!(s, Shape::Line { a, b } if a.y == 0.0 && b.y == 0.0));
    let left = is(&|s| matches!(s, Shape::Line { a, b } if a.x == 0.0 && b.x == 0.0));
    let round = is(&|s| matches!(s, Shape::Circle { .. }));
    let mut dims = Vec::new();
    for k in [bottom, left] {
        let (a, b) = (
            of(&mut ed, k, BlockSpot::Start),
            of(&mut ed, k, BlockSpot::End),
        );
        let value = 1000.0;
        dims.push(
            ed.add_dimension(Constraint::Distance { a, b, value }, None)
                .unwrap(),
        );
    }
    let curve = of(&mut ed, round, BlockSpot::Curve);
    dims.push(
        ed.add_dimension(Constraint::Radius { curve, value: 50.0 }, None)
            .unwrap(),
    );
    let was = written(&ed);

    // Wider, its circle gone.
    let file = dxf(1500.0, None);
    let plan = ed.plan_block_replacement(block, &file.blocks[0]).unwrap();
    assert_eq!(plan.lost, ["1 dimension on curves it doesn't have"]);
    ed.replace_block_from_file(&plan).unwrap();
    let measured = |ed: &Editor, k: usize| {
        let c = ed.doc.constraint(dims[k])?;
        drift_solver::measure(&ed.doc, c)
    };
    assert!(
        (measured(&ed, 0).unwrap() - 1500.0).abs() < 1e-6,
        "the longer line"
    );
    assert!(
        (measured(&ed, 1).unwrap() - 1000.0).abs() < 1e-6,
        "the same line"
    );
    assert_eq!(measured(&ed, 2), None);
    assert!(near(size(&ed, other), v(1500.0, 1000.0)));
    ed.undo();
    assert_eq!(written(&ed), was);
    assert!((measured(&ed, 2).unwrap() - 50.0).abs() < 1e-6);
}

/// Those measured on a sheet are counted with the rest.
#[test]
fn dimensions_on_a_sheet_are_said_to_go_too() {
    let mut ed = editor(true);
    let (block, _) = ed
        .insert_file_block(&dxf(1000.0, Some(50.0)).blocks[0])
        .unwrap();
    let copy = placed(&mut ed, block, AS_DRAWN);
    let b = ed.doc.block(block).unwrap();
    let round = b
        .items
        .iter()
        .position(|i| matches!(i.shape, Shape::Circle { .. }))
        .unwrap();
    let curve = b.curve_id(round);
    let spot = BlockSpot::Curve;
    let curve = ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    ed.doc.begin();
    let all = drift_core::Bounds {
        min: DVec2::ZERO,
        max: v(1000.0, 1000.0),
    };
    let view = ed.doc.add_view(drift_core::View::new("Plan", all, 10.0));
    let mut sheet = drift_core::Sheet::new("A-101");
    let port = drift_core::Viewport::new(view, v(200.0, 150.0));
    sheet.viewports.push(port);
    let sheet = ed.doc.add_sheet(sheet);
    let port = ed.doc.sheet(sheet).unwrap().viewports[0].id.unwrap();
    let dimension = SheetAnnotation::Dimension {
        port,
        measure: Constraint::Radius { curve, value: 50.0 },
        label: None,
        spot: None,
        note: Default::default(),
        look: Default::default(),
    };
    ed.doc.add_sheet_annotation(sheet, dimension).unwrap();
    ed.commit("Sheet");
    let on = |ed: &Editor| ed.doc.sheet(sheet).unwrap().annotations.len();
    assert_eq!(on(&ed), 1);
    let plan = ed
        .plan_block_replacement(block, &dxf(1000.0, None).blocks[0])
        .unwrap();
    assert_eq!(plan.lost, ["1 dimension on curves it doesn't have"]);
    ed.replace_block_from_file(&plan).unwrap();
    assert_eq!(on(&ed), 0);
    ed.undo();
    assert_eq!(on(&ed), 1);
}

/// A plain drawing in a parametric block's place takes its values with it, and says so.
#[test]
fn a_plain_version_of_a_parametric_block() {
    let (mut ed, block, copies) = with_copies();
    let plan = ed
        .plan_block_replacement(block, &dxf(1000.0, None).blocks[0])
        .unwrap();
    let said = plan.lost.join("; ");
    for what in ["Long", "Width", "plain"] {
        assert!(said.contains(what), "{what}: {said}");
    }
    ed.replace_block_from_file(&plan).unwrap();
    assert!(!ed.doc.block(block).unwrap().is_parametric());
    for c in copies {
        assert_eq!(ed.doc.instance(c).unwrap().set, AS_DRAWN);
    }
}

#[test]
fn a_file_that_cannot_be_read_changes_nothing() {
    let (mut ed, block, _) = with_copies();
    let was = written(&ed);
    for (name, bytes) in [
        ("table.drift", b"not a drawing".as_slice()),
        ("table.dwg", b"AC1032 nothing more".as_slice()),
        (
            "table.dxf",
            b"0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n".as_slice(),
        ),
        ("table.png", b"".as_slice()),
    ] {
        assert!(BlockFile::read(name, bytes, units(true)).is_err(), "{name}");
    }
    // Nor does one worked out before something else changed, or while the block is open.
    let file = revised(&ed, block, |there, _| deeper(there, 500.0));
    let plan = ed.plan_block_replacement(block, &file.blocks[0]).unwrap();
    rectangle(&mut ed, DVec2::ZERO, 10.0, 10.0);
    assert!(ed.replace_block_from_file(&plan).is_err());
    ed.undo();
    assert_eq!(written(&ed), was);
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    assert!(ed.plan_block_replacement(block, &file.blocks[0]).is_err());
}

/// Of a file with several blocks, the newer version is the one of the block's name.
#[test]
fn the_block_of_the_same_name_is_the_newer_version() {
    let (ed, block, _) = with_copies();
    let mut there = Editor::new(ed.doc.clone());
    rectangle(&mut there, DVec2::ZERO, 10.0, 10.0);
    let file = through_a_file(&there.doc, "everything");
    assert!(file.whole && file.blocks.len() == 2);
    let mut b = ed.doc.block(block).unwrap().clone();
    assert_eq!(file.version_of(&b), 1);
    b.name = "Table (2)".into();
    assert_eq!(file.version_of(&b), 1);
    b.name = "Plan".into();
    assert_eq!(file.version_of(&b), 0, "the whole drawing");
}

/// With its base point moved in the drawing, a block's copies stay where they are too, though
/// the file still has the old one.
#[test]
fn a_moved_base_point_moves_no_copy() {
    let (mut ed, block, copies) = with_copies();
    let file = revised(&ed, block, |there, id| {
        let w = there.doc.block(id).unwrap().sketch.as_ref().unwrap();
        let w = w.variables().next().unwrap().0;
        there
            .add_type(id, "Short", &[(w, "300".into())].into())
            .unwrap();
    });
    let corner = ed.doc.instance(copies[2]).unwrap().apply(v(600.0, 400.0));
    ed.set_base_point(copies[2], corner).unwrap();
    let boxes = |ed: &Editor| -> Vec<drift_core::Bounds> {
        copies.iter().map(|c| ed.instance_bounds(*c)).collect()
    };
    let was = boxes(&ed);
    let plan = ed.plan_block_replacement(block, &file.blocks[0]).unwrap();
    assert!(ed.replace_block_from_file(&plan).unwrap());
    assert!(ed.doc.block(block).unwrap().type_named("Short").is_some());
    for (now, was) in boxes(&ed).iter().zip(&was) {
        assert!(
            near(now.min, was.min) && near(now.max, was.max),
            "{now:?} {was:?}"
        );
    }
}
