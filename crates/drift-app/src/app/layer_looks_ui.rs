//! How a view has some layers look: the rows under Layers in the view's Inspector.

use drift_core::{LayerId, LayerLook, LineType, LineWeight};
use eframe::egui;

use crate::app::view_templates_ui::{LayerLooks, LookOf, by_template};
use crate::colour::Follows;
use crate::layers_ui::{color_choice, line_type_menu, weight_combo};
use crate::*;

/// What `look` sets, in a few words.
fn summary(look: &LayerLook) -> String {
    let mut parts: Vec<String> = Vec::new();
    if look.color.is_some() {
        parts.push("color".into());
    }
    parts.extend(look.weight.map(LineWeight::label));
    parts.extend(
        look.line_type
            .map(|t: LineType| theme::us(t.label()).to_lowercase()),
    );
    if look.halftone {
        parts.push("halftone".into());
    }
    parts.join(" \u{b7} ")
}

impl DriftApp {
    /// A row for each layer that a view, or a view template, has look its own way (`all`), the
    /// open one with its settings, and a menu to add one. `by`: the template that sets them,
    /// which greys them.
    pub(crate) fn layer_look_rows(
        &mut self,
        ui: &mut egui::Ui,
        of: LookOf,
        all: &mut LayerLooks,
        by: Option<&str>,
    ) {
        let layers: Vec<(LayerId, drift_core::Layer)> = self
            .drawing
            .editor
            .doc
            .layers()
            .map(|(id, l)| (id, l.clone()))
            .collect();
        let open = self
            .drawing
            .open_look
            .filter(|(v, _)| *v == of)
            .map(|(_, l)| l);
        for (id, layer) in &layers {
            let set = all.get(id).copied();
            if set.is_none() && open != Some(*id) {
                continue;
            }
            let mut look = set.unwrap_or_default();
            ui.push_id(("layer_look", id.0), |ui| {
                if by.is_some() {
                    ui.disable();
                }
                ui.horizontal(|ui| {
                    let on = open == Some(*id);
                    let name = egui::Button::selectable(on, layer.name.as_str()).truncate();
                    let room = (ui.available_width() - 120.0).max(60.0);
                    let clicked = ui
                        .scope(|ui| {
                            ui.set_max_width(room);
                            ui.add(name).on_hover_text("How this layer looks here")
                        })
                        .inner
                        .clicked();
                    if clicked {
                        self.drawing.open_look = (!on).then_some((of, *id));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("Reset")
                            .on_hover_text("As the layer is, here too")
                            .clicked()
                        {
                            look = LayerLook::default();
                            self.drawing.open_look = None;
                        }
                        let text = egui::RichText::new(summary(&look)).small().weak();
                        ui.add(egui::Label::new(text).truncate());
                    });
                });
                if open == Some(*id) {
                    ui.indent("layer_look_rows", |ui| look_rows(ui, &mut look, layer));
                }
            });
            if look.is_empty() {
                all.remove(id);
            } else {
                all.insert(*id, look);
            }
        }
        let rest: Vec<&(LayerId, drift_core::Layer)> = layers
            .iter()
            .filter(|(id, _)| !all.contains_key(id) && open != Some(*id))
            .collect();
        if rest.is_empty() {
            return;
        }
        theme::row(ui, "Layer looks", |ui| {
            if by.is_some() {
                ui.disable();
            }
            let menu = egui::ComboBox::from_id_salt("add_layer_look")
                .icon(theme::combo_icon)
                .selected_text("Add layer look")
                .width(ui.available_width())
                .height(420.0)
                .show_ui(ui, |ui| {
                    for (id, layer) in rest {
                        if ui.selectable_label(false, layer.name.as_str()).clicked() {
                            self.drawing.open_look = Some((of, *id));
                        }
                    }
                })
                .response
                .on_hover_text("Give a layer a color, weight or line type of its own here");
            if let Some(name) = by {
                menu.on_disabled_hover_text(by_template(name));
            }
        });
    }
}

/// The settings of one layer's look.
fn look_rows(ui: &mut egui::Ui, look: &mut LayerLook, layer: &drift_core::Layer) {
    let dark = ui.visuals().dark_mode;
    theme::row(ui, "Color", |ui| {
        let now = layer.color.map_or(Follows::Ink, Follows::Colour);
        let name = "Layer color here";
        if let Some(color) = color_choice(ui, name, look.color, "By layer", Some(now), dark) {
            look.color = color;
        }
    });
    theme::row(ui, "Weight", |ui| {
        weight_combo(ui, "layer_look_weight", &mut look.weight, true);
    });
    theme::row(ui, "Line type", |ui| {
        let width = ui.available_width();
        line_type_menu(
            ui,
            "layer_look_type",
            &mut look.line_type,
            true,
            false,
            width,
        );
    });
    theme::row(ui, "Strength", |ui| {
        theme::checkbox(ui, &mut look.halftone, "Halftone")
            .on_hover_text("Everything on this layer at half strength, on the paper");
    });
}
