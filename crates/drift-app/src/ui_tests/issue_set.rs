//! Exporting a set of sheets: which, a file for each, and what they are called.

use drift_core::{Sheet, SheetId};

use super::*;
use crate::app::issue_set::{FILE_NAMES, FileSet, file_names};
use crate::app::sheets_ui::Output;

/// The app with a sheet for each of `sheets`: (number, name).
pub(super) fn with_sheets(
    sheets: &[(&str, &str)],
) -> Option<(Harness<'static, DriftApp>, Vec<SheetId>)> {
    let mut h = harness()?;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let add = |(number, name): &(&str, &str)| {
        let mut s = Sheet::new(*name);
        s.fields.number = (*number).into();
        ed.doc.add_sheet(s)
    };
    let ids = sheets.iter().map(add).collect();
    ed.commit("Sheets");
    h.run();
    Some((h, ids))
}

fn painter(h: &Harness<'_, DriftApp>) -> egui::Painter {
    h.ctx.layer_painter(egui::LayerId::background())
}

/// A folder of this test's own, empty.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files_in(dir: &std::path::Path) -> Vec<String> {
    let there = std::fs::read_dir(dir).unwrap();
    let mut names: Vec<String> = there
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn said(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

/// Click the dialog's tick for a sheet (its tab says the same).
fn tick(h: &mut Harness<'_, DriftApp>, sheet: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, sheet)
        .click();
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn left_out(h: &Harness<'_, DriftApp>) -> Vec<bool> {
    let doc = &h.state().drawing.editor.doc;
    doc.sheets().map(|(_, s)| !s.exported).collect()
}

pub(super) const THREE: [(&str, &str); 3] = [
    ("A-101", "Ground floor"),
    ("A-102", "First floor"),
    ("A-201", "Sections"),
];

#[test]
fn one_file_per_sheet_writes_files_named_by_the_pattern() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let dir = folder("one-each");
    let p = painter(&h);
    // All but the second, by the dialog.
    h.state_mut().export_pdf(&p);
    h.run();
    tick(&mut h, "A-102  First floor");
    h.run();
    h.get_by_label("One per sheet").click();
    h.run();
    h.run();
    assert!(
        h.query_by_label("A-101 Ground floor.pdf").is_some(),
        "the first one's name"
    );
    save_png("drift_ui_export_set.png", &mut h);
    let steps = depth(&h);
    h.state_mut().drawing.output_names = "{number}_{name}".into();
    h.get_by_label("Export…").click();
    h.run();
    // What was chosen is the drawing's, in one step.
    assert_eq!(left_out(&h), [false, true, false]);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.project().file_names, "{number}_{name}");
    assert_eq!(depth(&h), steps + 1);
    let app = h.state_mut();
    assert!(app.picking_folder.take().is_some(), "a folder is asked for");
    app.put_file_set(dir.clone(), 0.0);
    h.run();
    let want = ["A-101_Ground floor.pdf", "A-201_Sections.pdf"];
    assert_eq!(files_in(&dir), want);
    assert!(said(&h).starts_with("Exported 2 files to "), "{}", said(&h));
    let pdf = std::fs::read(dir.join(want[1])).unwrap();
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert_eq!(text.matches("/Type /Page ").count(), 1);
    assert!(text.contains("/Title (A-201  Sections)"));
    // The same again as SVG, beside them.
    let app = h.state_mut();
    let files = app.sheet_files(&p, &[ids[0], ids[2]], Output::Svg);
    app.file_set = Some(FileSet {
        files,
        folder: None,
    });
    app.put_file_set(dir.clone(), 0.0);
    h.run();
    assert_eq!(files_in(&dir).len(), 4);
    assert!(files_in(&dir).contains(&"A-101_Ground floor.svg".to_owned()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn files_already_there_are_asked_about_before_any_is_written() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let dir = folder("replace");
    let there = dir.join("A-102 First floor.pdf");
    std::fs::write(&there, "mine").unwrap();
    let p = painter(&h);
    let ask = |h: &mut Harness<'_, DriftApp>| {
        let app = h.state_mut();
        let files = app.sheet_files(&p, &ids, Output::Pdf);
        app.file_set = Some(FileSet {
            files,
            folder: None,
        });
        app.put_file_set(dir.clone(), 0.0);
        h.run();
        h.run();
    };
    ask(&mut h);
    assert!(h.query_by_label("Replace A-102 First floor.pdf?").is_some());
    assert_eq!(files_in(&dir).len(), 1, "nothing is written yet");
    h.get_by_label("Cancel").click();
    h.run();
    h.run();
    assert_eq!(h.state().file_set, None);
    assert_eq!(std::fs::read(&there).unwrap(), b"mine");
    ask(&mut h);
    h.get_by_label("Replace").click();
    h.run();
    assert_eq!(files_in(&dir).len(), 3);
    assert!(std::fs::read(&there).unwrap().starts_with(b"%PDF"));
    // One that can't be written (something else is in its place) doesn't stop the rest.
    std::fs::remove_file(&there).unwrap();
    std::fs::create_dir(&there).unwrap();
    std::fs::write(there.join("inside"), "x").unwrap();
    std::fs::remove_file(dir.join("A-201 Sections.pdf")).unwrap();
    ask(&mut h);
    h.get_by_label("Replace 2 files?");
    h.get_by_label("Replace").click();
    h.run();
    let status = said(&h);
    assert!(
        status.starts_with("Exported 2 of 3 files: A-102 First floor.pdf"),
        "{status}"
    );
    assert!(files_in(&dir).contains(&"A-201 Sections.pdf".to_owned()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn files_have_names_a_folder_can_hold_and_no_two_alike() {
    let sheets = [
        ("", "Plan"),
        ("", "plan"),
        ("", "Plan (2)"),
        ("A/1", "Sec: \"B\"?"),
        ("", "  "),
        ("", "CON"),
        ("", "Ends in dots..."),
    ];
    let Some((h, ids)) = with_sheets(&sheets) else {
        return;
    };
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(
        file_names(doc, "", &ids),
        [
            "Plan",
            "plan (2)",
            "Plan (2) (2)",
            "A_1 Sec_ inBin_",
            "Sheet 5",
            "_CON",
            "Ends in dots",
        ]
    );
    assert_eq!(file_names(doc, "", &ids), file_names(doc, FILE_NAMES, &ids));
    // A pattern that says the same of each, one with a field there isn't, a very long one.
    assert_eq!(
        file_names(doc, "Set", &ids[..3]),
        ["Set", "Set (2)", "Set (3)"]
    );
    assert_eq!(file_names(doc, "{number|none}", &ids[..1]), ["none"]);
    assert_eq!(
        file_names(doc, "{number}. ", &ids[..2]),
        ["Sheet 1", "Sheet 2"]
    );
    let long = file_names(doc, &"平".repeat(400), &ids[..2]);
    assert!(long.iter().all(|n| n.len() <= 200) && long[0] != long[1]);
}

#[test]
fn the_choice_of_sheets_is_the_drawings_and_print_leaves_it() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let mut s = h.state().drawing.editor.doc.sheet(ids[0]).unwrap().clone();
    s.exported = false;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_sheet(ids[0], s);
    ed.commit("Left out");
    let steps = depth(&h);
    // The dialog starts with it left out, whatever was ticked before.
    h.state_mut().drawing.pdf_left_out = ids.iter().copied().collect();
    h.state_mut().open_output_dialog(Output::Print);
    h.run();
    assert_eq!(h.state().chosen_sheets(), ids[1..]);
    // Printed with others ticked: nothing is kept.
    tick(&mut h, "A-102  First floor");
    h.run();
    h.state_mut().drawing.output_dialog = None;
    assert_eq!((left_out(&h), depth(&h)), (vec![true, false, false], steps));
    // This sheet is for once; All, and a tick, are kept.
    h.state_mut().open_output_dialog(Output::Pdf);
    h.state_mut().show_sheet(Some(ids[1]));
    h.run();
    h.run();
    h.get_by_label("This sheet").click();
    h.run();
    assert_eq!(h.state().chosen_sheets(), ids[1..2]);
    h.state_mut().keep_output_choice();
    assert_eq!((left_out(&h), depth(&h)), (vec![true, false, false], steps));
    h.get_by_label("All").click();
    h.run();
    h.state_mut().keep_output_choice();
    assert_eq!((left_out(&h), depth(&h)), (vec![false; 3], steps + 1));
    h.state_mut().keep_output_choice();
    assert_eq!(depth(&h), steps + 1, "nothing changed");
    // Undone with the dialog open, its ticks follow; and Cancel keeps nothing.
    h.state_mut().step_history(true);
    h.run();
    assert_eq!(h.state().chosen_sheets(), ids[1..]);
    tick(&mut h, "A-102  First floor");
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(left_out(&h), [true, false, false]);
}

/// The DWG / DXF dialog's sheets are the same choice, for the formats that have layouts.
#[cfg(feature = "dwg")]
#[test]
fn dwg_export_lists_the_sheets_and_keeps_the_ticks_in_one_undo_step() {
    use crate::output::CadFormat;
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let p = painter(&h);
    let list = |h: &Harness<'_, DriftApp>| {
        let role = egui::accesskit::Role::CheckBox;
        h.query_all_by_role_and_label(role, "A-102  First floor")
            .count()
    };
    h.state_mut().export_dxf();
    h.run();
    h.run();
    h.get_by_label("The model at full size, and the sheets as layouts.");
    assert_eq!(list(&h), 1);
    // R12 has none: no list, nothing to choose, no step.
    let steps = depth(&h);
    h.get_by_label(CadFormat::DxfR12.label()).click();
    h.run();
    h.run();
    assert_eq!(list(&h), 0);
    let tick_of = |h: &Harness<'_, DriftApp>| {
        let role = egui::accesskit::Role::CheckBox;
        let n = h.get_by_role_and_label(role, "Sheets as layouts");
        egui_kittest::kittest::NodeT::accesskit_node(&n).is_disabled()
    };
    assert!(tick_of(&h));
    h.state_mut().drawing.pdf_left_out = ids.iter().copied().collect();
    h.run();
    assert!(h.state_mut().sheets_for_cad().is_empty());
    assert_eq!((left_out(&h), depth(&h)), (vec![false; 3], steps));
    // A DXF of two of them.
    h.state_mut().cad_format = CadFormat::Dxf;
    h.state_mut().export_dxf();
    h.run();
    h.run();
    save_png("drift_ui_export_layouts.png", &mut h);
    tick(&mut h, "A-102  First floor");
    h.run();
    let chosen = h.state_mut().sheets_for_cad();
    assert_eq!(chosen, [ids[0], ids[2]]);
    assert_eq!(
        (left_out(&h), depth(&h)),
        (vec![false, true, false], steps + 1)
    );
    let made = h.state_mut().cad_bytes_with(&p, CadFormat::Dxf, &chosen);
    let text = String::from_utf8(made.unwrap().0).unwrap();
    let back = drift_io::dxf::read(&text, 1.0).unwrap();
    let read: Vec<&str> = back.layouts.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(read, ["A-101 Ground floor", "A-201 Sections"]);
    // Undone with the dialog open, its ticks follow.
    h.state_mut().export_dxf();
    h.run();
    h.state_mut().step_history(true);
    h.run();
    assert_eq!(h.state().chosen_sheets(), ids);
    // None ticked: nothing to export; without the tick, the model alone.
    h.state_mut().drawing.pdf_left_out = ids.iter().copied().collect();
    h.run();
    h.run();
    let node = h.get_by_label("Export…");
    assert!(egui_kittest::kittest::NodeT::accesskit_node(&node).is_disabled());
    h.get_by_label("Sheets as layouts").click();
    h.run();
    h.run();
    h.get_by_label("The model at full size, in the drawing's units, with its layers.");
    let node = h.get_by_label("Export…");
    assert!(!egui_kittest::kittest::NodeT::accesskit_node(&node).is_disabled());
}

/// A sheet exported from its own menu is called as the set's are, and keeps its number in the
/// set; a drawing without sheets makes a PDF that names none.
#[test]
fn a_sheet_by_itself_and_a_drawing_without_sheets() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let p = painter(&h);
    let (name, svg) = h
        .state_mut()
        .sheet_files(&p, &ids[1..2], Output::Svg)
        .remove(0);
    assert_eq!(name, "A-102 First floor.svg");
    let svg = String::from_utf8(svg).unwrap();
    assert!(svg.contains("First floor") && !svg.contains("Ground floor"));
    let pdf = h.state_mut().pdf_bytes(&p);
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert_eq!(
        text.matches("/Parent").count(),
        3 + 3,
        "pages and bookmarks"
    );
    let mut h = harness().unwrap();
    let p = painter(&h);
    let pdf = h.state_mut().pdf_bytes(&p);
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert!(!text.contains("/PageLabels") && !text.contains("/Outlines"));
}

/// One sheet ticked, with a file for each, is called as the dialog says; and two names that
/// are one file to the disk are two files all the same.
#[cfg(unix)]
#[test]
fn no_sheet_is_written_over_another() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let dir = folder("one-file");
    let p = painter(&h);
    let app = h.state_mut();
    let files = app.sheet_files(&p, &ids[..2], Output::Pdf);
    // (As on a disk to which the second's name is the first's: here, a link to it.)
    let link = dir.join(&files[1].0);
    std::os::unix::fs::symlink(dir.join(&files[0].0), &link).unwrap();
    app.file_set = Some(FileSet {
        files,
        folder: None,
    });
    app.put_file_set(dir.clone(), 0.0);
    h.run();
    let names = files_in(&dir);
    assert!(
        names.contains(&"A-102 First floor (2).pdf".to_owned()),
        "{names:?}"
    );
    let text = |name: &str| {
        let pdf = std::fs::read(dir.join(name)).unwrap();
        String::from_utf8_lossy(&pdf).into_owned()
    };
    assert!(text("A-101 Ground floor.pdf").contains("/Title (A-101  Ground floor)"));
    assert!(text("A-102 First floor (2).pdf").contains("/Title (A-102  First floor)"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What is set or undone beside the open dialog shows in it, and isn't put back by Export.
#[test]
fn the_open_dialog_follows_the_drawing() {
    let Some((mut h, ids)) = with_sheets(&THREE) else {
        return;
    };
    let app = h.state_mut();
    app.open_output_dialog(Output::Svg);
    app.drawing.output_names = "{number}".into();
    app.keep_output_choice();
    // In exports unticked in the sheet's setup.
    app.open_output_dialog(Output::Svg);
    let mut s = app.drawing.editor.doc.sheet(ids[1]).unwrap().clone();
    s.exported = false;
    app.update_sheet(ids[1], s, None, false);
    assert_eq!(app.chosen_sheets(), [ids[0], ids[2]]);
    app.keep_output_choice();
    h.run();
    assert_eq!(left_out(&h), [false, true, false]);
    // Both steps undone: the ticks and the pattern go back, and stay back.
    let steps = depth(&h);
    let app = h.state_mut();
    app.step_history(true);
    app.step_history(true);
    assert_eq!(app.drawing.output_names, FILE_NAMES);
    assert_eq!(app.chosen_sheets(), ids);
    app.keep_output_choice();
    assert_eq!(app.drawing.editor.doc.project().file_names, "");
    assert_eq!(depth(&h), steps - 2);
}

/// A sheet without a number or a name has its place for a bookmark.
#[test]
fn a_blank_sheet_has_a_bookmark_that_says_which() {
    let Some((mut h, _)) = with_sheets(&[("", "Plan"), ("", " ")]) else {
        return;
    };
    let p = painter(&h);
    let pdf = h.state_mut().pdf_bytes(&p);
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert!(text.contains("/Title (Plan)") && text.contains("/Title (Sheet 2)"));
}
