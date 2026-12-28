//! Screen-space overlays drawn with egui on top of the GPU canvas: snap markers, the
//! selection box and cursor labels. Geometry itself is always drawn by the GPU renderer.

use drift_core::{Bounds, DVec2};
use drift_edit::tools::Axis;
use drift_geom::{Snap, SnapKind};
use drift_render::Camera;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, vec2};

/// Converts world positions to screen positions for one canvas rectangle.
#[derive(Clone, Debug)]
pub struct ScreenMap {
    pub rect: Rect,
    pub camera: Camera,
}

impl ScreenMap {
    pub fn to_screen(&self, p: DVec2) -> Pos2 {
        let v = self.camera.world_to_view(p);
        self.rect.center() + vec2(v.x as f32, v.y as f32)
    }

    pub fn to_world(&self, pos: Pos2) -> DVec2 {
        let v = pos - self.rect.center();
        self.camera
            .view_to_world(DVec2::new(f64::from(v.x), f64::from(v.y)))
    }

    /// The way `v` in the world runs on the screen, as long as it was.
    pub fn way(&self, v: DVec2) -> egui::Vec2 {
        let v = self.camera.turn.apply(v);
        vec2(v.x as f32, -v.y as f32)
    }

    /// The way `v` on the screen runs in the world, as long as it was.
    pub fn unway(&self, v: egui::Vec2) -> DVec2 {
        let up = DVec2::new(f64::from(v.x), -f64::from(v.y));
        self.camera.turn.undo(up)
    }
}

/// `path` dashed, as far as it shows in `painter`'s clip rectangle (see [`dashes_from`]).
pub fn dashed(painter: &egui::Painter, path: &[Pos2], stroke: Stroke, dash: f32, gap: f32) {
    dashed_from(painter, path, stroke, &[dash, gap], 0.0);
}

/// [`dashed`], starting `phase` points into the pattern (a piece of a cropped item, #258).
pub fn dashed_from(
    painter: &egui::Painter,
    path: &[Pos2],
    stroke: Stroke,
    pattern: &[f32],
    phase: f64,
) {
    painter.extend(dashes_from(
        path,
        painter.clip_rect(),
        stroke,
        pattern,
        phase,
    ));
}

/// [`dashes_from`] the pattern's start.
#[cfg(test)]
pub fn dashes(path: &[Pos2], clip: Rect, stroke: Stroke, dash: f32, gap: f32) -> Vec<egui::Shape> {
    dashes_from(path, clip, stroke, &[dash, gap], 0.0)
}

/// `path` in dashes and gaps by turns, as long as `pattern` says, only where it crosses `clip` (padded by the stroke): a frame or
/// leader zoomed far past the canvas costs no more than the part of it on screen (#150).
/// Each dash keeps its place along the whole path, so panning doesn't make them crawl. The
/// pattern starts `phase` points in (a piece of an item cropped at a view's window, #258).
pub fn dashes_from(
    path: &[Pos2],
    clip: Rect,
    stroke: Stroke,
    pattern: &[f32],
    phase: f64,
) -> Vec<egui::Shape> {
    let clip = clip.expand(stroke.width + 1.0);
    let period: f64 = pattern.iter().map(|v| f64::from(*v)).sum();
    let mut out = Vec::new();
    if period <= 0.0 || !period.is_finite() {
        return out;
    }
    let mut along = phase;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let length = f64::from((b - a).length());
        if let Some((t0, t1)) = clip_to_rect(a, b, clip) {
            let (s0, s1) = (along + length * t0, along + length * t1);
            let at = |s: f64| a + (b - a) * ((s - along) / length) as f32;
            let mut k = (s0 / period).floor();
            while k * period < s1 {
                let mut from = k * period;
                for pair in pattern.chunks(2) {
                    let dash = f64::from(pair[0]);
                    let (start, end) = (from.max(s0), (from + dash).min(s1));
                    if end > start {
                        out.push(egui::Shape::line_segment([at(start), at(end)], stroke));
                    }
                    from += dash + pair.get(1).map_or(0.0, |g| f64::from(*g));
                }
                k += 1.0;
            }
        }
        along += length;
    }
    out
}

/// The part of a segment inside `r`, as parameters along it; `None` when none of it is, or
/// it has no length.
fn clip_to_rect(a: Pos2, b: Pos2, r: Rect) -> Option<(f64, f64)> {
    let d = |p: Pos2| DVec2::new(f64::from(p.x), f64::from(p.y));
    if a == b {
        return None;
    }
    Bounds {
        min: d(r.min),
        max: d(r.max),
    }
    .clip_segment(d(a), d(b))
    .filter(|(t0, t1)| t0 < t1)
}

pub struct OverlayColors {
    pub snap: Color32,
    pub window: Color32,
    pub crossing: Color32,
    pub label_bg: Color32,
    pub label_fg: Color32,
    /// The HUD's outline and its fields.
    pub label_border: Color32,
    pub field_bg: Color32,
    pub dark: bool,
}

impl OverlayColors {
    /// The canvas's own marks (snaps, the selection boxes) keep their colours; the labels
    /// and the cursor's HUD are the theme's raised surface, opaque like everything that
    /// floats.
    pub fn new(dark: bool) -> Self {
        let n = crate::theme::neutrals(dark);
        let (snap, window, crossing) = if dark {
            (
                Color32::from_rgb(0xff, 0x9f, 0x1c),
                Color32::from_rgb(0x2f, 0x9b, 0xff),
                Color32::from_rgb(0x4c, 0xc3, 0x6b),
            )
        } else {
            (
                Color32::from_rgb(0xe0, 0x6c, 0x00),
                Color32::from_rgb(0x0b, 0x6b, 0xde),
                Color32::from_rgb(0x1f, 0x9a, 0x45),
            )
        };
        Self {
            snap,
            window,
            crossing,
            label_bg: n.raised,
            label_fg: n.text,
            label_border: n.control_border,
            field_bg: n.field,
            dark,
        }
    }
}

/// A join on a snapped point: the point's square, filled.
pub fn join_marker(painter: &egui::Painter, map: &ScreenMap, snap: &Snap, color: Color32) {
    let c = map.to_screen(snap.at);
    painter.rect_filled(Rect::from_center_size(c, vec2(10.0, 10.0)), 0.0, color);
}

/// Draw the glyph for a snap target: square for points, circle for centres, triangle for
/// midpoints, diamond for quadrants, cross for on-curve, plus for grid, ⊥ for perpendicular and
/// a circle on a line for tangent.
pub fn snap_marker(painter: &egui::Painter, map: &ScreenMap, snap: &Snap, color: Color32) {
    snap_glyph(painter, map.to_screen(snap.at), snap.kind, color);
}

/// A snap kind's glyph (see [`snap_marker`]) centred on `c`, as the snap pie shows it too.
pub fn snap_glyph(painter: &egui::Painter, c: egui::Pos2, kind: SnapKind, color: Color32) {
    let s = 5.0;
    let stroke = Stroke::new(1.5, color);
    match kind {
        SnapKind::Endpoint | SnapKind::Point => {
            painter.rect_stroke(
                Rect::from_center_size(c, vec2(2.0 * s, 2.0 * s)),
                0.0,
                stroke,
                StrokeKind::Middle,
            );
        }
        SnapKind::Center => {
            painter.circle_stroke(c, s, stroke);
            painter.line_segment([c - vec2(s + 3.0, 0.0), c + vec2(s + 3.0, 0.0)], stroke);
            painter.line_segment([c - vec2(0.0, s + 3.0), c + vec2(0.0, s + 3.0)], stroke);
        }
        SnapKind::Midpoint => {
            let pts = vec![
                c + vec2(0.0, -s - 1.0),
                c + vec2(s + 1.0, s),
                c + vec2(-s - 1.0, s),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        SnapKind::Quadrant => {
            let pts = vec![
                c + vec2(0.0, -s - 1.0),
                c + vec2(s + 1.0, 0.0),
                c + vec2(0.0, s + 1.0),
                c + vec2(-s - 1.0, 0.0),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        SnapKind::OnCurve => {
            painter.line_segment([c + vec2(-s, -s), c + vec2(s, s)], stroke);
            painter.line_segment([c + vec2(-s, s), c + vec2(s, -s)], stroke);
        }
        SnapKind::Intersection => intersection_mark(painter, c, color, 1.0),
        SnapKind::Origin => {
            // A ring round the crossing of the axes.
            painter.circle_stroke(c, s + 2.0, stroke);
            painter.circle_filled(c, 2.0, color);
        }
        SnapKind::Grid => {
            painter.line_segment([c - vec2(s, 0.0), c + vec2(s, 0.0)], stroke);
            painter.line_segment([c - vec2(0.0, s), c + vec2(0.0, s)], stroke);
        }
        SnapKind::Perpendicular => {
            // ⊥, standing on the snap point, with the square-corner mark.
            painter.line_segment([c - vec2(s + 1.0, 0.0), c + vec2(s + 1.0, 0.0)], stroke);
            painter.line_segment([c, c - vec2(0.0, 2.0 * s)], stroke);
            let corner = vec![
                c + vec2(0.0, -0.5 * s - 1.0),
                c + vec2(0.5 * s + 1.0, -0.5 * s - 1.0),
                c + vec2(0.5 * s + 1.0, 0.0),
            ];
            painter.add(egui::Shape::line(corner, stroke));
        }
        SnapKind::Tangent => {
            // A circle touching a line at the snap point.
            painter.circle_stroke(c + vec2(0.0, s), s, stroke);
            painter.line_segment([c - vec2(s + 3.0, 0.0), c + vec2(s + 3.0, 0.0)], stroke);
        }
    }
}

/// Where a click lands when an axis lock has moved it off the hovered snap target: a ring
/// with a dot.
pub fn landing_marker(painter: &egui::Painter, map: &ScreenMap, at: DVec2, color: Color32) {
    let c = map.to_screen(at);
    painter.circle_stroke(c, 5.0, Stroke::new(1.5, color));
    painter.circle_filled(c, 2.0, color);
}

/// Where a line from `from` through `at`, a place in `view`, leaves the view. None if `at`
/// isn't in it, or the two are one place.
pub fn edge_along(view: Rect, from: Pos2, at: Pos2) -> Option<Pos2> {
    let d = (at - from).normalized();
    if !view.contains(at) || d == egui::Vec2::ZERO {
        return None;
    }
    let out = |d: f32, at: f32, lo: f32, hi: f32| {
        if d.abs() < 1e-6 {
            f32::INFINITY
        } else {
            (if d > 0.0 { hi - at } else { lo - at }) / d
        }
    };
    let t = out(d.x, at.x, view.min.x, view.max.x).min(out(d.y, at.y, view.min.y, view.max.y));
    t.is_finite().then(|| at + d * t)
}

/// Where curves or guides cross, and the click lands: a ring round a bold X, heavier than the
/// other markers, so it shows among the lines that meet there. `settled` goes from 0, as the
/// point gets there, to 1: the ring closes in on it once, and stays.
fn intersection_mark(painter: &egui::Painter, c: Pos2, color: Color32, settled: f32) {
    let (arm, left) = (5.0, (1.0 - settled).powi(2));
    let ring = 9.0 + 11.0 * left;
    painter.circle_filled(c, 9.0, color.gamma_multiply(0.22));
    painter.circle_stroke(c, ring, Stroke::new(2.0 + left, color));
    for d in [vec2(arm, arm), vec2(arm, -arm)] {
        painter.line_segment([c - d, c + d], Stroke::new(2.0, color));
    }
}

/// How long an intersection's ring takes to close in, in seconds.
const SETTLE: f64 = 0.15;

/// Where the pointer is on an intersection: [`intersection_mark`] there, closing in on it when
/// it has just got there. `None`: it is on none.
pub fn intersection_marker(
    painter: &egui::Painter,
    map: &ScreenMap,
    at: Option<DVec2>,
    color: Color32,
) {
    let ctx = painter.ctx();
    let id = egui::Id::new("intersection_reached");
    let Some(at) = at else {
        ctx.data_mut(|d| d.remove::<(DVec2, f64)>(id));
        return;
    };
    let now = ctx.input(|i| i.time);
    let since = ctx.data_mut(|d| {
        let reached = d.get_temp_mut_or(id, (at, now));
        // (Worked out afresh each frame, the same place can differ by a hair.)
        if map.to_screen(reached.0).distance(map.to_screen(at)) > 0.5 {
            *reached = (at, now);
        }
        reached.1
    });
    let settled = ((now - since) / SETTLE).clamp(0.0, 1.0) as f32;
    if settled < 1.0 {
        ctx.request_repaint();
    }
    intersection_mark(painter, map.to_screen(at), color, settled);
}

/// The edge the Align tool lines things up with: lit in the active element's colour (what a
/// relation between picked things keeps), and tagged that it stays.
pub fn stays(
    painter: &egui::Painter,
    map: &ScreenMap,
    edge: [DVec2; 2],
    pointer: Option<DVec2>,
    colors: &OverlayColors,
) {
    let [r, g, b, _] = drift_render::Palette::themed(colors.dark).active;
    let color = Color32::from_rgb(r, g, b);
    let [a, b] = edge.map(|p| map.to_screen(p));
    painter.line_segment([a, b], Stroke::new(6.0, color.gamma_multiply(0.35)));
    painter.line_segment([a, b], Stroke::new(2.0, color));
    // The tag, at the middle of the part in view, on the side away from the pointer: what is
    // lined up lands on the other.
    let view = painter.clip_rect().shrink(24.0);
    let middle = view.clamp(a + (b - a) * 0.5);
    let square = (b - a).normalized().rot90();
    let here = pointer.map_or(square.y < 0.0, |p| (map.to_screen(p) - a).dot(square) < 0.0);
    let up = if here { square } else { -square };
    let font = egui::FontId::proportional(crate::theme::size::LABEL);
    let text = painter.layout_no_wrap("Stays".to_owned(), font, colors.label_fg);
    let pad = vec2(6.0, 2.0);
    let size = text.size() + 2.0 * pad;
    let at = middle + up * (8.0 + 0.5 * (size.x * up.x.abs() + size.y * up.y.abs()));
    let rect = Rect::from_center_size(at, size);
    painter.rect_filled(rect, 4.0, colors.label_bg);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, color), StrokeKind::Middle);
    painter.galley(rect.min + pad, text, colors.label_fg);
}

/// A point smart guides start from: a small +.
pub fn source_marker(painter: &egui::Painter, map: &ScreenMap, at: DVec2, color: Color32) {
    let c = map.to_screen(at);
    for arm in [egui::vec2(4.5, 0.0), egui::vec2(0.0, 4.5)] {
        painter.line_segment([c - arm, c + arm], Stroke::new(1.5, color));
    }
}

/// X's colour, and Y's.
const AXES: [Color32; 2] = [
    Color32::from_rgb(0xe8, 0x4a, 0x5f),
    Color32::from_rgb(0x7c, 0xc4, 0x4e),
];

/// A locked axis (0: X, 1: Y) through `at`, going `dir`: a line across the whole canvas.
pub fn axis_line(painter: &egui::Painter, map: &ScreenMap, at: DVec2, dir: DVec2, slot: usize) {
    // (From the place on it nearest the canvas's middle, however far off `at` is.)
    let middle = map.to_world(map.rect.center());
    let near = map.to_screen(at + dir * (middle - at).dot(dir));
    let reach = map.way(dir) * map.rect.size().length();
    let stroke = Stroke::new(1.5, AXES[slot].gamma_multiply(0.85));
    painter.line_segment([near - reach, near + reach], stroke);
}

/// The length of the axes drawn at a move's base point (points).
const LOCAL_AXIS: f32 = 40.0;

/// A line's axes at `at`, where X and Y go: a short arm each way a positive distance goes, with
/// its letter. `look` is the one locked, if any, the other then dim; or, both dim, that nothing
/// follows them now.
pub fn local_axes(
    painter: &egui::Painter,
    map: &ScreenMap,
    at: DVec2,
    dirs: [DVec2; 2],
    look: Result<Option<Axis>, ()>,
) {
    let locked = look.ok().flatten();
    let c = map.to_screen(at);
    for (slot, axis) in [Axis::X, Axis::Y].into_iter().enumerate() {
        let (dir, name) = (dirs[slot], ["X", "Y"][slot]);
        let lit = look.is_ok_and(|locked| locked.is_none_or(|l| l == axis));
        let color = AXES[slot].gamma_multiply(if lit { 1.0 } else { 0.35 });
        let width = if locked == Some(axis) { 3.0 } else { 2.0 };
        let way = map.way(dir);
        // (Clear of the base point's ring.)
        let ends = [c + way * 8.0, c + way * LOCAL_AXIS];
        painter.line_segment(ends, Stroke::new(width, color));
        // An arrowhead: along a locked axis's own line, it alone says which way is positive.
        let side = way.rot90();
        let (tip, back) = (c + way * (LOCAL_AXIS + 8.0), c + way * (LOCAL_AXIS - 3.0));
        let head = vec![tip, back + side * 5.0, back - side * 5.0];
        painter.add(egui::Shape::convex_polygon(head, color, Stroke::NONE));
        // Its letter: past the arrow, or beside it, off a locked axis's line.
        let letter = if locked == Some(axis) {
            c + way * LOCAL_AXIS - side * 13.0
        } else {
            tip + way * 8.0
        };
        painter.text(
            letter,
            egui::Align2::CENTER_CENTER,
            name,
            egui::FontId::proportional(12.0),
            color,
        );
    }
}

/// The coordinate base's very point, where its axes meet: a ring with a dot in it, clear of the
/// line or the block it is on. `lit`: X and Y follow it now.
pub fn base_centre(painter: &egui::Painter, map: &ScreenMap, at: DVec2, dark: bool, lit: bool) {
    let c = map.to_screen(at);
    let ink = Color32::from_gray(if dark { 0xff } else { 0x18 });
    let ink = ink.gamma_multiply(if lit { 1.0 } else { 0.45 });
    let ground = crate::theme::canvas(dark);
    painter.circle(c, 7.0, ground, Stroke::new(4.0, ground));
    painter.circle_stroke(c, 7.0, Stroke::new(1.5, ink));
    painter.circle_filled(c, 2.5, ink);
}

/// A line smart guides extend: lit along its length.
pub fn source_line(painter: &egui::Painter, map: &ScreenMap, [a, b]: [DVec2; 2], color: Color32) {
    let ends = [map.to_screen(a), map.to_screen(b)];
    painter.line_segment(ends, Stroke::new(4.0, color.gamma_multiply(0.35)));
}

/// Window selection draws a solid blue box; crossing selection a dashed green one.
pub fn selection_box(
    painter: &egui::Painter,
    map: &ScreenMap,
    rect: &Bounds,
    crossing: bool,
    colors: &OverlayColors,
) {
    let r = Rect::from_two_pos(map.to_screen(rect.min), map.to_screen(rect.max));
    let color = if crossing {
        colors.crossing
    } else {
        colors.window
    };
    painter.rect_filled(r, 0.0, color.gamma_multiply(0.12));
    let stroke = Stroke::new(1.0, color);
    if crossing {
        let path = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        dashed(painter, &path, stroke, 6.0, 4.0);
    } else {
        painter.rect_stroke(r, 0.0, stroke, StrokeKind::Middle);
    }
}

/// A selection lasso, styled as the selection box: a faint fill and a thin outline, solid for
/// a window lasso and dashed for a crossing one, closed from its last point to its first.
pub fn selection_lasso(
    painter: &egui::Painter,
    map: &ScreenMap,
    points: &[DVec2],
    crossing: bool,
    colors: &OverlayColors,
) {
    // On screen, points closer than a pixel and a half add nothing.
    let mut path: Vec<Pos2> = Vec::with_capacity(points.len() + 1);
    for p in points {
        let s = map.to_screen(*p);
        if path.last().is_none_or(|l| l.distance(s) >= 1.5) {
            path.push(s);
        }
    }
    let Some(&first) = path.first() else {
        return;
    };
    let color = if crossing {
        colors.crossing
    } else {
        colors.window
    };
    if let Some(mesh) = fill_mesh(&path, color.gamma_multiply(0.12)) {
        painter.add(egui::Shape::mesh(mesh));
    }
    path.push(first);
    let stroke = Stroke::new(1.0, color);
    if crossing {
        dashed(painter, &path, stroke, 6.0, 4.0);
    } else {
        painter.add(egui::Shape::line(path, stroke));
    }
}

/// The curvature combs' purple.
fn comb_ink(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0xd9, 0x8c, 0xff)
    } else {
        Color32::from_rgb(0x9b, 0x3c, 0xc8)
    }
}

/// A curvature comb ([`drift_edit::combs`]): a soft band between the curve and the line
/// through the quills' tips, hairline quills, that line itself, crisp on top, and a ring
/// where the curve starts to bend the other way.
pub fn curvature_comb(
    painter: &egui::Painter,
    map: &ScreenMap,
    comb: &drift_edit::combs::Comb,
    dark: bool,
) {
    let ink = comb_ink(dark);
    let clip = painter.clip_rect().expand(2.0);
    // The band: faint at the curve, fuller at the tips, so depth reads at a glance.
    let (low, high) = (ink.gamma_multiply(0.03), ink.gamma_multiply(0.20));
    for strip in &comb.strips {
        // (in pieces that share an end, to keep each mesh small)
        const PIECE: usize = 2048;
        for start in (0..strip.len().saturating_sub(1)).step_by(PIECE - 1) {
            let part = &strip[start..(start + PIECE).min(strip.len())];
            let mut mesh = egui::Mesh::default();
            for [base, tip] in part {
                mesh.colored_vertex(map.to_screen(*base), low);
                mesh.colored_vertex(map.to_screen(*tip), high);
            }
            for k in 0..part.len().saturating_sub(1) as u32 {
                let i = 2 * k;
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i + 1, i + 3, i + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    }
    let quill = Stroke::new(1.0, ink.gamma_multiply(0.42));
    painter.extend(comb.quills.iter().filter_map(|[base, tip]| {
        let (a, b) = (map.to_screen(*base), map.to_screen(*tip));
        clip.intersects(Rect::from_two_pos(a, b))
            .then(|| egui::Shape::line_segment([a, b], quill))
    }));
    let line = Stroke::new(1.5, ink);
    for strip in &comb.strips {
        let tips: Vec<Pos2> = strip.iter().map(|[_, tip]| map.to_screen(*tip)).collect();
        painter.add(egui::Shape::line(tips, line));
    }
    let mut last: Option<Pos2> = None;
    for at in &comb.inflections {
        let at = map.to_screen(*at);
        if last.is_none_or(|l| l.distance(at) >= 6.0) {
            painter.circle(at, 3.0, crate::theme::canvas(dark), line);
            last = Some(at);
        }
    }
}

/// How smoothly the curves run on at their joints (G0 to G3), a small tag at each on the
/// inside of the bend, where no comb is. G2 and G3, where the curvature matches, are in the
/// accent. A tag too near one drawn before it is left out.
pub fn continuity_tags(
    painter: &egui::Painter,
    map: &ScreenMap,
    joints: &[drift_edit::continuity::Joint],
    dark: bool,
) {
    use drift_edit::continuity::Continuity;
    /// From the joint to the middle of its tag.
    const OFF: f32 = 18.0;
    const APART: f32 = 24.0;
    let font = egui::FontId::new(crate::theme::size::CAPTION, crate::theme::bold());
    let mut drawn: Vec<Pos2> = Vec::new();
    for joint in joints {
        let at = map.to_screen(joint.at);
        // (The view may be turned, and its y goes down.)
        let way = map.to_screen(joint.at + joint.inside / map.camera.scale) - at;
        let middle = at + way.normalized() * OFF;
        if !painter.clip_rect().contains(at) || drawn.iter().any(|d| d.distance(middle) < APART) {
            continue;
        }
        drawn.push(middle);
        let ink = if joint.grade >= Continuity::G2 {
            crate::theme::accent(dark)
        } else {
            comb_ink(dark)
        };
        let text = painter.layout_no_wrap(joint.grade.label().to_owned(), font.clone(), ink);
        let chip = Rect::from_center_size(middle, text.size() + vec2(8.0, 2.0));
        painter.rect(
            chip,
            3.0,
            crate::theme::canvas(dark),
            Stroke::new(1.0, ink.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
        painter.galley(chip.center() - text.size() / 2.0, text, ink);
    }
}

/// The most corners a lasso's fill is cut into triangles for (past that, its outline alone).
const LASSO_FILL_MOST: usize = 600;

/// A simple polygon (concave or not) filled, cut into triangles by clipping ears; `None` if
/// it has too many corners or crosses itself so that no ear is left.
fn fill_mesh(path: &[Pos2], color: Color32) -> Option<egui::Mesh> {
    let n = path.len();
    if !(3..=LASSO_FILL_MOST).contains(&n) {
        return None;
    }
    let cross = |o: Pos2, a: Pos2, b: Pos2| (a - o).x * (b - o).y - (a - o).y * (b - o).x;
    let area: f32 = (0..n)
        .map(|i| cross(Pos2::ZERO, path[i], path[(i + 1) % n]))
        .sum();
    // Corners in the order that turns the way the polygon does (ears are convex that way).
    let mut left: Vec<usize> = (0..n).collect();
    if area < 0.0 {
        left.reverse();
    }
    let mut mesh = egui::Mesh::default();
    for p in path {
        mesh.colored_vertex(*p, color);
    }
    let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        cross(a, b, p) >= 0.0 && cross(b, c, p) >= 0.0 && cross(c, a, p) >= 0.0
    };
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&k| {
            let (a, b, c) = (left[(k + m - 1) % m], left[k], left[(k + 1) % m]);
            let (pa, pb, pc) = (path[a], path[b], path[c]);
            cross(pa, pb, pc) > 0.0
                && !left
                    .iter()
                    .any(|&j| j != a && j != b && j != c && inside(path[j], pa, pb, pc))
        })?;
        let (a, b, c) = (left[(ear + m - 1) % m], left[ear], left[(ear + 1) % m]);
        mesh.add_triangle(a as u32, b as u32, c as u32);
        left.remove(ear);
    }
    mesh.add_triangle(left[0] as u32, left[1] as u32, left[2] as u32);
    Some(mesh)
}

/// A modal move: a ring at the base point and a dashed line to where it has moved.
pub fn move_guide(
    painter: &egui::Painter,
    map: &ScreenMap,
    base: DVec2,
    to: Option<DVec2>,
    colors: &OverlayColors,
) {
    let b = map.to_screen(base);
    let stroke = Stroke::new(1.5, colors.snap);
    painter.circle_stroke(b, 6.0, stroke);
    painter.circle_filled(b, 2.0, colors.snap);
    if let Some(to) = to {
        let t = map.to_screen(to);
        dashed(painter, &[b, t], stroke, 5.0, 3.0);
        painter.circle_filled(t, 3.0, colors.snap);
    }
}

/// A block's base point: a small cross in a ring.
pub fn base_point(painter: &egui::Painter, map: &ScreenMap, at: DVec2, colors: &OverlayColors) {
    let c = map.to_screen(at);
    let stroke = Stroke::new(1.5, colors.snap);
    painter.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], stroke);
    painter.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 7.0)], stroke);
    painter.circle_stroke(c, 3.5, stroke);
}

/// A rotate in progress, for [`rotate_guide`]: see `Overlay::Rotate`.
pub struct RotateGuide {
    pub pivot: DVec2,
    pub from: DVec2,
    pub degrees: Option<f64>,
    pub pointer: DVec2,
    pub picking_reference: bool,
    pub referenced: bool,
}

/// The arc's radius in a rotate guide, and the least length of its rays (points).
const ROTATE_ARC: f32 = 46.0;
const ROTATE_RAY: f32 = ROTATE_ARC + 14.0;

/// The lines of a rotate guide on screen (#695), pivot at `c`: while the reference point
/// is picked, the line from the pivot to the pointer (`rubber`); while turning, the
/// reference ray (`from`, dashed) and the turned ray (`to`), each out to the reference
/// point and the pointer when they are further than the arc, so both points are joined
/// to the pivot.
#[derive(Debug, PartialEq)]
pub struct RotateRays {
    pub rubber: Option<[Pos2; 2]>,
    pub from: Option<[Pos2; 2]>,
    pub to: Option<[Pos2; 2]>,
}

pub fn rotate_rays(c: Pos2, guide: &RotateGuide, map: &ScreenMap) -> RotateRays {
    let pointer = map.to_screen(guide.pointer);
    let mut rays = RotateRays {
        rubber: None,
        from: None,
        to: None,
    };
    if guide.picking_reference {
        rays.rubber = Some([c, pointer]);
        return rays;
    }
    let Some(deg) = guide.degrees else {
        return rays;
    };
    let v = map.to_screen(guide.from) - c;
    let a0 = v.y.atan2(v.x);
    let dir = |a: f32| vec2(a.cos(), a.sin());
    // Screen angles turn clockwise, so a counter-clockwise turn is negative.
    let sweep = -((deg % 360.0).to_radians() as f32);
    // Out to the picked reference point, and to the pointer, where they are past the arc.
    let reach = if guide.referenced { v.length() } else { 0.0 };
    let len = ROTATE_RAY.max(reach).max((pointer - c).length());
    rays.from = Some([c, c + dir(a0) * ROTATE_RAY.max(reach)]);
    rays.to = Some([c, c + dir(a0 + sweep) * len]);
    rays
}

/// A rotate in progress: the pivot, the reference ray, the current ray and the arc between;
/// while the reference point is picked, a line from the pivot to the pointer.
pub fn rotate_guide(
    painter: &egui::Painter,
    map: &ScreenMap,
    guide: &RotateGuide,
    colors: &OverlayColors,
) {
    let c = map.to_screen(guide.pivot);
    let stroke = Stroke::new(1.2, colors.snap);
    painter.circle_stroke(c, 5.0, stroke);
    painter.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], stroke);
    painter.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], stroke);
    let rays = rotate_rays(c, guide, map);
    if let Some(line) = rays.rubber {
        dashed(
            painter,
            &line,
            Stroke::new(1.0, colors.snap.gamma_multiply(0.85)),
            4.0,
            3.0,
        );
    }
    let (Some(deg), Some(from), Some(to)) = (guide.degrees, rays.from, rays.to) else {
        return;
    };
    let r = ROTATE_ARC;
    let v = from[1] - c;
    let a0 = v.y.atan2(v.x);
    let dir = |a: f32| vec2(a.cos(), a.sin());
    // Screen angles turn clockwise, so a counter-clockwise turn is negative. Whole turns
    // (a typed 3600°, say) add nothing to the picture, and must not add points to it.
    let sweep = -((deg % 360.0).to_radians() as f32);
    dashed(
        painter,
        &from,
        Stroke::new(1.0, colors.snap.gamma_multiply(0.7)),
        4.0,
        3.0,
    );
    if guide.referenced {
        painter.circle_filled(map.to_screen(guide.from), 2.5, colors.snap);
    }
    painter.line_segment(to, stroke);
    let n = (sweep.abs() / 0.08).ceil().clamp(2.0, 128.0) as usize;
    let arc: Vec<Pos2> = (0..=n)
        .map(|k| c + dir(a0 + sweep * k as f32 / n as f32) * r)
        .collect();
    painter.add(egui::Shape::line(arc, stroke));
}

/// What a scale in progress (the Scale command) shows: see [`scale_guide`].
#[derive(Clone, Copy, Debug)]
pub struct ScaleGuide {
    pub base: DVec2,
    pub pointer: DVec2,
    pub reference: Option<(DVec2, DVec2)>,
    pub factor: Option<f64>,
}

/// A scale in progress: the base point marked as Rotate's pivot is and a line out to the
/// pointer; by reference, the reference's length instead (from its first point to its
/// second, or to the pointer setting the new length).
pub fn scale_guide(
    painter: &egui::Painter,
    map: &ScreenMap,
    guide: &ScaleGuide,
    colors: &OverlayColors,
) {
    let ScaleGuide {
        base,
        pointer,
        reference,
        factor,
    } = *guide;
    let c = map.to_screen(base);
    let stroke = Stroke::new(1.2, colors.snap);
    let faint = Stroke::new(1.0, colors.snap.gamma_multiply(0.7));
    painter.circle_stroke(c, 5.0, stroke);
    painter.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], stroke);
    painter.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], stroke);
    if let Some((a, b)) = reference {
        // (The reference: being picked, or the length it comes to as it scales.)
        let (a, b) = (map.to_screen(a), map.to_screen(b));
        painter.line_segment([a, b], stroke);
        painter.circle_filled(a, 2.5, colors.snap);
        painter.circle_filled(b, 2.5, colors.snap);
        if factor.is_none() {
            return;
        }
    }
    let p = map.to_screen(pointer);
    if factor.is_some() {
        painter.line_segment([c, p], stroke);
    } else {
        dashed(painter, &[c, p], faint, 4.0, 3.0);
    }
}

/// Fill a region (outline and holes) with a translucent colour.
pub fn region_fill(
    painter: &egui::Painter,
    map: &ScreenMap,
    region: &drift_geom::regions::Region,
    color: Color32,
) {
    region_fill_carried(painter, map, region, color, &|p| p);
}

/// Fill a region with a translucent colour where `carry` takes its points (a fill easing
/// into place, carried from where it was solved).
pub fn region_fill_carried(
    painter: &egui::Painter,
    map: &ScreenMap,
    region: &drift_geom::regions::Region,
    color: Color32,
    carry: &dyn Fn(DVec2) -> DVec2,
) {
    use lyon_tessellation::geometry_builder::simple_builder;
    use lyon_tessellation::math::point;
    use lyon_tessellation::path::Path;
    use lyon_tessellation::{FillOptions, FillTessellator, VertexBuffers};

    // Flatten arcs finely enough on screen (about 2 px of sagitta at most).
    let max_angle = 0.15;
    // Each ring is cut to the canvas (and a little round it) in f64 before it is made f32:
    // a region far off screen, or out at 1e150, would otherwise reach the GPU with infinite
    // vertices.
    let half = DVec2::new(f64::from(map.rect.width()), f64::from(map.rect.height())) * 0.5
        + DVec2::splat(8.0);
    let centre = map.rect.center();
    let mut builder = Path::builder();
    for lp in std::iter::once(&region.outer).chain(&region.holes) {
        let poly: Vec<DVec2> = lp
            .polygon(max_angle)
            .into_iter()
            .map(|p| map.camera.world_to_view(carry(p)))
            .collect();
        let poly = drift_render::clip_polygon(&poly, half);
        let Some(first) = poly.first() else {
            continue;
        };
        let to = |v: DVec2| point(centre.x + v.x as f32, centre.y + v.y as f32);
        builder.begin(to(*first));
        for p in &poly[1..] {
            builder.line_to(to(*p));
        }
        builder.close();
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_tessellation::math::Point, u16> = VertexBuffers::new();
    let ok = FillTessellator::new()
        .tessellate_path(
            &path,
            &FillOptions::default().with_fill_rule(lyon_tessellation::FillRule::EvenOdd),
            &mut simple_builder(&mut buffers),
        )
        .is_ok();
    if !ok {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for v in &buffers.vertices {
        mesh.colored_vertex(egui::pos2(v.x, v.y), color);
    }
    mesh.indices = buffers.indices.iter().map(|i| u32::from(*i)).collect();
    painter.add(egui::Shape::mesh(mesh));
}

/// A small rounded label centred on `at` (a fill marked as covering several areas).
pub fn badge(painter: &egui::Painter, at: Pos2, text: &str, fg: Color32, bg: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), egui::FontId::proportional(11.0), fg);
    let rect = egui::Rect::from_center_size(at, galley.size() + egui::vec2(10.0, 4.0));
    painter.rect(
        rect,
        4.0,
        bg,
        egui::Stroke::new(1.0, fg),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, fg);
}

/// A small text label with a background, offset from the cursor.
pub fn cursor_label(painter: &egui::Painter, at: Pos2, lines: &[String], colors: &OverlayColors) {
    let info = CursorInfo {
        notes: lines.to_vec(),
        ..Default::default()
    };
    cursor_hud(painter, at, &info, colors);
}

/// A value being typed beside the cursor: its name, the text so far, and a note (what an
/// expression comes to, or why it can't be used).
pub struct HudField {
    pub name: String,
    pub value: String,
    pub note: String,
    pub active: bool,
    pub error: bool,
}

/// What the cursor HUD shows: what the pointer snapped to, the tool's measurement, and the
/// values being typed (as AutoCAD's dynamic input).
#[derive(Default)]
pub struct CursorInfo {
    pub snap: Option<String>,
    pub notes: Vec<String>,
    pub fields: Vec<HudField>,
}

/// The cursor HUD: a small card beside the pointer in the theme's colours, flipped to the
/// pointer's other side near the canvas's edges.
pub fn cursor_hud(painter: &egui::Painter, at: Pos2, info: &CursorInfo, colors: &OverlayColors) {
    if info.snap.is_none() && info.notes.is_empty() && info.fields.is_empty() {
        return;
    }
    let size = crate::theme::size::LABEL;
    let fg = colors.label_fg;
    let weak = crate::theme::neutrals(colors.dark).secondary;
    let accent = crate::theme::accent(colors.dark);
    let error = crate::theme::error_color(colors.dark);
    let pad = vec2(8.0, 6.0);
    let line_h = 18.0;
    let field_h = 20.0;
    // Lay out every line first, to size the card.
    let snap = info.snap.as_ref().map(|s| {
        painter.layout_no_wrap(
            s.clone(),
            FontId::new(size, crate::theme::bold()),
            colors.snap,
        )
    });
    let notes: Vec<_> = info
        .notes
        .iter()
        .map(|n| painter.layout_no_wrap(n.clone(), FontId::proportional(size), fg))
        .collect();
    let fields: Vec<_> = info
        .fields
        .iter()
        .map(|f| {
            let name = painter.layout_no_wrap(f.name.clone(), FontId::proportional(size), weak);
            let value = painter.layout_no_wrap(f.value.clone(), FontId::proportional(size), fg);
            let note = painter.layout_no_wrap(
                f.note.clone(),
                FontId::proportional(crate::theme::size::CAPTION),
                if f.error { error } else { weak },
            );
            (name, value, note)
        })
        .collect();
    let name_w = fields
        .iter()
        .map(|(n, _, _)| n.size().x)
        .fold(0.0_f32, f32::max);
    let box_w = fields
        .iter()
        .map(|(_, v, _)| v.size().x + 16.0)
        .fold(64.0_f32, f32::max);
    let fields_w = fields
        .iter()
        .map(|(_, _, n)| {
            name_w
                + 8.0
                + box_w
                + if n.size().x > 0.0 {
                    8.0 + n.size().x
                } else {
                    0.0
                }
        })
        .fold(0.0_f32, f32::max);
    let width = snap
        .iter()
        .chain(notes.iter())
        .map(|g| g.size().x)
        .fold(fields_w, f32::max);
    let height = snap.as_ref().map_or(0.0, |_| line_h)
        + notes.len() as f32 * line_h
        + fields.len() as f32 * (field_h + 4.0);
    let card = vec2(width, height) + pad * 2.0;
    // Below and right of the pointer, unless that runs off the canvas.
    let clip = painter.clip_rect();
    let mut min = at + vec2(18.0, 18.0);
    if min.x + card.x > clip.right() - 4.0 {
        min.x = at.x - 18.0 - card.x;
    }
    if min.y + card.y > clip.bottom() - 4.0 {
        min.y = at.y - 18.0 - card.y;
    }
    let r = Rect::from_min_size(min, card);
    painter.rect_filled(r, crate::theme::radius::MENU, colors.label_bg);
    painter.rect_stroke(
        r,
        crate::theme::radius::MENU,
        Stroke::new(1.0, colors.label_border),
        StrokeKind::Inside,
    );
    let mut y = r.top() + pad.y;
    let x = r.left() + pad.x;
    let mid = |g: &std::sync::Arc<egui::Galley>, y: f32, h: f32| y + (h - g.size().y) / 2.0;
    if let Some(g) = snap {
        painter.galley(egui::pos2(x, mid(&g, y, line_h)), g, colors.snap);
        y += line_h;
    }
    for g in notes {
        painter.galley(egui::pos2(x, mid(&g, y, line_h)), g, fg);
        y += line_h;
    }
    for ((name, value, note), f) in fields.into_iter().zip(&info.fields) {
        painter.galley(egui::pos2(x, mid(&name, y, field_h)), name, weak);
        let b = Rect::from_min_size(egui::pos2(x + name_w + 8.0, y), vec2(box_w, field_h));
        painter.rect_filled(b, crate::theme::radius::CONTROL, colors.field_bg);
        let edge = if f.active {
            Stroke::new(1.5, accent)
        } else {
            Stroke::new(1.0, colors.label_border)
        };
        painter.rect_stroke(b, crate::theme::radius::CONTROL, edge, StrokeKind::Inside);
        let vx = b.left() + 8.0;
        let caret_x = vx + value.size().x + 1.0;
        painter.galley(egui::pos2(vx, mid(&value, y, field_h)), value, fg);
        if f.active {
            painter.line_segment(
                [
                    egui::pos2(caret_x, b.top() + 4.0),
                    egui::pos2(caret_x, b.bottom() - 4.0),
                ],
                Stroke::new(1.0, fg),
            );
        }
        if note.size().x > 0.0 {
            let c = if f.error { error } else { weak };
            painter.galley(egui::pos2(b.right() + 8.0, mid(&note, y, field_h)), note, c);
        }
        y += field_h + 4.0;
    }
}

/// Where the toast was painted this frame, in egui's memory (for whatever must keep clear
/// of it, and for the tests).
pub fn toast_rect_id() -> egui::Id {
    egui::Id::new("toast_rect")
}

/// What the sheet's toast said this frame, for the tests.
#[cfg(test)]
pub fn toast_text_id() -> egui::Id {
    egui::Id::new("toast_text")
}

/// What a toast is about, which its dot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// Something to know.
    Info,
    /// Something asked for was done (saved, exported, copied).
    Success,
    /// Something went wrong or can't be done.
    Error,
    /// A state that holds for as long as the message is up (drawing on a sheet's paper):
    /// worth a glance, not a fault.
    Standing,
}

impl ToastKind {
    /// The kind of a status message: what went wrong; else what says a thing was done, by
    /// how it starts ("Saved as…", "Exported…"); else something to know.
    pub fn of(text: &str, error: bool) -> Self {
        const DONE: [&str; 11] = [
            "Saved",
            "Exported",
            "Copied",
            "Pasted",
            "Opened",
            "Imported",
            "Added",
            "Converted",
            "Pinned",
            "Removed",
            "Purged",
        ];
        if error {
            Self::Error
        } else if DONE.iter().any(|word| {
            text.strip_prefix(word)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        }) {
            Self::Success
        } else {
            Self::Info
        }
    }

    /// The dot's colour: the theme's green for what was done, its red for what went wrong,
    /// and the quiet secondary tone for the rest. Never the accent, which marks what is
    /// current or picked.
    pub fn dot(self, dark: bool) -> Color32 {
        match self {
            Self::Info => crate::theme::neutrals(dark).secondary,
            Self::Success => crate::theme::ok_color(dark),
            Self::Error => crate::theme::error_color(dark),
            Self::Standing => crate::theme::warning_color(dark),
        }
    }
}

/// How far a toast stays from the canvas's foot, and from what it keeps clear of.
const TOAST_FOOT: f32 = 24.0;
const TOAST_GAP: f32 = 8.0;

/// A transient message at the foot of the canvas, fading out as `fade` goes from 1 to 0: a
/// raised card in the theme's colours, with a dot that says what kind of message it is.
/// Where its usual place would touch `avoid` (the quick-constrain bar) it sits above that
/// instead. Returns where it was painted.
pub fn toast(
    painter: &egui::Painter,
    rect: Rect,
    avoid: Option<Rect>,
    text: &str,
    kind: ToastKind,
    dark: bool,
    fade: f32,
) -> Rect {
    let n = crate::theme::neutrals(dark);
    let radius = crate::theme::radius::MENU;
    let (galley, mut r) = toast_layout(painter, rect, text, n.text.gamma_multiply(fade));
    let (at, size) = (r.min, r.size());
    if let Some(avoid) = avoid
        && r.expand(TOAST_GAP - 0.5).intersects(avoid)
    {
        // Above it; or, with no room there, under it.
        let above = avoid.top() - TOAST_GAP - size.y;
        let top = if above >= rect.top() + TOAST_GAP {
            above
        } else {
            avoid.bottom() + TOAST_GAP
        };
        r = Rect::from_min_size(egui::pos2(at.x, top), size);
    }
    // (Lifted like a menu: a soft shadow under it.)
    painter.add(
        egui::epaint::Shadow {
            offset: [0, 3],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha((if dark { 110.0 } else { 44.0 } * fade) as u8),
        }
        .as_shape(r, radius),
    );
    painter.rect_filled(r, radius, n.raised.gamma_multiply(fade));
    painter.rect_stroke(
        r,
        radius,
        Stroke::new(1.0, n.control_border.gamma_multiply(fade)),
        StrokeKind::Inside,
    );
    let dot = kind.dot(dark);
    // (Beside the first line of a message that wraps.)
    let first = galley
        .rows
        .first()
        .map_or(galley.size().y, |row| row.height());
    let text_top = r.center().y - galley.size().y / 2.0;
    painter.circle_filled(
        egui::pos2(r.left() + 15.0, text_top + first / 2.0 + 0.5),
        3.5,
        dot.gamma_multiply(fade),
    );
    painter.galley(
        egui::pos2(r.left() + 28.0, text_top),
        galley,
        n.text.gamma_multiply(fade),
    );
    r
}

/// A toast's text laid out, and its usual place at the foot of `rect`.
fn toast_layout(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    color: Color32,
) -> (std::sync::Arc<egui::Galley>, Rect) {
    let wrap = (rect.width() * 0.7).clamp(120.0, 560.0);
    let galley = painter.layout(
        text.to_owned(),
        FontId::proportional(crate::theme::size::BODY),
        color,
        wrap,
    );
    let size = vec2(galley.size().x + 42.0, (galley.size().y + 16.0).max(32.0));
    let at = egui::pos2(
        rect.center().x - size.x / 2.0,
        rect.bottom() - TOAST_FOOT - size.y,
    );
    (galley, Rect::from_min_size(at, size))
}

/// Where a toast saying `text` would be painted at the foot of `rect`, with nothing to
/// keep clear of.
pub fn toast_place(painter: &egui::Painter, rect: Rect, text: &str) -> Rect {
    toast_layout(painter, rect, text, Color32::PLACEHOLDER).1
}

/// A small curved arrow: what dragging here does is turn.
pub fn turn_glyph(painter: &egui::Painter, at: Pos2, color: Color32) {
    let r = 6.0;
    let stroke = Stroke::new(1.5, color);
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = std::f32::consts::PI * (0.15 + 1.2 * i as f32 / 12.0);
            at + vec2(a.cos(), -a.sin()) * r
        })
        .collect();
    let tip = arc[arc.len() - 1];
    painter.add(egui::Shape::line(arc, stroke));
    painter.line_segment([tip, tip + vec2(-3.5, -1.0)], stroke);
    painter.line_segment([tip, tip + vec2(0.5, -3.5)], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rotating by reference (#695): while the reference point is picked, a line runs from
    /// the pivot to the pointer; once it is picked, the reference ray reaches it and the
    /// turned ray reaches the pointer, however far out they are.
    #[test]
    fn rotate_by_reference_draws_lines_to_its_points() {
        let map = ScreenMap {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            camera: Camera::default(),
        };
        let c = map.to_screen(DVec2::ZERO);
        let mut guide = RotateGuide {
            pivot: DVec2::ZERO,
            from: DVec2::X,
            degrees: None,
            pointer: DVec2::new(30.0, 40.0),
            picking_reference: true,
            referenced: false,
        };
        let rays = rotate_rays(c, &guide, &map);
        assert_eq!(rays.rubber, Some([c, map.to_screen(guide.pointer)]));
        assert_eq!((rays.from, rays.to), (None, None));
        // Picked at (50, 0); the pointer is at (0, 60), so the turn is 90 degrees.
        guide.picking_reference = false;
        guide.referenced = true;
        guide.from = DVec2::new(50.0, 0.0);
        guide.pointer = DVec2::new(0.0, 60.0);
        guide.degrees = Some(90.0);
        let rays = rotate_rays(c, &guide, &map);
        assert_eq!(rays.rubber, None);
        let near = |a: Pos2, b: Pos2| (a - b).length() < 0.01;
        let [_, from] = rays.from.expect("the reference ray");
        assert!(near(from, map.to_screen(guide.from)), "{from:?}");
        let [_, to] = rays.to.expect("the turned ray");
        assert!(near(to, map.to_screen(guide.pointer)), "{to:?}");
        // Absolute angles (no reference picked): short rays, as before.
        guide.referenced = false;
        guide.from = DVec2::new(1.0, 0.0);
        guide.pointer = DVec2::new(0.0, 1.0);
        let rays = rotate_rays(c, &guide, &map);
        let [_, from] = rays.from.unwrap();
        assert!(((from - c).length() - ROTATE_RAY).abs() < 0.01);
    }

    fn ends(shapes: &[egui::Shape]) -> Vec<[Pos2; 2]> {
        shapes
            .iter()
            .map(|s| match s {
                egui::Shape::LineSegment { points, .. } => *points,
                other => panic!("a dash is a segment, not {other:?}"),
            })
            .collect()
    }

    /// A toast's dot is green for what was done, red for what went wrong and a quiet grey
    /// for the rest: never the accent, in any look.
    #[test]
    fn a_toasts_dot_is_never_the_accent() {
        assert_eq!(
            ToastKind::of("Saved as Plate.drift", false),
            ToastKind::Success
        );
        assert_eq!(ToastKind::of("Copied 3 curves", false), ToastKind::Success);
        assert_eq!(ToastKind::of("Nothing to undo", false), ToastKind::Info);
        // (A word that only starts like one of them isn't it.)
        assert_eq!(ToastKind::of("Addedness", false), ToastKind::Info);
        assert_eq!(
            ToastKind::of("Saved nothing: the disk is full", true),
            ToastKind::Error
        );
        for dark in [true, false] {
            let accent = crate::theme::accent(dark);
            let dots = [ToastKind::Info, ToastKind::Success, ToastKind::Error].map(|k| k.dot(dark));
            assert!(dots.iter().all(|dot| *dot != accent), "{dots:?}");
            assert_eq!(dots[0], crate::theme::neutrals(dark).secondary);
            assert_eq!(dots[1], crate::theme::ok_color(dark));
            assert_eq!(dots[2], crate::theme::error_color(dark));
        }
    }

    #[test]
    fn dashes_cost_only_what_shows() {
        let clip = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 100.0));
        let stroke = Stroke::new(1.0, Color32::WHITE);
        // A frame side a hundred million pixels long, zoomed far in: only the dashes on the
        // canvas (padded by the stroke) are made.
        let far = [Pos2::new(-5.0e7, 50.0), Pos2::new(5.0e7, 50.0)];
        let shown = ends(&dashes(&far, clip, stroke, 6.0, 4.0));
        assert!((10..=12).contains(&shown.len()), "{}", shown.len());
        assert!(
            shown
                .iter()
                .flatten()
                .all(|p| (-3.0..=103.0).contains(&p.x))
        );
        // Dashes keep their places along the path, wherever it is cut: the same as the
        // uncut path's, where both show.
        let path = [
            Pos2::new(-37.0, 20.0),
            Pos2::new(60.0, 20.0),
            Pos2::new(60.0, 90.0),
        ];
        let wide = Rect::from_min_max(Pos2::new(-100.0, -100.0), Pos2::new(200.0, 200.0));
        let all = ends(&dashes(&path, wide, stroke, 6.0, 4.0));
        let cut = ends(&dashes(&path, clip, stroke, 6.0, 4.0));
        let within = |p: Pos2, [c, d]: [Pos2; 2]| {
            (c.distance(p) + p.distance(d) - c.distance(d)).abs() < 1e-3
        };
        for [a, b] in &cut {
            assert!(
                all.iter()
                    .any(|dash| within(*a, *dash) && within(*b, *dash)),
                "{a:?} to {b:?} isn't where the uncut path has a dash"
            );
        }
        assert!(
            dashes(
                &[Pos2::new(-50.0, -50.0), Pos2::new(-10.0, -60.0)],
                clip,
                stroke,
                6.0,
                4.0
            )
            .is_empty()
        );
    }
    /// A piece of a path cropped at a view's window (#258), dashed from how far along the
    /// whole path it starts, has its dashes where the whole path has them.
    /// A centre line's short dash is drawn too, and a phantom line's two.
    #[test]
    fn center_and_phantom_dashes_differ() {
        let path = [Pos2::new(0.0, 0.0), Pos2::new(39.0, 0.0)];
        let clip = Rect::from_min_max(Pos2::new(-9.0, -9.0), Pos2::new(99.0, 9.0));
        let drawn = |t: drift_core::LineType| -> Vec<[f32; 2]> {
            let pattern: Vec<f32> = t.paper_dashes().iter().map(|v| *v as f32).collect();
            let stroke = Stroke::new(1.0, Color32::BLACK);
            let shapes = dashes_from(&path, clip, stroke, &pattern, 0.0);
            let ends = shapes.iter().map(|s| match s {
                egui::Shape::LineSegment { points, .. } => points.map(|p| p.x),
                other => panic!("a dash: {other:?}"),
            });
            ends.collect()
        };
        assert_eq!(
            drawn(drift_core::LineType::Center),
            [
                [0.0, 12.0],
                [13.5, 15.0],
                [16.5, 28.5],
                [30.0, 31.5],
                [33.0, 39.0]
            ]
        );
        assert_eq!(
            drawn(drift_core::LineType::Phantom),
            [
                [0.0, 12.0],
                [13.5, 15.0],
                [16.5, 18.0],
                [19.5, 31.5],
                [33.0, 34.5],
                [36.0, 37.5]
            ]
        );
    }

    #[test]
    fn a_cropped_piece_dashes_from_where_it_starts() {
        let clip = Rect::from_min_max(Pos2::new(-100.0, -100.0), Pos2::new(300.0, 300.0));
        let stroke = Stroke::new(1.0, Color32::WHITE);
        let whole = [
            Pos2::new(0.0, 20.0),
            Pos2::new(60.0, 20.0),
            Pos2::new(60.0, 90.0),
        ];
        // From 23.5 along.
        let piece = [Pos2::new(23.5, 20.0), whole[1], whole[2]];
        let all = ends(&dashes(&whole, clip, stroke, 6.0, 4.0));
        let cut = ends(&dashes_from(&piece, clip, stroke, &[6.0, 4.0], 23.5));
        let unshifted = ends(&dashes(&piece, clip, stroke, 6.0, 4.0));
        let within = |p: Pos2, [c, d]: [Pos2; 2]| {
            (c.distance(p) + p.distance(d) - c.distance(d)).abs() < 1e-3
        };
        let matches = |dashes: &[[Pos2; 2]]| {
            dashes.iter().all(|[a, b]| {
                all.iter()
                    .any(|dash| within(*a, *dash) && within(*b, *dash))
            })
        };
        assert!(matches(&cut));
        // Every whole dash past the piece's start is there.
        assert_eq!(
            cut.len(),
            all.iter().filter(|[_, b]| b.x > 23.5 || b.y > 20.0).count()
        );
        // (From 0, they'd be out of step.)
        assert!(!matches(&unshifted));
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn a_line_leaves_the_view_at_its_edge() {
        let view = Rect::from_min_max(Pos2::new(10.0, 10.0), Pos2::new(110.0, 60.0));
        let p = Pos2::new;
        let near = |a: Option<Pos2>, b: Pos2| a.is_some_and(|a| a.distance(b) < 1e-3);
        assert!(near(
            edge_along(view, p(20.0, 30.0), p(40.0, 30.0)),
            p(110.0, 30.0)
        ));
        assert!(near(
            edge_along(view, p(40.0, 50.0), p(40.0, 30.0)),
            p(40.0, 10.0)
        ));
        assert!(near(
            edge_along(view, p(20.0, 20.0), p(30.0, 30.0)),
            p(60.0, 60.0)
        ));
        // The other end can be out of view; the one dragged can't.
        assert!(near(
            edge_along(view, p(-500.0, 30.0), p(40.0, 30.0)),
            p(110.0, 30.0)
        ));
        assert_eq!(edge_along(view, p(20.0, 30.0), p(400.0, 30.0)), None);
        assert_eq!(edge_along(view, p(20.0, 30.0), p(20.0, 30.0)), None);
    }
}
