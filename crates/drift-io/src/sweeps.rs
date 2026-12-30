//! Sweeps in `.drift` files: the `sweeps` table (an addition at format 54, fixture `v54.31`).
//! Older 54 builds pass over it and keep it when they save; the curves a sweep made are
//! ordinary entities, so a file opens without regenerating anything.
//!
//! What a sweep made is written by key, as strings. A line of the profile goes by its lasting
//! number in `lines`, a curve of the path by its id:
//!
//! - a curve: `3:e12.0` (the first curve of line 3 along e12), `3:e12.start` and `3:e12.end`
//!   (line 3 carried straight on from the mitre to the start of e12, and past its end),
//!   `mitre:e12.0` (the first curve of the mitre after e12), or `cap:start` and `cap:end`;
//! - a point: `start:CURVE`, `end:CURVE`, `h0:CURVE` or `h1:CURVE` (a pen curve's handles).

use std::collections::{BTreeMap, HashSet};

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Block, BlockId, Document, EntityId, Side, Sweep, SweepId, SweepMade, SweepPart, SweepPoint,
};
use serde::{Deserialize, Serialize};

use crate::arrays::{AmountRecord, amount, read_amount};
use crate::{LoadError, Maker, parse_id, parse_prefixed, take_made};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SweepRecord {
    id: String,
    /// The path's curves in travel order.
    source: Vec<String>,
    /// `left` or `right` of travel (a whole circle's or ellipse's `left` is outward).
    side: String,
    /// The block that is the profile, and which of its types (none: as drawn).
    profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<u32>,
    /// That type's name: an older build can delete the type and give its number to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set_name: Option<String>,
    /// How far from the path the profile starts (none: on it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reveal: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    flip: bool,
    /// Whether the start and the end are closed (none: both are).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caps: Option<[bool; 2]>,
    /// Whether mitres are drawn (none: they are).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mitres: Option<bool>,
    /// The path was drawn for the sweep, and goes with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    own_path: bool,
    /// How far across the profile each of its lines was, by number.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lines: BTreeMap<u16, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    curves: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    points: BTreeMap<String, String>,
}

/// How an error names a sweep and what it made.
const SWEEPS: Maker = Maker {
    many: "objects",
    curve: "a sweep's curve",
    point: "a sweep's point",
};

// ----- Keys as strings ------------------------------------------------------------------------

fn end_name(last: bool) -> &'static str {
    if last { "end" } else { "start" }
}

fn part_key(p: SweepPart) -> String {
    match p {
        SweepPart::Along { line, of, n } => format!("{line}:{of}.{n}"),
        SweepPart::CarriedOn { line, of, last } => format!("{line}:{of}.{}", end_name(last)),
        SweepPart::Mitre { after, n } => format!("mitre:{after}.{n}"),
        SweepPart::Cap { last } => format!("cap:{}", end_name(last)),
    }
}

fn point_key(p: SweepPoint) -> String {
    match p {
        SweepPoint::Start(p) => format!("start:{}", part_key(p)),
        SweepPoint::End(p) => format!("end:{}", part_key(p)),
        SweepPoint::Handle(p, h) => format!("h{h}:{}", part_key(p)),
    }
}

fn parse_part_key(s: &str) -> Result<SweepPart, LoadError> {
    let bad = || LoadError::BadId(s.to_owned());
    let end = |t: &str| match t {
        "start" => Some(false),
        "end" => Some(true),
        _ => None,
    };
    let (kind, rest) = s.split_once(':').ok_or_else(bad)?;
    if kind == "cap" {
        let last = end(rest).ok_or_else(bad)?;
        return Ok(SweepPart::Cap { last });
    }
    let (of, n) = rest.split_once('.').ok_or_else(bad)?;
    let of = parse_id(of)?;
    let number = |t: &str| t.parse::<u16>().map_err(|_| bad());
    Ok(match (kind, end(n)) {
        ("mitre", _) => SweepPart::Mitre {
            after: of,
            n: number(n)?,
        },
        (line, Some(last)) => SweepPart::CarriedOn {
            line: number(line)?,
            of,
            last,
        },
        (line, None) => SweepPart::Along {
            line: number(line)?,
            of,
            n: number(n)?,
        },
    })
}

fn parse_point_key(s: &str) -> Result<SweepPoint, LoadError> {
    let bad = || LoadError::BadId(s.to_owned());
    let (kind, part) = s.split_once(':').ok_or_else(bad)?;
    let part = parse_part_key(part)?;
    Ok(match kind {
        "start" => SweepPoint::Start(part),
        "end" => SweepPoint::End(part),
        "h0" => SweepPoint::Handle(part, 0),
        "h1" => SweepPoint::Handle(part, 1),
        _ => return Err(bad()),
    })
}

// ----- Writing --------------------------------------------------------------------------------

/// The drawing's sweeps as files have them.
pub(crate) fn records(doc: &Document) -> Vec<SweepRecord> {
    let all = doc.sweeps();
    all.map(|(id, s)| sweep_record(doc, id, s)).collect()
}

fn sweep_record(doc: &Document, id: SweepId, s: &Sweep) -> SweepRecord {
    let live = |e: &EntityId| doc.contains(*e);
    SweepRecord {
        id: id.to_string(),
        source: (s.source.iter().filter(|c| live(c)))
            .map(|c| c.to_string())
            .collect(),
        side: match s.side {
            Side::Left => "left",
            Side::Right => "right",
        }
        .into(),
        profile: s.profile.to_string(),
        set: (s.set != AS_DRAWN).then_some(s.set),
        set_name: doc
            .block(s.profile)
            .and_then(|b| b.sets.get(&s.set))
            .filter(|t| t.is_type())
            .map(|t| t.name.clone()),
        reveal: (s.reveal.value != 0.0 || s.reveal.expr.is_some())
            .then(|| amount(&s.reveal))
            .flatten(),
        flip: s.flip,
        caps: (s.caps != [true, true]).then_some(s.caps),
        mitres: (!s.mitres).then_some(false),
        own_path: s.own_path,
        lines: s.lines.clone(),
        curves: (s.made.curves.iter().filter(|(_, e)| live(e)))
            .map(|(k, e)| (part_key(*k), e.to_string()))
            .collect(),
        points: (s.made.points.iter().filter(|(_, e)| live(e)))
            .map(|(k, e)| (point_key(*k), e.to_string()))
            .collect(),
    }
}

// ----- Reading --------------------------------------------------------------------------------

/// The set a sweep is drawn with now, of those of its profile, where the file has it as `set`,
/// called `name`; and what to say if it isn't the same one. An older build passes sweeps over,
/// and a type deleted there leaves its number for the next one made.
fn set_now(block: &Block, set: Option<u32>, name: Option<&str>) -> (u32, Option<String>) {
    let Some(set) = set.filter(|s| *s != AS_DRAWN) else {
        return (AS_DRAWN, None);
    };
    let there = block.sets.get(&set);
    let Some(name) = name else {
        // (A copy's own values: a number that is a type now was given to another.)
        return match there {
            Some(s) if !s.is_type() => (set, None),
            _ => (AS_DRAWN, Some("the values it had are gone".into())),
        };
    };
    if there.is_some_and(|s| s.is_type() && s.name == name) {
        return (set, None);
    }
    if let Some(other) = block.type_named(name) {
        return (other, None);
    }
    match there.filter(|s| s.is_type()) {
        // (Renamed, or another one: there is no telling which.)
        Some(s) => {
            let now = &s.name;
            (
                set,
                Some(format!(
                    "its type \u{201c}{name}\u{201d} is \u{201c}{now}\u{201d} now"
                )),
            )
        }
        None => (
            AS_DRAWN,
            Some(format!("its type \u{201c}{name}\u{201d} is gone")),
        ),
    }
}

/// Read the sweeps into `doc` (after its blocks and everything else that makes curves). What an
/// older build could have left is put right: a curve of the path, a piece or a type that was
/// deleted is passed over (the type is said), and a sweep whose path or profile is gone is left out, its curves
/// plain. What only a hand edit could make (a curve two things made, a key naming a point) is
/// refused. Returns notes on what was left out.
pub(crate) fn insert_all(
    doc: &mut Document,
    sweeps: Vec<SweepRecord>,
) -> Result<Vec<String>, LoadError> {
    let mut notes = Vec::new();
    if sweeps.is_empty() {
        return Ok(notes);
    }
    let mut seen: HashSet<EntityId> = doc.generated_entities();
    let mut read: Vec<(SweepId, Sweep)> = Vec::with_capacity(sweeps.len());
    for r in sweeps {
        let id = SweepId(parse_prefixed(&r.id, 'S')?);
        if read.iter().any(|(other, _)| *other == id) {
            return Err(LoadError::DuplicateId(r.id));
        }
        let side = match r.side.as_str() {
            "left" => Side::Left,
            "right" => Side::Right,
            _ => {
                return Err(LoadError::InvalidField {
                    id: r.id,
                    field: "side",
                });
            }
        };
        let reveal = r.reveal.map(read_amount).unwrap_or_default();
        if !(reveal.value.is_finite() && r.lines.values().all(|x| x.is_finite())) {
            return Err(LoadError::NonFinite(r.id));
        }
        let mut made = SweepMade::default();
        for (k, e) in &r.curves {
            if let Some(e) = take_made(doc, &mut seen, &SWEEPS, e, false)? {
                made.curves.insert(parse_part_key(k)?, e);
            }
        }
        for (k, e) in &r.points {
            if let Some(e) = take_made(doc, &mut seen, &SWEEPS, e, true)? {
                made.points.insert(parse_point_key(k)?, e);
            }
        }
        let mut source = Vec::with_capacity(r.source.len());
        for c in &r.source {
            let c = parse_id(c)?;
            // (Once each: a path goes along a curve once.)
            if doc.get(c).is_some_and(|e| !e.kind.is_point()) && !source.contains(&c) {
                source.push(c);
            }
        }
        if source.is_empty() {
            notes.push(format!("sweep {id} (its path is gone)"));
            continue;
        }
        let profile = BlockId(parse_prefixed(&r.profile, 'b')?);
        let Some(block) = doc.block(profile) else {
            notes.push(format!("sweep {id} (its profile is gone)"));
            continue;
        };
        let (set, note) = set_now(block, r.set, r.set_name.as_deref());
        notes.extend(note.map(|n| format!("sweep {id}: {n}")));
        let sweep = Sweep {
            set,
            reveal,
            flip: r.flip,
            caps: r.caps.unwrap_or([true, true]),
            mitres: r.mitres.unwrap_or(true),
            own_path: r.own_path,
            lines: r.lines,
            made,
            ..Sweep::new(source, side, profile)
        };
        read.push((id, sweep));
    }
    // (Along a curve a sweep made, which only a hand edit could say, one would chase itself.)
    let of_sweeps: HashSet<EntityId> = (read.iter())
        .flat_map(|(_, s)| s.made.curves.values().copied())
        .collect();
    for (id, s) in read {
        if s.source.iter().any(|c| of_sweeps.contains(c)) {
            notes.push(format!("sweep {id} (its path is of a sweep's curves)"));
            continue;
        }
        doc.insert_sweep(id, s).map_err(LoadError::Document)?;
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_back_as_written() {
        let of = EntityId(12);
        let along = SweepPart::Along { line: 3, of, n: 1 };
        let carried = |last| SweepPart::CarriedOn { line: 0, of, last };
        let mitre = SweepPart::Mitre { after: of, n: 2 };
        let cap = |last| SweepPart::Cap { last };
        let parts = [
            (along, "3:e12.1"),
            (carried(false), "0:e12.start"),
            (carried(true), "0:e12.end"),
            (mitre, "mitre:e12.2"),
            (cap(false), "cap:start"),
            (cap(true), "cap:end"),
        ];
        for (part, text) in parts {
            assert_eq!(part_key(part), text);
            assert_eq!(parse_part_key(text).unwrap(), part);
            let points = [
                (SweepPoint::Start(part), "start"),
                (SweepPoint::End(part), "end"),
                (SweepPoint::Handle(part, 0), "h0"),
                (SweepPoint::Handle(part, 1), "h1"),
            ];
            for (point, kind) in points {
                let text = format!("{kind}:{text}");
                assert_eq!(point_key(point), text);
                assert_eq!(parse_point_key(&text).unwrap(), point);
            }
        }
        for bad in [
            "", "3", "e12.0", "3:e12", "3:x12.0", "x:e12.0", "3:e12.x", "cap:0",
        ] {
            assert!(parse_part_key(bad).is_err(), "{bad}");
        }
        assert!(parse_point_key("h2:cap:end").is_err());
    }
}
