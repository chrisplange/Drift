//! "Why won't this move?" (#513): what holds a point, and which one removal frees it.

use drift_core::{Constraint, ConstraintId, DVec2, Document, EntityId, Layer};

use crate::{Hold, Holders, why_held};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn add(doc: &mut Document, c: Constraint) -> ConstraintId {
    doc.add_constraint(c).unwrap()
}

fn held(hold: Hold) -> Holders {
    match hold {
        Hold::Held(h) => h,
        other => panic!("expected it held, got {other:?}"),
    }
}

/// A fixed point A, a level line A–B 10 long, and a plumb line B–C 5 long: C is held by a
/// chain. Sideways, it is held by the plumb line, the length of A–B and the fix on A (not by
/// A–B being level, which only holds B up and down), and taking any one of them away frees it.
/// They come nearest C first.
#[test]
fn a_point_held_by_a_dimension_chain_names_each_link() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(10.0, 0.0));
    let c = doc.add_point(v(10.0, 5.0));
    let ab = doc.add_line(a, b).unwrap();
    let bc = doc.add_line(b, c).unwrap();
    let fix = add(
        &mut doc,
        Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        },
    );
    let level = add(&mut doc, Constraint::Horizontal { line: ab });
    let plumb = add(&mut doc, Constraint::Vertical { line: bc });
    let long = add(&mut doc, Constraint::Distance { a, b, value: 10.0 });
    let high = add(
        &mut doc,
        Constraint::Distance {
            a: b,
            b: c,
            value: 5.0,
        },
    );
    let sideways = held(why_held(&doc, None, &[c], Some(DVec2::X)));
    assert_eq!(sideways.holders, vec![plumb, long, fix]);
    assert_eq!(sideways.releases, vec![plumb, long, fix]);
    assert!(sideways.locked.is_empty());
    // Up and down: B–C's length, then the fix and A–B level (as near; the older first).
    let up = held(why_held(&doc, None, &[c], Some(DVec2::Y)));
    assert_eq!(up.holders, vec![high, fix, level]);
    assert_eq!(up.releases, up.holders);
    // Asked with no way to go: held in every direction, by all of them.
    let any = held(why_held(&doc, None, &[c], None));
    let mut all = any.holders.clone();
    all.sort_unstable();
    assert_eq!(all, vec![fix, level, plumb, long, high]);
}

/// A fixed point is held by its fix, whichever way it is tried, and removing the fix frees it.
#[test]
fn a_fixed_point_is_held_by_its_fix() {
    let mut doc = Document::new();
    let p = doc.add_point(v(3.0, 4.0));
    let q = doc.add_point(v(9.0, 4.0));
    doc.add_line(p, q).unwrap();
    let fix = add(
        &mut doc,
        Constraint::Fix {
            point: p,
            at: v(3.0, 4.0),
        },
    );
    for direction in [Some(v(1.0, 1.0)), None] {
        let h = held(why_held(&doc, None, &[p], direction));
        assert_eq!(h.holders, vec![fix]);
        assert_eq!(h.releases, vec![fix]);
    }
    // Its line's other end is free: the line can turn about the fixed end, so dragged as a
    // whole it still moves.
    assert_eq!(why_held(&doc, None, &[q], Some(DVec2::X)), Hold::Free);
}

/// A point on a locked layer is held by the lock, not by any relation: nothing to remove.
/// A point joined to it is held by the join and the lock.
#[test]
fn a_point_on_a_locked_layer_is_held_by_the_lock() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(10.0, 0.0));
    let line = doc.add_line(a, b).unwrap();
    let layer = doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    doc.set_entity_layer(line, layer).unwrap();
    let h = held(why_held(&doc, None, &[a], Some(DVec2::Y)));
    assert!(h.holders.is_empty());
    assert!(h.releases.is_empty());
    assert_eq!(h.locked, vec![a]);
    // A free point kept on the locked one.
    let p = doc.add_point(v(0.0, 0.0));
    let q = doc.add_point(v(0.0, 8.0));
    doc.add_line(p, q).unwrap();
    let join = add(&mut doc, Constraint::Coincident { a: p, b: a });
    let h = held(why_held(&doc, None, &[p], Some(DVec2::Y)));
    assert_eq!(h.holders, vec![join]);
    assert_eq!(h.releases, vec![join]);
    assert_eq!(h.locked, vec![a]);
}

/// Asked with no direction, a point held only by a Fix X is held one way but slides the
/// other: it says so, rather than calling it held.
#[test]
fn a_point_that_can_still_slide_says_so() {
    let mut doc = Document::new();
    let p = doc.add_point(v(3.0, 4.0));
    let fix_x = add(&mut doc, Constraint::FixX { point: p, x: 3.0 });
    let h = held(why_held(&doc, None, &[p], None));
    assert!(h.slides);
    assert_eq!(h.holders, vec![fix_x]);
    // Tried along the way it is held, nothing slides.
    let h = held(why_held(&doc, None, &[p], Some(DVec2::X)));
    assert!(!h.slides);
}

/// A point kept on a guide (a constant) is held by the join and the guide, which is named as
/// a guide, not as a locked layer.
#[test]
fn a_point_on_a_guide_names_the_guide() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(10.0, 0.0));
    let guide = doc.add_line(a, b).unwrap();
    doc.set_constants([guide]);
    let p = doc.add_point(v(0.0, 0.0));
    let q = doc.add_point(v(0.0, 8.0));
    doc.add_line(p, q).unwrap();
    let join = add(&mut doc, Constraint::Coincident { a: p, b: a });
    let h = held(why_held(&doc, None, &[p], Some(DVec2::Y)));
    assert_eq!(h.holders, vec![join]);
    assert_eq!(h.constants, vec![a]);
    assert!(h.locked.is_empty());
}

/// Held up and down twice over (its own Fix Y, and level with a fixed point): either one holds
/// it, so no single removal frees it, and only one of them is named as holding it.
#[test]
fn no_single_removal_frees_a_point_held_twice() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let p = doc.add_point(v(10.0, 0.0));
    let fix = add(
        &mut doc,
        Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        },
    );
    let level = add(&mut doc, Constraint::HorizontalPoints { a, b: p });
    let own = add(&mut doc, Constraint::FixY { point: p, y: 0.0 });
    let h = held(why_held(&doc, None, &[p], Some(DVec2::Y)));
    assert!(h.releases.is_empty(), "{h:?}");
    assert_eq!(h.holders.len(), 1, "{h:?}");
    assert!(h.holders == vec![level] || h.holders == vec![own], "{h:?}");
    assert!(!h.holders.contains(&fix), "the far fix isn't needed: {h:?}");
    // Sideways it is free.
    assert_eq!(why_held(&doc, None, &[p], Some(DVec2::X)), Hold::Free);
}

/// A line dragged as a whole, both ends: held when both are, free when either can go that way.
#[test]
fn a_curve_is_held_through_its_points() {
    let mut doc = Document::new();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(10.0, 0.0));
    let line = doc.add_line(a, b).unwrap();
    let level = add(&mut doc, Constraint::Horizontal { line });
    let fix_y = add(&mut doc, Constraint::FixY { point: a, y: 0.0 });
    let h = held(why_held(&doc, None, &[a, b], Some(DVec2::Y)));
    let mut holders = h.holders.clone();
    holders.sort_unstable();
    assert_eq!(holders, vec![level, fix_y]);
    assert_eq!(h.releases.len(), 2);
    assert_eq!(why_held(&doc, None, &[a, b], Some(DVec2::X)), Hold::Free);
}

/// A part too large for the dense analysis is too large to explain, not wrongly explained.
#[test]
fn a_very_large_part_is_too_large_to_explain() {
    let mut doc = Document::new();
    let points: Vec<EntityId> = (0..210)
        .map(|i| doc.add_point(v(f64::from(i) * 2.0, (f64::from(i) * 0.7).sin())))
        .collect();
    for w in points.windows(2) {
        doc.add_line(w[0], w[1]).unwrap();
        let d = doc.point(w[0]).unwrap().distance(doc.point(w[1]).unwrap());
        add(
            &mut doc,
            Constraint::Distance {
                a: w[0],
                b: w[1],
                value: d,
            },
        );
    }
    let at = doc.point(points[0]).unwrap();
    add(
        &mut doc,
        Constraint::Fix {
            point: points[0],
            at,
        },
    );
    let last = *points.last().unwrap();
    assert_eq!(
        why_held(&doc, None, &[last], Some(DVec2::X)),
        Hold::TooLarge
    );
}

/// A part within the dense analysis but with too much to try (150 points in a chain, about
/// 300 unknowns and 150 relations) is too large to explain too, rather than a long wait.
/// (A free answer comes first: no try is needed for it.)
#[test]
fn a_part_with_too_much_to_try_is_too_large_to_explain() {
    let mut doc = Document::new();
    let points: Vec<EntityId> = (0..150)
        .map(|i| doc.add_point(v(f64::from(i) * 2.0, (f64::from(i) * 0.7).sin())))
        .collect();
    for w in points.windows(2) {
        let value = doc.point(w[0]).unwrap().distance(doc.point(w[1]).unwrap());
        add(
            &mut doc,
            Constraint::Distance {
                a: w[0],
                b: w[1],
                value,
            },
        );
    }
    let at = doc.point(points[0]).unwrap();
    add(
        &mut doc,
        Constraint::Fix {
            point: points[0],
            at,
        },
    );
    // Straight at the fixed end: held by the one length between them.
    let toward = doc.point(points[0]).unwrap() - doc.point(points[1]).unwrap();
    assert_eq!(
        why_held(&doc, None, &[points[1]], Some(toward)),
        Hold::TooLarge
    );
}

/// Perf baseline: a rigid triangulated strip of 70 points (139 lengths, two fixes), one part
/// of 140 unknowns, asked about its far end. Every relation is tried, twice over at most.
#[test]
#[ignore = "perf baseline: run with --release --ignored --nocapture"]
fn perf_why_held_on_a_rigid_strip() {
    let mut doc = Document::new();
    let points: Vec<EntityId> = (0..70)
        .map(|i| doc.add_point(v(f64::from(i) * 5.0, if i % 2 == 0 { 0.0 } else { 4.0 })))
        .collect();
    let length = |doc: &Document, a: EntityId, b: EntityId| {
        doc.point(a).unwrap().distance(doc.point(b).unwrap())
    };
    for i in 1..points.len() {
        for back in [1, 2] {
            if i >= back {
                let (a, b) = (points[i - back], points[i]);
                let value = length(&doc, a, b);
                add(&mut doc, Constraint::Distance { a, b, value });
            }
        }
    }
    for &p in &points[..2] {
        let at = doc.point(p).unwrap();
        add(&mut doc, Constraint::Fix { point: p, at });
    }
    let last = *points.last().unwrap();
    let t = std::time::Instant::now();
    let h = held(why_held(&doc, None, &[last], Some(DVec2::Y)));
    let took = t.elapsed();
    println!(
        "why_held, rigid strip of 70 points: {took:?} ({} holders, {} releases)",
        h.holders.len(),
        h.releases.len()
    );
    assert!(took.as_secs_f64() < 2.0, "{took:?}");
}
