//! The model shaded in 3D.

use super::*;

/// Looked at from an isometric view, in a picture 200 pixels across.
fn shot(mesh: &Mesh, faces: &Faces) -> (Solid, Lens, Shot) {
    let solid = Solid::new(mesh, faces);
    let lens = Lens {
        camera: Side::Isometric.camera(),
        px: 100.0 / solid.radius(),
        middle: DVec2::splat(100.0),
        size: [200, 200],
    };
    let shot = Shot::new(mesh, faces, &solid, &lens);
    (solid, lens, shot)
}

#[test]
fn a_box_in_3d_shows_three_faces_and_nine_edges() {
    let m = boxed(DVec3::ZERO, DVec3::splat(20.0));
    let faces = Faces::new(&m);
    let (solid, lens, shot) = shot(&m, &faces);
    let side = |x: f64, y: f64| {
        let face = shot.at(DVec2::new(x, y))?;
        faces.target(face, &Turn::NONE, lens.camera.toward).side
    };
    assert_eq!(side(100.0, 60.0), Some(Side::Top));
    assert_eq!(side(60.0, 120.0), Some(Side::Front));
    assert_eq!(side(140.0, 120.0), Some(Side::Right));
    assert_eq!(side(3.0, 3.0), None);
    // The three hidden edges aren't drawn, and the others are whole.
    let lines = shot.lines(&m, &solid, &lens);
    let long: f64 = lines
        .iter()
        .flat_map(|l| l.windows(2))
        .map(|w| w[0].distance(w[1]))
        .sum();
    assert_eq!(lines.len(), 9);
    let edge = 100.0 / (10.0 * 3f64.sqrt()) * 20.0 * (2.0f64 / 3.0).sqrt();
    assert!((long - 9.0 * edge).abs() < 12.0, "{long} {}", 9.0 * edge);
    // It is lit from above.
    let light = |x: usize, y: usize| shot.light[y * 200 + x];
    assert!(light(100, 60) > light(60, 120) && light(60, 120) > light(140, 120));
}

#[test]
fn a_round_wall_in_3d_is_smooth_with_an_outline_and_lights_up_by_sides() {
    let m = shaft(&[(0.0, 10.0)], 30.0, 32);
    let faces = Faces::new(&m);
    let (solid, lens, shot) = shot(&m, &faces);
    // No step from one facet to the next.
    let row: Vec<f32> = (0..200)
        .map(|x| 110 * 200 + x)
        .filter(|k| shot.faces[*k] != 0)
        .map(|k| shot.light[k])
        .collect();
    assert!(row.len() > 80);
    // (But at its very edges, where it turns away within a pixel or two.)
    let row = &row[6..row.len() - 6];
    assert!(
        row.windows(2).all(|w| (w[0] - w[1]).abs() < 0.03),
        "{row:?}"
    );
    // Its two rims (the far one half hidden) and the outline's two sides.
    let lines = shot.lines(&m, &solid, &lens);
    let upright = |l: &&[DVec2]| (l[0].x - l[1].x).abs() < 0.2;
    let sides: f64 = lines
        .iter()
        .flat_map(|l| l.windows(2))
        .filter(upright)
        .map(|w| w[0].distance(w[1]))
        .sum();
    assert!(lines.len() < 8, "each rim is one line: {}", lines.len());
    let tall = 30.0 * lens.px * (2.0f64 / 3.0).sqrt();
    assert!((sides - 2.0 * tall).abs() < 0.15 * tall, "{sides} {tall}");
    let at = |x: f64| {
        faces.target(
            shot.at(DVec2::new(x, 110.0)).unwrap(),
            &Turn::NONE,
            lens.camera.toward,
        )
    };
    assert_eq!(at(80.0).side, Some(Side::Front));
    assert_eq!(at(120.0).side, Some(Side::Right));
    let lit = faces.lit(&at(80.0), &Turn::NONE);
    assert!(lit.len() > 6 && lit.len() < 32, "{}", lit.len());
}
