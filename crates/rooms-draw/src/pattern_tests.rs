use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<DVec2> {
    vec![v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)]
}

fn tile(w: f64, h: f64, pattern: TilePattern) -> Tile {
    Tile {
        w,
        h,
        joint: 0.0625,
        pattern,
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn horizontal(s: &[DVec2; 2]) -> bool {
    near(s[0].y, s[1].y)
}

fn vertical(s: &[DVec2; 2]) -> bool {
    near(s[0].x, s[1].x)
}

fn length(segments: &[[DVec2; 2]]) -> f64 {
    segments.iter().map(|s| s[0].distance(s[1])).sum()
}

/// Every segment, sampled along it, is inside the area and in no hole (edges allowed for
/// its ends).
fn assert_inside(segments: &[[DVec2; 2]], area: &[DVec2], holes: &[Vec<DVec2>]) {
    for s in segments {
        assert!(s[0].distance(s[1]) > 1e-6, "a segment of no length: {s:?}");
        for k in 1..40 {
            let p = s[0].lerp(s[1], k as f64 / 40.0);
            assert!(
                in_ring(area, p) || on_ring(area, p),
                "{p} of {s:?} is outside the area"
            );
            for h in holes {
                assert!(!in_ring(h, p) || on_ring(h, p), "{p} of {s:?} is in a hole");
            }
        }
    }
}

/// No two segments are parts of one straight line that touch: each joint is merged.
fn assert_merged(segments: &[[DVec2; 2]]) {
    assert_eq!(
        merge_segments(segments).len(),
        segments.len(),
        "segments left unmerged"
    );
}

/// The wainscot of the reference sheet: 3 x 6 tile in brick bond, 12" to 45" above the
/// floor on a wall 60" long: 11 courses.
#[test]
fn brick_bond_wainscot() {
    let area = rect(0.0, 12.0, 60.0, 45.0);
    let joints = tile_joints(
        &area,
        &[],
        &tile(6.0, 3.0, TilePattern::Brick),
        v(0.0, 12.0),
    );

    // Bed joints: ten between eleven courses, each one segment the whole length of the wall.
    // The ones along the area's bottom and top are the area's outline, not joints.
    let beds: Vec<_> = joints.iter().filter(|s| horizontal(s)).collect();
    assert_eq!(beds.len(), 10);
    for (k, s) in beds.iter().enumerate() {
        assert!(near(s[0].y, 15.0 + 3.0 * k as f64), "bed {k} at {}", s[0].y);
        assert!(near(s[0].x, 0.0) && near(s[1].x, 60.0), "bed {k} is {s:?}");
    }

    // Head joints: one course high each. Courses 0, 2, .. 10 start with a full tile at the
    // left (joints at 6, 12 .. 54: nine); courses 1, 3 .. 9 are half a tile along (3, 9 ..
    // 57: ten).
    let heads: Vec<_> = joints.iter().filter(|s| vertical(s)).collect();
    assert_eq!(heads.len(), 6 * 9 + 5 * 10);
    assert_eq!(joints.len(), 10 + 104);
    for course in 0..11 {
        let y = 12.0 + 3.0 * course as f64;
        let mut xs: Vec<f64> = heads
            .iter()
            .filter(|s| near(s[0].y.min(s[1].y), y))
            .map(|s| s[0].x)
            .collect();
        xs.sort_by(f64::total_cmp);
        let want: Vec<f64> = if course % 2 == 0 {
            (1..10).map(|m| 6.0 * m as f64).collect()
        } else {
            (0..10).map(|m| 3.0 + 6.0 * m as f64).collect()
        };
        assert_eq!(xs.len(), want.len(), "course {course}: {xs:?}");
        assert!(
            xs.iter().zip(&want).all(|(a, b)| near(*a, *b)),
            "course {course}: {xs:?}"
        );
    }
    for s in &heads {
        assert!(
            near((s[1].y - s[0].y).abs(), 3.0),
            "a head joint {s:?} isn't one course high"
        );
    }
    assert_inside(&joints, &area, &[]);
    assert_merged(&joints);
}

#[test]
fn the_60_by_33_area_from_its_own_corner() {
    // The same wall with the floor of the area at 0: 11 courses, 114 joints.
    let area = rect(0.0, 0.0, 60.0, 33.0);
    let joints = tile_joints(&area, &[], &tile(6.0, 3.0, TilePattern::Brick), DVec2::ZERO);
    assert_eq!(joints.iter().filter(|s| horizontal(s)).count(), 10);
    assert_eq!(joints.iter().filter(|s| vertical(s)).count(), 104);
    // All the joint there is: 10 x 60 of beds, 104 x 3 of heads.
    assert!(near(length(&joints), 600.0 + 312.0));
    // The area given the other way round is the same area.
    let mut back = area.clone();
    back.reverse();
    assert_eq!(
        tile_joints(&back, &[], &tile(6.0, 3.0, TilePattern::Brick), DVec2::ZERO),
        joints
    );
}

#[test]
fn stack_bond_joints_are_whole_lines() {
    let area = rect(0.0, 0.0, 60.0, 33.0);
    let joints = tile_joints(&area, &[], &tile(6.0, 3.0, TilePattern::Stack), DVec2::ZERO);
    // 10 beds and 9 heads, each head one segment floor to top, not eleven pieces.
    assert_eq!(joints.len(), 19);
    let heads: Vec<_> = joints.iter().filter(|s| vertical(s)).collect();
    assert_eq!(heads.len(), 9);
    for s in heads {
        assert!(
            near(s[0].y.min(s[1].y), 0.0) && near(s[0].y.max(s[1].y), 33.0),
            "{s:?}"
        );
        assert!(near((s[0].x / 6.0).round() * 6.0, s[0].x));
    }
}

#[test]
fn third_bond_steps_a_third_each_course() {
    let area = rect(0.0, 0.0, 24.0, 36.0);
    let joints = tile_joints(
        &area,
        &[],
        &tile(12.0, 6.0, TilePattern::Third),
        DVec2::ZERO,
    );
    let xs_of = |course: usize| {
        let y = 6.0 * course as f64;
        let mut xs: Vec<f64> = joints
            .iter()
            .filter(|s| vertical(s) && near(s[0].y.min(s[1].y), y))
            .map(|s| s[0].x)
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let same =
        |a: Vec<f64>, b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| near(*x, *y));
    assert!(same(xs_of(0), &[12.0]), "{:?}", xs_of(0));
    assert!(same(xs_of(1), &[4.0, 16.0]), "{:?}", xs_of(1));
    assert!(same(xs_of(2), &[8.0, 20.0]), "{:?}", xs_of(2));
    assert!(same(xs_of(3), &[12.0]), "{:?}", xs_of(3));
    assert_eq!(joints.iter().filter(|s| horizontal(s)).count(), 5);
}

#[test]
fn the_pattern_starts_at_its_origin() {
    // Origin inside the area: a full tile there, and cut tiles to its left and below.
    let area = rect(0.0, 0.0, 20.0, 10.0);
    let joints = tile_joints(&area, &[], &tile(6.0, 3.0, TilePattern::Stack), v(2.0, 1.0));
    let mut xs: Vec<f64> = joints
        .iter()
        .filter(|s| vertical(s))
        .map(|s| s[0].x)
        .collect();
    let mut ys: Vec<f64> = joints
        .iter()
        .filter(|s| horizontal(s))
        .map(|s| s[0].y)
        .collect();
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    assert_eq!(xs, vec![2.0, 8.0, 14.0]);
    assert_eq!(ys, vec![1.0, 4.0, 7.0]);
    // An origin far outside the area gives the same joints as one a whole number of tiles away.
    let far = tile_joints(
        &area,
        &[],
        &tile(6.0, 3.0, TilePattern::Brick),
        v(2.0 - 600.0, 1.0 - 300.0),
    );
    let here = tile_joints(&area, &[], &tile(6.0, 3.0, TilePattern::Brick), v(2.0, 1.0));
    assert_eq!(far.len(), here.len());
    assert!(near(length(&far), length(&here)));
}

#[test]
fn a_hole_splits_the_joints_it_crosses() {
    // A lavatory 20 wide by 5 high on the wainscot.
    let area = rect(0.0, 0.0, 60.0, 33.0);
    let hole = rect(20.0, 20.0, 40.0, 25.0);
    let holes = vec![hole.clone()];
    let joints = tile_joints(
        &area,
        &holes,
        &tile(6.0, 3.0, TilePattern::Stack),
        DVec2::ZERO,
    );
    assert_inside(&joints, &area, &holes);

    // The bed joints at 21 and 24 pass through it: two pieces each, ending on its sides.
    for y in [21.0, 24.0] {
        let mut pieces: Vec<_> = joints
            .iter()
            .filter(|s| horizontal(s) && near(s[0].y, y))
            .collect();
        pieces.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
        assert_eq!(pieces.len(), 2, "bed at {y}");
        assert!(
            near(pieces[0][0].x, 0.0) && near(pieces[0][1].x, 20.0),
            "{pieces:?}"
        );
        assert!(
            near(pieces[1][0].x, 40.0) && near(pieces[1][1].x, 60.0),
            "{pieces:?}"
        );
    }
    // One that misses it is still whole.
    assert_eq!(
        joints
            .iter()
            .filter(|s| horizontal(s) && near(s[0].y, 18.0))
            .count(),
        1
    );
    // Head joints at 24, 30 and 36 are cut in two (0-20 and 25-33); the rest are whole.
    for x in [24.0, 30.0, 36.0] {
        let mut pieces: Vec<_> = joints
            .iter()
            .filter(|s| vertical(s) && near(s[0].x, x))
            .collect();
        pieces.sort_by(|a, b| a[0].y.total_cmp(&b[0].y));
        assert_eq!(pieces.len(), 2, "head at {x}");
        assert!(
            near(pieces[0][1].y, 20.0) && near(pieces[1][0].y, 25.0),
            "{pieces:?}"
        );
    }
    assert_eq!(
        joints
            .iter()
            .filter(|s| vertical(s) && near(s[0].x, 18.0))
            .count(),
        1
    );
    // 19 whole joints, five of them now in two.
    assert_eq!(joints.len(), 19 + 5);
    // What is missing is what the hole covers: two beds of 20 and three heads of 5.
    assert!(near(
        length(&joints),
        10.0 * 60.0 + 9.0 * 33.0 - 2.0 * 20.0 - 3.0 * 5.0
    ));

    // A joint along the hole's edge isn't drawn there: the thing's outline is.
    let flush = vec![rect(18.0, 18.0, 42.0, 24.0)];
    let joints = tile_joints(
        &area,
        &flush,
        &tile(6.0, 3.0, TilePattern::Stack),
        DVec2::ZERO,
    );
    let bed: Vec<_> = joints
        .iter()
        .filter(|s| horizontal(s) && near(s[0].y, 18.0))
        .collect();
    assert_eq!(bed.len(), 2);
    assert_inside(&joints, &area, &flush);
}

#[test]
fn nothing_outside_a_stepped_area_or_inside_its_holes() {
    // Tile stepping up round a hand dryer (eight corners), a door's casing cut out as a
    // hole, and a round hole.
    let area = vec![
        v(0.0, 12.0),
        v(70.0, 12.0),
        v(70.0, 45.0),
        v(40.0, 45.0),
        v(40.0, 54.0),
        v(22.0, 54.0),
        v(22.0, 45.0),
        v(0.0, 45.0),
    ];
    let round: Vec<DVec2> = (0..24)
        .map(|k| v(10.0, 30.0) + DVec2::from_angle(k as f64 * std::f64::consts::TAU / 24.0) * 4.3)
        .collect();
    let holes = vec![rect(48.0, 5.0, 66.0, 40.0), round];
    for pattern in [
        TilePattern::Stack,
        TilePattern::Brick,
        TilePattern::Third,
        TilePattern::Herringbone,
    ] {
        let joints = tile_joints(&area, &holes, &tile(6.0, 3.0, pattern), v(0.0, 12.0));
        assert!(joints.len() > 25, "{pattern:?}");
        assert_inside(&joints, &area, &holes);
        assert_merged(&joints);
        // Joints reach up into the step and stop at its top.
        let top = joints
            .iter()
            .flat_map(|s| [s[0].y, s[1].y])
            .fold(0.0, f64::max);
        assert!(top > 50.0 && top <= 54.0 + 1e-9, "{pattern:?}: {top}");
        // Beside the step nothing is above the wainscot.
        assert!(
            joints
                .iter()
                .flat_map(|s| [s[0], s[1]])
                .all(|p| p.y <= 45.0 + 1e-9 || (p.x >= 22.0 - 1e-9 && p.x <= 40.0 + 1e-9))
        );
    }
}

#[test]
fn herringbone_tiles_cover_everything_once() {
    for (long, short) in [(6.0, 3.0), (9.0, 3.0), (5.0, 2.0), (4.0, 3.5)] {
        let (min, max) = (v(-13.0, -7.0), v(21.0, 17.0));
        let tiles = herringbone_tiles(min, max, long, short).unwrap();
        // A full tile lying at the origin.
        assert!(
            tiles
                .iter()
                .any(|(c, s)| c.abs_diff_eq(DVec2::ZERO, 1e-9)
                    && s.abs_diff_eq(v(long, short), 1e-9))
        );
        // Points all over the box are each in exactly one tile.
        let mut y = min.y + 0.13;
        while y < max.y {
            let mut x = min.x + 0.11;
            while x < max.x {
                let n = tiles
                    .iter()
                    .filter(|(c, s)| x > c.x && x < c.x + s.x && y > c.y && y < c.y + s.y)
                    .count();
                assert_eq!(n, 1, "{long} x {short}: ({x}, {y}) is in {n} tiles");
                x += 0.37;
            }
            y += 0.41;
        }
    }
}

#[test]
fn herringbone_joints_are_the_tiles_edges() {
    let area = rect(0.0, 0.0, 30.0, 24.0);
    for (w, h) in [(6.0, 3.0), (3.0, 6.0)] {
        let joints = tile_joints(
            &area,
            &[],
            &tile(w, h, TilePattern::Herringbone),
            DVec2::ZERO,
        );
        assert_inside(&joints, &area, &[]);
        assert_merged(&joints);
        assert!(joints.iter().all(|s| horizontal(s) || vertical(s)));
        // The tile at the origin is whole: no joint crosses it, and its two inner edges
        // are joints (the other two are the area's edge).
        let within = |p: DVec2| p.x > 1e-6 && p.x < w - 1e-6 && p.y > 1e-6 && p.y < h - 1e-6;
        let covered = |p: DVec2| joints.iter().any(|s| on_ring(&[s[0], s[1], s[1]], p));
        for s in &joints {
            for k in 0..=20 {
                assert!(
                    !within(s[0].lerp(s[1], k as f64 / 20.0)),
                    "{w} x {h}: {s:?} crosses the first tile"
                );
            }
        }
        for k in 1..10 {
            let t = k as f64 / 10.0;
            assert!(covered(v(w * t, h)), "{w} x {h}: top edge at {t}");
            assert!(covered(v(w, h * t)), "{w} x {h}: right edge at {t}");
        }
        // Each tile has its perimeter of joint, shared with its neighbours: joint length
        // is area x (w + h) / (w x h), less what lies on the area's edge.
        let whole = 30.0 * 24.0 * (w + h) / (w * h);
        let got = length(&joints);
        assert!(
            got < whole && got > whole - 2.0 * (30.0 + 24.0),
            "{got} of {whole}"
        );
    }
    // Turning the tile turns the pattern: the two are mirror images in the diagonal.
    let square = rect(0.0, 0.0, 24.0, 24.0);
    let lying = tile_joints(
        &square,
        &[],
        &tile(6.0, 3.0, TilePattern::Herringbone),
        DVec2::ZERO,
    );
    let standing = tile_joints(
        &square,
        &[],
        &tile(3.0, 6.0, TilePattern::Herringbone),
        DVec2::ZERO,
    );
    assert_eq!(lying.len(), standing.len());
    assert!(near(length(&lying), length(&standing)));
    let flipped: Vec<[DVec2; 2]> = standing
        .iter()
        .map(|s| [v(s[0].y, s[0].x), v(s[1].y, s[1].x)])
        .collect();
    assert_eq!(merge_segments(&flipped), merge_segments(&lying));
}

#[test]
fn degenerate_inputs_give_nothing() {
    let area = rect(0.0, 0.0, 60.0, 33.0);
    let good = tile(6.0, 3.0, TilePattern::Brick);
    let nan = f64::NAN;
    // Areas that aren't.
    let line = vec![v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0)];
    let bad_areas: Vec<Vec<DVec2>> = vec![
        vec![],
        vec![v(0.0, 0.0), v(10.0, 0.0)],
        line,
        vec![v(0.0, 0.0), v(nan, 1.0), v(4.0, 4.0)],
        vec![v(1.0, 1.0); 4],
    ];
    for a in &bad_areas {
        assert!(tile_joints(a, &[], &good, DVec2::ZERO).is_empty(), "{a:?}");
        assert!(hatch(a, &[], 2.0, 45.0).is_empty());
        assert!(stipple(a, &[], 1.0).is_empty());
        assert!(board_lines(a, &[], 4.0, DVec2::ZERO).is_empty());
        assert!(clip_segments(&[[v(-5.0, 0.5), v(5.0, 0.5)]], a, &[]).is_empty());
    }
    // Tiles that aren't.
    for (w, h) in [
        (0.0, 3.0),
        (6.0, 0.0),
        (-6.0, 3.0),
        (nan, 3.0),
        (6.0, f64::INFINITY),
    ] {
        for p in [
            TilePattern::Stack,
            TilePattern::Brick,
            TilePattern::Third,
            TilePattern::Herringbone,
        ] {
            assert!(
                tile_joints(&area, &[], &tile(w, h, p), DVec2::ZERO).is_empty(),
                "{w} x {h} {p:?}"
            );
        }
    }
    assert!(tile_joints(&area, &[], &good, v(nan, 0.0)).is_empty());
    // Spacings that aren't.
    for s in [0.0, -1.0, nan, f64::INFINITY] {
        assert!(hatch(&area, &[], s, 45.0).is_empty());
        assert!(stipple(&area, &[], s).is_empty());
        assert!(board_lines(&area, &[], s, DVec2::ZERO).is_empty());
        assert!(dots_along(&[[v(0.0, 0.0), v(9.0, 0.0)]], s).is_empty());
    }
    assert!(hatch(&area, &[], 2.0, nan).is_empty());
    // A pattern too fine to be one, rather than a million lines.
    for p in [TilePattern::Stack, TilePattern::Herringbone] {
        assert!(tile_joints(&area, &[], &tile(0.001, 0.001, p), DVec2::ZERO).is_empty());
    }
    assert!(hatch(&area, &[], 1e-5, 30.0).is_empty());
    assert!(stipple(&area, &[], 1e-3).is_empty());
    // A hole that isn't one is no hole; segments that aren't are skipped.
    let holes = vec![
        vec![v(1.0, 1.0), v(2.0, 2.0)],
        vec![v(nan, 0.0), v(1.0, 0.0), v(1.0, 1.0)],
    ];
    assert_eq!(tile_joints(&area, &holes, &good, DVec2::ZERO).len(), 114);
    let odd = [
        [v(1.0, 1.0), v(1.0, 1.0)],
        [v(nan, 1.0), v(5.0, 1.0)],
        [v(1.0, 2.0), v(5.0, 2.0)],
    ];
    assert_eq!(
        clip_segments(&odd, &area, &[]),
        vec![[v(1.0, 2.0), v(5.0, 2.0)]]
    );
    assert_eq!(merge_segments(&odd), vec![[v(1.0, 2.0), v(5.0, 2.0)]]);
    assert!(merge_segments(&[]).is_empty());
}

#[test]
fn clipping_to_a_concave_area() {
    // A U: a line across both arms comes back as two pieces, in order.
    let u = vec![
        v(0.0, 0.0),
        v(30.0, 0.0),
        v(30.0, 20.0),
        v(20.0, 20.0),
        v(20.0, 5.0),
        v(10.0, 5.0),
        v(10.0, 20.0),
        v(0.0, 20.0),
    ];
    let got = clip_segments(&[[v(-5.0, 10.0), v(35.0, 10.0)]], &u, &[]);
    assert_eq!(got.len(), 2);
    assert!(
        got[0][0].abs_diff_eq(v(0.0, 10.0), 1e-9) && got[0][1].abs_diff_eq(v(10.0, 10.0), 1e-9),
        "{got:?}"
    );
    assert!(
        got[1][0].abs_diff_eq(v(20.0, 10.0), 1e-9) && got[1][1].abs_diff_eq(v(30.0, 10.0), 1e-9),
        "{got:?}"
    );
    // Given right to left it comes back right to left.
    let back = clip_segments(&[[v(35.0, 10.0), v(-5.0, 10.0)]], &u, &[]);
    assert!(
        back[0][0].abs_diff_eq(v(30.0, 10.0), 1e-9) && back[1][1].abs_diff_eq(v(0.0, 10.0), 1e-9),
        "{back:?}"
    );
    // Below the notch it is one piece, though it passes under two corners.
    assert_eq!(
        clip_segments(&[[v(-5.0, 2.0), v(35.0, 2.0)]], &u, &[]).len(),
        1
    );
    // Along the notch's floor (an edge) between the arms: only the parts in the arms.
    let along = clip_segments(&[[v(0.0, 5.0), v(30.0, 5.0)]], &u, &[]);
    assert_eq!(along.len(), 2);
    assert!(near(length(&along), 20.0));
    // Through a corner of the area exactly, and a segment wholly inside or wholly outside.
    let sq = rect(0.0, 0.0, 10.0, 10.0);
    let diag = clip_segments(&[[v(-5.0, -5.0), v(15.0, 15.0)]], &sq, &[]);
    assert_eq!(diag.len(), 1);
    assert!(
        diag[0][0].abs_diff_eq(v(0.0, 0.0), 1e-9) && diag[0][1].abs_diff_eq(v(10.0, 10.0), 1e-9)
    );
    assert_eq!(
        clip_segments(&[[v(2.0, 2.0), v(8.0, 3.0)]], &sq, &[]),
        vec![[v(2.0, 2.0), v(8.0, 3.0)]]
    );
    assert!(clip_segments(&[[v(12.0, 2.0), v(18.0, 3.0)]], &sq, &[]).is_empty());
    // Touching a corner from outside is nothing.
    assert!(clip_segments(&[[v(-5.0, 5.0), v(5.0, -5.0)]], &sq, &[]).is_empty());
    // Under an arch (the head of a door): the chord shortens towards the crown.
    let mut arch = vec![v(-16.0, 0.0), v(16.0, 0.0)];
    arch.extend(
        (0..=48).map(|k| {
            v(0.0, 80.0) + DVec2::from_angle(k as f64 * std::f64::consts::PI / 48.0) * 16.0
        }),
    );
    let chord = clip_segments(&[[v(-30.0, 88.0), v(30.0, 88.0)]], &arch, &[]);
    assert_eq!(chord.len(), 1);
    let half = (16.0f64 * 16.0 - 8.0 * 8.0).sqrt();
    assert!(
        (chord[0][1].x - half).abs() < 0.05 && (chord[0][0].x + half).abs() < 0.05,
        "{chord:?}"
    );
}

#[test]
fn merging_joins_what_lies_on_one_line() {
    let parts = [
        [v(6.0, 3.0), v(6.0, 6.0)],
        [v(6.0, 0.0), v(6.0, 3.0)],
        [v(6.0, 9.0), v(6.0, 7.0)], // a gap below it: stays apart
        [v(0.0, 3.0), v(4.0, 3.0)],
        [v(3.0, 3.0), v(9.0, 3.0)], // overlaps the last
        [v(0.0, 3.5), v(9.0, 3.5)], // another line
        [v(0.0, 0.0), v(2.0, 2.0)],
        [v(4.0, 4.0), v(2.0, 2.0)], // a diagonal in two
    ];
    let got = merge_segments(&parts);
    assert_eq!(got.len(), 5, "{got:?}");
    let has = |a: DVec2, b: DVec2| {
        got.iter()
            .any(|s| s[0].abs_diff_eq(a, 1e-9) && s[1].abs_diff_eq(b, 1e-9))
    };
    assert!(has(v(6.0, 0.0), v(6.0, 6.0)));
    assert!(has(v(6.0, 7.0), v(6.0, 9.0)));
    assert!(has(v(0.0, 3.0), v(9.0, 3.0)));
    assert!(has(v(0.0, 3.5), v(9.0, 3.5)));
    assert!(has(v(0.0, 0.0), v(4.0, 4.0)));
    // The order given doesn't matter.
    let mut reversed = parts;
    reversed.reverse();
    assert_eq!(merge_segments(&reversed), got);
}

#[test]
fn hatch_lines() {
    let sq = rect(0.0, 0.0, 10.0, 10.0);
    // Level lines 2 apart: at 2, 4, 6, 8 (0 and 10 are the edge), each right across.
    let level = hatch(&sq, &[], 2.0, 0.0);
    assert_eq!(level.len(), 4);
    for (k, s) in level.iter().enumerate() {
        assert!(horizontal(s) && near(s[0].y, 2.0 * (k + 1) as f64), "{s:?}");
        assert!(near(s[0].x.min(s[1].x), 0.0) && near(s[0].x.max(s[1].x), 10.0));
    }
    // Upright ones likewise.
    let upright = hatch(&sq, &[], 2.5, 90.0);
    assert_eq!(upright.len(), 3);
    assert!(upright.iter().all(vertical));
    // At 45 degrees, sqrt 2 apart: lines y = x + 2k for k = -4 .. 4 (the corners touch only).
    let diag = hatch(&sq, &[], 2.0_f64.sqrt(), 45.0);
    assert_eq!(diag.len(), 9);
    for s in &diag {
        let d = s[1] - s[0];
        assert!((d.x - d.y).abs() < 1e-9, "{s:?} isn't at 45 degrees");
        let c = s[0].y - s[0].x;
        assert!(
            ((c / 2.0).round() * 2.0 - c).abs() < 1e-9,
            "{s:?} is off the 2 pitch"
        );
    }
    assert!(
        (length(&diag) - (10.0 * 2.0_f64.sqrt() + 2.0 * 2.0_f64.sqrt() * (8.0 + 6.0 + 4.0 + 2.0)))
            .abs()
            < 1e-6
    );
    // A hole cuts them, and a square beside this one carries the same lines on.
    let holes = vec![rect(4.0, 4.0, 6.0, 6.0)];
    let cut = hatch(&sq, &holes, 2.0_f64.sqrt(), 45.0);
    assert_inside(&cut, &sq, &holes);
    assert!(
        (length(&diag) - length(&cut) - 2.0 * 2.0_f64.sqrt()).abs() < 1e-6,
        "only the line through the hole's corners is cut"
    );
    assert_eq!(cut.len(), 10);
    let next = hatch(&rect(10.0, 0.0, 20.0, 10.0), &[], 2.0_f64.sqrt(), 45.0);
    for s in &next {
        let c = s[0].y - s[0].x;
        assert!(((c / 2.0).round() * 2.0 - c).abs() < 1e-9);
    }
    // 135 degrees slopes the other way.
    let other = hatch(&sq, &[], 2.0_f64.sqrt(), 135.0);
    assert_eq!(other.len(), 9);
    assert!(
        other
            .iter()
            .all(|s| ((s[1] - s[0]).x + (s[1] - s[0]).y).abs() < 1e-9)
    );
}

#[test]
fn board_lines_stand_upright_at_their_width() {
    let area = rect(1.0, 0.0, 20.0, 96.0);
    let holes = vec![rect(5.0, 30.0, 15.0, 40.0)];
    let boards = board_lines(&area, &holes, 3.5, v(1.0, 0.0));
    assert!(boards.iter().all(vertical));
    assert_inside(&boards, &area, &holes);
    // Joints at 4.5, 8, 11.5, 15, 18.5.
    let mut xs: Vec<f64> = boards.iter().map(|s| s[0].x).collect();
    xs.dedup_by(|a, b| near(*a, *b));
    assert_eq!(xs, vec![4.5, 8.0, 11.5, 15.0, 18.5]);
    // 8 and 11.5 are cut by the hole, and 15 stops where it would run along the hole's side.
    assert_eq!(boards.len(), 5 + 3);
    assert!(near(length(&boards), 5.0 * 96.0 - 3.0 * 10.0));
}

#[test]
fn stipple_is_the_same_every_time() {
    let area = rect(0.0, 45.0, 60.0, 107.0);
    let holes = vec![rect(20.0, 60.0, 40.0, 90.0)];
    // 3.16 pt at 1/2" = 1'-0" is a little over an inch.
    let spacing = 3.16 / 3.0;
    let dots = stipple(&area, &holes, spacing);
    assert_eq!(dots, stipple(&area, &holes, spacing));
    // About one dot to each spacing x spacing of wall.
    let wall = 60.0 * 62.0 - 20.0 * 30.0;
    let expect = wall / (spacing * spacing);
    assert!(
        (dots.len() as f64 - expect).abs() < expect * 0.03,
        "{} dots, about {expect} expected",
        dots.len()
    );
    for p in &dots {
        assert!(in_ring(&area, *p) && !in_ring(&holes[0], *p), "{p}");
    }
    // Scattered, not on a grid: no two share an x or a y, and none touch.
    let mut xs: Vec<f64> = dots.iter().map(|p| p.x).collect();
    xs.sort_by(f64::total_cmp);
    assert!(xs.windows(2).all(|w| w[1] > w[0]));
    for (i, a) in dots.iter().enumerate().take(400) {
        for b in &dots[i + 1..] {
            assert!(a.distance(*b) > 0.25 * spacing, "{a} and {b} touch");
        }
    }
    // Even: each quarter of a plain wall has its share.
    let plain = stipple(&area, &[], spacing);
    for (x, y) in [(0.0, 45.0), (30.0, 45.0), (0.0, 76.0), (30.0, 76.0)] {
        let n = plain
            .iter()
            .filter(|p| p.x >= x && p.x < x + 30.0 && p.y >= y && p.y < y + 31.0)
            .count() as f64;
        assert!(
            (n - plain.len() as f64 / 4.0).abs() < plain.len() as f64 * 0.02,
            "{n} of {}",
            plain.len()
        );
    }
    // The wall with the hole has the dots of the wall without, less those in the hole; a
    // wider wall keeps the dots the narrower one had.
    assert!(dots.iter().all(|p| plain.contains(p)));
    assert!(plain.len() > dots.len());
    let wider = stipple(&rect(-12.0, 45.0, 75.0, 107.0), &[], spacing);
    assert!(plain.iter().all(|p| wider.contains(p)));
}

#[test]
fn dots_along_lines_keep_their_rhythm() {
    // A level line: dots at whole pitches from the view's origin, ends included.
    let dots = dots_along(&[[v(1.0, 5.0), v(10.0, 5.0)]], 2.0);
    assert_eq!(dots.len(), 5);
    for (k, p) in dots.iter().enumerate() {
        assert!(p.abs_diff_eq(v(2.0 + 2.0 * k as f64, 5.0), 1e-9), "{p}");
    }
    // Drawn the other way it has the same dots.
    let mut back = dots_along(&[[v(10.0, 5.0), v(1.0, 5.0)]], 2.0);
    back.reverse();
    assert!(
        back.iter().zip(&dots).all(|(a, b)| a.abs_diff_eq(*b, 1e-9)) && back.len() == dots.len()
    );
    // A line cut in two by a hole: the pieces' dots are the whole line's, less the hole's.
    let sq = rect(0.0, 0.0, 30.0, 30.0);
    let holes = vec![rect(10.0, 10.0, 20.0, 20.0)];
    let whole = dots_along(&hatch(&sq, &[], 4.0, 45.0), 1.7);
    let cut = dots_along(&hatch(&sq, &holes, 4.0, 45.0), 1.7);
    assert!(cut.len() < whole.len());
    for p in &cut {
        assert!(
            whole.iter().any(|q| q.distance(*p) < 1e-6),
            "{p} is off the rhythm"
        );
        assert!(
            !(p.x > 10.0 + 1e-6 && p.x < 20.0 - 1e-6 && p.y > 10.0 + 1e-6 && p.y < 20.0 - 1e-6)
        );
    }
    // Dots of the glass hatch are 1.7 apart along each line.
    let line = dots_along(&[[v(0.0, 0.0), v(17.0, 17.0)]], 1.7);
    assert!(
        line.windows(2)
            .all(|w| (w[0].distance(w[1]) - 1.7).abs() < 1e-9)
    );
    assert_eq!(
        line.len(),
        (17.0 * 2.0_f64.sqrt() / 1.7).floor() as usize + 1
    );
}

// ---- Review tests: boundaries, conventions other modules rely on, and brute-force checks.

/// A small generator of the same numbers every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// A star-shaped polygon round `c`: concave, never self-crossing.
fn star(rng: &mut Lcg, c: DVec2, r0: f64, r1: f64, n: usize) -> Vec<DVec2> {
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            c + DVec2::new(a.cos(), a.sin()) * rng.range(r0, r1)
        })
        .collect()
}

fn far_from_rings(p: DVec2, rings: &[&[DVec2]], d: f64) -> bool {
    rings.iter().all(|r| {
        r.iter().enumerate().all(|(i, &a)| {
            let b = r[(i + 1) % r.len()];
            let e = b - a;
            let t = ((p - a).dot(e) / e.length_squared()).clamp(0.0, 1.0);
            (a + e * t).distance(p) > d
        })
    })
}

fn covered(p: DVec2, segments: &[[DVec2; 2]]) -> bool {
    segments.iter().any(|s| {
        let e = s[1] - s[0];
        let t = ((p - s[0]).dot(e) / e.length_squared()).clamp(0.0, 1.0);
        (s[0] + e * t).distance(p) < 1e-6
    })
}

#[test]
fn clipping_agrees_with_point_by_point_on_odd_shapes() {
    let mut rng = Lcg(7);
    for round in 0..60 {
        let c = v(rng.range(-50.0, 50.0), rng.range(-50.0, 50.0));
        let area = star(&mut rng, c, 6.0, 20.0, 5 + round % 9);
        // Holes: some inside, some over the edge, some over one another.
        let holes: Vec<Vec<DVec2>> = (0..round % 4)
            .map(|_| {
                let hc = c + v(rng.range(-15.0, 15.0), rng.range(-15.0, 15.0));
                star(&mut rng, hc, 1.0, 5.0, 3 + round % 5)
            })
            .collect();
        let mut rings: Vec<&[DVec2]> = vec![&area];
        rings.extend(holes.iter().map(Vec::as_slice));
        let mut segments = Vec::new();
        for _ in 0..25 {
            let a = c + v(rng.range(-25.0, 25.0), rng.range(-25.0, 25.0));
            let b = c + v(rng.range(-25.0, 25.0), rng.range(-25.0, 25.0));
            segments.push([a, b]);
        }
        // And some through the area's own corners, and along its edges.
        segments.push([area[0], area[2]]);
        segments.push([area[1] * 2.0 - area[3], area[3] * 2.0 - area[1]]);
        segments.push([area[0], area[1]]);
        for s in &segments {
            let out = clip_segments(&[*s], &area, &holes);
            for k in 0..=400 {
                let p = s[0].lerp(s[1], k as f64 / 400.0);
                if !far_from_rings(p, &rings, 1e-4) {
                    continue;
                }
                let inside = in_ring(&area, p) && !holes.iter().any(|h| in_ring(h, p));
                assert_eq!(covered(p, &out), inside, "round {round}: {p} of {s:?}");
            }
            // In order along the line, and no two touching.
            for w in out.windows(2) {
                let d = (s[1] - s[0]).normalize();
                assert!(d.dot(w[1][0]) > d.dot(w[0][1]) + 1e-9, "{out:?}");
            }
        }
    }
}

/// What a coursed pattern is, point by point: on a bed joint, or on a head joint of the
/// course it is in.
fn on_coursed_joint(p: DVec2, w: f64, h: f64, origin: DVec2, repeat: i64) -> bool {
    let q = p - origin;
    let whole = |x: f64| (x - x.round()).abs() < 1e-7;
    if whole(q.y / h) {
        return true;
    }
    let course = (q.y / h).floor() as i64;
    let shift = w * course.rem_euclid(repeat) as f64 / repeat as f64;
    whole((q.x - shift) / w)
}

#[test]
fn coursed_joints_are_right_wherever_the_origin_is() {
    let mut rng = Lcg(11);
    for round in 0..40 {
        let (w, h) = (rng.range(1.0, 13.0), rng.range(1.0, 7.0));
        let x0 = rng.range(-900.0, 900.0);
        let y0 = rng.range(-900.0, 900.0);
        let (aw, ah) = (rng.range(5.0, 70.0), rng.range(5.0, 40.0));
        let area = rect(x0, y0, x0 + aw, y0 + ah);
        let origin = v(x0 + rng.range(-200.0, 200.0), y0 + rng.range(-200.0, 200.0));
        for (pattern, repeat) in [
            (TilePattern::Stack, 1),
            (TilePattern::Brick, 2),
            (TilePattern::Third, 3),
        ] {
            let joints = tile_joints(&area, &[], &tile(w, h, pattern), origin);
            assert_inside(&joints, &area, &[]);
            assert_merged(&joints);
            for s in &joints {
                assert!(horizontal(s) || vertical(s));
                for k in 1..8 {
                    let p = s[0].lerp(s[1], k as f64 / 8.0);
                    assert!(on_coursed_joint(p, w, h, origin, repeat), "{pattern:?} {p}");
                }
            }
            // All of it: the length is what the courses come to.
            let mut want = 0.0;
            let k0 = ((y0 - origin.y) / h).floor() as i64;
            let k1 = ((y0 + ah - origin.y) / h).ceil() as i64;
            for k in k0..=k1 {
                let y = origin.y + k as f64 * h;
                if y > y0 + 1e-7 && y < y0 + ah - 1e-7 {
                    want += aw;
                }
                let (lo, hi) = (y.max(y0), (y + h).min(y0 + ah));
                if hi <= lo {
                    continue;
                }
                let shift = w * k.rem_euclid(repeat) as f64 / repeat as f64;
                let m0 = ((x0 - origin.x - shift) / w).floor() as i64;
                let m1 = ((x0 + aw - origin.x - shift) / w).ceil() as i64;
                for m in m0..=m1 {
                    let x = origin.x + shift + m as f64 * w;
                    if x > x0 + 1e-7 && x < x0 + aw - 1e-7 {
                        want += hi - lo;
                    }
                }
            }
            assert!(
                (length(&joints) - want).abs() < 1e-6,
                "round {round} {pattern:?}: {} not {want}",
                length(&joints)
            );
        }
    }
}

#[test]
fn a_full_tile_sits_at_the_origin_in_every_pattern() {
    // The tile at the origin, as the tile's own w and h say, has no joint across it and a
    // joint all round it: also for a tile that stands, and an origin inside the area.
    let area = rect(-40.0, -30.0, 50.0, 45.0);
    for (w, h) in [(6.0, 3.0), (3.0, 6.0), (4.0, 4.0), (12.0, 2.5)] {
        for origin in [v(0.0, 0.0), v(-7.25, 3.5), v(13.0, -11.0)] {
            for pattern in [
                TilePattern::Stack,
                TilePattern::Brick,
                TilePattern::Third,
                TilePattern::Herringbone,
            ] {
                let joints = tile_joints(&area, &[], &tile(w, h, pattern), origin);
                assert_merged(&joints);
                let what = format!("{w} x {h} {pattern:?} at {origin}");
                // Nothing crosses the tile.
                let inner = rect(origin.x, origin.y, origin.x + w, origin.y + h);
                assert!(
                    clip_segments(&joints, &inner, &[]).is_empty(),
                    "a joint crosses the first tile: {what}"
                );
                // Its four sides are joints.
                for k in 0..4 {
                    let (a, b) = (inner[k], inner[(k + 1) % 4]);
                    for t in [0.1, 0.5, 0.9] {
                        assert!(covered(a.lerp(b, t), &joints), "no joint round it: {what}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_tile_bigger_than_the_area_leaves_it_bare() {
    let area = rect(0.0, 0.0, 5.0, 2.5);
    for pattern in [
        TilePattern::Stack,
        TilePattern::Brick,
        TilePattern::Third,
        TilePattern::Herringbone,
    ] {
        let joints = tile_joints(&area, &[], &tile(6.0, 3.0, pattern), DVec2::ZERO);
        assert!(joints.is_empty(), "{pattern:?}: {joints:?}");
    }
    // An area exactly one tile: nothing either (its sides are the outline).
    let one = rect(0.0, 0.0, 6.0, 3.0);
    assert!(tile_joints(&one, &[], &tile(6.0, 3.0, TilePattern::Brick), DVec2::ZERO).is_empty());
}

#[test]
fn a_ring_closed_by_repeating_its_first_point_is_the_same_area() {
    let open = rect(0.0, 12.0, 60.0, 45.0);
    let mut closed = open.clone();
    closed.push(open[0]);
    let mut hole = rect(20.0, 12.0, 30.0, 40.0);
    hole.push(hole[0]);
    let t = tile(6.0, 3.0, TilePattern::Brick);
    assert_eq!(
        tile_joints(&closed, &[hole.clone()], &t, v(0.0, 12.0)),
        tile_joints(&open, &[rect(20.0, 12.0, 30.0, 40.0)], &t, v(0.0, 12.0))
    );
    assert_eq!(
        stipple(&closed, &[hole], 1.0),
        stipple(&open, &[rect(20.0, 12.0, 30.0, 40.0)], 1.0)
    );
}

#[test]
fn a_door_standing_on_the_floor_and_out_past_the_area() {
    // A wainscot 12" to 45" with a door hole from the floor (below the area) to 80" (above it).
    let area = rect(0.0, 12.0, 60.0, 45.0);
    let door = vec![rect(20.0, 0.0, 56.0, 80.0)];
    let joints = tile_joints(
        &area,
        &door,
        &tile(6.0, 3.0, TilePattern::Brick),
        v(0.0, 12.0),
    );
    assert_inside(&joints, &area, &door);
    let beds: Vec<_> = joints.iter().filter(|s| horizontal(s)).collect();
    // Each of the ten beds is in two pieces: 0..20 and 56..60.
    assert_eq!(beds.len(), 20);
    assert!(
        (length(
            &joints
                .iter()
                .filter(|s| horizontal(s))
                .copied()
                .collect::<Vec<_>>()
        ) - 10.0 * 24.0)
            .abs()
            < 1e-9
    );
    // Head joints at x = 20 would lie along the door's side: none there, none in the door.
    assert!(
        joints
            .iter()
            .all(|s| !vertical(s) || s[0].x < 20.0 - 1e-9 || s[0].x > 56.0 + 1e-9)
    );
    // Stipple and hatch keep out of it too.
    assert!(
        stipple(&area, &door, 0.5)
            .iter()
            .all(|p| p.x < 20.0 || p.x > 56.0)
    );
    assert_inside(&hatch(&area, &door, 1.5, 45.0), &area, &door);
}

#[test]
fn wild_sizes_do_not_panic() {
    // Numbers no drawing has: nothing comes back, and nothing overflows on the way.
    let huge = rect(-1e30, -1e30, 1e30, 1e30);
    let far = rect(1e18, 1e18, 1e18 + 4096.0, 1e18 + 4096.0);
    for area in [&huge, &far] {
        for p in [
            TilePattern::Stack,
            TilePattern::Brick,
            TilePattern::Third,
            TilePattern::Herringbone,
        ] {
            for o in [DVec2::ZERO, v(-1e300, 1e300), v(f64::MAX, f64::MIN)] {
                let _ = tile_joints(area, &[], &tile(1e-5, 1e-5, p), o);
                let _ = tile_joints(area, &[], &tile(6.0, 3.0, p), o);
                let _ = tile_joints(area, &[], &tile(1e300, 1e300, p), o);
            }
        }
        let _ = hatch(area, &[], 1e-6, 45.0);
        let _ = hatch(area, &[], 1e300, 1e300);
        let _ = stipple(area, &[], 1e-6);
        let _ = stipple(area, &[], 1e300);
        let _ = board_lines(area, &[], 1e-6, v(-1e300, 0.0));
        let _ = board_lines(area, &[], 2.0, v(f64::MAX, 0.0));
    }
    let _ = dots_along(&[[v(-1e30, 0.0), v(1e30, 0.0)]], 1e-6);
    let _ = dots_along(&[[v(-1e300, 0.0), v(1e300, 0.0)]], 1e-6);
    let _ = merge_segments(&[
        [v(-1e300, 1e300), v(1e300, -1e300)],
        [v(0.0, 0.0), v(1.0, 1.0)],
    ]);
    let _ = clip_segments(
        &[[v(-1e300, 0.0), v(1e300, 0.0)]],
        &rect(0.0, -1.0, 9.0, 1.0),
        &[],
    );
    // A sound area a long way from the origin still gets its joints.
    let away = rect(1e6, 1e6, 1e6 + 60.0, 1e6 + 33.0);
    let joints = tile_joints(&away, &[], &tile(6.0, 3.0, TilePattern::Brick), v(1e6, 1e6));
    assert_eq!(joints.len(), 114);
}

#[test]
fn stipple_dots_keep_their_distance() {
    // The reference's dots are 2.5 to 3.6 apart to the nearest, about one to 10 square
    // points: no two near enough to read as a blot, no bald patches.
    let area = rect(0.0, 0.0, 200.0, 120.0);
    let dots = stipple(&area, &[], 3.16);
    let per = dots.len() as f64 / (200.0 * 120.0);
    assert!((per - 0.1).abs() < 0.005, "{per} dots a square point");
    let mut nearest = Vec::with_capacity(dots.len());
    for (i, p) in dots.iter().enumerate() {
        let d = dots
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, q)| p.distance(*q))
            .fold(f64::INFINITY, f64::min);
        nearest.push(d);
    }
    nearest.sort_by(f64::total_cmp);
    let (least, median) = (nearest[0], nearest[nearest.len() / 2]);
    assert!(least > 2.0, "two dots {least} apart");
    assert!(median > 2.5 && median < 3.4, "median nearest {median}");
    assert!(nearest[nearest.len() - 1] < 4.2);
}

/// Writes the patterns as text for looking at (`ROOMS_PATTERN_DUMP=<file>`).
#[test]
fn dump_for_the_eye() {
    let Ok(path) = std::env::var("ROOMS_PATTERN_DUMP") else {
        return;
    };
    use std::fmt::Write;
    let mut out = String::new();
    let scale = 24.0; // 1/2" = 1'-0": 3 pt to the inch.
    let pt = |p: f64| p / 72.0 * scale;
    // A wall 96" x 107": base 12", wainscot to 45", an arched door, a mirror.
    let mut arch = vec![v(50.0, 0.0), v(86.0, 0.0), v(86.0, 80.0)];
    for k in 1..24 {
        let a = std::f64::consts::PI * k as f64 / 24.0;
        arch.push(v(68.0 + 18.0 * a.cos(), 80.0 + 18.0 * a.sin()));
    }
    arch.push(v(50.0, 80.0));
    let mirror = rect(12.0, 50.0, 40.0, 86.0);
    let holes = vec![arch.clone(), mirror.clone()];
    let wains = rect(0.0, 12.0, 96.0, 45.0);
    let field = rect(0.0, 45.0, 96.0, 107.0);
    fn seg(out: &mut String, name: &str, s: &[[DVec2; 2]]) {
        use std::fmt::Write;
        for s in s {
            writeln!(out, "L {name} {} {} {} {}", s[0].x, s[0].y, s[1].x, s[1].y).unwrap();
        }
    }
    seg(
        &mut out,
        "frame",
        &[
            [v(0.0, 0.0), v(96.0, 0.0)],
            [v(96.0, 0.0), v(96.0, 107.0)],
            [v(96.0, 107.0), v(0.0, 107.0)],
            [v(0.0, 107.0), v(0.0, 0.0)],
            [v(0.0, 12.0), v(50.0, 12.0)],
            [v(86.0, 12.0), v(96.0, 12.0)],
            [v(0.0, 45.0), v(50.0, 45.0)],
            [v(86.0, 45.0), v(96.0, 45.0)],
        ],
    );
    for ring in [&arch, &mirror] {
        let e: Vec<_> = (0..ring.len())
            .map(|i| [ring[i], ring[(i + 1) % ring.len()]])
            .collect();
        seg(&mut out, "object", &e);
    }
    seg(
        &mut out,
        "joint",
        &tile_joints(
            &wains,
            &holes,
            &tile(6.0, 3.0, TilePattern::Brick),
            v(0.0, 12.0),
        ),
    );
    for p in stipple(&field, &holes, pt(3.16)) {
        writeln!(out, "D stipple {} {}", p.x, p.y).unwrap();
    }
    for p in dots_along(&hatch(&mirror, &[], pt(4.0), 45.0), pt(1.7)) {
        writeln!(out, "D glass {} {}", p.x, p.y).unwrap();
    }
    // Beside it: the other bonds, boards and a plain hatch, each 40 x 40 with a round hole.
    let round: Vec<DVec2> = (0..32)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 32.0;
            v(20.0 + 7.0 * a.cos(), 20.0 + 7.0 * a.sin())
        })
        .collect();
    let cell = rect(0.0, 0.0, 40.0, 40.0);
    let cells: Vec<Vec<[DVec2; 2]>> = vec![
        tile_joints(
            &cell,
            std::slice::from_ref(&round),
            &tile(6.0, 3.0, TilePattern::Stack),
            DVec2::ZERO,
        ),
        tile_joints(
            &cell,
            std::slice::from_ref(&round),
            &tile(6.0, 3.0, TilePattern::Third),
            DVec2::ZERO,
        ),
        tile_joints(
            &cell,
            std::slice::from_ref(&round),
            &tile(6.0, 3.0, TilePattern::Herringbone),
            DVec2::ZERO,
        ),
        tile_joints(
            &cell,
            std::slice::from_ref(&round),
            &tile(2.0, 8.0, TilePattern::Herringbone),
            DVec2::ZERO,
        ),
        board_lines(&cell, std::slice::from_ref(&round), 1.75, DVec2::ZERO),
        hatch(&cell, std::slice::from_ref(&round), pt(4.0), 45.0),
    ];
    for (i, c) in cells.iter().enumerate() {
        let off = v(110.0 + 46.0 * (i % 3) as f64, 60.0 - 50.0 * (i / 3) as f64);
        let moved: Vec<_> = c.iter().map(|s| [s[0] + off, s[1] + off]).collect();
        seg(&mut out, "joint", &moved);
        let mut edge: Vec<_> = (0..4)
            .map(|k| [cell[k] + off, cell[(k + 1) % 4] + off])
            .collect();
        edge.extend((0..32).map(|k| [round[k] + off, round[(k + 1) % 32] + off]));
        seg(&mut out, "object", &edge);
    }
    std::fs::write(path, out).unwrap();
}

#[test]
fn dots_as_strokes() {
    let dots = [v(1.0, 2.0), v(f64::NAN, 0.0), v(-3.0, 4.0)];
    assert_eq!(
        dot_strokes(&dots, 0.5),
        vec![[v(0.75, 2.0), v(1.25, 2.0)], [v(-3.25, 4.0), v(-2.75, 4.0)]]
    );
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(dot_strokes(&dots, bad).is_empty());
    }
}

#[test]
fn stipple_does_not_depend_on_where_the_area_ends() {
    // The same dots in the part two areas share, however far either runs on, also across
    // the view's origin and with a spacing that isn't a round number.
    for spacing in [1.0, 1.0533, 0.37] {
        let small = rect(-6.3, -4.1, 9.7, 8.2);
        let big = rect(-41.0, -33.3, 57.9, 29.4);
        let a = stipple(&small, &[], spacing);
        let b: Vec<DVec2> = stipple(&big, &[], spacing)
            .into_iter()
            .filter(|p| p.x > -6.3 && p.x < 9.7 && p.y > -4.1 && p.y < 8.2)
            .collect();
        assert!(a.len() > 100);
        assert_eq!(a.len(), b.len(), "spacing {spacing}");
        for p in &a {
            assert!(b.iter().any(|q| q.distance(*p) < 1e-9), "{p} moved");
        }
    }
}

#[test]
fn glass_dots_are_points_along_the_diagonals_inside_the_area() {
    let area = [
        DVec2::new(0.0, 0.0),
        DVec2::new(20.0, 0.0),
        DVec2::new(20.0, 30.0),
        DVec2::new(0.0, 30.0),
    ];
    let hole = vec![
        DVec2::new(5.0, 5.0),
        DVec2::new(15.0, 5.0),
        DVec2::new(15.0, 15.0),
        DVec2::new(5.0, 15.0),
    ];
    let dots = dotted_hatch(&area, std::slice::from_ref(&hole), 4.0, 45.0, 1.7);
    // Area 600 less the hole's 100, one dot to every 4 x 1.7.
    let expected = 500.0 / (4.0 * 1.7);
    assert!(
        (dots.len() as f64 - expected).abs() < expected * 0.15,
        "{}",
        dots.len()
    );
    let dir = DVec2::from_angle(45f64.to_radians());
    for p in &dots {
        assert!(p.x >= -1e-9 && p.x <= 20.0 + 1e-9 && p.y >= -1e-9 && p.y <= 30.0 + 1e-9);
        assert!(
            !(p.x > 5.01 && p.x < 14.99 && p.y > 5.01 && p.y < 14.99),
            "{p} in the hole"
        );
        // On a diagonal: a whole number of spacings from the origin, across the lines.
        let across = dir.perp().dot(*p) / 4.0;
        assert!((across - across.round()).abs() < 1e-6, "{p}");
    }
    // The same as its two steps, and nothing for sizes that aren't.
    assert_eq!(
        dots,
        dots_along(&hatch(&area, std::slice::from_ref(&hole), 4.0, 45.0), 1.7)
    );
    assert!(dotted_hatch(&area, &[], 4.0, 45.0, 0.0).is_empty());
    assert!(dotted_hatch(&area, &[], f64::NAN, 45.0, 1.7).is_empty());
}
