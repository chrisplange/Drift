//! A block replaced from a file (#872).

use super::*;
use drift_core::{BlockRef, BlockSpot, Bounds, Constraint, InstanceId, Kind, SheetAnnotation};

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
        .plan_block_replacement(block, &file.blocks[which], None)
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
        .plan_block_replacement(block, &file.blocks[which], None)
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
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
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
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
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
    let plan = ed.plan_block_replacement(block, &other, None).unwrap();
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
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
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
        .plan_block_replacement(block, &dxf(1000.0, None).blocks[0], None)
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
        .plan_block_replacement(block, &dxf(1000.0, None).blocks[0], None)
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
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    rectangle(&mut ed, DVec2::ZERO, 10.0, 10.0);
    assert!(ed.replace_block_from_file(&plan).is_err());
    ed.undo();
    assert_eq!(written(&ed), was);
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    assert!(
        ed.plan_block_replacement(block, &file.blocks[0], None)
            .is_err()
    );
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
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert!(ed.replace_block_from_file(&plan).unwrap());
    assert!(ed.doc.block(block).unwrap().type_named("Short").is_some());
    for (now, was) in boxes(&ed).iter().zip(&was) {
        assert!(
            near(now.min, was.min) && near(now.max, was.max),
            "{now:?} {was:?}"
        );
    }
}

/// A plain block of the lines given, from a DXF.
fn lines(of: &[[f64; 4]]) -> BlockFile {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    for [a, b, c, d] in of {
        text += &format!("0\nLINE\n8\n0\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n");
    }
    text += "0\nENDSEC\n0\nEOF\n";
    BlockFile::read("plan.dxf", text.as_bytes(), units(true)).unwrap()
}

const FRAME: [[f64; 4]; 4] = [
    [0.0, 0.0, 1000.0, 0.0],
    [1000.0, 0.0, 1000.0, 1000.0],
    [1000.0, 1000.0, 0.0, 1000.0],
    [0.0, 1000.0, 0.0, 0.0],
];

/// `frame` and what is `inside` it.
fn framed(inside: &[[f64; 4]]) -> BlockFile {
    lines(&[&FRAME, inside].concat())
}

/// A drawing with a copy of the block in `file`.
fn with_copy(file: &BlockFile) -> (Editor, BlockId, InstanceId) {
    let mut ed = editor(true);
    let (block, _) = ed.insert_file_block(&file.blocks[0]).unwrap();
    let copy = placed(&mut ed, block, AS_DRAWN);
    (ed, block, copy)
}

/// The length of the copy's curve that is `line`, dimensioned.
fn dimensioned(
    ed: &mut Editor,
    block: BlockId,
    copy: InstanceId,
    line: [f64; 4],
) -> drift_core::ConstraintId {
    let [a, b] = [v(line[0], line[1]), v(line[2], line[3])];
    let blk = ed.doc.block(block).unwrap();
    let is = |s: &Shape| same_shape(s, &Shape::Line { a, b });
    let curve = blk.curve_id(blk.items.iter().position(|i| is(&i.shape)).unwrap());
    let mut end = |spot| ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    let (p, q) = (end(BlockSpot::Start), end(BlockSpot::End));
    let value = a.distance(b);
    ed.add_dimension(Constraint::Distance { a: p, b: q, value }, None)
        .unwrap()
}

/// A DXF's curves have no ids, only places in the file: another line in the place of one that
/// is gone is not it.
#[test]
fn a_dimension_is_never_taken_to_another_curve() {
    let shelf = [100.0, 300.0, 900.0, 300.0];
    let (mut ed, block, copy) = with_copy(&framed(&[shelf]));
    let dim = dimensioned(&mut ed, block, copy, shelf);
    let file = framed(&[[700.0, 850.0, 720.0, 900.0]]);
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert_eq!(plan.lost, ["1 dimension on curves it doesn't have"]);
    ed.replace_block_from_file(&plan).unwrap();
    assert!(ed.doc.constraint(dim).is_none());
}

/// Most of a block moved inside an outline that stays is not the block moved.
#[test]
fn curves_moved_inside_a_block_move_no_copy() {
    let shelves = |by: f64| -> Vec<[f64; 4]> {
        (1..9)
            .map(|k| f64::from(k) * 100.0 + by)
            .map(|x| [x, 100.0, x, 900.0])
            .collect()
    };
    let (mut ed, block, copy) = with_copy(&framed(&shelves(0.0)));
    let was = ed.instance_bounds(copy);
    let file = framed(&shelves(25.0));
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert!(plan.choice.is_none());
    ed.replace_block_from_file(&plan).unwrap();
    assert_eq!(ed.instance_bounds(copy), was);
}

/// A base point moved by any step is found, a grid's own among them, and one on the edge
/// between two ways of rounding it: without a question where that is all that changed, and as
/// what is offered first where something else did.
#[test]
fn a_base_point_moved_by_any_step_is_found() {
    let bars: Vec<[f64; 4]> = (0..12)
        .map(|k| f64::from(k) * 100.0)
        .map(|x| [x, 0.0, x, 777.7 + x / 3.0])
        .collect();
    let same: Vec<[f64; 4]> = bars.iter().map(|b| [b[0], 0.0, b[0], 500.0]).collect();
    for of in [&bars, &same] {
        for k in [1.0, 7.0, 63.0, 64.0 * 100.0 / 25.4 * 0.25] {
            let by = v(25.4 / 16.0 * k, -25.4 / 16.0 * k / 3.0);
            let (mut ed, block, copy) = with_copy(&lines(of));
            ed.set_base_point(copy, by).unwrap();
            let was = ed.instance_bounds(copy);
            let mut newer = of.clone();
            for changed in [false, true] {
                if changed {
                    newer.push([10.0, 10.0, 30.0, 40.0]);
                }
                let plan = ed
                    .plan_block_replacement(block, &lines(&newer).blocks[0], None)
                    .unwrap();
                let placing = plan.choice.map(|c| c.placing);
                assert_eq!(placing, changed.then_some(Placing::ByShape), "{k}");
                let did = ed.replace_block_from_file(&plan).unwrap();
                let now = ed.instance_bounds(copy);
                assert!(near(now.min, was.min) && near(now.max, was.max), "{k}");
                if did {
                    ed.undo();
                }
            }
        }
    }
}

/// Where nothing says for sure how the two versions lie on each other, the user does.
#[test]
fn a_new_version_goes_where_it_is_put() {
    let (mut ed, block, copies) = with_copies();
    let file = revised(&ed, block, |there, _| deeper(there, 500.0));
    let sure = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert!(sure.choice.is_none());
    let copy = copies[2];
    let at = ed.doc.instance(copy).unwrap().apply(v(300.0, 0.0));
    ed.set_base_point(copy, at).unwrap();
    let (was, text) = (ed.instance_bounds(copy), written(&ed));
    // (The copy is mirrored: the block's left is its right.)
    for (placing, moved) in [(Placing::ByShape, 0.0), (Placing::ByBasePoint, -300.0)] {
        let plan = ed
            .plan_block_replacement(block, &file.blocks[0], Some(placing))
            .unwrap();
        assert_eq!(plan.choice.unwrap().placing, placing);
        ed.replace_block_from_file(&plan).unwrap();
        let now = ed.instance_bounds(copy);
        assert!(
            near(now.min, was.min + v(moved, 0.0)),
            "{placing:?}: {now:?} {was:?}"
        );
        assert!(near(now.max - now.min, v(600.0, 500.0)));
        ed.undo();
        assert_eq!(written(&ed), text);
    }
}

/// A block's own file, taken back, loses nothing, though its sets have other ids there: a
/// circle only the copy's value shows keeps its dimension.
#[test]
fn a_shown_curve_keeps_its_dimension() {
    let mut ed = editor(true);
    let mut all = rectangle(&mut ed, DVec2::ZERO, 600.0, 400.0);
    ed.doc.begin();
    let c = ed.doc.add_point(v(500.0, 200.0));
    let knob = ed.doc.add_circle(c, 30.0).unwrap();
    ed.commit("Knob");
    ed.selection = [knob].into();
    ed.show_picked_by_new("NoKnob", false).unwrap();
    all.push(knob);
    ed.selection = all.into_iter().collect();
    let copy = ed.make_block("Door").unwrap();
    let block = ed.doc.instance(copy).unwrap().block;
    let value = ed.copy_values()[0].variable;
    // As drawn it is hidden; this copy shows it; and a type comes after.
    ed.selected_instances = [copy].into();
    ed.set_copy_value(value, "no").unwrap();
    ed.add_type(block, "Plain", &Default::default()).unwrap();
    let b = ed.doc.block(block).unwrap();
    let round = b
        .items
        .iter()
        .position(|i| matches!(i.shape, Shape::Circle { .. }));
    let round = round.unwrap();
    let set = ed.doc.instance(copy).unwrap().set;
    assert!(b.items[round].hidden && !b.drawn(set).0[round].hidden);
    let curve = b.curve_id(round);
    let spot = BlockSpot::Curve;
    let curve = ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    let dim = Constraint::Radius { curve, value: 30.0 };
    let dim = ed.add_dimension(dim, None).unwrap();

    let file = through_a_file(&block_drawing(&ed.doc, block, AS_DRAWN).unwrap(), "Door");
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert_eq!(plan.lost, Vec::<String>::new());
    let _ = ed.replace_block_from_file(&plan).unwrap();
    assert!(ed.doc.constraint(dim).is_some());
    let i = ed.doc.instance(copy).unwrap();
    assert!(!ed.doc.block(block).unwrap().drawn(i.set).0[round].hidden);
    let text = written(&ed);
    let back = drift_io::load(&text).unwrap().0;
    assert_eq!(drift_io::save(&back, &Default::default()), text);
}

/// A copy's own values are allowed or not as they are together.
#[test]
fn values_worked_out_from_each_other_stay_together() {
    let (mut ed, block, copies) = with_copies();
    let sketch = ed.doc.block(block).unwrap().sketch.clone().unwrap();
    let depth = sketch.variables().find(|(_, x)| x.name != "Width");
    assert!(depth.is_none(), "only the width has a name");
    ed.edit_block(copies[2]);
    let dim = ed.doc.constraints().find(|(_, c)| c.value() == Some(400.0));
    let dim = dim.unwrap().0;
    ed.type_dimension_text(dim, "Depth").unwrap();
    ed.finish_block_edit();
    let of = |ed: &Editor, name: &str| {
        let b = ed.doc.block(block).unwrap();
        let sketch = b.sketch.as_ref().unwrap();
        sketch.variables().find(|(_, x)| x.name == name).unwrap().0
    };
    let (w, d) = (of(&ed, "Width"), of(&ed, "Depth"));
    ed.set_value_limit(block, w, Limit::Max, "700").unwrap();
    ed.selected_instances = [copies[2]].into();
    ed.set_copy_value(d, "300").unwrap();
    ed.set_copy_value(w, "Depth * 2").unwrap();
    assert!(near(size(&ed, copies[2]), v(600.0, 300.0)));
    let file = revised(&ed, block, |_, _| {});
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    // (The first copy's 900 is over the new limit, and the type "Long" is what it is.)
    ed.replace_block_from_file(&plan).unwrap();
    assert!(near(size(&ed, copies[2]), v(600.0, 300.0)));
    let set = ed.doc.instance(copies[2]).unwrap().set;
    assert_eq!(ed.doc.block(block).unwrap().sets[&set].values.len(), 2);
}

/// A line drawn the other way is the same line, and its ends are where they were.
#[test]
fn a_line_drawn_the_other_way_keeps_its_dimension() {
    let shelf = [100.0, 300.0, 900.0, 300.0];
    let (mut ed, block, copy) = with_copy(&framed(&[shelf]));
    let dim = dimensioned(&mut ed, block, copy, shelf);
    let ends = |ed: &Editor| match *ed.doc.constraint(dim).unwrap() {
        Constraint::Distance { a, b, .. } => (ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap()),
        _ => panic!("a distance"),
    };
    let was = ends(&ed);
    let file = framed(&[[900.0, 300.0, 100.0, 300.0]]);
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert!(plan.lost.is_empty(), "{:?}", plan.lost);
    ed.replace_block_from_file(&plan).unwrap();
    assert_eq!(ends(&ed), was);
}

/// The outline that stays is seen wherever in the file it is, however many curves there are,
/// and whichever way its lines are drawn.
#[test]
fn an_outline_that_stays_is_always_seen() {
    let inner = |n: usize, by: f64| -> Vec<[f64; 4]> {
        (0..n)
            .map(|k| 100.0 + 800.0 * k as f64 / n as f64)
            .map(|x| [x, 100.0 + by, x, 700.0 + by])
            .collect()
    };
    let back = FRAME.map(|[a, b, c, d]| [c, d, a, b]);
    for n in [8, 400, 1000] {
        for frame in [FRAME, back] {
            let (mut ed, block, copy) = with_copy(&lines(&[&inner(n, 0.0)[..], &FRAME].concat()));
            let was = ed.instance_bounds(copy);
            let file = lines(&[&inner(n, 25.0)[..], &frame].concat());
            let plan = ed
                .plan_block_replacement(block, &file.blocks[0], None)
                .unwrap();
            assert!(plan.choice.is_none());
            ed.replace_block_from_file(&plan).unwrap();
            assert_eq!(ed.instance_bounds(copy), was, "{n}");
        }
    }
}

/// A big grid of curves all alike says where it went by its corners.
#[test]
fn a_grid_moved_as_a_whole_stays_where_it_is() {
    let grid = |by: f64| -> Vec<[f64; 4]> {
        (0..5000)
            .map(|k| (f64::from(k % 100) * 10.0 + by, f64::from(k / 100) * 10.0))
            .map(|(x, y)| [x, y, x, y + 8.0])
            .collect()
    };
    let (mut ed, block, copy) = with_copy(&lines(&grid(0.0)));
    let was = ed.instance_bounds(copy);
    let plan = ed
        .plan_block_replacement(block, &lines(&grid(3.3)).blocks[0], None)
        .unwrap();
    assert!(plan.choice.is_none());
    ed.replace_block_from_file(&plan).unwrap();
    let now = ed.instance_bounds(copy);
    assert!(near(now.min, was.min) && near(now.max, was.max));
}

/// A plain block of circles, `[x, y, r]` each.
fn circles(of: &[[f64; 3]]) -> BlockFile {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    for [x, y, r] in of {
        text += &format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n40\n{r}\n");
    }
    text += "0\nENDSEC\n0\nEOF\n";
    BlockFile::read("holes.dxf", text.as_bytes(), units(true)).unwrap()
}

/// Of a few curves, one that lands on another by chance says nothing: all of them as they were
/// but from another base point stay where they are, each with its own dimension.
#[test]
fn a_chance_match_is_not_taken_for_the_curve() {
    let (mut ed, block, copy) = with_copy(&circles(&[[0.0, 0.0, 50.0], [300.0, 0.0, 20.0]]));
    let b = ed.doc.block(block).unwrap();
    let big = is_circle(b, 50.0);
    let (curve, spot) = (b.curve_id(big), BlockSpot::Curve);
    let curve = ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    let dim = ed
        .add_dimension(Constraint::Radius { curve, value: 50.0 }, None)
        .unwrap();
    let was = ed.instance_bounds(copy);
    let file = circles(&[[-300.0, 0.0, 50.0], [0.0, 0.0, 20.0]]);
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert!(plan.lost.is_empty() && plan.choice.is_none());
    assert!(
        !ed.replace_block_from_file(&plan).unwrap(),
        "the same block"
    );
    assert!(near(ed.instance_bounds(copy).min, was.min));
    let r = drift_solver::measure(&ed.doc, ed.doc.constraint(dim).unwrap()).unwrap();
    assert!((r - 50.0).abs() < 1e-6, "{r}");
    // One of them bigger too, and nothing says how the two lie. On the old shape, it is the
    // circle it was; by the file's base point, the dimension is no other circle's.
    let file = circles(&[[-300.0, 0.0, 60.0], [0.0, 0.0, 20.0]]);
    let plan = |placing| {
        ed.plan_block_replacement(block, &file.blocks[0], placing)
            .unwrap()
    };
    let shape = plan(None);
    let choice = shape.choice.unwrap();
    assert_eq!(choice.placing, Placing::ByShape);
    assert_eq!(
        (choice.by_base_point, choice.by_shape, choice.curves),
        (0, 1, 2)
    );
    assert!(shape.lost.is_empty(), "{:?}", shape.lost);
    let base = plan(Some(Placing::ByBasePoint));
    assert_eq!(base.choice.unwrap().placing, Placing::ByBasePoint);
    assert_eq!(base.lost, ["1 dimension on curves it doesn't have"]);
    // A lone circle made bigger about its centre is that circle.
    let (mut ed, block, _) = with_copy(&circles(&[[0.0, 0.0, 50.0]]));
    let one = circles(&[[0.0, 0.0, 60.0]]);
    let plan = ed
        .plan_block_replacement(block, &one.blocks[0], None)
        .unwrap();
    assert!(plan.choice.is_none());
    ed.replace_block_from_file(&plan).unwrap();
}

fn is_circle(b: &Block, r: f64) -> usize {
    let is = |i: &BlockItem| matches!(i.shape, Shape::Circle { radius, .. } if radius == r);
    b.items.iter().position(is).unwrap()
}

/// A rectangle made deeper: from the same corner it is the same place; from the other, its
/// far edge lies on the old near one, and that is asked about.
#[test]
fn a_rectangle_from_another_corner_is_asked_about() {
    let rect = |y0: f64, y1: f64| {
        lines(&[
            [0.0, y0, 600.0, y0],
            [600.0, y0, 600.0, y1],
            [600.0, y1, 0.0, y1],
            [0.0, y1, 0.0, y0],
        ])
    };
    let (ed, block, _) = with_copy(&rect(0.0, 400.0));
    let may_move = |file: BlockFile| {
        ed.plan_block_replacement(block, &file.blocks[0], None)
            .unwrap()
            .choice
            .is_some()
    };
    assert!(!may_move(rect(0.0, 500.0)));
    assert!(may_move(rect(-500.0, 0.0)));
}

/// A Drift block that was a DXF once has ids that were places in it: no more to go by.
#[test]
fn ids_from_a_dxf_are_not_lasting() {
    let shelf = [100.0, 300.0, 900.0, 300.0];
    let (mut ed, block, copy) = with_copy(&framed(&[shelf]));
    let dim = dimensioned(&mut ed, block, copy, shelf);
    let (there, other, _) = with_copy(&framed(&[[700.0, 850.0, 720.0, 900.0]]));
    let file = through_a_file(&block_drawing(&there.doc, other, AS_DRAWN).unwrap(), "plan");
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert_eq!(plan.lost, ["1 dimension on curves it doesn't have"]);
    ed.replace_block_from_file(&plan).unwrap();
    assert!(ed.doc.constraint(dim).is_none());
}

/// Two copies' values that come to the same become one set. The copy that takes the other's
/// keeps the dimension on what its values show all the while.
#[test]
fn a_copy_given_another_set_keeps_its_dimension() {
    let mut ed = editor(true);
    let mut all = rectangle(&mut ed, DVec2::ZERO, 600.0, 400.0);
    ed.doc.begin();
    let c = ed.doc.add_point(v(500.0, 200.0));
    let knob = ed.doc.add_circle(c, 30.0).unwrap();
    ed.commit("Knob");
    ed.selection = [knob].into();
    ed.show_picked_by_new("NoKnob", false).unwrap();
    all.push(knob);
    ed.selection = all.into_iter().collect();
    let first = ed.make_block("Door").unwrap();
    let block = ed.doc.instance(first).unwrap().block;
    let value = ed.copy_values()[0].variable;
    let plain = block_drawing(&ed.doc, block, AS_DRAWN).unwrap();
    ed.selected_instances = [first].into();
    ed.set_copy_value(value, "no").unwrap();
    // The second shows it by a type the file has not.
    let shows = [(value, "no".into())].into();
    let ty = ed.add_type(block, "Shown", &shows).unwrap();
    let second = placed(&mut ed, block, ty);
    let b = ed.doc.block(block).unwrap();
    let (curve, spot) = (b.curve_id(is_circle(b, 30.0)), BlockSpot::Curve);
    let copy = second;
    let curve = ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    let dim = Constraint::Radius { curve, value: 30.0 };
    let dim = ed.add_dimension(dim, None).unwrap();
    let plan = ed
        .plan_block_replacement(block, &through_a_file(&plain, "Door").blocks[0], None)
        .unwrap();
    assert_eq!(plan.lost, ["Type \u{201c}Shown\u{201d}"]);
    ed.replace_block_from_file(&plan).unwrap();
    let set = |c| ed.doc.instance(c).unwrap().set;
    assert_eq!(set(first), set(second));
    assert_ne!(set(second), ty);
    assert!(ed.doc.constraint(dim).is_some());
}

/// A plate from (`x`, `y`), `w` by `h`, with circles in it.
fn plate([x, y, w, h]: [f64; 4], holes: &[[f64; 3]]) -> BlockFile {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    let p = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    for k in 0..4 {
        let ((a, b), (c, d)) = (p[k], p[(k + 1) % 4]);
        text += &format!("0\nLINE\n8\n0\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{d}\n");
    }
    for [x, y, r] in holes {
        text += &format!("0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n40\n{r}\n");
    }
    text += "0\nENDSEC\n0\nEOF\n";
    BlockFile::read("plate.dxf", text.as_bytes(), units(true)).unwrap()
}

/// `across` by `up` holes, `step` apart, the first at `at`, column by column.
fn holes(at: DVec2, across: usize, up: usize, step: f64) -> Vec<[f64; 3]> {
    (0..across * up)
        .map(|k| at + v((k / up) as f64, (k % up) as f64) * step)
        .map(|p| [p.x, p.y, 4.0])
        .collect()
}

/// Where the new version puts the copy's base point, or `None` where Drift asks: how far its
/// first hole is from where the file has it.
fn put(old: &BlockFile, new: &BlockFile) -> Option<DVec2> {
    let (mut ed, block, _) = with_copy(old);
    let plan = ed
        .plan_block_replacement(block, &new.blocks[0], None)
        .unwrap();
    ed.replace_block_from_file(&plan).unwrap();
    let hole = |b: &Block| {
        let at = |i: &BlockItem| match i.shape {
            Shape::Circle { center, .. } => Some(center),
            _ => None,
        };
        b.items.iter().find_map(at).unwrap()
    };
    (plan.choice.is_none()).then(|| hole(ed.doc.block(block).unwrap()) - hole(&new.blocks[0].block))
}

/// A plate made bigger all round from the corner it is drawn from has all its holes further
/// in, and hasn't moved: that is no moved base point, or at least it is asked about.
#[test]
fn a_wider_margin_is_not_a_moved_base_point() {
    let old = plate([0.0, 0.0, 600.0, 400.0], &holes(v(50.0, 50.0), 8, 5, 60.0));
    let new = plate([0.0, 0.0, 620.0, 420.0], &holes(v(60.0, 60.0), 8, 5, 60.0));
    assert!(matches!(put(&old, &new), None | Some(DVec2::ZERO)));
}

/// An edge that lies on an old one by chance is nothing against forty holes elsewhere.
#[test]
fn a_chance_edge_does_not_outweigh_the_holes() {
    let old = plate([0.0, 0.0, 600.0, 400.0], &holes(v(50.0, 50.0), 8, 5, 60.0));
    let new = plate(
        [-600.0, 0.0, 1200.0, 400.0],
        &holes(v(-550.0, 50.0), 8, 5, 60.0),
    );
    assert_eq!(put(&old, &new), None);
}

/// A grid in a frame that grew all round, from a moved base point, is never put a hole or
/// more off.
#[test]
fn a_grid_is_not_put_a_step_off() {
    let base = v(137.0, 59.0);
    for (across, up) in [(20, 36), (20, 48), (12, 12), (9, 31)] {
        let (w, h) = (across as f64 * 20.0 + 20.0, up as f64 * 20.0 + 20.0);
        let old = plate([0.0, 0.0, w, h], &holes(v(20.0, 20.0), across, up, 20.0));
        let new = plate(
            [-base.x - 7.0, -base.y - 7.0, w + 14.0, h + 14.0],
            &holes(v(20.0, 20.0) - base, across, up, 20.0),
        );
        if let Some(by) = put(&old, &new) {
            assert!(by.distance(base) < 1e-6, "{across} by {up}: {by}");
        }
    }
}

/// Curves that lie on the old ones as well one way as another are asked about.
#[test]
fn two_ways_alike_are_asked_about() {
    let row = |at: f64, n: usize| -> Vec<[f64; 4]> {
        (0..n)
            .map(|k| at + k as f64 * 10.0)
            .map(|x| [x, 0.0, x, 50.0])
            .collect()
    };
    // Four of a row of five: the first four, or the last.
    let (ed, block, _) = with_copy(&lines(&row(0.0, 5)));
    let plan = ed
        .plan_block_replacement(block, &lines(&row(103.0, 4)).blocks[0], None)
        .unwrap();
    assert!(plan.choice.is_some());
}

/// Of circles about one centre, none is taken for another.
#[test]
fn a_dimension_does_not_go_to_a_circle_about_the_same_centre() {
    let far = [300.0, 0.0, 20.0];
    let (mut ed, block, copy) = with_copy(&circles(&[[0.0, 0.0, 50.0], [0.0, 0.0, 30.0], far]));
    let b = ed.doc.block(block).unwrap();
    let (curve, spot) = (b.curve_id(is_circle(b, 50.0)), BlockSpot::Curve);
    let curve = ed.doc.block_ref(BlockRef { copy, curve, spot }).unwrap();
    ed.add_dimension(Constraint::Radius { curve, value: 50.0 }, None)
        .unwrap();
    let file = circles(&[[0.0, 0.0, 30.0], [0.0, 0.0, 10.0], far]);
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    assert_eq!(plan.lost, ["1 dimension on curves it doesn't have"]);
}

/// What is offered first is the likelier: by the file's base point where nothing lies on the
/// old shape either way, or the corner it is drawn from is the same; but not where that is
/// nowhere near the old one.
#[test]
fn the_likelier_place_is_offered_first() {
    let first = |old: &BlockFile, new: &BlockFile| {
        let (ed, block, _) = with_copy(old);
        let plan = ed
            .plan_block_replacement(block, &new.blocks[0], None)
            .unwrap();
        let c = plan.choice.unwrap();
        (c.placing, c.by_base_point, c.by_shape)
    };
    // A sink about its tap, its rim and its tap bigger.
    let old = plate([-200.0, -250.0, 400.0, 300.0], &[[0.0, 0.0, 15.0]]);
    let new = plate([-250.0, -290.0, 500.0, 350.0], &[[0.0, 0.0, 18.0]]);
    assert_eq!(first(&old, &new), (Placing::ByBasePoint, 0, 0));
    // A plate with a wider margin, from its corner.
    let old = plate([0.0, 0.0, 600.0, 400.0], &holes(v(50.0, 50.0), 8, 5, 60.0));
    let new = plate([0.0, 0.0, 620.0, 420.0], &holes(v(60.0, 60.0), 8, 5, 60.0));
    assert_eq!(first(&old, &new), (Placing::ByBasePoint, 0, 40));
    // A bigger plate far from the file's base point, where the old one was drawn from its corner.
    let old = plate([0.0, 0.0, 600.0, 400.0], &[]);
    let new = plate([50_000.0, 30_000.0, 700.0, 500.0], &[]);
    assert_eq!(first(&old, &new), (Placing::ByShape, 0, 0));
    // Nor where they only touch.
    let new = plate([-700.0, -500.0, 700.0, 500.0], &[]);
    assert_eq!(first(&old, &new), (Placing::ByShape, 0, 0));
}

/// A block that is only a symbol on a sheet is asked about as a copy is; one nothing shows
/// comes as the file has it, its base point with it.
#[test]
fn symbols_are_asked_about_and_unused_blocks_are_not() {
    let old = plate([0.0, 0.0, 600.0, 400.0], &[[50.0, 50.0, 4.0]]);
    let new = plate([-300.0, -300.0, 600.0, 450.0], &[[-250.0, -250.0, 4.0]]);
    let mut ed = editor(true);
    let (block, _) = ed.insert_file_block(&old.blocks[0]).unwrap();
    let plan = |ed: &Editor| {
        ed.plan_block_replacement(block, &new.blocks[0], None)
            .unwrap()
    };
    let unused = plan(&ed);
    assert!(unused.choice.is_none());
    ed.replace_block_from_file(&unused).unwrap();
    assert_eq!(ed.doc.block(block).unwrap().bounds().min, v(-300.0, -300.0));
    ed.undo();
    ed.doc.begin();
    let sheet = ed.doc.add_sheet(drift_core::Sheet::new("A-101"));
    let symbol = SheetAnnotation::Symbol {
        what: drift_core::PaperSymbol::Block { block, scale: 0.1 },
        at: v(50.0, 50.0),
        angle: 0.0,
    };
    ed.doc.add_sheet_annotation(sheet, symbol).unwrap();
    ed.commit("Symbol");
    let shown = plan(&ed);
    assert_eq!((shown.copies, shown.symbols), (0, 1));
    assert!(shown.choice.is_some());
}

/// Boxes overlap where they share an area, or, one of them flat, a length.
#[test]
fn boxes_that_only_touch_do_not_overlap() {
    let b = |x0, y0, x1, y1| Bounds {
        min: v(x0, y0),
        max: v(x1, y1),
    };
    let old = b(0.0, 0.0, 600.0, 400.0);
    for (new, is) in [
        (b(-100.0, -50.0, 10.0, 10.0), true),
        (b(-700.0, -500.0, 0.0, 0.0), false),
        (b(600.0, 0.0, 1200.0, 400.0), false),
        (b(700.0, 0.0, 1200.0, 400.0), false),
        (b(-100.0, 200.0, 700.0, 200.0), true),
        (b(700.0, 200.0, 900.0, 200.0), false),
    ] {
        assert_eq!(replace::overlap(&old, &new), is, "{new:?}");
        assert_eq!(replace::overlap(&new, &old), is, "{new:?}");
    }
    // A lone line made longer at both ends, and one that goes on from its end.
    let line = b(-300.0, 0.0, 300.0, 0.0);
    assert!(replace::overlap(&line, &b(-400.0, 0.0, 400.0, 0.0)));
    assert!(!replace::overlap(&line, &b(300.0, 0.0, 900.0, 0.0)));
}

/// What legends say of a block's types goes by their names, as the types do, whatever their
/// numbers are in the file; of one that is gone it goes too, and undo brings it back.
#[test]
fn legends_say_the_same_of_each_type() {
    let (mut ed, block, _) = with_copies();
    let long = ed.doc.block(block).unwrap().type_named("Long").unwrap();
    let key = |of| drift_core::LegendKey::Block { block, of };
    ed.doc.begin();
    ed.doc.set_legend_words(&[key(None)], "Desk");
    ed.doc.set_legend_words(&[key(Some(long))], "Long desk");
    ed.commit("Legend text");
    let was = written(&ed);
    let said = |ed: &Editor| {
        let b = ed.doc.block(block).unwrap();
        let name = |of: u32| b.sets[&of].name.clone();
        let words = ed.doc.all_legend_words().iter();
        words
            .map(|(k, text)| match k {
                drift_core::LegendKey::Block { of, .. } => (of.map(name), text.clone()),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let all = [
        (None, "Desk".to_owned()),
        (Some("Long".to_owned()), "Long desk".to_owned()),
    ];
    assert_eq!(said(&ed), all);

    // Another type has Long's number there, and Long another.
    let file = revised(&ed, block, |there, _| deeper(there, 500.0));
    let mut other = file.blocks[0].clone();
    let there = other.block.type_named("Long").unwrap();
    let mut wide = other.block.sets[&there].clone();
    let free = other.block.free_set_id();
    other.block.sets.insert(free, wide.clone());
    wide.name = "Wide".into();
    other.block.sets.insert(there, wide);
    let plan = ed.plan_block_replacement(block, &other, None).unwrap();
    ed.replace_block_from_file(&plan).unwrap();
    assert!(ed.doc.block(block).unwrap().type_named("Wide").is_some());
    assert_eq!(said(&ed), all);
    ed.undo();
    assert_eq!(written(&ed), was);

    // Long is gone.
    let file = revised(&ed, block, |there, id| {
        let long = there.doc.block(id).unwrap().type_named("Long").unwrap();
        there.delete_type(id, long, None).unwrap();
    });
    let plan = ed
        .plan_block_replacement(block, &file.blocks[0], None)
        .unwrap();
    ed.replace_block_from_file(&plan).unwrap();
    assert_eq!(said(&ed), all[..1]);
    ed.undo();
    assert_eq!(written(&ed), was);
}

#[test]
fn a_sweep_stays_of_its_type_by_name() {
    let (mut ed, block, copies) = with_copies();
    // (A type a copy shows keeps its number: only the sweep is of this one.)
    ed.doc.remove_instance(copies[1]);
    let long = ed.doc.block(block).unwrap().type_named("Long").unwrap();
    // The file has another type under the number that one has here, and it under a new one.
    let file = revised(&ed, block, |there, id| {
        let mut b = there.doc.block(id).unwrap().clone();
        let set = b.sets.remove(&long).unwrap();
        let other = drift_core::blocks::ValueSet {
            name: "Longest".into(),
            ..set.clone()
        };
        b.sets.insert(long, other);
        b.sets.insert(b.free_set_id(), set);
        there.doc.set_block(id, b);
    });
    let [a, b] = [v(0.0, 9000.0), v(900.0, 9000.0)].map(|p| ed.doc.add_point(p));
    let path = ed.doc.add_line(a, b).unwrap();
    let mut sweep = drift_core::Sweep::new(vec![path], drift_core::Side::Left, block);
    sweep.set = long;
    let id = ed.doc.add_sweep(sweep).unwrap();
    let which = file.version_of(ed.doc.block(block).unwrap());
    let plan = ed
        .plan_block_replacement(block, &file.blocks[which], None)
        .unwrap();
    assert!(ed.replace_block_from_file(&plan).unwrap());
    let b = ed.doc.block(block).unwrap();
    assert!(b.type_named("Longest").is_some());
    let set = ed.doc.sweep(id).unwrap().set;
    assert_eq!(b.sets[&set].name, "Long");
    ed.undo();
    assert_eq!(ed.doc.sweep(id).unwrap().set, long);
}
