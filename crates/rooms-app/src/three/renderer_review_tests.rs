//! More of the 3D view drawn for real: the cut of an elevation in a house of more than one
//! room, and a screen of two pixels to the point.

use super::*;

const BLUE: [f32; 4] = [0.20, 0.30, 0.75, 1.0];

fn is_blue(c: [f32; 3]) -> bool {
    c[2] - c[0] > 0.25
}

/// A tall blue cabinet in the next room south, between an elevation's viewer and the room.
fn with_a_neighbour(h: &mut Harness<'_, App>) {
    h.state_mut().scene.add_box(
        DVec3::new(30.0, -70.0, 0.0),
        DVec3::new(100.0, -40.0, 100.0),
        BLUE,
        Some(Ref::Item(ItemId(9))),
    );
}

const CUT: (DVec3, DVec2) = (DVec3::new(0.0, 0.0, 0.0), DVec2::Y);

#[test]
fn an_elevation_is_cut_at_the_near_side_of_its_room() {
    let Some(mut h) = harness() else { return };
    with_a_neighbour(&mut h);
    h.state_mut().camera.set(elevation());
    let at = |c: &Camera, x: f64, y: f64, z: f64| c.project(DVec3::new(x, y, z), view()).unwrap();
    let pick = |h: &Harness<'_, App>, p: Pos2| {
        let s = h.state();
        s.scene.pick(&s.camera.ray(p, view())).map(|hit| hit.0)
    };

    // Uncut, a flat view sees the neighbour's cabinet in front of everything.
    let uncut = shoot(&mut h, "three_cut_0_without.png");
    let camera = h.state().camera.clone();
    let vanity = at(&camera, 44.0, 74.0, 18.0);
    let top = at(&camera, 80.0, -70.0, 100.0);
    assert!(is_blue(uncut.pos(vanity)), "{:?}", uncut.pos(vanity));
    assert!(uncut.darkest(top, 1) < 0.6);
    assert_eq!(pick(&h, vanity), Some(Ref::Item(ItemId(9))));

    // Cut at the room's near face, it is the room alone: no cabinet, none of its edges,
    // and a click goes to what is seen.
    h.state_mut().camera.set_cut(Some(CUT));
    let cut = shoot(&mut h, "three_cut_1_with.png");
    assert!(is_wood(cut.pos(vanity)), "{:?}", cut.pos(vanity));
    assert!(
        cut.darkest(top, 2) > 0.75,
        "an edge of what was cut away is still drawn: {}",
        cut.darkest(top, 2)
    );
    assert!(!cut.image.iter().any(|p| {
        is_blue([
            f32::from(p[0]) / 255.0,
            f32::from(p[1]) / 255.0,
            f32::from(p[2]) / 255.0,
        ])
    }));
    assert_eq!(pick(&h, vanity), Some(Ref::Item(ItemId(1))));
    assert_eq!(pick(&h, top), Some(Ref::Wall(WallId(1))));
    // The side walls are cut through, not removed: still drawn each side of the room, with
    // the edge between wall and floor.
    let west = at(&camera, -2.25, 40.0, 60.0);
    assert!(!close(cut.pos(west), paper(), 0.012));
    // The room's own things keep their edges.
    assert!(cut.darkest(at(&camera, 44.0, 73.0, 34.0), 1) < 0.6);

    // The cut is only for the elevation it was set for: in the three-quarter view the
    // neighbour is there, and in the elevation looking the other way too.
    h.state_mut().camera.set(three_quarter());
    let persp = shoot(&mut h, "three_cut_2_persp.png");
    let camera = h.state().camera.clone();
    assert!(is_blue(persp.pos(at(&camera, 65.0, -55.0, 100.0))));
    h.state_mut().camera.set(Pose::elevation(
        DVec3::new(ROOM.x * 0.5, ROOM.y * 0.5, ROOM.z * 0.5),
        270.0,
        4.6,
    ));
    let south = shoot(&mut h, "three_cut_3_other_way.png");
    let camera = h.state().camera.clone();
    // (Seen through the doorway in the far wall.)
    assert!(is_blue(south.pos(at(&camera, 48.0, -55.0, 50.0))));
}

#[test]
fn the_cut_comes_in_as_the_view_flattens() {
    let Some(mut h) = harness() else { return };
    with_a_neighbour(&mut h);
    h.state_mut().camera.set(three_quarter());
    h.state_mut().camera.set_cut(Some(CUT));
    h.state_mut().camera.go(elevation(), 0.7);
    let blue = |pic: &Picture| {
        pic.image
            .iter()
            .filter(|p| i32::from(p[2]) - i32::from(p[0]) > 64)
            .count()
    };
    // Turning: the neighbour is whole. Flattening: going. Arrived: gone.
    let mut counts = Vec::new();
    for (i, t) in [0.1, 0.3, 0.12, 0.06, 0.06, 0.03, 0.1].iter().enumerate() {
        h.state_mut().camera.tick(*t);
        let pic = shoot(&mut h, &format!("three_cut_move_{i}.png"));
        counts.push(blue(&pic));
    }
    assert!(!h.state().camera.moving());
    assert!(counts[0] > 2000, "{counts:?}");
    assert_eq!(counts[6], 0, "{counts:?}");
    assert!(
        counts.windows(2).skip(1).all(|w| w[1] <= w[0]),
        "the neighbour comes back mid-move: {counts:?}"
    );
    // It goes by degrees, not all on the last frame.
    assert!(
        counts[5] < counts[1] / 2,
        "the cut pops on the last frame: {counts:?}"
    );
}

#[test]
fn two_pixels_to_the_point_is_the_same_picture_twice_as_fine() {
    if !crate::test_gpu::available() {
        return;
    }
    let mut h = Harness::builder()
        .with_size([W, H])
        .with_pixels_per_point(2.0)
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| App::new(cc));
    h.step();
    h.state_mut().camera.set(elevation());
    let pic = shoot(&mut h, "three_elevation_2x.png");
    assert_eq!((pic.width, pic.height), (1920, 1200));
    let camera = h.state().camera.clone();
    let at = |x: f64, y: f64, z: f64| {
        let p = camera.project(DVec3::new(x, y, z), view()).unwrap();
        Pos2::new(p.x * 2.0, p.y * 2.0)
    };
    // Things are where the points say, times two.
    assert!(is_wood(pic.pos(at(44.0, 74.0, 18.0))));
    assert!(close(pic.pos(at(66.0, 0.0, 118.0)), paper(), 0.012));
    // The counter's top edge is inked there, about 1.2 points (2.4 pixels) wide: dark on
    // the line, clear four pixels either side.
    let edge = at(44.0, 73.0, 34.0);
    assert!(pic.darkest(edge, 1) < 0.45, "{}", pic.darkest(edge, 1));
    let dark = (-8..=8)
        .filter(|dy| pic.luma(edge.x as i32, edge.y as i32 + dy) < 0.5)
        .count();
    assert!((2..=4).contains(&dark), "an edge {dark} pixels wide");
    // The same picture as at one pixel to the point: each point's four pixels average to
    // nearly what the coarse picture has there, away from edges.
    let mut coarse = harness().unwrap();
    coarse.state_mut().camera.set(elevation());
    let one = shoot(&mut coarse, "three_elevation_1x.png");
    for (x, y, z) in [(44.0, 74.0, 18.0), (88.0, 96.0, 60.0), (120.0, 72.0, 40.0)] {
        let fine = pic.pos(at(x, y, z));
        let p = camera.project(DVec3::new(x, y, z), view()).unwrap();
        assert!(close(fine, one.pos(p), 0.012), "{fine:?} at {x},{y},{z}");
    }
}
