//! What the import dialog brings in, and as what: the whole of a CAD drawing, a view of the
//! 3D model it holds or one of its blocks, whichever way the file came, as a drawing, as
//! geometry, as an underlay, or as a block. Only synthetic files.

use super::block_files::{copies, folder, place, write};
use super::import::{LINE_SVG, asked, drop_file, line_dxf, lines, pdf_with_picture};
use super::*;
use crate::app::block_files_ui::{BLOCK_FILE, holds_blocks};
use crate::app::document::Picking;
use crate::app::import_ui::{ImportAs, import_file, importable, open_file};
use crate::commands::Command;
use drift_edit::block_files::CadPart;
use drift_io::model::Side;
use egui_kittest::kittest::NodeT;
use std::path::Path;

const A_LINE: &str = "0\nLINE\n8\n0\n10\n0\n20\n5\n11\n50\n21\n5\n";

fn dxf(blocks: &str, entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// A cabinet `w` wide, 400 deep and 900 high: a polyface mesh, which has no flat curves.
fn cabinet(w: u32) -> String {
    let mut s = String::from("0\nPOLYLINE\n8\n0\n66\n1\n70\n64\n71\n8\n72\n6\n");
    for i in 0..8 {
        let pick = |bit: u32, v: u32| if i & bit == 0 { 0 } else { v };
        let (x, y, z) = (pick(1, w), pick(2, 400), pick(4, 900));
        s += &format!("0\nVERTEX\n8\n0\n70\n192\n10\n{x}\n20\n{y}\n30\n{z}\n");
    }
    for [a, b, c, d] in [
        [1, 3, 4, 2],
        [5, 6, 8, 7],
        [1, 2, 6, 5],
        [3, 7, 8, 4],
        [1, 5, 7, 3],
        [2, 4, 8, 6],
    ] {
        s += &format!("0\nVERTEX\n8\n0\n70\n128\n71\n{a}\n72\n{b}\n73\n{c}\n74\n{d}\n");
    }
    s + "0\nSEQEND\n"
}

/// A drawing of a line, two copies of a door (an L, 80 × 30), and the cabinet.
fn shop() -> String {
    let door = "0\nBLOCK\n2\nDOOR\n10\n0\n20\n0\n\
        0\nLINE\n8\n0\n10\n0\n20\n0\n11\n80\n21\n0\n\
        0\nLINE\n8\n0\n10\n80\n20\n0\n11\n80\n21\n30\n0\nENDBLK\n";
    let copies = "0\nINSERT\n8\n0\n2\nDOOR\n10\n200\n20\n0\n\
        0\nINSERT\n8\n0\n2\nDOOR\n10\n400\n20\n0\n50\n90\n";
    dxf(door, &format!("{A_LINE}{copies}{}", cabinet(600)))
}

/// The size of all the drawing's curves.
fn size(h: &Harness<'_, DriftApp>) -> (i64, i64) {
    let b = h.state().drawing.editor.bounds();
    let d = b.max - b.min;
    (d.x.round() as i64, d.y.round() as i64)
}

fn begin(h: &mut Harness<'static, DriftApp>, name: &str, text: &str, as_: ImportAs) {
    h.state_mut()
        .begin_import(name, text.as_bytes().to_vec(), Some(as_), 0.0);
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, DriftApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// A CAD drawing with 3D in it and blocks offers each by itself, in the same dialog whatever
/// it comes in as, with the scale and undo there are for the whole of it.
#[test]
fn a_view_or_a_block_of_a_drawing_is_imported_by_itself() {
    let Some(mut h) = harness() else { return };
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    for part in [
        "Whole drawing",
        "All views",
        "Shop (plan)",
        "Shop (front)",
        "Shop (side)",
        "DOOR",
    ] {
        assert!(h.query_by_label(part).is_some(), "{part}");
    }
    assert_eq!(asked(&h).part, CadPart::Whole);
    click(&mut h, "Shop (front)");
    assert_eq!(asked(&h).part, CadPart::View(Side::Front));
    assert!(
        h.query_by_label_contains("The model is 600 × 400 × 900 mm")
            .is_some()
    );
    save_png("drift_ui_import_parts.png", &mut h);
    click(&mut h, "Import");
    assert_eq!(size(&h), (600, 900));
    assert_eq!(lines(h.state()).len(), 4, "its outline, in whole lines");
    // One step.
    h.state_mut().drawing.editor.undo();
    h.run();
    assert!(h.state().drawing.editor.doc.is_empty());

    // Drawn at 1 : 10.
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    click(&mut h, "Shop (plan)");
    h.state_mut().pending_import.as_mut().unwrap().scale = 10.0;
    click(&mut h, "Import");
    assert_eq!(size(&h), (6000, 4000));
    h.state_mut().drawing.editor.undo();

    // A block: its curves, loose, and none of the rest.
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    click(&mut h, "DOOR");
    click(&mut h, "Import");
    assert_eq!(size(&h), (80, 30));
    let doc = &h.state().drawing.editor.doc;
    assert_eq!((doc.instances().count(), doc.blocks().count()), (0, 0));

    // To trace.
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Underlay);
    click(&mut h, "Shop (side)");
    click(&mut h, "Import");
    let doc = &h.state().drawing.editor.doc;
    let (_, u) = doc.underlays().next().expect("an underlay");
    let b = u.bounds();
    assert!((b.max - b.min).distance(DVec2::new(400.0, 900.0)) < 1e-3);
    assert_eq!(u.name, "Shop (side)");
}

/// A drawing of nothing but a mesh has no curves of its own: its views come in, where there
/// was nothing to import.
#[test]
fn a_drawing_of_only_a_mesh_is_imported_as_its_views() {
    let Some(mut h) = harness() else { return };
    let text = dxf("", &cabinet(600));
    begin(&mut h, "Cabinet.dxf", &text, ImportAs::NewDrawing);
    assert!(h.query_by_label("Whole drawing").is_none());
    assert_eq!(asked(&h).part, CadPart::Views);
    click(&mut h, "Open");
    assert!(h.state().pending_import.is_none());
    assert_eq!(h.state().drawing.file.name, "Cabinet.drift");
    // The plan above the front and the side beside it, 0.35 of the height between.
    assert_eq!(size(&h), (600 + 315 + 400, 900 + 315 + 400));
}

#[test]
fn a_flat_drawing_of_one_thing_has_nothing_to_choose() {
    let Some(mut h) = harness() else { return };
    begin(&mut h, "wall.dxf", &line_dxf(100.0), ImportAs::Geometry);
    assert!(h.query_by_label("What to bring in:").is_none());
    assert!(h.query_by_label("Whole drawing").is_none());
}

/// With the experimental views on, the model in a drawing can go on to that dialog, in its
/// own unit.
#[test]
fn more_views_are_there_when_models_are_on() {
    let Some(mut h) = harness() else { return };
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    let more = "More views and sections…";
    assert!(h.query_by_label(more).is_none());
    h.state_mut().model_views = true;
    h.run();
    save_png("drift_ui_import_more_views.png", &mut h);
    click(&mut h, more);
    h.run_steps(5);
    assert!(h.state().pending_import.is_none());
    let pending = h.state().pending_model.as_ref().expect("its dialog");
    assert!(!pending.new_drawing);
    assert_eq!(pending.options.unit_mm, 1.0);
    click(&mut h, "Draw views");
    assert_eq!(h.state().drawing.editor.doc.views().count(), 4);
}

/// In a small window the choices scroll, and the buttons stay in reach.
#[test]
fn the_dialog_fits_a_small_window() {
    let Some(mut h) = harness_sized(1024.0, 600.0) else {
        return;
    };
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    h.run_steps(4);
    save_png("drift_ui_import_small.png", &mut h);
    let button = h.get_by_label("Import").rect();
    assert!(button.max.y < 600.0, "{button:?}");
    click(&mut h, "Import");
    assert!(h.state().pending_import.is_none());
}

/// Whichever way a file comes in, the same dialog asks the same: only what it starts on
/// differs, and what the file can't be is there and can't be picked.
#[test]
fn every_way_in_asks_in_the_same_dialog() {
    let Some(mut h) = harness() else { return };
    let dir = folder("ways");
    let shop = shop();
    let files = [
        write(dir.join("shop.dxf"), shop.as_bytes()),
        write(dir.join("plan.svg"), LINE_SVG.as_bytes()),
        write(dir.join("plan.pdf"), &pdf_with_picture()),
    ];
    type Way = (
        &'static str,
        fn(&mut Harness<'static, DriftApp>, &Path),
        ImportAs,
    );
    let pick = |h: &mut Harness<'static, DriftApp>, path: &Path| {
        h.state().files.open_path(&path.to_owned());
    };
    let ways: [Way; 7] = [
        ("open", |_, _| {}, ImportAs::NewDrawing),
        (
            "import",
            |h, _| h.state_mut().pick_import_file(false),
            ImportAs::Geometry,
        ),
        (
            "underlays",
            |h, _| h.state_mut().pick_import_file(true),
            ImportAs::Underlay,
        ),
        (
            "insert",
            |h, _| h.state_mut().pick_file(Picking::Block),
            ImportAs::Block,
        ),
        (
            "link",
            |h, _| h.state_mut().pick_file(Picking::Linked),
            ImportAs::Linked,
        ),
        ("drop", |_, _| {}, ImportAs::NewDrawing),
        ("handed over", |_, _| {}, ImportAs::NewDrawing),
    ];
    for path in &files {
        let cad = path.extension().is_some_and(|e| e == "dxf");
        for (way, ask, starts) in ways {
            if starts.is_block() && !cad {
                continue;
            }
            ask(&mut h, path);
            match way {
                "drop" => drop_file(&mut h, path),
                "handed over" => h.state_mut().open_requested(vec![path.clone()]),
                _ => pick(&mut h, path),
            }
            h.run_steps(3);
            let name = path.display();
            assert!(h.state().dropped.is_none(), "{way} {name}");
            assert_eq!(asked(&h).mode, starts, "{way} {name}");
            assert_eq!(
                h.query_by_label("What to bring in:").is_some(),
                cad,
                "{way} {name}"
            );
            for label in [
                "New drawing",
                "Editable geometry",
                "Underlay to trace",
                "Block to place",
                "Linked block",
            ] {
                let row = h.get_by_role_and_label(egui::accesskit::Role::RadioButton, label);
                let off = row.accesskit_node().is_disabled();
                assert_eq!(off, !cad && label.contains("lock"), "{way} {name} {label}");
            }
            if way == "open" && !cad {
                save_png("drift_ui_import_svg.png", &mut h);
            }
            click(&mut h, "Cancel");
            let app = h.state();
            assert!(app.pending_import.is_none() && app.import_path.is_none());
            assert!(app.picking.is_none() && app.import_as.is_none());
            assert!(app.drawing.editor.doc.is_empty() && app.drawing_count() == 1);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Insert block from file… of a drawing with several things in it asks in the import dialog,
/// and one part is placed as a block; a drawing of one thing is placed at once.
#[test]
fn a_part_of_a_drawing_is_placed_as_a_block() {
    let Some(mut h) = harness() else { return };
    let dir = folder("part-block");
    let path = write(dir.join("Shop.dxf"), shop().as_bytes());
    let ctx = h.ctx.clone();
    let insert = |h: &mut Harness<'static, DriftApp>, path: &Path| {
        h.state_mut().run_command(&ctx, Command::InsertBlock);
        h.state().files.open_path(&path.to_owned());
        h.run_steps(3);
    };
    insert(&mut h, &path);
    assert_eq!(asked(&h).mode, ImportAs::Block);
    // (One block is one thing: not all the views at once. Nor has it a scale.)
    assert!(h.query_by_label("All views").is_none());
    assert!(h.query_by_label("Drawn at").is_none());
    save_png("drift_ui_import_block.png", &mut h);
    click(&mut h, "Shop (front)");
    click(&mut h, "Place");
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(600, 900)]);
    insert(&mut h, &path);
    click(&mut h, "DOOR");
    click(&mut h, "Place");
    place(&mut h, DVec2::new(40.0, 20.0));
    assert_eq!(copies(&h), [(600, 900), (80, 30)]);
    // All of it: what the model is, and what was left out, both said.
    insert(&mut h, &path);
    click(&mut h, "Place");
    let said = h.state().status.as_ref().unwrap().text.clone();
    assert!(said.contains("600 × 400 × 900 mm"), "{said}");
    assert!(said.contains("Left out of the block: 1 × "), "{said}");

    // All the views chosen, then a block after all: one of them is.
    begin(&mut h, "Shop.dxf", &shop(), ImportAs::Geometry);
    click(&mut h, "All views");
    click(&mut h, "Block to place");
    assert_ne!(asked(&h).part, CadPart::Views);
    click(&mut h, "Cancel");

    let one = write(dir.join("bar.dxf"), line_dxf(100.0).as_bytes());
    insert(&mut h, &one);
    assert!(h.state().pending_import.is_none(), "nothing to ask");
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    let _ = std::fs::remove_dir_all(dir);
}

/// Dropped, and linked from the dialog: a view of the drawing's model follows the file.
#[test]
fn a_part_linked_from_the_dialog_follows_the_file() {
    let Some(mut h) = harness() else { return };
    let dir = folder("part-link");
    let path = write(dir.join("Cabinet.dxf"), dxf("", &cabinet(600)).as_bytes());
    drop_file(&mut h, &path);
    click(&mut h, "Linked block");
    click(&mut h, "Cabinet (front)");
    save_png("drift_ui_import_link.png", &mut h);
    click(&mut h, "Link");
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(600, 900)]);
    let linked = h.state().drawing.editor.linked_blocks();
    assert_eq!(linked[0].link.block, "Cabinet (front)");
    assert_eq!(std::path::PathBuf::from(&linked[0].link.path), path);
    // Saved again, wider.
    std::fs::write(&path, dxf("", &cabinet(750))).unwrap();
    let f = std::fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(750, 900)]);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the pickers list, what a dropped file is taken for and what a library folder shows
/// are one list.
#[test]
fn the_pickers_and_the_drop_agree_on_what_drift_reads() {
    for models in [false, true] {
        let import = import_file(models).extensions;
        let open = open_file(models).extensions;
        assert!(open.contains(&drift_io::EXTENSION));
        assert!(import.iter().all(|e| open.contains(e)));
        assert_eq!(open.len(), import.len() + 1);
        assert!(import.iter().all(|e| importable(&format!("a.{e}"))));
    }
    for ext in BLOCK_FILE.extensions {
        assert!(holds_blocks(&format!("A.{}", ext.to_uppercase())));
        assert!(open_file(true).extensions.contains(ext));
    }
    assert!(!holds_blocks("a.svg") && !importable("dxf") && !importable("a.dxf.txt"));
}

/// A drawing that is one block's own file, with a mesh in it: all of it is the block.
#[test]
fn a_blocks_own_file_with_a_model_is_placed_whole() {
    let Some(mut h) = harness() else { return };
    let block = format!(
        "0\nBLOCK\n2\nUNIT\n10\n0\n20\n0\n{A_LINE}{}0\nENDBLK\n",
        cabinet(600)
    );
    let text = dxf(&block, "0\nINSERT\n8\n0\n2\nUNIT\n10\n0\n20\n0\n");
    begin(&mut h, "Unit.dxf", &text, ImportAs::Block);
    assert_eq!(asked(&h).part, CadPart::Whole);
    click(&mut h, "Place");
    let said = h.state().status.as_ref().unwrap().text.clone();
    assert_eq!(h.state().tool.kind(), ToolKind::Block, "{said}");
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(50, 0)]);
}

/// The text of a block a drawing holds stays behind when the block is placed: said before.
#[test]
fn text_left_out_of_a_held_block_is_said() {
    let Some(mut h) = harness() else { return };
    let block = "0\nBLOCK\n2\nTAG\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n80\n21\n0\n\
        0\nTEXT\n8\n0\n10\n0\n20\n5\n40\n5\n1\nHELLO\n0\nENDBLK\n";
    let copy = "0\nINSERT\n8\n0\n2\nTAG\n10\n200\n20\n0\n";
    let text = dxf(block, &format!("{A_LINE}{copy}"));
    begin(&mut h, "Tag.dxf", &text, ImportAs::Block);
    let said = "Text in a block it holds doesn't come with it";
    assert!(h.query_by_label_contains(said).is_none());
    click(&mut h, "TAG");
    assert!(h.query_by_label_contains(said).is_some());
    // As geometry it does.
    click(&mut h, "Editable geometry");
    assert!(h.query_by_label_contains(said).is_none());
    click(&mut h, "Import");
    assert_eq!(h.state().drawing.editor.doc.texts().count(), 1);
}

/// A file the system hands over to a window with a drawing in it was asked to be opened, as
/// with File → Open: it starts on a drawing of its own. One dropped on the drawing starts on
/// geometry in it.
#[test]
fn a_file_handed_over_to_a_drawing_starts_on_a_drawing_of_its_own() {
    let Some(mut h) = harness() else { return };
    let dir = folder("handed-over");
    let path = write(dir.join("wall.dxf"), line_dxf(100.0).as_bytes());
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc
        .add_text(drift_core::SketchText::new("mine", DVec2::ZERO, 5.0));
    ed.commit("Text");
    h.run();
    h.state_mut().open_requested(vec![path.clone()]);
    h.run_steps(3);
    assert_eq!(asked(&h).mode, ImportAs::NewDrawing);
    click(&mut h, "Open");
    h.run_steps(3);
    assert_eq!(h.state().drawing_count(), 2);
    assert_eq!(h.state().drawing.file.name, "wall.drift");
    drop_file(&mut h, &path);
    assert_eq!(asked(&h).mode, ImportAs::Geometry);
    let _ = std::fs::remove_dir_all(dir);
}

/// Choose a block in it…, of a library folder's CAD drawing, asks in the same dialog.
#[test]
fn a_library_folders_drawing_asks_in_the_same_dialog() {
    let Some(mut h) = harness() else { return };
    let dir = folder("library-part");
    write(dir.join("Shop.dxf"), shop().as_bytes());
    h.state_mut().block_folders.folders = vec![dir.clone()];
    super::block_files::folders_read(&mut h);
    h.get_by_label("Shop").click_secondary();
    h.run_steps(2);
    click(&mut h, "Choose a block in it…");
    assert!(h.state().insert_block.is_none());
    assert_eq!(asked(&h).mode, ImportAs::Block);
    click(&mut h, "DOOR");
    click(&mut h, "Place");
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(80, 30)]);
    let _ = std::fs::remove_dir_all(dir);
}

/// Choosing what it comes in as makes the dialog taller or shorter, and leaves the choices
/// under the pointer.
#[test]
fn the_choices_stay_put_as_the_dialog_grows_and_shrinks() {
    let Some(mut h) = harness_sized(1280.0, 800.0) else {
        return;
    };
    begin(&mut h, "shop.dxf", &shop(), ImportAs::Geometry);
    let at = |h: &Harness<'static, DriftApp>| h.get_by_label("New drawing").rect();
    let foot = |h: &Harness<'static, DriftApp>| h.get_by_label("Cancel").rect().bottom();
    let (before, tall) = (at(&h), foot(&h));
    for label in ["Block to place", "Underlay to trace", "Editable geometry"] {
        h.get_by_label(label).click();
        for frame in 0..5 {
            h.run_steps(1);
            assert_eq!(at(&h), before, "{label}, frame {frame}");
        }
        assert!(foot(&h) <= tall, "all of it in the window");
    }
    h.get_by_label("Block to place").click();
    h.run_steps(3);
    assert!(foot(&h) < tall - 40.0, "shorter, with less to choose");
}
