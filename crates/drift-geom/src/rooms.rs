//! The areas rooms have: what the walls round a point enclose, and drawn lines where a room asks
//! for them.
//!
//! The walls are made here with no openings cut in them, so a door, however it is drawn, never
//! changes an area or lets one room run into the next.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use drift_core::{Bounds, DVec2, Document, EntityId, Part, Shape, WallId};

use crate::BoxIndex;
use crate::regions::{Edge, Region, RegionIndex, region_at, regions};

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

impl RoomArea {
    fn of(region: &Region, edges: &[RoomEdge]) -> Self {
        Self {
            region: region.clone(),
            edges: along(region, edges),
        }
    }
}

fn along(region: &Region, edges: &[RoomEdge]) -> BTreeSet<RoomEdge> {
    region.outer.sources.iter().map(|k| edges[*k]).collect()
}

/// A point inside `region`: `near` or its middle if they are, else the middle of the roomiest
/// span across it.
pub fn point_inside(region: &Region, near: DVec2) -> DVec2 {
    for p in [near, region.centroid] {
        if region.contains(p) {
            return p;
        }
    }
    let size = region.bounds.max - region.bounds.min;
    let fine = size.max_element() * 1e-4;
    let loops: Vec<Vec<DVec2>> = std::iter::once(&region.outer)
        .chain(&region.holes)
        .map(|l| l.polygon(fine))
        .collect();
    let mut levels: Vec<f64> = loops.iter().flatten().map(|p| p.y).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    // (Between two levels that corners are at, a line across it crosses only edges.)
    let step = levels.len().div_ceil(400).max(1);
    let mut best = (0.0, region.centroid);
    for w in levels.windows(2).step_by(step) {
        let y = (w[0] + w[1]) * 0.5;
        let mut xs: Vec<f64> = Vec::new();
        for l in &loops {
            for (k, a) in l.iter().enumerate() {
                let b = l[(k + 1) % l.len()];
                if (a.y > y) != (b.y > y) {
                    xs.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for x in xs.as_chunks::<2>().0 {
            let room = (x[1] - x[0]).min(w[1] - w[0]);
            if room > best.0 {
                best = (room, DVec2::new((x[0] + x[1]) * 0.5, y));
            }
        }
    }
    best.1
}

/// What the walls of a drawing enclose.
pub struct RoomWalls {
    shapes: Vec<Shape>,
    edges: Vec<RoomEdge>,
    areas: Vec<Region>,
    /// Which of the areas are the insides of walls.
    material: Vec<bool>,
    /// The other areas along each edge.
    beside: HashMap<RoomEdge, Vec<usize>>,
    index: RegionIndex,
}

impl RoomWalls {
    pub fn of(doc: &Document) -> Self {
        let (inputs, _) = crate::walls::regen::wall_inputs(doc);
        let made = crate::walls::generate(&inputs, crate::walls::regen::snap(doc));
        let (mut shapes, mut edges) = (Vec::new(), Vec::new());
        // Each face as an outline runs along it: the wall on its left.
        let mut runs: Vec<Option<Edge>> = Vec::new();
        for (wall, key) in made.loops.iter().flat_map(|l| &l.edges) {
            let piece = made.curves.get(&(*wall, *key));
            if let Some(piece) = piece
                && let Some(shape) = made.shape(piece)
            {
                shapes.push(shape);
                edges.push(RoomEdge::Face(*wall, key.seg, key.part));
                runs.push(made.edge(piece));
            }
        }
        // (One that can't be made keeps the faces it had, and they bound what they did.)
        let there: HashSet<WallId> = inputs.iter().map(|w| w.id).collect();
        for (id, wall) in doc.walls().filter(|(id, _)| !there.contains(id)) {
            for (key, e) in &wall.made.curves {
                if let Some(shape) = doc.shape(*e) {
                    shapes.push(shape);
                    edges.push(RoomEdge::Face(id, key.seg, key.part));
                    runs.push(None);
                }
            }
        }
        let areas = regions(&shapes);
        let same_way = |e: &Edge, run: &Edge| match (e, run) {
            (Edge::Line { a, b }, Edge::Line { a: p, b: q }) => (*b - *a).dot(*q - *p) > 0.0,
            (Edge::Arc { sweep: a, .. }, Edge::Arc { sweep: b, .. }) => (*a > 0.0) == (*b > 0.0),
            _ => false,
        };
        // An area runs with itself on its left too: along a wall's inside, the way it does.
        let inside = |r: &Region| {
            let mut along = r.outer.edges.iter().zip(&r.outer.sources);
            along.any(|(e, k)| runs[*k].as_ref().is_some_and(|run| same_way(e, run)))
        };
        let material: Vec<bool> = areas.iter().map(inside).collect();
        let mut beside: HashMap<RoomEdge, Vec<usize>> = HashMap::new();
        for (i, r) in areas.iter().enumerate().filter(|(i, _)| !material[*i]) {
            for e in along(r, &edges) {
                beside.entry(e).or_default().push(i);
            }
        }
        Self {
            index: RegionIndex::new(&areas),
            shapes,
            edges,
            areas,
            material,
            beside,
        }
    }

    fn place(&self, p: DVec2) -> Option<usize> {
        let at = self.index.at(&self.areas, p)?;
        self.areas.iter().position(|r| std::ptr::eq(r, at))
    }

    /// Whether `p` is inside a wall.
    pub fn in_wall(&self, p: DVec2) -> bool {
        self.place(p).is_some_and(|i| self.material[i])
    }

    /// The area the walls alone enclose round `p`.
    pub fn at(&self, p: DVec2) -> Option<RoomArea> {
        let i = self.place(p).filter(|i| !self.material[*i])?;
        Some(RoomArea::of(&self.areas[i], &self.edges))
    }

    /// The areas along any of `edges`: which, and what is along each.
    pub fn along<'a>(
        &'a self,
        edges: impl IntoIterator<Item = &'a RoomEdge>,
    ) -> impl Iterator<Item = (&'a Region, BTreeSet<RoomEdge>)> {
        let on = edges.into_iter().filter_map(|e| self.beside.get(e));
        let on: BTreeSet<usize> = on.flatten().copied().collect();
        let areas = on.into_iter().map(|i| &self.areas[i]);
        areas.map(|r| (r, along(r, &self.edges)))
    }

    /// The faces that bound them all.
    pub fn edges(&self) -> impl Iterator<Item = RoomEdge> + '_ {
        self.edges.iter().copied()
    }
}

/// What a search among lines found, and what it looked at: the same for as long as that is.
pub struct Search {
    pub area: Option<RoomArea>,
    seen: Bounds,
    print: u64,
}

/// The walls' faces and the drawn lines, together.
pub struct RoomLines {
    shapes: Vec<Shape>,
    edges: Vec<RoomEdge>,
    index: BoxIndex,
}

impl RoomLines {
    pub fn new(walls: &RoomWalls, lines: impl IntoIterator<Item = (EntityId, Shape)>) -> Self {
        let (mut shapes, mut edges) = (walls.shapes.clone(), walls.edges.clone());
        for (id, shape) in lines {
            shapes.push(shape);
            edges.push(RoomEdge::Curve(id));
        }
        Self {
            index: BoxIndex::new(shapes.iter().map(Shape::bounds)),
            shapes,
            edges,
        }
    }

    fn found(&self, on: &[usize]) -> (Vec<Region>, Vec<RoomEdge>) {
        let shapes: Vec<Shape> = on.iter().map(|k| self.shapes[*k]).collect();
        let edges = on.iter().map(|k| self.edges[*k]).collect();
        (regions(&shapes), edges)
    }

    /// Changes when anything `on` does.
    fn print(&self, on: &[usize]) -> u64 {
        let mut h = DefaultHasher::new();
        let mut put = |of: &[DVec2], n: &[f64]| {
            for v in of.iter().flat_map(|p| [p.x, p.y]).chain(n.iter().copied()) {
                v.to_bits().hash(&mut h);
            }
        };
        for k in on {
            match &self.shapes[*k] {
                Shape::Point(p) => put(&[*p], &[]),
                Shape::Line { a, b } => put(&[*a, *b], &[]),
                Shape::Circle { center, radius } => put(&[*center], &[*radius]),
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => put(&[*center], &[*radius, *start, *sweep]),
                Shape::Ellipse {
                    center,
                    major,
                    minor,
                    start,
                    sweep,
                } => put(&[*center, *major], &[*minor, *start, *sweep]),
                Shape::Bezier { p } => put(p, &[]),
            }
        }
        for k in on {
            self.edges[*k].hash(&mut h);
        }
        h.finish()
    }

    /// Whether what `search` looked at is as it was.
    pub fn as_was(&self, search: &Search) -> bool {
        self.print(&self.index.near(&search.seen)) == search.print
    }

    /// The area walls and lines enclose round `p`. Only what is about `p` is looked at, further
    /// out until an area closes; none too if that takes more than `most` curves.
    pub fn at(&self, walls: &RoomWalls, p: DVec2, most: usize) -> Search {
        // (Within walls, the lines only divide what those enclose.)
        let place = walls.place(p);
        let in_wall = place.is_some_and(|i| walls.material[i]);
        let mut half = match place.map(|i| walls.areas[i].bounds) {
            Some(b) => (p - b.min).max(b.max - p).max_element() * 1.01,
            None => 1000.0,
        };
        let mut before = 0;
        let mut round: Option<RoomArea> = None;
        loop {
            let seen = Bounds {
                min: p - DVec2::splat(half),
                max: p + DVec2::splat(half),
            };
            half *= 2.0;
            let on = self.index.near(&seen);
            let search = |area| Search {
                area,
                seen,
                print: self.print(&on),
            };
            let whole = on.len() == self.shapes.len();
            if in_wall || on.len() > most || !half.is_finite() {
                return search(None);
            }
            // (The same as in a smaller box: only what fits in it can have changed.)
            if on.len() != before {
                before = on.len();
                let (found, edges) = self.found(&on);
                round = region_at(&found, p).map(|r| RoomArea::of(r, &edges));
            }
            // (One that reaches out of the box may be cut by what wasn't looked at.)
            let fits = |a: &RoomArea| within(&a.region, &seen);
            if whole {
                // (There being nothing further out was part of the answer.)
                return Search {
                    seen: Bounds {
                        min: DVec2::NEG_INFINITY,
                        max: DVec2::INFINITY,
                    },
                    ..search(round)
                };
            }
            if round.as_ref().is_some_and(fits) {
                return search(round);
            }
        }
    }

    /// The areas wholly in `about`, less the insides of walls. None in more than `most` curves.
    pub fn areas_in(&self, walls: &RoomWalls, about: &Bounds, most: usize) -> Vec<RoomArea> {
        let on = self.index.near(about);
        if on.len() > most {
            return Vec::new();
        }
        let (found, edges) = self.found(&on);
        let there = found.iter().filter(|r| within(r, about));
        let there = there.filter(|r| !walls.in_wall(point_inside(r, r.centroid)));
        there.map(|r| RoomArea::of(r, &edges)).collect()
    }
}

fn within(region: &Region, seen: &Bounds) -> bool {
    let b = region.bounds;
    b.min.cmpgt(seen.min).all() && b.max.cmplt(seen.max).all()
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn lines(rings: &[Vec<DVec2>]) -> Vec<(EntityId, Shape)> {
        let sides = rings.iter().flat_map(|r| {
            let next = r.iter().cycle().skip(1);
            r.iter().zip(next)
        });
        let sides = sides.map(|(a, b)| Shape::Line { a: *a, b: *b });
        (0..).map(EntityId).zip(sides).collect()
    }

    #[test]
    fn a_point_inside_is_inside_however_thin_the_area() {
        // An L of legs 30 m long and 1.2 m wide: its middle is outside it.
        let l = [
            (0., 0.),
            (30e3, 0.),
            (30e3, 1200.),
            (1200., 1200.),
            (1200., 30e3),
            (0., 30e3),
        ];
        let l = l.map(|(x, y)| V(x, y)).to_vec();
        let shapes: Vec<Shape> = lines(&[l]).into_iter().map(|(_, s)| s).collect();
        let r = regions(&shapes).remove(0);
        assert!(!r.contains(r.centroid));
        let p = point_inside(&r, r.centroid);
        assert!(r.contains(p), "{p}");
    }

    #[test]
    fn an_area_that_reached_out_of_a_box_is_taken_once_it_fits() {
        // A square on its corner, all its sides in the first box, by more than are looked at.
        let square = vec![V(2121., 0.), V(0., 2121.), V(-2121., 0.), V(0., -2121.)];
        let far = (0..50).map(|k| {
            let at = V(7000.0 + f64::from(k) * 10.0, 0.0);
            vec![at, at + V(5.0, 0.0), at + V(5.0, 5.0)]
        });
        let rings: Vec<_> = std::iter::once(square).chain(far).collect();
        let walls = RoomWalls::of(&Document::new());
        let all = RoomLines::new(&walls, lines(&rings));
        let search = all.at(&walls, DVec2::ZERO, 20);
        let area = search.area.as_ref().expect("the square").region.area;
        assert!((area - 2.0 * 2121.0 * 2121.0).abs() < 1.0, "{area}");
        assert!(all.as_was(&search));
        // Something changed far off is nothing to it; a side of it changed is.
        let mut near = lines(&rings);
        near[20].1 = Shape::Line {
            a: V(8000., 9000.),
            b: V(8100., 9000.),
        };
        assert!(RoomLines::new(&walls, near.clone()).as_was(&search));
        near[0].1 = Shape::Line {
            a: V(2121., 0.),
            b: V(0., 2000.),
        };
        assert!(!RoomLines::new(&walls, near).as_was(&search));
    }
}
