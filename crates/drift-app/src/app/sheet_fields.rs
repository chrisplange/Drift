//! Typing a sheet's fields where they are on it: a click on the title block, the revision
//! table or a view's title types there. What is clicked is what changes: a title or company
//! the project gives changes for every sheet, unless the sheet has its own.

use drift_core::{DVec2, IssueId, PlacedView, Revision, Sheet, SheetAnnotation, SheetId};
use drift_draft::sheet::{FieldSpot, SheetField, field_spots};

use crate::*;

/// What a field's text is kept in, as it was when the typing began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Sheet,
    Project,
    /// A title that is the sheet's name.
    SheetName,
    /// A revision of the drawing's list, on every sheet that has it.
    Issue(IssueId),
    /// A view's title that has a text of its own on this sheet, in place of the view's name.
    Caption,
}

/// A sheet's field being typed.
pub(crate) struct FieldEdit {
    sheet: SheetId,
    pub(crate) field: SheetField,
    kept: Kept,
    pub(crate) text: String,
    /// The text as it was.
    was: String,
    /// The first frame: the field takes the keyboard.
    starting: bool,
    /// The next change joins the last undo step (this visit's typing).
    merge: bool,
    /// Typing made the sheet's first revision.
    made_revision: bool,
}

/// Fields put in place when the typing ends, not letter by letter.
fn waits(field: SheetField) -> bool {
    matches!(
        field,
        SheetField::Scale
            | SheetField::Paper
            | SheetField::ViewScale(_)
            | SheetField::ViewNumber(_)
    )
}

/// Why a view can't have the number `typed`, as the status line says it.
pub(crate) fn view_number_refusal(why: drift_core::ViewNumberError, typed: &str) -> String {
    use drift_core::ViewNumberError as E;
    match why {
        E::Blank => "A view needs a number".to_owned(),
        E::Long => format!(
            "A view's number is at most {} characters",
            drift_core::sheets::VIEW_NUMBER_LENGTH
        ),
        E::Taken => format!("Another view on this sheet is number {}", typed.trim()),
    }
}

/// The text field open on the sheet, by its egui id.
pub(crate) fn field_id() -> egui::Id {
    egui::Id::new("sheet_field_edit")
}

/// What a click on a field says it is, for its tip.
fn name(field: SheetField) -> &'static str {
    match field {
        SheetField::Title => "Title",
        SheetField::SheetName => "Sheet name",
        SheetField::Company => "Company",
        SheetField::Number => "Drawing number",
        SheetField::Author => "Drawn by",
        SheetField::Checked => "Checked by",
        SheetField::Date => "Date",
        SheetField::Material => "Material",
        SheetField::Status => "Status",
        SheetField::Client => "Client",
        SheetField::ProjectNumber => "Project number",
        SheetField::Address => "Address",
        SheetField::Rev => "Revision",
        SheetField::Scale => "Scale",
        SheetField::Paper => "Paper size",
        SheetField::Revision(_, 0) => "Revision",
        SheetField::Revision(_, 1) => "Description",
        SheetField::Revision(_, 2) => "Date",
        SheetField::Revision(..) => "By",
        SheetField::ViewName(_) => "View name",
        SheetField::ViewScale(_) => "View scale",
        SheetField::ViewNumber(_) => "View number",
        SheetField::TableTitle(_) => "Table title",
        SheetField::TableHeading(..) => "Table heading",
        SheetField::TableCell(..) => "Table cell",
        SheetField::LegendText(..) => "Legend text",
    }
}

impl DriftApp {
    /// The fields of `sheet` as it shows.
    fn sheet_field_spots(&self, sheet: &Sheet, views: &[PlacedView]) -> Vec<FieldSpot> {
        let doc = &self.drawing.editor.doc;
        let logo = Some(doc.logo())
            .filter(|svg| !svg.is_empty())
            .and_then(|svg| drift_draft::logo::parse(svg).ok());
        // (With the rows its clouds give it: a revision's field is one of those shown.)
        let sheet = &doc.with_shown_revisions(sheet);
        field_spots(sheet, doc.project(), views, self.imperial(), logo.as_ref())
    }

    /// The field under `pos`: the topmost, and no view's title under another view.
    fn sheet_field_at(
        &self,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
        pos: egui::Pos2,
    ) -> Option<FieldSpot> {
        let at = self.paper_map(rect).to_world(pos);
        let spot = self
            .sheet_field_spots(sheet, views)
            .into_iter()
            .rev()
            .find(|s| at.cmpge(s.area.min).all() && at.cmple(s.area.max).all())?;
        let grip = self.view_grip_at(rect, sheet, views, pos, false);
        let taken = match spot.field {
            SheetField::ViewName(i) | SheetField::ViewScale(i) | SheetField::ViewNumber(i) => {
                crate::app::title_ui::gives_way(views, i, grip)
            }
            _ => matches!(grip, Some((_, crate::app::sheets_ui::ViewGrip::Resize(..)))),
        };
        (!taken).then_some(spot)
    }

    /// Where a field's text is kept.
    fn field_kept(&self, sheet: &Sheet, field: SheetField) -> Kept {
        let project = self.drawing.editor.doc.project();
        let blank = |s: &str| s.trim().is_empty();
        match field {
            SheetField::Title if !blank(&sheet.fields.title) => Kept::Sheet,
            SheetField::Title if !blank(&project.name) => Kept::Project,
            SheetField::Title => Kept::SheetName,
            SheetField::Company if blank(&sheet.fields.company) && !blank(&project.company) => {
                Kept::Project
            }
            SheetField::Client | SheetField::ProjectNumber | SheetField::Address => Kept::Project,
            SheetField::Rev | SheetField::Revision(..) => {
                let rows = self.drawing.editor.doc.revision_rows(sheet);
                let row = match field {
                    SheetField::Revision(k, _) => rows.get(k),
                    _ => rows.last(),
                };
                let issue = row.and_then(|(_, r)| r.issue);
                issue.map_or(Kept::Sheet, Kept::Issue)
            }
            SheetField::ViewName(i) => {
                // (Counted among the views that are placed: one that is missing isn't.)
                let doc = &self.drawing.editor.doc;
                let port = sheet
                    .viewports
                    .iter()
                    .filter(|p| doc.view(p.view).is_some())
                    .nth(i);
                match port {
                    Some(p) if !blank(&p.caption.text) => Kept::Caption,
                    _ => Kept::Sheet,
                }
            }
            _ => Kept::Sheet,
        }
    }

    /// Whether a field is an issued revision's, which isn't typed in.
    fn field_locked(&self, sheet: &Sheet, field: SheetField) -> bool {
        match self.field_kept(sheet, field) {
            Kept::Issue(id) => {
                let issue = self.drawing.editor.doc.issue(id);
                issue.is_some_and(|i| i.issued)
            }
            _ => false,
        }
    }

    fn field_text(
        &self,
        sheet: &Sheet,
        views: &[PlacedView],
        field: SheetField,
        kept: Kept,
    ) -> String {
        let p = self.drawing.editor.doc.project();
        let f = &sheet.fields;
        let scale = |v: Option<&PlacedView>| {
            v.map_or_else(String::new, |v| {
                drift_core::sheets::scale_label(v.scale, self.imperial())
            })
        };
        match field {
            SheetField::Title => match kept {
                Kept::Sheet | Kept::Issue(_) | Kept::Caption => f.title.clone(),
                Kept::Project => p.name.clone(),
                Kept::SheetName => sheet.name.clone(),
            },
            SheetField::SheetName => sheet.name.clone(),
            SheetField::Company if kept == Kept::Project => p.company.clone(),
            SheetField::Company => f.company.clone(),
            SheetField::Number => f.number.clone(),
            SheetField::Author => f.author.clone(),
            SheetField::Checked => f.checked.clone(),
            SheetField::Date => f.date.clone(),
            SheetField::Material => f.material.clone(),
            SheetField::Status => f.status.clone(),
            SheetField::Client => p.client.clone(),
            SheetField::ProjectNumber => p.number.clone(),
            SheetField::Address => p.address.clone(),
            SheetField::Rev => {
                let sheet = self.drawing.editor.doc.with_shown_revisions(sheet);
                sheet.revision().unwrap_or_default().to_owned()
            }
            SheetField::Scale => scale(views.first()),
            SheetField::Paper => sheet.paper.label(),
            SheetField::Revision(k, i) => {
                let sheet = self.drawing.editor.doc.with_shown_revisions(sheet);
                sheet.revisions.get(k).map_or_else(String::new, |r| {
                    [&r.rev, &r.description, &r.date, &r.by][i.min(3)].clone()
                })
            }
            SheetField::ViewName(i) => views.get(i).map_or_else(String::new, |v| match kept {
                Kept::Caption => v.caption.text.clone(),
                _ => v.name.clone(),
            }),
            SheetField::ViewScale(i) => scale(views.get(i)),
            SheetField::ViewNumber(i) => {
                views.get(i).map_or_else(String::new, |v| v.number.clone())
            }
            SheetField::LegendText(id, row) => {
                let doc = &self.drawing.editor.doc;
                let on = self
                    .current_sheet()
                    .and_then(|s| self.legend_row(s, id, row));
                on.map_or_else(String::new, |r| {
                    crate::sheet_tables::legend_says(doc, &r).to_owned()
                })
            }
            // (A heading as the table keeps it: the default given back would refill the box
            // as soon as it is emptied.)
            SheetField::TableTitle(_)
            | SheetField::TableHeading(..)
            | SheetField::TableCell(..) => {
                let text = crate::sheet_tables::part_of(field).and_then(|(id, part)| {
                    match sheet.annotations.get(&id)? {
                        SheetAnnotation::Table(t) => part.of(t).cloned(),
                        _ => None,
                    }
                });
                text.unwrap_or_default()
            }
        }
    }

    /// Put the text typed so far where it is kept.
    fn put_field(&mut self, edit: &mut FieldEdit) -> Result<(), String> {
        if let SheetField::LegendText(id, row) = edit.field {
            self.put_legend_text(edit, id, row);
            return Ok(());
        }
        let doc = &self.drawing.editor.doc;
        let Some(mut sheet) = doc.sheet(edit.sheet).cloned() else {
            return Ok(());
        };
        let mut project = doc.project().clone();
        // The drawing's revision it is, if it is one's.
        let mut issue = match edit.kept {
            Kept::Issue(id) => doc.issue(id).map(|i| (id, i.clone())),
            _ => None,
        };
        let mut views = doc.placed_views(&sheet);
        let text = edit.text.clone();
        let rescale = |views: &mut [PlacedView], only: Option<usize>| -> Result<(), String> {
            let n = drift_core::sheets::parse_scale(&text).map_err(|e| e.to_string())?;
            for (i, v) in views.iter_mut().enumerate() {
                if only.is_none_or(|o| o == i) && v.scale != n {
                    // The crop in the model stays: the frame on the paper grows or shrinks.
                    v.frame.size = v.frame.size * v.scale / n;
                    v.scale = n;
                }
            }
            Ok(())
        };
        let f = &mut sheet.fields;
        match edit.field {
            SheetField::Title => match edit.kept {
                Kept::Sheet | Kept::Issue(_) | Kept::Caption => f.title = text,
                Kept::Project => project.name = text,
                Kept::SheetName => sheet.name = text,
            },
            SheetField::SheetName => sheet.name = text,
            SheetField::Company if edit.kept == Kept::Project => project.company = text,
            SheetField::Company => f.company = text,
            SheetField::Number => f.number = text,
            SheetField::Author => f.author = text,
            SheetField::Checked => f.checked = text,
            SheetField::Date => f.date = text,
            SheetField::Material => f.material = text,
            SheetField::Status => f.status = text,
            SheetField::Client => project.client = text,
            SheetField::ProjectNumber => project.number = text,
            SheetField::Address => project.address = text,
            SheetField::Rev | SheetField::Revision(..) if issue.is_some() => {
                let cell = match edit.field {
                    SheetField::Revision(_, i) => i,
                    _ => 0,
                };
                if let Some((_, r)) = &mut issue {
                    *[&mut r.rev, &mut r.description, &mut r.date, &mut r.by][cell.min(3)] = text;
                }
            }
            SheetField::Rev => match sheet.revisions.last_mut() {
                // Emptied again, the revision the typing made goes.
                Some(_) if edit.made_revision && text.trim().is_empty() => {
                    sheet.revisions.pop();
                    edit.made_revision = false;
                }
                Some(r) => r.rev = text,
                None if text.trim().is_empty() => {}
                None => {
                    edit.made_revision = true;
                    sheet.revisions.push(Revision {
                        rev: text,
                        date: crate::app::sheets_ui::today(),
                        description: "First issue".into(),
                        by: sheet.fields.author.clone(),
                        issue: None,
                    });
                }
            },
            SheetField::Revision(k, i) => {
                // (Which of its own rows the one shown there is.)
                let own = self.drawing.editor.doc.revision_rows(&sheet);
                let own = own.get(k).and_then(|(own, _)| *own);
                if let Some(r) = own.and_then(|k| sheet.revisions.get_mut(k)) {
                    *[&mut r.rev, &mut r.description, &mut r.date, &mut r.by][i.min(3)] = text;
                }
            }
            SheetField::ViewName(i) => {
                // (A title that had a text of its own when the typing began keeps the view's
                // name as it is, though it is emptied on the way.)
                if let Some(v) = views.get_mut(i) {
                    match edit.kept {
                        Kept::Caption => v.caption.text = text,
                        _ => v.name = text,
                    }
                }
            }
            SheetField::Scale => rescale(&mut views, None)?,
            SheetField::ViewScale(i) => rescale(&mut views, Some(i))?,
            SheetField::ViewNumber(i) => {
                let number = sheet
                    .checked_view_number(i, &text)
                    .map_err(|e| view_number_refusal(e, &text))?;
                if let Some(v) = views.get_mut(i) {
                    v.number = number;
                }
            }
            SheetField::Paper => {
                let typed = text.trim();
                match drift_core::PaperSize::STANDARD
                    .into_iter()
                    .find(|p| p.label().eq_ignore_ascii_case(typed))
                {
                    Some(p) => sheet.paper = p,
                    None if typed == sheet.paper.label() => {}
                    None => return Err(format!("{typed} isn't a paper size")),
                }
            }
            SheetField::TableTitle(_)
            | SheetField::TableHeading(..)
            | SheetField::TableCell(..)
            | SheetField::LegendText(..) => {
                if let Some((id, part)) = crate::sheet_tables::part_of(edit.field)
                    && let Some(SheetAnnotation::Table(t)) = sheet.annotations.get_mut(&id)
                {
                    part.put(t, &text);
                    // (Cut to what a table holds: typing goes on from there.)
                    if let Some(kept) = part.of(t) {
                        edit.text.clone_from(kept);
                    }
                }
            }
        }
        let doc = &mut self.drawing.editor.doc;
        let before = doc.placed_views(&sheet);
        let changed: Vec<usize> = (0..views.len())
            .filter(|i| before.get(*i) != views.get(*i))
            .collect();
        let same_issue = issue
            .as_ref()
            .is_none_or(|(id, i)| doc.issue(*id) == Some(i));
        if doc.sheet(edit.sheet) == Some(&sheet)
            && *doc.project() == project
            && changed.is_empty()
            && same_issue
        {
            return Ok(());
        }
        let label = if project != *doc.project() {
            "Edit project text"
        } else {
            match edit.field {
                SheetField::Scale | SheetField::ViewScale(_) => "View scale",
                SheetField::Paper => "Edit sheet",
                _ if issue.is_some() => "Edit revision",
                SheetField::ViewName(_) => "Rename view",
                SheetField::ViewNumber(_) => "View number",
                f if crate::sheet_tables::part_of(f).is_some() => "Edit table text",
                _ => "Edit sheet text",
            }
        };
        doc.begin();
        doc.set_sheet(edit.sheet, sheet);
        doc.set_project(project);
        if let Some((id, i)) = issue {
            doc.set_issue(id, i);
        }
        for i in changed {
            doc.set_placed_view(edit.sheet, i, &views[i]);
        }
        let tx = doc.commit(label);
        // Typing is one undo step per visit to a field.
        if edit.merge && self.drawing.editor.history.undo_label() == Some(label) {
            self.drawing.editor.history.merge_into_last(tx);
        } else {
            self.drawing.editor.history.push(tx);
        }
        edit.merge = true;
        self.drawing.editor.sync();
        Ok(())
    }

    /// What legend `id` says in a row, typed so far: the drawing's, so every legend says it.
    fn put_legend_text(
        &mut self,
        edit: &mut FieldEdit,
        id: drift_core::SheetAnnotationId,
        row: usize,
    ) {
        let Some(row) = self.legend_row(edit.sheet, id, row) else {
            return;
        };
        let doc = &mut self.drawing.editor.doc;
        let words = crate::app::sheet_table_ui::kept_words(&row, &edit.text);
        let label = "Edit legend text";
        let had = doc.legend_words(&row).unwrap_or_default() == words;
        // (One that isn't changed gives the rest of what the row is of nothing.)
        if had {
            return;
        }
        doc.begin();
        doc.set_legend_words(&row.keys, &words);
        if let Some(kept) = doc.legend_words(&row).filter(|_| !words.is_empty()) {
            // (Cut to what a table holds: typing goes on from there.)
            edit.text = kept.to_owned();
        }
        let tx = doc.commit(label);
        if edit.merge && self.drawing.editor.history.undo_label() == Some(label) {
            self.drawing.editor.history.merge_into_last(tx);
        } else {
            self.drawing.editor.history.push(tx);
        }
        edit.merge = true;
        self.drawing.editor.sync();
    }

    /// Stop typing the field, keeping its text (`keep`; a scale or size typed half-way goes
    /// back otherwise).
    fn finish_field(&mut self, mut edit: FieldEdit, keep: bool, now: f64) {
        if keep
            && waits(edit.field)
            && edit.text != edit.was
            && let Err(e) = self.put_field(&mut edit)
        {
            self.set_status(e, true, now);
        }
    }

    /// Where the fields Tab goes round are while `field` is typed: a table's own words, or
    /// the sheet's fields.
    fn spots_with(&self, sheet: &Sheet, views: &[PlacedView], field: SheetField) -> Vec<FieldSpot> {
        let table = match field {
            SheetField::LegendText(id, _) => Some(id),
            _ => crate::sheet_tables::part_of(field).map(|(id, _)| id),
        };
        let Some(id) = table else {
            return self.sheet_field_spots(sheet, views);
        };
        let Some(SheetAnnotation::Table(t)) = sheet.annotations.get(&id) else {
            return Vec::new();
        };
        let mut t = t.clone();
        // (A title being typed is still there while it is empty.)
        if matches!(field, SheetField::TableTitle(_)) && t.title.trim().is_empty() {
            t.title = "-".into();
        }
        let on = crate::sheet_notes::SheetFields::of(&self.drawing.editor.doc, sheet)
            .with_facts(self.drawing.view.facts.clone());
        crate::sheet_tables::spots(&on, id, &t)
    }

    pub(crate) fn start_field(
        &mut self,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
        field: SheetField,
    ) {
        let kept = self.field_kept(sheet, field);
        let text = self.field_text(sheet, views, field, kept);
        self.drawing.view.field_edit = Some(FieldEdit {
            sheet: id,
            field,
            kept,
            was: text.clone(),
            text,
            starting: true,
            merge: false,
            made_revision: false,
        });
    }

    /// A click on a field starts typing it. True when the pointer is a field's this frame.
    pub(crate) fn sheet_field_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> bool {
        self.drawing.view.field_hover = None;
        let mods = ui.input(|i| i.modifiers);
        if self.drawing.view.view_drag.is_some()
            || self.drawing.view.title_drag.is_some()
            || self.drawing.view.view_box.is_some()
            || response.dragged()
            || response.secondary_clicked()
            || mods.any()
        {
            return false;
        }
        let Some(pos) = response.hover_pos() else {
            return false;
        };
        let Some(spot) = self.sheet_field_at(rect, sheet, views, pos) else {
            return false;
        };
        self.drawing.view.field_hover = Some(spot);
        // (An issued revision only says so: a click there is the paper's.)
        if self.field_locked(sheet, spot.field) {
            return false;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        if response.clicked_by(PointerButton::Primary) {
            self.start_field(id, sheet, views, spot.field);
        }
        // (A drag from here still boxes views.)
        !response.drag_started()
    }

    /// The field under the pointer, outlined, and the one being typed.
    pub(crate) fn sheet_field_editor(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
    ) {
        let ctx = ui.ctx().clone();
        let accent = theme::accent(ui.visuals().dark_mode);
        let map = self.paper_map(rect);
        let on_screen = |b: drift_core::Bounds| {
            egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max))
        };
        let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() else {
            return;
        };
        let typing = self.drawing.view.field_edit.as_ref().map(|e| e.field);
        if let Some(spot) = self.drawing.view.field_hover
            && typing != Some(spot.field)
        {
            let locked = self.field_locked(&sheet, spot.field);
            if !locked {
                let r = on_screen(spot.area);
                let painter = ui.painter_at(rect);
                painter.rect_filled(r, 2.0, accent.gamma_multiply(0.08));
                painter.rect_stroke(
                    r,
                    2.0,
                    egui::Stroke::new(1.0, accent.gamma_multiply(0.8)),
                    egui::StrokeKind::Inside,
                );
            }
            let tip = match self.field_kept(&sheet, spot.field) {
                Kept::Project => format!("{} · shared by every sheet", name(spot.field)),
                Kept::Issue(_) if locked => format!("{} · issued", name(spot.field)),
                Kept::Issue(_) => {
                    format!("{} · from the drawing's revisions", name(spot.field))
                }
                _ => name(spot.field).to_owned(),
            };
            response.clone().on_hover_text_at_pointer(tip);
        }
        let Some(mut edit) = self.drawing.view.field_edit.take() else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let views = self.drawing.editor.doc.placed_views(&sheet);
        let spots = self.spots_with(&sheet, &views, edit.field);
        let spot = spots.iter().find(|s| s.field == edit.field).copied();
        let Some(spot) = spot.filter(|_| edit.sheet == id) else {
            self.finish_field(edit, true, now);
            return;
        };
        // A revision's row that an undo made another's, or one that is issued by now: the typing
        // ends, and changes nothing.
        if matches!(edit.field, SheetField::Rev | SheetField::Revision(..))
            && !edit.starting
            && (self.field_kept(&sheet, edit.field) != edit.kept
                || self.field_locked(&sheet, edit.field))
        {
            return;
        }
        // Undone or changed elsewhere while typing: shown as it is.
        if !waits(edit.field) && !edit.starting {
            let text = self.field_text(&sheet, &views, edit.field, edit.kept);
            // (A legend's row reads its name again as soon as it is emptied: not the box.)
            let same = match edit.field {
                SheetField::LegendText(id, row) => {
                    let kept = |t: &str| {
                        let row = self.legend_row(edit.sheet, id, row)?;
                        Some(crate::app::sheet_table_ui::kept_words(&row, t))
                    };
                    kept(&text) == kept(&edit.text)
                }
                _ => text == edit.text,
            };
            if !same {
                edit.text = text;
                edit.merge = false;
            }
        }
        // Set as it prints, as far as that can be read.
        let zoom = self.drawing.view.preview.zoom;
        let cap = self
            .drawing
            .preview_cache
            .as_ref()
            .and_then(|(_, _, d)| d.font.as_ref())
            .map_or(0.72, |f| f.face(spot.bold).cap_ratio());
        let size = ((spot.height / cap) as f32 * zoom).clamp(12.0, 160.0);
        let font = crate::fonts::drafting_font(size, spot.bold);
        let middle = map.to_screen(spot.at + DVec2::new(0.0, spot.height * 0.5));
        let area = on_screen(spot.area);
        let row = ctx.fonts_mut(|f| f.row_height(&font));
        let width = (area.right() - middle.x).max(if waits(edit.field) { 110.0 } else { 90.0 });
        let box_rect = egui::Rect::from_min_size(
            egui::pos2(middle.x, middle.y - row * 0.5),
            egui::vec2(width, row),
        );
        // Inside the canvas, at its right edge too.
        let over = (box_rect.right() + 4.0 - rect.right()).max(0.0);
        let box_rect = box_rect.translate(egui::vec2(-over, 0.0));
        let field = field_id();
        let focused = ctx.memory(|m| m.has_focus(field));
        // (Taken before the field: it would give the keyboard up on either.)
        let (enter, esc, tab, back) = if focused {
            ctx.input_mut(|i| {
                let back = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab);
                (
                    i.key_pressed(egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                    back,
                )
            })
        } else {
            Default::default()
        };
        let on = self.paper_is_dark(&ctx);
        let [ink, white] =
            [0, 0xff].map(|v| crate::sheet_paper::shown(drift_core::Rgb([v; 3]), on));
        let shown = egui::Area::new(egui::Id::new("sheet_field"))
            .fixed_pos(box_rect.min)
            .constrain(false)
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                ui.set_clip_rect(rect);
                ui.painter().rect_filled(box_rect.expand(3.0), 2.0, white);
                ui.painter().rect_stroke(
                    box_rect.expand(3.0),
                    2.0,
                    egui::Stroke::new(1.5, accent),
                    egui::StrokeKind::Inside,
                );
                ui.visuals_mut().override_text_color = Some(ink);
                ui.visuals_mut().text_cursor.stroke.color = ink;
                ui.visuals_mut().selection.bg_fill = accent.gamma_multiply(0.35);
                ui.visuals_mut().selection.stroke.color = ink;
                ui.put(
                    box_rect,
                    egui::TextEdit::singleline(&mut edit.text)
                        .id(field)
                        .font(font)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .desired_width(width)
                        .lock_focus(true),
                )
            });
        let typed = shown.inner;
        typed.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, name(edit.field))
        });
        let mut chosen = None;
        let mut over_list = false;
        let choices = self.field_choices(edit.field);
        if !choices.is_empty() {
            let below = egui::pos2(box_rect.left() - 3.0, box_rect.bottom() + 6.0);
            let up = rect.bottom() - below.y < 220.0;
            let (pos, pivot) = if up {
                (
                    egui::pos2(below.x, box_rect.top() - 6.0),
                    egui::Align2::LEFT_BOTTOM,
                )
            } else {
                (below, egui::Align2::LEFT_TOP)
            };
            let list = egui::Area::new(egui::Id::new("sheet_field_choices"))
                .fixed_pos(pos)
                .pivot(pivot)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(150.0);
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for c in choices {
                                    if ui.selectable_label(edit.text == c, c.as_str()).clicked() {
                                        chosen = Some(c);
                                    }
                                }
                            });
                    });
                });
            over_list = ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| list.response.rect.contains(p));
        }
        // Esc and Tab are the typing's, not the interface's.
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                field,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
        if edit.starting {
            typed.request_focus();
            let mut state = egui::TextEdit::load_state(&ctx, field).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(edit.text.chars().count()),
                )));
            state.store(&ctx, field);
            edit.starting = false;
            self.drawing.view.field_edit = Some(edit);
            ctx.request_repaint();
            return;
        }
        if let Some(c) = chosen {
            edit.text = c;
            if !waits(edit.field) {
                let _ = self.put_field(&mut edit);
            }
            typed.surrender_focus();
            self.finish_field(edit, true, now);
            return;
        }
        if typed.changed() && !waits(edit.field) {
            let _ = self.put_field(&mut edit);
            ctx.request_repaint();
        }
        if esc {
            typed.surrender_focus();
            // Back as it was.
            if !waits(edit.field) && edit.text != edit.was {
                edit.text = edit.was.clone();
                let _ = self.put_field(&mut edit);
            }
            return;
        }
        if tab || back {
            // To the next field on the sheet, round again at the end.
            // (Past an issued revision, which isn't typed in.)
            let order: Vec<SheetField> = spots
                .iter()
                .map(|s| s.field)
                .filter(|f| *f == edit.field || !self.field_locked(&sheet, *f))
                .collect();
            let at = order.iter().position(|f| *f == edit.field).unwrap_or(0);
            let n = order.len();
            let next = order[if tab { at + 1 } else { at + n - 1 } % n];
            self.finish_field(edit, true, now);
            if let Some(sheet) = self.drawing.editor.doc.sheet(id).cloned() {
                let views = self.drawing.editor.doc.placed_views(&sheet);
                self.start_field(id, &sheet, &views, next);
            }
            ctx.request_repaint();
            return;
        }
        if enter {
            typed.surrender_focus();
            self.finish_field(edit, true, now);
            return;
        }
        if !typed.has_focus() {
            if over_list {
                // A press in the list took the keyboard: the pick comes with the release.
                typed.request_focus();
            } else {
                self.finish_field(edit, true, now);
                return;
            }
        }
        self.drawing.view.field_edit = Some(edit);
    }

    /// The common values offered for a field.
    fn field_choices(&self, field: SheetField) -> Vec<String> {
        match field {
            SheetField::Status => drift_core::sheets::STATUSES.map(str::to_owned).to_vec(),
            SheetField::Date | SheetField::Revision(_, 2) => vec![crate::app::sheets_ui::today()],
            SheetField::Paper => drift_core::PaperSize::STANDARD.map(|p| p.label()).to_vec(),
            SheetField::Scale | SheetField::ViewScale(_) => {
                let imperial = self.imperial();
                drift_core::sheets::scale_list(imperial)
                    .into_iter()
                    .flat_map(|g| g.scales)
                    .map(|n| drift_core::sheets::scale_label(n, imperial))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}
