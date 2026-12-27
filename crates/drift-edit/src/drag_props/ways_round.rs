//! #344: drags on sketches with a Parallel, Perpendicular or Angle pair. The goal (owner,
//! 2026-12-26, on the issue): **the dragged point lands on the pointer, and a pair may come
//! out the other way round**. The angle between the two infinite lines holds; a segment may
//! shrink through zero length and point the other way, as SolidWorks has it. A drag is not
//! stopped, and its point not left behind, to keep a pair the way round it started.
//!
//! - **Pins** (ignored, `known failure: #344`): drags main ends with the dragged point off the
//!   pointer, by 25 to 30 mm. A pinned line swung with its partner free, and the bar sketch
//!   dragged up and across, both in 20 steps (found in review of PR #923). And a pointer the
//!   relations can't reach: the point should end as near it as they allow, and main ends it
//!   25 mm further off.
//! - **Landing guards** (the issue's sketches, a leg past its corner, a free line past its
//!   start, pairs the solve turns): the dragged point ends on the pointer. Until 2026-12-26
//!   these were ignored pins asking for the way round to be kept, and four of them for the
//!   drag to stop; all pass on main to the new goal. On the issue's six sketches main slides
//!   the kept-length line along whole, so no pair turns there; the pairs turn in the others.
//!   One more guard, un-ignored then too, samples how far a free line's other end moves.
//! - **Guards** from the parked attempts (branch `claude/pair-way-round-344`): drags and typed
//!   moves main gets right. The first attempt (directed angle rows in every solve, `d30c126`)
//!   broke all seven, and refused the commit in `drift-solver`'s
//!   `a_commit_may_turn_a_pair_round`. The second (directed rows in drags only, with a stop
//!   rule, `0802570`) kept typed moves and nudges as main has them but broke the five drag
//!   guards: lines flung or stretched, a linkage jumping, a sliver refused.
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
/// committed with the point on its target and refused no frame on the way. Lines 0 and 1 may end either way round, but the
/// angle between them as infinite lines is the one they started with, and line 1 keeps its
/// length where `kept_length`.
fn lands(mut built: Built, point: usize, offset: DVec2, steps: u32, kept_length: bool) -> Run {
    use std::f64::consts::{FRAC_PI_2, PI};
    let id = built.points[point];
    let run = drag(&mut built, &[id], offset, steps).unwrap();
    let want = run.start[point] + offset;
    assert!(
        run.committed && close(run.end[point], want, want.length()),
        "the dragged point ended at {} instead of {want}, {:.1} mm off (committed: {}, \
         refused frames: {})",
        run.end[point],
        run.end[point].distance(want),
        run.committed,
        run.refused,
    );
    assert_eq!(run.refused, 0, "frames were refused on the way");
    let before = turn_between(&built.sketch, &run.start, 0, 1);
    let after = turn_between(&built.sketch, &run.end, 0, 1);
    // (Either way round: the change is a whole number of half turns.)
    let change = (after - before + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
    assert!(
        change.abs() < 1e-6,
        "the angle between the lines changed: {:.3}° to {:.3}°",
        before.to_degrees(),
        after.to_degrees(),
    );
    if kept_length {
        let length = |points: &[DVec2]| match built.sketch.curves[1] {
            Curve::Line(p, q) => points[p].distance(points[q]),
            Curve::Arc(..) => unreachable!("lines only"),
        };
        assert!(
            (length(&run.end) - length(&run.start)).abs() < 1e-6,
            "line 1's length went from {} to {}",
            length(&run.start),
            length(&run.end),
        );
    }
    run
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

/// Pin: SolidWorks' test. Line A pinned at its start, a free line B parallel to it, no lengths
/// kept, and A's end dragged up and far past its start in 20 steps. Main refuses frames 6 to
/// 20 and commits with the end 30 mm short of the pointer. (It lands in 1, 5 or 10 steps.)
#[test]
#[ignore = "known failure: #344"]
fn a_pinned_line_swung_with_its_partner_free_lands() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0), v(30.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Parallel(0, 1)],
    };
    let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    lands(built, 1, v(-39.87, 5.37), 20, false);
}

/// Pin: the bar sketch of `a_pair_the_solve_turns_lets_the_dragged_point_land`, with P dragged
/// up and across in 20 steps rather than along. Main refuses frames 7 to 20 and commits with
/// P 26 mm short of the pointer.
#[test]
#[ignore = "known failure: #344"]
fn the_bar_dragged_up_and_across_lands() {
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
    let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    lands(built, 4, v(35.13, 10.37), 20, false);
}

/// Pin: a pointer the relations can't reach (owner, 2026-12-26, on the issue: the dragged point
/// ends as near the pointer as the relations allow). A line from a fixed start, parallel to a
/// fixed line, dragged by its end to 5 mm off its own line: the end should stop on the line
/// level with the pointer, at (-1, 0). Main ends it at (-26, 0), in 1 step and in 20.
#[test]
#[ignore = "known failure: #344"]
fn a_point_that_cant_reach_the_pointer_ends_as_near_as_it_can() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1), Rel::Fix(2)],
    };
    for steps in [1, 20] {
        let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[3];
        let run = drag(&mut built, &[id], v(-11.0, 5.0), steps).unwrap();
        let end = run.end[3];
        assert!(
            run.committed && close(end, v(-1.0, 0.0), 10.0),
            "{steps} steps: the end is at {end}, {:.1} mm from the nearest place to the \
             pointer, (-1, 0) (committed: {})",
            end.distance(v(-1.0, 0.0)),
            run.committed,
        );
    }
}

/// A fixed line and a free line parallel to it, its length kept, dragged by its end 30 to the
/// left (past its start, 10 away).
#[test]
fn parallel_344_dragged_point_lands_on_a_big_drag() {
    lands(parallel_pair(), 3, DVec2::new(-30.0, 5.0), 1, true);
}

/// As the Parallel case, square: a free line perpendicular to a fixed one, its length kept,
/// dragged by its end 30 down (past its start, 10 below it).
#[test]
fn perpendicular_344_dragged_point_lands_on_a_big_drag() {
    lands(perpendicular_pair(), 3, DVec2::new(5.0, -30.0), 1, true);
}

/// As the Parallel case, at 45°: a free line at a 45° Angle to a fixed one, its length kept,
/// dragged by its end 20 left and 20 down (past its start, 10 away).
#[test]
fn angle_344_dragged_point_lands_on_a_big_drag() {
    lands(angle_pair(), 3, DVec2::new(-20.0, -20.0), 1, true);
}

/// The Parallel drag in 40 small steps.
#[test]
fn parallel_344_dragged_point_lands_in_many_steps() {
    lands(parallel_pair(), 3, DVec2::new(-30.0, 5.0), 40, true);
}

/// The Perpendicular drag in 40 small steps.
#[test]
fn perpendicular_344_dragged_point_lands_in_many_steps() {
    lands(perpendicular_pair(), 3, DVec2::new(5.0, -30.0), 40, true);
}

/// The Angle drag in 40 small steps.
#[test]
fn angle_344_dragged_point_lands_in_many_steps() {
    lands(angle_pair(), 3, DVec2::new(-20.0, -20.0), 40, true);
}

/// Where only the other way round reaches the pointer, the pair turns. A leg square to a fixed
/// line, its foot fixed and its length free, dragged by its end down past the corner: the leg
/// goes through zero length at the corner and out the other side, its end on the pointer.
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
            let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            lands(built, 2, v(0.0, dy), steps, false);
        }
    }
}

/// A free line parallel to a fixed one, its length free, dragged by its end past its start:
/// the end lands on the pointer, whichever way round the line comes out, and its start stays
/// within 1 mm of where it was.
#[test]
fn a_free_line_dragged_past_its_start_lands() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1)],
    };
    for steps in [1, 20] {
        for dx in [-10.1, -11.0, -14.6, -20.0, -40.0] {
            let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let run = lands(built, 3, v(dx, 0.5), steps, false);
            let start = run.end[2];
            assert!(
                start.distance(v(0.0, 0.0)) < 1.0,
                "{steps} steps, {dx}: the line's start was thrown to {start}"
            );
        }
    }
}

/// The same with the line's start fixed, and the pointer along the line (off it, nothing can
/// reach): the line goes through zero length at its start and out the other way.
#[test]
fn a_line_from_a_fixed_start_dragged_past_it_lands() {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels: vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1), Rel::Fix(2)],
    };
    for steps in [1, 20] {
        for dx in [-10.1, -11.0, -14.6, -20.0, -40.0] {
            let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let run = lands(built, 3, v(dx, 0.0), steps, false);
            assert!(
                close(run.end[2], v(0.0, 0.0), 10.0),
                "the fixed start moved"
            );
        }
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

/// A pair the solve turns, rather than the dragged points: a free line Q→R parallel to a fixed
/// one, its length free, its start Q pulled along by a horizontal bar of kept length from P,
/// and P dragged right past R. Nothing dragged is on Q→R. P lands on the pointer and the bar
/// brings Q with it; Q→R may come out the other way round, and R is not thrown ahead.
#[test]
fn a_pair_the_solve_turns_lets_the_dragged_point_land() {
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
            let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let run = lands(built, 4, v(dx, 0.5), steps, false);
            let q = run.end[2];
            assert!(
                close(q, v(dx, 0.5), dx),
                "{steps} steps, {dx}: the bar left Q at {q}"
            );
            let r = run.end[3];
            assert!(r.x <= 11.0, "{steps} steps, {dx}: R was thrown to {r}");
        }
    }
}

/// The same with two pairs in one part: a free line T→S parallel to a fixed one, its length
/// free, and a leg S→U of kept length square to the fixed line. Dragging U takes the leg along
/// whole; U lands on the pointer, T→S may come out the other way round, and T is not thrown.
#[test]
fn a_second_pair_turned_by_the_solve_lets_the_dragged_point_land() {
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
            let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
            let run = lands(built, 4, off, steps, false);
            let (t, s, u) = (run.end[2], run.end[3], run.end[4]);
            assert!(
                (s.distance(u) - 5.0).abs() < 1e-6 && (s.x - u.x).abs() < 1e-6,
                "{steps} steps, {off}: the leg S→U ended {s} to {u}"
            );
            assert!(t.x >= -1.0, "{steps} steps, {off}: T was thrown to {t}");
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

/// Guard: the free line dragged past its start with the pointer 5 to the side, in 20 frames.
/// At the two places sampled (10 to 10.25 and 11.25 to 11.5 left), its other end moves under
/// 1 mm for 0.25 mm of pointer. It covers those samples only: just past them main moves the
/// end 4 to 20 mm for the same 0.25 mm. A first attempt at keeping the pair's way round jumped
/// it 6 mm inside the samples.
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
