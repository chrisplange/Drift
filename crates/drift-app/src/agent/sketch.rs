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
use drift_draft::page::{Align, Drawing, Pen, TextStyle};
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

/// How a sketched picture's filled areas are toned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tone {
    /// The overlapping streaks of a marker.
    Marker,
    /// A mass of fine upright pencil lines.
    Lines,
    /// Coloured pencil laid on softly, side on.
    #[default]
    Wash,
    /// Watercolour: thin paint that settles unevenly and pools at its edges.
    Water,
}

/// How a sketched picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SketchStyle {
    pub medium: Medium,
    pub tone: Tone,
    /// Text in a draughtsman's capitals (else in its own font).
    pub lettering: bool,
    /// How far lines wander: 0 (ruled) to 1.
    pub looseness: f64,
    /// How far lines run on past their corners: 0 stops them there, 1 is the furthest
    /// ([`Self::MOST_OVERSHOOT`] of the picture's longer side). A share of the picture, not a
    /// length on paper: so it looks the same whatever scale the drawing is at and however
    /// many pixels the picture has.
    pub overshoot: f64,
    /// The longer side of what the picture draws (paper mm): 0 until a picture is made of it.
    pub across: f64,
    /// Which of the pictures these choices make.
    pub seed: u32,
}

impl Default for SketchStyle {
    fn default() -> Self {
        Self::PRAIRIE
    }
}

impl SketchStyle {
    /// Ruled ink that crosses at its corners, toned in coloured pencil: Wright's studio.
    pub const PRAIRIE: Self = Self {
        medium: Medium::Felt,
        tone: Tone::Wash,
        lettering: true,
        looseness: 0.1,
        overshoot: 0.4,
        across: 0.0,
        seed: 1,
    };
    /// A sharp, hard pencil, its tone all fine lines: Eliel Saarinen.
    pub const NORDIC: Self = Self {
        medium: Medium::Pencil,
        tone: Tone::Lines,
        overshoot: 0.2,
        ..Self::PRAIRIE
    };
    /// A first idea, quick and loose: Eero Saarinen.
    pub const CONCEPT: Self = Self {
        tone: Tone::Marker,
        looseness: 0.75,
        overshoot: 0.6,
        ..Self::PRAIRIE
    };
    /// Watercolour laid over a pencil drawing.
    pub const WATERCOLOUR: Self = Self {
        medium: Medium::Pencil,
        tone: Tone::Water,
        looseness: 0.3,
        overshoot: 0.3,
        ..Self::PRAIRIE
    };
    pub const PRESETS: [(&'static str, &'static str, Self); 4] = [
        (
            "Prairie",
            "Ruled ink crossing at its corners, toned in colored pencil",
            Self::PRAIRIE,
        ),
        (
            "Nordic",
            "A sharp, hard pencil, its tone all fine lines",
            Self::NORDIC,
        ),
        (
            "Concept",
            "A quick, loose felt pen and marker",
            Self::CONCEPT,
        ),
        (
            "Watercolor",
            "Watercolor over a pencil drawing",
            Self::WATERCOLOUR,
        ),
    ];

    /// The furthest lines run on, as a share of the picture's longer side. (5 mm, the most
    /// there was while this was a length on paper, on a picture 400 mm across.)
    pub const MOST_OVERSHOOT: f64 = 0.0125;

    /// The same look, whichever drawing of it and whatever it is of.
    pub fn looks_like(&self, other: &Self) -> bool {
        let look = |s: &Self| Self {
            seed: 0,
            across: 0.0,
            ..*s
        };
        look(self) == look(other)
    }

    /// For a picture whose longer side is `across` paper mm.
    pub fn across(self, across: f64) -> Self {
        Self { across, ..self }
    }

    /// How far lines run on past their corners in this picture (paper mm).
    pub fn overshoot_mm(&self) -> f64 {
        self.overshoot * Self::MOST_OVERSHOOT * self.across
    }

    /// It as kept with Drift's settings.
    pub fn to_pref(self) -> String {
        format!(
            "{},{},{},{:.3},{:.0}%",
            match self.medium {
                Medium::Felt => "felt",
                Medium::Pencil => "pencil",
            },
            match self.tone {
                Tone::Marker => "marker",
                Tone::Lines => "lines",
                Tone::Wash => "wash",
                Tone::Water => "water",
            },
            u8::from(self.lettering),
            self.looseness,
            self.overshoot * 100.0
        )
    }

    pub fn from_pref(text: &str) -> Option<Self> {
        let [medium, tone, lettering, looseness, overshoot] =
            text.split(',').collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let number = |s: &str, most: f64| {
            (s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, most))
        };
        Some(Self {
            medium: match medium {
                "felt" => Medium::Felt,
                "pencil" => Medium::Pencil,
                _ => return None,
            },
            tone: match tone {
                "marker" => Tone::Marker,
                "lines" => Tone::Lines,
                "wash" => Tone::Wash,
                "water" => Tone::Water,
                _ => return None,
            },
            lettering: lettering == "1",
            looseness: number(looseness, 1.0)?,
            // (Kept as millimetres on paper, 0 to 5, before it was a share of the picture.)
            overshoot: match overshoot.strip_suffix('%') {
                Some(percent) => number(percent, 100.0)? / 100.0,
                None => number(overshoot, 5.0)? / 5.0,
            },
            across: 0.0,
            seed: 1,
        })
    }

    /// Paper mm to leave round the page for what strays off it.
    pub fn margin(&self) -> f64 {
        self.overshoot_mm() * 1.3 + self.looseness + 1.0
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
pub(super) const WHITE: Rgb = Rgb([255; 3]);
/// Steps of a pencil's strength, each with a tile of its own, and the most tiles kept.
const STRENGTHS: f64 = 100.0;
const MOST_TILES: usize = 24;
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
    /// The whole picture's pixels left of and above this one's first, when it is a part.
    pub start: [u32; 2],
    /// The page's height in paper mm.
    pub height: f64,
}

impl Frame {
    fn at(&self, p: DVec2) -> (f32, f32) {
        (
            (p.x * self.px + self.inset - f64::from(self.start[0])) as f32,
            ((self.height - p.y) * self.px + self.inset - f64::from(self.start[1])) as f32,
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

/// A line of text on the page.
pub(crate) struct Line<'a> {
    pub text: &'a str,
    /// Where its baseline starts (or its middle or end is, as `align` says), page mm.
    pub at: DVec2,
    /// How tall its capitals are, and how wide its type is: hand lettering is no wider.
    pub height: f64,
    pub width: f64,
    pub angle: f64,
    pub align: Align,
    pub look: TextStyle,
    pub color: Rgb,
}

/// The hand that draws one picture.
pub(crate) struct Hand {
    style: SketchStyle,
    frame: Frame,
    /// All in white, for a dark ground.
    white_ink: bool,
    /// Which way lines leave each place they end at (into the line), to tell a corner from a
    /// line that another carries on.
    ends: HashMap<(i64, i64), Vec<DVec2>>,
    /// The heads of leaders and dimensions (arrows, dots, ticks' solids), as their outlines
    /// on the paper with their boxes: a line that ends on one stops there.
    heads: Vec<(drift_core::Bounds, Vec<DVec2>)>,
    /// The paper's tooth: how much graphite takes at each pixel of a tile, and the tile in
    /// each colour and strength (of [`STRENGTHS`]) drawn so far.
    tooth: Vec<u8>,
    tile: u32,
    tiles: HashMap<([u8; 3], u8), Pixmap>,
    /// How heavy its lines are beside the drawing's own.
    weights: super::raster::LineWeights,
}

/// The most a leader's or dimension's head is across (paper mm): a larger solid of an
/// annotation is something else (a flag, a filled frame).
const HEAD_MOST: f64 = 8.0;

impl Hand {
    pub fn new(style: SketchStyle, frame: Frame, d: &Drawing, white_ink: bool) -> Self {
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
        // An annotation's small solids are its heads. (A mask is paper behind text.)
        let mut heads = Vec::new();
        for it in &d.items {
            if it.layer != crate::output::ANNOTATION_LAYER {
                continue;
            }
            let drift_draft::page::Prim::Fill {
                rings, mask: false, ..
            } = &it.prim
            else {
                continue;
            };
            for ring in rings.iter().filter(|r| r.len() >= 3) {
                let ring: Vec<DVec2> = ring.iter().map(|p| *p * frame.paper).collect();
                let mut b = drift_core::Bounds::EMPTY;
                for p in &ring {
                    b.include(*p);
                }
                if (b.max - b.min).max_element() <= HEAD_MOST {
                    heads.push((b, ring));
                }
            }
        }
        let (tooth, tile) = if style.medium == Medium::Pencil || style.tone != Tone::Marker {
            tooth(frame.px)
        } else {
            (Vec::new(), 0)
        };
        Self {
            style,
            frame,
            white_ink,
            ends,
            heads,
            tooth,
            tile,
            tiles: HashMap::new(),
            weights: Default::default(),
        }
    }

    /// With its lines as heavy as `weights` make them. (Its lettering stays as it is.)
    pub fn weighted(mut self, weights: super::raster::LineWeights) -> Self {
        self.weights = weights;
        self
    }

    /// Whether another line carries on straight from the end at `p` of one that goes `into`
    /// itself from there.
    fn carried_on(&self, p: DVec2, into: DVec2) -> bool {
        self.ends
            .get(&key(p))
            .is_some_and(|v| v.iter().any(|d| d.dot(into) < -0.95))
    }

    /// Whether the end at `p` is on a leader's or a dimension's head: in its outline, or
    /// within a hair of it.
    fn on_head(&self, p: DVec2) -> bool {
        const NEAR: f64 = 0.15;
        self.heads.iter().any(|(b, ring)| {
            if p.x < b.min.x - NEAR
                || p.y < b.min.y - NEAR
                || p.x > b.max.x + NEAR
                || p.y > b.max.y + NEAR
            {
                return false;
            }
            let n = ring.len();
            let mut inside = false;
            for i in 0..n {
                let (a, c) = (ring[i], ring[(i + 1) % n]);
                // (Near an edge counts: a line stops at its arrow's tip or its base.)
                let ac = c - a;
                let t = ((p - a).dot(ac) / ac.length_squared().max(1e-12)).clamp(0.0, 1.0);
                if (a + ac * t).distance(p) <= NEAR {
                    return true;
                }
                if (a.y > p.y) != (c.y > p.y) && p.x < a.x + (p.y - a.y) * ac.x / ac.y {
                    inside = !inside;
                }
            }
            inside
        })
    }

    /// How far a stroke runs on past the end `p` it leaves going `into` itself. Not at all
    /// past an arrow or another head: a leader ends on what it points at.
    fn run_on(&self, p: DVec2, into: DVec2, last: f64, len: f64, seed: u32) -> f64 {
        if self.style.overshoot_mm() <= 0.0 || self.carried_on(p, into) || self.on_head(p) {
            return 0.0;
        }
        // (A curve hardly runs on: straight on from its end isn't where a hand would go.)
        let curve = if last < 1.0 && last < len - 1e-6 {
            0.15
        } else {
            1.0
        };
        (self.style.overshoot_mm() * curve * mix(0.5, 1.25, unit(7, 7, seed))).min(0.12 * len)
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
        // (What is hatching is told by the weight it has in the drawing, however heavy
        // the picture has it.)
        let fine = pen.width <= FINE;
        let pen = &Pen {
            width: self.weights.of(pen.width),
            ..*pen
        };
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
                (from, from + len + self.style.overshoot_mm().min(0.06 * len))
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
                self.lay(
                    pixmap,
                    &path,
                    self.line_colour(pen.color),
                    press,
                    self.style.medium,
                    FillRule::Winding,
                );
            }
            return;
        }
        let steps = (len / STEP).ceil().clamp(16.0, 20_000.0) as usize;
        let mut line = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let at = mix(from, to, i as f64 / steps as f64);
            let end = (at - from).min(to - at);
            let pressed = 1.0 + 0.22 * noise(at / 7.0, s.seed ^ 0xF0);
            let shape = match self.style.medium {
                Medium::Felt => 1.05 + 0.35 * (-end / 0.4).exp(),
                // Pressed at the ends, and lifted off just as it leaves.
                Medium::Pencil => {
                    (1.0 + 0.3 * (-end / 1.5).exp())
                        * mix(0.45, 1.0, smooth(end / 0.7_f64.min(len * 0.2)))
                }
            };
            line.push((s.at(at), (width * pressed * shape).max(0.8 / self.frame.px)));
        }
        if let Some(path) = self.ribbon(&line) {
            self.lay(
                pixmap,
                &path,
                self.line_colour(pen.color),
                press,
                self.style.medium,
                FillRule::Winding,
            );
        }
    }

    /// Wipe a stroke's way, `width` paper mm wide, back to `tones`.
    fn wipe(&self, pixmap: &mut Pixmap, s: &Stroke, width: f64, tones: &Pixmap) {
        let mut b = PathBuilder::new();
        for i in 0..=16 {
            let (x, y) = self.frame.at(s.at(s.length() * f64::from(i) / 16.0));
            if i == 0 {
                b.move_to(x, y);
            } else {
                b.line_to(x, y);
            }
        }
        let paint = super::raster::back_to(tones);
        let round = tiny_skia::Stroke {
            width: (width * self.frame.px) as f32,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..tiny_skia::Stroke::default()
        };
        if let Some(path) = b.finish() {
            pixmap.stroke_path(&path, &paint, &round, Transform::identity(), None);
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

    /// What the pen or pencil makes of a line's colour: graphite and ink aren't quite black.
    fn line_colour(&self, c: Rgb) -> Rgb {
        if self.white_ink {
            return c;
        }
        Rgb(match self.style.medium {
            Medium::Felt => c.0.map(|v| v.max(22)),
            Medium::Pencil => c.0.map(|v| (f64::from(v) * 0.8 + 46.0).min(255.0) as u8),
        })
    }

    /// Lay ink or pencil over a path: `much` of what it does at full strength.
    fn lay(
        &mut self,
        pixmap: &mut Pixmap,
        path: &tiny_skia::Path,
        c: Rgb,
        much: f64,
        with: Medium,
        rule: FillRule,
    ) {
        let (c, much) = if self.white_ink {
            (WHITE, much * off_paper(c).1)
        } else {
            (c, much)
        };
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        match with {
            Medium::Felt => {
                let [r, g, b] = c.0;
                let alpha = (much * 0.92 * 255.0).round() as u8;
                paint.set_color(Color::from_rgba8(r, g, b, alpha));
            }
            Medium::Pencil => {
                let rgb = c.0;
                // (The strength is in the tile, not the pattern's opacity: tiny-skia leaves
                // that out along antialiased edges, which is most of a thin stroke.)
                let strength = (much * STRENGTHS).round().clamp(1.0, STRENGTHS);
                let of = (rgb, strength as u8);
                let (tooth, side) = (&self.tooth, self.tile);
                if !self.tiles.contains_key(&of)
                    && let Some(mut p) = Pixmap::new(side, side)
                {
                    if self.tiles.len() >= MOST_TILES {
                        self.tiles.clear();
                    }
                    for (px, a) in p.pixels_mut().iter_mut().zip(tooth) {
                        let a = (f64::from(*a) * strength / STRENGTHS).round() as u8;
                        *px =
                            tiny_skia::ColorU8::from_rgba(rgb[0], rgb[1], rgb[2], a).premultiply();
                    }
                    self.tiles.insert(of, p);
                }
                let Some(tile) = self.tiles.get(&of) else {
                    return;
                };
                // (Laid from the whole picture's corner, whatever part this is.)
                let [x, y] = self.frame.start.map(|v| -((v % side) as f32));
                paint.shader = Pattern::new(
                    tile.as_ref(),
                    SpreadMode::Repeat,
                    FilterQuality::Nearest,
                    1.0,
                    Transform::from_translate(x, y),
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

    /// Fill an area in the style's tone. It hides what is under it, and is itself as clear
    /// as its colour is light: ink on the paper, not a patch of paper of its own.
    pub fn fill(&mut self, pixmap: &mut Pixmap, rings: &[Vec<DVec2>], c: Rgb) {
        let moved = self.wandered(rings);
        let Some(path) = self.path(&moved) else {
            return;
        };
        let area: f64 = (moved.iter())
            .map(|r| {
                let next = r.iter().cycle().skip(1);
                r.iter().zip(next).map(|(a, b)| a.perp_dot(*b)).sum::<f64>() / 2.0
            })
            .sum::<f64>()
            .abs();
        let (ink, dark) = off_paper(c);
        if dark <= 0.0 {
            self.erase(pixmap, rings);
            return;
        }
        if area < SMALL_FILL {
            let with = self.style.medium;
            let ink = self.line_colour(ink);
            self.lay(pixmap, &path, ink, dark, with, FillRule::EvenOdd);
            return;
        }
        self.erase(pixmap, rings);
        if self.style.tone == Tone::Water {
            self.water(pixmap, &moved, ink, dark);
            return;
        }
        let (with, flat, streak, apart, width, angle) = match self.style.tone {
            Tone::Marker => (Medium::Felt, 0.8, 0.22, 1.5, 1.1, 0.9),
            Tone::Lines => {
                let upright = std::f64::consts::FRAC_PI_2;
                (Medium::Pencil, 0.35, 0.8, 0.42, 0.2, upright)
            }
            Tone::Wash | Tone::Water => (Medium::Pencil, 0.75, 0.32, 0.9, 1.0, 0.7),
        };
        self.lay(pixmap, &path, ink, flat * dark, with, FillRule::EvenOdd);
        for [a, b] in shading(&moved, apart, width, angle, self.style.seed) {
            let w = |k: u32| width * mix(0.7, 1.2, unit(key(a).0, key(b).1, k));
            if let Some(path) = self.ribbon(&[(a, w(1)), (a.lerp(b, 0.5), w(2)), (b, w(3))]) {
                self.lay(pixmap, &path, ink, streak * dark, with, FillRule::Winding);
            }
        }
    }

    /// Lay watercolour over an area (rings in paper mm): thin where it ran out and strong
    /// where it settled, dark along the edge it dried back from, grainy with the paper.
    fn water(&self, pixmap: &mut Pixmap, rings: &[Vec<DVec2>], ink: Rgb, dark: f64) {
        let seed = self.style.seed;
        // A brush keeps to a line only so well.
        let stray = 0.12 + 0.45 * self.style.looseness;
        let brushed: Vec<Vec<DVec2>> = rings
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| {
                        let n = |k: u32| noise2(p.x / 6.0, p.y / 6.0, seed ^ k, None) * 2.0 - 1.0;
                        *p + DVec2::new(n(0x71), n(0x72)) * stray
                    })
                    .collect()
            })
            .collect();
        let Some(path) = self.path(&brushed) else {
            return;
        };
        let b = path.bounds();
        let (x0, y0) = (b.left().floor().max(0.0), b.top().floor().max(0.0));
        let (x1, y1) = (
            b.right().ceil().min(pixmap.width() as f32),
            b.bottom().ceil().min(pixmap.height() as f32),
        );
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(mut wet) = tiny_skia::Mask::new(w, h) else {
            return;
        };
        let to = Transform::from_translate(-x0, -y0);
        wet.fill_path(&path, FillRule::EvenOdd, true, to);
        let wet = wet.data();
        let (w, h) = (w as usize, h as usize);
        // How much paint is round each place: less by an edge.
        let round = blurred(wet, w, h, edge(self.frame.px));
        let (x0, y0) = (x0 as usize, y0 as usize);
        // Counted in the whole picture's pixels, so a part of it settles as all of it does:
        // where this starts, and how far that is into the area.
        let [u0, v0] = [
            x0 + self.frame.start[0] as usize,
            y0 + self.frame.start[1] as usize,
        ];
        let left = (f64::from(b.left()) + f64::from(self.frame.start[0])).floor();
        let into = u0 - (left.max(0.0) as usize).min(u0);
        let side = self.tile as usize;
        let across = pixmap.width() as usize;
        let ink = if self.white_ink { WHITE } else { ink };
        let rgb = ink.0.map(f64::from);
        // The slow changes, worked out every few pixels and along a row between them.
        const EVERY: usize = 8;
        let mm = |v: usize| v as f64 / self.frame.px;
        let settled = |x: usize, y: usize| {
            let (u, v) = (mm(x), mm(y));
            let slow = 0.65 * noise2(u / 26.0, v / 26.0, seed ^ 0x81, None)
                + 0.35 * noise2(u / 8.0, v / 8.0, seed ^ 0x82, None);
            // Where a second wash dried back over the first: strong on one side of a line.
            let bloom = noise2(u / 17.0, v / 17.0, seed ^ 0x83, None) - 0.55;
            let bloom = if bloom > 0.0 {
                (-bloom / 0.035).exp()
            } else {
                0.0
            };
            0.55 + 0.75 * slow + 0.16 * bloom
        };
        let pixels = pixmap.data_mut();
        let (first, skip) = (u0 - into % EVERY, into % EVERY);
        let mut row = vec![0.0; (w + skip) / EVERY + 2];
        for y in 0..h {
            let line = &wet[y * w..(y + 1) * w];
            if line.iter().all(|c| *c == 0) {
                continue;
            }
            for (i, s) in row.iter_mut().enumerate() {
                *s = settled(first + i * EVERY, v0 + y);
            }
            for (x, c) in line.iter().enumerate().filter(|(_, c)| **c > 0) {
                let i = x + skip;
                let t = (i % EVERY) as f64 / EVERY as f64;
                let settled = mix(row[i / EVERY], row[i / EVERY + 1], t);
                let edge = (2.0 * (1.0 - f64::from(round[y * w + x]) / 255.0)).min(1.0);
                let grain =
                    f64::from(self.tooth[((v0 + y) % side) * side + (u0 + x) % side]) / 255.0;
                let much = settled * (0.86 + 0.55 * edge * edge) * (0.78 + 0.28 * grain);
                let a = (dark * 0.92 * much).min(1.0) * f64::from(*c) / 255.0;
                let at = ((y0 + y) * across + x0 + x) * 4;
                let px = &mut pixels[at..at + 4];
                for (v, ink) in px.iter_mut().zip([rgb[0], rgb[1], rgb[2], 255.0]) {
                    *v = (ink * a + f64::from(*v) * (1.0 - a)).round() as u8;
                }
                // (Rounded, a colour mustn't pass its alpha: these are premultiplied.)
                let most = px[3];
                px[..3].iter_mut().for_each(|v| *v = (*v).min(most));
            }
        }
    }

    /// Letter a line of text in capitals; or, given `clear` (page mm, and the picture's
    /// tones), only wipe that far round where its strokes go, back to the tones. `false` (and nothing done) when it has a character there
    /// is no hand-drawn letter for.
    pub fn letter(
        &mut self,
        pixmap: &mut Pixmap,
        l: &Line<'_>,
        clear: Option<(f64, &Pixmap)>,
    ) -> bool {
        if !self.style.lettering {
            return false;
        }
        let Some((letters, wide)) = super::lettering::line(l.text) else {
            return false;
        };
        let (at, height, width) = (
            l.at * self.frame.paper,
            l.height * self.frame.paper,
            l.width * self.frame.paper,
        );
        let up = height / super::lettering::TALL;
        let across = if wide > 0.0 { up.min(width / wide) } else { up };
        let shift = match l.align {
            Align::Left => 0.0,
            Align::Center => wide * across / 2.0,
            Align::Right => wide * across,
        };
        let slant = if l.look.italic { 0.2 } else { 0.0 };
        let heavy = if l.look.bold { 1.6 } else { 1.0 };
        let pen = Pen::new((height * 0.085).clamp(0.15, 0.6) * heavy).with_color(l.color);
        let turn = DVec2::from_angle(l.angle);
        for (i, letter) in letters.iter().enumerate() {
            // Each sits a little off the line.
            let off = |k: i64| {
                (unit(key(at).0 + i as i64, key(at).1 + k, self.style.seed) - 0.5)
                    * height
                    * (0.02 + 0.08 * self.style.looseness)
            };
            let off = DVec2::new(off(1), off(2));
            for stroke in letter {
                let pts = stroke
                    .iter()
                    .map(|p| {
                        let q = DVec2::new(p.x * across + slant * p.y * up - shift, p.y * up);
                        at + turn.rotate(q + off)
                    })
                    .collect();
                if let Some(s) = Stroke::new(pts, &self.style, 0, false) {
                    if let Some((round, tones)) = clear {
                        self.wipe(
                            pixmap,
                            &s,
                            pen.width * 1.4 + 2.0 * round * self.frame.paper,
                            tones,
                        );
                    } else {
                        self.ink(pixmap, &s, 0.0, s.length(), &pen, 1.0);
                    }
                }
            }
        }
        true
    }
}

/// How far in from its edge paint pools, in pixels at `px` to the mm.
fn edge(px: f64) -> usize {
    ((0.55 * px).round() as usize).max(1)
}

/// How far off what is drawn can change a pixel's color, at `px` pixels to the mm.
pub(super) fn reach(px: f64) -> u32 {
    edge(px) as u32 + 1
}

/// A mask blurred by a box `r` pixels each way; past its edges is dry.
fn blurred(mask: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let box_width = (2 * r + 1) as u32;
    let mut rows = vec![0_u8; mask.len()];
    for (from, to) in mask.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
        let mut sum: u32 = from.iter().take(r).map(|v| u32::from(*v)).sum();
        for x in 0..w {
            sum += from.get(x + r).map_or(0, |v| u32::from(*v));
            to[x] = (sum / box_width) as u8;
            if x >= r {
                sum -= u32::from(from[x - r]);
            }
        }
    }
    let mut out = vec![0_u8; mask.len()];
    let mut sums = vec![0_u32; w];
    for row in rows.chunks_exact(w).take(r) {
        for (s, v) in sums.iter_mut().zip(row) {
            *s += u32::from(*v);
        }
    }
    for y in 0..h {
        if y + r < h {
            for (s, v) in sums.iter_mut().zip(&rows[(y + r) * w..]) {
                *s += u32::from(*v);
            }
        }
        for (o, s) in out[y * w..(y + 1) * w].iter_mut().zip(&sums) {
            *o = (*s / box_width) as u8;
        }
        if y >= r {
            for (s, v) in sums.iter_mut().zip(&rows[(y - r) * w..]) {
                *s -= u32::from(*v);
            }
        }
    }
    out
}

/// A colour as Drift puts it on white paper, taken off it again: the strongest ink that
/// makes it, and how much of that ink (0 to 1). On white it is the same colour; on anything
/// else, or on nothing, it is ink and not a patch of white.
pub(super) fn off_paper(c: Rgb) -> (Rgb, f64) {
    let least = c.0.iter().copied().min().unwrap_or(0);
    let much = 1.0 - f64::from(least) / 255.0;
    if much <= 0.0 {
        return (c, 0.0);
    }
    let ink = (c.0).map(|v| (255.0 - (255.0 - f64::from(v)) / much).round() as u8);
    (Rgb(ink), much)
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

    /// A leader runs on past its free end, as a hand's line does, and never past its arrow:
    /// it stops on what it points at. A solid too big to be a head doesn't stop it.
    #[test]
    fn a_line_does_not_run_on_past_its_arrow() {
        use drift_draft::page::{Item, Pen, Prim};
        let item = |prim: Prim| Item {
            layer: crate::output::ANNOTATION_LAYER.into(),
            pen: Pen::new(0.25),
            prim,
            clip: None,
            hatch: false,
            group: None,
        };
        let v = DVec2::new;
        let solid = |ring: Vec<DVec2>| Prim::Fill {
            rings: vec![ring],
            triangles: Vec::new(),
            mask: false,
        };
        let (tail, tip) = (v(20.0, 30.0), v(90.0, 30.0));
        let mut d = Drawing::new(v(200.0, 100.0));
        d.items.push(item(Prim::Polyline {
            points: vec![tail, tip],
            closed: false,
        }));
        // Its arrow, the tip on the line's end.
        d.items
            .push(item(solid(vec![tip, v(86.0, 31.0), v(86.0, 29.0)])));
        // Another leader ending on its arrow's base, and a big solid with a line into it.
        let base = v(86.0, 60.0);
        d.items.push(item(solid(vec![
            v(90.0, 60.0),
            v(86.0, 61.0),
            v(86.0, 59.0),
        ])));
        let flag: Vec<DVec2> = vec![
            v(150.0, 20.0),
            v(180.0, 20.0),
            v(180.0, 50.0),
            v(150.0, 50.0),
        ];
        d.items.push(item(solid(flag)));
        let style = SketchStyle {
            overshoot: 1.0,
            ..SketchStyle::default()
        }
        .across(200.0);
        let frame = Frame {
            paper: 1.0,
            px: 4.0,
            inset: 0.0,
            start: [0; 2],
            height: 100.0,
        };
        let hand = Hand::new(style, frame, &d, false);
        // (`into`: the way the line goes from that end into itself.)
        let past = |p: DVec2, into: f64| hand.run_on(p, v(into, 0.0), 70.0, 70.0, 7);
        assert!(past(tail, 1.0) > 0.0, "its free end runs on");
        assert_eq!(past(tip, -1.0), 0.0, "not past the arrow's tip");
        assert_eq!(past(base, -1.0), 0.0, "nor through its base");
        assert!(past(v(150.0, 35.0), -1.0) > 0.0, "a big solid is no head");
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
    fn a_colour_off_the_paper_is_the_same_on_it() {
        for c in [[150, 160, 172], [0, 0, 0], [240, 230, 200], [255, 255, 255]] {
            let (ink, much) = off_paper(Rgb(c));
            for (v, i) in c.iter().zip(ink.0) {
                let on = 255.0 - (255.0 - f64::from(i)) * much;
                assert!((on - f64::from(*v)).abs() < 1.0, "{c:?}: {on}");
            }
        }
        assert_eq!(off_paper(Rgb([255; 3])).1, 0.0, "white is nothing");
    }

    #[test]
    fn a_blur_keeps_the_middle_and_thins_the_edge() {
        let (w, h) = (40, 30);
        let b = blurred(&vec![255; w * h], w, h, 3);
        assert_eq!(b[15 * w + 20], 255);
        assert!((130..160).contains(&b[15 * w]), "{}", b[15 * w]);
        assert!((130..160).contains(&b[29 * w + 20]), "{}", b[29 * w + 20]);
        // Wider than the mask is no matter.
        assert_eq!(blurred(&[255; 6], 3, 2, 9).len(), 6);
    }

    #[test]
    fn an_overshoot_kept_in_millimetres_is_read_as_its_share() {
        // (As it was kept while it was 0 to 5 mm on paper.)
        let old = SketchStyle::from_pref("felt,wash,1,0.100,2.00").unwrap();
        assert!((old.overshoot - 0.4).abs() < 1e-9, "{}", old.overshoot);
        let new = SketchStyle::from_pref("felt,wash,1,0.100,40%").unwrap();
        assert!(new.looks_like(&old));
        assert!(new.looks_like(&SketchStyle::PRAIRIE));
        // A share of the picture: nothing until there is one, then by its size.
        assert_eq!(new.overshoot_mm(), 0.0);
        assert!((new.across(400.0).overshoot_mm() - 2.0).abs() < 1e-9);
        assert!(new.across(400.0).looks_like(&new));
    }

    #[test]
    fn a_look_is_kept_as_text() {
        for (_, _, style) in SketchStyle::PRESETS {
            assert_eq!(SketchStyle::from_pref(&style.to_pref()), Some(style));
        }
        for bad in [
            "",
            "felt",
            "felt,wash,1,x,1",
            "felt,wash,1,NaN,1",
            "ink,wash,1,0,1",
        ] {
            assert_eq!(SketchStyle::from_pref(bad), None, "{bad}");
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
