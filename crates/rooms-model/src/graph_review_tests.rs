//! The reviewer's tests of the wall edits and of what is derived from them, and pictures of
//! plans to look at (`ROOMS_REVIEW_OUT=<dir> cargo test -p rooms-model review_pictures -- --ignored`).

use std::fmt::Write as _;

use glam::DVec2;

use super::tests::{H, T, check, door, near, thing, v, wall_where};
use super::*;
use crate::derive::{Derived, derive, elevations, item_frame, opening_span, signed_area};

/// A plan as an SVG: poché grey, rooms tinted, footprints outlined, openings, item frames.
pub(super) fn svg(p: &Project, d: &Derived) -> String {
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for n in p.nodes.values() {
        lo = lo.min(n.at);
        hi = hi.max(n.at);
    }
    let pad = 20.0;
    let (lo, hi) = (lo - pad, hi + pad);
    let s = 4.0;
    let pt = |q: DVec2| format!("{:.2},{:.2}", (q.x - lo.x) * s, (hi.y - q.y) * s);
    let path = |ring: &[DVec2]| {
        let mut t = String::new();
        for (i, q) in ring.iter().enumerate() {
            let _ = write!(t, "{}{} ", if i == 0 { "M" } else { "L" }, pt(*q));
        }
        t.push('Z');
        t
    };
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{:.0}' height='{:.0}'><rect width='100%' height='100%' fill='white'/>",
        (hi.x - lo.x) * s,
        (hi.y - lo.y) * s
    );
    let tints = ["#fde", "#def", "#dfd", "#ffd", "#edf", "#dff", "#fed"];
    for (k, (id, g)) in d.rooms.iter().enumerate() {
        let mut t = path(&g.polygon);
        for h in &g.holes {
            t.push_str(&path(h));
        }
        let _ = write!(
            out,
            "<path d='{t}' fill='{}' fill-rule='evenodd'/>",
            tints[k % tints.len()]
        );
        let c = derive::interior_point(g);
        let (x, y) = ((c.x - lo.x) * s, (hi.y - c.y) * s);
        let _ = write!(
            out,
            "<text x='{x:.1}' y='{y:.1}' font-size='14' text-anchor='middle'>{} {id}</text>",
            p.rooms[id].name
        );
    }
    for group in &d.poche {
        let mut t = String::new();
        for ring in group {
            t.push_str(&path(ring));
        }
        let _ = write!(
            out,
            "<path d='{t}' fill='#999' fill-rule='evenodd' stroke='black' stroke-width='1.5'/>"
        );
    }
    for g in d.walls.values() {
        let _ = write!(
            out,
            "<path d='{}' fill='none' stroke='red' stroke-width='0.6'/>",
            path(&g.outline)
        );
        for face in [g.left, g.right] {
            let _ = write!(
                out,
                "<path d='M{} L{}' stroke='#0a0' stroke-width='1' stroke-dasharray='3 3'/>",
                pt(face[0]),
                pt(face[1])
            );
        }
    }
    for o in p.openings.values() {
        for side in [Side::Left, Side::Right] {
            if let Some([a, b]) = opening_span(p, d, o, side) {
                let _ = write!(
                    out,
                    "<path d='M{} L{}' stroke='blue' stroke-width='3'/>",
                    pt(a),
                    pt(b)
                );
                let (x, y) = ((a.x - lo.x) * s, (hi.y - a.y) * s);
                let _ = write!(out, "<circle cx='{x:.1}' cy='{y:.1}' r='4' fill='blue'/>");
            }
        }
    }
    for i in p.items.values() {
        if let Some(f) = item_frame(p, d, i) {
            let _ = write!(
                out,
                "<path d='M{} L{}' stroke='#c0c' stroke-width='2'/>",
                pt(f.origin),
                pt(f.origin + f.x * 8.0)
            );
            let _ = write!(
                out,
                "<path d='M{} L{}' stroke='#f80' stroke-width='2'/>",
                pt(f.origin),
                pt(f.origin + f.y * 8.0)
            );
        }
    }
    for (id, n) in &p.nodes {
        let (x, y) = ((n.at.x - lo.x) * s, (hi.y - n.at.y) * s);
        let _ = write!(
            out,
            "<circle cx='{x:.1}' cy='{y:.1}' r='2.5' fill='black'/><text x='{:.1}' y='{:.1}' font-size='10'>{id}</text>",
            x + 4.0,
            y - 4.0
        );
    }
    for (id, w) in &d.walls {
        let m = (w.a + w.b) / 2.0;
        let (x, y) = ((m.x - lo.x) * s, (hi.y - m.y) * s);
        let _ = write!(
            out,
            "<text x='{x:.1}' y='{y:.1}' font-size='10' fill='#060'>{id}</text>"
        );
    }
    out.push_str("</svg>");
    out
}

fn dump(name: &str, p: &Project) {
    if let Ok(dir) = std::env::var("ROOMS_REVIEW_OUT") {
        let d = derive(p);
        let _ = std::fs::write(format!("{dir}/{name}.svg"), svg(p, &d));
    }
}

fn ring_area(group: &[Vec<DVec2>]) -> f64 {
    group.iter().map(|r| signed_area(r)).sum()
}

/// Footprints cover the poché exactly, with nothing counted twice.
fn footprints_tile(p: &Project) -> Result<(), String> {
    let d = derive(p);
    let poche: f64 = d.poche.iter().map(|g| ring_area(g)).sum();
    let mut sum = 0.0;
    for (id, g) in &d.walls {
        let a = signed_area(&g.outline);
        if a <= 0.0 {
            return Err(format!("{id}'s footprint has area {a}"));
        }
        if !derive::is_simple(&g.outline) {
            return Err(format!("{id}'s footprint crosses itself: {:?}", g.outline));
        }
        sum += a;
    }
    if (sum - poche).abs() > 1e-6 {
        return Err(format!("footprints {sum} but poché {poche}"));
    }
    Ok(())
}

/// A small office: rooms in a row, a corridor, a room at an angle, a peninsula, an island.
fn office() -> Project {
    let mut p = Project::default();
    let a = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    let _b = add_room_rect(&mut p, v(96.0 + T, 0.0), v(240.0, 120.0)).unwrap();
    let _c = add_room_rect(&mut p, v(0.0, 120.0 + T), v(240.0, 180.0)).unwrap();
    // A peninsula in the first room and an island in the corridor.
    add_walls(&mut p, &[v(40.0, -H), v(40.0, 50.0)], T);
    add_walls(&mut p, &[v(60.0, 150.0), v(120.0, 150.0)], 8.0);
    // A lean-to with a wall at an angle.
    add_walls(
        &mut p,
        &[v(240.0 + H, -H), v(330.0, 40.0), v(240.0 + H, 180.0 + H)],
        T,
    );
    let w = wall_where(&p, |q| near(q.y, -H) && q.x > 30.0 && q.x < 100.0);
    add_opening(&mut p, door(w, 30.0, 30.0)).unwrap();
    add_item(&mut p, thing(w, Side::Left, 20.0));
    add_item(&mut p, thing(w, Side::Right, 40.0));
    p.rooms.get_mut(&a).unwrap().name = "Office".into();
    p
}

/// What the first engineer's `check` leaves out: edges on their wall's face with the room on
/// the left, elevations inside their own extents, footprints with area.
fn deep_check(p: &Project, strict: bool) -> Result<(), String> {
    check(p)?;
    let d = derive(p);
    for (id, o) in &p.openings {
        if o.width > d.walls[&o.wall].length + 1e-9 {
            return Err(format!(
                "{id} is {} wide in a wall of {}",
                o.width, d.walls[&o.wall].length
            ));
        }
    }
    for (id, g) in &d.walls {
        if !g.outline.iter().all(|q| q.is_finite()) {
            return Err(format!("{id}'s footprint is nowhere"));
        }
    }
    for (id, g) in &d.rooms {
        for e in &g.outline {
            let (w, wall) = (&d.walls[&e.face.wall], &p.walls[&e.face.wall]);
            let out = if e.face.side == Side::Left {
                w.dir.perp()
            } else {
                -w.dir.perp()
            };
            if e.inward.distance(out) > 1e-9 {
                return Err(format!(
                    "{id}: {:?} looks {:?}, not {out:?}",
                    e.face, e.inward
                ));
            }
            for q in [e.from, e.to] {
                if ((q - w.a).dot(out) - wall.thickness / 2.0).abs() > 1e-6 {
                    return Err(format!("{id}: {:?} is not on its wall's face", e.face));
                }
            }
            let along = (e.to - e.from).normalize_or_zero();
            if along.perp().distance(e.inward) > 1e-6 {
                return Err(format!("{id}: the room is not on the left of {:?}", e.face));
            }
            let mid = (e.from + e.to) / 2.0 + e.inward * 1e-4;
            if strict && !derive::contains(g, mid) {
                return Err(format!("{id}: {:?} does not look into the room", e.face));
            }
        }
        let els = elevations(p, &d, *id);
        if els.is_empty() {
            return Err(format!("{id} has no elevations"));
        }
        // Clockwise from the view most nearly north.
        let turn = |dir: i32| (els[0].dir - dir).rem_euclid(360);
        let off = |dir: i32| (dir - 90).rem_euclid(360).min((90 - dir).rem_euclid(360));
        if els.windows(2).any(|w| turn(w[0].dir) >= turn(w[1].dir))
            || els.iter().any(|e| off(e.dir) < off(els[0].dir))
        {
            return Err(format!(
                "{id}: views in the order {:?}",
                els.iter().map(|e| e.dir).collect::<Vec<_>>()
            ));
        }
        for e in &els {
            if e.look
                .distance(DVec2::from_angle(f64::from(e.dir).to_radians()))
                > 0.01
            {
                return Err(format!("{id}@{}: looks {:?}", e.dir, e.look));
            }
            if e.right.distance(DVec2::new(e.look.y, -e.look.x)) > 1e-12 {
                return Err(format!("{id}@{}: right is not right", e.dir));
            }
            if derive::elevation(p, &d, *id, e.dir).as_ref() != Some(e) {
                return Err(format!("{id}@{}: not found by its direction", e.dir));
            }
            for q in &g.polygon {
                let (u, dep) = e.to_view(*q);
                if u < -1e-6 || u > e.width + 1e-6 || dep < -1e-6 || dep > e.depth + 1e-6 {
                    return Err(format!("{id}@{}: the room is outside its view", e.dir));
                }
                if e.to_plan(u, dep).distance(*q) > 1e-6 {
                    return Err(format!("{id}@{}: to_plan is not to_view backwards", e.dir));
                }
            }
            for f in &e.faces {
                if f.edge.inward.dot(e.look) >= -0.01 {
                    return Err(format!("{id}@{}: sees a face from behind", e.dir));
                }
                if strict
                    && (f.u0 < -1e-6
                        || f.u1 > e.width + 1e-6
                        || f.depth < -1e-6
                        || f.depth > e.depth + 1e-6)
                {
                    return Err(format!("{id}@{}: a face is outside the view", e.dir));
                }
            }
        }
    }
    Ok(())
}

fn grid(n: usize, m: usize, w: f64, h: f64) -> Project {
    let mut p = Project::default();
    for j in 0..m {
        for i in 0..n {
            let lo = v(i as f64 * (w + T), j as f64 * (h + T));
            add_room_rect(&mut p, lo, lo + v(w, h)).unwrap();
        }
    }
    p
}

#[test]
fn footprints_tile_the_poche() {
    let p = office();
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
    // Four rooms round a cross.
    let p = grid(2, 2, 96.0, 96.0);
    assert_eq!(p.walls.len(), 12);
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
    // A T whose stem lands where the through wall changes thickness.
    let mut p = Project::default();
    add_walls(&mut p, &[v(0.0, 0.0), v(60.0, 0.0)], 8.0);
    add_walls(&mut p, &[v(60.0, 0.0), v(120.0, 0.0)], 4.0);
    add_walls(&mut p, &[v(60.0, 0.0), v(60.0, 50.0)], 6.0);
    footprints_tile(&p).unwrap();
    let stem = wall_where(&p, |q| near(q.x, 60.0));
    let outline = &derive(&p).walls[&stem].outline;
    for q in [v(57.0, 4.0), v(60.0, 4.0), v(60.0, 2.0), v(63.0, 2.0)] {
        assert!(
            outline.iter().any(|o| o.distance(q) < 1e-9),
            "{q:?} not in {outline:?}"
        );
    }
    // A Y: three walls at 120 degrees, and a wall landing on a corner at an angle.
    let mut p = Project::default();
    for k in 0..3 {
        let a = (90.0 + 120.0 * f64::from(k)).to_radians();
        add_walls(
            &mut p,
            &[v(0.0, 0.0), DVec2::from_angle(a) * 60.0],
            if k == 0 { 8.0 } else { T },
        );
    }
    footprints_tile(&p).unwrap();
    let mut p = Project::default();
    add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 96.0)).unwrap();
    add_walls(&mut p, &[v(-H, -H), v(-60.0, -80.0)], T);
    add_walls(&mut p, &[v(96.0 + H, 40.0), v(150.0, 70.0)], 8.0);
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
}

#[test]
fn a_sharp_corner_is_cut_square_and_still_tiles() {
    // Two walls at 20 degrees, and a triangle with a 20 degree corner.
    let mut p = Project::default();
    let far = DVec2::from_angle(20f64.to_radians()) * 120.0;
    add_walls(&mut p, &[v(120.0, 0.0), v(0.0, 0.0), far], T);
    footprints_tile(&p).unwrap();
    let d = derive(&p);
    // The point is cut: nothing of the walls is further than 4 half-thicknesses from the node.
    for g in d.walls.values() {
        for q in &g.outline {
            assert!(q.x > -4.0 * H - 1e-9, "{q:?}");
        }
    }
    add_walls(&mut p, &[v(120.0, 0.0), far], T);
    assert_eq!(p.rooms.len(), 1);
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
}

#[test]
#[ignore = "writes pictures to look at"]
fn review_pictures() {
    let p = office();
    check(&p).unwrap();
    dump("office", &p);
    dump("cross", &grid(2, 2, 60.0, 60.0));
    let mut p = Project::default();
    add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 96.0)).unwrap();
    add_walls(&mut p, &[v(-H, -H), v(-60.0, -80.0)], T);
    add_walls(&mut p, &[v(96.0 + H, 40.0), v(150.0, 70.0)], 8.0);
    add_walls(
        &mut p,
        &[v(20.0, 96.0 + H), v(20.0, 130.0), v(30.0, 96.0 + H)],
        T,
    );
    dump("joints", &p);
    let mut p = Project::default();
    let far = DVec2::from_angle(20f64.to_radians()) * 60.0;
    add_walls(&mut p, &[v(60.0, 0.0), v(0.0, 0.0), far, v(60.0, 0.0)], T);
    add_walls(&mut p, &[v(0.0, 0.0), v(-30.0, -5.0)], T);
    dump("sharp", &p);
    let mut p = Project::default();
    add_walls(
        &mut p,
        &[v(0.0, 28.875), v(72.0, 0.0), v(48.0, 60.0), v(0.0, 36.0)],
        T,
    );
    add_walls(&mut p, &[v(24.0, 134.4375), v(60.0, 24.0), v(0.0, 0.0)], T);
    dump("bad1", &p);
    let (mut p, _, _, top) = two_in_a_row();
    assert!(move_wall(&mut p, top, -12.0));
    add_walls(&mut p, &[v(40.0, 0.0), v(40.0, 60.0)], T);
    add_walls(&mut p, &[v(140.0, 0.0), v(140.0, 120.0)], 8.0);
    dump("jog", &p);
    assert!(move_wall(&mut p, top, 30.0));
    dump("jog_back", &p);
}

mod props {
    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Debug)]
    pub(super) enum Op {
        Rect(f64, f64, f64, f64),
        Walls(Vec<(f64, f64)>, f64),
        Move(usize, f64),
        Nudge(usize, f64, f64),
        Delete(usize),
        DeleteNode(usize),
        DeleteRoom(usize),
        Door(usize, f64, f64),
        Thing(usize, f64, bool),
    }

    /// A coordinate on a 1' grid, or off it by less than EPS (which must join), by half a
    /// wall or a whole one (faces and centrelines meeting) or by half a foot. Not by a little
    /// more than EPS: walls drawn through each other's thickness without their centrelines
    /// meeting are not joined, and what is derived from such a plan is not held to much.
    fn coord() -> impl Strategy<Value = f64> {
        (
            0..14i32,
            prop_oneof![
                4 => Just(0.0),
                1 => Just(0.004),
                1 => Just(-0.006),
                1 => Just(H),
                1 => Just(-H),
                1 => Just(T),
                1 => Just(6.0),
            ],
        )
            .prop_map(|(n, off)| f64::from(n) * 12.0 + off)
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            3 => (coord(), coord(), coord(), coord()).prop_map(|(a, b, c, d)| Op::Rect(a, b, c, d)),
            3 => (prop::collection::vec((coord(), coord()), 2..5), prop_oneof![Just(T), Just(8.0), Just(2.0)])
                .prop_map(|(pts, t)| Op::Walls(pts, t)),
            3 => (any::<usize>(), prop_oneof![-40.0..40.0f64, Just(T), Just(-T), Just(0.005), Just(12.0), Just(-12.0)])
                .prop_map(|(i, by)| Op::Move(i, by)),
            2 => (any::<usize>(), coord(), coord()).prop_map(|(i, x, y)| Op::Nudge(i, x, y)),
            2 => any::<usize>().prop_map(Op::Delete),
            1 => any::<usize>().prop_map(Op::DeleteNode),
            1 => any::<usize>().prop_map(Op::DeleteRoom),
            1 => (any::<usize>(), -0.2..1.2f64, 6.0..60.0f64).prop_map(|(i, f, w)| Op::Door(i, f, w)),
            1 => (any::<usize>(), -0.2..1.2f64, any::<bool>()).prop_map(|(i, f, l)| Op::Thing(i, f, l)),
        ]
    }

    pub(super) fn apply(p: &mut Project, op: &Op) {
        let wall = |p: &Project, i: usize| p.walls.keys().nth(i % p.walls.len().max(1)).copied();
        match op {
            Op::Rect(a, b, c, d) => {
                add_room_rect(p, v(*a, *b), v(*c, *d));
            }
            Op::Walls(pts, t) => {
                let pts: Vec<DVec2> = pts.iter().map(|q| v(q.0, q.1)).collect();
                add_walls(p, &pts, *t);
            }
            Op::Move(i, by) => {
                if let Some(w) = wall(p, *i) {
                    move_wall(p, w, *by);
                }
            }
            Op::Nudge(i, x, y) => {
                if let Some(&n) = p.nodes.keys().nth(i % p.nodes.len().max(1)) {
                    move_node(p, n, v(*x, *y));
                }
            }
            Op::Delete(i) => {
                if let Some(w) = wall(p, *i) {
                    delete_wall(p, w);
                }
            }
            Op::DeleteNode(i) => {
                if let Some(&n) = p.nodes.keys().nth(i % p.nodes.len().max(1)) {
                    delete(p, &Ref::Node(n));
                }
            }
            Op::DeleteRoom(i) => {
                if let Some(&r) = p.rooms.keys().nth(i % p.rooms.len().max(1)) {
                    delete(p, &Ref::Room(r));
                }
            }
            Op::Door(i, f, width) => {
                if let Some(w) = wall(p, *i) {
                    let len = ends(p, w).map_or(0.0, |(a, b)| a.distance(b));
                    add_opening(p, door(w, len * f, *width));
                }
            }
            Op::Thing(i, f, left) => {
                if let Some(w) = wall(p, *i) {
                    let len = ends(p, w).map_or(0.0, |(a, b)| a.distance(b));
                    add_item(
                        p,
                        thing(w, if *left { Side::Left } else { Side::Right }, len * f),
                    );
                }
            }
        }
    }

    /// Edits a designer would make: everything square, on a 1' grid of centrelines.
    fn square_op() -> impl Strategy<Value = Op> {
        let g = |n: i32| f64::from(n) * 12.0;
        prop_oneof![
            3 => (0..10i32, 0..10i32, 2..8i32, 2..8i32)
                .prop_map(move |(x, y, w, h)| Op::Rect(g(x) + H, g(y) + H, g(x + w) - H, g(y + h) - H)),
            3 => (0..12i32, 0..12i32, 1..8i32, any::<bool>(), 1..6i32, prop_oneof![Just(T), Just(6.0)]).prop_map(
                move |(x, y, n, up, m, t)| {
                    let a = (g(x), g(y));
                    let b = if up { (g(x), g(y + n)) } else { (g(x + n), g(y)) };
                    let c = if up { (g(x + m), g(y + n)) } else { (g(x + n), g(y + m)) };
                    Op::Walls(vec![a, b, c], t)
                }
            ),
            4 => (any::<usize>(), -4..5i32).prop_map(move |(i, n)| Op::Move(i, g(n))),
            2 => any::<usize>().prop_map(Op::Delete),
            1 => any::<usize>().prop_map(Op::DeleteNode),
            1 => any::<usize>().prop_map(Op::DeleteRoom),
            1 => (any::<usize>(), -0.2..1.2f64, 6.0..60.0f64).prop_map(|(i, f, w)| Op::Door(i, f, w)),
            1 => (any::<usize>(), -0.2..1.2f64, any::<bool>()).prop_map(|(i, f, l)| Op::Thing(i, f, l)),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

        /// Square plans on a grid: every face of a room looks into it, elevations hold all
        /// they show, and the footprints of the walls cover the poché exactly.
        #[test]
        fn review_square_plans(ops in prop::collection::vec(square_op(), 1..16)) {
            let mut p = Project::default();
            for op in &ops {
                let before = p.clone();
                apply(&mut p, op);
                if let Err(e) = deep_check(&p, true).and_then(|()| footprints_tile(&p)) {
                    prop_assert!(false, "after {op:?}: {e}\nbefore: {before:?}");
                }
            }
        }

        /// Edits at places on and just off a grid: the model stays well formed, and what is
        /// derived from it stays consistent.
        #[test]
        fn review_edits_off_the_grid(ops in prop::collection::vec(op(), 1..16)) {
            let mut p = Project::default();
            for op in &ops {
                let before = p.clone();
                apply(&mut p, op);
                if let Err(e) = deep_check(&p, false) {
                    prop_assert!(false, "after {op:?}: {e}\nbefore: {before:?}");
                }
                for id in before.rooms.keys() {
                    prop_assert!(
                        p.rooms.contains_key(id) || matches!(op, Op::Delete(_) | Op::DeleteNode(_) | Op::DeleteRoom(_)),
                        "{} lost by {:?}", id, op
                    );
                }
            }
        }
    }
}

fn two_in_a_row() -> (Project, RoomId, RoomId, WallId) {
    let mut p = Project::default();
    let a = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    let b = add_room_rect(&mut p, v(96.0 + T, 0.0), v(200.0, 120.0)).unwrap();
    // The first room's north wall: it runs west, so its left is south.
    let top = wall_where(&p, |q| near(q.y, 120.0 + H) && q.x < 100.0);
    (p, a, b, top)
}

#[test]
fn a_wall_moved_out_and_back_leaves_things_as_they_were() {
    let (mut p, a, b, top) = two_in_a_row();
    let o = add_opening(&mut p, door(top, 40.0, 30.0)).unwrap();
    let start = p.clone();
    // North by a foot: the wall carries on into the next room's, so it is joined by a jog.
    assert!(move_wall(&mut p, top, -12.0));
    assert_eq!(p.walls.len(), start.walls.len() + 1);
    let d = derive(&p);
    assert!(near(d.rooms[&a].area, 96.0 * 132.0));
    assert!(
        near(d.rooms[&b].area, d.rooms[&b].area.round())
            && near(derive(&start).rooms[&b].area, d.rooms[&b].area)
    );
    assert!(near(
        super::tests::opening_at(&p, o).x,
        super::tests::opening_at(&start, o).x
    ));
    // And back: the jog is taken up, and nothing is left of the trip.
    assert!(move_wall(&mut p, top, 12.0));
    assert_eq!(p.walls, start.walls);
    assert_eq!(p.nodes, start.nodes);
    assert_eq!(p.openings, start.openings);
    assert_eq!(p.rooms, start.rooms);
    deep_check(&p, true).unwrap();
}

#[test]
fn a_wall_moved_past_where_it_was_flush_jogs_the_other_way() {
    let (mut p, a, b, top) = two_in_a_row();
    assert!(move_wall(&mut p, top, -12.0));
    // Two feet south in one go: a foot to where it was, and a foot beyond.
    assert!(move_wall(&mut p, top, 24.0));
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
    let d = derive(&p);
    assert!(near(d.rooms[&a].area, 96.0 * 108.0), "{}", d.rooms[&a].area);
    assert!(near(d.rooms[&b].area, (200.0 - 96.0 - T) * 120.0));
    assert_eq!(p.rooms.len(), 2);
    // The wall between the rooms now runs past the moved wall: it is split there, not doubled.
    let (lo, hi) = (v(-H, -H), v(200.0 + H, 120.0 + H));
    for n in p.nodes.values() {
        assert!(n.at.cmpge(lo - 1e-9).all() && n.at.cmple(hi + 1e-9).all());
    }
    // The same from the start, in one move, gives the same plan.
    let (mut q, _, _, top) = two_in_a_row();
    assert!(move_wall(&mut q, top, 12.0));
    let places = |p: &Project| {
        let mut v: Vec<(i64, i64)> = p
            .nodes
            .values()
            .map(|n| ((n.at.x * 1e6).round() as i64, (n.at.y * 1e6).round() as i64))
            .collect();
        v.sort_unstable();
        v
    };
    assert_eq!(places(&p), places(&q));
    assert_eq!(p.walls.len(), q.walls.len());
}

#[test]
fn a_wall_is_not_moved_past_the_end_of_its_room() {
    let (mut p, _, _, top) = two_in_a_row();
    let start = p.clone();
    // South by the whole room and more: its side walls are used up, and the room with them.
    assert!(!move_wall(&mut p, top, 120.0 + T));
    assert!(!move_wall(&mut p, top, 500.0));
    assert_eq!(p, start);
    // To within an inch of the far wall's face is allowed.
    assert!(move_wall(&mut p, top, 118.0));
    deep_check(&p, true).unwrap();
}

#[test]
fn a_t_added_and_deleted_leaves_the_wall_and_its_opening_as_they_were() {
    let mut p = Project::default();
    add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    let bottom = wall_where(&p, |q| near(q.y, -H));
    let o = add_opening(&mut p, door(bottom, 70.0, 30.0)).unwrap();
    let i = add_item(&mut p, thing(bottom, Side::Left, 20.0));
    let start = p.clone();
    let stem = add_walls(&mut p, &[v(40.0, -H), v(40.0, 120.0 + H)], T);
    assert_eq!(stem.len(), 1);
    assert_eq!(p.rooms.len(), 2);
    assert_ne!(p.openings[&o].wall, p.items[&i].host_wall().unwrap());
    delete_wall(&mut p, stem[0]);
    assert_eq!(p.walls, start.walls);
    assert_eq!(p.openings, start.openings);
    assert_eq!(p.items, start.items);
    assert_eq!(p.rooms.len(), 1);
}

trait HostWall {
    fn host_wall(&self) -> Option<WallId>;
}
impl HostWall for Item {
    fn host_wall(&self) -> Option<WallId> {
        match &self.host {
            Host::Wall { face, .. } => Some(face.wall),
            Host::Floor { .. } => None,
        }
    }
}

/// The conventions the drawings rely on, on every wall of a plan with walls running all four
/// ways and at an angle: seen in an elevation, an opening's span runs left to right, an item's
/// x is the view's right and its y comes at the viewer, and both sit on the face drawn.
#[test]
fn openings_and_items_read_left_to_right_in_every_elevation() {
    let mut p = office();
    let walls: Vec<(WallId, f64)> = derive(&p)
        .walls
        .iter()
        .map(|(&id, g)| (id, g.length))
        .collect();
    for (id, len) in walls {
        if len > 40.0 {
            add_opening(&mut p, door(id, len * 0.4, 20.0)).unwrap();
            add_item(&mut p, thing(id, Side::Left, len * 0.7));
            add_item(&mut p, thing(id, Side::Right, len * 0.7));
        }
    }
    let d = derive(&p);
    let (mut spans, mut frames) = (0, 0);
    for &room in p.rooms.keys() {
        for e in elevations(&p, &d, room) {
            for f in &e.faces {
                let square = f.edge.inward.dot(e.look) < -0.999;
                for o in p.openings.values().filter(|o| o.wall == f.edge.face.wall) {
                    let [l, r] = opening_span(&p, &d, o, f.edge.face.side).unwrap();
                    let ((ul, dl), (ur, dr)) = (e.to_view(l), e.to_view(r));
                    assert!(ul < ur, "{room}@{}: span runs right to left", e.dir);
                    if square {
                        assert!(near(ur - ul, o.width));
                        assert!((dl - f.depth).abs() < 1e-9 && (dr - f.depth).abs() < 1e-9);
                    }
                    // On the face, between its ends.
                    assert!((l - f.edge.from).perp_dot(f.edge.to - f.edge.from).abs() < 1e-6);
                    assert!(
                        ul > f.u0 - 1e-9 && ur < f.u1 + 1e-9,
                        "{room}@{}: {ul}..{ur} of {}..{}",
                        e.dir,
                        f.u0,
                        f.u1
                    );
                    spans += 1;
                }
                for i in p.items.values() {
                    let Host::Wall { face, .. } = &i.host else {
                        continue;
                    };
                    if *face != f.edge.face {
                        continue;
                    }
                    let fr = item_frame(&p, &d, i).unwrap();
                    assert!(fr.y.distance(f.edge.inward) < 1e-12);
                    assert!(fr.x.dot(e.right) > 0.0);
                    if square {
                        assert!(fr.x.distance(e.right) < 1e-9 && fr.y.distance(-e.look) < 1e-9);
                    }
                    let (u, dep) = e.to_view(fr.origin);
                    assert!(u > f.u0 - 1e-9 && u < f.u1 + 1e-9);
                    assert!(
                        (fr.origin - f.edge.from)
                            .perp_dot(f.edge.to - f.edge.from)
                            .abs()
                            < 1e-6
                    );
                    let _ = dep;
                    frames += 1;
                }
            }
        }
    }
    assert!(spans > 20 && frames > 20, "{spans} spans, {frames} frames");
}

#[test]
fn a_wing_wall_seen_end_on_fills_the_gap_it_hides() {
    let p = office();
    let d = derive(&p);
    let room = *p.rooms.iter().find(|(_, r)| r.name == "Office").unwrap().0;
    // Looking south at the wall the wing wall (at x = 40, 50" long) stands on.
    let e = derive::elevation(&p, &d, room, 270).unwrap();
    assert_eq!(e.faces.len(), 2);
    let ends = derive::end_faces(&d, &e);
    assert_eq!(ends.len(), 1);
    let end = &ends[0];
    // The two pieces of the far wall leave a gap, and the end is exactly as wide.
    assert!(near(e.faces[0].u1, end.u0) && near(end.u1, e.faces[1].u0));
    assert!(near(end.u1 - end.u0, T));
    assert!(near(end.depth, 120.0 - 50.0));
    assert!(end.edge.inward.distance(v(0.0, 1.0)) < 1e-12);
    assert_eq!(d.room_of[&end.edge.face], room);
    // From the other three sides the end is not seen.
    for dir in [0, 90, 180] {
        let e = derive::elevation(&p, &d, room, dir).unwrap();
        assert!(derive::end_faces(&d, &e).is_empty());
    }
    // A wall standing free shows an end each way along it.
    let corridor = *p.rooms.iter().find(|(_, r)| r.name == "Room 3").unwrap().0;
    assert_eq!(d.rooms[&corridor].ends.len(), 2);
    let east = derive::elevation(&p, &d, corridor, 0).unwrap();
    let seen = derive::end_faces(&d, &east);
    assert_eq!(seen.len(), 1);
    assert!(near(seen[0].u1 - seen[0].u0, 8.0) && near(seen[0].depth, 60.0));
    // The outline with the ends is closed: all of its pieces add up to the polygon's length.
    let g = &d.rooms[&room];
    let round: f64 = (0..g.polygon.len())
        .map(|i| g.polygon[i].distance(g.polygon[(i + 1) % g.polygon.len()]))
        .sum();
    let pieces: f64 = g
        .outline
        .iter()
        .chain(&g.ends)
        .map(|e| e.from.distance(e.to))
        .sum();
    assert!(near(round, pieces), "{round} round, {pieces} in pieces");
}

#[test]
fn a_wall_stops_where_a_door_in_its_neighbour_would_no_longer_fit() {
    let mut p = Project::default();
    add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    let west = wall_where(&p, |q| near(q.x, -H));
    let north = wall_where(&p, |q| near(q.y, 120.0 + H));
    // A 36" door in the west wall, hard against the north-west corner.
    let o = add_opening(&mut p, door(west, 0.0, 36.0)).unwrap();
    let at = super::tests::opening_at(&p, o);
    assert!(near(at.y, 120.0 - 18.0), "{at:?}");
    // The north wall comes south (its left): the door slides along before it...
    assert!(move_wall(&mut p, north, 60.0));
    assert!(near(super::tests::opening_at(&p, o).y, 60.0 - 18.0));
    deep_check(&p, true).unwrap();
    // ...and the wall stops when the west wall is no longer than the door.
    let before = p.clone();
    assert!(!move_wall(&mut p, north, 30.0));
    assert_eq!(p, before);
    let corner = p.walls[&west].a;
    let to = p.nodes[&corner].at + v(0.0, -30.0);
    assert!(
        !move_node(&mut p, corner, to)
            || p.openings[&o].width <= derive(&p).walls[&p.openings[&o].wall].length
    );
    // A wall built through the doorway takes the door out.
    let mut q = before.clone();
    let built = add_walls(&mut q, &[v(-H, 40.0), v(50.0, 40.0)], T);
    assert_eq!(built.len(), 1);
    assert!(q.openings.is_empty());
    deep_check(&q, true).unwrap();
}

#[test]
fn a_wall_drawn_from_face_to_face_joins_both_walls() {
    // As it is drawn in the app: from the inside face of one wall to the inside face of the
    // other, not to their centrelines.
    let mut p = Project::default();
    let first = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    let made = add_walls(&mut p, &[v(40.0, 0.0), v(40.0, 120.0)], T);
    assert_eq!(made.len(), 1);
    let (a, b) = ends(&p, made[0]).unwrap();
    assert!(near(a.y, -H) && near(b.y, 120.0 + H) && near(a.x, 40.0) && near(b.x, 40.0));
    assert_eq!(p.rooms.len(), 2);
    assert_eq!(p.walls.len(), 7);
    deep_check(&p, true).unwrap();
    footprints_tile(&p).unwrap();
    let d = derive(&p);
    assert!(near(
        d.rooms.values().map(|g| g.area).sum::<f64>(),
        (96.0 - T) * 120.0
    ));
    assert!(p.rooms.contains_key(&first));
    // Past the centreline (to the outside face), and at a slant: cut back along its own line.
    let made = add_walls(&mut p, &[v(42.4375 + 20.0, 60.0), v(96.0 + T, 80.0)], T);
    assert_eq!(made.len(), 1);
    let (_, b) = ends(&p, made[0]).unwrap();
    let (from, to) = (v(42.4375 + 20.0, 60.0), v(96.0 + T, 80.0));
    assert!(
        near(b.x, 96.0 + H) && (b - from).perp_dot(to - from).abs() < 1e-9,
        "{b:?}"
    );
    deep_check(&p, true).unwrap();
    // A wing wall drawn from a face stops where it was drawn to at its free end.
    let made = add_walls(&mut p, &[v(20.0, 120.0), v(20.0, 70.0)], T);
    let (a, b) = ends(&p, made[0]).unwrap();
    assert!(near(a.y.max(b.y), 120.0 + H) && near(a.y.min(b.y), 70.0));
    // A wall drawn along inside another's thickness is left as drawn.
    let mut q = Project::default();
    add_walls(&mut q, &[v(0.0, 0.0), v(100.0, 0.0)], 8.0);
    let made = add_walls(&mut q, &[v(10.0, 2.0), v(60.0, 2.0)], T);
    let (a, b) = ends(&q, made[0]).unwrap();
    assert!(near(a.y, 2.0) && near(b.y, 2.0));
}

#[test]
fn a_wall_drawn_through_a_rooms_seed_leaves_it_one_of_the_halves() {
    let mut p = Project::default();
    let r = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    p.rooms.get_mut(&r).unwrap().name = "Toilet".into();
    assert!(near(p.rooms[&r].seed.x, 48.0));
    let north = wall_where(&p, |q| near(q.y, 120.0 + H));
    p.rooms.get_mut(&r).unwrap().faces.insert(
        face_key(FaceId {
            wall: north,
            side: Side::Left,
        }),
        WallScheme {
            base: None,
            wainscot: None,
            cap: None,
            field: "WC-4".into(),
            crown: None,
        },
    );
    assert_eq!(
        add_walls(&mut p, &[v(48.0, 0.0), v(48.0, 120.0)], T).len(),
        1
    );
    assert_eq!(p.rooms.len(), 2);
    assert_eq!(p.rooms[&r].name, "Toilet");
    deep_check(&p, true).unwrap();
    let d = derive(&p);
    let other = *p.rooms.keys().find(|id| **id != r).unwrap();
    assert!(near(d.rooms[&r].area, d.rooms[&other].area));
    // Both pieces of the north wall keep the finish the whole had, in the room that kept
    // the record; the new room is plain.
    let pieces: Vec<FaceId> = d.rooms[&r]
        .outline
        .iter()
        .chain(&d.rooms[&other].outline)
        .map(|e| e.face)
        .filter(|f| near(d.walls[&f.wall].a.y, 120.0 + H) && near(d.walls[&f.wall].b.y, 120.0 + H))
        .collect();
    assert_eq!(pieces.len(), 2);
    for f in pieces {
        let (room, scheme) = derive::face_scheme(&p, &d, f).unwrap();
        assert_eq!(scheme.field, if room == r { "WC-4" } else { "PT-1" });
    }
}
