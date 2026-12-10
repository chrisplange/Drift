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
    let baseline = galley
        .rows
        .first()
        .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
        .unwrap_or(box_size.y * 0.8);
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
    }
}

/// Lay out a flag at `c` looking along `look` (a unit vector on screen), reading `label` and,
/// if not empty, `sheet`, for text of size `font`: its pieces in drawing order. `line` is
/// the way from the flag to its cutting line (a section's), which a caption keeps clear of.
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
    marks.push(Mark::Solid(teardrop(c, r, look)));
    if style != MarkStyle::Solid {
        // Paper inside the ring: the solid teardrop shows only as the wedge.
        let ring = circle(c, r);
        marks.push(Mark::Blank(ring[..ring.len() - 1].to_vec()));
        marks.push(Mark::Stroke(ring));
    }
    // Text in the ring's ink, or cut out of the solid teardrop.
    let ink = |t: NoteText| {
        let size = t.size;
        if style == MarkStyle::Solid {
            Mark::PaperText(t, size)
        } else {
            Mark::Text(t, size)
        }
    };
    // The sheet never smaller than this, however long: no smaller than the mark's text is
    // set at less a quarter, so it stays as readable as other annotation text at any zoom.
    let smallest = (0.42 * r).max(0.72 * font);
    if sheet.is_empty() || style == MarkStyle::Caption {
        // The label alone, as large as the ring holds with a margin.
        let size = fit(painter, label, 0.95 * r, true, 1.4 * r);
        marks.push(ink(caps_at(painter, label, c, Anchor::Middle, size, true)));
        if !sheet.is_empty() {
            // The sheet beside the ring, away from the wedge, level with its middle.
            let gap = (0.35 * r).max(6.0);
            let size = (0.5 * r).max(smallest);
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
        let half = 0.55 * r;
        marks.push(Mark::Stroke(vec![c - vec2(half, 0.0), c + vec2(half, 0.0)]));
        (0.36 * r, 0.36 * r)
    } else {
        (0.3 * r, 0.36 * r)
    };
    let size = fit(painter, label, 0.62 * r, true, 1.3 * r);
    let at = c - vec2(0.0, up);
    marks.push(ink(caps_at(painter, label, at, Anchor::Middle, size, true)));
    // (Lower in the ring, where it is wider.)
    let size = fit(painter, sheet, 0.5 * r, false, 1.45 * r).max(smallest);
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

    #[test]
    fn text_stays_upright_and_inside_the_circle() {
        let painter = painter();
        let (c, font) = (egui::pos2(100.0, 50.0), 14.0);
        let r = flag_radius(font);
        for style in MarkStyle::ALL {
            for look in looks() {
                for sheet in ["", "A-301"] {
                    let mut marks = Vec::new();
                    flag(
                        &painter, style, c, look, None, "12", sheet, font, &mut marks,
                    );
                    let texts: Vec<&NoteText> = marks
                        .iter()
                        .filter_map(|m| match m {
                            Mark::Text(t, _) | Mark::PaperText(t, _) => Some(t),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(texts.len(), 1 + usize::from(!sheet.is_empty()));
                    for t in texts {
                        assert_eq!(t.angle, 0.0, "{style:?} {look:?}");
                        if t.text == "12" {
                            assert!(t.bold, "the label is bold");
                            // Inside the circle (its box's middle well within it).
                            assert!((t.center - c).length() < 0.6 * r, "{style:?}");
                        } else {
                            assert!(!t.bold);
                            assert!(t.size >= 0.42 * r - 1e-4, "readable: {}", t.size);
                            assert!(t.size >= 0.72 * font - 1e-4, "readable: {}", t.size);
                        }
                    }
                    // Only the solid teardrop cuts its text out.
                    let paper = marks.iter().any(|m| matches!(m, Mark::PaperText(..)));
                    assert_eq!(paper, style == MarkStyle::Solid);
                }
            }
        }
    }

    #[test]
    fn long_labels_shrink_to_fit_the_ring() {
        let painter = painter();
        let (c, font) = (egui::pos2(0.0, 0.0), 12.0);
        let r = flag_radius(font);
        let mut marks = Vec::new();
        flag(
            &painter,
            MarkStyle::Ring,
            c,
            vec2(1.0, 0.0),
            None,
            "A-12B",
            "A-301",
            font,
            &mut marks,
        );
        for m in &marks {
            if let Mark::Text(t, _) = m {
                // The label in its band, the sheet in the wider one under it.
                let room = if t.bold { 1.3 * r } else { 1.45 * r };
                assert!(t.rect.width() <= room + 0.5, "{}: {:?}", t.text, t.rect);
            }
        }
    }
}
