//! Thinned ink as strokes: runs of pixels between junctions and ends. Strokes that meet end
//! at the same node, so the curves made of them share a point. Specks, and the short stubs
//! thinning leaves at a stroke's side, are taken out.

use drift_core::DVec2;

use crate::ink::{AROUND, Ink};
use crate::middle;

/// A stroke: the points along its middle, in order. An open one runs from one node to
/// another (`ends`, which may be the same node); a closed one comes back to where it
/// starts, and has no ends unless it passes through a node (then both are that node, and
/// its first point is the node's).
#[derive(Clone, Debug)]
pub(crate) struct Stroke {
    pub points: Vec<DVec2>,
    pub closed: bool,
    pub ends: Option<[usize; 2]>,
}

/// The strokes of a picture and the nodes they meet at.
#[derive(Clone, Debug, Default)]
pub(crate) struct Strokes {
    pub nodes: Vec<DVec2>,
    pub strokes: Vec<Stroke>,
}

impl Strokes {
    /// Strokes found in a picture enlarged `times`, in the picture's own pixels: every
    /// point brought back, and each stroke's points thinned to about one a pixel, each the
    /// mean of those round it (which is where the stroke's soft edge put it, to a part of a
    /// pixel). Ends stay where they are.
    pub fn shrink(&mut self, times: usize) {
        if times <= 1 {
            return;
        }
        let k = times as f64;
        self.nodes.iter_mut().for_each(|p| *p /= k);
        for stroke in &mut self.strokes {
            let n = stroke.points.len();
            let from = &stroke.points;
            let mean = |middle: usize| -> DVec2 {
                let reach = times / 2;
                let around = (0..=2 * reach).filter_map(|d| {
                    let i = (middle + d).checked_sub(reach)?;
                    if stroke.closed && stroke.ends.is_none() {
                        Some(from[i % n])
                    } else {
                        from.get(i).copied()
                    }
                });
                let (sum, count) = around.fold((DVec2::ZERO, 0.0), |(s, c), p| (s + p, c + 1.0));
                sum / (count * k)
            };
            let open = !(stroke.closed && stroke.ends.is_none());
            let mut points: Vec<DVec2> = Vec::with_capacity(n / times + 2);
            for i in (0..n).step_by(times) {
                // (An end, or a closed stroke's first point at its node, as it is.)
                let fixed = open && (i == 0 || i == n - 1) || stroke.ends.is_some() && i == 0;
                points.push(if fixed { from[i] / k } else { mean(i) });
            }
            if open && !stroke.closed && (n - 1) % times != 0 {
                // (The last point, where the steps didn't land on it.)
                if (n - 1) % times < times.div_ceil(2) && points.len() > 1 {
                    points.pop();
                }
                points.push(from[n - 1] / k);
            }
            stroke.points = points;
        }
    }
}

/// A run of pixels between two groups of node pixels (`None`: a ring that meets none).
struct Path {
    pixels: Vec<usize>,
    ends: Option<[usize; 2]>,
}

/// The pixels of a thinned picture, sorted into node groups and the paths between them.
struct Raw {
    /// The pixels of each node group.
    groups: Vec<Vec<usize>>,
    paths: Vec<Path>,
}

fn neighbours(ink: &Ink, i: usize) -> impl Iterator<Item = usize> + '_ {
    let (x, y) = ((i % ink.w) as isize, (i / ink.w) as isize);
    AROUND
        .iter()
        .filter(move |(dx, dy)| ink.at(x + dx, y + dy))
        .map(move |(dx, dy)| (y + dy) as usize * ink.w + (x + dx) as usize)
}

fn raw(ink: &Ink) -> Raw {
    let n = ink.on.len();
    // A pixel along a stroke has two neighbours; any other is a node pixel.
    let node: Vec<bool> = (0..n)
        .map(|i| ink.on[i] && neighbours(ink, i).count() != 2)
        .collect();
    // Node pixels that touch are one node.
    let mut group_of = vec![usize::MAX; n];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in (0..n).filter(|i| node[*i]) {
        if group_of[i] != usize::MAX {
            continue;
        }
        let g = groups.len();
        let mut members = vec![i];
        group_of[i] = g;
        let mut k = 0;
        while k < members.len() {
            for j in neighbours(ink, members[k]) {
                if node[j] && group_of[j] == usize::MAX {
                    group_of[j] = g;
                    members.push(j);
                }
            }
            k += 1;
        }
        groups.push(members);
    }
    let mut seen = vec![false; n];
    let mut paths = Vec::new();
    // From every node pixel, along each stroke that leaves it.
    for start in (0..n).filter(|i| node[*i]) {
        let firsts: Vec<usize> = neighbours(ink, start).filter(|j| !node[*j]).collect();
        for first in firsts {
            if seen[first] {
                continue;
            }
            let mut pixels = vec![first];
            seen[first] = true;
            let (mut prev, mut at) = (start, first);
            let end = loop {
                // (Two neighbours: the one it came from, and the next.)
                let Some(next) = neighbours(ink, at).find(|j| *j != prev) else {
                    break start;
                };
                if node[next] {
                    break next;
                }
                if seen[next] {
                    break start;
                }
                seen[next] = true;
                pixels.push(next);
                (prev, at) = (at, next);
            };
            paths.push(Path {
                pixels,
                ends: Some([group_of[start], group_of[end]]),
            });
        }
    }
    // What is left meets no node: rings.
    for start in (0..n).filter(|i| ink.on[*i] && !node[*i]) {
        if seen[start] {
            continue;
        }
        let mut pixels = vec![start];
        seen[start] = true;
        let mut at = start;
        while let Some(next) = neighbours(ink, at).find(|j| !seen[*j] && !node[*j]) {
            seen[next] = true;
            pixels.push(next);
            at = next;
        }
        paths.push(Path { pixels, ends: None });
    }
    Raw { groups, paths }
}

/// The strokes of thinned ink, after taking out (from the ink too) what is shorter than
/// `detail` pixels and ends free: specks, and stubs at a stroke's side.
pub(crate) fn strokes(ink: &mut Ink, detail: f64) -> Strokes {
    let mut found = raw(ink);
    // (A stub taken out can leave its stroke with another: a few rounds settle it.)
    for _ in 0..6 {
        let mut ends_at = vec![0usize; found.groups.len()];
        for [a, b] in found.paths.iter().filter_map(|p| p.ends) {
            ends_at[a] += 1;
            ends_at[b] += 1;
        }
        // A free end: a node of one pixel that one stroke ends at.
        let free = |g: usize| found.groups[g].len() == 1 && ends_at[g] == 1;
        let mut gone: Vec<usize> = Vec::new();
        for path in &found.paths {
            let short = (path.pixels.len() as f64 + 1.0) < detail;
            match path.ends {
                None if short => gone.extend(&path.pixels),
                Some([a, b]) if short && (free(a) || free(b) || a == b) => {
                    gone.extend(&path.pixels);
                    for g in [a, b] {
                        if free(g) {
                            gone.extend(&found.groups[g]);
                        }
                    }
                }
                _ => {}
            }
        }
        // A blot no stroke leaves.
        for (g, pixels) in found.groups.iter().enumerate() {
            if ends_at[g] == 0 && (pixels.len() as f64) < detail {
                gone.extend(pixels);
            }
        }
        if gone.is_empty() {
            break;
        }
        for i in gone {
            ink.on[i] = false;
        }
        found = raw(ink);
    }
    let at = |i: usize| middle(i % ink.w, i / ink.w, ink.h);
    let nodes: Vec<DVec2> = found
        .groups
        .iter()
        .map(|g| g.iter().map(|i| at(*i)).sum::<DVec2>() / g.len() as f64)
        .collect();
    let mut strokes: Vec<Stroke> = found
        .paths
        .iter()
        .map(|path| match path.ends {
            None => Stroke {
                points: path.pixels.iter().map(|i| at(*i)).collect(),
                closed: true,
                ends: None,
            },
            Some([a, b]) => Stroke {
                points: std::iter::once(nodes[a])
                    .chain(path.pixels.iter().map(|i| at(*i)))
                    .chain([nodes[b]])
                    .collect(),
                closed: false,
                ends: Some([a, b]),
            },
        })
        .collect();
    join_through(&mut strokes, nodes.len());
    Strokes { nodes, strokes }
}

/// Where exactly two stroke ends meet at a node there is no junction: the two are one
/// stroke through it (or, both ends of one stroke, a closed one).
fn join_through(strokes: &mut Vec<Stroke>, nodes: usize) {
    loop {
        let mut ends_at: Vec<Vec<(usize, usize)>> = vec![Vec::new(); nodes];
        for (k, s) in strokes.iter().enumerate() {
            if let (false, Some([a, b])) = (s.closed, s.ends) {
                ends_at[a].push((k, 0));
                ends_at[b].push((k, 1));
            }
        }
        let Some(pair) = ends_at.iter().find(|e| e.len() == 2) else {
            return;
        };
        let ((i, i_end), (j, j_end)) = (pair[0], pair[1]);
        if i == j {
            // It comes back to its own start: closed, through the node.
            let s = &mut strokes[i];
            s.points.pop();
            s.closed = true;
            continue;
        }
        // Stroke `i` turned to end at the node, `j` to start there.
        let mut first = strokes[i].clone();
        if i_end == 0 {
            first.points.reverse();
            first.ends = first.ends.map(|[a, b]| [b, a]);
        }
        let mut second = strokes[j].clone();
        if j_end == 1 {
            second.points.reverse();
            second.ends = second.ends.map(|[a, b]| [b, a]);
        }
        first.points.extend(second.points.into_iter().skip(1));
        first.ends = match (first.ends, second.ends) {
            (Some([a, _]), Some([_, b])) => Some([a, b]),
            _ => None,
        };
        strokes[i] = first;
        strokes.remove(j);
    }
}
