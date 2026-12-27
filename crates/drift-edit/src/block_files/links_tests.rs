//! Blocks that follow files.

use super::*;
use drift_core::BlockLink;

fn link(path: &str, contents: &str) -> BlockLink {
    BlockLink {
        path: path.into(),
        relative: String::new(),
        block: String::new(),
        sum: Some(BlockLink::sum_of(contents.as_bytes())),
    }
}

/// A drawing with nothing in it, and the table's file to link.
fn host_and_file() -> (Editor, BlockFile) {
    let (there, block) = table();
    let doc = block_drawing(&there.doc, block, AS_DRAWN).unwrap();
    (editor(true), through_a_file(&doc, "table"))
}

/// The table's file with the table `by` deep.
fn deeper_file(by: f64) -> BlockFile {
    let (there, block) = table();
    let doc = block_drawing(&there.doc, block, AS_DRAWN).unwrap();
    let mut there = Editor::new(doc);
    let copy = there.doc.instances().next().unwrap().0;
    there.edit_block(copy);
    let depth = there
        .doc
        .constraints()
        .find(|(_, c)| c.value().is_some_and(|v| (v - 400.0).abs() < 1e-6))
        .unwrap()
        .0;
    there.type_dimension_text(depth, &by.to_string()).unwrap();
    there.finish_block_edit();
    through_a_file(&there.doc, "table")
}

#[test]
fn a_linked_block_is_the_files_and_says_so() {
    let (mut ed, file) = host_and_file();
    let steps = ed.history.recorded();
    let (id, set) = ed
        .link_file_block(&file.blocks[0], link("/work/table.drift", "one"))
        .unwrap();
    assert_eq!(ed.history.recorded(), steps + 1);
    let copy = placed(&mut ed, id, set);
    assert!(near(size(&ed, copy), v(600.0, 400.0)));
    let linked = ed.linked_blocks();
    assert_eq!(linked.len(), 1);
    assert_eq!((linked[0].id, linked[0].copies), (id, 1));
    assert_eq!(linked[0].link.file_name(), "table.drift");

    // Linked again, it is the same block; inserted plainly, another that follows nothing.
    let again = ed
        .link_file_block(&file.blocks[0], link("/work/table.drift", "one"))
        .unwrap();
    assert_eq!(again.0, id);
    let (plain, _) = ed.insert_file_block(&file.blocks[0]).unwrap();
    assert_ne!(plain, id);
    assert!(ed.doc.block(plain).unwrap().link.is_none());
    assert_eq!(ed.linked_blocks().len(), 1);

    // It goes through the drawing's own file.
    let text = drift_io::save(&ed.doc, &Default::default());
    let (read, _) = drift_io::load(&text).unwrap();
    assert_eq!(read.block(id).unwrap().link, ed.doc.block(id).unwrap().link);
}

#[test]
fn a_linked_block_is_drawn_again_from_its_file() {
    let (mut ed, file) = host_and_file();
    let (id, set) = ed
        .link_file_block(&file.blocks[0], link("/work/table.drift", "one"))
        .unwrap();
    let copy = placed(&mut ed, id, set);
    let turned = Instance {
        angle: 30.0,
        ..*ed.doc.instance(copy).unwrap()
    };
    ed.doc.begin();
    ed.doc.set_instance(copy, turned).unwrap();
    ed.commit("Turn");
    let was = drift_io::save(&ed.doc, &Default::default());

    // The same file again: nothing to draw, though it is another version by its sum.
    let same = ed
        .plan_link_update(id, &file, link("/work/table.drift", "one again"))
        .unwrap();
    assert!(!same.redraws(&ed.doc));

    let newer = deeper_file(500.0);
    let plan = ed
        .plan_link_update(id, &newer, link("/work/table.drift", "two"))
        .unwrap();
    assert!(plan.lost.is_empty(), "{:?}", plan.lost);
    assert!(plan.redraws(&ed.doc));
    let steps = ed.history.recorded();
    assert!(ed.update_linked_block(&plan).unwrap());
    assert_eq!(ed.history.recorded(), steps + 1);
    assert_eq!(*ed.doc.instance(copy).unwrap(), turned, "where it was");
    let b = ed.doc.block(id).unwrap();
    assert!(near(b.bounds().size(), v(600.0, 500.0)));
    assert_eq!(b.link, Some(link("/work/table.drift", "two")));
    assert_eq!(b.name, "Table");

    ed.undo();
    assert_eq!(drift_io::save(&ed.doc, &Default::default()), was);
}

#[test]
fn a_linked_block_is_changed_in_its_file_not_here() {
    let (mut ed, file) = host_and_file();
    let (id, set) = ed
        .link_file_block(&file.blocks[0], link("/work/table.drift", "one"))
        .unwrap();
    let copy = placed(&mut ed, id, set);
    let was = drift_io::save(&ed.doc, &Default::default());

    ed.edit_block(copy);
    assert!(ed.block_edit.is_none());
    let why = ed.out.notice.take().unwrap();
    assert!(
        why.contains("table.drift") && why.contains("unlink"),
        "{why}"
    );
    assert!(ed.set_base_point(copy, v(10.0, 10.0)).is_err());
    assert!(ed.add_type(id, "Deep", &Default::default()).is_err());
    assert_eq!(drift_io::save(&ed.doc, &Default::default()), was);

    // A copy made unique is a block of its own, to change here.
    ed.selected_instances = [copy].into();
    let own = ed.make_unique().unwrap();
    assert!(ed.doc.block(own).unwrap().link.is_none());
    ed.undo();

    // Saved to a file of its own, it follows nothing there.
    let saved = block_drawing(&ed.doc, id, AS_DRAWN).unwrap();
    assert!(saved.blocks().all(|(_, b)| b.link.is_none()));

    // Unlinked, it is a block like any other, with what it had.
    assert!(ed.set_block_link(id, None));
    assert!(ed.linked_blocks().is_empty());
    ed.edit_block(copy);
    assert!(ed.block_edit.is_some());
    ed.finish_block_edit();
    ed.undo();
}

#[test]
fn a_link_follows_the_whole_drawing_or_a_block_by_name() {
    let (there, _) = table();
    // (The table's own drawing: a rectangle's lines, made a block, with a copy of it.)
    let file = through_a_file(&there.doc, "plan");
    assert!(file.whole);
    assert_eq!(file.link_name(0), "");
    assert_eq!(file.link_name(1), "Table");
    let whole = link("/work/plan.drift", "one");
    assert_eq!(file.linked(&whole), Ok(0));
    let named = BlockLink {
        block: "table".into(),
        ..whole.clone()
    };
    assert_eq!(file.linked(&named), Ok(1));
    let gone = BlockLink {
        block: "Chair".into(),
        ..whole
    };
    assert!(file.linked(&gone).unwrap_err().contains("Chair"));
}

#[test]
fn a_link_is_read_as_an_older_build_may_have_left_it() {
    let (mut ed, file) = host_and_file();
    let (id, _) = ed
        .link_file_block(&file.blocks[0], link("/work/table.drift", "one"))
        .unwrap();
    let text = drift_io::save(&ed.doc, &Default::default());
    let sum = format!("{:016x}", BlockLink::sum_of(b"one"));
    assert!(text.contains(&sum), "the sum is written as hex");
    // A sum that isn't one is unknown; a link to no file is none.
    let (read, _) = drift_io::load(&text.replace(&sum, "what")).unwrap();
    assert_eq!(read.block(id).unwrap().link.as_ref().unwrap().sum, None);
    let (read, _) = drift_io::load(&text.replace("/work/table.drift", " ")).unwrap();
    assert_eq!(read.block(id).unwrap().link, None);
    // A block changed by a build that doesn't know links no longer holds the version it
    // says: the file is read again.
    assert!(text.contains("\"name\":\"Table\""), "{text}");
    let renamed = text.replace("\"name\":\"Table\"", "\"name\":\"Desk\"");
    let (read, _) = drift_io::load(&renamed).unwrap();
    let link = read.block(id).unwrap().link.clone().unwrap();
    assert_eq!((link.path.as_str(), link.sum), ("/work/table.drift", None));
}

/// A drawing's text goes into its block: a copy shows it where it is, scaled and turned
/// with it, and a mirrored copy's reads forwards over the same place.
#[test]
fn a_whole_drawing_keeps_its_text() {
    let mut from = editor(true);
    rectangle(&mut from, v(0.0, 0.0), 600.0, 400.0);
    from.doc.begin();
    let mut label = drift_core::SketchText::new("Kitchen", v(100.0, 150.0), 50.0);
    label.angle = 30.0;
    from.doc.add_text(label.clone());
    from.commit("Label");
    let file = through_a_file(&from.doc, "plan");
    assert!(file.whole);
    assert_eq!(file.left_out, Vec::<String>::new());
    let whole = &file.blocks[0].block;
    assert_eq!(whole.texts.len(), 1);
    assert_eq!(whole.texts[0].text, "Kitchen");
    assert!(near(whole.texts[0].at, v(100.0, 150.0)));

    let mut ed = editor(true);
    let (id, set) = ed
        .link_file_block(&file.blocks[0], link("/work/plan.drift", "one"))
        .unwrap();
    let copy = placed(&mut ed, id, set);
    let turned = Instance {
        at: v(1000.0, 0.0),
        angle: 90.0,
        scale: 2.0,
        ..*ed.doc.instance(copy).unwrap()
    };
    ed.doc.begin();
    ed.doc.set_instance(copy, turned).unwrap();
    ed.commit("Turn");
    let shown = ed.doc.instance_texts(copy);
    assert!(near(shown[0].at, v(1000.0 - 300.0, 200.0)));
    assert_eq!((shown[0].height, shown[0].angle), (100.0, 120.0));
    // The letters are drawn, and are part of what the copy is picked by.
    let outlines = ed.instance_text_outlines(copy);
    assert!(outlines[0].1.len() > 20, "{}", outlines[0].1.len());
    let b = ed.instance_bounds(copy);
    assert!(b.max.y > 200.0 && b.min.x < 1000.0 - 300.0, "{b:?}");

    // Mirrored, it reads forwards: from the other end, turned the other way.
    let mirrored = Instance {
        at: DVec2::ZERO,
        angle: 0.0,
        scale: 1.0,
        mirror: true,
        ..turned
    };
    let t = mirrored.apply_text(&label);
    assert!(near(t.at, v(-100.0, 150.0)));
    assert_eq!((t.angle, t.align), (-30.0, drift_core::TextAlign::Right));

    // It goes through the drawing's file, and a text-only change is a newer version.
    let text = drift_io::save(&ed.doc, &Default::default());
    let (read, _) = drift_io::load(&text).unwrap();
    assert_eq!(
        read.block(id).unwrap().texts,
        ed.doc.block(id).unwrap().texts
    );
    from.doc.begin();
    let (tid, _) = from.doc.texts().next().unwrap();
    let renamed = drift_core::SketchText {
        text: "Pantry".into(),
        ..from.doc.text(tid).unwrap().clone()
    };
    from.doc.set_text(tid, renamed);
    from.commit("Rename");
    let newer = through_a_file(&from.doc, "plan");
    let plan = ed
        .plan_link_update(id, &newer, link("/work/plan.drift", "two"))
        .unwrap();
    assert!(plan.redraws(&ed.doc) && plan.lost.is_empty());
    ed.update_linked_block(&plan).unwrap();
    assert_eq!(ed.doc.block(id).unwrap().texts[0].text, "Pantry");

    // Exploded, the copy's text is the drawing's, where the copy showed it.
    ed.selected_instances = [copy].into();
    ed.explode_selected();
    let (_, loose) = ed.doc.texts().next().unwrap();
    assert_eq!(loose.text, "Pantry");
    assert!(near(loose.at, v(1000.0 - 300.0, 200.0)));
    assert_eq!((loose.height, loose.angle), (100.0, 120.0));
}

/// A drawing of text alone is a block of text alone.
#[test]
fn a_drawing_of_text_alone_is_a_block() {
    let mut from = editor(true);
    from.doc.begin();
    from.doc.add_text(drift_core::SketchText::new(
        "General notes",
        v(0.0, 0.0),
        30.0,
    ));
    from.commit("Notes");
    let file = through_a_file(&from.doc, "notes");
    let whole = &file.blocks[0].block;
    assert!(whole.items.is_empty());
    assert_eq!(whole.texts.len(), 1);
    let mut ed = editor(true);
    let (id, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
    let copy = placed(&mut ed, id, set);
    assert!(!ed.instance_bounds(copy).is_empty());
}
