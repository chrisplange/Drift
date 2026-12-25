//! Find and replace in the drawing's words: texts, notes, hole callouts' suffixes and the
//! text around dimensions' values, in the model and on every sheet. Finding reads only; a
//! replace is one undoable step however many places it changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use drift_core::{
    Annotation, AnnotationId, AnnotationRef, ConstraintId, DimNote, Document, PaperTable,
    SheetAnnotation, SheetAnnotationId, SheetId, TextId,
};

use crate::editor::Editor;

/// What to look for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    pub words: String,
    /// `Wall` doesn't find `wall`.
    pub match_case: bool,
    /// `EQ` doesn't find the `EQ` in `EQUAL`.
    pub whole_word: bool,
}

impl Find {
    /// Where `text` has the words, first to last, none overlapping another (byte ranges).
    pub fn matches(&self, text: &str) -> Vec<Range<usize>> {
        let want: Vec<char> = self.words.chars().collect();
        let (Some(&first), Some(&last)) = (want.first(), want.last()) else {
            return Vec::new();
        };
        let has: Vec<(usize, char)> = text.char_indices().collect();
        let same =
            |a: char, b: char| a == b || !self.match_case && a.to_lowercase().eq(b.to_lowercase());
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let letter = |k: usize| has.get(k).map(|(_, c)| *c);
        let mut out = Vec::new();
        let mut i = 0;
        while i + want.len() <= has.len() {
            let end = i + want.len();
            let here = want
                .iter()
                .zip(has.iter().skip(i))
                .all(|(w, (_, c))| same(*w, *c));
            let joined = i.checked_sub(1).and_then(letter).is_some_and(word) && word(first)
                || letter(end).is_some_and(word) && word(last);
            match has.get(i) {
                Some((from, _)) if here && !(self.whole_word && joined) => {
                    let to = has.get(end).map_or(text.len(), |(at, _)| *at);
                    out.push(*from..to);
                    i = end;
                }
                _ => i += 1,
            }
        }
        out
    }

    /// [`Find::matches`] in the words kept at `spot`. In a sheet's note or table a `{field}` is one
    /// thing: the words are found around the fields, or with a whole field among them, never
    /// inside one (`view` isn't found in `{view}`; `{view}` is).
    pub fn matches_at(&self, spot: TextSpot, text: &str) -> Vec<Range<usize>> {
        let mut found = self.matches(text);
        if matches!(spot, TextSpot::SheetNote(..) | TextSpot::SheetTable(..)) {
            let fields = field_spans(text);
            found.retain(|m| {
                fields.iter().all(|f| {
                    let apart = m.end <= f.start || f.end <= m.start;
                    apart || m.start <= f.start && f.end <= m.end
                })
            });
        }
        found
    }

    /// `text` with each place it has the words replaced by `with`, and how many there were.
    /// `None`: it has none.
    pub fn replaced(&self, text: &str, with: &str) -> Option<(String, usize)> {
        splice(text, &self.matches(text), with)
    }

    /// [`Find::replaced`] in the words kept at `spot` ([`Find::matches_at`]).
    pub fn replaced_at(&self, spot: TextSpot, text: &str, with: &str) -> Option<(String, usize)> {
        splice(text, &self.matches_at(spot, text), with)
    }
}

/// A text of a spot marker's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpotPart {
    Prefix,
    Suffix,
    /// Shown in place of the value.
    Text,
}

impl SpotPart {
    pub const ALL: [SpotPart; 3] = [SpotPart::Prefix, SpotPart::Suffix, SpotPart::Text];

    fn label(self) -> &'static str {
        match self {
            SpotPart::Prefix => "Level or spot prefix",
            SpotPart::Suffix => "Level or spot suffix",
            SpotPart::Text => "Level or spot text",
        }
    }

    fn of(self, a: &Annotation) -> Option<&String> {
        let Annotation::Spot {
            prefix,
            suffix,
            text,
            ..
        } = a
        else {
            return None;
        };
        Some(match self {
            SpotPart::Prefix => prefix,
            SpotPart::Suffix => suffix,
            SpotPart::Text => text,
        })
    }

    fn of_mut(self, a: &mut Annotation) -> Option<&mut String> {
        let Annotation::Spot {
            prefix,
            suffix,
            text,
            ..
        } = a
        else {
            return None;
        };
        Some(match self {
            SpotPart::Prefix => prefix,
            SpotPart::Suffix => suffix,
            SpotPart::Text => text,
        })
    }
}

/// `text` with `with` in place of each of `found` (in order, none overlapping), and how many
/// there were. `None`: there were none.
fn splice(text: &str, found: &[Range<usize>], with: &str) -> Option<(String, usize)> {
    if found.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for r in found {
        out.push_str(text.get(from..r.start)?);
        out.push_str(with);
        from = r.end;
    }
    out.push_str(text.get(from..)?);
    Some((out, found.len()))
}

/// Where a sheet note's text has fields (`{view}`, `{client|TBC}`), braces and all, as the
/// sheet reads them when it fills them in: a doubled brace opens none (`{{number}}` is
/// written as it stands), nor does a brace with no name after it or another brace inside.
/// Whatever is named counts, a field the sheet knows or not.
pub fn field_spans(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((open, c)) = chars.next() {
        if c != '{' {
            continue;
        }
        if chars.peek().is_some_and(|(_, next)| *next == '{') {
            chars.next();
            // What follows up to its closing brace (and that brace doubled) is as written.
            let mut ahead = chars.clone();
            let closes = loop {
                match ahead.next() {
                    Some((_, '}')) => break true,
                    Some((_, '{')) | None => break false,
                    Some(_) => {}
                }
            };
            if closes {
                chars = ahead;
                if chars.peek().is_some_and(|(_, next)| *next == '}') {
                    chars.next();
                }
            }
            continue;
        }
        let mut ahead = chars.clone();
        let mut inside = String::new();
        let close = loop {
            match ahead.next() {
                Some((at, '}')) => break Some(at),
                Some((_, c)) => inside.push(c),
                None => break None,
            }
        };
        // (No closing brace anywhere after: nothing more is a field.)
        let Some(close) = close else {
            break;
        };
        let name = inside.split('|').next().unwrap_or_default();
        if !name.trim().is_empty() && !inside.contains('{') {
            out.push(open..close + 1);
            chars = ahead;
        }
    }
    out
}

/// Which of the texts around a dimension's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DimPart {
    Prefix,
    Suffix,
    /// The line over the dimension line.
    Above,
    /// The line under the dimension line.
    Below,
    /// The text shown instead of the value.
    Value,
}

impl DimPart {
    pub const ALL: [DimPart; 5] = [
        DimPart::Prefix,
        DimPart::Suffix,
        DimPart::Above,
        DimPart::Below,
        DimPart::Value,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DimPart::Prefix => "prefix",
            DimPart::Suffix => "suffix",
            DimPart::Above => "text over the line",
            DimPart::Below => "text below",
            DimPart::Value => "replaced value",
        }
    }

    fn of(self, note: &DimNote) -> &String {
        match self {
            DimPart::Prefix => &note.prefix,
            DimPart::Suffix => &note.suffix,
            DimPart::Above => &note.above,
            DimPart::Below => &note.below,
            DimPart::Value => &note.text,
        }
    }

    fn of_mut(self, note: &mut DimNote) -> &mut String {
        match self {
            DimPart::Prefix => &mut note.prefix,
            DimPart::Suffix => &mut note.suffix,
            DimPart::Above => &mut note.above,
            DimPart::Below => &mut note.below,
            DimPart::Value => &mut note.text,
        }
    }
}

/// What of a table on a sheet some words are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TableText {
    Title,
    Heading(usize),
    /// A typed cell: its row and column.
    Cell(usize, usize),
}

impl TableText {
    /// The words themselves, as the table keeps them.
    pub fn of(self, t: &PaperTable) -> Option<&String> {
        match self {
            TableText::Title => Some(&t.title),
            TableText::Heading(c) => t.columns.get(c).map(|c| &c.title),
            TableText::Cell(r, c) => t.rows.get(r)?.get(c),
        }
    }

    /// Put `text` there, cut to what a table can have.
    pub fn put(self, t: &mut PaperTable, text: &str) {
        match self {
            TableText::Title => t.set_title(text),
            TableText::Heading(c) => t.set_heading(c, text),
            TableText::Cell(r, c) => t.set_cell(r, c, text),
        }
    }

    /// Every one of `t`'s: its title, headings and typed cells, in the order they are read.
    pub fn all(t: &PaperTable) -> Vec<TableText> {
        let columns = 0..t.columns.len();
        let cells = (0..t.rows.len()).flat_map(|r| {
            let columns = 0..t.columns.len();
            columns.map(move |c| TableText::Cell(r, c))
        });
        std::iter::once(TableText::Title)
            .chain(columns.map(TableText::Heading))
            .chain(cells)
            .collect()
    }
}

/// Where some words are kept in the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextSpot {
    Text(TextId),
    Note(AnnotationId),
    /// A hole callout's suffix (`THRU`).
    HoleSuffix(AnnotationId),
    /// Of a level, coordinates or a slope.
    Spot(AnnotationId, SpotPart),
    Dimension(ConstraintId, DimPart),
    SheetNote(SheetId, SheetAnnotationId),
    SheetDimension(SheetId, SheetAnnotationId, DimPart),
    /// A sheet table's own words (never the rows the drawing gives it).
    SheetTable(SheetId, SheetAnnotationId, TableText),
}

impl TextSpot {
    /// The sheet it is on (`None`: in the model).
    pub fn sheet(self) -> Option<SheetId> {
        match self {
            TextSpot::SheetNote(s, _)
            | TextSpot::SheetDimension(s, _, _)
            | TextSpot::SheetTable(s, _, _) => Some(s),
            _ => None,
        }
    }

    /// What it is, in a word or two: "Note", "Dimension suffix".
    pub fn kind(self) -> String {
        match self {
            TextSpot::Text(_) => "Text".into(),
            TextSpot::Note(_) | TextSpot::SheetNote(..) => "Note".into(),
            TextSpot::HoleSuffix(_) => "Hole callout suffix".into(),
            TextSpot::Spot(_, part) => part.label().into(),
            TextSpot::SheetTable(_, _, TableText::Title) => "Table title".into(),
            TextSpot::SheetTable(_, _, TableText::Heading(_)) => "Table heading".into(),
            TextSpot::SheetTable(..) => "Table cell".into(),
            TextSpot::Dimension(_, part) | TextSpot::SheetDimension(_, _, part) => {
                format!("Dimension {}", part.label())
            }
        }
    }
}

/// What is picked, for a search of only that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picked {
    pub texts: BTreeSet<TextId>,
    pub annotations: Vec<AnnotationRef>,
    /// A sheet's own annotations.
    pub on_sheet: Option<(SheetId, BTreeSet<SheetAnnotationId>)>,
}

/// Where to look.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    Picked(Picked),
    Sheet(SheetId),
    Model,
    /// The model and every sheet.
    Drawing,
}

impl Scope {
    fn has(&self, spot: TextSpot) -> bool {
        match (self, spot) {
            (Scope::Drawing, _) => true,
            (Scope::Model, spot) => spot.sheet().is_none(),
            (Scope::Sheet(s), spot) => spot.sheet() == Some(*s),
            (Scope::Picked(p), TextSpot::Text(id)) => p.texts.contains(&id),
            (
                Scope::Picked(p),
                TextSpot::Note(id) | TextSpot::HoleSuffix(id) | TextSpot::Spot(id, _),
            ) => p.annotations.contains(&AnnotationRef::Annotation(id)),
            (Scope::Picked(p), TextSpot::Dimension(id, _)) => {
                p.annotations.contains(&AnnotationRef::Dimension(id))
            }
            (
                Scope::Picked(p),
                TextSpot::SheetNote(s, id)
                | TextSpot::SheetDimension(s, id, _)
                | TextSpot::SheetTable(s, id, _),
            ) => p
                .on_sheet
                .as_ref()
                .is_some_and(|(sheet, ids)| *sheet == s && ids.contains(&id)),
        }
    }
}

/// Somewhere the words were found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub spot: TextSpot,
    /// All of the text there.
    pub text: String,
    /// How many times it has the words.
    pub count: usize,
}

/// Every place in `scope` with words of its own, and those words: the model's texts, notes,
/// hole callouts' suffixes and dimension texts, then each sheet's notes, dimension texts and tables' own words.
fn spots(doc: &Document, scope: &Scope) -> Vec<(TextSpot, String)> {
    let mut out = Vec::new();
    for (id, t) in doc.texts() {
        out.push((TextSpot::Text(id), t.text.clone()));
    }
    for (id, a) in doc.annotations() {
        match a {
            Annotation::Note { text, .. } => out.push((TextSpot::Note(id), text.clone())),
            Annotation::HoleCallout { suffix, .. } => {
                out.push((TextSpot::HoleSuffix(id), suffix.clone()));
            }
            Annotation::Spot { .. } => {
                for part in SpotPart::ALL {
                    if let Some(text) = part.of(a) {
                        out.push((TextSpot::Spot(id, part), text.clone()));
                    }
                }
            }
            _ => {}
        }
    }
    for (id, note) in doc.dim_notes() {
        if doc.constraint(id).is_some_and(|c| c.is_dimension()) {
            for part in DimPart::ALL {
                out.push((TextSpot::Dimension(id, part), part.of(note).clone()));
            }
        }
    }
    for (sheet, s) in doc.sheets() {
        for (id, a) in &s.annotations {
            match a {
                SheetAnnotation::Note { text, .. } => {
                    out.push((TextSpot::SheetNote(sheet, *id), text.clone()));
                }
                SheetAnnotation::Dimension { note, .. } => {
                    for part in DimPart::ALL {
                        let spot = TextSpot::SheetDimension(sheet, *id, part);
                        out.push((spot, part.of(note).clone()));
                    }
                }
                SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Cloud(_) => {}
                SheetAnnotation::Table(t) => {
                    for part in TableText::all(t) {
                        if let Some(text) = part.of(t) {
                            let spot = TextSpot::SheetTable(sheet, *id, part);
                            out.push((spot, text.clone()));
                        }
                    }
                }
            }
        }
    }
    out.retain(|(spot, text)| !text.is_empty() && scope.has(*spot));
    out
}

/// Where `find`'s words are in `scope`: the model first, then each sheet.
pub fn find_text(doc: &Document, find: &Find, scope: &Scope) -> Vec<Hit> {
    spots(doc, scope)
        .into_iter()
        .filter_map(|(spot, text)| {
            let count = find.matches_at(spot, &text).len();
            (count > 0).then_some(Hit { spot, text, count })
        })
        .collect()
}

/// The dimensions in `scope` that show text instead of their value (`EQ`): a value that no
/// longer says what is measured, so worth a look before a drawing goes out.
pub fn replaced_values(doc: &Document, scope: &Scope) -> Vec<Hit> {
    spots(doc, scope)
        .into_iter()
        .filter(|(spot, _)| {
            matches!(
                spot,
                TextSpot::Dimension(_, DimPart::Value)
                    | TextSpot::SheetDimension(_, _, DimPart::Value)
            )
        })
        .map(|(spot, text)| Hit {
            spot,
            text,
            count: 1,
        })
        .collect()
}

/// What a replace did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    /// How many times the words were replaced.
    pub count: usize,
    /// In how many texts, notes and dimensions.
    pub places: usize,
    /// Texts on locked layers: left as they were.
    pub locked: usize,
    /// Texts and notes that would have had no words left, or more than a text holds, and
    /// anything the drawing wouldn't take as changed: left as they were.
    pub left: usize,
    /// The whole replace was taken back (the editor says why): nothing is changed.
    pub undone: bool,
}

impl Replaced {
    /// What happened, for the status line.
    pub fn summary(&self) -> String {
        let s = |n: usize| if n == 1 { "" } else { "s" };
        if self.undone {
            return "Nothing replaced: the change was undone".to_owned();
        }
        let mut text = if self.count == 0 {
            "Nothing replaced".to_owned()
        } else {
            format!(
                "Replaced {} time{} in {} place{}",
                self.count,
                s(self.count),
                self.places,
                s(self.places)
            )
        };
        if self.locked > 0 {
            text.push_str(&format!(
                " · {} on locked layers left as {}",
                self.locked,
                if self.locked == 1 {
                    "it was"
                } else {
                    "they were"
                }
            ));
        }
        if self.left > 0 {
            text.push_str(&format!(
                " · {} left as {}: no words would be left, too many, or not allowed",
                self.left,
                if self.left == 1 {
                    "it was"
                } else {
                    "they were"
                }
            ));
        }
        text
    }
}

impl Editor {
    /// Replace `find`'s words by `with` everywhere in `scope`, as one undoable step (none if
    /// nothing changes). A text on a locked layer is left as it is, and so is a text or note
    /// the replace would leave empty (it would no longer be there to see) or make longer than
    /// a text may be. A sheet note's `{fields}` are kept whole ([`Find::matches_at`]). What
    /// is counted is what was changed.
    pub fn replace_text(&mut self, find: &Find, with: &str, scope: &Scope) -> Replaced {
        let mut done = Replaced::default();
        let mut changes: Vec<(TextSpot, String, usize)> = Vec::new();
        // (Which words of each, for what is bold among them to stay so.)
        let mut found: BTreeMap<TextSpot, Vec<Range<usize>>> = BTreeMap::new();
        for (spot, text) in spots(&self.doc, scope) {
            let Some((new, count)) = find.replaced_at(spot, &text, with) else {
                continue;
            };
            if new == text {
                continue;
            }
            let locked = match spot {
                TextSpot::Text(id) => self
                    .doc
                    .text(id)
                    .and_then(|t| self.doc.layer(t.layer))
                    .is_some_and(|l| l.locked),
                _ => false,
            };
            let whole = matches!(
                spot,
                TextSpot::Text(_) | TextSpot::Note(_) | TextSpot::SheetNote(..)
            );
            let (long, longer) = {
                let (was, now) = (text.chars().count(), new.chars().count());
                (now > crate::texts::MAX_TEXT_CHARS, now > was)
            };
            if locked {
                done.locked += 1;
            } else if whole && (new.trim().is_empty() || long && longer) {
                done.left += 1;
            } else {
                found.insert(spot, find.matches_at(spot, &text));
                changes.push((spot, new, count));
            }
        }
        if changes.is_empty() {
            return done;
        }
        self.doc.begin();
        let mut places = BTreeSet::new();
        for (spot, new, count) in changes {
            let at = found.get(&spot).map_or(&[][..], Vec::as_slice);
            if !self.put_text(spot, new, (at, with)) {
                done.left += 1;
                continue;
            }
            done.count += count;
            // (A dimension's prefix and suffix are one place.)
            places.insert(match spot {
                TextSpot::Dimension(id, _) => TextSpot::Dimension(id, DimPart::Prefix),
                TextSpot::SheetDimension(s, id, _) => {
                    TextSpot::SheetDimension(s, id, DimPart::Prefix)
                }
                other => other,
            });
        }
        done.places = places.len();
        if places.is_empty() {
            self.doc.rollback();
            self.sync();
        } else if !self.commit("Replace text") {
            done = Replaced {
                undone: true,
                ..Replaced::default()
            };
        }
        done
    }

    /// Put `new` where `spot` says, inside the open step: its words at `at` made `with`. False:
    /// the drawing didn't take it.
    fn put_text(
        &mut self,
        spot: TextSpot,
        new: String,
        (at, with): (&[Range<usize>], &str),
    ) -> bool {
        // A note's parts, each as it was round the words and in place of them.
        let follow = |style: &mut drift_core::NoteStyle, was: &str| {
            let mut text = was.to_owned();
            for m in at.iter().rev() {
                let mut now = text.clone();
                now.replace_range(m.clone(), with);
                let from = text[..m.start].chars().count();
                let part = from..from + text[m.clone()].chars().count();
                style.runs = drift_core::note_runs::replaced_runs(
                    &style.runs,
                    part,
                    with.chars().count(),
                    now.chars().count(),
                );
                text = now;
            }
        };
        match spot {
            TextSpot::Text(id) => {
                let Some(mut t) = self.doc.text(id).cloned() else {
                    return false;
                };
                t.text = new;
                self.doc.set_text(id, t);
                true
            }
            TextSpot::Note(id) | TextSpot::HoleSuffix(id) => {
                let Some(mut a) = self.doc.annotation(id).cloned() else {
                    return false;
                };
                match &mut a {
                    Annotation::Note { text, style, .. } => {
                        follow(style, text);
                        *text = new;
                    }
                    Annotation::HoleCallout { suffix, .. } => *suffix = new,
                    _ => return false,
                }
                self.doc.set_annotation(id, a).is_ok()
            }
            TextSpot::Spot(id, part) => {
                let Some(mut a) = self.doc.annotation(id).cloned() else {
                    return false;
                };
                match part.of_mut(&mut a) {
                    Some(text) => *text = new,
                    None => return false,
                }
                self.doc.set_annotation(id, a).is_ok()
            }
            TextSpot::Dimension(id, part) => {
                let Some(mut note) = self.doc.dim_note(id).cloned() else {
                    return false;
                };
                *part.of_mut(&mut note) = new;
                self.doc.set_dim_note(id, Some(note));
                true
            }
            TextSpot::SheetNote(sheet, id)
            | TextSpot::SheetDimension(sheet, id, _)
            | TextSpot::SheetTable(sheet, id, _) => {
                let Some(mut a) = self.doc.sheet_annotation(sheet, id).cloned() else {
                    return false;
                };
                match (&mut a, spot) {
                    (SheetAnnotation::Note { text, style, .. }, TextSpot::SheetNote(..)) => {
                        follow(style, text);
                        *text = new;
                    }
                    (
                        SheetAnnotation::Dimension { note, .. },
                        TextSpot::SheetDimension(_, _, part),
                    ) => *part.of_mut(note) = new,
                    (SheetAnnotation::Table(t), TextSpot::SheetTable(_, _, part)) => {
                        // (Refused, not cut: a replace never loses words it wasn't given.)
                        if new.chars().count() > drift_core::tables::MAX_TEXT {
                            return false;
                        }
                        part.put(t, &new);
                    }
                    _ => return false,
                }
                self.doc.set_sheet_annotation(sheet, id, a).is_ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{Bounds, Constraint, DVec2, Sheet, SketchText, View, Viewport};

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn find(words: &str) -> Find {
        Find {
            words: words.into(),
            ..Find::default()
        }
    }

    struct Fixture {
        ed: Editor,
        text: TextId,
        note: AnnotationId,
        dim: ConstraintId,
        sheet: SheetId,
        sheet_note: SheetAnnotationId,
        sheet_dim: SheetAnnotationId,
    }

    /// A line with a dimension (`2× … TYP`), a text and a note in the model, and a sheet with
    /// a view of them, a note and a dimension (`… TYP`, shown as `EQ`).
    fn fixture() -> Fixture {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(1000.0, 0.0));
        doc.add_line(a, b).unwrap();
        let measure = Constraint::Distance {
            a,
            b,
            value: 1000.0,
        };
        let dim = doc.add_constraint(measure).unwrap();
        doc.set_dim_note(
            dim,
            Some(DimNote {
                prefix: "2×".into(),
                suffix: "TYP".into(),
                ..DimNote::default()
            }),
        );
        let text = doc.add_text(SketchText::new("Stud wall, typ", V(0.0, 200.0), 50.0));
        let note = doc
            .add_annotation(Annotation::Note {
                text: "STUD WALL".into(),
                at: V(100.0, 100.0),
                leaders: Vec::new(),
                style: drift_core::NoteStyle::default(),
            })
            .unwrap();
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(1500.0, 500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 10.0));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        let sheet_note = doc
            .add_sheet_annotation(sheet, SheetAnnotation::note("Stud wall", V(50.0, 50.0)))
            .unwrap();
        let mut d = SheetAnnotation::dimension(port, measure, None);
        if let SheetAnnotation::Dimension { note, .. } = &mut d {
            note.suffix = "TYP".into();
            note.text = "EQ".into();
        }
        let sheet_dim = doc.add_sheet_annotation(sheet, d).unwrap();
        Fixture {
            ed: Editor::new(doc),
            text,
            note,
            dim,
            sheet,
            sheet_note,
            sheet_dim,
        }
    }

    #[test]
    fn words_are_found_by_case_and_whole_word() {
        let f = find("eq");
        assert_eq!(f.matches("EQ and EQUAL, eq."), vec![0..2, 7..9, 14..16]);
        let case = Find {
            match_case: true,
            ..f.clone()
        };
        assert_eq!(case.matches("EQ and EQUAL, eq."), vec![14..16]);
        let whole = Find {
            whole_word: true,
            ..f
        };
        assert_eq!(whole.matches("EQ and EQUAL, eq."), vec![0..2, 14..16]);
        // Nothing to look for finds nothing; matches don't overlap; letters beyond ASCII.
        assert!(find("").matches("anything").is_empty());
        assert_eq!(find("aa").matches("aaaaa"), vec![0..2, 2..4]);
        assert_eq!(find("ø6").matches("4× Ø6 THRU"), vec![4..7]);
        assert_eq!(
            find("ø6").replaced("4× Ø6 THRU", "Ø8"),
            Some(("4× Ø8 THRU".into(), 1))
        );
        // Words that aren't a word (`2×`) are whole wherever they are.
        let times = Find {
            whole_word: true,
            ..find("×")
        };
        assert_eq!(times.matches("2×4").len(), 1);
    }

    #[test]
    fn a_search_looks_where_it_is_told() {
        let f = fixture();
        let hits = |find: &Find, scope: &Scope| -> Vec<TextSpot> {
            find_text(&f.ed.doc, find, scope)
                .into_iter()
                .map(|h| h.spot)
                .collect()
        };
        let stud = find("stud");
        assert_eq!(
            hits(&stud, &Scope::Drawing),
            vec![
                TextSpot::Text(f.text),
                TextSpot::Note(f.note),
                TextSpot::SheetNote(f.sheet, f.sheet_note),
            ]
        );
        assert_eq!(
            hits(&stud, &Scope::Model),
            vec![TextSpot::Text(f.text), TextSpot::Note(f.note)]
        );
        assert_eq!(
            hits(&stud, &Scope::Sheet(f.sheet)),
            vec![TextSpot::SheetNote(f.sheet, f.sheet_note)]
        );
        let picked = Scope::Picked(Picked {
            annotations: vec![AnnotationRef::Annotation(f.note)],
            ..Picked::default()
        });
        assert_eq!(hits(&stud, &picked), vec![TextSpot::Note(f.note)]);
        // A dimension's texts, each its own.
        assert_eq!(
            hits(&find("typ"), &Scope::Drawing),
            vec![
                TextSpot::Text(f.text),
                TextSpot::Dimension(f.dim, DimPart::Suffix),
                TextSpot::SheetDimension(f.sheet, f.sheet_dim, DimPart::Suffix),
            ]
        );
        // The dimensions whose value is replaced, whatever is typed.
        let replaced = replaced_values(&f.ed.doc, &Scope::Drawing);
        assert_eq!(replaced.len(), 1);
        assert_eq!(
            replaced[0].spot,
            TextSpot::SheetDimension(f.sheet, f.sheet_dim, DimPart::Value)
        );
        assert_eq!(replaced[0].text, "EQ");
        assert!(replaced_values(&f.ed.doc, &Scope::Model).is_empty());
    }

    #[test]
    fn replace_all_is_one_step_and_undoes_whole() {
        let mut f = fixture();
        let before = f.ed.doc.clone();
        let depth = f.ed.history.undo_depth();
        let done = f.ed.replace_text(&find("typ"), "TYPICAL", &Scope::Drawing);
        assert_eq!(
            done,
            Replaced {
                count: 3,
                places: 3,
                ..Replaced::default()
            }
        );
        assert_eq!(done.summary(), "Replaced 3 times in 3 places");
        assert_eq!(f.ed.history.undo_depth(), depth + 1);
        assert_eq!(f.ed.doc.text(f.text).unwrap().text, "Stud wall, TYPICAL");
        assert_eq!(f.ed.doc.dim_note(f.dim).unwrap().suffix, "TYPICAL");
        assert_eq!(f.ed.doc.dim_note(f.dim).unwrap().prefix, "2×");
        match f.ed.doc.sheet_annotation(f.sheet, f.sheet_dim) {
            Some(SheetAnnotation::Dimension { note, .. }) => {
                assert_eq!(
                    (note.suffix.as_str(), note.text.as_str()),
                    ("TYPICAL", "EQ")
                );
            }
            other => panic!("a dimension: {other:?}"),
        }
        // Again finds nothing to change (TYPICAL has typ in it, replaced by the same).
        let again =
            f.ed.replace_text(&find("TYPICAL"), "TYPICAL", &Scope::Drawing);
        assert_eq!(again.count, 0);
        assert_eq!(f.ed.history.undo_depth(), depth + 1);
        f.ed.undo();
        assert_eq!(f.ed.history.undo_depth(), depth);
        assert_eq!(f.ed.doc.text(f.text), before.text(f.text));
        assert_eq!(f.ed.doc.dim_note(f.dim), before.dim_note(f.dim));
        assert_eq!(f.ed.doc.sheet(f.sheet), before.sheet(f.sheet));
    }

    #[test]
    fn a_replace_leaves_locked_texts_and_notes_it_would_empty() {
        let mut f = fixture();
        let layer = f.ed.doc.text(f.text).unwrap().layer;
        let mut locked = f.ed.doc.layer(layer).unwrap().clone();
        locked.locked = true;
        f.ed.update_layers(&[(layer, locked)], "Lock");
        let depth = f.ed.history.undo_depth();
        // The model's note and the sheet's are all of what is looked for.
        let whole = Find {
            words: "stud wall".into(),
            ..Find::default()
        };
        let done = f.ed.replace_text(&whole, "", &Scope::Drawing);
        assert_eq!(
            done,
            Replaced {
                count: 0,
                places: 0,
                locked: 1,
                left: 2,
                undone: false,
            }
        );
        assert_eq!(f.ed.history.undo_depth(), depth, "no step for nothing");
        assert_eq!(f.ed.doc.text(f.text).unwrap().text, "Stud wall, typ");
        // A dimension's suffix may go altogether.
        let done = f.ed.replace_text(&find("typ"), "", &Scope::Model);
        assert_eq!((done.count, done.places, done.locked), (1, 1, 1));
        assert_eq!(f.ed.doc.dim_note(f.dim).unwrap().suffix, "");
        assert_eq!(f.ed.history.undo_depth(), depth + 1);
    }

    #[test]
    fn a_sheet_notes_fields_are_kept_whole() {
        assert_eq!(
            field_spans("SEE {view} AT {view_scale|-}"),
            vec![4..10, 14..28]
        );
        // A doubled brace, an empty name and a brace never closed open no field.
        assert!(field_spans("{{number}} {} { | x} {open").is_empty());
        assert_eq!(field_spans("{{a}} {b}"), vec![6..9]);
        let mut f = fixture();
        let note = SheetAnnotation::note("SEE {view} IN VIEW {view_number}", V(80.0, 80.0));
        let id = f.ed.doc.add_sheet_annotation(f.sheet, note).unwrap();
        let text = |ed: &Editor| match ed.doc.sheet_annotation(f.sheet, id) {
            Some(SheetAnnotation::Note { text, .. }) => text.clone(),
            other => panic!("a note: {other:?}"),
        };
        // Only the word outside the fields is found, and only it replaced.
        let hits = find_text(&f.ed.doc, &find("view"), &Scope::Sheet(f.sheet));
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].spot, hits[0].count),
            (TextSpot::SheetNote(f.sheet, id), 1)
        );
        let done =
            f.ed.replace_text(&find("view"), "elevation", &Scope::Drawing);
        assert_eq!((done.count, done.places), (1, 1));
        assert_eq!(text(&f.ed), "SEE {view} IN elevation {view_number}");
        // A whole field is found, and may be made another.
        let done =
            f.ed.replace_text(&find("{view}"), "{view_number}", &Scope::Drawing);
        assert_eq!(done.count, 1);
        assert_eq!(text(&f.ed), "SEE {view_number} IN elevation {view_number}");
        // Nothing but a field's inside to find: nothing found, nothing replaced.
        let done = f.ed.replace_text(&find("number"), "no", &Scope::Drawing);
        assert_eq!(done, Replaced::default());
        // The model's notes have no fields: braces there are only braces.
        assert_eq!(
            find("view").matches_at(TextSpot::Note(f.note), "{view}"),
            vec![1..5]
        );
    }

    #[test]
    fn find_and_replace_reaches_typed_cells_and_not_live_rows() {
        use drift_core::{PaperTable, TableSource};
        let mut f = fixture();
        let mut t = PaperTable::new(TableSource::Sheets, V(20.0, 280.0));
        t.insert_row(0);
        t.set_cell(0, 0, "A-101 {sheet}");
        t.set_cell(0, 1, "A-101");
        t.set_heading(1, "Sheet name");
        let table = SheetAnnotation::Table(t);
        let id = f.ed.doc.add_sheet_annotation(f.sheet, table).unwrap();
        let read = |ed: &Editor| match ed.doc.sheet_annotation(f.sheet, id) {
            Some(SheetAnnotation::Table(t)) => t.clone(),
            other => panic!("a table: {other:?}"),
        };
        let spots = |ed: &Editor, what: &str| -> Vec<TableText> {
            find_text(&ed.doc, &find(what), &Scope::Sheet(f.sheet))
                .into_iter()
                .filter_map(|h| match h.spot {
                    TextSpot::SheetTable(_, _, part) => Some(part),
                    _ => None,
                })
                .collect()
        };
        // The sheet is A-101 too: its row in the index is the drawing's, not the table's.
        assert_eq!(
            spots(&f.ed, "A-101"),
            [TableText::Cell(0, 0), TableText::Cell(0, 1)]
        );
        // (`{sheet}` is a field: kept whole.)
        assert_eq!(
            spots(&f.ed, "sheet"),
            [TableText::Title, TableText::Heading(1)]
        );
        // A replace may empty a cell, and is one step.
        let depth = f.ed.history.undo_depth();
        let on = Scope::Sheet(f.sheet);
        let done = f.ed.replace_text(&find("A-101"), "", &on);
        assert_eq!((done.count, done.places, done.left), (2, 2, 0));
        assert_eq!(read(&f.ed).rows, [[" {sheet}", "", "", ""]]);
        assert_eq!(f.ed.history.undo_depth(), depth + 1);
        // One past what a cell holds is left, not cut.
        let long = "x".repeat(drift_core::tables::MAX_TEXT + 1);
        let done = f.ed.replace_text(&find("Sheet name"), &long, &on);
        assert_eq!((done.count, done.left), (0, 1));
        assert_eq!(read(&f.ed).heading(1), "Sheet name");
    }

    #[test]
    fn a_replace_counts_what_it_changed() {
        let mut f = fixture();
        // A note may not grow past what a text holds.
        let long = "x".repeat(crate::texts::MAX_TEXT_CHARS);
        let depth = f.ed.history.undo_depth();
        let done =
            f.ed.replace_text(&find("stud"), &long, &Scope::Sheet(f.sheet));
        assert_eq!((done.count, done.places, done.left), (0, 0, 1));
        assert_eq!(f.ed.history.undo_depth(), depth);
        assert!(!f.ed.doc.in_transaction());
        assert_eq!(
            done.summary(),
            "Nothing replaced · 1 left as it was: no words would be left, too many, or not \
             allowed"
        );
        let undone = Replaced {
            undone: true,
            ..Replaced::default()
        };
        assert_eq!(undone.summary(), "Nothing replaced: the change was undone");
    }

    #[test]
    fn words_round_a_level_are_found_and_replaced() {
        let mut doc = Document::new();
        let p = doc.add_point(drift_core::DVec2::new(0.0, 100.0));
        let id = doc
            .add_annotation(Annotation::Spot {
                at: drift_core::Anchor::Point(p),
                what: drift_core::SpotKind::Level { datum: None },
                label: drift_core::DVec2::X,
                prefix: "FFL".into(),
                suffix: "TYP".into(),
                text: String::new(),
            })
            .unwrap();
        let mut ed = Editor::new(doc);
        let find = Find {
            words: "ffl".into(),
            ..Default::default()
        };
        let hits = find_text(&ed.doc, &find, &Scope::Drawing);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].spot, TextSpot::Spot(id, SpotPart::Prefix));
        ed.replace_text(&find, "SSL", &Scope::Drawing);
        assert!(
            matches!(ed.doc.annotation(id), Some(Annotation::Spot { prefix, suffix, .. })
                if prefix == "SSL" && suffix == "TYP")
        );
    }

    #[test]
    fn a_bold_word_is_bold_after_the_words_round_it_are_replaced() {
        use drift_core::{NoteRun, NoteStyle};
        let mut doc = Document::new();
        let run = |at, len| NoteRun {
            at,
            len,
            bold: Some(true),
            ..Default::default()
        };
        let note = |text: &str, r: NoteRun| Annotation::Note {
            text: text.into(),
            at: V(0.0, 0.0),
            leaders: Vec::new(),
            style: NoteStyle {
                runs: vec![r],
                ..Default::default()
            },
        };
        let id = doc
            .add_annotation(note("THE OAK FLOOR, THE WALL", run(8, 5)))
            .unwrap();
        let mut ed = Editor::new(doc);
        let runs = |ed: &Editor| match ed.doc.annotation(id) {
            Some(Annotation::Note { text, style, .. }) => {
                let r = style.runs[0];
                let bold: String = text.chars().skip(r.at).take(r.len).collect();
                (text.clone(), bold, style.runs.len())
            }
            _ => panic!("a note"),
        };
        ed.replace_text(&find("the"), "Every", &Scope::Drawing);
        let want = ("Every OAK FLOOR, Every WALL".into(), "FLOOR".into(), 1);
        assert_eq!(runs(&ed), want);
        ed.replace_text(&find("floor"), "BOARDS", &Scope::Drawing);
        assert_eq!(runs(&ed).1, "BOARDS");
        // All of what is put in place of it, though it ends as the old words did.
        ed.replace_text(&find("boards"), "SKIRTING BOARDS", &Scope::Drawing);
        assert_eq!(runs(&ed).1, "SKIRTING BOARDS");
    }
}
