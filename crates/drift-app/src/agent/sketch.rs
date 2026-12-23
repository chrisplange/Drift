//! A picture's hand-drawn look: each line of a page drawn again as a pencil or felt pen
//! stroke. It works from the geometry, not the pixels, in paper millimetres, so a picture
//! looks the same at any size; and from hashes of where things are, so the same drawing at
//! the same choices is always the same picture (and a slider moves strokes, not reshuffles
//! them).
//!
//! The guide is classic architectural drawing (Wright's studio, the Saarinens): lines ruled
//! rather than scribbled, firm at their ends and run on past corners; tone laid as a mass of
//! fine parallel lines.

use std::collections::HashMap;

use drift_core::{DVec2, Rgb};
use drift_draft::page::{Drawing, Pen};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, SpreadMode, Transform,
};

/// What a sketched picture is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Medium {
    /// Grainy graphite, gone over twice, pressed harder in places.
    Pencil,
    /// Solid ink that pools where the pen stops.
    #[default]
    Felt,
}

/// How a sketched picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SketchStyle {
    pub medium: Medium,
    /// How far lines wander: 0 (ruled) to 1.
    pub looseness: f64,
    /// How far lines run on past their corners, in paper mm; 0 stops them there.
    pub overshoot: f64,
    /// Which of the pictures these choices make.
    pub seed: u32,
}

impl Default for SketchStyle {
    fn default() -> Self {
        Self {
            medium: Medium::default(),
            looseness: 0.2,
            overshoot: 1.5,
            seed: 1,
        }
    }
}

impl SketchStyle {
    /// Paper mm to leave round the page for what strays off it.
    pub fn margin(&self) -> f64 {
        self.overshoot * 1.3 + self.looseness + 1.0
    }
}

/// How far lines wander together, at most (paper mm), and over what length.
const DRIFT: f64 = 0.5;
const DRIFT_LENGTH: f64 = 24.0;
/// The hand's tremor.
const TREMOR: f64 = 0.11;
const TREMOR_LENGTH: f64 = 4.0;
/// Points along a stroke are this far apart (paper mm).
const STEP: f64 = 0.6;
/// Lines no wider than this are hatching and the like: drawn once, never run on.
const FINE: f64 = 0.1;
/// A filled area smaller than this (paper mm²) is just filled (an arrowhead).
const SMALL_FILL: f64 = 6.0;
/// The most strokes that shade one area; a big one is shaded more coarsely.
const MOST_SHADING: f64 = 3000.0;

fn hash(a: i64, b: i64, seed: u32) -> u32 {
    let mut h = (a as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add(u64::from(seed).wrapping_mul(0x1656_67B1_9E37_79F9));
    h ^= h >> 32;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^= h >> 32;
    h as u32
}

/// 0 to 1.
fn unit(a: i64, b: i64, seed: u32) -> f64 {
    f64::from(hash(a, b, seed)) / f64::from(u32::MAX)
}

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Smooth noise along a line, -1 to 1, a bump per unit of `x`.
fn noise(x: f64, seed: u32) -> f64 {
    let i = x.floor();
    let v = |i: f64| unit(i as i64, 0, seed) * 2.0 - 1.0;
    mix(v(i), v(i + 1.0), smooth(x - i))
}

/// Smooth noise over the plane, 0 to 1, repeating every `wrap` units if given.
fn noise2(x: f64, y: f64, seed: u32, wrap: Option<i64>) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let v = |i: f64, j: f64| {
        let w = |c: f64| wrap.map_or(c as i64, |n| (c as i64).rem_euclid(n));
        unit(w(i), w(j), seed)
    };
    let (u, t) = (smooth(x - i), smooth(y - j));
    mix(
        mix(v(i, j), v(i + 1.0, j), u),
        mix(v(i, j + 1.0), v(i + 1.0, j + 1.0), u),
        t,
    )
}

/// A point to a thousandth of a millimetre, to look it up by.
fn key(p: DVec2) -> (i64, i64) {
    ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64)
}

/// From page mm to paper mm, and on to pixels.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    /// Paper mm per page mm.
    pub paper: f64,
    /// Pixels per paper mm.
    pub px: f64,
    /// Where the page's top left is, in pixels.
    pub inset: f64,
    /// The page's height in paper mm.
    pub height: f64,
}

impl Frame {
    fn at(&self, p: DVec2) -> (f32, f32) {
        (
            (p.x * self.px + self.inset) as f32,
            ((self.height - p.y) * self.px + self.inset) as f32,
        )
    }
}

/// One stroke of the hand: a line (paper mm) and how it wanders off it.
struct Stroke {
    pts: Vec<DVec2>,
    /// How far along each point is.
    along: Vec<f64>,
    seed: u32,
    looseness: f64,
    drift_seed: u32,
    /// It comes round to its start (a circle).
    round: bool,
}

impl Stroke {
    fn new(pts: Vec<DVec2>, style: &SketchStyle, pass: u32, round: bool) -> Option<Self> {
        let mut along = Vec::with_capacity(pts.len());
        let mut s = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                s += p.distance(pts[i - 1]);
            }
            along.push(s);
        }
        if s <= 1e-6 {
            return None;
        }
        let (a, b) = (key(pts[0]), key(pts[pts.len() - 1]));
        let seed = hash(a.0 ^ b.0.rotate_left(20), a.1 ^ b.1.rotate_left(20), pass)
            .wrapping_add(style.seed.wrapping_mul(7919));
        Some(Self {
            pts,
            along,
            seed,
            looseness: style.looseness,
            drift_seed: style.seed,
            round,
        })
    }

    fn length(&self) -> f64 {
        self.along[self.along.len() - 1]
    }

    /// The line at `s` along it and its direction there; straight on past its ends (or round
    /// again).
    fn line(&self, s: f64) -> (DVec2, DVec2) {
        let len = self.length();
        let s = if self.round { s.rem_euclid(len) } else { s };
        let i = (self.along.partition_point(|a| *a <= s)).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let dir = (b - a).normalize_or_zero();
        (a + dir * (s - self.along[i - 1]), dir)
    }

    /// Where the hand is at `s` along it.
    fn at(&self, s: f64) -> DVec2 {
        let (p, dir) = self.line(s);
        let len = self.length();
        let t = (s / len).clamp(0.0, 1.0);
        // Its ends stay near where they are, so corners meet.
        let held = if self.round {
            1.0
        } else {
            smooth(s.min(len - s) / 2.5_f64.min(len / 2.0))
        };
        let tremor = TREMOR * noise(s / TREMOR_LENGTH, self.seed) * held;
        let bow = (0.012 * len).min(0.5)
            * (std::f64::consts::PI * t).sin()
            * noise(0.5, self.seed ^ 0xB0);
        let end = |k: u32| 0.16 * noise(0.5, self.seed ^ k) * (len / 8.0).min(1.0);
        let ends = mix(end(0xE0), end(0xE1), (s / len).clamp(-0.2, 1.2));
        let off = (tremor + bow + ends) * self.looseness;
        wander(p, self.looseness, self.drift_seed) + dir.perp() * off
    }
}

/// A point moved as everything near it is: what keeps joined lines joined and a filled area
/// inside its outline.
fn wander(p: DVec2, looseness: f64, seed: u32) -> DVec2 {
    let q = p / DRIFT_LENGTH;
    let n = |k: u32| noise2(q.x, q.y, seed ^ k, None) * 2.0 - 1.0;
    p + DVec2::new(n(0x51), n(0x52)) * DRIFT * looseness
}

/// A line's points split where it turns a corner; whether it is all one smooth loop.
fn split_corners(pts: &[DVec2], closed: bool) -> (Vec<Vec<DVec2>>, bool) {
    let mut pts: Vec<DVec2> = pts.to_vec();
    pts.dedup_by(|a, b| a.distance(*b) < 1e-6);
    if closed && pts.len() > 2 && pts[0].distance(pts[pts.len() - 1]) < 1e-6 {
        pts.pop();
    }
    if pts.len() < 2 {
        return (Vec::new(), false);
    }
    let turns = |a: DVec2, b: DVec2, c: DVec2| {
        (b - a).normalize_or_zero().dot((c - b).normalize_or_zero()) < 0.9
    };
    let n = pts.len();
    if closed && n > 2 {
        let Some(first) = (0..n).find(|&i| turns(pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]))
        else {
            pts.push(pts[0]);
            return (vec![pts], true);
        };
        pts.rotate_left(first);
        pts.push(pts[0]);
    }
    let mut out = Vec::new();
    let mut piece = vec![pts[0]];
    for i in 1..pts.len() {
        piece.push(pts[i]);
        if i + 1 < pts.len() && turns(pts[i - 1], pts[i], pts[i + 1]) {
            out.push(std::mem::replace(&mut piece, vec![pts[i]]));
        }
    }
    out.push(piece);
    (out, false)
}

/// The hand that draws one picture.
pub(crate) struct Hand {
    style: SketchStyle,
    frame: Frame,
    /// Which way lines leave each place they end at (into the line), to tell a corner from a
    /// line that another carries on.
    ends: HashMap<(i64, i64), Vec<DVec2>>,
    /// The paper's tooth: how much graphite takes at each pixel of a tile, and the tile in
    /// each colour drawn so far.
    tooth: Vec<u8>,
    tile: u32,
    tiles: HashMap<[u8; 3], Pixmap>,
}

impl Hand {
    pub fn new(style: SketchStyle, frame: Frame, d: &Drawing) -> Self {
        let mut ends: HashMap<_, Vec<_>> = HashMap::new();
        for it in &d.items {
            let Some((pts, false)) = super::raster::prim_polyline(&it.prim) else {
                continue;
            };
            let n = pts.len();
            if n >= 2 {
                for (a, b) in [(pts[0], pts[1]), (pts[n - 1], pts[n - 2])] {
                    ends.entry(key(a * frame.paper))
                        .or_default()
                        .push((b - a).normalize_or_zero());
                }
            }
        }
        let (tooth, tile) = if style.medium == Medium::Pencil {
            tooth(frame.px)
        } else {
            (Vec::new(), 0)
        };
        Self {
            style,
            frame,
            ends,
            tooth,
            tile,
            tiles: HashMap::new(),
        }
    }

    /// Whether another line carries on straight from the end at `p` of one that goes `into`
    /// itself from there.
    fn carried_on(&self, p: DVec2, into: DVec2) -> bool {
        self.ends
            .get(&key(p))
            .is_some_and(|v| v.iter().any(|d| d.dot(into) < -0.95))
    }

    /// How far a stroke runs on past the end `p` it leaves going `into` itself.
    fn run_on(&self, p: DVec2, into: DVec2, last: f64, len: f64, seed: u32) -> f64 {
        if self.style.overshoot <= 0.0 || self.carried_on(p, into) {
            return 0.0;
        }
        // (A curve hardly runs on: straight on from its end isn't where a hand would go.)
        let curve = if last < 1.0 && last < len - 1e-6 {
            0.15
        } else {
            1.0
        };
        (self.style.overshoot * curve * mix(0.5, 1.25, unit(7, 7, seed))).min(0.12 * len)
    }

    /// Draw a line of the page. `dash` is its dashes and gaps in paper mm.
    pub fn stroke(
        &mut self,
        pixmap: &mut Pixmap,
        pts: &[DVec2],
        closed: bool,
        pen: &Pen,
        dash: Option<Vec<f64>>,
    ) {
        let pts: Vec<DVec2> = pts.iter().map(|p| *p * self.frame.paper).collect();
        let (pieces, round) = split_corners(&pts, closed);
        let fine = pen.width <= FINE;
        for piece in pieces {
            let n = piece.len();
            let (a, b) = (piece[0], piece[n - 1]);
            let (da, db) = (piece[1] - a, piece[n - 2] - b);
            let Some(s) = Stroke::new(piece, &self.style, 0, round) else {
                continue;
            };
            let len = s.length();
            if let Some(dash) = dash.as_ref().filter(|d| d.iter().sum::<f64>() > 0.05) {
                let (mut at, mut i) = (0.0, 0_usize);
                while at < len {
                    let on = dash[i % dash.len()];
                    if i.is_multiple_of(2) {
                        let uneven = 0.12 * on * noise(i as f64, s.seed) * self.style.looseness;
                        self.ink(pixmap, &s, at, (at + on + uneven).min(len), pen, 1.0);
                    }
                    at += on.max(0.02);
                    i += 1;
                }
                continue;
            }
            let (from, to) = if fine {
                (0.0, len)
            } else if round {
                // Round from anywhere, and a little past where it began.
                let from = len * unit(3, 3, s.seed);
                (from, from + len + self.style.overshoot.min(0.06 * len))
            } else {
                let (la, lb) = (da.length(), db.length());
                (
                    -self.run_on(a, da / la, la, len, s.seed),
                    len + self.run_on(b, db / lb, lb, len, s.seed ^ 1),
                )
            };
            self.ink(pixmap, &s, from, to, pen, 1.0);
            // Pencil lines are gone over again, along part of them.
            if self.style.medium == Medium::Pencil
                && !fine
                && len > 5.0
                && let Some(again) = Stroke::new(s.pts.clone(), &self.style, 1, round)
            {
                let (u, v) = (unit(1, 0, again.seed), unit(2, 0, again.seed));
                let (f, t) = (
                    mix(from, to, 0.35 * u * self.style.looseness),
                    mix(to, from, 0.5 * v * self.style.looseness),
                );
                self.ink(pixmap, &again, f, t, pen, 0.6);
            }
        }
    }

    /// Draw a stroke from `from` to `to` along it, as wide as the pen presses.
    fn ink(&mut self, pixmap: &mut Pixmap, s: &Stroke, from: f64, to: f64, pen: &Pen, press: f64) {
        let width = pen.width.max(1.0 / self.frame.px);
        let len = to - from;
        if len < width {
            // A dot.
            let (x, y) = self.frame.at(s.at((from + to) / 2.0));
            if let Some(path) = PathBuilder::from_circle(x, y, (width * 0.6 * self.frame.px) as f32)
            {
                self.lay(pixmap, &path, pen.color, press);
            }
            return;
        }
        let steps = (len / STEP).ceil().clamp(3.0, 20_000.0) as usize;
        let mut line = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let at = mix(from, to, i as f64 / steps as f64);
            let end = (at - from).min(to - at);
            let pressed = 1.0 + 0.22 * noise(at / 7.0, s.seed ^ 0xF0);
            let shape = match self.style.medium {
                Medium::Felt => 1.05 + 0.35 * (-end / 0.4).exp(),
                // Pressed at the ends, and lifted off just as it leaves.
                Medium::Pencil => {
                    (1.0 + 0.3 * (-end / 1.5).exp()) * mix(0.45, 1.0, smooth(end / 0.7))
                }
            };
            line.push((s.at(at), (width * pressed * shape).max(0.8 / self.frame.px)));
        }
        if let Some(path) = self.ribbon(&line) {
            self.lay(pixmap, &path, pen.color, press);
        }
    }

    /// The outline of a line with a width at each point, its ends round.
    fn ribbon(&self, line: &[(DVec2, f64)]) -> Option<tiny_skia::Path> {
        let n = line.len();
        let dir = |i: usize| {
            (line[(i + 1).min(n - 1)].0 - line[i.saturating_sub(1)].0).normalize_or_zero()
        };
        let mut out: Vec<DVec2> = Vec::with_capacity(2 * n + 8);
        let cap = |out: &mut Vec<DVec2>, p: DVec2, w: f64, d: DVec2| {
            for k in 1..6 {
                let a = std::f64::consts::FRAC_PI_2 - std::f64::consts::PI * f64::from(k) / 6.0;
                out.push(p + (d * a.cos() + d.perp() * a.sin()) * w / 2.0);
            }
        };
        for (i, (p, w)) in line.iter().enumerate() {
            out.push(*p + dir(i).perp() * *w / 2.0);
        }
        cap(&mut out, line[n - 1].0, line[n - 1].1, dir(n - 1));
        for (i, (p, w)) in line.iter().enumerate().rev() {
            out.push(*p - dir(i).perp() * *w / 2.0);
        }
        cap(&mut out, line[0].0, line[0].1, -dir(0));
        self.path(&[out])
    }

    fn path(&self, rings: &[Vec<DVec2>]) -> Option<tiny_skia::Path> {
        let mut b = PathBuilder::new();
        for ring in rings.iter().filter(|r| r.len() >= 3) {
            for (i, p) in ring.iter().enumerate() {
                let (x, y) = self.frame.at(*p);
                if i == 0 {
                    b.move_to(x, y);
                } else {
                    b.line_to(x, y);
                }
            }
            b.close();
        }
        b.finish()
    }

    /// Lay ink or graphite over a path: `much` of what the medium does at full strength.
    fn lay(&mut self, pixmap: &mut Pixmap, path: &tiny_skia::Path, c: Rgb, much: f64) {
        self.lay_by(pixmap, path, c, much, FillRule::Winding);
    }

    fn lay_by(
        &mut self,
        pixmap: &mut Pixmap,
        path: &tiny_skia::Path,
        c: Rgb,
        much: f64,
        rule: FillRule,
    ) {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        match self.style.medium {
            Medium::Felt => {
                let [r, g, b] = c.0.map(|v| v.max(22));
                let alpha = (much * 0.92 * 255.0).round() as u8;
                paint.set_color(Color::from_rgba8(r, g, b, alpha));
            }
            Medium::Pencil => {
                // Graphite, not black.
                let rgb = c.0.map(|v| (f64::from(v) * 0.8 + 46.0).min(255.0) as u8);
                let (tooth, side) = (&self.tooth, self.tile);
                if !self.tiles.contains_key(&rgb)
                    && let Some(mut p) = Pixmap::new(side, side)
                {
                    for (px, a) in p.pixels_mut().iter_mut().zip(tooth) {
                        *px =
                            tiny_skia::ColorU8::from_rgba(rgb[0], rgb[1], rgb[2], *a).premultiply();
                    }
                    self.tiles.insert(rgb, p);
                }
                let Some(tile) = self.tiles.get(&rgb) else {
                    return;
                };
                paint.shader = Pattern::new(
                    tile.as_ref(),
                    SpreadMode::Repeat,
                    FilterQuality::Nearest,
                    much as f32,
                    Transform::identity(),
                );
            }
        }
        pixmap.fill_path(path, &paint, rule, Transform::identity(), None);
    }

    /// Rings of the page where the hand puts them (paper mm).
    fn wandered(&self, rings: &[Vec<DVec2>]) -> Vec<Vec<DVec2>> {
        let mut out = Vec::with_capacity(rings.len());
        for ring in rings.iter().filter(|r| r.len() >= 3) {
            let mut moved = Vec::new();
            for (i, p) in ring.iter().enumerate() {
                let (a, b) = (
                    *p * self.frame.paper,
                    ring[(i + 1) % ring.len()] * self.frame.paper,
                );
                let n = (a.distance(b) / 2.0).ceil().clamp(1.0, 5000.0) as usize;
                moved.extend((0..n).map(|k| {
                    let q = a.lerp(b, k as f64 / n as f64);
                    wander(q, self.style.looseness, self.style.seed)
                }));
            }
            out.push(moved);
        }
        out
    }

    /// Wipe an area back to clear, as a mask does.
    pub fn erase(&self, pixmap: &mut Pixmap, rings: &[Vec<DVec2>]) {
        if let Some(path) = self.path(&self.wandered(rings)) {
            let paint = Paint {
                blend_mode: tiny_skia::BlendMode::Clear,
                anti_alias: true,
                ..Paint::default()
            };
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::EvenOdd,
                Transform::identity(),
                None,
            );
        }
    }

    /// Fill an area: shaded in pencil, or in the overlapping streaks of a marker.
    pub fn fill(&mut self, pixmap: &mut Pixmap, rings: &[Vec<DVec2>], c: Rgb) {
        let rings = self.wandered(rings);
        let Some(path) = self.path(&rings) else {
            return;
        };
        let area: f64 = (rings.iter())
            .map(|r| {
                let next = r.iter().cycle().skip(1);
                r.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum::<f64>() / 2.0
            })
            .sum::<f64>()
            .abs();
        if area < SMALL_FILL {
            self.lay_by(pixmap, &path, c, 1.0, FillRule::EvenOdd);
            return;
        }
        let (flat, streak, apart, width, angle) = match self.style.medium {
            Medium::Pencil => (0.35, 0.8, 0.42, 0.2, std::f64::consts::FRAC_PI_2),
            Medium::Felt => (0.8, 0.22, 1.5, 1.1, 0.9),
        };
        self.lay_by(pixmap, &path, c, flat, FillRule::EvenOdd);
        for [a, b] in shading(&rings, apart, width, angle, self.style.seed) {
            let w = |k: u32| width * mix(0.7, 1.2, unit(key(a).0, key(b).1, k));
            if let Some(path) = self.ribbon(&[(a, w(1)), (a.lerp(b, 0.5), w(2)), (b, w(3))]) {
                self.lay(pixmap, &path, c, streak);
            }
        }
    }
}

/// Lines at `angle` across an area (even-odd), `width` wide and about `apart` from each other.
fn shading(rings: &[Vec<DVec2>], apart: f64, width: f64, angle: f64, seed: u32) -> Vec<[DVec2; 2]> {
    let along = DVec2::from_angle(angle);
    let up = along.perp();
    let turned: Vec<Vec<DVec2>> = rings
        .iter()
        .map(|r| {
            r.iter()
                .map(|p| DVec2::new(p.dot(along), p.dot(up)))
                .collect()
        })
        .collect();
    let (lo, hi) = turned
        .iter()
        .flatten()
        .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
    let apart = apart.max((hi - lo) / MOST_SHADING);
    // Each edge goes to the lines it crosses, so an area with many edges isn't gone over
    // whole for each line.
    let first = (lo / apart).floor() as i64;
    let count = ((hi / apart).ceil() as i64 - first + 1).max(0) as usize;
    let ys: Vec<f64> = (0..count as i64)
        .map(|i| ((first + i) as f64 + 0.4 * (unit(first + i, 9, seed) - 0.5)) * apart)
        .collect();
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); count];
    for r in &turned {
        for (i, a) in r.iter().enumerate() {
            let b = r[(i + 1) % r.len()];
            let (l, h) = (a.y.min(b.y), a.y.max(b.y));
            let from = ys.partition_point(|y| *y < l);
            let to = ys.partition_point(|y| *y < h);
            for k in from..to {
                cuts[k].push(a.x + (b.x - a.x) * (ys[k] - a.y) / (b.y - a.y));
            }
        }
    }
    let mut out = Vec::new();
    for (y, xs) in ys.iter().zip(&mut cuts) {
        xs.sort_by(f64::total_cmp);
        for x in xs.as_chunks::<2>().0 {
            // (Short of the edge by half a stroke, so it stays inside.)
            let (a, b) = (x[0] + width * 0.8, x[1] - width * 0.8);
            if b - a > 0.1 {
                out.push([along * a + up * *y, along * b + up * *y]);
            }
        }
    }
    out
}

/// The paper's tooth at `px` pixels per mm: a tile's alphas and its side in pixels.
fn tooth(px: f64) -> (Vec<u8>, u32) {
    let side = (40.0 * px).clamp(256.0, 1024.0) as u32;
    // Grains about 0.12 mm across, but at least a pixel and a bit.
    let cells = |mm: f64, least: f64| (f64::from(side) / (mm * px).max(least)).round().max(2.0);
    let (fine, coarse) = (cells(0.12, 1.3), cells(0.45, 3.0));
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let (u, v) = (
                f64::from(x) / f64::from(side),
                f64::from(y) / f64::from(side),
            );
            let n = |c: f64, k: u32| noise2(u * c, v * c, k, Some(c as i64));
            let t = 0.68 * n(fine, 11) + 0.32 * n(coarse, 12);
            out.push((255.0 * mix(0.38, 0.97, smooth((t - 0.2) / 0.45))).round() as u8);
        }
    }
    (out, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: DVec2, b: DVec2, looseness: f64) -> Stroke {
        let style = SketchStyle {
            looseness,
            ..SketchStyle::default()
        };
        Stroke::new(vec![a, b], &style, 0, false).expect("a line")
    }

    #[test]
    fn with_no_looseness_a_line_is_ruled() {
        let s = line(DVec2::ZERO, DVec2::new(80.0, 0.0), 0.0);
        for i in 0..=80 {
            let p = s.at(f64::from(i));
            assert!(p.distance(DVec2::new(f64::from(i), 0.0)) < 1e-9, "{p}");
        }
    }

    #[test]
    fn the_loosest_line_stays_by_its_own() {
        let s = line(DVec2::ZERO, DVec2::new(80.0, 0.0), 1.0);
        for i in 0..=80 {
            let p = s.at(f64::from(i));
            assert!(p.distance(DVec2::new(f64::from(i), 0.0)) < 1.6, "{p}");
        }
    }

    #[test]
    fn a_rectangle_is_four_strokes_and_a_circle_one() {
        let square = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0)].map(DVec2::from);
        let (pieces, round) = split_corners(&square, true);
        assert_eq!((pieces.len(), round), (4, false));
        let circle: Vec<_> = (0..90)
            .map(|i| DVec2::from_angle(f64::from(i) * 4.0_f64.to_radians()) * 10.0)
            .collect();
        let (pieces, round) = split_corners(&circle, true);
        assert_eq!((pieces.len(), round), (1, true));
    }

    #[test]
    fn shading_keeps_inside_its_area_and_out_of_its_holes() {
        let ring = |a: f64, b: f64| [(a, a), (b, a), (b, b), (a, b)].map(DVec2::from).to_vec();
        let lines = shading(&[ring(0.0, 30.0), ring(10.0, 20.0)], 0.5, 0.2, 0.9, 1);
        assert!(lines.len() > 50);
        for [a, b] in lines {
            let m = (a + b) / 2.0;
            assert!(m.min_element() > 0.0 && m.max_element() < 30.0, "{m}");
            assert!(
                !(m.min_element() > 10.0 && m.max_element() < 20.0),
                "{m} is in the hole"
            );
        }
    }
}
