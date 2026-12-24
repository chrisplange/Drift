//! The colour picker in the app: its eyedropper taking a colour off the canvas, and the
//! picker at the large screens it is reviewed on.

use drift_core::{LayerId, Rgb};

use super::*;

/// The app at `size` points and `scale` pixels a point, or `None` without a graphics adapter.
fn app_at(size: [f32; 2], scale: f32) -> Option<Harness<'static, DriftApp>> {
    if !crate::test_gpu::available() {
        return None;
    }
    let mut h = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| DriftApp::new(cc));
    h.run();
    Some(h)
}

/// Three coloured layers over Layer 1, the Layers panel showing.
fn layers(h: &mut Harness<'_, DriftApp>) -> LayerId {
    let ids = {
        let ed = &mut h.state_mut().drawing.editor;
        let ids = ["A-WALL", "A-DOOR", "A-GLAZ"].map(|n| ed.add_layer(n));
        for (id, c) in ids
            .iter()
            .zip([[0xc9, 0x6f, 0x4a], [0x3a, 0x86, 0xff], [0x7d, 0x8c, 0x5c]])
        {
            let mut layer = ed.doc.layer(*id).cloned().unwrap();
            layer.color = Some(Rgb(c));
            ed.update_layer(*id, layer);
        }
        ids
    };
    h.state_mut().show_panel(Panel::Layers);
    h.run();
    h.run();
    ids[0]
}

fn click_at(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

fn open_picker(h: &mut Harness<'_, DriftApp>) {
    let at = h.get_by_label("A-WALL stroke color").rect().center();
    click_at(h, at);
    h.run();
}

#[test]
fn the_eyedropper_takes_a_colour_off_the_canvas() {
    let Some(mut h) = app_at([1280.0, 800.0], 1.0) else {
        return;
    };
    let wall = layers(&mut h);
    open_picker(&mut h);
    h.get_by_label("Eyedropper").click();
    // The screenshot it asks for comes back a frame or two later.
    for _ in 0..4 {
        h.run();
    }
    // A point on the canvas, and what the window shows there.
    let canvas = h.state().drawing.view.canvas_rect;
    let at = canvas.center() + egui::vec2(-217.0, 131.0);
    let image = h.render().expect("render");
    let px = image.get_pixel(at.x as u32, at.y as u32).0;
    click_at(&mut h, at);
    h.run();
    let layer = h.state().drawing.editor.doc.layer(wall).cloned().unwrap();
    assert_eq!(layer.color, Some(Rgb([px[0], px[1], px[2]])));
    // The click went to the eyedropper, not the canvas: nothing was picked or drawn, and
    // the picker is still open for more changes.
    assert!(h.state().drawing.editor.selection.is_empty());
    assert!(h.query_by_label("Swatch group").is_some());
}

/// The picker at 3440x1440 and at 4K with 150% scaling, for review: the whole window and the
/// picker close up, in `target/tmp`.
#[test]
#[ignore]
fn colour_picker_at_large_sizes() {
    for (name, size, scale) in [
        ("3440x1440", [3440.0, 1440.0], 1.0),
        ("4k-150", [2560.0, 1440.0], 1.5),
    ] {
        for (view, tab, group, model) in [
            ("sliders", "Sliders", "Tailwind", "OKLCH"),
            ("swatches", "Swatches", "RAL Classic", "HSL"),
            ("drawing", "Sliders", "In this drawing", "HSL"),
        ] {
            let Some(mut h) = app_at(size, scale) else {
                return;
            };
            layers(&mut h);
            open_picker(&mut h);
            for label in [tab, model] {
                if let Some(n) = h.query_by_label(label) {
                    n.click();
                    h.run();
                    h.run();
                }
            }
            h.get_by_label("Swatch group").click();
            h.run();
            h.get_by_label(group).click();
            h.run();
            h.run();
            // The pointer resting over a swatch, as when choosing one.
            let over = h.get_by_label("Swatch group").rect().center() + egui::vec2(-40.0, 60.0);
            h.hover_at(over);
            h.run();
            h.run();
            let image = h.render().expect("render");
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
            std::fs::create_dir_all(&dir).expect("create target/tmp");
            image
                .save(dir.join(format!("colour-picker-{view}-{name}.png")))
                .expect("save png");
            // Close up (cropped by hand for the PR): the picker and the row it opened from,
            // in pixels.
            let top = h.get_by_label("Eyedropper").rect();
            let row = h.get_by_label("A-WALL stroke color").rect();
            let left = (top.left() - 24.0).min(row.left() - 24.0).max(0.0);
            let right = (top.left() + 320.0).max(row.right() + 24.0);
            let bottom = top.top() + if view == "swatches" { 470.0 } else { 400.0 };
            let up = (top.top() - 40.0).max(0.0);
            std::fs::write(
                dir.join(format!("colour-picker-{view}-{name}.crop")),
                format!(
                    "{} {} {} {}",
                    left * scale,
                    up * scale,
                    right * scale,
                    bottom * scale
                ),
            )
            .expect("save crop");
        }
    }
}

/// Opening the list of groups leaves the picker where it was, on both tabs.
#[test]
fn choosing_a_group_does_not_move_the_picker() {
    let Some(mut h) = app_at([1280.0, 800.0], 1.0) else {
        return;
    };
    layers(&mut h);
    open_picker(&mut h);
    for tab in ["Sliders", "Swatches"] {
        h.get_by_label(tab).click();
        h.run();
        h.run();
        let before = h.get_by_label("Eyedropper").rect();
        h.get_by_label("Swatch group").click();
        for _ in 0..4 {
            h.run();
        }
        assert!(h.query_by_label("New group").is_some());
        assert_eq!(h.get_by_label("Eyedropper").rect(), before, "{tab}");
        // A press outside closes the list, not the picker.
        click_at(&mut h, Pos2::new(640.0, 20.0));
        assert!(h.query_by_label("New group").is_none());
        assert_eq!(h.get_by_label("Eyedropper").rect(), before, "{tab}");
        h.get_by_label("Swatch group").click();
        h.run();
        h.run();
        // Nor does going to a group with another number of swatches.
        h.get_by_label("Recent").click();
        for _ in 0..4 {
            h.run();
        }
        assert_eq!(h.get_by_label("Eyedropper").rect(), before, "{tab}");
    }
}

/// The pixels shown in each quadrant round `at`, off the crosshair's lines: upper right,
/// upper left, lower left, lower right.
fn quadrants(h: &mut Harness<'_, DriftApp>, at: Pos2) -> [Vec<[u8; 4]>; 4] {
    let image = h.render().expect("render");
    [(1, -1), (-1, -1), (-1, 1), (1, 1)].map(|(sx, sy)| {
        (3..24)
            .flat_map(|x| (3..24).map(move |y| (x * sx, y * sy)))
            .map(|(dx, dy)| {
                let (x, y) = (at.x as i32 + dx, at.y as i32 + dy);
                image.get_pixel(x as u32, y as u32).0
            })
            .collect()
    })
}

/// While a click would pick up a fill's style, the crosshair has the eyedropper in its upper
/// right quadrant, and nowhere else; with Alt held too.
#[test]
fn the_crosshair_shows_the_fill_tools_eyedropper() {
    let Some(mut h) = app_at([1280.0, 800.0], 1.0) else {
        return;
    };
    h.state_mut().set_tool(ToolKind::Fill);
    h.run();
    let at = h.state().drawing.view.canvas_rect.center() + egui::vec2(-217.0, 131.0);
    h.hover_at(at);
    h.run();
    let plain = quadrants(&mut h, at);
    h.state_mut().drawing.editor.fill_eyedropper = true;
    h.run();
    let armed = quadrants(&mut h, at);
    let changed = std::iter::zip(&plain[0], &armed[0]).filter(|(a, b)| a != b);
    assert!(changed.count() > 40);
    assert!(plain[1..] == armed[1..], "only the upper right quadrant");
    // Put away, it goes; holding Alt brings it back.
    h.state_mut().drawing.editor.fill_eyedropper = false;
    h.run();
    let off = quadrants(&mut h, at);
    assert!(plain == off);
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    h.run();
    let alt = quadrants(&mut h, at);
    assert!(armed == alt);
}
