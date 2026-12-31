//! Pictures drawn here, traced, and what came of them checked (#981).

use std::f64::consts::TAU;

use drift_core::{DVec2, Shape};

use crate::{Image, Options, trace};

/// A white sheet to draw on in black, y up as the traced curves have it.
struct Sheet {
    w: usize,
    h: usize,
    luma: Vec<u8>,
}

impl Sheet {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            luma: vec![255; w * h],
        }
    }

    /// A round dot of the pen, `width` across, at `p`.
    fn dot(&mut self, p: DVec2, width: f64) {
        let r = width / 2.0;
        let (x0, x1) = ((p.x - r).floor() as isize, (p.x + r).ceil() as isize);
        let (top, bottom) = (self.h as f64 - p.y - r, self.h as f64 - p.y + r);
        for y in top.floor() as isize..=bottom.ceil() as isize {
            for x in x0..=x1 {
                if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
                    continue;
                }
                let middle = crate::middle(x as usize, y as usize, self.h);
                if middle.distance(p) <= r {
                    self.luma[y as usize * self.w + x as usize] = 0;
                }
            }
        }
    }

    /// A stroke along `at(t)` for t from 0 to 1, about `length` pixels long.
    fn stroke(&mut self, length: f64, width: f64, at: impl Fn(f64) -> DVec2) {
        let steps = (length * 4.0).ceil().max(1.0) as usize;
        for k in 0..=steps {
            self.dot(at(k as f64 / steps as f64), width);
        }
    }

    fn line(&mut self, a: DVec2, b: DVec2, width: f64) {
        self.stroke(a.distance(b), width, |t| a.lerp(b, t));
    }

    fn arc(&mut self, center: DVec2, radius: f64, start: f64, sweep: f64, width: f64) {
        self.stroke(radius * sweep.abs(), width, |t| {
            center + DVec2::from_angle(start + sweep * t) * radius
        });
    }

    fn traced(&self, options: &Options) -> Vec<Shape> {
        let image = Image {
            width: self.w as u32,
            height: self.h as u32,
            luma: &self.luma,
        };
        trace(image, options)
    }
}

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// The ends of a shape that has two.
fn ends(shape: &Shape) -> Option<[DVec2; 2]> {
    Some(match *shape {
        Shape::Line { a, b } => [a, b],
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => [start, start + sweep].map(|t| center + DVec2::from_angle(t) * radius),
        Shape::Bezier { p } => [p[0], p[3]],
        _ => return None,
    })
}

/// How far `p` is from a shape.
fn off(shape: &Shape, p: DVec2) -> f64 {
    shape
        .flatten(0.05)
        .windows(2)
        .map(|s| {
            let (a, d) = (s[0], s[1] - s[0]);
            let t = if d.length_squared() > 0.0 {
                ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a + d * t).distance(p)
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_rectangle_is_four_lines_level_and_plumb_that_share_corners() {
    let mut sheet = Sheet::new(240, 160);
    let (a, b, c, d) = (
        v(30.0, 30.0),
        v(200.0, 30.0),
        v(200.0, 120.0),
        v(30.0, 120.0),
    );
    for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
        sheet.line(p, q, 3.0);
    }
    let shapes = sheet.traced(&Options::default());
    assert_eq!(shapes.len(), 4, "{shapes:?}");
    let mut corners: Vec<DVec2> = Vec::new();
    for shape in &shapes {
        let Shape::Line { a, b } = *shape else {
            panic!("not a line: {shape:?}");
        };
        // Exactly level or plumb.
        assert!(a.x == b.x || a.y == b.y, "{shape:?}");
        corners.extend([a, b]);
    }
    // Each corner is the end of two lines, to the bit, and within a pixel of where it was
    // drawn.
    for want in [a, b, c, d] {
        let at: Vec<&DVec2> = corners.iter().filter(|p| p.distance(want) < 1.0).collect();
        assert_eq!(at.len(), 2, "{want}: {corners:?}");
        assert_eq!(at[0], at[1]);
    }
}

#[test]
fn a_circle_is_one_circle() {
    let mut sheet = Sheet::new(200, 200);
    sheet.arc(v(100.0, 96.0), 60.0, 0.0, TAU, 3.0);
    let shapes = sheet.traced(&Options::default());
    let [Shape::Circle { center, radius }] = shapes[..] else {
        panic!("{shapes:?}");
    };
    assert!(center.distance(v(100.0, 96.0)) < 1.0, "{center}");
    assert!((radius - 60.0).abs() < 1.0, "{radius}");
}

#[test]
fn a_line_into_an_arc_is_a_line_and_an_arc_that_share_an_end() {
    // Level from (20, 40) to (120, 40), then a quarter turn up round (120, 90).
    let mut sheet = Sheet::new(220, 140);
    sheet.line(v(20.0, 40.0), v(120.0, 40.0), 3.0);
    sheet.arc(v(120.0, 90.0), 50.0, -TAU / 4.0, TAU / 4.0, 3.0);
    let shapes = sheet.traced(&Options::default());
    assert_eq!(shapes.len(), 2, "{shapes:?}");
    let line = shapes.iter().find(|s| matches!(s, Shape::Line { .. }));
    let arc = shapes.iter().find(|s| matches!(s, Shape::Arc { .. }));
    let (Some(line), Some(arc)) = (line, arc) else {
        panic!("{shapes:?}");
    };
    let Shape::Arc { center, radius, .. } = *arc else {
        unreachable!()
    };
    assert!((radius - 50.0).abs() < 3.0, "{radius}");
    assert!(center.distance(v(120.0, 90.0)) < 4.0, "{center}");
    // They share an end; the others are where the stroke ended.
    let (l, a) = (ends(line).unwrap(), ends(arc).unwrap());
    // (An arc's ends are worked out from its centre and angles: the same to a rounding.)
    let shared = l
        .iter()
        .filter(|p| a.iter().any(|q| q.distance(**p) < 1e-9))
        .count();
    assert_eq!(shared, 1, "{l:?} {a:?}");
    // (A stroke's middle stops short of its round end by about the pen's width.)
    assert!(l.iter().any(|p| p.distance(v(20.0, 40.0)) < 4.0), "{l:?}");
    assert!(a.iter().any(|p| p.distance(v(170.0, 90.0)) < 4.0), "{a:?}");
    // And it is at the tangent point, within a few pixels.
    assert!(l.iter().any(|p| p.distance(v(120.0, 40.0)) < 4.0), "{l:?}");
    // Everything drawn is within the tolerance (and a little for the pen) of a curve.
    for k in 0..=20 {
        let t = f64::from(k) / 20.0;
        let on_line = v(20.0, 40.0).lerp(v(120.0, 40.0), t);
        let on_arc = v(120.0, 90.0) + DVec2::from_angle(-TAU / 4.0 + TAU / 4.0 * t) * 50.0;
        for p in [on_line, on_arc] {
            let nearest = shapes
                .iter()
                .map(|s| off(s, p))
                .fold(f64::INFINITY, f64::min);
            assert!(nearest < 3.0, "{p}: {nearest}");
        }
    }
}

#[test]
fn a_freehand_bend_is_one_pen_curve() {
    // An S whose bends tighten and loosen as a hand's do (no run of it is an arc).
    let p = [
        v(30.0, 30.0),
        v(260.0, 20.0),
        v(-20.0, 170.0),
        v(230.0, 160.0),
    ];
    let mut sheet = Sheet::new(260, 200);
    sheet.stroke(400.0, 3.0, |t| drift_core::shape::bezier_point(&p, t));
    let options = Options::default();
    let shapes = sheet.traced(&options);
    let [curve @ Shape::Bezier { .. }] = &shapes[..] else {
        panic!("{shapes:?}");
    };
    let e = ends(curve).unwrap();
    assert!(e.iter().any(|q| q.distance(p[0]) < 2.5), "{e:?}");
    assert!(e.iter().any(|q| q.distance(p[3]) < 2.5), "{e:?}");
    for k in 0..=40 {
        let at = drift_core::shape::bezier_point(&p, f64::from(k) / 40.0);
        assert!(
            off(curve, at) < options.smoothness + 1.0,
            "{at}: {}",
            off(curve, at)
        );
    }
}

#[test]
fn a_t_is_three_curves_that_share_a_point() {
    let mut sheet = Sheet::new(200, 160);
    sheet.line(v(20.0, 110.0), v(180.0, 110.0), 3.0);
    sheet.line(v(100.0, 110.0), v(100.0, 20.0), 3.0);
    let shapes = sheet.traced(&Options::default());
    assert_eq!(shapes.len(), 3, "{shapes:?}");
    let all: Vec<[DVec2; 2]> = shapes.iter().map(|s| ends(s).unwrap()).collect();
    // One point is an end of all three, to the bit, where the strokes met.
    let shared: Vec<DVec2> = all[0]
        .iter()
        .copied()
        .filter(|p| all[1].contains(p) && all[2].contains(p))
        .collect();
    assert_eq!(shared.len(), 1, "{all:?}");
    assert!(shared[0].distance(v(100.0, 110.0)) < 2.5, "{}", shared[0]);
    assert!(
        shapes.iter().all(|s| matches!(s, Shape::Line { .. })),
        "{shapes:?}"
    );
}

#[test]
fn specks_and_empty_pictures_give_nothing() {
    let mut sheet = Sheet::new(120, 120);
    assert!(sheet.traced(&Options::default()).is_empty(), "blank");
    for (x, y) in [(20.0, 20.0), (60.0, 90.0), (100.0, 35.0)] {
        sheet.dot(v(x, y), 3.0);
    }
    sheet.line(v(40.0, 40.0), v(43.0, 41.0), 2.0);
    assert!(sheet.traced(&Options::default()).is_empty(), "specks");
    // A stroke among them is all that comes of it.
    sheet.line(v(10.0, 60.0), v(110.0, 60.0), 3.0);
    let shapes = sheet.traced(&Options::default());
    assert!(matches!(shapes[..], [Shape::Line { .. }]), "{shapes:?}");
    // Pixels that don't match the size: nothing, and no panic.
    let image = Image {
        width: 50,
        height: 50,
        luma: &sheet.luma,
    };
    assert!(trace(image, &Options::default()).is_empty());
}

#[test]
fn rounded_corners_are_lines_and_arcs_of_one_radius() {
    // A rectangle 160 × 100 with corners of radius 25.
    let mut sheet = Sheet::new(240, 180);
    let (x0, x1, y0, y1, r) = (40.0, 200.0, 40.0, 140.0, 25.0);
    sheet.line(v(x0 + r, y0), v(x1 - r, y0), 3.0);
    sheet.line(v(x1, y0 + r), v(x1, y1 - r), 3.0);
    sheet.line(v(x1 - r, y1), v(x0 + r, y1), 3.0);
    sheet.line(v(x0, y1 - r), v(x0, y0 + r), 3.0);
    let quarter = TAU / 4.0;
    sheet.arc(v(x1 - r, y0 + r), r, -quarter, quarter, 3.0);
    sheet.arc(v(x1 - r, y1 - r), r, 0.0, quarter, 3.0);
    sheet.arc(v(x0 + r, y1 - r), r, quarter, quarter, 3.0);
    sheet.arc(v(x0 + r, y0 + r), r, 2.0 * quarter, quarter, 3.0);
    let shapes = sheet.traced(&Options::default());
    let lines = shapes
        .iter()
        .filter(|s| matches!(s, Shape::Line { .. }))
        .count();
    let radii: Vec<f64> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Arc { radius, .. } => Some(*radius),
            _ => None,
        })
        .collect();
    assert_eq!((lines, radii.len(), shapes.len()), (4, 4, 8), "{shapes:?}");
    // One radius for all four, near what was drawn.
    assert!(
        radii.iter().all(|r| (r - radii[0]).abs() < 1e-9),
        "{radii:?}"
    );
    assert!((radii[0] - r).abs() < 3.0, "{radii:?}");
}

/// Whatever the pixels, tracing ends and nothing breaks: noise, solid ink, and strokes
/// run together.
#[test]
fn any_picture_traces_without_panicking() {
    // (A small generator of its own: the same pictures every run.)
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..60 {
        let (w, h) = (1 + (next() % 40) as usize, 1 + (next() % 40) as usize);
        let dark = 1 + next() % 9;
        let luma: Vec<u8> = (0..w * h)
            .map(|_| if next() % 10 < dark { 0 } else { 255 })
            .collect();
        let image = Image {
            width: w as u32,
            height: h as u32,
            luma: &luma,
        };
        let options = Options {
            detail: 1.0 + (round % 5) as f64 * 3.0,
            smoothness: 0.5 + (round % 4) as f64,
            ..Options::default()
        };
        for shape in trace(image, &options) {
            let finite = match shape {
                Shape::Line { a, b } => a.is_finite() && b.is_finite(),
                Shape::Circle { center, radius } => center.is_finite() && radius.is_finite(),
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => center.is_finite() && radius.is_finite() && start.is_finite() && sweep > 0.0,
                Shape::Bezier { p } => p.iter().all(|q| q.is_finite()),
                _ => false,
            };
            assert!(finite, "round {round}: {shape:?}");
        }
    }
    // All ink, all paper, and one tone throughout.
    for tone in [0u8, 255, 128] {
        let luma = vec![tone; 30 * 30];
        let image = Image {
            width: 30,
            height: 30,
            luma: &luma,
        };
        assert!(trace(image, &Options::default()).is_empty(), "{tone}");
    }
}

/// A square drawn a few degrees off level stays as it was drawn: only what is nearly level
/// or plumb is made so. With a thicker pen and Detail up, it is still four lines.
#[test]
fn a_turned_square_keeps_its_turn() {
    let mut sheet = Sheet::new(260, 260);
    let turn = 20f64.to_radians();
    let corner = |k: usize| {
        v(130.0, 130.0) + DVec2::from_angle(turn + TAU / 8.0 + TAU / 4.0 * k as f64) * 100.0
    };
    for k in 0..4 {
        sheet.line(corner(k), corner(k + 1), 5.0);
    }
    let options = Options {
        detail: 20.0,
        ..Options::default()
    };
    let shapes = sheet.traced(&options);
    assert_eq!(shapes.len(), 4, "{shapes:?}");
    for shape in &shapes {
        let Shape::Line { a, b } = *shape else {
            panic!("not a line: {shape:?}");
        };
        // Each side is 20° off level or plumb, as drawn, within a degree.
        let angle = (b - a).to_angle().rem_euclid(TAU / 4.0).to_degrees();
        assert!((angle - 20.0).abs() < 1.0, "{angle}");
        assert!(
            (a.distance(b) - 100.0 * 2f64.sqrt()).abs() < 4.0,
            "{shape:?}"
        );
    }
}

/// An RGBA picture's lightness on white paper: clear pixels are paper.
#[test]
fn clear_pixels_are_paper() {
    let rgba = [0, 0, 0, 255, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 128];
    assert_eq!(crate::luma_of_rgba(&rgba), [0, 255, 255, 127]);
}

/// Ink wider than a pen is an area: a filled disc is traced as the circle round it and a
/// filled square as its four sides, not as the sticks down their middles; a stroke beside
/// them is still a stroke.
#[test]
fn filled_shapes_are_traced_by_their_outlines() {
    let mut sheet = Sheet::new(320, 200);
    sheet.dot(v(80.0, 100.0), 100.0);
    for y in 60..=140 {
        sheet.line(v(180.0, f64::from(y)), v(260.0, f64::from(y)), 1.5);
    }
    sheet.line(v(20.0, 20.0), v(300.0, 20.0), 3.0);
    let shapes = sheet.traced(&Options::default());
    let circles: Vec<(DVec2, f64)> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Circle { center, radius } => Some((*center, *radius)),
            _ => None,
        })
        .collect();
    let [(center, radius)] = circles[..] else {
        panic!("{shapes:?}");
    };
    assert!(center.distance(v(80.0, 100.0)) < 1.5, "{center}");
    assert!((radius - 50.0).abs() < 2.0, "{radius}");
    let lines: Vec<[DVec2; 2]> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Line { a, b } => Some([*a, *b]),
            _ => None,
        })
        .collect();
    assert_eq!((lines.len(), shapes.len()), (5, 6), "{shapes:?}");
    // The square's sides: at its edges, level and plumb, corner to corner.
    for corner in [
        v(180.0, 60.0),
        v(260.0, 60.0),
        v(260.0, 140.0),
        v(180.0, 140.0),
    ] {
        let at = lines
            .iter()
            .flatten()
            .filter(|p| p.distance(corner) < 2.5)
            .count();
        assert_eq!(at, 2, "{corner}: {lines:?}");
    }
    assert!(
        lines.iter().all(|[a, b]| a.x == b.x || a.y == b.y),
        "{lines:?}"
    );
    // A wider pen allowed, the square (80 across) is an area still, the disc too.
    let wide = Options {
        pen: Some(40.0),
        ..Options::default()
    };
    assert_eq!(sheet.traced(&wide).len(), 6);
}

/// Lettering is left out: four or more small blots in a row. Three in a row (buttons) stay,
/// and so does lettering when it is asked for.
#[test]
fn lettering_is_left_out_and_three_buttons_stay() {
    let mut sheet = Sheet::new(300, 160);
    sheet.line(v(20.0, 140.0), v(280.0, 140.0), 3.0);
    // "Letters": five little crosses, close together.
    for k in 0..5 {
        let at = v(40.0 + 12.0 * f64::from(k), 100.0);
        sheet.line(at - v(4.0, 4.0), at + v(4.0, 4.0), 2.0);
        sheet.line(at - v(4.0, -4.0), at + v(4.0, -4.0), 2.0);
    }
    // Three buttons.
    for k in 0..3 {
        sheet.arc(v(180.0 + 26.0 * f64::from(k), 60.0), 8.0, 0.0, TAU, 2.0);
    }
    let detail = Options {
        detail: 4.0,
        ..Options::default()
    };
    let shapes = sheet.traced(&detail);
    let circles = shapes
        .iter()
        .filter(|s| matches!(s, Shape::Circle { .. }))
        .count();
    assert_eq!((circles, shapes.len()), (3, 4), "{shapes:?}");
    // Asked to keep lettering, nothing is taken out before tracing: the line and the
    // buttons are there still.
    let with_text = Options {
        ignore_text: false,
        ..detail
    };
    assert!(sheet.traced(&with_text).len() >= 4);
}

/// A shape drawn nearly, not exactly, the same on both sides is made its own mirror image
/// about a plumb line; a detail on one side only stays where it is. With symmetry off, it
/// is as drawn.
#[test]
fn a_nearly_symmetric_shape_is_made_symmetric_and_keeps_its_one_sided_detail() {
    // A screen on a stand, its right side drawn 3 pixels further out and 2 lower than its
    // left; a button on the right only.
    let mut sheet = Sheet::new(400, 300);
    let w = 3.0;
    let outline = [
        v(60.0, 250.0),
        v(60.0, 110.0),
        v(170.0, 110.0),
        v(170.0, 50.0),
        v(110.0, 50.0),
        v(110.0, 30.0),
        v(296.0, 30.0),
        v(296.0, 48.0),
        v(236.0, 48.0),
        v(236.0, 108.0),
        v(346.0, 108.0),
        v(346.0, 248.0),
    ];
    for k in 0..outline.len() {
        sheet.line(outline[k], outline[(k + 1) % outline.len()], w);
    }
    sheet.arc(v(300.0, 150.0), 9.0, 0.0, TAU, w);
    let shapes = sheet.traced(&Options::default());
    let lines: Vec<[DVec2; 2]> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Line { a, b } => Some([*a, *b]),
            _ => None,
        })
        .collect();
    assert_eq!((lines.len(), shapes.len()), (12, 13), "{shapes:?}");
    // The line they mirror about: halfway between the top's ends.
    let top = lines
        .iter()
        .find(|[a, b]| a.y > 240.0 && b.y > 240.0)
        .expect("the top");
    let axis = (top[0].x + top[1].x) / 2.0;
    assert!((axis - 203.0).abs() < 2.0, "{axis}");
    assert_eq!(top[0].y, top[1].y, "level");
    // Every end has its image, to a rounding.
    let all: Vec<DVec2> = lines.iter().flatten().copied().collect();
    for p in &all {
        let image = v(2.0 * axis - p.x, p.y);
        assert!(
            all.iter().any(|q| q.distance(image) < 1e-9),
            "{p} has no twin: {all:?}"
        );
    }
    // The button is where it was drawn, and has no twin.
    let circles: Vec<DVec2> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Circle { center, .. } => Some(*center),
            _ => None,
        })
        .collect();
    assert_eq!(circles.len(), 1);
    assert!(circles[0].distance(v(300.0, 150.0)) < 1.5, "{circles:?}");
    // Asked not to, it is as drawn: the sides differ by the pixels they were drawn apart.
    let plain = Options {
        symmetry: false,
        ..Options::default()
    };
    let lines: Vec<DVec2> = sheet
        .traced(&plain)
        .iter()
        .filter_map(|s| match s {
            Shape::Line { a, b } => Some([*a, *b]),
            _ => None,
        })
        .flatten()
        .collect();
    let lone = lines.iter().any(|p| {
        let image = v(2.0 * axis - p.x, p.y);
        !lines.iter().any(|q| q.distance(image) < 0.5)
    });
    assert!(lone, "{lines:?}");
}

/// A chair drawn from the side, to look at: the picture and what was traced, side by side,
/// as an SVG in the folder `DRIFT_TRACE_LOOK` names.
#[test]
#[ignore = "writes a picture to look at"]
fn a_chair_to_look_at() {
    let Ok(folder) = std::env::var("DRIFT_TRACE_LOOK") else {
        return;
    };
    let mut sheet = Sheet::new(300, 360);
    let w = 4.0;
    // Seat, back, legs; a rounded back top; a cushion as a freehand bend; a round knob.
    sheet.line(v(70.0, 150.0), v(230.0, 150.0), w);
    sheet.line(v(70.0, 150.0), v(70.0, 40.0), w);
    sheet.line(v(230.0, 150.0), v(230.0, 40.0), w);
    sheet.line(v(70.0, 90.0), v(230.0, 90.0), w);
    sheet.line(v(80.0, 150.0), v(60.0, 290.0), w);
    sheet.line(v(110.0, 150.0), v(96.0, 300.0), w);
    sheet.arc(v(78.0, 300.0), 18.0, 0.0, TAU / 2.0, w);
    let cushion = [
        v(110.0, 150.0),
        v(140.0, 185.0),
        v(190.0, 150.0),
        v(230.0, 172.0),
    ];
    sheet.stroke(140.0, w, |t| drift_core::shape::bezier_point(&cushion, t));
    sheet.line(v(230.0, 172.0), v(230.0, 150.0), w);
    sheet.arc(v(150.0, 120.0), 10.0, 0.0, TAU, w);
    let shapes = sheet.traced(&Options::default());
    let h = sheet.h as f64;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}"><rect width="100%" height="100%" fill="white"/>"#,
        sheet.w * 4,
        sheet.h * 2,
        sheet.w * 2,
        sheet.h
    );
    for y in 0..sheet.h {
        for x in 0..sheet.w {
            if sheet.luma[y * sheet.w + x] == 0 {
                svg += &format!(r##"<rect x="{x}" y="{y}" width="1" height="1" fill="#999"/>"##);
            }
        }
    }
    let colours = ["#d00", "#06c", "#090", "#c0c"];
    for shape in &shapes {
        let colour = match shape {
            Shape::Line { .. } => colours[0],
            Shape::Arc { .. } | Shape::Circle { .. } => colours[1],
            Shape::Bezier { .. } => colours[2],
            _ => colours[3],
        };
        let mut points = shape.flatten(0.1);
        if matches!(shape, Shape::Circle { .. })
            && let Some(first) = points.first().copied()
        {
            points.push(first);
        }
        let path: Vec<String> = points
            .iter()
            .map(|p| format!("{:.2},{:.2}", p.x + sheet.w as f64, h - p.y))
            .collect();
        svg += &format!(
            r#"<polyline points="{}" fill="none" stroke="{colour}" stroke-width="1.2"/>"#,
            path.join(" ")
        );
        for e in ends(shape).into_iter().flatten() {
            svg += &format!(
                r#"<circle cx="{:.2}" cy="{:.2}" r="2" fill="black"/>"#,
                e.x + sheet.w as f64,
                h - e.y
            );
        }
    }
    svg += "</svg>";
    std::fs::write(std::path::Path::new(&folder).join("chair.svg"), svg).unwrap();
    eprintln!("{} shapes: {shapes:?}", shapes.len());
}

/// Pictures to look at: each `.pgm` (binary, 8 bits) in the folder `DRIFT_TRACE_LOOK` names
/// is traced, and what came of it written beside it as an SVG (lines red, arcs and circles
/// blue, pen curves green, over the picture faint). `DRIFT_TRACE_DETAIL` and
/// `DRIFT_TRACE_SMOOTHNESS` set the options.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures_to_look_at() {
    let Ok(folder) = std::env::var("DRIFT_TRACE_LOOK") else {
        return;
    };
    let number = |name: &str, or: f64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    let options = Options {
        detail: number("DRIFT_TRACE_DETAIL", Options::default().detail),
        smoothness: number("DRIFT_TRACE_SMOOTHNESS", Options::default().smoothness),
        ..Options::default()
    };
    for entry in std::fs::read_dir(&folder).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "pgm") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        // "P5", width, height and the most a pixel is, then the pixels.
        let mut at = 0;
        let mut fields = Vec::new();
        while fields.len() < 4 {
            while bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            let start = at;
            while !bytes[at].is_ascii_whitespace() {
                at += 1;
            }
            fields.push(String::from_utf8_lossy(&bytes[start..at]).into_owned());
        }
        let (w, h): (usize, usize) = (fields[1].parse().unwrap(), fields[2].parse().unwrap());
        let luma = &bytes[at + 1..at + 1 + w * h];
        let started = std::time::Instant::now();
        let image = Image {
            width: w as u32,
            height: h as u32,
            luma,
        };
        let shapes = trace(image, &options);
        let took = started.elapsed();
        let count = |f: fn(&Shape) -> bool| shapes.iter().filter(|s| f(s)).count();
        eprintln!(
            "{}: {w} × {h}, {} shapes in {took:.0?}: {} lines, {} arcs, {} circles, {} pen curves",
            path.file_name().unwrap().to_string_lossy(),
            shapes.len(),
            count(|s| matches!(s, Shape::Line { .. })),
            count(|s| matches!(s, Shape::Arc { .. })),
            count(|s| matches!(s, Shape::Circle { .. })),
            count(|s| matches!(s, Shape::Bezier { .. })),
        );
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="100%" height="100%" fill="white"/>"#
        );
        for shape in &shapes {
            let colour = match shape {
                Shape::Line { .. } => "#d00",
                Shape::Arc { .. } | Shape::Circle { .. } => "#06c",
                _ => "#090",
            };
            let mut points = shape.flatten(0.1);
            if matches!(shape, Shape::Circle { .. })
                && let Some(first) = points.first().copied()
            {
                points.push(first);
            }
            let path: Vec<String> = points
                .iter()
                .map(|p| format!("{:.2},{:.2}", p.x, h as f64 - p.y))
                .collect();
            svg += &format!(
                r#"<polyline points="{}" fill="none" stroke="{colour}" stroke-width="1"/>"#,
                path.join(" ")
            );
        }
        svg += "</svg>";
        std::fs::write(path.with_extension("svg"), svg).unwrap();
    }
}

/// A redraw is tidied as a trace is: ends that nearly meet do, a line nearly level is level.
#[test]
fn a_redraw_is_tidied() {
    let p = DVec2::new;
    let drawn = [
        Shape::Line {
            a: p(10.0, 10.0),
            b: p(110.0, 11.0),
        },
        Shape::Line {
            a: p(111.0, 12.0),
            b: p(110.5, 80.0),
        },
    ];
    let tidy = crate::regularize(&drawn, &Options::default());
    assert_eq!(tidy.len(), 2);
    let (Shape::Line { a, b }, Shape::Line { a: c, b: d }) = (tidy[0], tidy[1]) else {
        panic!("{tidy:?}");
    };
    assert!((a.y - b.y).abs() < 1e-9, "level: {a} {b}");
    assert!((c.x - d.x).abs() < 1e-9, "plumb: {c} {d}");
    assert!(b.distance(c) < 1e-9, "they meet: {b} {c}");
}
