//! The Parameters tab's variable sliders (#742): a length's slider moves it a little around
//! where it was and never to zero, and its field shows what it wrote in the drawing's units.

use drift_core::Kind;
use egui::accesskit::Role;

use super::*;

/// The website's sideboard (feet and inches, `W = 6'` first), with Parameters open.
fn sideboard() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness_sized(1600.0, 1000.0)?;
    let text = include_str!("../../../../scripts/demo/stories/sideboard.drift");
    let (doc, meta) = drift_io::load(text).unwrap();
    h.state_mut()
        .replace_document(doc, "Sideboard.drift".into(), None, meta, true);
    h.state_mut().show_panel(Panel::Parameters);
    h.run();
    Some(h)
}

/// W's value (mm) and its expression.
fn w(h: &Harness<'_, DriftApp>) -> (f64, String) {
    let ed = &h.state().drawing.editor;
    let (id, var) = ed.doc.variables().find(|(_, v)| v.name == "W").unwrap();
    (
        ed.evaluation().value(&ed.doc, id).unwrap().unwrap(),
        var.expr.clone(),
    )
}

/// Where W's slider knob is (the first slider): `at` along its track, 0 to 1.
fn knob(h: &Harness<'_, DriftApp>, at: f32) -> Pos2 {
    let r = h.get_all_by_role(Role::Slider).next().unwrap().rect();
    let inset = r.height() / 2.5;
    egui::pos2(
        egui::lerp(r.left() + inset..=r.right() - inset, at),
        r.center().y,
    )
}

/// Press W's knob (6' sits halfway along a range of 3' to 9'), move `px` left in steps,
/// hold still for a few frames, and let go. W after each step and after the hold.
fn drag_w(h: &mut Harness<'_, DriftApp>, px: f32) -> (Vec<f64>, f64) {
    let from = knob(h, 0.5);
    h.hover_at(from);
    h.run_steps(2);
    button(h, from, true);
    h.run_steps(2);
    let mut seen = Vec::new();
    let steps = px.ceil().max(1.0) as u32;
    for k in 1..=steps {
        h.hover_at(from - egui::vec2(px * k as f32 / steps as f32, 0.0));
        h.run_steps(2);
        seen.push(w(h).0);
    }
    let to = from - egui::vec2(px, 0.0);
    h.run_steps(6);
    let held = w(h).0;
    button(h, to, false);
    h.run_steps(4);
    (seen, held)
}

/// A few pixels left moves W a little and keeps it there while the pointer is still; it
/// used to run on down to about zero, the other sliders letting go of its range (#742).
#[test]
fn a_short_drag_on_a_length_slider_makes_a_small_change() {
    let Some(mut h) = sideboard() else { return };
    let (start, _) = w(&h);
    assert!((start - 1828.8).abs() < 1e-9);
    let (seen, held) = drag_w(&mut h, 4.0);
    let (end, _) = w(&h);
    assert_eq!(held, *seen.last().unwrap(), "holding still keeps the value");
    assert_eq!(end, held, "letting go keeps it");
    assert!(
        end < start && start - end <= 2.0 * 25.4,
        "4 px left moved W from {start} to {end} (seen {seen:?})"
    );
    assert!(
        seen.windows(2).all(|p| p[1] <= p[0]),
        "steadily down: {seen:?}"
    );
    // One undo step for the drag.
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(w(&h).0, start);
}

/// All the way left and past the end: a length stops at half what it was, never at zero
/// or below.
#[test]
fn a_length_slider_never_reaches_zero() {
    let Some(mut h) = sideboard() else { return };
    let (start, _) = w(&h);
    let (seen, _) = drag_w(&mut h, 400.0);
    let (end, _) = w(&h);
    assert!(seen.iter().all(|&v| v > 0.0), "{seen:?}");
    assert!((end - start / 2.0).abs() < 1e-6, "stops at 3': {end}");
    // The range stays: the knob is at the end of the track, and the value where it was.
    let from = knob(&h, 0.0);
    drag_track(&mut h, from, from - egui::vec2(400.0, 0.0));
    let (again, _) = w(&h);
    assert!((again - start / 2.0).abs() < 1e-6, "{again}");
}

/// The field shows what the slider wrote as the drawing shows lengths (feet and inches here),
/// with no float noise.
#[test]
fn a_scrubbed_length_is_written_in_the_drawings_units() {
    let Some(mut h) = sideboard() else { return };
    for px in [3.0, 17.0, 400.0] {
        drag_w(&mut h, px);
        let (value, expr) = w(&h);
        let units = h.state().drawing.editor.doc.units();
        assert_eq!(expr, units.format(Kind::Length, value), "{px} px");
        assert!(
            !expr.contains("e-") && !expr.contains("000000"),
            "no noise: {expr}"
        );
        let field = h
            .get_all_by_role(Role::TextInput)
            .find(|n| n.value().as_deref() == Some(expr.as_str()));
        assert!(field.is_some(), "a field shows {expr}");
    }
}

/// Press W's track at `from`, move to `to` in steps, and let go.
fn drag_track(h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(2);
    button(h, from, true);
    h.run_steps(2);
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run_steps(2);
    }
    button(h, to, false);
    h.run_steps(4);
}

/// After a drag the knob stays where it was let go, and the middle of the track is still
/// the value the drag began from: a drag back there brings it back. (The track used to be
/// made anew around each value let go, the knob back in the middle.)
#[test]
fn a_slider_keeps_its_range_after_a_drag() {
    let Some(mut h) = sideboard() else { return };
    let (start, _) = w(&h);
    let middle = knob(&h, 0.5);
    let left = knob(&h, 0.25);
    drag_track(&mut h, middle, left);
    let (shorter, _) = w(&h);
    assert!((shorter - start * 0.75).abs() < 0.01 * start, "{shorter}");
    // From where the knob is now to the far side, and back to the middle.
    let right = knob(&h, 0.75);
    drag_track(&mut h, left, right);
    let (longer, _) = w(&h);
    assert!((longer - start * 1.25).abs() < 0.01 * start, "{longer}");
    drag_track(&mut h, right, middle);
    let (back, _) = w(&h);
    assert!((back - start).abs() < 0.005 * start, "back at 6': {back}");
    // Each drag is its own undo step.
    for _ in 0..3 {
        assert!(h.state_mut().drawing.editor.undo());
    }
    assert_eq!(w(&h).0, start);
}

/// Let go at an end of the track, the range stays: the knob sits at the end, and a
/// double-click on it brings back the value the range was made around.
#[test]
fn a_double_click_on_a_slider_brings_back_the_original_value() {
    let Some(mut h) = sideboard() else { return };
    let (start, _) = w(&h);
    let middle = knob(&h, 0.5);
    let end = knob(&h, 0.0);
    drag_track(&mut h, middle, end - egui::vec2(200.0, 0.0));
    let (half, _) = w(&h);
    assert!((half - start / 2.0).abs() < 1e-6, "{half}");
    // (The harness's frames are far apart in time.)
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 5.0);
    for _ in 0..2 {
        button(&h, end, true);
        h.run_steps(2);
        button(&h, end, false);
        h.run_steps(2);
    }
    h.run_steps(4);
    assert!((w(&h).0 - start).abs() < 1e-6, "back at 6': {}", w(&h).0);
    // The range is as it was: the middle of the track is still 6'.
    let right = knob(&h, 0.75);
    drag_track(&mut h, middle, right);
    assert!((w(&h).0 - start * 1.25).abs() < 0.01 * start);
}

/// A value typed into the field gets a range of its own: the knob is in the middle again,
/// and a drag from there starts at that value.
#[test]
fn a_typed_value_gets_a_slider_range_of_its_own() {
    let Some(mut h) = sideboard() else { return };
    let middle = knob(&h, 0.5);
    let left = knob(&h, 0.25);
    drag_track(&mut h, middle, left);
    // 4' is on the old track (3' to 9'), and still a new original.
    let shown = w(&h).1;
    let field = h
        .get_all_by_role(Role::TextInput)
        .find(|n| n.value().as_deref() == Some(shown.as_str()))
        .unwrap()
        .rect()
        .center();
    for _ in 0..2 {
        button(&h, field, true);
        h.run_steps(2);
        button(&h, field, false);
        h.run_steps(2);
    }
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    type_text(&mut h, "4'");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    let typed = w(&h).0;
    assert!((typed - 1219.2).abs() < 1e-9, "{typed}");
    // 4' is in the middle of 2' to 6': a quarter of the track right is 5'.
    let right = knob(&h, 0.75);
    drag_track(&mut h, middle, right);
    let (end, _) = w(&h);
    assert!((end - 1524.0).abs() < 0.01 * typed, "{end}");
}
