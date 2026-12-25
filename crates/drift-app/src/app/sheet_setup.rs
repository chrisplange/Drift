//! Sheet setup (#662): what is set once for a sheet (its number and name, paper, plot style,
//! title block and revisions), in a dialog of its own, so the Inspector is left to what is
//! picked. What every sheet shares (the project and its logo) is in Drawing settings.
//!
//! As in Drawing settings, a change shows on the sheet as it is made: each is one undo step,
//! and so is each visit to a text field.

use drift_core::{Issue, IssueId, PaperSize, Revision, Sheet, SheetColours, SheetId, TitleBlock};

use crate::app::sheets_ui::{next_revision, today};
use crate::*;

/// A paper size's name alone: "A3", "ANSI B" (a custom size is its dimensions).
fn paper_name(paper: PaperSize) -> String {
    let label = paper.label();
    match label.split_once(" (") {
        Some((name, _)) => name.to_owned(),
        None => label,
    }
}

/// A paper size with its dimensions, short side first: "A3 (297 × 420 mm)",
/// "ANSI B (11 × 17 in)".
pub(crate) fn paper_label(paper: PaperSize) -> String {
    if matches!(paper, PaperSize::Custom(..)) {
        return paper.label();
    }
    let (long, short) = paper.sides();
    let (per, unit) = if paper.is_ansi() {
        (drift_core::units::MM_PER_INCH, "in")
    } else {
        (1.0, "mm")
    };
    // (To the hundredth: back from millimetres, 8.5 in is 8.5.)
    let side = |mm: f64| (mm / per * 100.0).round() / 100.0;
    format!(
        "{} ({} × {} {unit})",
        paper_name(paper),
        side(short),
        side(long)
    )
}

/// A sheet's setup in a line, for the Inspector: "A3 landscape · Grayscale".
pub(crate) fn sheet_summary(sheet: &Sheet) -> String {
    format!(
        "{} {} · {}",
        paper_name(sheet.paper),
        if sheet.portrait {
            "portrait"
        } else {
            "landscape"
        },
        theme::us(sheet.colours.label())
    )
}

/// A text field that fills its row. Returns whether it was typed in.
pub(crate) fn text_row(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) -> bool {
    let mut typed = false;
    theme::row(ui, label, |ui| {
        typed = theme::field(
            ui,
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(ui.available_width()),
        )
        .changed();
    });
    typed
}

impl DriftApp {
    /// Show sheet `id` and open its setup.
    pub(crate) fn open_sheet_setup(&mut self, ctx: &egui::Context, id: SheetId) {
        self.show_sheet(Some(id));
        self.open_shown_sheet_setup(ctx);
    }

    /// Sheet setup, for the sheet on the canvas: showing another sheet shows that one's, and
    /// going back to the model closes it.
    pub(crate) fn sheet_setup_window(&mut self, ctx: &egui::Context) {
        if !self.show_sheet_setup {
            return;
        }
        if self.drawing.sheets_list.setup {
            self.several_setup_window(ctx);
            return;
        }
        let shown = self
            .current_sheet()
            .filter(|_| self.drawing.view.sheet_preview);
        let Some((id, mut sheet)) =
            shown.and_then(|id| Some((id, self.drawing.editor.doc.sheet(id)?.clone())))
        else {
            self.show_sheet_setup = false;
            return;
        };
        let mut open = true;
        let mut close = false;
        let mut typing = false;
        let mut typed = None;
        let mut group = None;
        let alike = self
            .drawing
            .editor
            .doc
            .sheets_numbered_alike()
            .contains(&id);
        theme::dialog(ctx, "Sheet setup")
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(460.0);
                close = theme::dialog_title(ui, "Sheet setup", true);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::app::sheet_editor::sheet_label(&sheet))
                            .small()
                            .weak(),
                    )
                    .truncate(),
                );
                // (All of it without scrolling, where the window has the height.)
                let room = (ctx.content_rect().height() - 160.0).max(200.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room)
                    .show(ui, |ui| {
                        // (By sheet, so a field's cursor and undo never carry to another.)
                        ui.push_id(("sheet_setup", id.0), |ui| {
                            ui.set_max_width(ui.available_width() - 10.0);
                            let groups = self.drawing.editor.doc.sheet_groups();
                            typing |= sheet_section(ui, &mut sheet, &groups, &mut group, alike);
                            paper_section(ui, &mut sheet);
                            typing |= self.title_block_section(ui, &mut sheet);
                            let issues = self.drawing.editor.doc.issues();
                            let shown = self.drawing.editor.doc.revision_rows(&sheet);
                            typing |= revisions_section(ui, &mut sheet, issues, shown, &mut typed);
                        });
                    });
            });
        // (A revision of the drawing's first: the sheet, which reads the same by then, makes no
        // step of its own, and a run of typing stays one.)
        if let Some((issue, to)) = typed {
            self.type_issue(issue, to);
        }
        self.update_sheet(id, sheet, None, typing);
        // (Last: it can move the sheet among the others.)
        if let Some(choice) = group {
            self.choose_group(vec![id], choice);
        }
        self.show_sheet_setup = open && !close;
    }

    /// The title block: which, its template, and the sheet's own text in it. (That text can
    /// be typed on the sheet too, where the title block has a place for it.)
    fn title_block_section(&mut self, ui: &mut egui::Ui, sheet: &mut Sheet) -> bool {
        let mut typing = false;
        theme::section(ui, "Title block");
        // A template (#445) shows by its name; picking a built-in one lets it go.
        let template = sheet.template().map(|t| t.name.clone());
        let shown = match &template {
            Some(name) if name.trim().is_empty() => "Template".to_owned(),
            Some(name) => name.clone(),
            None => sheet.title_block.label().to_owned(),
        };
        theme::row(ui, "Style", |ui| {
            egui::ComboBox::from_id_salt("title_block")
                .icon(crate::theme::combo_icon)
                .selected_text(shown.clone())
                .width(ui.available_width())
                // (A template's name is the file's, of any length.)
                .truncate()
                .show_ui(ui, |ui| {
                    if template.is_some() {
                        let _ = ui.selectable_label(true, &shown);
                    }
                    for t in TitleBlock::ALL {
                        let on = template.is_none() && sheet.title_block == t;
                        if ui.selectable_label(on, t.label()).clicked() && !on {
                            sheet.set_title_block(t);
                        }
                    }
                });
        });
        self.title_block_template_row(ui, sheet);
        let custom = &self.drawing.editor.doc.project().custom;
        let unknown = sheet.template().map(|t| t.unknown_tokens(custom));
        if let Some(line) = crate::app::title_block_ui::unknown_line(&unknown.unwrap_or_default()) {
            ui.colored_label(theme::warning_color(ui.visuals().dark_mode), line);
        }
        // The project's title and company show as hints: typing one here is this sheet's own.
        let project = self.drawing.editor.doc.project().clone();
        let or = |own: &'static str, shared: &str| -> String {
            if shared.trim().is_empty() {
                own.to_owned()
            } else {
                format!("{}  · from project", shared.trim())
            }
        };
        let f = &mut sheet.fields;
        typing |= text_row(
            ui,
            "Title",
            &mut f.title,
            &or("Drawing title", &project.name),
        );
        typing |= text_row(ui, "Company", &mut f.company, &or("", &project.company));
        typing |= text_row(ui, "Drawn by", &mut f.author, "");
        typing |= text_row(ui, "Checked", &mut f.checked, "");
        if project.fields == drift_core::FieldSet::Mechanical {
            typing |= text_row(ui, "Material", &mut f.material, "");
        }
        theme::row(ui, "Date", |ui| {
            let button = theme::button_width(ui, "Today") + ui.spacing().item_spacing.x;
            typing |= theme::field(
                ui,
                egui::TextEdit::singleline(&mut f.date)
                    .desired_width(ui.available_width() - button),
            )
            .changed();
            if ui.button("Today").clicked() {
                f.date = today();
            }
        });
        typing |= crate::app::sheet_set_ui::custom_rows(ui, &project.custom, sheet);
        theme::row(ui, "Project", |ui| {
            if ui
                .button("Project settings…")
                .on_hover_text(
                    "The logo and the project's name, number, client, address and company, \
                     shared by every sheet (File → Drawing settings)",
                )
                .clicked()
            {
                self.open_drawing_settings(ui.ctx());
            }
        });
        typing
    }
}

/// The sheet's number, name and status. Returns whether one was typed in.
fn sheet_section(
    ui: &mut egui::Ui,
    sheet: &mut Sheet,
    groups: &[String],
    group: &mut Option<crate::app::sheet_set_ui::GroupChoice>,
    alike: bool,
) -> bool {
    theme::section(ui, "Sheet");
    let mut typing = text_row(ui, "Number", &mut sheet.fields.number, "A-101");
    if alike {
        let why = crate::app::sheet_list_ui::number_clash(&sheet.fields.number);
        ui.colored_label(theme::warning_color(ui.visuals().dark_mode), why);
    }
    typing |= text_row(ui, "Name", &mut sheet.name, "");
    theme::row(ui, "Status", |ui| {
        // A field of its own, with the common statuses in a menu beside it.
        let room = ui.available_width();
        typing |= theme::field(
            ui,
            egui::TextEdit::singleline(&mut sheet.fields.status)
                .hint_text("For permit")
                .desired_width(room - 44.0),
        )
        .on_hover_text("What the sheet is issued for")
        .changed();
        egui::ComboBox::from_id_salt("sheet_status")
            .icon(crate::theme::combo_icon)
            .selected_text("")
            .width(20.0)
            .show_ui(ui, |ui| {
                for s in drift_core::sheets::STATUSES {
                    if ui.selectable_label(sheet.fields.status == s, s).clicked() {
                        sheet.fields.status = s.to_owned();
                    }
                }
            })
            .response
            .on_hover_text("Common statuses");
    });
    theme::row(ui, "Group", |ui| {
        let shown = match sheet.set_group.as_str() {
            "" => "None",
            g => g,
        };
        egui::ComboBox::from_id_salt("sheet_group")
            .icon(crate::theme::combo_icon)
            .selected_text(shown)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                if let Some(g) =
                    crate::app::sheet_set_ui::group_rows(ui, groups, Some(&sheet.set_group))
                {
                    *group = Some(g);
                }
            })
            .response
            .on_hover_text("Sheets in a group are together, under its name in the Sheets panel");
    });
    theme::checkbox(ui, &mut sheet.listed, "In sheet index").on_hover_text(
        "Whether the drawing's sheet indexes, and its revision and view lists, take this sheet \
         in",
    );
    theme::checkbox(ui, &mut sheet.exported, "In exports")
        .on_hover_text("Whether Export and Print start with this sheet ticked");
    typing
}

/// The paper: its size, which way up, and how it prints.
fn paper_section(ui: &mut egui::Ui, sheet: &mut Sheet) {
    theme::section(ui, "Paper");
    theme::row(ui, "Size", |ui| {
        egui::ComboBox::from_id_salt("paper_size")
            .icon(crate::theme::combo_icon)
            .selected_text(paper_label(sheet.paper))
            .width(ui.available_width())
            .height(320.0)
            .show_ui(ui, |ui| {
                for p in PaperSize::STANDARD {
                    ui.selectable_value(&mut sheet.paper, p, paper_label(p));
                }
            });
    });
    let orientation = |portrait: bool| if portrait { "Portrait" } else { "Landscape" };
    theme::row(ui, "Orientation", |ui| {
        egui::ComboBox::from_id_salt("orientation")
            .icon(crate::theme::combo_icon)
            .selected_text(orientation(sheet.portrait))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for p in [false, true] {
                    ui.selectable_value(&mut sheet.portrait, p, orientation(p));
                }
            });
    });
    // How it prints: in colour, in greys, or black lines over grey fills.
    theme::row(ui, "Plot style", |ui| {
        egui::ComboBox::from_id_salt("plot_style")
            .icon(crate::theme::combo_icon)
            .selected_text(theme::us(sheet.colours.label()))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for c in SheetColours::ALL {
                    ui.selectable_value(&mut sheet.colours, c, theme::us(c.label()));
                }
            });
    });
}

/// The revision table, a row each, and a button for the next. Returns whether one of the
/// sheet's own was typed in; `typed` is an entry of the drawing's list (`issues`) that was, by
/// its row here. `shown`: the rows the sheet shows, with which of its own each is (none for one
/// its clouds give it).
fn revisions_section(
    ui: &mut egui::Ui,
    sheet: &mut Sheet,
    issues: &[(IssueId, Issue)],
    shown: Vec<(Option<usize>, Revision)>,
    typed: &mut Option<(IssueId, Issue)>,
) -> bool {
    /// The widths of the columns either side of the description, which has the rest.
    const REV: f32 = 40.0;
    const DATE: f32 = 88.0;
    const BY: f32 = 48.0;
    const REMOVE: f32 = 20.0;
    theme::section(ui, "Revisions");
    let mut typing = false;
    let mut remove = None;
    let gap = ui.spacing().item_spacing.x;
    let description = (ui.available_width() - REV - DATE - BY - REMOVE - 4.0 * gap).max(80.0);
    if !shown.is_empty() {
        ui.horizontal(|ui| {
            for (name, width) in [
                ("Rev", REV),
                ("Date", DATE),
                ("Description", description),
                ("By", BY),
            ] {
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 14.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(width);
                        ui.label(egui::RichText::new(name).small().weak());
                    },
                );
            }
        });
    }
    let clouds = drift_core::Document::cloud_issues(sheet);
    let last = shown.last().map(|(_, r)| r.rev.clone());
    let by_cloud: Vec<IssueId> = shown
        .iter()
        .filter(|(k, _)| k.is_none())
        .filter_map(|(_, r)| r.issue)
        .collect();
    for (k, mut row) in shown {
        let r = match k.and_then(|k| sheet.revisions.get_mut(k)) {
            Some(own) => own,
            None => &mut row,
        };
        // (One with a cloud here goes with the cloud, whether or not it is ticked.)
        let by_cloud = r.issue.is_some_and(|i| clouds.contains(&i));
        let entry = r.issue.and_then(|id| issues.iter().find(|(i, _)| *i == id));
        let issued = entry.is_some_and(|(_, i)| i.issued);
        ui.horizontal(|ui| {
            for (value, width) in [
                (&mut r.rev, REV),
                (&mut r.date, DATE),
                (&mut r.description, description),
                (&mut r.by, BY),
            ] {
                let field = egui::TextEdit::singleline(value).desired_width(width);
                let mut field = ui
                    .add_enabled_ui(!issued, |ui| theme::field(ui, field))
                    .inner;
                if entry.is_some() {
                    field = field.on_hover_text(if by_cloud {
                        "From a cloud on this sheet"
                    } else {
                        "From the drawing's revisions"
                    });
                }
                let field = field.on_disabled_hover_text(crate::app::revisions_ui::ISSUED);
                typing |= entry.is_none() && field.changed();
            }
            // (One of the drawing's goes off this sheet only, issued or not.)
            if !by_cloud && theme::delete_button(ui, "×", "Remove from this sheet").clicked() {
                remove = k;
            }
        });
        if let Some((id, was)) = entry.filter(|(_, i)| !i.reads_as(r)) {
            let to = Issue {
                rev: r.rev.clone(),
                date: r.date.clone(),
                description: r.description.clone(),
                by: r.by.clone(),
                ..was.clone()
            };
            *typed = Some((*id, to));
        }
    }
    if let Some(k) = remove {
        sheet.revisions.remove(k);
    }
    let (mut add, mut from_list) = (false, None);
    ui.horizontal(|ui| {
        add = ui.button("Add revision").clicked();
        let there = |id: IssueId| {
            by_cloud.contains(&id) || sheet.revisions.iter().any(|r| r.issue == Some(id))
        };
        let lacks: Vec<_> = issues.iter().filter(|(id, _)| !there(*id)).collect();
        if lacks.is_empty() {
            return;
        }
        ui.menu_button("Add from drawing", |ui| {
            for (id, issue) in lacks {
                let what = [issue.rev.trim(), issue.description.trim()];
                let what: Vec<&str> = what.into_iter().filter(|t| !t.is_empty()).collect();
                if ui.button(what.join(" · ")).clicked() {
                    from_list = Some(issue.row(*id));
                    ui.close();
                }
            }
        });
    });
    if let Some(row) = from_list {
        // (Put in the list's order as the sheet is written.)
        sheet.revisions.push(row);
    }
    if add {
        let rev = next_revision(last.as_deref());
        let first = last.is_none();
        sheet.revisions.push(Revision {
            rev,
            date: today(),
            description: if first {
                "First issue".into()
            } else {
                String::new()
            },
            by: sheet.fields.author.clone(),
            issue: None,
        });
    }
    typing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_sizes_show_their_dimensions() {
        assert_eq!(paper_label(PaperSize::A3), "A3 (297 × 420 mm)");
        assert_eq!(paper_label(PaperSize::A0), "A0 (841 × 1189 mm)");
        assert_eq!(paper_label(PaperSize::AnsiA), "ANSI A (8.5 × 11 in)");
        assert_eq!(paper_label(PaperSize::AnsiB), "ANSI B (11 × 17 in)");
        assert_eq!(paper_label(PaperSize::AnsiE), "ANSI E (34 × 44 in)");
        assert_eq!(paper_label(PaperSize::Custom(500.0, 300.0)), "500 × 300 mm");
    }

    #[test]
    fn a_sheet_is_summed_up_in_a_line() {
        let mut sheet = Sheet::new("Plan");
        assert_eq!(sheet_summary(&sheet), "A3 landscape · Color");
        sheet.paper = PaperSize::AnsiB;
        sheet.portrait = true;
        sheet.colours = SheetColours::Greyscale;
        assert_eq!(sheet_summary(&sheet), "ANSI B portrait · Grayscale");
    }
}
