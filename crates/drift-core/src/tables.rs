//! Tables on a sheet's paper ([`PaperTable`]): typed by hand, or filled from the drawing (a
//! sheet index, a revision list, a view list), with rows of their own after those.
//!
//! What a table holds is where it is, what fills it, and its columns; the rows the drawing
//! gives are worked out each time it is drawn ([`Document::table_rows`]) and never kept.

use std::collections::BTreeMap;

use glam::DVec2;

use crate::openings::{FamilyKind, OpeningId, mark_order, marks_text};
use crate::sheet_annotations::PAPER_REACH;
use crate::{Document, Sheet};

/// What the key of a sheet index's column of a custom field begins with: `field:Phase`.
pub const FIELD_COLUMN: &str = "field:";

/// The most a table can have (a file with more is refused).
pub const MAX_COLUMNS: usize = 40;
pub const MAX_ROWS: usize = 1_000;
/// The most characters in a title, a heading or a cell: longer text is cut as it is put in.
pub const MAX_TEXT: usize = 2_000;
/// How wide a column can be, and how high a table's text (paper mm).
pub const WIDTHS: std::ops::RangeInclusive<f64> = 2.0..=1_000.0;
pub const HEIGHTS: std::ops::RangeInclusive<f64> = 0.5..=100.0;

/// What a table's rows come from.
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
    /// Legends: what the views draw, each beside a sample ([`crate::legends`]).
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
    /// Them all in the order they are offered: lists, schedules, legends, and one typed by hand.
    pub const OFFERED: [&'static [TableSource]; 4] = [
        &[
            TableSource::Sheets,
            TableSource::Revisions,
            TableSource::Views,
        ],
        &[
            TableSource::Openings,
            TableSource::Blocks,
            TableSource::Areas,
        ],
        &[
            TableSource::Keynotes,
            TableSource::Patterns,
            TableSource::LineTypes,
            TableSource::Layers,
            TableSource::BlockTypes,
        ],
        &[TableSource::Typed],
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

    /// Whether the drawing fills it.
    pub fn is_live(self) -> bool {
        self != TableSource::Typed
    }

    /// Whether it is a legend: what the views draw, each beside a sample.
    pub fn is_legend(self) -> bool {
        use TableSource as T;
        matches!(self, T::Patterns | T::LineTypes | T::Layers | T::BlockTypes)
    }

    /// Whose things it can list; the first until another is picked.
    pub fn shows(self) -> &'static [Shows] {
        match self {
            TableSource::Keynotes => &Shows::ALL,
            _ if self.is_legend() => &[Shows::Sheet, Shows::Sheets],
            _ => &[Shows::Sheet],
        }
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
            TableSource::Openings => &[
                ("mark", "Mark", 35.0),
                ("type", "Type", 65.0),
                ("leaf", "Leaf", 22.0),
                ("width", "Cut width", 27.0),
                ("height", "Cut height", 28.0),
                ("count", "Count", 23.0),
                ("kind", "Kind", 22.0),
                ("sill", "Sill", 22.0),
                ("head", "Head", 22.0),
            ],
            TableSource::Blocks => &[
                ("block", "Block", 60.0),
                ("type", "Type", 50.0),
                ("count", "Count", 23.0),
            ],
            TableSource::Areas => &[
                ("number", "No.", 20.0),
                ("name", "Room", 70.0),
                ("area", "Area", 30.0),
            ],
            TableSource::Keynotes => &[
                ("key", "Key", 25.0),
                ("text", "Keynote", 110.0),
                ("group", "Group", 40.0),
            ],
            TableSource::Patterns => &[
                ("swatch", "Pattern", 20.0),
                ("description", "Description", 60.0),
                ("name", "Name", 35.0),
            ],
            TableSource::LineTypes => &[
                ("swatch", "Line", 40.0),
                ("description", "Description", 60.0),
                ("name", "Line type", 30.0),
            ],
            TableSource::Layers => &[
                ("swatch", "Line", 40.0),
                ("description", "Description", 60.0),
                ("name", "Layer", 40.0),
            ],
            TableSource::BlockTypes => &[
                ("swatch", "Symbol", 25.0),
                ("description", "Description", 60.0),
                ("block", "Block", 45.0),
                ("type", "Type", 40.0),
            ],
            TableSource::Typed => &[],
        }
    }

    /// The columns a new table of it starts with.
    fn first_columns(self) -> &'static [OfferedColumn] {
        let all = self.columns();
        match self {
            TableSource::Sheets => all.get(..4).unwrap_or(all),
            TableSource::Openings => all.get(..6).unwrap_or(all),
            TableSource::Keynotes => all.get(..2).unwrap_or(all),
            _ if self.is_legend() => all.get(..2).unwrap_or(all),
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

/// Which openings an opening schedule lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OpeningsShown {
    #[default]
    All,
    Doors,
    Windows,
}

impl OpeningsShown {
    pub const ALL: [OpeningsShown; 3] = [
        OpeningsShown::All,
        OpeningsShown::Doors,
        OpeningsShown::Windows,
    ];

    pub fn key(self) -> &'static str {
        match self {
            OpeningsShown::All => "all",
            OpeningsShown::Doors => "doors",
            OpeningsShown::Windows => "windows",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            OpeningsShown::All => "All openings",
            OpeningsShown::Doors => "Doors",
            OpeningsShown::Windows => "Windows",
        }
    }

    fn has(self, o: &crate::Opening) -> bool {
        match self {
            OpeningsShown::All => true,
            OpeningsShown::Doors => o.kind() == FamilyKind::Door,
            OpeningsShown::Windows => o.kind() == FamilyKind::Window,
        }
    }
}

/// Whose things a table lists that lists what is used: its own sheet's, those of every sheet in
/// the index too, or all there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shows {
    #[default]
    Sheet,
    Sheets,
    All,
}

impl Shows {
    pub const ALL: [Shows; 3] = [Shows::Sheet, Shows::Sheets, Shows::All];

    pub fn key(self) -> &'static str {
        match self {
            Shows::Sheet => "sheet",
            Shows::Sheets => "sheets",
            Shows::All => "all",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Shows::Sheet => "This sheet",
            Shows::Sheets => "All sheets",
            Shows::All => "The whole list",
        }
    }
}

/// What a table's rows are worked out from besides the drawing: the sheet it is on, as it is
/// being drawn, which of the drawing's sheets that is, and what `area` gives for a room's area
/// (mm²).
#[derive(Clone, Copy)]
pub struct TableOn<'a> {
    pub sheet: Option<&'a Sheet>,
    pub id: Option<crate::SheetId>,
    pub area: &'a dyn Fn(crate::TagHost) -> Option<f64>,
}

impl Default for TableOn<'_> {
    fn default() -> Self {
        Self {
            sheet: None,
            id: None,
            area: &|_| None,
        }
    }
}

/// A row the drawing gives a table: a cell for each of its columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableRow {
    pub cells: Vec<String>,
    pub kind: RowKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowKind {
    #[default]
    Plain,
    /// The total of those above it.
    Total,
    /// Its first cell is written across all of it: a group's name.
    Across,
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
    /// An opening schedule's: which it lists, and whether each has a row of its own.
    pub openings: OpeningsShown,
    pub each: bool,
    /// Whose things a list of keynotes or a legend has ([`TableSource::shows`]).
    pub shows: Shows,
    /// A legend's order, and the rows it leaves out.
    pub legend: crate::LegendSet,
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
            openings: OpeningsShown::All,
            each: false,
            shows: Shows::Sheet,
            legend: crate::LegendSet::default(),
        };
        t.set_source(source);
        t
    }

    /// The title it has until it is given one: what it is.
    fn usual_title(&self) -> &'static str {
        match (self.source, self.openings) {
            (TableSource::Typed, _) => "",
            (TableSource::Openings, OpeningsShown::Doors) => "Door schedule",
            (TableSource::Openings, OpeningsShown::Windows) => "Window schedule",
            (live, _) => live.label(),
        }
    }

    /// List `shown` in an opening schedule; a title that only said what it was follows.
    pub fn show_openings(&mut self, shown: OpeningsShown) {
        let untitled = self.title == self.usual_title();
        self.openings = shown;
        if untitled {
            self.title = self.usual_title().to_owned();
        }
    }

    /// Fill it from `source` instead: its columns, its typed rows and a title that was only
    /// the old source's name start afresh.
    pub fn set_source(&mut self, source: TableSource) {
        let untitled = self.title.is_empty() || self.title == self.usual_title();
        self.source = source;
        (self.openings, self.each) = (OpeningsShown::All, false);
        (self.shows, self.legend) = (Shows::Sheet, crate::LegendSet::default());
        if untitled {
            self.title = self.usual_title().to_owned();
        }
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
        let own = || c.key.strip_prefix(FIELD_COLUMN).unwrap_or(&c.key);
        offered.map_or_else(own, |(_, heading, _)| heading)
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

    /// Add a column of the drawing's custom field `name` to a sheet index, headed by it.
    pub fn insert_field_column(&mut self, name: &str) -> bool {
        let added = self.source == TableSource::Sheets
            && self.insert_column(usize::MAX, &format!("{FIELD_COLUMN}{name}"), 35.0);
        if let Some(c) = self.columns.last_mut().filter(|_| added) {
            c.title = cut(name);
        }
        added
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
pub fn number_order(n: &str) -> (bool, u64, String) {
    match n.trim().parse::<u64>() {
        Ok(v) => (false, v, String::new()),
        Err(_) => (true, 0, n.trim().to_owned()),
    }
}

/// What openings on one row of a schedule share: their kind, family, type and sizes, these to a
/// hundredth of a millimetre (a dimension holds a width to less than that, and they read alike),
/// and their sill where the schedule says it.
type OpeningRow<'a> = (
    FamilyKind,
    &'a str,
    &'a str,
    [i64; 3],
    Option<i64>,
    Option<OpeningId>,
);

impl Document {
    /// The cells of the rows the drawing gives table `t`, on no sheet in particular
    /// ([`Self::rows_on`]).
    pub fn rows_of(&self, t: &PaperTable) -> Vec<Vec<String>> {
        let rows = self.rows_on(t, &TableOn::default());
        rows.into_iter().map(|r| r.cells).collect()
    }

    /// The rows the drawing gives table `t`, a cell for each of its columns (see
    /// [`Self::table_rows`]), where it is `on`.
    pub fn rows_on(&self, t: &PaperTable, on: &TableOn) -> Vec<TableRow> {
        let keys: Vec<&str> = t.columns.iter().map(|c| c.key.as_str()).collect();
        let cells = match t.source {
            TableSource::Openings => self.opening_rows(t.openings, t.each, &keys),
            TableSource::Areas => self.room_rows(&keys, on.area),
            TableSource::Keynotes => return self.keynote_rows(t, on, &keys),
            source => self.table_rows(source, &keys),
        };
        let total = self.total_row_of(t);
        let row = |(k, cells): (usize, Vec<String>)| TableRow {
            cells,
            kind: if total == Some(k) {
                RowKind::Total
            } else {
                RowKind::Plain
            },
        };
        cells.into_iter().enumerate().map(row).collect()
    }

    /// How many rows [`Self::rows_on`] gives, without making them.
    pub fn row_count_on(&self, t: &PaperTable, on: &TableOn) -> usize {
        match t.source {
            TableSource::Openings => {
                let keys: Vec<&str> = t.columns.iter().map(|c| c.key.as_str()).collect();
                self.opening_groups(t.openings, t.each, &keys).len()
            }
            TableSource::Areas => self.rooms().len() + usize::from(self.total_row_of(t).is_some()),
            TableSource::Keynotes => self.rows_on(t, on).len(),
            source => self.table_row_count(source),
        }
    }

    /// Which row of table `t`, of those the drawing gives it, is the total: an area schedule's
    /// last, where it has a column for areas.
    fn total_row_of(&self, t: &PaperTable) -> Option<usize> {
        let areas = t.source == TableSource::Areas && t.columns.iter().any(|c| c.key == "area");
        (areas && self.rooms().len() > 0).then_some(self.rooms().len())
    }

    /// A keynote list's rows, by key; under their groups' names if any has one and there is no
    /// column for it, those with none first. No more than a table can have: the last says how
    /// many are left out.
    fn keynote_rows(&self, t: &PaperTable, on: &TableOn, keys: &[&str]) -> Vec<TableRow> {
        let shown = self.keynotes_shown(t.shows, on);
        let mut all: Vec<&crate::Keynote> =
            shown.iter().filter_map(|id| self.keynote(*id)).collect();
        all.sort_by_cached_key(|k| crate::keynotes::key_order(&k.key));
        let headed = !keys.contains(&"group") && all.iter().any(|k| !k.group.is_empty());
        if headed {
            all.sort_by_cached_key(|k| crate::keynotes::key_order(&k.group));
        }
        let across = |text: String| {
            let mut cells = vec![String::new(); keys.len()];
            if let Some(first) = cells.first_mut() {
                *first = text;
            }
            TableRow {
                cells,
                kind: RowKind::Across,
            }
        };
        let mut rows: Vec<TableRow> = Vec::new();
        let mut group = String::new();
        for (n, k) in all.iter().enumerate() {
            let named = headed && crate::keynotes::folded(&k.group) != group;
            if rows.len() + usize::from(named) + 1 >= MAX_ROWS && n + 1 < all.len() {
                rows.push(across(format!("\u{2026} and {} more", all.len() - n)));
                break;
            }
            if named {
                group = crate::keynotes::folded(&k.group);
                rows.push(across(k.group.clone()));
            }
            let cell = |key: &&str| match *key {
                "key" => k.key.clone(),
                "text" => k.text.clone(),
                "group" => k.group.clone(),
                _ => String::new(),
            };
            rows.push(TableRow {
                cells: keys.iter().map(cell).collect(),
                kind: RowKind::Plain,
            });
        }
        rows
    }

    /// An area schedule's rows: a room to each, then their total.
    fn room_rows(
        &self,
        keys: &[&str],
        area: &dyn Fn(crate::TagHost) -> Option<f64>,
    ) -> Vec<Vec<String>> {
        let rooms = self.rooms_in_order();
        let areas = rooms.iter().map(|(id, _)| area(crate::TagHost::Room(*id)));
        let areas: Vec<Option<f64>> = areas.collect();
        let mut rows: Vec<Vec<String>> = rooms
            .iter()
            .zip(&areas)
            .map(|((_, r), area)| {
                let cell = |key: &&str| match *key {
                    "number" => r.number.clone(),
                    "name" => r.name.clone(),
                    "area" => self.room_area_text(*area),
                    _ => String::new(),
                };
                keys.iter().map(cell).collect()
            })
            .collect();
        if !rows.is_empty() && keys.contains(&"area") {
            let known: Vec<f64> = areas.iter().flatten().copied().collect();
            let total = (!known.is_empty()).then(|| known.iter().sum());
            // ("Total" goes in the first column there is room for it in.)
            let word = keys.iter().position(|k| *k != "area");
            let cell = |(k, key): (usize, &&str)| match *key {
                "area" => self.room_area_text(total),
                _ if Some(k) == word => "Total".to_owned(),
                _ => String::new(),
            };
            rows.push(keys.iter().enumerate().map(cell).collect());
        }
        rows
    }

    /// The openings of a schedule, those on one row together: doors, then windows, then the
    /// rest, by their marks. Those at different heights share a row until a column of `keys`
    /// says how high they are.
    fn opening_groups(
        &self,
        shown: OpeningsShown,
        each: bool,
        keys: &[&str],
    ) -> Vec<Vec<&crate::Opening>> {
        let by_sill = keys.iter().any(|k| matches!(*k, "sill" | "head"));
        // (To a millionth first: an odd eighth of an inch is right between two hundredths, and
        // what is worked out to be one falls a hair to either side.)
        let size = |v: f64| ((v * 1e6).round() / 1e4).round() as i64;
        let mut rows: BTreeMap<OpeningRow, Vec<&crate::Opening>> = BTreeMap::new();
        for (id, o) in self.openings().filter(|(_, o)| shown.has(o)) {
            let (family, type_name) = match &o.symbol {
                crate::Symbol::Library { family, type_name } => {
                    (family.as_str(), type_name.as_str())
                }
                crate::Symbol::Void => ("", ""),
            };
            let sizes = [size(o.leaf), size(o.width), size(o.height)];
            let sill = o.sill_height().filter(|_| by_sill).map(size);
            let row = (o.kind(), family, type_name, sizes, sill, each.then_some(id));
            rows.entry(row).or_default().push(o);
        }
        let mut rows: Vec<Vec<&crate::Opening>> = rows.into_values().collect();
        let mark = |o: &crate::Opening| {
            let m = o.mark.as_deref();
            (
                m.is_none(),
                m.map(mark_order).map(|(a, n, m)| (a, n, m.to_owned())),
            )
        };
        // (What has no mark goes after what has, in the order of its type.)
        rows.sort_by_cached_key(|row| {
            let first = row.iter().map(|o| mark(o)).min();
            (row.first().map(|o| o.kind()), first)
        });
        rows
    }

    /// What a schedule or a tag writes of an opening for `key`: empty for what it hasn't got.
    pub fn opening_cell(&self, o: &crate::Opening, key: &str) -> String {
        let size = |v: f64| {
            if v > 0.0 {
                self.units().format_length(v)
            } else {
                String::new()
            }
        };
        match key {
            "mark" => o.mark.clone().unwrap_or_default(),
            "type" => o.type_text(),
            // (Only a door or a window has something in it.)
            "leaf" if o.kind() == FamilyKind::Opening => String::new(),
            "leaf" => size(o.leaf),
            "width" => size(o.width),
            "height" => size(o.height),
            // (On the floor is a height too.)
            "sill" => o
                .sill_height()
                .map(|v| self.units().format_length(v))
                .unwrap_or_default(),
            "head" => o.head_height().map(size).unwrap_or_default(),
            "kind" => o.kind().label().to_owned(),
            _ => String::new(),
        }
    }

    fn opening_rows(&self, shown: OpeningsShown, each: bool, keys: &[&str]) -> Vec<Vec<String>> {
        let cell = |row: &[&crate::Opening], key: &str| match (key, row.first()) {
            (_, None) => String::new(),
            ("mark", _) => marks_text(row.iter().filter_map(|o| o.mark.as_deref())),
            ("count", _) => row.len().to_string(),
            (_, Some(o)) => self.opening_cell(o, key),
        };
        self.opening_groups(shown, each, keys)
            .iter()
            .map(|row| keys.iter().map(|k| cell(row, k)).collect())
            .collect()
    }

    /// The copies of each block, those of one type together, and those of them with values of
    /// their own apart: (the block, its type, whether changed) and how many.
    fn block_groups(&self) -> BTreeMap<(crate::BlockId, Option<u32>, bool), usize> {
        let mut out = BTreeMap::new();
        for (_, i) in self.instances() {
            if let Some(b) = self.block(i.block) {
                let row = (i.block, b.type_of(i.set), b.has_own_values(i.set));
                *out.entry(row).or_insert(0) += 1;
            }
        }
        out
    }

    fn block_rows(&self, keys: &[&str]) -> Vec<Vec<String>> {
        let mut rows: Vec<_> = self
            .block_groups()
            .into_iter()
            .filter_map(|((id, of, own), n)| {
                let b = self.block(id)?;
                let of = of.and_then(|t| b.sets.get(&t));
                // (By name, then as its types are listed, copies of none of them last.)
                let order = (
                    b.name.to_lowercase(),
                    of.is_none(),
                    of.map(|t| t.order),
                    own,
                );
                let name = match of {
                    Some(t) => t.name.as_str(),
                    None if b.types().is_empty() => "",
                    None => "No type",
                };
                let name = match (own, name) {
                    (false, name) => name.to_owned(),
                    (true, "") => "Changed".to_owned(),
                    (true, name) => format!("{name} \u{b7} changed"),
                };
                Some((order, b.name.as_str(), name, n))
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows.iter()
            .map(|(_, block, name, n)| {
                let cell = |key: &&str| match *key {
                    "block" => (*block).to_owned(),
                    "type" => name.clone(),
                    "count" => n.to_string(),
                    _ => String::new(),
                };
                keys.iter().map(cell).collect()
            })
            .collect()
    }

    /// The rows the drawing gives a table of `source`, a cell for each of `keys` (empty for a
    /// key it doesn't know). None for a typed table, or for a legend, whose rows are found with the
    /// drawing's areas.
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
                        _ => key
                            .strip_prefix(FIELD_COLUMN)
                            .and_then(|name| self.project().custom_text(s, name))
                            .unwrap_or_default(),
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
            TableSource::Openings => self.opening_rows(OpeningsShown::All, false, keys),
            TableSource::Blocks => self.block_rows(keys),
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
            TableSource::Openings => self.opening_groups(OpeningsShown::All, false, &[]).len(),
            TableSource::Blocks => self.block_groups().len(),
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
    fn a_custom_field_is_a_column_of_the_sheet_index() {
        let mut doc = Document::new();
        let mut project = doc.project().clone();
        project.custom.push(crate::CustomField {
            name: "Phase".into(),
            value: "2".into(),
        });
        doc.set_project(project);
        doc.add_sheet(sheet("A-100", "Cover", Vec::new()));
        let mut own = sheet("A-101", "Plan", Vec::new());
        own.custom.insert("Phase".into(), "3".into());
        own.custom.insert("Gone".into(), "x".into());
        doc.add_sheet(own);
        let mut t = PaperTable::new(TableSource::Sheets, V(0.0, 0.0));
        assert!(t.insert_field_column("Phase") && !t.insert_field_column("Phase"));
        let last = t.columns.len() - 1;
        assert_eq!(t.heading(last), "Phase");
        let cells = doc.rows_of(&t);
        let phases: Vec<&str> = cells.iter().map(|r| r[last].as_str()).collect();
        assert_eq!(phases, ["2", "3"]);
        let keys = ["field:Gone", "field:"];
        assert_eq!(doc.table_rows(TableSource::Sheets, &keys)[1], ["", ""]);
        // (No other table has them.)
        let mut t = PaperTable::new(TableSource::Views, V(0.0, 0.0));
        assert!(!t.insert_field_column("Phase"));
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
        assert!(doc.table_rows(TableSource::Patterns, &keys).is_empty());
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

    /// A straight wall 20 m long.
    fn wall(doc: &mut Document) -> crate::WallId {
        let (a, b) = (doc.add_point(V(0.0, 0.0)), doc.add_point(V(20_000.0, 0.0)));
        let line = doc.add_line(a, b).unwrap();
        let path = crate::Path {
            curves: vec![line],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        doc.add_wall(crate::Wall::new(path, 150.0, crate::LayerId::DEFAULT))
            .unwrap()
    }

    fn opening(wall: crate::WallId, family: &str, of: &str, leaf: f64) -> crate::Opening {
        let mut o = crate::Opening::new(wall, 0, leaf + 50.0);
        (o.leaf, o.height) = (leaf, 2075.0);
        o.symbol = crate::Symbol::Library {
            family: family.into(),
            type_name: of.into(),
        };
        o
    }

    const OPENING_KEYS: [&str; 4] = ["mark", "type", "width", "count"];

    #[test]
    fn the_door_schedule_counts_openings_by_type() {
        let mut doc = Document::new();
        let w = wall(&mut doc);
        assert_eq!(
            doc.row_count_on(
                &PaperTable::new(TableSource::Openings, V(0.0, 0.0)),
                &TableOn::default()
            ),
            0
        );
        let single = |leaf: f64| opening(w, "door.single", "900 × 2040", leaf);
        let mut ids = Vec::new();
        for o in [
            single(900.0),
            opening(w, "window.casement", "", 600.0),
            single(900.0),
            // (Held to a width by a dimension, near enough: it reads the same.)
            single(900.0 + 1e-9),
            // One made wider since keeps its type's name, and has a row of its own.
            single(1000.0),
            single(900.0),
            crate::Opening::new(w, 0, 1200.0),
        ] {
            ids.push(doc.add_opening(o).unwrap());
        }
        let marks: Vec<&str> = doc
            .openings()
            .map(|(_, o)| o.mark.as_deref().unwrap())
            .collect();
        assert_eq!(marks, ["D01", "W01", "D02", "D03", "D04", "D05", "O01"]);
        let mut t = PaperTable::new(TableSource::Openings, V(0.0, 0.0));
        let rows = |doc: &Document, t: &PaperTable| {
            let rows = doc.opening_rows(t.openings, t.each, &OPENING_KEYS);
            assert_eq!(rows.len(), doc.row_count_on(t, &TableOn::default()));
            assert_eq!(rows.len(), doc.rows_of(t).len());
            rows
        };
        assert_eq!(
            rows(&doc, &t),
            [
                ["D01–D03, D05", "Single Swing – 900 × 2040", "950", "4"],
                ["D04", "Single Swing – 900 × 2040", "1050", "1"],
                ["W01", "Casement", "650", "1"],
                ["O01", "Opening", "1200", "1"],
            ]
        );
        // Doors alone, or windows; and a title nobody typed says which.
        assert_eq!(t.title, "Opening schedule");
        t.show_openings(OpeningsShown::Doors);
        assert_eq!(
            (t.title.as_str(), rows(&doc, &t).len()),
            ("Door schedule", 2)
        );
        t.each = true;
        let each: Vec<String> = rows(&doc, &t).into_iter().map(|r| r[0].clone()).collect();
        assert_eq!(each, ["D01", "D02", "D03", "D04", "D05"]);
        t.set_title("Doors, level 1");
        t.show_openings(OpeningsShown::Windows);
        assert_eq!(
            (t.title.as_str(), rows(&doc, &t).len()),
            ("Doors, level 1", 1)
        );
        // Marks sort by their number, and one two openings share is listed once.
        for (id, m) in [(ids[0], "D100"), (ids[2], "D9"), (ids[3], "D9")] {
            let mut o = doc.opening(id).unwrap().clone();
            o.mark = Some(m.into());
            doc.set_opening(id, o).unwrap();
        }
        t = PaperTable::new(TableSource::Openings, V(0.0, 0.0));
        assert_eq!(rows(&doc, &t)[1][0], "D05, D9, D100");
        assert_eq!(rows(&doc, &t)[1][3], "4");
        assert_eq!(doc.next_mark(FamilyKind::Door), "D101");
        // Two at an odd eighth of an inch, worked out differently, are of one size.
        for leaf in [841.375, 841.374_999_999_999_9] {
            let mut o = single(leaf);
            o.width = 892.175;
            doc.add_opening(o).unwrap();
        }
        assert_eq!(rows(&doc, &t).last().unwrap()[0], "O01");
        assert!(rows(&doc, &t).iter().any(|r| r[0] == "D101, D102"));
    }

    #[test]
    fn a_schedule_says_sills_and_heads_when_asked() {
        let mut doc = Document::new();
        let w = wall(&mut doc);
        let window = |sill: Option<f64>| crate::Opening {
            sill: sill.map(Into::into),
            ..opening(w, "window.casement", "", 600.0)
        };
        for o in [
            opening(w, "door.single", "", 900.0),
            window(Some(900.0)),
            window(Some(1200.0)),
            window(None),
            // Of no known height.
            crate::Opening::new(w, 0, 1200.0),
        ] {
            doc.add_opening(o).unwrap();
        }
        // Not among the columns a schedule starts with, and then heights part no rows.
        let mut t = PaperTable::new(TableSource::Openings, V(0.0, 0.0));
        assert!(t.columns.iter().all(|c| c.key != "sill" && c.key != "head"));
        assert_eq!(doc.rows_of(&t).len(), 3);
        assert_eq!(doc.row_count_on(&t, &TableOn::default()), 3);
        while t.columns.len() > 1 {
            t.remove_column(1);
        }
        assert!(t.insert_column(1, "sill", 20.0) && t.insert_column(2, "head", 20.0));
        assert_eq!((t.heading(1), t.heading(2)), ("Sill", "Head"));
        assert_eq!(
            doc.rows_of(&t),
            [
                ["D01", "0", "2075"],
                ["W01", "900", "2975"],
                ["W02", "1200", "3275"],
                ["W03", "", ""],
                ["O01", "0", ""],
            ]
        );
        assert_eq!(doc.row_count_on(&t, &TableOn::default()), 5);
    }

    #[test]
    fn marks_are_given_kept_and_written_in_runs() {
        let mut doc = Document::new();
        let w = wall(&mut doc);
        let door = || opening(w, "door.single", "", 900.0);
        let first = doc.add_opening(door()).unwrap();
        // A copy has the next; one cut and pasted has its own back.
        let was = doc.opening(first).unwrap().clone();
        let copy = doc.add_opening(was.clone()).unwrap();
        assert_eq!(doc.opening(copy).unwrap().mark.as_deref(), Some("D02"));
        doc.remove_opening(first);
        let back = doc.add_opening(was).unwrap();
        assert_eq!(doc.opening(back).unwrap().mark.as_deref(), Some("D01"));
        // From before there were marks: none until they are asked for, then the oldest first.
        for id in [copy, back] {
            let mut o = doc.opening(id).unwrap().clone();
            o.mark = None;
            doc.set_opening(id, o).unwrap();
        }
        assert_eq!(doc.unmarked_openings(), 2);
        let t = PaperTable::new(TableSource::Openings, V(0.0, 0.0));
        assert_eq!(doc.rows_of(&t)[0][0], "");
        let sheet = doc.add_sheet(Sheet::new("A-101"));
        let t = crate::SheetAnnotation::Table(t);
        doc.add_sheet_annotation(sheet, t).unwrap();
        assert_eq!(doc.unmarked_openings(), 0);
        assert_eq!(doc.opening(copy).unwrap().mark.as_deref(), Some("D01"));
        for (marks, text) in [
            (vec!["D02", "D01"], "D01, D02"),
            (vec!["D03", "D01", "D02", "W01"], "D01–D03, W01"),
            (vec!["A", "B", "", "2", "3", "4"], ", 2–4, A, B"),
            (vec!["D99", "D100", "D98"], "D98–D100"),
        ] {
            assert_eq!(marks_text(marks), text);
        }
        let long = "x".repeat(crate::openings::MARK_LENGTH + 1);
        for bad in ["", "  ", "\n", &long] {
            assert_eq!(crate::openings::checked_mark(bad), None);
        }
        assert_eq!(
            crate::openings::checked_mark(" D-1\t").as_deref(),
            Some("D-1")
        );
    }

    #[test]
    fn the_block_schedule_counts_copies_by_type() {
        let mut doc = Document::new();
        let set = |name: &str, order: u32, base: Option<u32>| crate::ValueSet {
            name: name.into(),
            order,
            base,
            values: [(crate::VariableId(1), "5".to_owned())].into(),
            ..Default::default()
        };
        let bed = doc.add_block(crate::Block {
            name: "bed".into(),
            sets: [
                (1, set("Twin", 1, None)),
                (2, set("Queen", 0, None)),
                (3, set("", 0, Some(2))),
                (4, set("", 0, Some(2))),
            ]
            .into(),
            ..Default::default()
        });
        let sofa = doc.add_block(crate::Block {
            name: "Armchair".into(),
            ..Default::default()
        });
        doc.add_block(crate::Block {
            name: "Unused".into(),
            ..Default::default()
        });
        for (block, set) in [
            (bed, 1),
            (bed, 2),
            (sofa, 0),
            (bed, 2),
            (bed, 3),
            (bed, 4),
            (bed, 0),
        ] {
            let mut i = crate::Instance::new(block, V(0.0, 0.0));
            i.set = set;
            doc.add_instance(i).unwrap();
        }
        let t = PaperTable::new(TableSource::Blocks, V(0.0, 0.0));
        assert_eq!(
            doc.rows_of(&t),
            [
                ["Armchair", "", "1"],
                ["bed", "Queen", "2"],
                ["bed", "Queen · changed", "2"],
                ["bed", "Twin", "1"],
                ["bed", "No type", "1"],
            ]
        );
        assert_eq!(doc.row_count_on(&t, &TableOn::default()), 5);
    }

    #[test]
    fn the_area_schedule_totals_the_rooms() {
        use crate::{Room, TagHost};
        let mut doc = Document::new();
        let mut room = |number: &str, name: &str| {
            doc.add_room(Room {
                name: name.into(),
                number: number.into(),
                ..Default::default()
            })
        };
        let hall = room("10", "Hall");
        let store = room("", "Store");
        let kitchen = room("2", "Kitchen");
        let lost = room("3", "Larder");
        let area = |h: TagHost| match h {
            TagHost::Room(r) if r == hall => Some(12_346_000.0),
            TagHost::Room(r) if r == store => Some(1_004_000.0),
            TagHost::Room(r) if r == kitchen => Some(20_000_000.0),
            _ => None,
        };
        let mut t = PaperTable::new(TableSource::Areas, crate::DVec2::ZERO);
        // By number, not as text; a room with no area has a dash and adds nothing. The total is
        // of the areas, not of what they are rounded to.
        let on = TableOn {
            area: &area,
            ..TableOn::default()
        };
        let cells = |t: &PaperTable| {
            let rows = doc.rows_on(t, &on);
            rows.into_iter().map(|r| r.cells).collect::<Vec<_>>()
        };
        let rows = cells(&t);
        let want = [
            ["2", "Kitchen", "20 m²"],
            ["3", "Larder", "–"],
            ["10", "Hall", "12.35 m²"],
            ["", "Store", "1 m²"],
            ["Total", "", "33.35 m²"],
        ];
        assert_eq!(rows, want);
        assert_eq!(doc.total_row_of(&t), Some(4));
        assert_eq!(doc.row_count_on(&t, &TableOn::default()), rows.len());
        assert_eq!(doc.rows_of(&t)[4][2], "–", "none is known");
        // With no areas in it there is nothing to total.
        t.columns.retain(|c| c.key != "area");
        assert_eq!(cells(&t).len(), 4);
        assert_eq!(
            (
                doc.row_count_on(&t, &TableOn::default()),
                doc.total_row_of(&t)
            ),
            (4, None)
        );
        for r in [hall, store, kitchen, lost] {
            doc.remove_room(r);
        }
        let t = PaperTable::new(TableSource::Areas, crate::DVec2::ZERO);
        assert_eq!(
            (
                doc.rows_of(&t).len(),
                doc.row_count_on(&t, &TableOn::default())
            ),
            (0, 0)
        );
    }

    /// A drawing with keynotes `(key, text, group)`, by key.
    fn with_keynotes(all: &[(&str, &str, &str)]) -> (Document, BTreeMap<String, crate::KeynoteId>) {
        let mut doc = Document::new();
        let mut ids = BTreeMap::new();
        for (key, text, group) in all {
            let k = crate::Keynote {
                key: (*key).into(),
                text: (*text).into(),
                group: (*group).into(),
            };
            ids.insert((*key).to_owned(), doc.add_keynote(&k).unwrap());
        }
        (doc, ids)
    }

    fn writing(text: &str, keynote: Option<crate::KeynoteId>) -> crate::SheetAnnotation {
        let mut a = crate::SheetAnnotation::note(text, V(10.0, 10.0));
        if let crate::SheetAnnotation::Note { keynote: k, .. } = &mut a {
            *k = keynote;
        }
        a
    }

    #[test]
    fn the_keynote_legend_lists_only_keys_used_on_the_sheet() {
        let (mut doc, ids) = with_keynotes(&[
            ("A10", "Ten", ""),
            ("A2", "Two", ""),
            ("B1", "Elsewhere", ""),
            ("C1", "Draft", ""),
            ("D1", "Unused", ""),
        ]);
        let first = doc.add_sheet(sheet("A-101", "Plan", Vec::new()));
        let second = doc.add_sheet(sheet("A-102", "Section", Vec::new()));
        let mut draft = sheet("A-999", "Draft", Vec::new());
        draft.listed = false;
        let draft = doc.add_sheet(draft);
        for (on, text, key) in [
            (first, "{keynote}", "A10"),
            (first, "{keynote_text} TYP.", "A2"),
            (first, "{keynote|-}", "A2"),
            // (It names one and doesn't write it.)
            (first, "SEE PLAN", "D1"),
            (second, "{keynote}", "B1"),
            (draft, "{keynote}", "C1"),
        ] {
            let a = writing(text, Some(ids[key]));
            doc.add_sheet_annotation(on, a).unwrap();
        }
        let mut t = PaperTable::new(TableSource::Keynotes, V(0.0, 0.0));
        assert_eq!(t.title, "Keynotes");
        let keys = |t: &PaperTable, id| {
            let on = TableOn {
                sheet: doc.sheet(id),
                id: Some(id),
                ..TableOn::default()
            };
            assert_eq!(doc.row_count_on(t, &on), doc.rows_on(t, &on).len());
            let rows = doc.rows_on(t, &on);
            rows.into_iter()
                .map(|r| r.cells[0].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&t, first), ["A2", "A10"]);
        assert_eq!(keys(&t, second), ["B1"]);
        t.shows = Shows::Sheets;
        assert_eq!(keys(&t, second), ["A2", "A10", "B1"]);
        // (One not in the index counts for its own table.)
        assert_eq!(keys(&t, draft), ["A2", "A10", "B1", "C1"]);
        t.shows = Shows::All;
        assert_eq!(keys(&t, second), ["A2", "A10", "B1", "C1", "D1"]);
    }

    #[test]
    fn legend_groups_have_a_heading_and_ungrouped_come_first() {
        let (doc, _) = with_keynotes(&[
            ("9", "Board", "Finishes"),
            ("1", "Slab", "Concrete"),
            ("2", "Wall", "concrete"),
            ("5", "By others", ""),
        ]);
        let mut t = PaperTable::new(TableSource::Keynotes, V(0.0, 0.0));
        t.shows = Shows::All;
        let rows = doc.rows_on(&t, &TableOn::default());
        let first: Vec<(&str, RowKind)> =
            rows.iter().map(|r| (r.cells[0].as_str(), r.kind)).collect();
        let (plain, across) = (RowKind::Plain, RowKind::Across);
        assert_eq!(
            first,
            [
                ("5", plain),
                ("Concrete", across),
                ("1", plain),
                ("2", plain),
                ("Finishes", across),
                ("9", plain)
            ]
        );
        // With a column for them, there are none.
        t.insert_column(usize::MAX, "group", 40.0);
        let rows = doc.rows_on(&t, &TableOn::default());
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].cells, ["1", "Slab", "Concrete"]);
    }

    #[test]
    fn a_list_of_very_many_keynotes_says_how_many_are_left_out() {
        let mut doc = Document::new();
        let rows: Vec<_> = (0..MAX_ROWS + 30)
            .map(|n| (n.to_string(), String::new(), None))
            .collect();
        assert_eq!(doc.put_keynotes(&rows), Ok((MAX_ROWS + 30, 0)));
        assert_eq!(doc.put_keynotes(&rows), Ok((0, 0)));
        let mut t = PaperTable::new(TableSource::Keynotes, V(0.0, 0.0));
        t.shows = Shows::All;
        let rows = doc.rows_on(&t, &TableOn::default());
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(rows[MAX_ROWS - 1].cells[0], "\u{2026} and 31 more");
        assert_eq!(rows[MAX_ROWS - 2].cells[0], "998");
    }

    #[test]
    fn deleting_a_keynote_lets_its_notes_go_and_undo_brings_them_back() {
        let (mut doc, ids) = with_keynotes(&[("A1", "One", ""), ("A2", "Two", "")]);
        let on = doc.add_sheet(sheet("A-101", "Plan", Vec::new()));
        let id = doc
            .add_sheet_annotation(on, writing("{keynote}", Some(ids["A1"])))
            .unwrap();
        let of = |doc: &Document| match doc.sheet_annotation(on, id) {
            Some(crate::SheetAnnotation::Note { keynote, .. }) => *keynote,
            a => panic!("{a:?}"),
        };
        assert_eq!(of(&doc), Some(ids["A1"]));
        doc.begin();
        doc.remove_keynote(ids["A1"]);
        assert_eq!(of(&doc), None);
        assert_eq!(doc.keynotes().len(), 1);
        doc.rollback();
        assert_eq!(of(&doc), Some(ids["A1"]));
        assert_eq!(doc.keynotes().len(), 2);
        // One put on a sheet for a keynote that isn't there has none.
        let stray = writing("{keynote}", Some(crate::KeynoteId(900)));
        let id = doc.add_sheet_annotation(on, stray).unwrap();
        assert!(matches!(
            doc.sheet_annotation(on, id),
            Some(crate::SheetAnnotation::Note { keynote: None, .. })
        ));
    }

    #[test]
    fn a_key_is_taken_in_any_case() {
        let (mut doc, ids) = with_keynotes(&[("A1", "One", ""), ("A2", "Two", "")]);
        let k = |key: &str| crate::Keynote {
            key: key.into(),
            ..Default::default()
        };
        let taken = crate::KeynoteError::Taken("A1".into());
        assert_eq!(doc.add_keynote(&k(" a1 ")), Err(taken.clone()));
        assert_eq!(doc.set_keynote(ids["A2"], &k("a1")), Err(taken));
        assert_eq!(doc.add_keynote(&k(" ")), Err(crate::KeynoteError::NoKey));
        // Its own key, spelled otherwise, is its own.
        assert_eq!(doc.set_keynote(ids["A1"], &k("a1")), Ok(()));
        assert_eq!(doc.keynote(ids["A1"]).unwrap().key, "a1");
        // From a file, a taken one is called something else, however long.
        let long = "9".repeat(60);
        let ids = 80..;
        let all = ["A2", &long, &long, ""].map(k);
        let ids = ids.map(crate::KeynoteId);
        let said = doc.insert_keynotes(ids.zip(all));
        assert_eq!(said[0], ("A2".into(), Some("A2 (2)".into())));
        let named = said[1].1.as_ref().unwrap();
        assert!(named.ends_with(" (2)") && named.len() == crate::keynotes::KEY);
        assert_eq!(said[2].1, None);
        assert_eq!(doc.keynotes().len(), 5);
    }
}
