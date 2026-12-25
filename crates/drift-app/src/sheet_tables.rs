//! Tables on a sheet's paper ([`SheetAnnotation::Table`](drift_core::SheetAnnotation::Table)):
//! where one's parts are, and what it says, for the page, for picking it and for typing in it.

use drift_core::{DVec2, Document, PaperTable, TableSource};
use drift_draft::sheet::{FieldSpot, SheetField};
use drift_draft::table::{NEWER, TableBoxes, TableTexts, table_boxes, text_start};
use drift_edit::find_text::TableText;

use crate::sheet_notes::SheetFields;

/// The height a table's text is set at (paper mm).
pub fn text_height(doc: &Document, t: &PaperTable) -> f64 {
    t.text_height
        .unwrap_or_else(|| doc.draft_style().text_height)
}

/// How many rows are drawn before its typed ones: the drawing's, or the one that says a
/// newer Drift is needed.
fn rows_before(doc: &Document, t: &PaperTable) -> usize {
    if t.source.is_reserved() {
        1
    } else {
        doc.row_count_of(t)
    }
}

/// Where the parts of `t` are on the paper. (It counts its rows without making them up, so
/// it can be asked for every frame.)
pub fn boxes(doc: &Document, t: &PaperTable) -> TableBoxes {
    let widths: Vec<f64> = t.columns.iter().map(|c| c.width).collect();
    // (One with no rows has an empty one, to be seen as a table.)
    let rows = (rows_before(doc, t) + t.rows.len()).max(1);
    let title = !t.title.trim().is_empty();
    table_boxes(t.at, &widths, rows, title, t.header, text_height(doc, t))
}

/// What `t` says on the sheet `on`: its title, headings and typed cells with their
/// `{fields}` filled, and the drawing's rows.
pub fn texts(on: &SheetFields, t: &PaperTable) -> TableTexts {
    let mut rows = on.doc().rows_with(t, &|h| on.area(h));
    let typed = t.rows.iter();
    rows.extend(typed.map(|r| r.iter().map(|c| on.fill_cell(c)).collect()));
    TableTexts {
        title: on.fill_cell(&t.title),
        headings: (0..t.columns.len())
            .map(|i| on.fill_cell(t.heading(i)))
            .collect(),
        rows,
        total: on.doc().total_row_of(t),
        notice: t.source.is_reserved().then_some(NEWER),
    }
}

/// What of a table is at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablePart {
    /// Something typed: the title, a heading or a typed cell.
    Typed(TableText),
    /// A cell in column `.0` that the drawing fills.
    Filled(usize),
}

/// The part of `t` at paper point `p`.
pub fn part_at(doc: &Document, t: &PaperTable, p: DVec2) -> Option<TablePart> {
    let boxes = boxes(doc, t);
    let has = |b: &drift_core::Bounds| p.cmpge(b.min).all() && p.cmple(b.max).all();
    if boxes.title.as_ref().is_some_and(has) {
        return Some(TablePart::Typed(TableText::Title));
    }
    if let Some(c) = boxes.headings.iter().position(has) {
        return Some(TablePart::Typed(TableText::Heading(c)));
    }
    let before = rows_before(doc, t);
    boxes.cells.iter().enumerate().find_map(|(k, row)| {
        let c = row.iter().position(has)?;
        Some(match k.checked_sub(before) {
            Some(r) if r < t.rows.len() => TablePart::Typed(TableText::Cell(r, c)),
            _ => TablePart::Filled(c),
        })
    })
}

/// Where table `id`'s own words are typed on the sheet, in the order Tab goes round them: its
/// title, its headings and its typed cells.
pub fn spots(doc: &Document, id: drift_core::SheetAnnotationId, t: &PaperTable) -> Vec<FieldSpot> {
    let boxes = boxes(doc, t);
    let height = text_height(doc, t);
    let spot = |field, area: &drift_core::Bounds, bold| FieldSpot {
        field,
        area: *area,
        at: text_start(area, height),
        height,
        bold,
    };
    let title = boxes.title.iter().map(|b| {
        let s = spot(SheetField::TableTitle(id), b, true);
        let height = drift_draft::table::TITLE * height;
        FieldSpot {
            at: DVec2::new(b.min.x, text_start(b, height).y),
            height,
            ..s
        }
    });
    let headings = boxes.headings.iter().enumerate();
    let headings = headings.map(|(c, b)| spot(SheetField::TableHeading(id, c), b, true));
    let typed = boxes.cells.iter().skip(rows_before(doc, t));
    let cells = typed.take(t.rows.len()).enumerate().flat_map(|(r, row)| {
        let row = row.iter().enumerate();
        row.map(move |(c, b)| spot(SheetField::TableCell(id, r, c), b, false))
    });
    title.chain(headings).chain(cells).collect()
}

/// The sheet field that types `part` of table `id`.
pub fn field_of(id: drift_core::SheetAnnotationId, part: TableText) -> SheetField {
    match part {
        TableText::Title => SheetField::TableTitle(id),
        TableText::Heading(c) => SheetField::TableHeading(id, c),
        TableText::Cell(r, c) => SheetField::TableCell(id, r, c),
    }
}

/// The table and the part of it `field` types, if it is a table's.
pub fn part_of(field: SheetField) -> Option<(drift_core::SheetAnnotationId, TableText)> {
    match field {
        SheetField::TableTitle(id) => Some((id, TableText::Title)),
        SheetField::TableHeading(id, c) => Some((id, TableText::Heading(c))),
        SheetField::TableCell(id, r, c) => Some((id, TableText::Cell(r, c))),
        _ => None,
    }
}

/// What the tool that puts a table of `source` on a sheet says to do.
pub fn hint(source: TableSource) -> &'static str {
    match source {
        TableSource::Sheets => "Sheet index: click its top left corner · Esc for Select",
        TableSource::Revisions => "Revision list: click its top left corner · Esc for Select",
        TableSource::Views => "View list: click its top left corner · Esc for Select",
        TableSource::Openings => "Opening schedule: click its top left corner · Esc for Select",
        TableSource::Blocks => "Block schedule: click its top left corner · Esc for Select",
        _ => "Table: click its top left corner · Esc for Select",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet_notes::tests::{plan, texts as page_texts};
    use drift_core::SheetAnnotation;

    #[test]
    fn a_typed_cell_fills_its_fields_in_print() {
        let mut p = plan();
        let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
        s.fields.number = "A-101".into();
        p.ed.doc.set_sheet(p.sheet, s);
        let mut t = PaperTable::new(TableSource::Typed, DVec2::new(20.0, 280.0));
        t.set_cell(0, 0, "{number}");
        t.set_cell(0, 1, "{client}");
        t.set_cell(0, 2, "{client|TBC}");
        t.set_heading(0, "Sheet {number}");
        let a = SheetAnnotation::Table(t);
        p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap();
        let sheet = p.sheet;
        let words: Vec<String> = page_texts(&p.page(sheet))
            .into_iter()
            .map(|(t, ..)| t)
            .collect();
        assert_eq!(
            words,
            ["Sheet A-101", "A-101", "TBC"],
            "no token is printed"
        );
    }

    #[test]
    fn a_tables_parts_are_found_where_they_are_drawn() {
        let mut p = plan();
        let mut t = PaperTable::new(TableSource::Sheets, DVec2::new(20.0, 280.0));
        t.insert_row(0);
        let id = drift_core::SheetAnnotationId(9);
        let doc = &mut p.ed.doc;
        let b = boxes(doc, &t);
        assert_eq!(b.cells.len(), 3, "two sheets and a typed row");
        let at = |k: usize, c: usize| b.cells[k][c].center();
        assert_eq!(part_at(doc, &t, at(0, 1)), Some(TablePart::Filled(1)));
        assert_eq!(
            part_at(doc, &t, at(2, 1)),
            Some(TablePart::Typed(TableText::Cell(0, 1)))
        );
        let fields: Vec<SheetField> = spots(doc, id, &t).iter().map(|s| s.field).collect();
        assert_eq!(fields.len(), 1 + 4 + 4);
        assert_eq!(fields[0], SheetField::TableTitle(id));
        assert_eq!(fields[8], SheetField::TableCell(id, 0, 3));
        // One a newer Drift fills: its note's row isn't typed in.
        t.source = TableSource::Keynotes;
        assert_eq!(part_at(doc, &t, at(0, 1)), Some(TablePart::Filled(1)));
    }
}
