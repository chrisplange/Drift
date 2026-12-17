use std::f64::consts::{FRAC_PI_2, TAU};

use drift_core::{Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape};
use drift_solver::Param;

use super::*;
use crate::editor::Editor;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// An empty sketch with automatic relations on, as the app starts.
fn related() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed
}

/// (Within the solver's bar: a billionth of a quarter of the sketch's size, which for
/// these sketches of up to some 200 mm is under 1e-7.)
fn close(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-7
}

/// An editor with lines between the given point pairs; returns the line ids.
fn with_lines(lines: &[(DVec2, DVec2)]) -> (Editor, Vec<EntityId>) {
    let mut ed = related();
    ed.doc.begin();
    let ids = lines
        .iter()
        .map(|(a, b)| {
            let pa = ed.doc.add_point(*a);
            let pb = ed.doc.add_point(*b);
            ed.doc.add_line(pa, pb).unwrap()
        })
        .collect();
    ed.commit("Setup");
    (ed, ids)
}

fn ends(ed: &Editor, line: EntityId) -> (DVec2, DVec2) {
    match ed.doc.shape(line) {
        Some(Shape::Line { a, b }) => (a, b),
        other => panic!("not a line: {other:?}"),
    }
}

fn count(ed: &Editor, f: impl Fn(&Constraint) -> bool) -> usize {
    ed.doc.constraints().filter(|(_, c)| f(c)).count()
}

fn lines(ed: &Editor) -> Vec<(DVec2, DVec2)> {
    ed.doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { .. } => Some(ends(ed, id)),
            _ => None,
        })
        .collect()
}

/// A horizontal line crossed by two vertical ones at x = 10 and 20.
fn crossed() -> (Editor, Vec<EntityId>) {
    with_lines(&[
        (v(0.0, 0.0), v(30.0, 0.0)),
        (v(10.0, -5.0), v(10.0, 5.0)),
        (v(20.0, -5.0), v(20.0, 5.0)),
    ])
}

#[test]
fn trim_removes_the_middle_piece() {
    let (mut ed, ids) = crossed();
    ed.trim_at(ids[0], v(15.0, 0.3)).unwrap();
    assert_eq!(ends(&ed, ids[0]), (v(0.0, 0.0), v(10.0, 0.0)));
    assert!(
        lines(&ed)
            .iter()
            .any(|l| close(l.0, v(20.0, 0.0)) && close(l.1, v(30.0, 0.0)))
    );
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Collinear { .. })), 1);
    assert_eq!(
        count(&ed, |c| matches!(c, Constraint::PointOnCurve { .. })),
        2
    );
    assert!(ed.analysis().conflicts.is_empty());
    // One undo step.
    ed.undo();
    assert_eq!(ends(&ed, ids[0]), (v(0.0, 0.0), v(30.0, 0.0)));
    assert_eq!(lines(&ed).len(), 3);
}

#[test]
fn trim_shortens_at_the_end_and_removes_uncut_curves() {
    let (mut ed, ids) = crossed();
    let before = ed.doc.len();
    ed.trim_at(ids[0], v(27.0, 0.0)).unwrap();
    assert_eq!(ends(&ed, ids[0]), (v(0.0, 0.0), v(20.0, 0.0)));
    // The old end point went; a new point (on the cutting line) replaced it.
    assert_eq!(ed.doc.len(), before);
    // A vertical line cut once: the piece below goes.
    ed.trim_at(ids[1], v(10.0, -3.0)).unwrap();
    assert_eq!(ends(&ed, ids[1]), (v(10.0, 0.0), v(10.0, 5.0)));
    // A line nothing cuts is removed entirely.
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(5.0, 0.0))]);
    ed.trim_at(ids[0], v(2.0, 0.0)).unwrap();
    assert!(ed.doc.is_empty());
}

#[test]
fn trim_joins_an_existing_end_point() {
    // A T: the stem's end sits on the bar.
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(30.0, 0.0)), (v(10.0, 0.0), v(10.0, 8.0))]);
    ed.trim_at(ids[0], v(4.0, 0.0)).unwrap();
    let Some(EntityKind::Line { a: bar_a, .. }) = ed.doc.get(ids[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    let Some(EntityKind::Line { a: stem_a, .. }) = ed.doc.get(ids[1]).map(|e| e.kind) else {
        panic!("not a line")
    };
    assert_eq!(bar_a, stem_a, "now connected");
    assert_eq!(
        count(&ed, |c| matches!(c, Constraint::PointOnCurve { .. })),
        0
    );
}

#[test]
fn trimming_a_circle_leaves_an_arc_with_its_relations() {
    let (mut ed, _) = with_lines(&[
        (v(-10.0, 3.0), v(10.0, 3.0)),
        (v(-10.0, -3.0), v(10.0, -3.0)),
    ]);
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let circle = ed.doc.add_circle(c, 5.0).unwrap();
    ed.doc
        .add_constraint(Constraint::Radius {
            curve: circle,
            value: 5.0,
        })
        .unwrap();
    ed.commit("Circle");
    // Remove the top cap.
    ed.trim_at(circle, v(0.0, 5.0)).unwrap();
    let Some(Shape::Arc {
        radius,
        start,
        sweep,
        ..
    }) = ed.doc.shape(circle)
    else {
        panic!("expected an arc")
    };
    assert!((radius - 5.0).abs() < 1e-9);
    // Kept: from the upper left cut (-4, 3) round the bottom to the upper right (4, 3).
    let s = 5.0 * DVec2::from_angle(start);
    assert!(close(s, v(-4.0, 3.0)), "{s}");
    assert!((sweep - (TAU - 2.0 * (4.0f64).atan2(3.0))).abs() < 1e-9);
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Radius { .. })), 1);
    // A circle cut once can't be trimmed.
    let (mut ed, _) = with_lines(&[(v(5.0, -10.0), v(5.0, 10.0))]);
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let circle = ed.doc.add_circle(c, 5.0).unwrap();
    ed.commit("Circle");
    assert!(ed.trim_at(circle, v(-5.0, 0.0)).is_err());
}

#[test]
fn extend_reaches_the_next_curve() {
    let (mut ed, ids) = with_lines(&[
        (v(0.0, 0.0), v(5.0, 0.0)),
        (v(10.0, -5.0), v(10.0, 5.0)),
        (v(20.0, -5.0), v(20.0, 5.0)),
    ]);
    ed.extend_at(ids[0], v(4.0, 0.0)).unwrap();
    assert_eq!(ends(&ed, ids[0]), (v(0.0, 0.0), v(10.0, 0.0)));
    assert_eq!(
        count(&ed, |c| matches!(c, Constraint::PointOnCurve { .. })),
        1
    );
    // Nothing beyond the other end.
    assert!(ed.extend_at(ids[0], v(0.5, 0.0)).is_err());
    // An arc extends backwards from its start to a line below.
    let (mut ed, _) = with_lines(&[(v(-10.0, -3.0), v(10.0, -3.0))]);
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(5.0, 0.0));
    let e = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    ed.commit("Arc");
    ed.extend_at(arc, v(4.9, 0.5)).unwrap();
    assert!(close(ed.doc.point(s).unwrap(), v(4.0, -3.0)));
}

#[test]
fn an_arc_whose_ends_meet_is_a_whole_turn_arm() {
    // Its own two end points at one place: drawn as a whole circle, so its arm runs the
    // whole way round, as `arc_shape` reads it (it used to have no arm at all).
    let (mut ed, _) = with_lines(&[]);
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed.doc.add_point(v(5.0, 0.0));
    let e = ed.doc.add_point(v(0.0, 5.0));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    // (A new arc can't start so; a solve or a drag can bring its ends together.)
    ed.doc.set_point(e, v(5.0, 0.0)).unwrap();
    ed.commit("Arc");
    for end in [s, e] {
        let arm = ed.arm(arc, end).expect("an arm");
        assert!((arm.length - 5.0 * TAU).abs() < 1e-9, "{}", arm.length);
    }
}

#[test]
fn extend_arc_stops_at_the_nearest_crossing() {
    // An arc from 20° round to 340°, with a circle over its gap: extending either end
    // stops where the circle is first met, not at its far side (#73).
    let (mut ed, _) = with_lines(&[]);
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let s = ed
        .doc
        .add_point(DVec2::from_angle(20f64.to_radians()) * 10.0);
    let e = ed
        .doc
        .add_point(DVec2::from_angle(340f64.to_radians()) * 10.0);
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    let small = ed.doc.add_point(v(12.0, 0.0));
    ed.doc.add_circle(small, 4.0).unwrap();
    ed.commit("Arcs");
    // The circles cross at x = 9.5, y = ±sqrt(100 - 9.5²).
    let y = (100.0f64 - 9.5 * 9.5).sqrt();
    ed.extend_at(arc, ed.doc.point(s).unwrap()).unwrap();
    assert!(close(ed.doc.point(s).unwrap(), v(9.5, y)));
    ed.extend_at(arc, ed.doc.point(e).unwrap()).unwrap();
    assert!(close(ed.doc.point(e).unwrap(), v(9.5, -y)));
}

#[test]
fn split_keeps_the_pieces_collinear() {
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(30.0, 0.0))]);
    let m = ed.split_at(ids[0], v(12.0, 0.4)).unwrap();
    assert!(close(ed.doc.point(m).unwrap(), v(12.0, 0.0)));
    assert_eq!(lines(&ed).len(), 2);
    assert_eq!(ed.doc.users_of(m).count(), 2);
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Collinear { .. })), 1);
    assert!(ed.split_at(ids[0], v(0.0, 0.0)).is_err(), "at an end");
}

/// Two lines meeting at the origin: along +x (length 20) and +y (length 10).
fn corner() -> (Editor, EntityId) {
    let mut ed = related();
    ed.doc.begin();
    let p = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(20.0, 0.0));
    let b = ed.doc.add_point(v(0.0, 10.0));
    ed.doc.add_line(p, a).unwrap();
    ed.doc.add_line(p, b).unwrap();
    ed.commit("Corner");
    (ed, p)
}

#[test]
fn fillets_and_chamfers_of_construction_lines_are_construction() {
    for chamfer in [false, true] {
        let (mut ed, p) = corner();
        let lines: Vec<EntityId> = ed.doc.users_of(p).collect();
        ed.doc.begin();
        for l in &lines {
            ed.doc.set_style(*l, drift_core::LineKind::Construction);
        }
        ed.commit("Construction");
        let made = if chamfer {
            ed.chamfer(p, 3.0, 3.0).unwrap()
        } else {
            ed.fillet(p, 3.0).unwrap()
        };
        assert_eq!(
            ed.doc.get(made).unwrap().style,
            drift_core::LineKind::Construction
        );
        for l in lines {
            assert_eq!(
                ed.doc.get(l).unwrap().style,
                drift_core::LineKind::Construction
            );
        }
    }
}

#[test]
fn fillet_rounds_a_corner_tangentially() {
    let (mut ed, p) = corner();
    let arc = ed.fillet(p, 3.0).unwrap();
    let Some(Shape::Arc {
        center,
        radius,
        sweep,
        ..
    }) = ed.doc.shape(arc)
    else {
        panic!()
    };
    assert!(close(center, v(3.0, 3.0)) && (radius - 3.0).abs() < 1e-9);
    assert!((sweep - FRAC_PI_2).abs() < 1e-9);
    assert!(!ed.doc.contains(p), "the sharp corner is gone");
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Tangent { .. })), 2);
    assert!(ed.analysis().conflicts.is_empty());
    let ls = lines(&ed);
    assert!(ls.iter().any(|l| close(l.0, v(3.0, 0.0))));
    assert!(ls.iter().any(|l| close(l.0, v(0.0, 3.0))));
    // Too big.
    let (mut ed, p) = corner();
    assert!(ed.fillet(p, 15.0).is_err());
}

#[test]
fn chamfer_cuts_a_corner() {
    let (mut ed, p) = corner();
    let line = ed.chamfer(p, 2.0, 3.0).unwrap();
    let (a, b) = ends(&ed, line);
    assert!(close(a, v(2.0, 0.0)) && close(b, v(0.0, 3.0)));
    assert!(!ed.doc.contains(p));
    // Not a two-line corner.
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(5.0, 0.0))]);
    let Some(EntityKind::Line { a, .. }) = ed.doc.get(ids[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    assert!(ed.chamfer(a, 1.0, 1.0).is_err());
}

/// #238: a fully defined 100 × 50 plate (fixed at its bottom-left corner, horizontal and
/// vertical sides, its width and height dimensioned) with a point held at the middle of
/// its bottom side; or, `square`, 100 × 100 with its height left to an Equal relation
/// between bottom and left sides. Corners anticlockwise from the bottom left; sides
/// bottom, right, top, left.
struct Plate {
    ed: Editor,
    corners: [EntityId; 4],
    sides: [EntityId; 4],
    width: ConstraintId,
    /// The bottom side's midpoint relation, or (square) the Equal relation.
    side: ConstraintId,
    middle: EntityId,
}

fn plate(square: bool) -> Plate {
    let mut ed = related();
    ed.doc.begin();
    let h = if square { 100.0 } else { 50.0 };
    let corners =
        [v(0.0, 0.0), v(100.0, 0.0), v(100.0, h), v(0.0, h)].map(|at| ed.doc.add_point(at));
    let sides = [0, 1, 2, 3].map(|i| ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap());
    let middle = ed.doc.add_point(v(50.0, 0.0));
    let add = |ed: &mut Editor, c| ed.doc.add_constraint(c).unwrap();
    for c in [
        Constraint::Horizontal { line: sides[0] },
        Constraint::Vertical { line: sides[1] },
        Constraint::Horizontal { line: sides[2] },
        Constraint::Vertical { line: sides[3] },
        Constraint::Fix {
            point: corners[0],
            at: DVec2::ZERO,
        },
        Constraint::Midpoint {
            point: middle,
            line: sides[0],
        },
    ] {
        add(&mut ed, c);
    }
    let width = add(
        &mut ed,
        Constraint::Distance {
            a: corners[0],
            b: corners[1],
            value: 100.0,
        },
    );
    let side = if square {
        add(
            &mut ed,
            Constraint::Equal {
                a: sides[0],
                b: sides[3],
            },
        )
    } else {
        add(
            &mut ed,
            Constraint::Distance {
                a: corners[3],
                b: corners[0],
                value: 50.0,
            },
        );
        ed.doc
            .constraints()
            .find(|(_, c)| matches!(c, Constraint::Midpoint { .. }))
            .map(|(id, _)| id)
            .unwrap()
    };
    ed.commit("Plate");
    Plate {
        ed,
        corners,
        sides,
        width,
        side,
        middle,
    }
}

fn dof(ed: &mut Editor) -> usize {
    ed.sync();
    ed.analysis().dof.expect("analysed")
}

/// How far a point is from the line through a line's ends.
fn off_line(ed: &Editor, p: EntityId, line: EntityId) -> f64 {
    let (a, b) = ends(ed, line);
    let q = ed.doc.point(p).unwrap();
    (b - a).normalize().perp_dot(q - a).abs()
}

#[test]
fn a_fillet_or_chamfer_keeps_what_was_measured_to_its_corner_and_sides() {
    for chamfer in [false, true] {
        let Plate {
            mut ed,
            corners,
            sides,
            width,
            side,
            middle,
        } = plate(false);
        assert_eq!(dof(&mut ed), 0);
        let se = corners[1];
        let made = if chamfer {
            ed.chamfer(se, 8.0, 8.0).unwrap()
        } else {
            ed.fillet(se, 8.0).unwrap()
        };
        let what = if chamfer { "chamfer" } else { "fillet" };
        // The width still measures to the corner, which stays where the sides cross.
        assert_eq!(
            ed.doc.constraint(width),
            Some(&Constraint::Distance {
                a: corners[0],
                b: se,
                value: 100.0
            }),
            "{what}"
        );
        assert!(
            ed.doc.users_of(se).next().is_none(),
            "{what}: no curve ends there"
        );
        assert_eq!(
            ed.doc.get(se).unwrap().style,
            drift_core::LineKind::Construction
        );
        assert_eq!(
            count(&ed, |c| *c
                == Constraint::Corner {
                    point: se,
                    a: sides[0],
                    b: sides[1]
                }),
            1,
            "{what}"
        );
        // The midpoint is the bottom side's from corner to corner still.
        assert_eq!(
            ed.doc.constraint(side),
            Some(&Constraint::MidpointOf {
                point: middle,
                a: corners[0],
                b: se
            }),
            "{what}"
        );
        assert!(ed.out.notice.is_none(), "{what}: {:?}", ed.out.notice);
        // Still fully defined but for the cut: a fillet's radius is dimensioned; a
        // chamfer's two lengths are new freedoms.
        assert_eq!(dof(&mut ed), if chamfer { 2 } else { 0 }, "{what}");
        assert!(ed.analysis().conflicts.is_empty(), "{what}");
        // The width drives the plate as before.
        ed.set_dimension(width, 110.0).unwrap();
        assert!(close(ed.doc.point(se).unwrap(), v(110.0, 0.0)), "{what}");
        assert!(
            (ed.doc.point(middle).unwrap().x - 55.0).abs() < 1e-7,
            "{what}"
        );
        for arm in [sides[0], sides[1]] {
            assert!(
                off_line(&ed, se, arm) < 1e-7,
                "{what}: the corner is on its sides"
            );
        }
        if chamfer {
            let c = ed.chamfer_at(made).expect("still a chamfer");
            assert!(c.corner.distance(v(110.0, 0.0)) < 1e-7, "{what}");
        } else {
            let f = ed.fillet_at(made).expect("still a fillet");
            assert!(f.corner.distance(v(110.0, 0.0)) < 1e-7 && (f.radius - 8.0).abs() < 1e-7);
        }
    }
}

#[test]
fn a_fillet_keeps_an_equal_length_from_corner_to_corner() {
    for chamfer in [false, true] {
        let Plate {
            mut ed,
            corners,
            width,
            side,
            ..
        } = plate(true);
        assert_eq!(dof(&mut ed), 0);
        if chamfer {
            ed.chamfer(corners[1], 6.0, 6.0).unwrap();
        } else {
            ed.fillet(corners[1], 6.0).unwrap();
        }
        assert_eq!(
            ed.doc.constraint(side),
            Some(&Constraint::EqualDistance {
                a: corners[0],
                b: corners[1],
                c: corners[3],
                d: corners[0]
            })
        );
        assert_eq!(dof(&mut ed), if chamfer { 2 } else { 0 });
        // Wider, and so taller.
        ed.set_dimension(width, 120.0).unwrap();
        assert!(close(ed.doc.point(corners[3]).unwrap(), v(0.0, 120.0)));
    }
}

/// A 100 × 50 rectangle with only its sides' directions held. Corners anticlockwise from
/// the bottom left; sides bottom, right, top, left.
fn bare_plate() -> (Editor, [EntityId; 4], [EntityId; 4]) {
    let mut ed = related();
    ed.doc.begin();
    let corners =
        [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)].map(|at| ed.doc.add_point(at));
    let sides = [0, 1, 2, 3].map(|i| ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap());
    for (i, &line) in sides.iter().enumerate() {
        let c = if i % 2 == 0 {
            Constraint::Horizontal { line }
        } else {
            Constraint::Vertical { line }
        };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.commit("Plate");
    (ed, corners, sides)
}

fn arc_ends(ed: &Editor, arc: EntityId) -> [EntityId; 2] {
    match ed.doc.get(arc).map(|e| e.kind) {
        Some(EntityKind::Arc { start, end, .. }) => [start, end],
        _ => panic!("an arc"),
    }
}

fn tangents(ed: &Editor, a: EntityId, b: EntityId) -> usize {
    count(
        ed,
        |c| matches!(*c, Constraint::Tangent { a: x, b: y } if (x, y) == (a, b) || (x, y) == (b, a)),
    )
}

/// A fillet as big as the shorter side takes it whole, like Blender's bevel with Clamp
/// Overlap: with nothing measured to it or its corner, the side goes and the arc runs on
/// to the next side's end. Any bigger is refused.
#[test]
fn a_fillet_may_take_a_whole_side_but_no_more() {
    let (mut ed, corners, sides) = bare_plate();
    assert!(ed.fillet(corners[0], 50.0 + 1e-3).is_err());
    let arc = ed.fillet(corners[0], 50.0).unwrap();
    assert!(!ed.doc.contains(sides[3]), "the left side is taken whole");
    assert!(!ed.doc.contains(corners[0]), "and its corner with it");
    let Some(EntityKind::Arc { center, start, end }) = ed.doc.get(arc).map(|e| e.kind) else {
        panic!("an arc");
    };
    // From the top side's end (which stays where it was) round to the bottom side.
    assert_eq!(start, corners[3]);
    assert!(close(ed.doc.point(corners[3]).unwrap(), v(0.0, 50.0)));
    assert!(close(ed.doc.point(end).unwrap(), v(50.0, 0.0)));
    assert!(close(ed.doc.point(center).unwrap(), v(50.0, 50.0)));
    assert!(ed.doc.contains(sides[2]) && ed.doc.contains(sides[0]));
    assert_eq!(tangents(&ed, sides[0], arc), 1);
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    // Undo puts the side back.
    ed.undo();
    assert!(ed.doc.contains(sides[3]) && ed.doc.contains(corners[0]));
}

/// A side taken whole whose corner has things measured to it stays, as construction:
/// with the kept side it holds the corner where it was, so the plate is as defined as
/// before and its dimensions drive it as they did.
#[test]
fn a_side_taken_whole_stays_as_construction_for_what_is_measured_to_its_corner() {
    let Plate {
        mut ed,
        corners,
        sides,
        width,
        side,
        middle,
    } = plate(false);
    let arc = ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    assert_eq!(ends(&ed, sides[3]), (v(0.0, 50.0), v(0.0, 0.0)));
    assert_eq!(arc_ends(&ed, arc)[0], corners[3]);
    assert_eq!(
        count(&ed, |c| *c
            == Constraint::PointOnCurve {
                point: corners[0],
                curve: sides[0]
            }),
        1
    );
    // Everything measured to the corner is still there.
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Fix { .. })), 1);
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Distance { .. })), 2);
    assert_eq!(
        ed.doc.constraint(side),
        Some(&Constraint::MidpointOf {
            point: middle,
            a: corners[0],
            b: corners[1]
        })
    );
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
    ed.set_dimension(width, 120.0).unwrap();
    assert!(close(ed.doc.point(corners[1]).unwrap(), v(120.0, 0.0)));
    assert!((ed.doc.point(middle).unwrap().x - 60.0).abs() < 1e-7);
    assert!(close(ed.doc.point(corners[0]).unwrap(), v(0.0, 0.0)));
    // The arc stays tangent to the side it took, so it follows the height (its radius
    // is driven) rather than swinging out past the side.
    assert!(radius_driven(&ed, arc));
    ed.set_dimension(height(&ed, &corners), 60.0).unwrap();
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
    assert!(arc_within(&ed, arc, v(120.0, 60.0)));
    assert!(close(ed.doc.point(corners[3]).unwrap(), v(0.0, 60.0)));
}

/// A centre line drawn to a side the fillet takes whole keeps the side, as construction,
/// so the centre line isn't lost with it; the notice says why the side stayed.
#[test]
fn a_centre_line_on_a_side_taken_whole_keeps_it() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    let centreline = ed
        .doc
        .add_annotation(drift_core::Annotation::Centreline {
            a: sides[3],
            b: sides[1],
        })
        .unwrap();
    ed.commit("Centre line");
    ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    assert!(ed.doc.annotation(centreline).is_some());
    let said = said(&ed);
    assert!(
        said.contains("kept the side it took as construction, for the centre line on it"),
        "{said:?}"
    );
    assert!(close(ed.doc.point(corners[0]).unwrap(), v(0.0, 0.0)));
}

/// A dimension to a side the fillet takes whole keeps the side (as construction), and
/// still drives what it measures.
#[test]
fn a_dimension_to_a_side_taken_whole_keeps_it() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    let hole = ed.doc.add_point(v(20.0, 25.0));
    let gap = ed
        .doc
        .add_constraint(Constraint::PointLineDistance {
            point: hole,
            line: sides[3],
            value: 20.0,
        })
        .unwrap();
    ed.commit("Hole");
    ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    assert!(ed.doc.constraint(gap).is_some());
    ed.set_dimension(gap, 30.0).unwrap();
    assert!((ed.doc.point(hole).unwrap().x - 30.0).abs() < 1e-7);
}

/// The kept side's length, kept equal to another line's from corner to corner, still
/// measures to a corner held where it was: the fillet leaves no point free to move.
#[test]
fn a_kept_sides_equal_length_still_holds_when_the_other_side_is_taken() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    let (p, q) = (
        ed.doc.add_point(v(0.0, 80.0)),
        ed.doc.add_point(v(100.0, 80.0)),
    );
    let other = ed.doc.add_line(p, q).unwrap();
    let equal = ed
        .doc
        .add_constraint(Constraint::Equal {
            a: sides[0],
            b: other,
        })
        .unwrap();
    ed.commit("Equal");
    let free = dof(&mut ed);
    ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.constraint(equal),
        Some(&Constraint::EqualDistance {
            a: corners[0],
            b: corners[1],
            c: p,
            d: q
        })
    );
    assert!(ed.doc.contains(sides[3]) && ed.doc.contains(corners[0]));
    // No new freedom: the corner is held. One fewer, as the arc stays tangent to the
    // side it took, so its radius is now the plate's height.
    assert_eq!(dof(&mut ed), free - 1);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(ed.analysis().conflicts.is_empty());
}

/// Two fillets on one side grow until they meet: the side between them goes, and the two
/// arcs are held tangent where they meet.
#[test]
fn fillets_at_both_ends_of_a_side_may_meet() {
    let (mut ed, corners, sides) = bare_plate();
    let arcs = ed.fillet_corners(&[corners[0], corners[1]], 50.0).unwrap();
    for side in [sides[0], sides[1], sides[3]] {
        assert!(!ed.doc.contains(side), "{side:?} taken whole");
    }
    let (a, b) = (arc_ends(&ed, arcs[0]), arc_ends(&ed, arcs[1]));
    // They share the point where they meet, at the middle of what was the bottom.
    let shared: Vec<_> = a.iter().filter(|p| b.contains(p)).collect();
    assert_eq!(shared.len(), 1);
    assert!(close(ed.doc.point(*shared[0]).unwrap(), v(50.0, 0.0)));
    assert!(ed.doc.contains(sides[2]));
    assert_eq!(tangents(&ed, arcs[0], arcs[1]), 1);
    assert!(ed.analysis().conflicts.is_empty());
}

/// Fillets meeting where the sides they take go, on a plate whose width is measured on
/// the side they leave: held tangent where they meet, both centres are on one point, so
/// that width sets the second arc's size. Its radius is driven rather than set twice:
/// nothing is over-defined, the width still drives the plate, and the arcs never kink
/// where they meet.
#[test]
fn fillets_meeting_under_a_measured_side_leave_its_length_free() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: corners[2],
            b: corners[3],
            value: 100.0,
        })
        .unwrap();
    ed.commit("Width");
    let arcs = ed.fillet_corners(&[corners[0], corners[1]], 50.0).unwrap();
    for side in [sides[0], sides[1], sides[3]] {
        assert!(!ed.doc.contains(side), "{side:?} taken whole");
    }
    assert!(meet_smoothly(&ed, arcs[0], arcs[1]));
    assert_eq!(tangents(&ed, arcs[0], arcs[1]), 1);
    assert!(radius_driven(&ed, arcs[1]) && !radius_driven(&ed, arcs[0]));
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    assert!(said(&ed).contains("radius driven"), "{:?}", ed.out.info);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(ed.analysis().conflicts.is_empty());
    ed.set_dimension(width, 120.0).unwrap();
    let (left, right) = (
        ed.doc.point(corners[3]).unwrap(),
        ed.doc.point(corners[2]).unwrap(),
    );
    assert!(((right - left).length() - 120.0).abs() < 1e-7);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(meet_smoothly(&ed, arcs[0], arcs[1]));
}

/// Fillets meeting on a plate whose corners are measured: the sides they take stay as
/// construction, and the plate is still fully defined, with nothing over-defined.
#[test]
fn fillets_meeting_on_a_measured_plate_keep_it_defined() {
    let Plate {
        mut ed,
        corners,
        sides,
        width,
        ..
    } = plate(false);
    let arcs = ed.fillet_corners(&[corners[0], corners[1]], 50.0).unwrap();
    for side in [sides[0], sides[1], sides[3]] {
        assert_eq!(
            ed.doc.get(side).map(|e| e.style),
            Some(drift_core::LineKind::Construction)
        );
    }
    let (a, b) = (arc_ends(&ed, arcs[0]), arc_ends(&ed, arcs[1]));
    assert_eq!(a.iter().filter(|p| b.contains(p)).count(), 1);
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
    // The arcs stay tangent where they meet; with the construction sides that sets the
    // second one's size, so its radius is driven rather than set twice.
    assert_eq!(tangents(&ed, arcs[0], arcs[1]), 1);
    assert!(radius_driven(&ed, arcs[1]));
    assert_eq!(ed.analysis().dependent_equations, 0);
    // So the dimensions still drive the plate, and the arcs follow it: smooth where
    // they meet, and inside it.
    ed.set_dimension(width, 120.0).unwrap();
    assert!(close(ed.doc.point(corners[1]).unwrap(), v(120.0, 0.0)));
    ed.set_dimension(height(&ed, &corners), 60.0).unwrap();
    assert!(close(ed.doc.point(corners[2]).unwrap(), v(120.0, 60.0)));
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
    assert!(meet_smoothly(&ed, arcs[0], arcs[1]));
    for arc in arcs {
        assert!(arc_within(&ed, arc, v(120.0, 60.0)), "{arc:?}");
    }
}

/// Fillets all round a measured plate, the upper two taking the sides up to the lower
/// two: a round-ended plate, fully defined. When its width and height change, the ends
/// stay round, smooth where the arcs meet and inside the plate, rather than kinking
/// and bulging past its sides (the upper arcs' radii are driven, so they follow).
#[test]
fn fillets_meeting_round_a_measured_plate_stay_smooth_when_it_changes() {
    let Plate {
        mut ed,
        corners,
        width,
        ..
    } = plate(false);
    let arcs = ed.fillet_corners(&corners, 25.0).unwrap();
    assert_eq!(dof(&mut ed), 0);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(ed.analysis().conflicts.is_empty());
    let ends = [(arcs[1], arcs[2]), (arcs[3], arcs[0])];
    for (a, b) in ends {
        assert!(meet_smoothly(&ed, a, b));
    }
    assert!(radius_driven(&ed, arcs[2]) && radius_driven(&ed, arcs[3]));
    assert!(!radius_driven(&ed, arcs[0]) && !radius_driven(&ed, arcs[1]));
    assert!(said(&ed).contains("radii driven"), "{:?}", ed.out.info);
    ed.set_dimension(width, 120.0).unwrap();
    ed.set_dimension(height(&ed, &corners), 60.0).unwrap();
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
    for (a, b) in ends {
        assert!(meet_smoothly(&ed, a, b), "{a:?} and {b:?} kink");
    }
    for arc in arcs {
        assert!(arc_within(&ed, arc, v(120.0, 60.0)), "{arc:?} bulges out");
    }
}

/// Whether arcs `a` and `b` share an end where one runs smoothly on into the other.
fn meet_smoothly(ed: &Editor, a: EntityId, b: EntityId) -> bool {
    let (ea, eb) = (arc_ends(ed, a), arc_ends(ed, b));
    let Some(&p) = ea.iter().find(|p| eb.contains(p)) else {
        return false;
    };
    let at = ed.doc.point(p).unwrap();
    let centre = |arc| match ed.doc.shape(arc) {
        Some(Shape::Arc { center, .. }) => center,
        other => panic!("not an arc: {other:?}"),
    };
    let (u, w) = ((at - centre(a)).normalize(), (at - centre(b)).normalize());
    u.perp_dot(w).abs() < 1e-7
}

/// Whether arc `arc` lies inside the box from the origin to `max`.
fn arc_within(ed: &Editor, arc: EntityId, max: DVec2) -> bool {
    let Some(Shape::Arc {
        center,
        radius,
        start,
        sweep,
    }) = ed.doc.shape(arc)
    else {
        panic!("not an arc");
    };
    (0..=64).all(|i| {
        let a = start + sweep * f64::from(i) / 64.0;
        let q = center + radius * DVec2::new(a.cos(), a.sin());
        q.x > -1e-7 && q.y > -1e-7 && q.x < max.x + 1e-7 && q.y < max.y + 1e-7
    })
}

/// Whether arc `arc`'s radius dimension is driven (a reference).
fn radius_driven(ed: &Editor, arc: EntityId) -> bool {
    let (id, _) = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(**c, Constraint::Radius { curve, .. } if curve == arc))
        .expect("a radius");
    ed.doc.is_driven(id)
}

/// What the last edit said it did.
fn said(ed: &Editor) -> String {
    ed.out.info.clone().unwrap_or_default()
}

/// The plate's height dimension (corner to corner up its left side).
fn height(ed: &Editor, corners: &[EntityId; 4]) -> ConstraintId {
    ed.doc
        .constraints()
        .find(|(_, c)| {
            matches!(**c, Constraint::Distance { a, b, .. } if (a, b) == (corners[3], corners[0]))
        })
        .map(|(id, _)| id)
        .expect("a height")
}

/// A fillet taking a measured side whole up to an earlier fillet runs smoothly on into
/// it: held tangent there, its radius is driven, so nothing over-defines the plate, its
/// height still drives it, and the arc follows without a kink.
#[test]
fn a_fillet_taking_a_measured_side_up_to_another_fillet_leaves_its_height_free() {
    let Plate {
        mut ed, corners, ..
    } = plate(false);
    let top = ed.fillet(corners[3], 10.0).unwrap();
    let bottom = ed.fillet(corners[0], 40.0).unwrap();
    assert_eq!(tangents(&ed, top, bottom), 1);
    assert!(radius_driven(&ed, bottom) && !radius_driven(&ed, top));
    assert_eq!(dof(&mut ed), 0);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(ed.analysis().conflicts.is_empty());
    ed.set_dimension(height(&ed, &corners), 60.0).unwrap();
    assert!(close(ed.doc.point(corners[2]).unwrap(), v(100.0, 60.0)));
    assert!(meet_smoothly(&ed, top, bottom));
    for arc in [top, bottom] {
        assert!(arc_within(&ed, arc, v(100.0, 60.0)), "{arc:?}");
    }
}

/// A side kept as construction doesn't stop its far corner being rounded: the corner is
/// still the solid top side's and the arc's, and the construction side stays on it.
#[test]
fn the_corner_beyond_a_side_kept_as_construction_can_still_be_rounded() {
    let Plate {
        mut ed,
        corners,
        sides,
        ..
    } = plate(false);
    let arc = ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    let [(c1, _), (c2, _)] = ed.fillet_corner(corners[3]).unwrap();
    assert!([c1, c2].contains(&sides[2]) && [c1, c2].contains(&arc));
    ed.fillet(corners[3], 10.0).unwrap();
    assert!(ed.doc.contains(sides[3]));
    assert!(close(ed.doc.point(corners[3]).unwrap(), v(0.0, 50.0)));
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    assert_eq!(dof(&mut ed), 0);
    assert!(ed.analysis().conflicts.is_empty());
}

/// A construction line drawn to a rectangle's corner doesn't stop the corner being
/// rounded or cut; it stays on the corner, held where the sides would meet.
#[test]
fn a_construction_line_to_a_corner_doesnt_stop_a_fillet_or_chamfer() {
    for chamfer in [false, true] {
        let (mut ed, corners, _) = bare_plate();
        ed.doc.begin();
        let centre = ed.doc.add_point(v(50.0, 25.0));
        let guide = ed.doc.add_line(centre, corners[0]).unwrap();
        ed.doc.set_style(guide, drift_core::LineKind::Construction);
        ed.commit("Guide");
        if chamfer {
            ed.chamfer(corners[0], 5.0, 5.0).unwrap();
        } else {
            ed.fillet(corners[0], 5.0).unwrap();
        }
        assert!(ed.doc.contains(guide) && ed.doc.contains(corners[0]));
        assert_eq!(
            count(
                &ed,
                |c| matches!(*c, Constraint::Corner { point, .. } if point == corners[0])
            ),
            1
        );
    }
}

/// Something else using the corner (a circle centred on it) keeps a side taken whole,
/// as construction, so the corner stays held where it was.
#[test]
fn a_circle_centred_on_the_corner_keeps_a_side_taken_whole() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    ed.doc.add_circle(corners[0], 5.0).unwrap();
    ed.commit("Hole");
    ed.fillet(corners[0], 50.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    assert!(close(ed.doc.point(corners[0]).unwrap(), v(0.0, 0.0)));
}

/// Two fillets meeting on a side kept as construction (a circle on the first corner
/// keeps that corner, and its corner relation refers to the side): nothing measured
/// places where they meet, so they are still held tangent there, and moving the plate
/// never puts a kink where they meet. The construction side holds where they meet on
/// it, so the plate's height is then the two radii's: it changes with them.
#[test]
fn fillets_meeting_on_an_unmeasured_construction_side_stay_tangent() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    ed.doc.add_circle(corners[0], 5.0).unwrap();
    ed.commit("Hole");
    let low = ed.fillet(corners[0], 25.0).unwrap();
    let free = dof(&mut ed);
    let high = ed.fillet(corners[3], 25.0).unwrap();
    assert_eq!(
        ed.doc.get(sides[3]).map(|e| e.style),
        Some(drift_core::LineKind::Construction)
    );
    let (a, b) = (arc_ends(&ed, low), arc_ends(&ed, high));
    let shared: Vec<_> = a.iter().filter(|p| b.contains(p)).copied().collect();
    assert_eq!(shared.len(), 1);
    assert_eq!(tangents(&ed, low, high), 1);
    // The height is the one freedom taken: nothing set twice, nothing in conflict.
    assert_eq!(dof(&mut ed), free - 1);
    assert_eq!(ed.analysis().dependent_equations, 0);
    assert!(ed.analysis().conflicts.is_empty());
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    let smooth = |ed: &Editor| {
        let at = ed.doc.point(shared[0]).unwrap();
        let centre = |arc| match ed.doc.get(arc).map(|e| e.kind) {
            Some(EntityKind::Arc { center, .. }) => ed.doc.point(center).unwrap(),
            _ => panic!("an arc"),
        };
        let (u, w) = (centre(low) - at, centre(high) - at);
        u.length() > 1.0 && u.perp_dot(w).abs() < 1e-6 * u.length() * w.length()
    };
    // Wider: the arcs still meet smoothly.
    let to = ed.doc.point(corners[2]).unwrap() + v(30.0, 0.0);
    assert!(ed.move_point_to(corners[2], to));
    assert!(smooth(&ed), "no kink after widening");
    // Pulled up: the top stays where the radii put it, with no kink.
    let to = ed.doc.point(corners[2]).unwrap() + v(0.0, 30.0);
    ed.move_point_to(corners[2], to);
    assert!(smooth(&ed), "no kink after pulling the top up");
    let height =
        |ed: &Editor| ed.doc.point(corners[2]).unwrap().y - ed.doc.point(corners[0]).unwrap().y;
    assert!((height(&ed) - 50.0).abs() < 1e-7);
    // A bigger top fillet raises the top.
    let radius = ed
        .doc
        .constraints()
        .find(|(_, c)| matches!(**c, Constraint::Radius { curve, .. } if curve == high))
        .map(|(id, _)| id)
        .unwrap();
    ed.set_dimension(radius, 30.0).unwrap();
    assert!(smooth(&ed), "no kink after resizing");
    assert!((height(&ed) - 55.0).abs() < 1e-7);
}

/// A rectangle whose sides are held square and parallel to each other, as the Line
/// tool's guides draw a rotated one: a fillet takes a side whole just as on one held
/// horizontal and vertical, with no construction line left, and what ran through the
/// side (the right side square to the bottom) still holds.
#[test]
fn a_side_held_square_and_parallel_is_taken_like_one_held_level() {
    let (mut axes, axes_corners, _) = bare_plate();
    axes.fillet(axes_corners[0], 50.0).unwrap();
    let level = dof(&mut axes);
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    for (id, c) in ed
        .doc
        .constraints()
        .map(|(id, c)| (id, *c))
        .collect::<Vec<_>>()
    {
        let swap = match c {
            Constraint::Vertical { line } if line == sides[3] => Constraint::Perpendicular {
                a: sides[3],
                b: sides[0],
            },
            Constraint::Vertical { line } if line == sides[1] => Constraint::Parallel {
                a: sides[1],
                b: sides[3],
            },
            Constraint::Horizontal { line } if line == sides[2] => Constraint::Parallel {
                a: sides[2],
                b: sides[0],
            },
            _ => continue,
        };
        ed.doc.set_constraint(id, swap).unwrap();
    }
    ed.commit("Square");
    let free = dof(&mut ed);
    assert_eq!(free, {
        let (mut b, ..) = bare_plate();
        dof(&mut b)
    });
    ed.fillet(corners[0], 50.0).unwrap();
    assert!(!ed.doc.contains(sides[3]), "the left side goes");
    assert!(!ed.doc.contains(corners[0]));
    let square = |c: &Constraint| {
        matches!(*c, Constraint::Perpendicular { a, b }
            if (a, b) == (sides[0], sides[1]) || (a, b) == (sides[1], sides[0]))
    };
    assert_eq!(
        count(&ed, square),
        1,
        "the right side stays square to the bottom"
    );
    assert_eq!(dof(&mut ed), level);
    assert_eq!(ed.analysis().dependent_equations, 0);
}

/// A relation carried through a side taken whole that the others already imply isn't
/// added: nothing is left over-defined.
#[test]
fn a_relation_carried_through_a_taken_side_is_not_added_twice() {
    let (mut ed, corners, sides) = bare_plate();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Perpendicular {
            a: sides[3],
            b: sides[0],
        })
        .unwrap();
    ed.commit("Square");
    ed.fillet(corners[0], 50.0).unwrap();
    assert!(!ed.doc.contains(sides[3]));
    assert_eq!(
        count(&ed, |c| *c == Constraint::Horizontal { line: sides[0] }),
        1
    );
    dof(&mut ed);
    assert!(ed.analysis().redundant.is_empty());
    assert_eq!(ed.analysis().dependent_equations, 0);
}

/// A fillet may take an arc whole too: on a D (a line and a half circle), two fillets of
/// half the line meet on both, leaving a circle of two arcs held tangent.
#[test]
fn fillets_may_take_an_arc_whole() {
    let mut ed = related();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(20.0, 0.0));
    let c = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    let half = ed.doc.add_arc(c, b, a).unwrap();
    ed.commit("D");
    let arcs = ed.fillet_corners(&[a, b], 5.0).unwrap();
    assert!(!ed.doc.contains(line) && !ed.doc.contains(half));
    let (p, q) = (arc_ends(&ed, arcs[0]), arc_ends(&ed, arcs[1]));
    assert!(p.iter().all(|e| q.contains(e)), "{p:?} {q:?}");
    for e in p {
        let at = ed.doc.point(e).unwrap();
        assert!(
            close(at, v(10.0, 0.0)) || close(at, v(10.0, 10.0)),
            "{at:?}"
        );
    }
    assert_eq!(tangents(&ed, arcs[0], arcs[1]), 1);
}

/// Re-sizing a fillet never takes a side whole: its sides stay, so a radius that would
/// run a tangent point onto a side's far end is refused, and nothing changes.
#[test]
fn a_fillet_is_not_resized_onto_a_sides_far_end() {
    let (mut ed, corners, sides) = bare_plate();
    let arc = ed.fillet(corners[0], 10.0).unwrap();
    assert!(ed.refillet(arc, 50.0).is_err());
    ed.doc.begin();
    assert!(!ed.drag_fillet(arc, 50.0));
    ed.doc.rollback();
    let (lo, hi) = ends(&ed, sides[3]);
    assert!((lo.distance(hi) - 40.0).abs() < 1e-7, "{lo:?} {hi:?}");
    ed.refillet(arc, 49.0).unwrap();
    let (lo, hi) = ends(&ed, sides[3]);
    assert!((lo.distance(hi) - 1.0).abs() < 1e-7, "{lo:?} {hi:?}");
}

#[test]
fn several_corners_are_rounded_in_one_step_and_a_second_fillet_on_a_side_keeps_it() {
    let Plate {
        mut ed,
        corners,
        side,
        middle,
        ..
    } = plate(false);
    let steps = ed.history.recorded();
    let arcs = ed.fillet_corners(&[corners[0], corners[1]], 5.0).unwrap();
    assert_eq!(arcs.len(), 2);
    assert_eq!(ed.history.recorded(), steps + 1, "one undo step");
    // Both ends of the bottom side are kept corners; its midpoint is still theirs.
    assert_eq!(
        ed.doc.constraint(side),
        Some(&Constraint::MidpointOf {
            point: middle,
            a: corners[0],
            b: corners[1]
        })
    );
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Corner { .. })), 2);
    assert_eq!(dof(&mut ed), 0);
    // All or nothing: a corner that can't be rounded refuses the lot.
    let before = ed.doc.len();
    let err = ed
        .fillet_corners(&[corners[2], corners[1]], 5.0)
        .unwrap_err()
        .to_string();
    assert!(err.contains(&corners[1].to_string()), "{err}");
    assert_eq!(ed.doc.len(), before, "nothing changed");
    assert!(
        ed.chamfer_corners(&[corners[2], corners[3]], 3.0, 3.0)
            .is_ok()
    );
}

#[test]
fn removing_a_fillet_or_chamfer_puts_the_corner_and_its_relations_back() {
    for chamfer in [false, true] {
        let Plate {
            mut ed, corners, ..
        } = plate(false);
        let constraints = |ed: &Editor| -> Vec<(ConstraintId, Constraint)> {
            ed.doc.constraints().map(|(id, c)| (id, *c)).collect()
        };
        let before = constraints(&ed);
        let cut = if chamfer {
            ed.chamfer(corners[1], 8.0, 8.0).unwrap()
        } else {
            ed.fillet(corners[1], 8.0).unwrap()
        };
        ed.remove_corner_cut(cut).unwrap();
        // The same point ends both sides again; the relations are as they were.
        assert_eq!(ed.doc.users_of(corners[1]).count(), 2);
        assert_eq!(
            ed.doc.get(corners[1]).unwrap().style,
            drift_core::LineKind::Solid
        );
        let after: Vec<(ConstraintId, Constraint)> = constraints(&ed);
        assert_eq!(after, before, "chamfer {chamfer}");
        assert_eq!(dof(&mut ed), 0);
    }
}

#[test]
fn deleting_a_rounded_outline_takes_its_kept_corners() {
    let Plate {
        mut ed,
        corners,
        sides,
        middle,
        ..
    } = plate(false);
    let arcs = ed.fillet_corners(&corners, 5.0).unwrap();
    // (Nothing is measured to the top right corner: it goes with the fillet.)
    assert!(!ed.doc.contains(corners[2]));
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Corner { .. })), 3);
    ed.doc.begin();
    ed.delete_curves(sides.iter().chain(&arcs).copied());
    ed.commit("Delete");
    for p in corners {
        assert!(!ed.doc.contains(p), "{p} went with its sides");
    }
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Corner { .. })), 0);
    assert!(ed.doc.contains(middle), "a point of its own stays");
    // With only one side of a corner gone, the corner keeps what names it.
    let Plate {
        mut ed,
        corners,
        sides,
        width,
        ..
    } = plate(false);
    ed.fillet(corners[1], 5.0).unwrap();
    ed.doc.begin();
    ed.delete_curves([sides[1]]);
    ed.commit("Delete");
    assert!(ed.doc.contains(corners[1]) && ed.doc.constraint(width).is_some());
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Corner { .. })), 0);
}

#[test]
fn a_fillet_undoes_and_redoes_exactly() {
    let Plate {
        mut ed, corners, ..
    } = plate(false);
    type State = (Vec<(ConstraintId, Constraint)>, Vec<(EntityId, DVec2)>);
    let state = |ed: &Editor| -> State {
        (
            ed.doc.constraints().map(|(id, c)| (id, *c)).collect(),
            ed.doc
                .iter()
                .filter_map(|(id, e)| match e.kind {
                    EntityKind::Point(p) => Some((id, p)),
                    _ => None,
                })
                .collect(),
        )
    };
    let before = state(&ed);
    ed.fillet(corners[1], 8.0).unwrap();
    let after = state(&ed);
    // The corner and all that was on it are kept, and come back on redo.
    assert!(
        before
            .0
            .iter()
            .all(|c| after.0.contains(c) || matches!(c.1, Constraint::Midpoint { .. }))
    );
    assert!(
        after
            .0
            .iter()
            .any(|(_, c)| matches!(c, Constraint::Corner { .. }))
    );
    assert!(ed.undo());
    assert_eq!(state(&ed), before);
    assert!(ed.redo());
    assert_eq!(state(&ed), after);
}

#[test]
fn a_kept_corner_saves_and_opens() {
    let Plate {
        mut ed, corners, ..
    } = plate(false);
    ed.fillet(corners[1], 8.0).unwrap();
    let text = drift_io::save(&ed.doc, &drift_io::Metadata::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    let all = |d: &drift_core::Document| -> Vec<Constraint> {
        d.constraints().map(|(_, c)| *c).collect()
    };
    assert_eq!(all(&doc), all(&ed.doc));
    assert_eq!(
        doc.get(corners[1]).map(|e| e.style),
        ed.doc.get(corners[1]).map(|e| e.style)
    );
    assert_eq!(drift_io::save(&doc, &drift_io::Metadata::default()), text);
}

#[test]
fn a_kept_corner_holds_through_a_radius_change_and_a_drag() {
    // The corner fixture with its x arm's length dimensioned, to the corner.
    let (mut ed, p) = corner();
    let [(x_arm, far), (y_arm, top)] = ed.corner(p).unwrap();
    let (x_arm, far, y_arm, top) = if ed.doc.point(far).unwrap().x > 0.0 {
        (x_arm, far, y_arm, top)
    } else {
        (y_arm, top, x_arm, far)
    };
    ed.doc.begin();
    let length = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: p,
            b: far,
            value: 20.0,
        })
        .unwrap();
    ed.commit("Length");
    let arc = ed.fillet(p, 3.0).unwrap();
    ed.refillet(arc, 5.0).unwrap();
    assert!(
        close(ed.doc.point(p).unwrap(), v(0.0, 0.0)),
        "the corner stays put"
    );
    assert!(ed.doc.constraint(length).is_some());
    // The upright arm's top end, dragged sideways: the corner follows where the arms
    // cross, 20 from the far end of the other.
    ed.doc.begin();
    let dragged: Vec<Param> = Param::point(top).into_iter().collect();
    assert!(ed.drag(&[top], v(4.0, 0.0), &dragged));
    ed.commit("Drag");
    for arm in [x_arm, y_arm] {
        assert!(off_line(&ed, p, arm) < 1e-6);
    }
    let d = ed
        .doc
        .point(p)
        .unwrap()
        .distance(ed.doc.point(far).unwrap());
    assert!((d - 20.0).abs() < 1e-6, "{d}");
    assert!(ed.fillet_at(arc).is_some(), "still a fillet");
}

/// The root of #238 in trims too: an end trimmed away keeps what is measured to it, as
/// a free point.
#[test]
fn a_trimmed_away_end_keeps_its_dimension() {
    let (mut ed, ids) = crossed();
    let (a, _) = ends(&ed, ids[0]);
    let a = ed
        .doc
        .iter()
        .find(|(_, e)| e.kind == EntityKind::Point(a))
        .map(|(id, _)| id)
        .unwrap();
    ed.doc.begin();
    let q = ed.doc.add_point(v(0.0, -10.0));
    let dim = ed
        .doc
        .add_constraint(Constraint::Distance {
            a,
            b: q,
            value: 10.0,
        })
        .unwrap();
    ed.commit("Dimension");
    ed.trim_at(ids[0], v(5.0, 0.0)).unwrap();
    assert!(ed.doc.users_of(a).next().is_none(), "trimmed away");
    assert!(ed.doc.contains(a) && ed.doc.constraint(dim).is_some());
    // An end with nothing on it but a fix of its own goes, fix and all.
    let (mut ed, ids) = crossed();
    let (b_at, _) = ends(&ed, ids[1]);
    let b = ed
        .doc
        .iter()
        .find(|(_, e)| e.kind == EntityKind::Point(b_at))
        .map(|(id, _)| id)
        .unwrap();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Fix { point: b, at: b_at })
        .unwrap();
    ed.commit("Fix");
    ed.trim_at(ids[1], v(10.0, -3.0)).unwrap();
    assert!(!ed.doc.contains(b));
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Fix { .. })), 0);
}

/// #260: a picked block copy is mirrored too: a new copy on the far side whose placement
/// is the reflection of the original's. `mirror` flips the block's x before the turn,
/// so the image turns by 2θ + 180° − angle about an axis at θ; a mirrored copy's image
/// comes back unmirrored.
#[test]
fn mirror_places_the_reflection_of_a_block_copy() {
    // An L (asymmetric), made a block; a second copy turned 30° and mirrored.
    let (mut ed, ids) = with_lines(&[
        (v(0.0, 0.0), v(10.0, 0.0)),
        (v(0.0, 0.0), v(0.0, 7.0)),
        (v(100.0, -50.0), v(160.0, 70.0)),
    ]);
    let axis = ids[2];
    ed.selection = [ids[0], ids[1]].into();
    let first = ed.make_block("L").unwrap();
    let block = ed.doc.instance(first).unwrap().block;
    ed.place_instance(block, v(40.0, 20.0), 30.0, true);
    let second = *ed.selected_instances.iter().next().unwrap();
    let (pa, pb) = ends(&ed, axis);
    let u = (pb - pa).normalize();
    let reflect = |p: DVec2| {
        let foot = pa + u * (p - pa).dot(u);
        foot * 2.0 - p
    };
    let theta = u.y.atan2(u.x).to_degrees();
    let before: Vec<_> = ed.doc.instances().map(|(id, i)| (id, *i)).collect();
    let (curves, images, _) = ed
        .mirror_with(
            &[],
            &[first, second],
            axis,
            &crate::picks::Riders::default(),
        )
        .unwrap();
    assert!(curves.is_empty() && images.len() == 2);
    assert_eq!(ed.doc.instances().count(), 4);
    for ((id, original), image) in before.iter().zip(&images) {
        assert_eq!(ed.doc.instance(*id), Some(original), "the original stays");
        let image = *ed.doc.instance(*image).unwrap();
        assert_eq!(image.block, block);
        assert_eq!(image.mirror, !original.mirror);
        assert!(close(image.at, reflect(original.at)));
        assert!(
            (image.angle - (2.0 * theta + 180.0 - original.angle).rem_euclid(360.0)).abs() < 1e-9,
            "{} for {} about {theta}",
            image.angle,
            original.angle
        );
        assert!((image.scale - original.scale).abs() < 1e-12);
        assert_eq!(image.layer, original.layer);
        // Three block points land on the reflections of where the original puts them.
        for p in [v(0.0, 0.0), v(10.0, 0.0), v(0.0, 7.0)] {
            assert!(
                close(image.apply(p), reflect(original.apply(p))),
                "{p:?}: {:?} vs {:?}",
                image.apply(p),
                reflect(original.apply(p))
            );
        }
    }
    // One undo step takes both images away.
    assert_eq!(ed.history.undo_label(), Some("Mirror"));
    ed.undo();
    assert_eq!(ed.doc.instances().count(), 2);
}

#[test]
fn mirror_keeps_copies_symmetric() {
    let (mut ed, ids) = with_lines(&[(v(2.0, 1.0), v(5.0, 4.0)), (v(0.0, -10.0), v(0.0, 10.0))]);
    let copies = ed.mirror(&[ids[0]], ids[1]).unwrap();
    assert_eq!(copies.len(), 1);
    let (a, b) = ends(&ed, copies[0]);
    assert!(close(a, v(-2.0, 1.0)) && close(b, v(-5.0, 4.0)));
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Symmetric { .. })), 2);
    // With the axis fixed, moving the original moves the copy.
    let fixes: Vec<Constraint> = ed
        .doc
        .defining_points([ids[1]])
        .into_iter()
        .map(|point| Constraint::Fix {
            point,
            at: ed.doc.point(point).unwrap(),
        })
        .collect();
    ed.add_constraints("Fix", &fixes).unwrap();
    let Some(EntityKind::Line { a: pid, .. }) = ed.doc.get(ids[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    ed.doc.begin();
    assert!(ed.drag(&[pid], v(1.0, 0.0), &drift_solver::Param::point(pid)));
    ed.commit("Move");
    let (a, _) = ends(&ed, copies[0]);
    assert!(a.distance(v(-3.0, 1.0)) < 1e-5, "{a}");
    // A line touching the axis shares the point on it.
    let (mut ed, ids) = with_lines(&[(v(0.0, 2.0), v(5.0, 4.0)), (v(0.0, -10.0), v(0.0, 10.0))]);
    let copies = ed.mirror(&[ids[0]], ids[1]).unwrap();
    let Some(EntityKind::Line { a: orig_a, .. }) = ed.doc.get(ids[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    let Some(EntityKind::Line { a: copy_a, .. }) = ed.doc.get(copies[0]).map(|e| e.kind) else {
        panic!("not a line")
    };
    assert_eq!(orig_a, copy_a);
}

/// A connected polyline through the points.
fn polyline(points: &[DVec2], closed: bool) -> (Editor, Vec<EntityId>) {
    let mut ed = related();
    ed.doc.begin();
    let ps: Vec<EntityId> = points.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = ps.len();
    let segs = if closed { n } else { n - 1 };
    let ids = (0..segs)
        .map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % n]).unwrap())
        .collect();
    ed.commit("Polyline");
    (ed, ids)
}

#[test]
fn arrays_copy_geometry_and_relations() {
    let (mut ed, ids) = polyline(
        &[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 5.0), v(0.0, 5.0)],
        true,
    );
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: ids[0] }])
        .unwrap();
    let ends0: Vec<EntityId> = ed.doc.defining_points([ids[0]]).into_iter().collect();
    ed.add_constraints(
        "Length",
        &[Constraint::Distance {
            a: ends0[0],
            b: ends0[1],
            value: 10.0,
        }],
    )
    .unwrap();
    let created = ed.linear_array(&ids, 3, v(15.0, 0.0)).unwrap();
    assert_eq!(created.len(), 8);
    assert_eq!(lines(&ed).len(), 12);
    assert_eq!(
        count(&ed, |c| matches!(c, Constraint::Horizontal { .. })),
        3
    );
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Distance { .. })), 3);
    assert!(lines(&ed).iter().any(|l| close(l.0, v(30.0, 0.0))));
    assert!(ed.analysis().conflicts.is_empty());
    // Circular: four instances of a line round the origin; horizontal relations are dropped.
    let (mut ed, ids) = with_lines(&[(v(5.0, 0.0), v(8.0, 0.0))]);
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: ids[0] }])
        .unwrap();
    ed.circular_array(&ids, 4, v(0.0, 0.0), 360.0).unwrap();
    let ls = lines(&ed);
    assert_eq!(ls.len(), 4);
    assert!(
        ls.iter()
            .any(|l| close(l.0, v(0.0, 5.0)) && close(l.1, v(0.0, 8.0)))
    );
    assert!(ls.iter().any(|l| close(l.0, v(-5.0, 0.0))));
    assert_eq!(
        count(&ed, |c| matches!(c, Constraint::Horizontal { .. })),
        1
    );
}

/// #455: the preview draws exactly the curves the array then makes, and changes nothing
/// (no entity, no undo step) until the array is made.
#[test]
fn the_array_preview_matches_the_array_and_changes_nothing() {
    let arc = |ed: &mut Editor| {
        ed.doc.begin();
        let c = ed.doc.add_point(v(20.0, 5.0));
        let s = ed.doc.add_point(v(23.0, 5.0));
        let e = ed.doc.add_point(v(20.0, 8.0));
        let id = ed.doc.add_arc(c, s, e).unwrap();
        ed.commit("Arc");
        id
    };
    let requests = [
        ArrayRequest::Linear {
            count: 4,
            step: v(12.0, -3.0),
        },
        ArrayRequest::Circular {
            count: 5,
            center: v(-4.0, 2.0),
            degrees: 360.0,
        },
        ArrayRequest::Circular {
            count: 3,
            center: v(1.0, 1.0),
            degrees: 75.0,
        },
    ];
    for request in requests {
        let (mut ed, mut ids) = with_lines(&[(v(0.0, 0.0), v(10.0, 4.0))]);
        ids.push(arc(&mut ed));
        let before = ed.doc.iter().count();
        let undo = ed.history.undo_depth();
        let preview = ed.array_preview(&ids, &[], &Default::default(), &request);
        assert_eq!(preview.len(), ids.len() * request.copies(), "{request:?}");
        assert!(
            preview
                .iter()
                .all(|i| i.emphasis == drift_core::Emphasis::Preview)
        );
        assert_eq!(ed.doc.iter().count(), before, "{request:?}");
        assert_eq!(ed.history.undo_depth(), undo);
        let (created, _, _) = ed
            .array_by(&ids, &[], &Default::default(), &request)
            .unwrap();
        let made: Vec<Shape> = created.iter().filter_map(|id| ed.doc.shape(*id)).collect();
        assert_eq!(made.len(), preview.len(), "{request:?}");
        for item in &preview {
            let b = item.shape.bounds();
            assert!(
                made.iter().any(|m| {
                    let mb = m.bounds();
                    close(mb.min, b.min) && close(mb.max, b.max)
                }),
                "{request:?}: a preview curve {:?} the array didn't make",
                item.shape
            );
        }
    }
    // A request that can't be made draws nothing.
    let (ed, ids) = with_lines(&[(v(0.0, 0.0), v(10.0, 0.0))]);
    let zero = ArrayRequest::Linear {
        count: 3,
        step: DVec2::ZERO,
    };
    assert!(
        ed.array_preview(&ids, &[], &Default::default(), &zero)
            .is_empty()
    );
}

/// A block with one copy (an L, asymmetric), and that copy, on a layer of its own.
fn block_copy() -> (Editor, drift_core::InstanceId, drift_core::LayerId) {
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(10.0, 0.0)), (v(0.0, 0.0), v(0.0, 7.0))]);
    ed.selection = ids.into_iter().collect();
    let copy = ed.make_block("L").unwrap();
    let layer = ed.add_layer("Copies");
    ed.selection.clear();
    ed.selected_instances = [copy].into();
    ed.move_selection_to_layer(layer);
    ed.doc.begin();
    let mut placed = *ed.doc.instance(copy).unwrap();
    placed.at = v(20.0, 5.0);
    placed.angle = 10.0;
    ed.doc.set_instance(copy, placed).unwrap();
    ed.commit("Place");
    (ed, copy, layer)
}

/// #311: a picked block copy is patterned like a curve. Linear: a new copy of the same
/// block at each step, its insertion point moved by the step, turned and scaled as the
/// original and on its layer; one undo takes them all back.
#[test]
fn linear_array_places_copies_of_a_block_copy() {
    let (mut ed, copy, layer) = block_copy();
    let original = *ed.doc.instance(copy).unwrap();
    let (curves, copies, _) = ed
        .linear_array_with(&[], &[copy], &Default::default(), 3, v(50.0, 0.0))
        .unwrap();
    assert!(curves.is_empty());
    assert_eq!(copies.len(), 2);
    assert_eq!(ed.doc.instances().count(), 3);
    assert_eq!(ed.doc.instance(copy), Some(&original), "the original stays");
    for (k, id) in copies.iter().enumerate() {
        let i = *ed.doc.instance(*id).unwrap();
        assert_eq!(i.block, original.block, "still a copy of the block");
        assert!(
            close(i.at, original.at + v(50.0 * (k + 1) as f64, 0.0)),
            "{}",
            i.at
        );
        assert_eq!((i.angle, i.scale, i.mirror), (10.0, 1.0, false));
        assert_eq!(i.layer, layer);
    }
    assert_eq!(ed.copy_counts().get(&original.block), Some(&3));
    assert!(ed.undo());
    assert_eq!(ed.doc.instances().count(), 1, "one undo step");
    // With curves picked too, both are patterned in the same step.
    let (mut ed, copy, _) = block_copy();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 30.0));
    let b = ed.doc.add_point(v(5.0, 30.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let (curves, copies, _) = ed
        .linear_array_with(&[line], &[copy], &Default::default(), 3, v(0.0, 40.0))
        .unwrap();
    assert_eq!((curves.len(), copies.len()), (2, 2));
    assert_eq!((lines(&ed).len(), ed.doc.instances().count()), (3, 3));
    assert!(ed.undo());
    // (The L's lines are in the block now: the drawing's one line is the loose one.)
    assert_eq!((lines(&ed).len(), ed.doc.instances().count()), (1, 1));
}

/// A line and a text above it, both picked (the text a rider).
fn line_and_text() -> (Editor, EntityId, drift_core::TextId) {
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(10.0, 0.0))]);
    let text = ed.add_text(drift_core::SketchText::new("Label", v(2.0, 5.0), 2.0));
    ed.selection = ids.iter().copied().collect();
    ed.selected_texts = [text].into();
    (ed, ids[0], text)
}

/// The drawing's texts, by where they sit.
fn texts_at(ed: &Editor) -> Vec<(DVec2, f64)> {
    let mut out: Vec<(DVec2, f64)> = ed.doc.texts().map(|(_, t)| (t.at, t.angle)).collect();
    out.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.y.total_cmp(&b.0.y)));
    out
}

/// #327: a text picked with the curves is patterned with them: a copy at each step,
/// moved as far, in the same undo step.
#[test]
fn linear_array_copies_picked_texts() {
    let (mut ed, line, _) = line_and_text();
    let riders = ed.riders();
    let (curves, _, (texts, notes)) = ed
        .linear_array_with(&[line], &[], &riders, 3, v(50.0, 0.0))
        .unwrap();
    assert_eq!((curves.len(), texts.len(), notes.len()), (2, 2, 0));
    let at: Vec<DVec2> = texts_at(&ed).into_iter().map(|t| t.0).collect();
    assert_eq!(at.len(), 3);
    for (k, p) in at.iter().enumerate() {
        assert!(close(*p, v(2.0 + 50.0 * k as f64, 5.0)), "{k}: {p}");
    }
    assert!(ed.undo());
    assert_eq!(ed.doc.texts().count(), 1, "one undo leaves the one text");
    assert_eq!(lines(&ed).len(), 1);
}

/// #327, circular: each copy of the text is turned with its step.
#[test]
fn circular_array_turns_picked_texts() {
    let (mut ed, line, _) = line_and_text();
    let riders = ed.riders();
    let (_, _, (texts, _)) = ed
        .circular_array_with(&[line], &[], &riders, 4, v(0.0, 0.0), 360.0)
        .unwrap();
    assert_eq!(texts.len(), 3);
    for (k, id) in texts.iter().enumerate() {
        let turn = 90.0 * (k + 1) as f64;
        let t = ed.doc.text(*id).unwrap();
        let want = drift_core::blocks::exact_rotor(turn).rotate(v(2.0, 5.0));
        assert!(close(t.at, want), "{k}: {} vs {want}", t.at);
        assert!(
            (t.angle - turn.rem_euclid(360.0)).abs() < 1e-9,
            "{k}: {}",
            t.angle
        );
    }
    // A text picked alone is patterned too.
    let (mut ed, _, _) = line_and_text();
    ed.selection.clear();
    let riders = ed.riders();
    ed.linear_array_with(&[], &[], &riders, 2, v(0.0, 20.0))
        .unwrap();
    assert_eq!(ed.doc.texts().count(), 2);
}

/// #327: notes picked with the line are patterned too: one whose leader points at the
/// line points at each step's copy of it; one pointing at a free spot points 50 further at
/// each step. One undo leaves the two notes.
#[test]
fn linear_array_copies_picked_notes() {
    use drift_core::{Anchor, Annotation, Leader};
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(10.0, 0.0))]);
    let line = ids[0];
    let note = |to: Anchor, at: DVec2| Annotation::Note {
        text: "Note".into(),
        at,
        leaders: vec![Leader::to(to)],
        style: Default::default(),
    };
    ed.doc.begin();
    let on = ed
        .doc
        .add_annotation(note(
            Anchor::Curve {
                curve: line,
                t: 0.5,
            },
            v(5.0, 10.0),
        ))
        .unwrap();
    let free = ed
        .doc
        .add_annotation(note(Anchor::Free(v(30.0, 0.0)), v(30.0, 10.0)))
        .unwrap();
    ed.commit("Notes");
    ed.selection = [line].into();
    ed.selected_annotation = Some(on);
    ed.annotation_picks = vec![drift_core::AnnotationRef::Annotation(free)];
    let riders = ed.riders();
    assert_eq!(riders.notes.len(), 2);
    let (curves, _, (_, notes)) = ed
        .linear_array_with(&[line], &[], &riders, 3, v(50.0, 0.0))
        .unwrap();
    assert_eq!(notes.len(), 4, "two notes at each of two steps");
    let lines: Vec<EntityId> = curves
        .iter()
        .copied()
        .filter(|c| matches!(ed.doc.get(*c).unwrap().kind, EntityKind::Line { .. }))
        .collect();
    assert_eq!(lines.len(), 2);
    let mut tips = Vec::new();
    for id in &notes {
        let Some(Annotation::Note { leaders, .. }) = ed.doc.annotation(*id) else {
            panic!("a note");
        };
        let tip = ed.doc.anchor_pos(&leaders[0].to).unwrap();
        match leaders[0].to {
            Anchor::Curve { curve, .. } => {
                let k = lines
                    .iter()
                    .position(|l| *l == curve)
                    .expect("a copy of the line");
                assert!(close(tip, v(5.0 + 50.0 * (k + 1) as f64, 0.0)), "{tip}");
            }
            Anchor::Free(p) => tips.push(p.x),
            Anchor::Point(_) => panic!("unexpected point anchor"),
        }
    }
    tips.sort_by(f64::total_cmp);
    assert_eq!(tips.len(), 2);
    assert!(close(v(tips[0], 0.0), v(80.0, 0.0)) && close(v(tips[1], 0.0), v(130.0, 0.0)));
    assert!(ed.undo());
    assert_eq!(
        ed.doc.annotations().count(),
        2,
        "one undo leaves the two notes"
    );
}

/// #311, circular: four copies round a centre, each one turned 90° more than the last,
/// its insertion point turned about the centre as far.
#[test]
fn circular_array_turns_copies_of_a_block_copy() {
    let (mut ed, copy, _) = block_copy();
    let original = *ed.doc.instance(copy).unwrap();
    let centre = v(0.0, 0.0);
    let (_, copies, _) = ed
        .circular_array_with(&[], &[copy], &Default::default(), 4, centre, 360.0)
        .unwrap();
    assert_eq!(copies.len(), 3);
    for (k, id) in copies.iter().enumerate() {
        let turn = 90.0 * (k + 1) as f64;
        let i = *ed.doc.instance(*id).unwrap();
        assert_eq!(i.block, original.block);
        let want = drift_core::blocks::exact_rotor(turn).rotate(original.at - centre) + centre;
        assert!(close(i.at, want), "{k}: {} vs {want}", i.at);
        assert!(
            ((i.angle - (10.0 + turn).rem_euclid(360.0)).abs()) < 1e-9,
            "{k}: {}",
            i.angle
        );
    }
    assert!(ed.undo());
    assert_eq!(ed.doc.instances().count(), 1);
}
#[test]
fn trim_cuts_lines_and_ellipses_where_they_cross() {
    let mut ed = related();
    ed.doc.begin();
    let [c, m, n] = [v(0.0, 0.0), v(20.0, 0.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let ellipse = ed.doc.add_ellipse(c, m, n).unwrap();
    let [a, b, p, q] =
        [v(-30.0, 0.0), v(30.0, 0.0), v(0.0, -20.0), v(0.0, 20.0)].map(|p| ed.doc.add_point(p));
    let across = ed.doc.add_line(a, b).unwrap();
    let upright = ed.doc.add_line(p, q).unwrap();
    ed.commit("Setup");
    // The stretch of the line between the upright and the ellipse goes: one piece ends at
    // the crossing, the other on the ellipse.
    ed.trim_at(across, v(8.0, 0.0)).unwrap();
    let mut xs: Vec<f64> = lines(&ed)
        .into_iter()
        .filter(|(a, b)| a.y.abs() < 1e-6 && b.y.abs() < 1e-6)
        .flat_map(|(a, b)| [a.x, b.x])
        .collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs.len(), 4);
    for (x, want) in xs.iter().zip([-30.0, 0.0, 20.0, 30.0]) {
        assert!((x - want).abs() < 1e-6, "{xs:?}");
    }
    // The upright's top, outside the ellipse, goes: it now ends on the ellipse.
    ed.trim_at(upright, v(0.0, 16.0)).unwrap();
    let (lo, hi) = ends(&ed, upright);
    assert!(
        close(lo, v(0.0, -20.0)) && hi.distance(v(0.0, 10.0)) < 1e-6,
        "{hi:?}"
    );
    // The ellipse's first quarter, between the line's end and the upright's, goes: an
    // elliptical arc the long way round.
    ed.trim_at(ellipse, v(14.142, 7.071)).unwrap();
    assert!(matches!(
        ed.doc.get(ellipse).unwrap().kind,
        EntityKind::EllipseArc { .. }
    ));
    let Some(Shape::Ellipse { start, sweep, .. }) = ed.doc.shape(ellipse) else {
        panic!("an elliptical arc")
    };
    assert!((start - TAU / 4.0).abs() < 1e-6 && (sweep - 0.75 * TAU).abs() < 1e-6);
    // And a piece out of the arc's middle (the third quarter): two arcs of one ellipse.
    ed.trim_at(ellipse, v(-14.142, -7.071)).unwrap();
    let arcs: Vec<f64> = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::EllipseArc { .. }))
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Ellipse { sweep, .. }) => Some(sweep),
            _ => None,
        })
        .collect();
    assert_eq!(arcs.len(), 2);
    assert!(
        arcs.iter().all(|s| (s - TAU / 4.0).abs() < 1e-6),
        "{arcs:?}"
    );
    // Each trim is one undo step.
    for _ in 0..4 {
        ed.undo();
    }
    assert!(matches!(
        ed.doc.get(ellipse).unwrap().kind,
        EntityKind::Ellipse { .. }
    ));
    assert_eq!(lines(&ed).len(), 2);
}

#[test]
fn trim_cuts_lines_and_pen_curves_where_they_cross() {
    let mut ed = related();
    ed.doc.begin();
    let [a, c1, c2, b] =
        [v(0.0, 0.0), v(0.0, 20.0), v(40.0, 20.0), v(40.0, 0.0)].map(|p| ed.doc.add_point(p));
    let arch = ed.doc.add_bezier(a, c1, c2, b).unwrap();
    let [p, q] = [v(-10.0, 10.0), v(50.0, 10.0)].map(|p| ed.doc.add_point(p));
    let across = ed.doc.add_line(p, q).unwrap();
    ed.commit("Setup");
    let original = [v(0.0, 0.0), v(0.0, 20.0), v(40.0, 20.0), v(40.0, 0.0)];
    let on_arch = |p: DVec2| drift_geom::nearest_on_bezier(&original, p).0.distance(p) < 1e-6;
    // The line's left end, outside the arch, goes: it starts on the curve.
    ed.trim_at(across, v(-5.0, 10.0)).unwrap();
    let (start, end) = ends(&ed, across);
    assert!(on_arch(start) && close(end, v(50.0, 10.0)), "{start:?}");
    // The arch's top, between the two crossings, goes: two curves, each a part of the
    // original, ending where the line crosses.
    ed.trim_at(arch, v(20.0, 15.0)).unwrap();
    let pieces: Vec<[DVec2; 4]> = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match (e.kind, ed.doc.shape(id)) {
            (EntityKind::Bezier { .. }, Some(Shape::Bezier { p })) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        for k in 0..=8 {
            let at = drift_core::shape::bezier_point(piece, f64::from(k) / 8.0);
            assert!(on_arch(at), "{at:?}");
        }
        // One end at the line (y = 10), the other an original end.
        let ys = [piece[0].y, piece[3].y];
        assert!(ys.iter().any(|y| (y - 10.0).abs() < 1e-6) && ys.iter().any(|y| y.abs() < 1e-9));
    }
    // What's left of the first piece beyond... nothing cuts it now but the line at its
    // end, so trimming it removes it whole.
    ed.trim_at(arch, pieces[0][0]).unwrap();
    assert!(ed.doc.get(arch).is_none());
    ed.undo();
    ed.undo();
    ed.undo();
    assert_eq!(ed.doc.shape(arch), Some(Shape::Bezier { p: original }));
}

/// The pen curves in the sketch, as control points.
fn beziers(ed: &Editor) -> Vec<[DVec2; 4]> {
    ed.doc
        .iter()
        .filter_map(|(id, e)| match (e.kind, ed.doc.shape(id)) {
            (EntityKind::Bezier { .. }, Some(Shape::Bezier { p })) => Some(p),
            _ => None,
        })
        .collect()
}

const ARCH: [DVec2; 4] = [
    DVec2::new(0.0, 0.0),
    DVec2::new(0.0, 20.0),
    DVec2::new(40.0, 20.0),
    DVec2::new(40.0, 0.0),
];

fn with_arch() -> (Editor, EntityId) {
    let mut ed = related();
    ed.doc.begin();
    let [a, c1, c2, b] = ARCH.map(|p| ed.doc.add_point(p));
    let arch = ed.doc.add_bezier(a, c1, c2, b).unwrap();
    ed.commit("Arch");
    (ed, arch)
}

#[test]
fn split_cuts_a_pen_curve_into_two_on_the_same_path() {
    let (mut ed, arch) = with_arch();
    let at = drift_core::shape::bezier_point(&ARCH, 0.3);
    let m = ed.split_at(arch, at).unwrap();
    assert!(ed.doc.point(m).unwrap().distance(at) < 1e-9);
    let pieces = beziers(&ed);
    assert_eq!(pieces.len(), 2);
    // Both lie on the original, one from each end to the cut.
    for piece in &pieces {
        for k in 0..=8 {
            let p = drift_core::shape::bezier_point(piece, f64::from(k) / 8.0);
            assert!(drift_geom::nearest_on_bezier(&ARCH, p).0.distance(p) < 1e-9);
        }
    }
    assert!(
        pieces
            .iter()
            .any(|p| close(p[0], ARCH[0]) && p[3].distance(at) < 1e-9)
    );
    assert!(
        pieces
            .iter()
            .any(|p| p[0].distance(at) < 1e-9 && close(p[3], ARCH[3]))
    );
    // Smooth through the cut, and it stays so when the cut point is dragged.
    assert_eq!(count(&ed, |c| matches!(c, Constraint::Smooth { .. })), 1);
    assert!(ed.move_point_to(m, at + v(1.0, 3.0)));
    let pieces = beziers(&ed);
    let (into, out_of) = pieces.iter().fold((DVec2::ZERO, DVec2::ZERO), |(i, o), p| {
        if p[3].distance(at + v(1.0, 3.0)) < 1e-6 {
            (p[3] - p[2], o)
        } else {
            (i, p[1] - p[0])
        }
    });
    assert!(into.normalize().perp_dot(out_of.normalize()).abs() < 1e-6);
    // An end isn't a place to split; one undo step each.
    assert!(ed.split_at(arch, ARCH[0]).is_err());
    ed.undo();
    ed.undo();
    assert_eq!(beziers(&ed), [ARCH]);
}

/// An ellipse with semi-axes 20 and 10 about the origin.
fn with_ellipse() -> (Editor, EntityId) {
    let mut ed = related();
    ed.doc.begin();
    let [c, m, n] = [v(0.0, 0.0), v(20.0, 0.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let ellipse = ed.doc.add_ellipse(c, m, n).unwrap();
    ed.commit("Ellipse");
    (ed, ellipse)
}

#[test]
fn split_cuts_ellipses_and_circles() {
    // A whole ellipse: two halves, at the point and opposite it, on the same axes.
    let (mut ed, ellipse) = with_ellipse();
    let m = ed.split_at(ellipse, v(0.0, 10.0)).unwrap();
    assert!(ed.doc.point(m).unwrap().distance(v(0.0, 10.0)) < 1e-9);
    let arcs: Vec<(EntityId, f64, f64)> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Ellipse { start, sweep, .. }) => Some((id, start, sweep)),
            _ => None,
        })
        .collect();
    assert_eq!(arcs.len(), 2);
    assert!(
        arcs.iter()
            .all(|(_, _, sweep)| (sweep - TAU / 2.0).abs() < 1e-9)
    );
    // A half splits again where it's clicked.
    let (half, start, _) = arcs[0];
    let Some(shape) = ed.doc.shape(half) else {
        panic!()
    };
    let at = shape.point_at(TAU / 8.0);
    ed.split_at(half, at).unwrap();
    let sweeps: Vec<f64> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Ellipse { sweep, .. }) => Some(sweep),
            _ => None,
        })
        .collect();
    assert_eq!(sweeps.len(), 3);
    assert!(
        (sweeps.iter().sum::<f64>() - TAU).abs() < 1e-9,
        "{sweeps:?} from {start}"
    );
    // A circle splits into two half arcs.
    let mut ed = related();
    ed.doc.begin();
    let c = ed.doc.add_point(v(5.0, 5.0));
    let circle = ed.doc.add_circle(c, 8.0).unwrap();
    ed.commit("Circle");
    ed.split_at(circle, v(13.0, 5.0)).unwrap();
    let arcs: Vec<f64> = ed
        .doc
        .iter()
        .filter_map(|(id, _)| match ed.doc.shape(id) {
            Some(Shape::Arc { radius, sweep, .. }) => {
                assert!((radius - 8.0).abs() < 1e-9);
                Some(sweep)
            }
            _ => None,
        })
        .collect();
    assert_eq!(arcs.len(), 2);
    assert!(arcs.iter().all(|s| (s - TAU / 2.0).abs() < 1e-9));
}

#[test]
fn nothing_is_related_when_automatic_relations_are_off() {
    // A square crossed by a line, and a corner to fillet: with relations off, trimming,
    // splitting, filleting, offsetting and mirroring leave plain geometry.
    let (mut ed, ids) = with_lines(&[
        (v(0.0, 0.0), v(20.0, 0.0)),
        (v(10.0, -10.0), v(10.0, 10.0)),
        (v(30.0, 0.0), v(30.0, 10.0)),
    ]);
    ed.prefs.auto_relations = false;
    ed.trim_at(ids[0], v(15.0, 0.0)).unwrap();
    ed.split_at(ids[1], v(10.0, 5.0)).unwrap();
    ed.offset(ids[2], 2.0, v(40.0, 5.0)).unwrap();
    ed.selection = [ids[2]].into();
    ed.mirror(&[ids[2]], ids[1]).unwrap();
    assert_eq!(ed.doc.constraint_count(), 0, "no relations at all");
    // The cut end is where the lines crossed, and free to move.
    let (a, b) = ends(&ed, ids[0]);
    assert!(close(a, v(0.0, 0.0)) && close(b, v(10.0, 0.0)));
    // Trimming the crossing line back to that corner joins the two (one shared point),
    // so a closed outline made by trimming stays closed.
    let (mut ed, ids) = with_lines(&[(v(0.0, 0.0), v(20.0, 0.0)), (v(10.0, -10.0), v(10.0, 10.0))]);
    ed.prefs.auto_relations = false;
    ed.trim_at(ids[0], v(15.0, 0.0)).unwrap();
    ed.trim_at(ids[1], v(10.0, -5.0)).unwrap();
    let corner = |id| match ed.doc.get(id).unwrap().kind {
        EntityKind::Line { a, b } => [a, b],
        _ => panic!("not a line"),
    };
    let shared = corner(ids[0])
        .iter()
        .filter(|p| corner(ids[1]).contains(p))
        .count();
    assert_eq!(shared, 1, "the trimmed ends share a point");
    assert_eq!(ed.doc.constraint_count(), 0);
}

/// A 60 × 40 rectangle and a circle of radius 12 centred on its right side.
fn slab_and_bay() -> (Editor, Vec<EntityId>, EntityId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 40.0), v(0.0, 40.0)].map(|p| ed.doc.add_point(p));
    let sides = (0..4)
        .map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap())
        .collect();
    let centre = ed.doc.add_point(v(60.0, 20.0));
    let bay = ed.doc.add_circle(centre, 12.0).unwrap();
    ed.commit("Setup");
    (ed, sides, bay)
}

/// The areas of the closed regions, largest first.
fn areas(ed: &mut Editor) -> Vec<f64> {
    let mut a: Vec<f64> = ed.regions().iter().map(|r| r.area).collect();
    a.sort_by(|x, y| y.total_cmp(x));
    a
}

#[test]
fn trimming_by_a_shape_makes_a_union_a_notch_or_the_overlap() {
    let half_disc = std::f64::consts::PI * 144.0 / 2.0;
    let cases = [
        (true, true, 2400.0 + half_disc),
        (true, false, 2400.0 - half_disc),
        (false, false, half_disc),
    ];
    for (slab_inside, bay_inside, area) in cases {
        let (mut ed, slab, bay) = slab_and_bay();
        let depth = ed.history.undo_depth();
        let (slab_area, bay_area) = (
            ed.closed_area(&slab).unwrap(),
            ed.closed_area(&[bay]).unwrap(),
        );
        let first = ed.trim_by(&slab, &[bay], &bay_area, slab_inside).unwrap();
        assert_eq!(ed.history.undo_depth(), depth + 1, "one step");
        assert!(first.trimmed >= 1 && first.skipped.is_empty(), "{first:?}");
        // The slab as it is now: what is left of its sides and the pieces cut off them.
        let mut now: Vec<EntityId> = slab
            .iter()
            .copied()
            .filter(|c| ed.doc.contains(*c))
            .collect();
        now.extend(&first.made);
        // (Inside the slab as it was: its outline is open now.)
        let second = ed.trim_by(&[bay], &now, &slab_area, bay_inside).unwrap();
        assert!(second.trimmed >= 1, "{second:?}");
        let found = areas(&mut ed);
        assert_eq!(found.len(), 1, "{slab_inside} {bay_inside}: {found:?}");
        assert!((found[0] - area).abs() < 1e-6, "{found:?} vs {area}");
        assert!(ed.undo() && ed.undo());
        assert_eq!(
            areas(&mut ed).len(),
            3,
            "back to the rectangle and the circle"
        );
    }
}

#[test]
fn trimming_by_needs_a_closed_shape_and_something_on_the_side_to_go() {
    let (mut ed, slab, _) = slab_and_bay();
    assert!(
        ed.closed_area(&slab[..2]).is_none(),
        "two sides aren't closed"
    );
    let slab_area = ed.closed_area(&slab).unwrap();
    assert!(
        ed.trim_by(&slab, &slab, &slab_area, true).is_err(),
        "its own curves"
    );
    // Nothing of the slab lies outside a circle round all of it.
    ed.doc.begin();
    let c = ed.doc.add_point(v(30.0, 20.0));
    let round = ed.doc.add_circle(c, 100.0).unwrap();
    ed.commit("Round");
    let depth = ed.history.undo_depth();
    let round_area = ed.closed_area(&[round]).unwrap();
    let none = ed.trim_by(&slab, &[round], &round_area, false).unwrap();
    assert_eq!(none.trimmed, 0);
    assert_eq!(ed.history.undo_depth(), depth, "no step");
    // A circle wholly inside the shape goes whole.
    ed.doc.begin();
    let c = ed.doc.add_point(v(20.0, 20.0));
    let hole = ed.doc.add_circle(c, 5.0).unwrap();
    ed.commit("Hole");
    let gone = ed.trim_by(&[hole], &slab, &slab_area, true).unwrap();
    assert_eq!(gone.trimmed, 1);
    assert!(!ed.doc.contains(hole));
}
