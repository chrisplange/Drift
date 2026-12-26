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
