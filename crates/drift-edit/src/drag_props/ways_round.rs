//! #344: a drag should keep each Parallel, Perpendicular and Angle pair the way round it
//! started, and never fling geometry doing it.
//!
//! - **Pins** (the issue's): what #344's fix does. The angle equation is undirected (its
//!   residual the sine of the angle error, zero both ways round), so a solve may reach the
//!   pointer by turning a line of the pair end for end. A pointer's frame that turns a pair
//!   from the way round the drag keeps faster than the pointer's pace is refused
//!   (`Editor::turns_pair`), unless the frame tried from the last frame's shape swings the pair
//!   round whole, its lines' lengths kept (`Editor::drag_from_last`). Judged by pace alone,
//!   frame by frame against the last frame that went (the owner's rulings 1 and 2 of
//!   2026-12-01, as #526 judges single lines): a pair turned at the pointer's pace goes, a line
//!   of it squeezed through no length or, its length kept, turned end for end, and the drag
//!   keeps the way round that left it; only a flung turn is refused, and nothing holds the stop
//!   after it. A free line dragged past its start goes through it (ruling 3). A move of curves
//!   in a part nothing pins may turn its pair (ruling 5: a standing exemption). Two pins are
//!   ignored (`known failure`), each naming #362: no frame of those two drags moving anything
//!   faster than the pointer is left to #362's point-motion fling check, and neither is known
//!   to pass with #362 as built (their docs say why). The issue's six headline pins (the
//!   `parallel_344_`, `perpendicular_344_` and `angle_344_` big-drag and many-step ones) pass
//!   on main since #526's rules, and with `pair-way-round` thrown: they guard #344's fix
//!   rather than show it; the pins that fail without it are the others here.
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

/// How many times the pointer's move a line's vector may change in a frame for the frame to
/// turn it at the pointer's pace (the drag's `TURNED_PACE`, #526).
const TURNED_PACE: f64 = 4.0;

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

/// One frame of a drag (see [`frames`]): whether it went, how far the pointer moved since the
/// last frame that went, how far the furthest point moved, and where every point is after it.
struct Frame {
    went: bool,
    pace: f64,
    jump: f64,
    at: Vec<DVec2>,
}

/// Drags `ids` of `built` through each offset of `path` in turn, in `steps` frames each, as one
/// drag (each frame's move given from where the last frame that went left the pointer, as the
/// grab gives it), and commits it: every frame, and whether the commit went.
fn frames(built: &mut Built, ids: &[EntityId], path: &[DVec2], steps: u32) -> (Vec<Frame>, bool) {
    let dragged: Vec<Param> = built
        .ed
        .doc
        .defining_points(ids.iter().copied())
        .into_iter()
        .flat_map(Param::point)
        .collect();
    built.ed.doc.begin();
    let (mut applied, mut from) = (DVec2::ZERO, DVec2::ZERO);
    let mut last = built.positions();
    let mut out = Vec::new();
    for &to in path {
        for k in 1..=steps {
            let target = from.lerp(to, f64::from(k) / f64::from(steps));
            let went = built.ed.drag(ids, target - applied, &dragged);
            let at = built.positions();
            let jump = last
                .iter()
                .zip(&at)
                .map(|(a, b)| a.distance(*b))
                .fold(0.0, f64::max);
            out.push(Frame {
                went,
                pace: (target - applied).length(),
                jump,
                at: at.clone(),
            });
            if went {
                applied = target;
            }
            last = at;
        }
        from = to;
    }
    (out, built.ed.commit("Move"))
}

/// A free line from a fixed start, parallel to a fixed line, its length kept by `sketch` some
/// way, dragged by its end (point 3) 25 to the left, past its start (point 2, 10 away). Its
/// length kept, it can only turn end for end round its start, its end going 20.
/// - In one frame or three, the frame that turns it moves its end 20 for 25 or 8.3 of pointer:
///   a turn at the pointer's pace (`TURNED_PACE`), so it goes: no frame refused, the pair the
///   other way round, the end on the pointer's side at (-10, 0).
/// - In forty, the frame that would turn it moves its end 20 for 0.625 of pointer: flung, so it
///   is refused, the line its way round. Judged against the last shape that went, the frames
///   after it are refused until the pointer has gone 5 from there; the turn then goes at the
///   pointer's pace, and the drag follows the pointer to the end.
fn turns_at_pace_not_flung(sketch: &Sketch, name: &str) {
    let v = DVec2::new;
    for steps in [1, 3, 40] {
        let mut built = Built::new(sketch, Similarity::IDENTITY).unwrap();
        let id = built.points[3];
        let (run, committed) = frames(&mut built, &[id], &[v(-25.0, 2.0)], steps);
        let what = format!("{name}, {steps} steps");
        let refused = run.iter().filter(|f| !f.went).count();
        let last = run.last().unwrap();
        let (start, end) = (last.at[2], last.at[3]);
        assert!(committed && last.went, "{what}: the last frame didn't go");
        assert!(
            close(end, v(-10.0, 0.0), 10.0) && start.length() < 1e-6,
            "{what}: the line wasn't turned round to the pointer: start {start}, end {end}"
        );
        if steps < 40 {
            assert_eq!(
                refused, 0,
                "{what}: a turn at the pointer's pace was refused"
            );
        } else {
            let turned = run.iter().position(|f| f.at[3].x < 0.0).unwrap();
            assert!(
                run[..turned].iter().any(|f| !f.went),
                "{what}: the flung turn wasn't refused"
            );
            let f = &run[turned];
            assert!(
                f.went && f.jump <= TURNED_PACE * f.pace,
                "{what}: the line turned faster than the pointer's pace: {:.2} for {:.2}",
                f.jump,
                f.pace
            );
        }
    }
}

/// A line whose length an Equal keeps, turned end for end at the pointer's pace, goes; one turned
/// far faster than the pointer is flung and refused (the owner's ruling 2 of 2026-12-01 on
/// #344: judged by pace alone, as #526 judges a single line). The line is Equal to the fixed one
/// (see [`turns_at_pace_not_flung`]). (Rewritten for ruling 2: written for the review of ruling
/// 1 of 2026-11-30, it asked the pair to keep its way round in one, three and forty frames, a
/// kept length read as never squeezed.)
#[test]
fn a_line_kept_equal_turns_at_pace_not_flung() {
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
    turns_at_pace_not_flung(&sketch, "equal");
}

/// The same for a line whose length the drawing keeps some other way (see
/// [`turns_at_pace_not_flung`]):
/// - its length Equal to a line a pair of Verticals and a Parallel hold between fixed lines;
/// - its end on an arc about its start, the arc's ends fixed (a spoke of kept radius).
///
/// (Rewritten for the owner's ruling 2 of 2026-12-01: written for the second review of ruling 1,
/// it asked the pair to keep its way round in every case, the length found kept by the rank
/// analysis and a solve, which ruling 2 made needless.)
#[test]
fn a_line_kept_long_by_geometry_turns_at_pace_not_flung() {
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
    turns_at_pace_not_flung(&equal_to_held, "equal to a held line");
    turns_at_pace_not_flung(&spoke, "spoke");
}

/// The Equal line of [`a_line_kept_equal_turns_at_pace_not_flung`] dragged out 25 to the left
/// and back, in forty frames each way.
fn out_and_back() -> (Vec<Frame>, bool) {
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
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let id = built.points[3];
    frames(&mut built, &[id], &[v(-25.0, 2.0), DVec2::ZERO], 40)
}

/// The stop doesn't hold for pairs (the owner's ruling 1 of 2026-12-01 on #344): a pair is
/// judged frame by frame against the last shape that went, and after a refused frame the next
/// frame that turns it at the pointer's pace goes. The Equal line dragged out past its start
/// and back ([`out_and_back`]): the frames that would fling it round are refused, then the drag
/// follows the pointer again (the turn at pace from the last shape that went) and the last
/// frame out goes, the line turned to the pointer; brought back, the drag follows again and
/// comes home. (The branch's first rule read any squeeze after a refused frame as flung: every
/// frame out after the first refused one was refused.)
#[test]
fn a_pair_follows_again_after_a_flung_turn() {
    let v = DVec2::new;
    let (run, committed) = out_and_back();
    let (out, back) = run.split_at(40);
    assert!(
        out.iter().any(|f| !f.went),
        "no frame out was refused: the case lost its flung turn"
    );
    let last = &out[39];
    assert!(
        last.went && close(last.at[3], v(-10.0, 0.0), 10.0),
        "the drag didn't follow again: the last frame out went {}, the end at {}",
        last.went,
        last.at[3]
    );
    let home = &back[39];
    assert!(
        committed && home.went && close(home.at[3], v(10.0, 0.0), 10.0),
        "the drag didn't come home: the end at {}",
        home.at[3]
    );
}

/// A frame that puts the whole part back where the drag found it goes, whatever pair it turns
/// against the last frame that went (`Editor::at_its_start`): the drag comes back to the shape
/// it began with rather than hold a pair the other way round. The home rule #526 gives a single
/// line on main (`turns_held_shape` exempts the same frames), kept for pairs as ruling 2 of
/// 2026-12-01 asks pairs to be judged as #526 judges single lines; a fling it lets through
/// lands the very shape the drag began with, never another. (Raised with the owner on #344:
/// ruling 2's flung turn is refused everywhere else.) The Equal line dragged out and back
/// ([`out_and_back`]): coming back, the frame at 10 left of the start (the pointer as far
/// past the start as the line is long) turns the line back round its start, its end 20 for 0.63
/// of pointer, a fling by pace, onto the very shape the drag began with: it goes, and no frame
/// back is refused. (Without it, the frames back are refused until the turn is at the pointer's
/// pace from the last shape that went, 5 further on.)
#[test]
fn a_frame_back_on_the_start_shape_goes() {
    let (run, committed) = out_and_back();
    let back = &run[40..];
    let refused = back.iter().filter(|f| !f.went).count();
    assert!(
        committed && refused == 0,
        "{refused} frames back were refused"
    );
    let home = back
        .iter()
        .position(|f| f.at[3].x > 0.0)
        .expect("the line never came back round");
    assert!(
        back[home].jump > TURNED_PACE * back[home].pace,
        "the case lost its fling home: {:.2} for {:.2}",
        back[home].jump,
        back[home].pace
    );
}

/// A line whose length the drawing leaves free is still squeezed at the pointer's pace, where
/// the solver's rank analysis would read its length as kept (second review of #344). The corpus
/// L section with its corner fixed: its thicknesses are Equal, and the analysis reads the inner
/// corner as fully defined (a freedom less than there is, #593), so a Distance on the short
/// leg's thickness adds nothing to its count. Dragging the thickness's outer corner down and
/// left squeezes the thickness through no length at the pointer's pace: the drag goes on with
/// the pointer, as on main, not stopped for the rest of the drag. (Since the owner's ruling 2 of
/// 2026-12-01 nothing asks whether a length is kept, and this guards against asking again.)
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

/// A line Q->R (points 2 and 3) parallel to a fixed line, R 0.41 left of Q, Q on a rod 10 long
/// from a fixed pivot (point 4) at the origin, 9.9 up, near the top of the rod's circle.
fn rod() -> Built {
    let v = DVec2::new;
    let y = 9.9;
    let q = (100.0f64 - y * y).sqrt();
    let sketch = Sketch {
        points: vec![
            v(-20.0, -20.0),
            v(20.0, -20.0),
            v(q, y),
            v(1.0, y),
            v(0.0, 0.0),
        ],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3), Curve::Line(4, 2)],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(4),
            Rel::Parallel(0, 1),
            Rel::Length(2),
        ],
    };
    Built::new(&sketch, Similarity::IDENTITY).unwrap()
}

/// Only a squeeze flung far past the pointer's pace stops the drag (the owner's ruling on
/// #344). Two cases:
/// - A lever about a fixed pivot, its short arm 1 long and its long arm 10 (two lines of kept
///   length held in line by a Parallel), swings a free line D->C, parallel to a fixed line, by
///   its end C. Dragging the short arm's end along, the frame that would squeeze D->C through
///   no length moves it many times the pointer's move: the drag stops with D->C the way round
///   it began. (D->C is a line the drag doesn't hold by an end, so `turns_held_shape` stops
///   this one too.)
/// - A line Q->R of the pair dragged by its end R, so that only the pair's own pace test can
///   stop it: Q->R parallel to a fixed line, R left of Q, Q on a rod 10 long from a fixed pivot,
///   near the top of the rod's circle. R dragged up 0.09 swings Q along the circle, 0.96 to the
///   left, past R: the frame turns Q->R round faster than `TURNED_PACE` times the pointer's
///   move, and is refused, in one frame or twenty.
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
        assert!(run.committed, "lever, {steps} steps: not committed");
        assert!(
            c.x > d.x,
            "lever, {steps} steps: D->C was flung round: D at {d}, C at {c}"
        );
        assert!(
            run.refused > 0,
            "lever, {steps} steps: no frame was refused"
        );
    }
    for steps in [1, 20] {
        let mut built = rod();
        let id = built.points[3];
        let (run, committed) = frames(&mut built, &[id], &[v(0.0, 0.09)], steps);
        let last = run.last().unwrap();
        let (q, r) = (last.at[2], last.at[3]);
        assert!(committed, "rod, {steps} steps: not committed");
        assert!(
            q.x > r.x,
            "rod, {steps} steps: Q->R was flung round: Q at {q}, R at {r}"
        );
        assert!(
            run.iter().any(|f| !f.went),
            "rod, {steps} steps: no frame was refused"
        );
    }
}

/// A frame tried again from the last frame's shape (`Editor::drag_from_last`) goes only where
/// it keeps both lines of the pair it turned as long as that shape had them (`kept_lengths`):
/// the pair swung round whole, not squeezed or stretched (ruling 3 of 2026-11-30 on #344, which
/// the rulings of 2026-12-01 keep as built). [`rod`]'s R dragged up 0.09 in twenty frames: Q
/// follows round the rod's circle, Q->R shortening, for ten frames; at the eleventh the solve
/// from the drag's start flings Q past R (refused), and the try from the last shape, which turns
/// no pair, squeezes Q->R from 0.047 to 0.004 in the one frame: refused too, so the drag stops
/// with Q->R as the tenth frame left it.
#[test]
fn a_retry_that_squeezes_its_pair_stops() {
    let mut built = rod();
    let id = built.points[3];
    let (run, committed) = frames(&mut built, &[id], &[DVec2::new(0.0, 0.09)], 20);
    assert!(committed, "not committed");
    let went = run.iter().take_while(|f| f.went).count();
    assert!(
        went == 10 && run[10..].iter().all(|f| !f.went),
        "the drag didn't stop at the eleventh frame: {went} frames went first"
    );
    let last = run.last().unwrap();
    let length = last.at[2].x - last.at[3].x;
    assert!(length > 0.04, "Q->R was squeezed to {length:.4}");
}

/// The corpus toggle clamp (`linkage-toggle`): link A from a fixed pivot to the knee, link B from
/// the knee to a slider on a fixed level guide, both 52 long, and a handle 51.4 long at a 55°
/// Angle to link A. Points: pivot 0, guide 1 and 2, knee 3, slider 4, handle's end 5; curves:
/// guide 0, link A 1, link B 2, handle 3.
fn toggle() -> Built {
    let v = DVec2::new;
    let sketch = Sketch {
        points: vec![
            v(0.0, 0.0),
            v(-10.0, 0.0),
            v(160.0, 0.0),
            v(48.0, 20.0),
            v(96.0, 0.0),
            v(59.019990043115484, 70.20477885079089),
        ],
        curves: vec![
            Curve::Line(1, 2),
            Curve::Line(0, 3),
            Curve::Line(3, 4),
            Curve::Line(3, 5),
        ],
        rels: vec![
            Rel::Fix(0),
            Rel::Fix(1),
            Rel::Fix(2),
            Rel::Length(1),
            Rel::Length(2),
            Rel::Length(3),
            Rel::OnCurve(4, 0),
        ],
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let angle = Constraint::Angle {
        a: built.curves[1],
        b: built.curves[3],
        degrees: 55.0,
    };
    built.ed.add_constraints("Angle", &[angle]).unwrap();
    built
}

/// A pair the drag turned at the pointer's pace, the pointer then coming back, turns back the
/// way it went out, not carried the turned way round all the way home (`Editor::turned_back`).
/// The toggle clamp ([`toggle`]) with link B moved up and right, 82 by 58 in 25 frames, past
/// the toggle's dead point, then back the same frames: going out, the frames past the dead point
/// are refused until the knee's turn through it is at the pointer's pace, and the handle's
/// Angle pair turns with it; coming back, the frames that would turn it back are refused until
/// that turn is at the pointer's pace too, and the clamp is back on its first shape before the
/// pointer is home: one frame short of home, where the first frame out left it. (The try from
/// the last frame's shape carried the turned clamp back to one frame short of home, 100 mm
/// from where the first frame out left it, and snapped home in the last frame.)
#[test]
fn a_pair_turned_at_pace_turns_back_on_the_way_home() {
    let v = DVec2::new;
    let mut built = toggle();
    let link = built.curves[2];
    let out = v(82.428075791997, 57.716760029677594);
    let (run, committed) = frames(&mut built, &[link], &[out, DVec2::ZERO], 25);
    let (going, coming) = run.split_at(25);
    let apart = |a: &[DVec2], b: &[DVec2]| {
        a.iter()
            .zip(b)
            .map(|(p, q)| p.distance(*q))
            .fold(0.0, f64::max)
    };
    assert!(
        going.iter().any(|f| !f.went) && going[24].went,
        "the case lost its turn at the pointer's pace going out"
    );
    let short = apart(&going[0].at, &coming[23].at);
    assert!(
        committed && coming[23].went && short < 1e-6,
        "one frame short of home, the clamp is {short:.1} from where the first frame out left it"
    );
}

/// The free line of the free-line pins: parallel to a fixed line, its length free, its start
/// fixed or not, its end (point 3) 10 from its start.
fn free_line(fixed_start: bool) -> Sketch {
    let v = DVec2::new;
    let mut rels = vec![Rel::Fix(0), Rel::Fix(1), Rel::Parallel(0, 1)];
    if fixed_start {
        rels.push(Rel::Fix(2));
    }
    Sketch {
        points: vec![v(0.0, -10.0), v(20.0, -10.0), v(0.0, 0.0), v(10.0, 0.0)],
        curves: vec![Curve::Line(0, 1), Curve::Line(2, 3)],
        rels,
    }
}

/// A free line parallel to a fixed one, its length free, dragged by its end past its start
/// goes through no length and points the other way (the owner's ruling 3 of 2026-12-01 on
/// #344, as the industry's sketchers do for a Parallel): the drag goes at the pointer's pace,
/// the start stays put, and the end follows the pointer past it. The start fixed or free.
/// (Rewritten from `a_free_line_dragged_past_its_start_stops_there`, written before the owner's
/// rulings, which asked the drag to stop with the end at the start.)
///
/// - The pointer along the line (its height unchanged), 0.1 to 30 past the start, in one, 20 or
///   80 frames: every frame goes, nothing moves faster than the pointer, and the end ends on
///   the pointer, the start where it was.
/// - The pointer half a millimetre above the line, 1 to 30 past the start, in one or 20 frames:
///   the drag ends with the end past the start, under the pointer (free, the start goes level
///   with the end, the Parallel keeping the line level). Nearer the start, or in finer frames,
///   the solve itself throws the end with the start fixed (see
///   [`a_free_line_dragged_past_its_start_never_jumps`]); those drags are left to #362.
/// - The start fixed, the pointer 2 mm above the line, 0.5 to 4.6 past the start, in one to 80
///   frames (review of #344): the end ends past the start, never left on the side it began,
///   and the start put. Where the end lands is left to
///   [`a_free_line_dragged_past_its_start_never_jumps`]: the solve puts it at |p|² / pₓ from
///   the start, 8 mm past the pointer with it 0.5 past the start, as on main, not on the
///   pointer as the ruling asks. The solve throws the end away from the pointer on the near
///   side as the pointer comes over the start (29 mm with it 0.025 short, 2 mm above), in a
///   frame that goes; the frame that squeezes the line back through on to the pointer's side,
///   judged against that thrown shape, is many times the pointer's move, and refused, left the
///   drag with the end on the wrong side, 29 mm from the pointer
///   (`Editor::squeezed_on_to_the_pointer` lets it go).
/// - The start free, the pointer 1, 2 or 5 mm above the line, 0.5 to 4.6 past the start, in 10
///   to 80 frames (review of #344): the last frame goes and the end ends on the pointer. Near
///   the start the solve from the start throws the start 7 to 18 mm the other way for a
///   millimetre of pointer or less, refused as flung; the try from the last frame's shape
///   squeezes the line on to the pointer at its pace, its length not kept
///   (`Editor::retried_at_pace` lets it go; main lets the throw go). Where the start ends is
///   not asserted: the solve moves it on ahead of the end in frames that turn no pair, up to 6
///   mm, as on main (see [`a_free_line_dragged_past_its_start_never_jumps`]).
#[test]
fn a_free_line_dragged_past_its_start_goes_through_it() {
    let v = DVec2::new;
    for fixed_start in [false, true] {
        let sketch = free_line(fixed_start);
        for steps in [1, 20, 80] {
            for dx in [-10.1, -10.5, -11.0, -14.6, -20.0, -40.0] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let (run, committed) = frames(&mut built, &[id], &[v(dx, 0.0)], steps);
                let what = format!("start fixed {fixed_start}, {steps} steps, along, {dx}");
                assert!(committed, "{what}: not committed");
                for (k, f) in run.iter().enumerate() {
                    assert!(
                        f.went && f.jump <= f.pace + 1e-9,
                        "{what}: frame {} went {} and moved a point {:.2} for {:.2} of pointer",
                        k + 1,
                        f.went,
                        f.jump,
                        f.pace
                    );
                }
                let last = run.last().unwrap();
                let (start, end) = (last.at[2], last.at[3]);
                assert!(
                    start.length() < 1e-9 && end.distance(v(10.0 + dx, 0.0)) < 1e-6,
                    "{what}: the end didn't follow the pointer past the start: start {start}, end {end}"
                );
            }
        }
        for steps in [1, 20] {
            for dx in [-11.0, -14.6, -20.0, -40.0] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let (run, committed) = frames(&mut built, &[id], &[v(dx, 0.5)], steps);
                let last = run.last().unwrap();
                let (start, end) = (last.at[2], last.at[3]);
                let what = format!("start fixed {fixed_start}, {steps} steps, above, {dx}");
                assert!(committed && last.went, "{what}: the last frame didn't go");
                assert!(
                    start.x.abs() < 0.5 && (!fixed_start || start.length() < 1e-9),
                    "{what}: the start didn't stay put: {start}"
                );
                assert!(
                    end.x < start.x && (end.x - (10.0 + dx)).abs() < 0.5,
                    "{what}: the end didn't follow the pointer past the start: start {start}, end {end}"
                );
            }
        }
        for steps in [1, 10, 20, 40, 80].into_iter().filter(|_| fixed_start) {
            for dx in [-10.5, -11.0, -12.0, -14.6] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let (run, committed) = frames(&mut built, &[id], &[v(dx, 2.0)], steps);
                let last = run.last().unwrap();
                let (start, end) = (last.at[2], last.at[3]);
                let what = format!("start fixed {fixed_start}, {steps} steps, 2 above, {dx}");
                assert!(committed, "{what}: not committed");
                assert!(
                    start.length() < 1e-9 && end.x < start.x,
                    "{what}: the end was left on the wrong side of the start: start {start}, end {end}"
                );
            }
        }
        for h in [1.0, 2.0, 5.0].into_iter().filter(|_| !fixed_start) {
            for steps in [10, 20, 40, 80] {
                for dx in [-10.5, -11.0, -12.0, -14.6] {
                    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                    let id = built.points[3];
                    let (run, committed) = frames(&mut built, &[id], &[v(dx, h)], steps);
                    let last = run.last().unwrap();
                    let end = last.at[3];
                    let what = format!("start free, {steps} steps, {h} above, {dx}");
                    assert!(committed && last.went, "{what}: the last frame didn't go");
                    assert!(
                        end.distance(v(10.0 + dx, h)) < 1e-6,
                        "{what}: the end didn't follow the pointer: end {end}"
                    );
                }
            }
        }
    }
}

/// An end that follows the pointer exactly throws nothing (`HeldPair::thrown`, the gate of
/// `Editor::squeezed_on_to_the_pointer`; review of #344): the free line's end dragged along
/// its own line, start fixed or free, 0.1 to 40 past the start in 1 to 300 frames, moves by
/// the pointer's move every frame, so no frame is marked as having thrown the pair, whatever
/// the round-off of where the end lands. Compared with no margin, the end landing on the
/// pointer marked a frame thrown in 267 of 1990 such checks, and so decided by the last bit
/// whether the next frame's squeeze went.
#[test]
fn an_end_on_the_pointer_throws_nothing() {
    let v = DVec2::new;
    for fixed_start in [false, true] {
        let sketch = free_line(fixed_start);
        for steps in [1u32, 3, 7, 20, 80, 300] {
            for dx in [-10.1, -10.5, -11.0, -14.6, -20.0, -40.0, 3.3, 0.7] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let dragged: Vec<Param> = Param::point(id).into_iter().collect();
                built.ed.doc.begin();
                let mut applied = DVec2::ZERO;
                for k in 1..=steps {
                    let target = v(dx, 0.0) * (f64::from(k) / f64::from(steps));
                    assert!(built.ed.drag(&[id], target - applied, &dragged));
                    applied = target;
                    let thrown = built.ed.drag_pairs_thrown();
                    assert!(
                        thrown.iter().all(|t| !t),
                        "start fixed {fixed_start}, {steps} steps, {dx}: frame {k} marked thrown {thrown:?}"
                    );
                }
                built.ed.commit("Move");
            }
        }
    }
}

/// The free line of [`a_free_line_dragged_past_its_start_goes_through_it`], the pointer half a
/// millimetre or 2 mm above the line, from 0.1 to 30 past the start, in 20 or 80 frames: no
/// frame that goes moves anything faster than the pointer, and the drag ends with the end past
/// the start, under the pointer (the owner's ruling 3 of 2026-12-01 on #344). Frames may be
/// refused.
///
/// The solve itself throws a point, in frames that go and turn no pair, so no rule of #344
/// judges them:
/// - With the start fixed the line can't reach the pointer's height, and the solve puts the end
///   where the line through the pointer square to the ray from the start meets the line's own
///   line (|p|² / pₓ from the start: its minimum-change step from the pointer), which runs away
///   as the pointer passes over the start: 8 mm past the pointer with it 0.5 past the start and
///   2 mm above. The live pin holds the drag only to the side of the start.
/// - With the start free, the solve moves the start too: by a little more than the pointer in
///   a frame near the start (0.62 for 0.53 of pointer, half a millimetre above), and, 2 mm
///   above and 20 past, by 31 mm, leaving the line its first way round, 21 long.
///
/// #362's point-motion check is to refuse such frames. As built on `claude/hunt-362` it judges
/// only the points the drag doesn't drag (the free start's throw, not the fixed start's thrown
/// end), and whether the drag then reaches the pointer past the start is not yet known.
#[test]
#[ignore = "known failure: waits on #362 (ruling 3 of 2026-12-01 on #344: the solve throws the dragged end past the pointer with the start fixed, and the start with it free, in frames that turn no pair; #362's point check, which as built judges only undragged points, is to refuse the throws)"]
fn a_free_line_dragged_past_its_start_never_jumps() {
    let v = DVec2::new;
    for fixed_start in [false, true] {
        let sketch = free_line(fixed_start);
        for (h, steps) in [0.5, 2.0].into_iter().flat_map(|h| [(h, 20), (h, 80)]) {
            for dx in [-10.1, -10.5, -11.0, -14.6, -20.0, -40.0] {
                let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
                let id = built.points[3];
                let (run, committed) = frames(&mut built, &[id], &[v(dx, h)], steps);
                let what = format!("start fixed {fixed_start}, {h} above, {steps} steps, {dx}");
                assert!(committed, "{what}: not committed");
                for (k, f) in run.iter().enumerate().filter(|(_, f)| f.went) {
                    assert!(
                        f.jump <= f.pace + 1e-9,
                        "{what}: frame {} moved a point {:.2} for {:.2} of pointer",
                        k + 1,
                        f.jump,
                        f.pace
                    );
                }
                let last = run.last().unwrap();
                let (start, end) = (last.at[2], last.at[3]);
                assert!(
                    end.x < start.x && (end.x - (10.0 + dx)).abs() < 0.5,
                    "{what}: the end didn't follow the pointer past the start: start {start}, end {end}"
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

/// `free_move_is_accepted_heavy` seed 12 as shrunk: a move of curves in a part nothing pins,
/// where the minimum-change solve reaches the pointer only by turning a Perpendicular pair
/// round, by a move of 14 down. Built with the drawing.
fn free_part() -> (Built, Vec<EntityId>, DVec2) {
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
    let built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let ids = pick.ids(&built);
    (built, ids, offset)
}

/// Guard: a move of curves in a part nothing pins goes, and may turn its pair to reach the
/// pointer (the owner's ruling 5 of 2026-12-01 on #344: the free-part exemption stands; no
/// sketcher was found moving the rest of a part to keep a pair's way round). The case
/// ([`free_part`]) in one to forty frames: no frame refused, every frame going. (Was the ignored
/// pin `a_free_part_moved_by_a_curve_keeps_its_pairs`, which asked for a third way that kept the
/// pair; ruling 5 ended that search.)
#[test]
fn a_free_part_moved_by_a_curve_goes() {
    assert!(
        !pair_turns(&free_part().0).is_empty(),
        "the case has no pair"
    );
    for steps in [1, 2, 8, 40] {
        let (mut built, ids, offset) = free_part();
        let (run, committed) = frames(&mut built, &ids, &[offset], steps);
        let refused = run.iter().filter(|f| !f.went).count();
        assert!(
            committed && refused == 0,
            "{steps} steps: the free move was refused ({refused} of {steps} frames)"
        );
    }
}

/// The free move of [`a_free_part_moved_by_a_curve_goes`] moves nothing faster than the pointer
/// (the owner's ruling 5 of 2026-12-01 on #344). The frame that turns the pair moves a point by
/// a fixed amount, 23 mm whatever the frame: 1.6 times the pointer in one frame, 80 times in
/// forty. A point check that refused that frame (#362) would leave this pin failing on its
/// `went` and break the guard, which asks for no refused frame: both halves of ruling 5 hold
/// only if the move reaches the pointer without that turn.
#[test]
#[ignore = "known failure: blocked on an owner ruling, not only #362 (ruling 5 of 2026-12-01 on #344 asks for no refused frames and that nothing move faster than the pointer; the frame that turns the pair moves a point 23 mm however small the frame, so #362's point check refusing it would break a_free_part_moved_by_a_curve_goes: this passes only once the move reaches the pointer without that turn)"]
fn a_free_part_moved_by_a_curve_never_jumps() {
    for steps in [1, 2, 8, 40] {
        let (mut built, ids, offset) = free_part();
        let (run, committed) = frames(&mut built, &ids, &[offset], steps);
        assert!(committed, "{steps} steps: not committed");
        for (k, f) in run.iter().enumerate() {
            assert!(
                f.went && f.jump <= f.pace + 1e-9,
                "{steps} steps: frame {} went {} and moved a point {:.2} for {:.2} of pointer",
                k + 1,
                f.went,
                f.jump,
                f.pace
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
