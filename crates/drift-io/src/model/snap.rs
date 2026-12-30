//! What a section's cut snaps to as it is dragged: the model's flat faces square to the way it
//! moves, its corners, and the centres of its circles and holes. Found once for a model, and
//! then said as places along the cut's way, each exactly where the slicer has that feature.

use std::collections::BTreeSet;

use drift_core::DVec3;

use super::arcs::WIDEST;
use super::cut::{Cut, Framing};
use super::edges::{circled, sharp};
use super::faces::Faces;
use super::mesh::Mesh;
use super::project::normals;
use super::turn::square;

/// The most points of one level that are kept to show.
const MANY_POINTS: usize = 48;
/// A circle is one to cut through the middle of if this much of it is there: half.
const HALF_ROUND: f64 = std::f64::consts::PI - 1e-6;

/// The middles of circles within this much of the model's size of each other along a cut's way
/// are at one place: what the rounding of a file's numbers moves them by.
const CENTER_SURE: f64 = 1e-6;

/// What a cut was caught on. The surest first: where several are at one level, it is said as
/// the first of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Caught {
    /// A flat face square to the way the cut moves: the cut lies in it.
    Face,
    /// The centre of a circle or a hole.
    Center,
    /// A corner: where edges meet, or one turns.
    Corner,
}

/// What a model has for a cut to be caught on, in the file's own units and axes.
#[derive(Clone, Debug, Default)]
pub struct Features {
    /// Each flat face: which, its normal, and the corners of it that are lowest and highest
    /// along that (the same, but for the file's rounding).
    faces: Vec<(u32, DVec3, [DVec3; 2])>,
    corners: Vec<DVec3>,
    centers: Vec<DVec3>,
}

/// A place along a cut's way where something is.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// How far through the model it is, as [`super::Options::cuts`] has it.
    pub through: f64,
    /// And from the model's middle towards the looker, in millimetres.
    pub offset: f64,
    pub kind: Caught,
    /// The flat faces that lie in it.
    pub faces: Vec<u32>,
    /// The centres at it, or with none the corners, in the file's units and axes. None where it
    /// is a face's.
    pub points: Vec<DVec3>,
}

impl Features {
    pub fn new(mesh: &Mesh, faces: &Faces) -> Self {
        let size = mesh.diagonal();
        let mut out = Features::default();
        // Flat faces, by the corners of their triangles.
        let mut ends: Vec<Option<(DVec3, [DVec3; 2])>> = Vec::new();
        for (t, corners) in mesh.triangles.iter().enumerate() {
            let face = faces.of(t) as usize;
            let Some(normal) = faces.flat_normal(face as u32) else {
                continue;
            };
            if ends.len() <= face {
                ends.resize(face + 1, None);
            }
            for v in corners.map(|i| mesh.vertices[i as usize]) {
                let (_, [low, high]) = ends[face].get_or_insert((normal, [v, v]));
                if v.dot(normal) < low.dot(normal) {
                    *low = v;
                }
                if v.dot(normal) > high.dot(normal) {
                    *high = v;
                }
            }
        }
        let flat = ends.into_iter().zip(0..);
        out.faces = flat
            .filter_map(|(ends, face)| ends.map(|(normal, ends)| (face, normal, ends)))
            .collect();

        // Corners: where its edges meet other than two by two, where one turns as much as
        // makes an edge between faces, and where an arc ends. Not the points along a circle.
        let normals = normals(mesh, size);
        let edges = sharp(mesh, &normals, |_, _| false, |_, _, _, _| {}).edges;
        let (circle_of, circles) = circled(&mesh.vertices, &edges, size);
        let mut at: Vec<Vec<u32>> = vec![Vec::new(); mesh.vertices.len()];
        for ((a, b), e) in edges.iter().zip(0..) {
            at[*a as usize].push(e);
            at[*b as usize].push(e);
        }
        let point = |i: u32| mesh.vertices[i as usize];
        for (v, meet) in at.iter().enumerate() {
            let corner = match meet[..] {
                [] => false,
                [e, f] => {
                    let other = |e: u32| {
                        let (a, b) = edges[e as usize];
                        point(if a as usize == v { b } else { a })
                    };
                    let here = mesh.vertices[v];
                    let bend = (here - other(e)).angle_between(other(f) - here);
                    let (c, d) = (circle_of[e as usize], circle_of[f as usize]);
                    c != d || (c.is_none() && bend > WIDEST)
                }
                _ => true,
            };
            if corner {
                out.corners.push(mesh.vertices[v]);
            }
        }

        // Centres of the circles that are mostly there.
        let mut swept = vec![0.0; circles.len()];
        for ((a, b), circle) in edges.iter().zip(&circle_of) {
            if let Some(c) = *circle {
                let center = circles[c].center;
                swept[c] += (point(*a) - center).angle_between(point(*b) - center);
            }
        }
        let mut seen = BTreeSet::new();
        for (circle, swept) in circles.iter().zip(swept) {
            let key = (circle.center / (size * 1e-9).max(f64::MIN_POSITIVE)).round();
            if swept >= HALF_ROUND && seen.insert(key.to_array().map(|k| k as i64)) {
                out.centers.push(circle.center);
            }
        }
        out
    }

    /// Where along the way `cut` moves there is something to catch it, for a model the views
    /// have as `framing` does: from the looker's side on through the model.
    pub fn levels(&self, framing: &Framing, cut: &Cut) -> Vec<Level> {
        let toward = cut.side.camera().toward;
        let offset = |p: DVec3| framing.placed(p).dot(toward);
        // What is at each offset: a face's are the same along its normal, but for rounding.
        let mut found: Vec<(f64, Caught, Option<u32>, DVec3)> = Vec::new();
        for (face, normal, [low, high]) in &self.faces {
            let along = square(framing.turned(*normal));
            if along == Some(toward) || along == Some(-toward) {
                let at = (offset(*low) + offset(*high)) * 0.5;
                found.push((at, Caught::Face, Some(*face), *low));
            }
        }
        found.extend(
            self.centers
                .iter()
                .map(|p| (offset(*p), Caught::Center, None, *p)),
        );
        found.extend(
            self.corners
                .iter()
                .map(|p| (offset(*p), Caught::Corner, None, *p)),
        );
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let half = cut.depth * 0.5;
        // (What the slicer takes for the same place.)
        let same = framing.size().length() * 1e-9;
        let mut levels: Vec<Level> = Vec::new();
        for group in found.chunk_by(|a, b| a.0 - b.0 <= same) {
            let Some(&(offset, kind, ..)) = group.iter().min_by_key(|f| f.1) else {
                continue;
            };
            if offset.abs() > half + same {
                continue;
            }
            let offset = offset.clamp(-half, half);
            let points = group.iter().filter(|f| f.1 == kind && f.2.is_none());
            levels.push(Level {
                through: 0.5 - offset / cut.depth,
                offset,
                kind,
                faces: group.iter().filter_map(|f| f.2).collect(),
                points: points.map(|f| f.3).take(MANY_POINTS).collect(),
            });
        }
        // A circle's middle is only as sure as the file's rounding of the points it was found
        // from: those of one hole's rims, or of holes in a row, are one place, and one that is
        // as good as in a face or at a corner is that.
        let near = framing.size().length() * CENTER_SURE;
        let mut merged: Vec<Level> = Vec::with_capacity(levels.len());
        for level in levels {
            let Some(last) = merged.last_mut() else {
                merged.push(level);
                continue;
            };
            let either = last.kind == Caught::Center || level.kind == Caught::Center;
            if !either || (last.offset - level.offset).abs() > near {
                merged.push(level);
                continue;
            }
            last.faces.extend(&level.faces);
            if last.kind == level.kind {
                let (n, m) = (last.points.len() as f64, level.points.len() as f64);
                last.offset = (last.offset * n + level.offset * m) / (n + m).max(1.0);
                last.through = 0.5 - last.offset / cut.depth;
                last.points.extend(level.points);
                last.points.truncate(MANY_POINTS);
            } else if level.kind < last.kind {
                let faces = std::mem::take(&mut last.faces);
                *last = Level { faces, ..level };
            }
        }
        merged
    }
}

impl Cut {
    /// The level a cut `through` the model is caught by, if one is within `reach` millimetres
    /// of it: the nearest.
    pub fn caught(&self, through: f64, levels: &[Level], reach: f64) -> Option<usize> {
        let at = self.offset(through);
        let away = |level: &Level| (level.offset - at).abs();
        let near = levels.iter().zip(0..).filter(|(l, _)| away(l) <= reach);
        near.min_by(|a, b| {
            away(a.0)
                .total_cmp(&away(b.0))
                .then(a.0.kind.cmp(&b.0.kind))
        })
        .map(|(_, i)| i)
    }

    /// The next level on from a cut `through` the model, the way its length grows (`up`) or
    /// the other.
    pub fn next_level(&self, through: f64, levels: &[Level], up: bool) -> Option<usize> {
        let length = self.length(through);
        let tiny = self.depth * 1e-9;
        let on = |level: &Level| {
            let by = self.length(level.through) - length;
            if up { by > tiny } else { by < -tiny }
        };
        let away = |level: &Level| (self.length(level.through) - length).abs();
        let next = levels.iter().zip(0..).filter(|(l, _)| on(l));
        next.min_by(|a, b| away(a.0).total_cmp(&away(b.0)))
            .map(|(_, i)| i)
    }
}
