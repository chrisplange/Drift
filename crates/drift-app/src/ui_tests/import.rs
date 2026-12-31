//! One way in for drawings: File → Open…, File → Import…, the Underlays section's Import…,
//! Insert block from file…, Link a file…, and files dropped on the window or passed on the
//! command line, all through the same import dialog. Only synthetic files.

use super::*;
use crate::app::import_ui::{ImportAs, PendingImport};

/// A DXF drawing in millimetres: one line from the origin, `length` long along x.
pub(super) fn line_dxf(length: f64) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n{length}\n21\n0\n\
         0\nENDSEC\n0\nEOF\n"
    )
}

/// An SVG page 100 × 100 mm with a 50 mm line across it.
pub(super) const LINE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm"
 viewBox="0 0 100 100"><path d="M10 50 L60 50" stroke="black" fill="none"/></svg>"#;

/// A one-page PDF (200 × 200 pt) with a 2 × 2 RGB picture over its lower half and a line.
pub(super) fn pdf_with_picture() -> Vec<u8> {
    let content = b"q 200 0 0 100 0 0 cm /Im Do Q 1 w 10 150 m 190 150 l S";
    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] \
          /Resources << /XObject << /Im 5 0 R >> >> /Contents 4 0 R >>"
            .to_vec(),
        [
            format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(),
            content,
            b"\nendstream",
        ]
        .concat(),
        [
            &b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB \
               /BitsPerComponent 8 /Length 12 >>\nstream\n"[..],
            &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255],
            b"\nendstream",
        ]
        .concat(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for o in offsets {
        pdf.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

/// Write `contents` to a file of its own for this test, and return its path.
pub(super) fn temp_file(test: &str, name: &str, contents: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-ui-import-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

/// A file dropped on the window, as the system hands it over.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl eframe::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drop a file on the window.
pub(super) fn drop_file(h: &mut Harness<'_, DriftApp>, path: &std::path::Path) {
    drop_files(h, &[path]);
}

/// Drop several files on the window at once.
pub(super) fn drop_files(h: &mut Harness<'_, DriftApp>, paths: &[&std::path::Path]) {
    for path in paths {
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(path.to_path_buf())));
    }
    h.run();
    h.run();
}

/// The import dialog that is up.
#[track_caller]
pub(super) fn asked<'a>(h: &'a Harness<'_, DriftApp>) -> &'a PendingImport {
    let pending = h.state().pending_import.as_ref();
    pending.expect("the import dialog")
}

/// Click what the import dialog brings the file in as. (The tab bar has a New drawing too.)
fn pick_as(h: &Harness<'_, DriftApp>, label: &str) {
    let row = h.get_by_role_and_label(egui::accesskit::Role::RadioButton, label);
    row.click();
}

/// The lengths of the drawing's lines.
pub(super) fn lines(app: &DriftApp) -> Vec<f64> {
    let doc = &app.drawing.editor.doc;
    doc.iter()
        .filter_map(|(id, _)| match doc.shape(id) {
            Some(drift_core::Shape::Line { a, b }) => Some((b - a).length()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_dropped_drawing_asks_how_it_comes_in() {
    let Some(mut h) = harness() else { return };
    let path = temp_file("ask", "wall.dxf", line_dxf(100.0).as_bytes());
    drop_file(&mut h, &path);
    // One dialog, at once: nothing is drawn yet, so it starts on a new drawing.
    assert!(h.state().dropped.is_none(), "nothing is asked before it");
    assert_eq!(asked(&h).mode, ImportAs::NewDrawing);
    save_png("drift_ui_drop_drawing.png", &mut h);
    // Cancel leaves everything as it was.
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().dropped.is_none());
    assert!(h.state().pending_import.is_none());
    assert!(lines(h.state()).is_empty());

    // Into this drawing, as geometry.
    drop_file(&mut h, &path);
    h.get_by_label("Editable geometry").click();
    h.run();
    assert_eq!(asked(&h).mode, ImportAs::Geometry);
    // DWG and DXF get the same scale controls as artwork.
    h.get_by_label("Drawn at");
    h.get_by_label("Then calibrate: pick two points on it and type their real distance");
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert!(h.state().pending_import.is_none());
    let got = lines(h.state());
    assert_eq!(got.len(), 1);
    assert!((got[0] - 100.0).abs() < 1e-6, "{got:?}");

    // An underlay to trace. (Something is drawn now: it starts on this drawing.)
    drop_file(&mut h, &path);
    assert_eq!(asked(&h).mode, ImportAs::Geometry);
    h.get_by_label("Underlay to trace").click();
    h.run();
    assert!(
        h.state()
            .pending_import
            .as_ref()
            .expect("dialog")
            .underlay()
    );
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert_eq!(h.state().drawing.editor.doc.underlays().count(), 1);
    let _ = std::fs::remove_file(&path);
}

/// A dropped drawing opened as a new drawing gets a tab of its own: the drawing open now
/// stays, unsaved changes and all, with nothing to ask.
#[test]
fn opening_a_dropped_drawing_as_new_leaves_unsaved_changes_alone() {
    let Some(mut h) = harness() else { return };
    // Something unsaved in the drawing open now.
    h.state_mut()
        .import_now("old.dxf", line_dxf(30.0).into_bytes(), 0.0);
    h.run();
    assert!(h.state().is_dirty());
    let path = temp_file("guard", "plan.dxf", line_dxf(100.0).as_bytes());

    // The dropped drawing opens as a new drawing of its own, unsaved.
    drop_file(&mut h, &path);
    assert_eq!(asked(&h).mode, ImportAs::Geometry);
    pick_as(&h, "New drawing");
    h.run();
    // With the scale and calibrate there too.
    assert_eq!(asked(&h).mode, ImportAs::NewDrawing);
    h.get_by_label("Drawn at");
    h.get_by_label("Open").click();
    h.run_steps(4);
    let app = h.state();
    assert!(
        app.pending.is_none(),
        "nothing is lost, so nothing is asked"
    );
    assert!(app.pending_import.is_none());
    // The drawing that was open is still there, in the first tab.
    assert_eq!(app.drawing_count(), 2);
    let old = app.tab(0).unwrap();
    assert!(old.is_dirty());
    assert_eq!(
        old.editor
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .count(),
        1
    );
    let got = lines(app);
    assert!(got.len() == 1 && (got[0] - 100.0).abs() < 1e-6, "{got:?}");
    assert_eq!(app.drawing.file.name, "plan.drift");
    assert!(app.drawing.file.path.is_none(), "saving asks where");
    assert!(app.is_dirty());

    // With nothing unsaved it opens the same way.
    let path2 = temp_file("guard", "second.dxf", line_dxf(70.0).as_bytes());
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    drop_file(&mut h, &path2);
    pick_as(&h, "New drawing");
    h.run();
    h.get_by_label("Open").click();
    h.run_steps(3);
    assert!(h.state().pending.is_none());
    let got = lines(h.state());
    assert!(got.len() == 1 && (got[0] - 70.0).abs() < 1e-6, "{got:?}");
    assert_eq!(h.state().drawing.file.name, "second.drift");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&path2);
}

#[test]
fn a_dropped_drift_file_still_opens() {
    let Some(mut h) = harness() else { return };
    let mut doc = drift_core::Document::new();
    doc.begin();
    let a = doc.add_point(DVec2::ZERO);
    let b = doc.add_point(DVec2::new(40.0, 0.0));
    doc.add_line(a, b).unwrap();
    doc.commit("Line");
    let text = drift_io::save(&doc, &drift_io::Metadata::default());
    let path = temp_file("drift", "kept.drift", text.as_bytes());
    drop_file(&mut h, &path);
    assert!(h.state().dropped.is_none(), "no question for a sketch");
    assert_eq!(h.state().drawing.file.name, "kept.drift");
    assert_eq!(lines(h.state()).len(), 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_unreadable_drop_leaves_the_drawing_and_the_recent_files_alone() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .import_now("mine.dxf", line_dxf(30.0).into_bytes(), 0.0);
    h.run();
    let recent = h.state().recent.clone();
    // A sketch that isn't one.
    let bad = temp_file("unreadable", "broken.drift", b"not a drawing");
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    drop_file(&mut h, &bad);
    h.run();
    assert_eq!(lines(h.state()).len(), 1, "the drawing stays");
    assert_ne!(h.state().drawing.file.name, "broken.drift");
    assert_eq!(h.state().recent, recent, "not a recent file");
    // A PDF that isn't one: said so, and no dialog.
    let pdf = temp_file("unreadable", "broken.pdf", b"%PDF-1.4 nothing here");
    drop_file(&mut h, &pdf);
    h.run_steps(3);
    assert!(h.state().pending_import.is_none());
    assert!(h.state().status.as_ref().is_some_and(|s| s.error));
    assert_eq!(lines(h.state()).len(), 1, "the drawing stays");
    let _ = std::fs::remove_file(&bad);
    let _ = std::fs::remove_file(&pdf);
}

#[test]
fn several_dropped_files_say_only_the_first_is_opened() {
    let Some(mut h) = harness() else { return };
    let one = temp_file("several", "one.dxf", line_dxf(10.0).as_bytes());
    let two = temp_file("several", "two.dxf", line_dxf(20.0).as_bytes());
    for path in [&one, &two] {
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(path.to_path_buf())));
    }
    h.run();
    assert_eq!(asked(&h).name, "one.dxf");
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.contains("only one.dxf is opened")),
        "{status:?}"
    );
    let _ = std::fs::remove_file(&one);
    let _ = std::fs::remove_file(&two);
}

#[test]
fn file_open_takes_imports_as_new_drawings_with_this_computers_rules() {
    let Some(mut h) = harness() else { return };
    let rules = drift_core::DrawingRules {
        stacked_fills: false,
        gap_tolerance: 0.75,
        ..Default::default()
    };
    h.state_mut().new_rules = rules;
    // File → Open lists every drawing Import takes.
    for ext in IMPORT_EXTENSIONS {
        assert!(crate::app::import_ui::OPEN_FILE.extensions.contains(ext));
    }
    // One picked there (no import chosen beforehand) comes in as a new drawing.
    let path = temp_file("open", "site.dxf", line_dxf(40.0).as_bytes());
    h.state().files.open_path(&path);
    h.run_steps(3);
    let pending = h
        .state()
        .pending_import
        .as_ref()
        .expect("the import dialog");
    assert_eq!(pending.mode, ImportAs::NewDrawing);
    h.get_by_label("Open").click();
    h.run_steps(3);
    let app = h.state();
    assert_eq!(app.drawing.file.name, "site.drift");
    assert_eq!(
        app.drawing.editor.doc.rules(),
        rules,
        "the new drawing's rules"
    );
    let got = lines(app);
    assert!(got.len() == 1 && (got[0] - 40.0).abs() < 1e-6, "{got:?}");
    let _ = std::fs::remove_file(&path);
}

/// What File → Import takes.
const IMPORT_EXTENSIONS: &[&str] = &["dwg", "dxf", "svg", "pdf", "ai"];

#[test]
fn import_from_the_underlays_section_starts_on_underlay() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_panel(Panel::Layers);
    h.run_steps(2);
    // There is no separate "Import underlay…" any more.
    assert!(h.query_by_label("Import underlay…").is_none());
    h.get_by_label("Import…").click();
    h.run();
    assert_eq!(h.state().import_as, Some(ImportAs::Underlay));
    // The file picked comes into the dialog set to Underlay.
    let path = temp_file("preset", "plan.svg", LINE_SVG.as_bytes());
    h.state().files.open_path(&path);
    h.run_steps(3);
    assert!(
        h.state()
            .pending_import
            .as_ref()
            .expect("dialog")
            .underlay()
    );
    save_png("drift_ui_import_underlay_preset.png", &mut h);
    h.get_by_label("Cancel").click();
    h.run();

    // File → Import… (here from the palette, by what it's for) starts on geometry.
    for words in ["trace", "underlay"] {
        h.state_mut().import_as = None;
        h.state_mut().open_palette();
        h.run();
        h.event(Event::Text(words.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(
            h.state().import_as,
            Some(ImportAs::Geometry),
            "\"{words}\" finds Import…"
        );
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_svg_underlay_has_the_scale_controls() {
    let Some(mut h) = harness() else { return };
    h.state_mut().begin_import(
        "plan.svg",
        LINE_SVG.as_bytes().to_vec(),
        Some(ImportAs::Underlay),
        0.0,
    );
    h.run_steps(3);
    // Drawn at 1 : 50 from its menu, then calibrate.
    h.get_by_value("1:1").click();
    h.run();
    h.get_by_label("1:50").click();
    h.run();
    h.get_by_label("Then calibrate: pick two points on it and type their real distance")
        .click();
    h.run();
    save_png("drift_ui_import_svg_underlay.png", &mut h);
    h.get_by_label("Import").click();
    h.run_steps(3);
    let app = h.state();
    let (_, u) = app
        .drawing
        .editor
        .doc
        .underlays()
        .next()
        .expect("an underlay");
    assert!((u.scale - 50.0).abs() < 1e-9, "{}", u.scale);
    // The 50 mm line on paper is 2.5 m at 1:50.
    let b = u.bounds();
    assert!((b.size().x - 2500.0).abs() < 1.0, "{b:?}");
    assert_eq!(app.tool.kind(), ToolKind::Calibrate);
}

#[test]
fn a_dxf_underlay_is_drawn_at_its_scale() {
    let Some(mut h) = harness() else { return };
    h.state_mut().begin_import(
        "plan.dxf",
        line_dxf(100.0).into_bytes(),
        Some(ImportAs::Underlay),
        0.0,
    );
    h.run_steps(3);
    h.state_mut().pending_import.as_mut().unwrap().scale = 20.0;
    h.run();
    h.get_by_label("Import").click();
    h.run_steps(3);
    let (_, u) = h
        .state()
        .drawing
        .editor
        .doc
        .underlays()
        .next()
        .expect("an underlay");
    assert!((u.scale - 20.0).abs() < 1e-9);
    assert!((u.bounds().size().x - 2000.0).abs() < 1e-6);
    // As geometry, drawn at 1 : 20 too.
    h.state_mut()
        .begin_import("plan.dxf", line_dxf(100.0).into_bytes(), None, 0.0);
    h.run_steps(3);
    h.state_mut().pending_import.as_mut().unwrap().scale = 20.0;
    h.run();
    h.get_by_label("Import").click();
    h.run_steps(3);
    let got = lines(h.state());
    assert!(got.len() == 1 && (got[0] - 2000.0).abs() < 1e-6, "{got:?}");
}

#[test]
fn pdf_pictures_come_in_only_when_asked() {
    let Some(mut h) = harness() else { return };
    let pictures = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .doc
            .underlays()
            .map(|(_, u)| u.images.len())
            .sum::<usize>()
    };
    // On by default, as before.
    h.state_mut()
        .begin_import("photo.pdf", pdf_with_picture(), None, 0.0);
    h.run_steps(3);
    assert!(h.state().pending_import.as_ref().unwrap().images);
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert_eq!(pictures(&h), 1);
    // Off: the line comes in, the picture doesn't.
    h.state_mut().drawing.editor.undo();
    h.state_mut()
        .begin_import("photo.pdf", pdf_with_picture(), None, 0.0);
    h.run_steps(3);
    h.get_by_label("Bring in images as pictures").click();
    h.run();
    assert!(!h.state().pending_import.as_ref().unwrap().images);
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert_eq!(pictures(&h), 0);
    assert_eq!(lines(h.state()).len(), 1);
    // As an underlay too.
    h.state_mut().begin_import(
        "photo.pdf",
        pdf_with_picture(),
        Some(ImportAs::Underlay),
        0.0,
    );
    h.run_steps(3);
    h.get_by_label("Bring in images as pictures").click();
    h.run();
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert_eq!(pictures(&h), 0);
    assert_eq!(h.state().drawing.editor.doc.underlays().count(), 1);
}

/// A logo of two shapes, as Drawing settings → Logo takes it.
pub(super) const LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 20">
  <path fill="#ff6600" d="M0 0h20v20h-20z"/>
  <rect x="26" y="6" width="34" height="8" fill="#111114"/>
</svg>"##;

#[test]
fn an_svg_chosen_for_the_logo_becomes_the_logo_not_an_import() {
    let Some(mut h) = harness() else { return };
    // Drawing settings → Project → Logo → Choose SVG… (#151).
    h.state_mut().pick_file(crate::app::document::Picking::Logo);
    let path = temp_file("logo", "logo.svg", LOGO_SVG.as_bytes());
    h.state().files.open_path(&path);
    h.run_steps(3);
    let app = h.state();
    assert!(!app.drawing.editor.doc.logo().is_empty(), "it is the logo");
    assert!(app.pending_import.is_none(), "no import dialog");
    assert_eq!(
        app.drawing.editor.doc.iter().count(),
        0,
        "nothing on the canvas"
    );
    // The same file dropped on the window is a drawing to import, as before.
    h.state().files.open_path(&path);
    h.run_steps(3);
    assert!(h.state().pending_import.is_some());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_font_file_chosen_in_a_font_menu_is_kept_in_the_drawing() {
    let Some(mut h) = harness() else { return };
    // A font menu's "Add a font file…" (the built-in monospaced font stands in for the
    // file picked; given a name Import would take, it is still a font).
    h.state_mut().pick_file(crate::app::document::Picking::Font);
    let hack = drift_draft::outline::builtin_font(true);
    let path = temp_file("font", "hack.svg", &hack);
    h.state().files.open_path(&path);
    h.run_steps(3);
    let app = h.state();
    assert!(app.pending_import.is_none(), "no import dialog");
    assert!(app.picking.is_none());
    let status = app.status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.contains("Hack is now kept")),
        "{status:?}"
    );
    let _ = std::fs::remove_file(&path);
}

/// #755: a PNG dropped on the window is placed by two clicks, keeping its shape, on the
/// current layer; the select tool follows, and Undo takes it away again.
#[test]
fn a_dropped_picture_is_placed_by_two_clicks() {
    let Some(mut h) = harness() else { return };
    // Two pixels wide, one high: red and blue.
    let file = drift_io::picture::png_file(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255], None);
    let path = temp_file("picture", "chair.png", &file);
    drop_file(&mut h, &path);
    h.run_steps(3);
    let app = h.state();
    assert!(app.pending_import.is_none(), "no import dialog");
    assert_eq!(app.tool.kind(), ToolKind::PlacePicture);
    let status = app.status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.contains("chair.png (2 × 1 pixels)")),
        "{status:?}"
    );
    click_world(&mut h, DVec2::new(10.0, 10.0));
    assert_eq!(h.state().tool.kind(), ToolKind::PlacePicture);
    // Up and to the right, further across than its shape asks up: 40 wide, so 20 high.
    click_world(&mut h, DVec2::new(50.0, 15.0));
    h.run();
    let app = h.state();
    assert_eq!(app.tool.kind(), ToolKind::Select);
    let doc = &app.drawing.editor.doc;
    let (id, u) = doc.underlays().next().expect("the picture is placed");
    assert_eq!(u.name, "chair");
    assert_eq!(u.layer, Some(doc.current_layer()));
    let b = u.bounds();
    assert!(b.min.distance(DVec2::new(10.0, 10.0)) < 0.5, "{b:?}");
    assert!(
        ((b.max.x - b.min.x) / (b.max.y - b.min.y) - 2.0).abs() < 1e-9,
        "{b:?}"
    );
    assert!((b.max.x - 50.0).abs() < 0.5, "{b:?}");
    assert_eq!(app.drawing.editor.selected_underlay, Some(id));
    save_png("drift_ui_picture_placed.png", &mut h);
    assert!(h.state_mut().drawing.editor.undo());
    assert!(h.state().drawing.editor.doc.underlays().next().is_none());
    let _ = std::fs::remove_file(&path);
}

/// #755: Insert picture… takes a JPEG, and a typed width places it.
#[test]
fn a_picture_chosen_in_the_picker_is_placed_at_a_typed_width() {
    let Some(mut h) = harness() else { return };
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::InsertPicture);
    assert_eq!(
        h.state().picking,
        Some(crate::app::document::Picking::Picture)
    );
    let jpeg = include_bytes!("../../../drift-io/tests/fixtures/tiny.jpg");
    let path = temp_file("jpeg", "photo.jpg", jpeg);
    h.state().files.open_path(&path);
    h.run_steps(3);
    assert_eq!(h.state().tool.kind(), ToolKind::PlacePicture);
    click_world(&mut h, DVec2::new(0.0, 0.0));
    h.hover_at(screen(&h, DVec2::new(20.0, 20.0)));
    h.run();
    type_text(&mut h, "80");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    let app = h.state();
    let doc = &app.drawing.editor.doc;
    let (_, u) = doc.underlays().next().expect("the picture is placed");
    let b = u.bounds();
    // 2 × 1 pixels, 80 wide: 40 high.
    assert!((b.max.x - b.min.x - 80.0).abs() < 1e-6, "{b:?}");
    assert!((b.max.y - b.min.y - 40.0).abs() < 1e-6, "{b:?}");
    assert!(u.images[0].jpeg.is_some(), "kept as the file it came as");
    assert_eq!(app.tool.kind(), ToolKind::Select);
    let _ = std::fs::remove_file(&path);
}

/// #755: a placed picture is picked by a click on the canvas, scaled with S and deleted
/// with Delete, as geometry is.
#[test]
fn a_placed_picture_is_picked_scaled_and_deleted_on_the_canvas() {
    let Some(mut h) = harness() else { return };
    let file = drift_io::picture::png_file(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255], None);
    let picture = drift_io::picture::read_picture(&file).unwrap();
    let id = h
        .state_mut()
        .drawing
        .editor
        .place_picture("chair.png", picture, DVec2::new(10.0, 10.0), 40.0)
        .unwrap();
    h.state_mut().drawing.editor.selected_underlay = None;
    h.run();
    // A click on it picks it; one on nothing lets it go.
    click_world(&mut h, DVec2::new(20.0, 20.0));
    assert_eq!(h.state().drawing.editor.selected_underlay, Some(id));
    save_png("drift_ui_picture_picked.png", &mut h);
    click_world(&mut h, DVec2::new(80.0, 60.0));
    assert_eq!(h.state().drawing.editor.selected_underlay, None);
    click_world(&mut h, DVec2::new(20.0, 20.0));
    // S: from 5 off its middle (30, 20) out to 10 off it is twice the size.
    h.hover_at(screen(&h, DVec2::new(35.0, 20.0)));
    h.run();
    h.key_press(egui::Key::S);
    h.run();
    assert!(h.state().tool.is_modal(), "S scales the picked picture");
    click_world(&mut h, DVec2::new(40.0, 20.0));
    let b = h.state().drawing.editor.doc.underlay(id).unwrap().bounds();
    assert!((b.max.x - b.min.x - 80.0).abs() < 1.0, "{b:?}");
    assert!(b.center().distance(DVec2::new(30.0, 20.0)) < 1e-6, "{b:?}");
    assert_eq!(h.state().drawing.editor.selected_underlay, Some(id));
    // Delete takes it away, and Undo brings it back.
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(h.state().drawing.editor.doc.underlay(id).is_none());
    assert!(h.state_mut().drawing.editor.undo());
    assert!(h.state().drawing.editor.doc.underlay(id).is_some());
}

/// #755: a pinned picture is still picked by a click, but a drag over it is a selection
/// box and S, G and Delete leave it; Unpin lets it move again by a drag from its body.
#[test]
fn a_pinned_picture_stays_where_it_is() {
    use crate::commands::Command;
    let Some(mut h) = harness() else { return };
    let ctx = h.ctx.clone();
    let file = drift_io::picture::png_file(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255], None);
    let picture = drift_io::picture::read_picture(&file).unwrap();
    let id = h
        .state_mut()
        .drawing
        .editor
        .place_picture("site.png", picture, DVec2::new(10.0, 10.0), 40.0)
        .unwrap();
    h.run();
    let offered = |h: &mut Harness<'_, DriftApp>, c: Command| {
        crate::commands::spec(c).unwrap().when.holds(h.state_mut())
    };
    let at = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.underlay(id).unwrap().at;
    // Pin is offered for it picked, Unpin not; pinned, the other way round.
    assert!(offered(&mut h, Command::PinPicture));
    assert!(!offered(&mut h, Command::UnpinPicture));
    h.state_mut().run_command(&ctx, Command::PinPicture);
    assert!(h.state().drawing.editor.picture_pinned(id));
    assert!(offered(&mut h, Command::UnpinPicture));
    // A click still picks it; a drag from its body moves nothing; Delete leaves it.
    click_world(&mut h, DVec2::new(80.0, 60.0));
    click_world(&mut h, DVec2::new(20.0, 20.0));
    assert_eq!(h.state().drawing.editor.selected_underlay, Some(id));
    drag_world(&mut h, DVec2::new(20.0, 20.0), DVec2::new(40.0, 30.0));
    assert_eq!(at(&h), DVec2::new(10.0, 10.0));
    click_world(&mut h, DVec2::new(20.0, 20.0));
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(h.state().drawing.editor.doc.underlay(id).is_some());
    // Unpinned, a drag from its body moves it, picked or not.
    h.state_mut().run_command(&ctx, Command::UnpinPicture);
    click_world(&mut h, DVec2::new(80.0, 60.0));
    assert_eq!(h.state().drawing.editor.selected_underlay, None);
    drag_world(&mut h, DVec2::new(20.0, 20.0), DVec2::new(40.0, 30.0));
    assert!(at(&h).distance(DVec2::new(30.0, 20.0)) < 0.5, "{}", at(&h));
    assert_eq!(h.state().drawing.editor.selected_underlay, Some(id));
}

/// #982: Trace… on a picked picture shows the curves over it; Keep adds them as a picked
/// group and hides the picture, in one undo step; Make block makes a block of them; Cancel
/// leaves the drawing as it was.
#[test]
fn a_picked_picture_is_traced_and_the_trace_kept() {
    let Some(mut h) = harness() else { return };
    // 200 × 100 pixels, white, with a black box drawn on it 3 pixels wide.
    let mut rgba = vec![255u8; 200 * 100 * 4];
    for y in 0..100u32 {
        for x in 0..200u32 {
            let in_x = (39..=161).contains(&x);
            let in_y = (19..=81).contains(&y);
            let edge = (in_x && (y.abs_diff(20) <= 1 || y.abs_diff(80) <= 1))
                || (in_y && (x.abs_diff(40) <= 1 || x.abs_diff(160) <= 1));
            if edge {
                let i = ((y * 200 + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
    }
    let file = drift_io::picture::png_file(200, 100, &rgba, None);
    let picture = drift_io::picture::read_picture(&file).unwrap();
    let id = h
        .state_mut()
        .drawing
        .editor
        .place_picture("box.png", picture, DVec2::new(0.0, 0.0), 100.0)
        .unwrap();
    h.run();
    let lines = |h: &Harness<'_, DriftApp>| count(h, |k| matches!(k, EntityKind::Line { .. }));
    // Trace… in its Inspector: four curves over it, nothing in the drawing yet.
    // (It is traced on a thread of its own, and Keep waits for it: the test waits too,
    // once the click has started it, however many frames that takes.)
    let traced = |h: &mut Harness<'_, DriftApp>| {
        for _ in 0..10 {
            if h.state().trace.is_some() {
                break;
            }
            h.run();
        }
        assert!(h.state().trace.is_some(), "Trace… started a trace");
        // The buttons stay where they are as the trace arrives: a click aimed at one just
        // then still lands on it.
        h.run();
        let before = h.get_by_label("Cancel").rect();
        h.state_mut().wait_for_trace();
        h.run();
        h.run();
        // (Up or down not at all; sideways by no more than the few points Keep and Make
        // block differ by, greyed and not.)
        let after = h.get_by_label("Cancel").rect();
        assert_eq!(
            (after.top(), after.bottom()),
            (before.top(), before.bottom())
        );
        assert!(
            (after.left() - before.left()).abs() < 8.0,
            "{before:?} {after:?}"
        );
    };
    h.get_by_label("Trace…").click();
    h.run();
    traced(&mut h);
    // (Frames that change nothing don't trace it again.)
    h.run_steps(4);
    let trace = h.state().trace.as_ref().expect("a trace to look at");
    assert_eq!(trace.started, 1);
    let shapes = &h
        .state()
        .drawing
        .editor
        .tracing
        .preview
        .as_ref()
        .unwrap()
        .shapes;
    assert_eq!((trace.id, shapes.len()), (id, 4));
    assert_eq!(lines(&h), 0);
    save_png("drift_ui_trace_preview.png", &mut h);
    // Cancel leaves everything as it was.
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().trace.is_none());
    assert_eq!(lines(&h), 0);
    // Keep: the box's four lines, picked, the picture hidden; one undo step.
    h.get_by_label("Trace…").click();
    h.run();
    traced(&mut h);
    h.get_by_label("Keep").click();
    h.run();
    assert!(
        h.state().trace.is_none(),
        "Keep kept it: started {:?}",
        h.state().trace.as_ref().map(|t| t.started)
    );
    assert_eq!(lines(&h), 4);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selection.len(), 4);
    assert!(!ed.doc.underlay(id).unwrap().visible);
    // (Half a millimetre a pixel: the box is 60 by 30.)
    let mut b = drift_core::Bounds::EMPTY;
    for id in &ed.selection {
        if let Some(drift_core::Shape::Line { a, b: end }) = ed.doc.shape(*id) {
            b.include(a);
            b.include(end);
        }
    }
    assert!((b.max.x - b.min.x - 60.0).abs() < 1.5, "{b:?}");
    assert!((b.max.y - b.min.y - 30.0).abs() < 1.5, "{b:?}");
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(lines(&h), 0);
    assert!(h.state().drawing.editor.doc.underlay(id).unwrap().visible);
    // Make block: one copy of a block, in one step too.
    h.state_mut().drawing.editor.selected_underlay = Some(id);
    let ctx = h.ctx.clone();
    h.state_mut().start_trace(&ctx, id);
    h.state_mut().wait_for_trace();
    h.state_mut().keep_trace(true, 0.0);
    let ed = &h.state().drawing.editor;
    assert_eq!(
        (ed.doc.blocks().count(), ed.doc.instances().count()),
        (1, 1)
    );
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(h.state().drawing.editor.doc.blocks().count(), 0);
}

/// #983: asked each time, Trace… asks where; Ask the assistant is the user's leave for the
/// drawing's pictures and leaves a request pending; what an assistant then does to the
/// trace, or draws itself, is the preview here, said to be what it is, and the user's to
/// keep.
#[test]
fn an_assistant_is_asked_to_help_trace_a_picture() {
    use crate::agent::{LiveDoc, call_live};
    use crate::app::trace_ui::TraceWith;
    use drift_edit::trace::TraceOrigin;
    use serde_json::{Value, json};

    for with in TraceWith::ALL {
        assert_eq!(TraceWith::from_pref(with.to_pref()), Some(with));
    }
    let Some(mut h) = harness() else { return };
    // 200 × 100 pixels, white, with a black box drawn on it 3 pixels wide.
    let mut rgba = vec![255u8; 200 * 100 * 4];
    for y in 0..100u32 {
        for x in 0..200u32 {
            let in_x = (39..=161).contains(&x);
            let in_y = (19..=81).contains(&y);
            let edge = (in_x && (y.abs_diff(20) <= 1 || y.abs_diff(80) <= 1))
                || (in_y && (x.abs_diff(40) <= 1 || x.abs_diff(160) <= 1));
            if edge {
                let i = ((y * 200 + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
    }
    let file = drift_io::picture::png_file(200, 100, &rgba, None);
    let picture = drift_io::picture::read_picture(&file).unwrap();
    let id = h
        .state_mut()
        .drawing
        .editor
        .place_picture("box.png", picture, DVec2::new(0.0, 0.0), 100.0)
        .unwrap();
    h.state_mut().trace_with = TraceWith::Ask;
    h.run();
    // An assistant on the link, working on the drawing in front.
    let live = |h: &mut Harness<'_, DriftApp>, args: Value| {
        let ctx = h.ctx.clone();
        let doc = LiveDoc {
            editor: &mut h.state_mut().drawing.editor,
            version: Default::default(),
            path: None,
            meta: Default::default(),
            ctx,
            new_rules: Default::default(),
        };
        call_live(doc, "trace_image", &args, None).0
    };
    let lines = |h: &Harness<'_, DriftApp>| count(h, |k| matches!(k, EntityKind::Line { .. }));

    // Before the user says so, the picture isn't given.
    let refused = live(&mut h, json!({ "action": "review" }));
    assert!(refused.is_error, "{}", refused.json);

    // Trace…: asked where. Nothing is traced until it is said.
    h.get_by_label("Trace…").click();
    h.run();
    h.get_by_label("On this computer");
    assert_eq!(h.state().trace.as_ref().map(|t| t.started), Some(0));
    assert!(!h.state().drawing.editor.tracing.shared);
    h.get_by_label("Ask the assistant").click();
    h.run();
    h.state_mut().wait_for_trace();
    h.run();
    let tracing = &h.state().drawing.editor.tracing;
    assert!(tracing.shared);
    assert_eq!(tracing.asked, Some(id));
    assert_eq!(tracing.preview.as_ref().map(|p| p.shapes.len()), Some(4));
    h.get_by_label_contains("Waiting for the assistant");

    // The assistant looks, and takes a curve out: the preview here is that, said to be.
    let seen = live(&mut h, json!({ "action": "review" }));
    assert!(!seen.is_error && seen.image.is_some(), "{}", seen.json);
    assert_eq!(seen.json["pending"], format!("trace image {id}"));
    let done = live(
        &mut h,
        json!({ "action": "apply", "revision": seen.json["revision"], "delete": [1] }),
    );
    assert!(!done.is_error, "{}", done.json);
    h.run();
    h.get_by_label_contains("tidied by the assistant");
    let tracing = &h.state().drawing.editor.tracing;
    assert_eq!(tracing.asked, None);
    assert_eq!(
        tracing.preview.as_ref().map(|p| (p.shapes.len(), p.origin)),
        Some((3, TraceOrigin::Reviewed))
    );
    assert_eq!(lines(&h), 0);
    save_png("drift_ui_trace_reviewed.png", &mut h);
    // Keep is the user's: three lines, one undo step.
    h.get_by_label("Keep").click();
    h.run();
    assert_eq!(lines(&h), 3);
    assert!(h.state().drawing.editor.tracing.preview.is_none());
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(lines(&h), 0);

    // A redraw put with no panel open shows up in the picture's Inspector, said to be one.
    h.state_mut().drawing.editor.selected_underlay = None;
    h.run();
    let put = live(
        &mut h,
        json!({ "action": "put", "size": [200, 100], "paths": ["M40 20 H160 V80 H40 Z"] }),
    );
    assert!(!put.is_error, "{}", put.json);
    h.run();
    h.run();
    h.get_by_label_contains("redrawn by the assistant");
    assert_eq!(h.state().trace.as_ref().map(|t| t.id), Some(id));
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().drawing.editor.tracing.preview.is_none() && h.state().trace.is_none());
    assert_eq!(lines(&h), 0);
}
