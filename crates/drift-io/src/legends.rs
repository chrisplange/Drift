//! What legends say, and how each is arranged, in a file (54.11).

use drift_core::tables::MAX_TEXT;
use drift_core::{BlockId, Document, LegendInk, LegendKey, LegendSet, LineType, Rgb};
use serde::{Deserialize, Serialize};

/// What a legend's row is of: a `hatch` or a `solid` (its opacity in percent), of a `color` of its
/// own or in that of its `layer`; a `line_type`; a `block`, and which `type` of it; or else a
/// `layer`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LegendKeyRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hatch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    solid: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    block: Option<String>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    of: Option<u32>,
}

/// The words typed for one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct LegendWordsRecord {
    #[serde(flatten)]
    of: LegendKeyRecord,
    #[serde(default)]
    text: String,
}

/// A legend's own order, and the rows it leaves out.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LegendSetRecord {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    order: Vec<LegendKeyRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden: Vec<LegendKeyRecord>,
}

fn key_record(key: &LegendKey) -> LegendKeyRecord {
    let hex = |c: &Rgb| c.hex();
    let inked = |ink: &LegendInk| match ink {
        LegendInk::Own(c) => LegendKeyRecord {
            color: Some(hex(c)),
            ..LegendKeyRecord::default()
        },
        LegendInk::Layer(l) => LegendKeyRecord {
            layer: Some(l.to_string()),
            ..LegendKeyRecord::default()
        },
    };
    match key {
        LegendKey::Hatch {
            pattern,
            background,
            ink,
        } => LegendKeyRecord {
            hatch: Some(pattern.clone()),
            background: background.as_ref().map(hex),
            ..inked(ink)
        },
        LegendKey::Solid { opacity, ink } => LegendKeyRecord {
            solid: Some(f64::from(*opacity)),
            ..inked(ink)
        },
        LegendKey::LineType(t) => LegendKeyRecord {
            line_type: Some(t.name().to_owned()),
            ..LegendKeyRecord::default()
        },
        LegendKey::Layer(l) => LegendKeyRecord {
            layer: Some(l.to_string()),
            ..LegendKeyRecord::default()
        },
        LegendKey::Block { block, of } => LegendKeyRecord {
            block: Some(block.to_string()),
            of: *of,
            ..LegendKeyRecord::default()
        },
    }
}

/// What a record names: none if it is of a kind this build doesn't know, or isn't whole.
fn parse_key(r: &LegendKeyRecord) -> Option<LegendKey> {
    let layer = || crate::parse_layer_id(r.layer.as_deref()?).ok();
    let color = |c: &Option<String>| c.as_deref().and_then(Rgb::parse);
    let ink = || match &r.color {
        Some(_) => color(&r.color).map(LegendInk::Own),
        None => layer().map(LegendInk::Layer),
    };
    if let Some(pattern) = &r.hatch {
        let background = match &r.background {
            Some(_) => Some(color(&r.background)?),
            None => None,
        };
        return Some(LegendKey::Hatch {
            pattern: pattern.to_lowercase(),
            background,
            ink: ink()?,
        });
    }
    if let Some(opacity) = r.solid {
        let opacity = (0.0..=100.0).contains(&opacity).then_some(opacity)?;
        return Some(LegendKey::Solid {
            opacity: opacity.round() as u8,
            ink: ink()?,
        });
    }
    if let Some(t) = &r.line_type {
        let t = LineType::from_name(t).filter(|t| t.is_stroked())?;
        return Some(LegendKey::LineType(t));
    }
    if let Some(b) = &r.block {
        return Some(LegendKey::Block {
            block: BlockId(crate::parse_prefixed(b, 'b').ok()?),
            of: r.of,
        });
    }
    layer().map(LegendKey::Layer)
}

/// The words of the drawing's legends, less those for what is gone.
pub(crate) fn words_out(doc: &Document) -> Vec<LegendWordsRecord> {
    let all = doc.all_legend_words().iter().filter(|(k, _)| k.is_in(doc));
    all.map(|(k, text)| LegendWordsRecord {
        of: key_record(k),
        text: text.clone(),
    })
    .collect()
}

/// Read them. Dropped are those for what isn't there, blank ones and one said twice, and those of a
/// kind this build doesn't know. Handed back: the records as the file had them, if any was
/// dropped that this build does know.
pub(crate) fn read_words(
    doc: &mut Document,
    records: Vec<LegendWordsRecord>,
) -> Option<Vec<LegendWordsRecord>> {
    let mut met = std::collections::HashSet::new();
    let mut words = Vec::new();
    let mut dropped = false;
    for r in &records {
        let Some(key) = parse_key(&r.of) else {
            continue;
        };
        let text: String = r.text.chars().take(MAX_TEXT).collect();
        if key.is_in(doc) && !text.trim().is_empty() && met.insert(key.clone()) {
            dropped |= text.len() != r.text.len();
            words.push((key, text));
        } else {
            dropped = true;
        }
    }
    doc.put_legend_words(words);
    dropped.then_some(records)
}

/// A legend's arrangement as it is written: nothing of what isn't in `doc`, if that is given.
pub(crate) fn set_record(doc: Option<&Document>, set: &LegendSet) -> Option<LegendSetRecord> {
    let keys = |all: &[LegendKey]| -> Vec<LegendKeyRecord> {
        all.iter()
            .filter(|k| doc.is_none_or(|d| k.is_in(d)))
            .map(key_record)
            .collect()
    };
    let record = LegendSetRecord {
        order: keys(&set.order),
        hidden: keys(&set.hidden),
    };
    (!record.order.is_empty() || !record.hidden.is_empty()).then_some(record)
}

pub(crate) fn parse_set(r: &LegendSetRecord) -> LegendSet {
    let keys = |all: &[LegendKeyRecord]| {
        let mut out: Vec<LegendKey> = Vec::new();
        for key in all.iter().filter_map(parse_key) {
            if !out.contains(&key) {
                out.push(key);
            }
        }
        out
    };
    LegendSet {
        order: keys(&r.order),
        hidden: keys(&r.hidden),
    }
}
