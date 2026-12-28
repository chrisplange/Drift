//! Blocks to and from files (#775): Save block as…, Insert block from file… (menu, palette,
//! drop), library folders in the Blocks tab, and the built-in library exported.

use super::*;
use crate::Editor;
use crate::agent::Session;
use crate::app::block_files_ui::{BlockFormat, LIBRARY_FOLDER, block_bytes, read_blocks};
use crate::app::document::{FolderFor, Picking};
use crate::commands::Command;
use crate::output::CadFormat;
use crate::ui_tests::import::{drop_file, line_dxf};
use drift_core::Document;
use drift_io::Metadata;
use std::path::{Path, PathBuf};

/// A folder of this test's own, empty.
pub(super) fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-block-files-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A drawing with the parametric block `trestle` (600 × 400, `W` its width, a type "Wide"
/// of 900), its first copy and one more.
pub(super) fn trestle() -> Document {
    let mut s = Session::new();
    let script = "let W = 600 mm\n\
        line ta from 0,0 to 600,0\nline tb from 600,0 to 600,400\n\
        line tc from 600,400 to 0,400\nline td from 0,400 to 0,0\n\
        horizontal ta\nvertical tb\nhorizontal tc\nvertical td\n\
        dim ta = W\ndim tb = 400\n\
        block trestle of ta, tb, tc, td base ta.start\n\
        place t2 trestle at 2000,0 with W = 900 mm\ntype t2 save \"Wide\"";
    let out = s.call("run_script", &serde_json::json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    s.editor.doc.clone()
}

/// `trestle`'s block as a file in `format`, showing the block as drawn.
pub(super) fn trestle_file(format: BlockFormat) -> Vec<u8> {
    let doc = trestle();
    let id = doc.block_named("trestle").unwrap();
    let ctx = egui::Context::default();
    // (Fonts are there after a first frame, which nothing draws.)
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let painter = ctx.layer_painter(egui::LayerId::background());
    block_bytes(&doc, id, drift_core::blocks::AS_DRAWN, format, &painter).unwrap()
}

pub(super) fn write(path: PathBuf, contents: &[u8]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, contents).unwrap();
    path
}

/// The sizes of the drawing's copies.
pub(super) fn copies(h: &Harness<'_, DriftApp>) -> Vec<(i64, i64)> {
    let ed = &h.state().drawing.editor;
    ed.doc
        .instances()
        .map(|(id, _)| {
            let b = ed.instance_bounds(id);
            let d = b.max - b.min;
            (d.x.round() as i64, d.y.round() as i64)
        })
        .collect()
}

/// Click on the canvas with the block being placed, and put the tool down.
pub(super) fn place(h: &mut Harness<'static, DriftApp>, at: DVec2) {
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    click_world(h, at);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().set_tool(ToolKind::Select);
    h.run();
}

/// Hand over the file the system's dialog would.
fn picked(h: &mut Harness<'static, DriftApp>, path: &Path) {
    assert_eq!(h.state().picking, Some(Picking::Block));
    h.state().files.open_path(&path.to_owned());
    h.run_steps(3);
}

#[test]
fn a_block_is_saved_from_its_copy_in_the_format_chosen() {
    let Some(mut h) = harness() else { return };
    table_block(&mut h);
    h.get_by_label("Save block as…").click();
    h.run();
    assert!(h.state().save_block.is_some());
    save_png("drift_ui_save_block.png", &mut h);
    h.get_by_label(CadFormat::Dxf.label()).click();
    h.run();
    assert_eq!(h.state().block_format, BlockFormat::Cad(CadFormat::Dxf));
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().save_block.is_none(), "Esc closes it");
    // The format is remembered, and Save… closes it (the file goes to the system's dialog).
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::SaveBlock);
    h.run();
    assert_eq!(h.state().block_format, BlockFormat::Cad(CadFormat::Dxf));
    h.get_by_label("Save…").click();
    h.run();
    assert!(h.state().save_block.is_none());
    assert!(h.state().status.as_ref().is_none_or(|s| !s.error));
}

/// Every format comes back as the block; `.drift` with its values and types.
#[test]
fn a_saved_block_comes_back_from_every_format() {
    for format in BlockFormat::ALL {
        let bytes = trestle_file(format);
        let name = format!("trestle.{}", format.extension());
        let file = read_blocks(&name, &bytes, drift_core::Units::metric()).unwrap();
        let mut ed = Editor::new(Document::new());
        let (id, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
        let b = ed.doc.block(id).unwrap();
        let size = b.bounds_of(set).max - b.bounds_of(set).min;
        assert!(
            size.distance(DVec2::new(600.0, 400.0)) < 1e-3,
            "{format:?}: {size:?}"
        );
        // (DXF R12 writes names in capitals.)
        assert!(b.name.eq_ignore_ascii_case("trestle"), "{format:?}");
        assert_eq!(b.is_parametric(), format == BlockFormat::Drift);
        assert_eq!(b.types().len(), usize::from(format == BlockFormat::Drift));
    }
}

#[test]
fn a_block_is_inserted_from_the_menu_and_the_palette() {
    let Some(mut h) = harness() else { return };
    let dir = folder("insert");
    let drift = write(dir.join("trestle.drift"), &trestle_file(BlockFormat::Drift));
    h.get_by_label("Object").click();
    h.run();
    h.get_by_label("Insert block from file…").click();
    h.run();
    picked(&mut h, &drift);
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(600, 400)]);
    // Its copies take types and values, as they did where it was drawn.
    let ed = &mut h.state_mut().drawing.editor;
    ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
    let block = ed.picked_parametric_block().expect("still parametric");
    let wide = ed.doc.block(block).unwrap().type_named("Wide");
    ed.set_copy_type(wide).unwrap();
    assert_eq!(copies(&h), [(900, 400)]);

    // The palette's INSERT, for a DWG and a DXF: another block of the same name.
    let spec = crate::commands::spec(Command::InsertBlock).unwrap();
    assert!(spec.aliases.contains(&"INSERT"));
    for (name, format) in [
        ("trestle.dwg", BlockFormat::Cad(CadFormat::Dwg)),
        ("shelf.dxf", BlockFormat::Cad(CadFormat::Dxf)),
    ] {
        let path = write(dir.join(name), &trestle_file(format));
        let ctx = h.ctx.clone();
        h.state_mut().run_command(&ctx, Command::InsertBlock);
        picked(&mut h, &path);
        place(&mut h, DVec2::new(40.0, 20.0));
    }
    assert_eq!(copies(&h).len(), 3);
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.block_named("trestle (2)").is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_with_several_blocks_asks_which() {
    let Some(mut h) = harness() else { return };
    let dir = folder("several");
    let text = drift_io::save(&trestle(), &Metadata::default());
    let path = write(dir.join("shop.drift"), text.as_bytes());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &path);
    assert!(h.state().insert_block.is_some());
    save_png("drift_ui_insert_block.png", &mut h);
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().insert_block.is_none());
    assert_eq!(h.state().drawing.editor.doc.blocks().count(), 0);
    // The whole drawing, as one block named after the file.
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &path);
    h.get_by_label("Whole drawing").click();
    h.run();
    place(&mut h, DVec2::ZERO);
    // (From the first copy's left to the wide one's right, which grew about its middle.)
    assert_eq!(copies(&h), [(2750, 400)]);
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.block_named("shop").is_some());
    // Or the block in it.
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &path);
    h.get_by_label("trestle").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.place_block, ed.doc.block_named("trestle"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_block_file_changes_nothing() {
    let Some(mut h) = harness() else { return };
    let dir = folder("unreadable");
    let bad = write(dir.join("bad.drift"), b"{ not a drawing");
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &bad);
    let app = h.state();
    assert!(app.status.as_ref().is_some_and(|s| s.error));
    assert!(app.drawing.editor.doc.is_empty());
    assert_eq!(app.tool.kind(), ToolKind::Select);
    // A file that has gone: what it was picked for goes too.
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &dir.join("gone.drift"));
    assert_eq!(h.state().picking, None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dropped_file_can_go_in_as_a_block() {
    let Some(mut h) = harness() else { return };
    let dir = folder("drop");
    let dxf = write(dir.join("bar.dxf"), line_dxf(100.0).as_bytes());
    drop_file(&mut h, &dxf);
    h.get_by_label("Block to place").click();
    h.run();
    h.get_by_label("Place").click();
    h.run_steps(3);
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(100, 0)]);
    assert!(h.state().drawing.editor.doc.block_named("bar").is_some());
    // A Drift drawing dropped on this one asks too.
    let drift = write(dir.join("trestle.drift"), &trestle_file(BlockFormat::Drift));
    drop_file(&mut h, &drift);
    assert!(h.state().pending_import.is_none());
    save_png("drift_ui_drop_sketch.png", &mut h);
    h.get_by_label("Insert as a block").click();
    h.run_steps(3);
    place(&mut h, DVec2::new(0.0, 30.0));
    assert_eq!(copies(&h).len(), 2);
    // Open: in a tab of its own, beside this drawing and its unsaved changes.
    drop_file(&mut h, &drift);
    h.get_by_label("Open").click();
    h.run_steps(3);
    assert_eq!(h.state().pending, None);
    assert_eq!(h.state().drawing.file.name, "trestle.drift");
    assert_eq!(h.state().drawing_count(), 2);
    assert!(h.state().tab(0).unwrap().is_dirty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drawing_dropped_on_a_blank_one_opens() {
    let Some(mut h) = harness() else { return };
    let dir = folder("drop-blank");
    let drift = write(dir.join("trestle.drift"), &trestle_file(BlockFormat::Drift));
    drop_file(&mut h, &drift);
    assert!(h.state().dropped.is_none());
    assert_eq!(h.state().drawing.file.name, "trestle.drift");
    let _ = std::fs::remove_dir_all(dir);
}

/// Show the Blocks tab and wait for its folders to be read.
pub(super) fn folders_read(h: &mut Harness<'static, DriftApp>) {
    h.state_mut().show_panel(Panel::Blocks);
    // `run` waits for the UI to go quiet, which it doesn't while files are arriving.
    h.step();
    for _ in 0..3000 {
        if !h.state().block_folders.busy() {
            h.run();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.step();
    }
    panic!("the folders were never read");
}

#[test]
fn library_folders_are_listed_searched_and_placed_from() {
    let Some(mut h) = harness() else { return };
    let dir = folder("library");
    write(
        dir.join("Shop/trestle.drift"),
        &trestle_file(BlockFormat::Drift),
    );
    write(dir.join("bar.dxf"), line_dxf(100.0).as_bytes());
    write(dir.join("Shop/broken.drift"), b"{ not a drawing");
    write(dir.join("notes.txt"), b"not a block");
    write(dir.join("Shop/trestle.drift.bak"), b"nor this");
    h.state_mut().show_panel(Panel::Blocks);
    h.run();
    h.get_by_label("Blocks options").click();
    h.run();
    h.get_by_label("Library folders…").click();
    h.run();
    assert!(h.state().show_settings);
    h.get_by_label("Add folder…").click();
    h.run();
    assert_eq!(h.state().picking_folder, Some(FolderFor::Blocks));
    h.state()
        .files
        .deliver(drift_platform::FileEvent::Folder(dir.clone()));
    h.run_steps(2);
    assert_eq!(h.state().block_folders.folders, std::slice::from_ref(&dir));
    save_png("drift_ui_block_prefs.png", &mut h);
    h.key_press(Key::Escape);
    h.run_steps(2);
    folders_read(&mut h);
    h.get_by_label("bar");
    // (One tile, with the block's type on its menu.)
    h.get_by_label("trestle");
    h.get_by_label("Type of trestle: No type");
    h.get_by_label_contains("1 file is left out");
    save_png("drift_ui_block_folder.png", &mut h);
    // The type picked is the type placed.
    place_type(&mut h, "trestle", "Wide");
    h.run_steps(2);
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(900, 400)]);
    // The tile shows it: clicked, it is the block the drawing has, of that type again.
    h.get_by_label("Type of trestle: Wide");
    h.get_by_label("trestle").click();
    h.run_steps(2);
    place(&mut h, DVec2::new(40.0, 20.0));
    assert_eq!(h.state().drawing.editor.doc.blocks().count(), 1);
    // One search finds them, by name or category, and the built-in library's.
    h.state_mut().block_search = "bar".into();
    h.run();
    h.get_by_label("bar");
    assert!(h.query_by_label("trestle").is_none());
    h.state_mut().block_search = "shop wide".into();
    h.run();
    h.get_by_label("trestle · Wide");
    assert!(h.query_by_label("bar").is_none());
    h.state_mut().block_search = String::new();
    h.run();
    // The panel's one picker, over the blocks however far they are scrolled, has the folder
    // and its categories too: one picked is all that is shown, from its first block.
    let title = drift_platform::file_name(&dir);
    h.get_by_value("Doors").click();
    h.run();
    h.get_by_label(&format!("{title} / Shop")).click();
    h.run();
    h.run();
    h.get_by_value(&format!("{title} / Shop"));
    h.get_by_label("trestle");
    assert!(h.query_by_label("bar").is_none());
    assert!(h.query_by_label("Door – Single Swing").is_none());
    save_png("drift_ui_block_folder_picked.png", &mut h);
    // A search is still of everything; the category picked is back after it.
    h.state_mut().block_search = "bar".into();
    h.run();
    h.get_by_label("bar");
    h.get_by_label("Grab Bar");
    h.state_mut().block_search = String::new();
    h.run();
    h.get_by_value(&format!("{title} / Shop")).click();
    h.run();
    h.get_by_label("Windows").click();
    h.run();
    h.run();
    h.get_by_label("Window – Fixed");
    h.get_by_label("bar");
    h.get_by_label("trestle");
    // A file added is found on Refresh, and one gone is gone.
    std::fs::remove_file(dir.join("bar.dxf")).unwrap();
    write(dir.join("rod.dxf"), line_dxf(50.0).as_bytes());
    h.run();
    h.get_by_label("Refresh").click();
    h.run_steps(2);
    folders_read(&mut h);
    h.get_by_label("rod");
    assert!(h.query_by_label("bar").is_none());
    // The folders are kept, and a folder that has gone says so.
    let mut storage = MemoryStorage::default();
    h.state_mut().block_folders.built_in = false;
    h.state().block_folders.save(&mut storage);
    let _ = std::fs::remove_dir_all(&dir);
    let Some(mut h) = harness() else { return };
    h.state_mut().block_folders.load(&storage);
    folders_read(&mut h);
    assert_eq!(h.state().block_folders.folders, [dir]);
    // (The picker is there for the folders alone.)
    h.get_by_value("All categories");
    h.get_by_label_contains("This folder can't be read");
    assert!(h.query_by_label("Add all").is_none(), "no built-in library");
}

#[test]
fn the_built_in_library_is_exported_and_used_as_a_folder() {
    let Some(mut h) = harness() else { return };
    let dir = folder("export");
    let ctx = h.ctx.clone();
    let export = |h: &mut Harness<'static, DriftApp>, to: &Path| {
        h.state_mut().run_command(&ctx, Command::ExportLibrary);
        assert_eq!(h.state().picking_folder, Some(FolderFor::Library));
        h.state()
            .files
            .deliver(drift_platform::FileEvent::Folder(to.to_owned()));
        h.run_steps(2);
        let status = h.state().status.as_ref().unwrap();
        assert!(!status.error, "{}", status.text);
        status.text.clone()
    };
    let said = export(&mut h, &dir);
    let library = dir.join(LIBRARY_FOLDER);
    assert!(library.join("Doors").is_dir(), "{said}");
    // Again, into the folder itself: a file changed since is left alone, one gone is back.
    let mut files: Vec<PathBuf> = std::fs::read_dir(library.join("Beds"))
        .or_else(|_| std::fs::read_dir(library.join("Furniture")))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    std::fs::write(&files[0], b"mine").unwrap();
    std::fs::remove_file(&files[1]).unwrap();
    let said = export(&mut h, &library);
    assert!(said.starts_with("Exported 1 blocks"), "{said}");
    assert!(said.contains("1 already there"), "{said}");
    assert_eq!(std::fs::read(&files[0]).unwrap(), b"mine");
    std::fs::remove_file(&files[0]).unwrap();
    export(&mut h, &dir);
    // As a library folder: every file is read.
    h.state_mut().block_folders.built_in = false;
    h.state_mut().block_folders.add(library);
    folders_read(&mut h);
    assert!(h.query_by_label_contains("left out").is_none());
    let n = drift_edit::block_files::library_files(drift_core::Units::metric()).len();
    h.get_by_label(&format!("{n} blocks"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Hand over `path` as the newer version of a block that was asked for.
fn picked_version(h: &mut Harness<'static, DriftApp>, path: &Path) {
    assert!(matches!(
        h.state().picking,
        Some(Picking::BlockVersion { .. })
    ));
    h.state().files.open_path(&path.to_owned());
    h.run_steps(3);
}

/// Replace block from file… (#872): at once when nothing is lost, else asked first, with
/// what is; every copy follows.
#[test]
fn a_block_is_replaced_from_a_file() {
    let Some(mut h) = harness() else { return };
    let dir = folder("replace");
    let mut doc = trestle();
    doc.set_draft_style(h.state().drawing.editor.doc.draft_style());
    h.state_mut().drawing.editor = Editor::new(doc);
    h.run();
    let block = h.state().drawing.editor.doc.block_named("trestle").unwrap();
    let ctx = h.ctx.clone();
    let pick = |h: &mut Harness<'static, DriftApp>| {
        let copy = h.state().drawing.editor.doc.instances().next().unwrap().0;
        h.state_mut().drawing.editor.selected_instances = [copy].into();
        h.run();
    };
    let before = copies(&h);
    assert_eq!(before, [(600, 400), (900, 400)]);

    // Its own file, which changes nothing: no question asked.
    let same = write(dir.join("trestle.drift"), &trestle_file(BlockFormat::Drift));
    pick(&mut h);
    h.state_mut().run_command(&ctx, Command::ReplaceBlock);
    picked_version(&mut h, &same);
    assert!(h.state().replace_block.is_none());
    let said = h.state().status.as_ref().unwrap().text.clone();
    assert!(said.contains("already as in trestle.drift"), "{said}");

    // A plain drawing loses the type and the width: asked first.
    let plain = write(dir.join("line.dxf"), line_dxf(500.0).as_bytes());
    pick(&mut h);
    h.get_by_label("Replace from file…").click();
    h.run();
    picked_version(&mut h, &plain);
    assert!(h.state().replace_block.is_some());
    assert!(h.query_by_label("This is lost:").is_some());
    // A file handed over by the system waits until it is answered.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let queue = std::sync::Mutex::new(vec!["other.drift".into()]);
        h.state_mut().open_waiting(&queue);
        assert_eq!(queue.lock().unwrap().len(), 1);
    }
    save_png("drift_ui_replace_block.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().replace_block.is_none(), "Esc closes it");
    assert_eq!(copies(&h), before, "nothing changed");

    pick(&mut h);
    h.state_mut().run_command(&ctx, Command::ReplaceBlock);
    picked_version(&mut h, &plain);
    h.get_by_label("Replace").click();
    h.run_steps(3);
    assert!(h.state().replace_block.is_none());
    let ed = &h.state().drawing.editor;
    assert!(!ed.doc.block(block).unwrap().is_parametric());
    assert_ne!(copies(&h), before);
    assert_eq!(copies(&h)[0], copies(&h)[1], "both are the new version");
    h.state_mut().drawing.editor.undo();
    assert_eq!(copies(&h), before);

    // A file that can't be read says so, and changes nothing.
    let broken = write(dir.join("broken.dwg"), b"AC1032");
    pick(&mut h);
    h.state_mut().run_command(&ctx, Command::ReplaceBlock);
    picked_version(&mut h, &broken);
    assert!(h.state().status.as_ref().unwrap().error);
    assert_eq!(copies(&h), before);

    // Picked for one drawing, a file does nothing to another.
    h.state_mut().run_command(&ctx, Command::ReplaceBlock);
    h.state_mut().run_command(&ctx, Command::New);
    h.run();
    picked_version(&mut h, &plain);
    assert!(h.state().replace_block.is_none());
    assert!(h.state().status.as_ref().unwrap().error);
    let _ = std::fs::remove_dir_all(dir);
}

/// Replace file… on an underlay, in the Layers panel (#872).
#[test]
fn an_underlay_is_replaced_in_the_layers_panel() {
    let Some(mut h) = harness() else { return };
    let dir = folder("replace-underlay");
    let text = line_dxf(500.0);
    let read = drift_io::dxf::read(&text, 1.0).unwrap();
    let app = h.state_mut();
    let id = app
        .drawing
        .editor
        .import_cad_underlay("site.dxf", &read, 1.0)
        .unwrap()
        .id;
    app.drawing.editor.update_underlay(id, "Place", |u| {
        u.at = DVec2::new(50.0, 60.0);
        u.angle = 90.0;
    });
    app.show_panel(crate::dock::Panel::Layers);
    h.run();
    let was = h.state().drawing.editor.doc.underlay(id).unwrap().clone();
    let newer = write(dir.join("site-2.dxf"), text.as_bytes());
    h.get_by_label("Replace file…").click();
    h.run();
    assert!(matches!(
        h.state().picking,
        Some(Picking::Underlay { cad: true, .. })
    ));
    save_png("drift_ui_replace_underlay.png", &mut h);
    h.state().files.open_path(&newer);
    h.run_steps(3);
    let now = h.state().drawing.editor.doc.underlay(id).unwrap().clone();
    assert_eq!(
        (now.at, now.angle, now.scale),
        (was.at, was.angle, was.scale)
    );
    assert_eq!(now.source, "site-2.dxf");
    let said = h.state().status.as_ref().unwrap().text.clone();
    assert!(
        said.starts_with("Replaced site.dxf with site-2.dxf"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Where Drift can't tell where a new version goes, the dialog has the user say (#872).
#[test]
fn where_a_new_version_goes_is_asked() {
    let Some(mut h) = harness() else { return };
    let dir = folder("placing");
    // Three uprights; then with a fourth, from another base point.
    let uprights = |xs: &[f64]| {
        let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
        for x in xs {
            text += &format!(
                "0\nLINE\n8\n0\n10\n{x}\n20\n0\n11\n{x}\n21\n{}\n",
                100.0 + x.abs()
            );
        }
        text + "0\nENDSEC\n0\nEOF\n"
    };
    let old = uprights(&[10.0, 20.0, 40.0]);
    let file = read_blocks("rail.dxf", old.as_bytes(), drift_core::Units::metric()).unwrap();
    let ed = &mut h.state_mut().drawing.editor;
    let (block, set) = ed.insert_file_block(&file.blocks[0]).unwrap();
    ed.place_copy(block, set, DVec2::ZERO, 0.0, false);
    let copy = *ed.selected_instances.iter().next().unwrap();
    let was = ed.instance_bounds(copy);
    h.run();
    // (Their heights are as they were: 110, 120 and 140.)
    let mut newer = String::from("0\nSECTION\n2\nENTITIES\n");
    for (x, top) in [
        (510.0, 110.0),
        (520.0, 120.0),
        (540.0, 140.0),
        (575.0, 90.0),
    ] {
        newer += &format!("0\nLINE\n8\n0\n10\n{x}\n20\n0\n11\n{x}\n21\n{top}\n");
    }
    newer += "0\nENDSEC\n0\nEOF\n";
    let path = write(dir.join("rail-2.dxf"), newer.as_bytes());
    let ctx = h.ctx.clone();
    for (label, moved) in [
        ("On the old shape", 0.0),
        ("At the file's base point", 500.0),
    ] {
        h.state_mut().drawing.editor.selected_instances = [copy].into();
        h.run();
        h.state_mut().run_command(&ctx, Command::ReplaceBlock);
        picked_version(&mut h, &path);
        assert!(h.state().replace_block.is_some(), "asked");
        assert!(
            h.query_by_label("3 of its 4 curves lie where the old version has one")
                .is_some()
        );
        h.get_by_label(label).click();
        h.run_steps(3);
        save_png("drift_ui_replace_placing.png", &mut h);
        h.get_by_label("Replace").click();
        h.run_steps(3);
        assert!(h.state().replace_block.is_none());
        let now = h.state().drawing.editor.instance_bounds(copy);
        assert!(
            (now.min.x - was.min.x - moved).abs() < 1e-6,
            "{label}: {now:?}"
        );
        h.state_mut().drawing.editor.undo();
        h.run();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A 3D model picked for Insert block from file… asks which of its views: plan, front or
/// side, each a block at the model's size.
#[test]
fn a_3d_model_asks_which_view_and_places_it() {
    let Some(mut h) = harness() else { return };
    let dir = folder("model");
    // A shelf 400 wide, 300 deep and 900 high, as an OBJ (Y is up in it).
    let obj = "\
v 0 0 0\nv 400 0 0\nv 400 900 0\nv 0 900 0\n\
v 0 0 300\nv 400 0 300\nv 400 900 300\nv 0 900 300\n\
f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 4 8 7 3\nf 1 5 8 4\nf 2 3 7 6\n";
    let path = write(dir.join("Shelf.obj"), obj.as_bytes());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::InsertBlock);
    picked(&mut h, &path);
    let names: Vec<String> = h
        .state()
        .insert_block
        .as_ref()
        .map(|i| i.file.blocks.iter().map(|b| b.block.name.clone()).collect())
        .unwrap_or_default();
    assert_eq!(names, ["Shelf (plan)", "Shelf (front)", "Shelf (side)"]);
    save_png("drift_ui_insert_model.png", &mut h);
    h.get_by_label("Shelf (front)").click();
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        status.as_deref(),
        Some(
            "Click to place \u{201c}Shelf (front)\u{201d}: 400 × 300 × 900 mm (wide × deep × high)"
        )
    );
    place(&mut h, DVec2::ZERO);
    assert_eq!(copies(&h), [(400, 900)]);
    let _ = std::fs::remove_dir_all(dir);
}
