//! Geometry found from the model: wall footprints, rooms, poché and elevations.
//!
//! Rooms are the bounded faces of the planar graph of wall centrelines. Each wall is two
//! half-edges; walking them with the face on the left (at a node, the next wall clockwise
//! from the one arrived on) gives every face once. A face's outline is that walk moved to the
//! wall faces: where two walls meet, their face lines are intersected (a mitre, whatever the
//! thicknesses or the angle); at the end of a wall that stops in a room the outline goes
//! square round the end.

use std::collections::BTreeMap;

use glam::DVec2;

use crate::{
    FaceId, Host, Item, NodeId, Opening, Project, RoomId, Side, WallId, WallScheme, face_key,
};

/// Directions closer than this (as a cross product of unit vectors) are parallel.
const PARALLEL: f64 = 1e-7;
/// A mitre on the outside of a sharp corner is cut square past this many half-thicknesses.
const MITRE_LIMIT: f64 = 4.0;
/// An enclosed area smaller than this (square inches clear of the walls) is no room.
const MIN_ROOM_AREA: f64 = 1.0;
/// Points nearer than this are one point of an outline.
const SAME: f64 = 1e-9;

/// A wall's lines in plan.
#[derive(Clone, Debug, PartialEq)]
pub struct WallGeom {
    /// Centreline ends.
    pub a: DVec2,
    pub b: DVec2,
    /// Unit direction a→b.
    pub dir: DVec2,
    pub length: f64,
    /// Each face's ends as mitred, in a→b order.
    pub left: [DVec2; 2],
    pub right: [DVec2; 2],
    /// Its plan footprint, counter-clockwise: mitred at corners, butted at a T, square at a
    /// free end.
    pub outline: Vec<DVec2>,
}

/// A piece of a room's outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub face: FaceId,
    /// Along the face, the room on the left.
    pub from: DVec2,
    pub to: DVec2,
    /// Unit normal into the room.
    pub inward: DVec2,
}

/// A room's shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomGeom {
    /// Every wall face the room sees, those of walls standing free inside it included.
    pub outline: Vec<Edge>,
    /// Its outer outline along the wall faces, counter-clockwise.
    pub polygon: Vec<DVec2>,
    /// Clear floor area (what stands free inside taken off).
    pub area: f64,
    pub centroid: DVec2,
    /// The outlines of walls standing free inside the room, clockwise.
    pub holes: Vec<Vec<DVec2>>,
    /// The square ends of walls that stop in the room (a wing wall's end, both ends of a wall
    /// standing free). `face` is the face of that wall the outline runs along up to the end:
    /// an end is not a face of its own, and is finished like that one. Not in `outline`.
    pub ends: Vec<Edge>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Derived {
    pub walls: BTreeMap<WallId, WallGeom>,
    pub rooms: BTreeMap<RoomId, RoomGeom>,
    pub room_of: BTreeMap<FaceId, RoomId>,
    /// All walls as one area for poché: outer rings (counter-clockwise) each followed by its
    /// holes (clockwise).
    pub poche: Vec<Vec<Vec<DVec2>>>,
}

/// Half of a wall: the wall walked one way, its face on the left.
#[derive(Clone, Copy)]
struct Half {
    face: FaceId,
    from: NodeId,
    p0: DVec2,
    dir: DVec2,
    /// Half the wall's thickness.
    half: f64,
}

/// A bounded face of the wall graph.
pub(crate) struct TopoFace {
    /// Every wall face that looks into it.
    pub sides: Vec<FaceId>,
    /// The nodes round its outer boundary, in order.
    pub nodes: Vec<NodeId>,
    /// The same as points: its boundary along the centrelines.
    pub centre: Vec<DVec2>,
    pub centre_area: f64,
    pub geom: RoomGeom,
    /// It is a room: a simple outline with floor inside.
    pub ok: bool,
}

/// The wall graph worked out: what [`derive`] and the edits of [`crate::graph`] both need.
pub(crate) struct Topo {
    pub walls: BTreeMap<WallId, WallGeom>,
    pub faces: Vec<TopoFace>,
    pub poche: Vec<Vec<Vec<DVec2>>>,
}

impl Topo {
    /// The face `at` is in: the smallest whose centrelines go round it.
    pub fn locate(&self, at: DVec2) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, f) in self.faces.iter().enumerate() {
            if inside(&f.centre, at)
                && best.is_none_or(|b| f.centre_area < self.faces[b].centre_area)
            {
                best = Some(i);
            }
        }
        best
    }
}

/// Where the faces of two walls meet at the node between them, walking in on `e` and out on
/// `o`: the end of `e`'s face and the start of `o`'s (the same point at a mitre).
fn corner(e: &Half, o: &Half) -> (DVec2, DVec2) {
    let v = o.p0;
    let a = v + e.dir.perp() * e.half;
    let b = v + o.dir.perp() * o.half;
    let c = e.dir.perp_dot(o.dir);
    if c.abs() < PARALLEL {
        // Straight on (a step if the thicknesses differ) or back round a free end.
        return (a, b);
    }
    let s = (b - a).perp_dot(o.dir) / c;
    let m = a + e.dir * s;
    if c < 0.0 && (m - v).length() > MITRE_LIMIT * e.half.max(o.half) {
        return (a, b);
    }
    (m, m)
}

/// The middle of the square cut across a corner too sharp to mitre, if this corner is one.
fn cut_middle(e: &Half, o: &Half) -> Option<DVec2> {
    if e.dir.perp_dot(o.dir).abs() < PARALLEL {
        return None;
    }
    let (a, b) = corner(e, o);
    (a.distance(b) > SAME).then(|| (a + b) / 2.0)
}

fn push_point(ring: &mut Vec<DVec2>, p: DVec2) {
    if ring.last().is_none_or(|l| l.distance(p) > SAME) {
        ring.push(p);
    }
}

fn close_ring(ring: &mut Vec<DVec2>) {
    while ring.len() > 1 && ring[0].distance(ring[ring.len() - 1]) <= SAME {
        ring.pop();
    }
}

/// Twice-halved shoelace: positive for a counter-clockwise ring.
pub(crate) fn signed_area(ring: &[DVec2]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i].perp_dot(ring[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

fn area_centroid(ring: &[DVec2]) -> (f64, DVec2) {
    let n = ring.len();
    let (mut a, mut c) = (0.0, DVec2::ZERO);
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let w = p.perp_dot(q);
        a += w;
        c += (p + q) * w;
    }
    (a / 2.0, c / 3.0)
}

/// Whether `at` is inside a ring (even-odd).
pub(crate) fn inside(ring: &[DVec2], at: DVec2) -> bool {
    let n = ring.len();
    let mut within = false;
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        if (p.y > at.y) != (q.y > at.y) && at.x < p.x + (at.y - p.y) / (q.y - p.y) * (q.x - p.x) {
            within = !within;
        }
    }
    within
}

fn point_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let l2 = ab.length_squared();
    if l2 <= 0.0 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn segments_apart(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> f64 {
    let o = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return 0.0;
    }
    point_segment(a, c, d)
        .min(point_segment(b, c, d))
        .min(point_segment(c, a, b))
        .min(point_segment(d, a, b))
}

/// Whether a ring neither crosses nor touches itself.
pub(crate) fn is_simple(ring: &[DVec2]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        let (u, v) = (b - a, c - b);
        if u.dot(v) < 0.0 && u.perp_dot(v).abs() <= 1e-9 * u.length() * v.length() {
            return false; // folds back on itself
        }
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if segments_apart(a, b, ring[j], ring[(j + 1) % n]) < 1e-7 {
                return false;
            }
        }
    }
    true
}

/// Whether `at` is on the room's floor.
pub fn contains(g: &RoomGeom, at: DVec2) -> bool {
    inside(&g.polygon, at) && !g.holes.iter().any(|h| inside(h, at))
}

/// A point well inside the room, for a label or a seed (the centroid of an L-shaped room can
/// be outside it).
pub fn interior_point(g: &RoomGeom) -> DVec2 {
    if contains(g, g.centroid) {
        return g.centroid;
    }
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &g.polygon {
        lo = lo.min(p.y);
        hi = hi.max(p.y);
    }
    let mut best = (0.0, g.centroid);
    for f in [0.5, 0.25, 0.75, 0.125, 0.375, 0.625, 0.875] {
        let y = lo + (hi - lo) * f;
        let mut xs: Vec<f64> = Vec::new();
        for ring in std::iter::once(&g.polygon).chain(g.holes.iter()) {
            let n = ring.len();
            for i in 0..n {
                let (p, q) = (ring[i], ring[(i + 1) % n]);
                if (p.y > y) != (q.y > y) {
                    xs.push(p.x + (y - p.y) / (q.y - p.y) * (q.x - p.x));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            if pair[1] - pair[0] > best.0 {
                best = (pair[1] - pair[0], DVec2::new((pair[0] + pair[1]) / 2.0, y));
            }
        }
    }
    best.1
}

struct Net {
    halves: Vec<Half>,
    /// The half-edges out of each node, counter-clockwise.
    fans: BTreeMap<NodeId, Vec<usize>>,
    slot: Vec<usize>,
}

impl Net {
    fn fan(&self, node: NodeId) -> &[usize] {
        self.fans.get(&node).map_or(&[], |f| f.as_slice())
    }
    /// The half-edge after `h` round its face: the next clockwise from the way back.
    fn next(&self, h: usize) -> usize {
        let back = h ^ 1;
        let fan = self.fan(self.halves[back].from);
        fan[(self.slot[back] + fan.len() - 1) % fan.len()]
    }
    /// The half-edge before `o` round its face.
    fn pred(&self, o: usize) -> usize {
        let fan = self.fan(self.halves[o].from);
        fan[(self.slot[o] + 1) % fan.len()] ^ 1
    }
    /// Whether another wall carries straight on from `o`'s start, the other way.
    fn continues(&self, o: usize) -> bool {
        let d = self.halves[o].dir;
        self.fan(self.halves[o].from).iter().any(|&x| {
            x != o
                && self.halves[x].dir.dot(d) < 0.0
                && self.halves[x].dir.perp_dot(d).abs() < PARALLEL
        })
    }
    /// Whether `o` starts as the stem of a T: the walls either side of it are one straight run.
    fn butts(&self, o: usize) -> bool {
        let fan = self.fan(self.halves[o].from);
        if fan.len() < 3 {
            return false;
        }
        let i = self.slot[o];
        let (l, r) = (
            self.halves[fan[(i + 1) % fan.len()]].dir,
            self.halves[fan[(i + fan.len() - 1) % fan.len()]].dir,
        );
        l.dot(r) < 0.0 && l.perp_dot(r).abs() < PARALLEL
    }
    /// The points a wall's footprint takes between its two face ends at the start of `o`,
    /// going from `o`'s left face to its right, so that the footprints at a node fit together
    /// with nothing covered twice: square across where the wall carries on alone or is the
    /// through wall of a T, nothing for the stem of a T, at a corner or at a free end, and
    /// otherwise (three walls that are no T, or four and more) the node itself. Where a sharp
    /// corner's mitre is cut square, each wall has the cut to its middle.
    fn end_points(&self, o: usize) -> Vec<DVec2> {
        let h = &self.halves[o];
        let fan = self.fan(h.from);
        let n = fan.len();
        let mut points = Vec::with_capacity(4);
        // The corner with the wall before `o` round its face, on `o`'s left.
        if n >= 2 {
            let before = &self.halves[self.pred(o)];
            if let Some(mid) = cut_middle(before, h) {
                points.push(mid);
            }
        }
        if (n == 2 || n == 3) && self.continues(o) {
            let side = h.dir.perp() * h.half;
            points.push(h.p0 + side);
            points.push(h.p0 - side);
        } else if n >= 4 || (n == 3 && !self.butts(o)) {
            points.push(h.p0);
        } else if n == 3 {
            // The stem of a T on walls of two thicknesses: its end steps as their faces do.
            let i = self.slot[o];
            let (l, r) = (
                self.halves[fan[(i + 1) % n]].half,
                self.halves[fan[(i + n - 1) % n]].half,
            );
            if (l - r).abs() > SAME {
                points.push(h.p0 + h.dir * l);
                points.push(h.p0 + h.dir * r);
            }
        }
        // The corner with the wall after `o`'s other side, on `o`'s right.
        if n >= 2 {
            let back = &self.halves[o ^ 1];
            let after = &self.halves[self.next(o ^ 1)];
            if let Some(mid) = cut_middle(back, after) {
                points.push(mid);
            }
        }
        points
    }
}

fn net(p: &Project) -> Net {
    let mut halves = Vec::with_capacity(p.walls.len() * 2);
    for (&id, w) in &p.walls {
        let (Some(na), Some(nb)) = (p.nodes.get(&w.a), p.nodes.get(&w.b)) else {
            continue;
        };
        let v = nb.at - na.at;
        let len = v.length();
        if w.a == w.b || !len.is_finite() || len < 1e-9 {
            continue;
        }
        let dir = v / len;
        let half = if w.thickness.is_finite() {
            w.thickness.max(0.0) / 2.0
        } else {
            0.0
        };
        halves.push(Half {
            face: FaceId {
                wall: id,
                side: Side::Left,
            },
            from: w.a,
            p0: na.at,
            dir,
            half,
        });
        halves.push(Half {
            face: FaceId {
                wall: id,
                side: Side::Right,
            },
            from: w.b,
            p0: nb.at,
            dir: -dir,
            half,
        });
    }
    let mut fans: BTreeMap<NodeId, Vec<usize>> = BTreeMap::new();
    for (i, h) in halves.iter().enumerate() {
        fans.entry(h.from).or_default().push(i);
    }
    let mut slot = vec![0; halves.len()];
    for fan in fans.values_mut() {
        fan.sort_by(|&x, &y| {
            let (dx, dy) = (halves[x].dir, halves[y].dir);
            dx.y.atan2(dx.x)
                .total_cmp(&dy.y.atan2(dy.x))
                .then(x.cmp(&y))
        });
        for (i, &h) in fan.iter().enumerate() {
            slot[h] = i;
        }
    }
    Net { halves, fans, slot }
}

/// One walk round a face: its outline along the wall faces, the pieces of it, and whether
/// every piece runs the way its wall does (one that runs backwards has no room for its
/// neighbours' thickness: the walls fill the face, however the outline then looks).
fn walk(net: &Net, cycle: &[usize]) -> (Vec<DVec2>, Vec<Edge>, Vec<Edge>, bool) {
    let k = cycle.len();
    let corners: Vec<(DVec2, DVec2)> = (0..k)
        .map(|i| corner(&net.halves[cycle[i]], &net.halves[cycle[(i + 1) % k]]))
        .collect();
    let mut ring = Vec::with_capacity(k + 2);
    let mut edges = Vec::with_capacity(k);
    let mut ends = Vec::new();
    let mut sound = true;
    for i in 0..k {
        let h = &net.halves[cycle[i]];
        let (from, to) = (corners[(i + k - 1) % k].1, corners[i].0);
        let runs = (to - from).dot(h.dir);
        sound &= runs > -SAME;
        // A face that runs backwards is buried in the walls it meets: nothing sees it.
        if runs > SAME {
            edges.push(Edge {
                face: h.face,
                from,
                to,
                inward: h.dir.perp(),
            });
        }
        // Back along the same wall: round its end.
        if cycle[(i + 1) % k] == cycle[i] ^ 1 && corners[i].0.distance(corners[i].1) > SAME {
            ends.push(Edge {
                face: h.face,
                from: corners[i].0,
                to: corners[i].1,
                inward: h.dir,
            });
        }
        push_point(&mut ring, corners[i].0);
        push_point(&mut ring, corners[i].1);
    }
    close_ring(&mut ring);
    (ring, edges, ends, sound)
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The walk round the outside of a group of walls: the group, its outline along the faces
/// (clockwise), the faces, a point of it, and which faces they are.
type Outside = (usize, Vec<DVec2>, Vec<Edge>, Vec<Edge>, DVec2, Vec<FaceId>);

/// Work out the wall graph: footprints, faces and poché.
pub(crate) fn topology(p: &Project) -> Topo {
    let net = net(p);
    let n = net.halves.len();

    // Wall lines.
    let mut walls = BTreeMap::new();
    for f in (0..n).step_by(2) {
        let r = f + 1;
        let (hf, hr) = (&net.halves[f], &net.halves[r]);
        let (a, b) = (hf.p0, hr.p0);
        let left = [
            corner(&net.halves[net.pred(f)], hf).1,
            corner(hf, &net.halves[net.next(f)]).0,
        ];
        let right = [
            corner(hr, &net.halves[net.next(r)]).0,
            corner(&net.halves[net.pred(r)], hr).1,
        ];
        let mut outline = Vec::with_capacity(8);
        push_point(&mut outline, right[0]);
        push_point(&mut outline, right[1]);
        // Round the b end from the right face to the left: `r` leaves b, its left is our right.
        for q in net.end_points(r) {
            push_point(&mut outline, q);
        }
        push_point(&mut outline, left[1]);
        push_point(&mut outline, left[0]);
        for q in net.end_points(f) {
            push_point(&mut outline, q);
        }
        close_ring(&mut outline);
        walls.insert(
            hf.face.wall,
            WallGeom {
                a,
                b,
                dir: hf.dir,
                length: a.distance(b),
                left,
                right,
                outline,
            },
        );
    }

    // Faces: every half-edge is in one walk.
    let mut seen = vec![false; n];
    let mut cycles: Vec<Vec<usize>> = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut cycle = Vec::new();
        let mut h = start;
        while !seen[h] {
            seen[h] = true;
            cycle.push(h);
            h = net.next(h);
        }
        cycles.push(cycle);
    }

    // Which walls hang together.
    let index: BTreeMap<NodeId, usize> =
        net.fans.keys().enumerate().map(|(i, &k)| (k, i)).collect();
    let mut parent: Vec<usize> = (0..index.len()).collect();
    for f in (0..n).step_by(2) {
        let (x, y) = (index[&net.halves[f].from], index[&net.halves[f + 1].from]);
        let (x, y) = (find(&mut parent, x), find(&mut parent, y));
        parent[x] = y;
    }
    let group =
        |parent: &mut Vec<usize>, cycle: &[usize]| find(parent, index[&net.halves[cycle[0]].from]);

    // Bounded faces go counter-clockwise; each group of walls has one walk round its outside.
    let mut faces: Vec<TopoFace> = Vec::new();
    let mut face_group: Vec<usize> = Vec::new();
    let mut outers: Vec<Outside> = Vec::new();
    for cycle in &cycles {
        let centre: Vec<DVec2> = cycle.iter().map(|&h| net.halves[h].p0).collect();
        let centre_area = signed_area(&centre);
        let (ring, edges, ends, sound) = walk(&net, cycle);
        let sides: Vec<FaceId> = cycle.iter().map(|&h| net.halves[h].face).collect();
        let g = group(&mut parent, cycle);
        if centre_area > 1e-9 {
            let geom = RoomGeom {
                outline: edges,
                polygon: ring,
                ends,
                ..RoomGeom::default()
            };
            let nodes = cycle.iter().map(|&h| net.halves[h].from).collect();
            faces.push(TopoFace {
                sides,
                nodes,
                centre,
                centre_area,
                geom,
                ok: sound,
            });
            face_group.push(g);
        } else {
            outers.push((g, ring, edges, ends, centre[0], sides));
        }
    }

    // Walls standing free inside a face are holes in it.
    let mut poche: Vec<Vec<Vec<DVec2>>> = Vec::new();
    let mut poche_group: Vec<usize> = Vec::new();
    for (g, ring, edges, ends, at, sides) in outers {
        let mut host: Option<usize> = None;
        for (i, f) in faces.iter().enumerate() {
            if face_group[i] != g
                && inside(&f.centre, at)
                && host.is_none_or(|b| f.centre_area < faces[b].centre_area)
            {
                host = Some(i);
            }
        }
        let mut outer = ring.clone();
        outer.reverse();
        poche.push(vec![outer]);
        poche_group.push(g);
        if let Some(i) = host {
            faces[i].geom.outline.extend(edges);
            faces[i].geom.ends.extend(ends);
            faces[i].geom.holes.push(ring);
            faces[i].sides.extend(sides);
        }
    }

    for (i, f) in faces.iter_mut().enumerate() {
        let (mut area, mut moment) = area_centroid(&f.geom.polygon);
        moment *= 0.5; // area_centroid's second value is the sum over twice the area
        let whole = area;
        for h in &f.geom.holes {
            let (a, m) = area_centroid(h);
            // Clockwise: negative. (A tangle of walls can walk the other way: it is no hole.)
            if a < 0.0 {
                area += a;
                moment += m * 0.5;
            }
        }
        f.geom.area = area;
        f.geom.centroid = if area.abs() > 1e-12 {
            moment / area
        } else {
            f.centre[0]
        };
        f.ok = f.ok && whole > MIN_ROOM_AREA && area > MIN_ROOM_AREA && is_simple(&f.geom.polygon);
        if f.ok
            && let Some(k) = poche_group.iter().position(|&g| g == face_group[i])
        {
            let mut hole = f.geom.polygon.clone();
            hole.reverse();
            poche[k].push(hole);
        }
    }
    poche.retain(|rings| rings[0].len() >= 3);

    Topo {
        walls,
        faces,
        poche,
    }
}

/// Everything found from the walls: their footprints, each room's outline, the poché.
pub fn derive(p: &Project) -> Derived {
    let topo = topology(p);
    let mut d = Derived {
        walls: topo.walls.clone(),
        poche: topo.poche.clone(),
        ..Derived::default()
    };
    let mut claimed = vec![false; topo.faces.len()];
    for (&id, room) in &p.rooms {
        let Some(i) = topo.locate(room.seed) else {
            continue;
        };
        let f = &topo.faces[i];
        if !f.ok || claimed[i] {
            continue;
        }
        claimed[i] = true;
        for &side in &f.sides {
            d.room_of.insert(side, id);
        }
        d.rooms.insert(id, f.geom.clone());
    }
    d
}

/// The room `at` is in.
pub fn room_at(d: &Derived, at: DVec2) -> Option<RoomId> {
    d.rooms
        .iter()
        .filter(|(_, g)| contains(g, at))
        .min_by(|x, y| x.1.area.total_cmp(&y.1.area))
        .map(|(&id, _)| id)
}

/// A wall face as an elevation sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFace {
    pub edge: Edge,
    /// Its ends across the view, `u0 < u1`.
    pub u0: f64,
    pub u1: f64,
    /// How far it is from the near side of the room (its middle, if it isn't square on).
    pub depth: f64,
}

/// A room looked at square on from one side.
#[derive(Clone, Debug, PartialEq)]
pub struct Elevation {
    pub room: RoomId,
    /// The way it looks, in degrees counter-clockwise from +x (90 looks north).
    pub dir: i32,
    pub look: DVec2,
    pub right: DVec2,
    pub origin: DVec2,
    /// The room's extent across the view, and its ceiling.
    pub width: f64,
    pub height: f64,
    /// How deep the room is along `look`.
    pub depth: f64,
    /// The faces seen, far to near.
    pub faces: Vec<ViewFace>,
}

impl Elevation {
    /// A plan point as (u, depth).
    pub fn to_view(&self, p: DVec2) -> (f64, f64) {
        let v = p - self.origin;
        (v.dot(self.right), v.dot(self.look))
    }
    pub fn to_plan(&self, u: f64, depth: f64) -> DVec2 {
        self.origin + self.right * u + self.look * depth
    }
}

fn dir_of(v: DVec2) -> i32 {
    (v.y.atan2(v.x).to_degrees().round() as i32).rem_euclid(360)
}

fn unit_of(dir: i32) -> DVec2 {
    match dir.rem_euclid(360) {
        0 => DVec2::X,
        90 => DVec2::Y,
        180 => DVec2::NEG_X,
        270 => DVec2::NEG_Y,
        d => DVec2::from_angle(f64::from(d).to_radians()),
    }
}

fn view(room: RoomId, ceiling: f64, g: &RoomGeom, dir: i32, look: DVec2) -> Option<Elevation> {
    let right = DVec2::new(look.y, -look.x);
    let (mut u0, mut u1, mut d0, mut d1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for p in &g.polygon {
        u0 = u0.min(p.dot(right));
        u1 = u1.max(p.dot(right));
        d0 = d0.min(p.dot(look));
        d1 = d1.max(p.dot(look));
    }
    if u0 > u1 {
        return None;
    }
    let origin = right * u0 + look * d0;
    let mut faces: Vec<ViewFace> = g
        .outline
        .iter()
        .filter_map(|e| view_face(e, origin, look, right))
        .collect();
    if faces.is_empty() {
        return None;
    }
    faces.sort_by(|x, y| y.depth.total_cmp(&x.depth).then(x.u0.total_cmp(&y.u0)));
    Some(Elevation {
        room,
        dir,
        look,
        right,
        origin,
        width: u1 - u0,
        height: ceiling,
        depth: d1 - d0,
        faces,
    })
}

fn view_face(e: &Edge, origin: DVec2, look: DVec2, right: DVec2) -> Option<ViewFace> {
    if e.inward.dot(look) >= -0.01 {
        return None;
    }
    let (a, b) = ((e.from - origin).dot(right), (e.to - origin).dot(right));
    if (a - b).abs() < 1e-6 {
        return None;
    }
    let depth = ((e.from - origin).dot(look) + (e.to - origin).dot(look)) / 2.0;
    Some(ViewFace {
        edge: *e,
        u0: a.min(b),
        u1: a.max(b),
        depth,
    })
}

/// The square ends of walls that stop in the room ([`RoomGeom::ends`]) as an elevation sees
/// them, far to near: a wing wall seen end on, which hides a strip of the wall behind it.
/// They are not among [`Elevation::faces`]: nothing is hosted on an end, and it has no face
/// of its own (`edge.face` is the face of its wall it is finished like).
pub fn end_faces(d: &Derived, e: &Elevation) -> Vec<ViewFace> {
    let Some(g) = d.rooms.get(&e.room) else {
        return Vec::new();
    };
    let mut faces: Vec<ViewFace> = g
        .ends
        .iter()
        .filter_map(|end| view_face(end, e.origin, e.look, e.right))
        .collect();
    faces.sort_by(|x, y| y.depth.total_cmp(&x.depth).then(x.u0.total_cmp(&y.u0)));
    faces
}

/// The ways a room is looked at: one for each direction its walls face, to the nearest
/// degree, starting with the one looking most nearly north and going round clockwise
/// (north, east, south, west for a square room: views 1 to 4).
pub fn elevations(p: &Project, d: &Derived, room: RoomId) -> Vec<Elevation> {
    let (Some(g), Some(r)) = (d.rooms.get(&room), p.rooms.get(&room)) else {
        return Vec::new();
    };
    // Each direction with the faces' own normals, weighted by length, so the view is square
    // on to the walls and not to the rounded degree.
    let mut looks: BTreeMap<i32, DVec2> = BTreeMap::new();
    for e in &g.outline {
        let len = e.from.distance(e.to);
        if len > 1e-6 {
            *looks.entry(dir_of(-e.inward)).or_insert(DVec2::ZERO) -= e.inward * len;
        }
    }
    let Some(&first) = looks.keys().min_by_key(|&&dir| {
        let off = (dir - 90).rem_euclid(360);
        (off.min(360 - off), -off)
    }) else {
        return Vec::new();
    };
    let mut dirs: Vec<i32> = looks.keys().copied().collect();
    dirs.sort_by_key(|&dir| (first - dir).rem_euclid(360));
    dirs.into_iter()
        .filter_map(|dir| {
            let exact = unit_of(dir);
            let look = looks[&dir].normalize_or_zero();
            let look = if look.distance(exact) < 1e-9 || look == DVec2::ZERO {
                exact
            } else {
                look
            };
            view(room, r.ceiling, g, dir, look)
        })
        .collect()
}

/// The room looked at along `dir` degrees: one of [`elevations`] if its walls face that way,
/// else whatever is seen looking exactly that way.
pub fn elevation(p: &Project, d: &Derived, room: RoomId, dir: i32) -> Option<Elevation> {
    let dir = dir.rem_euclid(360);
    if let Some(e) = elevations(p, d, room).into_iter().find(|e| e.dir == dir) {
        return Some(e);
    }
    view(
        room,
        p.rooms.get(&room)?.ceiling,
        d.rooms.get(&room)?,
        dir,
        unit_of(dir),
    )
}

/// Where a wall-hosted thing is: the point on the face, and its frame's x (right, facing the
/// wall from the room) and y (out of the wall) in plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: DVec2,
    pub x: DVec2,
    pub y: DVec2,
    pub z: f64,
}

/// An item's frame in plan. One standing free at angle 0 has its back to the north: its x is
/// east and its y (its front) south, as if on the south face of a wall running east-west.
pub fn item_frame(p: &Project, d: &Derived, item: &Item) -> Option<Frame> {
    match &item.host {
        Host::Wall { face, along, z } => {
            let g = d.walls.get(&face.wall)?;
            let w = p.walls.get(&face.wall)?;
            let out = match face.side {
                Side::Left => g.dir.perp(),
                Side::Right => -g.dir.perp(),
            };
            Some(Frame {
                origin: g.a + g.dir * *along + out * (w.thickness / 2.0),
                x: out.perp(),
                y: out,
                z: *z,
            })
        }
        Host::Floor { at, angle, z } => {
            let turn = if angle.is_finite() {
                angle.rem_euclid(360.0)
            } else {
                0.0
            };
            let x = if turn.fract() == 0.0 {
                unit_of(turn as i32)
            } else {
                DVec2::from_angle(turn.to_radians())
            };
            Some(Frame {
                origin: *at,
                x,
                y: -x.perp(),
                z: *z,
            })
        }
    }
}

/// An opening's ends on a face of its wall, in plan, left to right as seen from that side.
pub fn opening_span(p: &Project, d: &Derived, o: &Opening, side: Side) -> Option<[DVec2; 2]> {
    let g = d.walls.get(&o.wall)?;
    let w = p.walls.get(&o.wall)?;
    let half = g.dir * (o.width / 2.0);
    let mid = g.a + g.dir * o.center;
    let out = g.dir.perp() * (w.thickness / 2.0);
    Some(match side {
        Side::Left => [mid + half + out, mid - half + out],
        Side::Right => [mid - half - out, mid + half - out],
    })
}

/// The scheme a face has in its room (the room's, or the face's own), and the room.
pub fn face_scheme<'a>(
    p: &'a Project,
    d: &Derived,
    face: FaceId,
) -> Option<(RoomId, &'a WallScheme)> {
    let id = *d.room_of.get(&face)?;
    let room = p.rooms.get(&id)?;
    Some((id, room.faces.get(&face_key(face)).unwrap_or(&room.walls)))
}

/// How high a wall stands: its own height, else the higher ceiling of the rooms beside it,
/// else the settings' ceiling.
pub fn wall_height(p: &Project, d: &Derived, wall: WallId) -> f64 {
    if let Some(h) = p.walls.get(&wall).and_then(|w| w.height) {
        return h;
    }
    [Side::Left, Side::Right]
        .into_iter()
        .filter_map(|side| {
            p.rooms
                .get(d.room_of.get(&FaceId { wall, side })?)
                .map(|r| r.ceiling)
        })
        .reduce(f64::max)
        .unwrap_or(p.settings.ceiling)
}

#[cfg(test)]
#[path = "derive_tests.rs"]
mod tests;
