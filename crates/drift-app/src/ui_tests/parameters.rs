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
    // Again from there: half of that, still above zero.
    let (_, _) = drag_w(&mut h, 400.0);
    let (again, _) = w(&h);
    assert!((again - start / 4.0).abs() < 1e-6, "{again}");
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
