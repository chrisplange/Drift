//! Arrays in `.drift` files (#874): the `arrays` table (an addition at format 54, fixture
//! `v54.5`). Older 54 builds pass over it and keep it when they save; the copies an array made
//! are ordinary entities, fills, paths and block copies, so a file opens without making
//! anything, and what such a build edited in them is put back on opening.
//!
//! What an array made is written by key, as strings: `2.e12`, the copy at place 2 (1 is the
//! first copy) of the source's e12.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use drift_core::{
    Across, Amount, Array, ArrayBase, ArrayId, ArrayLayout, ArrayMade, ArrayTies, DVec2, Document,
    EntityId, FillId, InstanceId, PathId, PathSizing, PropertyDim, PropertyDimId, PropertyRef,
    Sizing,
};
use serde::{Deserialize, Serialize};

use crate::{LoadError, Maker, parse_id, parse_prefixed, take_made};

/// A number and the expression it comes from (a wall's height and an opening's sill are
/// written so too).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum AmountRecord {
    Plain(f64),
    Linked { value: f64, expr: String },
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ArrayRecord {
    id: String,
    /// The curves copied, and the block copies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    source: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    blocks: Vec<String>,
    /// `linear` or `circular`.
    layout: String,
    /// Of a `linear` one two of count, spacing and length, and its direction in degrees; of a
    /// `circular` one its count, center and angle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    count: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spacing: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    direction: Option<AmountRecord>,
    /// The spacing is the gap between copies.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    clear: bool,
    /// Of a `linear` one, a second direction (54.14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    across: Option<AcrossRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    center: Option<[AmountRecord; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle: Option<AmountRecord>,
    /// The base point: a point of the source, else how far it is from the middle of its box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<[f64; 2]>,
    /// The curves of its path (54.21), whether it goes against them, and whether its copies
    /// stay as the source is instead of turning with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    path: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    reverse: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    level: bool,
    /// The points it is tied to (54.16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ties: Option<TiesRecord>,
    /// The dimensions of its rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dims: Vec<RowDimRecord>,
    /// Places left empty.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    skip: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    curves: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    points: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    copies: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fills: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    paths: BTreeMap<String, String>,
}

/// A grid's second direction: its angle from the first, and two of count, spacing and length.
#[derive(Debug, Serialize, Deserialize)]
struct AcrossRecord {
    angle: AmountRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    count: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spacing: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<AmountRecord>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    clear: bool,
}

/// The points an array is tied to (54.16): a ring's center, a row's end, a grid's last row's.
#[derive(Debug, Serialize, Deserialize)]
struct TiesRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    center: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    across: Option<String>,
}

/// A dimension that shows what a row is sized by (54.15).
#[derive(Debug, Serialize, Deserialize)]
struct RowDimRecord {
    id: String,
    /// Of the second direction.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    across: bool,
    /// Of a ring's angle (54.18).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    angle: bool,
    along: f64,
    out: f64,
}

/// How an error names an array and what it made.
const ARRAYS: Maker = Maker {
    many: "arrays",
    curve: "an array's curve",
    point: "an array's point",
};

// ----- Writing --------------------------------------------------------------------------------

pub(crate) fn amount(a: &Amount) -> Option<AmountRecord> {
    Some(match &a.expr {
        None => AmountRecord::Plain(a.value),
        Some(e) => AmountRecord::Linked {
            value: a.value,
            expr: e.clone(),
        },
    })
}

/// A row's count, spacing and length: the two it is sized by.
fn sizing_record(s: &Sizing) -> [Option<AmountRecord>; 3] {
    match s {
        Sizing::Spacing { count, spacing } => [amount(count), amount(spacing), None],
        Sizing::Length { count, length } => [amount(count), None, amount(length)],
        Sizing::Fill { most, length } => [None, amount(most), amount(length)],
    }
}

/// What was made, by key, less what is gone.
fn keyed<K: std::fmt::Display, V: std::fmt::Display>(
    made: &BTreeMap<(u32, K), V>,
    live: impl Fn(&V) -> bool,
) -> BTreeMap<String, String> {
    made.iter()
        .filter(|(_, v)| live(v))
        .map(|((k, of), v)| (format!("{k}.{of}"), v.to_string()))
        .collect()
}

pub(crate) fn array_record(doc: &Document, id: ArrayId, a: &Array) -> ArrayRecord {
    let mut r = ArrayRecord {
        id: id.to_string(),
        source: a
            .source
            .iter()
            .filter(|c| doc.contains(**c))
            .map(|c| c.to_string())
            .collect(),
        blocks: a
            .blocks
            .iter()
            .filter(|i| doc.instance(**i).is_some())
            .map(|i| i.to_string())
            .collect(),
        layout: String::new(),
        count: None,
        spacing: None,
        length: None,
        direction: None,
        clear: false,
        across: None,
        center: None,
        angle: None,
        base_point: None,
        base: None,
        path: Vec::new(),
        reverse: false,
        level: false,
        ties: {
            let t = drift_geom::arrays::live_ties(doc, a);
            let [center, end, across] =
                [t.center, t.end, t.across].map(|p| p.map(|p| p.to_string()));
            (t != ArrayTies::default()).then_some(TiesRecord {
                center,
                end,
                across,
            })
        },
        dims: (doc.property_dims())
            .filter(|(_, d)| d.target.array() == Some(id))
            .map(|(q, d)| RowDimRecord {
                id: q.to_string(),
                across: matches!(d.target, PropertyRef::ArrayRow { across: true, .. }),
                angle: matches!(d.target, PropertyRef::ArrayAngle(_)),
                along: d.along,
                out: d.out,
            })
            .collect(),
        skip: a.skip.clone(),
        curves: keyed(&a.made.curves, |c| doc.contains(*c)),
        points: keyed(&a.made.points, |p| doc.contains(*p)),
        copies: keyed(&a.made.blocks, |i| doc.instance(*i).is_some()),
        fills: keyed(&a.made.fills, |f| doc.fill(*f).is_some()),
        paths: keyed(&a.made.paths, |p| doc.path(*p).is_some()),
    };
    match a.base {
        ArrayBase::Point(p) if doc.contains(p) => r.base_point = Some(p.to_string()),
        ArrayBase::Middle(d) if d != DVec2::ZERO => r.base = Some(d.to_array()),
        _ => {}
    }
    match &a.layout {
        ArrayLayout::Linear {
            direction,
            sizing,
            clear,
            across,
        } => {
            r.layout = "linear".into();
            r.direction = amount(direction);
            r.clear = *clear;
            [r.count, r.spacing, r.length] = sizing_record(sizing);
            r.across = across.as_ref().and_then(|x| {
                let [count, spacing, length] = sizing_record(&x.sizing);
                Some(AcrossRecord {
                    angle: amount(&x.angle)?,
                    count,
                    spacing,
                    length,
                    clear: x.clear,
                })
            });
        }
        ArrayLayout::Path {
            path,
            reverse,
            sizing,
            align,
        } => {
            r.layout = "path".into();
            let on = path.iter().filter(|c| doc.contains(**c));
            r.path = on.map(|c| c.to_string()).collect();
            (r.reverse, r.level) = (*reverse, !*align);
            [r.count, r.spacing] = match sizing {
                PathSizing::Spacing { count, spacing } => [amount(count), amount(spacing)],
                PathSizing::Even { count } => [amount(count), None],
                PathSizing::Fill { most } => [None, amount(most)],
            };
        }
        ArrayLayout::Circular {
            center: [x, y],
            count,
            angle,
        } => {
            r.layout = "circular".into();
            r.count = amount(count);
            r.angle = amount(angle);
            r.center = amount(x).zip(amount(y)).map(|(x, y)| [x, y]);
        }
    }
    r
}

// ----- Reading --------------------------------------------------------------------------------

pub(crate) fn read_amount(r: AmountRecord) -> Amount {
    match r {
        AmountRecord::Plain(value) => Amount::new(value),
        AmountRecord::Linked { value, expr } => Amount {
            value,
            expr: Some(expr),
        },
    }
}

/// A key's place and the id after it.
fn parse_key(key: &str) -> Result<(u32, &str), LoadError> {
    key.split_once('.')
        .and_then(|(k, of)| Some((k.parse().ok().filter(|k| *k > 0)?, of)))
        .ok_or_else(|| LoadError::BadId(key.into()))
}

/// What a row is sized by, or the field that is missing.
fn read_sizing(
    count: Option<Amount>,
    spacing: Option<Amount>,
    length: Option<Amount>,
) -> Result<Sizing, &'static str> {
    match (count, spacing, length) {
        (Some(count), Some(spacing), _) => Ok(Sizing::Spacing { count, spacing }),
        (Some(count), None, Some(length)) => Ok(Sizing::Length { count, length }),
        (None, Some(most), Some(length)) => Ok(Sizing::Fill { most, length }),
        (None, _, _) => Err("count"),
        (_, None, None) => Err("spacing"),
    }
}

fn read_layout(r: &mut ArrayRecord) -> Result<ArrayLayout, LoadError> {
    let missing = |id: &str, field| LoadError::MissingField {
        id: id.into(),
        field,
    };
    let [count, spacing, length, direction, angle] = [
        &mut r.count,
        &mut r.spacing,
        &mut r.length,
        &mut r.direction,
        &mut r.angle,
    ]
    .map(|a| a.take().map(read_amount));
    match r.layout.as_str() {
        "linear" => {
            let sizing = read_sizing(count, spacing, length).map_err(|f| missing(&r.id, f))?;
            let across = match r.across.take() {
                None => None,
                Some(x) => {
                    let [count, spacing, length] =
                        [x.count, x.spacing, x.length].map(|a| a.map(read_amount));
                    Some(Across {
                        angle: read_amount(x.angle),
                        sizing: read_sizing(count, spacing, length)
                            .map_err(|f| missing(&r.id, f))?,
                        clear: x.clear,
                    })
                }
            };
            Ok(ArrayLayout::Linear {
                direction: direction.unwrap_or_default(),
                sizing,
                clear: r.clear,
                across,
            })
        }
        "circular" => {
            let center = r.center.take().ok_or_else(|| missing(&r.id, "center"))?;
            Ok(ArrayLayout::Circular {
                center: center.map(read_amount),
                count: count.ok_or_else(|| missing(&r.id, "count"))?,
                angle: angle.ok_or_else(|| missing(&r.id, "angle"))?,
            })
        }
        "path" => Ok(ArrayLayout::Path {
            path: r
                .path
                .iter()
                .map(|c| parse_id(c))
                .collect::<Result<_, _>>()?,
            reverse: r.reverse,
            sizing: match (count, spacing) {
                (Some(count), Some(spacing)) => PathSizing::Spacing { count, spacing },
                (Some(count), None) => PathSizing::Even { count },
                (None, Some(most)) => PathSizing::Fill { most },
                (None, None) => return Err(missing(&r.id, "count")),
            },
            align: !r.level,
        }),
        _ => Err(missing(&r.id, "layout")),
    }
}

/// Read the arrays into `doc` (after its entities, fills, paths, block copies and offsets).
/// What an older build could have left (a source curve or a copy deleted) is left for the
/// repair on opening; what only a hand edit could make (a copy named by two arrays, a curve
/// key naming a point) is refused. Returns notes on what was left out.
pub(crate) fn insert_all(
    doc: &mut Document,
    arrays: Vec<ArrayRecord>,
) -> Result<Vec<String>, LoadError> {
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_others: HashSet<String> = HashSet::new();
    for mut r in arrays {
        let id = ArrayId(parse_prefixed(&r.id, 'A')?);
        if doc.array(id).is_some() {
            return Err(LoadError::DuplicateId(r.id));
        }
        let mut layout = read_layout(&mut r)?;
        if let ArrayLayout::Path { path, .. } = &mut layout {
            path.retain(|c| doc.get(*c).is_some_and(|e| !e.kind.is_point()));
            if path.is_empty() {
                notes.push(format!("array {id} (its path is gone)"));
                continue;
            }
        }
        let finite = |v: &Amount| v.value.is_finite();
        if !layout.amounts().iter().all(finite)
            || r.base.is_some_and(|b| !b.iter().all(|v| v.is_finite()))
        {
            return Err(LoadError::NonFinite(r.id));
        }
        let mut source = Vec::with_capacity(r.source.len());
        for c in &r.source {
            let c = parse_id(c)?;
            if doc.get(c).is_some_and(|e| !e.kind.is_point()) {
                source.push(c);
            }
        }
        let mut blocks = Vec::with_capacity(r.blocks.len());
        for i in &r.blocks {
            let i = InstanceId(parse_prefixed(i, 'i')?);
            if doc.instance(i).is_some() {
                blocks.push(i);
            }
        }
        if source.is_empty() && blocks.is_empty() {
            notes.push(format!("array {id} (its source is gone)"));
            continue;
        }
        let mut made = ArrayMade::default();
        for (from, to, point) in [
            (&r.curves, &mut made.curves, false),
            (&r.points, &mut made.points, true),
        ] {
            for (key, e) in from {
                let (k, of) = parse_key(key)?;
                let of = parse_id(of)?;
                if let Some(e) = take_made(doc, &mut seen, &ARRAYS, e, point)? {
                    to.insert((k, of), e);
                }
            }
        }
        // (Something an array makes is made by one.)
        let mut once = |made: &str| {
            if seen_others.insert(made.into()) {
                Ok(())
            } else {
                Err(LoadError::BadId(format!("{made} is made by two arrays")))
            }
        };
        for (key, i) in &r.copies {
            let (k, of) = parse_key(key)?;
            once(i)?;
            let i = InstanceId(parse_prefixed(i, 'i')?);
            if doc.instance(i).is_some() {
                made.blocks
                    .insert((k, InstanceId(parse_prefixed(of, 'i')?)), i);
            }
        }
        for (key, f) in &r.fills {
            let (k, of) = parse_key(key)?;
            once(f)?;
            let f = FillId(parse_prefixed(f, 'f')?);
            if doc.fill(f).is_some() {
                made.fills.insert((k, FillId(parse_prefixed(of, 'f')?)), f);
            }
        }
        for (key, p) in &r.paths {
            let (k, of) = parse_key(key)?;
            once(p)?;
            let p = PathId(parse_prefixed(p, 'p')?);
            if doc.path(p).is_some() {
                made.paths.insert((k, PathId(parse_prefixed(of, 'p')?)), p);
            }
        }
        let base = match (&r.base_point, r.base) {
            (Some(p), _) => ArrayBase::Point(parse_id(p)?),
            (None, Some(d)) => ArrayBase::Middle(DVec2::from_array(d)),
            (None, None) => ArrayBase::default(),
        };
        // (One whose point is gone, or isn't one, is left out.)
        let mut ties = ArrayTies::default();
        if let Some(t) = &r.ties {
            for (to, id) in [
                (&mut ties.center, &t.center),
                (&mut ties.end, &t.end),
                (&mut ties.across, &t.across),
            ] {
                *to = (id.as_deref().map(parse_id).transpose()?).filter(|p| doc.point(*p).is_ok());
            }
        }
        let array = Array {
            source,
            blocks,
            layout,
            base,
            ties,
            skip: r.skip,
            made,
        };
        let layout = array.layout.clone();
        doc.insert_array(id, array).map_err(LoadError::Document)?;
        for d in &r.dims {
            let q = PropertyDimId(parse_prefixed(&d.id, 'q')?);
            if doc.property_dim(q).is_some() {
                return Err(LoadError::DuplicateId(d.id.clone()));
            }
            if !(d.along.is_finite() && d.out.is_finite()) {
                return Err(LoadError::NonFinite(d.id.clone()));
            }
            let target = if d.angle {
                PropertyRef::ArrayAngle(id)
            } else {
                PropertyRef::ArrayRow {
                    array: id,
                    across: d.across,
                }
            };
            // (One of what the array hasn't got.)
            if !layout.has(target) {
                continue;
            }
            let dim = PropertyDim {
                target,
                seg: 0,
                along: d.along,
                out: d.out,
            };
            doc.insert_property_dim(q, dim)
                .map_err(LoadError::Document)?;
        }
    }
    // (Tied to what an array made, which only a hand edit could say, one would chase itself.)
    let made: HashSet<EntityId> = (doc.arrays())
        .flat_map(|(_, a)| a.made.points.values().copied())
        .collect();
    let chasing: Vec<_> = (doc.arrays())
        .filter(|(_, a)| a.ties.points().any(|p| made.contains(&p)))
        .map(|(id, a)| (id, a.clone()))
        .collect();
    for (id, mut a) in chasing {
        for (_, to) in a.ties.each_mut() {
            *to = to.filter(|p| !made.contains(p));
        }
        doc.set_array(id, a).map_err(LoadError::Document)?;
    }
    // (Nor along what an array made: such a one is left out, its copies plain.)
    let made: HashSet<EntityId> = (doc.arrays())
        .flat_map(|(_, a)| a.made.curves.values().copied())
        .collect();
    let own: Vec<ArrayId> = (doc.arrays())
        .filter(|(_, a)| {
            let path = a.layout.path();
            path.iter()
                .any(|c| made.contains(c) || a.source.contains(c))
        })
        .map(|(id, _)| id)
        .collect();
    for id in own {
        doc.remove_array(id);
        notes.push(format!("array {id} (its path is of an array's copies)"));
    }
    Ok(notes)
}
