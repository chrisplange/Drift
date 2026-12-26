//! Keynotes in a file (54.10).

use drift_core::{Keynote, KeynoteId};
use serde::{Deserialize, Serialize};

use crate::LoadError;

/// A keynote of the drawing's list.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct KeynoteRecord {
    id: String,
    #[serde(default)]
    key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    group: String,
}

pub(crate) fn keynote_record((id, k): (KeynoteId, &Keynote)) -> KeynoteRecord {
    KeynoteRecord {
        id: id.to_string(),
        key: k.key.clone(),
        text: k.text.clone(),
        group: k.group.clone(),
    }
}

fn parse_keynote(r: &KeynoteRecord) -> Result<(KeynoteId, Keynote), LoadError> {
    let id = crate::parse_prefixed(&r.id, 'h')?;
    if id >= u32::MAX / 2 {
        return Err(LoadError::BadId(r.id.clone()));
    }
    let keynote = Keynote {
        key: r.key.clone(),
        text: r.text.clone(),
        group: r.group.clone(),
    };
    Ok((KeynoteId(id), keynote))
}

/// Read the drawing's keynotes. One that can't be kept as it is, is made to fit rather than the
/// file refused: a key that is taken gets a number, one without a key is left out. Handed back:
/// the records as the file had them, if any was changed.
pub(crate) fn insert_all(
    doc: &mut drift_core::Document,
    records: Vec<KeynoteRecord>,
    said: &mut Vec<String>,
) -> Result<Option<Vec<KeynoteRecord>>, LoadError> {
    let mut ids = std::collections::BTreeSet::new();
    let mut all = Vec::with_capacity(records.len());
    for r in &records {
        let (id, keynote) = parse_keynote(r)?;
        if !ids.insert(id) || doc.room(drift_core::RoomId(id.0)).is_some() {
            return Err(LoadError::DuplicateId(r.id.clone()));
        }
        all.push((id, keynote));
    }
    let long = |s: &str, most: usize| s.trim().chars().count() > most;
    let cut = all.iter().filter(|(_, k)| {
        use drift_core::keynotes::{GROUP, KEY, TEXT};
        long(&k.key, KEY) || long(&k.text, TEXT) || long(&k.group, GROUP)
    });
    match cut.count() {
        0 => {}
        1 => said.push("1 keynote was too long and was cut".into()),
        n => said.push(format!("{n} keynotes were too long and were cut")),
    }
    let as_it_is = all.iter().all(|(_, k)| k.settled() == *k);
    let changed = doc.insert_keynotes(all);
    let without = changed.iter().filter(|c| c.1.is_none()).count();
    for (was, now) in &changed {
        if let Some(now) = now {
            said.push(format!("Two keynotes were called {was}: one is {now} now"));
        }
    }
    if without > 0 {
        let s = if without == 1 { "" } else { "s" };
        said.push(format!("{without} keynote{s} without a key left out"));
    }
    Ok((!as_it_is || !changed.is_empty()).then_some(records))
}
