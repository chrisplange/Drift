//! The Inspector's rows for how notes are set that a model's notes, a sheet's and a named style
//! have alike: their font, spacing, list and angle, and what is bold, italic or underlined.

use drift_core::note_runs::RunKind;
use drift_core::{NoteList, NoteStyle, TextFont};
use eframe::egui;

use crate::app::drafting_ui::differ;
use crate::app::sheet_inspector::NoteEdit;
use crate::app::text_ui::{FontPick, FontsFor};
use crate::*;

/// The undo steps typing in these fields makes.
pub(crate) const TYPED_ANGLE: &str = "Edit sheet note angle";
pub(crate) const TYPED_SPACING: &str = "Edit sheet note spacing";

/// Whether all the words of `styles`' notes are `kind`, none, or some (`None`). (A part set its
/// own way counts though it is not known here how long its note is.)
pub(crate) fn all_are(styles: &[NoteStyle], kind: RunKind) -> Option<bool> {
    let whole = |s: &NoteStyle| match kind {
        RunKind::Bold => s.bold,
        RunKind::Italic => s.italic,
        RunKind::Underline => s.underline,
    };
    let first = whole(styles.first()?);
    let alike = styles
        .iter()
        .all(|s| whole(s) == first && s.runs.iter().all(|r| r.is(kind).is_none_or(|v| v == first)));
    alike.then_some(first)
}

fn key_of(kind: RunKind) -> (&'static str, &'static str) {
    match kind {
        RunKind::Bold => ("Bold", "B"),
        RunKind::Italic => ("Italic", "I"),
        RunKind::Underline => ("Underline", "U"),
    }
}

const KINDS: [RunKind; 3] = [RunKind::Bold, RunKind::Italic, RunKind::Underline];

fn tip(kind: RunKind) -> String {
    let (name, key) = key_of(kind);
    let key = crate::app::panels::shortcut(key, false);
    format!("{name} ({key}; while typing, the part selected)")
}

/// Bold, Italic and Underline as buttons.
pub(crate) fn kind_buttons(ui: &mut egui::Ui, styles: &[NoteStyle]) -> Option<NoteEdit> {
    let mut edit: Option<NoteEdit> = None;
    for kind in KINDS {
        let is = all_are(styles, kind);
        let letter = egui::RichText::new(key_of(kind).1);
        let letter = match kind {
            RunKind::Bold => letter.strong(),
            RunKind::Italic => letter.italics(),
            RunKind::Underline => letter.underline(),
        };
        let mut on = is == Some(true);
        let mut tip = tip(kind);
        if is.is_none() {
            tip.push_str(". Some of it is");
        }
        if ui
            .toggle_value(&mut on, letter)
            .on_hover_text(tip)
            .changed()
        {
            edit = Some(NoteEdit::new(move |s| s.set_whole(kind, on)));
        }
    }
    edit
}

/// Bold, Italic and Underline as ticks.
pub(crate) fn kind_ticks(ui: &mut egui::Ui, styles: &[NoteStyle]) -> Option<NoteEdit> {
    let mut edit: Option<NoteEdit> = None;
    for kind in KINDS {
        let is = all_are(styles, kind);
        let mut on = is == Some(true);
        let tick = crate::theme::Checkbox::new(&mut on, key_of(kind).0).indeterminate(is.is_none());
        if ui.add(tick).on_hover_text(tip(kind)).changed() {
            edit = Some(NoteEdit::new(move |s| s.set_whole(kind, on)));
        }
    }
    edit
}

/// How far the lines of `styles`' notes are apart.
pub(crate) fn spacing_field(
    ui: &mut egui::Ui,
    width: f32,
    styles: &[NoteStyle],
) -> Option<NoteEdit> {
    let of = |s: &NoteStyle| s.spacing.unwrap_or(1.0);
    let mixed = differ(styles.iter().map(of));
    let mut spacing = of(styles.first()?);
    let mut field = egui::DragValue::new(&mut spacing)
        .speed(0.02)
        .range(0.5..=10.0)
        .max_decimals(2)
        .prefix("× ");
    if mixed {
        field = field.prefix("").custom_formatter(|_, _| "Mixed".to_owned());
    }
    crate::theme::drag_sized(ui, width, field)
        .on_hover_text("From one line to the next: 1 is the font's own")
        .changed()
        .then(|| NoteEdit::typed(TYPED_SPACING, move |s| s.spacing = Some(spacing)))
}

/// How `styles`' notes are turned.
pub(crate) fn angle_field(ui: &mut egui::Ui, width: f32, styles: &[NoteStyle]) -> Option<NoteEdit> {
    let mixed = differ(styles.iter().map(|s| s.angle));
    let mut angle = styles.first()?.angle;
    let mut field = egui::DragValue::new(&mut angle)
        .speed(0.5)
        .suffix("°")
        // (One typed is taken when it is whole: -9 would read as 351 before the 0 of -90.)
        .update_while_editing(false);
    if mixed {
        field = field.suffix("").custom_formatter(|_, _| "Mixed".to_owned());
    }
    crate::theme::drag_sized(ui, width, field)
        .on_hover_text("Counterclockwise from level")
        .changed()
        .then(|| NoteEdit::typed(TYPED_ANGLE, move |s| s.angle = angle))
}

/// What is before each paragraph of `styles`' notes.
pub(crate) fn list_menu(
    ui: &mut egui::Ui,
    width: Option<f32>,
    styles: &[NoteStyle],
) -> Option<NoteEdit> {
    let first = styles.first()?.list;
    let mixed = differ(styles.iter().map(|s| s.list));
    let mut edit = None;
    let mut menu = egui::ComboBox::from_id_salt("note-list")
        .icon(crate::theme::combo_icon)
        .selected_text(if mixed { "Mixed" } else { first.label() });
    if let Some(w) = width {
        menu = menu.width(w);
    }
    menu.show_ui(ui, |ui| {
        for list in NoteList::ALL {
            let on = !mixed && first == list;
            if ui.selectable_label(on, list.label()).clicked() && !on {
                edit = Some(NoteEdit::new(move |s| s.list = list));
            }
        }
    })
    .response
    .on_hover_text("Each line you start with Return is an item");
    edit
}

impl DriftApp {
    /// The font `styles`' notes are set in: a row of its own.
    pub(crate) fn note_font_row(
        &mut self,
        ui: &mut egui::Ui,
        styles: &[NoteStyle],
    ) -> Option<NoteEdit> {
        let first = styles.first()?.font.clone();
        let mixed = styles.iter().any(|s| s.font != first);
        let shown = match &first {
            _ if mixed => "Mixed".to_owned(),
            None => "Drawing font".to_owned(),
            Some(f) => f.label().to_string(),
        };
        let of = FontsFor::Notes((!mixed).then_some(first.as_ref()));
        let mut picked = None;
        theme::row(ui, "Font", |ui| {
            picked = self.font_menu(ui, "note_font", &shown, of);
        });
        let weak = |ui: &mut egui::Ui, text: String| {
            ui.label(egui::RichText::new(text).small().weak());
        };
        if let Some(font) = first.as_ref().filter(|_| !mixed) {
            if let TextFont::System(family) = font
                && drift_draft::outline::font_known(family) == Some(false)
            {
                weak(
                    ui,
                    format!(
                        "{family} isn't in this drawing or on this computer: another font is \
                         shown. The note keeps the name, and uses it where it is found."
                    ),
                );
            } else if styles
                .iter()
                .any(|s| s.bold || s.runs.iter().any(|r| r.bold == Some(true)))
                && drift_draft::outline::face_of(font, true).is_none()
            {
                weak(ui, "This font has no bold".to_owned());
            }
        }
        let font = match picked? {
            FontPick::Standard => None,
            FontPick::BuiltIn(font) => Some(font),
            FontPick::Family(family) => {
                self.drawing.view.note_font = Some(family.clone());
                Some(TextFont::System(family))
            }
            FontPick::AddFile => {
                self.pick_file(crate::app::document::Picking::Font);
                return None;
            }
        };
        Some(NoteEdit::new(move |s| s.font = font.clone()))
    }

    /// Keep the font just chosen for notes in the drawing where its licence and size allow, so it
    /// travels: with the step that chose it.
    pub(crate) fn keep_note_font(&mut self, now: f64) {
        let Some(family) = self.drawing.view.note_font.take() else {
            return;
        };
        // (Not for one that wasn't let have it.)
        let of = TextFont::System(family.clone());
        if !self.drawing.editor.doc.note_fonts().any(|f| *f == of) {
            return;
        }
        if let Err(why) = self.drawing.editor.embed_font_too(&family)
            && drift_platform::fonts::load(&family).is_some()
        {
            self.set_status(why, false, now);
        }
    }
}
