//! Views drawn from a 3D model (drift-releases#35): the dialog File → Import shows for one, the
//! sheet it makes, and one undo taking it all back.

use super::import::drop_file;
use super::*;
use crate::app::import_ui::ImportAs;

/// A bearing bracket, 120 × 80 × 103: a base with four counterbored holes, an upright with a
/// bored head, and a rib.
const BRACKET: &[u8] = include_bytes!("../../../drift-io/src/testdata/bracket.stl");

fn file(test: &str, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-ui-model-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn curves(h: &Harness<'_, DriftApp>) -> usize {
    let doc = &h.state().drawing.editor.doc;
    doc.iter().filter(|(_, e)| !e.kind.is_point()).count()
}

#[test]
fn a_model_becomes_a_sheet_of_views_in_one_undo_step() {
    let Some(mut h) = harness() else { return };
    let path = file("sheet", "bracket.stl", BRACKET);
    drop_file(&mut h, &path);
    h.get_by_label("Import into this drawing…").click();
    // (The first dialog fades while this one opens.)
    h.run_steps(8);
    assert!(h.state().pending_model.is_some(), "the model's own dialog");
    assert!(h.state().pending_import.is_none());
    h.get_by_label("From the right").click();
    h.run();
    save_png("drift_ui_model_dialog.png", &mut h);
    h.get_by_label("Draw views").click();
    h.run_steps(5);
    let app = h.state();
    assert!(app.pending_model.is_none());
    // It lands on the sheet it made, and says so in a drafter's words.
    assert!(app.drawing.view.sheet_preview, "the sheet is shown");
    let (made, _) = app.drawing.editor.doc.sheets().next().unwrap();
    assert_eq!(app.drawing.view.active_sheet, Some(made));
    let said = app.status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("Drew 5 views of bracket at 1:2"));
    let doc = &app.drawing.editor.doc;
    let (_, sheet) = doc.sheets().next().expect("a sheet");
    assert_eq!(sheet.viewports.len(), 5);
    let area = drift_draft::sheet::view_area(sheet);
    let at = |name: &str| {
        let port = sheet
            .viewports
            .iter()
            .find(|p| doc.view(p.view).is_some_and(|v| v.title() == name));
        port.expect(name)
    };
    for port in &sheet.viewports {
        let half = doc.view(port.view).unwrap().paper_size() * 0.5;
        assert!((port.at - half).cmpge(area.min - 1e-6).all());
        assert!((port.at + half).cmple(area.max + 1e-6).all());
    }
    // Third angle: the top above the front, the right side beside it, lined up.
    let (front, top, right) = (at("Front").at, at("Top").at, at("Right").at);
    assert!((top.x - front.x).abs() < 1e-9 && top.y > front.y);
    assert!((right.y - front.y).abs() < 1e-9 && right.x > front.x);
    assert!(doc.fills().count() > 0, "the section is hatched");
    save_png("drift_ui_model_sheet.png", &mut h);
    let painter = h.ctx.debug_painter();
    let pdf = h.state_mut().pdf_bytes(&painter);
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::write(out.join("drift_model_sheet.pdf"), &pdf).unwrap();
    assert!(pdf_words(&pdf).contains("Isometric"));

    h.state_mut().show_sheet(None);
    h.run_steps(3);
    save_png("drift_ui_model_canvas.png", &mut h);
    h.state_mut().drawing.editor.undo();
    h.run_steps(2);
    assert_eq!(curves(&h), 0);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!((doc.sheets().count(), doc.views().count()), (0, 0));
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_file_that_is_no_model_says_so_and_no_views_draws_nothing() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .begin_model("part.stl", b"nonsense", None, 0.0);
    assert!(h.state().pending_model.is_none());
    h.state_mut().begin_model("part.stl", BRACKET, None, 0.0);
    let pending = h.state_mut().pending_model.as_mut().unwrap();
    pending.options.sides.clear();
    h.run();
    // The button is off.
    h.get_by_label("Draw views").click();
    h.run_steps(3);
    assert!(h.state().pending_model.is_some());
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().pending_model.is_none());
    assert_eq!(curves(&h), 0);
}

/// Open the dialog on the bracket, `scale` times its size.
fn dialog(h: &mut Harness<'_, DriftApp>, scale: f32) {
    let mut stl = BRACKET.to_vec();
    for facet in stl[84..].chunks_exact_mut(50) {
        for b in facet[12..48].chunks_exact_mut(4) {
            let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]) * scale;
            b.copy_from_slice(&v.to_le_bytes());
        }
    }
    h.state_mut().begin_model("bracket.stl", &stl, None, 0.0);
    h.run();
}

#[test]
fn the_buttons_are_in_reach_in_small_windows() {
    for (w, tall) in [
        (1280.0, 800.0),
        (1024.0, 600.0),
        (800.0, 480.0),
        (480.0, 360.0),
    ] {
        let Some(mut h) = harness_sized(w, tall) else {
            return;
        };
        dialog(&mut h, 1.0);
        h.state_mut().pending_model.as_mut().unwrap().options.sides =
            drift_io::model::Side::ALL.into();
        h.run();
        save_png(&format!("drift_ui_model_dialog_{w}x{tall}.png"), &mut h);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, tall));
        for label in ["Drawing views from bracket.stl", "Draw views", "Cancel"] {
            let rect = h.get_by_label(label).rect();
            assert!(window.contains_rect(rect), "{label} {rect:?} in {w}x{tall}");
        }
        h.get_by_label("Draw views").click();
        h.run();
        assert_eq!(h.state().drawing.editor.doc.views().count(), 10);
    }
}

#[test]
fn a_model_in_metres_is_asked_about_and_put_right() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    assert!(h.query_by_label_contains("Is the file in").is_none());
    dialog(&mut h, 0.001);
    assert!(
        h.query_by_label_contains("0.12 mm across. Is the file in metres?")
            .is_some()
    );
    save_png("drift_ui_model_metres.png", &mut h);
    h.get_by_label("Use metres").click();
    h.run();
    assert!(h.query_by_label_contains("Is the file in").is_none());
    assert!(
        h.query_by_label_contains("120 wide × 80 deep × 103 high mm")
            .is_some()
    );
}

#[test]
fn the_projection_angle_is_kept_for_the_next_model() {
    use drift_io::model::Angle;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    h.get_by_label("Use first angle").click();
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().new_drawing.projection, Angle::Third, "cancelled");
    dialog(&mut h, 1.0);
    h.get_by_label("Use first angle").click();
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    assert_eq!(h.state().new_drawing.projection, Angle::First);
    dialog(&mut h, 1.0);
    assert!(h.query_by_label("Use third angle").is_some());
    let mut storage = MemoryStorage::default();
    h.state().new_drawing.save(&mut storage);
    let kept = crate::app::new_drawing::NewDrawing::load(&storage);
    assert_eq!(kept.projection, Angle::First);
}

/// The preview is the sheet: the page it shows is the page that is made.
#[test]
fn the_preview_is_the_page_that_is_made() {
    for (new_drawing, section) in [(false, true), (true, false)] {
        let Some(mut h) = harness() else { return };
        let as_ = if new_drawing {
            ImportAs::NewDrawing
        } else {
            ImportAs::Geometry
        };
        h.state_mut()
            .begin_model("bracket.stl", BRACKET, Some(as_), 0.0);
        let pending = h.state_mut().pending_model.as_mut().unwrap();
        if section {
            pending
                .options
                .sides
                .insert(drift_io::model::Side::SectionSide);
        }
        h.run();
        let shown = h.state().pending_model.as_ref().unwrap().page_shown();
        let shown = shown.expect("a page").clone();
        h.get_by_label("Draw views").click();
        h.run();
        let (id, sheet) = h.state().drawing.editor.doc.sheets().next().unwrap();
        let sheet = sheet.clone();
        let painter = h.ctx.debug_painter();
        let made = h.state_mut().sheet_page(&painter, id, &sheet);
        assert_eq!(shown.size, made.size);
        assert_eq!(shown.items.len(), made.items.len());
        for (a, b) in shown.items.iter().zip(&made.items) {
            assert_eq!(a, b);
        }
    }
}
