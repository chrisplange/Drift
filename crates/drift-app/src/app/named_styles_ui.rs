//! The drawing's named styles: picked in the Inspector, and listed, renamed, changed and
//! deleted in Drawing settings.

use drift_core::{NamedStyle, NoteStyle, StyleId, StyleOverride};
use drift_edit::match_props::Annotated;
use drift_edit::named_styles::StylePick;
use eframe::egui;

use crate::app::drafting_ui::{StyleRows, style_rows};
use crate::*;

/// The undo step a change of a style makes.
const CHANGE: &str = "Change style";

impl DriftApp {
    /// Do what was picked in the Inspector's menu of named styles. A name that can't be used
    /// is said.
    pub(crate) fn pick_named_style(
        &mut self,
        ctx: &egui::Context,
        picked: &[Annotated],
        pick: &StylePick,
    ) {
        if let Err(why) = self.drawing.editor.pick_named_style(picked, pick) {
            let now = ctx.input(|i| i.time);
            self.set_status(why.to_string(), true, now);
        }
    }

    /// A note style for each of the usual text heights, named by its height: 2.5, 3.5, 5
    /// and 7 mm, or 3/32", 1/8", 3/16" and 1/4" in a drawing in feet and inches. One undo
    /// step; a height that has its style already is passed over.
    pub(crate) fn add_text_size_styles(&mut self) {
        const INCH: f64 = 25.4;
        let sizes: [(&str, f64); 4] = if self.imperial() {
            [
                ("Text 3/32\"", INCH * 3.0 / 32.0),
                ("Text 1/8\"", INCH / 8.0),
                ("Text 3/16\"", INCH * 3.0 / 16.0),
                ("Text 1/4\"", INCH / 4.0),
            ]
        } else {
            [
                ("Text 2.5 mm", 2.5),
                ("Text 3.5 mm", 3.5),
                ("Text 5 mm", 5.0),
                ("Text 7 mm", 7.0),
            ]
        };
        let doc = &mut self.drawing.editor.doc;
        let have: Vec<String> = doc
            .named_styles_shared()
            .values()
            .map(|s| s.name.clone())
            .collect();
        doc.begin();
        for (name, height) in sizes {
            if have.iter().any(|n| n == name) {
                continue;
            }
            let style = NamedStyle {
                name: name.to_owned(),
                look: StyleOverride::default(),
                note: Some(NoteStyle {
                    height: Some(height),
                    ..NoteStyle::default()
                }),
            };
            let _ = doc.add_named_style(style);
        }
        self.drawing.editor.commit("Add text sizes");
    }

    /// Drawing settings' list of named styles.
    pub(crate) fn named_styles_section(&mut self, ui: &mut egui::Ui) {
        theme::section_tip(
            ui,
            "Named styles",
            "Pick one for a dimension or a note in the Inspector. A change here changes \
             everything that follows it.",
        );
        let styles = self.drawing.editor.doc.named_styles_shared();
        for (id, style) in styles.iter() {
            ui.push_id(("named_style", id.0), |ui| {
                self.named_style_entry(ui, *id, style);
            });
        }
        let mut new = None;
        let (mut sizes, mut studio, mut classic) = (false, false, false);
        ui.horizontal_wrapped(|ui| {
            if ui.button("New dimension style").clicked() {
                new = Some(false);
            }
            if ui.button("New note style").clicked() {
                new = Some(true);
            }
            // Sets to start from, in place of an empty list.
            ui.menu_button("Presets", |ui| {
                if ui
                    .button("Studio styles")
                    .on_hover_text(
                        "One quiet look: fine tick, dot and arrow dimensions and a grey \
                         reference one; Title, Heading, Subheading, Label, Body and Caption \
                         for notes",
                    )
                    .clicked()
                {
                    studio = true;
                    ui.close();
                }
                if ui
                    .button("Classic styles")
                    .on_hover_text(
                        "As a drawing was inked and lettered by hand: values in a break in \
                         the line, open arrows, dots and heavy ticks, a red-ink dimension; \
                         centred underlined titles, a boxed label, a typewritten body, a \
                         hexagon key and a red stamp",
                    )
                    .clicked()
                {
                    classic = true;
                    ui.close();
                }
                if ui
                    .button("Text sizes")
                    .on_hover_text(
                        "A note style for each of the usual text heights, in the drawing's \
                         units",
                    )
                    .clicked()
                {
                    sizes = true;
                    ui.close();
                }
            });
        });
        if studio {
            self.add_studio_styles();
        }
        if classic {
            self.add_classic_styles();
        }
        if sizes {
            self.add_text_size_styles();
        }
        if let Some(notes) = new {
            let doc = &mut self.drawing.editor.doc;
            let name = if notes {
                "Note style"
            } else {
                "Dimension style"
            };
            let style = NamedStyle {
                name: doc.free_style_name(name, notes),
                look: StyleOverride::default(),
                note: notes.then(NoteStyle::default),
            };
            doc.begin();
            let made = doc.add_named_style(style);
            self.drawing.editor.commit("New style");
            self.drawing.open_style = made.ok();
        }
    }

    /// One style of the list: its name, which opens and shuts it, and what it sets.
    fn named_style_entry(&mut self, ui: &mut egui::Ui, id: StyleId, was: &NamedStyle) {
        let open = self.drawing.open_style == Some(id);
        let kind = if was.for_notes() {
            "notes"
        } else {
            "dimensions"
        };
        let uses = self.drawing.editor.doc.named_style_uses(id);
        ui.horizontal(|ui| {
            if ui.selectable_label(open, &was.name).clicked() {
                self.drawing.open_style = (!open).then_some(id);
            }
            let used = format!("for {kind} \u{b7} used by {uses}");
            ui.label(egui::RichText::new(used).small().weak());
        });
        if !open {
            return;
        }
        let mut now = was.clone();
        let mut renamed = false;
        ui.indent("named_style_rows", |ui| {
            if let Some(name) = name_row(ui, ("style_name", id.0), "Style name", &was.name) {
                (now.name, renamed) = (name, true);
            }
            if let Some(note) = &mut now.note
                && let Some(edit) = self.note_font_row(ui, std::slice::from_ref(note))
            {
                (edit.set)(note);
            }
            let doc = &self.drawing.editor.doc;
            let (draft, unit) = (doc.draft_style(), doc.units().text_size_unit());
            if let Some(note) = &mut now.note
                && let Some(edit) = crate::app::sheet_inspector::note_rows(
                    ui,
                    std::slice::from_ref(note),
                    &draft,
                    unit,
                    false,
                )
            {
                (edit.set)(note);
            }
            let notes = was.for_notes();
            let change = style_rows(
                ui,
                &StyleRows {
                    drawing: draft,
                    own: &[was.look],
                    styles: Default::default(),
                    for_notes: None,
                    notes: &[],
                    of_style: true,
                    text_height: !notes,
                    arrows: !notes,
                    two_ends: !notes,
                    numbers: !notes,
                    lengths: !notes,
                    angles: !notes,
                    units: doc.units(),
                    extension: !notes,
                    unit,
                },
            );
            if let Some(edit) = change.edit {
                edit(&mut now.look);
            }
            if theme::danger_button(ui, "Delete style")
                .on_hover_text("What follows it stays as it looks")
                .clicked()
            {
                self.drawing.editor.doc.begin();
                self.drawing.editor.doc.remove_named_style(id);
                self.drawing.editor.commit("Delete style");
                self.drawing.open_style = None;
                now = was.clone();
            }
            ui.add_space(6.0);
        });
        if now == *was {
            return;
        }
        let time = ui.input(|i| i.time);
        self.change_named_style(id, now, renamed, time);
    }

    /// Change style `id` to `now`, with what follows it. `renamed`: its name was typed.
    pub(crate) fn change_named_style(
        &mut self,
        id: StyleId,
        now: NamedStyle,
        renamed: bool,
        time: f64,
    ) {
        // While one value is typed or dragged, each change is worked out from the start of it.
        let key = format!("named style {}", id.0);
        let run = self.drawing.style_run.take();
        let run = run.filter(|r| r.id == id && !renamed && self.typing_goes_on(CHANGE, &key));
        let Some(run) = run.or_else(|| self.drawing.editor.style_run(id)) else {
            return;
        };
        self.drawing.editor.doc.begin();
        match self.drawing.editor.change_named_style(&run, now) {
            // A value dragged is one undo step.
            Ok(()) if renamed => {
                self.drawing.editor.commit("Rename style");
            }
            Ok(()) => {
                self.commit_typing(CHANGE, Some(&key));
                self.drawing.style_run = Some(run);
            }
            Err(why) => {
                self.drawing.editor.doc.rollback();
                self.set_status(why.to_string(), true, time);
            }
        }
    }
}

/// The name of a style or a view template, in the list of them: what was typed, when the typing
/// ends (Esc puts it back) and it is another. `label` is what the field is called.
pub(crate) fn name_row(
    ui: &mut egui::Ui,
    key: (&str, u32),
    label: &str,
    name: &str,
) -> Option<String> {
    typed_row(ui, key, "Name", label, name, "", "")
}

/// The same of any text, in the row called `row`, with a `hint` for one that is empty and a `tip`.
pub(crate) fn typed_row(
    ui: &mut egui::Ui,
    key: (&str, u32),
    row: &str,
    label: &str,
    name: &str,
    hint: &str,
    tip: &str,
) -> Option<String> {
    let typed = ui.id().with(key);
    let mut text = ui
        .data(|d| d.get_temp::<String>(typed))
        .unwrap_or_else(|| name.to_owned());
    let mut done = false;
    theme::row(ui, row, |ui| {
        let mut field = theme::field(
            ui,
            egui::TextEdit::singleline(&mut text)
                .hint_text(hint)
                .desired_width(ui.available_width()),
        );
        if !tip.is_empty() {
            field = field.on_hover_text(tip);
        }
        field.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, label));
        if field.has_focus() {
            ui.data_mut(|d| d.insert_temp(typed, text.clone()));
        } else {
            ui.data_mut(|d| d.remove::<String>(typed));
            done = field.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
        }
    });
    (done && text.trim() != name).then_some(text)
}
