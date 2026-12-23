//! The heads dimensions, leaders and lines on a sheet end in: one set of shapes, drawn in the
//! head's own frame. Each caller takes them into its own space, in its own proportions.

use drift_core::{ArrowStyle, DVec2};
use eframe::egui::{Color32, Pos2, Stroke, Vec2};

use crate::annotations::Pen;

/// How thick a tick is (points).
const TICK_WIDTH: f32 = 1.6;
/// How many chords a ring and an oval are drawn with.
const CHORDS: usize = 24;

/// A piece of a head, in the head's own frame: `x` back along the line from the tip, `y` to
/// its left as seen.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// A filled convex shape.
    Fill(Vec<DVec2>),
    /// A stroke through these points (a closed one ends where it starts), and its width in
    /// points where the caller has none of its own.
    Line { points: Vec<DVec2>, width: f32 },
    /// A filled disc on the tip.
    Disc(f64),
}

/// `head` drawn `len` long: an arrowhead `half_width` to each side at its base, a dot or a
/// ring of radius `dot`.
pub fn parts(head: ArrowStyle, len: f64, half_width: f64, dot: f64) -> Vec<Part> {
    let v = DVec2::new;
    let line = |points| Part::Line { points, width: 1.0 };
    // Round `center`, from its far side.
    let oval = |center: DVec2, rx: f64, ry: f64| {
        (0..=CHORDS)
            .map(|k| {
                let a = std::f64::consts::TAU * (k % CHORDS) as f64 / CHORDS as f64;
                center - v(rx * a.cos(), ry * a.sin())
            })
            .collect::<Vec<_>>()
    };
    // Along a tick, at 45° to the line, and square to it.
    let oblique = v(-1.0, 1.0).normalize();
    match head {
        ArrowStyle::Closed => vec![Part::Fill(vec![
            v(len, half_width),
            DVec2::ZERO,
            v(len, -half_width),
        ])],
        ArrowStyle::Open => vec![line(vec![
            v(len, half_width),
            DVec2::ZERO,
            v(len, -half_width),
        ])],
        ArrowStyle::Tick => vec![Part::Line {
            points: vec![oblique * (-len * 0.5), oblique * (len * 0.5)],
            width: TICK_WIDTH,
        }],
        // (Filled, not a thick stroke: the page draws every stroke of an annotation thin.)
        ArrowStyle::HeavyTick => {
            let (a, w) = (oblique * (len * 0.5), oblique.perp() * (len * 0.1));
            vec![Part::Fill(vec![-a - w, a - w, a + w, -a + w])]
        }
        ArrowStyle::Dot => vec![Part::Disc(dot)],
        ArrowStyle::OpenDot => vec![line(oval(DVec2::ZERO, dot, dot))],
        ArrowStyle::Box => {
            let h = len * 0.3;
            vec![Part::Fill(vec![v(-h, -h), v(h, -h), v(h, h), v(-h, h)])]
        }
        ArrowStyle::Triangle => {
            let h = len * 0.45;
            vec![Part::Fill(vec![
                v(0.0, h),
                v(0.0, -h),
                v(h * 3.0_f64.sqrt(), 0.0),
            ])]
        }
        ArrowStyle::Loop => vec![line(oval(v(len * 0.5, 0.0), len * 0.5, len * 0.25))],
        ArrowStyle::None => Vec::new(),
    }
}

/// How far short of the tip the line stops, so it doesn't run through an open head. (How far
/// it goes into a closed arrowhead is each caller's own rule.)
pub fn stop(head: ArrowStyle, len: f64, dot: f64) -> f64 {
    match head {
        ArrowStyle::OpenDot => dot,
        ArrowStyle::Loop => len,
        _ => 0.0,
    }
}

/// Draw `parts` with their tip at `tip`, pointing along the unit vector `d`. A line is at
/// least as wide as `stroke`.
pub fn paint(pen: &dyn Pen, parts: Vec<Part>, tip: Pos2, d: Vec2, stroke: Stroke, color: Color32) {
    let left = d.rot90();
    let at = |p: DVec2| tip - d * p.x as f32 + left * p.y as f32;
    for part in parts {
        match part {
            Part::Fill(points) => pen.polygon(points.into_iter().map(at).collect(), color),
            Part::Line { points, width } => {
                let points: Vec<Pos2> = points.into_iter().map(at).collect();
                pen.line(&points, Stroke::new(width.max(stroke.width), stroke.color));
            }
            Part::Disc(r) => pen.dot(tip, r as f32, color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_head_is_drawn_and_the_line_stops_at_it() {
        let (len, half, dot) = (10.0, 2.0, 2.5);
        for head in ArrowStyle::ALL {
            let parts = parts(head, len, half, dot);
            assert_eq!(parts.is_empty(), head == ArrowStyle::None, "{head:?}");
            for part in &parts {
                let points = match part {
                    Part::Fill(points) | Part::Line { points, .. } => points.clone(),
                    Part::Disc(r) => vec![DVec2::new(*r, 0.0)],
                };
                for p in &points {
                    // (An arrowhead's corners are a hair further than its length.)
                    assert!(p.is_finite() && p.length() <= len * 1.05, "{head:?} {p}");
                }
                if let Part::Fill(points) = part {
                    let n = points.len();
                    let turns: Vec<f64> = (0..n)
                        .map(|k| {
                            let (a, b, c) = (points[k], points[(k + 1) % n], points[(k + 2) % n]);
                            (b - a).perp_dot(c - b)
                        })
                        .collect();
                    assert!(
                        turns.iter().all(|t| *t > 0.0) || turns.iter().all(|t| *t < 0.0),
                        "{head:?} is convex: {turns:?}"
                    );
                }
            }
            let want = match head {
                ArrowStyle::OpenDot => dot,
                ArrowStyle::Loop => len,
                _ => 0.0,
            };
            assert_eq!(stop(head, len, dot), want, "{head:?}");
        }
        // A ring and an oval close, and an oval's far point is on the tip.
        for head in [ArrowStyle::OpenDot, ArrowStyle::Loop] {
            let parts = parts(head, len, half, dot);
            let [Part::Line { points, .. }] = &parts[..] else {
                panic!("{parts:?}");
            };
            assert_eq!(points.first(), points.last());
            if head == ArrowStyle::Loop {
                assert_eq!(points[0], DVec2::ZERO);
            }
        }
    }
}
