//! Closed regions formed by curves: the faces of the planar arrangement of lines, arcs and
//! circles, with exact areas, perimeters and centroids.
//!
//! Curves are split where they cross, and every end and crossing is snapped to one vertex
//! set with one tolerance ([`RegionTolerance`]); each curve then passes through every vertex
//! within that tolerance of it. The pieces become edges of a graph, dangling edges are
//! pruned, and faces are traced by always taking the next edge clockwise at each vertex (so
//! each bounded face is traced counter-clockwise). Edges leaving a vertex in the same
//! direction (a fillet arc tangent to its line) are ordered by curvature. A separate shape
//! inside a region becomes a hole of the smallest region containing it.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::f64::consts::TAU;

use drift_core::tolerance::{self, FLATTEN_MM};
use drift_core::{Bounds, DVec2, Shape};

use crate::intersect::intersect;

/// One piece of a curve between two vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Line {
        a: DVec2,
        b: DVec2,
    },
    /// From `start` sweeping `sweep` radians (negative = clockwise).
    Arc {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

impl Edge {
    fn reversed(&self) -> Edge {
        match *self {
            Edge::Line { a, b } => Edge::Line { a: b, b: a },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => Edge::Arc {
                center,
                radius,
                start: start + sweep,
                sweep: -sweep,
            },
        }
    }

    pub fn start(&self) -> DVec2 {
        match *self {
            Edge::Line { a, .. } => a,
            Edge::Arc {
                center,
                radius,
                start,
                ..
            } => center + radius * DVec2::from_angle(start),
        }
    }

    pub fn end(&self) -> DVec2 {
        match *self {
            Edge::Line { b, .. } => b,
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => center + radius * DVec2::from_angle(start + sweep),
        }
    }

    /// Unit direction leaving the start, and signed curvature (left turns positive).
    fn departure(&self) -> (DVec2, f64) {
        match *self {
            Edge::Line { a, b } => ((b - a).normalize(), 0.0),
            Edge::Arc {
                radius,
                start,
                sweep,
                ..
            } => {
                let t = DVec2::from_angle(start).perp() * sweep.signum();
                (t, sweep.signum() / radius)
            }
        }
    }

    pub fn length(&self) -> f64 {
        match *self {
            Edge::Line { a, b } => a.distance(b),
            Edge::Arc { radius, sweep, .. } => radius * sweep.abs(),
        }
    }

    /// Twice the signed area this edge contributes to a loop (shoelace plus the circular
    /// segment between chord and arc).
    fn area2(&self) -> f64 {
        let (p, q) = (self.start(), self.end());
        let chord = p.perp_dot(q);
        match *self {
            Edge::Line { .. } => chord,
            Edge::Arc { radius, sweep, .. } => chord + radius * radius * (sweep - sweep.sin()),
        }
    }

    /// What the edge adds to its loop's area and first moments (the integrals of x and y
    /// over the area), by Green's theorem, with `o` as the origin: exact for arcs too.
    fn moments(&self, o: DVec2) -> (f64, DVec2) {
        match *self {
            Edge::Line { a, b } => {
                let (a, b) = (a - o, b - o);
                let mx = (b.y - a.y) * (a.x * a.x + a.x * b.x + b.x * b.x) / 6.0;
                let my = -(b.x - a.x) * (a.y * a.y + a.y * b.y + b.y * b.y) / 6.0;
                (a.perp_dot(b) / 2.0, DVec2::new(mx, my))
            }
            Edge::Arc {
                center,
                radius: r,
                start,
                sweep,
            } => {
                let c = center - o;
                let (t0, t1) = (start, start + sweep);
                let (s0, c0, s1, c1) = (t0.sin(), t0.cos(), t1.sin(), t1.cos());
                let half = ((2.0 * t1).sin() - (2.0 * t0).sin()) / 4.0;
                let area = 0.5 * (r * c.x * (s1 - s0) - r * c.y * (c1 - c0) + r * r * sweep);
                let mx = 0.5
                    * r
                    * (c.x * c.x * (s1 - s0)
                        + 2.0 * c.x * r * (sweep / 2.0 + half)
                        + r * r * ((s1 - s1.powi(3) / 3.0) - (s0 - s0.powi(3) / 3.0)));
                let my = 0.5
                    * r
                    * (c.y * c.y * (c0 - c1)
                        + 2.0 * c.y * r * (sweep / 2.0 - half)
                        + r * r * ((c1.powi(3) / 3.0 - c1) - (c0.powi(3) / 3.0 - c0)));
                (area, DVec2::new(mx, my))
            }
        }
    }

    /// Points along the edge (start included, end excluded), arcs' chords within `tolerance`
    /// of them.
    pub fn flatten(&self, tolerance: f64, out: &mut Vec<DVec2>) {
        match *self {
            Edge::Line { a, .. } => out.push(a),
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let n = drift_core::shape::arc_segments(radius, sweep, tolerance);
                for k in 0..n {
                    let a = start + sweep * k as f64 / n as f64;
                    out.push(center + radius * DVec2::from_angle(a));
                }
            }
        }
    }

    /// The shape this edge covers, for drawing.
    pub fn shape(&self) -> Shape {
        match *self {
            Edge::Line { a, b } => Shape::Line { a, b },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let (s, w) = if sweep >= 0.0 {
                    (start, sweep)
                } else {
                    (start + sweep, -sweep)
                };
                Shape::Arc {
                    center,
                    radius,
                    start: s,
                    sweep: w,
                }
            }
        }
    }
}

/// A closed loop of edges, in traversal order.
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub edges: Vec<Edge>,
    /// For each edge, the index of the input curve it is a piece of.
    pub sources: Vec<usize>,
}

impl Loop {
    /// The input curves this loop runs along (indices into the `curves` given to
    /// [`regions`]), sorted and deduplicated.
    pub fn curves(&self) -> Vec<usize> {
        let mut c = self.sources.clone();
        c.sort_unstable();
        c.dedup();
        c
    }

    /// [`Self::signed_area`] measured from its own start: far from the origin the products of
    /// whole coordinates lose what it covers.
    fn area_near(&self) -> f64 {
        let o = self.edges.first().map_or(DVec2::ZERO, Edge::start);
        self.edges.iter().map(|e| e.moments(o).0).sum()
    }

    /// Signed area: positive counter-clockwise.
    pub fn signed_area(&self) -> f64 {
        self.edges.iter().map(Edge::area2).sum::<f64>() / 2.0
    }

    pub fn length(&self) -> f64 {
        self.edges.iter().map(Edge::length).sum()
    }

    /// A polygon through the loop, arcs' chords within `tolerance` of them.
    pub fn polygon(&self, tolerance: f64) -> Vec<DVec2> {
        let mut out = Vec::new();
        for e in &self.edges {
            e.flatten(tolerance, &mut out);
        }
        out
    }

    /// Whether the loop winds round `p`.
    pub fn contains(&self, p: DVec2) -> bool {
        drift_core::polygon::winding(&self.polygon(FLATTEN_MM), p) != 0
    }
}

/// A closed region: an outer boundary (counter-clockwise) and holes (clockwise).
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub outer: Loop,
    pub holes: Vec<Loop>,
    pub area: f64,
    /// Total boundary length, holes included.
    pub perimeter: f64,
    pub centroid: DVec2,
    /// Bounds of the outer boundary (for quick rejection).
    pub bounds: Bounds,
}

impl Region {
    /// The region as a copy of a block places it: a region found among the block's curves,
    /// moved, turned, scaled and mirrored as `copy` places those curves. The same as the
    /// region found among the placed curves, without finding it again for every copy.
    pub fn placed(&self, copy: &drift_core::Instance) -> Region {
        let placement = copy.placement();
        // Mirrored, each loop would run the wrong way round, so each edge is placed run
        // backwards (as `Placement` places a mirrored arc) and the loop's order reversed.
        let edge = |e: &Edge| match *e {
            Edge::Line { a, b } if copy.mirror => Edge::Line {
                a: placement.apply(b),
                b: placement.apply(a),
            },
            Edge::Line { a, b } => Edge::Line {
                a: placement.apply(a),
                b: placement.apply(b),
            },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => Edge::Arc {
                center: placement.apply(center),
                radius: radius * copy.scale.abs(),
                start: placement.arc_start(start, sweep),
                sweep,
            },
        };
        let place = |lp: &Loop| {
            let mut edges: Vec<Edge> = lp.edges.iter().map(edge).collect();
            let mut sources = lp.sources.clone();
            if copy.mirror {
                edges.reverse();
                sources.reverse();
            }
            Loop { edges, sources }
        };
        let outer = place(&self.outer);
        let bounds = loop_bounds(&outer);
        Region {
            holes: self.holes.iter().map(place).collect(),
            area: self.area * copy.scale * copy.scale,
            perimeter: self.perimeter * copy.scale.abs(),
            centroid: copy.apply(self.centroid),
            bounds,
            outer,
        }
    }

    /// The region moved by `d`: the region found among its curves moved by `d`, without
    /// finding it again (a drag moving it and everything round it as one).
    pub fn moved(&self, d: DVec2) -> Region {
        let edge = |e: &Edge| match *e {
            Edge::Line { a, b } => Edge::Line { a: a + d, b: b + d },
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => Edge::Arc {
                center: center + d,
                radius,
                start,
                sweep,
            },
        };
        let shift = |lp: &Loop| Loop {
            edges: lp.edges.iter().map(edge).collect(),
            sources: lp.sources.clone(),
        };
        Region {
            outer: shift(&self.outer),
            holes: self.holes.iter().map(shift).collect(),
            area: self.area,
            perimeter: self.perimeter,
            centroid: self.centroid + d,
            bounds: Bounds {
                min: self.bounds.min + d,
                max: self.bounds.max + d,
            },
        }
    }

    /// An axis-aligned rectangle from `min` to `max`, built directly (for a swatch, say,
    /// without finding regions among curves).
    pub fn rectangle(min: DVec2, max: DVec2) -> Region {
        let corners = [min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
        let edges = (0..4)
            .map(|i| Edge::Line {
                a: corners[i],
                b: corners[(i + 1) % 4],
            })
            .collect();
        let size = max - min;
        Region {
            outer: Loop {
                edges,
                sources: vec![0, 1, 2, 3],
            },
            holes: Vec::new(),
            area: size.x * size.y,
            perimeter: 2.0 * (size.x + size.y),
            centroid: (min + max) / 2.0,
            bounds: Bounds { min, max },
        }
    }

    /// A region from loops known exactly (a wall cluster's outline and the loops inside it),
    /// without finding regions among curves: `outer` counter-clockwise, `holes` clockwise.
    pub fn from_loops(outer: Loop, holes: Vec<Loop>) -> Region {
        let area = outer.signed_area() + holes.iter().map(Loop::signed_area).sum::<f64>();
        let perimeter = outer.length() + holes.iter().map(Loop::length).sum::<f64>();
        let mut r = Region {
            bounds: loop_bounds(&outer),
            outer,
            holes,
            area,
            perimeter,
            centroid: DVec2::ZERO,
        };
        r.centroid = centroid(&r);
        r
    }

    /// Its area as exactly as its coordinates give it, however far off they are.
    pub fn exact_area(&self) -> f64 {
        self.outer.area_near() + self.holes.iter().map(Loop::area_near).sum::<f64>()
    }

    pub fn contains(&self, p: DVec2) -> bool {
        let b = &self.bounds;
        if p.x < b.min.x || p.x > b.max.x || p.y < b.min.y || p.y > b.max.y {
            return false;
        }
        self.outer.contains(p) && !self.holes.iter().any(|h| h.contains(p))
    }
}

/// Bounds of a loop's edges.
fn loop_bounds(lp: &Loop) -> Bounds {
    lp.edges.iter().map(|e| e.shape().bounds()).collect()
}

/// The one set of tolerances a region build works with, derived from the drawing's extent
/// (its largest coordinate, which is what bounds floating-point error). Every stage uses
/// these and nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionTolerance {
    /// Points this close are one vertex; a curve end this close to another curve lies on it.
    pub snap: f64,
    /// Pieces of curve this short collapse to a point.
    pub min_edge: f64,
    /// Loops enclosing less than this are numerical noise, not faces, unless they enclose more
    /// than a strip [`snap`](Self::snap) wide along their own outline (see `is_face_area`).
    pub min_area: f64,
}

impl RegionTolerance {
    /// Tolerances for coordinates up to `extent` in size: [`tolerance::same`] and
    /// [`tolerance::AREA_NOISE`].
    pub fn for_extent(extent: f64) -> Self {
        let scale = tolerance::scale(extent);
        let snap = tolerance::same(extent);
        RegionTolerance {
            snap,
            min_edge: snap,
            min_area: tolerance::AREA_NOISE * scale * scale,
        }
    }

    /// Tolerances for a set of curves.
    pub fn for_curves(curves: &[Shape]) -> Self {
        let extent = curves
            .iter()
            .map(|c| {
                let b = c.bounds();
                b.min.abs().max(b.max.abs()).max_element()
            })
            .filter(|e| e.is_finite())
            .fold(0.0, f64::max);
        Self::for_extent(extent)
    }
}

/// The snap stage: points within `snap` of each other (transitively) become one vertex,
/// placed at the lowest of its `exact` points (curve ends given as data) if it has any, else
/// at the lowest of the others (crossings and chord points, which carry rounding: a crossing
/// of two lines that nearly run along each other can sit anywhere within the snap), lowest
/// by x, then y. Vertices are numbered in order of where they are placed. None of it depends
/// on the order the points come in. Returns the vertices and each point's vertex.
fn snap_points(points: &[DVec2], exact: &[bool], snap: f64) -> (Vec<DVec2>, Vec<usize>) {
    let n = points.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| by_position(points[a], points[b]));
    let mut parent = drift_core::polygon::UnionFind::new(n);
    // Cells as large as the snap distance: a point's neighbours are in its own cell or the
    // eight around it.
    let cell = snap.max(f64::MIN_POSITIVE);
    let key = |p: DVec2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
    let mut grid: std::collections::HashMap<
        (i64, i64),
        Vec<usize>,
        std::hash::BuildHasherDefault<CellHasher>,
    > = Default::default();
    for &i in &order {
        let p = points[i];
        let (kx, ky) = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                // Saturating: a point out at infinity has its cell at the end of i64 (#576).
                let near = (kx.saturating_add(dx), ky.saturating_add(dy));
                for &j in grid.get(&near).into_iter().flatten() {
                    if points[j].distance(p) <= snap {
                        parent.join(i, j);
                    }
                }
            }
        }
        grid.entry((kx, ky)).or_default().push(i);
    }
    // Each set's point: the first in `order` among its exact points, else its first.
    let mut chosen = vec![usize::MAX; n];
    for &i in &order {
        let r = parent.find(i);
        let c = chosen[r];
        if c == usize::MAX || (exact[i] && !exact[c]) {
            chosen[r] = i;
        }
    }
    let mut placed: Vec<usize> = (0..n).filter(|&r| chosen[r] != usize::MAX).collect();
    placed.sort_by(|&a, &b| by_position(points[chosen[a]], points[chosen[b]]));
    let mut id_of_root = vec![usize::MAX; n];
    let mut verts = Vec::with_capacity(placed.len());
    for r in placed {
        id_of_root[r] = verts.len();
        verts.push(points[chosen[r]]);
    }
    let vertex = (0..n).map(|i| id_of_root[parent.find(i)]).collect();
    (verts, vertex)
}

/// A quick hash for grid cells (the standard one is made to resist attacks, and dominated
/// the snap stage on big drawings).
#[derive(Default)]
struct CellHasher(u64);

impl std::hash::Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }
}

fn by_position(p: DVec2, q: DVec2) -> Ordering {
    p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y))
}

/// A key ordering curves by where they are, so each pair is intersected the same way round
/// whatever order the curves were given in.
fn curve_key(s: &Shape) -> [f64; 6] {
    let b = s.bounds();
    let p = match *s {
        Shape::Point(p) => p,
        Shape::Line { a, .. } => a,
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => center,
        Shape::Bezier { p } => p[0],
    };
    [b.min.x, b.min.y, b.max.x, b.max.y, p.x, p.y]
}

fn key_cmp(a: &[f64; 6], b: &[f64; 6]) -> Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.total_cmp(y))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// One piece of a curve between two snapped vertices.
struct Piece {
    edge: Edge,
    source: usize,
    from: usize,
    to: usize,
}

/// Split curves where they cross, snap every end and crossing to one vertex set, and return
/// the vertices and the pieces between them, each with the index of the curve it came from.
/// Ellipses and Béziers take part as fine chords, with a vertex at each crossing.
fn split(curves: &[Shape], tol: &RegionTolerance) -> (Vec<DVec2>, Vec<Piece>) {
    let n = curves.len();
    let pad = tol.snap;
    let mut cuts: Vec<Vec<(f64, DVec2)>> = vec![Vec::new(); n];
    let bounds: Vec<_> = curves.iter().map(Shape::bounds).collect();
    let keys: Vec<_> = curves.iter().map(curve_key).collect();
    // Sweep along x: only curves whose x ranges overlap are compared, in this order. (The
    // pairs come from a tree of the curves' boxes: a long curve would have the sweep look at
    // every curve in its x range.)
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| bounds[a].min.x.total_cmp(&bounds[b].min.x));
    let mut place = vec![0; n];
    for (k, &c) in order.iter().enumerate() {
        place[c] = k;
    }
    // The very same curve given more than once (copies duplicated in place, stacked) is
    // worked through once, and each copy takes its stops: else every copy of a curve is
    // intersected with every copy of each curve it meets, and 64 stacked copies of a
    // drawing make 64² crossings of each.
    let first_of = same_curves(curves);
    let boxes = crate::BoxIndex::new(bounds.iter().copied());
    let mut later = Vec::new();
    for (k, &first) in order.iter().enumerate() {
        if first_of[first] != first {
            continue;
        }
        let b = bounds[first];
        later.clear();
        later.extend(
            boxes
                .near(&Bounds {
                    min: b.min - DVec2::splat(pad),
                    max: b.max + DVec2::splat(pad),
                })
                .into_iter()
                .filter(|&c| place[c] > k && first_of[c] == c),
        );
        later.sort_unstable_by_key(|&c| place[c]);
        for &second in &later {
            if bounds[second].min.x > bounds[first].max.x + pad {
                break;
            }
            let (i, j) = if key_cmp(&keys[first], &keys[second])
                .then(first.cmp(&second))
                .is_lt()
            {
                (first, second)
            } else {
                (second, first)
            };
            let (a, b) = (bounds[i], bounds[j]);
            if a.max.x + pad < b.min.x
                || b.max.x + pad < a.min.x
                || a.max.y + pad < b.min.y
                || b.max.y + pad < a.min.y
            {
                continue;
            }
            // Lines lying along each other share their stretch through `vertices_on`; a
            // crossing between them is rounding (they read as a hair off parallel once
            // moved far out) and could land anywhere along it.
            if lines_along(&curves[i], &curves[j], tol.snap) {
                continue;
            }
            for h in intersect(&curves[i], &curves[j]) {
                cuts[i].push((h.t[0], h.at));
                cuts[j].push((h.t[1], h.at));
            }
        }
    }
    // A curve with copies crosses them where it crosses itself (lines along each other
    // don't), and its copies take its cuts.
    let mut copies = vec![0usize; n];
    for &f in &first_of {
        copies[f] += 1;
    }
    for c in 0..n {
        if copies[c] > 1 && !lines_along(&curves[c], &curves[c], tol.snap) {
            for h in intersect(&curves[c], &curves[c]) {
                cuts[c].push((h.t[0], h.at));
                cuts[c].push((h.t[1], h.at));
            }
        }
    }
    for c in 0..n {
        if first_of[c] != c {
            cuts[c] = cuts[first_of[c]].clone();
        }
    }
    // Each curve's stops in order along it (parameter and point): its ends, its cuts, and
    // the chord points of ellipses and Béziers. Circles wrap round to their first stop.
    let mut stops: Vec<Vec<(f64, DVec2)>> = Vec::with_capacity(n);
    for (shape, mut c) in curves.iter().zip(cuts) {
        c.sort_by(|x, y| x.0.total_cmp(&y.0));
        stops.push(match *shape {
            Shape::Line { a, b } => {
                let mut s = vec![(0.0, a)];
                s.extend(c);
                s.push((1.0, b));
                s
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let mut s = vec![(0.0, center + radius * DVec2::from_angle(start))];
                s.extend(c);
                s.push((sweep, center + radius * DVec2::from_angle(start + sweep)));
                s
            }
            Shape::Circle { center, radius } => {
                if c.is_empty() {
                    c.push((0.0, center + radius * DVec2::X));
                }
                c
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => chords_through(&c, sweep.min(TAU), 48, |t| {
                drift_core::shape::ellipse_point(center, major, minor, start + t)
            }),
            Shape::Bezier { p } => {
                chords_through(&c, 1.0, 24, |t| drift_core::shape::bezier_point(&p, t))
            }
            Shape::Point(_) => Vec::new(),
        });
    }
    let points: Vec<DVec2> = stops.iter().flatten().map(|(_, p)| *p).collect();
    // A line's ends are the data itself; every other stop is worked out.
    let exact: Vec<bool> = curves
        .iter()
        .zip(&stops)
        .flat_map(|(shape, s)| {
            let line = matches!(shape, Shape::Line { .. });
            (0..s.len()).map(move |k| line && (k == 0 || k + 1 == s.len()))
        })
        .collect();
    let (verts, vertex_of) = snap_points(&points, &exact, tol.snap);
    // The vertices in order of y (then x), for curves that span less in y than in x.
    let mut by_y: Vec<usize> = (0..verts.len()).collect();
    by_y.sort_by(|&a, &b| {
        verts[a]
            .y
            .total_cmp(&verts[b].y)
            .then(verts[a].x.total_cmp(&verts[b].x))
    });
    let mut next = 0;
    let mut pieces = Vec::new();
    for (source, (shape, s)) in curves.iter().zip(stops).enumerate() {
        let mut raw: Vec<(f64, usize)> = s
            .iter()
            .map(|(t, _)| *t)
            .zip(&vertex_of[next..])
            .map(|(t, &v)| (t, v))
            .collect();
        next += s.len();
        // Each curve also passes through every vertex within `snap` of it: where another
        // curve ends on it, or crosses a curve lying along it. So curves lying along each
        // other share the same vertices, and the stretch they share becomes one edge.
        raw.extend(vertices_on(shape, &verts, &by_y, tol.snap));
        raw.sort_by(|x, y| x.0.total_cmp(&y.0));
        // Stops at one vertex merge. The first is kept, except that the curve's far end
        // replaces a cut snapped onto it.
        let mut at: Vec<(f64, usize)> = Vec::with_capacity(raw.len());
        let count = raw.len();
        for (k, (t, v)) in raw.into_iter().enumerate() {
            let merged = at.len();
            match at.last_mut() {
                Some(last) if last.1 == v => {
                    if k + 1 == count && merged > 1 {
                        last.0 = t;
                    }
                }
                _ => at.push((t, v)),
            }
        }
        let mut push = |edge: Edge, from: usize, to: usize| {
            if from != to || edge.length() > tol.min_edge {
                pieces.push(Piece {
                    edge,
                    source,
                    from,
                    to,
                });
            }
        };
        match *shape {
            Shape::Circle { center, radius } => {
                if at.len() > 1 && at[0].1 == at[at.len() - 1].1 {
                    at.pop();
                }
                for k in 0..at.len() {
                    let (t0, u) = at[k];
                    let (t1, v) = match at.get(k + 1) {
                        Some(&next) => next,
                        None => (at[0].0 + TAU, at[0].1),
                    };
                    let edge = Edge::Arc {
                        center,
                        radius,
                        start: t0,
                        sweep: t1 - t0,
                    };
                    push(edge, u, v);
                }
            }
            Shape::Arc {
                center,
                radius,
                start,
                ..
            } => {
                for w in at.windows(2) {
                    let edge = Edge::Arc {
                        center,
                        radius,
                        start: start + w[0].0,
                        sweep: w[1].0 - w[0].0,
                    };
                    push(edge, w[0].1, w[1].1);
                }
            }
            _ => {
                for w in at.windows(2) {
                    let edge = Edge::Line {
                        a: verts[w[0].1],
                        b: verts[w[1].1],
                    };
                    push(edge, w[0].1, w[1].1);
                }
            }
        }
    }
    (verts, pieces)
}

/// For each curve, the first of the curves that are bit for bit the same as it (itself if
/// none comes before it).
fn same_curves(curves: &[Shape]) -> Vec<usize> {
    let bits = |s: &Shape| -> [u64; 9] {
        let v = |p: DVec2| [p.x.to_bits(), p.y.to_bits()];
        let f = f64::to_bits;
        match *s {
            Shape::Point(p) => {
                let [x, y] = v(p);
                [0, x, y, 0, 0, 0, 0, 0, 0]
            }
            Shape::Line { a, b } => {
                let ([ax, ay], [bx, by]) = (v(a), v(b));
                [1, ax, ay, bx, by, 0, 0, 0, 0]
            }
            Shape::Circle { center, radius } => {
                let [x, y] = v(center);
                [2, x, y, f(radius), 0, 0, 0, 0, 0]
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let [x, y] = v(center);
                [3, x, y, f(radius), f(start), f(sweep), 0, 0, 0]
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let ([x, y], [mx, my]) = (v(center), v(major));
                [4, x, y, mx, my, f(minor), f(start), f(sweep), 0]
            }
            Shape::Bezier { p } => {
                let ([a, b], [c, d], [e, g], [h, k]) = (v(p[0]), v(p[1]), v(p[2]), v(p[3]));
                [5, a, b, c, d, e, g, h, k]
            }
        }
    };
    let mut seen: std::collections::HashMap<[u64; 9], usize> =
        std::collections::HashMap::with_capacity(curves.len());
    curves
        .iter()
        .enumerate()
        .map(|(i, s)| *seen.entry(bits(s)).or_insert(i))
        .collect()
}

/// Whether two lines lie along each other: the shorter's ends within `snap` of the longer's
/// line (#296).
pub(crate) fn lines_along(a: &Shape, b: &Shape, snap: f64) -> bool {
    let (&Shape::Line { a: p, b: q }, &Shape::Line { a: r, b: s }) = (a, b) else {
        return false;
    };
    let ((p, q), (r, s)) = if p.distance_squared(q) >= r.distance_squared(s) {
        ((p, q), (r, s))
    } else {
        ((r, s), (p, q))
    };
    let d = q - p;
    let len = d.length();
    if len == 0.0 {
        return false;
    }
    let off = |x: DVec2| (x - p).perp_dot(d).abs() / len;
    off(r) <= snap && off(s) <= snap
}

/// The vertices within `snap` of the interior of `curve` (a line, arc or circle), with
/// their parameters along it.
fn vertices_on(curve: &Shape, verts: &[DVec2], by_y: &[usize], snap: f64) -> Vec<(f64, usize)> {
    let b = curve.bounds();
    let mut found = Vec::new();
    if !matches!(
        curve,
        Shape::Line { .. } | Shape::Arc { .. } | Shape::Circle { .. }
    ) {
        return found;
    }
    // Vertices are sorted by x, and `by_y` by y: only those in the curve's x range, or its y
    // range where that holds fewer, are looked at (then in the order of x).
    let (x0, x1) = (
        verts.partition_point(|p| p.x < b.min.x - snap),
        verts.partition_point(|p| p.x <= b.max.x + snap),
    );
    let (y0, y1) = (
        by_y.partition_point(|&i| verts[i].y < b.min.y - snap),
        by_y.partition_point(|&i| verts[i].y <= b.max.y + snap),
    );
    let mut inside: Vec<usize> = if y1.saturating_sub(y0) < x1.saturating_sub(x0) {
        let mut v: Vec<usize> = by_y[y0..y1.max(y0)].to_vec();
        v.sort_unstable();
        v
    } else {
        (x0..x1.max(x0)).collect()
    };
    inside.retain(|&i| {
        let p = verts[i];
        !(p.x < b.min.x - snap || p.x > b.max.x + snap)
    });
    for i in inside {
        let p = verts[i];
        if p.y < b.min.y - snap || p.y > b.max.y + snap {
            continue;
        }
        match *curve {
            Shape::Line { a, b } => {
                let d = b - a;
                let len = d.length();
                if len == 0.0 {
                    continue;
                }
                let t = (p - a).dot(d) / (len * len);
                if t > 0.0 && t < 1.0 && d.perp_dot(p - a).abs() / len <= snap {
                    found.push((t, i));
                }
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let r = p - center;
                let t = (r.y.atan2(r.x) - start).rem_euclid(TAU);
                if (r.length() - radius).abs() <= snap && t > 0.0 && t < sweep {
                    found.push((t, i));
                }
            }
            Shape::Circle { center, radius } => {
                let r = p - center;
                if (r.length() - radius).abs() <= snap {
                    found.push((r.y.atan2(r.x).rem_euclid(TAU), i));
                }
            }
            _ => {}
        }
    }
    found
}

/// A curve over parameters `0..=end` as `n` chords, plus a vertex exactly at each cut (so
/// edges of the curves crossing it meet it at a shared point).
fn chords_through(
    cuts: &[(f64, DVec2)],
    end: f64,
    n: usize,
    at: impl Fn(f64) -> DVec2,
) -> Vec<(f64, DVec2)> {
    let inner: Vec<(f64, DVec2)> = cuts
        .iter()
        .copied()
        .filter(|(t, _)| *t > 0.0 && *t < end)
        .collect();
    // A sample right beside a cut gives way to the cut's exact point (the ends stay).
    let near = end / (n as f64 * 50.0);
    let mut stops: Vec<(f64, DVec2)> = (0..=n)
        .map(|k| end * k as f64 / n as f64)
        .filter(|t| *t == 0.0 || *t == end || !inner.iter().any(|(c, _)| (c - t).abs() < near))
        .map(|t| (t, at(t)))
        .collect();
    stops.extend(inner);
    stops.sort_by(|x, y| x.0.total_cmp(&y.0));
    stops
}

/// Find the closed regions formed by `curves`, with tolerances from their extent.
///
/// The output is canonical: vertices are numbered by position, edges by their vertices,
/// and loops start at, and regions and holes are ordered by, their lowest-numbered edge.
/// So the same picture gives the same regions in the same order, whatever order the curves
/// come in (only the curve indices in [`Loop::sources`] follow the input).
pub fn regions(curves: &[Shape]) -> Vec<Region> {
    regions_with(curves, &RegionTolerance::for_curves(curves))
}

/// [`regions`] with explicit tolerances.
pub fn regions_with(curves: &[Shape], tol: &RegionTolerance) -> Vec<Region> {
    regions_in(curves, tol, &[])
}

/// [`regions`], taking each centroid from `prior` (an earlier result, for curves since
/// edited) where a region there has the very same outline and holes: a centroid is found
/// from finely flattened loops, which takes far longer than finding the region again.
/// The same result as [`regions`], bit for bit.
pub fn regions_reusing(curves: &[Shape], prior: &[Region]) -> Vec<Region> {
    regions_in(curves, &RegionTolerance::for_curves(curves), prior)
}

fn regions_in(curves: &[Shape], tol: &RegionTolerance, prior: &[Region]) -> Vec<Region> {
    let (verts, pieces) = split(curves, tol);
    // How many pieces each curve was cut into.
    let mut count = vec![0usize; curves.len()];
    for p in &pieces {
        count[p.source] += 1;
    }
    // Pieces in canonical order: each runs from its lower vertex, and they are sorted by
    // their vertices, then their middles.
    let middle = |e: &Edge| match *e {
        Edge::Line { a, b } => (a + b) * 0.5,
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => center + radius * DVec2::from_angle(start + sweep * 0.5),
    };
    let mut canon: Vec<(usize, usize, DVec2, Edge, usize)> = pieces
        .into_iter()
        .map(|p| {
            let (u, v, e) = if p.from <= p.to {
                (p.from, p.to, p.edge)
            } else {
                (p.to, p.from, p.edge.reversed())
            };
            (u, v, middle(&e), e, p.source)
        })
        .collect();
    canon.sort_by(|x, y| {
        (x.0, x.1)
            .cmp(&(y.0, y.1))
            .then(by_position(x.2, y.2))
            .then(x.4.cmp(&y.4))
    });
    // Half-edges: 2k forward, 2k+1 backward. The same edge twice (curves drawn on top of
    // each other) counts once: an edge is known by its ends and its middle. It is credited
    // to the curve cut into the fewest pieces, so a curve that spans just this piece (a
    // small shape's side along a longer line) owns it, not the longer line; each face it
    // bounds may still take another of the curves along it (see below).
    let mut half: Vec<(usize, usize, Edge)> = Vec::new(); // (from, to, geometry)
    let mut source_of: Vec<usize> = Vec::new();
    // Every curve along each edge, the one credited first.
    let mut along: Vec<Vec<usize>> = Vec::new();
    let mut middles: Vec<DVec2> = Vec::new();
    // Kept edges from `group` on share the current piece's ends.
    let (mut group, mut ends) = (0, None);
    for (u, v, mid, e, source) in canon {
        if ends != Some((u, v)) {
            (group, ends) = (source_of.len(), Some((u, v)));
        }
        if let Some(k) = (group..source_of.len()).find(|&k| middles[k].distance(mid) <= tol.snap) {
            if count[source] < count[source_of[k]] {
                source_of[k] = source;
            }
            if !along[k].contains(&source) {
                along[k].push(source);
            }
            continue;
        }
        half.push((u, v, e));
        half.push((v, u, e.reversed()));
        source_of.push(source);
        along.push(vec![source]);
        middles.push(mid);
    }
    // Prune dangling edges (vertices of degree one) repeatedly.
    let mut alive = vec![true; half.len()];
    {
        let mut degree = vec![0usize; verts.len()];
        let mut at: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
        for k in (0..half.len()).step_by(2) {
            let (u, v, _) = half[k];
            degree[u] += 1;
            degree[v] += 1;
            at[u].push(k);
            at[v].push(k);
        }
        let mut queue: Vec<usize> = (0..verts.len()).filter(|&i| degree[i] == 1).collect();
        while let Some(i) = queue.pop() {
            if degree[i] != 1 {
                continue;
            }
            let Some(&k) = at[i].iter().find(|&&k| alive[k]) else {
                continue;
            };
            alive[k] = false;
            alive[k + 1] = false;
            for end in [half[k].0, half[k].1] {
                degree[end] -= 1;
                if degree[end] == 1 {
                    queue.push(end);
                }
            }
        }
    }
    // Outgoing half-edges at each vertex, sorted counter-clockwise by direction, then
    // curvature.
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (k, (u, ..)) in half.iter().enumerate() {
        if alive[k] {
            out[*u].push(k);
        }
    }
    let mut turns: Vec<Departure> = Vec::new();
    for list in &mut out {
        // (Two edges are in order round their vertex either way.)
        if list.len() < 3 {
            continue;
        }
        turns.clear();
        turns.extend(list.iter().map(|&k| Departure::of(k, &half[k].2)));
        order_round(&mut turns, tol.snap);
        for (k, t) in list.iter_mut().zip(&turns) {
            *k = t.edge;
        }
    }
    // Trace faces: after arriving at v along h, leave by the edge just clockwise of h's twin.
    let mut used = vec![false; half.len()];
    let mut loops: Vec<Loop> = Vec::new();
    for start in 0..half.len() {
        if !alive[start] || used[start] {
            continue;
        }
        let mut lp = Vec::new();
        let mut sources = Vec::new();
        let mut edges = Vec::new();
        let mut h = start;
        let mut guard = 0;
        while !used[h] {
            used[h] = true;
            lp.push(half[h].2);
            sources.push(source_of[h / 2]);
            edges.push(h / 2);
            let v = half[h].1;
            let twin = h ^ 1;
            let list = &out[v];
            let Some(pos) = list.iter().position(|&x| x == twin) else {
                break;
            };
            h = list[(pos + list.len() - 1) % list.len()];
            guard += 1;
            if guard > half.len() {
                break;
            }
        }
        if h == start && !lp.is_empty() {
            let sources = own_curves(&sources, &edges, &along, &count);
            loops.push(Loop { edges: lp, sources });
        }
    }
    // Counter-clockwise loops bound regions; clockwise ones are outer boundaries of shapes
    // (holes when inside a region). A loop is noise when it encloses no more than `min_area`
    // or no more than a strip `snap` wide along its outline, whichever is less: rounding
    // leaves slivers no wider than the snap, and `min_area` alone, a share of the extent
    // squared, took a small real face far out for noise (a 0.016 mm lens 9.9 m out, in
    // `faces_move_with_the_drawing`).
    let mut outers: Vec<Loop> = Vec::new();
    let mut boundaries: Vec<Loop> = Vec::new();
    for lp in loops {
        let a = lp.signed_area();
        let noise = tol.min_area.min(tol.snap * lp.length());
        if a > noise {
            outers.push(lp);
        } else if a < -noise {
            boundaries.push(lp);
        }
    }
    let mut result: Vec<Region> = outers
        .into_iter()
        .map(|outer| Region {
            area: outer.signed_area(),
            perimeter: outer.length(),
            centroid: DVec2::ZERO,
            bounds: loop_bounds(&outer),
            outer,
            holes: Vec::new(),
        })
        .collect();
    // Each clockwise boundary is a hole in the smallest region strictly containing it (not
    // the face it bounds itself, which has the same outline). Regions are found by their
    // bounds in a tree, and each one's outline is flattened once. "Smallest" is by the area
    // inside the outline, fixed before any hole is taken: the area left after earlier holes
    // made a thin ring round a shape look smaller than the shape, so a hole in the shape
    // went to the ring (#438), and which did hung on the order the boundaries came in.
    let outline_area: Vec<f64> = result.iter().map(|r| r.area).collect();
    let pad = tol.snap;
    let boxes = crate::BoxIndex::new(result.iter().map(|r| r.bounds));
    let mut polygons: Vec<Option<Vec<DVec2>>> = vec![None; result.len()];
    for b in boundaries {
        let own_area = -b.signed_area();
        let own = loop_bounds(&b);
        let outline = b.polygon(FLATTEN_MM);
        let near = Bounds {
            min: own.min - DVec2::splat(pad),
            max: own.max + DVec2::splat(pad),
        };
        let mut candidates: Vec<usize> = boxes
            .near(&near)
            .into_iter()
            .filter(|&i| {
                let r = &result[i];
                outline_area[i] > own_area + tol.min_area
                    // Only regions whose bounds hold this boundary's are checked closely.
                    && r.bounds.min.x <= own.min.x + pad
                    && r.bounds.min.y <= own.min.y + pad
                    && r.bounds.max.x >= own.max.x - pad
                    && r.bounds.max.y >= own.max.y - pad
            })
            .collect();
        // The smallest first (the first of equals as listed): the first that holds it wins.
        candidates
            .sort_unstable_by(|&i, &j| outline_area[i].total_cmp(&outline_area[j]).then(i.cmp(&j)));
        let host = candidates.into_iter().find(|&i| {
            let r = &result[i];
            let poly = polygons[i].get_or_insert_with(|| r.outer.polygon(FLATTEN_MM));
            outline.iter().all(|p| {
                drift_core::polygon::winding(poly, *p) != 0 || near_outline(&r.outer, *p, tol)
            })
        });
        if let Some(i) = host {
            let r = &mut result[i];
            r.area -= own_area;
            r.perimeter += b.length();
            r.holes.push(b);
        }
    }
    // (Earlier regions by their area and perimeter, to the bit: what a region with the same
    // loops has.)
    let mut known: HashMap<(u64, u64), Vec<&Region>> = HashMap::new();
    for r in prior {
        known
            .entry((r.area.to_bits(), r.perimeter.to_bits()))
            .or_default()
            .push(r);
    }
    for r in &mut result {
        let same = known
            .get(&(r.area.to_bits(), r.perimeter.to_bits()))
            .and_then(|list| list.iter().find(|p| same_loops(p, r)));
        r.centroid = match same {
            Some(p) => p.centroid,
            None => centroid(r),
        };
    }
    result
}

/// An edge leaving a vertex: which one, its direction (radians) and its curvature there
/// (left turns positive).
struct Departure {
    edge: usize,
    angle: f64,
    curvature: f64,
}

impl Departure {
    fn of(edge: usize, geometry: &Edge) -> Self {
        let (d, curvature) = geometry.departure();
        Departure {
            edge,
            angle: d.y.atan2(d.x),
            curvature,
        }
    }
}

/// Put the edges leaving a vertex in order round it, counter-clockwise.
///
/// Edges that leave in one direction (an arc tangent to a line) are in the order they turn.
/// Directions are compared from the widest gap between them, never across it: compared as
/// `atan2` gives them, two that both point left are a whole turn apart when rounding has one
/// of them a hair below the axis, which put an arc resting on a level line on the line's
/// other side.
///
/// An arc drawn to touch a line leaves it a hair off (its ends are rounded), dips through it
/// and comes back within [`RegionTolerance::snap`], where both are one vertex: so what counts
/// is which side an edge is on once it is clear of the vertex.
fn order_round(edges: &mut [Departure], snap: f64) {
    edges.sort_by(|a, b| a.angle.total_cmp(&b.angle));
    let n = edges.len();
    let mut widest = (f64::NEG_INFINITY, 0.0);
    for k in 0..n {
        let (before, after) = (edges[(k + n - 1) % n].angle, edges[k].angle);
        let gap = after - before + if k == 0 { TAU } else { 0.0 };
        if gap > widest.0 {
            widest = (gap, after);
        }
    }
    for e in edges.iter_mut() {
        e.angle -= widest.1;
        if e.angle < 0.0 {
            e.angle += TAU;
        }
    }
    // Clear of the vertex: crossings that merged into it are within two snaps of it.
    let clear = 4.0 * snap;
    let there = |e: &Departure| e.angle + e.curvature * clear * 0.5;
    edges.sort_by(|a, b| {
        // Same direction up to rounding (an angle, not a distance): order by curvature.
        if (a.angle - b.angle).abs() <= tolerance::SAME_ANGLE {
            a.curvature.total_cmp(&b.curvature)
        } else {
            there(a).total_cmp(&there(b))
        }
    });
}

/// A loop's curves, where some of its edges lie along several (curves drawn over each other):
/// each such edge goes to the curve that bounds more of the rest of the loop, so two shapes
/// sharing part of a side each keep their own line along it (#133). Where none does, the edge
/// keeps the curve it was credited to (`sources`). `edges` are the loop's edges' indices,
/// `along` the curves along each edge, `count` the pieces each curve was cut into.
fn own_curves(
    sources: &[usize],
    edges: &[usize],
    along: &[Vec<usize>],
    count: &[usize],
) -> Vec<usize> {
    let mut own = sources.to_vec();
    for (i, &edge) in edges.iter().enumerate() {
        let curves = &along[edge];
        if curves.len() < 2 {
            continue;
        }
        let elsewhere = |c: usize| {
            sources
                .iter()
                .enumerate()
                .filter(|&(j, &s)| j != i && s == c)
                .count()
        };
        let credited = elsewhere(sources[i]);
        if let Some(best) = curves
            .iter()
            .copied()
            .filter(|&c| elsewhere(c) > credited)
            .max_by_key(|&c| {
                (
                    elsewhere(c),
                    std::cmp::Reverse(count[c]),
                    std::cmp::Reverse(c),
                )
            })
        {
            own[i] = best;
        }
    }
    own
}

fn near_outline(lp: &Loop, p: DVec2, tol: &RegionTolerance) -> bool {
    lp.edges
        .iter()
        .any(|e| crate::primitives::distance(&e.shape(), p) <= tol.snap)
}

/// Whether two regions have the same outline and holes, in the same order, to the bit (so
/// the same centroid).
fn same_loops(a: &Region, b: &Region) -> bool {
    let bits = |e: &Edge| match *e {
        Edge::Line { a, b } => [0.0, a.x, a.y, b.x, b.y, 0.0].map(f64::to_bits),
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => [1.0, center.x, center.y, radius, start, sweep].map(f64::to_bits),
    };
    let same = |p: &Loop, q: &Loop| {
        p.edges.len() == q.edges.len()
            && p.edges
                .iter()
                .zip(&q.edges)
                .all(|(e, f)| bits(e) == bits(f))
    };
    a.holes.len() == b.holes.len()
        && same(&a.outer, &b.outer)
        && a.holes.iter().zip(&b.holes).all(|(p, q)| same(p, q))
}

/// Centroid from the loops' edges, exactly (holes subtract).
fn centroid(r: &Region) -> DVec2 {
    let (mut area, mut moment) = (0.0, DVec2::ZERO);
    for lp in std::iter::once(&r.outer).chain(&r.holes) {
        // Worked relative to the loop's start, for precision far from the origin; holes run
        // clockwise, so they subtract.
        let o = lp.edges[0].start();
        let (mut a, mut m) = (0.0, DVec2::ZERO);
        for e in &lp.edges {
            let (ea, em) = e.moments(o);
            a += ea;
            m += em;
        }
        area += a;
        moment += m + o * a;
    }
    if area.abs() < 1e-300 {
        return r.outer.edges[0].start();
    }
    moment / area
}

/// The region containing `p` (the smallest one, if they nest).
pub fn region_at(regions: &[Region], p: DVec2) -> Option<&Region> {
    regions
        .iter()
        .filter(|r| r.contains(p))
        .min_by(|a, b| a.area.total_cmp(&b.area))
}

/// Regions' bounds in a tree, for [`region_at`] many times over the same regions.
pub struct RegionIndex(crate::BoxIndex);

impl RegionIndex {
    pub fn new(regions: &[Region]) -> Self {
        Self(crate::BoxIndex::new(regions.iter().map(|r| r.bounds)))
    }

    /// [`region_at`] among the `regions` this was made for.
    pub fn at<'a>(&self, regions: &'a [Region], p: DVec2) -> Option<&'a Region> {
        self.0
            .near(&Bounds { min: p, max: p })
            .into_iter()
            .map(|i| &regions[i])
            .filter(|r| r.contains(p))
            .min_by(|a, b| a.area.total_cmp(&b.area))
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;

    #[test]
    fn a_region_index_finds_what_region_at_does() {
        let mut seed = 3u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..100 {
            // Overlapping rectangles and circles on a coarse grid: shared sides, holes.
            let mut curves = Vec::new();
            for _ in 0..(2 + (rnd() * 12.0) as usize) {
                let a = DVec2::new((rnd() * 20.0).round(), (rnd() * 20.0).round());
                if rnd() < 0.3 {
                    curves.push(Shape::Circle {
                        center: a,
                        radius: 1.0 + (rnd() * 6.0).round(),
                    });
                    continue;
                }
                let b = a + DVec2::new(1.0 + (rnd() * 8.0).round(), 1.0 + (rnd() * 8.0).round());
                let c = [a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)];
                for k in 0..4 {
                    curves.push(Shape::Line {
                        a: c[k],
                        b: c[(k + 1) % 4],
                    });
                }
            }
            let found = regions(&curves);
            let index = RegionIndex::new(&found);
            for _ in 0..50 {
                let p = DVec2::new(rnd() * 30.0 - 2.0, rnd() * 30.0 - 2.0);
                assert_eq!(index.at(&found, p), region_at(&found, p));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn line(a: DVec2, b: DVec2) -> Shape {
        Shape::Line { a, b }
    }

    #[test]
    fn a_rectangle_built_directly_is_the_region_its_sides_bound() {
        let found = regions(&rect(0.0, 0.0, 40.0, 16.0));
        let built = Region::rectangle(v(0.0, 0.0), v(40.0, 16.0));
        assert_eq!(found.len(), 1);
        let r = &found[0];
        assert!((r.area - built.area).abs() < 1e-9);
        assert!((r.perimeter - built.perimeter).abs() < 1e-9);
        assert!(r.centroid.distance(built.centroid) < 1e-9);
        assert_eq!(r.bounds, built.bounds);
        let corners = |lp: &Loop| {
            let mut c: Vec<(i64, i64)> = lp
                .polygon(0.1)
                .iter()
                .map(|p| (p.x.round() as i64, p.y.round() as i64))
                .collect();
            c.sort_unstable();
            c.dedup();
            c
        };
        assert_eq!(corners(&r.outer), corners(&built.outer));
        assert!(built.contains(v(20.0, 8.0)) && !built.contains(v(41.0, 8.0)));
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Shape> {
        let c = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)];
        (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect()
    }

    #[test]
    fn stacked_copies_find_the_areas_of_one_copy() {
        // A rectangle crossed by a line, a circle and an arc: stacked copies of it (as
        // duplicating in place makes) find the same areas, credited to the first copy.
        let mut one = rect(0.0, 0.0, 40.0, 20.0);
        one.push(line(v(15.0, -5.0), v(15.0, 25.0)));
        one.push(Shape::Circle {
            center: v(30.0, 10.0),
            radius: 6.0,
        });
        one.push(Shape::Arc {
            center: v(0.0, 0.0),
            radius: 10.0,
            start: 0.0,
            sweep: PI,
        });
        let single = regions(&one);
        assert!(single.len() > 3);
        for copies in [2, 5] {
            let stacked: Vec<Shape> = (0..copies).flat_map(|_| one.iter().copied()).collect();
            let found = regions(&stacked);
            assert_eq!(found.len(), single.len(), "{copies} copies");
            for (a, b) in found.iter().zip(&single) {
                assert_eq!(a.outer.edges, b.outer.edges, "{copies} copies");
                assert_eq!(a.outer.sources, b.outer.sources, "{copies} copies");
                assert_eq!(a.area.to_bits(), b.area.to_bits(), "{copies} copies");
            }
        }
    }

    #[test]
    fn a_rectangle_is_one_region() {
        let r = regions(&rect(0.0, 0.0, 20.0, 10.0));
        assert_eq!(r.len(), 1);
        assert!((r[0].area - 200.0).abs() < 1e-9);
        assert!((r[0].perimeter - 60.0).abs() < 1e-9);
        assert!(r[0].centroid.distance(v(10.0, 5.0)) < 1e-9);
        assert!(r[0].contains(v(5.0, 5.0)) && !r[0].contains(v(25.0, 5.0)));
    }

    #[test]
    fn crossing_lines_split_into_regions_and_tails_are_ignored() {
        // A rectangle divided by a vertical line, plus a dangling tail.
        let mut curves = rect(0.0, 0.0, 20.0, 10.0);
        curves.push(line(v(8.0, -5.0), v(8.0, 15.0)));
        curves.push(line(v(20.0, 5.0), v(30.0, 5.0)));
        let r = regions(&curves);
        assert_eq!(r.len(), 2);
        let mut areas: Vec<f64> = r.iter().map(|x| x.area).collect();
        areas.sort_by(f64::total_cmp);
        assert!((areas[0] - 80.0).abs() < 1e-9 && (areas[1] - 120.0).abs() < 1e-9);
        assert!((region_at(&r, v(4.0, 5.0)).unwrap().area - 80.0).abs() < 1e-9);
    }

    #[test]
    fn circles_and_arcs_are_exact() {
        let c = regions(&[Shape::Circle {
            center: v(3.0, 4.0),
            radius: 2.0,
        }]);
        assert_eq!(c.len(), 1);
        assert!((c[0].area - PI * 4.0).abs() < 1e-12);
        assert!((c[0].perimeter - 4.0 * PI).abs() < 1e-12);
        assert!(c[0].centroid.distance(v(3.0, 4.0)) < 1e-6);
        // A D shape: a diameter closed by a half circle.
        let d = regions(&[
            line(v(-5.0, 0.0), v(5.0, 0.0)),
            Shape::Arc {
                center: v(0.0, 0.0),
                radius: 5.0,
                start: 0.0,
                sweep: PI,
            },
        ]);
        assert_eq!(d.len(), 1);
        assert!((d[0].area - PI * 12.5).abs() < 1e-12);
        // Centroid of a half disc: 4r/3π above the diameter, exactly (not from chords).
        assert!((d[0].centroid.y - 20.0 / (3.0 * PI)).abs() < 1e-12);
        assert!(d[0].centroid.x.abs() < 1e-12);
        // A ring far out: a disc of radius 3 with a hole of radius 1 off its centre.
        let far = v(5e5, -2e5);
        let ring = regions(&[
            Shape::Circle {
                center: far,
                radius: 3.0,
            },
            Shape::Circle {
                center: far + v(1.0, 0.0),
                radius: 1.0,
            },
        ]);
        let ring = region_at(&ring, far + v(-2.0, 0.0)).unwrap();
        // Moments: 9π·0 − π·1 over 8π.
        assert!(
            ring.centroid.distance(far + v(-1.0 / 8.0, 0.0)) < 1e-9,
            "{}",
            ring.centroid - far
        );
    }

    #[test]
    fn holes_subtract() {
        let mut curves = rect(0.0, 0.0, 20.0, 10.0);
        curves.push(Shape::Circle {
            center: v(10.0, 5.0),
            radius: 2.0,
        });
        let r = regions(&curves);
        assert_eq!(r.len(), 2);
        let plate = r.iter().find(|x| x.area > 100.0).unwrap();
        assert_eq!(plate.holes.len(), 1);
        assert!((plate.area - (200.0 - 4.0 * PI)).abs() < 1e-9);
        assert!(!plate.contains(v(10.0, 5.0)));
        // Clicking in the hole picks the disc.
        assert!((region_at(&r, v(10.0, 5.0)).unwrap().area - 4.0 * PI).abs() < 1e-12);
    }

    #[test]
    fn a_small_ellipse_in_an_ellipse_in_concentric_circles_is_its_hole() {
        // #438: concentric circles close together, an upright ellipse in the smallest and a
        // smaller one lying down in that, all on one centre. The rings between the circles
        // (and between the smallest circle and the upright ellipse) are smaller than the
        // upright ellipse, so a host picked by the area left after earlier holes took the
        // inner ellipse as a hole of a ring instead.
        let c = v(40.0, 30.0);
        let mut curves: Vec<Shape> = [22.0, 21.0, 20.2]
            .into_iter()
            .map(|radius| Shape::Circle { center: c, radius })
            .collect();
        for (major, minor) in [(v(0.0, 20.0), 15.0), (v(10.0, 0.0), 5.0)] {
            curves.push(Shape::Ellipse {
                center: c,
                major,
                minor,
                start: 0.0,
                sweep: TAU,
            });
        }
        let regs = regions(&curves);
        let ring = region_at(&regs, c + v(0.0, 15.0)).expect("the area between the ellipses");
        assert_eq!(ring.holes.len(), 1, "{ring:?}");
        assert!(!ring.contains(c));
        // (Ellipses are chords, so their areas are a hair short.)
        assert!(
            (ring.area / (PI * (20.0 * 15.0 - 10.0 * 5.0)) - 1.0).abs() < 0.01,
            "{}",
            ring.area
        );
        // Each ring between circles keeps just the next shape in as its hole.
        for (at, area) in [
            (21.5, PI * (22.0f64.powi(2) - 21.0f64.powi(2))),
            (20.6, PI * (21.0f64.powi(2) - 20.2f64.powi(2))),
            (20.1, PI * (20.2f64.powi(2) - 20.0 * 15.0)),
        ] {
            let r = region_at(&regs, c + v(0.0, at)).expect("a ring");
            assert_eq!(r.holes.len(), 1, "ring at {at}");
            assert!(
                (r.area / area - 1.0).abs() < 0.01,
                "ring at {at}: {} vs {area}",
                r.area
            );
        }
    }

    #[test]
    fn fillets_tangent_to_lines_trace_correctly() {
        // A 20 × 10 rectangle with one corner rounded (radius 3).
        let r = 3.0;
        let curves = vec![
            line(v(0.0, 0.0), v(20.0 - r, 0.0)),
            Shape::Arc {
                center: v(20.0 - r, r),
                radius: r,
                start: -PI / 2.0,
                sweep: PI / 2.0,
            },
            line(v(20.0, r), v(20.0, 10.0)),
            line(v(20.0, 10.0), v(0.0, 10.0)),
            line(v(0.0, 10.0), v(0.0, 0.0)),
        ];
        let regs = regions(&curves);
        assert_eq!(regs.len(), 1);
        let expected = 200.0 - (r * r - PI * r * r / 4.0);
        assert!((regs[0].area - expected).abs() < 1e-9, "{}", regs[0].area);
    }

    /// A half-round bead resting on a panel's bottom edge, its flat closed by a line: every
    /// way its start can be written. (Written from -180°, its left end leaves the edge a
    /// rounding error below the axis, a whole turn from the edge's own direction, and the
    /// drawing had no areas at all.)
    #[test]
    fn a_bead_resting_on_a_level_edge_leaves_the_panel_an_area() {
        for start in [-PI, PI, 3.0 * PI] {
            for flip in [false, true] {
                // (On the bottom edge, or under the top one.)
                let (y, start) = if flip {
                    (75.0, start - PI)
                } else {
                    (5.0, start)
                };
                let mut curves = rect(0.0, 0.0, 100.0, 80.0);
                curves.push(Shape::Arc {
                    center: v(50.0, y),
                    radius: 5.0,
                    start,
                    sweep: PI,
                });
                curves.push(line(v(45.0, y), v(55.0, y)));
                let found = regions(&curves);
                let bead = PI * 25.0 / 2.0;
                let panel = region_at(&found, v(10.0, 40.0)).map(|r| r.area);
                assert!(
                    panel.is_some_and(|a| (a - (8000.0 - bead)).abs() < 1e-6),
                    "from {start}, flipped {flip}: {panel:?}"
                );
                assert_eq!(found.len(), 2, "from {start}, flipped {flip}");
            }
        }
    }

    /// Quarter-round beads that end on a panel's sides 16 m out, tangent to them but for the
    /// rounding of their ends (up to a tenth of a thousandth): they dip through the side and come
    /// back within the snap. The panel and the beads keep their areas, whichever way it falls.
    #[test]
    fn an_arc_ending_on_an_edge_a_hair_off_tangent_leaves_the_areas_alone() {
        let mut seed = 7u64;
        let mut rnd = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for k in 0..4000 {
            let o = v(15811.4, 2552.7);
            let (w, h, r) = (384.2, 700.0, 3.0 + (rnd() * 90.0).round() / 10.0);
            let c = [o, o + v(w, 0.0), o + v(w, h), o + v(0.0, h)];
            let mut curves = rect(o.x, o.y, o.x + w, o.y + h);
            let side = k % 4;
            let along = (c[(side + 1) % 4] - c[side]).normalize();
            let into = along.perp();
            let touch = (c[side] + c[(side + 1) % 4]) * 0.5;
            let off = v(rnd() - 0.5, rnd() - 0.5) * 2e-4 * rnd();
            let center = touch + into * r + off;
            let back = k % 8 >= 4;
            let (start, end) = if back {
                (along.to_angle() + PI, center - along * r)
            } else {
                (along.to_angle() - PI / 2.0, center + along * r)
            };
            curves.push(Shape::Arc {
                center,
                radius: r,
                start: DVec2::from_angle(start).to_angle(),
                sweep: PI / 2.0,
            });
            curves.push(line(end, touch + into * 2.0 * r));
            curves.push(line(touch + into * 2.0 * r, touch));
            let found = regions(&curves);
            let all: f64 = found.iter().map(|r| r.area).sum();
            // (Ends within the snap of one vertex leave a loop open by that much, which this far
            // out is a tenth of a square millimetre of shoelace; a lost area is thousands.)
            assert!((all - w * h).abs() < 0.5, "{k}: {all} of {}", w * h);
            assert!(
                region_at(&found, o + v(10.0, 10.0)).is_some(),
                "{k}: the panel has no area"
            );
        }
    }

    /// The fourth side of an area is two lines end to end, where another line ends too.
    #[test]
    fn a_side_of_two_lines_end_to_end_closes_an_area() {
        let (left, right) = (15811.4, 16195.575);
        let curves = [
            line(v(left, 2552.7), v(right, 2552.7)),
            line(v(right, 2552.7), v(right, 0.0)),
            line(v(right, 0.0), v(left, 0.0)),
            line(v(left, 0.0), v(left, 2533.65)),
            line(v(left, 2533.65), v(left, 2552.7)),
            line(v(left, 2533.65), v(15000.0, 2533.65)),
        ];
        let found = regions(&curves);
        assert_eq!(found.len(), 1);
        assert!((found[0].area - (right - left) * 2552.7).abs() < 1e-3);
    }

    #[test]
    fn loops_name_their_source_curves() {
        let mut curves = rect(0.0, 0.0, 20.0, 10.0);
        curves.push(Shape::Circle {
            center: v(10.0, 5.0),
            radius: 2.0,
        });
        let regs = regions(&curves);
        let plate = regs.iter().find(|r| !r.holes.is_empty()).expect("plate");
        assert_eq!(plate.outer.curves(), vec![0, 1, 2, 3]);
        assert_eq!(plate.holes[0].curves(), vec![4]);
        assert_eq!(plate.outer.sources.len(), plate.outer.edges.len());
    }

    #[test]
    fn abutting_rectangles_with_overlapping_edges_stay_two_regions() {
        // Side by side, each with its own copy of the shared wall.
        let mut curves = rect(0.0, 0.0, 10.0, 10.0);
        curves.extend(rect(10.0, 0.0, 20.0, 10.0));
        let found = regions(&curves);
        let mut areas: Vec<f64> = found.iter().map(|r| r.area).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!(areas.iter().all(|a| (a - 100.0).abs() < 1e-9), "{areas:?}");
        // A taller neighbour: its wall overlaps only part of the way.
        let mut curves = rect(0.0, 0.0, 10.0, 10.0);
        curves.extend(rect(10.0, -5.0, 20.0, 20.0));
        let found = regions(&curves);
        let mut areas: Vec<f64> = found.iter().map(|r| r.area).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!(
            (areas[0] - 100.0).abs() < 1e-9 && (areas[1] - 250.0).abs() < 1e-9,
            "{areas:?}"
        );
        // The same rectangle drawn twice is one region, not two stacked.
        let mut curves = rect(0.0, 0.0, 10.0, 10.0);
        curves.extend(rect(0.0, 0.0, 10.0, 10.0));
        let found = regions(&curves);
        assert_eq!(found.len(), 1);
        assert!((found[0].area - 100.0).abs() < 1e-9);
    }

    #[test]
    fn an_overlapped_piece_belongs_to_the_curve_that_spans_it() {
        // A small square in a big square's corner, its right and top sides along the big
        // square's (#120): the corner region is bounded by the small square's own sides.
        let mut curves = rect(0.0, 0.0, 100.0, 100.0);
        curves.extend(rect(50.0, 50.0, 100.0, 100.0));
        let found = regions(&curves);
        assert_eq!(found.len(), 2);
        let corner = region_at(&found, v(75.0, 75.0)).expect("corner");
        assert_eq!(corner.outer.curves(), vec![4, 5, 6, 7]);
        let l_shape = region_at(&found, v(25.0, 25.0)).expect("L");
        assert_eq!(l_shape.outer.curves(), vec![0, 1, 2, 3, 4, 7]);
        // Drawn the other way round, the same.
        let mut curves = rect(50.0, 50.0, 100.0, 100.0);
        curves.extend(rect(0.0, 0.0, 100.0, 100.0));
        let found = regions(&curves);
        let corner = region_at(&found, v(75.0, 75.0)).expect("corner");
        assert_eq!(corner.outer.curves(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn rectangles_sharing_part_of_a_side_each_keep_their_own_line_along_it() {
        // A below, B above and shifted right: A's top and B's bottom overlap from 50 to 100,
        // each cut once by the other's corner, a tie for "fewest pieces" (#133).
        for b_first in [false, true] {
            let (a, b) = (
                rect(0.0, 0.0, 100.0, 100.0),
                rect(50.0, 100.0, 150.0, 200.0),
            );
            let curves: Vec<Shape> = if b_first {
                b.iter().chain(&a).copied().collect()
            } else {
                a.iter().chain(&b).copied().collect()
            };
            let (of_a, of_b) = if b_first {
                (vec![4, 5, 6, 7], vec![0, 1, 2, 3])
            } else {
                (vec![0, 1, 2, 3], vec![4, 5, 6, 7])
            };
            let found = regions(&curves);
            let lower = region_at(&found, v(25.0, 25.0)).expect("A");
            let upper = region_at(&found, v(125.0, 175.0)).expect("B");
            assert_eq!(lower.outer.curves(), of_a, "B first: {b_first}");
            assert_eq!(upper.outer.curves(), of_b, "B first: {b_first}");
        }
    }

    /// The lower half of a circle, its diameter, and a curve ending on the arc's interior
    /// (#100).
    fn half_disc_with_lock(lock: Shape) -> Vec<Shape> {
        vec![
            Shape::Arc {
                center: v(0.0, 0.0),
                radius: 100.0,
                start: PI,
                sweep: PI,
            },
            line(v(-100.0, 0.0), v(100.0, 0.0)),
            lock,
        ]
    }

    #[test]
    fn a_bezier_ending_on_an_arc_is_a_junction() {
        // (60, -80) lies exactly on the circle, so the Bézier and the arc enclose a lock
        // shape, and the half disc beside it stays whole (#100).
        let regs = regions(&half_disc_with_lock(Shape::Bezier {
            p: [
                v(100.0, 0.0),
                v(160.0, -20.0),
                v(150.0, -70.0),
                v(60.0, -80.0),
            ],
        }));
        let lock = region_at(&regs, v(120.0, -40.0)).expect("lock");
        assert!((lock.area - 2715.9).abs() < 1.0, "{}", lock.area);
        let disc = region_at(&regs, v(0.0, -50.0)).expect("half disc");
        assert!((disc.area - PI * 5000.0).abs() < 1e-6, "{}", disc.area);
        assert_eq!(regs.len(), 2);
        // Control: a polyline through the control points was already found. Its area is
        // the 5000 polygon less the circular segment the arc cuts off (636.5).
        let mut curves = half_disc_with_lock(line(v(100.0, 0.0), v(160.0, -20.0)));
        curves.push(line(v(160.0, -20.0), v(150.0, -70.0)));
        curves.push(line(v(150.0, -70.0), v(60.0, -80.0)));
        let regs = regions(&curves);
        let lock = region_at(&regs, v(120.0, -40.0)).expect("polyline lock");
        assert!((lock.area - 4363.52).abs() < 0.01, "{}", lock.area);
        assert!(region_at(&regs, v(0.0, -50.0)).is_some());
        // Control: a Bézier ending on a line's interior.
        let mut curves = rect(0.0, 0.0, 200.0, 100.0);
        curves.push(Shape::Bezier {
            p: [v(0.0, 0.0), v(60.0, 80.0), v(120.0, 80.0), v(150.0, 0.0)],
        });
        let regs = regions(&curves);
        assert_eq!(
            regs.len(),
            2,
            "{:?}",
            regs.iter().map(|r| r.area).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_vertex_sits_on_a_curve_end_not_on_a_crossing_beside_it() {
        // Two rectangles sharing their bottom side and part of their left and right sides,
        // turned, shrunk and moved 9 m off: the sides that lie along each other cross a few
        // micrometres off their shared corner, inside the snap. The corner stays where the
        // lines end (it once moved to the crossing, and areas with it).
        let rects = [(v(6.0, 8.0), v(9.0, 9.0)), (v(6.0, 8.0), v(9.0, 12.0))];
        let rot = DVec2::from_angle(0.4302038202076902);
        let (scale, at) = (
            0.13183159374892753,
            v(-2821.451703025482, -8510.411688185979),
        );
        let f = |p: DVec2| rot.rotate(p * scale) + at;
        let mut ends = Vec::new();
        let mut shapes = Vec::new();
        for (lo, hi) in rects {
            let c = [lo, v(hi.x, lo.y), hi, v(lo.x, hi.y)].map(f);
            for k in 0..4 {
                shapes.push(line(c[k], c[(k + 1) % 4]));
                ends.push(c[k]);
            }
        }
        let found = regions(&shapes);
        assert_eq!(found.len(), 2);
        for r in &found {
            for e in &r.outer.edges {
                assert!(ends.contains(&e.start()), "{} is no curve end", e.start());
            }
        }
        let mut areas: Vec<f64> = found.iter().map(|r| r.area).collect();
        areas.sort_by(f64::total_cmp);
        for (got, want) in areas.iter().zip([3.0, 9.0]) {
            // (Rounding at 9 m leaves ~1e-9; the corner at the crossing was off by 1e-6.)
            let want = want * scale * scale;
            assert!((got - want).abs() < 1e-8, "{got} vs {want}");
        }
    }

    #[test]
    fn a_region_placed_by_a_quarter_turn_is_bit_identical_to_its_placed_curves() {
        // A half disc: a line along the bottom and an arc over the top.
        let shapes = [
            line(v(-10.0, 0.0), v(10.0, 0.0)),
            Shape::Arc {
                center: v(0.0, 0.0),
                radius: 10.0,
                start: 0.0,
                sweep: PI,
            },
        ];
        let found = regions(&shapes);
        let disc = region_at(&found, v(0.0, 5.0)).unwrap().clone();
        for angle in [0.0, 90.0, 180.0, 270.0, -90.0, 450.0] {
            for mirror in [false, true] {
                let mut copy =
                    drift_core::Instance::new(drift_core::BlockId::default(), v(1e5, -3e4));
                copy.angle = angle;
                copy.scale = 2.0;
                copy.mirror = mirror;
                let what = format!("angle {angle}, mirror {mirror}");
                let got = disc.placed(&copy);
                let Some(Edge::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                }) = got
                    .outer
                    .edges
                    .iter()
                    .find(|e| matches!(e, Edge::Arc { .. }))
                    .copied()
                else {
                    panic!("an arc edge ({what})");
                };
                // The placed arc curve, as a copy's curves are drawn and exported.
                let Shape::Arc {
                    center: c,
                    radius: r,
                    start: s,
                    sweep: w,
                } = copy.apply_shape(&shapes[1])
                else {
                    panic!("an arc ({what})");
                };
                assert_eq!((center, radius, start, sweep), (c, r, s, w), "{what}");
                // Its line ends are the placed points, exactly.
                let ends: Vec<DVec2> = got
                    .outer
                    .edges
                    .iter()
                    .filter_map(|e| match *e {
                        Edge::Line { a, b } => Some([a, b]),
                        Edge::Arc { .. } => None,
                    })
                    .flatten()
                    .collect();
                for p in [v(-10.0, 0.0), v(10.0, 0.0)] {
                    assert!(ends.contains(&copy.apply(p)), "{what}: {ends:?}");
                }
            }
        }
    }

    #[test]
    fn a_region_placed_by_a_copy_is_the_region_among_its_placed_curves() {
        // A plate with a round bump on top and a hole, as a block's curves.
        let mut shapes = vec![
            line(v(0.0, 0.0), v(60.0, 0.0)),
            line(v(60.0, 0.0), v(60.0, 30.0)),
            line(v(60.0, 30.0), v(40.0, 30.0)),
            Shape::Arc {
                center: v(30.0, 30.0),
                radius: 10.0,
                start: 0.0,
                sweep: PI,
            },
            line(v(20.0, 30.0), v(0.0, 30.0)),
            line(v(0.0, 30.0), v(0.0, 0.0)),
        ];
        shapes.extend(rect(5.0, 5.0, 15.0, 15.0));
        let found = regions(&shapes);
        let plate = region_at(&found, v(30.0, 5.0)).unwrap().clone();
        assert!(!plate.holes.is_empty());
        for (angle, scale, mirror) in [
            (0.0, 1.0, false),
            (30.0, 2.0, false),
            (90.0, 0.5, true),
            (200.0, 1.5, true),
        ] {
            let mut copy =
                drift_core::Instance::new(drift_core::BlockId::default(), v(1000.0, -40.0));
            copy.angle = angle;
            copy.scale = scale;
            copy.mirror = mirror;
            let placed_shapes: Vec<Shape> = shapes.iter().map(|s| copy.apply_shape(s)).collect();
            let again = regions(&placed_shapes);
            let want = region_at(&again, copy.apply(v(30.0, 5.0))).unwrap();
            let got = plate.placed(&copy);
            let what = format!("angle {angle}, scale {scale}, mirror {mirror}");
            assert!((got.area - want.area).abs() < 1e-6 * want.area, "{what}");
            assert!(
                (got.perimeter - want.perimeter).abs() < 1e-6 * want.perimeter,
                "{what}"
            );
            assert!(got.centroid.distance(want.centroid) < 1e-6, "{what}");
            assert!(got.bounds.min.distance(want.bounds.min) < 1e-6, "{what}");
            assert!(got.bounds.max.distance(want.bounds.max) < 1e-6, "{what}");
            // Inside the plate, in its hole, in its bump, beside the bump, outside it.
            for (p, inside) in [
                (v(30.0, 5.0), true),
                (v(10.0, 10.0), false),
                (v(30.0, 35.0), true),
                (v(10.0, 35.0), false),
                (v(50.0, 25.0), true),
                (v(-5.0, 5.0), false),
            ] {
                let w = copy.apply(p);
                assert_eq!(got.contains(w), inside, "{what} at {p}");
                assert_eq!(want.contains(w), inside, "{what} at {p} (found)");
            }
            // Its outline runs counter-clockwise, as found ones do.
            let poly = got.outer.polygon(0.05);
            let signed: f64 = (0..poly.len())
                .map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()]))
                .sum();
            assert!(signed > 0.0, "{what}");
        }
    }

    #[test]
    fn curves_reaching_infinity_do_not_overflow_the_snap_grid() {
        // Crossings out at (or near) infinity put their snap cells at the ends of i64; looking
        // in the cells next to them must not overflow.
        let big = Shape::Circle {
            center: v(1e308, 0.0),
            radius: 1e308,
        };
        let _ = regions(&[big, line(v(-1e308, 0.0), v(1e308, 0.0))]);
        let inf = v(f64::INFINITY, 0.0);
        let _ = regions(&[
            line(v(0.0, 0.0), inf),
            line(v(0.0, 0.0), v(0.0, 1.0)),
            line(v(0.0, 1.0), inf),
        ]);
    }
}
