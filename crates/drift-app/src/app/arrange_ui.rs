//! Arrange: what is picked brought forward or sent backward, in its layer's stack or among
//! what is drawn on a sheet.

use crate::*;
use drift_edit::stack::Arrange;

impl DriftApp {
    /// The shortcut an Arrange command has (from the command registry), as drawing programs
    /// have it: Ctrl+] and Ctrl+[ one step, with Shift all the way.
    pub(crate) fn arrange_keys(how: Arrange) -> String {
        crate::commands::spec(app::palette::Command::Arrange(how))
            .map_or_else(String::new, |s| s.key_text(cfg!(target_os = "macos")))
    }

    /// Move the picked fills and shapes in their layers' stacks (with a sheet shown, its own
    /// picked things among the rest of them), or say why nothing moved.
    pub(crate) fn arrange(&mut self, ctx: &egui::Context, how: Arrange) {
        let now = ctx.input(|i| i.time);
        if self.drawing.view.sheet_preview {
            self.arrange_on_sheet(ctx, how, now);
        } else if !self.drawing.editor.can_arrange() {
            self.set_status("Pick a fill or a shape to arrange".into(), true, now);
        } else if !self.drawing.editor.arrange(how) {
            let place = if matches!(how, Arrange::ToFront | Arrange::Forward) {
                "top"
            } else {
                "bottom"
            };
            self.set_status(format!("Already at the {place} of its layer"), false, now);
        }
    }

    /// Whether something on the sheet shown is held by the pointer, or a note there is being
    /// typed: a step may be open, or be one that the end of the typing takes back.
    fn held_on_sheet(&self) -> bool {
        let v = &self.drawing.view;
        self.typing_sheet_note()
            || v.sheet_anno_drag.is_some()
            || v.view_drag.is_some()
            || v.view_box.is_some()
            || v.sheet_leader_drag.is_some()
            || v.sheet_grab.is_some()
            || v.callout_drag.is_some()
            || v.paper_grip.is_some()
            || v.table_edge.is_some()
            || v.title_drag.is_some()
            || v.paper_draw.as_ref().is_some_and(|d| !d.points.is_empty())
    }

    fn arrange_on_sheet(&mut self, ctx: &egui::Context, how: Arrange, now: f64) {
        if self.held_on_sheet() {
            return;
        }
        let picked: Vec<_> = self.picked_sheet_annotations().into_iter().collect();
        let sheet = self
            .current_sheet()
            .and_then(|id| Some((id, self.drawing.editor.doc.sheet(id)?)));
        let Some((id, sheet)) = sheet.filter(|_| !picked.is_empty()) else {
            let text = "Pick a note, dimension, table, line or fill";
            self.set_status(text.into(), true, now);
            return;
        };
        // (An issued revision's clouds stay as they are.)
        let doc = &self.drawing.editor.doc;
        let locked = |a: &drift_core::SheetAnnotationId| {
            let a = sheet.annotations.get(a);
            a.is_some_and(|a| doc.cloud_locked(a).is_some())
        };
        let (held, picked): (Vec<_>, Vec<_>) = picked.into_iter().partition(locked);
        if picked.is_empty() {
            self.say_locked(id, &held.into_iter().collect());
            return;
        }
        let paper = self.paper_map(self.drawing.view.canvas_rect);
        let boxes = self
            .sheet_layouts(ctx, sheet)
            .iter()
            .map(|l| {
                let b = crate::app::sheet_annot_ui::paper_box(&paper, l.drawn_rect());
                (l.id, b)
            })
            .collect();
        let ed = &mut self.drawing.editor;
        if !ed.arrange_on_sheet(id, &picked, &boxes, how) {
            let place = if matches!(how, Arrange::ToFront | Arrange::Forward) {
                "front"
            } else {
                "back"
            };
            self.set_status(format!("Already at the {place} of the sheet"), false, now);
        }
    }

    /// The canvas menu's Arrange submenu: the steps for fills and shapes (a view on a sheet
    /// has its own two in its menu there).
    pub(crate) fn arrange_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Arrange", |ui| {
            for spec in crate::commands::registry().iter() {
                if matches!(spec.command, app::palette::Command::Arrange(_)) {
                    self.command_item(ui, spec.command);
                }
            }
        });
    }

    /// The Arrange steps as a row of four icon buttons, each with its name and shortcut in
    /// its tooltip, as Figma has them: the Inspector's and the Underlays card's (#531).
    pub(crate) fn arrange_icons(&mut self, ui: &mut egui::Ui) {
        if let Some(how) = Self::arrange_buttons(ui, "its layer") {
            self.arrange(ui.ctx(), how);
        }
    }

    /// The four buttons themselves: the one clicked. `on`: what they arrange it on.
    pub(crate) fn arrange_buttons(ui: &mut egui::Ui, on: &str) -> Option<Arrange> {
        use crate::icons::Glyph;
        let size = ui.spacing().interact_size.y;
        let mut picked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (how, glyph) in [
                (Arrange::ToFront, Glyph::ToFront),
                (Arrange::Forward, Glyph::Forward),
                (Arrange::Backward, Glyph::Backward),
                (Arrange::ToBack, Glyph::ToBack),
            ] {
                let tip = format!("{} on {on} ({})", how.label(), Self::arrange_keys(how));
                if crate::icons::button(ui, size, false, how.label(), |p, r, c| {
                    crate::icons::glyph(p, r, glyph, c)
                })
                .on_hover_text(tip)
                .clicked()
                {
                    picked = Some(how);
                }
            }
        });
        picked
    }
}
