//! Grid lines in the Inspector, and the Grid system window: a whole grid at once from the
//! spaces between its lines.

use drift_core::{Annotation, EntityId, GRID_SHIFT_MAX, Kind};
use drift_edit::grids::{GridSystem, parse_spaces};

use crate::*;

/// The Grid system window's fields, as typed.
pub(crate) struct GridUi {
    open: bool,
    /// The first field takes the keyboard on the next frame.
    focus: bool,
    across: String,
    up: String,
    first: [String; 2],
    x: String,
    y: String,
}

impl Default for GridUi {
    fn default() -> Self {
        Self {
            open: false,
            focus: false,
            across: String::new(),
            up: String::new(),
            first: ["1".into(), "A".into()],
            x: "0".into(),
            y: "0".into(),
        }
    }
}

impl GridUi {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
    }
}

/// A grid line's own rows: its name, which ends have a bubble, and how far each is set to one
/// side.
pub(crate) fn grid_rows(
    ui: &mut egui::Ui,
    name: &mut String,
    heads: &mut [bool; 2],
    shift: &mut [f64; 2],
) {
    theme::section(ui, "Grid line");
    theme::row(ui, "Name", |ui| {
        theme::field(
            ui,
            egui::TextEdit::singleline(name)
                .hint_text("A")
                .desired_width(60.0),
        );
    });
    theme::row(ui, "Bubbles", |ui| {
        theme::checkbox(ui, &mut heads[0], "Start");
        theme::checkbox(ui, &mut heads[1], "End");
    });
    for (end, label) in ["Start offset", "End offset"].into_iter().enumerate() {
        if heads[end] {
            theme::row(ui, label, |ui| {
                theme::drag(
                    ui,
                    egui::DragValue::new(&mut shift[end])
                        .speed(0.5)
                        .range(-GRID_SHIFT_MAX..=GRID_SHIFT_MAX)
                        .suffix(" mm"),
                )
                .on_hover_text("To one side of the line, on paper. Or drag the bubble");
            });
        }
    }
}

impl DriftApp {
    /// For one picked line: its grid line's rows, if it is one; for lines that aren't, a
    /// button that makes them grid lines.
    pub(crate) fn grid_line_section(&mut self, ui: &mut egui::Ui) {
        let ed = &self.drawing.editor;
        if let [line] = ed.selection.iter().copied().collect::<Vec<EntityId>>()[..]
            && let Some(id) = ed.doc.grid_of(line)
            && let Some(a) = ed.doc.annotation(id).cloned()
        {
            let mut edited = a.clone();
            if let Annotation::Grid {
                name, heads, shift, ..
            } = &mut edited
            {
                grid_rows(ui, name, heads, shift);
            }
            if edited != a {
                self.drawing.editor.doc.begin();
                let _ = self.drawing.editor.doc.set_annotation(id, edited);
                self.commit_typing("Edit grid line", Some(&format!("grid {}", id.0)));
            }
            self.not_a_grid_line(ui, id);
            return;
        }
        let lines = ed.lines_for_grid();
        if lines.is_empty() {
            return;
        }
        ui.add_space(6.0);
        let label = match lines.len() {
            1 => "Make grid line".to_owned(),
            n => format!("Make {n} grid lines"),
        };
        if ui
            .button(label)
            .on_hover_text("A center line with its name in a bubble")
            .clicked()
        {
            self.drawing.editor.make_grid_lines(&lines);
        }
    }

    /// The button that leaves a grid line a plain line.
    pub(crate) fn not_a_grid_line(&mut self, ui: &mut egui::Ui, id: drift_core::AnnotationId) {
        ui.add_space(6.0);
        if ui
            .button("Not a grid line")
            .on_hover_text("Take the name and bubbles off; the line stays")
            .clicked()
        {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.remove_annotation(id);
            self.drawing.editor.commit("Not a grid line");
            self.drawing.editor.selected_annotation = None;
        }
    }

    /// Open the Grid system window.
    pub(crate) fn open_grid_system(&mut self) {
        self.abort_operation();
        self.drawing.grid_ui.open = true;
        self.drawing.grid_ui.focus = true;
    }

    pub(crate) fn grid_system_window(&mut self, ctx: &egui::Context) {
        if !self.drawing.grid_ui.open {
            return;
        }
        let title = "Grid system";
        let dark = ctx.global_style().visuals.dark_mode;
        let ed = &self.drawing.editor;
        let length = |t: &str| {
            ed.evaluate_text(t, Kind::Length)
                .map(|e| e.value)
                .map_err(|e| format!("\"{t}\": {e}"))
        };
        let g = &mut self.drawing.grid_ui;
        let across = parse_spaces(&g.across, length);
        let up = parse_spaces(&g.up, length);
        let at = [length(&g.x), length(&g.y)];
        let (mut close, mut go) = (false, false);
        let mut focus = std::mem::take(&mut g.focus);
        let entered = std::cell::Cell::new(false);
        // A field, red with the reason on hover when what is typed isn't right.
        let mut field = |ui: &mut egui::Ui,
                         label: &str,
                         text: &mut String,
                         width: f32,
                         hint: &str,
                         error: Option<&String>| {
            let label = ui.label(label);
            let red = ui.visuals().error_fg_color;
            let bad = error.filter(|_| !text.trim().is_empty());
            let field = theme::field(
                ui,
                egui::TextEdit::singleline(text)
                    .hint_text(hint)
                    .desired_width(width)
                    .text_color_opt(bad.map(|_| red)),
            )
            .labelled_by(label.id);
            if std::mem::take(&mut focus) {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                entered.set(true);
            }
            if let Some(e) = bad {
                field.on_hover_text(e);
            }
        };
        theme::dialog(ctx, title)
            .id(egui::Id::new("grid_system"))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                close = theme::dialog_title(ui, title, true);
                egui::Grid::new("grid_system_fields")
                    .num_columns(4)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        let hint = "3 @ 6000, 4500";
                        let [first_across, first_up] = &mut g.first;
                        let bad = across.as_ref().err();
                        field(ui, "Spaces across", &mut g.across, 130.0, hint, bad);
                        field(ui, "First", first_across, 40.0, "1", None);
                        ui.end_row();
                        let bad = up.as_ref().err();
                        field(ui, "Spaces up", &mut g.up, 130.0, hint, bad);
                        field(ui, "First", first_up, 40.0, "A", None);
                        ui.end_row();
                        field(ui, "Corner X", &mut g.x, 130.0, "0", at[0].as_ref().err());
                        field(ui, "Y", &mut g.y, 40.0, "0", at[1].as_ref().err());
                        ui.end_row();
                    });
                ui.add_space(4.0);
                theme::hint(ui, "The first two lines cross at the corner.");
                let ready = across.is_ok() && up.is_ok() && at.iter().all(Result::is_ok);
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    go |= ui
                        .add_enabled(ready, theme::primary_button("Draw grid", dark))
                        .on_disabled_hover_text("Type the spaces between the lines each way")
                        .clicked();
                });
            });
        if (go || entered.get()) && !self.closed_layer_refused() {
            let now = ctx.input(|i| i.time);
            let [x, y] = at;
            let made = (|| {
                let system = GridSystem {
                    at: DVec2::new(x?, y?),
                    across: across?,
                    up: up?,
                    first: self.drawing.grid_ui.first.clone(),
                };
                self.drawing
                    .editor
                    .draw_grid_system(&system)
                    .map_err(|e| e.to_string())
            })();
            match made {
                Ok(lines) => {
                    self.set_status(format!("Drew {} grid lines", lines.len()), false, now);
                    close = true;
                }
                Err(e) => {
                    self.set_status(format!("Grid system: {e}"), true, now);
                    self.drawing.grid_ui.focus = true;
                }
            }
        }
        if close {
            self.drawing.grid_ui.close();
        }
    }
}
