//! The flags of section and elevation marks: a circle holding the mark's label (and the sheet
//! it is drawn on), with a wedge pointing the way the mark looks. The wedge's straight sides
//! are tangent to the circle, so circle and wedge read as one teardrop with no corner where
//! they meet. Three styles ([`MarkStyle`]): a ring with a solid wedge, the whole teardrop
//! solid with its text cut out in the paper's colour, and a ring with the sheet written
//! beside it. Text always stands upright, whichever way the mark looks.
//!
//! Everything is laid out in screen space (logical points, y down), like the rest of an
//! annotation, and drawn by [`crate::notes::paint_annotation`] on screen and on the page.

use drift_core::MarkStyle;
use eframe::egui::{self, Pos2, Rect, Vec2, vec2};

use crate::notes::{Mark, NoteText};

/// How far the wedge's tip is from the circle's centre, in radii.
pub const TIP: f32 = 1.7;

/// The radius of a flag's circle for a text size (logical points).
pub fn flag_radius(font: f32) -> f32 {
    font * 1.15 + 3.0
}

/// The clear gap between the end of a section's cutting line and its flag's circle.
pub fn line_gap(r: f32) -> f32 {
    (0.25 * r).max(3.0)
}

/// The angle at the centre between the way the mark looks and each point where a side of the
/// wedge touches the circle: a tangent from the tip meets the radius at a right angle, so
/// its cosine is the radius over the tip's distance.
fn tangent_angle() -> f32 {
    (1.0 / TIP).acos()
}

/// The point at `angle` round the circle from `look` (towards `look.rot90()`).
fn on_circle(c: Pos2, r: f32, look: Vec2, angle: f32) -> Pos2 {
    c + (look * angle.cos() + look.rot90() * angle.sin()) * r
}

/// Where the wedge's sides touch the circle at `c` of radius `r`, for a wedge pointing along
/// `look` (a unit vector).
#[cfg(test)]
pub fn tangent_points(c: Pos2, r: f32, look: Vec2) -> [Pos2; 2] {
    let t = tangent_angle();
    [on_circle(c, r, look, t), on_circle(c, r, look, -t)]
}

/// The tip of the wedge.
pub fn tip(c: Pos2, r: f32, look: Vec2) -> Pos2 {
    c + look * (TIP * r)
}

/// Steps for an arc of `sweep` radians at radius `r`: about 2.5 points each, enough to stay
/// round when a sheet's flag is zoomed onto the canvas.
fn steps(r: f32, sweep: f32) -> usize {
    ((r * sweep / 2.5).ceil() as usize).clamp(48, 160)
}

/// The teardrop's outline: the tip, a tangent point, round the far side of the circle to the
/// other tangent point (the polygon closes back to the tip). Convex, and its straight sides
/// leave the circle along its tangents.
pub fn teardrop(c: Pos2, r: f32, look: Vec2) -> Vec<Pos2> {
    let t = tangent_angle();
    let sweep = std::f32::consts::TAU - 2.0 * t;
    let n = steps(r, sweep);
    let mut points = Vec::with_capacity(n + 2);
    points.push(tip(c, r, look));
    points.extend((0..=n).map(|i| on_circle(c, r, look, t + sweep * i as f32 / n as f32)));
    points
}

/// The circle as a closed line (its first point repeated at the end).
pub fn circle(c: Pos2, r: f32) -> Vec<Pos2> {
    let n = steps(r, std::f32::consts::TAU);
    (0..=n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Triangles that fill the band between `outer` and `hole`, two convex outlines round a
/// common middle with `hole` inside `outer` (a ring flag's teardrop less its paper): for
/// outputs that fill with triangles and can't leave a hole (DXF R12's solids).
pub fn band_triangles(outer: &[Pos2], hole: &[Pos2]) -> Vec<[Pos2; 3]> {
    let (n, m) = (outer.len(), hole.len());
    if n < 3 || m < 3 {
        return Vec::new();
    }
    let c = hole.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / m as f32;
    let c = c.to_pos2();
    // Each outline in order of angle round the middle, from its lowest, the angles unwrapped
    // so they rise through one turn (whichever way round the outline was given).
    let sorted = |points: &[Pos2]| -> Vec<(f32, Pos2)> {
        let mut v: Vec<(f32, Pos2)> = points
            .iter()
            .map(|p| ((p.y - c.y).atan2(p.x - c.x), *p))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    // The outline's long sides (a wedge's) in steps no longer than the hole's, so each
    // triangle joins near neighbours (one corner far along a side would reach over the hole's
    // curve, into its neighbours).
    let step = (0..m)
        .map(|k| (hole[(k + 1) % m] - hole[k]).length())
        .sum::<f32>()
        / m as f32;
    let mut dense = Vec::with_capacity(n * 2);
    for k in 0..n {
        let (a, b) = (outer[k], outer[(k + 1) % n]);
        let pieces = ((b - a).length() / step.max(1e-6))
            .ceil()
            .clamp(1.0, 1000.0) as usize;
        dense.extend((0..pieces).map(|q| a + (b - a) * (q as f32 / pieces as f32)));
    }
    let n = dense.len();
    let (o, h) = (sorted(&dense), sorted(hole));
    let angle = |v: &[(f32, Pos2)], k: usize| {
        if k < v.len() {
            v[k].0
        } else {
            v[k - v.len()].0 + std::f32::consts::TAU
        }
    };
    let mut triangles = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0, 0);
    // March round both at once, each step a triangle with an edge on one outline and its
    // third corner on the other.
    while i < n || j < m {
        let step_outer = j == m || (i < n && angle(&o, i + 1) <= angle(&h, j + 1));
        if step_outer {
            triangles.push([o[i].1, o[(i + 1) % n].1, h[j % m].1]);
            i += 1;
        } else {
            triangles.push([o[i % n].1, h[j].1, h[(j + 1) % m].1]);
            j += 1;
        }
    }
    triangles
}

/// Which side of the ring a caption goes: away from the wedge, so right unless the wedge
/// points mostly right. `true` for the right.
pub fn caption_on_right(look: Vec2) -> bool {
    look.x <= look.y.abs()
}

/// [`caption_on_right`] for a flag at the end of a section's cutting line, `line` the way
/// from the flag to the line: away from a line that runs mostly across (the wedge, square to
/// it, then points up or down), else away from the wedge.
pub fn caption_side(look: Vec2, line: Option<Vec2>) -> bool {
    match line {
        Some(l) if l.x.abs() > l.y.abs() => l.x < 0.0,
        _ => caption_on_right(look),
    }
}

/// Where text is anchored across: its middle, or its left or right end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    Middle,
    Left,
    Right,
}

/// Text in the drafting font at `size`, as it is painted.
fn set(painter: &egui::Painter, text: &str, size: f32, bold: bool) -> std::sync::Arc<egui::Galley> {
    painter.layout_no_wrap(
        text.to_owned(),
        crate::fonts::drafting_font(size, bold),
        egui::Color32::WHITE,
    )
}

/// `size`, or smaller so the text is no wider than `width`.
fn fit(painter: &egui::Painter, text: &str, size: f32, bold: bool, width: f32) -> f32 {
    let w = set(painter, text, size, bold).size().x;
    if w > width && w > 0.0 {
        size * width / w
    } else {
        size
    }
}

/// How far below the top of its box laid-out text's baseline is.
fn baseline(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
        .unwrap_or(galley.size().y * 0.8)
}

/// Upright text whose capitals are centred on `at`'s height (so a label sits optically in the
/// middle of its circle, whatever the font's descent), anchored across by `anchor`.
fn caps_at(
    painter: &egui::Painter,
    text: &str,
    at: Pos2,
    anchor: Anchor,
    size: f32,
    bold: bool,
) -> NoteText {
    let galley = set(painter, text, size, bold);
    let box_size = galley.size();
    let baseline = baseline(&galley);
    let cap = size * drift_draft::font::cap_ratio() as f32;
    // The box's top, so the capitals' middle (baseline less half their height) is at `at`.
    let top = at.y - (baseline - cap / 2.0);
    let left = match anchor {
        Anchor::Middle => at.x - box_size.x / 2.0,
        Anchor::Left => at.x,
        Anchor::Right => at.x - box_size.x,
    };
    let rect = Rect::from_min_size(egui::pos2(left, top), box_size);
    NoteText {
        text: text.to_owned(),
        center: rect.center(),
        angle: 0.0,
        rect,
        size,
        bold,
        italic: false,
        wrap: f32::INFINITY,
        align: egui::Align::Center,
        first_line: box_size.y,
        last_line: box_size.y,
        first_width: box_size.x,
    }
}

/// How thick a ring is: a solid band inside the circle, as heavy as a bold label's stems,
/// so ring and wedge read as one teardrop (a hairline circle looks pencilled next to the
/// solid wedge).
pub fn ring_width(r: f32) -> f32 {
    (0.08 * r).max(1.0)
}

/// How thick the rule between a ring's label and sheet is.
fn rule_width(r: f32) -> f32 {
    (0.045 * r).max(1.0)
}

/// The clear margin between text and the inside of its circle.
fn margin(r: f32) -> f32 {
    0.08 * r
}

/// How wide text whose capitals reach `reach` from the centre (above or below it) can be in
/// a circle of radius `inner`, keeping [`margin`] clear of it at the capitals' corners.
fn room(inner: f32, reach: f32, r: f32) -> f32 {
    let half = (inner * inner - reach * reach).max(0.0).sqrt();
    (2.0 * (half - margin(r))).max(0.0)
}

/// The size, no larger than `size`, at which `text`'s capitals centred `y` from a circle's
/// middle (radius `inner`) fit inside it: the capitals' corners stay [`margin`] clear of
/// the circle. (Smaller text is also lower: the fit is found by a few steps.)
fn fit_in(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    bold: bool,
    y: f32,
    inner: f32,
    r: f32,
) -> f32 {
    let cap = drift_draft::font::cap_ratio() as f32;
    let mut s = size;
    for _ in 0..4 {
        let reach = y.abs() + s * cap / 2.0;
        s = fit(painter, text, size, bold, room(inner, reach, r)).min(s);
    }
    s
}

/// Lay out a flag at `c` looking along `look` (a unit vector on screen), reading `label` and,
/// if not empty, `sheet`, for text of size `font`: its pieces in drawing order. `line` is
/// the way from the flag to its cutting line (a section's), which a caption keeps clear of.
///
/// Text inside the circle always fits inside it: the label is as large as the circle holds
/// (smaller when long), and the sheet under it no more than [`SHEET_TO_LABEL`] of the
/// label's size, smaller only as a long sheet needs to stay inside.
#[allow(clippy::too_many_arguments)]
pub fn flag(
    painter: &egui::Painter,
    style: MarkStyle,
    c: Pos2,
    look: Vec2,
    line: Option<Vec2>,
    label: &str,
    sheet: &str,
    font: f32,
    marks: &mut Vec<Mark>,
) {
    let r = flag_radius(font);
    let label = match label.trim() {
        "" => " ",
        l => l,
    };
    let sheet = sheet.trim();
    let outline = teardrop(c, r, look);
    // The inside of the circle the text has.
    let inner = if style == MarkStyle::Solid {
        marks.push(Mark::Solid(outline));
        r
    } else {
        // The teardrop with paper inside a band round the circle: the ring and the wedge are
        // one shape, so they meet along the tangents with nothing to hide.
        let inner = r - ring_width(r);
        let hole = circle(c, inner);
        marks.push(Mark::Band {
            outer: outline,
            hole: hole[..hole.len() - 1].to_vec(),
        });
        inner
    };
    // Text in the ring's ink, or cut out of the solid teardrop.
    let ink = |t: NoteText| {
        let size = t.size;
        if style == MarkStyle::Solid {
            Mark::PaperText(t, size)
        } else {
            Mark::Text(t, size)
        }
    };
    if sheet.is_empty() || style == MarkStyle::Caption {
        // The label alone, as large as the ring holds with a margin.
        let size = fit_in(painter, label, 0.95 * r, true, 0.0, inner, r);
        marks.push(ink(caps_at(painter, label, c, Anchor::Middle, size, true)));
        if !sheet.is_empty() {
            // The sheet beside the ring, away from the wedge, level with its middle: outside
            // it, so as large as other annotation text whatever its length.
            let gap = (0.35 * r).max(6.0);
            let size = (0.5 * r).max(sheet_size(r, font));
            let (at, anchor) = if caption_side(look, line) {
                (c + vec2(r + gap, 0.0), Anchor::Left)
            } else {
                (c - vec2(r + gap, 0.0), Anchor::Right)
            };
            let t = caps_at(painter, sheet, at, anchor, size, false);
            marks.push(Mark::Text(t, size));
        }
        return;
    }
    // The label over the sheet: over a short rule inside the ring, or (cut out of the solid
    // teardrop) with no rule, a little closer.
    let (up, down) = if style == MarkStyle::Ring {
        let (half, t) = (0.55 * r, rule_width(r) / 2.0);
        marks.push(Mark::Solid(vec![
            c + vec2(-half, -t),
            c + vec2(half, -t),
            c + vec2(half, t),
            c + vec2(-half, t),
        ]));
        (0.38 * r, 0.3 * r)
    } else {
        (0.3 * r, 0.3 * r)
    };
    let label_size = fit_in(painter, label, 0.7 * r, true, -up, inner, r);
    let at = c - vec2(0.0, up);
    marks.push(ink(caps_at(
        painter,
        label,
        at,
        Anchor::Middle,
        label_size,
        true,
    )));
    // The sheet ranks under the label by size as well as weight, and is no smaller than
    // the mark's text less a quarter where the label leaves room (zoomed out, so it is set
    // rather than greeked as long as other annotation text is).
    let nominal = sheet_size(r, font).min(SHEET_TO_LABEL * label_size);
    let size = fit_in(painter, sheet, nominal, false, down, inner, r);
    let at = c + vec2(0.0, down);
    marks.push(ink(caps_at(
        painter,
        sheet,
        at,
        Anchor::Middle,
        size,
        false,
    )));
}

/// Lay out a grid line's bubble: a ring just past `end`, `out` the way the line runs there (a
/// unit vector), holding `name` as large as it fits. `side` sets it to one side, the line going
/// on to it by an elbow.
pub fn bubble(
    painter: &egui::Painter,
    end: Pos2,
    out: Vec2,
    side: Vec2,
    name: &str,
    font: f32,
    marks: &mut Vec<Mark>,
) {
    let r = flag_radius(font);
    let by = side.length();
    let foot = if by > 0.0 {
        // Aslant to the side, then on the way the line went.
        let elbow = end + out * by + side;
        let foot = elbow + out * (0.5 * r);
        marks.push(Mark::Stroke(vec![end, elbow, foot]));
        foot
    } else {
        end
    };
    let c = foot + out * r;
    let inner = r - ring_width(r);
    let ring = |r: f32| {
        let mut points = circle(c, r);
        points.pop();
        points
    };
    marks.push(Mark::Band {
        outer: ring(r),
        hole: ring(inner),
    });
    let name = name.trim();
    if !name.is_empty() {
        let size = fit_in(painter, name, 0.95 * r, true, 0.0, inner, r);
        let text = caps_at(painter, name, c, Anchor::Middle, size, true);
        marks.push(Mark::Text(text, size));
    }
}

/// The largest a sheet inside the circle is set, as a share of its label's size.
const SHEET_TO_LABEL: f32 = 0.65;

/// The size a sheet is set at, inside the circle or beside it, before it ranks under its
/// label or shrinks to fit: about two fifths of the radius, and no smaller than the mark's
/// text less a quarter.
fn sheet_size(r: f32, font: f32) -> f32 {
    (0.42 * r).max(0.72 * font)
}

/// A small picture of a mark in `style` (for choosing one): a flag pointing left, reading
/// "A" over "2", in the text colour on `paper`.
pub fn preview(ui: &mut egui::Ui, style: MarkStyle, paper: egui::Color32) -> egui::Response {
    let r = 8.0;
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 20.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        let c = egui::pos2(rect.left() + TIP * r + 1.5, rect.center().y);
        let mut marks = Vec::new();
        let font = (r - 3.0) / 1.15;
        flag(
            &painter,
            style,
            c,
            vec2(-1.0, 0.0),
            None,
            "A",
            "2",
            font,
            &mut marks,
        );
        let ink = ui.visuals().text_color();
        crate::notes::paint_marks(&painter, &marks, ink, paper);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unit vectors all the way round.
    fn looks() -> impl Iterator<Item = Vec2> {
        (0..72).map(|k| {
            let a = (k as f32 * 5.0 + 1.0).to_radians();
            vec2(a.cos(), a.sin())
        })
    }

    fn painter() -> egui::Painter {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        egui::Painter::new(
            ctx,
            egui::LayerId::background(),
            Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0)),
        )
    }

    #[test]
    fn the_wedge_leaves_the_circle_along_its_tangents() {
        let (c, r) = (egui::pos2(40.0, -25.0), 17.5);
        for look in looks() {
            let tip = tip(c, r, look);
            for t in tangent_points(c, r, look) {
                // On the circle, and the radius there square to the side of the wedge.
                assert!(((t - c).length() - r).abs() < 1e-4 * r, "{look:?}");
                let radius = (t - c).normalized();
                let side = (tip - t).normalized();
                assert!(
                    radius.dot(side).abs() < 1e-4,
                    "{look:?}: {}",
                    radius.dot(side)
                );
            }
            // The outline's straight sides are those tangents: it runs tip, tangent point,
            // ..., tangent point.
            let outline = teardrop(c, r, look);
            let [a, b] = tangent_points(c, r, look);
            assert!((outline[0] - tip).length() < 1e-4);
            assert!((outline[1] - a).length() < 1e-3, "{look:?}");
            assert!((outline[outline.len() - 1] - b).length() < 1e-3, "{look:?}");
        }
    }

    #[test]
    fn the_teardrop_is_closed_and_convex() {
        let (c, r) = (egui::pos2(0.0, 0.0), 20.0);
        for look in looks() {
            let outline = teardrop(c, r, look);
            let n = outline.len();
            assert!(n > 40);
            // Every turn the same way (the polygon closes from its last point to its first).
            let turns: Vec<f32> = (0..n)
                .map(|i| {
                    let (p, q, s) = (outline[i], outline[(i + 1) % n], outline[(i + 2) % n]);
                    (q - p).x * (s - q).y - (q - p).y * (s - q).x
                })
                .collect();
            let all_one_way = turns.iter().all(|t| *t > -1e-3) || turns.iter().all(|t| *t < 1e-3);
            assert!(all_one_way, "{look:?}");
            // No point outside the circle but the tip, which is TIP radii out along `look`.
            for p in &outline[1..] {
                assert!((*p - c).length() <= r + 1e-3);
            }
            assert!(((outline[0] - c).length() - TIP * r).abs() < 1e-3);
            assert!((outline[0] - c).normalized().dot(look) > 0.9999);
        }
    }

    #[test]
    fn captions_go_away_from_the_wedge() {
        assert!(caption_on_right(vec2(-1.0, 0.0)));
        assert!(caption_on_right(vec2(0.0, 1.0)));
        assert!(caption_on_right(vec2(0.0, -1.0)));
        assert!(!caption_on_right(vec2(1.0, 0.0)));
        // Mostly right (within 45° of it): left.
        let a = 40.0_f32.to_radians();
        assert!(!caption_on_right(vec2(a.cos(), a.sin())));
        assert!(!caption_on_right(vec2(a.cos(), -a.sin())));
        let a = 50.0_f32.to_radians();
        assert!(caption_on_right(vec2(a.cos(), a.sin())));
        // The caption is laid out on that side, clear of the ring and of the wedge.
        let painter = painter();
        let (c, font) = (egui::pos2(0.0, 0.0), 12.0);
        let r = flag_radius(font);
        for look in looks() {
            let mut marks = Vec::new();
            flag(
                &painter,
                MarkStyle::Caption,
                c,
                look,
                None,
                "A",
                "A-301",
                font,
                &mut marks,
            );
            let caption = marks
                .iter()
                .find_map(|m| match m {
                    Mark::Text(t, _) if t.text == "A-301" => Some(t.rect),
                    _ => None,
                })
                .expect("a caption");
            if caption_on_right(look) {
                assert!(caption.left() >= c.x + r + 5.9, "{look:?}");
            } else {
                assert!(caption.right() <= c.x - r - 5.9, "{look:?}");
            }
            // Level with the ring's middle.
            assert!((caption.center().y - c.y).abs() < 0.5 * r, "{look:?}");
            // And clear of the wedge: no corner of it inside the teardrop.
            let outline = teardrop(c, r, look);
            for p in [
                caption.left_top(),
                caption.right_top(),
                caption.left_bottom(),
                caption.right_bottom(),
            ] {
                assert!(!crate::notes::in_polygon(&outline, p), "{look:?}");
            }
        }
    }

    #[test]
    fn a_section_flags_caption_keeps_off_its_line() {
        // A level line: the left flag's caption goes left, the right one's right.
        assert!(!caption_side(vec2(0.0, -1.0), Some(vec2(1.0, 0.0))));
        assert!(caption_side(vec2(0.0, -1.0), Some(vec2(-1.0, 0.0))));
        assert!(!caption_side(vec2(0.0, 1.0), Some(vec2(0.9, 0.3))));
        // An upright line: away from the wedge, as for an elevation.
        assert!(caption_side(vec2(-1.0, 0.0), Some(vec2(0.0, 1.0))));
        assert!(!caption_side(vec2(1.0, 0.0), Some(vec2(0.0, -1.0))));
    }

    /// The box laid-out text's capitals cover: as wide as the text, from its baseline up
    /// a capital's height.
    fn caps_box(painter: &egui::Painter, t: &NoteText) -> Rect {
        let galley = set(painter, &t.text, t.size, t.bold);
        let base = t.rect.top() + baseline(&galley);
        let cap = t.size * drift_draft::font::cap_ratio() as f32;
        Rect::from_min_max(
            egui::pos2(t.rect.left(), base - cap),
            egui::pos2(t.rect.right(), base),
        )
    }

    /// The texts a flag lays out, label first.
    fn texts(marks: &[Mark]) -> Vec<&NoteText> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Text(t, _) | Mark::PaperText(t, _) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// Whether every corner of the capitals of `t` is inside the circle at `c` of radius
    /// `inner`.
    fn inside(painter: &egui::Painter, t: &NoteText, c: Pos2, inner: f32) -> bool {
        let b = caps_box(painter, t);
        [
            b.left_top(),
            b.right_top(),
            b.left_bottom(),
            b.right_bottom(),
        ]
        .iter()
        .all(|p| (*p - c).length() <= inner)
    }

    #[test]
    fn text_stays_upright_and_inside_the_circle() {
        let painter = painter();
        let (c, font) = (egui::pos2(100.0, 50.0), 14.0);
        let r = flag_radius(font);
        for style in MarkStyle::ALL {
            let inner = if style == MarkStyle::Solid {
                r
            } else {
                r - ring_width(r)
            };
            for look in looks() {
                for sheet in ["", "A-301"] {
                    let mut marks = Vec::new();
                    flag(
                        &painter, style, c, look, None, "12", sheet, font, &mut marks,
                    );
                    let texts = texts(&marks);
                    assert_eq!(texts.len(), 1 + usize::from(!sheet.is_empty()));
                    for t in texts {
                        assert_eq!(t.angle, 0.0, "{style:?} {look:?}");
                        let caption = style == MarkStyle::Caption && t.text == "A-301";
                        assert_eq!(t.bold, t.text == "12", "the label is bold");
                        if caption {
                            assert!(t.size >= 0.72 * font - 1e-4, "readable: {}", t.size);
                        } else {
                            assert!(inside(&painter, t, c, inner), "{style:?} {}", t.text);
                        }
                    }
                    // Only the solid teardrop cuts its text out.
                    let paper = marks.iter().any(|m| matches!(m, Mark::PaperText(..)));
                    assert_eq!(paper, style == MarkStyle::Solid);
                }
            }
        }
    }

    /// Sheet numbers of any usual length stay inside the circle, at every size, and rank
    /// under the label by size as well as weight. (A floor on the sheet's size once let a
    /// long one run out of the ring, and out of sight past a solid teardrop's edge.)
    #[test]
    fn long_sheets_stay_inside_and_under_the_label() {
        let painter = painter();
        let c = egui::pos2(0.0, 0.0);
        for style in [MarkStyle::Ring, MarkStyle::Solid] {
            for font in [4.0, 8.0, 12.0, 24.0, 60.0, 120.0] {
                let r = flag_radius(font);
                let inner = if style == MarkStyle::Solid {
                    r
                } else {
                    r - ring_width(r)
                };
                for (label, sheet) in [
                    ("A", "A-301"),
                    ("12", "A-2101"),
                    ("3", "SK-1001"),
                    ("A", "A2.101.1"),
                    ("A-12B", "A-301"),
                    ("W", "M-401.12"),
                ] {
                    let mut marks = Vec::new();
                    flag(
                        &painter,
                        style,
                        c,
                        vec2(0.0, -1.0),
                        None,
                        label,
                        sheet,
                        font,
                        &mut marks,
                    );
                    let texts = texts(&marks);
                    let (l, s) = (texts[0], texts[1]);
                    for t in [l, s] {
                        assert!(
                            inside(&painter, t, c, inner),
                            "{style:?} at {font}: {} {:?}",
                            t.text,
                            caps_box(&painter, t)
                        );
                    }
                    assert!(
                        s.size <= SHEET_TO_LABEL * l.size + 1e-3,
                        "{style:?} at {font}: {sheet} {} against {}",
                        s.size,
                        l.size
                    );
                    // The label stays clearly bigger than the sheet's caps.
                    let (lc, sc) = (caps_box(&painter, l), caps_box(&painter, s));
                    assert!(lc.height() > 1.3 * sc.height(), "{style:?} {font} {sheet}");
                    // Each in its own band: the label above the middle, the sheet below.
                    assert!(lc.bottom() < c.y && sc.top() > c.y, "{style:?} {font}");
                }
                // A short sheet under a short label keeps its full size.
                let mut marks = Vec::new();
                flag(
                    &painter,
                    style,
                    c,
                    vec2(1.0, 0.0),
                    None,
                    "A",
                    "A-301",
                    font,
                    &mut marks,
                );
                let texts = texts(&marks);
                assert!(texts[0].size >= 0.6 * r, "{style:?} {font}");
                let want = sheet_size(r, font).min(SHEET_TO_LABEL * texts[0].size);
                assert!(
                    (texts[1].size - want).abs() < 1e-3,
                    "{style:?} {font}: {}",
                    texts[1].size / r
                );
                assert!(texts[1].size >= 0.42 * r - 1e-3, "{style:?} {font}");
            }
        }
    }

    /// A ring and its wedge are one shape: the teardrop less a hole a ring's width inside
    /// its circle, so the ring is as heavy at any size as the flag is big.
    #[test]
    fn a_ring_is_the_teardrop_less_its_inside() {
        let painter = painter();
        let c = egui::pos2(10.0, 20.0);
        for font in [6.0, 14.0, 100.0] {
            let r = flag_radius(font);
            for style in [MarkStyle::Ring, MarkStyle::Caption] {
                let mut marks = Vec::new();
                flag(
                    &painter,
                    style,
                    c,
                    vec2(0.6, 0.8),
                    None,
                    "1",
                    "A-401",
                    font,
                    &mut marks,
                );
                let Mark::Band { outer, hole } = &marks[0] else {
                    panic!("{style:?}: {:?}", marks[0]);
                };
                assert_eq!(outer, &teardrop(c, r, vec2(0.6, 0.8)));
                for p in hole {
                    assert!(((*p - c).length() - (r - ring_width(r))).abs() < 1e-3);
                }
                assert!(ring_width(r) >= 1.0 && ring_width(r) >= 0.08 * r - 1e-4);
                // No thin strokes: everything of the flag scales with it.
                assert!(!marks.iter().any(|m| matches!(m, Mark::Stroke(_))));
            }
        }
    }

    /// The band's triangles cover the teardrop less its hole exactly: no gaps, no overlaps.
    #[test]
    fn band_triangles_fill_the_ring_exactly() {
        let area = |p: &[Pos2]| {
            let n = p.len();
            (0..n)
                .map(|i| p[i].x * p[(i + 1) % n].y - p[(i + 1) % n].x * p[i].y)
                .sum::<f32>()
                .abs()
                / 2.0
        };
        let c = egui::pos2(5.0, -3.0);
        for (r, look) in [4.0, 30.0, 400.0]
            .into_iter()
            .flat_map(|r| looks().map(move |l| (r, l)))
        {
            let outer = teardrop(c, r, look);
            let hole = circle(c, r - ring_width(r));
            let hole = &hole[..hole.len() - 1];
            let triangles = band_triangles(&outer, hole);
            let sum: f32 = triangles.iter().map(|t| area(t)).sum();
            let want = area(&outer) - area(hole);
            assert!((sum - want).abs() < 1e-3 * want, "{look:?}: {sum} {want}");
            // None reaches into the hole.
            for t in &triangles {
                let mid = (t[0].to_vec2() + t[1].to_vec2() + t[2].to_vec2()) / 3.0;
                assert!((mid.to_pos2() - c).length() >= r - ring_width(r) - 1e-3);
            }
        }
    }
}
