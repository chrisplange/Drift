//! Sweeps: a trim profile run along a chain of curves, drawn as it looks from the front
//! (#1013). Each edge of the profile that is seen ([`profile_lines`]) becomes an offset of the
//! chain ([`crate::offsets::pieces`]); a mitre crosses the trim at each corner, and a cap
//! closes each open end.
//!
//! **Corners.** Where the offsets of two neighbours meet, they meet. Where a corner opens and
//! they don't (a pen curve ends there, or an arc bends against the turn), a live offset cuts
//! straight across, but a moulding runs straight on to its mitre: each side is carried along
//! its tangent to where the two meet. Either way every line of the profile turns at one point
//! of the mitre, which is straight between lines and where the sides were carried on, and
//! otherwise the curve that is as far from one side as from the other (a parabola for a
//! straight run into an arc).

use std::collections::BTreeSet;
use std::f64::consts::FRAC_PI_4;

use drift_core::{DVec2, Document, EntityId, Shape, Side, tolerance};

use crate::intersect::line_line;
use crate::offset::OffsetError;
use crate::offsets::{OFFSET_FIT, OffsetPiece, crosses_itself, piece_end, pieces_cut};

mod profile;
pub mod regen;
#[cfg(test)]
#[allow(
    clippy::unreachable,
    reason = "a test fails loudly on a shape it didn't expect"
)]
mod tests;
pub use profile::{block_lines, profile_lines};
use profile::{heading, nearest};
pub use regen::{can_be_made, check, path, path_closes, regenerate, regenerate_some};

/// A turn (radians) up to this is a smooth join: no edge of the profile is drawn there, and
/// the trim has no mitre. About half a degree, so a join a little off from an import is
/// smooth.
const SMOOTH: f64 = 0.01;

/// How closely a curved mitre follows the true one, relative to the trim's width.
const MITRE_FIT: f64 = 1e-6;

/// The most halvings of a curved mitre while fitting it.
const MITRE_DEPTH: u32 = 6;

/// The most steps to a point of a curved mitre (it takes three or four).
const MITRE_STEPS: usize = 20;

/// How a profile runs along its path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The side of the path the profile's x goes to (as an offset's: a whole circle's or
    /// ellipse's `Left` is outward).
    pub side: Side,
    /// How far from the path the profile's own zero is (mm).
    pub reveal: f64,
    /// The profile turned round across its width, on the same strip.
    pub flip: bool,
    /// A line across the trim where an open path starts, and where it ends.
    pub caps: [bool; 2],
    pub mitres: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            side: Side::Left,
            reveal: 0.0,
            flip: false,
            caps: [true, true],
            mitres: true,
        }
    }
}

/// What a piece of a sweep is, which stays its name as the path changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// The `n`-th curve of profile line `line` (from the profile's left, whichever way it is
    /// flipped) along the chain's curve `source`.
    Along { line: u16, source: usize, n: u16 },
    /// Profile line `line` carried straight on past the end of curve `source` to the mitre
    /// (`last`), or from the mitre to its start.
    CarriedOn {
        line: u16,
        source: usize,
        last: bool,
    },
    /// The `n`-th curve of the mitre between curve `after` and the next.
    Mitre { after: usize, n: u16 },
    /// Across an open path's start, or (`last`) its end.
    Cap { last: bool },
}

/// One curve of a sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepPiece {
    pub part: Part,
    /// Lines run in travel order; mitres and caps from the profile's side nearer the start of
    /// its offsets (the most to the right) to the other.
    pub shape: Shape,
    /// Whether travel runs the way the shape is stored (as [`OffsetPiece::forward`]).
    pub forward: bool,
}

/// Why a sweep can't be made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SweepError {
    /// The profile shows fewer than two lines: it has no width.
    NoWidth,
    /// The path has no curves, or one that isn't there.
    NoPath,
    /// One of the profile's lines, `distance` from the path (mm), can't follow it.
    Line { distance: f64, why: OffsetError },
}

impl std::fmt::Display for SweepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SweepError::NoWidth => f.write_str("the profile has no width"),
            SweepError::NoPath => f.write_str("there is no path to follow"),
            SweepError::Line { why, .. } => match why {
                OffsetError::TooTight => {
                    f.write_str("the trim is wider than the path's tightest bend on that side")
                }
                OffsetError::LargerThanRadius => {
                    f.write_str("the trim is wider than an arc's radius on that side")
                }
                OffsetError::TooLarge => f.write_str("the trim is too wide for the path"),
                OffsetError::Degenerate => f.write_str("a curve of the path is too short"),
                OffsetError::NotACurve => f.write_str("the path isn't all curves"),
            },
        }
    }
}

/// The path a sweep follows.
struct Path<'a> {
    doc: &'a Document,
    chain: &'a [(EntityId, bool)],
    /// The chain's curves, each with whether travel runs as it is stored.
    sides: Vec<(Shape, bool)>,
    closed: bool,
    /// Whether it turns after each curve (not after an open path's last).
    bends: Vec<bool>,
}

/// One profile line along the whole chain.
struct Run {
    line: u16,
    /// Its signed distance from the chain (positive = left of travel).
    d: f64,
    pieces: Vec<SweepPiece>,
    /// Where it turns at each corner (by the curve before it), and whether a side was carried
    /// on to get there.
    corners: Vec<Option<(DVec2, bool)>>,
}

/// A profile whose seen edges are at `lines` ([`profile_lines`]) along `chain`
/// ([`crate::offsets::chain_through`]): the lines in order, each in travel order, then the
/// mitres, then the caps.
pub fn sweep(
    doc: &Document,
    chain: &[(EntityId, bool)],
    closed: bool,
    lines: &[f64],
    settings: &Settings,
) -> Result<Vec<SweepPiece>, SweepError> {
    let (lo, hi) = lines
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(*x), hi.max(*x))
        });
    let width = hi - lo;
    if !(width.is_finite() && width > tolerance::NEAR && settings.reveal.is_finite()) {
        return Err(SweepError::NoWidth);
    }
    let path: Vec<(Shape, bool)> = chain
        .iter()
        .map(|&(id, forward)| Some((doc.shape(id)?, forward)))
        .collect::<Option<_>>()
        .filter(|p: &Vec<_>| !p.is_empty())
        .ok_or(SweepError::NoPath)?;
    // How far the path turns after each curve (none after an open path's last).
    let n = path.len();
    let bends: Vec<bool> = (0..n)
        .map(|k| {
            let next = if k + 1 < n { k + 1 } else { 0 };
            if n == 1 || (next == 0 && !closed) {
                return false;
            }
            let a = heading(&path[k].0, path[k].1, true);
            let b = heading(&path[next].0, path[next].1, false);
            a.perp_dot(b).atan2(a.dot(b)).abs() > SMOOTH
        })
        .collect();
    let path = Path {
        doc,
        chain,
        sides: path,
        closed,
        bends,
    };
    let make = |line: u16, d: f64, cut: &BTreeSet<usize>| {
        run(&path, line, d, cut).map_err(|why| SweepError::Line { distance: d, why })
    };
    let mut runs = Vec::with_capacity(lines.len());
    for (line, x) in lines.iter().enumerate() {
        let x = if settings.flip { lo + hi - x } else { *x };
        let d = settings.side.sign() * (settings.reveal + x);
        runs.push(make(line as u16, d, &BTreeSet::new())?);
    }
    // Whether a corner's sides are carried on is settled line by line, by how far out each is.
    // One moulding turns one way: where any line to one side of the path is, all are.
    for left in [false, true] {
        let here = |r: &Run| r.d.abs() > tolerance::TINY_MM && (r.d > 0.0) == left;
        let met = |k: usize, carried: bool| {
            let mut corners = runs.iter().filter(|r| here(r)).filter_map(|r| r.corners[k]);
            corners.any(|(_, c)| c == carried)
        };
        let mixed: BTreeSet<usize> = (0..n).filter(|k| met(*k, true) && met(*k, false)).collect();
        if !mixed.is_empty() {
            for r in runs.iter_mut().filter(|r| here(r)) {
                *r = make(r.line, r.d, &mixed)?;
            }
        }
    }
    let Path {
        sides: path, bends, ..
    } = path;
    let mut out: Vec<SweepPiece> = runs.iter().flat_map(|r| r.pieces.clone()).collect();
    runs.sort_by(|a, b| a.d.total_cmp(&b.d));
    if settings.mitres {
        for (k, _) in bends.iter().enumerate().filter(|(_, bends)| **bends) {
            let sides = [path[k], path[(k + 1) % n]];
            let corner = piece_end(&travel(&sides[0]), sides[0].1, true);
            let curves = mitre(&runs, k, corner, &sides, width);
            out.extend(curves.into_iter().enumerate().map(|(n, shape)| SweepPiece {
                part: Part::Mitre {
                    after: k,
                    n: n as u16,
                },
                shape,
                forward: true,
            }));
        }
    }
    if !closed && let (Some(right), Some(left)) = (runs.first(), runs.last()) {
        for last in [false, true] {
            let end = |r: &Run| {
                let p = if last {
                    r.pieces.last()
                } else {
                    r.pieces.first()
                };
                p.map(|p| piece_end(&p.shape, p.forward, last))
            };
            if settings.caps[usize::from(last)]
                && let (Some(a), Some(b)) = (end(right), end(left))
            {
                out.push(SweepPiece {
                    part: Part::Cap { last },
                    shape: Shape::Line { a, b },
                    forward: true,
                });
            }
        }
    }
    Ok(out)
}

/// A curve of the path with a line's ends in travel order, as pieces have them.
fn travel((shape, forward): &(Shape, bool)) -> Shape {
    match *shape {
        Shape::Line { a, b } if !forward => Shape::Line { a: b, b: a },
        s => s,
    }
}

/// A curve of the path as the pieces of an offset come: arcs and circles as stored, the rest in
/// travel order, an ellipse as pen curves.
fn own_pieces(side: &(Shape, bool)) -> Vec<(Shape, bool)> {
    let curves = match side.0 {
        Shape::Bezier { p } => vec![p],
        s @ Shape::Ellipse { .. } => s.cubics(FRAC_PI_4),
        _ => return vec![(travel(side), side.1)],
    };
    let mut curves: Vec<[DVec2; 4]> = curves;
    if !side.1 {
        curves.reverse();
        for [a, c1, c2, b] in &mut curves {
            std::mem::swap(a, b);
            std::mem::swap(c1, c2);
        }
    }
    curves
        .into_iter()
        .map(|p| (Shape::Bezier { p }, true))
        .collect()
}

/// One profile line at signed distance `d` along the chain, its opened corners carried on to
/// the mitre (those after the curves `cut` though its pieces would meet).
fn run(path: &Path, line: u16, d: f64, cut: &BTreeSet<usize>) -> Result<Run, OffsetError> {
    let Path {
        doc,
        chain,
        sides,
        closed,
        bends,
    } = path;
    let closed = *closed;
    // (On the path itself, its own curves: nothing to fit, or to go wrong.)
    let mut made = if d.abs() <= tolerance::TINY_MM {
        sides
            .iter()
            .enumerate()
            .flat_map(|(source, side)| {
                own_pieces(side)
                    .into_iter()
                    .map(move |(shape, forward)| OffsetPiece {
                        shape,
                        source,
                        forward,
                        bridge: false,
                    })
            })
            .collect()
    } else {
        pieces_cut(doc, chain, closed, d, cut)?
    };
    let mut out: Vec<SweepPiece> = Vec::with_capacity(made.len());
    let mut corners: Vec<Option<(DVec2, bool)>> = vec![None; chain.len()];
    let mut n = 0;
    for k in 0..made.len() {
        let OffsetPiece {
            shape,
            source,
            forward,
            bridge,
        } = made[k];
        if !bridge {
            n = if k > 0 && made[k - 1].source == source && !made[k - 1].bridge {
                n + 1
            } else {
                0
            };
            out.push(SweepPiece {
                part: Part::Along { line, source, n },
                shape,
                forward,
            });
            continue;
        }
        // The straight cut across an opened corner.
        let Shape::Line { a, b } = shape else {
            continue;
        };
        let j = (k + 1) % made.len();
        let mut carry = |source, last, a, b| {
            out.push(SweepPiece {
                part: Part::CarriedOn { line, source, last },
                shape: Shape::Line { a, b },
                forward: true,
            });
        };
        if !bends[source] {
            // Ends a hair apart where the path runs smoothly on.
            carry(source, true, a, b);
            continue;
        }
        let into = heading(&made[k - 1].shape, piece_runs(&made[k - 1]), true);
        let away = heading(&made[j].shape, piece_runs(&made[j]), false);
        let meet = line_line(a, into, b, away)
            // (Behind either end, the corner closed and the two never met.)
            .filter(|m| m.t[0] > 0.0 && m.t[1] < 0.0)
            .ok_or(OffsetError::TooLarge)?
            .at;
        corners[source] = Some((meet, true));
        // A line only gets longer; a curve gets a line on its end.
        let next = made[j].source;
        if !matches!(made[k - 1].shape, Shape::Line { .. }) {
            carry(source, true, a, meet);
        } else if let Some(SweepPiece {
            shape: Shape::Line { b, .. },
            ..
        }) = out.last_mut()
        {
            *b = meet;
        }
        if !matches!(made[j].shape, Shape::Line { .. }) {
            out.push(SweepPiece {
                part: Part::CarriedOn {
                    line,
                    source: next,
                    last: false,
                },
                shape: Shape::Line { a: meet, b },
                forward: true,
            });
        } else {
            // (Round a closed path's last corner the next piece is the first, already out.)
            let first = if j == 0 { out.first_mut() } else { None };
            let shape = match first {
                Some(p) => &mut p.shape,
                None => &mut made[j].shape,
            };
            if let Shape::Line { a, .. } = shape {
                *a = meet;
            }
        }
    }
    // The corners the offsets met at.
    for k in 0..made.len() {
        let p = &made[k];
        let j = (k + 1) % made.len();
        if !p.bridge && !made[j].bridge && made[j].source != p.source && (j > 0 || closed) {
            let at = piece_end(&p.shape, p.forward, true);
            corners[p.source].get_or_insert((at, false));
        }
    }
    // (The offsets were looked at with their corners cut, short of where they now reach.)
    if made.iter().any(|p| p.bridge) {
        let run: Vec<(Shape, bool)> = out.iter().map(|p| (p.shape, p.forward)).collect();
        let own: Vec<(Shape, bool)> = sides.iter().map(|s| (travel(s), s.1)).collect();
        if crosses_itself(&run, closed) && !crosses_itself(&own, closed) {
            return Err(OffsetError::TooLarge);
        }
    }
    Ok(Run {
        line,
        d,
        pieces: out,
        corners,
    })
}

/// Which way to read a piece's heading: a line of an offset is in travel order already.
fn piece_runs(p: &OffsetPiece) -> bool {
    p.forward || matches!(p.shape, Shape::Line { .. })
}

/// The mitre after curve `k` of the path, from the rightmost line of the profile to the
/// leftmost.
fn mitre(
    runs: &[Run],
    k: usize,
    corner: DVec2,
    sides: &[(Shape, bool); 2],
    width: f64,
) -> Vec<Shape> {
    // (By distance; the path's own corner is at none.)
    let met: Vec<(f64, DVec2, bool)> = runs
        .iter()
        .filter_map(|r| r.corners[k].map(|(at, carried)| (r.d, at, carried)))
        .collect();
    let (Some(first), Some(last)) = (met.first().copied(), met.last().copied()) else {
        return Vec::new();
    };
    if sides.iter().all(|s| matches!(s.0, Shape::Line { .. })) {
        return vec![Shape::Line {
            a: first.1,
            b: last.1,
        }];
    }
    // Offsets of pen curves and ellipses are fitted, so what they meet at is only as good as
    // that: the mitre goes through each such point, and is as good between them.
    let size = |s: &Shape| s.bounds().size().max_element();
    let fitted = sides
        .iter()
        .filter(|s| matches!(s.0, Shape::Bezier { .. } | Shape::Ellipse { .. }))
        .map(|s| OFFSET_FIT * size(&s.0).max(first.0.abs()).max(last.0.abs()))
        .reduce(f64::max);
    let fit = Bisector {
        sides,
        tol: (width * MITRE_FIT)
            .max(tolerance::same(corner.abs().max_element()))
            .max(fitted.unwrap_or(0.0)),
    };
    // A corner that opens to one side of the path closes to the other, so the mitre can be of
    // two kinds, which change at the corner.
    let (mut right, mut left): (Vec<_>, Vec<_>) = (
        met.iter().filter(|m| m.0 < 0.0).copied().collect(),
        Vec::new(),
    );
    left.extend(met.iter().filter(|m| m.0 > 0.0).copied());
    if !right.is_empty() && last.0 >= 0.0 {
        right.push((0.0, corner, false));
    }
    if !left.is_empty() && first.0 <= 0.0 {
        left.insert(0, (0.0, corner, false));
    }
    let mut out = Vec::new();
    for side in [right, left] {
        let (Some(a), Some(z)) = (side.first(), side.last()) else {
            continue;
        };
        if side.iter().any(|m| m.2) {
            out.push(Shape::Line { a: a.1, b: z.1 });
        } else if fitted.is_some() {
            for w in side.windows(2) {
                fit.fit((w[0].0, w[0].1), (w[1].0, w[1].1), 0, &mut out);
            }
        } else if side.len() > 1 {
            fit.fit((a.0, a.1), (z.0, z.1), 0, &mut out);
        }
    }
    out
}

/// The points as far to one side of one curve as of another: where the offsets of two
/// neighbours meet, at every distance.
struct Bisector<'a> {
    sides: &'a [(Shape, bool); 2],
    tol: f64,
}

impl Bisector<'_> {
    /// How far `p` is to the left of each curve (lines and arcs run on past their ends), and
    /// the way that grows.
    fn distances(&self, p: DVec2) -> [(f64, DVec2); 2] {
        self.sides.map(|(shape, forward)| {
            let sign = if forward { 1.0 } else { -1.0 };
            let (at, along) = match shape {
                Shape::Line { a, b } => (a, b - a),
                Shape::Arc { center, radius, .. } => {
                    let out = (p - center).normalize_or_zero();
                    (center + out * radius, out.perp())
                }
                s => nearest(&s, p),
            };
            let left = along.perp().normalize_or_zero() * sign;
            ((p - at).dot(left), left)
        })
    }

    /// How far `p` is from being as far from both.
    fn off(&self, p: DVec2) -> f64 {
        let [(s0, n0), (s1, n1)] = self.distances(p);
        (s0 - s1).abs() / (n0 - n1).length().max(tolerance::NONE)
    }

    /// The way the mitre goes at `p` as the distance grows, at that rate.
    fn velocity(&self, p: DVec2) -> DVec2 {
        let [(_, n0), (_, n1)] = self.distances(p);
        (n0 + n1) / (1.0 + n0.dot(n1)).max(tolerance::NONE)
    }

    /// The point `d` from both, near `p`.
    fn point(&self, d: f64, mut p: DVec2) -> Option<DVec2> {
        for _ in 0..MITRE_STEPS {
            let [(s0, n0), (s1, n1)] = self.distances(p);
            let (e0, e1) = (d - s0, d - s1);
            if e0.abs().max(e1.abs()) <= self.tol * 1e-3 {
                return Some(p);
            }
            let cross = n0.perp_dot(n1);
            if cross.abs() <= tolerance::SAME {
                return None;
            }
            p += (n0.perp() * e1 - n1.perp() * e0) / cross;
        }
        None
    }

    /// The mitre between two of its points (each with its distance), as few curves as follow
    /// it.
    fn fit(&self, from: (f64, DVec2), to: (f64, DVec2), depth: u32, out: &mut Vec<Shape>) {
        const SAMPLES: [f64; 3] = [0.25, 0.5, 0.75];
        let ((d0, a), (d1, b)) = (from, to);
        let follows = |s: &Shape| SAMPLES.iter().all(|t| self.off(s.point_at(*t)) <= self.tol);
        let line = Shape::Line { a, b };
        if follows(&line) {
            out.push(line);
            return;
        }
        let (v0, v1) = (self.velocity(a), self.velocity(b));
        // The parabola with these ends and tangents, which a line and an arc's mitre is.
        // Where the tangents don't meet between the ends, by how fast it goes at each.
        let (c1, c2) = match line_line(a, v0, b, v1).filter(|m| m.t[0] > 0.0 && m.t[1] < 0.0) {
            Some(m) => (a + (m.at - a) * (2.0 / 3.0), b + (m.at - b) * (2.0 / 3.0)),
            None => (a + v0 * ((d1 - d0) / 3.0), b - v1 * ((d1 - d0) / 3.0)),
        };
        let curve = Shape::Bezier { p: [a, c1, c2, b] };
        let mid = 0.5 * (d0 + d1);
        if !follows(&curve)
            && depth < MITRE_DEPTH
            && let Some(p) = self.point(mid, curve.point_at(0.5))
        {
            self.fit(from, (mid, p), depth + 1, out);
            self.fit((mid, p), to, depth + 1, out);
        } else {
            out.push(curve);
        }
    }
}
