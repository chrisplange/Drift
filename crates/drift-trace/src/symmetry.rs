//! Symmetry noticed and made exact: a part of the picture (strokes joined to each other)
//! that is nearly its own mirror image about a plumb line is traced on one side only, and
//! the other side made that side's image, curve for curve. It is noticed in the strokes,
//! before they are fitted: fitted first, the two sides come out cut into different pieces,
//! and no longer match. What is on one side only (a button, a cushion out of place) is
//! traced where it is.

use drift_core::DVec2;

use std::collections::HashMap;

use crate::fit::{Drawing, Seg};
use crate::graph::{Stroke, Strokes};

/// A part of the drawing that mirrors itself.
#[derive(Clone, Debug)]
pub(crate) struct Mirror {
    /// 0: about a plumb line (x is mirrored).
    axis: usize,
    /// Where the line is, along that axis.
    at: f64,
    /// Twins: the node before the line, and the one after it.
    pairs: Vec<(usize, usize)>,
    /// Nodes on the line.
    on: Vec<usize>,
    /// The part's box, and how near counts as the same place.
    min: DVec2,
    max: DVec2,
    tol: f64,
}

impl Mirror {
    fn image(&self, p: DVec2) -> DVec2 {
        let mut q = p;
        q[self.axis] = 2.0 * self.at - p[self.axis];
        q
    }
}

/// What was noticed in the strokes: for each part that mirrors itself, its line, the
/// strokes of its near side that the far side is to be the image of (those of the far side
/// they stand for are taken out of the strokes), and the nodes that are twins or on the line.
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    parts: Vec<PlannedPart>,
}

#[derive(Clone, Debug)]
struct PlannedPart {
    mirror: Mirror,
    /// Strokes (as they are numbered once planned) to be mirrored.
    twinned: Vec<usize>,
    /// Nodes made where a stroke was cut on the line and ran smoothly across it (no corner
    /// there): the two halves are to meet smoothly again.
    smooth: Vec<usize>,
}

/// Points, to ask what is near a place.
struct Near {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<DVec2>>,
}

impl Near {
    fn new(cell: f64) -> Self {
        Self {
            cell,
            cells: HashMap::new(),
        }
    }

    fn key(&self, p: DVec2) -> (i64, i64) {
        (
            (p.x / self.cell).floor() as i64,
            (p.y / self.cell).floor() as i64,
        )
    }

    fn add(&mut self, p: DVec2) {
        let key = self.key(p);
        self.cells.entry(key).or_default().push(p);
    }

    /// The point nearest `p`, within a cell's size of it.
    fn nearest(&self, p: DVec2) -> Option<DVec2> {
        let (x, y) = self.key(p);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .copied()
            .filter(|q| q.distance(p) <= self.cell)
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    }

    /// Whether a point is within a cell's size of `p`.
    fn has(&self, p: DVec2) -> bool {
        let (x, y) = self.key(p);
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                self.cells
                    .get(&(x + dx, y + dy))
                    .is_some_and(|c| c.iter().any(|q| q.distance(p) <= self.cell))
            })
        })
    }
}

/// The parts of the picture: its strokes, by which share nodes. A ring that meets nothing
/// goes with the part whose box it is in (the smallest such), or is a part by itself.
fn parts(strokes: &Strokes) -> Vec<Vec<usize>> {
    let n = strokes.nodes.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for s in &strokes.strokes {
        if let Some([a, b]) = s.ends {
            let (ra, rb) = (root(&mut group, a), root(&mut group, b));
            group[ra] = rb;
        }
    }
    let mut by_root: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    let mut rings = Vec::new();
    for (k, s) in strokes.strokes.iter().enumerate() {
        match s.ends {
            Some([a, _]) => by_root.entry(root(&mut group, a)).or_default().push(k),
            None => rings.push(k),
        }
    }
    let mut parts: Vec<Vec<usize>> = by_root.into_values().collect();
    let boxed = |part: &[usize]| {
        let (mut min, mut max) = (DVec2::MAX, DVec2::MIN);
        for p in part.iter().flat_map(|k| &strokes.strokes[*k].points) {
            min = min.min(*p);
            max = max.max(*p);
        }
        (min, max)
    };
    let boxes: Vec<(DVec2, DVec2)> = parts.iter().map(|p| boxed(p)).collect();
    for ring in rings {
        let (min, max) = boxed(&[ring]);
        let home = (0..boxes.len())
            .filter(|i| min.cmpge(boxes[*i].0).all() && max.cmple(boxes[*i].1).all())
            .min_by(|i, j| {
                let area = |b: &(DVec2, DVec2)| (b.1 - b.0).element_product();
                area(&boxes[*i]).total_cmp(&area(&boxes[*j]))
            });
        match home {
            Some(i) => parts[i].push(ring),
            None => parts.push(vec![ring]),
        }
    }
    parts
}

/// Where each part's mirror line is, with the part's box and how near counts as the same
/// place; `None` for a part that doesn't mirror itself. Parts of one thing (a screen and the
/// outline round it) share a line: where one part's line passes within reach of another's
/// and their widths overlap, both take the one between them, by how much each has drawn.
fn shared_lines(strokes: &Strokes, smoothness: f64) -> Vec<Option<(f64, DVec2, DVec2, f64)>> {
    // Each part's own line, and how many points it has.
    // (Its place, the part's box, how near is near, and how many points the part has.)
    type Own = Option<(f64, DVec2, DVec2, f64, f64)>;
    let mut found: Vec<Own> = Vec::new();
    for part in parts(strokes) {
        found.push((|| {
            let all: Vec<DVec2> = part
                .iter()
                .flat_map(|k| strokes.strokes[*k].points.iter().copied())
                .collect();
            if all.len() < 40 {
                return None;
            }
            let (mut min, mut max) = (DVec2::MAX, DVec2::MIN);
            for p in &all {
                min = min.min(*p);
                max = max.max(*p);
            }
            let tol = (2.0 * smoothness).max((max.x - min.x) / 80.0);
            let mut near = Near::new(tol);
            all.iter().for_each(|p| near.add(*p));
            // The line: where most of the part lies on its own image, near the box's middle.
            let share = |at: f64| -> f64 {
                let on = all
                    .iter()
                    .filter(|p| near.has(DVec2::new(2.0 * at - p.x, p.y)))
                    .count();
                on as f64 / all.len() as f64
            };
            let middle = (min.x + max.x) / 2.0;
            let (score, at) = (-12..=12)
                .map(|k| middle + f64::from(k) * tol / 4.0)
                .map(|at| (share(at), at))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)))?;
            if score < 0.75 {
                return None;
            }
            // Exactly where: moved by half of how far, on the whole, the points' images fall
            // to one side of the points nearest them. Only points on strokes that run up
            // and down say anything: along a level stroke an image falls on the stroke
            // wherever the line is.
            let upright: Vec<DVec2> = part
                .iter()
                .flat_map(|k| {
                    let pts = &strokes.strokes[*k].points;
                    (1..pts.len().saturating_sub(1)).filter_map(move |i| {
                        let d = pts[i + 1] - pts[i - 1];
                        (d.y.abs() > 0.8 * d.length()).then_some(pts[i])
                    })
                })
                .collect();
            let mut at = at;
            for _ in 0..4 {
                let off: Vec<f64> = upright
                    .iter()
                    .filter(|p| (p.x - at).abs() > tol)
                    .filter_map(|p| {
                        let image = DVec2::new(2.0 * at - p.x, p.y);
                        Some(near.nearest(image)?.x - image.x)
                    })
                    .collect();
                if off.len() < 8 {
                    break;
                }
                at += off.iter().sum::<f64>() / off.len() as f64 / 2.0;
            }
            Some((at, min, max, tol, all.len() as f64))
        })());
    }
    // Lines of parts of one thing, made one.
    let n = found.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            let (Some(a), Some(b)) = (found[i], found[j]) else {
                continue;
            };
            let overlap = a.2.x.min(b.2.x) - a.1.x.max(b.1.x);
            let narrower = (a.2.x - a.1.x).min(b.2.x - b.1.x);
            if (a.0 - b.0).abs() <= a.3.max(b.3) && overlap >= 0.5 * narrower {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri] = rj;
            }
        }
    }
    let mut sums = vec![(0.0, 0.0); n];
    for (i, own) in found.iter().enumerate() {
        if let Some((at, .., weight)) = *own {
            let r = root(&mut group, i);
            sums[r].0 += at * weight;
            sums[r].1 += weight;
        }
    }
    (0..n)
        .map(|i| {
            let (_, min, max, tol, _) = found[i]?;
            let (sum, weight) = sums[root(&mut group, i)];
            Some((sum / weight, min, max, tol))
        })
        .collect()
}

/// How much of a stroke must lie on the other side's image for the two to be taken as twins:
/// most of it. The rest (an end rounded a little differently) is the drawing's unevenness,
/// and goes with the side that is kept.
const MATCH: f64 = 0.7;

/// Notice the parts that mirror themselves about a plumb line, and get the strokes ready:
/// strokes that cross the line are cut on it, and far-side strokes that are the image of
/// near-side ones are taken out (the near side's curves will be mirrored in their place).
pub(crate) fn plan(strokes: &mut Strokes, smoothness: f64) -> Plan {
    let mut planned = Plan::default();
    // (Strokes taken out are emptied here, and dropped at the end: numbers stay put.)
    let mut gone = vec![false; strokes.strokes.len()];
    let lines = shared_lines(strokes, smoothness);
    for (part, line) in parts(strokes).into_iter().zip(lines) {
        let Some((at, min, max, tol)) = line else {
            continue;
        };
        let image = |p: DVec2| DVec2::new(2.0 * at - p.x, p.y);
        // Cut the strokes that cross the line, on it.
        let mut part = part;
        let mut smooth: Vec<usize> = Vec::new();
        let mut k = 0;
        while k < part.len() {
            let index = part[k];
            k += 1;
            let stroke = &strokes.strokes[index];
            let pts = &stroke.points;
            // (One that runs along the line stays whole.)
            if pts.iter().all(|p| (p.x - at).abs() <= tol / 2.0) {
                continue;
            }
            let ring = stroke.closed && stroke.ends.is_none();
            // (A circle stays a circle: it is its own image where it stands, or has a twin.)
            if ring
                && crate::fit::circle_through(pts).is_some_and(|(c, r)| {
                    pts.iter().all(|p| (p.distance(c) - r).abs() <= smoothness)
                })
            {
                continue;
            }
            let n = pts.len();
            let crossing = (0..if ring { n } else { n - 1 }).find(|&i| {
                let (p, q) = (pts[i], pts[(i + 1) % n]);
                // (A point exactly on the line counts as beyond it.)
                ((p.x < at) != (q.x < at))
                    // (Not at its very ends: there it only starts on the line.)
                    && (ring || (i > 0 && i + 2 < n))
            });
            let Some(i) = crossing else { continue };
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let on = p.lerp(q, (at - p.x) / (q.x - p.x));
            let node = strokes.nodes.len();
            strokes.nodes.push(DVec2::new(at, on.y));
            // Whether it turns a corner there (as `fit` finds corners: a sharp turn over a
            // few points that is as sharp over half as many), or runs smoothly across.
            let turn = |span: usize| -> Option<f64> {
                let (before, after) = if ring {
                    (pts[(i + n - span) % n], pts[(i + 1 + span) % n])
                } else {
                    (*pts.get(i.checked_sub(span)?)?, *pts.get(i + 1 + span)?)
                };
                let (u, v) = (p - before, after - q);
                (u.length() > 1e-9 && v.length() > 1e-9).then(|| u.angle_to(v).abs())
            };
            if let (Some(wide), Some(near)) = (turn(6), turn(3))
                && !(wide > 40f64.to_radians() && near > 0.7 * wide)
            {
                smooth.push(node);
            }
            let cut = strokes.nodes[node];
            if ring {
                // Opened at the crossing: from the line round to the line.
                let mut round: Vec<DVec2> = vec![cut];
                round.extend((0..n).map(|d| pts[(i + 1 + d) % n]));
                round.push(cut);
                strokes.strokes[index] = Stroke {
                    points: round,
                    closed: false,
                    ends: Some([node, node]),
                };
                // (It crosses again further round: looked at once more.)
                k -= 1;
            } else {
                let ends = stroke.ends.unwrap_or([node, node]);
                let (first, second) = (pts[..=i].to_vec(), pts[i + 1..].to_vec());
                let closed_through = stroke.closed;
                let mut head = first;
                head.push(cut);
                let mut tail = vec![cut];
                tail.extend(second);
                if closed_through {
                    // (Closed through a node: its last point is its first.)
                    tail.push(head[0]);
                }
                strokes.strokes[index] = Stroke {
                    points: head,
                    closed: false,
                    ends: Some([ends[0], node]),
                };
                strokes.strokes.push(Stroke {
                    points: tail,
                    closed: false,
                    ends: Some([node, ends[1]]),
                });
                gone.push(false);
                part.push(strokes.strokes.len() - 1);
                k -= 1;
            }
        }
        // Which side each stroke is on.
        #[derive(Clone, Copy, PartialEq)]
        enum Side {
            Near,
            Far,
            Other,
        }
        let side = |s: &Stroke| {
            let (lo, hi) = s.points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                (lo.min(p.x), hi.max(p.x))
            });
            if hi <= at + tol / 2.0 && lo < at - tol / 2.0 {
                Side::Near
            } else if lo >= at - tol / 2.0 && hi > at + tol / 2.0 {
                Side::Far
            } else {
                Side::Other
            }
        };
        let sides: Vec<Side> = part.iter().map(|k| side(&strokes.strokes[*k])).collect();
        let of = |want: Side| {
            part.iter()
                .zip(&sides)
                .filter(move |(_, s)| **s == want)
                .map(|(k, _)| *k)
        };
        let matched = |stroke: &Stroke, among: &Near| -> f64 {
            let on = stroke
                .points
                .iter()
                .filter(|p| among.has(image(**p)))
                .count();
            on as f64 / stroke.points.len().max(1) as f64
        };
        // Near strokes whose image the far side has; far strokes those images stand for;
        // and back again, so that a near stroke is mirrored only where far ones go.
        let mut far_points = Near::new(tol);
        of(Side::Far)
            .flat_map(|k| strokes.strokes[k].points.clone())
            .for_each(|p| far_points.add(p));
        let mut twinned: Vec<usize> = of(Side::Near)
            .filter(|k| matched(&strokes.strokes[*k], &far_points) >= MATCH)
            .collect();
        let mut covered: Vec<usize> = Vec::new();
        for _ in 0..2 {
            // (Twice as far off counts for taking a far stroke out: left in beside the
            // image that stands for it, it would be drawn twice.)
            let mut near_points = Near::new(2.0 * tol);
            twinned
                .iter()
                .flat_map(|k| strokes.strokes[*k].points.clone())
                .for_each(|p| near_points.add(p));
            covered = of(Side::Far)
                .filter(|k| matched(&strokes.strokes[*k], &near_points) >= MATCH)
                .collect();
            let mut covered_points = Near::new(tol);
            covered
                .iter()
                .flat_map(|k| strokes.strokes[*k].points.clone())
                .for_each(|p| covered_points.add(p));
            twinned.retain(|k| matched(&strokes.strokes[*k], &covered_points) >= MATCH);
        }
        if twinned.is_empty() {
            continue;
        }
        // Nodes: on the line (put exactly on it), or twins.
        let mut mirror = Mirror {
            axis: 0,
            at,
            pairs: Vec::new(),
            on: Vec::new(),
            min,
            max,
            tol,
        };
        let part_nodes: std::collections::BTreeSet<usize> = part
            .iter()
            .filter_map(|k| strokes.strokes[*k].ends)
            .flatten()
            .collect();
        for &i in &part_nodes {
            let p = strokes.nodes[i];
            if (p.x - at).abs() <= tol / 2.0 {
                mirror.on.push(i);
                strokes.nodes[i].x = at;
            }
        }
        let near_nodes: std::collections::BTreeSet<usize> = twinned
            .iter()
            .filter_map(|k| strokes.strokes[*k].ends)
            .flatten()
            .filter(|i| !mirror.on.contains(i))
            .collect();
        for &i in &near_nodes {
            let want = image(strokes.nodes[i]);
            let twin = part_nodes
                .iter()
                .copied()
                .filter(|j| *j != i && !mirror.on.contains(j) && !near_nodes.contains(j))
                .map(|j| (strokes.nodes[j].distance(want), j))
                .filter(|(d, _)| *d <= 1.5 * tol)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, j)) = twin
                && !mirror.pairs.iter().any(|(_, other)| *other == j)
            {
                strokes.nodes[j] = want;
                mirror.pairs.push((i, j));
            }
        }
        for k in covered {
            gone[k] = true;
        }
        // (Strokes end where their nodes now are.)
        for &k in &part {
            let stroke = &mut strokes.strokes[k];
            if let (Some([a, b]), false) = (stroke.ends, stroke.closed) {
                let last = stroke.points.len() - 1;
                stroke.points[0] = strokes.nodes[a];
                stroke.points[last] = strokes.nodes[b];
            }
        }
        planned.parts.push(PlannedPart {
            mirror,
            twinned,
            smooth,
        });
    }
    // Take the far-side strokes out, and renumber what is to be mirrored.
    let mut number = vec![usize::MAX; gone.len()];
    let mut kept = 0;
    for (k, gone) in gone.iter().enumerate() {
        if !gone {
            number[k] = kept;
            kept += 1;
        }
    }
    let mut k = 0;
    strokes.strokes.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    for part in &mut planned.parts {
        part.twinned = part.twinned.iter().map(|k| number[*k]).collect();
    }
    planned
}

/// The twin of node `i` across `mirror`: the one it has, itself if it is on the line (it is
/// put exactly on it), or a new node at its image. What is found is noted in `added`
/// (pairs, and nodes on the line).
fn twin_node(
    drawing: &mut Drawing,
    twin: &mut HashMap<usize, usize>,
    added: &mut (Vec<(usize, usize)>, Vec<usize>),
    mirror: &Mirror,
    i: usize,
) -> usize {
    if let Some(j) = twin.get(&i) {
        return *j;
    }
    let p = drawing.nodes[i];
    let j = if (p[mirror.axis] - mirror.at).abs() <= mirror.tol / 4.0 {
        drawing.nodes[i][mirror.axis] = mirror.at;
        added.1.push(i);
        i
    } else {
        drawing.nodes.push(mirror.image(p));
        added.0.push((i, drawing.nodes.len() - 1));
        drawing.nodes.len() - 1
    };
    twin.insert(i, j);
    j
}

/// Add the far side: for every curve fitted to a stroke that is to be mirrored, its image,
/// between the twins of its ends (made, where an end has none yet). The mirrors come back,
/// for keeping the two sides each other's image as the curves are tidied.
pub(crate) fn reflect(drawing: &mut Drawing, plan: &Plan) -> Vec<Mirror> {
    let mut mirrors = Vec::new();
    for part in &plan.parts {
        let mut m = part.mirror.clone();
        let mut twin: HashMap<usize, usize> = HashMap::new();
        for &(i, j) in &m.pairs {
            twin.insert(i, j);
        }
        for &i in &m.on {
            twin.insert(i, i);
            drawing.nodes[i][m.axis] = m.at;
        }
        // (The mirror as it is; twins and on-line nodes found on the way are added after.)
        let shape = m.clone();
        let mut added: (Vec<(usize, usize)>, Vec<usize>) = Default::default();
        for &stroke in &part.twinned {
            let Some(range) = drawing.seg_ranges.get(stroke).cloned() else {
                continue;
            };
            for k in range {
                let mut twin_of = |drawing: &mut Drawing, i: usize| -> usize {
                    twin_node(drawing, &mut twin, &mut added, &shape, i)
                };
                // A curve that ends where its stroke was cut on the line, and ran smoothly
                // across: a line and its image would meet at a point there, so the two are
                // one arc through it (or, bulging less than the strokes are known to, one
                // line); a pen curve arrives level.
                let cut_at = |i: usize| part.smooth.contains(&i);
                match drawing.segs[k].clone() {
                    Seg::Line {
                        a,
                        b,
                        middle,
                        weight,
                    } if cut_at(a) != cut_at(b) => {
                        let (on, far) = if cut_at(a) { (a, b) } else { (b, a) };
                        let twin = twin_of(drawing, far);
                        let (from, to, through) =
                            (drawing.nodes[far], drawing.nodes[twin], drawing.nodes[on]);
                        let chord = to - from;
                        if twin != far && chord.length() > 1e-9 {
                            let sagitta =
                                (through - (from + to) / 2.0).dot(chord.normalize().perp());
                            drawing.segs[k] = if sagitta.abs() < shape.tol / 2.0 {
                                Seg::Line {
                                    a: far,
                                    b: twin,
                                    middle: (middle + shape.image(middle)) / 2.0,
                                    weight: 2.0 * weight,
                                }
                            } else {
                                Seg::Arc {
                                    a: far,
                                    b: twin,
                                    sagitta,
                                }
                            };
                            continue;
                        }
                    }
                    Seg::Bezier { a, b, c1, c2 } if cut_at(a) || cut_at(b) => {
                        let other = 1 - shape.axis;
                        let (mut c1, mut c2) = (c1, c2);
                        if cut_at(a) {
                            c1[other] = drawing.nodes[a][other];
                        }
                        if cut_at(b) {
                            c2[other] = drawing.nodes[b][other];
                        }
                        drawing.segs[k] = Seg::Bezier { a, b, c1, c2 };
                    }
                    _ => {}
                }
                let image = match drawing.segs[k].clone() {
                    Seg::Line {
                        a,
                        b,
                        middle,
                        weight,
                    } => Seg::Line {
                        a: twin_of(drawing, a),
                        b: twin_of(drawing, b),
                        middle: shape.image(middle),
                        weight,
                    },
                    Seg::Arc { a, b, sagitta } => Seg::Arc {
                        a: twin_of(drawing, a),
                        b: twin_of(drawing, b),
                        sagitta: -sagitta,
                    },
                    Seg::Bezier { a, b, c1, c2 } => Seg::Bezier {
                        a: twin_of(drawing, a),
                        b: twin_of(drawing, b),
                        c1: shape.image(c1),
                        c2: shape.image(c2),
                    },
                    Seg::Circle { center, radius } => Seg::Circle {
                        center: shape.image(center),
                        radius,
                    },
                };
                drawing.segs.push(image);
            }
        }
        m.pairs.extend(added.0);
        m.on.extend(added.1);
        mirrors.push(m);
    }
    mirrors
}

/// Make the far side the near side's image exactly: twins' places, and the curves between
/// twins (an arc's bulge and a pen curve's handles the mean of the two sides'). A circle on
/// the line is centred on it, and circles that are twins made the same.
pub(crate) fn mirror_exactly(drawing: &mut Drawing, mirrors: &[Mirror]) -> Vec<DVec2> {
    let mut to = drawing.nodes.clone();
    for m in mirrors {
        // Each node's twin (itself, on the line).
        let mut twin: Vec<Option<usize>> = vec![None; drawing.nodes.len()];
        for &(i, j) in &m.pairs {
            to[j] = m.image(to[i]);
            twin[i] = Some(j);
            twin[j] = Some(i);
        }
        for &i in &m.on {
            to[i][m.axis] = m.at;
            twin[i] = Some(i);
        }
        let ends = |seg: &Seg| match *seg {
            Seg::Line { a, b, .. } | Seg::Arc { a, b, .. } | Seg::Bezier { a, b, .. } => {
                Some((a, b))
            }
            Seg::Circle { .. } => None,
        };
        let mut done = vec![false; drawing.segs.len()];
        for k in 0..drawing.segs.len() {
            let Some((a, b)) = ends(&drawing.segs[k]) else {
                continue;
            };
            let (Some(ta), Some(tb)) = (twin[a], twin[b]) else {
                continue;
            };
            if done[k] {
                continue;
            }
            // Its image: a curve of the same kind between its ends' twins.
            let image = (0..drawing.segs.len()).find(|&j| {
                !done[j]
                    && std::mem::discriminant(&drawing.segs[j])
                        == std::mem::discriminant(&drawing.segs[k])
                    && ends(&drawing.segs[j])
                        .is_some_and(|(c, d)| (c, d) == (ta, tb) || (c, d) == (tb, ta))
                    && (j != k || (ta, tb) == (b, a))
            });
            let Some(j) = image else { continue };
            done[k] = true;
            done[j] = true;
            // (Whether the image runs the same way as this one's image would.)
            let same_way = ends(&drawing.segs[j]).is_some_and(|(c, _)| c == ta);
            let pair = (drawing.segs[k].clone(), drawing.segs[j].clone());
            match pair {
                // A mirror turns a bulge to the other side; so does running the other way.
                (Seg::Arc { sagitta: s1, .. }, Seg::Arc { sagitta: s2, .. }) if j != k => {
                    let as_this = if same_way { -s2 } else { s2 };
                    if as_this * s1 > 0.0 {
                        let mean = (s1 + as_this) / 2.0;
                        if let Seg::Arc { sagitta, .. } = &mut drawing.segs[k] {
                            *sagitta = mean;
                        }
                        if let Seg::Arc { sagitta, .. } = &mut drawing.segs[j] {
                            *sagitta = if same_way { -mean } else { mean };
                        }
                    }
                }
                (Seg::Bezier { c1, c2, .. }, Seg::Bezier { c1: d1, c2: d2, .. }) => {
                    // (The handles as this one has them, from the other's image; for a
                    // curve that is its own image, its own handles swapped.)
                    let (e1, e2) = if j == k || !same_way {
                        (m.image(d2), m.image(d1))
                    } else {
                        (m.image(d1), m.image(d2))
                    };
                    let (n1, n2) = ((c1 + e1) / 2.0, (c2 + e2) / 2.0);
                    if let Seg::Bezier { c1, c2, .. } = &mut drawing.segs[k] {
                        (*c1, *c2) = (n1, n2);
                    }
                    if j != k
                        && let Seg::Bezier { c1, c2, .. } = &mut drawing.segs[j]
                    {
                        (*c1, *c2) = if same_way {
                            (m.image(n1), m.image(n2))
                        } else {
                            (m.image(n2), m.image(n1))
                        };
                    }
                }
                _ => {}
            }
        }
        // Circles within the part: on the line, or twins.
        let inside = |p: DVec2| {
            p.cmpge(m.min - DVec2::splat(m.tol)).all() && p.cmple(m.max + DVec2::splat(m.tol)).all()
        };
        let circles: Vec<usize> = (0..drawing.segs.len())
            .filter(|k| matches!(drawing.segs[*k], Seg::Circle { center, .. } if inside(center)))
            .collect();
        for (n, &k) in circles.iter().enumerate() {
            let Seg::Circle { center, radius } = drawing.segs[k] else {
                continue;
            };
            if (center[m.axis] - m.at).abs() <= m.tol / 2.0 {
                if let Seg::Circle { center, .. } = &mut drawing.segs[k] {
                    center[m.axis] = m.at;
                }
                continue;
            }
            for &j in &circles[n + 1..] {
                let Seg::Circle {
                    center: other,
                    radius: r,
                } = drawing.segs[j]
                else {
                    continue;
                };
                if other.distance(m.image(center)) <= m.tol && (r - radius).abs() <= m.tol {
                    let mean = (center + m.image(other)) / 2.0;
                    let size = (radius + r) / 2.0;
                    drawing.segs[k] = Seg::Circle {
                        center: mean,
                        radius: size,
                    };
                    drawing.segs[j] = Seg::Circle {
                        center: m.image(mean),
                        radius: size,
                    };
                }
            }
        }
    }
    to
}
