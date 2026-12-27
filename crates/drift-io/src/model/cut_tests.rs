//! A section's cut, shown and dragged: on the sheet and on the model.

use super::*;

/// A shaft on end, 40 high: radius 10 up to 20, then 6.
fn stepped() -> Mesh {
    shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96)
}

fn view(set: &ViewSet, side: Side) -> &Placed {
    set.views.iter().find(|v| v.side == side).unwrap()
}

#[test]
fn a_cut_is_said_as_a_height_or_a_distance_in() {
    let size = DVec3::new(120.0, 80.0, 103.0);
    let plan = Cut::new(Side::SectionPlan, size).unwrap();
    assert_eq!(plan.depth, 103.0);
    assert!(
        (plan.length(0.75) - 25.75).abs() < 1e-12,
        "above the bottom"
    );
    let front = Cut::new(Side::SectionFront, size).unwrap();
    assert!(
        (front.length(0.25) - 20.0).abs() < 1e-12,
        "in from the front"
    );
    let side = Cut::new(Side::SectionSide, size).unwrap();
    assert!(
        (side.length(0.25) - 30.0).abs() < 1e-12,
        "in from the right"
    );
    for cut in [plan, front, side] {
        for through in [0.0, 0.1, 0.5, 1.0] {
            assert!((cut.through(cut.length(through)) - through).abs() < 1e-12);
        }
        // Past either end is the end.
        assert_eq!(cut.through(-5.0), cut.through(0.0));
        assert_eq!(cut.through(1e9), cut.through(cut.depth));
    }
    assert!(Cut::new(Side::Front, size).is_none());
    assert!(Cut::new(Side::SectionPlan, DVec3::new(1.0, 1.0, 0.0)).is_none());
}

#[test]
fn a_cut_shows_as_a_line_across_the_views_that_see_it_edge_on() {
    let mut o = Options::new("m.stl");
    o.sides = Side::ALL.into();
    for angle in [Angle::Third, Angle::First] {
        o.angle = angle;
        let set = views(&stepped(), &o).unwrap();
        let plan = Cut::new(Side::SectionPlan, set.size).unwrap();
        // 10 above the bottom, of 40.
        let through = plan.through(10.0);
        for side in [Side::Front, Side::Right, Side::Left, Side::Back] {
            let v = view(&set, side);
            let line = plan.line(through, v, 3.0).unwrap();
            // Level, 10 above the view's foot, across it and 3 over at each end.
            assert_eq!(line.a.y, line.b.y, "{side:?}");
            assert!(
                (line.a.y - (v.bounds.min.y + 10.0)).abs() < 1e-9,
                "{side:?}"
            );
            let (lo, hi) = (line.a.x.min(line.b.x), line.a.x.max(line.b.x));
            assert!((lo - (v.bounds.min.x - 3.0)).abs() < 1e-9);
            assert!((hi - (v.bounds.max.x + 3.0)).abs() < 1e-9);
            // Its looker is above.
            assert_eq!(line.toward, DVec2::Y);
        }
        // Not where it is seen flat on, in its own view, or in the isometric one.
        for side in [Side::Top, Side::Bottom, Side::SectionPlan, Side::Isometric] {
            assert!(plan.line(through, view(&set, side), 3.0).is_none());
        }
        // From the front, 5 in: on the top view 5 up from its near edge (the front is at its
        // foot), on the right view 5 in from the side the front is on.
        let front = Cut::new(Side::SectionFront, set.size).unwrap();
        let through = front.through(5.0);
        let top = view(&set, Side::Top);
        let line = front.line(through, top, 0.0).unwrap();
        assert!((line.a.y - (top.bounds.min.y + 5.0)).abs() < 1e-9);
        assert_eq!(line.toward, DVec2::NEG_Y);
        let right = view(&set, Side::Right);
        let line = front.line(through, right, 0.0).unwrap();
        assert_eq!(line.a.x, line.b.x);
        assert!((line.a.x - (right.bounds.min.x + 5.0)).abs() < 1e-9);
        assert!(front.line(through, view(&set, Side::Front), 0.0).is_none());
        assert!(front.line(through, view(&set, Side::Back), 0.0).is_none());
        // From the right, 4 in: on the front view 4 in from its right.
        let side = Cut::new(Side::SectionSide, set.size).unwrap();
        let v = view(&set, Side::Front);
        let line = side.line(side.through(4.0), v, 0.0).unwrap();
        assert!((line.a.x - (v.bounds.max.x - 4.0)).abs() < 1e-9);
        assert_eq!(line.toward, DVec2::X);
    }
}

/// Dragging the line moves the cut as far as the pointer went, and the section drawn is the
/// one cut there.
#[test]
fn a_line_dragged_on_the_sheet_moves_the_cut_by_as_much() {
    let m = stepped();
    let mut o = Options::new("m.stl");
    o.sides = BTreeSet::from([Side::Front, Side::SectionPlan]);
    let set = views(&m, &o).unwrap();
    let plan = Cut::new(Side::SectionPlan, set.size).unwrap();
    let front = view(&set, Side::Front);
    let from = o.cut(Side::SectionPlan);
    let line = plan.line(from, front, 0.0).unwrap();
    let cut_radius = |o: &Options| {
        let set = views(&m, o).unwrap();
        let radii: Vec<f64> = view(&set, Side::SectionPlan)
            .shapes
            .iter()
            .filter_map(|(s, ink)| match s {
                Shape::Circle { radius, .. } if *ink == Ink::Cut => Some(*radius),
                _ => None,
            })
            .collect();
        assert_eq!(radii.len(), 1, "{radii:?}");
        radii[0]
    };
    // From the middle (20 up): 8 down the sheet is 12 up the shaft, where it is 10 thick; 8 up
    // is 28, where it is 6. Sideways changes nothing.
    for (by, height, radius) in [
        (DVec2::new(3.0, -8.0), 12.0, 10.0),
        (DVec2::new(-50.0, 8.0), 28.0, 6.0),
        (DVec2::new(9.0, 0.0), 20.0, 6.0),
    ] {
        let through = plan.moved(from, line.toward, by).unwrap();
        assert!((plan.length(through) - height).abs() < 1e-9, "{by}");
        // The line is where the pointer took it.
        let now = plan.line(through, front, 0.0).unwrap();
        assert!((now.a.y - (line.a.y + by.y)).abs() < 1e-9);
        if height != 20.0 {
            o.cuts.insert(Side::SectionPlan, through);
            assert!((cut_radius(&o) - radius).abs() < 1e-6, "{by}");
        }
    }
    // It stops at the model's ends.
    let top = plan
        .moved(from, line.toward, DVec2::new(0.0, 500.0))
        .unwrap();
    assert_eq!(plan.length(top), 40.0);
    let foot = plan
        .moved(from, line.toward, DVec2::new(0.0, -500.0))
        .unwrap();
    assert_eq!(plan.length(foot), 0.0);
    // Scaled as the sheet is shown (3 pixels to a millimetre, y down): the same.
    let on_screen = DVec2::new(line.toward.x, -line.toward.y) * 3.0;
    let through = plan.moved(from, on_screen, DVec2::new(0.0, 24.0)).unwrap();
    assert!((plan.length(through) - 12.0).abs() < 1e-9);
    // Seen flat on there is no way to drag it.
    assert!(
        plan.moved(from, DVec2::ZERO, DVec2::new(0.0, 24.0))
            .is_none()
    );
}

#[test]
fn a_dragged_cut_stops_at_round_lengths_and_at_its_ends() {
    let cut = Cut::new(Side::SectionFront, DVec3::new(120.0, 80.0, 103.0)).unwrap();
    // A millimetre nearer the looker is a pixel to the left; steps of 5.
    let toward = DVec2::NEG_X;
    let at = |by: f64| {
        let through = cut
            .moved_by_steps(0.5, toward, DVec2::new(by, 0.0), 5.0)
            .unwrap();
        cut.length(through)
    };
    assert!((at(0.0) - 40.0).abs() < 1e-9);
    assert!((at(3.4) - 45.0).abs() < 1e-9);
    assert!((at(-11.0) - 30.0).abs() < 1e-9);
    assert!((at(2.0) - 40.0).abs() < 1e-9);
    // (80 isn't a step of 3, but the end is reached.)
    let end = cut
        .moved_by_steps(0.5, toward, DVec2::new(100.0, 0.0), 3.0)
        .unwrap();
    assert_eq!(cut.length(end), 80.0);
    let whole = cut.moved_by_steps(0.5, toward, DVec2::new(3.4, 0.0), 0.0);
    assert!((cut.length(whole.unwrap()) - 43.4).abs() < 1e-9);
}

/// The pane on the model is the plane the line on the sheet shows, however the model is
/// turned and whatever its unit.
#[test]
fn the_pane_through_the_model_is_where_the_line_on_the_sheet_is() {
    let m = stepped();
    let slanted = Turn::NONE.facing(DVec3::new(0.3, -1.0, 0.2).normalize());
    assert!(!slanted.is_square());
    for (turn, unit) in [
        (Turn::NONE, 1.0),
        (Turn::Y_UP, 25.4),
        (Turn::NONE.rolled(true), 1000.0),
        (slanted, 10.0),
    ] {
        let mut o = Options::new("m.stl");
        o.turn = turn;
        o.unit_mm = unit;
        o.sides = Side::ALL.into();
        let set = views(&m, &o).unwrap();
        let (lo, hi) = m.bounds();
        let middle = (lo + hi) * 0.5;
        for side in [Side::SectionFront, Side::SectionSide, Side::SectionPlan] {
            let cut = Cut::new(side, set.size).unwrap();
            let through = 0.3;
            let pane = set.framing().pane(&cut, through, 1.0);
            // Its corners in the file, as the views have them.
            for by in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
                let p = set.frame.place(middle + pane.corner(by));
                for on in [Side::Front, Side::Top, Side::Right] {
                    let v = view(&set, on);
                    let Some(line) = cut.line(through, v, 0.0) else {
                        continue;
                    };
                    // On the line, at one of its ends.
                    let at = v.bounds.center() + on.camera().flat(p);
                    let end = at.distance(line.a).min(at.distance(line.b));
                    assert!(end < 1e-6 * unit, "{side:?} in {on:?}: {end}");
                }
                // The section's own view sees it whole: at the corners of its box.
                let own = side.camera().flat(p).abs();
                let half = view(&set, side).bounds.size() * 0.5;
                assert!(own.distance(half) < 1e-6 * unit, "{side:?}");
            }
            // A millimetre towards the looker is one, in the file's units.
            assert!((pane.toward.length() * unit - 1.0).abs() < 1e-9);
            let nearer = set.frame.place(middle + pane.middle + pane.toward);
            let was = set.frame.place(middle + pane.middle);
            assert!((nearer - was).distance(side.camera().toward) < 1e-9);
        }
    }
}

/// On the picture of the model: clear of it in front and beside, gone behind it, with a line
/// where it goes in. Dragging its corner along the way it moves takes the cut with it.
#[test]
fn the_pane_shows_through_the_solid_and_is_dragged_in_the_picture() {
    let m = boxed(DVec3::splat(-10.0), DVec3::splat(10.0));
    let faces = Faces::new(&m);
    let solid = Solid::new(&m, &faces);
    let lens = Lens {
        camera: Side::Isometric.camera(),
        px: 100.0 / solid.radius(),
        middle: DVec2::splat(100.0),
        size: [200, 200],
    };
    let shot = Shot::new(&m, &faces, &solid, &lens);
    let mut o = Options::new("m.stl");
    o.sides = BTreeSet::from([Side::SectionPlan]);
    let set = views(&m, &o).unwrap();
    let cut = Cut::new(Side::SectionPlan, set.size).unwrap();
    let pane = set.framing().pane(&cut, 0.5, 1.2);
    let veil = shot.veiled(&solid, &lens, &pane);
    let count = |what: Veil| veil.iter().filter(|v| **v == what).count();
    let (clear, behind, rim, line) = (
        count(Veil::Clear),
        count(Veil::Behind),
        count(Veil::Rim),
        count(Veil::Cut),
    );
    assert!(clear > 1000 && behind > 1000, "{clear} {behind}");
    assert!(rim > 100 && line > 50, "{rim} {line}");
    // Level through the middle, seen from above: the top half of the box hides all of it but
    // what stands out round the box.
    let at = |x: usize, y: usize| veil[y * 200 + x];
    assert_eq!(at(100, 80), Veil::Behind);
    assert_eq!(at(100, 125), Veil::Behind);
    assert_eq!(at(100, 151), Veil::Clear);
    assert_eq!(at(3, 3), Veil::None);
    // The line it cuts is on the model: where the picture has a face.
    for (k, v) in veil.iter().enumerate() {
        if *v == Veil::Cut {
            assert!(shot.faces[k] != 0);
        }
    }
    // Edge-on there is nothing to show.
    let level = Lens {
        camera: Side::Front.camera(),
        ..lens
    };
    let flat = Shot::new(&m, &faces, &solid, &level);
    assert!(
        flat.veiled(&solid, &level, &pane)
            .iter()
            .all(|v| *v == Veil::None)
    );

    // Dragged: where a millimetre towards its looker goes in the picture, in pixels.
    let toward = lens.camera.flat(pane.toward) * lens.px;
    let toward = DVec2::new(toward.x, -toward.y);
    assert!(toward.x.abs() < 1e-9 && toward.y < 0.0, "up the picture");
    let corner = solid.placed(&lens, pane.corner([1.0, -1.0]));
    for by in [DVec2::new(0.0, -20.0), DVec2::new(15.0, 30.0)] {
        let through = cut.moved(0.5, toward, by).unwrap();
        let now = set.framing().pane(&cut, through, 1.2);
        let went = solid.placed(&lens, now.corner([1.0, -1.0])) - corner;
        // The corner goes with the pointer, as far as it can along its way.
        assert!(
            (went.y - by.y).abs() < 1e-6 && went.x.abs() < 1e-6,
            "{went}"
        );
    }
}
