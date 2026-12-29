//! The areas rooms have: what the walls round a point enclose, and drawn lines where a room asks
//! for them.
//!
//! The walls are made here with no openings cut in them, so a door, however it is drawn, never
//! changes an area or lets one room run into the next.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use drift_core::{Bounds, DVec2, Document, EntityId, LineKind, Part, Room, RoomId, Shape, WallId};

use crate::BoxIndex;
use crate::regions::{Edge, Region, region_at, regions};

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

/// A room as it is in the drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomShape {
    /// Its area. None: no closed area is round its point.
    pub area: Option<RoomArea>,
    /// The room, made before it, that has this same area: it is that one's, counted once.
    pub shares: Option<RoomId>,
}

impl RoomShape {
    /// Its area, if it is its own.
    pub fn own_area(&self) -> Option<&RoomArea> {
        self.area.as_ref().filter(|_| self.shares.is_none())
    }

    /// The same in mm².
    pub fn own(&self) -> Option<f64> {
        self.own_area().map(|a| a.region.exact_area())
    }
}

pub type RoomShapes = BTreeMap<RoomId, RoomShape>;

/// The areas of a drawing's rooms (in id order), `area_at` finding the one round a point (by the walls, or by
/// drawn lines too): the one rule for which area is whose.
pub fn room_shapes(
    rooms: &[(RoomId, Room)],
    mut area_at: impl FnMut(DVec2, bool) -> Option<RoomArea>,
) -> RoomShapes {
    // One room divided by lines divides the whole of what its walls enclose: the rest of
    // it is what the lines leave.
    let divided: Vec<RoomArea> = rooms
        .iter()
        .filter(|(_, r)| r.lines)
        .filter_map(|(_, r)| area_at(r.at, false))
        .collect();
    let mut out = RoomShapes::new();
    for (id, r) in rooms {
        let lines = r.lines || divided.iter().any(|a| a.region.contains(r.at));
        let area = area_at(r.at, lines);
        let shares = area.as_ref().and_then(|area| {
            let same = |(id, s): (&RoomId, &RoomShape)| {
                let theirs = s.own_area()?;
                let one = theirs.region.bounds == area.region.bounds
                    && theirs.region.contains(r.at)
                    && theirs.edges == area.edges;
                one.then_some(*id)
            };
            out.iter().find_map(same)
        });
        out.insert(*id, RoomShape { area, shares });
    }
    out
}

/// [`room_shapes`] found afresh, for a drawing nothing is kept for: the walls once, and the
/// lines only if a room asks for them. `walls` are the drawing's.
pub fn room_shapes_of(doc: &Document, walls: &RoomWalls) -> RoomShapes {
    let rooms: Vec<(RoomId, Room)> = doc.rooms().map(|(id, r)| (id, r.clone())).collect();
    if rooms.is_empty() {
        return RoomShapes::new();
    }
    let drawn = OnceCell::new();
    room_shapes(&rooms, |p, lines| {
        if !lines {
            return walls.at(p);
        }
        let drawn = drawn.get_or_init(|| RoomLines::of(doc, walls));
        drawn.area(&drawn.at(walls, p), p)
    })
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

/// Areas found together, so none over another, to find one at a point.
struct Areas {
    all: Vec<Region>,
    index: BoxIndex,
}

impl Areas {
    fn new(all: Vec<Region>) -> Self {
        let index = BoxIndex::new(all.iter().map(|r| r.bounds));
        Self { all, index }
    }

    /// Which `p` is in. The smallest in extent are tried first: the outline of all the walls,
    /// with a hole for each room, is slow to ask, and what is in a room isn't in it.
    fn at(&self, p: DVec2) -> Option<usize> {
        let mut on = self.index.near(&Bounds { min: p, max: p });
        let extent = |i: &usize| {
            let b = self.all[*i].bounds;
            (b.max - b.min).element_product()
        };
        on.sort_by(|a, b| extent(a).total_cmp(&extent(b)));
        on.into_iter().find(|i| self.all[*i].contains(p))
    }
}

/// What the walls of a drawing enclose.
pub struct RoomWalls {
    shapes: Vec<Shape>,
    edges: Vec<RoomEdge>,
    areas: Areas,
    /// Which of the areas are the insides of walls.
    material: Vec<bool>,
    /// The other areas along each edge.
    beside: HashMap<RoomEdge, Vec<usize>>,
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
            shapes,
            edges,
            areas: Areas::new(areas),
            material,
            beside,
        }
    }

    /// Whether `p` is inside a wall.
    pub fn in_wall(&self, p: DVec2) -> bool {
        self.areas.at(p).is_some_and(|i| self.material[i])
    }

    /// Whether the walls alone enclose `p`, and it isn't inside one.
    pub fn enclose(&self, p: DVec2) -> bool {
        // (Not asked of the walls' own insides: their outline is slow to look through.)
        let mut on = self
            .areas
            .index
            .near(&Bounds { min: p, max: p })
            .into_iter();
        on.any(|i| !self.material[i] && self.areas.all[i].contains(p))
    }

    /// The area the walls alone enclose round `p`.
    pub fn at(&self, p: DVec2) -> Option<RoomArea> {
        let i = self.areas.at(p).filter(|i| !self.material[*i])?;
        Some(RoomArea::of(&self.areas.all[i], &self.edges))
    }

    /// [`at`](Self::at), edge by edge: the area, and what each edge of its outline and then of
    /// its holes is a piece of.
    pub fn outline_at(&self, p: DVec2) -> Option<(&Region, Vec<Vec<RoomEdge>>)> {
        let i = self.areas.at(p).filter(|i| !self.material[*i])?;
        let region = &self.areas.all[i];
        let of = std::iter::once(&region.outer)
            .chain(&region.holes)
            .map(|l| l.sources.iter().map(|k| self.edges[*k]).collect());
        Some((region, of.collect()))
    }

    /// The areas along any of `edges`: which, and what is along each.
    pub fn along<'a>(
        &'a self,
        edges: impl IntoIterator<Item = &'a RoomEdge>,
    ) -> impl Iterator<Item = (&'a Region, BTreeSet<RoomEdge>)> {
        let on = edges.into_iter().filter_map(|e| self.beside.get(e));
        let on: BTreeSet<usize> = on.flatten().copied().collect();
        let areas = on.into_iter().map(|i| &self.areas.all[i]);
        areas.map(|r| (r, along(r, &self.edges)))
    }

    /// The faces that bound them all.
    pub fn edges(&self) -> impl Iterator<Item = RoomEdge> + '_ {
        self.edges.iter().copied()
    }
}

/// What a search among lines found, and what it looked at: the same for as long as that is.
pub struct Search {
    /// None if nothing closes round the point, or it is not known.
    area: Option<RoomArea>,
    /// Not known: there was too much about the point to look among for it alone.
    crowded: bool,
    seen: Bounds,
    print: u64,
}

/// The walls' faces and the drawn lines, together.
pub struct RoomLines {
    shapes: Vec<Shape>,
    edges: Vec<RoomEdge>,
    index: BoxIndex,
    /// Every area there is, once something needs it.
    whole: OnceCell<Areas>,
}

/// The most curves about a point its area is looked for among: past it, all the areas are found
/// at once, for whatever else needs them.
const NEAR_MOST: usize = 500;
/// The same in a drawing with more than [`WHOLE_MOST`].
const NEAR_MOST_OF_MANY: usize = 2_000;
/// The most curves all the areas are found among: with more there is none known where it is
/// crowded.
const WHOLE_MOST: usize = 30_000;

impl RoomLines {
    /// Among a drawing's lines: all but walls' own and construction.
    pub fn of(doc: &Document, walls: &RoomWalls) -> Self {
        let owners = doc.wall_owners();
        let drawn = doc.iter().filter(|(id, e)| {
            !e.kind.is_point() && e.style == LineKind::Solid && owners.wall(*id).is_none()
        });
        Self::new(
            walls,
            drawn.filter_map(|(id, _)| Some((id, doc.shape(id)?))),
        )
    }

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
            whole: OnceCell::new(),
        }
    }

    fn whole(&self) -> Option<&Areas> {
        let few = self.shapes.len() <= WHOLE_MOST;
        few.then(|| self.whole.get_or_init(|| Areas::new(regions(&self.shapes))))
    }

    /// The most curves to look among for one area alone.
    fn near_most(&self) -> usize {
        if self.shapes.len() <= WHOLE_MOST {
            NEAR_MOST
        } else {
            NEAR_MOST_OF_MANY
        }
    }

    /// What `search`, for the area round `p`, comes to.
    pub fn area(&self, search: &Search, p: DVec2) -> Option<RoomArea> {
        if !search.crowded {
            return search.area.clone();
        }
        let whole = self.whole()?;
        Some(RoomArea::of(&whole.all[whole.at(p)?], &self.edges))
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

    /// Look for the area walls and lines enclose round `p` ([`Self::area`]). Only what is about
    /// `p` is looked at, further out until an area closes.
    pub fn at(&self, walls: &RoomWalls, p: DVec2) -> Search {
        // (Within walls, the lines only divide what those enclose.)
        let place = walls.areas.at(p);
        let in_wall = place.is_some_and(|i| walls.material[i]);
        let mut half = match place.map(|i| walls.areas.all[i].bounds) {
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
            let crowded = !in_wall && half.is_finite() && on.len() > self.near_most();
            let search = |area| Search {
                area,
                crowded,
                seen,
                print: self.print(&on),
            };
            let whole = on.len() == self.shapes.len();
            if in_wall || crowded || !half.is_finite() {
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

    /// The areas wholly in `about`, less the insides of walls.
    pub fn areas_in(&self, walls: &RoomWalls, about: &Bounds) -> Vec<RoomArea> {
        let on = self.index.near(about);
        let few = (on.len() <= self.near_most()).then(|| self.found(&on));
        let (found, edges) = match &few {
            Some((found, edges)) => (found, edges),
            None => match self.whole() {
                Some(whole) => (&whole.all, &self.edges),
                None => return Vec::new(),
            },
        };
        let there = found.iter().filter(|r| within(r, about));
        let there = there.filter(|r| !walls.in_wall(point_inside(r, r.centroid)));
        there.map(|r| RoomArea::of(r, edges)).collect()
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
        let far = (0..1000).map(|k| {
            let at = V(7000.0 + f64::from(k) * 10.0, 0.0);
            vec![at, at + V(5.0, 0.0), at + V(5.0, 5.0)]
        });
        let rings: Vec<_> = std::iter::once(square).chain(far).collect();
        let walls = RoomWalls::of(&Document::new());
        let all = RoomLines::new(&walls, lines(&rings));
        let search = all.at(&walls, DVec2::ZERO);
        assert!(!search.crowded);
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

    #[test]
    fn an_area_with_more_in_it_than_one_search_takes_is_found_all_the_same() {
        let hall = vec![V(0., 0.), V(50e3, 0.), V(50e3, 50e3), V(0., 50e3)];
        let seats = (0..1000).map(|k| {
            let at = V(f64::from(k % 40) * 1000.0, f64::from(k / 40) * 1000.0) + V(5e3, 5e3);
            vec![at, at + V(400., 0.), at + V(400., 400.)]
        });
        let rings: Vec<_> = std::iter::once(hall).chain(seats).collect();
        let walls = RoomWalls::of(&Document::new());
        let all = RoomLines::new(&walls, lines(&rings));
        let p = V(2000.0, 2000.0);
        let search = all.at(&walls, p);
        assert!(search.crowded);
        let area = all.area(&search, p).expect("the hall").region.area;
        assert!((area - (50e3 * 50e3 - 1000.0 * 80e3)).abs() < 1.0, "{area}");
    }
}
