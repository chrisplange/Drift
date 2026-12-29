//! Fitted curves made regular, as a drawing has them: lines nearly level or plumb made so,
//! lines end to end in a line made one, nearly equal radii made equal, and an arc that
//! nearly leaves a line along it made to.

use drift_core::DVec2;

use crate::Options;
use crate::fit::{Drawing, Seg, arc_circle, between_lines};

/// Sets of things that are to share a value (union–find).
struct Classes(Vec<usize>);

impl Classes {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn of(&mut self, i: usize) -> usize {
        let mut root = i;
        while self.0[root] != root {
            root = self.0[root];
        }
        let mut at = i;
        while self.0[at] != root {
            at = std::mem::replace(&mut self.0[at], root);
        }
        root
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a] = b;
    }
}

pub(crate) fn tidy(drawing: &mut Drawing, options: &Options) {
    let straighten = options.straighten.to_radians();
    level_and_plumb(drawing, straighten, options.smoothness);
    one_line(drawing, options);
    // The far side of each part that mirrors itself is kept the near side's image, exactly,
    // after each step that moves things.
    let mirrors = drawing.mirrors.clone();
    let mirrored = |drawing: &mut Drawing| {
        if !mirrors.is_empty() {
            let to = crate::symmetry::mirror_exactly(drawing, &mirrors);
            move_nodes(drawing, &to);
        }
    };
    mirrored(drawing);
    equal_radii(drawing, options.smoothness);
    tangent_arcs(drawing, options.smoothness);
    mirrored(drawing);
}

/// Move the nodes, a pen curve's handles going with the end they belong to.
fn move_nodes(drawing: &mut Drawing, to: &[DVec2]) {
    for seg in &mut drawing.segs {
        if let Seg::Bezier { a, b, c1, c2 } = seg {
            *c1 += to[*a] - drawing.nodes[*a];
            *c2 += to[*b] - drawing.nodes[*b];
        }
    }
    drawing.nodes.copy_from_slice(to);
}

/// Lines within `within` of level (or within the tolerance of it end to end) are made
/// level, at the height the stroke was (the mean
/// of its points, not of its ends, which thinning pulls into a corner); likewise plumb.
/// Lines that share an end share the height, so a rectangle's corners are where its sides
/// cross.
fn level_and_plumb(drawing: &mut Drawing, within: f64, tol: f64) {
    if within <= 0.0 {
        return;
    }
    let n = drawing.nodes.len();
    // (Per axis: 0 the nodes that share an x, a plumb line's; 1 those that share a y.)
    for axis in 0..2 {
        let along = if axis == 0 { DVec2::Y } else { DVec2::X };
        let mut classes = Classes::new(n);
        let mut lines = Vec::new();
        for seg in &drawing.segs {
            if let Seg::Line {
                a,
                b,
                middle,
                weight,
            } = *seg
            {
                let d = drawing.nodes[b] - drawing.nodes[a];
                // (Or, a short line, with its ends no further off level than a stroke's
                // middle is known to: its angle is a pixel's doing.)
                let off = d.perp_dot(along).abs();
                let nearly = off <= 1.5 * tol && d.length() >= 4.0 * off;
                if d.length() > 1e-9 && (between_lines(d, along) <= within || nearly) {
                    classes.join(a, b);
                    lines.push((a, middle[axis], weight));
                }
            }
        }
        let mut sums = vec![(0.0, 0.0); n];
        for (a, value, weight) in lines {
            let class = classes.of(a);
            sums[class].0 += value * weight;
            sums[class].1 += weight;
        }
        let mut to = drawing.nodes.clone();
        for (i, p) in to.iter_mut().enumerate() {
            let (sum, weight) = sums[classes.of(i)];
            if weight > 0.0 {
                p[axis] = sum / weight;
            }
        }
        move_nodes(drawing, &to);
    }
}

/// Two lines end to end at a node nothing else meets, in one line (within the straighten
/// angle, or a degree where that is off, and the node within the tolerance of the line
/// through their far ends), become one line.
fn one_line(drawing: &mut Drawing, options: &Options) {
    let within = options.straighten.max(1.0).to_radians();
    loop {
        let mut at: Vec<Vec<usize>> = vec![Vec::new(); drawing.nodes.len()];
        for (k, seg) in drawing.segs.iter().enumerate() {
            match *seg {
                Seg::Line { a, b, .. } | Seg::Arc { a, b, .. } | Seg::Bezier { a, b, .. } => {
                    at[a].push(k);
                    at[b].push(k);
                }
                Seg::Circle { .. } => {}
            }
        }
        let joined = at.iter().enumerate().find_map(|(node, segs)| {
            let &[i, j] = segs.as_slice() else {
                return None;
            };
            let (
                Seg::Line {
                    a: a1,
                    b: b1,
                    middle: m1,
                    weight: w1,
                },
                Seg::Line {
                    a: a2,
                    b: b2,
                    middle: m2,
                    weight: w2,
                },
            ) = (&drawing.segs[i], &drawing.segs[j])
            else {
                return None;
            };
            let far1 = if *a1 == node { *b1 } else { *a1 };
            let far2 = if *a2 == node { *b2 } else { *a2 };
            if i == j || far1 == far2 || far1 == node || far2 == node {
                return None;
            }
            let (p, q, here) = (
                drawing.nodes[far1],
                drawing.nodes[far2],
                drawing.nodes[node],
            );
            let chord = q - p;
            let straight = (here - p).angle_to(q - here).abs() <= within
                && (chord.perp_dot(here - p) / chord.length().max(1e-9)).abs()
                    <= options.smoothness;
            straight.then(|| {
                let line = Seg::Line {
                    a: far1,
                    b: far2,
                    middle: (*m1 * *w1 + *m2 * *w2) / (*w1 + *w2),
                    weight: *w1 + *w2,
                };
                (i, j, line)
            })
        });
        let Some((i, j, line)) = joined else {
            return;
        };
        drawing.segs[i] = line;
        drawing.segs.remove(j);
    }
}

/// An arc's sagitta for `radius`, on the side and of the kind (less or more than half a
/// turn) it is, if the chord is short enough for that radius.
fn sagitta_for(radius: f64, half: f64, was: f64) -> Option<f64> {
    if radius < half {
        return None;
    }
    let rise = (radius * radius - half * half).sqrt();
    let more_than_half = was.abs() > half;
    Some(
        was.signum()
            * if more_than_half {
                radius + rise
            } else {
                radius - rise
            },
    )
}

/// A corner of two lines rounded by an arc: the arc's segment, the nodes it meets the lines
/// at, where the lines would cross, and the way along each line from there.
struct Rounded {
    arc: usize,
    nodes: [usize; 2],
    corner: DVec2,
    along: [DVec2; 2],
}

/// The arcs that round the corner of two lines: each end at a node only it and a line meet,
/// the two lines not in a line.
fn rounded_corners(drawing: &Drawing) -> Vec<Rounded> {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); drawing.nodes.len()];
    for (k, seg) in drawing.segs.iter().enumerate() {
        if let Seg::Line { a, b, .. } | Seg::Arc { a, b, .. } | Seg::Bezier { a, b, .. } = *seg {
            at[a].push(k);
            at[b].push(k);
        }
    }
    let mut out = Vec::new();
    for (arc, seg) in drawing.segs.iter().enumerate() {
        let Seg::Arc { a, b, .. } = *seg else {
            continue;
        };
        // The line that meets the arc at `node`, as that point and the line's far end.
        let line_at = |node: usize| -> Option<(DVec2, DVec2)> {
            let &[i, j] = at[node].as_slice() else {
                return None;
            };
            let other = if i == arc { j } else { i };
            let Seg::Line { a: la, b: lb, .. } = drawing.segs[other] else {
                return None;
            };
            let far = if la == node { lb } else { la };
            (far != node).then(|| (drawing.nodes[node], drawing.nodes[far]))
        };
        let (Some((p1, far1)), Some((p2, far2))) = (line_at(a), line_at(b)) else {
            continue;
        };
        let (d1, d2) = (
            (far1 - p1).normalize_or_zero(),
            (far2 - p2).normalize_or_zero(),
        );
        let cross = d1.perp_dot(d2);
        if a == b || cross.abs() < 0.05 {
            continue;
        }
        let corner = p1 + d1 * ((p2 - p1).perp_dot(d2) / cross);
        // (The corner is behind each join, seen from its line.)
        if (p1 - corner).dot(d1) <= 0.0 || (p2 - corner).dot(d2) <= 0.0 {
            continue;
        }
        out.push(Rounded {
            arc,
            nodes: [a, b],
            corner,
            along: [d1, d2],
        });
    }
    out
}

/// Radii within the tolerance (or a tenth, if that is more) of the next one become their
/// mean. An arc that rounds a corner then touches its two lines exactly, at that radius:
/// its joins move along the lines to where it does.
fn equal_radii(drawing: &mut Drawing, tol: f64) {
    let rounded = rounded_corners(drawing);
    let mut radii: Vec<(f64, usize)> = Vec::new();
    for (k, seg) in drawing.segs.iter().enumerate() {
        match *seg {
            Seg::Circle { radius, .. } => radii.push((radius, k)),
            Seg::Arc { a, b, sagitta } => {
                if let Some((_, radius)) = arc_circle(drawing.nodes[a], drawing.nodes[b], sagitta) {
                    radii.push((radius, k));
                }
            }
            _ => {}
        }
    }
    radii.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut from = 0;
    while from < radii.len() {
        // (Each within reach of the one before it.)
        let mut to = from + 1;
        while to < radii.len() && radii[to].0 - radii[to - 1].0 <= tol.max(0.1 * radii[to].0) {
            to += 1;
        }
        let mean = radii[from..to].iter().map(|r| r.0).sum::<f64>() / (to - from) as f64;
        for &(_, k) in &radii[from..to] {
            if let Some(r) = rounded.iter().find(|r| r.arc == k) {
                round_corner(drawing, r, mean, tol);
            } else if to - from > 1 {
                match &mut drawing.segs[k] {
                    Seg::Circle { radius, .. } => *radius = mean,
                    Seg::Arc { a, b, sagitta } => {
                        let half = drawing.nodes[*a].distance(drawing.nodes[*b]) / 2.0;
                        if let Some(s) = sagitta_for(mean, half, *sagitta) {
                            *sagitta = s;
                        }
                    }
                    _ => {}
                }
            }
        }
        from = to;
    }
}

/// Make the arc of a rounded corner touch its two lines at `radius`, if its joins then
/// move no further than they plausibly were off (the tolerance, and the same again for
/// each tenth the radius changed).
fn round_corner(drawing: &mut Drawing, r: &Rounded, radius: f64, tol: f64) {
    let Seg::Arc { a, b, sagitta } = drawing.segs[r.arc] else {
        return;
    };
    let half_angle = r.along[0].angle_to(r.along[1]).abs() / 2.0;
    if half_angle < 0.05 {
        return;
    }
    let reach = radius / half_angle.tan();
    let to = [r.corner + r.along[0] * reach, r.corner + r.along[1] * reach];
    let slack = 3.0 * tol + 0.5 * radius;
    if to[0].distance(drawing.nodes[r.nodes[0]]) > slack
        || to[1].distance(drawing.nodes[r.nodes[1]]) > slack
    {
        return;
    }
    let mut nodes = drawing.nodes.clone();
    nodes[r.nodes[0]] = to[0];
    nodes[r.nodes[1]] = to[1];
    move_nodes(drawing, &nodes);
    // (Less than half a turn, bulging towards the corner: on the side it was.)
    let rise = radius * (1.0 - half_angle.sin());
    drawing.segs[r.arc] = Seg::Arc {
        a,
        b,
        sagitta: sagitta.signum() * rise,
    };
}

/// An arc that leaves a line nearly along it, at a node only those two meet, is made to
/// leave along it, if that moves its middle no more than the tolerance.
fn tangent_arcs(drawing: &mut Drawing, tol: f64) {
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); drawing.nodes.len()];
    for (k, seg) in drawing.segs.iter().enumerate() {
        if let Seg::Line { a, b, .. } | Seg::Arc { a, b, .. } | Seg::Bezier { a, b, .. } = *seg {
            at[a].push(k);
            at[b].push(k);
        }
    }
    let mut done = vec![false; drawing.segs.len()];
    // (A rounded corner's arc touches both its lines already.)
    for r in rounded_corners(drawing) {
        done[r.arc] = true;
    }
    for (node, segs) in at.iter().enumerate() {
        let &[i, j] = segs.as_slice() else { continue };
        let (line, arc) = match (&drawing.segs[i], &drawing.segs[j]) {
            (Seg::Line { .. }, Seg::Arc { .. }) => (i, j),
            (Seg::Arc { .. }, Seg::Line { .. }) => (j, i),
            _ => continue,
        };
        if done[arc] {
            continue;
        }
        let (Seg::Line { a: la, b: lb, .. }, Seg::Arc { a, b, sagitta }) =
            (&drawing.segs[line], &drawing.segs[arc])
        else {
            continue;
        };
        let (a, b, was) = (*a, *b, *sagitta);
        let far = if *la == node { *lb } else { *la };
        // The way the line arrives at the node, which the arc is to leave along; the arc
        // taken as leaving the node (turned round if the node is its end).
        let leaving = (drawing.nodes[node] - drawing.nodes[far]).normalize_or_zero();
        let (from, to, flip) = if a == node { (a, b, 1.0) } else { (b, a, -1.0) };
        let chord = drawing.nodes[to] - drawing.nodes[from];
        let half = chord.length() / 2.0;
        if half < 1e-9 || leaving == DVec2::ZERO {
            continue;
        }
        let turn = chord.angle_to(leaving);
        // (Past a quarter turn off the chord it would be most of a circle: not this.)
        if turn.abs() >= std::f64::consts::FRAC_PI_2 * 1.9 {
            continue;
        }
        let wanted = flip * half * (turn / 2.0).tan();
        if (wanted - was).abs() <= tol && wanted.abs() > 1e-9 {
            drawing.segs[arc] = Seg::Arc {
                a,
                b,
                sagitta: wanted,
            };
            done[arc] = true;
        }
    }
}
