use std::f64::consts::{FRAC_PI_2, PI};

use super::*;

const TOL: f64 = 1e-3;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Curves under construction: ends at exactly the same place share a point, as a drawing's
/// do; `apart` gives an end a point of its own.
#[derive(Default)]
struct Sketch {
    curves: Vec<Curve>,
    points: Vec<DVec2>,
    apart: bool,
}

impl Sketch {
    fn point(&mut self, at: DVec2) -> EntityId {
        let found = self.points.iter().position(|p| *p == at);
        let i = match found.filter(|_| !self.apart) {
            Some(i) => i,
            None => {
                self.points.push(at);
                self.points.len() - 1
            }
        };
        EntityId(1000 + i as u32)
    }

    fn add(&mut self, shape: Shape) -> EntityId {
        let ends = end_points(&shape).map(|[a, b]| [self.point(a), self.point(b)]);
        let id = EntityId(self.curves.len() as u32);
        self.curves.push(Curve {
            id,
            shape,
            ends,
            class: 0,
            held: false,
        });
        id
    }

    fn line(&mut self, a: DVec2, b: DVec2) -> EntityId {
        self.add(Shape::Line { a, b })
    }

    fn arc(&mut self, center: DVec2, radius: f64, start: f64, sweep: f64) -> EntityId {
        self.add(Shape::Arc {
            center,
            radius,
            start,
            sweep,
        })
    }

    /// Segments along an arc, from its start.
    fn segments(
        &mut self,
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
        n: usize,
    ) -> Vec<EntityId> {
        let at = |k: usize| {
            // (The last corner of a whole turn is the first, to the bit.)
            let k = if sweep.abs() >= TAU { k % n } else { k };
            center + DVec2::from_angle(start + sweep * k as f64 / n as f64) * radius
        };
        (0..n).map(|k| self.line(at(k), at(k + 1))).collect()
    }

    fn plan(&self) -> Plan {
        plan(&self.curves, &HashSet::new(), &Options::new(TOL))
    }

    fn only(&self, pass: Pass) -> Plan {
        plan(
            &self.curves,
            &HashSet::new(),
            &Options::none(TOL).with(pass, true),
        )
    }

    /// The shapes left once `plan` is carried out, by curve.
    fn after(&self, plan: &Plan) -> Vec<(EntityId, Shape)> {
        let mut left: Vec<(EntityId, Shape)> =
            self.curves.iter().map(|c| (c.id, c.shape)).collect();
        for c in &plan.changes {
            left.retain(|(id, _)| !c.removed.contains(id));
            if let (Some(keep), Some(b)) = (c.keep, c.becomes) {
                for l in left.iter_mut().filter(|(id, _)| *id == keep) {
                    l.1 = b.shape;
                }
            }
        }
        left
    }
}

fn line_of(shape: Shape) -> (DVec2, DVec2) {
    match shape {
        Shape::Line { a, b } => (a, b),
        other => panic!("not a line: {other:?}"),
    }
}

#[test]
fn clean_geometry_is_left_alone() {
    let mut s = Sketch::default();
    // A rectangle, a diagonal across it, a circle and an arc.
    let c = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 20.0), v(0.0, 20.0)];
    for k in 0..4 {
        s.line(c[k], c[(k + 1) % 4]);
    }
    s.line(c[0], c[2]);
    s.add(Shape::Circle {
        center: v(10.0, 10.0),
        radius: 3.0,
    });
    s.arc(v(60.0, 0.0), 5.0, 0.0, FRAC_PI_2);
    // An octagon is a polygon that was meant, not a circle.
    s.segments(v(100.0, 0.0), 10.0, 0.0, TAU, 8);
    assert_eq!(s.plan(), Plan::default());
}

#[test]
fn curves_with_no_length_go() {
    let mut s = Sketch::default();
    let stub = s.line(v(0.0, 0.0), v(0.0004, 0.0));
    let real = s.line(v(0.0, 0.0), v(10.0, 0.0));
    let dot = s.add(Shape::Circle {
        center: v(5.0, 5.0),
        radius: 0.0002,
    });
    let p = s.only(Pass::Degenerate);
    let gone: Vec<EntityId> = p.changes.iter().flat_map(|c| c.removed.clone()).collect();
    assert_eq!(gone, vec![stub, dot]);
    assert!(!gone.contains(&real));
    assert!(p.moved() <= TOL);
}

#[test]
fn a_curve_drawn_twice_comes_out_once() {
    let mut s = Sketch {
        apart: true,
        ..Default::default()
    };
    let first = s.line(v(0.0, 0.0), v(10.0, 0.0));
    // Again, the other way and a hair off.
    let again = s.line(v(10.0, 0.0002), v(0.0, -0.0002));
    let arc = s.arc(v(0.0, 0.0), 5.0, 0.0, 1.0);
    let arc_again = s.arc(v(0.0, 0.0001), 5.0, 0.0, 1.0);
    // The other part of the same circle is not the same arc.
    s.arc(v(0.0, 0.0), 5.0, 1.0, TAU - 1.0);
    let c = s.add(Shape::Circle {
        center: v(20.0, 0.0),
        radius: 2.0,
    });
    let c_again = s.add(Shape::Circle {
        center: v(20.0, 0.0),
        radius: 2.0,
    });
    // A circle 0.01 larger is another circle.
    s.add(Shape::Circle {
        center: v(20.0, 0.0),
        radius: 2.01,
    });
    let p = s.only(Pass::Duplicates);
    let pairs: Vec<(EntityId, Option<EntityId>)> =
        p.changes.iter().map(|c| (c.removed[0], c.keep)).collect();
    assert_eq!(
        pairs,
        vec![
            (again, Some(first)),
            (arc_again, Some(arc)),
            (c_again, Some(c))
        ]
    );
    assert!(p.moved() <= TOL);
}

#[test]
fn a_duplicate_of_another_class_or_of_a_held_curve() {
    let mut s = Sketch::default();
    let a = s.line(v(0.0, 0.0), v(10.0, 0.0));
    let b = s.line(v(0.0, 0.0), v(10.0, 0.0));
    s.curves[b.0 as usize].class = 1;
    assert!(s.plan().changes.is_empty(), "another class stays");
    s.curves[b.0 as usize].class = 0;
    // The later one is held: it stays and the earlier goes.
    s.curves[b.0 as usize].held = true;
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    assert_eq!(p.changes[0].removed, vec![a]);
    assert_eq!(p.changes[0].keep, Some(b));
    // Both held: nothing.
    s.curves[a.0 as usize].held = true;
    assert!(s.plan().is_empty());
}

#[test]
fn lines_that_overlap_become_one() {
    let mut s = Sketch::default();
    let long = s.line(v(0.0, 0.0), v(10.0, 0.0));
    let part = s.line(v(6.0, 0.0), v(14.0, 0.0002));
    let inside = s.line(v(2.0, 0.0), v(3.0, 0.0));
    // Parallel but 0.01 off: another line.
    let beside = s.line(v(0.0, 0.01), v(10.0, 0.01));
    // Along it but apart: another line.
    let apart = s.line(v(20.0, 0.0), v(30.0, 0.0));
    let p = s.only(Pass::Overlaps);
    assert_eq!(p.changes.len(), 1);
    let c = &p.changes[0];
    assert_eq!(c.pass, Pass::Overlaps);
    assert_eq!(c.keep, Some(long));
    let mut removed = c.removed.clone();
    removed.sort();
    assert_eq!(removed, vec![part, inside]);
    assert!(c.moved <= TOL);
    let left = s.after(&p);
    assert_eq!(left.len(), 3);
    // It runs between the ends that were drawn: nothing is put anywhere new.
    assert_eq!(line_of(left[0].1), (v(0.0, 0.0), v(14.0, 0.0002)));
    assert!(left.iter().any(|(id, _)| *id == beside));
    assert!(left.iter().any(|(id, _)| *id == apart));
}

#[test]
fn lines_end_to_end_become_one_and_dashes_stay() {
    let mut s = Sketch::default();
    // A wall side drawn in four pieces, one of them backwards, with a cross wall ending at
    // one of the joints.
    let a = s.line(v(0.0, 0.0), v(3.0, 0.0));
    let b = s.line(v(5.0, 0.0), v(3.0, 0.0));
    let c = s.line(v(5.0, 0.0), v(9.0, 0.0));
    let d = s.line(v(9.0, 0.0), v(10.0, 0.0));
    let cross = s.line(v(5.0, 0.0), v(5.0, 8.0));
    // Dashes along the same line, apart: they stay dashes.
    let dash1 = s.line(v(20.0, 0.0), v(21.0, 0.0));
    let dash2 = s.line(v(22.0, 0.0), v(23.0, 0.0));
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    let ch = &p.changes[0];
    assert_eq!(ch.pass, Pass::Join);
    // (The longest piece is the one kept.)
    assert_eq!(ch.keep, Some(c));
    let mut removed = ch.removed.clone();
    removed.sort();
    assert_eq!(removed, vec![a, b, d]);
    assert_eq!(ch.moved, 0.0);
    let left = s.after(&p);
    let ids: Vec<EntityId> = left.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![c, cross, dash1, dash2]);
    assert_eq!(line_of(left[0].1), (v(0.0, 0.0), v(10.0, 0.0)));
    // With joining off they stay as drawn.
    assert!(
        plan(
            &s.curves,
            &HashSet::new(),
            &Options::new(TOL).with(Pass::Join, false)
        )
        .is_empty(),
        "nothing else is wrong with them"
    );
}

#[test]
fn a_corner_is_not_straightened() {
    let mut s = Sketch::default();
    // Two lines that meet at an angle of a tenth of a degree.
    s.line(v(0.0, 0.0), v(10.0, 0.0));
    s.line(v(10.0, 0.0), v(20.0, 0.0175));
    assert!(s.plan().is_empty());
}

#[test]
fn segments_round_a_circle_become_a_circle() {
    let mut s = Sketch::default();
    let segs = s.segments(v(50.0, -20.0), 12.5, 0.3, TAU, 32);
    // Something else on the page.
    let other = s.line(v(0.0, 0.0), v(1.0, 5.0));
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    let c = &p.changes[0];
    assert_eq!(c.pass, Pass::Arcs);
    assert_eq!(c.removed.len(), 31);
    assert!(!c.removed.contains(&other));
    assert!(segs.contains(&c.keep.unwrap()));
    let Some(Becomes {
        shape: Shape::Circle { center, radius },
        ends: None,
    }) = c.becomes
    else {
        panic!("not a circle: {:?}", c.becomes);
    };
    assert!(center.distance(v(50.0, -20.0)) < 1e-9);
    assert!((radius - 12.5).abs() < 1e-9);
    assert!(c.moved < 1e-9);
    // The circle stands off the middle of each chord by what the chords cut off.
    let cut = 12.5 * (1.0 - (PI / 32.0).cos());
    assert!((c.sag - cut).abs() < 1e-9);
    assert_eq!(p.made(Pass::Arcs), 1);
    assert_eq!(p.removed(Pass::Arcs), 31);
}

#[test]
fn segments_round_part_of_a_circle_become_an_arc_between_their_ends() {
    for clockwise in [false, true] {
        let mut s = Sketch::default();
        let (start, sweep) = if clockwise { (2.0, -1.9) } else { (0.1, 1.9) };
        let center = v(-3.0, 7.0);
        // A straight line into the arc and another out of it.
        let first = center + DVec2::from_angle(start) * 40.0;
        let last = center + DVec2::from_angle(start + sweep) * 40.0;
        let lead_in = s.line(first + v(30.0, 3.0), first);
        let segs = s.segments(center, 40.0, start, sweep, 24);
        let lead_out = s.line(last, last + v(-11.0, 30.0));
        let p = s.plan();
        assert_eq!(p.changes.len(), 1, "clockwise {clockwise}");
        let c = &p.changes[0];
        assert_eq!(c.removed.len(), 23);
        assert_eq!(c.keep, Some(segs[0]));
        let Some(Becomes {
            shape:
                Shape::Arc {
                    center: c0,
                    radius,
                    start: a0,
                    sweep: w,
                },
            ends: Some(ends),
        }) = c.becomes
        else {
            panic!("not an arc: {:?}", c.becomes);
        };
        assert!(c0.distance(center) < 1e-9);
        assert!((radius - 40.0).abs() < 1e-9);
        assert!((w - 1.9).abs() < 1e-9);
        // Counter-clockwise from its start, which is the end of the run it comes to first
        // going that way round.
        let from = c0 + DVec2::from_angle(a0) * radius;
        let to = c0 + DVec2::from_angle(a0 + w) * radius;
        let (want_from, want_to) = if clockwise {
            (last, first)
        } else {
            (first, last)
        };
        assert!(from.distance(want_from) < 1e-9 && to.distance(want_to) < 1e-9);
        // It ends at the points the lines into and out of it end at.
        let point_of = |id: EntityId, end: usize| s.curves[id.0 as usize].ends.unwrap()[end];
        let (in_pt, out_pt) = (point_of(lead_in, 1), point_of(lead_out, 0));
        assert_eq!(
            ends,
            if clockwise {
                [out_pt, in_pt]
            } else {
                [in_pt, out_pt]
            }
        );
    }
}

#[test]
fn a_slot_drawn_in_segments_becomes_two_lines_and_two_arcs() {
    let mut s = Sketch::default();
    // Its top side is in three pieces; each end is a half circle in 16.
    s.line(v(0.0, 5.0), v(-10.0, 5.0));
    s.line(v(10.0, 5.0), v(0.0, 5.0));
    s.line(v(20.0, 5.0), v(10.0, 5.0));
    s.segments(v(-10.0, 0.0), 5.0, FRAC_PI_2, PI, 16);
    s.line(v(-10.0, -5.0), v(20.0, -5.0));
    s.segments(v(20.0, 0.0), 5.0, -FRAC_PI_2, PI, 16);
    let p = s.plan();
    let left = s.after(&p);
    let lines = left
        .iter()
        .filter(|(_, s)| matches!(s, Shape::Line { .. }))
        .count();
    let arcs: Vec<Shape> = left
        .iter()
        .map(|(_, s)| *s)
        .filter(|s| matches!(s, Shape::Arc { .. }))
        .collect();
    assert_eq!((lines, arcs.len(), left.len()), (2, 2, 4));
    for a in arcs {
        let Shape::Arc { radius, sweep, .. } = a else {
            panic!("not an arc: {a:?}")
        };
        assert!((radius - 5.0).abs() < 1e-9);
        assert!((sweep - PI).abs() < 1e-9);
    }
    assert_eq!(p.made(Pass::Join), 1);
    assert_eq!(p.made(Pass::Arcs), 2);
    assert_eq!(p.removed(Pass::Arcs), 30);
    assert!(p.welds.is_empty());
    assert!(p.moved() < 1e-9);
}

#[test]
fn what_is_not_round_stays_segments() {
    let mut s = Sketch::default();
    // A parabola in 40 pieces: a few of its corners at a time are near a circle, but its
    // pieces aren't of one length and it never goes far round one.
    let at = |k: usize| {
        let x = k as f64;
        v(x, x * x / 20.0)
    };
    for k in 0..40 {
        s.line(at(k), at(k + 1));
    }
    // A zigzag.
    for k in 0..20 {
        let y = |k: usize| if k.is_multiple_of(2) { 100.0 } else { 100.4 };
        s.line(v(k as f64, y(k)), v(k as f64 + 1.0, y(k + 1)));
    }
    // Without the pass for smooth curves, both stay as they are.
    let arcs_only = Options::new(TOL).with(Pass::Curves, false);
    assert!(plan(&s.curves, &HashSet::new(), &arcs_only).is_empty());
    // With it the parabola is a few Béziers, each through every corner it replaces; the
    // zigzag is no curve.
    let p = s.plan();
    assert!(p.changes.iter().all(|c| c.pass == Pass::Curves));
    assert!(
        (1..=12).contains(&p.made(Pass::Curves)),
        "{}",
        p.made(Pass::Curves)
    );
    assert!(
        p.changes
            .iter()
            .all(|c| c.removed.iter().all(|id| id.0 < 40))
    );
    assert!(p.moved() <= TOL);
    let after = s.after(&p);
    assert_eq!(after.iter().filter(|(id, _)| id.0 >= 40).count(), 20);
    for (_, shape) in after.iter().filter(|(id, _)| id.0 < 40) {
        let Shape::Bezier { p } = shape else { continue };
        for k in 0..=40 {
            let (on, _) = crate::primitives::nearest_on_bezier(p, at(k));
            let inside = at(k).x >= p[0].x - 1e-9 && at(k).x <= p[3].x + 1e-9;
            assert!(!inside || on.distance(at(k)) <= TOL + 1e-9, "corner {k}");
        }
    }
}

#[test]
fn a_chain_stops_where_something_else_ends() {
    let mut s = Sketch::default();
    let segs = s.segments(v(0.0, 0.0), 10.0, 0.0, PI, 32);
    // A spoke to the middle corner: the arc is two arcs there, which are then one (they
    // are of one circle and carry on), but the corner the spoke ends at is still a point.
    let mid = DVec2::from_angle(FRAC_PI_2) * 10.0;
    let spoke = s.line(v(0.0, 0.0), mid);
    let p = s.plan();
    let left = s.after(&p);
    assert_eq!(left.len(), 2);
    assert!(left.iter().any(|(id, _)| *id == spoke));
    let Some((_, Shape::Arc { sweep, radius, .. })) = left.iter().find(|(id, _)| segs.contains(id))
    else {
        panic!("no arc left: {left:?}");
    };
    assert!((sweep - PI).abs() < 1e-9 && (radius - 10.0).abs() < 1e-9);
    assert_eq!(p.made(Pass::Arcs), 2);
    assert_eq!(p.made(Pass::Join), 1);
    // A held segment stops a chain too, and stays.
    let mut s = Sketch::default();
    let segs = s.segments(v(0.0, 0.0), 10.0, 0.0, PI, 32);
    s.curves[segs[16].0 as usize].held = true;
    let left = s.after(&s.plan());
    assert_eq!(left.len(), 3);
    assert!(matches!(
        left.iter().find(|(id, _)| *id == segs[16]),
        Some((_, Shape::Line { .. }))
    ));
}

#[test]
fn arcs_of_one_circle_become_one() {
    let mut s = Sketch::default();
    let a = s.arc(v(0.0, 0.0), 10.0, 0.0, 1.0);
    let b = s.arc(v(0.0, 0.0), 10.0, 1.0, 1.5);
    // Over part of the first two.
    let c = s.arc(v(0.0, 0.0001), 10.0, 0.5, 1.0);
    // Of the same circle, but apart.
    let d = s.arc(v(0.0, 0.0), 10.0, 4.0, 1.0);
    // Concentric, another radius.
    let e = s.arc(v(0.0, 0.0), 11.0, 0.0, 1.0);
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    let ch = &p.changes[0];
    assert_eq!((ch.pass, ch.keep), (Pass::Overlaps, Some(b)));
    let left = s.after(&p);
    let ids: Vec<EntityId> = left.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![b, d, e]);
    assert!(!ids.contains(&a) && !ids.contains(&c));
    let Shape::Arc { start, sweep, .. } = left[0].1 else {
        panic!("not an arc")
    };
    assert!(start.abs() < 1e-12 && (sweep - 2.5).abs() < 1e-12);
    assert!(ch.moved <= TOL);
}

#[test]
fn arcs_all_the_way_round_become_a_circle() {
    let mut s = Sketch::default();
    let a = s.arc(v(3.0, 3.0), 10.0, 0.0, PI);
    s.arc(v(3.0, 3.0), 10.0, PI, PI);
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    assert_eq!(p.changes[0].pass, Pass::Join);
    assert_eq!(
        p.changes[0].becomes,
        Some(Becomes {
            shape: Shape::Circle {
                center: v(3.0, 3.0),
                radius: 10.0
            },
            ends: None
        })
    );
    assert_eq!(p.changes[0].keep, Some(a));
    // An arc on a whole circle is covered by it.
    let mut s = Sketch::default();
    let arc = s.arc(v(0.0, 0.0), 4.0, 1.0, 1.0);
    let whole = s.add(Shape::Circle {
        center: v(0.0, 0.0),
        radius: 4.0,
    });
    let p = s.plan();
    assert_eq!(p.changes.len(), 1);
    assert_eq!(p.changes[0].removed, vec![arc]);
    assert_eq!(p.changes[0].keep, Some(whole));
    assert_eq!(p.changes[0].becomes, None);
}

#[test]
fn ends_that_miss_by_a_hair_meet() {
    let mut s = Sketch::default();
    let a = s.line(v(0.0, 0.0), v(10.0, 0.0));
    let b = s.line(v(10.0004, 0.0003), v(10.0, 10.0));
    // An end 0.01 away is a gap that was meant.
    s.line(v(0.0, 0.01), v(-5.0, 5.0));
    let p = s.plan();
    assert!(p.changes.is_empty());
    assert_eq!(p.welds.len(), 1);
    let w = &p.welds[0];
    let end = |id: EntityId, k: usize| s.curves[id.0 as usize].ends.unwrap()[k];
    assert_eq!((w.into, w.points.clone()), (end(a, 1), vec![end(b, 0)]));
    assert_eq!(w.at, v(10.0, 0.0));
    assert!((w.moved - 0.0005).abs() < 1e-12);
    assert_eq!(p.removed(Pass::Gaps), 1);
    assert!(
        plan(
            &s.curves,
            &HashSet::new(),
            &Options::new(TOL).with(Pass::Gaps, false)
        )
        .is_empty()
    );
}

#[test]
fn only_a_lines_end_is_brought_to_another() {
    let mut s = Sketch::default();
    let line = s.line(v(0.0, 0.0), v(10.0, 0.0));
    let arc = s.arc(v(10.0003, 5.0), 5.0, -FRAC_PI_2, PI);
    let end = |s: &Sketch, id: EntityId, k: usize| s.curves[id.0 as usize].ends.unwrap()[k];
    // The line's end goes to the arc's: moving the arc's would change the arc, and with
    // it where its other end is.
    let p = s.plan();
    assert_eq!(p.welds.len(), 1);
    assert_eq!(p.welds[0].into, end(&s, arc, 0));
    assert_eq!(p.welds[0].points, vec![end(&s, line, 1)]);
    // So with the line held, neither moves.
    s.curves[line.0 as usize].held = true;
    assert!(s.plan().is_empty());
    // Two arcs' ends a hair apart stay as they are too.
    let mut s = Sketch::default();
    s.arc(v(0.0, 0.0), 5.0, 0.0, 1.0);
    s.arc(v(10.0003, 0.0), 5.0, PI, 1.0);
    assert!(s.plan().is_empty());
}

#[test]
fn a_fixed_point_is_never_brought_to_an_end() {
    // Two lines' ends a hair apart; the earlier is also (say) the centre of a circle that
    // isn't to change, the later one in another drawing the other way round.
    for fixed_first in [true, false] {
        let mut s = Sketch::default();
        let a = s.line(v(0.0, 0.0), v(10.0, 0.0));
        let b = s.line(v(0.0004, 0.0003), v(-10.0, 5.0));
        let end = |id: EntityId| s.curves[id.0 as usize].ends.unwrap()[0];
        let (stays, moves) = if fixed_first { (a, b) } else { (b, a) };
        let fixed = HashSet::from([end(stays)]);
        let p = plan(&s.curves, &fixed, &Options::new(TOL));
        assert_eq!(p.welds.len(), 1);
        assert_eq!(p.welds[0].into, end(stays));
        assert_eq!(p.welds[0].points, vec![end(moves)]);
        // Both fixed: neither moves.
        let both = HashSet::from([end(a), end(b)]);
        assert!(plan(&s.curves, &both, &Options::new(TOL)).is_empty());
    }
}

#[test]
fn a_segmented_circle_something_ends_on_is_still_a_circle() {
    let mut s = Sketch::default();
    s.segments(v(0.0, 0.0), 10.0, 0.0, TAU, 32);
    // A line ending at one of its corners: the chain round it starts and ends there.
    let spoke = s.line(v(10.0, 0.0), v(30.0, 0.0));
    let p = plan(&s.curves, &HashSet::new(), &Options::new(1e-4));
    let left = s.after(&p);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.iter().any(|(id, _)| *id == spoke));
    assert!(left.iter().any(|(_, s)| matches!(*s,
        Shape::Circle { center, radius } if center.length() < 1e-9 && (radius - 10.0).abs() < 1e-9)));
}

#[test]
fn a_circle_rounded_coarser_than_the_tolerance_is_left_whole() {
    // 32 segments, the corners written to three decimals: within a tolerance of a tenth of
    // that, stretches of it fit circles of their own and the rest fit none. All or nothing.
    let mut s = Sketch::default();
    let at = |k: usize| {
        let p = DVec2::from_angle(TAU * (k % 32) as f64 / 32.0) * 10.0;
        v((p.x * 1e3).round() / 1e3, (p.y * 1e3).round() / 1e3)
    };
    for k in 0..32 {
        s.line(at(k), at(k + 1));
    }
    assert!(plan(&s.curves, &HashSet::new(), &Options::new(1e-4)).is_empty());
    // Within a tolerance that covers the rounding it is the circle.
    let p = plan(&s.curves, &HashSet::new(), &Options::new(2e-3));
    assert_eq!((p.made(Pass::Arcs), p.removed(Pass::Arcs)), (1, 31));
    assert!(matches!(
        p.changes[0].becomes,
        Some(Becomes {
            shape: Shape::Circle { .. },
            ..
        })
    ));
}

#[test]
fn a_ring_with_a_small_gap_is_one_arc() {
    // 60 even segments round all but 3 degrees of a circle: its ends are close, but it is
    // no line.
    let mut s = Sketch::default();
    let sweep = TAU - 3f64.to_radians();
    s.segments(v(0.0, 0.0), 10.0, 0.2, sweep, 60);
    let p = plan(&s.curves, &HashSet::new(), &Options::new(5e-3));
    let left = s.after(&p);
    assert_eq!(left.len(), 1, "{left:?}");
    let Shape::Arc {
        radius, sweep: w, ..
    } = left[0].1
    else {
        panic!("not an arc: {left:?}")
    };
    assert!((radius - 10.0).abs() < 1e-9 && (w - sweep).abs() < 1e-9);
}

#[test]
fn arcs_whose_radii_differ_stay_two() {
    // Joined, the arc would run from one's start round the other's centre, and the far
    // end (which a line also ends at) would be pulled onto that circle.
    let mut s = Sketch::default();
    s.arc(v(0.0, 0.0), 10.0, 0.0, FRAC_PI_2);
    s.arc(v(0.0, 0.0), 10.0004, FRAC_PI_2, FRAC_PI_2);
    s.line(v(-10.0004, 0.0), v(-10.0004, -20.0));
    let p = s.plan();
    assert!(p.changes.is_empty(), "{:?}", p.changes);
}

#[test]
fn a_line_in_thousands_of_pieces_is_gone_along_once() {
    // 20,000 pieces end to end, the longest in the middle. (Looked round again for every
    // piece, this took minutes.)
    let mut curves = Vec::new();
    let x = |k: usize| if k == 10_001 { 10_000.5 } else { k as f64 };
    for k in 0..20_000usize {
        let (a, b) = (x(k), x(k + 1));
        curves.push(Curve {
            id: EntityId(k as u32),
            shape: Shape::Line {
                a: v(a, 0.0),
                b: v(b, 0.0),
            },
            ends: Some([EntityId(100_000 + k as u32), EntityId(100_001 + k as u32)]),
            class: 0,
            held: false,
        });
    }
    let p = plan(&curves, &HashSet::new(), &Options::new(TOL));
    assert_eq!(p.changes.len(), 1);
    assert_eq!(p.removed(Pass::Join), 19_999);
    assert_eq!(
        p.changes[0].becomes.map(|b| b.shape),
        Some(Shape::Line {
            a: v(0.0, 0.0),
            b: v(20_000.0, 0.0)
        })
    );
}

#[test]
fn a_faulty_drawing_all_at_once() {
    let mut s = Sketch {
        apart: true,
        ..Default::default()
    };
    // A plate: its outline in pieces with hairline gaps, a side drawn twice, a hole in 64
    // segments and a stub.
    let h = 0.0003;
    s.line(v(0.0, 0.0), v(50.0, 0.0));
    s.line(v(50.0 + h, 0.0), v(100.0, 0.0));
    s.line(v(100.0, h), v(100.0, 60.0));
    s.line(v(100.0, 60.0), v(0.0, 60.0 - h));
    s.line(v(0.0, 60.0), v(0.0, 0.0));
    s.line(v(0.0, 0.0), v(0.0, 60.0));
    s.line(v(30.0, 30.0), v(30.0002, 30.0));
    s.segments(v(50.0, 30.0), 10.0, 0.0, TAU, 64);
    let p = s.plan();
    let left = s.after(&p);
    let circles = left
        .iter()
        .filter(|(_, s)| matches!(s, Shape::Circle { .. }))
        .count();
    assert_eq!((left.len(), circles), (5, 1), "{left:?}");
    assert_eq!(p.removed(Pass::Degenerate), 1);
    assert_eq!(p.removed(Pass::Duplicates), 1);
    assert_eq!(p.removed(Pass::Join), 1);
    assert_eq!(p.removed(Pass::Arcs), 63);
    // The four corners are each one point afterwards.
    assert_eq!(p.welds.len(), 4);
    assert!(p.moved() <= TOL);
    assert!(p.sag() > 0.01 && p.sag() < 0.02);
    // No change names a curve that an earlier one took away.
    let mut gone: Vec<EntityId> = Vec::new();
    for c in &p.changes {
        assert!(c.keep.is_none_or(|k| !gone.contains(&k)));
        assert!(c.removed.iter().all(|r| !gone.contains(r)));
        gone.extend(&c.removed);
    }
}

#[test]
fn nothing_moves_farther_than_the_tolerance() {
    // Random faulty drawings: whatever is planned, the corners of what goes are within the
    // tolerance of what stands for them.
    let mut seed = 11u64;
    let mut rnd = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for round in 0..40 {
        let mut s = Sketch {
            apart: round % 2 == 0,
            ..Default::default()
        };
        for _ in 0..30 {
            let a = v(rnd() * 100.0, rnd() * 100.0);
            let d = DVec2::from_angle(rnd() * TAU);
            let jitter = |r: f64| (r - 0.5) * 2.0 * TOL * 0.9;
            match (rnd() * 4.0) as u32 {
                0 => {
                    // A line in pieces, the joints a little off the line.
                    let mut p = a;
                    for _ in 0..4 {
                        let q = p + d * (1.0 + rnd() * 5.0) + d.perp() * jitter(rnd()) * 0.2;
                        s.line(p, q);
                        p = q;
                    }
                }
                1 => {
                    // Two lines over each other.
                    s.line(a, a + d * 10.0);
                    s.line(
                        a + d * 4.0 + d.perp() * jitter(rnd()) * 0.2,
                        a + d * 15.0 + d.perp() * jitter(rnd()) * 0.2,
                    );
                }
                2 => {
                    let n = 16 + (rnd() * 40.0) as usize;
                    s.segments(a, 2.0 + rnd() * 20.0, rnd(), 0.5 + rnd() * 5.0, n);
                }
                _ => {
                    s.arc(a, 5.0, 0.0, 1.0 + rnd());
                    s.arc(a + v(jitter(rnd()) * 0.2, 0.0), 5.0, 1.0, 1.0 + rnd());
                }
            }
        }
        let p = s.plan();
        assert!(!p.is_empty());
        // (An end that was on a segment follows onto the curve made of it.)
        let most = TOL + 1.05 * p.sag();
        assert!(p.moved() <= most, "round {round}: moved {}", p.moved());
        let after = s.after(&p);
        for c in &p.changes {
            let Some(keep) = c.keep else { continue };
            let Some((_, kept)) = after.iter().find(|(id, _)| *id == keep) else {
                // (Taken into another curve by a later change.)
                continue;
            };
            if c.pass == Pass::Arcs {
                continue;
            }
            for r in &c.removed {
                let was = s.curves[r.0 as usize].shape;
                for corner in end_points(&was).into_iter().flatten() {
                    let d = crate::distance(kept, corner);
                    assert!(
                        d <= TOL * 1.000001,
                        "round {round}: {was:?} is {d} off {kept:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_big_drawing_is_planned_in_one_go() {
    // 20,000 curves: 200 circles in 64 segments each, and 7,200 lines in three pieces.
    let mut s = Sketch {
        apart: true,
        ..Default::default()
    };
    // (Points are shared by place here through a map: the builder's search is too slow.)
    let mut ids: HashMap<(u64, u64), EntityId> = HashMap::new();
    let mut point = |at: DVec2| {
        let n = ids.len() as u32;
        *ids.entry((at.x.to_bits(), at.y.to_bits()))
            .or_insert(EntityId(1_000_000 + n))
    };
    let mut curves = Vec::new();
    let mut line = |a: DVec2, b: DVec2| {
        let id = EntityId(curves.len() as u32);
        curves.push(Curve {
            id,
            shape: Shape::Line { a, b },
            ends: Some([point(a), point(b)]),
            class: 0,
            held: false,
        });
    };
    for c in 0..200 {
        let center = v((c % 20) as f64 * 30.0, (c / 20) as f64 * 30.0);
        let at = |k: usize| center + DVec2::from_angle(TAU * (k % 64) as f64 / 64.0) * 10.0;
        for k in 0..64 {
            line(at(k), at(k + 1));
        }
    }
    for l in 0..2400 {
        let y = 1000.0 + l as f64;
        for k in 0..3 {
            line(v(k as f64 * 10.0, y), v(k as f64 * 10.0 + 10.0, y));
        }
    }
    s.curves = curves;
    let p = s.plan();
    assert_eq!(p.made(Pass::Arcs), 200);
    assert_eq!(p.made(Pass::Join), 2400);
    assert_eq!(s.after(&p).len(), 2600);
}

#[test]
fn a_shallow_bend_and_an_ellipse_stay_segments() {
    let mut s = Sketch::default();
    // Eight even segments round a tenth of a radian: too little of a circle to tell.
    s.segments(v(0.0, 0.0), 500.0, 0.0, 0.1, 8);
    // An ellipse in 64 pieces.
    let at = |k: usize| {
        let t = TAU * (k % 64) as f64 / 64.0;
        v(200.0 + 30.0 * t.cos(), 12.0 * t.sin())
    };
    for k in 0..64 {
        s.line(at(k), at(k + 1));
    }
    let arcs_only = Options::new(TOL).with(Pass::Curves, false);
    assert!(plan(&s.curves, &HashSet::new(), &arcs_only).is_empty());
    // As smooth curves, the bend is the arc its corners are on, and the ellipse a few
    // Béziers.
    let p = s.plan();
    assert!(p.changes.iter().all(|c| c.pass == Pass::Curves));
    let of_bend = |c: &&Change| c.removed.iter().all(|id| id.0 < 8);
    let bend: Vec<&Change> = p.changes.iter().filter(of_bend).collect();
    assert_eq!(bend.len(), 1);
    assert!(matches!(
        bend[0].becomes,
        Some(Becomes { shape: Shape::Arc { radius, .. }, .. }) if (radius - 500.0).abs() < 1e-6
    ));
    assert!(
        (2..=32).contains(&(p.changes.len() - 1)),
        "{}",
        p.changes.len()
    );
    // Asked for less of a circle, the bend is an arc.
    let mut options = arcs_only;
    options.min_sweep = 0.05;
    let p = plan(&s.curves[..8], &HashSet::new(), &options);
    assert_eq!((p.made(Pass::Arcs), p.removed(Pass::Arcs)), (1, 7));
}

/// Corners along `f` at `n + 1` even places from 0 to 1, as lines end to end.
fn drawn_in_segments(s: &mut Sketch, n: usize, f: impl Fn(f64) -> DVec2) {
    for k in 0..n {
        s.line(f(k as f64 / n as f64), f((k + 1) as f64 / n as f64));
    }
}

#[test]
fn a_smooth_curve_in_segments_becomes_a_few_beziers_through_its_corners() {
    let mut s = Sketch::default();
    // A seat's front edge, as another program wrote it: 120 short lines along a curve that
    // is no arc, running into a long straight line at each end.
    let edge = |t: f64| v(300.0 * t, 60.0 * (PI * t).sin().powi(2));
    drawn_in_segments(&mut s, 120, edge);
    s.line(v(-200.0, 0.0), v(0.0, 0.0));
    s.line(v(300.0, 0.0), v(500.0, 0.0));
    let tol = 0.3;
    let p = plan(&s.curves, &HashSet::new(), &Options::new(tol));
    assert!(p.changes.iter().all(|c| c.pass == Pass::Curves));
    assert!(
        (1..=6).contains(&p.made(Pass::Curves)),
        "{}",
        p.made(Pass::Curves)
    );
    assert_eq!(p.removed(Pass::Curves) + p.made(Pass::Curves), 120);
    assert!(p.moved() <= tol);
    // Every corner that was there is within the tolerance of a curve that is there now,
    // and the straight lines are as they were.
    let after = s.after(&p);
    assert_eq!(after.len(), 2 + p.made(Pass::Curves));
    for k in 0..=120 {
        let at = edge(k as f64 / 120.0);
        let off = after
            .iter()
            .map(|(_, shape)| crate::primitives::nearest_point(shape, at).distance(at))
            .fold(f64::MAX, f64::min);
        assert!(off <= tol + 1e-9, "corner {k} is {off} off");
    }
    // Each curve carries on where the last one ended, in the same direction.
    let mut beziers: Vec<[DVec2; 4]> = after
        .iter()
        .filter_map(|(_, s)| match s {
            Shape::Bezier { p } => Some(*p),
            _ => None,
        })
        .collect();
    beziers.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
    for pair in beziers.windows(2) {
        assert_eq!(pair[0][3], pair[1][0]);
        let (d0, d1) = (pair[0][3] - pair[0][2], pair[1][1] - pair[1][0]);
        assert!(d0.normalize().perp_dot(d1.normalize()).abs() < 1e-9);
    }
}

#[test]
fn a_polygon_and_a_bent_line_are_no_curves() {
    let mut s = Sketch::default();
    // An octagon: corners on a circle, but all the way round.
    let corner = |k: usize| DVec2::from_angle(TAU * (k % 8) as f64 / 8.0) * 50.0;
    for k in 0..8 {
        s.line(corner(k), corner(k + 1));
    }
    // A bracket: four long sides at gentle angles.
    let bracket = [
        v(200.0, 0.0),
        v(260.0, 5.0),
        v(300.0, 30.0),
        v(310.0, 90.0),
        v(300.0, 160.0),
    ];
    for pair in bracket.windows(2) {
        s.line(pair[0], pair[1]);
    }
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.3));
    assert!(p.is_empty(), "{p:?}");
}

#[test]
fn an_arc_drawn_coarsely_is_an_arc() {
    let mut s = Sketch::default();
    // A notch: two lines into a half circle of six segments (half a radian a corner).
    let round = |k: usize| v(0.0, 0.0) + DVec2::from_angle(FRAC_PI_2 + PI * k as f64 / 6.0) * 8.0;
    for k in 0..6 {
        s.line(round(k), round(k + 1));
    }
    s.line(v(40.0, 8.0), round(0));
    s.line(round(6), v(40.0, -8.0));
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.05));
    assert_eq!((p.made(Pass::Curves), p.removed(Pass::Curves)), (1, 5));
    let Some(Becomes {
        shape:
            Shape::Arc {
                center,
                radius,
                sweep,
                ..
            },
        ..
    }) = p.changes[0].becomes
    else {
        panic!("{:?}", p.changes[0]);
    };
    assert!(center.length() < 1e-9 && (radius - 8.0).abs() < 1e-9 && (sweep - PI).abs() < 1e-9);
    assert_eq!(s.after(&p).len(), 3);
}

/// One half of a shape that is the same above and below `y = 0`, as lines: an outline that
/// ends `gap` short of that line at both ends, with a curved side in `n` segments.
fn half(s: &mut Sketch, up: f64, gap: f64, n: usize) {
    let side = |t: f64| {
        v(
            100.0 + 30.0 * (PI * t / 2.0).sin(),
            up * (80.0 - 80.0 * t).max(gap),
        )
    };
    drawn_in_segments(s, n, side);
    s.line(v(100.0, up * 80.0), v(0.0, up * 80.0));
    s.line(v(0.0, up * 80.0), v(0.0, up * 40.0));
    s.line(v(0.0, up * 40.0), v(-20.0, up * 40.0));
    s.line(v(-20.0, up * 40.0), v(-20.0, up * gap));
}

#[test]
fn halves_drawn_a_hair_apart_meet_on_the_line_they_are_the_same_on_both_sides_of() {
    let mut s = Sketch {
        apart: true,
        ..Sketch::default()
    };
    half(&mut s, 1.0, 0.02, 40);
    half(&mut s, -1.0, 0.02, 40);
    // (Farther apart than the tolerance: only knowing the line brings them together.)
    let tol = 0.03;
    let p = plan(&s.curves, &HashSet::new(), &Options::new(tol));
    assert_eq!(
        p.mirror,
        Some(Mirror {
            level: true,
            at: 0.0
        })
    );
    let on_line: Vec<&Snap> = p.snaps.iter().filter(|s| s.onto.is_none()).collect();
    assert_eq!(on_line.len(), 4);
    assert!(
        on_line
            .iter()
            .all(|s| s.at.y == 0.0 && (s.moved - 0.02).abs() < 1e-12)
    );
    // The curved sides become the same curves, seen in the line.
    let after = s.after(&p);
    let beziers = |up: f64| -> Vec<[DVec2; 4]> {
        let mut found: Vec<[DVec2; 4]> = after
            .iter()
            .filter_map(|(_, s)| match s {
                Shape::Bezier { p } if p[1].y * up > 0.0 => Some(*p),
                _ => None,
            })
            .map(|p| {
                if p[0].y * up > p[3].y * up {
                    p
                } else {
                    [p[3], p[2], p[1], p[0]]
                }
            })
            .collect();
        found.sort_by(|a, b| (a[0].y * up).total_cmp(&(b[0].y * up)));
        found
    };
    let (above, below) = (beziers(1.0), beziers(-1.0));
    assert!(!above.is_empty() && above.len() == below.len());
    for (a, b) in above.iter().zip(&below) {
        for k in 0..4 {
            assert!(a[k].distance(v(b[k].x, -b[k].y)) < 1e-9, "{a:?} {b:?}");
        }
    }
    // Without it they stay apart.
    let mut alone = Options::new(tol);
    alone.symmetry = false;
    let p = plan(&s.curves, &HashSet::new(), &alone);
    assert!(p.mirror.is_none() && p.snaps.iter().all(|s| s.onto.is_some()));
}

#[test]
fn a_corner_only_one_half_has_goes() {
    let mut s = Sketch::default();
    half(&mut s, 1.0, 0.0, 40);
    half(&mut s, -1.0, 0.0, 40);
    // The left edge, x = -20 from 40 down to -40, is two lines that meet on the line of
    // symmetry. Bend the upper one a little, at a corner the lower one doesn't have.
    let upper = s
        .curves
        .iter()
        .position(|c| {
            c.shape
                == Shape::Line {
                    a: v(-20.0, 40.0),
                    b: v(-20.0, 0.0),
                }
        })
        .unwrap();
    let (a, b) = (v(-20.0, 40.0), v(-20.08, 15.0));
    s.curves[upper].shape = Shape::Line { a, b };
    s.curves[upper].ends = Some([s.point(a), s.point(b)]);
    s.line(b, v(-20.0, 0.0));
    let tol = 0.03;
    let p = plan(&s.curves, &HashSet::new(), &Options::new(tol));
    assert!(p.mirror.is_some());
    let after = s.after(&p);
    let edge = Shape::Line {
        a: v(-20.0, 40.0),
        b: v(-20.0, -40.0),
    };
    let flipped = Shape::Line {
        a: v(-20.0, -40.0),
        b: v(-20.0, 40.0),
    };
    assert!(
        after.iter().any(|(_, s)| *s == edge || *s == flipped),
        "{after:?}"
    );
    assert!(p.moved() <= LONE_CORNER * tol);
}

#[test]
fn an_end_just_short_of_a_curve_is_put_on_it() {
    let mut s = Sketch::default();
    s.line(v(0.0, 0.0), v(100.0, 0.0));
    // Short of it, and past it.
    s.line(v(30.0, 50.0), v(30.0, 0.02));
    s.line(v(60.0, 50.0), v(60.0, -0.02));
    // Two ends that make a corner, each just past the other's line.
    s.line(v(200.0, 0.0), v(250.04, 0.0));
    s.line(v(250.0, -0.04), v(250.0, 40.0));
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.05));
    assert!(p.changes.is_empty() && p.welds.is_empty());
    let mut at: Vec<DVec2> = p.snaps.iter().map(|s| s.at).collect();
    at.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert_eq!(
        at,
        [v(30.0, 0.0), v(60.0, 0.0), v(250.0, 0.0), v(250.0, 0.0)]
    );
    // Farther off than the tolerance, an end is left.
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.01));
    assert!(p.is_empty());
}

#[test]
fn an_end_that_still_meets_nothing_is_looked_round_farther_for_when_asked() {
    let tol = 0.05;
    let mut s = Sketch::default();
    // Two tolerances short of a line; two ends two tolerances apart; an arc that stops
    // two tolerances (along itself) short of a line its circle crosses.
    s.line(v(0.0, 0.0), v(100.0, 0.0));
    s.line(v(30.0, 50.0), v(30.0, 0.1));
    s.line(v(200.0, 0.0), v(240.0, 0.0));
    s.line(v(240.1, 0.0), v(240.1, 40.0));
    s.line(v(300.0, -50.0), v(300.0, 50.0));
    let stops = 0.1 / 20.0;
    s.arc(v(280.0, 0.0), 20.0, stops, FRAC_PI_2 - stops);
    // As Simplify is unless asked: nothing is within the tolerance of anything.
    let p = plan(&s.curves, &HashSet::new(), &Options::new(tol));
    assert!(p.is_empty(), "{p:?}");
    let mut wide = Options::new(tol);
    wide.stretch = 3.0;
    let p = plan(&s.curves, &HashSet::new(), &wide);
    assert_eq!(p.stretched, 4);
    assert!(p.changes.is_empty() && p.welds.is_empty());
    let at = |x: f64| -> Vec<DVec2> {
        let near = p.snaps.iter().filter(|s| (s.at.x - x).abs() < 1.0);
        near.map(|s| s.at).collect()
    };
    // Onto the line; half way between the two ends; round the arc's own circle to the line.
    assert_eq!(at(30.0), [v(30.0, 0.0)]);
    assert_eq!(at(240.0), [v(240.05, 0.0), v(240.05, 0.0)]);
    let on_arc = at(300.0);
    assert_eq!(on_arc.len(), 1);
    assert!(
        (on_arc[0].x - 300.0).abs() < 1e-9 && on_arc[0].y.abs() < 1e-6,
        "{on_arc:?}"
    );
    assert!((on_arc[0].distance(v(280.0, 0.0)) - 20.0).abs() < 1e-9);
    assert!(p.moved() <= 3.0 * tol);
    // Farther off than that, an end is left.
    wide.stretch = 1.5;
    assert!(plan(&s.curves, &HashSet::new(), &wide).is_empty());
}

#[test]
fn an_arc_between_two_lines_a_degree_off_is_made_to_touch_both() {
    let mut s = Sketch::default();
    // A corner rounded at radius 10, its two lines each drawn about a degree off the arc.
    let (center, radius) = (v(0.0, 10.0), 10.0);
    let on = |angle: f64| center + DVec2::from_angle(angle) * radius;
    let (from, to) = (on(-FRAC_PI_2), on(0.0));
    let along = s.line(v(-50.0, 0.8), from);
    let arc = s.arc(center, radius, -FRAC_PI_2, FRAC_PI_2);
    let up = s.line(to, v(10.7, 50.0));
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.5));
    let smooth: Vec<&Change> = p
        .changes
        .iter()
        .filter(|c| c.pass == Pass::Smooth)
        .collect();
    assert_eq!(smooth.len(), 1, "{p:?}");
    assert_eq!((smooth[0].keep, smooth[0].removed.len()), (Some(arc), 0));
    let Some(Becomes { shape: now, .. }) = smooth[0].becomes else {
        panic!("{:?}", smooth[0]);
    };
    // Each line is the line it was (its end moved along it), and the arc leaves along it.
    assert_eq!(p.snaps.len(), 2, "{p:?}");
    for (line, end) in [(along, 0), (up, 1)] {
        let (a, b) = line_of(s.curves[line.0 as usize].shape);
        let direction = (b - a).normalize();
        let snap = p
            .snaps
            .iter()
            .find(|x| x.onto == Some(line))
            .expect("its end moved");
        assert!((snap.at - a).perp_dot(direction).abs() < 1e-9, "{snap:?}");
        assert!(snap.moved <= 0.5);
        let leaves = leaving(&now, end).unwrap();
        assert!(
            leaves.perp_dot(direction).abs() < 1e-9,
            "{leaves:?} {direction:?}"
        );
    }
    assert!(p.moved() <= 0.5);
    // Farther off than the tolerance allows mending, it is left; and so with the pass off.
    let tight = plan(&s.curves, &HashSet::new(), &Options::new(1e-4));
    assert!(tight.is_empty(), "{tight:?}");
    let off = Options::new(0.5).with(Pass::Smooth, false);
    assert!(plan(&s.curves, &HashSet::new(), &off).is_empty());
}

#[test]
fn a_bezier_is_made_to_carry_on_from_the_line_it_meets() {
    let mut s = Sketch::default();
    s.line(v(-50.0, 0.0), v(0.0, 0.0));
    // (It leaves the line's end 6° off the line's own way.)
    let curve = s.add(Shape::Bezier {
        p: [v(0.0, 0.0), v(10.0, 1.05), v(30.0, 10.0), v(30.0, 20.0)],
    });
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.5));
    assert_eq!(p.changes.len(), 1, "{p:?}");
    assert_eq!(
        (p.changes[0].pass, p.changes[0].keep),
        (Pass::Smooth, Some(curve))
    );
    let Some(Becomes {
        shape: Shape::Bezier { p: now },
        ..
    }) = p.changes[0].becomes
    else {
        panic!("{:?}", p.changes[0]);
    };
    // Its handle is along the line, as long as it was; its far handle as it was.
    assert!(now[1].y.abs() < 1e-12 && now[1].x > 0.0, "{now:?}");
    assert!((now[1].length() - v(10.0, 1.05).length()).abs() < 1e-9);
    assert_eq!(
        (now[0], now[2], now[3]),
        (v(0.0, 0.0), v(30.0, 10.0), v(30.0, 20.0))
    );
    // A corner that was meant (30°) stays one.
    let mut s = Sketch::default();
    s.line(v(-50.0, 0.0), v(0.0, 0.0));
    s.add(Shape::Bezier {
        p: [v(0.0, 0.0), v(8.7, 5.0), v(30.0, 10.0), v(30.0, 20.0)],
    });
    assert!(plan(&s.curves, &HashSet::new(), &Options::new(0.5)).is_empty());
}

#[test]
fn a_curve_drawn_in_uneven_segments_is_one_curve() {
    let mut s = Sketch::default();
    // Corners on a circle of radius 400, the segments between them 30, 62, 10 and 73
    // long: one short side between long ones is no straight line running into a curve.
    let mut angle = 0.0;
    let mut corners = vec![v(400.0, 0.0)];
    for length in [30.0, 62.0, 10.0, 73.0_f64] {
        angle += 2.0 * (length / 800.0).asin();
        corners.push(DVec2::from_angle(angle) * 400.0);
    }
    for pair in corners.windows(2) {
        s.line(pair[0], pair[1]);
    }
    let p = plan(&s.curves, &HashSet::new(), &Options::new(0.05));
    assert_eq!(
        (p.made(Pass::Curves), p.removed(Pass::Curves)),
        (1, 3),
        "{p:?}"
    );
    let Some(Becomes {
        shape: Shape::Arc { center, radius, .. },
        ..
    }) = p.changes[0].becomes
    else {
        panic!("{:?}", p.changes[0]);
    };
    assert!(center.length() < 1e-6 && (radius - 400.0).abs() < 1e-6);
}

#[test]
fn ends_are_looked_round_farther_for_only_where_they_are_few() {
    let tol = 0.05;
    let mut wide = Options::new(tol);
    wide.stretch = 3.0;
    // An outline with two gaps of two tolerances: both are closed, the two ends at each
    // meeting half way.
    let mut s = Sketch::default();
    s.line(v(0.0, 0.0), v(100.0, 0.0));
    s.line(v(100.0, 0.1), v(100.0, 50.0));
    s.line(v(100.0, 50.0), v(0.0, 50.0));
    s.line(v(0.0, 50.0), v(0.0, 0.1));
    let p = plan(&s.curves, &HashSet::new(), &wide);
    assert_eq!(p.stretched, 4, "{p:?}");
    // The strokes of a texture: forty short lines, each two tolerances from the next. They
    // are what the drawing is made of, not gaps in it: none is moved.
    let mut s = Sketch::default();
    for k in 0..40 {
        let x = f64::from(k) * 1.1;
        s.line(v(x, 0.0), v(x + 1.0, 0.0 + f64::from(k % 2)));
    }
    let p = plan(&s.curves, &HashSet::new(), &wide);
    assert_eq!(p.stretched, 0);
    assert!(p.snaps.is_empty(), "{:?}", p.snaps);
}

/// An arc between two lines it meets at unequal angles (one degree off at one end, three at
/// the other) can't be made the arc that touches both without its ends going far along the
/// lines. It becomes a Bézier through the same ends that leaves along each line: smooth at
/// both, and nothing moved farther than the tolerance (#1002).
#[test]
fn an_arc_between_lines_at_unequal_angles_is_blended() {
    let tol = 0.75;
    // A quarter turn of radius 40 about the origin, from (40, 0) to (0, 40).
    // (Its ends as an arc has them, to the bit: the lines end at the same points.)
    let on = |a: f64| DVec2::from_angle(a) * 40.0;
    let (s, e) = (on(0.0), on(TAU / 4.0));
    // The lines: into its start a degree off the arc's way there (straight up), and out of
    // its end three degrees off (straight left).
    let into = DVec2::from_angle((90.0_f64 - 1.0).to_radians());
    let out = DVec2::from_angle((180.0_f64 + 3.0).to_radians());
    let mut sk = Sketch::default();
    sk.line(s - into * 60.0, s);
    sk.arc(v(0.0, 0.0), 40.0, 0.0, TAU / 4.0);
    sk.line(e, e + out * 60.0);
    let mut options = Options::new(tol);
    options.smooth = true;
    let p = plan(&sk.curves, &HashSet::new(), &options);
    let made: Vec<&Change> = p
        .changes
        .iter()
        .filter(|c| c.pass == Pass::Smooth)
        .collect();
    assert_eq!(made.len(), 1, "{:?}", p.changes);
    let Some(Becomes {
        shape: Shape::Bezier { p: q },
        ..
    }) = made[0].becomes
    else {
        panic!("{:?}", made[0]);
    };
    // The same ends, leaving along the lines.
    assert!(q[0].distance(s) < 1e-12 && q[3].distance(e) < 1e-12);
    assert!((q[1] - q[0]).normalize().dot(into) > 1.0 - 1e-12);
    assert!((q[3] - q[2]).normalize().dot(out) > 1.0 - 1e-12);
    assert!(made[0].moved <= tol, "{}", made[0].moved);
    assert!(p.snaps.is_empty(), "{:?}", p.snaps);
    // Where that would stand farther off the arc than the tolerance, it is left an arc.
    options.tolerance = 0.01;
    let p = plan(&sk.curves, &HashSet::new(), &options);
    assert!(
        p.changes.iter().all(|c| c.pass != Pass::Smooth),
        "{:?}",
        p.changes
    );
}
