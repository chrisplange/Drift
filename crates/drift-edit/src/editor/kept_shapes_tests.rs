//! An edit keeps shapes (the solver audit's PR 6, #350): where the relations leave room, lines
//! keep their lengths and directions and arcs their radii, ranked below the relations and the
//! geometry a relation names.

use drift_core::{Constraint, DVec2};

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> (EntityId, EntityId, EntityId) {
    let pa = ed.doc.add_point(a);
    let pb = ed.doc.add_point(b);
    (ed.doc.add_line(pa, pb).unwrap(), pa, pb)
}

fn length(ed: &Editor, a: EntityId, b: EntityId) -> f64 {
    ed.doc.point(a).unwrap().distance(ed.doc.point(b).unwrap())
}

fn direction(ed: &Editor, a: EntityId, b: EntityId) -> DVec2 {
    (ed.doc.point(b).unwrap() - ed.doc.point(a).unwrap()).normalize()
}

/// #350: a level line made Parallel to a slanted free line. Before, the slanted one (the
/// reference) was stretched from 10.4 to 27.04 mm, and with it active the level one from 20
/// to 52: named geometry had no length to keep, and the cheapest change took one. Now the
/// lines turn and neither stretches, with or without the level one held level, and whichever
/// is active (#333's rule: the active one stays).
#[test]
fn parallel_keeps_both_lines_lengths() {
    for held_level in [false, true] {
        for active in [None, Some(0), Some(1)] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let level = line(&mut ed, v(0.0, 0.0), v(20.0, 0.0));
            let slanted = line(&mut ed, v(30.0, 0.0), v(34.0, 9.6));
            ed.commit("Lines");
            if held_level {
                ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: level.0 }])
                    .unwrap();
            }
            let lines = [level.0, slanted.0];
            ed.selection = lines.into_iter().collect();
            ed.set_active(active.map(|i| lines[i]));
            ed.add_picked_constraints(
                "Parallel",
                &[Constraint::Parallel {
                    a: level.0,
                    b: slanted.0,
                }],
            )
            .unwrap();
            let what = format!("held level {held_level}, active {active:?}");
            assert!(
                (length(&ed, level.1, level.2) - 20.0).abs() < 1e-6,
                "{what}"
            );
            assert!(
                (length(&ed, slanted.1, slanted.2) - 10.4).abs() < 1e-6,
                "{what}"
            );
            let (u, w) = (
                direction(&ed, level.1, level.2),
                direction(&ed, slanted.1, slanted.2),
            );
            assert!(u.perp_dot(w).abs() < 1e-9, "{what}: parallel");
        }
    }
}

/// A dimension typed on a side of a four-sided outline nothing holds square: the side moves
/// across, keeping its direction, and the two beside it stretch along themselves, keeping
/// theirs. (Before, the least change moved the side's far end alone, and the side beside it
/// tilted.)
#[test]
fn a_typed_size_moves_the_side_across_and_keeps_the_outline_square() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 25.0), v(0.0, 25.0)];
    let p: Vec<EntityId> = corners.iter().map(|&c| ed.doc.add_point(c)).collect();
    let sides: Vec<EntityId> = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    ed.doc
        .add_constraint(Constraint::Fix {
            point: p[0],
            at: corners[0],
        })
        .unwrap();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: p[0],
            b: p[1],
            value: 40.0,
        })
        .unwrap();
    assert!(ed.commit("Outline"));
    let before: Vec<DVec2> = (0..4)
        .map(|k| direction(&ed, p[k], p[(k + 1) % 4]))
        .collect();
    ed.set_dimension(width, 50.0).unwrap();
    assert!((length(&ed, p[0], p[1]) - 50.0).abs() < 1e-6);
    for k in 0..4 {
        let now = direction(&ed, p[k], p[(k + 1) % 4]);
        assert!(
            now.perp_dot(before[k]).abs() < 1e-6 && now.dot(before[k]) > 0.0,
            "side {:?} turned: {:?} -> {now:?}",
            sides[k],
            before[k]
        );
    }
}

/// A free 3" by 2.19" rectangle (no relations, its top side's ends one horizontal distance
/// apart), as a user drew it, to the last bit saved: its bottom is level only to round-off
/// (4.7e-9 rad). Its points, and the width's id.
fn free_rectangle() -> (Editor, Vec<EntityId>, ConstraintId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corners = [
        v(-99.93260320134793, 39.4776748104465),
        v(-23.73260320188276, 39.477674810446324),
        v(-23.732603201722476, -16.23789542540797),
        v(-99.93260320150517, -16.237895781322223),
    ];
    let p: Vec<EntityId> = corners.iter().map(|&c| ed.doc.add_point(c)).collect();
    for k in 0..4 {
        ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap();
    }
    let width = ed
        .doc
        .add_constraint(Constraint::HorizontalDistance {
            a: p[0],
            b: p[1],
            value: 76.19999999999999,
        })
        .unwrap();
    assert!(ed.commit("Outline"));
    (ed, p, width)
}

/// That the rectangle is `value` wide, its sides as they were drawn (`before`), and as tall
/// as it was (`height`).
fn still_square(
    ed: &Editor,
    p: &[EntityId],
    before: &[DVec2],
    height: f64,
    value: f64,
    what: &str,
) {
    let (a, b) = (ed.doc.point(p[0]).unwrap(), ed.doc.point(p[1]).unwrap());
    assert!(
        ((b.x - a.x) - value).abs() < 1e-6 * value,
        "{what}: {a:?} {b:?}"
    );
    for k in 0..4 {
        let now = direction(ed, p[k], p[(k + 1) % 4]);
        assert!(
            now.perp_dot(before[k]).abs() < 1e-6 && now.dot(before[k]) > 0.0,
            "{what}: side {k} turned: {:?} -> {now:?}",
            before[k]
        );
    }
    for (a, b) in [(p[1], p[2]), (p[3], p[0])] {
        let now = length(ed, a, b);
        assert!(
            (now - height).abs() < 1e-6 * height,
            "{what}: a {height} mm side is now {now} mm"
        );
    }
}

fn sides(ed: &Editor, p: &[EntityId]) -> Vec<DVec2> {
    (0..4)
        .map(|k| direction(ed, p[k], p[(k + 1) % 4]))
        .collect()
}

/// A free rectangle's width typed, from a third as wide to 20,000 times: the far side slides
/// across (`slide_typed_distance`), square and as tall as it was, and a second size typed
/// past the first does the same. Before, the solve moved the measured corner alone and
/// turned the side beside it, then met that side's direction again along its gradient,
/// which grew the height with the width (6" wide came out 4.7" tall, 27' wide 27' 8"
/// tall); typed 10' it left a parallelogram, its ends turned some 80°; and typed 27' (8.2 m
/// on a sketch some 94 mm across, each step held to the drawing) it ran out of steps and
/// was refused as a conflict.
#[test]
fn a_size_typed_far_longer_than_the_drawing_lands_square() {
    for feet in [1.0 / 12.0, 0.5, 10.0, 27.0, 200.0, 1000.0, 5000.0] {
        let (mut ed, p, width) = free_rectangle();
        let (before, height) = (sides(&ed, &p), length(&ed, p[1], p[2]));
        let value = feet * 12.0 * 25.4;
        ed.set_dimension(width, value)
            .unwrap_or_else(|e| panic!("{feet}': {e:?}"));
        still_square(&ed, &p, &before, height, value, &format!("{feet}'"));
        let value = 2.0 * value;
        ed.set_dimension(width, value)
            .unwrap_or_else(|e| panic!("{feet}' then twice: {e:?}"));
        still_square(
            &ed,
            &p,
            &before,
            height,
            value,
            &format!("{feet}' then twice"),
        );
    }
}

/// The same with one corner fixed and the width a plain distance (the sketch of
/// `a_typed_size_moves_the_side_across_and_keeps_the_outline_square`), its 40 mm typed as
/// 400 mm. Before, it landed with the side across turned 17° and the far side 2°.
#[test]
fn a_size_typed_ten_times_longer_beside_a_fixed_corner_lands_square() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 25.0), v(0.0, 25.0)];
    let p: Vec<EntityId> = corners.iter().map(|&c| ed.doc.add_point(c)).collect();
    for k in 0..4 {
        ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap();
    }
    ed.doc
        .add_constraint(Constraint::Fix {
            point: p[0],
            at: corners[0],
        })
        .unwrap();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: p[0],
            b: p[1],
            value: 40.0,
        })
        .unwrap();
    assert!(ed.commit("Outline"));
    let before = sides(&ed, &p);
    ed.set_dimension(width, 400.0).unwrap();
    for k in 0..4 {
        let now = direction(&ed, p[k], p[(k + 1) % 4]);
        assert!(
            now.perp_dot(before[k]).abs() < 1e-6 && now.dot(before[k]) > 0.0,
            "side {k} turned: {:?} -> {now:?}",
            before[k]
        );
    }
    assert!((length(&ed, p[1], p[2]) - 25.0).abs() < 1e-6);
}

/// A `w` by `h` rectangle from the origin, counter-clockwise from its bottom-left corner,
/// in an open transaction; with `related`, its sides Horizontal and Vertical. The editor,
/// its corners and its sides (bottom, right, top, left).
fn rect_from_origin(w: f64, h: f64, related: bool) -> (Editor, Vec<EntityId>, Vec<EntityId>) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corners = [v(0.0, 0.0), v(w, 0.0), v(w, h), v(0.0, h)];
    let p: Vec<EntityId> = corners.iter().map(|&c| ed.doc.add_point(c)).collect();
    let l: Vec<EntityId> = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    if related {
        for (k, &line) in l.iter().enumerate() {
            let c = if k % 2 == 0 {
                Constraint::Horizontal { line }
            } else {
                Constraint::Vertical { line }
            };
            ed.doc.add_constraint(c).unwrap();
        }
    }
    (ed, p, l)
}

/// A Distance between `a` and `b` at what it measures now.
fn distance_as_drawn(ed: &mut Editor, a: EntityId, b: EntityId) -> ConstraintId {
    let value = ed.doc.point(a).unwrap().distance(ed.doc.point(b).unwrap());
    ed.doc
        .add_constraint(Constraint::Distance { a, b, value })
        .unwrap()
}

fn point_at(ed: &Editor, p: EntityId) -> DVec2 {
    ed.doc.point(p).unwrap()
}

/// Two rooms side by side, sharing a wall, every side level or upright, only the left
/// room's width dimensioned, typed 100 to 150: the shared wall moves and the far wall
/// stays at 200, the right room narrowing, as SolidWorks, Onshape and Fusion move as
/// little as they can. (The slide once carried what lay beyond the slid end along it: the
/// far wall went to 250.)
#[test]
fn a_room_typed_wider_leaves_its_neighbours_far_wall() {
    let (mut ed, p, _) = rect_from_origin(100.0, 50.0, true);
    let far_bottom = ed.doc.add_point(v(200.0, 0.0));
    let far_top = ed.doc.add_point(v(200.0, 50.0));
    let bottom = ed.doc.add_line(p[1], far_bottom).unwrap();
    let far = ed.doc.add_line(far_bottom, far_top).unwrap();
    let top = ed.doc.add_line(far_top, p[2]).unwrap();
    for c in [
        Constraint::Horizontal { line: bottom },
        Constraint::Vertical { line: far },
        Constraint::Horizontal { line: top },
    ] {
        ed.doc.add_constraint(c).unwrap();
    }
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Rooms"));
    ed.set_dimension(width, 150.0).unwrap();
    assert!((point_at(&ed, p[1]).x - 150.0).abs() < 1e-6);
    let far = point_at(&ed, far_bottom);
    assert!((far.x - 200.0).abs() < 1e-6, "the far wall moved: {far:?}");
}

/// A 50 mm box inside a 200 mm frame, tied across to it by one level line, the box typed
/// 50 to 80 wide: the frame stays 200 wide and the tie gives. (The slide once carried the
/// tie, and the frame with it, to 230.)
#[test]
fn a_box_tied_out_to_its_frame_leaves_the_frame_alone() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let f: Vec<EntityId> = [
        v(0.0, 0.0),
        v(200.0, 0.0),
        v(200.0, 25.0),
        v(200.0, 100.0),
        v(0.0, 100.0),
    ]
    .iter()
    .map(|&c| ed.doc.add_point(c))
    .collect();
    for k in 0..5 {
        ed.doc.add_line(f[k], f[(k + 1) % 5]).unwrap();
    }
    let b: Vec<EntityId> = [v(50.0, 25.0), v(100.0, 25.0), v(100.0, 75.0), v(50.0, 75.0)]
        .iter()
        .map(|&c| ed.doc.add_point(c))
        .collect();
    for k in 0..4 {
        ed.doc.add_line(b[k], b[(k + 1) % 4]).unwrap();
    }
    ed.doc.add_line(b[1], f[2]).unwrap();
    let width = ed
        .doc
        .add_constraint(Constraint::HorizontalDistance {
            a: b[0],
            b: b[1],
            value: 50.0,
        })
        .unwrap();
    assert!(ed.commit("Frame and box"));
    ed.set_dimension(width, 80.0).unwrap();
    let frame = point_at(&ed, f[1]).x - point_at(&ed, f[0]).x;
    assert!(
        (frame - 200.0).abs() < 1e-6,
        "the frame is now {frame} wide"
    );
}

/// A 100 by 50 room, its sides level and upright, a partition 20 in from its right corner
/// (its foot on the bottom wall, a Distance of 20 from the corner), the room typed 60 wide:
/// the partition comes with the corner, to x = 40. A slide alone carries the corner past
/// the foot, which a relation ties to it, not a line, and the distance is met again from
/// the far side, outside the room: the slide is taken back for it.
#[test]
fn a_partition_dimensioned_from_a_corner_stays_in_the_room() {
    let (mut ed, p, l) = rect_from_origin(100.0, 50.0, true);
    let foot = ed.doc.add_point(v(80.0, 0.0));
    let head = ed.doc.add_point(v(80.0, 50.0));
    let partition = ed.doc.add_line(foot, head).unwrap();
    for c in [
        Constraint::Vertical { line: partition },
        Constraint::PointOnCurve {
            point: foot,
            curve: l[0],
        },
        Constraint::PointOnCurve {
            point: head,
            curve: l[2],
        },
    ] {
        ed.doc.add_constraint(c).unwrap();
    }
    distance_as_drawn(&mut ed, p[1], foot);
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Room"));
    ed.set_dimension(width, 60.0).unwrap();
    let (corner, foot) = (point_at(&ed, p[1]), point_at(&ed, foot));
    assert!((corner.x - 60.0).abs() < 1e-6, "{corner:?}");
    assert!(
        foot.x < corner.x,
        "the partition is outside the room: foot {foot:?}, corner {corner:?}"
    );
}

/// A plate with a hole 25 up from its bottom and a Distance from its bottom-right corner,
/// typed 75 and then 60 wide: the hole stays inside, 20 in from the edge. (A slide that
/// breaks the hole's distance isn't made; one that leaves it met from the far side is
/// taken back.)
#[test]
fn a_hole_dimensioned_from_a_corner_stays_on_the_plate() {
    for typed in [75.0, 60.0] {
        let (mut ed, p, _) = rect_from_origin(100.0, 50.0, true);
        let hole = ed.doc.add_point(v(80.0, 25.0));
        ed.doc.add_circle(hole, 5.0).unwrap();
        distance_as_drawn(&mut ed, p[1], hole);
        ed.doc
            .add_constraint(Constraint::VerticalDistance {
                a: p[0],
                b: hole,
                value: 25.0,
            })
            .unwrap();
        let width = distance_as_drawn(&mut ed, p[0], p[1]);
        assert!(ed.commit("Plate"));
        ed.set_dimension(width, typed).unwrap();
        let (corner, hole) = (point_at(&ed, p[1]), point_at(&ed, hole));
        assert!(
            hole.x < corner.x,
            "{typed} wide: the hole is off the plate: {hole:?}, corner {corner:?}"
        );
    }
}

/// A free rectangle whose right side is also 100 across from a fixed point, its width
/// typed 3000: the end the sketch locates stays, and the other end goes (the bottom within
/// a degree of level). A slide of the located end would break that distance, so none is
/// made. (Slid, the solve brought the end back by turning the bottom 88°.)
#[test]
fn a_width_typed_beside_a_located_side_moves_the_other_side() {
    let (mut ed, p, _) = rect_from_origin(100.0, 50.0, false);
    let origin = ed.doc.add_point(v(0.0, -20.0));
    ed.doc
        .add_constraint(Constraint::Fix {
            point: origin,
            at: v(0.0, -20.0),
        })
        .unwrap();
    ed.doc
        .add_constraint(Constraint::HorizontalDistance {
            a: origin,
            b: p[1],
            value: 100.0,
        })
        .unwrap();
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Outline"));
    ed.set_dimension(width, 3000.0).unwrap();
    let bottom = (point_at(&ed, p[1]) - point_at(&ed, p[0])).normalize();
    assert!(
        bottom.y.abs() < 0.1,
        "the bottom turned {:.1} degrees",
        bottom.y.atan2(bottom.x).to_degrees()
    );
}

/// Lines `pts` in a closed loop: its points and its sides, in order.
fn closed_loop(ed: &mut Editor, pts: &[DVec2]) -> (Vec<EntityId>, Vec<EntityId>) {
    let p: Vec<EntityId> = pts.iter().map(|&c| ed.doc.add_point(c)).collect();
    let n = p.len();
    let l = (0..n)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % n]).unwrap())
        .collect();
    (p, l)
}

fn level_or_plumb(ed: &mut Editor, line: EntityId, level: bool) {
    let c = if level {
        Constraint::Horizontal { line }
    } else {
        Constraint::Vertical { line }
    };
    ed.doc.add_constraint(c).unwrap();
}

/// The two rooms, the neighbour's top not held level and drawn level, then 0.2 mm out of
/// level, its typed width 100 to 150: the far wall stays (to the solve's few millimetres
/// where the top isn't held). A line joined to what moves that is neither square to the
/// slide nor along it stops the slide. (It carried the neighbour across: the far wall went
/// to 250 for a top 0.11° off level.)
#[test]
fn a_neighbour_drawn_a_hair_out_of_level_keeps_its_far_wall() {
    for rise in [0.0, 0.2] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let (p, l) = closed_loop(
            &mut ed,
            &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)],
        );
        for (k, &line) in l.iter().enumerate() {
            level_or_plumb(&mut ed, line, k % 2 == 0);
        }
        let fb = ed.doc.add_point(v(200.0, 0.0));
        let ft = ed.doc.add_point(v(200.0, 50.0 + rise));
        let bottom = ed.doc.add_line(p[1], fb).unwrap();
        let far = ed.doc.add_line(fb, ft).unwrap();
        ed.doc.add_line(ft, p[2]).unwrap();
        level_or_plumb(&mut ed, bottom, true);
        level_or_plumb(&mut ed, far, false);
        let width = distance_as_drawn(&mut ed, p[0], p[1]);
        assert!(ed.commit("Rooms"));
        ed.set_dimension(width, 150.0).unwrap();
        let far = point_at(&ed, fb);
        assert!(
            (far.x - 200.0).abs() < 5.0,
            "rise {rise}: the far wall moved: {far:?}"
        );
    }
}

/// A room and a lean-to (its floor level, its far wall upright, its roof sloping down from
/// the room's corner), the room typed 100 to 150: the lean-to's far wall stays. (Slid, the
/// sloped roof carried it to 250.)
#[test]
fn a_room_typed_wider_leaves_its_lean_tos_far_wall() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (p, l) = closed_loop(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)],
    );
    for (k, &line) in l.iter().enumerate() {
        level_or_plumb(&mut ed, line, k % 2 == 0);
    }
    let fb = ed.doc.add_point(v(200.0, 0.0));
    let ft = ed.doc.add_point(v(200.0, 30.0));
    let floor = ed.doc.add_line(p[1], fb).unwrap();
    let far = ed.doc.add_line(fb, ft).unwrap();
    ed.doc.add_line(ft, p[2]).unwrap();
    level_or_plumb(&mut ed, floor, true);
    level_or_plumb(&mut ed, far, false);
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Rooms"));
    ed.set_dimension(width, 150.0).unwrap();
    assert!((point_at(&ed, p[1]).x - 150.0).abs() < 1e-6);
    let far = point_at(&ed, fb);
    assert!((far.x - 200.0).abs() < 5.0, "the far wall moved: {far:?}");
}

/// The box in its frame, tied by a slanted strut rather than a level line, typed 50 to 80:
/// the frame stays near 200 wide. (Slid, the strut carried the frame to 230.)
#[test]
fn a_box_strutted_out_to_its_frame_leaves_the_frame_alone() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (f, fl) = closed_loop(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(200.0, 0.0),
            v(200.0, 60.0),
            v(200.0, 100.0),
            v(0.0, 100.0),
        ],
    );
    for (k, level) in [true, false, false, true, false].into_iter().enumerate() {
        level_or_plumb(&mut ed, fl[k], level);
    }
    let (b, bl) = closed_loop(
        &mut ed,
        &[v(50.0, 25.0), v(100.0, 25.0), v(100.0, 75.0), v(50.0, 75.0)],
    );
    for (k, &line) in bl.iter().enumerate() {
        level_or_plumb(&mut ed, line, k % 2 == 0);
    }
    ed.doc.add_line(b[1], f[2]).unwrap();
    let width = distance_as_drawn(&mut ed, b[0], b[1]);
    assert!(ed.commit("Frame"));
    ed.set_dimension(width, 80.0).unwrap();
    assert!((point_at(&ed, b[1]).x - 130.0).abs() < 1e-6);
    let frame = point_at(&ed, f[1]).x - point_at(&ed, f[0]).x;
    assert!((frame - 200.0).abs() < 10.0, "the frame is {frame} wide");
}

/// The lean-to with an arched roof (an arc from the room's corner to the far wall's top),
/// and the box braced out to its frame by an arc: no slide through a curve, so the far
/// wall and the frame stay. (The slide carried a curve whole, and what it joined with it:
/// the far wall went to 250 and the frame to 230.)
#[test]
fn a_neighbour_joined_by_an_arc_stays() {
    // The lean-to.
    let mut ed = Editor::default();
    ed.doc.begin();
    let (p, l) = closed_loop(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)],
    );
    for (k, &line) in l.iter().enumerate() {
        level_or_plumb(&mut ed, line, k % 2 == 0);
    }
    let fb = ed.doc.add_point(v(200.0, 0.0));
    let ft = ed.doc.add_point(v(200.0, 50.0));
    let floor = ed.doc.add_line(p[1], fb).unwrap();
    let far = ed.doc.add_line(fb, ft).unwrap();
    let centre = ed.doc.add_point(v(150.0, 0.0));
    ed.doc.add_arc(centre, ft, p[2]).unwrap();
    level_or_plumb(&mut ed, floor, true);
    level_or_plumb(&mut ed, far, false);
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Rooms"));
    ed.set_dimension(width, 150.0).unwrap();
    assert!((point_at(&ed, p[1]).x - 150.0).abs() < 1e-6);
    let far = point_at(&ed, fb);
    assert!(
        (far.x - 200.0).abs() < 5.0,
        "the lean-to's far wall moved: {far:?}"
    );

    // The braced box.
    let mut ed = Editor::default();
    ed.doc.begin();
    let (f, fl) = closed_loop(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(200.0, 0.0),
            v(200.0, 60.0),
            v(200.0, 100.0),
            v(0.0, 100.0),
        ],
    );
    for (k, level) in [true, false, false, true, false].into_iter().enumerate() {
        level_or_plumb(&mut ed, fl[k], level);
    }
    let (b, bl) = closed_loop(
        &mut ed,
        &[v(50.0, 25.0), v(100.0, 25.0), v(100.0, 75.0), v(50.0, 75.0)],
    );
    for (k, &line) in bl.iter().enumerate() {
        level_or_plumb(&mut ed, line, k % 2 == 0);
    }
    let (s, e) = (v(100.0, 25.0), v(200.0, 60.0));
    let c = (s + e) / 2.0 - (e - s).perp().normalize() * 80.0;
    let centre = ed.doc.add_point(c);
    ed.doc.add_arc(centre, b[1], f[2]).unwrap();
    let width = distance_as_drawn(&mut ed, b[0], b[1]);
    assert!(ed.commit("Frame"));
    ed.set_dimension(width, 80.0).unwrap();
    assert!((point_at(&ed, b[1]).x - 130.0).abs() < 1e-6);
    let frame = point_at(&ed, f[1]).x - point_at(&ed, f[0]).x;
    assert!((frame - 200.0).abs() < 10.0, "the frame is {frame} wide");
}

/// A room typed 60 wide with a partition foot held at a distance from its right corner
/// equal to another foot's from its left (an EqualDistance): the foot stays in the room.
/// (Slid, the corner passed the foot and the equal distance was met again outside, at 80:
/// the half-way check catches it.)
#[test]
fn a_foot_held_equal_distance_from_a_slid_corner_stays_in_the_room() {
    let (mut ed, p, l) = rect_from_origin(100.0, 50.0, true);
    let foot0 = ed.doc.add_point(v(20.0, 0.0));
    let foot = ed.doc.add_point(v(80.0, 0.0));
    for c in [
        Constraint::PointOnCurve {
            point: foot0,
            curve: l[0],
        },
        Constraint::PointOnCurve {
            point: foot,
            curve: l[0],
        },
        Constraint::HorizontalDistance {
            a: p[0],
            b: foot0,
            value: 20.0,
        },
        Constraint::EqualDistance {
            a: p[1],
            b: foot,
            c: p[0],
            d: foot0,
        },
    ] {
        ed.doc.add_constraint(c).unwrap();
    }
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Room"));
    ed.set_dimension(width, 60.0).unwrap();
    let (corner, foot) = (point_at(&ed, p[1]), point_at(&ed, foot));
    assert!((corner.x - 60.0).abs() < 1e-6, "{corner:?}");
    assert!(
        foot.x < corner.x,
        "the foot is outside the room: {foot:?}, corner {corner:?}"
    );
}

/// A plate's corner on a free circle, and on a free arc, centred 20 in from it, the plate
/// typed 60 wide: the round comes with the corner, inside the plate. (Slid, the corner
/// landed on the round's far side, met, and the round stayed outside.)
#[test]
fn a_round_through_a_slid_corner_comes_with_it() {
    for arc in [false, true] {
        let (mut ed, p, _) = rect_from_origin(100.0, 50.0, true);
        let centre = ed.doc.add_point(v(80.0, 0.0));
        let round = if arc {
            let s = ed.doc.add_point(v(80.0, 20.0));
            let e = ed.doc.add_point(v(80.0, -20.0));
            ed.doc.add_arc(centre, e, s).unwrap()
        } else {
            ed.doc.add_circle(centre, 20.0).unwrap()
        };
        ed.doc
            .add_constraint(Constraint::PointOnCurve {
                point: p[1],
                curve: round,
            })
            .unwrap();
        let width = distance_as_drawn(&mut ed, p[0], p[1]);
        assert!(ed.commit("Plate"));
        ed.set_dimension(width, 60.0).unwrap();
        let (corner, c) = (point_at(&ed, p[1]), point_at(&ed, centre));
        assert!(
            c.x < corner.x,
            "arc {arc}: the round is outside: centre {c:?}, corner {corner:?}"
        );
    }
}

/// The located side again, but its distance already 0.5 off before the edit (a drawing
/// opened with a relation unmet): still no slide, and the other side goes. (A check of
/// what is newly unmet passed it, and the bottom turned 88°.)
#[test]
fn a_located_end_already_unmet_is_still_not_slid() {
    let (mut ed, p, _) = rect_from_origin(100.0, 50.0, false);
    let origin = ed.doc.add_point(v(0.0, -20.0));
    ed.doc
        .add_constraint(Constraint::Fix {
            point: origin,
            at: v(0.0, -20.0),
        })
        .unwrap();
    let located = ed
        .doc
        .add_constraint(Constraint::HorizontalDistance {
            a: origin,
            b: p[1],
            value: 100.0,
        })
        .unwrap();
    let width = distance_as_drawn(&mut ed, p[0], p[1]);
    assert!(ed.commit("Outline"));
    ed.doc.begin();
    ed.doc
        .set_constraint(
            located,
            Constraint::HorizontalDistance {
                a: origin,
                b: p[1],
                value: 100.5,
            },
        )
        .unwrap();
    ed.doc.commit("Unsolved");
    assert!(drift_solver::unmet_with(&ed.doc, 1e-8, None).contains(&located));
    ed.set_dimension(width, 3000.0).unwrap();
    let bottom = (point_at(&ed, p[1]) - point_at(&ed, p[0])).normalize();
    assert!(
        bottom.y.abs() < 0.1,
        "the bottom turned {:.1} degrees",
        bottom.y.atan2(bottom.x).to_degrees()
    );
}

fn circle_radius(ed: &Editor, circle: EntityId) -> f64 {
    match ed.doc.get(circle).unwrap().kind {
        EntityKind::Circle { radius, .. } => radius,
        _ => unreachable!(),
    }
}

/// A circle keeps its radius in an edit as an arc does (the main-fix PR's rule for drags,
/// carried to commits): a slanted line a circle is tangent to made Horizontal moves the
/// circle with it, and the circle keeps its size.
#[test]
fn a_relation_beside_a_circle_keeps_its_radius() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (edge, _, _) = line(&mut ed, v(0.0, 0.0), v(30.0, 3.0));
    let centre = ed.doc.add_point(v(15.0, 12.0));
    let circle = ed.doc.add_circle(centre, 10.0).unwrap();
    ed.doc
        .add_constraint(Constraint::Tangent { a: edge, b: circle })
        .unwrap();
    assert!(ed.commit("Edge and circle"));
    let radius = circle_radius(&ed, circle);
    ed.selection = [edge].into_iter().collect();
    ed.add_picked_constraints("Horizontal", &[Constraint::Horizontal { line: edge }])
        .unwrap();
    assert!(
        (circle_radius(&ed, circle) - radius).abs() < 1e-6 * radius,
        "radius {radius} -> {}",
        circle_radius(&ed, circle)
    );
}

/// A triangle: an upright side (corner to foot), a top side (corner to a free end, 52 mm)
/// square to it, and a third side closing the free end back to the foot; the angle between
/// the upright and the top dimensioned at 90° (`swap`: named top first, at 270°).
struct Triangle {
    ed: Editor,
    corner: EntityId,
    foot: EntityId,
    free: EntityId,
    angle: ConstraintId,
}

fn triangle(swap: bool) -> Triangle {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corner = ed.doc.add_point(v(136.0, 77.0));
    let foot = ed.doc.add_point(v(136.0, 14.0));
    let free = ed.doc.add_point(v(188.0, 77.0));
    let upright = ed.doc.add_line(corner, foot).unwrap();
    let top = ed.doc.add_line(corner, free).unwrap();
    ed.doc.add_line(free, foot).unwrap();
    ed.commit("Triangle");
    let (a, b, degrees) = if swap {
        (top, upright, 270.0)
    } else {
        (upright, top, 90.0)
    };
    let angle = ed
        .add_constraints("Angle", &[Constraint::Angle { a, b, degrees }])
        .unwrap()[0];
    Triangle {
        ed,
        corner,
        foot,
        free,
        angle,
    }
}

/// Where the top side's free end is with the top turned `degrees` from the upright about
/// the corner, at its 52 mm.
fn turned_top(degrees: f64) -> DVec2 {
    let t = degrees.to_radians();
    v(136.0 + 52.0 * t.sin(), 77.0 - 52.0 * t.cos())
}

/// The angle typed 90° to 145°. Keeping the third side's direction put the free end where
/// that direction meets the turned top side: nearly parallel at 145°, so 460 mm out on a
/// 52 mm side, flung far from the drawing. Now the top side turns about the corner and
/// keeps its length, and the third follows.
#[test]
fn a_typed_angle_turns_a_triangle_side_instead_of_flinging_it() {
    let mut t = triangle(false);
    t.ed.set_dimension(t.angle, 145.0).unwrap();
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(turned_top(145.0)) < 1e-6, "{at:?}");
    assert!((length(&t.ed, t.corner, t.free) - 52.0).abs() < 1e-6);
    assert!(t.ed.doc.point(t.corner).unwrap().distance(v(136.0, 77.0)) < 1e-9);
    assert!(t.ed.doc.point(t.foot).unwrap().distance(v(136.0, 14.0)) < 1e-9);
}

/// Every angle turns the top the same way, with no jump between near values (a first
/// fix took the turn only past a 3× stretch: 125° flung the end to (259, 163), 126° put it
/// at (178, 108)); typed in steps it lands where typed at once, and typed back to 90° the
/// triangle is as it was.
#[test]
fn every_typed_angle_turns_the_side_alike() {
    for degrees in [95.0, 120.0, 125.0, 126.0, 160.0, 179.0, 60.0, 30.0] {
        let mut t = triangle(false);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let at = t.ed.doc.point(t.free).unwrap();
        assert!(
            at.distance(turned_top(degrees)) < 1e-6,
            "{degrees}°: {at:?}"
        );
    }
    let mut t = triangle(false);
    for degrees in (19..=29).map(|k| f64::from(k) * 5.0) {
        t.ed.set_dimension(t.angle, degrees).unwrap();
    }
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(turned_top(145.0)) < 1e-6, "in steps: {at:?}");
    t.ed.set_dimension(t.angle, 90.0).unwrap();
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(v(188.0, 77.0)) < 1e-6, "back: {at:?}");
}

/// A fillet at the foot keeps its radius while the top turns (a first fix ranked the
/// turned side's length above the radii: R8 grew to 17.11 at 160°).
#[test]
fn a_typed_angle_turning_a_side_grows_no_fillet() {
    let mut t = triangle(false);
    let arc = t.ed.fillet(t.foot, 8.0).unwrap();
    t.ed.set_dimension(t.angle, 160.0).unwrap();
    let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
    assert!((r - 8.0).abs() < 1e-6, "R {r}");
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(turned_top(160.0)) < 1e-6, "{at:?}");
}

/// A line hanging off the free end is carried along at its length (a first fix shortened
/// a 39.4 mm one by 2.2 mm at 155°; keeping shapes alone left a sliver, and the solve as
/// before then flung the top to 507 mm).
#[test]
fn a_typed_angle_carries_a_line_hanging_off_the_turned_side() {
    for degrees in [145.0, 155.0] {
        let mut t = triangle(false);
        t.ed.doc.begin();
        let end = t.ed.doc.add_point(v(220.0, 100.0));
        t.ed.doc.add_line(t.free, end).unwrap();
        t.ed.commit("Tail");
        let tail = length(&t.ed, t.free, end);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        assert!(
            (length(&t.ed, t.free, end) - tail).abs() < 1e-6,
            "{degrees}°"
        );
        let at = t.ed.doc.point(t.free).unwrap();
        assert!(
            at.distance(turned_top(degrees)) < 1e-6,
            "{degrees}°: {at:?}"
        );
    }
}

/// With the top side fixed, the upright turns at its length about the corner, whichever
/// line the angle names first (the first fix only turned a line it could keep the other
/// in place for: named upright first, the upright stretched from 63 to 200.8 mm).
#[test]
fn a_typed_angle_turns_the_free_side_whichever_is_named_first() {
    for swap in [false, true] {
        let mut t = triangle(swap);
        let fixes = [
            Constraint::Fix {
                point: t.corner,
                at: v(136.0, 77.0),
            },
            Constraint::Fix {
                point: t.free,
                at: v(188.0, 77.0),
            },
        ];
        t.ed.add_constraints("Fix", &fixes).unwrap();
        t.ed.set_dimension(t.angle, if swap { 215.0 } else { 145.0 })
            .unwrap();
        assert!(
            (length(&t.ed, t.corner, t.foot) - 63.0).abs() < 1e-6,
            "swap {swap}: upright {}",
            length(&t.ed, t.corner, t.foot)
        );
    }
}

/// An open or closed run of lines through `at`.
fn lines_through(ed: &mut Editor, at: &[DVec2], closed: bool) -> (Vec<EntityId>, Vec<EntityId>) {
    ed.doc.begin();
    let points: Vec<EntityId> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    let lines = (0..n)
        .map(|i| {
            ed.doc
                .add_line(points[i], points[(i + 1) % points.len()])
                .unwrap()
        })
        .collect();
    ed.commit("Lines");
    (points, lines)
}

/// An angle between `a` and `b` at the value it measures.
fn measured_angle(ed: &mut Editor, a: EntityId, b: EntityId) -> ConstraintId {
    let probe = Constraint::Angle { a, b, degrees: 0.0 };
    let degrees = drift_solver::measure(&ed.doc, &probe).unwrap();
    ed.add_constraints("Angle", &[Constraint::Angle { a, b, degrees }])
        .unwrap()[0]
}

/// Where a typed angle doesn't stretch the line it turns, the sketch stays square as before
/// (a second fix released the neighbours' directions on every angle: a rectangle's top
/// tilted 12.8° at 135°, a zigzag's third run 11.6°).
#[test]
fn a_typed_angle_that_stretches_nothing_keeps_the_rest_square() {
    let mut ed = Editor::default();
    let (p, l) = lines_through(
        &mut ed,
        &[v(0.0, 0.0), v(100.0, 0.0), v(100.0, 50.0), v(0.0, 50.0)],
        true,
    );
    let angle = measured_angle(&mut ed, l[0], l[1]);
    ed.set_dimension(angle, 135.0).unwrap();
    let (c, d) = (ed.doc.point(p[2]).unwrap(), ed.doc.point(p[3]).unwrap());
    assert!((c.y - d.y).abs() < 1e-6, "top tilted: {c:?} {d:?}");

    let mut ed = Editor::default();
    let (p, l) = lines_through(
        &mut ed,
        &[v(0.0, 0.0), v(50.0, 0.0), v(50.0, 40.0), v(100.0, 40.0)],
        false,
    );
    let angle = measured_angle(&mut ed, l[0], l[1]);
    ed.set_dimension(angle, 135.0).unwrap();
    let (c, d) = (ed.doc.point(p[2]).unwrap(), ed.doc.point(p[3]).unwrap());
    assert!((c.y - d.y).abs() < 1e-6, "third run tilted: {c:?} {d:?}");
}

/// An angle changed by more than 90° keeps the side it was on: 145° then 54° is a true
/// 54° (the turn the short way met it mirrored across the upright, its corner showing
/// 126°), and back to 90° the triangle is as it was.
#[test]
fn a_typed_angle_keeps_its_side_past_ninety_degrees() {
    let mut t = triangle(false);
    t.ed.set_dimension(t.angle, 145.0).unwrap();
    t.ed.set_dimension(t.angle, 54.0).unwrap();
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(turned_top(54.0)) < 1e-6, "{at:?}");
    t.ed.set_dimension(t.angle, 90.0).unwrap();
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(v(188.0, 77.0)) < 1e-6, "{at:?}");
    // Down to 30° and up to 119°: the closing side more than triples, and the turn stands.
    let mut t = triangle(false);
    t.ed.set_dimension(t.angle, 30.0).unwrap();
    t.ed.set_dimension(t.angle, 119.0).unwrap();
    let at = t.ed.doc.point(t.free).unwrap();
    assert!(at.distance(turned_top(119.0)) < 1e-6, "{at:?}");
}

/// A line hanging off the turned side's free end keeps its direction as well as its
/// length (a second fix swung it from 35.7° to -15.4°).
#[test]
fn a_typed_angle_carries_a_hanging_line_at_its_direction() {
    let mut t = triangle(false);
    t.ed.doc.begin();
    let end = t.ed.doc.add_point(v(220.0, 100.0));
    t.ed.doc.add_line(t.free, end).unwrap();
    t.ed.commit("Tail");
    let before = t.ed.doc.point(end).unwrap() - t.ed.doc.point(t.free).unwrap();
    t.ed.set_dimension(t.angle, 145.0).unwrap();
    let now = t.ed.doc.point(end).unwrap() - t.ed.doc.point(t.free).unwrap();
    assert!(now.distance(before) < 1e-6, "{before:?} -> {now:?}");
}

/// A triangle of three separate lines joined by Coincident relations turns like one that
/// shares its points (the third side wasn't seen as joined to the turned end: flung to
/// 459 mm, as before the fix).
#[test]
fn a_typed_angle_turns_a_side_joined_by_coincident_relations() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let line = |ed: &mut Editor, a: DVec2, b: DVec2| {
        let (pa, pb) = (ed.doc.add_point(a), ed.doc.add_point(b));
        (ed.doc.add_line(pa, pb).unwrap(), pa, pb)
    };
    let (upright, corner, foot) = line(&mut ed, v(136.0, 77.0), v(136.0, 14.0));
    let (top, corner2, free) = line(&mut ed, v(136.0, 77.0), v(188.0, 77.0));
    let (_, free2, foot2) = line(&mut ed, v(188.0, 77.0), v(136.0, 14.0));
    ed.commit("Lines");
    ed.add_constraints(
        "Coincident",
        &[
            Constraint::Coincident {
                a: corner,
                b: corner2,
            },
            Constraint::Coincident { a: free, b: free2 },
            Constraint::Coincident { a: foot, b: foot2 },
        ],
    )
    .unwrap();
    let angle = measured_angle(&mut ed, upright, top);
    ed.set_dimension(angle, 145.0).unwrap();
    let at = ed.doc.point(free).unwrap();
    assert!(at.distance(turned_top(145.0)) < 1e-6, "{at:?}");
}

/// Where the line that would turn can't, the other one does: the top held level, 145°
/// turns the upright (keeping the top turning shrank it from 52 to 7 mm, the upright met
/// mirrored); the top fixed in place, 145° then 35° turns the upright at its 63 mm.
#[test]
fn a_typed_angle_turns_the_other_line_where_one_is_held() {
    let mut t = triangle(false);
    let top =
        t.ed.doc
            .users_of(t.free)
            .find(|u| {
                matches!(t.ed.doc.get(*u).map(|e| e.kind),
                Some(EntityKind::Line { a, .. }) if a == t.corner)
            })
            .unwrap();
    t.ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: top }])
        .unwrap();
    t.ed.set_dimension(t.angle, 145.0).unwrap();
    assert!((length(&t.ed, t.corner, t.free) - 52.0).abs() < 1e-6);
    assert!((length(&t.ed, t.corner, t.foot) - 63.0).abs() < 1e-6);
    let m = drift_solver::measure(&t.ed.doc, t.ed.doc.constraint(t.angle).unwrap()).unwrap();
    assert!((m - 145.0).abs() < 1e-6, "reads {m}");

    let mut t = triangle(false);
    let fixes = [
        Constraint::Fix {
            point: t.corner,
            at: v(136.0, 77.0),
        },
        Constraint::Fix {
            point: t.free,
            at: v(188.0, 77.0),
        },
    ];
    t.ed.add_constraints("Fix", &fixes).unwrap();
    for degrees in [145.0, 35.0] {
        t.ed.set_dimension(t.angle, degrees).unwrap();
        assert!(
            (length(&t.ed, t.corner, t.foot) - 63.0).abs() < 1e-6,
            "{degrees}°: upright {}",
            length(&t.ed, t.corner, t.foot)
        );
        let foot = t.ed.doc.point(t.foot).unwrap();
        // The foot below the top: the angle not met mirrored above it.
        assert!(foot.y < 77.0, "{degrees}°: foot {foot:?}");
    }
}

/// Two lines sharing an end and nothing else: 145° then 30° is a true 30°, not met
/// mirrored (the visible corner 150°), though nothing stretched. (The lines' rays,
/// first to second, start at 270° for the 90° the dimension reads: they stay on that
/// half, at the value plus 180°.)
#[test]
fn a_typed_angle_on_an_open_corner_keeps_its_side() {
    let mut ed = Editor::default();
    let (p, l) = lines_through(&mut ed, &[v(0.0, -60.0), v(0.0, 0.0), v(50.0, 0.0)], false);
    let angle = measured_angle(&mut ed, l[0], l[1]);
    for degrees in [145.0, 30.0] {
        ed.set_dimension(angle, degrees).unwrap();
        let (c, e) = (ed.doc.point(p[1]).unwrap(), ed.doc.point(p[2]).unwrap());
        let d0 = c - ed.doc.point(p[0]).unwrap();
        let ray = d0
            .perp_dot(e - c)
            .atan2(d0.dot(e - c))
            .to_degrees()
            .rem_euclid(360.0);
        let off = (ray - degrees - 180.0).rem_euclid(360.0);
        assert!(off.min(360.0 - off) < 1e-6, "{degrees}: rays at {ray}");
    }
}

/// A fillet at the free end keeps its radius while the top turns: the round is carried
/// round with the top, and the third side beyond it turns to meet it (the turning solve
/// only released lines met at the top's own ends, so the third side kept its direction past
/// the round, the turn was refused, and the solve before it grew R8 to 12.88 at 120°, 17.00
/// at 145° and 21.91 at 160°).
#[test]
fn a_typed_angle_turning_a_filleted_side_grows_no_fillet() {
    for degrees in [120.0, 145.0, 160.0] {
        let mut t = triangle(false);
        let arc = t.ed.fillet(t.free, 8.0).unwrap();
        let Some(EntityKind::Arc {
            center, start, end, ..
        }) = t.ed.doc.get(arc).map(|e| e.kind)
        else {
            panic!("no round");
        };
        let top = length(&t.ed, t.corner, end);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() < 1e-6, "{degrees}°: R {r}");
        let now = length(&t.ed, t.corner, end);
        assert!((now - top).abs() < 1e-6, "{degrees}°: top {top} -> {now}");
        assert!(t.ed.doc.point(t.corner).unwrap().distance(v(136.0, 77.0)) < 1e-9);
        assert!(t.ed.doc.point(t.foot).unwrap().distance(v(136.0, 14.0)) < 1e-9);
        // (Still tangent to the top where they meet.)
        let (c, e, k) = (
            t.ed.doc.point(center).unwrap(),
            t.ed.doc.point(end).unwrap(),
            t.ed.doc.point(t.corner).unwrap(),
        );
        let off = (e - c).normalize().dot((e - k).normalize()).abs();
        assert!(off < 1e-6, "{degrees}°: off tangent {off}");
        // (And to the third side where that meets it: still a fillet, not a corner. The
        // first fix left it 20°-46° off: Fable review of #520, finding 2.)
        let (s, f) = (
            t.ed.doc.point(start).unwrap(),
            t.ed.doc.point(t.foot).unwrap(),
        );
        let off = (s - c).normalize().dot((s - f).normalize()).abs();
        assert!(
            off < 1e-6,
            "{degrees}°: off tangent to the third side {off}"
        );
    }
}

/// A line hanging off the far end of the round is carried round with it, as it is (the
/// first fix stretched a 29 mm tail to 56 / 77 mm at 120 / 145°, turned about its free end:
/// Fable review of #520, finding 1).
#[test]
fn a_typed_angle_carries_a_line_hanging_off_the_round() {
    for degrees in [120.0, 145.0] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let corner = ed.doc.add_point(v(136.0, 77.0));
        let foot = ed.doc.add_point(v(136.0, 14.0));
        let free = ed.doc.add_point(v(188.0, 77.0));
        let tail = ed.doc.add_point(v(188.0, 40.0));
        let upright = ed.doc.add_line(corner, foot).unwrap();
        let top = ed.doc.add_line(corner, free).unwrap();
        ed.doc.add_line(free, tail).unwrap();
        ed.commit("Chain");
        let angle = measured_angle(&mut ed, upright, top);
        let arc = ed.fillet(free, 8.0).unwrap();
        let Some(EntityKind::Arc { start, .. }) = ed.doc.get(arc).map(|e| e.kind) else {
            panic!("no round");
        };
        let was = length(&ed, start, tail);
        ed.set_dimension(angle, degrees).unwrap();
        let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() < 1e-6, "{degrees}°: R {r}");
        let now = length(&ed, start, tail);
        assert!((now - was).abs() < 1e-6, "{degrees}°: tail {was} -> {now}");
    }
}

/// A fillet at the angle's own corner stays as it is, and the top keeps its length: the
/// two lines share no point then, the top turns about its end where the round meets it,
/// and the round, tangent to the top, ends on the upright. Carrying it round tilted the
/// upright and the turn was refused: with auto-relations the top flung from 46 to 106 / 634
/// / 401 mm at 120 / 145 / 160° (Opus review of #520, finding 1). (Without them, 60–145°:
/// `a_typed_angle_reshapes_no_corner_fillet_without_relations`.)
#[test]
fn a_typed_angle_carries_no_fillet_at_its_own_corner() {
    for (auto, degrees) in [
        (true, 60.0),
        (true, 120.0),
        (true, 145.0),
        (true, 160.0),
        (false, 160.0),
    ] {
        let mut t = triangle(false);
        t.ed.prefs.auto_relations = auto;
        let arc = t.ed.fillet(t.corner, 6.0).unwrap();
        let top =
            t.ed.doc
                .users_of(t.free)
                .find(|l| {
                    matches!(t.ed.doc.get(*l).map(|e| e.kind),
                    Some(EntityKind::Line { b, .. }) if b == t.free)
                })
                .unwrap();
        let Some(EntityKind::Line { a: near, .. }) = t.ed.doc.get(top).map(|e| e.kind) else {
            panic!("no top");
        };
        let was = length(&t.ed, near, t.free);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 6.0).abs() < 1e-6, "auto {auto}, {degrees}°: R {r}");
        let c = *t.ed.doc.constraint(t.angle).unwrap();
        let read = drift_solver::measure(&t.ed.doc, &c).unwrap();
        assert!(
            (read - degrees).abs() < 1e-6,
            "auto {auto}, {degrees}°: reads {read}"
        );
        let now = length(&t.ed, near, t.free);
        assert!(
            (now - was).abs() < 1e-6,
            "auto {auto}, {degrees}°: top {was} -> {now}"
        );
    }
}

/// A fillet at the angle's own corner, auto-relations off: no fling and the round's radius
/// unchanged (the top, 46 mm from the round to the free end, keeps its length), the angle
/// reading its value. The turn pivoted about the top's middle (the two lines share no
/// point), which moved the top's end where the round meets it; the turned solve grew R6 to
/// meet it and was refused, and the first solve stood: R6 grew to 10.32 and the top and
/// third side flung to 614 / 663 mm at 145°, and at 60° / 120° the top went 46 to 42.98 /
/// 70.14 with R6 0.0004 bigger (#522). Now the top turns about the end the round meets.
#[test]
fn a_typed_angle_reshapes_no_corner_fillet_without_relations() {
    for degrees in [60.0, 120.0, 145.0] {
        let mut t = triangle(false);
        t.ed.prefs.auto_relations = false;
        let arc = t.ed.fillet(t.corner, 6.0).unwrap();
        let near =
            t.ed.doc
                .users_of(t.free)
                .find_map(|l| match t.ed.doc.get(l).map(|e| e.kind) {
                    Some(EntityKind::Line { a, b }) if b == t.free => Some(a),
                    _ => None,
                })
                .unwrap();
        let was = length(&t.ed, near, t.free);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 6.0).abs() < 1e-6, "{degrees}°: R {r}");
        let now = length(&t.ed, near, t.free);
        assert!((now - was).abs() < 1e-6, "{degrees}°: top {was} -> {now}");
        let c = *t.ed.doc.constraint(t.angle).unwrap();
        let read = drift_solver::measure(&t.ed.doc, &c).unwrap();
        assert!((read - degrees).abs() < 1e-6, "{degrees}°: reads {read}");
    }
}

/// A slot (two 50 mm sides, two R10 half rounds, no relations) turned by an angle on its
/// lower side turns whole: each round's far end is the other side's end, which the turn
/// moves too, so nothing slides (sliding toward where that end was bent the upper side to
/// 45.76 mm at 100° and left near square corners at 150°: Fable re-review of #520).
#[test]
fn a_typed_angle_turns_a_slot_whole() {
    for degrees in [100.0, 150.0] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let p = |ed: &mut Editor, x, y| ed.doc.add_point(v(x, y));
        let (a, b, c, d) = (
            p(&mut ed, 0.0, 0.0),
            p(&mut ed, 50.0, 0.0),
            p(&mut ed, 50.0, 20.0),
            p(&mut ed, 0.0, 20.0),
        );
        let lower = ed.doc.add_line(a, b).unwrap();
        ed.doc.add_line(c, d).unwrap();
        let (cr, cl) = (p(&mut ed, 50.0, 10.0), p(&mut ed, 0.0, 10.0));
        let right = ed.doc.add_arc(cr, b, c).unwrap();
        let left = ed.doc.add_arc(cl, d, a).unwrap();
        let (r0, r1) = (p(&mut ed, -20.0, -30.0), p(&mut ed, 80.0, -30.0));
        let reference = ed.doc.add_line(r0, r1).unwrap();
        ed.commit("Slot");
        let angle = measured_angle(&mut ed, reference, lower);
        ed.set_dimension(angle, degrees).unwrap();
        for (x, y) in [(a, b), (c, d)] {
            let l = length(&ed, x, y);
            assert!((l - 50.0).abs() < 1e-6, "{degrees}°: side {l}");
        }
        for (round, centre, ends) in [(right, cr, [b, c]), (left, cl, [d, a])] {
            let r = drift_solver::radius_of(&ed.doc, round).unwrap();
            assert!((r - 10.0).abs() < 1e-6, "{degrees}°: R {r}");
            // (Tangent to both sides where it meets them.)
            let o = ed.doc.point(centre).unwrap();
            for e in ends {
                let q = ed.doc.point(e).unwrap();
                let along = ed.doc.point(if e == b || e == a { a } else { c }).unwrap()
                    - ed.doc.point(if e == b || e == a { b } else { d }).unwrap();
                let off = (q - o).normalize().dot(along.normalize()).abs();
                assert!(off < 1e-6, "{degrees}°: off tangent {off}");
            }
        }
    }
}

/// A line hanging from the round's far end, where the third side also meets the round,
/// goes with the far end as it is (it was turned rigidly while the far end slid to the
/// third side's tangent point: 15.81 mm grew to 23 mm at 170°, Opus re-review of #520).
#[test]
fn a_typed_angle_carries_a_line_hanging_where_a_side_meets_the_round() {
    for degrees in [30.0, 60.0, 100.0, 120.0, 145.0, 160.0, 170.0] {
        let mut t = triangle(false);
        let arc = t.ed.fillet(t.free, 8.0).unwrap();
        let Some(EntityKind::Arc { start, .. }) = t.ed.doc.get(arc).map(|e| e.kind) else {
            panic!("no round");
        };
        let at = t.ed.doc.point(start).unwrap();
        t.ed.doc.begin();
        let tip = t.ed.doc.add_point(at + v(5.0, 15.0));
        t.ed.doc.add_line(start, tip).unwrap();
        t.ed.commit("Hang");
        let was = length(&t.ed, start, tip);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let now = length(&t.ed, start, tip);
        assert!(
            (now - was).abs() < 1e-6,
            "{degrees}°: hanging {was} -> {now}"
        );
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() < 1e-6, "{degrees}°: R {r}");
    }
}

/// The triangle with an R8 fillet at the free end whose far end, on the third side, is held
/// by a Fix: the round, its near end (on the top) and its far end.
fn fixed_far_round() -> (Triangle, EntityId, EntityId, EntityId) {
    let mut t = triangle(false);
    let arc = t.ed.fillet(t.free, 8.0).unwrap();
    let Some(EntityKind::Arc { start, end, .. }) = t.ed.doc.get(arc).map(|e| e.kind) else {
        panic!("no round");
    };
    let at = t.ed.doc.point(start).unwrap();
    t.ed.add_constraints("Fix", &[Constraint::Fix { point: start, at }])
        .unwrap();
    (t, arc, end, start)
}

/// The lines of `ed` and their lengths.
fn line_lengths(ed: &Editor) -> Vec<(EntityId, f64)> {
    ed.doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { a, b } => Some((id, length(ed, a, b))),
            _ => None,
        })
        .collect()
}

/// No line of `ed` grew or shrank past three times its length in `before` (what the
/// turning solve counts as flung, or collapsed).
fn assert_nothing_flung(ed: &Editor, before: &[(EntityId, f64)], what: &str) {
    for (id, now) in line_lengths(ed) {
        let was = before.iter().find(|(l, _)| *l == id).unwrap().1;
        assert!(
            now < 3.0 * was && now > was / 3.0,
            "{what}: {id} flung from {was} to {now}"
        );
    }
}

/// The angle between lines `a` and `b` as the geometry reads it, modulo 180°.
fn reads(ed: &Editor, a: EntityId, b: EntityId) -> f64 {
    let probe = Constraint::Angle { a, b, degrees: 0.0 };
    drift_solver::measure(&ed.doc, &probe)
        .unwrap()
        .rem_euclid(180.0)
}

/// The two lines an angle dimension names.
fn angle_lines(ed: &Editor, angle: ConstraintId) -> (EntityId, EntityId) {
    let Some(Constraint::Angle { a, b, .. }) = ed.doc.constraint(angle).copied() else {
        panic!("no angle");
    };
    (a, b)
}

/// The round's far end held by a Fix, the angle typed: the top can't turn with the round
/// carried (its far end can't move), and the first solve, keeping the round's radius only
/// as a preference, grew it (R8 became 16.07 / 20.89 / 22.31 at 120 / 145 / 160°, the top
/// shrinking from 35 to 9.6 mm: #522). The sketch can follow with the round held: solved
/// again with its radius pinned, the upright and the top keep their lengths and only the
/// third side stretches (64.7 to 73.8 / 82.3 / 85.8 mm). That stands, R8 exactly.
#[test]
fn a_typed_angle_beside_a_held_round_keeps_its_radius() {
    for degrees in [120.0, 145.0, 160.0] {
        let (mut t, arc, near, _) = fixed_far_round();
        let (upright, top) = angle_lines(&t.ed, t.angle);
        let lines = line_lengths(&t.ed);
        let top_was = length(&t.ed, t.corner, near);
        t.ed.set_dimension(t.angle, degrees).unwrap();
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() <= 1e-9 * 8.0, "{degrees}°: R {r}");
        assert!((length(&t.ed, t.corner, t.foot) - 63.0).abs() < 1e-6);
        assert!((length(&t.ed, t.corner, near) - top_was).abs() < 1e-6);
        assert!((reads(&t.ed, upright, top) - degrees).abs() < 1e-6);
        assert_nothing_flung(&t.ed, &lines, &format!("{degrees}°"));
    }
}

/// The same angle typed first, in the inspector, where no angle dimension is yet (which
/// adds one), or with auto-relations off (which sizes once and keeps none): the same
/// rule, R8 exactly (the first went the relation-adding way and grew it to the issue's
/// 16.07 / 20.89 / 22.31).
#[test]
fn a_first_typed_angle_beside_a_held_round_keeps_its_radius() {
    for auto in [true, false] {
        for degrees in [120.0, 145.0, 160.0] {
            let (mut t, arc, _, _) = fixed_far_round();
            let (upright, top) = angle_lines(&t.ed, t.angle);
            t.ed.remove_constraint(t.angle);
            t.ed.prefs.auto_relations = auto;
            let wanted = Constraint::Angle {
                a: upright,
                b: top,
                degrees: 90.0,
            };
            let text = format!("{degrees}");
            if auto {
                t.ed.set_size(wanted, &text).unwrap();
            } else {
                t.ed.resize_once(wanted, &text).unwrap();
            }
            let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
            assert!((r - 8.0).abs() <= 1e-9 * 8.0, "{auto} {degrees}°: R {r}");
            assert!((reads(&t.ed, upright, top) - degrees).abs() < 1e-6);
            assert!((length(&t.ed, t.corner, t.foot) - 63.0).abs() < 1e-6);
        }
    }
}

/// The triangle with its free end cut by an arc of `radius` that meets neither side
/// tangentially (drawn, no relations): its near end on the top 44 mm from the corner, its
/// far end on the third side. The editor, the arc and the angle.
fn nontangent_round(radius: f64) -> (Editor, EntityId, ConstraintId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let corner = ed.doc.add_point(v(136.0, 77.0));
    let foot = ed.doc.add_point(v(136.0, 14.0));
    let centre = v(176.0, 77.0 - (radius * radius - 16.0).sqrt());
    let near = ed.doc.add_point(v(180.0, 77.0));
    let t = (-30.0_f64).to_radians();
    let far = ed.doc.add_point(centre + radius * v(t.cos(), t.sin()));
    let c = ed.doc.add_point(centre);
    let upright = ed.doc.add_line(corner, foot).unwrap();
    let top = ed.doc.add_line(corner, near).unwrap();
    ed.doc.add_line(far, foot).unwrap();
    let arc = ed.doc.add_arc(c, far, near).unwrap();
    ed.commit("Triangle");
    let angle = ed
        .add_constraints(
            "Angle",
            &[Constraint::Angle {
                a: upright,
                b: top,
                degrees: 90.0,
            }],
        )
        .unwrap()[0];
    (ed, arc, angle)
}

/// A drawn arc at the free end, tangent to neither side, isn't carried round with the top
/// (only a fillet is): the turn moves the top's end the arc meets, the turned solve grows
/// the arc to follow and is refused, and the first solve grew it too (#522's arc, R14.77,
/// became 17.99 / 22.34 / 22.79 at 120 / 145 / 160°; these, R11.70 and R14.77, became
/// 17.31 / 22.90 / 23.34 and 20.86 / 25.76 / 25.72, the top shrinking to 3 mm). With the arc
/// pinned, the sketch follows: the arc keeps its radius exactly, the upright its length,
/// and no side flings (the top, which meets the arc, gives: 44 to 18–68 mm).
#[test]
fn a_typed_angle_beside_a_drawn_arc_keeps_its_radius() {
    for radius in [137.0_f64.sqrt(), 14.77] {
        for degrees in [120.0, 145.0, 160.0] {
            let (mut ed, arc, angle) = nontangent_round(radius);
            let (upright, top) = angle_lines(&ed, angle);
            let lines = line_lengths(&ed);
            let r0 = drift_solver::radius_of(&ed.doc, arc).unwrap();
            ed.set_dimension(angle, degrees).unwrap();
            let what = format!("R{radius} {degrees}°");
            let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
            assert!((r - r0).abs() <= 1e-9 * r0, "{what}: R {r0} -> {r}");
            assert!((reads(&ed, upright, top) - degrees).abs() < 1e-6, "{what}");
            let upright_now = line_lengths(&ed).into_iter().find(|(l, _)| *l == upright);
            assert!((upright_now.unwrap().1 - 63.0).abs() < 1e-6, "{what}");
            assert_nothing_flung(&ed, &lines, &what);
        }
    }
}

/// Every point, every circle's radius, and the last undo step.
type Held = (Vec<(EntityId, DVec2)>, Vec<(EntityId, f64)>, Option<String>);

/// Where every point is and every circle's radius, to the bit: a refused edit leaves the
/// sketch exactly as it was.
fn held_state(ed: &Editor) -> Held {
    let g = ed.points_and_circles();
    (
        g.points,
        g.circles,
        ed.history.undo_label().map(str::to_owned),
    )
}

/// A typed size `id` set to `value` that the sketch can follow only by growing a round, or
/// with the round held only by flinging or collapsing a side, is refused, and the sketch
/// stays exactly as it was, nothing added to undo: as a drag stops at the last valid shape.
fn assert_refused_and_held(ed: &mut Editor, id: ConstraintId, value: f64, what: &str) {
    let before = held_state(ed);
    let dim = *ed.doc.constraint(id).unwrap();
    let result = ed.set_dimension(id, value);
    assert!(result.is_err(), "{what}: went ({result:?})");
    assert!(held_state(ed) == before, "{what}: the sketch moved");
    assert_eq!(
        *ed.doc.constraint(id).unwrap(),
        dim,
        "{what}: value changed"
    );
}

/// The drawn arc's angle typed nearly flat, past where the sketch can follow with the arc
/// held: the solve with it pinned flings a side, and the solve without grows
/// it (R14.77 to 17.15 / 22.42 at 170 / 179°, R11.70 to 21.95 at 179°). Refused, the sketch
/// held.
#[test]
fn a_typed_angle_a_drawn_arc_can_follow_only_by_growing_is_refused() {
    for (radius, degrees) in [(14.77, 170.0), (14.77, 179.0), (137.0_f64.sqrt(), 179.0)] {
        let (mut ed, arc, angle) = nontangent_round(radius);
        let r0 = drift_solver::radius_of(&ed.doc, arc).unwrap();
        assert_refused_and_held(&mut ed, angle, degrees, &format!("R{radius} {degrees}°"));
        let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
        assert!(r == r0, "{degrees}°: R {r0} -> {r}");
    }
}

/// Typed lengths share the first solve, and its hole: with the round's far end held by a
/// Fix, the top typed 35 to 70 or 30 grew R8 to 15.54 / 8.60, the upright typed 63 to 40
/// grew it to 8.33, and to 80 / 90 by 3.1e-4 / 2.0e-4 (the solve's weights, where pinned it
/// lands with the top moved 0.03 / 0.17 mm). All go with R8 held.
#[test]
fn a_typed_length_beside_a_held_round_keeps_its_radius() {
    for (side, value) in [
        ("top", 70.0),
        ("top", 30.0),
        ("upright", 40.0),
        ("upright", 80.0),
        ("upright", 90.0),
    ] {
        let (mut t, arc, near, _) = fixed_far_round();
        let (a, b) = if side == "top" {
            (t.corner, near)
        } else {
            (t.corner, t.foot)
        };
        let was = length(&t.ed, a, b);
        let dim =
            t.ed.add_constraints("Distance", &[Constraint::Distance { a, b, value: was }])
                .unwrap()[0];
        t.ed.set_dimension(dim, value).unwrap();
        assert!(
            (length(&t.ed, a, b) - value).abs() < 1e-6,
            "{side} -> {value}"
        );
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() < 1e-7, "{side} -> {value}: R {r}");
    }
}

/// Without the Fix, the same typed lengths go, and the round keeps its radius.
#[test]
fn a_typed_length_beside_a_free_round_still_goes() {
    for (side, value) in [
        ("top", 70.0),
        ("top", 30.0),
        ("upright", 40.0),
        ("upright", 80.0),
    ] {
        let mut t = triangle(false);
        let arc = t.ed.fillet(t.free, 8.0).unwrap();
        let Some(EntityKind::Arc { end: near, .. }) = t.ed.doc.get(arc).map(|e| e.kind) else {
            panic!("no round");
        };
        let (a, b) = if side == "top" {
            (t.corner, near)
        } else {
            (t.corner, t.foot)
        };
        let was = length(&t.ed, a, b);
        let dim =
            t.ed.add_constraints("Distance", &[Constraint::Distance { a, b, value: was }])
                .unwrap()[0];
        t.ed.set_dimension(dim, value).unwrap();
        assert!(
            (length(&t.ed, a, b) - value).abs() < 1e-6,
            "{side} -> {value}"
        );
        let r = drift_solver::radius_of(&t.ed.doc, arc).unwrap();
        assert!((r - 8.0).abs() < 1e-6, "{side} -> {value}: R {r}");
    }
}

/// A round the relations drive still follows a typed size: a circle made Equal to one whose
/// radius is typed grows with it (no dimension of its own; a pin of its radius would add
/// nothing). (Fillets a typed width drives: `modify::tests`, the plates.)
#[test]
fn a_round_the_relations_drive_still_follows_a_typed_size() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (c1, c2) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(40.0, 0.0)),
    );
    let (a, b) = (
        ed.doc.add_circle(c1, 10.0).unwrap(),
        ed.doc.add_circle(c2, 10.0).unwrap(),
    );
    ed.commit("Circles");
    ed.add_constraints("Equal", &[Constraint::Equal { a, b }])
        .unwrap();
    let r = ed
        .add_constraints(
            "Radius",
            &[Constraint::Radius {
                curve: a,
                value: 10.0,
            }],
        )
        .unwrap()[0];
    ed.set_dimension(r, 15.0).unwrap();
    assert!((circle_radius(&ed, b) - 15.0).abs() < 1e-6);
}

/// An arc's chord typed past its diameter can only be met by the arc growing, and the
/// chord names the arc's own ends: the radius the size sets goes with it (a pin on it can't
/// hold). Typed within the diameter, the arc keeps its radius exactly.
#[test]
fn a_typed_chord_grows_its_arc_only_past_the_diameter() {
    for (chord, radius) in [(25.0, 12.5), (16.0, 10.0)] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let c = ed.doc.add_point(v(0.0, 0.0));
        let s = ed.doc.add_point(v(10.0, 0.0));
        let e = ed.doc.add_point(v(0.0, 10.0));
        let arc = ed.doc.add_arc(c, s, e).unwrap();
        ed.commit("Arc");
        let was = length(&ed, s, e);
        let dim = ed
            .add_constraints(
                "Distance",
                &[Constraint::Distance {
                    a: s,
                    b: e,
                    value: was,
                }],
            )
            .unwrap()[0];
        ed.set_dimension(dim, chord).unwrap();
        assert!((length(&ed, s, e) - chord).abs() < 1e-6, "chord {chord}");
        let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
        assert!((r - radius).abs() < 1e-7, "chord {chord}: R {r}");
    }
}

/// A 40 × 30 rectangle with a corner rounded R5, offset outward 2 mm (`record`: as an
/// offset record, else as plain curves), and a radius dimension on the round: the editor,
/// the round, the offset's round and the dimension.
fn offset_fillet(auto: bool, record: bool) -> (Editor, EntityId, EntityId, ConstraintId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = auto;
    let (points, lines) = lines_through(
        &mut ed,
        &[v(0.0, 0.0), v(40.0, 0.0), v(40.0, 30.0), v(0.0, 30.0)],
        true,
    );
    let round = ed.fillet(points[2], 5.0).unwrap();
    if record {
        ed.offset(lines[0], 2.0, v(20.0, -10.0)).unwrap();
    } else {
        ed.offset_plain(lines[0], 2.0, v(20.0, -10.0)).unwrap();
    }
    let other = ed
        .doc
        .iter()
        .find(|(id, e)| *id != round && matches!(e.kind, EntityKind::Arc { .. }))
        .unwrap()
        .0;
    // (Auto-relations size the round as it is made.)
    let sized = ed.doc.constraints().find_map(|(id, c)| {
        matches!(*c, Constraint::Radius { curve, .. } if curve == round).then_some(id)
    });
    let dim = sized.unwrap_or_else(|| {
        ed.add_constraints(
            "Radius",
            &[Constraint::Radius {
                curve: round,
                value: 5.0,
            }],
        )
        .unwrap()[0]
    });
    (ed, round, other, dim)
}

/// A round's radius typed bigger where the outline has an offset: the offset's round grows
/// with it (made again from its source, it follows, and isn't held), and so does the plain
/// offset's where relations tie it to the round. (The never-grow rule first refused all of
/// these: review of #522's first build.)
#[test]
fn a_typed_radius_grows_the_offset_round_beside_it() {
    for (auto, record) in [(true, true), (false, true), (true, false), (false, false)] {
        let (mut ed, round, other, dim) = offset_fillet(auto, record);
        let other_was = drift_solver::radius_of(&ed.doc, other).unwrap();
        ed.set_dimension(dim, 8.0).unwrap();
        let what = format!("auto {auto}, record {record}");
        let r = drift_solver::radius_of(&ed.doc, round).unwrap();
        assert!((r - 8.0).abs() < 1e-7, "{what}: R {r}");
        let r = drift_solver::radius_of(&ed.doc, other).unwrap();
        if auto || record {
            assert!(
                (r - 10.0).abs() < 1e-6,
                "{what}: offset R {other_was} -> {r}"
            );
        } else {
            assert!(
                r <= other_was * (1.0 + 1e-6),
                "{what}: offset R {other_was} -> {r}"
            );
        }
    }
}

/// A commit solves a part to the bar an analysis judges it by, whatever hangs from it (#672).
/// A 28 981 mm level line and a 7 264 mm one held parallel to it, 40 m out, the short line's
/// far end 1.5e-5 mm off level: twice the Parallel's bar, and a 100 m line hanging from that
/// end, in no relation. Its length and direction are kept in the commit's solve; counted
/// towards the part's size, they made its bar some four times coarser, the commit took no
/// step, and the Parallel stayed over the bar of the part an analysis sees. Without the
/// hanging line, the commit always met it.
#[test]
fn a_commit_meets_a_part_to_its_own_bar_with_a_line_hanging_from_it() {
    for hang in [false, true] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let o = v(-30000.0, 37000.0);
        let (a, ..) = line(&mut ed, o, o + v(28981.0, 0.0));
        let (b, _, b1) = line(
            &mut ed,
            o + v(-90.0, 1315.0),
            o + v(7174.0, 1315.0 + 1.5e-5),
        );
        ed.doc
            .add_constraint(Constraint::Horizontal { line: a })
            .unwrap();
        ed.doc
            .add_constraint(Constraint::Parallel { a, b })
            .unwrap();
        let mut part: HashSet<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
        if hang {
            let far = ed.doc.add_point(o + v(107_174.0, 1315.0));
            ed.doc.add_line(b1, far).unwrap();
        }
        part.retain(|id| ed.doc.contains(*id));
        let holds = |ed: &Editor| {
            drift_solver::meets_within(
                &ed.doc,
                &part,
                &drift_solver::relations(&ed.doc, None),
                None,
                None,
            )
        };
        assert!(!holds(&ed), "hang {hang}: over the bar as drawn");
        ed.commit("Lines");
        assert!(
            holds(&ed),
            "hang {hang}: the commit left the Parallel over its bar"
        );
    }
}

/// A relation over pinned geometry a hair over its bar is met for an edit as for an analysis
/// (#672's review): the pair above with all four ends fixed, its Parallel 2.1e-5 mm off, just
/// over its bar, which no solve can move. It shows no conflict, and an unrelated line and a
/// relation on another line both commit. Held to the bar itself in the solve, while the
/// analysis left it room, every commit was undone as a new conflict.
#[test]
fn a_pinned_relation_a_hair_over_its_bar_leaves_the_drawing_editable() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let o = v(-30000.0, 37000.0);
    let ends = [
        o,
        o + v(28981.0, 0.0),
        o + v(-90.0, 1315.0),
        o + v(7174.0, 1315.0 + 2.1e-5),
    ];
    let p = ends.map(|at| ed.doc.add_point(at));
    let a = ed.doc.add_line(p[0], p[1]).unwrap();
    let b = ed.doc.add_line(p[2], p[3]).unwrap();
    ed.doc
        .add_constraint(Constraint::Parallel { a, b })
        .unwrap();
    for (point, at) in p.into_iter().zip(ends) {
        ed.doc
            .add_constraint(Constraint::Fix { point, at })
            .unwrap();
    }
    assert!(ed.commit("Pair"));
    assert!(
        ed.analysis().conflicts.is_empty(),
        "{:?}",
        ed.analysis().conflicts
    );
    ed.doc.begin();
    let (c, ..) = line(&mut ed, v(0.0, 0.0), v(100.0, 3.0));
    assert!(ed.commit("Line"), "{:?}", ed.out.notice);
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: c }])
        .unwrap();
    assert!(
        ed.analysis().conflicts.is_empty(),
        "{:?}",
        ed.analysis().conflicts
    );
}

/// The floor of a part's bar is its relations' too (#672's review): a 1 mm level line and a
/// 0.8 mm one held parallel to it near the origin, the short one's end about six bars off level,
/// and a line hanging from that end out to 10 km. Counted, the hanging line's far end raised
/// the floor of ulps of the commit's bar far above the part's own, and the commit left the
/// Parallel over the bar an analysis judges it by.
#[test]
fn a_commit_meets_a_small_part_to_its_own_floor_with_a_far_line_hanging_from_it() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (a, ..) = line(&mut ed, v(0.0, 0.0), v(1.0, 0.0));
    let (b, _, b1) = line(&mut ed, v(0.1, 0.5), v(0.9, 0.5 + 1.5e-9));
    ed.doc
        .add_constraint(Constraint::Horizontal { line: a })
        .unwrap();
    ed.doc
        .add_constraint(Constraint::Parallel { a, b })
        .unwrap();
    let part: HashSet<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    let far = ed.doc.add_point(v(10_000_000.0, 0.5));
    ed.doc.add_line(b1, far).unwrap();
    let holds = |ed: &Editor| {
        drift_solver::meets_within(
            &ed.doc,
            &part,
            &drift_solver::relations(&ed.doc, None),
            None,
            None,
        )
    };
    assert!(!holds(&ed), "over the bar as drawn");
    ed.commit("Lines");
    assert!(holds(&ed), "the commit left the Parallel over its bar");
    assert!(
        ed.analysis().conflicts.is_empty(),
        "{:?}",
        ed.analysis().conflicts
    );
}
