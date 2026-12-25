//! The drawing's keynotes filled from rows: pasted from a spreadsheet, or read from a file (Revit's
//! keynote file, whose third column names another row, is one).

use std::collections::{BTreeMap, HashMap};

use drift_core::keynotes::{KEY, KeynoteError, NoteShows, folded};
use drift_core::{Document, Keynote, KeynoteId, SheetAnnotation};

use crate::editor::Editor;

/// Rows for the list, read from text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// Key, text, and group where the rows have one.
    pub rows: Vec<(String, String, Option<String>)>,
    /// Those left out: without a key, or with one that is too long.
    pub left_out: usize,
}

/// The characters Windows-1252 has where Latin 1 has control codes (0x80 to 0x9F).
const WINDOWS: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
];

/// A text file's text: UTF-8, UTF-16 with its mark first, or else as Windows writes Western text.
pub fn decode(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], word: fn([u8; 2]) -> u16| {
        let words: Vec<u16> = rest.chunks_exact(2).map(|b| word([b[0], b[1]])).collect();
        String::from_utf16_lossy(&words)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let plain = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    match std::str::from_utf8(plain) {
        Ok(text) => text.to_owned(),
        Err(_) => (plain.iter())
            .map(|b| match b {
                0x80..=0x9f => WINDOWS[usize::from(b - 0x80)],
                _ => char::from(*b),
            })
            .collect(),
    }
}

/// `text` as rows of cells. A cell in quotes to its end is what is in them (as spreadsheets write
/// one with a quote in it, `"5/8"" board"`); with `lines`, one can have line breaks in it.
fn cells(text: &str, lines: bool) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut rest = text;
    loop {
        let (cell, after) = match quoted(rest, lines) {
            Some(found) => found,
            None => {
                let end = rest.find(['\t', '\n', '\r']).unwrap_or(rest.len());
                (rest[..end].to_owned(), &rest[end..])
            }
        };
        row.push(cell);
        if let Some(next) = after.strip_prefix('\t') {
            rest = next;
            continue;
        }
        rows.push(std::mem::take(&mut row));
        let next = after.strip_prefix('\r').unwrap_or(after);
        rest = next.strip_prefix('\n').unwrap_or(next);
        if rest.is_empty() {
            return rows;
        }
    }
}

/// The cell in quotes `text` starts with, and what is after it.
fn quoted(text: &str, lines: bool) -> Option<(String, &str)> {
    let inside = text.strip_prefix('"')?;
    let mut cell = String::new();
    let mut at = inside.char_indices();
    while let Some((i, c)) = at.next() {
        match c {
            '"' if inside[i + 1..].starts_with('"') => {
                cell.push('"');
                at.next();
            }
            '"' => {
                let after = &inside[i + 1..];
                let ends = after.is_empty() || after.starts_with(['\t', '\n', '\r']);
                return ends.then_some((cell, after));
            }
            '\n' | '\r' | '\t' if !lines => return None,
            '\n' | '\r' | '\t' => cell.push(' '),
            _ => cell.push(c),
        }
    }
    None
}

/// What a column of the rows is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Key,
    Text,
    Group,
    /// The key of the row it is under.
    Parent,
}

/// What a heading row's cell calls its column.
fn heading(cell: &str) -> Option<Column> {
    Some(match folded(cell).as_str() {
        "key" | "number" | "no." | "code" | "key value" => Column::Key,
        "text" | "keynote" | "description" | "note" | "keynote text" => Column::Text,
        "group" | "division" | "section" => Column::Group,
        "parent" | "parent key" => Column::Parent,
        _ => return None,
    })
}

/// Read rows for the list from `text`: key, text and group with tabs between, or in the order a
/// first row of headings says. A third cell that is another row's key puts it under that one,
/// whose key and text are then the group, and which isn't a keynote itself. `there` are the
/// drawing's own. `pasted`: from the clipboard, where a cell can have more than one line.
pub fn read_rows(text: &str, there: &Document, pasted: bool) -> Result<Rows, String> {
    let mut all = cells(text, pasted);
    all.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    // (A file's comments.)
    all.retain(|r| r.len() > 1 || !r[0].trim_start().starts_with('#'));
    if !all.iter().any(|r| r.len() > 1) {
        return Err("Copy at least two columns: keys and texts".into());
    }
    let named = all
        .first()
        .map(|r| r.iter().map(|c| heading(c)).collect::<Vec<_>>());
    let named = named.filter(|n| {
        let has = |c| n.contains(&Some(c));
        has(Column::Key) && has(Column::Text)
    });
    let columns = match &named {
        Some(n) => {
            all.remove(0);
            n.clone()
        }
        None => [Column::Key, Column::Text, Column::Group]
            .map(Some)
            .to_vec(),
    };
    let guess = named.is_none();
    let at = |c: Column| columns.iter().position(|n| *n == Some(c));
    let cell = |r: &[String], c: Column| -> String {
        at(c)
            .and_then(|k| r.get(k))
            .map_or("", |c| c.trim())
            .to_owned()
    };
    struct Row {
        key: String,
        text: String,
        under: String,
    }
    let under = if at(Column::Parent).is_some() {
        Column::Parent
    } else {
        Column::Group
    };
    let mut out = Rows::default();
    let mut rows: Vec<Row> = Vec::new();
    for r in &all {
        let key = cell(r, Column::Key);
        if key.is_empty() || key.chars().count() > KEY {
            out.left_out += 1;
            continue;
        }
        rows.push(Row {
            key,
            text: cell(r, Column::Text),
            under: cell(r, under),
        });
    }
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for (k, r) in rows.iter().enumerate() {
        if let Some(first) = by_key.insert(folded(&r.key), k)
            && rows[first].text != r.text
        {
            return Err(format!("{} is there twice, with different texts", r.key));
        }
    }
    let listed: BTreeMap<String, &Keynote> = if guess || under == Column::Parent {
        there.keynotes().map(|(_, k)| (folded(&k.key), k)).collect()
    } else {
        BTreeMap::new()
    };
    // The group a row under the key `of` is in.
    let titled = |key: &str, text: &str| format!("{key} {text}").trim().to_owned();
    let parent = |of: &str, own: &str| -> Option<(Option<usize>, String)> {
        let of = folded(of);
        if of.is_empty() || of == folded(own) || (!guess && under != Column::Parent) {
            return None;
        }
        match by_key.get(&of) {
            Some(k) => Some((Some(*k), titled(&rows[*k].key, &rows[*k].text))),
            None => listed.get(&of).map(|k| (None, titled(&k.key, &k.text))),
        }
    };
    let parents: Vec<_> = rows.iter().map(|r| parent(&r.under, &r.key)).collect();
    let heads: std::collections::HashSet<usize> =
        parents.iter().flatten().filter_map(|p| p.0).collect();
    let grouped = at(under).is_some() && rows.iter().any(|r| !r.under.is_empty()) || !guess;
    let mut seen = std::collections::HashSet::new();
    for (k, r) in rows.iter().enumerate() {
        if heads.contains(&k) || !seen.insert(folded(&r.key)) {
            continue;
        }
        let group = match &parents[k] {
            Some((_, title)) => title.clone(),
            None => r.under.clone(),
        };
        let has = grouped && at(under).is_some();
        out.rows
            .push((r.key.clone(), r.text.clone(), has.then_some(group)));
    }
    if out.rows.is_empty() {
        return Err("No keynotes in it: a key, a tab, then its text on each line".into());
    }
    Ok(out)
}

/// The whole list as rows a spreadsheet or another drawing takes, under a row of headings.
pub fn list_text(doc: &Document) -> String {
    let cell = |s: &str| {
        if s.starts_with('"') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_owned()
        }
    };
    let mut out = "Key\tText\tGroup\n".to_owned();
    for (_, k) in doc.keynotes_in_order() {
        let row = [&k.key, &k.text, &k.group].map(|s| cell(s));
        out.push_str(&row.join("\t"));
        out.push('\n');
    }
    out
}

/// How the last keynote put on a sheet is set, for the next one: what it shows, its style, its own
/// drafting style and its leaders' ends.
pub fn last_look(
    doc: &Document,
) -> Option<(
    NoteShows,
    drift_core::NoteStyle,
    drift_core::StyleOverride,
    Option<drift_core::LeaderEnd>,
)> {
    let notes = doc.sheets().flat_map(|(_, s)| s.annotations.iter());
    let (_, last) = notes
        .filter(|(_, a)| a.writes_keynote().is_some())
        .max_by_key(|(id, _)| **id)?;
    let SheetAnnotation::Note {
        text,
        style,
        look,
        leaders,
        ..
    } = last
    else {
        return None;
    };
    let mut style = style.clone();
    // (Its own words' parts, and how it is turned, are its own.)
    style.runs.clear();
    style.angle = 0.0;
    let shows = NoteShows::of(text).unwrap_or(NoteShows::Key);
    Some((shows, style, *look, leaders.first().map(|l| l.leader.end)))
}

impl Editor {
    /// Put `rows` in the list as one undoable step named `label`: how many are new, and how many
    /// changed.
    pub fn put_keynotes(
        &mut self,
        rows: &Rows,
        label: &str,
    ) -> Result<(usize, usize), KeynoteError> {
        self.doc.begin();
        match self.doc.put_keynotes(&rows.rows) {
            Ok((0, 0)) => {
                self.doc.rollback();
                self.sync();
                Ok((0, 0))
            }
            Ok(done) => {
                self.commit(label);
                Ok(done)
            }
            Err(e) => {
                self.doc.rollback();
                self.sync();
                Err(e)
            }
        }
    }

    /// Add a keynote to the list, one undoable step.
    pub fn new_keynote(&mut self, keynote: &Keynote) -> Result<KeynoteId, KeynoteError> {
        self.doc.begin();
        let made = self.doc.add_keynote(keynote);
        if made.is_ok() {
            self.commit("Add keynote");
        } else {
            self.doc.rollback();
            self.sync();
        }
        made
    }

    /// Change keynote `id`, one undoable step (none if it is the same).
    pub fn change_keynote(&mut self, id: KeynoteId, keynote: &Keynote) -> Result<(), KeynoteError> {
        if self.doc.keynote(id) == Some(&keynote.settled()) {
            return Ok(());
        }
        self.doc.begin();
        let done = self.doc.set_keynote(id, keynote);
        if done.is_ok() {
            self.commit("Edit keynote");
        } else {
            self.doc.rollback();
            self.sync();
        }
        done
    }

    /// Take keynote `id` out of the list, one undoable step.
    pub fn delete_keynote(&mut self, id: KeynoteId) {
        if self.doc.keynote(id).is_some() {
            self.doc.begin();
            self.doc.remove_keynote(id);
            self.commit("Delete keynote");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(String, String, Option<String>)> {
        read_rows(text, &Document::new(), false).unwrap().rows
    }

    fn row(key: &str, text: &str, group: Option<&str>) -> (String, String, Option<String>) {
        (key.into(), text.into(), group.map(str::to_owned))
    }

    #[test]
    fn a_revit_keynote_file_gives_groups_from_its_parents() {
        let file = "# Our keynotes\r\n09000\tDivision 09 - Finishes\t\r\n\
                    09250\tGypsum Board\t09000\r\n\
                    09250.A1\t5/8\" type X\t09250\r\n\
                    09250.A2\t\"EXIT\" SIGN\t09250\r\n\
                    09900.B1\tPaint\t09000\r\n\r\n\tNo key\t09000\r\n";
        let got = read_rows(file, &Document::new(), false).unwrap();
        assert_eq!(got.left_out, 1);
        let board = Some("09250 Gypsum Board");
        assert_eq!(
            got.rows,
            [
                row("09250.A1", "5/8\" type X", board),
                row("09250.A2", "\"EXIT\" SIGN", board),
                row("09900.B1", "Paint", Some("09000 Division 09 - Finishes")),
            ]
        );
    }

    #[test]
    fn a_utf16_file_and_a_windows_one_read_alike() {
        let text = "A1\t½\" gap – seal\nA2\tCafé";
        let little: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let big: Vec<u8> = [0xfe, 0xff]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        let windows: Vec<u8> = (text.chars())
            .map(|c| if c == '–' { 0x96 } else { c as u32 as u8 })
            .collect();
        for bytes in [text.as_bytes(), &little, &big, &windows] {
            assert_eq!(decode(bytes), text);
        }
    }

    #[test]
    fn quoted_inch_marks_are_read() {
        assert_eq!(
            read("A1\t\"5/8\"\" board\""),
            [row("A1", "5/8\" board", None)]
        );
        // One that is never closed is part of the text, and takes nothing after it.
        let rows = read("A1\t\"half open\nA2\tTwo\"\nA3\tThree");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1, "\"half open");
        // Lines in a cell copied from a spreadsheet are one.
        let two = "A1\t\"Two\nlines\"\nA2\tNext";
        let got = read_rows(two, &Document::new(), true).unwrap().rows;
        assert_eq!(got, [row("A1", "Two lines", None), row("A2", "Next", None)]);
    }

    #[test]
    fn a_key_twice_with_two_texts_changes_nothing() {
        let doc = Document::new();
        let twice = read_rows("A1\tOne\na1\tOther", &doc, false);
        assert_eq!(
            twice.unwrap_err(),
            "a1 is there twice, with different texts"
        );
        assert_eq!(read("A1\tOne\nA1\tOne").len(), 1);
        assert!(read_rows("just words", &doc, false).is_err());
        assert!(read_rows("", &doc, false).is_err());
    }

    #[test]
    fn importing_again_changes_texts_and_keeps_ids() {
        let mut ed = Editor::new(Document::new());
        let rows = |ed: &Editor, t: &str| read_rows(t, &ed.doc, false).unwrap();
        let first = rows(
            &ed,
            "Group\tNumber\tDescription\nWalls\tA1\tOne\nWalls\tA2\tTwo",
        );
        assert_eq!(ed.put_keynotes(&first, "Import keynotes"), Ok((2, 0)));
        let id = ed.doc.keynote_by_key("a1").unwrap();
        assert_eq!(ed.doc.keynote(id).unwrap().group, "Walls");
        let depth = ed.history.undo_depth();
        let again = rows(&ed, "A1\tFirst\nA3\tThree");
        assert_eq!(ed.put_keynotes(&again, "Import keynotes"), Ok((1, 1)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        let k = ed.doc.keynote(id).unwrap();
        assert_eq!((k.text.as_str(), k.group.as_str()), ("First", "Walls"));
        assert!(ed.doc.keynote_by_key("A2").is_some(), "one not in it stays");
        // Nothing new: no step.
        assert_eq!(ed.put_keynotes(&again, "Import keynotes"), Ok((0, 0)));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        ed.undo();
        assert_eq!(ed.doc.keynote(id).unwrap().text, "One");
    }

    #[test]
    fn the_copied_list_pastes_back_the_same() {
        let mut ed = Editor::new(Document::new());
        // (A group that is another's key, a text in quotes, one with none.)
        for (key, text, group) in [
            ("A", "Walls", ""),
            ("A1", "\"EXIT\" sign", "A"),
            ("A2", "5/8\" board", "A"),
            ("B1", "", "Other"),
        ] {
            let k = Keynote {
                key: key.into(),
                text: text.into(),
                group: group.into(),
            };
            ed.new_keynote(&k).unwrap();
        }
        let copied = list_text(&ed.doc);
        let same = read_rows(&copied, &ed.doc, true).unwrap();
        assert_eq!(
            ed.put_keynotes(&same, "Paste keynotes"),
            Ok((0, 0)),
            "{copied}"
        );
        let mut other = Editor::new(Document::new());
        assert_eq!(other.put_keynotes(&same, "Paste keynotes"), Ok((4, 0)));
        let all = |ed: &Editor| -> Vec<Keynote> {
            let list = ed.doc.keynotes_in_order();
            list.into_iter().map(|(_, k)| k.clone()).collect()
        };
        assert_eq!(all(&other), all(&ed));
    }
}
