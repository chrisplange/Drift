//! Glyph outlines for sketch text: a line of text as closed contours of lines and cubic
//! Béziers, at a cap height, from its baseline start, turned by an angle. Quadratic glyph
//! curves (TrueType) are raised to cubics exactly. Bold text is set in the font's bold face
//! where one is known, else its regular letters are drawn heavier; italic text is slanted.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock, RwLock};

use drift_core::tolerance;
use drift_core::{DVec2, Shape, SketchText, TextFont};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::page::{ITALIC_SLANT, TextStyle};

/// A system font's file and the face's index in it; `None` once it is known to be missing.
type Loaded = Option<(Arc<Vec<u8>>, u32)>;

/// System fonts made known with [`register_font`], by family name.
fn registry() -> &'static RwLock<HashMap<String, Loaded>> {
    static FONTS: OnceLock<RwLock<HashMap<String, Loaded>>> = OnceLock::new();
    FONTS.get_or_init(Default::default)
}

/// The bold faces of system fonts made known with [`register_bold_font`], by family name.
fn bold_registry() -> &'static RwLock<HashMap<String, Loaded>> {
    static FONTS: OnceLock<RwLock<HashMap<String, Loaded>>> = OnceLock::new();
    FONTS.get_or_init(Default::default)
}

/// A font file as the registry keeps it; one that doesn't read as a font counts as missing.
fn loaded(font: Option<(Vec<u8>, u32)>) -> Loaded {
    font.filter(|(data, index)| FontRef::from_index(data, *index).is_ok())
        .map(|(data, index)| (Arc::new(data), index))
}

/// Make a system font's file known for outlining text (`None`: it isn't installed here, so
/// text in it falls back to the built-in sans).
pub fn register_font(family: &str, font: Option<(Vec<u8>, u32)>) {
    let font = loaded(font);
    if let Ok(mut fonts) = registry().write() {
        fonts.insert(family.to_owned(), font);
    }
}

/// Make a system font's bold face known for outlining bold text (`None`: the family has no
/// bold face here, so its bold text is its regular letters drawn heavier).
pub fn register_bold_font(family: &str, font: Option<(Vec<u8>, u32)>) {
    let font = loaded(font);
    if let Ok(mut fonts) = bold_registry().write() {
        fonts.insert(family.to_owned(), font);
    }
}

/// Whether a system font's bold face is known: `None` if it hasn't been looked for yet, else
/// whether it was found.
pub fn bold_font_known(family: &str) -> Option<bool> {
    bold_registry()
        .read()
        .ok()?
        .get(family)
        .map(|font| font.is_some())
}

/// Whether a system font is known: `None` if it hasn't been looked for yet, else whether it
/// was found.
pub fn font_known(family: &str) -> Option<bool> {
    registry()
        .read()
        .ok()?
        .get(family)
        .map(|font| font.is_some())
}

/// Forget the fonts recorded as missing, so they are looked for again: more have become
/// available.
pub fn forget_missing_fonts() {
    for registry in [registry(), bold_registry()] {
        if let Ok(mut fonts) = registry.write() {
            fonts.retain(|_, font| font.is_some());
        }
    }
}

/// The bytes of a built-in font (the sans, or the monospaced one).
pub fn builtin_font(mono: bool) -> Arc<Vec<u8>> {
    font_data(if mono {
        &TextFont::Mono
    } else {
        &TextFont::Sans
    })
    .0
}

/// The font's file and face index: a built-in one, or a registered system font (the built-in
/// sans where that isn't installed).
fn font_data(font: &TextFont) -> (Arc<Vec<u8>>, u32) {
    static BUILT_IN: OnceLock<[Arc<Vec<u8>>; 2]> = OnceLock::new();
    let built_in = BUILT_IN.get_or_init(|| {
        [
            Arc::new(epaint_default_fonts::UBUNTU_LIGHT.to_vec()),
            Arc::new(epaint_default_fonts::HACK_REGULAR.to_vec()),
        ]
    });
    match font {
        TextFont::Sans => (built_in[0].clone(), 0),
        TextFont::Mono => (built_in[1].clone(), 0),
        TextFont::System(family) => registry()
            .read()
            .ok()
            .and_then(|fonts| fonts.get(family).cloned().flatten())
            .unwrap_or_else(|| (built_in[0].clone(), 0)),
    }
}

/// A face to set text in: a font file, the face's index in it, and whether its letters are
/// to be drawn heavier (bold, in a font without a bold face here).
struct Setting {
    data: Arc<Vec<u8>>,
    index: u32,
    heavier: bool,
}

/// The face `font` is set in with `bold`: a system font's bold face where one is known (and
/// the font itself is there), else the regular face, drawn heavier for bold.
fn setting(font: &TextFont, bold: bool) -> Setting {
    let bold_face = match font {
        TextFont::System(family) if bold && font_known(family) == Some(true) => bold_registry()
            .read()
            .ok()
            .and_then(|fonts| fonts.get(family).cloned().flatten()),
        _ => None,
    };
    match bold_face {
        Some((data, index)) => Setting {
            data,
            index,
            heavier: false,
        },
        None => {
            let (data, index) = font_data(font);
            Setting {
                data,
                index,
                heavier: bold,
            }
        }
    }
}

/// How much heavier bold letters are drawn in a font without a bold face, as fractions of
/// the em: each stroke grows this much on each side across the line, and up and down.
const HEAVIER: DVec2 = DVec2::new(0.025, 0.015);

/// Draw one glyph's contours (font units, y up) heavier by `by` on each side (FreeType's
/// emboldening: every point, handles too, moves out along the corner it sits on), then move
/// it up and along by the same so it still stands on the baseline at its start.
fn embolden(contours: &mut [Vec<Shape>], by: DVec2) {
    // The control polygon of a contour: every piece's start and handles.
    let polygon = |contour: &[Shape]| -> Vec<DVec2> {
        let mut points = Vec::new();
        for piece in contour {
            match *piece {
                Shape::Line { a, .. } => points.push(a),
                Shape::Bezier { p } => points.extend_from_slice(&p[..3]),
                _ => {}
            }
        }
        points
    };
    // Outer contours wind one way and counters the other; the glyph's total says which way
    // is out of the ink (it lies left of travel on a counter-clockwise outline).
    let area: f64 = contours
        .iter()
        .map(|c| {
            let p = polygon(c);
            (0..p.len())
                .map(|i| p[i].perp_dot(p[(i + 1) % p.len()]))
                .sum::<f64>()
        })
        .sum();
    let out = if area >= 0.0 { 1.0 } else { -1.0 };
    for contour in contours.iter_mut() {
        if contour
            .iter()
            .any(|s| !matches!(s, Shape::Line { .. } | Shape::Bezier { .. }))
        {
            continue;
        }
        let points = polygon(contour);
        let n = points.len();
        if n < 2 {
            continue;
        }
        let moved: Vec<DVec2> = (0..n)
            .map(|i| {
                let p = points[i];
                let distinct = |q: &DVec2| q.distance(p) > 1e-6;
                let prev = (1..n).map(|k| points[(i + n - k) % n]).find(distinct);
                let next = (1..n).map(|k| points[(i + k) % n]).find(distinct);
                let (Some(prev), Some(next)) = (prev, next) else {
                    return p + by;
                };
                let (din, dout) = ((p - prev).normalize(), (next - p).normalize());
                let normal = |d: DVec2| DVec2::new(d.y, -d.x) * out;
                // `by` off both sides of the corner; a sharp one is cut short.
                let shift = (normal(din) + normal(dout)) / (1.0 + din.dot(dout)).max(0.25);
                p + shift * by + by
            })
            .collect();
        let mut k = 0;
        for piece in contour.iter_mut() {
            match piece {
                Shape::Line { a, b } => {
                    *a = moved[k];
                    *b = moved[(k + 1) % n];
                    k += 1;
                }
                Shape::Bezier { p } => {
                    *p = [moved[k], moved[k + 1], moved[k + 2], moved[(k + 3) % n]];
                    k += 3;
                }
                _ => {}
            }
        }
    }
}

/// Collects one glyph's contours in font units, offset along the baseline.
struct Pen {
    offset: f64,
    contours: Vec<Vec<Shape>>,
    current: Vec<Shape>,
    start: DVec2,
    at: DVec2,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(f64::from(x) + self.offset, f64::from(y))
    }

    fn finish(&mut self) {
        if self.at.distance(self.start) > tolerance::same(self.at.abs().max_element())
            && !self.current.is_empty()
        {
            self.current.push(Shape::Line {
                a: self.at,
                b: self.start,
            });
        }
        if !self.current.is_empty() {
            self.contours.push(std::mem::take(&mut self.current));
        }
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.start = self.p(x, y);
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let b = self.p(x, y);
        if b.distance(self.at) > tolerance::same(b.abs().max_element()) {
            self.current.push(Shape::Line { a: self.at, b });
        }
        self.at = b;
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        // The same curve as a cubic: handles two thirds of the way to the control point.
        let (a, c, b) = (self.at, self.p(cx, cy), self.p(x, y));
        self.current.push(Shape::Bezier {
            p: [a, a + (c - a) * (2.0 / 3.0), b + (c - b) * (2.0 / 3.0), b],
        });
        self.at = b;
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p = [self.at, self.p(cx0, cy0), self.p(cx1, cy1), self.p(x, y)];
        self.current.push(Shape::Bezier { p });
        self.at = p[3];
    }

    fn close(&mut self) {
        self.finish();
    }
}

/// The contours of `text` in `font` with capitals `height` tall, starting at `at` on the
/// baseline and turned `angle` degrees counter-clockwise. Characters the font lacks are
/// skipped (with a space's width).
/// The most characters of a text that are outlined (a line of sketch text, not a document):
/// each one is tens of curves, redrawn every frame.
pub const MAX_OUTLINE_CHARS: usize = 2000;

pub fn text_contours(
    text: &str,
    font: &TextFont,
    height: f64,
    at: DVec2,
    angle: f64,
) -> Vec<Vec<Shape>> {
    styled_text_contours(text, font, TextStyle::REGULAR, height, at, angle)
}

/// [`text_contours`] in bold, italic or both, as `style` says (its tracking aside).
pub fn styled_text_contours(
    text: &str,
    font: &TextFont,
    style: TextStyle,
    height: f64,
    at: DVec2,
    angle: f64,
) -> Vec<Vec<Shape>> {
    let face = setting(font, style.bold);
    let look = Look {
        heavier: if face.heavier { HEAVIER } else { DVec2::ZERO },
        slant: if style.italic { ITALIC_SLANT } else { 0.0 },
    };
    outlines(&face.data, face.index, text, height, at, angle, 0.0, look)
}

/// The style a sketch text is set in.
pub fn sketch_style(t: &SketchText) -> TextStyle {
    TextStyle {
        bold: t.bold,
        italic: t.italic,
        tracking: 0.0,
    }
}

/// Each character's advance in font units, and the font's cap height in the same units.
fn advance_units(text: &str, font: &TextFont, bold: bool) -> (Vec<f64>, f64) {
    let face = setting(font, bold);
    let Ok(f) = FontRef::from_index(&face.data, face.index) else {
        return (vec![0.0; text.chars().count()], 1.0);
    };
    let metrics = f.metrics(Size::unscaled(), LocationRef::default());
    let em = f64::from(metrics.units_per_em.max(1));
    let cap = metrics
        .cap_height
        .map(f64::from)
        .filter(|c| *c > 0.0)
        .unwrap_or(0.7 * em);
    let charmap = f.charmap();
    let advances = f.glyph_metrics(Size::unscaled(), LocationRef::default());
    let space = charmap
        .map(' ')
        .and_then(|g| advances.advance_width(g))
        .map_or(0.3 * em, f64::from);
    // Letters drawn heavier are that much wider.
    let extra = if face.heavier {
        2.0 * HEAVIER.x * em
    } else {
        0.0
    };
    let units = text
        .chars()
        .map(|ch| {
            charmap
                .map(ch)
                .and_then(|g| advances.advance_width(g))
                .map_or(space, f64::from)
                + extra
        })
        .collect();
    (units, cap)
}

/// How wide `text` is in `font` with capitals `height` tall (advance widths, so a trailing
/// space counts).
pub fn line_width(text: &str, font: &TextFont, height: f64) -> f64 {
    styled_line_width(text, font, false, height)
}

/// [`line_width`], in bold or not.
pub fn styled_line_width(text: &str, font: &TextFont, bold: bool, height: f64) -> f64 {
    let (units, cap) = advance_units(text, font, bold);
    units.iter().sum::<f64>() * height / cap
}

/// How far each character of `text` moves along the line (see [`line_width`]).
pub fn advances(text: &str, font: &TextFont, height: f64) -> Vec<f64> {
    styled_advances(text, font, false, height)
}

/// [`advances`], in bold or not.
fn styled_advances(text: &str, font: &TextFont, bold: bool, height: f64) -> Vec<f64> {
    let (units, cap) = advance_units(text, font, bold);
    units.into_iter().map(|u| u * height / cap).collect()
}

/// The lines a text is set in, as byte ranges of it: where it breaks itself (`\n`), and,
/// with a `wrap` width, at the spaces that keep each line within it (the space at a break
/// belongs to neither line). A word longer than the width has a line to itself.
pub fn paragraph_spans(
    text: &str,
    font: &TextFont,
    height: f64,
    wrap: Option<f64>,
) -> Vec<Range<usize>> {
    styled_paragraph_spans(text, font, false, height, wrap)
}

/// [`paragraph_spans`], in bold or not.
pub fn styled_paragraph_spans(
    text: &str,
    font: &TextFont,
    bold: bool,
    height: f64,
    wrap: Option<f64>,
) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut from = 0;
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r');
        let next = from + raw.len() + 1;
        let Some(width) = wrap.filter(|w| *w > 0.0) else {
            spans.push(from..from + line.len());
            from = next;
            continue;
        };
        let (mut start, mut end, mut at) = (from, from, from);
        for word in line.split(' ') {
            let word_end = at + word.len();
            if end > start && styled_line_width(&text[start..word_end], font, bold, height) > width
            {
                spans.push(start..end);
                start = at;
            }
            end = word_end;
            at = word_end + 1;
        }
        spans.push(start..end);
        from = next;
    }
    spans
}

/// The lines a text is set in (see [`paragraph_spans`]).
pub fn paragraph_lines(text: &str, font: &TextFont, height: f64, wrap: Option<f64>) -> Vec<String> {
    styled_paragraph_lines(text, font, false, height, wrap)
}

/// [`paragraph_lines`], in bold or not.
pub fn styled_paragraph_lines(
    text: &str,
    font: &TextFont,
    bold: bool,
    height: f64,
    wrap: Option<f64>,
) -> Vec<String> {
    styled_paragraph_spans(text, font, bold, height, wrap)
        .into_iter()
        .map(|span| text[span].to_owned())
        .collect()
}

/// The word around the gap before character `index`: the characters it starts and ends
/// before. Between words, the gap itself.
pub fn word_range(text: &str, index: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let index = index.min(chars.len());
    let part = |c: &char| c.is_alphanumeric() || *c == '_' || *c == '\'';
    let before = chars[..index].iter().rev().take_while(|c| part(c)).count();
    let after = chars[index..].iter().take_while(|c| part(c)).count();
    (index - before, index + after)
}

/// A text of one or more lines.
#[derive(Clone, Copy, Debug)]
pub struct Paragraph<'a> {
    pub text: &'a str,
    pub font: &'a TextFont,
    /// Cap height.
    pub height: f64,
    /// The anchor: on the first baseline, at each line's start, middle or end per `align`.
    pub at: DVec2,
    /// Degrees counter-clockwise.
    pub angle: f64,
    pub align: drift_core::TextAlign,
    /// Baseline to baseline, in cap heights.
    pub spacing: f64,
    pub wrap: Option<f64>,
}

/// How far a caret and a selection reach below and above the baseline, in cap heights.
const CARET: (f64, f64) = (0.28, 1.14);

impl<'a> Paragraph<'a> {
    /// The paragraph set in `style` (bold, italic; its tracking aside).
    pub fn styled(self, style: TextStyle) -> StyledParagraph<'a> {
        StyledParagraph { para: self, style }
    }

    fn regular(self) -> StyledParagraph<'a> {
        self.styled(TextStyle::REGULAR)
    }

    /// The caret before character `index` (see [`StyledParagraph::caret`]).
    pub fn caret(&self, index: usize) -> [DVec2; 2] {
        self.regular().caret(index)
    }

    /// The gap between characters nearest `p` (see [`StyledParagraph::index_at`]).
    pub fn index_at(&self, p: DVec2) -> usize {
        self.regular().index_at(p)
    }

    /// See [`StyledParagraph::line_step`].
    pub fn line_step(&self, index: usize, by: isize) -> usize {
        self.regular().line_step(index, by)
    }

    /// See [`StyledParagraph::line_ends`].
    pub fn line_ends(&self, index: usize) -> (usize, usize) {
        self.regular().line_ends(index)
    }

    /// See [`StyledParagraph::selection`].
    pub fn selection(&self, from: usize, to: usize) -> Vec<[DVec2; 4]> {
        self.regular().selection(from, to)
    }

    /// See [`StyledParagraph::lines`].
    pub fn lines(&self) -> Vec<(String, DVec2)> {
        self.regular().lines()
    }

    /// See [`StyledParagraph::contours`].
    pub fn contours(&self) -> Vec<Vec<Shape>> {
        self.regular().contours()
    }
}

/// A sketch text as the paragraph it is set as, in its style.
pub fn sketch_paragraph(t: &SketchText) -> StyledParagraph<'_> {
    Paragraph {
        text: &t.text,
        font: &t.font,
        height: t.height,
        at: t.at,
        angle: t.angle,
        align: t.align,
        spacing: t.spacing,
        wrap: t.wrap,
    }
    .styled(sketch_style(t))
}

/// A [`Paragraph`] set in bold, italic or both. Bold letters are wider, so the lines, the
/// carets and the selections follow it; italic ones lean, but carets stand upright.
#[derive(Clone, Copy, Debug)]
pub struct StyledParagraph<'a> {
    pub para: Paragraph<'a>,
    pub style: TextStyle,
}

impl StyledParagraph<'_> {
    fn spans(&self) -> Vec<Range<usize>> {
        styled_paragraph_spans(
            self.para.text,
            self.para.font,
            self.style.bold,
            self.para.height,
            self.para.wrap,
        )
    }

    fn width(&self, line: &str) -> f64 {
        styled_line_width(line, self.para.font, self.style.bold, self.para.height)
    }

    /// From along the first baseline and up from it, to the drawing.
    fn out(&self, local: DVec2) -> DVec2 {
        self.para.at + DVec2::from_angle(self.para.angle.to_radians()).rotate(local)
    }

    /// Where line `k` starts, along and up from the anchor.
    fn start(&self, k: usize, span: &Range<usize>) -> DVec2 {
        let line = &self.para.text[span.clone()];
        DVec2::new(
            -self.para.align.factor() * self.width(line.trim_end()),
            -(k as f64) * self.para.spacing * self.para.height,
        )
    }

    /// The byte a character index is at.
    fn byte(&self, index: usize) -> usize {
        self.para
            .text
            .char_indices()
            .nth(index)
            .map_or(self.para.text.len(), |(b, _)| b)
    }

    fn chars_before(&self, byte: usize) -> usize {
        self.para.text[..byte].chars().count()
    }

    /// The line the gap before byte `at` is on.
    fn line_of(spans: &[Range<usize>], at: usize) -> usize {
        spans
            .iter()
            .rposition(|s| s.start <= at)
            .unwrap_or_default()
    }

    /// The gap before character `index`: its line, and where it is along and up from the
    /// anchor.
    fn locate(&self, index: usize) -> (usize, DVec2) {
        let spans = self.spans();
        let at = self.byte(index);
        let k = Self::line_of(&spans, at);
        let span = &spans[k];
        let along = self.width(&self.para.text[span.start..at.clamp(span.start, span.end)]);
        (k, self.start(k, span) + DVec2::new(along, 0.0))
    }

    /// The gap on line `k` nearest `x` (along from the anchor), as a character index.
    fn gap_on(&self, k: usize, span: &Range<usize>, x: f64) -> usize {
        let line = &self.para.text[span.clone()];
        let mut from = self.start(k, span).x;
        let mut gap = 0;
        for advance in styled_advances(line, self.para.font, self.style.bold, self.para.height) {
            if x < from + advance / 2.0 {
                break;
            }
            from += advance;
            gap += 1;
        }
        self.chars_before(span.start) + gap
    }

    /// The caret before character `index`: its foot and its head, a little below the
    /// baseline to a little above the capitals.
    pub fn caret(&self, index: usize) -> [DVec2; 2] {
        let (_, base) = self.locate(index);
        let up = DVec2::new(0.0, self.para.height);
        [self.out(base - up * CARET.0), self.out(base + up * CARET.1)]
    }

    /// The gap between characters nearest `p`, as a character index.
    pub fn index_at(&self, p: DVec2) -> usize {
        let local = DVec2::from_angle(-self.para.angle.to_radians()).rotate(p - self.para.at);
        let spans = self.spans();
        let pitch = (self.para.spacing * self.para.height)
            .abs()
            .max(tolerance::NONE);
        // Lines are picked by their middles: half a cap height above each baseline.
        let k = ((self.para.height / 2.0 - local.y) / pitch)
            .round()
            .clamp(0.0, (spans.len() - 1) as f64) as usize;
        self.gap_on(k, &spans[k], local.x)
    }

    /// The gap `by` lines below (above, if negative) the one before `index`, as near under
    /// it as the line allows. Off the top is the text's start, off the bottom its end.
    pub fn line_step(&self, index: usize, by: isize) -> usize {
        let spans = self.spans();
        let (k, at) = self.locate(index);
        match k.checked_add_signed(by) {
            None => 0,
            Some(to) if to >= spans.len() => self.para.text.chars().count(),
            Some(to) => self.gap_on(to, &spans[to], at.x),
        }
    }

    /// The first and last gaps of the line the gap before `index` is on.
    pub fn line_ends(&self, index: usize) -> (usize, usize) {
        let spans = self.spans();
        let span = &spans[Self::line_of(&spans, self.byte(index))];
        (self.chars_before(span.start), self.chars_before(span.end))
    }

    /// The boxes behind the characters from gap `from` to gap `to`, one per line (corners
    /// in order). A line break inside the range shows as a little extra at the line's end.
    pub fn selection(&self, from: usize, to: usize) -> Vec<[DVec2; 4]> {
        let (from, to) = (self.byte(from.min(to)), self.byte(from.max(to)));
        if from == to {
            return Vec::new();
        }
        let width = |a: usize, b: usize| self.width(&self.para.text[a..b]);
        let (low, high) = (self.para.height * CARET.0, self.para.height * CARET.1);
        self.spans()
            .iter()
            .enumerate()
            .filter(|(_, span)| from <= span.end && to >= span.start)
            .filter_map(|(k, span)| {
                let (a, b) = (from.max(span.start), to.min(span.end));
                let start = self.start(k, span);
                let x0 = start.x + width(span.start, a);
                let mut x1 = start.x + width(span.start, b);
                if to > span.end {
                    x1 += 0.3 * self.para.height;
                }
                (x1 > x0).then(|| {
                    [
                        self.out(DVec2::new(x0, start.y - low)),
                        self.out(DVec2::new(x1, start.y - low)),
                        self.out(DVec2::new(x1, start.y + high)),
                        self.out(DVec2::new(x0, start.y + high)),
                    ]
                })
            })
            .collect()
    }

    /// Each line with where its baseline starts.
    pub fn lines(&self) -> Vec<(String, DVec2)> {
        self.spans()
            .iter()
            .enumerate()
            .map(|(k, span)| {
                (
                    self.para.text[span.clone()].to_owned(),
                    self.out(self.start(k, span)),
                )
            })
            .collect()
    }

    /// The outlines of every line (see [`text_contours`]).
    pub fn contours(&self) -> Vec<Vec<Shape>> {
        self.lines()
            .into_iter()
            .flat_map(|(line, start)| {
                styled_text_contours(
                    &line,
                    self.para.font,
                    self.style,
                    self.para.height,
                    start,
                    self.para.angle,
                )
            })
            .collect()
    }
}

/// The size a font is set at (its em) for capitals `height` tall.
pub fn em_size(font: &TextFont, height: f64) -> f64 {
    let (data, index) = font_data(font);
    let Ok(f) = FontRef::from_index(&data, index) else {
        return height / 0.7;
    };
    let metrics = f.metrics(Size::unscaled(), LocationRef::default());
    let em = f64::from(metrics.units_per_em.max(1));
    let cap = metrics
        .cap_height
        .map(f64::from)
        .filter(|c| *c > 0.0)
        .unwrap_or(0.7 * em);
    height * em / cap
}

/// Capital height over the em of `font`.
pub fn cap_ratio_of(font: &TextFont) -> f64 {
    let em = em_size(font, 1.0);
    if em > 0.0 { 1.0 / em } else { 0.7 }
}

/// The file `font` is set in, and the face's index in it; for `bold` its bold face, `None` where
/// it has none that is known.
pub fn face_of(font: &TextFont, bold: bool) -> Option<(Arc<Vec<u8>>, u32)> {
    let face = setting(font, bold);
    (!face.heavier).then_some((face.data, face.index))
}

/// `contours` of a line of text from `at`, turned by `angle` (radians), slanted as italics are.
pub fn slanted(contours: Vec<Vec<Shape>>, at: DVec2, angle: f64) -> Vec<Vec<Shape>> {
    let dir = DVec2::from_angle(angle);
    let to = |p: DVec2| p + dir * ((p - at).dot(dir.perp()) * ITALIC_SLANT);
    let piece = |s: Shape| match s {
        Shape::Line { a, b } => Shape::Line { a: to(a), b: to(b) },
        Shape::Bezier { p } => Shape::Bezier { p: p.map(to) },
        other => other,
    };
    let ring = |c: Vec<Shape>| c.into_iter().map(piece).collect();
    contours.into_iter().map(ring).collect()
}

/// Glyph contours as closed rings of points (curves flattened), for filling.
pub fn contour_rings(contours: &[Vec<Shape>]) -> Vec<Vec<DVec2>> {
    contours
        .iter()
        .map(|contour| {
            let mut ring = Vec::new();
            for piece in contour {
                match *piece {
                    Shape::Line { a, b } => {
                        if ring.is_empty() {
                            ring.push(a);
                        }
                        ring.push(b);
                    }
                    Shape::Bezier { p } => {
                        if ring.is_empty() {
                            ring.push(p[0]);
                        }
                        let points = piece.flatten(drift_core::tolerance::FLATTEN_MM);
                        ring.extend(points.into_iter().skip(1));
                    }
                    _ => {}
                }
            }
            ring
        })
        .filter(|r| r.len() >= 3)
        .collect()
}

thread_local! {
    /// Inside [`catch_glyph`]: a panic is a damaged font's, caught, and not a crash.
    static IN_GLYPH: Cell<bool> = const { Cell::new(false) };
}

/// Run `f`, which draws a glyph of a font from outside Drift, with a panic in it caught:
/// read-fonts can panic on a damaged glyph (#583). `None` if it panicked. The panic hook is
/// passed over for such a panic, so the app's crash log doesn't log it (with a backtrace, on
/// every frame the text is drawn) or report a crash at the next start. The web build aborts on
/// a panic, so there this catches nothing.
pub fn catch_glyph<T>(f: impl FnOnce() -> T) -> Option<T> {
    quiet_glyph_panics();
    let outer = IN_GLYPH.replace(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    IN_GLYPH.set(outer);
    result.ok()
}

/// Put a panic hook over the one there (the app's crash log, installed first thing at start)
/// that ignores panics inside [`catch_glyph`] and hands every other panic on to it.
fn quiet_glyph_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !IN_GLYPH.try_with(Cell::get).unwrap_or(false) {
                before(info);
            }
        }));
    });
}

/// A glyph of a font file: the file's address and length, the face and the glyph id.
type GlyphKey = (usize, usize, u32, u32);

/// Glyphs whose outline panicked, left out from then on. A font file freed (its family
/// registered again) whose address and length another one later gets would have the same
/// glyphs left out: at worst a letter missing, never a panic.
fn damaged() -> &'static RwLock<HashSet<GlyphKey>> {
    static DAMAGED: OnceLock<RwLock<HashSet<GlyphKey>>> = OnceLock::new();
    DAMAGED.get_or_init(Default::default)
}

/// Whether any glyph is in [`damaged`]: drawing text needn't look until one is.
static ANY_DAMAGED: AtomicBool = AtomicBool::new(false);

fn glyph_damaged(key: GlyphKey) -> bool {
    ANY_DAMAGED.load(Ordering::Relaxed)
        && damaged().read().is_ok_and(|glyphs| glyphs.contains(&key))
}

fn mark_damaged(key: GlyphKey) {
    if let Ok(mut glyphs) = damaged().write() {
        glyphs.insert(key);
        ANY_DAMAGED.store(true, Ordering::Relaxed);
    }
}

/// The contours of `text` in a font file's face (see [`text_contours`]), with `tracking` (a
/// fraction of the font size) added after each letter.
pub fn contours_in(
    data: &[u8],
    index: u32,
    text: &str,
    height: f64,
    at: DVec2,
    angle: f64,
    tracking: f64,
) -> Vec<Vec<Shape>> {
    outlines(
        data,
        index,
        text,
        height,
        at,
        angle,
        tracking,
        Look::default(),
    )
}

/// How letters are drawn beyond the face's own: heavier by so much of the em on each side,
/// and slanted (the tangent of the lean).
#[derive(Clone, Copy, Default)]
struct Look {
    heavier: DVec2,
    slant: f64,
}

/// [`contours_in`], drawn in `look`.
#[allow(clippy::too_many_arguments)]
fn outlines(
    data: &[u8],
    index: u32,
    text: &str,
    height: f64,
    at: DVec2,
    angle: f64,
    tracking: f64,
    look: Look,
) -> Vec<Vec<Shape>> {
    let text: String = text.chars().take(MAX_OUTLINE_CHARS).collect();
    let text = text.as_str();
    let Ok(f) = FontRef::from_index(data, index) else {
        return Vec::new();
    };
    let metrics = f.metrics(Size::unscaled(), LocationRef::default());
    let em = f64::from(metrics.units_per_em.max(1));
    let cap = metrics
        .cap_height
        .map(f64::from)
        .filter(|c| *c > 0.0)
        .unwrap_or(0.7 * em);
    let scale = height / cap;
    let charmap = f.charmap();
    let glyphs = f.outline_glyphs();
    let advances = f.glyph_metrics(Size::unscaled(), LocationRef::default());
    let space = charmap
        .map(' ')
        .and_then(|g| advances.advance_width(g))
        .map_or(0.3 * em, f64::from);
    let heavier = look.heavier * em;
    let mut pen = Pen {
        offset: 0.0,
        contours: Vec::new(),
        current: Vec::new(),
        start: DVec2::ZERO,
        at: DVec2::ZERO,
    };
    for ch in text.chars() {
        let Some(gid) = charmap.map(ch) else {
            pen.offset += space + tracking * em + 2.0 * heavier.x;
            continue;
        };
        if let Some(glyph) = glyphs.get(gid) {
            let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
            // A glyph whose outline panicked (#583) is left out, as one whose outline fails is,
            // and isn't drawn again: text is outlined every frame.
            let first = pen.contours.len();
            let key = (data.as_ptr() as usize, data.len(), index, gid.to_u32());
            if !glyph_damaged(key) && catch_glyph(|| glyph.draw(settings, &mut pen)).is_none() {
                pen.contours.truncate(first);
                pen.current.clear();
                mark_damaged(key);
            }
            pen.finish();
            if heavier != DVec2::ZERO {
                embolden(&mut pen.contours[first..], heavier);
            }
        }
        pen.offset +=
            advances.advance_width(gid).map_or(space, f64::from) + tracking * em + 2.0 * heavier.x;
    }
    let rotor = DVec2::from_angle(angle.to_radians());
    // Italic letters lean about the baseline.
    let place = |p: DVec2| at + rotor.rotate(DVec2::new(p.x + look.slant * p.y, p.y) * scale);
    pen.contours
        .into_iter()
        .map(|contour| {
            contour
                .into_iter()
                .map(|s| match s {
                    Shape::Line { a, b } => Shape::Line {
                        a: place(a),
                        b: place(b),
                    },
                    Shape::Bezier { p } => Shape::Bezier { p: p.map(place) },
                    other => other,
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::unreachable,
    reason = "a test fails loudly on a shape it didn't expect"
)]
mod tests {
    use super::*;

    #[test]
    fn letters_have_closed_outlines_at_the_cap_height() {
        let contours = text_contours("HO", &TextFont::Sans, 10.0, DVec2::ZERO, 0.0);
        // H is one contour, O two (outside and counter).
        assert_eq!(contours.len(), 3);
        for c in &contours {
            let start = match c[0] {
                Shape::Line { a, .. } => a,
                Shape::Bezier { p } => p[0],
                _ => unreachable!(),
            };
            let end = match c[c.len() - 1] {
                Shape::Line { b, .. } => b,
                Shape::Bezier { p } => p[3],
                _ => unreachable!(),
            };
            assert!(start.distance(end) < 1e-9, "closed");
        }
        // The H stands on the baseline and is the cap height tall.
        let bounds: drift_core::Bounds = contours[0].iter().map(Shape::bounds).collect();
        assert!(
            bounds.min.y.abs() < 0.05 && (bounds.max.y - 10.0).abs() < 0.05,
            "{bounds:?}"
        );
        // Turned 90°: it rises along +y from the start.
        let turned = text_contours("H", &TextFont::Mono, 10.0, DVec2::new(5.0, 5.0), 90.0);
        let b: drift_core::Bounds = turned.iter().flatten().map(Shape::bounds).collect();
        assert!(b.max.x <= 5.0 + 1e-9 && b.min.y >= 5.0 - 1e-9, "{b:?}");
    }

    #[test]
    fn paragraphs_break_align_and_wrap() {
        use drift_core::TextAlign;
        let font = TextFont::Sans;
        let para = |text: &'static str, align, wrap| Paragraph {
            text,
            font: &TextFont::Sans,
            height: 10.0,
            at: DVec2::new(100.0, 50.0),
            angle: 0.0,
            align,
            spacing: 1.5,
            wrap,
        };
        // Two lines: the second a line spacing below the first, both from the anchor.
        let left = para("HO\nH", TextAlign::Left, None).lines();
        assert_eq!(left.len(), 2);
        assert_eq!(left[0], ("HO".to_owned(), DVec2::new(100.0, 50.0)));
        assert_eq!(left[1], ("H".to_owned(), DVec2::new(100.0, 35.0)));
        // Centred and right-aligned lines sit about, and end at, the anchor.
        let (wide, narrow) = (line_width("HO", &font, 10.0), line_width("H", &font, 10.0));
        assert!(wide > narrow && narrow > 5.0);
        let centre = para("HO\nH", TextAlign::Center, None).lines();
        assert!((centre[0].1.x - (100.0 - wide / 2.0)).abs() < 1e-9);
        assert!((centre[1].1.x - (100.0 - narrow / 2.0)).abs() < 1e-9);
        let right = para("HO\nH", TextAlign::Right, None).lines();
        assert!((right[1].1.x - (100.0 - narrow)).abs() < 1e-9);
        // The outlines are where the lines are: the second line's are a spacing lower.
        let contours = para("H\nH", TextAlign::Left, None).contours();
        let ys: Vec<f64> = contours
            .iter()
            .flatten()
            .map(|s| s.bounds().min.y)
            .collect();
        let (top, bottom) = (
            ys.iter().copied().fold(f64::MIN, f64::max),
            ys.iter().copied().fold(f64::MAX, f64::min),
        );
        assert!(
            (bottom - 35.0).abs() < 1e-6 && top >= 50.0 - 1e-6,
            "{bottom} {top}"
        );
        // Turned a quarter turn, lines stack to the right (down, turned).
        let mut turned = para("H\nH", TextAlign::Left, None);
        turned.angle = 90.0;
        assert!(turned.lines()[1].1.distance(DVec2::new(115.0, 50.0)) < 1e-9);

        // Wrapping: lines break at spaces to stay within the width; the text's own breaks
        // stay; a word wider than the width has a line to itself.
        let text = "HO HO HO HO\nHOHOHOHOHO H";
        let width = line_width("HO HO", &font, 10.0) + 0.01;
        let lines = paragraph_lines(text, &font, 10.0, Some(width));
        assert_eq!(lines, ["HO HO", "HO HO", "HOHOHOHOHO", "H"]);
        assert!(
            lines[..2]
                .iter()
                .all(|l| line_width(l, &font, 10.0) <= width)
        );
        assert_eq!(paragraph_lines(text, &font, 10.0, None).len(), 2);
        // A blank line is a line.
        assert_eq!(paragraph_lines("A\n\nB", &font, 10.0, None), ["A", "", "B"]);
    }

    #[test]
    fn carets_and_selections_follow_the_lines() {
        use drift_core::TextAlign;
        let font = TextFont::Sans;
        let w = |t: &str| line_width(t, &font, 10.0);
        let mut para = Paragraph {
            text: "HO HO\nH\n\nOH",
            font: &font,
            height: 10.0,
            at: DVec2::new(100.0, 50.0),
            angle: 0.0,
            align: TextAlign::Left,
            spacing: 1.5,
            wrap: None,
        };
        // A caret stands on its line's baseline, as far along as the letters before it.
        let foot = |p: &Paragraph<'_>, i| {
            let [a, b] = p.caret(i);
            a + (b - a) * CARET.0 / (CARET.0 + CARET.1)
        };
        assert!(foot(&para, 0).distance(DVec2::new(100.0, 50.0)) < 1e-9);
        assert!(foot(&para, 2).distance(DVec2::new(100.0 + w("HO"), 50.0)) < 1e-9);
        assert!(foot(&para, 5).distance(DVec2::new(100.0 + w("HO HO"), 50.0)) < 1e-9);
        // After the break it is at the start of the next line; an empty line has one too.
        assert!(foot(&para, 6).distance(DVec2::new(100.0, 35.0)) < 1e-9);
        assert!(foot(&para, 8).distance(DVec2::new(100.0, 20.0)) < 1e-9);
        assert!(foot(&para, 11).distance(DVec2::new(100.0 + w("OH"), 5.0)) < 1e-9);
        let [a, b] = para.caret(0);
        assert!(
            (b - a).x.abs() < 1e-9 && (b - a).y > 10.0,
            "upright, taller than a capital"
        );

        // A point finds the nearest gap on the nearest line; and every gap finds itself.
        assert_eq!(para.index_at(DVec2::new(100.0 + w("H") * 0.4, 55.0)), 0);
        assert_eq!(para.index_at(DVec2::new(100.0 + w("H") * 0.6, 55.0)), 1);
        assert_eq!(
            para.index_at(DVec2::new(500.0, 55.0)),
            5,
            "past the end of the line"
        );
        assert_eq!(
            para.index_at(DVec2::new(0.0, 38.0)),
            6,
            "before the second line"
        );
        assert_eq!(para.index_at(DVec2::new(130.0, 24.0)), 8, "the empty line");
        assert_eq!(
            para.index_at(DVec2::new(500.0, -900.0)),
            11,
            "below everything"
        );
        assert_eq!(para.index_at(DVec2::new(0.0, 900.0)), 0, "above everything");
        for i in 0..=11 {
            assert_eq!(para.index_at(foot(&para, i) + DVec2::new(0.0, 4.0)), i);
        }

        // Up and down keep the place along the line as well as the lines allow.
        assert_eq!(para.line_step(4, 1), 7, "the second line is shorter");
        assert_eq!(para.line_step(1, 1), 7);
        assert_eq!(para.line_step(0, 1), 6);
        assert_eq!(para.line_step(7, -1), 1);
        assert_eq!(para.line_step(3, -1), 0, "off the top: the start");
        assert_eq!(para.line_step(9, 1), 11, "off the bottom: the end");
        assert_eq!(para.line_step(7, 2), 9 + usize::from(w("H") > w("O") / 2.0));
        assert_eq!(para.line_ends(3), (0, 5));
        assert_eq!(para.line_ends(6), (6, 7));
        assert_eq!(para.line_ends(8), (8, 8));
        assert_eq!(para.line_ends(11), (9, 11));

        // A selection is a box per line it touches; a break inside it shows at the line end.
        assert!(para.selection(3, 3).is_empty());
        let one = para.selection(5, 3);
        assert_eq!(one.len(), 1);
        assert!(one[0][0].distance(DVec2::new(100.0 + w("HO "), 50.0 - 2.8)) < 1e-9);
        assert!(one[0][2].distance(DVec2::new(100.0 + w("HO HO"), 50.0 + 11.4)) < 1e-9);
        let all = para.selection(0, 11);
        assert_eq!(all.len(), 4, "the empty line shows its break");
        assert!((all[0][1].x - (100.0 + w("HO HO") + 3.0)).abs() < 1e-9);
        assert!((all[2][1].x - all[2][0].x - 3.0).abs() < 1e-9);
        assert!(
            (all[3][1].x - (100.0 + w("OH"))).abs() < 1e-9,
            "nothing after the end"
        );
        assert_eq!(para.selection(5, 6).len(), 1, "just the break");

        // Centred lines: carets and picks move with them.
        para.align = TextAlign::Center;
        assert!(foot(&para, 6).distance(DVec2::new(100.0 - w("H") / 2.0, 35.0)) < 1e-9);
        assert_eq!(para.index_at(DVec2::new(100.0 + w("H"), 38.0)), 7);
        assert_eq!(
            para.index_at(DVec2::new(100.0 - w("HO HO") / 2.0 - 1.0, 55.0)),
            0
        );
        // Turned a quarter turn, everything turns about the anchor.
        para.align = TextAlign::Left;
        para.angle = 90.0;
        assert!(foot(&para, 2).distance(DVec2::new(100.0, 50.0 + w("HO"))) < 1e-9);
        assert!(foot(&para, 6).distance(DVec2::new(115.0, 50.0)) < 1e-9);
        assert_eq!(para.index_at(DVec2::new(96.0, 50.0 + w("HO") + 0.1)), 2);
        assert_eq!(para.index_at(DVec2::new(111.0, 49.0)), 6);
        let [a, b] = para.caret(0);
        assert!((b - a).y.abs() < 1e-9 && (b - a).x < -10.0);

        // Wrapped: the space at a break belongs to the line before it, and a caret after it
        // starts the next line.
        let text = "HO HO HO";
        let wrapped = Paragraph {
            text,
            wrap: Some(w("HO HO") + 0.01),
            angle: 0.0,
            ..para
        };
        assert_eq!(
            paragraph_spans(text, &font, 10.0, wrapped.wrap),
            [0..5, 6..8]
        );
        assert!(foot(&wrapped, 5).distance(DVec2::new(100.0 + w("HO HO"), 50.0)) < 1e-9);
        assert!(foot(&wrapped, 6).distance(DVec2::new(100.0, 35.0)) < 1e-9);
        assert_eq!(wrapped.line_ends(7), (6, 8));
        assert_eq!(wrapped.line_step(1, 1), 7);
        // Leading and doubled spaces are kept as typed.
        assert_eq!(
            paragraph_lines(" A  B", &font, 10.0, Some(1000.0)),
            [" A  B"]
        );

        // Words.
        assert_eq!(word_range("see detail 4a.", 6), (4, 10));
        assert_eq!(word_range("see detail 4a.", 4), (4, 10));
        assert_eq!(word_range("see detail 4a.", 10), (4, 10));
        assert_eq!(word_range("see detail 4a.", 14), (14, 14));
        assert_eq!(word_range("a  b", 2), (2, 2));
        assert_eq!(word_range("Ø12", 99), (0, 3));
    }

    /// The ink a glyph's contours cover (non-zero: each contour's signed area, counters
    /// taking theirs away).
    fn ink(contours: &[Vec<Shape>]) -> f64 {
        contour_rings(contours)
            .iter()
            .map(|r| {
                (0..r.len())
                    .map(|i| r[i].perp_dot(r[(i + 1) % r.len()]))
                    .sum::<f64>()
                    / 2.0
            })
            .sum::<f64>()
            .abs()
    }

    #[test]
    fn bold_letters_are_heavier_and_wider_and_italic_ones_lean() {
        let style = |bold, italic| TextStyle {
            bold,
            italic,
            tracking: 0.0,
        };
        for font in [TextFont::Sans, TextFont::Mono] {
            let set = |s| styled_text_contours("HOB", &font, s, 10.0, DVec2::ZERO, 0.0);
            let bounds = |c: &[Vec<Shape>]| -> drift_core::Bounds {
                c.iter().flatten().map(Shape::bounds).collect()
            };
            let (plain, bold) = (set(style(false, false)), set(style(true, false)));
            assert_eq!(plain.len(), bold.len(), "the same contours");
            // More ink (strokes grow outwards, counters shrink), so the outside of each
            // contour is found the right way round for TrueType and CFF windings alike.
            assert!(
                ink(&bold) > ink(&plain) * 1.2,
                "{} {}",
                ink(&bold),
                ink(&plain)
            );
            // Still on the baseline, from the same start; a little taller, and wider by
            // what its advances gained.
            let (p, b) = (bounds(&plain), bounds(&bold));
            assert!(
                (b.min.y - p.min.y).abs() < 0.05 && b.min.x >= p.min.x - 1e-9,
                "{b:?} {p:?}"
            );
            assert!(b.max.y > p.max.y && b.max.y < p.max.y + 1.0, "{b:?} {p:?}");
            let grown =
                styled_line_width("HOB", &font, true, 10.0) - line_width("HOB", &font, 10.0);
            assert!(grown > 0.0);
            assert!(
                ((b.max.x - p.max.x) - grown).abs() < grown / 2.0,
                "{grown} {b:?} {p:?}"
            );

            // Italic: the same letters leaning right about the baseline.
            let italic = set(style(false, true));
            let i = bounds(&italic);
            assert!((i.min.y - p.min.y).abs() < 1e-6 && (i.max.y - p.max.y).abs() < 1e-6);
            assert!(i.max.x > p.max.x + 1.0, "{i:?} {p:?}");
            assert!(
                (ink(&italic) - ink(&plain)).abs() < ink(&plain) * 1e-3,
                "a shear keeps area"
            );
            // Both: heavier and leaning.
            let both = set(style(true, true));
            assert!(ink(&both) > ink(&plain) * 1.2 && bounds(&both).max.x > b.max.x);
        }
    }

    #[test]
    fn bold_paragraphs_set_their_lines_carets_and_selections_wider() {
        use drift_core::TextAlign;
        let font = TextFont::Sans;
        let para = Paragraph {
            text: "HO HO HO",
            font: &font,
            height: 10.0,
            at: DVec2::ZERO,
            angle: 0.0,
            align: TextAlign::Left,
            spacing: 1.5,
            wrap: Some(line_width("HO HO", &font, 10.0) + 0.01),
        };
        let bold = para.styled(TextStyle::BOLD);
        // The plain text wraps after two words; bold, they no longer fit.
        assert_eq!(para.lines().len(), 2);
        assert_eq!(bold.lines().len(), 3);
        // Carets and picks go by the bold advances.
        let w = styled_line_width("HO", &font, true, 10.0);
        assert!(bold.caret(2)[0].distance(DVec2::new(w, -2.8)) < 1e-9);
        assert_eq!(bold.index_at(DVec2::new(w + 0.1, 5.0)), 2);
        assert!((bold.selection(0, 2)[0][1].x - w).abs() < 1e-9);
        // A sketch text's paragraph is set in its style.
        let mut t = SketchText::new("HO", DVec2::ZERO, 10.0);
        t.bold = true;
        t.italic = true;
        let set = sketch_paragraph(&t);
        assert!(set.style.bold && set.style.italic);
        assert_eq!(
            set.contours(),
            styled_text_contours("HO", &font, set.style, 10.0, DVec2::ZERO, 0.0)
        );
    }
}
