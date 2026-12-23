//! Tables on a sheet's paper ([`PaperTable`]): typed by hand, or filled from the drawing (a
//! sheet index, a revision list, a view list), with rows of their own after those.
//!
//! What a table holds is where it is, what fills it, and its columns; the rows the drawing
//! gives are worked out each time it is drawn ([`Document::table_rows`]) and never kept.

use glam::DVec2;

use crate::sheet_annotations::PAPER_REACH;
use crate::{Document, Sheet};

/// The most a table can have (a file with more is refused).
pub const MAX_COLUMNS: usize = 40;
pub const MAX_ROWS: usize = 1_000;
/// The most characters in a title, a heading or a cell: longer text is cut as it is put in.
pub const MAX_TEXT: usize = 2_000;
/// How wide a column can be, and how high a table's text (paper mm).
pub const WIDTHS: std::ops::RangeInclusive<f64> = 2.0..=1_000.0;
pub const HEIGHTS: std::ops::RangeInclusive<f64> = 0.5..=100.0;

/// What a table's rows come from. The reserved ones are kept in a drawing and drawn as a
/// note that they need a newer Drift: this build has no rows for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableSource {
    /// Typed by hand: all its rows are its own.
    Typed,
    /// The drawing's sheets, in their order.
    Sheets,
    /// The revisions of the drawing's sheets.
    Revisions,
    /// The views placed on the drawing's sheets.
    Views,
    Openings,
    Blocks,
    Areas,
    Keynotes,
    Patterns,
    LineTypes,
    Layers,
    BlockTypes,
}

/// A column a source offers: its key, its heading, and how wide it starts (paper mm).
pub type OfferedColumn = (&'static str, &'static str, f64);

impl TableSource {
    pub const ALL: [TableSource; 12] = [
        TableSource::Typed,
        TableSource::Sheets,
        TableSource::Revisions,
        TableSource::Views,
        TableSource::Openings,
        TableSource::Blocks,
        TableSource::Areas,
        TableSource::Keynotes,
        TableSource::Patterns,
        TableSource::LineTypes,
        TableSource::Layers,
        TableSource::BlockTypes,
    ];
    /// The ones this build fills, in the order they are offered.
    pub const DRAWN: [TableSource; 4] = [
        TableSource::Sheets,
        TableSource::Revisions,
        TableSource::Views,
        TableSource::Typed,
    ];

    pub fn key(self) -> &'static str {
        match self {
            TableSource::Typed => "typed",
            TableSource::Sheets => "sheets",
            TableSource::Revisions => "revisions",
            TableSource::Views => "views",
            TableSource::Openings => "openings",
            TableSource::Blocks => "blocks",
            TableSource::Areas => "areas",
            TableSource::Keynotes => "keynotes",
            TableSource::Patterns => "patterns",
            TableSource::LineTypes => "line_types",
            TableSource::Layers => "layers",
            TableSource::BlockTypes => "block_types",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            TableSource::Typed => "Typed table",
            TableSource::Sheets => "Sheet index",
            TableSource::Revisions => "Revision list",
            TableSource::Views => "View list",
            TableSource::Openings => "Opening schedule",
            TableSource::Blocks => "Block schedule",
            TableSource::Areas => "Area schedule",
            TableSource::Keynotes => "Keynotes",
            TableSource::Patterns => "Pattern legend",
            TableSource::LineTypes => "Line type legend",
            TableSource::Layers => "Layer legend",
            TableSource::BlockTypes => "Block type legend",
        }
    }

    /// Whether the drawing fills it (or will, in a newer Drift).
    pub fn is_live(self) -> bool {
        self != TableSource::Typed
    }

    /// Whether this build has no rows for it.
    pub fn is_reserved(self) -> bool {
        !Self::DRAWN.contains(&self)
    }

    /// The columns it offers.
    pub fn columns(self) -> &'static [OfferedColumn] {
        match self {
            TableSource::Sheets => &[
                ("number", "No.", 20.0),
                ("name", "Sheet", 70.0),
                ("rev", "Rev", 12.0),
                ("rev_date", "Date", 25.0),
                ("status", "Status", 35.0),
                ("scale", "Scale", 25.0),
                ("paper", "Paper", 18.0),
            ],
            TableSource::Revisions => &[
                ("rev", "Rev", 12.0),
                ("date", "Date", 25.0),
                ("description", "Description", 70.0),
                ("by", "By", 15.0),
                ("sheets", "Sheets", 40.0),
            ],
            TableSource::Views => &[
                ("number", "No.", 12.0),
                ("name", "View", 60.0),
                ("scale", "Scale", 25.0),
                ("sheet", "Sheet", 20.0),
            ],
            _ => &[],
        }
    }

    /// The columns a new table of it starts with.
    fn first_columns(self) -> &'static [OfferedColumn] {
        let all = self.columns();
        match self {
            TableSource::Sheets => all.get(..4).unwrap_or(all),
            _ => all,
        }
    }
}

/// A column of a table.
#[derive(Clone, Debug, PartialEq)]
pub struct TableColumn {
    /// Which of its source's columns it is; empty in a typed table.
    pub key: String,
    /// Its heading; empty for the source's own.
    pub title: String,
    /// Its width (paper mm).
    pub width: f64,
}

/// A table on a sheet's paper.
#[derive(Clone, Debug, PartialEq)]
pub struct PaperTable {
    /// Its top left corner, title and all (paper mm; its rows go down from there).
    pub at: DVec2,
    pub source: TableSource,
    pub columns: Vec<TableColumn>,
    /// Typed rows, a cell for each column. After the drawing's, in a table it fills.
    pub rows: Vec<Vec<String>>,
    /// Whether the headings are drawn.
    pub header: bool,
    /// Written over it; empty for none.
    pub title: String,
    /// The height of its text (paper mm); `None` is the drafting style's.
    pub text_height: Option<f64>,
}

/// `text` as a table keeps it: no longer than [`MAX_TEXT`].
fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

impl PaperTable {
    /// A new table of `source` with its top left at `at`: the source's usual columns and its
    /// name as title, or a typed one of three columns and four empty rows.
    pub fn new(source: TableSource, at: DVec2) -> Self {
        let mut t = Self {
            at,
            source,
            columns: Vec::new(),
            rows: Vec::new(),
            header: true,
            title: String::new(),
            text_height: None,
        };
        t.set_source(source);
        t
    }

    /// Fill it from `source` instead: its columns, its typed rows and a title that was only
    /// the old source's name start afresh.
    pub fn set_source(&mut self, source: TableSource) {
        if self.title.is_empty() || self.title == self.source.label() {
            self.title = match source {
                TableSource::Typed => String::new(),
                live => live.label().to_owned(),
            };
        }
        self.source = source;
        if source.is_live() {
            let columns = source.first_columns().iter();
            self.columns = columns
                .map(|(key, _, width)| TableColumn {
                    key: (*key).to_owned(),
                    title: String::new(),
                    width: *width,
                })
                .collect();
            self.rows = Vec::new();
        } else {
            let column = TableColumn {
                key: String::new(),
                title: String::new(),
                width: 40.0,
            };
            self.columns = vec![column; 3];
            self.rows = vec![vec![String::new(); 3]; 4];
        }
    }

    /// What is wrong with it, as the field a file has it in: `None` for one that can be kept.
    pub fn fault(&self) -> Option<&'static str> {
        let long = |s: &String| s.chars().count() > MAX_TEXT;
        let n = self.columns.len();
        let live = self.source.is_live();
        let keys: std::collections::BTreeSet<&str> =
            self.columns.iter().map(|c| c.key.as_str()).collect();
        let bad_keys = if live {
            keys.len() != n || keys.contains("")
        } else {
            self.columns.iter().any(|c| !c.key.is_empty())
        };
        if !(self.at.is_finite() && self.at.abs().max_element() <= PAPER_REACH) {
            Some("at")
        } else if n == 0
            || n > MAX_COLUMNS
            || bad_keys
            || self
                .columns
                .iter()
                .any(|c| !WIDTHS.contains(&c.width) || long(&c.title) || long(&c.key))
        {
            Some("columns")
        } else if self.rows.len() > MAX_ROWS
            || self.rows.iter().any(|r| r.len() != n || r.iter().any(long))
        {
            Some("rows")
        } else if self.text_height.is_some_and(|h| !HEIGHTS.contains(&h)) {
            Some("height")
        } else if long(&self.title) {
            Some("title")
        } else {
            None
        }
    }

    pub fn is_valid(&self) -> bool {
        self.fault().is_none()
    }

    /// Its width on the paper (mm).
    pub fn width(&self) -> f64 {
        self.columns.iter().map(|c| c.width).sum()
    }

    /// Column `i`'s heading as it is drawn: its own, else its source's, else its key (one of
    /// a newer Drift's).
    pub fn heading(&self, i: usize) -> &str {
        let Some(c) = self.columns.get(i) else {
            return "";
        };
        if !c.title.is_empty() {
            return &c.title;
        }
        let offered = self.source.columns().iter().find(|(k, ..)| *k == c.key);
        offered.map_or(c.key.as_str(), |(_, heading, _)| heading)
    }

    pub fn set_title(&mut self, text: &str) {
        self.title = cut(text);
    }

    pub fn set_heading(&mut self, column: usize, text: &str) {
        if let Some(c) = self.columns.get_mut(column) {
            c.title = cut(text);
        }
    }

    pub fn set_cell(&mut self, row: usize, column: usize, text: &str) {
        if let Some(cell) = self.rows.get_mut(row).and_then(|r| r.get_mut(column)) {
            *cell = cut(text);
        }
    }

    pub fn set_width(&mut self, column: usize, width: f64) {
        if let Some(c) = self.columns.get_mut(column)
            && width.is_finite()
        {
            c.width = width.clamp(*WIDTHS.start(), *WIDTHS.end());
        }
    }

    /// An empty column before column `at` (or last): `key` of a source's, empty in a typed
    /// table. False if there are as many as there can be, or it is there already.
    pub fn insert_column(&mut self, at: usize, key: &str, width: f64) -> bool {
        let there = self.source.is_live() && self.columns.iter().any(|c| c.key == key);
        if self.columns.len() >= MAX_COLUMNS || there || self.source.is_live() == key.is_empty() {
            return false;
        }
        let at = at.min(self.columns.len());
        let column = TableColumn {
            key: cut(key),
            title: String::new(),
            width: width.clamp(*WIDTHS.start(), *WIDTHS.end()),
        };
        self.columns.insert(at, column);
        for r in &mut self.rows {
            r.insert(at, String::new());
        }
        true
    }

    /// Take column `at` out with its cells. False for the last one left.
    pub fn remove_column(&mut self, at: usize) -> bool {
        if self.columns.len() < 2 || at >= self.columns.len() {
            return false;
        }
        self.columns.remove(at);
        for r in &mut self.rows {
            r.remove(at);
        }
        true
    }

    /// Move column `from` to place `to`, its cells with it.
    pub fn move_column(&mut self, from: usize, to: usize) {
        let n = self.columns.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let c = self.columns.remove(from);
        self.columns.insert(to, c);
        for r in &mut self.rows {
            let cell = r.remove(from);
            r.insert(to, cell);
        }
    }

    /// An empty typed row before row `at` (or last). False if there are as many as there can
    /// be.
    pub fn insert_row(&mut self, at: usize) -> bool {
        if self.rows.len() >= MAX_ROWS {
            return false;
        }
        let at = at.min(self.rows.len());
        self.rows
            .insert(at, vec![String::new(); self.columns.len()]);
        true
    }

    pub fn remove_row(&mut self, at: usize) {
        if at < self.rows.len() {
            self.rows.remove(at);
        }
    }
}

/// Whether `s` is a date as Drift writes one, `2026-12-23`: these sort as text.
pub(crate) fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// A view's number as it sorts: whole numbers first, by value, then the rest as text.
fn number_order(n: &str) -> (bool, u64, String) {
    match n.trim().parse::<u64>() {
        Ok(v) => (false, v, String::new()),
        Err(_) => (true, 0, n.trim().to_owned()),
    }
}

impl Document {
    /// The rows the drawing gives a table of `source`, a cell for each of `keys` (empty for a
    /// key it doesn't know). None for a typed table, or a source this build doesn't fill.
    pub fn table_rows(&self, source: TableSource, keys: &[&str]) -> Vec<Vec<String>> {
        let row = |cell: &dyn Fn(&str) -> String| keys.iter().map(|k| cell(k)).collect();
        match source {
            TableSource::Sheets => self
                .listed_sheets()
                .map(|s| {
                    let shown = self.shown_revisions(s);
                    let last = shown.last();
                    row(&|key| match key {
                        "number" => s.fields.number.clone(),
                        "name" => s.name.clone(),
                        "rev" => last.map_or_else(String::new, |r| r.rev.clone()),
                        "rev_date" => last.map_or_else(String::new, |r| r.date.clone()),
                        "status" => s.fields.status.clone(),
                        "scale" => self.sheet_scale_text(s),
                        "paper" => s.paper.label(),
                        _ => String::new(),
                    })
                })
                .collect(),
            TableSource::Revisions => self
                .listed_revisions()
                .iter()
                .map(|(r, sheets)| {
                    row(&|key| match key {
                        "rev" => r.rev.clone(),
                        "date" => r.date.clone(),
                        "description" => r.description.clone(),
                        "by" => r.by.clone(),
                        "sheets" => sheets.join(", "),
                        _ => String::new(),
                    })
                })
                .collect(),
            TableSource::Views => {
                let imperial = !self.units().length.is_metric();
                let mut out = Vec::new();
                for s in self.listed_sheets() {
                    let mut views = self.placed_views(s);
                    views.sort_by_cached_key(|v| number_order(&v.number));
                    out.extend(views.iter().map(|v| {
                        row(&|key| match key {
                            "number" => v.number.clone(),
                            "name" => v.title().to_owned(),
                            "scale" => crate::sheets::scale_label(v.scale, imperial),
                            "sheet" => s.fields.number.clone(),
                            _ => String::new(),
                        })
                    }));
                }
                out
            }
            _ => Vec::new(),
        }
    }

    /// How many rows [`Self::table_rows`] gives, without making them.
    pub fn table_row_count(&self, source: TableSource) -> usize {
        match source {
            TableSource::Sheets => self.listed_sheets().count(),
            TableSource::Revisions => self.listed_revisions().len(),
            TableSource::Views => self
                .listed_sheets()
                .map(|s| {
                    let there = |p: &&crate::Viewport| self.view(p.view).is_some();
                    s.viewports.iter().filter(there).count()
                })
                .sum(),
            _ => 0,
        }
    }

    /// The sheets that tables list, in their order.
    fn listed_sheets(&self) -> impl Iterator<Item = &Sheet> {
        self.sheets().map(|(_, s)| s).filter(|s| s.listed)
    }

    /// The revisions the listed sheets show (a cloud's too), one of a kind (the same name, date and
    /// description), each with the numbers of the sheets that have it. Those of the drawing's
    /// list are in its order. If every date is one Drift writes, what only sheets have goes
    /// among them by date; else after them, in the order they are met.
    fn listed_revisions(&self) -> Vec<(crate::Revision, Vec<&str>)> {
        /// One, the sheets that have it, and its place in the drawing's list.
        type Met<'a> = (crate::Revision, Vec<&'a str>, Option<usize>);
        // (It is asked for every frame, so nothing here is looked for one by one.)
        let places: std::collections::HashMap<crate::IssueId, usize> =
            self.issues().iter().map(|(id, _)| *id).zip(0..).collect();
        let mut met: Vec<Met> = Vec::new();
        let mut seen = std::collections::HashMap::new();
        let shown: Vec<_> = self
            .listed_sheets()
            .map(|s| (s.fields.number.as_str(), self.shown_revisions(s)))
            .collect();
        for (number, rows) in &shown {
            for r in rows.iter().filter(|r| !r.is_blank()) {
                let place = r.issue.and_then(|id| places.get(&id)).copied();
                let at = *seen
                    .entry((&r.rev, &r.date, &r.description))
                    .or_insert(met.len());
                match met.get_mut(at) {
                    Some((_, on, first)) => {
                        *first = match (*first, place) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        };
                        // (A sheet's rows are met together.)
                        if on.last() != Some(number) {
                            on.push(number);
                        }
                    }
                    None => met.push((r.clone(), vec![*number], place)),
                }
            }
        }
        let dated = met.iter().all(|(r, ..)| is_iso_date(&r.date));
        let (mut out, mut own): (Vec<Met>, Vec<Met>) =
            met.into_iter().partition(|(_, _, place)| place.is_some());
        out.sort_by_key(|(_, _, place)| *place);
        if dated {
            own.sort_by(|a, b| a.0.date.cmp(&b.0.date));
        }
        for r in own {
            let later = |(o, ..): &Met| dated && o.date > r.0.date;
            let at = out.iter().position(later).unwrap_or(out.len());
            out.insert(at, r);
        }
        out.into_iter()
            .map(|(r, mut on, _)| {
                on.retain(|n| !n.trim().is_empty());
                (r, on)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Revision, View, ViewId, Viewport};

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn revision(rev: &str, date: &str, description: &str) -> Revision {
        Revision {
            rev: rev.into(),
            date: date.into(),
            description: description.into(),
            by: "CL".into(),
            issue: None,
        }
    }

    fn sheet(number: &str, name: &str, revisions: Vec<Revision>) -> Sheet {
        let mut s = Sheet::new(name);
        s.fields.number = number.into();
        s.revisions = revisions;
        s
    }

    fn view(doc: &mut Document, name: &str, scale: f64) -> ViewId {
        let crop = Bounds {
            min: V(0.0, 0.0),
            max: V(100.0, 100.0),
        };
        doc.add_view(View::new(name, crop, scale))
    }

    #[test]
    fn a_sheet_index_lists_every_listed_sheet_in_order() {
        let mut doc = Document::new();
        let a = revision("A", "2026-01-05", "First issue");
        let b = revision("B", "2026-02-01", "Doors");
        doc.add_sheet(sheet("A-100", "Cover", Vec::new()));
        let mut draft = sheet("A-999", "Draft", vec![a.clone()]);
        draft.listed = false;
        doc.add_sheet(draft);
        let plan = doc.add_sheet(sheet("A-101", "Plan", vec![a, b]));
        let keys = ["number", "name", "rev", "rev_date", "nothing"];
        let rows = |doc: &Document| doc.table_rows(TableSource::Sheets, &keys);
        assert_eq!(
            rows(&doc),
            [
                ["A-100", "Cover", "", "", ""],
                ["A-101", "Plan", "B", "2026-02-01", ""]
            ]
        );
        assert_eq!(doc.table_row_count(TableSource::Sheets), 2);
        doc.move_sheet(plan, 0);
        assert_eq!(rows(&doc)[0][0], "A-101");
        assert!(doc.table_rows(TableSource::Typed, &keys).is_empty());
        assert!(doc.table_rows(TableSource::Openings, &keys).is_empty());
    }

    #[test]
    fn a_view_list_goes_by_number_not_drawing_order() {
        let mut doc = Document::new();
        let views: Vec<ViewId> = ["Plan", "Section", "Detail"]
            .into_iter()
            .zip([50.0, 20.0, 5.0])
            .map(|(n, s)| view(&mut doc, n, s))
            .collect();
        view(&mut doc, "Nowhere", 1.0);
        let mut s = sheet("A-101", "Plans", Vec::new());
        for v in &views {
            s.viewports.push(Viewport::new(*v, V(100.0, 100.0)));
        }
        let first = doc.add_sheet(s);
        let mut s = doc.sheet(first).unwrap().clone();
        s.set_view_number(1, "10").unwrap();
        s.set_view_number(2, "A").unwrap();
        doc.set_sheet(first, s);
        let mut other = sheet("A-102", "More", Vec::new());
        other.viewports.push(Viewport::new(views[0], V(50.0, 50.0)));
        doc.add_sheet(other);
        let rows = |doc: &Document| {
            doc.table_rows(TableSource::Views, &["number", "name", "scale", "sheet"])
        };
        let want = [
            ["1", "Plan", "1:50", "A-101"],
            ["10", "Section", "1:20", "A-101"],
            ["A", "Detail", "1:5", "A-101"],
            ["1", "Plan", "1:50", "A-102"],
        ];
        assert_eq!(rows(&doc), want);
        assert_eq!(doc.table_row_count(TableSource::Views), 4);
        let mut s = doc.sheet(first).unwrap().clone();
        s.reorder_views(&[2, 1, 0]);
        doc.set_sheet(first, s);
        assert_eq!(rows(&doc), want);
    }

    #[test]
    fn a_revision_list_merges_the_same_revision_across_sheets() {
        let mut doc = Document::new();
        let a = revision("A", "2026-01-05", "First issue");
        let b = revision("B", "2026-02-01", "Doors");
        let early = revision("0", "2025-12-01", "For comment");
        let blank = revision("", "", "");
        let blank = Revision {
            by: String::new(),
            ..blank
        };
        doc.add_sheet(sheet("A-101", "Plan", vec![a.clone(), b, blank]));
        let second = doc.add_sheet(sheet("A-102", "Section", vec![early, a]));
        let rows = |doc: &Document| {
            doc.table_rows(
                TableSource::Revisions,
                &["rev", "date", "description", "sheets"],
            )
        };
        assert_eq!(
            rows(&doc),
            [
                ["0", "2025-12-01", "For comment", "A-102"],
                ["A", "2026-01-05", "First issue", "A-101, A-102"],
                ["B", "2026-02-01", "Doors", "A-101"],
            ]
        );
        assert_eq!(doc.table_row_count(TableSource::Revisions), 3);
        // One date written another way: the order they are met.
        let mut s = doc.sheet(second).unwrap().clone();
        s.revisions[0].date = "Dec 2025".into();
        doc.set_sheet(second, s);
        let order: Vec<String> = rows(&doc).into_iter().map(|r| r[0].clone()).collect();
        assert_eq!(order, ["A", "B", "0"]);
    }

    #[test]
    fn a_revision_list_goes_by_the_drawings_list() {
        use crate::Issue;
        let mut doc = Document::new();
        let own = revision("0", "2025-01-01", "For comment");
        let first = doc.add_sheet(sheet("A-101", "Plan", vec![own]));
        let second = doc.add_sheet(sheet("A-102", "Section", Vec::new()));
        let mut hidden = sheet("X-1", "Draft", Vec::new());
        hidden.listed = false;
        let hidden = doc.add_sheet(hidden);
        let mut add = |rev: &str, date: &str, on: &[crate::SheetId]| {
            let id = doc.add_issue(Issue::of(&revision(rev, date, "x")));
            for s in on {
                doc.put_issue_on(id, *s, true);
            }
        };
        add("B", "2026-02-01", &[first, second]);
        add("A", "2026-01-01", &[second, hidden]);
        add("H", "2026-03-01", &[hidden]);
        add("N", "2026-04-01", &[]);
        let rows = doc.table_rows(TableSource::Revisions, &["rev", "sheets"]);
        // (The one on no sheet, and the one only on a sheet that isn't listed, aren't there.)
        let want = [["0", "A-101"], ["B", "A-101, A-102"], ["A", "A-102"]];
        assert_eq!(rows, want);
        assert_eq!(doc.table_row_count(TableSource::Revisions), 3);
    }

    #[test]
    fn editing_a_table_keeps_it_valid() {
        let mut t = PaperTable::new(TableSource::Typed, V(20.0, 200.0));
        assert_eq!((t.columns.len(), t.rows.len()), (3, 4));
        for c in 0..3 {
            t.set_heading(c, &format!("H{c}"));
            t.set_cell(1, c, &format!("c{c}"));
        }
        assert!(t.insert_column(1, "", 5000.0));
        t.move_column(0, 3);
        assert!(t.remove_column(0));
        let heads: Vec<&str> = (0..3).map(|c| t.heading(c)).collect();
        assert_eq!(heads, ["H1", "H2", "H0"]);
        assert_eq!(t.rows[1], ["c1", "c2", "c0"]);
        t.set_cell(0, 0, &"é".repeat(MAX_TEXT + 50));
        assert_eq!(t.rows[0][0].chars().count(), MAX_TEXT);
        t.set_width(0, 0.0);
        assert_eq!(t.columns[0].width, 2.0);
        assert!(t.insert_row(99) && t.rows.len() == 5);
        t.remove_row(0);
        assert!(t.is_valid());
        assert!(t.remove_column(0) && t.remove_column(0) && !t.remove_column(0));
        while t.columns.len() < MAX_COLUMNS {
            assert!(t.insert_column(0, "", 10.0));
        }
        assert!(!t.insert_column(0, "", 10.0));
        assert!(t.is_valid());
        // One the drawing fills: each of its columns once, and no other.
        t.set_source(TableSource::Sheets);
        assert_eq!(t.title, "Sheet index");
        assert_eq!((t.columns.len(), t.rows.len()), (4, 0));
        assert!(!t.insert_column(0, "name", 10.0) && !t.insert_column(0, "", 10.0));
        assert!(t.insert_column(4, "scale", 10.0));
        assert_eq!(t.heading(4), "Scale");
        // Its own title stays with another source; the source's goes.
        t.set_source(TableSource::Views);
        assert_eq!(t.title, "View list");
        t.set_title("Drawings");
        t.set_source(TableSource::Typed);
        assert_eq!(t.title, "Drawings");
        assert!(t.is_valid());
        t.rows[0].pop();
        assert_eq!(t.fault(), Some("rows"));
    }
}
