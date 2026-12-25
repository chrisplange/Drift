//! Tables on a sheet in the app: the Inspector's rows, dragging a column's edge, the
//! right-click menu's rows and columns, and the rail's Table button.

use drift_core::{
    DVec2, OpeningsShown, PaperTable, SheetAnnotation, SheetAnnotationId, SheetId, Shows,
    TableSource,
};
use drift_edit::find_text::TableText;
use eframe::egui;

use crate::app::drafting_ui::differ;
use crate::app::sheet_draw::PaperTool;
use crate::icons::Glyph;
use crate::sheet_notes::SheetFields;
use crate::sheet_tables::{self, TablePart};
use crate::*;

/// How near the pointer (screen points) a column's edge is taken hold of.
const EDGE_REACH: f32 = 4.0;
/// How wide a column added in a typed table is (paper mm).
const NEW_COLUMN: f64 = 40.0;

/// A column's edge being dragged.
#[derive(Clone, Debug)]
pub(crate) struct TableEdgeDrag {
    pub sheet: SheetId,
    pub id: SheetAnnotationId,
    column: usize,
    was: PaperTable,
}

/// The Inspector's rows for one table. `area` is the sheet's drawing area.
pub(crate) fn table_rows(
    ui: &mut egui::Ui,
    on: &SheetFields,
    t: &mut PaperTable,
    area: Option<drift_core::Bounds>,
    imperial: bool,
) {
    let doc = on.doc();
    theme::row(ui, "Source", |ui| {
        egui::ComboBox::from_id_salt("table-source")
            .icon(crate::theme::combo_icon)
            .selected_text(t.source.label())
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for s in TableSource::DRAWN {
                    if ui.selectable_label(t.source == s, s.label()).clicked() && t.source != s {
                        t.set_source(s);
                    }
                }
            })
            .response
            .on_hover_text("What fills it: another source starts its columns and rows afresh");
    });
    theme::row(ui, "Title", |ui| {
        let mut title = t.title.clone();
        let field = egui::TextEdit::singleline(&mut title).desired_width(ui.available_width());
        if crate::theme::field(ui, field).changed() {
            t.set_title(&title);
        }
    });
    if t.source == TableSource::Openings {
        theme::row(ui, "Shows", |ui| {
            egui::ComboBox::from_id_salt("table-openings")
                .icon(crate::theme::combo_icon)
                .selected_text(t.openings.label())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for s in OpeningsShown::ALL {
                        if ui.selectable_label(t.openings == s, s.label()).clicked() {
                            t.show_openings(s);
                        }
                    }
                });
        });
        theme::checkbox(ui, &mut t.each, "A row for each")
            .on_hover_text("One row for every opening, rather than one for all of a type and size");
    }
    if t.source == TableSource::Keynotes {
        theme::row(ui, "Shows", |ui| {
            egui::ComboBox::from_id_salt("table-keynotes")
                .icon(crate::theme::combo_icon)
                .selected_text(t.shows.label())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for s in Shows::ALL {
                        ui.selectable_value(&mut t.shows, s, s.label());
                    }
                })
                .response
                .on_hover_text(
                    "The keynotes this sheet's notes use, those of every sheet in the index, or \
                     all there are",
                );
        });
        if doc.row_count_on(t, &on.table_on(&|_| None)) == 0 {
            let said = match t.shows {
                Shows::Sheet => "Nothing to list: no keynote on this sheet",
                Shows::Sheets => "Nothing to list: no keynote on any sheet",
                Shows::All => "Nothing to list: the drawing has no keynotes",
            };
            ui.label(egui::RichText::new(said).small().weak());
        }
    }
    header_and_height(ui, doc, &mut [&mut *t]);
    if let Some(area) = area {
        let tip = "Its top left corner, from the lower left corner of the sheet's drawing area";
        for (label, k) in [("X", 0), ("Y", 1)] {
            theme::row(ui, label, |ui| {
                let w = ui.available_width();
                let (at, from) = (&mut t.at[k], area.min[k]);
                crate::app::sheets_ui::paper_place(ui, w, at, from, imperial, tip);
            });
        }
        let b = sheet_tables::boxes(on, t).outer;
        if b.min.cmplt(area.min - 1e-6).any() || b.max.cmpgt(area.max + 1e-6).any() {
            ui.label(
                egui::RichText::new("Runs off the sheet")
                    .color(crate::theme::error_color(ui.visuals().dark_mode))
                    .small(),
            );
        }
    }
    theme::section(ui, "Columns");
    columns(ui, t, imperial, &doc.project().custom);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let tip = if t.source.is_live() {
            "A row typed by hand, after the drawing's: a consultant's sheet, say"
        } else {
            "An empty row at the foot"
        };
        if ui.button("Add row").on_hover_text(tip).clicked() {
            t.insert_row(usize::MAX);
        }
        if !t.source.is_live() && ui.button("Add column").clicked() {
            t.insert_column(usize::MAX, "", NEW_COLUMN);
        }
    });
    ui.label(
        egui::RichText::new(
            "On the sheet: double-click a cell, a heading or the title to type in it (Tab goes \
             to the next), drag a column's edge, or right-click for rows.",
        )
        .small()
        .weak(),
    );
}

/// The rows tables picked together share: whether their headings are drawn, and how high
/// their text is.
pub(crate) fn header_and_height(
    ui: &mut egui::Ui,
    doc: &drift_core::Document,
    tables: &mut [&mut PaperTable],
) {
    let Some(first) = tables.first() else {
        return;
    };
    let mixed = differ(tables.iter().map(|t| t.header));
    let mut header = first.header && !mixed;
    let mut height = sheet_tables::text_height(doc, first);
    let heights = differ(tables.iter().map(|t| sheet_tables::text_height(doc, t)));
    let any_own = tables.iter().any(|t| t.text_height.is_some());
    let tick = theme::Checkbox::new(&mut header, "Header").indeterminate(mixed);
    if ui
        .add(tick)
        .on_hover_text("Its columns' headings")
        .changed()
    {
        for t in tables.iter_mut() {
            t.header = header;
        }
    }
    let unit = doc.units().text_size_unit();
    let reset = crate::app::drafting_ui::style_row(ui, "Text height", any_own, |ui| {
        let w = crate::app::drafting_ui::style_menu_width(ui, any_own);
        if theme::text_size(ui, w, &mut height, unit, 0.5..=100.0, heights).changed() {
            for t in tables.iter_mut() {
                t.text_height = Some(height);
            }
        }
    });
    if reset {
        for t in tables.iter_mut() {
            t.text_height = None;
        }
    }
}

/// A table's columns: those its source offers, each ticked while it is there, or a typed
/// table's own; with their headings, widths and order.
fn columns(
    ui: &mut egui::Ui,
    t: &mut PaperTable,
    imperial: bool,
    custom: &[drift_core::CustomField],
) {
    let live = t.source.is_live();
    let mut remove = None;
    // The one held by its grip, whether it is let go of now, and where each row is.
    let mut held: Option<(usize, bool)> = None;
    let mut rows: Vec<egui::Rect> = Vec::new();
    let n = t.columns.len();
    for c in 0..n {
        ui.push_id(("table-column", c), |ui| {
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if n > 1 {
                    let name = match t.heading(c).trim() {
                        "" => format!("column {}", c + 1),
                        name => name.to_owned(),
                    };
                    let grip = theme::drag_grip(ui, false, &format!("Drag {name} to reorder"))
                        .on_hover_text("Drag to another place: up is further left");
                    if grip.dragged() || grip.drag_stopped() {
                        held = Some((c, grip.drag_stopped()));
                    }
                }
                if live {
                    let mut on = true;
                    let tick = theme::checkbox(ui, &mut on, "");
                    if tick.on_hover_text("Leave this column out").changed() {
                        remove = Some(c);
                    }
                }
                let own = t.columns.get(c).map_or("", |c| c.title.as_str());
                let mut title = own.to_owned();
                // (With none of its own, what it reads.)
                let offered = if own.is_empty() { t.heading(c) } else { "" }.to_owned();
                let offered = if live { offered } else { "Heading".into() };
                // (Beside it: its width, and a typed table's delete.)
                let beside = if live { 76.0 } else { 100.0 };
                let room = (ui.available_width() - beside).max(40.0);
                let field = egui::TextEdit::singleline(&mut title)
                    .hint_text(offered)
                    .desired_width(room);
                if theme::field(ui, field)
                    .on_hover_text("Its heading")
                    .changed()
                {
                    t.set_heading(c, &title);
                }
                let mut width = t.columns.get(c).map_or(0.0, |c| c.width);
                let tip = "How wide it is on the paper";
                if crate::app::sheets_ui::paper_place(ui, 62.0, &mut width, 0.0, imperial, tip) {
                    t.set_width(c, width);
                }
                if !live && theme::delete_button(ui, "×", "Delete this column").clicked() {
                    remove = Some(c);
                }
            });
            rows.push(row.response.rect);
        });
    }
    // A line shows where the one held would go; let go of (not with Esc), it goes there.
    let at = ui.ctx().pointer_latest_pos();
    let dropped = !ui.input(|i| i.key_pressed(egui::Key::Escape));
    if let Some((from, released)) = held
        && let Some(at) = at
        && dropped
    {
        let slot = rows.iter().filter(|r| r.center().y < at.y).count();
        let to = if slot > from { slot - 1 } else { slot };
        if released {
            t.move_column(from, to);
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let y = match (
                slot.checked_sub(1).and_then(|k| rows.get(k)),
                rows.get(slot),
            ) {
                (Some(a), Some(b)) => (a.bottom() + b.top()) / 2.0,
                (None, Some(b)) => b.top() - 1.0,
                (Some(a), None) => a.bottom() + 1.0,
                (None, None) => at.y,
            };
            if to != from {
                let accent = theme::accent(ui.visuals().dark_mode);
                let across = ui.max_rect().x_range();
                ui.painter()
                    .hline(across, y, egui::Stroke::new(2.0, accent));
            }
        }
    }
    if let Some(c) = remove {
        t.remove_column(c);
    }
    // The ones it hasn't got.
    for (key, heading, width) in t.source.columns() {
        if t.columns.iter().any(|c| c.key == *key) {
            continue;
        }
        let mut on = false;
        if theme::checkbox(ui, &mut on, *heading).changed() {
            t.insert_column(usize::MAX, key, *width);
        }
    }
    // (A sheet index can have the drawing's own fields too.)
    let index = t.source == TableSource::Sheets;
    for f in custom.iter().filter(|_| index) {
        let key = |c: &drift_core::TableColumn| {
            c.key.strip_prefix(drift_core::tables::FIELD_COLUMN) == Some(f.name.as_str())
        };
        if t.columns.iter().any(key) {
            continue;
        }
        let mut on = false;
        if theme::checkbox(ui, &mut on, f.name.as_str()).changed() {
            t.insert_field_column(&f.name);
        }
    }
}

impl DriftApp {
    /// The one table picked on the sheet shown, when it is all that is picked.
    pub(crate) fn picked_table(&self) -> Option<(SheetId, SheetAnnotationId, &PaperTable)> {
        if self.picked_sheet_annotations().len() != 1 {
            return None;
        }
        let (sheet, id) = self.picked_sheet_annotation()?;
        match self.drawing.editor.doc.sheet_annotation(sheet, id)? {
            SheetAnnotation::Table(t) => Some((sheet, id, t)),
            _ => None,
        }
    }

    /// Take the tool that puts a table of `source` on the sheet shown.
    pub(crate) fn start_table(&mut self, source: TableSource) {
        if let Some(id) = self
            .current_sheet()
            .filter(|_| self.drawing.view.sheet_preview)
        {
            self.start_paper_draw(id, PaperTool::Table(source));
        }
    }

    /// Change table `id` of `sheet` as one undo step.
    fn edit_table(
        &mut self,
        sheet: SheetId,
        id: SheetAnnotationId,
        label: &str,
        change: impl FnOnce(&mut PaperTable),
    ) {
        let ed = &mut self.drawing.editor;
        let Some(SheetAnnotation::Table(was)) = ed.doc.sheet_annotation(sheet, id) else {
            return;
        };
        let mut t = was.clone();
        change(&mut t);
        if t == *was {
            return;
        }
        ed.doc.begin();
        if ed
            .doc
            .set_sheet_annotation(sheet, id, SheetAnnotation::Table(t))
            .is_ok()
        {
            ed.commit(label);
        } else {
            ed.doc.rollback();
            ed.sync();
        }
    }

    /// A double-click on table `id` at `pos`: what is typed there is typed in; a cell the
    /// drawing fills says so.
    pub(crate) fn type_in_table(&mut self, sheet: SheetId, id: SheetAnnotationId, at: DVec2) {
        let doc = &self.drawing.editor.doc;
        let Some(s) = doc.sheet(sheet).cloned() else {
            return;
        };
        let Some(SheetAnnotation::Table(t)) = s.annotations.get(&id) else {
            return;
        };
        match sheet_tables::part_at(&SheetFields::at(doc, &s, sheet), t, at) {
            Some(TablePart::Typed(part)) => {
                let views = doc.placed_views(&s);
                self.start_field(sheet, &s, &views, sheet_tables::field_of(id, part));
            }
            Some(TablePart::Filled(_)) if t.source.is_live() => {
                self.status_next = Some("Filled from the drawing".into());
            }
            _ => {}
        }
    }

    /// Dragging the edge of a column of the picked table: its width, those to its right
    /// moving along. One undo step a drag. True while the pointer is on an edge or dragging
    /// one.
    pub(crate) fn table_edge_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        layouts: &[crate::sheet_notes::SheetLayout],
    ) -> bool {
        let map = self.paper_map(rect);
        if let Some(drag) = self.drawing.view.table_edge.clone() {
            if let Some(pos) = response.interact_pointer_pos() {
                let before: f64 = drag
                    .was
                    .columns
                    .iter()
                    .take(drag.column)
                    .map(|c| c.width)
                    .sum();
                let mut t = drag.was.clone();
                t.set_width(drag.column, map.to_world(pos).x - t.at.x - before);
                let doc = &mut self.drawing.editor.doc;
                let _ = doc.set_sheet_annotation(drag.sheet, drag.id, SheetAnnotation::Table(t));
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.table_edge = None;
                let doc = &self.drawing.editor.doc;
                let now = doc.sheet_annotation(drag.sheet, drag.id);
                if now == Some(&SheetAnnotation::Table(drag.was)) {
                    self.drawing.editor.doc.rollback();
                    self.drawing.editor.sync();
                } else {
                    self.drawing.editor.commit("Column width");
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            return true;
        }
        // (Anything else held by the pointer goes on over an edge.)
        let v = &self.drawing.view;
        if v.sheet_anno_drag.is_some()
            || v.view_box.is_some()
            || v.view_drag.is_some()
            || v.title_drag.is_some()
        {
            return false;
        }
        let stays = |s: SheetId, id| {
            let sheet = self.drawing.editor.doc.sheet(s);
            sheet.is_some_and(|s| self.annotation_stays(s, id))
        };
        let Some((sheet, id, t)) = self.picked_table().filter(|(s, id, _)| !stays(*s, *id)) else {
            return false;
        };
        let doc = &self.drawing.editor.doc;
        let Some(s) = doc.sheet(sheet) else {
            return false;
        };
        let boxes = sheet_tables::boxes(&SheetFields::at(doc, s, sheet), t);
        let ruled = egui::Rect::from_two_pos(
            map.to_screen(boxes.ruled.min),
            map.to_screen(boxes.ruled.max),
        );
        let near = |p: egui::Pos2| {
            let x = |e: &f64| map.to_screen(DVec2::new(*e, 0.0)).x;
            // (Not where something else is drawn over the table.)
            let its = Self::sheet_annotation_at(layouts, p).is_none_or(|top| top == id);
            (its && (ruled.top()..=ruled.bottom()).contains(&p.y))
                .then(|| {
                    let on = |e: &f64| (x(e) - p.x).abs() <= EDGE_REACH;
                    boxes.edges.iter().position(on)
                })
                .flatten()
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some(column) = near(from)
        {
            let was = t.clone();
            self.drawing.view.table_edge = Some(TableEdgeDrag {
                sheet,
                id,
                column,
                was,
            });
            self.drawing.editor.doc.begin();
            return true;
        }
        // (A drag begun off the edges is another's, though it is over one by now.)
        if response.dragged() || response.drag_started() || response.drag_stopped() {
            return false;
        }
        if response.hover_pos().and_then(near).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            // (A click there is the table's still.)
            return !(response.clicked() || response.secondary_clicked());
        }
        false
    }

    /// Give up a column's edge being dragged. Returns whether one was.
    pub(crate) fn cancel_table_edge(&mut self) -> bool {
        if self.drawing.view.table_edge.take().is_none() {
            return false;
        }
        self.drawing.editor.doc.rollback();
        self.drawing.editor.sync();
        true
    }

    /// Remember what of the picked table is under `pos`, for the menu a right-click opens.
    pub(crate) fn note_table_part(&mut self, rect: egui::Rect, pos: egui::Pos2) {
        let at = self.paper_map(rect).to_world(pos);
        let doc = &self.drawing.editor.doc;
        let part = self.picked_table().and_then(|(sheet, _, t)| {
            let on = SheetFields::at(doc, doc.sheet(sheet)?, sheet);
            sheet_tables::part_at(&on, t, at)
        });
        self.drawing.view.table_part = part;
    }

    /// The right-click menu's rows and columns for the picked table.
    pub(crate) fn table_menu(&mut self, ui: &mut egui::Ui) {
        let Some((sheet, id, t)) = self.picked_table() else {
            return;
        };
        let part = self.drawing.view.table_part;
        let typed = !t.source.is_live();
        let row = match part {
            Some(TablePart::Typed(TableText::Cell(r, _))) => Some(r),
            _ => None,
        };
        let column = match part {
            Some(
                TablePart::Typed(TableText::Cell(_, c) | TableText::Heading(c))
                | TablePart::Filled(c),
            ) => Some(c),
            _ => None,
        };
        let last = t.columns.len() < 2;
        type Change = Box<dyn FnOnce(&mut PaperTable)>;
        let mut act: Option<(&str, Change)> = None;
        if let Some(r) = row {
            if ui.button("Insert row above").clicked() {
                act = Some(("Insert row", Box::new(move |t| _ = t.insert_row(r))));
            }
            if ui.button("Insert row below").clicked() {
                act = Some(("Insert row", Box::new(move |t| _ = t.insert_row(r + 1))));
            }
            if ui.button("Delete row").clicked() {
                act = Some(("Delete row", Box::new(move |t| t.remove_row(r))));
            }
        } else if ui.button("Add row").clicked() {
            act = Some(("Insert row", Box::new(|t| _ = t.insert_row(usize::MAX))));
        }
        if let Some(c) = column.filter(|_| typed) {
            ui.separator();
            if ui.button("Insert column").clicked() {
                act = Some((
                    "Insert column",
                    Box::new(move |t| _ = t.insert_column(c, "", NEW_COLUMN)),
                ));
            }
            let delete = ui.add_enabled(!last, egui::Button::new("Delete column"));
            if delete.clicked() {
                act = Some(("Delete column", Box::new(move |t| _ = t.remove_column(c))));
            }
        }
        if let Some((label, change)) = act {
            ui.close();
            self.edit_table(sheet, id, label, change);
        }
    }

    /// The rail's Table button: a menu of the tables that can be put on the paper.
    pub(crate) fn table_button(&mut self, ui: &mut egui::Ui, names: bool, edge: f32) {
        use crate::app::rail;
        let on = matches!(self.paper_tool(), Some(PaperTool::Table(_)));
        let draw = |p: &egui::Painter, r: egui::Rect, c: egui::Color32| {
            icons::glyph(p, r.shrink(1.0), Glyph::Table, c);
        };
        let button = if names {
            icons::tool_row(ui, on, "Table", None, draw)
        } else {
            let size = egui::vec2(rail::TILE_WIDTH, rail::TILE);
            icons::tool_tile(ui, size, on, "Table", draw)
        };
        rail::tip_beside(&button, edge, |ui| {
            theme::command_tip(
                ui,
                "Table",
                "",
                "An index of the sheets, a list of their revisions or views, or a schedule of \
                 openings, blocks, areas or keynotes, kept up to date; or a table you type",
            );
        });
        let mut pick = None;
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(150.0);
            for source in TableSource::DRAWN {
                if ui.button(source.label()).clicked() {
                    pick = Some(source);
                }
            }
        });
        if let Some(source) = pick {
            egui::Popup::close_all(ui.ctx());
            self.start_table(source);
        }
    }
}
