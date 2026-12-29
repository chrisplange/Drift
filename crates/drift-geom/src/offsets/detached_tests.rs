//! Offsets whose pieces no longer join up are refused (#597): neighbours that have passed
//! each other, a gap left at a notch, sides of a narrow stretch offset past each other, an
//! arc grown round to cross its neighbour or wrapped past its other end, and grown up
//! against the chain. Where an arc would fold back into a corner as a spur, the corner is
//! cut straight. Self-crossing sources still offset.

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// The offset of the chain through `id`, `distance` towards `side`.
fn offset(
    doc: &Document,
    id: EntityId,
    side: DVec2,
    distance: f64,
) -> Result<Vec<OffsetPiece>, OffsetError> {
    let (chain, closed) = chain_through(doc, id);
    pieces(doc, &chain, closed, side_sign(doc, &chain, side) * distance)
}

/// Each piece's travel end is the next one's travel start (round to the first if closed).
fn joined(doc: &Document, id: EntityId, p: &[OffsetPiece]) -> bool {
    let closed = chain_through(doc, id).1;
    let n = p.len();
    (0..n).filter(|&k| closed || k + 1 < n).all(|k| {
        let j = (k + 1) % n;
        piece_end(&p[k].shape, p[k].forward, true).distance(piece_end(
            &p[j].shape,
            p[j].forward,
            false,
        )) < 1e-6
    })
}

/// A chord (−5, 5√3)–(5, 5√3) closed by the arc of radius 10 about the origin above it.
fn segment() -> (Document, EntityId) {
    let mut doc = Document::default();
    let h = 3f64.sqrt() * 5.0;
    let (p, q, c) = (
        doc.add_point(v(-5.0, h)),
        doc.add_point(v(5.0, h)),
        doc.add_point(v(0.0, 0.0)),
    );
    let chord = doc.add_line(p, q).unwrap();
    doc.add_arc(c, q, p).unwrap();
    (doc, chord)
}

#[test]
fn a_line_and_arc_that_have_passed_each_other_are_refused() {
    let (doc, chord) = segment();
    // Inwards by 1 the chord (at 9.66) is above the arc (radius 9): they don't meet.
    assert_eq!(
        offset(&doc, chord, v(0.0, 9.3), 1.0),
        Err(OffsetError::TooLarge)
    );
    // Less far in, and outwards, they still meet.
    for (side, d) in [(v(0.0, 9.3), 0.5), (v(0.0, 5.0), 1.0)] {
        let p = offset(&doc, chord, side, d).unwrap();
        assert!(joined(&doc, chord, &p), "{p:?}");
    }
}

/// A line, a half circle of radius 1 bulging up, and a line, along y = 0.
fn bump() -> (Document, EntityId) {
    let mut doc = Document::default();
    let [a, b, c, e, f] = [
        v(-10.0, 0.0),
        v(-1.0, 0.0),
        v(0.0, 0.0),
        v(1.0, 0.0),
        v(10.0, 0.0),
    ]
    .map(|p| doc.add_point(p));
    let first = doc.add_line(a, b).unwrap();
    doc.add_arc(c, e, b).unwrap();
    doc.add_line(e, f).unwrap();
    (doc, first)
}

#[test]
fn a_gap_left_at_a_notch_is_refused() {
    let (doc, first) = bump();
    // Under the bump by 0.9 its arc (radius 0.1) is far short of the lines (at y = −0.9).
    assert_eq!(
        offset(&doc, first, v(-5.0, -3.0), 0.9),
        Err(OffsetError::TooLarge)
    );
    // Above it, by any distance, they meet.
    let p = offset(&doc, first, v(-5.0, 3.0), 3.0).unwrap();
    assert!(joined(&doc, first, &p), "{p:?}");
}

#[test]
fn a_corner_where_an_arc_would_fold_back_is_cut_straight() {
    let (doc, first) = bump();
    // Under the bump by 0.4 the lines and the arc (radius 0.6) meet only grown past the
    // corners, at (±0.45, −0.4): the arc would run back up into each corner, a spur. Each
    // corner is cut straight across instead, from the line's end to the arc's.
    let p = offset(&doc, first, v(-5.0, -3.0), 0.4).unwrap();
    assert!(joined(&doc, first, &p), "{p:?}");
    let bridges: Vec<Shape> = p.iter().filter(|p| p.bridge).map(|p| p.shape).collect();
    assert_eq!(bridges.len(), 2, "{p:?}");
    let Shape::Line { a, b } = bridges[0] else {
        panic!("a straight cut: {:?}", bridges[0])
    };
    assert!(a.distance(v(-1.0, -0.4)) < 1e-9 && b.distance(v(-0.6, 0.0)) < 1e-9);
    // As little as you like: the bay keeps its offset, cut at the corners.
    assert!(offset(&doc, first, v(-5.0, -3.0), 0.001).is_ok());
    // Grown to meet where the arc bends the way the corner turns, it is a mitre with no
    // cut: a segment's chord and arc, outwards, and two lines.
    let (doc, chord) = segment();
    let p = offset(&doc, chord, v(0.0, 5.0), 1.0).unwrap();
    assert!(
        joined(&doc, chord, &p) && p.iter().all(|p| !p.bridge),
        "{p:?}"
    );
    let mut doc = Document::default();
    let ids = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)].map(|p| doc.add_point(p));
    let first = doc.add_line(ids[0], ids[1]).unwrap();
    doc.add_line(ids[1], ids[2]).unwrap();
    let p = offset(&doc, first, v(5.0, -5.0), 2.0).unwrap();
    assert!(p.iter().all(|p| !p.bridge), "{p:?}");
}

#[test]
fn a_join_a_hair_off_tangent_still_offsets() {
    // A line into an arc whose start is off tangent by 1e-4 rad (0.006°), bending the
    // other way: offset towards its centre at any of these distances.
    for d in [0.01, 0.1, 1.0] {
        let mut doc = Document::default();
        let e = 1e-4_f64;
        let [a, b, c] =
            [v(-10.0, 0.0), v(0.0, 0.0), v(5.0 * e.sin(), 5.0 * e.cos())].map(|p| doc.add_point(p));
        let first = doc.add_line(a, b).unwrap();
        let end = doc.add_point(
            v(5.0 * e.sin(), 5.0 * e.cos())
                + DVec2::from_angle(-std::f64::consts::FRAC_PI_2 - e + 1.0) * 5.0,
        );
        doc.add_arc(c, b, end).unwrap();
        let p = offset(&doc, first, v(1.0, 2.0), d).unwrap();
        assert!(joined(&doc, first, &p), "{d}: {p:?}");
    }
}

/// An arc through `from` and `to` turning `sweep` (counter-clockwise if positive) between.
fn arc_by(doc: &mut Document, from: EntityId, to: EntityId, sweep: f64) -> EntityId {
    let (p, q) = (doc.point(from).unwrap(), doc.point(to).unwrap());
    let half = (q - p) / 2.0;
    let centre = p + half + half.perp() / (sweep / 2.0).tan();
    let c = doc.add_point(centre);
    if sweep > 0.0 {
        doc.add_arc(c, from, to).unwrap()
    } else {
        doc.add_arc(c, to, from).unwrap()
    }
}

#[test]
fn an_arc_trimmed_round_past_its_other_end_is_refused() {
    // Two arcs whose offset trims the first past its own start: it would wrap to 344°.
    let mut doc = Document::default();
    let [a, b, c] = [v(7.287, 3.175), v(6.223, 7.264), v(-6.238, -0.550)].map(|p| doc.add_point(p));
    let first = arc_by(&mut doc, a, b, 0.3753);
    arc_by(&mut doc, b, c, -1.5768);
    let (chain, closed) = chain_through(&doc, first);
    assert_eq!(chain.len(), 2);
    assert_eq!(
        pieces(&doc, &chain, closed, 2.23),
        Err(OffsetError::TooLarge)
    );
    // The other way the corner opens, and is cut straight.
    let p = pieces(&doc, &chain, closed, -2.23).unwrap();
    assert!(p.iter().any(|p| p.bridge), "{p:?}");
}

/// No piece comes nearer the chain than the distance.
fn keeps_off(doc: &Document, chain: &[(EntityId, bool)], p: &[OffsetPiece], d: f64) -> bool {
    p.iter().all(|p| {
        p.shape.flatten(1e-3).into_iter().all(|q| {
            let near = |(c, _): &(EntityId, bool)| crate::distance(&doc.shape(*c).unwrap(), q);
            chain.iter().map(near).fold(f64::INFINITY, f64::min) > d.abs() - 2e-3
        })
    })
}

#[test]
fn an_arc_grown_up_against_the_chain_is_refused() {
    // A line and two arcs that double back over it: an arc grown to meet its neighbour comes
    // nearer to the chain than the distance, which no offset does.
    let mut doc = Document::default();
    let ps = [v(-5.0, -4.0), v(10.0, 6.0), v(-1.0, -1.0), v(8.0, 0.0)].map(|p| doc.add_point(p));
    let first = doc.add_line(ps[0], ps[1]).unwrap();
    arc_by(&mut doc, ps[1], ps[2], 1.1);
    arc_by(&mut doc, ps[2], ps[3], 1.7);
    let (chain, closed) = chain_through(&doc, first);
    assert_eq!(
        pieces(&doc, &chain, closed, -1.0),
        Err(OffsetError::TooLarge)
    );
}

#[test]
fn a_line_drawn_against_travel_meets_its_arc_at_the_corner() {
    // Three arcs and a line, closed. The line is stored against travel: its corner was once
    // taken to be its other end, and the crossing nearest that sent the next arc round 63°.
    let mut doc = Document::default();
    let ps = [
        v(5.915, 6.002),
        v(-7.966, 1.588),
        v(-3.214, -5.241),
        v(6.158, -3.118),
    ]
    .map(|p| doc.add_point(p));
    let first = arc_by(&mut doc, ps[0], ps[1], -0.3450);
    arc_by(&mut doc, ps[1], ps[2], -0.4080);
    arc_by(&mut doc, ps[2], ps[3], 1.6858);
    doc.add_line(ps[3], ps[0]).unwrap();
    let (chain, closed) = chain_through(&doc, first);
    assert!(closed);
    for d in [-0.359, 0.359] {
        let p = pieces(&doc, &chain, closed, d).unwrap();
        assert!(joined(&doc, first, &p) && keeps_off(&doc, &chain, &p, d));
    }
}

#[test]
fn a_segmental_head_is_offset_alike_whichever_way_its_jambs_were_drawn() {
    let head = |down: bool| {
        let mut doc = Document::default();
        let [a, b, c, e] = [v(0.0, 0.0), v(0.0, 2000.0), v(800.0, 2000.0), v(800.0, 0.0)]
            .map(|p| doc.add_point(p));
        let centre = doc.add_point(v(400.0, 1700.0));
        let arc = doc.add_arc(centre, c, b).unwrap();
        for (foot, top) in [(a, b), (e, c)] {
            let (p, q) = if down { (top, foot) } else { (foot, top) };
            doc.add_line(p, q).unwrap();
        }
        let (chain, closed) = chain_through(&doc, arc);
        [60.0, -60.0].map(|d| {
            let p = pieces(&doc, &chain, closed, d).unwrap();
            assert!(joined(&doc, arc, &p) && keeps_off(&doc, &chain, &p, d));
            p.iter().map(|p| p.shape.length()).sum::<f64>()
        })
    };
    let (up, down) = (head(false), head(true));
    assert!((up[0] - down[0]).abs() < 1e-6 && (up[1] - down[1]).abs() < 1e-6);
}

#[test]
fn a_line_running_gently_off_a_pen_curve_leaves_it_at_its_end() {
    // The corner opens by 2°: the line, run on, crosses the curve's offset a metre back.
    let mut doc = Document::default();
    let p = [
        v(0.0, 0.0),
        v(-110.0, 350.0),
        v(36.0, 830.0),
        v(80.0, 1160.0),
        v(120.0, 1580.0),
    ]
    .map(|p| doc.add_point(p));
    let first = doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
    doc.add_line(p[3], p[4]).unwrap();
    let (chain, closed) = chain_through(&doc, first);
    for d in [-9.0, -21.0, -23.0, 9.0, 23.0] {
        let p = pieces(&doc, &chain, closed, d).unwrap();
        assert!(joined(&doc, first, &p));
        let line = p.last().unwrap().shape.length();
        assert!((line - 421.9).abs() < 2.0, "{d}: the line is {line} long");
    }
}

#[test]
fn walls_offset_past_each_other_without_meeting_are_refused() {
    // A plate with a narrow notch up from its bottom (1 from the floor, 4 wide): in by
    // 0.6, the bottom's offset and the notch floor's cross, with nothing else to stop it.
    let mut doc = Document::default();
    let pts = [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (12.0, 10.0),
        (12.0, 1.0),
        (8.0, 1.0),
        (8.0, 10.0),
        (0.0, 10.0),
    ]
    .map(|(x, y)| doc.add_point(v(x, y)));
    let first = doc.add_line(pts[0], pts[1]).unwrap();
    for k in 1..pts.len() {
        doc.add_line(pts[k], pts[(k + 1) % pts.len()]).unwrap();
    }
    assert!(offset(&doc, first, v(5.0, 5.0), 0.4).is_ok());
    assert_eq!(
        offset(&doc, first, v(5.0, 5.0), 0.6),
        Err(OffsetError::TooLarge)
    );
}

#[test]
fn the_sides_of_a_narrow_stretch_never_pass_each_other() {
    // A lens of two arcs of radius √500 about (0, ∓20), 2.36 thick each side of y = 0.
    let mut doc = Document::default();
    let [l, r, c1, c2] =
        [v(-10.0, 0.0), v(10.0, 0.0), v(0.0, -20.0), v(0.0, 20.0)].map(|p| doc.add_point(p));
    let upper = doc.add_arc(c1, r, l).unwrap();
    doc.add_arc(c2, l, r).unwrap();
    let p = offset(&doc, upper, v(0.0, 0.0), 2.3).unwrap();
    assert!(joined(&doc, upper, &p), "{p:?}");
    assert_eq!(
        offset(&doc, upper, v(0.0, 0.0), 3.0),
        Err(OffsetError::TooLarge)
    );
    // A corridor of lines 2 wide (open, as a U): its far end would run backwards.
    let mut doc = Document::default();
    let ids = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 2.0), v(0.0, 2.0)].map(|p| doc.add_point(p));
    let first = doc.add_line(ids[0], ids[1]).unwrap();
    doc.add_line(ids[1], ids[2]).unwrap();
    doc.add_line(ids[2], ids[3]).unwrap();
    assert!(offset(&doc, first, v(5.0, 1.0), 0.9).is_ok());
    assert_eq!(
        offset(&doc, first, v(5.0, 1.0), 1.5),
        Err(OffsetError::TooLarge)
    );
}

#[test]
fn an_arc_grown_round_to_cross_its_neighbour_is_refused() {
    // Two half circles of radius 5 side by side, meeting at (5, 0).
    let mut doc = Document::default();
    let [c1, c2, s, m, e] = [
        v(0.0, 0.0),
        v(10.0, 0.0),
        v(-5.0, 0.0),
        v(5.0, 0.0),
        v(15.0, 0.0),
    ]
    .map(|p| doc.add_point(p));
    let first = doc.add_arc(c1, m, s).unwrap();
    doc.add_arc(c2, e, m).unwrap();
    let p = offset(&doc, first, v(0.0, -10.0), 4.0).unwrap();
    assert!(joined(&doc, first, &p), "{p:?}");
    // Further, the circles' crossings are as near the corner below it as above: the one
    // below makes each arc two thirds of a circle, crossing the other above.
    assert_eq!(
        offset(&doc, first, v(0.0, -10.0), 4.9),
        Err(OffsetError::TooLarge)
    );
}

#[test]
fn a_self_crossing_source_still_offsets() {
    // A bow tie: its two diagonals cross.
    let mut doc = Document::default();
    let p = [v(0.0, 0.0), v(10.0, 10.0), v(10.0, 0.0), v(0.0, 10.0)].map(|q| doc.add_point(q));
    let first = doc.add_line(p[0], p[1]).unwrap();
    for k in 1..4 {
        doc.add_line(p[k], p[(k + 1) % 4]).unwrap();
    }
    let made = offset(&doc, first, v(9.0, 5.0), 0.5).unwrap();
    assert_eq!(made.len(), 4);
    assert!(joined(&doc, first, &made), "{made:?}");
}

#[test]
fn only_what_is_still_on_a_piece_is_checked_as_grown() {
    // A line whose start was trimmed past where it ended, and whose end grew: only the
    // part from its new start to its new end is on it.
    let before = Shape::Line {
        a: v(0.0, 0.0),
        b: v(10.0, 0.0),
    };
    let after = Shape::Line {
        a: v(12.0, 0.0),
        b: v(15.0, 0.0),
    };
    let grown = grown_points(&before, &after);
    assert!(!grown.is_empty());
    assert!(
        grown.iter().all(|p| (12.0..=15.0).contains(&p.x)),
        "{grown:?}"
    );
    // Trimmed at both ends: nothing grew.
    let after = Shape::Line {
        a: v(2.0, 0.0),
        b: v(8.0, 0.0),
    };
    assert!(grown_points(&before, &after).is_empty());
    // An arc trimmed at its start past where it ended, grown at its end: the same.
    let arc = |start: f64, sweep: f64| Shape::Arc {
        center: DVec2::ZERO,
        radius: 1.0,
        start,
        sweep,
    };
    let grown = grown_points(&arc(0.0, 1.0), &arc(1.2, 0.5));
    assert!(!grown.is_empty());
    assert!(
        grown.iter().all(|p| {
            let a = p.y.atan2(p.x);
            (1.2 - 1e-9..=1.7 + 1e-9).contains(&a)
        }),
        "{grown:?}"
    );
}

#[test]
fn a_line_grown_to_a_fitted_curve_is_not_refused_for_its_fit() {
    // A line, a pen curve and a line, offset 1.928 to one side: the first line grows to meet
    // the curve's fitted offset a hair (its fit) nearer than the distance. It is an offset.
    let mut doc = Document::default();
    let [a, b, c1, c2, e, f] = [
        v(-7.703, -2.772),
        v(0.950, -5.621),
        v(3.217, -6.394),
        v(5.879, -4.953),
        v(6.473, -2.633),
        v(12.0, 1.0),
    ]
    .map(|p| doc.add_point(p));
    let first = doc.add_line(a, b).unwrap();
    doc.add_bezier(b, c1, c2, e).unwrap();
    doc.add_line(e, f).unwrap();
    let (chain, closed) = chain_through(&doc, first);
    for d in [-1.928, -1.0, -0.5, 1.928] {
        let p = pieces(&doc, &chain, closed, d);
        assert!(p.is_ok(), "{d}: {p:?}");
    }
}

#[test]
fn a_cut_too_short_to_see_keeps_the_plain_join() {
    // A line into an arc 1e-4 rad off tangent, bending the other way, offset 1: the cut
    // would be 1e-4 long. The two meet instead, with no extra piece.
    let mut doc = Document::default();
    let e = 1e-4_f64;
    let centre = v(5.0 * e.sin(), 5.0 * e.cos());
    let [a, b, c] = [v(-10.0, 0.0), v(0.0, 0.0), centre].map(|p| doc.add_point(p));
    let first = doc.add_line(a, b).unwrap();
    let end =
        doc.add_point(centre + DVec2::from_angle(-std::f64::consts::FRAC_PI_2 - e + 1.0) * 5.0);
    doc.add_arc(c, b, end).unwrap();
    let p = offset(&doc, first, v(1.0, 2.0), 1.0).unwrap();
    assert!(joined(&doc, first, &p), "{p:?}");
    assert!(p.iter().all(|p| !p.bridge), "{p:?}");
}

#[test]
fn the_ends_of_three_open_lines_offset_across_each_other_are_refused() {
    // (0, 0) → (10, 0) → (10, 10) → (0, 0.5), open, offset 1 inwards: the first and last
    // lines' offsets cross, though neither is the other's neighbour.
    let mut doc = Document::default();
    let p = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 0.5)].map(|q| doc.add_point(q));
    let first = doc.add_line(p[0], p[1]).unwrap();
    doc.add_line(p[1], p[2]).unwrap();
    doc.add_line(p[2], p[3]).unwrap();
    assert!(!chain_through(&doc, first).1, "open");
    assert_eq!(
        offset(&doc, first, v(7.0, 3.0), 1.0),
        Err(OffsetError::TooLarge)
    );
    // Less far in, they don't meet.
    assert!(offset(&doc, first, v(7.0, 3.0), 0.1).is_ok());
}
