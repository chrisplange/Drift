//! A mesh's own edges, from wherever it is seen: those its faces meet at an angle in, the chains
//! they make end to end, and the circles those go round.

use std::collections::{BTreeMap, HashMap};

use drift_core::DVec3;

use super::arcs::{Circle, runs, start_at_arc_end};
use super::mesh::Mesh;
use super::project::CREASE;

/// The edges (each its lower vertex first) where two faces meet at more than [`CREASE`], and
/// those that aren't between two faces: open borders, but for the ones `skip` passes over, and
/// where more than two meet. Each other edge goes to `smooth`, with the normals beside it, the
/// same way out.
pub(super) fn sharp(
    mesh: &Mesh,
    normals: &[DVec3],
    skip: impl Fn(u32, u32) -> bool,
    mut smooth: impl FnMut(u32, u32, [DVec3; 2]),
) -> Vec<(u32, u32)> {
    // Each edge's faces, and whether the face runs along it from the lower vertex. (Ordered,
    // so the same model always makes the same drawing.)
    let mut faces: BTreeMap<(u32, u32), Vec<(usize, bool)>> = BTreeMap::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            faces
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((i, a < b));
        }
    }
    let mut sharp = Vec::new();
    for (&(a, b), faces) in &faces {
        match faces[..] {
            [(f, fwd), (g, gwd)] => {
                let n = normals[f];
                // (Faces wound opposite ways, as sloppy files have them.)
                let m = if fwd == gwd { -normals[g] } else { normals[g] };
                if n.dot(m) < CREASE {
                    sharp.push((a, b));
                } else {
                    smooth(a, b, [n, m]);
                }
            }
            [_] if skip(a, b) => {}
            _ => sharp.push((a, b)),
        }
    }
    sharp
}

/// Edges that follow one another, where no others meet.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chain {
    /// Which edges, in order.
    pub edges: Vec<usize>,
    /// The vertices along it, one more than the edges: the first again at the end if it is closed.
    pub points: Vec<u32>,
}

/// `edges` as chains: each edge in one, broken wherever other than two meet.
pub(super) fn chains(edges: &[(u32, u32)]) -> Vec<Chain> {
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        at.entry(*a).or_default().push(i);
        at.entry(*b).or_default().push(i);
    }
    let mut chains = Vec::new();
    let mut used = vec![false; edges.len()];
    // From where chains end first, then what is left: closed ones.
    let ends = (0..edges.len()).flat_map(|i| [(i, edges[i].0), (i, edges[i].1)]);
    let ends = ends.filter(|(_, v)| at.get(v).is_some_and(|e| e.len() != 2));
    let rest = (0..edges.len()).map(|i| (i, edges[i].0));
    for (first, from) in ends.chain(rest) {
        if used[first] {
            continue;
        }
        let mut chain = Vec::new();
        let mut points = vec![from];
        let (mut e, mut v) = (first, from);
        loop {
            used[e] = true;
            chain.push(e);
            v = if edges[e].0 == v {
                edges[e].1
            } else {
                edges[e].0
            };
            points.push(v);
            match at.get(&v).map(Vec::as_slice) {
                Some([a, b]) => e = if *a == e { *b } else { *a },
                _ => break,
            }
            if used[e] {
                break;
            }
        }
        chains.push(Chain {
            edges: chain,
            points,
        });
    }
    chains
}

/// Which circle each of `edges` is a facet of, and the circles that runs of them go round.
/// `size` is the model's.
pub(super) fn circled(
    vertices: &[DVec3],
    edges: &[(u32, u32)],
    size: f64,
) -> (Vec<Option<usize>>, Vec<Circle>) {
    let mut circle_of: Vec<Option<usize>> = vec![None; edges.len()];
    let mut circles = Vec::new();
    for Chain {
        edges: mut chain,
        points,
    } in chains(edges)
    {
        let closed = points.len() > 3 && points.first() == points.last();
        let mut points: Vec<DVec3> = points.iter().map(|i| vertices[*i as usize]).collect();
        if closed {
            let start = start_at_arc_end(&mut points, size);
            let edges = chain.len();
            chain.rotate_left(start % edges);
        }
        for run in runs(&points, size) {
            circles.push(run.circle);
            for e in &chain[run.first..run.first + run.edges] {
                circle_of[*e] = Some(circles.len() - 1);
            }
        }
    }
    (circle_of, circles)
}
