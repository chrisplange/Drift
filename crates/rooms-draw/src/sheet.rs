//! A drawing on paper: [`to_page`] turns a [`Drawing`] into `drift-draft` page items
//! (millimetres, y up) at a scale and a place on a page, and [`pdf`] and [`svg`] write pages
//! out through `drift-io`.
//!
//! How the notes are placed (the canvas draws them the same way):
//! - [`Note::Text`]: `at` is the middle of the text's height, and its start, middle or end
//!   by `anchor`; a frame goes round the text where it is. Text of several lines (`\n`) is
//!   stacked about `at`, each line placed by the anchor. `upright` turns it all a quarter
//!   turn counter-clockwise about `at`: it reads upward.
//! - [`Note::Tag`]: `at` is the middle of the box; the leader runs from the box's edge to
//!   `to`, along the line from the box's middle, and ends there in an arrowhead or (`dot`)
//!   a round dot. Text of several lines makes a taller box; `small` sets it in the style's
//!   small text.
//! - [`Note::Dim`]: the value's box is centred on the dimension line, and beside it when the
//!   line is too short to hold it.
//! - [`Note::Title`]: `at` is the left end of the view's floor line; the title hangs a fixed
//!   distance on paper below it, its bubble's left edge under `at`. `width` is how wide
//!   the title is from `at` (inches of the view: a view's own width puts the rule's end
//!   under the view's right edge); 0 gives the rule the style's usual length from the
//!   bubble. The rule is never shorter than the title's text.
//! - [`Note::Key`]: `at` is the middle of the diamond; each number is beside the point that
//!   looks its way (degrees counter-clockwise from +x, as an elevation's `dir`).
//!
//! A dashed pen's dashes are the style's own lengths, cut here: they are the same in the
//! PDF and the SVG. A shape of dots ([`Shape::dots`]) is one filled area of small round
//! polygons, on its pen's layer and in its pen's colour.
//!
//! Text is set in the bundled font ([`crate::font`]): [`blank`] and [`to_page`] make it the
//! page's, so widths are measured in it, a PDF embeds it (bold text in its bold face) and
//! [`png`] draws its outlines.

use drift_core::{LineType, Rgb};
use drift_draft::page::{self, Align, Prim, TextStyle};
use glam::DVec2;

use crate::ir::{Anchor, Drawing, Fill, Frame, Note, Pen, Shape, TextLook};
use crate::style::{DimEnd, PenLook, Style};

#[cfg(test)]
#[path = "sheet_output_tests.rs"]
mod output_tests;

#[cfg(test)]
#[path = "sheet_contract_tests.rs"]
mod contract_tests;

use crate::style::MM_PER_PT;
/// Millimetres in an inch.
pub const MM_PER_IN: f64 = 25.4;

/// The layer notes are on; shapes are on a layer named for their pen ([`layer_of`]).
pub const NOTES_LAYER: &str = "Notes";
/// The layer of areas with no outline.
pub const FILLS_LAYER: &str = "Fills";

/// The layer a pen's lines are on.
pub fn layer_of(pen: Pen) -> &'static str {
    match pen {
        Pen::Cut => "Cut",
        Pen::Zone => "Zones",
        Pen::Object => "Objects",
        Pen::Fine => "Fine",
        Pen::Joint => "Joints",
        Pen::Hidden => "Hidden",
        Pen::Note => NOTES_LAYER,
    }
}

/// An empty page of a size in inches (36 × 24 for the office's sheets), its text in the
/// bundled font.
pub fn blank(width_in: f64, height_in: f64) -> page::Drawing {
    let size = DVec2::new(width_in, height_in) * MM_PER_IN;
    let mut page = page::Drawing::new(if size.is_finite() {
        size.max(DVec2::ZERO)
    } else {
        DVec2::ZERO
    });
    page.font = crate::font::page_font();
    page
}

/// Draw `d` on a page: its origin at `at_mm` (from the page's lower left, y up), one inch of
/// it `1 / scale` inches on paper (`scale` 24 is 1/2" = 1'-0"). Shapes go on in their order,
/// far to near, each area's fill before its outline, then the notes over them all. A page
/// with no font of its own is given the bundled one.
pub fn to_page(d: &Drawing, scale: f64, at_mm: DVec2, style: &Style, out: &mut page::Drawing) {
    if !(scale.is_finite() && scale > 0.0 && at_mm.is_finite()) {
        return;
    }
    if !(MM_PER_IN / scale).is_normal() {
        return;
    }
    if out.font.is_none() {
        out.font = crate::font::page_font();
    }
    let mut on = On::new(scale, at_mm, style, out);
    for shape in &d.shapes {
        on.shape(shape);
    }
    for noted in &d.notes {
        on.note(&noted.note);
    }
}

/// While it lives, `drift-draft`'s own measure of text (which `drift-io` places centred and
/// right-aligned text by) is in the pages' font; what it was before comes back after.
struct Measuring(Option<std::rc::Rc<drift_draft::font::DrawingFont>>);

impl Measuring {
    fn in_font_of<'a>(pages: impl IntoIterator<Item = &'a page::Drawing>) -> Self {
        let before = drift_draft::font::drawing_font();
        if let Some(font) = pages.into_iter().find_map(|p| p.font.clone()) {
            drift_draft::font::set_drawing_font(Some(font));
        }
        Self(before)
    }
}

impl Drop for Measuring {
    fn drop(&mut self) {
        drift_draft::font::set_drawing_font(self.0.take());
    }
}

/// The pages as one PDF, their font embedded (the first page's that has one: sheets all
/// have the bundled one).
pub fn pdf(pages: &[page::Drawing], title: &str) -> Vec<u8> {
    let _measure = Measuring::in_font_of(pages);
    drift_io::pdf::write(pages, title)
}

/// A page as an SVG. (The writer keeps layers as groups; told the page is a sheet, it starts
/// the groups again wherever one would put a fill over or under the wrong thing, so what is
/// drawn later is always on top.) Its text asks for the font by name: it is not embedded.
pub fn svg(page: &page::Drawing) -> String {
    let _measure = Measuring::in_font_of([page]);
    if page.sheet.is_some() {
        return drift_io::svg::write(page);
    }
    let mut sheet = page.clone();
    sheet.sheet = Some(page::PageName {
        label: "1".to_owned(),
        title: String::new(),
    });
    drift_io::svg::write(&sheet)
}

/// What a note covers of the view (inches at full size) when drawn at `scale`: its lowest
/// and highest corners. `None` for a note that draws nothing.
pub fn note_extent(note: &Note, scale: f64, style: &Style) -> Option<[DVec2; 2]> {
    if !(scale.is_finite() && scale > 0.0 && (MM_PER_IN / scale).is_normal()) {
        return None;
    }
    let mut page = blank(0.0, 0.0);
    On::new(scale, DVec2::ZERO, style, &mut page).note(note);
    let mut b = drift_core::Bounds::EMPTY;
    for item in &page.items {
        let ib = match &item.prim {
            Prim::Text {
                at,
                height,
                angle,
                align,
                text,
                style,
                font,
            } => {
                let width = match (font, &page.font) {
                    (None, Some(f)) => f.face(style.bold).width(text, *height, style.tracking),
                    _ => page::line_width_in(text, *height, *style, font.as_ref()),
                };
                drift_draft::crop::text_box(*at, *height, *angle, *align, width)
            }
            _ => item.bounds(),
        };
        b.include(ib.min);
        b.include(ib.max);
    }
    let k = scale / MM_PER_IN;
    (b.min.x <= b.max.x && b.min.y <= b.max.y).then(|| [b.min * k, b.max * k])
}

/// The size of a tag's box on paper (points) for its text: `small` as [`Note::Tag`]'s.
pub fn tag_size_pt(text: &str, small: bool, style: &Style) -> DVec2 {
    let z = Sizes::of(style);
    let size = if small { z.small } else { z.note };
    let w = text
        .lines()
        .map(|l| crate::font::width(l, size, false))
        .fold(0.0, f64::max);
    let more = text.lines().count().saturating_sub(1) as f64;
    DVec2::new(
        w + 2.0 * z.tag_pad_x,
        size + more * z.leading * size + 2.0 * z.tag_pad_y,
    )
}

/// How wide a line of a note's text is on paper (points) at a font size (points), in the
/// font sheets are set in: what a layout keeps clear for it.
pub fn text_width_pt(text: &str, size_pt: f64, bold: bool) -> f64 {
    crate::font::width(text, size_pt, bold)
}

/// A page as a PNG at `px_per_inch` of paper (150 reads; 300 prints), on white: lines,
/// fills (even-odd), circles, arcs and text as the page font's outlines, in the page's
/// order. A page too big to make a picture of (more than 16 000 pixels a side) is drawn
/// smaller to fit; a page with no size gives no bytes.
pub fn png(page: &page::Drawing, px_per_inch: f64) -> Vec<u8> {
    crate::raster::png(page, px_per_inch)
}

/// The sides a dot is drawn with.
const DOT_SIDES: usize = 12;

/// A round dot as a ring.
fn dot_ring(center: DVec2, radius: f64, sides: usize) -> Vec<DVec2> {
    (0..sides)
        .map(|i| {
            center + DVec2::from_angle(i as f64 * std::f64::consts::TAU / sides as f64) * radius
        })
        .collect()
}

/// The sizes the notes are drawn with, in points on paper, read from the [`Style`].
#[derive(Clone, Copy, Debug)]
struct Sizes {
    /// Font sizes.
    title: f64,
    note: f64,
    small: f64,
    /// The dot a leader can end in (diameter).
    leader_dot: f64,
    scale: f64,
    scale_bold: bool,
    /// A fraction's numerator and denominator beside the whole number.
    fraction: f64,
    /// Line to line in a box of several lines, in font sizes.
    leading: f64,
    /// Between a tag's text and its box, each side; and above and below.
    tag_pad_x: f64,
    tag_pad_y: f64,
    dim_pad_x: f64,
    dim_pad_y: f64,
    /// An arrowhead's length and width.
    arrow: DVec2,
    /// A tick's length, where dimensions end in ticks.
    tick: Option<f64>,
    /// How far a witness line runs past the dimension line.
    witness_past: f64,
    /// The title's bubble (diameter), its rule's usual length, how far the rule is below the
    /// floor line, from the bubble to the title's text, from the rule up to the text's
    /// baseline and down to the scale's.
    bubble: f64,
    rule: f64,
    title_drop: f64,
    title_gap: f64,
    title_lift: f64,
    scale_drop: f64,
    /// The elevation key: its diamond point to point, its circle, its sheet number's and
    /// view numbers' font sizes, and how far each number's middle is from the key's.
    key: f64,
    key_circle: f64,
    key_sheet: f64,
    key_number: f64,
    key_out: f64,
}

impl Sizes {
    fn of(s: &Style) -> Self {
        Self {
            title: s.title.size,
            note: s.note_text.size,
            small: s.small.size,
            leader_dot: s.leader_dot,
            scale: s.scale_text.size,
            scale_bold: s.scale_text.bold,
            fraction: s.fraction,
            leading: s.line_spacing,
            tag_pad_x: s.tag_pad_x,
            tag_pad_y: s.tag_pad_y,
            dim_pad_x: s.dim_pad_x,
            dim_pad_y: s.dim_pad_y,
            arrow: DVec2::new(s.arrow_length, s.arrow_width),
            tick: (s.dim_end == DimEnd::Tick).then_some(s.tick),
            witness_past: s.witness_past,
            bubble: s.bubble,
            rule: s.rule,
            title_drop: s.title_drop,
            title_gap: s.title_indent,
            title_lift: s.title_lift,
            scale_drop: s.scale_drop,
            key: s.key_diamond,
            key_circle: s.key_circle,
            key_sheet: s.key_sheet_text.size,
            key_number: s.key_number_text.size,
            key_out: s.key_number_out,
        }
    }
}

/// A pen of the style as a page pen: its width and colour (dashes are cut by [`dashes`]).
fn page_pen(look: PenLook) -> page::Pen {
    let width = if look.width.is_finite() {
        look.width.max(0.0)
    } else {
        0.0
    };
    page::Pen::new(width * MM_PER_PT).with_color(tone(look.color))
}

/// The most dashes one shape is cut into: past it, the page's own hidden line type is used.
const MOST_DASHES: f64 = 20_000.0;

/// A path cut into dashes `on` long with `off` between them (all in mm), the pattern
/// running on round the path's corners. `None` if the lengths aren't a pattern or the dashes
/// would be too many.
fn dashes(points: &[DVec2], closed: bool, on: f64, off: f64) -> Option<Vec<Vec<DVec2>>> {
    if !(on.is_finite() && off.is_finite() && on > 1e-6 && off > 1e-6) {
        return None;
    }
    let mut path: Vec<DVec2> = points.to_vec();
    if closed && let Some(first) = points.first() {
        path.push(*first);
    }
    let length: f64 = path.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    if !length.is_finite() || length / (on + off) > MOST_DASHES {
        return None;
    }
    let mut out = Vec::new();
    let mut dash: Vec<DVec2> = Vec::new();
    // How much of the dash (or the gap) being drawn is left.
    let (mut drawing, mut left) = (true, on);
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let span = (b - a).length();
        if span < 1e-12 {
            continue;
        }
        let dir = (b - a) / span;
        let mut done = 0.0;
        if drawing && dash.is_empty() {
            dash.push(a);
        }
        while span - done > left {
            done += left;
            let p = a + dir * done;
            if drawing {
                dash.push(p);
                out.push(std::mem::take(&mut dash));
            } else {
                dash.push(p);
            }
            drawing = !drawing;
            left = if drawing { on } else { off };
        }
        left -= span - done;
        if drawing {
            dash.push(b);
        }
    }
    if dash.len() >= 2 {
        out.push(dash);
    }
    Some(out)
}

/// `#rrggbb` as a colour: a mid grey for anything else.
fn tone(text: &str) -> Rgb {
    let hex = text.trim().trim_start_matches('#');
    let part = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    match (hex.len(), part(0), part(2), part(4)) {
        (6, Some(r), Some(g), Some(b)) => Rgb([r, g, b]),
        _ => Rgb([0xbf, 0xbf, 0xbf]),
    }
}

/// A piece of a line of text: full size, or small and raised (a fraction's parts).
#[derive(Clone, Debug, PartialEq)]
struct Run {
    text: String,
    /// Its size beside the line's.
    size: f64,
    /// Raised so its top is level with the capitals' (a numerator).
    raised: bool,
    /// Space before it, in the line's font sizes.
    before: f64,
}

/// A dimension's value in runs: `34 1/2"` has its `1` small and raised and its `2` small, as
/// the office stacks fractions. Text with no fraction is one run.
fn runs(text: &str, fraction: f64) -> Vec<Run> {
    let whole = |t: &str, before: f64| Run {
        text: t.to_owned(),
        size: 1.0,
        raised: false,
        before,
    };
    let chars: Vec<char> = text.chars().collect();
    let digits = |from: usize| {
        chars
            .get(from..)
            .map_or(0, |c| c.iter().take_while(|c| c.is_ascii_digit()).count())
    };
    // The first `digits/digits` that starts the text or follows a space.
    let found = (0..chars.len()).find_map(|i| {
        let starts = i == 0 || chars.get(i - 1) == Some(&' ');
        let n = digits(i);
        let d = digits(i + n + 1);
        (starts && n > 0 && chars.get(i + n) == Some(&'/') && d > 0).then_some((i, n, d))
    });
    let Some((i, n, d)) = found else {
        return vec![whole(text, 0.0)];
    };
    let s = |a: usize, b: usize| {
        chars
            .get(a..b)
            .map_or(String::new(), |c| c.iter().collect())
    };
    let mut out = Vec::new();
    let head = s(0, i);
    let head = head.trim_end();
    let mut before = 0.0;
    if !head.is_empty() {
        out.push(whole(head, 0.0));
        before = 0.22;
    }
    out.push(Run {
        text: s(i, i + n),
        size: fraction,
        raised: true,
        before,
    });
    out.push(whole("/", 0.0));
    out.push(Run {
        text: s(i + n + 1, i + n + 1 + d),
        size: fraction,
        raised: false,
        before: 0.0,
    });
    let tail = s(i + n + 1 + d, chars.len());
    if !tail.is_empty() {
        out.push(whole(&tail, 0.0));
    }
    out
}

/// A drawing going onto a page.
struct On<'a> {
    /// Millimetres on the page for an inch of the drawing.
    k: f64,
    at: DVec2,
    style: &'a Style,
    z: Sizes,
    /// Cap height per font size of the page's font.
    cap: f64,
    out: &'a mut page::Drawing,
}

impl<'a> On<'a> {
    fn new(scale: f64, at: DVec2, style: &'a Style, out: &'a mut page::Drawing) -> Self {
        let cap = (out.font.as_ref())
            .map_or_else(drift_draft::font::cap_ratio, |f| f.regular.cap_ratio());
        Self {
            k: MM_PER_IN / scale,
            at,
            style,
            z: Sizes::of(style),
            cap,
            out,
        }
    }

    /// A point of the drawing on the page.
    fn map(&self, p: DVec2) -> DVec2 {
        self.at + p * self.k
    }

    fn pen(&self, pen: Pen) -> page::Pen {
        page_pen(self.style.pen(pen))
    }

    fn ink(&self) -> page::Pen {
        self.note_pen().with_color(tone(self.style.ink))
    }

    fn paper(&self) -> Rgb {
        tone(self.style.paper)
    }

    fn note_pen(&self) -> page::Pen {
        self.pen(Pen::Note)
    }

    fn shape(&mut self, shape: &Shape) {
        // A ring with a point that isn't one is left out whole, not drawn bent.
        let rings: Vec<Vec<DVec2>> = shape
            .rings
            .iter()
            .map(|r| r.iter().map(|p| self.map(*p)).collect::<Vec<DVec2>>())
            .filter(|r| r.iter().all(|p| p.is_finite()))
            .collect();
        let layer = shape.pen.map_or(FILLS_LAYER, layer_of);
        if let Some(diameter) = shape.dots {
            self.dots(layer, shape.pen, diameter, &rings);
            return;
        }
        if shape.closed {
            let colour = match &shape.fill {
                Fill::None => None,
                Fill::Paper => Some((self.paper(), true)),
                Fill::Tone(t) => Some((tone(t), false)),
            };
            if let Some((colour, mask)) = colour {
                self.fill(layer, colour, &rings, mask);
            }
        }
        let Some(kind) = shape.pen else {
            return;
        };
        let look = self.style.pen(kind);
        let pen = page_pen(look);
        for points in rings {
            if points.len() < 2 {
                continue;
            }
            let closed = shape.closed && points.len() > 2;
            let cut = look
                .dash
                .and_then(|[on, off]| dashes(&points, closed, on * MM_PER_PT, off * MM_PER_PT));
            match cut {
                Some(cut) => {
                    for dash in cut {
                        self.path(layer, pen, dash, false);
                    }
                }
                // A hidden line is dashed whatever the style says of it.
                None if look.dash.is_some() || kind == Pen::Hidden => {
                    self.path(layer, pen.with_type(LineType::Hidden), points, closed);
                }
                None => self.path(layer, pen, points, closed),
            }
        }
    }

    /// Round dots `diameter` points across at every point of `rings`, in the pen's colour:
    /// one filled area.
    fn dots(&mut self, layer: &str, pen: Option<Pen>, diameter: f64, rings: &[Vec<DVec2>]) {
        let Some(pen) = pen else {
            return;
        };
        let radius = diameter * MM_PER_PT / 2.0;
        if !(radius.is_finite() && radius > 0.0) {
            return;
        }
        let mut out = Vec::new();
        let mut triangles = Vec::new();
        for c in rings.iter().flatten() {
            let ring = dot_ring(*c, radius, DOT_SIDES);
            for i in 1..ring.len() - 1 {
                triangles.push([ring[0], ring[i], ring[i + 1]]);
            }
            out.push(ring);
        }
        if out.is_empty() {
            return;
        }
        self.out.push(
            layer,
            page::Pen::new(0.0).with_color(tone(self.style.pen(pen).color)),
            Prim::Fill {
                rings: out,
                triangles,
                mask: false,
            },
        );
    }

    /// A line through points.
    fn path(&mut self, layer: &str, pen: page::Pen, points: Vec<DVec2>, closed: bool) {
        match points.len() {
            0 | 1 => {}
            2 => self.out.line(layer, pen, points[0], points[1]),
            _ => self.out.push(layer, pen, Prim::Polyline { points, closed }),
        }
    }

    /// An area in a colour (`mask`: the paper's, hiding what is under it).
    fn fill(&mut self, layer: &str, colour: Rgb, rings: &[Vec<DVec2>], mask: bool) {
        let rings: Vec<Vec<DVec2>> = rings.iter().filter(|r| r.len() >= 3).cloned().collect();
        if rings.is_empty() {
            return;
        }
        let triangles = drift_draft::logo::triangulate(&rings, true);
        self.out.push(
            layer,
            page::Pen::new(0.0).with_color(colour),
            Prim::Fill {
                rings,
                triangles,
                mask,
            },
        );
    }

    /// A paper box with the note pen round it, from `min` to `max` (page mm).
    fn paper_box(&mut self, min: DVec2, max: DVec2) {
        let ring = vec![min, DVec2::new(max.x, min.y), max, DVec2::new(min.x, max.y)];
        self.fill(NOTES_LAYER, self.paper(), &[ring], true);
        self.out.rect(NOTES_LAYER, self.note_pen(), min, max);
    }

    /// A filled arrowhead with its point at `tip`, pointing along `dir` (a unit vector).
    fn arrow(&mut self, tip: DVec2, dir: DVec2) {
        let size = self.z.arrow * MM_PER_PT;
        let back = tip - dir * size.x;
        let half = dir.perp() * (size.y / 2.0);
        let ring = vec![tip, back + half, back - half];
        self.fill(NOTES_LAYER, tone(self.style.note.color), &[ring], false);
    }

    /// The cap height (mm) of text of a font size (points).
    fn cap_mm(&self, size_pt: f64) -> f64 {
        size_pt * MM_PER_PT * self.cap
    }

    /// How wide text of a font size (points) is on the page (mm).
    fn width(&self, text: &str, size_pt: f64, bold: bool) -> f64 {
        let height = self.cap_mm(size_pt);
        match &self.out.font {
            Some(f) => f.face(bold).width(text, height, 0.0),
            None => page::styled_width(
                text,
                height,
                if bold {
                    TextStyle::BOLD
                } else {
                    TextStyle::REGULAR
                },
            ),
        }
    }

    /// A line of text with its baseline's start, middle or end at `at`.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, at: DVec2, size_pt: f64, bold: bool, align: Align, angle: f64, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.out.push(
            NOTES_LAYER,
            self.ink(),
            Prim::Text {
                at,
                height: self.cap_mm(size_pt),
                angle,
                align,
                text: text.to_owned(),
                style: if bold {
                    TextStyle::BOLD
                } else {
                    TextStyle::REGULAR
                },
                font: None,
            },
        );
    }

    /// How wide a line of runs is (mm).
    fn runs_width(&self, runs: &[Run], size_pt: f64) -> f64 {
        runs.iter()
            .map(|r| r.before * size_pt * MM_PER_PT + self.width(&r.text, size_pt * r.size, false))
            .sum()
    }

    /// A line of runs, centred on `x`, on the baseline `y`.
    fn runs_centred(&mut self, runs: &[Run], size_pt: f64, x: f64, y: f64) {
        let mut left = x - self.runs_width(runs, size_pt) / 2.0;
        for r in runs {
            left += r.before * size_pt * MM_PER_PT;
            let size = size_pt * r.size;
            let up = if r.raised {
                self.cap_mm(size_pt) - self.cap_mm(size)
            } else {
                0.0
            };
            let at = DVec2::new(left, y + up);
            self.text(at, size, false, Align::Left, 0.0, &r.text);
            left += self.width(&r.text, size, false);
        }
    }

    fn look(&self, look: TextLook) -> (f64, bool) {
        let t = self.style.text(look);
        (t.size, t.bold)
    }

    /// Whether points of the drawing are points of the page.
    fn sound(&self, points: &[DVec2]) -> bool {
        points.iter().all(|p| self.map(*p).is_finite())
    }

    fn note(&mut self, note: &Note) {
        let sound = match note {
            Note::Text { at, .. } | Note::Title { at, .. } | Note::Key { at, .. } => {
                self.sound(&[*at])
            }
            Note::Tag { at, .. } => self.sound(&[*at]),
            Note::Dim { a, b, offset, .. } => {
                self.sound(&[*a, *b]) && (offset * self.k).is_finite()
            }
        };
        if !sound {
            return;
        }
        match note {
            Note::Text {
                at,
                text,
                look,
                anchor,
                frame,
                upright,
            } => self.text_note(*at, text, *look, *anchor, *frame, *upright),
            Note::Tag {
                at,
                to,
                text,
                small,
                dot,
            } => self.tag(*at, *to, text, *small, *dot),
            Note::Dim {
                a,
                b,
                offset,
                text,
                note,
                ..
            } => self.dim(*a, *b, *offset, text, note),
            Note::Title {
                at,
                number,
                title,
                scale,
                width,
            } => self.title(*at, number, title, scale, *width),
            Note::Key { at, looks, sheet } => self.key(*at, looks, sheet),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_note(
        &mut self,
        at: DVec2,
        text: &str,
        look: TextLook,
        anchor: Anchor,
        frame: Frame,
        upright: bool,
    ) {
        if !at.is_finite() || text.trim().is_empty() {
            return;
        }
        let at = self.map(at);
        let (size, bold) = self.look(look);
        let lines: Vec<&str> = text.lines().collect();
        let cap = self.cap_mm(size);
        let width = (lines.iter())
            .map(|l| self.width(l, size, bold))
            .fold(0.0, f64::max);
        let leading = self.z.leading * size * MM_PER_PT;
        let more = lines.len().saturating_sub(1) as f64;
        // Along the text, and up from its baseline.
        let (u, v) = if upright {
            (DVec2::Y, -DVec2::X)
        } else {
            (DVec2::X, DVec2::Y)
        };
        let (start, align) = match anchor {
            Anchor::Start => (0.0, Align::Left),
            Anchor::Middle => (-width / 2.0, Align::Center),
            Anchor::End => (-width, Align::Right),
        };
        let middle = at + u * (start + width / 2.0);
        match frame {
            Frame::None => {}
            Frame::Box => {
                let half = u.abs() * (width / 2.0 + self.z.tag_pad_x * MM_PER_PT)
                    + v.abs()
                        * ((size / 2.0 + self.z.tag_pad_y) * MM_PER_PT + more * leading / 2.0);
                self.paper_box(middle - half, middle + half);
            }
            Frame::Circle => {
                // A view number's bubble; wider for a number that wouldn't fit.
                let radius = (self.z.bubble * MM_PER_PT / 2.0)
                    .max(width / 2.0 + self.z.tag_pad_x * MM_PER_PT);
                self.bubble(middle, radius, self.style.title_pen);
            }
        }
        let angle = if upright {
            std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        for (i, line) in lines.iter().enumerate() {
            // Each line's middle is `leading` under the one before, the lot about `at`.
            let down = (i as f64 - more / 2.0) * leading;
            let base = at - v * (down + cap / 2.0);
            self.text(base, size, bold, align, angle, line);
        }
    }

    /// A circle filled with paper.
    fn bubble(&mut self, center: DVec2, radius: f64, look: PenLook) {
        let ring: Vec<DVec2> = (0..64)
            .map(|i| {
                center + DVec2::from_angle(f64::from(i) * std::f64::consts::TAU / 64.0) * radius
            })
            .collect();
        self.fill(NOTES_LAYER, self.paper(), &[ring], true);
        self.out
            .push(NOTES_LAYER, page_pen(look), Prim::Circle { center, radius });
    }

    fn tag(&mut self, at: DVec2, to: Option<DVec2>, text: &str, small: bool, dot: bool) {
        if !at.is_finite() {
            return;
        }
        let c = self.map(at);
        let size = if small { self.z.small } else { self.z.note };
        let lines: Vec<&str> = text.lines().collect();
        let widest = (lines.iter())
            .map(|l| self.width(l, size, false))
            .fold(0.0, f64::max);
        let leading = self.z.leading * size * MM_PER_PT;
        let more = lines.len().saturating_sub(1) as f64;
        let half = DVec2::new(
            widest / 2.0 + self.z.tag_pad_x * MM_PER_PT,
            (size / 2.0 + self.z.tag_pad_y) * MM_PER_PT + more * leading / 2.0,
        );
        if let Some(to) = to.filter(|t| t.is_finite()).map(|t| self.map(t)) {
            let d = to - c;
            // Only when it points at something outside the box.
            if d.x.abs() > half.x || d.y.abs() > half.y {
                // From where the way to it leaves the box.
                let t = (half.x / d.x.abs()).min(half.y / d.y.abs());
                let dir = d.normalize();
                // The line stops inside an arrowhead, so its tip stays sharp; it runs to
                // the middle of a dot.
                let inset = if dot {
                    0.0
                } else {
                    self.z.arrow.x * MM_PER_PT * 0.5
                };
                let shaft_end = to - dir * inset;
                if (shaft_end - c).dot(dir) > (d * t).dot(dir) {
                    self.out
                        .line(NOTES_LAYER, self.note_pen(), c + d * t, shaft_end);
                }
                if dot {
                    let ring = dot_ring(to, self.z.leader_dot * MM_PER_PT / 2.0, 24);
                    self.fill(NOTES_LAYER, tone(self.style.note.color), &[ring], false);
                } else {
                    self.arrow(to, dir);
                }
            }
        }
        self.paper_box(c - half, c + half);
        let cap = self.cap_mm(size);
        for (i, line) in lines.iter().enumerate() {
            let down = (i as f64 - more / 2.0) * leading;
            let base = DVec2::new(c.x, c.y - down - cap / 2.0);
            self.text(base, size, false, Align::Center, 0.0, line);
        }
    }

    fn dim(&mut self, a: DVec2, b: DVec2, offset: f64, text: &str, note: &str) {
        if !(a.is_finite() && b.is_finite() && offset.is_finite()) {
            return;
        }
        let (a, b) = (self.map(a), self.map(b));
        let length = (b - a).length();
        if length < 1e-6 {
            return;
        }
        let dir = (b - a) / length;
        let left = dir.perp();
        let off = offset * self.k;
        let (a1, b1) = (a + left * off, b + left * off);
        let pen = self.note_pen();
        // Away from what is measured: the side the line was set off to.
        let away = if off < 0.0 { -left } else { left };
        if off.abs() > 1e-6 {
            let past = away * (self.z.witness_past * MM_PER_PT);
            self.out.line(NOTES_LAYER, pen, a, a1 + past);
            self.out.line(NOTES_LAYER, pen, b, b1 + past);
        }
        let arrow = self.z.arrow.x * MM_PER_PT;
        // The value's box.
        let size = self.z.note;
        let mut lines: Vec<Vec<Run>> = Vec::new();
        if !text.trim().is_empty() {
            lines.push(runs(text.trim(), self.z.fraction));
        }
        if !note.trim().is_empty() {
            lines.push(runs(note.trim(), 1.0));
        }
        let widest = (lines.iter())
            .map(|l| self.runs_width(l, size))
            .fold(0.0, f64::max);
        let leading = self.z.leading * size * MM_PER_PT;
        let more = lines.len().saturating_sub(1) as f64;
        let half = DVec2::new(
            widest / 2.0 + self.z.dim_pad_x * MM_PER_PT,
            (size / 2.0 + self.z.dim_pad_y) * MM_PER_PT + more * leading / 2.0,
        );
        // The box along the line and across it.
        let along = dir.x.abs() * half.x + dir.y.abs() * half.y;
        let across = left.x.abs() * half.x + left.y.abs() * half.y;
        let fits = lines.is_empty() || 2.0 * along + 2.0 * arrow <= length + 1e-9;
        if let Some(tick) = self.z.tick {
            // Ticks: the line runs past each, and a slash crosses it there.
            let past = dir * (self.z.witness_past * MM_PER_PT);
            self.out.line(NOTES_LAYER, pen, a1 - past, b1 + past);
            let slash = (dir + left).normalize_or_zero() * (tick * MM_PER_PT / 2.0);
            for end in [a1, b1] {
                self.out.line(NOTES_LAYER, pen, end - slash, end + slash);
            }
        } else if length >= 2.2 * arrow {
            // Arrowheads pointing out at the witness lines.
            let inset = dir * (arrow * 0.5);
            self.out.line(NOTES_LAYER, pen, a1 + inset, b1 - inset);
            self.arrow(a1, -dir);
            self.arrow(b1, dir);
        } else {
            // Too short for two: they point in from outside.
            let tail = dir * (2.0 * arrow);
            self.out.line(NOTES_LAYER, pen, a1 - tail, b1 + tail);
            self.arrow(a1, dir);
            self.arrow(b1, -dir);
        }
        if lines.is_empty() {
            return;
        }
        let mut c = (a1 + b1) / 2.0;
        if !fits {
            c += away * (across + self.z.witness_past * MM_PER_PT);
        }
        self.paper_box(c - half, c + half);
        let cap = self.cap_mm(size);
        let top = c.y + (cap + more * leading) / 2.0;
        for (i, line) in lines.iter().enumerate() {
            let y = top - cap - i as f64 * leading;
            self.runs_centred(line, size, c.x, y);
        }
    }

    fn title(&mut self, at: DVec2, number: &str, title: &str, scale: &str, width: f64) {
        if !at.is_finite() {
            return;
        }
        let p = self.map(at);
        let look = self.style.title_pen;
        let r = self.z.bubble * MM_PER_PT / 2.0;
        let y = p.y - self.z.title_drop * MM_PER_PT;
        let center = DVec2::new(p.x + r, y);
        let text_x = p.x + 2.0 * r + self.z.title_gap * MM_PER_PT;
        let size = self.z.title;
        // The rule: as long as the title says, or its usual length; and under all of the text.
        let text_end = text_x + self.width(title, size, true);
        let rule_end = if width.is_finite() && width > 0.0 {
            p.x + width * self.k
        } else {
            p.x + 2.0 * r + self.z.rule * MM_PER_PT
        };
        let end = rule_end.max(text_end + self.z.title_gap * MM_PER_PT / 2.0);
        self.out.line(
            NOTES_LAYER,
            page_pen(look),
            DVec2::new(p.x + 2.0 * r, y),
            DVec2::new(end, y),
        );
        self.bubble(center, r, look);
        let number_at = DVec2::new(center.x, y - self.cap_mm(size) / 2.0);
        self.text(number_at, size, true, Align::Center, 0.0, number);
        let title_at = DVec2::new(text_x, y + self.z.title_lift * MM_PER_PT);
        self.text(title_at, size, true, Align::Left, 0.0, title);
        let scale_at = DVec2::new(text_x, y - self.z.scale_drop * MM_PER_PT);
        let (size, bold) = (self.z.scale, self.z.scale_bold);
        self.text(scale_at, size, bold, Align::Left, 0.0, scale);
    }

    fn key(&mut self, at: DVec2, looks: &[(i32, String)], sheet: &str) {
        if !at.is_finite() {
            return;
        }
        let c = self.map(at);
        let look = self.style.key_pen;
        let pen = page_pen(look);
        let half = self.z.key * MM_PER_PT / 2.0;
        let points = vec![
            c + DVec2::X * half,
            c + DVec2::Y * half,
            c - DVec2::X * half,
            c - DVec2::Y * half,
        ];
        self.out.push(
            NOTES_LAYER,
            pen,
            Prim::Polyline {
                points,
                closed: true,
            },
        );
        self.bubble(c, self.z.key_circle * MM_PER_PT / 2.0, look);
        let size = self.z.key_sheet;
        let sheet_at = DVec2::new(c.x, c.y - self.cap_mm(size) / 2.0);
        self.text(sheet_at, size, true, Align::Center, 0.0, sheet);
        let size = self.z.key_number;
        let reach = self.z.key_out * MM_PER_PT;
        for (dir, number) in looks {
            let way = DVec2::from_angle(f64::from(*dir).to_radians());
            let m = c + way * reach;
            let number_at = DVec2::new(m.x, m.y - self.cap_mm(size) / 2.0);
            self.text(number_at, size, true, Align::Center, 0.0, number);
        }
    }
}
