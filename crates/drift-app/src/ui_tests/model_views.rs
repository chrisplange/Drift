//! Views drawn from a 3D model (drift-releases#35): the dialog File → Import shows for one, the
//! sheet it makes, and one undo taking it all back.

use super::import::drop_file;
use super::*;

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
    h.run();
    assert!(h.state().pending_model.is_some(), "the model's own dialog");
    assert!(h.state().pending_import.is_none());
    h.get_by_label("From the right").click();
    h.run();
    save_png("drift_ui_model_dialog.png", &mut h);
    h.get_by_label("Draw views").click();
    h.run_steps(5);
    let app = h.state();
    assert!(app.pending_model.is_none());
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

    h.state_mut().drawing.view.active_sheet = None;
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
