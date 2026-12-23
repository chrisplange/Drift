//! Relations to constants ([`Document::constants`]): a guide line and its two points take
//! relations, and no solve moves them by a bit.

use std::collections::HashSet;

use drift_core::{Constraint, ConstraintId, DVec2, Document, EntityId, Layer};
use proptest::prelude::*;

use crate::{Param, SolveOptions, SolveReport, solve};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(doc: &mut Document, a: DVec2, b: DVec2) -> [EntityId; 3] {
    let (a, b) = (doc.add_point(a), doc.add_point(b));
    [doc.add_line(a, b).unwrap(), a, b]
}

fn solved(doc: &mut Document) -> SolveReport {
    solve(
        doc,
        &SolveOptions {
            analyze: true,
            ..Default::default()
        },
    )
}

/// Where every constant point is, to the bit.
fn places(doc: &Document) -> Vec<(EntityId, [u64; 2])> {
    doc.constants()
        .iter()
        .filter_map(|&id| Some((id, doc.point(id).ok()?)))
        .map(|(id, p)| (id, [p.x.to_bits(), p.y.to_bits()]))
        .collect()
}

/// A slanted guide, an upright one crossing nothing of it, and their points.
fn two_guides() -> (Document, [EntityId; 3], [EntityId; 3]) {
    let mut doc = Document::new();
    let slanted = line(&mut doc, v(0.1, 0.2), v(30.3, 40.7));
    let upright = line(&mut doc, v(50.7, -3.1), v(50.7, 90.9));
    doc.set_constants([slanted[0], upright[0]]);
    (doc, slanted, upright)
}

#[test]
fn constants_are_the_curves_and_their_points() {
    let (mut doc, g, h) = two_guides();
    let want: HashSet<EntityId> = g.into_iter().chain(h).collect();
    assert_eq!(
        doc.constants().iter().copied().collect::<HashSet<_>>(),
        want
    );
    let before = (doc.revision(), doc.make_up());
    doc.set_constants([g[0], h[0]]);
    assert_eq!((doc.revision(), doc.make_up()), before, "nothing changed");
    doc.set_constants([]);
    assert!(doc.constants().is_empty());
    assert_ne!(doc.make_up(), before.1, "caches of the make-up are stale");
}

/// The cid-0 gap: a relation that makes two coordinates one, between constants that aren't at
/// one place, moved one of them to the other and said nothing. It is a conflict now, by its
/// own id, and moves nothing.
#[test]
fn a_merging_relation_between_constants_is_a_conflict_and_moves_nothing() {
    let (doc, [g, a, b], [h, c, _]) = two_guides();
    let relations = [
        Constraint::Horizontal { line: g },
        Constraint::Vertical { line: g },
        Constraint::Horizontal { line: h },
        Constraint::HorizontalPoints { a, b: c },
        Constraint::VerticalPoints { a: b, b: c },
        Constraint::Coincident { a, b: c },
        Constraint::Coincident { a: c, b },
    ];
    for relation in relations {
        let mut doc = doc.clone();
        let before = places(&doc);
        let cid = doc.add_constraint(relation).unwrap();
        let report = solved(&mut doc);
        assert_eq!(places(&doc), before, "{relation:?} moved a guide");
        assert_eq!(report.conflicts, vec![cid], "{relation:?}");
        assert!(report.redundant.is_empty(), "{relation:?}");
    }
}

/// The same through someone's own points: a chain of relations from one guide to another
/// can't be met, and the free points go with the guide they were related to first.
#[test]
fn a_chain_between_constants_is_a_conflict() {
    let (mut doc, [_, a, _], [_, c, _]) = two_guides();
    let before = places(&doc);
    let p = doc.add_point(v(7.0, 7.0));
    let q = doc.add_point(v(8.0, 9.0));
    doc.add_constraint(Constraint::VerticalPoints { a, b: p })
        .unwrap();
    doc.add_constraint(Constraint::VerticalPoints { a: p, b: q })
        .unwrap();
    let last = doc
        .add_constraint(Constraint::VerticalPoints { a: q, b: c })
        .unwrap();
    let report = solved(&mut doc);
    assert_eq!(places(&doc), before);
    assert_eq!(report.conflicts, vec![last]);
    let x = doc.point(a).unwrap().x;
    assert_eq!(doc.point(p).unwrap().x, x);
    assert_eq!(doc.point(q).unwrap().x, x);
}

/// Where the constants agree already the relation is only redundant, and a difference of a
/// rounding error isn't evened out: neither moves by a bit.
#[test]
fn a_merging_relation_constants_already_meet_is_redundant() {
    let x: f64 = 1234.567;
    for other in [x, x.next_up()] {
        let mut doc = Document::new();
        let [g, ..] = line(&mut doc, v(x, 0.0), v(other, 100.0));
        doc.set_constants([g]);
        let before = places(&doc);
        let cid = doc
            .add_constraint(Constraint::Vertical { line: g })
            .unwrap();
        let report = solved(&mut doc);
        assert_eq!(places(&doc), before);
        assert!(report.conflicts.is_empty() && report.converged);
        assert_eq!(report.redundant, vec![cid]);
    }
}

/// A guide is where it is, so a Fix that says elsewhere conflicts, on the guide's own point
/// or on one joined to it, in whichever order the points were drawn.
#[test]
fn a_constant_outranks_a_fix() {
    for free_first in [false, true] {
        let mut doc = Document::new();
        let early = doc.add_point(v(5.0, 5.0));
        let [g, a, _] = line(&mut doc, v(0.1, 0.2), v(30.3, 40.7));
        let late = doc.add_point(v(6.0, 6.0));
        doc.set_constants([g]);
        let before = places(&doc);
        let p = if free_first { early } else { late };
        let at = doc.point(p).unwrap();
        let fix = doc
            .add_constraint(Constraint::Fix { point: p, at })
            .unwrap();
        doc.add_constraint(Constraint::Coincident { a, b: p })
            .unwrap();
        let on_guide = doc
            .add_constraint(Constraint::FixX { point: a, x: 99.0 })
            .unwrap();
        let report = solved(&mut doc);
        assert_eq!(places(&doc), before);
        let conflicts: HashSet<ConstraintId> = report.conflicts.iter().copied().collect();
        assert_eq!(conflicts, [fix, on_guide].into());
        assert_eq!(doc.point(p).unwrap(), doc.point(a).unwrap());
    }
}

/// Relations and dimensions to a guide move what they relate to it, never the guide: a line
/// put on it, one held off it, and one turned square to it.
#[test]
fn relations_to_a_constant_move_the_other_side() {
    let (mut doc, [g, a, b], _) = two_guides();
    let before = places(&doc);
    let on = line(&mut doc, v(3.0, 1.0), v(20.0, 22.0));
    let off = doc.add_point(v(-9.0, 30.0));
    let square = line(&mut doc, v(60.0, 0.0), v(80.0, 3.0));
    for c in [
        Constraint::Collinear { a: g, b: on[0] },
        Constraint::PointLineDistance {
            point: off,
            line: g,
            value: 12.5,
        },
        Constraint::Perpendicular { a: g, b: square[0] },
        Constraint::Distance {
            a: square[1],
            b: a,
            value: 70.0,
        },
    ] {
        doc.add_constraint(c).unwrap();
    }
    let report = solved(&mut doc);
    assert!(
        report.converged && report.conflicts.is_empty(),
        "{report:?}"
    );
    assert_eq!(places(&doc), before);
    let at = |id| doc.point(id).unwrap();
    let u = (at(b) - at(a)).normalize();
    let across = |p: EntityId| u.perp_dot(at(p) - at(a)).abs();
    assert!(across(on[1]) < 1e-6 && across(on[2]) < 1e-6);
    assert!((across(off) - 12.5).abs() < 1e-6);
    assert!((at(square[2]) - at(square[1])).normalize().dot(u).abs() < 1e-9);
    assert!((at(square[1]).distance(at(a)) - 70.0).abs() < 1e-6);
}

/// A drag of a guide's point (or of a line drawn from it) doesn't take the guide along, in
/// a solve of the part alone as in one of the drawing.
#[test]
fn a_drag_leaves_a_constant_where_it_is() {
    let (mut doc, [_, _, b], _) = two_guides();
    let far = doc.add_point(v(60.0, 60.0));
    let drawn = doc.add_line(b, far).unwrap();
    doc.add_constraint(Constraint::Distance {
        a: b,
        b: far,
        value: 35.0,
    })
    .unwrap();
    let before = places(&doc);
    let scope = crate::connected(&doc, [drawn]);
    assert!(crate::needs_solve(&doc, &scope));
    for scope in [None, Some(std::rc::Rc::new(scope))] {
        let mut doc = doc.clone();
        doc.set_point(far, v(90.0, 10.0)).unwrap();
        let dragged = [Param::X(far), Param::Y(far), Param::X(b), Param::Y(b)].to_vec();
        let report = solve(
            &mut doc,
            &SolveOptions {
                dragged,
                scope,
                ..Default::default()
            },
        );
        assert!(report.converged);
        assert_eq!(places(&doc), before);
        let d = doc.point(b).unwrap().distance(doc.point(far).unwrap());
        assert!((d - 35.0).abs() < 1e-6);
    }
}

/// Guides alone are nothing to solve, where the same lines on a locked layer are: what made
/// every commit of a drawing with guides solve all of it. One drawn from a guide's point
/// still solves in a drag, or the drag would take the guide's end along.
#[test]
fn constants_alone_are_nothing_to_solve() {
    let (mut doc, [g, _, b], [h, ..]) = two_guides();
    let far = doc.add_point(v(60.0, 60.0));
    doc.add_line(b, far).unwrap();
    assert!(!crate::anything_to_solve(&doc));
    assert!(crate::needs_solve(&doc, &crate::connected(&doc, [far])));
    doc.set_constants([]);
    let locked = doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    for id in [g, h] {
        doc.set_entity_layer(id, locked).unwrap();
    }
    assert!(crate::anything_to_solve(&doc));
}

/// A random sketch beside two guides: points and lines, then relations of every merging kind
/// and some that aren't, between any of it, the guides included.
fn sketch(doc: &mut Document, points: &[(f64, f64)], relations: &[[usize; 4]]) {
    let mut p: Vec<EntityId> = Vec::new();
    let mut l: Vec<EntityId> = Vec::new();
    for g in [
        line(doc, v(-20.3, -10.1), v(44.4, 63.2)),
        line(doc, v(15.7, -50.2), v(15.7, 80.6)),
    ] {
        l.push(g[0]);
        p.extend([g[1], g[2]]);
    }
    let guides = [l[0], l[1]];
    for pair in points.windows(2).step_by(2).filter(|w| w[0] != w[1]) {
        let [g, a, b] = line(doc, v(pair[0].0, pair[0].1), v(pair[1].0, pair[1].1));
        l.push(g);
        p.extend([a, b]);
    }
    doc.set_constants(guides);
    for &[kind, i, j, n] in relations {
        let (a, b) = (p[i % p.len()], p[j % p.len()]);
        let (s, t) = (l[i % l.len()], l[j % l.len()]);
        let at = doc.point(a).unwrap();
        let _ = doc.add_constraint(match kind % 11 {
            0 => Constraint::Coincident { a, b },
            1 => Constraint::Horizontal { line: s },
            2 => Constraint::Vertical { line: s },
            3 => Constraint::HorizontalPoints { a, b },
            4 => Constraint::VerticalPoints { a, b },
            5 => Constraint::Collinear { a: s, b: t },
            6 => Constraint::Parallel { a: s, b: t },
            7 => Constraint::PointOnCurve { point: a, curve: t },
            8 => Constraint::FixX {
                point: a,
                x: at.x + n as f64 % 3.0,
            },
            9 => Constraint::Distance {
                a,
                b,
                value: 1.0 + n as f64 % 40.0,
            },
            _ => Constraint::PointLineDistance {
                point: a,
                line: t,
                value: n as f64 % 25.0,
            },
        });
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// No relation, met or not, moves a constant by a bit: in a solve of the drawing, in a
    /// drag, and in a solve of a part. And what a solve says it met holds as drawn.
    #[test]
    fn no_solve_moves_a_constant(
        points in prop::collection::vec((-60.0..60.0f64, -60.0..60.0f64), 2..12),
        relations in prop::collection::vec(prop::array::uniform4(0usize..1000), 1..14),
        drag in 0usize..1000,
        to in (-80.0..80.0f64, -80.0..80.0f64),
    ) {
        let mut doc = Document::new();
        sketch(&mut doc, &points, &relations);
        let before = places(&doc);
        let mut whole = doc.clone();
        let report = solved(&mut whole);
        prop_assert_eq!(places(&whole), before.clone());
        // (But for a line the relations leave no length, which the editor refuses: nothing can
        // be judged to lie along it.)
        if report.converged
            && report.conflicts.is_empty()
            && crate::degenerate_entities(&whole).is_empty()
        {
            // (With room over the bar a solve meets: read back from storage a relation can be
            // a hair over it, constants or none. See `ANALYSIS_MARGIN`.)
            let unmet = crate::unmet(&whole, 100.0 * crate::BAR);
            prop_assert!(unmet.is_empty(), "{:?}", unmet);
        }
        let free: Vec<EntityId> = doc
            .iter()
            .filter(|(id, e)| e.kind.is_point() && !doc.constants().contains(id))
            .map(|(id, _)| id)
            .collect();
        let grabbed = free[drag % free.len()];
        let part = crate::connected(&doc, [grabbed]);
        for scope in [None, Some(std::rc::Rc::new(part))] {
            let mut dragged = doc.clone();
            dragged.set_point(grabbed, v(to.0, to.1)).unwrap();
            solve(&mut dragged, &SolveOptions {
                dragged: vec![Param::X(grabbed), Param::Y(grabbed)],
                scope,
                ..Default::default()
            });
            prop_assert_eq!(places(&dragged), before.clone());
        }
    }
}

/// Constants are worked out on other numbers than they were typed as (a guide projected from
/// 30 m away carries that far's rounding wherever it lands), so a rounding error between two
/// is none, near the origin too; and still isn't evened out.
#[test]
fn constants_a_rounding_error_apart_agree() {
    for (off, met) in [(2e-12, true), (5e-10, true), (1e-6, false)] {
        let mut doc = Document::new();
        let [g, a, _] = line(&mut doc, v(0.0, 0.0), v(0.0, 100.0));
        let [h, b, _] = line(&mut doc, v(off, 200.0), v(off, 300.0));
        doc.set_constants([g, h]);
        let before = places(&doc);
        doc.add_constraint(Constraint::VerticalPoints { a, b })
            .unwrap();
        let report = solved(&mut doc);
        assert_eq!(report.conflicts.is_empty(), met, "{off} apart");
        assert_eq!(places(&doc), before);
    }
}

/// Far from the origin, and on a short guide, what isn't met is still a conflict.
#[test]
fn a_short_guide_far_out_off_its_relation_conflicts() {
    let mut doc = Document::new();
    let [g, ..] = line(&mut doc, v(1e6, 0.0), v(1e6 + 0.0005, 0.01));
    doc.set_constants([g]);
    let cid = doc
        .add_constraint(Constraint::Vertical { line: g })
        .unwrap();
    assert_eq!(solved(&mut doc).conflicts, vec![cid]);
}

/// A relation that can't be met isn't half met: where one coordinate is held apart the other
/// isn't made one either, so what it names stays where it was.
#[test]
fn a_conflicting_relation_moves_nothing() {
    let mut doc = Document::new();
    let [g, a, _] = line(&mut doc, v(0.0, 0.0), v(0.0, 100.0));
    let [h, b, _] = line(&mut doc, v(50.0, 10.0), v(50.0, 90.0));
    doc.set_constants([g, h]);
    let p = doc.add_point(v(0.0, 33.0));
    doc.add_constraint(Constraint::VerticalPoints { a, b: p })
        .unwrap();
    let cid = doc
        .add_constraint(Constraint::Coincident { a: p, b })
        .unwrap();
    let report = solved(&mut doc);
    assert_eq!(report.conflicts, vec![cid]);
    assert_eq!(doc.point(p).unwrap(), v(0.0, 33.0));
}

/// The points are the curve's as it is now: one put in place of another is held as that was.
#[test]
fn a_constants_points_are_those_it_has_now() {
    let mut doc = Document::new();
    let [g, a, b] = line(&mut doc, v(0.0, 0.0), v(0.0, 20.0));
    let [_, c, _] = line(&mut doc, v(30.0, 20.0), v(60.0, 25.0));
    doc.begin();
    doc.merge_points(b, c).unwrap();
    doc.set_constants([g]);
    assert_eq!(doc.constants(), [g, a, c].into());
    doc.rollback();
    assert_eq!(doc.constants(), [g, a, b].into());
    assert!(doc.is_constant(b) && !doc.is_constant(c));
}

/// Nor does it set a size: a free circle related to a constant one it can't share a centre with
/// keeps its radius.
#[test]
fn a_conflicting_coradial_changes_no_radius() {
    let mut doc = Document::new();
    let [g, a, _] = line(&mut doc, v(0.0, 0.0), v(0.0, 100.0));
    let c = doc.add_point(v(50.0, 40.0));
    let fixed = doc.add_circle(c, 10.0).unwrap();
    doc.set_constants([g, fixed]);
    let d = doc.add_point(v(0.0, 30.0));
    let free = doc.add_circle(d, 4.0).unwrap();
    doc.add_constraint(Constraint::VerticalPoints { a, b: d })
        .unwrap();
    let cid = doc
        .add_constraint(Constraint::Coradial { a: free, b: fixed })
        .unwrap();
    assert_eq!(solved(&mut doc).conflicts, vec![cid]);
    assert_eq!(crate::radius_of(&doc, free), Some(4.0));
    assert_eq!(doc.point(d).unwrap(), v(0.0, 30.0));
}

/// A constant and a locked layer's point are both held: made one where they are apart, the
/// relation conflicts, whichever it names first, and neither moves; where they already meet
/// it is met.
#[test]
fn a_constant_against_a_locked_point_is_a_conflict() {
    for swap in [false, true] {
        for (at, met) in [(v(5.0, 5.0), false), (v(0.0, 0.0), true)] {
            let mut doc = Document::new();
            let [g, a, _] = line(&mut doc, v(0.0, 0.0), v(0.0, 100.0));
            let [l, b, _] = line(&mut doc, at, v(60.0, 5.0));
            let locked = doc.add_layer(Layer {
                locked: true,
                ..Layer::new("Locked")
            });
            doc.set_entity_layer(l, locked).unwrap();
            doc.set_constants([g]);
            let (p, q) = if swap { (b, a) } else { (a, b) };
            let cid = doc
                .add_constraint(Constraint::Coincident { a: p, b: q })
                .unwrap();
            let before = places(&doc);
            let report = solved(&mut doc);
            assert_eq!(report.conflicts, if met { vec![] } else { vec![cid] });
            assert_eq!(places(&doc), before);
            assert_eq!(doc.point(b).unwrap(), at);
        }
    }
}

/// Cut at what is held, two lines on one guide are two parts, each with the guide whole: a
/// scope that can be solved by itself. So are two that only share a locked point.
#[test]
fn parts_are_cut_at_held_geometry() {
    let mut doc = Document::new();
    let guide = line(&mut doc, v(0.0, 0.0), v(0.0, 100.0));
    let (one, two) = (
        line(&mut doc, v(0.0, 10.0), v(30.0, 10.0)),
        line(&mut doc, v(0.0, 50.0), v(30.0, 50.0)),
    );
    for l in [one, two] {
        let (point, curve) = (l[1], guide[0]);
        doc.add_constraint(Constraint::PointOnCurve { point, curve })
            .unwrap();
    }
    // Two lines from one end of a locked line.
    let fixed = line(&mut doc, v(200.0, 0.0), v(300.0, 0.0));
    let far = [v(200.0, 50.0), v(250.0, 50.0)].map(|p| doc.add_point(p));
    let hung = far.map(|p| doc.add_line(fixed[1], p).unwrap());
    let locked = doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    doc.set_entity_layer(fixed[0], locked).unwrap();
    doc.set_constants([guide[0]]);
    let cut: HashSet<EntityId> = doc.held_entities().into_iter().collect();
    let parts = crate::parts_cut_at(&doc, &cut, None);
    let sorted = |ids: &[EntityId]| {
        let mut ids = ids.to_vec();
        ids.sort();
        ids
    };
    let part = |own: &[EntityId], beside: EntityId, touched: &[EntityId]| crate::CutPart {
        own: sorted(own),
        beside: vec![beside],
        touched: sorted(touched),
    };
    assert_eq!(
        parts,
        [
            part(&one, guide[0], &guide),
            part(&two, guide[0], &guide),
            part(&[far[0], hung[0]], fixed[1], &fixed),
            part(&[far[1], hung[1]], fixed[1], &fixed),
        ]
    );
    for p in parts {
        let scope: HashSet<EntityId> = p.own.into_iter().chain(p.touched).collect();
        let options = SolveOptions {
            scope: Some(std::rc::Rc::new(scope)),
            ..Default::default()
        };
        assert!(solve(&mut doc, &options).converged);
    }
}
