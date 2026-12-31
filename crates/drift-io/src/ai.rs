//! Adobe Illustrator's own file format in its PostScript form, which Illustrator 3 to 8
//! saved and every Illustrator since opens as a native document: real layers (their names,
//! colours, and hidden, locked and non-printing states) holding real paths and point text,
//! not a picture of them.
//!
//! [`write`] makes one from a [`Drawing`]: a layer for each of the drawing's layers, bottom
//! first, curves that meet joined into one path, arcs and circles as Bézier curves (an eighth
//! of a turn a piece at most, so they are true to within a few millionths of their radius and
//! come back into Drift as arcs), a fill and its outline as one filled and stroked path (a
//! compound path where it has holes), a layer's hatching on a layer of its
//! own under it (`Walls - HATCH` under `Walls`), a hatch as one path filled with a pattern
//! swatch where its page has it whole ([`crate::ai_swatches`]), copies of blocks and the
//! drawing's groups as groups under their names ([`crate::ai_groups`]), a sheet's views cut to
//! their frames (masked only where something still reaches past one), and text as point text. Lengths are true: a millimetre on the page is a
//! millimetre in Illustrator (what is larger than an artboard is on its large canvas).
//!
//! [`read`] brings one in as [`Artwork`]: files from Illustrator 8 and earlier, and the same
//! format as other programs export it (Rhino, CorelDRAW, CAD and GIS tools). Illustrator 9 and
//! later save a PDF with this inside it, packed or not: [`crate::pdf_import`] takes it out
//! where the PDF has no drawing of its own, and it is read here all the same
//! ([`read_private`]).
// Reads files from anywhere: bad input is an error or is skipped, never a panic
// (tests/import_robustness.rs). Tests may unwrap.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::borrow::Cow;
use std::f64::consts::{FRAC_PI_4, TAU};
use std::fmt::Write as _;
use std::rc::Rc;

use drift_core::{Bounds, DVec2, Rgb, TextAlign};
use drift_draft::page::{
    Align, CAP_HEIGHT, Drawing, Group, HatchPrim, Item, Pen, Prim, dash_pattern, text_width,
};
use drift_geom::regions::Edge;

use crate::ai_swatches::{Definition, Swatch, Swatches, definition, painted};
use crate::ai_text::Stories;
use crate::clip::{Clip, FillRule, clip_painted, shows_text};
use crate::dxf_import::{FILL_TOO_LARGE, TEXT_NO_SIZE, TOO_LARGE};
use crate::svg::{Piece, chains, dashed, pieces, stretches};
use crate::vector::{Artwork, LayerFlags, Painted, Seg, Stroke, Subpath, Text};

/// Points (Illustrator's unit) in a millimetre.
const PT: f64 = 72.0 / 25.4;

/// The longest piece of an arc written as one Bézier curve: an eighth of a turn, which is
/// within 4.3 millionths of the radius (a quarter, as Illustrator draws its own circles, is
/// out by 270, more than [`crate::vector`] takes for an arc).
const ARC_STEP: f64 = FRAC_PI_4;

/// The most points across an artboard is, and Illustrator's whole canvas. On its large canvas
/// (Illustrator 2020 on) each is drawn at a tenth.
const ARTBOARD: f64 = 8640.0;
const CANVAS: f64 = 16383.0;

/// The furthest from its zero that anything is drawn, in points: some 350 km, a hundred
/// thousand times as far as Illustrator can.
pub(crate) const FAR: f64 = 1e9;

/// A font's reach over and under the baseline, in ems, where the font itself isn't known
/// (Helvetica's).
const ASCENT: f64 = 0.718;
const DESCENT: f64 = -0.207;

/// What a layer's hatching is on: the layer's name and this.
pub const HATCH_LAYER: &str = " - HATCH";

/// The thinnest a line is written (mm).
pub(crate) const THINNEST: f64 = 0.05;

/// More rings than this in one fill and they are written the way round they are (the fill
/// says which rule it is by).
const ORIENTED: usize = 400;

/// Whether `bytes` are an Illustrator file in its PostScript form (not the PDF kind).
pub fn is_postscript(bytes: &[u8]) -> bool {
    bytes.starts_with(b"%!PS-Adobe")
        && bytes.get(..bytes.len().min(4096)).is_some_and(|head| {
            find(head, b"Adobe Illustrator").is_some() || find(head, b"%AI").is_some()
        })
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

/// Whether something can be drawn at a point (points).
fn near(p: DVec2) -> bool {
    p.x.abs() <= FAR && p.y.abs() <= FAR
}

pub(crate) fn num(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

/// What Windows-1252 has at 128 to 159 (0 where it has nothing).
const C1: [char; 32] = [
    '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0', '‘',
    '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
];

/// The glyphs of Windows-1252 from 128 on, by the names fonts know them by.
const HIGH: &str = "Euro .notdef quotesinglbase florin quotedblbase ellipsis dagger daggerdbl \
    circumflex perthousand Scaron guilsinglleft OE .notdef Zcaron .notdef .notdef quoteleft \
    quoteright quotedblleft quotedblright bullet endash emdash tilde trademark scaron \
    guilsinglright oe .notdef zcaron Ydieresis space exclamdown cent sterling currency yen \
    brokenbar section dieresis copyright ordfeminine guillemotleft logicalnot hyphen registered \
    macron degree plusminus twosuperior threesuperior acute mu paragraph periodcentered cedilla \
    onesuperior ordmasculine guillemotright onequarter onehalf threequarters questiondown Agrave \
    Aacute Acircumflex Atilde Adieresis Aring AE Ccedilla Egrave Eacute Ecircumflex Edieresis \
    Igrave Iacute Icircumflex Idieresis Eth Ntilde Ograve Oacute Ocircumflex Otilde Odieresis \
    multiply Oslash Ugrave Uacute Ucircumflex Udieresis Yacute Thorn germandbls agrave aacute \
    acircumflex atilde adieresis aring ae ccedilla egrave eacute ecircumflex edieresis igrave \
    iacute icircumflex idieresis eth ntilde ograve oacute ocircumflex otilde odieresis divide \
    oslash ugrave uacute ucircumflex udieresis yacute thorn ydieresis";

/// The encoding the file's strings are in, as its setup gives it: Windows-1252.
fn encoding() -> String {
    let mut out = String::from("39/quotesingle 96/grave 128");
    for (k, name) in HIGH.split_whitespace().enumerate() {
        if k > 0 && k % 8 == 0 {
            out.push('\n');
        }
        out.push('/');
        out.push_str(name);
    }
    out
}

/// What stands in for a character Windows-1252 lacks: feet and inches, diameters, fractions.
fn stand_in(c: char) -> &'static str {
    match c {
        '′' => "'",
        '″' => "\"",
        '−' | '‐' | '‑' => "-",
        '⌀' | '∅' => "Ø",
        'Σ' => "S",
        '⁄' => "/",
        '≈' => "~",
        '≤' => "<=",
        '≥' => ">=",
        '→' => "->",
        '⅛' => "1/8",
        '⅜' => "3/8",
        '⅝' => "5/8",
        '⅞' => "7/8",
        '⅓' => "1/3",
        '⅔' => "2/3",
        '\u{2007}' | '\u{2009}' | '\u{202F}' => " ",
        _ => "?",
    }
}

/// `s` in the characters Windows-1252 has.
fn in_1252(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii() || (0xA0..=0xFF).contains(&u32::from(c)) || C1.contains(&c) {
            out.push(c);
            continue;
        }
        let instead = stand_in(c);
        // (5⅜ is 5 3/8, not 53/8.)
        if instead.len() == 3 && out.ends_with(|p: char| p.is_ascii_digit()) {
            out.push(' ');
        }
        out.push_str(instead);
    }
    out
}

/// A PostScript string in Windows-1252, with what needs it escaped.
pub(crate) fn string(s: &str) -> String {
    let mut out = String::from("(");
    for c in in_1252(s).chars() {
        match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(c),
            c if (0xA0..=0xFF).contains(&u32::from(c)) => {
                let _ = write!(out, "\\{:03o}", u32::from(c));
            }
            c => match C1.iter().position(|x| *x == c && c != '\0') {
                Some(k) => {
                    let _ = write!(out, "\\{:03o}", 0x80 + k);
                }
                None => out.push('?'),
            },
        }
    }
    out.push(')');
    out
}

pub(crate) fn rgb(c: Rgb) -> String {
    let [r, g, b] = c.0.map(|v| num(f64::from(v) / 255.0));
    format!("{r} {g} {b}")
}

/// The Bézier curves of an arc of `centre + u cos t + v sin t`, from `t0` over `sweep`.
pub(crate) fn arc_cubics(
    centre: DVec2,
    u: DVec2,
    v: DVec2,
    t0: f64,
    sweep: f64,
) -> Vec<[DVec2; 3]> {
    let n = (sweep.abs() / ARC_STEP - 1e-9).ceil().max(1.0);
    let step = sweep / n;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |t: f64| centre + u * t.cos() + v * t.sin();
    let along = |t: f64| v * t.cos() - u * t.sin();
    (0..n as usize)
        .map(|i| {
            let a = t0 + step * i as f64;
            let b = a + step;
            [at(a) + along(a) * k, at(b) - along(b) * k, at(b)]
        })
        .collect()
}

/// The centre of a circular arc from `a` to `b`, radius `r`, turning by `sweep`.
fn arc_centre(a: DVec2, b: DVec2, r: f64, sweep: f64) -> Option<DVec2> {
    let chord = b - a;
    let len = chord.length();
    if len < 1e-12 {
        return None;
    }
    let left = DVec2::new(-chord.y, chord.x) / len;
    Some((a + b) / 2.0 + left * (r * (sweep / 2.0).cos() * sweep.signum()))
}

/// What a path is made of, in page mm.
#[derive(Clone, Copy)]
enum Step {
    Line(DVec2),
    Cubic(DVec2, DVec2, DVec2),
}

/// A joined run of pieces as lines and curves.
fn steps(start: DVec2, path: &[Piece]) -> Vec<Step> {
    let mut out = Vec::new();
    let mut from = start;
    for piece in path {
        let to = piece.end();
        match *piece {
            Piece::Line(p) => out.push(Step::Line(p)),
            Piece::Cubic(c1, c2, p) => out.push(Step::Cubic(c1, c2, p)),
            Piece::Arc(r, sweep, p) => match arc_centre(from, p, r, sweep) {
                Some(c) => {
                    let d = from - c;
                    let t0 = d.y.atan2(d.x);
                    let (u, v) = (DVec2::X * r, DVec2::Y * r);
                    out.extend(
                        arc_cubics(c, u, v, t0, sweep)
                            .into_iter()
                            .map(|[a, b, e]| Step::Cubic(a, b, e)),
                    );
                    // (Exactly where the next piece starts.)
                    if let Some(Step::Cubic(_, _, e)) = out.last_mut() {
                        *e = p;
                    }
                }
                None => out.push(Step::Line(p)),
            },
            Piece::Ellipse(rx, ry, rot, sweep, p) => {
                // In the ellipse's own frame, scaled to a unit circle, it is a circular arc.
                let (sin, cos) = rot.sin_cos();
                let (ux, uy) = (DVec2::new(cos, sin), DVec2::new(-sin, cos));
                let unit = |q: DVec2| DVec2::new(q.dot(ux) / rx, q.dot(uy) / ry);
                let (a, b) = (unit(from), unit(p));
                match arc_centre(a, b, 1.0, sweep).filter(|_| rx > 1e-12 && ry > 1e-12) {
                    Some(c) => {
                        let d = a - c;
                        let centre = ux * (c.x * rx) + uy * (c.y * ry);
                        out.extend(
                            arc_cubics(centre, ux * rx, uy * ry, d.y.atan2(d.x), sweep)
                                .into_iter()
                                .map(|[a, b, e]| Step::Cubic(a, b, e)),
                        );
                        if let Some(Step::Cubic(_, _, e)) = out.last_mut() {
                            *e = p;
                        }
                    }
                    None => out.push(Step::Line(p)),
                }
            }
        }
        from = to;
    }
    out
}

/// The boundary of an area, back to its start.
fn ring_steps(edges: &[Edge]) -> Vec<Step> {
    let mut out = Vec::new();
    for edge in edges {
        match *edge {
            Edge::Line { b, .. } => out.push(Step::Line(b)),
            Edge::Arc {
                center,
                radius,
                start,
                sweep,
            } => out.extend(
                arc_cubics(center, DVec2::X * radius, DVec2::Y * radius, start, sweep)
                    .into_iter()
                    .map(|[a, b, e]| Step::Cubic(a, b, e)),
            ),
        }
    }
    // (Exactly where it starts.)
    if let (Some(first), Some(Step::Line(e) | Step::Cubic(_, _, e))) =
        (edges.first(), out.last_mut())
    {
        *e = first.start();
    }
    out
}

/// A whole circle or ellipse, from angle 0 anticlockwise, back to its start.
fn round(centre: DVec2, u: DVec2, v: DVec2, t0: f64) -> (DVec2, Vec<Step>) {
    let start = centre + u * t0.cos() + v * t0.sin();
    let mut out: Vec<Step> = arc_cubics(centre, u, v, t0, TAU)
        .into_iter()
        .map(|[a, b, e]| Step::Cubic(a, b, e))
        .collect();
    if let Some(Step::Cubic(_, _, e)) = out.last_mut() {
        *e = start;
    }
    (start, out)
}

/// Twice a ring's area: positive when it runs anticlockwise.
fn area2(ring: &[DVec2]) -> f64 {
    let mut sum = 0.0;
    let mut prev = match ring.last() {
        Some(p) => *p,
        None => return 0.0,
    };
    for p in ring {
        sum += prev.x * p.y - p.x * prev.y;
        prev = *p;
    }
    sum
}

fn inside(ring: &[DVec2], p: DVec2) -> bool {
    let mut hit = false;
    let mut a = match ring.last() {
        Some(a) => *a,
        None => return false,
    };
    for &b in ring {
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            hit = !hit;
        }
        a = b;
    }
    hit
}

/// A fill's rings turned so that holes run against what they are cut from: the area filled
/// is then the same by the winding rule as by the even–odd one it was made with, for programs
/// that don't heed which the file says.
fn oriented(rings: &[Vec<DVec2>]) -> Vec<Vec<DVec2>> {
    let mut out: Vec<Vec<DVec2>> = rings.iter().filter(|r| r.len() >= 3).cloned().collect();
    if out.len() < 2 || out.len() > ORIENTED {
        return out;
    }
    let depth: Vec<usize> = (0..out.len())
        .map(|i| {
            let Some(p) = out.get(i).and_then(|r| r.first()).copied() else {
                return 0;
            };
            out.iter()
                .enumerate()
                .filter(|(j, r)| *j != i && inside(r, p))
                .count()
        })
        .collect();
    for (ring, depth) in out.iter_mut().zip(depth) {
        if (area2(ring) > 0.0) != depth.is_multiple_of(2) {
            ring.reverse();
        }
    }
    out
}

struct Writer<'a> {
    out: String,
    /// Points in a millimetre, and how many places a point's numbers are written to.
    pt: f64,
    places: usize,
    /// How many things were too far off to write.
    left_out: usize,
    lts: f64,
    font: Option<&'a drift_draft::font::DrawingFont>,
    /// The stroke and fill last set, so each is written only when it changes.
    stroke: String,
    fill: String,
    fonts: Vec<String>,
    swatches: Swatches,
    /// The view's frame what is written now is masked by.
    window: Option<Bounds>,
    /// The mask every item of the group being written has, whatever its own would be.
    group_mask: Option<Option<Bounds>>,
}

/// How far past its view's frame something may reach and still need no mask (page mm): a
/// sheet's items are cut to their frames to within the output's tolerance.
const IN_FRAME: f64 = 4.0 * drift_draft::crop::EDGE;

/// How far a fill's edge and its outline may lie apart and be one shape's (page mm): a fill's
/// edge is its outline's curves flattened.
const SAME_EDGE: f64 = 0.02;

/// The most point-to-edge comparisons made to tell whether an outline is a fill's.
const EDGE_WORK: usize = 8_000_000;

/// The frame `item` has to be masked by: none where it lies within it already, as what a
/// sheet's views show does once it is cut to them. Illustrator then has plain paths, not a
/// clipping group for every view on every layer.
fn mask_of(item: &Item) -> Option<Bounds> {
    let clip = item.clip?;
    let b = item.bounds();
    let within = b.is_empty()
        || (b.min.x >= clip.min.x - IN_FRAME
            && b.min.y >= clip.min.y - IN_FRAME
            && b.max.x <= clip.max.x + IN_FRAME
            && b.max.y <= clip.max.y + IN_FRAME);
    (!within).then_some(clip)
}

/// Where a step ends.
fn end_of(step: &Step) -> DVec2 {
    match *step {
        Step::Line(p) | Step::Cubic(_, _, p) => p,
    }
}

/// A path as points along it, each curve in as many pieces as keep them within a quarter of
/// [`SAME_EDGE`] of it.
fn flattened(start: DVec2, steps: &[Step]) -> Vec<DVec2> {
    let mut out = vec![start];
    let mut from = start;
    for step in steps {
        match *step {
            Step::Line(p) => out.push(p),
            Step::Cubic(a, b, p) => {
                // How far the handles stand off the chord bounds how far the curve does.
                let chord = p - from;
                let len = chord.length();
                let off = |q: DVec2| {
                    if len > 0.0 {
                        (q - from).perp_dot(chord).abs() / len
                    } else {
                        q.distance(from)
                    }
                };
                let pieces = (3.0 * off(a).max(off(b)) / SAME_EDGE).sqrt().ceil();
                let n = if pieces.is_finite() {
                    pieces.clamp(1.0, 256.0) as u32
                } else {
                    1
                };
                for k in 1..=n {
                    let t = f64::from(k) / f64::from(n);
                    let u = 1.0 - t;
                    out.push(
                        from * (u * u * u)
                            + a * (3.0 * u * u * t)
                            + b * (3.0 * u * t * t)
                            + p * (t * t * t),
                    );
                }
            }
        }
        from = end_of(step);
    }
    out
}

/// A path run the other way.
fn reversed_steps(start: DVec2, steps: &[Step]) -> (DVec2, Vec<Step>) {
    let mut from = Vec::with_capacity(steps.len());
    let mut at = start;
    for step in steps {
        from.push(at);
        at = end_of(step);
    }
    let back = steps
        .iter()
        .zip(&from)
        .rev()
        .map(|(step, to)| match *step {
            Step::Line(_) => Step::Line(*to),
            Step::Cubic(a, b, _) => Step::Cubic(b, a, *to),
        })
        .collect();
    (at, back)
}

/// Whether every one of `points` is within [`SAME_EDGE`] of the closed line through `line`.
fn all_on(points: &[DVec2], line: &[DVec2]) -> bool {
    let near_line = |p: DVec2| {
        let mut prev = match line.last() {
            Some(q) => *q,
            None => return false,
        };
        for &q in line {
            let d = q - prev;
            let len2 = d.length_squared();
            let t = if len2 > 0.0 {
                ((p - prev).dot(d) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if (prev + d * t).distance(p) <= SAME_EDGE {
                return true;
            }
            prev = q;
        }
        false
    };
    points.iter().all(|p| near_line(*p))
}

fn bounds_of(points: &[DVec2]) -> Bounds {
    let mut b = Bounds::EMPTY;
    points.iter().for_each(|p| b.include(*p));
    b
}

fn overlap(a: &Bounds, b: &Bounds) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && a.min.x < b.max.x
        && a.max.x > b.min.x
        && a.min.y < b.max.y
        && a.max.y > b.min.y
}

/// A circle, a whole ellipse or a closed polyline as a closed path.
fn whole_shape(prim: &Prim) -> Option<(DVec2, Vec<Step>)> {
    match prim {
        Prim::Polyline {
            points,
            closed: true,
        } => {
            let (first, rest) = points.split_first()?;
            let mut steps: Vec<Step> = rest.iter().map(|p| Step::Line(*p)).collect();
            steps.push(Step::Line(*first));
            Some((*first, steps))
        }
        Prim::Circle { center, radius } | Prim::Arc { center, radius, .. } => {
            Some(round(*center, DVec2::X * *radius, DVec2::Y * *radius, 0.0))
        }
        Prim::Ellipse {
            center,
            major,
            minor,
            start,
            ..
        } => {
            let len = major.length();
            (len >= 1e-12).then(|| {
                let v = DVec2::new(-major.y, major.x) / len * *minor;
                round(*center, *major, v, *start)
            })
        }
        _ => None,
    }
}

/// What [`Writer::items`] writes, in order: a stroked path (joined from the curves that
/// meet), or an item as it is.
enum Op<'a> {
    Path {
        start: DVec2,
        steps: Vec<Step>,
        pen: Pen,
        mask: Option<Bounds>,
        /// Points along it, and their box, where it is closed: what a fill is matched by.
        closed: Option<(Vec<DVec2>, Bounds)>,
        /// Written already, as its fill's outline.
        taken: bool,
    },
    Item(&'a Item, Option<Bounds>),
}

impl Writer<'_> {
    fn forget(&mut self) {
        self.stroke.clear();
        self.fill.clear();
    }

    fn set_stroke(&mut self, pen: &Pen) {
        let dashes: Vec<String> = dash_pattern(pen.line_type)
            .iter()
            .map(|v| num(v * self.lts * self.pt))
            .collect();
        let offset = if dashes.is_empty() {
            0.0
        } else {
            pen.dash_offset * self.pt
        };
        let state = format!(
            "0 R\n{} XA\n1 J 1 j {} w 10 M [{}]{} d\n",
            rgb(pen.color),
            num(pen.width.max(THINNEST) * self.pt),
            dashes.join(" "),
            num(offset)
        );
        if state != self.stroke {
            self.out.push_str(&state);
            self.stroke = state;
        }
    }

    fn set_fill(&mut self, color: Rgb) {
        // (Drift's fills are by the even-odd rule. Not every program heeds this: see `oriented`.)
        let state = format!("0 O\n1 XR\n{} Xa\n", rgb(color));
        if state != self.fill {
            self.out.push_str(&state);
            self.fill = state;
        }
    }

    /// Whether something with these points can be written. If not it is left out and counted:
    /// Illustrator reads nothing after a number it can't read, and doesn't say so.
    fn can_draw(&mut self, mut points: impl Iterator<Item = DVec2>) -> bool {
        let can = points.all(|p| near(p * self.pt));
        self.left_out += usize::from(!can);
        can
    }

    /// A point, to a third of a millionth of a millimetre: at four places a large circle's
    /// pieces no longer close a whole turn when read back.
    fn point(&mut self, p: DVec2) {
        let coord = |v: f64| {
            let s = format!("{:.*}", self.places, v * self.pt);
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s == "-0" {
                "0".to_owned()
            } else {
                s.to_owned()
            }
        };
        let _ = write!(self.out, "{} {} ", coord(p.x), coord(p.y));
    }

    /// The same for a path.
    fn can_draw_path(&mut self, start: DVec2, steps: &[Step]) -> bool {
        let points = steps.iter().flat_map(|step| match *step {
            Step::Line(p) => [p; 3],
            Step::Cubic(a, b, p) => [a, b, p],
        });
        self.can_draw(std::iter::once(start).chain(points))
    }

    /// A path's points, without what paints it.
    fn outline(&mut self, start: DVec2, steps: &[Step]) {
        self.point(start);
        self.out.push_str("m\n");
        for step in steps {
            match *step {
                Step::Line(p) => {
                    self.point(p);
                    self.out.push_str("L\n");
                }
                Step::Cubic(a, b, p) => {
                    self.point(a);
                    self.point(b);
                    self.point(p);
                    self.out.push_str("C\n");
                }
            }
        }
    }

    /// A stroked path, closed where it comes back to its start.
    fn stroked(&mut self, start: DVec2, steps: &[Step], pen: &Pen) {
        if steps.is_empty() || !self.can_draw_path(start, steps) {
            return;
        }
        self.set_stroke(pen);
        self.outline(start, steps);
        let end = match steps.last() {
            Some(Step::Line(p) | Step::Cubic(_, _, p)) => *p,
            None => start,
        };
        let closed = steps.len() > 1 && end.distance(start) < 1e-4;
        self.out.push_str(if closed { "s\n" } else { "S\n" });
    }

    fn filled(&mut self, rings: &[Vec<DVec2>], color: Rgb) {
        if !self.can_draw(rings.iter().flatten().copied()) {
            return;
        }
        let rings = oriented(rings);
        if rings.is_empty() {
            return;
        }
        self.set_fill(color);
        let compound = rings.len() > 1;
        if compound {
            self.out.push_str("*u\n");
        }
        for ring in &rings {
            let Some((first, rest)) = ring.split_first() else {
                continue;
            };
            let mut steps: Vec<Step> = rest.iter().map(|p| Step::Line(*p)).collect();
            if rest.last().is_some_and(|p| p.distance(*first) > 1e-9) {
                steps.push(Step::Line(*first));
            }
            self.outline(*first, &steps);
            self.out.push_str("f\n");
        }
        if compound {
            self.out.push_str("*U\n");
        }
    }

    /// A hatch as one path filled with its pattern's swatch. False: its pattern isn't one tile
    /// repeated, and it is to be drawn as lines.
    fn hatched(&mut self, hatch: &HatchPrim, pen: &Pen) -> bool {
        let Some((pattern, placement)) = &hatch.pattern else {
            return false;
        };
        let Some((name, size)) = self.swatches.of(pattern, placement.scale, pen, self.pt) else {
            return false;
        };
        let origin = placement.origin * self.pt;
        if !(placement.angle.is_finite() && near(origin)) {
            return false;
        }
        let state = format!(
            "0 O\n1 XR\n{}\n",
            painted(name, size, placement.angle, origin)
        );
        // (Holes run against what they are cut from: see `oriented`.)
        let region = &hatch.region;
        let rings: Vec<(DVec2, Vec<Step>)> = std::iter::once(&region.outer)
            .chain(&region.holes)
            .filter_map(|l| Some((l.edges.first()?.start(), ring_steps(&l.edges))))
            .collect();
        if !rings
            .iter()
            .all(|(start, steps)| self.can_draw_path(*start, steps))
        {
            return true;
        }
        if state != self.fill {
            self.out.push_str(&state);
            self.fill = state;
        }
        let compound = rings.len() > 1;
        if compound {
            self.out.push_str("*u\n");
        }
        for (start, steps) in &rings {
            self.outline(*start, steps);
            self.out.push_str("f\n");
        }
        if compound {
            self.out.push_str("*U\n");
        }
        true
    }

    fn item(&mut self, item: &Item) {
        let pen = &item.pen;
        match &item.prim {
            Prim::Polyline { points, closed } => {
                let Some((first, rest)) = points.split_first() else {
                    return;
                };
                let mut steps: Vec<Step> = rest.iter().map(|p| Step::Line(*p)).collect();
                if *closed {
                    steps.push(Step::Line(*first));
                }
                self.stroked(*first, &steps, pen);
            }
            Prim::Circle { center, radius } => {
                let (start, steps) = round(*center, DVec2::X * *radius, DVec2::Y * *radius, 0.0);
                self.stroked(start, &steps, pen);
            }
            Prim::Arc { center, radius, .. } => {
                // (Only a whole turn comes here: the rest are pieces.)
                let (start, steps) = round(*center, DVec2::X * *radius, DVec2::Y * *radius, 0.0);
                self.stroked(start, &steps, pen);
            }
            Prim::Ellipse {
                center,
                major,
                minor,
                start,
                ..
            } => {
                let len = major.length();
                if len < 1e-12 {
                    return;
                }
                let v = DVec2::new(-major.y, major.x) / len * *minor;
                let (from, steps) = round(*center, *major, v, *start);
                self.stroked(from, &steps, pen);
            }
            Prim::Fill { rings, mask, .. } => {
                let color = if *mask {
                    Rgb([255, 255, 255])
                } else {
                    pen.color
                };
                self.filled(rings, color);
            }
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font: sketch,
            } => {
                if text.is_empty() || !self.can_draw([*at, DVec2::new(*height, *angle)].into_iter())
                {
                    return;
                }
                let cap = match sketch {
                    Some(f) => height / drift_draft::outline::em_size(f, *height),
                    None => self
                        .font
                        .map_or(CAP_HEIGHT, |f| f.face(style.bold).cap_ratio()),
                };
                let em = height / cap;
                let name = font_name(sketch.as_ref(), self.font, style.bold, style.italic);
                if !self.fonts.contains(&name) {
                    self.fonts.push(name.clone());
                }
                let (sin, cos) = angle.sin_cos();
                let _ = writeln!(
                    self.out,
                    "0 To\n{} {} {} {} {} {} 0 Tp\nTP\n0 Tr",
                    num(cos),
                    num(sin),
                    num(-sin),
                    num(cos),
                    num(at.x * self.pt),
                    num(at.y * self.pt)
                );
                // (Inside a text object the fill is its own.)
                self.fill.clear();
                self.set_fill(pen.color);
                // The font, its size, and how far it reaches over and under the baseline.
                let size = em * self.pt;
                let _ = writeln!(
                    self.out,
                    "/_{name} {} {} {} Tf",
                    num(size),
                    num(size * ASCENT),
                    num(size * DESCENT)
                );
                let _ = writeln!(
                    self.out,
                    "0 Ts\n100 100 Tz\n{} Tt\n1 TA\n{} 0 Tl\n{} Ta",
                    num(style.tracking * 1000.0),
                    num(size * 1.2),
                    match align {
                        Align::Left => 0,
                        Align::Center => 1,
                        Align::Right => 2,
                    }
                );
                let _ = writeln!(self.out, "{} Tx\nTO", string(text));
                self.fill.clear();
            }
            Prim::Hatch(hatch) => {
                if self.hatched(hatch, pen) {
                    return;
                }
                for part in item.hatch_parts(hatch) {
                    self.part(&part);
                }
            }
            // (A picture isn't written into an Illustrator file yet: left out, as DXF and
            // DWG leave it.)
            Prim::Line(..) | Prim::Bezier { .. } | Prim::Insert { .. } | Prim::Picture(_) => {}
        }
    }

    /// What is seen through a view's frame is masked by it, from here on (`None`: no longer).
    fn window(&mut self, window: Option<Bounds>) {
        if window == self.window {
            return;
        }
        if self.window.is_some() {
            self.out.push_str("Q\n");
        }
        if let Some(c) = window {
            self.out.push_str("q\n");
            let corners = [
                DVec2::new(c.max.x, c.min.y),
                c.max,
                DVec2::new(c.min.x, c.max.y),
                c.min,
            ];
            self.outline(c.min, &corners.map(Step::Line));
            self.out.push_str("h\nW\nn\n");
        }
        self.forget();
        self.window = window;
    }

    /// The frame `item` is masked by here.
    fn mask(&self, item: &Item) -> Option<Bounds> {
        self.group_mask.unwrap_or_else(|| mask_of(item))
    }

    /// Strokes of one pen, those that meet joined, as paths to write.
    fn chained<'a>(
        run: &mut Vec<(DVec2, Vec<Piece>)>,
        pen: &Pen,
        mask: Option<Bounds>,
        ops: &mut Vec<Op<'a>>,
    ) {
        for (start, path) in chains(&std::mem::take(run)) {
            let steps = steps(start, &path);
            let end = steps.last().map_or(start, end_of);
            let closed = (steps.len() > 1 && end.distance(start) < 1e-4).then(|| {
                let points = flattened(start, &steps);
                let bounds = bounds_of(&points);
                (points, bounds)
            });
            ops.push(Op::Path {
                start,
                steps,
                pen: *pen,
                mask,
                closed,
                taken: false,
            });
        }
    }

    /// Items one after the other: curves that meet joined into paths, and a fill written
    /// with its outline as one filled and stroked path where it has one, as a shape drawn in
    /// Illustrator is.
    fn items(&mut self, items: &[&Item]) {
        let mut ops: Vec<Op> = Vec::new();
        let mut run: Vec<(DVec2, Vec<Piece>)> = Vec::new();
        let mut run_of: Option<(Pen, Option<Bounds>)> = None;
        for item in items {
            let piece = open_pieces(&item.prim);
            let mask = self.mask(item);
            if let Some((pen, m)) = run_of
                && (pen != item.pen || mask != m || piece.is_none())
            {
                run_of = None;
                Self::chained(&mut run, &pen, m, &mut ops);
            }
            match piece {
                // A dashed stroke is a path of its own, starting its dashes afresh (#346).
                Some((start, path)) if dashed(&item.pen) => ops.push(Op::Path {
                    start,
                    steps: steps(start, &path),
                    pen: item.pen,
                    mask,
                    closed: None,
                    taken: false,
                }),
                // (One that can't be drawn doesn't take those it meets with it.)
                Some((start, path)) => {
                    if self.can_draw_path(start, &steps(start, &path)) {
                        run.push((start, path));
                        run_of = Some((item.pen, mask));
                    }
                }
                None => match whole_shape(&item.prim) {
                    // A circle, an ellipse or a closed polyline: a closed path a fill may
                    // be the inside of.
                    Some((start, steps)) => {
                        let points = flattened(start, &steps);
                        let bounds = bounds_of(&points);
                        ops.push(Op::Path {
                            start,
                            steps,
                            pen: item.pen,
                            mask,
                            closed: (!dashed(&item.pen)).then_some((points, bounds)),
                            taken: false,
                        });
                    }
                    None => ops.push(Op::Item(item, mask)),
                },
            }
        }
        if let Some((pen, m)) = run_of {
            Self::chained(&mut run, &pen, m, &mut ops);
        }
        for k in 0..ops.len() {
            let (item, mask) = match ops.get(k) {
                Some(Op::Path {
                    start,
                    steps,
                    pen,
                    mask,
                    taken: false,
                    ..
                }) => {
                    let (start, steps, pen, mask) = (*start, steps.clone(), *pen, *mask);
                    self.window(mask);
                    self.stroked(start, &steps, &pen);
                    continue;
                }
                Some(Op::Item(item, mask)) => (*item, *mask),
                _ => continue,
            };
            self.window(mask);
            if let Prim::Fill {
                rings, mask: false, ..
            } = &item.prim
                && let Some(outlines) = Self::outlines_of(rings, mask, k, &ops)
            {
                self.shape(&outlines, &mut ops, item.pen.color);
                continue;
            }
            self.item(item);
        }
    }

    /// The outlines of a fill among what is written after it: for each of its `rings`, the
    /// closed path along it and whether that runs the ring's way round. `None` where a ring
    /// has no outline, the outlines are of different pens, or another fill between the fill
    /// and an outline lies over it (the two are then apart in the drawing's order).
    fn outlines_of(
        rings: &[Vec<DVec2>],
        mask: Option<Bounds>,
        at: usize,
        ops: &[Op],
    ) -> Option<Vec<(usize, bool)>> {
        let rings = oriented(rings);
        if rings.is_empty() {
            return None;
        }
        let area = bounds_of(&rings.concat());
        let mut found: Vec<(usize, bool)> = Vec::new();
        let mut work = 0;
        let mut the_pen: Option<Pen> = None;
        for ring in &rings {
            let ring_box = bounds_of(ring);
            let mut hit = None;
            for (k, op) in ops.iter().enumerate().skip(at + 1) {
                match op {
                    // A fill over this one, before the outline: they aren't one shape.
                    Op::Item(other, _)
                        if matches!(other.prim, Prim::Fill { .. } | Prim::Hatch(_))
                            && overlap(&other.bounds(), &area) =>
                    {
                        break;
                    }
                    Op::Path {
                        pen,
                        mask: m,
                        closed: Some((points, bounds)),
                        taken: false,
                        ..
                    } if *m == mask
                        && !found.iter().any(|(j, _)| *j == k)
                        && (bounds.min - ring_box.min).abs().max_element() <= SAME_EDGE
                        && (bounds.max - ring_box.max).abs().max_element() <= SAME_EDGE =>
                    {
                        work += 2 * points.len() * ring.len();
                        if work > EDGE_WORK {
                            return None;
                        }
                        if all_on(ring, points) && all_on(points, ring) {
                            if the_pen.is_some_and(|p| p != *pen) {
                                return None;
                            }
                            the_pen = Some(*pen);
                            hit = Some((k, (area2(points) > 0.0) == (area2(ring) > 0.0)));
                            break;
                        }
                    }
                    _ => {}
                }
            }
            found.push(hit?);
        }
        Some(found)
    }

    /// A fill and its outlines as one path, filled and stroked: a compound path where the
    /// fill has holes, each running against what it is cut from.
    fn shape(&mut self, outlines: &[(usize, bool)], ops: &mut [Op], color: Rgb) {
        let mut paths = Vec::new();
        let mut stroke = None;
        for (k, same_way) in outlines {
            if let Some(Op::Path {
                start,
                steps,
                pen,
                taken,
                ..
            }) = ops.get_mut(*k)
            {
                *taken = true;
                stroke = Some(*pen);
                paths.push(if *same_way {
                    (*start, steps.clone())
                } else {
                    reversed_steps(*start, steps)
                });
            }
        }
        let Some(pen) = stroke else {
            return;
        };
        self.set_fill(color);
        self.set_stroke(&pen);
        let compound = paths.len() > 1;
        if compound {
            self.out.push_str("*u\n");
        }
        for (start, steps) in &paths {
            self.outline(*start, steps);
            self.out.push_str("b\n");
        }
        if compound {
            self.out.push_str("*U\n");
        }
    }

    /// The items of a block copy or a group (all seen through one window) as a group.
    fn group(&mut self, group: &Group, items: &[&Item]) {
        // (Masked as one, if anything in it reaches past the frame.)
        let mask = items.iter().find_map(|i| mask_of(i));
        self.window(mask);
        let before = self.out.len();
        self.out.push_str("u\n");
        self.forget();
        let empty = self.out.len();
        self.group_mask = Some(mask);
        self.items(items);
        self.group_mask = None;
        self.forget();
        if self.out.len() == empty {
            // (Only what an Illustrator file leaves out.)
            self.out.truncate(before);
            return;
        }
        self.out.push_str("U\n");
        // Its name, as Illustrator 10 and later keep an object's: a comment to other programs.
        if !group.name().is_empty() {
            let _ = writeln!(
                self.out,
                "%_/ArtDictionary :\n%_/XMLUID : ({}) ; (AI10_ArtUID) ,\n%_;\n%_",
                crate::svg::layer_id(group.name())
            );
        }
    }

    /// One item, whatever it is.
    fn part(&mut self, item: &Item) {
        match open_pieces(&item.prim) {
            Some((start, path)) => self.stroked(start, &steps(start, &path), &item.pen),
            None => self.item(item),
        }
    }
}

/// [`pieces`], but a whole turn written as an arc is drawn as the circle it is.
fn open_pieces(prim: &Prim) -> Option<(DVec2, Vec<Piece>)> {
    match prim {
        Prim::Arc { sweep, .. } if *sweep >= TAU - 1e-9 => None,
        _ => pieces(prim),
    }
}

/// A font's PostScript name in another style: `ArialMT` in bold is `Arial-BoldMT`.
fn styled(name: &str, bold: bool, italic: bool) -> String {
    if !bold && !italic {
        return name.to_owned();
    }
    let (stem, foundry) = match name.strip_suffix("MT") {
        Some(stem) => (stem, "MT"),
        None => (name, ""),
    };
    let (family, style) = stem.split_once('-').unwrap_or((stem, ""));
    let slant = if style.contains("Oblique") {
        "Oblique"
    } else {
        "Italic"
    };
    let slanted = style.contains(slant);
    let weight = style.replace(slant, "");
    let weight = match (bold, weight.as_str()) {
        (true, w) if !w.contains("Bold") => "Bold",
        (_, "Regular" | "Roman") => "",
        (_, w) => w,
    };
    let slant = if italic || slanted { slant } else { "" };
    format!("{family}-{weight}{slant}{foundry}")
}

/// The PostScript name Illustrator looks a font up by. A name it doesn't find is shown in
/// another font, at other widths, so the standard look's Liberation Sans, which few computers
/// have, goes out as Arial, and Drift's own fixed-width font as Courier New: both are on every
/// computer Illustrator runs on, and their letters are as wide.
fn font_name(
    sketch: Option<&drift_core::TextFont>,
    drawing: Option<&drift_draft::font::DrawingFont>,
    bold: bool,
    italic: bool,
) -> String {
    use drift_core::TextFont;
    use drift_draft::{font::postscript_name, outline};
    const STANDARD: &str = "ArialMT";
    let (name, bold) = match sketch {
        Some(TextFont::Mono) => (Some("CourierNewPSMT".to_owned()), bold),
        // (Not on this computer: what it is set in here isn't it.)
        Some(TextFont::System(f)) if outline::font_known(f) != Some(true) => {
            (Some(f.clone()), bold)
        }
        Some(f) => match outline::face_of(f, bold) {
            Some((data, index)) => (postscript_name(&data, index), false),
            None => (
                outline::face_of(f, false).and_then(|(data, index)| postscript_name(&data, index)),
                bold,
            ),
        },
        None => match drawing {
            // (Without a bold face, bold is set in the regular one.)
            Some(d) => (d.face(bold).postscript_name(), false),
            None => (None, bold),
        },
    };
    let name: String = name
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_graphic() && !"()<>[]{}/%".contains(*c))
        .collect();
    let name = match name.as_str() {
        "" | "LiberationSans" => STANDARD.to_owned(),
        "LiberationSans-Bold" => styled(STANDARD, true, false),
        _ => name,
    };
    styled(&name, bold, italic)
}

/// A drawing as an Illustrator file, and what to say of it. An error if Illustrator has no room
/// for one so large.
pub fn write(d: &Drawing) -> Result<(Vec<u8>, Option<String>), String> {
    let d = &d.exploded();
    // What an artboard doesn't hold is drawn at a tenth, on the large canvas.
    let across = d.size.max_element() * PT;
    let large = if across > ARTBOARD + 1e-6 { 10.0 } else { 1.0 };
    if !(near(d.size * PT) && across <= CANVAS * large) {
        return Err(
            "it is too large for Illustrator, which has room for 189 ft (57.7 m): export part of \
             it, or a sheet"
                .into(),
        );
    }
    let pt = PT / large;
    let mut notes = Vec::new();
    if across > ARTBOARD * large + 1e-6 {
        notes.push(
            "It is larger than an artboard can be (100 ft, 30.48 m): all of it is there, but it \
             reaches past the artboard"
                .to_owned(),
        );
    }
    let mut w = Writer {
        out: String::new(),
        pt,
        places: if large > 1.0 { 7 } else { 6 },
        left_out: 0,
        lts: d.line_type_scale,
        font: d.font.as_deref(),
        stroke: String::new(),
        fill: String::new(),
        fonts: Vec::new(),
        swatches: Swatches::default(),
        window: None,
        group_mask: None,
    };
    // A layer's hatching goes on a layer of its own just under it, so linework and hatches
    // are shown, locked and picked apart in Illustrator.
    let mut groups: Vec<(String, &str, Vec<&Item>)> = Vec::new();
    for (layer, items) in stretches(d).into_iter().flatten() {
        let (hatching, rest): (Vec<&Item>, Vec<&Item>) = items.into_iter().partition(|i| i.hatch);
        if !hatching.is_empty() {
            groups.push((format!("{layer}{HATCH_LAYER}"), layer, hatching));
        }
        if !rest.is_empty() {
            groups.push((layer.to_owned(), layer, rest));
        }
    }
    let mut layers = 0;
    for (name, layer, items) in groups {
        layers += 1;
        let color = d
            .layers
            .iter()
            .find(|l| l.name == layer)
            .map_or(Rgb([79, 128, 255]), |l| l.color);
        let [r, g, b] = color.0;
        let _ = writeln!(
            w.out,
            "%AI5_BeginLayer\n1 1 1 1 0 0 -1 {r} {g} {b} Lb\n{} Ln\n0 A",
            string(&name)
        );
        w.forget();
        // (What is seen through a frame that is nowhere isn't seen.)
        let (items, nowhere): (Vec<&Item>, Vec<&Item>) = items
            .into_iter()
            .partition(|i| i.clip.is_none_or(|c| near(c.min * pt) && near(c.max * pt)));
        w.left_out += nowhere.len();
        for (group, items) in crate::ai_groups::runs(&items) {
            match group {
                Some(group) => w.group(group, &items),
                None => w.items(&items),
            }
        }
        w.window(None);
        w.out.push_str("LB\n%AI5_EndLayer--\n");
    }
    let (width, height) = (d.size.x * pt, d.size.y * pt);
    let title = d.sheet.as_ref().map_or("Drift drawing".to_owned(), |s| {
        format!("{} {}", s.label, s.title)
    });
    let mut head = String::new();
    let _ = writeln!(head, "%!PS-Adobe-3.0 ");
    let _ = writeln!(head, "%%Creator: Adobe Illustrator(R) 7.0");
    let _ = writeln!(head, "%%For: (Drift) ()");
    let _ = writeln!(head, "%%Title: {}", string(title.trim()));
    let _ = writeln!(
        head,
        "%%BoundingBox: 0 0 {} {}",
        width.ceil() as i64,
        height.ceil() as i64
    );
    let _ = writeln!(
        head,
        "%%HiResBoundingBox: 0 0 {} {}",
        num(width),
        num(height)
    );
    let _ = writeln!(head, "%%DocumentProcessColors: Cyan Magenta Yellow Black");
    if !w.fonts.is_empty() {
        let _ = writeln!(head, "%%DocumentFonts: {}", w.fonts.join("\n%%+ "));
    }
    let _ = writeln!(head, "%AI5_FileFormat 3");
    let _ = writeln!(head, "%AI3_ColorUsage: Color");
    // Illustrator puts the artboard's left edge half its width, rounded up to a point, left of
    // this, and its top half its height, rounded up, over it: this puts its corner at zero.
    let half = |v: f64| ((v * 1e4).round() / 2e4).ceil();
    let _ = writeln!(
        head,
        "%AI3_TemplateBox: {0} {1} {0} {1}",
        num(half(width)),
        num(height - half(height))
    );
    let _ = writeln!(head, "%AI3_TileBox: 0 0 {} {}", num(width), num(height));
    let _ = writeln!(head, "%AI3_DocumentPreview: None");
    let _ = writeln!(head, "%AI5_ArtSize: {} {}", num(width), num(height));
    if large > 1.0 {
        let _ = writeln!(head, "%AI24_LargeCanvasScale: {large}");
    }
    let _ = writeln!(head, "%AI5_RulerUnits: 1");
    let _ = writeln!(head, "%AI5_NumLayers: {layers}");
    let _ = writeln!(head, "%%EndComments");
    let _ = writeln!(head, "%%BeginProlog\n%%EndProlog");
    let _ = writeln!(head, "%%BeginSetup");
    // The fonts the text is in, each under the name the text asks for it by (`_name`), in the
    // encoding the strings are in.
    if !w.fonts.is_empty() {
        for name in &w.fonts {
            let _ = writeln!(head, "%%IncludeFont: {name}");
        }
        let pairs = encoding();
        let _ = writeln!(head, "[{pairs}\nTE");
        for name in &w.fonts {
            let _ = writeln!(head, "%AI3_BeginEncoding: _{name} {name}");
            let _ = writeln!(head, "[{pairs}\n/_{name}/{name} 0 0 0 TZ");
            let _ = writeln!(head, "%AI3_EndEncoding TrueType");
        }
    }
    head.push_str(&w.swatches.setup());
    let _ = writeln!(head, "%%EndSetup");
    head.push_str(&w.out);
    head.push_str("%%PageTrailer\ngsave annotatepage grestore showpage\n%%Trailer\n%%EOF\n");
    match w.left_out {
        0 => {}
        1 => notes.push("1 thing was left out: it is too far off to draw".into()),
        n => notes.push(format!(
            "{n} things were left out: they are too far off to draw"
        )),
    }
    let note = (!notes.is_empty()).then(|| notes.join(". "));
    Ok((head.replace('\n', "\r\n").into_bytes(), note))
}

// ---------------------------------------------------------------------------------------
// Reading.

/// The most layers one file brings in.
const MAX_LAYERS: usize = 500;

/// The most a packed file is unpacked to.
pub(crate) const UNPACKED: usize = 512 << 20;

/// What is left out of a file, as [`Artwork::skipped`] calls it.
pub(crate) const MASKS: &str = "clipping masks Drift can't apply (what they hide comes in whole)";
pub(crate) const HIDDEN: &str = "hidden objects";
pub(crate) const IMAGES: &str = "images";
pub(crate) const UNREAD_TEXT: &str = "texts Drift can't read";

/// What stands in for a gradient or a pattern, and what to say of the pattern.
const GREY: Rgb = Rgb([128, 128, 128]);
pub(crate) const PATTERNS: &str = "Patterns that aren't Drift's hatches, or are mirrored or \
                                   stretched, come in as a flat grey";

/// The most pattern swatches read from one file.
const MAX_SWATCHES: usize = 2000;

/// What an operator is given.
#[derive(Clone, Debug)]
enum Val {
    Num(f64),
    Str(Vec<u8>),
    /// A name, without its slash.
    Name(String),
    Array(Vec<f64>),
}

/// A colour as the file gives it.
pub(crate) fn gray(g: f64) -> Rgb {
    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb([v, v, v])
}

pub(crate) fn rgb_of(c: &[f64]) -> Rgb {
    let v = |k: usize| (c.get(k).copied().unwrap_or(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb([v(0), v(1), v(2)])
}

pub(crate) fn cmyk(c: &[f64]) -> Rgb {
    let v = |k: usize| c.get(k).copied().unwrap_or(0.0).clamp(0.0, 1.0);
    let k = v(3);
    rgb_of(&[
        (1.0 - v(0)) * (1.0 - k),
        (1.0 - v(1)) * (1.0 - k),
        (1.0 - v(2)) * (1.0 - k),
    ])
}

/// A colour at a tint: 0 is all of it, 1 is white.
fn tinted(c: Rgb, tint: f64) -> Rgb {
    let t = tint.clamp(0.0, 1.0);
    Rgb(c
        .0
        .map(|v| (f64::from(v) + (255.0 - f64::from(v)) * t).round() as u8))
}

/// Text as the file's bytes give it: UTF-8 where it is that, otherwise Windows-1252.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes
            .iter()
            .map(|b| match b {
                0x80..=0x9F => C1
                    .get(usize::from(b - 0x80))
                    .copied()
                    .filter(|c| *c != '\0')
                    .unwrap_or('?'),
                _ => char::from(*b),
            })
            .collect(),
    }
}

/// A text object being read.
#[derive(Default)]
struct TextRun {
    matrix: [f64; 6],
    size: f64,
    leading: Option<f64>,
    align: TextAlign,
    lines: Vec<String>,
}

/// The text object last read, while another may carry its line on: Illustrator writes a text
/// frame as a group (`u` … `U`) of objects, a new one wherever the spacing changes.
#[derive(Clone, Copy)]
struct Tail {
    /// The group it is in.
    group: usize,
    /// Where it starts, and the furthest from there the next can (points).
    at: DVec2,
    reach: f64,
}

/// A compound path being gathered.
struct Compound {
    subpaths: Vec<Subpath>,
    fill: bool,
    stroke: bool,
    /// Its last path was filled, or stroked, with a gradient.
    gradient: Gradient,
    /// It is a clipping mask.
    mask: bool,
}

/// A clip group (`q` … `Q`): what is in it shows only inside its mask. Illustrator 8 (and
/// [`write`]) puts the mask first in the group and later versions last, so what the groups
/// hold is clipped once the whole file is read.
struct ClipGroup {
    /// The group it is in.
    outer: Option<usize>,
    masks: Vec<Rc<Clip>>,
    /// The masks that are painted too: filled under what is in the group and stroked over it,
    /// and not clipped by themselves.
    painted: Vec<Painted>,
    /// How many paths there were when it began, how many layers it is in, and how many groups
    /// of any kind.
    paths: usize,
    layers: usize,
    groups: usize,
}

/// What a gradient paints: a path's fill, or (Illustrator CS6 on) its stroke.
#[derive(Clone, Copy, Default)]
struct Gradient {
    fill: bool,
    stroke: bool,
}

/// A frame of text the artwork refers to (`/AI11Text`): which text document, story and frame.
#[derive(Clone, Copy, Default)]
struct FrameRef {
    document: usize,
    frame: usize,
}

struct Reader {
    art: Artwork,
    stack: Vec<Val>,
    /// The layers being read, innermost last (one not yet named has only its flags), and
    /// the name for what is in none.
    layers: Vec<(Option<String>, LayerFlags)>,
    loose: String,
    /// The layer names taken, and the number the next of each name gets.
    taken: std::collections::HashSet<String>,
    numbered: std::collections::HashMap<String, usize>,
    path: Option<Subpath>,
    compound: Option<Compound>,
    /// The path being drawn is a clipping mask, or the text that comes next is.
    clip_next: bool,
    text_mask: bool,
    /// Which of a path's rings are holes.
    fill_rule: FillRule,
    /// The file's clip groups, and those being read, innermost last.
    clip_groups: Vec<ClipGroup>,
    clipping: Vec<usize>,
    /// The clip group each path and each text is in, so far as [`Reader::settle`] has got.
    path_groups: Vec<Option<usize>>,
    text_groups: Vec<Option<usize>>,
    gradient: Gradient,
    /// What is drawn now is hidden by itself, and so is one of the groups it is in: how it was
    /// for each when it began.
    hidden: bool,
    hidden_in: Vec<bool>,
    fill: Rgb,
    /// The swatch that fills, if one does (`fill` is then what stands in for it).
    swatch: Option<Swatch>,
    /// The swatches the file defines, by name.
    swatches: std::collections::HashMap<String, Definition>,
    stroke: Rgb,
    opacity: f64,
    width: f64,
    dashes: Vec<f64>,
    text: Option<TextRun>,
    tail: Option<Tail>,
    /// The groups being read, innermost last, by number, and how many there have been.
    groups: Vec<usize>,
    grouped: usize,
    /// Extra space after each character.
    char_space: f64,
    font_size: f64,
    /// The font's letters are all as wide, by its name.
    fixed_width: bool,
    leading: Option<f64>,
    align: TextAlign,
    /// The file's text documents (Illustrator CS on), the frame of one being referred to, and
    /// the corner of the canvas they are placed from.
    stories: [Option<Stories>; 2],
    frame: Option<FrameRef>,
    corner: DVec2,
    /// A placed document has been counted as an image.
    placed: bool,
    done: bool,
}

impl Reader {
    fn nums(&mut self, n: usize) -> Option<Vec<f64>> {
        let at = self.stack.len().checked_sub(n)?;
        let out: Option<Vec<f64>> = self
            .stack
            .get(at..)?
            .iter()
            .map(|v| match v {
                Val::Num(n) => Some(*n),
                _ => None,
            })
            .collect();
        if out.is_some() {
            self.stack.truncate(at);
        }
        out
    }

    fn one(&mut self) -> Option<f64> {
        self.nums(1).and_then(|v| v.first().copied())
    }

    fn point(&mut self) -> Option<DVec2> {
        let v = self.nums(2)?;
        Some(DVec2::new(*v.first()?, *v.get(1)?))
    }

    /// The layer what is drawn now goes on.
    fn layer(&mut self) -> String {
        match self.layers.last() {
            None => {
                let name = self.loose.clone();
                self.art.layer(&name)
            }
            Some((Some(name), _)) => name.clone(),
            // (A layer with no name of its own.)
            Some((None, _)) => self.name_layer("Layer"),
        }
    }

    /// Give the layer being read its name, told apart from one the file already has, and
    /// add it to the artwork's.
    fn name_layer(&mut self, wanted: &str) -> String {
        // A file with more layers than any drawing has: the rest share the last one.
        if self.art.layers.len() >= MAX_LAYERS
            && let Some(last) = self.art.layers.last().cloned()
        {
            self.art.note(format!(
                "The file has more than {MAX_LAYERS} layers: the rest come in on the last of them"
            ));
            if let Some((slot, _)) = self.layers.last_mut() {
                *slot = Some(last.clone());
            }
            return last;
        }
        let wanted = if wanted.trim().is_empty() {
            "Layer"
        } else {
            wanted.trim()
        };
        let mut name = wanted.to_owned();
        let n = self.numbered.entry(wanted.to_owned()).or_insert(2);
        while self.taken.contains(&name) {
            name = format!("{wanted} ({n})");
            *n += 1;
        }
        self.taken.insert(name.clone());
        self.art.layers.push(name.clone());
        if let Some((slot, flags)) = self.layers.last_mut() {
            *slot = Some(name.clone());
            self.art.layer_flags.insert(name.clone(), *flags);
        }
        name
    }

    /// Whether what is drawn now is hidden, though its layer isn't.
    fn is_hidden(&self) -> bool {
        self.hidden || self.hidden_in.contains(&true)
    }

    /// Whether what is drawn now is hidden, and so left out, as it is from a PDF.
    fn left_hidden(&mut self) -> bool {
        let hidden = self.is_hidden();
        if hidden {
            self.art.skip(HIDDEN);
        }
        hidden
    }

    fn painted(&mut self, subpaths: Vec<Subpath>, fill: bool, stroke: bool) {
        if subpaths.is_empty() || !(fill || stroke) || self.left_hidden() {
            return;
        }
        let layer = self.layer();
        let fill_color = if self.gradient.fill && fill {
            self.art.note(
                "Gradient fills come in as a flat grey: Drift's fills are one colour".to_owned(),
            );
            GREY
        } else {
            self.fill
        };
        let stroke_color = if self.gradient.stroke && stroke {
            self.art
                .note("Gradient strokes come in as a flat grey: Drift's lines are one colour");
            GREY
        } else {
            self.stroke
        };
        self.art.paths.push(Painted {
            layer,
            subpaths,
            stroke: stroke.then(|| Stroke {
                color: stroke_color,
                width: self.width,
                dashes: self.dashes.clone(),
            }),
            fill: fill.then_some(fill_color),
            swatch: self
                .swatch
                .clone()
                .filter(|_| fill && !self.gradient.fill)
                .map(Box::new),
            fill_rule: self.fill_rule,
            fill_opacity: self.opacity,
        });
    }

    /// What was drawn since a clip group last began or ended is in the one being read.
    fn settle(&mut self) {
        let group = self.clipping.last().copied();
        self.path_groups.resize(self.art.paths.len(), group);
        self.text_groups.resize(self.art.texts.len(), group);
    }

    fn begin_clip_group(&mut self) {
        self.settle();
        // (A line of text isn't carried on from one clip group into another.)
        self.tail = None;
        self.clip_groups.push(ClipGroup {
            outer: self.clipping.last().copied(),
            masks: Vec::new(),
            painted: Vec::new(),
            paths: self.art.paths.len(),
            layers: self.layers.len(),
            groups: self.hidden_in.len(),
        });
        self.clipping.push(self.clip_groups.len() - 1);
        self.hidden_in.push(self.hidden);
    }

    fn end_clip_group(&mut self) {
        self.settle();
        self.tail = None;
        self.clip_next = false;
        self.text_mask = false;
        let Some(group) = self
            .clipping
            .pop()
            .and_then(|k| self.clip_groups.get_mut(k))
        else {
            return;
        };
        // (With any group in it that was never closed.)
        self.hidden_in.truncate(group.groups);
        let outer = group.outer;
        let mut under = group.paths;
        for mut mask in std::mem::take(&mut group.painted) {
            let stroke = mask.stroke.take();
            if mask.fill.is_some() {
                self.art.paths.insert(under, mask.clone());
                self.path_groups.insert(under, outer);
                under += 1;
            }
            if stroke.is_some() {
                self.art.paths.push(Painted {
                    stroke,
                    fill: None,
                    ..mask
                });
                self.path_groups.push(outer);
            }
        }
    }

    /// A path is the mask of the clip group being read. One that is hidden hides nothing.
    fn mask(&mut self, subpaths: Vec<Subpath>, fill: bool, stroke: bool) {
        if self.is_hidden() {
            return;
        }
        let clip = Clip::by_rule(&subpaths, self.fill_rule);
        let (Some(clip), Some(group)) = (clip, self.clipping.last().copied()) else {
            self.art.skip(MASKS);
            return;
        };
        let before = self.art.paths.len();
        self.painted(subpaths, fill, stroke);
        let painted = self.art.paths.split_off(before);
        if let Some(group) = self.clip_groups.get_mut(group) {
            group.masks.push(Rc::new(clip));
            group.painted.extend(painted);
        }
    }

    /// Leave out, and count, what is drawn further off than anything can be.
    fn leave_out_far(&mut self) {
        // (A clip group never closed ends with the file.)
        while !self.clipping.is_empty() {
            self.end_clip_group();
        }
        self.settle();
        let (mut lines, mut fills, mut texts) = (0, 0, 0);
        let mut groups = std::mem::take(&mut self.path_groups).into_iter();
        self.art.paths.retain(|p| {
            let group = groups.next().flatten();
            let keep = p.subpaths.iter().all(|s| {
                near(s.start)
                    && s.segs.iter().all(|g| match *g {
                        Seg::Line(p) => near(p),
                        Seg::Cubic(a, b, p) => near(a) && near(b) && near(p),
                    })
            });
            match (keep, p.fill) {
                (true, _) => self.path_groups.push(group),
                (false, Some(_)) => fills += 1,
                (false, None) => lines += 1,
            }
            keep
        });
        let mut groups = std::mem::take(&mut self.text_groups).into_iter();
        self.art.texts.retain(|t| {
            let group = groups.next().flatten();
            let keep = near(t.at) && t.size <= FAR;
            if keep {
                self.text_groups.push(group);
            } else {
                texts += 1;
            }
            keep
        });
        for (what, n) in [
            (TOO_LARGE, lines),
            (FILL_TOO_LARGE, fills),
            (TEXT_NO_SIZE, texts),
        ] {
            if n > 0 {
                self.art.skipped.insert(what.to_owned(), n);
            }
        }
    }

    /// Cut what is in the clip groups to their masks, as [`crate::pdf_import`] does. Text
    /// comes in whole if any of it shows.
    fn clip(&mut self) {
        // For each group, itself or the nearest it is in that has a mask.
        let mut masked: Vec<Option<usize>> = Vec::with_capacity(self.clip_groups.len());
        for (k, group) in self.clip_groups.iter().enumerate() {
            masked.push(if group.masks.is_empty() {
                group.outer.and_then(|o| masked.get(o).copied().flatten())
            } else {
                Some(k)
            });
        }
        if masked.iter().all(Option::is_none) {
            return;
        }
        let masked = |group: Option<usize>| masked.get(group?).copied().flatten();
        // A group's masks and those of the groups it is in, outermost first.
        let masks = |group: usize| {
            let mut out: Vec<Rc<Clip>> = Vec::new();
            let mut next = Some(group);
            while let Some(group) = next.and_then(|k| self.clip_groups.get(k)) {
                out.extend(group.masks.iter().rev().cloned());
                next = masked(group.outer);
            }
            out.reverse();
            out
        };
        let mut of: (Option<usize>, Vec<Rc<Clip>>) = (None, Vec::new());
        let paths = std::mem::take(&mut self.art.paths);
        for (path, group) in paths.into_iter().zip(&self.path_groups) {
            let Some(group) = masked(*group) else {
                self.art.paths.push(path);
                continue;
            };
            if of.0 != Some(group) {
                of = (Some(group), masks(group));
            }
            let (lines, areas, clipped) = clip_painted(
                &path.subpaths,
                &of.1,
                path.stroke.is_some(),
                path.fill.map(|_| path.fill_rule),
            );
            self.art.clipping.add(clipped);
            if lines == areas {
                if !lines.is_empty() {
                    self.art.paths.push(Painted {
                        subpaths: lines,
                        ..path
                    });
                }
                continue;
            }
            // Clipped differently: the outline and the fill apart.
            let (stroke, fill) = (path.stroke.clone(), path.fill);
            if stroke.is_some() && !lines.is_empty() {
                self.art.paths.push(Painted {
                    subpaths: lines,
                    fill: None,
                    ..path.clone()
                });
            }
            if fill.is_some() && !areas.is_empty() {
                self.art.paths.push(Painted {
                    subpaths: areas,
                    stroke: None,
                    ..path
                });
            }
        }
        let texts = std::mem::take(&mut self.art.texts);
        for (text, group) in texts.into_iter().zip(&self.text_groups) {
            if let Some(group) = masked(*group) {
                if of.0 != Some(group) {
                    of = (Some(group), masks(group));
                }
                let height = text.size * CAP_HEIGHT;
                let along = DVec2::from_angle(text.angle.to_radians());
                // (As wide as it is in Helvetica: the file doesn't say.)
                let run = along * text_width(&text.text, height);
                let start = match text.align {
                    TextAlign::Left => text.at,
                    TextAlign::Center => text.at - run / 2.0,
                    TextAlign::Right => text.at - run,
                };
                if !shows_text(&of.1, start, start + run, along.perp() * height) {
                    self.art.clipping.texts += 1;
                    continue;
                }
            }
            self.art.texts.push(text);
        }
    }

    /// The path drawn so far is finished: painted, kept for its compound path, or used as a
    /// mask.
    fn finish(&mut self, close: bool, fill: bool, stroke: bool) {
        let mask = std::mem::take(&mut self.clip_next);
        let Some(mut path) = self.path.take() else {
            return;
        };
        if close {
            path.closed = true;
            // A closed path ends where it started: that last line is its closing.
            if path.segs.len() > 1
                && matches!(path.segs.last(), Some(Seg::Line(p)) if p.distance(path.start) < 1e-6)
            {
                path.segs.pop();
            }
        }
        if path.segs.is_empty() {
            return;
        }
        match &mut self.compound {
            Some(c) => {
                c.mask |= mask;
                c.fill |= fill;
                c.stroke |= stroke;
                c.gradient = self.gradient;
                c.subpaths.push(path);
            }
            None if mask => self.mask(vec![path], fill, stroke),
            None => self.painted(vec![path], fill, stroke),
        }
    }

    fn seg(&mut self, seg: Seg) {
        if let Some(path) = &mut self.path {
            path.segs.push(seg);
        }
    }

    fn here(&self) -> Option<DVec2> {
        let path = self.path.as_ref()?;
        Some(path.segs.last().map_or(path.start, Seg::end))
    }

    fn end_text(&mut self) {
        let Some(run) = self.text.take() else {
            return;
        };
        let tail = self.tail.take();
        if self.left_hidden() {
            return;
        }
        let [a, b, c, d, tx, ty] = run.matrix;
        let scale = a.hypot(b);
        if run.size <= 0.0 || scale <= 0.0 {
            return;
        }
        // (The matrix is written to five places: a turn of 30° isn't 29.9999°.)
        let size = run.size
            * if (scale - 1.0).abs() < 1e-4 {
                1.0
            } else {
                scale
            };
        let angle = (b.atan2(a).to_degrees() * 1e3).round() / 1e3;
        let at = DVec2::new(tx, ty);
        let group = self.groups.last().copied();
        if let ([line], Some(group)) = (&run.lines[..], group)
            && run.align == TextAlign::Left
            && !line.contains('\t')
        {
            let count = line.chars().count() as f64;
            // (The file doesn't say how wide its letters are: it may be in a font a third wider
            // than Helvetica.)
            let width = if self.fixed_width {
                count * size * 0.62
            } else {
                text_width(line, size * CAP_HEIGHT) * 1.3
            };
            let next = Tail {
                group,
                at,
                reach: width + count * self.char_space.max(0.0) * scale + size * 0.2,
            };
            let along = DVec2::new(a, b) / scale;
            let layer = self.layer();
            if let (Some(tail), Some(last)) = (tail, self.art.texts.last_mut())
                && tail.group == group
                && last.layer == layer
                && last.size == size
                && last.angle == angle
                && last.color == Some(self.fill)
                && (0.0..=tail.reach).contains(&(at - tail.at).dot(along))
                && (at - tail.at).perp_dot(along).abs() < size * 0.02
            {
                last.text.push_str(line);
                self.tail = Some(next);
                return;
            }
            if !line.trim().is_empty() {
                self.tail = Some(next);
            }
        }
        let leading = run.leading.filter(|l| *l > 0.0).unwrap_or(run.size * 1.2);
        // Each line a leading under the one before, along the matrix's own down.
        let down = DVec2::new(c, d) * -leading;
        let layer = self.layer();
        for (k, line) in run.lines.iter().enumerate() {
            let line = line.trim_end_matches(['\r', '\n']);
            if line.trim().is_empty() {
                continue;
            }
            self.art.texts.push(Text {
                layer: layer.clone(),
                text: line.to_owned(),
                at: at + down * k as f64,
                size,
                angle,
                color: Some(self.fill),
                align: run.align,
            });
        }
    }

    /// Text shown: on the line being written, a return starting the next.
    fn show(&mut self, bytes: &[u8]) {
        let (size, leading, align) = (self.font_size, self.leading, self.align);
        let Some(run) = &mut self.text else {
            return;
        };
        run.size = size;
        run.leading = leading;
        run.align = align;
        for (k, part) in text_of(bytes).split(['\r', '\n']).enumerate() {
            if k > 0 || run.lines.is_empty() {
                run.lines.push(String::new());
            }
            if let Some(line) = run.lines.last_mut() {
                line.push_str(part);
            }
        }
    }

    /// Part of a dictionary among the artwork: `value /Key ,`. The ones that say which text a
    /// frame shows are followed.
    fn entry(&mut self) {
        let [.., Val::Num(value), Val::Name(key)] = &self.stack[..] else {
            return;
        };
        let Some(frame) = &mut self.frame else {
            return;
        };
        let value = if (0.0..1e9).contains(value) {
            *value as usize
        } else {
            usize::MAX
        };
        match key.as_str() {
            "FreeUndo" => frame.document = value,
            "FrameIndex" => frame.frame = value,
            // (The last of the three.)
            "StoryIndex" => {
                let frame = *frame;
                self.frame = None;
                self.show_frame(frame, value);
            }
            _ => {}
        }
    }

    /// The text of a frame, line by line as Illustrator set it.
    fn show_frame(&mut self, frame: FrameRef, story: usize) {
        let mask = std::mem::take(&mut self.text_mask);
        if self.left_hidden() {
            return;
        }
        if mask {
            self.art.skip(MASKS);
        }
        let lines = self
            .stories
            .get_mut(frame.document)
            .and_then(Option::as_mut)
            .and_then(|s| s.take(story, frame.frame));
        let Some(lines) = lines else {
            self.art.skip(UNREAD_TEXT);
            return;
        };
        let layer = self.layer();
        for line in lines {
            if line.on_path {
                self.art.note("Text along a path comes in straight");
            }
            self.art.texts.push(Text {
                layer: layer.clone(),
                text: line.text,
                at: line.at + self.corner,
                size: line.size,
                angle: line.angle,
                color: Some(line.color),
                align: line.align,
            });
        }
    }

    fn string(&mut self) -> Option<Vec<u8>> {
        let at = self.stack.iter().rposition(|v| matches!(v, Val::Str(_)))?;
        match self.stack.get(at) {
            Some(Val::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }

    fn op(&mut self, op: &str) {
        match op {
            "m" => {
                if let Some(start) = self.point() {
                    self.path = Some(Subpath {
                        start,
                        segs: Vec::new(),
                        closed: false,
                    });
                }
            }
            "l" | "L" => {
                if let Some(p) = self.point() {
                    self.seg(Seg::Line(p));
                }
            }
            "c" | "C" => {
                if let Some(v) = self.nums(6)
                    && let [a, b, c, d, e, f] = v[..]
                {
                    self.seg(Seg::Cubic(
                        DVec2::new(a, b),
                        DVec2::new(c, d),
                        DVec2::new(e, f),
                    ));
                }
            }
            // The first handle is where the path is; the second, where it ends.
            "v" | "V" => {
                if let Some(v) = self.nums(4)
                    && let [a, b, c, d] = v[..]
                    && let Some(from) = self.here()
                {
                    self.seg(Seg::Cubic(from, DVec2::new(a, b), DVec2::new(c, d)));
                }
            }
            "y" | "Y" => {
                if let Some(v) = self.nums(4)
                    && let [a, b, c, d] = v[..]
                {
                    let end = DVec2::new(c, d);
                    self.seg(Seg::Cubic(DVec2::new(a, b), end, end));
                }
            }
            "h" => {
                if let Some(path) = &mut self.path {
                    path.closed = true;
                }
            }
            "W" => self.clip_next = true,
            // (After no path: the text that comes next is the mask.)
            "H" => self.text_mask = self.path.is_none(),
            "N" => self.finish(false, false, false),
            "n" => self.finish(true, false, false),
            "S" => self.finish(false, false, true),
            "s" => self.finish(true, false, true),
            "F" => self.finish(false, true, false),
            "f" => self.finish(true, true, false),
            "B" => self.finish(false, true, true),
            "b" => self.finish(true, true, true),
            "*u" => {
                self.hidden_in.push(self.hidden);
                self.compound = Some(Compound {
                    subpaths: Vec::new(),
                    fill: false,
                    stroke: false,
                    gradient: Gradient::default(),
                    mask: false,
                })
            }
            "*U" => {
                if let Some(c) = self.compound.take() {
                    // (A gradient is over by the time its compound path is.)
                    let after = std::mem::replace(&mut self.gradient, c.gradient);
                    if c.mask {
                        self.mask(c.subpaths, c.fill, c.stroke);
                    } else {
                        self.painted(c.subpaths, c.fill, c.stroke);
                    }
                    self.gradient = after;
                }
                self.hidden_in.pop();
            }
            "u" => {
                self.hidden_in.push(self.hidden);
                self.grouped += 1;
                self.groups.push(self.grouped);
            }
            "U" => {
                self.hidden_in.pop();
                self.groups.pop();
                self.clip_next = false;
            }
            "q" => self.begin_clip_group(),
            "Q" => self.end_clip_group(),
            "XR" => {
                self.fill_rule = match self.one() {
                    Some(1.0) => FillRule::EvenOdd,
                    _ => FillRule::Winding,
                }
            }
            // Whether the object that comes next (a group, too) is hidden.
            "Xw" => self.hidden = self.one().is_some_and(|v| v != 0.0),
            "w" => {
                if let Some(w) = self.one() {
                    self.width = w.clamp(0.0, FAR);
                }
            }
            "d" => {
                let _phase = self.one();
                if let Some(Val::Array(a)) = self.stack.pop() {
                    self.dashes = if a.iter().any(|v| *v > 0.0) {
                        a.into_iter().map(|v| v.max(0.0)).collect()
                    } else {
                        Vec::new()
                    };
                }
            }
            "g" | "G" => {
                if let Some(v) = self.one() {
                    self.paint(op == "g", gray(v));
                }
            }
            "k" | "K" => {
                if let Some(v) = self.nums(4) {
                    self.paint(op == "k", cmyk(&v));
                }
            }
            "Xa" | "XA" | "Xk" | "XK" => {
                if let Some(v) = self.nums(3) {
                    self.paint(op == "Xa" || op == "Xk", rgb_of(&v));
                }
            }
            // A named colour: its CMYK, its name, and how far to white it is tinted.
            "x" | "X" => {
                let tint = self.one().unwrap_or(0.0);
                let _name = self.stack.pop();
                if let Some(v) = self.nums(4) {
                    self.paint(op == "x", tinted(cmyk(&v), tint));
                }
            }
            // The same, in CMYK (0) or RGB (1).
            "Xx" | "XX" => {
                let kind = self.one().unwrap_or(0.0);
                let tint = self.one().unwrap_or(0.0);
                let _name = self.stack.pop();
                let color = if kind == 1.0 {
                    self.nums(3).map(|v| rgb_of(&v))
                } else {
                    self.nums(4).map(|v| cmyk(&v))
                };
                if let Some(c) = color {
                    self.paint(op == "Xx", tinted(c, tint));
                }
            }
            "p" | "P" => {
                self.paint(op == "p", GREY);
                // (Whether it is one of Drift's is known once it is in a drawing.)
                match self.pattern() {
                    Some(swatch) if op == "p" => self.swatch = Some(swatch),
                    _ => self.art.note(PATTERNS.to_owned()),
                }
            }
            // Transparency (Illustrator 9 on): a blend mode, then how opaque.
            "Xy" => {
                if let Some(Val::Num(o)) = self.stack.get(1) {
                    self.opacity = o.clamp(0.0, 1.0);
                }
            }
            "Bb" => match self.one() {
                Some(1.0) => self.gradient.stroke = true,
                _ => self.gradient.fill = true,
            },
            "BB" => {
                // What outlines a gradient: 1 strokes it, 2 closes and strokes it.
                let how = self.one().unwrap_or(0.0);
                if self.path.is_some() {
                    self.finish(how == 2.0, true, how >= 1.0);
                }
                self.gradient = Gradient::default();
            }
            // An image in the file, or (after its name) a document placed in it: that may come
            // next, up to a `~`.
            "XI" => self.image(),
            "`" => {
                self.image();
                self.placed = true;
            }
            "~" => self.placed = false,
            ":" => {
                let what = match self.stack.last() {
                    Some(Val::Name(what)) => what.as_str(),
                    _ => "",
                };
                if what == "AI11Text" {
                    self.frame = Some(FrameRef::default());
                } else if what == "SymbolInstance" && !self.left_hidden() {
                    self.art.skip("symbols");
                }
            }
            "," => self.entry(),
            "Lb" => {
                let flags: Vec<f64> = self
                    .stack
                    .iter()
                    .filter_map(|v| match v {
                        Val::Num(n) => Some(*n),
                        _ => None,
                    })
                    .collect();
                let on = |k: usize| flags.get(k).is_none_or(|v| *v != 0.0);
                // A sublayer is hidden, locked or not printed with the layer it is in, whatever
                // it says itself.
                let of = self.layers.last().map(|(_, f)| *f).unwrap_or_default();
                // (Its name comes next.)
                self.layers.push((
                    None,
                    LayerFlags {
                        visible: on(0) && of.visible,
                        locked: !on(2) || of.locked,
                        printable: on(3) && of.printable,
                    },
                ));
            }
            "Ln" => {
                if let Some(wanted) = self.string().map(|s| text_of(&s))
                    && matches!(self.layers.last(), Some((None, _)))
                {
                    self.name_layer(&wanted);
                }
            }
            "LB" => {
                // (An empty layer is still a layer.)
                if matches!(self.layers.last(), Some((None, _))) {
                    self.name_layer("Layer");
                }
                // A clip group in it that was never closed ends with it.
                while !self.layers.is_empty()
                    && let Some(group) = self.clipping.last()
                    && self
                        .clip_groups
                        .get(*group)
                        .is_some_and(|g| g.layers >= self.layers.len())
                {
                    self.end_clip_group();
                }
                self.layers.pop();
            }
            "To" => {
                self.text = Some(TextRun {
                    matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    ..TextRun::default()
                });
            }
            "Tp" | "Tm" => {
                let nums: Vec<f64> = self
                    .stack
                    .iter()
                    .filter_map(|v| match v {
                        Val::Num(n) => Some(*n),
                        _ => None,
                    })
                    .collect();
                if let (Some(run), Some(m)) = (&mut self.text, nums.get(..6))
                    && let Ok(m) = <[f64; 6]>::try_from(m)
                {
                    run.matrix = m;
                }
            }
            "Tf" => {
                // The font, its size, and (from Illustrator 5) its ascent and descent.
                let named = self
                    .stack
                    .iter()
                    .position(|v| matches!(v, Val::Name(_)))
                    .map_or(0, |k| k + 1);
                if let Some(Val::Name(font)) = named.checked_sub(1).and_then(|k| self.stack.get(k))
                {
                    let font = font.to_ascii_lowercase();
                    let fixed = ["courier", "mono", "consol"];
                    self.fixed_width = fixed.iter().any(|f| font.contains(f));
                }
                if let Some(Val::Num(size)) = self.stack.get(named) {
                    self.font_size = *size;
                }
            }
            "Tc" => self.char_space = self.one().unwrap_or(0.0),
            "Tl" => {
                if let Some(Val::Num(l)) = self.stack.first() {
                    self.leading = Some(*l);
                }
            }
            "Ta" => {
                self.align = match self.one() {
                    Some(1.0) => TextAlign::Center,
                    Some(2.0) => TextAlign::Right,
                    _ => TextAlign::Left,
                };
            }
            "Tx" | "Tj" => {
                if let Some(s) = self.string() {
                    self.show(&s);
                }
            }
            "T*" => {
                if let Some(run) = &mut self.text {
                    run.lines.push(String::new());
                }
            }
            "TO" => self.end_text(),
            _ => {}
        }
        self.stack.clear();
    }

    fn image(&mut self) {
        if !self.left_hidden() {
            self.art.skip(IMAGES);
        }
    }

    /// The swatch a `p` names, as its matrix has it: one the file defines, with nothing in the
    /// numbers before the matrix, as Illustrator writes them.
    fn pattern(&self) -> Option<Swatch> {
        let (Val::Array(matrix), rest) = self.stack.split_last()? else {
            return None;
        };
        let (name, numbers) = rest
            .split_at_checked(rest.len().checked_sub(10)?)?
            .1
            .split_first()?;
        let Val::Str(name) = name else {
            return None;
        };
        let plain = [0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let same = |(v, p): (&Val, f64)| matches!(v, Val::Num(n) if *n == p);
        if !numbers.iter().zip(plain).all(same) {
            return None;
        }
        let name = text_of(name);
        self.swatches.get(&name)?.placed(name, matrix)
    }

    fn paint(&mut self, fill: bool, color: Rgb) {
        if fill {
            self.fill = color;
            self.swatch = None;
        } else {
            self.stroke = color;
        }
    }
}

/// The string that starts at `from`, after its `(`, and where what follows it does.
pub(crate) fn string_at(bytes: &[u8], from: usize) -> (Vec<u8>, usize) {
    let at = |k: usize| bytes.get(k).copied();
    let mut i = from;
    let mut depth = 1;
    let mut s = Vec::new();
    while let Some(c) = at(i) {
        i += 1;
        match c {
            b'\\' => {
                let Some(e) = at(i) else { break };
                i += 1;
                match e {
                    b'n' => s.push(b'\n'),
                    b'r' => s.push(b'\r'),
                    b't' => s.push(b'\t'),
                    b'b' => s.push(8),
                    b'f' => s.push(12),
                    b'0'..=b'7' => {
                        let mut v = u32::from(e - b'0');
                        for _ in 0..2 {
                            match at(i) {
                                Some(d @ b'0'..=b'7') => {
                                    v = v * 8 + u32::from(d - b'0');
                                    i += 1;
                                }
                                _ => break,
                            }
                        }
                        s.push((v & 0xFF) as u8);
                    }
                    // A line carried on.
                    b'\r' => {
                        if at(i) == Some(b'\n') {
                            i += 1;
                        }
                    }
                    b'\n' => {}
                    other => s.push(other),
                }
            }
            b'(' => {
                depth += 1;
                s.push(c);
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                s.push(c);
            }
            _ => s.push(c),
        }
    }
    (s, i)
}

/// What a comment line asks for next.
enum Skip {
    No,
    /// Leave out everything up to a line starting with one of these.
    Until(&'static [&'static str]),
    Bytes(usize),
}

/// The four numbers after a comment's colon.
fn four(line: &str) -> Option<[f64; 4]> {
    let v: Vec<f64> = line
        .split_once(':')?
        .1
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    <[f64; 4]>::try_from(v.get(..4)?).ok()
}

/// The number after a comment's colon.
fn one(line: &str) -> Option<f64> {
    let v = line.split_once(':')?.1.split_whitespace().next()?;
    v.parse().ok().filter(|n: &f64| n.is_finite())
}

/// A comment that says how many bytes of data come after it. (Among what is itself in
/// comments, as an image's mask is, the data still isn't.)
fn data_line(line: &str) -> Option<&str> {
    let line = line.trim_start_matches("%_");
    (line.starts_with("%%BeginData:") || line.starts_with("%%BeginBinary:")).then_some(line)
}

/// From the corner of a canvas that text is placed on to where the artwork has its zero: the
/// template's middle is in the middle of the canvas.
fn corner(canvas: f64, middle: Option<DVec2>) -> DVec2 {
    middle.unwrap_or_default() + DVec2::new(-canvas, canvas) / 2.0
}

/// Where each document in the file ends, by where it begins (one in another has its own): nothing
/// in it is this file's, its page and its trailer among it. One never ended isn't here.
fn documents(bytes: &[u8]) -> std::collections::HashMap<usize, usize> {
    let mut ends = std::collections::HashMap::new();
    let mut begun = Vec::new();
    let mut at = 0;
    for line in bytes.split_inclusive(|c| matches!(c, b'\n' | b'\r')) {
        let start = at;
        at += line.len();
        if line.starts_with(b"%%BeginDocument") {
            begun.push(start);
        } else if line.starts_with(b"%%EndDocument")
            && let Some(start) = begun.pop()
        {
            ends.insert(start, at);
        }
    }
    ends
}

/// The two numbers after a comment's colon.
fn two(line: &str) -> Option<DVec2> {
    let mut v = line
        .split_once(':')?
        .1
        .split_whitespace()
        .filter_map(|s| s.parse::<f64>().ok().filter(|n| n.is_finite()));
    Some(DVec2::new(v.next()?, v.next()?))
}

/// Read an Illustrator file in its PostScript form. What is in no layer goes on one named
/// `name`.
pub fn read(bytes: &[u8], name: &str) -> Result<Artwork, String> {
    if bytes.starts_with(b"%PDF") {
        return Err("it is the PDF kind of Illustrator file".into());
    }
    if !is_postscript(bytes) {
        return Err("it isn't an Illustrator file Drift can read".into());
    }
    read_plain(&unpacked(bytes, UNPACKED)?, name, None)
}

/// Read what Illustrator keeps for itself in the PDF kind of file: the same form, usually
/// packed. `page` is the PDF page's size, in points.
pub(crate) fn read_private(bytes: &[u8], name: &str, page: DVec2) -> Result<Artwork, String> {
    read_plain(&unpacked(bytes, UNPACKED)?, name, Some(page))
}

/// The file with what is packed in it unpacked, to `limit` bytes at most: from Illustrator CS
/// all after the header can be, and from Illustrator 2020 all of it is, in Zstandard.
fn unpacked(bytes: &[u8], limit: usize) -> Result<Cow<'_, [u8]>, String> {
    const ZLIB: &[u8] = b"%AI12_CompressedData";
    const ZSTANDARD: &[u8] = b"%AI24_ZStandard_Data";
    let split = |mark: &[u8]| {
        let at = find(bytes, mark)?;
        Some((bytes.get(..at)?, bytes.get(at + mark.len()..)?))
    };
    let (head, body) = if let Some((head, data)) = split(ZSTANDARD) {
        (head, unzstd(data, limit))
    } else if let Some((head, data)) = split(ZLIB) {
        let body = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, limit).ok();
        (head, body)
    } else {
        return Ok(Cow::Borrowed(bytes));
    };
    let body = body.ok_or("its packed artwork can't be unpacked")?;
    Ok(Cow::Owned([head, &body].concat()))
}

/// Zstandard data unpacked, if it is whole and comes to `limit` bytes at most.
fn unzstd(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut out = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(data)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= limit).then_some(out)
}

/// Read a file with nothing in it packed. `page` is its page's size, where something else
/// than the file itself says it.
fn read_plain(bytes: &[u8], name: &str, page: Option<DVec2>) -> Result<Artwork, String> {
    let stories = ["/AI11TextDocument", "/AI11UndoFreeTextDocument"]
        .map(|key| Stories::read(&crate::ai_text::document(bytes, key)?));
    let mut r = Reader {
        art: Artwork::default(),
        stack: Vec::new(),
        layers: Vec::new(),
        loose: name.to_owned(),
        taken: std::collections::HashSet::new(),
        numbered: std::collections::HashMap::new(),
        path: None,
        compound: None,
        clip_next: false,
        text_mask: false,
        fill_rule: FillRule::Winding,
        clip_groups: Vec::new(),
        clipping: Vec::new(),
        path_groups: Vec::new(),
        text_groups: Vec::new(),
        gradient: Gradient::default(),
        hidden: false,
        hidden_in: Vec::new(),
        fill: Rgb([0, 0, 0]),
        swatch: None,
        swatches: std::collections::HashMap::new(),
        stroke: Rgb([0, 0, 0]),
        opacity: 1.0,
        width: 1.0,
        dashes: Vec::new(),
        text: None,
        tail: None,
        groups: Vec::new(),
        grouped: 0,
        char_space: 0.0,
        font_size: 12.0,
        fixed_width: false,
        leading: None,
        align: TextAlign::Left,
        stories,
        frame: None,
        corner: DVec2::ZERO,
        placed: false,
        done: false,
    };
    // The canvas the text is placed on, and how many of its points one in the file is: ten, on
    // the large canvas Illustrator 2020 brought.
    let mut canvas = 16383.0;
    let mut large = 1.0;
    let mut cropmarks: Option<[f64; 4]> = None;
    let mut art_size: Option<DVec2> = None;
    let mut middle: Option<DVec2> = None;
    let mut bbox: Option<[f64; 4]> = None;
    let mut hires: Option<[f64; 4]> = None;
    let mut i = 0;
    let mut skip_until: Option<&'static [&'static str]> = None;
    // Where the documents in it end, once there is one.
    let mut ends = None;
    // Data is marked where it ends, so far as is known.
    let mut data_ends = true;
    let at = |k: usize| bytes.get(k).copied();
    while let Some(b) = at(i) {
        if r.done {
            break;
        }
        // A comment: to the end of its line.
        if b == b'%' || skip_until.is_some() {
            let end = bytes
                .get(i..)
                .and_then(|rest| rest.iter().position(|c| *c == b'\n' || *c == b'\r'))
                .map_or(bytes.len(), |n| i + n);
            let line = bytes.get(i..end).unwrap_or_default();
            let start = i;
            i = end;
            if line.starts_with(b"%AI3_BeginPattern:") && r.swatches.len() < MAX_SWATCHES {
                let rest = bytes.get(end..).unwrap_or_default();
                r.swatches.extend(definition(rest));
            }
            if let Some(until) = skip_until {
                if until.iter().any(|end| line.starts_with(end.as_bytes())) {
                    skip_until = None;
                }
                i += 1;
                continue;
            }
            let line = String::from_utf8_lossy(line).into_owned();
            let skip = if line.starts_with("%%HiResBoundingBox:") {
                hires = four(&line).or(hires);
                Skip::No
            } else if line.starts_with("%%BoundingBox:") {
                bbox = four(&line).or(bbox);
                Skip::No
            } else if line.starts_with("%AI5_ArtSize:") {
                art_size = two(&line).or(art_size);
                Skip::No
            } else if line.starts_with("%AI3_TemplateBox:") {
                middle = two(&line).or(middle);
                r.corner = corner(canvas, middle);
                Skip::No
            } else if line.starts_with("%AI3_Cropmarks:") {
                cropmarks = four(&line).or(cropmarks);
                Skip::No
            } else if line.starts_with("%%Canvassize:") {
                canvas = one(&line).unwrap_or(canvas);
                r.corner = corner(canvas, middle);
                Skip::No
            } else if line.starts_with("%AI24_LargeCanvasScale:") {
                large = one(&line)
                    .filter(|s| (1e-3..=1e3).contains(s))
                    .unwrap_or(large);
                Skip::No
            } else if line.starts_with("%%BeginDocument") {
                let ends = ends.get_or_insert_with(|| documents(bytes));
                if let Some(end) = ends.get(&start) {
                    i = *end;
                    if !std::mem::take(&mut r.placed) {
                        r.image();
                    }
                }
                Skip::No
            } else if line.starts_with("%%BeginProlog") {
                Skip::Until(&["%%EndProlog"])
            } else if line.starts_with("%%BeginSetup") {
                // (All that is wanted of it is the text, read already.)
                Skip::Until(&["%%EndSetup"])
            } else if line.starts_with("%AI5_Begin_NonPrinting") {
                Skip::Until(&["%AI5_End_NonPrinting"])
            } else if line.starts_with("%AI5_BeginPalette") {
                Skip::Until(&["%AI5_EndPalette"])
            } else if line.starts_with("%AI17_Begin_Content_if_version_gt:") {
                // What only a newer Illustrator reads (a linked image's preview among it, which
                // is bytes of any kind), and then what stands in for it.
                Skip::Until(&["%AI17_Alternate_Content", "%AI17_End_Versioned_Content"])
            } else if let Some(line) = data_line(&line) {
                // Only a count of bytes is skipped by number: lines of hex are comments.
                let mut words = line.split_whitespace().skip(1);
                let count = words.next().and_then(|n| n.parse::<usize>().ok());
                match count {
                    Some(n) if !line.contains("Hex") && !line.contains("Lines") => Skip::Bytes(n),
                    _ => Skip::No,
                }
            } else if line.starts_with("%%PageTrailer") || line.starts_with("%%Trailer") {
                r.done = true;
                Skip::No
            } else {
                Skip::No
            };
            match skip {
                Skip::No => {}
                Skip::Until(end) => skip_until = Some(end),
                Skip::Bytes(n) => {
                    // (After the line's own ending.)
                    if at(i) == Some(b'\r') && at(i + 1) == Some(b'\n') {
                        i += 1;
                    }
                    let data = i.saturating_add(1);
                    // An image: its operator is counted with its bytes. (Not a mask's, which is
                    // in a comment.)
                    if !line.starts_with("%_")
                        && bytes.get(data..).is_some_and(|d| d.starts_with(b"XI"))
                    {
                        r.image();
                    }
                    i = data.saturating_add(n).min(bytes.len());
                    // To where it says it ends: an image with transparency has more than is
                    // counted. (The count can be a byte or two over, for its line ending.)
                    if data_ends {
                        let from = i.saturating_sub(4).max(data);
                        match bytes.get(from..).and_then(|rest| find(rest, b"%%EndData")) {
                            Some(more) => i = from + more,
                            None => data_ends = false,
                        }
                    }
                }
            }
            continue;
        }
        match b {
            b' ' | b'\t' | b'\r' | b'\n' | 0 | 12 => i += 1,
            b'(' => {
                let (text, end) = string_at(bytes, i + 1);
                i = end;
                r.stack.push(Val::Str(text));
            }
            b'[' => {
                let end = bytes
                    .get(i..)
                    .and_then(|rest| rest.iter().position(|c| *c == b']' || *c == b'\n'))
                    .map_or(bytes.len(), |n| i + n);
                let inner = String::from_utf8_lossy(bytes.get(i + 1..end).unwrap_or_default());
                r.stack.push(Val::Array(
                    inner
                        .split_whitespace()
                        .filter_map(|s| s.parse().ok())
                        .collect(),
                ));
                i = end + 1;
            }
            b'<' => {
                // Hex, or a dictionary: neither is drawn.
                let end = bytes
                    .get(i..)
                    .and_then(|rest| rest.iter().position(|c| *c == b'>' || *c == b'\n'))
                    .map_or(bytes.len(), |n| i + n);
                i = end + 1;
            }
            b']' | b'>' | b'{' | b'}' | b')' => i += 1,
            _ => {
                let start = i;
                // (A name's slash is part of it.)
                i += 1;
                while let Some(c) = at(i) {
                    if c.is_ascii_whitespace() || b"()[]<>{}/%".contains(&c) || c == 0 {
                        break;
                    }
                    i += 1;
                }
                let word = String::from_utf8_lossy(bytes.get(start..i).unwrap_or_default());
                if let Some(name) = word.strip_prefix('/') {
                    r.stack.push(Val::Name(name.to_owned()));
                } else if let Ok(n) = word.parse::<f64>() {
                    // (What isn't a number is too large for one: what is drawn there is counted.)
                    let n = if n.is_nan() { f64::MAX } else { n };
                    r.stack.push(Val::Num(n.clamp(f64::MIN, f64::MAX)));
                } else {
                    r.op(&word);
                }
                // What nothing took: a file can't make the stack grow without end.
                if r.stack.len() > 4096 {
                    r.stack.clear();
                }
            }
        }
    }
    r.leave_out_far();
    r.clip();
    let mut art = r.art;
    art.note_clipping();
    // The page: the artboard, else the artwork's box as the file gives it, else what was drawn.
    let drawn = || {
        let points = art
            .paths
            .iter()
            .flat_map(|p| &p.subpaths)
            .flat_map(|s| std::iter::once(s.start).chain(s.segs.iter().map(Seg::end)))
            .chain(art.texts.iter().map(|t| t.at));
        let mut b: Option<(DVec2, DVec2)> = None;
        for p in points {
            b = Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
        }
        b.map(|(lo, hi)| [lo.x, lo.y, hi.x, hi.y])
    };
    let sized = |b: &[f64; 4]| b[2] > b[0] && b[3] > b[1] && b.iter().all(|v| v.abs() <= FAR);
    // The artboard, where it starts at zero (its middle is given to a point or so): the
    // artwork's box is its strokes' outer edges, so nothing would come in where it was drawn.
    let artboard = art_size
        .zip(middle)
        .filter(|(size, mid)| (*size / 2.0 - *mid).abs().max_element() < 1.5)
        .map(|(size, _)| [0.0, 0.0, size.x, size.y]);
    // From Illustrator CS4 on that size is the canvas's, and the artboard is given by itself.
    // Between the two, the PDF page says how big it is.
    let page = page
        .zip(middle)
        .filter(|(size, mid)| (*size / 2.0 - *mid).abs().max_element() < 1.5)
        .map(|(size, _)| [0.0, 0.0, size.x, size.y]);
    let [x0, y0, x1, y1] = artboard
        .filter(sized)
        .or(cropmarks.filter(sized))
        .or(page.filter(sized))
        .or(hires.filter(sized))
        .or(bbox.filter(sized))
        .or_else(drawn)
        .unwrap_or([0.0, 0.0, 0.0, 0.0]);
    let origin = DVec2::new(x0, y0);
    // (Illustrator's large canvas is drawn at a tenth.)
    let unit = PT / large;
    let mm = |p: DVec2| (p - origin) / unit;
    art.size = DVec2::new(x1 - x0, y1 - y0) / unit;
    for path in &mut art.paths {
        if let Some(s) = &mut path.swatch {
            s.at -= origin;
            s.scale_by(1.0 / unit);
        }
        if let Some(s) = &mut path.stroke {
            s.width /= unit;
            for d in &mut s.dashes {
                *d /= unit;
            }
        }
        for sub in &mut path.subpaths {
            sub.start = mm(sub.start);
            for seg in &mut sub.segs {
                *seg = match *seg {
                    Seg::Line(p) => Seg::Line(mm(p)),
                    Seg::Cubic(a, b, p) => Seg::Cubic(mm(a), mm(b), mm(p)),
                };
            }
        }
    }
    for t in &mut art.texts {
        t.text.truncate(t.text.trim_end().len());
        t.at = mm(t.at);
        t.size /= unit;
    }
    if art.paths.is_empty() && art.texts.is_empty() {
        return Err("it has no artwork Drift can read".into());
    }
    // Each artboard is in the file's settings by its first corner.
    let boards = match cropmarks {
        Some(_) => count(bytes, b" (PositionPoint1)"),
        None => 0,
    };
    if boards > 1 {
        art.note(format!(
            "The file has {boards} artboards: what is on them all comes in, placed by the one \
             it was saved from"
        ));
    }
    let hidden = art.layer_flags.values().filter(|f| !f.visible).count();
    if hidden > 0 {
        art.note(format!(
            "{hidden} layer{} hidden in the file, and come{} in hidden",
            if hidden == 1 { " is" } else { "s are" },
            if hidden == 1 { "s" } else { "" }
        ));
    }
    Ok(art)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::shapes_of;
    use drift_core::{LineType, Shape};
    use drift_draft::page::LayerInfo;

    fn write(d: &Drawing) -> Vec<u8> {
        super::write(d).unwrap().0
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// Two layers: joined lines and a half circle; a circle, a fill with a hole and text.
    fn drawing() -> Drawing {
        let v = DVec2::new;
        let mut d = Drawing::new(v(200.0, 100.0));
        d.layer(LayerInfo {
            name: "Walls (new)".into(),
            color: Rgb([255, 0, 0]),
            width: 0.35,
            line_type: LineType::Continuous,
        });
        let red = Pen::new(0.35).with_color(Rgb([255, 0, 0]));
        let corners = [v(10.0, 10.0), v(60.0, 10.0), v(60.0, 40.0), v(10.0, 40.0)];
        for k in 0..4 {
            d.line("Walls (new)", red, corners[k], corners[(k + 1) % 4]);
        }
        d.push(
            "Walls (new)",
            red.with_type(LineType::Dashed),
            Prim::Arc {
                center: v(100.0, 50.0),
                radius: 20.0,
                start: 0.0,
                sweep: std::f64::consts::PI,
            },
        );
        let blue = Pen::new(0.18).with_color(Rgb([0, 0, 255]));
        d.push(
            "Furniture",
            blue,
            Prim::Circle {
                center: v(150.0, 50.0),
                radius: 12.5,
            },
        );
        let square = |lo: f64, hi: f64| vec![v(lo, lo), v(hi, lo), v(hi, hi), v(lo, hi)];
        d.push(
            "Furniture",
            blue,
            Prim::Fill {
                rings: vec![square(70.0, 90.0), square(75.0, 85.0)],
                triangles: Vec::new(),
                mask: false,
            },
        );
        d.text(
            "Furniture",
            blue,
            v(20.0, 80.0),
            3.5,
            Align::Center,
            "Ø6 (THRU) – 2”",
        );
        d
    }

    #[test]
    fn writes_layers_paths_and_text_illustrator_reads() {
        let ai = text(&write(&drawing()));
        assert!(ai.starts_with("%!PS-Adobe-3.0 \r\n%%Creator: Adobe Illustrator(R) 7.0\r\n"));
        // 200 × 100 mm in points.
        assert!(
            ai.contains("%%HiResBoundingBox: 0 0 566.9291 283.4646\r\n"),
            "{ai}"
        );
        assert!(ai.contains("%AI5_NumLayers: 2\r\n"));
        // The layer in its own colour, its name escaped.
        assert!(
            ai.contains("1 1 1 1 0 0 -1 255 0 0 Lb\r\n(Walls \\(new\\)) Ln\r\n"),
            "{ai}"
        );
        // The four lines are one closed path.
        assert!(
            ai.contains(
                "28.346457 28.346457 m\r\n170.07874 28.346457 L\r\n170.07874 113.385827 L\r\n\
                 28.346457 113.385827 L\r\n28.346457 28.346457 L\r\ns\r\n"
            ),
            "{ai}"
        );
        assert!(
            ai.contains("1 0 0 XA\r\n1 J 1 j 0.9921 w 10 M []0 d\r\n"),
            "{ai}"
        );
        // The fill is a compound path; the text is text, its Ø in Latin-1.
        assert!(ai.contains("*u\r\n") && ai.contains("f\r\n*U\r\n"));
        assert!(
            ai.contains("(\\3306 \\(THRU\\) \\226 2\\224) Tx\r\nTO\r\n"),
            "{ai}"
        );
        assert!(ai.contains("1 Ta\r\n") && ai.contains("/_ArialMT "));
        assert!(ai.contains("%%IncludeFont: ArialMT\r\n"));
        assert!(ai.contains("/_ArialMT/ArialMT 0 0 0 TZ\r\n%AI3_EndEncoding TrueType\r\n"));
        assert!(ai.contains("216/") || ai.contains("/Oslash/"));
        assert!(ai.ends_with("%%EOF\r\n"));
        assert!(ai.is_ascii());
    }

    #[test]
    fn fonts_go_out_under_names_illustrator_finds() {
        use drift_core::TextFont;
        for (from, bold, italic, to) in [
            ("ArialMT", false, false, "ArialMT"),
            ("ArialMT", true, false, "Arial-BoldMT"),
            ("ArialMT", true, true, "Arial-BoldItalicMT"),
            ("Arial-BoldMT", false, true, "Arial-BoldItalicMT"),
            ("CourierNewPSMT", false, true, "CourierNewPS-ItalicMT"),
            ("Ubuntu-Regular", false, true, "Ubuntu-Italic"),
            ("Ubuntu-Light", true, false, "Ubuntu-Bold"),
            ("Ubuntu-Light", false, true, "Ubuntu-LightItalic"),
            ("Helvetica-Oblique", true, false, "Helvetica-BoldOblique"),
        ] {
            assert_eq!(styled(from, bold, italic), to, "{from}");
        }
        // The standard look's font, by its own name on few computers, is Arial.
        let standard = drift_draft::font::standard_font();
        let standard = Some(&*standard);
        assert_eq!(font_name(None, standard, false, false), "ArialMT");
        assert_eq!(font_name(None, standard, true, false), "Arial-BoldMT");
        assert_eq!(font_name(None, None, true, false), "Arial-BoldMT");
        // A sketch's own fonts.
        let sketch = |f: TextFont, bold| font_name(Some(&f), standard, bold, false);
        assert_eq!(sketch(TextFont::Mono, false), "CourierNewPSMT");
        assert_eq!(sketch(TextFont::Sans, false), "Ubuntu-Light");
        let missing = TextFont::System("No Such (Font)".into());
        assert_eq!(sketch(missing, false), "NoSuchFont");
    }

    #[test]
    fn characters_the_encoding_lacks_have_stand_ins() {
        assert_eq!(in_1252("3′0″ × 6′8″"), "3'0\" × 6'8\"");
        assert_eq!(in_1252("⌀5⅜ ⅞ − 2 –"), "Ø5 3/8 7/8 - 2 –");
        assert_eq!(string("Σ中"), "(S?)");
    }

    #[test]
    fn the_artboard_starts_at_zero() {
        // A3 is 1190.5512 × 841.8898 pt. Illustrator 2026 puts the artboard of a file with
        // this line at 0, 0 to its size.
        let ai = text(&write(&Drawing::new(DVec2::new(420.0, 297.0))));
        assert!(
            ai.contains("%AI3_TemplateBox: 596 420.8898 596 420.8898\r\n"),
            "{ai}"
        );
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let d = drawing();
        let art = read(&write(&d), "loose").unwrap();
        assert_eq!(art.layers, ["Walls (new)", "Furniture"]);
        assert!((art.size - d.size).length() < 1e-3);
        // The outline: one closed path of four lines.
        let outline = &art.paths[0];
        assert_eq!(outline.layer, "Walls (new)");
        assert_eq!(outline.subpaths.len(), 1);
        assert!(outline.subpaths[0].closed);
        assert_eq!(outline.subpaths[0].segs.len(), 3);
        let stroke = outline.stroke.as_ref().unwrap();
        assert_eq!(stroke.color, Rgb([255, 0, 0]));
        assert!((stroke.width - 0.35).abs() < 1e-3);
        assert!(outline.fill.is_none());
        // The half circle is an arc again, dashed.
        let arc = &art.paths[1];
        assert!(!arc.stroke.as_ref().unwrap().dashes.is_empty());
        match shapes_of(&arc.subpaths[0])[..] {
            [
                Shape::Arc {
                    center,
                    radius,
                    sweep,
                    ..
                },
            ] => {
                assert!(center.distance(DVec2::new(100.0, 50.0)) < 1e-3);
                assert!((radius - 20.0).abs() < 1e-3);
                assert!((sweep - std::f64::consts::PI).abs() < 1e-3);
            }
            ref other => panic!("{other:?}"),
        }
        // The circle is a circle.
        let circle = &art.paths[2];
        assert_eq!(circle.layer, "Furniture");
        match shapes_of(&circle.subpaths[0])[..] {
            [Shape::Circle { center, radius }] => {
                assert!(center.distance(DVec2::new(150.0, 50.0)) < 1e-3);
                assert!((radius - 12.5).abs() < 1e-3);
            }
            ref other => panic!("{other:?}"),
        }
        // The fill and its hole are one path.
        let fill = &art.paths[3];
        assert_eq!(fill.fill, Some(Rgb([0, 0, 255])));
        assert_eq!(fill.subpaths.len(), 2);
        assert!(fill.stroke.is_none());
        let t = &art.texts[0];
        assert_eq!(t.text, "Ø6 (THRU) – 2”");
        assert_eq!(t.layer, "Furniture");
        assert_eq!(t.align, TextAlign::Center);
        assert!(t.at.distance(DVec2::new(20.0, 80.0)) < 1e-3);
        assert_eq!(t.color, Some(Rgb([0, 0, 255])));
    }

    #[test]
    fn a_layers_hatching_is_on_a_layer_of_its_own_under_it() {
        let v = DVec2::new;
        let mut d = Drawing::new(v(100.0, 100.0));
        let pen = Pen::new(0.25);
        // Drawn outline first, then its hatch lines; a second layer with no hatch.
        d.line("Walls", pen, v(0.0, 0.0), v(50.0, 0.0));
        for k in 0..3 {
            let x = 10.0 * f64::from(k);
            d.items.push(Item {
                layer: "Walls".into(),
                pen: Pen::new(0.05),
                prim: Prim::Line(v(x, 0.0), v(x + 10.0, 10.0)),
                clip: None,
                hatch: true,
                group: None,
            });
        }
        d.line("Notes", pen, v(0.0, 50.0), v(50.0, 50.0));
        let art = read(&write(&d), "loose").unwrap();
        // Bottom first: the hatching, the layer over it, then the next layer.
        assert_eq!(art.layers, ["Walls - HATCH", "Walls", "Notes"]);
        let on = |layer: &str| art.paths.iter().filter(|p| p.layer == layer).count();
        assert_eq!((on("Walls - HATCH"), on("Walls"), on("Notes")), (3, 1, 1));
        assert!(text(&write(&d)).contains("%AI5_NumLayers: 3\r\n"));
    }

    /// A rectangle and its fill are one path, filled and stroked, as a shape drawn in
    /// Illustrator is; a fill with a hole and its two outlines are one compound path. A fill
    /// with no outline, and an outline with no fill, are as they were.
    #[test]
    fn a_fill_and_its_outline_are_one_shape() {
        let v = DVec2::new;
        let square = |lo: f64, hi: f64| vec![v(lo, lo), v(hi, lo), v(hi, hi), v(lo, hi)];
        let outline = |d: &mut Drawing, pen: Pen, c: &[DVec2]| {
            for k in 0..c.len() {
                d.line("Walls", pen, c[k], c[(k + 1) % c.len()]);
            }
        };
        let fill = |rings: Vec<Vec<DVec2>>| Prim::Fill {
            rings,
            triangles: Vec::new(),
            mask: false,
        };
        let mut d = Drawing::new(v(200.0, 100.0));
        let pen = Pen::new(0.35).with_color(Rgb([255, 0, 0]));
        let grey = Pen::new(0.0).with_color(Rgb([200, 200, 200]));
        // A filled square; a filled square with a hole; a fill alone; a square alone.
        d.push("Walls", grey, fill(vec![square(10.0, 30.0)]));
        d.push(
            "Walls",
            grey,
            fill(vec![square(40.0, 80.0), square(50.0, 70.0)]),
        );
        d.push("Walls", grey, fill(vec![square(90.0, 95.0)]));
        outline(&mut d, pen, &square(10.0, 30.0));
        outline(&mut d, pen, &square(40.0, 80.0));
        outline(&mut d, pen, &square(50.0, 70.0));
        outline(&mut d, pen, &square(100.0, 120.0));
        // A circle and its fill, whose edge is the circle flattened.
        let round: Vec<DVec2> = (0..96)
            .map(|k| v(150.0, 50.0) + DVec2::from_angle(f64::from(k) * TAU / 96.0) * 20.0)
            .collect();
        d.push("Walls", grey, fill(vec![round]));
        d.push(
            "Walls",
            pen,
            Prim::Circle {
                center: v(150.0, 50.0),
                radius: 20.0,
            },
        );
        let ai = text(&write(&d));
        // Three shapes filled and stroked (one of them of two paths), one fill, one outline.
        assert_eq!(ai.matches("\r\nb\r\n").count(), 4, "{ai}");
        assert_eq!(ai.matches("\r\n*u\r\n").count(), 1, "{ai}");
        assert_eq!(ai.matches("\r\nf\r\n").count(), 1, "{ai}");
        assert_eq!(ai.matches("\r\ns\r\n").count(), 1, "{ai}");
        let art = read(&write(&d), "loose").unwrap();
        let both = |p: &&Painted| p.fill.is_some() && p.stroke.is_some();
        let shapes: Vec<&Painted> = art.paths.iter().filter(both).collect();
        assert_eq!(shapes.len(), 3, "{:#?}", art.paths);
        assert_eq!(art.paths.len(), 5);
        // The one with a hole is one path of two; its stroke and fill as drawn.
        let holed = shapes.iter().find(|p| p.subpaths.len() == 2).unwrap();
        assert_eq!(holed.fill, Some(Rgb([200, 200, 200])));
        assert_eq!(holed.stroke.as_ref().unwrap().color, Rgb([255, 0, 0]));
        // The circle is still a circle, not its fill's polygon.
        let circle = shapes.iter().find(|p| {
            matches!(
                crate::vector::shapes_of(&p.subpaths[0])[..],
                [drift_core::Shape::Circle { .. }]
            )
        });
        assert!(circle.is_some());
    }

    /// A fill under another fill that lies between it and its outline isn't joined to the
    /// outline: the outline would go under what is over the fill.
    #[test]
    fn a_fill_apart_from_its_outline_in_the_order_stays_apart() {
        let v = DVec2::new;
        let square = |lo: f64, hi: f64| vec![v(lo, lo), v(hi, lo), v(hi, hi), v(lo, hi)];
        let fill = |rings: Vec<Vec<DVec2>>| Prim::Fill {
            rings,
            triangles: Vec::new(),
            mask: false,
        };
        let mut d = Drawing::new(v(100.0, 100.0));
        let pen = Pen::new(0.35);
        d.push("Walls", pen, fill(vec![square(10.0, 30.0)]));
        d.push("Walls", pen, fill(vec![square(20.0, 40.0)]));
        let c = square(10.0, 30.0);
        for k in 0..4 {
            d.line("Walls", pen, c[k], c[(k + 1) % 4]);
        }
        let ai = text(&write(&d));
        assert_eq!(ai.matches("\r\nb\r\n").count(), 0, "{ai}");
        assert_eq!(ai.matches("\r\nf\r\n").count(), 2, "{ai}");
    }

    /// What a view shows is masked by the view's frame only where it reaches past it.
    #[test]
    fn only_what_reaches_past_its_frame_is_masked() {
        let v = DVec2::new;
        let mut d = Drawing::new(v(100.0, 100.0));
        let pen = Pen::new(0.25);
        let window = Some(Bounds {
            min: v(10.0, 10.0),
            max: v(60.0, 60.0),
        });
        d.line("Walls", pen, v(20.0, 20.0), v(50.0, 20.0));
        d.line("Walls", pen, v(10.0, 30.0), v(60.0, 30.0));
        d.items.iter_mut().for_each(|i| i.clip = window);
        assert_eq!(text(&write(&d)).matches("\r\nq\r\n").count(), 0);
        // Text isn't cut to the frame: one that runs past it is masked.
        d.text(
            "Walls",
            pen,
            v(55.0, 40.0),
            3.5,
            Align::Left,
            "RUNS PAST THE FRAME",
        );
        d.items.iter_mut().for_each(|i| i.clip = window);
        let ai = text(&write(&d));
        assert_eq!(ai.matches("\r\nq\r\n").count(), 1, "{ai}");
        assert_eq!(ai.matches("\r\nQ\r\n").count(), 1, "{ai}");
    }

    /// A copy of a block, or a group, is an Illustrator group under its name, in its layer;
    /// what is loose is joined as ever. What lies within its view's frame has no mask.
    #[test]
    fn what_belongs_together_is_a_group_under_its_name() {
        let v = DVec2::new;
        let mut d = Drawing::new(v(100.0, 100.0));
        let pen = Pen::new(0.25);
        let window = Bounds {
            min: DVec2::ZERO,
            max: v(90.0, 90.0),
        };
        let door = Group::new("Door 36\"");
        let c = [v(10.0, 10.0), v(20.0, 10.0), v(20.0, 20.0)];
        d.push(
            "Walls",
            pen,
            Prim::Fill {
                rings: vec![c.to_vec()],
                triangles: vec![c],
                mask: false,
            },
        );
        d.line("Walls", pen, v(40.0, 40.0), v(50.0, 40.0));
        d.line("Walls", pen, c[0], c[1]);
        d.line("Walls", pen, v(50.0, 40.0), v(50.0, 50.0));
        d.line("Walls", pen, c[1], c[2]);
        for k in [0, 2, 4] {
            d.items[k].group = Some(door.clone());
        }
        for i in &mut d.items {
            i.clip = Some(window);
        }
        let ai = text(&write(&d));
        assert_eq!(ai.matches("\r\nq\r\n").count(), 0, "{ai}");
        assert_eq!(ai.matches("\r\nu\r\n").count(), 1, "{ai}");
        let body = ai.split("\r\nu\r\n").nth(1).unwrap();
        let (group, after) = body.split_once("\r\nU\r\n").unwrap();
        // The fill, and its two lines as one path.
        assert_eq!(group.matches("\r\nf").count(), 1, "{group}");
        assert_eq!(group.matches("\r\nS").count(), 1, "{group}");
        assert!(
            after.starts_with(
                "%_/ArtDictionary :\r\n%_/XMLUID : (Door_36_x22_) ; (AI10_ArtUID) ,\r\n%_;\r\n%_\r\n"
            ),
            "{after}"
        );
        // The loose lines after it, one path too.
        let (loose, _) = after.split_once("\r\nLB\r\n").unwrap();
        assert_eq!(loose.matches("\r\nS").count(), 1, "{loose}");
        let art = read(&write(&d), "loose").unwrap();
        assert_eq!((art.layers.len(), art.paths.len()), (1, 3));
    }

    #[test]
    fn a_group_of_nothing_an_illustrator_file_has_is_not_there() {
        let mut d = Drawing::new(DVec2::splat(100.0));
        let insert = Prim::Insert {
            block: "Gone".into(),
            at: DVec2::ZERO,
            angle: 0.0,
            scale: 1.0,
            mirror: false,
        };
        d.push("0", Pen::new(0.25), insert.clone());
        assert!(!text(&write(&d)).contains("\r\nu\r\n"));
        // A block's copies are groups, named after it.
        d.blocks.push(drift_draft::page::BlockDef {
            name: "Gone".into(),
            items: d.items.clone(),
        });
        assert!(!text(&write(&d)).contains("\r\nu\r\n"));
        d.blocks[0].items[0].prim = Prim::Line(DVec2::ZERO, DVec2::X);
        d.push("0", Pen::new(0.25), insert);
        let ai = text(&write(&d));
        assert_eq!(ai.matches("\r\nu\r\n").count(), 2, "{ai}");
        assert_eq!(ai.matches("(Gone) ; (AI10_ArtUID)").count(), 2, "{ai}");
    }

    #[test]
    fn a_fills_hole_runs_against_its_outline() {
        let v = DVec2::new;
        let square = |lo: f64, hi: f64| vec![v(lo, lo), v(hi, lo), v(hi, hi), v(lo, hi)];
        // Both anticlockwise as given: the hole is turned.
        let rings = oriented(&[square(0.0, 10.0), square(2.0, 8.0)]);
        assert!(area2(&rings[0]) > 0.0 && area2(&rings[1]) < 0.0);
        // An island in the hole runs with the outline again.
        let rings = oriented(&[square(2.0, 8.0), square(4.0, 6.0), square(0.0, 10.0)]);
        assert!(area2(&rings[0]) < 0.0 && area2(&rings[1]) > 0.0 && area2(&rings[2]) > 0.0);
    }

    #[test]
    fn a_fill_says_it_is_by_the_even_odd_rule() {
        // Too many rings to turn each the right way round, all given the same way.
        let v = DVec2::new;
        let square = |at: DVec2, w: f64| vec![at, at + v(w, 0.0), at + v(w, w), at + v(0.0, w)];
        let mut rings = vec![square(DVec2::ZERO, 200.0)];
        for k in 0..ORIENTED {
            let (x, y) = ((k % 25) as f64, (k / 25) as f64);
            rings.push(square(v(x, y) * 8.0 + 1.0, 4.0));
        }
        // And one ring that crosses itself, with a hole in its middle.
        let star = |k: usize| v(300.0, 100.0) + DVec2::from_angle(k as f64 * TAU * 0.4) * 50.0;
        let mut d = Drawing::new(v(400.0, 200.0));
        for rings in [rings, vec![(0..5).map(star).collect()]] {
            d.push(
                "Fills",
                Pen::new(0.25),
                Prim::Fill {
                    rings,
                    triangles: Vec::new(),
                    mask: false,
                },
            );
        }
        d.text(
            "Fills",
            Pen::new(0.25),
            v(5.0, 190.0),
            3.5,
            Align::Left,
            "A",
        );
        let ai = text(&write(&d));
        // (Said before the first of them, and still so for the next.)
        let said = ai.find("1 XR\r\n").unwrap();
        assert!(said < ai.find("*u\r\n").unwrap(), "{ai}");
        assert!(!ai.contains("0 XR"));
        let art = read(ai.as_bytes(), "loose").unwrap();
        assert!(art.paths.iter().all(|p| p.fill_rule == FillRule::EvenOdd));
        let import = crate::vector::to_import(&art, &Default::default());
        assert_eq!(import.hatches[0].loops.len(), ORIENTED + 1);
    }

    /// A drawing this long, with something of each kind near its far end.
    fn long(length: f64) -> Drawing {
        let v = DVec2::new;
        let mut d = Drawing::new(v(length, 1000.0));
        let pen = Pen::new(0.5);
        d.line("Walls", pen, DVec2::ZERO, v(length, 1000.0));
        d.line(
            "Walls",
            pen.with_type(LineType::Dashed),
            DVec2::ZERO,
            v(length, 0.0),
        );
        let center = v(length - 500.0, 500.0);
        let circle = Prim::Circle {
            center,
            radius: 400.0,
        };
        d.push("Walls", pen, circle);
        d.text("Walls", pen, center, 100.0, Align::Left, "Hall");
        d
    }

    #[test]
    fn what_is_larger_than_an_artboard_is_drawn_at_a_tenth_and_is_still_true() {
        // An artboard is 8640 points across at most: 3048 mm.
        for (length, tenth) in [(3048.0, false), (3049.0, true), (30_480.0, true)] {
            let d = long(length);
            let (ai, note) = super::write(&d).unwrap();
            assert_eq!(note, None, "{length}");
            let ai = text(&ai);
            assert_eq!(
                ai.contains("%AI24_LargeCanvasScale: 10\r\n"),
                tenth,
                "{length}"
            );
            let size = ai.split("%AI5_ArtSize: ").nth(1).unwrap();
            let across: f64 = size.split(' ').next().unwrap().parse().unwrap();
            assert!(across <= 8640.0, "{length}: {across}");
            // As it was drawn: sizes, widths, dashes and text.
            let art = read(ai.as_bytes(), "loose").unwrap();
            assert!(
                (art.size - d.size).length() < 0.01,
                "{length}: {}",
                art.size
            );
            assert!(art.paths[0].subpaths[0].segs[0].end().distance(d.size) < 1e-3);
            for p in &art.paths {
                assert!((p.stroke.as_ref().unwrap().width - 0.5).abs() < 1e-3);
            }
            let dashes = &art.paths[1].stroke.as_ref().unwrap().dashes;
            let wanted = dash_pattern(LineType::Dashed);
            assert!(
                dashes.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-3),
                "{dashes:?}"
            );
            match shapes_of(&art.paths[2].subpaths[0])[..] {
                [Shape::Circle { center, radius }] => {
                    assert!(center.distance(DVec2::new(length - 500.0, 500.0)) < 1e-3);
                    assert!((radius - 400.0).abs() < 1e-3);
                }
                ref other => panic!("{other:?}"),
            }
            let t = &art.texts[0];
            assert!((t.size * CAP_HEIGHT - 100.0).abs() < 0.1, "{t:?}");
            assert!(
                t.at.distance(DVec2::new(length - 500.0, 500.0)) < 0.01,
                "{t:?}"
            );
        }
    }

    #[test]
    fn what_no_artboard_holds_is_said_and_what_no_canvas_does_is_refused() {
        let (_, note) = super::write(&long(40_000.0)).unwrap();
        assert!(note.is_some_and(|n| n.contains("artboard")));
        assert!(super::write(&long(60_000.0)).is_err());
        for odd in [f64::NAN, f64::INFINITY, 1e30] {
            assert!(super::write(&Drawing::new(DVec2::new(odd, 10.0))).is_err());
        }
    }

    #[test]
    fn what_is_at_no_place_is_left_out_and_said() {
        let v = DVec2::new;
        let pen = Pen::new(0.25);
        for odd in [f64::NAN, f64::INFINITY, 1e30] {
            let mut d = Drawing::new(v(100.0, 100.0));
            // (It starts where the other line ends.)
            d.line("Walls", pen, v(10.0, 50.0), v(60.0, 50.0));
            d.line("Walls", pen, v(60.0, 50.0), v(odd, 5.0));
            let fill = |x: f64| Prim::Fill {
                rings: vec![vec![v(1.0, 1.0), v(x, 1.0), v(1.0, 9.0)]],
                triangles: Vec::new(),
                mask: false,
            };
            d.push("Walls", pen, fill(odd));
            d.push("Walls", pen, fill(9.0));
            let circle = |radius| Prim::Circle {
                center: v(50.0, 50.0),
                radius,
            };
            d.push("Walls", pen, circle(odd));
            d.text("Walls", pen, v(odd, 1.0), 3.5, Align::Left, "far");
            // (Seen through a frame that is nowhere.)
            d.line("Walls", pen, v(10.0, 60.0), v(60.0, 60.0));
            if let Some(item) = d.items.last_mut() {
                item.clip = Some(Bounds {
                    min: v(0.0, 0.0),
                    max: v(odd, 50.0),
                });
            }
            d.push("Walls", pen, circle(5.0));
            let (ai, note) = super::write(&d).unwrap();
            assert_eq!(
                note.as_deref(),
                Some("5 things were left out: they are too far off to draw"),
            );
            let ai = text(&ai);
            assert!(!ai.contains("NaN") && !ai.contains("inf"), "{ai}");
            let art = read(ai.as_bytes(), "loose").unwrap();
            assert_eq!((art.paths.len(), art.texts.len()), (3, 0), "{odd}");
            assert!(art.skipped.is_empty(), "{:?}", art.skipped);
        }
    }

    #[test]
    fn an_ellipses_arc_is_true() {
        // A quarter of an ellipse turned 30°, checked against the ellipse itself.
        let (c, rot) = (DVec2::new(40.0, 30.0), 30f64.to_radians());
        let major = DVec2::from_angle(rot) * 20.0;
        let prim = Prim::Ellipse {
            center: c,
            major,
            minor: 8.0,
            start: 0.4,
            sweep: 1.9,
        };
        let (start, path) = pieces(&prim).unwrap();
        let steps = steps(start, &path);
        assert_eq!(steps.len(), 3);
        let at = |t: f64| drift_core::shape::ellipse_point(c, major, 8.0, t);
        assert!(start.distance(at(0.4)) < 1e-9);
        let mut from = start;
        for step in steps {
            let Step::Cubic(a, b, p) = step else {
                panic!("a line")
            };
            // Its middle is on the ellipse: at unit radius, the point is 1 from the centre.
            let mid = (from + a * 3.0 + b * 3.0 + p) / 8.0 - c;
            let (ux, uy) = (DVec2::from_angle(rot), DVec2::from_angle(rot).perp());
            let unit = DVec2::new(mid.dot(ux) / 20.0, mid.dot(uy) / 8.0);
            assert!((unit.length() - 1.0).abs() < 1e-5, "{unit:?}");
            from = p;
        }
        assert!(from.distance(at(2.3)) < 1e-9);
    }

    /// A file as Illustrator 8 saved it, cut down: a hidden locked layer, a CMYK stroke, a
    /// spot fill at a tint, a compound path, a mask, and two lines of text.
    const ILLUSTRATOR_8: &str = "%!PS-Adobe-3.0 \r%%Creator: Adobe Illustrator(R) 8.0\r\
%%BoundingBox: 100 200 300 500\r%%HiResBoundingBox: 100 200 300 500\r\
%AI5_FileFormat 4.0\r%%EndComments\r\
%%BeginProlog\rthis is skipped 1 2 m 3 4 L S\r%%EndProlog\r\
%%BeginSetup\r%AI5_BeginPalette\r0 0 Pb\r1 1 1 1 k\rPB\r%AI5_EndPalette\r%%EndSetup\r\
%AI5_BeginLayer\r0 1 0 0 0 0 1 0 79 128 255 0 50 Lb\r(Guides) Ln\r0 A\r\
0 R\r0 0 0 1 K\r0 J 0 j 2.8346 w 4 M [5.6693 2.8346]0 d\r\
100 200 m\r300 200 L\r300 500 l\rS\r\
LB\r%AI5_EndLayer--\r\
%AI5_BeginLayer\r1 1 1 1 0 0 1 1 255 79 79 0 50 Lb\r(Guides) Ln\r0 A\r\
0 O\r0 1 1 0 (PANTONE Red) 0.5 x\r\
*u\r110 210 m\r190 210 L\r190 290 L\r110 290 L\r110 210 L\rf\r\
130 230 m\r130 270 L\r170 270 L\r170 230 L\r130 230 L\rf\r*U\r\
q\r100 200 m\r200 200 L\r200 300 L\r100 300 L\rh\rW\rn\r\
0 g\r150 250 m\r150 260 160 270 170 270 c\r160 240 150 250 V\r170 270 150 250 y\rb\rQ\r\
0 To\r0 1 -1 0 120 400 0 Tp\rTP\r0 Tr\r0 O\r1 0 0 Xa\r\
/_Helvetica-Bold 28.3465 27 -6 Tf\r34.0158 0 Tl\r2 Ta\r(Plan \\050A\\051\\r) Tx 1 0 Tk\r(1:50) Tx\r(\\r) TX\rTO\r\
LB\r%AI5_EndLayer--\r%%PageTrailer\rgsave annotatepage grestore showpage\r%%Trailer\r%%EOF\r";

    #[test]
    fn reads_what_illustrator_8_saved() {
        assert!(is_postscript(ILLUSTRATOR_8.as_bytes()));
        let art = read(ILLUSTRATOR_8.as_bytes(), "loose").unwrap();
        // The page is the bounding box: 200 × 300 pt.
        assert!((art.size - DVec2::new(200.0, 300.0) / PT).length() < 1e-9);
        // Two layers of one name are two layers; the first hidden, locked and not printed.
        assert_eq!(art.layers, ["Guides", "Guides (2)"]);
        assert_eq!(
            art.layer_flags["Guides"],
            LayerFlags {
                visible: false,
                locked: true,
                printable: false
            }
        );
        assert_eq!(art.layer_flags["Guides (2)"], LayerFlags::default());
        assert!(art.notes.iter().any(|n| n.contains("1 layer is hidden")));
        // Nothing of the prolog or the palette.
        assert_eq!(art.paths.len(), 3, "{:#?}", art.paths);
        let line = &art.paths[0];
        assert_eq!(line.layer, "Guides");
        let stroke = line.stroke.as_ref().unwrap();
        assert_eq!(stroke.color, Rgb([0, 0, 0]));
        assert!((stroke.width - 1.0).abs() < 1e-4);
        assert!((stroke.dashes[0] - 2.0).abs() < 1e-4 && (stroke.dashes[1] - 1.0).abs() < 1e-4);
        assert_eq!(line.subpaths[0].start, DVec2::ZERO);
        assert!(!line.subpaths[0].closed);
        assert!(
            line.subpaths[0].segs[1]
                .end()
                .distance(DVec2::new(200.0, 300.0) / PT)
                < 1e-9
        );
        // The spot colour (red) at half tint, as one path with its hole.
        let fill = &art.paths[1];
        assert_eq!(fill.layer, "Guides (2)");
        assert_eq!(fill.fill, Some(Rgb([255, 128, 128])));
        assert_eq!(fill.subpaths.len(), 2);
        assert!(fill.subpaths.iter().all(|s| s.closed && s.segs.len() == 3));
        // The mask isn't drawn; what it masks is, filled and stroked, with all three curves.
        let masked = &art.paths[2];
        assert_eq!(masked.fill, Some(Rgb([0, 0, 0])));
        assert!(masked.stroke.is_some());
        assert_eq!(masked.subpaths[0].segs.len(), 3);
        assert!(art.skipped.is_empty() && art.clipping == Default::default());
        // Two lines of text, turned a quarter, the second a leading on (to the right, turned).
        assert_eq!(art.texts.len(), 2);
        let (a, b) = (&art.texts[0], &art.texts[1]);
        assert_eq!((a.text.as_str(), b.text.as_str()), ("Plan (A)", "1:50"));
        assert!((a.size - 10.0).abs() < 1e-3 && (a.angle - 90.0).abs() < 1e-9);
        assert_eq!(a.align, TextAlign::Right);
        assert_eq!(a.color, Some(Rgb([255, 0, 0])));
        assert!(a.at.distance(DVec2::new(20.0, 200.0) / PT) < 1e-9);
        assert!(
            (b.at - a.at).distance(DVec2::new(12.0, 0.0)) < 1e-3,
            "{:?}",
            b.at - a.at
        );
    }

    /// A path's subpaths, each as its points.
    type Outline = Vec<Vec<(f64, f64)>>;

    /// What a file with this artwork, in points, brings in.
    fn masked(body: &str) -> (Artwork, Vec<Outline>) {
        let file = format!(
            "%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n%%HiResBoundingBox: 0 0 100 100\n\
             %%EndComments\n{body}\n%%Trailer\n"
        );
        let art = read(file.as_bytes(), "loose").unwrap();
        let at = |p: DVec2| ((p.x * PT).round(), (p.y * PT).round());
        let paths = art
            .paths
            .iter()
            .map(|p| {
                p.subpaths
                    .iter()
                    .map(|s| {
                        std::iter::once(at(s.start))
                            .chain(s.segs.iter().map(|g| at(g.end())))
                            .collect()
                    })
                    .collect()
            })
            .collect();
        (art, paths)
    }

    const MASK: &str = "10 10 m 50 10 L 50 50 L 10 50 L h W n\n";
    const LINE: &str = "0 20 m 90 20 L S\n";

    #[test]
    fn a_mask_clips_its_group_wherever_it_is_in_it() {
        let cut = vec![vec![(10.0, 20.0), (50.0, 20.0)]];
        let whole = vec![vec![(0.0, 20.0), (90.0, 20.0)]];
        // First, last, in the middle; what is outside the group isn't clipped.
        let texts = "0 To 1 0 0 1 20 20 0 Tp (in) Tx TO 0 To 1 0 0 1 60 20 0 Tp (out) Tx TO\n";
        for group in [
            format!("{MASK}{LINE}{texts}{LINE}"),
            format!("{LINE}{texts}{LINE}{MASK}"),
            format!("{LINE}{MASK}{texts}{LINE}"),
        ] {
            let (art, paths) = masked(&format!("{LINE}q\n{group}Q\n{LINE}"));
            assert_eq!(
                paths,
                [whole.clone(), cut.clone(), cut.clone(), whole.clone()]
            );
            assert_eq!(art.texts.len(), 1);
            assert_eq!(art.texts[0].text, "in");
            assert_eq!(art.clipping.trimmed, 2);
            assert!(art.skipped.is_empty());
        }
        // Never closed: to the end of its layer, or of the file.
        let layer = |body: &str| format!("1 1 1 1 Lb\n(L) Ln\n{body}LB\n");
        let (_, paths) = masked(&format!(
            "{}{}q\n{LINE}{MASK}",
            layer(&format!("q\n{MASK}{LINE}")),
            layer(LINE)
        ));
        assert_eq!(paths, [cut.clone(), whole, cut]);
    }

    #[test]
    fn masks_nest_and_can_be_compound() {
        // Clipped to both, whichever way round each group has its mask.
        let inner = "30 0 m 90 0 L 90 90 L 30 90 L h W n\n";
        for body in [
            format!("q\n{MASK}q\n{inner}{LINE}Q\n{LINE}Q\n"),
            format!("q\nq\n{LINE}{inner}Q\n{LINE}{MASK}Q\n"),
            // (A group with no mask of its own between them.)
            format!("q\nq\nq\n{LINE}{inner}Q\nQ\n{LINE}{MASK}Q\n"),
        ] {
            let (art, paths) = masked(&body);
            assert_eq!(
                paths,
                [
                    vec![vec![(30.0, 20.0), (50.0, 20.0)]],
                    vec![vec![(10.0, 20.0), (50.0, 20.0)]]
                ]
            );
            assert_eq!(art.clipping.trimmed, 2);
        }
        // A compound mask's inner path is a hole if it runs the other way round, or if the
        // file says it is either way.
        let against = "20 15 m 20 30 L 40 30 L 40 15 L h W n\n";
        let along = "20 15 m 40 15 L 40 30 L 20 30 L h W n\n";
        for (inner, rule, runs) in [
            (against, "0 XR", vec![(10.0, 20.0), (40.0, 50.0)]),
            (along, "0 XR", vec![(10.0, 50.0)]),
            (along, "1 XR", vec![(10.0, 20.0), (40.0, 50.0)]),
        ] {
            let wanted: Vec<_> = runs
                .into_iter()
                .map(|(a, b)| vec![(a, 20.0), (b, 20.0)])
                .collect();
            for body in [
                format!("q\n{rule}\n*u\n{MASK}{inner}*U\n{LINE}Q\n"),
                format!("q\n{LINE}*u\n{rule}\n{MASK}{inner}*U\nQ\n"),
            ] {
                assert_eq!(masked(&body).1, std::slice::from_ref(&wanted), "{body}");
            }
        }
    }

    #[test]
    fn text_over_a_masks_edge_comes_in_and_what_is_left_out_is_counted() {
        let text = |s: &str, x: f64, y: f64, align: u8| {
            format!("0 To 1 0 0 1 {x} {y} 0 Tp /_ArialMT 12 Tf {align} Ta ({s}) Tx TO\n")
        };
        let body = [
            text("in", 20.0, 30.0, 0),
            text("starts left of it", 5.0, 20.0, 0),
            text("ends right of it", 55.0, 30.0, 2),
            text("centred beside it", 60.0, 40.0, 1),
            text("under", 20.0, 4.0, 0),
            // Beside it, though the last is anchored at its other end.
            text("off", 52.0, 20.0, 0),
            text("off", 8.0, 20.0, 2),
            text("off", 90.0, 20.0, 2),
            text("too low", 20.0, 0.0, 0),
        ]
        .concat();
        for group in [format!("q\n{MASK}{body}Q\n"), format!("q\n{body}{MASK}Q\n")] {
            let (art, _) = masked(&group);
            let texts: Vec<_> = art.texts.iter().map(|t| t.text.as_str()).collect();
            assert_eq!(
                texts,
                [
                    "in",
                    "starts left of it",
                    "ends right of it",
                    "centred beside it",
                    "under"
                ]
            );
            assert_eq!(art.clipping.texts, 4);
            assert_eq!(art.notes, ["Clipping is applied: 4 texts left out"]);
        }
    }

    #[test]
    fn a_compound_masks_rings_that_cross_are_one_region() {
        // The second starts in the first; then neither starts in the other.
        for (rings, y, run) in [
            (
                "10 10 m 40 10 L 40 40 L 10 40 L h W n 25 25 m 60 25 L 60 60 L 25 60 L h W n",
                30.0,
                (10.0, 60.0),
            ),
            (
                "10 25 m 70 25 L 70 35 L 10 35 L h W n 30 10 m 40 10 L 40 60 L 30 60 L h W n",
                30.0,
                (10.0, 70.0),
            ),
        ] {
            let line = format!("0 {y} m 90 {y} L S\n");
            let (art, paths) = masked(&format!("q\n{line}0 XR *u\n{rings}\n*U\nQ\n"));
            assert_eq!(paths, [vec![vec![(run.0, y), (run.1, y)]]]);
            assert!(art.skipped.is_empty());
        }
    }

    #[test]
    fn a_mask_that_cant_be_applied_is_counted() {
        // One with no shape, and one in no group: what follows comes in whole.
        for body in [
            format!("q\n0 0 m 50 50 L W N\n{LINE}Q\n"),
            format!("{MASK}{LINE}"),
        ] {
            let (art, paths) = masked(&body);
            assert_eq!(paths, [vec![vec![(0.0, 20.0), (90.0, 20.0)]]]);
            assert_eq!(art.skipped[MASKS], 1);
        }
    }

    #[test]
    fn a_view_on_a_sheet_reads_back_cut_to_its_frame() {
        let v = DVec2::new;
        let mut d = Drawing::new(v(200.0, 100.0));
        let pen = Pen::new(0.25);
        d.line("Walls", pen, v(0.0, 50.0), v(200.0, 50.0));
        d.push(
            "Walls",
            pen,
            Prim::Fill {
                rings: vec![vec![v(0.0, 0.0), v(60.0, 0.0), v(60.0, 40.0), v(0.0, 40.0)]],
                triangles: Vec::new(),
                mask: false,
            },
        );
        d.text("Walls", pen, v(50.0, 60.0), 3.0, Align::Center, "in");
        d.text("Walls", pen, v(150.0, 60.0), 3.0, Align::Center, "out");
        for item in &mut d.items {
            item.clip = Some(Bounds {
                min: v(20.0, 10.0),
                max: v(100.0, 90.0),
            });
        }
        // The sheet's own line isn't in the view.
        d.line("Border", pen, v(5.0, 5.0), v(195.0, 5.0));
        let art = read(&write(&d), "loose").unwrap();
        let ends = |k: usize| {
            let s = &art.paths[k].subpaths[0];
            (s.start, s.segs.last().unwrap().end())
        };
        let near = |a: DVec2, x: f64, y: f64| a.distance(v(x, y)) < 1e-3;
        let (a, b) = ends(0);
        assert!(near(a, 20.0, 50.0) && near(b, 100.0, 50.0), "{a} {b}");
        let fill = &art.paths[1].subpaths[0];
        let corners: Vec<_> = std::iter::once(fill.start)
            .chain(fill.segs.iter().map(Seg::end))
            .collect();
        assert!((area2(&corners).abs() / 2.0 - 40.0 * 30.0).abs() < 1e-1);
        let (a, b) = ends(2);
        assert!(near(a, 5.0, 5.0) && near(b, 195.0, 5.0));
        let texts: Vec<_> = art.texts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["in"]);
        assert!(art.skipped.is_empty());
    }

    #[test]
    fn a_file_of_layers_without_end_brings_in_only_so_many() {
        let mut file = String::from("%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n%%EndComments\n");
        for k in 0..MAX_LAYERS + 20 {
            file.push_str(&format!("1 1 1 1 Lb\n(L{k}) Ln\n0 {k} m\n9 {k} L\nS\nLB\n"));
        }
        let art = read(file.as_bytes(), "loose").unwrap();
        assert_eq!(art.layers.len(), MAX_LAYERS);
        // Nothing is lost: what is on the layers past the last is on the last.
        assert_eq!(art.paths.len(), MAX_LAYERS + 20);
        let last = art.layers.last().unwrap();
        assert_eq!(art.paths.iter().filter(|p| p.layer == *last).count(), 21);
        assert!(art.notes.iter().any(|n| n.contains("more than 500 layers")));
    }

    #[test]
    fn reads_a_packed_file() {
        // Illustrator CS: the header, then everything else deflated.
        let (head, body) = ILLUSTRATOR_8.split_once("%%BeginProlog").unwrap();
        let mut packed = format!("{head}%AI12_CompressedData").into_bytes();
        let body = format!("\r%%BeginProlog{body}");
        packed.extend(miniz_oxide::deflate::compress_to_vec_zlib(
            body.as_bytes(),
            6,
        ));
        assert_eq!(
            read(&packed, "loose").unwrap(),
            read(ILLUSTRATOR_8.as_bytes(), "loose").unwrap()
        );
    }

    #[test]
    fn what_is_packed_is_unpacked_so_far_and_no_further() {
        use ruzstd::encoding::{CompressionLevel, compress_to_vec};
        let plain = vec![7u8; 300_000];
        for (mark, packed) in [
            (
                "%AI12_CompressedData",
                miniz_oxide::deflate::compress_to_vec_zlib(&plain, 6),
            ),
            (
                "%AI24_ZStandard_Data",
                compress_to_vec(&plain[..], CompressionLevel::Fastest),
            ),
        ] {
            let mut file = format!("%!PS\n{mark}").into_bytes();
            file.extend(&packed);
            assert!(file.len() < 5000, "{mark}");
            let whole = unpacked(&file, plain.len()).unwrap();
            assert_eq!(whole.len(), 5 + plain.len(), "{mark}");
            // One byte too many, and it is refused rather than cut.
            assert!(unpacked(&file, plain.len() - 1).is_err(), "{mark}");
            file.truncate(file.len() - packed.len() / 2);
            assert!(unpacked(&file, plain.len()).is_err(), "{mark}");
        }
    }

    #[test]
    fn a_large_canvas_is_ten_times_what_it_says() {
        let file = |scale: &str| {
            format!(
                "%!PS-Adobe-3.0 \n%AI5_FileFormat 14.0\n%AI3_Cropmarks: 0 0 720 720\n{scale}\
                 %%EndComments\n[3 1]0 d 2 w 72 72 m 144 72 L S\n"
            )
        };
        let small = read(file("").as_bytes(), "x").unwrap();
        let large = read(file("%AI24_LargeCanvasScale: 10\n").as_bytes(), "x").unwrap();
        assert!((large.size - small.size * 10.0).length() < 1e-9);
        let (a, b) = (&small.paths[0], &large.paths[0]);
        assert!((b.subpaths[0].start - a.subpaths[0].start * 10.0).length() < 1e-9);
        let (a, b) = (a.stroke.as_ref().unwrap(), b.stroke.as_ref().unwrap());
        assert!((b.width - a.width * 10.0).abs() < 1e-9);
        assert!((b.dashes[0] - a.dashes[0] * 10.0).abs() < 1e-9);
    }

    #[test]
    fn what_isnt_an_illustrator_file_is_said_so() {
        assert!(read(b"%PDF-1.5\n", "x").unwrap_err().contains("PDF"));
        assert!(read(b"%!PS-Adobe-3.0\n%%Creator: dvips\n", "x").is_err());
        assert!(read(b"", "x").is_err());
        // An Illustrator file with nothing in it.
        let empty = b"%!PS-Adobe-3.0 \n%%Creator: Adobe Illustrator(R) 8.0\n%%EndComments\n%%EOF\n";
        assert!(read(empty, "x").unwrap_err().contains("no artwork"));
        // Cut off mid string, mid array, mid operator: read as far as it goes.
        for cut in [
            "%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n0 0 m\n10 10 L\nS\n(unfinished",
            "%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n0 0 m\n10 10 L\nS\n[1 2",
            "%!PS-Adobe-3.0 \n%AI5_FileFormat 3\n0 0 m\n10 10 L\nS\n1 2 3 c 4 L *U LB TO Tx",
        ] {
            assert_eq!(read(cut.as_bytes(), "x").unwrap().paths.len(), 1);
        }
    }
}
