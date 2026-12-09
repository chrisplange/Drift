//! Paper text sizes shown in the drawing's text-size unit and typed in any of in, mm and pt
//! (#645).

use drift_core::{Annotation, LengthFormat, NoteStyle, TextSizeUnit, Units};
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT as _;

use super::*;

/// The app with the Inspector shown and one note picked, its own size `mm`.
fn note_picked(
    length: LengthFormat,
    text_size: Option<TextSizeUnit>,
    mm: f64,
) -> Option<(Harness<'static, DriftApp>, drift_core::AnnotationId)> {
    let mut h = harness()?;
    let ed = &mut h.state_mut().drawing.editor;
    ed.set_units(Units {
        length,
        text_size,
        ..ed.doc.units()
    });
    ed.doc.begin();
    let id = ed
        .doc
        .add_annotation(Annotation::Note {
            text: "NOTE".into(),
            at: DVec2::ZERO,
            leaders: Vec::new(),
            style: NoteStyle {
                height: Some(mm),
                ..NoteStyle::default()
            },
        })
        .unwrap();
    ed.commit("Note");
    ed.selection.clear();
    ed.selected_annotation = Some(id);
    h.state_mut().show_panel(crate::dock::Panel::Inspector);
    for _ in 0..3 {
        h.run();
    }
    Some((h, id))
}

fn size(h: &Harness<'_, DriftApp>, id: drift_core::AnnotationId) -> f64 {
    match h.state().drawing.editor.doc.annotation(id) {
        Some(Annotation::Note { style, .. }) => style.height.unwrap(),
        _ => panic!("the note"),
    }
}

/// The text shown by the number field on the row named `row`.
fn shown(h: &Harness<'_, DriftApp>, row: &str) -> String {
    let y = h.get_by_label(row).rect().center().y;
    let n = h
        .get_all_by_role(Role::SpinButton)
        .find(|n| (n.rect().center().y - y).abs() < 8.0)
        .unwrap_or_else(|| panic!("the {row} number"));
    n.accesskit_node().value().unwrap_or_default().to_string()
}

/// Type `text` into the number field on the row named `row`, and press Enter.
fn type_on_row(h: &mut Harness<'_, DriftApp>, row: &str, text: &str) {
    let y = h.get_by_label(row).rect().center().y;
    h.get_all_by_role(Role::SpinButton)
        .find(|n| (n.rect().center().y - y).abs() < 8.0)
        .unwrap_or_else(|| panic!("the {row} number"))
        .click();
    h.run();
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.event(Event::Text(text.into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

#[test]
fn an_imperial_drawing_shows_text_sizes_in_inches() {
    let Some((h, _)) = note_picked(LengthFormat::Architectural, None, 25.4 / 8.0) else {
        return;
    };
    assert_eq!(shown(&h, "Size"), "1/8\"");
}

#[test]
fn a_metric_drawing_shows_text_sizes_in_mm_and_can_choose_points() {
    let Some((h, _)) = note_picked(LengthFormat::Millimetre, None, 2.5) else {
        return;
    };
    assert_eq!(shown(&h, "Size"), "2.5 mm");
    let Some((h, _)) = note_picked(
        LengthFormat::Millimetre,
        Some(TextSizeUnit::Point),
        drift_core::units::MM_PER_POINT * 10.0,
    ) else {
        return;
    };
    assert_eq!(shown(&h, "Size"), "10 pt");
}

#[test]
fn a_text_size_is_typed_in_any_unit() {
    let Some((mut h, id)) = note_picked(LengthFormat::Architectural, None, 2.5) else {
        return;
    };
    type_on_row(&mut h, "Size", "3mm");
    assert!((size(&h, id) - 3.0).abs() < 1e-9, "{}", size(&h, id));
    type_on_row(&mut h, "Size", "10pt");
    let pt = drift_core::units::MM_PER_POINT * 10.0;
    assert!((size(&h, id) - pt).abs() < 1e-9, "{}", size(&h, id));
    // A bare fraction is in the unit shown: inches here.
    type_on_row(&mut h, "Size", "3/32");
    assert!(
        (size(&h, id) - 25.4 * 3.0 / 32.0).abs() < 1e-9,
        "{}",
        size(&h, id)
    );
    assert_eq!(shown(&h, "Size"), "3/32\"");
}
