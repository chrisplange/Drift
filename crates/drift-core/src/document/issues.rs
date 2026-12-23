//! The drawing's revisions: one list of them, each on any of its sheets.
//!
//! A sheet's row from the list names its entry ([`Revision::issue`]) and always holds the
//! entry's text: [`Document::settle_sheet`] keeps it so, so whatever reads a sheet's
//! revisions (its table, its title block, its notes, the file) needs to know nothing of the
//! list.

use super::*;
use crate::tables::is_iso_date;
use crate::{Issue, IssueId, Revision};

impl Document {
    /// The drawing's revisions, first to last.
    pub fn issues(&self) -> &[(IssueId, Issue)] {
        &self.issues
    }

    pub fn issue(&self, id: IssueId) -> Option<&Issue> {
        self.issues.iter().find(|(i, _)| *i == id).map(|(_, x)| x)
    }

    /// Add a revision at the end of the list. It is on no sheet yet
    /// ([`Self::put_issue_on`]).
    pub fn add_issue(&mut self, issue: Issue) -> IssueId {
        let id = IssueId(self.next_drafting());
        self.touch_key(Key::Issues);
        self.issues.push((id, issue));
        id
    }

    /// Add a revision with a known id at the end of the list (loading a file).
    pub fn insert_issue(&mut self, id: IssueId, issue: Issue) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        self.touch_key(Key::Issues);
        self.issues.push((id, issue));
    }

    /// Change a revision, and its row on every sheet that has it.
    pub fn set_issue(&mut self, id: IssueId, issue: Issue) {
        let Some(k) = self
            .issues
            .iter()
            .position(|(i, x)| *i == id && *x != issue)
        else {
            return;
        };
        self.touch_key(Key::Issues);
        self.issues[k].1 = issue;
        self.settle_linked_sheets();
    }

    /// Move a revision to place `to` of the list; its rows take that order on every sheet.
    pub fn move_issue(&mut self, id: IssueId, to: usize) {
        let to = to.min(self.issues.len().saturating_sub(1));
        let Some(from) = self.issues.iter().position(|(i, _)| *i == id) else {
            return;
        };
        if from == to {
            return;
        }
        self.touch_key(Key::Issues);
        let entry = self.issues.remove(from);
        self.issues.insert(to, entry);
        self.settle_linked_sheets();
    }

    /// Take a revision off the list, and its row off every sheet.
    pub fn remove_issue(&mut self, id: IssueId) {
        if self.issue(id).is_none() {
            return;
        }
        // (The rows first: without its entry a row would stay, as the sheet's own.)
        let on: Vec<SheetId> = self.sheets_with_issue(id).collect();
        for sheet in on {
            self.put_issue_on(id, sheet, false);
        }
        self.touch_key(Key::Issues);
        self.issues.retain(|(i, _)| *i != id);
    }

    /// The sheets that have a revision.
    pub fn sheets_with_issue(&self, id: IssueId) -> impl Iterator<Item = SheetId> {
        self.sheets()
            .filter(move |(_, s)| s.revisions.iter().any(|r| r.issue == Some(id)))
            .map(|(s, _)| s)
    }

    /// Put a revision on a sheet, or take it off.
    pub fn put_issue_on(&mut self, id: IssueId, sheet: SheetId, on: bool) {
        let (Some(issue), Some(s)) = (self.issue(id), self.sheet(sheet)) else {
            return;
        };
        if s.revisions.iter().any(|r| r.issue == Some(id)) == on {
            return;
        }
        let row = issue.row(id);
        let mut s = s.clone();
        if on {
            // (Settling puts it in the list's order.)
            s.revisions.push(row);
        } else {
            s.revisions.retain(|r| r.issue != Some(id));
        }
        self.set_sheet(sheet, s);
    }

    /// Whether any sheet has a revision of its own, not the list's.
    pub fn has_own_revisions(&self) -> bool {
        self.sheets().any(|(_, s)| {
            s.revisions
                .iter()
                .any(|r| r.issue.is_none() && !r.is_blank())
        })
    }

    /// Make the sheets' own revisions the drawing's: rows that read the same on several
    /// sheets become one entry. Every sheet's revision table stays as it is, so a row whose entry
    /// would have to stand elsewhere in the table is left the sheet's own. Returns how many
    /// rows were linked.
    pub fn collect_revisions(&mut self) -> usize {
        let mut linked = 0;
        let ids: Vec<SheetId> = self.sheets.keys().copied().collect();
        for id in ids {
            let Some(mut sheet) = self.sheet(id).cloned() else {
                continue;
            };
            let place = |doc: &Self, i: IssueId| doc.issues.iter().position(|(x, _)| *x == i);
            // Where in the list the next row down may be from.
            let mut cursor = 0;
            for k in 0..sheet.revisions.len() {
                let row = &sheet.revisions[k];
                if let Some(at) = row.issue.and_then(|i| place(self, i)) {
                    cursor = at + 1;
                    continue;
                }
                if row.is_blank() {
                    continue;
                }
                let below = sheet.revisions[k + 1..].iter().find_map(|r| r.issue);
                let end = below
                    .and_then(|i| place(self, i))
                    .unwrap_or(self.issues.len());
                let same = |(_, x): &(IssueId, Issue)| x.reads_as(row);
                let between = self.issues.get(cursor..end).unwrap_or_default();
                let (at, issue) = if let Some(at) = between.iter().position(same) {
                    (cursor + at, self.issues[cursor + at].0)
                } else if self.issues.iter().any(same) {
                    continue;
                } else {
                    // Anywhere in between keeps this sheet's order: by its date where every date
                    // there says, else last.
                    let entry = Issue::of(row);
                    let dated = between.iter().all(|(_, x)| is_iso_date(&x.date));
                    let later = |(_, x): &(IssueId, Issue)| x.date > entry.date;
                    let at = match between.iter().position(later) {
                        Some(k) if dated && is_iso_date(&entry.date) => cursor + k,
                        _ => cursor + between.len(),
                    };
                    let issue = IssueId(self.next_drafting());
                    self.touch_key(Key::Issues);
                    self.issues.insert(at, (issue, entry));
                    (at, issue)
                };
                cursor = at + 1;
                sheet.revisions[k].issue = Some(issue);
                linked += 1;
            }
            self.set_sheet(id, sheet);
        }
        linked
    }

    /// Bring every sheet with a row from the list up to date with it.
    fn settle_linked_sheets(&mut self) {
        let linked: Vec<(SheetId, Sheet)> = self
            .sheets()
            .filter(|(_, s)| s.revisions.iter().any(|r| r.issue.is_some()))
            .map(|(id, s)| (id, s.clone()))
            .collect();
        for (id, s) in linked {
            self.set_sheet(id, s);
        }
    }

    /// `sheet`'s revisions as this drawing keeps them: a row from the list holds its entry's
    /// text, and such rows stand in the list's order among the places they have (the sheet's
    /// own rows stay where they are). One whose entry isn't there, or that is there twice, is
    /// the sheet's own, with the text it has. Returns whether anything changed.
    pub(super) fn settle_revisions(&self, sheet: &mut Sheet) -> bool {
        let mut changed = false;
        let mut seen = BTreeSet::new();
        let mut linked: Vec<(usize, usize)> = Vec::new();
        for (k, r) in sheet.revisions.iter_mut().enumerate() {
            let Some(id) = r.issue else {
                continue;
            };
            match self.issues.iter().position(|(i, _)| *i == id) {
                Some(at) if seen.insert(id) => linked.push((at, k)),
                _ => {
                    r.issue = None;
                    changed = true;
                }
            }
        }
        let places: Vec<usize> = linked.iter().map(|(_, k)| *k).collect();
        linked.sort_unstable();
        for ((at, _), k) in linked.into_iter().zip(places) {
            let (id, issue) = &self.issues[at];
            let row: Revision = issue.row(*id);
            if sheet.revisions[k] != row {
                sheet.revisions[k] = row;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::History;

    fn issue(rev: &str, description: &str) -> Issue {
        Issue {
            rev: rev.into(),
            date: "2026-12-23".into(),
            description: description.into(),
            by: "CP".into(),
            ..Issue::default()
        }
    }

    fn own(rev: &str, description: &str) -> Revision {
        Revision {
            issue: None,
            ..issue(rev, description).row(IssueId(0))
        }
    }

    fn sheets(doc: &mut Document, n: usize) -> Vec<SheetId> {
        (0..n)
            .map(|k| doc.add_sheet(Sheet::new(&format!("A-10{k}"))))
            .collect()
    }

    fn give(doc: &mut Document, sheet: SheetId, rows: Vec<Revision>) {
        let mut s = doc.sheet(sheet).unwrap().clone();
        s.revisions = rows;
        doc.set_sheet(sheet, s);
    }

    /// What a sheet's table reads.
    fn rows(doc: &Document, sheet: SheetId) -> Vec<String> {
        let s = doc.sheet(sheet).unwrap();
        let text = |r: &Revision| format!("{} {} {} {}", r.rev, r.date, r.description, r.by);
        s.revisions.iter().map(text).collect()
    }

    fn links(doc: &Document, sheet: SheetId) -> Vec<Option<IssueId>> {
        let s = doc.sheet(sheet).unwrap();
        s.revisions.iter().map(|r| r.issue).collect()
    }

    fn revs(doc: &Document, sheet: SheetId) -> String {
        let s = doc.sheet(sheet).unwrap();
        s.revisions.iter().map(|r| r.rev.as_str()).collect()
    }

    #[test]
    fn editing_an_issue_changes_the_row_on_every_sheet_that_has_it() {
        let mut doc = Document::new();
        let on = sheets(&mut doc, 3);
        let a = doc.add_issue(issue("A", "First issue"));
        doc.put_issue_on(a, on[0], true);
        doc.put_issue_on(a, on[1], true);
        let before = doc.clone();
        let mut history = History::default();
        doc.begin();
        let to = Issue {
            rev: "B".into(),
            date: "2027-01-05".into(),
            description: "For permit".into(),
            by: "XY".into(),
            to: "Client".into(),
            issued: true,
        };
        doc.set_issue(a, to.clone());
        history.push(doc.commit("Edit revision"));
        for s in [on[0], on[1]] {
            assert_eq!(rows(&doc, s), ["B 2027-01-05 For permit XY"]);
        }
        assert!(rows(&doc, on[2]).is_empty());
        assert_eq!(doc.issue(a), Some(&to));
        history.undo(&mut doc);
        assert!(doc == before);
        assert_eq!(doc.issues(), before.issues());
        history.redo(&mut doc);
        assert_eq!(rows(&doc, on[0]), ["B 2027-01-05 For permit XY"]);
    }

    #[test]
    fn a_linked_row_keeps_the_lists_order_and_own_rows_stay_put() {
        let mut doc = Document::new();
        let on = sheets(&mut doc, 1)[0];
        let a = doc.add_issue(issue("A", "First"));
        let b = doc.add_issue(issue("B", "Second"));
        doc.put_issue_on(b, on, true);
        let mut s = doc.sheet(on).unwrap().clone();
        s.revisions.push(own("x", "The sheet's"));
        doc.set_sheet(on, s);
        doc.put_issue_on(a, on, true);
        assert_eq!(revs(&doc, on), "AxB");
        doc.move_issue(a, 1);
        assert_eq!(revs(&doc, on), "BxA");
        assert_eq!(links(&doc, on), [Some(b), None, Some(a)]);
        doc.move_issue(a, 0);
        assert_eq!(revs(&doc, on), "AxB");
        // Typed over in a sheet written whole, the entry's text comes back.
        let mut s = doc.sheet(on).unwrap().clone();
        s.revisions[0].description = "Typed".into();
        doc.set_sheet(on, s);
        assert_eq!(rows(&doc, on)[0], "A 2026-12-23 First CP");
    }

    #[test]
    fn removing_an_issue_takes_its_row_off_every_sheet() {
        let mut doc = Document::new();
        let on = sheets(&mut doc, 2);
        let a = doc.add_issue(issue("A", "First"));
        for s in &on {
            doc.put_issue_on(a, *s, true);
        }
        let before = doc.clone();
        let mut history = History::default();
        doc.begin();
        doc.remove_issue(a);
        history.push(doc.commit("Delete revision"));
        assert!(doc.issues().is_empty());
        assert!(on.iter().all(|s| rows(&doc, *s).is_empty()));
        history.undo(&mut doc);
        assert!(doc == before);
        assert_eq!(doc.sheets_with_issue(a).count(), 2);
        assert!(doc.holds_id(&a.to_string()));
    }

    #[test]
    fn a_row_whose_issue_is_gone_keeps_its_text() {
        let mut doc = Document::new();
        let on = sheets(&mut doc, 1)[0];
        let a = doc.add_issue(issue("A", "First"));
        let gone = Revision {
            issue: Some(IssueId(9_999)),
            ..own("Z", "From elsewhere")
        };
        let row = issue("A", "First").row(a);
        give(&mut doc, on, vec![gone, row.clone(), row]);
        assert_eq!(links(&doc, on), [None, Some(a), None]);
        assert_eq!(
            rows(&doc, on),
            [
                "Z 2026-12-23 From elsewhere CP",
                "A 2026-12-23 First CP",
                "A 2026-12-23 First CP"
            ]
        );
    }

    #[test]
    fn collecting_revisions_changes_no_sheets_table() {
        let mut doc = Document::new();
        let on = sheets(&mut doc, 5);
        let (a, b, c) = (own("A", "First"), own("B", "Second"), own("C", "Third"));
        let other_by = Revision {
            by: "XY".into(),
            ..b.clone()
        };
        give(&mut doc, on[0], vec![a.clone(), b.clone()]);
        give(
            &mut doc,
            on[1],
            vec![a.clone(), Revision::default(), c.clone()],
        );
        give(&mut doc, on[2], vec![a.clone(), other_by]);
        // The other way round from the first sheet.
        give(&mut doc, on[3], vec![b.clone(), a.clone()]);
        let before: Vec<_> = on.iter().map(|s| rows(&doc, *s)).collect();
        assert!(doc.has_own_revisions());
        let linked = doc.collect_revisions();
        let after: Vec<_> = on.iter().map(|s| rows(&doc, *s)).collect();
        assert_eq!(before, after);
        // A is one entry on three sheets; the two that differ only in By are two.
        let first = doc.issues().iter().find(|(_, x)| x.rev == "A").unwrap().0;
        assert_eq!(doc.sheets_with_issue(first).count(), 3);
        assert_eq!(doc.issues().iter().filter(|(_, x)| x.rev == "B").count(), 2);
        assert_eq!(links(&doc, on[1])[1], None, "a blank row is left");
        // The last sheet's A would have to stand over its B: it stays its own.
        let last = links(&doc, on[3]);
        assert!(last[0].is_some() && last[1].is_none(), "{last:?}");
        assert_eq!(linked, 7);
        assert_eq!(doc.collect_revisions(), 0, "nothing more to collect");
        // The list goes by date where a sheet's order leaves it open.
        let mut dated = Document::new();
        let three = sheets(&mut dated, 3);
        let row = |rev: &str, month: u32| Revision {
            date: format!("2026-{month:02}-01"),
            ..own(rev, "x")
        };
        give(&mut dated, three[0], vec![row("A", 1), row("B", 2)]);
        give(&mut dated, three[1], vec![row("A", 1), row("D", 4)]);
        give(&mut dated, three[2], vec![row("C", 3)]);
        let printed = |doc: &Document| {
            let keys = ["rev", "date", "description", "by", "sheets"];
            doc.table_rows(crate::TableSource::Revisions, &keys)
        };
        let was = printed(&dated);
        dated.collect_revisions();
        let list: String = dated.issues().iter().map(|(_, i)| i.rev.as_str()).collect();
        assert_eq!(list, "ABCD");
        assert_eq!(printed(&dated), was);
        // A row above one linked to the list's first entry can't be a later entry's.
        let second = doc.issues()[1].1.clone();
        let first_row = doc.issues()[0].1.row(doc.issues()[0].0);
        let above = Revision {
            issue: None,
            ..second.row(IssueId(0))
        };
        give(&mut doc, on[4], vec![above, first_row]);
        let was = rows(&doc, on[4]);
        assert_eq!(doc.collect_revisions(), 0);
        assert_eq!(rows(&doc, on[4]), was);
        assert_eq!(links(&doc, on[4])[0], None);
    }
}
