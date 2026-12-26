//! Angles about a point (#805) through drags: arms round one corner, which must all go wherever
//! one is taken, and one angle more on the random sketches, which must hold or refuse whole.

use super::*;

/// Arms round one corner: how long each is, how far round from the one before, whether it is a
/// line, and an angle from each to the next.
#[derive(Clone, Debug)]
struct Fan {
    arms: Vec<(f64, f64, bool)>,
    fixed: bool,
}

fn fan() -> impl Strategy<Value = Fan> {
    let arm = (5.0..60.0, 5.0..355.0, any::<bool>());
    (prop::collection::vec(arm, 2..5), any::<bool>()).prop_map(|(arms, fixed)| Fan { arms, fixed })
}

/// Arm `which` taken in a straight line to `to` (how far round, how far out): it goes all the way,
/// every frame of it, the others go round with it at their lengths, and every angle holds.
fn fan_goes(fan: &Fan, which: usize, to: (f64, f64), steps: u32) -> Result<(), TestCaseError> {
    let corner = DVec2::new(12.0, -7.0);
    let mut ed = Editor::default();
    ed.doc.begin();
    let at = ed.doc.add_point(corner);
    if fan.fixed {
        let fix = Constraint::Fix {
            point: at,
            at: corner,
        };
        ed.doc.add_constraint(fix).unwrap();
    }
    let mut ends: Vec<EntityId> = Vec::new();
    let mut turned = 0.0;
    for &(long, round, line) in &fan.arms {
        turned += round;
        let p = corner + DVec2::from_angle(f64::to_radians(turned)) * long;
        let p = ed.doc.add_point(p);
        if line {
            ed.doc.add_line(at, p).unwrap();
        }
        if let Some(&a) = ends.last() {
            let angle = Constraint::PointAngle {
                at,
                a,
                b: p,
                degrees: round,
            };
            ed.doc.add_constraint(angle).unwrap();
        }
        ends.push(p);
    }
    prop_assert!(ed.commit("Fan"));
    let place = |ed: &Editor, p| ed.doc.point(p).unwrap();
    let p = ends[which % ends.len()];
    let from = place(&ed, p);
    let target = corner + DVec2::from_angle(to.0.to_radians()) * to.1;
    // (Taken over the corner itself, an arm has no way to point.)
    let way = target - from;
    let along = ((corner - from).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
    if (from + way * along).distance(corner) < 0.5 {
        return Ok(());
    }
    ed.doc.begin();
    for k in 1..=steps {
        let next = from.lerp(target, f64::from(k) / f64::from(steps));
        let went = ed.drag(&[p], next - place(&ed, p), &Param::point(p));
        prop_assert!(went, "refused at step {k}");
        prop_assert!(
            broken(&ed.doc, None).is_none(),
            "step {k}: {:?}",
            broken(&ed.doc, None)
        );
    }
    prop_assert!(ed.commit("Drag"));
    prop_assert!(broken(&ed.doc, None).is_none());
    prop_assert!(
        place(&ed, p).distance(target) < 1e-6,
        "ended at {}",
        place(&ed, p)
    );
    prop_assert!(place(&ed, at).distance(corner) < 1e-6, "the corner went");
    for (&end, &(long, ..)) in ends.iter().zip(&fan.arms).filter(|(e, _)| **e != p) {
        let now = place(&ed, end).distance(corner);
        prop_assert!(
            (now - long).abs() < 1e-3 * long,
            "an arm of {long} is {now}"
        );
    }
    Ok(())
}

/// What is on the side that isn't taken: it is fixed, a third line joins it to the one taken, or
/// a line from it ends at a fixed point, at its length.
#[derive(Clone, Copy, Debug)]
enum On {
    Fixed,
    Third,
    Bar,
    /// A second angle ties it to a third side, which is fixed.
    Chain,
    /// The line along it is parallel to a fixed one.
    Pointed,
    /// It is fixed, and what is dragged is a point made Coincident with the side's.
    Merged,
}

/// A side taken where the other can't just go round with it (review of #932): whatever goes meets
/// the angle, and neither side is ever shut by the corner coming to its point. How many frames
/// were refused, and how many times as far as the pointer anything else went in one.
fn held_side(
    degrees: f64,
    long: [f64; 2],
    on: On,
    lines: bool,
    to: (f64, f64),
    steps: u32,
    drag_corner: bool,
) -> Result<(u32, f64), TestCaseError> {
    let corner = DVec2::new(100.0, 50.0);
    let mut ed = Editor::default();
    ed.doc.begin();
    let at = ed.doc.add_point(corner);
    let ends = [0.0, degrees].map(f64::to_radians).map(DVec2::from_angle);
    let [a, b] = [0, 1].map(|k| ed.doc.add_point(corner + ends[k] * long[k]));
    let place = |ed: &Editor, p| ed.doc.point(p).unwrap();
    if lines {
        ed.doc.add_line(at, a).unwrap();
        if !matches!(on, On::Pointed) {
            ed.doc.add_line(at, b).unwrap();
        }
    }
    let grip = match on {
        On::Merged => ed.doc.add_point(place(&ed, a)),
        _ => a,
    };
    let hold = |ed: &mut Editor, point| {
        let at = place(ed, point);
        ed.doc
            .add_constraint(Constraint::Fix { point, at })
            .unwrap();
    };
    match on {
        On::Fixed => hold(&mut ed, b),
        On::Merged => {
            hold(&mut ed, b);
            let merged = Constraint::Coincident { a: grip, b: a };
            ed.doc.add_constraint(merged).unwrap();
        }
        On::Chain => {
            let way = DVec2::from_angle((degrees + 70.0).to_radians());
            let far = ed.doc.add_point(corner + way * 25.0);
            hold(&mut ed, far);
            let angle = Constraint::PointAngle {
                at,
                a: b,
                b: far,
                degrees: 70.0,
            };
            ed.doc.add_constraint(angle).unwrap();
        }
        On::Pointed => {
            let way = ends[1] * 20.0;
            let [p, q] = [DVec2::ZERO, way].map(|d| ed.doc.add_point(DVec2::new(300.0, 0.0) + d));
            for p in [p, q] {
                hold(&mut ed, p);
            }
            let far = ed.doc.add_line(p, q).unwrap();
            let side = ed.doc.add_line(at, b).unwrap();
            let same = Constraint::Parallel { a: side, b: far };
            ed.doc.add_constraint(same).unwrap();
        }
        On::Third => {
            ed.doc.add_line(a, b).unwrap();
        }
        On::Bar => {
            let foot = ed.doc.add_point(place(&ed, b) + DVec2::new(15.0, 40.0));
            ed.doc.add_line(b, foot).unwrap();
            hold(&mut ed, foot);
            let value = place(&ed, b).distance(place(&ed, foot));
            let bar = Constraint::Distance {
                a: b,
                b: foot,
                value,
            };
            ed.doc.add_constraint(bar).unwrap();
        }
    }
    let angle = Constraint::PointAngle { at, a, b, degrees };
    ed.doc.add_constraint(angle).unwrap();
    prop_assert!(ed.commit("Hinge"));
    let taken = if drag_corner { at } else { grip };
    let from = place(&ed, taken);
    let mut jump: f64 = 0.0;
    let target = corner + DVec2::from_angle(to.0.to_radians()) * to.1;
    let mut refused = 0;
    ed.doc.begin();
    for k in 1..=steps {
        let next = from.lerp(target, f64::from(k) / f64::from(steps));
        let by = next - place(&ed, taken);
        let was = [at, a, b].map(|p| place(&ed, p));
        refused += u32::from(!ed.drag(&[taken], by, &Param::point(taken)));
        for (p, was) in [at, a, b]
            .into_iter()
            .zip(was)
            .filter(|(p, _)| *p != taken && (*p != a || drag_corner))
        {
            jump = jump.max(place(&ed, p).distance(was) / by.length().max(1e-9));
        }
        prop_assert!(
            broken(&ed.doc, None).is_none(),
            "step {k}: {:?}",
            broken(&ed.doc, None)
        );
        for (p, long) in [a, b].into_iter().zip(long) {
            let (p, c) = (place(&ed, p), place(&ed, at));
            // (But by the pointer, on the corner where it stays.)
            let shut = p.distance(c) < 0.9e-3 * long && c.distance(corner) > p.distance(c);
            prop_assert!(
                drag_corner || !shut,
                "step {k}: a side of {long} is {}",
                p.distance(c)
            );
        }
    }
    ed.commit("Drag");
    let now = drift_solver::measure(&ed.doc, &angle).unwrap();
    let off = (now - degrees).rem_euclid(360.0);
    prop_assert!(off.min(360.0 - off) < 1e-4, "{now} for {degrees}");
    Ok((refused, jump))
}

fn on() -> impl Strategy<Value = On> {
    prop_oneof![
        Just(On::Fixed),
        Just(On::Third),
        Just(On::Bar),
        Just(On::Chain),
        Just(On::Pointed),
        Just(On::Merged),
    ]
}

property!(a_side_is_never_shut, a_side_is_never_shut_heavy,
    (degrees in 5.0..355.0, long in [10.0f64..60.0, 10.0f64..60.0], on in on(), lines in any::<bool>(),
        to in (0.0..360.0, 5.0..90.0), steps in 1u32..=30)
        => held_side(degrees, long, on, lines, to, steps, false).map(|_| ()));

/// How many frames of such drags are refused: printed, for comparing builds.
#[test]
#[ignore = "measure: run with --ignored --nocapture"]
fn held_side_refusals() {
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let case = (
        5.0f64..355.0,
        [10.0f64..60.0, 10.0f64..60.0],
        on(),
        any::<bool>(),
    );
    let case = (case, (0.0..360.0, 5.0..90.0));
    let mut by: std::collections::BTreeMap<String, [u32; 5]> = Default::default();
    for k in 0..1500 {
        let ((degrees, long, on, lines), to) = case.new_tree(&mut runner).unwrap().current();
        let corner = k % 3 == 0;
        let n = by
            .entry(format!("{on:?} lines {lines} corner {corner}"))
            .or_default();
        n[0] += 60;
        match held_side(degrees, long, on, lines, to, 60, corner) {
            Ok((refused, jump)) => {
                n[1] += refused;
                n[3] += u32::from(jump > 10.0);
                n[4] += u32::from(jump > 25.0);
            }
            Err(_) => n[2] += 1,
        }
    }
    println!("frames, refused, drags gone wrong, past 10 times the pointer, past 25:");
    for (of, n) in by {
        println!("{of}: {n:?}");
    }
}

/// An angle between three points of a random sketch, as drawn, through a drag of it: every frame
/// that goes meets it with the rest, one that can't changes nothing ([`drag`] checks both).
fn holds_on_a_sketch(
    plan: &Plan,
    points: [usize; 3],
    pick: &Pick,
    offset: DVec2,
    steps: u32,
) -> Result<(), TestCaseError> {
    let Some(sketch) = plan.sketch() else {
        return Ok(());
    };
    let mut built = Built::new(&sketch, Similarity::IDENTITY).unwrap();
    let [at, a, b] = points.map(|k| built.points[k % built.points.len()]);
    let c = Constraint::PointAngle {
        at,
        a,
        b,
        degrees: 0.0,
    };
    if at == a || at == b || a == b {
        return Ok(());
    }
    let Some(degrees) = drift_solver::measure(&built.ed.doc, &c) else {
        return Ok(());
    };
    // (Refused where the sketch holds it already.)
    if (built.ed.add_constraints("Angle", &[c.with_value(degrees)])).is_err() {
        return Ok(());
    }
    let ids = pick.ids(&built);
    drag(&mut built, &ids, offset, steps)?;
    Ok(())
}

type Taken = ([usize; 3], (f64, f64));

fn taken() -> impl Strategy<Value = Taken> {
    (any::<[u8; 3]>(), (0.0..360.0, 5.0..60.0)).prop_map(|(p, to)| (p.map(usize::from), to))
}

fn holds(
    fan: &Fan,
    plan: &Plan,
    (points, to): Taken,
    pick: &Pick,
    offset: DVec2,
    steps: u32,
) -> Result<(), TestCaseError> {
    fan_goes(fan, points[0], to, steps)?;
    holds_on_a_sketch(plan, points, pick, offset, steps)
}

property!(a_point_angle_holds_through_drags, a_point_angle_holds_through_drags_heavy,
    (fan in fan(), plan in plan(true), taken in taken(), pick in pick(), offset in offset(20.0),
        steps in 1u32..=20)
        => holds(&fan, &plan, taken, &pick, offset, steps));
