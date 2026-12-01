//! #344: a drag should keep each Parallel, Perpendicular and Angle pair the way round it
//! started, and never fling geometry doing it.
//!
//! - **Pins** (the issue's): what #344's fix does. The angle equation is undirected (its
//!   residual the sine of the angle error, zero both ways round), so a solve may reach the
//!   pointer by turning a line of the pair end for end. A pointer's frame that turns a pair
//!   from the way round the drag keeps is refused (`Editor::turns_pair`), and the drag stops
//!   at the last frame that kept it, unless the frame tried from the last frame's shape swings
//!   the pair round whole, its lines' lengths kept (`Editor::drag_from_last`). A pair turned
//!   by a line of it squeezed through no length at the pointer's pace goes, and keeps the way
//!   round that left it (the owner's ruling 1 of 2026-11-30, as #526 rules for single lines);
//!   only a squeeze flung past that pace stops the drag. Two pins are ignored (`known
//!   failure`): a free line dragged past its start, whose frame at exactly no length flings
//!   the start 2 mm for 1 mm of pointer (the owner's ruling 4 leaves it to #362's point-motion
//!   fling check; it predates ruling 1, see its note); and a free part whose pair the solve
//!   turns, exempt by the owner's ruling 2 until a third way keeps it without a jump.
//! - **Guards** (pass on main): drags and typed moves main gets right that a fix must not
//!   break. Two attempts are parked on branch `claude/pair-way-round-344`. The first
//!   (directed angle rows in every solve, `d30c126`) broke all seven, and refused the commit
//!   in `drift-solver`'s `a_commit_may_turn_a_pair_round`. The second (directed rows in drags
//!   only, with a stop rule, `0802570`) kept typed moves and nudges as main has them but broke
//!   the five drag guards: lines flung or stretched, a linkage jumping, a sliver refused. The
//!   fix leaves the solve alone and judges each frame's result instead.
//!
//! ```text
//! cargo test --release -p drift-edit --lib drag_props::ways_round -- --include-ignored
//! ```

use super::*;

/// The signed angle (radians) from line `a` to line `b` of `sketch`, at `points`.
fn turn_between(sketch: &Sketch, points: &[DVec2], a: usize, b: usize) -> f64 {
    let dir = |l: usize| match sketch.curves[l] {
        Curve::Line(p, q) => points[q] - points[p],
        Curve::Arc(..) => unreachable!("lines only"),
    };
    let (u, v) = (dir(a), dir(b));
    u.perp_dot(v).atan2(u.dot(v))
}

/// Drags point `point` of `built` by `offset` in `steps` steps, and checks that the drag
/// committed with the point on its target, and that lines 0 and 1 are still the way round they
/// started: the signed angle between them changed by under 90°.
fn keeps_its_way_round(mut built: Built, point: usize, offset: DVec2, steps: u32) {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let id = built.points[point];
    let run = drag(&mut built, &[id], offset, steps).unwrap();
    let before = turn_between(&built.sketch, &run.start, 0, 1);
    let after = turn_between(&built.sketch, &run.end, 0, 1);
    let change = (after - before + PI).rem_euclid(TAU) - PI;
    assert!(
        change.abs() < FRAC_PI_2,
        "the pair turned round: {:.1}° to {:.1}° (committed: {}; points {:?} to {:?})",
        before.to_degrees(),
        after.to_degrees(),
        run.committed,
        run.start,
        run.end,
    );
    let want = run.start[point] + offset;
    assert!(
        run.committed && close(run.end[point], want, want.length()),
        "the dragged point ended at {} instead of {want} (committed: {})",
        run.end[point],
        run.committed,
    );
}

fn parallel_pair() -> Built {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Parallel(0, 1),
            Rel::Length(1),
        ],
    };
    Built::new(&sketch, Similarity::IDENTITY).unwrap()
}

fn perpendicular_pair() -> Built {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(0.0, 10.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Perpendicular(0, 1),
            Rel::Length(1),
        ],
    };
    Built::new(&sketch, Similarity::IDENTITY).unwrap()
}

fn angle_pair() -> Built {
    let v = DVec2::new;
    let r = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(r, r)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Length(1)],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let angle = Constraint::Angle {
        a: built.curves[0],
        b: built.curves[1],
        degrees: 45.0,
    };
    built.ed.add_constraints("Angle", &[angle]).unwrap();
    built
}

/// A fixed line and a free line parallel to it, its length kept, dragged by its end 30 to the
/// left (past its start, 10 away).
#[test]
fn parallel_344_pair_keeps_its_way_round_on_a_big_drag() {
    keeps_its_way_round(parallel_pair(), 3, DVec2::new(-30.0, 5.0), 1);
}

/// As the Parallel case, square: a free line perpendicular to a fixed one, its length kept,
/// dragged by its end 30 down (past its start, 10 below it).
#[test]
fn perpendicular_344_pair_keeps_its_way_round_on_a_big_drag() {
    keeps_its_way_round(perpendicular_pair(), 3, DVec2::new(5.0, -30.0), 1);
}

/// As the Parallel case, at 45°: a free line at a 45° Angle to a fixed one, its length kept,
/// dragged by its end 20 left and 20 down (past its start, 10 away).
#[test]
fn angle_344_pair_keeps_its_way_round_on_a_big_drag() {
    keeps_its_way_round(angle_pair(), 3, DVec2::new(-20.0, -20.0), 1);
}

/// The Parallel drag in 40 small steps: each frame solves from the drag's start, so the way
/// round is the one the drag began with however the pointer got there.
#[test]
fn parallel_344_pair_keeps_its_way_round_in_many_steps() {
    keeps_its_way_round(parallel_pair(), 3, DVec2::new(-30.0, 5.0), 40);
}

/// The Perpendicular drag in 40 small steps.
#[test]
fn perpendicular_344_pair_keeps_its_way_round_in_many_steps() {
    keeps_its_way_round(perpendicular_pair(), 3, DVec2::new(5.0, -30.0), 40);
}

/// The Angle drag in 40 small steps.
#[test]
fn angle_344_pair_keeps_its_way_round_in_many_steps() {
    keeps_its_way_round(angle_pair(), 3, DVec2::new(-20.0, -20.0), 40);
}

/// A pair squeezed through no length at the pointer's pace goes (the owner's ruling on #344,
/// as #526 rules for single lines): a leg square to a fixed line, its foot fixed and its length
/// free, dragged by its end down past the corner follows the pointer through the corner, in one
/// frame or twenty, the pair the other way round after. (The branch's first rule stopped it at
/// the corner; a first attempt put the end at (10, 9.04) for a drag of 6 down.)
#[test]
fn a_leg_dragged_past_its_corner_follows_the_pointer() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 5.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(1, 2)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Perpendicular(0, 1)],
    };
    for steps in [1, 20] {
        for dy in [-4.0, -5.01, -6.0, -8.0, -10.0, -30.0] {
            let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let id = built.points[2];
            let run = drag(&mut built, &[id], v(0.0, dy), steps).unwrap();
            let end = run.end[2];
            let want = v(10.0, 5.0 + dy);
            assert!(
                run.committed && run.refused == 0,
                "{steps} steps, {dy}: refused {} frames",
                run.refused
            );
            assert!(
                close(end, want, 10.0),
                "{steps} steps, {dy}: the leg's end ended at {end}, not at the pointer {want}"
            );
        }
    }
}

/// A line whose length an Equal keeps can't be squeezed through no length: a frame that turns
/// it end for end is a flip, not a squeeze at the pointer's pace, however big the frame. A
/// free line parallel to a fixed one, its start fixed and its length Equal to the fixed line's,
/// dragged by its end 25 to the left (past its start, 10 away): the pair keeps its way round in
/// one frame, three or forty, as with a Length. (Review of #344's ruling 1: the squeeze test
/// read only a Distance as keeping a length, so in one or three frames the line swung end for
/// end round its start and the pair turned, where forty frames kept it.)
#[test]
fn a_line_kept_equal_is_not_squeezed_round() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(10.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(2),
            Rel::Parallel(0, 1),
            Rel::Equal(0, 1),
        ],
    };
    for steps in [1, 3, 40] {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[3];
        let run = drag(&mut built, &[id], v(-25.0, 2.0), steps).unwrap();
        let (start, end) = (run.end[2], run.end[3]);
        assert!(run.committed, "{steps} steps: not committed");
        assert!(
            end.x > start.x,
            "{steps} steps: the pair turned round: start {start}, end {end} (refused {})",
            run.refused
        );
    }
}

/// A line whose length the drawing keeps some way other than a Distance, both ends fixed or an
/// Equal to such a line can't be squeezed through no length either (second review of #344's
/// ruling 1). Two sketches, each a free line from a fixed start, parallel to a fixed line and
/// dragged by its end 25 to the left, past its start:
/// - its length Equal to a line a pair of Verticals and a Parallel hold between fixed lines;
/// - its end on an arc about its start, the arc's ends fixed (a spoke of kept radius).
///
/// The pair keeps its way round in one frame, three or forty alike. (The squeeze test read only
/// those three ways as keeping a length, so in one or three frames the line swung end for end
/// round its start and the pair turned, where forty frames kept it.)
#[test]
fn a_line_kept_long_by_geometry_is_not_squeezed_round() {
    let v = DVec2::new;
    let equal_to_held = Sketch {
        points: vec![
            v(0.0, -10.0),
            v(10.0, -10.0),
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(0.0, -30.0),
            v(10.0, -30.0),
        ],
        curves: vec![
            Curve::Line(0, 1),
            Curve::Line(2, 3),
            Curve::Line(4, 5),
            Curve::Line(0, 4),
            Curve::Line(1, 5),
        ],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(2),
            Rel::Parallel(0, 1),
            Rel::Equal(1, 2),
            Rel::Parallel(0, 2),
            Rel::Vertical(3),
            Rel::Vertical(4),
        ],
    };
    let spoke = Sketch {
        points: vec![
            v(0.0, -10.0),
            v(10.0, -10.0),
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(0.0, -10.0),
            v(0.0, 10.0),
        ],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3), Curve::Arc(2, 4, 5)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(2),
            Rel::Fix(4),
            Rel::Fix(5),
            Rel::Parallel(0, 1),
            Rel::OnCurve(3, 2),
        ],
    };
    for (name, sketch) in [("equal to a held line", &equal_to_held), ("spoke", &spoke)] {
        for steps in [1, 3, 40] {
            let mut built = Built::new(sketch, Similarity::IDENTITY).unwrap();
            let id = built.points[3];
            let run = drag(&mut built, &[id], v(-25.0, 2.0), steps).unwrap();
            let (start, end) = (run.end[2], run.end[3]);
            assert!(run.committed, "{name}, {steps} steps: not committed");
            assert!(
                end.x > start.x,
                "{name}, {steps} steps: the pair turned round: start {start}, end {end} (refused {})",
                run.refused
            );
        }
    }
}

/// A line whose length the drawing leaves free is still squeezed at the pointer's pace, where
/// the solver's rank analysis would read its length as kept (second review of #344). The corpus
/// L section with its corner fixed: its thicknesses are Equal, and the analysis reads the inner
/// corner as fully defined (a freedom less than there is), so a Distance on the short leg's
/// thickness adds nothing to its count. Dragging the thickness's outer corner down and left
/// squeezes the thickness through no length at the pointer's pace: the drag goes on with the
/// pointer, as on main, not stopped for the rest of the drag.
#[test]
fn a_line_the_analysis_reads_as_kept_still_squeezes_at_pace() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, 0.0),
            v(60.0, 0.0),
            v(60.0, 8.0),
            v(8.0, 8.0),
            v(8.0, 80.0),
            v(0.0, 80.0),
        ],
        curves: vec![
            Curve::Line(0, 1),
            Curve::Line(1, 2),
            Curve::Line(2, 3),
            Curve::Line(3, 4),
            Curve::Line(4, 5),
            Curve::Line(5, 0),
        ],
        rels: vec![
            Rel::Horizontal(0),
            Rel::Vertical(1),
            Rel::Horizontal(2),
            Rel::Vertical(3),
            Rel::Horizontal(4),
            Rel::Vertical(5),
            Rel::Perpendicular(0, 1),
            Rel::Perpendicular(2, 3),
            Rel::Perpendicular(3, 4),
            Rel::Equal(1, 4),
            Rel::Length(5),
            Rel::Fix(0),
        ],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let id = built.points[2];
    let run = drag(&mut built, &[id], v(-17.5, -12.25), 10).unwrap();
    let end = run.end[2];
    assert!(
        run.committed && run.refused == 0,
        "refused {} frames, the corner at {end}",
        run.refused
    );
    assert!(
        close(end, v(42.5, -4.25), 1.0),
        "the corner ended at {end}, not at the pointer"
    );
}

/// Only a squeeze flung far past the pointer's pace stops the drag (the owner's ruling on
/// #344). A lever about a fixed pivot, its short arm 1 long and its long arm 10 (two lines of
/// kept length held in line by a Parallel), swings a free line D->C, parallel to a fixed line,
/// by its end C: C goes ten times the pointer's way, past D. Dragging the short arm's end
/// along, the frame that would squeeze D->C through no length moves it many times the
/// pointer's move: the drag stops with D->C the way round it began.
#[test]
fn a_squeeze_flung_past_the_pointer_stops_the_drag() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(-20.0, -20.0),
            v(20.0, -20.0),
            v(-3.0, -10.0),
            v(0.0, -10.0),
            v(0.0, 0.0),
            v(0.0, 1.0),
        ],
        curves: vec![
            Curve::Line(0, 1),
            Curve::Line(2, 3),
            Curve::Line(4, 5),
            Curve::Line(4, 3),
        ],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(4),
            Rel::Parallel(0, 1),
            Rel::Length(2),
            Rel::Length(3),
            Rel::Parallel(2, 3),
        ],
    };
    for (steps, dx) in [(1, 0.5), (20, 2.0)] {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[5];
        let run = drag(&mut built, &[id], v(dx, 0.0), steps).unwrap();
        let (d, c) = (run.end[2], run.end[3]);
        assert!(run.committed, "{steps} steps: not committed");
        assert!(
            c.x > d.x,
            "{steps} steps: D->C was flung round: D at {d}, C at {c}"
        );
        assert!(run.refused > 0, "{steps} steps: no frame was refused");
    }
}

/// A free line parallel to a fixed one, its length free, dragged by its end past its start.
/// Keeping the pair the way round it began, nothing says where the start should go (a first
/// attempt flung it tens of millimetres ahead of the pointer, a different place for each
/// pointer position), so the drag should stop with the end at the start: never flung, never
/// the other way round. With the start fixed, the same.
///
/// Written before the owner's ruling 1 on #344 (a pair squeezed through no length at the
/// pointer's pace goes): a one-frame drag to dx -10.1 squeezes the line through its start at
/// about the pointer's pace, and ruling 1 lets it go, the pair turned. With the start fixed it
/// asks the opposite of `a_leg_dragged_past_its_corner_follows_the_pointer`. Its asserts need
/// the owner's reading against ruling 1 once #362's fling check lands.
#[test]
#[ignore = "known failure: waits on #362 and the owner (ruling 4 on #344 leaves its fling at dx -20 to #362's point-motion fling check; since ruling 1 it first fails at dx -10.1, a squeeze at the pointer's pace that turns the pair, which ruling 1 lets go and #362 won't stop)"]
fn a_free_line_dragged_past_its_start_stops_there() {
    let v = DVec2::new;
    for fixed_start in [false, true] {
        let mut rels = vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1)];
        if fixed_start {
            rels.push(Rel::Fix(2));
        }
        let sketch = Sketch {
            points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
            curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
            rels,
        };
        for steps in [1, 20] {
            for dx in [-10.1, -11.0, -14.6, -20.0, -40.0] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let run = drag(&mut built, &[id], v(dx, 0.5), steps).unwrap();
                let (start, end) = (run.end[2], run.end[3]);
                let what = format!("start fixed {fixed_start}, {steps} steps, {dx}");
                assert!(run.committed, "{what}: not committed");
                assert!(
                    end.x > start.x,
                    "{what}: the pair turned round: start {start}, end {end}"
                );
                assert!(
                    start.distance(v(0.0, 0.0)) < 1.0 && end.x <= 10.0,
                    "{what}: the line went off: start {start}, end {end}"
                );
            }
        }
    }
}

/// The signed turn (radians) of each Parallel, Perpendicular and Angle pair in `built`'s
/// drawing, from its first line to its second, in the drawing's order.
fn pair_turns(built: &Built) -> Vec<f64> {
    let doc = &built.ed.doc;
    let dir = |l: EntityId| match doc.get(l).map(|e| e.kind) {
        Some(drift_core::EntityKind::Line { a, b }) => {
            Some(doc.point(b).unwrap() - doc.point(a).unwrap())
        }
        _ => None,
    };
    doc.constraints()
        .filter_map(|(_, c)| match *c {
            Constraint::Parallel { a, b }
            | Constraint::Perpendicular { a, b }
            | Constraint::Angle { a, b, .. } => {
                let (u, v) = (dir(a)?, dir(b)?);
                Some(u.perp_dot(v).atan2(u.dot(v)))
            }
            _ => None,
        })
        .collect()
}

/// A move of curves in a part nothing pins, where the minimum-change solve reaches the
/// pointer only by turning a pair (the owner's ruling 2 on #344: a third way that keeps the
/// pair and still follows the pointer). The case is `free_move_is_accepted_heavy` seed 12 as
/// shrunk with the exemption for such parts lifted and the frame refused: a Perpendicular
/// pair turned round by a move of 14 down in 2 frames. With what the dragged curves hold
/// carried along whole instead, the part follows the pointer, every pair the way round it
/// began, and no frame is refused.
///
/// No third way is in: carrying the held geometry along (built, then taken out at review)
/// jumped it by the whole drag so far on the frame the carry began, and the owner's ruling 2
/// keeps the exemption for such parts until one is found.
#[test]
#[ignore = "known failure: #344 ruling 2 (a free part's pairs are exempt until a third way keeps them without a jump)"]
fn a_free_part_moved_by_a_curve_keeps_its_pairs() {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let plan = Plan {
        ops: vec![
            Op::Step {
                from: 0,
                angle: 18,
                len: 0,
            },
            Op::Step {
                from: 20,
                angle: 1,
                len: 1,
            },
            Op::Step {
                from: 0,
                angle: 0,
                len: 0,
            },
            Op::Mid {
                line: 40,
                angle: 6,
                len: 2,
            },
        ],
        extras: (0..48).map(|i| i == 3).collect(),
        fix: None,
        length: None,
    };
    let pick = Pick::Curves(13578023157991193122);
    let offset = DVec2::new(0.0, -14.172826850196627);
    let sketch = plan.sketch().unwrap();
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let before = pair_turns(&built);
    assert!(!before.is_empty(), "the case has no pair");
    let ids = pick.ids(&built);
    let run = drag(&mut built, &ids, offset, 2).unwrap();
    assert!(
        run.committed && run.refused == 0,
        "the free move was refused ({} of 2 frames)",
        run.refused
    );
    for (i, (b, a)) in before.iter().zip(pair_turns(&built)).enumerate() {
        let change = (a - b + PI).rem_euclid(TAU) - PI;
        assert!(
            change.abs() < FRAC_PI_2,
            "pair {i} turned round: {:.1}° to {:.1}°",
            b.to_degrees(),
            a.to_degrees()
        );
    }
}

/// Guard: a move to a typed place (the inspector's coordinates, a typed line angle, the AI
/// link's move_point) may turn a pair round: the place typed may be the other way round
/// outright. The leg kept square to a fixed line is turned to -90°.
#[test]
fn a_typed_move_may_turn_a_pair_round() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 5.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(1, 2)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Perpendicular(0, 1)],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let leg = built.curves[1];
    assert!(
        built.ed.set_line_angle(leg, -90.0),
        "the typed angle was refused"
    );
    let end = built.ed.doc.point(built.points[2]).unwrap();
    assert!(close(end, v(10.0, -5.0), 10.0), "the leg's end is at {end}");
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let id = built.points[2];
    assert!(
        built.ed.move_point_to(id, v(10.0, -3.0)),
        "the typed move was refused"
    );
    let end = built.ed.doc.point(id).unwrap();
    assert!(close(end, v(10.0, -3.0), 10.0), "the leg's end is at {end}");
}

/// A pair the solve squeezes, rather than the dragged points: a free line Q->R parallel to a
/// fixed one, its length free, its start Q pulled along by a horizontal bar of kept length from
/// P, and P dragged right past R. Nothing dragged is on Q->R. Q goes at the pointer's pace, so
/// Q->R is squeezed through no length at that pace and the drag goes on (the owner's ruling on
/// #344): Q follows the pointer, and R stays where it was, never flung (a first attempt flung
/// R 19 to 29 mm ahead of Q, a different place for each pointer position).
#[test]
fn a_pair_the_solve_squeezes_goes_with_the_pointer() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, -10.0),
            v(20.0, -10.0),
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(-5.0, 0.0),
        ],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3), Curve::Line(4, 2)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Parallel(0, 1),
            Rel::Horizontal(2),
            Rel::Length(2),
        ],
    };
    for steps in [1, 20] {
        for dx in [12.0, 20.0, 40.0] {
            let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let id = built.points[4];
            let run = drag(&mut built, &[id], v(dx, 0.5), steps).unwrap();
            let (q, r) = (run.end[2], run.end[3]);
            assert!(
                run.committed && run.refused == 0,
                "{steps} steps, {dx}: refused {} frames",
                run.refused
            );
            assert!(
                close(q, v(dx, 0.5), 10.0) && r.distance(v(10.0, 0.5)) < 1.0,
                "{steps} steps, {dx}: Q at {q}, R at {r}"
            );
        }
    }
}

/// The same with two pairs in one part: a free line T->S parallel to a fixed one, its length
/// free, and a leg S->U of kept length square to the fixed line. Dragging U takes the leg along
/// whole, S at the pointer's pace, so T->S is squeezed through no length at that pace and the
/// drag goes on (the owner's ruling on #344): S follows the pointer and T stays where it was,
/// only moved up or down to keep T->S level.
#[test]
fn a_second_pair_squeezed_by_the_solve_goes_with_the_pointer() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, -10.0),
            v(20.0, -10.0),
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(10.0, 5.0),
        ],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3), Curve::Line(3, 4)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Parallel(0, 1),
            Rel::Perpendicular(0, 2),
            Rel::Length(2),
        ],
    };
    for steps in [1, 20] {
        for off in [v(-15.0, -10.0), v(-30.0, -10.0), v(-15.0, 2.0)] {
            let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let id = built.points[4];
            let run = drag(&mut built, &[id], off, steps).unwrap();
            let (t, s) = (run.end[2], run.end[3]);
            assert!(
                run.committed && run.refused == 0,
                "{steps} steps, {off}: refused {} frames",
                run.refused
            );
            assert!(
                close(s, v(10.0, 0.0) + off, 10.0) && t.distance(v(0.0, off.y)) < 1.0,
                "{steps} steps, {off}: T at {t}, S at {s}"
            );
        }
    }
}

/// Guard: a nudge (a move of curves by a typed amount) may turn a pair round too: a cap line on
/// a leg kept square to a fixed line, nudged down past the corner.
#[test]
fn a_nudge_may_turn_a_pair_round() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 5.0), v(15.0, 5.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(1, 2), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Perpendicular(0, 1)],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    built.ed.selection = [built.curves[2]].into_iter().collect();
    assert_eq!(
        built.ed.nudge(v(0.0, -8.0)),
        Some(true),
        "the nudge was refused"
    );
    let end = built.ed.doc.point(built.points[2]).unwrap();
    assert!(close(end, v(10.0, -3.0), 10.0), "nudged to {end}");
}

/// The free line dragged past its start with the pointer 5 to the side, in 20 frames: where
/// its other end ends should change a little when the pointer does. Main turns the pair round
/// and moves the end by jumps; a first attempt jumped it 6 mm for 0.25 mm of pointer.
#[test]
fn a_free_line_past_its_start_moves_continuously() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1)],
    };
    let mut starts = Vec::new();
    for dx in [-10.0, -10.25, -11.25, -11.5] {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[3];
        let run = drag(&mut built, &[id], v(dx, 5.0), 20).unwrap();
        starts.push((dx, run.end[2]));
    }
    for w in starts.windows(2) {
        let ((dx0, s0), (dx1, s1)) = (w[0], w[1]);
        if dx1 - dx0 == -0.25 {
            assert!(
                s0.distance(s1) < 1.0,
                "the other end jumped {:.2} mm for 0.25 mm of pointer ({dx0} to {dx1})",
                s0.distance(s1)
            );
        }
    }
}

/// Guard (census case 169): a move of curves where no pair turns round. Line 2 (its far end
/// free) is 20 mm long; main leaves it 20.3 mm. A first attempt stretched it to 45 mm, its free
/// end 47 mm from where it began for a drag of 16.6 mm.
#[test]
fn a_hanging_line_is_not_stretched_where_no_pair_turns() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, 0.0),
            v(-14.488887394336023, 3.882285676537815),
            v(-17.32050807568877, -10.000000000000002),
            v(-12.144127173638356, 9.318516525781364),
            v(-7.4999999999999964, 12.99038105676658),
            v(-19.908698526713977, -19.659258262890685),
        ],
        curves: vec![
            Curve::Line(0, 1),
            Curve::Line(0, 2),
            Curve::Line(2, 3),
            Curve::Line(0, 4),
            Curve::Line(2, 5),
        ],
        rels: vec![Rel::Perpendicular(0, 2), Rel::Parallel(2, 4), Rel::Fix(5)],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let ids = [0, 1, 3, 4].map(|i| built.curves[i]);
    let off = v(16.32499277488565, -2.9653276420462706);
    let run = drag(&mut built, &ids, off, 18).unwrap();
    let (was, now) = (
        run.start[2].distance(run.start[3]),
        run.end[2].distance(run.end[3]),
    );
    assert!(now < 1.5 * was, "line 2 went from {was:.2} to {now:.2} mm");
}

/// Guard (census case 297, without its arc): two lines from a fixed corner, square to each
/// other, one of kept length, moved as curves. Main ends near the targets (turning the pair
/// round). A first attempt flung the far line's end 55 mm for a drag of 22 mm.
#[test]
fn a_move_about_a_fixed_corner_is_not_flung() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, 0.0),
            v(-5.000000000000005, -8.660254037844386),
            v(-25.98076211353316, 14.999999999999998),
        ],
        curves: vec![Curve::Line(0, 1), Curve::Line(0, 2)],
        rels: vec![Rel::Perpendicular(0, 1), Rel::Fix(0), Rel::Length(0)],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let ids = [built.curves[0], built.curves[1]];
    let off = v(17.680336465644732, 13.641959417546362);
    let run = drag(&mut built, &ids, off, 8).unwrap();
    let moved = run.start[2].distance(run.end[2]);
    assert!(
        moved < 1.5 * off.length(),
        "point 2 moved {moved:.1} mm for a drag of {:.1} mm",
        off.length()
    );
}

/// Guard: a parallelogram linkage (base fixed, three kept lengths, crank Parallel to rocker),
/// the crank's end dragged to places on a circle of radius 12 about its pivot (the crank is 10
/// long, so the point can't land; no pair turns). Where the crank ends should move a little
/// when the pointer does: on main at most 2.4° for 2.5° of pointer, and that at the first
/// sample, from the start pose, where all four points lie on the x axis: the parallelogram's
/// collinear change-point, the one place a path-following drag may rightly pick its branch
/// differently (check there first if this fails only from 0° to 2.5°). The second attempt
/// jumped 31.5° (at 77.5°).
#[test]
fn a_linkage_follows_the_pointer_continuously() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(20.0, 0.0), v(10.0, 0.0), v(30.0, 0.0)],
        curves: vec![Curve::Line(0, 2), Curve::Line(2, 3), Curve::Line(1, 3)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Parallel(0, 2),
            Rel::Length(0),
            Rel::Length(1),
            Rel::Length(2),
        ],
    };
    let mut last: Option<f64> = None;
    let mut worst = (0.0f64, 0.0f64);
    let mut d = 0.0f64;
    while d <= 90.0 {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[2];
        let a = d.to_radians();
        let off = v(12.0 * a.cos(), 12.0 * a.sin()) - v(10.0, 0.0);
        let run = drag(&mut built, &[id], off, 1).unwrap();
        let at = run.end[2].y.atan2(run.end[2].x).to_degrees();
        if let Some(was) = last
            && (at - was).abs() > worst.0
        {
            worst = ((at - was).abs(), d);
        }
        last = Some(at);
        d += 2.5;
    }
    assert!(
        worst.0 < 10.0,
        "the crank jumped {:.1}° for 2.5° of pointer, at {}°",
        worst.0,
        worst.1
    );
}

/// Guard: a sliver has no way round to keep. A leg 1e-9 long square to a fixed line is dragged
/// up and down by 2 in 10 frames: main goes both ways. The second attempt held it to a way
/// round and refused every frame down. The threshold is the part's solve bar, not ε: for this
/// 10 mm part the bar is 1e-9 × a quarter of its size, 2.5e-9 mm (solver decision 2), so the
/// leg is under it; a line no longer than the bar has no way round to keep (a test scaled to
/// ε, about 1e-13 here, would wrongly keep this one's).
#[test]
fn a_sliver_goes_either_way() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 1e-9)],
        curves: vec![Curve::Line(0, 1), Curve::Line(1, 2)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Perpendicular(0, 1)],
    };
    for dy in [2.0, -2.0] {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[2];
        let run = drag(&mut built, &[id], v(0.0, dy), 10).unwrap();
        assert!(
            run.refused == 0 && (run.end[2].y - dy).abs() < 1e-6,
            "dragged by {dy}: refused {} of 10 frames, ended at {}",
            run.refused,
            run.end[2]
        );
    }
}

/// Guard: a free run of four lines, each square to the next, nothing fixed, its second corner
/// dragged down 1 mm a frame. Main moves everything under 3 mm a frame (turning a pair round
/// as the corner passes the first one); a first attempt threw the first line 7 mm in a frame.
#[test]
fn a_run_of_square_lines_is_not_thrown() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(10.0, 5.0),
            v(30.0, 5.0),
            v(30.0, 20.0),
        ],
        curves: vec![
            Curve::Line(0, 1),
            Curve::Line(1, 2),
            Curve::Line(2, 3),
            Curve::Line(3, 4),
        ],
        rels: vec![
            Rel::Perpendicular(0, 1),
            Rel::Perpendicular(1, 2),
            Rel::Perpendicular(2, 3),
        ],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let id = built.points[2];
    let dragged: Vec<Param> = Param::point(id).into_iter().collect();
    built.ed.doc.begin();
    let mut applied = DVec2::ZERO;
    let mut last = built.positions();
    for k in 1..=8 {
        let target = v(0.0, -f64::from(k));
        if built.ed.drag(&[id], target - applied, &dragged) {
            applied = target;
        }
        let now = built.positions();
        let jump = last
            .iter()
            .zip(&now)
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f64::max);
        assert!(
            jump < 3.0,
            "frame {k}: a point jumped {jump:.2} mm for 1 mm of pointer"
        );
        last = now;
    }
}
