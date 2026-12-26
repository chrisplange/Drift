//! Tables on a sheet's paper ([`SheetAnnotation::Table`](drift_core::SheetAnnotation::Table)):
//! where one's parts are, and what it says, for the page, for picking it and for typing in it.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;

use drift_core::{
    Bounds, DVec2, Document, KeynoteId, LegendRow, PaperTable, RowKind, TableOn, TableRow,
    TableSource,
};
use drift_draft::sheet::{FieldSpot, SheetField};
use drift_draft::table::{TableBoxes, TableTexts, row_height, table_boxes, text_start, wrapped};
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

/// The rows legend `t` shows, in its order. (None but on the sheet whose facts `on` has.)
pub fn legend_rows<'a>(on: &'a SheetFields, t: &PaperTable) -> Vec<&'a LegendRow> {
    let mut rows = t.legend.arranged(on.facts().legend(t.source, t.shows));
    rows.truncate(drift_core::tables::MAX_ROWS);
    rows
}

/// What legend row `row` says: the words typed for it, or what it is called.
pub fn legend_says<'a>(doc: &'a Document, row: &'a LegendRow) -> &'a str {
    doc.legend_words(row).unwrap_or(&row.says)
}

/// A row's height in table `t`, for its text's: room for a legend's samples.
fn plain_row(doc: &Document, t: &PaperTable) -> f64 {
    let height = text_height(doc, t);
    match t.source {
        TableSource::Patterns => 3.2 * height,
        TableSource::BlockTypes => 6.0 * height,
        _ => row_height(1, height),
    }
}

/// How high each row is that the drawing gives `t`.
fn rows_before(on: &SheetFields, t: &PaperTable) -> Vec<f64> {
    if t.source == TableSource::Keynotes {
        return listed(on, t).tall.clone();
    }
    let rows = if t.source.is_legend() {
        legend_rows(on, t).len()
    } else {
        on.doc().row_count_on(t, &TableOn::default())
    };
    vec![plain_row(on.doc(), t); rows]
}

/// The samples legend `t` draws beside its rows, each in its box: within its cell.
pub fn swatches<'a>(
    on: &'a SheetFields,
    t: &PaperTable,
    boxes: &TableBoxes,
) -> Vec<(&'a LegendRow, Bounds)> {
    let Some(c) = t.columns.iter().position(|c| c.key == "swatch") else {
        return Vec::new();
    };
    let inset = 0.4 * text_height(on.doc(), t);
    let rows = legend_rows(on, t).into_iter().zip(&boxes.cells);
    rows.filter_map(|(row, cells)| {
        let cell = cells.get(c)?;
        let b = Bounds {
            min: cell.min + inset,
            max: cell.max - inset,
        };
        b.min.cmplt(b.max).all().then_some((row, b))
    })
    .collect()
}

/// Where the parts of `t` are on the paper of the sheet `on`. (It is asked for every frame: rows
/// are only counted, or kept from the last time.)
pub fn boxes(on: &SheetFields, t: &PaperTable) -> TableBoxes {
    let widths: Vec<f64> = t.columns.iter().map(|c| c.width).collect();
    let height = text_height(on.doc(), t);
    let one = plain_row(on.doc(), t);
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
    } else if t.source.is_legend() {
        let row = |r: &LegendRow| {
            let cell = |c: &drift_core::TableColumn| match c.key.as_str() {
                "description" => match on.doc().legend_words(r) {
                    Some(typed) => on.fill_cell(typed),
                    None => r.says.clone(),
                },
                "name" | "block" => r.name.clone(),
                "type" => r.type_name.clone(),
                _ => String::new(),
            };
            TableRow {
                cells: t.columns.iter().map(cell).collect(),
                kind: RowKind::Plain,
            }
        };
        legend_rows(on, t).into_iter().map(row).collect()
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
    }
}

/// What of a table is at a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablePart {
    /// Something typed: the title, a heading or a typed cell.
    Typed(TableText),
    /// A cell in column `.0` that the drawing fills.
    Filled(usize),
    /// A cell of a legend's row: its place among those shown, and its column.
    Legend(usize, usize),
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
            None if t.source.is_legend() => TablePart::Legend(k, c),
            _ => TablePart::Filled(c),
        })
    })
}

/// Where table `id`'s own words are typed on the sheet, in the order Tab goes round them: its
/// title, its headings, what a legend says and its typed cells.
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
    let says = t.columns.iter().position(|c| c.key == "description");
    let says = says.filter(|_| t.source.is_legend());
    let rows = 0..rows_before(on, t).len();
    let legend = rows.filter_map(|r| {
        let cell = boxes.cells.get(r)?.get(says?)?;
        Some(spot(SheetField::LegendText(id, r), cell, false))
    });
    title.chain(headings).chain(legend).chain(cells).collect()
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
        TableSource::Patterns => "Pattern legend: click its top left corner · Esc for Select",
        TableSource::LineTypes => "Line type legend: click its top left corner · Esc for Select",
        TableSource::Layers => "Layer legend: click its top left corner · Esc for Select",
        TableSource::BlockTypes => "Block type legend: click its top left corner · Esc for Select",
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
    }
}
