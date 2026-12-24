//! Levels, coordinates and slopes: placed with the tool, dragged, and measured from another
//! point.

use drift_core::{Anchor, Annotation, AnnotationId, EntityId, SlopeFormat, SpotKind};

use super::*;

/// A section drawn: a ground line at y = 0, a floor at y = 24, and a ramp between them.
fn section() -> Option<(Harness<'static, DriftApp>, [EntityId; 3])> {
    let mut h = harness()?;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let lines = [
        ((-60.0, 0.0), (60.0, 0.0)),
        ((-20.0, 24.0), (60.0, 24.0)),
        ((-55.0, 4.0), (-31.0, 6.0)),
    ]
    .map(|(a, b)| {
        let (p, q) = (ed.doc.add_point(a.into()), ed.doc.add_point(b.into()));
        ed.doc.add_line(p, q).unwrap()
    });
    ed.commit("Section");
    h.state_mut().grid_snap = false;
    h.run();
    Some((h, lines))
}

fn spots(h: &Harness<'_, DriftApp>) -> Vec<(AnnotationId, Annotation)> {
    let doc = &h.state().drawing.editor.doc;
    doc.annotations().map(|(id, a)| (id, a.clone())).collect()
}

/// What marker `k` says.
fn says(h: &Harness<'_, DriftApp>, k: usize) -> String {
    let doc = &h.state().drawing.editor.doc;
    crate::notes::spot_text(doc, &spots(h)[k].1, &doc.draft_style()).expect("a marker")
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

#[test]
fn the_spot_tool_places_a_level_on_a_section_line() {
    let Some((mut h, [ground, floor, ramp])) = section() else {
        return;
    };
    h.state_mut().switch_tool(ToolKind::Spot);
    h.run();
    // On the floor line, not at an end or its middle, the text to the right.
    click_world(&mut h, DVec2::new(0.0, 24.0));
    assert!(h.state().tool.is_busy());
    click_world(&mut h, DVec2::new(15.0, 30.0));
    assert_eq!(depth(&h), 2, "one undo step");
    let (id, level) = spots(&h).remove(0);
    let Annotation::Spot {
        at, what, label, ..
    } = level
    else {
        panic!("{level:?}");
    };
    assert!(
        matches!(at, Anchor::Curve { curve, t } if curve == floor && (t - 0.25).abs() < 0.02),
        "{at:?}"
    );
    assert_eq!(what, SpotKind::Level { datum: None });
    assert!(label.x > 10.0 && label.y == 0.0, "{label:?}");
    assert_eq!(says(&h, 0), "+24");
    assert_eq!(h.state().drawing.editor.selected_annotation, Some(id));
    // It follows the line.
    let ends = h.state().drawing.editor.doc.get(floor).unwrap().kind;
    let EntityKind::Line { a, b } = ends else {
        panic!("a line");
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    for p in [a, b] {
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at + DVec2::new(0.0, 6.0)).unwrap();
    }
    ed.commit("Raise");
    assert_eq!(says(&h, 0), "+30");

    // Space, twice: a slope, which only a line has.
    h.key_press(Key::Space);
    h.run();
    h.key_press(Key::Space);
    h.run();
    click_world(&mut h, DVec2::new(20.0, -30.0));
    assert!(!h.state().tool.is_busy(), "nothing there");
    click_world(&mut h, DVec2::new(-49.0, 4.5));
    click_world(&mut h, DVec2::new(-49.0, 12.0));
    assert_eq!(says(&h, 1), "1:12");
    let slope = SpotKind::Slope {
        show: SlopeFormat::Ratio,
    };
    assert!(
        matches!(&spots(&h)[1].1, Annotation::Spot { at: Anchor::Curve { curve, .. }, what, .. }
            if *curve == ramp && *what == slope)
    );
    let _ = ground;
}

#[test]
fn a_level_is_measured_from_a_picked_point_and_the_next_one_too() {
    let Some((mut h, [_, floor, _])) = section() else {
        return;
    };
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let id = ed
            .doc
            .add_annotation(Annotation::Spot {
                at: Anchor::Curve {
                    curve: floor,
                    t: 0.5,
                },
                what: SpotKind::Level { datum: None },
                label: DVec2::new(10.0, 0.0),
                prefix: "FFL".into(),
                suffix: String::new(),
                text: String::new(),
            })
            .unwrap();
        ed.commit("Level");
        ed.selected_annotation = Some(id);
        id
    };
    h.run();
    assert_eq!(says(&h, 0), "FFL +24");
    let steps = depth(&h);
    // Its Inspector: click Origin, then the ramp's top end.
    h.get_by_label("Origin").click();
    h.run();
    click_world(&mut h, DVec2::new(5.0, 50.0));
    assert_eq!(depth(&h), steps, "no point there: it goes on asking");
    click_world(&mut h, DVec2::new(-31.0, 6.0));
    assert_eq!((says(&h, 0), depth(&h)), ("FFL +18".into(), steps + 1));
    assert_eq!(h.state().drawing.editor.selected_annotation, Some(id));
    // Another level is measured from there as well.
    h.state_mut().switch_tool(ToolKind::Spot);
    h.run();
    click_world(&mut h, DVec2::new(40.0, 0.0));
    click_world(&mut h, DVec2::new(45.0, 10.0));
    assert_eq!(says(&h, 1), "-6");
}

#[test]
fn a_level_dragged_keeps_its_height() {
    let Some((mut h, [_, floor, _])) = section() else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc
        .add_annotation(Annotation::Spot {
            at: Anchor::Curve {
                curve: floor,
                t: 0.5,
            },
            what: SpotKind::Level { datum: None },
            label: DVec2::new(10.0, 0.0),
            prefix: String::new(),
            suffix: String::new(),
            text: String::new(),
        })
        .unwrap();
    ed.commit("Level");
    h.run();
    let steps = depth(&h);
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let layouts = h.state().layout_notes(&painter, &screen_map(&h));
    let from = layouts[0].text.as_ref().unwrap().center;
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(from + egui::vec2(-15.0, 8.0) * k as f32);
        h.run();
    }
    button(&h, from + egui::vec2(-60.0, 32.0), false);
    h.run();
    assert_eq!(depth(&h), steps + 1, "one undo step");
    assert!(
        matches!(spots(&h)[0].1, Annotation::Spot { label, .. } if label.x < 9.0 && label.y == 0.0),
        "{:?}",
        spots(&h)
    );
    assert_eq!(says(&h, 0), "+24");
}

/// A picture of each kind of marker on the drawn section, for review:
/// `target/tmp/drift_spots.png`.
#[test]
#[ignore = "writes a picture to look at"]
fn spots_for_review() {
    let Some((mut h, [ground, floor, ramp])) = section() else {
        return;
    };
    let on = |curve, t| Anchor::Curve { curve, t };
    let level = SpotKind::Level { datum: None };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    for (at, what, label, prefix) in [
        (on(floor, 0.9), level, DVec2::new(20.0, 0.0), "FFL"),
        (on(ground, 0.05), level, DVec2::new(-12.0, 0.0), ""),
        (
            on(floor, 0.0),
            SpotKind::Coordinates { base: None },
            DVec2::new(-10.0, 16.0),
            "",
        ),
        (
            on(ramp, 0.5),
            SpotKind::Slope {
                show: SlopeFormat::Ratio,
            },
            DVec2::new(0.0, 4.0),
            "",
        ),
    ] {
        ed.doc
            .add_annotation(Annotation::Spot {
                at,
                what,
                label,
                prefix: prefix.into(),
                suffix: String::new(),
                text: String::new(),
            })
            .unwrap();
    }
    ed.commit("Markers");
    let first = spots(&h)[0].0;
    h.state_mut().drawing.editor.selected_annotation = Some(first);
    let fit = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(fit);
    h.run();
    h.run();
    save_png("drift_spots.png", &mut h);
}

/// The owner's levels in metres (#805): a named style in metres, followed by a level.
#[test]
fn a_level_reads_in_the_metres_of_the_style_it_follows() {
    use drift_core::{AnnotationRef, LengthFormat, NamedStyle, StyleOverride};
    let Some((mut h, _)) = section() else { return };
    h.state_mut().switch_tool(ToolKind::Spot);
    h.run();
    click_world(&mut h, DVec2::new(0.0, 24.0));
    click_world(&mut h, DVec2::new(15.0, 30.0));
    let id = spots(&h)[0].0;
    let style = NamedStyle {
        name: "Levels".into(),
        look: StyleOverride {
            unit: Some(LengthFormat::Metre),
            decimals: Some(3),
            trailing_zeros: Some(true),
            ..Default::default()
        },
        note: None,
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let style = ed.doc.add_named_style(style).unwrap();
    ed.commit("Style");
    let r = AnnotationRef::Annotation(id);
    let picked = [drift_edit::match_props::Annotated::Model(r)];
    let pick = drift_edit::named_styles::StylePick::Follow(Some(style));
    assert_eq!(ed.pick_named_style(&picked, &pick), Ok(true));
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let text = crate::notes::spot_text(doc, &spots(&h)[0].1, &doc.draft_style_for(r));
    assert_eq!(text.as_deref(), Some("+0.024"));
    // The Inspector says what is drawn, and has the rows to change it by.
    assert!(h.query_by_label("+0.024").is_some());
    for row in ["Units", "Round to", "Zeros"] {
        assert!(h.query_by_label(row).is_some(), "{row}");
    }
}
