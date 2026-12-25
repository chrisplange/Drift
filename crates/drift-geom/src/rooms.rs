//! The areas rooms have: what the walls round a point enclose, and drawn lines where a room asks
//! for them.
//!
//! The walls are made here with no openings cut in them, so a door, however it is drawn, never
//! changes an area or lets one room run into the next.

use std::collections::{BTreeSet, HashSet};

use drift_core::{Bounds, DVec2, Document, EntityId, Part, Shape, WallId};

use crate::regions::{Region, RegionIndex, regions};

/// Something that bounds a room, by which it is known again after an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoomEdge {
    /// A face of a segment of a wall (whatever meets it part way along).
    Face(WallId, u16, Part),
    Curve(EntityId),
}

/// The area a point is in.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomArea {
    /// To the faces of what bounds it, less the walls standing free in it.
    pub region: Region,
    /// What is along its outline.
    pub edges: BTreeSet<RoomEdge>,
}

/// What the walls of a drawing enclose.
pub struct RoomWalls {
    shapes: Vec<(Shape, RoomEdge)>,
    /// What is inside the walls themselves.
    material: Vec<Region>,
    areas: Vec<Region>,
    index: RegionIndex,
}

impl RoomWalls {
    pub fn of(doc: &Document) -> Self {
        let (inputs, _) = crate::walls::regen::wall_inputs(doc);
        let made = crate::walls::generate(&inputs, crate::walls::regen::snap(doc));
        let mut shapes: Vec<(Shape, RoomEdge)> = Vec::new();
        for (wall, key) in made.loops.iter().flat_map(|l| &l.edges) {
            let shape = made.curves.get(&(*wall, *key)).and_then(|p| made.shape(p));
            shapes.extend(shape.map(|s| (s, RoomEdge::Face(*wall, key.seg, key.part))));
        }
        // (One that can't be made keeps the faces it had, and they bound what they did.)
        let there: HashSet<WallId> = inputs.iter().map(|w| w.id).collect();
        for (id, wall) in doc.walls().filter(|(id, _)| !there.contains(id)) {
            for (key, e) in &wall.made.curves {
                let shape = doc.shape(*e);
                shapes.extend(shape.map(|s| (s, RoomEdge::Face(id, key.seg, key.part))));
            }
        }
        let material: Vec<Region> = made.regions().into_iter().map(|(_, _, r)| r).collect();
        let all: Vec<Shape> = shapes.iter().map(|(s, _)| *s).collect();
        let areas = regions(&all);
        Self {
            index: RegionIndex::new(&areas),
            shapes,
            material,
            areas,
        }
    }

    /// Whether `p` is inside a wall.
    pub fn in_wall(&self, p: DVec2) -> bool {
        self.material.iter().any(|r| r.contains(p))
    }

    fn area(region: &Region, of: impl Fn(usize) -> RoomEdge) -> RoomArea {
        RoomArea {
            region: region.clone(),
            edges: region.outer.curves().into_iter().map(of).collect(),
        }
    }

    /// The area the walls alone enclose round `p`.
    pub fn at(&self, p: DVec2) -> Option<RoomArea> {
        if self.in_wall(p) {
            return None;
        }
        let region = self.index.at(&self.areas, p)?;
        Some(Self::area(region, |k| self.shapes[k].1))
    }

    /// Every area the walls enclose, the insides of walls among them.
    pub fn all(&self) -> impl Iterator<Item = RoomArea> + '_ {
        let areas = self.areas.iter();
        areas.map(|r| Self::area(r, |k| self.shapes[k].1))
    }

    /// What bounds them all.
    pub fn edges(&self) -> impl Iterator<Item = RoomEdge> + '_ {
        self.shapes.iter().map(|(_, e)| *e)
    }

    /// The area walls and drawn `lines` enclose round `p`. Only what is about `p` is looked at,
    /// further out until an area closes; None too if that takes more than `most` curves.
    pub fn at_with_lines(
        &self,
        p: DVec2,
        lines: &[(EntityId, Shape)],
        most: usize,
    ) -> Option<RoomArea> {
        if self.in_wall(p) {
            return None;
        }
        let walls = self.shapes.iter().map(|(s, e)| (*s, *e));
        let drawn = lines.iter().map(|(id, s)| (*s, RoomEdge::Curve(*id)));
        let all: Vec<(Shape, RoomEdge, Bounds)> = walls
            .chain(drawn)
            .map(|(s, e)| (s, e, s.bounds()))
            .collect();
        // (Within walls, the lines only divide what those enclose.)
        let walled = self.index.at(&self.areas, p).map(|r| r.bounds);
        let mut half = match walled {
            Some(b) => (p - b.min).max(b.max - p).max_element() * 1.01,
            None => 1000.0,
        };
        let mut before = 0;
        while half.is_finite() {
            let seen = Bounds {
                min: p - DVec2::splat(half),
                max: p + DVec2::splat(half),
            };
            half *= 2.0;
            let near = all
                .iter()
                .filter(|(_, _, b)| b.min.cmple(seen.max).all() && b.max.cmpge(seen.min).all());
            let (shapes, edges): (Vec<Shape>, Vec<RoomEdge>) =
                near.map(|(s, e, _)| (*s, *e)).unzip();
            if shapes.len() > most {
                return None;
            }
            let whole = shapes.len() == all.len();
            // (Nothing more to close it with than there was.)
            if shapes.len() == before && !whole {
                continue;
            }
            before = shapes.len();
            let found = regions(&shapes);
            // (One that reaches out of the box may be cut by what wasn't looked at.)
            let inside = |r: &&Region| {
                let (min, max) = (r.bounds.min, r.bounds.max);
                whole || min.cmpgt(seen.min).all() && max.cmplt(seen.max).all()
            };
            let at = crate::regions::region_at(&found, p).filter(inside);
            if at.is_some() || whole {
                return at.map(|r| Self::area(r, |k| edges[k]));
            }
        }
        None
    }
}
