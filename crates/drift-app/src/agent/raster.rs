//! Drawing a page ([`Drawing`]) into pixels on the CPU, with tiny-skia.

use super::sketch::{Frame, Hand, SketchStyle};
use drift_core::{DVec2, Rgb, TextFont};
use drift_draft::page::{Align, Drawing, Pen, Prim};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

/// What a picture export is on, and so what it is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ground {
    /// Nothing, in the drawing's own colours.
    #[default]
    Clear,
    White,
    /// Nothing, all in white ink: to go on something dark.
    WhiteInk,
}

/// How heavy a picture export's lines are beside the drawing's own: chosen as it is exported,
/// for the look, and nothing of the drawing changes. Text and filled areas stay as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineWeights {
    /// Every line is this many times as wide.
    pub weight: f64,
    /// How far apart thin and thick are: at 0 every line is the [`Self::MIDDLE`] weight, at 1
    /// they are as drawn, and at 2 each is as many times the middle weight again.
    pub contrast: f64,
}

impl Default for LineWeights {
    fn default() -> Self {
        Self {
            weight: 1.0,
            contrast: 1.0,
        }
    }
}

impl LineWeights {
    /// The weight that contrast leaves alone (paper mm): an ordinary pen.
    pub const MIDDLE: f64 = 0.25;
    /// As light and as heavy as `weight` goes.
    pub const WEIGHTS: std::ops::RangeInclusive<f64> = 0.25..=4.0;
    /// As little and as much as `contrast` goes.
    pub const CONTRASTS: std::ops::RangeInclusive<f64> = 0.0..=2.0;

    /// How wide a line of `width` (paper mm) is drawn: no wider than [`WIDEST`], unless it
    /// already is.
    pub fn of(&self, width: f64) -> f64 {
        if *self == Self::default() || width <= 0.0 {
            return width;
        }
        let spread = Self::MIDDLE * (width / Self::MIDDLE).powf(self.contrast);
        (self.weight * spread).min(WIDEST.max(width))
    }

    /// As it is kept in the settings.
    pub fn to_pref(self) -> String {
        format!("{},{}", self.weight, self.contrast)
    }

    /// Read back from the settings: `None` for anything else, values out of range brought in.
    pub fn from_pref(text: &str) -> Option<Self> {
        let (weight, contrast) = text.split_once(',')?;
        let number = |t: &str, range: std::ops::RangeInclusive<f64>| {
            let v = t.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
            Some(v.clamp(*range.start(), *range.end()))
        };
        Some(Self {
            weight: number(weight, Self::WEIGHTS)?,
            contrast: number(contrast, Self::CONTRASTS)?,
        })
    }
}

/// No line is drawn as wide as this (paper mm), unless the drawing has it wider.
const WIDEST: f64 = 5.0;

/// How a picture export's lines are drawn: by hand or not, and how heavy. (A hand-drawn
/// look, or none, by itself is one with the drawing's own weights.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Lines {
    pub sketch: Option<SketchStyle>,
    pub weights: LineWeights,
}

impl Lines {
    /// For a picture of model page `d` at 1 : `n`: what a hand does by the picture's size
    /// goes by what is drawn.
    fn of(self, d: &Drawing, n: f64) -> Self {
        Self {
            sketch: sized(self.sketch, d, n),
            ..self
        }
    }
}

/// A hand-drawn look for a picture of model page `d` at 1 : `n`.
fn sized(sketch: Option<SketchStyle>, d: &Drawing, n: f64) -> Option<SketchStyle> {
    sketch.map(|s| s.across(drawn_size(d).max_element() / n))
}

impl From<Option<SketchStyle>> for Lines {
    fn from(sketch: Option<SketchStyle>) -> Self {
        Self {
            sketch,
            weights: LineWeights::default(),
        }
    }
}

/// A picture of a page: page millimetres (y up, from the lower left) onto pixels.
pub(crate) struct Canvas {
    pub pixmap: Pixmap,
    /// Pixels per page millimetre.
    pub k: f64,
    /// Pixels per millimetre of line width (as `k` unless the page is drawn at a scale).
    pen_k: f64,
    /// No paper: masks clear to transparent instead of painting white.
    transparent: bool,
    page_height: f64,
    /// Drawn in white, as strongly as each colour shows on paper.
    white_ink: bool,
    /// Clear pixels between the picture's edges and the page.
    inset: f64,
    /// The pixels of the whole picture left of and above this one: more than none when only
    /// part of it is drawn.
    start: [u32; 2],
    /// Only part of a picture: what is well off it needn't be drawn.
    part: bool,
    /// How heavy its lines are beside the drawing's own.
    weights: LineWeights,
}

fn color(c: Rgb, alpha: f64) -> Color {
    let [r, g, b] = c.0;
    Color::from_rgba8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn paint(c: Rgb, alpha: f64) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c, alpha));
    p.anti_alias = true;
    p
}

impl Canvas {
    /// A white page of `width` × `height` pixels showing `page_size` mm.
    pub fn new(width: u32, height: u32, page_size: DVec2) -> Option<Self> {
        let mut pixmap = Pixmap::new(width, height)?;
        pixmap.fill(Color::WHITE);
        let k = f64::from(width) / page_size.x;
        Some(Self {
            pixmap,
            k,
            pen_k: k,
            transparent: false,
            page_height: page_size.y,
            inset: 0.0,
            start: [0; 2],
            part: false,
            white_ink: false,
            weights: LineWeights::default(),
        })
    }

    /// A clear (transparent) canvas of `width` × `height` pixels showing `page_size` mm, line
    /// widths drawn at `pen_k` pixels per millimetre.
    pub fn clear(width: u32, height: u32, page_size: DVec2, pen_k: f64) -> Option<Self> {
        Some(Self {
            pixmap: Pixmap::new(width, height)?,
            k: f64::from(width) / page_size.x,
            pen_k,
            transparent: true,
            page_height: page_size.y,
            inset: 0.0,
            start: [0; 2],
            part: false,
            white_ink: false,
            weights: LineWeights::default(),
        })
    }

    /// What a colour of the drawing is drawn with.
    fn ink(&self, c: Rgb, alpha: f64) -> Paint<'static> {
        if self.white_ink {
            let (_, much) = super::sketch::off_paper(c);
            paint(super::sketch::WHITE, alpha * much)
        } else {
            paint(c, alpha)
        }
    }

    /// Wipe rings back to clear (a mask with no paper behind it).
    fn erase(&mut self, rings: &[Vec<DVec2>]) {
        let mut b = PathBuilder::new();
        for ring in rings.iter().filter(|r| r.len() >= 3) {
            let (x, y) = self.px(ring[0]);
            b.move_to(x, y);
            for p in &ring[1..] {
                let (x, y) = self.px(*p);
                b.line_to(x, y);
            }
            b.close();
        }
        if let Some(path) = b.finish() {
            let mut p = paint(Rgb([0, 0, 0]), 1.0);
            p.blend_mode = tiny_skia::BlendMode::Clear;
            self.pixmap
                .fill_path(&path, &p, FillRule::EvenOdd, Transform::identity(), None);
        }
    }

    fn px(&self, p: DVec2) -> (f32, f32) {
        (
            (p.x * self.k + self.inset - f64::from(self.start[0])) as f32,
            ((self.page_height - p.y) * self.k + self.inset - f64::from(self.start[1])) as f32,
        )
    }

    /// A picture (RGBA, rows from the top) with its top-left corner at `at` and its top and
    /// left edges along `across` and `down` (page mm).
    pub fn image(
        &mut self,
        image: &drift_core::UnderlayImage,
        at: DVec2,
        across: DVec2,
        down: DVec2,
        opacity: f64,
    ) {
        let size = (image.width, image.height);
        self.pixels(size, &image.rgba, [at, across, down], opacity, None);
    }

    /// A picture of the page (#755): what shows of it, where it lies.
    fn picture(&mut self, p: &drift_draft::page::PicturePrim) {
        let size = (p.width, p.height);
        let place = [p.at, p.across, p.down];
        self.pixels(size, &p.rgba, place, p.opacity, p.region.as_deref());
    }

    /// Pixels (RGBA, rows from the top) with their top-left corner at `at` and their top and
    /// left edges along `across` and `down` (page mm), seen through `region` if there is one.
    fn pixels(
        &mut self,
        (width, height): (u32, u32),
        rgba: &[u8],
        [at, across, down]: [DVec2; 3],
        opacity: f64,
        region: Option<&[DVec2]>,
    ) {
        struct Sized<'a> {
            width: u32,
            height: u32,
            rgba: &'a [u8],
        }
        let image = Sized {
            width,
            height,
            rgba,
        };
        let mask = match region {
            Some(region) => {
                let (Some(path), Some(mut mask)) = (
                    self.path(region, true),
                    tiny_skia::Mask::new(self.pixmap.width(), self.pixmap.height()),
                ) else {
                    return;
                };
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                Some(mask)
            }
            None => None,
        };
        let premultiplied: Vec<u8> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| {
                let a = u16::from(c[3]);
                let m = |v: u8| ((u16::from(v) * a + 127) / 255) as u8;
                [m(c[0]), m(c[1]), m(c[2]), c[3]]
            })
            .collect();
        let Some(size) = tiny_skia::IntSize::from_wh(image.width, image.height) else {
            return;
        };
        let Some(picture) = Pixmap::from_vec(premultiplied, size) else {
            return;
        };
        let o = self.px(at);
        let (a, d) = (self.px(at + across), self.px(at + down));
        let (w, h) = (image.width as f32, image.height as f32);
        let t = Transform::from_row(
            (a.0 - o.0) / w,
            (a.1 - o.1) / w,
            (d.0 - o.0) / h,
            (d.1 - o.1) / h,
            o.0,
            o.1,
        );
        let paint = tiny_skia::PixmapPaint {
            opacity: opacity.clamp(0.0, 1.0) as f32,
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        self.pixmap
            .draw_pixmap(0, 0, picture.as_ref(), &paint, t, mask.as_ref());
    }

    /// Whether any of an item could show in it, however far a hand strays.
    fn sees(&self, it: &drift_draft::page::Item, sketch: Option<SketchStyle>) -> bool {
        let mut b = it.bounds();
        if b.is_empty() {
            return true;
        }
        if let Prim::Text {
            at, height, text, ..
        } = &it.prim
        {
            // (Its box is a level line's: turned, or of several lines, it goes further.)
            let lines = text.lines().count() as f64;
            let far = DVec2::splat(b.size().max_element() + 2.0 * lines * height);
            (b.min, b.max) = (*at - far, *at + far);
        }
        let stray = ((sketch.map_or(0.0, |s| s.margin()) + WIDEST) * self.pen_k) as f32;
        let ((x0, y1), (x1, y0)) = (self.px(b.min), self.px(b.max));
        let (w, h) = (self.pixmap.width() as f32, self.pixmap.height() as f32);
        x1 > -stray && x0 < w + stray && y1 > -stray && y0 < h + stray
    }

    fn path(&self, pts: &[DVec2], closed: bool) -> Option<tiny_skia::Path> {
        let mut b = PathBuilder::new();
        let (x, y) = self.px(*pts.first()?);
        b.move_to(x, y);
        for p in &pts[1..] {
            let (x, y) = self.px(*p);
            b.line_to(x, y);
        }
        if closed {
            b.close();
        }
        b.finish()
    }

    /// A polyline `width` pixels wide, dashed in pixels when `dash` is given.
    pub fn stroke(
        &mut self,
        pts: &[DVec2],
        closed: bool,
        c: Rgb,
        width: f32,
        dash: Option<Vec<f32>>,
    ) {
        let Some(path) = self.path(pts, closed) else {
            return;
        };
        let stroke = Stroke {
            width: width.max(0.5),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash: dash.and_then(|d| StrokeDash::new(d, 0.0)),
            ..Stroke::default()
        };
        self.pixmap.stroke_path(
            &path,
            &self.ink(c, 1.0),
            &stroke,
            Transform::identity(),
            None,
        );
    }

    /// Rings filled even–odd (holes inside outlines).
    pub fn fill(&mut self, rings: &[Vec<DVec2>], c: Rgb, alpha: f64, rule: FillRule) {
        let mut b = PathBuilder::new();
        for ring in rings.iter().filter(|r| r.len() >= 3) {
            let (x, y) = self.px(ring[0]);
            b.move_to(x, y);
            for p in &ring[1..] {
                let (x, y) = self.px(*p);
                b.line_to(x, y);
            }
            b.close();
        }
        if let Some(path) = b.finish() {
            self.pixmap.fill_path(
                &path,
                &self.ink(c, alpha),
                rule,
                Transform::identity(),
                None,
            );
        }
    }

    /// An area in its colour, hiding what is under it (white ink doesn't by itself).
    fn area(&mut self, rings: &[Vec<DVec2>], c: Rgb) {
        if self.white_ink {
            self.erase(rings);
        }
        self.fill(rings, c, 1.0, FillRule::EvenOdd);
    }

    /// A round dot `radius` pixels across.
    pub fn dot(&mut self, at: DVec2, radius: f32, c: Rgb) {
        let (x, y) = self.px(at);
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.pixmap.fill_path(
                &path,
                &self.ink(c, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// A line of text `height` page mm tall (capitals) from `at` on its baseline, turned by
    /// `angle` radians; with a white `halo` (pixels) behind it to read over linework.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        text: &str,
        font: &TextFont,
        at: DVec2,
        height: f64,
        angle: f64,
        align: Align,
        c: Rgb,
        halo: f32,
    ) {
        let style = drift_draft::page::TextStyle::REGULAR;
        let font = Setting::Font(font);
        self.styled_text(text, font, style, at, height, angle, align, c, halo);
    }

    /// [`text`](Self::text) in bold, italic or both.
    #[allow(clippy::too_many_arguments)]
    fn styled_text(
        &mut self,
        text: &str,
        font: Setting<'_>,
        style: drift_draft::page::TextStyle,
        at: DVec2,
        height: f64,
        angle: f64,
        align: Align,
        c: Rgb,
        halo: f32,
    ) {
        let rings = text_rings(text, font, style, at, height, angle, align);
        if halo > 0.0 {
            for ring in &rings {
                self.stroke(ring, true, Rgb([255, 255, 255]), halo, None);
            }
        }
        self.fill(&rings, c, 1.0, FillRule::Winding);
    }

    /// Wipe a line of type, and `halo` pixels round its letters, back to `tones`.
    #[allow(clippy::too_many_arguments)]
    fn clear_text(
        &mut self,
        text: &str,
        font: Setting<'_>,
        style: drift_draft::page::TextStyle,
        at: DVec2,
        height: f64,
        angle: f64,
        align: Align,
        halo: f32,
        tones: &Pixmap,
    ) {
        let rings = text_rings(text, font, style, at, height, angle, align);
        let p = back_to(tones);
        let round = Stroke {
            width: 2.0 * halo,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        for ring in &rings {
            let Some(path) = self.path(ring, true) else {
                continue;
            };
            let t = Transform::identity();
            self.pixmap.stroke_path(&path, &p, &round, t, None);
        }
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        self.pixmap.encode_png().map_err(|e| e.to_string())
    }
}

/// A paint that puts back what `tones`, a picture of the same size, has.
pub(super) fn back_to(tones: &Pixmap) -> Paint<'_> {
    Paint {
        shader: tiny_skia::Pattern::new(
            tones.as_ref(),
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Nearest,
            1.0,
            Transform::identity(),
        ),
        blend_mode: tiny_skia::BlendMode::Source,
        anti_alias: true,
        ..Paint::default()
    }
}

/// What a line of type is set in: a font by name, or a face of the page's.
#[derive(Clone, Copy)]
pub(super) enum Setting<'a> {
    Font(&'a TextFont),
    Face(&'a drift_draft::font::Face),
}

impl Setting<'_> {
    fn width(self, text: &str, style: drift_draft::page::TextStyle, height: f64) -> f64 {
        match self {
            Self::Font(font) => {
                drift_draft::outline::styled_line_width(text, font, style.bold, height)
            }
            Self::Face(face) => face.width(text, height, style.tracking),
        }
    }
}

/// The outlines of a line of type, in page mm.
fn text_rings(
    text: &str,
    font: Setting<'_>,
    style: drift_draft::page::TextStyle,
    at: DVec2,
    height: f64,
    angle: f64,
    align: Align,
) -> Vec<Vec<DVec2>> {
    let width = font.width(text, style, height);
    let shift = match align {
        Align::Left => 0.0,
        Align::Center => width / 2.0,
        Align::Right => width,
    };
    let start = at - DVec2::from_angle(angle) * shift;
    let turned = angle.to_degrees();
    let contours = match font {
        Setting::Font(font) => {
            drift_draft::outline::styled_text_contours(text, font, style, height, start, turned)
        }
        Setting::Face(f) => {
            let tracking = style.tracking;
            let of = drift_draft::outline::contours_in(
                &f.data, f.index, text, height, start, turned, tracking,
            );
            if style.italic {
                drift_draft::outline::slanted(of, start, angle)
            } else {
                of
            }
        }
    };
    drift_draft::outline::contour_rings(&contours)
}

/// The patch of paper behind a dimension's text or an unframed note's. A picture has no paper
/// to patch with, and a box cut out of the drawing would show: so the annotation's own lines
/// stop at the patch, and what is drawn there is cleared only close round the letters, down
/// to the tone of the area they are on.
struct TextPatch {
    /// Where the patch is among the page's items.
    index: usize,
    ring: Vec<DVec2>,
    /// The items that are its text.
    texts: Vec<usize>,
}

/// How far round letters a picture is cleared, for letters 1 tall.
const HALO: f64 = 0.28;

/// The patches behind text of a page. One with a frame drawn round it isn't among them: its
/// inside is clear, as its frame says.
fn text_patches(items: &[drift_draft::page::Item]) -> Vec<TextPatch> {
    let annotation = |it: &drift_draft::page::Item| it.layer == crate::output::ANNOTATION_LAYER;
    let mut out = Vec::new();
    for (index, it) in items.iter().enumerate() {
        let Prim::Fill {
            rings, mask: true, ..
        } = &it.prim
        else {
            continue;
        };
        let [ring] = &rings[..] else { continue };
        if !annotation(it) || ring.len() < 3 {
            continue;
        }
        let bounds = |p: &[DVec2]| {
            (p.iter()).fold((DVec2::MAX, DVec2::MIN), |(l, h), p| (l.min(*p), h.max(*p)))
        };
        let (lo, hi) = bounds(ring);
        let near = (hi - lo).max_element() * 0.02;
        let (mut texts, mut framed) = (Vec::new(), false);
        // (What belongs to it follows it, up to the next one's.)
        for (k, after) in items.iter().enumerate().skip(index + 1) {
            match &after.prim {
                _ if !annotation(after) => break,
                Prim::Fill { mask: true, .. } => break,
                Prim::Text { at, .. } if inside(ring, *at) => texts.push(k),
                Prim::Polyline { points, .. } => {
                    let (l, h) = bounds(points);
                    framed |=
                        (l - lo).abs().max_element() < near && (h - hi).abs().max_element() < near;
                }
                _ => {}
            }
        }
        if !texts.is_empty() && !framed {
            out.push(TextPatch {
                index,
                ring: ring.clone(),
                texts,
            });
        }
    }
    out
}

/// Whether `p` is in a convex ring, whichever way it goes round.
fn inside(ring: &[DVec2], p: DVec2) -> bool {
    let next = ring.iter().cycle().skip(1);
    let (mut left, mut right) = (false, false);
    for (a, b) in ring.iter().zip(next) {
        let side = (*b - *a).perp_dot(p - *a);
        left |= side > 0.0;
        right |= side < 0.0;
    }
    !(left && right)
}

/// The parts of a line outside a convex ring.
fn outside(line: &[DVec2], ring: &[DVec2]) -> Vec<Vec<DVec2>> {
    let area: f64 = (ring.iter().zip(ring.iter().cycle().skip(1)))
        .map(|(a, b)| a.perp_dot(*b))
        .sum();
    let mut out: Vec<Vec<DVec2>> = Vec::new();
    let mut add = |a: DVec2, b: DVec2| match out.last_mut() {
        Some(l) if l.last() == Some(&a) => l.push(b),
        _ => out.push(vec![a, b]),
    };
    for s in line.windows(2) {
        let (a, b) = (s[0], s[1]);
        // How much of it is inside every edge.
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        for (p, q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let side = |x: DVec2| (*q - *p).perp_dot(x - *p) * area.signum();
            let (u, v) = (side(a), side(b));
            if u < 0.0 && v < 0.0 {
                to = -1.0;
            } else if u < 0.0 {
                from = from.max(u / (u - v));
            } else if v < 0.0 {
                to = to.min(u / (u - v));
            }
        }
        if from >= to {
            add(a, b);
            continue;
        }
        if from > 0.0 {
            add(a, a.lerp(b, from));
        }
        if to < 1.0 {
            add(a.lerp(b, to), b);
        }
    }
    out
}

/// Points along a primitive's curve, in page mm.
pub(super) fn prim_polyline(prim: &Prim) -> Option<(Vec<DVec2>, bool)> {
    let tol = drift_core::tolerance::FLATTEN_MM;
    Some(match prim {
        Prim::Line(a, b) => (vec![*a, *b], false),
        Prim::Polyline { points, closed } => (points.clone(), *closed),
        Prim::Circle { center, radius } => (
            drift_core::Shape::Circle {
                center: *center,
                radius: *radius,
            }
            .flatten(tol),
            true,
        ),
        Prim::Arc { .. } | Prim::Ellipse { .. } | Prim::Bezier { .. } => {
            (drift_draft::page::prim_points(prim), false)
        }
        _ => return None,
    })
}

/// Line widths (page mm) and dash patterns into pixels.
fn pen_px(canvas: &Canvas, pen: &Pen, line_type_scale: f64) -> (f32, Option<Vec<f32>>) {
    let width = ((canvas.weights.of(pen.width) * canvas.pen_k) as f32).max(1.0);
    let pattern = drift_draft::page::dash_pattern(pen.line_type);
    let dash = (!pattern.is_empty()).then(|| {
        pattern
            .iter()
            .map(|d| ((d.abs() * canvas.k * line_type_scale) as f32).max(1.0))
            .collect()
    });
    (width, dash)
}

/// Draw a page, with `between` drawn over its filled areas and under everything else (as the
/// canvas draws underlays).
pub(crate) fn draw_over(canvas: &mut Canvas, d: &Drawing, between: impl FnOnce(&mut Canvas)) {
    draw(canvas, d, between, None);
}

/// [`draw_over`], by hand when a `sketch` style is given.
fn draw(
    canvas: &mut Canvas,
    d: &Drawing,
    between: impl FnOnce(&mut Canvas),
    sketch: Option<SketchStyle>,
) {
    let d = d.exploded();
    let mut hand = sketch.map(|style| {
        let paper = canvas.k / canvas.pen_k;
        let frame = Frame {
            paper,
            px: canvas.pen_k,
            inset: canvas.inset,
            start: canvas.start,
            height: canvas.page_height * paper,
        };
        Hand::new(style, frame, &d, canvas.white_ink).weighted(canvas.weights)
    });
    let lts = if d.line_type_scale > 0.0 {
        d.line_type_scale
    } else {
        1.0
    };
    // Patches behind text, where there is no paper.
    let patches = if canvas.transparent {
        text_patches(&d.items)
    } else {
        Vec::new()
    };
    // The picture with its areas and none of its lines: what is left round those letters.
    let tones = (!patches.is_empty())
        .then(|| {
            let mut areas = Drawing::new(d.size);
            areas.items = (d.items.iter())
                .filter(|it| {
                    matches!(it.prim, Prim::Fill { .. })
                        && it.layer != crate::output::ANNOTATION_LAYER
                })
                .cloned()
                .collect();
            let mut c = Canvas {
                pixmap: Pixmap::new(canvas.pixmap.width(), canvas.pixmap.height())?,
                ..*canvas
            };
            // (A plain `fn`, so this has one type however deep it is called.)
            let nothing: fn(&mut Canvas) = |_| {};
            draw(&mut c, &areas, nothing, sketch);
            Some(c.pixmap)
        })
        .flatten();
    // The fills at the bottom go under `between`. From the first mask on, fills keep their
    // place (one over a mask isn't hidden by it), and so do those that come after a curve or
    // a text: in a drawing whose fills cover what is beneath them, a fill on a higher layer
    // is drawn over the lines and text of the layers under it, as the canvas draws it.
    let in_place_from = d
        .items
        .iter()
        .position(|it| {
            !matches!(
                it.prim,
                Prim::Fill { mask: false, .. } | Prim::Picture(_) | Prim::Insert { .. }
            )
        })
        .unwrap_or(d.items.len());
    let seen: Vec<bool> = (d.items.iter())
        .map(|it| !canvas.part || canvas.sees(it, sketch))
        .collect();
    for (it, _) in (d.items[..in_place_from].iter().zip(&seen)).filter(|(_, seen)| **seen) {
        if let Prim::Fill { rings, .. } = &it.prim {
            match &mut hand {
                Some(hand) => hand.fill(&mut canvas.pixmap, rings, it.pen.color),
                None => canvas.area(rings, it.pen.color),
            }
        }
    }
    between(canvas);
    for (k, it) in d.items.iter().enumerate() {
        match &it.prim {
            _ if !seen[k] => {}
            Prim::Fill { mask: false, .. } if k < in_place_from => {}
            Prim::Fill { mask: true, .. } if patches.iter().any(|p| p.index == k) => {
                let texts = (patches.iter().filter(|p| p.index == k)).flat_map(|p| &p.texts);
                for text in texts {
                    draw_text(canvas, hand.as_mut(), &d, &d.items[*text], tones.as_ref());
                }
            }
            Prim::Fill {
                rings, mask: true, ..
            } if canvas.transparent => match &hand {
                Some(hand) => hand.erase(&mut canvas.pixmap, rings),
                None => canvas.erase(rings),
            },
            Prim::Fill {
                rings, mask: false, ..
            } if hand.is_some() => {
                if let Some(hand) = &mut hand {
                    hand.fill(&mut canvas.pixmap, rings, it.pen.color);
                }
            }
            Prim::Fill { rings, mask, .. } => {
                let c = if *mask {
                    Rgb([255, 255, 255])
                } else {
                    it.pen.color
                };
                canvas.area(rings, c);
            }
            Prim::Text { .. } => draw_text(canvas, hand.as_mut(), &d, it, None),
            Prim::Insert { .. } => {}
            Prim::Picture(p) => canvas.picture(p),
            prim => {
                let Some((pts, closed)) = prim_polyline(prim) else {
                    continue;
                };
                // An annotation's lines stop at the patches still to come.
                let mut cut = Vec::new();
                if it.layer == crate::output::ANNOTATION_LAYER {
                    for p in patches.iter().filter(|p| p.index > k) {
                        let whole = cut.is_empty();
                        let mut line = pts.clone();
                        if closed && let Some(first) = pts.first() {
                            line.push(*first);
                        }
                        let from = if whole {
                            vec![line.clone()]
                        } else {
                            cut.clone()
                        };
                        let left: Vec<_> = from.iter().flat_map(|l| outside(l, &p.ring)).collect();
                        if whole && left.len() == 1 && left[0] == line {
                            continue;
                        }
                        cut = left;
                        if cut.is_empty() {
                            break;
                        }
                    }
                }
                let pieces = if cut.is_empty() {
                    vec![(pts, closed)]
                } else {
                    cut.into_iter().map(|l| (l, false)).collect()
                };
                for (pts, closed) in pieces {
                    if let Some(hand) = &mut hand {
                        let pattern = drift_draft::page::dash_pattern(it.pen.line_type);
                        let to_paper = lts * canvas.k / canvas.pen_k;
                        let dash = (!pattern.is_empty())
                            .then(|| pattern.iter().map(|d| d.abs() * to_paper).collect());
                        hand.stroke(&mut canvas.pixmap, &pts, closed, &it.pen, dash);
                    } else {
                        let (w, dash) = pen_px(canvas, &it.pen, lts);
                        canvas.stroke(&pts, closed, it.pen.color, w, dash);
                    }
                }
            }
        }
    }
}

/// Draw a text item, by hand if there's a letter for each of its characters; or, given
/// the picture's `tones`, wipe where it goes and close round its letters back to them.
fn draw_text(
    canvas: &mut Canvas,
    mut hand: Option<&mut Hand>,
    d: &Drawing,
    it: &drift_draft::page::Item,
    tones: Option<&Pixmap>,
) {
    let Prim::Text {
        at,
        height,
        angle,
        align,
        text,
        style,
        font,
    } = &it.prim
    else {
        return;
    };
    // (Text that names no font is in the page's.)
    let page = match font {
        Some(_) => None,
        None => Some(
            d.font
                .clone()
                .unwrap_or_else(drift_draft::font::standard_font),
        ),
    };
    let face = match (font, &page) {
        (Some(font), _) => Setting::Font(font),
        (None, Some(page)) => Setting::Face(page.face(style.bold)),
        (None, None) => Setting::Font(&TextFont::Sans),
    };
    let halo = HALO * height;
    for (i, line) in text.lines().enumerate() {
        let down = DVec2::from_angle(*angle - std::f64::consts::FRAC_PI_2)
            * (i as f64 * height * drift_core::SketchText::SPACING);
        if let Some(hand) = hand.as_deref_mut() {
            let line = super::sketch::Line {
                text: line,
                at: *at + down,
                height: *height,
                width: face.width(line, *style, *height),
                angle: *angle,
                align: *align,
                look: *style,
                color: it.pen.color,
            };
            if hand.letter(&mut canvas.pixmap, &line, tones.map(|t| (halo, t))) {
                continue;
            }
        }
        if let Some(tones) = tones {
            let px = (halo * canvas.k) as f32;
            canvas.clear_text(
                line,
                face,
                *style,
                *at + down,
                *height,
                *angle,
                *align,
                px,
                tones,
            );
        } else {
            let c = it.pen.color;
            canvas.styled_text(
                line,
                face,
                *style,
                *at + down,
                *height,
                *angle,
                *align,
                c,
                0.0,
            );
        }
    }
}

/// Millimetres in an inch.
const INCH: f64 = 25.4;
/// Auto size: as it prints at 300 ppi, enlarged or reduced so its longer side is
/// [`LEAST_PX`] to [`MOST_PX`].
const AUTO_PPI: f64 = 300.0;
const LEAST_PX: f64 = 3000.0;
const MOST_PX: f64 = 6000.0;
/// The most pixels a picture export has (64 MP) and its longest side: bigger asks are
/// reduced to fit.
const MAX_PIXELS: f64 = 64.0e6;
const MAX_SIDE: f64 = 16_000.0;
/// Clear pixels left round the drawing after cropping.
const PAD_PX: u32 = 8;

/// How big a picture export is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PngSize {
    /// 3000 to 6000 pixels on its longer side.
    Auto,
    /// Pixels per inch of paper, as it prints at the drawing scale.
    Ppi(f64),
    /// The picture's width in pixels, its height following.
    Width(u32),
    /// The picture's height in pixels, its width following.
    Height(u32),
}

/// What a picture export of a page will be: pixels per paper mm, its size in pixels (as
/// near as can be told before drawing), and whether it was reduced to the most Drift makes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PngPlan {
    pub pen_k: f64,
    pub width: u32,
    pub height: u32,
    pub reduced: bool,
}

impl PngPlan {
    /// Pixels per inch of paper at the drawing scale.
    pub fn ppi(&self) -> f64 {
        self.pen_k * INCH
    }
}

/// What's drawn on a model page `d` (mm), without the page's margin.
fn drawn_size(d: &Drawing) -> DVec2 {
    let b = d.bounds();
    let s = b.size();
    if b.min.x <= b.max.x && s.min_element() >= 0.0 && s.max_element() > 0.0 {
        s
    } else {
        d.size
    }
}

/// Plan a picture of model page `d` (1 : 1, annotations for 1 : `n`) at `size`.
pub(crate) fn png_plan(d: &Drawing, n: f64, size: PngSize) -> Option<PngPlan> {
    let n = if n > 0.0 { n } else { 1.0 };
    let drawn = drawn_size(d) / n; // paper mm
    if drawn.max_element() <= 0.0 {
        return None;
    }
    let pad = f64::from(2 * PAD_PX);
    let mut pen_k = match size {
        PngSize::Auto => {
            let k = AUTO_PPI / INCH;
            let long = drawn.max_element() * k;
            k * long.clamp(LEAST_PX, MOST_PX) / long
        }
        PngSize::Ppi(ppi) => ppi.max(1.0) / INCH,
        PngSize::Width(w) => (f64::from(w) - pad).max(1.0) / drawn.x.max(1e-6),
        PngSize::Height(h) => (f64::from(h) - pad).max(1.0) / drawn.y.max(1e-6),
    };
    // The page drawn (before cropping) is what has to fit in memory.
    let page = d.size / n;
    let fit = (MAX_PIXELS / (page.x * page.y * pen_k * pen_k))
        .sqrt()
        .min(MAX_SIDE / (page.max_element() * pen_k));
    let reduced = fit < 1.0;
    if reduced {
        pen_k *= fit;
    }
    let side = |mm: f64| (mm * pen_k).round().max(1.0) as u32 + 2 * PAD_PX;
    let (mut width, mut height) = (side(drawn.x), side(drawn.y));
    if !reduced {
        match size {
            PngSize::Width(w) => width = w,
            PngSize::Height(h) => height = h,
            _ => {}
        }
    }
    Some(PngPlan {
        pen_k,
        width,
        height,
        reduced,
    })
}

/// Draw model page `d` at `pen_k` pixels per paper mm: all of it, or the `part` of its
/// picture from the first pixel given, as many across and down as the second.
fn draw_page(
    d: &Drawing,
    n: f64,
    pen_k: f64,
    white_ink: bool,
    lines: Lines,
    part: Option<([u32; 2], [u32; 2])>,
) -> Result<Pixmap, String> {
    let sketch = lines.sketch;
    let (start, [w, h]) = part.unwrap_or(([0; 2], page_pixels(d, n, pen_k, sketch)));
    let mut canvas = Canvas::clear(w, h, d.size, pen_k).ok_or("the picture is too big")?;
    canvas.k = pen_k / n;
    canvas.inset = page_inset(pen_k, sketch);
    canvas.start = start;
    canvas.part = part.is_some();
    canvas.white_ink = white_ink;
    canvas.weights = lines.weights;
    draw(&mut canvas, d, |_| {}, sketch);
    Ok(canvas.pixmap)
}

/// Pixels left round a page for what a hand draws past it.
fn page_inset(pen_k: f64, sketch: Option<SketchStyle>) -> f64 {
    sketch.map_or(0.0, |s| (s.margin() * pen_k).ceil())
}

/// The size in pixels of a whole page's picture, before it is cropped.
fn page_pixels(d: &Drawing, n: f64, pen_k: f64, sketch: Option<SketchStyle>) -> [u32; 2] {
    let inset = page_inset(pen_k, sketch);
    let k = pen_k / n;
    [d.size.x, d.size.y].map(|mm| ((mm * k + 2.0 * inset).ceil() as u32).max(1))
}

/// Draw model page `d` cropped to what's drawn, at `pen_k` pixels per paper mm; and where
/// the page's top left is from the picture's (pixels).
fn draw_cropped(
    d: &Drawing,
    n: f64,
    pen_k: f64,
    white_ink: bool,
    lines: Lines,
) -> Result<(Pixmap, DVec2), String> {
    let page = draw_page(d, n, pen_k, white_ink, lines, None)?;
    let (picture, from) = crop(&page, PAD_PX).ok_or("nothing to draw")?;
    Ok((
        picture,
        DVec2::splat(page_inset(pen_k, lines.sketch)) - from,
    ))
}

/// A model page (`d`, at 1 : 1 with its annotations and line types sized for 1 : `n`) as a
/// PNG for slides and Canva, as it prints at 1 : `n` at the `size` asked for: cropped to
/// what's drawn, on the `ground` asked for, with its pixels per inch
/// written in it. A width or height asked for is the picture's own, exactly.
pub(crate) fn model_png(
    d: &Drawing,
    n: f64,
    size: PngSize,
    ground: Ground,
    lines: impl Into<Lines>,
) -> Result<Vec<u8>, String> {
    let (pixmap, ppi) = model_picture(d, n, size, ground, lines)?;
    let png = pixmap.encode_png().map_err(|e| e.to_string())?;
    Ok(with_ppi(png, ppi))
}

/// [`model_png`]'s picture (premultiplied, as tiny-skia keeps it) and its pixels per inch.
pub(crate) fn model_picture(
    d: &Drawing,
    n: f64,
    size: PngSize,
    ground: Ground,
    lines: impl Into<Lines>,
) -> Result<(Pixmap, f64), String> {
    let n = if n > 0.0 { n } else { 1.0 };
    let lines = lines.into().of(d, n);
    let white_ink = ground == Ground::WhiteInk;
    let plan = png_plan(d, n, size).ok_or("nothing to draw")?;
    let (mut pixmap, _) = draw_cropped(d, n, plan.pen_k, white_ink, lines)?;
    let mut ppi = plan.ppi();
    // An exact width or height: what's drawn measured, drawn again to fit, then set in a
    // picture of just that size.
    let target = match size {
        PngSize::Width(w) if !plan.reduced => Some((w, pixmap.width())),
        PngSize::Height(h) if !plan.reduced => Some((h, pixmap.height())),
        _ => None,
    };
    if let Some((want, got)) = target {
        let pad = 2 * PAD_PX;
        if got != want && got > pad && want > pad {
            let k = plan.pen_k * f64::from(want - pad) / f64::from(got - pad);
            (pixmap, _) = draw_cropped(d, n, k, white_ink, lines)?;
            ppi = k * INCH;
        }
        let (w, h) = match size {
            PngSize::Width(w) => (w, pixmap.height()),
            _ => (pixmap.width(), want),
        };
        let mut exact = Pixmap::new(w, h).ok_or("the picture is too big")?;
        let dx = (i64::from(w) - i64::from(pixmap.width())) / 2;
        let dy = (i64::from(h) - i64::from(pixmap.height())) / 2;
        exact.draw_pixmap(
            dx as i32,
            dy as i32,
            pixmap.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        pixmap = exact;
    }
    if ground == Ground::White {
        let mut paper = Pixmap::new(pixmap.width(), pixmap.height()).ok_or("too big")?;
        paper.fill(Color::WHITE);
        paper.draw_pixmap(
            0,
            0,
            pixmap.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        pixmap = paper;
    }
    Ok((pixmap, ppi))
}

/// A picture to look at while choosing how it is drawn, and where it is on the page: in
/// paper mm, right and down from the page's top left.
pub(crate) struct Preview {
    pub pixmap: Pixmap,
    pub at: DVec2,
    /// Pixels per paper mm.
    pub pen_k: f64,
}

impl Preview {
    /// The size of what is drawn in all of a picture, without the clear pixels round it (mm).
    pub fn drawn(&self) -> DVec2 {
        self.size() - DVec2::splat(f64::from(2 * PAD_PX) / self.pen_k)
    }

    /// Its width and height on paper (mm).
    pub fn size(&self) -> DVec2 {
        DVec2::new(self.pixmap.width().into(), self.pixmap.height().into()) / self.pen_k
    }
}

/// Pixels per paper mm of the picture [`model_picture`] makes at an exact width or height
/// (`size`, not reduced), as near as `drawn`, all that is drawn as measured (paper mm), says.
/// Before drawing, [`png_plan`] goes by text's boxes and knows nothing of what a hand adds.
pub(crate) fn exact_pen_k(size: PngSize, drawn: DVec2) -> Option<f64> {
    let pad = f64::from(2 * PAD_PX);
    let (px, mm) = match size {
        PngSize::Width(w) => (w, drawn.x),
        PngSize::Height(h) => (h, drawn.y),
        PngSize::Auto | PngSize::Ppi(_) => return None,
    };
    (mm > 0.0 && f64::from(px) > pad).then(|| (f64::from(px) - pad) / mm)
}

/// Pixels per paper mm that make a page's picture no more than `most` pixels.
pub(crate) fn fitting(d: &Drawing, n: f64, most: DVec2, sketch: Option<SketchStyle>) -> f64 {
    let n = if n > 0.0 { n } else { 1.0 };
    let stray = sized(sketch, d, n).map_or(0.0, |s| 2.0 * s.margin());
    let page = (d.size / n + DVec2::splat(stray)).max(DVec2::splat(1e-6));
    (most / page).min_element()
}

/// A model page as [`model_picture`] draws it at `pen_k` pixels per paper mm.
pub(crate) fn preview(
    d: &Drawing,
    n: f64,
    pen_k: f64,
    white_ink: bool,
    lines: impl Into<Lines>,
) -> Result<Preview, String> {
    let n = if n > 0.0 { n } else { 1.0 };
    if d.size.min_element() <= 0.0 || pen_k <= 0.0 {
        return Err("nothing to draw".into());
    }
    let (pixmap, page) = draw_cropped(d, n, pen_k, white_ink, lines.into().of(d, n))?;
    Ok(Preview {
        pixmap,
        at: -page / pen_k,
        pen_k,
    })
}

/// The part of a model page's picture from `lo` to `hi` (paper mm, as [`Preview::at`]) at
/// `pen_k` pixels per paper mm: the very pixels [`model_picture`] makes there at that size.
/// `None` when it is all off the page.
pub(crate) fn preview_part(
    d: &Drawing,
    n: f64,
    pen_k: f64,
    [lo, hi]: [DVec2; 2],
    white_ink: bool,
    lines: impl Into<Lines>,
) -> Option<Preview> {
    let n = if n > 0.0 { n } else { 1.0 };
    let lines = lines.into().of(d, n);
    let sketch = lines.sketch;
    let inset = page_inset(pen_k, sketch);
    let page = page_pixels(d, n, pen_k, sketch);
    let clamped = |v: f64, most: u32| v.clamp(0.0, f64::from(most)) as u32;
    let pixel = |p: DVec2| {
        let q = p * pen_k + DVec2::splat(inset);
        [clamped(q.x.round(), page[0]), clamped(q.y.round(), page[1])]
    };
    let (from, to) = (pixel(lo), pixel(hi));
    if to[0] <= from[0] || to[1] <= from[1] {
        return None;
    }
    // (Paint looks at what is round it, so a little more is drawn and cut off.)
    let more = sketch.map_or(0, |_| super::sketch::reach(pen_k));
    let start = from.map(|v| v.saturating_sub(more));
    let end = [0, 1].map(|i| (to[i] + more).min(page[i]));
    let size = [end[0] - start[0], end[1] - start[1]];
    let drawn = draw_page(d, n, pen_k, white_ink, lines, Some((start, size))).ok()?;
    let pixmap = cut(
        &drawn,
        [from[0] - start[0], from[1] - start[1]],
        [to[0] - from[0], to[1] - from[1]],
    )?;
    Some(Preview {
        pixmap,
        at: (DVec2::new(from[0].into(), from[1].into()) - DVec2::splat(inset)) / pen_k,
        pen_k,
    })
}

/// The pixels of `p` from `at`, `size` of them across and down.
fn cut(p: &Pixmap, at: [u32; 2], size: [u32; 2]) -> Option<Pixmap> {
    let mut out = Pixmap::new(size[0], size[1])?;
    out.draw_pixmap(
        -(at[0] as i32),
        -(at[1] as i32),
        p.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Some(out)
}

/// A picture's pixels as straight (not premultiplied) RGBA bytes, for the clipboard.
pub(crate) fn straight_rgba(p: &Pixmap) -> Vec<u8> {
    p.pixels()
        .iter()
        .flat_map(|px| {
            let c = px.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// A PNG with its pixels per inch written in (a pHYs chunk after the header), so other
/// programs place it at its printed size.
fn with_ppi(png: Vec<u8>, ppi: f64) -> Vec<u8> {
    // Signature (8) then IHDR: length (4), type (4), data (13), CRC (4).
    const AFTER_IHDR: usize = 8 + 4 + 4 + 13 + 4;
    if png.len() < AFTER_IHDR || &png[12..16] != b"IHDR" {
        return png;
    }
    let per_metre = (ppi / 0.0254).round() as u32;
    let mut chunk = Vec::with_capacity(21);
    chunk.extend_from_slice(&9u32.to_be_bytes());
    chunk.extend_from_slice(b"pHYs");
    chunk.extend_from_slice(&per_metre.to_be_bytes());
    chunk.extend_from_slice(&per_metre.to_be_bytes());
    chunk.push(1); // the unit is the metre
    let crc = crc32(&chunk[4..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    let mut out = png;
    out.splice(AFTER_IHDR..AFTER_IHDR, chunk);
    out
}

/// The CRC-32 PNG chunks carry (ISO 3309).
fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// The pixels with anything drawn (alpha above zero), with `pad` clear pixels round them; and
/// where they start in `p`.
fn crop(p: &Pixmap, pad: u32) -> Option<(Pixmap, DVec2)> {
    let w = p.width();
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (i, px) in p.pixels().iter().enumerate() {
        if px.alpha() > 0 {
            let (x, y) = (i as u32 % w, i as u32 / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if x0 > x1 {
        return None;
    }
    let (cw, ch) = (x1 - x0 + 1 + 2 * pad, y1 - y0 + 1 + 2 * pad);
    let mut out = Pixmap::new(cw, ch)?;
    out.draw_pixmap(
        pad as i32 - x0 as i32,
        pad as i32 - y0 as i32,
        p.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    let from = DVec2::new(x0.into(), y0.into()) - DVec2::splat(pad.into());
    Some((out, from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_draft::page::Item;

    fn item(prim: Prim) -> Item {
        Item {
            layer: "0".into(),
            pen: Pen::new(0.35),
            prim,
            clip: None,
            hatch: false,
            group: None,
        }
    }

    fn square_page() -> Drawing {
        let mut d = Drawing::new(DVec2::new(110.0, 60.0));
        let pts = vec![
            DVec2::new(5.0, 5.0),
            DVec2::new(105.0, 5.0),
            DVec2::new(105.0, 55.0),
            DVec2::new(5.0, 55.0),
        ];
        d.items.push(item(Prim::Polyline {
            points: pts,
            closed: true,
        }));
        d
    }

    #[test]
    fn a_dimensions_text_clears_only_round_its_letters() {
        // A line of the drawing passes high through a dimension's patch, clear of its
        // letters; the dimension's own line passes through its middle.
        let layer = |mut it: Item| {
            it.layer = crate::output::ANNOTATION_LAYER.into();
            it
        };
        let across = |y: f64| Prim::Line(DVec2::new(5.0, y), DVec2::new(105.0, y));
        let corners = [(40.0, 20.0), (70.0, 20.0), (70.0, 40.0), (40.0, 40.0)];
        let mut d = Drawing::new(DVec2::new(110.0, 60.0));
        d.items = vec![
            item(across(38.0)),
            item(across(55.0)),
            layer(item(across(30.0))),
            layer(item(Prim::Fill {
                rings: vec![corners.map(DVec2::from).to_vec()],
                triangles: Vec::new(),
                mask: true,
            })),
            layer(item(Prim::Text {
                at: DVec2::new(50.0, 28.0),
                height: 4.0,
                angle: 0.0,
                align: Align::Left,
                text: "42".into(),
                style: drift_draft::page::TextStyle::REGULAR,
                font: None,
            })),
        ];
        let ruled = SketchStyle {
            looseness: 0.0,
            overshoot: 0.0,
            ..SketchStyle::default()
        };
        for sketch in [None, Some(ruled)] {
            let k = fitting(&d, 1.0, DVec2::new(1100.0, 6000.0), sketch);
            let pixmap = preview(&d, 1.0, k, false, sketch).unwrap().pixmap;
            // (Cropped to the lines: 100 mm across, the top one 25 above the bottom one.)
            let k = f64::from(pixmap.width() - 2 * PAD_PX) / 100.0;
            let ink = |x: f64, y: f64| {
                let (px, py) = ((x - 5.0) * k, (55.0 - y) * k);
                (-4..=4).any(|dy| {
                    let at = f64::from(PAD_PX) + py + f64::from(dy);
                    let p = pixmap.pixel(PAD_PX + px as u32, at.max(0.0) as u32);
                    p.is_some_and(|p| p.alpha() > 60)
                })
            };
            assert!(ink(60.0, 38.0), "{sketch:?}: the drawing's line goes on");
            assert!(ink(20.0, 30.0), "{sketch:?}: the dimension's line is there");
            assert!(!ink(45.0, 30.0), "{sketch:?}: and stops at its text");
            assert!(!ink(65.0, 30.0), "{sketch:?}: on both sides");
        }
    }

    #[test]
    fn a_dimensions_text_keeps_the_tone_it_is_on() {
        let whole = [(5.0, 5.0), (105.0, 5.0), (105.0, 55.0), (5.0, 55.0)].map(DVec2::from);
        let patch = [(40.0, 20.0), (70.0, 20.0), (70.0, 40.0), (40.0, 40.0)].map(DVec2::from);
        let fill = |ring: [DVec2; 4], mask| {
            item(Prim::Fill {
                rings: vec![ring.to_vec()],
                triangles: Vec::new(),
                mask,
            })
        };
        let mut d = Drawing::new(DVec2::new(110.0, 60.0));
        let mut tint = fill(whole, false);
        tint.pen = tint.pen.with_color(Rgb([200, 220, 230]));
        let mut mask = fill(patch, true);
        mask.layer = crate::output::ANNOTATION_LAYER.into();
        let mut text = item(Prim::Text {
            at: DVec2::new(50.0, 28.0),
            height: 4.0,
            angle: 0.0,
            align: Align::Left,
            text: "42".into(),
            style: drift_draft::page::TextStyle::REGULAR,
            font: None,
        });
        text.layer = crate::output::ANNOTATION_LAYER.into();
        d.items = vec![tint, mask, text];
        let k = fitting(&d, 1.0, DVec2::new(1100.0, 6000.0), None);
        let p = preview(&d, 1.0, k, false, None).unwrap().pixmap;
        let clear = (100..500)
            .flat_map(|y| (100..900).map(move |x| (x, y)))
            .filter(|(x, y)| p.pixel(*x, *y).is_none_or(|p| p.alpha() < 255))
            .count();
        assert_eq!(clear, 0, "no holes in the tint");
    }

    #[test]
    fn white_ink_is_all_white_and_as_strong_as_the_colour_was_dark() {
        use super::super::sketch::Medium;
        let whole = [(5.0, 5.0), (105.0, 5.0), (105.0, 55.0), (5.0, 55.0)].map(DVec2::from);
        let mut d = square_page();
        let mut tint = item(Prim::Fill {
            rings: vec![whole.to_vec()],
            triangles: Vec::new(),
            mask: false,
        });
        tint.pen = tint.pen.with_color(Rgb([150, 170, 190]));
        d.items.insert(0, tint);
        let by_hand = SketchStyle::PRESETS.map(|(_, _, s)| Some(s));
        for sketch in [None].into_iter().chain(by_hand) {
            let size = PngSize::Width(600);
            let p = decode(&model_png(&d, 1.0, size, Ground::WhiteInk, sketch).unwrap());
            let seen = p.pixels().iter().filter(|p| p.alpha() > 40);
            for px in seen.map(|p| p.demultiply()) {
                let least = px.red().min(px.green()).min(px.blue());
                assert!(least >= 250, "{sketch:?}: {px:?}");
            }
            // The outline is strong, the tint in the middle isn't.
            let most = p.pixels().iter().map(|p| p.alpha()).max().unwrap();
            assert!(most > 200, "{sketch:?}: {most}");
            let middle = p.pixel(p.width() / 2, p.height() / 2).unwrap().alpha();
            assert!(middle < 170, "{sketch:?}: {middle}");
            if sketch.is_none_or(|s| s.medium == Medium::Felt) {
                assert!(middle > 10, "{sketch:?}: {middle}");
            }
        }
    }

    #[test]
    fn a_line_is_cut_where_it_crosses_a_patch() {
        let ring = [(4.0, -1.0), (6.0, -1.0), (6.0, 1.0), (4.0, 1.0)].map(DVec2::from);
        let line = [DVec2::ZERO, DVec2::new(10.0, 0.0)];
        let cut = outside(&line, &ring);
        assert_eq!(cut.len(), 2);
        assert!(cut[0][1].distance(DVec2::new(4.0, 0.0)) < 1e-9);
        assert!(cut[1][0].distance(DVec2::new(6.0, 0.0)) < 1e-9);
        let clear = [DVec2::new(0.0, 5.0), DVec2::new(10.0, 5.0)];
        assert_eq!(outside(&clear, &ring), [clear.to_vec()]);
        let within = [DVec2::new(4.5, 0.0), DVec2::new(5.5, 0.0)];
        assert!(outside(&within, &ring).is_empty());
    }

    /// The square page drawn by hand.
    fn by_hand(style: SketchStyle) -> Vec<u8> {
        model_png(
            &square_page(),
            1.0,
            PngSize::Width(1200),
            Ground::Clear,
            Some(style),
        )
        .unwrap()
    }

    #[test]
    fn a_sketched_light_fill_is_clear_ink_not_a_pale_patch() {
        use super::super::sketch::Tone;
        for tone in [Tone::Marker, Tone::Lines, Tone::Wash, Tone::Water] {
            let mut d = square_page();
            let ring = [(5.0, 5.0), (105.0, 5.0), (105.0, 55.0), (5.0, 55.0)];
            let mut fill = item(Prim::Fill {
                rings: vec![ring.map(DVec2::from).to_vec()],
                triangles: Vec::new(),
                mask: false,
            });
            fill.pen = fill.pen.with_color(Rgb([215, 215, 215]));
            d.items.insert(0, fill);
            let style = SketchStyle {
                tone,
                ..SketchStyle::default()
            };
            let p = decode(
                &model_png(&d, 1.0, PngSize::Width(1200), Ground::Clear, Some(style)).unwrap(),
            );
            let (x, y) = (p.width() / 2, p.height() / 2);
            for dx in 0..40 {
                let px = p.pixel(x + dx, y).unwrap().demultiply();
                assert!(px.alpha() < 120, "{tone:?}: {px:?}");
                assert!(px.alpha() < 8 || px.red() < 60, "{tone:?}: {px:?}");
            }
        }
    }

    #[test]
    fn a_sketch_is_the_same_each_time_until_it_is_drawn_again() {
        use super::super::sketch::Medium;
        for medium in [Medium::Felt, Medium::Pencil] {
            let style = SketchStyle {
                medium,
                ..SketchStyle::default()
            };
            let a = by_hand(style);
            assert_eq!(decode(&a).width(), 1200);
            assert!(a == by_hand(style), "the same picture");
            assert!(a != by_hand(SketchStyle { seed: 2, ..style }), "another");
        }
    }

    #[test]
    fn a_sketchs_lines_run_past_their_corners_only_when_asked() {
        // The square's outline alone is 100 mm across; lines that run on make it wider, so
        // at a set PPI the picture is.
        let width = |overshoot| {
            let style = SketchStyle {
                overshoot,
                looseness: 0.0,
                ..SketchStyle::default()
            };
            let size = PngSize::Ppi(254.0);
            decode(&model_png(&square_page(), 1.0, size, Ground::Clear, Some(style)).unwrap())
                .width()
        };
        assert!((1000..1030).contains(&width(0.0)), "{}", width(0.0));
        assert!(width(1.0) > width(0.0) + 8, "{}", width(1.0));
    }

    #[test]
    fn a_part_of_the_picture_is_the_pictures_own_pixels() {
        // Toned all over, with a line across and lettering: every kind of ink in it.
        let ring = [(5.0, 5.0), (105.0, 5.0), (105.0, 55.0), (5.0, 55.0)].map(DVec2::from);
        let mut d = square_page();
        let mut tint = item(Prim::Fill {
            rings: vec![ring.to_vec()],
            triangles: Vec::new(),
            mask: false,
        });
        tint.pen = tint.pen.with_color(Rgb([150, 170, 190]));
        d.items.insert(0, tint);
        d.items.push(item(Prim::Line(
            DVec2::new(5.0, 12.0),
            DVec2::new(105.0, 51.0),
        )));
        d.items.push(item(Prim::Text {
            at: DVec2::new(45.0, 28.0),
            height: 6.0,
            angle: 0.0,
            align: Align::Left,
            text: "HALL".into(),
            style: drift_draft::page::TextStyle::REGULAR,
            font: None,
        }));
        // Up into the part from well below it.
        d.items.push(item(Prim::Text {
            at: DVec2::new(65.0, 6.0),
            height: 3.0,
            angle: std::f64::consts::FRAC_PI_2,
            align: Align::Left,
            text: "UP THE STAIRS TO THE ATTIC".into(),
            style: drift_draft::page::TextStyle::REGULAR,
            font: None,
        }));
        let looks = SketchStyle::PRESETS.map(|(_, _, s)| Some(s));
        for sketch in [None].into_iter().chain(looks) {
            let k = 9.0;
            let (whole, page) =
                draw_cropped(&d, 1.0, k, false, Lines::from(sketch).of(&d, 1.0)).unwrap();
            let area = [DVec2::new(37.3, 21.7), DVec2::new(71.9, 44.1)];
            let part = preview_part(&d, 1.0, k, area, false, sketch).unwrap();
            assert!(
                (part.at - area[0]).abs().max_element() <= 1.0 / k,
                "{sketch:?}"
            );
            assert!((part.size() - (area[1] - area[0])).abs().max_element() <= 1.0 / k);
            let from = part.at * k + page;
            let (w, h) = (part.pixmap.width(), part.pixmap.height());
            let (mut off, mut inked, mut worst) = (0, 0, 0);
            for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                let a = part.pixmap.pixel(x, y).unwrap();
                let (u, v) = (from.x.round() as u32 + x, from.y.round() as u32 + y);
                let b = whole.pixel(u, v).unwrap();
                let far = [
                    a.red().abs_diff(b.red()),
                    a.green().abs_diff(b.green()),
                    a.blue().abs_diff(b.blue()),
                    a.alpha().abs_diff(b.alpha()),
                ];
                // (An edge can round the other way, counted from another corner.)
                let far = far.into_iter().max().unwrap_or(0);
                off += usize::from(far > 2);
                worst = worst.max(far);
                inked += usize::from(b.alpha() > 0);
            }
            assert!(inked > (w * h / 2) as usize, "{sketch:?}: {inked} inked");
            assert!(
                off < (w * h / 200) as usize && worst < 40,
                "{sketch:?}: {off} of {}, by {worst} at most",
                w * h
            );
        }
        // Off the page there is nothing.
        let off = [DVec2::splat(500.0), DVec2::splat(600.0)];
        assert!(preview_part(&d, 1.0, 9.0, off, false, None).is_none());
    }

    #[test]
    fn an_exact_size_is_worked_out_from_what_is_drawn() {
        let looks = SketchStyle::PRESETS.map(|(_, _, s)| Some(s));
        let d = square_page();
        let mut furthest = 0.0_f64;
        for sketch in [None].into_iter().chain(looks) {
            for (n, size) in [
                (1.0, PngSize::Width(1200)),
                (10.0, PngSize::Width(1200)),
                (10.0, PngSize::Height(700)),
            ] {
                let (_, ppi) = model_picture(&d, n, size, Ground::Clear, sketch).unwrap();
                let made = ppi / INCH;
                let k = fitting(&d, n, DVec2::new(840.0, 824.0), sketch);
                let drawn = preview(&d, n, k, false, sketch).unwrap().drawn();
                let near = exact_pen_k(size, drawn).unwrap() / made;
                assert!((near - 1.0).abs() < 0.01, "{sketch:?} {n} {size:?}: {near}");
                let planned = png_plan(&d, n, size).unwrap().pen_k / made;
                furthest = furthest.max((planned - 1.0).abs());
            }
        }
        assert!(furthest > 0.05, "the plan alone is not enough: {furthest}");
        assert_eq!(exact_pen_k(PngSize::Auto, DVec2::ONE), None);
    }

    #[test]
    fn a_preview_fits_and_knows_where_it_is() {
        let d = square_page();
        let most = DVec2::splat(900.0);
        for sketch in [None, Some(SketchStyle::PRAIRIE)] {
            let k = fitting(&d, 1.0, most, sketch);
            let p = preview(&d, 1.0, k, false, sketch).unwrap();
            assert!(f64::from(p.pixmap.width()) <= most.x + f64::from(2 * PAD_PX));
            if sketch.is_none() {
                // The square starts 5 mm in from the page's corner, less the clear pixels.
                let corner = p.at + DVec2::splat(f64::from(PAD_PX) / k);
                let near = (corner - DVec2::splat(5.0)).abs().max_element();
                assert!(near < 3.0 / k, "{corner}");
                assert!((p.size().x - 100.0).abs() < 20.0 / k);
            }
        }
    }

    fn decode(bytes: &[u8]) -> Pixmap {
        Pixmap::decode_png(bytes).expect("a png")
    }

    /// A thin line (0.13 mm) over a thick one (0.7 mm), 100 mm long.
    fn thin_and_thick() -> Drawing {
        let mut d = Drawing::new(DVec2::new(110.0, 40.0));
        for (y, width) in [(30.0, 0.13), (10.0, 0.7)] {
            let mut it = item(Prim::Line(DVec2::new(5.0, y), DVec2::new(105.0, y)));
            it.pen = Pen::new(width);
            d.items.push(it);
        }
        d
    }

    /// How many pixels down the middle of a picture of [`thin_and_thick`] each line inks:
    /// the thin one's, then the thick one's.
    fn inked_down_the_middle(p: &Pixmap) -> [usize; 2] {
        let x = p.width() / 2;
        let inked = |rows: std::ops::Range<u32>| {
            rows.filter(|y| p.pixel(x, *y).unwrap().alpha() > 127)
                .count()
        };
        [inked(0..p.height() / 2), inked(p.height() / 2..p.height())]
    }

    #[test]
    fn line_weights_as_drawn_change_nothing() {
        let same = LineWeights::default();
        for w in [0.0, 0.05, 0.13, 0.25, 0.7, 2.0, 9.0] {
            assert_eq!(same.of(w), w);
        }
        let looks = SketchStyle::PRESETS.map(|(_, _, s)| Some(s));
        for sketch in [None].into_iter().chain(looks) {
            let size = PngSize::Width(900);
            let d = thin_and_thick();
            let plain = model_png(&d, 1.0, size, Ground::Clear, sketch).unwrap();
            let lines = Lines {
                sketch,
                weights: LineWeights::default(),
            };
            let weighted = model_png(&d, 1.0, size, Ground::Clear, lines).unwrap();
            assert!(plain == weighted, "{sketch:?}");
        }
    }

    #[test]
    fn line_weight_makes_every_line_heavier_or_lighter() {
        let d = thin_and_thick();
        let picture = |weight: f64, sketch| {
            let weights = LineWeights {
                weight,
                contrast: 1.0,
            };
            let lines = Lines { sketch, weights };
            // (20 pixels to the mm.)
            let (p, _) = model_picture(&d, 1.0, PngSize::Ppi(508.0), Ground::Clear, lines).unwrap();
            inked_down_the_middle(&p)
        };
        let [thin, thick] = picture(1.0, None);
        assert!(
            (2..=4).contains(&thin) && (13..=15).contains(&thick),
            "{thin} {thick}"
        );
        let [thin2, thick2] = picture(2.0, None);
        assert!(
            (5..=6).contains(&thin2) && (27..=29).contains(&thick2),
            "{thin2} {thick2}"
        );
        let [_, light] = picture(0.5, None);
        assert!((6..=8).contains(&light), "{light}");
        // By hand too.
        let hand = Some(SketchStyle {
            looseness: 0.0,
            ..SketchStyle::PRAIRIE
        });
        let ([_, was], [_, heavy]) = (picture(1.0, hand), picture(2.0, hand));
        assert!(heavy as f64 > 1.6 * was as f64, "{was} {heavy}");
    }

    #[test]
    fn contrast_sets_thin_and_thick_lines_further_apart_or_closer() {
        let weights = |contrast| LineWeights {
            weight: 1.0,
            contrast,
        };
        // With none every line is the middle weight; the middle weight never changes.
        for w in [0.13, 0.25, 0.7] {
            assert!((weights(0.0).of(w) - LineWeights::MIDDLE).abs() < 1e-12);
        }
        for c in [0.0, 0.5, 1.5, 2.0] {
            assert!((weights(c).of(LineWeights::MIDDLE) - LineWeights::MIDDLE).abs() < 1e-12);
        }
        // With more, thin is thinner and thick thicker.
        assert!(weights(2.0).of(0.13) < 0.13 && weights(2.0).of(0.7) > 0.7);
        assert!(weights(0.5).of(0.13) > 0.13 && weights(0.5).of(0.7) < 0.7);
        // No line comes out wider than any is, unless it already was.
        let most = LineWeights {
            weight: 4.0,
            contrast: 2.0,
        };
        assert_eq!(most.of(2.0), WIDEST);
        assert_eq!(most.of(9.0), 9.0);
        // In the picture: alike with none.
        let d = thin_and_thick();
        let lines = Lines {
            sketch: None,
            weights: weights(0.0),
        };
        let (p, _) = model_picture(&d, 1.0, PngSize::Ppi(508.0), Ground::Clear, lines).unwrap();
        let [thin, thick] = inked_down_the_middle(&p);
        assert!(thin == thick && (4..=6).contains(&thin), "{thin} {thick}");
    }

    #[test]
    fn the_preview_has_the_exported_pictures_line_weights() {
        let d = thin_and_thick();
        let weights = LineWeights {
            weight: 3.0,
            contrast: 0.5,
        };
        let looks = SketchStyle::PRESETS.map(|(_, _, s)| Some(s));
        for sketch in [None].into_iter().chain(looks) {
            let lines = Lines { sketch, weights };
            let size = PngSize::Ppi(254.0);
            let (made, _) = model_picture(&d, 1.0, size, Ground::Clear, lines).unwrap();
            let shown = preview(&d, 1.0, 10.0, false, lines).unwrap().pixmap;
            assert!(made.data() == shown.data(), "{sketch:?}");
            assert!(
                made.data() != preview(&d, 1.0, 10.0, false, sketch).unwrap().pixmap.data(),
                "{sketch:?}"
            );
        }
    }

    #[test]
    fn line_weights_are_kept_as_text() {
        let w = LineWeights {
            weight: 1.5,
            contrast: 0.4,
        };
        assert_eq!(LineWeights::from_pref(&w.to_pref()), Some(w));
        // Out of range is brought in; nonsense is nothing.
        let far = LineWeights::from_pref("90,-3").unwrap();
        assert_eq!((far.weight, far.contrast), (4.0, 0.0));
        for bad in ["", "1", "a,b", "nan,1"] {
            assert_eq!(LineWeights::from_pref(bad), None, "{bad}");
        }
    }

    #[test]
    fn overshoot_is_the_same_share_of_a_picture_whatever_scale_it_is_drawn_at() {
        // The same square as it is on paper at 1 : 1 and at 1 : 50, in a picture as wide.
        let style = SketchStyle {
            looseness: 0.0,
            overshoot: 1.0,
            ..SketchStyle::PRAIRIE
        };
        let width = |n: f64, overshoot: f64| {
            let style = SketchStyle { overshoot, ..style };
            let size = PngSize::Ppi(254.0 * n);
            let (p, _) =
                model_picture(&square_page(), n, size, Ground::Clear, Some(style)).unwrap();
            f64::from(p.width())
        };
        let past = |n: f64| width(n, 1.0) - width(n, 0.0);
        // (Lines run on by half to one and a quarter of it, at both ends.)
        let most = 2.0 * 1.25 * SketchStyle::MOST_OVERSHOOT * 1000.0;
        assert!(
            past(1.0) > 0.3 * most && past(1.0) <= most + 2.0,
            "{}",
            past(1.0)
        );
        // (How far each line runs on is by chance, by where it is on paper.)
        let small = past(50.0);
        assert!(small > 0.3 * most && small <= most + 2.0, "{small}");
    }

    #[test]
    fn a_picture_export_is_clear_round_the_drawing_and_cropped_to_it() {
        let p =
            decode(&model_png(&square_page(), 1.0, PngSize::Auto, Ground::Clear, None).unwrap());
        // The 100 x 50 mm square enlarged to 3000 px across, plus the line and the padding.
        assert!((3000..3030).contains(&p.width()), "{}", p.width());
        assert!((1500..1530).contains(&p.height()), "{}", p.height());
        // Its corner and middle are clear; its outline is drawn.
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(p.pixel(p.width() / 2, p.height() / 2).unwrap().alpha(), 0);
        assert!(p.pixel(PAD_PX + 1, p.height() / 2).unwrap().alpha() > 0);
    }

    #[test]
    fn a_picture_export_on_white_has_no_clear_pixels() {
        let p =
            decode(&model_png(&square_page(), 1.0, PngSize::Auto, Ground::White, None).unwrap());
        assert!(p.pixels().iter().all(|px| px.alpha() == 255));
    }

    #[test]
    fn a_big_drawing_is_made_smaller_to_six_thousand_pixels() {
        let mut d = square_page();
        for it in &mut d.items {
            if let Prim::Polyline { points, .. } = &mut it.prim {
                points.iter_mut().for_each(|p| *p *= 100.0);
            }
        }
        d.size *= 100.0;
        let p = decode(&model_png(&d, 1.0, PngSize::Auto, Ground::Clear, None).unwrap());
        assert!(p.width() <= 6000 + 2 * PAD_PX + 64, "{}", p.width());
    }

    #[test]
    fn a_mask_clears_what_is_under_it() {
        let mut d = square_page();
        let ring = vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(30.0, 0.0),
            DVec2::new(30.0, 60.0),
            DVec2::new(0.0, 60.0),
        ];
        d.items.push(item(Prim::Fill {
            rings: vec![ring],
            triangles: Vec::new(),
            mask: true,
        }));
        let p = decode(&model_png(&d, 1.0, PngSize::Auto, Ground::Clear, None).unwrap());
        // The left edge is masked off, so the picture starts at the mask's right side.
        assert!(p.width() < 2600, "{}", p.width());
    }

    /// The pHYs chunk's pixels per metre.
    fn per_metre(png: &[u8]) -> u32 {
        let at = png
            .windows(4)
            .position(|w| w == b"pHYs")
            .expect("a pHYs chunk");
        u32::from_be_bytes(png[at + 4..at + 8].try_into().unwrap())
    }

    #[test]
    fn a_ppi_sizes_the_picture_as_it_prints_and_is_written_in_it() {
        // 100 mm at 1 : 2 prints 50 mm: at 254 ppi, 500 px.
        let bytes = model_png(
            &square_page(),
            2.0,
            PngSize::Ppi(254.0),
            Ground::Clear,
            None,
        )
        .unwrap();
        let p = decode(&bytes);
        assert!((500..530).contains(&p.width()), "{}", p.width());
        assert_eq!(per_metre(&bytes), 10_000);
    }

    #[test]
    fn a_width_or_height_in_pixels_is_the_pictures_own() {
        let p = decode(
            &model_png(
                &square_page(),
                1.0,
                PngSize::Width(1200),
                Ground::Clear,
                None,
            )
            .unwrap(),
        );
        assert_eq!(p.width(), 1200);
        assert!((595..615).contains(&p.height()), "{}", p.height());
        let p = decode(
            &model_png(
                &square_page(),
                1.0,
                PngSize::Height(900),
                Ground::White,
                None,
            )
            .unwrap(),
        );
        assert_eq!(p.height(), 900);
        assert!((1760..1820).contains(&p.width()), "{}", p.width());
        // The plan says so beforehand.
        let plan = png_plan(&square_page(), 1.0, PngSize::Width(1200)).unwrap();
        assert_eq!(plan.width, 1200);
    }

    #[test]
    fn a_picture_too_big_to_make_is_reduced() {
        let plan = png_plan(&square_page(), 1.0, PngSize::Ppi(100_000.0)).unwrap();
        assert!(plan.reduced);
        assert!(f64::from(plan.width) * f64::from(plan.height) <= MAX_PIXELS * 1.01);
        assert!(f64::from(plan.width) <= MAX_SIDE);
    }

    #[test]
    fn the_clipboards_pixels_are_straight_not_premultiplied() {
        let mut p = Pixmap::new(1, 1).unwrap();
        p.fill(Color::from_rgba8(200, 100, 50, 128));
        let rgba = straight_rgba(&p);
        assert_eq!(rgba[3], 128);
        assert!((198..=202).contains(&rgba[0]), "{rgba:?}");
    }

    #[test]
    fn the_crc_is_pngs() {
        // The IEND chunk's well-known CRC.
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
    }
}
