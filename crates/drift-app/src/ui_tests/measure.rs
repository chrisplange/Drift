//! The Measure tool (#694): two points, a point to a line, and an area, picked on the
//! canvas, give what the AI link's `measure` gives, and the drawing is left as it was.

use drift_core::{Bounds, DVec2, EntityId};
use drift_edit::measure::Measurement;
use serde_json::{Value, json};

use super::*;

/// A 100 × 60 rectangle at the origin, a point at (160, 20) and a slanted line from
/// (200, 0) to (260, 80), all in view. Returns the point and the slanted line.
fn shapes(h: &mut Harness<'_, DriftApp>) -> (EntityId, EntityId) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)]
        .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap();
    }
    let point = ed.doc.add_point(DVec2::new(160.0, 20.0));
    let a = ed.doc.add_point(DVec2::new(200.0, 0.0));
    let b = ed.doc.add_point(DVec2::new(260.0, 80.0));
    let line = ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Shapes"));
    h.state_mut().drawing.view.fit_target = Some(Bounds {
        min: DVec2::new(-20.0, -20.0),
        max: DVec2::new(280.0, 100.0),
    });
    h.run();
    h.state_mut().set_tool(ToolKind::Measure);
    h.run();
    (point, line)
}

/// The AI link's `measure` on a copy of the drawing.
fn agent_measure(h: &Harness<'_, DriftApp>, args: Value) -> Value {
    let mut s = crate::agent::Session::new();
    s.editor.doc = h.state().drawing.editor.doc.clone();
    let out = s.call("measure", &args);
    assert!(!out.is_error, "measure failed: {}", out.json);
    out.json
}

fn mm(v: &Value) -> f64 {
    v["mm"]
        .as_f64()
        .unwrap_or_else(|| v.as_f64().expect("a number"))
}

/// The drawing as it would be saved, its revision and its last undo step: none of these may
/// change from measuring.
fn snapshot(h: &Harness<'_, DriftApp>) -> (String, u64, Option<String>) {
    let ed = &h.state().drawing.editor;
    (
        drift_io::save(&ed.doc, &drift_io::Metadata::default()),
        ed.doc.revision(),
        ed.history.undo_label().map(str::to_owned),
    )
}

fn measured(h: &Harness<'_, DriftApp>) -> Measurement {
    h.state().tool.measured().expect("a measurement shown")
}

#[test]
fn two_points_give_the_agents_distance_and_nothing_is_added() {
    let Some(mut h) = harness() else { return };
    shapes(&mut h);
    let before = snapshot(&h);
    click_world(&mut h, DVec2::new(0.0, 0.0));
    assert!(h.state().tool.is_busy());
    click_world(&mut h, DVec2::new(100.0, 60.0));
    let m = measured(&h);
    let agent = agent_measure(&h, json!({ "a": [0, 0], "b": [100, 60] }));
    assert!(
        (m.distance().unwrap() - mm(&agent["distance"])).abs() < 1e-6,
        "{agent}"
    );
    let d = m.delta().unwrap();
    assert!((d.x - mm(&agent["dx"])).abs() < 1e-6, "{agent}");
    assert!((d.y - mm(&agent["dy"])).abs() < 1e-6, "{agent}");
    let angle = 60f64.atan2(100.0).to_degrees();
    assert!((m.angle().unwrap() - angle).abs() < 1e-9);
    // In the status bar, and it stays there until the next pick.
    let hint = h.state().tool.hint();
    assert!(hint.starts_with("Distance "), "{hint}");
    assert!(hint.contains("ΔX") && hint.contains("Angle"), "{hint}");
    h.run();
    assert!(h.state().tool.measured().is_some());
    // Copy puts the readout on the clipboard as text, and says so.
    h.event(Event::Copy);
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.starts_with("Copied: Distance")),
        "{status:?}"
    );
    assert_eq!(snapshot(&h), before, "measuring changed the drawing");
    // Esc clears it.
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().tool.measured().is_none());
}

#[test]
fn a_point_then_a_line_gives_the_agents_distance_to_the_line() {
    let Some(mut h) = harness() else { return };
    let (_, line) = shapes(&mut h);
    let before = snapshot(&h);
    click_world(&mut h, DVec2::new(160.0, 20.0));
    // A quarter of the way along the slanted line: on it, clear of its ends and middle.
    click_world(&mut h, DVec2::new(215.0, 20.0));
    let m = measured(&h);
    assert!(matches!(m, Measurement::ToLine { .. }), "{m:?}");
    let agent = agent_measure(&h, json!({ "a": [160, 20], "b": line.to_string() }));
    assert!(
        (m.distance().unwrap() - mm(&agent["distance_to_line"])).abs() < 1e-6,
        "{m:?} {agent}"
    );
    assert_eq!(snapshot(&h), before, "measuring changed the drawing");
}

#[test]
fn a_click_inside_a_closed_area_gives_the_agents_area_and_perimeter() {
    let Some(mut h) = harness() else { return };
    shapes(&mut h);
    let before = snapshot(&h);
    click_world(&mut h, DVec2::new(50.0, 30.0));
    assert!(!h.state().tool.is_busy(), "an area takes one click");
    let Measurement::Area {
        area, perimeter, ..
    } = measured(&h)
    else {
        panic!("not an area: {:?}", measured(&h));
    };
    let agent = agent_measure(&h, json!({ "inside": [50, 30] }));
    assert!((area - mm(&agent["area_mm2"])).abs() < 1e-6, "{agent}");
    assert!(
        (perimeter - mm(&agent["perimeter"])).abs() < 1e-6,
        "{agent}"
    );
    assert!((area - 6000.0).abs() < 1e-6 && (perimeter - 320.0).abs() < 1e-6);
    let hint = h.state().tool.hint();
    assert!(hint.starts_with("Area "), "{hint}");
    assert_eq!(snapshot(&h), before, "measuring changed the drawing");
}

#[test]
fn ctrl_d_picks_the_measure_tool() {
    let Some(mut h) = harness() else { return };
    h.event_modifiers(
        Event::Key {
            key: Key::D,
            physical_key: Some(Key::D),
            pressed: true,
            repeat: false,
            modifiers: EguiModifiers::COMMAND,
        },
        EguiModifiers::COMMAND,
    );
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Measure);
}

/// A right-click on the canvas, where the world point `p` is.
fn right_click_world(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let pos = screen(h, p);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

#[test]
fn right_click_cancels_the_first_pick_and_clears_the_readout() {
    let Some(mut h) = harness() else { return };
    shapes(&mut h);
    let before = snapshot(&h);
    // Halfway through: the first pick goes.
    click_world(&mut h, DVec2::new(0.0, 0.0));
    assert!(h.state().tool.is_busy());
    right_click_world(&mut h, DVec2::new(140.0, 80.0));
    assert!(!h.state().tool.is_busy(), "the first pick is still there");
    assert!(h.state().tool.measured().is_none());
    // After a measurement: the readout goes, and the tool stays Measure.
    click_world(&mut h, DVec2::new(0.0, 0.0));
    click_world(&mut h, DVec2::new(100.0, 60.0));
    assert!(h.state().tool.measured().is_some());
    right_click_world(&mut h, DVec2::new(140.0, 80.0));
    assert!(
        h.state().tool.measured().is_none(),
        "the readout is still there"
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Measure);
    assert_eq!(snapshot(&h), before, "measuring changed the drawing");
}
