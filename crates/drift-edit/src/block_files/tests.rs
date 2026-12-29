//! Blocks to files and back (#775).

use super::*;
use drift_core::{Constraint, DVec3, Hatch, InstanceId, Kind, Layer, Rgb, SketchText};

use crate::parametric::Limit;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn units(metric: bool) -> Units {
    if metric {
        Units::metric()
    } else {
        Units::architectural()
    }
}

fn editor(metric: bool) -> Editor {
    let mut doc = Document::new();
    doc.set_units(units(metric));
    Editor::new(doc)
}

/// A closed rectangle, drawn as one undo step: its lines.
fn rectangle(ed: &mut Editor, at: DVec2, w: f64, h: f64) -> Vec<EntityId> {
    ed.doc.begin();
    let p = [v(0.0, 0.0), v(w, 0.0), v(w, h), v(0.0, h)].map(|q| ed.doc.add_point(at + q));
    let lines = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Rectangle");
    lines
}

/// A drawing with a parametric block "Table": 600 × 400, its width the variable `Width` in
/// steps of 100 up to 2000, a type "Long" of 1200, and one copy with 900 of its own.
fn table() -> (Editor, BlockId) {
    let mut ed = editor(true);
    let lines = rectangle(&mut ed, v(1000.0, 1000.0), 600.0, 400.0);
    let ends = |id: EntityId| match ed.doc.get(id).unwrap().kind {
        drift_core::EntityKind::Line { a, b } => (a, b),
        _ => panic!("a line"),
    };
    let ((a, b), (c, d)) = (ends(lines[0]), ends(lines[1]));
    ed.add_constraints(
        "Level",
        &[
            Constraint::Horizontal { line: lines[0] },
            Constraint::Vertical { line: lines[1] },
            Constraint::Horizontal { line: lines[2] },
            Constraint::Vertical { line: lines[3] },
        ],
    )
    .unwrap();
    let distance = |a, b, value| Constraint::Distance { a, b, value };
    let width = ed.add_dimension(distance(a, b, 600.0), None).unwrap();
    ed.add_dimension(distance(c, d, 400.0), None).unwrap();
    ed.type_dimension_text(width, "Width").unwrap();
    ed.selection = lines.into_iter().collect();
    let copy = ed.make_block("Table").unwrap();
    let block = ed.doc.instance(copy).unwrap().block;
    let w = ed.copy_values()[0].variable;
    ed.set_value_limit(block, w, Limit::Step, "100").unwrap();
    ed.set_value_limit(block, w, Limit::Max, "2000").unwrap();
    ed.add_type(block, "Long", &[(w, "1200".into())].into())
        .unwrap();
    ed.set_copy_value(w, "900").unwrap();
    (ed, block)
}

/// `doc` as a file, read again.
fn through_a_file(doc: &Document, name: &str) -> BlockFile {
    let text = drift_io::save(doc, &Default::default());
    BlockFile::read(&format!("{name}.drift"), text.as_bytes(), units(true)).unwrap()
}

fn size(ed: &Editor, copy: InstanceId) -> DVec2 {
    let b = ed.instance_bounds(copy);
    b.max - b.min
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

fn placed(ed: &mut Editor, block: BlockId, set: u32) -> InstanceId {
    ed.place_copy(block, set, DVec2::ZERO, 0.0, false);
    *ed.selected_instances.iter().next().unwrap()
}

#[path = "replace_tests.rs"]
mod replace_tests;

#[path = "links_tests.rs"]
mod links_tests;

/// The issue's round trip: relations, dimensions, variables, types and limits.
#[test]
fn a_parametric_block_goes_through_a_file_whole() {
    for metric in [true, false] {
        let (from, table) = table();
        let file = through_a_file(&block_drawing(&from.doc, table, AS_DRAWN).unwrap(), "Any");
        assert!(!file.whole);
        assert_eq!(file.blocks.len(), 1);
        assert_eq!(file.blocks[0].block.name, "Table", "the block's own name");

        let mut ed = editor(metric);
        let steps = ed.history.recorded();
        let (block, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
        assert_eq!(ed.history.recorded(), steps + 1);
        assert_eq!(set, AS_DRAWN);
        let was = from.doc.block(table).unwrap();
        let now = ed.doc.block(block).unwrap();
        let (a, b) = (was.sketch.as_ref().unwrap(), now.sketch.as_ref().unwrap());
        assert_eq!(a.constraint_count(), b.constraint_count());
        assert_eq!(b.units(), units(metric), "plain numbers read as here");
        assert_eq!(was.limits, now.limits);
        let types =
            |b: &Block| -> Vec<String> { b.types().iter().map(|(_, t)| t.name.clone()).collect() };
        assert_eq!(types(was), types(now));
        assert_eq!(now.sets.len(), 1, "a copy's own values stay behind");

        // Its copies take a type and values, within the limits, as before.
        let copy = placed(&mut ed, block, AS_DRAWN);
        assert!(near(size(&ed, copy), v(600.0, 400.0)));
        let long = ed.doc.block(block).unwrap().type_named("Long");
        ed.set_copy_type(long).unwrap();
        assert!(near(size(&ed, copy), v(1200.0, 400.0)));
        let w = ed.copy_values()[0].variable;
        ed.set_copy_value(w, "1500 mm").unwrap();
        assert!(near(size(&ed, copy), v(1500.0, 400.0)));
        assert!(ed.set_copy_value(w, "1550 mm").is_err());
        assert!(ed.set_copy_value(w, "2100 mm").is_err());
        // And it is edited in place with its relations.
        ed.edit_block(copy);
        assert_eq!(ed.doc.constraint_count(), 6);
        ed.finish_block_edit();
        assert!(ed.doc.block(block).unwrap().is_parametric());
    }
}

/// The file shows the copy's type, and placing starts with it.
#[test]
fn a_block_is_saved_showing_a_type() {
    let (from, table) = table();
    let long = from.doc.block(table).unwrap().type_named("Long").unwrap();
    let doc = block_drawing(&from.doc, table, long).unwrap();
    let (id, _) = doc.instances().next().unwrap();
    let shown = Editor::new(doc.clone());
    assert!(near(size(&shown, id), v(1200.0, 400.0)));
    let mut ed = editor(true);
    let file = through_a_file(&doc, "Table");
    let (block, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
    assert_eq!(Some(set), ed.doc.block(block).unwrap().type_named("Long"));
    // Again: the same block, its type found by name.
    assert_eq!(ed.insert_file_block(&file.blocks[0]), Ok((block, set)));
}

#[test]
fn a_block_the_drawing_has_is_used_and_another_of_its_name_kept_apart() {
    let (mut ed, table) = table();
    let file = through_a_file(&block_drawing(&ed.doc, table, AS_DRAWN).unwrap(), "Table");
    let steps = ed.history.recorded();
    assert_eq!(
        ed.insert_file_block(&file.blocks[0]),
        Ok((table, AS_DRAWN)),
        "the same, whatever values its copies here have"
    );
    assert_eq!(ed.history.recorded(), steps, "nothing changed");

    let mut other = editor(true);
    other.selection = rectangle(&mut other, DVec2::ZERO, 50.0, 50.0)
        .into_iter()
        .collect();
    other.make_block("Table").unwrap();
    let (second, _) = other.insert_file_block(&file.blocks[0]).unwrap();
    assert_eq!(other.doc.block(second).unwrap().name, "Table (2)");
    assert_eq!(
        other.insert_file_block(&file.blocks[0]),
        Ok((second, AS_DRAWN))
    );
    assert_eq!(other.doc.blocks().count(), 2);
    other.undo();
    assert_eq!(other.doc.blocks().count(), 1);
}

/// A plain block with an arc and a hatch in an imported pattern.
#[test]
fn a_plain_block_brings_its_hatch_pattern() {
    const PAT: &str = ";%UNITS=MM\n*Mine, a pattern\n;%TYPE=MODEL\n0, 0,0, 0,7\n";
    const OTHER: &str = ";%UNITS=MM\n*Mine, another\n;%TYPE=MODEL\n45, 0,0, 0,3\n";
    let mut from = editor(true);
    from.doc.set_custom_patterns(PAT.into());
    let mut lines = rectangle(&mut from, DVec2::ZERO, 300.0, 200.0);
    from.doc.begin();
    let p = [v(150.0, 260.0), v(200.0, 260.0), v(120.0, 300.0)].map(|q| from.doc.add_point(q));
    lines.push(from.doc.add_arc(p[0], p[1], p[2]).unwrap());
    from.doc.add_fill(Fill::new(
        lines[..4].to_vec(),
        v(10.0, 10.0),
        FillKind::Hatch(Hatch::new("Mine")),
    ));
    from.commit("Fill");
    from.selection = lines.into_iter().collect();
    let copy = from.make_block("Panel").unwrap();
    let panel = from.doc.instance(copy).unwrap().block;
    assert_eq!(from.doc.block(panel).unwrap().fills.len(), 1);
    let file = through_a_file(&block_drawing(&from.doc, panel, AS_DRAWN).unwrap(), "Panel");

    // (Back where it came from, it is the same block, for all its arc's rounding.)
    assert_eq!(from.insert_file_block(&file.blocks[0]).unwrap().0, panel);

    let pattern = |ed: &Editor, id| match &ed.doc.block(id).unwrap().fills[0].kind {
        FillKind::Hatch(h) => h.pattern.clone(),
        _ => panic!("a hatch"),
    };
    let mut ed = editor(true);
    let (id, _) = ed.insert_file_block(&file.blocks[0]).unwrap();
    assert_eq!(pattern(&ed, id), "Mine");
    assert!(ed.doc.custom_patterns().contains("Mine"));

    // A drawing with a different pattern of that name keeps it.
    let mut ed = editor(true);
    ed.doc.set_custom_patterns(OTHER.into());
    let (id, _) = ed.insert_file_block(&file.blocks[0]).unwrap();
    assert_eq!(pattern(&ed, id), "Mine (2)");
    let all = drift_draft::parse_pat(ed.doc.custom_patterns()).unwrap();
    assert_eq!(all.len(), 2);
    assert_ne!(all[0].lines, all[1].lines);
}

#[test]
fn a_whole_drawing_is_one_block_and_offers_the_blocks_in_it() {
    let (mut from, _) = table();
    let red = Rgb::parse("#C80000").unwrap();
    let mut layer = Layer::new("Red");
    layer.color = Some(red);
    layer.locked = true;
    let mut off = Layer::new("Off");
    off.visible = false;
    from.doc.begin();
    let (locked, hidden) = (from.doc.add_layer(layer), from.doc.add_layer(off));
    from.commit("Layers");
    let lines = rectangle(&mut from, v(3000.0, 0.0), 100.0, 100.0);
    let unseen = rectangle(&mut from, v(9000.0, 0.0), 100.0, 100.0);
    from.doc.begin();
    for (lines, layer) in [(&lines, locked), (&unseen, hidden)] {
        for id in lines {
            from.doc.set_entity_layer(*id, layer).unwrap();
        }
    }
    from.doc
        .add_text(SketchText::new("Label", DVec2::ZERO, 10.0));
    from.commit("Set up");

    // Named as the block in it, as a file may well be.
    let file = through_a_file(&from.doc, "Table");
    assert!(file.whole);
    assert_eq!(file.blocks.len(), 2);
    assert_eq!(file.left_out, ["4 objects on hidden layers"]);
    assert_eq!(file.blocks[0].block.texts.len(), 1, "its text goes in");
    let whole = &file.blocks[0].block;
    assert_eq!(whole.name, "Table");
    assert_eq!(
        whole.items.len(),
        8,
        "the copy's curves and the locked ones"
    );
    let colored = |c| {
        whole
            .items
            .iter()
            .filter(|i| i.appearance.color == Some(c))
            .count()
    };
    assert_eq!(colored(red), 4, "each keeps its layer's look");
    // Where they are in the drawing: the base point is its origin.
    let b = whole.bounds();
    assert!(near(b.max, v(3100.0, 1400.0)), "{b:?}");
    assert_eq!(file.blocks[1].block.name, "Table");
    assert_eq!(file.blocks[1].block.sets.len(), 1);
    let mut ed = editor(true);
    ed.insert_file_block(&file.blocks[1]).unwrap();
    let (whole, _) = ed.insert_file_block(&file.blocks[0]).unwrap();
    assert_eq!(ed.doc.block(whole).unwrap().name, "Table (2)");
}

/// A sketch drawn with relations, not made a block first, is a parametric one.
#[test]
fn a_drawing_with_relations_is_a_parametric_block() {
    let (mut from, table) = table();
    let copy = from.doc.instances().next().unwrap().0;
    from.edit_block(copy);
    let doc = from.doc.clone();
    drop(from);
    let mut ed = Editor::new(doc);
    ed.delete_block(table).unwrap();
    let file = through_a_file(&ed.doc, "Desk");
    let block = &file.blocks[0].block;
    assert_eq!(block.name, "Desk");
    let sketch = block.sketch.as_ref().expect("its relations are kept");
    let width = sketch.variable_named("Width").unwrap();
    assert_eq!(sketch.variable(width).unwrap().kind, Kind::Length);
}

#[test]
fn an_empty_or_unreadable_file_is_an_error() {
    let text = drift_io::save(&Document::new(), &Default::default());
    let read = |name: &str, bytes: &[u8]| BlockFile::read(name, bytes, units(true));
    assert!(read("Empty.drift", text.as_bytes()).is_err());
    assert!(read("Bad.drift", b"{ not a drawing").is_err());
    assert!(read("Bad.dwg", b"not a drawing").is_err());
    assert!(read("Bad.dxf", b"\xff\x00").is_err());
    assert!(read("notes.txt", b"hello").is_err());
}

#[test]
fn block_names_become_file_names() {
    assert_eq!(file_name("Door – 36\""), "Door – 36in");
    assert_eq!(file_name("Desk 17-1/2\" "), "Desk 17-1_2in");
    assert_eq!(file_name("a:b*c?"), "a_b_c_");
    assert_eq!(file_name("End. "), "End");
    assert_eq!(file_name("  "), "Block");
    assert_eq!(file_name("con"), "_con");
    assert_eq!(file_name("COM1.x"), "_COM1.x");
    assert_eq!(file_name("Console"), "Console");
}

/// The built-in library written out and read back is the built-in library: placed from the
/// files, a block is the one placed from the panel.
#[test]
fn the_library_as_files_is_the_library() {
    for metric in [true, false] {
        let mut ed = editor(metric);
        ed.add_library_blocks(library::all());
        let blocks = ed.doc.blocks().count();
        let files = library_files(units(metric));
        assert_eq!(files.len(), blocks);
        let paths: BTreeSet<String> = files
            .iter()
            .map(|f| format!("{}/{}", f.folders.join("/"), f.name).to_lowercase())
            .collect();
        assert_eq!(paths.len(), files.len(), "each has a file of its own");
        for f in &files {
            let read = through_a_file(&f.drawing, &f.name);
            assert_eq!(read.blocks.len(), 1, "{}", f.name);
            ed.insert_file_block(&read.blocks[0]).unwrap();
            assert_eq!(ed.doc.blocks().count(), blocks, "{} is another", f.name);
        }
    }
}

/// #820: a block's yes/no value, what it shows and a type with it unticked go to a file and
/// come back: saved and reopened, and inserted into another drawing.
#[test]
fn a_yes_no_value_goes_to_a_file_and_back() {
    let mut from = editor(true);
    let mut door = rectangle(&mut from, v(0.0, 0.0), 600.0, 400.0);
    from.doc.begin();
    let c = from.doc.add_point(v(500.0, 200.0));
    let knob = from.doc.add_circle(c, 30.0).unwrap();
    from.commit("Knob");
    from.selection = [knob].into();
    from.show_picked_by_new("Knob", true).unwrap();
    door.push(knob);
    from.selection = door.into_iter().collect();
    let copy = from.make_block("Door").unwrap();
    let block = from.doc.instance(copy).unwrap().block;
    let value = from.copy_values()[0].variable;
    from.add_type(block, "Plain", &[(value, "no".into())].into())
        .unwrap();
    from.set_copy_value(value, "no").unwrap();
    let circles = |ed: &Editor, copy: InstanceId| {
        ed.doc
            .instance_shown(copy)
            .iter()
            .filter(|i| matches!(i.shape, Shape::Circle { .. }))
            .count()
    };
    assert_eq!(circles(&from, copy), 0);

    // Saved and opened again: the drawing is the same, its copy still without its knob.
    let text = drift_io::save(&from.doc, &Default::default());
    let (opened, _) = drift_io::load(&text).unwrap();
    assert_eq!(opened.block(block), from.doc.block(block));
    assert_eq!(opened.instance_shown(copy).len(), 4);

    // Save block as, then Insert block from file into another drawing.
    let set = from.doc.instance(copy).unwrap().set;
    let file = through_a_file(&block_drawing(&from.doc, block, set).unwrap(), "Door");
    let mut ed = editor(true);
    let (id, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
    ed.place_instance(id, v(0.0, 0.0), 0.0, false);
    let placed = *ed.selected_instances.iter().next().unwrap();
    let mut i = *ed.doc.instance(placed).unwrap();
    i.set = set;
    ed.doc.begin();
    ed.doc.set_instance(placed, i).unwrap();
    ed.commit("As the file shows it");
    assert_eq!(circles(&ed, placed), 0, "as the copy that was saved");
    let values = ed.copy_values();
    assert_eq!(
        (values[0].name.as_str(), values[0].kind),
        ("Knob", Kind::YesNo)
    );
    ed.set_copy_value(values[0].variable, "yes").unwrap();
    assert_eq!(circles(&ed, placed), 1);
    let plain = ed.doc.block(id).unwrap().type_named("Plain").unwrap();
    ed.set_copy_type(Some(plain)).unwrap();
    assert_eq!(circles(&ed, placed), 0);
}

/// A 3D model comes in as three blocks to choose from: its plan, its front and its side,
/// each drawn from it at its size, the plan about its middle and the others standing on
/// their base points.
#[test]
fn a_3d_model_comes_in_as_its_plan_front_and_side() {
    use drift_io::model::test_models::{boxed, shaft, together};
    // A table 800 wide, 500 deep and 700 high (Z up, as an STL has it), with a round post
    // on it.
    let mesh = together(&[
        boxed(DVec3::new(0.0, 0.0, 0.0), DVec3::new(800.0, 500.0, 700.0)),
        shaft(&[(700.0, 100.0)], 900.0, 48).mapped(|v| v + DVec3::new(400.0, 250.0, 0.0)),
    ]);
    let file = BlockFile::of_model("Table.stl", &mesh, units(true)).unwrap();
    let names: Vec<&str> = file.blocks.iter().map(|b| b.block.name.as_str()).collect();
    assert_eq!(names, ["Table (plan)", "Table (front)", "Table (side)"]);
    assert!(!file.whole && file.left_out.is_empty());
    assert_eq!(file.notes, ["800 × 500 × 900 mm (wide × deep × high)"]);
    let bounds = |i: usize| file.blocks[i].block.bounds();
    let close = |b: drift_core::Bounds, min: [f64; 2], max: [f64; 2]| {
        b.min.distance(DVec2::from(min)) < 1e-6 && b.max.distance(DVec2::from(max)) < 1e-6
    };
    assert!(
        close(bounds(0), [-400.0, -250.0], [400.0, 250.0]),
        "{:?}",
        bounds(0)
    );
    assert!(
        close(bounds(1), [-400.0, 0.0], [400.0, 900.0]),
        "{:?}",
        bounds(1)
    );
    assert!(
        close(bounds(2), [-250.0, 0.0], [250.0, 900.0]),
        "{:?}",
        bounds(2)
    );
    // The plan shows the post as one circle, not as the 48 facets it was modelled with.
    let plan = &file.blocks[0].block;
    let circles = plan
        .items
        .iter()
        .filter(
            |i| matches!(i.shape, Shape::Circle { radius, .. } if (radius - 100.0).abs() < 1e-6),
        )
        .count();
    assert_eq!((circles, plan.items.len()), (1, 5), "{:?}", plan.items);
    // It goes into a drawing like any file's block.
    let mut ed = Editor::default();
    let (id, _) = ed.insert_file_block(&file.blocks[1]).unwrap();
    assert_eq!(ed.doc.block(id).unwrap().name, "Table (front)");
}

/// A model's file says no unit: one that would be smaller than anything drawn is taken to be
/// in metres (inches first in an imperial drawing), and the notes say so.
#[test]
fn a_tiny_3d_model_is_read_in_a_likelier_unit() {
    use drift_io::model::test_models::boxed;
    assert_eq!(model_unit(900.0, false), (1.0, None));
    assert_eq!(model_unit(0.9, false), (1000.0, Some("metres")));
    assert_eq!(model_unit(0.9, true), (25.4, Some("inches")));
    // (Too small for inches to make sense of in an imperial drawing: 0.05 in is 1.27 mm.)
    assert_eq!(model_unit(0.05, true), (1000.0, Some("metres")));
    assert_eq!(model_unit(0.0, false), (1.0, None));
    let mesh = boxed(DVec3::ZERO, DVec3::new(0.8, 0.5, 0.7));
    let file = BlockFile::of_model("table.stl", &mesh, units(true)).unwrap();
    assert_eq!(
        file.notes,
        ["800 × 500 × 700 mm (wide × deep × high)", "read as metres"]
    );
    let b = file.blocks[0].block.bounds();
    assert!((b.max - b.min).distance(DVec2::new(800.0, 500.0)) < 1e-6);
}

/// An OBJ file read by name: Y is up in it, so its plan is its X and Z.
#[test]
fn an_obj_file_is_read_as_blocks_with_y_up() {
    let obj = "\
v 0 0 0\nv 400 0 0\nv 400 900 0\nv 0 900 0\n\
v 0 0 300\nv 400 0 300\nv 400 900 300\nv 0 900 300\n\
f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 4 8 7 3\nf 1 5 8 4\nf 2 3 7 6\n";
    let file = BlockFile::read("Shelf.obj", obj.as_bytes(), units(true)).unwrap();
    assert_eq!(file.blocks.len(), 3);
    let size = |i: usize| {
        let b = file.blocks[i].block.bounds();
        b.max - b.min
    };
    assert!(
        size(0).distance(DVec2::new(400.0, 300.0)) < 1e-6,
        "{:?}",
        size(0)
    );
    assert!(
        size(1).distance(DVec2::new(400.0, 900.0)) < 1e-6,
        "{:?}",
        size(1)
    );
    assert!(
        size(2).distance(DVec2::new(300.0, 900.0)) < 1e-6,
        "{:?}",
        size(2)
    );
    // Anything else still isn't a block's file.
    assert!(BlockFile::read("Shelf.step", b"", units(true)).is_err());
}

/// A DXF drawing that holds 3D faces has their plan, front and side after its own blocks,
/// at the size its unit gives; a flat drawing has only its own, and solids that can't be
/// read are said.
#[test]
fn a_dxf_of_3d_faces_has_its_plan_front_and_side_too() {
    use std::fmt::Write as _;
    // A cabinet 60 × 40 × 90 cm as six 3DFACEs, in a drawing in centimetres.
    let corner = |i: usize| {
        let pick = |bit: usize, v: f64| if i & bit == 0 { 0.0 } else { v };
        [pick(1, 60.0), pick(2, 40.0), pick(4, 90.0)]
    };
    let mut faces = String::new();
    for quad in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        faces.push_str("0\n3DFACE\n8\n0\n");
        for (k, i) in quad.into_iter().enumerate() {
            let [x, y, z] = corner(i);
            let _ = write!(faces, "{}\n{x}\n{}\n{y}\n{}\n{z}\n", 10 + k, 20 + k, 30 + k);
        }
    }
    let dxf = |entities: &str| {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n5\n0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        )
    };
    let file = BlockFile::read("Cabinet.dxf", dxf(&faces).as_bytes(), units(true)).unwrap();
    let names: Vec<&str> = file.blocks.iter().map(|b| b.block.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Cabinet",
            "Cabinet (plan)",
            "Cabinet (front)",
            "Cabinet (side)"
        ]
    );
    assert!(file.whole, "the first is still the whole drawing");
    let size = |i: usize| {
        let b = file.blocks[i].block.bounds();
        b.max - b.min
    };
    assert!(
        size(1).distance(DVec2::new(600.0, 400.0)) < 1e-6,
        "{:?}",
        size(1)
    );
    assert!(
        size(2).distance(DVec2::new(600.0, 900.0)) < 1e-6,
        "{:?}",
        size(2)
    );
    assert!(
        size(3).distance(DVec2::new(400.0, 900.0)) < 1e-6,
        "{:?}",
        size(3)
    );
    assert_eq!(file.notes, ["600 × 400 × 900 mm (wide × deep × high)"]);
    // A flat drawing: its own block and nothing more; a solid in it is said.
    let line = "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n";
    let flat = BlockFile::read("Flat.dxf", dxf(line).as_bytes(), units(true)).unwrap();
    assert_eq!((flat.blocks.len(), flat.notes.len()), (1, 0));
    let solid = format!("{line}0\n3DSOLID\n8\n0\n1\nacis\n");
    let said = BlockFile::read("Solid.dxf", dxf(&solid).as_bytes(), units(true)).unwrap();
    assert_eq!(said.blocks.len(), 1);
    let cant = "1 3D solid (3DSOLID) can't be read: export it as a mesh";
    assert_eq!(said.notes, [cant]);
    // Nothing but a solid: no block, and the reason says what the trouble is.
    let only = BlockFile::read(
        "Only.dxf",
        dxf("0\n3DSOLID\n8\n0\n1\nacis\n").as_bytes(),
        units(true),
    );
    assert!(only.unwrap_err().ends_with(&format!("({cant})")));
    // Faces all in one plane are flat areas, not a model: the drawing's own block only.
    let flat_face = "0\n3DFACE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n50\n21\n0\n31\n0\n\
                     12\n50\n22\n30\n32\n0\n13\n0\n23\n30\n33\n0\n";
    let areas = BlockFile::read("Areas.dxf", dxf(flat_face).as_bytes(), units(true)).unwrap();
    assert_eq!((areas.blocks.len(), areas.notes.len()), (1, 0));
    // A face far off the rest: the model can't be drawn at that size, and the drawing's
    // own block still comes in, with the reason.
    let far = faces.replacen("10\n0\n", "10\n1e13\n", 1);
    let kept = BlockFile::read(
        "Far.dxf",
        dxf(&format!("{line}{far}")).as_bytes(),
        units(true),
    );
    let kept = kept.unwrap();
    assert_eq!(kept.blocks.len(), 1);
    assert!(
        kept.notes[0].starts_with("its 3D model can't be drawn: "),
        "{:?}",
        kept.notes
    );
}

/// A drawing that says no unit is in the drawing's own: its model's views are at the size its
/// curves are.
#[test]
fn a_dxf_with_no_unit_has_its_model_at_its_curves_size() {
    let mut faces = String::new();
    let corner = |i: usize| {
        let pick = |bit: usize, v: f64| if i & bit == 0 { 0.0 } else { v };
        [pick(1, 36.0), pick(2, 24.0), pick(4, 30.0)]
    };
    for quad in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        faces.push_str("0\n3DFACE\n8\n0\n");
        for (k, i) in quad.into_iter().enumerate() {
            let [x, y, z] = corner(i);
            faces.push_str(&format!(
                "{}\n{x}\n{}\n{y}\n{}\n{z}\n",
                10 + k,
                20 + k,
                30 + k
            ));
        }
    }
    let text = format!("0\nSECTION\n2\nENTITIES\n{faces}0\nENDSEC\n0\nEOF\n");
    // In an imperial drawing: inches, for the flat block and for the views alike.
    let file = BlockFile::read("Cabinet.dxf", text.as_bytes(), units(false)).unwrap();
    let width = |i: usize| {
        let b = file.blocks[i].block.bounds();
        b.max.x - b.min.x
    };
    assert_eq!(file.blocks.len(), 4);
    assert!((width(0) - 36.0 * 25.4).abs() < 1e-6, "{}", width(0));
    assert!((width(1) - 36.0 * 25.4).abs() < 1e-6, "{}", width(1));
}

/// A DXF drawing in millimetres: `blocks` its blocks, `entities` what it draws.
fn dxf_mm(blocks: &str, entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// A wedge (its faces a polyface mesh, which the flat import leaves out) 60 wide, 40 deep
/// and 90 high.
fn polyface_wedge() -> String {
    let mut s = String::from("0\nPOLYLINE\n8\n0\n66\n1\n70\n64\n71\n6\n72\n5\n");
    for [x, y, z] in [
        [0, 0, 0],
        [60, 0, 0],
        [60, 40, 0],
        [0, 40, 0],
        [0, 0, 90],
        [0, 40, 90],
    ] {
        s += &format!("0\nVERTEX\n8\n0\n70\n192\n10\n{x}\n20\n{y}\n30\n{z}\n");
    }
    for [a, b, c, d] in [
        [1, 4, 3, 2],
        [1, 2, 5, 0],
        [4, 6, 3, 0],
        [1, 5, 6, 4],
        [2, 3, 6, 5],
    ] {
        s += &format!("0\nVERTEX\n8\n0\n70\n128\n71\n{a}\n72\n{b}\n73\n{c}\n");
        if d != 0 {
            s += &format!("74\n{d}\n");
        }
    }
    s + "0\nSEQEND\n"
}

fn block_of_a_line(name: &str, length: f64) -> String {
    format!(
        "0\nBLOCK\n2\n{name}\n10\n0\n20\n0\n\
         0\nLINE\n8\n0\n10\n0\n20\n0\n11\n{length}\n21\n0\n0\nENDBLK\n"
    )
}

fn copy_of(name: &str, x: f64) -> String {
    format!("0\nINSERT\n8\n0\n2\n{name}\n10\n{x}\n20\n0\n")
}

const A_LINE: &str = "0\nLINE\n8\n0\n10\n0\n20\n5\n11\n50\n21\n5\n";

fn cad(text: &str) -> CadFile {
    CadFile::of_dxf("Part.dxf", text, units(true)).unwrap()
}

/// The parts the import dialog offers are the blocks Insert block offers of the same file, by
/// the same names, with the views all together beside them.
#[test]
fn a_cad_files_parts_are_its_blocks() {
    let blocks = block_of_a_line("DOOR", 80.0) + &block_of_a_line("SPARE", 9.0);
    let copies = copy_of("DOOR", 0.0) + &copy_of("DOOR", 200.0);
    let several = format!("{A_LINE}{copies}{}", polyface_wedge());
    for (text, more) in [
        (dxf_mm(&blocks, &several), 1),
        (dxf_mm(&blocks, &format!("{A_LINE}{copies}")), 0),
        (dxf_mm("", &polyface_wedge()), 1),
        (dxf_mm("", A_LINE), 0),
        // A block's own file, and one whose copy is somewhere else.
        (dxf_mm(&blocks, &copy_of("DOOR", 0.0)), 0),
        (dxf_mm(&blocks, &copy_of("DOOR", 10.0)), 0),
    ] {
        let file = BlockFile::read("Part.dxf", text.as_bytes(), units(true)).unwrap();
        let mut names: Vec<&str> = file.blocks.iter().map(|b| b.block.name.as_str()).collect();
        let read = cad(&text);
        let parts = read.parts();
        assert!(parts.iter().all(|p| !p.items.is_empty()));
        let all = parts.iter().filter(|p| p.part == CadPart::Views).count();
        assert_eq!(all, more);
        let mut offered: Vec<&str> = parts
            .iter()
            .filter(|p| p.part != CadPart::Views)
            .map(|p| match p.part {
                CadPart::Whole => names[0],
                _ => p.name.as_str(),
            })
            .collect();
        names.sort_unstable();
        offered.sort_unstable();
        assert_eq!(offered, names);
        for p in &parts {
            let name = read.part_name(&p.part).unwrap_or_default();
            assert_eq!(name, p.name, "found again by its name");
        }
    }
}

/// A view comes in by itself at the model's size, as its block does, and all three laid out
/// for third or first angle.
#[test]
fn a_view_of_a_cad_files_model_is_a_drawing() {
    use drift_io::model::Angle;
    let read = cad(&dxf_mm("", &polyface_wedge()));
    // (Nothing flat to draw: it starts on what there is.)
    assert_eq!(read.first_part(), CadPart::Views);
    let bounds = |part: &CadPart, angle: Angle| {
        let import = read.part(part, angle).unwrap();
        import
            .entities
            .iter()
            .fold(drift_core::Bounds::EMPTY, |mut all, e| {
                all.include(e.shape.bounds().min);
                all.include(e.shape.bounds().max);
                all
            })
    };
    let b = bounds(&CadPart::View(Side::Front), Angle::Third);
    assert!(b.min.distance(v(-30.0, 0.0)) < 1e-6 && b.max.distance(v(30.0, 90.0)) < 1e-6);
    let b = bounds(&CadPart::View(Side::Top), Angle::Third);
    assert!(b.min.distance(v(-30.0, -20.0)) < 1e-6 && b.max.distance(v(30.0, 20.0)) < 1e-6);
    // The front's middle at the origin, the plan above it and the side to its right.
    let gap = 90.0 * drift_io::model::VIEW_GAP;
    let b = bounds(&CadPart::Views, Angle::Third);
    assert!(b.min.distance(v(-30.0, -45.0)) < 1e-6, "{b:?}");
    let far = v(30.0 + gap + 40.0, 45.0 + gap + 40.0);
    assert!(b.max.distance(far) < 1e-6, "{b:?}");
    // First angle: below it, and to its left.
    let b = bounds(&CadPart::Views, Angle::First);
    assert!(b.max.distance(v(30.0, 45.0)) < 1e-6, "{b:?}");
    assert!((b.min + far).length() < 1e-6, "{b:?}");
}

/// A part of a file as an underlay says which: a newer version of the whole file doesn't
/// take its place.
#[test]
fn an_underlay_of_a_part_isnt_the_files() {
    let text = dxf_mm("", &format!("{A_LINE}{}", polyface_wedge()));
    let read = cad(&text);
    let part = CadPart::View(Side::Front);
    let import = read.part(&part, drift_io::model::Angle::Third).unwrap();
    let mut ed = editor(true);
    let name = read.part_name(&part).unwrap();
    let made = ed
        .import_cad_part_underlay("Part.dxf", &name, &import, 1.0)
        .unwrap();
    assert_eq!(ed.doc.underlay(made.id).unwrap().name, "Part (front)");
    let refused = ed.replace_underlay(made.id, "Part.dxf", text.as_bytes());
    assert!(refused.is_err());
}

#[cfg(feature = "dwg")]
#[test]
fn a_dwg_of_3d_faces_has_views_too() {
    let bytes = drift_io::dwg_import::box_of_faces([60.0, 40.0, 90.0]);
    let read = CadFile::of_dwg("Box.dwg", &bytes, units(true)).unwrap();
    let names: Vec<String> = read.parts().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["", "", "Box (plan)", "Box (front)", "Box (side)"]);
    let file = BlockFile::read("Box.dwg", &bytes, units(true)).unwrap();
    assert_eq!(file.blocks.len(), 4);
}
