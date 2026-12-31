//! Build objects (walls, and the openings in them) as picking, temporary dimensions, moves
//! and modify tools see them: one query, [`Editor::build_at`], for whether an entity is part
//! of one and which part ([`BuildHit`]). Those ask it rather than matching
//! [`Owner`](drift_core::Owner) themselves; regenerating, rendering, fills and drags work on
//! [`Owners`].
//!
//! An offset's pieces aren't build objects: they keep their own path (`offsets.rs`).

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use drift_core::{
    Constraint, ConstraintId, CornerKey, DVec2, Document, EndKey, EntityId, FillId, OpeningId,
    Owner, Owners, Part, Station, Wall, WallId,
};
use drift_geom::IdSet;

use crate::editor::Editor;

/// What an entity (or a place in a poché) is of a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WallPart {
    /// A curve or point of its centreline.
    Centre,
    /// A piece of its left or right face.
    Face,
    /// An edge across an end or a join (a cap, butt, step, bevel or seam).
    End,
    /// A generated point.
    Corner,
    /// Inside its poché.
    Poche,
}

/// What an entity is of an opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpeningPart {
    /// Its symbol.
    Symbol,
    /// An edge across the wall at its cut.
    Jamb,
}

/// A build object, whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildObject {
    Wall(WallId),
    Opening(OpeningId),
}

/// The part of a build object something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuildHit {
    Wall {
        wall: WallId,
        /// The centreline segment it belongs to. A point two segments share is the
        /// earlier one's; a corner between other walls at this wall's node, the nearest's.
        seg: u16,
        part: WallPart,
    },
    Opening {
        opening: OpeningId,
        /// The wall it is in.
        wall: WallId,
        part: OpeningPart,
    },
}

impl BuildHit {
    /// The wall it is part of, or that its opening is in.
    pub fn wall(self) -> WallId {
        match self {
            BuildHit::Wall { wall, .. } | BuildHit::Opening { wall, .. } => wall,
        }
    }

    /// The object a pick of it picks.
    pub fn object(self) -> BuildObject {
        match self {
            BuildHit::Wall { wall, .. } => BuildObject::Wall(wall),
            BuildHit::Opening { opening, .. } => BuildObject::Opening(opening),
        }
    }

    /// The wall whose centreline it is on.
    pub fn centre(self) -> Option<WallId> {
        match self {
            BuildHit::Wall {
                wall,
                part: WallPart::Centre,
                ..
            } => Some(wall),
            _ => None,
        }
    }

    /// Whether the wall or opening makes it: never picked or moved on its own (the object
    /// is). A centreline's curves and points are sketch geometry.
    pub fn generated(self) -> bool {
        self.centre().is_none()
    }

    /// Whether it is a piece of a wall's face: what a dimension to the wall holds.
    pub fn is_face(self) -> bool {
        matches!(
            self,
            BuildHit::Wall {
                part: WallPart::Face,
                ..
            }
        )
    }
}

/// Every entity of a document's build objects, as the part it is.
#[derive(Clone, Debug, Default)]
pub struct Builds {
    of: HashMap<EntityId, BuildHit>,
}

impl Builds {
    /// Those of `doc`, whose owners are `owners`.
    pub fn of(doc: &Document, owners: &Owners) -> Self {
        let mut of: HashMap<EntityId, BuildHit> = HashMap::new();
        // (The owners decide whose each is: a wall's jamb curve is its opening's.)
        let mut put = |id: EntityId, owner: Owner, hit: &dyn Fn() -> BuildHit| {
            if owners.get(id) == Some(owner) {
                of.entry(id).or_insert_with(hit);
            }
        };
        for (wall, w) in doc.walls() {
            let at = |seg: u16, part: WallPart| BuildHit::Wall { wall, seg, part };
            let centre = doc.path(w.centre).map_or(&[][..], |p| &p.curves);
            for (c, seg) in centre.iter().zip(0u16..) {
                let points = doc.get(*c).into_iter().flat_map(|e| e.kind.points());
                for id in std::iter::once(*c).chain(points) {
                    put(id, Owner::Centre(wall), &|| at(seg, WallPart::Centre));
                }
            }
            for (k, id) in &w.made.curves {
                let part = match k.part {
                    Part::Left | Part::Right => WallPart::Face,
                    _ => WallPart::End,
                };
                put(*id, Owner::Wall(wall), &|| at(k.seg, part));
            }
            for (k, id) in &w.made.points {
                put(*id, Owner::Wall(wall), &|| {
                    at(corner_seg(doc, wall, w, k, *id), WallPart::Corner)
                });
            }
        }
        for (opening, o) in doc.openings() {
            let owner = Owner::Opening(opening, o.wall);
            let at = |part: OpeningPart| BuildHit::Opening {
                opening,
                wall: o.wall,
                part,
            };
            for id in o.made.entities() {
                put(id, owner, &|| at(OpeningPart::Symbol));
            }
            let Some(w) = doc.wall(o.wall) else {
                continue;
            };
            for (k, id) in &w.made.curves {
                if k.part == Part::Jamb {
                    put(*id, owner, &|| at(OpeningPart::Jamb));
                }
            }
        }
        Self { of }
    }

    /// The part `id` is, if it is one.
    pub fn at(&self, id: EntityId) -> Option<BuildHit> {
        self.of.get(&id).copied()
    }
}

/// The segment of wall `id` a corner it made belongs to.
fn corner_seg(doc: &Document, id: WallId, wall: &Wall, key: &CornerKey, point: EntityId) -> u16 {
    let of = |e: &EndKey| (e.wall == id).then_some(e.seg);
    let seg = match key {
        CornerKey::Pair(a, b) | CornerKey::PairB(a, b) => [a, b].into_iter().filter_map(of).min(),
        CornerKey::Own(e, _) | CornerKey::Node(e) => of(e),
        CornerKey::Centre(w, face) => (*w == id).then_some(face.seg),
    };
    // (A node's lowest wall makes the corners between its other walls too.)
    seg.or_else(|| nearest_seg(doc, wall, doc.point(point).ok()?).map(|(_, seg)| seg))
        .unwrap_or(0)
}

/// The segment of a wall's centreline nearest `p` (the first, of several as near), and how
/// far it is.
fn nearest_seg(doc: &Document, wall: &Wall, p: DVec2) -> Option<(f64, u16)> {
    let path = doc.path(wall.centre)?;
    path.curves
        .iter()
        .zip(0u16..)
        .filter_map(|(c, seg)| Some((drift_geom::distance(&doc.shape(*c)?, p), seg)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Whether both ends of segment `seg` of a centreline whose points are `points` (`closed`:
/// the last runs back to the first) are among `moving`.
fn seg_moves(points: &[EntityId], closed: bool, seg: u16, moving: &BTreeSet<EntityId>) -> bool {
    let k = usize::from(seg);
    let end = points
        .get(k + 1)
        .or(closed.then(|| points.first()).flatten());
    match (points.get(k), end) {
        (Some(a), Some(b)) => moving.contains(a) && moving.contains(b),
        _ => false,
    }
}

/// A wall's centreline as a chain: whether it is closed, and its curves with their points.
/// Moving it leaves this as it is.
type CentreChain = (bool, Vec<(EntityId, Vec<EntityId>)>);

/// What a move, turn, scale or copy of some picks moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Movable {
    /// What moves itself: walls' centrelines and plain geometry. What walls, openings and
    /// offsets make is left out: it follows what it is made from.
    pub ids: Vec<EntityId>,
    /// Openings picked without their wall: a move slides each along its wall. (A wall
    /// moving carries its openings where they are along it.)
    pub slides: Vec<OpeningId>,
}

/// A wall segment clicked, and its wall's centreline as it was then: the segment's number
/// means nothing once that has changed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SegPick {
    wall: WallId,
    seg: u16,
    /// The click picked more than the segment (its wall is in a closed group).
    whole: bool,
    chain: CentreChain,
    /// Which piece of its faces was clicked, where openings split it.
    pub(crate) piece: Option<crate::temp_dims::Piece>,
}

impl Editor {
    fn centre_chain(&self, w: WallId) -> Option<CentreChain> {
        let path = self.doc.path(self.doc.wall(w)?.centre)?;
        let curves = path.curves.iter();
        let points = |c: &EntityId| self.doc.get(*c).into_iter().flat_map(|e| e.kind.points());
        let curves = curves.map(|c| (*c, points(c).collect())).collect();
        Some((path.closed, curves))
    }

    /// Whether a remembered segment still holds: it is picked (or, where it can't be, its
    /// wall is) and its wall's centreline hasn't gained, lost or joined curves since.
    fn seg_holds(&self, pick: &SegPick) -> bool {
        let curve = self.seg_curve(pick.wall, pick.seg);
        let picked = if pick.whole {
            self.wall_picked(pick.wall)
        } else {
            curve.is_some_and(|c| self.selection.contains(&c))
        };
        picked && self.centre_chain(pick.wall).as_ref() == Some(&pick.chain)
    }

    /// The wall segment clicked last: what temporary dimensions are about. None once it isn't
    /// picked, or its wall's centreline gains, loses or joins curves otherwise.
    pub fn picked_seg(&self) -> Option<(WallId, u16)> {
        let pick = self.seg_pick.last()?;
        self.seg_holds(pick).then_some((pick.wall, pick.seg))
    }

    /// The piece of [`picked_seg`](Self::picked_seg)'s face clicked, where openings split it.
    pub(crate) fn picked_piece(&self) -> Option<crate::temp_dims::Piece> {
        let pick = self.seg_pick.last()?;
        pick.piece.filter(|_| self.seg_holds(pick))
    }

    /// The wall segments picked by clicks, in the order clicked.
    pub fn picked_segs(&self) -> Vec<(WallId, u16)> {
        let holds = self.seg_pick.iter().filter(|p| self.seg_holds(p));
        holds.map(|p| (p.wall, p.seg)).collect()
    }

    /// The centreline curve of segment `seg` of wall `w`.
    pub fn seg_curve(&self, w: WallId, seg: u16) -> Option<EntityId> {
        self.wall_curves(w).get(usize::from(seg)).copied()
    }

    /// The picks relations and dimensions are made on: the selection, with a wall whose
    /// group was picked by a click on it standing for the segment clicked (as its temporary
    /// dimensions do). A wall picked by a box, a double-click or Select All stays whole.
    pub fn constraint_picks(&self) -> std::borrow::Cow<'_, BTreeSet<EntityId>> {
        let whole = self
            .seg_pick
            .iter()
            .filter(|p| p.whole && self.seg_holds(p));
        let segs: Vec<(WallId, u16)> = whole.map(|p| (p.wall, p.seg)).collect();
        if segs.is_empty() {
            return std::borrow::Cow::Borrowed(&self.selection);
        }
        let mut picks = self.selection.clone();
        for (w, seg) in segs {
            // (A segment hidden or locked isn't picked: its wall stays whole.)
            let Some(keep) = self.seg_curve(w, seg).filter(|c| picks.contains(c)) else {
                continue;
            };
            for c in self.wall_curves(w) {
                if c != keep {
                    picks.remove(&c);
                }
            }
        }
        std::borrow::Cow::Owned(picks)
    }

    /// Whether the whole wall is picked: every curve of its centreline that can be (a hidden
    /// or locked one can't stay picked).
    pub(crate) fn wall_picked(&self, w: WallId) -> bool {
        let curves = self.wall_curves(w).into_iter();
        let mut can = curves
            .filter(|c| self.doc.is_visible(*c) && !self.doc.layer_of(*c).locked)
            .peekable();
        can.peek().is_some() && can.all(|c| self.selection.contains(&c))
    }

    /// What a click on `hit` selects: a wall's segment (its centreline curve), or the whole
    /// wall where that can't be picked alone (it is in a closed group, or hidden or locked);
    /// an opening, whole.
    pub(crate) fn clicked_set(&self, hit: BuildHit) -> BTreeSet<EntityId> {
        let BuildHit::Wall { wall, seg, .. } = hit else {
            return self.picked_by(hit);
        };
        let alone = self.seg_curve(wall, seg).filter(|c| {
            let group = self.doc.group_of(*c);
            (group.is_none() || group == self.open_group) && self.can_stay_picked(*c)
        });
        alone.map_or_else(|| self.picked_by(hit), |c| [c].into())
    }

    /// What a click on the curve or point `id` selects ([`clicked_set`](Self::clicked_set)
    /// for a wall's part; its chain where [`chain_to_pick`](Self::chain_to_pick) has one).
    pub fn click_set(&self, id: EntityId) -> BTreeSet<EntityId> {
        let set = self.clicked_whole(id).map(|hit| self.clicked_set(hit));
        set.filter(|s| !s.is_empty())
            .or_else(|| self.chain_to_pick(id).map(|c| (*c).clone()))
            .or_else(|| self.trim_run_set(id))
            .unwrap_or_else(|| self.pick_set(id))
    }

    /// Whether all a click selects is picked already (what of it can be).
    pub(crate) fn set_picked(&self, set: &BTreeSet<EntityId>) -> bool {
        let mut can = set.iter().filter(|c| self.can_stay_picked(**c)).peekable();
        can.peek().is_some() && can.all(|c| self.selection.contains(c))
    }

    /// The walls' segments picked, and the faces, ends and corners they made (what lights up
    /// with them).
    pub(crate) fn picked_pieces(&self) -> IdSet {
        if !self.doc.has_walls() {
            return IdSet::default();
        }
        let of = |w| (w, self.segs_among(w, &self.selection));
        let walls: Vec<_> = self.selected_walls().into_iter().map(of).collect();
        self.pieces(walls.iter().map(|(w, segs)| (*w, segs)))
    }

    /// What a click where the pointer is would pick of walls, by what it makes: a segment's
    /// faces, ends and corners.
    pub(crate) fn hovered_pieces(&self) -> IdSet {
        if !self.doc.has_walls() {
            return IdSet::default();
        }
        let at = match self.hovered {
            Some(h) => self.build_at(h),
            // (In a poché: its fill is hovered, at a segment.)
            None => self.hovered_fill.and(self.hovered_seg),
        };
        let (wall, segs) = match at {
            Some(hit @ BuildHit::Wall { wall, seg, .. }) => {
                let mut segs = self.segs_among(wall, &self.clicked_set(hit));
                segs.insert(seg);
                (wall, segs)
            }
            // (A door's wall lights up where it is.)
            Some(BuildHit::Opening { opening, wall, .. }) => {
                let seg = self.doc.opening(opening).map(|o| o.seg);
                (wall, seg.into_iter().collect())
            }
            None => return IdSet::default(),
        };
        self.pieces(std::iter::once((wall, &segs)))
    }

    /// The segments of wall `w` whose centreline curves are among `ids`.
    pub(crate) fn segs_among(&self, w: WallId, ids: &BTreeSet<EntityId>) -> BTreeSet<u16> {
        let curves = self.wall_curves(w).into_iter().zip(0u16..);
        curves
            .filter(|(c, _)| ids.contains(c))
            .map(|(_, seg)| seg)
            .collect()
    }

    /// Whether something is made by a segment of `walls` that is among `ids`, or is an
    /// opening's on one. (All a wall makes, with only points of its centreline among them.)
    pub(crate) fn made_by_segments(
        &self,
        walls: &BTreeSet<WallId>,
        ids: &[EntityId],
    ) -> impl Fn(EntityId) -> bool + use<'_> {
        let ids: BTreeSet<EntityId> = if walls.is_empty() {
            BTreeSet::new()
        } else {
            ids.iter().copied().collect()
        };
        let of = |w: &WallId| (*w, self.segs_among(*w, &ids));
        let segs: HashMap<WallId, BTreeSet<u16>> = walls.iter().map(of).collect();
        move |id| {
            let (wall, seg) = match self.build_at(id) {
                Some(BuildHit::Wall { wall, seg, .. }) => (wall, Some(seg)),
                Some(BuildHit::Opening { opening, wall, .. }) => {
                    (wall, self.doc.opening(opening).map(|o| o.seg))
                }
                None => return false,
            };
            segs.get(&wall)
                .is_some_and(|s| s.is_empty() || seg.is_some_and(|k| s.contains(&k)))
        }
    }

    /// What those segments of walls make: faces, ends and corners (jambs are openings').
    fn pieces<'a>(&self, walls: impl Iterator<Item = (WallId, &'a BTreeSet<u16>)>) -> IdSet {
        let mut out = IdSet::default();
        for (id, segs) in walls {
            let Some(w) = self.doc.wall(id) else {
                continue;
            };
            let curves = w.made.curves.iter();
            out.extend(
                curves
                    .filter(|(k, _)| k.part != Part::Jamb && segs.contains(&k.seg))
                    .map(|(_, c)| *c),
            );
            let points = w.made.points.iter();
            out.extend(
                points
                    .filter(|(k, p)| segs.contains(&corner_seg(&self.doc, id, w, k, **p)))
                    .map(|(_, p)| *p),
            );
        }
        out
    }

    /// Remember only the segment a click on a wall was on (an opening's or None forgets
    /// them all).
    pub(crate) fn set_picked_seg(&mut self, hit: Option<BuildHit>) {
        self.seg_pick.clear();
        self.add_picked_seg(hit);
    }

    /// Remember the segment a Shift or Ctrl click on a wall was on, with the others picked
    /// (in place of its wall's earlier one where the click picks the wall whole). Anything
    /// else changes nothing.
    pub(crate) fn add_picked_seg(&mut self, hit: Option<BuildHit>) {
        if let Some(hit @ BuildHit::Wall { wall, seg, .. }) = hit
            && let Some(chain) = self.centre_chain(wall)
        {
            let set = self.clicked_set(hit);
            let whole = self.seg_curve(wall, seg).is_none_or(|c| set != [c].into());
            self.seg_pick
                .retain(|p| p.wall != wall || !whole && !p.whole && p.seg != seg);
            self.seg_pick.push(SegPick {
                wall,
                seg,
                whole,
                chain,
                piece: None,
            });
        }
    }

    /// Forget for good the segments clicked that no longer hold.
    pub(crate) fn drop_stale_seg(&mut self) {
        if self.seg_pick.iter().any(|p| !self.seg_holds(p)) {
            let picks = std::mem::take(&mut self.seg_pick);
            self.seg_pick = picks.into_iter().filter(|p| self.seg_holds(p)).collect();
        }
    }

    /// The build object a click on `id` is on (what of it that picks:
    /// [`clicked_set`](Self::clicked_set)): its own for a part made by one, and the wall for a curve of its centreline, which counts as sketch geometry of its own only
    /// while centrelines are shown. (A centreline's points are its grips, and one only partly
    /// in a group is picked as the group is.)
    pub(crate) fn clicked_whole(&self, id: EntityId) -> Option<BuildHit> {
        self.build_at(id).filter(|hit| {
            let curve = || self.doc.get(id).is_some_and(|e| !e.kind.is_point());
            let one_group = || {
                let group = self.doc.group_of(id);
                let curves = self.wall_curves(hit.wall());
                curves.into_iter().all(|c| self.doc.group_of(c) == group)
            };
            hit.generated() || !self.show_centrelines && curve() && one_group()
        })
    }

    /// The parts of every build object (cached by document revision).
    pub(crate) fn builds(&self) -> Rc<Builds> {
        let revision = self.doc.revision();
        if let Some((r, b)) = &*self.build_cache.borrow()
            && *r == revision
        {
            return b.clone();
        }
        let b = Rc::new(Builds::of(&self.doc, &self.wall_owners()));
        *self.build_cache.borrow_mut() = Some((revision, b.clone()));
        b
    }

    /// Whether `id` is part of a wall or an opening, and which part: what picking, temporary
    /// dimensions, moves and modify tools ask.
    pub fn build_at(&self, id: EntityId) -> Option<BuildHit> {
        if !self.doc.has_walls() {
            return None;
        }
        self.builds().at(id)
    }

    /// Whether a wall, an opening, an offset, an array or a sweep makes `id`: it is snapped to and
    /// measured as a reference, never joined (a point snapped there is a new one of its own).
    pub fn is_made(&self, id: EntityId) -> bool {
        self.build_at(id).is_some_and(BuildHit::generated)
            || self.offset_of(id).is_some()
            || self.array_of(id).is_some()
            || self.sweep_of(id).is_some()
    }

    /// Add `c`, a relation a snap implies, unless it is on walls' generated geometry that
    /// can't hold it (see [`refused_on_walls`](Self::refused_on_walls)): then the point stays
    /// where it was snapped, related to nothing. Call inside a transaction.
    pub(crate) fn add_snap_relation(&mut self, c: Constraint) -> Option<ConstraintId> {
        if self.refused_on_walls(&c).is_some() {
            return None;
        }
        self.doc.add_constraint(c).ok()
    }

    /// [`relate`](Self::relate) `c`, a relation a tool infers from what it drew onto, unless
    /// it is on walls' generated geometry that can't hold it: then nothing is added. Call
    /// inside a transaction.
    pub(crate) fn relate_unless_refused(&mut self, c: Constraint) -> Option<ConstraintId> {
        if self.refused_on_walls(&c).is_some() {
            return None;
        }
        self.relate(c)
    }

    /// What a move, turn, scale or copy of `picks` moves ([`Movable`]).
    pub(crate) fn movable_ids(&self, picks: &[EntityId]) -> Movable {
        let ids = self.without_offset_pieces(picks);
        if !self.doc.has_openings() {
            return Movable {
                ids,
                slides: Vec::new(),
            };
        }
        let openings: BTreeSet<OpeningId> = picks
            .iter()
            .filter_map(|id| match self.build_at(*id) {
                Some(BuildHit::Opening { opening, .. }) => Some(opening),
                _ => None,
            })
            .collect();
        // An opening goes with its segment when both its segment's ends move (the wall, or
        // that segment of it, moves as a whole); on a segment only stretched or turned about
        // one end (a wall joined to one that moves), it slides like one picked alone.
        let mut moving: BTreeSet<EntityId> = self.doc.defining_points(ids.iter().copied());
        moving.extend(ids.iter().copied());
        // (Each wall's centreline points, worked out once for all its openings.)
        let mut chains: HashMap<WallId, Option<(Vec<EntityId>, bool)>> = HashMap::new();
        let slides = openings
            .into_iter()
            .filter(|o| {
                let Some(op) = self.doc.opening(*o) else {
                    return false;
                };
                let chain = chains.entry(op.wall).or_insert_with(|| {
                    let wall = self.doc.wall(op.wall)?;
                    let (_, points, closed) =
                        drift_geom::walls::regen::centreline(&self.doc, wall).ok()?;
                    Some((points, closed))
                });
                !chain
                    .as_ref()
                    .is_some_and(|(points, closed)| seg_moves(points, *closed, op.seg, &moving))
            })
            .collect();
        Movable { ids, slides }
    }

    /// The wall at `p` in a poché: of those whose poché it is, the one with the nearest
    /// centreline (where walls merge, and by id where they are as near), and its nearest
    /// segment. None in any other fill.
    pub fn build_in_fill(&self, fill: FillId, p: DVec2) -> Option<BuildHit> {
        self.walls_of_fill(fill)
            .into_iter()
            .map(|w| {
                let wall = self.doc.wall(w);
                let near = wall.and_then(|wall| nearest_seg(&self.doc, wall, p));
                (near.unwrap_or((f64::INFINITY, 0)), w)
            })
            .min_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.1.cmp(&b.1)))
            .map(|((_, seg), wall)| BuildHit::Wall {
                wall,
                seg,
                part: WallPart::Poche,
            })
    }

    /// A click at `at` on a wall's face, end or corner `id`, lowered to its centreline: the
    /// segment's curve, and the point on it across from `at` (along the radius, on an arc).
    /// What Trim, Extend and Split work on, as the faces follow the centreline. None for a
    /// centreline's own curve, an opening's part, or anything that isn't a wall's.
    pub fn lower_to_centre(&self, id: EntityId, at: DVec2) -> Option<(EntityId, DVec2)> {
        let BuildHit::Wall { wall, seg, part } = self.build_at(id)? else {
            return None;
        };
        if part == WallPart::Centre {
            return None;
        }
        let curve = *self.wall_curves(wall).get(usize::from(seg))?;
        let shape = self.doc.shape(curve)?;
        Some((curve, shape.point_at(drift_geom::param_of(&shape, at))))
    }

    /// The centreline corner a wall's generated corner point `id` stands for: the node
    /// between two of its own segments that a fillet or chamfer rounds. None when `id` is no
    /// wall's corner, or its corner has none.
    pub fn centre_corner(&self, id: EntityId) -> Option<EntityId> {
        self.centre_corner_or(id)?.ok()
    }

    /// [`centre_corner`](Self::centre_corner), or why a wall's corner has none: it is at a
    /// free end, between two walls, or at a tee, a crossing or an opening.
    pub(crate) fn centre_corner_or(&self, id: EntityId) -> Option<Result<EntityId, &'static str>> {
        let Some(BuildHit::Wall {
            wall,
            part: WallPart::Corner,
            ..
        }) = self.build_at(id)
        else {
            return None;
        };
        let w = self.doc.wall(wall)?;
        let key = w
            .made
            .points
            .iter()
            .find(|(_, p)| **p == id)
            .map(|(k, _)| k);
        let node = |e: &EndKey| matches!(e.at, Station::SegStart | Station::SegEnd);
        let ends = match key {
            Some(CornerKey::Pair(a, b) | CornerKey::PairB(a, b)) => [a, b],
            Some(CornerKey::Own(e, _)) if node(e) => {
                return Some(Err("a wall's free end has no corner"));
            }
            _ => return Some(Err("that is no corner of a wall's centreline")),
        };
        if ends.iter().any(|e| e.wall != wall) {
            return Some(Err("the corner is between two walls"));
        }
        if !ends.iter().all(|e| node(e)) || ends[0].seg == ends[1].seg {
            return Some(Err("that is no corner of a wall's centreline"));
        }
        // The segment's end nearest the corner: the node.
        let at = self.doc.point(id).ok()?;
        let curve = *self.wall_curves(wall).get(usize::from(ends[0].seg))?;
        let node = self
            .doc
            .get(curve)?
            .kind
            .ends()?
            .into_iter()
            .filter_map(|p| Some((self.doc.point(p).ok()?.distance(at), p)))
            .min_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        Some(Ok(node))
    }

    /// What picking a build object selects: a wall's centreline curves (with its closed
    /// group), an opening's symbol and jambs.
    pub fn build_picks(&self, object: BuildObject) -> BTreeSet<EntityId> {
        match object {
            BuildObject::Wall(w) => self.wall_pick_set(w),
            BuildObject::Opening(o) => self.opening_pick_set(o),
        }
    }

    /// What a pick of `hit` selects: its object, or the wall of an opening with nothing to
    /// pick.
    pub(crate) fn picked_by(&self, hit: BuildHit) -> BTreeSet<EntityId> {
        let set = self.build_picks(hit.object());
        if set.is_empty() {
            return self.build_picks(BuildObject::Wall(hit.wall()));
        }
        set
    }
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
