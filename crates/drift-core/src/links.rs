//! Linked views (docs/linked-views-design.md): a drawing made against another part of the
//! drawing. A [`LinkedView`] says where its source is looked at from and where what it sees
//! is drawn; each [`Link`] in it keeps one guide, a thin construction line in the target,
//! where its source is. The guides are ordinary lines the links own ([`GuideMade`]) and the
//! drawing holds as constants ([`crate::Document::constants`]); the generator is
//! `drift_geom::links`.
//!
//! A source ([`LinkSource`]) is named by what lasts (sketch points and curves, openings,
//! offsets), never by the id of something generated, which a cut or a join changes.

use glam::DVec2;

use crate::document::EntityId;
use crate::drafting::AnnotationId;
use crate::offsets::OffsetId;
use crate::openings::{OpeningId, WallFace};
use crate::walls::Dir;

/// Stable identifier of a link, "y3".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub u32);

impl std::fmt::Display for LinkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "y{}", self.0)
    }
}

/// Stable identifier of a linked view, "z3".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkedViewId(pub u32);

impl std::fmt::Display for LinkedViewId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "z{}", self.0)
    }
}

/// One end of a linked view: an origin and the unit direction its guides are spaced along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewPlace {
    pub at: DVec2,
    pub along: DVec2,
}

impl ViewPlace {
    /// At `at`, along `along` made unit. None if it has no direction or isn't finite.
    pub fn new(at: DVec2, along: DVec2) -> Option<Self> {
        let place = Self {
            at,
            along: along.normalize_or_zero(),
        };
        place.is_valid().then_some(place)
    }

    /// Finite, with a unit direction.
    pub fn is_valid(&self) -> bool {
        self.at.is_finite() && (self.along.length() - 1.0).abs() <= 1e-9
    }
}

/// What a linked view sees, in its own terms: `s` along [`LinkedView::from`]'s direction and
/// `d` along the look, both from its origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRange {
    /// The near plane (0: through the mark, or on a section's cut line).
    pub near: f64,
    /// How far the far plane is beyond the near one.
    pub depth: f64,
    /// The crop along `s`: from, to.
    pub crop: [f64; 2],
}

impl ViewRange {
    /// The smallest depth or crop width a range may have (mm).
    pub const MIN: f64 = 1.0;

    /// The far plane.
    pub fn far(&self) -> f64 {
        self.near + self.depth
    }

    /// Finite, and deep and wide enough to see something.
    pub fn is_valid(&self) -> bool {
        // (A width typed as the smallest may come out a rounding error under it.)
        let enough = |x: f64| x.is_finite() && x >= Self::MIN - 1e-6;
        self.near.is_finite()
            && self.crop.iter().all(|x| x.is_finite())
            && enough(self.depth)
            && enough(self.crop[1] - self.crop[0])
    }
}

/// A linked view: where its source is looked at from, where it is drawn, and what it sees.
/// Its links share its places, so moving either end moves every guide it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkedView {
    /// The source end: the mark (or first point), and the looker's right.
    pub from: ViewPlace,
    /// The target end: where the source origin is drawn, and the way its right runs there.
    pub to: ViewPlace,
    /// Where a guide starts and ends, from the target's baseline along its left.
    pub reach: [f64; 2],
    /// The section or elevation mark it was made from.
    pub mark: Option<AnnotationId>,
    pub range: ViewRange,
    /// The range keeps guides of its own for what it sees.
    pub auto: bool,
}

impl LinkedView {
    pub fn is_valid(&self) -> bool {
        self.from.is_valid()
            && self.to.is_valid()
            && self.reach.iter().all(|x| x.is_finite())
            && self.reach[0] != self.reach[1]
            && self.range.is_valid()
    }

    /// The way the source is looked at.
    pub fn look(&self) -> DVec2 {
        self.from.along.perp()
    }

    /// Where `p`, a point of the source, is in the view's terms: `(s, d)`.
    pub fn local(&self, p: DVec2) -> DVec2 {
        let r = p - self.from.at;
        DVec2::new(r.dot(self.from.along), r.dot(self.look()))
    }

    /// Where the guide of a source at `p` starts and ends.
    pub fn guide_ends(&self, p: DVec2) -> [DVec2; 2] {
        let foot = self.to.at + self.local(p).x * self.to.along;
        self.reach.map(|r| foot + r * self.to.along.perp())
    }
}

/// What a guide follows, named by what lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkSource {
    /// A sketch point: a line's end, an arc's end or centre, a lone point.
    Point(EntityId),
    /// An opening's jamb `n` (0 where its cut starts, 1 where it ends) at a wall face.
    Jamb {
        opening: OpeningId,
        n: u8,
        face: WallFace,
    },
    /// A corner walls made.
    Corner(CornerAt),
    /// The edge of a circle, arc, ellipse or elliptical arc as its view sees it: the point
    /// of the curve furthest to the looker's right, or left.
    Edge { curve: EntityId, right: bool },
    /// A point an offset made: the one opposite its source chain's point `at`, where the
    /// piece leaving that point starts (`leaving`), or where the piece arriving there ends
    /// (one point unless the corner opened a gap).
    OffsetVertex {
        offset: OffsetId,
        at: EntityId,
        leaving: bool,
    },
}

/// A wall corner, as [`crate::CornerKey`] with its ends named by what lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CornerAt {
    /// Where end `a`'s counter-clockwise face meets end `b`'s clockwise one; `second`: the
    /// second point of a step or bevel between them.
    Pair {
        a: LastingEnd,
        b: LastingEnd,
        second: bool,
    },
    /// Where an end's counter-clockwise (`ccw`) or clockwise face stops on its own.
    Own { end: LastingEnd, ccw: bool },
    /// The node where seams between materials meet.
    Node(LastingEnd),
}

/// A wall's end at a node, as [`crate::EndKey`] by the centreline curve its segment is (a cut
/// changes wall ids and segment numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LastingEnd {
    pub curve: EntityId,
    pub at: LastingStation,
    pub dir: Dir,
}

/// Where a [`LastingEnd`] is along its curve, as [`crate::Station`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LastingStation {
    /// The segment's start, at that centreline point.
    Start(EntityId),
    /// The segment's end, at that centreline point.
    End(EntityId),
    /// Where a wall's end `n` (0: its start, 1: its end), at that centreline point, meets the
    /// segment in a T.
    Tee { point: EntityId, n: u8 },
    /// Where the segment crosses that centreline curve for the `n`th time.
    Cross { curve: EntityId, n: u8 },
}

impl LinkSource {
    /// Every sketch entity its name uses.
    pub fn entities(&self) -> Vec<EntityId> {
        // (One walk for reading and for renaming, so neither can miss an id.)
        let mut out = Vec::new();
        let mut source = *self;
        source.each_entity(&mut |id| out.push(*id));
        out
    }

    /// Name point `into` where it named `from` (the two were merged).
    pub(crate) fn replace_point(&mut self, from: EntityId, into: EntityId) {
        self.each_entity(&mut |id| {
            if *id == from {
                *id = into;
            }
        });
    }

    fn each_entity(&mut self, f: &mut dyn FnMut(&mut EntityId)) {
        match self {
            LinkSource::Point(id)
            | LinkSource::Edge { curve: id, .. }
            | LinkSource::OffsetVertex { at: id, .. } => f(id),
            LinkSource::Jamb { .. } => {}
            LinkSource::Corner(CornerAt::Pair { a, b, .. }) => {
                a.each_entity(f);
                b.each_entity(f);
            }
            LinkSource::Corner(CornerAt::Own { end, .. } | CornerAt::Node(end)) => {
                end.each_entity(f);
            }
        }
    }
}

impl LastingEnd {
    fn each_entity(&mut self, f: &mut dyn FnMut(&mut EntityId)) {
        f(&mut self.curve);
        match &mut self.at {
            LastingStation::Start(id)
            | LastingStation::End(id)
            | LastingStation::Tee { point: id, .. }
            | LastingStation::Cross { curve: id, .. } => f(id),
        }
    }
}

/// A source and the guide that follows it, in a view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    pub view: LinkedViewId,
    pub source: LinkSource,
    /// Made by its view's range, not picked by hand.
    pub auto: bool,
    /// Its guide, once made (`drift_geom::links`).
    pub made: Option<GuideMade>,
}

impl Link {
    /// A hand-picked link, with no guide yet.
    pub fn new(view: LinkedViewId, source: LinkSource) -> Self {
        Self {
            view,
            source,
            auto: false,
            made: None,
        }
    }
}

/// A guide: its line, and its points at the start and end of the view's reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideMade {
    pub line: EntityId,
    pub a: EntityId,
    pub b: EntityId,
}

impl GuideMade {
    /// The guide now that its line runs between `a` and `b`: an end it still has stays the end
    /// it was (the line may have been turned round), and the other is the new point.
    pub fn on(self, a: EntityId, b: EntityId) -> Self {
        let turned = self.a == b || self.b == a;
        let (a, b) = if turned { (b, a) } else { (a, b) };
        Self { a, b, ..self }
    }
}
