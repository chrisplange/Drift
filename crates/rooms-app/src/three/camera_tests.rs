//! Tests of the camera's maths.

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

/// Where the 2D canvas, centred on `center` at `px_per_inch`, puts the drawing point `p`.
fn view2d(center: DVec2, px_per_inch: f64, p: DVec2, rect: Rect) -> DVec2 {
    let view = crate::canvas::View2d {
        center,
        px_per_inch,
    };
    let at = view.to_screen(rect, p);
    DVec2::new(f64::from(at.x), f64::from(at.y))
}

/// The same through the f32 matrix the renderer is given.
fn through_gpu_matrix(c: &Camera, p: DVec3, rect: Rect) -> DVec2 {
    let clip = c.view_proj(rect.width() / rect.height()) * p.as_vec3().extend(1.0);
    let ctr = rect.center();
    DVec2::new(
        f64::from(ctr.x + clip.x / clip.w * rect.width() * 0.5),
        f64::from(ctr.y - clip.y / clip.w * rect.height() * 0.5),
    )
}

fn dist(a: Pos2, b: DVec2) -> f64 {
    (DVec2::new(f64::from(a.x), f64::from(a.y)) - b).length()
}

#[test]
fn a_plan_pose_draws_points_where_the_2d_view_does() {
    let center = DVec2::new(412.5, -230.25);
    let ppi = 3.7;
    let c = camera(Pose::plan(center, ppi));
    for (x, y, z) in [
        (412.5, -230.25, 0.0),
        (200.0, -120.0, 0.0),
        (628.0, -351.0, 96.0),
        (196.5, -340.0, 34.5),
        (500.0, -200.0, -6.0),
    ] {
        let p = DVec3::new(x, y, z);
        let want = view2d(center, ppi, p.truncate(), rect());
        let got = c.project(p, rect()).unwrap();
        assert!(dist(got, want) < 0.5, "{p}: {got:?} for {want}");
        assert!(
            (through_gpu_matrix(&c, p, rect()) - want).length() < 0.5,
            "{p} on the GPU"
        );
    }
}

#[test]
fn an_elevation_pose_draws_points_where_the_2d_view_does() {
    // Looking along each of the four ways and one askew, as the model's elevations do:
    // u = (p - origin) · right with right = (look.y, -look.x), and z up.
    for dir in [90.0f64, 0.0, 270.0, 180.0, 37.0] {
        let look = DVec2::new(dir.to_radians().cos(), dir.to_radians().sin());
        let right = DVec2::new(look.y, -look.x);
        let origin = DVec2::new(120.0, 80.0);
        // The view is centred on (u, z) = (66, 48) of the elevation.
        let (cu, cz, ppi) = (66.0, 48.0, 7.25);
        let center = (origin + right * cu).extend(cz);
        let c = camera(Pose::elevation(center, dir, ppi));
        for (x, y, z) in [
            (120.0, 80.0, 0.0),
            (250.0, 10.0, 108.0),
            (60.0, 141.0, 34.0),
        ] {
            let p = DVec3::new(x, y, z);
            let u = (p.truncate() - origin).dot(right);
            let want = view2d(DVec2::new(cu, cz), ppi, DVec2::new(u, z), rect());
            let got = c.project(p, rect()).unwrap();
            assert!(dist(got, want) < 0.5, "dir {dir}, {p}: {got:?} for {want}");
            assert!(
                (through_gpu_matrix(&c, p, rect()) - want).length() < 0.5,
                "dir {dir}, {p} on the GPU"
            );
        }
        // And it looks the way the elevation does.
        let rig = c.rig();
        assert!((rig.forward - look.extend(0.0)).length() < 1e-12);
    }
}

#[test]
fn a_flat_pose_keeps_its_zoom_whatever_the_view_size() {
    let c = Camera::new(Pose::plan(DVec2::ZERO, 4.0));
    for (w, h) in [(1600.0, 900.0), (800.0, 1200.0), (333.0, 211.0)] {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
        let a = c.project(DVec3::ZERO, r).unwrap();
        let b = c.project(DVec3::new(10.0, 0.0, 0.0), r).unwrap();
        assert!((b.x - a.x - 40.0).abs() < 1e-3 && (b.y - a.y).abs() < 1e-3);
        assert!((a - r.center()).length() < 1e-3);
    }
}

#[test]
fn a_perspective_pose_looks_along_its_yaw_with_z_up() {
    let target = DVec3::new(10.0, 20.0, 30.0);
    let c = camera(Pose::Persp {
        target,
        yaw: 90.0,
        pitch: 0.0,
        distance: 200.0,
        fov: 45.0,
    });
    let rig = c.rig();
    assert!(
        (rig.forward - DVec3::Y).length() < 1e-12,
        "yaw 90 looks north"
    );
    assert!(
        (rig.right - DVec3::X).length() < 1e-12,
        "east is to the right"
    );
    assert!((rig.up - DVec3::Z).length() < 1e-12);
    assert!((rig.eye().unwrap() - (target - DVec3::Y * 200.0)).length() < 1e-9);
    assert!((rig.fov() - 45.0).abs() < 1e-9);
    // The target is at the middle; something above it is above it on screen.
    assert!(dist(c.project(target, rect()).unwrap(), DVec2::new(840.0, 480.0)) < 1e-3);
    let above = c.project(target + DVec3::Z * 10.0, rect()).unwrap();
    assert!(above.y < 480.0 && (above.x - 840.0).abs() < 1e-3);
    // The top of the view at the target's distance is distance * tan(fov / 2) up.
    let top = target + DVec3::Z * 200.0 * 22.5f64.to_radians().tan();
    assert!((c.project(top, rect()).unwrap().y - 30.0).abs() < 1e-2);
    // Farther things are smaller.
    let far = c
        .project(target + DVec3::new(0.0, 100.0, 10.0), rect())
        .unwrap();
    assert!(far.y > above.y && far.y < 480.0);
    // Nothing behind the eye is drawn.
    assert!(c.project(target - DVec3::Y * 300.0, rect()).is_none());

    // Looking down 35°, z is still up on screen and right is still level.
    let c = camera(Pose::three_quarter(target, 150.0, 20.0));
    let rig = c.rig();
    assert!(rig.right.z.abs() < 1e-12 && rig.up.z > 0.0);
    assert!((rig.forward.z + 35f64.to_radians().sin()).abs() < 1e-12);
    let (r, u, f) = (rig.right, rig.up, rig.forward);
    assert!(r.dot(u).abs() < 1e-12 && r.dot(f).abs() < 1e-12 && u.dot(f).abs() < 1e-12);
    assert!(
        (r.cross(u) + f).length() < 1e-12,
        "right, up and back make a right hand"
    );
}

#[test]
fn the_easing_is_the_cubic_bezier() {
    assert_eq!(ease(0.0), 0.0);
    assert_eq!(ease(1.0), 1.0);
    assert_eq!(ease(-3.0), 0.0);
    assert_eq!(ease(7.0), 1.0);
    assert_eq!(ease(f64::NAN), 0.0);
    // At parameter 1/2 the curve (.2, .8, .2, 1) is at x = 0.275, y = 0.8.
    assert!((ease(0.275) - 0.8).abs() < 1e-9);
    // Quick off the mark, gentle to land.
    assert!(ease(0.1) > 0.3 && ease(0.5) > 0.9);
    let mut last = 0.0;
    for i in 1..=200 {
        let v = ease(f64::from(i) / 200.0);
        assert!(v >= last && v <= 1.0, "not rising at step {i}");
        last = v;
    }
}

#[test]
fn turns_go_the_short_way_round() {
    assert!((short_turn(350.0, 10.0) - 20.0).abs() < 1e-12);
    assert!((short_turn(10.0, 350.0) + 20.0).abs() < 1e-12);
    assert!((short_turn(0.0, 90.0) - 90.0).abs() < 1e-12);
    assert!((short_turn(-170.0, 170.0) + 20.0).abs() < 1e-12);
    assert!((short_turn(720.0, 0.0)).abs() < 1e-12);

    let at = |yaw: f64| Pose::Persp {
        target: DVec3::ZERO,
        yaw,
        pitch: 30.0,
        distance: 300.0,
        fov: 45.0,
    };
    let mut c = camera(at(350.0));
    c.go(at(10.0), 1.0);
    let mut turned = 0.0;
    let mut last = c.rig().forward;
    while c.tick(0.01) {
        let f = c.rig().forward;
        // Through +x (yaw 0), never round the back.
        assert!(f.x > 0.8, "went the long way: {f}");
        turned += last.truncate().angle_to(f.truncate()).to_degrees();
        last = f;
    }
    turned += last
        .truncate()
        .angle_to(c.rig().forward.truncate())
        .to_degrees();
    assert!((turned - 20.0).abs() < 1e-6, "turned {turned}°");
    assert_eq!(c.pose(), at(10.0));
}

/// The size on screen of a 20-inch cross at the target: (across, up), points.
fn size_at_target(c: &Camera) -> (f64, f64) {
    let rig = c.rig();
    let len = |d: DVec3| {
        let a = c.project(rig.target - d * 10.0, rect()).unwrap();
        let b = c.project(rig.target + d * 10.0, rect()).unwrap();
        f64::from((b - a).length())
    };
    (len(rig.right), len(rig.up))
}

#[test]
fn a_dolly_zoom_keeps_the_target_its_size_all_the_way() {
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let persp = flat.persp_matching(f64::from(H), 55.0, 35.0, 45.0);
    for (from, to) in [(persp, flat), (flat, persp)] {
        let mut c = camera(from);
        let (w0, h0) = size_at_target(&c);
        assert!(
            (w0 - 140.0).abs() < 0.01 && (h0 - 140.0).abs() < 0.01,
            "{w0} x {h0}"
        );
        c.go(to, 0.7);
        let mut fovs = vec![c.rig().fov()];
        let mut steps = 0;
        loop {
            let moving = c.tick(0.7 / 200.0);
            let (w, h) = size_at_target(&c);
            assert!(
                (w / w0 - 1.0).abs() < 0.01 && (h / h0 - 1.0).abs() < 0.01,
                "step {steps}: {w} x {h}, was {w0} x {h0}"
            );
            // The target stays at the middle too.
            let mid = c.project(c.rig().target, rect()).unwrap();
            assert!((mid - rect().center()).length() < 0.01);
            fovs.push(c.rig().fov());
            steps += 1;
            if !moving {
                break;
            }
        }
        assert!(steps >= 199, "{steps} steps");
        assert_eq!(c.pose(), to);
        assert_eq!(c.current(), to);
        // The field of view runs one way, between 45° and flat, and is flat only at the
        // flat end.
        let falling = to.is_flat();
        for pair in fovs.windows(2) {
            assert!(if falling {
                pair[1] <= pair[0] + 1e-9
            } else {
                pair[1] >= pair[0] - 1e-9
            });
        }
        assert!((fovs[if falling { 0 } else { fovs.len() - 1 }] - 45.0).abs() < 1e-9);
        assert_eq!(fovs[if falling { fovs.len() - 1 } else { 0 }], 0.0);
        assert!(c.is_flat() == falling);
        // The perspective changes only over the flat end's share of the move.
        let turning = if falling { &fovs[..100] } else { &fovs[100..] };
        assert!(
            turning.iter().all(|f| (f - 45.0).abs() < 1e-9),
            "{turning:?}"
        );
    }
}

#[test]
fn flattening_moves_nothing_at_the_last_step() {
    // Just before a move into a flat pose ends, points off the view plane are already
    // (almost) where the flat view has them: the swap to the 2D drawing doesn't jump.
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let persp = flat.persp_matching(f64::from(H), 55.0, 35.0, 45.0);
    let mut c = camera(persp);
    c.go(flat, 0.7);
    c.tick(0.7 - 1.0 / 120.0);
    assert!(c.moving());
    let rest = camera(flat);
    for p in [
        DVec3::new(0.0, 60.0, 0.0),
        DVec3::new(132.0, 60.0, 96.0),
        DVec3::new(20.0, -60.0, 80.0),
    ] {
        let a = c.project(p, rect()).unwrap();
        let b = rest.project(p, rect()).unwrap();
        assert!((a - b).length() < 1.0, "{p}: {a:?} then {b:?}");
    }
}

#[test]
fn a_quarter_turn_between_elevations_stays_flat() {
    let north = Pose::elevation(DVec3::new(50.0, 50.0, 48.0), 90.0, 6.0);
    let east = Pose::elevation(DVec3::new(50.0, 50.0, 48.0), 0.0, 6.0);
    let mut c = camera(north);
    c.go(east, 0.45);
    let mut last_yaw = 90.0;
    while c.tick(0.01) {
        let rig = c.rig();
        assert_eq!(rig.inv_distance, 0.0);
        assert!(c.is_flat());
        let yaw = rig.forward.y.atan2(rig.forward.x).to_degrees();
        assert!(yaw <= last_yaw + 1e-9 && yaw >= -1e-9, "yaw {yaw}");
        last_yaw = yaw;
        assert!((size_at_target(&c).0 - 120.0).abs() < 0.01);
    }
    assert_eq!(c.pose(), east);
}

#[test]
fn plan_to_elevation_and_plan_to_three_quarter_start_from_north_up() {
    let plan = Pose::plan(DVec2::new(50.0, 50.0), 5.0);
    let rig = camera(plan).rig();
    assert_eq!(
        (rig.right, rig.up, rig.forward),
        (DVec3::X, DVec3::Y, DVec3::NEG_Z)
    );
    // Tilting up to look north turns nothing: yaw stays 90 all the way.
    let mut c = camera(plan);
    c.go(
        Pose::three_quarter(DVec3::new(50.0, 50.0, 0.0), 120.0, 90.0),
        0.7,
    );
    while c.tick(0.02) {
        let rig = c.rig();
        assert!(
            (rig.right - DVec3::X).length() < 1e-9,
            "rolled: {}",
            rig.right
        );
        assert!(rig.up.y >= -1e-9 && rig.up.z >= -1e-9);
    }
}

#[test]
fn taking_over_a_move_starts_from_where_it_was() {
    let a = Pose::three_quarter(DVec3::ZERO, 200.0, 30.0);
    let b = Pose::elevation(DVec3::new(40.0, 0.0, 48.0), 90.0, 5.0);
    let mut c = camera(a);
    c.go(b, 0.7);
    for _ in 0..30 {
        c.tick(0.01);
    }
    let before = c.rig();
    c.go(Pose::plan(DVec2::new(10.0, 10.0), 3.0), 0.5);
    let after = c.rig();
    assert!((before.target - after.target).length() < 1e-9);
    assert!((before.forward - after.forward).length() < 1e-9);
    assert!((before.up - after.up).length() < 1e-9);
    assert!((before.half_height / after.half_height - 1.0).abs() < 1e-9);
    assert!((before.inv_distance - after.inv_distance).abs() < 1e-12);
    // Going nowhere in no time is being there.
    c.go(a, 0.0);
    assert!(!c.moving());
    assert_eq!(c.current(), a);
}

#[test]
fn orbit_turns_about_the_target_with_z_up_and_the_pitch_clamped() {
    let target = DVec3::new(30.0, 40.0, 20.0);
    let mut c = camera(Pose::three_quarter(target, 150.0, 90.0));
    c.orbit(vec2(50.0, 0.0));
    let Pose::Persp { yaw, pitch, .. } = c.pose() else {
        panic!("orbit left perspective")
    };
    assert!((yaw - (90.0 - 50.0 * ORBIT_DEG_PER_POINT)).abs() < 1e-9);
    assert!((pitch - THREE_QUARTER_PITCH).abs() < 1e-9);
    assert!(dist(c.project(target, rect()).unwrap(), DVec2::new(840.0, 480.0)) < 1e-3);
    let rig = c.rig();
    assert!(rig.right.z.abs() < 1e-12 && rig.up.z > 0.0);

    c.orbit(vec2(0.0, 10_000.0));
    assert!(
        (c.rig().forward - DVec3::NEG_Z).length() < 1e-12,
        "stops straight down"
    );
    assert!(c.rig().right.z.abs() < 1e-12);
    c.orbit(vec2(0.0, -100_000.0));
    let rig = c.rig();
    assert!(rig.forward.z.abs() < 1e-12, "stops level");
    assert!((rig.up - DVec3::Z).length() < 1e-12);
}

#[test]
fn dragging_right_brings_the_near_side_right() {
    let mut c = camera(Pose::three_quarter(DVec3::ZERO, 150.0, 90.0));
    // Looking north: a point south of the target is on the near side.
    let near = DVec3::new(0.0, -30.0, 0.0);
    let before = c.project(near, rect()).unwrap();
    c.orbit(vec2(40.0, 0.0));
    let after = c.project(near, rect()).unwrap();
    assert!(after.x > before.x + 1.0, "{before:?} to {after:?}");
    // Dragging down brings the top towards you: the camera looks down more.
    let top = DVec3::new(0.0, 0.0, 30.0);
    let before = c.project(top, rect()).unwrap();
    c.orbit(vec2(0.0, 40.0));
    let after = c.project(top, rect()).unwrap();
    assert!(after.y > before.y + 1.0);
}

#[test]
fn orbiting_out_of_a_flat_pose_lets_the_perspective_in_without_a_jump() {
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let mut c = camera(flat);
    let p = DVec3::new(20.0, 60.0, 80.0);
    let before = c.project(p, rect()).unwrap();
    c.orbit(vec2(0.0, 0.0));
    assert!(c.moving() && !c.pose().is_flat());
    let after = c.project(p, rect()).unwrap();
    assert!(
        (after - before).length() < 1e-3,
        "jumped {before:?} to {after:?}"
    );
    // The drag goes on while the move plays.
    for _ in 0..40 {
        c.orbit(vec2(2.0, 1.0));
        c.tick(1.0 / 60.0);
    }
    assert!(!c.moving());
    let Pose::Persp {
        yaw, pitch, fov, ..
    } = c.pose()
    else {
        panic!()
    };
    assert!((yaw - (90.0 - 80.0 * ORBIT_DEG_PER_POINT)).abs() < 1e-9);
    assert!((pitch - 40.0 * ORBIT_DEG_PER_POINT).abs() < 1e-9);
    assert_eq!(fov, FOV);
    assert!((size_at_target(&c).0 - 140.0).abs() < 0.01, "kept its size");
}

#[test]
fn pan_keeps_what_was_under_the_hand_under_it() {
    for pose in [
        Pose::plan(DVec2::new(10.0, 20.0), 4.0),
        Pose::elevation(DVec3::new(0.0, 0.0, 40.0), 200.0, 6.0),
        Pose::three_quarter(DVec3::new(5.0, 5.0, 0.0), 180.0, 60.0),
    ] {
        let mut c = camera(pose);
        let rig = c.rig();
        // A point at the target's depth.
        let p = rig.target + rig.right * 13.0 + rig.up * -7.0;
        let before = c.project(p, rect()).unwrap();
        c.pan(vec2(31.0, -17.0));
        let after = c.project(p, rect()).unwrap();
        assert!(
            (after - before - vec2(31.0, -17.0)).length() < 1e-2,
            "{pose:?}"
        );
        assert_eq!(c.rig().forward, rig.forward);
    }
}

#[test]
fn zoom_keeps_what_is_under_the_cursor_where_it_is() {
    for pose in [
        Pose::plan(DVec2::new(10.0, 20.0), 4.0),
        Pose::elevation(DVec3::new(0.0, 0.0, 40.0), 0.0, 6.0),
        Pose::three_quarter(DVec3::new(5.0, 5.0, 0.0), 180.0, 60.0),
    ] {
        let mut c = camera(pose);
        let cursor = pos2(1200.0, 250.0);
        let rig = c.rig();
        // The point of the target's plane under the cursor.
        let ray = c.ray(cursor, rect());
        let t = (rig.target - ray.origin).dot(rig.forward) / ray.dir.dot(rig.forward);
        let p = ray.at(t);
        assert!((c.project(p, rect()).unwrap() - cursor).length() < 1e-2);
        let size = size_at_target(&c).0;
        c.zoom(1.6, cursor, rect());
        assert!(
            (c.project(p, rect()).unwrap() - cursor).length() < 2e-2,
            "{pose:?}"
        );
        assert!((size_at_target(&c).0 / size - 1.6).abs() < 1e-6, "{pose:?}");
        c.zoom(1.0 / 1.6, cursor, rect());
        assert!((size_at_target(&c).0 / size - 1.0).abs() < 1e-6);
        // Nonsense does nothing.
        let was = c.pose();
        c.zoom(0.0, cursor, rect());
        c.zoom(f64::NAN, cursor, rect());
        c.zoom(-2.0, cursor, rect());
        assert_eq!(c.pose(), was);
    }
    // Zooming stops at the limits and the cursor's point still holds.
    let mut c = camera(Pose::plan(DVec2::ZERO, 4.0));
    for _ in 0..200 {
        c.zoom(2.0, pos2(100.0, 100.0), rect());
    }
    let Pose::Flat {
        px_per_inch,
        center,
        ..
    } = c.pose()
    else {
        panic!()
    };
    assert!(px_per_inch.is_finite() && px_per_inch <= 2000.0 && center.is_finite());
}

#[test]
fn the_ray_under_a_point_s_picture_passes_through_the_point() {
    let flat = Pose::elevation(DVec3::new(66.0, 0.0, 48.0), 90.0, 7.0);
    let persp = Pose::three_quarter(DVec3::new(60.0, 50.0, 0.0), 200.0, 40.0);
    let mut moving = camera(persp);
    moving.go(flat, 0.7);
    moving.tick(0.55);
    assert!(moving.moving() && moving.rig().inv_distance > 0.0);
    for c in [camera(flat), camera(persp), moving] {
        for p in [
            DVec3::new(10.0, 30.0, 5.0),
            DVec3::new(100.0, 90.0, 96.0),
            DVec3::new(66.0, 20.0, 48.0),
        ] {
            let ray = c.ray(c.project(p, rect()).unwrap(), rect());
            assert!((ray.dir.length() - 1.0).abs() < 1e-12);
            let t = (p - ray.origin).dot(ray.dir);
            assert!(t > 0.0, "the point is ahead of the ray's start");
            let miss = (ray.at(t) - p).length();
            // (Screen positions are f32: a hundredth of an inch is the rounding.)
            assert!(miss < 0.02, "missed {p} by {miss}");
        }
        if let Some(eye) = c.rig().eye() {
            let ray = c.ray(pos2(300.0, 300.0), rect());
            assert!(
                (ray.origin - eye).length() < 1e-6,
                "perspective rays start at the eye"
            );
        }
    }
}

#[test]
fn nearer_things_have_less_depth_and_everything_in_reach_is_drawn() {
    for pose in [
        Pose::plan(DVec2::new(60.0, 50.0), 4.0),
        Pose::elevation(DVec3::new(60.0, 50.0, 48.0), 90.0, 6.0),
        Pose::three_quarter(DVec3::new(60.0, 50.0, 0.0), 200.0, 40.0),
    ] {
        let mut c = camera(pose);
        c.set_reach(DVec3::new(60.0, 50.0, 48.0), 120.0);
        let m = c.view_proj_in(vec2(W, H));
        let rig = c.rig();
        let mut last = -1.0;
        for step in -9..=9 {
            let p = DVec3::new(60.0, 50.0, 48.0) + rig.forward * f64::from(step) * 12.0;
            let clip = m * p.extend(1.0);
            if clip.w <= 0.0 {
                continue;
            }
            let (_, depth) = clip_to_screen(clip, rect()).unwrap();
            assert!(depth > last, "{pose:?}: depth {depth} after {last}");
            // In a flat view all of the reach is within the depths drawn. (In perspective
            // what is right at the eye is not.)
            if pose.is_flat() {
                assert!((0.0..=1.0).contains(&depth), "{pose:?}: {depth}");
            }
            last = depth;
        }
        assert!(last <= 1.0);
    }
}

#[test]
fn walls_between_the_camera_and_the_room_are_seen_through() {
    // A room about the origin; the camera south of it looking north and down.
    let c = camera(Pose::three_quarter(DVec3::new(0.0, 0.0, 40.0), 200.0, 90.0));
    let south_wall = (DVec3::new(0.0, -60.0, 48.0), DVec3::Y);
    let north_wall = (DVec3::new(0.0, 60.0, 48.0), DVec3::NEG_Y);
    let ceiling = (DVec3::new(0.0, 0.0, 96.0), DVec3::NEG_Z);
    let floor = (DVec3::new(0.0, 0.0, 0.0), DVec3::Z);
    assert_eq!(c.see_through(south_wall.0, south_wall.1), 0.0);
    assert_eq!(c.see_through(north_wall.0, north_wall.1), 1.0);
    assert_eq!(c.see_through(ceiling.0, ceiling.1), 0.0);
    assert_eq!(c.see_through(floor.0, floor.1), 1.0);
    // From straight above, the walls stand and the ceiling is gone.
    let c = camera(Pose::plan(DVec2::ZERO, 4.0));
    assert_eq!(c.see_through(south_wall.0, south_wall.1), 1.0);
    assert_eq!(c.see_through(north_wall.0, north_wall.1), 1.0);
    assert_eq!(c.see_through(ceiling.0, ceiling.1), 0.0);
    // Facing the north wall square-on, the one behind the viewer is gone and the side
    // walls stand.
    let c = camera(Pose::elevation(DVec3::new(0.0, 0.0, 48.0), 90.0, 6.0));
    assert_eq!(c.see_through(south_wall.0, south_wall.1), 0.0);
    assert_eq!(c.see_through(north_wall.0, north_wall.1), 1.0);
    assert_eq!(
        c.see_through(DVec3::new(60.0, 0.0, 48.0), DVec3::NEG_X),
        1.0
    );
    // And it changes smoothly in between, never outside 0 to 1.
    // (Inward normals from facing the camera, round to facing away.)
    let mut last = 1.0;
    for i in 0..=180 {
        let a = f64::from(i).to_radians();
        let v = c.see_through(DVec3::ZERO, DVec3::new(a.sin(), -a.cos(), 0.0));
        assert!(
            (0.0..=1.0).contains(&v) && v <= last && last - v < 0.1,
            "{i}°: {v}"
        );
        last = v;
    }
    assert_eq!(last, 0.0);
}

#[test]
fn nonsense_poses_are_put_right_not_panicked_on() {
    let nan = f64::NAN;
    for pose in [
        Pose::Flat {
            center: DVec3::splat(nan),
            right: DVec3::ZERO,
            up: DVec3::ZERO,
            px_per_inch: 0.0,
        },
        Pose::Flat {
            center: DVec3::ZERO,
            right: DVec3::Z,
            up: DVec3::Z,
            px_per_inch: -4.0,
        },
        Pose::Persp {
            target: DVec3::splat(f64::INFINITY),
            yaw: nan,
            pitch: nan,
            distance: 0.0,
            fov: 0.0,
        },
        Pose::Persp {
            target: DVec3::ZERO,
            yaw: 1e9,
            pitch: 400.0,
            distance: -5.0,
            fov: 500.0,
        },
    ] {
        let mut c = Camera::new(pose);
        c.set_viewport(vec2(0.0, f32::NAN));
        c.set_reach(DVec3::splat(nan), nan);
        let m = c.view_proj(f32::NAN);
        assert!(m.is_finite(), "{pose:?}: {m:?}");
        c.go(Pose::plan(DVec2::ZERO, 2.0), 0.5);
        c.tick(nan);
        c.tick(-1.0);
        c.tick(0.25);
        assert!(c.view_proj(16.0 / 9.0).is_finite());
        c.orbit(vec2(f32::NAN, 3.0));
        c.pan(vec2(3.0, 4.0));
        let ray = c.ray(
            pos2(10.0, 10.0),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(0.0, 0.0)),
        );
        assert!(
            ray.dir.is_finite() && ray.origin.is_finite(),
            "{pose:?}: {ray:?}"
        );
        c.tick(10.0);
        assert!(!c.moving());
    }
}
