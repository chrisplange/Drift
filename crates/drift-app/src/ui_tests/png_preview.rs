//! Export PNG's preview, zoomed into and moved about.

use super::*;

/// The example, with File → Export → PNG… open.
fn exporting() -> Option<Harness<'static, DriftApp>> {
    exporting_in(1280.0, 800.0)
}

fn exporting_in(w: f32, tall: f32) -> Option<Harness<'static, DriftApp>> {
    harness_sized(w, tall).map(export)
}

fn export(mut h: Harness<'static, DriftApp>) -> Harness<'static, DriftApp> {
    for name in ["File", "Open example", "File"] {
        h.get_by_label(name).click();
        h.run();
    }
    h.get_by_label_contains("Export").click();
    h.run();
    h.get_by_label("PNG…").click();
    h.run();
    h.run();
    h
}

type LookedAt = Option<(DVec2, f64, Option<f64>)>;

fn looked_at(h: &Harness<'_, DriftApp>) -> LookedAt {
    let prompt = h.state().png_dialog.as_ref().expect("the dialog");
    prompt.preview.looked_at()
}

/// Let it come to rest, and be drawn sharp.
fn settle(h: &mut Harness<'_, DriftApp>) {
    for _ in 0..3 {
        h.run();
    }
}

fn wheel(h: &mut Harness<'_, DriftApp>, by: f32) {
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    settle(h);
}

/// Pixels per paper mm of the picture that is exported.
fn exported(h: &Harness<'_, DriftApp>) -> f64 {
    let app = h.state();
    let prompt = app.png_dialog.as_ref().expect("the dialog");
    let page = prompt.whole.as_ref().expect("a drawing");
    let (size, ground, sketch) = (app.png_size(), app.png_ground, app.png_sketch());
    if app.png_mode == crate::app::sheets_ui::PngMode::Auto {
        // (As planned: no need to draw it.)
        return crate::agent::raster::png_plan(page, prompt.n, size)
            .expect("something drawn")
            .pen_k;
    }
    let made = crate::agent::raster::model_picture(page, prompt.n, size, ground, sketch);
    made.expect("a picture").1 / 25.4
}

/// Within what measuring a picture as big as the preview tells.
fn about(a: f64, b: f64) -> bool {
    (a / b - 1.0).abs() < 0.01
}

fn parts_drawn(h: &Harness<'_, DriftApp>) -> usize {
    let prompt = h.state().png_dialog.as_ref().expect("the dialog");
    prompt.preview.parts_drawn
}

/// The example at 1:50, where its page is hardly bigger than what is drawn.
fn exporting_at_1_50() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut style = doc.draft_style();
    style.scale = 50.0;
    doc.set_draft_style(style);
    h.run();
    h.get_by_label("File").click();
    h.run();
    h.get_by_label_contains("Export").click();
    h.run();
    h.get_by_label("PNG…").click();
    settle(&mut h);
    Some(h)
}

#[test]
fn the_png_preview_is_not_drawn_again_while_nothing_changes() {
    let Some(mut h) = exporting_at_1_50() else {
        return;
    };
    let rect = h.get_by_label("Preview").rect();
    h.get_by_label("100%").click();
    settle(&mut h);
    assert!(parts_drawn(&h) > 0);
    // Into each corner, past the page's edges, and still there.
    for way in [egui::vec2(1.0, 1.0), egui::vec2(-1.0, -1.0)] {
        for _ in 0..30 {
            let from = rect.center() - way * 150.0;
            h.hover_at(from);
            button(&h, from, true);
            h.hover_at(from + way * 300.0);
            button(&h, from + way * 300.0, false);
            h.run();
        }
        settle(&mut h);
        let before = (looked_at(&h), parts_drawn(&h));
        for i in 0..10 {
            h.hover_at(rect.center() + egui::vec2(i as f32 * 3.0, 0.0));
            h.step();
        }
        assert_eq!((looked_at(&h), parts_drawn(&h)), before, "{way}");
    }
}

#[test]
fn a_png_smaller_than_its_preview_says_which_way_a_click_goes() {
    let Some(mut h) = exporting() else { return };
    let rect = h.get_by_label("Preview").rect();
    let click = |h: &mut Harness<'_, DriftApp>| {
        button(h, rect.center(), true);
        button(h, rect.center(), false);
        settle(h);
    };
    h.hover_at(rect.center());
    h.state_mut().png_px = 300;
    h.get_by_label("Width").click();
    settle(&mut h);
    // At 100% it is smaller than what fits: a click makes it bigger.
    h.get_by_label("100%").click();
    settle(&mut h);
    let (_, small, _) = looked_at(&h).expect("at 100%");
    assert!(about(small, exported(&h)));
    assert!(h.query_by_label_contains("to zoom in").is_some());
    click(&mut h);
    assert_eq!(looked_at(&h), None);
    // And another goes in from there.
    assert!(h.query_by_label_contains("to zoom in").is_some());
    click(&mut h);
    assert!(looked_at(&h).expect("zoomed in").1 > 2.0 * small);
    assert!(h.query_by_label_contains("to zoom out").is_some());
    click(&mut h);
    // One so small that all of it is as near as it goes says nothing of clicks.
    h.state_mut().png_px = 40;
    settle(&mut h);
    assert!(h.query_by_label_contains("to zoom").is_none());
    click(&mut h);
    assert_eq!(looked_at(&h), None);
}

#[test]
fn the_png_preview_zooms_to_the_pictures_own_pixels_and_moves() {
    let Some(mut h) = exporting() else { return };
    let rect = h.get_by_label("Preview").rect();
    assert_eq!(looked_at(&h), None, "all of it, to start with");

    // 100%: drawn as fine as the exported picture, a pixel to a pixel.
    h.get_by_value("Clean").click();
    h.run();
    h.get_by_label("Prairie").click();
    h.run();
    h.get_by_label("100%").click();
    settle(&mut h);
    let (center, scale, drawn) = looked_at(&h).expect("zoomed in");
    let own = exported(&h);
    assert!((scale - own).abs() < 1e-9, "{scale} for {own}");
    assert_eq!(drawn, Some(own));
    save_png("drift_ui_export_png_zoomed.png", &mut h);

    // The drawing goes with a drag.
    let from = rect.center();
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    h.hover_at(from + egui::vec2(-60.0, 30.0));
    h.run();
    button(&h, from + egui::vec2(-60.0, 30.0), false);
    settle(&mut h);
    let (now, _, _) = looked_at(&h).expect("zoomed in");
    let by = (now - center) * scale;
    assert!(by.distance(DVec2::new(60.0, -30.0)) < 0.5, "{by}");

    // Other choices keep the place, and the part follows them.
    h.get_by_value("Prairie").click();
    h.run();
    h.get_by_label("Watercolor").click();
    settle(&mut h);
    assert_eq!(looked_at(&h), Some((now, scale, Some(own))));
    save_png("drift_ui_export_png_zoomed_water.png", &mut h);

    // A smaller picture has bigger pixels: the same place, no finer than it will be.
    h.state_mut().png_px = 800;
    h.get_by_label("Width").click();
    settle(&mut h);
    let small = exported(&h);
    assert!(small < own);
    let (_, still, drawn) = looked_at(&h).expect("zoomed in");
    assert_eq!(still, scale);
    let drawn = drawn.expect("a part");
    assert!(about(drawn, small), "{drawn} for {small}");
    save_png("drift_ui_export_png_zoomed_small.png", &mut h);

    h.get_by_label("Fit").click();
    settle(&mut h);
    assert_eq!(looked_at(&h), None);
}

#[test]
fn the_wheel_zooms_the_png_preview_at_the_pointer() {
    let Some(mut h) = exporting() else { return };
    let rect = h.get_by_label("Preview").rect();
    let camera = h.state().drawing.view.camera;
    let at = rect.center() + egui::vec2(50.0, 20.0);
    let under = |look: LookedAt| {
        let (center, scale, _) = look.expect("zoomed in");
        let q = at - rect.center();
        center + DVec2::new(q.x.into(), q.y.into()) / scale
    };
    h.hover_at(at);
    h.run();
    for _ in 0..6 {
        wheel(&mut h, 2.0);
    }
    let before = looked_at(&h);
    wheel(&mut h, 2.0);
    let after = looked_at(&h);
    assert!(after.unwrap().1 > before.unwrap().1, "nearer");
    let off = (under(after) - under(before)).length() * after.unwrap().1;
    assert!(off < 0.5, "what is under the pointer stays there: {off}");
    // It stops at eight screen pixels to each of its own, and at all of it.
    for _ in 0..60 {
        wheel(&mut h, 5.0);
    }
    let (_, most, drawn) = looked_at(&h).expect("zoomed in");
    let own = exported(&h);
    assert!((most / own - 8.0).abs() < 1e-6, "{most} for {own}");
    assert_eq!(drawn, Some(own), "no finer than the picture");
    save_png("drift_ui_export_png_closest.png", &mut h);
    for _ in 0..80 {
        wheel(&mut h, -5.0);
    }
    assert_eq!(looked_at(&h), None, "all of it again");
    let now = h.state().drawing.view.camera;
    assert_eq!(now.scale, camera.scale, "the canvas behind stays");
}

/// The place on paper that is `at` a place on screen.
fn under(look: LookedAt, rect: egui::Rect, at: Pos2) -> DVec2 {
    let (center, scale, _) = look.expect("zoomed in");
    let q = at - rect.center();
    center + DVec2::new(q.x.into(), q.y.into()) / scale
}

#[test]
fn a_click_eases_the_png_preview_in_there_and_out_again() {
    let Some(mut h) = easing_harness().map(export) else {
        return;
    };
    let rect = h.get_by_label("Preview").rect();
    let own = exported(&h);
    let at = rect.center() + egui::vec2(40.0, -25.0);
    let click = |h: &mut Harness<'_, DriftApp>| {
        button(h, at, true);
        button(h, at, false);
    };
    h.hover_at(at);
    settle(&mut h);
    click(&mut h);
    let mut seen: Vec<LookedAt> = Vec::new();
    for _ in 0..30 {
        h.step();
        if looked_at(&h).is_some() && looked_at(&h) != seen.last().copied().flatten() {
            seen.push(looked_at(&h));
        }
    }
    let (_, scale, drawn) = looked_at(&h).expect("zoomed in");
    assert!((scale - own).abs() < 1e-9, "{scale} for {own}");
    assert_eq!(drawn, Some(own), "sharp when it is there");
    assert!(seen.len() >= 6, "it eases: {} frames", seen.len());
    let place = under(seen[0], rect, at);
    for pair in seen.windows(2) {
        assert!(pair[1].unwrap().1 >= pair[0].unwrap().1, "always nearer");
    }
    for look in seen {
        let off = under(look, rect, at).distance(place) * look.unwrap().1;
        assert!(off < 0.5, "what was clicked stays under the pointer: {off}");
    }
    // Out again; and a click on the way turns it round.
    click(&mut h);
    h.step();
    h.step();
    let (_, part_way, _) = looked_at(&h).expect("on its way");
    assert!(part_way < own);
    click(&mut h);
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(looked_at(&h).map(|l| l.1), Some(own));
    click(&mut h);
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(looked_at(&h), None, "all of it again");
    // With Animate solves off it goes at once.
    h.state_mut().animate_solves = false;
    click(&mut h);
    h.step();
    h.step();
    assert_eq!(looked_at(&h).map(|l| l.1), Some(own));
}

#[test]
fn the_png_preview_zooms_in_a_narrow_window_and_by_key() {
    let Some(mut h) = exporting_in(800.0, 800.0) else {
        return;
    };
    let rect = h.get_by_label("Preview").rect();
    assert!(rect.height() >= 195.0, "{rect}");
    button(&h, rect.center(), true);
    button(&h, rect.center(), false);
    settle(&mut h);
    let camera = h.state().drawing.view.camera;
    for _ in 0..2 {
        h.key_press(Key::Plus);
        h.run();
    }
    settle(&mut h);
    let (center, scale, _) = looked_at(&h).expect("zoomed in");
    assert!((scale / exported(&h) - 1.25 * 1.25).abs() < 1e-6, "{scale}");
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    let (now, _, _) = looked_at(&h).expect("zoomed in");
    let by = (now - center) * scale;
    assert!(by.distance(DVec2::new(40.0, 0.0)) < 0.5, "{by}");
    save_png("drift_ui_export_png_narrow.png", &mut h);
    let after = h.state().drawing.view.camera;
    assert_eq!((after.center, after.scale), (camera.center, camera.scale));
    // Space clicks: out to all of it, and in.
    h.key_press(Key::Space);
    settle(&mut h);
    assert_eq!(looked_at(&h), None);
    h.key_press(Key::Space);
    settle(&mut h);
    assert!(looked_at(&h).is_some());
}

#[test]
fn line_weights_are_set_in_the_export_dialog_and_kept() {
    use crate::agent::raster::LineWeights;
    let Some(mut h) = exporting() else { return };
    assert!(h.query_by_label("Line weight").is_some() && h.query_by_label("Contrast").is_some());
    assert_eq!(h.state().png_weights, LineWeights::default());
    assert!(h.query_by_label("Reset line weights").is_none());
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let shown = |h: &Harness<'_, DriftApp>| {
        let prompt = h.state().png_dialog.as_ref().expect("the dialog");
        prompt.preview.weights_shown()
    };
    let inked = |h: &mut Harness<'_, DriftApp>| {
        let bytes = h.state_mut().png_bytes(&painter, true).unwrap().unwrap();
        let p = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
        p.pixels().iter().filter(|px| px.alpha() > 127).count()
    };
    let as_drawn = inked(&mut h);
    assert_eq!(shown(&h), Some(LineWeights::default()));
    // Heavier: the preview is drawn again with it, and the file has more ink.
    let heavy = LineWeights {
        weight: 2.5,
        contrast: 1.0,
    };
    h.state_mut().png_weights = heavy;
    settle(&mut h);
    assert_eq!(shown(&h), Some(heavy));
    let heavier = inked(&mut h);
    assert!(
        heavier as f64 > 1.5 * as_drawn as f64,
        "{as_drawn} {heavier}"
    );
    save_png("drift_ui_export_png_weights.png", &mut h);
    // By hand as well.
    h.state_mut().png_by_hand = true;
    let hand_heavy = inked(&mut h);
    h.state_mut().png_weights = LineWeights::default();
    let hand = inked(&mut h);
    assert!(hand_heavy as f64 > 1.3 * hand as f64, "{hand} {hand_heavy}");
    h.state_mut().png_by_hand = false;
    h.state_mut().png_weights = heavy;
    settle(&mut h);
    // Kept with the settings; Reset puts the drawing's own back.
    let kept = h.state().view_prefs();
    h.get_by_label("Reset line weights").click();
    settle(&mut h);
    assert_eq!(h.state().png_weights, LineWeights::default());
    assert_eq!(inked(&mut h), as_drawn);
    h.state_mut().apply_view_prefs(&kept);
    assert_eq!(h.state().png_weights, heavy);
}

#[test]
fn a_view_picked_on_a_sheet_exports_as_a_png_by_itself() {
    let Some(mut h) = harness() else { return };
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(&mut h);
    h.run();
    h.run();
    let id = h.state().current_sheet().expect("a sheet");
    h.state_mut().drawing.view.sheet_preview = true;
    h.state_mut().drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    h.run();
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let view = placed(&h, id)[0].clone();
    // The picked view, on the sheet's paper: no bigger than its frame, and not the model
    // at its full size.
    let (page, n) = h.state_mut().png_page(&painter, false).expect("the view");
    assert_eq!(n, 1.0);
    let frame = view.frame.size + DVec2::splat(2.0 * crate::output::MODEL_MARGIN + 0.5);
    assert!(page.size.cmple(frame).all(), "{} {frame}", page.size);
    let (_, n) = h.state_mut().png_page(&painter, true).expect("the model");
    assert_eq!(n, h.state().drawing.editor.doc.draft_style().scale);
    // The dialog offers it by name, picked to start with.
    h.state_mut().export_png(&painter);
    settle(&mut h);
    let prompt = h.state().png_dialog.as_ref().expect("the dialog");
    assert!(prompt.views && !prompt.whole_drawing && prompt.selection_n == 1.0);
    assert!(h.query_by_label("Selected view").is_some());
    assert!(h.query_by_label("Selection").is_none());
    save_png("drift_ui_export_png_view.png", &mut h);
    let bytes = h.state_mut().png_bytes(&painter, false).unwrap().unwrap();
    let p = tiny_skia::Pixmap::decode_png(&bytes).unwrap();
    assert!(p.width().max(p.height()) >= 2800);
    assert!(p.pixels().iter().any(|px| px.alpha() == 255));
    h.get_by_label("Cancel").click();
    h.run();
    // With the paper picked there is no view to export: the model, as before.
    h.state_mut().drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::Paper;
    assert!(h.state_mut().picked_views_page(&painter).is_none());
    // On the model canvas, the view whose crop is picked (and nothing else) is the same
    // picture; with none picked there is no view to export.
    h.state_mut().drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    h.state_mut().drawing.view.sheet_preview = false;
    h.state_mut().drawing.picked_view = Some(view.id);
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    let (on_canvas, n) = h.state_mut().png_page(&painter, false).expect("the view");
    assert_eq!(n, 1.0);
    assert!((on_canvas.size - page.size).abs().max_element() < 0.5);
    // Right-click on the canvas: straight to the dialog, on the view.
    // (Where nothing is drawn.)
    let at = h.state().drawing.view.canvas_rect.min + egui::vec2(25.0, 25.0);
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        });
        h.run();
    }
    assert_eq!(h.state().drawing.picked_view, Some(view.id), "still picked");
    h.run();
    save_png("drift_ui_view_menu.png", &mut h);
    h.get_by_label("Export view as PNG…").click();
    settle(&mut h);
    let prompt = h.state().png_dialog.as_ref().expect("the dialog");
    assert!(prompt.views && !prompt.whole_drawing);
    assert!(h.query_by_label("Selected view").is_some());
    h.get_by_label("Cancel").click();
    h.run();
    h.state_mut().drawing.picked_view = None;
    assert!(h.state_mut().picked_views_page(&painter).is_none());
}

/// The Export PNG window is as big as it opened, frame after frame: nothing in it is wider
/// or higher than the room it has, which would have it grow to fit. On a small screen and a
/// large one, clean and with the long list of choices a picture by hand has.
#[test]
fn the_export_png_window_keeps_its_size() {
    for (w, tall) in [(1280.0, 800.0), (3440.0, 1440.0), (1920.0, 1080.0)] {
        let Some(mut h) = exporting_in(w, tall) else {
            return;
        };
        settle(&mut h);
        let size = |h: &Harness<'_, DriftApp>| {
            let preview = h.get_by_label("Preview").rect();
            let button = h.get_by_label("Cancel").rect();
            (preview, button)
        };
        for by_hand in [false, true] {
            if by_hand {
                h.get_by_value("Clean").click();
                h.run();
                h.get_by_label("Prairie").click();
                settle(&mut h);
            }
            let was = size(&h);
            for _ in 0..40 {
                h.run();
            }
            assert_eq!(size(&h), was, "{w} x {tall}, by hand: {by_hand}");
            // Inside the screen, and a good share of it.
            let (preview, button) = was;
            assert!(button.max.y < tall && preview.max.x < w, "{was:?}");
            assert!(
                preview.width() > 0.3 * w,
                "{w}: the picture is {}",
                preview.width()
            );
        }
    }
}
