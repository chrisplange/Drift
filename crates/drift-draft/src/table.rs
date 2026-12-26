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
/// From one line of a cell to the next.
const LINE: f64 = 1.5;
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

/// How high a row of `lines` lines is, its text `height` high.
pub fn row_height(lines: usize, height: f64) -> f64 {
    (ROW + LINE * lines.saturating_sub(1) as f64) * height
}

/// `text`, `height` high, broken at spaces into lines that fit a cell `width` wide. (A word too
/// long for a line is one of its own, to be made to fit.)
pub fn wrapped(text: &str, width: f64, height: f64) -> Vec<String> {
    let room = width - 1.2 * height;
    let wide = |t: &str| styled_width(t, height, TextStyle::REGULAR);
    let space = wide(" ");
    let mut lines: Vec<String> = Vec::new();
    let mut far = 0.0;
    for word in text.split_whitespace() {
        let w = wide(word);
        match lines.last_mut() {
            Some(line) if far + space + w <= room => {
                line.push(' ');
                line.push_str(word);
                far += space + w;
            }
            _ => {
                lines.push(word.to_owned());
                far = w;
            }
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// A table with its top left at `at`: columns `widths` wide, a row for each of `tall`, that high,
/// with or without a `title` and a `header`, in text `height` high.
pub fn table_boxes(
    at: DVec2,
    widths: &[f64],
    tall: &[f64],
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
    let bottom = first - tall.iter().sum::<f64>();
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
        cells: tall
            .iter()
            .scan(first, |top, tall| {
                let cells = across(*top, *tall);
                *top -= tall;
                Some(cells)
            })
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
    /// The rows whose first cell is written across all of them, bold.
    pub across: Vec<usize>,
    /// So many of the first rows are broken into lines (`\n`), each from the top of its cell.
    pub broken: usize,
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
    let above = boxes.headings.first().map(|h| h.min.y);
    // (None through what is written across a row.)
    let across = texts.across.iter().map(|k| k + notice);
    let across: Vec<&Bounds> = (texts.notice.iter().map(|_| 0))
        .chain(across)
        .filter_map(|k| boxes.cells.get(k)?.first())
        .collect();
    for x in boxes.edges.iter().take(boxes.edges.len().saturating_sub(1)) {
        let mut from = max.y;
        for to in across
            .iter()
            .map(|b| (b.max.y, b.min.y))
            .chain([(min.y, min.y)])
        {
            if from > to.0 {
                rule(DVec2::new(*x, from), DVec2::new(*x, to.0), LIGHT);
            }
            from = to.1;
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
        let all = a.union(*b);
        write(d, layer, &all, said, height, TextStyle::REGULAR);
    }
    let cells = boxes.cells.iter().skip(notice).zip(&texts.rows);
    for (k, (row, cells)) in cells.enumerate() {
        if texts.across.contains(&k)
            && let (Some(a), Some(b), Some(text)) = (row.first(), row.last(), cells.first())
        {
            write(d, layer, &a.union(*b), text, height, TextStyle::BOLD);
            continue;
        }
        let style = if texts.total == Some(k) {
            TextStyle::BOLD
        } else {
            TextStyle::REGULAR
        };
        for (b, text) in row.iter().zip(cells) {
            if k >= texts.broken {
                write(d, layer, b, text, height, style);
                continue;
            }
            for (n, line) in text.split('\n').enumerate() {
                let top = b.max.y - LINE * height * n as f64;
                let on = Bounds {
                    min: DVec2::new(b.min.x, top - ROW * height),
                    max: DVec2::new(b.max.x, top),
                };
                write(d, layer, &on, line, height, style);
            }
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
        let boxes = table_boxes(at, &[20.0, 40.0], &[5.5; 3], true, true, 2.5);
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
            ..TableTexts::default()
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
            let boxes = table_boxes(DVec2::ZERO, &[width, 40.0], &[5.5], false, false, 2.5);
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
        let boxes = table_boxes(
            DVec2::new(0.0, 100.0),
            &[30.0, 30.0],
            &[5.5; 2],
            false,
            true,
            2.5,
        );
        let table = TableTexts {
            headings: vec!["Mark".into(), "Type".into()],
            rows: vec![vec!["D9".into(), "Hatch".into()]],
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

    #[test]
    fn a_long_cell_wraps_and_its_row_grows() {
        let text = "5/8\" type X gypsum board each side, taped and finished to level 4";
        let lines = wrapped(text, 45.0, 2.5);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), text);
        let room = 45.0 - 1.2 * 2.5 + 1e-9;
        let fits = |l: &String| styled_width(l, 2.5, TextStyle::REGULAR) <= room;
        assert!(lines.iter().all(fits), "{lines:?}");
        assert_eq!(wrapped("", 45.0, 2.5), [""]);
        // A row of one line is as high as it was.
        assert!((row_height(1, 2.5) - 5.5).abs() < 1e-12);
        let tall = [row_height(lines.len(), 2.5), 5.5];
        let boxes = table_boxes(
            DVec2::new(0.0, 100.0),
            &[15.0, 45.0],
            &tall,
            false,
            true,
            2.5,
        );
        let t = TableTexts {
            headings: vec!["Key".into(), "Keynote".into()],
            rows: vec![
                vec!["A3".into(), lines.join("\n")],
                vec!["A4".into(), "Typed".into()],
            ],
            broken: 1,
            ..TableTexts::default()
        };
        let mut d = Drawing::new(DVec2::splat(200.0));
        draw_table(&t, &boxes, 2.5, "L", &mut d);
        let all = texts(&d);
        let at = |words: &str| all.iter().find(|t| t.0 == words).unwrap().1;
        // Its key is on the first line, the others under it, all in their cell.
        assert_eq!(at("A3").y, at(&lines[0]).y);
        let step = at(&lines[0]).y - at(&lines[1]).y;
        assert!((step - 1.5 * 2.5).abs() < 1e-9);
        let last = at(lines.last().unwrap()).y;
        assert!(last > boxes.cells[0][1].min.y);
        // As far from the rule under it as text on one line is.
        let under = last - boxes.cells[0][1].min.y;
        assert!((under - (at("A4").y - boxes.cells[1][0].min.y)).abs() < 1e-9);
    }

    #[test]
    fn a_heading_row_has_no_column_rules_through_it() {
        let boxes = table_boxes(
            DVec2::new(0.0, 100.0),
            &[15.0, 45.0],
            &[5.5; 3],
            false,
            true,
            2.5,
        );
        let t = TableTexts {
            headings: vec!["Key".into(), "Keynote".into()],
            rows: vec![
                vec!["1".into(), "One".into()],
                vec!["A group named past its cell".into(), String::new()],
                vec!["2".into(), "Two".into()],
            ],
            across: vec![1],
            ..TableTexts::default()
        };
        let mut d = Drawing::new(DVec2::splat(200.0));
        draw_table(&t, &boxes, 2.5, "L", &mut d);
        let upright: Vec<(f64, f64)> = (d.items.iter())
            .filter_map(|i| match i.prim {
                Prim::Line(a, b) if a.x == b.x => Some((a.y, b.y)),
                _ => None,
            })
            .collect();
        let group = boxes.cells[1][0];
        assert_eq!(
            upright,
            [(100.0, group.max.y), (group.min.y, boxes.ruled.min.y)]
        );
        let name = texts(&d)
            .into_iter()
            .find(|t| t.0.starts_with("A group"))
            .unwrap();
        assert_eq!((name.2, name.3), (2.5, TextStyle::BOLD), "whole, and bold");
    }
}
