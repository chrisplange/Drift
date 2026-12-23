//! Arrange: what is picked brought forward or sent backward in its layer's stack.

use crate::*;
use drift_edit::stack::Arrange;

impl DriftApp {
    /// The shortcut an Arrange command has (from the command registry), as drawing programs
    /// have it: Ctrl+] and Ctrl+[ one step, with Shift all the way.
    pub(crate) fn arrange_keys(how: Arrange) -> String {
        crate::commands::spec(app::palette::Command::Arrange(how))
            .map_or_else(String::new, |s| s.key_text(cfg!(target_os = "macos")))
    }

    /// Move the picked fills and shapes in their layers' stacks, or say why nothing moved.
    pub(crate) fn arrange(&mut self, how: Arrange, now: f64) {
        if !self.drawing.editor.can_arrange() {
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
        use crate::icons::Glyph;
        let now = ui.input(|i| i.time);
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
                let tip = format!("{} on its layer ({})", how.label(), Self::arrange_keys(how));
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
        if let Some(how) = picked {
            self.arrange(how, now);
        }
    }
}
