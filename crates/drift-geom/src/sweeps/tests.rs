//! What of a profile is seen, and trim run along paths of every kind of corner.

use std::f64::consts::{FRAC_PI_2, PI};

use drift_core::{BlockItem, Document, LineKind};

use super::*;
use crate::offsets::chain_through;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(a: (f64, f64), b: (f64, f64)) -> Shape {
    Shape::Line {
        a: v(a.0, a.1),
        b: v(b.0, b.1),
    }
}

/// Lines through `points`, closed back to the first.
fn outline(points: &[(f64, f64)]) -> Vec<Shape> {
    (0..points.len())
        .map(|i| line(points[i], points[(i + 1) % points.len()]))
        .collect()
}

fn assert_lines(shapes: &[Shape], want: &[f64]) {
    let got = profile_lines(shapes);
    assert!(
        got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6),
        "{got:?}, not {want:?}"
    );
}

// ----- Profiles -------------------------------------------------------------------------------

#[test]
fn a_flat_casing_shows_its_two_edges() {
    assert_lines(
        &outline(&[(0., 0.), (60., 0.), (60., 18.), (0., 18.)]),
        &[0., 60.],
    );
}

#[test]
fn steps_and_chamfers_show_each_edge() {
    let casing = [
        (0., 0.),
        (70., 0.),
        (70., 25.),
        (55., 25.),
        (55., 15.),
        (5., 12.),
        (0., 8.),
    ];
    assert_lines(&outline(&casing), &[0., 5., 55., 70.]);
}

#[test]
fn a_point_on_a_flat_face_shows_nothing() {
    assert_lines(
        &outline(&[(0., 0.), (60., 0.), (60., 18.), (30., 18.), (0., 18.)]),
        &[0., 60.],
    );
}

#[test]
fn what_an_overhang_hides_is_left_out() {
    // A groove cut in under a lip that reaches from 40 back to 25.
    let lip = [
        (0., 0.),
        (60., 0.),
        (60., 20.),
        (25., 20.),
        (25., 15.),
        (40., 15.),
        (40., 8.),
        (0., 8.),
    ];
    assert_lines(&outline(&lip), &[0., 25., 60.]);
}

#[test]
fn a_smooth_ogee_shows_no_line_within_it() {
    // Two arcs of 45°, running into each other at (20, 10), and out of the flats either side.
    let r = 10.0 / (1.0 - (PI / 4.0).cos()) / 2.0;
    let w = r * (PI / 4.0).sin();
    let ogee = [
        line((-20., 0.), (0., 0.)),
        Shape::Arc {
            center: v(0., r),
            radius: r,
            start: -FRAC_PI_2,
            sweep: PI / 4.0,
        },
        Shape::Arc {
            center: v(2.0 * w, r - 2.0 * r * (PI / 4.0).cos()),
            radius: r,
            start: FRAC_PI_2,
            sweep: PI / 4.0,
        },
        line(
            (2.0 * w, 2.0 * r * (1.0 - (PI / 4.0).cos())),
            (2.0 * w + 20., 10.),
        ),
    ];
    assert_lines(&ogee, &[-20., 2.0 * w + 20.]);
}

#[test]
fn a_bead_shows_where_it_turns_out_of_sight() {
    // A round bead standing on a flat: a three-quarter circle, wider than its foot.
    let bead = [
        line((0., 0.), (30., 0.)),
        Shape::Circle {
            center: v(50., 5.),
            radius: 8.0,
        },
        line((30., 0.), (80., 0.)),
    ];
    assert_lines(&bead, &[0., 42., 58., 80.]);
}

#[test]
fn a_quarter_round_shows_its_sharp_foot_only_once() {
    // Level at the top, upright at (10, 10), then straight down to the flat.
    let round = [
        line((-20., 10. + 10.), (0., 20.)),
        Shape::Arc {
            center: v(0., 10.),
            radius: 10.0,
            start: 0.0,
            sweep: FRAC_PI_2,
        },
        line((10., 10.), (10., 0.)),
        line((10., 0.), (30., 0.)),
    ];
    assert_lines(&round, &[-20., 10., 30.]);
}

#[test]
fn a_pen_curve_and_an_ellipse_turn_out_of_sight_too() {
    let bulge = [Shape::Bezier {
        p: [v(0., 0.), v(20., 0.), v(20., 10.), v(0., 10.)],
    }];
    assert_lines(&bulge, &[0., 15.]);
    let turned = Shape::Ellipse {
        center: v(0., 0.),
        major: v(30., 30.),
        minor: 10.0,
        start: 0.0,
        sweep: 2.0 * PI,
    };
    let half = (30.0_f64 * 30.0 + 50.0).sqrt();
    assert_lines(&[turned], &[-half, half]);
}

#[test]
fn shapes_that_overlap_show_the_edge_where_they_cross() {
    let mut both = outline(&[(0., 0.), (40., 0.), (0., 40.)]);
    both.extend(outline(&[(0., 0.), (40., 0.), (40., 40.)]));
    assert_lines(&both, &[0., 20., 40.]);
}

#[test]
fn a_profile_without_width_shows_nothing() {
    assert!(profile_lines(&[]).is_empty());
    assert!(profile_lines(&[line((5., 0.), (5., 20.))]).is_empty());
    assert!(profile_lines(&[Shape::Point(v(1., 1.))]).is_empty());
    assert!(profile_lines(&[line((f64::NAN, 0.), (5., 20.))]).is_empty());
}

// ----- Sweeps ---------------------------------------------------------------------------------

/// The seen edges of a casing 60 wide.
const CASING: [f64; 4] = [0., 8., 45., 60.];

fn polyline(doc: &mut Document, points: &[(f64, f64)], closed: bool) -> EntityId {
    let ps: Vec<EntityId> = points.iter().map(|p| doc.add_point(v(p.0, p.1))).collect();
    let mut first = None;
    for i in 0..ps.len() - usize::from(!closed) {
        let l = doc.add_line(ps[i], ps[(i + 1) % ps.len()]).unwrap();
        first.get_or_insert(l);
    }
    first.unwrap()
}

/// An opening 800 wide and 2000 high, drawn up, across and down: the trim is on its left.
fn opening(doc: &mut Document) -> EntityId {
    polyline(
        doc,
        &[(0., 0.), (0., 2000.), (800., 2000.), (800., 0.)],
        false,
    )
}

fn sweep_on(doc: &Document, on: EntityId, lines: &[f64], s: &Settings) -> Vec<SweepPiece> {
    let (chain, closed) = chain_through(doc, on);
    let out = sweep(doc, &chain, closed, lines, s).unwrap();
    check_joined(&out, closed);
    out
}

/// Every line of the profile runs end to end, and each has its own names.
fn check_joined(out: &[SweepPiece], closed: bool) {
    let names: std::collections::BTreeSet<Part> = out.iter().map(|p| p.part).collect();
    assert_eq!(names.len(), out.len(), "two pieces of one name");
    let line_of = |p: &SweepPiece| match p.part {
        Part::Along { line, .. } | Part::CarriedOn { line, .. } => Some(line),
        _ => None,
    };
    for l in 0..=out.iter().filter_map(line_of).max().unwrap() {
        let run: Vec<&SweepPiece> = out.iter().filter(|p| line_of(p) == Some(l)).collect();
        let joins = run.len() - usize::from(!closed);
        for k in 0..joins {
            let (p, q) = (run[k], run[(k + 1) % run.len()]);
            let gap = piece_end(&p.shape, p.forward, true)
                .distance(piece_end(&q.shape, q.forward, false));
            assert!(gap < 1e-6, "line {l} has a gap of {gap}: {p:?} {q:?}");
        }
    }
}

fn mitres(out: &[SweepPiece], after: usize) -> Vec<Shape> {
    let of = |p: &&SweepPiece| matches!(p.part, Part::Mitre { after: a, .. } if a == after);
    out.iter().filter(of).map(|p| p.shape).collect()
}

fn caps(out: &[SweepPiece]) -> Vec<Shape> {
    let of = |p: &&SweepPiece| matches!(p.part, Part::Cap { .. });
    out.iter().filter(of).map(|p| p.shape).collect()
}

fn assert_line(s: &Shape, a: (f64, f64), b: (f64, f64)) {
    match *s {
        Shape::Line { a: p, b: q } => assert!(
            p.distance(v(a.0, a.1)) < 1e-6 && q.distance(v(b.0, b.1)) < 1e-6,
            "{s:?}, not {a:?} to {b:?}"
        ),
        ref other => panic!("not a line: {other:?}"),
    }
}

/// Where each profile line turns from curve `after` to the next.
fn turns_at(out: &[SweepPiece], after: usize) -> Vec<DVec2> {
    let source = |p: &SweepPiece| match p.part {
        Part::Along { line, source, .. } | Part::CarriedOn { line, source, .. } => {
            Some((line, source))
        }
        _ => None,
    };
    let mut at = std::collections::BTreeMap::new();
    for p in out {
        if let Some((line, s)) = source(p)
            && s == after
        {
            at.insert(line, piece_end(&p.shape, p.forward, true));
        }
    }
    at.into_values().collect()
}

/// Every profile line turns on the mitre after curve `after`.
fn assert_on_mitre(out: &[SweepPiece], after: usize) {
    let mitre = mitres(out, after);
    assert!(!mitre.is_empty(), "no mitre after {after}");
    for p in turns_at(out, after) {
        let off = mitre
            .iter()
            .map(|m| crate::distance(m, p))
            .fold(f64::INFINITY, f64::min);
        assert!(off < 1e-4, "{p} is {off} off the mitre {mitre:?}");
    }
}

#[test]
fn a_cased_opening_has_its_lines_two_mitres_and_two_caps() {
    let mut doc = Document::new();
    let on = opening(&mut doc);
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    assert_eq!(out.len(), 4 * 3 + 2 + 2);
    assert_line(&mitres(&out, 0)[0], (0., 2000.), (-60., 2060.));
    assert_line(&mitres(&out, 1)[0], (800., 2000.), (860., 2060.));
    assert_line(&caps(&out)[0], (0., 0.), (-60., 0.));
    assert_line(&caps(&out)[1], (800., 0.), (860., 0.));
    assert_on_mitre(&out, 0);
}

#[test]
fn settings_set_it_back_flip_it_and_leave_out_mitres_and_caps() {
    let mut doc = Document::new();
    let on = opening(&mut doc);
    let s = Settings {
        reveal: 5.0,
        flip: true,
        caps: [false, true],
        mitres: false,
        ..Settings::default()
    };
    let out = sweep_on(&doc, on, &CASING, &s);
    assert_eq!(out.len(), 4 * 3 + 1);
    assert_line(&caps(&out)[0], (805., 0.), (865., 0.));
    // Lines at 65, 57, 20 and 5: the profile's first is now outermost.
    assert_line(&out[0].shape, (-65., 0.), (-65., 2065.));
    assert_line(&out[3].shape, (-57., 0.), (-57., 2057.));
}

#[test]
fn the_other_side_and_a_profile_either_side_of_the_path() {
    let mut doc = Document::new();
    let on = opening(&mut doc);
    let right = Settings {
        side: Side::Right,
        ..Settings::default()
    };
    let out = sweep_on(&doc, on, &CASING, &right);
    assert_line(&mitres(&out, 0)[0], (60., 1940.), (0., 2000.));
    let out = sweep_on(&doc, on, &[-20., 10.], &Settings::default());
    assert_eq!(mitres(&out, 0).len(), 1);
    assert_line(&mitres(&out, 0)[0], (20., 1980.), (-10., 2010.));
}

#[test]
fn a_picture_frame_closes_with_four_mitres_and_no_caps() {
    let mut doc = Document::new();
    let on = polyline(
        &mut doc,
        &[(0., 0.), (0., 300.), (400., 300.), (400., 0.)],
        true,
    );
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    assert_eq!(out.len(), 4 * 4 + 4);
    let corners: Vec<Shape> = (0..4).flat_map(|k| mitres(&out, k)).collect();
    for (inner, outer) in [
        ((0., 0.), (-60., -60.)),
        ((0., 300.), (-60., 360.)),
        ((400., 300.), (460., 360.)),
        ((400., 0.), (460., -60.)),
    ] {
        let at = |s: &&Shape| piece_end(s, true, false).distance(v(inner.0, inner.1)) < 1e-6;
        assert_line(corners.iter().find(at).unwrap(), inner, outer);
    }
}

#[test]
fn a_raked_corner_is_mitred_through_its_middle() {
    let mut doc = Document::new();
    let on = polyline(&mut doc, &[(0., 0.), (0., 100.), (300., 400.)], false);
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    let tan = (PI / 8.0).tan();
    assert_line(&mitres(&out, 0)[0], (0., 100.), (-60., 100. + 60. * tan));
    assert_on_mitre(&out, 0);
}

/// Jambs up to `spring` with an arc over them, 800 wide, its centre `below` the spring.
fn arched(doc: &mut Document, below: f64) -> EntityId {
    let [a, b, c, d] =
        [(0., 0.), (0., 2000.), (800., 2000.), (800., 0.)].map(|p| doc.add_point(v(p.0, p.1)));
    let center = doc.add_point(v(400., 2000. - below));
    let jamb = doc.add_line(a, b).unwrap();
    // (Counter-clockwise, so against travel.)
    doc.add_arc(center, c, b).unwrap();
    doc.add_line(c, d).unwrap();
    jamb
}

#[test]
fn a_round_arch_has_no_mitres() {
    let mut doc = Document::new();
    let on = arched(&mut doc, 0.0);
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    assert_eq!(out.len(), 4 * 3 + 2);
    assert_eq!(caps(&out).len(), 2);
}

#[test]
fn a_segmental_head_has_a_mitre_every_line_turns_on() {
    for (side, reveal) in [(Side::Left, 0.0), (Side::Left, 5.0), (Side::Right, 0.0)] {
        let mut doc = Document::new();
        let on = arched(&mut doc, 300.0);
        let s = Settings {
            side,
            reveal,
            ..Settings::default()
        };
        let out = sweep_on(&doc, on, &CASING, &s);
        for after in [0, 1] {
            assert_on_mitre(&out, after);
            // A parabola: one curve.
            let mitre = mitres(&out, after);
            assert!(matches!(mitre[..], [Shape::Bezier { .. }]), "{mitre:?}");
        }
    }
}

#[test]
fn two_arcs_meet_on_a_curved_mitre() {
    // A pointed arch: arcs of radius 800 struck from the opposite springs.
    let mut doc = Document::new();
    let [a, b] = [(0., 0.), (800., 0.)].map(|p| doc.add_point(v(p.0, p.1)));
    let top = doc.add_point(v(400., 480_000.0_f64.sqrt()));
    let left = doc.add_arc(b, top, a).unwrap();
    doc.add_arc(a, b, top).unwrap();
    // (Travel runs from the right spring to the left, so the trim is on its right.)
    let outside = Settings {
        side: Side::Right,
        ..Settings::default()
    };
    let out = sweep_on(&doc, left, &CASING, &outside);
    // Alike either side, so it stands straight up.
    let rise = |r: f64| (r * r - 160_000.0_f64).sqrt();
    let mitre = mitres(&out, 0);
    assert_eq!(mitre.len(), 1);
    assert_line(&mitre[0], (400., rise(860.)), (400., rise(800.)));
    // Unlike arcs: a curve, followed closely.
    let mut curves = 0;
    for side in [Side::Left, Side::Right] {
        let mut doc = Document::new();
        let (c1, c2) = (v(400., 0.), v(700., 0.));
        let b = v(300., 400.);
        let a = v(400. - c1.distance(b), 0.);
        let c = c2 + c2.distance(b) * DVec2::from_angle(1.0);
        let [a, b, c, c1, c2] = [a, b, c, c1, c2].map(|p| doc.add_point(p));
        let on = doc.add_arc(c1, b, a).unwrap();
        doc.add_arc(c2, c, b).unwrap();
        let out = sweep_on(&doc, on, &CASING, &Settings { side, ..outside });
        assert_on_mitre(&out, 0);
        let mitre = mitres(&out, 0);
        assert!(mitre.len() <= 4, "{} curves", mitre.len());
        // (Straight where a side was carried on.)
        let carried = |p: &SweepPiece| matches!(p.part, Part::CarriedOn { .. });
        let curved = |m: &Shape| matches!(m, Shape::Bezier { .. });
        assert_eq!(
            mitre.iter().any(curved),
            !out.iter().any(carried),
            "{mitre:?}"
        );
        curves += usize::from(mitre.iter().any(curved));
    }
    assert!(curves > 0);
}

#[test]
fn a_corner_an_arc_bends_away_from_is_carried_on_to_the_mitre() {
    // Up a jamb, then along an arc that sags: a live offset cuts this corner across.
    let mut doc = Document::new();
    let [a, b, c] = [(0., 0.), (0., 500.), (800., 500.)].map(|p| doc.add_point(v(p.0, p.1)));
    let center = doc.add_point(v(400., 900.));
    let on = doc.add_line(a, b).unwrap();
    doc.add_arc(center, b, c).unwrap();
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    let carried = |p: &&SweepPiece| matches!(p.part, Part::CarriedOn { .. });
    // The jamb's lines grow; the arc's get a straight end (the one on the path has no need).
    assert_eq!(out.iter().filter(carried).count(), 3);
    assert_on_mitre(&out, 0);
    assert!(matches!(mitres(&out, 0)[..], [Shape::Line { .. }]));
}

#[test]
fn pen_curves_are_mitred_on_both_sides_of_the_corner() {
    for side in [Side::Left, Side::Right] {
        for s in [&CASING[..], &[-15.0, -5.0, 10.0, 25.0]] {
            let mut doc = Document::new();
            let p = [
                (0., 0.),
                (-60., 300.),
                (40., 500.),
                (0., 800.),
                (200., 900.),
                (500., 700.),
                (800., 800.),
            ]
            .map(|p| doc.add_point(v(p.0, p.1)));
            let on = doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
            doc.add_bezier(p[3], p[4], p[5], p[6]).unwrap();
            let settings = Settings {
                side,
                ..Settings::default()
            };
            let out = sweep_on(&doc, on, s, &settings);
            assert_on_mitre(&out, 0);
        }
    }
}

#[test]
fn a_closed_path_of_curves_carries_its_last_corner_on() {
    // A leaf of two pen curves and a base: its last corner is where a curve meets a line.
    let mut doc = Document::new();
    let p = [
        (0., 0.),
        (0., 200.),
        (150., 400.),
        (300., 400.),
        (600., 400.),
        (600., 0.),
    ]
    .map(|p| doc.add_point(v(p.0, p.1)));
    let on = doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
    doc.add_line(p[3], p[4]).unwrap();
    doc.add_line(p[4], p[5]).unwrap();
    doc.add_line(p[5], p[0]).unwrap();
    // From the curve round, and from the line round.
    let (chain, closed) = chain_through(&doc, on);
    assert!(closed);
    for turn in 0..chain.len() {
        let mut chain = chain.clone();
        chain.rotate_left(turn);
        for side in [Side::Left, Side::Right] {
            let settings = Settings {
                side,
                ..Settings::default()
            };
            let out = sweep(&doc, &chain, closed, &CASING, &settings).unwrap();
            check_joined(&out, closed);
            // (The curve runs smoothly into the top.)
            for (k, (id, _)) in chain.iter().enumerate() {
                let next = chain[(k + 1) % chain.len()].0;
                let ends = |e| doc.get(e).and_then(|e| e.kind.ends()).unwrap();
                if ends(*id).contains(&p[3]) && ends(next).contains(&p[3]) {
                    assert!(mitres(&out, k).is_empty());
                } else {
                    assert_on_mitre(&out, k);
                }
            }
        }
    }
}

#[test]
fn a_round_window_is_rings() {
    let mut doc = Document::new();
    let c = doc.add_point(v(0., 0.));
    let on = doc.add_circle(c, 300.0).unwrap();
    let out = sweep_on(&doc, on, &CASING, &Settings::default());
    let radii: Vec<f64> = out
        .iter()
        .map(|p| match p.shape {
            Shape::Circle { radius, .. } => radius,
            ref other => panic!("not a circle: {other:?}"),
        })
        .collect();
    assert_eq!(radii, [300., 308., 345., 360.]);
}

#[test]
fn what_cannot_be_swept_says_why() {
    let mut doc = Document::new();
    let on = polyline(
        &mut doc,
        &[(0., 0.), (0., 100.), (100., 100.), (100., 0.)],
        false,
    );
    let (chain, closed) = chain_through(&doc, on);
    let inside = Settings {
        side: Side::Right,
        ..Settings::default()
    };
    let e = sweep(&doc, &chain, closed, &CASING, &inside).unwrap_err();
    assert_eq!(e.to_string(), "the trim is too wide for the path");
    let none = Settings::default();
    assert_eq!(
        sweep(&doc, &[], false, &CASING, &none),
        Err(SweepError::NoPath)
    );
    for lines in [
        &[][..],
        &[5.0],
        &[5.0, 5.0],
        &[0.0, f64::NAN, f64::INFINITY],
    ] {
        assert_eq!(
            sweep(&doc, &chain, closed, lines, &none),
            Err(SweepError::NoWidth)
        );
    }
}

#[test]
fn a_block_gives_the_lines_of_its_solid_curves_that_show() {
    let item = |shape, style, hidden| BlockItem {
        shape,
        style,
        appearance: Default::default(),
        under: false,
        hidden,
    };
    let items = [
        item(line((0., 5.), (60., 5.)), LineKind::Solid, false),
        item(line((-20., 0.), (90., 0.)), LineKind::Construction, false),
        item(line((60., 9.), (80., 9.)), LineKind::Solid, true),
    ];
    assert_eq!(block_lines(&items), [0., 60.]);
}

// ----- Found by trying to break it --------------------------------------------------------------

#[test]
fn an_ogee_of_quarter_rounds_shows_no_line_where_it_stands_upright() {
    // (Their ends differ by a rounding error, which is a long way down where they are upright.)
    for (x, r) in [(1006.7, 22.4), (44.9, 22.9)] {
        let ogee = [
            Shape::Arc {
                center: v(x, 0.),
                radius: r,
                start: 0.0,
                sweep: FRAC_PI_2,
            },
            Shape::Arc {
                center: v(x + 2.0 * r, 0.),
                radius: r,
                start: PI,
                sweep: FRAC_PI_2,
            },
        ];
        assert_lines(&ogee, &[x, x + 2.0 * r]);
    }
}

#[test]
fn a_pen_curve_that_crosses_itself_shows_the_crossing() {
    let looped = [Shape::Bezier {
        p: [v(0., 20.), v(30., -10.), v(-10., -10.), v(20., 20.)],
    }];
    assert_lines(&looped, &[0., 10., 20.]);
}

#[test]
fn an_elliptical_head_has_a_clean_mitre_on_both_sides() {
    let mut doc = Document::new();
    let [a, b, c, o, major, minor] = [
        (0., 0.),
        (0., 2050.),
        (800., 2050.),
        (400., 1900.),
        (900., 1900.),
        (400., 2150.),
    ]
    .map(|p| doc.add_point(v(p.0, p.1)));
    let jamb = doc.add_line(a, b).unwrap();
    let head = doc.add_ellipse_arc(o, major, minor, c, b).unwrap();
    for side in [Side::Left, Side::Right] {
        let settings = Settings {
            side,
            ..Settings::default()
        };
        let out = sweep_on(&doc, jamb, &CASING, &settings);
        assert_on_mitre(&out, 0);
        let mitre = mitres(&out, 0);
        assert!(mitre.len() <= 3, "{} pieces", mitre.len());
        // As far from the jamb as from the head, where it closes.
        if side == Side::Right {
            for m in &mitre {
                let p = m.point_at(0.5);
                let off = p.x - crate::distance(&doc.shape(head).unwrap(), p);
                assert!(off.abs() < 0.1, "{off} at {p}");
            }
        }
    }
}

#[test]
fn a_segmental_head_is_cased_alike_whichever_way_its_jambs_were_drawn() {
    for side in [Side::Left, Side::Right] {
        let mut doc = Document::new();
        let [a, b, c, d] =
            [(0., 0.), (0., 2000.), (800., 2000.), (800., 0.)].map(|p| doc.add_point(v(p.0, p.1)));
        let center = doc.add_point(v(400., 1700.));
        let jamb = doc.add_line(b, a).unwrap();
        doc.add_arc(center, c, b).unwrap();
        doc.add_line(c, d).unwrap();
        let settings = Settings {
            side,
            ..Settings::default()
        };
        let out = sweep_on(&doc, jamb, &CASING, &settings);
        for after in [0, 1] {
            assert_on_mitre(&out, after);
            assert_eq!(mitres(&out, after).len(), 1);
        }
    }
}

#[test]
fn every_line_of_a_corner_is_carried_on_where_any_is() {
    // Two arcs bending opposite ways: near in, their offsets would still meet by growing.
    let mut doc = Document::new();
    let [a, b, c, c1, c2] = [
        (0., 0.),
        (670., -150.),
        (1130., 520.),
        (375., 311. / 3.),
        (3236. / 3., 187. / 3.),
    ]
    .map(|p| doc.add_point(v(p.0, p.1)));
    let on = doc.add_arc(c1, a, b).unwrap();
    doc.add_arc(c2, c, b).unwrap();
    let right = Settings {
        side: Side::Right,
        ..Settings::default()
    };
    let out = sweep_on(&doc, on, &[0., 23., 34., 70., 76.], &right);
    assert_on_mitre(&out, 0);
    assert!(matches!(mitres(&out, 0)[..], [Shape::Line { .. }]));
}

#[test]
fn trim_carried_on_across_itself_is_too_wide() {
    // The path comes back 200 above a corner whose trim is carried on past it.
    let mut doc = Document::new();
    let p = [
        (0., 0.),
        (0., 500.),
        (800., 500.),
        (800., 700.),
        (-200., 700.),
    ]
    .map(|p| doc.add_point(v(p.0, p.1)));
    let center = doc.add_point(v(400., 900.));
    let on = doc.add_line(p[0], p[1]).unwrap();
    doc.add_arc(center, p[1], p[2]).unwrap();
    doc.add_line(p[2], p[3]).unwrap();
    doc.add_line(p[3], p[4]).unwrap();
    let (chain, closed) = chain_through(&doc, on);
    let s = Settings::default();
    let e = sweep(&doc, &chain, closed, &[0., 60.], &s).unwrap_err();
    assert_eq!(e.to_string(), "the trim is too wide for the path");
    assert!(sweep(&doc, &chain, closed, &[0., 40.], &s).is_ok());
}
