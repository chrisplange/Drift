//! Section and elevation mark styles: chosen in Drawing settings (and undone), drawn and
//! picked in each, and rendered for review at 3440 × 1440 and 4K in both looks.

use drift_core::{Annotation, MarkStyle};

use super::*;

/// A 4.2 × 3 m room with a section across it and an elevation mark looking at its back wall,
/// in `style`; the room in view.
fn room_with_marks(h: &mut Harness<'_, DriftApp>, style: MarkStyle) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_draft_style(drift_core::DraftStyle {
        mark: style,
        scale: 50.0,
        ..ed.doc.draft_style()
    });
    let corners = [(0.0, 0.0), (4200.0, 0.0), (4200.0, 3000.0), (0.0, 3000.0)]
        .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
    for k in 0..4 {
        ed.doc.add_line(corners[k], corners[(k + 1) % 4]).unwrap();
    }
    ed.doc
        .add_annotation(Annotation::Section {
            set: Default::default(),
            via: Vec::new(),
            a: DVec2::new(-600.0, 1500.0),
            b: DVec2::new(4800.0, 1500.0),
            label: "A".into(),
            sheet: "A-301".into(),
            flip: false,
            view: None,
        })
        .unwrap();
    ed.doc
        .add_annotation(Annotation::Elevation {
            set: Default::default(),
            more: Vec::new(),
            at: DVec2::new(2100.0, 600.0),
            angle: 90.0,
            label: "1".into(),
            sheet: "A-401".into(),
            view: None,
        })
        .unwrap();
    ed.doc
        .add_annotation(Annotation::Elevation {
            set: Default::default(),
            more: Vec::new(),
            at: DVec2::new(3400.0, 2300.0),
            angle: 20.0,
            label: "2".into(),
            sheet: String::new(),
            view: None,
        })
        .unwrap();
    ed.commit("Room with marks");
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-1500.0, -800.0),
        max: DVec2::new(5700.0, 3800.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.event(Event::PointerGone);
    h.run();
    h.run();
}

/// The marks as laid out on the canvas now.
fn mark_layouts(h: &Harness<'_, DriftApp>) -> Vec<crate::notes::NoteLayout> {
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let map = screen_map(h);
    h.state()
        .anno_space(&map)
        .layout_annotations(&painter, &h.state().drawing.editor.doc)
}

/// Where the elevation mark labelled `label` has its flag's middle, on screen.
fn flag_centre(h: &Harness<'_, DriftApp>, label: &str) -> Pos2 {
    let layouts = mark_layouts(h);
    let doc = &h.state().drawing.editor.doc;
    let l = layouts
        .iter()
        .find(|l| {
            matches!(doc.annotation(l.id), Some(Annotation::Elevation { label: x, .. }) if x == label)
        })
        .expect("the mark is laid out");
    // The teardrop's points round its circle (after its tip) average near its middle.
    let (crate::notes::Mark::Solid(points) | crate::notes::Mark::Band { outer: points, .. }) =
        &l.marks[0]
    else {
        panic!("a flag starts with its teardrop");
    };
    let ring = &points[1..];
    let (a, b) = (ring[0], ring[ring.len() / 2]);
    let far = ring[ring.len() - 1];
    // The circle through three of its points.
    let d = 2.0 * (a.x * (b.y - far.y) + b.x * (far.y - a.y) + far.x * (a.y - b.y));
    let sq = |p: Pos2| p.to_vec2().length_sq();
    Pos2::new(
        (sq(a) * (b.y - far.y) + sq(b) * (far.y - a.y) + sq(far) * (a.y - b.y)) / d,
        (sq(a) * (far.x - b.x) + sq(b) * (a.x - far.x) + sq(far) * (b.x - a.x)) / d,
    )
}

#[test]
fn mark_style_is_chosen_in_drawing_settings_and_undoes() {
    let Some(mut h) = harness() else { return };
    room_with_marks(&mut h, MarkStyle::Solid);
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Drafting);
    h.run();
    h.run();
    // The combo shows the drawing's style; choosing another sets it, as one undo step.
    h.get_by_value("Solid teardrop").scroll_to_me();
    h.run();
    h.get_by_value("Solid teardrop").click();
    h.run();
    h.run();
    h.get_by_label("Ring with caption").click();
    h.run();
    h.run();
    assert_eq!(
        h.state().drawing.editor.doc.draft_style().mark,
        MarkStyle::Caption
    );
    // Every mark follows: the caption is written beside its ring.
    assert!(mark_layouts(&h).iter().any(|l| {
        l.marks
            .iter()
            .any(|m| matches!(m, crate::notes::Mark::Text(t, _) if t.text == "A-401"))
    }));
    h.state_mut().undo();
    h.run();
    assert_eq!(
        h.state().drawing.editor.doc.draft_style().mark,
        MarkStyle::Solid
    );
    // The solid teardrop cuts its text out.
    assert!(mark_layouts(&h).iter().any(|l| {
        l.marks
            .iter()
            .any(|m| matches!(m, crate::notes::Mark::PaperText(t, _) if t.text == "A-401"))
    }));
}

#[test]
fn a_mark_is_picked_by_its_flag_in_every_style() {
    let Some(mut h) = harness() else { return };
    for style in MarkStyle::ALL {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let ids: Vec<_> = ed.doc.annotations().map(|(id, _)| id).collect();
        for id in ids {
            ed.doc.remove_annotation(id);
        }
        ed.commit("Clear");
        room_with_marks(&mut h, style);
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().drawing.editor.selected_annotation = None;
        h.run();
        // A click on the flag's middle (on the label) picks the mark.
        let at = flag_centre(&h, "1");
        h.hover_at(at);
        h.run();
        button(&h, at, true);
        h.run();
        button(&h, at, false);
        h.run();
        let picked = h.state().drawing.editor.selected_annotation;
        let doc = &h.state().drawing.editor.doc;
        assert!(
            matches!(picked.and_then(|id| doc.annotation(id)), Some(Annotation::Elevation { label, .. }) if label == "1"),
            "{style:?}: {picked:?}"
        );
    }
}

/// Renders for review: each style in the dark and light looks at 3440 × 1440 and on a 4K
/// screen at 150 % (3840 × 2160 pixels), and a close-up of the marks, saved to
/// `target/tmp/drift_marks_{style}_{theme}_{size}.png`. The elevation mark labelled 1 is
/// picked in the close-up, the section hovered.
///
/// ```text
/// cargo test -p drift-app --lib mark_styles_for_review -- --ignored --nocapture
/// ```
#[test]
#[ignore]
fn mark_styles_for_review() {
    if !crate::test_gpu::available() {
        return;
    }
    for style in MarkStyle::ALL {
        let name = match style {
            MarkStyle::Ring => "ring",
            MarkStyle::Solid => "solid",
            MarkStyle::Caption => "caption",
        };
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            for (points, scale, size) in [
                ([3440.0, 1440.0], 1.0, "3440x1440"),
                ([2560.0, 1440.0], 1.5, "3840x2160"),
            ] {
                let mut h = Harness::builder()
                    .with_size(points)
                    .with_pixels_per_point(scale)
                    .wgpu_setup(crate::test_gpu::setup())
                    .build_eframe(|cc| DriftApp::new(cc));
                h.ctx.set_theme(if dark {
                    egui::Theme::Dark
                } else {
                    egui::Theme::Light
                });
                h.run();
                room_with_marks(&mut h, style);
                h.state_mut().status = None;
                h.run();
                save_png(&format!("drift_marks_{name}_{theme}_{size}.png"), &mut h);
                if size != "3440x1440" {
                    continue;
                }
                // Close up: the elevation marks and the section's right-hand flag, one
                // picked and one hovered.
                h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
                    min: DVec2::new(1500.0, 300.0),
                    max: DVec2::new(5400.0, 2600.0),
                });
                h.run();
                h.state_mut().drawing.view.fit_target = None;
                h.run();
                let id = h
                    .state()
                    .drawing
                    .editor
                    .doc
                    .annotations()
                    .find(|(_, a)| matches!(a, Annotation::Elevation { label, .. } if label == "1"))
                    .map(|(id, _)| id);
                h.state_mut().drawing.editor.selected_annotation = id;
                let hover = flag_centre(&h, "2");
                h.hover_at(hover);
                h.run();
                h.run();
                save_png(&format!("drift_marks_{name}_{theme}_closeup.png"), &mut h);
            }
        }
    }
}
