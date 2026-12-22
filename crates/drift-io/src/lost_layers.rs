//! Layers a file's walls, openings, fills and underlays name but it doesn't have.
//!
//! Builds before #808 deleted a layer from under its walls and openings (and underlays), and
//! the wall's fill followed the wall back onto it when walls were next made again. Such a file
//! was saved, and refused on opening. All else was on the first layer by then, so these are
//! put there too. An entity, a copy or a text on a layer that isn't there is still refused:
//! no build left one.

use std::collections::{BTreeMap, HashSet};

use drift_core::LayerId;

use crate::{FileRecord, parse_layer_id};

/// The layer the file has for each record put on the first one, by the record's id.
#[derive(Default)]
pub(crate) struct LostLayers(BTreeMap<String, String>);

impl LostLayers {
    /// Put what is on a layer the file doesn't have on its first layer. Returns what was, and
    /// a note on it.
    pub(crate) fn mend(file: &mut FileRecord) -> (Self, Option<String>) {
        let mut have: HashSet<LayerId> = file
            .layers
            .iter()
            .filter_map(|l| parse_layer_id(&l.id).ok())
            .collect();
        have.insert(LayerId::DEFAULT);
        // (An id that isn't a layer's is refused as it is read.)
        let gone = |l: &str| parse_layer_id(l).is_ok_and(|l| !have.contains(&l));
        let mut lost = BTreeMap::new();
        let mut put = |id: &str, layer: &mut String| {
            let is = gone(layer);
            if is {
                let was = std::mem::replace(layer, LayerId::DEFAULT.to_string());
                lost.insert(id.to_owned(), was);
            }
            usize::from(is)
        };
        let mut counts = [0usize; 4];
        for w in &mut file.walls {
            counts[0] += put(&w.id, &mut w.layer);
        }
        for o in &mut file.openings {
            counts[1] += o.layer.as_mut().map_or(0, |l| put(&o.id, l));
        }
        for f in &mut file.fills {
            counts[2] += f.layer.as_mut().map_or(0, |l| put(&f.id, l));
        }
        for u in &mut file.underlays {
            counts[3] += u.layer.as_mut().map_or(0, |l| put(&u.id, l));
        }
        let said: Vec<String> = counts
            .into_iter()
            .zip(["wall", "opening", "fill", "underlay"])
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| format!("{n} {what}{}", if n == 1 { "" } else { "s" }))
            .collect();
        let note = (!said.is_empty()).then(|| {
            format!(
                "a deleted layer still named by {} (now on the first layer)",
                said.join(", ")
            )
        });
        (Self(lost), note)
    }

    /// The layer record `id` had in the file, if it was put on the first one.
    pub(crate) fn of(&self, id: &str) -> Option<&String> {
        self.0.get(id)
    }

    /// The layers that were named, whose ids aren't to be used again for others.
    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.values().map(String::as_str)
    }
}
