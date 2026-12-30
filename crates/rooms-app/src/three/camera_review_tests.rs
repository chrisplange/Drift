//! More tests of the camera: moves taken over at awkward moments, the model's elevations,
//! and the cut of a flat view.

use super::*;
use eframe::egui::{pos2, vec2};

const W: f32 = 1600.0;
const H: f32 = 900.0;

fn rect() -> Rect {
    Rect::from_min_size(pos2(40.0, 30.0), vec2(W, H))
}

fn camera(pose: Pose) -> Camera {
    let mut c = Camera::new(pose);
    c.set_viewport(vec2(W, H));
    c
}

fn same(a: &Rig, b: &Rig) {
    assert!((a.target - b.target).length() < 1e-6, "{a:?}\n{b:?}");
    assert!((a.forward - b.forward).length() < 1e-9, "{a:?}\n{b:?}");
    assert!((a.up - b.up).length() < 1e-9, "{a:?}\n{b:?}");
    assert!(
        (a.half_height / b.half_height - 1.0).abs() < 1e-9,
        "{a:?}\n{b:?}"
    );
    assert!(
        (a.inv_distance - b.inv_distance).abs() < 1e-9 * a.inv_distance.max(1e-3),
        "{a:?}\n{b:?}"
    );
}

#[test]
fn a_move_taken_over_at_any_moment_starts_from_where_it_was() {
    // Esc, or a click on another wall, can come at any frame of a move: also late in the
    // flatten, when the field of view is a fraction of a degree and the eye is miles off.
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let persp = flat.persp_matching(f64::from(H), 55.0, 35.0, 45.0);
    let other = Pose::elevation(DVec3::new(10.0, 40.0, 48.0), 0.0, 5.0);
    let plan = Pose::plan(DVec2::new(10.0, 10.0), 3.0);
    for (from, to) in [(persp, flat), (flat, persp)] {
        for next in [persp, flat, other, plan] {
            for step in 1..70 {
                let mut c = camera(from);
                c.go(to, 0.7);
                c.tick(0.01 * f64::from(step));
                let before = c.rig();
                let p = DVec3::new(100.0, 60.0, 20.0);
                let at = c.project(p, rect());
                c.go(next, 0.5);
                same(&before, &c.rig());
                assert_eq!(at, c.project(p, rect()), "step {step}");
                // And it still arrives.
                assert!(!c.tick(0.6));
                assert_eq!(c.current(), next);
            }
        }
    }
}

#[test]
fn a_move_never_jumps_between_frames() {
    // No frame of a move puts a point of the room far from where the frame before had it.
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let persp = flat.persp_matching(f64::from(H), 55.0, 35.0, 45.0);
    let plan = Pose::plan(DVec2::new(66.0, 48.0), 6.0);
    for (from, to) in [(persp, flat), (flat, persp), (plan, persp), (plan, flat)] {
        let mut c = camera(from);
        c.go(to, 0.7);
        let p = DVec3::new(100.0, 60.0, 20.0);
        let mut last = c.project(p, rect()).unwrap();
        let mut most = 0.0f32;
        for _ in 0..700 {
            c.tick(0.001);
            let now = c.project(p, rect()).unwrap();
            most = most.max((now - last).length());
            last = now;
        }
        assert!(!c.moving());
        // (The curve starts fast: about 4 times the average speed.)
        assert!(most < 8.0, "{from:?} to {to:?}: a step of {most} points");
    }
}

#[test]
fn a_move_of_no_length_or_endless_length_is_being_there() {
    let a = Pose::plan(DVec2::ZERO, 2.0);
    let b = Pose::three_quarter(DVec3::ZERO, 200.0, 30.0);
    for seconds in [f64::INFINITY, f64::NAN, 0.0, -1.0, f64::NEG_INFINITY] {
        let mut c = camera(a);
        c.go(b, seconds);
        assert!(!c.moving(), "{seconds}");
        assert_eq!(c.current(), b);
    }
    // A frame that took for ever ends the move; a nonsense one doesn't run it backwards.
    let mut c = camera(a);
    c.go(b, 0.7);
    assert!(c.tick(f64::NAN));
    assert!(c.tick(-5.0));
    assert_eq!(c.progress(), 0.0);
    assert!(!c.tick(f64::INFINITY));
    assert_eq!(c.current(), b);
}

#[test]
fn far_out_and_close_in_flat_views_orbit_without_a_jump() {
    // Orbiting out of a flat view at the ends of its zoom keeps the size on screen.
    for ppi in [0.02, 0.05, 40.0, 400.0, 2000.0] {
        let mut c = camera(Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, ppi));
        let before = c.rig();
        c.orbit(vec2(0.0, 0.0));
        let start = c.rig();
        same(&before, &start);
        while c.tick(0.01) {}
        let after = c.rig();
        assert!(
            (after.half_height / before.half_height - 1.0).abs() < 1e-6,
            "{ppi}: {} then {}",
            before.half_height,
            after.half_height
        );
    }
}

#[test]
fn an_elevation_pose_from_the_model_s_elevation_matches_its_drawing() {
    // The drawing of an elevation is in (u, z) with u = (p - origin) · right; a 2D view of
    // it centred on (cu, cz) and the pose made from the same numbers put a model point in
    // the same place.
    for dir in [0, 90, 180, 270, 45] {
        let look = DVec2::from_angle(f64::from(dir).to_radians());
        let e = rooms_model::derive::Elevation {
            room: rooms_model::RoomId(1),
            dir,
            look,
            right: DVec2::new(look.y, -look.x),
            origin: DVec2::new(31.0, -12.0),
            width: 132.0,
            height: 108.0,
            depth: 96.0,
            faces: Vec::new(),
        };
        let view = crate::canvas::View2d {
            center: DVec2::new(66.0, 54.0),
            px_per_inch: 6.5,
        };
        let c = camera(Pose::elevation_at(
            e.origin,
            f64::from(e.dir),
            view.center,
            view.px_per_inch,
        ));
        for (u, depth, z) in [(0.0, 0.0, 0.0), (132.0, 96.0, 108.0), (40.0, 20.0, 34.0)] {
            let p = e.to_plan(u, depth).extend(z);
            let want = view.to_screen(rect(), DVec2::new(u, z));
            let got = c.project(p, rect()).unwrap();
            assert!(
                (got - want).length() < 0.5,
                "dir {dir}: {got:?} for {want:?}"
            );
            // Farther into the room is farther from the viewer: depth is along the look.
            let origin = e.origin.extend(0.0);
            assert!(((p - origin).dot(c.rig().forward) - depth).abs() < 1e-9);
        }
        assert!((c.rig().forward.truncate() - e.look).length() < 1e-12);
        assert!((c.rig().right.truncate() - e.right).length() < 1e-12);
    }
}

#[test]
fn the_cut_is_in_force_only_square_on_and_flat() {
    let center = DVec3::new(66.0, 48.0, 54.0);
    let flat = Pose::elevation(center, 90.0, 5.0);
    let cut = Some((DVec3::new(0.0, 0.0, 0.0), DVec2::Y));
    let reach = (center, 400.0);
    let near = |c: &Camera| c.depth_range(&c.rig(), reach.0, reach.1).0;

    // No cut: the whole model. Cut: from the plane, 48 inches before the target.
    let mut c = camera(flat);
    assert!((near(&c) + 400.0).abs() < 1e-9);
    c.set_cut(cut);
    assert!((near(&c) + 48.0).abs() < 1e-9, "{}", near(&c));
    // A ray under a point starts at the cut, so nothing before it is picked.
    let ray = c.ray(rect().center(), rect());
    assert!(ray.origin.y.abs() < 1e-9 && ray.dir.y > 0.999, "{ray:?}");
    // Through the matrix the GPU gets: a point before the cut is out (depth below 0), one
    // past it is in.
    c.set_reach(reach.0, reach.1);
    let depth = |c: &Camera, p: DVec3| {
        let clip = c.view_proj_in(rect().size()) * p.extend(1.0);
        clip.z / clip.w
    };
    assert!(depth(&c, DVec3::new(50.0, -20.0, 30.0)) < 0.0);
    let inside = depth(&c, DVec3::new(50.0, 20.0, 30.0));
    assert!(inside > 0.0 && inside < 1.0);

    // Other flat views aren't cut: the plan, the elevation the other way, one side-on.
    for pose in [
        Pose::plan(center.truncate(), 5.0),
        Pose::elevation(center, 270.0, 5.0),
        Pose::elevation(center, 0.0, 5.0),
        Pose::elevation(center, 75.0, 5.0),
    ] {
        c.set(pose);
        assert_eq!(
            near(&c),
            c.rig().depth_range(reach.0, reach.1).0,
            "{pose:?}"
        );
    }
    // Nor an ordinary perspective view looking the same way.
    c.set(flat.persp_matching(f64::from(H), 90.0, 0.0, FOV));
    let rig = c.rig();
    assert_eq!(near(&c), rig.depth_range(reach.0, reach.1).0);

    // Over a move into the elevation the nearest depth drawn only ever comes forward,
    // never past the cut, and ends on it; the eye is never past it.
    c.set(Pose::three_quarter(center, 190.0, 58.0));
    c.go(flat, 0.7);
    let mut last = f64::NEG_INFINITY;
    while c.tick(0.005) {
        let rig = c.rig();
        let n = near(&c);
        let plain = rig.depth_range(reach.0, reach.1).0;
        assert!(n >= plain - 1e-9);
        if rig.fov() < 20.0 {
            let cut_depth = (DVec3::ZERO - rig.target).dot(rig.forward);
            assert!(n <= cut_depth + 1e-6, "{n} past the cut at {cut_depth}");
            assert!(n >= last - 0.5, "the cut goes back: {last} then {n}");
            last = n;
        }
    }
    assert!((near(&c) + 48.0).abs() < 1e-9);
    // Nonsense is no cut.
    c.set_cut(Some((DVec3::NAN, DVec2::Y)));
    assert!((near(&c) + 400.0).abs() < 1e-9);
    c.set_cut(Some((DVec3::ZERO, DVec2::ZERO)));
    assert!((near(&c) + 400.0).abs() < 1e-9);
}
