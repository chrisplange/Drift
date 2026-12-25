//! A table on a sheet's paper: where its rules and cells are ([`table_boxes`]), and what it
//! puts on the page ([`draw_table`]) once its text is made up.

use drift_core::{Bounds, DVec2};

use crate::page::{Align, Drawing, Pen, Prim, TextStyle, styled_width};
use crate::sheet::fitted;

/// The outer rule and the one under the headings, and the rest (mm).
const HEAVY: f64 = 0.35;
const LIGHT: f64 = 0.18;
/// How high a row is, for its text's height, and the title over the rules (its text, and the
/// room it takes).
const ROW: f64 = 2.2;
pub const TITLE: f64 = 1.4;
const TITLE_ROW: f64 = 2.6;
/// The most characters of a cell looked at to fit it.
const LOOKED_AT: usize = 500;
/// Said in a table of a source this build doesn't fill.
pub const NEWER: &str = "Needs a newer Drift";

/// Where a table's parts are on the paper (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct TableBoxes {
    /// All of it, its title too.
    pub outer: Bounds,
    /// Inside the outer rule: the headings and the rows.
    pub ruled: Bounds,
    pub title: Option<Bounds>,
    /// The headings' boxes, if they are drawn.
    pub headings: Vec<Bounds>,
    /// The rows' cells, top to bottom, each row's left to right.
    pub cells: Vec<Vec<Bounds>>,
    /// Where each column ends (x).
    pub edges: Vec<f64>,
}

/// A table with its top left at `at`: columns `widths` wide, `rows` rows, with or without a
/// `title` and a `header`, in text `height` high.
pub fn table_boxes(
    at: DVec2,
    widths: &[f64],
    rows: usize,
    title: bool,
    header: bool,
    height: f64,
) -> TableBoxes {
    let width: f64 = widths.iter().sum();
    let mut edges = Vec::with_capacity(widths.len());
    let mut x = at.x;
    for w in widths {
        x += w;
        edges.push(x);
    }
    let across = |top: f64, tall: f64| -> Vec<Bounds> {
        let mut left = at.x;
        edges
            .iter()
            .map(|right| {
                let b = Bounds {
                    min: DVec2::new(left, top - tall),
                    max: DVec2::new(*right, top),
                };
                left = *right;
                b
            })
            .collect()
    };
    let row = ROW * height;
    let title_tall = if title { TITLE_ROW * height } else { 0.0 };
    let top = at.y - title_tall;
    let first = if header { top - row } else { top };
    let bottom = first - row * rows as f64;
    TableBoxes {
        outer: Bounds {
            min: DVec2::new(at.x, bottom),
            max: DVec2::new(at.x + width, at.y),
        },
        ruled: Bounds {
            min: DVec2::new(at.x, bottom),
            max: DVec2::new(at.x + width, top),
        },
        title: title.then_some(Bounds {
            min: DVec2::new(at.x, top),
            max: DVec2::new(at.x + width, at.y),
        }),
        headings: if header { across(top, row) } else { Vec::new() },
        cells: (0..rows)
            .map(|k| across(first - row * k as f64, row))
            .collect(),
        edges,
    }
}

/// What a table says, made up to be drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableTexts {
    pub title: String,
    pub headings: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The row that is the total of those above it, if one is.
    pub total: Option<usize>,
    /// Written across the first row in place of its cells.
    pub notice: Option<&'static str>,
}

/// Where a cell's text starts, on its baseline, in text `height` high.
pub fn text_start(cell: &Bounds, height: f64) -> DVec2 {
    DVec2::new(
        cell.min.x + 0.6 * height,
        (cell.min.y + cell.max.y - height) / 2.0,
    )
}

/// `text` on one line in `cell`, made to fit.
fn write(d: &mut Drawing, layer: &str, cell: &Bounds, text: &str, height: f64, style: TextStyle) {
    let line: String = text
        .chars()
        .take(LOOKED_AT)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if line.trim().is_empty() {
        return;
    }
    let room = cell.size().x - 1.2 * height;
    // (Nothing in a column too narrow for any of it: never over the next one.)
    if room <= 0.0 {
        return;
    }
    let (line, set) = fitted(line.trim_end(), height, style, room);
    if styled_width(&line, set, style) > room + 1e-9 {
        return;
    }
    d.styled_text(
        layer,
        Pen::new(LIGHT),
        text_start(cell, height),
        set,
        Align::Left,
        style,
        line,
    );
}

/// Draw the table `texts` in `boxes`, its text `height` high, on `layer`: paper under it, a
/// heavy rule round it and under its headings, a light one under each row and between its
/// columns.
pub fn draw_table(
    texts: &TableTexts,
    boxes: &TableBoxes,
    height: f64,
    layer: &str,
    d: &mut Drawing,
) {
    let (min, max) = (boxes.ruled.min, boxes.ruled.max);
    let ring = vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
    let paper = Prim::Fill {
        triangles: vec![[ring[0], ring[1], ring[2]], [ring[0], ring[2], ring[3]]],
        rings: vec![ring.clone()],
        mask: true,
    };
    d.push(layer, Pen::new(0.0), paper);
    let mut rule = |a: DVec2, b: DVec2, width: f64| {
        d.push(layer, Pen::new(width), Prim::Line(a, b));
    };
    let level = |y: f64| (DVec2::new(min.x, y), DVec2::new(max.x, y));
    let notice = usize::from(texts.notice.is_some());
    for (k, row) in boxes.cells.iter().enumerate() {
        // (The last row's is the outer rule.)
        if let Some(cell) = row.first()
            && k + 1 < boxes.cells.len()
        {
            let (a, b) = level(cell.min.y);
            rule(a, b, LIGHT);
        }
    }
    // (None through a notice, which goes across its row.)
    let below = boxes.cells.get(notice).and_then(|r| r.first());
    let below = below.map_or(min.y, |c| c.max.y);
    let above = boxes.headings.first().map(|h| h.min.y);
    for x in boxes.edges.iter().take(boxes.edges.len().saturating_sub(1)) {
        let mut run = |from: f64, to: f64| {
            if from > to {
                rule(DVec2::new(*x, from), DVec2::new(*x, to), LIGHT);
            }
        };
        if notice == 1 {
            if let Some(y) = above {
                run(max.y, y);
            }
            run(below, min.y);
        } else {
            run(max.y, min.y);
        }
    }
    if let Some(y) = above {
        let (a, b) = level(y);
        rule(a, b, HEAVY);
    }
    let outer = Prim::Polyline {
        points: ring,
        closed: true,
    };
    d.push(layer, Pen::new(HEAVY), outer);
    if let Some(b) = &boxes.title {
        let style = TextStyle::BOLD;
        // (Over the rules' left end, not in from it.)
        let from = Bounds {
            min: b.min - DVec2::X * 0.6 * TITLE * height,
            max: b.max,
        };
        write(d, layer, &from, &texts.title, TITLE * height, style);
    }
    for (b, text) in boxes.headings.iter().zip(&texts.headings) {
        write(d, layer, b, text, height, TextStyle::BOLD);
    }
    if let (Some(said), Some(row)) = (texts.notice, boxes.cells.first())
        && let (Some(a), Some(b)) = (row.first(), row.last())
    {
        let all = Bounds {
            min: a.min,
            max: b.max,
        };
        write(d, layer, &all, said, height, TextStyle::REGULAR);
    }
    let cells = boxes.cells.iter().skip(notice).zip(&texts.rows);
    for (k, (row, cells)) in cells.enumerate() {
        let style = if texts.total == Some(k) {
            TextStyle::BOLD
        } else {
            TextStyle::REGULAR
        };
        for (b, text) in row.iter().zip(cells) {
            write(d, layer, b, text, height, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::styled_width;

    fn texts(d: &Drawing) -> Vec<(String, DVec2, f64, TextStyle)> {
        d.items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Text {
                    text,
                    at,
                    height,
                    style,
                    ..
                } => Some((text.clone(), *at, *height, *style)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_table_draws_one_rule_per_row_and_fits_long_text() {
        let at = DVec2::new(20.0, 200.0);
        let boxes = table_boxes(at, &[20.0, 40.0], 3, true, true, 2.5);
        assert_eq!(boxes.outer.max, DVec2::new(80.0, 200.0));
        assert!((boxes.outer.size().y - (2.6 + 4.0 * 2.2) * 2.5).abs() < 1e-9);
        let long = "a very long name for a sheet that no column would ever hold ".repeat(30);
        let table = TableTexts {
            title: "Drawing list".into(),
            headings: vec!["No.".into(), "Sheet".into()],
            rows: vec![
                vec!["A-101".into(), "Plan".into()],
                vec!["A-102".into(), long],
                vec!["A-103".into(), "Two\nlines".into()],
            ],
            total: None,
            notice: None,
        };
        let mut d = Drawing::new(DVec2::new(420.0, 297.0));
        draw_table(&table, &boxes, 2.5, "ANNOTATIONS", &mut d);
        assert!(d.items.iter().all(|i| i.layer == "ANNOTATIONS"));
        assert!(matches!(d.items[0].prim, Prim::Fill { mask: true, .. }));
        // A light rule under each row but the last, which has the outer one.
        let level: Vec<f64> = d
            .items
            .iter()
            .filter(|i| i.pen.width == LIGHT)
            .filter_map(|i| match i.prim {
                Prim::Line(a, b) if a.y == b.y => Some(a.y),
                _ => None,
            })
            .collect();
        assert_eq!(level, [boxes.cells[0][0].min.y, boxes.cells[1][0].min.y]);
        // Every text is inside its cell.
        let texts = texts(&d);
        assert_eq!(texts.len(), 1 + 2 + 6);
        for (text, at, height, style) in &texts {
            let right = at.x + styled_width(text, *height, *style);
            let column = if at.x < 40.0 && !text.starts_with("Drawing") {
                40.0
            } else {
                80.0
            };
            assert!(right <= column, "{text}: {right}");
            assert!(*height >= 2.5 * 0.62 - 1e-9);
        }
        let cut = texts
            .iter()
            .find(|(t, ..)| t.starts_with("a very"))
            .unwrap();
        assert!(cut.0.ends_with("..."));
        assert!(texts.iter().any(|(t, ..)| t == "Two lines"));
    }

    #[test]
    fn a_column_too_narrow_for_its_text_is_left_empty() {
        for width in [2.0, 3.5, 4.0, 6.0, 9.0] {
            let boxes = table_boxes(DVec2::ZERO, &[width, 40.0], 1, false, false, 2.5);
            let t = TableTexts {
                rows: vec![vec!["A long text".into(), "B".into()]],
                ..TableTexts::default()
            };
            let mut d = Drawing::new(DVec2::splat(100.0));
            draw_table(&t, &boxes, 2.5, "L", &mut d);
            for (text, at, height, style) in texts(&d) {
                let end = at.x + styled_width(&text, height, style);
                let column = if text == "B" { width + 40.0 } else { width };
                assert!(end <= column + 1e-6, "{text} in {width}");
            }
        }
    }

    #[test]
    fn a_reserved_source_says_it_needs_a_newer_drift() {
        let boxes = table_boxes(DVec2::new(0.0, 100.0), &[30.0, 30.0], 2, false, true, 2.5);
        let table = TableTexts {
            headings: vec!["Mark".into(), "Type".into()],
            rows: vec![vec!["D9".into(), "Hatch".into()]],
            total: None,
            notice: Some(NEWER),
            ..TableTexts::default()
        };
        let mut d = Drawing::new(DVec2::new(420.0, 297.0));
        draw_table(&table, &boxes, 2.5, "ANNOTATIONS", &mut d);
        let words: Vec<String> = texts(&d).into_iter().map(|(t, ..)| t).collect();
        assert_eq!(words, ["Mark", "Type", NEWER, "D9", "Hatch"]);
        // No column rule through what it says.
        let said = boxes.cells[0][0];
        let middle = (said.min.y + said.max.y) / 2.0;
        assert!(!d.items.iter().any(|i| matches!(i.prim, Prim::Line(a, b)
            if a.x == b.x && a.y.min(b.y) < middle && a.y.max(b.y) > middle)));
    }
}
