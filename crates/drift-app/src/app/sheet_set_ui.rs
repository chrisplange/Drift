//! The drawing's own fields that every sheet has, and the groups its sheets are in.

use drift_core::title_template::field_name_refusal;
use drift_core::{CustomField, Sheet, SheetId};
use eframe::egui;

use crate::{DriftApp, theme};

/// The New group dialog, while open: the sheets that go in it, and its name.
pub(crate) struct NamingGroup {
    sheets: Vec<SheetId>,
    name: String,
    /// The group that is given another name, rather than a new one made.
    was: Option<String>,
    /// The first frame: focus the field.
    fresh: bool,
}

/// What a group heading's menu asked for.
pub(crate) enum HeadingChoice {
    Rename,
    /// Past the group after it, or before.
    Move(bool),
}

/// What a Group menu asked for.
pub(crate) enum GroupChoice {
    /// This group (empty: none).
    Of(String),
    New,
}

/// The rows of a Group menu: none, the drawing's groups, and a new one. `now` is ticked.
pub(crate) fn group_rows(
    ui: &mut egui::Ui,
    groups: &[String],
    now: Option<&str>,
) -> Option<GroupChoice> {
    let mut chose = None;
    if ui.selectable_label(now == Some(""), "None").clicked() {
        chose = Some(GroupChoice::Of(String::new()));
    }
    for g in groups {
        if theme::name_item_with(ui, g, Some(now == Some(g.as_str())), None).clicked() {
            chose = Some(GroupChoice::Of(g.clone()));
        }
    }
    ui.separator();
    if ui.button("New group…").clicked() {
        chose = Some(GroupChoice::New);
    }
    if chose.is_some() {
        ui.close();
    }
    chose
}

/// A group's heading in the Sheets list, with how many sheets are in it: a click folds it.
pub(crate) fn group_heading(
    ui: &mut egui::Ui,
    open: bool,
    name: &str,
    count: usize,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::LIST_ROW),
        egui::Sense::click(),
    );
    let shown = if name.is_empty() { "No group" } else { name };
    let label = format!(
        "{shown}, {count} sheet{}",
        if count == 1 { "" } else { "s" }
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, &label)
    });
    let n = theme::neutrals(ui.visuals().dark_mode);
    theme::paint_row(ui, rect, false, response.hovered());
    let glyph = match open {
        true => crate::icons::Glyph::ChevronDown,
        false => crate::icons::Glyph::ChevronRight,
    };
    let chevron = egui::pos2(rect.left() + 10.0, rect.center().y);
    let chevron = egui::Rect::from_center_size(chevron, egui::Vec2::splat(12.0));
    crate::icons::glyph(ui.painter(), chevron, glyph, n.tertiary);
    let font = egui::FontId::new(theme::size::LABEL, theme::bold());
    let painter = ui.painter().with_clip_rect(rect);
    let count = painter.layout_no_wrap(
        count.to_string(),
        egui::FontId::proportional(theme::size::LABEL),
        n.tertiary,
    );
    let end = rect.right() - 8.0 - count.size().x;
    let galley = theme::one_line(&painter, shown, font, n.secondary, end - rect.left() - 28.0);
    let y = |g: &egui::Galley| rect.center().y - g.size().y / 2.0;
    painter.galley(egui::pos2(end, y(&count)), count, n.tertiary);
    let elided = galley.elided;
    painter.galley(
        egui::pos2(rect.left() + 20.0, y(&galley)),
        galley,
        n.secondary,
    );
    if elided {
        response.on_hover_text(shown)
    } else {
        response
    }
}

/// The value rows of the drawing's own fields for `sheet`, in Sheet setup. Returns whether one
/// was typed in.
pub(crate) fn custom_rows(ui: &mut egui::Ui, custom: &[CustomField], sheet: &mut Sheet) -> bool {
    let mut typing = false;
    for f in custom {
        let hint = match f.value.trim() {
            "" => String::new(),
            v => format!("{v}  · from project"),
        };
        let mut text = sheet.custom.get(&f.name).cloned().unwrap_or_default();
        let mut typed = false;
        theme::row(ui, &f.name, |ui| {
            // (By its name: another field's undo must not be this one's.)
            let id = ui.make_persistent_id(("own_sheet_field", &f.name));
            typed = theme::field(
                ui,
                egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .hint_text(hint)
                    .desired_width(ui.available_width()),
            )
            .changed();
        });
        if typed {
            typing = true;
            // (Emptied, it reads the drawing's again.)
            if text.is_empty() {
                sheet.custom.remove(&f.name);
            } else {
                sheet.custom.insert(f.name.clone(), text);
            }
        }
    }
    typing
}

impl DriftApp {
    /// Drawing settings → Project → the fields of the drawing's own: each with the value
    /// sheets read, and a row to add one. Returns whether a value was typed in.
    pub(crate) fn custom_fields_rows(
        &mut self,
        ui: &mut egui::Ui,
        custom: &mut Vec<CustomField>,
    ) -> bool {
        ui.add_space(4.0);
        ui.label("Your own fields");
        let mut typing = false;
        let mut remove = None;
        for f in custom.iter_mut() {
            let name = f.name.clone();
            theme::row(ui, &name, |ui| {
                let button = 20.0 + ui.spacing().item_spacing.x;
                let id = ui.make_persistent_id(("sheet_field", &name));
                typing |= theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut f.value)
                        .id(id)
                        .hint_text("On every sheet")
                        .desired_width(ui.available_width() - button),
                )
                .changed();
                let label = format!("Remove {name}");
                if theme::delete_button(ui, &label, "Remove this field from every sheet").clicked()
                {
                    remove = Some(name.clone());
                }
            });
        }
        theme::row(ui, "Add field", |ui| {
            let button = theme::button_width(ui, "Add") + ui.spacing().item_spacing.x;
            let id = ui.make_persistent_id("new_sheet_field");
            let field = theme::field(
                ui,
                egui::TextEdit::singleline(&mut self.drawing.new_field)
                    .id(id)
                    .hint_text("Phase")
                    .desired_width(ui.available_width() - button),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let named = !self.drawing.new_field.trim().is_empty();
            let add = ui.add_enabled(named, egui::Button::new("Add")).clicked();
            if (add || entered) && named {
                self.add_sheet_field(custom);
                if entered {
                    field.request_focus();
                }
            }
        });
        let name = self.drawing.new_field.trim();
        if let Some(why) = field_name_refusal(name, custom).filter(|_| !name.is_empty()) {
            ui.colored_label(theme::warning_color(ui.visuals().dark_mode), why);
        }
        let example = custom.first().map_or("Phase", |f| f.name.as_str());
        ui.label(
            egui::RichText::new(format!(
                "Write one in a title block template, a note, a table or a file name as \
                 {{{example}}}."
            ))
            .small()
            .weak(),
        );
        if let Some(name) = remove {
            self.remove_sheet_field(&name);
            custom.retain(|f| f.name != name);
        }
        typing
    }

    fn add_sheet_field(&mut self, custom: &mut Vec<CustomField>) {
        let name = self.drawing.new_field.trim().to_owned();
        if field_name_refusal(&name, custom).is_some() {
            return;
        }
        let field = CustomField {
            name,
            value: String::new(),
        };
        let mut project = self.drawing.editor.doc.project().clone();
        project.custom.push(field.clone());
        custom.push(field);
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_project(project);
        self.drawing.editor.commit("Add sheet field");
        self.drawing.new_field.clear();
    }

    /// Take a field off the drawing, with every sheet's value of it: one undo step.
    pub(crate) fn remove_sheet_field(&mut self, name: &str) {
        let doc = &mut self.drawing.editor.doc;
        let mut project = doc.project().clone();
        project.custom.retain(|f| f.name != name);
        let theirs: Vec<(SheetId, Sheet)> = doc
            .sheets()
            .filter(|(_, s)| s.custom.contains_key(name))
            .map(|(id, s)| (id, s.clone()))
            .collect();
        doc.begin();
        doc.set_project(project);
        for (id, mut s) in theirs {
            s.custom.remove(name);
            doc.set_sheet(id, s);
        }
        self.drawing.editor.commit("Remove sheet field");
    }

    /// Put `sheets` in a group, or ask what a new one is called.
    pub(crate) fn choose_group(&mut self, sheets: Vec<SheetId>, choice: GroupChoice) {
        match choice {
            GroupChoice::Of(group) => self.group_sheets(&sheets, &group),
            GroupChoice::New => {
                self.drawing.naming_group = Some(NamingGroup {
                    sheets,
                    name: String::new(),
                    was: None,
                    fresh: true,
                });
            }
        }
    }

    /// Put `sheets` in `group` (empty: none), with the ones in it: one undo step.
    pub(crate) fn group_sheets(&mut self, sheets: &[SheetId], group: &str) {
        let doc = &mut self.drawing.editor.doc;
        let there = |id: &SheetId| doc.sheet(*id).is_some_and(|s| s.set_group == group);
        if sheets.iter().all(there) {
            return;
        }
        doc.begin();
        let went = doc.group_sheets(sheets, group);
        self.drawing.editor.commit("Group sheets");
        self.follow_sheets(&went);
        self.open_sheet_group(group);
    }

    /// Put sheet `id` at position `to`, in `group`: one undo step (none if it is there).
    pub(crate) fn place_sheet(&mut self, id: SheetId, to: usize, group: &str) {
        let doc = &mut self.drawing.editor.doc;
        let from = doc.sheets().position(|(s, _)| s == id);
        let same = doc.sheet(id).is_some_and(|s| s.set_group == group);
        if from.is_none() || same && from == Some(to) {
            return;
        }
        doc.begin();
        let went = doc.place_sheet(id, to, group);
        self.drawing.editor.commit("Move sheet");
        self.follow_sheets(&went);
    }

    /// Move earlier and Move later, to position `to` beside where it is: past the edge of its
    /// group it goes into the next one, before it goes on in it.
    pub(crate) fn step_sheet(&mut self, id: SheetId, to: usize) {
        let doc = &self.drawing.editor.doc;
        let group = |s: &Sheet| s.set_group.clone();
        let from = doc.sheets().position(|(s, _)| s == id);
        let own = doc.sheet(id).map(group);
        let beside = doc.sheets().nth(to).map(|(_, s)| group(s));
        match (from, own, beside) {
            (Some(from), Some(own), Some(beside)) if own != beside => {
                self.place_sheet(id, from, &beside);
            }
            (_, Some(own), _) => self.place_sheet(id, to, &own),
            _ => {}
        }
    }

    /// What a group heading's menu asked for.
    pub(crate) fn change_group(&mut self, group: &str, choice: HeadingChoice) {
        let doc = &mut self.drawing.editor.doc;
        match choice {
            HeadingChoice::Rename => {
                let theirs = doc.sheets().filter(|(_, s)| s.set_group == group);
                self.drawing.naming_group = Some(NamingGroup {
                    sheets: theirs.map(|(id, _)| id).collect(),
                    name: group.to_owned(),
                    was: Some(group.to_owned()),
                    fresh: true,
                });
            }
            HeadingChoice::Move(later) => {
                doc.begin();
                let went = doc.move_sheet_group(group, later);
                self.drawing.editor.commit("Move group");
                self.follow_sheets(&went);
            }
        }
    }

    /// Where a group's sheets show or don't, in the Sheets list.
    pub(crate) fn sheet_group_open(&self, group: &str) -> bool {
        !self.drawing.folded_groups.contains(group)
    }

    fn open_sheet_group(&mut self, group: &str) {
        self.drawing.folded_groups.remove(group);
    }

    pub(crate) fn fold_sheet_group(&mut self, group: &str) {
        if !self.drawing.folded_groups.remove(group) {
            self.drawing.folded_groups.insert(group.to_owned());
        }
    }

    /// What a new group is called.
    pub(crate) fn new_group_dialog(&mut self, ctx: &egui::Context) {
        let Some(g) = &mut self.drawing.naming_group else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::new("new_sheet_group"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                let (title, button) = match g.was {
                    Some(_) => ("Rename group", "Rename"),
                    None => ("New group", "Add"),
                };
                theme::dialog_title(ui, title, false);
                let field = theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut g.name)
                        .id(egui::Id::new("new_sheet_group_name"))
                        .hint_text("Plans")
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut g.fresh) {
                    field.request_focus();
                }
                let named = !g.name.trim().is_empty();
                apply = named && ui.input(|i| i.key_pressed(egui::Key::Enter));
                theme::dialog_buttons(ui, |ui| {
                    cancel = ui.button("Cancel").clicked();
                    let add = theme::primary_button(button, ui.visuals().dark_mode);
                    apply |= ui.add_enabled(named, add).clicked();
                });
            });
        cancel |= modal.should_close();
        if apply {
            let name = g.name.trim().to_owned();
            let sheets = std::mem::take(&mut g.sheets);
            self.drawing.naming_group = None;
            self.group_sheets(&sheets, &name);
        } else if cancel {
            self.drawing.naming_group = None;
        }
    }
}
