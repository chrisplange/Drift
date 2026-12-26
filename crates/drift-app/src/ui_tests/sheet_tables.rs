//! Tables on a sheet's paper: placing one, what it lists, typing in it, its columns, and
//! picking it with the sheet's other annotations.

use drift_core::{
    PaperPen, PaperShape, PaperTable, SheetAnnotation, SheetAnnotationId, TableSource,
};
use drift_draft::page::Drawing;
use drift_draft::sheet::SheetField;

use super::sheet_annotations::double_click;
use super::sheets_panel::right_click;
use super::*;
use crate::app::sheet_draw::{ON_THE_SHEET, PaperTool};
use crate::sheet_notes::tests::{Plan, plan};
use crate::sheet_tables;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet: a 1:10 view whose frame is from (100, 100) to
/// (300, 200) on the paper, with what `add` put in it.
pub(super) fn on_sheet(add: impl FnOnce(&mut Plan)) -> Option<(Harness<'static, DriftApp>, Plan)> {
    let mut h = harness()?;
    let mut p = plan();
    add(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    Some((h, p))
}

fn put(p: &mut Plan, t: PaperTable) -> SheetAnnotationId {
    let a = SheetAnnotation::Table(t);
    p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap()
}

/// A typed table with its top left at (30, 280), above the view.
fn typed() -> PaperTable {
    PaperTable::new(TableSource::Typed, V(30.0, 280.0))
}

pub(super) fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    h.hover_at(at);
    // (Clear of any click before, so it isn't taken for a double-click.)
    for _ in 0..4 {
        h.step();
    }
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

/// Press at `from` and drag to `to`, without letting go.
fn hold(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) -> Pos2 {
    let (from, to) = (on_paper(h, from), on_paper(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    to
}

fn drag_paper(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) {
    let to = hold(h, from, to);
    button(h, to, false);
    h.run();
}

fn table(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> PaperTable {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Table(t)) => t.clone(),
        other => panic!("a table: {other:?}"),
    }
}

/// Where the parts of `t` are on `sheet`.
fn boxes(
    h: &Harness<'_, DriftApp>,
    sheet: drift_core::SheetId,
    t: &PaperTable,
) -> drift_draft::table::TableBoxes {
    let doc = &h.state().drawing.editor.doc;
    let on = crate::sheet_notes::SheetFields::at(doc, doc.sheet(sheet).unwrap(), sheet);
    sheet_tables::boxes(&on, t)
}

/// The middle of the cell `(row, column)`, as it is drawn (the drawing's rows first).
fn cell(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId, at: (usize, usize)) -> DVec2 {
    let t = table(h, p, id);
    boxes(h, p.sheet, &t).cells[at.0][at.1].center()
}

pub(super) fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

pub(super) fn undo(h: &mut Harness<'_, DriftApp>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
}

fn words(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    let d: &Drawing = d;
    crate::sheet_notes::tests::texts(d)
        .into_iter()
        .map(|(t, ..)| t)
        .collect()
}

fn typing(h: &Harness<'_, DriftApp>) -> Option<SheetField> {
    h.state().drawing.view.field_edit.as_ref().map(|e| e.field)
}

#[test]
fn renaming_a_sheet_updates_the_index_on_the_cover_sheet() {
    let Some((mut h, p)) = on_sheet(|p| {
        put(p, PaperTable::new(TableSource::Sheets, V(30.0, 280.0)));
    }) else {
        return;
    };
    let has = |h: &mut Harness<'_, DriftApp>, s: &str| words(h).iter().any(|w| w == s);
    assert!(has(&mut h, "Sheet index") && has(&mut h, "A-101") && has(&mut h, "A-102"));
    let ed = &mut h.state_mut().drawing.editor;
    let mut other = ed.doc.sheet(p.other).unwrap().clone();
    other.name = "Sections".into();
    ed.doc.begin();
    ed.doc.set_sheet(p.other, other);
    ed.commit("Rename sheet");
    assert!(has(&mut h, "Sections") && !has(&mut h, "A-102"));
    save_png("drift_ui_sheet_index.png", &mut h);
    undo(&mut h);
    assert!(has(&mut h, "A-102") && !has(&mut h, "Sections"));
}

#[test]
fn typing_in_a_table_cell_is_one_undo_step() {
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids.push(put(p, typed()));
        let mut index = PaperTable::new(TableSource::Sheets, V(200.0, 280.0));
        index.insert_row(0);
        ids.push(put(p, index));
    }) else {
        return;
    };
    let (id, index) = (ids[0], ids[1]);
    let before = depth(&h);
    let at = on_paper(&h, cell(&h, &p, id, (1, 0)));
    double_click(&mut h, at);
    assert_eq!(typing(&h), Some(SheetField::TableCell(id, 1, 0)));
    for letter in ["D", "O", "O", "R"] {
        type_text(&mut h, letter);
        h.run();
    }
    assert_eq!(table(&h, &p, id).rows[1][0], "DOOR");
    // Tab: the next cell of the table.
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(typing(&h), Some(SheetField::TableCell(id, 1, 1)));
    assert_eq!(depth(&h), before + 1);
    type_text(&mut h, "OAK");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(typing(&h), None);
    assert_eq!(depth(&h), before + 2);
    assert_eq!(table(&h, &p, id).rows[1], ["DOOR", "OAK", ""]);
    save_png("drift_ui_sheet_table_typed.png", &mut h);
    // Tab from its last cell goes round to its first heading, not to the title block.
    let at = on_paper(&h, cell(&h, &p, id, (3, 2)));
    double_click(&mut h, at);
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(typing(&h), Some(SheetField::TableHeading(id, 0)));
    h.key_press(Key::Escape);
    h.run();
    // Esc puts the text back.
    let at = on_paper(&h, cell(&h, &p, id, (1, 0)));
    double_click(&mut h, at);
    type_text(&mut h, "WINDOW");
    h.run();
    assert_eq!(table(&h, &p, id).rows[1][0], "WINDOW");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(typing(&h), None);
    assert_eq!(table(&h, &p, id).rows[1][0], "DOOR");
    // Undone, a cell at a time.
    undo(&mut h);
    while depth(&h) > before + 1 {
        undo(&mut h);
    }
    assert_eq!(table(&h, &p, id).rows[1], ["DOOR", "", ""]);
    undo(&mut h);
    assert_eq!(table(&h, &p, id).rows[1], ["", "", ""]);
    // A cell the drawing fills isn't typed in; the row typed after them is.
    let at = on_paper(&h, cell(&h, &p, index, (0, 1)));
    double_click(&mut h, at);
    assert_eq!(typing(&h), None);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("Filled from the drawing"));
    let at = on_paper(&h, cell(&h, &p, index, (2, 1)));
    double_click(&mut h, at);
    assert_eq!(typing(&h), Some(SheetField::TableCell(index, 0, 1)));
    // Pasted over the limit: cut, and the drawing still opens.
    h.event(Event::Paste("x".repeat(3_000)));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let t = table(&h, &p, index);
    assert_eq!(t.rows[0][1].len(), drift_core::tables::MAX_TEXT);
    let doc = &h.state().drawing.editor.doc;
    let text = drift_io::save(doc, &drift_io::Metadata::default());
    assert_eq!(drift_io::load(&text).unwrap().0, *doc);
}

#[test]
fn an_emptied_heading_reads_its_default() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| {
        let mut t = PaperTable::new(TableSource::Sheets, V(30.0, 280.0));
        t.set_heading(1, "Drawing");
        id = Some(put(p, t));
    }) else {
        return;
    };
    let id = id.unwrap();
    let t = table(&h, &p, id);
    let boxes = boxes(&h, p.sheet, &t);
    let at = on_paper(&h, boxes.headings[1].center());
    double_click(&mut h, at);
    assert_eq!(typing(&h), Some(SheetField::TableHeading(id, 1)));
    // (It starts with all of it selected.)
    h.key_press(Key::Backspace);
    h.run();
    h.run();
    let text = |h: &Harness<'_, DriftApp>| {
        let field = egui::TextEdit::load_state(&h.ctx, crate::app::sheet_fields::field_id());
        assert!(field.is_some());
        h.get_by_label("Table heading").value().unwrap_or_default()
    };
    assert_eq!(text(&h), "", "it isn't filled again as it is typed");
    assert_eq!(table(&h, &p, id).columns[1].title, "");
    h.key_press(Key::Enter);
    h.run();
    assert!(words(&mut h).iter().any(|w| w == "Sheet"));
    // The title, emptied and typed again: still there to type in.
    let at = on_paper(&h, boxes.title.unwrap().center());
    double_click(&mut h, at);
    assert_eq!(typing(&h), Some(SheetField::TableTitle(id)));
    h.key_press(Key::Backspace);
    h.run();
    h.run();
    assert_eq!(typing(&h), Some(SheetField::TableTitle(id)));
    type_text(&mut h, "Drawing list");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(table(&h, &p, id).title, "Drawing list");
}

#[test]
fn a_table_is_placed_from_the_rail_and_stays_on_the_sheet() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    h.get_by_label("Table").click();
    h.run();
    h.get_by_label("Sheet index").click();
    h.run();
    assert_eq!(
        h.state().paper_tool(),
        Some(PaperTool::Table(TableSource::Sheets))
    );
    assert!(h.state().drawing.view.sheet_preview);
    let said: Option<String> = h.ctx.data(|d| d.get_temp(crate::overlay::toast_text_id()));
    assert_eq!(said.as_deref(), Some(ON_THE_SHEET));
    assert_eq!(
        h.state().sheet_step_hint().as_deref(),
        Some("Sheet index: click its top left corner · Esc for Select")
    );
    let before = depth(&h);
    // Over the view: it is placed, and the view isn't entered.
    click_paper(&mut h, V(130.0, 170.0));
    assert_eq!(depth(&h), before + 1);
    let label = h.state().drawing.editor.history.undo_label();
    assert_eq!(label, Some("Place table"));
    assert_eq!(h.state().paper_tool(), None, "put down");
    assert!(h.state().drawing.view.sheet_preview);
    let (_, id, t) = h.state().picked_table().expect("picked");
    let t = t.clone();
    assert!(t.at.distance(V(130.0, 170.0)) < 0.5, "{}", t.at);
    assert_eq!(t.source, TableSource::Sheets);
    save_png("drift_ui_sheet_table_placed.png", &mut h);
    assert_eq!(table(&h, &p, id), t);
}

#[test]
fn a_line_over_a_table_is_picked_before_it() {
    let (mut line, mut t) = (None, None);
    let Some((mut h, _)) = on_sheet(|p| {
        let shape = PaperShape::line(V(40.0, 270.0), V(120.0, 270.0));
        let a = SheetAnnotation::line(shape, PaperPen::default());
        line = p.ed.doc.add_sheet_annotation(p.sheet, a).ok();
        t = Some(put(p, typed()));
    }) else {
        return;
    };
    click_paper(&mut h, V(60.0, 270.0));
    assert_eq!(h.state().picked_sheet_annotations(), [line.unwrap()].into());
    click_paper(&mut h, V(60.0, 262.0));
    assert_eq!(h.state().picked_sheet_annotations(), [t.unwrap()].into());
}

#[test]
fn dragging_a_column_edge_sets_its_width_in_one_undo_step() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| id = Some(put(p, typed()))) else {
        return;
    };
    let id = id.unwrap();
    let widths = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        table(h, &p, id).columns.iter().map(|c| c.width).collect()
    };
    let inside = cell(&h, &p, id, (1, 0));
    click_paper(&mut h, inside);
    let before = depth(&h);
    // The first column's right edge, at x = 70, taken 15 mm to the right.
    let edge = V(70.0, inside.y);
    drag_paper(&mut h, edge, edge + V(15.0, 0.0));
    let now = widths(&h);
    assert!((now[0] - 55.0).abs() < 1.0, "{now:?}");
    assert_eq!(now[1..], [40.0, 40.0]);
    assert_eq!(table(&h, &p, id).at, V(30.0, 280.0), "it stayed");
    assert_eq!(depth(&h), before + 1);
    undo(&mut h);
    assert_eq!(widths(&h), [40.0; 3]);
    // Esc mid-drag puts it back.
    click_paper(&mut h, inside);
    let to = hold(&mut h, edge, edge + V(15.0, 0.0));
    assert!(widths(&h)[0] > 50.0);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(widths(&h), [40.0; 3]);
    button(&h, to, false);
    h.run();
    assert_eq!(widths(&h), [40.0; 3]);
    assert_eq!(depth(&h), before);
    assert!(!h.state().drawing.editor.doc.in_transaction());
}

#[test]
fn a_sheet_taken_out_of_the_index_leaves_it() {
    let Some((mut h, p)) = on_sheet(|p| {
        put(p, PaperTable::new(TableSource::Sheets, V(30.0, 280.0)));
    }) else {
        return;
    };
    assert!(words(&mut h).iter().any(|w| w == "A-101"));
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::SheetSetup);
    h.run();
    h.get_by_label("In sheet index").click();
    h.run();
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert!(!sheet.listed);
    let now = words(&mut h);
    assert!(!now.iter().any(|w| w == "A-101"), "{now:?}");
    assert!(now.iter().any(|w| w == "A-102"), "{now:?}");
}

#[test]
fn a_table_is_moved_copied_and_deleted_with_notes() {
    let (mut t, mut note) = (None, None);
    let Some((mut h, p)) = on_sheet(|p| {
        t = Some(put(p, typed()));
        let a = SheetAnnotation::note("SEE TABLE", V(170.0, 270.0));
        note = p.ed.doc.add_sheet_annotation(p.sheet, a).ok();
    }) else {
        return;
    };
    let (t, note) = (t.unwrap(), note.unwrap());
    // Alone: the clipboard gets its mark, which types nothing in the model.
    let inside = cell(&h, &p, t, (1, 0));
    click_paper(&mut h, inside);
    h.event(Event::Copy);
    h.run();
    let (_, text) = h.state().drawing.view.sheet_clipboard.clone().unwrap();
    assert_eq!(text, crate::app::sheet_select::COPIED_TABLE);
    let texts = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.texts().count();
    h.state_mut().show_sheet(None);
    h.run();
    h.event(Event::Paste(text.clone()));
    h.run();
    assert_eq!(texts(&h), 0);
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    h.event(Event::Paste(text));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    click_paper(&mut h, V(200.0, 60.0));
    let copy = h.state().picked_sheet_annotation().expect("picked").1;
    let copied = table(&h, &p, copy);
    assert_ne!(copy, t);
    assert_eq!(copied.rows, table(&h, &p, t).rows);
    h.key_press(Key::Delete);
    h.run();
    // A box round both picks both (its first move is over the table already), and a drag of one takes the other.
    drag_paper(&mut h, V(20.0, 230.0), V(235.0, 285.0));
    assert_eq!(h.state().picked_sheet_annotations(), [t, note].into());
    let was = table(&h, &p, t).at;
    drag_paper(&mut h, inside, inside + V(8.0, -12.0));
    let by = table(&h, &p, t).at - was;
    assert!(by.distance(V(8.0, -12.0)) < 1.0, "{by}");
    let doc = &h.state().drawing.editor.doc;
    let Some(SheetAnnotation::Note { at, .. }) = doc.sheet_annotation(p.sheet, note) else {
        panic!("the note");
    };
    assert!(at.distance(V(170.0, 270.0) + by) < 1e-6, "{at}");
    h.key_press(Key::Delete);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.sheet(p.sheet).unwrap().annotations.is_empty());
}

#[test]
fn several_tables_are_called_sheet_tables() {
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids.push(put(p, typed()));
        let mut t = PaperTable::new(TableSource::Sheets, V(200.0, 280.0));
        t.header = false;
        ids.push(put(p, t));
    }) else {
        return;
    };
    h.state_mut()
        .pick_sheet_annotations(ids.iter().copied().collect());
    h.run();
    h.get_by_label("2 sheet tables");
    assert!(h.query_by_label("Arrowheads").is_none());
    assert!(h.query_by_label("Drafting style").is_none());
    let before = depth(&h);
    h.get_by_label("Header").click();
    h.run();
    let headers: Vec<bool> = ids.iter().map(|id| table(&h, &p, *id).header).collect();
    assert_eq!(headers, [true, true]);
    assert_eq!(depth(&h), before + 1);
    // Lined up by their boxes.
    assert!(h.state().can_align_on_sheet().0);
}

#[test]
fn a_tables_rows_and_columns_are_added_and_taken_out() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| {
        let mut t = typed();
        t.set_cell(1, 1, "B2");
        id = Some(put(p, t));
    }) else {
        return;
    };
    let id = id.unwrap();
    let menu = |h: &mut Harness<'_, DriftApp>, at: (usize, usize), item: &str| {
        let at = on_paper(h, cell(h, &p, id, at));
        h.hover_at(at);
        h.run();
        right_click(h, at);
        h.get_by_label(item).click();
        h.run();
    };
    let before = depth(&h);
    menu(&mut h, (1, 1), "Insert row above");
    assert_eq!(table(&h, &p, id).rows[2][1], "B2");
    menu(&mut h, (2, 1), "Insert column");
    let t = table(&h, &p, id);
    assert_eq!((t.columns.len(), t.rows[2][2].as_str()), (4, "B2"));
    menu(&mut h, (0, 0), "Delete row");
    menu(&mut h, (1, 0), "Delete column");
    let t = table(&h, &p, id);
    assert_eq!((t.columns.len(), t.rows.len()), (3, 4));
    assert_eq!(t.rows[1][1], "B2");
    assert_eq!(depth(&h), before + 4);
    // And in the Inspector.
    h.get_by_label("Add row").click();
    h.run();
    assert_eq!(table(&h, &p, id).rows.len(), 5);
    assert_eq!(depth(&h), before + 5);
}

#[test]
fn a_picked_tables_edges_leave_other_drags_alone() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| id = Some(put(p, typed()))) else {
        return;
    };
    let id = id.unwrap();
    let inside = cell(&h, &p, id, (1, 0));
    click_paper(&mut h, inside);
    let before = depth(&h);
    // Begun beside the first column's edge, with the first move onto it: the table moves.
    let from = V(66.0, inside.y);
    let (a, b) = (on_paper(&h, from), on_paper(&h, V(70.0, inside.y)));
    h.hover_at(a);
    h.run();
    button(&h, a, true);
    h.run();
    for at in [
        b,
        on_paper(&h, V(76.0, inside.y)),
        on_paper(&h, V(90.0, inside.y)),
    ] {
        h.hover_at(at);
        h.run();
    }
    button(&h, on_paper(&h, V(90.0, inside.y)), false);
    h.run();
    let t = table(&h, &p, id);
    assert!(t.at.x > 45.0, "it moved: {}", t.at);
    assert!(t.columns.iter().all(|c| c.width == 40.0));
    assert_eq!(depth(&h), before + 1);
    assert!(!h.state().drawing.editor.doc.in_transaction());
    undo(&mut h);
    // A box let go of over an edge is done there.
    click_paper(&mut h, inside);
    drag_paper(&mut h, V(20.0, 225.0), V(70.0, 262.0));
    assert!(h.state().drawing.view.view_box.is_none());
    assert!(h.state().picked_sheet_annotations().is_empty());
}

#[test]
fn a_double_click_places_a_table_and_types_nothing() {
    let Some((mut h, p)) = on_sheet(|_| {}) else {
        return;
    };
    h.state_mut().start_table(TableSource::Sheets);
    h.run();
    let at = on_paper(&h, V(30.0, 270.0));
    double_click(&mut h, at);
    assert_eq!(typing(&h), None);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet(p.sheet).unwrap().annotations.len(), 1);
}

#[test]
fn a_column_is_dragged_by_its_grip_to_another_place() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| {
        id = Some(put(p, PaperTable::new(TableSource::Sheets, V(30.0, 280.0))));
    }) else {
        return;
    };
    let id = id.unwrap();
    let keys = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let t = table(h, &p, id);
        t.columns.iter().map(|c| c.key.clone()).collect()
    };
    let inside = cell(&h, &p, id, (0, 1));
    click_paper(&mut h, inside);
    assert_eq!(keys(&h), ["number", "name", "rev", "rev_date"]);
    assert!(h.query_by_label("↑").is_none() && h.query_by_label("↓").is_none());
    let before = depth(&h);
    let grip = |h: &Harness<'_, DriftApp>, name: &str| {
        let label = format!("Drag {name} to reorder");
        h.get_by_label(&label).rect().center()
    };
    // The first under the third.
    let hold = |h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2| {
        h.hover_at(from);
        h.run();
        button(h, from, true);
        h.run();
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run();
        }
    };
    let (from, to) = (grip(&h, "No."), grip(&h, "Rev") + egui::vec2(0.0, 6.0));
    hold(&mut h, from, to);
    save_png("drift_ui_sheet_table_column_drag.png", &mut h);
    assert_eq!(depth(&h), before, "nothing until it is let go of");
    button(&h, to, false);
    h.run();
    h.run();
    assert_eq!(keys(&h), ["name", "rev", "number", "rev_date"]);
    assert_eq!(depth(&h), before + 1);
    // Upward, to the top.
    let (from, to) = (grip(&h, "Date"), grip(&h, "Sheet") - egui::vec2(0.0, 6.0));
    hold(&mut h, from, to);
    button(&h, to, false);
    h.run();
    h.run();
    assert_eq!(keys(&h), ["rev_date", "name", "rev", "number"]);
    assert_eq!(depth(&h), before + 2);
    // Given up with Esc, and let go of where it was: nothing.
    let (from, to) = (grip(&h, "Date"), grip(&h, "Rev"));
    hold(&mut h, from, to);
    h.key_press(Key::Escape);
    h.run();
    button(&h, to, false);
    h.run();
    assert_eq!(keys(&h), ["rev_date", "name", "rev", "number"]);
    // (Esc lets go of the table too, as it does of anything picked.)
    let inside = cell(&h, &p, id, (0, 1));
    click_paper(&mut h, inside);
    let from = grip(&h, "Rev");
    hold(&mut h, from, from + egui::vec2(8.0, 2.0));
    button(&h, from, false);
    h.run();
    assert_eq!(keys(&h), ["rev_date", "name", "rev", "number"]);
    assert_eq!(depth(&h), before + 2);
}

/// Put a wall 3 m long along the view's middle in the plan's model.
pub(super) fn add_wall(p: &mut Plan) {
    let doc = &mut p.ed.doc;
    let ends = [V(-400.0, 200.0), V(1400.0, 200.0)].map(|at| doc.add_point(at));
    let line = doc.add_line(ends[0], ends[1]).unwrap();
    let path = drift_core::Path {
        curves: vec![line],
        closed: false,
    };
    let path = doc.add_path(path).unwrap();
    let wall = drift_core::Wall::new(path, 50.0, drift_core::LayerId::DEFAULT);
    doc.add_wall(wall).unwrap();
}

pub(super) fn on_page(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let page = &h
        .state()
        .drawing
        .preview_cache
        .as_ref()
        .expect("the page")
        .2;
    crate::sheet_notes::tests::texts(page)
        .into_iter()
        .map(|t| t.0)
        .collect()
}

pub(super) fn said(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

pub(super) fn place_door(h: &mut Harness<'_, DriftApp>, at: f64) -> drift_core::OpeningId {
    let ed = &mut h.state_mut().drawing.editor;
    let wall = ed.doc.walls().next().unwrap().0;
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.type_name = "Small".into();
    (ed.prefs.opening.width, ed.prefs.opening.leaf) = (300.0, 280.0);
    let id = ed.place_opening(wall, 0, at).expect("a door");
    h.run();
    h.run();
    id
}

#[test]
fn placing_a_door_adds_a_row_to_the_schedule_on_the_sheet() {
    let schedule = PaperTable::new(TableSource::Openings, V(30.0, 280.0));
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| {
        add_wall(p);
        id = Some(put(p, schedule));
    }) else {
        return;
    };
    let id = id.unwrap();
    assert!(!on_page(&h).iter().any(|w| w == "D01"));
    let rows = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let Some(SheetAnnotation::Table(t)) = doc.sheet_annotation(p.sheet, id) else {
            panic!("the schedule");
        };
        doc.rows_of(t).len()
    };
    assert_eq!(rows(&h), 0);
    let door = place_door(&mut h, 100.0);
    assert_eq!(rows(&h), 1);
    assert!(on_page(&h).iter().any(|w| w == "D01"), "{:?}", on_page(&h));
    let other = place_door(&mut h, 1000.0);
    assert_eq!(rows(&h), 1, "of one type");
    assert!(
        on_page(&h).iter().any(|w| w == "D01, D02"),
        "{:?}",
        on_page(&h)
    );
    // Shown in the view too, in one step.
    let steps = h.state().drawing.editor.history.undo_depth();
    let app = h.state_mut();
    let sheet = app.drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    let mut view = app.drawing.editor.doc.placed_views(&sheet).remove(0);
    view.opening_marks = true;
    app.update_sheet(p.sheet, sheet, Some((0, view)), false);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.history.undo_depth(), steps + 1);
    assert_eq!(on_page(&h).iter().filter(|w| *w == "D02").count(), 1);
    save_png("drift_ui_opening_marks.png", &mut h);
    // Its switch is inside the Inspector, which it doesn't widen.
    let at = on_paper(&h, V(200.0, 110.0));
    for pressed in [true, false] {
        h.hover_at(at);
        button(&h, at, pressed);
        h.run();
    }
    h.run();
    let right = |h: &Harness<'_, DriftApp>, name: &str| h.get_by_label(name).rect().right();
    assert!(right(&h, "Opening marks") < 1270.0);
    let left = h.get_by_label("Model canvas").rect().left();
    assert!(left > 975.0, "{left}");
    save_png("drift_ui_opening_marks_switch.png", &mut h);
    // A mark typed in the Inspector, one another has: kept, and said.
    h.state_mut().show_sheet(None);
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = ed.opening_pick_set(other);
    h.run();
    h.run();
    let label = h.get_by_label("Mark").rect();
    let field = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::TextInput))
        .find(|n| (n.rect().center().y - label.center().y).abs() < 8.0)
        .expect("the field");
    field.focus();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.event(egui::Event::Text("D01".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let mark = |h: &Harness<'_, DriftApp>, id| {
        let doc = &h.state().drawing.editor.doc;
        doc.opening(id).unwrap().mark.clone().unwrap()
    };
    assert_eq!(
        (mark(&h, door), mark(&h, other)),
        ("D01".into(), "D01".into())
    );
    save_png("drift_ui_opening_mark_field.png", &mut h);
    assert!(said(&h).contains("D01 is used twice"));
    h.state_mut().undo();
    h.run();
    assert_eq!(mark(&h, other), "D02");
    // Typing that comes back to the mark there is leaves nothing behind.
    h.state_mut().drawing.opening_text = Some((other, 4, "D02".into()));
    h.run();
    let label = h.get_by_label("Mark").rect();
    let field = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::TextInput))
        .find(|n| (n.rect().center().y - label.center().y).abs() < 8.0)
        .expect("the field");
    field.focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().drawing.opening_text, None);
}

/// Openings from before there were marks get them with the switch or the schedule, in that
/// step, and nothing moves.
#[test]
fn an_older_drawings_openings_are_marked_when_marks_are_first_shown() {
    let Some((mut h, p)) = on_sheet(add_wall) else {
        return;
    };
    let ids = [100.0, 1000.0].map(|at| place_door(&mut h, at));
    let unmark = |h: &mut Harness<'_, DriftApp>| {
        let ed = &mut h.state_mut().drawing.editor;
        assert!(ed.edit_openings(&ids, "Unmark", |o| o.mark = None));
        h.run();
    };
    let marks = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        ids.map(|id| doc.opening(id).unwrap().mark.clone())
    };
    let both = [Some("D01".to_owned()), Some("D02".to_owned())];
    let places = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.iter()
            .filter_map(|(id, _)| doc.shape(id))
            .collect::<Vec<_>>()
    };
    unmark(&mut h);
    let was = places(&h);
    let steps = h.state().drawing.editor.history.undo_depth();
    let app = h.state_mut();
    let sheet = app.drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    let mut view = app.drawing.editor.doc.placed_views(&sheet).remove(0);
    view.opening_marks = true;
    app.update_sheet(p.sheet, sheet, Some((0, view)), false);
    h.run();
    assert_eq!((marks(&h), places(&h)), (both.clone(), was.clone()));
    assert!(said(&h).contains("Marked 2 openings"));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), steps + 1);
    h.state_mut().undo();
    h.run();
    assert_eq!(marks(&h), [None, None]);
    // By a schedule put on the sheet from the rail.
    h.state_mut().start_table(TableSource::Openings);
    h.run();
    click_paper(&mut h, V(30.0, 280.0));
    h.run();
    assert_eq!((marks(&h), places(&h)), (both, was));
}
