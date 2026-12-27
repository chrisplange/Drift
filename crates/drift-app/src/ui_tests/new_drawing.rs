//! What new drawings start with on this computer: Preferences → New drawings use (#495) and
//! the title block logo (#429).

use drift_core::Units;
use eframe::Storage as _;

use super::*;
use crate::app::new_drawing::NewUnits;
use crate::ui_tests::import::LOGO_SVG;

fn units(h: &Harness<'_, DriftApp>) -> Units {
    h.state().drawing.editor.doc.units()
}

/// Imperial in Preferences: the untouched blank drawing open now and File → New start in feet
/// and inches, a drawing with something in it and a file opened keep their own units, and the
/// choice is kept with the app's settings for the next start.
#[test]
fn imperial_new_drawings_from_preferences() {
    let Some(mut h) = harness() else { return };
    assert_eq!(h.state().new_drawing.units, NewUnits::Metric);
    open_new_drawing_prefs(&mut h);
    save_png("drift_ui_prefs_new_drawings.png", &mut h);
    h.get_by_label("Imperial (ft-in)").click();
    h.run();
    assert_eq!(h.state().new_drawing.units, NewUnits::Imperial);
    // The blank drawing open now, nothing done to it yet, follows (and stays clean).
    assert_eq!(units(&h), Units::architectural(), "the untouched blank");
    assert!(!h.state().is_dirty());
    // One with something drawn keeps its units.
    draw_a_point(&mut h);
    h.get_by_label("Metric (mm)").click();
    h.run();
    assert_eq!(h.state().new_drawing.units, NewUnits::Metric);
    assert_eq!(units(&h), Units::architectural(), "drawn in: left as it is");
    h.get_by_label("Imperial (ft-in)").click();
    h.run();
    h.state_mut().show_settings = false;
    h.run();
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert_eq!(units(&h), Units::architectural(), "File → New");
    assert!(!h.state().is_dirty(), "a new drawing has nothing to save");
    // In feet and inches it is dimensioned as architects do: ticks and 3/32" text.
    let style = h.state().drawing.editor.doc.draft_style();
    assert_eq!(style, drift_core::DraftStyle::architectural(true));
    // A file opened keeps its own units.
    let text = drift_io::save(&drift_core::demo::mounting_plate(), &Default::default());
    let (doc, meta) = drift_io::load(&text).unwrap();
    assert_eq!(doc.units(), Units::metric());
    h.state_mut()
        .replace_document(doc, "Plate.drift".into(), None, meta, true);
    h.run();
    assert_eq!(units(&h), Units::metric(), "opened as it was saved");

    // Kept with the settings, and a blank drawing kept from last time (in millimetres) starts
    // in feet and inches, as does the next File → New.
    let mut storage = MemoryStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    assert_eq!(
        storage.get_string("drift.new_units").as_deref(),
        Some("imperial")
    );
    let Some(mut fresh) = harness() else { return };
    fresh.state_mut().restore_session(&MemoryStorage::default());
    assert_eq!(fresh.state().new_drawing.units, NewUnits::Metric);
    keep_session(
        &mut storage,
        &drift_core::Document::new(),
        crate::UNTITLED,
        None,
    );
    fresh.state_mut().restore_session(&storage);
    fresh.run();
    assert_eq!(fresh.state().new_drawing.units, NewUnits::Imperial);
    assert_eq!(units(&fresh), Units::architectural(), "the blank drawing");
    assert!(!fresh.state().is_dirty());
    fresh.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    fresh.run_steps(2);
    assert_eq!(units(&fresh), Units::architectural());
}

/// Draw a point (one undo step): the drawing is no longer an untouched new one.
fn draw_a_point(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(5.0, 5.0));
    ed.commit("Point");
    h.run();
}

/// Keep `doc` in `storage` as last session's drawing `name`, clean, from `path` (or none).
fn keep_session(
    storage: &mut MemoryStorage,
    doc: &drift_core::Document,
    name: &str,
    path: Option<&str>,
) {
    storage.set_string(
        crate::KEY_DOCUMENT,
        drift_io::save(doc, &Default::default()),
    );
    storage.set_string(crate::KEY_NAME, name.into());
    storage.set_string(crate::KEY_PATH, path.unwrap_or_default().into());
    storage.set_string(crate::KEY_DIRTY, "0".into());
}

/// A drawing kept from last time that isn't an untouched new one (something in it, or a file
/// of its own) keeps its own units and logo, whatever new drawings start with now.
#[test]
fn a_kept_drawing_keeps_its_units_and_logo() {
    let mut storage = MemoryStorage::default();
    storage.set_string("drift.new_units", "imperial".into());
    storage.set_string("drift.default_logo", LOGO_SVG.into());
    let mut drawn = drift_core::Document::new();
    drawn.begin();
    drawn.add_point(DVec2::new(5.0, 5.0));
    let _ = drawn.commit("Point");
    let path = std::env::temp_dir().join("drift-tests").join("Kept.drift");
    let path = path.to_string_lossy().into_owned();
    for (doc, path) in [
        (drawn, None),
        (drift_core::Document::new(), Some(path.as_str())),
    ] {
        keep_session(&mut storage, &doc, crate::UNTITLED, path);
        let Some(mut h) = harness() else { return };
        h.state_mut().restore_session(&storage);
        h.run();
        assert_eq!(h.state().new_drawing.units, NewUnits::Imperial);
        assert_eq!(units(&h), Units::metric(), "{path:?}");
        assert!(logo(&h).is_empty(), "{path:?}");
        assert!(!h.state().is_dirty());
    }
}

/// The start screen's Metric / Imperial switch sets the blank drawing's units and the
/// preference, so the next new drawing starts in them too.
#[test]
fn start_screen_units_switch_sets_the_preference() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_start = true;
    h.run();
    h.run();
    h.get_by_label("Imperial").click();
    h.run();
    assert_eq!(units(&h), Units::architectural());
    assert_eq!(h.state().new_drawing.units, NewUnits::Imperial);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert_eq!(units(&h), Units::architectural(), "the next new drawing");
    h.state_mut().show_start = true;
    h.run();
    h.run();
    h.get_by_label("Metric").click();
    h.run();
    assert_eq!(units(&h), Units::metric());
    assert_eq!(h.state().new_drawing.units, NewUnits::Metric);
}

/// A second logo, to tell apart from `LOGO_SVG`.
const OTHER_LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20">
  <rect x="0" y="0" width="20" height="20" fill="#2266ff"/>
</svg>"##;

fn logo<'a>(h: &'a Harness<'_, DriftApp>) -> &'a str {
    h.state().drawing.editor.doc.logo()
}

/// #429: a logo chosen for a drawing is the one new drawings start with; Remove on a drawing
/// leaves it for the next ones.
#[test]
fn a_chosen_logo_is_kept_for_new_drawings() {
    let Some(mut h) = harness() else { return };
    assert!(h.state().new_drawing.logo.is_empty());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert!(logo(&h).is_empty(), "none until one is chosen");
    h.state_mut().set_logo(LOGO_SVG).unwrap();
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG);
    // A logo that can't be read is refused, and the default stays.
    assert!(
        h.state_mut()
            .set_logo("<svg><text>Acme</text></svg>")
            .is_err()
    );
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG);
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert_eq!(logo(&h), LOGO_SVG, "the new drawing has it");
    assert!(!h.state().is_dirty(), "and nothing to save yet");
    // Remove, in Drawing settings → Project: gone from this drawing only.
    h.state_mut().show_drawing_settings = true;
    h.run();
    h.get_by_label("Remove").click();
    h.run();
    h.state_mut().show_drawing_settings = false;
    h.run();
    assert!(logo(&h).is_empty(), "removed from the drawing");
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG, "the default stays");
    h.state_mut().drawing.file.clean_revision = Some(h.state().drawing.editor.doc.revision());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert_eq!(logo(&h), LOGO_SVG, "the next new drawing still has it");
    // Choosing another replaces it.
    h.state_mut().set_logo(OTHER_LOGO).unwrap();
    assert_eq!(h.state().new_drawing.logo, OTHER_LOGO);
}

/// #429: Preferences → General clears the default logo, or takes the open drawing's; the
/// default is kept with the app's settings.
#[test]
fn the_default_logo_is_cleared_or_replaced_in_preferences() {
    let Some(mut h) = harness() else { return };
    h.state_mut().set_logo(LOGO_SVG).unwrap();
    // A drawing opened with a logo of its own doesn't change the default...
    let mut doc = drift_core::Document::new();
    doc.set_logo(OTHER_LOGO.into());
    h.state_mut().replace_document(
        doc,
        "Theirs.drift".into(),
        Some("Theirs.drift".into()),
        Default::default(),
        true,
    );
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG);
    // ...until Use this drawing's.
    open_new_drawing_prefs(&mut h);
    save_png("drift_ui_prefs_default_logo.png", &mut h);
    h.get_by_label("Use this drawing's").click();
    h.run();
    assert_eq!(h.state().new_drawing.logo, OTHER_LOGO);

    // Kept with the settings, for the next start.
    let mut storage = MemoryStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    storage.set_string(crate::KEY_DOCUMENT, String::new());
    let Some(mut fresh) = harness() else { return };
    fresh.state_mut().restore_session(&storage);
    fresh.run();
    assert_eq!(fresh.state().new_drawing.logo, OTHER_LOGO);
    assert_eq!(logo(&fresh), OTHER_LOGO, "the blank drawing at startup");
    assert!(!fresh.state().is_dirty());

    // Clear: new drawings start without one; the open drawing keeps its own.
    h.run();
    h.get_by_label("Clear").click();
    h.run();
    assert!(h.state().new_drawing.logo.is_empty());
    assert_eq!(logo(&h), OTHER_LOGO);
    h.state_mut().show_settings = false;
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert!(logo(&h).is_empty());
    let mut storage = MemoryStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let Some(mut next) = harness() else { return };
    next.state_mut().restore_session(&storage);
    assert!(next.state().new_drawing.logo.is_empty(), "cleared for good");
    // A saved logo this Drift can't read is dropped.
    storage.set_string("drift.default_logo", "<svg><text>Acme</text></svg>".into());
    next.state_mut().restore_session(&storage);
    assert!(next.state().new_drawing.logo.is_empty());
}

/// #429: the blank drawing open now, nothing done to it yet, follows the default logo: one
/// kept from last time gets it at start, and Clear takes it off again.
#[test]
fn the_untouched_blank_follows_the_default_logo() {
    let mut storage = MemoryStorage::default();
    storage.set_string("drift.default_logo", LOGO_SVG.into());
    keep_session(
        &mut storage,
        &drift_core::Document::new(),
        crate::UNTITLED,
        None,
    );
    let Some(mut h) = harness() else { return };
    h.state_mut().restore_session(&storage);
    h.run();
    assert_eq!(logo(&h), LOGO_SVG, "the kept blank drawing gets it");
    assert!(!h.state().is_dirty());
    open_new_drawing_prefs(&mut h);
    h.get_by_label("Clear").click();
    h.run();
    assert!(h.state().new_drawing.logo.is_empty());
    assert!(logo(&h).is_empty(), "and loses it with Clear");
    assert!(!h.state().is_dirty());
}

/// #429: undoing a logo choice puts back the default it replaced (redo makes it the default
/// again), unless the default has been changed since.
#[test]
fn undoing_a_logo_choice_puts_the_default_back() {
    let Some(mut h) = harness() else { return };
    h.state_mut().set_logo(LOGO_SVG).unwrap();
    h.state_mut().set_logo(OTHER_LOGO).unwrap();
    assert_eq!(h.state().new_drawing.logo, OTHER_LOGO);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(logo(&h), LOGO_SVG);
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG, "the one before");
    h.state_mut().undo();
    assert!(logo(&h).is_empty());
    assert!(h.state().new_drawing.logo.is_empty(), "none before that");
    h.state_mut().redo();
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG);
    h.state_mut().redo();
    assert_eq!(logo(&h), OTHER_LOGO);
    assert_eq!(h.state().new_drawing.logo, OTHER_LOGO);
    // Undoing an edit that isn't the choice (Remove, then undo it) leaves the default.
    h.state_mut().drawing.editor.doc.begin();
    h.state_mut().drawing.editor.doc.set_logo(String::new());
    h.state_mut().drawing.editor.commit("Remove logo");
    h.state_mut().undo();
    assert_eq!(logo(&h), OTHER_LOGO);
    assert_eq!(h.state().new_drawing.logo, OTHER_LOGO);
    // A default changed since (Preferences → Clear) stays as it is set.
    h.state_mut().new_drawing.set_logo(String::new());
    h.state_mut().undo();
    assert_eq!(logo(&h), LOGO_SVG);
    assert!(h.state().new_drawing.logo.is_empty());
}

/// #429: choosing the logo the drawing already has makes no undo step, and no choice to undo:
/// the next undo still takes back the real choice, and the default with it.
#[test]
fn choosing_the_same_logo_again_leaves_undo_as_it_was() {
    let Some(mut h) = harness() else { return };
    h.state_mut().set_logo(LOGO_SVG).unwrap();
    let steps = h.state().drawing.editor.history.recorded();
    h.state_mut().set_logo(LOGO_SVG).unwrap();
    assert_eq!(
        h.state().drawing.editor.history.recorded(),
        steps,
        "no step"
    );
    h.state_mut().undo();
    assert!(logo(&h).is_empty());
    assert!(
        h.state().new_drawing.logo.is_empty(),
        "the default goes with it"
    );
    h.state_mut().redo();
    assert_eq!(h.state().new_drawing.logo, LOGO_SVG);
}

/// A drawing opened, not started as new, is left alone by a change to what new drawings start
/// with, even with no path (as in the browser), clean and empty: a template of sheets, units
/// and a logo keeps them. The same after a restart, when the session kept it under its name.
#[test]
fn an_opened_empty_drawing_keeps_its_units_and_logo() {
    let Some(mut h) = harness() else { return };
    let mut doc = drift_core::Document::new();
    doc.set_logo(OTHER_LOGO.into());
    h.state_mut()
        .replace_document(doc, "Template.drift".into(), None, Default::default(), true);
    open_new_drawing_prefs(&mut h);
    h.get_by_label("Imperial (ft-in)").click();
    h.run();
    h.get_by_label("Use this drawing's").click();
    h.run();
    h.get_by_label("Clear").click();
    h.run();
    assert_eq!(h.state().new_drawing.units, NewUnits::Imperial);
    assert!(h.state().new_drawing.logo.is_empty());
    assert_eq!(units(&h), Units::metric(), "its own units");
    assert_eq!(logo(&h), OTHER_LOGO, "its own logo");
    assert!(!h.state().is_dirty());

    // Kept as last session's drawing under its own name: restored as it was.
    let mut storage = MemoryStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    assert_eq!(
        storage.get_string(crate::KEY_NAME).as_deref(),
        Some("Template.drift")
    );
    let Some(mut next) = harness() else { return };
    next.state_mut().restore_session(&storage);
    next.run();
    assert_eq!(units(&next), Units::metric());
    assert_eq!(logo(&next), OTHER_LOGO);
}

/// Switching the start screen's units never moves what is below the switch (the two
/// captions under it wrap differently), and the picked segment slides there, settling on
/// the one clicked.
#[test]
fn start_screen_units_switch_keeps_the_layout() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_start = true;
    h.run();
    h.run();
    let open = |h: &Harness<'_, DriftApp>| h.get_by_label("Open…").rect();
    let before = open(&h);
    h.get_by_label("Imperial").click();
    h.run();
    h.run();
    assert_eq!(open(&h), before, "imperial");
    h.get_by_label("Metric").click();
    h.run();
    h.run();
    assert_eq!(open(&h), before, "metric again");
}

/// The start panel's unit switch slides to a new pick, easing over a few frames, rather than
/// jumping (every segmented control does: `theme::segmented`).
#[test]
fn the_unit_switch_slides_to_a_new_pick() {
    if !crate::test_gpu::available() {
        return;
    }
    // Frames a sixtieth of a second apart, with the app's animations on (the harness turns
    // them off).
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .with_step_dt(1.0 / 60.0)
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| DriftApp::new(cc));
    h.ctx.all_styles_mut(|s| s.animation_time = 0.12);
    h.state_mut().show_start = true;
    for _ in 0..40 {
        h.step();
    }
    let (metric, imperial) = (
        h.get_by_label("Metric").rect(),
        h.get_by_label("Imperial").rect(),
    );
    // The picked segment's left edge, found on a line across the switch by its colour.
    let picked_left = |h: &mut Harness<'_, DriftApp>| {
        let image = h.render().expect("render");
        let fill = crate::theme::segment_picked(h.ctx.theme() == egui::Theme::Dark);
        let y = metric.center().y as u32 + 6;
        (metric.left() as u32..imperial.right() as u32)
            .find(|&x| {
                let p = image.get_pixel(x, y).0;
                (0..3).all(|c| p[c].abs_diff([fill.r(), fill.g(), fill.b()][c]) <= 2)
            })
            .map(|x| x as f32)
    };
    let start = picked_left(&mut h).expect("the picked segment");
    assert!(start < metric.center().x, "Metric picked: {start}");
    h.get_by_label("Imperial").click();
    // A few frames in (of a 0.22 s slide): on its way, between the two.
    for _ in 0..7 {
        h.step();
    }
    let mid = picked_left(&mut h).expect("the picked segment");
    assert!(
        mid > start + 8.0 && mid < imperial.left() - 8.0,
        "part-way: {start} → {mid}, Imperial at {}",
        imperial.left()
    );
    for _ in 0..20 {
        h.step();
    }
    let end = picked_left(&mut h).expect("the picked segment");
    assert!(end >= imperial.left() - 4.0, "lands on Imperial: {end}");

    // Changed some other way than a click on it (undo, say): it shows the new pick at
    // once, no slide.
    h.state_mut()
        .drawing
        .editor
        .set_units(drift_core::Units::default());
    h.step();
    h.step();
    let snapped = picked_left(&mut h).expect("the picked segment");
    assert!(
        (snapped - start).abs() <= 2.0,
        "back on Metric at once: {start} → {snapped}"
    );
}

/// Preferences open on General, where New drawings is.
fn open_new_drawing_prefs(h: &mut Harness<'_, DriftApp>) {
    h.ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("preferences_page"),
            crate::app::start_ui::PrefsPage::General,
        )
    });
    h.state_mut().show_settings = true;
    h.run();
    h.run();
}

/// Named styles › Add text sizes: a note style for each usual height, in the drawing's
/// units, in one undo step; again adds nothing.
#[test]
fn add_text_sizes_makes_a_note_style_for_each_usual_height() {
    let Some(mut h) = harness() else { return };
    let names = |h: &Harness<'_, DriftApp>| -> Vec<(String, Option<f64>)> {
        let styles = h.state().drawing.editor.doc.named_styles_shared();
        styles
            .values()
            .map(|s| (s.name.clone(), s.note.as_ref().and_then(|n| n.height)))
            .collect()
    };
    assert_eq!(
        style_of(&h).standard,
        drift_core::Standard::Iso,
        "a metric new drawing"
    );
    let depth = h.state().drawing.editor.history.undo_depth();
    h.state_mut().add_text_size_styles();
    let want = [
        ("Text 2.5 mm", 2.5),
        ("Text 3.5 mm", 3.5),
        ("Text 5 mm", 5.0),
        ("Text 7 mm", 7.0),
    ];
    let want: Vec<(String, Option<f64>)> = want
        .iter()
        .map(|(n, h)| ((*n).to_owned(), Some(*h)))
        .collect();
    assert_eq!(names(&h), want);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    h.state_mut().add_text_size_styles();
    assert_eq!(names(&h).len(), 4, "each once");
    // In feet and inches: fractions of an inch.
    h.state_mut()
        .drawing
        .editor
        .doc
        .set_units(Units::architectural());
    h.state_mut().add_text_size_styles();
    let all = names(&h);
    assert!(
        all.iter()
            .any(|(n, h)| n == "Text 3/32\"" && *h == Some(25.4 * 3.0 / 32.0)),
        "{all:?}"
    );
    assert_eq!(all.len(), 8);
}

fn style_of(h: &Harness<'_, DriftApp>) -> drift_core::DraftStyle {
    h.state().drawing.editor.doc.draft_style()
}
