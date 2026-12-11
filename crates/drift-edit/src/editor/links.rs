//! Slice 0 of projected guides (docs/linked-views-design.md §8): a proof, never merged.
//!
//! A [`ProofLink`] projects one source (a sketch point, or an opening's jamb at a wall face)
//! onto a guide: a construction line square to the target direction `v`, through
//! `T + s v` where `s = (p - S) · u` (§3). The guide is ordinary geometry on a locked layer
//! ("Guides"), so the solver pins its points where [`Editor::follow_links`] last wrote them
//! and relations to it are usable (option A of the slice 0 critique: no change in drift-core
//! or drift-solver).
//!
//! The commit gains stages after walls and offsets ([`Editor::follow_links_staged`], §5.2):
//! follow the links whose sources moved, solve only the parts the moved guides hold, repeat
//! for links fed by those parts. A part that can't follow keeps its last shape and its unmet
//! relations are reported (decision 1); the source edit stands.
//!
//! The links live in the editor, not the document, for the proof: only guide and target
//! points change in a follow, and those are journalled, so undo is exact. `broken` and the
//! held relations are found again on every follow and after every undo and redo
//! ([`Editor::links_after_history`]). Undoing the step that made a link leaves the link
//! without its guide, and it is then skipped (slice 2 moves links into the document).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use drift_core::{
    Annotation, CornerKey, Dir, EndKey, Layer, LayerId, Offset, OffsetId, OpeningId, PieceKey,
    PointKey, Station, WallFace, WallId,
};

use super::*;

/// The name the locked layer guides are made on is given. The layer is known by its id
/// ([`Editor::guides_layer`]), never by this name: a user's own layer called this is theirs.
pub const GUIDES_LAYER: &str = "Projection guides";

/// What a guide follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinkSource {
    /// A sketch point (a line's end, an arc's centre, a lone point).
    Point(EntityId),
    /// An opening's jamb `n` (0 where its cut starts, 1 where it ends) at a wall face. Named
    /// by the opening, not by the generated point's id, so it survives joins and re-hosting.
    Jamb {
        opening: OpeningId,
        n: u8,
        face: WallFace,
    },
    /// A corner a wall made (a free end's corner, a corner at a face where walls meet),
    /// named by what lasts: its centreline curves and points, never the wall's id or a
    /// segment number, which a cut changes (design note §4).
    Corner(CornerAt),
    /// A silhouette edge of a circle, arc, ellipse or elliptical arc: the point of the curve
    /// furthest along `toward` (the link's `u` for the edge on the looker's right, `-u` for
    /// the left one), worked out from the curve on every follow. Not a point in the drawing:
    /// it follows the curve's centre, radius and sweep, and is gone (the guide breaks) when
    /// that point leaves an arc's sweep or the curve is gone.
    Edge { curve: EntityId, toward: DVec2 },
    /// A point an offset made, named by what lasts: the offset, the point of its source
    /// chain it stands opposite (a sketch point the chain runs through), and whether it is
    /// where the piece leaving that point starts or where the piece arriving there ends (one
    /// point unless the corner opened a gap). A cut or an edit of the source that rebuilds
    /// the offset keeps the name; when it no longer names a point the guide breaks.
    OffsetVertex {
        offset: OffsetId,
        at: EntityId,
        leaving: bool,
    },
}

/// A wall corner by lasting names: [`CornerKey`] with each end named by its centreline curve
/// and point instead of a wall id and segment number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerAt {
    /// Where end `a`'s counter-clockwise face meets end `b`'s clockwise face at a node
    /// (`CornerKey::Pair`); `second`: the second point of a step or bevel (`PairB`).
    Pair {
        a: LastingEnd,
        b: LastingEnd,
        second: bool,
    },
    /// Where an end's counter-clockwise (`ccw`) or clockwise face stops on its own: a free
    /// end's cap, a butt (`CornerKey::Own`).
    Own { end: LastingEnd, ccw: bool },
    /// The node where seams between materials meet (`CornerKey::Node`).
    Node(LastingEnd),
}

impl CornerAt {
    /// Whether it is a corner of a wall's end (a cap or a butt), not one between walls.
    pub fn is_end(&self) -> bool {
        matches!(self, CornerAt::Own { .. })
    }
}

/// A wall's end at a node, as [`drift_core::EndKey`] but by lasting names: the centreline
/// curve its segment is, where along it, and which way it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastingEnd {
    pub curve: EntityId,
    pub at: LastingStation,
    pub dir: Dir,
}

/// Where a [`LastingEnd`] is along its segment, as [`Station`] by lasting names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastingStation {
    /// The segment's start, at that centreline point.
    Start(EntityId),
    /// The segment's end, at that centreline point.
    End(EntityId),
    /// Where a wall's end `n` (0 its start, 1 its end), at that centreline point, meets the
    /// segment in a T.
    Tee { point: EntityId, n: u8 },
    /// Where the segment crosses another wall's segment (that segment's curve) for the
    /// `n`th time.
    Cross { curve: EntityId, n: u8 },
}

/// Every wall's centreline by curve and point, and every corner walls made, to turn corner
/// keys into lasting names and back. Cached by the drawing's make-up
/// ([`Editor::centre_index`]): it reads no position, so it stays warm through a drag.
#[derive(Default)]
pub(crate) struct CentreIndex {
    /// Each centreline curve: its wall, its segment number, and the points it starts and
    /// ends at in the run's direction.
    segs: HashMap<EntityId, (WallId, u16, EntityId, EntityId)>,
    /// Each open wall's two end points.
    ends: HashMap<WallId, [EntityId; 2]>,
    /// Each wall's curves in order.
    curves: HashMap<WallId, Vec<EntityId>>,
    /// Every corner point walls made, by key.
    made: HashMap<CornerKey, EntityId>,
    /// The key of each corner point walls made.
    key_of: HashMap<EntityId, CornerKey>,
}

impl CentreIndex {
    fn of(doc: &Document) -> Self {
        let mut out = Self::default();
        for (w, wall) in doc.walls() {
            for (k, id) in &wall.made.points {
                out.made.insert(*k, *id);
                out.key_of.insert(*id, *k);
            }
            let (Some(path), Ok((_, points, closed))) = (
                doc.path(wall.centre),
                drift_geom::walls::regen::centreline(doc, wall),
            ) else {
                continue;
            };
            let n = points.len();
            for (k, c) in path.curves.iter().enumerate() {
                if let (Some(&s), Some(&e)) = (points.get(k), points.get((k + 1) % n.max(1))) {
                    out.segs.insert(*c, (w, k as u16, s, e));
                }
            }
            if !closed && n >= 2 {
                out.ends.insert(w, [points[0], points[n - 1]]);
            }
            out.curves.insert(w, path.curves.clone());
        }
        out
    }

    /// An end's lasting names (None at a jamb: a jamb is named by its opening).
    fn lasting(&self, e: &EndKey) -> Option<LastingEnd> {
        let curve = *self.curves.get(&e.wall)?.get(usize::from(e.seg))?;
        let &(_, _, s, t) = self.segs.get(&curve)?;
        let at = match e.at {
            Station::SegStart => LastingStation::Start(s),
            Station::SegEnd => LastingStation::End(t),
            Station::Tee(w, n) => LastingStation::Tee {
                point: *self.ends.get(&w)?.get(usize::from(n))?,
                n,
            },
            Station::Cross(w, k, n) => LastingStation::Cross {
                curve: *self.curves.get(&w)?.get(usize::from(k))?,
                n,
            },
            Station::Jamb(..) => return None,
        };
        Some(LastingEnd {
            curve,
            at,
            dir: e.dir,
        })
    }

    /// The end lasting names give now, strictly: on the segment its curve is, at the
    /// station it names there (a segment's start or end only if the curve still starts or
    /// ends at that point). None if the curve is gone or no longer has it.
    fn end(&self, l: &LastingEnd) -> Option<EndKey> {
        let (wall, seg, s, t) = *self.segs.get(&l.curve)?;
        let at = match l.at {
            LastingStation::Start(p) => (s == p).then_some(Station::SegStart)?,
            LastingStation::End(p) => (t == p).then_some(Station::SegEnd)?,
            LastingStation::Tee { point, n } => {
                let at_end = |e: &[EntityId; 2], i: usize| e[i] == point;
                let other = self
                    .ends
                    .iter()
                    .find(|(_, e)| at_end(e, usize::from(n.min(1))))
                    .map(|(o, _)| (*o, n))
                    .or_else(|| {
                        self.ends.iter().find_map(|(o, e)| {
                            (0..2).find(|i| at_end(e, *i)).map(|i| (*o, i as u8))
                        })
                    })?;
                Station::Tee(other.0, other.1)
            }
            LastingStation::Cross { curve, n } => {
                let &(ow, ok, ..) = self.segs.get(&curve)?;
                Station::Cross(ow, ok, n)
            }
        };
        Some(EndKey {
            wall,
            seg,
            at,
            dir: l.dir,
        })
    }

    /// Whether end `e` is the end lasting names `l` give, loosely: in the wall the curve is
    /// in now, on any of its segments (a cut of the curve moves a station onto a new piece),
    /// at the same station by its points and curves, leaving the same way. Never in another
    /// wall: a corner of a wall that happens to sit at the point is another corner.
    fn loosely(&self, l: &LastingEnd, e: &EndKey) -> bool {
        let Some(&(wall, ..)) = self.segs.get(&l.curve) else {
            return false;
        };
        if e.wall != wall || e.dir != l.dir {
            return false;
        }
        let seg = self
            .curves
            .get(&e.wall)
            .and_then(|c| c.get(usize::from(e.seg)))
            .and_then(|c| self.segs.get(c));
        match (l.at, e.at) {
            (LastingStation::Start(p), Station::SegStart) => seg.is_some_and(|s| s.2 == p),
            (LastingStation::End(p), Station::SegEnd) => seg.is_some_and(|s| s.3 == p),
            (LastingStation::Tee { point, .. }, Station::Tee(w, i)) => self
                .ends
                .get(&w)
                .and_then(|e| e.get(usize::from(i)))
                .is_some_and(|p| *p == point),
            (LastingStation::Cross { curve, n }, Station::Cross(w, _, m)) => {
                n == m && self.segs.get(&curve).is_some_and(|s| s.0 == w)
            }
            _ => false,
        }
    }

    fn lasting_corner(&self, key: &CornerKey) -> Option<CornerAt> {
        Some(match key {
            CornerKey::Pair(a, b) | CornerKey::PairB(a, b) => CornerAt::Pair {
                a: self.lasting(a)?,
                b: self.lasting(b)?,
                second: matches!(key, CornerKey::PairB(..)),
            },
            CornerKey::Own(e, ccw) => CornerAt::Own {
                end: self.lasting(e)?,
                ccw: *ccw,
            },
            CornerKey::Node(e) => CornerAt::Node(self.lasting(e)?),
            CornerKey::Centre(..) => return None,
        })
    }

    /// The key lasting names give, strictly (see [`end`](Self::end)).
    fn key(&self, c: &CornerAt) -> Option<CornerKey> {
        Some(match c {
            CornerAt::Pair { a, b, second } => {
                let (a, b) = (self.end(a)?, self.end(b)?);
                if *second {
                    CornerKey::PairB(a, b)
                } else {
                    CornerKey::Pair(a, b)
                }
            }
            CornerAt::Own { end, ccw } => CornerKey::Own(self.end(end)?, *ccw),
            CornerAt::Node(e) => CornerKey::Node(self.end(e)?),
        })
    }

    /// Whether `key` is corner `c` loosely: the same kind of corner, its ends found
    /// [`loosely`](Self::loosely).
    fn same_corner(&self, c: &CornerAt, key: &CornerKey) -> bool {
        match (c, key) {
            (CornerAt::Pair { a, b, second }, CornerKey::Pair(x, y) | CornerKey::PairB(x, y)) => {
                *second == matches!(key, CornerKey::PairB(..))
                    && self.loosely(a, x)
                    && self.loosely(b, y)
            }
            (CornerAt::Own { end, ccw }, CornerKey::Own(e, k)) => ccw == k && self.loosely(end, e),
            (CornerAt::Node(l), CornerKey::Node(e)) => self.loosely(l, e),
            _ => false,
        }
    }

    /// Whether `key` ends the same face of the same wall end as corner `c`: a corner names
    /// where an end's face stops, so when a join changes how it stops (a free end's cap
    /// becomes a corner with the next wall, a T's corner becomes a butt when the stem's
    /// poché changes, and back), the face's new stop is the same corner. `Pair(a, b)` stops
    /// `a`'s counter-clockwise face and `b`'s clockwise face; `Own(e, ccw)` stops `e`'s face
    /// on that side.
    fn same_face_end(&self, c: &CornerAt, key: &CornerKey) -> bool {
        match (c, key) {
            (
                CornerAt::Pair {
                    a,
                    b,
                    second: false,
                },
                CornerKey::Own(e, ccw),
            ) => {
                if *ccw {
                    self.loosely(a, e)
                } else {
                    self.loosely(b, e)
                }
            }
            (CornerAt::Own { end, ccw }, CornerKey::Pair(x, y)) => {
                self.loosely(end, if *ccw { x } else { y })
            }
            _ => false,
        }
    }

    /// The one point that names `c` now: by its key; else by its key found loosely; else
    /// where the same face of the same wall end now stops. None when no point is, or when
    /// more than one could be (never a guess between corners).
    fn resolve(&self, c: &CornerAt) -> Option<EntityId> {
        if let Some(id) = self.key(c).and_then(|k| self.made.get(&k)) {
            return Some(*id);
        }
        let one = |keep: &dyn Fn(&CornerKey) -> bool| -> Option<Option<EntityId>> {
            let found: BTreeSet<EntityId> = self
                .made
                .iter()
                .filter(|(k, _)| keep(k))
                .map(|(_, id)| *id)
                .collect();
            match found.len() {
                0 => None,
                1 => Some(found.first().copied()),
                _ => Some(None),
            }
        };
        if let Some(found) = one(&|k| self.same_corner(c, k)) {
            return found;
        }
        one(&|k| self.same_face_end(c, k)).flatten()
    }
}

/// A guide's line and its two points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideMade {
    pub line: EntityId,
    pub a: EntityId,
    pub b: EntityId,
}

impl GuideMade {
    pub fn ids(&self) -> [EntityId; 3] {
        [self.line, self.a, self.b]
    }
}

/// A hand-made link with one guide (§3's two frames).
#[derive(Clone, Debug)]
pub struct ProofLink {
    pub source: LinkSource,
    /// The source frame: origin `S` and unit direction `u`.
    pub s_origin: DVec2,
    pub u: DVec2,
    /// The target frame: origin `T` and unit direction `v`.
    pub t_origin: DVec2,
    pub v: DVec2,
    /// How far the guide's two ends reach from the foot `T + s v`, along `v.perp()`.
    pub reach: [f64; 2],
    pub guide: GuideMade,
    /// The source is gone (an opening that no longer fits its wall, a deleted point): the
    /// guide stays where it was.
    pub broken: bool,
    /// The curve the pick was made on (a line's body, for its two ends), if any: what the
    /// Inspector names a point source by while that curve still has the point.
    pub on: Option<EntityId>,
    /// Made by its view's range (an automatic guide), not picked by hand.
    pub auto: bool,
    /// The linked view it belongs to ([`super::ProofView`]), if one was recorded.
    pub view: Option<u32>,
    /// An automatic guide its view no longer sees, kept (broken, where it was) because
    /// relations hold geometry on it: why. Found again after undo and redo.
    pub unseen: Option<super::view_range::Unseen>,
}

impl ProofLink {
    /// Where the guide's ends go for a source at `p` (§3).
    pub fn guide_ends(&self, p: DVec2) -> (DVec2, DVec2) {
        self.frame().guide_ends(p)
    }

    /// The link's two frames and reach.
    pub fn frame(&self) -> LinkFrame {
        LinkFrame {
            s_origin: self.s_origin,
            u: self.u,
            t_origin: self.t_origin,
            v: self.v,
            reach: self.reach,
        }
    }
}

/// A link's two frames and how far its guides reach, without a source: what the Project tool
/// previews guides with before it makes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkFrame {
    /// The source frame: origin `S` and unit direction `u`.
    pub s_origin: DVec2,
    pub u: DVec2,
    /// The target frame: origin `T` and unit direction `v`.
    pub t_origin: DVec2,
    pub v: DVec2,
    /// How far a guide's two ends reach from its foot `T + s v`, along `v.perp()`.
    pub reach: [f64; 2],
}

impl LinkFrame {
    /// Where a guide's ends go for a source at `p` (§3).
    pub fn guide_ends(&self, p: DVec2) -> (DVec2, DVec2) {
        let s = (p - self.s_origin).dot(self.u);
        let foot = self.t_origin + s * self.v;
        let across = self.v.perp();
        (foot + self.reach[0] * across, foot + self.reach[1] * across)
    }

    /// Where a source at `p` lands on the target's baseline (the line through `T` along `v`).
    pub fn foot(&self, p: DVec2) -> DVec2 {
        self.t_origin + (p - self.s_origin).dot(self.u) * self.v
    }

    /// The way the source is looked at: square to `u`, the looker's right (§3).
    pub fn look(&self) -> DVec2 {
        self.u.perp()
    }

    /// The same frame to the bit.
    pub fn same(&self, o: &LinkFrame) -> bool {
        same_bits(self.s_origin, o.s_origin)
            && same_bits(self.u, o.u)
            && same_bits(self.t_origin, o.t_origin)
            && same_bits(self.v, o.v)
            && self.reach[0].to_bits() == o.reach[0].to_bits()
            && self.reach[1].to_bits() == o.reach[1].to_bits()
    }
}

/// Where a Project starts from: the source origin `S`, the direction `u` the guides are
/// spaced along (the looker's right) and the way the source is looked at (`u.perp()`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectStart {
    pub s: DVec2,
    pub u: DVec2,
    pub look: DVec2,
}

impl ProjectStart {
    /// From two picked points: `u` along a to b, as a section's cut (None if they meet).
    pub fn two_point(a: DVec2, b: DVec2) -> Option<Self> {
        let d = b - a;
        let len = d.length();
        if !(len > 1e-9 && len.is_finite()) {
            return None;
        }
        let u = d / len;
        Some(Self {
            s: a,
            u,
            look: u.perp(),
        })
    }
}

/// A section or elevation mark's frame (§3): `u = -look.perp()`, a to b for a section (b to
/// a when flipped), the looker's right for an elevation. None for other annotations.
pub fn mark_frame(a: &Annotation) -> Option<ProjectStart> {
    match a {
        Annotation::Section { a, b, flip, .. } => {
            let len = a.distance(*b);
            if len < 1e-9 {
                return None;
            }
            let along = (*b - *a) / len;
            let look = along.perp() * if *flip { -1.0 } else { 1.0 };
            Some(ProjectStart {
                s: *a,
                u: -look.perp(),
                look,
            })
        }
        Annotation::Elevation { at, angle, .. } => {
            let look = DVec2::from_angle(angle.to_radians());
            Some(ProjectStart {
                s: *at,
                u: -look.perp(),
                look,
            })
        }
        _ => None,
    }
}

/// A guide's colour on the canvas: a muted teal, apart from the selection's orange.
pub fn guide_rgb(dark: bool) -> [u8; 3] {
    if dark {
        [0x5f, 0xb3, 0xab]
    } else {
        [0x1f, 0x7a, 0x74]
    }
}

/// The Project tool's frame (baseline, projection lines, band) on the canvas: the guide
/// colour faded about 70% of the way to the canvas (a preview would draw it at half), so a
/// guide lying on a frame edge, as a face's outer corners' guides do, stands out on it.
pub fn frame_rgb(dark: bool) -> [u8; 3] {
    if dark {
        [0x2d, 0x48, 0x46]
    } else {
        [0xb8, 0xd4, 0xd2]
    }
}

/// A broken guide's colour: the theme's error red (`theme::error_color`).
pub fn broken_guide_rgb(dark: bool) -> [u8; 3] {
    if dark {
        [0xff, 0x5d, 0x5d]
    } else {
        [0xc6, 0x28, 0x28]
    }
}

/// What a relation, dimension or join is refused with when it would tie a target held by
/// guides to the plan they come from (§5.3).
pub const TIES_PLAN: &str = "This would tie the plan to guides that come from it.";

/// Whether two points are the same to the bit.
fn same_bits(a: DVec2, b: DVec2) -> bool {
    a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
}

impl Editor {
    /// Make a link from `source` with frames `s` (origin, direction) and `t`, and its guide on
    /// the locked "Guides" layer, as one undo step ("Project"). The directions are made unit.
    pub fn add_proof_link(
        &mut self,
        source: LinkSource,
        s: (DVec2, DVec2),
        t: (DVec2, DVec2),
        reach: [f64; 2],
    ) -> Result<GuideMade, EditError> {
        let f = LinkFrame {
            s_origin: s.0,
            u: s.1,
            t_origin: t.0,
            v: t.1,
            reach,
        };
        let i = self.add_proof_links(&[source], f)?;
        Ok(self.links[i[0]].guide)
    }

    /// Make a link and its guide for each of `sources`, all with frame `f`, as one undo step
    /// ("Project"): a door's two jambs are one step. Returns the new links' indices.
    pub fn add_proof_links(
        &mut self,
        sources: &[LinkSource],
        f: LinkFrame,
    ) -> Result<Vec<usize>, EditError> {
        self.add_proof_links_on(sources, f, None)
    }

    /// [`add_proof_links`](Self::add_proof_links), picked on curve `on` (a line's body for
    /// its two ends): the Inspector names a point source by that curve, not by whichever
    /// curve sharing the point came first.
    pub fn add_proof_links_on(
        &mut self,
        sources: &[LinkSource],
        f: LinkFrame,
        on: Option<EntityId>,
    ) -> Result<Vec<usize>, EditError> {
        let f = LinkFrame {
            u: f.u.normalize_or_zero(),
            v: f.v.normalize_or_zero(),
            ..f
        };
        if f.u == DVec2::ZERO || f.v == DVec2::ZERO {
            return Err(EditError::Invalid("A link needs two directions".into()));
        }
        if sources.is_empty() {
            return Err(EditError::Invalid("Nothing to project".into()));
        }
        // Checked first: nothing is begun for a source that can't be.
        let mut ends = Vec::new();
        for source in sources {
            let p = self
                .source_pos(*source)
                .ok_or_else(|| EditError::Invalid("No such source".into()))?;
            // (Its guide would follow the view's own guides: a cycle.)
            if self.follows_view(*source, &f) {
                return Err(EditError::Invalid(
                    "it is drawn on this view's guides".into(),
                ));
            }
            // (The view range keeps a guide there already: a second would sit on it.)
            if self.auto_guide_at(&f, p) {
                return Err(EditError::Invalid(
                    "the view range has a guide there already".into(),
                ));
            }
            let (pa, pb) = f.guide_ends(p);
            if !(pa.is_finite() && pb.is_finite()) || pa == pb {
                return Err(EditError::Invalid("That guide can't be".into()));
            }
            ends.push((pa, pb));
        }
        let first = self.links.len();
        self.doc.begin();
        // (The view these guides go in is recorded with the first of them: one step.)
        let view = self.view_for_frame(&f);
        for (source, (pa, pb)) in sources.iter().zip(ends) {
            if let Err(e) = self.push_guide(*source, &f, (pa, pb), on, false, Some(view)) {
                self.doc.rollback();
                self.links.truncate(first);
                self.sync();
                return Err(EditError::Invalid(e));
            }
        }
        if !self.commit("Project") {
            self.links.truncate(first);
            return Err(EditError::Conflict);
        }
        Ok((first..self.links.len()).collect())
    }

    /// Make a guide for `source` with ends `ends` in frame `f` and its link, inside the open
    /// transaction: a construction line on the locked guides layer. Returns the link's index.
    pub(crate) fn push_guide(
        &mut self,
        source: LinkSource,
        f: &LinkFrame,
        (pa, pb): (DVec2, DVec2),
        on: Option<EntityId>,
        auto: bool,
        view: Option<u32>,
    ) -> Result<usize, String> {
        let layer = self.guides_layer_for_new();
        let a = self.doc.add_point(pa);
        let b = self.doc.add_point(pb);
        let line = self.doc.add_line(a, b).map_err(|e| e.to_string())?;
        self.doc.set_style(line, LineKind::Construction);
        for id in [line, a, b] {
            let _ = self.doc.set_entity_layer(id, layer);
        }
        self.links.push(ProofLink {
            source,
            s_origin: f.s_origin,
            u: f.u,
            t_origin: f.t_origin,
            v: f.v,
            reach: f.reach,
            guide: GuideMade { line, a, b },
            broken: false,
            on,
            auto,
            view,
            unseen: None,
        });
        Ok(self.links.len() - 1)
    }

    /// The links (for the tests and the proof's report).
    pub fn proof_links(&self) -> &[ProofLink] {
        &self.links
    }

    /// The relations the last staged commits left unmet in a target that couldn't follow
    /// (decision 1), as still found unmet.
    pub fn links_unmet(&self) -> &[ConstraintId] {
        &self.links_unmet
    }

    /// The locked layer guides go on (made, inside the open transaction, if there is none).
    /// Only a layer this editor made for guides is used, never one found by its name.
    pub(crate) fn guides_layer_for_new(&mut self) -> LayerId {
        if let Some(id) = self.guides_layer() {
            return id;
        }
        let id = self.doc.add_layer(Layer {
            locked: true,
            ..Layer::new(GUIDES_LAYER)
        });
        self.guides_layer_id = Some(id);
        id
    }

    /// The layer this editor makes guides on, if it is in the drawing: kept out of the Layers
    /// panel and the layer pickers, so it can't be unlocked or drawn on.
    pub fn guides_layer(&self) -> Option<LayerId> {
        self.guides_layer_id
            .filter(|id| self.doc.layer(*id).is_some())
    }

    /// Where a link's source is now, or None if it is gone.
    pub(crate) fn link_source_at(&self, link: &ProofLink) -> Option<DVec2> {
        self.source_pos(link.source)
    }

    /// Where a source is now, or None if it is gone.
    pub fn source_pos(&self, source: LinkSource) -> Option<DVec2> {
        match source {
            LinkSource::Edge { curve, toward } => curve_extreme(&self.doc, curve, toward),
            _ => self.doc.point(self.source_point(source)?).ok(),
        }
    }

    /// The point a source is now: the sketch point, the point a wall made at the jamb or
    /// corner, or the point an offset made. None for a silhouette edge, which is no point in
    /// the drawing (see [`source_entity`](Self::source_entity)).
    pub fn source_point(&self, source: LinkSource) -> Option<EntityId> {
        match source {
            LinkSource::Point(id) => self
                .doc
                .get(id)
                .is_some_and(|e| e.kind.is_point())
                .then_some(id),
            LinkSource::Jamb { opening, n, face } => self.jamb_point(opening, n, face),
            LinkSource::Corner(c) => self.corner_point(&c),
            LinkSource::Edge { .. } => None,
            LinkSource::OffsetVertex {
                offset,
                at,
                leaving,
            } => offset_vertex(&self.doc, offset, at, leaving),
        }
    }

    /// What stands for a source on the canvas (lit with its guides, framed by Zoom to
    /// source): its point, or a silhouette edge's curve while the edge is on it.
    pub fn source_entity(&self, source: LinkSource) -> Option<EntityId> {
        match source {
            LinkSource::Edge { curve, .. } => self.source_pos(source).map(|_| curve),
            _ => self.source_point(source),
        }
    }

    /// The entities a source's place comes from, as the solver sees them: the point, a
    /// silhouette edge's curve and its points, an offset's source curves and their points
    /// (and theirs, for an offset of an offset). A part holding one of these moves the
    /// source when it is solved. Empty for wall geometry (plan: never solved in a target).
    pub(crate) fn source_roots(&self, source: LinkSource) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut curves: Vec<EntityId> = Vec::new();
        match source {
            LinkSource::Point(id) => out.push(id),
            LinkSource::Jamb { .. } | LinkSource::Corner(_) => return out,
            LinkSource::Edge { curve, .. } => curves.push(curve),
            LinkSource::OffsetVertex { offset, at, .. } => {
                out.push(at);
                if let Some(o) = self.doc.offset(offset) {
                    curves.extend(o.source.iter().copied());
                }
            }
        }
        // (Through offsets of offsets, each offset once.)
        let mut seen: HashSet<OffsetId> = HashSet::new();
        while let Some(c) = curves.pop() {
            if out.contains(&c) {
                continue;
            }
            out.push(c);
            if let Some(e) = self.doc.get(c) {
                out.extend(e.kind.points());
            }
            for (x, o) in self.doc.offsets() {
                if o.made.curves.values().any(|m| *m == c) && seen.insert(x) {
                    curves.extend(o.source.iter().copied());
                }
            }
        }
        out
    }

    /// The walls' centrelines and corners by lasting names, made once per make-up of the
    /// drawing (a drag that moves points keeps it).
    pub(crate) fn centre_index(&self) -> Rc<CentreIndex> {
        let at = self.doc.make_up();
        if let Some((r, index)) = &*self.centre_index_cache.borrow()
            && *r == at
        {
            return index.clone();
        }
        let index = Rc::new(CentreIndex::of(&self.doc));
        *self.centre_index_cache.borrow_mut() = Some((at, index.clone()));
        index
    }

    /// The point a wall made at corner `c` now, if its lasting names still name one.
    fn corner_point(&self, c: &CornerAt) -> Option<EntityId> {
        if !self.doc.has_walls() {
            return None;
        }
        self.centre_index().resolve(c)
    }

    /// The wall corner source a point a wall made is (an arc piece's centre is its
    /// centreline arc's centre point); None for a point no lasting name can give back.
    pub(crate) fn wall_corner_source(&self, id: EntityId) -> Option<LinkSource> {
        if !self.doc.has_walls() {
            return None;
        }
        let index = self.centre_index();
        let key = *index.key_of.get(&id)?;
        if let CornerKey::Centre(cw, face) = key {
            let curve = *self.wall_curves(cw).get(usize::from(face.seg))?;
            return match self.doc.get(curve)?.kind {
                EntityKind::Arc { center, .. } => Some(LinkSource::Point(center)),
                _ => None,
            };
        }
        let c = index.lasting_corner(&key)?;
        // (Offered only if the names give this very point back.)
        (index.resolve(&c) == Some(id)).then_some(LinkSource::Corner(c))
    }

    /// The wall corner `c` is on now (for the Inspector).
    pub fn corner_wall(&self, c: &CornerAt) -> Option<WallId> {
        let id = self.corner_point(c)?;
        self.wall_of(id)
    }

    /// The sources a wall face (or end edge) under the pointer offers: its two ends, a
    /// corner or a jamb each, with where each is; those whose guides would coincide with
    /// `f` (the same `s` along `u`) give one. Empty for anything else.
    pub fn wall_face_sources(&self, curve: EntityId, f: &LinkFrame) -> Vec<(LinkSource, DVec2)> {
        if !self.is_wall_face(curve) {
            return Vec::new();
        }
        self.dedup_along(
            self.curve_end_points(curve).into_iter().filter_map(|p| {
                let s = self.point_source(p)?;
                Some((s, self.source_pos(s)?))
            }),
            f,
        )
    }

    /// The sources a wall's centreline curve offers, if it is showing: its two end points.
    pub fn centreline_sources(&self, curve: EntityId, f: &LinkFrame) -> Vec<(LinkSource, DVec2)> {
        if !matches!(
            self.build_at(curve),
            Some(crate::build::BuildHit::Wall {
                part: crate::build::WallPart::Centre,
                ..
            })
        ) || self.hidden_centrelines().contains(&curve)
        {
            return Vec::new();
        }
        self.dedup_along(
            self.curve_end_points(curve).into_iter().filter_map(|p| {
                let s = self.point_source(p)?;
                Some((s, self.source_pos(s)?))
            }),
            f,
        )
    }

    /// The sources a drawing curve under the pointer offers, as the view sees it: a line's or
    /// pen curve's two end points (the hovered segment's nodes, for a path); a circle's or
    /// ellipse's two silhouette edges (left, then right); an arc's or elliptical arc's
    /// silhouette edges where its sweep reaches them, else the end point that is furthest
    /// that way. Those whose guides would coincide in `f` give one. Empty for anything else,
    /// and for points no name can give back (a fitted offset curve's inner points).
    pub fn curve_sources(&self, curve: EntityId, f: &LinkFrame) -> Vec<(LinkSource, DVec2)> {
        let Some(kind) = self.doc.get(curve).map(|e| e.kind) else {
            return Vec::new();
        };
        let u = f.u.normalize_or_zero();
        let point = |p: EntityId| {
            let s = self.point_source(p)?;
            Some((s, self.source_pos(s)?))
        };
        let edge = |toward: DVec2| {
            let s = LinkSource::Edge { curve, toward };
            Some((s, self.source_pos(s)?))
        };
        let found: Vec<(LinkSource, DVec2)> = match kind {
            EntityKind::Line { a, b } | EntityKind::Bezier { a, b, .. } => {
                [a, b].into_iter().filter_map(point).collect()
            }
            EntityKind::Circle { .. } | EntityKind::Ellipse { .. } => {
                [-u, u].into_iter().filter_map(edge).collect()
            }
            EntityKind::Arc { start, end, .. } | EntityKind::EllipseArc { start, end, .. } => {
                [-u, u]
                    .into_iter()
                    .filter_map(|toward| {
                        // An extreme on an end (a quarter arc, a half arc, a door's swing) is
                        // that end, a point that lasts: an edge there would break on the
                        // least turn of the end inwards, though the end is still the extreme.
                        if let Some((s, q)) = edge(toward) {
                            let on_end = [start, end].into_iter().find(|p| {
                                self.doc
                                    .point(*p)
                                    .is_ok_and(|e| e.distance(q) <= drift_core::tolerance::NEAR)
                            });
                            return match on_end {
                                Some(p) => point(p),
                                None => Some((s, q)),
                            };
                        }
                        // (Its sweep stops short: the end furthest that way is the edge.)
                        let along = |p: EntityId| {
                            self.doc
                                .point(p)
                                .map_or(f64::NEG_INFINITY, |q| q.dot(toward))
                        };
                        point(if along(start) >= along(end) {
                            start
                        } else {
                            end
                        })
                    })
                    .collect()
            }
            EntityKind::Point(_) => Vec::new(),
        };
        self.dedup_along(found.into_iter(), f)
    }

    /// Whether `id` is a wall's face or end edge (what a face pick takes both ends of).
    pub fn is_wall_face(&self, id: EntityId) -> bool {
        matches!(
            self.build_at(id),
            Some(crate::build::BuildHit::Wall {
                part: crate::build::WallPart::Face | crate::build::WallPart::End,
                ..
            })
        )
    }

    /// A line's or arc's two end points.
    pub fn curve_end_points(&self, curve: EntityId) -> Vec<EntityId> {
        match self.doc.get(curve).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => vec![a, b],
            Some(EntityKind::Arc { start, end, .. }) => vec![start, end],
            _ => Vec::new(),
        }
    }

    /// `sources` without those whose guides in `f` would lie on an earlier one's.
    fn dedup_along(
        &self,
        sources: impl Iterator<Item = (LinkSource, DVec2)>,
        f: &LinkFrame,
    ) -> Vec<(LinkSource, DVec2)> {
        let u = f.u.normalize_or_zero();
        let mut out: Vec<(LinkSource, DVec2)> = Vec::new();
        for (s, p) in sources {
            let along = (p - f.s_origin).dot(u);
            if !out
                .iter()
                .any(|(q, at)| *q == s || ((*at - f.s_origin).dot(u) - along).abs() <= SAME_S)
            {
                out.push((s, p));
            }
        }
        out
    }

    /// The point the wall made at an opening's jamb `n` on `face`.
    fn jamb_point(&self, opening: OpeningId, n: u8, face: WallFace) -> Option<EntityId> {
        // (`Gen::end`: jamb 0 leaves back along its segment, so its counter-clockwise
        // face is the right one; jamb 1 leaves forward, its counter-clockwise face the
        // left one.)
        let want_ccw = matches!((n, face), (0, WallFace::Right) | (1, WallFace::Left));
        let wall = self.doc.wall(self.doc.opening(opening)?.wall)?;
        wall.made.points.iter().find_map(|(k, id)| match k {
            CornerKey::Own(e, ccw) if e.at == Station::Jamb(opening, n) && *ccw == want_ccw => {
                Some(*id)
            }
            _ => None,
        })
    }

    /// Put every guide at its formula: points written only where their bits differ. A link
    /// whose source is gone is marked broken and its guide left where it is. Returns the
    /// guide lines that moved.
    pub(crate) fn follow_links(&mut self) -> Vec<EntityId> {
        let mut moved = Vec::new();
        for i in 0..self.links.len() {
            let g = self.links[i].guide;
            if !g.ids().iter().all(|id| self.doc.contains(*id)) {
                continue;
            }
            // (An automatic guide its view no longer sees stays where it is.)
            if self.links[i].unseen.is_some() {
                self.links[i].broken = true;
                continue;
            }
            let Some(p) = self.link_source_at(&self.links[i]) else {
                self.links[i].broken = true;
                continue;
            };
            let (ea, eb) = self.links[i].guide_ends(p);
            if !(ea.is_finite() && eb.is_finite()) {
                self.links[i].broken = true;
                continue;
            }
            self.links[i].broken = false;
            let mut any = false;
            for (id, want) in [(g.a, ea), (g.b, eb)] {
                if self.doc.point(id).is_ok_and(|now| !same_bits(now, want)) {
                    let _ = self.doc.set_point(id, want);
                    any = true;
                }
            }
            if any {
                moved.push(g.line);
            }
        }
        moved
    }

    /// Every guide's entities.
    pub(crate) fn guide_ids(&self) -> HashSet<EntityId> {
        self.links.iter().flat_map(|l| l.guide.ids()).collect()
    }

    /// What a target part must never hold (the critique's F): anything of a wall (its
    /// centreline, what it and its openings made, and offsets of those). A part holding one
    /// would let the target's solve move the plan. (A link's source point is refused only in
    /// the part that holds that link's own guide, a cycle: see [`Self::feeds_itself`]. A
    /// part holding the source of another link is a chain, and that link follows in the next
    /// round, §5.2 stage 5.) An offset of the user's own curves isn't plan: an offset drawn
    /// in the linked view (a ceiling from its floor) is part of the view.
    fn plan_entities(&self) -> HashSet<EntityId> {
        let mut out: HashSet<EntityId> = self
            .doc
            .walls()
            .flat_map(|(_, w)| w.made.entities())
            .chain(self.doc.openings().flat_map(|(_, o)| o.made.entities()))
            .collect();
        for (_, w) in self.doc.walls() {
            if let Some(path) = self.doc.path(w.centre) {
                out.extend(path.curves.iter().copied());
                out.extend(self.doc.defining_points(path.curves.iter().copied()));
            }
        }
        // Offsets of the plan are plan too (and offsets of those).
        loop {
            let mut grew = false;
            for (_, o) in self.doc.offsets() {
                if o.source.iter().any(|c| out.contains(c)) {
                    for e in o.made.entities() {
                        grew |= out.insert(e);
                    }
                }
            }
            if !grew {
                break;
            }
        }
        out
    }

    /// Whether `scope` holds both a link's guide and that link's source point: solving it
    /// could move the source, and with it the guide it is solved against. (Longer cycles,
    /// through other parts, are caught by the round cap of
    /// [`follow_links_staged`](Self::follow_links_staged); the full walk of §5.3 is slice 3.)
    ///
    /// A source's place may come through a curve (a silhouette edge) or an offset (an
    /// offset's point follows its source chain): the part holds the source when it holds
    /// any of [`source_roots`](Self::source_roots). (Wall geometry is plan: a part holding
    /// it is refused anyway.)
    fn feeds_itself(&self, scope: &HashSet<EntityId>) -> bool {
        self.links.iter().any(|l| {
            scope.contains(&l.guide.line)
                && self
                    .source_roots(l.source)
                    .iter()
                    .any(|e| scope.contains(e))
        })
    }

    /// Each live guide's frame and the solver part its line is in (what follows that
    /// guide), made once per make-up of the drawing.
    fn guide_held(&self) -> Rc<Vec<(LinkFrame, HashSet<EntityId>)>> {
        let key = (self.doc.make_up(), self.links.len());
        if let Some((k, held)) = &*self.guide_held_cache.borrow()
            && *k == key
        {
            return held.clone();
        }
        let lines: Vec<(LinkFrame, EntityId)> = self
            .live_links()
            .map(|(_, l)| (l.frame(), l.guide.line))
            .collect();
        let mut out: Vec<(LinkFrame, HashSet<EntityId>)> = Vec::new();
        if !lines.is_empty() {
            let lowering = self.lowering();
            let parts = drift_solver::connected_parts_with(
                &self.doc,
                lines.iter().map(|(_, l)| *l),
                lowering.as_deref(),
            );
            for (f, line) in &lines {
                let Some(part) = parts.iter().find(|p| p.contains(line)) else {
                    continue;
                };
                // (A guide nothing is drawn against holds only itself.)
                let part: HashSet<EntityId> = part.iter().copied().collect();
                match out.iter_mut().find(|(g, _)| g.same(f)) {
                    Some((_, held)) => held.extend(part),
                    None => out.push((*f, part)),
                }
            }
        }
        let out = Rc::new(out);
        *self.guide_held_cache.borrow_mut() = Some((key, out.clone()));
        out
    }

    /// Whether `source` follows a guide of frame `f` (it, or what it comes from, is in a
    /// part a guide of that view holds, directly or through an offset): projecting it into
    /// that view would feed the view's guides from themselves.
    pub fn follows_view(&self, source: LinkSource, f: &LinkFrame) -> bool {
        if self.links.is_empty() {
            return false;
        }
        let fed = self.view_fed(f);
        self.source_roots(source).iter().any(|e| fed.contains(e))
    }

    /// What a source of frame `f` must not come from (see [`Self::follows_view`]): the view's
    /// own guides, and what the parts they hold hold (other views' guides left out). Found
    /// once, to test many sources against.
    pub(crate) fn view_fed(&self, f: &LinkFrame) -> HashSet<EntityId> {
        let mut fed: HashSet<EntityId> = HashSet::new();
        if self.links.is_empty() {
            return fed;
        }
        for (_, l) in self.live_links().filter(|(_, l)| l.frame().same(f)) {
            fed.extend(l.guide.ids());
        }
        let held = self.guide_held();
        if let Some((_, part)) = held.iter().find(|(g, _)| g.same(f)) {
            let guides = self.guide_ids();
            fed.extend(part.iter().filter(|e| !guides.contains(e)));
        }
        fed
    }

    /// The commit's link stages (§5.2, stages 3 to 5), inside the open transaction, after the
    /// walls and offsets have followed: follow the links, solve only the parts that the
    /// moved guides hold, each judged against its own start, and again for links fed by those
    /// parts, until no guide moves. Never rolls back: a part that can't follow is put back
    /// as it was and its unmet relations reported (decision 1). Returns what to tell, once
    /// the held relations are pruned ([`Self::tell_links`]).
    pub(super) fn follow_links_staged(&mut self) -> LinksTold {
        let rounds = self.links.len();
        let was_broken: Vec<bool> = self.links.iter().map(|l| l.broken).collect();
        // (Every failure is told: a later part's doesn't hide an earlier one's.)
        let (mut refused, mut cycle) = (0usize, false);
        let mut held_now = false;
        for round in 0..=rounds {
            let moved = self.follow_links();
            if moved.is_empty() {
                break;
            }
            if round == rounds {
                cycle = true;
                break;
            }
            let lowering = self.lowering();
            let parts = drift_solver::connected_parts_with(
                &self.doc,
                moved.iter().copied(),
                lowering.as_deref(),
            );
            let guides = self.guide_ids();
            let plan = self.plan_entities();
            for part in parts {
                let scope: HashSet<EntityId> = part.into_iter().collect();
                // (Unmet relations a part was held with are judged again with it.)
                self.links_unmet.retain(|c| {
                    self.doc
                        .constraint(*c)
                        .is_some_and(|k| !k.entities().any(|e| scope.contains(&e)))
                });
                if scope.iter().any(|e| plan.contains(e)) || self.feeds_itself(&scope) {
                    // Refused, never solved: the target would move its own source.
                    self.links_refused += 1;
                    refused += 1;
                    continue;
                }
                let reasons = drift_solver::solve_reasons_with(
                    &self.doc,
                    &scope,
                    lowering.as_deref(),
                    |_| false,
                );
                if reasons.iter().all(|id| guides.contains(id)) {
                    // A guide nothing is drawn against.
                    continue;
                }
                // (After the guides moved: what is restored keeps them where they are.)
                let start = self.geometry_of(&scope);
                let report = self.solve_commit_in(Rc::new(scope.clone()));
                // (A guide is a constant: a solve that moved one (a merge relation on it,
                // whose group the solver fixes at its first pin and not at the guide's: the
                // cid-0 skip, until slice 1) didn't solve this part.)
                let moved_a_guide = start.points.iter().any(|(id, p)| {
                    guides.contains(id) && self.doc.point(*id).is_ok_and(|now| !same_bits(now, *p))
                });
                if moved_a_guide {
                    self.links_guides_moved += 1;
                }
                if !report.converged || report.unwritten || moved_a_guide {
                    self.restore_geometry(&start);
                    let mut unmet: Vec<ConstraintId> = report.conflicts.clone();
                    if unmet.is_empty() {
                        // (A failure naming nothing: the part's relations, as found unmet.)
                        let found =
                            drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
                        unmet = self
                            .doc
                            .constraints()
                            .filter(|(id, c)| {
                                found.contains(id) && c.entities().any(|e| scope.contains(&e))
                            })
                            .map(|(id, _)| id)
                            .collect();
                    }
                    for c in unmet {
                        if !self.links_unmet.contains(&c) {
                            self.links_unmet.push(c);
                        }
                    }
                    held_now = true;
                }
            }
            self.refresh_driven();
            // (A target's curve may be an offset's source. Walls can't be drawn against
            // guides yet (#313), so they needn't follow again.)
            if self.doc.has_offsets() {
                self.follow_offsets();
            }
        }
        // Guides whose source this edit took away (§6: the notice gives the number).
        let broke: Vec<usize> = self
            .links
            .iter()
            .zip(was_broken)
            .enumerate()
            .filter(|(_, (l, was))| {
                l.broken
                    && !was
                    && l.unseen.is_none()
                    && l.guide.ids().iter().all(|id| self.doc.contains(*id))
            })
            .map(|(i, _)| i)
            .collect();
        // (Those whose arc is still there but no longer reaches the edge are told so.)
        let off_arc = broke.iter().filter(|i| self.edge_off_curve(**i)).count();
        LinksTold {
            broke: broke.len() - off_arc,
            off_arc,
            held: held_now,
            refused,
            cycle,
        }
    }

    /// Tell what a commit's link stages did, after [`Self::prune_links_unmet`]: the held
    /// count is the one the status bar's pill shows.
    pub(super) fn tell_links(&mut self, t: LinksTold) {
        let mut told = Vec::new();
        if t.broke > 0 {
            told.push(if t.broke == 1 {
                "1 guide broken: its source is gone".to_owned()
            } else {
                format!("{} guides broken: their sources are gone", t.broke)
            });
        }
        if t.off_arc > 0 {
            told.push(if t.off_arc == 1 {
                "1 guide broken: its arc no longer reaches that edge".to_owned()
            } else {
                format!(
                    "{} guides broken: their arcs no longer reach those edges",
                    t.off_arc
                )
            });
        }
        let unmet = self.links_unmet.len();
        if t.held && unmet > 0 {
            told.push(format!(
                "A linked view can't follow: {unmet} relation{} unmet",
                if unmet == 1 { "" } else { "s" }
            ));
        }
        if t.refused > 0 {
            told.push(format!(
                "{} linked view{} tied to the plan {} guides come from: not solved",
                t.refused,
                if t.refused == 1 { " is" } else { "s are" },
                if t.refused == 1 { "its" } else { "their" }
            ));
        }
        if t.cycle {
            told.push("Links go round in a cycle: some guides are stale".into());
        }
        if !told.is_empty() {
            self.out.notice = Some(told.join(". "));
        }
    }

    /// Whether every one of `conflicts` lies in a part held by guides that can't follow (the
    /// held pill then says it all; a second "conflicting" pill would count the same thing).
    pub fn conflicts_all_held(&self, conflicts: &[ConstraintId]) -> bool {
        if self.links_unmet.is_empty() || conflicts.is_empty() {
            return false;
        }
        let lowering = self.lowering();
        let seeds: Vec<EntityId> = self
            .links_unmet
            .iter()
            .filter_map(|c| self.doc.constraint(*c))
            .flat_map(|c| c.entities().collect::<Vec<_>>())
            .collect();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, seeds, lowering.as_deref())
                .into_iter()
                .flatten()
                .collect();
        conflicts.iter().all(|c| {
            self.doc
                .constraint(*c)
                .is_some_and(|k| k.entities().any(|e| held.contains(&e)))
        })
    }

    /// At the end of a commit that stands: drop the held relations that are met now (the edit
    /// removed, changed or met them), so the target is no longer held.
    pub(super) fn prune_links_unmet(&mut self) {
        if self.links_unmet.is_empty() {
            return;
        }
        let lowering = self.lowering();
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        self.links_unmet
            .retain(|c| found.contains(c) && self.doc.constraint(*c).is_some());
    }

    /// After an undo or a redo: the links' state as the drawing now has it. `broken` where the
    /// source is gone; held, the unmet relations of the parts the guides hold (what a staged
    /// commit leaves held, found again from the geometry, so an undo of the edit that held a
    /// target frees it and a redo holds it again).
    pub(super) fn links_after_history(&mut self) {
        // (Which automatic guides their views no longer see, as the drawing now has it.)
        self.refresh_unseen();
        let mut lines = Vec::new();
        for i in 0..self.links.len() {
            let g = self.links[i].guide;
            if !g.ids().iter().all(|id| self.doc.contains(*id)) {
                continue;
            }
            let ends = self
                .link_source_at(&self.links[i])
                .map(|p| self.links[i].guide_ends(p));
            self.links[i].broken = self.links[i].unseen.is_some()
                || !ends.is_some_and(|(a, b)| a.is_finite() && b.is_finite());
            lines.push(g.line);
        }
        self.links_unmet.clear();
        if lines.is_empty() {
            return;
        }
        let lowering = self.lowering();
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        if found.is_empty() {
            return;
        }
        let plan = self.plan_entities();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, lines, lowering.as_deref())
                .into_iter()
                .filter(|part| !part.iter().any(|e| plan.contains(e)))
                .flatten()
                .collect();
        self.links_unmet = self
            .doc
            .constraints()
            .filter(|(id, c)| found.contains(id) && c.entities().any(|e| held.contains(&e)))
            .map(|(id, _)| id)
            .collect();
    }

    /// The scope an edit's whole-drawing solve takes while a target is held (decision 1):
    /// everything but the parts holding relations a staged commit left unmet, unless the
    /// open transaction touched them (an edit of the target itself solves it). None for the
    /// whole drawing. (The rest is closed: a held part reaches the plan only through its
    /// guides, which are relations to constants, and the parts are whole components.)
    pub(super) fn held_out_scope(&mut self) -> Option<Rc<HashSet<EntityId>>> {
        if self.links_unmet.is_empty() {
            return None;
        }
        let lowering = self.lowering();
        // Held while still unmet: the edit may have met them. (Only read here: the list is
        // pruned when a commit stands, so an edit rolled back leaves it as it was.)
        let found = drift_solver::unmet_with(&self.doc, LINK_SLACK, lowering.as_deref());
        let seeds: Vec<EntityId> = self
            .links_unmet
            .iter()
            .filter(|c| found.contains(c))
            .filter_map(|c| self.doc.constraint(*c))
            .flat_map(|c| c.entities().collect::<Vec<_>>())
            .collect();
        if seeds.is_empty() {
            return None;
        }
        // Touched: an entity the edit moved, added or removed, or one a relation it added,
        // removed or changed names (deleting the relation in the way, or typing a value the
        // target can meet, solves the target again).
        let touched: HashSet<EntityId> = self
            .doc
            .entities_touched_in_transaction()
            .into_iter()
            .chain(self.doc.constraint_entities_touched_in_transaction())
            .collect();
        let guides = self.guide_ids();
        let held: HashSet<EntityId> =
            drift_solver::connected_parts_with(&self.doc, seeds, lowering.as_deref())
                .into_iter()
                // (A guide moved by this commit's follow isn't the target being edited.)
                .filter(|part| {
                    !part
                        .iter()
                        .any(|e| touched.contains(e) && !guides.contains(e))
                })
                .flatten()
                .collect();
        if held.is_empty() {
            return None;
        }
        Some(Rc::new(
            self.doc
                .iter()
                .map(|(id, _)| id)
                .filter(|id| !held.contains(id))
                .collect(),
        ))
    }
}

/// What a commit's link stages found, to tell once the held relations are pruned.
pub(super) struct LinksTold {
    broke: usize,
    off_arc: usize,
    held: bool,
    refused: usize,
    cycle: bool,
}

/// How far off a relation may be and still count as met, when the proof looks for unmet ones
/// (as `drag_props` judges them).
const LINK_SLACK: f64 = 1e-8;

/// How near two sources' places along `u` are for their guides to be one (a face seen end on).
const SAME_S: f64 = 1e-6;

/// How far the source reaches along the Project frame, for placing the linked drawing: the
/// span of its points along `u` (with the points at each end) and along `look`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanExtent {
    /// The points furthest back and furthest on along `u`.
    pub first: DVec2,
    pub last: DVec2,
    /// The span along `look`, from `S`.
    pub near: f64,
    pub far: f64,
}

impl PlanExtent {
    /// How deep the source is along `look` (at least `min`).
    pub fn depth(&self, min: f64) -> f64 {
        (self.far - self.near).max(min)
    }
}

impl Editor {
    /// The links whose guides are in the drawing (a link whose making was undone isn't).
    pub fn live_links(&self) -> impl Iterator<Item = (usize, &ProofLink)> {
        self.links
            .iter()
            .enumerate()
            .filter(|(_, l)| l.guide.ids().iter().all(|id| self.doc.contains(*id)))
    }

    /// Where link `i`'s source is now.
    pub fn link_source_pos(&self, i: usize) -> Option<DVec2> {
        self.source_pos(self.links.get(i)?.source)
    }

    /// What stands for link `i`'s source now: a sketch point, a jamb's, corner's or offset's
    /// generated point, or a silhouette edge's curve.
    pub fn link_source_id(&self, i: usize) -> Option<EntityId> {
        self.source_entity(self.links.get(i)?.source)
    }

    /// An opening's four jamb sources (jambs 0 and 1 at each face), with where each is.
    pub fn jamb_sources(&self, o: OpeningId) -> Vec<(LinkSource, DVec2)> {
        let mut out = Vec::new();
        for face in [WallFace::Left, WallFace::Right] {
            for n in [0u8, 1] {
                let source = LinkSource::Jamb {
                    opening: o,
                    n,
                    face,
                };
                if let Some(p) = self.source_pos(source) {
                    out.push((source, p));
                }
            }
        }
        out
    }

    /// The source a point under the pointer is: an opening's jamb if a wall made it there, a
    /// wall's corner for its other corners, a sketch point if it is one; None for other
    /// generated points (an opening's symbol, an offset's handles and fitted points). An
    /// offset's point at a corner or end of its chain is named by the offset.
    pub fn point_source(&self, id: EntityId) -> Option<LinkSource> {
        let at = self.doc.point(id).ok()?;
        if self.opening_of(id).is_none() && !self.doc.generated_entities().contains(&id) {
            return Some(LinkSource::Point(id));
        }
        // An offset's point, by the offset and the source point it stands opposite.
        if self.doc.has_offsets()
            && self
                .doc
                .offsets()
                .any(|(_, o)| o.made.points.values().any(|p| *p == id))
        {
            return offset_vertex_name(&self.doc, id);
        }
        // (A wall's point at a jamb and the opening's own point there are two points in one
        // place: either is the jamb.)
        let openings: Vec<OpeningId> = self.doc.openings().map(|(o, _)| o).collect();
        openings
            .into_iter()
            .find_map(|o| {
                self.jamb_sources(o)
                    .into_iter()
                    .find(|(_, p)| p.distance(at) <= drift_core::tolerance::NEAR)
                    .map(|(s, _)| s)
            })
            .or_else(|| self.wall_corner_source(id))
    }

    /// The two jambs of opening `o` a Project of a whole door takes (decision 6): those on the
    /// face the looker sees (whose outward side faces against `look`), else, with no `look`,
    /// those on the face nearer `near`.
    pub fn door_jambs(
        &self,
        o: OpeningId,
        look: Option<DVec2>,
        near: DVec2,
    ) -> Vec<(LinkSource, DVec2)> {
        let all = self.jamb_sources(o);
        let face_of = |f: WallFace| -> Vec<(LinkSource, DVec2)> {
            all.iter()
                .copied()
                .filter(|(s, _)| matches!(s, LinkSource::Jamb { face, .. } if *face == f))
                .collect()
        };
        let (left, right) = (face_of(WallFace::Left), face_of(WallFace::Right));
        let mid = |v: &[(LinkSource, DVec2)]| -> Option<DVec2> {
            (!v.is_empty()).then(|| v.iter().map(|(_, p)| *p).sum::<DVec2>() / v.len() as f64)
        };
        let (Some(ml), Some(mr)) = (mid(&left), mid(&right)) else {
            return if left.is_empty() { right } else { left };
        };
        let take_left = match look {
            // The left face's outward side runs from the right face to it.
            Some(look) if (ml - mr).dot(look).abs() > 1e-9 => (ml - mr).dot(look) < 0.0,
            _ => ml.distance(near) <= mr.distance(near),
        };
        if take_left { left } else { right }
    }

    /// The live link whose guide `id` is (its line or either end).
    pub fn guide_link(&self, id: EntityId) -> Option<usize> {
        self.live_links()
            .find(|(_, l)| l.guide.ids().contains(&id))
            .map(|(i, _)| i)
    }

    /// Whether link `i` is a silhouette edge whose curve is still there but no longer
    /// reaches the edge (an arc's sweep turned off it).
    fn edge_off_curve(&self, i: usize) -> bool {
        self.links.get(i).is_some_and(|l| {
            matches!(l.source, LinkSource::Edge { curve, .. }
                if self.doc.get(curve).is_some_and(|e| !e.kind.is_point()))
                && self.source_pos(l.source).is_none()
        })
    }

    /// Why link `i` is broken, for the Inspector, the pill and Zoom to source: "its source is
    /// gone", or "its arc no longer reaches this edge" while the arc is still there.
    pub fn link_broken_why(&self, i: usize) -> &'static str {
        if let Some(l) = self.links.get(i)
            && let Some(u) = l.unseen
        {
            return u.why(matches!(
                l.source,
                LinkSource::Corner(_) | LinkSource::Jamb { .. }
            ));
        }
        if self.edge_off_curve(i) {
            "its arc no longer reaches this edge"
        } else {
            "its source is gone"
        }
    }

    /// The live links that are broken (their source is gone).
    pub fn broken_guides(&self) -> Vec<usize> {
        self.live_links()
            .filter(|(_, l)| l.broken)
            .map(|(i, _)| i)
            .collect()
    }

    /// What lights up with `ids` (hovered or picked): a guide's source (a silhouette edge's
    /// curve), a source's guides, an opening's jamb guides, the guides of a wall face's or a
    /// drawing curve's two ends, and a curve's edge guides.
    pub fn link_partners(&self, ids: impl IntoIterator<Item = EntityId>) -> BTreeSet<EntityId> {
        let mut out = BTreeSet::new();
        if self.links.is_empty() {
            return out;
        }
        let live: Vec<(usize, &ProofLink)> = self.live_links().collect();
        let sources: Vec<Option<EntityId>> = live
            .iter()
            .map(|(_, l)| self.source_entity(l.source))
            .collect();
        let guides = self.guide_ids();
        for id in ids {
            let opening = self.opening_of(id);
            // (A wall's face, or a drawing curve: not a guide, nor the rest of a wall.)
            let face_ends: Vec<EntityId> = if guides.contains(&id) {
                Vec::new()
            } else if self.is_wall_face(id)
                || (self.wall_of(id).is_none() && self.opening_of(id).is_none())
            {
                self.doc
                    .get(id)
                    .and_then(|e| e.kind.ends())
                    .map(Vec::from)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            for ((_, l), source) in live.iter().zip(&sources) {
                if l.guide.ids().contains(&id) {
                    out.extend(*source);
                } else if *source == Some(id)
                    || source.is_some_and(|s| face_ends.contains(&s))
                    || matches!(l.source, LinkSource::Jamb { opening: o, .. } if Some(o) == opening)
                {
                    out.insert(l.guide.line);
                }
            }
        }
        out
    }

    /// Take link `i`'s guide out as one undo step ("Remove guide"): relations drawn on it go
    /// with it (decision 5). The link stays, without its guide, so undo brings both back.
    pub fn remove_guide(&mut self, i: usize) -> bool {
        self.remove_guides(&[i]) == 1
    }

    /// Take the guides of links `of` out as one undo step ("Remove guide"), with the
    /// relations drawn on them. Returns how many went (0: none was live, or the edit failed).
    pub fn remove_guides(&mut self, of: &[usize]) -> usize {
        // (A guide its view's range makes, and still sees, would come back on the next edit:
        // it is refused, and the range or the view's Automatic guides is what to change.)
        let kept: Vec<usize> = of
            .iter()
            .copied()
            .filter(|i| !self.auto_guide_wanted(*i))
            .collect();
        if kept.len() < of.len() {
            self.out.notice = Some(
                "A guide the view range makes can't be removed: change the range, or turn the \
                 view's Automatic guides off"
                    .into(),
            );
        }
        let ids: Vec<EntityId> = kept
            .iter()
            .filter_map(|i| self.links.get(*i))
            .map(|l| l.guide.ids())
            .filter(|ids| ids.iter().all(|id| self.doc.contains(*id)))
            .flatten()
            .collect();
        if ids.is_empty() {
            return 0;
        }
        let n = ids.len() / 3;
        self.doc.begin();
        self.doc.delete(ids);
        if self.commit(if n == 1 {
            "Remove guide"
        } else {
            "Remove guides"
        }) {
            n
        } else {
            0
        }
    }

    /// The span of the source's points along `start`'s frame (guides and points on no curve
    /// but guides left out), and of its circles', arcs' and ellipses' silhouette edges both
    /// ways (a circle reaches past its centre), or None for an empty drawing.
    pub fn plan_extent(&self, start: &ProjectStart) -> Option<PlanExtent> {
        let guides = self.guide_ids();
        let mut out: Option<(PlanExtent, f64, f64)> = None;
        let mut at: Vec<DVec2> = Vec::new();
        for (id, e) in self.doc.iter() {
            if guides.contains(&id) {
                continue;
            }
            match e.kind {
                EntityKind::Point(p) => at.push(p),
                EntityKind::Circle { .. }
                | EntityKind::Arc { .. }
                | EntityKind::Ellipse { .. }
                | EntityKind::EllipseArc { .. } => at.extend(
                    [start.u, -start.u, start.look, -start.look]
                        .into_iter()
                        .filter_map(|t| curve_extreme(&self.doc, id, t)),
                ),
                _ => {}
            }
        }
        for p in at {
            let (s, d) = ((p - start.s).dot(start.u), (p - start.s).dot(start.look));
            match &mut out {
                None => {
                    out = Some((
                        PlanExtent {
                            first: p,
                            last: p,
                            near: d,
                            far: d,
                        },
                        s,
                        s,
                    ))
                }
                Some((x, lo, hi)) => {
                    if s < *lo {
                        *lo = s;
                        x.first = p;
                    }
                    if s > *hi {
                        *hi = s;
                        x.last = p;
                    }
                    x.near = x.near.min(d);
                    x.far = x.far.max(d);
                }
            }
        }
        out.map(|(x, _, _)| x)
    }

    /// The sets the snap passes over for guides: their points (never snapped to), and their
    /// lines (snapped to only along themselves). Empty without links.
    pub(crate) fn guide_snap_sets(&self) -> (HashSet<EntityId>, HashSet<EntityId>) {
        let mut points = HashSet::new();
        let mut lines = HashSet::new();
        for l in &self.links {
            points.insert(l.guide.a);
            points.insert(l.guide.b);
            lines.insert(l.guide.line);
        }
        (points, lines)
    }

    /// Whether the open transaction ties a part that guides hold to the plan they come from
    /// (§5.3, the proof's open problem 1): a part it made or related, holding a guide, that
    /// also holds wall geometry or the source of a guide it holds. Solving such a part could
    /// move the plan the guides come from.
    pub(crate) fn ties_plan_to_guides(&self) -> bool {
        let lines: Vec<EntityId> = self.live_links().map(|(_, l)| l.guide.line).collect();
        if lines.is_empty() {
            return false;
        }
        let guides = self.guide_ids();
        // What this edit made, related, or joined (a merge re-points curves; moving a point
        // touches only the point).
        let touched: HashSet<EntityId> = self
            .doc
            .created_in_transaction()
            .into_iter()
            .chain(self.doc.constraint_entities_touched_in_transaction())
            .chain(
                self.doc
                    .entities_touched_in_transaction()
                    .into_iter()
                    .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point())),
            )
            .filter(|id| !guides.contains(id))
            .collect();
        if touched.is_empty() {
            return false;
        }
        let lowering = self.lowering();
        let parts = drift_solver::connected_parts_with(&self.doc, lines, lowering.as_deref());
        let plan = self.plan_entities();
        parts.into_iter().any(|part| {
            let scope: HashSet<EntityId> = part.into_iter().collect();
            scope.iter().any(|e| touched.contains(e))
                && (self.part_meets_plan(&scope, &plan) || self.feeds_itself(&scope))
        })
    }

    /// Whether a part holds plan geometry, or reaches it: a curve of it on a plan point, or a
    /// relation from it to plan geometry. (Wall corners and jambs are fixed, so the solver's
    /// parts never hold them; a target tied to one would still hang on the plan outside its
    /// link. A reference dimension holds nothing, and is let be.)
    fn part_meets_plan(&self, scope: &HashSet<EntityId>, plan: &HashSet<EntityId>) -> bool {
        scope.iter().any(|e| plan.contains(e))
            || self
                .doc
                .defining_points(scope.iter().copied())
                .iter()
                .any(|p| plan.contains(p))
            || self.doc.constraints().any(|(id, c)| {
                if self.doc.is_driven(id) {
                    return false;
                }
                let ids: Vec<EntityId> = c.entities().collect();
                ids.iter().any(|e| scope.contains(e)) && ids.iter().any(|e| plan.contains(e))
            })
    }
}

/// How far, in radians, a silhouette point may lie outside an arc's sweep and still be on it.
const SWEEP_SLACK: f64 = 1e-9;

/// Whether angle `a` lies on the counter-clockwise sweep from `from` to `to` (with slack).
pub(crate) fn in_sweep(a: f64, from: f64, to: f64) -> bool {
    let tau = std::f64::consts::TAU;
    let sweep = (to - from).rem_euclid(tau);
    let rel = (a - from).rem_euclid(tau);
    rel <= sweep + SWEEP_SLACK || rel >= tau - SWEEP_SLACK
}

/// The point of a circle, arc, ellipse or elliptical arc furthest along `toward`, if it is on
/// the curve (an arc's or elliptical arc's sweep may not reach it). None for other curves and
/// for curves that are gone.
pub(crate) fn curve_extreme(doc: &Document, curve: EntityId, toward: DVec2) -> Option<DVec2> {
    let t = toward.normalize_or_zero();
    if t == DVec2::ZERO {
        return None;
    }
    let pt = |id: EntityId| doc.point(id).ok();
    let out = match doc.get(curve)?.kind {
        EntityKind::Circle { center, radius } => pt(center)? + radius * t,
        EntityKind::Arc { center, start, end } => {
            let (c, s, e) = (pt(center)?, pt(start)?, pt(end)?);
            let r = s.distance(c);
            let ang = |p: DVec2| (p - c).y.atan2((p - c).x);
            if r.is_nan() || r <= 0.0 || !in_sweep(t.y.atan2(t.x), ang(s), ang(e)) {
                return None;
            }
            c + r * t
        }
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => ellipse_extreme(pt(center)?, pt(major)?, pt(minor)?, t)?.0,
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => {
            let (c, m, n) = (pt(center)?, pt(major)?, pt(minor)?);
            let (p, theta, a, b) = ellipse_extreme(c, m, n, t)?;
            // (Each end's angle in the ellipse's own terms, counter-clockwise.)
            let param = |q: DVec2| {
                let d = q - c;
                (d.dot(b) / b.length_squared()).atan2(d.dot(a) / a.length_squared())
            };
            if !in_sweep(theta, param(pt(start)?), param(pt(end)?)) {
                return None;
            }
            p
        }
        _ => return None,
    };
    out.is_finite().then_some(out)
}

/// The point of the ellipse round `c` with semi-axis ends `m` and `n` furthest along unit `t`,
/// its angle in the ellipse's own counter-clockwise terms, and the semi-axes those terms are
/// in (the minor turned to the major's left).
fn ellipse_extreme(c: DVec2, m: DVec2, n: DVec2, t: DVec2) -> Option<(DVec2, f64, DVec2, DVec2)> {
    let a = m - c;
    let mut b = n - c;
    if a.perp_dot(b) < 0.0 {
        b = -b;
    }
    let (ta, tb) = (a.dot(t), b.dot(t));
    let len = ta.hypot(tb);
    if len.is_nan() || len <= 0.0 {
        return None;
    }
    Some((c + a * (ta / len) + b * (tb / len), tb.atan2(ta), a, b))
}

/// An offset's source chain in travel order: each curve with the points it starts and ends
/// at as the chain runs. None when a curve has no ends (a whole circle or ellipse) or the
/// chain doesn't run through shared points.
fn offset_travel(doc: &Document, o: &Offset) -> Option<Vec<(EntityId, EntityId, EntityId)>> {
    let ends = |c: EntityId| doc.get(c)?.kind.ends();
    let mut out: Vec<(EntityId, EntityId, EntityId)> = Vec::with_capacity(o.source.len());
    for (i, &c) in o.source.iter().enumerate() {
        let [a, b] = ends(c)?;
        let (s, e) = match out.last() {
            Some(&(_, _, prev_end)) if a == prev_end => (a, b),
            Some(&(_, _, prev_end)) if b == prev_end => (b, a),
            Some(_) => return None,
            // The first curve: as stored alone (a lone open curve runs as stored), else
            // ending where the next one starts.
            None => match o.source.get(i + 1).and_then(|n| ends(*n)) {
                Some(next) if next.contains(&b) => (a, b),
                Some(next) if next.contains(&a) => (b, a),
                Some(_) => return None,
                None => (a, b),
            },
        };
        out.push((c, s, e));
    }
    Some(out)
}

/// The point offset `offset` made opposite its source chain's point `at`: where the piece
/// leaving `at` starts (`leaving`), else where the piece arriving there ends; the other when
/// there is no such piece (an end of the chain). None when nothing does.
fn offset_vertex(
    doc: &Document,
    offset: OffsetId,
    at: EntityId,
    leaving: bool,
) -> Option<EntityId> {
    let o = doc.offset(offset)?;
    let travel = offset_travel(doc, o)?;
    let made = &o.made;
    let start_of = |c: EntityId| {
        made.points
            .get(&PointKey::Start(PieceKey::Of { of: c, n: 0 }))
            .copied()
    };
    // Where the last piece of curve `k` ends: its own end, else the start of what follows
    // (the bridge after it, or the next curve's first piece).
    let end_of = |k: usize| -> Option<EntityId> {
        let c = travel[k].0;
        let last = made
            .curves
            .keys()
            .filter_map(|p| match p {
                PieceKey::Of { of, n } if *of == c => Some(*n),
                _ => None,
            })
            .max()?;
        if let Some(p) = made
            .points
            .get(&PointKey::End(PieceKey::Of { of: c, n: last }))
        {
            return Some(*p);
        }
        if let Some(p) = made
            .points
            .get(&PointKey::Start(PieceKey::Bridge { after: c }))
        {
            return Some(*p);
        }
        // (Round to the first only on a closed chain: never to an open chain's other end.)
        let closed = travel.len() > 1 && travel[travel.len() - 1].2 == travel[0].1;
        let next = match travel.get(k + 1) {
            Some(n) => n,
            None if closed => travel.first()?,
            None => return None,
        };
        start_of(next.0)
    };
    let leave = || {
        travel
            .iter()
            .find(|t| t.1 == at)
            .and_then(|t| start_of(t.0))
    };
    let arrive = || travel.iter().position(|t| t.2 == at).and_then(end_of);
    let id = if leaving {
        leave().or_else(arrive)
    } else {
        arrive().or_else(leave)
    }?;
    doc.contains(id).then_some(id)
}

/// The lasting name of a point an offset made, if it stands opposite a point of its source
/// chain (a piece's start, a piece's end, a bridge's start) and the name gives it back. None
/// for points along a fitted curve and for handles.
pub(crate) fn offset_vertex_name(doc: &Document, id: EntityId) -> Option<LinkSource> {
    let (offset, o, key) = doc.offsets().find_map(|(x, o)| {
        o.made
            .points
            .iter()
            .find(|(_, p)| **p == id)
            .map(|(k, _)| (x, o, *k))
    })?;
    let travel = offset_travel(doc, o)?;
    let of = |c: EntityId| travel.iter().find(|t| t.0 == c).copied();
    let (at, leaving) = match key {
        PointKey::Start(PieceKey::Of { of: c, n: 0 }) => (of(c)?.1, true),
        PointKey::End(PieceKey::Of { of: c, .. }) => (of(c)?.2, false),
        PointKey::Start(PieceKey::Bridge { after }) => (of(after)?.2, false),
        _ => return None,
    };
    let name = LinkSource::OffsetVertex {
        offset,
        at,
        leaving,
    };
    (offset_vertex(doc, offset, at, leaving) == Some(id)).then_some(name)
}

impl Editor {
    /// What link `i` is projected from, for the Inspector: "Door o1, first jamb", "Wall w1,
    /// corner", "Line e12, start", "Circle e3, left edge", "Offset of e5, end".
    pub fn link_source_label(&self, i: usize) -> String {
        match self.links.get(i) {
            Some(l) => match (l.source, l.on) {
                (LinkSource::Point(id), Some(on)) => self.point_label_on(id, Some(on)),
                _ => self.source_label(l.source, l.u),
            },
            None => String::new(),
        }
    }

    /// What `source` is, in words; `u` is the frame's looker's right (for an edge's side).
    pub fn source_label(&self, source: LinkSource, u: DVec2) -> String {
        match source {
            LinkSource::Point(id) => self.point_label(id),
            LinkSource::Jamb { opening, n, .. } => {
                let what = self
                    .doc
                    .opening(opening)
                    .map_or("Opening", |o| match &o.symbol {
                        drift_core::Symbol::Library { family, .. }
                            if family.starts_with("window") =>
                        {
                            "Window"
                        }
                        drift_core::Symbol::Library { .. } => "Door",
                        drift_core::Symbol::Void => "Opening",
                    });
                format!(
                    "{what} {opening}, {} jamb",
                    if n == 0 { "first" } else { "second" }
                )
            }
            LinkSource::Corner(c) => {
                let what = if c.is_end() { "end" } else { "corner" };
                match self.corner_wall(&c) {
                    Some(w) => format!("Wall {w}, {what}"),
                    None => format!("Wall {what}"),
                }
            }
            LinkSource::Edge { curve, toward } => {
                let side = if toward.dot(u) < 0.0 { "left" } else { "right" };
                format!("{} {curve}, {side} edge", self.curve_noun(curve))
            }
            LinkSource::OffsetVertex { offset, at, .. } => {
                let Some(o) = self.doc.offset(offset) else {
                    return "Offset".into();
                };
                let travel = offset_travel(&self.doc, o).unwrap_or_default();
                let closed = travel.len() > 1 && travel[travel.len() - 1].2 == travel[0].1;
                let first = travel.first().filter(|t| !closed && t.1 == at);
                let last = travel.last().filter(|t| !closed && t.2 == at);
                let (of, what) = match (first, last) {
                    (Some(t), _) => (Some(t.0), "start"),
                    (_, Some(t)) => (Some(t.0), "end"),
                    _ => (travel.iter().find(|t| t.1 == at).map(|t| t.0), "corner"),
                };
                match of.or(o.source.first().copied()) {
                    Some(c) => format!("Offset of {c}, {what}"),
                    None => format!("Offset, {what}"),
                }
            }
        }
    }

    /// A curve's kind in words.
    fn curve_noun(&self, curve: EntityId) -> &'static str {
        match self.doc.get(curve).map(|e| e.kind) {
            Some(EntityKind::Line { .. }) => "Line",
            Some(EntityKind::Circle { .. }) => "Circle",
            Some(EntityKind::Arc { .. }) => "Arc",
            Some(EntityKind::Ellipse { .. }) => "Ellipse",
            Some(EntityKind::EllipseArc { .. }) => "Elliptical arc",
            Some(EntityKind::Bezier { .. }) => "Curve",
            Some(EntityKind::Point(_)) => "Point",
            None => "Curve",
        }
    }

    /// A sketch point by the first curve it is part of (not a guide): "Line e12, start",
    /// "Circle e3, centre"; "Point e4" when it is on none.
    fn point_label(&self, id: EntityId) -> String {
        self.point_label_on(id, None)
    }

    /// A sketch point by curve `on` if that curve has it (the curve it was picked on), else
    /// by the first curve it is part of.
    fn point_label_on(&self, id: EntityId, on: Option<EntityId>) -> String {
        let guides = self.guide_ids();
        let mut users: Vec<EntityId> = self
            .doc
            .users_of(id)
            .filter(|c| !guides.contains(c))
            .collect();
        users.sort_unstable();
        if let Some(k) = on.and_then(|c| users.iter().position(|u| *u == c)) {
            let c = users.remove(k);
            users.insert(0, c);
        }
        for c in users {
            let Some(kind) = self.doc.get(c).map(|e| e.kind) else {
                continue;
            };
            let role = match kind {
                EntityKind::Line { a, .. } | EntityKind::Bezier { a, .. } if a == id => "start",
                EntityKind::Line { b, .. } | EntityKind::Bezier { b, .. } if b == id => "end",
                EntityKind::Bezier { .. } => "handle",
                EntityKind::Arc { center, .. }
                | EntityKind::Circle { center, .. }
                | EntityKind::Ellipse { center, .. }
                | EntityKind::EllipseArc { center, .. }
                    if center == id =>
                {
                    "centre"
                }
                EntityKind::Arc { start, .. } | EntityKind::EllipseArc { start, .. }
                    if start == id =>
                {
                    "start"
                }
                EntityKind::Arc { end, .. } | EntityKind::EllipseArc { end, .. } if end == id => {
                    "end"
                }
                EntityKind::Ellipse { .. } | EntityKind::EllipseArc { .. } => "axis end",
                _ => continue,
            };
            return format!("{} {c}, {role}", self.curve_noun(c));
        }
        format!("Point {id}")
    }
}
