//! Sections: what is cut, and its hatch.

use super::*;

#[test]
fn a_section_cuts_two_hatched_pieces_with_the_hole_open_between() {
    let v = only(&plate(), Side::SectionFront);
    assert_eq!(v.cut.len(), 2);
    let cut = of(&v, Ink::Cut);
    assert_eq!(cut.len(), 8, "{cut:?}");
    assert!((total(&cut) - 2.0 * 2.0 * (35.0 + 20.0)).abs() < 1e-6);
    // The back of the hole's rims, between the pieces.
    assert!((total(&of(&v, Ink::Visible)) - 60.0).abs() < 1e-3);
    // Cut level, the hole is a hole in the hatch.
    let v = only(&plate(), Side::SectionPlan);
    assert_eq!(v.cut.len(), 1);
    assert_eq!(v.cut[0].len(), 2);
    assert!(
        matches!(v.cut[0][1][..], [Shape::Circle { radius, .. }] if (radius - 15.0).abs() < 1e-6)
    );
}

#[test]
fn a_cut_level_with_a_shoulder_draws_its_circle_once() {
    let m = shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96);
    let v = only(&m, Side::SectionPlan);
    let radii: Vec<(f64, Ink)> = v
        .shapes
        .iter()
        .map(|(s, ink)| match s {
            Shape::Circle { radius, .. } => ((radius * 1e6).round() / 1e6, *ink),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(radii.len(), 2, "{radii:?}");
    assert!(radii.contains(&(6.0, Ink::Cut)) && radii.contains(&(10.0, Ink::Visible)));
    assert_eq!(v.cut.len(), 1);
}

#[test]
fn each_section_cuts_where_it_is_told_to() {
    // A shaft on end: radius 10 up to 20, then 6 up to 40.
    let m = shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96);
    let mut o = Options::new("m.stl");
    o.sides = BTreeSet::from([Side::SectionFront, Side::SectionPlan]);
    let drawn = |o: &Options| {
        let set = views(&m, o).unwrap();
        placed_ok(&set);
        let of = |side: Side| set.views.iter().find(|v| v.side == side).unwrap().clone();
        (of(Side::SectionFront), of(Side::SectionPlan))
    };
    let cut_circle = |v: &Placed| match of(v, Ink::Cut)[..] {
        [Shape::Circle { radius, .. }] => radius,
        ref other => panic!("{other:?}"),
    };
    let (front, _) = drawn(&o);
    // From above: 10 up is three quarters of the way down.
    for (through, radius) in [(0.75, 10.0), (0.25, 6.0)] {
        o.cuts.insert(Side::SectionPlan, through);
        let (same, plan) = drawn(&o);
        assert!((cut_circle(&plan) - radius).abs() < 1e-6, "{through}");
        assert_eq!(same, front, "the other section stays");
    }
}
