//! The drawing's keynotes.

use super::*;
use crate::keynotes::{self, KeynoteError, folded, key_order};
use crate::{Keynote, KeynoteId, Shows, TableOn};

impl Document {
    /// The drawing's keynotes, in the order they were made.
    pub fn keynotes(&self) -> impl ExactSizeIterator<Item = (KeynoteId, &Keynote)> {
        self.keynotes.iter().map(|(id, k)| (*id, k))
    }

    pub fn keynote(&self, id: KeynoteId) -> Option<&Keynote> {
        self.keynotes.get(&id)
    }

    /// Its keynotes by key ([`key_order`]).
    pub fn keynotes_in_order(&self) -> Vec<(KeynoteId, &Keynote)> {
        let mut all: Vec<_> = self.keynotes().collect();
        all.sort_by_cached_key(|(id, k)| (key_order(&k.key), *id));
        all
    }

    /// The one with `key`, in any case.
    pub fn keynote_by_key(&self, key: &str) -> Option<KeynoteId> {
        let key = folded(key);
        self.keynotes()
            .find(|(_, k)| folded(&k.key) == key)
            .map(|(id, _)| id)
    }

    /// `k` as it can be kept, as keynote `id` or as a new one.
    fn checked_keynote(&self, id: Option<KeynoteId>, k: &Keynote) -> Result<Keynote, KeynoteError> {
        let k = k.settled();
        if k.key.is_empty() {
            return Err(KeynoteError::NoKey);
        }
        match self.keynote_by_key(&k.key) {
            Some(there) if Some(there) != id => {
                let key = self.keynotes.get(&there).map_or(k.key, |t| t.key.clone());
                Err(KeynoteError::Taken(key))
            }
            _ if id.is_none() && self.keynotes.len() >= keynotes::MOST => {
                Err(KeynoteError::TooMany)
            }
            _ => Ok(k),
        }
    }

    pub fn add_keynote(&mut self, keynote: &Keynote) -> Result<KeynoteId, KeynoteError> {
        let keynote = self.checked_keynote(None, keynote)?;
        let id = KeynoteId(self.next_drafting());
        self.touch_key(Key::Keynote(id));
        self.keynotes.insert(id, keynote);
        Ok(id)
    }

    /// Change keynote `id`. Nothing happens to one that isn't there.
    pub fn set_keynote(&mut self, id: KeynoteId, keynote: &Keynote) -> Result<(), KeynoteError> {
        let keynote = self.checked_keynote(Some(id), keynote)?;
        if self.keynotes.get(&id).is_some_and(|k| *k != keynote) {
            self.touch_key(Key::Keynote(id));
            self.keynotes.insert(id, keynote);
        }
        Ok(())
    }

    /// Add keynotes with known ids (loading a file). One with a key that is taken is called
    /// `A3 (2)`; one without a key isn't added. Returns those two kinds: how each was called, and
    /// what it is called now.
    pub fn insert_keynotes(
        &mut self,
        all: impl IntoIterator<Item = (KeynoteId, Keynote)>,
    ) -> Vec<(String, Option<String>)> {
        let mut taken: BTreeSet<String> = self.keynotes().map(|(_, k)| folded(&k.key)).collect();
        let mut changed = Vec::new();
        for (id, was) in all {
            self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
            let mut keynote = was.settled();
            if keynote.key.is_empty() {
                changed.push((was.text, None));
                continue;
            }
            let whole = keynote.key.clone();
            let mut n = 2;
            while !taken.insert(folded(&keynote.key)) {
                let end = format!(" ({n})");
                let room = keynotes::KEY.saturating_sub(end.len());
                let stem: String = whole.chars().take(room).collect();
                keynote.key = format!("{stem}{end}");
                n += 1;
            }
            if keynote.key != whole {
                changed.push((whole, Some(keynote.key.clone())));
            }
            self.touch_key(Key::Keynote(id));
            self.keynotes.insert(id, keynote);
        }
        changed
    }

    /// Put `rows` in the list: a key that is there gets the text, and the group if there is one;
    /// the others are added. How many are new, and how many changed. Nothing is put in if they
    /// would be too many.
    pub fn put_keynotes(
        &mut self,
        rows: &[(String, String, Option<String>)],
    ) -> Result<(usize, usize), KeynoteError> {
        let mut there: BTreeMap<String, KeynoteId> = self
            .keynotes()
            .map(|(id, k)| (folded(&k.key), id))
            .collect();
        let new: BTreeSet<String> = (rows.iter().map(|r| folded(&r.0)))
            .filter(|k| !there.contains_key(k))
            .collect();
        if there.len() + new.len() > keynotes::MOST {
            return Err(KeynoteError::TooMany);
        }
        let (mut added, mut changed) = (0, 0);
        for (key, text, group) in rows {
            let id = there.get(&folded(key)).copied();
            let was = id.and_then(|id| self.keynotes.get(&id));
            let now = Keynote {
                key: was.map_or_else(|| key.clone(), |w| w.key.clone()),
                text: text.clone(),
                group: match (group, was) {
                    (Some(g), _) => g.clone(),
                    (None, Some(w)) => w.group.clone(),
                    (None, None) => String::new(),
                },
            }
            .settled();
            if now.key.is_empty() || was == Some(&now) {
                continue;
            }
            let id = match id {
                Some(id) => {
                    changed += 1;
                    id
                }
                None => {
                    added += 1;
                    KeynoteId(self.next_drafting())
                }
            };
            there.insert(folded(key), id);
            self.touch_key(Key::Keynote(id));
            self.keynotes.insert(id, now);
        }
        Ok((added, changed))
    }

    /// Take keynote `id` out of the list; notes that name it let go of it.
    pub fn remove_keynote(&mut self, id: KeynoteId) {
        if !self.keynotes.contains_key(&id) {
            return;
        }
        self.touch_key(Key::Keynote(id));
        self.keynotes.remove(&id);
        let names = |s: &Sheet| {
            let mut notes = s.annotations.values();
            notes.any(|a| matches!(a, SheetAnnotation::Note { keynote: Some(k), .. } if *k == id))
        };
        let naming: Vec<SheetId> = (self.sheets.iter())
            .filter(|(_, s)| names(s))
            .map(|(s, _)| *s)
            .collect();
        for s in naming {
            // (Settled, its notes let go of it.)
            self.set_sheet(s, self.sheets[&s].clone());
        }
    }

    /// Have the keynotes `of` has, and on each sheet the notes that write one (this drawing being
    /// a copy of it made earlier, that is drawn in its place).
    pub fn follow_keynotes(&mut self, of: &Document) {
        if self.keynotes != of.keynotes {
            let ids: BTreeSet<KeynoteId> = self
                .keynotes
                .keys()
                .chain(of.keynotes.keys())
                .copied()
                .collect();
            for id in ids {
                self.touch_key(Key::Keynote(id));
            }
            self.keynotes = of.keynotes.clone();
        }
        let writes = |s: &Sheet| written_on(s).collect::<Vec<_>>();
        let changed: Vec<(SheetId, Sheet)> = (of.sheets.iter())
            .filter(|(id, s)| {
                self.sheets
                    .get(id)
                    .is_some_and(|was| writes(was) != writes(s))
            })
            .map(|(id, s)| (*id, s.clone()))
            .collect();
        for (id, sheet) in changed {
            self.set_sheet(id, sheet);
        }
    }

    /// How many notes write each keynote, and the numbers of the sheets they are on.
    pub fn keynote_uses(&self) -> BTreeMap<KeynoteId, (usize, Vec<&str>)> {
        let mut out: BTreeMap<KeynoteId, (usize, Vec<&str>)> = BTreeMap::new();
        for (_, s) in self.sheets() {
            for id in written_on(s) {
                let (n, on) = out.entry(id).or_default();
                *n += 1;
                if on.last() != Some(&s.fields.number.as_str()) {
                    on.push(&s.fields.number);
                }
            }
        }
        out
    }

    /// The keynotes a table on `on` lists: those its sheet's notes write, those of every sheet
    /// in the index too, or the whole list.
    pub fn keynotes_shown(&self, shows: Shows, on: &TableOn) -> BTreeSet<KeynoteId> {
        if shows == Shows::All {
            return self.keynotes.keys().copied().collect();
        }
        // (The sheet as it is drawn, which may be a copy with something held over it; and as the
        // drawing has it, which has the note being typed.)
        let own = on.id.and_then(|id| self.sheets.get(&id));
        let own = on.sheet.into_iter().chain(own);
        let others = self
            .sheets
            .values()
            .filter(|s| shows == Shows::Sheets && s.listed);
        own.chain(others)
            .flat_map(written_on)
            .filter(|id| self.keynotes.contains_key(id))
            .collect()
    }
}

/// The keynotes the notes of `sheet` write, once for each note.
fn written_on(sheet: &Sheet) -> impl Iterator<Item = KeynoteId> {
    sheet
        .annotations
        .values()
        .filter_map(SheetAnnotation::writes_keynote)
}
