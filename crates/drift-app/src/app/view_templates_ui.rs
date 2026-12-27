//! View templates and layer combinations: given to views in the Inspector and their menus, and
//! listed, renamed, changed and deleted in Drawing settings.

use drift_core::{Bounds, DVec2, LayerId, LayerLook, View, ViewId, ViewTemplate, ViewTemplateId};
use eframe::egui;

use crate::app::drafting_ui::differ;
use crate::app::named_styles_ui::name_row;
use crate::{DriftApp, theme};

/// The undo step a change of a template makes.
const CHANGE: &str = "Change view template";

/// Whose layer looks some rows are of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LookOf {
    View(ViewId),
    Template(ViewTemplateId),
}

/// Said of a row that is the template's to set.
pub(crate) fn by_template(name: &str) -> String {
    format!("Set by view template {name}")
}

/// A tick for a setting of a view: greyed where its template sets it (`by`: that one's name).
pub(crate) fn set_tick(ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str, by: Option<&str>) {
    let tick = ui.add_enabled(by.is_none(), theme::Checkbox::new(on, label));
    let tick = tick.on_hover_text(tip);
    if let Some(name) = by {
        tick.on_disabled_hover_text(by_template(name));
    }
}

/// The menu of one switch of a template: left to each view, shown or hidden.
fn switch_row(ui: &mut egui::Ui, label: &str, set: &mut Option<bool>) {
    let name = |set: Option<bool>| match set {
        None => "By view",
        Some(true) => "Shown",
        Some(false) => "Hidden",
    };
    theme::row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(("template_switch", label))
            .icon(theme::combo_icon)
            .selected_text(name(*set))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for to in [None, Some(true), Some(false)] {
                    ui.selectable_value(set, to, name(to));
                }
            });
    });
}

impl DriftApp {
    /// The templates a menu of `views` offers, with none first: each with its name and whether
    /// they all follow it. Nothing while the drawing has none.
    pub(crate) fn template_choices(
        &self,
        views: &[ViewId],
    ) -> Vec<(Option<ViewTemplateId>, String, bool)> {
        let doc = &self.drawing.editor.doc;
        if doc.view_templates().is_empty() {
            return Vec::new();
        }
        let on = |id: Option<ViewTemplateId>| {
            let mut views = views.iter().filter_map(|v| doc.view(*v));
            views.all(|v| v.template == id)
        };
        let none = (None, "None".to_owned(), on(None));
        let all = doc.view_templates().iter();
        std::iter::once(none)
            .chain(all.map(|(id, t)| (Some(*id), t.name.clone(), on(Some(*id)))))
            .collect()
    }

    /// Have `views` follow a template, or none: one undo step (none if they do).
    pub(crate) fn follow_view_template(&mut self, views: &[ViewId], to: Option<ViewTemplateId>) {
        let doc = &self.drawing.editor.doc;
        let changed = views.iter().filter_map(|id| Some((*id, doc.view(*id)?)));
        let changed: Vec<(ViewId, View)> = changed
            .filter(|(_, v)| v.template != to)
            .map(|(id, v)| {
                let v = v.clone();
                (id, View { template: to, ..v })
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let unmarked = doc.unmarked_openings();
        self.drawing.editor.doc.begin();
        for (id, v) in changed {
            self.drawing.editor.doc.set_view(id, v);
        }
        self.drawing.editor.commit("View template");
        self.say_marked(unmarked);
    }

    /// The Template row of `views`: what they follow, another to follow, and for one view a
    /// new one made from it.
    pub(crate) fn view_template_row(&mut self, ui: &mut egui::Ui, views: &[ViewId]) {
        let doc = &self.drawing.editor.doc;
        let own: Vec<_> = views.iter().filter_map(|v| doc.view(*v)).collect();
        let Some(first) = own.first().map(|v| v.template) else {
            return;
        };
        let mixed = differ(own.iter().map(|v| v.template));
        let list = doc.view_templates_shared();
        let name = |id: Option<ViewTemplateId>| {
            let t = id.and_then(|id| list.get(&id));
            t.map_or("None", |t| t.name.as_str())
        };
        let (mut follow, mut make, mut edit) = (None, None, false);
        theme::row(ui, "Template", |ui| {
            let typed = ui.id().with("new_view_template");
            egui::ComboBox::from_id_salt("view_template")
                .icon(theme::combo_icon)
                .selected_text(if mixed { "Mixed" } else { name(first) })
                .width(ui.available_width())
                .height(420.0)
                .truncate()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    for id in std::iter::once(None).chain(list.keys().map(|id| Some(*id))) {
                        let on = !mixed && first == id;
                        let row = ui.selectable_label(on, name(id));
                        let row = match id {
                            None => row.on_hover_text("Its settings stay as they are, its own"),
                            Some(_) => row,
                        };
                        if row.clicked() {
                            follow = Some(id);
                            ui.close();
                        }
                    }
                    ui.separator();
                    if views.len() == 1 {
                        ui.horizontal(|ui| {
                            let mut text: String =
                                ui.data(|d| d.get_temp(typed)).unwrap_or_default();
                            let field = crate::theme::field(
                                ui,
                                egui::TextEdit::singleline(&mut text)
                                    .hint_text("New from this")
                                    .desired_width(120.0),
                            );
                            field.widget_info(|| {
                                let kind = egui::WidgetType::TextEdit;
                                egui::WidgetInfo::labeled(kind, true, "New template name")
                            });
                            let enter =
                                field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let named = !text.trim().is_empty();
                            let add = ui
                                .add_enabled(named, egui::Button::new("Add template"))
                                .on_hover_text(
                                    "One that has this view's settings, which it follows",
                                );
                            if named && (enter || add.clicked()) {
                                make = Some(std::mem::take(&mut text));
                                ui.close();
                            }
                            ui.data_mut(|d| d.insert_temp(typed, text));
                        });
                    }
                    if ui.button("Edit templates…").clicked() {
                        edit = true;
                        ui.close();
                    }
                })
                .response
                .on_hover_text("Settings this view shares with others, set in Drawing settings");
        });
        if let Some(to) = follow {
            self.follow_view_template(views, to);
        }
        if let (Some(name), [view]) = (make, views) {
            let time = ui.input(|i| i.time);
            self.template_from(*view, name, time);
        }
        if edit {
            self.drawing.open_template = first.filter(|_| !mixed);
            self.open_drawing_settings_at(ui.ctx(), crate::app::start_ui::DrawingPage::Styles);
        }
    }

    /// A new template with the settings of view `view`, which follows it: one undo step.
    pub(crate) fn template_from(&mut self, view: ViewId, name: String, time: f64) {
        let doc = &mut self.drawing.editor.doc;
        // (The view's own, not as one placement has it.)
        let Some(v) = doc.view(view).cloned() else {
            return;
        };
        let template = ViewTemplate::of(name, &v, doc.draft_style().scale);
        doc.begin();
        match doc.add_view_template(template) {
            Ok(id) => {
                let template = Some(id);
                doc.set_view(view, View { template, ..v });
                self.drawing.editor.commit("New view template");
            }
            Err(why) => {
                doc.rollback();
                self.set_status(why.to_string(), true, time);
            }
        }
    }

    /// Drawing settings' list of view templates.
    pub(crate) fn view_templates_section(&mut self, ui: &mut egui::Ui) {
        theme::section_tip(
            ui,
            "View templates",
            "Settings any number of views share. Give one to a view in the Inspector; what it \
             leaves by view stays each view's own.",
        );
        let list = self.drawing.editor.doc.view_templates_shared();
        for (id, template) in list.iter() {
            ui.push_id(("view_template", id.0), |ui| {
                self.view_template_entry(ui, *id, template);
            });
        }
        let mut new = None;
        let mut presets = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("New view template").clicked() {
                let origin = Bounds {
                    min: DVec2::ZERO,
                    max: DVec2::ONE,
                };
                // (Dimensions and Notes by view: they go by each one's scale.)
                let plain = View::new("", origin, 1.0);
                new = Some(ViewTemplate::of("View template", &plain, 1.0));
            }
            if ui
                .button("New layer combination")
                .on_hover_text("A view template that sets only which layers show")
                .clicked()
            {
                new = Some(ViewTemplate {
                    name: "Layer combination".into(),
                    hidden_layers: Some(Default::default()),
                    ..Default::default()
                });
            }
            if ui
                .button("Presets")
                .on_hover_text(
                    "Four to start from: Presentation, Working, Linework and Setting out. \
                     Each sets what a view shows and leaves its layers to the view",
                )
                .clicked()
            {
                presets = true;
            }
        });
        if presets {
            self.add_studio_view_templates();
        }
        if let Some(mut template) = new {
            let doc = &mut self.drawing.editor.doc;
            template.name = doc.free_view_template_name(&template.name);
            doc.begin();
            let made = doc.add_view_template(template);
            self.drawing.editor.commit("New view template");
            self.drawing.open_template = made.ok();
        }
    }

    /// One template of the list: its name, which opens and shuts it, and what it sets.
    fn view_template_entry(&mut self, ui: &mut egui::Ui, id: ViewTemplateId, was: &ViewTemplate) {
        let open = self.drawing.open_template == Some(id);
        let uses = self.drawing.editor.doc.view_template_uses(id);
        ui.horizontal(|ui| {
            if ui.selectable_label(open, &was.name).clicked() {
                self.drawing.open_template = (!open).then_some(id);
            }
            let views = if uses == 1 { "view" } else { "views" };
            let used = format!("used by {uses} {views}");
            ui.label(egui::RichText::new(used).small().weak());
        });
        if !open {
            return;
        }
        let mut now = was.clone();
        let mut renamed = false;
        let mut delete = false;
        ui.indent("view_template_rows", |ui| {
            if let Some(name) =
                name_row(ui, ("view_template_name", id.0), "Template name", &was.name)
            {
                (now.name, renamed) = (name, true);
            }
            switch_row(ui, "Dimensions", &mut now.dimensions);
            switch_row(ui, "Notes", &mut now.notes);
            switch_row(ui, "Construction", &mut now.construction);
            switch_row(ui, "Fills", &mut now.fills);
            switch_row(ui, "Opening marks", &mut now.opening_marks);
            switch_row(ui, "Text", &mut now.texts);
            let mut layers = now.hidden_layers.is_some();
            theme::checkbox(ui, &mut layers, "Set which layers show");
            if layers != now.hidden_layers.is_some() {
                now.hidden_layers = layers.then(Default::default);
            }
            if let Some(hidden) = &mut now.hidden_layers {
                self.view_layers_row(ui, hidden, None);
            }
            let mut looks = now.layer_looks.is_some();
            theme::checkbox(ui, &mut looks, "Set how layers look");
            if looks != now.layer_looks.is_some() {
                now.layer_looks = looks.then(Default::default);
            }
            if let Some(looks) = &mut now.layer_looks {
                self.layer_look_rows(ui, LookOf::Template(id), looks, None);
            }
            delete = theme::danger_button(ui, "Delete template")
                .on_hover_text("The views that follow it stay as they look")
                .clicked();
            ui.add_space(6.0);
        });
        if delete {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.remove_view_template(id);
            self.drawing.editor.commit("Delete view template");
            self.drawing.open_template = None;
        } else if now != *was {
            let time = ui.input(|i| i.time);
            self.change_view_template(id, now, renamed, time);
        }
    }

    /// Change template `id` to `now`, with the views that follow it. `renamed`: its name was
    /// typed.
    pub(crate) fn change_view_template(
        &mut self,
        id: ViewTemplateId,
        now: ViewTemplate,
        renamed: bool,
        time: f64,
    ) {
        let doc = &mut self.drawing.editor.doc;
        let unmarked = doc.unmarked_openings();
        doc.begin();
        match doc.set_view_template(id, now) {
            Ok(()) if renamed => {
                self.drawing.editor.commit("Rename view template");
            }
            // (A color dragged is one undo step.)
            Ok(()) => {
                let key = format!("view template {}", id.0);
                self.commit_typing(CHANGE, Some(&key));
                self.say_marked(unmarked);
            }
            Err(why) => {
                doc.rollback();
                self.set_status(why.to_string(), true, time);
            }
        }
    }
}

/// Layers' looks of a view or a template, by layer.
pub(crate) type LayerLooks = std::collections::BTreeMap<LayerId, LayerLook>;
