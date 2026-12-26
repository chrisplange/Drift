//! The Sheets list: what narrows it, the sheets picked in it, and what is done to several at
//! once: numbered one after another, and set up together.

use std::collections::BTreeSet;

use drift_core::{PaperSize, Sheet, SheetColours, SheetId, TitleBlock, TitleBlockTemplate};
use eframe::egui;

use crate::app::sheet_editor::{next_sheet_number, sheet_label};
use crate::app::sheet_masters_ui::{MasterChoice, master_row};
use crate::app::sheet_set_ui::{GroupChoice, group_rows};
use crate::app::sheets_ui::today;
use crate::{DriftApp, theme};

/// The Sheets list of the Sheets panel: what narrows it, and the sheets picked in it.
#[derive(Default)]
pub(crate) struct SheetsList {
    /// Only the sheets whose number, name or group contains this (any case).
    pub(crate) filter: String,
    /// The sheets picked with Shift and Ctrl. None: the one shown is all there is.
    pub(crate) picked: BTreeSet<SheetId>,
    /// Where a Shift-click's run starts.
    pub(crate) anchor: Option<SheetId>,
    /// Sheet setup is open for the picked ones, rather than the one shown.
    pub(crate) setup: bool,
}

/// The Renumber dialog, while open.
pub(crate) struct Renumber {
    /// The sheets, in order.
    sheets: Vec<SheetId>,
    start: String,
    /// The first frame: focus the field.
    fresh: bool,
}

/// What the menu of several picked sheets asked for.
pub(crate) enum SeveralChoice {
    Setup,
    Renumber,
    Group(GroupChoice),
}

/// The right-click menu of `n` picked sheets.
pub(crate) fn several_menu(
    ui: &mut egui::Ui,
    n: usize,
    groups: &[String],
    now: Option<&str>,
) -> Option<SeveralChoice> {
    let mut chose = None;
    if ui.button(format!("Set up {n} sheets…")).clicked() {
        chose = Some(SeveralChoice::Setup);
    }
    if ui.button("Renumber…").clicked() {
        chose = Some(SeveralChoice::Renumber);
    }
    ui.menu_button("Group", |ui| {
        if let Some(g) = group_rows(ui, groups, now) {
            chose = Some(SeveralChoice::Group(g));
        }
    });
    if chose.is_some() {
        ui.close();
    }
    chose
}

/// `count` numbers, `start` and on from it.
pub(crate) fn renumbered(start: &str, count: usize) -> Vec<String> {
    let first = start.trim().to_owned();
    std::iter::successors(Some(first), |n| Some(next_sheet_number(Some(n))))
        .take(count)
        .collect()
}

/// What `values` all are; `None` where they differ.
fn shared<T: PartialEq + Clone>(values: &[T]) -> Option<T> {
    let first = values.first()?;
    values.iter().all(|v| v == first).then(|| first.clone())
}

const MIXED: &str = "Mixed";

/// A menu of `items` for several sheets whose own are `values`. The one chosen, if one was:
/// the one some of them have already, too.
fn mixed_menu<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    label: &str,
    items: &[(T, String)],
    values: &[T],
) -> Option<T> {
    let now = shared(values);
    let text = items.iter().find(|(t, _)| Some(t) == now.as_ref());
    let text = text.map_or(MIXED, |(_, text)| text);
    let mut chosen = None;
    theme::row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(("several", label))
            .icon(theme::combo_icon)
            .selected_text(text)
            .width(ui.available_width())
            .height(320.0)
            .truncate()
            .show_ui(ui, |ui| {
                for (t, text) in items {
                    if ui.selectable_label(Some(t) == now.as_ref(), text).clicked() {
                        chosen = Some(t.clone());
                    }
                }
            });
    });
    chosen
}

/// Where it is kept that one of the texts of several sheets has the keyboard.
fn typing_id() -> egui::Id {
    egui::Id::new("several_sheets_typing")
}

/// A text of several sheets whose own are `values`: what was typed for all of them, if
/// something was.
fn mixed_text(ui: &mut egui::Ui, label: &str, values: &[String], hint: &str) -> Option<String> {
    let now = shared(values);
    let hint = if now.is_none() { MIXED } else { hint };
    let mut text = now.unwrap_or_default();
    let mut typed = false;
    let salt = ui.id();
    theme::row(ui, label, |ui| {
        let field = theme::field(
            ui,
            egui::TextEdit::singleline(&mut text)
                .id(salt.with(("several_text", label)))
                .hint_text(hint)
                .desired_width(ui.available_width()),
        );
        if field.has_focus() {
            ui.data_mut(|d| d.insert_temp(typing_id(), true));
        }
        typed = field.changed();
    });
    typed.then_some(text)
}

/// A tick of several sheets whose own are `values`.
fn mixed_tick(ui: &mut egui::Ui, label: &str, values: &[bool]) -> Option<bool> {
    let now = shared(values);
    let mut on = now.unwrap_or(false);
    let tick = theme::Checkbox::new(&mut on, label).indeterminate(now.is_none());
    ui.add(tick).changed().then_some(on)
}

/// A change to each of several sheets, and whether it is typing.
type SheetEdit = (Box<dyn Fn(&mut Sheet)>, bool);

/// The rows that several sheets are set up with together. The change asked for, if one was;
/// `group` is a group chosen for them.
fn several_rows(
    ui: &mut egui::Ui,
    sheets: &[&Sheet],
    project: &drift_core::Project,
    groups: &[String],
    group: &mut Option<GroupChoice>,
    masters: &std::collections::BTreeMap<drift_core::SheetMasterId, drift_core::SheetMaster>,
    master: &mut Option<MasterChoice>,
) -> Option<SheetEdit> {
    let mut edit: Option<SheetEdit> = None;
    let text = |f: &dyn Fn(&Sheet) -> &String| -> Vec<String> {
        sheets.iter().map(|s| f(s).clone()).collect()
    };
    theme::section(ui, "Sheet");
    if let Some(t) = mixed_text(ui, "Status", &text(&|s| &s.fields.status), "For permit") {
        edit = Some((Box::new(move |s| s.fields.status.clone_from(&t)), true));
    }
    let theirs = shared(&text(&|s| &s.set_group));
    theme::row(ui, "Group", |ui| {
        let shown = match theirs.as_deref() {
            None => MIXED,
            Some("") => "None",
            Some(g) => g,
        };
        egui::ComboBox::from_id_salt("several_group")
            .icon(theme::combo_icon)
            .selected_text(shown)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                if let Some(g) = group_rows(ui, groups, theirs.as_deref()) {
                    *group = Some(g);
                }
            });
    });
    let ticks = |f: &dyn Fn(&Sheet) -> bool| sheets.iter().map(|s| f(s)).collect::<Vec<_>>();
    if let Some(on) = mixed_tick(ui, "In sheet index", &ticks(&|s| s.listed)) {
        edit = Some((Box::new(move |s| s.listed = on), false));
    }
    if let Some(on) = mixed_tick(ui, "In exports", &ticks(&|s| s.exported)) {
        edit = Some((Box::new(move |s| s.exported = on), false));
    }
    theme::section(ui, "Paper");
    let sizes = PaperSize::STANDARD.map(|p| (p, crate::app::sheet_setup::paper_label(p)));
    let now: Vec<PaperSize> = sheets.iter().map(|s| s.paper).collect();
    let mut sizes = sizes.to_vec();
    // (One of its own, that they all have.)
    if let Some(own) = shared(&now).filter(|p| !sizes.iter().any(|(s, _)| s == p)) {
        sizes.insert(0, (own, crate::app::sheet_setup::paper_label(own)));
    }
    if let Some(paper) = mixed_menu(ui, "Size", &sizes, &now) {
        edit = Some((Box::new(move |s| s.paper = paper), false));
    }
    let ways = [
        (false, "Landscape".to_owned()),
        (true, "Portrait".to_owned()),
    ];
    if let Some(way) = mixed_menu(ui, "Orientation", &ways, &ticks(&|s| s.portrait)) {
        edit = Some((Box::new(move |s| s.portrait = way), false));
    }
    let styles = SheetColours::ALL.map(|c| (c, theme::us(c.label()).to_string()));
    let now: Vec<SheetColours> = sheets.iter().map(|s| s.colours).collect();
    if let Some(c) = mixed_menu(ui, "Plot style", &styles, &now) {
        edit = Some((Box::new(move |s| s.colours = c), false));
    }
    theme::section(ui, "Title block");
    let theirs: Vec<_> = sheets.iter().map(|s| s.master).collect();
    *master = master_row(ui, shared(&theirs), masters, sheets.len());
    // (A template they all have shows by its name; choosing a built-in one lets it go. Two of
    // one name can still be different ones.)
    type Style = Result<TitleBlock, TitleBlockTemplate>;
    let mut styles: Vec<(Style, String)> = TitleBlock::ALL
        .map(|t| (Ok(t), t.label().to_owned()))
        .to_vec();
    let of = |s: &&Sheet| -> Style {
        s.template()
            .map_or(Ok(s.title_block), |t| Err(TitleBlockTemplate::clone(t)))
    };
    let now: Vec<Style> = sheets.iter().map(of).collect();
    if let Some(Err(t)) = shared(&now) {
        let name = match t.name.trim() {
            "" => "Template".to_owned(),
            _ => t.name.clone(),
        };
        styles.insert(0, (Err(t), name));
    }
    let own = theirs.iter().all(Option::is_none);
    let style = ui.add_enabled_ui(own, |ui| mixed_menu(ui, "Style", &styles, &now));
    if !own {
        style.response.on_disabled_hover_text("Set by a master");
    }
    if let Some(Ok(t)) = style.inner {
        edit = Some((Box::new(move |s| s.set_title_block(t)), false));
    }
    let from_project = |v: &str| match v.trim() {
        "" => String::new(),
        v => format!("{v}  · from project"),
    };
    let hint = from_project(&project.company);
    if let Some(t) = mixed_text(ui, "Company", &text(&|s| &s.fields.company), &hint) {
        edit = Some((Box::new(move |s| s.fields.company.clone_from(&t)), true));
    }
    if let Some(t) = mixed_text(ui, "Drawn by", &text(&|s| &s.fields.author), "") {
        edit = Some((Box::new(move |s| s.fields.author.clone_from(&t)), true));
    }
    if let Some(t) = mixed_text(ui, "Checked", &text(&|s| &s.fields.checked), "") {
        edit = Some((Box::new(move |s| s.fields.checked.clone_from(&t)), true));
    }
    if project.fields == drift_core::FieldSet::Mechanical
        && let Some(t) = mixed_text(ui, "Material", &text(&|s| &s.fields.material), "")
    {
        edit = Some((Box::new(move |s| s.fields.material.clone_from(&t)), true));
    }
    if let Some(t) = mixed_text(ui, "Date", &text(&|s| &s.fields.date), "") {
        edit = Some((Box::new(move |s| s.fields.date.clone_from(&t)), true));
    }
    theme::row(ui, "", |ui| {
        if ui.button("Today").clicked() {
            edit = Some((Box::new(|s| s.fields.date = today()), false));
        }
    });
    for f in &project.custom {
        let own = |s: &&Sheet| s.custom.get(&f.name).cloned().unwrap_or_default();
        let values: Vec<String> = sheets.iter().map(own).collect();
        // (Apart from the rows above, one of which may have its name.)
        let typed = ui.push_id("own_sheet_field", |ui| {
            mixed_text(ui, &f.name, &values, &from_project(&f.value))
        });
        if let Some(t) = typed.inner {
            let name = f.name.clone();
            edit = Some((
                Box::new(move |s| {
                    // (Emptied, they read the drawing's again.)
                    if t.is_empty() {
                        s.custom.remove(&name);
                    } else {
                        s.custom.insert(name.clone(), t.clone());
                    }
                }),
                true,
            ));
        }
    }
    edit
}

impl DriftApp {
    /// A click on `id`'s row in the Sheets list with Shift or Ctrl, whose rows are `shown` in
    /// order: Ctrl adds it to the picked ones or takes it from them, Shift picks the run from
    /// the one last clicked. The sheet on the canvas stays, and is the first picked.
    pub(crate) fn pick_in_sheets_list(
        &mut self,
        id: SheetId,
        shown: &[SheetId],
        modifiers: egui::Modifiers,
    ) {
        let on = self.shown_tab().filter(|s| shown.contains(s));
        let list = &mut self.drawing.sheets_list;
        // (One alone shows as none: the sheet on the canvas is what is picked then.)
        if list.picked.len() < 2 {
            list.picked.clear();
            list.picked.extend(on);
            list.anchor = on.or(Some(id));
        }
        let spot = |s: SheetId| shown.iter().position(|x| *x == s);
        if modifiers.shift
            && let Some((a, b)) = list.anchor.and_then(spot).zip(spot(id))
            && let Some(run) = shown.get(a.min(b)..=a.max(b))
        {
            if !modifiers.command {
                list.picked.clear();
            }
            list.picked.extend(run.iter().copied());
        } else {
            if !list.picked.remove(&id) {
                list.picked.insert(id);
            }
            list.anchor = Some(id);
        }
    }

    /// The sheets picked in the Sheets list, in order, when there are several.
    pub(crate) fn several_sheets(&self) -> Option<Vec<SheetId>> {
        let picked = &self.drawing.sheets_list.picked;
        let sheets = self.drawing.editor.doc.sheets().map(|(id, _)| id);
        let picked: Vec<SheetId> = sheets.filter(|id| picked.contains(id)).collect();
        (picked.len() > 1).then_some(picked)
    }

    /// Let go of picked sheets that aren't there, or (unless something is being done to them)
    /// whose rows aren't among `shown`.
    pub(crate) fn settle_sheets_list(&mut self, shown: &[SheetId]) {
        let busy = self.show_sheet_setup && self.drawing.sheets_list.setup
            || self.drawing.naming_group.is_some()
            || self.drawing.renumber.is_some();
        let doc = &self.drawing.editor.doc;
        let list = &mut self.drawing.sheets_list;
        let there = |s: &SheetId| doc.sheet(*s).is_some() && (busy || shown.contains(s));
        list.picked.retain(there);
        list.anchor = list.anchor.filter(there);
    }

    pub(crate) fn choose_for_several(&mut self, ctx: &egui::Context, choice: SeveralChoice) {
        let Some(sheets) = self.several_sheets() else {
            return;
        };
        match choice {
            SeveralChoice::Setup => {
                self.show_sheet_setup = true;
                self.drawing.sheets_list.setup = true;
                crate::app::dialogs::bring_to_front(ctx, "Sheet setup");
            }
            SeveralChoice::Renumber => self.start_renumber(),
            SeveralChoice::Group(choice) => self.choose_group(sheets, choice),
        }
    }

    /// Change sheets `ids`, each by `edit`: one undo step, or with `typing` part of the run
    /// of typing it is in.
    pub(crate) fn update_sheets(
        &mut self,
        ids: &[SheetId],
        edit: &dyn Fn(&mut Sheet),
        typing: bool,
    ) {
        let doc = &self.drawing.editor.doc;
        let changed: Vec<(SheetId, Sheet)> = ids
            .iter()
            .filter_map(|id| {
                let was = doc.sheet(*id)?;
                let mut now = was.clone();
                edit(&mut now);
                (now != *was).then_some((*id, now))
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        for (id, s) in &changed {
            self.tick_as_exported(*id, s.exported);
        }
        self.drawing.editor.doc.begin();
        for (id, s) in changed {
            self.drawing.editor.doc.set_sheet(id, s);
        }
        let label = if typing {
            "Edit sheet text"
        } else {
            "Edit sheets"
        };
        let key = format!("sheets {ids:?}");
        self.commit_typing(label, typing.then_some(key.as_str()));
    }

    /// Sheet setup for the sheets picked in the Sheets list: what they can share, `Mixed`
    /// where they differ. It closes when fewer than two are picked.
    pub(crate) fn several_setup_window(&mut self, ctx: &egui::Context) {
        // Undo in one of its texts is the drawing's: the text's own would put what the box
        // showed (nothing, where the sheets differ) on all of them.
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(typing_id()))
            .is_some()
        {
            use egui::{Key, Modifiers};
            let redo = ctx.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y)
            });
            if redo {
                self.step_history(false);
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                self.step_history(true);
            }
        }
        let Some(ids) = self.several_sheets() else {
            self.drawing.sheets_list.setup = false;
            self.show_sheet_setup = false;
            return;
        };
        let doc = &self.drawing.editor.doc;
        let sheets: Vec<Sheet> = ids
            .iter()
            .filter_map(|id| doc.sheet(*id))
            .cloned()
            .collect();
        let sheets: Vec<&Sheet> = sheets.iter().collect();
        let (project, groups) = (doc.project().clone(), doc.sheet_groups());
        let (mut open, mut close) = (true, false);
        let (mut group, mut master) = (None, None);
        let masters = doc.sheet_masters_shared();
        let mut edit = None;
        theme::dialog(ctx, "Sheet setup")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                close = theme::dialog_title(ui, "Sheet setup", true);
                let names: Vec<String> = sheets.iter().map(|s| sheet_label(s)).collect();
                let count = egui::RichText::new(format!("{} sheets", sheets.len()));
                ui.label(count.small().weak())
                    .on_hover_text(names.join("\n"));
                let room = (ctx.content_rect().height() - 160.0).max(200.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room)
                    .show(ui, |ui| {
                        ui.push_id(("several_sheets", &ids), |ui| {
                            ui.set_max_width(ui.available_width() - 10.0);
                            edit = several_rows(
                                ui,
                                &sheets,
                                &project,
                                &groups,
                                &mut group,
                                &masters,
                                &mut master,
                            );
                        });
                    });
            });
        if let Some((edit, typing)) = edit {
            self.update_sheets(&ids, &edit, typing);
        }
        if let Some(choice) = master {
            self.choose_master(ctx, &ids, choice);
        }
        // (Last: it can move them among the others.)
        if let Some(choice) = group {
            self.choose_group(ids, choice);
        }
        if !open || close {
            self.show_sheet_setup = false;
            self.drawing.sheets_list.setup = false;
        }
    }

    /// Open Renumber for the sheets picked in the Sheets list, or for all of them.
    pub(crate) fn start_renumber(&mut self) {
        let doc = &self.drawing.editor.doc;
        let all = || doc.sheets().map(|(id, _)| id).collect();
        let sheets: Vec<SheetId> = self.several_sheets().unwrap_or_else(all);
        let Some(first) = sheets.first().and_then(|id| doc.sheet(*id)) else {
            return;
        };
        let start = match first.fields.number.trim() {
            "" => next_sheet_number(None),
            n => n.to_owned(),
        };
        self.drawing.renumber = Some(Renumber {
            sheets,
            start,
            fresh: true,
        });
    }

    pub(crate) fn renumber_dialog(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.drawing.renumber else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let (mut apply, mut cancel) = (false, false);
        let id = egui::Id::new("renumber_start");
        let modal = egui::Modal::new(egui::Id::new("renumber_sheets"))
            .frame(theme::dialog_frame(&ctx.style_of(ctx.theme())))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                let n = r.sheets.len();
                let title = format!("Renumber {n} sheet{}", if n == 1 { "" } else { "s" });
                theme::dialog_title(ui, &title, false);
                theme::row(ui, "Start at", |ui| {
                    let field = egui::TextEdit::singleline(&mut r.start)
                        .id(id)
                        .desired_width(ui.available_width());
                    let field = theme::field(ui, field);
                    if std::mem::take(&mut r.fresh) {
                        field.request_focus();
                    }
                });
                let numbers = renumbered(&r.start, n);
                let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
                let taken = |number: &str| {
                    let mut others = doc.sheets().filter(|(id, _)| !r.sheets.contains(id));
                    others.any(|(_, s)| same(&s.fields.number, number))
                };
                let dark = ui.visuals().dark_mode;
                let named = !r.start.trim().is_empty();
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        for (id, number) in r.sheets.iter().zip(&numbers).filter(|_| named) {
                            let Some(s) = doc.sheet(*id) else {
                                continue;
                            };
                            let was = match s.fields.number.trim() {
                                "" => "None",
                                n => n,
                            };
                            let line = format!("{was} → {number}  {}", s.name);
                            let mut line = egui::RichText::new(line);
                            let clash = taken(number);
                            if clash {
                                line = line.color(theme::warning_color(dark));
                            }
                            let line = ui.add(egui::Label::new(line).truncate());
                            if clash {
                                line.on_hover_text(number_clash(number));
                            }
                        }
                    });
                let clash = numbers.iter().filter(|_| named).find(|n| taken(n));
                if let Some(n) = clash {
                    ui.colored_label(theme::warning_color(dark), number_clash(n));
                }
                apply = named && ui.input(|i| i.key_pressed(egui::Key::Enter));
                theme::dialog_buttons(ui, |ui| {
                    cancel = ui.button("Cancel").clicked();
                    let go = theme::primary_button("Renumber", dark);
                    apply |= ui.add_enabled(named, go).clicked();
                });
            });
        cancel |= modal.should_close();
        if apply {
            let (sheets, start) = (std::mem::take(&mut r.sheets), r.start.clone());
            self.drawing.renumber = None;
            let now = ctx.input(|i| i.time);
            self.renumber_sheets(&sheets, &start, now);
        } else if cancel {
            self.drawing.renumber = None;
        }
    }

    /// Number `sheets` from `start` on, in that order: one undo step.
    fn renumber_sheets(&mut self, sheets: &[SheetId], start: &str, now: f64) {
        let doc = &mut self.drawing.editor.doc;
        doc.begin();
        for (id, number) in sheets.iter().zip(renumbered(start, sheets.len())) {
            if let Some(mut s) = doc.sheet(*id).cloned() {
                s.fields.number = number;
                doc.set_sheet(*id, s);
            }
        }
        self.drawing.editor.commit("Renumber sheets");
        let n = sheets.len();
        let text = format!("Renumbered {n} sheet{}", if n == 1 { "" } else { "s" });
        self.set_status(text, false, now);
    }
}

/// What is said of a sheet number another sheet has.
pub(crate) fn number_clash(number: &str) -> String {
    format!("Another sheet is number {}", number.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_on_from_the_first() {
        for (start, want) in [
            (" A-101 ", ["A-101", "A-102", "A-103"]),
            ("S-09", ["S-09", "S-10", "S-11"]),
            ("A1.09", ["A1.09", "A1.10", "A1.11"]),
            ("A-199", ["A-199", "A-200", "A-201"]),
            ("9", ["9", "10", "11"]),
            ("Cover", ["Cover", "Cover-2", "Cover-3"]),
        ] {
            assert_eq!(renumbered(start, 3), want);
        }
        assert!(renumbered("A", 0).is_empty());
    }
}
