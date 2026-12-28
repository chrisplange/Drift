//! Views drawn from a 3D model (drift-releases#35): the dialog File → Import shows for one, the
//! sheet it makes, and one undo taking it all back.

use super::import::drop_file;
use super::{harness as plain_harness, harness_sized as plain_harness_sized, *};
use crate::app::import_ui::ImportAs;

/// A bearing bracket, 120 × 80 × 103: a base with four counterbored holes, an upright with a
/// bored head, and a rib.
const BRACKET: &[u8] = include_bytes!("../../../drift-io/src/testdata/bracket.stl");

/// A window with views from 3D models turned on.
fn harness_sized(w: f32, tall: f32) -> Option<Harness<'static, DriftApp>> {
    let mut h = plain_harness_sized(w, tall)?;
    h.state_mut().model_views = true;
    Some(h)
}

fn harness() -> Option<Harness<'static, DriftApp>> {
    harness_sized(1280.0, 800.0)
}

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
    h.get_by_label("This drawing").click();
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
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 1);
    h.state_mut().drawing.editor.undo();
    h.run_steps(2);
    assert_eq!(curves(&h), 0);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!((doc.sheets().count(), doc.views().count()), (0, 0));
    assert_eq!(
        doc.annotations().count(),
        0,
        "the section's mark went with it"
    );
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
    for facet in stl[84..].as_chunks_mut::<50>().0 {
        for b in facet[12..48].as_chunks_mut().0 {
            let v = f32::from_le_bytes(*b) * scale;
            *b = v.to_le_bytes();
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
fn a_model_in_meters_is_asked_about_and_put_right() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    assert!(h.query_by_label_contains("Is the file in").is_none());
    dialog(&mut h, 0.001);
    assert!(
        h.query_by_label_contains("0.12 mm across. Is the file in meters or inches?")
            .is_some()
    );
    save_png("drift_ui_model_meters.png", &mut h);
    h.get_by_label("Use meters (120 mm)").click();
    h.run();
    assert!(h.query_by_label_contains("Is the file in").is_none());
    assert!(
        h.query_by_label_contains("120 × 80 × 103 mm (wide × deep × high)")
            .is_some()
    );
}

#[test]
fn the_projection_angle_is_kept_for_the_next_model() {
    use drift_io::model::Angle;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    h.get_by_label("First angle").click();
    h.run();
    let angle = |h: &Harness<'_, DriftApp>| h.state().pending_model.as_ref().unwrap().options.angle;
    assert_eq!(angle(&h), Angle::First);
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().new_drawing.projection, Angle::Third, "cancelled");
    dialog(&mut h, 1.0);
    assert_eq!(angle(&h), Angle::Third);
    h.get_by_label("First angle").click();
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    assert_eq!(h.state().new_drawing.projection, Angle::First);
    dialog(&mut h, 1.0);
    assert_eq!(
        angle(&h),
        Angle::First,
        "the next model starts as the last was laid out"
    );
    // And back.
    h.get_by_label("Third angle").click();
    h.run();
    assert_eq!(angle(&h), Angle::Third);
    h.get_by_label("First angle").click();
    h.run();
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

/// A drawing with only an underlay, a text or a block copy in it isn't an empty one: the views
/// go beside what is there, and leave its scale alone.
#[test]
fn the_views_go_beside_what_is_there_whatever_it_is() {
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let mut style = ed.doc.draft_style();
    style.scale = 50.0;
    ed.doc.begin();
    ed.doc.set_draft_style(style);
    ed.doc
        .add_text(drift_core::SketchText::new("Existing", DVec2::ZERO, 20.0));
    ed.commit("Text");
    let before = h.state().fit_bounds();
    dialog(&mut h, 1.0);
    h.get_by_label("Draw views").click();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.draft_style().scale, 50.0);
    assert_eq!(doc.views().count(), 4);
    for (_, v) in doc.views() {
        assert!(
            v.crop().min.x > before.min.x + 20.0,
            "{} clear of it",
            v.name
        );
    }
}

#[test]
fn the_preview_has_the_drawings_own_layers_and_project() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    h.get_by_label("Draw views").click();
    h.run();
    // The hidden lines switched off for one model are off for the next, and it says so.
    let doc = &mut h.state_mut().drawing.editor.doc;
    let (id, mut layer) = doc
        .layers()
        .find(|(_, l)| l.name == drift_io::model::HIDDEN_LAYER)
        .map(|(id, l)| (id, l.clone()))
        .unwrap();
    layer.visible = false;
    doc.begin();
    doc.set_layer(id, layer);
    h.state_mut().drawing.editor.commit("Hide");
    dialog(&mut h, 1.0);
    assert!(
        h.query_by_label_contains("The layer Model hidden is off")
            .is_some()
    );
    let shown = h.state().pending_model.as_ref().unwrap().page_shown();
    let shown = shown.expect("a page").clone();
    h.get_by_label("Draw views").click();
    h.run();
    let (id, sheet) = h.state().drawing.editor.doc.sheets().last().unwrap();
    let sheet = sheet.clone();
    let painter = h.ctx.debug_painter();
    let made = h.state_mut().sheet_page(&painter, id, &sheet);
    assert_eq!(shown.items.len(), made.items.len());
}

#[test]
fn without_a_sheet_it_lands_on_the_model() {
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        let sheet = h.state_mut().add_sheet();
        h.state_mut().show_sheet(Some(sheet));
        dialog(&mut h, 1.0);
        h.get_by_label("Put the views on a new sheet").click();
        h.run();
        save_png(&format!("drift_ui_model_no_sheet_{dark}.png"), &mut h);
        h.get_by_label("Draw views").click();
        h.run();
        assert!(!h.state().drawing.view.sheet_preview, "on the model");
        assert_eq!(h.state().drawing.editor.doc.sheets().count(), 1);
    }
}

#[test]
fn enter_draws_the_views_and_an_underlay_is_refused() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .begin_model("part.stl", BRACKET, Some(ImportAs::Underlay), 0.0);
    assert!(h.state().pending_model.is_none());
    assert!(h.state().status.as_ref().is_some_and(|s| s.error));
    dialog(&mut h, 1.0);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().pending_model.is_none());
    assert_eq!(h.state().drawing.editor.doc.views().count(), 4);
}

/// Off, as it is until ticked in Preferences → Experimental, Drift is as it was without it.
#[test]
fn models_are_off_until_ticked_in_preferences() {
    use crate::app::import_ui::{IMPORT_FILE, OPEN_FILE, import_file, open_file};
    let Some(mut h) = plain_harness() else { return };
    assert!(!h.state().model_views);
    assert_eq!(import_file(false).extensions, IMPORT_FILE.extensions);
    assert_eq!(open_file(false).extensions, OPEN_FILE.extensions);
    for (file, off) in [
        (import_file(true), IMPORT_FILE),
        (open_file(true), OPEN_FILE),
    ] {
        for ext in drift_io::model::EXTENSIONS {
            assert!(file.extensions.contains(&ext) && !off.extensions.contains(&ext));
        }
        assert!(off.extensions.iter().all(|e| file.extensions.contains(e)));
    }
    let finds = |h: &mut Harness<'_, DriftApp>| {
        let found = h.state_mut().palette_matches("stl");
        found.iter().any(|e| e.title.starts_with("Import"))
    };
    assert!(!finds(&mut h));
    // Dropped or opened anyway, one says where to turn them on.
    let path = file("off", "bracket.stl", BRACKET);
    drop_file(&mut h, &path);
    assert!(h.state().dropped.is_none() && h.state().pending_model.is_none());
    assert!(
        h.state()
            .status
            .as_ref()
            .is_some_and(|s| s.text.contains("Experimental"))
    );
    h.state_mut().status = None;
    h.state().files.open_path(&path);
    h.run_steps(3);
    assert!(h.state().pending_model.is_none());
    assert!(
        h.state()
            .status
            .as_ref()
            .is_some_and(|s| s.text.contains("Experimental"))
    );
    let kept = h.state().view_prefs();
    assert!(kept.contains("models=0"));

    let ctx = h.ctx.clone();
    h.state_mut()
        .show_preferences(&ctx, crate::app::start_ui::PrefsPage::Experimental);
    h.run_steps(3);
    assert!(h.query_by_label("Third angle (ASME)").is_none());
    h.get_by_label("Draw views from 3D models").click();
    h.run_steps(4);
    assert!(h.state().model_views);
    assert!(h.query_by_label("Third angle (ASME)").is_some());
    save_png("drift_ui_model_prefs.png", &mut h);
    assert!(finds(&mut h));
    // Kept for the next start.
    let kept = h.state().view_prefs();
    let Some(mut next) = plain_harness() else {
        return;
    };
    next.state_mut().apply_view_prefs(&kept);
    assert!(next.state().model_views);
    next.state_mut()
        .begin_model("bracket.stl", BRACKET, None, 0.0);
    assert!(next.state().pending_model.is_some());
    let _ = std::fs::remove_file(path);
}

/// Where the middle of a view is on the screen, moved by `by` of its width and height.
fn on_view(h: &Harness<'_, DriftApp>, side: drift_io::model::Side, by: egui::Vec2) -> egui::Pos2 {
    let pending = h.state().pending_model.as_ref().unwrap();
    let rect = pending.view_shown(side).expect("a view");
    rect.center() + by * rect.size()
}

fn size_said(h: &Harness<'_, DriftApp>, size: &str) -> bool {
    h.query_by_label_contains(&format!("{size} mm (wide × deep × high)"))
        .is_some()
}

#[test]
fn a_face_clicked_in_the_preview_becomes_the_front() {
    use drift_io::model::{Side, Turn};
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        dialog(&mut h, 1.0);
        assert!(size_said(&h, "120 × 80 × 103"));
        assert!(
            h.query_by_label("Click a face to make it the front")
                .is_some()
        );
        // The front says it is that, and clicking it does nothing.
        let p = on_view(&h, Side::Front, egui::vec2(-0.4, 0.48));
        h.hover_at(p);
        h.run();
        assert!(h.query_by_label("This is the front").is_some());
        // The top of the base, seen in isometric.
        let p = on_view(&h, Side::Isometric, egui::vec2(-0.2, 0.14));
        h.hover_at(p);
        h.run();
        save_png(&format!("drift_ui_model_face_{dark}.png"), &mut h);
        assert!(
            h.query_by_label("Click to make the top the front")
                .is_some()
        );
        // Then the right side's own view.
        let p = on_view(&h, Side::Right, egui::vec2(0.2, 0.47));
        h.hover_at(p);
        h.run();
        assert!(
            h.query_by_label("Click to make the right side the front")
                .is_some()
        );
        h.drag_at(p);
        h.drop_at(p);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        save_png(&format!("drift_ui_model_turned_{dark}.png"), &mut h);
        h.get_by_label("Turn clockwise").click();
        h.run();
        assert!(size_said(&h, "103 × 120 × 80"));
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        h.get_by_label("Reset").click();
        h.run();
        assert!(size_said(&h, "120 × 80 × 103"));
        // (A reset can be taken back too.)
        h.get_by_label("Undo turn or cut").click();
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        // What is drawn is what was shown.
        let shown = h.state().pending_model.as_ref().unwrap().page_shown();
        let shown = shown.expect("a page").clone();
        h.get_by_label("Draw views").click();
        h.run();
        let (id, sheet) = h.state().drawing.editor.doc.sheets().next().unwrap();
        let sheet = sheet.clone();
        let painter = h.ctx.debug_painter();
        let made = h.state_mut().sheet_page(&painter, id, &sheet);
        assert_eq!(shown.items, made.items);
        // The next model is as its own file has it.
        dialog(&mut h, 1.0);
        let next = h.state().pending_model.as_ref().unwrap();
        assert_eq!(next.options.turn, Turn::NONE);
    }
}

/// Tab, Space and Ctrl+Z do all of it, and Enter still draws the views after.
#[test]
fn the_front_is_chosen_by_keyboard() {
    let Some(mut h) = harness_sized(480.0, 360.0) else {
        return;
    };
    dialog(&mut h, 1.0);
    let tab_to = |h: &mut Harness<'_, DriftApp>, label: &str| {
        for _ in 0..40 {
            if h.get_by_label(label).is_focused() {
                return;
            }
            h.key_press(Key::Tab);
            h.run();
        }
        panic!("Tab doesn't get to {label}");
    };
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 360.0));
    for (label, size) in [
        ("Make the bottom the front", "120 × 103 × 80"),
        ("Turn counterclockwise", "80 × 103 × 120"),
        ("Make the left side the front", "103 × 80 × 120"),
        ("Reset", "120 × 80 × 103"),
    ] {
        tab_to(&mut h, label);
        // (The dialog scrolls to it.)
        h.run();
        assert!(window.contains_rect(h.get_by_label(label).rect()));
        h.key_press(Key::Space);
        h.run();
        assert!(size_said(&h, size), "{label}");
    }
    save_png("drift_ui_model_keyboard.png", &mut h);
    for _ in 0..4 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
    }
    assert!(size_said(&h, "120 × 80 × 103"));
    assert!(h.state().pending_model.as_ref().unwrap().options.turn == drift_io::model::Turn::NONE);
}

#[test]
fn a_slanted_face_is_offered_and_sections_are_not() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    let options = &mut h.state_mut().pending_model.as_mut().unwrap().options;
    options.sides = [Side::SectionFront].into();
    h.run();
    let p = on_view(&h, Side::SectionFront, egui::vec2(-0.4, 0.48));
    h.hover_at(p);
    h.run();
    assert!(h.query_by_label_contains("Click to make").is_none());
    let options = &mut h.state_mut().pending_model.as_mut().unwrap().options;
    options.sides = [Side::Top].into();
    h.run();
    let slopes = |h: &mut Harness<'_, DriftApp>| {
        for i in 0..20 {
            for j in 0..20 {
                let by = egui::vec2(i as f32 / 20.0 - 0.475, j as f32 / 20.0 - 0.475);
                let p = on_view(h, Side::Top, by);
                h.hover_at(p);
                h.run();
                if h.query_by_label("Click to make this slanted face the front")
                    .is_some()
                {
                    return Some(p);
                }
            }
        }
        None
    };
    let p = slopes(&mut h).expect("the rib's slope");
    h.drag_at(p);
    h.drop_at(p);
    h.run();
    assert!(
        h.state()
            .pending_model
            .as_ref()
            .unwrap()
            .page_shown()
            .is_some()
    );
    save_png("drift_ui_model_slanted.png", &mut h);
    h.get_by_label("Reset").click();
    h.run();
    assert!(size_said(&h, "120 × 80 × 103"));
}

#[test]
fn the_files_unit_is_chosen_from_a_menu() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    let open = |h: &mut Harness<'_, DriftApp>| {
        let menu = |n: &egui_kittest::Node<'_>| n.value().as_deref() == Some("Millimeters");
        let role = egui_kittest::kittest::by().role(egui::accesskit::Role::ComboBox);
        let at = h.query_all(role).find(menu).expect("the unit").rect();
        h.hover_at(at.center());
        h.run();
        h.drag_at(at.center());
        h.drop_at(at.center());
        h.run();
        assert!(h.query_by_label("Inches (in)").is_some());
    };
    // Esc closes the menu, not the dialog.
    open(&mut h);
    save_png("drift_ui_model_unit.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Inches (in)").is_none());
    assert!(h.state().pending_model.is_some());
    open(&mut h);
    h.get_by_label("Inches (in)").click();
    h.run();
    assert!(size_said(&h, "3048 × 2032 × 2616.2"));
}

/// Drag from a place on the model in 3D, `by` points in ten steps.
fn drag_model(h: &mut Harness<'_, DriftApp>, by: egui::Vec2) {
    let from = h
        .state()
        .pending_model
        .as_ref()
        .unwrap()
        .solid_shown()
        .center();
    h.hover_at(from);
    h.run();
    button(h, from, true);
    for k in 1..=10 {
        h.hover_at(from + by * (k as f32 / 10.0));
        h.run_steps(1);
    }
    button(h, from + by, false);
    h.run();
}

/// The first place on the model in 3D where the line under it says this.
fn on_model(h: &mut Harness<'_, DriftApp>, said: &str) -> egui::Pos2 {
    let rect = h.state().pending_model.as_ref().unwrap().solid_shown();
    for j in 1..16 {
        for i in 1..16 {
            let p = rect.min + rect.size() * egui::vec2(i as f32 / 16.0, j as f32 / 16.0);
            h.hover_at(p);
            h.run();
            if h.query_by_label(said).is_some() {
                return p;
            }
        }
    }
    panic!("nowhere says {said}");
}

#[test]
fn the_model_is_turned_about_in_3d_and_a_face_clicked_there() {
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        dialog(&mut h, 1.0);
        let p = on_model(&mut h, "Click to make the right side the front");
        save_png(&format!("drift_ui_model_3d_{dark}.png"), &mut h);
        // A drag turns it to look at, and changes nothing about the views.
        assert!(
            h.query_by_label("Click to make the back the front")
                .is_none()
        );
        drag_model(&mut h, egui::vec2(170.0, -30.0));
        assert!(size_said(&h, "120 × 80 × 103"));
        assert!(
            h.state().pending_model.as_ref().unwrap().options.turn == drift_io::model::Turn::NONE
        );
        save_png(&format!("drift_ui_model_3d_behind_{dark}.png"), &mut h);
        // Reset looks at it from the front again.
        h.get_by_label("Reset").click();
        h.run();
        h.hover_at(p);
        h.run();
        let said = "Click to make the right side the front";
        assert!(h.query_by_label(said).is_some());
        // A click on a face makes it the front.
        button(&h, p, true);
        h.run_steps(1);
        button(&h, p, false);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        save_png(&format!("drift_ui_model_3d_turned_{dark}.png"), &mut h);
    }
}

/// The swing round to a new front: half way there it is between the two, the new front's still
/// lit, and at its end all is as if it had been so from the start. Not with Animate solves off.
#[test]
fn the_model_swings_round_to_its_new_front() {
    for animate in [true, false] {
        if !crate::test_gpu::available() {
            return;
        }
        let mut h = Harness::builder()
            .with_size([1280.0, 800.0])
            .with_step_dt(0.05)
            .with_max_steps(200)
            .wgpu_setup(crate::test_gpu::setup())
            .build_eframe(|cc| DriftApp::new(cc));
        h.state_mut().model_views = true;
        h.state_mut().animate_solves = animate;
        dialog(&mut h, 1.0);
        let start = h.render().unwrap();
        let p = on_model(&mut h, "Click to make the right side the front");
        button(&h, p, true);
        h.run_steps(1);
        button(&h, p, false);
        h.run_steps(1);
        // The views are the new ones from the very next frame.
        h.run_steps(1);
        assert!(size_said(&h, "80 × 120 × 103"));
        let mut frames = Vec::new();
        for k in 0..9 {
            if animate {
                save_png(&format!("drift_ui_model_swing_{k}.png"), &mut h);
            }
            frames.push(h.render().unwrap());
            h.run_steps(1);
        }
        h.hover_at(egui::pos2(2.0, 2.0));
        h.run();
        let end = h.render().unwrap();
        let rect = h
            .state()
            .pending_model
            .as_ref()
            .unwrap()
            .solid_shown()
            .shrink(2.0);
        let across = end.width() as usize;
        let differ = |a: &[u8], b: &[u8]| {
            let mut n = 0;
            for y in rect.top() as usize..rect.bottom() as usize {
                for x in rect.left() as usize..rect.right() as usize {
                    let k = (y * across + x) * 4;
                    n += usize::from(a[k..k + 4] != b[k..k + 4]);
                }
            }
            n
        };
        assert!(differ(&start, &end) > 1000);
        let moving = frames
            .windows(2)
            .filter(|w| differ(&w[0], &w[1]) > 1000)
            .count();
        if animate {
            assert!((5..=8).contains(&moving), "{moving}");
        } else {
            assert_eq!(moving, 0);
        }
    }
}

#[test]
fn the_arrow_keys_turn_the_model_about() {
    let Some(mut h) = harness_sized(480.0, 360.0) else {
        return;
    };
    dialog(&mut h, 1.0);
    let model = "The model in 3D: arrow keys turn it";
    for _ in 0..40 {
        if h.get_by_label(model).is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(h.get_by_label(model).is_focused());
    let before = h.render().unwrap();
    for _ in 0..6 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    assert!(
        h.get_by_label(model).is_focused(),
        "the arrows stay with it"
    );
    assert!(before != h.render().unwrap());
    save_png("drift_ui_model_3d_small.png", &mut h);
    // Tab goes on.
    h.key_press(Key::Tab);
    h.run();
    assert!(!h.get_by_label(model).is_focused());
}

/// A finger is gone from the screen in the frame it lets go in: what it tapped still counts.
#[test]
fn a_face_is_tapped_on_a_touchscreen() {
    let Some(mut h) = harness() else { return };
    for on_sheet in [false, true] {
        dialog(&mut h, 1.0);
        let p = if on_sheet {
            on_view(&h, drift_io::model::Side::Right, egui::vec2(0.2, 0.47))
        } else {
            on_model(&mut h, "Click to make the right side the front")
        };
        h.event(Event::PointerGone);
        h.run();
        h.hover_at(p);
        button(&h, p, true);
        h.run_steps(1);
        // (Both in one frame, as a touchscreen sends them.)
        h.input_mut().events.extend([
            Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: EguiModifiers::NONE,
            },
            Event::PointerGone,
        ]);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"), "on the sheet: {on_sheet}");
    }
}

#[test]
fn turns_are_redone_as_they_are_undone() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    let turn = |h: &Harness<'_, DriftApp>| h.state().pending_model.as_ref().unwrap().options.turn;
    let mut were = vec![turn(&h)];
    for label in ["Make the right side the front", "Turn clockwise"] {
        h.get_by_label(label).click();
        h.run();
        were.push(turn(&h));
    }
    let redo = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    for (keys, now) in [
        (egui::Modifiers::COMMAND, 1),
        (redo, 2),
        (redo, 2),
        (egui::Modifiers::COMMAND, 1),
        (egui::Modifiers::COMMAND, 0),
        (redo, 1),
    ] {
        h.key_press_modifiers(keys, Key::Z);
        h.run();
        assert_eq!(turn(&h), were[now]);
    }
    // Another turn leaves nothing to redo.
    h.get_by_label("Turn counterclockwise").click();
    h.run();
    let now = turn(&h);
    h.key_press_modifiers(redo, Key::Z);
    h.run();
    assert_eq!(turn(&h), now);
}

/// Looking at the model from the front again leaves the sheet alone: it hasn't changed.
#[test]
fn resetting_the_look_does_not_blank_the_sheet() {
    if !crate::test_gpu::available() {
        return;
    }
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_step_dt(0.05)
        .with_max_steps(200)
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| DriftApp::new(cc));
    h.state_mut().model_views = true;
    dialog(&mut h, 1.0);
    drag_model(&mut h, egui::vec2(90.0, 0.0));
    let front = on_view(&h, drift_io::model::Side::Front, egui::Vec2::ZERO);
    let dark = |h: &mut Harness<'_, DriftApp>| {
        let image = h.render().unwrap();
        let (across, raw) = (image.width() as usize, image.as_raw());
        let at = |x: usize, y: usize| raw[(y * across + x) * 4] < 120;
        let (x, y) = (front.x as usize, front.y as usize);
        (y - 30..y + 30)
            .flat_map(|y| (x - 30..x + 30).map(move |x| (x, y)))
            .filter(|(x, y)| at(*x, *y))
            .count()
    };
    let before = dark(&mut h);
    assert!(before > 50, "{before}");
    h.get_by_label("Reset").click();
    h.run_steps(3);
    assert_eq!(dark(&mut h), before);
}

#[test]
fn a_house_from_blender_comes_in_in_meters_and_the_unit_is_kept() {
    let Some(mut h) = harness() else { return };
    // A box 8.6 long, 5.2 high and 6.6 deep, as Blender writes an OBJ: Y up, in meters.
    let mut obj = String::from("# Blender 5.3.1\n# www.blender.org\n");
    for (x, y, z) in [(0.0, 0.0), (8.6, 0.0), (8.6, 5.2), (0.0, 5.2)]
        .into_iter()
        .flat_map(|(x, y)| [(x, y, 0.0), (x, y, 6.6)])
    {
        obj.push_str(&format!("v {x} {y} {z}\n"));
    }
    obj.push_str("f 1 3 4 2\nf 3 5 6 4\nf 5 7 8 6\nf 7 1 2 8\nf 2 4 6 8\nf 1 7 5 3\n");
    h.state_mut()
        .begin_model("house.obj", obj.as_bytes(), None, 0.0);
    h.run();
    let pending = h.state().pending_model.as_ref().unwrap();
    assert_eq!(pending.options.unit_mm, 1000.0);
    assert!(h.query_by_label_contains("Is the file in").is_none());
    h.get_by_label("Draw views").click();
    h.run_steps(3);
    assert!(h.state().pending_model.is_none());
    let kept = h.state().view_prefs();
    assert!(kept.contains("modelunit=m"));
    let Some(mut next) = plain_harness() else {
        return;
    };
    next.state_mut().apply_view_prefs(&kept);
    assert_eq!(next.state().model_unit, Some(1000.0));
}

#[test]
fn each_section_has_its_own_cut_typed_as_a_length() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    const HEIGHT: &str = "Height of the section from above";
    const DEPTH: &str = "Depth of the section from the front";
    assert!(h.query_by_label(HEIGHT).is_none());
    for label in ["From the front", "From above"] {
        let tick = h.get_by_label(label);
        tick.scroll_to_me();
        h.run();
        h.get_by_label(label).click();
        h.run();
    }
    assert!(h.query_by_label(DEPTH).is_some());
    assert!(
        h.query_by_label("Depth of the section from the right")
            .is_none()
    );
    // The bracket is 103 high. (Typed with a unit, so not taken for the drawing's.)
    let field = h.get_by_label(HEIGHT).rect().center();
    super::sheets_panel::click_at(&mut h, field);
    h.run();
    h.event(egui::Event::Text("2.5 cm".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    save_png("drift_ui_model_cuts.png", &mut h);
    let options = &h.state().pending_model.as_ref().unwrap().options;
    let through = options.cut(Side::SectionPlan);
    assert!((through - (1.0 - 25.0 / 103.0)).abs() < 1e-3, "{through}");
    assert_eq!(options.cut(Side::SectionFront), 0.5);
    // A typed cut is one step to undo, and to redo.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(cut_of(&h, Side::SectionPlan), through);
    // Enter was for the number; the next one draws the views.
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().pending_model.is_none());
    assert_eq!(h.state().drawing.editor.doc.views().count(), 6);
}

fn pending<'a>(h: &'a Harness<'_, DriftApp>) -> &'a crate::app::model_ui::PendingModel {
    h.state().pending_model.as_ref().unwrap()
}

fn reset_is_off(h: &Harness<'_, DriftApp>) -> bool {
    egui_kittest::kittest::NodeT::accesskit_node(&h.get_by_label("Reset")).is_disabled()
}

/// Tick a section in the dialog.
fn tick(h: &mut Harness<'_, DriftApp>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run();
    h.get_by_label(label).click();
    h.run();
}

fn cut_of(h: &Harness<'_, DriftApp>, side: drift_io::model::Side) -> f64 {
    h.state().pending_model.as_ref().unwrap().options.cut(side)
}

/// Press at `from` and drag `by`, in ten steps, without letting go.
fn drag_from(h: &mut Harness<'_, DriftApp>, from: egui::Pos2, by: egui::Vec2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    for k in 1..=10 {
        h.hover_at(from + by * (k as f32 / 10.0));
        h.run_steps(1);
    }
}

fn cursor(h: &Harness<'_, DriftApp>) -> egui::CursorIcon {
    h.output().platform_output.cursor_icon
}

/// The bracket is 103 high and 80 deep.
const HIGH: f64 = 103.0;

/// A section's cut is a line across the views that see it edge-on, dragged there: the section
/// follows, the length is said as it goes, and Ctrl+Z puts it back.
#[test]
fn a_cut_is_dragged_by_its_line_on_the_sheet() {
    use drift_io::model::Side;
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        dialog(&mut h, 1.0);
        assert!(
            pending(&h)
                .cut_shown(Side::SectionPlan, Side::Front)
                .is_none()
        );
        tick(&mut h, "From above");
        save_png(&format!("drift_ui_model_section_on_{dark}.png"), &mut h);
        // Level across the front view and the right one; not the top, which sees it flat on,
        // nor the isometric, nor its own.
        let line = pending(&h)
            .cut_shown(Side::SectionPlan, Side::Front)
            .expect("a line across the front view");
        assert!((line.a.y - line.b.y).abs() < 0.01);
        let front = pending(&h).view_shown(Side::Front).unwrap();
        assert!(
            (line.a.y - front.center().y).abs() < 0.6,
            "through the middle"
        );
        assert!(line.a.x.min(line.b.x) < front.left() && line.a.x.max(line.b.x) > front.right());
        assert!(
            pending(&h)
                .cut_shown(Side::SectionPlan, Side::Right)
                .is_some()
        );
        for view in [Side::Top, Side::Isometric, Side::SectionPlan] {
            assert!(pending(&h).cut_shown(Side::SectionPlan, view).is_none());
        }
        // Over it: the cursor for moving it up and down, and what a drag does.
        let from = line.a.lerp(line.b, 0.3);
        h.hover_at(from);
        h.run();
        assert_eq!(cursor(&h), egui::CursorIcon::ResizeVertical);
        assert!(
            h.query_by_label("Drag to move the section from above")
                .is_some()
        );
        save_png(&format!("drift_ui_model_cut_hover_{dark}.png"), &mut h);
        let page = pending(&h).page_shown().expect("a page").clone();
        // Dragged down the sheet by a quarter of the view's height: a quarter lower.
        let by = egui::vec2(7.0, front.height() * 0.25);
        drag_from(&mut h, from, by);
        assert_eq!(cursor(&h), egui::CursorIcon::ResizeVertical);
        let through = cut_of(&h, Side::SectionPlan);
        // (To a round length: the nearest step is within a point's worth.)
        let per_point = 1.0 / f64::from(line.toward.length());
        let height = HIGH * (1.0 - through);
        assert!(
            (height - HIGH * 0.25).abs() <= per_point.max(1.0),
            "{height}"
        );
        assert_eq!(height, height.round(), "a round length");
        // Said under the pictures as it goes, and the line is where the pointer is.
        let said = format!("Section from above: {height} mm above the bottom");
        assert!(h.query_by_label(&said).is_some(), "{said}");
        let now = pending(&h)
            .cut_shown(Side::SectionPlan, Side::Front)
            .unwrap();
        assert!((now.a.y - (from.y + by.y)).abs() < 1.5);
        // The section is drawn again while it is held, and the number follows.
        assert!(pending(&h).page_shown().expect("a page").items != page.items);
        let field = h.get_by_label("Height of the section from above");
        assert_eq!(field.value().as_deref(), Some(format!("{height}").as_str()));
        save_png(&format!("drift_ui_model_cut_drag_{dark}.png"), &mut h);
        button(&h, from + by, false);
        h.run();
        assert_eq!(cut_of(&h, Side::SectionPlan), through);
        assert!(pending(&h).options.turn == drift_io::model::Turn::NONE);
        // One undo for the whole drag, and redo.
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
        h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
        h.run();
        assert_eq!(cut_of(&h, Side::SectionPlan), through);
        // It stops at the model's top however far it is dragged.
        let line = pending(&h)
            .cut_shown(Side::SectionPlan, Side::Right)
            .unwrap();
        let from = line.a.lerp(line.b, 0.5);
        drag_from(&mut h, from, egui::vec2(0.0, -300.0));
        button(&h, from + egui::vec2(0.0, -300.0), false);
        h.run();
        assert_eq!(cut_of(&h, Side::SectionPlan), 0.0);
        // A click on a face beside the line still makes it the front.
        let p = on_view(&h, Side::Right, egui::vec2(0.2, 0.47));
        h.hover_at(p);
        h.run();
        assert!(
            h.query_by_label("Click to make the right side the front")
                .is_some()
        );
        assert_eq!(cursor(&h), egui::CursorIcon::PointingHand);
        h.drag_at(p);
        h.drop_at(p);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        // What is drawn is what was shown.
        let shown = pending(&h).page_shown().expect("a page").clone();
        h.get_by_label("Draw views").click();
        h.run();
        let (id, sheet) = h.state().drawing.editor.doc.sheets().next().unwrap();
        let sheet = sheet.clone();
        let painter = h.ctx.debug_painter();
        let made = h.state_mut().sheet_page(&painter, id, &sheet);
        assert_eq!(shown.items, made.items);
    }
}

/// On the model in 3D the cut is a pane through it with a handle at a corner. The handle moves
/// the cut; a drag anywhere else still turns the model, and a click still picks a face.
#[test]
fn a_cut_is_dragged_by_its_handle_on_the_model_and_a_drag_off_it_turns_the_model() {
    use drift_io::model::{Side, Turn};
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        dialog(&mut h, 1.0);
        assert!(pending(&h).handle_shown(Side::SectionPlan).is_none());
        tick(&mut h, "From above");
        let (at, toward) = pending(&h)
            .handle_shown(Side::SectionPlan)
            .expect("a handle");
        assert!(pending(&h).solid_shown().contains(at));
        // Seen from above the front, up the model is up the screen.
        assert!(toward.y < 0.0 && toward.x.abs() < 0.01, "{toward:?}");
        h.hover_at(at);
        h.run();
        assert_eq!(cursor(&h), egui::CursorIcon::ResizeVertical);
        assert!(
            h.query_by_label("Drag to move the section from above")
                .is_some()
        );
        save_png(&format!("drift_ui_model_plane_hover_{dark}.png"), &mut h);
        let before = h.render().unwrap();
        // Up the screen by what 20 mm of the model is there (and some sideways, which is
        // nothing to it): 20 mm higher than the middle.
        let by = egui::vec2(11.0, toward.y * 20.0);
        drag_from(&mut h, at, by);
        assert_eq!(cursor(&h), egui::CursorIcon::ResizeVertical);
        let height = HIGH * (1.0 - cut_of(&h, Side::SectionPlan));
        let per_point = 1.0 / f64::from(toward.length());
        assert!(
            (height - (HIGH * 0.5 + 20.0)).abs() <= per_point.max(1.0),
            "{height}"
        );
        let said = format!("Section from above: {height} mm above the bottom");
        assert!(h.query_by_label(&said).is_some(), "{said}");
        // The handle went with the pointer, and the line on the sheet with it.
        let (now, _) = pending(&h).handle_shown(Side::SectionPlan).unwrap();
        assert!((now.y - (at.y + by.y)).abs() < 1.5 && (now.x - at.x).abs() < 0.01);
        let line = pending(&h)
            .cut_shown(Side::SectionPlan, Side::Front)
            .unwrap();
        let front = pending(&h).view_shown(Side::Front).unwrap();
        assert!(line.a.y < front.center().y - 1.0, "above the middle");
        save_png(&format!("drift_ui_model_plane_drag_{dark}.png"), &mut h);
        button(&h, at + by, false);
        h.run();
        // The model wasn't turned by it, to look at or for the views.
        assert!(pending(&h).options.turn == Turn::NONE);
        assert!(reset_is_off(&h));
        assert!(before != h.render().unwrap());
        let cut = cut_of(&h, Side::SectionPlan);

        // A drag that starts off the handle turns the model, and leaves the cut alone.
        drag_model(&mut h, egui::vec2(120.0, -20.0));
        assert_eq!(cut_of(&h, Side::SectionPlan), cut);
        assert!(pending(&h).options.turn == Turn::NONE);
        assert!(!reset_is_off(&h));
        let (turned, _) = pending(&h).handle_shown(Side::SectionPlan).unwrap();
        assert!(turned.distance(now) > 20.0, "the handle went round with it");
        save_png(&format!("drift_ui_model_plane_turned_{dark}.png"), &mut h);
        h.get_by_label("Reset").click();
        h.run();
        // A click on a face still makes it the front; the cut stays with the section.
        let p = on_model(&mut h, "Click to make the right side the front");
        button(&h, p, true);
        h.run_steps(1);
        button(&h, p, false);
        h.run();
        assert!(size_said(&h, "80 × 120 × 103"));
        assert_eq!(cut_of(&h, Side::SectionPlan), cut);
        // Undo takes the turn back, then the cut.
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert!(size_said(&h, "120 × 80 × 103"));
        assert_eq!(cut_of(&h, Side::SectionPlan), cut);
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
    }
}

/// With several sections on, each has its own line and handle: the one pointed at, or whose
/// number has the keyboard, is the current one, and only it moves.
#[test]
fn the_cut_pointed_at_or_typed_is_the_one_that_moves() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    for label in ["From the front", "From the right", "From above"] {
        tick(&mut h, label);
    }
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run();
    assert_eq!(
        pending(&h).cut_current(),
        Some(Side::SectionPlan),
        "the last ticked"
    );
    save_png("drift_ui_model_three_cuts.png", &mut h);
    // The front view shows two: from above (level) and from the right (upright).
    let level = pending(&h)
        .cut_shown(Side::SectionPlan, Side::Front)
        .unwrap();
    let upright = pending(&h)
        .cut_shown(Side::SectionSide, Side::Front)
        .unwrap();
    assert!((upright.a.x - upright.b.x).abs() < 0.01);
    assert!(
        pending(&h)
            .cut_shown(Side::SectionFront, Side::Front)
            .is_none()
    );
    assert!(
        pending(&h)
            .cut_shown(Side::SectionFront, Side::Top)
            .is_some()
    );
    // Each handle on the model is somewhere of its own.
    let handle = |h: &Harness<'_, DriftApp>, side| pending(h).handle_shown(side).unwrap().0;
    let sides = [Side::SectionFront, Side::SectionSide, Side::SectionPlan];
    for (i, a) in sides.iter().enumerate() {
        for b in &sides[..i] {
            assert!(
                handle(&h, *a).distance(handle(&h, *b)) > 30.0,
                "{a:?} {b:?}"
            );
        }
    }
    // Pointing at the upright one makes it the current one; dragging it moves it alone.
    let from = upright.a.lerp(upright.b, 0.2);
    h.hover_at(from);
    h.run();
    assert_eq!(cursor(&h), egui::CursorIcon::ResizeHorizontal);
    assert_eq!(pending(&h).cut_current(), Some(Side::SectionSide));
    assert!(
        h.query_by_label("Drag to move the section from the right")
            .is_some()
    );
    let by = egui::vec2(-10.0, 4.0);
    drag_from(&mut h, from, by);
    save_png("drift_ui_model_three_cuts_drag.png", &mut h);
    button(&h, from + by, false);
    h.run();
    // (Seen from the front the right side is on the right: to the left is further in.)
    assert!(cut_of(&h, Side::SectionSide) > 0.55);
    assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
    assert_eq!(cut_of(&h, Side::SectionFront), 0.5);
    // Where two cross, the current one is had.
    let cross = egui::pos2(
        pending(&h)
            .cut_shown(Side::SectionSide, Side::Front)
            .unwrap()
            .a
            .x,
        level.a.y,
    );
    h.hover_at(cross);
    h.run();
    assert_eq!(pending(&h).cut_current(), Some(Side::SectionSide));
    // The handle of another on the model makes that one current.
    h.hover_at(handle(&h, Side::SectionFront));
    h.run();
    assert_eq!(pending(&h).cut_current(), Some(Side::SectionFront));
    // The keyboard: Tab to a section's number, and the arrows move its cut by round steps.
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run();
    const HEIGHT: &str = "Height of the section from above";
    for _ in 0..60 {
        if h.get_by_label(HEIGHT).is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(h.get_by_label(HEIGHT).is_focused());
    assert_eq!(pending(&h).cut_current(), Some(Side::SectionPlan));
    h.key_press(Key::ArrowUp);
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    let height = HIGH * (1.0 - cut_of(&h, Side::SectionPlan));
    assert!(
        (height - 52.5).abs() < 1e-6,
        "two steps of half a millimetre up: {height}"
    );
    h.key_press(Key::ArrowDown);
    h.run();
    let height = HIGH * (1.0 - cut_of(&h, Side::SectionPlan));
    assert!((height - 52.0).abs() < 1e-6, "{height}");
    // Unticked, its line and handle go.
    tick(&mut h, "From above");
    assert!(
        pending(&h)
            .cut_shown(Side::SectionPlan, Side::Front)
            .is_none()
    );
    assert!(pending(&h).handle_shown(Side::SectionPlan).is_none());
    assert_ne!(pending(&h).cut_current(), Some(Side::SectionPlan));
}

/// In the smallest window the cut is still in reach: the pictures stay, with the line and the
/// handle on them, and the number is scrolled to.
#[test]
fn a_cut_is_moved_in_the_smallest_window() {
    use drift_io::model::Side;
    let Some(mut h) = harness_sized(480.0, 360.0) else {
        return;
    };
    dialog(&mut h, 1.0);
    let options = &mut h.state_mut().pending_model.as_mut().unwrap().options;
    options.sides.insert(Side::SectionPlan);
    h.run();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 360.0));
    let (at, toward) = pending(&h).handle_shown(Side::SectionPlan).unwrap();
    assert!(window.contains(at));
    // (Up by 15: by 20 it would be in reach of the middle of the bore, at 75, and caught.)
    let by = egui::vec2(0.0, toward.y * 15.0);
    drag_from(&mut h, at, by);
    save_png("drift_ui_model_cut_small.png", &mut h);
    button(&h, at + by, false);
    h.run();
    let height = HIGH * (1.0 - cut_of(&h, Side::SectionPlan));
    assert!(
        (height - 66.5).abs() <= 2.0 / f64::from(toward.length()),
        "{height}"
    );
    let line = pending(&h)
        .cut_shown(Side::SectionPlan, Side::Front)
        .unwrap();
    assert!(window.contains(line.a) && window.contains(line.b));
    const HEIGHT: &str = "Height of the section from above";
    for _ in 0..60 {
        if h.get_by_label(HEIGHT).is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    h.run();
    assert!(window.contains_rect(h.get_by_label(HEIGHT).rect()));
}

/// A model whose views take long to draw isn't drawn again at each move of the drag: the line
/// and the length follow the pointer, and the section is cut once it is let go of.
#[test]
fn a_heavy_models_section_is_cut_when_the_drag_ends() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    // (By a clock that says each drawing took a second, whatever it took.)
    let model = h.state_mut().pending_model.as_mut().unwrap();
    let ticks = std::cell::Cell::new(0.0);
    model.set_clock(move || {
        ticks.set(ticks.get() + 1.0);
        ticks.get()
    });
    assert!(model.is_live(), "until it has been seen to be slow");
    tick(&mut h, "From above");
    let line = pending(&h)
        .cut_shown(Side::SectionPlan, Side::Front)
        .unwrap();
    let page = pending(&h).page_shown().expect("a page").clone();
    let from = line.a.lerp(line.b, 0.5);
    let by = egui::vec2(0.0, 14.0);
    drag_from(&mut h, from, by);
    // Held: the line has moved and the length is said; the views are as they were.
    let now = pending(&h)
        .cut_shown(Side::SectionPlan, Side::Front)
        .unwrap();
    assert!((now.a.y - (from.y + by.y)).abs() < 1.5);
    assert!(
        h.query_by_label_contains("Section from above: ").is_some()
            && h.query_by_label_contains("51.5 mm").is_none()
    );
    assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
    assert!(pending(&h).page_shown().expect("a page").items == page.items);
    button(&h, from + by, false);
    h.run();
    assert!(cut_of(&h, Side::SectionPlan) > 0.55);
    assert!(pending(&h).page_shown().expect("a page").items != page.items);
    // And one undo takes it back.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
}

fn pending_mut<'a>(h: &'a mut Harness<'_, DriftApp>) -> &'a mut crate::app::model_ui::PendingModel {
    h.state_mut().pending_model.as_mut().unwrap()
}

/// The level of the bracket, by its height, that a cut from above can be caught on.
fn level_at(h: &mut Harness<'_, DriftApp>, height: f64) -> drift_io::model::Level {
    let levels = pending_mut(h).cut_levels(drift_io::model::Side::SectionPlan);
    let found = levels
        .into_iter()
        .find(|l| (HIGH * (1.0 - l.through) - height).abs() < 1e-3);
    found.unwrap_or_else(|| panic!("nothing at {height}"))
}

/// Move the pointer to `p` with Alt held, for the frame that takes.
fn hover_with_alt(h: &mut Harness<'_, DriftApp>, p: egui::Pos2) {
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    h.hover_at(p);
    h.run_steps(1);
}

/// A cut dragged near a face, a corner or the middle of a hole is caught by it, exactly, and
/// says so; Alt lets it by. The bracket, from above: the top of its base is a face at 14, the
/// rib meets the upright in two corners at 46, and the bore's middle is at 75.
#[test]
fn a_dragged_cut_is_caught_by_a_face_a_corner_and_a_hole() {
    use drift_io::model::{Caught, Side};
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        let theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        h.ctx.set_theme(theme);
        dialog(&mut h, 1.0);
        tick(&mut h, "From above");
        let plan = Side::SectionPlan;
        let said = |h: &Harness<'_, DriftApp>, text: &str| {
            let said = format!("Section from above: {text}");
            assert!(h.query_by_label(&said).is_some(), "{said}");
        };

        // On the sheet. The line is let go of a few points off each: within reach. (Above the
        // top of the base, for the counterbores' floors are just under it.)
        for (height, off, kind, words, png) in [
            (
                46.0,
                3.0,
                Caught::Corner,
                "46 mm above the bottom, at a corner",
                "corner",
            ),
            (
                75.0,
                3.0,
                Caught::Center,
                "75 mm above the bottom, through a center",
                "center",
            ),
            (
                14.0,
                -1.5,
                Caught::Face,
                "14 mm above the bottom, on a face",
                "face",
            ),
        ] {
            let level = level_at(&mut h, height);
            assert_eq!(level.kind, kind);
            let line = pending(&h).cut_shown(plan, Side::Front).unwrap();
            let from = line.a.lerp(line.b, 0.35);
            let now = HIGH * (1.0 - cut_of(&h, plan));
            // (Up the model is up the sheet.)
            let by = egui::vec2(0.0, (now - height) as f32 * line.toward.length() + off);
            drag_from(&mut h, from, by);
            assert_eq!(cut_of(&h, plan), level.through, "exactly on it");
            assert_eq!(pending_mut(&mut h).cut_caught(plan), Some(kind));
            said(&h, words);
            save_png(&format!("drift_ui_model_caught_{png}_{dark}.png"), &mut h);
            button(&h, from + by, false);
            h.run();
            assert_eq!(cut_of(&h, plan), level.through);
        }
        // With Alt held it goes by: where the pointer is, on nothing.
        let face = level_at(&mut h, 14.0);
        let line = pending(&h).cut_shown(plan, Side::Front).unwrap();
        let from = line.a.lerp(line.b, 0.35);
        let by = egui::vec2(0.0, -3.0);
        // (Out and back, so it is a drag: a press that hardly moves is a click.)
        drag_from(&mut h, from, egui::vec2(0.0, -30.0));
        assert_ne!(cut_of(&h, plan), face.through);
        h.hover_at(from + by);
        h.run_steps(1);
        assert_eq!(cut_of(&h, plan), face.through, "caught again, coming back");
        hover_with_alt(&mut h, from + by);
        let free = cut_of(&h, plan);
        assert!(
            free != face.through && (free - face.through).abs() < 0.1,
            "{free}"
        );
        assert_eq!(pending_mut(&mut h).cut_caught(plan), None);
        // Alt let go of, it is caught again in the same drag.
        h.event(Event::ModifiersChanged(EguiModifiers::NONE));
        h.hover_at(from + by);
        h.run_steps(1);
        assert_eq!(cut_of(&h, plan), face.through);
        button(&h, from + by, false);
        h.run();

        // On the model: the handle, let go of 3 points short of the corners' height.
        let corner = level_at(&mut h, 46.0);
        let (at, toward) = pending(&h).handle_shown(plan).unwrap();
        let by = egui::vec2(0.0, toward.y * (46.0 - 14.0) + 3.0);
        drag_from(&mut h, at, by);
        assert_eq!(cut_of(&h, plan), corner.through);
        said(&h, "46 mm above the bottom, at a corner");
        save_png(&format!("drift_ui_model_caught_3d_{dark}.png"), &mut h);
        button(&h, at + by, false);
        h.run();
        // One undo a drag, as ever.
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(cut_of(&h, plan), face.through);
    }
}

/// With the handle held, pointing right at a corner, or at a flat face the cut can lie in, puts
/// the cut there: but only with the pointer well off the handle's own path, so a plain drag
/// along it never jumps.
#[test]
fn a_held_cut_is_aimed_at_a_corner_or_a_face_off_its_path() {
    use drift_io::model::{Caught, Side};
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    tick(&mut h, "From above");
    let plan = Side::SectionPlan;
    let corner = level_at(&mut h, 46.0);
    let top = level_at(&mut h, 14.0);
    let (at, toward) = pending(&h).handle_shown(plan).unwrap();
    // The corners where the rib meets the upright, one each side of the rib: the one that
    // shows from here can be aimed at, the one behind the rib can't.
    let corners: Vec<egui::Pos2> = corner
        .points
        .iter()
        .filter_map(|p| pending(&h).pictured(*p))
        .collect();
    assert_eq!(corners.len(), 2);
    let mut caught = Vec::new();
    for aim in corners {
        assert!((aim.x - at.x).abs() > 40.0, "{aim:?} {at:?}");
        h.hover_at(at);
        h.run();
        button(&h, at, true);
        // First straight up the handle's path to the corner's height on the screen: that is a
        // plain drag, and it goes where the pointer is, not to the corner.
        let level = egui::pos2(at.x, aim.y);
        for k in 1..=8 {
            h.hover_at(at.lerp(level, k as f32 / 8.0));
            h.run_steps(1);
        }
        let dragged = HIGH * (1.0 - cut_of(&h, plan));
        let plain = 51.5 + f64::from((aim.y - at.y) / toward.y);
        assert!(
            (dragged - plain).abs() < 1.0 && (dragged - 46.0).abs() > 4.0,
            "{dragged} {plain}"
        );
        // Then across to the corner itself.
        for k in 1..=8 {
            h.hover_at(level.lerp(aim, k as f32 / 8.0));
            h.run_steps(1);
        }
        let there = cut_of(&h, plan) == corner.through;
        if there {
            let said = "Section from above: 46 mm above the bottom, at a corner";
            assert!(h.query_by_label(said).is_some());
            save_png("drift_ui_model_aim_corner.png", &mut h);
        }
        caught.push(there);
        button(&h, aim, false);
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        h.run();
        assert_eq!(cut_of(&h, plan), 0.5);
    }
    caught.sort();
    assert_eq!(
        caught,
        [false, true],
        "the one that shows, and not the hidden one"
    );
    // On to the top of the base, a flat face the cut can lie in: a point of it that shows,
    // found by what the model says of it when nothing is held.
    let rect = pending(&h).solid_shown();
    // (The first place that is the model's top, from the picture's foot up, is the base's.)
    let mut face = None;
    'found: for j in (1..40).rev() {
        for i in 1..12 {
            let p = rect.min + rect.size() * egui::vec2(i as f32 / 40.0 + 0.1, j as f32 / 40.0);
            h.hover_at(p);
            h.run();
            if h.query_by_label("Click to make the top the front")
                .is_some()
            {
                face = Some(p);
                break 'found;
            }
        }
    }
    let face = face.expect("the base's top") + egui::vec2(0.0, -3.0);
    let (at, _) = pending(&h).handle_shown(plan).unwrap();
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    for k in 1..=8 {
        h.hover_at(at.lerp(face, k as f32 / 8.0));
        h.run_steps(1);
    }
    assert_eq!(cut_of(&h, plan), top.through);
    assert_eq!(pending_mut(&mut h).cut_caught(plan), Some(Caught::Face));
    assert!(
        h.query_by_label("Section from above: 14 mm above the bottom, on a face")
            .is_some()
    );
    save_png("drift_ui_model_aim_face.png", &mut h);
    // With Alt it follows the pointer along its way only.
    hover_with_alt(&mut h, face);
    assert_ne!(cut_of(&h, plan), top.through);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    button(&h, face, false);
    h.run();
    // It was a drag of the cut all along: the model wasn't turned.
    assert!(reset_is_off(&h));
}

/// From the keyboard: Page Up and Page Down in a section's number go to the next thing there
/// is to cut at, and a number typed that is a face's is on the face.
#[test]
fn a_cut_steps_to_the_next_feature_by_keyboard() {
    use drift_io::model::{Caught, Side};
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    tick(&mut h, "From above");
    let plan = Side::SectionPlan;
    const HEIGHT: &str = "Height of the section from above";
    h.hover_at(egui::pos2(2.0, 2.0));
    for _ in 0..60 {
        if h.get_by_label(HEIGHT).is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(h.get_by_label(HEIGHT).is_focused());
    // From the middle (51.5) up: the bore's middle, then nothing more; down again by each.
    for (key, height, kind) in [
        (Key::PageUp, 75.0, Caught::Center),
        (Key::PageUp, 75.0, Caught::Center),
        (Key::PageDown, 46.0, Caught::Corner),
        (Key::PageDown, 14.0, Caught::Face),
        (Key::PageDown, 9.0, Caught::Face),
        (Key::PageDown, 0.0, Caught::Face),
        (Key::PageDown, 0.0, Caught::Face),
        (Key::PageUp, 9.0, Caught::Face),
    ] {
        h.key_press(key);
        h.run();
        let level = level_at(&mut h, height);
        assert_eq!(cut_of(&h, plan), level.through, "{key:?} to {height}");
        assert_eq!(pending_mut(&mut h).cut_caught(plan), Some(kind));
        let field = h.get_by_label(HEIGHT);
        assert!(field.is_focused());
        assert_eq!(field.value().as_deref(), Some(format!("{height}").as_str()));
    }
    save_png("drift_ui_model_caught_keyboard.png", &mut h);
    // The arrows still step by round amounts from there.
    h.key_press(Key::ArrowUp);
    h.run();
    assert!((HIGH * (1.0 - cut_of(&h, plan)) - 9.5).abs() < 1e-9);
    assert_eq!(pending_mut(&mut h).cut_caught(plan), None);
    // Typed: 14 is the top of the base, to the last bit.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.run();
    h.event(egui::Event::Text("1.4 cm".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(cut_of(&h, plan), level_at(&mut h, 14.0).through);
    assert!(
        h.state().pending_model.is_some(),
        "Enter was for the number"
    );
}

/// A section mark as [`section_marks`] says it.
type MarkSeen = (String, DVec2, DVec2, DVec2, (String, String));

/// The section marks in the drawing: for each, the name of the view it is linked to, its ends,
/// the way it looks, and what its flags read.
fn section_marks(h: &Harness<'_, DriftApp>) -> Vec<MarkSeen> {
    let doc = &h.state().drawing.editor.doc;
    let mut marks = Vec::new();
    for (_, a) in doc.annotations() {
        let drift_core::Annotation::Section {
            a: from,
            b: to,
            flip,
            view,
            ..
        } = a
        else {
            continue;
        };
        let name = doc.view(view.expect("linked")).unwrap().name.clone();
        let look = (*to - *from).normalize().perp() * if *flip { -1.0 } else { 1.0 };
        let reads = crate::notes::mark_reference(doc, a).unwrap();
        marks.push((name, *from, *to, look, reads));
    }
    marks.sort_by(|a, b| a.0.cmp(&b.0));
    marks
}

/// Each section gets a real section mark on the sheet that is made: across the view one would
/// look for it in, at the cut, looking the way the section does, and reading the section's own
/// view's number and sheet. All in the one undo step.
#[test]
fn each_section_gets_its_mark_on_the_sheet() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    for label in ["From the front", "From the right", "From above"] {
        tick(&mut h, label);
    }
    // Cut somewhere that isn't the middle, so which way is which shows: 20 in from the front,
    // 30 in from the right, 14 up.
    let options = &mut pending_mut(&mut h).options;
    options.cuts.insert(Side::SectionFront, 20.0 / 80.0);
    options.cuts.insert(Side::SectionSide, 30.0 / 120.0);
    options.cuts.insert(Side::SectionPlan, 1.0 - 14.0 / 103.0);
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run();
    // In the dialog the mark's own view has no second line over it, and the others have theirs.
    let shown = |h: &Harness<'_, DriftApp>, side, view| pending(h).cut_shown(side, view).unwrap();
    assert!(shown(&h, Side::SectionPlan, Side::Front).marked);
    assert!(!shown(&h, Side::SectionPlan, Side::Right).marked);
    assert!(shown(&h, Side::SectionFront, Side::Top).marked);
    assert!(shown(&h, Side::SectionSide, Side::Top).marked);
    assert!(!shown(&h, Side::SectionSide, Side::Front).marked);
    save_png("drift_ui_model_marks_dialog.png", &mut h);
    let page = pending(&h).page_shown().expect("a page").clone();
    h.get_by_label("Draw views").click();
    h.run_steps(5);
    save_png("drift_ui_model_marks_sheet.png", &mut h);
    // What is made is what was shown, marks and all.
    let (id, sheet) = h.state().drawing.editor.doc.sheets().next().unwrap();
    let sheet = sheet.clone();
    let painter = h.ctx.debug_painter();
    let made = h.state_mut().sheet_page(&painter, id, &sheet);
    assert_eq!(page.items, made.items);

    let doc = &h.state().drawing.editor.doc;
    // What each view draws, by all of its curves: the model's box as it sees it. (Its crop
    // is wider where it holds a mark's flags, and not evenly.)
    let crop = |name: &str| {
        let (_, view) = doc.views().find(|(_, v)| v.name == name).expect(name);
        view.crop()
    };
    let drawn = |name: &str| {
        let crop = crop(name);
        let mut all = drift_core::Bounds::EMPTY;
        for (id, _) in doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            let b = doc.shape(id).unwrap().bounds();
            if b.min.cmpge(crop.min).all() && b.max.cmple(crop.max).all() {
                all.include(b.min);
                all.include(b.max);
            }
        }
        all
    };
    let (top, front) = (drawn("Top"), drawn("Front"));
    assert!((top.size() - DVec2::new(120.0, 80.0)).abs().max_element() < 1e-6);
    assert!(
        (front.size() - DVec2::new(120.0, 103.0))
            .abs()
            .max_element()
            < 1e-6
    );
    let marks = section_marks(&h);
    let names: Vec<&str> = marks.iter().map(|m| m.0.as_str()).collect();
    assert_eq!(
        names,
        [
            "Section, from above",
            "Section, from the front",
            "Section, from the right"
        ]
    );
    for (name, a, b, look, reads) in &marks {
        // Each reads its own view's number, and the sheet's.
        let (id, _) = doc.views().find(|(_, v)| &v.name == name).unwrap();
        assert_eq!(
            Some(reads.clone()),
            doc.view_reference_at(id, None),
            "{name}"
        );
        assert_eq!(reads.1, "A-101");
        let (across, at, level) = match name.as_str() {
            // 14 above the foot of the front view, level, looking down.
            "Section, from above" => (front, front.center().y - 51.5 + 14.0, true),
            // The top view has the model's front at its foot: 20 up from it, looking up the
            // sheet, to the back.
            "Section, from the front" => (top, top.center().y - 40.0 + 20.0, true),
            // And its right on the right: 30 in from that, looking left.
            _ => (top, top.center().x + 60.0 - 30.0, false),
        };
        let want = match name.as_str() {
            "Section, from above" => DVec2::NEG_Y,
            "Section, from the front" => DVec2::Y,
            _ => DVec2::NEG_X,
        };
        assert!(look.distance(want) < 1e-9, "{name} looks {look}");
        if level {
            assert!((a.y - at).abs() < 1e-9 && (b.y - at).abs() < 1e-9, "{name}");
        } else {
            assert!((a.x - at).abs() < 1e-9 && (b.x - at).abs() < 1e-9, "{name}");
        }
        // Whole within the view it is across.
        let _ = across;
        let held = if name.ends_with("above") {
            crop("Front")
        } else {
            crop("Top")
        };
        let within = |p: &DVec2| p.cmpge(held.min).all() && p.cmple(held.max).all();
        assert!(within(a) && within(b), "{name}");
    }
    // One undo takes the marks with the rest.
    h.state_mut().drawing.editor.undo();
    h.run_steps(2);
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 0);
}

/// The mark goes in another view that sees the cut edge-on where the likeliest isn't drawn, and
/// nowhere if none does. With no sheet the marks are in the model all the same, linked, and
/// read as any mark does whose view is on no sheet yet.
#[test]
fn a_sections_mark_goes_where_there_is_a_view_for_it() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    let draw = |h: &mut Harness<'_, DriftApp>, sides: &[Side], sheet: bool| {
        dialog(h, 1.0);
        let model = pending_mut(h);
        model.options.sides = sides.iter().copied().collect();
        model.sheet = sheet;
        h.run();
        h.get_by_label("Draw views").click();
        h.run_steps(5);
        let marks = section_marks(h);
        h.state_mut().drawing.editor.undo();
        h.run_steps(2);
        assert_eq!(h.state().drawing.editor.doc.annotations().count(), 0);
        marks
    };
    // No top view: the section from the front is marked on the right view, upright.
    let marks = draw(
        &mut h,
        &[Side::Front, Side::Right, Side::SectionFront],
        true,
    );
    assert_eq!(marks.len(), 1);
    let (_, a, b, look, _) = &marks[0];
    assert!((a.x - b.x).abs() < 1e-9, "upright");
    // (Seen from the right the front is on the left: it looks to the right, to the back.)
    assert!(look.distance(DVec2::X) < 1e-9, "{look}");
    // Only views that see it flat on, or none: no mark.
    for sides in [
        &[Side::Front, Side::Isometric, Side::SectionFront][..],
        &[Side::SectionPlan][..],
        &[Side::SectionPlan, Side::SectionFront][..],
    ] {
        assert!(draw(&mut h, sides, true).is_empty(), "{sides:?}");
    }
    // No sheet: the mark is drawn in the model, linked to its view, which is on no sheet.
    let marks = draw(&mut h, &[Side::Front, Side::SectionPlan], false);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].4, ("–".to_owned(), "–".to_owned()));
}

/// A finger down at `at`: what a touchscreen sends.
fn touch(h: &Harness<'_, DriftApp>, phase: egui::TouchPhase, at: egui::Pos2) {
    h.event(Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos: at,
        force: None,
    });
}

/// A finger put down at `from` and dragged `by`, in ten steps, and still down.
fn finger_drag(h: &mut Harness<'_, DriftApp>, from: egui::Pos2, by: egui::Vec2) {
    touch(h, egui::TouchPhase::Start, from);
    h.hover_at(from);
    button(h, from, true);
    h.run_steps(1);
    for k in 1..=10 {
        let p = from + by * (k as f32 / 10.0);
        touch(h, egui::TouchPhase::Move, p);
        h.hover_at(p);
        h.run_steps(1);
    }
}

/// And lifted, at `at`.
fn finger_up(h: &mut Harness<'_, DriftApp>, at: egui::Pos2) {
    touch(h, egui::TouchPhase::End, at);
    h.input_mut().events.extend([
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: EguiModifiers::NONE,
        },
        Event::PointerGone,
    ]);
    h.run();
}

/// A finger moves a cut as a mouse does, and reaches it from further off: the handle on the
/// model from 22 points away, the line on the sheet from 11. A mouse that far off turns the
/// model, or does nothing.
#[test]
fn a_cut_is_dragged_by_a_finger_from_further_off() {
    use drift_io::model::Side;
    let plan = Side::SectionPlan;
    for finger in [false, true] {
        let Some(mut h) = harness() else { return };
        dialog(&mut h, 1.0);
        tick(&mut h, "From above");
        h.event(Event::PointerGone);
        h.run();
        if finger {
            // (Reaches are for the screen it is: known for one that is touched once touched.)
            let off = egui::pos2(3.0, 3.0);
            touch(&h, egui::TouchPhase::Start, off);
            touch(&h, egui::TouchPhase::End, off);
            h.run();
        }
        let drag = |h: &mut Harness<'_, DriftApp>, from: egui::Pos2, by: egui::Vec2| {
            if finger {
                finger_drag(h, from, by);
                finger_up(h, from + by);
            } else {
                drag_from(h, from, by);
                button(h, from + by, false);
                h.run();
            }
        };
        // The handle, from 22 points to its right: up by what 20 mm is.
        let (at, toward) = pending(&h).handle_shown(plan).unwrap();
        drag(
            &mut h,
            at + egui::vec2(22.0, 0.0),
            egui::vec2(0.0, toward.y * 20.0),
        );
        let height = HIGH * (1.0 - cut_of(&h, plan));
        if finger {
            assert!((height - 71.5).abs() <= 1.0, "{height}");
            assert!(reset_is_off(&h), "the model wasn't turned");
        } else {
            assert_eq!(height, 51.5, "a mouse isn't on it from there");
            assert!(!reset_is_off(&h), "and turned the model");
            h.get_by_label("Reset").click();
            h.run();
        }
        // The line on the sheet, from 11 points under it: down by 20 points.
        let before = cut_of(&h, plan);
        let line = pending(&h).cut_shown(plan, Side::Right).unwrap();
        let from = line.a.lerp(line.b, 0.5) + egui::vec2(0.0, 11.0);
        drag(&mut h, from, egui::vec2(0.0, 20.0));
        if finger {
            assert!(cut_of(&h, plan) > before + 0.1, "lower");
            save_png("drift_ui_model_touch.png", &mut h);
        } else {
            assert_eq!(cut_of(&h, plan), before);
        }
        assert!(size_said(&h, "120 × 80 × 103"), "no face was clicked by it");
    }
}

/// A finger dragged over the sheet, away from any cut's line, scrolls the dialog, as it does
/// over the options: the sheet doesn't hold on to it.
#[test]
fn a_finger_dragged_on_the_sheet_scrolls_the_dialog() {
    use drift_io::model::Side;
    let Some(mut h) = harness_sized(480.0, 360.0) else {
        return;
    };
    dialog(&mut h, 1.0);
    pending_mut(&mut h).options.sides.insert(Side::SectionPlan);
    h.run();
    let sheet = pending(&h).view_shown(Side::Isometric).unwrap();
    let line = pending(&h)
        .cut_shown(Side::SectionPlan, Side::Front)
        .unwrap();
    // (Clear of the line: over the isometric view, which has none.)
    let from = sheet.center();
    assert!((from.y - line.a.y).abs() > 20.0 || (from.x - line.a.x).abs() > 20.0);
    let top = |h: &Harness<'_, DriftApp>| pending(h).solid_shown().top();
    let before = top(&h);
    finger_drag(&mut h, from, egui::vec2(0.0, -60.0));
    finger_up(&mut h, from + egui::vec2(0.0, -60.0));
    h.run();
    assert!(top(&h) < before - 30.0, "{} from {before}", top(&h));
    assert_eq!(cut_of(&h, Side::SectionPlan), 0.5);
    assert!(size_said(&h, "120 × 80 × 103"));
}

/// The rim of the current cut's pane, where it shows clear of the model, has hold of the cut
/// too: a far larger thing to grab than the handle. Inside the pane, and over the model, a
/// drag still turns the model.
#[test]
fn the_rim_of_the_pane_moves_the_cut_and_inside_it_the_model_turns() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    tick(&mut h, "From above");
    let plan = Side::SectionPlan;
    let (at, toward) = pending(&h).handle_shown(plan).unwrap();
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run();
    let rim = pending(&h).rim_shown();
    // A place on it well away from the handle.
    let far = rim.iter().copied().filter(|p| p.distance(at) > 80.0);
    let from = far
        .max_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
        .expect("a rim that shows");
    h.hover_at(from);
    h.run();
    assert_eq!(cursor(&h), egui::CursorIcon::ResizeVertical);
    assert!(
        h.query_by_label("Drag to move the section from above")
            .is_some()
    );
    save_png("drift_ui_model_rim_hover.png", &mut h);
    let by = egui::vec2(0.0, toward.y * 20.0);
    drag_from(&mut h, from, by);
    let height = HIGH * (1.0 - cut_of(&h, plan));
    assert!((height - 71.5).abs() <= 1.0, "{height}");
    button(&h, from + by, false);
    h.run();
    assert!(reset_is_off(&h), "the model wasn't turned");
    // Over the model's own middle, though the pane goes through there, a drag turns it.
    let cut = cut_of(&h, plan);
    drag_model(&mut h, egui::vec2(60.0, 10.0));
    assert_eq!(cut_of(&h, plan), cut);
    assert!(!reset_is_off(&h));
}

/// In feet and inches: lengths are said that way, a drag stops at round ones of them, and a
/// face still catches it. The bracket as a file in inches: 10 ft long, 8 ft 7 in high.
#[test]
fn a_cut_is_dragged_and_caught_in_feet_and_inches() {
    use drift_core::Units;
    use drift_io::model::{Caught, Side};
    let Some(mut h) = harness() else { return };
    let doc = &mut h.state_mut().drawing.editor.doc;
    doc.set_units(Units::architectural());
    dialog(&mut h, 25.4);
    let size = h.get_by_label_contains("(wide × deep × high)");
    let size = egui_kittest::kittest::NodeT::accesskit_node(&size);
    let size = size.label().or(size.value());
    assert_eq!(
        size.as_deref(),
        Some("10'-0\" × 6'-8\" × 8'-7\" (wide × deep × high)")
    );
    tick(&mut h, "From above");
    let plan = Side::SectionPlan;
    let high = HIGH * 25.4;
    let line = pending(&h).cut_shown(plan, Side::Front).unwrap();
    let from = line.a.lerp(line.b, 0.35);
    // Up the sheet by what 9 in is: about 5 ft, between the rib's corners and the bore's
    // middle and in reach of neither.
    let by = egui::vec2(0.0, -9.0 * 25.4 * line.toward.length());
    drag_from(&mut h, from, by);
    let height = high * (1.0 - cut_of(&h, plan));
    assert_eq!(pending_mut(&mut h).cut_caught(plan), None);
    // A whole number of inches, said in feet and inches.
    let inches = height / 25.4;
    // (To what the file's 32-bit numbers make of the model's height.)
    assert!((inches - inches.round()).abs() < 1e-5, "{inches} in");
    assert!((56.0..65.0).contains(&inches), "{inches} in");
    let length = format!("{}'-{}\"", (inches / 12.0).floor(), inches.round() % 12.0);
    assert_eq!(length, Units::architectural().format_length(height));
    let said = format!("Section from above: {length} above the bottom");
    assert!(h.query_by_label(&said).is_some(), "{said}");
    save_png("drift_ui_model_feet.png", &mut h);
    button(&h, from + by, false);
    h.run();
    // Down to near the top of the base, 14 in up: caught, and said so.
    let level = level_at_of(&mut h, plan, 14.0 * 25.4, high);
    let line = pending(&h).cut_shown(plan, Side::Front).unwrap();
    let from = line.a.lerp(line.b, 0.35);
    let by = egui::vec2(
        0.0,
        (height - 14.0 * 25.4) as f32 * line.toward.length() - 1.5,
    );
    drag_from(&mut h, from, by);
    assert_eq!(cut_of(&h, plan), level.through);
    assert_eq!(level.kind, Caught::Face);
    let said = "Section from above: 1'-2\" above the bottom, on a face";
    assert!(h.query_by_label(said).is_some());
    button(&h, from + by, false);
    h.run();
    let field = h.get_by_label("Height of the section from above");
    assert_eq!(field.value().as_deref(), Some("1'-2\""));
}

/// The level at a length of the way a section moves, in a model `whole` deep that way.
fn level_at_of(
    h: &mut Harness<'_, DriftApp>,
    side: drift_io::model::Side,
    length: f64,
    whole: f64,
) -> drift_io::model::Level {
    let levels = pending_mut(h).cut_levels(side);
    let plan = side == drift_io::model::Side::SectionPlan;
    let of = |l: &drift_io::model::Level| whole * if plan { 1.0 - l.through } else { l.through };
    let found = levels.into_iter().find(|l| (of(l) - length).abs() < 1e-3);
    found.unwrap_or_else(|| panic!("nothing at {length}"))
}

/// A model turned askew, by making its rib's slope the front: the cut is dragged in both
/// pictures as it is in one that stands square, is caught by what is square to its way now,
/// and what is drawn is what was shown.
#[test]
fn a_cut_is_dragged_on_a_model_turned_to_a_slant() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    let options = &mut pending_mut(&mut h).options;
    options.sides = [Side::Top].into();
    h.run();
    // The rib's slope, found in the top view as it is elsewhere, and made the front.
    let mut slope = None;
    'found: for i in 0..20 {
        for j in 0..20 {
            let by = egui::vec2(i as f32 / 20.0 - 0.475, j as f32 / 20.0 - 0.475);
            let p = on_view(&h, Side::Top, by);
            h.hover_at(p);
            h.run();
            if h.query_by_label("Click to make this slanted face the front")
                .is_some()
            {
                slope = Some(p);
                break 'found;
            }
        }
    }
    let p = slope.expect("the rib's slope");
    h.drag_at(p);
    h.drop_at(p);
    h.run();
    let model = pending_mut(&mut h);
    assert!(!model.options.turn.is_square(), "askew");
    model.options.sides = [Side::Front, Side::Top, Side::Right, Side::SectionFront].into();
    h.run_steps(12);
    h.run();
    let front = Side::SectionFront;
    let size = pending_mut(&mut h).views().as_ref().unwrap().size;
    // The slope is the front now: a face square to the way the section from the front moves,
    // and the nearest thing to the looker bar the corners of the base.
    let levels = pending_mut(&mut h).cut_levels(front);
    let faces: Vec<f64> = levels
        .iter()
        .filter(|l| l.kind == drift_io::model::Caught::Face)
        .map(|l| size.y * l.through)
        .collect();
    assert!(!faces.is_empty(), "the slope itself: {levels:?}");
    // On the model: the handle moves along the way to the looker as that is on the screen now.
    let (at, toward) = pending(&h).handle_shown(front).expect("a handle");
    let way = toward.normalized();
    assert!(
        way.x.abs() > 0.05 && way.y.abs() > 0.05,
        "askew on the screen: {way:?}"
    );
    assert!(matches!(
        {
            h.hover_at(at);
            h.run();
            cursor(&h)
        },
        egui::CursorIcon::ResizeNeSw | egui::CursorIcon::ResizeNwSe
    ));
    let before = cut_of(&h, front);
    // 15 mm further in: away from the looker. (With Alt, to see the mapping by itself.)
    let by = -toward * 15.0;
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    for k in 1..=10 {
        hover_with_alt(&mut h, at + by * (k as f32 / 10.0));
    }
    let moved = (cut_of(&h, front) - before) * size.y;
    assert!((moved - 15.0).abs() < 0.2, "{moved}");
    let (now, _) = pending(&h).handle_shown(front).unwrap();
    assert!(
        now.distance(at + by) < 1.5,
        "the handle went with the pointer"
    );
    save_png("drift_ui_model_slanted_cut.png", &mut h);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    button(&h, at + by, false);
    h.run();
    // On the sheet: its line across the top view, level; dragged up the sheet it goes further
    // in, by as much.
    let line = pending(&h).cut_shown(front, Side::Top).expect("a line");
    assert!((line.a.y - line.b.y).abs() < 0.01);
    let from = line.a.lerp(line.b, 0.4);
    let before = cut_of(&h, front);
    let by = egui::vec2(0.0, -12.0);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    for k in 1..=10 {
        hover_with_alt(&mut h, from + by * (k as f32 / 10.0));
    }
    let moved = (cut_of(&h, front) - before) * size.y;
    let want = 12.0 / f64::from(line.toward.length());
    assert!(
        (moved - want).abs() < want * 0.02 + 0.05,
        "{moved} for {want}"
    );
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    button(&h, from + by, false);
    h.run();
    // Page Down from there is on a level, to the last bit, in a frame that is askew.
    const DEPTH: &str = "Depth of the section from the front";
    h.hover_at(egui::pos2(2.0, 2.0));
    for _ in 0..60 {
        if h.get_by_label(DEPTH).is_focused() {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    h.key_press(Key::PageDown);
    h.run();
    assert!(pending_mut(&mut h).cut_caught(front).is_some());
    // What is drawn is what was shown.
    let shown = pending(&h).page_shown().expect("a page").clone();
    h.get_by_label("Draw views").click();
    h.run();
    let (id, sheet) = h.state().drawing.editor.doc.sheets().next().unwrap();
    let sheet = sheet.clone();
    let painter = h.ctx.debug_painter();
    let made = h.state_mut().sheet_page(&painter, id, &sheet);
    assert_eq!(shown.items, made.items);
    assert_eq!(section_marks(&h).len(), 1);
}

/// A turned part of 22 steps, 1,200 points round, as an STL file: 108,000 triangles and more,
/// every one on a curved wall or a ring.
fn heavy_stl() -> Vec<u8> {
    let (steps, round) = (22u32, 1200u32);
    let radius = |k: u32| 30.0 + 12.0 * (f64::from(k) * 0.9).sin();
    // Its profile, up one side: out along the foot, up each step, in along the top.
    let mut profile = vec![(0.0, 0.0)];
    for k in 0..steps {
        profile.push((radius(k), f64::from(k) * 5.0));
        profile.push((radius(k), f64::from(k + 1) * 5.0));
    }
    profile.push((0.0, f64::from(steps) * 5.0));
    let at = |(r, z): (f64, f64), i: u32| {
        let turn = std::f64::consts::TAU * f64::from(i % round) / f64::from(round);
        [(r * turn.cos()) as f32, (r * turn.sin()) as f32, z as f32]
    };
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    for w in profile.windows(2) {
        for i in 0..round {
            let (a, b, c, d) = (at(w[0], i), at(w[0], i + 1), at(w[1], i + 1), at(w[1], i));
            if w[0].0 > 0.0 {
                triangles.push([a, b, c]);
            }
            if w[1].0 > 0.0 {
                triangles.push([a, c, d]);
            }
        }
    }
    let mut stl = vec![0u8; 80];
    stl.extend((triangles.len() as u32).to_le_bytes());
    for t in &triangles {
        stl.extend([0u8; 12]);
        for v in t.iter().flatten() {
            stl.extend(v.to_le_bytes());
        }
        stl.extend([0u8; 2]);
    }
    assert!(triangles.len() > 100_000, "{}", triangles.len());
    stl
}

/// A really heavy model (over 100,000 triangles, all curved), by a clock that says what a
/// slow machine's would: each drawing of its views takes half a second. Dragged, its cut's line
/// and length follow the pointer and its views wait; let go of, they are drawn once. And by a
/// clock that says they are quick, the same model is cut afresh as it is dragged.
#[test]
fn a_heavy_model_is_cut_when_the_drag_ends_by_how_long_it_took_to_draw() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    let stl = heavy_stl();
    let plan = Side::SectionPlan;
    for slow in [true, false] {
        h.state_mut().begin_model("turned.stl", &stl, None, 0.0);
        let model = pending_mut(&mut h);
        model.options.sides = [Side::Front, plan].into();
        model.options.hidden = false;
        // Each reading of the clock is a quarter of a second after the last: a drawing, timed
        // by two of them, took that. Or no time at all.
        let ticks = std::cell::Cell::new(0.0);
        model.set_clock(move || {
            ticks.set(ticks.get() + if slow { 0.25 } else { 0.0 });
            ticks.get()
        });
        h.run();
        assert_eq!(pending(&h).is_live(), !slow);
        let page = pending(&h).page_shown().expect("a page").clone();
        let line = pending(&h).cut_shown(plan, Side::Front).expect("a line");
        let from = line.a.lerp(line.b, 0.5);
        // (With Alt, so nothing catches it: this is about when it is drawn.)
        let by = egui::vec2(0.0, 17.0);
        h.hover_at(from);
        h.run();
        button(&h, from, true);
        for k in 1..=4 {
            hover_with_alt(&mut h, from + by * (k as f32 / 4.0));
        }
        // The line is with the pointer and the length is said, either way.
        let now = pending(&h).cut_shown(plan, Side::Front).unwrap();
        assert!((now.a.y - (from.y + by.y)).abs() < 1.5);
        assert!(h.query_by_label_contains("Section from above: ").is_some());
        let drawn = pending(&h).page_shown().expect("a page").items != page.items;
        assert_eq!(drawn, !slow, "drawn again while held");
        assert_eq!(cut_of(&h, plan) != 0.5, !slow);
        if slow {
            save_png("drift_ui_model_heavy_held.png", &mut h);
        }
        h.event(Event::ModifiersChanged(EguiModifiers::NONE));
        button(&h, from + by, false);
        h.run();
        assert!(cut_of(&h, plan) > 0.5);
        assert!(pending(&h).page_shown().expect("a page").items != page.items);
        h.get_by_label("Cancel").click();
        h.run();
    }
}

/// All that is drawn of each section mark in the drawing, as a sheet draws it in the view the
/// mark is across (flags, cutting line, and what is written by them), with that view's crop:
/// both in the model's millimetres.
fn marks_drawn(h: &Harness<'_, DriftApp>) -> Vec<(drift_core::Bounds, drift_core::Bounds)> {
    use crate::notes::Mark;
    let doc = &h.state().drawing.editor.doc;
    let painter = h.ctx.debug_painter();
    let mut out = Vec::new();
    for (id, a) in doc.annotations() {
        let drift_core::Annotation::Section { a, b, view, .. } = a else {
            continue;
        };
        // The view it is across: the one its line's middle is in, not the one it is of.
        let middle = (*a + *b) * 0.5;
        let holds =
            |crop: drift_core::Bounds| middle.cmpge(crop.min).all() && middle.cmple(crop.max).all();
        let mut across = doc
            .views()
            .filter(|(v, held)| Some(*v) != *view && holds(held.crop()));
        let (_, held) = across.next().expect("a view it is across");
        assert!(held.notes, "which shows its notes");
        let crop = held.crop();
        // A page's points for that view, as a sheet lays its marks out.
        let map = crate::overlay::ScreenMap {
            rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(4000.0, 4000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: crop.center(),
                scale: f64::from(crate::annotations::PT_PER_MM) / held.scale,
            },
        };
        let space = crate::annotations::AnnoSpace::sheet(&map, held.scale);
        let laid = crate::notes::layout_annotations(&painter, doc, &space);
        let layout = laid.into_iter().find(|l| l.id == id).expect("laid out");
        let mut drawn = drift_core::Bounds::EMPTY;
        let mut flags = 0;
        for mark in &layout.marks {
            let points: Vec<egui::Pos2> = match mark {
                Mark::Stroke(p) | Mark::Solid(p) => p.clone(),
                Mark::Band { outer, .. } => outer.clone(),
                Mark::Text(t, _) | Mark::PaperText(t, _) => {
                    vec![
                        t.rect.min,
                        t.rect.max,
                        t.rect.left_bottom(),
                        t.rect.right_top(),
                    ]
                }
            };
            flags += usize::from(matches!(mark, Mark::Solid(p) if p.len() > 10))
                + usize::from(matches!(mark, Mark::Band { .. }));
            for p in points {
                drawn.include(map.to_world(p));
            }
        }
        assert_eq!(flags, 2, "a flag at each end");
        out.push((drawn, crop));
    }
    out
}

/// Every section mark is whole on the sheet: its flags, and what is written by them, are
/// inside the crop of the view they are across. In each of the three mark styles, for a small
/// part (drawn larger than life), the bracket and a large one, with every view and section on
/// and with few. And no view shows anything of another for it.
#[test]
fn section_marks_are_whole_within_their_views() {
    use drift_core::MarkStyle;
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    let few = [Side::Front, Side::Top, Side::Right, Side::Isometric]
        .into_iter()
        .chain([Side::SectionFront, Side::SectionSide, Side::SectionPlan]);
    let few: Vec<Side> = few.collect();
    for style in MarkStyle::ALL {
        for (size, sides) in [
            (0.25, &few[..]),
            (1.0, &few[..]),
            (1.0, &Side::ALL[..]),
            (40.0, &few[..]),
            (40.0, &Side::ALL[..]),
        ] {
            let doc = &mut h.state_mut().drawing.editor.doc;
            let mut drafting = doc.draft_style();
            drafting.mark = style;
            doc.set_draft_style(drafting);
            dialog(&mut h, size);
            let options = &mut pending_mut(&mut h).options;
            options.sides = sides.iter().copied().collect();
            // (Near the model's sides, where a flag's wedge reaches past it.)
            options.cuts.insert(Side::SectionFront, 0.04);
            options.cuts.insert(Side::SectionSide, 0.97);
            options.cuts.insert(Side::SectionPlan, 0.5);
            h.run();
            h.state_mut().drawing.import_report = None;
            h.get_by_label("Draw views").click();
            h.run_steps(5);
            let what = format!("{style:?} at {size} with {} views", sides.len());
            let scale = h.state().drawing.editor.doc.draft_style().scale;
            let marks = marks_drawn(&h);
            // All three, but where the views are too small on the paper for a mark's flags
            // to be whole in any of them: all ten views on one sheet, in the style that
            // writes the sheet's number out beside each flag. Those are left out, and the
            // import says so.
            let left_out = 3 - marks.len();
            let notes = h.state().drawing.import_report.as_ref();
            let said = notes.map_or(0, |r| {
                let about = |n: &&String| n.contains("its section mark was left out");
                r.notes.iter().filter(about).count()
            });
            assert_eq!(said, left_out, "{what}");
            let crowded = style == MarkStyle::Caption && sides.len() == Side::ALL.len();
            assert!(left_out == 0 || crowded, "{what}: {} marks", marks.len());
            assert!(!marks.is_empty(), "{what}");
            for (drawn, crop) in &marks {
                let slack = scale * 1e-3;
                assert!(
                    drawn.min.cmpge(crop.min - slack).all()
                        && drawn.max.cmple(crop.max + slack).all(),
                    "{what} (1:{scale}): {drawn:?} in {crop:?}"
                );
            }
            // No view's crop reaches what another draws.
            // (Each curve is in one view's crop and no other's, though some are wider now.)
            let doc = &h.state().drawing.editor.doc;
            let crops: Vec<drift_core::Bounds> = doc.views().map(|(_, v)| v.crop()).collect();
            for (id, e) in doc.iter().filter(|(_, e)| !e.kind.is_point()) {
                let b = doc.shape(id).unwrap().bounds();
                let touches =
                    |c: &&drift_core::Bounds| b.min.cmple(c.max).all() && b.max.cmpge(c.min).all();
                let _ = e;
                assert_eq!(crops.iter().filter(touches).count(), 1, "{what}");
            }
            // Nor any of a mark across another, which would go with it when it is moved.
            for (drawn, own) in &marks {
                let slack = scale * 1e-3;
                for crop in crops.iter().filter(|c| *c != own) {
                    let shared = drawn.max.min(crop.max) - drawn.min.max(crop.min);
                    assert!(
                        shared.min_element() <= slack,
                        "{what}: {drawn:?} shows in {crop:?} too"
                    );
                }
            }
            if style == MarkStyle::Solid && sides.len() == few.len() && size == 1.0 {
                save_png("drift_ui_model_marks_sheet.png", &mut h);
            }
            h.state_mut().drawing.editor.undo();
            h.run_steps(2);
            assert_eq!(h.state().drawing.editor.doc.views().count(), 0, "{what}");
        }
    }
}

/// The options stay where they are as warnings, sections and the scroll bar come and go.
#[test]
fn the_section_fields_stay_put() {
    const DEPTH: &str = "Depth of the section from the front";
    for (w, tall) in [(1280.0, 800.0), (1024.0, 600.0), (690.0, 700.0)] {
        let Some(mut h) = harness_sized(w, tall) else {
            return;
        };
        dialog(&mut h, 1.0);
        pending_mut(&mut h).options.sides = drift_io::model::Side::ALL.into();
        h.run();
        let at = |h: &Harness<'_, DriftApp>| h.get_by_label(DEPTH).rect();
        // As tall as it gets: with the question about the unit.
        let unit = pending(&h).options.unit_mm;
        pending_mut(&mut h).options.unit_mm = unit * 0.001;
        h.run();
        assert!(h.query_by_label_contains("Is the file in").is_some());
        let before = at(&h);
        let step = |h: &mut Harness<'_, DriftApp>, what: &str| {
            for frame in 0..6 {
                h.run_steps(1);
                assert_eq!(at(h), before, "{w} x {tall}: {what}, frame {frame}");
            }
        };
        // (The question is above the sections in one column, and moves them as it goes.)
        if w > 700.0 {
            pending_mut(&mut h).options.unit_mm = unit;
            step(&mut h, "the question about the unit went");
            assert!(h.query_by_label_contains("Is the file in").is_none());
        }
        pending_mut(&mut h)
            .options
            .sides
            .remove(&drift_io::model::Side::SectionSide);
        step(&mut h, "a section less");
        h.get_by_label("Turn clockwise").click();
        step(&mut h, "the model turned");
    }
}

/// A shorter window scrolls the dialog: the bar takes no width from the options, whose columns
/// are the same on every frame.
#[test]
fn the_dialogs_scroll_bar_moves_nothing_sideways() {
    for w in [1280.0, 690.0] {
        let Some(mut h) = harness_sized(w, 1300.0) else {
            return;
        };
        dialog(&mut h, 1.0);
        let bars = |h: &Harness<'_, DriftApp>| {
            let cancel = h.get_by_label("Cancel").rect();
            h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ScrollBar))
                .filter(|n| (n.rect().right() - cancel.right()).abs() < 12.0)
                .count()
        };
        let at = |h: &Harness<'_, DriftApp>| h.get_by_label("Hidden lines").rect().x_range();
        let (before, none) = (at(&h), bars(&h));
        assert_eq!(none, 0, "all of it shows at {w} wide");
        h.set_size(egui::vec2(w, 520.0));
        for frame in 0..12 {
            h.run_steps(1);
            assert_eq!(at(&h), before, "{w} wide, frame {frame}");
        }
        assert!(bars(&h) > 0, "it scrolls");
    }
}

/// A warning that comes as a cut is dragged leaves the options where they were, the first time
/// too: it is under them.
#[test]
fn a_warning_about_a_cut_moves_nothing() {
    use drift_io::model::Side;
    const DEPTH: &str = "Depth of the section from the front";
    let Some(mut h) = harness_sized(1920.0, 1080.0) else {
        return;
    };
    // The bracket without a facet that only a cut toward its back goes through.
    let mut stl = BRACKET.to_vec();
    let facets = (stl.len() - 84) / 50;
    let facet = 84 + 56 * 50;
    stl.drain(facet..facet + 50);
    stl[80..84].copy_from_slice(&u32::try_from(facets - 1).unwrap().to_le_bytes());
    h.state_mut().begin_model("bracket.stl", &stl, None, 0.0);
    h.run();
    pending_mut(&mut h).options.sides = [Side::Front, Side::SectionFront].into();
    h.run();
    let gaps = |h: &Harness<'_, DriftApp>| h.query_by_label_contains("has gaps").is_some();
    assert!(!gaps(&h), "none where it cuts to begin with");
    let mut seen = Vec::new();
    let before = h.get_by_label(DEPTH).rect();
    for k in 0..=20 {
        pending_mut(&mut h)
            .options
            .cuts
            .insert(Side::SectionFront, f64::from(k) / 20.0);
        for frame in 0..3 {
            h.run_steps(1);
            assert_eq!(h.get_by_label(DEPTH).rect(), before, "{k}, frame {frame}");
        }
        seen.push(gaps(&h));
    }
    assert!(seen.contains(&true) && seen.contains(&false), "{seen:?}");
}

/// A house of four objects in three materials, 120 × 50 × 50: a slab, two walls and a roof.
fn house() -> String {
    let mut text = String::new();
    for (i, (name, material, [w, s, foot], [e, n, top])) in [
        ("Slab", "Concrete", [0, 0, 0], [100, 40, 10]),
        ("Wall left", "Brick", [5, 0, 10], [15, 40, 40]),
        ("Wall right", "Brick", [85, 0, 10], [95, 40, 40]),
        ("Roof", "Tile", [-10, -5, 40], [110, 45, 50]),
    ]
    .into_iter()
    .enumerate()
    {
        text.push_str(&format!("o {name}\n"));
        // (Y is up in an OBJ file.)
        for z in [foot, top] {
            for (x, y) in [(w, s), (e, s), (e, n), (w, n)] {
                text.push_str(&format!("v {x} {z} {}\n", -y));
            }
        }
        text.push_str(&format!("usemtl {material}\n"));
        for face in [
            [4, 3, 2, 1],
            [5, 6, 7, 8],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 4, 8, 7],
            [4, 1, 5, 8],
        ] {
            let [a, b, c, d] = face.map(|k| k + i * 8);
            text.push_str(&format!("f {a} {b} {c} {d}\n"));
        }
    }
    text
}

/// The patterns of the drawing's hatches, in order.
fn hatches(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    let mut names: Vec<String> = doc
        .fills()
        .map(|(_, f)| match &f.kind {
            drift_core::FillKind::Hatch(hatch) => hatch.pattern.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    names.sort();
    names
}

#[test]
fn an_object_left_out_goes_from_both_pictures_and_shows_what_it_hid() {
    use drift_io::model::Side;
    let Some(mut h) = harness() else { return };
    let obj = house();
    h.state_mut()
        .begin_model("house.obj", obj.as_bytes(), None, 0.0);
    h.run();
    tick(&mut h, "From the front");
    save_png("drift_ui_model_objects.png", &mut h);
    // Near its middle from above, clear of the cut: the roof, over the slab.
    let top = on_view(&h, Side::Top, egui::vec2(0.0, 0.25));
    let (size, all) = (pending(&h).view_shown(Side::Top), curve_total(&mut h));
    let at = drift_core::DVec3::new(50.0, 50.0, -20.0);
    let roof = pending(&h).pictured(at);
    assert!(roof.is_some());
    tick(&mut h, "Roof");
    save_png("drift_ui_model_objects_no_roof.png", &mut h);
    assert!(pending(&h).options.left_out.contains("Roof"));
    assert!(curve_total(&mut h) != all);
    assert_eq!(pending(&h).pictured(at), roof, "the picture stays put");
    assert_eq!(
        pending(&h).view_shown(Side::Top),
        size,
        "and so do the views"
    );
    assert!(size_said(&h, "120 × 50 × 50"));
    // What is pointed at there now is the slab, which is lit and can be made the front.
    h.hover_at(top);
    h.run();
    assert!(
        h.query_by_label("Click to make the top the front")
            .is_some()
    );
    // A cut is caught by what shows: not by the roof's underside, but by the walls' tops.
    let tops: Vec<f64> = pending_mut(&mut h)
        .cut_levels(Side::SectionPlan)
        .iter()
        .map(|l| (l.offset + 25.0).round())
        .collect();
    assert_eq!(tops, [40.0, 10.0, 0.0]);
    h.get_by_label("Draw views").click();
    h.run();
    assert_eq!(hatches(&h), ["ANSI31"; 3]);
    // Back, it is all there again.
    h.state_mut()
        .begin_model("house.obj", obj.as_bytes(), None, 0.0);
    h.run();
    assert!(pending(&h).options.left_out.is_empty());
    tick(&mut h, "From the front");
    tick(&mut h, "Roof");
    tick(&mut h, "Roof");
    assert_eq!(curve_total(&mut h), all);
    // With none ticked there is nothing to draw.
    for name in ["Roof", "Slab", "Wall left", "Wall right"] {
        tick(&mut h, name);
    }
    h.get_by_label("Draw views").click();
    h.run();
    assert!(h.state().pending_model.is_some(), "the button is off");
}

/// How many curves the views in the dialog have.
fn curve_total(h: &mut Harness<'_, DriftApp>) -> usize {
    pending_mut(h).views().as_ref().unwrap().curve_count()
}

#[test]
fn a_materials_hatch_is_chosen_and_offered_again() {
    let Some(mut h) = harness() else { return };
    let obj = house();
    let open = |h: &mut Harness<'_, DriftApp>| {
        h.state_mut()
            .begin_model("house.obj", obj.as_bytes(), None, 0.0);
        h.run();
    };
    open(&mut h);
    assert!(h.query_by_label("Brick").is_none(), "no section, no hatch");
    tick(&mut h, "From the front");
    for name in ["Concrete", "Brick", "Tile"] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    // Brick's, from the library.
    h.get_by_label("Hatch of Brick").click();
    h.run_steps(4);
    save_png("drift_ui_model_hatch_browser.png", &mut h);
    h.get_by_label("ANSI32").click();
    h.run_steps(4);
    let brick = &pending(&h).options.hatches;
    assert_eq!(brick["Brick"], drift_core::Hatch::new("ANSI32"));
    assert_eq!(brick.len(), 1);
    save_png("drift_ui_model_hatches.png", &mut h);
    // (And one of a real size.)
    let mut running = drift_core::Hatch::new("BRICK-RUNNING");
    running.model = true;
    let options = &mut pending_mut(&mut h).options;
    options.hatches.insert("Tile".into(), running);
    // Cancelled, it isn't kept.
    let chosen = pending(&h).options.hatches.clone();
    h.get_by_label("Cancel").click();
    h.run();
    open(&mut h);
    assert!(pending(&h).options.hatches.is_empty());
    tick(&mut h, "From the front");
    pending_mut(&mut h).options.hatches = chosen.clone();
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    assert_eq!(hatches(&h), ["ANSI31", "ANSI32", "ANSI32", "BRICK-RUNNING"]);
    save_png("drift_ui_model_hatched_sheet.png", &mut h);
    // The next model of that material starts with it, also after Drift is started again.
    let mut storage = MemoryStorage::default();
    h.state().new_drawing.save(&mut storage);
    h.state_mut().new_drawing = crate::app::new_drawing::NewDrawing::load(&storage);
    open(&mut h);
    assert_eq!(pending(&h).options.hatches, chosen);
    // Put back to the usual one, that is what is kept.
    tick(&mut h, "From the front");
    pending_mut(&mut h).options.hatches.clear();
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    open(&mut h);
    assert!(pending(&h).options.hatches.is_empty());
}

/// An STL file, and an OBJ of one object without materials, ask nothing about them.
#[test]
fn a_model_of_one_part_has_no_list_of_objects_or_materials() {
    let Some(mut h) = harness() else { return };
    dialog(&mut h, 1.0);
    tick(&mut h, "From the front");
    assert!(h.query_by_label("Objects").is_none());
    assert!(h.query_by_label("Hatch by material").is_none());
    assert!(h.query_by_label("OBJECTS").is_none());
}

/// A file of very many objects still opens, and its list scrolls in a room of its own.
#[test]
fn a_long_list_of_objects_scrolls() {
    let Some(mut h) = harness() else { return };
    let mut obj = String::from("v 0 0 0\nv 90 0 0\nv 0 90 0\nv 0 0 90\n");
    for i in 0..3000 {
        obj.push_str(&format!(
            "o Part {i:04}\nusemtl Stuff {i:04}\nf 1 2 3\nf 1 3 4\n"
        ));
    }
    h.state_mut()
        .begin_model("many.obj", obj.as_bytes(), None, 0.0);
    h.run();
    tick(&mut h, "From the front");
    save_png("drift_ui_model_many_objects.png", &mut h);
    assert!(h.query_by_label("Part 0003").is_some());
    assert!(h.query_by_label("Part 0900").is_none());
    h.get_by_label("Draw none").click();
    h.run();
    assert_eq!(pending(&h).options.left_out.len(), 3000);
    h.get_by_label("Draw all").click();
    h.run();
    assert!(pending(&h).options.left_out.is_empty());
}
