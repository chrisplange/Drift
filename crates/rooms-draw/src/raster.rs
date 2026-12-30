//! A page as pixels ([`crate::sheet::png`]): for looking at a sheet without a PDF viewer,
//! and for tests that check what a drawing looks like.

use drift_draft::page::{self, Align, Prim};
use glam::DVec2;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    StrokeDash, Transform,
};

/// Millimetres in an inch.
const INCH: f64 = 25.4;
/// The longest side of a picture, and the most pixels in one: a bigger ask is drawn smaller.
const MAX_SIDE: f64 = 16_000.0;
const MAX_PIXELS: f64 = 64.0e6;
/// The thinnest a line is drawn, in pixels (thinner would vanish from a small picture).
const THINNEST: f32 = 0.35;
/// Chords to a full turn of a circle or an arc, at least; more for big ones.
const LEAST_CHORDS: f64 = 24.0;

struct Canvas {
    pixmap: Pixmap,
    /// Pixels per millimetre.
    k: f64,
    /// The page's height in mm (its y is up; the picture's is down).
    height: f64,
    line_type_scale: f64,
}

impl Canvas {
    fn at(&self, p: DVec2) -> (f32, f32) {
        ((p.x * self.k) as f32, ((self.height - p.y) * self.k) as f32)
    }

    fn path(&self, points: &[DVec2], closed: bool) -> Option<Path> {
        if points.len() < 2 || points.iter().any(|p| !p.is_finite()) {
            return None;
        }
        let mut b = PathBuilder::new();
        let (x, y) = self.at(points[0]);
        b.move_to(x, y);
        for p in &points[1..] {
            let (x, y) = self.at(*p);
            b.line_to(x, y);
        }
        if closed {
            b.close();
        }
        b.finish()
    }

    fn rings(&self, rings: &[Vec<DVec2>]) -> Option<Path> {
        let mut b = PathBuilder::new();
        for ring in rings {
            if ring.len() < 3 || ring.iter().any(|p| !p.is_finite()) {
                continue;
            }
            let (x, y) = self.at(ring[0]);
            b.move_to(x, y);
            for p in &ring[1..] {
                let (x, y) = self.at(*p);
                b.line_to(x, y);
            }
            b.close();
        }
        b.finish()
    }

    fn stroke(&mut self, path: Option<Path>, pen: &page::Pen, mask: Option<&Mask>) {
        let Some(path) = path else {
            return;
        };
        let width = ((pen.width * self.k) as f32).max(THINNEST);
        let pattern = page::dash_pattern(pen.line_type);
        let dash = (!pattern.is_empty())
            .then(|| {
                let lengths: Vec<f32> = pattern
                    .iter()
                    .map(|d| ((d.abs() * self.k * self.line_type_scale) as f32).max(0.5))
                    .collect();
                let offset = (pen.dash_offset * self.k * self.line_type_scale) as f32;
                StrokeDash::new(lengths, if offset.is_finite() { offset } else { 0.0 })
            })
            .flatten();
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash,
            ..Stroke::default()
        };
        let paint = paint(pen.color);
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
    }

    fn fill(
        &mut self,
        path: Option<Path>,
        color: drift_core::Rgb,
        rule: FillRule,
        mask: Option<&Mask>,
    ) {
        if let Some(path) = path {
            self.pixmap
                .fill_path(&path, &paint(color), rule, Transform::identity(), mask);
        }
    }

    /// The window an item is seen through, as a mask.
    fn clip(&self, window: drift_core::Bounds) -> Option<Mask> {
        let (x0, y1) = self.at(window.min);
        let (x1, y0) = self.at(window.max);
        let rect = Rect::from_ltrb(x0, y0, x1, y1)?;
        let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height())?;
        mask.fill_path(
            &PathBuilder::from_rect(rect),
            FillRule::Winding,
            true,
            Transform::identity(),
        );
        Some(mask)
    }
}

fn paint(c: drift_core::Rgb) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(c.0[0], c.0[1], c.0[2], 255));
    p.anti_alias = true;
    p
}

/// Points along an ellipse's arc (a circle's, with `minor` its radius), counter-clockwise.
fn arc_points(
    center: DVec2,
    major: DVec2,
    minor: f64,
    start: f64,
    sweep: f64,
    k: f64,
) -> Vec<DVec2> {
    let a = major.length();
    if !(a.is_finite() && minor.is_finite() && start.is_finite() && sweep.is_finite()) || a <= 0.0 {
        return Vec::new();
    }
    let u = major / a;
    let v = u.perp();
    let sweep = sweep.clamp(0.0, std::f64::consts::TAU);
    // A chord no more than a quarter of a pixel off the curve.
    let r_px = (a.max(minor.abs()) * k).max(1.0);
    let step = 2.0 * (1.0 - (0.25 / r_px).min(0.5)).acos();
    let turn = (std::f64::consts::TAU / step).clamp(LEAST_CHORDS, 2000.0);
    let n = ((sweep / std::f64::consts::TAU) * turn).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let t = start + sweep * i as f64 / n as f64;
            center + u * (a * t.cos()) + v * (minor * t.sin())
        })
        .collect()
}

/// The outlines of a line of the page's own text, as rings in page mm.
fn text_rings(
    d: &page::Drawing,
    text: &str,
    at: DVec2,
    height: f64,
    angle: f64,
    align: Align,
    style: page::TextStyle,
    font: Option<&drift_core::TextFont>,
) -> Vec<Vec<DVec2>> {
    let turned = angle.to_degrees();
    let shift = |width: f64| match align {
        Align::Left => 0.0,
        Align::Center => width / 2.0,
        Align::Right => width,
    };
    let contours = match font {
        // Sketch text names its own font.
        Some(font) => {
            let width = drift_draft::outline::styled_line_width(text, font, style.bold, height);
            let start = at - DVec2::from_angle(angle) * shift(width);
            drift_draft::outline::styled_text_contours(text, font, style, height, start, turned)
        }
        None => {
            let page_font = d
                .font
                .clone()
                .unwrap_or_else(drift_draft::font::standard_font);
            let face = page_font.face(style.bold);
            let width = face.width(text, height, style.tracking);
            let start = at - DVec2::from_angle(angle) * shift(width);
            let of = drift_draft::outline::contours_in(
                &face.data,
                face.index,
                text,
                height,
                start,
                turned,
                style.tracking,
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

/// The picture a page of `size` mm makes at `px_per_inch`: its width and height in pixels,
/// and the pixels to a millimetre (fewer than asked where the picture would be too big).
/// `None` for a page with no size or an ask that isn't one.
pub(crate) fn picture_size(size: DVec2, px_per_inch: f64) -> Option<(u32, u32, f64)> {
    if !(px_per_inch.is_finite() && px_per_inch > 0.0 && size.is_finite())
        || size.x <= 0.0
        || size.y <= 0.0
    {
        return None;
    }
    let mut k = px_per_inch / INCH;
    let mut reduced = false;
    let longest = size.x.max(size.y) * k;
    if longest > MAX_SIDE {
        k *= MAX_SIDE / longest;
        reduced = true;
    }
    let pixels = size.x * k * size.y * k;
    if pixels > MAX_PIXELS {
        k *= (MAX_PIXELS / pixels).sqrt();
        reduced = true;
    }
    // (Reduced, it stays within the most; otherwise it is the nearest whole pixels.)
    let whole = |v: f64| if reduced { v.floor() } else { v.round() }.max(1.0) as u32;
    Some((whole(size.x * k), whole(size.y * k), k))
}

pub(crate) fn png(page: &page::Drawing, px_per_inch: f64) -> Vec<u8> {
    let size = page.size;
    let Some((w, h, k)) = picture_size(size, px_per_inch) else {
        return Vec::new();
    };
    let Some(mut pixmap) = Pixmap::new(w, h) else {
        return Vec::new();
    };
    pixmap.fill(Color::WHITE);
    let d = page.exploded();
    let mut canvas = Canvas {
        pixmap,
        k,
        height: size.y,
        line_type_scale: if d.line_type_scale.is_finite() && d.line_type_scale > 0.0 {
            d.line_type_scale
        } else {
            1.0
        },
    };
    // Runs of items seen through the same window share a mask.
    let mut window: Option<drift_core::Bounds> = None;
    let mut mask: Option<Mask> = None;
    for item in &d.items {
        if item.clip != window {
            window = item.clip;
            mask = window.and_then(|w| canvas.clip(w));
        }
        // (A window that has no area shows nothing.)
        if window.is_some() && mask.is_none() {
            continue;
        }
        let m = mask.as_ref();
        let pen = &item.pen;
        match &item.prim {
            Prim::Line(a, b) => {
                let path = canvas.path(&[*a, *b], false);
                canvas.stroke(path, pen, m);
            }
            Prim::Polyline { points, closed } => {
                let path = canvas.path(points, *closed && points.len() > 2);
                canvas.stroke(path, pen, m);
            }
            Prim::Circle { center, radius } => {
                let pts = arc_points(
                    *center,
                    DVec2::X * *radius,
                    *radius,
                    0.0,
                    std::f64::consts::TAU,
                    k,
                );
                // (The last point is the first again.)
                let n = pts.len().saturating_sub(1);
                let path = canvas.path(&pts[..n], true);
                canvas.stroke(path, pen, m);
            }
            Prim::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let pts = arc_points(*center, DVec2::X * *radius, *radius, *start, *sweep, k);
                let path = canvas.path(&pts, false);
                canvas.stroke(path, pen, m);
            }
            Prim::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let pts = arc_points(*center, *major, *minor, *start, *sweep, k);
                let whole = *sweep >= std::f64::consts::TAU - 1e-9 && pts.len() > 3;
                let n = if whole { pts.len() - 1 } else { pts.len() };
                let path = canvas.path(&pts[..n], whole);
                canvas.stroke(path, pen, m);
            }
            Prim::Bezier { p } => {
                let path = p.iter().all(|q| q.is_finite()).then(|| {
                    let mut b = PathBuilder::new();
                    let [p0, p1, p2, p3] = p.map(|q| canvas.at(q));
                    b.move_to(p0.0, p0.1);
                    b.cubic_to(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
                    b.finish()
                });
                canvas.stroke(path.flatten(), pen, m);
            }
            Prim::Fill { rings, .. } => {
                let path = canvas.rings(rings);
                canvas.fill(path, pen.color, FillRule::EvenOdd, m);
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
                if !(at.is_finite() && height.is_finite() && angle.is_finite()) || *height <= 0.0 {
                    continue;
                }
                for (i, line) in text.lines().enumerate() {
                    let down = DVec2::from_angle(*angle - std::f64::consts::FRAC_PI_2)
                        * (i as f64 * height * drift_core::SketchText::SPACING);
                    let rings = text_rings(
                        &d,
                        line,
                        *at + down,
                        *height,
                        *angle,
                        *align,
                        *style,
                        font.as_ref(),
                    );
                    let path = canvas.rings(&rings);
                    canvas.fill(path, pen.color, FillRule::Winding, m);
                }
            }
            // Copies of blocks are already their items (`exploded`); hatches kept whole and
            // pictures are for formats that have them, and no sheet of rooms carries any.
            Prim::Insert { .. } | Prim::Hatch(_) | Prim::Picture(_) => {}
        }
    }
    canvas.pixmap.encode_png().unwrap_or_default()
}
