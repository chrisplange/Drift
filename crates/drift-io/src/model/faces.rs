//! Pointing at a model's faces in its views: which face is seen where, so one can be clicked to
//! make it the front.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Bounds, DVec2, DVec3};

use super::mesh::Mesh;
use super::project::{CREASE, normals};
use super::turn::{Turn, square};
use super::{Side, ViewSet};

/// Triangles whose normals are this near (0.06°, as a cosine) are one flat face.
const FLAT: f64 = 1.0 - 5e-7;
/// So are those within 5° that lie in its plane: a sliver's normal is mostly rounding.
const SLIVER: f64 = 0.996_194_7;
/// How much larger a flat face is than the facets of a round one that runs on from it.
const FLAT_TO_FACET: f64 = 3.0;

/// A model's faces: what a person would call one, rather than the triangles they were cut into.
#[derive(Clone, Debug, Default)]
pub struct Faces {
    /// The face each triangle is in.
    of: Vec<u32>,
    faces: Vec<Face>,
}

#[derive(Clone, Debug)]
struct Face {
    /// In the file's axes.
    normal: DVec3,
    area: f64,
    /// It is a facet of a round surface: which.
    round: Option<u32>,
}

impl Faces {
    pub fn new(mesh: &Mesh) -> Self {
        let size = mesh.diagonal();
        let normals = normals(mesh, size);
        let corner = |i: u32| mesh.vertices[i as usize];
        let area: Vec<f64> = mesh
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(corner);
                (b - a).cross(c - a).length() * 0.5
            })
            .collect();
        // What each triangle meets along its sides, and whether they are wound the same way.
        // (Where more than two meet there is an edge.)
        let mut sides: Vec<(u32, u32, u32, bool)> = Vec::with_capacity(mesh.triangles.len() * 3);
        for (i, t) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                sides.push((a.min(b), a.max(b), i as u32, a < b));
            }
        }
        sides.sort_unstable();
        let mut beside: Vec<[Option<(u32, bool)>; 3]> = vec![[None; 3]; mesh.triangles.len()];
        for same in sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            if let [(.., f, fwd), (.., g, gwd)] = *same {
                for (one, other) in [(f, g), (g, f)] {
                    let free = beside[one as usize].iter_mut().find(|s| s.is_none());
                    if let Some(free) = free {
                        *free = Some((other, fwd != gwd));
                    }
                }
            }
        }

        // Grown from the largest triangles, whose normals are the surest.
        const NONE: u32 = u32::MAX;
        let mut of = vec![NONE; mesh.triangles.len()];
        let mut faces: Vec<Face> = Vec::new();
        let mut order: Vec<usize> = (0..mesh.triangles.len()).collect();
        order.sort_by(|a, b| area[*b].total_cmp(&area[*a]));
        let mut next = Vec::new();
        for seed in order {
            if of[seed] != NONE {
                continue;
            }
            let id = faces.len() as u32;
            let normal = normals[seed];
            let on = corner(mesh.triangles[seed][0]);
            let mut whole = 0.0;
            of[seed] = id;
            next.push(seed);
            while let Some(t) = next.pop() {
                whole += area[t];
                for (o, _) in beside[t].iter().flatten() {
                    let o = *o as usize;
                    let along = normals[o].dot(normal).abs();
                    let level = |i: u32| (corner(i) - on).dot(normal).abs() < size * 3e-7;
                    if of[o] == NONE
                        && (along > FLAT
                            || (along > SLIVER && mesh.triangles[o].into_iter().all(level)))
                    {
                        of[o] = id;
                        next.push(o);
                    }
                }
            }
            faces.push(Face {
                normal,
                area: whole,
                round: None,
            });
        }

        // The faces each runs on into without an edge.
        let mut smooth: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (t, beside) in beside.iter().enumerate() {
            for (o, same_way) in beside.iter().flatten() {
                let (f, g) = (of[t], of[*o as usize]);
                let n = normals[t].dot(normals[*o as usize]);
                if f != g && if *same_way { n } else { -n } >= CREASE {
                    smooth.insert((f, g));
                }
            }
        }
        // A facet has others like it on two sides, or is at the end of a row of them.
        let like = |f: u32, g: u32, faces: &[Face]| {
            faces[g as usize].area * FLAT_TO_FACET >= faces[f as usize].area
        };
        let mut count = vec![0; faces.len()];
        for (f, g) in &smooth {
            count[*f as usize] += usize::from(like(*f, *g, &faces));
        }
        let mut round: Vec<bool> = count.iter().map(|n| *n >= 2).collect();
        let ends: Vec<u32> = smooth
            .iter()
            .filter(|(f, g)| count[*g as usize] >= 2 && like(*f, *g, &faces))
            .map(|(f, _)| *f)
            .collect();
        for f in ends {
            round[f as usize] = true;
        }
        for first in 0..faces.len() {
            if !round[first] || faces[first].round.is_some() {
                continue;
            }
            let mut next = vec![first as u32];
            faces[first].round = Some(first as u32);
            while let Some(f) = next.pop() {
                for (_, g) in smooth.range((f, 0)..=(f, u32::MAX)) {
                    if round[*g as usize] && faces[*g as usize].round.is_none() {
                        faces[*g as usize].round = Some(first as u32);
                        next.push(*g);
                    }
                }
            }
        }
        Self { of, faces }
    }

    /// The face a triangle is in.
    pub(super) fn of(&self, triangle: usize) -> u32 {
        self.of[triangle]
    }

    pub(super) fn same(&self, t: usize, o: usize) -> bool {
        self.of[t] == self.of[o]
    }

    /// A flat face's normal, in the file's axes: none for a facet of a round surface.
    pub(super) fn flat_normal(&self, face: u32) -> Option<DVec3> {
        let face = self.faces.get(face as usize)?;
        face.round.is_none().then_some(face.normal)
    }

    /// Whether a triangle is part of a round surface.
    pub(super) fn is_round(&self, triangle: usize) -> bool {
        self.faces[self.of[triangle] as usize].round.is_some()
    }

    /// What clicking a face makes the front, on a model turned as `turn` has it and looked at
    /// from anywhere: `toward` is the way to the looker, in the file's axes.
    pub fn target(&self, face: u32, turn: &Turn, toward: DVec3) -> Target {
        self.target_in(Side::Isometric, face, turn, turn.apply(toward))
    }

    /// The faces a target lights up: its own, or the facets of its round surface that stand for
    /// the same side.
    pub fn lit(&self, target: &Target, turn: &Turn) -> BTreeSet<u32> {
        let Some(round) = self.faces[target.face as usize].round else {
            return BTreeSet::from([target.face]);
        };
        let whole = target.view != Side::Isometric;
        (0..self.faces.len() as u32)
            .filter(|f| self.faces[*f as usize].round == Some(round))
            .filter(|f| {
                whole || {
                    let n = turn.apply(self.faces[*f as usize].normal);
                    [n, -n]
                        .iter()
                        .any(|n| nearest_side(*n).camera().toward == target.toward)
                }
            })
            .collect()
    }

    /// Whether the part stands square as `turn` has it: a fair share of its flat faces is along
    /// each of two axes or more.
    fn is_upright(&self, turn: &Turn) -> bool {
        let mut along = DVec3::ZERO;
        let mut whole = 0.0;
        for f in self.faces.iter().filter(|f| f.round.is_none()) {
            whole += f.area;
            if let Some(axis) = square(turn.apply(f.normal)) {
                along += axis.abs() * f.area;
            }
        }
        let fair = |area: &&f64| **area > whole * 0.05;
        along.to_array().iter().filter(fair).count() >= 2
    }

    /// How far the flat faces square to the front of `turn` are off level and upright (under 45°
    /// either way): 0 if some are neither, or there are none to speak of beside `face`, which
    /// is the front.
    fn off_level(&self, face: u32, turn: &Turn) -> f64 {
        // The area there is at each tenth of a degree of a quarter turn.
        let mut at = [(0.0, 0.0); 900];
        let mut whole = 0.0;
        for f in self.faces.iter().filter(|f| f.round.is_none()) {
            let n = turn.apply(f.normal);
            if n.y.abs() > 1e-3 {
                continue;
            }
            // (Level is at the middle, so what is just under it isn't at the far end.)
            let angle = (n.z.atan2(n.x).to_degrees() + 45.0).rem_euclid(90.0);
            let bin = &mut at[((angle * 10.0) as usize).min(899)];
            bin.0 += f.area;
            bin.1 += f.area * (angle - 45.0);
            whole += f.area;
        }
        let near = |k: usize| {
            let near = &at[k.saturating_sub(1)..(k + 2).min(900)];
            near.iter().fold((0.0, 0.0), |s, b| (s.0 + b.0, s.1 + b.1))
        };
        let least = (whole * 0.2).max(self.faces[face as usize].area * 1e-3);
        let enough = |area: f64| area > 0.0 && area >= least;
        if enough(near(450).0.max(near(449).0)) {
            return 0.0;
        }
        let (area, turned) = (0..900)
            .map(near)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or_default();
        if enough(area) {
            (turned / area).to_radians()
        } else {
            0.0
        }
    }
}

/// What would be the front if it were clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The view it is seen in.
    pub view: Side,
    /// The side of the model it is on, if it is square to one.
    pub side: Option<Side>,
    toward: DVec3,
    face: u32,
}

/// Which face is seen at each place in the views, on a grid. Sections aren't in it: what they
/// show is mostly the inside.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    low: DVec2,
    step: f64,
    across: usize,
    /// The target at each place, from 1, by rows from the bottom.
    cells: Vec<u32>,
    targets: Vec<Target>,
}

impl Seen {
    /// Look at `set`, drawn from `mesh`, at every `step` millimetres.
    pub fn new(mesh: &Mesh, faces: &Faces, set: &ViewSet, step: f64) -> Self {
        let mut seen = Seen::default();
        let all = set.bounds();
        let cells = all.size() / step;
        // (More than any screen has: a step that is nothing, or no views.)
        let count = cells.element_product();
        if set.views.is_empty() || !count.is_finite() || count > 5e7 {
            return seen;
        }
        seen.low = all.min;
        seen.step = step;
        seen.across = cells.x as usize + 1;
        let rows = cells.y as usize + 1;
        seen.cells = vec![0; seen.across * rows];
        let mut depth = vec![f64::NEG_INFINITY; seen.cells.len()];
        for view in set.views.iter().filter(|v| !v.side.is_section()) {
            let camera = view.side.camera();
            let middle = view.bounds.center();
            let vertices: Vec<DVec3> = mesh
                .vertices
                .iter()
                .map(|v| {
                    let v = set.frame.place(*v);
                    let p = (camera.flat(v) + middle - seen.low) / step;
                    p.extend(v.dot(camera.toward))
                })
                .collect();
            // The target each face is, in this view.
            let mut target_of: Vec<u32> = vec![0; faces.faces.len()];
            let mut round: BTreeMap<(u32, Side), u32> = BTreeMap::new();
            for (t, face) in mesh.triangles.iter().zip(&faces.of) {
                let [a, b, c] = t.map(|i| vertices[i as usize]);
                let (ab, ac) = ((b - a).truncate(), (c - a).truncate());
                let twice = ab.perp_dot(ac);
                if twice.abs() < 1e-9 {
                    continue;
                }
                let target = &mut target_of[*face as usize];
                if *target == 0 {
                    let turn = &set.frame.turn;
                    let found = faces.target_in(view.side, *face, turn, camera.toward);
                    let mut add = || {
                        seen.targets.push(found);
                        seen.targets.len() as u32
                    };
                    *target = match (faces.faces[*face as usize].round, found.side) {
                        (Some(of), Some(side)) => *round.entry((of, side)).or_insert_with(add),
                        _ => add(),
                    };
                }
                let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
                // (Cells are seen at their middles.)
                let first = |v: f64| (v - 0.5).ceil().max(0.0) as usize;
                let last =
                    |v: f64, n: usize| ((v - 0.5).floor() + 1.0).clamp(0.0, n as f64) as usize;
                for y in first(lo.y)..last(hi.y, rows) {
                    for x in first(lo.x)..last(hi.x, seen.across) {
                        let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5) - a.truncate();
                        let (u, v) = (p.perp_dot(ac) / twice, ab.perp_dot(p) / twice);
                        if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                            continue;
                        }
                        let z = a.z + u * (b.z - a.z) + v * (c.z - a.z);
                        let k = y * seen.across + x;
                        if z > depth[k] {
                            depth[k] = z;
                            seen.cells[k] = *target;
                        }
                    }
                }
            }
            // (The next view is somewhere else: nothing of this one is in front of it.)
        }
        seen
    }

    /// All that can be clicked.
    pub fn targets(&self) -> impl Iterator<Item = &Target> {
        self.targets.iter()
    }

    /// The target seen at `p`, in the views' millimetres.
    pub fn at(&self, p: DVec2) -> Option<Target> {
        let c = (p - self.low) / self.step;
        if !(c.x >= 0.0 && c.y >= 0.0 && c.x < self.across as f64) {
            return None;
        }
        let cell = *self.cells.get(c.y as usize * self.across + c.x as usize)?;
        self.targets.get((cell as usize).checked_sub(1)?).copied()
    }

    /// Where a target shows, as boxes one row high.
    pub fn shown(&self, target: &Target) -> Vec<Bounds> {
        let Some(id) = self.targets.iter().position(|t| t == target) else {
            return Vec::new();
        };
        let id = id as u32 + 1;
        let mut out = Vec::new();
        for (y, row) in self.cells.chunks(self.across.max(1)).enumerate() {
            let mut x = 0;
            for run in row.chunk_by(|a, b| a == b) {
                if run[0] == id {
                    let corner =
                        |x: usize, y: usize| self.low + DVec2::new(x as f64, y as f64) * self.step;
                    out.push(Bounds {
                        min: corner(x, y),
                        max: corner(x + run.len(), y + 1),
                    });
                }
                x += run.len();
            }
        }
        out
    }
}

impl Faces {
    /// What clicking `face` in the view from `view` makes the front: the face itself if it is
    /// flat; for one that is round, the side it is seen from, or in the isometric view, that it
    /// is mostly on.
    fn target_in(&self, view: Side, face: u32, turn: &Turn, looker: DVec3) -> Target {
        let f = &self.faces[face as usize];
        let n = turn.apply(f.normal);
        // (A face wound the wrong way, or an open one seen from inside.)
        let n = if n.dot(looker) < 0.0 { -n } else { n };
        let toward = match square(n) {
            Some(n) => n,
            None if f.round.is_none() => n,
            None if view != Side::Isometric => looker,
            None => nearest_side(n).camera().toward,
        };
        Target {
            view,
            side: SIDES.into_iter().find(|s| s.camera().toward == toward),
            toward,
            face,
        }
    }
}

const SIDES: [Side; 6] = [
    Side::Front,
    Side::Right,
    Side::Top,
    Side::Left,
    Side::Bottom,
    Side::Back,
];

/// The side that faces most the way `n` does.
fn nearest_side(n: DVec3) -> Side {
    let along = |s: &Side| s.camera().toward.dot(n);
    SIDES
        .into_iter()
        .max_by(|a, b| along(a).total_cmp(&along(b)))
        .unwrap_or(Side::Front)
}

impl Target {
    /// The model turned so this is the front, from how it is turned `now`. A slanted face
    /// brings the faces beside it level, so a part put in its file askew comes square at once;
    /// one that stands square already keeps its up.
    pub fn faced(&self, faces: &Faces, now: &Turn) -> Turn {
        let turn = now.facing(self.toward);
        if self.side.is_some() || faces.is_upright(now) {
            return turn;
        }
        turn.rolled_by(faces.off_level(self.face, &turn))
    }
}
