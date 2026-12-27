//! Title block masters in the window: the Master row of Sheet setup, their list in Drawing
//! settings, and a master's guide lines on the sheet.

use std::collections::BTreeMap;

use drift_core::{Guides, Sheet, SheetId, SheetMaster, SheetMasterId, TitleBlock};

use crate::app::named_styles_ui::{name_row, typed_row};
use crate::*;

/// The guides' color: read on white paper and on dark, and none of a drag's own lines.
pub(crate) const GUIDE: egui::Color32 = egui::Color32::from_rgb(0x12, 0xA5, 0x94);
/// How near a guide the menu was opened to take it away (points).
const ON_GUIDE: f64 = 6.0;

/// What was chosen in a Master row.
pub(crate) enum MasterChoice {
    Follow(Option<SheetMasterId>),
    /// A new one, made from the sheet, by this name.
    New(String),
    Edit,
}

/// ` on its 5 sheets`, ` on 1 sheet`, or nothing for none.
fn on_sheets(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => ", on 1 sheet".to_owned(),
        n => format!(", on its {n} sheets"),
    }
}

/// The Master row of `count` sheets, which follow `now` (`None` where they differ).
pub(crate) fn master_row(
    ui: &mut egui::Ui,
    now: Option<Option<SheetMasterId>>,
    all: &BTreeMap<SheetMasterId, SheetMaster>,
    count: usize,
) -> Option<MasterChoice> {
    let name = |id: Option<SheetMasterId>| {
        let m = id.and_then(|id| all.get(&id));
        m.map_or("None", |m| m.name.as_str())
    };
    let mut chose = None;
    theme::row(ui, "Master", |ui| {
        let typed = ui.id().with("new_sheet_master");
        egui::ComboBox::from_id_salt("sheet_master")
            .icon(theme::combo_icon)
            .selected_text(now.map_or("Mixed", name))
            .width(ui.available_width())
            .height(420.0)
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                for id in std::iter::once(None).chain(all.keys().map(|id| Some(*id))) {
                    let mut row = ui.selectable_label(now == Some(id), name(id));
                    if id.is_none() {
                        row = row.on_hover_text("Its title block stays as it is, its own");
                    }
                    if row.clicked() {
                        chose = Some(MasterChoice::Follow(id));
                        ui.close();
                    }
                }
                ui.separator();
                if count == 1 {
                    ui.horizontal(|ui| {
                        let mut text: String = ui.data(|d| d.get_temp(typed)).unwrap_or_default();
                        let field = theme::field(
                            ui,
                            egui::TextEdit::singleline(&mut text)
                                .hint_text("New from this")
                                .desired_width(120.0),
                        );
                        field.widget_info(|| {
                            let kind = egui::WidgetType::TextEdit;
                            egui::WidgetInfo::labeled(kind, true, "New master name")
                        });
                        let enter =
                            field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let named = !text.trim().is_empty();
                        let add = ui
                            .add_enabled(named, egui::Button::new("Add master"))
                            .on_hover_text("One with this sheet's title block, which it follows");
                        if named && (enter || add.clicked()) {
                            chose = Some(MasterChoice::New(std::mem::take(&mut text)));
                            ui.close();
                        }
                        ui.data_mut(|d| d.insert_temp(typed, text));
                    });
                }
                if ui.button("Edit masters…").clicked() {
                    chose = Some(MasterChoice::Edit);
                    ui.close();
                }
            })
            .response
            .on_hover_text("A title block and guide lines shared with other sheets");
    });
    chose
}

/// The Style row: which title block, a `template` by its name while there is one. `by` says what
/// sets it, where it isn't to be chosen here. The built-in one chosen, if one was.
pub(crate) fn style_row(
    ui: &mut egui::Ui,
    now: TitleBlock,
    template: Option<&str>,
    by: Option<&str>,
) -> Option<TitleBlock> {
    let shown = match template {
        Some(name) if name.trim().is_empty() => "Template",
        Some(name) => name,
        None => now.label(),
    };
    let mut chose = None;
    theme::row(ui, "Style", |ui| {
        let menu = ui.add_enabled_ui(by.is_none(), |ui| {
            egui::ComboBox::from_id_salt("title_block")
                .icon(theme::combo_icon)
                .selected_text(shown)
                .width(ui.available_width())
                // (A template's name is the file's, of any length.)
                .truncate()
                .show_ui(ui, |ui| {
                    if template.is_some() {
                        let _ = ui.selectable_label(true, shown);
                    }
                    for t in TitleBlock::ALL {
                        let on = template.is_none() && now == t;
                        if ui.selectable_label(on, t.label()).clicked() && !on {
                            chose = Some(t);
                        }
                    }
                })
                .response
        });
        if let Some(by) = by {
            menu.inner.on_disabled_hover_text(format!("Set by {by}"));
        }
    });
    chose
}

/// Places on the paper as they are typed: mm, or inches in an imperial drawing.
pub(crate) fn places_text(mm: &[f64], imperial: bool) -> String {
    let per = if imperial { 25.4 } else { 1.0 };
    let one = |v: &f64| {
        let text = format!("{:.4}", v / per);
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    mm.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Places typed as a list, in mm. One that reads as one of `was` is that one, to the last digit.
pub(crate) fn places(text: &str, was: &[f64], imperial: bool) -> Result<Vec<f64>, String> {
    let per = if imperial { 25.4 } else { 1.0 };
    let mut out = Vec::new();
    for t in text.split([',', ';']).map(str::trim) {
        if t.is_empty() {
            continue;
        }
        let v: f64 = (t.parse().ok().filter(|v: &f64| v.is_finite()))
            .ok_or_else(|| format!("\"{t}\" isn't a length"))?;
        let mm = v * per;
        if !(0.0..=drift_core::sheet_masters::FARTHEST_GUIDE).contains(&mm) {
            let far = drift_core::sheet_masters::FARTHEST_GUIDE / per;
            let unit = if imperial { "in" } else { "mm" };
            return Err(format!("A guide goes from 0 to {} {unit}", far.floor()));
        }
        let same = was.iter().find(|w| (**w - mm).abs() < 0.005);
        out.push(same.copied().unwrap_or(mm));
    }
    if out.len() > drift_core::sheet_masters::MOST_GUIDES {
        return Err("100 guides at most".to_owned());
    }
    Ok(out)
}

impl DriftApp {
    /// The guides that show on `sheet`: its master's, on its paper. None while they are hidden.
    pub(crate) fn sheet_guides(&self, sheet: &Sheet) -> Guides {
        if !self.show_sheet_guides {
            return Guides::default();
        }
        self.drawing.editor.doc.guides_of(sheet).on(sheet.size())
    }

    /// The guides over the page, on screen only.
    pub(crate) fn paint_sheet_guides(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        sheet: &Sheet,
    ) {
        let (guides, size) = (self.sheet_guides(sheet), sheet.size());
        for k in 0..2 {
            for at in guides.along(k) {
                let (mut a, mut b) = (DVec2::ZERO, size);
                (a[k], b[k]) = (*at, *at);
                let ends = [a, b].map(|p| self.paper_to_preview(rect, p));
                painter.line_segment(ends, egui::Stroke::new(1.0, GUIDE));
            }
        }
    }

    /// Do what a Master row chose for `sheets`: one undo step.
    pub(crate) fn choose_master(
        &mut self,
        ctx: &egui::Context,
        sheets: &[SheetId],
        choice: MasterChoice,
    ) {
        let doc = &mut self.drawing.editor.doc;
        let (id, label) = match choice {
            MasterChoice::Edit => {
                let first = sheets.first().and_then(|s| doc.sheet(*s));
                self.drawing.open_master = first.and_then(|s| s.master);
                self.open_drawing_settings_at(ctx, crate::app::start_ui::DrawingPage::Sheets);
                return;
            }
            MasterChoice::Follow(id) => {
                doc.begin();
                (id, "Title block master")
            }
            MasterChoice::New(name) => {
                let Some(sheet) = sheets.first().and_then(|s| doc.sheet(*s)) else {
                    return;
                };
                // (With the guides of the one it followed, if any.)
                let mut master = SheetMaster::of(name, sheet);
                master.guides = doc.guides_of(sheet);
                doc.begin();
                match doc.add_sheet_master(master) {
                    Ok(id) => (Some(id), "New title block master"),
                    Err(why) => {
                        doc.rollback();
                        self.set_status(why.to_string(), true, ctx.input(|i| i.time));
                        return;
                    }
                }
            }
        };
        let doc = &mut self.drawing.editor.doc;
        for s in sheets {
            if let Some(mut sheet) = doc.sheet(*s).cloned().filter(|s| s.master != id) {
                sheet.master = id;
                doc.set_sheet(*s, sheet);
            }
        }
        self.drawing.editor.commit(label);
    }

    /// Drawing settings' list of title block masters.
    pub(crate) fn sheet_masters_section(&mut self, ui: &mut egui::Ui) {
        theme::section_tip(
            ui,
            "Title block masters",
            "A title block and guide lines that sheets share. Choose one for a sheet in Sheet \
             setup.",
        );
        let list = self.drawing.editor.doc.sheet_masters_shared();
        for (id, master) in list.iter() {
            ui.push_id(("title_block_master", id.0), |ui| {
                self.sheet_master_entry(ui, *id, master);
            });
        }
        if ui
            .button("New master")
            .on_hover_text("One with the title block of the sheet shown")
            .clicked()
        {
            let shown = self.current_sheet();
            let doc = &mut self.drawing.editor.doc;
            let name = doc.free_sheet_master_name("Master");
            let master = match shown.and_then(|id| doc.sheet(id)) {
                Some(sheet) => SheetMaster::of(name, sheet),
                None => SheetMaster::of(name, &Sheet::new("")),
            };
            doc.begin();
            let made = doc.add_sheet_master(master);
            self.drawing.editor.commit("New title block master");
            self.drawing.open_master = made.ok();
        }
    }

    /// One master of the list: its name, which opens and shuts it, and what it has.
    fn sheet_master_entry(&mut self, ui: &mut egui::Ui, id: SheetMasterId, was: &SheetMaster) {
        let open = self.drawing.open_master == Some(id);
        let uses = self.drawing.editor.doc.sheets_on_master(id).len();
        ui.horizontal(|ui| {
            if ui.selectable_label(open, &was.name).clicked() {
                self.drawing.open_master = (!open).then_some(id);
            }
            let used = format!(
                "used by {uses} {}",
                if uses == 1 { "sheet" } else { "sheets" }
            );
            ui.label(egui::RichText::new(used).small().weak());
        });
        if !open {
            return;
        }
        let time = ui.input(|i| i.time);
        let imperial = self.imperial();
        let mut now = was.clone();
        let mut label = "Change title block master";
        let (mut edit, mut delete, mut wrong) = (false, false, None);
        ui.indent("sheet_master_rows", |ui| {
            if let Some(name) = name_row(ui, ("sheet_master_name", id.0), "Master name", &was.name)
            {
                (now.name, label) = (name, "Rename title block master");
            }
            let template = was.template.as_ref().map(|t| t.name.as_str());
            if let Some(t) = style_row(ui, was.title_block, template, None) {
                now.set_title_block(t);
            }
            theme::row(ui, "Template", |ui| {
                let sheets = self.current_sheet().is_some();
                edit = ui
                    .add_enabled(
                        sheets && (was.title_block != TitleBlock::None || was.template.is_some()),
                        egui::Button::new("Edit…"),
                    )
                    .on_hover_text("Change its border, layout and fields")
                    .on_disabled_hover_text("There is no title block, or no sheet, to show")
                    .clicked();
            });
            let unit = if imperial { "in" } else { "mm" };
            for (k, name, hint, from) in [
                (0, "Vertical guides", "30, 210", "left"),
                (1, "Horizontal guides", "148.5", "bottom"),
            ] {
                let text = places_text(was.guides.along(k), imperial);
                let tip = format!("In {unit} from the paper's {from} edge, with commas between");
                let typed = typed_row(ui, (name, id.0), name, name, &text, hint, &tip);
                match typed.map(|t| places(&t, was.guides.along(k), imperial)) {
                    Some(Ok(mm)) => {
                        *now.guides.along_mut(k) = mm;
                        label = "Edit guides";
                    }
                    Some(Err(why)) => wrong = Some(why),
                    None => {}
                }
            }
            delete = theme::danger_button(ui, "Delete master")
                .on_hover_text("Its sheets keep their title block")
                .clicked();
            ui.add_space(6.0);
        });
        if let Some(why) = wrong {
            self.set_status(why, true, time);
        }
        if delete {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.remove_sheet_master(id);
            self.drawing.editor.commit("Delete title block master");
            self.drawing.open_master = None;
        } else if now != *was {
            self.change_sheet_master(id, now, label, time);
        }
        if edit {
            self.edit_master_title_block(id);
        }
    }

    /// Change master `id` to `now`, with the sheets that follow it: one undo step. Whether it was.
    pub(crate) fn change_sheet_master(
        &mut self,
        id: SheetMasterId,
        now: SheetMaster,
        label: &str,
        time: f64,
    ) -> bool {
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        match doc.set_sheet_master(id, now) {
            Ok(()) => {
                self.drawing.editor.commit(label);
                true
            }
            Err(why) => {
                doc.rollback();
                self.set_status(why.to_string(), true, time);
                false
            }
        }
    }

    /// Bare paper's menu: a guide where it was opened, or the one there taken away.
    pub(crate) fn guide_items(&mut self, ui: &mut egui::Ui, sheet: &Sheet) {
        let size = sheet.size();
        let at = self.drawing.view.menu_paper;
        let at = at.filter(|p| p.cmpge(DVec2::ZERO).all() && p.cmple(size).all());
        let master = sheet.master.and_then(|id| {
            let m = self.drawing.editor.doc.sheet_master(id)?;
            Some((id, m.clone()))
        });
        let why = if master.is_none() {
            "Guides belong to a title block master. Choose one in Sheet setup"
        } else {
            "Open this menu on the paper"
        };
        let mut now = None;
        for (k, name) in [(0, "Add vertical guide"), (1, "Add horizontal guide")] {
            let there = at.zip(master.as_ref());
            let most = drift_core::sheet_masters::MOST_GUIDES;
            let full = (master.as_ref()).is_some_and(|(_, m)| m.guides.along(k).len() >= most);
            let why = if full { "100 guides at most" } else { why };
            let there = there.filter(|_| !full);
            let item = ui
                .add_enabled(there.is_some(), egui::Button::new(name))
                .on_hover_text("A line on every sheet of the master, which views snap to")
                .on_disabled_hover_text(why);
            if item.clicked()
                && let Some((p, (_, m))) = there
            {
                let step = if self.imperial() { 25.4 / 8.0 } else { 1.0 };
                let mut m = m.clone();
                let place = ((p[k] / step).round() * step).min(size[k]);
                m.guides.along_mut(k).push(place);
                now = Some((m, "Add guide", "Guide added to"));
                ui.close();
            }
        }
        // The nearest one, if the menu was opened on it.
        let near = ON_GUIDE / f64::from(self.drawing.view.preview.zoom);
        let shown = self.sheet_guides(sheet);
        let on = at.and_then(|p| {
            (0..2)
                .flat_map(|k| {
                    shown
                        .along(k)
                        .iter()
                        .map(move |g| (k, *g, (g - p[k]).abs()))
                })
                .filter(|(_, _, d)| *d <= near)
                .min_by(|a, b| a.2.total_cmp(&b.2))
        });
        if let (Some((k, g, _)), Some((_, m))) = (on, &master)
            && ui.button("Remove guide").clicked()
        {
            let mut m = m.clone();
            m.guides.along_mut(k).retain(|v| *v != g);
            now = Some((m, "Remove guide", "Guide removed from"));
            ui.close();
        }
        if let (Some((m, label, said)), Some((id, was))) = (now, master) {
            let time = ui.input(|i| i.time);
            let name = m.name.clone();
            // (One added is seen, and what is said is of it, not of the switch.)
            if !std::mem::replace(&mut self.show_sheet_guides, true) {
                self.view_seen = None;
            }
            if m.guides.settled() == was.guides {
                self.set_status("There is a guide there already".into(), false, time);
            } else if self.change_sheet_master(id, m, label, time) {
                let on = on_sheets(self.drawing.editor.doc.sheets_on_master(id).len());
                self.set_status(format!("{said} master {name}{on}"), false, time);
            }
        }
    }

    /// `master Studio`, and `, on its 5 sheets`: the master `sheet` follows.
    pub(crate) fn master_words(&self, sheet: &Sheet) -> Option<(String, String)> {
        let id = sheet.master?;
        let doc = &self.drawing.editor.doc;
        let name = format!("master {}", doc.sheet_master(id)?.name);
        Some((name, on_sheets(doc.sheets_on_master(id).len())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_places_reads_back_and_keeps_what_was_there() {
        let was = [30.0, 210.123_456_789];
        let text = places_text(&was, false);
        assert_eq!(text, "30, 210.1235");
        assert_eq!(places(&text, &was, false).unwrap(), was);
        assert_eq!(places("1; 2.5,", &[], true).unwrap(), [25.4, 63.5]);
        assert_eq!(places_text(&[25.4, 63.5], true), "1, 2.5");
        assert_eq!(places("", &was, false).unwrap(), [0.0; 0]);
        assert_eq!(
            places("12x", &[], false).unwrap_err(),
            "\"12x\" isn't a length"
        );
        assert!(places("6000", &[], false).unwrap_err().contains("5000 mm"));
        assert!(places("-1", &[], false).is_err());
        let far = places("200", &[], true).unwrap_err();
        assert_eq!(far, "A guide goes from 0 to 196 in");
        assert!(places("196", &[], true).is_ok());
    }
}
