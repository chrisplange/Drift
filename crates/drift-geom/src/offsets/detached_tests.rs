//! Offsets whose pieces no longer join up are refused (#597): neighbours that have passed
//! each other, a gap left at a notch, an arc grown back into a corner as a spur, sides of a
//! narrow stretch offset past each other, and an arc grown round to cross its neighbour.
//! Self-crossing sources still offset.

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
fn an_arc_grown_back_into_a_corner_as_a_spur_is_refused() {
    let (doc, first) = bump();
    // Under the bump by 0.4 the lines and the arc (radius 0.6) meet only grown past the
    // corners, at (±0.45, −0.4): the arc then runs back up into each corner, a spur.
    assert_eq!(
        offset(&doc, first, v(-5.0, -3.0), 0.4),
        Err(OffsetError::TooLarge)
    );
    // Grown to meet where the arc bends the way the corner turns, it is an offset: a
    // segment's chord and arc, outwards.
    let (doc, chord) = segment();
    let p = offset(&doc, chord, v(0.0, 5.0), 1.0).unwrap();
    assert!(joined(&doc, chord, &p), "{p:?}");
    // And lines grown to a mitre.
    let mut doc = Document::default();
    let ids = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)].map(|p| doc.add_point(p));
    let first = doc.add_line(ids[0], ids[1]).unwrap();
    doc.add_line(ids[1], ids[2]).unwrap();
    assert!(offset(&doc, first, v(5.0, -5.0), 2.0).is_ok());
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
