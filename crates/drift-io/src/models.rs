//! Where views of 3D models came from in `.drift` files: the `models` table (an addition at
//! format 54, fixture `v54.25`). Its curves, hatches and views are the drawing's own, and an
//! older 54 build passes over the table and keeps it, so what it says is checked against the
//! drawing on reading: what has gone since is none.
//!
//! A curve is written as an array: `["e12", "v", [0,0,40,0], 1, [2]]`. First its id, or `null`
//! once it was deleted. Then its ink (`v` seen, `h` hidden, `c` cut). Then its shape as it was
//! drawn, from the view's `at`, its kind told by how many numbers there are: a circle's 3
//! (center, radius), a line's 4 (its ends), an arc's 5 (center, radius, start, sweep, in
//! radians), an ellipse's 7 (center, major axis, minor radius, start, sweep), a Bézier's 8. Then
//! which side of a line its faces are on (1 left, 2 right, 3 both, 0 not known), and the parts
//! it is an edge of, by their places in `parts`.
//!
//! A view drawn where one of the drawing's section or elevation marks says has the side `mark`
//! and a `mark`: `{"id": "n1", "arm": 1, "line": [[-1000,1000],[6000,1000]], "look": [0,1]}`.
//! The mark (left out once it was deleted) and which of its ways (left out for the first), and
//! where it stood and which way it looked when the view was drawn, in the drawing's millimeters.
//! `undrawn` has marks spelled the same way, that the file drew nothing for.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use drift_core::{
    AnnotationId, Bounds, CurveOrigin, DVec2, DVec3, Document, EntityId, FillId, Hatch, MARK_SIDE,
    MarkCut, ModelCurve, ModelHatch, ModelId, ModelInk, ModelSource, ModelView, Rgb, Shape, ViewId,
};
use serde::{Deserialize, Serialize};

use crate::{LoadError, model::Side, parse_id, parse_prefixed};

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ModelRecord {
    id: String,
    file: String,
    /// As sixteen hex digits.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hash: String,
    /// (54.28) Where the file was, from the drawing's folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    relative: String,
    /// (54.30) The file's camera the view is of, and whether it is drawn over the plan.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    camera: String,
    #[serde(default, skip_serializing_if = "is_false")]
    in_place: bool,
    unit: f64,
    turn: [[f64; 3]; 3],
    middle: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    off: Option<[f64; 3]>,
    size: [f64; 3],
    #[serde(default, skip_serializing_if = "is_false")]
    first_angle: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hatches: Vec<HatchRecord>,
    views: Vec<ModelViewRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    undrawn: Vec<MarkRecord>,
}

/// How a material is hatched, spelled as a hatch in `fills` is.
#[derive(Debug, Serialize, Deserialize)]
struct HatchRecord {
    material: String,
    pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    model: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ModelViewRecord {
    side: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<MarkRecord>,
    at: [f64; 2],
    scale: f64,
    /// The model's box, from `at`: least x and y, most x and y.
    #[serde(rename = "box")]
    bounds: [f64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cut: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<String>,
    curves: Vec<CurveRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hatches: Vec<PieceRecord>,
}

/// The mark a view is cut at, and how that was when it was drawn.
#[derive(Debug, Serialize, Deserialize)]
struct MarkRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "is_first")]
    arm: u32,
    line: Vec<[f64; 2]>,
    look: [f64; 2],
    /// What an elevation saw of what was on its side (54.31).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<crate::drafting::RangeRecord>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CurveRecord(
    Option<String>,
    String,
    Vec<f64>,
    #[serde(default)] u8,
    #[serde(default)] Vec<u32>,
);

/// A hatch: its fill, or null once it was deleted, and the curves round it, by their places
/// in the view's.
#[derive(Debug, Serialize, Deserialize)]
struct PieceRecord(Option<String>, Vec<u32>);

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_first(arm: &u32) -> bool {
    *arm == 0
}

// ----- Writing --------------------------------------------------------------------------------

/// The models there are views of. One whose curves are all gone isn't written: there is nothing
/// to draw again.
pub(crate) fn records(doc: &Document) -> Vec<ModelRecord> {
    doc.models()
        .filter(|(id, _)| doc.model_is_drawn(*id))
        .map(|(id, m)| record(doc, id, m))
        .collect()
}

fn record(doc: &Document, id: ModelId, m: &ModelSource) -> ModelRecord {
    ModelRecord {
        id: id.to_string(),
        file: m.file.clone(),
        hash: match m.hash {
            0 => String::new(),
            hash => format!("{hash:016x}"),
        },
        relative: m.relative.clone(),
        camera: m.camera.clone(),
        in_place: m.in_place,
        unit: m.unit_mm,
        turn: m.turn.map(|v| v.to_array()),
        middle: m.middle.to_array(),
        off: (m.off != DVec3::ZERO).then(|| m.off.to_array()),
        size: m.size.to_array(),
        first_angle: m.first_angle,
        hidden: m.hidden,
        parts: m.parts.clone(),
        left_out: m.left_out.iter().cloned().collect(),
        hatches: m.hatches.iter().map(|(of, h)| hatch(of, h)).collect(),
        views: m.views.iter().map(|v| view(doc, v)).collect(),
        undrawn: (m.undrawn.iter().map(|m| mark(doc, m)))
            .filter(|m| m.id.is_some())
            .collect(),
    }
}

fn mark(doc: &Document, m: &MarkCut) -> MarkRecord {
    MarkRecord {
        id: m
            .mark
            .filter(|a| doc.annotation(*a).is_some())
            .map(|a| a.to_string()),
        arm: m.arm,
        line: m.line.iter().map(|p| p.to_array()).collect(),
        look: m.look.to_array(),
        range: m.range.as_ref().map(crate::drafting::range_record),
    }
}

fn hatch(material: &str, h: &Hatch) -> HatchRecord {
    HatchRecord {
        material: material.to_owned(),
        pattern: h.pattern.clone(),
        scale: (h.scale != 1.0).then_some(h.scale),
        angle: (h.angle != 0.0).then_some(h.angle),
        origin: (h.origin != DVec2::ZERO).then(|| h.origin.to_array()),
        model: h.model,
        background: h.background.map(Rgb::hex),
    }
}

fn view(doc: &Document, v: &ModelView) -> ModelViewRecord {
    let (lo, hi) = (v.bounds.min, v.bounds.max);
    ModelViewRecord {
        side: v.side.clone(),
        mark: v.mark.as_ref().map(|m| mark(doc, m)),
        at: v.at.to_array(),
        scale: v.scale,
        bounds: [lo.x, lo.y, hi.x, hi.y],
        cut: v.cut,
        view: v
            .view
            .filter(|w| doc.view(*w).is_some())
            .map(|w| w.to_string()),
        curves: v
            .curves
            .iter()
            .map(|c| {
                // (An id that is free again could be another curve's once the file is opened.)
                let id = c.id.filter(|e| doc.contains(*e)).map(|e| e.to_string());
                let ink = match c.ink {
                    ModelInk::Cut => "c",
                    ModelInk::Visible => "v",
                    ModelInk::Hidden => "h",
                };
                let of = &c.origin;
                CurveRecord(
                    id,
                    ink.into(),
                    numbers(&c.shape),
                    of.beside,
                    of.parts.clone(),
                )
            })
            .collect(),
        hatches: v
            .hatches
            .iter()
            .map(|h| {
                let fill = h.fill.filter(|f| doc.fill(*f).is_some());
                PieceRecord(fill.map(|f| f.to_string()), h.boundary.clone())
            })
            .collect(),
    }
}

fn numbers(shape: &Shape) -> Vec<f64> {
    match *shape {
        Shape::Point(p) => p.to_array().to_vec(),
        Shape::Line { a, b } => vec![a.x, a.y, b.x, b.y],
        Shape::Circle { center, radius } => vec![center.x, center.y, radius],
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => vec![center.x, center.y, radius, start, sweep],
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => vec![center.x, center.y, major.x, major.y, minor, start, sweep],
        Shape::Bezier { p } => p.iter().flat_map(|p| p.to_array()).collect(),
    }
}

// ----- Reading --------------------------------------------------------------------------------

/// Read the models' records into `doc`, after its curves, fills and views. An older build may
/// have deleted what a record names (rule 3 of the format's policy): that is none then, as is
/// what a second record claims, or what isn't a curve. What no build writes (a number that
/// isn't one, a side there is none of) is refused.
pub(crate) fn insert_all(doc: &mut Document, records: Vec<ModelRecord>) -> Result<(), LoadError> {
    let mut claimed = Claimed::default();
    for r in records {
        let id = ModelId(parse_prefixed(&r.id, 'd')?);
        if doc.model(id).is_some() {
            return Err(LoadError::DuplicateId(r.id));
        }
        let name = r.id.clone();
        let model = parse(doc, &mut claimed, r)?;
        if !model.is_valid() {
            return Err(LoadError::NonFinite(name));
        }
        doc.insert_model(id, model).map_err(LoadError::Document)?;
    }
    Ok(())
}

/// What a record read before has already.
#[derive(Default)]
struct Claimed {
    curves: HashSet<EntityId>,
    fills: HashSet<FillId>,
    views: HashSet<ViewId>,
}

fn parse(doc: &Document, claimed: &mut Claimed, r: ModelRecord) -> Result<ModelSource, LoadError> {
    let bad = |field| LoadError::InvalidField {
        id: r.id.clone(),
        field,
    };
    let mut hatches = BTreeMap::new();
    for h in r.hatches {
        let own = |v: Option<f64>, usual| v.unwrap_or(usual);
        let hatch = Hatch {
            pattern: h.pattern,
            scale: own(h.scale, 1.0),
            angle: own(h.angle, 0.0),
            origin: h.origin.map_or(DVec2::ZERO, DVec2::from_array),
            model: h.model,
            background: crate::drafting::parse_color(&r.id, &h.background)?,
        };
        let sound = hatch.scale.is_finite() && hatch.scale > 0.0;
        if !(sound && hatch.angle.is_finite() && hatch.origin.is_finite()) {
            return Err(bad("hatches"));
        }
        hatches.insert(h.material, hatch);
    }
    let mut views = Vec::with_capacity(r.views.len());
    for v in r.views {
        if Side::named(&v.side).is_none() && v.side != MARK_SIDE {
            return Err(bad("side"));
        }
        let mark = v.mark.map(|m| cut_at(doc, m)).transpose()?;
        let mut curves = Vec::with_capacity(v.curves.len());
        for CurveRecord(id, ink, numbers, beside, parts) in v.curves {
            let id = match id {
                Some(id) => Some(parse_id(&id)?),
                None => None,
            };
            let is_curve = |e: &EntityId| doc.get(*e).is_some_and(|e| !e.kind.is_point());
            curves.push(ModelCurve {
                id: id.filter(is_curve).filter(|e| claimed.curves.insert(*e)),
                ink: match ink.as_str() {
                    "c" => ModelInk::Cut,
                    "v" => ModelInk::Visible,
                    "h" => ModelInk::Hidden,
                    _ => return Err(bad("curves")),
                },
                shape: shape(&numbers).ok_or_else(|| bad("curves"))?,
                origin: CurveOrigin {
                    beside: if beside <= 3 { beside } else { 0 },
                    parts: parts
                        .into_iter()
                        .filter(|p| (*p as usize) < r.parts.len())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                },
            });
        }
        let mut pieces = Vec::with_capacity(v.hatches.len());
        for PieceRecord(fill, mut boundary) in v.hatches {
            let fill = match fill {
                Some(f) => Some(FillId(parse_prefixed(&f, 'f')?)),
                None => None,
            };
            boundary.retain(|k| (*k as usize) < curves.len());
            pieces.push(ModelHatch {
                fill: fill
                    .filter(|f| doc.fill(*f).is_some())
                    .filter(|f| claimed.fills.insert(*f)),
                boundary,
            });
        }
        let view = match v.view {
            Some(w) => Some(ViewId(parse_prefixed(&w, 'w')?)),
            None => None,
        };
        let [x0, y0, x1, y1] = v.bounds;
        views.push(ModelView {
            side: v.side,
            mark,
            at: DVec2::from_array(v.at),
            scale: v.scale,
            bounds: Bounds {
                min: DVec2::new(x0, y0),
                max: DVec2::new(x1, y1),
            },
            cut: v.cut,
            view: view
                .filter(|w| doc.view(*w).is_some())
                .filter(|w| claimed.views.insert(*w)),
            curves,
            hatches: pieces,
        });
    }
    let undrawn: Result<Vec<MarkCut>, _> = r.undrawn.into_iter().map(|m| cut_at(doc, m)).collect();
    // (One of a mark that is gone says nothing.)
    let mut undrawn = undrawn?;
    undrawn.retain(|m| m.mark.is_some());
    Ok(ModelSource {
        file: r.file,
        // (One that can't be read is one that isn't known, as a linked file's is.)
        hash: match r.hash.len() {
            16 => u64::from_str_radix(&r.hash, 16).unwrap_or(0),
            _ => 0,
        },
        relative: r.relative,
        camera: r.camera,
        in_place: r.in_place,
        unit_mm: r.unit,
        turn: r.turn.map(DVec3::from_array),
        middle: DVec3::from_array(r.middle),
        off: r.off.map_or(DVec3::ZERO, DVec3::from_array),
        size: DVec3::from_array(r.size),
        first_angle: r.first_angle,
        hidden: r.hidden,
        parts: r.parts,
        left_out: r.left_out.into_iter().collect(),
        hatches,
        views,
        undrawn,
    })
}

fn cut_at(doc: &Document, m: MarkRecord) -> Result<MarkCut, LoadError> {
    let range = crate::drafting::parse_range(m.id.as_deref().unwrap_or("models"), m.range)?;
    let id = match m.id {
        Some(a) => Some(AnnotationId(parse_prefixed(&a, 'n')?)),
        None => None,
    };
    // (Another kind of annotation is no more of a mark than none is.)
    let is_mark = |a: &AnnotationId| doc.annotation(*a).is_some_and(|a| a.set().is_some());
    Ok(MarkCut {
        mark: id.filter(is_mark),
        arm: m.arm,
        line: m.line.into_iter().map(DVec2::from_array).collect(),
        look: DVec2::from_array(m.look),
        range,
    })
}

fn shape(n: &[f64]) -> Option<Shape> {
    let v = DVec2::new;
    Some(match *n {
        [x, y, radius] => Shape::Circle {
            center: v(x, y),
            radius,
        },
        [ax, ay, bx, by] => Shape::Line {
            a: v(ax, ay),
            b: v(bx, by),
        },
        [x, y, radius, start, sweep] => Shape::Arc {
            center: v(x, y),
            radius,
            start,
            sweep,
        },
        [x, y, mx, my, minor, start, sweep] => Shape::Ellipse {
            center: v(x, y),
            major: v(mx, my),
            minor,
            start,
            sweep,
        },
        [a, b, c, d, e, f, g, h] => Shape::Bezier {
            p: [v(a, b), v(c, d), v(e, f), v(g, h)],
        },
        _ => return None,
    })
}
