//! Where views drawn from a 3D model came from ([`ModelSource`]): enough to draw them
//! again from a changed file, in the same place, and to tell which curve is which. The model
//! itself isn't kept, only its file's name, where it was from the drawing, and a sum of its bytes. The curves are the
//! drawing's own: they can be edited, deleted and copied like any others, and a record that no
//! longer fits what became of them is only of less use.

use std::collections::{BTreeMap, BTreeSet};

use glam::{DVec2, DVec3};

use crate::bounds::Bounds;
use crate::document::EntityId;
use crate::drafting::{Annotation, AnnotationId, FillId, Hatch, MOST_CORNERS, MarkRange};
use crate::shape::Shape;
use crate::sheets::ViewId;

/// Stable identifier of a model's record, "d3".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelId(pub u32);

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "d{}", self.0)
    }
}

/// What a line of a model's view is, the strongest first: one hides those after it where they
/// coincide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelInk {
    /// The outline of what a section cuts.
    Cut,
    Visible,
    Hidden,
}

/// The file views were drawn from, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelSource {
    /// Its name, without the folder: where a file is on somebody's computer is nobody else's
    /// business.
    pub file: String,
    /// A sum of its bytes (FNV-1a, 64 bits); 0 if it isn't known.
    pub hash: u64,
    /// Where the file was when the views were last drawn from it, from the folder of the drawing
    /// as it was then, with `/` between folders ([`crate::BlockLink::relative`]); "" where there
    /// is no such way (a drawing never saved, another disk, a file a browser gave): Drift then
    /// asks for the file. With it a changed file is found again, and its views offered, without
    /// being asked for. Never the whole path: see `file`.
    pub relative: String,
    /// The camera of the file that the one view is of, by its name there; "" for views that are
    /// of no camera. Its `turn` is that camera's, as the file last had it, and the view is the
    /// front one: a build that knows nothing of cameras has a model turned that way.
    pub camera: String,
    /// The one view is what the file has besides the drawing's own, from above and where the
    /// drawing has it: over the plan, at full size, and never moved to where it fits better.
    pub in_place: bool,
    /// Millimetres to one unit of the file.
    pub unit_mm: f64,
    /// The views' X, Y and Z, in the file's axes.
    pub turn: [DVec3; 3],
    /// What in the file is at the middle of the views, and how far that is from the middle of
    /// the model's box once turned (mm).
    pub middle: DVec3,
    pub off: DVec3,
    /// The size of the model's box in the views (mm).
    pub size: DVec3,
    /// The views were set out in first angle.
    pub first_angle: bool,
    /// What is behind the model was drawn, as hidden lines.
    pub hidden: bool,
    /// The names of the file's parts, where it has more than one.
    pub parts: Vec<String>,
    /// Those that weren't drawn.
    pub left_out: BTreeSet<String>,
    /// How sections hatch what is made of each material, by its name, where one was chosen.
    pub hatches: BTreeMap<String, Hatch>,
    pub views: Vec<ModelView>,
    /// Where marks stood that this file drew nothing for: not asked for again until the mark or
    /// the file is another.
    pub undrawn: Vec<MarkCut>,
}

/// One of the views: where it is, and the curves it was drawn as.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelView {
    /// Which side it is seen from, as `drift_io::model::Side` spells it, or [`MARK_SIDE`].
    pub side: String,
    /// The mark it is cut at and looks from, if it is of [`MARK_SIDE`].
    pub mark: Option<MarkCut>,
    /// Where the middle of the model is in the drawing.
    pub at: DVec2,
    /// The scale it was made for (1 : `scale`).
    pub scale: f64,
    /// The model's box on it, from `at`.
    pub bounds: Bounds,
    /// How far a section's cut is from the middle, towards the looker (mm).
    pub cut: Option<f64>,
    /// The view made round it.
    pub view: Option<ViewId>,
    pub curves: Vec<ModelCurve>,
    pub hatches: Vec<ModelHatch>,
}

/// [`ModelView::side`] of a view drawn where a section or elevation mark says.
pub const MARK_SIDE: &str = "mark";

/// Where a section or elevation mark has a model cut, and which way it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkCut {
    /// The mark. It may have been deleted since: the id is kept, as undo brings the mark back,
    /// but isn't saved.
    pub mark: Option<AnnotationId>,
    /// Which of the mark's ways ([`Annotation::arms`]); 0 for a section.
    pub arm: u32,
    /// A section's cutting line, end to end; the one place an elevation stands at. (The
    /// drawing's millimeters.)
    pub line: Vec<DVec2>,
    /// The way it looks, 1 long.
    pub look: DVec2,
    /// What an elevation sees of what is on its side, if its mark sets that.
    pub range: Option<MarkRange>,
}

impl MarkCut {
    /// The cuts a mark calls for, one for each way it looks: none for other annotations, and
    /// for a section's line without a length.
    pub fn of(mark: AnnotationId, a: &Annotation) -> Vec<MarkCut> {
        let cut = |arm, line: Vec<DVec2>, look: DVec2, range| MarkCut {
            mark: Some(mark),
            arm,
            line,
            look,
            range,
        };
        match a {
            Annotation::Section { flip, .. } => {
                let line = a.cutting_line();
                let [from, to, ..] = line[..] else {
                    return Vec::new();
                };
                let Some(along) = (to - from).try_normalize() else {
                    return Vec::new();
                };
                let look = if *flip { -along.perp() } else { along.perp() };
                vec![cut(0, line, look, None)]
            }
            Annotation::Elevation { at, .. } => {
                let arms = a.arms().into_iter().zip(0..);
                // (Square to the page is just that: 90 degrees has a cosine that isn't quite 0.)
                let exact = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
                arms.map(|(arm, k)| {
                    let look = DVec2::from_angle(arm.angle.to_radians());
                    let look = DVec2::new(exact(look.x), exact(look.y));
                    cut(k, vec![*at], look, arm.range)
                })
                .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether another cuts in the same place and looks the same way.
    pub fn is_as(&self, other: &MarkCut) -> bool {
        let near = |a: &DVec2, b: &DVec2| a.distance(*b) <= 1e-6;
        self.line.len() == other.line.len()
            && self.line.iter().zip(&other.line).all(|(a, b)| near(a, b))
            && self.look.distance(other.look) <= 1e-9
            && match (self.range, other.range) {
                (None, None) => true,
                (Some(a), Some(b)) => [a.left - b.left, a.right - b.right, a.depth - b.depth]
                    .iter()
                    .all(|d| d.abs() <= 1e-6),
                _ => false,
            }
    }

    fn is_valid(&self) -> bool {
        (1..=MOST_CORNERS + 2).contains(&self.line.len())
            && self.line.iter().all(|p| p.is_finite())
            && (self.look.length() - 1.0).abs() <= 1e-6
            && self.range.is_none_or(|r| self.line.len() == 1 && r.holds())
    }
}

/// A curve of a view, as it was drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelCurve {
    /// The drawing's curve. It may have been deleted since: the id is kept, as undo brings the
    /// curve back, but isn't saved.
    pub id: Option<EntityId>,
    pub ink: ModelInk,
    /// From the view's `at`.
    pub shape: Shape,
    pub origin: CurveOrigin,
}

/// What of the model a curve is an edge of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CurveOrigin {
    /// Which side of a straight one the faces it is an edge of are on: [`Self::LEFT`],
    /// [`Self::RIGHT`], both, or 0 where that isn't known. (Seen from its start.) Of a circle,
    /// an ellipse or an arc of one, which side what is solid there is on: [`Self::INSIDE`], as of
    /// a boss, or [`Self::OUTSIDE`], as of a hole. (What is flat beside a rim doesn't tell: a boss
    /// stands on a face as a hole goes into one.)
    pub beside: u8,
    /// The parts it is an edge of, by their places in [`ModelSource::parts`], in order.
    pub parts: Vec<u32>,
}

impl CurveOrigin {
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    /// (Rounds run counter-clockwise: the middle is on the left.)
    pub const INSIDE: u8 = Self::LEFT;
    pub const OUTSIDE: u8 = Self::RIGHT;

    /// The other of [`Self::LEFT`] and [`Self::RIGHT`]: the same side of a line the other way
    /// round.
    pub fn turned(beside: u8) -> u8 {
        (beside & Self::LEFT) << 1 | (beside & Self::RIGHT) >> 1
    }
}

/// The hatch of a piece a section cuts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelHatch {
    /// The drawing's fill, kept as [`ModelCurve::id`] is.
    pub fill: Option<FillId>,
    /// The curves of its outer edge, by their places in [`ModelView::curves`].
    pub boundary: Vec<u32>,
}

impl ModelSource {
    /// Whether every number of it is one, and it says a way round and a size.
    pub fn is_valid(&self) -> bool {
        let [x, y, z] = self.turn;
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-6;
        let square = [x, y, z].iter().all(|v| near(v.length(), 1.0))
            && [x.dot(y), y.dot(z), z.dot(x)].iter().all(|d| near(*d, 0.0));
        self.unit_mm.is_finite()
            && self.unit_mm > 0.0
            && square
            && [self.middle, self.off].iter().all(|v| v.is_finite())
            && self.size.is_finite()
            && self.size.cmpge(DVec3::ZERO).all()
            && self.views.iter().all(ModelView::is_valid)
            && self.undrawn.iter().all(MarkCut::is_valid)
    }

    /// Whether its views are drawn at the drawing's own marks.
    pub fn at_marks(&self) -> bool {
        self.views.iter().any(|v| v.mark.is_some())
    }

    /// The curves there are records of, whichever view they are in.
    pub fn curves(&self) -> impl Iterator<Item = &ModelCurve> {
        self.views.iter().flat_map(|v| &v.curves)
    }
}

impl ModelView {
    fn is_valid(&self) -> bool {
        self.at.is_finite()
            && self.scale.is_finite()
            && self.scale > 0.0
            && self.bounds.min.is_finite()
            && self.bounds.max.is_finite()
            && self.cut.is_none_or(f64::is_finite)
            && self.mark.is_some() == (self.side == MARK_SIDE)
            && self.mark.as_ref().is_none_or(MarkCut::is_valid)
            && self.curves.iter().all(|c| finite(&c.shape))
    }
}

/// Whether a shape has a size and a place.
fn finite(shape: &Shape) -> bool {
    let size = |r: f64| r.is_finite() && r > 0.0;
    match *shape {
        Shape::Point(_) => false,
        Shape::Line { a, b } => a.is_finite() && b.is_finite(),
        Shape::Circle { center, radius } => center.is_finite() && size(radius),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => center.is_finite() && size(radius) && start.is_finite() && sweep.is_finite(),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            center.is_finite()
                && major.is_finite()
                && size(major.length())
                && size(minor)
                && start.is_finite()
                && sweep.is_finite()
        }
        Shape::Bezier { p } => p.iter().all(|p| p.is_finite()),
    }
}
