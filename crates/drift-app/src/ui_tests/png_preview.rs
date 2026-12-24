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

/// Pixels per paper mm of the picture that would be exported.
fn exported(h: &Harness<'_, DriftApp>) -> f64 {
    let prompt = h.state().png_dialog.as_ref().expect("the dialog");
    let page = prompt.whole.as_ref().expect("a drawing");
    let plan = crate::agent::raster::png_plan(page, prompt.n, h.state().png_size());
    plan.expect("something drawn").pen_k
}

#[test]
fn the_png_preview_zooms_to_the_pictures_own_pixels_and_moves() {
    let Some(mut h) = exporting() else { return };
    let rect = h.get_by_label("Preview").rect();
    assert_eq!(looked_at(&h), None, "all of it, to start with");

    // 100%: drawn as fine as the exported picture, a pixel to a pixel.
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
    // (The look, not the tone of the same name under it.)
    let look = h.get_all_by_label("Watercolor").next().expect("the look");
    look.click();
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
    assert_eq!((still, drawn), (scale, Some(small)));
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
