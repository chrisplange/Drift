//! Drawing a page ([`Drawing`]) into pixels on the CPU, with tiny-skia.

use super::sketch::{Frame, Hand, SketchStyle};
use drift_core::{DVec2, Rgb, TextFont};
use drift_draft::page::{Align, Drawing, Pen, Prim};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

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
    /// Clear pixels between the picture's edges and the page.
    inset: f64,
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
        })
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
            (p.x * self.k + self.inset) as f32,
            ((self.page_height - p.y) * self.k + self.inset) as f32,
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
            .draw_pixmap(0, 0, picture.as_ref(), &paint, t, None);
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
        self.pixmap
            .stroke_path(&path, &paint(c, 1.0), &stroke, Transform::identity(), None);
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
            self.pixmap
                .fill_path(&path, &paint(c, alpha), rule, Transform::identity(), None);
        }
    }

    /// A round dot `radius` pixels across.
    pub fn dot(&mut self, at: DVec2, radius: f32, c: Rgb) {
        let (x, y) = self.px(at);
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            self.pixmap.fill_path(
                &path,
                &paint(c, 1.0),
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
        self.styled_text(text, font, style, at, height, angle, align, c, halo);
    }

    /// [`text`](Self::text) in bold, italic or both.
    #[allow(clippy::too_many_arguments)]
    pub fn styled_text(
        &mut self,
        text: &str,
        font: &TextFont,
        style: drift_draft::page::TextStyle,
        at: DVec2,
        height: f64,
        angle: f64,
        align: Align,
        c: Rgb,
        halo: f32,
    ) {
        let width = drift_draft::outline::styled_line_width(text, font, style.bold, height);
        let shift = match align {
            Align::Left => 0.0,
            Align::Center => width / 2.0,
            Align::Right => width,
        };
        let start = at - DVec2::from_angle(angle) * shift;
        let contours = drift_draft::outline::styled_text_contours(
            text,
            font,
            style,
            height,
            start,
            angle.to_degrees(),
        );
        let rings = drift_draft::outline::contour_rings(&contours);
        if halo > 0.0 {
            for ring in &rings {
                self.stroke(ring, true, Rgb([255, 255, 255]), halo, None);
            }
        }
        self.fill(&rings, c, 1.0, FillRule::Winding);
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        self.pixmap.encode_png().map_err(|e| e.to_string())
    }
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
    let width = ((pen.width * canvas.pen_k) as f32).max(1.0);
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

/// [`draw_over`], by hand when a `sketch` style is given (text stays set in type).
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
            height: canvas.page_height * paper,
        };
        Hand::new(style, frame, &d)
    });
    let lts = if d.line_type_scale > 0.0 {
        d.line_type_scale
    } else {
        1.0
    };
    // (From the first mask on, fills keep their place: one over a mask isn't hidden by it.)
    let first_mask = d
        .items
        .iter()
        .position(|it| matches!(it.prim, Prim::Fill { mask: true, .. }))
        .unwrap_or(d.items.len());
    for it in &d.items[..first_mask] {
        if let Prim::Fill { rings, .. } = &it.prim {
            match &mut hand {
                Some(hand) => hand.fill(&mut canvas.pixmap, rings, it.pen.color),
                None => canvas.fill(rings, it.pen.color, 1.0, FillRule::EvenOdd),
            }
        }
    }
    between(canvas);
    for (k, it) in d.items.iter().enumerate() {
        match &it.prim {
            Prim::Fill { mask: false, .. } if k < first_mask => {}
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
                canvas.fill(rings, c, 1.0, FillRule::EvenOdd);
            }
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font,
            } => {
                let font = font.clone().unwrap_or(TextFont::Sans);
                for (i, line) in text.lines().enumerate() {
                    let down = DVec2::from_angle(*angle - std::f64::consts::FRAC_PI_2)
                        * (i as f64 * height * drift_core::SketchText::SPACING);
                    canvas.styled_text(
                        line,
                        &font,
                        *style,
                        *at + down,
                        *height,
                        *angle,
                        *align,
                        it.pen.color,
                        0.0,
                    );
                }
            }
            Prim::Insert { .. } => {}
            prim => {
                if let Some((pts, closed)) = prim_polyline(prim) {
                    if let Some(hand) = &mut hand {
                        let pattern = drift_draft::page::dash_pattern(it.pen.line_type);
                        let to_paper = lts * canvas.k / canvas.pen_k;
                        let dash = (!pattern.is_empty())
                            .then(|| pattern.iter().map(|d| d.abs() * to_paper).collect());
                        hand.stroke(&mut canvas.pixmap, &pts, closed, &it.pen, dash);
                        continue;
                    }
                    let (w, dash) = pen_px(canvas, &it.pen, lts);
                    canvas.stroke(&pts, closed, it.pen.color, w, dash);
                }
            }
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

/// Draw model page `d` cropped to what's drawn, at `pen_k` pixels per paper mm.
fn draw_cropped(
    d: &Drawing,
    n: f64,
    pen_k: f64,
    sketch: Option<SketchStyle>,
) -> Result<Pixmap, String> {
    let k = pen_k / n;
    let size = d.size;
    let inset = sketch.map_or(0.0, |s| (s.margin() * pen_k).ceil());
    let (w, h) = (
        ((size.x * k + 2.0 * inset).ceil() as u32).max(1),
        ((size.y * k + 2.0 * inset).ceil() as u32).max(1),
    );
    let mut canvas = Canvas::clear(w, h, size, pen_k).ok_or("the picture is too big")?;
    canvas.k = k;
    canvas.inset = inset;
    draw(&mut canvas, d, |_| {}, sketch);
    crop(&canvas.pixmap, PAD_PX).ok_or_else(|| "nothing to draw".into())
}

/// A model page (`d`, at 1 : 1 with its annotations and line types sized for 1 : `n`) as a
/// PNG for slides and Canva, as it prints at 1 : `n` at the `size` asked for: cropped to
/// what's drawn, on a clear background or (with `white`) on white, with its pixels per inch
/// written in it. A width or height asked for is the picture's own, exactly.
pub(crate) fn model_png(
    d: &Drawing,
    n: f64,
    size: PngSize,
    white: bool,
    sketch: Option<SketchStyle>,
) -> Result<Vec<u8>, String> {
    let (pixmap, ppi) = model_picture(d, n, size, white, sketch)?;
    let png = pixmap.encode_png().map_err(|e| e.to_string())?;
    Ok(with_ppi(png, ppi))
}

/// [`model_png`]'s picture (premultiplied, as tiny-skia keeps it) and its pixels per inch.
pub(crate) fn model_picture(
    d: &Drawing,
    n: f64,
    size: PngSize,
    white: bool,
    sketch: Option<SketchStyle>,
) -> Result<(Pixmap, f64), String> {
    let n = if n > 0.0 { n } else { 1.0 };
    let plan = png_plan(d, n, size).ok_or("nothing to draw")?;
    let mut pixmap = draw_cropped(d, n, plan.pen_k, sketch)?;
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
            pixmap = draw_cropped(d, n, k, sketch)?;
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
    if white {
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

/// A model page as [`model_picture`] draws it, no more than `most` pixels: to look at while
/// choosing how.
pub(crate) fn preview(
    d: &Drawing,
    n: f64,
    most: DVec2,
    sketch: Option<SketchStyle>,
) -> Result<Pixmap, String> {
    let n = if n > 0.0 { n } else { 1.0 };
    let stray = sketch.map_or(0.0, |s| 2.0 * s.margin());
    let page = d.size / n + DVec2::splat(stray);
    if page.min_element() <= 0.0 {
        return Err("nothing to draw".into());
    }
    draw_cropped(d, n, (most / page).min_element(), sketch)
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

/// The pixels with anything drawn (alpha above zero), with `pad` clear pixels round them.
fn crop(p: &Pixmap, pad: u32) -> Option<Pixmap> {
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
    Some(out)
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

    /// The square page drawn by hand.
    fn by_hand(style: SketchStyle) -> Vec<u8> {
        model_png(
            &square_page(),
            1.0,
            PngSize::Width(1200),
            false,
            Some(style),
        )
        .unwrap()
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
            decode(&model_png(&square_page(), 1.0, size, false, Some(style)).unwrap()).width()
        };
        assert!((1000..1030).contains(&width(0.0)), "{}", width(0.0));
        assert!(width(3.0) > width(0.0) + 25, "{}", width(3.0));
    }

    fn decode(bytes: &[u8]) -> Pixmap {
        Pixmap::decode_png(bytes).expect("a png")
    }

    #[test]
    fn a_picture_export_is_clear_round_the_drawing_and_cropped_to_it() {
        let p = decode(&model_png(&square_page(), 1.0, PngSize::Auto, false, None).unwrap());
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
        let p = decode(&model_png(&square_page(), 1.0, PngSize::Auto, true, None).unwrap());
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
        let p = decode(&model_png(&d, 1.0, PngSize::Auto, false, None).unwrap());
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
        let p = decode(&model_png(&d, 1.0, PngSize::Auto, false, None).unwrap());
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
        let bytes = model_png(&square_page(), 2.0, PngSize::Ppi(254.0), false, None).unwrap();
        let p = decode(&bytes);
        assert!((500..530).contains(&p.width()), "{}", p.width());
        assert_eq!(per_metre(&bytes), 10_000);
    }

    #[test]
    fn a_width_or_height_in_pixels_is_the_pictures_own() {
        let p = decode(&model_png(&square_page(), 1.0, PngSize::Width(1200), false, None).unwrap());
        assert_eq!(p.width(), 1200);
        assert!((595..615).contains(&p.height()), "{}", p.height());
        let p = decode(&model_png(&square_page(), 1.0, PngSize::Height(900), true, None).unwrap());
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
