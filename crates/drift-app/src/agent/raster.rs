//! Drawing a page ([`Drawing`]) into pixels on the CPU, with tiny-skia.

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
            (p.x * self.k) as f32,
            ((self.page_height - p.y) * self.k) as f32,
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
fn prim_polyline(prim: &Prim) -> Option<(Vec<DVec2>, bool)> {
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
    let d = d.exploded();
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
            canvas.fill(rings, it.pen.color, 1.0, FillRule::EvenOdd);
        }
    }
    between(canvas);
    for (k, it) in d.items.iter().enumerate() {
        match &it.prim {
            Prim::Fill { mask: false, .. } if k < first_mask => {}
            Prim::Fill {
                rings, mask: true, ..
            } if canvas.transparent => canvas.erase(rings),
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
                    let (w, dash) = pen_px(canvas, &it.pen, lts);
                    canvas.stroke(&pts, closed, it.pen.color, w, dash);
                }
            }
        }
    }
}

/// Pixels per millimetre of paper in a picture export: 300 dpi.
const PRINT_K: f64 = 300.0 / 25.4;
/// A picture export's longer side starts at least this many pixels (small drawings are
/// enlarged to it) and at most [`MOST_PX`] (big ones made smaller).
const LEAST_PX: f64 = 3000.0;
const MOST_PX: f64 = 6000.0;
/// Clear pixels left round the drawing after cropping.
const PAD_PX: u32 = 8;

/// A model page (`d`, at 1 : 1 with its annotations and line types sized for 1 : `n`) as a
/// PNG for slides and Canva: as it prints at 1 : `n` at 300 dpi, enlarged or reduced so its
/// longer side is 3000 to 6000 pixels; cropped to what's drawn, on a clear background or
/// (with `white`) on white.
pub(crate) fn model_png(d: &Drawing, n: f64, white: bool) -> Result<Vec<u8>, String> {
    let n = if n > 0.0 { n } else { 1.0 };
    let size = d.size;
    if size.min_element() <= 0.0 {
        return Err("nothing to draw".into());
    }
    let mut pen_k = PRINT_K;
    let long = size.max_element() * pen_k / n;
    pen_k *= long.clamp(LEAST_PX, MOST_PX) / long;
    let k = pen_k / n;
    let (w, h) = (
        ((size.x * k).ceil() as u32).max(1),
        ((size.y * k).ceil() as u32).max(1),
    );
    let mut canvas = Canvas::clear(w, h, size, pen_k).ok_or("the picture is too big")?;
    canvas.k = k;
    draw_over(&mut canvas, d, |_| {});
    let mut pixmap = crop(&canvas.pixmap).ok_or("nothing to draw")?;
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
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// The pixels with anything drawn (alpha above zero), with [`PAD_PX`] clear round them.
fn crop(p: &Pixmap) -> Option<Pixmap> {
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
    let (cw, ch) = (x1 - x0 + 1 + 2 * PAD_PX, y1 - y0 + 1 + 2 * PAD_PX);
    let mut out = Pixmap::new(cw, ch)?;
    out.draw_pixmap(
        PAD_PX as i32 - x0 as i32,
        PAD_PX as i32 - y0 as i32,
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

    fn decode(bytes: &[u8]) -> Pixmap {
        Pixmap::decode_png(bytes).expect("a png")
    }

    #[test]
    fn a_picture_export_is_clear_round_the_drawing_and_cropped_to_it() {
        let p = decode(&model_png(&square_page(), 1.0, false).unwrap());
        // The 110 mm page enlarged to 3000 px across: the 100 x 50 mm square is 2727 x 1364
        // px, plus the line and the padding.
        assert!((2730..2780).contains(&p.width()), "{}", p.width());
        assert!((1366..1416).contains(&p.height()), "{}", p.height());
        // Its corner and middle are clear; its outline is drawn.
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(p.pixel(p.width() / 2, p.height() / 2).unwrap().alpha(), 0);
        assert!(p.pixel(PAD_PX + 1, p.height() / 2).unwrap().alpha() > 0);
    }

    #[test]
    fn a_picture_export_on_white_has_no_clear_pixels() {
        let p = decode(&model_png(&square_page(), 1.0, true).unwrap());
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
        let p = decode(&model_png(&d, 1.0, false).unwrap());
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
        let p = decode(&model_png(&d, 1.0, false).unwrap());
        // The left edge is masked off, so the picture starts at the mask's right side.
        assert!(p.width() < 2400, "{}", p.width());
    }
}
