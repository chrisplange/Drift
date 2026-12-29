//! Which triangles of a mesh make a solid together, so that a section cuts each solid by itself:
//! two that overlap or touch are then two hatched pieces, each whole.
//!
//! A solid is a shell: triangles that go on into each other all round, whichever way the file
//! winds them. A void in one (a shell the other way round, wholly inside it) is of that solid. The
//! shells of a part that have gaps are one solid together: which of them close each other's
//! gaps isn't known.

use std::collections::HashMap;

use drift_core::DVec3;

use super::mesh::{Mesh, WELD};
use super::parts::Of;

/// Which triangles make a solid together, and what each is made of. Nothing known: all one.
///
/// A solid goes by its first triangle.
#[derive(Clone, Debug, Default)]
pub(super) struct Solids {
    /// The solid each triangle is of.
    of: Vec<u32>,
    /// The part each triangle's solid is of: the first, if it is of several.
    part: Vec<u32>,
    material: Vec<Option<u32>>,
}

impl Solids {
    /// Those of a mesh. `of` is what its triangles are of, or nothing if they are all one part.
    pub fn new(mesh: &Mesh, of: &[Of]) -> Self {
        let sides = sides(mesh);
        let part = parts(mesh, &sides, of);
        let mut solids = shells(mesh, &sides, &part);
        let voids = voids(mesh, &part, &solids);
        for s in &mut solids {
            *s = voids.get(s).copied().unwrap_or(*s);
        }
        Self {
            of: solids,
            part,
            material: of.iter().map(|of| of.material).collect(),
        }
    }

    /// The solid a triangle is of.
    pub fn of(&self, triangle: usize) -> u32 {
        self.of.get(triangle).copied().unwrap_or(0)
    }

    /// The part a solid is of.
    pub fn part(&self, solid: u32) -> u32 {
        self.part.get(solid as usize).copied().unwrap_or(0)
    }

    pub fn material(&self, triangle: usize) -> Option<u32> {
        self.material.get(triangle).copied().flatten()
    }
}

/// A triangle's side, its lower vertex first, and which triangle.
type OwnSide = (u32, u32, u32);

/// The sides of all the triangles, those on one edge together, in the triangles' order.
fn sides(mesh: &Mesh) -> Vec<OwnSide> {
    let mut sides = Vec::with_capacity(mesh.triangles.len() * 3);
    for (t, i) in mesh.triangles.iter().zip(0..) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            sides.push((a.min(b), a.max(b), i));
        }
    }
    sides.sort_unstable();
    sides
}

/// Things that are one with others, each by the lowest it is one with.
struct Joined(Vec<u32>);

impl Joined {
    fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    fn first(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.first(a), self.first(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// The things that end at an edge, as they have an odd number of triangles on it, each with the
/// first of those: in the triangles' order. `of` is which thing a triangle is of.
fn borders(edge: &[OwnSide], mut of: impl FnMut(u32) -> u32) -> Vec<(u32, u32)> {
    let mut there: Vec<(u32, u32)> = edge.iter().map(|(.., t)| (of(*t), *t)).collect();
    there.sort_unstable();
    let own = there.chunk_by(|a, b| a.0 == b.0);
    let mut odd: Vec<(u32, u32)> = own.filter(|own| own.len() % 2 == 1).map(|o| o[0]).collect();
    odd.sort_unstable_by_key(|(_, t)| *t);
    odd
}

fn edges(sides: &[OwnSide]) -> impl Iterator<Item = &[OwnSide]> {
    sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
}

/// The part each triangle is of. But parts may be only pieces of a surface (some programs name
/// each face of a solid a group): those that go on into each other over an open border are one.
fn parts(mesh: &Mesh, sides: &[OwnSide], of: &[Of]) -> Vec<u32> {
    if of.is_empty() {
        return vec![0; mesh.triangles.len()];
    }
    let count = of.iter().map(|of| of.part + 1).max().unwrap_or(0);
    let mut one = Joined::new(count as usize);
    for edge in edges(sides) {
        for w in borders(edge, |t| of[t as usize].part).windows(2) {
            one.join(w[0].0, w[1].0);
        }
    }
    of.iter().map(|of| one.first(of.part)).collect()
}

/// The shell each triangle is of, by its first triangle. Those with gaps are one to each part.
fn shells(mesh: &Mesh, sides: &[OwnSide], part: &[u32]) -> Vec<u32> {
    let same_place = |t: u32, u: u32| {
        let [t, u] = [t, u].map(|t| mesh.triangles[t as usize]);
        t.iter().all(|v| u.contains(v))
    };
    let mut one = Joined::new(part.len());
    let mut open: Vec<u32> = Vec::new();
    // Where only two meet they go on into each other. Most shells are whole by that alone, and
    // it then shows which is which where more meet: along an edge two solids share.
    for edge in edges(sides) {
        if let [(.., a), (.., b)] = *edge {
            // (Of one part: two that each end here are one.)
            one.join(a, b);
        }
    }
    for edge in edges(sides).filter(|e| e.len() != 2) {
        // Those that end there go on into each other two by two, as the file has them: it has all of
        // one solid before the next.
        let mut ends = borders(edge, |t| one.first(t));
        ends.sort_by_key(|(_, t)| part[*t as usize]);
        for own in ends.chunk_by_mut(|a, b| part[a.1 as usize] == part[b.1 as usize]) {
            for i in (1..own.len()).step_by(2) {
                // (But not into another in the same place: that is the wall of the solid beside it, or
                // the back of the same triangle in a file that has both sides of each.)
                if same_place(own[i - 1].1, own[i].1) {
                    if i + 1 < own.len() {
                        own.swap(i, i + 1);
                    } else if i > 1 {
                        own.swap(i - 1, i - 2);
                    }
                }
            }
            for two in own.chunks(2) {
                match *two {
                    [(a, _), (b, _)] => one.join(a, b),
                    _ => open.push(two[0].1),
                }
            }
        }
    }
    open.sort_by_key(|t| part[*t as usize]);
    for w in open.windows(2) {
        if part[w[0] as usize] == part[w[1] as usize] {
            one.join(w[0], w[1]);
        }
    }
    (0..part.len() as u32).map(|t| one.first(t)).collect()
}

/// A shell as a whole.
struct Shell {
    /// Its first triangle, and the part it is of.
    first: u32,
    part: u32,
    /// Its box, and the corners of it that reach furthest each way.
    low: DVec3,
    high: DVec3,
    ends: [DVec3; 6],
    /// Six times what it goes round: less than nothing for one wound inside out, as a void is.
    volume: f64,
}

impl Shell {
    fn new(first: u32, part: u32, at: DVec3) -> Self {
        Self {
            first,
            part,
            low: at,
            high: at,
            ends: [at; 6],
            volume: 0.0,
        }
    }

    fn reach(&mut self, v: DVec3) {
        for k in 0..3 {
            if v[k] < self.ends[k][k] {
                self.ends[k] = v;
            }
            if v[k] > self.ends[k + 3][k] {
                self.ends[k + 3] = v;
            }
        }
        self.low = self.low.min(v);
        self.high = self.high.max(v);
    }

    /// Whether it may be a void in `o`, or the other way about: they are wound opposite ways, and
    /// it is clear inside the box of `o`.
    fn may_be_in(&self, o: &Shell, clear: f64) -> bool {
        self.part == o.part
            && (self.volume < 0.0) != (o.volume < 0.0)
            && (self.low - o.low).cmpgt(DVec3::splat(clear)).all()
            && (o.high - self.high).cmpgt(DVec3::splat(clear)).all()
    }
}

/// The shells that are voids, and the solid each is in: the smallest that it is wholly inside and
/// that is wound the other way (a file may be inside out as a whole). What is in a void that way
/// is a solid again.
fn voids(mesh: &Mesh, part: &[u32], of: &[u32]) -> HashMap<u32, u32> {
    let corners = |t: usize| mesh.triangles[t].map(|v| mesh.vertices[v as usize]);
    let mut shells: Vec<Shell> = Vec::new();
    // Which of them each triangle is of.
    let mut own: Vec<usize> = Vec::with_capacity(of.len());
    for (t, first) in of.iter().enumerate() {
        if *first as usize == t {
            own.push(shells.len());
            shells.push(Shell::new(*first, part[t], corners(t)[0]));
        } else {
            own.push(own[*first as usize]);
        }
        for v in corners(t) {
            shells[own[t]].reach(v);
        }
    }
    for (t, shell) in own.iter().enumerate() {
        let shell = &mut shells[*shell];
        let middle = (shell.low + shell.high) * 0.5;
        let [a, b, c] = corners(t).map(|v| v - middle);
        shell.volume += a.dot(b.cross(c));
    }
    let clear = mesh.diagonal() * WELD;
    let mut by_x: Vec<usize> = (0..shells.len()).collect();
    by_x.sort_by(|a, b| shells[*a].low.x.total_cmp(&shells[*b].low.x));
    let mut triangles: Vec<usize> = Vec::new();
    // What each is in: nothing, if they are all wound one way.
    let mut holder: Vec<Option<usize>> = vec![None; shells.len()];
    if shells.iter().any(|s| s.volume < 0.0) && shells.iter().any(|s| s.volume >= 0.0) {
        triangles = (0..of.len()).collect();
        triangles.sort_by_key(|t| own[*t]);
    }
    for round in triangles.chunk_by(|a, b| own[*a] == own[*b]) {
        let o = own[round[0]];
        let outer = &shells[o];
        let from = by_x.partition_point(|i| shells[*i].low.x <= outer.low.x);
        let within = by_x[from..].iter().copied();
        let within: Vec<usize> = within
            .take_while(|i| shells[*i].low.x < outer.high.x)
            .filter(|i| shells[*i].may_be_in(outer, clear))
            .collect();
        for i in inside(&shells, &within, round.iter().map(|t| corners(*t)), clear) {
            if holder[i].is_none_or(|h| outer.volume.abs() < shells[h].volume.abs()) {
                holder[i] = Some(o);
            }
        }
    }
    let depth = |i: usize| std::iter::successors(holder[i], |h| holder[*h]).count();
    let voids = (0..shells.len()).filter(|i| depth(*i) % 2 == 1);
    voids
        .filter_map(|i| Some((shells[i].first, shells[holder[i]?].first)))
        .collect()
}

/// Which of the shells `within` a surface are wholly inside it: where all their ends are, by how
/// often the way from each along x goes through the surface.
fn inside(
    shells: &[Shell],
    within: &[usize],
    surface: impl Iterator<Item = [DVec3; 3]>,
    clear: f64,
) -> Vec<usize> {
    // (An end, which of `within` it is of, and whether the way from it goes through an odd number of
    // times; or it is on the surface.)
    let mut ends: Vec<(DVec3, usize, bool, bool)> = Vec::new();
    for (k, i) in within.iter().enumerate() {
        ends.extend(shells[*i].ends.map(|p| (p, k, false, false)));
    }
    ends.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
    for t in surface {
        let [a, b, c] = t;
        let (low, high) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        let from = ends.partition_point(|e| e.0.y < low);
        let normal = (b - a).cross(c - a);
        for (p, _, odd, on) in ends[from..].iter_mut().take_while(|e| e.0.y <= high) {
            let past = [(a, b), (b, c), (c, a)].into_iter().filter(|(a, b)| {
                // (The same way along a side for the triangle on each side of it.)
                let (a, b) = if a.y < b.y { (a, b) } else { (b, a) };
                a.y <= p.y && p.y < b.y && a.z + (b.z - a.z) * ((p.y - a.y) / (b.y - a.y)) > p.z
            });
            if past.count() % 2 == 1 {
                let off = normal.dot(a - *p) / normal.x;
                *on |= off.abs() <= clear;
                *odd ^= off > 0.0;
            }
        }
    }
    let mut out = vec![true; within.len()];
    for (_, k, odd, on) in ends {
        out[k] &= odd && !on;
    }
    let inside = within.iter().zip(out).filter(|(_, inside)| *inside);
    inside.map(|(i, _)| *i).collect()
}
