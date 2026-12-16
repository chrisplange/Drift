//! The Smart guides switch (the status bar, the palette, the settings and its key): all of
//! them on or off, and which of them when on. App preferences, kept for every drawing.

use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SmartGuides {
    pub on: bool,
    /// From points and lines the pointer rested on.
    pub points: bool,
    /// Lining up what is moved or placed with the objects near it.
    pub objects: bool,
}

impl Default for SmartGuides {
    fn default() -> Self {
        Self {
            on: true,
            points: true,
            objects: true,
        }
    }
}

const POINTS: &str = "Points and directions";
const OBJECTS: &str = "Objects";
const POINTS_TIP: &str = "Level and plumb with points you rest on or click; along, parallel and \
                          square to lines you rest on; square to a line, or on along a curve, \
                          as you draw on from its end";
const OBJECTS_TIP: &str = "What you move or place lines up its edges and middle with the shapes, \
                           groups, blocks and straight edges near it";

impl SmartGuides {
    /// Guides from points and lines rested on.
    pub fn points_on(self) -> bool {
        self.on && self.points
    }

    /// Guides from the objects near a move.
    pub fn objects_on(self) -> bool {
        self.on && self.objects
    }
}

impl DriftApp {
    /// The status bar's button: lit while they are on, its menu turns them on and off.
    pub(crate) fn smart_guides_button(&mut self, ui: &mut egui::Ui) {
        let guides = &mut self.smart_guides;
        let state = if guides.on { "on" } else { "off" };
        let button = icons::button(ui, 22.0, guides.on, "Smart guides", |p, r, c| {
            icons::glyph(p, r, icons::Glyph::SmartGuides, c)
        })
        .on_hover_text(format!(
            "Smart guides {state}: rest on a point or a line to line up with it \u{b7} click to \
             choose (Alt places freely){}",
            crate::commands::key_suffix("view.smart_guides")
        ));
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(190.0);
                if theme::menu_check(ui, guides.on, "Smart guides", "").clicked() {
                    guides.on = !guides.on;
                }
                ui.separator();
                ui.add_enabled_ui(guides.on, |ui| {
                    for (flag, name, tip) in [
                        (&mut guides.points, POINTS, POINTS_TIP),
                        (&mut guides.objects, OBJECTS, OBJECTS_TIP),
                    ] {
                        if theme::menu_check(ui, *flag, name, "")
                            .on_hover_text(tip)
                            .clicked()
                        {
                            *flag = !*flag;
                        }
                    }
                });
            });
    }

    /// The same, in the settings.
    pub(crate) fn smart_guides_settings(&mut self, ui: &mut egui::Ui) {
        let guides = &mut self.smart_guides;
        crate::theme::checkbox(ui, &mut guides.on, "Smart guides").on_hover_text(format!(
            "Dashed guides that line things up as you draw and move{}",
            crate::commands::key_suffix("view.smart_guides")
        ));
        ui.add_enabled_ui(guides.on, |ui| {
            ui.indent("smart_guides", |ui| {
                crate::theme::checkbox(ui, &mut guides.points, POINTS).on_hover_text(POINTS_TIP);
                crate::theme::checkbox(ui, &mut guides.objects, OBJECTS).on_hover_text(OBJECTS_TIP);
            });
        });
    }
}
