//! Annotations that belong to a sheet (#432): notes, leaders and dimensions placed in paper
//! millimetres on one sheet, shown only there. What they point at or measure is model
//! geometry, seen through one of the sheet's viewports, so it follows the geometry, the view
//! being moved on the paper and the view's scale; the text is a paper size.
//!
//! A sheet also holds linework of its own ([`SheetAnnotation::Line`]): lines, polylines,
//! rectangles, circles and arcs drawn on the paper, tied to nothing in the model; and filled
//! areas of the paper ([`SheetAnnotation::Region`]) , symbols ([`SheetAnnotation::Symbol`]) and tables
//! ([`SheetAnnotation::Table`]).
//!
//! They are kept in their [`Sheet`](crate::Sheet), not among the model's annotations and
//! constraints: a sheet dimension is never a constraint, so the solver never sees it.

use glam::DVec2;

use crate::IssueId;
use crate::document::EntityId;
use crate::drafting::{
    Anchor, DimNote, FillKind, FillStyle, Leader, LeaderEnd, NoteStyle, StyleOverride,
};
use crate::layers::{LineType, LineWeight, Rgb};
use crate::sheets::ViewId;
use crate::tables::PaperTable;
use crate::{BlockId, Constraint};

/// Stable identifier of a sheet annotation (`a3`), unique in the drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetAnnotationId(pub u32);

impl std::fmt::Display for SheetAnnotationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a{}", self.0)
    }
}

/// What a sheet annotation names a viewport by (`r5`): a sheet can hold the same view twice,
/// so the view's id isn't enough. A viewport gets one the first time something is tied to it
/// (see [`Document::tie_viewport`](crate::Document::tie_viewport)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortId(pub u32);

impl std::fmt::Display for PortId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// A sheet note's leader: a [`Leader`], and the viewport its tip is seen through.
///
/// Through a viewport (`port`), `leader.to` means what it means in the model: a sketch point,
/// a spot on a curve, or (`Anchor::Free`) a fixed model point. Without one, `Anchor::Free` is
/// a point on the paper (mm) and nothing else is valid. A bent leader's bend is paper mm from
/// its tip either way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetLeader {
    pub leader: Leader,
    pub port: Option<PortId>,
    /// The thing it points at, for the fields of the note's text to read from
    /// ([`tags`](crate::tags)); only through a viewport. On an opening with a free spot it
    /// points at the middle of the opening, wherever that is; on a block's copy or a fill
    /// the spot goes where that does.
    pub host: Option<crate::TagHost>,
    /// What a free spot on `host` goes by: on a block's copy, the spot in the block's own
    /// coordinates; on a fill, the fill's seed as it was. Worked out by the document.
    pub spot: Option<DVec2>,
}

impl SheetLeader {
    /// A leader to a point on the paper.
    pub fn on_paper(at: DVec2) -> Self {
        Self {
            leader: Leader::to(Anchor::Free(at)),
            port: None,
            host: None,
            spot: None,
        }
    }

    /// A leader to model geometry (or a model point) through a viewport.
    pub fn through(port: PortId, to: Anchor) -> Self {
        Self {
            leader: Leader::to(to),
            port: Some(port),
            host: None,
            spot: None,
        }
    }
}

/// One thing a sheet annotation is tied to in the model, for asking whether it still holds
/// (see [`SheetAnnotation::surviving`]).
#[derive(Clone, Copy, Debug)]
pub enum Tie<'a> {
    /// What a dimension measures: its geometry must be there and of the kind it measures.
    Measure(&'a Constraint),
    /// What a leader through a viewport points at: it must have a place in the model.
    Anchor(&'a Anchor),
    /// The block a symbol draws: the drawing must have it.
    Block(BlockId),
    /// The revision a cloud is for: the drawing must have it.
    Issue(IssueId),
}

/// The furthest from the paper's origin a sheet annotation's paper numbers may be (mm): far
/// more paper than any sheet, and small enough to draw exactly.
pub const PAPER_REACH: f64 = 100_000.0;

/// The shape of linework drawn on a sheet, in paper mm.
#[derive(Clone, Debug, PartialEq)]
pub enum PaperShape {
    /// Straight segments through `points`; `closed` joins the last back to the first (a
    /// rectangle is a closed one of four).
    Polyline {
        points: Vec<DVec2>,
        closed: bool,
    },
    Circle {
        center: DVec2,
        radius: f64,
    },
    /// The part of a circle from angle `from` anticlockwise to `to` (radians, y up).
    Arc {
        center: DVec2,
        radius: f64,
        from: f64,
        to: f64,
    },
}

impl PaperShape {
    /// A straight line from `a` to `b`.
    pub fn line(a: DVec2, b: DVec2) -> Self {
        PaperShape::Polyline {
            points: vec![a, b],
            closed: false,
        }
    }

    /// The rectangle with opposite corners `a` and `b`, its sides along the paper's.
    pub fn rectangle(a: DVec2, b: DVec2) -> Self {
        PaperShape::Polyline {
            points: vec![a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)],
            closed: true,
        }
    }

    /// Whether it is a rectangle: a closed polyline of four corners, each a right angle
    /// (so one with a corner dragged out of square no longer is).
    pub fn is_rectangle(&self) -> bool {
        let PaperShape::Polyline {
            points,
            closed: true,
        } = self
        else {
            return false;
        };
        let [a, b, c, d] = points[..] else {
            return false;
        };
        let (u, v) = (b - a, d - a);
        // (Opposite sides alike, and the two at a corner square to each other, to within
        // what a drag or a file's rounding leaves.)
        let slack = 1e-9 * (u.length() + v.length()).max(1.0);
        u.length() > 0.0
            && v.length() > 0.0
            && (a + c - b - d).length() <= slack
            && u.dot(v).abs() <= slack * u.length().max(v.length())
    }

    /// Whether it has two ends (so arrowheads have somewhere to go).
    pub fn is_open(&self) -> bool {
        match self {
            PaperShape::Polyline { closed, .. } => !closed,
            PaperShape::Circle { .. } => false,
            PaperShape::Arc { .. } => true,
        }
    }

    /// How far an arc turns, anticlockwise from `from` to `to`: in (0, 2π].
    pub fn arc_sweep(from: f64, to: f64) -> f64 {
        let s = (to - from).rem_euclid(std::f64::consts::TAU);
        if s == 0.0 { std::f64::consts::TAU } else { s }
    }

    /// Its two ends, first and last, when it is open.
    pub fn ends(&self) -> Option<[DVec2; 2]> {
        match self {
            PaperShape::Polyline {
                points,
                closed: false,
            } => Some([*points.first()?, *points.last()?]),
            PaperShape::Polyline { .. } | PaperShape::Circle { .. } => None,
            PaperShape::Arc {
                center,
                radius,
                from,
                to,
            } => Some([from, to].map(|a| *center + DVec2::from_angle(*a) * *radius)),
        }
    }

    /// The points it is held and edited by: a polyline's corners; a circle's centre and a
    /// point on it; an arc's centre, its two ends and its middle.
    pub fn grips(&self) -> Vec<DVec2> {
        match self {
            PaperShape::Polyline { points, .. } => points.clone(),
            PaperShape::Circle { center, radius } => {
                vec![*center, *center + DVec2::new(*radius, 0.0)]
            }
            PaperShape::Arc {
                center,
                radius,
                from,
                to,
            } => {
                let at = |a: f64| *center + DVec2::from_angle(a) * *radius;
                vec![
                    *center,
                    at(*from),
                    at(*to),
                    at(*from + Self::arc_sweep(*from, *to) / 2.0),
                ]
            }
        }
    }

    /// It with grip `grip` (as [`Self::grips`] numbers them) dragged to `to`: a corner goes
    /// there; a centre takes the whole shape along; a circle's point and an arc's middle set
    /// the radius; an arc's end turns to face `to`. `None` for a grip it doesn't have.
    pub fn with_grip(&self, grip: usize, to: DVec2) -> Option<PaperShape> {
        let mut s = self.clone();
        match &mut s {
            PaperShape::Polyline { points, .. } => *points.get_mut(grip)? = to,
            PaperShape::Circle { center, radius } => match grip {
                0 => *center = to,
                1 => *radius = center.distance(to),
                _ => return None,
            },
            PaperShape::Arc {
                center,
                radius,
                from,
                to: end,
            } => {
                let angle = |p: DVec2| (p - *center).to_angle();
                match grip {
                    0 => *center = to,
                    1 => *from = angle(to),
                    2 => *end = angle(to),
                    3 => *radius = center.distance(to),
                    _ => return None,
                }
            }
        }
        Some(s)
    }

    /// It as straight pieces: a polyline's own corners (a closed one's first repeated at the
    /// end), a circle or arc as chords no further than `tolerance` mm from the true curve.
    pub fn outline(&self, tolerance: f64) -> Vec<DVec2> {
        let round = |center: DVec2, radius: f64, from: f64, sweep: f64| {
            let tol = tolerance.clamp(1e-6, radius.max(1e-6));
            let step = 2.0 * (1.0 - tol / radius.max(tol)).clamp(-1.0, 1.0).acos();
            let n = if step > 1e-9 {
                (sweep / step).ceil().clamp(8.0, 720.0) as usize
            } else {
                720
            };
            (0..=n)
                .map(|i| center + DVec2::from_angle(from + sweep * i as f64 / n as f64) * radius)
                .collect::<Vec<_>>()
        };
        match self {
            PaperShape::Polyline { points, closed } => {
                let mut v = points.clone();
                if *closed && let Some(first) = points.first() {
                    v.push(*first);
                }
                v
            }
            PaperShape::Circle { center, radius } => {
                round(*center, *radius, 0.0, std::f64::consts::TAU)
            }
            PaperShape::Arc {
                center,
                radius,
                from,
                to,
            } => round(*center, *radius, *from, Self::arc_sweep(*from, *to)),
        }
    }

    /// It moved by `d` paper mm.
    pub fn moved(&self, d: DVec2) -> PaperShape {
        let mut s = self.clone();
        match &mut s {
            PaperShape::Polyline { points, .. } => points.iter_mut().for_each(|p| *p += d),
            PaperShape::Circle { center, .. } | PaperShape::Arc { center, .. } => *center += d,
        }
        s
    }

    /// Whether its numbers are finite, within [`PAPER_REACH`], and make a shape: a polyline
    /// of two points or more (three to close) that aren't all one place, a radius above zero.
    pub fn is_valid(&self) -> bool {
        let paper = |p: DVec2| p.is_finite() && p.abs().max_element() <= PAPER_REACH;
        let radius_ok = |r: f64| r.is_finite() && r > 0.0 && r <= PAPER_REACH;
        match self {
            PaperShape::Polyline { points, closed } => {
                points.len() >= if *closed { 3 } else { 2 }
                    && points.len() <= MAX_PAPER_POINTS
                    && points.iter().all(|p| paper(*p))
                    && points
                        .split_first()
                        .is_some_and(|(first, rest)| rest.iter().any(|p| p != first))
            }
            PaperShape::Circle { center, radius } => paper(*center) && radius_ok(*radius),
            PaperShape::Arc {
                center,
                radius,
                from,
                to,
            } => {
                paper(*center)
                    && radius_ok(*radius)
                    && [from, to]
                        .into_iter()
                        .all(|a| a.is_finite() && a.abs() <= 1000.0)
            }
        }
    }
}

impl PaperShape {
    /// Whether it shuts in an area to fill: a circle, or a closed polyline whose corners
    /// aren't all on one line.
    pub fn has_area(&self) -> bool {
        match self {
            PaperShape::Circle { .. } => true,
            PaperShape::Polyline {
                points,
                closed: true,
            } => {
                let Some(first) = points.first() else {
                    return false;
                };
                let far = points
                    .iter()
                    .map(|p| *p - *first)
                    .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                    .unwrap_or_default();
                let along = far.normalize_or_zero();
                points
                    .iter()
                    .any(|p| along.perp_dot(*p - *first).abs() > 1e-9 * far.length().max(1.0))
            }
            PaperShape::Polyline { .. } | PaperShape::Arc { .. } => false,
        }
    }
}

/// The most corners one polyline on a sheet may have.
pub const MAX_PAPER_POINTS: usize = 10_000;

/// How linework on a sheet is drawn: its weight, its dashes, and its colour (`None`: the
/// ink's own, black on white paper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaperPen {
    pub weight: LineWeight,
    pub line_type: LineType,
    pub color: Option<Rgb>,
}

impl Default for PaperPen {
    fn default() -> Self {
        Self {
            weight: LineWeight(25),
            line_type: LineType::Continuous,
            color: None,
        }
    }
}

/// A view that a sheet note reads, wherever it is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewRef {
    pub view: ViewId,
    /// The placement of it that is read. `None`: the first.
    pub port: Option<PortId>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SheetAnnotation {
    /// Text at `at` (its middle, paper mm), from any number of leaders. The text stays where
    /// it was put when its leaders' tips move; moving a view on the sheet takes along a note
    /// whose leaders all point through it.
    Note {
        text: String,
        at: DVec2,
        leaders: Vec<SheetLeader>,
        style: NoteStyle,
        /// Its own settings over the drawing's drafting style.
        look: StyleOverride,
        /// The view its `{view}` fields read. `None`: the one its first leader points into.
        reads: Option<ViewRef>,
        /// The drawing's keynote its `{keynote}` fields read.
        keynote: Option<crate::KeynoteId>,
    },
    /// A reference dimension of model geometry, seen through viewport `port`. `measure` is a
    /// dimension [`Constraint`] used only to say what is measured (its value is never read:
    /// the label shows the geometry's current measurement); it is not among the drawing's
    /// constraints. `label` is the label's offset from the dimension's anchor in paper mm
    /// (`None`: where a new dimension's goes). `spot`: a linear one's label dragged off its
    /// line (#780), as a model dimension's (see [`crate::LabelSpot`]).
    Dimension {
        port: PortId,
        measure: Constraint,
        label: Option<DVec2>,
        spot: Option<crate::LabelSpot>,
        note: DimNote,
        look: StyleOverride,
    },
    /// Linework drawn on the paper itself: tied to nothing in the model, so it stays where
    /// it is put whatever the views do. `ends` are the heads at its first and last end (an
    /// open shape's only: a closed polyline and a circle have none).
    Line {
        shape: PaperShape,
        pen: PaperPen,
        ends: [LeaderEnd; 2],
    },
    /// A filled area of the paper: a colour, a hatch, or paper that hides what is under it
    /// (a white-out). Like linework it is tied to nothing in the model. Its shape shuts in
    /// an area ([`PaperShape::has_area`]); a hatch is at its size on paper. `outline`: the
    /// pen its edge is drawn in, if it is.
    Region {
        shape: PaperShape,
        fill: FillStyle,
        outline: Option<PaperPen>,
    },
    /// A symbol on the paper at `at`, turned by `angle` degrees anticlockwise: a north
    /// arrow by its middle, a scale bar by its nought, a break line by its start, a block by
    /// its base point. Only a scale bar is tied to a view, whose scale it reads.
    Symbol {
        what: PaperSymbol,
        at: DVec2,
        angle: f64,
    },
    /// A table: typed, or filled from the drawing. Tied to nothing.
    Table(PaperTable),
    /// A revision cloud, and its tag.
    Cloud(RevisionCloud),
}

/// A cloud round what a revision changed, with a tag naming the revision.
#[derive(Clone, Debug, PartialEq)]
pub struct RevisionCloud {
    /// Its corners, in order round it: model points seen through viewport `port`, so it stays
    /// on what changed wherever the view goes and at whatever scale; without one, paper mm.
    pub ring: Vec<DVec2>,
    pub port: Option<PortId>,
    /// The drawing's revision it is for ([`Document::issues`](crate::Document::issues)).
    pub issue: Option<IssueId>,
    /// The middle of its tag, in paper mm from its first corner as that lies on the paper
    /// (`None`: it has none).
    pub tag: Option<DVec2>,
    /// How long each scallop's chord is on the paper (mm), about.
    pub arc: f64,
}

/// The most corners a revision cloud has.
pub const MAX_CLOUD_POINTS: usize = 1_000;
/// How long a cloud's scallops can be (paper mm), and how long a new one's are.
pub const CLOUD_ARCS: std::ops::RangeInclusive<f64> = 1.0..=100.0;
pub const NEW_CLOUD_ARC: f64 = 8.0;

impl RevisionCloud {
    /// What is wrong with it, as the field a file has it in: `None` for one that can be kept.
    pub fn fault(&self) -> Option<&'static str> {
        let paper = |p: &DVec2| p.is_finite() && p.abs().max_element() <= PAPER_REACH;
        let there = |p: &DVec2| {
            if self.port.is_some() {
                p.is_finite()
            } else {
                paper(p)
            }
        };
        let one_place = self.ring.iter().all(|p| Some(p) == self.ring.first());
        if !(3..=MAX_CLOUD_POINTS).contains(&self.ring.len())
            || one_place
            || !self.ring.iter().all(there)
        {
            Some("points")
        } else if !self.tag.iter().all(paper) {
            Some("tag")
        } else if !CLOUD_ARCS.contains(&self.arc) {
            Some("arc")
        } else {
            None
        }
    }
}

/// A symbol a sheet can have on its paper. Sizes and lengths are paper mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaperSymbol {
    NorthArrow {
        size: f64,
    },
    /// A graphic scale for the view of viewport `port`, no longer than `length`: its
    /// divisions are round lengths of the model, worked out from that view's scale.
    ScaleBar {
        port: PortId,
        length: f64,
    },
    BreakLine {
        length: f64,
    },
    /// A block of the drawing, `scale` paper mm to a mm of it: the size it is on the paper
    /// whatever the views' scales are.
    Block {
        block: BlockId,
        scale: f64,
    },
}

impl SheetAnnotation {
    /// Whether it is a note that says nothing but what it reads from its host, and none of
    /// its leaders has one.
    pub fn is_spent_tag(&self) -> bool {
        matches!(self, SheetAnnotation::Note { text, leaders, .. }
            if leaders.iter().all(|l| l.host.is_none()) && crate::tags::only_tag(text))
    }

    /// The keynote it writes, if it is a note that names one and has a field for it.
    pub fn writes_keynote(&self) -> Option<crate::KeynoteId> {
        match self {
            SheetAnnotation::Note { text, keynote, .. } => {
                keynote.filter(|_| crate::keynotes::in_text(text))
            }
            _ => None,
        }
    }

    /// What its leaders point at, as things.
    pub fn hosts(&self) -> impl Iterator<Item = crate::TagHost> {
        let leaders = match self {
            SheetAnnotation::Note { leaders, .. } => leaders.as_slice(),
            _ => &[],
        };
        leaders.iter().filter_map(|l| l.host)
    }

    /// The block it draws, if it is a symbol made of one.
    pub fn block(&self) -> Option<BlockId> {
        match self {
            SheetAnnotation::Symbol {
                what: PaperSymbol::Block { block, .. },
                ..
            } => Some(*block),
            _ => None,
        }
    }

    /// The shape of what is drawn on the paper itself: linework's, or a region's.
    pub fn paper_shape(&self) -> Option<&PaperShape> {
        match self {
            SheetAnnotation::Line { shape, .. } | SheetAnnotation::Region { shape, .. } => {
                Some(shape)
            }
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
        }
    }

    /// Give linework or a region another shape (nothing happens to anything else).
    /// Put it where `was` is, in the size and shape `was` has: what a locked one keeps while
    /// its text, its looks and its rows are changed. Returns whether that changed it.
    pub fn stay_where(&mut self, was: &SheetAnnotation) -> bool {
        let given = self.clone();
        match (&mut *self, was) {
            (
                SheetAnnotation::Note {
                    at, leaders, style, ..
                },
                SheetAnnotation::Note {
                    at: was_at,
                    leaders: had,
                    style: was_style,
                    ..
                },
            ) => {
                (*at, style.angle) = (*was_at, was_style.angle);
                if leaders.len() == had.len() {
                    for (l, was) in leaders.iter_mut().zip(had) {
                        (l.port, l.leader.to) = (was.port, was.leader.to);
                        (l.host, l.spot) = (was.host, was.spot);
                    }
                } else {
                    leaders.clone_from(had);
                }
            }
            (
                SheetAnnotation::Dimension {
                    port, label, spot, ..
                },
                SheetAnnotation::Dimension {
                    port: was_port,
                    label: was_label,
                    spot: was_spot,
                    ..
                },
            ) => {
                (*port, *label) = (*was_port, *was_label);
                *spot = match (*spot, *was_spot) {
                    (Some(now), Some(was)) => Some(crate::LabelSpot { at: was.at, ..now }),
                    (_, was) => was,
                };
            }
            (SheetAnnotation::Line { shape, .. }, SheetAnnotation::Line { shape: had, .. })
            | (SheetAnnotation::Region { shape, .. }, SheetAnnotation::Region { shape: had, .. }) => {
                shape.clone_from(had)
            }
            // (What it is of is all there is to a symbol: only another block is a change.)
            (
                SheetAnnotation::Symbol { what, at, angle },
                SheetAnnotation::Symbol {
                    what: had,
                    at: was_at,
                    angle: was_angle,
                },
            ) => {
                (*at, *angle) = (*was_at, *was_angle);
                match (what, *had) {
                    (PaperSymbol::Block { scale, .. }, PaperSymbol::Block { scale: had, .. }) => {
                        *scale = had;
                    }
                    (what, had) => *what = had,
                }
            }
            (SheetAnnotation::Table(t), SheetAnnotation::Table(had)) => {
                t.at = had.at;
                // (Put in another order, each column takes its own width along.)
                let widths = |t: &crate::PaperTable| {
                    let mut w: Vec<f64> = t.columns.iter().map(|c| c.width).collect();
                    w.sort_by(f64::total_cmp);
                    w
                };
                if t.columns.len() == had.columns.len() && widths(t) != widths(had) {
                    for (c, was) in t.columns.iter_mut().zip(&had.columns) {
                        c.width = was.width;
                    }
                }
            }
            (SheetAnnotation::Cloud(c), SheetAnnotation::Cloud(had)) => {
                c.ring.clone_from(&had.ring);
                c.port = had.port;
                c.tag = c.tag.map(|t| had.tag.unwrap_or(t));
            }
            _ => {}
        }
        *self != given
    }

    pub fn set_paper_shape(&mut self, to: PaperShape) {
        match self {
            SheetAnnotation::Line { shape, .. } | SheetAnnotation::Region { shape, .. } => {
                *shape = to;
            }
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => {}
        }
    }

    /// Where its kind is drawn while a sheet's things have no order of their own: regions
    /// (0) under tables (1) under linework and symbols (2) under everything else (3).
    pub fn tier(&self) -> u8 {
        match self {
            SheetAnnotation::Region { .. } => 0,
            SheetAnnotation::Table(_) => 1,
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Cloud(_) => 2,
            SheetAnnotation::Note { .. } | SheetAnnotation::Dimension { .. } => 3,
        }
    }

    /// Linework without heads.
    pub fn line(shape: PaperShape, pen: PaperPen) -> Self {
        SheetAnnotation::Line {
            shape,
            pen,
            ends: [LeaderEnd::None; 2],
        }
    }

    /// A note without leaders.
    pub fn note(text: impl Into<String>, at: DVec2) -> Self {
        SheetAnnotation::Note {
            reads: None,
            keynote: None,
            text: text.into(),
            at,
            leaders: Vec::new(),
            style: NoteStyle::default(),
            look: StyleOverride::default(),
        }
    }

    /// A dimension of `measure` through `port`, its label `label` paper mm from its anchor.
    pub fn dimension(port: PortId, measure: Constraint, label: Option<DVec2>) -> Self {
        SheetAnnotation::Dimension {
            port,
            measure,
            label,
            spot: None,
            note: DimNote::default(),
            look: StyleOverride::default(),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            SheetAnnotation::Note { leaders, .. } if leaders.is_empty() => "Sheet note",
            SheetAnnotation::Note { .. } => "Sheet leader note",
            SheetAnnotation::Dimension { .. } => "Sheet dimension",
            SheetAnnotation::Line { shape, .. } => match shape {
                PaperShape::Polyline { points, closed } => match (&points[..], closed) {
                    ([_, _], false) => "Sheet line",
                    _ if shape.is_rectangle() => "Sheet rectangle",
                    _ => "Sheet polyline",
                },
                PaperShape::Circle { .. } => "Sheet circle",
                PaperShape::Arc { .. } => "Sheet arc",
            },
            SheetAnnotation::Region { fill, .. } => match fill.kind {
                FillKind::Hatch(_) => "Sheet hatch",
                FillKind::Solid | FillKind::Paper => "Sheet fill",
            },
            SheetAnnotation::Symbol { what, .. } => match what {
                PaperSymbol::NorthArrow { .. } => "North arrow",
                PaperSymbol::ScaleBar { .. } => "Scale bar",
                PaperSymbol::BreakLine { .. } => "Break line",
                PaperSymbol::Block { .. } => "Sheet block",
            },
            SheetAnnotation::Table(_) => "Sheet table",
            SheetAnnotation::Cloud(_) => "Revision cloud",
        }
    }

    /// The viewports it is tied to.
    pub fn ports(&self) -> Vec<PortId> {
        match self {
            SheetAnnotation::Cloud(c) => c.port.into_iter().collect(),
            SheetAnnotation::Note { leaders, .. } => {
                leaders.iter().filter_map(|l| l.port).collect()
            }
            SheetAnnotation::Dimension { port, .. }
            | SheetAnnotation::Symbol {
                what: PaperSymbol::ScaleBar { port, .. },
                ..
            } => vec![*port],
            SheetAnnotation::Symbol { .. } | SheetAnnotation::Table(_) => Vec::new(),
            SheetAnnotation::Line { .. } | SheetAnnotation::Region { .. } => Vec::new(),
        }
    }

    /// The sketch entities it is tied to.
    pub fn entities(&self) -> Vec<EntityId> {
        match self {
            SheetAnnotation::Note { leaders, .. } => leaders
                .iter()
                .filter(|l| l.port.is_some())
                .filter_map(|l| l.leader.to.entity())
                .collect(),
            SheetAnnotation::Dimension { measure, .. } => measure.entities().collect(),
            SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => Vec::new(),
            SheetAnnotation::Line { .. } | SheetAnnotation::Region { .. } => Vec::new(),
        }
    }

    /// Its own settings over the drafting style (linework has none: its pen is its own).
    pub fn look(&self) -> StyleOverride {
        match self {
            SheetAnnotation::Note { look, .. } | SheetAnnotation::Dimension { look, .. } => *look,
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => StyleOverride::default(),
        }
    }

    pub fn set_look(&mut self, to: StyleOverride) {
        match self {
            SheetAnnotation::Note { look, .. } | SheetAnnotation::Dimension { look, .. } => {
                *look = to;
            }
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => {}
        }
    }

    /// Run `change` on its settings over the drafting style and, of a note, on how its text
    /// is set.
    pub fn restyle(&mut self, change: &dyn Fn(&mut StyleOverride, Option<&mut NoteStyle>)) {
        match self {
            SheetAnnotation::Note { style, look, .. } => change(look, Some(style)),
            SheetAnnotation::Dimension { look, .. } => change(look, None),
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => {}
        }
    }

    /// Whether it is well formed apart from what it refers to: a dimension measures with a
    /// dimension, a leader without a viewport points at the paper, its numbers are finite, and
    /// its places on the paper are within [`PAPER_REACH`] (a model point may be anywhere).
    pub fn is_valid(&self) -> bool {
        let paper = |p: DVec2| p.is_finite() && p.abs().max_element() <= PAPER_REACH;
        let look_ok = |look: &StyleOverride| {
            [
                look.text_height,
                look.arrow_size,
                look.extension_gap,
                look.extension_overshoot,
                look.extension_length,
                look.round,
            ]
            .into_iter()
            .flatten()
            .all(|v| v.is_finite() && v >= 0.0)
        };
        match self {
            SheetAnnotation::Note {
                at,
                leaders,
                style,
                look,
                ..
            } => {
                paper(*at)
                    && look_ok(look)
                    && style.is_valid()
                    && leaders.iter().all(|l| {
                        let to_ok = match l.leader.to {
                            Anchor::Free(p) if l.port.is_none() => paper(p),
                            Anchor::Free(p) => p.is_finite(),
                            Anchor::Point(_) => l.port.is_some(),
                            Anchor::Curve { t, .. } => l.port.is_some() && t.is_finite(),
                        };
                        let shape_ok = match l.leader.shape {
                            crate::LeaderShape::Straight => true,
                            crate::LeaderShape::Bent(b) => paper(b),
                            crate::LeaderShape::Curved(k) => k.is_finite(),
                        };
                        let size_ok = l.leader.size_is_valid();
                        to_ok
                            && shape_ok
                            && size_ok
                            && l.leader.shoulder_len.is_finite()
                            && l.leader.shoulder_len >= 0.0
                    })
            }
            SheetAnnotation::Dimension {
                measure,
                label,
                spot,
                look,
                ..
            } => {
                measure.is_dimension()
                    && label.is_none_or(paper)
                    && spot.is_none_or(|s| s.at.is_finite())
                    && look_ok(look)
            }
            // (A line with no stroke would be there and never seen: not a line type here.)
            SheetAnnotation::Line { shape, pen, .. } => {
                shape.is_valid() && pen.line_type != LineType::None
            }
            SheetAnnotation::Region {
                shape,
                fill,
                outline,
            } => {
                shape.is_valid()
                    && shape.has_area()
                    && outline.is_none_or(|pen| pen.line_type != LineType::None)
                    && (0.0..=1.0).contains(&fill.opacity)
                    && match &fill.kind {
                        FillKind::Solid | FillKind::Paper => true,
                        // (A move takes the pattern's origin along with the shape.)
                        FillKind::Hatch(h) => {
                            h.scale.is_finite()
                                && h.scale > 0.0
                                && h.angle.is_finite()
                                && h.origin.is_finite()
                                && h.origin.abs().max_element() <= 2.0 * PAPER_REACH
                        }
                    }
            }
            SheetAnnotation::Table(t) => t.is_valid(),
            SheetAnnotation::Cloud(c) => c.fault().is_none(),
            SheetAnnotation::Symbol { what, at, angle } => {
                let long = |mm: f64| mm.is_finite() && mm > 0.0 && mm <= PAPER_REACH;
                paper(*at)
                    && angle.is_finite()
                    && match *what {
                        PaperSymbol::NorthArrow { size } => long(size),
                        PaperSymbol::ScaleBar { length, .. }
                        | PaperSymbol::BreakLine { length } => long(length),
                        PaperSymbol::Block { scale, .. } => (1e-6..=1e6).contains(&scale),
                    }
            }
        }
    }

    /// Whether everything it is tied to holds (`port` says which viewports are there, `tie`
    /// which ties to the model still hold): nothing for [`Self::surviving`] to take away.
    pub fn holds(&self, port: &dyn Fn(PortId) -> bool, tie: &dyn Fn(Tie) -> bool) -> bool {
        match self {
            SheetAnnotation::Dimension {
                port: p, measure, ..
            } => port(*p) && tie(Tie::Measure(measure)),
            SheetAnnotation::Note { leaders, .. } => leaders.iter().all(|l| match l.port {
                Some(p) => port(p) && tie(Tie::Anchor(&l.leader.to)),
                None => true,
            }),
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Table(_) => true,
            SheetAnnotation::Cloud(c) => {
                c.port.is_none_or(port) && c.issue.is_none_or(|i| tie(Tie::Issue(i)))
            }
            SheetAnnotation::Symbol { what, .. } => match what {
                PaperSymbol::ScaleBar { port: p, .. } => port(*p),
                PaperSymbol::Block { block, .. } => tie(Tie::Block(*block)),
                PaperSymbol::NorthArrow { .. } | PaperSymbol::BreakLine { .. } => true,
            },
        }
    }

    /// What is left of it when some of what it is tied to has gone, or no longer fits (`port`
    /// and `tie` say what still holds): a dimension goes with its viewport, with any of its
    /// geometry, or when its geometry is no longer of the kind it measures (`None`), as a
    /// model dimension does; a note keeps its text where it is and loses only the leaders
    /// whose viewport or geometry went, as a model note does; a scale bar goes with its
    /// viewport, and a symbol made of a block with the block; a revision cloud goes with its
    /// viewport, and stays without its revision.
    pub fn surviving(
        &self,
        port: &dyn Fn(PortId) -> bool,
        tie: &dyn Fn(Tie) -> bool,
    ) -> Option<SheetAnnotation> {
        match self {
            SheetAnnotation::Dimension {
                port: p, measure, ..
            } => (port(*p) && tie(Tie::Measure(measure))).then(|| self.clone()),
            SheetAnnotation::Note {
                text,
                at,
                leaders,
                style,
                look,
                reads,
                keynote,
            } => {
                let leaders = leaders
                    .iter()
                    .filter(|l| match l.port {
                        Some(p) => port(p) && tie(Tie::Anchor(&l.leader.to)),
                        None => true,
                    })
                    .copied()
                    .collect();
                Some(SheetAnnotation::Note {
                    reads: *reads,
                    keynote: *keynote,
                    text: text.clone(),
                    at: *at,
                    leaders,
                    style: style.clone(),
                    look: *look,
                })
            }
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Table(_) => Some(self.clone()),
            SheetAnnotation::Cloud(c) => c.port.is_none_or(port).then(|| {
                let mut c = c.clone();
                c.issue = c.issue.filter(|i| tie(Tie::Issue(*i)));
                SheetAnnotation::Cloud(c)
            }),
            SheetAnnotation::Symbol { .. } => self.holds(port, tie).then(|| self.clone()),
        }
    }

    /// Point what was tied to entity `from` at `into` (two points merged).
    pub(crate) fn replace_entity(&mut self, from: EntityId, into: EntityId) {
        let swap = |e: EntityId| if e == from { into } else { e };
        match self {
            SheetAnnotation::Note { leaders, .. } => {
                for l in leaders.iter_mut().filter(|l| l.port.is_some()) {
                    match &mut l.leader.to {
                        Anchor::Point(e) | Anchor::Curve { curve: e, .. } => *e = swap(*e),
                        Anchor::Free(_) => {}
                    }
                }
            }
            SheetAnnotation::Dimension { measure, .. } => *measure = measure.map_entities(swap),
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, Document, History, Sheet, SheetId, View, ViewId, Viewport};

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A 100 × 50 rectangle with a circle in it, a view of it at 1:10 placed at (200, 150)
    /// on a sheet, and a second, empty sheet.
    struct Fixture {
        doc: Document,
        history: History,
        lines: Vec<EntityId>,
        points: Vec<EntityId>,
        circle: EntityId,
        view: ViewId,
        sheet: SheetId,
        other: SheetId,
        port: PortId,
    }

    fn fixture() -> Fixture {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let points: Vec<EntityId> = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]
            .into_iter()
            .map(|(x, y)| doc.add_point(V(x, y)))
            .collect();
        let lines: Vec<EntityId> = (0..4)
            .map(|i| doc.add_line(points[i], points[(i + 1) % 4]).unwrap())
            .collect();
        let c = doc.add_point(V(50.0, 25.0));
        let circle = doc.add_circle(c, 10.0).unwrap();
        let view = doc.add_view(View::new(
            "Plan",
            Bounds {
                min: V(-50.0, -50.0),
                max: V(150.0, 100.0),
            },
            10.0,
        ));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let other = doc.add_sheet(Sheet::new("A-102"));
        let port = doc.tie_viewport(sheet, 0).unwrap();
        history.push(doc.commit("Set up"));
        Fixture {
            doc,
            history,
            lines,
            points,
            circle,
            view,
            sheet,
            other,
            port,
        }
    }

    impl Fixture {
        fn step<R>(&mut self, f: impl FnOnce(&mut Document) -> R) -> R {
            self.doc.begin();
            let r = f(&mut self.doc);
            self.history.push(self.doc.commit("Step"));
            r
        }

        fn width(&mut self) -> SheetAnnotationId {
            let (sheet, port, a, b) = (self.sheet, self.port, self.points[0], self.points[1]);
            self.step(|doc| {
                doc.add_sheet_annotation(
                    sheet,
                    SheetAnnotation::dimension(
                        port,
                        Constraint::Distance { a, b, value: 0.0 },
                        Some(V(0.0, -8.0)),
                    ),
                )
                .unwrap()
            })
        }

        /// A note at (300, 200) with a leader to the bottom edge's middle through the view
        /// and one to the paper point (310, 180).
        fn note(&mut self) -> SheetAnnotationId {
            let (sheet, port, line) = (self.sheet, self.port, self.lines[0]);
            self.step(|doc| {
                doc.add_sheet_annotation(
                    sheet,
                    SheetAnnotation::Note {
                        reads: None,
                        keynote: None,
                        text: "Edge".into(),
                        at: V(300.0, 200.0),
                        leaders: vec![
                            SheetLeader::through(
                                port,
                                Anchor::Curve {
                                    curve: line,
                                    t: 0.5,
                                },
                            ),
                            SheetLeader::on_paper(V(310.0, 180.0)),
                        ],
                        style: NoteStyle::default(),
                        look: StyleOverride::default(),
                    },
                )
                .unwrap()
            })
        }

        fn get(&self, id: SheetAnnotationId) -> Option<&SheetAnnotation> {
            self.doc.sheet_annotation(self.sheet, id)
        }

        fn leaders(&self, id: SheetAnnotationId) -> Vec<SheetLeader> {
            match self.get(id) {
                Some(SheetAnnotation::Note { leaders, .. }) => leaders.clone(),
                other => panic!("not a note: {other:?}"),
            }
        }

        fn text_at(&self, id: SheetAnnotationId) -> DVec2 {
            match self.get(id) {
                Some(SheetAnnotation::Note { at, .. }) => *at,
                other => panic!("not a note: {other:?}"),
            }
        }

        fn tip(&self, id: SheetAnnotationId, k: usize) -> Option<DVec2> {
            let sheet = self.doc.sheet(self.sheet).unwrap();
            self.doc.sheet_leader_tip(sheet, &self.leaders(id)[k])
        }
    }

    #[test]
    fn a_sheet_annotation_belongs_to_its_sheet_alone() {
        let mut f = fixture();
        let dim = f.width();
        let note = f.note();
        // On its sheet; not on the other, not in the model, and not a constraint (so the
        // solver, which reads constraints, never sees a sheet dimension).
        assert!(f.get(dim).is_some() && f.get(note).is_some());
        assert!(f.doc.sheet(f.other).unwrap().annotations.is_empty());
        assert!(f.doc.sheet_annotation(f.other, dim).is_none());
        assert_eq!(f.doc.annotations().count(), 0);
        assert_eq!(f.doc.constraints().count(), 0);
        assert_eq!(f.doc.measurements().count(), 0);
        // The dimension's unused value is kept as 1, whatever it was made with.
        assert!(matches!(
            f.get(dim),
            Some(SheetAnnotation::Dimension { measure, .. }) if measure.value() == Some(1.0)
        ));
        // One undo step each.
        assert!(f.history.undo(&mut f.doc));
        assert!(f.get(note).is_none() && f.get(dim).is_some());
        assert!(f.history.undo(&mut f.doc));
        assert!(f.get(dim).is_none());
        assert!(f.history.redo(&mut f.doc) && f.history.redo(&mut f.doc));
        assert!(f.get(dim).is_some() && f.get(note).is_some());
    }

    #[test]
    fn a_tied_tip_follows_the_geometry_the_view_and_its_scale_and_the_text_stays() {
        let mut f = fixture();
        let note = f.note();
        // The bottom edge's middle (50, 0) through a 1:10 view centred on (50, 25) at
        // (200, 150): 2.5 mm below the view's middle.
        assert_eq!(f.tip(note, 0), Some(V(200.0, 147.5)));
        assert_eq!(f.tip(note, 1), Some(V(310.0, 180.0)));
        // The geometry moves: the tip follows.
        let p = f.points[1];
        f.step(|doc| doc.set_point(p, V(200.0, 0.0)).unwrap());
        assert_eq!(f.tip(note, 0), Some(V(205.0, 147.5)));
        // The view moves on the sheet: the tip follows.
        let (sheet, view) = (f.sheet, f.view);
        f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            s.viewports[0].at = V(100.0, 100.0);
            doc.set_sheet(sheet, s);
        });
        assert_eq!(f.tip(note, 0), Some(V(105.0, 97.5)));
        // Its scale changes: the tip follows.
        f.step(|doc| {
            let mut v = doc.view(view).unwrap().clone();
            v.scale = 20.0;
            doc.set_view(view, v);
        });
        assert_eq!(f.tip(note, 0), Some(V(102.5, 98.75)));
        // Its crop is panned: the tip follows.
        f.step(|doc| {
            let mut v = doc.view(view).unwrap().clone();
            v.center = V(0.0, 0.0);
            doc.set_view(view, v);
        });
        assert_eq!(f.tip(note, 0), Some(V(105.0, 100.0)));
        // The text and the paper tip stayed where they were put through all of it.
        assert_eq!(f.text_at(note), V(300.0, 200.0));
        assert_eq!(f.tip(note, 1), Some(V(310.0, 180.0)));
    }

    #[test]
    fn deleting_the_geometry_takes_the_dimension_and_the_leader_and_undo_brings_them_back() {
        let mut f = fixture();
        let dim = f.width();
        let note = f.note();
        let before = f.doc.clone();
        // The bottom edge and its ends go.
        let line = f.lines[0];
        f.step(|doc| doc.delete([line]));
        assert!(f.get(dim).is_some(), "its points are still there");
        let point = f.points[0];
        f.step(|doc| doc.delete([point]));
        assert!(
            f.get(dim).is_none(),
            "a dimension goes with what it measures"
        );
        // The note keeps its text where it was and its paper leader; the tied one is gone.
        assert_eq!(f.text_at(note), V(300.0, 200.0));
        assert_eq!(f.leaders(note), [SheetLeader::on_paper(V(310.0, 180.0))]);
        // Nothing left on the sheet names anything that is gone.
        let sheet = f.doc.sheet(f.sheet).unwrap();
        for a in sheet.annotations.values() {
            assert!(a.entities().iter().all(|e| f.doc.get(*e).is_some()));
        }
        // One undo per delete: both back as they were.
        assert!(f.history.undo(&mut f.doc) && f.history.undo(&mut f.doc));
        assert_eq!(f.doc, before);
        assert!(f.history.redo(&mut f.doc) && f.history.redo(&mut f.doc));
        assert!(f.get(dim).is_none());
        assert_eq!(f.leaders(note).len(), 1);
    }

    #[test]
    fn deleted_and_remade_geometry_is_new_geometry() {
        let mut f = fixture();
        let dim = f.width();
        let (a, b) = (f.points[0], f.points[1]);
        f.step(|doc| doc.delete([a, b]));
        assert!(f.get(dim).is_none());
        // Drawn again in the same place: other entities, and the dimension stays gone.
        f.step(|doc| {
            let a = doc.add_point(V(0.0, 0.0));
            let b = doc.add_point(V(100.0, 0.0));
            doc.add_line(a, b).unwrap();
        });
        assert!(f.doc.sheet(f.sheet).unwrap().annotations.is_empty());
        // Undoing both brings the very dimension back.
        assert!(f.history.undo(&mut f.doc) && f.history.undo(&mut f.doc));
        assert!(f.get(dim).is_some());
    }

    #[test]
    fn taking_the_view_off_the_sheet_or_deleting_it_takes_what_is_tied_to_it() {
        for delete_view in [false, true] {
            let mut f = fixture();
            let dim = f.width();
            let note = f.note();
            let before = f.doc.clone();
            let (sheet, view) = (f.sheet, f.view);
            f.step(|doc| {
                if delete_view {
                    doc.remove_view(view);
                } else {
                    let mut s = doc.sheet(sheet).unwrap().clone();
                    s.viewports.clear();
                    doc.set_sheet(sheet, s);
                }
            });
            assert!(f.get(dim).is_none(), "delete_view {delete_view}");
            assert_eq!(f.leaders(note), [SheetLeader::on_paper(V(310.0, 180.0))]);
            assert_eq!(f.text_at(note), V(300.0, 200.0));
            // In the same step: one undo brings the view, the dimension and the leader back.
            assert!(f.history.undo(&mut f.doc));
            assert_eq!(f.doc, before, "delete_view {delete_view}");
            assert!(f.history.redo(&mut f.doc));
            assert!(f.get(dim).is_none());
        }
    }

    #[test]
    fn the_same_view_placed_twice_keeps_each_annotation_with_its_own_viewport() {
        let mut f = fixture();
        let (sheet, view) = (f.sheet, f.view);
        // A second viewport of the same view, and a dimension through it.
        let second = f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            s.viewports.push(Viewport::new(view, V(350.0, 150.0)));
            doc.set_sheet(sheet, s);
            doc.tie_viewport(sheet, 1).unwrap()
        });
        assert_ne!(second, f.port);
        let (a, b) = (f.points[0], f.points[1]);
        let on_second = f.step(|doc| {
            doc.add_sheet_annotation(
                sheet,
                SheetAnnotation::dimension(
                    second,
                    Constraint::HorizontalDistance { a, b, value: 0.0 },
                    None,
                ),
            )
            .unwrap()
        });
        let on_first = f.width();
        // The first viewport goes: only what was tied to it does.
        f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            s.viewports.remove(0);
            doc.set_sheet(sheet, s);
        });
        assert!(f.get(on_first).is_none());
        assert!(f.get(on_second).is_some());
        let s = f.doc.sheet(sheet).unwrap();
        assert_eq!(
            f.doc.port_view(s, second).unwrap().frame.at,
            V(350.0, 150.0)
        );
        assert!(f.doc.port_view(s, f.port).is_none());
    }

    #[test]
    fn a_copied_sheet_gets_its_own_annotations_and_a_moved_sheet_keeps_its_own() {
        let mut f = fixture();
        let dim = f.width();
        let note = f.note();
        let (sheet, view) = (f.sheet, f.view);
        // A copy with copies of its views (as Duplicate sheet makes one).
        let copy = f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            for p in &mut s.viewports {
                let v = doc.view(p.view).unwrap().clone();
                p.view = doc.add_view(v);
            }
            doc.add_sheet(s)
        });
        let c = f.doc.sheet(copy).unwrap().clone();
        assert_eq!(c.annotations.len(), 2);
        // Under ids of their own, tied to the copy's own viewport, which shows the copy view.
        assert!(!c.annotations.contains_key(&dim) && !c.annotations.contains_key(&note));
        let port = c.viewports[0].id.unwrap();
        assert_ne!(port, f.port);
        assert_ne!(c.viewports[0].view, view);
        for a in c.annotations.values() {
            assert!(a.ports().iter().all(|p| *p == port), "{a:?}");
        }
        // The first sheet's view goes: the copy keeps everything.
        f.step(|doc| doc.remove_view(view));
        assert!(f.get(dim).is_none());
        assert_eq!(f.doc.sheet(copy).unwrap().annotations.len(), 2);
        // A copy without views: only what is on the paper alone comes along.
        let bare = f.step(|doc| {
            let mut s = doc.sheet(copy).unwrap().clone();
            s.viewports.clear();
            doc.add_sheet(s)
        });
        let kept: Vec<_> = f.doc.sheet(bare).unwrap().annotations.values().collect();
        assert_eq!(kept.len(), 1);
        assert!(matches!(
            kept[0],
            SheetAnnotation::Note { leaders, .. }
                if leaders[..] == [SheetLeader::on_paper(V(310.0, 180.0))]
        ));
        // Reordering sheets moves their contents between ids: the annotations go along.
        let was = f.doc.sheet(copy).unwrap().clone();
        let went = f.step(|doc| doc.move_sheet(copy, 0));
        assert_eq!(f.doc.sheet(went[&copy]).unwrap(), &was);
    }

    #[test]
    fn merged_points_carry_what_is_tied_to_them() {
        let mut f = fixture();
        let dim = f.width();
        let (sheet, port, corner) = (f.sheet, f.port, f.points[2]);
        let note = f.step(|doc| {
            doc.add_sheet_annotation(
                sheet,
                SheetAnnotation::Note {
                    reads: None,
                    keynote: None,
                    text: "Corner".into(),
                    at: V(250.0, 250.0),
                    leaders: vec![SheetLeader::through(port, Anchor::Point(corner))],
                    style: NoteStyle::default(),
                    look: StyleOverride::default(),
                },
            )
            .unwrap()
        });
        // A loose point merged with the corner, either way round: still tied.
        let loose = f.step(|doc| doc.add_point(V(100.0, 50.0)));
        f.step(|doc| doc.merge_points(corner, loose).unwrap());
        assert_eq!(f.leaders(note)[0].leader.to, Anchor::Point(loose));
        assert_eq!(f.tip(note, 0), Some(V(205.0, 152.5)));
        // The dimension's two ends merged into one: it measures nothing, and goes.
        let (a, b, bottom) = (f.points[0], f.points[1], f.lines[0]);
        f.step(|doc| {
            // (A degenerate bottom edge can't be merged: take it out first.)
            let s = doc.sheet(sheet).unwrap().clone();
            assert!(s.annotations.contains_key(&dim));
            doc.delete([bottom]);
        });
        if f.doc.get(a).is_some() && f.doc.get(b).is_some() {
            f.step(|doc| doc.merge_points(a, b).unwrap());
            assert!(f.get(dim).is_none());
        }
    }

    #[test]
    fn what_cannot_be_tied_is_refused() {
        let mut f = fixture();
        let (sheet, other, port) = (f.sheet, f.other, f.port);
        let (a, b, line, circle) = (f.points[0], f.points[1], f.lines[0], f.circle);
        let distance = Constraint::Distance { a, b, value: 0.0 };
        let dim = |port, c| SheetAnnotation::dimension(port, c, None);
        let before = f.doc.clone();
        // A viewport that isn't this sheet's (none, or another sheet's).
        assert!(
            f.doc
                .add_sheet_annotation(sheet, dim(PortId(999), distance))
                .is_err()
        );
        assert!(
            f.doc
                .add_sheet_annotation(other, dim(port, distance))
                .is_err()
        );
        // A relation, not a dimension; a radius of a line; geometry that isn't there.
        assert!(
            f.doc
                .add_sheet_annotation(sheet, dim(port, Constraint::Horizontal { line }))
                .is_err()
        );
        let radius = Constraint::Radius {
            curve: line,
            value: 0.0,
        };
        assert!(
            f.doc
                .add_sheet_annotation(sheet, dim(port, radius))
                .is_err()
        );
        let gone = Constraint::Distance {
            a,
            b: EntityId(9999),
            value: 0.0,
        };
        assert!(f.doc.add_sheet_annotation(sheet, dim(port, gone)).is_err());
        // A leader to geometry without a viewport to see it through; a place that isn't one.
        let mut note = SheetAnnotation::note("x", V(10.0, 10.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(SheetLeader {
                leader: Leader::to(Anchor::Point(a)),
                host: None,
                spot: None,
                port: None,
            });
        }
        assert!(f.doc.add_sheet_annotation(sheet, note).is_err());
        assert!(
            f.doc
                .add_sheet_annotation(sheet, SheetAnnotation::note("x", V(f64::NAN, 0.0)))
                .is_err()
        );
        assert!(
            f.doc
                .add_sheet_annotation(SheetId(4242), SheetAnnotation::note("x", V(1.0, 1.0)))
                .is_err()
        );
        assert_eq!(f.doc, before, "a refused annotation changes nothing");
        // What can be: a radius of the circle.
        let radius = Constraint::Radius {
            curve: circle,
            value: 0.0,
        };
        assert!(f.doc.add_sheet_annotation(sheet, dim(port, radius)).is_ok());
    }

    #[test]
    fn a_curve_that_becomes_another_kind_takes_what_can_no_longer_measure_it() {
        let mut f = fixture();
        let (sheet, port) = (f.sheet, f.port);
        let (bottom, left, a, b) = (f.lines[0], f.lines[3], f.points[0], f.points[1]);
        // The angle between two edges, and a note with a leader to a spot on the bottom one.
        let angle = f.step(|doc| {
            doc.add_sheet_annotation(
                sheet,
                SheetAnnotation::dimension(
                    port,
                    Constraint::Angle {
                        a: bottom,
                        b: left,
                        degrees: 0.0,
                    },
                    None,
                ),
            )
            .unwrap()
        });
        let width = f.width();
        let note = f.note();
        let before = f.doc.clone();
        // The bottom edge becomes an arc on the same two points: it keeps its id.
        f.step(|doc| {
            let c = doc.add_point(V(50.0, -200.0));
            doc.set_entity_kind(
                bottom,
                crate::EntityKind::Arc {
                    center: c,
                    start: a,
                    end: b,
                },
            )
            .unwrap();
        });
        // An angle needs two lines: it goes, as the model's own would. What still fits
        // stays: the distance between its ends, and the leader to a spot on the curve.
        assert!(f.get(angle).is_none());
        assert!(f.get(width).is_some());
        assert_eq!(f.leaders(note).len(), 2);
        assert!(f.tip(note, 0).is_some());
        // Nothing on any sheet is tied to what it can't be measured by or drawn at.
        for (_, s) in f.doc.sheets() {
            let mut settled = s.clone();
            assert!(!f.doc.settle_sheet(&mut settled), "already settled");
        }
        // In the same step: one undo brings the line and the angle back.
        assert!(f.history.undo(&mut f.doc));
        assert_eq!(f.doc, before);
        assert!(f.history.redo(&mut f.doc));
        assert!(f.get(angle).is_none());
        // The same through the exact form.
        assert!(f.history.undo(&mut f.doc));
        f.step(|doc| {
            let c = doc.add_point(V(50.0, -200.0));
            doc.set_entity_kind_exact(
                bottom,
                crate::EntityKind::Arc {
                    center: c,
                    start: a,
                    end: b,
                },
            )
            .unwrap();
        });
        assert!(f.get(angle).is_none() && f.get(width).is_some());
    }

    #[test]
    fn places_far_off_the_paper_are_refused() {
        let mut f = fixture();
        let (sheet, port) = (f.sheet, f.port);
        let (a, b) = (f.points[0], f.points[1]);
        let far = PAPER_REACH * 2.0;
        let before = f.doc.clone();
        let note = |at| SheetAnnotation::note("x", at);
        assert!(
            f.doc
                .add_sheet_annotation(sheet, note(V(far, 0.0)))
                .is_err()
        );
        assert!(
            f.doc
                .add_sheet_annotation(sheet, note(V(0.0, -1e300)))
                .is_err()
        );
        let mut led = note(V(10.0, 10.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut led {
            leaders.push(SheetLeader::on_paper(V(1e308, 1e308)));
        }
        assert!(f.doc.add_sheet_annotation(sheet, led).is_err());
        let dim = |label| {
            SheetAnnotation::dimension(port, Constraint::Distance { a, b, value: 0.0 }, label)
        };
        assert!(
            f.doc
                .add_sheet_annotation(sheet, dim(Some(V(far, far))))
                .is_err()
        );
        assert_eq!(f.doc, before);
        // A model point may be anywhere (a site's coordinates): only paper is bounded.
        let mut site = note(V(10.0, 10.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut site {
            leaders.push(SheetLeader::through(port, Anchor::Free(V(5.0e8, 4.0e8))));
        }
        assert!(f.doc.add_sheet_annotation(sheet, site).is_ok());
        assert!(
            f.doc
                .add_sheet_annotation(sheet, dim(Some(V(PAPER_REACH, 0.0))))
                .is_ok()
        );
    }

    #[test]
    fn a_sheet_handed_over_inconsistent_is_settled() {
        let mut f = fixture();
        let dim = f.width();
        let (sheet, view) = (f.sheet, f.view);
        // Two viewports sharing an id (a careless copy): the later one loses it and has one
        // of its own, as a view newly placed, so the dimension stays with the first.
        f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            let mut twin = s.viewports[0].clone();
            twin.at = V(50.0, 50.0);
            twin.view = view;
            s.viewports.push(twin);
            doc.set_sheet(sheet, s);
        });
        let s = f.doc.sheet(sheet).unwrap();
        assert_eq!(s.viewports[0].id, Some(f.port));
        assert!(s.viewports[1].id.is_some_and(|id| id != f.port));
        assert_eq!(s.view_numbers(), ["1", "2"]);
        assert!(f.get(dim).is_some());
        // An annotation slipped in naming a viewport that isn't there is dropped on the way in.
        let (a, b) = (f.points[0], f.points[1]);
        f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            let stray = SheetAnnotation::dimension(
                PortId(777),
                Constraint::Distance { a, b, value: 1.0 },
                None,
            );
            s.annotations.insert(SheetAnnotationId(5000), stray);
            doc.set_sheet(sheet, s);
        });
        assert!(f.get(SheetAnnotationId(5000)).is_none());
        assert!(f.get(dim).is_some());
    }
    #[test]
    fn a_line_on_the_paper_is_tied_to_nothing_and_stays_where_it_is_put() {
        let mut f = fixture();
        let (sheet, view) = (f.sheet, f.view);
        let shape = PaperShape::line(V(40.0, 60.0), V(90.0, 60.0));
        let line = f.step(|doc| {
            doc.add_sheet_annotation(
                sheet,
                SheetAnnotation::line(shape.clone(), PaperPen::default()),
            )
            .unwrap()
        });
        let a = f.get(line).unwrap().clone();
        assert!(a.ports().is_empty() && a.entities().is_empty());
        assert_eq!(a.type_name(), "Sheet line");
        // The view moved, rescaled, then taken off the sheet; the geometry deleted: it stays.
        f.step(|doc| {
            let mut s = doc.sheet(sheet).unwrap().clone();
            s.viewports[0].at = V(100.0, 100.0);
            doc.set_sheet(sheet, s);
            let mut v = doc.view(view).unwrap().clone();
            v.scale = 20.0;
            doc.set_view(view, v);
        });
        assert_eq!(f.get(line), Some(&a));
        f.step(|doc| doc.remove_view(view));
        let circle = f.circle;
        f.step(|doc| doc.delete([circle]));
        assert_eq!(f.get(line), Some(&a));
        // It is the sheet's alone, and one undo step.
        assert_eq!(f.doc.annotations().count(), 0);
        assert!(f.doc.sheet(f.other).unwrap().annotations.is_empty());
        for _ in 0..4 {
            assert!(f.history.undo(&mut f.doc));
        }
        assert!(f.get(line).is_none());
        assert!(f.history.redo(&mut f.doc));
        assert_eq!(f.get(line), Some(&a));
        // A copy of the sheet has a line of its own, with a new id.
        let copy = f.doc.sheet(sheet).unwrap().clone();
        let copied = f.step(|doc| doc.add_sheet(copy));
        let on_copy = &f.doc.sheet(copied).unwrap().annotations;
        assert_eq!(on_copy.len(), 1);
        assert!(!on_copy.contains_key(&line));
        assert_eq!(on_copy.values().next(), Some(&a));
    }

    #[test]
    fn a_line_that_is_no_shape_is_refused_and_a_closed_one_keeps_no_heads() {
        let mut f = fixture();
        let sheet = f.sheet;
        let pen = PaperPen::default();
        let arc = |radius: f64, to: f64| PaperShape::Arc {
            center: V(50.0, 50.0),
            radius,
            from: 0.0,
            to,
        };
        let poly = |points: &[DVec2], closed| PaperShape::Polyline {
            points: points.to_vec(),
            closed,
        };
        let bad = [
            // One point; points all in one place; two points closed.
            poly(&[V(1.0, 1.0)], false),
            poly(&[V(1.0, 1.0), V(1.0, 1.0)], false),
            poly(&[V(1.0, 1.0), V(5.0, 1.0)], true),
            // Off the paper, or not a number.
            PaperShape::line(V(0.0, 0.0), V(PAPER_REACH * 2.0, 0.0)),
            PaperShape::line(V(0.0, 0.0), V(f64::NAN, 0.0)),
            // No radius, a radius that isn't one, an angle that isn't one.
            PaperShape::Circle {
                center: V(50.0, 50.0),
                radius: 0.0,
            },
            arc(-1.0, 1.0),
            arc(f64::INFINITY, 1.0),
            arc(10.0, f64::NAN),
        ];
        for shape in bad {
            let a = SheetAnnotation::line(shape, pen);
            assert!(!a.is_valid(), "{a:?}");
            assert!(
                f.step(|doc| doc.add_sheet_annotation(sheet, a.clone()))
                    .is_err()
            );
        }
        // A line with no stroke would never be seen: refused too.
        let unseen = PaperPen {
            line_type: LineType::None,
            ..pen
        };
        let a = SheetAnnotation::line(PaperShape::line(V(0.0, 0.0), V(5.0, 0.0)), unseen);
        assert!(!a.is_valid());
        assert!(f.doc.sheet(sheet).unwrap().annotations.is_empty());
        // Heads belong to ends: an arc keeps them, a rectangle is kept without.
        let heads = [LeaderEnd::Arrow, LeaderEnd::Dot];
        let ids = f.step(|doc| {
            [
                arc(10.0, 1.0),
                PaperShape::rectangle(V(0.0, 0.0), V(4.0, 3.0)),
            ]
            .map(|shape| {
                let a = SheetAnnotation::Line {
                    shape,
                    pen,
                    ends: heads,
                };
                doc.add_sheet_annotation(sheet, a).unwrap()
            })
        });
        let ends = |id| match f.get(id) {
            Some(SheetAnnotation::Line { ends, .. }) => *ends,
            other => panic!("not a line: {other:?}"),
        };
        assert_eq!(ends(ids[0]), heads);
        assert_eq!(ends(ids[1]), [LeaderEnd::None; 2]);
        assert_eq!(f.get(ids[1]).unwrap().type_name(), "Sheet rectangle");
    }

    #[test]
    fn a_shapes_grips_edit_it() {
        // A rectangle is called one while it is one: a corner dragged out of square makes
        // it a polyline, as four corners clicked askew are.
        let named =
            |shape: PaperShape| SheetAnnotation::line(shape, PaperPen::default()).type_name();
        let rect = PaperShape::rectangle(V(0.0, 0.0), V(4.0, 3.0));
        assert_eq!(named(rect.clone()), "Sheet rectangle");
        assert_eq!(named(rect.moved(V(0.1, 0.7))), "Sheet rectangle");
        assert_eq!(
            named(rect.with_grip(2, V(6.0, 5.0)).unwrap()),
            "Sheet polyline"
        );
        let open = PaperShape::Polyline {
            points: vec![V(0.0, 0.0), V(4.0, 0.0), V(4.0, 3.0), V(0.0, 3.0)],
            closed: false,
        };
        assert_eq!(named(open), "Sheet polyline");
        let near = |a: DVec2, b: DVec2| a.distance(b) < 1e-9;
        // A polyline: each corner is a grip, and goes where it is dragged.
        let line = PaperShape::line(V(0.0, 0.0), V(10.0, 0.0));
        assert_eq!(line.grips(), [V(0.0, 0.0), V(10.0, 0.0)]);
        assert_eq!(
            line.with_grip(1, V(10.0, 5.0)),
            Some(PaperShape::line(V(0.0, 0.0), V(10.0, 5.0)))
        );
        assert_eq!(line.with_grip(2, V(1.0, 1.0)), None);
        assert_eq!(
            line.moved(V(1.0, 2.0)),
            PaperShape::line(V(1.0, 2.0), V(11.0, 2.0))
        );
        assert_eq!(line.ends(), Some([V(0.0, 0.0), V(10.0, 0.0)]));
        // A circle: its centre takes it along, the point on it sets its radius.
        let circle = PaperShape::Circle {
            center: V(5.0, 5.0),
            radius: 2.0,
        };
        assert_eq!(circle.grips(), [V(5.0, 5.0), V(7.0, 5.0)]);
        assert_eq!(
            circle.with_grip(1, V(5.0, 9.0)),
            Some(PaperShape::Circle {
                center: V(5.0, 5.0),
                radius: 4.0
            })
        );
        assert!(circle.ends().is_none() && !circle.is_open());
        // An arc: an end turns to face the pointer and keeps the radius; its middle sets it.
        let quarter = std::f64::consts::FRAC_PI_2;
        let arc = PaperShape::Arc {
            center: V(0.0, 0.0),
            radius: 10.0,
            from: 0.0,
            to: quarter,
        };
        let grips = arc.grips();
        assert!(near(grips[1], V(10.0, 0.0)) && near(grips[2], V(0.0, 10.0)));
        assert!(near(grips[3], DVec2::from_angle(quarter / 2.0) * 10.0));
        let Some(PaperShape::Arc { radius, to, .. }) = arc.with_grip(2, V(-3.0, 0.0)) else {
            panic!("an arc");
        };
        assert_eq!((radius, to), (10.0, std::f64::consts::PI));
        let Some(PaperShape::Arc { radius, .. }) = arc.with_grip(3, V(3.0, 4.0)) else {
            panic!("an arc");
        };
        assert_eq!(radius, 5.0);
        // From 350° round to 10° is 20° of turn, not 340° back.
        let sweep = PaperShape::arc_sweep(350f64.to_radians(), 10f64.to_radians());
        assert!((sweep - 20f64.to_radians()).abs() < 1e-12);
        assert_eq!(PaperShape::arc_sweep(1.0, 1.0), std::f64::consts::TAU);
        // Its outline stays within the tolerance of the true curve, ends included.
        let outline = arc.outline(0.01);
        assert!(near(outline[0], V(10.0, 0.0)) && near(*outline.last().unwrap(), V(0.0, 10.0)));
        for w in outline.windows(2) {
            let mid = (w[0] + w[1]) / 2.0;
            assert!(
                10.0 - mid.length() <= 0.01 + 1e-9,
                "{}",
                10.0 - mid.length()
            );
        }
        // A closed polyline's outline comes back to where it began.
        let r = PaperShape::rectangle(V(0.0, 0.0), V(4.0, 3.0)).outline(0.01);
        assert_eq!((r.len(), r[0]), (5, r[4]));
    }

    /// A square of the paper, filled.
    fn region(at: DVec2) -> SheetAnnotation {
        SheetAnnotation::Region {
            shape: PaperShape::rectangle(at, at + V(10.0, 10.0)),
            fill: FillStyle::solid(),
            outline: None,
        }
    }

    #[test]
    fn a_new_item_goes_under_the_notes_when_the_order_is_set() {
        let mut f = fixture();
        let sheet = f.sheet;
        let mut add = |a| f.step(|doc| doc.add_sheet_annotation(sheet, a).unwrap());
        let note = add(SheetAnnotation::note("N", V(10.0, 10.0)));
        let line = add(SheetAnnotation::line(
            PaperShape::line(V(0.0, 0.0), V(10.0, 0.0)),
            PaperPen::default(),
        ));
        let fill = add(region(V(0.0, 0.0)));
        let order = |f: &Fixture| f.doc.sheet(sheet).unwrap().drawing_order();
        // As they are made: fills under lines under notes, and nothing kept to say so.
        assert_eq!(order(&f), [fill, line, note]);
        assert!(f.doc.sheet(sheet).unwrap().order.is_empty());
        // The line under the fill, kept.
        let set = |f: &mut Fixture, ids: Vec<SheetAnnotationId>| {
            let mut s = f.doc.sheet(sheet).unwrap().clone();
            s.set_drawing_order(ids);
            f.step(|doc| doc.set_sheet(sheet, s));
        };
        set(&mut f, vec![line, fill, note]);
        assert_eq!(order(&f), [line, fill, note]);
        // One made since: under what is drawn over its kind, on top of its own.
        let second = f.step(|doc| {
            doc.add_sheet_annotation(sheet, region(V(20.0, 0.0)))
                .unwrap()
        });
        assert_eq!(order(&f), [second, line, fill, note]);
        let top = f.step(|doc| {
            doc.add_sheet_annotation(sheet, SheetAnnotation::note("M", V(0.0, 0.0)))
                .unwrap()
        });
        assert_eq!(order(&f), [second, line, fill, note, top]);
        // A note at the back: a new fill goes under it, and stays under the rest when that
        // note goes.
        set(&mut f, vec![note, second, line, fill, top]);
        let under = f.step(|doc| {
            doc.add_sheet_annotation(sheet, region(V(60.0, 0.0)))
                .unwrap()
        });
        f.step(|doc| doc.remove_sheet_annotation(sheet, note));
        assert_eq!(order(&f), [under, second, line, fill, top]);
        assert!(f.history.undo(&mut f.doc) && f.history.undo(&mut f.doc));
        let third = f.step(|doc| {
            doc.add_sheet_annotation(sheet, region(V(40.0, 0.0)))
                .unwrap()
        });
        assert_eq!(order(&f)[..2], [third, note]);
        // Put back as they would be anyway, nothing is kept.
        set(&mut f, vec![fill, second, third, line, note, top]);
        assert!(f.doc.sheet(sheet).unwrap().order.is_empty());
    }

    #[test]
    fn the_order_lets_go_of_what_is_gone() {
        let mut f = fixture();
        let sheet = f.sheet;
        let (dim, note) = (f.width(), f.note());
        let fill = f.step(|doc| {
            doc.add_sheet_annotation(sheet, region(V(0.0, 0.0)))
                .unwrap()
        });
        let arrange = |f: &mut Fixture, ids: Vec<SheetAnnotationId>| {
            let mut s = f.doc.sheet(sheet).unwrap().clone();
            s.set_drawing_order(ids);
            f.step(|doc| doc.set_sheet(sheet, s));
        };
        let kept = |f: &Fixture| f.doc.sheet(sheet).unwrap().order.clone();
        arrange(&mut f, vec![note, dim, fill]);
        assert_eq!(kept(&f), [note, dim, fill]);
        // Its geometry deleted, the dimension goes, and from the order.
        let point = f.points[0];
        f.step(|doc| doc.delete([point]));
        assert!(f.get(dim).is_none());
        assert_eq!(kept(&f), [note, fill]);
        assert!(f.history.undo(&mut f.doc));
        assert_eq!(kept(&f), [note, dim, fill]);
        // One whose two points are made one goes without the sheet being settled.
        let (port, b) = (f.port, f.points[2]);
        let (loose, a) = f.step(|doc| {
            let a = doc.add_point(V(300.0, 0.0));
            let measure = Constraint::Distance { a, b, value: 0.0 };
            let dim = SheetAnnotation::dimension(port, measure, None);
            (doc.add_sheet_annotation(sheet, dim).unwrap(), a)
        });
        arrange(&mut f, vec![note, loose, dim, fill]);
        f.step(|doc| doc.merge_points(a, b).unwrap());
        assert!(f.get(loose).is_none());
        assert_eq!(kept(&f), [note, dim, fill]);
        // The last of them gone, nothing is left of it.
        f.step(|doc| {
            for id in [note, dim, fill] {
                doc.remove_sheet_annotation(sheet, id);
            }
        });
        assert!(kept(&f).is_empty());
    }

    #[test]
    fn a_duplicated_sheet_keeps_its_draw_order() {
        let mut f = fixture();
        let sheet = f.sheet;
        let (dim, note) = (f.width(), f.note());
        let fill = f.step(|doc| {
            doc.add_sheet_annotation(sheet, region(V(0.0, 0.0)))
                .unwrap()
        });
        let mut s = f.doc.sheet(sheet).unwrap().clone();
        s.set_drawing_order(vec![note, dim, fill]);
        f.step(|doc| doc.set_sheet(sheet, s));
        let kinds = |f: &Fixture, id: SheetId| -> Vec<&'static str> {
            let s = f.doc.sheet(id).unwrap();
            s.drawing_order()
                .iter()
                .map(|a| s.annotations[a].type_name())
                .collect()
        };
        let copy = f.doc.sheet(sheet).unwrap().clone();
        let new = f.step(|doc| doc.add_sheet(copy.clone()));
        assert_eq!(kinds(&f, new), kinds(&f, sheet));
        let ids = f.doc.sheet(new).unwrap().order.clone();
        assert!(ids.iter().all(|id| ![dim, note, fill].contains(id)));
        // Without its views the dimension stays behind, and the rest keep theirs.
        let bare = Sheet {
            viewports: Vec::new(),
            ..copy
        };
        let new = f.step(|doc| doc.add_sheet(bare));
        assert_eq!(kinds(&f, new), ["Sheet leader note", "Sheet fill"]);
    }

    #[test]
    fn a_region_needs_an_area() {
        let with = |points: Vec<DVec2>, closed| SheetAnnotation::Region {
            shape: PaperShape::Polyline { points, closed },
            fill: FillStyle::solid(),
            outline: None,
        };
        let bent = vec![V(0.0, 0.0), V(10.0, 0.0), V(10.0, 5.0)];
        assert!(with(bent.clone(), true).is_valid());
        assert!(!with(bent, false).is_valid());
        let level = vec![V(0.0, 1.0), V(10.0, 1.0), V(4.0, 1.0)];
        assert!(!with(level, true).is_valid());
        assert!(region(V(0.0, 0.0)).is_valid());
        let mut faint = region(V(0.0, 0.0));
        if let SheetAnnotation::Region { fill, .. } = &mut faint {
            fill.opacity = 1.5;
        }
        assert!(!faint.is_valid());
    }

    fn symbol(what: PaperSymbol) -> SheetAnnotation {
        SheetAnnotation::Symbol {
            what,
            at: V(20.0, 20.0),
            angle: 30.0,
        }
    }

    #[test]
    fn a_symbol_goes_with_its_view_or_its_block() {
        let mut f = fixture();
        let (sheet, port) = (f.sheet, f.port);
        let (arrow, bar, seat, block) = f.step(|doc| {
            let block = doc.add_block(crate::Block {
                name: "Seat".into(),
                ..Default::default()
            });
            let mut add = |what| doc.add_sheet_annotation(sheet, symbol(what)).unwrap();
            let arrow = add(PaperSymbol::NorthArrow { size: 15.0 });
            let bar = add(PaperSymbol::ScaleBar { port, length: 60.0 });
            let seat = add(PaperSymbol::Block { block, scale: 0.5 });
            (arrow, bar, seat, block)
        });
        assert_eq!(f.doc.block_symbols(block), 1);
        // Its view off the sheet, the bar goes and nothing else.
        let mut s = f.doc.sheet(sheet).unwrap().clone();
        s.viewports.clear();
        f.step(|doc| doc.set_sheet(sheet, s));
        assert!(f.get(bar).is_none());
        assert!(f.get(arrow).is_some() && f.get(seat).is_some());
        assert!(f.history.undo(&mut f.doc));
        assert!(f.get(bar).is_some());
        // The block gone, though it had no copies, its symbol goes.
        f.step(|doc| doc.remove_block(block));
        assert!(f.get(seat).is_none());
        assert!(f.get(arrow).is_some() && f.get(bar).is_some());
        assert!(f.history.undo(&mut f.doc));
        assert!(f.get(seat).is_some() && f.doc.block(block).is_some());
        // A copy of the sheet has a bar for its own view.
        let copy = f.doc.sheet(sheet).unwrap().clone();
        let new = f.step(|doc| doc.add_sheet(copy));
        let copy = f.doc.sheet(new).unwrap();
        let ports: Vec<PortId> = copy.annotations.values().flat_map(|a| a.ports()).collect();
        assert_eq!(ports, [copy.viewports[0].id.unwrap()]);
        assert_ne!(ports, [port]);
    }

    #[test]
    fn a_symbol_that_cannot_be_drawn_is_refused() {
        let mut f = fixture();
        let (sheet, port, other) = (f.sheet, f.port, f.other);
        let block = f.doc.add_block(crate::Block::default());
        let arrow = |size| symbol(PaperSymbol::NorthArrow { size });
        let far = SheetAnnotation::Symbol {
            what: PaperSymbol::BreakLine { length: 10.0 },
            at: V(2.0 * PAPER_REACH, 0.0),
            angle: 0.0,
        };
        let turned = SheetAnnotation::Symbol {
            what: PaperSymbol::BreakLine { length: 10.0 },
            at: V(0.0, 0.0),
            angle: f64::NAN,
        };
        let scale = f64::INFINITY;
        let missing = BlockId(9999);
        for bad in [
            arrow(0.0),
            arrow(-1.0),
            arrow(f64::NAN),
            far,
            turned,
            symbol(PaperSymbol::Block { block, scale }),
            symbol(PaperSymbol::Block {
                block: missing,
                scale: 1.0,
            }),
        ] {
            assert!(
                f.doc.add_sheet_annotation(sheet, bad.clone()).is_err(),
                "{bad:?}"
            );
        }
        // A view of another sheet.
        let bar = symbol(PaperSymbol::ScaleBar { port, length: 60.0 });
        assert!(f.doc.add_sheet_annotation(other, bar.clone()).is_err());
        assert!(f.doc.add_sheet_annotation(sheet, bar).is_ok());
        assert!(f.doc.add_sheet_annotation(sheet, arrow(15.0)).is_ok());
    }

    /// A named style (#805): what follows it, in the model and on any sheet, takes a change of
    /// it wherever it hasn't a setting of its own, in the one step.
    #[test]
    fn editing_a_named_style_restyles_every_dimension_that_uses_it() {
        use crate::{Annotation, AnnotationRef, ArrowStyle, NamedStyle, NoteFrame};
        let mut f = fixture();
        let c = Constraint::Distance {
            a: f.points[0],
            b: f.points[1],
            value: 100.0,
        };
        let model = f.step(|d| d.add_constraint(c).unwrap());
        let on_model = AnnotationRef::Dimension(model);
        let (port, sheet, other) = (f.port, f.sheet, f.other);
        let mut far = f.doc.sheet(other).unwrap().clone();
        far.viewports.push(Viewport::new(f.view, V(200.0, 150.0)));
        f.step(|d| d.set_sheet(other, far));
        let far_port = f.step(|d| d.tie_viewport(other, 0).unwrap());
        let dim = |port| SheetAnnotation::dimension(port, c, None);
        let near = f.step(|d| d.add_sheet_annotation(sheet, dim(port)).unwrap());
        let own = f.step(|d| d.add_sheet_annotation(sheet, dim(port)).unwrap());
        let away = f.step(|d| d.add_sheet_annotation(other, dim(far_port)).unwrap());
        let plain = f.step(|d| d.add_sheet_annotation(other, dim(far_port)).unwrap());
        let look = StyleOverride {
            arrow: Some(ArrowStyle::Tick),
            text_height: Some(2.0),
            ..Default::default()
        };
        let style = NamedStyle {
            name: " Door sizes ".into(),
            look,
            note: None,
        };
        let id = f.step(|d| d.add_named_style(style).unwrap());
        assert_eq!(f.doc.named_style(id).unwrap().name, "Door sizes");
        let follows = StyleOverride {
            named: Some(id),
            ..look
        };
        let set = |d: &mut Document, s, a, look| {
            let mut on = d.sheet_annotation(s, a).unwrap().clone();
            on.set_look(look);
            d.set_sheet_annotation(s, a, on).unwrap();
        };
        f.step(|d| {
            d.set_style_override(on_model, follows);
            set(d, sheet, near, follows);
            set(d, other, away, follows);
            // One with an arrow of its own.
            let own_arrow = StyleOverride {
                arrow: Some(ArrowStyle::Dot),
                ..follows
            };
            set(d, sheet, own, own_arrow);
        });
        assert_eq!(f.doc.named_style_uses(id), 4);
        let look_of = |d: &Document, s, a| d.sheet_annotation(s, a).unwrap().look();
        // The style changed: open arrows, its text the drawing's again, its colour red.
        let red = Some(Some(crate::Rgb([200, 0, 0])));
        let mut now = f.doc.named_style(id).unwrap().clone();
        now.look.arrow = Some(ArrowStyle::Open);
        now.look.text_height = None;
        now.look.color = red;
        let before = f.doc.clone();
        f.step(|d| d.set_named_style(id, now.clone()).unwrap());
        let want = StyleOverride {
            named: Some(id),
            ..now.look
        };
        assert_eq!(f.doc.style_override(on_model), want);
        assert_eq!(look_of(&f.doc, sheet, near), want);
        assert_eq!(look_of(&f.doc, other, away), want);
        let kept = look_of(&f.doc, sheet, own);
        assert_eq!((kept.arrow, kept.color), (Some(ArrowStyle::Dot), red));
        assert_eq!(now.own_settings(&kept, None), 1);
        assert!(look_of(&f.doc, other, plain).is_empty(), "it follows none");
        assert_eq!(f.doc.draft_style_for(on_model).arrow, ArrowStyle::Open);
        // One step back, and forward.
        assert!(f.history.undo(&mut f.doc));
        assert_eq!(f.doc, before);
        assert!(f.history.redo(&mut f.doc));
        assert_eq!(f.doc.style_override(on_model), want);
        // A style's name is its own, among those for the same things.
        let named = |name: &str, note| NamedStyle {
            name: name.into(),
            look: Default::default(),
            note,
        };
        use crate::NamedStyleError as E;
        assert_eq!(
            f.doc.add_named_style(named("Door sizes", None)),
            Err(E::Taken)
        );
        assert_eq!(f.doc.add_named_style(named("  ", None)), Err(E::Blank));
        let text = NoteStyle {
            bold: true,
            wrap: Some(40.0),
            ..Default::default()
        };
        let notes = f.step(|d| d.add_named_style(named("Door sizes", Some(text))).unwrap());
        // A dimension can't follow a style for notes, nor anything one that isn't there.
        let mut wrong = follows;
        for id in [notes, crate::StyleId(9999)] {
            wrong.named = Some(id);
            f.doc.set_style_override(on_model, wrong);
            assert_eq!(f.doc.style_override(on_model).named, None);
            set(&mut f.doc, sheet, near, wrong);
            assert_eq!(look_of(&f.doc, sheet, near).named, None);
        }
        // Notes take how their text is set, but keep the width they wrap to.
        let note = Annotation::Note {
            text: "Oak".into(),
            at: V(10.0, 10.0),
            leaders: Vec::new(),
            style: NoteStyle {
                bold: true,
                wrap: Some(25.0),
                ..Default::default()
            },
        };
        let note = f.step(|d| d.add_annotation(note).unwrap());
        let r = AnnotationRef::Annotation(note);
        f.step(|d| {
            let look = StyleOverride {
                named: Some(notes),
                ..Default::default()
            };
            d.set_style_override(r, look);
        });
        let mut now = f.doc.named_style(notes).unwrap().clone();
        assert_eq!(now.note.unwrap().wrap, None, "a style has no width");
        now.note = Some(NoteStyle {
            frame: NoteFrame::Box,
            bold: false,
            ..Default::default()
        });
        f.step(|d| d.set_named_style(notes, now).unwrap());
        let Some(Annotation::Note { style, .. }) = f.doc.annotation(note) else {
            panic!("the note");
        };
        assert_eq!((style.bold, style.frame), (false, NoteFrame::Box));
        assert_eq!(style.wrap, Some(25.0));
        // A style deleted leaves what followed it as it looks.
        f.step(|d| d.remove_named_style(id));
        let left = look_of(&f.doc, other, away);
        assert_eq!((left.named, left.arrow), (None, Some(ArrowStyle::Open)));
        assert_eq!(f.doc.named_style_uses(id), 0);
        assert!(f.history.undo(&mut f.doc));
        assert_eq!(look_of(&f.doc, other, away), want);
        while f.history.undo(&mut f.doc) {}
        while f.history.redo(&mut f.doc) {}
        assert!(f.doc.named_style(id).is_none());
    }
}
