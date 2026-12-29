//! Files: save, close and open again; an autosaved session this Drift can't restore kept as
//! a file of its own; a file from a newer Drift opened and saved with its extras kept (#165).

use super::tabs::add_point;
use super::*;
use crate::ui_tests::import::drop_file;

#[test]
fn smoke_files_save_close_and_reopen() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::Solid);
    let drawn = positions(&h);
    let fills = h.state().drawing.editor.doc.fills().count();
    // Saved to its file (Save As's dialog is the system's: the path it would give).
    let dir = scratch_dir("smoke-files");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Saved.drift");
    h.state_mut().drawing.file.path = Some(path.clone());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    assert!(path.exists(), "written");
    assert!(!h.state().is_dirty(), "saved");
    // Closed (Ctrl+W), with nothing to ask: a new, empty drawing is left.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::W);
    h.run_steps(2);
    assert!(h.state().pending.is_none(), "nothing unsaved to ask about");
    assert!(h.state().drawing.editor.doc.is_empty());
    assert_eq!(h.state().drawing_count(), 1);
    // Open recent → Saved.drift: the drawing as it was.
    open_menu(&mut h, "File");
    h.get_by_label_contains("Open recent").hover();
    h.run();
    h.run();
    h.get_by_label("Saved.drift").click();
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.drawing.file.name, "Saved.drift");
    assert_eq!(app.drawing.file.path.as_deref(), Some(path.as_path()));
    assert!(!app.is_dirty());
    assert_eq!(positions(&h), drawn);
    assert_eq!(h.state().drawing.editor.doc.fills().count(), fills);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An autosaved session from a newer Drift is kept as a file of its own, said in a window,
/// and never autosaved over.
#[test]
fn smoke_files_recovered_session_is_kept() {
    let Some(mut h) = harness() else { return };
    let (mut storage, text) = newer_session();
    let dir = scratch_dir("smoke-recovered");
    h.state_mut()
        .restore_session_keeping_in(&storage, Some(dir.clone()));
    h.run();
    let kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(std::fs::read_to_string(&kept[0]).unwrap(), text);
    assert!(h.state().unrestored.is_some(), "said so");
    assert!(
        h.state().drawing.editor.doc.is_empty(),
        "a new drawing instead"
    );
    h.get_by_label("OK").click();
    h.run();
    assert!(h.state().unrestored.is_none());
    eframe::App::save(h.state_mut(), &mut storage);
    assert_eq!(
        std::fs::read_to_string(&kept[0]).unwrap(),
        text,
        "untouched"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// #165: a file with a field and a table this Drift doesn't know opens, and saving it after an
/// edit writes them back.
#[test]
fn smoke_files_unknown_fields_are_saved_back() {
    let Some(mut h) = harness() else { return };
    let plain = drift_io::save(&drift_core::demo::mounting_plate(), &Default::default());
    let point = r#"{"type":"point","id":"e1","#;
    assert_eq!(plain.matches(point).count(), 1);
    let text = plain
        .replacen(point, r#"{"type":"point","id":"e1","weld":"fillet","#, 1)
        .replacen('{', r#"{"survey":{"datum":"OD"},"#, 1);
    let dir = scratch_dir("smoke-unknown");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Newer.drift");
    std::fs::write(&path, &text).unwrap();
    // Dropped on the window, it opens as the drawing.
    drop_file(&mut h, &path);
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.name, "Newer.drift");
    assert!(!h.state().drawing.editor.doc.is_empty());
    // An edit somewhere else, then Ctrl+S: no question, and the extras are still there.
    view(&mut h, DVec2::new(-50.0, -50.0), DVec2::new(250.0, 150.0));
    rectangle(
        &mut h,
        DVec2::new(160.0, 100.0),
        DVec2::new(200.0, 130.0),
        Fill::No,
    );
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    assert!(
        h.state().drawing.lossy_save.is_none(),
        "nothing is lost: no question"
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_ne!(saved, text, "the edit is saved");
    assert!(saved.contains(r#""weld":"fillet""#), "the unknown field");
    assert!(saved.contains(r#""datum":"OD""#), "the unknown table");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawing whose saved text, read back, holds exactly two copies of one block of `items`
/// items, no group and nothing loose (#322).
#[track_caller]
fn saved_finished(text: &str, items: usize) {
    let (doc, _) = drift_io::load(text).expect("the saved drawing reads back");
    assert_eq!(doc.instances().count(), 2, "one copy each, none doubled");
    let blocks: Vec<_> = doc.blocks().collect();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].1.items.len(), items, "the block as it now stands");
    assert_eq!(doc.groups().count(), 0, "no \"Editing …\" group");
    assert!(doc.is_empty(), "no loose curves: {} entities", doc.len());
}

/// #322: saving while a block is edited in place (Ctrl+S, and the autosave a restored session
/// comes from) writes the drawing as if editing had finished, and the edit goes on.
#[test]
fn smoke_files_save_during_block_edit_writes_it_finished() {
    let Some(mut h) = harness() else { return };
    // A 40 × 30 block with two copies, in a file.
    let text = {
        let mut ed = drift_edit::editor::Editor::new(drift_core::Document::new());
        ed.doc.begin();
        let p = [(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]
            .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
        ed.selection = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        ed.commit("Rectangle");
        let copy = ed.make_block("Box").unwrap();
        let i = *ed.doc.instance(copy).unwrap();
        ed.place_instance(i.block, i.at + DVec2::new(80.0, 0.0), 0.0, false);
        drift_io::save(&ed.doc, &Default::default())
    };
    let dir = scratch_dir("smoke-save-block-edit");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Blocks.drift");
    std::fs::write(&path, &text).unwrap();
    drop_file(&mut h, &path);
    h.run_steps(2);
    view(&mut h, DVec2::new(-10.0, -20.0), DVec2::new(130.0, 50.0));
    let inside = screen(&h, DVec2::new(10.0, 15.0));
    double_click(&mut h, inside);
    assert!(h.state().drawing.editor.block_edit.is_some(), "editing");
    // A line drawn in the block.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(DVec2::new(5.0, 5.0)),
            ed.doc.add_point(DVec2::new(35.0, 5.0)),
        );
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
    }
    h.run();
    let edit = h.state().drawing.editor.block_edit;
    let undo = h
        .state()
        .drawing
        .editor
        .history
        .undo_label()
        .map(str::to_owned);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    assert!(!h.state().is_dirty(), "saved");
    saved_finished(&std::fs::read_to_string(&path).unwrap(), 5);
    // The autosave's text the same.
    {
        let app = h.state_mut();
        let meta = app.drawing.file.meta.clone();
        saved_finished(&crate::session_text(&mut app.drawing.editor, &meta), 5);
    }
    // Still editing, with nothing undone or added.
    let app = h.state();
    assert_eq!(app.drawing.editor.block_edit, edit);
    assert_eq!(
        app.drawing.editor.history.undo_label().map(str::to_owned),
        undo
    );
    assert_eq!(app.drawing.editor.doc.groups().count(), 1);
    assert!(h.query_by_label("Finish editing").is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(
        h.state().drawing.editor.block_edit.is_none(),
        "Esc finishes"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The record types (group 0) in a DXF file.
fn dxf_kinds(dxf: &str) -> Vec<&str> {
    let lines: Vec<&str> = dxf.lines().map(str::trim).collect();
    lines
        .chunks(2)
        .filter(|p| p.len() == 2 && p[0] == "0")
        .map(|p| p[1])
        .collect()
}

#[test]
fn smoke_files_dxf_export_opens_in_autocad_and_comes_back() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-100.0, -60.0), DVec2::new(120.0, 80.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::Solid);
    // An ellipse, a pen curve and text outside ASCII: AutoCAD discarded the whole R12 file
    // at the first ELLIPSE or SPLINE, and the text came out as question marks.
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let [c, m, n] = [v(-50.0, 0.0), v(-20.0, 10.0), v(-55.0, 15.0)].map(|p| ed.doc.add_point(p));
    ed.doc.add_ellipse(c, m, n).unwrap();
    let p = [
        v(10.0, -40.0),
        v(10.0, -10.0),
        v(60.0, -5.0),
        v(70.0, -40.0),
    ]
    .map(|q| ed.doc.add_point(q));
    ed.doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
    ed.doc.add_text(drift_core::SketchText::new(
        "Café ½ – 2 m²",
        v(0.0, 50.0),
        5.0,
    ));
    ed.commit("Shapes");
    h.run();
    let painter = painter(&h);
    let dxf = h.state_mut().dxf_text(&painter);
    assert!(dxf.contains("AC1009"));
    let newer: Vec<&str> = dxf_kinds(&dxf)
        .into_iter()
        .filter(|k| matches!(*k, "ELLIPSE" | "SPLINE" | "LWPOLYLINE" | "MTEXT" | "HATCH"))
        .collect();
    assert!(newer.is_empty(), "entities R12 doesn't have: {newer:?}");
    assert!(dxf.is_ascii() && !dxf.contains('?'));
    // Imported back with File → Import…, the text reads the same and the curves arrive.
    let curves_before = curves(&h, &ids(&h)).len();
    let path = temp_file("dxf-export", "export.dxf", dxf.as_bytes());
    open_menu(&mut h, "File");
    h.get_by_label("Import…").click();
    h.run();
    h.state().files.open_path(&path);
    h.run_steps(3);
    h.get_by_label("Import").click();
    h.run_steps(3);
    let texts: Vec<String> = h
        .state()
        .drawing
        .editor
        .doc
        .texts()
        .map(|(_, t)| t.text.clone())
        .collect();
    assert_eq!(
        texts.iter().filter(|t| *t == "Café ½ – 2 m²").count(),
        2,
        "{texts:?}"
    );
    assert!(
        curves(&h, &ids(&h)).len() > curves_before + 6,
        "the curves came back"
    );
    let _ = std::fs::remove_file(&path);
}

/// File → Export → DWG / DXF… offers DWG and DXF for AutoCAD 2018 and DXF R12; the DWG
/// comes back with its fills, hatches, ellipse and a mirrored copy of a block whose hatch is
/// in the block.
#[test]
fn smoke_files_dwg_export_keeps_fills_hatches_and_blocks() {
    use crate::output::CadFormat;
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-80.0, -60.0), DVec2::new(140.0, 80.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::Solid);
    let (sides, hatch) = rectangle(
        &mut h,
        DVec2::new(60.0, 0.0),
        DVec2::new(100.0, 30.0),
        Fill::Hatch,
    );
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection.extend(sides);
    ed.selected_fills.extend(hatch);
    let copy = ed.make_block("Panel").unwrap();
    let mut mirrored = *ed.doc.instance(copy).unwrap();
    mirrored.mirror = true;
    ed.doc.begin();
    ed.doc.set_instance(copy, mirrored).unwrap();
    let [c, m, n] = [v(-50.0, 0.0), v(-20.0, 10.0), v(-55.0, 15.0)].map(|p| ed.doc.add_point(p));
    ed.doc.add_ellipse(c, m, n).unwrap();
    ed.commit("Shapes");
    h.run();
    let block_fills = |h: &Harness<'_, DriftApp>| -> usize {
        h.state()
            .drawing
            .editor
            .doc
            .blocks()
            .map(|(_, b)| b.fills.len())
            .sum()
    };
    assert_eq!(block_fills(&h), 1, "the hatch went into the block");
    // The dialog offers the three, DWG first; Cancel closes it.
    open_menu(&mut h, "File");
    h.get_by_label_contains("Export").click();
    h.run();
    h.get_by_label("DWG / DXF…").click();
    h.run();
    assert!(h.state().cad_dialog);
    assert_eq!(h.state().cad_format, CadFormat::Dwg);
    h.get_by_label(CadFormat::DxfR12.label()).click();
    h.run();
    assert_eq!(h.state().cad_format, CadFormat::DxfR12);
    h.get_by_label(CadFormat::Dwg.label()).click();
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert!(!h.state().cad_dialog);
    // The DWG, imported back with File → Import….
    let painter = painter(&h);
    let dwg = h.state_mut().cad_bytes(&painter, CadFormat::Dwg).unwrap();
    assert!(dwg.starts_with(b"AC1032"));
    let doc = &h.state().drawing.editor.doc;
    let fills_before = doc.fills().count();
    let copies_before = doc.instances().count();
    let path = temp_file("dwg-export", "export.dwg", &dwg);
    open_menu(&mut h, "File");
    h.get_by_label("Import…").click();
    h.run();
    h.state().files.open_path(&path);
    h.run_steps(3);
    h.get_by_label("Import").click();
    h.run_steps(3);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.fills().count(), fills_before + 1, "the solid fill");
    assert_eq!(doc.instances().count(), copies_before + 1, "the copy");
    assert_eq!(block_fills(&h), 2, "the hatch, in its block");
    let doc = &h.state().drawing.editor.doc;
    assert!(
        doc.instances().filter(|(_, c)| c.mirror).count() == 2,
        "still mirrored"
    );
    let ellipses = doc
        .iter()
        .filter(|(id, _)| matches!(doc.shape(*id), Some(drift_core::Shape::Ellipse { .. })))
        .count();
    assert_eq!(ellipses, 2, "a true ellipse");
    let _ = std::fs::remove_file(&path);
}

/// File → Import… of `name` with `contents`, as the system's file dialog would hand it over.
fn import_from_menu(h: &mut Harness<'_, DriftApp>, test: &str, name: &str, contents: &[u8]) {
    let path = temp_file(test, name, contents);
    open_menu(h, "File");
    h.get_by_label("Import…").click();
    h.run();
    h.state().files.open_path(&path);
    h.run_steps(3);
    h.get_by_label("Import").click();
    h.run_steps(3);
    let _ = std::fs::remove_file(&path);
}

/// A block with copies on two layers exports as one block whose copies each show their own
/// layer's look (DWG and R12), and R12 keeps "Walls new" and "walls_new" two layers. Each
/// export is imported into a new drawing (into the same one, R12's upper-case WALLS_NEW
/// would join the drawing's "walls_new", as names are matched ignoring case).
#[test]
fn smoke_files_cad_export_block_copies_keep_their_own_layer_look() {
    use crate::output::CadFormat;
    use drift_core::{Layer, LineType, LineWeight, Rgb};
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(140.0, 60.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(20.0, 20.0), Fill::No);
    let (red, blue) = (Rgb([255, 0, 0]), Rgb([0, 0, 255]));
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection.extend(sides);
    let copy = ed.make_block("Square").unwrap();
    ed.doc.begin();
    let walls = ed.doc.add_layer(Layer {
        color: Some(red),
        weight: LineWeight(50),
        ..Layer::new("Walls new")
    });
    let hidden = ed.doc.add_layer(Layer {
        color: Some(blue),
        weight: LineWeight(18),
        line_type: LineType::Dashed,
        ..Layer::new("walls_new")
    });
    let mut first = *ed.doc.instance(copy).unwrap();
    first.layer = walls;
    ed.doc.set_instance(copy, first).unwrap();
    let mut second = first;
    second.at += DVec2::new(100.0, 0.0);
    second.layer = hidden;
    // (A new copy goes on the layer in use; then it is moved.)
    let second_id = ed.doc.add_instance(second).unwrap();
    ed.doc.set_instance(second_id, second).unwrap();
    ed.commit("Copies on two layers");
    h.run();
    let painter = painter(&h);
    let files = [CadFormat::Dwg, CadFormat::DxfR12]
        .map(|f| (f, h.state_mut().cad_bytes(&painter, f).unwrap()));
    for (format, bytes) in files {
        let name = if format == CadFormat::Dwg {
            "copies.dwg"
        } else {
            "copies.dxf"
        };
        let doc = h.state().new_document();
        h.state_mut()
            .replace_document(doc, "new".into(), None, Default::default(), true);
        h.run();
        import_from_menu(&mut h, "cad-copies", name, &bytes);
        let doc = &h.state().drawing.editor.doc;
        let copies: Vec<_> = doc.instances().map(|(_, c)| *c).collect();
        assert_eq!(copies.len(), 2, "{name}: both copies");
        assert_eq!(
            copies[0].block, copies[1].block,
            "{name}: one block, not one per look"
        );
        assert_eq!(doc.blocks().count(), 1, "{name}");
        let mut colours: Vec<_> = copies
            .iter()
            .map(|c| doc.layer(c.layer).and_then(|l| l.color))
            .collect();
        colours.sort_unstable_by_key(|c| c.map(|c| c.0));
        assert_eq!(
            colours,
            [Some(blue), Some(red)],
            "{name}: each on its own layer"
        );
        let block = doc.block(copies[0].block).unwrap();
        assert!(
            block.items.iter().all(|it| it.appearance.is_by_layer()),
            "{name}: the block's sides take their copy's look"
        );
    }
}

/// Equal dashes and a 0.30 mm line come in alike from SVG and DXF: dashed, 0.30 mm.
#[test]
fn smoke_files_dashed_line_comes_in_alike_from_svg_and_dxf() {
    use drift_core::{LineType, LineWeight};
    let Some(mut h) = harness() else { return };
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm"
 viewBox="0 0 100 100"><path d="M10 50 L60 50" stroke="black" fill="none"
 stroke-width="0.3" stroke-dasharray="6 2 6 2"/></svg>"#;
    let dxf = [
        "0", "SECTION", "2", "TABLES", "0", "TABLE", "2", "LTYPE", "0", "LTYPE", "2", "EVEN", "70",
        "0", "3", "Even", "72", "65", "73", "4", "40", "16", "49", "6", "49", "-2", "49", "6",
        "49", "-2", "0", "ENDTAB", "0", "ENDSEC", "0", "SECTION", "2", "ENTITIES", "0", "LINE",
        "8", "L", "6", "EVEN", "370", "30", "10", "0", "20", "0", "30", "0", "11", "50", "21", "0",
        "31", "0", "0", "ENDSEC", "0", "EOF",
    ]
    .join("\n");
    for (name, contents) in [
        ("dashed.svg", svg.as_bytes()),
        ("dashed.dxf", dxf.as_bytes()),
    ] {
        let before = ids(&h);
        import_from_menu(&mut h, "dashes", name, contents);
        let doc = &h.state().drawing.editor.doc;
        let new: Vec<_> = curves(&h, &ids(&h))
            .into_iter()
            .filter(|id| !before.contains(id))
            .collect();
        assert_eq!(new.len(), 1, "{name}: the line");
        let e = doc.get(new[0]).unwrap();
        let layer = doc.layer(e.layer).unwrap();
        let line_type = e.appearance.line_type.unwrap_or(layer.line_type);
        let weight = e.appearance.weight.unwrap_or(layer.weight);
        assert_eq!(line_type, LineType::Dashed, "{name}");
        assert_eq!(weight, LineWeight(30), "{name}");
    }
}

/// An edit from outside the canvas (the AI link, say), which a file picker doesn't stop.
fn edit_from_link(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(5.0, 5.0));
    ed.commit("Point");
}

/// Save As: the picker holds the canvas like a modal dialog, and an edit made while it is
/// open isn't in the file, so it stays unsaved (#218).
#[test]
fn smoke_files_edits_during_save_as_stay_unsaved() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    // Save As: the drawing as it is now goes to the picker (a stand-in here).
    let picker = h.state().files.picker();
    h.state_mut().save_as();
    h.step();
    // The canvas waits: a click on a side picks nothing.
    click_world(&mut h, DVec2::new(20.0, 0.0));
    assert!(
        h.state().drawing.editor.selection.is_empty(),
        "the canvas is blocked"
    );
    edit_from_link(&mut h);
    // The picker answers: written as it was when Save As was chosen.
    let path = scratch_dir("smoke-save-as").join("Saved.drift");
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "Saved.drift".into(),
        path: Some(path.clone()),
    });
    drop(picker);
    h.run_steps(2);
    let app = h.state();
    assert_eq!(app.drawing.file.path.as_deref(), Some(path.as_path()));
    assert!(app.is_dirty(), "the point added meanwhile isn't saved");
    assert!(h.query_by_label("Waiting for the file dialog").is_none());
}

/// The notice that the drawing waits for the file picker comes only when the picker has been
/// open a while, so it doesn't flash up before each one, and goes when the picker closes.
#[test]
fn smoke_files_picker_notice_waits() {
    const NOTICE: &str = "Waiting for the file dialog";
    let Some(mut h) = harness() else { return };
    h.run();
    for _ in 0..2 {
        let picker = h.state().files.picker();
        h.step();
        assert!(h.state().any_dialog_open(), "input stops at once");
        assert!(h.query_by_label(NOTICE).is_none(), "no flash");
        let opened = h.ctx.input(|i| i.time);
        while h.ctx.input(|i| i.time) < opened + 2.5 {
            h.step();
        }
        assert!(h.query_by_label(NOTICE).is_some());
        drop(picker);
        h.run_steps(2);
        assert!(h.query_by_label(NOTICE).is_none());
    }
}

/// Open: an edit made while the picker is open isn't dropped (#218). The file opens in a
/// tab of its own, and the drawing that was edited keeps its unsaved changes beside it.
#[test]
fn smoke_files_edits_during_open_stay_in_their_drawing() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let saved = h.state().drawing.editor.doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(saved);
    // File → Open with nothing unsaved: straight to the picker (a stand-in here).
    let picker = h.state().files.picker();
    h.state_mut().request(crate::Pending::Open);
    h.run();
    assert!(h.state().pending.is_none());
    edit_from_link(&mut h);
    let other = h.state().new_document();
    let text = drift_io::save(&other, &drift_io::Metadata::default());
    h.state().files.deliver(drift_platform::FileEvent::Opened {
        name: "Other.drift".into(),
        time: None,
        path: None,
        contents: text.into_bytes(),
    });
    drop(picker);
    h.run_steps(2);
    // Nothing to ask: the file is in front, and the edited drawing is still open.
    let app = h.state();
    assert!(app.pending.is_none());
    assert_eq!(app.drawing.file.name, "Other.drift");
    assert!(app.drawing.editor.doc.is_empty());
    assert!(!app.is_dirty());
    assert_eq!(app.drawing_count(), 2);
    let edited = app.tab(0).unwrap();
    assert!(!edited.editor.doc.is_empty());
    assert!(edited.is_dirty(), "its edit is still unsaved");
}

/// A drawing holding a value that isn't a number isn't saved: the file would never open
/// again. The status line names the point (#215).
#[test]
fn smoke_files_non_finite_is_not_saved() {
    let Some(mut h) = harness() else { return };
    let dir = scratch_dir("smoke-non-finite");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Broken.drift");
    std::fs::write(&path, b"the good version").unwrap();
    h.state_mut().drawing.file.path = Some(path.clone());
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let bad = ed.doc.add_point(DVec2::new(f64::NAN, 0.0));
    ed.commit("Point");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    assert_eq!(std::fs::read(&path).unwrap(), b"the good version");
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.starts_with("Not saved") && s.contains(&bad.to_string())),
        "{status:?}"
    );
    assert!(h.state().is_dirty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each window autosaves to a session file of its own, not the settings all windows share: a
/// second window doesn't get the first's drawing, and once both have gone the next takes over
/// the newer session and offers the other (#217).
#[test]
fn smoke_files_each_window_keeps_its_own_session() {
    let Some(mut first) = harness() else { return };
    let Some(mut second) = harness() else { return };
    let dir = scratch_dir("smoke-sessions");
    let mut storage = MemoryStorage::default();
    first.state_mut().session_files.dir = Some(dir.clone());
    first.state_mut().restore_session(&storage);
    view(&mut first, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut first, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    eframe::App::save(first.state_mut(), &mut storage);
    assert_eq!(storage.get_string(crate::KEY_DOCUMENT).as_deref(), Some(""));
    second.state_mut().session_files.dir = Some(dir.clone());
    second.state_mut().restore_session(&storage);
    assert!(
        second.state().drawing.editor.doc.is_empty(),
        "the first window's drawing stays its own"
    );
    std::thread::sleep(std::time::Duration::from_millis(20));
    edit_from_link(&mut second);
    eframe::App::save(second.state_mut(), &mut storage);
    let newer = second.state().drawing.editor.doc.clone();
    // Both windows go: the system lets go of their sessions' locks (here, by hand).
    for h in [&mut first, &mut second] {
        h.state_mut().session_files.release();
    }
    drop((first, second));
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = Some(dir.clone());
    next.state_mut().restore_session(&storage);
    next.run();
    assert_eq!(next.state().drawing.editor.doc, newer);
    assert!(next.state().is_dirty(), "unsaved work stays marked unsaved");
    // Said, so the drawing doesn't appear unexplained.
    let status = next.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        status.as_deref(),
        Some("Restored Untitled.drift from your last session")
    );
    assert_eq!(next.state().session_files.left_behind.len(), 1);
    assert!(next.query_by_label("Drawings left open").is_some());
    next.get_by_label("Later").click();
    next.run();
    assert!(next.query_by_label("Drawings left open").is_none());
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sessions left behind by windows that have gone, as a crash leaves them (each window with
/// the one drawing, as a Drift before tabs had): each with unsaved changes, the drawing named
/// `name` (of the file `path`) holding one point.
fn leave_sessions(dir: &std::path::Path, drawings: &[(&str, Option<&std::path::Path>)]) {
    for (i, (name, path)) in drawings.iter().enumerate() {
        let window = crate::app::session::Window::claim(dir, false, None)
            .unwrap()
            .window;
        let mut slot = window.slot().unwrap();
        let mut doc = drift_core::Document::new();
        doc.add_point(DVec2::new(i as f64, 0.0));
        let stamp = crate::app::session::Stamp {
            revision: 1,
            name: (*name).into(),
            path: path.map(std::path::Path::to_path_buf),
            dirty: true,
            file_time: None,
        };
        slot.write(stamp, || {
            drift_io::save(&doc, &drift_io::Metadata::default())
        })
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn sessions_in(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "session")
        })
        .count()
}

/// Drawings left behind by other windows are offered: Open them brings each into a tab here,
/// with its unsaved changes, and goes on autosaving it where it was (#217, #766).
#[test]
fn smoke_files_sessions_left_behind_open_as_tabs() {
    let dir = scratch_dir("smoke-left-open");
    leave_sessions(
        &dir,
        &[("A.drift", None), ("B.drift", None), ("C.drift", None)],
    );
    let mut storage = MemoryStorage::default();
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(dir.clone());
    h.state_mut().restore_session(&storage);
    h.run();
    assert_eq!(h.state().drawing.file.name, "C.drift", "the newest");
    assert_eq!(h.state().drawing_count(), 1);
    assert_eq!(h.state().session_files.left_behind.len(), 2);
    h.get_by_label("Open them").click();
    h.run_steps(2);
    assert!(h.query_by_label("Drawings left open").is_none());
    let app = h.state();
    let mut names: Vec<String> = (0..app.drawing_count())
        .map(|i| app.tab(i).unwrap().file.name.clone())
        .collect();
    assert_eq!(names[0], "C.drift");
    names.sort();
    assert_eq!(names, ["A.drift", "B.drift", "C.drift"]);
    assert!((0..3).all(|i| app.tab(i).unwrap().is_dirty()));
    // Autosaved where they were: no session is made a second time.
    eframe::App::save(h.state_mut(), &mut storage);
    assert_eq!(sessions_in(&dir), 3);
    // All three are this window's now: the next start brings them back together.
    h.state_mut().session_files.release();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = Some(dir.clone());
    next.state_mut().restore_session(&storage);
    next.run();
    assert_eq!(next.state().drawing_count(), 3);
    assert!(next.state().session_files.left_behind.is_empty());
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Delete them asks once, then deletes the sessions offered and leaves the one taken over
/// (#217).
#[test]
fn smoke_files_sessions_left_behind_are_deleted() {
    let dir = scratch_dir("smoke-left");
    leave_sessions(
        &dir,
        &[("A.drift", None), ("B.drift", None), ("C.drift", None)],
    );
    let storage = MemoryStorage::default();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = Some(dir.clone());
    next.state_mut().restore_session(&storage);
    next.run();
    assert_eq!(next.state().drawing.file.name, "C.drift");
    assert_eq!(next.state().session_files.left_behind.len(), 2);
    next.get_by_label("Delete them").click();
    next.run();
    assert!(
        next.query_by_label_contains("This can't be undone")
            .is_some()
    );
    next.get_by_label("Cancel").click();
    next.run();
    assert_eq!(sessions_in(&dir), 3, "nothing deleted yet");
    next.get_by_label("Delete them").click();
    next.run();
    next.get_by_label("Delete").click();
    next.run();
    assert!(next.query_by_label("Drawings left open").is_none());
    assert_eq!(
        sessions_in(&dir),
        1,
        "A's and B's gone; the one taken over stays"
    );
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Double-clicking a file whose unsaved session was left behind takes that session over, with
/// its changes, rather than opening the file beside an offer of them (#217).
#[test]
fn smoke_files_opening_a_file_takes_over_its_session() {
    let dir = scratch_dir("smoke-same-file");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    std::fs::write(
        &file,
        drift_io::save(&drift_core::Document::new(), &drift_io::Metadata::default()),
    )
    .unwrap();
    let sessions = dir.join("sessions");
    leave_sessions(
        &sessions,
        &[("Plan.drift", Some(&file)), ("Other.drift", None)],
    );
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions.clone());
    h.state_mut().session_files.opening = Some(file.clone());
    h.state_mut().restore_session(&MemoryStorage::default());
    h.state_mut().open_file(file.clone());
    h.run_steps(2);
    let app = h.state();
    assert_eq!(app.drawing.file.name, "Plan.drift");
    assert!(
        app.is_dirty() && !app.drawing.editor.doc.is_empty(),
        "the unsaved changes"
    );
    assert!(app.pending.is_none(), "not opened again over them");
    assert_eq!(app.session_files.left_behind.len(), 1, "Other is offered");
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first start with session files: the session kept in the shared settings by a Drift
/// before them is restored, then autosaved to this window's file, and not restored again.
#[test]
fn smoke_files_session_moves_from_the_settings_on_first_start() {
    let Some(mut old) = harness() else { return };
    edit_from_link(&mut old);
    let mut storage = MemoryStorage::default();
    eframe::App::save(old.state_mut(), &mut storage);
    let drawn = old.state().drawing.editor.doc.clone();
    assert!(!storage.get_string(crate::KEY_DOCUMENT).unwrap().is_empty());
    let dir = scratch_dir("smoke-migrate");
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(dir.clone());
    h.state_mut().restore_session(&storage);
    assert_eq!(h.state().drawing.editor.doc, drawn);
    eframe::App::save(h.state_mut(), &mut storage);
    assert_eq!(storage.get_string(crate::KEY_DOCUMENT).as_deref(), Some(""));
    assert_eq!(sessions_in(&dir), 1);
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Installing an update with another Drift window open: the installer couldn't close it, so
/// it isn't started, and the user is told to close the other window first (#217).
#[test]
fn smoke_files_update_waits_for_other_windows() {
    let dir = scratch_dir("smoke-update-guard");
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(dir.clone());
    h.state_mut().restore_session(&MemoryStorage::default());
    edit_from_link(&mut h);
    let other = crate::app::session::Window::claim(&dir, false, None).unwrap();
    h.state_mut().request_update();
    h.run();
    assert!(h.state().pending.is_none(), "not started");
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        status.as_deref(),
        Some("Close your other Drift window first (1 open), then install the update")
    );
    drop(other);
    h.state_mut().request_update();
    assert_eq!(
        h.state().pending,
        Some(crate::Pending::Update),
        "asks about unsaved changes"
    );
    h.state_mut().pending = None;
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files the system hands over while Drift runs (macOS Finder): the first takes the place
/// of a new, untouched drawing; the rest open in tabs of their own; one already open here
/// comes to the front and isn't opened twice.
#[test]
fn smoke_files_files_handed_over_open_in_tabs() {
    let Some(mut h) = harness() else { return };
    let mut doc = drift_core::Document::new();
    let (a, b) = (
        doc.add_point(DVec2::ZERO),
        doc.add_point(DVec2::new(10.0, 0.0)),
    );
    doc.add_line(a, b).unwrap();
    let text = drift_io::save(&doc, &Default::default());
    let test = "handed-over";
    let first = temp_file(test, "First.drift", text.as_bytes());
    let second = temp_file(test, "Second.drift", text.as_bytes());
    h.state_mut()
        .open_requested(vec![first.clone(), second.clone()]);
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.drawing_count(), 2, "the blank drawing gave its place");
    let paths = |app: &crate::DriftApp| -> Vec<_> {
        (0..app.drawing_count())
            .map(|i| app.tab(i).unwrap().file.path.clone().unwrap())
            .collect()
    };
    assert_eq!(paths(app), [first.clone(), second.clone()]);
    assert_eq!(app.front, 1, "the last one opened is in front");
    assert!(!app.drawing.editor.doc.is_empty(), "opened here");
    // Asked for again: brought to the front, not opened a second time.
    h.state_mut().open_requested(vec![first.clone()]);
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.drawing_count(), 2);
    assert_eq!(app.front, 0);
    assert_eq!(app.drawing.file.path.as_deref(), Some(first.as_path()));
    let _ = std::fs::remove_dir_all(first.parent().unwrap());
}

/// A file handed over while a drawing's unsaved changes are asked about waits for the answer:
/// in front, it would be the one the question names, and "Don't save" would close the other.
#[test]
fn smoke_files_a_file_handed_over_waits_for_an_answer() {
    let Some(mut h) = harness() else { return };
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    let file = temp_file("handed-waits", "Handed.drift", text.as_bytes());
    let queue: &'static std::sync::Mutex<_> = Box::leak(Box::new(vec![file.clone()].into()));
    let _ = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let id = h.state().drawing.id;
    h.state_mut().request(crate::Pending::Close(id));
    h.state_mut().open_queue = queue;
    h.run_steps(3);
    assert_eq!(h.state().drawing.id, id, "the drawing asked about stays");
    assert_eq!(queue.lock().unwrap().len(), 1);
    let said = "Handed.drift opens once this is done";
    assert!(status(&h).contains(said), "{}", status(&h));
    // Save, and its dialog closed without a file: nothing is closed, and it opens.
    h.get_by_label("Save").click();
    h.run_steps(2);
    assert_eq!(queue.lock().unwrap().len(), 1, "the save isn't done");
    h.state()
        .files
        .deliver(drift_platform::FileEvent::Cancelled);
    h.run_steps(3);
    let app = h.state();
    assert!(queue.lock().unwrap().is_empty());
    assert_eq!(app.drawing_count(), 2);
    assert_eq!(app.drawing.file.path.as_deref(), Some(file.as_path()));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A file handed over in the very frame a drawing is closed isn't put in front of the question
/// about it. (In real frames, on a queue of its own.)
#[test]
fn smoke_files_a_file_handed_over_as_a_drawing_is_closed() {
    let Some(mut h) = harness() else { return };
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    let file = temp_file("handed-closing", "Handed.drift", text.as_bytes());
    let _ = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let id = h.state().drawing.id;
    let queue: &'static std::sync::Mutex<Vec<_>> = Box::leak(Box::default());
    h.state_mut().open_queue = queue;
    queue.lock().unwrap().push(file.clone());
    // (In that frame itself: a key press sent the usual way comes a frame later.)
    let input = h.input_mut();
    input.events.push(egui::Event::Key {
        key: egui::Key::W,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.step();
    h.run_steps(4);
    let app = h.state();
    assert!(queue.lock().unwrap().is_empty(), "a frame takes it");
    assert!(app.tab_of(id).is_some(), "the drawing with changes is open");
    if app.pending.is_some() {
        assert_eq!(app.pending, Some(crate::Pending::Close(app.drawing.id)));
    }
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A file handed over while File → Open's picker is up waits for what is picked there, and for
/// the question that raises (how a DXF comes in), though the picker has closed by then.
#[test]
fn smoke_files_a_file_handed_over_waits_for_what_is_picked() {
    let Some(mut h) = harness() else { return };
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    let file = temp_file("handed-picked", "Handed.drift", text.as_bytes());
    let _ = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let id = h.state().drawing.id;
    let queue: &'static std::sync::Mutex<_> = Box::leak(Box::new(vec![file.clone()].into()));
    let picker = h.state().files.picker();
    h.state_mut().open_queue = queue;
    h.run_steps(2);
    assert_eq!(queue.lock().unwrap().len(), 1, "the picker is up");
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n50\n21\n0\n0\nENDSEC\n0\nEOF\n";
    let opened = drift_platform::FileEvent::Opened {
        name: "Picked.dxf".into(),
        time: None,
        path: None,
        contents: dxf.into(),
    };
    // (As a picker does: its answer, then it closes. One that comes too late for a frame's
    // file events is waited for as well.)
    h.state().files.deliver(opened);
    drop(picker);
    h.state_mut().open_waiting(queue);
    assert_eq!(queue.lock().unwrap().len(), 1, "what was picked is first");
    h.run_steps(3);
    let app = h.state();
    assert!(
        app.pending_import.is_some(),
        "how the DXF comes in is asked"
    );
    assert_eq!(app.drawing.id, id, "over the drawing it was picked in");
    assert_eq!(queue.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// "Delete them" is asked about for the drawings offered then: one offered since, for a file
/// handed over, isn't deleted by the answer.
#[test]
fn smoke_files_a_session_offered_while_deleting_is_asked_about_afresh() {
    let dir = scratch_dir("smoke-handed-delete");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    std::fs::write(&file, text).unwrap();
    let sessions = dir.join("sessions");
    leave_sessions(&sessions, &[("Other.drift", None), ("Newest.drift", None)]);
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions.clone());
    h.state_mut().restore_session(&MemoryStorage::default());
    h.run();
    h.get_by_label("Delete them").click();
    h.run();
    assert!(h.query_by_label_contains("This can't be undone").is_some());
    leave_sessions(&sessions, &[("Plan.drift", Some(&file))]);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let f = std::fs::File::options().write(true).open(&file).unwrap();
    f.set_modified(later).unwrap();
    h.state_mut().open_requested(vec![file.clone()]);
    h.run_steps(3);
    assert_eq!(h.state().session_files.left_behind.len(), 2);
    assert!(h.query_by_label_contains("This can't be undone").is_none());
    assert!(h.query_by_label("Delete them").is_some(), "asked afresh");
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files handed over aren't taken for the answer to a file picker, nor by a window that is
/// closing; and of two to import, the second waits until the first is answered.
#[test]
fn smoke_files_files_handed_over_wait_their_turn() {
    let Some(mut h) = harness() else { return };
    let queue = std::sync::Mutex::new(vec!["a.dxf".into(), "b.dxf".into()]);
    let left = || queue.lock().unwrap().len();
    let app = h.state_mut();
    let picker = app.files.picker();
    app.open_waiting(&queue);
    assert_eq!(left(), 2, "a picker is open");
    drop(picker);
    app.pick_file(crate::app::document::Picking::Logo);
    app.open_waiting(&queue);
    assert_eq!(left(), 2, "the file picked is on its way");
    app.picking = None;
    app.quit_confirmed = true;
    app.open_waiting(&queue);
    assert_eq!(left(), 2, "closing");
    app.quit_confirmed = false;
    app.cad_dialog = true;
    app.open_waiting(&queue);
    assert_eq!(left(), 2, "the drawing in front is being exported");
    app.cad_dialog = false;
    app.show_settings = true;
    app.open_waiting(&queue);
    assert_eq!(left(), 1, "Preferences are about none");
    assert!(app.import_as.take().is_some(), "a.dxf is being read");
    app.open_waiting(&queue);
    assert_eq!(left(), 1, "and what it says comes first");
    app.files.take_events();
    app.open_waiting(&queue);
    assert_eq!(left(), 0);
    assert!(app.import_as.is_some(), "then b.dxf");
}

/// A file handed over that a window which has gone left with unsaved changes opens with
/// them, whether they were offered here or not, and is offered no more.
#[test]
fn smoke_files_a_file_handed_over_opens_as_it_was_left() {
    let dir = scratch_dir("smoke-handed-left");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    std::fs::write(&file, text).unwrap();
    let sessions = dir.join("sessions");
    leave_sessions(
        &sessions,
        &[("Plan.drift", Some(&file)), ("Other.drift", None)],
    );
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions.clone());
    h.state_mut().restore_session(&MemoryStorage::default());
    assert_eq!(h.state().drawing.file.name, "Other.drift");
    assert_eq!(h.state().session_files.left_behind.len(), 1);
    h.state_mut().open_requested(vec![file.clone()]);
    h.run_steps(3);
    let app = h.state_mut();
    assert_eq!(app.drawing.file.path.as_deref(), Some(file.as_path()));
    assert!(app.is_dirty(), "with its unsaved changes");
    assert!(!app.drawing.editor.doc.is_empty());
    assert!(app.session_files.left_behind.is_empty());
    // Again: it is open, and comes to the front as it is.
    app.open_requested(vec![file.clone()]);
    h.run_steps(3);
    assert_eq!(h.state().drawing_count(), 2);
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A window started with no file, in place of one that left `Plan.drift` (a point) in its
/// session: with unsaved changes or not, and its file (two points) saved `since` seconds after
/// it, or gone.
fn restarted<'a>(
    name: &str,
    unsaved: bool,
    since: Option<i64>,
) -> Option<(Harness<'a, crate::DriftApp>, std::path::PathBuf)> {
    let dir = scratch_dir(name);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, sessions) = (dir.join("Plan.drift"), dir.join("sessions"));
    let drawing = |points: usize| {
        let mut doc = drift_core::Document::new();
        for i in 0..points {
            doc.add_point(DVec2::new(i as f64, 0.0));
        }
        drift_io::save(&doc, &drift_io::Metadata::default())
    };
    let window = crate::app::session::Window::claim(&sessions, false, None)
        .unwrap()
        .window;
    let mut slot = window.slot().unwrap();
    let stamp = crate::app::session::Stamp {
        revision: 1,
        name: "Plan.drift".into(),
        path: Some(file.clone()),
        dirty: unsaved,
        file_time: None,
    };
    slot.write(stamp, || drawing(1)).unwrap();
    drop((slot, window));
    if let Some(since) = since {
        std::fs::write(&file, drawing(2)).unwrap();
        let by = std::time::Duration::from_secs(since.unsigned_abs());
        let now = std::time::SystemTime::now();
        let at = if since < 0 { now - by } else { now + by };
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(at).unwrap();
    }
    let mut h = harness()?;
    h.state_mut().session_files.dir = Some(sessions);
    h.state_mut().restore_session(&MemoryStorage::default());
    h.run_steps(2);
    Some((h, file))
}

fn points(app: &crate::DriftApp) -> usize {
    app.drawing.editor.doc.iter().count()
}

/// Unsaved changes older than the file come back at a plain start as a drawing of their own:
/// saved under the file's name, they would go over what was saved since.
#[test]
fn smoke_files_unsaved_work_older_than_its_file_comes_back_beside_it() {
    let Some((mut h, file)) = restarted("smoke-older-unsaved", true, Some(60)) else {
        return;
    };
    let app = h.state();
    assert_eq!(app.drawing.file.path, None, "saving it asks where");
    assert_eq!(app.drawing.file.name, "Plan (recovered).drift");
    assert!(app.is_dirty());
    assert_eq!(points(app), 1, "what was left");
    let said = status(&h);
    assert!(said.contains("Plan.drift has been saved since"), "{said}");
    // The next autosave keeps it as it is now.
    eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
    h.state_mut().session_files.release();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = h.state().session_files.dir.clone();
    next.state_mut().restore_session(&MemoryStorage::default());
    assert_eq!(next.state().drawing.file.name, "Plan (recovered).drift");
    assert_eq!(next.state().drawing.file.path, None);
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// With nothing unsaved, a file saved since comes back as it is now (saving it again with
/// nothing changed is enough for that: the session isn't written again).
#[test]
fn smoke_files_a_file_saved_since_comes_back_as_it_is_now() {
    let Some((mut h, file)) = restarted("smoke-older-saved", false, Some(60)) else {
        return;
    };
    let app = h.state();
    assert_eq!(app.drawing.file.path.as_deref(), Some(file.as_path()));
    assert_eq!(app.drawing.file.name, "Plan.drift");
    assert_eq!(points(app), 2, "the file");
    assert!(!app.is_dirty());
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Saved since, but by something that left a file Drift can't read: what the session held comes
/// back on its own, unsaved, and the file is left as it is.
#[test]
fn smoke_files_a_session_comes_back_beside_a_file_that_cant_be_read() {
    let Some((mut h, file)) = restarted("smoke-older-unread", false, Some(60)) else {
        return;
    };
    // (Opened as it was; closed, and the file spoilt before the next start.)
    eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
    h.state_mut().session_files.release();
    std::fs::write(&file, "not a drawing").unwrap();
    let f = std::fs::File::options().write(true).open(&file).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(300))
        .unwrap();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = h.state().session_files.dir.clone();
    next.state_mut().restore_session(&MemoryStorage::default());
    let app = next.state();
    assert_eq!(app.drawing.file.name, "Plan (recovered).drift");
    assert_eq!((points(app), app.is_dirty()), (2, true));
    assert_eq!(app.drawing.file.path, None);
    assert_eq!(std::fs::read(&file).unwrap(), b"not a drawing");
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A start while the file is out of reach (its drive is away) doesn't make the session pass for
/// newer than the file once it is back: which version it comes from is kept through it.
#[test]
fn smoke_files_a_start_without_the_file_doesnt_make_the_session_newer() {
    for unsaved in [true, false] {
        let dir = scratch_dir(&format!("smoke-away-{unsaved}"));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, away) = (dir.join("Plan.drift"), dir.join("away"));
        let text = |points: usize| {
            let mut doc = drift_core::Document::new();
            for i in 0..points {
                doc.add_point(DVec2::new(i as f64, 0.0));
            }
            drift_io::save(&doc, &drift_io::Metadata::default())
        };
        let save = |points: usize, ago: u64| {
            std::fs::write(&file, text(points)).unwrap();
            let f = std::fs::File::options().write(true).open(&file).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(ago))
                .unwrap();
        };
        let start = || {
            let mut h = harness()?;
            h.state_mut().session_files.dir = Some(dir.join("sessions"));
            h.state_mut().restore_session(&MemoryStorage::default());
            h.run_steps(2);
            Some(h)
        };
        let quit = |h: &mut Harness<'_, crate::DriftApp>| {
            eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
            h.state_mut().session_files.release();
        };
        // Monday: the file (one point) is opened, and (or not) changed.
        save(1, 300);
        let Some(mut h) = start() else { return };
        h.state_mut().open_file(file.clone());
        h.run_steps(3);
        assert_eq!(points(h.state()), 1);
        if unsaved {
            add_point(&mut h, DVec2::new(5.0, 5.0));
        }
        let left = points(h.state());
        quit(&mut h);
        // Tuesday: saved from elsewhere (three points), by a clock that is behind.
        save(3, 200);
        // Wednesday: its drive is away. What was left comes back, and is autosaved.
        std::fs::rename(&file, &away).unwrap();
        let Some(mut h) = start() else { return };
        assert_eq!(h.state().drawing.file.path.as_deref(), Some(file.as_path()));
        assert_eq!(points(h.state()), left);
        let said = status(&h);
        assert!(said.contains("Plan.drift can't be reached"), "{said}");
        // Its drive back while Drift runs, saving asks: it isn't the version this comes from.
        std::fs::rename(&away, &file).unwrap();
        h.state_mut().save();
        h.run_steps(2);
        assert!(h.state().drawing.changed_save.is_some());
        h.get_by_label("Cancel").click();
        h.run_steps(2);
        quit(&mut h);
        // Thursday: it is still there, with Tuesday's drawing.
        let Some(mut h) = start() else { return };
        let app = h.state();
        if unsaved {
            assert_eq!(app.drawing.file.name, "Plan (recovered).drift");
            assert_eq!((points(app), &app.drawing.file.path), (left, &None));
        } else {
            assert_eq!(app.drawing.file.path.as_deref(), Some(file.as_path()));
            assert_eq!(points(app), 3, "the file as it is now");
        }
        h.state_mut().session_files.release();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A file saved since, that Drift has to leave something out of, says so when it comes back at a
/// start, as when it is opened: saved, it would lose that for good.
#[test]
fn smoke_files_a_file_that_comes_back_says_what_it_left_out() {
    let Some((mut h, file)) = restarted("smoke-older-lossy", false, Some(60)) else {
        return;
    };
    eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
    h.state_mut().session_files.release();
    // As in `smoke_files_opening_beside_unsaved_work_says_each_thing_once`.
    let mut old = drift_core::Document::new();
    let [a, b, c] =
        [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0)].map(|(x, y)| old.add_point(DVec2::new(x, y)));
    let line = old.add_line(a, b).unwrap();
    let path = old.add_path(drift_core::Path {
        curves: vec![line],
        closed: false,
    });
    let wall = drift_core::Wall::new(path.unwrap(), 10.0, old.current_layer());
    old.add_wall(wall).unwrap();
    old.add_line(b, c).unwrap();
    let text = drift_io::save(&old, &drift_io::Metadata::default());
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["walls"][0]["start"] = serde_json::json!({ "against": line.to_string() });
    std::fs::write(&file, json.to_string()).unwrap();
    let f = std::fs::File::options().write(true).open(&file).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(300))
        .unwrap();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = h.state().session_files.dir.clone();
    next.state_mut().restore_session(&MemoryStorage::default());
    next.run_steps(2);
    let said = status(&next);
    for once in ["Restored Plan.drift", "leaving out", "1 shared point split"] {
        assert_eq!(said.matches(once).count(), 1, "{said}");
    }
    assert!(next.state().status.as_ref().is_some_and(|s| s.error));
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A drawing left behind whose file is open here under another name doesn't share it.
#[cfg(unix)]
#[test]
fn smoke_files_what_was_left_doesnt_share_a_file_open_by_another_name() {
    let dir = scratch_dir("smoke-two-names");
    std::fs::create_dir_all(&dir).unwrap();
    let (file, link) = (dir.join("Plan.drift"), dir.join("Link.drift"));
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    std::fs::write(&file, text).unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    let sessions = dir.join("sessions");
    leave_sessions(
        &sessions,
        &[("Link.drift", Some(&link)), ("Newest.drift", None)],
    );
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions);
    h.state_mut().restore_session(&MemoryStorage::default());
    h.state_mut().open_file(file.clone());
    h.run_steps(3);
    h.get_by_label("Open them").click();
    h.run_steps(2);
    let app = h.state();
    assert_eq!(app.drawing.file.name, "Link (recovered).drift");
    assert_eq!(app.drawing.file.path, None);
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Write `contents` to `file` as something else would, a minute from now.
fn written_elsewhere(file: &std::path::Path, contents: &str) {
    std::fs::write(file, contents).unwrap();
    let f = std::fs::File::options().write(true).open(file).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
}

/// `Plan.drift` (a point) open, with a point more not saved yet.
fn opened_and_changed<'a>(
    name: &str,
) -> Option<(Harness<'a, crate::DriftApp>, std::path::PathBuf)> {
    let mut doc = drift_core::Document::new();
    doc.add_point(DVec2::ZERO);
    let text = drift_io::save(&doc, &drift_io::Metadata::default());
    let file = temp_file(name, "Plan.drift", text.as_bytes());
    let mut h = harness()?;
    h.state_mut().open_file(file.clone());
    h.run_steps(3);
    add_point(&mut h, DVec2::new(5.0, 5.0));
    Some((h, file))
}

/// Saving over what something else has written to the file since it was opened asks first:
/// Cancel leaves both as they are, "Save over it" keeps the other as the backup, and Save goes
/// on without asking after that.
#[test]
fn smoke_files_saving_over_a_file_changed_elsewhere_asks_first() {
    let Some((mut h, file)) = opened_and_changed("changed-save") else {
        return;
    };
    written_elsewhere(&file, "theirs");
    h.state_mut().save();
    h.run_steps(2);
    assert!(h.query_by_label("Save over Plan.drift?").is_some());
    save_png("drift_ui_changed_save.png", &mut h);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().drawing.changed_save.is_none() && h.state().is_dirty());
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");
    // Not forgotten: asked again.
    h.state_mut().save();
    h.run_steps(2);
    h.get_by_label("Save over it").click();
    h.run_steps(3);
    assert!(!h.state().is_dirty());
    let backup = file.with_file_name("Plan.drift.bak");
    assert_eq!(std::fs::read(&backup).unwrap(), b"theirs");
    add_point(&mut h, DVec2::new(9.0, 9.0));
    h.state_mut().save();
    h.run_steps(3);
    assert!(h.state().drawing.changed_save.is_none() && !h.state().is_dirty());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Save As from there leaves the other's file alone, and the drawing goes on in its own.
#[test]
fn smoke_files_save_as_keeps_a_file_changed_elsewhere() {
    let Some((mut h, file)) = opened_and_changed("changed-save-as") else {
        return;
    };
    written_elsewhere(&file, "theirs");
    h.state_mut().save();
    h.run_steps(2);
    h.get_by_label("Save As…").click();
    h.run_steps(2);
    let mine = file.with_file_name("Mine.drift");
    // (The dialog's part: the file written, and said.)
    std::fs::write(&mine, "mine").unwrap();
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "Mine.drift".into(),
        path: Some(mine.clone()),
    });
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.drawing.file.path.as_deref(), Some(mine.as_path()));
    assert!(!app.is_dirty() && app.drawing.changed_save.is_none());
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");
    // The next save is of the new file, as it was written.
    add_point(&mut h, DVec2::new(9.0, 9.0));
    h.state_mut().save();
    h.run_steps(3);
    assert!(h.state().drawing.changed_save.is_none() && !h.state().is_dirty());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A file replaced after it was read and before the drawing is shown isn't taken for the
/// version that was read.
#[test]
fn smoke_files_a_file_replaced_as_it_opens_is_another_version() {
    let Some(mut h) = harness() else { return };
    let mut doc = drift_core::Document::new();
    doc.add_point(DVec2::ZERO);
    let text = drift_io::save(&doc, &drift_io::Metadata::default());
    let file = temp_file("replaced-open", "Plan.drift", text.as_bytes());
    h.state_mut().open_file(file.clone());
    written_elsewhere(&file, "theirs");
    h.run_steps(3);
    assert_eq!(points(h.state()), 1);
    add_point(&mut h, DVec2::new(5.0, 5.0));
    h.state_mut().save();
    h.run_steps(2);
    assert!(h.state().drawing.changed_save.is_some());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A drawing left behind, opened from the offer, knows the version of its file it came from.
#[test]
fn smoke_files_what_was_left_knows_its_files_version() {
    let dir = scratch_dir("smoke-left-version");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    std::fs::write(&file, text).unwrap();
    let sessions = dir.join("sessions");
    leave_sessions(
        &sessions,
        &[("Plan.drift", Some(&file)), ("Newest.drift", None)],
    );
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions);
    h.state_mut().restore_session(&MemoryStorage::default());
    h.run();
    h.get_by_label("Open them").click();
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.path.as_deref(), Some(file.as_path()));
    written_elsewhere(&file, "theirs");
    h.state_mut().save();
    h.run_steps(2);
    assert!(h.state().drawing.changed_save.is_some());
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The question about one drawing goes with a closing that is called off on another.
#[test]
fn smoke_files_the_question_doesnt_wait_on_a_tab_behind() {
    let Some((mut h, file)) = opened_and_changed("changed-behind") else {
        return;
    };
    let id = h.state().drawing.id;
    written_elsewhere(&file, "theirs");
    h.state_mut().save();
    assert!(h.state().drawing.changed_save.is_some());
    h.state_mut().request(crate::Pending::New);
    h.state_mut().stop_closing();
    let index = h.state().tab_of(id).unwrap();
    assert!(h.state().tab(index).unwrap().changed_save.is_none());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// A file only touched since (by a backup, say), or deleted, is saved without asking.
#[test]
fn smoke_files_a_file_only_touched_or_gone_is_saved_without_asking() {
    let Some((mut h, file)) = opened_and_changed("touched-save") else {
        return;
    };
    let as_opened = std::fs::read_to_string(&file).unwrap();
    written_elsewhere(&file, &as_opened);
    h.state_mut().save();
    h.run_steps(3);
    assert!(h.state().drawing.changed_save.is_none() && !h.state().is_dirty());
    add_point(&mut h, DVec2::new(9.0, 9.0));
    std::fs::remove_file(&file).unwrap();
    h.state_mut().save();
    h.run_steps(3);
    assert!(!h.state().is_dirty() && file.is_file());
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Closing the drawing with Save asks too: Cancel closes nothing, and saving over it goes on
/// to close.
#[test]
fn smoke_files_closing_with_save_asks_about_a_file_changed_elsewhere() {
    let Some((mut h, file)) = opened_and_changed("changed-close") else {
        return;
    };
    let id = h.state().drawing.id;
    written_elsewhere(&file, "theirs");
    for over in [false, true] {
        h.state_mut().request(crate::Pending::Close(id));
        h.run_steps(2);
        h.get_by_label("Save").click();
        h.run_steps(3);
        assert_eq!(h.state().drawing.id, id, "not closed before the answer");
        let answer = if over { "Save over it" } else { "Cancel" };
        h.get_by_label(answer).click();
        h.run_steps(4);
        assert_eq!(h.state().tab_of(id).is_none(), over);
        assert!(h.state().after_save.is_none());
    }
    assert_ne!(std::fs::read(&file).unwrap(), b"theirs");
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

/// Saving, with changes or again with none, leaves nothing to recover at the next start.
#[test]
fn smoke_files_what_was_saved_comes_back_as_it_was() {
    let dir = scratch_dir("smoke-saved-again");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(dir.join("sessions"));
    h.state_mut().restore_session(&MemoryStorage::default());
    h.state_mut().drawing.file.path = Some(file.clone());
    h.state_mut().drawing.file.name = "Plan.drift".into();
    add_point(&mut h, DVec2::ZERO);
    h.state_mut().save();
    h.run_steps(3);
    eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
    let first = h.state().drawing.file.version.time;
    assert!(first.is_some() && !h.state().is_dirty());
    // Saved again with nothing changed, later: the session follows the file.
    std::thread::sleep(std::time::Duration::from_millis(20));
    h.state_mut().save();
    h.run_steps(3);
    assert!(h.state().drawing.file.version.time > first);
    eframe::App::save(h.state_mut(), &mut MemoryStorage::default());
    h.state_mut().session_files.release();
    let Some(mut next) = harness() else { return };
    next.state_mut().session_files.dir = Some(dir.join("sessions"));
    next.state_mut().restore_session(&MemoryStorage::default());
    next.run_steps(2);
    assert_eq!(status(&next), "Restored Plan.drift from your last session");
    assert_eq!(points(next.state()), 1);
    next.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A session as new as its file, or whose file has gone, comes back under its name.
#[test]
fn smoke_files_a_session_newer_than_its_file_comes_back_under_its_name() {
    for (name, unsaved, since) in [
        ("smoke-newer-unsaved", true, Some(-60)),
        ("smoke-newer-saved", false, Some(-60)),
        ("smoke-gone-unsaved", true, None),
        ("smoke-gone-saved", false, None),
    ] {
        let Some((mut h, file)) = restarted(name, unsaved, since) else {
            return;
        };
        let app = h.state();
        assert_eq!(app.drawing.file.path.as_deref(), Some(file.as_path()));
        assert_eq!(app.drawing.file.name, "Plan.drift", "{name}");
        assert_eq!((points(app), app.is_dirty()), (1, unsaved), "{name}");
        h.state_mut().session_files.release();
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }
}

/// One left with unsaved changes before the file was last saved doesn't open in its place: its
/// changes are older. It is kept, and one that wasn't offered here opens like any other.
#[test]
fn smoke_files_a_file_saved_since_opens_over_what_was_left() {
    let dir = scratch_dir("smoke-handed-newer");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Plan.drift");
    let text = drift_io::save(&drift_core::Document::new(), &Default::default());
    std::fs::write(&file, &text).unwrap();
    let sessions = dir.join("sessions");
    let Some(mut h) = harness() else { return };
    h.state_mut().session_files.dir = Some(sessions.clone());
    h.state_mut().restore_session(&MemoryStorage::default());
    leave_sessions(&sessions, &[("Plan.drift", Some(&file))]);
    let kept = sessions_in(&sessions);
    let set = |at: std::time::SystemTime| {
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(at).unwrap();
    };
    let now = std::time::SystemTime::now();
    set(now + std::time::Duration::from_secs(60));
    h.state_mut().open_requested(vec![file.clone()]);
    h.run_steps(3);
    assert_eq!(h.state().drawing.file.path.as_deref(), Some(file.as_path()));
    assert!(!h.state().is_dirty(), "the file as saved");
    assert_eq!(sessions_in(&sessions), kept, "what was left is kept");
    // It is offered, and opens as a drawing of its own: saved, it won't go over the file.
    assert_eq!(h.state().session_files.left_behind.len(), 1);
    h.get_by_label("Open them").click();
    h.run_steps(2);
    let recovered = &h.state().drawing;
    assert_eq!(recovered.file.name, "Plan (recovered).drift");
    assert!(recovered.file.path.is_none() && recovered.is_dirty());
    let id = recovered.id;
    h.state_mut().close_drawing(id);
    // Not saved since: with the changes, though never offered here.
    leave_sessions(&sessions, &[("Plan.drift", Some(&file))]);
    let id = h.state().drawing.id;
    h.state_mut().close_drawing(id);
    set(now - std::time::Duration::from_secs(60));
    h.state_mut().open_requested(vec![file.clone()]);
    h.run_steps(3);
    assert!(h.state().is_dirty(), "with its unsaved changes");
    h.state_mut().session_files.release();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Opening drawing B forgets what was picked, typed and shown of drawing A: ids in A name
/// other things (or nothing) in B.
#[test]
fn smoke_files_opening_another_drawing_forgets_the_last_ones_picks() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    // Drawing B, saved: one line with a length dimension (ids like A's).
    let mut doc = drift_core::Document::new();
    let (a, b) = (
        doc.add_point(DVec2::ZERO),
        doc.add_point(DVec2::new(10.0, 0.0)),
    );
    doc.add_line(a, b).unwrap();
    doc.add_constraint(drift_core::Constraint::Distance { a, b, value: 10.0 })
        .unwrap();
    let path = temp_file(
        "forgets",
        "B.drift",
        drift_io::save(&doc, &Default::default()).as_bytes(),
    );
    // A's state, live: a sheet shown with a view picked, a dimension picked and being typed,
    // temporary dimensions on a side, a layer being renamed.
    let (p, q) = ends(&h, sides[0]);
    {
        let app = h.state_mut();
        let dim = app
            .drawing
            .editor
            .doc
            .add_constraint(drift_core::Constraint::Distance {
                a: p,
                b: q,
                value: 40.0,
            })
            .ok();
        assert!(dim.is_some());
        app.drawing.selected_constraint = dim;
        app.drawing
            .dimension_text
            .insert(drift_core::ConstraintId(1), "123".into());
        app.drawing.picked_view = Some(drift_core::ViewId(1));
        app.drawing.view.active_sheet = Some(drift_core::SheetId(1));
        app.drawing.view.sheet_preview = true;
        app.drawing.view.sheet_view = 3;
        app.drawing.temp_dims.subject = Some(sides[0].into());
        app.drawing
            .layer_names
            .insert(drift_core::LayerId::DEFAULT, "Renaming".into());
        app.drawing.text_typing = Some(drift_core::TextId(1));
        app.drawing.guide_sources.add(drift_geom::Snap {
            at: DVec2::new(5.0, 5.0),
            kind: drift_geom::SnapKind::Endpoint,
            entity: None,
        });
    }
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    h.state_mut().open_file(path.clone());
    h.run_steps(3);
    let app = h.state();
    assert_eq!(
        app.drawing.file.path.as_deref(),
        Some(path.as_path()),
        "B is open"
    );
    assert_eq!(app.drawing.selected_constraint, None);
    assert!(app.drawing.dimension_text.is_empty());
    assert_eq!(app.drawing.picked_view, None);
    assert_eq!(app.drawing.view.active_sheet, None);
    assert!(!app.drawing.view.sheet_preview, "back to the model");
    assert_eq!(app.drawing.view.sheet_view, 0);
    assert_eq!(app.drawing.temp_dims.subject, None);
    assert!(app.drawing.layer_names.is_empty());
    assert_eq!(app.drawing.text_typing, None);
    assert!(app.drawing.guide_sources.is_empty());
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// Opening a drawing whose walls were tied to the sketch says what was cut (#313), though
/// the file itself lost nothing.
#[test]
fn smoke_files_opening_says_what_was_cut() {
    let Some(h) = harness() else { return };
    let mut old = h.state().new_document();
    let [a, b, c] =
        [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0)].map(|(x, y)| old.add_point(DVec2::new(x, y)));
    let line = old.add_line(a, b).unwrap();
    let path = old.add_path(drift_core::Path {
        curves: vec![line],
        closed: false,
    });
    let wall = drift_core::Wall::new(path.unwrap(), 10.0, old.current_layer());
    old.add_wall(wall).unwrap();
    old.add_line(b, c).unwrap();
    let text = drift_io::save(&old, &drift_io::Metadata::default());
    // (A file from before drawings kept their rules has something else to say too.)
    let version = format!(r#""version": {}"#, drift_io::FORMAT_VERSION);
    let older = text.replace(&version, r#""version": 38"#);
    assert_ne!(older, text);
    for (name, contents, rules) in [("Tied.drift", text, false), ("Older.drift", older, true)] {
        // (Each in a window of its own: a drawing changed on opening asks to be saved.)
        let Some(mut h) = harness() else { return };
        h.state().files.deliver(drift_platform::FileEvent::Opened {
            name: name.into(),
            time: None,
            path: None,
            contents: contents.into_bytes(),
        });
        h.run_steps(3);
        assert_eq!(h.state().drawing.file.name, name);
        let status = h.state().status.as_ref().map(|s| s.text.clone());
        let status = status.unwrap_or_default();
        assert!(status.contains("1 shared point split"), "{status}");
        assert_eq!(status.contains("save to keep them"), rules, "{status}");
    }
}

/// Opened beside a drawing with unsaved changes, a drawing that lost something and had ties
/// cut says each once.
#[test]
fn smoke_files_opening_beside_unsaved_work_says_each_thing_once() {
    let Some(mut h) = harness() else { return };
    let picker = h.state().files.picker();
    h.state_mut().request(crate::Pending::Open);
    h.run();
    edit_from_link(&mut h);
    let mut old = h.state().new_document();
    let [a, b, c] =
        [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0)].map(|(x, y)| old.add_point(DVec2::new(x, y)));
    let line = old.add_line(a, b).unwrap();
    let path = old.add_path(drift_core::Path {
        curves: vec![line],
        closed: false,
    });
    let wall = drift_core::Wall::new(path.unwrap(), 10.0, old.current_layer());
    old.add_wall(wall).unwrap();
    old.add_line(b, c).unwrap();
    let text = drift_io::save(&old, &drift_io::Metadata::default());
    // The wall's first end stopped against a line, as before 51.
    let mut file: serde_json::Value = serde_json::from_str(&text).unwrap();
    file["walls"][0]["start"] = serde_json::json!({ "against": line.to_string() });
    h.state().files.deliver(drift_platform::FileEvent::Opened {
        name: "Old.drift".into(),
        time: None,
        path: None,
        contents: file.to_string().into_bytes(),
    });
    drop(picker);
    h.run_steps(3);
    assert!(h.state().pending.is_none());
    assert_eq!(h.state().drawing.file.name, "Old.drift");
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    let status = status.unwrap_or_default();
    for once in ["leaving out", "1 shared point split"] {
        assert_eq!(status.matches(once).count(), 1, "{status}");
    }
}
