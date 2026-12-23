//! The drawing's revisions (Drawing settings → Revisions): one list, each entry on any of the
//! sheets.

use drift_core::{Issue, IssueId, SheetId};
use eframe::egui;

use crate::app::sheets_ui::{next_revision, today};
use crate::*;

/// The widths of an entry's columns beside its description, which has the rest.
const REV: f32 = 36.0;
const DATE: f32 = 94.0;
const BUTTON: f32 = 20.0;

/// What typing in entry `id` merges by.
pub(crate) fn typing_key(id: IssueId) -> String {
    format!("issue {id}")
}

/// The revision after the drawing's last: its name, today's date, and the last one's By.
pub(crate) fn next_issue(doc: &drift_core::Document) -> Issue {
    let last = doc.issues().last().map(|(_, i)| i);
    Issue {
        rev: next_revision(last.map(|i| i.rev.as_str())),
        date: today(),
        description: if last.is_none() {
            "First issue".into()
        } else {
            String::new()
        },
        by: last.map_or_else(String::new, |i| i.by.clone()),
        ..Issue::default()
    }
}

impl DriftApp {
    /// Write a revision's text as it is being typed, on every sheet that has it: one undo step
    /// a visit.
    pub(crate) fn type_issue(&mut self, id: IssueId, issue: Issue) {
        let doc = &mut self.drawing.editor.doc;
        if doc.issue(id).is_none_or(|was| *was == issue) {
            return;
        }
        doc.begin();
        doc.set_issue(id, issue);
        self.commit_typing("Edit revision", Some(&typing_key(id)));
    }

    /// Change the drawing's revisions by `change` as one undo step.
    fn change_issues(&mut self, label: &str, change: impl FnOnce(&mut drift_core::Document)) {
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        change(&mut ed.doc);
        ed.commit(label);
    }

    /// Make the sheets' own revisions the drawing's.
    pub(crate) fn collect_revisions(&mut self, now: f64) {
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        let linked = ed.doc.collect_revisions();
        if linked == 0 {
            ed.doc.rollback();
            ed.sync();
            self.set_status("Nothing to collect".into(), false, now);
            return;
        }
        ed.commit("Collect revisions");
        let s = if linked == 1 { "" } else { "s" };
        self.set_status(format!("Collected {linked} revision{s}"), false, now);
    }

    /// Drawing settings → Revisions: the list, a line each, one open at a time.
    pub(crate) fn revisions_list(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Revisions");
        ui.label(
            egui::RichText::new(
                "One list for the drawing. Each can be on any of its sheets, and a change here \
                 changes it on them all.",
            )
            .small()
            .weak(),
        );
        ui.add_space(2.0);
        let issues = self.drawing.editor.doc.issues().to_vec();
        for (k, (id, was)) in issues.iter().enumerate() {
            ui.push_id(("issue", id.0), |ui| {
                self.issue_row(ui, *id, was);
                if self.drawing.open_issue == Some(*id) {
                    self.issue_details(ui, (k, issues.len()), *id, was);
                }
            });
        }
        let own = self.drawing.editor.doc.has_own_revisions();
        let (mut add, mut collect) = (false, false);
        ui.horizontal(|ui| {
            add = ui.button("Add revision").clicked();
            collect = own
                && ui
                    .button("Collect from sheets")
                    .on_hover_text(
                        "Put the revisions typed on single sheets in this list. No sheet's \
                         table changes",
                    )
                    .clicked();
        });
        if add {
            let issue = next_issue(&self.drawing.editor.doc);
            let mut made = None;
            self.change_issues("Add revision", |doc| made = Some(doc.add_issue(issue)));
            self.drawing.open_issue = made;
        }
        if collect {
            let now = ui.input(|i| i.time);
            self.collect_revisions(now);
        }
    }

    /// An entry's line: its name, date and description, what opens the rest of it, and what
    /// takes it off.
    fn issue_row(&mut self, ui: &mut egui::Ui, id: IssueId, was: &Issue) {
        let mut issue = was.clone();
        let open = self.drawing.open_issue == Some(id);
        let (mut toggle, mut remove) = (false, false);
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let rest = ui.available_width() - REV - DATE - 2.0 * BUTTON - 4.0 * gap;
            for (value, width, hint) in [
                (&mut issue.rev, REV, "Rev"),
                (&mut issue.date, DATE, "Date"),
                (&mut issue.description, rest.max(80.0), "Description"),
            ] {
                let field = egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(width);
                ui.add_enabled_ui(!was.issued, |ui| theme::field(ui, field))
                    .response
                    .on_disabled_hover_text(ISSUED);
            }
            let size = egui::Vec2::splat(BUTTON);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let what = if open { "Less" } else { "More" };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), what)
            });
            let color = ui.visuals().weak_text_color();
            theme::chevron(ui.painter(), rect.center(), open, color);
            toggle = response
                .on_hover_text("By, who it went to, and which sheets it is on")
                .clicked();
            ui.add_enabled_ui(!was.issued, |ui| {
                let delete = theme::delete_button(ui, "×", "Remove from every sheet");
                remove = delete.on_disabled_hover_text(ISSUED).clicked();
            });
        });
        if toggle {
            self.drawing.open_issue = (!open).then_some(id);
        }
        if remove {
            self.change_issues("Delete revision", |doc| doc.remove_issue(id));
        } else {
            self.type_issue(id, issue);
        }
    }

    /// The rest of the entry that is open, the `at.0`th of `at.1`.
    fn issue_details(&mut self, ui: &mut egui::Ui, at: (usize, usize), id: IssueId, was: &Issue) {
        // (As its line has it by now.)
        let Some(was) = self
            .drawing
            .editor
            .doc
            .issue(id)
            .cloned()
            .or(Some(was.clone()))
        else {
            return;
        };
        let mut issue = was.clone();
        let mut issued = was.issued;
        for (label, value, hint) in [
            ("By", &mut issue.by, ""),
            ("Issued to", &mut issue.to, "Client"),
        ] {
            theme::row(ui, label, |ui| {
                let field = egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(ui.available_width());
                ui.add_enabled_ui(!was.issued, |ui| theme::field(ui, field));
            });
        }
        theme::checkbox(ui, &mut issued, "Issued").on_hover_text(
            "It has gone out: its text and its clouds are locked until this is unticked",
        );
        self.type_issue(id, issue.clone());
        if issued != was.issued {
            let label = if issued {
                "Mark issued"
            } else {
                "Unmark issued"
            };
            self.change_issues(label, |doc| doc.set_issue(id, Issue { issued, ..issue }));
        }
        // (What the sheets draw isn't its text: it can change once it is issued.)
        let now = self.drawing.editor.doc.issue(id).cloned();
        if let Some(now) = now {
            let mut clouds = now.clouds;
            theme::row(ui, "Clouds", |ui| {
                egui::ComboBox::from_id_salt("issue-clouds")
                    .icon(crate::theme::combo_icon)
                    .selected_text(clouds.label())
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for c in drift_core::CloudShow::ALL {
                            ui.selectable_value(&mut clouds, c, c.label());
                        }
                    })
                    .response
                    .on_hover_text("How much of this revision's clouds the sheets draw");
            });
            if clouds != now.clouds {
                let label = "Revision clouds shown";
                self.change_issues(label, |doc| doc.set_issue(id, Issue { clouds, ..now }));
            }
        }
        self.issue_sheets(ui, id);
        let mut to = None;
        ui.horizontal(|ui| {
            let button = egui::Button::new("Move earlier");
            if ui.add_enabled(at.0 > 0, button).clicked() {
                to = Some(at.0 - 1);
            }
            let button = egui::Button::new("Move later");
            if ui.add_enabled(at.0 + 1 < at.1, button).clicked() {
                to = Some(at.0 + 1);
            }
        });
        if let Some(to) = to {
            self.change_issues("Reorder revisions", |doc| doc.move_issue(id, to));
        }
        ui.add_space(6.0);
    }

    /// Which sheets an entry is on: a menu that stays open while they are ticked.
    fn issue_sheets(&mut self, ui: &mut egui::Ui, id: IssueId) {
        let doc = &self.drawing.editor.doc;
        // (By a cloud too, whether or not it is ticked: that one goes with the cloud.)
        let on: Vec<SheetId> = doc.sheets_showing_issue(id).collect();
        let clouded: Vec<SheetId> = doc
            .sheets()
            .filter(|(_, s)| drift_core::Document::cloud_issues(s).contains(&id))
            .map(|(s, _)| s)
            .collect();
        let sheets: Vec<(SheetId, String)> = doc
            .sheets()
            .map(|(s, sheet)| (s, crate::app::sheet_editor::sheet_label(sheet)))
            .collect();
        if sheets.is_empty() {
            return;
        }
        let mut put: Vec<(SheetId, bool)> = Vec::new();
        theme::row(ui, "Sheets", |ui| {
            let button = ui
                .button(format!("{} of {}", on.len(), sheets.len()))
                .on_hover_text("The sheets whose revision tables have it");
            egui::Popup::menu(&button)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(180.0);
                    if ui
                        .add_enabled(on.len() < sheets.len(), egui::Button::new("On every sheet"))
                        .clicked()
                    {
                        put = sheets.iter().map(|(s, _)| (*s, true)).collect();
                    }
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (s, label) in &sheets {
                                let there = on.contains(s);
                                let cloud = clouded.contains(s);
                                let row = ui.add_enabled_ui(!cloud, |ui| {
                                    theme::menu_check(ui, there, label, "")
                                });
                                let row = row
                                    .inner
                                    .on_disabled_hover_text("It has a cloud of this revision");
                                if row.clicked() {
                                    put.push((*s, !there));
                                }
                            }
                        });
                });
        });
        if !put.is_empty() {
            self.change_issues("Revision on sheets", |doc| {
                for (s, on) in put {
                    doc.put_issue_on(id, s, on);
                }
            });
        }
    }
}

/// Why an issued revision's fields can't be typed in.
pub(crate) const ISSUED: &str = "Issued: untick Issued in Drawing settings to change it";
