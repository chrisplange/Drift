//! A view cut off at a frame: what a camera sent from Blender sees is what is in its frame, and
//! no more. Each curve is kept where it is inside, as a curve of its own kind (a circle that
//! the frame cuts is an arc, a Bézier a shorter Bézier), with what it is of the model.

use drift_core::{Bounds, DVec2, Shape};

use super::project::Drawn;

/// How many places a curve that isn't straight is looked at along its length: a part of it
/// that is in the frame for less than one in so many of it may be missed.
const LOOKS: usize = 128;
/// A piece shorter than this share of the frame is nothing to draw.
const NOTHING: f64 = 1e-9;

/// What of `drawn` is inside `frame`.
pub(super) fn cropped(drawn: Drawn, frame: Bounds) -> Drawn {
    let mut shapes = Vec::with_capacity(drawn.shapes.len());
    let mut origins = Vec::with_capacity(drawn.origins.len());
    for ((shape, ink), origin) in drawn.shapes.into_iter().zip(drawn.origins) {
        for piece in within(&shape, frame) {
            shapes.push((piece, ink));
            origins.push(origin.clone());
        }
    }
    Drawn {
        shapes,
        origins,
        ..drawn
    }
}

/// The pieces of a curve that are inside `frame`: itself, if all of it is.
pub(super) fn within(shape: &Shape, frame: Bounds) -> Vec<Shape> {
    let own = shape.bounds();
    if own.min.cmpge(frame.min).all() && own.max.cmple(frame.max).all() {
        return vec![*shape];
    }
    if own.max.cmplt(frame.min).any() || own.min.cmpgt(frame.max).any() {
        return Vec::new();
    }
    let tiny = frame.size().max_element() * NOTHING;
    match *shape {
        Shape::Point(_) => Vec::new(),
        Shape::Line { a, b } => {
            let kept = line_within(a, b, frame).filter(|(a, b)| a.distance(*b) > tiny);
            kept.map(|(a, b)| Shape::Line { a, b })
                .into_iter()
                .collect()
        }
        _ => {
            let (span, closed) = span_of(shape);
            let runs = runs_within(shape, span, closed, frame);
            let piece = |(from, to): (f64, f64)| piece_of(shape, from, to);
            let long = |s: &Shape| s.bounds().size().max_element() > tiny;
            runs.into_iter().map(piece).filter(long).collect()
        }
    }
}

/// A line's part inside a box, exactly (Liang and Barsky's way).
fn line_within(a: DVec2, b: DVec2, frame: Bounds) -> Option<(DVec2, DVec2)> {
    let d = b - a;
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (step, low, high, at) in [
        (d.x, frame.min.x, frame.max.x, a.x),
        (d.y, frame.min.y, frame.max.y, a.y),
    ] {
        if step == 0.0 {
            if at < low || at > high {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((low - at) / step, (high - at) / step);
        from = from.max(t0.min(t1));
        to = to.min(t0.max(t1));
    }
    let at = |t: f64| {
        if t == 0.0 {
            a
        } else if t == 1.0 {
            b
        } else {
            a + d * t
        }
    };
    (from < to).then(|| (at(from), at(to)))
}

/// How far a curve's parameter runs ([`Shape::point_at`]), and whether it comes back to where
/// it starts.
fn span_of(shape: &Shape) -> (f64, bool) {
    let turn = std::f64::consts::TAU;
    match *shape {
        Shape::Circle { .. } => (turn, true),
        Shape::Arc { sweep, .. } => (sweep, false),
        Shape::Ellipse { sweep, .. } => (sweep, (sweep.abs() - turn).abs() < 1e-9),
        _ => (1.0, false),
    }
}

/// The stretches of a curve's parameter that are inside the frame.
fn runs_within(shape: &Shape, span: f64, closed: bool, frame: Bounds) -> Vec<(f64, f64)> {
    let inside = |t: f64| {
        let p = shape.point_at(t);
        p.cmpge(frame.min).all() && p.cmple(frame.max).all()
    };
    // Where it goes from in to out, or out to in, between two places.
    let crossing = |mut a: f64, mut b: f64| {
        let was = inside(a);
        for _ in 0..60 {
            let middle = (a + b) * 0.5;
            if inside(middle) == was {
                a = middle;
            } else {
                b = middle;
            }
        }
        (a + b) * 0.5
    };
    let at = |k: usize| span * k as f64 / LOOKS as f64;
    let mut runs: Vec<(f64, f64)> = Vec::new();
    let mut since = inside(0.0).then_some(0.0);
    for k in 1..=LOOKS {
        match (since, inside(at(k))) {
            (None, true) => since = Some(crossing(at(k - 1), at(k))),
            (Some(from), false) => {
                runs.push((from, crossing(at(k - 1), at(k))));
                since = None;
            }
            _ => {}
        }
    }
    runs.extend(since.map(|from| (from, span)));
    // Round a closed one, the last stretch goes on into the first.
    if closed
        && runs.len() > 1
        && let (Some(&(first, end)), Some(&(start, last))) = (runs.first(), runs.last())
        && first == 0.0
        && last == span
    {
        runs.pop();
        runs[0] = (start - span, end);
    }
    runs
}

/// The curve from one of its parameters to another, as a curve of its own kind.
fn piece_of(shape: &Shape, from: f64, to: f64) -> Shape {
    match *shape {
        Shape::Circle { center, radius } => Shape::Arc {
            center,
            radius,
            start: from,
            sweep: to - from,
        },
        Shape::Arc {
            center,
            radius,
            start,
            ..
        } => Shape::Arc {
            center,
            radius,
            start: start + from,
            sweep: to - from,
        },
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            ..
        } => Shape::Ellipse {
            center,
            major,
            minor,
            start: start + from,
            sweep: to - from,
        },
        Shape::Bezier { p } => Shape::Bezier {
            p: bezier_between(p, from, to),
        },
        other => other,
    }
}

/// A cubic from `from` to `to` of its parameter (de Casteljau's way, twice).
fn bezier_between(p: [DVec2; 4], from: f64, to: f64) -> [DVec2; 4] {
    let split = |p: [DVec2; 4], t: f64| {
        let ab = p[0].lerp(p[1], t);
        let bc = p[1].lerp(p[2], t);
        let cd = p[2].lerp(p[3], t);
        let (abc, bcd) = (ab.lerp(bc, t), bc.lerp(cd, t));
        let at = abc.lerp(bcd, t);
        ([p[0], ab, abc, at], [at, bcd, cd, p[3]])
    };
    let (_, rest) = split(p, from);
    let within = if from < 1.0 {
        (to - from) / (1.0 - from)
    } else {
        1.0
    };
    split(rest, within.clamp(0.0, 1.0)).0
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: fn(f64, f64) -> DVec2 = DVec2::new;

    fn frame() -> Bounds {
        Bounds {
            min: P(0.0, 0.0),
            max: P(10.0, 6.0),
        }
    }

    #[track_caller]
    fn near(a: DVec2, b: DVec2) {
        assert!(a.distance(b) < 1e-9, "{a:?} isn't {b:?}");
    }

    #[test]
    fn a_line_is_cut_at_the_frame_exactly_and_one_inside_is_itself() {
        let line = |a, b| Shape::Line { a, b };
        let inside = line(P(1.0, 1.0), P(9.0, 5.0));
        assert_eq!(within(&inside, frame()), [inside]);
        assert_eq!(within(&line(P(-5.0, 7.0), P(15.0, 7.0)), frame()), []);
        assert_eq!(within(&line(P(-5.0, -1.0), P(-1.0, 9.0)), frame()), []);
        // Through it from side to side, out of a corner, and along its edge.
        let [Shape::Line { a, b }] = within(&line(P(-5.0, 3.0), P(15.0, 3.0)), frame())[..] else {
            panic!("not one line");
        };
        assert_eq!((a, b), (P(0.0, 3.0), P(10.0, 3.0)));
        let [Shape::Line { a, b }] = within(&line(P(8.0, 4.0), P(12.0, 8.0)), frame())[..] else {
            panic!("not one line");
        };
        assert_eq!((a, b), (P(8.0, 4.0), P(10.0, 6.0)));
        let edge = line(P(-2.0, 6.0), P(4.0, 6.0));
        assert_eq!(
            within(&edge, frame()),
            [line(P(0.0, 6.0), P(4.0, 6.0))],
            "its edge is in it"
        );
        // One that only touches a corner is nothing to draw.
        assert_eq!(within(&line(P(-1.0, 1.0), P(1.0, -1.0)), frame()), []);
    }

    #[test]
    fn a_circle_the_frame_cuts_is_arcs_and_each_ends_on_the_frame() {
        // Over the left edge: one arc, the part to the right of it.
        let circle = Shape::Circle {
            center: P(0.0, 3.0),
            radius: 2.0,
        };
        let [arc @ Shape::Arc { sweep, .. }] = within(&circle, frame())[..] else {
            panic!("not one arc");
        };
        assert!((sweep - std::f64::consts::PI).abs() < 1e-9, "{sweep}");
        near(arc.point_at(0.0), P(0.0, 1.0));
        near(arc.point_at(sweep), P(0.0, 5.0));
        // Bigger than the frame is high: two arcs, left and right, none through the top.
        let wide = Shape::Circle {
            center: P(5.0, 3.0),
            radius: 4.0,
        };
        let arcs = within(&wide, frame());
        assert_eq!(arcs.len(), 2);
        for arc in &arcs {
            let Shape::Arc { sweep, .. } = *arc else {
                panic!("not an arc");
            };
            for end in [arc.point_at(0.0), arc.point_at(sweep)] {
                assert!(end.y.abs() < 1e-9 || (end.y - 6.0).abs() < 1e-9, "{end:?}");
            }
            assert!(arc.bounds().max.y <= 6.0 + 1e-9 && arc.bounds().min.y >= -1e-9);
        }
        // Round the whole frame, nothing; inside it, itself.
        let round = Shape::Circle {
            center: P(5.0, 3.0),
            radius: 20.0,
        };
        assert_eq!(within(&round, frame()), []);
    }

    #[test]
    fn arcs_ellipses_and_beziers_keep_their_kind() {
        let arc = Shape::Arc {
            center: P(10.0, 3.0),
            radius: 2.0,
            start: 0.0,
            sweep: std::f64::consts::PI,
        };
        let [Shape::Arc { start, sweep, .. }] = within(&arc, frame())[..] else {
            panic!("not one arc");
        };
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!((start - quarter).abs() < 1e-9 && (sweep - quarter).abs() < 1e-9);
        let ellipse = Shape::Ellipse {
            center: P(5.0, 6.0),
            major: P(3.0, 0.0),
            minor: 1.0,
            start: 0.0,
            sweep: std::f64::consts::TAU,
        };
        let [half @ Shape::Ellipse { sweep, .. }] = within(&ellipse, frame())[..] else {
            panic!("not one ellipse");
        };
        assert!((sweep - std::f64::consts::PI).abs() < 1e-9, "{sweep}");
        near(half.point_at(0.0), P(2.0, 6.0));
        near(half.point_at(sweep), P(8.0, 6.0));
        let bezier = Shape::Bezier {
            p: [P(-4.0, 3.0), P(0.0, 3.0), P(4.0, 3.0), P(8.0, 3.0)],
        };
        let [Shape::Bezier { p }] = within(&bezier, frame())[..] else {
            panic!("not one Bézier");
        };
        near(p[0], P(0.0, 3.0));
        near(p[3], P(8.0, 3.0));
        // What it is of the model goes with each piece.
        let drawn = Drawn {
            shapes: vec![
                (ellipse, super::super::Ink::Visible),
                (arc, super::super::Ink::Visible),
            ],
            origins: vec![
                drift_core::CurveOrigin {
                    beside: 1,
                    parts: vec![2],
                },
                drift_core::CurveOrigin::default(),
            ],
            ..Drawn::default()
        };
        let cut = cropped(drawn, frame());
        assert_eq!(cut.shapes.len(), 2);
        assert_eq!(cut.origins[0].parts, [2]);
    }
}
