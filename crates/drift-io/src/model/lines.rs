//! The linework of one view: pieces of edges, gathered by the line or the ellipse they lie on, so
//! that what a drawing shows once (the near rim of a hole over its far one, an edge a mesh has in
//! parts) comes out once and whole, the strongest kind on top.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};

use drift_core::{CurveOrigin, DVec2, Shape};

use super::arcs::Circle;

pub use drift_core::ModelInk as Ink;

const INKS: [Ink; 3] = [Ink::Cut, Ink::Visible, Ink::Hidden];

/// An ellipse on the view, its first axis the longer and pointing right (or up).
#[derive(Clone, Copy, Debug)]
pub(super) struct Ellipse {
    center: DVec2,
    major: DVec2,
    minor: f64,
}

impl Ellipse {
    /// How `circle` looks from `flat`'s side; `None` seen edge-on, where it is a line.
    pub fn of(circle: &Circle, flat: impl Fn(drift_core::DVec3) -> DVec2) -> Option<Ellipse> {
        let center = flat(circle.center);
        let u = flat(circle.center + circle.u) - center;
        let v = flat(circle.center + circle.v) - center;
        let t = 0.5 * (2.0 * u.dot(v)).atan2(u.length_squared() - v.length_squared());
        let (sin, cos) = t.sin_cos();
        let (mut major, mut minor) = (u * cos + v * sin, v * cos - u * sin);
        if major.length() < minor.length() {
            std::mem::swap(&mut major, &mut minor);
        }
        let (r, s) = (major.length(), minor.length());
        if s < r * 1e-3 {
            return None;
        }
        if r - s < r * 1e-5 {
            // Seen square on: a circle.
            return Some(Ellipse {
                center,
                major: DVec2::new(r, 0.0),
                minor: r,
            });
        }
        if major.x < -r * 1e-6 || (major.x.abs() <= r * 1e-6 && major.y < 0.0) {
            major = -major;
        }
        Some(Ellipse {
            center,
            major,
            minor: s,
        })
    }

    fn round(center: DVec2, radius: f64) -> Self {
        Ellipse {
            center,
            major: DVec2::new(radius, 0.0),
            minor: radius,
        }
    }

    /// Where it is at an [`Self::angle`].
    fn at(&self, angle: f64) -> DVec2 {
        let across = self.major.normalize().perp() * self.minor;
        self.center + self.major * angle.cos() + across * angle.sin()
    }

    fn angle(&self, p: DVec2) -> f64 {
        let d = p - self.center;
        let r = self.major.length();
        let m = self.major / r;
        (d.dot(m.perp()) / self.minor).atan2(d.dot(m) / r)
    }

    fn same(&self, o: &Ellipse, tol: f64) -> bool {
        self.center.distance(o.center) <= tol
            && self.major.distance(o.major) <= tol
            && (self.minor - o.minor).abs() <= tol
    }

    fn shape(&self, from: f64, to: f64) -> Shape {
        let whole = to - from >= TAU - 1e-9;
        if self.minor == self.major.x {
            if whole {
                Shape::Circle {
                    center: self.center,
                    radius: self.minor,
                }
            } else {
                Shape::Arc {
                    center: self.center,
                    radius: self.minor,
                    start: from.rem_euclid(TAU),
                    sweep: to - from,
                }
            }
        } else {
            Shape::Ellipse {
                center: self.center,
                major: self.major,
                minor: self.minor,
                start: if whole { 0.0 } else { from.rem_euclid(TAU) },
                sweep: if whole { TAU } else { to - from },
            }
        }
    }
}

type Spans = Vec<(f64, f64)>;

struct OnLine {
    origin: DVec2,
    dir: DVec2,
    spans: [Spans; 3],
    /// Which side the faces of what is drawn along a stretch of it are on, and the parts there
    /// are edges of there.
    beside: Vec<(f64, f64, Ink, u8)>,
    parts: Vec<(f64, f64, u32)>,
}

struct OnEllipse {
    ellipse: Ellipse,
    spans: [Spans; 3],
    /// The widest angle one of the straight edges it was made from spans.
    step: f64,
    /// The parts it goes round in.
    parts: BTreeSet<u32>,
    /// Which side of what is drawn of it in each ink is solid.
    beside: [u8; 3],
}

/// The way from `a` to `b`, or back: to the right, or up.
fn along(a: DVec2, b: DVec2, length: f64) -> DVec2 {
    let dir = (b - a) / length;
    if dir.x < 0.0 || (dir.x == 0.0 && dir.y < 0.0) {
        -dir
    } else {
        dir
    }
}

impl OnLine {
    fn span(&self, a: DVec2, b: DVec2) -> (f64, f64) {
        let (s, t) = (self.dir.dot(a - self.origin), self.dir.dot(b - self.origin));
        (s.min(t), s.max(t))
    }

    /// What the edges along a stretch of it are of.
    fn made_of(&self, s: f64, t: f64, ink: Ink, tol: f64) -> CurveOrigin {
        let there = |from: f64, to: f64| to.min(t) - from.max(s) > tol;
        let beside = self.beside.iter();
        let beside = beside.filter(|(from, to, i, _)| *i == ink && there(*from, *to));
        let parts = self.parts.iter().filter(|(from, to, _)| there(*from, *to));
        let parts: BTreeSet<u32> = parts.map(|(.., part)| *part).collect();
        CurveOrigin {
            beside: beside.fold(0, |all, (.., b)| all | b),
            parts: parts.into_iter().collect(),
        }
    }
}

impl OnEllipse {
    /// Whether `p` is where the straight edges of it are: on it, or inside by no more than they
    /// are.
    fn has(&self, p: DVec2) -> bool {
        let e = &self.ellipse;
        let d = p - e.center;
        let r = e.major.length();
        if d.x.abs().max(d.y.abs()) > r * 1.001 {
            return false;
        }
        let m = e.major / r;
        let out = DVec2::new(d.dot(m) / r, d.dot(m.perp()) / e.minor).length();
        ((self.step * 0.5).cos() - 1e-4..=1.0 + 1e-4).contains(&out)
    }
}

pub(super) struct Linework {
    tol: f64,
    size: f64,
    lines: Vec<OnLine>,
    line_at: HashMap<(i64, i64), Vec<usize>>,
    ellipses: Vec<OnEllipse>,
}

/// The width of a bucket of line directions (radians).
const TURN: f64 = 1e-4;

impl Linework {
    /// For a view of a model `size` across, its middle at the origin.
    pub fn new(size: f64) -> Self {
        Self {
            tol: size * 3e-6,
            size,
            lines: Vec::new(),
            line_at: HashMap::new(),
            ellipses: Vec::new(),
        }
    }

    pub fn segment(&mut self, a: DVec2, b: DVec2, ink: Ink) {
        let length = a.distance(b);
        if length <= self.tol {
            return;
        }
        let k = self.on(a, b).unwrap_or_else(|| {
            let dir = along(a, b, length);
            self.lines.push(OnLine {
                origin: a,
                dir,
                spans: Default::default(),
                beside: Vec::new(),
                parts: Vec::new(),
            });
            let k = self.lines.len() - 1;
            let (turn, o) = self.bucket(dir, dir.perp_dot(a));
            self.line_at.entry((turn, o)).or_default().push(k);
            k
        });
        let line = &mut self.lines[k];
        line.spans[ink as usize].push(line.span(a, b));
    }

    /// The bucket of lines in this direction, this far from the origin.
    fn bucket(&self, dir: DVec2, off: f64) -> (i64, i64) {
        let turn = ((dir.to_angle() + PI / 2.0) / TURN).floor() as i64;
        let away = self.size * TURN + self.tol;
        (turn, (off / away).floor() as i64)
    }

    /// The line there is from `a` to `b`, if there is one.
    fn on(&self, a: DVec2, b: DVec2) -> Option<usize> {
        let dir = along(a, b, a.distance(b));
        // Which lines it may be on: by direction, and distance from the origin.
        let turns = (PI / TURN).ceil() as i64;
        let off = dir.perp_dot(a);
        let (turn, _) = self.bucket(dir, off);
        (-1..=1).find_map(|i| {
            // (Straight up is next to straight down, on the other side of the origin.)
            let t = turn + i;
            let (t, off) = if t < 0 {
                (t + turns, -off)
            } else if t >= turns {
                (t - turns, -off)
            } else {
                (t, off)
            };
            let (_, o) = self.bucket(dir, off);
            (-1..=1).find_map(|j| {
                self.line_at.get(&(t, o + j))?.iter().copied().find(|k| {
                    let l = &self.lines[*k];
                    let far = |p: DVec2| l.dir.perp_dot(p - l.origin).abs();
                    far(a) <= self.tol && far(b) <= self.tol
                })
            })
        })
    }

    /// Say which side of what is [drawn](Self::segment) from `a` to `b` its faces are on
    /// ([`CurveOrigin::beside`]).
    pub fn beside(&mut self, a: DVec2, b: DVec2, ink: Ink, beside: u8) {
        if a.distance(b) > self.tol
            && let Some(k) = self.on(a, b)
        {
            let line = &mut self.lines[k];
            let turned = line.dir.dot(b - a) < 0.0;
            let beside = if turned {
                CurveOrigin::turned(beside)
            } else {
                beside
            };
            let (from, to) = line.span(a, b);
            line.beside.push((from, to, ink, beside));
        }
    }

    /// [`Self::beside`], of what is drawn of ellipse `k`.
    pub fn beside_round(&mut self, k: usize, ink: Ink, beside: u8) {
        self.ellipses[k].beside[ink as usize] |= beside;
    }

    /// Say that an edge from `a` to `b` is one of these parts', once all that is drawn is: that
    /// goes to what is drawn there, whichever edge that was drawn for.
    pub fn part_of(&mut self, a: DVec2, b: DVec2, on: Option<usize>, parts: &[u32]) {
        if let Some(k) = on {
            self.ellipses[k].parts.extend(parts);
        } else if a.distance(b) > self.tol
            && let Some(k) = self.on(a, b)
        {
            let line = &mut self.lines[k];
            let (from, to) = line.span(a, b);
            line.parts.extend(parts.iter().map(|p| (from, to, *p)));
        }
    }

    /// An ellipse to draw parts of ([`Self::arc`]): the one there already, if it is the same.
    pub fn ellipse(&mut self, ellipse: Ellipse) -> usize {
        self.find(&ellipse).unwrap_or_else(|| {
            self.ellipses.push(OnEllipse {
                ellipse,
                spans: Default::default(),
                step: 0.0,
                parts: BTreeSet::new(),
                beside: [0; 3],
            });
            self.ellipses.len() - 1
        })
    }

    /// The part of ellipse `k` between two points near it, the short way round.
    pub fn arc(&mut self, k: usize, a: DVec2, b: DVec2, ink: Ink) {
        let e = &mut self.ellipses[k];
        let (a, b) = (e.ellipse.angle(a), e.ellipse.angle(b));
        let turn = (b - a + PI).rem_euclid(TAU) - PI;
        e.step = e.step.max(turn.abs().min(super::arcs::WIDEST));
        let from = if turn < 0.0 { b } else { a }.rem_euclid(TAU);
        let to = from + turn.abs();
        let spans = &mut e.spans[ink as usize];
        if to > TAU {
            spans.push((from, TAU));
            spans.push((0.0, to - TAU));
        } else {
            spans.push((from, to));
        }
    }

    /// A piece of a section's outline, and the circle (on the view) it is a facet of.
    pub fn cut(&mut self, a: DVec2, b: DVec2, circle: Option<&Circle>) {
        match circle.and_then(|c| Ellipse::of(c, |p| p.truncate())) {
            Some(e) => {
                let k = self.ellipse(e);
                self.arc(k, a, b, Ink::Cut);
            }
            None => self.segment(a, b, Ink::Cut),
        }
    }

    /// The ellipse a circle on the view is, if it is there.
    pub fn round(&self, circle: &Circle) -> Option<usize> {
        let ellipse = Ellipse::of(circle, |p| p.truncate())?;
        self.find(&ellipse)
    }

    fn find(&self, ellipse: &Ellipse) -> Option<usize> {
        let tol = (self.size * 2e-5).min(ellipse.minor * 1e-2);
        self.ellipses
            .iter()
            .position(|e| e.ellipse.same(ellipse, tol))
    }

    /// Straight pieces that run along an ellipse are taken as parts of it, so they count as in the
    /// same place. (Where two bores cross, their edge is on no circle, but seen along either
    /// bore it is on that bore's own.)
    fn gather_chords(&mut self) {
        if self.ellipses.is_empty() {
            return;
        }
        let mut chords = Vec::new();
        let tol = self.tol;
        for l in &mut self.lines {
            let own = OnLine {
                origin: l.origin,
                dir: l.dir,
                spans: Default::default(),
                beside: Vec::new(),
                parts: std::mem::take(&mut l.parts),
            };
            for ink in [Ink::Visible, Ink::Hidden] {
                l.spans[ink as usize].retain(|(s, t)| {
                    let at = |t: f64| l.origin + l.dir * t;
                    let (a, b, middle) = (at(*s), at(*t), at((s + t) * 0.5));
                    let on = self
                        .ellipses
                        .iter()
                        .position(|e| e.has(a) && e.has(b) && e.has(middle));
                    if let Some(k) = on {
                        chords.push((k, a, b, ink, own.made_of(*s, *t, ink, tol).parts));
                    }
                    on.is_none()
                });
            }
            l.parts = own.parts;
        }
        for (k, a, b, ink, parts) in chords {
            self.arc(k, a, b, ink);
            self.ellipses[k].parts.extend(parts);
        }
    }

    /// What there is to draw, each place once.
    pub fn shapes(self) -> Vec<(Shape, Ink)> {
        let drawn = self.drawn().into_iter();
        drawn.map(|(s, ink, _)| (s, ink)).collect()
    }

    /// [`Self::shapes`], with what each is of the model, as far as that was said.
    pub fn drawn(mut self) -> Vec<(Shape, Ink, CurveOrigin)> {
        self.gather_chords();
        let mut out = Vec::new();
        for mut l in self.lines {
            let spans = std::mem::take(&mut l.spans);
            for (ink, spans) in INKS.into_iter().zip(settled(spans, self.tol, self.tol)) {
                for (s, t) in spans {
                    let at = |t: f64| l.origin + l.dir * t;
                    let of = l.made_of(s, t, ink, self.tol);
                    out.push((Shape::Line { a: at(s), b: at(t) }, ink, of));
                }
            }
        }
        for e in self.ellipses {
            let parts: Vec<u32> = e.parts.into_iter().collect();
            let tol = self.tol / e.ellipse.minor + 1e-6;
            // Where a rim runs along the outline of its cylinder, it leaves it so slowly that
            // over this much of it (an arc's rise over its chord is the tolerance) which is in
            // front is only rounding: a gap no longer than that is none.
            let gap = (8.0 * self.tol / e.ellipse.minor).sqrt().min(0.05);
            for (ink, mut spans) in INKS.into_iter().zip(settled(e.spans, tol, gap)) {
                // Joined over the start.
                if let (Some(&(s, _)), Some(&(last, t))) = (spans.first(), spans.last())
                    && s + TAU - t <= if ink == Ink::Hidden { tol } else { gap }
                {
                    if spans.len() == 1 {
                        spans = vec![(0.0, TAU)];
                    } else {
                        let end = spans.remove(0).1;
                        spans.pop();
                        spans.push((last, TAU + end));
                    }
                }
                for (s, t) in spans {
                    let of = CurveOrigin {
                        beside: e.beside[ink as usize],
                        parts: parts.clone(),
                    };
                    out.push((e.ellipse.shape(s, t), ink, of));
                }
            }
        }
        out
    }
}

/// A shape in parts, broken at those of `points` that are on it (within `tol`), clear of its
/// ends. A whole circle or ellipse has no ends, and takes two to break.
pub(super) fn broken(shape: Shape, points: impl Iterator<Item = DVec2>, tol: f64) -> Vec<Shape> {
    let (e, start, sweep) = match shape {
        Shape::Line { a, b } => return broken_line(a, b, points, tol),
        Shape::Circle { center, radius } => (Ellipse::round(center, radius), 0.0, TAU),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => (Ellipse::round(center, radius), start, sweep),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let e = Ellipse {
                center,
                major,
                minor,
            };
            (e, start, sweep)
        }
        Shape::Point(_) | Shape::Bezier { .. } => return vec![shape],
    };
    // How far round from its start each is.
    let clear = tol / e.minor;
    let whole = sweep >= TAU - 1e-9;
    let mut at: Vec<f64> = points
        .filter(|p| e.at(e.angle(*p)).distance(*p) <= tol)
        .map(|p| (e.angle(p) - start).rem_euclid(TAU))
        .filter(|t| whole || (*t > clear && *t < sweep - clear))
        .collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a <= clear);
    if whole {
        if at.len() > 1 && at[0] + TAU - at[at.len() - 1] <= clear {
            at.pop();
        }
        if at.len() < 2 {
            return vec![shape];
        }
        // From the first all the way round to it.
        at.push(at[0] + TAU);
    } else if at.is_empty() {
        return vec![shape];
    } else {
        at.insert(0, 0.0);
        at.push(sweep);
    }
    at.windows(2)
        .map(|w| e.shape(start + w[0], start + w[1]))
        .collect()
}

fn broken_line(a: DVec2, b: DVec2, points: impl Iterator<Item = DVec2>, tol: f64) -> Vec<Shape> {
    let length = a.distance(b);
    let dir = (b - a) / length;
    let mut at: Vec<f64> = points
        .filter(|p| dir.perp_dot(*p - a).abs() <= tol)
        .map(|p| dir.dot(p - a))
        .filter(|t| *t > tol && *t < length - tol)
        .collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a <= tol);
    let ends = std::iter::once(a).chain(at.iter().map(|t| a + dir * *t));
    let ends: Vec<DVec2> = ends.chain([b]).collect();
    ends.windows(2)
        .map(|w| Shape::Line { a: w[0], b: w[1] })
        .collect()
}

/// Each kind's spans joined, less where a stronger kind is; bits under `tol` left out. Gaps in
/// what shows are closed up to `gap`.
fn settled(spans: [Spans; 3], tol: f64, gap: f64) -> [Spans; 3] {
    let mut over: Spans = Vec::new();
    let mut inks = INKS.into_iter();
    spans.map(|own| {
        let hidden = inks.next() == Some(Ink::Hidden);
        let own = joined(own, if hidden { tol } else { gap });
        let left = less(&own, &over, tol);
        over.extend(own);
        over = joined(std::mem::take(&mut over), tol);
        left
    })
}

/// Sorted, with those that meet (within `tol`) made one.
pub(super) fn joined(mut spans: Spans, tol: f64) -> Spans {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Spans = Vec::with_capacity(spans.len());
    for (s, t) in spans {
        match out.last_mut() {
            Some(last) if s <= last.1 + tol => last.1 = last.1.max(t),
            _ => out.push((s, t)),
        }
    }
    out
}

/// `spans` without `over` (both sorted and joined), nor what is left in bits under `tol`.
pub(super) fn less(spans: &[(f64, f64)], over: &[(f64, f64)], tol: f64) -> Spans {
    let mut out = Vec::new();
    for &(mut s, t) in spans {
        for &(a, b) in over {
            if b <= s || a >= t {
                continue;
            }
            if a - s > tol {
                out.push((s, a));
            }
            s = s.max(b);
        }
        if t - s > tol {
            out.push((s, t));
        }
    }
    out
}
