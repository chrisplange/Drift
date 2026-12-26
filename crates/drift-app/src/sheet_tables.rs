//! Tables on a sheet's paper ([`SheetAnnotation::Table`](drift_core::SheetAnnotation::Table)):
//! where one's parts are, and what it says, for the page, for picking it and for typing in it.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;

use drift_core::{DVec2, Document, KeynoteId, PaperTable, RowKind, TableOn, TableRow, TableSource};
use drift_draft::sheet::{FieldSpot, SheetField};
use drift_draft::table::{
    NEWER, TableBoxes, TableTexts, row_height, table_boxes, text_start, wrapped,
};
use drift_edit::find_text::TableText;

use crate::sheet_notes::SheetFields;

/// The height a table's text is set at (paper mm).
pub fn text_height(doc: &Document, t: &PaperTable) -> f64 {
    t.text_height
        .unwrap_or_else(|| doc.draft_style().text_height)
}

/// The rows the drawing gives a list of keynotes, its long texts broken into lines, and how high
/// each is.
struct Listed {
    rows: Vec<TableRow>,
    tall: Vec<f64>,
}

/// What [`Listed`] is worked out from: the drawing, as edited; the keynotes; the columns (their
/// keys and widths); the text's height; and the drawing's font, by where it is kept.
#[derive(PartialEq)]
struct ListedOf {
    drawing: u64,
    keynotes: BTreeSet<KeynoteId>,
    columns: Vec<(String, f64)>,
    height: f64,
    font: Option<usize>,
}

/// How many lists are kept.
const KEPT: usize = 8;

thread_local! {
    /// The lists worked out last: they are asked for several times a frame.
    static LISTED: RefCell<VecDeque<(ListedOf, Rc<Listed>)>> = RefCell::default();
}

/// The rows of `t`, a list of keynotes.
fn listed(on: &SheetFields, t: &PaperTable) -> Rc<Listed> {
    let (doc, height) = (on.doc(), text_height(on.doc(), t));
    let none = |_| None;
    let table_on = on.table_on(&none);
    let font = drift_draft::font::drawing_font();
    let of = ListedOf {
        drawing: doc.structure(),
        keynotes: doc.keynotes_shown(t.shows, &table_on),
        columns: t.columns.iter().map(|c| (c.key.clone(), c.width)).collect(),
        height,
        font: font.map(|f| Rc::as_ptr(&f) as usize),
    };
    let kept = LISTED.with(|l| {
        let l = l.borrow();
        l.iter().find(|(k, _)| *k == of).map(|(_, l)| Rc::clone(l))
    });
    if let Some(kept) = kept {
        return kept;
    }
    let mut rows = doc.rows_on(t, &table_on);
    let wraps = t.columns.iter().position(|c| c.key == "text");
    let tall = rows.iter_mut().map(|r| {
        let lines = match wraps {
            Some(c) if r.kind != RowKind::Across => {
                let lines = wrapped(&r.cells[c], t.columns[c].width, height);
                r.cells[c] = lines.join("\n");
                lines.len()
            }
            _ => 1,
        };
        row_height(lines, height)
    });
    let tall = tall.collect();
    let made = Rc::new(Listed { rows, tall });
    LISTED.with(|l| {
        let mut l = l.borrow_mut();
        l.truncate(KEPT - 1);
        l.push_front((of, Rc::clone(&made)));
    });
    made
}

/// How high each row is that is drawn before its typed ones: the drawing's, or the one that says
/// a newer Drift is needed.
fn rows_before(on: &SheetFields, t: &PaperTable) -> Vec<f64> {
    let one = row_height(1, text_height(on.doc(), t));
    if t.source.is_reserved() {
        vec![one]
    } else if t.source == TableSource::Keynotes {
        listed(on, t).tall.clone()
    } else {
        vec![one; on.doc().row_count_on(t, &TableOn::default())]
    }
}

/// Where the parts of `t` are on the paper of the sheet `on`. (It is asked for every frame: rows
/// are only counted, or kept from the last time.)
pub fn boxes(on: &SheetFields, t: &PaperTable) -> TableBoxes {
    let widths: Vec<f64> = t.columns.iter().map(|c| c.width).collect();
    let height = text_height(on.doc(), t);
    let one = row_height(1, height);
    let mut tall = rows_before(on, t);
    tall.extend(t.rows.iter().map(|_| one));
    // (One with no rows has an empty one, to be seen as a table.)
    if tall.is_empty() {
        tall.push(one);
    }
    let title = !t.title.trim().is_empty();
    table_boxes(t.at, &widths, &tall, title, t.header, height)
}

/// What `t` says on the sheet `on`: its title, headings and typed cells with their
/// `{fields}` filled, and the drawing's rows.
pub fn texts(on: &SheetFields, t: &PaperTable) -> TableTexts {
    let area = |h| on.area(h);
    let given = if t.source == TableSource::Keynotes {
        listed(on, t).rows.clone()
    } else {
        on.doc().rows_on(t, &on.table_on(&area))
    };
    let of = |kind| {
        let rows = given.iter().enumerate();
        rows.filter(move |(_, r)| r.kind == kind).map(|(k, _)| k)
    };
    let (total, across) = (of(RowKind::Total).next(), of(RowKind::Across).collect());
    let broken = given.len();
    let mut rows: Vec<Vec<String>> = given.into_iter().map(|r| r.cells).collect();
    let typed = t.rows.iter();
    rows.extend(typed.map(|r| r.iter().map(|c| on.fill_cell(c)).collect()));
    TableTexts {
        title: on.fill_cell(&t.title),
        headings: (0..t.columns.len())
            .map(|i| on.fill_cell(t.heading(i)))
            .collect(),
        rows,
        total,
        across,
        broken: if t.source == TableSource::Keynotes {
            broken
        } else {
            0
        },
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
pub fn part_at(on: &SheetFields, t: &PaperTable, p: DVec2) -> Option<TablePart> {
    let boxes = boxes(on, t);
    let has = |b: &drift_core::Bounds| p.cmpge(b.min).all() && p.cmple(b.max).all();
    if boxes.title.as_ref().is_some_and(has) {
        return Some(TablePart::Typed(TableText::Title));
    }
    if let Some(c) = boxes.headings.iter().position(has) {
        return Some(TablePart::Typed(TableText::Heading(c)));
    }
    let before = rows_before(on, t).len();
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
pub fn spots(
    on: &SheetFields,
    id: drift_core::SheetAnnotationId,
    t: &PaperTable,
) -> Vec<FieldSpot> {
    let boxes = boxes(on, t);
    let height = text_height(on.doc(), t);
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
    let typed = boxes.cells.iter().skip(rows_before(on, t).len());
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
        TableSource::Keynotes => "Keynotes: click their list's top left corner · Esc for Select",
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
        let p = plan();
        let mut t = PaperTable::new(TableSource::Sheets, DVec2::new(20.0, 280.0));
        t.insert_row(0);
        let id = drift_core::SheetAnnotationId(9);
        let sheet = p.ed.doc.sheet(p.sheet).unwrap();
        let on = SheetFields::at(&p.ed.doc, sheet, p.sheet);
        let b = boxes(&on, &t);
        assert_eq!(b.cells.len(), 3, "two sheets and a typed row");
        let at = |k: usize, c: usize| b.cells[k][c].center();
        assert_eq!(part_at(&on, &t, at(0, 1)), Some(TablePart::Filled(1)));
        assert_eq!(
            part_at(&on, &t, at(2, 1)),
            Some(TablePart::Typed(TableText::Cell(0, 1)))
        );
        let fields: Vec<SheetField> = spots(&on, id, &t).iter().map(|s| s.field).collect();
        assert_eq!(fields.len(), 1 + 4 + 4);
        assert_eq!(fields[0], SheetField::TableTitle(id));
        assert_eq!(fields[8], SheetField::TableCell(id, 0, 3));
        // One a newer Drift fills: its note's row isn't typed in.
        t.source = TableSource::Patterns;
        assert_eq!(part_at(&on, &t, at(0, 1)), Some(TablePart::Filled(1)));
    }
}
