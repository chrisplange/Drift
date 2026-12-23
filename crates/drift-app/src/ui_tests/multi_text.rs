//! Several picked texts and notes edited at once in the Inspector (#643), and typing or
//! dragging in a field as one undo step about one thing (#604).

use drift_core::{Annotation, NoteStyle, SketchText, TextId};
use egui::accesskit::Role;

use super::*;

/// The app with the Inspector shown, fitted to the texts' corner of the drawing.
fn inspector() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    h.state_mut().show_panel(crate::dock::Panel::Inspector);
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-20.0, -20.0),
        max: DVec2::new(120.0, 80.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    Some(h)
}

/// Two texts of different heights, both picked.
fn two_texts(h: &mut Harness<'_, DriftApp>) -> [TextId; 2] {
    let ed = &mut h.state_mut().drawing.editor;
    let a = ed.add_text(SketchText::new("ONE", DVec2::ZERO, 5.0));
    let b = ed.add_text(SketchText::new("TWO", DVec2::new(0.0, 30.0), 8.0));
    ed.selection.clear();
    ed.selected_texts = [a, b].into();
    h.run();
    h.run();
    [a, b]
}

/// The number field on the Inspector row named `row` (the first such row).
fn number_on_row(h: &Harness<'_, DriftApp>, row: &str) -> egui::Pos2 {
    let y = h
        .query_all_by_label(row)
        .next()
        .unwrap_or_else(|| panic!("a {row} row"))
        .rect()
        .center()
        .y;
    h.get_all_by_role(Role::SpinButton)
        .map(|n| n.rect())
        .find(|r| (r.center().y - y).abs() < 8.0)
        .unwrap_or_else(|| panic!("the {row} number"))
        .center()
}

fn pointer(h: &mut Harness<'_, DriftApp>, at: egui::Pos2, pressed: Option<bool>) {
    h.event(Event::PointerMoved(at));
    if let Some(pressed) = pressed {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
    }
    h.run();
}

/// Drag the number on `row` to the right over several frames.
fn drag_number(h: &mut Harness<'_, DriftApp>, row: &str) {
    let at = number_on_row(h, row);
    pointer(h, at, Some(true));
    for dx in [4.0, 10.0, 20.0, 30.0, 40.0] {
        pointer(h, at + egui::vec2(dx, 0.0), None);
    }
    pointer(h, at + egui::vec2(40.0, 0.0), Some(false));
    h.run();
}

fn heights(h: &Harness<'_, DriftApp>, ids: &[TextId]) -> Vec<f64> {
    let doc = &h.state().drawing.editor.doc;
    ids.iter().map(|id| doc.text(*id).unwrap().height).collect()
}

#[test]
fn several_texts_show_their_fields_with_mixed_values() {
    let Some(mut h) = inspector() else { return };
    two_texts(&mut h);
    assert!(h.query_by_label("2 texts").is_some(), "the texts' section");
    for row in ["Height", "Angle", "Align", "Spacing", "Font", "Type"] {
        assert!(h.query_by_label(row).is_some(), "the {row} row");
    }
    // The heights differ; the font is the same.
    assert!(h.query_by_value("Mixed").is_some() || h.query_by_label("Mixed").is_some());
}

#[test]
fn a_dragged_height_sets_every_text_in_one_undo_step() {
    let Some(mut h) = inspector() else { return };
    let ids = two_texts(&mut h);
    let depth = h.state().drawing.editor.history.undo_depth();
    drag_number(&mut h, "Height");
    let now = heights(&h, &ids);
    assert_eq!(now[0], now[1], "one height for both: {now:?}");
    assert_ne!(now, vec![5.0, 8.0], "the drag changed them");
    assert_eq!(
        h.state().drawing.editor.history.undo_depth(),
        depth + 1,
        "the drag is one step"
    );
    h.state_mut().undo();
    h.run();
    assert_eq!(
        heights(&h, &ids),
        vec![5.0, 8.0],
        "undo puts back each one's own"
    );
}

#[test]
fn bold_on_several_texts_leaves_their_heights() {
    let Some(mut h) = inspector() else { return };
    let ids = two_texts(&mut h);
    h.get_by_label("B").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert!(ids.iter().all(|id| doc.text(*id).unwrap().bold));
    assert_eq!(heights(&h, &ids), vec![5.0, 8.0]);
}

#[test]
fn a_dragged_height_on_one_text_is_one_undo_step() {
    let Some(mut h) = inspector() else { return };
    let id = h
        .state_mut()
        .drawing
        .editor
        .add_text(SketchText::new("ONE", DVec2::ZERO, 5.0));
    h.state_mut().drawing.editor.selected_texts = [id].into();
    h.run();
    h.run();
    let depth = h.state().drawing.editor.history.undo_depth();
    drag_number(&mut h, "Height");
    assert_ne!(heights(&h, &[id]), vec![5.0]);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
}

#[test]
fn several_notes_take_one_size() {
    let Some(mut h) = inspector() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut ids = Vec::new();
    for (y, height) in [(0.0, Some(3.0)), (20.0, None)] {
        let note = Annotation::Note {
            text: "NOTE".into(),
            at: DVec2::new(0.0, y),
            leaders: Vec::new(),
            style: NoteStyle {
                height,
                ..NoteStyle::default()
            },
        };
        ids.push(ed.doc.add_annotation(note).unwrap());
    }
    ed.commit("Notes");
    ed.selection.clear();
    ed.selected_annotation = Some(ids[0]);
    ed.annotation_picks = ids
        .iter()
        .map(|id| drift_core::AnnotationRef::Annotation(*id))
        .collect();
    h.run();
    h.run();
    assert!(h.query_by_label("2 notes").is_some(), "the notes' section");
    let depth = h.state().drawing.editor.history.undo_depth();
    drag_number(&mut h, "Size");
    let doc = &h.state().drawing.editor.doc;
    let sizes: Vec<Option<f64>> = ids
        .iter()
        .map(|id| match doc.annotation(*id) {
            Some(Annotation::Note { style, .. }) => style.height,
            _ => None,
        })
        .collect();
    assert!(sizes[0].is_some() && sizes[0] == sizes[1], "{sizes:?}");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
}

/// Two views, A and B, on no sheet.
fn two_views(h: &mut Harness<'_, DriftApp>) -> [drift_core::ViewId; 2] {
    let ed = &mut h.state_mut().drawing.editor;
    let crop = drift_core::Bounds {
        min: DVec2::ZERO,
        max: DVec2::new(10.0, 10.0),
    };
    ed.doc.begin();
    let a = ed.doc.add_view(drift_core::View::new("A", crop, 1.0));
    let b = ed.doc.add_view(drift_core::View::new("B", crop, 1.0));
    ed.commit("Views");
    [a, b]
}

fn renamed(h: &mut Harness<'_, DriftApp>, id: drift_core::ViewId, name: &str) {
    let mut v = h.state().drawing.editor.doc.view(id).unwrap().clone();
    v.name = name.into();
    h.state_mut().update_view(id, v, true);
}

fn name(h: &Harness<'_, DriftApp>, id: drift_core::ViewId) -> String {
    h.state().drawing.editor.doc.view(id).unwrap().name.clone()
}

#[test]
fn typing_a_second_views_name_is_its_own_step() {
    let Some(mut h) = harness() else { return };
    let [a, b] = two_views(&mut h);
    renamed(&mut h, a, "A2");
    renamed(&mut h, b, "B2");
    h.state_mut().undo();
    assert_eq!((name(&h, a), name(&h, b)), ("A2".into(), "B".into()));
}

#[test]
fn one_run_of_typing_is_one_step_and_coming_back_is_another() {
    let Some(mut h) = harness() else { return };
    let [a, _] = two_views(&mut h);
    let depth = h.state().drawing.editor.history.undo_depth();
    renamed(&mut h, a, "A1");
    renamed(&mut h, a, "A12");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    // A frame with no field holding the keyboard: the field was left.
    h.run();
    renamed(&mut h, a, "A123");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 2);
    h.state_mut().undo();
    assert_eq!(name(&h, a), "A12");
}

#[test]
fn typing_after_an_undo_starts_a_new_step() {
    let Some(mut h) = harness() else { return };
    let [a, b] = two_views(&mut h);
    renamed(&mut h, b, "B2");
    renamed(&mut h, a, "A2");
    h.state_mut().undo();
    renamed(&mut h, a, "A3");
    h.state_mut().undo();
    // The undo of A3 leaves B2: it didn't fold into B's step.
    assert_eq!((name(&h, a), name(&h, b)), ("A".into(), "B2".into()));
}

/// The number field on the Inspector row named `row`.
fn number_on_row_rect(h: &Harness<'_, DriftApp>, row: &str) -> egui::Rect {
    let y = h
        .query_all_by_label(row)
        .next()
        .unwrap_or_else(|| panic!("a {row} row"))
        .rect()
        .center()
        .y;
    h.get_all_by_role(Role::SpinButton)
        .map(|n| n.rect())
        .find(|r| (r.center().y - y).abs() < 8.0)
        .unwrap_or_else(|| panic!("the {row} number"))
}

#[test]
fn several_notes_dont_widen_the_inspector() {
    let Some(mut h) = inspector() else { return };
    two_texts(&mut h);
    // A full-width field's right edge: the dock's right edge inside its margin. (Not the
    // hint's: wrapped text ends where its words do, which differs with the platform's fonts.)
    let texts = number_on_row_rect(&h, "Height").right();
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids: Vec<_> = [Some(3.0), Some(4.0)]
        .into_iter()
        .enumerate()
        .map(|(i, height)| {
            let note = Annotation::Note {
                text: "NOTE".into(),
                at: DVec2::new(60.0, 20.0 * i as f64),
                leaders: Vec::new(),
                style: NoteStyle {
                    height,
                    ..NoteStyle::default()
                },
            };
            ed.doc.add_annotation(note).unwrap()
        })
        .collect();
    ed.commit("Notes");
    ed.selected_texts.clear();
    ed.selected_annotation = Some(ids[0]);
    ed.annotation_picks = ids
        .iter()
        .map(|id| drift_core::AnnotationRef::Annotation(*id))
        .collect();
    for _ in 0..4 {
        h.run();
    }
    // The size field and its reset button share the row, as wide as the texts' rows.
    let style = h.get_by_label("Style").rect();
    assert!(
        style.right() <= texts + 0.5,
        "{} past {texts}",
        style.right()
    );
    // The notes' own size field ends before it: the dock didn't grow.
    assert!(number_on_row_rect(&h, "Size").right() < style.left());
}

#[test]
fn a_leaders_row_is_one_line_with_its_delete_at_the_end() {
    let Some(mut h) = inspector() else { return };
    let leader = |x: f64| drift_core::Leader {
        to: drift_core::Anchor::Free(DVec2::new(x, -10.0)),
        end: drift_core::LeaderEnd::Arrow,
        shape: drift_core::LeaderShape::Straight,
        shoulder: true,
        shoulder_len: drift_core::Leader::SHOULDER,
        size: None,
        attach: drift_core::Attach::Top,
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed
        .doc
        .add_annotation(Annotation::Note {
            text: "NOTE".into(),
            at: DVec2::new(10.0, 10.0),
            leaders: vec![leader(0.0), leader(30.0)],
            style: NoteStyle::default(),
        })
        .unwrap();
    ed.commit("Note");
    ed.selection.clear();
    ed.selected_annotation = Some(id);
    for _ in 0..3 {
        h.run();
    }
    let deletes: Vec<egui::Rect> = h.query_all_by_label("×").map(|n| n.rect()).collect();
    let shoulders: Vec<egui::Rect> = h.query_all_by_label("Shoulder").map(|n| n.rect()).collect();
    assert_eq!((deletes.len(), shoulders.len()), (2, 2));
    for (d, s) in deletes.iter().zip(&shoulders) {
        assert!(
            (d.center().y - s.center().y).abs() < 2.0,
            "on one line: {d:?} {s:?}"
        );
        assert!(d.left() > s.right(), "the delete at the end of the line");
    }
    // The end menu shows icons; picking Dot from it changes that leader only.
    h.get_all_by_role(Role::ComboBox)
        .find(|n| (n.rect().center().y - shoulders[0].center().y).abs() < 2.0)
        .expect("the first leader's end menu")
        .click();
    h.run();
    h.get_by_label("Dot").click();
    h.run();
    h.run();
    let Some(Annotation::Note { leaders, .. }) = h.state().drawing.editor.doc.annotation(id) else {
        panic!("the note");
    };
    assert_eq!(
        (leaders[0].end, leaders[1].end),
        (drift_core::LeaderEnd::Dot, drift_core::LeaderEnd::Arrow)
    );
}

#[test]
fn a_model_notes_frame_is_picked_from_a_menu() {
    let Some(mut h) = inspector() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed
        .doc
        .add_annotation(Annotation::Note {
            text: "NOTE".into(),
            at: DVec2::new(10.0, 10.0),
            leaders: vec![drift_core::Leader::to(drift_core::Anchor::Free(
                DVec2::new(0.0, -10.0),
            ))],
            style: NoteStyle::default(),
        })
        .unwrap();
    ed.commit("Note");
    ed.selection.clear();
    ed.selected_annotation = Some(id);
    for _ in 0..3 {
        h.run();
    }
    let depth = h.state().drawing.editor.history.undo_depth();
    let row = h.get_by_label("Frame").rect();
    h.get_all_by_role(Role::ComboBox)
        .find(|n| (n.rect().center().y - row.center().y).abs() < 4.0)
        .expect("the Frame menu")
        .click();
    h.run();
    h.get_by_label("Hexagon").click();
    h.run();
    h.run();
    let Some(Annotation::Note { style, .. }) = h.state().drawing.editor.doc.annotation(id) else {
        panic!("the note");
    };
    assert_eq!(style.frame, drift_core::NoteFrame::Hexagon);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
}
