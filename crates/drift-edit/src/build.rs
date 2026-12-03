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
    CornerKey, DVec2, Document, EndKey, EntityId, FillId, OpeningId, Owner, Owners, Part, Wall,
    WallId,
};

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

impl Editor {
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
