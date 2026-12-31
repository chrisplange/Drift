//! File records for drafting content (format 7): fills and hatches, annotations, dimension
//! prefixes / suffixes / tolerances, and the drafting style.

use drift_core::{
    Anchor, AngleFormat, Annotation, AnnotationId, AnnotationRef, ArrowStyle, Attach, DVec2,
    DimNote, DimTextAt, Document, DocumentError, DraftStyle, EntityId, ExtensionLines, Fill,
    FillId, FillKind, Hatch, LastShape, LayerId, Leader, LeaderEnd, LeaderShape, LineWeight,
    MOST_DECIMALS, MarkStyle, NamedStyle, NoteFrame, NoteStyle, OrdinateAxis, OutlineEdge, Rgb,
    Shown, SlopeFormat, SpotKind, Standard, StyleId, StyleOverride, TextAlign, Tolerance,
};
use drift_core::{NoteList, NoteRun, TextFont};
use serde::{Deserialize, Serialize};

use crate::preds::{is_false, is_true, is_zero_i32, yes};
use crate::{LENGTH_FORMATS, LoadError, parse_id, parse_layer_id, parse_prefixed};

pub(crate) fn parse_color(id: &str, c: &Option<String>) -> Result<Option<Rgb>, LoadError> {
    match c {
        Some(c) => Rgb::parse(c).map(Some).ok_or(LoadError::MissingField {
            id: id.to_owned(),
            field: "color",
        }),
        None => Ok(None),
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct FillRecord {
    /// (A block's fills have none.)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    boundary: Vec<String>,
    seed: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pattern: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opacity: Option<f64>,
    /// A solid fill in the paper's own colour, hiding what is beneath it (an addition at
    /// 48: fixture v48.1). An older build shows a solid fill in the layer's colour.
    #[serde(default, skip_serializing_if = "is_false")]
    paper: bool,
    /// Hatch line weight in mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weight: Option<f64>,
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    order: i32,
    /// An edit left it covering more than one area (v37).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    divided: bool,
    /// The path (a shape drawn as one) it fills the inside of (v38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    /// The shape a lost fill last had (v47, #464).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last: Option<LastRecord>,
    /// A block's fill of an area of its curves under its other fills, beneath those curves
    /// (an addition at 49: fixture v49.4). An older build finds no area for it among the
    /// rest of the block's curves, and leaves it out.
    #[serde(default, skip_serializing_if = "is_false")]
    under: bool,
    /// When a block shows it: a yes/no variable of the block's sketch (v52).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shown_when: Option<crate::ShownWhen>,
    /// A block's fill left out of what a copy draws (v52).
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
}

/// A lost fill's last shape: each loop a list of edges, a line `[ax, ay, bx, by]` or an arc
/// `[cx, cy, radius, start, sweep]` (angles in radians: a kept shape, read back bit for bit),
/// the curves that moved with it, whether it was kept whole across curves that cross it, and
/// how many areas it covered.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LastRecord {
    outer: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    holes: Vec<Vec<Vec<f64>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    curves: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    crossed: bool,
    #[serde(default, skip_serializing_if = "is_zero_parts")]
    parts: usize,
}

fn is_zero_parts(n: &usize) -> bool {
    *n == 0
}

fn last_record(doc: &Document, last: &LastShape) -> LastRecord {
    let edges = |l: &[OutlineEdge]| {
        l.iter()
            .map(|e| match *e {
                OutlineEdge::Line { a, b } => vec![a.x, a.y, b.x, b.y],
                OutlineEdge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => vec![center.x, center.y, radius, start, sweep],
            })
            .collect()
    };
    LastRecord {
        outer: edges(&last.outer),
        holes: last.holes.iter().map(|h| edges(h)).collect(),
        // (Curves deleted since are dropped, as from a boundary.)
        curves: last
            .curves
            .iter()
            .filter(|e| doc.contains(**e))
            .map(|e| e.to_string())
            .collect(),
        crossed: last.crossed,
        parts: last.parts,
    }
}

fn parse_last(id: &str, r: LastRecord) -> Result<LastShape, LoadError> {
    let bad = || LoadError::MissingField {
        id: id.to_owned(),
        field: "last",
    };
    let edges = |l: Vec<Vec<f64>>| -> Result<Vec<OutlineEdge>, LoadError> {
        if l.is_empty() {
            return Err(bad());
        }
        l.into_iter()
            .map(|e| {
                if !e.iter().all(|v| v.is_finite()) {
                    return Err(LoadError::NonFinite(id.to_owned()));
                }
                match e[..] {
                    [ax, ay, bx, by] => Ok(OutlineEdge::Line {
                        a: DVec2::new(ax, ay),
                        b: DVec2::new(bx, by),
                    }),
                    [cx, cy, radius, start, sweep] if radius > 0.0 => Ok(OutlineEdge::Arc {
                        center: DVec2::new(cx, cy),
                        radius,
                        start,
                        sweep,
                    }),
                    _ => Err(bad()),
                }
            })
            .collect()
    };
    let curves: Result<Vec<EntityId>, _> = r.curves.iter().map(|c| parse_id(c)).collect();
    let mut curves = curves?;
    curves.sort_unstable();
    curves.dedup();
    Ok(LastShape {
        outer: edges(r.outer)?,
        holes: r.holes.into_iter().map(edges).collect::<Result<_, _>>()?,
        curves,
        crossed: r.crossed,
        parts: r.parts,
    })
}

pub(crate) fn fill_record(doc: &Document, id: FillId, f: &Fill) -> FillRecord {
    let mut r = style_record(f);
    r.id = id.to_string();
    // Curves deleted since are dropped: their ids could be reused.
    r.boundary = f
        .boundary
        .iter()
        .filter(|e| doc.contains(**e))
        .map(|e| e.to_string())
        .collect();
    r.path = f
        .path
        .filter(|p| doc.path(*p).is_some())
        .map(|p| p.to_string());
    r.last = f.last.as_deref().map(|l| last_record(doc, l));
    r
}

/// A block's fill: its seed and style.
pub(crate) fn block_fill_record(f: &Fill) -> FillRecord {
    let mut r = style_record(f);
    r.layer = None;
    r.order = 0;
    r.divided = false;
    // It filled a shape (v41).
    r.path = f.path.map(|_| "shape".to_owned());
    r.under = f.under;
    r.hidden = f.hidden;
    r
}

fn style_record(f: &Fill) -> FillRecord {
    let default = Fill::new(Vec::new(), DVec2::ZERO, FillKind::Solid);
    let mut r = FillRecord {
        id: String::new(),
        kind: "solid".into(),
        boundary: Vec::new(),
        seed: f.seed.to_array(),
        pattern: None,
        scale: None,
        angle: None,
        origin: None,
        model: false,
        background: None,
        layer: (f.layer != LayerId::DEFAULT).then(|| f.layer.to_string()),
        color: f.color.map(Rgb::hex),
        opacity: None,
        paper: false,
        weight: f.weight.map(LineWeight::mm),
        order: f.order,
        divided: f.divided,
        path: None,
        last: None,
        under: false,
        shown_when: f.shown.map(crate::ShownWhen::of),
        hidden: false,
    };
    match &f.kind {
        FillKind::Paper => r.paper = true,
        FillKind::Solid => {
            r.opacity = (f.opacity != default.opacity).then_some(f.opacity);
        }
        FillKind::Hatch(h) => {
            r.kind = "hatch".into();
            r.pattern = Some(h.pattern.clone());
            r.scale = (h.scale != 1.0).then_some(h.scale);
            r.angle = (h.angle != 0.0).then_some(h.angle);
            r.origin = (h.origin != DVec2::ZERO).then(|| h.origin.to_array());
            r.model = h.model;
            r.background = h.background.map(Rgb::hex);
        }
    }
    r
}

pub(crate) fn parse_fill(r: FillRecord) -> Result<(FillId, Fill), LoadError> {
    let id = FillId(parse_prefixed(&r.id, 'f')?);
    Ok((id, parse_fill_body(r)?))
}

/// A block's fill.
pub(crate) fn parse_block_fill(mut r: FillRecord, block: &str) -> Result<Fill, LoadError> {
    if r.id.is_empty() {
        r.id = block.to_owned();
    }
    let shape = r.path.take().is_some();
    let (under, hidden) = (r.under, r.hidden);
    let mut fill = parse_fill_body(r)?;
    fill.under = under;
    fill.hidden = hidden;
    fill.boundary.clear();
    fill.layer = LayerId::DEFAULT;
    fill.divided = false;
    fill.last = None;
    fill.path = shape.then_some(drift_core::blocks::SHAPE_FILL);
    Ok(fill)
}

fn parse_fill_body(r: FillRecord) -> Result<Fill, LoadError> {
    let boundary: Result<Vec<EntityId>, _> = r.boundary.iter().map(|b| parse_id(b)).collect();
    let seed = DVec2::from_array(r.seed);
    if !seed.is_finite() {
        return Err(LoadError::NonFinite(r.id));
    }
    let kind = match r.kind.as_str() {
        "solid" if r.paper => FillKind::Paper,
        "solid" => FillKind::Solid,
        "hatch" => FillKind::Hatch(Hatch {
            pattern: r.pattern.clone().ok_or(LoadError::MissingField {
                id: r.id.clone(),
                field: "pattern",
            })?,
            scale: r.scale.unwrap_or(1.0),
            angle: r.angle.unwrap_or(0.0),
            origin: r.origin.map_or(DVec2::ZERO, DVec2::from_array),
            model: r.model,
            background: parse_color(&r.id, &r.background)?,
        }),
        other => return Err(LoadError::UnknownConstraint(format!("fill {other}"))),
    };
    let mut fill = Fill::new(boundary?, seed, kind);
    if let Some(l) = &r.layer {
        fill.layer = parse_layer_id(l)?;
    }
    fill.color = parse_color(&r.id, &r.color)?;
    if let Some(o) = r.opacity {
        fill.opacity = o.clamp(0.0, 1.0);
    }
    fill.weight = r.weight.map(LineWeight::nearest_cad);
    fill.order = r.order;
    fill.divided = r.divided;
    fill.path = match &r.path {
        Some(p) => Some(drift_core::PathId(crate::parse_prefixed(p, 'p')?)),
        None => None,
    };
    fill.last = match r.last {
        Some(last) => Some(std::sync::Arc::new(parse_last(&r.id, last)?)),
        None => None,
    };
    fill.shown = match &r.shown_when {
        Some(s) => Some(s.parse()?),
        None => None,
    };
    Ok(fill)
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct AnchorRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    t: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LeaderRecord {
    to: AnchorRecord,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<String>,
    /// A bent leader's bend, from its tip (v24).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bend: Option<[f64; 2]>,
    /// A curved leader's bow, as a fraction of its length (v24).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bulge: Option<f64>,
    /// Without a shoulder into the text (v24); absent has one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    no_shoulder: bool,
    /// The shoulder's length, paper mm (v24); absent is the usual length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shoulder: Option<f64>,
    /// How big its end is, paper mm (v53); absent is the note's arrow size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<f64>,
    /// Where on the text it lands (v53): `middle`, `bottom` or `underline`; absent is the
    /// first line's middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach: Option<String>,
}

fn anchor_record(a: &Anchor) -> AnchorRecord {
    match *a {
        Anchor::Free(p) => AnchorRecord {
            at: Some(p.to_array()),
            ..Default::default()
        },
        Anchor::Point(e) => AnchorRecord {
            point: Some(e.to_string()),
            ..Default::default()
        },
        Anchor::Curve { curve, t } => AnchorRecord {
            curve: Some(curve.to_string()),
            t: Some(t),
            ..Default::default()
        },
    }
}

/// The anchor in field `field` of the record `id`.
fn parse_anchor(id: &str, field: &'static str, r: &AnchorRecord) -> Result<Anchor, LoadError> {
    let missing = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    Ok(match (r.at, &r.point, &r.curve) {
        (Some(p), None, None) => {
            let p = DVec2::from_array(p);
            if !p.is_finite() {
                return Err(LoadError::NonFinite(id.to_owned()));
            }
            Anchor::Free(p)
        }
        (None, Some(p), None) => Anchor::Point(parse_id(p)?),
        (None, None, Some(c)) => Anchor::Curve {
            curve: parse_id(c)?,
            t: r.t.ok_or_else(|| missing("t"))?,
        },
        _ => return Err(missing(field)),
    })
}

pub(crate) fn leader_record(l: &Leader) -> LeaderRecord {
    LeaderRecord {
        to: anchor_record(&l.to),
        end: (l.end != LeaderEnd::Arrow).then(|| l.end.key().to_owned()),
        bend: match l.shape {
            LeaderShape::Bent(b) => Some(b.to_array()),
            _ => None,
        },
        bulge: match l.shape {
            LeaderShape::Curved(k) => Some(k),
            _ => None,
        },
        no_shoulder: !l.shoulder,
        shoulder: (l.shoulder_len != Leader::SHOULDER).then_some(l.shoulder_len),
        size: l.size,
        attach: (l.attach != Attach::Top).then(|| l.attach.key().to_owned()),
    }
}

pub(crate) fn parse_leader(id: &str, l: &LeaderRecord) -> Result<Leader, LoadError> {
    let missing = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let finite = |v: [f64; 2]| {
        let p = DVec2::from_array(v);
        p.is_finite()
            .then_some(p)
            .ok_or_else(|| LoadError::NonFinite(id.to_owned()))
    };
    let to = parse_anchor(id, "to", &l.to)?;
    let end = match &l.end {
        Some(e) => LeaderEnd::parse(e).ok_or_else(|| missing("end"))?,
        None => LeaderEnd::Arrow,
    };
    let shape = match (l.bend, l.bulge) {
        (Some(b), _) => LeaderShape::Bent(finite(b)?),
        (None, Some(k)) if k.is_finite() => LeaderShape::Curved(k.clamp(-1.0, 1.0)),
        (None, Some(_)) => return Err(LoadError::NonFinite(id.to_owned())),
        (None, None) => LeaderShape::Straight,
    };
    let shoulder_len = match l.shoulder {
        Some(len) if len.is_finite() && len >= 0.0 => len.min(100.0),
        Some(_) => return Err(missing("shoulder")),
        None => Leader::SHOULDER,
    };
    let invalid = |field| LoadError::InvalidField {
        id: id.to_owned(),
        field,
    };
    let attach = match &l.attach {
        Some(a) => Attach::parse(a).ok_or_else(|| invalid("attach"))?,
        None => Attach::Top,
    };
    let leader = Leader {
        to,
        end,
        shape,
        shoulder: !l.no_shoulder,
        shoulder_len,
        size: l.size,
        attach,
    };
    if !leader.size_is_valid() {
        return Err(invalid("size"));
    }
    Ok(leader)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum AnnotationRecord {
    Note {
        id: String,
        text: String,
        at: [f64; 2],
        /// The one leader notes had before v24 (read, not written).
        #[serde(default, skip_serializing)]
        leader: Option<Box<LeaderRecord>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        leaders: Vec<LeaderRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        /// Wrap width, paper mm.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wrap: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        frame: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        mask: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bold: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        italic: bool,
        /// Text height, paper mm.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f64>,
        #[serde(flatten)]
        more: NoteMore,
    },
    CentreMark {
        id: String,
        curve: String,
    },
    Centreline {
        id: String,
        a: String,
        b: String,
    },
    HoleCallout {
        id: String,
        curve: String,
        at: [f64; 2],
        #[serde(default, skip_serializing_if = "String::is_empty")]
        suffix: String,
    },
    ChamferCallout {
        id: String,
        line: String,
        at: [f64; 2],
    },
    Ordinate {
        id: String,
        origin: String,
        point: String,
        axis: String,
        at: f64,
    },
    Section {
        id: String,
        a: [f64; 2],
        b: [f64; 2],
        label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sheet: String,
        #[serde(default, skip_serializing_if = "is_false")]
        flip: bool,
        /// The corners the cutting line is jogged through (v53).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        via: Vec<[f64; 2]>,
        /// The view the mark points at (`w3`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<String>,
        #[serde(flatten)]
        set: MarkSetRecord,
    },
    Elevation {
        id: String,
        at: [f64; 2],
        angle: f64,
        label: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sheet: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<String>,
        /// The other ways it looks (v53).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        more: Vec<ArmRecord>,
        #[serde(flatten)]
        set: MarkSetRecord,
    },
    /// A grid line's name and bubbles (v53).
    Grid {
        id: String,
        line: String,
        name: String,
        /// Whether there is a bubble past the line's first end and its second.
        heads: [bool; 2],
        /// How far each bubble is set to one side (paper mm).
        #[serde(default, skip_serializing_if = "no_shift")]
        shift: [f64; 2],
    },
    /// A level, coordinates or a slope (v53).
    Spot {
        id: String,
        /// Where it is, as a leader's `to`.
        at: AnchorRecord,
        /// `level`, `coordinates` or `slope`.
        reads: String,
        /// The point a level or coordinates are measured from; absent is the origin.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// How a slope is written: `percent` or `degrees`; absent is a ratio.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show: Option<String>,
        /// Where its text stands from there (paper mm).
        #[serde(default, skip_serializing_if = "no_offset")]
        label: [f64; 2],
        #[serde(default, skip_serializing_if = "String::is_empty")]
        prefix: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        suffix: String,
        /// Written in place of the value.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
    },
}

/// What a section or elevation mark, or a detail's callout, says beside its number and sheet,
/// and where it is drawn (54.4).
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct MarkSetRecord {
    /// The viewport of its view it reads (`r14`); absent is the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<String>,
    /// The coarsest scale (1 : n) it is drawn at on sheets; absent is any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    coarsest: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    /// What an elevation's first way sees (54.31); absent is all there is on its side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<RangeRecord>,
}

/// What a way of an elevation mark sees, from where the mark stands (54.31): from `left` to
/// `right` along the picture's right, and `depth` far, in mm.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct RangeRecord {
    left: f64,
    right: f64,
    depth: f64,
}

pub(crate) fn range_record(r: &drift_core::MarkRange) -> RangeRecord {
    RangeRecord {
        left: r.left,
        right: r.right,
        depth: r.depth,
    }
}

/// The range of the mark `id`, which is refused if no drawing can keep it.
pub(crate) fn parse_range(
    id: &str,
    r: Option<RangeRecord>,
) -> Result<Option<drift_core::MarkRange>, LoadError> {
    let range = r.map(|r| drift_core::MarkRange {
        left: r.left,
        right: r.right,
        depth: r.depth,
    });
    if range.is_some_and(|r| !r.holds()) {
        return Err(LoadError::InvalidField {
            id: id.to_owned(),
            field: "range",
        });
    }
    Ok(range)
}

pub(crate) fn mark_set_record(set: &drift_core::MarkSet) -> MarkSetRecord {
    MarkSetRecord {
        port: set.port.map(|p| p.to_string()),
        coarsest: set.coarsest,
        note: set.note.clone(),
        range: set.range.as_ref().map(range_record),
    }
}

/// The settings of the mark, or the detail view, `id`.
/// As [`parse_mark_set`], for what is no elevation and so sees no range: one written on it
/// is let go.
pub(crate) fn parse_mark_set_alone(
    id: &str,
    r: MarkSetRecord,
) -> Result<drift_core::MarkSet, LoadError> {
    let range = None;
    parse_mark_set(id, MarkSetRecord { range, ..r })
}

pub(crate) fn parse_mark_set(id: &str, r: MarkSetRecord) -> Result<drift_core::MarkSet, LoadError> {
    let set = drift_core::MarkSet {
        port: parse_port(r.port.as_deref())?,
        coarsest: r.coarsest,
        note: r.note,
        range: parse_range(id, r.range)?,
    };
    if !set.holds() {
        return Err(LoadError::InvalidField {
            id: id.to_owned(),
            field: "coarsest",
        });
    }
    Ok(set)
}

pub(crate) fn parse_port(port: Option<&str>) -> Result<Option<drift_core::PortId>, LoadError> {
    let port = port.map(|p| crate::parse_prefixed(p, 'r').map(drift_core::PortId));
    port.transpose()
}

/// One of the other ways an elevation mark looks.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ArmRecord {
    angle: f64,
    label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sheet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<String>,
    /// The viewport of the view it reads (54.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<String>,
    /// What it sees (54.31).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<RangeRecord>,
}

fn no_offset(v: &[f64; 2]) -> bool {
    *v == [0.0; 2]
}

fn no_shift(shift: &[f64; 2]) -> bool {
    *shift == [0.0; 2]
}

pub(crate) fn annotation_record(id: AnnotationId, a: &Annotation) -> AnnotationRecord {
    let id = id.to_string();
    match a {
        Annotation::Note {
            text,
            at,
            leaders,
            style,
        } => AnnotationRecord::Note {
            id,
            text: text.clone(),
            at: at.to_array(),
            leader: None,
            leaders: leaders.iter().map(leader_record).collect(),
            align: (style.align != TextAlign::Left).then(|| style.align.name().to_owned()),
            wrap: style.wrap,
            frame: (style.frame != NoteFrame::None).then(|| style.frame.key().to_owned()),
            mask: style.mask,
            bold: style.bold,
            italic: style.italic,
            height: style.height,
            more: note_more(style, text),
        },
        Annotation::CentreMark { curve } => AnnotationRecord::CentreMark {
            id,
            curve: curve.to_string(),
        },
        Annotation::Centreline { a, b } => AnnotationRecord::Centreline {
            id,
            a: a.to_string(),
            b: b.to_string(),
        },
        Annotation::HoleCallout { curve, at, suffix } => AnnotationRecord::HoleCallout {
            id,
            curve: curve.to_string(),
            at: at.to_array(),
            suffix: suffix.clone(),
        },
        Annotation::ChamferCallout { line, at } => AnnotationRecord::ChamferCallout {
            id,
            line: line.to_string(),
            at: at.to_array(),
        },
        Annotation::Ordinate {
            origin,
            point,
            axis,
            at,
        } => AnnotationRecord::Ordinate {
            id,
            origin: origin.to_string(),
            point: point.to_string(),
            axis: match axis {
                OrdinateAxis::X => "x",
                OrdinateAxis::Y => "y",
            }
            .into(),
            at: *at,
        },
        Annotation::Section {
            a,
            b,
            label,
            sheet,
            flip,
            view,
            via,
            set,
        } => AnnotationRecord::Section {
            id,
            a: a.to_array(),
            b: b.to_array(),
            label: label.clone(),
            sheet: sheet.clone(),
            flip: *flip,
            via: via.iter().map(DVec2::to_array).collect(),
            view: view.map(|v| v.to_string()),
            set: mark_set_record(set),
        },
        Annotation::Elevation {
            at,
            angle,
            label,
            sheet,
            view,
            more,
            set,
        } => AnnotationRecord::Elevation {
            id,
            at: at.to_array(),
            angle: *angle,
            label: label.clone(),
            sheet: sheet.clone(),
            view: view.map(|v| v.to_string()),
            more: more
                .iter()
                .map(|arm| ArmRecord {
                    angle: arm.angle,
                    label: arm.label.clone(),
                    sheet: arm.sheet.clone(),
                    view: arm.view.map(|v| v.to_string()),
                    port: arm.port.map(|p| p.to_string()),
                    range: arm.range.as_ref().map(range_record),
                })
                .collect(),
            set: mark_set_record(set),
        },
        Annotation::Grid {
            line,
            name,
            heads,
            shift,
        } => AnnotationRecord::Grid {
            id,
            line: line.to_string(),
            name: name.clone(),
            heads: *heads,
            shift: *shift,
        },
        Annotation::Spot {
            at,
            what,
            label,
            prefix,
            suffix,
            text,
        } => AnnotationRecord::Spot {
            id,
            at: anchor_record(at),
            reads: match what {
                SpotKind::Level { .. } => "level",
                SpotKind::Coordinates { .. } => "coordinates",
                SpotKind::Slope { .. } => "slope",
            }
            .into(),
            from: what.from().map(|p| p.to_string()),
            show: match what {
                SpotKind::Slope { show } if *show != SlopeFormat::Ratio => {
                    Some(show.key().to_owned())
                }
                _ => None,
            },
            label: label.to_array(),
            prefix: prefix.clone(),
            suffix: suffix.clone(),
            text: text.clone(),
        },
    }
}

/// What 54.9 added to how a note is set, alike in the model, on a sheet and in a named style (which
/// has neither `angle` nor `runs`).
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct NoteMore {
    /// A font of its own, spelled as a text's is; one this build can't read is passed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    font: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    underline: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spacing: Option<f64>,
    /// `numbers` or `bullets`; another word is passed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    list: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    runs: Vec<RunRecord>,
}

/// A part of a note set its own way.
#[derive(Debug, Serialize, Deserialize)]
struct RunRecord {
    /// The characters before it.
    at: usize,
    /// Its words, after an `=`: the text may have been changed by a build that doesn't know of it,
    /// and it is of these words only. (With the `=` none is taken for the id of something.)
    words: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    underline: Option<bool>,
}

pub(crate) fn note_more(style: &NoteStyle, text: &str) -> NoteMore {
    NoteMore {
        font: style.font.as_ref().map(TextFont::name),
        underline: style.underline,
        spacing: style.spacing,
        list: (style.list != NoteList::None).then(|| style.list.key().to_owned()),
        angle: (style.angle != 0.0).then_some(style.angle),
        runs: style
            .runs
            .iter()
            .map(|r| RunRecord {
                at: r.at,
                words: std::iter::once('=')
                    .chain(text.chars().skip(r.at).take(r.len))
                    .collect(),
                bold: r.bold,
                italic: r.italic,
                underline: r.underline,
            })
            .collect(),
    }
}

/// `style` with `more`, for a note that says `text`.
pub(crate) fn with_more(
    id: &str,
    style: NoteStyle,
    more: NoteMore,
    text: &str,
) -> Result<NoteStyle, LoadError> {
    let missing = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let runs = more.runs.iter().filter_map(|r| {
        let words = r.words.strip_prefix('=')?;
        let len = words.chars().count();
        let there = text.chars().skip(r.at).take(len);
        there.eq(words.chars()).then_some(NoteRun {
            at: r.at,
            len,
            bold: r.bold,
            italic: r.italic,
            underline: r.underline,
        })
    });
    let style = NoteStyle {
        font: more.font.as_deref().and_then(TextFont::from_name),
        underline: more.underline,
        spacing: more.spacing,
        list: more
            .list
            .as_deref()
            .and_then(NoteList::parse)
            .unwrap_or_default(),
        angle: more.angle.unwrap_or(0.0),
        runs: runs.collect(),
        ..style
    };
    if style.spacing.is_some_and(|s| !(s.is_finite() && s > 0.0)) {
        return Err(missing("spacing"));
    }
    if !style.angle.is_finite() {
        return Err(LoadError::NonFinite(id.to_owned()));
    }
    Ok(style)
}

/// The parts of a note's style a file can have wrong, for a drawing's notes and a sheet's
/// alike. `mask`, `bold` and `italic` are plain flags: the caller sets them.
pub(crate) fn parse_note_style(
    id: &str,
    align: Option<&str>,
    wrap: Option<f64>,
    frame: Option<&str>,
    height: Option<f64>,
) -> Result<NoteStyle, LoadError> {
    let missing = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let positive = |v: Option<f64>, field| match v {
        Some(v) if v.is_finite() && v > 0.0 => Ok(Some(v)),
        Some(_) => Err(missing(field)),
        None => Ok(None),
    };
    Ok(NoteStyle {
        align: match align {
            Some(a) => TextAlign::ALL
                .into_iter()
                .find(|x| x.name() == a)
                .ok_or_else(|| missing("align"))?,
            None => TextAlign::Left,
        },
        wrap: positive(wrap, "wrap")?,
        frame: match frame {
            Some(f) => NoteFrame::parse(f).ok_or_else(|| missing("frame"))?,
            None => NoteFrame::None,
        },
        mask: false,
        bold: false,
        italic: false,
        height: positive(height, "height")?,
        ..NoteStyle::default()
    })
}

pub(crate) fn parse_annotation(
    r: AnnotationRecord,
) -> Result<(AnnotationId, Annotation), LoadError> {
    let missing = |id: &str, field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let finite = |id: &str, v: [f64; 2]| {
        let p = DVec2::from_array(v);
        if p.is_finite() {
            Ok(p)
        } else {
            Err(LoadError::NonFinite(id.to_owned()))
        }
    };
    let (id, a) = match r {
        AnnotationRecord::Note {
            id,
            text,
            at,
            leader,
            leaders,
            align,
            wrap,
            frame,
            mask,
            bold,
            italic,
            height,
            more,
        } => {
            let leaders = leader
                .as_deref()
                .into_iter()
                .chain(&leaders)
                .map(|l| parse_leader(&id, l))
                .collect::<Result<Vec<_>, _>>()?;
            let style = NoteStyle {
                mask,
                bold,
                italic,
                ..parse_note_style(&id, align.as_deref(), wrap, frame.as_deref(), height)?
            };
            let style = with_more(&id, style, more, &text)?;
            let at = finite(&id, at)?;
            (
                id,
                Annotation::Note {
                    text,
                    at,
                    leaders,
                    style,
                },
            )
        }
        AnnotationRecord::CentreMark { id, curve } => {
            let curve = parse_id(&curve)?;
            (id, Annotation::CentreMark { curve })
        }
        AnnotationRecord::Centreline { id, a, b } => {
            let (a, b) = (parse_id(&a)?, parse_id(&b)?);
            (id, Annotation::Centreline { a, b })
        }
        AnnotationRecord::HoleCallout {
            id,
            curve,
            at,
            suffix,
        } => {
            let (curve, at) = (parse_id(&curve)?, finite(&id, at)?);
            (id, Annotation::HoleCallout { curve, at, suffix })
        }
        AnnotationRecord::ChamferCallout { id, line, at } => {
            let (line, at) = (parse_id(&line)?, finite(&id, at)?);
            (id, Annotation::ChamferCallout { line, at })
        }
        AnnotationRecord::Ordinate {
            id,
            origin,
            point,
            axis,
            at,
        } => {
            let axis = match axis.as_str() {
                "x" => OrdinateAxis::X,
                "y" => OrdinateAxis::Y,
                _ => return Err(missing(&id, "axis")),
            };
            if !at.is_finite() {
                return Err(LoadError::NonFinite(id));
            }
            let (origin, point) = (parse_id(&origin)?, parse_id(&point)?);
            (
                id,
                Annotation::Ordinate {
                    origin,
                    point,
                    axis,
                    at,
                },
            )
        }
        AnnotationRecord::Section {
            id,
            a,
            b,
            label,
            sheet,
            flip,
            via,
            view,
            set,
        } => {
            let set = parse_mark_set_alone(&id, set)?;
            let (a, b) = (finite(&id, a)?, finite(&id, b)?);
            if via.len() > drift_core::MOST_CORNERS {
                return Err(LoadError::InvalidField { id, field: "via" });
            }
            let via = via
                .into_iter()
                .map(|p| finite(&id, p))
                .collect::<Result<Vec<_>, _>>()?;
            let view = parse_view_link(view.as_deref())?;
            (
                id,
                Annotation::Section {
                    a,
                    b,
                    via,
                    label,
                    sheet,
                    flip,
                    view,
                    set,
                },
            )
        }
        AnnotationRecord::Elevation {
            id,
            at,
            angle,
            label,
            sheet,
            view,
            more,
            set,
        } => {
            let set = parse_mark_set(&id, set)?;
            let view = parse_view_link(view.as_deref())?;
            let at = finite(&id, at)?;
            if !angle.is_finite() || more.iter().any(|arm| !arm.angle.is_finite()) {
                return Err(LoadError::NonFinite(id));
            }
            if more.len() > drift_core::MOST_ARMS {
                return Err(LoadError::InvalidField { id, field: "more" });
            }
            let more = more
                .into_iter()
                .map(|arm| {
                    Ok(drift_core::Arm {
                        angle: arm.angle,
                        label: arm.label,
                        sheet: arm.sheet,
                        view: parse_view_link(arm.view.as_deref())?,
                        port: parse_port(arm.port.as_deref())?,
                        range: parse_range(&id, arm.range)?,
                    })
                })
                .collect::<Result<Vec<_>, LoadError>>()?;
            (
                id,
                Annotation::Elevation {
                    at,
                    angle,
                    label,
                    sheet,
                    view,
                    more,
                    set,
                },
            )
        }
        AnnotationRecord::Grid {
            id,
            line,
            name,
            heads,
            shift,
        } => {
            // (That it is a line is checked as it goes in the drawing.)
            let line = parse_id(&line)?;
            if !shift.iter().all(|s| s.abs() <= drift_core::GRID_SHIFT_MAX) {
                return Err(LoadError::InvalidField { id, field: "shift" });
            }
            (
                id,
                Annotation::Grid {
                    line,
                    name,
                    heads,
                    shift,
                },
            )
        }
        AnnotationRecord::Spot {
            id,
            at,
            reads,
            from,
            show,
            label,
            prefix,
            suffix,
            text,
        } => {
            let invalid = |field| LoadError::InvalidField {
                id: id.clone(),
                field,
            };
            let from = from.map(|p| parse_id(&p)).transpose()?;
            let what = match reads.as_str() {
                "level" => SpotKind::Level { datum: from },
                "coordinates" => SpotKind::Coordinates { base: from },
                "slope" => SpotKind::Slope {
                    show: match show {
                        Some(s) => SlopeFormat::parse(&s).ok_or_else(|| invalid("show"))?,
                        None => SlopeFormat::Ratio,
                    },
                },
                _ => return Err(invalid("reads")),
            };
            let at = parse_anchor(&id, "at", &at)?;
            if matches!(at, Anchor::Curve { t, .. } if !t.is_finite()) {
                return Err(LoadError::NonFinite(id));
            }
            if !label.iter().all(|v| v.abs() <= drift_core::SPOT_REACH) {
                return Err(invalid("label"));
            }
            (
                id,
                Annotation::Spot {
                    at,
                    what,
                    label: DVec2::from_array(label),
                    prefix,
                    suffix,
                    text,
                },
            )
        }
    };
    Ok((AnnotationId(parse_prefixed(&id, 'n')?), a))
}

/// A mark's link to a view (`w3`); whether the view exists is checked once views are read.
fn parse_view_link(view: Option<&str>) -> Result<Option<drift_core::ViewId>, LoadError> {
    view.map(|v| parse_prefixed(v, 'w').map(drift_core::ViewId))
        .transpose()
}

/// A dimension's tolerance.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ToleranceRecord {
    Symmetric { value: f64 },
    Deviation { upper: f64, lower: f64 },
    Limits { upper: f64, lower: f64 },
    Fit { fit: String },
}

pub(crate) fn tolerance_record(t: &Tolerance) -> Option<ToleranceRecord> {
    Some(match t {
        Tolerance::None => return None,
        Tolerance::Symmetric(v) => ToleranceRecord::Symmetric { value: *v },
        Tolerance::Deviation { upper, lower } => ToleranceRecord::Deviation {
            upper: *upper,
            lower: *lower,
        },
        Tolerance::Limits { upper, lower } => ToleranceRecord::Limits {
            upper: *upper,
            lower: *lower,
        },
        Tolerance::Fit(f) => ToleranceRecord::Fit { fit: f.clone() },
    })
}

pub(crate) fn parse_tolerance(t: Option<ToleranceRecord>) -> Tolerance {
    match t {
        None => Tolerance::None,
        Some(ToleranceRecord::Symmetric { value }) => Tolerance::Symmetric(value),
        Some(ToleranceRecord::Deviation { upper, lower }) => Tolerance::Deviation { upper, lower },
        Some(ToleranceRecord::Limits { upper, lower }) => Tolerance::Limits { upper, lower },
        Some(ToleranceRecord::Fit { fit }) => Tolerance::Fit(fit),
    }
}

pub(crate) fn dim_note(
    prefix: Option<String>,
    suffix: Option<String>,
    tol: Option<ToleranceRecord>,
    above: Option<String>,
    below: Option<String>,
    text: Option<String>,
) -> Option<DimNote> {
    let note = DimNote {
        prefix: prefix.unwrap_or_default(),
        suffix: suffix.unwrap_or_default(),
        tolerance: parse_tolerance(tol),
        above: above.unwrap_or_default(),
        below: below.unwrap_or_default(),
        text: text.unwrap_or_default(),
    };
    (!note.is_empty()).then_some(note)
}

/// Where a dimension (`c…`) or annotation (`n…`) is shown, when not everywhere.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ShownRecord {
    of: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    canvas: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    sheets: bool,
    /// The views it is drawn in, if only some (v31).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    views: Vec<String>,
}

pub(crate) fn shown_record(
    r: AnnotationRef,
    s: Shown,
    views: Option<&std::collections::BTreeSet<drift_core::ViewId>>,
) -> ShownRecord {
    ShownRecord {
        of: match r {
            AnnotationRef::Dimension(id) => id.to_string(),
            AnnotationRef::Annotation(id) => id.to_string(),
        },
        canvas: s.canvas,
        sheets: s.sheets,
        views: views
            .into_iter()
            .flatten()
            .map(ToString::to_string)
            .collect(),
    }
}

/// Where a dimension or annotation is shown, and the views it is drawn in (empty: every
/// view).
pub(crate) type ParsedShown = (AnnotationRef, Shown, Vec<drift_core::ViewId>);

pub(crate) fn parse_shown(r: ShownRecord) -> Result<ParsedShown, LoadError> {
    let views = r
        .views
        .iter()
        .map(|v| parse_prefixed(v, 'w').map(drift_core::ViewId))
        .collect::<Result<Vec<_>, _>>()?;
    let of = if r.of.starts_with('c') {
        AnnotationRef::Dimension(drift_core::ConstraintId(parse_prefixed(&r.of, 'c')?))
    } else {
        AnnotationRef::Annotation(AnnotationId(parse_prefixed(&r.of, 'n')?))
    };
    Ok((
        of,
        Shown {
            canvas: r.canvas,
            sheets: r.sheets,
        },
        views,
    ))
}

/// What a dimension (`c…`) or annotation (`n…`) sets for itself over the drawing's style:
/// only the settings it overrides. `alt_units` and `color` take `"none"` for "none, whatever
/// the drawing has".
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StyleRecord {
    /// Whose it is; left out where the record sits inside what it styles (a sheet
    /// annotation's `style`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    of: String,
    /// The named style it follows (an addition, #805): one the file doesn't have is passed
    /// over, and the settings here stand as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    named: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrow: Option<String>,
    /// The head at a dimension's second end, where it is not the first one's (v53).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrow_far: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrow_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension_gap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension_overshoot: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aligned_text: Option<bool>,
    /// Where a dimension's value goes, with `aligned_text` (54.8): [`text_at`]. The rest of a
    /// dimension's graphics too; one no dimension can have is passed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extensions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_mask: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trailing_zeros: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leading_zero: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alt_units: Option<String>,
    /// How its values are written (additions, #805): the unit, spelled as `alt_units` is, the
    /// decimal places, the step in mm, and `dms` for angles in degrees, minutes and seconds.
    /// One this build doesn't know, or that no value can be written in, is passed over: the
    /// value is then as the drawing's units say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decimals: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    round: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angles: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

/// Where a dimension's value goes, as `aligned_text` and `text_at`. The first is all that builds
/// before 54.8 know, and what they set wins: the second says no more than which of two it is. It
/// is always written: left out, one an older build left that no longer holds would be taken for a
/// newer build's, and kept.
fn text_fields(at: DimTextAt) -> (bool, Option<String>) {
    let (aligned, at) = match at {
        DimTextAt::Above => (true, "above"),
        DimTextAt::Below => (true, "below"),
        DimTextAt::InLine => (false, "in_line"),
        DimTextAt::Horizontal => (false, "horizontal"),
    };
    (aligned, Some(at.to_owned()))
}

/// The two read back: a `text_at` that isn't of its `aligned_text` is passed over.
fn text_at(aligned: bool, at: Option<&str>) -> DimTextAt {
    match (aligned, at) {
        (true, Some("below")) => DimTextAt::Below,
        (true, _) => DimTextAt::Above,
        (false, Some("in_line")) => DimTextAt::InLine,
        (false, _) => DimTextAt::Horizontal,
    }
}

fn weight_of(mm: Option<f64>) -> Option<LineWeight> {
    mm.filter(|w| w.is_finite() && *w >= 0.0)
        .map(LineWeight::nearest_cad)
}

fn extension_length_of(mm: Option<f64>) -> Option<f64> {
    mm.filter(|v| (0.0..=drift_core::drafting::EXTENSION_MOST).contains(v))
}

pub(crate) fn override_record(r: AnnotationRef, s: &StyleOverride) -> StyleRecord {
    look_record(
        match r {
            AnnotationRef::Dimension(id) => id.to_string(),
            AnnotationRef::Annotation(id) => id.to_string(),
        },
        s,
    )
}

/// `s` as a record of `of` (empty: a record that sits inside what it styles).
pub(crate) fn look_record(of: String, s: &StyleOverride) -> StyleRecord {
    let (aligned_text, text_at) = s.text_at.map(text_fields).unzip();
    StyleRecord {
        of,
        named: s.named.map(|id| id.to_string()),
        text_height: s.text_height,
        arrow: s.arrow.map(|a| a.key().to_owned()),
        arrow_far: s.arrow_far.map(|a| a.key().to_owned()),
        arrow_size: s.arrow_size,
        extension_gap: s.extension_gap,
        extension_overshoot: s.extension_overshoot,
        aligned_text,
        text_at: text_at.flatten(),
        line_weight: s.line_weight.map(LineWeight::mm),
        extensions: s.extensions.map(|e| e.key().to_owned()),
        extension_length: s.extension_length,
        text_mask: s.text_mask,
        trailing_zeros: s.trailing_zeros,
        leading_zero: s.leading_zero,
        alt_units: s.alt_units.map(|u| match u {
            None => "none".to_owned(),
            Some(u) => LENGTH_FORMATS
                .iter()
                .find(|(f, _)| *f == u)
                .map_or_else(|| "none".to_owned(), |(_, n)| (*n).to_owned()),
        }),
        unit: s.unit.and_then(|u| {
            let known = LENGTH_FORMATS.iter().find(|(f, _)| *f == u);
            known.map(|(_, n)| (*n).to_owned())
        }),
        decimals: s.decimals.map(u32::from),
        round: s.round,
        angles: s.angles.map(|a| a.key().to_owned()),
        color: s
            .color
            .map(|c| c.map_or_else(|| "none".to_owned(), Rgb::hex)),
    }
}

pub(crate) fn parse_override(r: StyleRecord) -> Result<(AnnotationRef, StyleOverride), LoadError> {
    let of = if r.of.starts_with('c') {
        AnnotationRef::Dimension(drift_core::ConstraintId(parse_prefixed(&r.of, 'c')?))
    } else {
        AnnotationRef::Annotation(AnnotationId(parse_prefixed(&r.of, 'n')?))
    };
    let id = r.of.clone();
    Ok((of, parse_look(&id, r)?))
}

/// The settings in a style record, whoever's it is (`id` names it in an error).
pub(crate) fn parse_look(id: &str, r: StyleRecord) -> Result<StyleOverride, LoadError> {
    let bad = |field| LoadError::MissingField {
        id: id.to_owned(),
        field,
    };
    let size = |v: Option<f64>, field, min: f64| match v {
        Some(v) if !(v.is_finite() && v >= min) => Err(bad(field)),
        v => Ok(v),
    };
    Ok(StyleOverride {
        named: r
            .named
            .as_deref()
            .and_then(|n| parse_prefixed(n, 'h').ok())
            .map(StyleId),
        text_height: size(r.text_height, "text_height", f64::MIN_POSITIVE)?,
        arrow: match &r.arrow {
            Some(a) => Some(ArrowStyle::parse(a).ok_or_else(|| bad("arrow"))?),
            None => None,
        },
        arrow_far: match &r.arrow_far {
            Some(a) => Some(ArrowStyle::parse(a).ok_or_else(|| bad("arrow_far"))?),
            None => None,
        },
        arrow_size: size(r.arrow_size, "arrow_size", f64::MIN_POSITIVE)?,
        extension_gap: size(r.extension_gap, "extension_gap", 0.0)?,
        extension_overshoot: size(r.extension_overshoot, "extension_overshoot", 0.0)?,
        text_at: r
            .aligned_text
            .map(|aligned| text_at(aligned, r.text_at.as_deref())),
        line_weight: weight_of(r.line_weight),
        extensions: r.extensions.as_deref().and_then(ExtensionLines::parse),
        extension_length: extension_length_of(r.extension_length),
        text_mask: r.text_mask,
        trailing_zeros: r.trailing_zeros,
        leading_zero: r.leading_zero,
        alt_units: match r.alt_units.as_deref() {
            None => None,
            Some("none") => Some(None),
            Some(u) => Some(Some(
                LENGTH_FORMATS
                    .iter()
                    .find(|(_, n)| *n == u)
                    .map(|(f, _)| *f)
                    .ok_or_else(|| bad("alt_units"))?,
            )),
        },
        unit: r.unit.as_deref().and_then(|u| {
            let known = LENGTH_FORMATS.iter().find(|(_, n)| *n == u);
            known.map(|(f, _)| *f)
        }),
        decimals: r
            .decimals
            .map(|d| u8::try_from(d).unwrap_or(MOST_DECIMALS).min(MOST_DECIMALS)),
        round: r.round.filter(|v| v.is_finite() && *v > 0.0),
        angles: r.angles.as_deref().and_then(AngleFormat::parse),
        color: match r.color.as_deref() {
            None => None,
            Some("none") => Some(None),
            Some(c) => Some(Some(Rgb::parse(c).ok_or_else(|| bad("color"))?)),
        },
    })
}

/// One of the drawing's named styles (an addition, #805).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct NamedStyleRecord {
    id: String,
    name: String,
    /// What it sets over the drafting style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    look: Option<StyleRecord>,
    /// How a note's text is set: there for a style for notes, and only for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<NoteLookRecord>,
}

/// How a named style sets a note's text, spelled as a note's own is.
#[derive(Debug, Serialize, Deserialize)]
struct NoteLookRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frame: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    mask: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    italic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    #[serde(flatten)]
    more: NoteMore,
}

pub(crate) fn named_style_record((id, s): (&StyleId, &NamedStyle)) -> NamedStyleRecord {
    NamedStyleRecord {
        id: id.to_string(),
        name: s.name.clone(),
        look: (!s.look.is_empty()).then(|| look_record(String::new(), &s.look)),
        note: s.note.as_ref().map(|n| NoteLookRecord {
            align: (n.align != TextAlign::Left).then(|| n.align.name().to_owned()),
            frame: (n.frame != NoteFrame::None).then(|| n.frame.key().to_owned()),
            mask: n.mask,
            bold: n.bold,
            italic: n.italic,
            height: n.height,
            more: note_more(n, ""),
        }),
    }
}

pub(crate) fn parse_named_style(r: NamedStyleRecord) -> Result<(StyleId, NamedStyle), LoadError> {
    // (One so high that none could be handed out after it is refused.)
    let id = StyleId(parse_prefixed(&r.id, 'h')?);
    if id.0 >= u32::MAX / 2 {
        return Err(LoadError::BadId(r.id));
    }
    let look = match r.look {
        Some(look) => parse_look(&r.id, look)?,
        None => StyleOverride::default(),
    };
    let note = match r.note {
        Some(n) => {
            let style = NoteStyle {
                mask: n.mask,
                bold: n.bold,
                italic: n.italic,
                ..parse_note_style(
                    &r.id,
                    n.align.as_deref(),
                    None,
                    n.frame.as_deref(),
                    n.height,
                )?
            };
            Some(with_more(&r.id, style, n.more, "")?)
        }
        None => None,
    };
    let name = r.name;
    Ok((id, NamedStyle { name, look, note }))
}

/// The drafting style; written in full when it isn't the default.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct DraftRecord {
    standard: String,
    text_height: f64,
    arrow: String,
    arrow_size: f64,
    extension_gap: f64,
    extension_overshoot: f64,
    aligned_text: bool,
    trailing_zeros: bool,
    leading_zero: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alt_units: Option<String>,
    scale: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// How section and elevation marks are drawn: `ring` or `caption` (an addition at 50,
    /// fixture v50.1). Absent: the solid teardrop. A value this build doesn't know is read
    /// as absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<String>,
    /// How dimensions are drawn (54.8), spelled as a [`StyleRecord`]'s: each absent as it was
    /// before there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extensions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_mask: Option<bool>,
    /// What the drawing is drawn by, where that is no standard an older build knows (54.22):
    /// `architectural`. `standard` is then `iso`, which such a build reads it as; every size
    /// is written as it is, so the drawing looks the same there. A value this build doesn't
    /// know is read as absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    practice: Option<String>,
    /// Whether a driven dimension's value is in brackets (54.27), where that isn't as what it
    /// is drawn by has it: with them, but by architectural practice without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    brackets: Option<bool>,
}

pub(crate) fn draft_record(s: &DraftStyle) -> Option<DraftRecord> {
    let (aligned_text, text_at) = text_fields(s.text_at);
    // (Left out where it is as ISO has it, as a drawing from before was written. Whatever word is
    // left over beside that is not of it, and any other place is written over it.)
    let plain = s.standard == Standard::Iso && s.text_at == DimTextAt::Above;
    let text_at = text_at.filter(|_| !plain);
    (*s != DraftStyle::default()).then(|| DraftRecord {
        standard: match s.standard {
            // (As an older build reads it: see `practice`.)
            Standard::Iso | Standard::Architectural => "iso",
            Standard::Asme => "asme",
        }
        .into(),
        practice: (s.standard == Standard::Architectural).then(|| "architectural".into()),
        text_height: s.text_height,
        arrow: s.arrow.key().into(),
        arrow_size: s.arrow_size,
        extension_gap: s.extension_gap,
        extension_overshoot: s.extension_overshoot,
        aligned_text,
        trailing_zeros: s.trailing_zeros,
        leading_zero: s.leading_zero,
        alt_units: s.alt_units.and_then(|u| {
            LENGTH_FORMATS
                .iter()
                .find(|(f, _)| *f == u)
                .map(|(_, n)| (*n).to_owned())
        }),
        scale: s.scale,
        color: s.color.map(Rgb::hex),
        mark: (s.mark != MarkStyle::default()).then(|| s.mark.key().to_owned()),
        text_at,
        line_weight: (s.line_weight != LineWeight::DIMENSION).then(|| s.line_weight.mm()),
        extensions: (s.extensions != ExtensionLines::Both).then(|| s.extensions.key().to_owned()),
        extension_length: (s.extension_length > 0.0).then_some(s.extension_length),
        text_mask: (!s.text_mask).then_some(false),
        brackets: (s.brackets != DraftStyle::preset(s.standard).brackets).then_some(s.brackets),
    })
}

pub(crate) fn parse_draft(r: DraftRecord) -> Result<DraftStyle, LoadError> {
    let bad = |field| LoadError::MissingField {
        id: "drafting".into(),
        field,
    };
    let positive = |v: f64, field| {
        if v.is_finite() && v > 0.0 {
            Ok(v)
        } else {
            Err(bad(field))
        }
    };
    let non_negative = |v: f64, field| {
        if v.is_finite() && v >= 0.0 {
            Ok(v)
        } else {
            Err(bad(field))
        }
    };
    let standard = match (r.standard.as_str(), r.practice.as_deref()) {
        ("iso" | "asme", Some("architectural")) => Standard::Architectural,
        ("iso", _) => Standard::Iso,
        ("asme", _) => Standard::Asme,
        _ => return Err(bad("standard")),
    };
    Ok(DraftStyle {
        standard,
        brackets: (r.brackets).unwrap_or(DraftStyle::preset(standard).brackets),
        text_height: positive(r.text_height, "text_height")?,
        arrow: ArrowStyle::parse(&r.arrow).ok_or_else(|| bad("arrow"))?,
        // (A dimension's own setting: the drawing has none.)
        arrow_far: None,
        arrow_size: positive(r.arrow_size, "arrow_size")?,
        extension_gap: non_negative(r.extension_gap, "extension_gap")?,
        extension_overshoot: non_negative(r.extension_overshoot, "extension_overshoot")?,
        text_at: text_at(r.aligned_text, r.text_at.as_deref()),
        line_weight: weight_of(r.line_weight).unwrap_or(LineWeight::DIMENSION),
        extensions: r
            .extensions
            .as_deref()
            .and_then(ExtensionLines::parse)
            .unwrap_or_default(),
        extension_length: extension_length_of(r.extension_length).unwrap_or(0.0),
        text_mask: r.text_mask.unwrap_or(true),
        trailing_zeros: r.trailing_zeros,
        leading_zero: r.leading_zero,
        alt_units: match &r.alt_units {
            Some(u) => Some(
                LENGTH_FORMATS
                    .iter()
                    .find(|(_, n)| n == u)
                    .map(|(f, _)| *f)
                    .ok_or_else(|| bad("alt_units"))?,
            ),
            None => None,
        },
        // (Each item's own only.)
        unit: None,
        decimals: None,
        round: None,
        angles: AngleFormat::Decimal,
        scale: positive(r.scale, "scale")?,
        color: match &r.color {
            Some(c) => Some(Rgb::parse(c).ok_or_else(|| bad("color"))?),
            None => None,
        },
        mark: r
            .mark
            .as_deref()
            .and_then(MarkStyle::parse)
            .unwrap_or_default(),
    })
}

/// Add loaded fills and annotations to a document (after its entities and layers).
pub(crate) fn insert_all(
    doc: &mut Document,
    fills: Vec<FillRecord>,
    annotations: Vec<AnnotationRecord>,
) -> Result<(), LoadError> {
    for r in fills {
        let id_text = r.id.clone();
        let (id, mut fill) = parse_fill(r)?;
        if doc.fill(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        // A last shape's curves an older build deleted are let go (it shows the same).
        if let Some(last) = &mut fill.last
            && last.curves.iter().any(|e| !doc.contains(*e))
        {
            std::sync::Arc::make_mut(last)
                .curves
                .retain(|e| doc.contains(*e));
        }
        doc.insert_fill(id, fill).map_err(LoadError::Document)?;
    }
    for r in annotations {
        let (id, a) = parse_annotation(r)?;
        if doc.annotation(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_annotation(id, a)
            .map_err(|e: DocumentError| LoadError::Document(e))?;
    }
    Ok(())
}
