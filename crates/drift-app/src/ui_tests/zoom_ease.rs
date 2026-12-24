//! Zooms a click or a command asks for ease into place, on the model and on a sheet.

use super::*;
use crate::commands::Command;

/// The scale shown each frame, until it has been the same for a while.
fn watch(h: &mut Harness<'_, DriftApp>, scale: impl Fn(&DriftApp) -> f64) -> Vec<f64> {
    let mut seen = vec![scale(h.state())];
    for _ in 0..25 {
        h.step();
        let now = scale(h.state());
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    seen
}

fn model(app: &DriftApp) -> f64 {
    app.drawing.view.camera.scale
}

fn paper(app: &DriftApp) -> f64 {
    f64::from(app.drawing.view.preview.zoom)
}

/// Whether it went there a little at a time, the same way throughout.
fn eased(seen: &[f64]) -> bool {
    // (To a rounding.)
    let goes = |sign: f64| seen.windows(2).all(|w| (w[1] / w[0] - 1.0) * sign > -1e-9);
    seen.len() >= 6 && (goes(1.0) || goes(-1.0))
}

fn near(a: f64, b: f64) -> bool {
    (a / b - 1.0).abs() < 1e-5
}

fn opened() -> Option<Harness<'static, DriftApp>> {
    let mut h = easing_harness()?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    Some(h)
}

#[test]
fn the_canvas_eases_to_a_zoom_that_is_clicked() {
    let Some(mut h) = opened() else { return };
    let was = model(h.state());
    let center = h.state().drawing.view.camera.center;
    h.get_by_label("Zoom in").click();
    let seen = watch(&mut h, model);
    assert!(eased(&seen), "{seen:?}");
    assert!(near(model(h.state()), was * 1.25));
    let now = h.state().drawing.view.camera.center;
    assert!(now.distance(center) < 1e-9, "about the middle");

    // Two quick clicks go twice as far, however far the first had got.
    let was = model(h.state());
    h.get_by_label("Zoom out").click();
    h.step();
    h.step();
    h.step();
    let part_way = model(h.state());
    assert!(
        part_way < was && part_way > was / 1.25,
        "{part_way} of {was}"
    );
    h.get_by_label("Zoom out").click();
    let seen = watch(&mut h, model);
    assert!(eased(&seen), "{seen:?}");
    assert!(near(model(h.state()), was / 1.25 / 1.25));

    // Zoom to fit, and the wheel takes over from it at once.
    let fitted = {
        let ctx = h.ctx.clone();
        h.state_mut().run_command(&ctx, Command::ZoomToFit);
        let seen = watch(&mut h, model);
        assert!(eased(&seen), "{seen:?}");
        model(h.state())
    };
    let ctx = h.ctx.clone();
    h.state_mut().zoom_to_percent(3000.0);
    h.hover_at(h.state().drawing.view.canvas_rect.center());
    h.step();
    h.step();
    h.step();
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    watch(&mut h, model);
    let stopped = model(h.state());
    let target = 30.0 * 96.0 / drift_core::units::MM_PER_INCH;
    assert!(stopped < target * 0.9, "{stopped} of {target}");

    // With Animate solves off it is there in a frame.
    h.state_mut().animate_solves = false;
    h.state_mut().run_command(&ctx, Command::ZoomToFit);
    h.step();
    assert!(near(model(h.state()), fitted));
}

#[test]
fn a_sheet_eases_to_a_zoom_that_is_clicked_but_not_when_it_is_first_shown() {
    let Some(mut h) = opened() else { return };
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::SheetPreview);
    h.step();
    h.step();
    let fitted = paper(h.state());
    let seen = watch(&mut h, paper);
    assert_eq!(seen, [fitted], "fitted from the start");
    h.get_by_label("Zoom in").click();
    let seen = watch(&mut h, paper);
    assert!(eased(&seen), "{seen:?}");
    assert!(near(paper(h.state()), fitted * 1.25));
    // Shift+F fits it again.
    h.event(Event::ModifiersChanged(EguiModifiers::SHIFT));
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::F);
    let seen = watch(&mut h, paper);
    assert!(eased(&seen), "{seen:?}");
    assert!(near(paper(h.state()), fitted));
}
