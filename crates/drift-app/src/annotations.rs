//! Dimensions and relation glyphs on the canvas: layout (for hit testing) and painting.
//!
//! Dimension labels are stored as an offset in world units from an anchor on the measured
//! geometry (see [`dimension_anchor`]), so they travel with the geometry. Everything else (gaps,
//! arrow sizes, text) is in screen space so annotations stay readable at any zoom.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU as TAU32;

use drift_core::{
    ArrowStyle, Constraint, ConstraintId, DVec2, Document, DraftStyle, EntityId, EntityKind,
    LineKind, Tolerance, Units,
};
use drift_core::{DimTextAt, ExtensionLines, LineWeight};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

use crate::overlay::ScreenMap;
use drift_edit::labels::{angle_vertex, center_of, dimension_anchor, foot, line_points, ray_from};

/// Default distance of a dimension label from the geometry, in logical points.
const DEFAULT_OFFSET_PT: f64 = 28.0;
/// The least a linear dimension's line stands off what it measures, on screen (points): it
/// keeps to the side it was placed on, however close it is dragged.
pub const RELIEF_PT: f32 = 12.0;
/// How far around a dimension's text a click still lands on it (points).
pub const TEXT_REACH: f32 = 6.0;
/// A relation glyph's tile, on screen (points).
pub const GLYPH_SIZE: f32 = 18.0;
/// How far a glyph stands off a line: the tile's edge the same 5.5 pt off it at any tile
/// size, so a bigger tile grows away from the geometry, not onto it.
const GLYPH_OFF_LINE: f32 = GLYPH_SIZE / 2.0 + 5.5;
/// How far a glyph stands off a point (or a circle's edge), along each axis: likewise.
const GLYPH_OFF_POINT: f32 = GLYPH_SIZE / 2.0 + 4.5;
/// The tile size the glyph icons were drawn for; they scale with the tile.
const GLYPH_ICON_BASE: f32 = 15.0;
/// The space kept between a glyph pushed aside and what it was pushed off (points).
const GLYPH_CLEARANCE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationState {
    Normal,
    Hovered,
    Selected,
    Conflict,
    Preview,
}

#[derive(Clone, Copy)]
pub struct AnnotationColors {
    pub normal: Color32,
    pub hovered: Color32,
    pub selected: Color32,
    pub conflict: Color32,
    pub preview: Color32,
    /// Driven (reference) dimensions.
    pub driven: Color32,
    pub text_background: Color32,
    pub glyph_background: Color32,
}

impl AnnotationColors {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                normal: Color32::from_rgb(0x8f, 0xc9, 0xd9),
                hovered: Color32::from_rgb(0xff, 0xd2, 0x7a),
                selected: Color32::from_rgb(0xf5, 0xa6, 0x23),
                conflict: Color32::from_rgb(0xff, 0x5d, 0x5d),
                preview: Color32::from_rgb(0x5e, 0xd3, 0xa3),
                driven: Color32::from_rgb(0x8a, 0x90, 0x99),
                text_background: crate::theme::canvas(true),
                glyph_background: Color32::from_rgb(0x2a, 0x2e, 0x35),
            }
        } else {
            Self {
                normal: Color32::from_rgb(0x1f, 0x6f, 0x86),
                hovered: Color32::from_rgb(0xf0, 0xa8, 0x30),
                selected: Color32::from_rgb(0xe0, 0x86, 0x00),
                conflict: Color32::from_rgb(0xd3, 0x2f, 0x2f),
                preview: Color32::from_rgb(0x13, 0x9a, 0x6a),
                driven: Color32::from_rgb(0x7a, 0x80, 0x88),
                text_background: crate::theme::canvas(false),
                glyph_background: Color32::from_rgb(0xe8, 0xea, 0xee),
            }
        }
    }

    /// Black on white: a sheet's annotations as they print, drawn on its paper. (The page
    /// itself is recorded in `output`'s `print_colors`, which is these: a change to either
    /// is a change to both, or a note typed on a sheet changes colour as the typing ends.)
    /// `dark`: on dark paper, light on it.
    pub(crate) fn paper(dark: bool) -> Self {
        let ink = |v: u8| crate::sheet_paper::shown(drift_core::Rgb([v; 3]), dark);
        let (black, white) = (ink(0), ink(0xff));
        Self {
            normal: black,
            hovered: black,
            selected: black,
            conflict: black,
            preview: black,
            driven: black,
            text_background: white,
            glyph_background: white,
        }
    }

    /// The colours dimensions and notes are drawn in: the drawing's own colour if it has one
    /// that shows against the canvas, otherwise white on the dark canvas and charcoal on the
    /// light one. (Relation glyphs keep the theme's colours.)
    pub fn drafting(dark: bool, color: Option<drift_core::Rgb>) -> Self {
        let theme = if dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(0x33, 0x36, 0x3a)
        };
        let normal = color
            .and_then(|c| drift_edit::editor::contrast(c.0, dark))
            .map_or(theme, |[r, g, b]| Color32::from_rgb(r, g, b));
        Self {
            normal,
            ..Self::new(dark)
        }
    }

    /// The same colours, faded: for dimensions and annotations hidden on the canvas, while
    /// hidden ones are shown.
    pub fn faded(&self) -> Self {
        let f = |c: Color32| c.gamma_multiply(0.4);
        Self {
            normal: f(self.normal),
            hovered: f(self.hovered),
            selected: f(self.selected),
            conflict: f(self.conflict),
            preview: f(self.preview),
            driven: f(self.driven),
            ..*self
        }
    }

    fn color(&self, state: AnnotationState) -> Color32 {
        match state {
            AnnotationState::Normal => self.normal,
            AnnotationState::Hovered => self.hovered,
            AnnotationState::Selected => self.selected,
            AnnotationState::Conflict => self.conflict,
            AnnotationState::Preview => self.preview,
        }
    }
}

/// The relative luminance of an opaque colour (WCAG 2).
fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// The contrast ratio of two opaque colours (1 to 21, WCAG 2).
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The contrast text needs against its background: WCAG AA for body text.
pub const LEGIBLE: f32 = 4.5;

/// `color`, darkened on light paper or lightened on dark paper just as far as it takes to
/// read as text against `paper` ([`LEGIBLE`]); as it is if it already does. A faded
/// (translucent) colour is left faded.
pub fn legible(color: Color32, paper: Color32) -> Color32 {
    if color.a() < 255 || contrast_ratio(color, paper) >= LEGIBLE {
        return color;
    }
    let toward = if luminance(paper) > 0.18 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    (1..=20)
        .map(|k| crate::theme::mix(color, toward, k as f32 / 20.0))
        .find(|c| contrast_ratio(*c, paper) >= LEGIBLE)
        .unwrap_or(toward)
}

// ---------------------------------------------------------------------------------------------
// Dimensions

/// Where a dimension's label goes when the user hasn't placed it.
pub fn default_offset(doc: &Document, c: &Constraint, scale: f64) -> DVec2 {
    let d = DEFAULT_OFFSET_PT / scale;
    // Points, or lines standing for their midpoints.
    let p = |id| doc.ref_point(id);
    let diagonal = DVec2::new(1.0, 1.0).normalize();
    match *c {
        Constraint::Distance { a, b, .. } => match (p(a), p(b)) {
            (Some(pa), Some(pb)) if pa != pb => (pb - pa).normalize().perp() * d,
            _ => DVec2::new(0.0, d),
        },
        Constraint::HorizontalDistance { .. } => DVec2::new(0.0, d),
        Constraint::VerticalDistance { .. } => DVec2::new(d, 0.0),
        Constraint::PointLineDistance { point, line, .. } => {
            match p(point).and_then(|q| foot(doc, q, line).map(|f| (q, f))) {
                Some((q, f)) if q != f => (q - f).normalize().perp() * d,
                _ => DVec2::new(0.0, d),
            }
        }
        Constraint::Radius { curve, .. } | Constraint::Diameter { curve, .. } => {
            let r = drift_solver::radius_of(doc, curve).unwrap_or(0.0);
            diagonal * (r + d)
        }
        // Across the ring, the number midway between the two circles: to the right, or on arcs
        // through the middle of the one that turns less (so it sits on both where they run
        // side by side, #523).
        Constraint::RadialGap { a, b, .. } => {
            let r = |id| drift_solver::radius_of(doc, id).unwrap_or(0.0);
            let arc = |id| match doc.shape(id) {
                Some(drift_core::Shape::Arc { start, sweep, .. }) => Some((start, sweep)),
                _ => None,
            };
            let toward = [a, b]
                .into_iter()
                .filter_map(arc)
                .min_by(|p, q| p.1.abs().total_cmp(&q.1.abs()))
                .map_or(DVec2::X, |(start, sweep)| {
                    DVec2::from_angle(start + sweep / 2.0)
                });
            toward * (r(a) + r(b)) * 0.5
        }
        Constraint::Angle { a, b, degrees } => {
            // Inside the dimensioned angle, between the lines themselves where it can be.
            let bisector =
                angle_sectors(doc, a, b, degrees).map_or(diagonal, |sectors| sectors[0].bisector());
            bisector * d * 2.0
        }
        Constraint::PointAngle { at, a, b, .. } => {
            let sector = point_sector(doc, [at, a, b]);
            sector.map_or(diagonal, |s| s.bisector()) * d * 2.0
        }
        _ => DVec2::ZERO,
    }
}

/// Where a radius dimension's arrow lands, where its leader starts, and where its text goes,
/// for a label dragged to `label` (screen points, y down). On an arc (`sweep`: its start and counter-clockwise sweep,
/// radians) the arrow always lands on the arc itself: toward the label where the arc is,
/// else straight through the centre from the far side, else radially at the arc's nearer
/// end, with the text on the leader's end (as a linear dimension's text keeps to its line).
fn radius_leader(
    center: Pos2,
    label: Pos2,
    r: f32,
    sweep: Option<(f64, f64)>,
) -> (Pos2, Pos2, Pos2) {
    let v = dir(center, label);
    let outside = (label - center).length() > r;
    let toward = |u: Vec2| (center + u * r, if outside { label } else { center }, label);
    let Some((start, sweep)) = sweep else {
        return toward(v);
    };
    // Screen y is down; arc angles are counter-clockwise with y up.
    let screen = |a: f64| vec2(a.cos() as f32, -a.sin() as f32);
    let on_arc = |u: Vec2| {
        let a = f64::from(-u.y).atan2(f64::from(u.x));
        (a - start).rem_euclid(std::f64::consts::TAU) <= sweep + 1e-9
    };
    if on_arc(v) {
        return toward(v);
    }
    if on_arc(-v) {
        // The leader runs from the label through the centre to the arc.
        return (center - v * r, label, label);
    }
    // Neither way meets the arc: the leader stays radial, through whichever end is nearer
    // the label, and runs out as far as the label (clear of the arc), the text at its end.
    let ends = [screen(start), screen(start + sweep)];
    let u = if ends[0].dot(v) >= ends[1].dot(v) {
        ends[0]
    } else {
        ends[1]
    };
    let from = center + u * (label - center).dot(u).max(r + RELIEF_PT);
    (center + u * r, from, from)
}

/// One of the four angles two crossing lines make: from the direction `from`, turning
/// `sweep` radians (counter-clockwise positive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sector {
    pub from: DVec2,
    pub sweep: f64,
}

impl Sector {
    pub fn bisector(&self) -> DVec2 {
        DVec2::from_angle(self.from.y.atan2(self.from.x) + self.sweep / 2.0)
    }

    pub fn to(&self) -> DVec2 {
        DVec2::from_angle(self.from.y.atan2(self.from.x) + self.sweep)
    }
}

/// The two angles between lines `a` and `b` that measure `degrees` (they are opposite each
/// other across the vertex). The first starts on line `a` itself, and when the angle between
/// the lines as drawn is the one dimensioned it ends on line `b` too; the second is its
/// mirror image through the vertex.
pub fn angle_sectors(
    doc: &Document,
    a: EntityId,
    b: EntityId,
    degrees: f64,
) -> Option<[Sector; 2]> {
    let vertex = angle_vertex(doc, a, b)?;
    let (r1, r2) = (ray_from(doc, a, vertex)?, ray_from(doc, b, vertex)?);
    // From line a's ray to line b's, the short way round.
    let between = r1.perp_dot(r2).atan2(r1.dot(r2));
    let corner = between.abs().to_degrees();
    let sweep = if (corner - degrees).abs() <= (180.0 - corner - degrees).abs() {
        between
    } else {
        // The dimension is of the other angle: from line a to line b carried on through
        // the vertex.
        between - std::f64::consts::PI * between.signum()
    };
    Some([Sector { from: r1, sweep }, Sector { from: -r1, sweep }])
}

/// The angle about a point `at` from the way to `a` counter-clockwise to the way to `b`, as it is
/// drawn: up to a whole turn.
pub(crate) fn point_sector(doc: &Document, [at, a, b]: [EntityId; 3]) -> Option<Sector> {
    let corner = doc.point(at).ok()?;
    let way = |p| (doc.point(p).ok()? - corner).try_normalize();
    let (from, to) = (way(a)?, way(b)?);
    let sweep = from.perp_dot(to).atan2(from.dot(to));
    // (None at all, a hair short as it is solved, is not once round.)
    let turned = sweep <= -drift_solver::NO_TURN;
    let sweep = if turned {
        sweep + std::f64::consts::TAU
    } else {
        sweep.max(0.0)
    };
    Some(Sector { from, sweep })
}

/// How far drawn geometry runs from `at` in the direction `out` (a unit vector): along lines
/// through `at` parallel to `out`, and on along lines that carry on from their ends (a wall
/// drawn in pieces). An extension line from `at` going `out` would run on top of it that far.
/// 0 when no line does. Construction lines and lines on hidden layers don't count.
///
/// Dimensions are laid out every frame, two of these each: the drawing's lines are gathered
/// once per change to it, and each answer is kept until the drawing changes.
pub(crate) fn geometry_run(doc: &Document, at: DVec2, out: DVec2) -> f64 {
    thread_local! {
        static RUNS: std::cell::RefCell<RunCache> = Default::default();
    }
    // (The document's address too: two documents can share a revision.)
    let key = (
        std::ptr::from_ref(doc) as usize,
        doc.structure(),
        doc.revision(),
    );
    RUNS.with_borrow_mut(|cache| {
        if cache.key != Some(key) {
            cache.key = Some(key);
            cache.answers.clear();
            cache.lines = doc
                .iter()
                .filter(|(id, e)| e.style != LineKind::Construction && doc.is_visible(*id))
                .filter_map(|(_, e)| match e.kind {
                    EntityKind::Line { a, b } => Some((doc.point(a).ok()?, doc.point(b).ok()?)),
                    _ => None,
                })
                .collect();
        }
        let ask = [at.x, at.y, out.x, out.y].map(f64::to_bits);
        if let Some(&reach) = cache.answers.get(&ask) {
            return reach;
        }
        let reach = run_along(&cache.lines, at, out);
        cache.answers.insert(ask, reach);
        reach
    })
}

/// [`geometry_run`]'s lines (of the drawing it last looked at) and answers.
#[derive(Default)]
struct RunCache {
    key: Option<(usize, u64, u64)>,
    lines: Vec<(DVec2, DVec2)>,
    answers: HashMap<[u64; 4], f64>,
}

/// [`geometry_run`] among `lines` (every visible, drawn line of the drawing).
fn run_along(lines: &[(DVec2, DVec2)], at: DVec2, out: DVec2) -> f64 {
    let tol = 1e-6 * (1.0 + at.abs().max_element());
    let lines: Vec<(DVec2, DVec2)> = lines
        .iter()
        .copied()
        .filter(|(a, b)| {
            let len = (*b - *a).length();
            len > tol && (*b - *a).perp_dot(out).abs() <= 1e-6 * len
        })
        .collect();
    let mut reach = 0.0;
    for _ in 0..64 {
        let tip = at + out * reach;
        let next = lines
            .iter()
            .filter(|(a, _)| (tip - *a).perp_dot(out).abs() <= tol)
            .filter_map(|(a, b)| {
                let (ta, tb) = ((*a - at).dot(out), (*b - at).dot(out));
                (ta.min(tb) <= reach + tol && reach <= ta.max(tb) + tol).then_some(ta.max(tb))
            })
            .fold(reach, f64::max);
        if next <= reach + tol {
            break;
        }
        reach = next;
    }
    reach
}

#[derive(Clone, Debug)]
pub enum DimShape {
    /// Extension lines from the measured points `p` to the dimension line ends `d`. Each is
    /// drawn from `start` along it from `p` (a gap past the measured point, or past geometry
    /// it would run along, or where it was put by hand). `ends` are the measured points in
    /// the sketch and the extension lines' directions there, for dragging their starts.
    Linear {
        p: [Pos2; 2],
        d: [Pos2; 2],
        start: [f32; 2],
        ends: [Option<(DVec2, DVec2)>; 2],
    },
    /// A leader from `from` to the arrow tip `tip` on the curve.
    Radius { center: Pos2, tip: Pos2, from: Pos2 },
    /// A line across the circle through its centre, arrows at both ends.
    Diameter { ends: [Pos2; 2] },
    /// An arc around `center` from screen angle `start` sweeping `sweep` (radians, y-down),
    /// with an extension line to each end the measured line doesn't reach.
    Angular {
        extensions: [Option<[Pos2; 2]>; 2],
        center: Pos2,
        radius: f32,
        start: f32,
        sweep: f32,
    },
}

impl DimShape {
    /// A linear dimension's extension line at end `i` (0 or 1), from where it starts to the
    /// dimension line (without its overshoot), if it is drawn.
    pub fn extension_line(&self, i: usize) -> Option<[Pos2; 2]> {
        let DimShape::Linear { p, d, start, .. } = self else {
            return None;
        };
        let v = d[i] - p[i];
        let len = v.length();
        (len > 1e-3 && len > start[i]).then(|| [p[i] + v / len * start[i], d[i]])
    }

    /// Grips at the starts of a linear dimension's extension lines: the end, where the grip
    /// is, and the measured point and direction in the sketch a drag measures along.
    pub fn extension_grips(&self) -> Vec<(usize, Pos2, DVec2, DVec2)> {
        let DimShape::Linear { p, d, start, ends } = self else {
            return Vec::new();
        };
        (0..2)
            .filter_map(|i| {
                let (at, out) = ends[i]?;
                Some((i, p[i] + dir(p[i], d[i]) * start[i], at, out))
            })
            .collect()
    }
}

/// Logical points per millimetre on paper (96 dpi), for drafting sizes on screen.
pub const PT_PER_MM: f32 = (96.0 / drift_core::units::MM_PER_INCH) as f32;

/// Dimension drawing sizes on screen, from the document's drafting style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DimStyle {
    pub text: f32,
    /// The heads at its first and second ends (a radius has only the first's).
    pub arrows: [ArrowStyle; 2],
    pub arrow_len: f32,
    pub gap: f32,
    pub overshoot: f32,
    /// Where a linear dimension's value goes.
    pub text_at: DimTextAt,
    /// What its lines print at.
    pub weight: LineWeight,
    /// The extension lines drawn, and how far back from the dimension line each runs (0: to the
    /// geometry).
    pub extensions: ExtensionLines,
    pub ext_length: f32,
    /// What is behind its text is hidden.
    pub mask: bool,
}

/// What a line of `weight` prints at (mm): a hairline has a width too.
pub fn printed_mm(weight: LineWeight) -> f64 {
    if weight.mm() > 0.0 {
        weight.mm()
    } else {
        crate::output::HAIRLINE
    }
}

/// The clear space (points on paper) between the middle of a dimension line of `weight` and
/// text beside it.
fn clearance(weight: LineWeight) -> f32 {
    let over = (printed_mm(weight) - LineWeight::DIMENSION.mm()).max(0.0);
    1.5 + over as f32 * PT_PER_MM / 2.0
}

/// How wide (points) a dimension's lines of `weight` are on the canvas: a point as they are
/// unless set otherwise, and in proportion.
fn stroke_width(weight: LineWeight) -> f32 {
    (printed_mm(weight) / LineWeight::DIMENSION.mm()) as f32
}

impl DimStyle {
    /// The sizes at a fixed size on screen, text kept between 8 and 40 points.
    pub fn of(style: &DraftStyle) -> Self {
        Self::sized(style, Sizing::Screen)
    }

    /// The sizes for `sizing`: on paper (sheets, and the canvas) every size is
    /// the style's, the text set so its capitals are `text_height` high; on screen they are
    /// today's, text clamped.
    pub fn sized(style: &DraftStyle, sizing: Sizing) -> Self {
        let arrows = [style.arrow, style.arrow_far.unwrap_or(style.arrow)];
        let arrow_len = head_points(style.arrow_size, sizing);
        match sizing {
            Sizing::Screen => {
                let pt = |mm: f64| (mm as f32 * PT_PER_MM).clamp(0.0, 60.0);
                Self {
                    text: pt(style.text_height).clamp(8.0, 40.0),
                    arrows,
                    arrow_len,
                    gap: pt(style.extension_gap),
                    overshoot: pt(style.extension_overshoot),
                    // (A temporary dimension is plain, however the drawing's are.)
                    text_at: style.text_at,
                    weight: LineWeight::DIMENSION,
                    extensions: ExtensionLines::Both,
                    ext_length: 0.0,
                    mask: true,
                }
            }
            Sizing::Paper => {
                let pt = |mm: f64| (mm.max(0.0) as f32) * PT_PER_MM;
                Self {
                    text: paper_font(style.text_height),
                    arrows,
                    arrow_len,
                    gap: pt(style.extension_gap),
                    overshoot: pt(style.extension_overshoot),
                    text_at: style.text_at,
                    weight: style.line_weight,
                    extensions: style.extensions,
                    ext_length: pt(style.extension_length),
                    mask: style.text_mask,
                }
            }
        }
    }
}

impl DimStyle {
    /// Whether a dimension line `len` long has its heads inside it, pointing out; a shorter
    /// one's point in from outside.
    pub fn roomy(&self, len: f32) -> bool {
        len > 2.5 * self.arrow_len || self.arrows.iter().all(|a| a.fits_any_length())
    }

    /// The style as far as dimensions on one line are drawn alike by it: which extension lines
    /// each has, and where its text is, are its own.
    pub fn in_chain(&self) -> Self {
        Self {
            text_at: if self.text_at.along() {
                DimTextAt::Above
            } else {
                DimTextAt::Horizontal
            },
            extensions: ExtensionLines::Both,
            ext_length: 0.0,
            mask: true,
            ..*self
        }
    }

    /// Whether neither head takes up any of the line.
    fn headless(&self) -> bool {
        self.arrows.iter().all(|a| a.centred())
    }
}

/// How long (points) a head of `mm` on paper is drawn for `sizing`.
pub fn head_points(mm: f64, sizing: Sizing) -> f32 {
    match sizing {
        Sizing::Screen => (mm as f32 * PT_PER_MM).clamp(0.0, 60.0).max(3.0),
        Sizing::Paper => (mm.max(0.0) as f32) * PT_PER_MM,
    }
}

/// The font size (points at 96 dpi, an em) that sets text with capitals `cap_mm` high on
/// paper in the drawing's font (the font `drift_io::pdf` prints in, so "3.5 mm" text prints
/// 3.5 mm high).
pub fn paper_font(cap_mm: f64) -> f32 {
    (cap_mm.max(0.0) / drift_draft::font::cap_ratio()) as f32 * PT_PER_MM
}

impl Default for DimStyle {
    fn default() -> Self {
        Self::of(&DraftStyle::default())
    }
}

// ---------------------------------------------------------------------------------------------
// Annotation space: where dimensions and notes are laid out, and at what size

/// How dimensions and notes are sized where they're drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sizing {
    /// A fixed size on screen, whatever the zoom (temporary dimensions).
    Screen,
    /// Their size on paper: sheets, and the canvas.
    Paper,
}

/// A uniform scaling of screen space: `p` ↦ `c + p·k`, from a layout made about the origin.
/// It takes a layout made on paper onto the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub c: Pos2,
    pub k: f32,
}

impl Zoom {
    pub fn p(&self, p: Pos2) -> Pos2 {
        self.c + p.to_vec2() * self.k
    }

    pub fn v(&self, v: Vec2) -> Vec2 {
        v * self.k
    }

    pub fn len(&self, l: f32) -> f32 {
        l * self.k
    }

    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_two_pos(self.p(r.min), self.p(r.max))
    }

    /// The scaling back.
    pub fn inverse(&self) -> Zoom {
        let k = 1.0 / self.k;
        Zoom {
            c: (-self.c.to_vec2() * k).to_pos2(),
            k,
        }
    }
}

/// Where annotations are laid out and how big they are: the screen map they're laid out on,
/// their sizing, the scaling that takes that layout onto the screen (the canvas at print
/// size lays out on paper, as a sheet does, then scales it), and how many world mm a paper
/// mm is there (a placed label's offset is kept in paper mm).
#[derive(Clone, Debug)]
pub struct AnnoSpace {
    pub map: ScreenMap,
    pub sizing: Sizing,
    pub zoom: Option<Zoom>,
    pub world_per_paper: f64,
    /// Whether text can be cut out of a solid shape in the paper's colour. Not in CAD model
    /// space, which has no paper: its background is the CAD program's own, black or white,
    /// so solid flags are drawn as rings there.
    pub knockout: bool,
    /// What of the model is seen, through a view's crop: grid lines' bubbles come in to it.
    pub window: Option<Window>,
    /// Whether a dimension linked to a formula is marked with a Σ: on the model canvas,
    /// where the drawing is worked on, and never on paper (a sheet, a print, an export).
    pub formula_marks: bool,
}

/// The part of the model a view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub crop: drift_core::Bounds,
    /// It is the circle in `crop`, not all of it (a round detail).
    pub round: bool,
}

impl Window {
    /// Whether a circle of radius `r` about `p` is all in it.
    pub fn holds(&self, p: DVec2, r: f64) -> bool {
        let half = self.crop.size() * 0.5;
        let off = p - (self.crop.min + self.crop.max) * 0.5;
        // (Just touching its edge is in it.)
        let slack = 1e-6 * half.max_element();
        if self.round {
            off.length() + r <= half.min_element() + slack
        } else {
            (off.abs() + r).cmple(half + slack).all()
        }
    }

    /// The part of the way from `a` to `b` (0 to 1) where a circle of radius `r` about the
    /// point is all in it, first to last.
    pub fn run(&self, a: DVec2, b: DVec2, r: f64) -> Option<(f64, f64)> {
        let middle = (self.crop.min + self.crop.max) * 0.5;
        let half = self.crop.size() * 0.5 - r;
        if half.min_element() <= 0.0 {
            return None;
        }
        if !self.round {
            return drift_core::Bounds::from_center_half_size(middle, half).clip_segment(a, b);
        }
        let (d, from) = (b - a, a - middle);
        let (l2, along) = (d.length_squared(), d.dot(from));
        let root = along * along - l2 * (from.length_squared() - half.min_element().powi(2));
        if l2 <= 0.0 || root < 0.0 {
            return None;
        }
        let t0 = ((-along - root.sqrt()) / l2).max(0.0);
        let t1 = ((-along + root.sqrt()) / l2).min(1.0);
        (t0 <= t1).then_some((t0, t1))
    }
}

impl AnnoSpace {
    /// At a fixed size on `map` (a screen), in a drawing at 1 : `n`.
    pub fn screen(map: &ScreenMap, n: f64) -> Self {
        Self {
            map: map.clone(),
            sizing: Sizing::Screen,
            zoom: None,
            world_per_paper: positive_scale(n),
            knockout: true,
            window: None,
            formula_marks: false,
        }
    }

    /// On `map`, a page's points at 96 dpi for a view at 1 : `n` (a sheet).
    pub fn sheet(map: &ScreenMap, n: f64) -> Self {
        Self {
            map: map.clone(),
            sizing: Sizing::Paper,
            zoom: None,
            world_per_paper: positive_scale(n),
            knockout: true,
            window: None,
            formula_marks: false,
        }
    }

    /// The canvas `map` at print size for a drawing at 1 : `n`: laid out as a 1 : `n` sheet
    /// prints it, about the origin, and scaled onto the canvas about its centre.
    pub fn print(map: &ScreenMap, n: f64) -> Self {
        let n = positive_scale(n);
        let paper = f64::from(PT_PER_MM) / n;
        Self {
            map: ScreenMap {
                rect: Rect::from_center_size(Pos2::ZERO, map.rect.size()),
                camera: drift_render::Camera {
                    turn: map.camera.turn,
                    center: map.camera.center,
                    scale: paper,
                },
            },
            sizing: Sizing::Paper,
            zoom: Some(Zoom {
                c: map.rect.center(),
                k: (map.camera.scale / paper) as f32,
            }),
            world_per_paper: n,
            knockout: true,
            window: None,
            formula_marks: false,
        }
    }

    /// The model's canvas `map` in a drawing at 1 : `n`: at print size, but never so small or
    /// so big that the drawing's own text, `text_height` mm high on paper, is outside
    /// [`SHOWN_PT`] on screen (#426). Text, arrows and gaps are sized together, as for another
    /// scale; what was placed stays where it is in the model ([`Self::world_per_paper`]).
    pub fn canvas(map: &ScreenMap, n: f64, text_height: f64) -> Self {
        let n = positive_scale(n);
        let shown =
            f64::from(paper_font(text_height)) * map.camera.scale * n / f64::from(PT_PER_MM);
        if !(shown.is_finite() && shown > 0.0) {
            return Self::print(map, n);
        }
        let within = shown.clamp(f64::from(SHOWN_PT[0]), f64::from(SHOWN_PT[1]));
        Self {
            world_per_paper: n,
            ..Self::print(map, n * within / shown)
        }
    }

    /// Points on [`Self::map`] to a paper mm something is placed at. Its sizes are for the
    /// scale it is laid out at; places are at the drawing's, which is another one on a canvas
    /// where the sizes are limited.
    pub fn placed_mm(&self) -> f32 {
        match self.zoom {
            Some(_) => (self.map.camera.scale * self.world_per_paper) as f32,
            None => PT_PER_MM,
        }
    }

    /// The size annotations print at, as a part of the size they are shown at: 1 at print
    /// size, less where they are shown larger.
    pub fn print_ratio(&self) -> f32 {
        self.placed_mm() / PT_PER_MM
    }

    /// A dimension's label offset (world mm) from its stored one (paper mm).
    pub fn label_world(&self, paper: DVec2) -> DVec2 {
        paper * self.world_per_paper
    }

    /// Dimension `id`'s placed label offset, in world mm.
    pub fn placement(&self, doc: &Document, id: ConstraintId) -> Option<DVec2> {
        doc.placement(id).map(|p| self.label_world(p))
    }

    /// Logical points per world mm on the screen.
    pub fn screen_scale(&self) -> f64 {
        self.map.camera.scale * self.zoom.map_or(1.0, |z| f64::from(z.k))
    }

    /// Logical points per world mm on the map annotations are laid out on (what
    /// [`default_offset`] takes).
    pub fn layout_scale(&self) -> f64 {
        self.map.camera.scale
    }

    /// Where an unplaced dimension's label goes (world mm from its anchor).
    pub fn default_offset(&self, doc: &Document, c: &Constraint) -> DVec2 {
        let scale = match self.zoom {
            // (Where it is at print size, whatever size it is shown at.)
            Some(_) => f64::from(PT_PER_MM) / self.world_per_paper,
            None => self.layout_scale(),
        };
        default_offset(doc, c, scale)
    }

    /// `style`'s sizes here.
    pub fn style(&self, style: &DraftStyle) -> DimStyle {
        DimStyle::sized(style, self.sizing)
    }

    /// A dimension laid out on [`Self::map`], taken to the screen.
    pub fn dim_to_screen(&self, l: DimLayout) -> DimLayout {
        match self.zoom {
            Some(z) => l.mapped(&z),
            None => l,
        }
    }

    /// An annotation laid out on [`Self::map`], taken to the screen.
    pub fn note_to_screen(&self, l: crate::notes::NoteLayout) -> crate::notes::NoteLayout {
        match self.zoom {
            Some(z) => l.mapped(&z),
            None => l,
        }
    }

    /// Lay out a dimension (see [`layout_dimension`]) and take it to the screen. `placement`
    /// is its label offset in world mm.
    pub fn layout_dimension(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        id: Option<ConstraintId>,
        c: &Constraint,
        placement: Option<DVec2>,
    ) -> Option<DimLayout> {
        layout_dimension(painter, doc, id, c, placement, self).map(|l| self.dim_to_screen(l))
    }

    /// Lay out an offset's distance (see [`layout_gap`]) and take it to the screen.
    pub fn layout_gap(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        gap: &drift_edit::offsets::Gap,
    ) -> Option<DimLayout> {
        layout_gap(painter, doc, gap, self).map(|l| self.dim_to_screen(l))
    }

    /// Lay out a ring's angle (see [`layout_sweep`]) and take it to the screen.
    pub fn layout_sweep(
        &self,
        painter: &egui::Painter,
        doc: &Document,
        sweep: &drift_edit::array_dims::Sweep,
    ) -> Option<DimLayout> {
        layout_sweep(painter, doc, sweep, self).map(|l| self.dim_to_screen(l))
    }

    /// Lay out every annotation (see [`crate::notes::layout_annotations`]), taken to the
    /// screen.
    pub fn layout_annotations(
        &self,
        painter: &egui::Painter,
        doc: &Document,
    ) -> Vec<crate::notes::NoteLayout> {
        crate::notes::layout_annotations(painter, doc, self)
            .into_iter()
            .map(|l| self.note_to_screen(l))
            .collect()
    }

    /// Paint a dimension laid out here (and taken to the screen) with `pen` (the screen's
    /// painter, or a recorder).
    pub fn paint_dimension(
        &self,
        pen: &dyn Pen,
        dim: &DimLayout,
        state: AnnotationState,
        colors: &AnnotationColors,
    ) {
        match self.zoom {
            Some(z) => {
                let paper = dim.clone().mapped(&z.inverse());
                let pen = ZoomPen {
                    inner: pen,
                    zoom: z,
                };
                paint_dimension(&pen, &paper, state, colors);
            }
            None => paint_dimension(pen, dim, state, colors),
        }
    }

    /// Paint an annotation laid out here (and taken to the screen) with `pen`, in `style`
    /// (the annotation's drafting style).
    pub fn paint_annotation(
        &self,
        pen: &dyn Pen,
        l: &crate::notes::NoteLayout,
        state: AnnotationState,
        colors: &AnnotationColors,
        style: &DraftStyle,
    ) {
        let sizes = self.style(style);
        match self.zoom {
            Some(z) => {
                let paper = l.clone().mapped(&z.inverse());
                let pen = ZoomPen {
                    inner: pen,
                    zoom: z,
                };
                crate::notes::paint_annotation(&pen, &paper, state, colors, &sizes);
            }
            None => crate::notes::paint_annotation(pen, l, state, colors, &sizes),
        }
    }
}

/// `n` if it is a usable scale (1 : n), else 1.
fn positive_scale(n: f64) -> f64 {
    if n.is_finite() && n > 0.0 { n } else { 1.0 }
}

/// The least and most size (font points) the drawing's own annotation text has on the model's
/// canvas; between them it is at print size.
pub const SHOWN_PT: [f32; 2] = [10.0, 40.0];

/// Text under this size on screen (points) is greeked: shown as a faint bar where it is.
pub const GREEK_PT: f32 = 4.0;
/// How strong such a bar is, of its text's colour.
pub const BAR_FADE: f32 = 0.35;
/// Text is rasterised at sizes on a ladder this far apart (2^¼), up to [`LADDER_MAX_PT`],
/// and scaled the rest of the way: zooming re-lays a label out only when it crosses a step.
const LADDER_STEP: f32 = 1.189_207_1;
const LADDER_MAX_PT: f32 = 96.0;

/// The raster size for text drawn `size` points high on screen.
pub fn ladder(size: f32) -> f32 {
    if !(size.is_finite() && size > 0.0) {
        return GREEK_PT;
    }
    let step = (size.ln() / LADDER_STEP.ln()).round();
    LADDER_STEP.powf(step).clamp(GREEK_PT, LADDER_MAX_PT)
}

/// `galley` scaled by `r` about its top-left corner: its rows, glyphs and mesh.
pub fn scale_galley(galley: &egui::Galley, r: f32) -> egui::Galley {
    let mut g = galley.clone();
    let sp = |p: Pos2| pos2(p.x * r, p.y * r);
    let sr = |q: Rect| Rect::from_min_max(sp(q.min), sp(q.max));
    for placed in &mut g.rows {
        placed.pos = sp(placed.pos);
        let row = std::sync::Arc::make_mut(&mut placed.row);
        row.size *= r;
        for glyph in &mut row.glyphs {
            glyph.pos = sp(glyph.pos);
            glyph.advance_width *= r;
            glyph.line_height *= r;
            glyph.font_ascent *= r;
            glyph.font_height *= r;
            glyph.font_face_ascent *= r;
            glyph.font_face_height *= r;
        }
        for v in &mut row.visuals.mesh.vertices {
            v.pos = sp(v.pos);
        }
        row.visuals.mesh_bounds = sr(row.visuals.mesh_bounds);
    }
    g.rect = sr(g.rect);
    g.mesh_bounds = sr(g.mesh_bounds);
    // What it is set in, as it now stands (what a recorder reads).
    let job = std::sync::Arc::make_mut(&mut g.job);
    for s in &mut job.sections {
        s.format.font_id.size *= r;
        s.format.line_height = s.format.line_height.map(|h| h * r);
    }
    job.wrap.max_width *= r;
    g
}

/// Draw `galley` (laid out at the size it is shown, its top-left corner at `top_left` on
/// screen, turned by `angle`) as filled glyph outlines in the screen's drawing font, each
/// letter where the galley put it. `false`, with nothing drawn, when it can't be: the screen
/// is still on the interface font, or the font lacks one of the characters (the renderer
/// would have used a fallback font for it).
pub fn outline_text(
    painter: &egui::Painter,
    top_left: Pos2,
    galley: &egui::Galley,
    angle: f32,
    color: Color32,
) -> bool {
    let Some((mesh, rings, color)) = outline_shapes(top_left, galley, angle, color) else {
        return false;
    };
    painter.add(egui::Shape::mesh(mesh));
    // A mesh's edges aren't feathered (and the window has no multisampling): stroke each
    // ring a pixel wide, as filled outlines elsewhere are, so letters come out smooth.
    crate::output::smooth_edges(painter, rings, color);
    true
}

/// Rings of points on screen, each with whether it is closed.
pub type Rings = Vec<(Vec<Pos2>, bool)>;

/// The filled mesh of [`outline_text`], its rings (flattened, on screen) and its colour.
pub fn outline_shapes(
    top_left: Pos2,
    galley: &egui::Galley,
    angle: f32,
    color: Color32,
) -> Option<(egui::Mesh, Rings, Color32)> {
    use lyon_tessellation::math::point;
    use lyon_tessellation::path::Path;
    use lyon_tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex};

    let format = &galley.job.sections.first()?.format;
    let face = crate::fonts::face_of_family(&format.font_id.family)?;
    // The galley's font size is its em (epaint scales by size over units per em).
    let em = f64::from(format.font_id.size);
    let cap = em * face.cap_ratio();
    let slant = if format.italics {
        drift_draft::page::ITALIC_SLANT
    } else {
        0.0
    };
    let color = if format.color == Color32::PLACEHOLDER {
        color
    } else {
        format.color
    };
    let rot = egui::emath::Rot2::from_angle(angle);
    let mut builder = Path::builder();
    for placed in &galley.rows {
        for glyph in &placed.row.glyphs {
            if glyph.chr.is_whitespace() {
                continue;
            }
            let text = glyph.chr.to_string();
            if face.glyphs(&text).first().is_none_or(|g| g.0 == 0) {
                return None;
            }
            let baseline = placed.pos.to_vec2() + glyph.pos.to_vec2();
            // Font space is y up: down the screen from the baseline, slanted for italics.
            let to = |p: DVec2| {
                let local = vec2((p.x + slant * p.y) as f32, -p.y as f32) + baseline;
                let s = top_left + rot * local;
                point(s.x, s.y)
            };
            let contours = drift_draft::outline::contours_in(
                &face.data,
                face.index,
                &text,
                cap,
                DVec2::ZERO,
                0.0,
                0.0,
            );
            for contour in contours {
                let mut open = false;
                for shape in contour {
                    match shape {
                        drift_core::Shape::Line { a, b } => {
                            if !open {
                                builder.begin(to(a));
                                open = true;
                            }
                            builder.line_to(to(b));
                        }
                        drift_core::Shape::Bezier { p } => {
                            if !open {
                                builder.begin(to(p[0]));
                                open = true;
                            }
                            builder.cubic_bezier_to(to(p[1]), to(p[2]), to(p[3]));
                        }
                        _ => {}
                    }
                }
                if open {
                    builder.close();
                }
            }
        }
    }
    let path = builder.build();
    let mut buffers: lyon_tessellation::VertexBuffers<Pos2, u32> = Default::default();
    // Glyph outlines wind non-zero; a tenth of a point is finer than the eye can tell.
    let options = FillOptions::non_zero().with_tolerance(0.1);
    let ok = FillTessellator::new()
        .tessellate_path(
            &path,
            &options,
            &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| {
                pos2(v.position().x, v.position().y)
            }),
        )
        .is_ok();
    if !ok {
        return None;
    }
    let mut mesh = egui::Mesh::default();
    for p in &buffers.vertices {
        mesh.colored_vertex(*p, color);
    }
    mesh.indices = buffers.indices;
    let mut rings: Rings = Vec::new();
    use lyon_tessellation::path::iterator::PathIterator as _;
    for event in path.iter().flattened(0.1) {
        use lyon_tessellation::path::Event;
        match event {
            Event::Begin { at } => rings.push((vec![pos2(at.x, at.y)], true)),
            Event::Line { to, .. } => {
                if let Some((ring, _)) = rings.last_mut() {
                    ring.push(pos2(to.x, to.y));
                }
            }
            _ => {}
        }
    }
    Some((mesh, rings, color))
}

/// What text drawn through a [`ZoomPen`] comes to on screen: its galley there, or a faint
/// bar per line (greeked) when it would be smaller than [`GREEK_PT`].
pub enum ShownText {
    Set(std::sync::Arc<egui::Galley>),
    Greeked(Vec<[Pos2; 4]>),
}

/// A [`Pen`] that takes what is drawn on paper onto the canvas (`inner`, the screen's
/// painter) through a [`Zoom`]: lines keep their width on screen; arrowheads, dots, masks and
/// text scale; text under [`GREEK_PT`] is greeked, the rest set on the raster ladder in the
/// screen's font, sized so its capitals stand as high as they print.
pub struct ZoomPen<'a> {
    pub inner: &'a dyn Pen,
    pub zoom: Zoom,
}

impl ZoomPen<'_> {
    fn pts(&self, points: &[Pos2]) -> Vec<Pos2> {
        points.iter().map(|p| self.zoom.p(*p)).collect()
    }

    /// Text laid out on paper in `galley`, its top-left corner at `top_left` (paper), as it
    /// is shown on screen (its top-left corner at `self.zoom.p(top_left)`).
    pub fn shown_text(
        &self,
        top_left: Pos2,
        galley: &std::sync::Arc<egui::Galley>,
        angle: f32,
    ) -> ShownText {
        let at = self.zoom.p(top_left);
        let size = galley
            .job
            .sections
            .first()
            .map_or(12.0, |s| s.format.font_id.size);
        // The screen's font may stand taller or shorter than the drawing's: match capitals.
        let family = galley
            .job
            .sections
            .first()
            .map(|s| &s.format.font_id.family);
        let correction = family.map_or(1.0, crate::fonts::cap_correction);
        let shown = self.zoom.len(size) * correction;
        let rot = egui::emath::Rot2::from_angle(angle);
        // Off screen: nothing to set (zoomed in, most labels are).
        let extent = self.zoom.v(galley.size());
        let corners = [Vec2::ZERO, vec2(extent.x, 0.0), extent, vec2(0.0, extent.y)];
        let bounds = Rect::from_points(&corners.map(|c| at + rot * c));
        if !bounds.intersects(self.inner.painter().clip_rect()) {
            return ShownText::Greeked(Vec::new());
        }
        if shown < GREEK_PT {
            let bars = galley
                .rows
                .iter()
                .map(|placed| {
                    let r = placed.rect();
                    let (h, mid) = (r.height() * 0.3, r.center().y);
                    [
                        pos2(r.left(), mid - h / 2.0),
                        pos2(r.right(), mid - h / 2.0),
                        pos2(r.right(), mid + h / 2.0),
                        pos2(r.left(), mid + h / 2.0),
                    ]
                    .map(|c| at + rot * self.zoom.v(c.to_vec2()))
                })
                .collect();
            return ShownText::Greeked(bars);
        }
        ShownText::Set(self.set_shown(galley, size, shown))
    }

    /// `galley`, set at `size`, set as it is shown at `shown`.
    fn set_shown(
        &self,
        galley: &std::sync::Arc<egui::Galley>,
        size: f32,
        shown: f32,
    ) -> std::sync::Arc<egui::Galley> {
        let raster = ladder(shown);
        let f = raster / size;
        let mut job = (*galley.job).clone();
        for s in &mut job.sections {
            s.format.font_id.size *= f;
            s.format.line_height = s.format.line_height.map(|h| h * f);
        }
        job.wrap.max_width *= f;
        let set = self.inner.painter().layout_job(job);
        // Scaled the rest of the way: to the size it is shown at.
        let r = shown / raster;
        if (r - 1.0).abs() < 1e-5 {
            set
        } else {
            std::sync::Arc::new(scale_galley(&set, r))
        }
    }
}

impl Pen for ZoomPen<'_> {
    fn painter(&self) -> &egui::Painter {
        self.inner.painter()
    }

    fn line(&self, points: &[Pos2], stroke: Stroke) {
        self.inner.line(&self.pts(points), stroke);
    }

    fn weighted_line(&self, points: &[Pos2], stroke: Stroke, weight: LineWeight) {
        // (The space the text leaves it is to scale, and its width isn't: never into the text.)
        let room = self.zoom.len(2.0 * clearance(weight));
        let width = stroke.width.min(room).max(1.0);
        self.inner
            .weighted_line(&self.pts(points), Stroke { width, ..stroke }, weight);
    }

    fn polygon(&self, points: Vec<Pos2>, color: Color32) {
        self.inner.polygon(self.pts(&points), color);
    }

    fn dot(&self, at: Pos2, radius: f32, color: Color32) {
        self.inner
            .dot(self.zoom.p(at), self.zoom.len(radius), color);
    }

    fn mask(&self, points: Vec<Pos2>, color: Color32) {
        self.inner.mask(self.pts(&points), color);
    }

    fn band(&self, outer: Vec<Pos2>, hole: Vec<Pos2>, color: Color32, paper: Color32) {
        self.inner
            .band(self.pts(&outer), self.pts(&hole), color, paper);
    }

    fn text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        color: Color32,
    ) {
        self.zoomed_text(top_left, &galley, angle, color, false);
    }

    fn paper_text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        paper: Color32,
    ) {
        self.zoomed_text(top_left, &galley, angle, paper, true);
    }

    fn highlight(&self, rect: Rect, color: Color32) {
        self.inner.highlight(self.zoom.rect(rect), color);
    }

    fn as_drawn(
        &self,
        galley: std::sync::Arc<egui::Galley>,
    ) -> (std::sync::Arc<egui::Galley>, f32) {
        let Some(font) = galley.job.sections.first().map(|s| &s.format.font_id) else {
            return (galley, 1.0);
        };
        let shown = self.zoom.len(font.size) * crate::fonts::cap_correction(&font.family);
        if self.greeked(font.size) || shown < GREEK_PT {
            return (galley, 1.0);
        }
        let set = self.set_shown(&galley, font.size, shown);
        (set, 1.0 / self.zoom.len(1.0))
    }

    fn greeked(&self, size: f32) -> bool {
        self.zoom.len(size) < GREEK_PT
    }
}

impl ZoomPen<'_> {
    /// Text taken through the zoom (see [`Pen::text`]), in the paper's colour if `paper`.
    fn zoomed_text(
        &self,
        top_left: Pos2,
        galley: &std::sync::Arc<egui::Galley>,
        angle: f32,
        color: Color32,
        paper: bool,
    ) {
        match self.shown_text(top_left, galley, angle) {
            ShownText::Set(set) => {
                // On the baseline it prints on (the screen's raster rounds differently from
                // the page's, and its font may stand a little taller).
                let base = |g: &egui::Galley| {
                    g.rows.first().map_or(Vec2::ZERO, |r| {
                        r.pos.to_vec2()
                            + r.row.glyphs.first().map_or(Vec2::ZERO, |g| g.pos.to_vec2())
                    })
                };
                let rot = egui::emath::Rot2::from_angle(angle);
                let at = self.zoom.p(top_left) + rot * (self.zoom.v(base(galley)) - base(&set));
                // Past the top of the raster ladder a bitmap would only be stretched: set
                // the letters as filled outlines instead, sharp at any size.
                let shown = set
                    .job
                    .sections
                    .first()
                    .map_or(0.0, |s| s.format.font_id.size);
                if shown > LADDER_MAX_PT && self.inner.outlined_text(at, &set, angle, color) {
                    return;
                }
                if paper {
                    self.inner.paper_text(at, set, angle, color);
                } else {
                    self.inner.text(at, set, angle, color);
                }
            }
            ShownText::Greeked(bars) => {
                let faint = color.gamma_multiply(BAR_FADE);
                for bar in bars {
                    self.inner.polygon(bar.to_vec(), faint);
                }
            }
        }
    }
}

/// A dimension's text: the main part, an optional stacked pair (deviations or limits), a
/// trailing part, and a line over and one under the dimension line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimText {
    pub before: String,
    pub stack: Option<(String, String)>,
    pub after: String,
    pub above: String,
    pub below: String,
}

impl DimText {
    /// Whether it says nothing.
    fn is_empty(&self) -> bool {
        let of = [&self.before, &self.after, &self.above, &self.below];
        self.stack.is_none() && of.into_iter().all(String::is_empty)
    }

    /// The text on one line (stacked parts as `upper/lower`).
    #[cfg(test)]
    pub fn plain(&self) -> String {
        match &self.stack {
            Some((u, l)) => format!("{} {u}/{l}{}", self.before, self.after)
                .trim()
                .to_owned(),
            None => format!("{}{}", self.before, self.after),
        }
    }
}

/// Where else a label that went outside its dimension does so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// At the size it prints at too.
    InPrint,
    /// Only here, where it is shown larger than it prints.
    ShownOnly,
}

#[derive(Clone, Debug)]
pub struct DimLayout {
    /// `None` for a dimension that doesn't exist yet (a tool preview), or a property's.
    pub id: Option<ConstraintId>,
    /// The property it draws and typing into it sets (a wall's thickness, an offset's
    /// distance), if it is one.
    pub property: Option<drift_core::PropertyDimId>,
    pub constraint: Constraint,
    pub label: DimText,
    /// The label's centre.
    pub text_pos: Pos2,
    /// The point a drag of the label moves: on the dimension line for a linear dimension
    /// (the text may sit above it), else the label's centre.
    pub handle: Pos2,
    /// The label's bounds on screen (of the rotated text, for aligned labels).
    pub text_rect: Rect,
    /// The label's size before it is rotated.
    pub text_size: Vec2,
    /// Whether a linear dimension's label, put between its extension lines, went outside them
    /// for want of room.
    pub pushed: Option<Pushed>,
    /// Drawn as a faint bar, for want of room (see [`crate::anno_crowding`]).
    pub bar: bool,
    /// The label's rotation (radians, screen y-down): 0 for horizontal text.
    pub angle: f32,
    pub shape: DimShape,
    /// A driven (reference) dimension: drawn grey, its value in parentheses.
    pub driven: bool,
    /// The ends cut off at a view's frame on a sheet (see [`crate::dim_crop`]): a break mark
    /// there, and no arrow or extension line. A radius's are its leader's start and tip.
    pub cut: [bool; 2],
    pub style: DimStyle,
    /// What it draws of a chain of dimensions on one line (see [`crate::dim_merge`]): `None`
    /// for one drawn whole.
    pub chain: Option<Box<crate::dim_merge::ChainPlan>>,
    /// A linear dimension's label dragged off its line (#780): `Some(leader)`, whether a
    /// leader runs from it back to the line's middle. `None`: on its line.
    pub off_line: Option<bool>,
}

impl DimShape {
    /// Taken through `z`.
    pub fn mapped(self, z: &Zoom) -> Self {
        let p = |q: Pos2| z.p(q);
        match self {
            DimShape::Linear {
                p: ps,
                d,
                start,
                ends,
            } => DimShape::Linear {
                p: ps.map(p),
                d: d.map(p),
                start: start.map(|s| z.len(s)),
                ends,
            },
            DimShape::Radius { center, tip, from } => DimShape::Radius {
                center: p(center),
                tip: p(tip),
                from: p(from),
            },
            DimShape::Diameter { ends } => DimShape::Diameter { ends: ends.map(p) },
            DimShape::Angular {
                extensions,
                center,
                radius,
                start,
                sweep,
            } => DimShape::Angular {
                extensions: extensions.map(|e| e.map(|e| e.map(p))),
                center: p(center),
                radius: z.len(radius),
                start,
                sweep,
            },
        }
    }
}

impl DimStyle {
    /// Its sizes taken through `z`.
    pub fn mapped(self, z: &Zoom) -> Self {
        Self {
            text: z.len(self.text),
            arrow_len: z.len(self.arrow_len),
            gap: z.len(self.gap),
            overshoot: z.len(self.overshoot),
            ext_length: z.len(self.ext_length),
            ..self
        }
    }
}

/// How far (points) a dragged label may be from its dimension line and still go on it (#780):
/// a little more than its text is high.
pub fn label_snap_band(text: f32) -> f32 {
    (text * 1.2).max(10.0)
}

impl DimLayout {
    /// Draw its label as a bar. One that went outside its dimension comes back to the middle,
    /// as a bar and as text once pointed at: beside it, it would be taken for its neighbour's.
    pub fn make_bar(&mut self) {
        self.bar = true;
        if self.pushed.is_some()
            && let DimShape::Linear { d, .. } = &self.shape
        {
            let u = dir(d[0], d[1]);
            let mid = d[0] + (d[1] - d[0]) * 0.5;
            let by = u * (mid - self.text_pos).dot(u);
            self.text_pos += by;
            self.handle += by;
            self.text_rect = self.text_rect.translate(by);
        }
    }

    /// The box of a label that sits on its line, which the line stops at either side of. None
    /// for one beside the line, or off it.
    pub(crate) fn on_line_box(&self) -> Option<LabelBox> {
        let beside = matches!(self.shape, DimShape::Linear { .. }) && self.style.text_at.beside();
        if beside || self.off_line.is_some() || self.label.is_empty() {
            return None;
        }
        // (A line's ends are round, and reach half its width past where it stops.)
        let round = printed_mm(self.style.weight) as f32 * PT_PER_MM / 2.0;
        Some(LabelBox {
            center: self.text_pos,
            half: self.text_size / 2.0 + vec2(3.0 + round, 1.0 + round),
            angle: self.angle,
        })
    }

    /// How far (points) a linear dimension's label dragged off its line may be and still go on
    /// it: further where the text itself stands off.
    pub fn snap_band(&self) -> f32 {
        let off = (self.text_rect.center() - self.handle).length();
        let off = if self.off_line.is_some() {
            0.0
        } else {
            off + 4.0
        };
        label_snap_band(self.style.text).max(off)
    }

    fn bar_shape(&self) -> [Pos2; 4] {
        crate::anno_crowding::bar(self.text_pos, self.text_size, self.angle)
    }

    /// Where its label is seen and picked: its text's bounds, or its bar's.
    pub fn label_rect(&self) -> Rect {
        if self.bar {
            Rect::from_points(&self.bar_shape())
        } else {
            self.text_rect
        }
    }

    /// Whether `p` (on screen) is within `reach` of a linear dimension's line, between its
    /// ends: a press there drags the line (#780).
    pub fn line_hit(&self, p: Pos2, reach: f32) -> bool {
        let DimShape::Linear { d, .. } = &self.shape else {
            return false;
        };
        let ab = d[1] - d[0];
        if ab.length_sq() <= 0.0 {
            return false;
        }
        let t = ((p - d[0]).dot(ab) / ab.length_sq()).clamp(0.0, 1.0);
        (d[0] + ab * t - p).length() <= reach
    }

    /// Whether `p` (on screen) is within `reach` of one of its extension lines, overshoot
    /// and all: a click there picks the dimension, as a click near a curve picks it (#533).
    pub fn extension_hit(&self, p: Pos2, reach: f32) -> bool {
        let lines: Vec<[Pos2; 2]> = match &self.shape {
            DimShape::Linear { .. } => (0..2)
                .filter_map(|i| self.shape.extension_line(i))
                .map(|[a, b]| [a, b + dir(a, b) * self.style.overshoot])
                .collect(),
            DimShape::Angular { extensions, .. } => extensions.iter().flatten().copied().collect(),
            _ => Vec::new(),
        };
        lines.iter().any(|&[a, b]| {
            let ab = b - a;
            let t = if ab.length_sq() > 0.0 {
                ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a + ab * t - p).length() <= reach
        })
    }

    /// The layout taken through `z` (from paper onto the canvas, or back).
    pub fn mapped(self, z: &Zoom) -> Self {
        Self {
            text_pos: z.p(self.text_pos),
            handle: z.p(self.handle),
            text_rect: z.rect(self.text_rect),
            text_size: z.v(self.text_size),
            shape: self.shape.mapped(z),
            style: self.style.mapped(z),
            chain: self.chain.map(|c| Box::new(c.mapped(|p| z.p(p)))),
            ..self
        }
    }
}

/// The text a dimension shows, in the document's units. A value the display rounds gets a
/// `~` prefix, so a rounded label is never mistaken for the exact value.
#[cfg(test)]
pub fn dimension_text(c: &Constraint, units: &Units) -> String {
    dimension_text_styled(c, units, &DraftStyle::default())
}

fn dimension_text_styled(c: &Constraint, units: &Units, style: &DraftStyle) -> String {
    let v = c.value().unwrap_or(0.0);
    let (n, exact) = match c {
        c if c.is_angle() => (style.angle(units, v), style.is_exact_angle(units, v)),
        _ => (style.length(units, v), style.is_exact(units, v)),
    };
    let n = if exact { n } else { format!("~{n}") };
    match c {
        Constraint::Radius { .. } => format!("R{n}"),
        Constraint::Diameter { .. } => format!("Ø{n}"),
        _ => n,
    }
}

/// The style a dimension is drawn with: the drawing's, with the dimension's own settings in
/// place (a dimension not made yet has none).
pub fn dimension_style(doc: &Document, id: Option<ConstraintId>) -> DraftStyle {
    id.map_or_else(
        || doc.draft_style(),
        |id| doc.draft_style_for(drift_core::AnnotationRef::Dimension(id)),
    )
}

/// What a dimension that is not one of the drawing's constraints brings of its own: the
/// style it is drawn in and the text round its value (a sheet's dimension, #432, which
/// measures the model without being in it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimOwn {
    pub style: DraftStyle,
    pub note: drift_core::DimNote,
    /// Its label dragged off its line (#780), if it was.
    pub spot: Option<drift_core::LabelSpot>,
}

/// The full label of a dimension: value (measured if driven, and in brackets where the
/// drawing's style says so; marked Σ if
/// linked to an expression), prefix, suffix, tolerance and alternate units.
pub fn dimension_label(doc: &Document, id: Option<ConstraintId>, c: &Constraint) -> DimText {
    dimension_label_own(doc, id, c, None, true)
}

/// [`dimension_label`], for a dimension with a style and note of its own (`own`), if any.
pub(crate) fn dimension_label_own(
    doc: &Document,
    id: Option<ConstraintId>,
    c: &Constraint,
    own: Option<&DimOwn>,
    formula_mark: bool,
) -> DimText {
    let units = doc.units();
    let style = own.map_or_else(|| dimension_style(doc, id), |o| o.style);
    let driven = id.is_some_and(|id| doc.is_driven(id));
    let shown = if driven {
        drift_solver::measure(doc, c)
            .map(|v| c.with_value(v))
            .unwrap_or(*c)
    } else {
        *c
    };
    let value = shown.value().unwrap_or(0.0);
    let angle = c.is_angle();
    // (A tolerance, or a limit.)
    let fmt = |v: f64| {
        if angle {
            style.angle_tolerance(&units, v)
        } else {
            style.tolerance(&units, v)
        }
    };
    let signed = |v: f64| {
        if v == 0.0 {
            "0".to_owned()
        } else if v > 0.0 {
            format!("+{}", fmt(v))
        } else {
            format!("−{}", fmt(-v))
        }
    };
    let main = dimension_text_styled(&shown, &units, &style);
    let note = match own {
        Some(o) => o.note.clone(),
        None => id
            .and_then(|id| doc.dim_note(id))
            .cloned()
            .unwrap_or_default(),
    };
    let prefix = if note.prefix.is_empty() {
        String::new()
    } else {
        format!("{} ", note.prefix)
    };
    let suffix = if note.suffix.is_empty() {
        String::new()
    } else {
        format!(" {}", note.suffix)
    };
    let alt = if angle {
        None
    } else {
        style.alternate(&units, value).map(|a| format!(" {a}"))
    };
    let alt = alt.unwrap_or_default();
    let mark = if formula_mark && !driven && id.is_some_and(|id| doc.expression(id).is_some()) {
        // Linked to an expression (as SolidWorks marks equation-driven dimensions): where
        // the drawing is worked on, not on paper.
        "Σ"
    } else {
        ""
    };
    let mut text = match &note.tolerance {
        // Text instead of the value (`EQ`): no tolerance or alternate units, which are of
        // the value.
        _ if !note.text.is_empty() => DimText {
            before: format!("{mark}{prefix}{}{suffix}", note.text),
            ..Default::default()
        },
        Tolerance::None => DimText {
            before: format!("{mark}{prefix}{main}{suffix}{alt}"),
            ..Default::default()
        },
        Tolerance::Symmetric(t) => DimText {
            before: format!("{mark}{prefix}{main} ±{}{suffix}{alt}", fmt(t.abs())),
            ..Default::default()
        },
        Tolerance::Fit(f) => DimText {
            before: format!("{mark}{prefix}{main} {f}{suffix}{alt}"),
            ..Default::default()
        },
        Tolerance::Deviation { upper, lower } => DimText {
            before: format!("{mark}{prefix}{main}"),
            stack: Some((signed(*upper), signed(-*lower))),
            after: format!("{suffix}{alt}"),
            ..Default::default()
        },
        Tolerance::Limits { upper, lower } => {
            let sign = match c {
                Constraint::Radius { .. } => "R",
                Constraint::Diameter { .. } => "Ø",
                _ => "",
            };
            DimText {
                before: format!("{mark}{prefix}{sign}"),
                stack: Some((fmt(value + upper), fmt(value - lower))),
                after: format!("{suffix}{alt}"),
                ..Default::default()
            }
        }
    };
    if driven && style.brackets {
        text.before = format!("({}", text.before);
        text.after = format!("{})", text.after);
    }
    (text.above, text.below) = (note.above, note.below);
    text
}

fn dir(a: Pos2, b: Pos2) -> Vec2 {
    let d = b - a;
    if d.length() > 1e-6 {
        d.normalized()
    } else {
        vec2(1.0, 0.0)
    }
}

/// Galleys of a dimension label, laid out in its own (unrotated) frame: the value's row, the
/// `above` line over it and the `below` line under it, `gaps` apart.
struct LabelGalleys {
    above: Option<std::sync::Arc<egui::Galley>>,
    before: std::sync::Arc<egui::Galley>,
    stack: Option<[std::sync::Arc<egui::Galley>; 2]>,
    after: std::sync::Arc<egui::Galley>,
    below: Option<std::sync::Arc<egui::Galley>>,
    /// The value's row: its width and height.
    row: Vec2,
    /// Where the row starts, under the `above` line.
    row_top: f32,
    gaps: [f32; 2],
    size: Vec2,
}

/// The gaps between a label's `above` line, its row and its `below` line: room for the
/// dimension line to run between the row and the one across the line from it, else a little
/// space.
fn label_gaps(linear: bool, style: &DimStyle) -> [f32; 2] {
    let across = 2.0 * clearance(style.weight);
    match style.text_at {
        DimTextAt::Above if linear => [1.0, across],
        DimTextAt::Below if linear => [across, 1.0],
        _ => [1.0; 2],
    }
}

/// A box round text: its middle, half its size, and how it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelBox {
    pub center: Pos2,
    pub half: Vec2,
    pub angle: f32,
}

impl LabelBox {
    /// Its corners, in order round it.
    fn corners(&self) -> Vec<Pos2> {
        let rot = egui::emath::Rot2::from_angle(self.angle);
        let h = self.half;
        [
            vec2(-h.x, -h.y),
            vec2(h.x, -h.y),
            vec2(h.x, h.y),
            vec2(-h.x, h.y),
        ]
        .map(|c| self.center + rot * c)
        .to_vec()
    }

    /// Where along `a`–`b` (0 to 1) it is, if it is on it.
    pub fn over(&self, a: Pos2, b: Pos2) -> Option<(f32, f32)> {
        let back = egui::emath::Rot2::from_angle(-self.angle);
        let (p, v) = (back * (a - self.center), back * (b - a));
        let (mut from, mut to) = (0.0f32, 1.0f32);
        for (p, v, h) in [(p.x, v.x, self.half.x), (p.y, v.y, self.half.y)] {
            if v.abs() < 1e-6 {
                if p.abs() >= h {
                    return None;
                }
                continue;
            }
            let (s, t) = ((-h - p) / v, (h - p) / v);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        (to > from).then_some((from, to))
    }
}

/// The parts of the line through `points` that `of` isn't over, each still one line.
fn outside_box(points: Vec<Pos2>, of: Option<LabelBox>) -> Vec<Vec<Pos2>> {
    let Some(of) = of else { return vec![points] };
    let mut out: Vec<Vec<Pos2>> = Vec::new();
    let mut run: Vec<Pos2> = points.first().copied().into_iter().collect();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if let Some((from, to)) = of.over(a, b) {
            if from > 0.0 {
                run.push(a + (b - a) * from);
            }
            out.push(std::mem::take(&mut run));
            if to < 1.0 {
                run.push(a + (b - a) * to);
            }
        }
        if !run.is_empty() {
            run.push(b);
        }
    }
    out.push(run);
    let long = |p: &Vec<Pos2>| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() > 0.01;
    out.retain(long);
    out
}

fn label_galleys(
    painter: &egui::Painter,
    text: &DimText,
    font: f32,
    color: Color32,
    gaps: [f32; 2],
) -> LabelGalleys {
    let main = crate::fonts::drafting_font(font, false);
    let small = crate::fonts::drafting_font(font * 0.72, false);
    let before = painter.layout_no_wrap(text.before.clone(), main.clone(), color);
    let after = painter.layout_no_wrap(text.after.clone(), main, color);
    let stack = text.stack.as_ref().map(|(u, l)| {
        [
            painter.layout_no_wrap(u.clone(), small.clone(), color),
            painter.layout_no_wrap(l.clone(), small.clone(), color),
        ]
    });
    let stack_w = stack
        .as_ref()
        .map_or(0.0, |[u, l]| u.size().x.max(l.size().x) + 3.0);
    let height = before
        .size()
        .y
        .max(stack.as_ref().map_or(0.0, |[u, l]| u.size().y + l.size().y));
    let row = vec2(before.size().x + stack_w + after.size().x, height);
    let line = |t: &String| {
        let set = || painter.layout_no_wrap(t.clone(), small.clone(), color);
        (!t.is_empty()).then(set)
    };
    let (above, below) = (line(&text.above), line(&text.below));
    let row_top = above.as_ref().map_or(0.0, |a| a.size().y + gaps[0]);
    let wide = |g: &Option<std::sync::Arc<egui::Galley>>| g.as_ref().map_or(0.0, |g| g.size().x);
    let size = vec2(
        row.x.max(wide(&above)).max(wide(&below)),
        row_top + row.y + below.as_ref().map_or(0.0, |b| gaps[1] + b.size().y),
    );
    LabelGalleys {
        above,
        before,
        stack,
        after,
        below,
        row,
        row_top,
        gaps,
        size,
    }
}

impl LabelGalleys {
    /// The boxes the text hides what is behind it in, centred at `center`. `line`: which side
    /// of the row a line runs along, over it (false) or under (true): a box ends short of it,
    /// so there are two where there is text across it.
    fn boxes(&self, center: Pos2, angle: f32, line: Option<bool>) -> Vec<LabelBox> {
        let pad = vec2(3.0, 1.0);
        let foot = self.row_top + self.row.y;
        let spans = match line {
            Some(true) if self.below.is_some() => {
                vec![(-pad.y, foot), (foot + self.gaps[1], self.size.y + pad.y)]
            }
            Some(true) => vec![(-pad.y, foot)],
            Some(false) if self.above.is_some() => {
                let head = self.row_top - self.gaps[0];
                vec![(-pad.y, head), (self.row_top, self.size.y + pad.y)]
            }
            Some(false) => vec![(0.0, self.size.y + pad.y)],
            None => vec![(-pad.y, self.size.y + pad.y)],
        };
        let rot = egui::emath::Rot2::from_angle(angle);
        let boxed = |(top, bottom): (f32, f32)| LabelBox {
            center: center + rot * vec2(0.0, (top + bottom - self.size.y) / 2.0),
            half: vec2(self.size.x / 2.0 + pad.x, (bottom - top) / 2.0),
            angle,
        };
        spans.into_iter().map(boxed).collect()
    }
}

/// The screen bounds of a `size` box centred at `center`, rotated by `angle`.
fn rotated_bounds(center: Pos2, size: Vec2, angle: f32) -> Rect {
    let rot = egui::emath::Rot2::from_angle(angle);
    let h = size / 2.0;
    let corners = [
        vec2(-h.x, -h.y),
        vec2(h.x, -h.y),
        vec2(h.x, h.y),
        vec2(-h.x, h.y),
    ];
    let mut r = Rect::NOTHING;
    for c in corners {
        r.extend_with(center + rot * c);
    }
    r
}

/// Where dimension and annotation graphics go: the screen (an egui painter), or a
/// [`Recorder`] that keeps them for output (PDF, SVG, DXF).
pub trait Pen {
    /// For laying out text.
    fn painter(&self) -> &egui::Painter;
    fn line(&self, points: &[Pos2], stroke: Stroke);
    /// A line that prints at a weight of its own; `stroke` is it on the canvas.
    fn weighted_line(&self, points: &[Pos2], stroke: Stroke, _weight: LineWeight) {
        self.line(points, stroke);
    }
    /// A filled convex polygon (arrowheads).
    fn polygon(&self, points: Vec<Pos2>, color: Color32);
    fn dot(&self, at: Pos2, radius: f32, color: Color32);
    /// A paper-coloured patch behind text.
    fn mask(&self, points: Vec<Pos2>, color: Color32);
    /// The convex shape `outer` filled less the convex `hole` inside it, paper (`paper`)
    /// showing in the hole: the outer shape filled with the hole masked over it, here; a
    /// recorder keeps the hole as a hole.
    fn band(&self, outer: Vec<Pos2>, hole: Vec<Pos2>, color: Color32, paper: Color32) {
        self.polygon(outer, color);
        self.mask(hole, paper);
    }
    /// Text laid out in `galley`, its top-left corner at `top_left`, rotated by `angle`.
    fn text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        color: Color32,
    );
    /// Text in the paper's colour (`paper`), cut out of a solid shape drawn under it: as
    /// [`Pen::text`] on screen; a recorder marks it so the page writes it in its paper's
    /// colour.
    fn paper_text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        paper: Color32,
    ) {
        self.text(top_left, galley, angle, paper);
    }
    /// A picked or hovered outline (screen only).
    fn highlight(&self, rect: Rect, color: Color32);
    /// Text on one line laid out in `galley`, as it is drawn here, and how many times bigger that
    /// is to be to be as it was laid out.
    fn as_drawn(
        &self,
        galley: std::sync::Arc<egui::Galley>,
    ) -> (std::sync::Arc<egui::Galley>, f32) {
        (galley, 1.0)
    }
    /// Whether text at `size` is too small here to be shown as letters.
    fn greeked(&self, _size: f32) -> bool {
        false
    }
    /// A note drawn a piece at a time, its middle at `center`, turned by `angle` about it.
    fn note_pieces(
        &self,
        center: Pos2,
        angle: f32,
        note: &crate::notes::NotePieces,
        color: Color32,
    ) {
        let rot = egui::emath::Rot2::from_angle(angle);
        let drawn =
            |p: &crate::notes::NotePiece| self.as_drawn(p.galley(self.painter(), note, color).0);
        for (piece, (start, line)) in note.pieces.iter().zip(note.placed(&drawn)) {
            if !piece.text.trim().is_empty() {
                let (galley, base) = piece.galley(self.painter(), note, color);
                let at = vec2(start, piece.at.y) - base;
                self.text(center + rot * at, galley, angle, color);
            }
            if let Some(line) = line.filter(|_| !self.greeked(note.size)) {
                let under = piece.at.y + crate::notes::UNDERLINE * note.size;
                let ends = line.map(|x| center + rot * vec2(x, under));
                self.line(&ends, Stroke::new(1.0, color));
            }
        }
    }
    /// Large text as filled glyph outlines (see [`outline_text`]). `false` where this pen
    /// doesn't draw it so, or can't: the text then comes to [`Pen::text`].
    fn outlined_text(
        &self,
        _top_left: Pos2,
        _galley: &egui::Galley,
        _angle: f32,
        _color: Color32,
    ) -> bool {
        false
    }
}

impl Pen for egui::Painter {
    fn painter(&self) -> &egui::Painter {
        self
    }

    fn line(&self, points: &[Pos2], stroke: Stroke) {
        if let [a, b] = points {
            self.line_segment([*a, *b], stroke);
        } else {
            self.add(egui::Shape::line(points.to_vec(), stroke));
        }
    }

    fn polygon(&self, points: Vec<Pos2>, color: Color32) {
        self.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }

    fn dot(&self, at: Pos2, radius: f32, color: Color32) {
        self.circle_filled(at, radius, color);
    }

    fn mask(&self, points: Vec<Pos2>, color: Color32) {
        self.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }

    fn text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        color: Color32,
    ) {
        self.add(egui::epaint::TextShape::new(top_left, galley, color).with_angle(angle));
    }

    fn highlight(&self, rect: Rect, color: Color32) {
        self.rect_stroke(rect, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
    }

    fn outlined_text(
        &self,
        top_left: Pos2,
        galley: &egui::Galley,
        angle: f32,
        color: Color32,
    ) -> bool {
        outline_text(self, top_left, galley, angle, color)
    }
}

/// How a [`LinesPen`] draws lines.
#[derive(Clone, Copy, Debug)]
pub enum Lines {
    /// Each at this weight.
    At(LineWeight),
    /// Those with a weight of their own as thin as any (Thin lines).
    Thin,
    /// Those as wide as on a page shown at so many points to the mm.
    Page(f32),
}

/// A [`Pen`] that draws lines its own way with `inner`, and all else as it does.
pub struct LinesPen<'a> {
    pub inner: &'a dyn Pen,
    pub lines: Lines,
}

impl Pen for LinesPen<'_> {
    fn painter(&self) -> &egui::Painter {
        self.inner.painter()
    }

    fn line(&self, points: &[Pos2], stroke: Stroke) {
        match self.lines {
            Lines::At(weight) => {
                let width = stroke.width.max(stroke_width(weight));
                self.inner
                    .weighted_line(points, Stroke { width, ..stroke }, weight);
            }
            Lines::Thin | Lines::Page(_) => self.inner.line(points, stroke),
        }
    }

    fn weighted_line(&self, points: &[Pos2], stroke: Stroke, weight: LineWeight) {
        let width = match self.lines {
            Lines::At(_) => return self.inner.weighted_line(points, stroke, weight),
            Lines::Thin => 1.0,
            Lines::Page(per_mm) => (printed_mm(weight) as f32 * per_mm).max(1.0),
        };
        self.inner.line(points, Stroke { width, ..stroke });
    }

    fn polygon(&self, points: Vec<Pos2>, color: Color32) {
        self.inner.polygon(points, color);
    }

    fn dot(&self, at: Pos2, radius: f32, color: Color32) {
        self.inner.dot(at, radius, color);
    }

    fn mask(&self, points: Vec<Pos2>, color: Color32) {
        self.inner.mask(points, color);
    }

    fn band(&self, outer: Vec<Pos2>, hole: Vec<Pos2>, color: Color32, paper: Color32) {
        self.inner.band(outer, hole, color, paper);
    }

    fn text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        color: Color32,
    ) {
        self.inner.text(top_left, galley, angle, color);
    }

    fn paper_text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        paper: Color32,
    ) {
        self.inner.paper_text(top_left, galley, angle, paper);
    }

    fn highlight(&self, rect: Rect, color: Color32) {
        self.inner.highlight(rect, color);
    }

    fn note_pieces(
        &self,
        center: Pos2,
        angle: f32,
        note: &crate::notes::NotePieces,
        color: Color32,
    ) {
        self.inner.note_pieces(center, angle, note, color);
    }

    fn outlined_text(
        &self,
        top_left: Pos2,
        galley: &egui::Galley,
        angle: f32,
        color: Color32,
    ) -> bool {
        self.inner.outlined_text(top_left, galley, angle, color)
    }
}

/// A piece of a line of a note ([`crate::notes::NotePiece`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub font: Option<drift_core::TextFont>,
    pub joined: bool,
    pub starts: bool,
    pub underline: Option<[bool; 2]>,
}

/// Graphics recorded by a [`Recorder`], in its screen space.
#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    Line(Vec<Pos2>, f32),
    /// A line that prints at a weight of its own.
    Weighted(Vec<Pos2>, LineWeight),
    Polygon(Vec<Pos2>),
    Mask(Vec<Pos2>),
    /// A filled shape with a hole in it (paper in the hole), see [`Pen::band`].
    Band {
        outer: Vec<Pos2>,
        hole: Vec<Pos2>,
    },
    Dot(Pos2, f32),
    /// One line of text: the left end of its baseline, rotation and font size (multi-line
    /// notes give one per line).
    Text {
        baseline: Pos2,
        angle: f32,
        size: f32,
        text: String,
        bold: bool,
        italic: bool,
        /// In the paper's colour, cut out of a solid shape under it.
        paper: bool,
        /// What it is of a note drawn a piece at a time. (None: a line of its own, in the
        /// drawing's font.)
        piece: Option<Piece>,
    },
}

/// A [`Pen`] that keeps what is drawn instead of showing it.
pub struct Recorder<'a> {
    painter: &'a egui::Painter,
    pub items: std::cell::RefCell<Vec<Recorded>>,
}

impl<'a> Recorder<'a> {
    pub fn new(painter: &'a egui::Painter) -> Self {
        Self {
            painter,
            items: Default::default(),
        }
    }

    /// What has been drawn since it was last asked.
    pub fn take(&self) -> Vec<Recorded> {
        self.items.take()
    }
}

impl Pen for Recorder<'_> {
    fn painter(&self) -> &egui::Painter {
        self.painter
    }

    fn line(&self, points: &[Pos2], stroke: Stroke) {
        self.items
            .borrow_mut()
            .push(Recorded::Line(points.to_vec(), stroke.width));
    }

    fn weighted_line(&self, points: &[Pos2], _stroke: Stroke, weight: LineWeight) {
        self.items
            .borrow_mut()
            .push(Recorded::Weighted(points.to_vec(), weight));
    }

    fn polygon(&self, points: Vec<Pos2>, _color: Color32) {
        self.items.borrow_mut().push(Recorded::Polygon(points));
    }

    fn dot(&self, at: Pos2, radius: f32, _color: Color32) {
        self.items.borrow_mut().push(Recorded::Dot(at, radius));
    }

    fn mask(&self, points: Vec<Pos2>, _color: Color32) {
        self.items.borrow_mut().push(Recorded::Mask(points));
    }

    fn band(&self, outer: Vec<Pos2>, hole: Vec<Pos2>, _color: Color32, _paper: Color32) {
        self.items.borrow_mut().push(Recorded::Band { outer, hole });
    }

    fn text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        _color: Color32,
    ) {
        self.record_text(top_left, &galley, angle, false);
    }

    fn paper_text(
        &self,
        top_left: Pos2,
        galley: std::sync::Arc<egui::Galley>,
        angle: f32,
        _paper: Color32,
    ) {
        self.record_text(top_left, &galley, angle, true);
    }

    fn highlight(&self, _rect: Rect, _color: Color32) {}

    fn note_pieces(
        &self,
        center: Pos2,
        angle: f32,
        note: &crate::notes::NotePieces,
        _color: Color32,
    ) {
        let rot = egui::emath::Rot2::from_angle(angle);
        let mut items = self.items.borrow_mut();
        items.extend(note.pieces.iter().map(|p| Recorded::Text {
            baseline: center + rot * p.at,
            angle,
            size: note.size,
            text: p.text.clone(),
            bold: p.bold,
            italic: p.italic,
            paper: false,
            piece: Some(Piece {
                font: note.font.clone(),
                joined: p.joined,
                starts: p.starts,
                underline: p.underline,
            }),
        }));
    }
}

impl Recorder<'_> {
    /// Keep text, one [`Recorded::Text`] per line.
    fn record_text(&self, top_left: Pos2, galley: &egui::Galley, angle: f32, paper: bool) {
        let format = galley.job.sections.first().map(|s| &s.format);
        let size = format.map_or(12.0, |f| f.font_id.size);
        let bold = format.is_some_and(|f| crate::fonts::is_bold(&f.font_id.family));
        let italic = format.is_some_and(|f| f.italics);
        let rot = egui::emath::Rot2::from_angle(angle);
        let mut items = self.items.borrow_mut();
        for placed in &galley.rows {
            let Some(first) = placed.row.glyphs.first() else {
                continue;
            };
            let text: String = placed.row.glyphs.iter().map(|g| g.chr).collect();
            let local = placed.pos.to_vec2() + vec2(first.pos.x, first.pos.y);
            items.push(Recorded::Text {
                baseline: top_left + rot * local,
                angle,
                size,
                text,
                bold,
                italic,
                paper,
                piece: None,
            });
        }
    }
}

/// Draw a label laid out by [`label_galleys`], centred at `center` and rotated by `angle`.
fn paint_label(pen: &dyn Pen, center: Pos2, angle: f32, g: &LabelGalleys, color: Color32) {
    let rot = egui::emath::Rot2::from_angle(angle);
    let origin = -g.size / 2.0;
    let place = |galley: &std::sync::Arc<egui::Galley>, local: Vec2| {
        let pos = center + rot * (origin + local);
        pen.text(pos, galley.clone(), angle, color);
    };
    // The row, centred across the label; the lines over and under it, too.
    let mid = g.row_top + g.row.y / 2.0;
    let left = (g.size.x - g.row.x) / 2.0;
    place(&g.before, vec2(left, mid - g.before.size().y / 2.0));
    let mut x = left + g.before.size().x;
    if let Some([u, l]) = &g.stack {
        let top = mid - (u.size().y + l.size().y) / 2.0;
        place(u, vec2(x + 2.0, top));
        place(l, vec2(x + 2.0, top + u.size().y));
        x += u.size().x.max(l.size().x) + 3.0;
    }
    place(&g.after, vec2(x, mid - g.after.size().y / 2.0));
    if let Some(a) = &g.above {
        place(a, vec2((g.size.x - a.size().x) / 2.0, 0.0));
    }
    if let Some(b) = &g.below {
        let top = g.row_top + g.row.y + g.gaps[1];
        place(b, vec2((g.size.x - b.size().x) / 2.0, top));
    }
}

/// Readable text direction along `u`: never upside down (vertical reads bottom to top).
pub(crate) fn reading_angle(u: Vec2) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut a = u.y.atan2(u.x);
    if a > FRAC_PI_2 - 1e-4 {
        a -= PI;
    } else if a < -FRAC_PI_2 - 1e-4 {
        a += PI;
    }
    a
}

/// Where a linear dimension's number goes along its line (`along` from the first end of a
/// line `len` long; `half` is half the text's extent along it). Between the extension lines
/// it is drawn to the middle; where it doesn't fit there, it goes just outside, on the side
/// it was nearer. A number placed outside stays where it was put.
fn settle_label(along: f32, len: f32, half: f32, style: &DimStyle) -> f32 {
    if !(0.0..=len).contains(&along) {
        return along;
    }
    let headless = style.headless();
    let arrows_fit = style.roomy(len);
    // Text beside the line only has to clear the extension lines; text in the line also has
    // to leave the arrows visible.
    let room = if style.text_at.beside() || headless {
        2.0 * half + 4.0
    } else {
        2.0 * half + 2.0 * style.arrow_len + 6.0
    };
    let mid = len / 2.0;
    if room <= len && arrows_fit {
        if (along - mid).abs() <= (len * 0.15).max(8.0) {
            mid
        } else {
            along
        }
    } else {
        // Clear of the arrow, which points inward from outside when the line is short.
        let lead = half + 4.0 + if arrows_fit { 0.0 } else { style.arrow_len };
        if along < mid - 0.5 { -lead } else { len + lead }
    }
}

/// Where a dimension line goes across its extension lines: at `at`, but at least
/// [`RELIEF_PT`] beyond the span `lo..=hi` its ends lie in, on the side it is on (the far
/// side of `hi` when it is on neither).
fn relieved(at: f32, lo: f32, hi: f32) -> f32 {
    if at < lo || (at <= hi && at - lo < hi - at) {
        at.min(lo - RELIEF_PT)
    } else {
        at.max(hi + RELIEF_PT)
    }
}

/// Lay out a dimension on `space`'s map (not taken to the screen: see
/// [`AnnoSpace::layout_dimension`]). `placement` is the label offset from the anchor (world
/// units). A driven dimension shows the geometry's current measurement in parentheses.
pub fn layout_dimension(
    painter: &egui::Painter,
    doc: &Document,
    id: Option<ConstraintId>,
    c: &Constraint,
    placement: Option<DVec2>,
    space: &AnnoSpace,
) -> Option<DimLayout> {
    layout_dimension_own(painter, doc, id, c, placement, space, None)
}

/// [`layout_dimension`], for a dimension with a style and note of its own (`own`), if any:
/// one that is not among the drawing's constraints (`id` is `None` for it).
pub fn layout_dimension_own(
    painter: &egui::Painter,
    doc: &Document,
    id: Option<ConstraintId>,
    c: &Constraint,
    placement: Option<DVec2>,
    space: &AnnoSpace,
    own: Option<&DimOwn>,
) -> Option<DimLayout> {
    let map = &space.map;
    let style = space.style(&own.map_or_else(|| dimension_style(doc, id), |o| o.style));
    let anchor = dimension_anchor(doc, c)?;
    let offset = placement.unwrap_or_else(|| space.default_offset(doc, c));
    let label = map.to_screen(anchor + offset);
    let s = |p: DVec2| map.to_screen(p);
    // Points, or lines standing for their midpoints.
    let p = |id| doc.ref_point(id);

    let linear = |p1: Pos2, p2: Pos2| linear_shape(p1, p2, label, &style);
    let measured = measured_ends(doc, c, anchor + offset);
    // One whose line runs across the screen, or up it, whatever its points do.
    let level = |p1: Pos2, p2: Pos2, across: bool| {
        let (d, text) = if across {
            let y = relieved(label.y, p1.y.min(p2.y), p1.y.max(p2.y));
            ([pos2(p1.x, y), pos2(p2.x, y)], pos2(label.x, y))
        } else {
            let x = relieved(label.x, p1.x.min(p2.x), p1.x.max(p2.x));
            ([pos2(x, p1.y), pos2(x, p2.y)], pos2(x, label.y))
        };
        let shape = DimShape::Linear {
            p: [p1, p2],
            d,
            start: [style.gap; 2],
            ends: [None; 2],
        };
        (shape, text)
    };

    let (shape, text_pos) = match *c {
        Constraint::Distance { a, b, .. } => linear(s(p(a)?), s(p(b)?)),
        Constraint::PointLineDistance { point, line, .. } => {
            let q = p(point)?;
            linear(s(q), s(foot(doc, q, line)?))
        }
        Constraint::HorizontalDistance { a, b, .. } => {
            level(s(p(a)?), s(p(b)?), !map.camera.turn.is_sideways())
        }
        Constraint::VerticalDistance { a, b, .. } => {
            level(s(p(a)?), s(p(b)?), map.camera.turn.is_sideways())
        }
        Constraint::Radius { curve, .. } | Constraint::Diameter { curve, .. } => {
            let center = s(center_of(doc, curve)?);
            let r = (drift_solver::radius_of(doc, curve)? * map.camera.scale) as f32;
            let v = dir(center, label);
            if matches!(c, Constraint::Radius { .. }) {
                let sweep = match doc.shape(curve) {
                    Some(drift_core::Shape::Arc { start, sweep, .. }) => {
                        Some((start + map.camera.turn.radians(), sweep))
                    }
                    _ => None,
                };
                let (tip, from, text) = radius_leader(center, label, r, sweep);
                (DimShape::Radius { center, tip, from }, text)
            } else {
                let ends = [center - v * r, center + v * r];
                (DimShape::Diameter { ends }, label)
            }
        }
        // Radially between the two circles, toward the label; no extension lines.
        Constraint::RadialGap { a, b, .. } => {
            let [w1, w2] = radial_gap_ends(doc, a, b, anchor + offset)?;
            let d = [s(w1), s(w2)];
            let shape = DimShape::Linear {
                p: d,
                d,
                start: [0.0; 2],
                ends: [None; 2],
            };
            (shape, label)
        }
        Constraint::Angle { a, b, degrees } => {
            let center = s(anchor);
            // Of the two angles that measure this, the one the label sits in.
            let sectors = angle_sectors(doc, a, b, degrees)?;
            let toward = map.unway(label - center);
            let sector = if sectors[1].bisector().dot(toward) > sectors[0].bisector().dot(toward) {
                sectors[1]
            } else {
                sectors[0]
            };
            // Screen angles are y-down, so world counter-clockwise is negative.
            let from = map.camera.turn.apply(sector.from);
            let start = (-from.y).atan2(from.x) as f32;
            let sweep = -(sector.sweep as f32);
            let radius = (label - center).length().max(12.0);
            // Where an end of the arc is off its line, an extension line reaches it.
            let reach = |end: usize, line: EntityId, dir: DVec2| -> Option<[Pos2; 2]> {
                if !style.extensions.shows(end) {
                    return None;
                }
                let (pa, pb) = line_points(doc, line)?;
                let (sa, sb) = (s(pa), s(pb));
                let tip = center + map.way(dir) * radius;
                let along = sb - sa;
                let t = if along.length_sq() > 0.0 {
                    (tip - sa).dot(along) / along.length_sq()
                } else {
                    0.0
                };
                if (-0.001..=1.001).contains(&t) {
                    return None;
                }
                let near = if t < 0.0 { sa } else { sb };
                let out = (tip - near).normalized();
                let start = match style.ext_length {
                    fixed if fixed > 0.0 => ((tip - near).length() - fixed).max(2.0),
                    _ => 2.0,
                };
                Some([near + out * start, tip + out * 5.0])
            };
            (
                DimShape::Angular {
                    extensions: [reach(0, a, sector.from), reach(1, b, sector.to())],
                    center,
                    radius,
                    start,
                    sweep,
                },
                label,
            )
        }
        Constraint::PointAngle { at, a, b, .. } => {
            let center = s(anchor);
            let sector = point_sector(doc, [at, a, b])?;
            let from = map.camera.turn.apply(sector.from);
            let radius = (label - center).length().max(12.0);
            // From each side point to the arc, whichever is further out, unless a line of the
            // drawing's runs there.
            let reach = |end: usize, side: EntityId, dir: DVec2| -> Option<[Pos2; 2]> {
                if !style.extensions.shows(end) {
                    return None;
                }
                let side = doc.point(side).ok()?;
                let near = s(side);
                let tip = center + map.way(dir) * radius;
                let inward = (near - center).length() > radius;
                let along = if inward { -dir } else { dir };
                let run = (geometry_run(doc, side, along) * map.camera.scale) as f32;
                let far = (tip - near).length();
                if run >= far - 1.0 {
                    return None;
                }
                let out = map.way(along);
                let start = match style.ext_length {
                    fixed if fixed > 0.0 => (far - fixed).max(run + 2.0),
                    _ => run + 2.0,
                };
                Some([near + out * start, tip + out * 5.0])
            };
            (
                DimShape::Angular {
                    extensions: [reach(0, a, sector.from), reach(1, b, sector.to())],
                    center,
                    radius,
                    start: (-from.y).atan2(from.x) as f32,
                    sweep: -(sector.sweep as f32),
                },
                label,
            )
        }
        _ => return None,
    };
    Some(finish_layout(
        painter,
        doc,
        id,
        c,
        shape,
        text_pos,
        measured,
        map,
        style,
        own,
        space.world_per_paper,
        space.formula_marks,
    ))
}

/// The points a linear dimension measures between, in the sketch, and a direction square to its
/// dimension line (`toward`: where its label is, which way a gap between circles is measured).
pub(crate) fn measured_ends(
    doc: &Document,
    c: &Constraint,
    toward: DVec2,
) -> Option<([DVec2; 2], DVec2)> {
    // Points, or lines standing for their midpoints.
    let p = |id| doc.ref_point(id);
    match *c {
        Constraint::Distance { a, b, .. } => p(a).zip(p(b)).map(|(a, b)| ([a, b], (b - a).perp())),
        Constraint::PointLineDistance { point, line, .. } => {
            p(point).and_then(|q| foot(doc, q, line).map(|f| ([q, f], (f - q).perp())))
        }
        Constraint::HorizontalDistance { a, b, .. } => {
            p(a).zip(p(b)).map(|(a, b)| ([a, b], DVec2::Y))
        }
        Constraint::VerticalDistance { a, b, .. } => {
            p(a).zip(p(b)).map(|(a, b)| ([a, b], DVec2::X))
        }
        Constraint::RadialGap { a, b, .. } => {
            radial_gap_ends(doc, a, b, toward).map(|[w1, w2]| ([w1, w2], (w2 - w1).perp()))
        }
        _ => None,
    }
}

/// Where a gap between concentric circles `a` and `b` meets each, on the ray from their
/// centre toward `toward` (to the right where that is the centre): smaller circle first.
fn radial_gap_ends(doc: &Document, a: EntityId, b: EntityId, toward: DVec2) -> Option<[DVec2; 2]> {
    let center = center_of(doc, a)?;
    let v = (toward - center).try_normalize().unwrap_or(DVec2::X);
    let (ra, rb) = (
        drift_solver::radius_of(doc, a)?,
        drift_solver::radius_of(doc, b)?,
    );
    Some([center + v * ra.min(rb), center + v * ra.max(rb)])
}

/// A linear dimension's shape between two screen points, its line through `label`'s
/// distance from them, and where its text starts out.
fn linear_shape(p1: Pos2, p2: Pos2, label: Pos2, style: &DimStyle) -> (DimShape, Pos2) {
    let u = dir(p1, p2);
    let n = u.rot90();
    let d = relieved((label - p1).dot(n), 0.0, 0.0);
    let d1 = p1 + n * d;
    let d2 = p2 + n * d;
    let along = (label - d1).dot(u);
    (
        DimShape::Linear {
            p: [p1, p2],
            d: [d1, d2],
            start: [style.gap; 2],
            ends: [None; 2],
        },
        d1 + u * along,
    )
}

/// An offset's distance (#247) drawn as a linear dimension between two world points, its
/// label starting at `gap.label`. It has no constraint of its own: the layout's is a stand-in
/// holding the value.
pub fn layout_gap(
    painter: &egui::Painter,
    doc: &Document,
    gap: &drift_edit::offsets::Gap,
    space: &AnnoSpace,
) -> Option<DimLayout> {
    let map = &space.map;
    let style = space.style(&dimension_style(doc, None));
    let c = Constraint::Distance {
        a: EntityId(0),
        b: EntityId(0),
        value: gap.value,
    };
    let label = map.to_screen(gap.label);
    let (shape, text_pos) = linear_shape(
        map.to_screen(gap.from),
        map.to_screen(gap.to),
        label,
        &style,
    );
    let measured = Some(([gap.from, gap.to], (gap.to - gap.from).perp()));
    Some(finish_layout(
        painter,
        doc,
        None,
        &c,
        shape,
        text_pos,
        measured,
        map,
        style,
        None,
        space.world_per_paper,
        space.formula_marks,
    ))
}

/// The angle of a circular array (#874) drawn as an angular dimension about its center. Like
/// [`layout_gap`]'s, the layout's constraint is a stand-in holding the value.
pub fn layout_sweep(
    painter: &egui::Painter,
    doc: &Document,
    sweep: &drift_edit::array_dims::Sweep,
    space: &AnnoSpace,
) -> Option<DimLayout> {
    let map = &space.map;
    let style = space.style(&dimension_style(doc, None));
    let c = Constraint::Angle {
        a: EntityId(0),
        b: EntityId(0),
        degrees: sweep.value,
    };
    let center = map.to_screen(sweep.center);
    let label = map.to_screen(sweep.label);
    let radius = (label - center).length().max(12.0);
    let way = |degrees: f64| map.way(DVec2::from_angle(degrees.to_radians()));
    // Screen angles are y-down, so world counter-clockwise is negative.
    let from = way(sweep.from);
    let reach = |end: usize| -> Option<[Pos2; 2]> {
        let near = sweep.start.filter(|_| style.extensions.shows(end))?;
        let out = way(sweep.from + if end == 0 { 0.0 } else { sweep.sweep });
        let near = (map.to_screen(sweep.center + DVec2::X * near) - center).length();
        let (gap, past): (f32, f32) = if near < radius {
            (style.gap, 5.0)
        } else {
            (-style.gap, -5.0)
        };
        let start = match style.ext_length {
            fixed if fixed > 0.0 => radius - fixed.min((radius - near).abs()) * past.signum(),
            _ => near + gap,
        };
        Some([center + out * start, center + out * (radius + past)])
    };
    // (More than once round is drawn as once and what is over, to end where it does.)
    let over = sweep.sweep.abs() - 360.0;
    let turned = if over > 0.0 {
        sweep.sweep.signum() * (360.0 + over % 360.0)
    } else {
        sweep.sweep
    };
    let shape = DimShape::Angular {
        extensions: [reach(0), reach(1)],
        center,
        radius,
        start: from.y.atan2(from.x),
        sweep: -(turned.to_radians() as f32),
    };
    Some(finish_layout(
        painter,
        doc,
        None,
        &c,
        shape,
        label,
        None,
        map,
        style,
        None,
        space.world_per_paper,
        space.formula_marks,
    ))
}

/// The rest of a dimension's layout once its shape is known: extension line starts, the
/// label settled along a linear dimension's line (above it, rotated, when aligned).
#[allow(clippy::too_many_arguments)]
fn finish_layout(
    painter: &egui::Painter,
    doc: &Document,
    id: Option<ConstraintId>,
    c: &Constraint,
    shape: DimShape,
    text_pos: Pos2,
    measured: Option<([DVec2; 2], DVec2)>,
    map: &ScreenMap,
    style: DimStyle,
    own: Option<&DimOwn>,
    world_per_paper: f64,
    formula_mark: bool,
) -> DimLayout {
    let s = |p: DVec2| map.to_screen(p);
    let mut shape = shape;
    let manual = id.map_or([None; 2], |id| doc.extension_starts(id));
    if let (
        DimShape::Linear {
            p: sp,
            d,
            start,
            ends,
        },
        Some((world, n)),
    ) = (&mut shape, measured)
        && let Some(n) = n.try_normalize()
    {
        // Where each extension line starts: where it was put by hand, else a gap past the
        // end of geometry it would run along (toward the dimension line), else a gap from
        // the measured point.
        for i in 0..2 {
            let v = d[i] - sp[i];
            let toward = (map.to_world(d[i]) - world[i]).dot(n);
            if v.length() < 1e-3 || toward == 0.0 {
                continue;
            }
            let out = n * toward.signum();
            let u = v.normalized();
            let along = |t: f64| (s(world[i] + out * t) - sp[i]).dot(u);
            start[i] = match manual[i] {
                Some(t) => along(t),
                None => match geometry_run(doc, world[i], out) {
                    run if run > 0.0 => along(run) + style.gap,
                    _ => style.gap,
                },
            };
            ends[i] = Some((world[i], out));
        }
    }
    if let DimShape::Linear {
        p: sp,
        d,
        start,
        ends,
    } = &mut shape
    {
        // Those of a length of their own start that far back, but where one was put by hand;
        // those not drawn have nowhere they start.
        for i in 0..2 {
            let len = (d[i] - sp[i]).length();
            if len < 1e-3 {
                continue;
            }
            if manual[i].is_none() && style.ext_length > 0.0 {
                start[i] = start[i].max(len - style.ext_length);
            }
            if !style.extensions.shows(i) {
                (start[i], ends[i]) = (f32::INFINITY, None);
            }
        }
    }
    let driven = id.is_some_and(|id| doc.is_driven(id));
    let text = dimension_label_own(doc, id, c, own, formula_mark);
    let linear = matches!(shape, DimShape::Linear { .. });
    let gaps = label_gaps(linear, &style);
    let galleys = label_galleys(painter, &text, style.text, Color32::WHITE, gaps);
    // A label dragged off its line sits where it was put, from the line's middle.
    let spot = id
        .and_then(|id| doc.label_spot(id))
        .or_else(|| own.and_then(|o| o.spot))
        .filter(|_| matches!(shape, DimShape::Linear { .. }));
    let mut pushed = None;
    let text_pos = match (&shape, spot) {
        (DimShape::Linear { d, .. }, Some(spot)) => {
            off_line_spot(map, *d, spot.at * world_per_paper)
        }
        (DimShape::Linear { d, .. }, None) => {
            let u = dir(d[0], d[1]);
            let half = if style.text_at.along() {
                galleys.size.x / 2.0
            } else {
                (u.x.abs() * galleys.size.x + u.y.abs() * galleys.size.y) / 2.0
            };
            let (put, len) = ((text_pos - d[0]).dot(u), (d[1] - d[0]).length());
            let along = settle_label(put, len, half, &style);
            let outside = |along: f32, len: f32| !(0.0..=len).contains(&along);
            if outside(along, len) && !outside(put, len) {
                // The same line on paper: as much longer as sizes here are larger than print.
                let k = (f64::from(PT_PER_MM) / (map.camera.scale * world_per_paper)) as f32;
                let printed = settle_label(put * k, len * k, half, &style);
                pushed = Some(if outside(printed, len * k) {
                    Pushed::InPrint
                } else {
                    Pushed::ShownOnly
                });
            }
            d[0] + u * along
        }
        _ => text_pos,
    };
    let handle = text_pos;
    // A linear dimension's text is parallel to its line, on it or to one side (ISO), or level.
    let (text_pos, angle) = match &shape {
        // Off its line it is centred where it was put, still parallel to the line.
        DimShape::Linear { d, .. } if style.text_at.along() && spot.is_some() => {
            (text_pos, reading_angle(dir(d[0], d[1])))
        }
        DimShape::Linear { d, .. } if style.text_at.along() => {
            let angle = reading_angle(dir(d[0], d[1]));
            let up = egui::emath::Rot2::from_angle(angle) * vec2(0.0, -1.0);
            // The row's foot just above the line (and a `below` line just under it), or its
            // head just under the line (and an `above` line just over it).
            let (clear, half) = (clearance(style.weight), galleys.size.y / 2.0);
            let by = match style.text_at {
                DimTextAt::Above => clear + galleys.row_top + galleys.row.y - half,
                DimTextAt::Below => galleys.row_top - clear - half,
                DimTextAt::InLine | DimTextAt::Horizontal => 0.0,
            };
            (text_pos + up * by, angle)
        }
        _ => (text_pos, 0.0),
    };
    let text_rect = rotated_bounds(text_pos, galleys.size, angle).expand2(vec2(3.0, 1.0));
    DimLayout {
        id,
        property: None,
        constraint: *c,
        label: text,
        text_pos,
        handle,
        text_rect,
        text_size: galleys.size,
        pushed,
        bar: false,
        angle,
        shape,
        driven,
        cut: [false; 2],
        style,
        chain: None,
        off_line: spot.map(|s| s.leader),
    }
}

/// Where a label off its line goes on `map`: `at` (world mm, along and across the line in
/// the model) from the middle of the dimension line `d`.
pub fn off_line_spot(map: &ScreenMap, d: [Pos2; 2], at: DVec2) -> Pos2 {
    let (a, b) = (map.to_world(d[0]), map.to_world(d[1]));
    let u = (b - a).try_normalize().unwrap_or(DVec2::X);
    map.to_screen((a + b) * 0.5 + u * at.x + u.perp() * at.y)
}

/// The spot (world mm, along and across the line in the model, from its middle) a label at
/// `p` on `map` is at, for a dimension line `d`: the inverse of [`off_line_spot`].
pub fn spot_of(map: &ScreenMap, d: [Pos2; 2], p: Pos2) -> DVec2 {
    let (a, b) = (map.to_world(d[0]), map.to_world(d[1]));
    let u = (b - a).try_normalize().unwrap_or(DVec2::X);
    let v = map.to_world(p) - (a + b) * 0.5;
    DVec2::new(v.dot(u), v.dot(u.perp()))
}

/// A leader from a label off its line (bounds `rect`) to the middle of the line `d`: from
/// the label's edge nearest the middle. `None` when the label sits on it.
pub fn label_leader(rect: Rect, d: [Pos2; 2]) -> Option<[Pos2; 2]> {
    let mid = d[0] + (d[1] - d[0]) * 0.5;
    let from = pos2(
        mid.x.clamp(rect.left(), rect.right()),
        mid.y.clamp(rect.top(), rect.bottom()),
    );
    (from.distance(mid) > 2.0).then_some([from, mid])
}

/// The end of a dimension line (its first, 0, or its second): its head, or a break mark
/// where a view's frame cuts it off.
fn end_mark(pen: &dyn Pen, dim: &DimLayout, end: usize, at: Pos2, direction: Vec2, color: Color32) {
    if dim.cut[end] {
        break_mark(pen, at, direction, color, &dim.style);
    } else {
        arrow(pen, dim.style.arrows[end], at, direction, color, &dim.style);
    }
}

/// A short zigzag across a line at `at`: it goes on, out of sight.
fn break_mark(pen: &dyn Pen, at: Pos2, direction: Vec2, color: Color32, style: &DimStyle) {
    let u = dir(pos2(0.0, 0.0), direction.to_pos2());
    let n = vec2(-u.y, u.x);
    let s = style.arrow_len.max(1.0);
    let points = [
        at - n * s,
        at - n * (s * 0.2) + u * (s * 0.4),
        at + n * (s * 0.2) - u * (s * 0.4),
        at + n * s,
    ];
    pen.line(&points, Stroke::new(1.0, color));
}

/// The angle an arrowhead's two sides make with each other: a tight 22.5°.
pub const ARROW_INCLUDED_DEG: f32 = 22.5;

/// Half the width of an arrowhead `len` long (across its base).
pub fn arrow_half_width(len: f32) -> f32 {
    len * (ARROW_INCLUDED_DEG.to_radians() / 2.0).tan()
}

/// The radius of a dimension's dot or ring, for arrows `len` long.
fn dot_radius(len: f32) -> f32 {
    (len / 4.0).max(1.5)
}

/// How far short of the tip a line running back through `head` stops. A closed head is
/// narrower than the line close to its tip, so a line drawn right to the tip shows past it:
/// the line stops a pixel short of the head's base instead (and no further back than its
/// middle), where the filled head covers the join. An open head has no line inside it.
pub fn head_inset(head: ArrowStyle, len: f32) -> f32 {
    match head {
        ArrowStyle::Closed => (len - 1.0).max(len * 0.5),
        _ => crate::heads::stop(head, f64::from(len), f64::from(dot_radius(len))) as f32,
    }
}

/// `points` with an end that sits at `tip` pulled back to where the line stops at the `head`
/// there ([`head_inset`]), when the line runs back from the tip through the head
/// (`direction` is the way the head points; a ring is round the tip whichever way it does).
fn into_head(
    mut points: Vec<Pos2>,
    head: ArrowStyle,
    tip: Pos2,
    direction: Vec2,
    cut: bool,
    style: &DimStyle,
) -> Vec<Pos2> {
    let inset = head_inset(head, style.arrow_len);
    if cut || inset <= 0.0 {
        return points;
    }
    for reversed in [false, true] {
        if reversed {
            points.reverse();
        }
        if points.len() >= 2
            && points[0].distance(tip) < 1e-3
            && (head == ArrowStyle::OpenDot || (points[1] - points[0]).dot(direction) < 0.0)
        {
            points = pull_back(&points, inset);
        }
        if reversed {
            points.reverse();
        }
    }
    points
}

/// `points` with the first `by` of its length taken off (nothing, if it is no longer).
pub(crate) fn pull_back(points: &[Pos2], by: f32) -> Vec<Pos2> {
    let mut left = by;
    for k in 0..points.len().saturating_sub(1) {
        let step = points[k + 1] - points[k];
        let len = step.length();
        if len > left {
            let mut out = vec![points[k] + step * (left / len)];
            out.extend_from_slice(&points[k + 1..]);
            return out;
        }
        left -= len;
    }
    Vec::new()
}

/// A dimension's `head` at `tip`, pointing along `direction`.
fn arrow(
    pen: &dyn Pen,
    head: ArrowStyle,
    tip: Pos2,
    direction: Vec2,
    color: Color32,
    style: &DimStyle,
) {
    let d = if direction.length() > 1e-6 {
        direction.normalized()
    } else {
        vec2(1.0, 0.0)
    };
    let len = style.arrow_len;
    let parts = crate::heads::parts(
        head,
        f64::from(len),
        f64::from(arrow_half_width(len)),
        f64::from(dot_radius(len)),
    );
    crate::heads::paint(pen, parts, tip, d, Stroke::new(1.0, color), color);
}

/// Draw a dimension laid out by [`layout_dimension`].
pub fn paint_dimension(
    pen: &dyn Pen,
    dim: &DimLayout,
    state: AnnotationState,
    colors: &AnnotationColors,
) {
    let color = if dim.driven && state == AnnotationState::Normal {
        colors.driven
    } else {
        colors.color(state)
    };
    let style = &dim.style;
    let own = LinesPen {
        inner: pen,
        lines: Lines::At(style.weight),
    };
    let pen: &dyn Pen = if style.weight == LineWeight::DIMENSION {
        pen
    } else {
        &own
    };
    let [first, second] = style.arrows;
    let stroke = Stroke::new(1.0, color);
    // (A bar is no text to stop at.)
    let label = dim.on_line_box().filter(|_| !dim.bar);
    let shaft = |points: Vec<Pos2>| {
        for part in outside_box(points, label) {
            if part.len() >= 2 {
                pen.line(&part, stroke);
            }
        }
    };
    // In a chain, only its own share; picked, hovered or in conflict, drawn whole on top.
    let chain = dim
        .chain
        .as_ref()
        .filter(|_| state == AnnotationState::Normal);
    match &dim.shape {
        DimShape::Linear { d, .. } if let Some(plan) = chain => {
            for e in plan.ext.iter().flatten() {
                pen.line(e, stroke);
            }
            for s in &plan.line {
                shaft(s.to_vec());
            }
            let u = dir(d[0], d[1]);
            let out = if style.roomy((d[1] - d[0]).length()) {
                u
            } else {
                -u
            };
            for (i, direction) in [(0, -out), (1, out)] {
                if dim.cut[i] || !plan.skip_arrow[i] {
                    end_mark(pen, dim, i, d[i], direction, color);
                }
            }
            if dim.off_line == Some(true)
                && let Some(l) = label_leader(dim.text_rect, *d)
            {
                pen.line(&l, stroke);
            }
        }
        DimShape::Linear { d, .. } => {
            for i in 0..2 {
                if let Some([from, to]) = dim.shape.extension_line(i) {
                    pen.line(&[from, to + dir(from, to) * style.overshoot], stroke);
                }
            }
            let u = dir(d[0], d[1]);
            let len = (d[1] - d[0]).length();
            // Too tight: arrows point inward from outside.
            let out = if style.roomy(len) { u } else { -u };
            let heads = |points: Vec<Pos2>| {
                let points = into_head(points, first, d[0], -out, dim.cut[0], style);
                into_head(points, second, d[1], out, dim.cut[1], style)
            };
            // What it draws of its neighbours' lines in a chain, under its label where that is
            // when it is at rest: they still leave it to it.
            for part in dim.chain.iter().flat_map(|plan| &plan.line) {
                let normal = Stroke::new(1.0, colors.color(AnnotationState::Normal));
                let t = part.map(|p| (p - d[0]).dot(u));
                let (from, to) = (t[0].min(t[1]), t[0].max(t[1]));
                for (a, b) in [(from, to.min(0.0)), (from.max(len), to)] {
                    if b - a > 1e-3 {
                        for run in outside_box(vec![d[0] + u * a, d[0] + u * b], label) {
                            pen.line(&run, normal);
                        }
                    }
                }
            }
            shaft(heads(vec![d[0], d[1]]));
            // Where the label sits along the line (for aligned text, its foot on the line).
            let foot = d[0] + u * (dim.text_pos - d[0]).dot(u);
            let along = (foot - d[0]).dot(u);
            // Extend the dimension line to a label placed outside it; a label off the line
            // has a leader instead, if any.
            match dim.off_line {
                Some(leader) => {
                    if leader && let Some(l) = label_leader(dim.text_rect, *d) {
                        pen.line(&l, stroke);
                    }
                }
                None if along < 0.0 => shaft(heads(vec![d[0], foot])),
                None if along > len => shaft(heads(vec![d[1], foot])),
                None => {}
            }
            end_mark(pen, dim, 0, d[0], -out, color);
            end_mark(pen, dim, 1, d[1], out, color);
        }
        DimShape::Radius { tip, from, .. } => {
            // Its one head is the first.
            shaft(into_head(
                vec![*from, *tip],
                first,
                *tip,
                *tip - *from,
                dim.cut[1],
                style,
            ));
            // The arrow points along the leader: inward from an outside label, outward from
            // the centre when the label is inside.
            if dim.cut[1] {
                break_mark(pen, *tip, *tip - *from, color, style);
            } else {
                arrow(pen, first, *tip, *tip - *from, color, style);
            }
            if dim.cut[0] {
                break_mark(pen, *from, *tip - *from, color, style);
            }
        }
        DimShape::Diameter { ends } => {
            let u = dir(ends[0], ends[1]);
            let heads = |points: Vec<Pos2>| {
                let points = into_head(points, first, ends[0], -u, dim.cut[0], style);
                into_head(points, second, ends[1], u, dim.cut[1], style)
            };
            shaft(heads(vec![ends[0], ends[1]]));
            let along = (dim.text_pos - ends[0]).dot(u);
            let len = (ends[1] - ends[0]).length();
            if along < 0.0 {
                shaft(heads(vec![ends[0], dim.text_pos]));
            } else if along > len {
                shaft(heads(vec![ends[1], dim.text_pos]));
            }
            end_mark(pen, dim, 0, ends[0], -u, color);
            end_mark(pen, dim, 1, ends[1], u, color);
        }
        DimShape::Angular {
            extensions,
            center,
            radius,
            start,
            sweep,
        } => {
            for ext in extensions.iter().flatten() {
                pen.line(ext, stroke);
            }
            let steps = ((sweep.abs() / TAU32) * 64.0).ceil().clamp(2.0, 256.0) as usize;
            let points: Vec<Pos2> = (0..=steps)
                .map(|k| {
                    let a = start + sweep * k as f32 / steps as f32;
                    *center + vec2(a.cos(), a.sin()) * *radius
                })
                .collect();
            let tangent = |a: f32| vec2(-a.sin(), a.cos()) * sweep.signum();
            let ends = (points.first().copied(), points.last().copied());
            let mut arc = points;
            if let (Some(from), Some(to)) = ends {
                arc = into_head(arc, first, from, -tangent(*start), false, style);
                arc = into_head(arc, second, to, tangent(start + sweep), false, style);
            }
            shaft(arc);
            if let (Some(from), Some(to)) = ends {
                arrow(pen, first, from, -tangent(*start), color, style);
                arrow(pen, second, to, tangent(start + sweep), color, style);
            }
        }
    }
    if dim.bar {
        pen.polygon(dim.bar_shape().to_vec(), color.gamma_multiply(BAR_FADE));
        return;
    }
    let linear = matches!(dim.shape, DimShape::Linear { .. });
    let gaps = label_gaps(linear, style);
    let galleys = label_galleys(pen.painter(), &dim.label, style.text, color, gaps);
    if style.mask && !dim.label.is_empty() {
        let line = match style.text_at {
            DimTextAt::Above => Some(true),
            DimTextAt::Below => Some(false),
            _ => None,
        };
        let line = line.filter(|_| linear && dim.off_line.is_none());
        for b in galleys.boxes(dim.text_pos, dim.angle, line) {
            pen.mask(b.corners(), colors.text_background);
        }
    }
    paint_label(pen, dim.text_pos, dim.angle, &galleys, color);
    if state != AnnotationState::Normal {
        pen.highlight(dim.text_rect, color);
    }
}

// ---------------------------------------------------------------------------------------------
// Relation glyphs

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphKind {
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    Equal,
    Fix,
    Coincident,
    Midpoint,
    Tangent,
    Concentric,
    Coradial,
    Collinear,
    OnCurve,
    Symmetric,
    /// The sharp corner a fillet or chamfer cut off, held where its curves cross.
    Corner,
    /// Two pen curves' handles in line through the point they meet at.
    Smooth,
}

#[derive(Clone, Debug)]
pub struct GlyphLayout {
    pub id: ConstraintId,
    pub kind: GlyphKind,
    pub rect: Rect,
    /// The way glyphs on the same entity stack (a unit vector on screen).
    pub along: Vec2,
}

/// [`layout_glyphs_last`] with every relation in its usual order.
#[cfg(test)]
pub fn layout_glyphs(doc: &Document, map: &ScreenMap) -> Vec<GlyphLayout> {
    layout_glyphs_last(doc, map, |_| false)
}

/// Lay out a glyph for every relation (dimensions are drawn separately). Relations between
/// two curves get a glyph on each. Each slides along its stack direction off the glyphs
/// already placed: those on its own entity always, so they never overlap; those on others
/// too, unless that would carry it more than two tiles further than its own entity's need
/// (in a heap of symbols zoomed far out, which would otherwise spread over the drawing around
/// it). The relations `last` passes are placed after all the others, so they keep clear of
/// the others but move none of them: symbols that are only sometimes shown (on a wall's
/// centreline, while the wall is picked) never push the ones always shown about.
///
/// Zoomed so far out that the symbols vastly outnumber the room for them (more than twice
/// the tiles that the stretch of screen they are on could hold apart), none dodges those of
/// other curves: whatever spots they took they would be a heap, which reads no better
/// spread, and dodging through it costs every symbol as much as the heap. Those on one
/// curve still stack apart, so a curve's own symbols read where they can be read at all.
pub fn layout_glyphs_last(
    doc: &Document,
    map: &ScreenMap,
    last: impl Fn(&Constraint) -> bool,
) -> Vec<GlyphLayout> {
    layout_glyphs_within(doc, map, last, Rect::EVERYTHING).0
}

/// The relation symbols of the drawing as last laid out, kept from frame to frame: laying
/// them out (each dodging the others) costs too much to do on every frame of a big drawing,
/// and only an edit or a zoom moves them relative to the drawing. A pan moves them all along
/// with a point of the drawing, without laying them out again. On a big drawing only those
/// about the view are laid out, with room to pan before it is done again (see
/// [`Self::MARGIN`]).
#[derive(Default)]
pub struct GlyphCache {
    /// What they were laid out for.
    key: Option<GlyphKey>,
    /// A point of the drawing, and where it was on screen when they were laid out.
    anchor: (DVec2, Pos2),
    /// The stretch of screen they were laid out over (as it was then): none when that was
    /// all of them.
    region: Option<Rect>,
    glyphs: Vec<GlyphLayout>,
    /// How many times they were laid out (tests).
    pub(crate) made: usize,
}

/// Everything the layout depends on but the view's pan (see [`GlyphCache`]): the document
/// (where it is, which it is and its revision, which every edit changes, a point moved
/// included) and the zoom. Which relations go last follows from the document.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GlyphKey {
    doc: usize,
    lineage: u64,
    structure: u64,
    revision: u64,
    scale: u64,
    turn: drift_core::QuarterTurn,
}

impl GlyphCache {
    /// How far past the view the symbols are laid out, so that panning that far less half
    /// of it lays nothing out again. (Twelve tiles: more than a symbol dodges, so the edge
    /// of what is laid out never shows.)
    pub const MARGIN: f32 = 12.0 * REACH;

    /// The symbols of `doc` seen through `map` (see [`layout_glyphs_last`]), laid out again
    /// only when the document or the zoom has changed since, or the view has panned out of
    /// what was laid out.
    pub fn layout(
        &mut self,
        doc: &Document,
        map: &ScreenMap,
        last: impl Fn(&Constraint) -> bool,
    ) -> Vec<GlyphLayout> {
        let key = GlyphKey {
            doc: std::ptr::from_ref(doc) as usize,
            lineage: doc.lineage(),
            structure: doc.structure(),
            revision: doc.revision(),
            scale: map.camera.scale.to_bits(),
            turn: map.camera.turn,
        };
        // How far the view has panned since they were laid out.
        let shift = |(world, then): (DVec2, Pos2)| map.to_screen(world) - then;
        let warm = self.key == Some(key)
            && self.region.is_none_or(|r| {
                r.contains_rect(
                    map.rect
                        .translate(-shift(self.anchor))
                        .expand(Self::MARGIN / 2.0),
                )
            });
        if !warm {
            let region = map.rect.expand(Self::MARGIN);
            let (glyphs, whole) = layout_glyphs_within(doc, map, last, region);
            self.key = Some(key);
            self.anchor = (map.camera.center, map.to_screen(map.camera.center));
            self.region = (!whole).then_some(region);
            self.glyphs = glyphs;
            self.made += 1;
        }
        // (Unmoved, they are given as laid out, to the bit.)
        let by = shift(self.anchor);
        self.glyphs
            .iter()
            .map(|g| GlyphLayout {
                rect: g.rect.translate(by),
                ..g.clone()
            })
            .collect()
    }
}

/// One glyph to place: on `entity`, its own spot `at`, stacking along `along`.
struct GlyphAsk {
    entity: EntityId,
    at: Pos2,
    along: Vec2,
    slide: Slide,
    id: ConstraintId,
    kind: GlyphKind,
}

/// [`layout_glyphs_last`], leaving out the glyphs whose own spot (before any slide) is
/// outside `region`, and whether none was left out. The rest are placed as they are among
/// them all, but for those that would have dodged one left out (so only near the edge of
/// `region`).
pub fn layout_glyphs_within(
    doc: &Document,
    map: &ScreenMap,
    last: impl Fn(&Constraint) -> bool,
    region: Rect,
) -> (Vec<GlyphLayout>, bool) {
    // First each glyph's own spot, in the order they are placed; then they are placed.
    let mut out: Vec<GlyphAsk> = Vec::new();
    let p = |id| doc.point(id).ok().map(|w| map.to_screen(w));
    // Points tied by a coincidence, both ways round.
    let tied: HashSet<(EntityId, EntityId)> = doc
        .constraints()
        .filter_map(|(_, c)| match *c {
            Constraint::Coincident { a, b } => Some([(a, b), (b, a)]),
            _ => None,
        })
        .flatten()
        .collect();
    // `slide`: a glyph beside a curve may slide either way along it, whichever is nearer;
    // one beside a point only forward, so it stays off the point; one marking a joint any
    // way that keeps it nearer that joint than the curve's other end (see `joint_slide`).
    let place =
        |entity: EntityId, base: Option<(Pos2, Vec2)>, slide: Slide, id, kind, out: &mut Vec<_>| {
            let Some((at, along)) = base else { return };
            out.push(GlyphAsk {
                entity,
                at,
                along,
                slide,
                id,
                kind,
            });
        };
    // Glyphs for a line sit beside its midpoint and stack along it.
    let line_base = |line: EntityId| -> Option<(Pos2, Vec2)> {
        let EntityKind::Line { a, b } = doc.get(line)?.kind else {
            return None;
        };
        let (pa, pb) = (p(a)?, p(b)?);
        let u = dir(pa, pb);
        let mut n = u.rot90();
        if n.y > 0.0 {
            n = -n; // prefer above
        }
        Some((pa + (pb - pa) * 0.5 + n * GLYPH_OFF_LINE, u))
    };
    let point_base = |point: EntityId| {
        p(point).map(|q| (q + vec2(GLYPH_OFF_POINT, -GLYPH_OFF_POINT), vec2(1.0, 0.0)))
    };

    // Tangencies that mark a joint go last: the symbols by a curve's middle keep it, and
    // each joint's symbols slide around them toward the joint (or back around the bend),
    // so a crowded side packs from its middle out to its ends.
    let marks_joint = |c: &Constraint| match *c {
        Constraint::Tangent { a, b } => joint_of(doc, &tied, a, b).is_some(),
        _ => false,
    };
    // One pass gives each relation its place in that order (the `last` ones after the rest,
    // joint tangencies after the others in each), then a stable sort keeps the document's
    // order within each. `last` and `marks_joint` are asked once a relation, and the only
    // allocation is this one list.
    let mut in_order: Vec<(u8, ConstraintId, &Constraint)> = doc
        .constraints()
        .map(|(id, c)| (u8::from(last(c)) * 2 + u8::from(marks_joint(c)), id, c))
        .collect();
    in_order.sort_by_key(|&(rank, _, _)| rank);
    for (_, id, c) in in_order {
        use GlyphKind::*;
        match *c {
            Constraint::Horizontal { line } => place(
                line,
                line_base(line),
                Slide::Either,
                id,
                Horizontal,
                &mut out,
            ),
            Constraint::Vertical { line } => {
                place(line, line_base(line), Slide::Either, id, Vertical, &mut out)
            }
            Constraint::HorizontalPoints { a, b } | Constraint::VerticalPoints { a, b } => {
                let base = p(a).zip(p(b)).map(|(pa, pb)| {
                    (
                        pa + (pb - pa) * 0.5 + vec2(0.0, -GLYPH_OFF_POINT),
                        vec2(1.0, 0.0),
                    )
                });
                let kind = if matches!(c, Constraint::HorizontalPoints { .. }) {
                    Horizontal
                } else {
                    Vertical
                };
                place(a, base, Slide::Forward, id, kind, &mut out);
            }
            Constraint::Parallel { a, b }
            | Constraint::Perpendicular { a, b }
            | Constraint::Equal { a, b }
            | Constraint::Tangent { a, b }
            | Constraint::Concentric { a, b }
            | Constraint::Coradial { a, b }
            | Constraint::Collinear { a, b } => {
                let kind = match c {
                    Constraint::Parallel { .. } => Parallel,
                    Constraint::Perpendicular { .. } => Perpendicular,
                    Constraint::Tangent { .. } => Tangent,
                    Constraint::Concentric { .. } => Concentric,
                    Constraint::Coradial { .. } => Coradial,
                    Constraint::Collinear { .. } => Collinear,
                    _ => Equal,
                };
                // A tangency is marked where the two join, a glyph on each curve just in
                // from the joint, both on the outside of the bend.
                let joint_ends = if matches!(c, Constraint::Tangent { .. }) {
                    joint_of(doc, &tied, a, b)
                } else {
                    None
                };
                let joint = joint_ends.and_then(|(pa, pb)| {
                    let (pa, pb) = (p(pa)?, p(pb)?);
                    Some(pa + (pb - pa) * 0.5)
                });
                for (e, other) in [(a, b), (b, a)] {
                    // The end of `e` away from the joint, on screen.
                    let far = joint_ends.and_then(|(pa, pb)| {
                        let mine = if e == a { pa } else { pb };
                        let [x, y] = doc.get(e)?.kind.ends()?;
                        p(if x == mine { y } else { x })
                    });
                    let kind_of = doc.get(e).map(|x| x.kind);
                    let base = match kind_of {
                        _ if joint.is_some() => {
                            let away = doc.shape(other).and_then(|s| centre_on_screen(&s, map));
                            curve_spot(doc, map, e, joint, away).or_else(|| line_base(e))
                        }
                        Some(EntityKind::Line { .. }) => line_base(e),
                        // An arc's (or other open curve's) glyph sits by its middle, on the
                        // curve; a circle's at its upper right.
                        _ if !matches!(doc.shape(e), Some(drift_core::Shape::Circle { .. })) => {
                            curve_spot(doc, map, e, None, None)
                        }
                        _ => center_of(doc, e).map(|w| {
                            let r =
                                drift_solver::radius_of(doc, e).unwrap_or(0.0) * map.camera.scale;
                            (
                                map.to_screen(w)
                                    + vec2(
                                        r as f32 * 0.7 + GLYPH_OFF_POINT,
                                        -(r as f32) * 0.7 - GLYPH_OFF_POINT,
                                    ),
                                vec2(1.0, 0.0),
                            )
                        }),
                    };
                    let slide = match (joint, far, base) {
                        (Some(j), Some(f), Some((at, along))) => joint_slide(j, f, at, along),
                        (Some(_), None, _) => Slide::Either,
                        _ if matches!(doc.shape(e), Some(drift_core::Shape::Circle { .. })) => {
                            Slide::Forward
                        }
                        _ => Slide::Either,
                    };
                    place(e, base, slide, id, kind, &mut out);
                }
            }
            Constraint::Fix { point, .. }
            | Constraint::FixX { point, .. }
            | Constraint::FixY { point, .. } => {
                place(point, point_base(point), Slide::Forward, id, Fix, &mut out)
            }
            Constraint::FixRadius { curve, .. } => {
                let base = center_of(doc, curve).map(|w| {
                    (
                        map.to_screen(w) + vec2(GLYPH_OFF_POINT, GLYPH_OFF_POINT),
                        vec2(1.0, 0.0),
                    )
                });
                place(curve, base, Slide::Forward, id, Fix, &mut out);
            }
            Constraint::Coincident { a, .. } => {
                place(a, point_base(a), Slide::Forward, id, Coincident, &mut out)
            }
            Constraint::Midpoint { point, .. } | Constraint::MidpointOf { point, .. } => place(
                point,
                point_base(point),
                Slide::Forward,
                id,
                Midpoint,
                &mut out,
            ),
            Constraint::Corner { point, .. } => place(
                point,
                point_base(point),
                Slide::Forward,
                id,
                Corner,
                &mut out,
            ),
            Constraint::Smooth { point, .. } => place(
                point,
                point_base(point),
                Slide::Forward,
                id,
                Smooth,
                &mut out,
            ),
            // Beside the middle of each distance.
            Constraint::EqualDistance { a, b, c, d } => {
                for (e, f) in [(a, b), (c, d)] {
                    let base = p(e).zip(p(f)).map(|(pe, pf)| {
                        (
                            pe + (pf - pe) * 0.5 + vec2(0.0, -GLYPH_OFF_POINT),
                            vec2(1.0, 0.0),
                        )
                    });
                    place(e, base, Slide::Forward, id, Equal, &mut out);
                }
            }
            Constraint::PointOnCurve { point, .. } => place(
                point,
                point_base(point),
                Slide::Forward,
                id,
                OnCurve,
                &mut out,
            ),
            Constraint::Symmetric { axis, .. } => place(
                axis,
                line_base(axis),
                Slide::Either,
                id,
                Symmetric,
                &mut out,
            ),
            _ => {}
        }
    }
    place_glyphs(&out, region)
}

/// Places the glyphs `asks` (see [`layout_glyphs_within`]).
fn place_glyphs(asks: &[GlyphAsk], region: Rect) -> (Vec<GlyphLayout>, bool) {
    // A heap: more than twice the tiles their spots' stretch (and two tiles about it) could
    // hold apart. Judged on all of them, wherever `region` is, so a pan never changes it.
    let spots = asks
        .iter()
        .map(|a| a.at)
        .filter(|at| at.is_finite())
        .fold(Rect::NOTHING, |r, at| r.union(Rect::from_min_max(at, at)));
    let heap = spots.min.x <= spots.max.x && {
        let pad = 2.0 * REACH;
        let room = ((spots.width() + 2.0 * pad) / PlacedTiles::CELL + 1.0)
            * ((spots.height() + 2.0 * pad) / PlacedTiles::CELL + 1.0);
        asks.len() as f32 > 2.0 * room
    };
    let mut out = Vec::with_capacity(asks.len());
    let mut whole = true;
    // The tiles already placed: all of them, and those on each entity (their centres).
    let mut placed = PlacedTiles::with_capacity(asks.len());
    let mut on_entity: Chains<EntityId> = Chains::with_capacity(asks.len());
    let mut scratch = SlideScratch::default();
    for &GlyphAsk {
        entity,
        at,
        along,
        slide,
        id,
        kind,
    } in asks
    {
        // (A spot that isn't a number is kept, as it would be with no region.)
        if at.is_finite() && !region.contains(at) {
            whole = false;
            continue;
        }
        let t = stack_slide_in(on_entity.get(entity), at, along, slide, &mut scratch);
        let own = at + along * t;
        // Clear of every symbol, if that is within two tiles of what its own entity needs;
        // only that far is looked at (a heap costs no more than its stretch). Mostly its own
        // spot is clear of them all already, and then it is the answer (see
        // `PlacedTiles::clear_at`), found looking only around that spot.
        let center = if heap || placed.clear_at(at, along, slide, t) {
            own
        } else {
            placed
                .spot_within_in(
                    at,
                    along,
                    slide,
                    own.distance(at) + 2.0 * (GLYPH_SIZE + 2.0),
                    &mut scratch,
                )
                .unwrap_or(own)
        };
        on_entity.push(entity, center);
        if !heap {
            placed.add(center);
        }
        out.push(GlyphLayout {
            id,
            kind,
            rect: Rect::from_center_size(center, Vec2::splat(GLYPH_SIZE)),
            along,
        });
    }
    (out, whole)
}

/// Lists of points by key, kept in the order added, all in one vector (most lists are one or
/// two points long: an allocation for each would cost more than the rest of the layout).
struct Chains<K> {
    /// Each key's first and last point and how many it has.
    heads: HashMap<K, (u32, u32, u32), QuickHash>,
    /// Each point and the next on its list (`u32::MAX` after the last).
    points: Vec<(Pos2, u32)>,
}

impl<K> Default for Chains<K> {
    fn default() -> Self {
        Self {
            heads: HashMap::default(),
            points: Vec::new(),
        }
    }
}

impl<K: std::hash::Hash + Eq> Chains<K> {
    fn with_capacity(n: usize) -> Self {
        Self {
            heads: HashMap::with_capacity_and_hasher(n, QuickHash::default()),
            points: Vec::with_capacity(n),
        }
    }

    fn push(&mut self, key: K, p: Pos2) {
        let i = self.points.len() as u32;
        self.points.push((p, u32::MAX));
        match self.heads.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                let (_, last, n) = e.get_mut();
                self.points[*last as usize].1 = i;
                *last = i;
                *n += 1;
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert((i, i, 1));
            }
        }
    }

    /// The points listed under `key`, in the order added.
    fn get(&self, key: K) -> impl Iterator<Item = Pos2> + '_ {
        let mut next = self.heads.get(&key).map_or(u32::MAX, |h| h.0);
        std::iter::from_fn(move || {
            let (p, after) = *self.points.get(next as usize)?;
            next = after;
            Some(p)
        })
    }

    /// How many points are listed under `key`.
    fn len(&self, key: &K) -> usize {
        self.heads.get(key).map_or(0, |h| h.2 as usize)
    }

    /// How many keys have points.
    fn keys(&self) -> usize {
        self.heads.len()
    }
}

/// The centres of the glyph tiles placed so far, by grid cell, so a new glyph looks only at
/// those near the stretch it may slide over.
#[derive(Default)]
struct PlacedTiles {
    cells: Chains<(i32, i32)>,
    /// The centres kept, on a grid of `SAME` (see [`Self::add`]).
    kept: HashSet<(i32, i32), QuickHash>,
}

/// A quick hash for grid cells and ids (the standard one is made to resist attacks, and
/// dominated the glyph layout, which runs on every zoom).
type QuickHash = std::hash::BuildHasherDefault<QuickHasher>;

#[derive(Default)]
struct QuickHasher(u64);

impl std::hash::Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }

    fn write_i32(&mut self, n: i32) {
        self.write_u64(u64::from(n as u32));
    }

    fn write_u64(&mut self, n: u64) {
        // (FxHash's step.)
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

/// Room to work in that one glyph's search leaves for the next (so the layout allocates
/// once, not for every glyph).
#[derive(Default)]
struct SlideScratch {
    tiles: Vec<Pos2>,
    blocked: Vec<(f32, f32)>,
    spans: Vec<(f32, f32)>,
    reach_to: Vec<f32>,
}

impl PlacedTiles {
    /// A cell is a tile plus its gap across.
    const CELL: f32 = GLYPH_SIZE + 2.0;

    fn with_capacity(n: usize) -> Self {
        Self {
            cells: Chains::with_capacity(n),
            kept: HashSet::with_capacity_and_hasher(n, QuickHash::default()),
        }
    }

    fn cell(p: Pos2) -> (i32, i32) {
        (
            (p.x / Self::CELL).floor() as i32,
            (p.y / Self::CELL).floor() as i32,
        )
    }

    /// Centres this close (on a grid this fine) count as one tile.
    const SAME: f32 = 0.5;

    /// Adds a tile centred on `c`. One within half a point of a tile already kept adds
    /// nothing: it blocks the same slides but for a sliver, so a symbol placed clear of the
    /// kept one still keeps more than a point of the 2 pt gap from it. So a heap of symbols
    /// piled on one spot (zoomed far out) doesn't make every later search longer.
    fn add(&mut self, c: Pos2) {
        let key = (
            (c.x / Self::SAME).round() as i32,
            (c.y / Self::SAME).round() as i32,
        );
        if self.kept.insert(key) {
            self.cells.push(Self::cell(c), c);
        }
    }

    /// The placed centres in the box from `lo` to `hi`, and maybe a few more, into `out`;
    /// false when there are more than `most` of them.
    fn near(&self, lo: Pos2, hi: Pos2, most: usize, out: &mut Vec<Pos2>) -> bool {
        out.clear();
        let (x0, y0) = Self::cell(lo);
        let (x1, y1) = Self::cell(hi);
        // (Saturating: an unbounded reach covers every cell.)
        let span =
            (i64::from(x1) - i64::from(x0) + 1).saturating_mul(i64::from(y1) - i64::from(y0) + 1);
        if span > self.cells.keys() as i64 {
            // Fewer cells in use than in the box: go through those in use.
            let inside = Rect::from_min_max(lo, hi);
            out.extend(
                self.cells
                    .points
                    .iter()
                    .map(|(c, _)| *c)
                    .filter(|c| inside.contains(*c)),
            );
            return out.len() <= most;
        }
        // Counted first, so a crowd is turned down without gathering it.
        if self.count(x0..=x1, y0..=y1) > most {
            return false;
        }
        for x in x0..=x1 {
            for y in y0..=y1 {
                out.extend(self.cells.get((x, y)));
            }
        }
        true
    }

    /// How many centres are kept in the cells `xs` by `ys`.
    fn count(&self, xs: std::ops::RangeInclusive<i32>, ys: std::ops::RangeInclusive<i32>) -> usize {
        xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
            .map(|k| self.cells.len(&k))
            .sum()
    }

    /// Whether a glyph whose own spot is `at`, slid `t` along `along` (its spot among the
    /// glyphs on its own entity), clears every tile placed so far. Then that is also the
    /// [`stack_spot`] among them all: the tiles on its own entity are among them, so any
    /// slide clear of them all is clear of those, and none clear of those is nearer than
    /// `t`. (A slide bounded both ways can find a nearer spot at its bound, which isn't
    /// tried; those are left to [`Self::spot_within`].) Only the tiles about that spot are
    /// looked at.
    fn clear_at(&self, at: Pos2, along: Vec2, slide: Slide, t: f32) -> bool {
        if matches!(slide, Slide::Within(..)) || !(at.is_finite() && along.is_finite()) {
            return false;
        }
        let c = at + along * t;
        let (x0, y0) = Self::cell(c - Vec2::splat(REACH + 1.0));
        let (x1, y1) = Self::cell(c + Vec2::splat(REACH + 1.0));
        (x0..=x1)
            .flat_map(|x| (y0..=y1).flat_map(move |y| self.cells.get((x, y))))
            .all(|p| !blocked_span(p, at, along).is_some_and(|s| slide_in(t, s)))
    }

    /// Where a glyph whose own spot is `at` goes to clear every tile placed so far (the
    /// [`stack_spot`] among them all), when that is at most `limit` from `at`; None when it
    /// is further, or when the tiles about `at` are a heap (see below). Only the tiles that
    /// could block a slide that short are looked at.
    #[cfg(test)]
    fn spot_within(&self, at: Pos2, along: Vec2, slide: Slide, limit: f32) -> Option<Pos2> {
        self.spot_within_in(at, along, slide, limit, &mut SlideScratch::default())
    }

    /// [`Self::spot_within`], working in `scratch`.
    fn spot_within_in(
        &self,
        at: Pos2,
        along: Vec2,
        slide: Slide,
        limit: f32,
        scratch: &mut SlideScratch,
    ) -> Option<Pos2> {
        if !(at.is_finite() && along.is_finite()) || limit.is_nan() {
            return None;
        }
        // Zoomed far out, where symbols vastly outnumber the room for them, a symbol isn't
        // moved off its own spot at all: when the nine cells about it (each a tile and its
        // gap across, so room for nine tiles kept apart) already hold more than twice that
        // many, it is in a heap whichever spot it takes, and looking through the heap for a
        // gap would make every symbol cost as much as the heap. (The first symbols of a heap
        // still keep apart; only those after the room is gone stay put.)
        let (cx, cy) = Self::cell(at);
        if self.count(cx - 1..=cx + 1, cy - 1..=cy + 1) > 18 {
            return None;
        }
        // A tile that blocks a slide `t` is within a reach of `at + along * t` in each axis,
        // so only those within that of the stretch of slides allowed and no longer than
        // `limit` can block an answer; any tile further off blocks only slides refused
        // anyway, so leaving it out changes no answer within `limit`.
        let (t0, t1) = match slide {
            Slide::Either => (-limit, limit),
            Slide::Forward => (0.0, limit),
            Slide::Within(lo, hi) => (lo.max(-limit), hi.min(limit)),
        };
        // (Axis by axis, so an unbounded slide straight along one axis stays on it.)
        let span = |a: f32, u: f32| {
            if u == 0.0 {
                (a, a)
            } else {
                let (p, q) = (a + u * t0, a + u * t1);
                (p.min(q), p.max(q))
            }
        };
        let ((x0, x1), (y0, y1)) = (span(at.x, along.x), span(at.y, along.y));
        let pad = REACH + 1.0;
        let (lo, hi) = (pos2(x0 - pad, y0 - pad), pos2(x1 + pad, y1 + pad));
        // (Twice the tiles the box could hold apart at most: more is a heap too.)
        let room = ((hi.x - lo.x) / Self::CELL + 1.0) * ((hi.y - lo.y) / Self::CELL + 1.0);
        let most = if room < 1e6 {
            (2.0 * room) as usize
        } else {
            usize::MAX
        };
        let mut tiles = std::mem::take(&mut scratch.tiles);
        let found = self.near(lo, hi, most, &mut tiles).then(|| {
            let t = stack_slide_in(tiles.iter().copied(), at, along, slide, scratch);
            at + along * t
        });
        scratch.tiles = tiles;
        found.filter(|c| c.distance(at) <= limit)
    }
}

/// Which ways a glyph may slide along its stack direction to clear the glyphs already
/// placed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slide {
    /// Either way, whichever is nearer (forward on a tie).
    Either,
    /// Only along the stack direction.
    Forward,
    /// By a slide `t` (along the stack direction) with `lo <= t <= hi`, where
    /// `lo <= 0 <= hi` and one side is unbounded, so there is always room.
    Within(f32, f32),
}

/// How a glyph marking the joint `joint` of a curve whose other end is `far` may slide
/// from its spot `at` along `along`: as far as it takes the way that keeps it nearer the
/// joint, and back the other way only while it stays nearer the joint than the far end by
/// a quarter of a tile (or not at all, when its spot already isn't). So it never ends by the
/// curve's other end, yet where a symbol is in the way it can step back around the bend
/// instead of being pushed past the joint onto the curve beyond.
fn joint_slide(joint: Pos2, far: Pos2, at: Pos2, along: Vec2) -> Slide {
    let span = joint - far;
    let len = span.length();
    if len < 1e-3 {
        return Slide::Either;
    }
    let n = span / len;
    // How much nearer the joint than the far end (along the line between them) the spot
    // is, and how that changes per unit of slide.
    let (s0, per) = ((at - joint.lerp(far, 0.5)).dot(n), along.dot(n));
    if per.abs() < 1e-3 {
        return Slide::Either;
    }
    let bound = (GLYPH_SIZE / 4.0 - s0) / per;
    if per > 0.0 {
        Slide::Within(bound.min(0.0), f32::INFINITY)
    } else {
        Slide::Within(f32::NEG_INFINITY, bound.max(0.0))
    }
}

/// Where a glyph whose own spot is `at` goes so that its tile clears the tiles centred on
/// `placed` by a 2 px gap: the nearest place along `along` (a unit vector) from `at`,
/// the ways `slide` allows (forward on a tie).
///
/// A slide unbounded one way never gives up: past the glyphs in its way it always finds
/// room, even beyond the end of a short curve, rather than turn back to the far side.
#[cfg(test)]
fn stack_spot(placed: &[Pos2], at: Pos2, along: Vec2, slide: Slide) -> Pos2 {
    at + along * stack_slide(placed, at, along, slide)
}

/// How far a tile beside one on `c` stays clear of it: a tile and the gap between.
const REACH: f32 = GLYPH_SIZE + 2.0;

/// The open span of slides along `along` from `at` that would bring a tile onto the tile on
/// `c`, if any.
fn blocked_span(c: Pos2, at: Pos2, along: Vec2) -> Option<(f32, f32)> {
    let d = c - at;
    let span = |d: f32, u: f32| -> Option<(f32, f32)> {
        if u.abs() < 1e-6 {
            (d.abs() < REACH).then_some((f32::NEG_INFINITY, f32::INFINITY))
        } else {
            let (p, q) = ((d - REACH) / u, (d + REACH) / u);
            Some((p.min(q), p.max(q)))
        }
    };
    let ((x0, x1), (y0, y1)) = (span(d.x, along.x)?, span(d.y, along.y)?);
    let (lo, hi) = (x0.max(y0), x1.min(y1));
    (lo < hi).then_some((lo, hi))
}

/// Slides closer than this to either end of a blocked span count as clear of it.
const SLIDE_EPS: f32 = 1e-3;

/// Whether the slide `t` is blocked by the span `(lo, hi)`: inside it by more than
/// [`SLIDE_EPS`].
fn slide_in(t: f32, (lo, hi): (f32, f32)) -> bool {
    lo + SLIDE_EPS < t && t < hi - SLIDE_EPS
}

/// [`stack_spot`] as the slide along `along` from `at`.
#[cfg(test)]
fn stack_slide(placed: &[Pos2], at: Pos2, along: Vec2, slide: Slide) -> f32 {
    stack_slide_in(
        placed.iter().copied(),
        at,
        along,
        slide,
        &mut SlideScratch::default(),
    )
}

/// [`stack_slide`] among the tiles `placed`, working in `scratch`.
fn stack_slide_in(
    placed: impl IntoIterator<Item = Pos2>,
    at: Pos2,
    along: Vec2,
    slide: Slide,
    scratch: &mut SlideScratch,
) -> f32 {
    // For each placed tile, the open span of slides that would bring the tile onto it.
    let SlideScratch {
        blocked,
        spans,
        reach_to,
        ..
    } = scratch;
    blocked.clear();
    blocked.extend(
        placed
            .into_iter()
            .filter_map(|c| blocked_span(c, at, along)),
    );
    // (Nothing in the way: it stays put, which every slide allows.)
    if blocked.is_empty() {
        return 0.0;
    }
    const EPS: f32 = SLIDE_EPS;
    // `t` is blocked when it is inside some span by more than EPS. Sorted by start, with
    // the furthest end reached so far, that is one binary search per slide tried (so a pile
    // of k tiles costs k log k, not k²).
    spans.clear();
    spans.extend(blocked.iter().map(|&(lo, hi)| (lo + EPS, hi - EPS)));
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    reach_to.clear();
    reach_to.extend(spans.iter().scan(f32::NEG_INFINITY, |m, s| {
        *m = m.max(s.1);
        Some(*m)
    }));
    let free = |t: f32| {
        // The spans starting before `t`: is `t` short of where any of them ends?
        let n = spans.partition_point(|s| s.0 < t);
        n == 0 || reach_to[n - 1] <= t
    };
    let mut best: Option<f32> = None;
    for t in std::iter::once(0.0).chain(blocked.iter().flat_map(|&(lo, hi)| [lo, hi])) {
        let allowed = match slide {
            Slide::Either => true,
            Slide::Forward => t >= 0.0,
            Slide::Within(lo, hi) => t >= lo - EPS && t <= hi + EPS,
        };
        if !t.is_finite() || !allowed || !free(t) {
            continue;
        }
        let better = best
            .is_none_or(|b| t.abs() < b.abs() - EPS || ((t.abs() - b.abs()).abs() <= EPS && t > b));
        if better {
            best = Some(t);
        }
    }
    best.unwrap_or(0.0)
}

/// The end points where curves `a` and `b` join: one end point they share, or an end of
/// each tied by a coincidence. None when they don't join (a line tangent to a whole circle,
/// or to an arc away from its ends).
fn joint_of(
    doc: &Document,
    tied: &HashSet<(EntityId, EntityId)>,
    a: EntityId,
    b: EntityId,
) -> Option<(EntityId, EntityId)> {
    let (ea, eb) = (doc.get(a)?.kind.ends()?, doc.get(b)?.kind.ends()?);
    ea.into_iter()
        .flat_map(|pa| eb.into_iter().map(move |pb| (pa, pb)))
        .find(|&(pa, pb)| pa == pb || tied.contains(&(pa, pb)))
}

/// The parameter [`Shape::point_at`] takes for a fraction `g` (0..1) of the way along an
/// ellipse's or Bézier's parameter range.
fn curve_param(shape: &drift_core::Shape, g: f64) -> f64 {
    match *shape {
        drift_core::Shape::Ellipse { sweep, .. } => sweep * g,
        _ => g,
    }
}

/// The way an ellipse or Bézier runs at the fraction `g` of its parameter range, from its
/// start toward its end (world space, not unit length).
fn curve_velocity(shape: &drift_core::Shape, g: f64) -> DVec2 {
    match *shape {
        drift_core::Shape::Ellipse {
            major,
            minor,
            start,
            sweep,
            ..
        } => {
            let t = start + sweep * g;
            let n = major.perp().normalize_or_zero() * minor;
            (n * t.cos() - major * t.sin()) * sweep
        }
        drift_core::Shape::Bezier { p } => drift_core::shape::bezier_tangent(&p, g),
        _ => DVec2::ZERO,
    }
}

/// The centre of an arc, circle or ellipse, on screen.
fn centre_on_screen(shape: &drift_core::Shape, map: &ScreenMap) -> Option<Pos2> {
    match *shape {
        drift_core::Shape::Arc { center, .. }
        | drift_core::Shape::Circle { center, .. }
        | drift_core::Shape::Ellipse { center, .. } => Some(map.to_screen(center)),
        _ => None,
    }
}

/// A glyph spot on curve `e`, standing off the curve's outside: away from its own centre
/// (an arc's or ellipse's), else away from `away` (for a line, the centre of the arc it
/// joins), else above. A short way in from `near` (a joint at one of its ends) when given,
/// else at its middle. Stacks along the curve there.
///
/// The spot is always exactly on the curve. Lines, arcs and circles are worked out exactly;
/// for ellipses and Béziers only how far along the spot is comes from chords, as many as a
/// tolerance tied to the curve's size (not the zoom) takes, so the cost stays the same
/// however far in the view is.
fn curve_spot(
    doc: &Document,
    map: &ScreenMap,
    e: EntityId,
    near: Option<Pos2>,
    away: Option<Pos2>,
) -> Option<(Pos2, Vec2)> {
    use drift_core::Shape;
    let shape = doc.shape(e)?;
    let scale = map.camera.scale;
    // World to screen for a direction (screen y is down).
    let screen_dir = |v: DVec2| {
        let u = map.way(v);
        if u.length() > 1e-9 {
            u.normalized()
        } else {
            vec2(1.0, 0.0)
        }
    };
    // An ellipse's or Bézier's chords on screen, and their running lengths.
    let mut pts: Vec<Pos2> = Vec::new();
    let mut lens: Vec<f32> = Vec::new();
    let total = match shape {
        Shape::Point(_) => return None,
        Shape::Line { a, b } => (a.distance(b) * scale) as f32,
        Shape::Arc { radius, sweep, .. } => (radius * sweep * scale).abs() as f32,
        Shape::Circle { radius, .. } => (radius * std::f64::consts::TAU * scale).abs() as f32,
        Shape::Ellipse { .. } | Shape::Bezier { .. } => {
            // Only to find how far along the spot is: as many even steps of the parameter
            // as chords within a tolerance tied to the curve's size would take. The spot
            // itself is then put exactly on the curve (below).
            let b = shape.bounds();
            let tol = ((b.max - b.min).length() / 256.0).max(0.5 / scale.max(1e-9));
            let n = shape.flatten(tol.max(1e-9)).len().saturating_sub(1).max(1);
            pts = (0..=n)
                .map(|i| map.to_screen(shape.point_at(curve_param(&shape, i as f64 / n as f64))))
                .collect();
            lens.push(0.0);
            let mut run = 0.0_f32;
            for w in pts.windows(2) {
                run += w[0].distance(w[1]);
                lens.push(run);
            }
            run
        }
    };
    let (first, last) = match shape {
        Shape::Line { a, b } => (map.to_screen(a), map.to_screen(b)),
        Shape::Arc { sweep, .. } => (
            map.to_screen(shape.point_at(0.0)),
            map.to_screen(shape.point_at(sweep)),
        ),
        Shape::Circle { .. } => {
            let at = map.to_screen(shape.point_at(0.0));
            (at, at)
        }
        _ => (pts[0], pts[pts.len() - 1]),
    };
    // Length along the curve from its start to the spot.
    let at_len = match near {
        Some(j) => {
            // On a short curve a quarter of the way in, so the spot is still on the joint's
            // half and the two ends' symbols never start at the same middle.
            let into = (GLYPH_SIZE + 4.0).min(total * 0.25);
            if first.distance(j) <= last.distance(j) {
                into
            } else {
                total - into
            }
        }
        None => total * 0.5,
    };
    let f = if total > 1e-6 { at_len / total } else { 0.5 };
    // The spot, and the way the curve runs there (from its start to its end).
    let (spot, u) = match shape {
        Shape::Line { a, b } => (first + (last - first) * f, screen_dir(b - a)),
        Shape::Arc { start, sweep, .. } => {
            let t = sweep * f64::from(f);
            let run = DVec2::from_angle(start + t).perp() * sweep.signum();
            (map.to_screen(shape.point_at(t)), screen_dir(run))
        }
        Shape::Circle { .. } => {
            let t = std::f64::consts::TAU * f64::from(f);
            (
                map.to_screen(shape.point_at(t)),
                screen_dir(DVec2::from_angle(t).perp()),
            )
        }
        _ => {
            // The step the spot falls in, then the parameter there (the steps are even in
            // the parameter), and the point and direction at it on the curve itself.
            let i = lens
                .windows(2)
                .position(|w| w[1] >= at_len)
                .unwrap_or(pts.len() - 2);
            let seg = (lens[i + 1] - lens[i]).max(1e-6);
            let frac = ((at_len - lens[i]) / seg).clamp(0.0, 1.0);
            let n = (pts.len() - 1) as f64;
            let g = (i as f64 + f64::from(frac)) / n;
            let t = curve_param(&shape, g);
            let run = curve_velocity(&shape, g);
            let u = if run.length() > 1e-12 {
                screen_dir(run)
            } else {
                dir(pts[i], pts[i + 1])
            };
            (map.to_screen(shape.point_at(t)), u)
        }
    };
    let mut n = u.rot90();
    match centre_on_screen(&shape, map).or(away) {
        Some(c) if n.dot(spot - c) < 0.0 => n = -n,
        None if n.y > 0.0 => n = -n,
        _ => {}
    }
    Some((spot + n * GLYPH_OFF_LINE, u))
}

/// Push any glyph whose tile meets one of `keep_clear` (on-canvas controls such as transform
/// handles) along its stack direction, whichever way is shorter, until it clears them; where
/// it can, it also stays off the other glyphs. Every glyph on screen ends clear of the
/// controls. Glyphs clear of the controls stay where they are, and glyphs outside `visible`
/// (the canvas) are left alone.
///
/// Cost: one pass over the glyphs, then for each one on a control a short slide that looks
/// only at the glyphs near it (a grid of cells over those within a few tiles of the
/// controls), so a dense drawing doesn't cost n². A glyph pushed out past that zone may
/// land on a glyph beyond it.
pub fn push_glyphs_clear(glyphs: &mut [GlyphLayout], keep_clear: &[Rect], visible: Rect) {
    if keep_clear.is_empty() {
        return;
    }
    let meets = |a: &Rect, b: &Rect| a.expand(GLYPH_CLEARANCE).intersects(*b);
    let band = keep_clear
        .iter()
        .fold(Rect::NOTHING, |acc, r| acc.union(*r))
        .expand(GLYPH_CLEARANCE);
    let on_control = |r: &Rect| r.intersects(band) && keep_clear.iter().any(|h| meets(r, h));
    let movers: Vec<usize> = (0..glyphs.len())
        .filter(|&i| glyphs[i].rect.intersects(visible) && on_control(&glyphs[i].rect))
        .collect();
    if movers.is_empty() {
        return;
    }

    // The glyphs on screen near the controls, by grid cell, to find those near a rect
    // quickly.
    const CELL: f32 = GLYPH_SIZE * 2.0;
    // As many glyphs overlapping one as make a heap.
    const HEAPED: usize = 8;
    let zone = band.expand(4.0 * GLYPH_SIZE).intersect(visible);
    let cells_of = |r: Rect| {
        let r = r.expand(GLYPH_CLEARANCE);
        let (x0, y0) = (
            (r.min.x / CELL).floor() as i32,
            (r.min.y / CELL).floor() as i32,
        );
        let (x1, y1) = (
            (r.max.x / CELL).floor() as i32,
            (r.max.y / CELL).floor() as i32,
        );
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
    };
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, g) in glyphs.iter().enumerate() {
        if g.rect.intersects(zone) {
            for c in cells_of(g.rect) {
                grid.entry(c).or_default().push(i);
            }
        }
    }

    // How far along `d` the tile `r` must go to clear `o` (with the clearance).
    let past = |r: &Rect, o: &Rect, d: Vec2| -> f32 {
        let o = o.expand(GLYPH_CLEARANCE);
        let axis = |d: f32, lo: f32, hi: f32, olo: f32, ohi: f32| {
            if d > 1e-4 {
                (ohi - lo) / d
            } else if d < -1e-4 {
                (olo - hi) / d
            } else {
                f32::INFINITY
            }
        };
        let tx = axis(d.x, r.min.x, r.max.x, o.min.x, o.max.x);
        let ty = axis(d.y, r.min.y, r.max.y, o.min.y, o.max.y);
        tx.min(ty).max(0.0) + 0.01
    };
    // Slide `start` along `d` until nothing `blocking` meets it: how far, and where to. None
    // if it doesn't clear within the steps allowed.
    let slide = |start: Rect, d: Vec2, steps: usize, blocking: &dyn Fn(&Rect) -> Option<Rect>| {
        let (mut t, mut r) = (0.0, start);
        for _ in 0..steps {
            let Some(o) = blocking(&r) else {
                return Some((t, r));
            };
            let step = past(&r, &o, d);
            if !step.is_finite() {
                return None;
            }
            t += step;
            r = start.translate(d * t);
        }
        None
    };
    let shortest = |found: [Option<(f32, Rect)>; 2]| {
        found
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, r)| r)
    };

    for i in movers {
        let (start, along) = (glyphs[i].rect, glyphs[i].along);
        let handle_at = |r: &Rect| keep_clear.iter().find(|h| meets(r, h)).copied();
        // Clear of the controls and the other glyphs near it, when a short slide does it...
        let near = {
            let (glyphs, grid) = (&*glyphs, &grid);
            move |r: &Rect| {
                handle_at(r).or_else(|| {
                    cells_of(*r)
                        .filter_map(|c| grid.get(&c))
                        .flatten()
                        .filter(|&&j| j != i)
                        .map(|&j| glyphs[j].rect)
                        .find(|o| meets(r, o))
                })
            }
        };
        // (Not where glyphs already lie in a heap: no short slide gets clear of them.)
        let heaped = {
            let mut seen = std::collections::HashSet::new();
            cells_of(start)
                .filter_map(|c| grid.get(&c))
                .flatten()
                .filter(|&&j| j != i && meets(&start, &glyphs[j].rect) && seen.insert(j))
                .take(HEAPED)
                .count()
                >= HEAPED
        };
        let tidy = if heaped {
            None
        } else {
            shortest([along, -along].map(|d| slide(start, d, 24, &near)))
        };
        // ...else clear of the controls alone (a few steps at most: there are few of them).
        let to = tidy.or_else(|| {
            shortest([along, -along].map(|d| slide(start, d, 4 * keep_clear.len() + 4, &handle_at)))
        });
        let Some(to) = to else { continue };
        for c in cells_of(start) {
            if let Some(v) = grid.get_mut(&c) {
                v.retain(|&j| j != i);
            }
        }
        for c in cells_of(to) {
            grid.entry(c).or_default().push(i);
        }
        glyphs[i].rect = to;
    }
}

/// Draw a relation glyph: a small badge with a vector icon.
pub fn paint_glyph(
    painter: &egui::Painter,
    rect: Rect,
    kind: GlyphKind,
    state: AnnotationState,
    colors: &AnnotationColors,
) {
    let color = colors.color(state);
    // A tile with a hairline edge, so the icon reads on any drawing (solid as given; the
    // canvas's quiet look for unpicked glyphs fades it a little); framed in the state's
    // colour when hovered or picked.
    painter.rect_filled(rect, 4.0, colors.glyph_background);
    if state == AnnotationState::Normal {
        painter.rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0, color.gamma_multiply(0.35)),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, color), StrokeKind::Inside);
    }
    paint_glyph_icon(painter, rect, kind, color);
}

/// A relation's symbol alone, in `color`, sized for the tile `rect`: what [`paint_glyph`]
/// draws on its tile, for a button that adds the relation.
pub fn paint_glyph_icon(painter: &egui::Painter, rect: Rect, kind: GlyphKind, color: Color32) {
    // The icons were drawn for a 15 pt tile; they scale with it.
    let k = rect.width() / GLYPH_ICON_BASE;
    let c = rect.center();
    let s = Stroke::new(1.5, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([c + vec2(a.0, a.1) * k, c + vec2(b.0, b.1) * k], s);
    };
    match kind {
        GlyphKind::Horizontal => line((-4.5, 0.0), (4.5, 0.0)),
        GlyphKind::Vertical => line((0.0, -4.5), (0.0, 4.5)),
        GlyphKind::Parallel => {
            line((-4.0, 3.5), (-0.5, -3.5));
            line((0.5, 3.5), (4.0, -3.5));
        }
        GlyphKind::Perpendicular => {
            line((0.0, -4.5), (0.0, 3.5));
            line((-4.5, 3.5), (4.5, 3.5));
        }
        GlyphKind::Equal => {
            line((-4.0, -2.0), (4.0, -2.0));
            line((-4.0, 2.0), (4.0, 2.0));
        }
        GlyphKind::Fix => {
            line((0.0, -4.5), (0.0, 0.0));
            line((-4.5, 0.0), (4.5, 0.0));
            line((-3.0, 2.2), (3.0, 2.2));
            line((-1.5, 4.4), (1.5, 4.4));
        }
        GlyphKind::Coincident => {
            painter.circle_stroke(c, 3.5 * k, s);
            painter.circle_filled(c, 1.2 * k, color);
        }
        GlyphKind::Midpoint => {
            line((-5.0, 3.0), (5.0, 3.0));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(0.0, -3.5) * k,
                    c + vec2(3.2, 2.0) * k,
                    c + vec2(-3.2, 2.0) * k,
                ],
                color,
                Stroke::NONE,
            ));
        }
        GlyphKind::Tangent => {
            painter.circle_stroke(c + vec2(0.0, 1.2) * k, 3.3 * k, s);
            line((-5.0, -2.1), (5.0, -2.1));
        }
        GlyphKind::Concentric => {
            painter.circle_stroke(c, 4.6 * k, s);
            painter.circle_stroke(c, 2.0 * k, s);
        }
        GlyphKind::Coradial => {
            painter.circle_stroke(c, 4.6 * k, s);
            line((0.0, 0.0), (3.3, -3.3));
            painter.circle_filled(c, 1.1 * k, color);
        }
        GlyphKind::Collinear => {
            line((-5.0, 3.5), (-1.2, 0.8));
            line((1.2, -0.8), (5.0, -3.5));
        }
        GlyphKind::OnCurve => {
            let arc: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = (200.0 + 140.0 * i as f32 / 8.0).to_radians();
                    c + vec2(0.0, 5.5) * k + vec2(a.cos(), a.sin()) * 6.0 * k
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.circle_filled(c + vec2(0.0, -0.5) * k, 1.8 * k, color);
        }
        GlyphKind::Symmetric => {
            line((0.0, -5.0), (0.0, 5.0));
            line((-4.5, -2.5), (-4.5, 2.5));
            line((4.5, -2.5), (4.5, 2.5));
        }
        GlyphKind::Smooth => {
            // A crest, and its handles straight through the top of it.
            line((-5.0, -2.5), (5.0, -2.5));
            painter.circle_filled(c + vec2(-5.0, -2.5) * k, 1.5 * k, color);
            painter.circle_filled(c + vec2(5.0, -2.5) * k, 1.5 * k, color);
            let crest: Vec<Pos2> = (-4..=4)
                .map(|i| {
                    let x = 1.25 * i as f32;
                    c + vec2(x, -2.5 + 0.26 * x * x) * k
                })
                .collect();
            painter.add(egui::Shape::line(crest, s));
        }
        GlyphKind::Corner => {
            // Two sides running on to a dot where they meet, past a round.
            line((-5.0, 4.5), (-5.0, 0.0));
            line((0.0, -5.0), (4.5, -5.0));
            let arc: Vec<Pos2> = (0..=6)
                .map(|i| {
                    let a = (180.0 + 90.0 * i as f32 / 6.0).to_radians();
                    c + vec2(a.cos(), a.sin()) * 5.0 * k
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.circle_filled(c + vec2(-5.0, -5.0) * k, 1.6 * k, color);
        }
    }
}

/// A line's midpoint marker: a small triangle, filled when picked.
pub fn paint_midpoint_marker(painter: &egui::Painter, at: Pos2, color: Color32, filled: bool) {
    let pts = vec![
        at + vec2(0.0, -6.0),
        at + vec2(5.5, 4.0),
        at + vec2(-5.5, 4.0),
    ];
    if filled {
        painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.5, color)));
    }
}

/// The way a guide steers the segment being drawn, where it leaves no relation: the symbol
/// alone in the guide's colour, without the tile that says one will be added.
pub fn paint_steer(painter: &egui::Painter, at: Pos2, kind: GlyphKind, colors: &AnnotationColors) {
    let rect = Rect::from_center_size(at, Vec2::splat(GLYPH_SIZE));
    paint_glyph_icon(painter, rect, kind, colors.preview);
}

/// A small badge naming an automatic relation next to the cursor while drawing.
pub fn paint_auto_relation(
    painter: &egui::Painter,
    at: Pos2,
    kind: GlyphKind,
    colors: &AnnotationColors,
) {
    let rect = Rect::from_center_size(at, Vec2::splat(GLYPH_SIZE));
    paint_glyph(painter, rect, kind, AnnotationState::Preview, colors);
}

#[cfg(test)]
mod tests {
    /// A new gap's label sits on the arcs it measures, midway between them, not off to the
    /// right of their centre (#523): in the middle of the arc that turns less; round full
    /// circles still to the right.
    #[test]
    fn a_gap_between_arcs_is_labelled_on_the_shorter_arc() {
        let mut doc = Document::new();
        let c = doc.add_point(DVec2::new(10.0, 20.0));
        let mut arc = |r: f64, from: f64, to: f64| {
            let at = |deg: f64| DVec2::new(10.0, 20.0) + DVec2::from_angle(deg.to_radians()) * r;
            let (s, e) = (doc.add_point(at(from)), doc.add_point(at(to)));
            doc.add_arc(c, s, e).unwrap()
        };
        let (a, b) = (arc(40.0, 90.0, 180.0), arc(60.0, 80.0, 270.0));
        let gap = |a, b| Constraint::RadialGap { a, b, value: 20.0 };
        let want = DVec2::from_angle(135f64.to_radians()) * 50.0;
        for g in [gap(a, b), gap(b, a)] {
            assert!(default_offset(&doc, &g, 1.0).distance(want) < 1e-9);
        }
        let ring = [40.0, 60.0].map(|r| doc.add_circle(c, r).unwrap());
        let right = default_offset(&doc, &gap(ring[0], ring[1]), 1.0);
        assert!(right.distance(DVec2::new(50.0, 0.0)) < 1e-9);
    }

    #[test]
    fn dimensions_take_the_drawings_colour_or_the_canvas_default() {
        use drift_core::Rgb;
        // White on the dark canvas, charcoal on the light one; relation glyphs keep theirs.
        assert_eq!(
            AnnotationColors::drafting(true, None).normal,
            Color32::WHITE
        );
        let charcoal = AnnotationColors::drafting(false, None).normal;
        assert_eq!(charcoal, Color32::from_rgb(0x33, 0x36, 0x3a));
        assert_ne!(AnnotationColors::new(true).normal, Color32::WHITE);
        // A chosen colour shows on both canvases...
        let red = Some(Rgb([0xd0, 0x30, 0x30]));
        assert_eq!(
            AnnotationColors::drafting(true, red).normal,
            Color32::from_rgb(0xd0, 0x30, 0x30)
        );
        assert_eq!(
            AnnotationColors::drafting(false, red).normal,
            Color32::from_rgb(0xd0, 0x30, 0x30)
        );
        // ...unless it would vanish into one: black on the dark canvas falls back to white.
        let black = Some(Rgb([0, 0, 0]));
        assert_eq!(
            AnnotationColors::drafting(true, black).normal,
            Color32::WHITE
        );
        assert_eq!(
            AnnotationColors::drafting(false, black).normal,
            Color32::BLACK
        );
    }

    use super::*;

    #[test]
    fn radius_arrows_land_on_the_arc() {
        use std::f64::consts::FRAC_PI_2;
        let c = pos2(0.0, 0.0);
        let near = |a: Pos2, b: Pos2| (a - b).length() < 1e-3;
        let h = 10.0 / 2f32.sqrt();
        // A quarter arc from 0° to 90° (screen: right, then up).
        let quarter = Some((0.0, FRAC_PI_2));
        // Label beside the arc: the arrow points at it, the leader starts at the label.
        let label = pos2(20.0, -20.0);
        let (tip, from, text) = radius_leader(c, label, 10.0, quarter);
        assert!(near(tip, pos2(h, -h)) && near(from, label) && near(text, label));
        // Label across the centre from the arc (#115): the leader runs through the centre to
        // the arc, not to the empty side of its circle.
        let label = pos2(-20.0, 20.0);
        let (tip, from, text) = radius_leader(c, label, 10.0, quarter);
        assert!(near(tip, pos2(h, -h)), "{tip:?}");
        assert!(near(from, label) && near(text, label));
        // Label where neither way meets the arc: a radial leader through the nearer end, out
        // as far as the label, with the text on its end.
        let (tip, from, text) = radius_leader(c, pos2(40.0, 40.0), 10.0, quarter);
        assert!(near(tip, pos2(10.0, 0.0)), "{tip:?}");
        assert!(near(from, pos2(40.0, 0.0)) && near(text, from), "{from:?}");
        let (tip, from, _) = radius_leader(c, pos2(-40.0, -40.0), 10.0, quarter);
        assert!(near(tip, pos2(0.0, -10.0)), "{tip:?}");
        assert!(near(from, pos2(0.0, -40.0)), "{from:?}");
        // ...and clear of the arc when the label is close in.
        let (_, from, _) = radius_leader(c, pos2(5.0, 5.0), 10.0, quarter);
        assert!(near(from, pos2(10.0 + RELIEF_PT, 0.0)), "{from:?}");
        // Inside the arc the leader starts at the centre.
        let (tip, from, _) = radius_leader(c, pos2(3.0, -3.0), 10.0, quarter);
        assert!(near(tip, pos2(h, -h)) && near(from, c));
        // A circle points wherever the label is.
        let (tip, _, _) = radius_leader(c, pos2(-20.0, 20.0), 10.0, None);
        assert!(near(tip, pos2(-h, h)));
    }

    #[test]
    fn dimension_lines_stop_inside_closed_arrowheads() {
        let style = DimStyle {
            arrows: [ArrowStyle::Closed; 2],
            arrow_len: 10.0,
            ..DimStyle::default()
        };
        let (a, b) = (pos2(0.0, 0.0), pos2(100.0, 0.0));
        let u = vec2(1.0, 0.0);
        // Arrows inside the line, pointing out: both ends stop a pixel short of the bases.
        let line = into_head(vec![a, b], ArrowStyle::Closed, a, -u, false, &style);
        let line = into_head(line, ArrowStyle::Closed, b, u, false, &style);
        assert_eq!(line, vec![pos2(9.0, 0.0), pos2(91.0, 0.0)]);
        // A line running away from the head (to a label outside) keeps its end.
        assert_eq!(
            into_head(vec![a, b], ArrowStyle::Closed, a, u, false, &style),
            vec![a, b]
        );
        // A cut end, and other arrow styles, keep the line to the end.
        assert_eq!(
            into_head(vec![a, b], ArrowStyle::Closed, a, -u, true, &style),
            vec![a, b]
        );
        let open = DimStyle {
            arrows: [ArrowStyle::Open; 2],
            ..style
        };
        assert_eq!(
            into_head(vec![a, b], ArrowStyle::Open, a, -u, false, &open),
            vec![a, b]
        );
        // An arc's polyline is pulled back along its length, past its first short steps.
        let arc = vec![a, pos2(4.0, 0.0), pos2(8.0, 0.0), pos2(12.0, 0.0)];
        assert_eq!(
            into_head(arc, ArrowStyle::Closed, a, -u, false, &style),
            vec![pos2(9.0, 0.0), pos2(12.0, 0.0)]
        );
        // A line shorter than the pull-back is left out.
        assert!(
            into_head(
                vec![a, pos2(5.0, 0.0)],
                ArrowStyle::Closed,
                a,
                -u,
                false,
                &style
            )
            .is_empty()
        );
    }

    #[test]
    fn dimension_texts() {
        let e = EntityId(1);
        let mm = Units::default();
        let text = |c: Constraint| dimension_text(&c, &mm);
        let distance = |value| Constraint::Distance { a: e, b: e, value };
        assert_eq!(text(distance(42.0)), "42");
        // Round-off is not rounding.
        assert_eq!(text(distance(0.1 + 0.2)), "0.3");
        assert_eq!(text(distance(12.34567)), "~12.346");
        // What a solve leaves a hair off the shown number isn't rounding either (#486)...
        assert_eq!(text(distance(99.999_999_9)), "100");
        assert_eq!(text(distance(100.000_000_2)), "100");
        // ...but a value genuinely rounded to the label is, at any precision.
        assert_eq!(text(distance(100.0 / 3.0)), "~33.333");
        let fine = Units { decimals: 6, ..mm };
        assert_eq!(dimension_text(&distance(100.0 / 3.0), &fine), "~33.333333");
        assert_eq!(dimension_text(&distance(12.000_000_4), &fine), "~12");
        let angle = |degrees| Constraint::Angle {
            a: e,
            b: e,
            degrees,
        };
        assert_eq!(text(angle(89.999_999_99)), "90°");
        assert_eq!(text(angle(45.0 + 1e-10)), "45°");
        assert_eq!(text(angle(53.130_102)), "~53.13°");
        let arch = Units::architectural();
        assert_eq!(dimension_text(&distance(18.5 * 25.4), &arch), "1'-6 1/2\"");
        assert_eq!(dimension_text(&distance(100.0), &arch), "~3 15/16\"");
        assert_eq!(
            text(Constraint::Diameter {
                curve: e,
                value: 25.0
            }),
            "Ø25"
        );
        assert_eq!(
            text(Constraint::Radius {
                curve: e,
                value: 2.5
            }),
            "R2.5"
        );
        assert_eq!(
            text(Constraint::Angle {
                a: e,
                b: e,
                degrees: 30.0
            }),
            "30°"
        );
    }

    /// #486: dimensions that follow from others set exactly show no `~` once solved; one
    /// that is genuinely rounded still does.
    #[test]
    fn driven_dimensions_of_an_exact_shape_show_no_tilde() {
        let mut doc = Document::new();
        // A rough right triangle, drawn off the axes so the solve leaves round-off.
        let a = doc.add_point(DVec2::new(3.1, 1.7));
        let b = doc.add_point(DVec2::new(27.0, 21.0));
        let c = doc.add_point(DVec2::new(5.0, 43.0));
        let ab = doc.add_line(a, b).unwrap();
        let bc = doc.add_line(b, c).unwrap();
        let ca = doc.add_line(c, a).unwrap();
        doc.add_constraint(Constraint::Fix {
            point: a,
            at: DVec2::new(3.1, 1.7),
        })
        .unwrap();
        doc.add_constraint(Constraint::Perpendicular { a: ab, b: bc })
            .unwrap();
        doc.add_constraint(Constraint::Distance { a, b, value: 30.0 })
            .unwrap();
        doc.add_constraint(Constraint::Distance {
            a: b,
            b: c,
            value: 40.0,
        })
        .unwrap();
        drift_solver::solve(&mut doc, &drift_solver::SolveOptions::default());
        let driven = |doc: &mut Document, c: Constraint| {
            let id = doc.add_constraint(c).unwrap();
            doc.set_driven(id, true).unwrap();
            let c = *doc.constraint(id).unwrap();
            dimension_label(doc, Some(id), &c).plain()
        };
        // (Driven dimensions show what they measure, whatever value they were made with.)
        // The hypotenuse is 50, and the corner a right angle, however the solve rounded.
        let hyp = driven(
            &mut doc,
            Constraint::Distance {
                a: c,
                b: a,
                value: 1.0,
            },
        );
        assert!(hyp.contains("50") && !hyp.contains('~'), "{hyp}");
        let right = driven(
            &mut doc,
            Constraint::Angle {
                a: ab,
                b: bc,
                degrees: 10.0,
            },
        );
        assert!(right.contains("90°") && !right.contains('~'), "{right}");
        // The angle at a is atan(4/3) = 53.1301...°: rounded, so marked.
        let rounded = driven(
            &mut doc,
            Constraint::Angle {
                a: ab,
                b: ca,
                degrees: 10.0,
            },
        );
        assert!(rounded.contains('~'), "{rounded}");
    }

    /// #486, through the editor: set dimensions exactly (as typed in their box) and the
    /// dimensions that follow from them, driven or driving, show no `~`; a genuinely rounded
    /// one keeps it.
    #[test]
    fn setting_a_dimension_exactly_leaves_no_tilde_on_the_ones_it_drives() {
        use drift_edit::editor::Editor;
        let mut doc = Document::new();
        // A rough right triangle off the axes, and beside it a rough square corner whose
        // sides are equal: the solve after each typed value leaves round-off everywhere.
        let a = doc.add_point(DVec2::new(3.1, 1.7));
        let b = doc.add_point(DVec2::new(29.0, 19.0));
        let c = doc.add_point(DVec2::new(7.0, 47.0));
        let ab = doc.add_line(a, b).unwrap();
        let bc = doc.add_line(b, c).unwrap();
        let ca = doc.add_line(c, a).unwrap();
        doc.add_constraint(Constraint::Fix {
            point: a,
            at: DVec2::new(3.1, 1.7),
        })
        .unwrap();
        doc.add_constraint(Constraint::Perpendicular { a: ab, b: bc })
            .unwrap();
        let p = doc.add_point(DVec2::new(60.3, 2.9));
        let q = doc.add_point(DVec2::new(81.0, 9.0));
        let r = doc.add_point(DVec2::new(74.0, 31.0));
        let pq = doc.add_line(p, q).unwrap();
        let qr = doc.add_line(q, r).unwrap();
        doc.add_constraint(Constraint::Fix {
            point: p,
            at: DVec2::new(60.3, 2.9),
        })
        .unwrap();
        doc.add_constraint(Constraint::Perpendicular { a: pq, b: qr })
            .unwrap();
        doc.add_constraint(Constraint::Equal { a: pq, b: qr })
            .unwrap();
        let mut ed = Editor::new(doc);
        let driving = |ed: &mut Editor, a, b| {
            ed.add_dimension(Constraint::Distance { a, b, value: 1.0 }, None)
                .unwrap()
        };
        let width = driving(&mut ed, a, b);
        let height = driving(&mut ed, b, c);
        let side = driving(&mut ed, p, q);
        let driven = |ed: &mut Editor, c: Constraint| ed.add_driven_dimension(c, None).unwrap();
        let hyp = driven(
            &mut ed,
            Constraint::Distance {
                a: c,
                b: a,
                value: 1.0,
            },
        );
        let right = driven(
            &mut ed,
            Constraint::Angle {
                a: ab,
                b: bc,
                degrees: 1.0,
            },
        );
        let rounded = driven(
            &mut ed,
            Constraint::Angle {
                a: ab,
                b: ca,
                degrees: 1.0,
            },
        );
        let other_side = driven(
            &mut ed,
            Constraint::Distance {
                a: q,
                b: r,
                value: 1.0,
            },
        );
        // Typed exactly, one after another.
        ed.set_dimension_text(width, "30").unwrap();
        ed.set_dimension_text(height, "40").unwrap();
        ed.set_dimension_text(side, "25.4").unwrap();
        let label = |id| {
            let c = *ed.doc.constraint(id).unwrap();
            dimension_label(&ed.doc, Some(id), &c).plain()
        };
        for (id, shows) in [
            (width, "30"),
            (height, "40"),
            (hyp, "50"),
            (right, "90°"),
            (side, "25.4"),
            (other_side, "25.4"),
        ] {
            let text = label(id);
            assert!(text.contains(shows) && !text.contains('~'), "{text}");
        }
        // atan(4/3) = 53.1301...°: rounded, so still marked.
        assert!(label(rounded).contains('~'), "{}", label(rounded));
    }

    #[test]
    fn labels_carry_notes_tolerances_and_alternate_units() {
        use drift_core::{DimNote, LengthFormat};
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(25.0, 0.0));
        let c = doc.add_point(DVec2::new(0.0, 10.0));
        let circle = doc.add_circle(c, 3.0).unwrap();
        let len = doc
            .add_constraint(Constraint::Distance { a, b, value: 25.0 })
            .unwrap();
        let dia = doc
            .add_constraint(Constraint::Diameter {
                curve: circle,
                value: 6.0,
            })
            .unwrap();
        let label = |doc: &Document, id| {
            let c = *doc.constraint(id).unwrap();
            dimension_label(doc, Some(id), &c)
        };
        assert_eq!(label(&doc, len).plain(), "25");
        let note = |prefix: &str, suffix: &str, tolerance| DimNote {
            prefix: prefix.into(),
            suffix: suffix.into(),
            tolerance,
            ..Default::default()
        };
        doc.set_dim_note(dia, Some(note("4×", "THRU", Tolerance::None)));
        assert_eq!(label(&doc, dia).plain(), "4× Ø6 THRU");
        doc.set_dim_note(len, Some(note("", "", Tolerance::Symmetric(0.1))));
        assert_eq!(label(&doc, len).plain(), "25 ±0.1");
        doc.set_dim_note(len, Some(note("", "", Tolerance::Fit("H7".into()))));
        assert_eq!(label(&doc, len).plain(), "25 H7");
        doc.set_dim_note(
            len,
            Some(note(
                "",
                "",
                Tolerance::Deviation {
                    upper: 0.1,
                    lower: 0.05,
                },
            )),
        );
        let t = label(&doc, len);
        assert_eq!(t.before, "25");
        assert_eq!(t.stack, Some(("+0.1".into(), "−0.05".into())));
        doc.set_dim_note(
            len,
            Some(note(
                "",
                "",
                Tolerance::Limits {
                    upper: 0.2,
                    lower: 0.1,
                },
            )),
        );
        assert_eq!(label(&doc, len).stack, Some(("25.2".into(), "24.9".into())));
        // A line under the dimension line, and text in place of the value (no tolerance,
        // which is of the value).
        doc.set_dim_note(
            len,
            Some(DimNote {
                suffix: "TYP".into(),
                tolerance: Tolerance::Symmetric(0.1),
                below: "TO FACE OF STUD".into(),
                ..Default::default()
            }),
        );
        let t = label(&doc, len);
        assert_eq!(
            (t.plain().as_str(), t.below.as_str()),
            ("25 ±0.1 TYP", "TO FACE OF STUD")
        );
        doc.set_dim_note(
            len,
            Some(DimNote {
                text: "EQ".into(),
                tolerance: Tolerance::Symmetric(0.1),
                ..Default::default()
            }),
        );
        assert_eq!(label(&doc, len).plain(), "EQ");
        doc.set_dim_note(len, None);
        let mut style = doc.draft_style();
        style.alt_units = Some(LengthFormat::Inch);
        doc.set_draft_style(style);
        assert_eq!(label(&doc, len).plain(), "25 [0.984\"]");
        doc.set_driven(len, true).unwrap();
        assert_eq!(label(&doc, len).plain(), "(25 [0.984\"])");
    }

    #[test]
    fn dimension_lines_keep_clear_of_what_they_measure() {
        // Placed well clear: where it was put.
        assert_eq!(relieved(40.0, 100.0, 100.0), 40.0);
        assert_eq!(relieved(160.0, 100.0, 100.0), 160.0);
        // Dragged close (or onto the geometry): held off on its side.
        assert_eq!(relieved(95.0, 100.0, 100.0), 100.0 - RELIEF_PT);
        assert_eq!(relieved(104.0, 100.0, 100.0), 100.0 + RELIEF_PT);
        assert_eq!(relieved(100.0, 100.0, 100.0), 100.0 + RELIEF_PT);
        // Between two ends at different heights: off the nearer one, outside both.
        assert_eq!(relieved(105.0, 100.0, 140.0), 100.0 - RELIEF_PT);
        assert_eq!(relieved(130.0, 100.0, 140.0), 140.0 + RELIEF_PT);
    }

    #[test]
    fn anchors_follow_geometry() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::new(0.0, 0.0));
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let q = doc.add_point(DVec2::new(4.0, 6.0));
        let dist = Constraint::Distance { a, b, value: 10.0 };
        assert_eq!(dimension_anchor(&doc, &dist), Some(DVec2::new(5.0, 0.0)));
        let pl = Constraint::PointLineDistance {
            point: q,
            line,
            value: 6.0,
        };
        assert_eq!(dimension_anchor(&doc, &pl), Some(DVec2::new(4.0, 3.0)));
        // Default offset for a horizontal line's length is straight up (left normal).
        let off = default_offset(&doc, &dist, 2.0);
        assert!(off.x.abs() < 1e-12 && off.y > 0.0);
    }

    /// What a horizontal dimension from (100, 0) to (300, 0), or a radius or a diameter
    /// across it, draws with `arrows`.
    fn drawn(arrows: [ArrowStyle; 2], shape: Option<DimShape>) -> (Vec<Recorded>, DimStyle) {
        let style = DimStyle {
            arrows,
            arrow_len: 12.0,
            ..DimStyle::default()
        };
        let (a, b) = (pos2(100.0, 0.0), pos2(300.0, 0.0));
        let dim = DimLayout {
            id: None,
            property: None,
            constraint: Constraint::Distance {
                a: EntityId(0),
                b: EntityId(0),
                value: 200.0,
            },
            label: Default::default(),
            text_pos: pos2(200.0, 0.0),
            handle: pos2(200.0, 0.0),
            text_size: vec2(10.0, 8.0),
            pushed: None,
            bar: false,
            text_rect: Rect::from_center_size(pos2(200.0, 0.0), vec2(10.0, 8.0)),
            angle: 0.0,
            shape: shape.unwrap_or(DimShape::Linear {
                p: [a, b],
                d: [a, b],
                start: [0.0; 2],
                ends: [None; 2],
            }),
            driven: false,
            cut: [false; 2],
            style,
            chain: None,
            off_line: None,
        };
        let painter = painter();
        let rec = Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        paint_dimension(&rec, &dim, AnnotationState::Normal, &colors);
        (rec.take(), style)
    }

    #[test]
    fn a_heavy_tick_is_drawn_at_45_degrees_at_both_ends() {
        let (rec, style) = drawn([ArrowStyle::HeavyTick; 2], None);
        let bars: Vec<&Vec<Pos2>> = rec
            .iter()
            .filter_map(|r| match r {
                Recorded::Polygon(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 2, "{rec:?}");
        for (bar, x) in bars.into_iter().zip([100.0, 300.0]) {
            assert_eq!(bar.len(), 4);
            let middle = bar.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / 4.0;
            assert!((middle - vec2(x, 0.0)).length() < 1e-3, "{middle:?}");
            let (one, two) = (bar[1] - bar[0], bar[2] - bar[1]);
            let (long, wide) = if one.length() > two.length() {
                (one, two)
            } else {
                (two, one)
            };
            assert!((long.length() - style.arrow_len).abs() < 1e-3);
            assert!((long.x.abs() - long.y.abs()).abs() < 1e-3, "{long:?}");
            assert!(wide.length() > 1.0);
        }
        // Nothing of it is a line (the page prints every one thin): only the dimension line
        // itself, which runs to both ends.
        let lines: Vec<&Vec<Pos2>> = rec
            .iter()
            .filter_map(|r| match r {
                Recorded::Line(p, _) => Some(p),
                _ => None,
            })
            .collect();
        assert!(lines.iter().all(|l| l.iter().all(|p| p.y == 0.0)));
        assert!(lines.contains(&&vec![pos2(100.0, 0.0), pos2(300.0, 0.0)]));
    }

    #[test]
    fn a_dimension_takes_a_different_head_at_its_second_end() {
        // The style's one arrow is both, until the second end has its own.
        let mut draft = DraftStyle {
            arrow: ArrowStyle::Tick,
            ..DraftStyle::iso()
        };
        let of = |d: &DraftStyle| DimStyle::sized(d, Sizing::Paper).arrows;
        assert_eq!(of(&draft), [ArrowStyle::Tick; 2]);
        draft.arrow_far = Some(ArrowStyle::OpenDot);
        let heads = [ArrowStyle::Tick, ArrowStyle::OpenDot];
        assert_eq!(of(&draft), heads);
        let ring = dot_radius(12.0);
        for shape in [
            None,
            Some(DimShape::Diameter {
                ends: [pos2(100.0, 0.0), pos2(300.0, 0.0)],
            }),
        ] {
            let (rec, _) = drawn(heads, shape);
            let lines: Vec<&Vec<Pos2>> = rec
                .iter()
                .filter_map(|r| match r {
                    Recorded::Line(p, _) => Some(p),
                    _ => None,
                })
                .collect();
            // The tick across the first end, a ring round the second.
            assert!(
                lines.iter().any(|l| l.len() == 2
                    && l[0].y != l[1].y
                    && (l[0] + (l[1] - l[0]) * 0.5).distance(pos2(100.0, 0.0)) < 1e-3),
                "{lines:?}"
            );
            let rings: Vec<_> = lines.iter().filter(|l| l.len() > 10).collect();
            assert_eq!(rings.len(), 1);
            for p in rings[0].iter() {
                assert!((p.distance(pos2(300.0, 0.0)) - ring).abs() < 1e-3);
            }
            // The line stops at the ring's edge.
            assert!(
                lines.contains(&&vec![pos2(100.0, 0.0), pos2(300.0 - ring, 0.0)]),
                "{lines:?}"
            );
        }
        // A radius has one end, with the first head.
        let radius = DimShape::Radius {
            center: pos2(100.0, 0.0),
            tip: pos2(300.0, 0.0),
            from: pos2(100.0, 0.0),
        };
        let (rec, _) = drawn(heads, Some(radius));
        let lines = rec.iter().filter_map(|r| match r {
            Recorded::Line(p, _) => Some(p.len()),
            _ => None,
        });
        assert!(lines.clone().all(|n| n == 2), "no ring");
        assert_eq!(lines.count(), 2, "its line and one tick: {rec:?}");
    }

    #[test]
    fn numbers_sit_mid_line_or_just_outside_a_tight_one() {
        // Text in the line, with arrowheads.
        let style = DimStyle {
            text_at: DimTextAt::Horizontal,
            arrows: [ArrowStyle::Closed; 2],
            ..DimStyle::default()
        };
        let a = style.arrow_len;
        // Room to spare: near the middle is the middle; well off it stays where it was put.
        assert!((settle_label(95.0, 200.0, 20.0, &style) - (100.0)).abs() < 1e-3);
        assert!((settle_label(40.0, 200.0, 20.0, &style) - (40.0)).abs() < 1e-3);
        // Placed outside the extension lines: left alone.
        assert!((settle_label(-30.0, 200.0, 20.0, &style) - (-30.0)).abs() < 1e-3);
        assert!((settle_label(260.0, 200.0, 20.0, &style) - (260.0)).abs() < 1e-3);
        // Too tight for the text and its arrows: just outside, on the nearer side (after
        // the far end when it was in the middle).
        let len = 40.0 + a;
        assert!((settle_label(len / 2.0, len, 20.0, &style) - (len + 24.0)).abs() < 1e-3);
        assert!((settle_label(3.0, len, 20.0, &style) - (-24.0)).abs() < 1e-3);
        // Shorter than its arrows, which then point in from outside: clear of them too.
        let len = 2.0 * a;
        assert!((settle_label(a, len, 20.0, &style) - (len + 24.0 + a)).abs() < 1e-3);
        // Text above the line only has to fit between the extension lines.
        let iso = DimStyle {
            text_at: DimTextAt::Above,
            ..style
        };
        let len = 44.0 + a;
        assert!((settle_label(len / 2.0 + 2.0, len, 20.0, &iso) - (len / 2.0)).abs() < 1e-3);
    }

    /// A painter for laying out text, on a context that never draws.
    fn painter() -> egui::Painter {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
        )
    }

    /// The extension lines a dimension draws: the lines running across its dimension line
    /// (on screen), each as (its start, its end past the dimension line).
    fn extension_lines(painter: &egui::Painter, dim: &DimLayout) -> Vec<[Pos2; 2]> {
        let DimShape::Linear { d, .. } = &dim.shape else {
            panic!("not linear");
        };
        let along = dir(d[0], d[1]);
        let pen = Recorder::new(painter);
        paint_dimension(
            &pen,
            dim,
            AnnotationState::Normal,
            &AnnotationColors::new(true),
        );
        pen.take()
            .into_iter()
            .filter_map(|r| match r {
                Recorded::Line(pts, _) if pts.len() == 2 => {
                    let v = pts[1] - pts[0];
                    // Square to the dimension line, and not an arrowhead.
                    (v.length() > 8.0 && v.normalized().dot(along).abs() < 1e-3)
                        .then(|| [pts[0], pts[1]])
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn extension_lines_start_past_the_geometry_they_run_along() {
        // Two upright lines of different lengths, dimensioned between their bottom ends with
        // the dimension line above both: each extension line starts a gap above its own
        // line's top, not at the bottom (as drafted by hand, and as Revit does).
        let painter = painter();
        let mut doc = Document::new();
        let a0 = doc.add_point(DVec2::new(0.0, 0.0));
        let a_mid = doc.add_point(DVec2::new(0.0, 50.0));
        let a1 = doc.add_point(DVec2::new(0.0, 100.0));
        // The left one in two pieces, end to end.
        let left = doc.add_line(a0, a_mid).unwrap();
        doc.add_line(a_mid, a1).unwrap();
        let b0 = doc.add_point(DVec2::new(40.0, 0.0));
        let b1 = doc.add_point(DVec2::new(40.0, 60.0));
        doc.add_line(b0, b1).unwrap();
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::new(20.0, 60.0),
                scale: 2.0,
            },
        };
        let gap = DimStyle::default().gap;
        let s = |x: f64, y: f64| map.to_screen(DVec2::new(x, y));
        let near = |a: Pos2, b: Pos2| a.distance(b) < 0.01;
        let check = |c: Constraint, label: DVec2, starts: [Pos2; 2]| {
            let id = doc.constraints().find(|(_, k)| **k == c).map(|(id, _)| id);
            let dim = layout_dimension(
                &painter,
                &doc,
                id,
                &c,
                Some(label),
                &AnnoSpace::screen(&map, 1.0),
            )
            .unwrap();
            let lines = extension_lines(&painter, &dim);
            assert_eq!(lines.len(), 2, "{c:?}: {lines:?}");
            for (line, start) in lines.iter().zip(starts) {
                assert!(
                    near(line[0], start),
                    "{c:?}: {line:?} should start at {start:?}"
                );
            }
        };
        let value = 40.0;
        // Above: past the tops (the left one past both its pieces).
        let up = DVec2::new(0.0, 130.0);
        let past_tops = [
            s(0.0, 100.0) - vec2(0.0, gap),
            s(40.0, 60.0) - vec2(0.0, gap),
        ];
        check(
            Constraint::HorizontalDistance {
                a: a0,
                b: b0,
                value,
            },
            up,
            past_tops,
        );
        check(
            Constraint::Distance {
                a: a0,
                b: b0,
                value,
            },
            up,
            past_tops,
        );
        // Picked at the tops instead: the same.
        let tops = Constraint::HorizontalDistance {
            a: a1,
            b: b1,
            value,
        };
        check(tops, DVec2::new(0.0, 50.0), past_tops);
        // Below: the lines run away from the dimension line, so from the picked points.
        let bottoms = [s(0.0, 0.0) + vec2(0.0, gap), s(40.0, 0.0) + vec2(0.0, gap)];
        let down = DVec2::new(0.0, -30.0);
        check(
            Constraint::HorizontalDistance {
                a: a0,
                b: b0,
                value,
            },
            down,
            bottoms,
        );
        // Point to line: past the tops from the point and from the foot on the line.
        let pl = Constraint::PointLineDistance {
            point: b0,
            line: left,
            value,
        };
        check(pl, up, [past_tops[1], past_tops[0]]);

        // Set by hand: where it was put, from the measured point toward the dimension line.
        let mut doc2 = doc.clone();
        let h = doc2
            .add_constraint(Constraint::HorizontalDistance {
                a: a0,
                b: b0,
                value,
            })
            .unwrap();
        doc2.set_extension_start(h, 0, Some(30.0)).unwrap();
        let c = *doc2.constraint(h).unwrap();
        let dim = layout_dimension(
            &painter,
            &doc2,
            Some(h),
            &c,
            Some(up),
            &AnnoSpace::screen(&map, 1.0),
        )
        .unwrap();
        let lines = extension_lines(&painter, &dim);
        assert!(near(lines[0][0], s(0.0, 30.0)), "{lines:?}");
        assert!(near(lines[1][0], past_tops[1]), "{lines:?}");
        // It keeps its distance when the geometry moves.
        doc2.set_point(a0, DVec2::new(-5.0, 10.0)).unwrap();
        let c = *doc2.constraint(h).unwrap();
        let dim = layout_dimension(
            &painter,
            &doc2,
            Some(h),
            &c,
            Some(up),
            &AnnoSpace::screen(&map, 1.0),
        )
        .unwrap();
        let lines = extension_lines(&painter, &dim);
        assert!(near(lines[0][0], s(-5.0, 40.0)), "{lines:?}");
    }

    /// `n` glyphs piled at random over `area`, stacking every way, and the eight handle
    /// squares (12 pt) of a box over the middle of it.
    fn glyph_pile(n: usize, area: Rect) -> (Vec<GlyphLayout>, Vec<Rect>) {
        let mut seed = 0x2545_f491_u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let glyphs = (0..n)
            .map(|i| {
                let at = pos2(
                    area.min.x + next() * area.width(),
                    area.min.y + next() * area.height(),
                );
                let turn = next() * TAU32;
                GlyphLayout {
                    id: ConstraintId(i as u32),
                    kind: GlyphKind::Horizontal,
                    rect: Rect::from_center_size(at, Vec2::splat(GLYPH_SIZE)),
                    along: vec2(turn.cos(), turn.sin()),
                }
            })
            .collect();
        let frame = Rect::from_center_size(area.center(), area.size() * 0.5);
        let handles = [0.0, 0.5, 1.0]
            .into_iter()
            .flat_map(|y| [0.0, 0.5, 1.0].map(|x| (x, y)))
            .filter(|&(x, y)| (x, y) != (0.5, 0.5))
            .map(|(x, y)| {
                let at = frame.min + frame.size() * vec2(x, y);
                Rect::from_center_size(at, Vec2::splat(12.0))
            })
            .collect();
        (glyphs, handles)
    }

    #[test]
    fn a_dense_pile_of_glyphs_ends_clear_of_the_handles() {
        // Zoomed out on a busy drawing: thousands of glyphs on and around the handles.
        for (n, w, h) in [(5_000, 300.0, 200.0), (20_000, 400.0, 300.0)] {
            let area = Rect::from_min_size(pos2(100.0, 100.0), vec2(w, h));
            let (mut glyphs, handles) = glyph_pile(n, area);
            let before = glyphs.clone();
            let on = |g: &GlyphLayout| handles.iter().any(|r| g.rect.intersects(*r));
            assert!(
                glyphs.iter().filter(|g| on(g)).count() > 100,
                "{n}: a real pile"
            );
            push_glyphs_clear(&mut glyphs, &handles, Rect::EVERYTHING);
            for (g, was) in glyphs.iter().zip(&before) {
                assert!(
                    !on(g),
                    "{n}: glyph {} still on a handle at {:?}",
                    g.id,
                    g.rect
                );
                // Glyphs clear of the handles (and the clearance) stay; pushed ones moved
                // only along their stack direction.
                let d = g.rect.center() - was.rect.center();
                let near = |g: &GlyphLayout| {
                    handles
                        .iter()
                        .any(|r| g.rect.expand(GLYPH_CLEARANCE).intersects(*r))
                };
                if near(was) {
                    assert!((d.x * g.along.y - d.y * g.along.x).abs() < 1e-2, "{d:?}");
                } else {
                    assert_eq!(g.rect, was.rect);
                }
            }
        }
    }

    #[test]
    fn glyphs_off_the_canvas_are_left_alone() {
        let area = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        let (mut glyphs, handles) = glyph_pile(2_000, area);
        let before = glyphs.clone();
        // A canvas that ends left of the box's middle.
        let visible = Rect::from_min_max(pos2(-1000.0, -1000.0), pos2(250.0, 1000.0));
        push_glyphs_clear(&mut glyphs, &handles, visible);
        for (g, was) in glyphs.iter().zip(&before) {
            if !was.rect.intersects(visible) {
                assert_eq!(g.rect, was.rect);
            } else {
                assert!(!handles.iter().any(|r| g.rect.intersects(*r)));
            }
        }
    }

    /// The cost of keeping a big pile of glyphs off the handles (a perf baseline: run with
    /// `cargo test -p drift-app --release -- --ignored glyph_push_baseline --nocapture`).
    #[test]
    #[ignore]
    fn glyph_push_baseline() {
        for (n, w, h) in [
            (5_000, 1600.0, 900.0),
            (5_000, 300.0, 200.0),
            (20_000, 400.0, 300.0),
        ] {
            let area = Rect::from_min_size(pos2(100.0, 100.0), vec2(w, h));
            let (glyphs, handles) = glyph_pile(n, area);
            let on = glyphs
                .iter()
                .filter(|g| handles.iter().any(|r| g.rect.intersects(*r)))
                .count();
            let runs = 20;
            let t = std::time::Instant::now();
            for _ in 0..runs {
                let mut g = glyphs.clone();
                push_glyphs_clear(&mut g, &handles, Rect::EVERYTHING);
                std::hint::black_box(&g);
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / runs as f64;
            eprintln!("{n} glyphs over {w}x{h} pt, {on} on handles: {ms:.3} ms a push");
        }
    }

    /// A view of the world around the origin at `scale` points per mm.
    fn view_at(scale: f64) -> ScreenMap {
        ScreenMap {
            rect: Rect::from_center_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale,
            },
        }
    }

    /// A slot zoomed out so its straight sides are 60 pt long: each side's horizontal
    /// symbol and its two tangency symbols (in from each joint) are within a tile of each
    /// other along it, yet none overlaps another, and each tangency symbol stands on the
    /// outside of the bend.
    #[test]
    fn a_short_slot_side_keeps_its_symbols_apart_and_outside() {
        let mut doc = Document::new();
        let v = DVec2::new;
        let (l, r) = (30.0, 10.0);
        let [tl, tr, br, bl] = [
            v(-l / 2.0, r),
            v(l / 2.0, r),
            v(l / 2.0, -r),
            v(-l / 2.0, -r),
        ]
        .map(|p| doc.add_point(p));
        let (cl, cr) = (
            doc.add_point(v(-l / 2.0, 0.0)),
            doc.add_point(v(l / 2.0, 0.0)),
        );
        let top = doc.add_line(tl, tr).unwrap();
        let bottom = doc.add_line(br, bl).unwrap();
        let right = doc.add_arc(cr, br, tr).unwrap();
        let left = doc.add_arc(cl, tl, bl).unwrap();
        for line in [top, bottom] {
            doc.add_constraint(Constraint::Horizontal { line }).unwrap();
        }
        let mut tangents = Vec::new();
        for (a, b) in [(top, right), (top, left), (bottom, right), (bottom, left)] {
            tangents.push((
                doc.add_constraint(Constraint::Tangent { a, b }).unwrap(),
                a,
                b,
            ));
        }
        let map = view_at(2.0);
        let glyphs = layout_glyphs(&doc, &map);
        assert_eq!(glyphs.len(), 2 + 2 * 4);
        for (i, g) in glyphs.iter().enumerate() {
            for h in &glyphs[i + 1..] {
                assert!(
                    !g.rect.intersects(h.rect),
                    "{:?} {:?} meets {:?} {:?}",
                    g.kind,
                    g.rect,
                    h.kind,
                    h.rect
                );
            }
        }
        let s = |id: EntityId| map.to_screen(doc.point(id).unwrap());
        for (id, line, arc) in tangents {
            let pair: Vec<Pos2> = glyphs
                .iter()
                .filter(|g| g.id == id)
                .map(|g| g.rect.center())
                .collect();
            let centre = s(if arc == right { cr } else { cl });
            let radius = (r * map.camera.scale) as f32;
            // The line's (the first) on the far side of the line from the arc's centre.
            let (on_line, on_arc) = (pair[0], pair[1]);
            let through = s(if line == top { tl } else { bl }).y;
            assert!(
                (on_line.y - through) * (centre.y - through) < 0.0,
                "{on_line:?} beside the line at y {through}, centre {centre:?}"
            );
            assert!(
                on_arc.distance(centre) > radius,
                "{on_arc:?} outside the arc about {centre:?}"
            );
        }
    }

    /// A line tangent to an arc at the arc's middle, ending near (but not at) one of the
    /// arc's ends: zoomed out until those ends are a few points apart, the curves still
    /// don't join, so the arc's tangency symbol stays by its middle.
    #[test]
    fn a_tangency_marks_a_joint_only_where_the_curves_join() {
        let mut doc = Document::new();
        let v = DVec2::new;
        let (r, half) = (60.0_f64, 0.5_f64);
        let c = doc.add_point(v(0.0, 0.0));
        let up = std::f64::consts::FRAC_PI_2;
        let s0 = doc.add_point(DVec2::from_angle(up - half) * r);
        let s1 = doc.add_point(DVec2::from_angle(up + half) * r);
        let arc = doc.add_arc(c, s0, s1).unwrap();
        let (l0, l1) = (
            doc.add_point(v(-100.0, r)),
            doc.add_point(v(r * half.sin(), r)),
        );
        let line = doc.add_line(l0, l1).unwrap();
        let tangent = doc
            .add_constraint(Constraint::Tangent { a: line, b: arc })
            .unwrap();
        let map = view_at(2.0);
        let near = map
            .to_screen(doc.point(l1).unwrap())
            .distance(map.to_screen(doc.point(s0).unwrap()));
        assert!(near < GLYPH_SIZE, "the case is real: ends {near} pt apart");
        let glyphs = layout_glyphs(&doc, &map);
        let on_arc = glyphs
            .iter()
            .filter(|g| g.id == tangent)
            .nth(1)
            .unwrap()
            .rect
            .center();
        let apex = map.to_screen(v(0.0, r));
        assert!(
            (on_arc.x - apex.x).abs() < GLYPH_SIZE / 2.0 && on_arc.y < apex.y,
            "{on_arc:?} by the arc's middle {apex:?}"
        );
    }

    /// Glyphs sharing a spot on a curve stack either way from it, nearest first; beside a
    /// point, only forward.
    #[test]
    fn stacked_glyphs_take_the_nearest_free_place() {
        let at = pos2(100.0, 100.0);
        let step = GLYPH_SIZE + 2.0;
        let mut placed = Vec::new();
        for _ in 0..3 {
            let c = stack_spot(&placed, at, vec2(1.0, 0.0), Slide::Either);
            placed.push(c);
        }
        assert_eq!(placed, [at, at + vec2(step, 0.0), at - vec2(step, 0.0)]);
        let mut placed = Vec::new();
        for _ in 0..3 {
            let c = stack_spot(&placed, at, vec2(1.0, 0.0), Slide::Forward);
            placed.push(c);
        }
        assert_eq!(
            placed,
            [at, at + vec2(step, 0.0), at + vec2(2.0 * step, 0.0)]
        );
        // A glyph a little way off one already placed slides the short way clear of it.
        let c = stack_spot(&[at], at + vec2(-8.0, 0.0), vec2(1.0, 0.0), Slide::Either);
        assert_eq!(c, at - vec2(step, 0.0));
        // One way only: the long way round when the short way is the wrong way.
        let off = at + vec2(8.0, 0.0);
        let c = stack_spot(
            &[at],
            off,
            vec2(1.0, 0.0),
            Slide::Within(f32::NEG_INFINITY, 0.0),
        );
        assert_eq!(c, at - vec2(step, 0.0));
        let c = stack_spot(&[at], at - vec2(8.0, 0.0), vec2(1.0, 0.0), Slide::Forward);
        assert_eq!(c, at + vec2(step, 0.0));
    }

    /// Zoomed in until a Bézier and an elliptical arc are thousands of points across, the
    /// tangency symbols on them, in from each joint, still stand exactly their usual way off
    /// the curve itself (not off a chord that cuts inside it).
    #[test]
    fn symbols_on_a_big_ellipse_or_bezier_stand_off_the_curve_itself() {
        let v = DVec2::new;
        let mut doc = Document::new();
        let [a, c1, c2, b] = [v(-50.0, 0.0), v(-30.0, 70.0), v(45.0, 40.0), v(50.0, -10.0)]
            .map(|p| doc.add_point(p));
        let bez = doc.add_bezier(a, c1, c2, b).unwrap();
        // Lines tangent at the Bézier's two ends (sharing them).
        let l0 = doc.add_point(v(-70.0, -70.0));
        let at_start = doc.add_line(l0, a).unwrap();
        let l1 = doc.add_point(v(60.0, -70.0));
        let at_end = doc.add_line(b, l1).unwrap();
        let (c, maj, min) = (
            doc.add_point(v(0.0, -150.0)),
            doc.add_point(v(80.0, -150.0)),
            doc.add_point(v(0.0, -120.0)),
        );
        let (e0, e1) = (
            doc.add_point(v(80.0, -150.0)),
            doc.add_point(v(-80.0, -150.0)),
        );
        let ell = doc.add_ellipse_arc(c, maj, min, e0, e1).unwrap();
        let g = doc.add_point(v(80.0, -250.0));
        let up = doc.add_line(g, e0).unwrap();
        let mut checks = Vec::new();
        for (curve, line) in [(bez, at_start), (bez, at_end), (ell, up)] {
            let id = doc
                .add_constraint(Constraint::Tangent { a: line, b: curve })
                .unwrap();
            checks.push((id, curve));
        }
        let map = view_at(50.0);
        let glyphs = layout_glyphs(&doc, &map);
        for (id, curve) in checks {
            let shape = doc.shape(curve).unwrap();
            let on = glyphs
                .iter()
                .filter(|g| g.id == id)
                .nth(1)
                .unwrap()
                .rect
                .center();
            // The nearest point of the curve on screen, from a dense sampling of it.
            let n = 200_000;
            let near = (0..=n)
                .map(|i| {
                    let g = f64::from(i) / f64::from(n);
                    map.to_screen(shape.point_at(curve_param(&shape, g)))
                })
                .map(|q| q.distance(on))
                .fold(f32::INFINITY, f32::min);
            assert!(
                (near - GLYPH_OFF_LINE).abs() < 0.5,
                "{curve:?}: symbol {near} pt off the curve, not {GLYPH_OFF_LINE}"
            );
        }
    }

    /// Each tangency symbol stays by the joint it marks, however crowded the curve, and no
    /// two symbols meet (unless the slot is smaller than they are): on a slot's top side
    /// with Horizontal and Equal by its middle (where the short way round for the right
    /// joint's symbol is toward the left joint), and on slots so small that every symbol on
    /// a side starts at its middle, the bottom side running right to left and the arcs only
    /// a few points across. Where the sides have room for their symbols end to end, every
    /// symbol stays by the slot.
    #[test]
    fn a_tangency_symbol_stays_by_its_own_joint() {
        for scale in [2.0, 1.0, 0.6] {
            let mut doc = Document::new();
            let v = DVec2::new;
            let (l, r) = (30.0, 10.0);
            let [tl, tr, br, bl] = [
                v(-l / 2.0, r),
                v(l / 2.0, r),
                v(l / 2.0, -r),
                v(-l / 2.0, -r),
            ]
            .map(|p| doc.add_point(p));
            let (cl, cr) = (
                doc.add_point(v(-l / 2.0, 0.0)),
                doc.add_point(v(l / 2.0, 0.0)),
            );
            let top = doc.add_line(tl, tr).unwrap();
            let bottom = doc.add_line(br, bl).unwrap();
            let right = doc.add_arc(cr, br, tr).unwrap();
            let left = doc.add_arc(cl, tl, bl).unwrap();
            doc.add_constraint(Constraint::Horizontal { line: top })
                .unwrap();
            doc.add_constraint(Constraint::Equal { a: top, b: bottom })
                .unwrap();
            // Each tangency with the joint it marks, and the far ends of its two curves.
            let mut tangents = Vec::new();
            for (a, b, joint, line_far, arc_far) in [
                (top, right, tr, tl, br),
                (top, left, tl, tr, bl),
                (bottom, right, br, bl, tr),
                (bottom, left, bl, br, tl),
            ] {
                let id = doc.add_constraint(Constraint::Tangent { a, b }).unwrap();
                tangents.push((id, joint, line_far, arc_far));
            }
            let map = view_at(scale);
            let glyphs = layout_glyphs(&doc, &map);
            // No two symbols meet, whichever curves they are on (a line's symbol pushed past
            // its end must not land on the arc's), while the slot is still bigger than its
            // symbols: at 0.6 it is less than two symbols across and they may heap.
            let heaps = scale < 1.0;
            for (i, g) in glyphs.iter().enumerate().filter(|_| !heaps) {
                for h in &glyphs[i + 1..] {
                    assert!(
                        !g.rect.intersects(h.rect),
                        "at {scale}: {:?} {:?} meets {:?} {:?}",
                        g.kind,
                        g.rect.center(),
                        h.kind,
                        h.rect.center()
                    );
                }
            }
            let s = |id: EntityId| map.to_screen(doc.point(id).unwrap());
            // Where the sides have room for their symbols packed end to end, none strays
            // more than its usual offset outside the slot.
            if scale >= 2.0 {
                let slot = Rect::from_two_pos(s(tl), s(br))
                    .expand2(vec2((r * scale) as f32, 0.0))
                    .expand(GLYPH_OFF_LINE + 0.5);
                for g in &glyphs {
                    assert!(
                        slot.contains(g.rect.center()),
                        "at {scale}: {:?} {:?} strays outside {slot:?}",
                        g.kind,
                        g.rect.center()
                    );
                }
            }
            for (id, joint, line_far, arc_far) in tangents {
                let pair: Vec<Pos2> = glyphs
                    .iter()
                    .filter(|g| g.id == id)
                    .map(|g| g.rect.center())
                    .collect();
                for (at, far) in [(pair[0], line_far), (pair[1], arc_far)] {
                    assert!(
                        at.distance(s(joint)) < at.distance(s(far)),
                        "at {scale}: {at:?} nearer the far end {:?} than its joint {:?}",
                        s(far),
                        s(joint)
                    );
                    // While the slot is still bigger than its symbols, nearer its own joint
                    // than any other corner of the slot too.
                    if scale >= 1.0 {
                        for other in [tl, tr, br, bl].into_iter().filter(|&c| c != joint) {
                            assert!(
                                at.distance(s(joint)) < at.distance(s(other)),
                                "at {scale}: {at:?} nearer the corner {:?} than its joint {:?}",
                                s(other),
                                s(joint)
                            );
                        }
                    }
                }
            }
        }
    }

    /// The grid of placed tiles finds the same spot as looking at every tile, also when the
    /// slide runs far past the first reach it looks within (a long run of tiles in the way)
    /// and with tiles scattered elsewhere.
    #[test]
    fn placed_tiles_find_the_spot_stack_spot_would() {
        let at = pos2(3.0, 7.0);
        let mut all = Vec::new();
        let mut tiles = PlacedTiles::default();
        let mut add = |c: Pos2| {
            tiles.add(c);
            all.push(c);
        };
        for i in 0..60 {
            add(at + vec2(i as f32 * 19.0, 3.0));
        }
        for i in 0..40 {
            add(pos2(-500.0 + i as f32 * 37.0, 300.0 - i as f32 * 11.0));
        }
        for (along, slide) in [
            (vec2(1.0, 0.0), Slide::Forward),
            (vec2(1.0, 0.0), Slide::Either),
            (vec2(0.6, 0.8), Slide::Within(f32::NEG_INFINITY, 4.0)),
            (vec2(-1.0, 0.0), Slide::Within(-5.0, f32::INFINITY)),
        ] {
            let want = stack_spot(&all, at, along, slide);
            let need = want.distance(at);
            for limit in [0.0, 10.0, 40.0, 200.0, 2000.0, f32::INFINITY] {
                let got = tiles.spot_within(at, along, slide, limit);
                if need <= limit {
                    let got = got.unwrap_or_else(|| panic!("{slide:?} within {limit}: none"));
                    assert!(
                        got.distance(want) < 1e-3,
                        "{slide:?} within {limit}: {got:?}, not {want:?}"
                    );
                } else {
                    assert!(got.is_none(), "{slide:?} within {limit}: {got:?}");
                }
            }
        }
        let far = tiles.spot_within(at, vec2(1.0, 0.0), Slide::Forward, f32::INFINITY);
        assert!(
            far.is_some_and(|f| f.x > at.x + 59.0 * 19.0),
            "past the whole run: {far:?}"
        );
        assert_eq!(
            tiles.spot_within(at, vec2(1.0, 0.0), Slide::Forward, 100.0),
            None,
            "the run is longer than the limit"
        );
    }

    /// [`stack_spot`] (one binary search per slide tried) picks the slide the plain rule
    /// does: the free one nearest 0 (forward on a tie) among 0 and the ends of the blocked
    /// spans, a slide being free when it is inside no span by more than EPS. Checked on
    /// piles of tiles that touch, overlap and sit on one another.
    #[test]
    fn stack_spot_matches_the_plain_rule() {
        let reach = GLYPH_SIZE + 2.0;
        let plain = |placed: &[Pos2], at: Pos2, along: Vec2, slide: Slide| -> Pos2 {
            const EPS: f32 = 1e-3;
            let blocked: Vec<(f32, f32)> = placed
                .iter()
                .filter_map(|c| {
                    let d = *c - at;
                    let span = |d: f32, u: f32| -> Option<(f32, f32)> {
                        if u.abs() < 1e-6 {
                            (d.abs() < reach).then_some((f32::NEG_INFINITY, f32::INFINITY))
                        } else {
                            let (p, q) = ((d - reach) / u, (d + reach) / u);
                            Some((p.min(q), p.max(q)))
                        }
                    };
                    let ((x0, x1), (y0, y1)) = (span(d.x, along.x)?, span(d.y, along.y)?);
                    let (lo, hi) = (x0.max(y0), x1.min(y1));
                    (lo < hi).then_some((lo, hi))
                })
                .collect();
            let free = |t: f32| {
                blocked
                    .iter()
                    .all(|&(lo, hi)| t <= lo + EPS || t >= hi - EPS)
            };
            let mut best: Option<f32> = None;
            for t in std::iter::once(0.0).chain(blocked.iter().flat_map(|&(lo, hi)| [lo, hi])) {
                let allowed = match slide {
                    Slide::Either => true,
                    Slide::Forward => t >= 0.0,
                    Slide::Within(lo, hi) => t >= lo - EPS && t <= hi + EPS,
                };
                if !t.is_finite() || !allowed || !free(t) {
                    continue;
                }
                if best.is_none_or(|b| {
                    t.abs() < b.abs() - EPS || ((t.abs() - b.abs()).abs() <= EPS && t > b)
                }) {
                    best = Some(t);
                }
            }
            at + along * best.unwrap_or(0.0)
        };
        // A small deterministic scatter (an LCG), in a few densities.
        let mut seed = 0x2545_f491_u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let at = pos2(0.0, 0.0);
        for spread in [8.0_f32, 20.0, 60.0, 200.0] {
            for n in [1, 5, 30, 120] {
                let mut placed: Vec<Pos2> = (0..n)
                    .map(|_| pos2((rnd() - 0.5) * spread, (rnd() - 0.5) * spread))
                    .collect();
                // Tiles exactly a tile and gap apart (touching), and a repeat.
                placed.push(pos2(reach, 0.0));
                placed.push(pos2(2.0 * reach, 0.0));
                placed.push(pos2(-reach, 0.0));
                placed.push(placed[0]);
                for along in [vec2(1.0, 0.0), vec2(0.0, -1.0), vec2(0.6, 0.8)] {
                    for slide in [
                        Slide::Either,
                        Slide::Forward,
                        Slide::Within(-7.0, f32::INFINITY),
                        Slide::Within(f32::NEG_INFINITY, 3.0),
                    ] {
                        let (got, want) = (
                            stack_spot(&placed, at, along, slide),
                            plain(&placed, at, along, slide),
                        );
                        assert!(
                            got.distance(want) < 1e-3,
                            "{n} over {spread}, {along:?} {slide:?}: {got:?}, not {want:?}"
                        );
                    }
                }
            }
        }
    }

    /// A tile on (or within a sliver of) one already placed adds nothing to search
    /// through.
    #[test]
    fn a_tile_on_a_placed_tile_is_kept_once() {
        let mut tiles = PlacedTiles::default();
        for i in 0..50 {
            tiles.add(pos2(
                4.0 + (i % 3) as f32 * 0.05,
                4.0 - (i % 2) as f32 * 0.05,
            ));
        }
        tiles.add(pos2(30.0, 4.0));
        tiles.add(pos2(4.0, 5.0));
        let mut near = Vec::new();
        assert!(tiles.near(
            pos2(-96.0, -96.0),
            pos2(104.0, 104.0),
            usize::MAX,
            &mut near
        ));
        assert_eq!(near.len(), 3);
    }

    /// The layout runs every frame, so it asks `last` once a relation, not once for each of
    /// the four groups it orders them in; the late ones still come after the rest, each
    /// group in the document's order.
    #[test]
    fn glyph_layout_asks_last_once_a_relation() {
        let mut doc = Document::new();
        let v = DVec2::new;
        let (mut ids, mut lines) = (Vec::new(), Vec::new());
        for i in 0..6 {
            let y = f64::from(i) * 10.0;
            let (a, b) = (doc.add_point(v(0.0, y)), doc.add_point(v(5.0, y)));
            let line = doc.add_line(a, b).unwrap();
            lines.push(line);
            ids.push(doc.add_constraint(Constraint::Horizontal { line }).unwrap());
        }
        let late = [lines[0], lines[3]];
        let asked = std::cell::Cell::new(0);
        let glyphs = layout_glyphs_last(&doc, &view_at(1.0), |c| {
            asked.set(asked.get() + 1);
            matches!(*c, Constraint::Horizontal { line } if late.contains(&line))
        });
        assert_eq!(asked.get(), ids.len());
        let order: Vec<_> = glyphs.iter().map(|g| g.id).collect();
        assert_eq!(order, [ids[1], ids[2], ids[4], ids[5], ids[0], ids[3]]);
    }

    /// The cost of laying out a heap of symbols zoomed far out, and of the same drawing
    /// zoomed in where they spread (a perf baseline: run with
    /// `cargo test -p drift-app --release -- --ignored glyph_heap_baseline --nocapture`).
    #[test]
    #[ignore]
    fn glyph_heap_baseline() {
        let v = DVec2::new;
        for n in [250, 1000] {
            let mut doc = Document::new();
            // A grid of short lines, each Horizontal or Vertical and each Equal to the
            // next: two or three symbols a line.
            let side = (f64::from(n)).sqrt().ceil() as i32;
            let mut prev = None;
            for i in 0..n {
                let (x, y) = (f64::from(i % side) * 30.0, f64::from(i / side) * 30.0);
                let flat = i % 2 == 0;
                let a = doc.add_point(v(x, y));
                let b = doc.add_point(if flat { v(x + 20.0, y) } else { v(x, y + 20.0) });
                let line = doc.add_line(a, b).unwrap();
                let c = if flat {
                    Constraint::Horizontal { line }
                } else {
                    Constraint::Vertical { line }
                };
                doc.add_constraint(c).unwrap();
                if let Some(p) = prev {
                    doc.add_constraint(Constraint::Equal { a: p, b: line })
                        .unwrap();
                }
                prev = Some(line);
            }
            let extent = f64::from(side) * 30.0;
            for (what, scale) in [("heaped", 2.0 / extent), ("spread", 1.0)] {
                let mut map = view_at(scale);
                map.camera.center = v(extent / 2.0, extent / 2.0);
                let runs = 5;
                let t = std::time::Instant::now();
                let mut count = 0;
                for _ in 0..runs {
                    count = std::hint::black_box(layout_glyphs(&doc, &map)).len();
                }
                let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
                eprintln!("{n} lines, {count} symbols, {what}: {ms:.2} ms a layout");
            }
        }
    }

    /// Short horizontal lines, each with its Horizontal symbol, `n` a row `gap` mm apart in
    /// rows `gap` apart, from the origin; and the lines.
    fn rows_of_lines(n: usize, rows: usize, gap: f64) -> (Document, Vec<EntityId>) {
        let mut doc = Document::new();
        let v = DVec2::new;
        let mut lines = Vec::new();
        for r in 0..rows {
            for i in 0..n {
                let (x, y) = (i as f64 * gap, r as f64 * gap);
                let (a, b) = (doc.add_point(v(x, y)), doc.add_point(v(x + 8.0, y)));
                let line = doc.add_line(a, b).unwrap();
                doc.add_constraint(Constraint::Horizontal { line }).unwrap();
                lines.push(line);
            }
        }
        (doc, lines)
    }

    /// Each symbol's rectangle.
    fn rects(glyphs: &[GlyphLayout]) -> Vec<Rect> {
        glyphs.iter().map(|g| g.rect).collect()
    }

    /// Kept from frame to frame, the symbols are laid out again for an edit (a point moved,
    /// a relation added), a zoom or another drawing, and only then: a frame with nothing
    /// changed gets them as laid out, to the bit, and a pan carries them along by the pan,
    /// where laying them out afresh would put them.
    #[test]
    fn kept_symbols_are_laid_out_again_only_for_an_edit_or_a_zoom() {
        let (mut doc, lines) = rows_of_lines(6, 3, 12.0);
        let mut cache = GlyphCache::default();
        let map = view_at(4.0);
        let first = cache.layout(&doc, &map, |_| false);
        assert_eq!(cache.made, 1);
        assert_eq!(rects(&first), rects(&layout_glyphs(&doc, &map)));
        // Idle.
        let again = cache.layout(&doc, &map, |_| false);
        assert_eq!(cache.made, 1, "idle");
        assert_eq!(rects(&again), rects(&first));
        // A pan: 30 mm right and 12 down at 4 pt a mm moves the view's content 120 pt
        // left and 48 up.
        let mut panned = map;
        panned.camera.center += DVec2::new(30.0, -12.0);
        let carried = cache.layout(&doc, &panned, |_| false);
        assert_eq!(cache.made, 1, "a pan");
        let fresh = layout_glyphs(&doc, &panned);
        assert_eq!(carried.len(), fresh.len());
        for ((c, f), was) in carried.iter().zip(&fresh).zip(&first) {
            assert_eq!(c.id, f.id);
            assert!(c.rect.center().distance(f.rect.center()) < 1e-3);
            assert!((c.rect.center() - was.rect.center() - vec2(-120.0, -48.0)).length() < 1e-3);
        }
        // A zoom.
        let mut zoomed = panned;
        zoomed.camera.scale = 4.5;
        let at_zoom = cache.layout(&doc, &zoomed, |_| false);
        assert_eq!(cache.made, 2, "a zoom");
        assert_eq!(rects(&at_zoom), rects(&layout_glyphs(&doc, &zoomed)));
        cache.layout(&doc, &zoomed, |_| false);
        assert_eq!(cache.made, 2);
        // A point moved.
        let EntityKind::Line { a, .. } = doc.get(lines[0]).unwrap().kind else {
            panic!("not a line")
        };
        doc.set_point(a, DVec2::new(-3.0, 0.0)).unwrap();
        let moved = cache.layout(&doc, &zoomed, |_| false);
        assert_eq!(cache.made, 3, "a point moved");
        assert_eq!(rects(&moved), rects(&layout_glyphs(&doc, &zoomed)));
        // A relation added.
        doc.add_constraint(Constraint::Equal {
            a: lines[0],
            b: lines[1],
        })
        .unwrap();
        let added = cache.layout(&doc, &zoomed, |_| false);
        assert_eq!(cache.made, 4, "a relation added");
        assert_eq!(added.len(), moved.len() + 2);
        // Another drawing, even one just like it.
        let copy = doc.clone();
        cache.layout(&copy, &zoomed, |_| false);
        assert_eq!(cache.made, 5, "another drawing");
    }

    /// On a drawing much bigger than the view only the symbols about the view are laid out,
    /// each where it is among them all. A pan within the room laid out past the view lays
    /// out nothing again; one further does.
    #[test]
    fn kept_symbols_are_laid_out_about_the_view_on_a_big_drawing() {
        let (doc, _) = rows_of_lines(60, 60, 12.0);
        let mut cache = GlyphCache::default();
        let mut map = view_at(4.0);
        map.camera.center = DVec2::new(300.0, 300.0);
        let view = map.rect;
        let in_view = |glyphs: &[GlyphLayout]| -> Vec<(ConstraintId, Pos2)> {
            glyphs
                .iter()
                .filter(|g| view.contains(g.rect.center()))
                .map(|g| (g.id, g.rect.center()))
                .collect()
        };
        let same = |got: &[GlyphLayout], map: &ScreenMap| {
            let (got, want) = (in_view(got), in_view(&layout_glyphs(&doc, map)));
            assert!(!want.is_empty());
            assert_eq!(got.len(), want.len());
            for ((gi, gc), (wi, wc)) in got.iter().zip(&want) {
                assert_eq!(gi, wi);
                assert!(gc.distance(*wc) < 1e-3, "{gc:?} not {wc:?}");
            }
        };
        let glyphs = cache.layout(&doc, &map, |_| false);
        assert_eq!(cache.made, 1);
        assert!(
            glyphs.len() < doc.constraints().count() / 2,
            "{}",
            glyphs.len()
        );
        same(&glyphs, &map);
        // Panned a little less than half the margin: kept.
        let step = f64::from(GlyphCache::MARGIN / 2.0 - 10.0) / 4.0;
        map.camera.center.x += step;
        let glyphs = cache.layout(&doc, &map, |_| false);
        assert_eq!(cache.made, 1, "a short pan");
        same(&glyphs, &map);
        // And as much again: laid out about the new view.
        map.camera.center.x += step;
        let glyphs = cache.layout(&doc, &map, |_| false);
        assert_eq!(cache.made, 2, "a long pan");
        same(&glyphs, &map);
    }

    /// Zoomed so far out that the symbols vastly outnumber the room for them, none dodges
    /// those of other curves (they heap, each by its own curve), yet those on one curve still
    /// stack apart.
    #[test]
    fn a_drawing_heaped_far_out_dodges_only_on_each_curve() {
        let (mut doc, lines) = rows_of_lines(30, 30, 12.0);
        doc.add_constraint(Constraint::Equal {
            a: lines[0],
            b: lines[1],
        })
        .unwrap();
        let map = view_at(0.05);
        let glyphs = layout_glyphs(&doc, &map);
        // The first line's Horizontal symbol, and its Equal symbol (the first of the pair).
        let on_first: Vec<Rect> = [glyphs[0].rect]
            .into_iter()
            .chain(
                glyphs
                    .iter()
                    .filter(|g| g.kind == GlyphKind::Equal)
                    .map(|g| g.rect),
            )
            .take(2)
            .collect();
        assert_eq!(on_first.len(), 2);
        assert!(!on_first[0].intersects(on_first[1]));
        // Every Horizontal symbol at its own spot, overlapping as they fall.
        let spot = |line: EntityId| {
            let EntityKind::Line { a, b } = doc.get(line).unwrap().kind else {
                panic!("not a line")
            };
            let (pa, pb) = (doc.point(a).unwrap(), doc.point(b).unwrap());
            map.to_screen(pa.lerp(pb, 0.5)) + vec2(0.0, -GLYPH_OFF_LINE)
        };
        for g in glyphs.iter().filter(|g| g.kind == GlyphKind::Horizontal) {
            let Constraint::Horizontal { line } = *doc.constraint(g.id).unwrap() else {
                panic!("not a Horizontal")
            };
            assert!(g.rect.center().distance(spot(line)) < 1e-3);
        }
    }

    /// Zoomed so far out that many curves' symbols fall on one spot, they heap there rather
    /// than spread over the drawing around: none moves more than two tiles off its own spot
    /// to dodge symbols of other curves.
    #[test]
    fn a_heap_of_symbols_stays_by_its_curves() {
        let mut doc = Document::new();
        let v = DVec2::new;
        for i in 0..40 {
            let y = f64::from(i) * 0.05;
            let (a, b) = (doc.add_point(v(-1.0, y)), doc.add_point(v(1.0, y)));
            let line = doc.add_line(a, b).unwrap();
            doc.add_constraint(Constraint::Horizontal { line }).unwrap();
        }
        let map = view_at(1.0);
        let glyphs = layout_glyphs(&doc, &map);
        assert_eq!(glyphs.len(), 40);
        let spot = map.to_screen(DVec2::ZERO) + vec2(0.0, -GLYPH_OFF_LINE);
        for g in &glyphs {
            let off = g.rect.center().distance(spot);
            assert!(
                off <= 2.0 * (GLYPH_SIZE + 2.0) + 1.0,
                "{:?} {off} pt off the heap's spot",
                g.rect.center()
            );
        }
        // Yet the first few still keep apart.
        assert!(!glyphs[0].rect.intersects(glyphs[1].rect));
    }

    /// Symbols on different entities keep apart too: two short horizontal lines one above
    /// the other, closer than a symbol is tall, each with its own Horizontal symbol.
    #[test]
    fn symbols_on_different_entities_never_overlap() {
        let mut doc = Document::new();
        let v = DVec2::new;
        for y in [0.0, 8.0] {
            let (a, b) = (doc.add_point(v(-20.0, y)), doc.add_point(v(20.0, y)));
            let line = doc.add_line(a, b).unwrap();
            doc.add_constraint(Constraint::Horizontal { line }).unwrap();
        }
        let glyphs = layout_glyphs(&doc, &view_at(1.0));
        assert_eq!(glyphs.len(), 2);
        assert!(
            !glyphs[0].rect.intersects(glyphs[1].rect),
            "{:?} meets {:?}",
            glyphs[0].rect,
            glyphs[1].rect
        );
    }

    /// A mark's colour reads against the paper in every state and both themes: as ink on
    /// paper (a ring's text) and as paper cut out of it (a solid flag's). The light theme's
    /// highlights alone are too pale for text on light paper (under 3 : 1).
    #[test]
    fn mark_colours_read_against_the_paper() {
        for dark in [false, true] {
            let colors = AnnotationColors::drafting(dark, None);
            for state in [
                AnnotationState::Normal,
                AnnotationState::Hovered,
                AnnotationState::Selected,
                AnnotationState::Conflict,
                AnnotationState::Preview,
            ] {
                let raw = colors.color(state);
                let c = legible(raw, colors.text_background);
                let ratio = contrast_ratio(c, colors.text_background);
                assert!(ratio >= LEGIBLE, "dark {dark} {state:?}: {ratio}");
                // Only as far as it takes: a colour that reads already is kept.
                if contrast_ratio(raw, colors.text_background) >= LEGIBLE {
                    assert_eq!(c, raw);
                } else {
                    // Still its hue, darker (or lighter): not black or white.
                    assert!(c != Color32::BLACK && c != Color32::WHITE, "{state:?}");
                }
            }
        }
        assert!(contrast_ratio(AnnotationColors::new(false).hovered, Color32::WHITE) < 3.0);
        // A faded colour is left faded.
        let faded = AnnotationColors::new(false).faded().hovered;
        assert_eq!(legible(faded, Color32::WHITE), faded);
    }

    /// A dimension linked to a formula is marked with a Σ on the model canvas, and not on
    /// paper: a sheet, a print or an export carries no editing marks.
    #[test]
    fn a_formula_mark_is_on_the_canvas_and_never_on_paper() {
        let painter = painter();
        let mut doc = Document::new();
        let [a, b] = [0.0, 100.0].map(|x| doc.add_point(DVec2::new(x, 0.0)));
        let c = Constraint::Distance { a, b, value: 100.0 };
        let id = doc.add_constraint(c).unwrap();
        doc.set_expression(id, Some("50 + 50".into()));
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::new(50.0, 0.0),
                scale: f64::from(PT_PER_MM),
            },
        };
        let text = |space: &AnnoSpace| {
            let at = Some(DVec2::new(0.0, 20.0));
            let dim = layout_dimension(&painter, &doc, Some(id), &c, at, space).unwrap();
            dim.label.plain()
        };
        let canvas = AnnoSpace {
            formula_marks: true,
            ..AnnoSpace::canvas(&map, 1.0, doc.draft_style().text_height)
        };
        assert!(text(&canvas).starts_with('Σ'), "{}", text(&canvas));
        for paper in [AnnoSpace::sheet(&map, 1.0), AnnoSpace::print(&map, 1.0)] {
            assert!(!text(&paper).contains('Σ'), "{}", text(&paper));
        }
    }

    /// A horizontal dimension 100 mm long, on paper at 1:1 with its line 20 mm over what it
    /// measures, drawn in `style` with `note`: its layout and what it draws.
    fn on_paper(
        style: impl FnOnce(&mut DraftStyle),
        note: drift_core::DimNote,
    ) -> (DimLayout, Vec<Recorded>) {
        let painter = painter();
        let mut doc = Document::new();
        let [a, b] = [0.0, 100.0].map(|x| doc.add_point(DVec2::new(x, 0.0)));
        let c = Constraint::Distance { a, b, value: 100.0 };
        let id = doc.add_constraint(c).unwrap();
        doc.set_dim_note(id, Some(note));
        let mut draft = doc.draft_style();
        style(&mut draft);
        doc.set_draft_style(draft);
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::new(50.0, 0.0),
                scale: f64::from(PT_PER_MM),
            },
        };
        let space = AnnoSpace::sheet(&map, 1.0);
        let at = Some(DVec2::new(0.0, 20.0));
        let dim = layout_dimension(&painter, &doc, Some(id), &c, at, &space).unwrap();
        let rec = Recorder::new(&painter);
        let colors = AnnotationColors::new(false);
        paint_dimension(&rec, &dim, AnnotationState::Normal, &colors);
        (dim, rec.take())
    }

    /// The lines among what was drawn that run along x (true) or y.
    fn runs(rec: &[Recorded], level: bool) -> Vec<[Pos2; 2]> {
        let lines = rec.iter().filter_map(|r| match r {
            Recorded::Line(p, _) | Recorded::Weighted(p, _) if p.len() == 2 => Some([p[0], p[1]]),
            _ => None,
        });
        let on = |[a, b]: &[Pos2; 2]| {
            let d = *b - *a;
            if level {
                d.y.abs() < 0.01
            } else {
                d.x.abs() < 0.01
            }
        };
        lines.filter(on).collect()
    }

    fn value_line(dim: &DimLayout) -> f32 {
        match &dim.shape {
            DimShape::Linear { d, .. } => d[0].y,
            _ => panic!("linear"),
        }
    }

    #[test]
    fn a_dimension_with_fixed_witness_lines_stops_short_of_the_geometry() {
        let (dim, rec) = on_paper(|s| s.extension_length = 8.0, Default::default());
        let line = value_line(&dim);
        let ext = runs(&rec, false);
        assert_eq!(ext.len(), 2, "{rec:?}");
        for [from, to] in ext {
            // (The geometry is 20 mm off, lower on the page.)
            assert!((from.y - line - 8.0 * PT_PER_MM).abs() < 0.05, "{from}");
            assert!((line - to.y - 2.0 * PT_PER_MM).abs() < 0.05, "{to}");
        }
        // One longer than there is room for starts a gap from the geometry, as ever.
        let (dim, rec) = on_paper(|s| s.extension_length = 60.0, Default::default());
        let from = runs(&rec, false)[0][0].y;
        let gap = value_line(&dim) + (20.0 - 0.8) * PT_PER_MM;
        assert!((from - gap).abs() < 0.05, "{from} {gap}");
    }

    #[test]
    fn a_hidden_witness_line_is_not_drawn() {
        let across = |e| {
            let (dim, rec) = on_paper(|s| s.extensions = e, Default::default());
            let grips: Vec<usize> = dim.shape.extension_grips().iter().map(|g| g.0).collect();
            let at: Vec<f32> = runs(&rec, false).iter().map(|l| l[0].x).collect();
            let heads = rec.iter().filter(|r| matches!(r, Recorded::Polygon(_)));
            assert_eq!(heads.count(), 2, "its heads stay");
            let DimShape::Linear { p, d, .. } = &dim.shape else {
                panic!("linear")
            };
            let hit = [0, 1].map(|i| dim.extension_hit(p[i] + (d[i] - p[i]) * 0.5, 2.0));
            (at.len(), grips, hit)
        };
        assert_eq!(across(ExtensionLines::Both), (2, vec![0, 1], [true, true]));
        assert_eq!(across(ExtensionLines::Start), (1, vec![0], [true, false]));
        assert_eq!(across(ExtensionLines::End), (1, vec![1], [false, true]));
        assert_eq!(across(ExtensionLines::None), (0, vec![], [false, false]));
        // Nor where what it measures has closed up.
        let mut doc = Document::new();
        let [a, b] = [0, 1].map(|_| doc.add_point(DVec2::ZERO));
        let c = Constraint::Distance { a, b, value: 0.0 };
        let mut style = doc.draft_style();
        style.extensions = ExtensionLines::None;
        doc.set_draft_style(style);
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(PT_PER_MM),
            },
        };
        let space = AnnoSpace::sheet(&map, 1.0);
        let at = Some(DVec2::new(0.0, 20.0));
        let dim = layout_dimension(&painter(), &doc, None, &c, at, &space).unwrap();
        assert!(
            [0, 1]
                .iter()
                .all(|i| dim.shape.extension_line(*i).is_none())
        );
    }

    #[test]
    fn text_below_sits_under_the_line() {
        let row = |at| {
            let (dim, _) = on_paper(|s| s.text_at = at, Default::default());
            (
                dim.text_pos.y - value_line(&dim),
                dim.text_size.y,
                dim.angle,
            )
        };
        let (above, high, _) = row(DimTextAt::Above);
        assert!((above + high / 2.0 + 1.5).abs() < 0.01, "{above}");
        let (below, high, angle) = row(DimTextAt::Below);
        assert!((below - high / 2.0 - 1.5).abs() < 0.01, "{below}");
        assert_eq!((angle, row(DimTextAt::InLine).0), (0.0, 0.0));
        // A heavier line leaves the same clear of its edge.
        let heavy = |s: &mut DraftStyle| {
            s.text_at = DimTextAt::Below;
            s.line_weight = LineWeight(100);
        };
        let (dim, _) = on_paper(heavy, Default::default());
        let top = dim.text_pos.y - value_line(&dim) - dim.text_size.y / 2.0;
        assert!((top - 1.5 - 0.41 * PT_PER_MM).abs() < 0.01, "{top}");
    }

    #[test]
    fn text_in_the_line_breaks_it_without_a_fill() {
        for at in [DimTextAt::InLine, DimTextAt::Horizontal] {
            let style = |s: &mut DraftStyle| {
                s.text_at = at;
                s.text_mask = false;
            };
            let (dim, rec) = on_paper(style, Default::default());
            assert!(!rec.iter().any(|r| matches!(r, Recorded::Mask(_))));
            let line = runs(&rec, true);
            assert_eq!(line.len(), 2, "{line:?}");
            let half = dim.text_size.x / 2.0;
            for [a, b] in line {
                let clear = |p: Pos2| (p.x - dim.text_pos.x).abs() > half + 2.9;
                assert!(clear(a) && clear(b), "{a} {b}");
            }
        }
        let (_, rec) = on_paper(|_| {}, Default::default());
        assert_eq!(runs(&rec, true).len(), 1, "none through text over it");
    }

    #[test]
    fn the_line_runs_between_the_value_and_text_across_it() {
        let note = |above: &str, below: &str| drift_core::DimNote {
            above: above.into(),
            below: below.into(),
            ..Default::default()
        };
        for weight in [LineWeight::DIMENSION, LineWeight(100)] {
            for (at, note) in [
                (DimTextAt::Above, note("", "STUD")),
                (DimTextAt::Below, note("CLEAR", "")),
            ] {
                let style = |s: &mut DraftStyle| {
                    s.text_at = at;
                    s.line_weight = weight;
                };
                let (dim, rec) = on_paper(style, note);
                let line = value_line(&dim);
                assert_eq!(runs(&rec, true).len(), 1);
                let masks = rec.iter().filter_map(|r| match r {
                    Recorded::Mask(p) => Some(Rect::from_points(p)),
                    _ => None,
                });
                let masks: Vec<Rect> = masks.collect();
                assert_eq!(masks.len(), 2, "{at:?}");
                let edge = printed_mm(weight) as f32 * PT_PER_MM / 2.0;
                for m in masks {
                    assert!(
                        m.bottom() < line - edge || m.top() > line + edge,
                        "{m} {line}"
                    );
                }
            }
        }
    }

    #[test]
    fn over_line_text_stacks_on_a_value_above() {
        let note = drift_core::DimNote {
            above: "CLEAR".into(),
            ..Default::default()
        };
        let (dim, rec) = on_paper(|_| {}, note);
        let at = |t: &str| {
            let of = rec.iter().find_map(|r| match r {
                Recorded::Text { baseline, text, .. } if text.contains(t) => Some(baseline.y),
                _ => None,
            });
            of.unwrap_or_else(|| panic!("{t}: {rec:?}"))
        };
        assert!(at("CLEAR") < at("100") && at("100") < value_line(&dim));
        // The value stays where it is without it.
        let (_, plain) = on_paper(|_| {}, Default::default());
        let row = plain.iter().find_map(|r| match r {
            Recorded::Text { baseline, .. } => Some(baseline.y),
            _ => None,
        });
        assert!((row.unwrap() - at("100")).abs() < 0.01);
    }

    #[test]
    fn an_angles_extension_lines_hide_and_shorten_too() {
        let mut doc = Document::new();
        let p =
            [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)].map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let lines = [p[1], p[2]].map(|e| doc.add_line(p[0], e).unwrap());
        let c = Constraint::Angle {
            a: lines[0],
            b: lines[1],
            degrees: 90.0,
        };
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(PT_PER_MM),
            },
        };
        let mut lengths = |f: &dyn Fn(&mut DraftStyle)| {
            let mut s = DraftStyle::default();
            f(&mut s);
            doc.set_draft_style(s);
            let at = Some(DVec2::new(30.0, 30.0));
            let space = AnnoSpace::sheet(&map, 1.0);
            let dim = layout_dimension(&painter(), &doc, None, &c, at, &space).unwrap();
            let DimShape::Angular { extensions, .. } = dim.shape else {
                panic!("an angle")
            };
            extensions.map(|e| e.map(|[a, b]| a.distance(b) - 5.0))
        };
        assert!(
            lengths(&|_| {})
                .iter()
                .all(|l| l.is_some_and(|l| l > 20.0 * PT_PER_MM))
        );
        let fixed = lengths(&|s| s.extension_length = 8.0);
        assert!(
            fixed
                .iter()
                .all(|l| (l.unwrap() - 8.0 * PT_PER_MM).abs() < 0.05),
            "{fixed:?}"
        );
        let one = lengths(&|s| s.extensions = ExtensionLines::End);
        assert!(one[0].is_none() && one[1].is_some());
    }

    /// The arc, its extension lines and the label of an angle about a point, `degrees` round from
    /// a side point 40 out to one 60 out, the label `out` from the corner; with `lines`, a line
    /// drawn along each side.
    fn about_a_point(degrees: f64, out: f64, lines: bool) -> (DimLayout, Pos2) {
        let mut doc = Document::new();
        let at = doc.add_point(DVec2::new(10.0, 20.0));
        let far =
            |d: f64, out: f64| DVec2::new(10.0, 20.0) + DVec2::from_angle(d.to_radians()) * out;
        let a = doc.add_point(far(0.0, 40.0));
        let b = doc.add_point(far(degrees, 60.0));
        if lines {
            doc.add_line(at, a).unwrap();
            doc.add_line(at, b).unwrap();
        }
        let c = Constraint::PointAngle { at, a, b, degrees };
        let id = doc.add_constraint(c).unwrap();
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 1000.0)),
            camera: drift_render::Camera {
                turn: Default::default(),
                center: DVec2::ZERO,
                scale: f64::from(PT_PER_MM),
            },
        };
        let space = AnnoSpace::sheet(&map, 1.0);
        let place = far(degrees / 2.0, out) - DVec2::new(10.0, 20.0);
        let dim = layout_dimension(&painter(), &doc, Some(id), &c, Some(place), &space).unwrap();
        (dim, map.to_screen(DVec2::new(10.0, 20.0)))
    }

    #[test]
    fn a_point_angles_arc_goes_the_way_it_is_measured() {
        for degrees in [30.0, 180.0, 210.0, 355.0_f64] {
            let (dim, corner) = about_a_point(degrees, 50.0, false);
            assert_eq!(dim.label.before, format!("{degrees}°"));
            let DimShape::Angular {
                center,
                radius,
                start,
                sweep,
                ..
            } = dim.shape
            else {
                panic!("an arc")
            };
            assert!(center.distance(corner) < 0.01);
            assert!((radius - 50.0 * PT_PER_MM).abs() < 0.01);
            // (On screen y goes down: counterclockwise is negative.)
            assert!(start.abs() < 1e-5, "from the first side: {start}");
            let want = -(degrees.to_radians() as f32);
            assert!((sweep - want).abs() < 1e-4, "{degrees}: {sweep}");
        }
    }

    #[test]
    fn a_point_angles_extension_lines_reach_the_arc_from_its_points() {
        let ends = |out: f64, lines: bool| {
            let (dim, corner) = about_a_point(90.0, out, lines);
            let DimShape::Angular { extensions, .. } = dim.shape else {
                panic!("an arc")
            };
            let mm = |p: Pos2| f64::from(p.distance(corner) / PT_PER_MM);
            extensions.map(|e| e.map(|[from, to]| (mm(from), mm(to))))
        };
        let pt = 1.0 / f64::from(PT_PER_MM);
        // Past both points: outward from each. (A gap at the point, and a little past the arc.)
        let [Some(a), Some(b)] = ends(80.0, false) else {
            panic!("two lines")
        };
        for ((from, to), at) in [(a, 40.0), (b, 60.0)] {
            assert!((from - at - 2.0 * pt).abs() < 0.01, "{from}");
            assert!((to - 80.0 - 5.0 * pt).abs() < 0.01, "{to}");
        }
        // Short of both: inward.
        let [Some(a), Some(b)] = ends(20.0, false) else {
            panic!("two lines")
        };
        for ((from, to), at) in [(a, 40.0), (b, 60.0)] {
            assert!((at - from - 2.0 * pt).abs() < 0.01, "{from}");
            assert!((20.0 - to - 5.0 * pt).abs() < 0.01, "{to}");
        }
        // None where a line of the drawing's runs already; past its end, from there.
        assert_eq!(ends(20.0, true), [None, None]);
        let [Some((from, _)), None] = ends(50.0, true) else {
            panic!("one line, past the shorter side")
        };
        assert!((from - 40.0 - 2.0 * pt).abs() < 0.01, "{from}");
    }

    #[test]
    fn temporary_dimensions_stay_plain_and_a_heavy_line_never_reaches_its_text() {
        let own = DraftStyle {
            line_weight: LineWeight(70),
            extensions: ExtensionLines::None,
            extension_length: 5.0,
            text_mask: false,
            ..DraftStyle::default()
        };
        assert_eq!(DimStyle::of(&own), DimStyle::of(&DraftStyle::default()));
        // On the canvas a line is as wide at any zoom, but no wider than the text leaves room.
        struct Widths(egui::Painter, std::cell::RefCell<Vec<f32>>);
        impl Pen for Widths {
            fn painter(&self) -> &egui::Painter {
                &self.0
            }
            fn line(&self, _: &[Pos2], stroke: Stroke) {
                self.1.borrow_mut().push(stroke.width);
            }
            fn polygon(&self, _: Vec<Pos2>, _: Color32) {}
            fn dot(&self, _: Pos2, _: f32, _: Color32) {}
            fn mask(&self, _: Vec<Pos2>, _: Color32) {}
            fn text(&self, _: Pos2, _: std::sync::Arc<egui::Galley>, _: f32, _: Color32) {}
            fn highlight(&self, _: Rect, _: Color32) {}
        }
        let (dim, _) = on_paper(|s| s.line_weight = LineWeight(200), Default::default());
        let width = |k: f32| {
            let widths = Widths(painter(), Default::default());
            let zoom = Zoom { c: Pos2::ZERO, k };
            let pen = ZoomPen {
                inner: &widths,
                zoom,
            };
            paint_dimension(
                &pen,
                &dim,
                AnnotationState::Normal,
                &AnnotationColors::new(true),
            );
            widths.1.into_inner()[0]
        };
        assert!((width(4.0) - 200.0 / 18.0).abs() < 1e-3);
        assert!((width(0.5) - clearance(LineWeight(200))).abs() < 1e-3);
        assert_eq!(width(0.01), 1.0);
    }
}
