//! Linked files: Link a file…, the block following its file as that is saved again, and
//! File → Linked files… (update, relink, unlink).

use super::block_files::{copies, folder, place, trestle_file, write};
use super::*;
use crate::agent::Session;
use crate::app::block_files_ui::BlockFormat;
use crate::app::document::Picking;
use crate::app::linked_files::LinkState;
use crate::commands::Command;
use drift_core::BlockId;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A drawing of a rectangle `w` by `h`, as a `.drift` file's text.
fn plan(w: f64, h: f64) -> Vec<u8> {
    let mut s = Session::new();
    let script = format!(
        "line a from 0,0 to {w},0\nline b from {w},0 to {w},{h}\n\
         line c from {w},{h} to 0,{h}\nline d from 0,{h} to 0,0"
    );
    let out = s.call("run_script", &serde_json::json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    drift_io::save(&s.editor.doc, &Default::default()).into_bytes()
}

/// Write `contents` to `path` as if `later` seconds from now (a file saved again has
/// another time).
fn save_again(path: &Path, contents: &[u8], later: u64) {
    std::fs::write(path, contents).unwrap();
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(later))
        .unwrap();
}

/// Link a file…, with `path` picked, and its block placed at the origin.
fn link(h: &mut Harness<'static, DriftApp>, path: &Path) -> BlockId {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkFile);
    assert_eq!(h.state().picking, Some(Picking::Linked));
    h.state().files.open_path(&path.to_owned());
    h.run_steps(3);
    place(h, DVec2::ZERO);
    let linked = h.state().drawing.editor.linked_blocks();
    linked.last().unwrap().id
}

fn state(h: &Harness<'_, DriftApp>, id: BlockId) -> LinkState {
    let app = h.state();
    let link = app.drawing.editor.doc.block(id).unwrap().link.clone();
    app.drawing.links.state(id, &link.unwrap())
}

fn said(h: &Harness<'_, DriftApp>) -> (String, bool) {
    let s = h.state().status.as_ref().unwrap();
    (s.text.clone(), s.error)
}

#[test]
fn a_linked_block_follows_its_file() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link");
    let file = write(dir.join("plan.drift"), &plan(600.0, 400.0));
    let id = link(&mut h, &file);
    assert_eq!(copies(&h), [(600, 400)]);
    let linked = h.state().drawing.editor.linked_blocks();
    assert_eq!(linked.len(), 1);
    assert_eq!(PathBuf::from(&linked[0].link.path), file);
    assert_eq!((linked[0].name.as_str(), linked[0].copies), ("plan", 1));
    assert_eq!(state(&h, id), LinkState::UpToDate);
    let steps = h.state().drawing.editor.history.recorded();

    // Looked at as it is, nothing happens.
    h.state_mut().look_at_links_now(None);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps);

    // Saved again, deeper: the copy is, where it was, in one step that can be undone.
    save_again(&file, &plan(600.0, 500.0), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(600, 500)]);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps + 1);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    let (text, error) = said(&h);
    assert!(text.contains("plan.drift") && !error, "{text}");

    // Undone, it stays undone: the file isn't put back by itself, and the list says it has
    // another version.
    h.state_mut().drawing.editor.undo();
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(600, 400)]);
    assert_eq!(state(&h, id), LinkState::Changed);

    // Update in Linked files… brings it in.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkedFiles);
    h.run();
    assert!(h.query_by_label("Pick copies").is_some());
    save_png("drift_ui_linked_files.png", &mut h);
    h.get_by_label("Update").click();
    h.run_steps(3);
    assert_eq!(copies(&h), [(600, 500)]);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_linked_files, "Esc closes it");
    let _ = std::fs::remove_dir_all(dir);
}

/// The look that runs by itself, off the interface's thread.
#[test]
fn linked_files_are_looked_at_in_the_background() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-tick");
    let file = write(dir.join("plan.drift"), &plan(600.0, 400.0));
    link(&mut h, &file);
    save_again(&file, &plan(700.0, 400.0), 60);
    let wait = h.state_mut().links_tick(100.0);
    assert!(wait.is_some());
    // (However long the thread takes on a busy machine.)
    for _ in 0..60_000 {
        if copies(&h) == [(700, 400)] {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        h.state_mut().links_tick(100.5);
    }
    assert_eq!(copies(&h), [(700, 400)]);
    // Not due again until two seconds on.
    assert!(!h.state().drawing.links.busy());
    h.state_mut().links_tick(101.0);
    assert!(!h.state().drawing.links.busy());
    h.state_mut().links_tick(102.5);
    assert!(h.state().drawing.links.busy());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_linked_file_that_is_gone_is_relinked() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-missing");
    let file = write(dir.join("plan.drift"), &plan(600.0, 400.0));
    let id = link(&mut h, &file);

    std::fs::rename(&file, dir.join("site.drift")).unwrap();
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(state(&h, id), LinkState::Missing);
    assert_eq!(copies(&h), [(600, 400)], "as it was last read");
    let (text, error) = said(&h);
    assert!(text.contains("plan.drift") && error, "{text}");

    // Relink… to where it is now, saved again since.
    let moved = dir.join("site.drift");
    save_again(&moved, &plan(650.0, 400.0), 60);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkedFiles);
    h.run();
    h.get_by_label("Relink…").click();
    h.run();
    assert!(matches!(h.state().picking, Some(Picking::Relink { .. })));
    h.state().files.open_path(&moved);
    h.run_steps(3);
    assert_eq!(copies(&h), [(650, 400)]);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    let doc = &h.state().drawing.editor.doc;
    let link = doc.block(id).unwrap().link.clone().unwrap();
    assert_eq!(PathBuf::from(&link.path), moved);
    assert_eq!(doc.block(id).unwrap().name, "plan", "the block it was");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_update_that_loses_something_asks_first() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-loses");
    let file = write(dir.join("trestle.drift"), &trestle_file(BlockFormat::Drift));
    let id = link(&mut h, &file);
    assert!(
        h.state()
            .drawing
            .editor
            .doc
            .block(id)
            .unwrap()
            .is_parametric()
    );

    // A plain drawing in its place: the relations and the type would go.
    save_again(&file, &plan(500.0, 300.0), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(600, 400)], "not by itself");
    assert_eq!(state(&h, id), LinkState::Changed);
    let (text, error) = said(&h);
    assert!(text.contains("Linked files") && error, "{text}");

    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkedFiles);
    h.run();
    h.get_by_label("Update").click();
    h.run_steps(3);
    assert!(h.query_by_label("Updating loses:").is_some());
    assert_eq!(copies(&h), [(600, 400)]);
    save_png("drift_ui_linked_files_loses.png", &mut h);
    h.get_by_label("Update anyway").click();
    h.run_steps(3);
    assert_eq!(copies(&h), [(500, 300)]);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unlinked_block_is_the_drawings_own() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-unlink");
    let file = write(dir.join("plan.drift"), &plan(600.0, 400.0));
    let id = link(&mut h, &file);
    let copy = h.state().drawing.editor.doc.instances().next().unwrap().0;

    // It is changed in its file, not here.
    h.state_mut().drawing.editor.edit_block(copy);
    assert!(h.state().drawing.editor.block_edit.is_none());

    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkedFiles);
    h.run();
    h.get_by_label("Unlink").click();
    h.run_steps(3);
    assert!(h.state().drawing.editor.linked_blocks().is_empty());
    assert!(
        h.query_by_label("Pick copies").is_none(),
        "the list is empty"
    );
    assert_eq!(copies(&h), [(600, 400)]);
    // One step back, it follows the file again.
    h.state_mut().drawing.editor.undo();
    assert_eq!(h.state().drawing.editor.linked_blocks()[0].id, id);
    h.state_mut().drawing.editor.redo();
    assert!(h.state().drawing.editor.linked_blocks().is_empty());
    // The file no longer matters.
    save_again(&file, &plan(900.0, 900.0), 60);
    h.state_mut().look_at_links_now(None);
    assert_eq!(copies(&h), [(600, 400)]);
    h.state_mut().drawing.editor.edit_block(copy);
    assert!(h.state().drawing.editor.block_edit.is_some());
    h.state_mut().drawing.editor.finish_block_edit();
    let _ = std::fs::remove_dir_all(dir);
}

/// A project moved whole keeps to its own files: a link is said from the drawing's folder.
#[test]
fn a_drawing_moved_with_its_linked_file_finds_it() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-move");
    let old = dir.join("old");
    let file = write(old.join("blocks").join("plan.drift"), &plan(600.0, 400.0));
    link(&mut h, &file);

    // Saved beside it, the file is said from the drawing's folder.
    let host = old.join("house.drift");
    h.state_mut().drawing.file.path = Some(host.clone());
    h.state_mut().drawing.file.name = "house.drift".into();
    h.state_mut().save();
    h.run_steps(5);
    let text = std::fs::read_to_string(&host).unwrap();
    let (saved, _) = drift_io::load(&text).unwrap();
    let link_of = |doc: &drift_core::Document| {
        let mut blocks = doc.blocks();
        blocks.find_map(|(_, b)| b.link.clone()).unwrap()
    };
    assert_eq!(link_of(&saved).relative, "blocks/plan.drift");
    assert!(!h.state().is_dirty(), "saving is all it took");

    // Saved as another file in another folder, the link is said from there: the file is
    // written once more, by itself.
    let elsewhere = old.join("issued").join("rev-b").join("house.drift");
    std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
    h.state_mut().save_as();
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "house.drift".into(),
        path: Some(elsewhere.clone()),
    });
    h.run_steps(5);
    let text = std::fs::read_to_string(&elsewhere).unwrap();
    let (saved, _) = drift_io::load(&text).unwrap();
    assert_eq!(link_of(&saved).relative, "../../blocks/plan.drift");
    assert!(!h.state().is_dirty());
    // (The first drawing's file is as it was.)
    let (first, _) = drift_io::load(&std::fs::read_to_string(&host).unwrap()).unwrap();
    assert_eq!(link_of(&first).relative, "blocks/plan.drift");

    // The folder renamed, and the file saved again there.
    let new = dir.join("new");
    std::fs::rename(&old, &new).unwrap();
    save_again(
        &new.join("blocks").join("plan.drift"),
        &plan(800.0, 400.0),
        60,
    );
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::New);
    h.run();
    h.state().files.open_path(&new.join("house.drift"));
    for _ in 0..20 {
        if !copies(&h).is_empty() {
            break;
        }
        h.run_steps(2);
    }
    assert_eq!(copies(&h), [(600, 400)], "as the drawing has it");
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(800, 400)]);
    let found = h.state().drawing.editor.linked_blocks()[0].id;
    let found = h.state().drawing.links.found(found).unwrap().to_owned();
    assert_eq!(found, new.join("blocks").join("plan.drift"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drawing_cannot_follow_itself_or_what_follows_it() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-loop");
    let part = write(dir.join("part.drift"), &plan(600.0, 400.0));
    link(&mut h, &part);
    let host = dir.join("house.drift");
    h.state_mut().drawing.file.path = Some(host.clone());
    h.state_mut().drawing.file.name = "house.drift".into();
    h.state_mut().save();
    h.run_steps(5);
    assert!(host.exists());

    let ctx = h.ctx.clone();
    let before = copies(&h);
    // Itself.
    h.state_mut().run_command(&ctx, Command::LinkFile);
    h.state().files.open_path(&host);
    h.run_steps(3);
    let (text, error) = said(&h);
    assert!(text.contains("can't follow itself") && error, "{text}");

    // A drawing that follows it: the part, once it links the house.
    let part_doc = {
        let (mut doc, _) = drift_io::load(&String::from_utf8(plan(600.0, 400.0)).unwrap()).unwrap();
        doc.begin();
        doc.add_block(drift_core::Block {
            name: "house".into(),
            link: Some(drift_core::BlockLink {
                path: host.to_string_lossy().into_owned(),
                ..Default::default()
            }),
            ..Default::default()
        });
        let _ = doc.commit("Link");
        doc
    };
    save_again(
        &part,
        drift_io::save(&part_doc, &Default::default()).as_bytes(),
        60,
    );
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), before, "not drawn from what is drawn from it");
    let (text, error) = said(&h);
    assert!(error, "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A link through another drawing: the house follows the plan, which follows the grid. The
/// grid saved again shows in the house, without the plan being opened and saved between.
#[test]
fn a_link_is_followed_through_the_drawing_between() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-through");
    let grid = write(dir.join("grid.drift"), &plan(600.0, 400.0));
    // The plan: a line of its own, and the grid linked in.
    let plan_path = dir.join("plan.drift");
    {
        let Some(mut p) = harness() else { return };
        link(&mut p, &grid);
        p.state_mut().drawing.file.path = Some(plan_path.clone());
        p.state_mut().drawing.file.name = "plan.drift".into();
        p.state_mut().save();
        p.run_steps(5);
    }
    assert!(plan_path.exists());
    let id = link(&mut h, &plan_path);
    assert_eq!(copies(&h), [(600, 400)]);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    h.state_mut().look_at_links_now(None);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    let steps = h.state().drawing.editor.history.recorded();

    // The grid is saved again; the plan's own file is as it was.
    let was = std::fs::read(&plan_path).unwrap();
    save_again(&grid, &plan(900.0, 400.0), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(900, 400)]);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps + 1);
    assert_eq!(state(&h, id), LinkState::UpToDate);
    assert_eq!(std::fs::read(&plan_path).unwrap(), was);
    // Looked at again, nothing more happens.
    h.state_mut().look_at_links_now(None);
    assert_eq!(h.state().drawing.editor.history.recorded(), steps + 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// A drawing with text, as a `.drift` file's text.
fn labelled_plan(label: &str) -> Vec<u8> {
    let (mut doc, _) = drift_io::load(&String::from_utf8(plan(600.0, 400.0)).unwrap()).unwrap();
    doc.begin();
    doc.add_text(drift_core::SketchText::new(
        label,
        DVec2::new(100.0, 150.0),
        60.0,
    ));
    let _ = doc.commit("Label");
    drift_io::save(&doc, &Default::default()).into_bytes()
}

/// A linked drawing's text is the block's: drawn with its copies, printed, exported, and
/// changed when the file's is.
#[test]
fn a_linked_drawing_shows_its_text() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-text");
    let file = write(dir.join("plan.drift"), &labelled_plan("Kitchen"));
    let id = link(&mut h, &file);
    let texts = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let doc = &h.state().drawing.editor.doc;
        let block = doc.block(id).unwrap();
        block.texts.iter().map(|t| t.text.clone()).collect()
    };
    assert_eq!(texts(&h), ["Kitchen"]);
    assert_eq!(h.state().drawing.editor.doc.texts().count(), 0);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::ZoomToFit);
    h.run();
    save_png("drift_ui_linked_text.png", &mut h);

    // On the page that is printed, and in a CAD file (in its block there, once).
    let painter = h.ctx.debug_painter();
    let app = h.state_mut();
    let (ed, patterns) = (&mut app.drawing.editor, &app.hatch_patterns);
    let page = crate::output::model_drawing(ed, patterns, &painter);
    let page = page.exploded();
    let lines = page.items.iter().filter(
        |it| matches!(&it.prim, drift_draft::page::Prim::Text { text, .. } if text == "Kitchen"),
    );
    assert_eq!(lines.count(), 1, "on the page, once");
    let app = h.state_mut();
    let (ed, patterns) = (&mut app.drawing.editor, &app.hatch_patterns);
    let dxf = crate::output::cad_file(ed, patterns, &painter, crate::output::CadFormat::DxfR12);
    let dxf = String::from_utf8_lossy(&dxf.unwrap()).into_owned();
    assert_eq!(dxf.matches("Kitchen").count(), 1, "{dxf}");

    // The file's text changed: the block's is.
    save_again(&file, &labelled_plan("Pantry"), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(texts(&h), ["Pantry"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A plan of two layers, as a `.drift` file's text: a 600 × 400 outline on "Walls" and a
/// 100 × 100 square far to the right on "Furniture".
fn layered_plan() -> Vec<u8> {
    let mut s = Session::new();
    let script = "layer Walls\nlayer Furniture\n\
        line a from 0,0 to 600,0 on Walls\nline b from 600,0 to 600,400 on Walls\n\
        line c from 600,400 to 0,400 on Walls\nline d from 0,400 to 0,0 on Walls\n\
        line e from 2000,0 to 2100,0 on Furniture\nline f from 2100,0 to 2100,100 on Furniture\n\
        line g from 2100,100 to 2000,100 on Furniture\nline h from 2000,100 to 2000,0 on Furniture";
    let out = s.call("run_script", &serde_json::json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    drift_io::save(&s.editor.doc, &Default::default()).into_bytes()
}

/// Linked files… shows a linked drawing's layers, each to tick off.
#[test]
fn a_linked_files_layers_are_ticked_in_the_window() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-layers");
    let file = write(dir.join("plan.drift"), &layered_plan());
    link(&mut h, &file);
    assert_eq!(copies(&h), [(2100, 400)]);
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::LinkedFiles);
    h.run();
    let names: Vec<String> = {
        let doc = &h.state().drawing.editor.doc;
        let mut blocks = doc.blocks();
        let (_, block) = blocks.next().unwrap();
        block.layers.iter().map(|l| l.name.clone()).collect()
    };
    assert_eq!(names, ["Walls", "Furniture"]);
    save_png("drift_ui_linked_layers.png", &mut h);
    assert!(h.query_by_label("Walls").is_some());
    h.get_by_label("Furniture").click();
    h.run_steps(3);
    assert_eq!(copies(&h), [(600, 400)]);
    h.state_mut().drawing.editor.undo();
    assert_eq!(copies(&h), [(2100, 400)]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A linked drawing's dimensions come with it, as the lines and text they are drawn with,
/// on a layer of their own to show or hide.
#[test]
fn a_linked_drawing_shows_its_dimensions() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-dims");
    let dimensioned = |w: f64| {
        let mut s = Session::new();
        let script = format!(
            "line a from 0,0 to {w},0\nline b from {w},0 to {w},400\n\\
             line c from {w},400 to 0,400\nline d from 0,400 to 0,0\ndim a = {w}"
        );
        let out = s.call("run_script", &serde_json::json!({ "script": script }));
        assert!(!out.is_error, "{}", out.json);
        drift_io::save(&s.editor.doc, &Default::default()).into_bytes()
    };
    let file = write(dir.join("plan.drift"), &dimensioned(600.0));
    let id = link(&mut h, &file);
    let said = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let doc = &h.state().drawing.editor.doc;
        let copy = doc.instances().next().unwrap().0;
        doc.instance_texts(copy)
            .into_iter()
            .map(|t| t.text)
            .collect()
    };
    let block = h.state().drawing.editor.doc.block(id).unwrap().clone();
    let names: Vec<&str> = block.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Drawing", "Dimensions and notes"]);
    assert!(
        block.items.len() > 4,
        "its lines too: {}",
        block.items.len()
    );
    assert!(said(&h).iter().any(|t| t.contains("600")), "{:?}", said(&h));
    assert_eq!(
        h.state().drawing.editor.doc.constraint_count(),
        0,
        "not this drawing's"
    );
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::ZoomToFit);
    h.run();
    save_png("drift_ui_linked_dimensions.png", &mut h);

    // The file's dimension changed: so is what is shown here.
    save_again(&file, &dimensioned(750.0), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert!(said(&h).iter().any(|t| t.contains("750")), "{:?}", said(&h));

    // Hidden as a layer, they are gone and the drawing stays.
    let ed = &mut h.state_mut().drawing.editor;
    assert!(ed.show_block_layer(id, "Dimensions and notes", false));
    assert!(said(&h).is_empty());
    assert_eq!(copies(&h), [(750, 400)]);
    let _ = std::fs::remove_dir_all(dir);
}

/// An imported DXF's external reference is linked where the drawing places it, when its
/// file is found from the drawing's folder.
#[test]
fn an_imported_drawings_xref_is_linked() {
    let Some(mut h) = harness() else { return };
    let dir = folder("link-xref");
    let site = write(dir.join("survey").join("site.drift"), &plan(600.0, 400.0));
    // A drawing in mm with a line of its own, and the site referenced from its folder,
    // placed at 1000,500 and turned a quarter.
    let host = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
        0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nSITE\n70\n4\n10\n0\n20\n0\n1\nsurvey\\site.drift\n0\nENDBLK\n0\nENDSEC\n\
        0\nSECTION\n2\nENTITIES\n\
        0\nINSERT\n8\n0\n2\nSITE\n10\n1000\n20\n500\n50\n90\n\
        0\nLINE\n8\n0\n10\n0\n20\n0\n11\n250\n21\n0\n\
        0\nENDSEC\n0\nEOF\n";
    let path = write(dir.join("house.dxf"), host.as_bytes());
    h.state_mut().import_path = Some(path);
    h.state_mut()
        .import_now("house.dxf", host.as_bytes().to_vec(), 0.0);
    h.run();
    let ed = &h.state().drawing.editor;
    let linked = ed.linked_blocks();
    assert_eq!(
        linked.len(),
        1,
        "{:?}",
        h.state().status.as_ref().map(|s| &s.text)
    );
    assert_eq!(PathBuf::from(&linked[0].link.path), site);
    let (_, copy) = ed.doc.instances().next().unwrap();
    assert_eq!(
        (copy.at, copy.angle, copy.scale),
        (DVec2::new(1000.0, 500.0), 90.0, 1.0)
    );
    assert_eq!(copies(&h), [(400, 600)], "turned a quarter");
    assert_eq!(state(&h, linked[0].id), LinkState::UpToDate);

    // It follows its file like any link.
    save_again(&site, &plan(600.0, 900.0), 60);
    h.state_mut().look_at_links_now(None);
    h.run();
    assert_eq!(copies(&h), [(900, 600)]);
    let _ = std::fs::remove_dir_all(dir);
}
