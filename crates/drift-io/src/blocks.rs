//! File records for blocks and their placed copies (format 10; a block's `fills`, 22; its
//! `profile` flag, 36; what dimensions measure on copies, 49).

use drift_core::LayerId;
use std::collections::BTreeMap;

use drift_core::{
    Appearance, Block, BlockId, BlockItem, BlockRef, BlockSpot, DVec2, EntityId, Instance,
    InstanceId, LineKind, LineType, LineWeight, Rgb, Shape, ValueSet, VariableId,
};
use serde::{Deserialize, Serialize};

use crate::preds::{is_false, is_zero_u32};
use crate::{LoadError, Style, parse_layer_id, parse_prefixed};

/// One curve of a block definition (angles in degrees).
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum ItemShape {
    Point {
        at: [f64; 2],
    },
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        sweep: f64,
    },
    /// A cubic Bézier: its four points.
    Bezier {
        p: [[f64; 2]; 4],
    },
    /// `major` is the first semi-axis as a vector; angles are parametric, in degrees.
    Ellipse {
        center: [f64; 2],
        major: [f64; 2],
        minor: f64,
        start: f64,
        sweep: f64,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ItemRecord {
    #[serde(flatten)]
    shape: ItemShape,
    #[serde(default, skip_serializing_if = "Style::is_solid")]
    style: Style,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linetype: Option<String>,
    /// Drawn beneath the block's fills (an addition at 48: fixture v48.1).
    #[serde(default, skip_serializing_if = "is_false")]
    under: bool,
    /// Left out of what a copy draws: a yes/no value hides it (v52).
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BlockRecord {
    pub(crate) id: String,
    name: String,
    items: Vec<ItemRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fills: Vec<crate::drafting::FillRecord>,
    /// Written to the Blender profiles file.
    #[serde(default, skip_serializing_if = "is_false")]
    profile: bool,
    /// How a parametric block was drawn: a Drift file of its own (its curves as entities in
    /// block coordinates, with their relations, dimensions and variables).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sketch: Option<serde_json::Value>,
    /// The block drawn with other values of its sketch's variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sets: Vec<SetRecord>,
    /// Each curve's lasting id, curve for curve with `items` (none: its place there).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    curve_ids: Vec<u32>,
    /// What a parametric block's values may be (an addition at 50: fixture v50.2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    limits: Vec<LimitRecord>,
    /// The block's text, in block coordinates (an addition at 54: fixture v54.20). Each is
    /// written as a text of the drawing is, its id its place among them (`t1`, `t2`, …).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    texts: Vec<crate::texts::TextRecord>,
    /// The layers of the drawing the block was made of (an addition at 54: fixture
    /// v54.23), and which of them each of `items`, `fills` and `texts` was on (its place
    /// in `layers`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<BlockLayerRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    item_layers: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fill_layers: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    text_layers: Vec<u16>,
    /// The file the block follows (an addition at 54: fixture v54.19).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<LinkRecord>,
    /// What the block is: one of the drawing's `categories` (an addition at 54: fixture
    /// v54.29).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    /// How high it is (an addition at 54: fixture v54.29): where its bottom is above the
    /// floor and how far up it goes from there, in mm. Both, or it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
}

/// A height as it was written: none unless both parts are there and can be one.
pub(crate) fn height_read(bottom: Option<f64>, height: Option<f64>) -> Option<drift_core::Height> {
    let h = drift_core::Height {
        bottom: bottom?,
        height: height?,
    };
    h.is_valid().then_some(h)
}

/// A layer of the drawing a block was made of.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BlockLayerRecord {
    name: String,
    /// Its things aren't shown in the block's copies.
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
}

/// The file a block follows. The block's own curves are in the drawing all the same, as the
/// file had them when it was last read.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LinkRecord {
    /// The file in full.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    path: String,
    /// The file from the drawing's folder, with `/` between folders.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    relative: String,
    /// Which of the file's blocks (none: the whole drawing, or its only block).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    block: String,
    /// A sum of the file as the block has it: sixteen hex digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sum: Option<String>,
    /// A sum of the rest of the block's record as it was written with that version of the
    /// file: sixteen hex digits. A build that doesn't know links may change the block and
    /// leave this as it was, which is how a later one tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drawn: Option<String>,
}

/// A sum of a block's record without its link, as written.
fn drawn_sum(r: &BlockRecord) -> Option<String> {
    let text = serde_json::to_string(r).ok()?;
    Some(format!(
        "{:016x}",
        drift_core::BlockLink::sum_of(text.as_bytes())
    ))
}

fn link_record(link: &drift_core::BlockLink, drawn: Option<String>) -> LinkRecord {
    LinkRecord {
        path: link.path.clone(),
        relative: link.relative.clone(),
        block: link.block.clone(),
        sum: link.sum.map(|s| format!("{s:016x}")),
        drawn,
    }
}

/// A link as read, of a block whose record without it sums to `drawn`. One that names no
/// file is passed over. A sum that isn't one is unknown, and so is the sum of a block that
/// isn't as it was written with it (a build that doesn't know links changed the block):
/// the file is then read again, and the block drawn from it (rule 3).
fn parse_link(r: LinkRecord, drawn: Option<String>) -> Option<drift_core::BlockLink> {
    if r.path.trim().is_empty() && r.relative.trim().is_empty() {
        return None;
    }
    let as_written = r.drawn.is_some() && r.drawn == drawn;
    Some(drift_core::BlockLink {
        path: r.path,
        relative: r.relative,
        block: r.block,
        sum: r
            .sum
            .filter(|s| as_written && s.len() == 16)
            .and_then(|s| u64::from_str_radix(&s, 16).ok()),
    })
}

/// What one of a parametric block's variables may be, in its stored unit (mm, degrees,
/// plain).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LimitRecord {
    variable: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    step: Option<f64>,
}

/// Limits as read: a variable the sketch doesn't have, a number that isn't finite, a step
/// that isn't above zero, or a least above the most is passed over (rule 3: an older build
/// may have left them so).
fn parse_limits(
    records: Vec<LimitRecord>,
    sketch: &drift_core::Document,
) -> Result<BTreeMap<VariableId, drift_core::ValueLimits>, LoadError> {
    let mut out = BTreeMap::new();
    for r in records {
        let var = VariableId(parse_prefixed(&r.variable, 'v')?);
        if sketch.variable(var).is_none() {
            continue;
        }
        let finite = |x: Option<f64>| x.filter(|x| x.is_finite());
        let mut limits = drift_core::ValueLimits {
            min: finite(r.min),
            max: finite(r.max),
            step: finite(r.step).filter(|s| *s > 0.0),
        };
        if let (Some(min), Some(max)) = (limits.min, limits.max)
            && min > max
        {
            limits.min = None;
            limits.max = None;
        }
        if !limits.is_empty() {
            out.insert(var, limits);
        }
    }
    Ok(out)
}

/// An id dimensions name a block copy's geometry by (see `drift_core::BlockRef`).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BlockPointRecord {
    pub(crate) id: String,
    copy: String,
    /// The lasting id of the curve of the copy's block (none: a point of the copy itself,
    /// its box's or its insertion point).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<u32>,
    /// The curve itself, or which of its points, or which point of the copy.
    spot: String,
}

pub(crate) fn block_point_record(id: EntityId, of: BlockRef) -> BlockPointRecord {
    BlockPointRecord {
        id: id.to_string(),
        copy: of.copy.to_string(),
        curve: (!of.spot.of_copy()).then_some(of.curve),
        spot: of.spot.name().to_owned(),
    }
}

pub(crate) fn parse_block_point(r: &BlockPointRecord) -> Result<(EntityId, BlockRef), LoadError> {
    let spot = BlockSpot::named(&r.spot).ok_or_else(|| LoadError::MissingField {
        id: r.id.clone(),
        field: "spot",
    })?;
    // (A point of the copy itself has no curve: one given is passed over.)
    let curve = match (spot.of_copy(), r.curve) {
        (true, _) => BlockRef::BOX,
        (false, Some(curve)) => curve,
        (false, None) => {
            return Err(LoadError::MissingField {
                id: r.id.clone(),
                field: "curve",
            });
        }
    };
    Ok((
        EntityId(parse_prefixed(&r.id, 'e')?),
        BlockRef {
            copy: InstanceId(parse_prefixed(&r.copy, 'i')?),
            curve,
            spot,
        },
    ))
}

/// A parametric block with values of its own (see `drift_core::ValueSet`).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SetRecord {
    id: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    /// Variable id (in the block's sketch) → expression.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, String>,
    items: Vec<ItemRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fills: Vec<crate::drafting::FillRecord>,
    /// A copy's own values: the id of the type they change (none: the block as drawn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<u32>,
    /// A type's place in the block's list of types.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    order: u32,
    /// Why the sketch couldn't take the values when it or they last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed: Option<String>,
    /// A type's: how high the block is with these values (an addition at 54: fixture v54.29): where its bottom is above the
    /// floor and how far up it goes from there, in mm. Both, or it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InstanceRecord {
    pub(crate) id: String,
    block: String,
    at: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    mirror: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    /// The block's set of values the copy shows (none: the block as drawn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<u32>,
}

fn item_records(items: &[BlockItem]) -> Vec<ItemRecord> {
    items
        .iter()
        .map(|item| {
            let shape = match item.shape {
                Shape::Point(p) => ItemShape::Point { at: p.to_array() },
                Shape::Line { a, b } => ItemShape::Line {
                    a: a.to_array(),
                    b: b.to_array(),
                },
                Shape::Circle { center, radius } => ItemShape::Circle {
                    center: center.to_array(),
                    radius,
                },
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => ItemShape::Arc {
                    center: center.to_array(),
                    radius,
                    start: start.to_degrees(),
                    sweep: sweep.to_degrees(),
                },
                Shape::Bezier { p } => ItemShape::Bezier {
                    p: p.map(|q| q.to_array()),
                },
                Shape::Ellipse {
                    center,
                    major,
                    minor,
                    start,
                    sweep,
                } => ItemShape::Ellipse {
                    center: center.to_array(),
                    major: major.to_array(),
                    minor,
                    start: start.to_degrees(),
                    sweep: sweep.to_degrees(),
                },
            };
            let a = item.appearance;
            ItemRecord {
                shape,
                style: item.style.into(),
                color: a.color.map(Rgb::hex),
                weight: a.weight.map(LineWeight::mm),
                linetype: a.line_type.map(|t| t.name().to_owned()),
                under: item.under,
                hidden: item.hidden,
            }
        })
        .collect()
}

pub(crate) fn block_record(id: BlockId, b: &Block) -> BlockRecord {
    let fill_records = |fills: &[drift_core::Fill]| {
        fills
            .iter()
            .map(crate::drafting::block_fill_record)
            .collect()
    };
    let mut record = BlockRecord {
        id: id.to_string(),
        name: b.name.clone(),
        items: item_records(&b.items),
        fills: fill_records(&b.fills),
        profile: b.profile,
        sketch: b.sketch.as_ref().map(|sketch| {
            crate::layout::record_value(&crate::file_out(sketch, &crate::Metadata::default()))
        }),
        sets: b
            .sets
            .iter()
            .map(|(id, set)| SetRecord {
                id: *id,
                name: set.name.clone(),
                values: set
                    .values
                    .iter()
                    .map(|(var, e)| (var.to_string(), e.clone()))
                    .collect(),
                items: item_records(&set.items),
                fills: fill_records(&set.fills),
                base: set.base,
                order: set.order,
                failed: set.failed.clone(),
                bottom: set.height.map(|h| h.bottom),
                height: set.height.map(|h| h.height),
            })
            .collect(),
        curve_ids: b.curve_ids.clone(),
        limits: b
            .limits
            .iter()
            .filter(|(_, l)| !l.is_empty())
            .map(|(var, l)| LimitRecord {
                variable: var.to_string(),
                min: l.min,
                max: l.max,
                step: l.step,
            })
            .collect(),
        texts: b
            .texts
            .iter()
            .enumerate()
            .map(|(k, t)| {
                // (A block's text has no layer of its own.)
                let t = drift_core::SketchText {
                    layer: drift_core::LayerId::DEFAULT,
                    ..t.clone()
                };
                crate::texts::text_record(drift_core::TextId(k as u32 + 1), &t)
            })
            .collect(),
        layers: b
            .layers
            .iter()
            .map(|l| BlockLayerRecord {
                name: l.name.clone(),
                hidden: !l.shown,
            })
            .collect(),
        item_layers: b.item_layers.clone(),
        fill_layers: b.fill_layers.clone(),
        text_layers: b.text_layers.clone(),
        link: None,
        category: b.category.map(|c| c.to_string()),
        bottom: b.height.map(|h| h.bottom),
        height: b.height.map(|h| h.height),
    };
    if let Some(link) = &b.link {
        record.link = Some(link_record(link, drawn_sum(&record)));
    }
    record
}

fn parse_items(records: &[ItemRecord], id: &str) -> Result<Vec<BlockItem>, LoadError> {
    let bad = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let finite = |v: [f64; 2]| {
        let p = DVec2::from_array(v);
        p.is_finite()
            .then_some(p)
            .ok_or(LoadError::NonFinite(id.to_owned()))
    };
    let mut items = Vec::new();
    for item in records {
        let shape = match item.shape {
            ItemShape::Point { at } => Shape::Point(finite(at)?),
            ItemShape::Line { a, b } => Shape::Line {
                a: finite(a)?,
                b: finite(b)?,
            },
            ItemShape::Circle { center, radius } if radius > 0.0 && radius.is_finite() => {
                Shape::Circle {
                    center: finite(center)?,
                    radius,
                }
            }
            ItemShape::Arc {
                center,
                radius,
                start,
                sweep,
            } if radius > 0.0 && radius.is_finite() && start.is_finite() && sweep.is_finite() => {
                Shape::Arc {
                    center: finite(center)?,
                    radius,
                    start: start.to_radians(),
                    sweep: sweep.to_radians(),
                }
            }
            ItemShape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } if minor > 0.0 && minor.is_finite() && start.is_finite() && sweep.is_finite() => {
                Shape::Ellipse {
                    center: finite(center)?,
                    major: finite(major)?,
                    minor,
                    start: start.to_radians(),
                    sweep: sweep.to_radians(),
                }
            }
            ItemShape::Bezier { p } => Shape::Bezier {
                p: [finite(p[0])?, finite(p[1])?, finite(p[2])?, finite(p[3])?],
            },
            _ => return Err(bad("radius")),
        };
        let appearance = Appearance {
            color: match &item.color {
                Some(c) => Some(Rgb::parse(c).ok_or_else(|| bad("color"))?),
                None => None,
            },
            weight: item.weight.map(LineWeight::nearest_cad),
            line_type: match &item.linetype {
                Some(t) => Some(LineType::from_name(t).ok_or_else(|| bad("linetype"))?),
                None => None,
            },
        };
        items.push(BlockItem {
            shape,
            style: LineKind::from(item.style),
            appearance,
            under: item.under,
            hidden: item.hidden,
        });
    }
    Ok(items)
}

/// A block from its record, and what reading its sketch had to say.
pub(crate) fn parse_block(mut r: BlockRecord) -> Result<(BlockId, Block, Vec<String>), LoadError> {
    let link = r.link.take().and_then(|link| {
        let drawn = drawn_sum(&r);
        parse_link(link, drawn)
    });
    let layers: Vec<drift_core::BlockLayer> = std::mem::take(&mut r.layers)
        .into_iter()
        .map(|l| drift_core::BlockLayer {
            name: l.name,
            shown: !l.hidden,
        })
        .collect();
    // (One that can't be read is passed over: rule 3.)
    let texts: Vec<drift_core::SketchText> = std::mem::take(&mut r.texts)
        .into_iter()
        .filter_map(|t| crate::texts::parse_text(t).ok())
        .map(|(_, t)| t)
        .collect();
    let parse_fills = |fills: Vec<crate::drafting::FillRecord>| {
        fills
            .into_iter()
            .map(|f| crate::drafting::parse_block_fill(f, &r.id))
            .collect::<Result<Vec<_>, _>>()
    };
    let mut items = parse_items(&r.items, &r.id)?;
    let mut fills = parse_fills(r.fills)?;
    let mut notes = Vec::new();
    let mut sketch = None;
    if let Some(value) = r.sketch {
        let (doc, _, said) = crate::load_value(value)?;
        notes.extend(
            said.into_iter()
                .map(|n| format!("{n}, in block {}", r.name)),
        );
        sketch = Some(doc.sketch_copy());
    }
    let mut sets = BTreeMap::new();
    // (Sets are of a sketch: without one there is nothing to draw them from again.)
    for set in r.sets {
        let Some(sketch) = &sketch else {
            break;
        };
        if set.id == drift_core::blocks::AS_DRAWN {
            continue;
        }
        let mut values = BTreeMap::new();
        for (var, e) in set.values {
            let var = VariableId(parse_prefixed(&var, 'v')?);
            // (A value of a variable the sketch no longer has is passed over.)
            if sketch.variable(var).is_some() {
                values.insert(var, e);
            }
        }
        let named = !set.name.is_empty();
        sets.insert(
            set.id,
            ValueSet {
                // (A type has no base: it is one.)
                base: set.base.filter(|_| set.name.is_empty()),
                name: set.name,
                order: set.order,
                values,
                items: parse_items(&set.items, &r.id)?,
                fills: parse_fills(set.fills)?,
                failed: set.failed,
                // (Only a type has a height: a copy's own values are of its type's.)
                height: height_read(set.bottom, set.height).filter(|_| named),
            },
        );
    }
    // Own values of a type the block doesn't have are changes to the block as drawn.
    let types: Vec<u32> = sets
        .iter()
        .filter(|(_, s)| s.is_type())
        .map(|(id, _)| *id)
        .collect();
    for set in sets.values_mut() {
        set.base = set.base.filter(|b| types.contains(b));
    }
    // (Ids that don't fit its curves are none.)
    let mut curve_ids = r.curve_ids;
    let distinct: std::collections::BTreeSet<u32> = curve_ids.iter().copied().collect();
    if curve_ids.len() != items.len() || distinct.len() != items.len() {
        curve_ids.clear();
    }
    // (Only a sketch's yes/no values hide anything: without one, or without the variable,
    // nothing is hidden or shown by it.)
    let known = |s: &drift_core::ShownWhen| {
        sketch
            .as_ref()
            .is_some_and(|k| k.variable(s.variable).is_some())
    };
    let all = fills
        .iter_mut()
        .chain(sets.values_mut().flat_map(|s| s.fills.iter_mut()));
    for fill in all {
        fill.shown = fill.shown.filter(known);
        fill.hidden &= sketch.is_some();
    }
    if sketch.is_none() {
        items.iter_mut().for_each(|i| i.hidden = false);
    }
    // (Limits are of a sketch's variables: without one there are none.)
    let limits = match &sketch {
        Some(sketch) => parse_limits(r.limits, sketch)?,
        None => BTreeMap::new(),
    };
    let mut block = Block {
        name: r.name,
        items,
        fills,
        profile: r.profile,
        sketch: sketch.map(Into::into),
        sets,
        curve_ids,
        limits,
        texts,
        layers,
        item_layers: std::mem::take(&mut r.item_layers),
        fill_layers: std::mem::take(&mut r.fill_layers),
        text_layers: std::mem::take(&mut r.text_layers),
        link,
        // (One the drawing doesn't have is dropped as the block goes in.)
        category: match &r.category {
            Some(c) => Some(drift_core::CategoryId(parse_prefixed(c, 'k')?)),
            None => None,
        },
        height: height_read(r.bottom, r.height),
    };
    // (Layers that don't say where each thing is are none: rule 3.)
    if block.has_layers() {
        block.apply_layers();
    } else {
        block.clear_layers();
    }
    Ok((BlockId(parse_prefixed(&r.id, 'b')?), block, notes))
}

pub(crate) fn instance_record(id: InstanceId, i: &Instance) -> InstanceRecord {
    InstanceRecord {
        id: id.to_string(),
        block: i.block.to_string(),
        at: i.at.to_array(),
        angle: (i.angle != 0.0).then_some(i.angle),
        scale: (i.scale != 1.0).then_some(i.scale),
        mirror: i.mirror,
        layer: (i.layer != LayerId::DEFAULT).then(|| i.layer.to_string()),
        set: (i.set != drift_core::blocks::AS_DRAWN).then_some(i.set),
    }
}

pub(crate) fn parse_instance(r: InstanceRecord) -> Result<(InstanceId, Instance), LoadError> {
    let mut i = Instance::new(
        BlockId(parse_prefixed(&r.block, 'b')?),
        DVec2::from_array(r.at),
    );
    i.angle = r.angle.unwrap_or(0.0);
    i.scale = r.scale.unwrap_or(1.0);
    i.mirror = r.mirror;
    if let Some(l) = &r.layer {
        i.layer = parse_layer_id(l)?;
    }
    i.set = r.set.unwrap_or(drift_core::blocks::AS_DRAWN);
    Ok((InstanceId(parse_prefixed(&r.id, 'i')?), i))
}

/// A category of the drawing. Its place in the list is its place in the file.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct CategoryRecord {
    id: String,
    name: String,
    /// How high its things are, as a block's is written. Both, or it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
}

pub(crate) fn category_record(
    (id, c): (drift_core::CategoryId, &drift_core::Category),
) -> CategoryRecord {
    CategoryRecord {
        id: id.to_string(),
        name: c.name.clone(),
        bottom: c.height.map(|h| h.bottom),
        height: c.height.map(|h| h.height),
    }
}

/// Put a file's categories in the drawing, in their order. (Its blocks come after: one of a
/// category that isn't on the list is then of none.)
pub(crate) fn insert_categories(
    doc: &mut drift_core::Document,
    records: Vec<CategoryRecord>,
) -> Result<(), LoadError> {
    for (order, r) in records.into_iter().enumerate() {
        let id = drift_core::CategoryId(parse_prefixed(&r.id, 'k')?);
        if doc.category(id).is_some() {
            return Err(LoadError::DuplicateId(r.id));
        }
        let category = drift_core::Category {
            name: r.name,
            height: height_read(r.bottom, r.height),
            order: i32::try_from(order).unwrap_or(i32::MAX),
        };
        doc.insert_category(id, category);
    }
    Ok(())
}
