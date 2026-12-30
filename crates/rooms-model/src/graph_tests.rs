use glam::DVec2;
use proptest::prelude::*;

use super::*;
use crate::derive::{contains, derive, elevations, is_simple, room_at, signed_area, topology};
use crate::{Band, Head, OpeningKind};

pub(super) const T: f64 = 4.875;
pub(super) const H: f64 = T / 2.0;

pub(super) fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

pub(super) fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

pub(super) fn wall_where(p: &Project, on: impl Fn(DVec2) -> bool) -> WallId {
    let found: Vec<WallId> = p
        .walls
        .iter()
        .filter(|(_, w)| on(p.nodes[&w.a].at) && on(p.nodes[&w.b].at))
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(found.len(), 1, "one wall wanted, found {found:?}");
    found[0]
}

pub(super) fn door(wall: WallId, center: f64, width: f64) -> Opening {
    Opening {
        wall,
        center,
        width,
        height: 80.0,
        sill: 0.0,
        kind: OpeningKind::Door,
        head: Head::Flat,
        hinge_at_a: true,
        swing: Side::Left,
        casing: 0.0,
        finish: None,
        mark: String::new(),
    }
}

pub(super) fn thing(wall: WallId, side: Side, along: f64) -> Item {
    Item {
        kind: "grab_bar".into(),
        host: Host::Wall {
            face: FaceId { wall, side },
            along,
            z: 34.0,
        },
        sizes: Default::default(),
        code: "HW-1".into(),
        finish: None,
    }
}

pub(super) fn one_room() -> (Project, RoomId) {
    let mut p = Project::default();
    let r = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    (p, r)
}

pub(super) fn two_rooms() -> (Project, RoomId, RoomId, WallId) {
    let (mut p, a) = one_room();
    let b = add_room_rect(&mut p, v(96.0 + T, 0.0), v(96.0 + T + 96.0, 120.0)).unwrap();
    let shared = wall_where(&p, |q| near(q.x, 96.0 + H));
    (p, a, b, shared)
}

/// Where an opening's middle is in plan.
pub(super) fn opening_at(p: &Project, id: OpeningId) -> DVec2 {
    let o = &p.openings[&id];
    let (a, b) = ends(p, o.wall).unwrap();
    a + (b - a).normalize() * o.center
}

pub(super) fn item_at(p: &Project, id: ItemId) -> (DVec2, DVec2) {
    let d = derive(p);
    let f = derive::item_frame(p, &d, &p.items[&id]).unwrap();
    (f.origin, f.y)
}

/// Everything an edit must leave true.
pub(super) fn check(p: &Project) -> Result<(), String> {
    let nodes: Vec<(NodeId, DVec2)> = p.nodes.iter().map(|(&id, n)| (id, n.at)).collect();
    for (i, x) in nodes.iter().enumerate() {
        if !x.1.is_finite() {
            return Err(format!("{} is nowhere", x.0));
        }
        for y in &nodes[i + 1..] {
            if x.1.distance(y.1) < EPS {
                return Err(format!("{} and {} are one place", x.0, y.0));
            }
        }
        if !p.walls.values().any(|w| w.a == x.0 || w.b == x.0) {
            return Err(format!("{} has no wall", x.0));
        }
    }
    let walls: Vec<(WallId, NodeId, NodeId, DVec2, DVec2)> = p
        .walls
        .iter()
        .map(|(&id, w)| {
            Ok((
                id,
                w.a,
                w.b,
                at(p, w.a).ok_or(format!("{id} has no a"))?,
                at(p, w.b).ok_or(format!("{id} has no b"))?,
            ))
        })
        .collect::<Result<_, String>>()?;
    for (i, &(id, na, nb, a, b)) in walls.iter().enumerate() {
        let len = a.distance(b);
        if na == nb || len < EPS {
            return Err(format!("{id} has no length"));
        }
        let dir = (b - a) / len;
        for &(n, q) in &nodes {
            let s = (q - a).dot(dir);
            if n != na
                && n != nb
                && s > 2.0 * EPS
                && s < len - 2.0 * EPS
                && dir.perp_dot(q - a).abs() < EPS / 2.0
            {
                return Err(format!("{n} lies on {id}"));
            }
        }
        for &(id2, na2, nb2, a2, b2) in &walls[i + 1..] {
            let shared = [na, nb].iter().filter(|n| **n == na2 || **n == nb2).count();
            if shared == 2 {
                return Err(format!("{id} and {id2} are one wall"));
            }
            if shared == 0 && crossing(a, b, a2, b2).is_some() {
                return Err(format!("{id} crosses {id2}"));
            }
        }
    }
    for (id, o) in &p.openings {
        let (a, b) = ends(p, o.wall).ok_or(format!("{id} has no wall"))?;
        let len = a.distance(b);
        if !(o.center >= -1e-9 && o.center <= len + 1e-9) {
            return Err(format!("{id} is off its wall: {} of {len}", o.center));
        }
        if o.width <= len
            && (o.center - o.width / 2.0 < -1e-9 || o.center + o.width / 2.0 > len + 1e-9)
        {
            return Err(format!(
                "{id} hangs off its wall: {} ± {} of {len}",
                o.center,
                o.width / 2.0
            ));
        }
    }
    for (id, i) in &p.items {
        if let Host::Wall { face, along, .. } = &i.host {
            let (a, b) = ends(p, face.wall).ok_or(format!("{id} has no wall"))?;
            if !(*along >= -1e-9 && *along <= a.distance(b) + 1e-9) {
                return Err(format!("{id} is off its wall"));
            }
        }
    }
    let d = derive(p);
    let topo = topology(p);
    let rooms = topo.faces.iter().filter(|f| f.ok).count();
    if rooms != p.rooms.len() || d.rooms.len() != p.rooms.len() {
        return Err(format!(
            "{} rooms, {} with a shape, for {rooms} enclosed areas",
            p.rooms.len(),
            d.rooms.len()
        ));
    }
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for (_, q) in &nodes {
        lo = lo.min(*q);
        hi = hi.max(*q);
    }
    let mut total = 0.0;
    for (id, g) in &d.rooms {
        if !is_simple(&g.polygon) || !simple_slowly(&g.polygon) {
            return Err(format!("{id}'s outline crosses itself: {:?}", g.polygon));
        }
        if signed_area(&g.polygon) <= 0.0 || g.area <= 0.0 {
            return Err(format!("{id} has no area or runs clockwise"));
        }
        if !contains(g, p.rooms[id].seed) {
            return Err(format!("{id}'s seed is outside it"));
        }
        if room_at(&d, p.rooms[id].seed) != Some(*id) {
            return Err(format!("{id} is not the room at its seed"));
        }
        for e in &g.outline {
            if d.room_of.get(&e.face) != Some(id) {
                return Err(format!("{id}'s face {:?} is not its own", e.face));
            }
        }
        for e in elevations(p, &d, *id) {
            if e.faces.iter().any(|f| f.u0.is_nan() || f.u0 >= f.u1)
                || e.faces.windows(2).any(|w| w[0].depth < w[1].depth)
            {
                return Err(format!("{id}'s elevation {} is out of order", e.dir));
            }
        }
        total += g.area;
    }
    if !d.rooms.is_empty() && total >= (hi.x - lo.x) * (hi.y - lo.y) {
        return Err(format!(
            "rooms of {total} sq in in a box of {}",
            (hi.x - lo.x) * (hi.y - lo.y)
        ));
    }
    Ok(())
}

/// A second opinion on `is_simple`: no two sides that aren't neighbours cross.
fn simple_slowly(ring: &[DVec2]) -> bool {
    let n = ring.len();
    for i in 0..n {
        for j in i + 2..n {
            if (i == 0 && j == n - 1) || n < 4 {
                continue;
            }
            if crossing(ring[i], ring[(i + 1) % n], ring[j], ring[(j + 1) % n]).is_some() {
                return false;
            }
        }
    }
    n >= 3
}

#[test]
fn rooms_side_by_side_share_a_wall() {
    let (p, a, b, shared) = two_rooms();
    check(&p).unwrap();
    assert_eq!((p.nodes.len(), p.walls.len()), (6, 7));
    assert_eq!(p.rooms[&a].name, "Room 1");
    assert_eq!(p.rooms[&b].name, "Room 2");
    assert_eq!(p.walls[&shared].thickness, T);
    // A third on top of the first, narrower: its south wall lies along part of the first's
    // north wall and shares it.
    let mut p = p;
    let c = add_room_rect(&mut p, v(0.0, 120.0 + T), v(60.0, 200.0)).unwrap();
    check(&p).unwrap();
    assert_eq!(p.rooms.len(), 3);
    assert_eq!((p.nodes.len(), p.walls.len()), (9, 11));
    let d = derive(&p);
    assert!(near(d.rooms[&c].area, 60.0 * (80.0 - T)));
    assert!(near(d.rooms[&a].area, 96.0 * 120.0));
}

#[test]
fn a_room_against_a_thicker_wall_shares_it() {
    let mut p = Project::default();
    add_walls(&mut p, &[v(0.0, -50.0), v(0.0, 200.0)], 8.0);
    // Its west face is to be the thick wall's east face, at x = 4.
    let r = add_room_rect(&mut p, v(4.0, 0.0), v(100.0, 96.0)).unwrap();
    check(&p).unwrap();
    assert_eq!(
        p.walls.len(),
        6,
        "the thick wall in three pieces, and three new walls"
    );
    let d = derive(&p);
    assert!(near(d.rooms[&r].area, 96.0 * 96.0));
    let west = wall_where(&p, |q| near(q.x, 0.0) && q.y > -10.0 && q.y < 110.0);
    assert_eq!(p.walls[&west].thickness, 8.0);
}

#[test]
fn walls_that_cross_or_overlap_are_joined() {
    let mut p = Project::default();
    let a = add_walls(&mut p, &[v(0.0, 0.0), v(100.0, 0.0)], T);
    let b = add_walls(&mut p, &[v(50.0, -50.0), v(50.0, 50.0)], T);
    assert_eq!((a.len(), b.len()), (1, 2));
    assert_eq!((p.walls.len(), p.nodes.len()), (4, 5));
    check(&p).unwrap();
    // Along the first, past its end: the stretch already walled is shared.
    let c = add_walls(&mut p, &[v(25.0, 0.0), v(150.0, 0.0)], 6.0);
    check(&p).unwrap();
    assert_eq!(c.len(), 3, "25-50 and 50-100 shared, 100-150 new");
    assert_eq!((p.walls.len(), p.nodes.len()), (6, 7));
    let xs: Vec<(f64, f64)> = c
        .iter()
        .map(|w| ends(&p, *w).unwrap())
        .map(|(a, b)| (a.x.min(b.x), a.x.max(b.x)))
        .collect();
    assert_eq!(
        xs,
        [(25.0, 50.0), (50.0, 100.0), (100.0, 150.0)],
        "in order along the line"
    );
    assert_eq!(
        c.iter().map(|w| p.walls[w].thickness).collect::<Vec<_>>(),
        [T, T, 6.0]
    );
    // Bad input does nothing.
    let before = p.clone();
    assert!(add_walls(&mut p, &[v(f64::NAN, 0.0), v(1.0, 1.0)], T).is_empty());
    assert!(add_walls(&mut p, &[v(7.0, 7.0)], T).is_empty());
    assert!(add_walls(&mut p, &[v(7.0, 7.0), v(7.0, 7.001)], T).is_empty());
    assert_eq!(p, before);
    assert!(add_room_rect(&mut p, v(0.0, 300.0), v(0.5, 400.0)).is_none());
    assert_eq!(p, before);
}

#[test]
fn t_junction_splits_a_wall_and_carries_an_opening_to_the_right_piece() {
    let (mut p, r) = one_room();
    let north = wall_where(&p, |q| near(q.y, 120.0 + H));
    let (a, b) = ends(&p, north).unwrap();
    let dir = (b - a).normalize();
    let along = |x: f64| (v(x, 120.0 + H) - a).dot(dir);
    let east_door = add_opening(&mut p, door(north, along(80.0), 30.0)).unwrap();
    let west_door = add_opening(&mut p, door(north, along(20.0), 30.0)).unwrap();
    let inside = if dir.x < 0.0 { Side::Left } else { Side::Right };
    let bar = add_item(&mut p, thing(north, inside, along(85.0)));
    let (bar_at, bar_out) = item_at(&p, bar);
    assert!(near(bar_at.y, 120.0) && near(bar_out.y, -1.0));

    let stem = add_walls(&mut p, &[v(60.0, -H), v(60.0, 120.0 + H)], T);
    assert_eq!(stem.len(), 1);
    check(&p).unwrap();
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (7, 6, 2));
    // Each door is where it was, on the piece of the wall that is there now.
    assert!(opening_at(&p, east_door).distance(v(80.0, 120.0 + H)) < 1e-9);
    assert!(opening_at(&p, west_door).distance(v(20.0, 120.0 + H)) < 1e-9);
    let piece = |id: OpeningId| {
        let (a, b) = ends(&p, p.openings[&id].wall).unwrap();
        (a.x.min(b.x), a.x.max(b.x))
    };
    assert_eq!(piece(east_door), (60.0, 96.0 + H));
    assert_eq!(piece(west_door), (-H, 60.0));
    assert_ne!(p.openings[&east_door].wall, p.openings[&west_door].wall);
    // The grab bar went with the east piece and still faces into the room.
    assert_eq!(item_at(&p, bar), (bar_at, bar_out));
    let Host::Wall { face, .. } = &p.items[&bar].host else {
        panic!()
    };
    assert_eq!(face.wall, p.openings[&east_door].wall);
    // The first room keeps its record on its seed's side; the other side is new.
    assert!(p.rooms.contains_key(&r));
    let d = derive(&p);
    assert_eq!(
        room_at(&d, v(30.0, 60.0)),
        Some(r),
        "the seed was at the middle, x = 48"
    );
    let other = room_at(&d, v(80.0, 60.0)).unwrap();
    assert_eq!(p.rooms[&other].name, "Room 2");
    assert!(
        near(d.rooms[&r].area, (60.0 - H) * 120.0)
            && near(d.rooms[&other].area, (36.0 - H) * 120.0)
    );

    // Taking the stem away makes each wall one again, with everything still in place.
    delete_wall(&mut p, stem[0]);
    check(&p).unwrap();
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (4, 4, 1));
    assert!(p.rooms.contains_key(&r));
    assert!(opening_at(&p, east_door).distance(v(80.0, 120.0 + H)) < 1e-9);
    assert!(opening_at(&p, west_door).distance(v(20.0, 120.0 + H)) < 1e-9);
    assert_eq!(p.openings[&east_door].wall, p.openings[&west_door].wall);
    assert_eq!(item_at(&p, bar), (bar_at, bar_out));
}

#[test]
fn merging_walls_that_run_opposite_ways_turns_what_is_on_them() {
    // Two walls drawn towards each other, a wall between them at the joint.
    let mut p = Project::default();
    let left = add_walls(&mut p, &[v(0.0, 0.0), v(50.0, 0.0)], T)[0];
    let right = add_walls(&mut p, &[v(120.0, 0.0), v(50.0, 0.0)], T)[0];
    let stem = add_walls(&mut p, &[v(50.0, 0.0), v(50.0, 80.0)], T)[0];
    let mut d1 = door(right, 30.0, 20.0); // 30 from x = 120: at x = 90
    d1.swing = Side::Left; // right runs west: its left is south
    d1.hinge_at_a = true; // the hinge at the east end
    let d1 = add_opening(&mut p, d1).unwrap();
    let bar = add_item(&mut p, thing(right, Side::Right, 40.0)); // at x = 80, on the north face
    let was = item_at(&p, bar);
    assert!(was.0.distance(v(80.0, H)) < 1e-9 && near(was.1.y, 1.0));
    delete_wall(&mut p, stem);
    check(&p).unwrap();
    assert_eq!((p.walls.len(), p.nodes.len()), (1, 2));
    assert!(p.walls.contains_key(&left));
    assert!(opening_at(&p, d1).distance(v(90.0, 0.0)) < 1e-9);
    let o = &p.openings[&d1];
    assert_eq!(
        (o.wall, o.swing, o.hinge_at_a),
        (left, Side::Right, false),
        "still swings south, hinged at the east"
    );
    assert_eq!(item_at(&p, bar), was);
}

#[test]
fn moving_a_shared_wall_changes_both_rooms() {
    let (mut p, a, b, shared) = two_rooms();
    let window = add_opening(&mut p, door(shared, 60.0, 30.0)).unwrap();
    let north_a = wall_where(&p, |q| near(q.y, 120.0 + H) && q.x < 99.0);
    let (na, nb) = ends(&p, north_a).unwrap();
    let on_north = add_opening(
        &mut p,
        door(
            north_a,
            (v(30.0, 120.0 + H) - na).dot((nb - na).normalize()),
            24.0,
        ),
    )
    .unwrap();
    let w = &p.walls[&shared];
    let dir = (p.nodes[&w.b].at - p.nodes[&w.a].at).normalize();
    // Its left is west if it runs south, east if it runs north.
    let east = if dir.y > 0.0 { -1.0 } else { 1.0 };
    assert!(move_wall(&mut p, shared, 12.0 * east));
    check(&p).unwrap();
    let d = derive(&p);
    assert!(
        near(d.walls[&shared].a.x, 96.0 + H + 12.0) && near(d.walls[&shared].b.x, 96.0 + H + 12.0)
    );
    assert!(
        near(d.rooms[&a].area, 108.0 * 120.0),
        "{}",
        d.rooms[&a].area
    );
    assert!(near(d.rooms[&b].area, 84.0 * 120.0));
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (7, 6, 2));
    // What is on it went with it; what is on the walls that stretched stayed put.
    let on_shared = opening_at(&p, window);
    assert!(
        near(on_shared.x, 96.0 + H + 12.0) && near((on_shared.y - 60.0).abs(), H),
        "{on_shared}"
    );
    assert!(opening_at(&p, on_north).distance(v(30.0, 120.0 + H)) < 1e-9);
    // And back.
    assert!(move_wall(&mut p, shared, -12.0 * east));
    let d = derive(&p);
    assert!(near(d.rooms[&a].area, 96.0 * 120.0) && near(d.rooms[&b].area, 96.0 * 120.0));
}

#[test]
fn a_wall_is_not_moved_through_a_room() {
    let (mut p, _, _, shared) = two_rooms();
    let before = p.clone();
    // 96" clear either side: moving it that far or more would close a room up.
    for by in [
        96.0 + T,
        -96.0 - T,
        150.0,
        -150.0,
        1e9,
        f64::NAN,
        f64::INFINITY,
    ] {
        assert!(!move_wall(&mut p, shared, by), "{by}");
        assert_eq!(p, before);
    }
    // To within half an inch of the next wall is still a room.
    assert!(move_wall(&mut p, shared, 95.5));
    check(&p).unwrap();
    assert!(!move_wall(&mut p, WallId(999), 1.0));
    // An outside wall moves out freely and in until the room would close.
    let (mut p, r) = one_room();
    let east = wall_where(&p, |q| near(q.x, 96.0 + H));
    let out = if ends(&p, east).unwrap().0.y < 0.0 {
        -1.0
    } else {
        1.0
    }; // runs north: left is west
    assert!(move_wall(&mut p, east, 24.0 * out));
    assert!(near(derive(&p).rooms[&r].area, 120.0 * 120.0));
    assert!(!move_wall(&mut p, east, -130.0 * out));
    assert!(move_wall(&mut p, east, -119.0 * out));
    assert!(near(derive(&p).rooms[&r].area, 1.0 * 120.0));
    check(&p).unwrap();
}

#[test]
fn moving_a_wall_over_a_seed_keeps_the_room() {
    let (mut p, a, b, shared) = two_rooms();
    p.rooms.get_mut(&a).unwrap().name = "Powder".into();
    p.rooms.get_mut(&b).unwrap().name = "Hall".into();
    assert!(near(p.rooms[&a].seed.x, 48.0));
    let dir = ends(&p, shared).map(|(x, y)| y - x).unwrap();
    let west = if dir.y > 0.0 { 1.0 } else { -1.0 };
    assert!(move_wall(&mut p, shared, 60.0 * west));
    check(&p).unwrap();
    let d = derive(&p);
    assert_eq!(p.rooms[&a].name, "Powder");
    assert_eq!(p.rooms[&b].name, "Hall");
    assert!(near(d.rooms[&a].area, 36.0 * 120.0) && near(d.rooms[&b].area, 156.0 * 120.0));
    assert!(p.rooms[&a].seed.x < 36.0, "the seed went back inside");
    assert_eq!(room_at(&d, v(10.0, 10.0)), Some(a));
}

#[test]
fn a_rooms_record_survives() {
    let (mut p, r) = one_room();
    {
        let room = p.rooms.get_mut(&r).unwrap();
        room.name = "Restroom".into();
        room.number = "104".into();
        room.ceiling = 96.0;
        room.walls.wainscot = Some(Band {
            height: 48.0,
            finish: "T-11".into(),
        });
        room.walls.field = "WC-4".into();
    }
    let west = wall_where(&p, |q| near(q.x, -H));
    let face = FaceId {
        wall: west,
        side: Side::Left,
    };
    let mut own = p.rooms[&r].walls.clone();
    own.field = "PT-9".into();
    p.rooms
        .get_mut(&r)
        .unwrap()
        .faces
        .insert(face_key(face), own.clone());
    let record = |p: &Project| {
        let room = &p.rooms[&r];
        (
            room.name.clone(),
            room.number.clone(),
            room.ceiling,
            room.walls.clone(),
        )
    };
    let was = record(&p);

    // Another room beside it, a wall across it, walls moved, the wall across taken away,
    // a wall drawn into it, the other room deleted.
    let other = add_room_rect(&mut p, v(96.0 + T, 0.0), v(200.0, 120.0)).unwrap();
    assert_eq!(record(&p), was);
    let across = add_walls(&mut p, &[v(-H, 90.0), v(96.0 + H, 90.0)], T);
    assert_eq!(across.len(), 1);
    assert_eq!(p.rooms.len(), 3);
    assert_eq!(record(&p), was);
    // The west wall was split: the piece that is new has the face's own finish too.
    let pieces: Vec<WallId> = p
        .walls
        .iter()
        .filter(|(_, w)| near(p.nodes[&w.a].at.x, -H) && near(p.nodes[&w.b].at.x, -H))
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert_eq!(
            p.rooms[&r].faces.get(&face_key(FaceId {
                wall: *piece,
                side: Side::Left
            })),
            Some(&own)
        );
    }
    assert!(move_wall(&mut p, across[0], 10.0));
    assert!(move_wall(&mut p, across[0], -25.0));
    assert_eq!(record(&p), was);
    let shared = wall_where(&p, |q| near(q.x, 96.0 + H) && q.y < 100.0);
    assert!(move_wall(&mut p, shared, 6.0));
    check(&p).unwrap();
    assert_eq!(record(&p), was);
    delete_wall(&mut p, across[0]);
    check(&p).unwrap();
    assert_eq!(record(&p), was);
    assert_eq!(p.rooms.len(), 2, "the part cut off is the room's again");
    add_walls(&mut p, &[v(30.0, -H), v(30.0, 50.0)], T);
    assert_eq!(record(&p), was);
    let node = *p
        .nodes
        .iter()
        .find(|(_, n)| n.at.distance(v(-H, -H)) < 1e-6)
        .unwrap()
        .0;
    assert!(move_node(&mut p, node, v(-20.0, -10.0)));
    check(&p).unwrap();
    assert_eq!(record(&p), was);
    delete(&mut p, &Ref::Room(other));
    check(&p).unwrap();
    assert_eq!(record(&p), was);
    assert_eq!(p.rooms.len(), 1);
    assert_eq!(
        p.rooms[&r].faces.len(),
        1,
        "one west wall again, with its own finish"
    );
    // Reconciling again changes nothing.
    let same = p.clone();
    reconcile_rooms(&mut p);
    assert_eq!(p, same);
}

#[test]
fn deleting_a_wall_between_rooms_makes_them_one() {
    let (mut p, a, b, shared) = two_rooms();
    delete_wall(&mut p, shared);
    check(&p).unwrap();
    assert_eq!(p.rooms.len(), 1);
    assert!(
        p.rooms.contains_key(&a) && !p.rooms.contains_key(&b),
        "the first keeps its record"
    );
    assert_eq!(
        (p.walls.len(), p.nodes.len()),
        (4, 4),
        "the walls it ended on are whole again"
    );
    assert!(near(derive(&p).rooms[&a].area, (192.0 + T) * 120.0));
    // An outside wall gone: no room, and what was on the wall goes too.
    let (mut p, _) = one_room();
    let east = wall_where(&p, |q| near(q.x, 96.0 + H));
    add_opening(&mut p, door(east, 60.0, 30.0)).unwrap();
    add_item(&mut p, thing(east, Side::Left, 20.0));
    delete(&mut p, &Ref::Wall(east));
    check(&p).unwrap();
    assert!(p.rooms.is_empty() && p.openings.is_empty() && p.items.is_empty());
    assert_eq!((p.walls.len(), p.nodes.len()), (3, 4));
    delete_wall(&mut p, WallId(999));
}

#[test]
fn a_wall_that_carries_on_moves_with_a_jog() {
    // The first room's north wall, after a room is put on top of half of it, is two pieces.
    let (mut p, a) = one_room();
    let c = add_room_rect(&mut p, v(0.0, 120.0 + T), v(48.0 - H, 200.0)).unwrap();
    let piece = wall_where(&p, |q| near(q.y, 120.0 + H) && q.x > 47.0);
    let up = if ends(&p, piece).map(|(x, y)| y.x > x.x).unwrap() {
        1.0
    } else {
        -1.0
    };
    assert!(move_wall(&mut p, piece, 20.0 * up));
    check(&p).unwrap();
    let d = derive(&p);
    assert_eq!(p.rooms.len(), 2);
    // The first room is now an L: 20" taller on its east part.
    assert_eq!(d.rooms[&a].polygon.len(), 6, "{:?}", d.rooms[&a].polygon);
    assert!(
        near(d.rooms[&a].area, 96.0 * 120.0 + (48.0 - H) * 20.0),
        "{}",
        d.rooms[&a].area
    );
    assert!(near(d.rooms[&c].area, (48.0 - H) * (80.0 - T)));
}

#[test]
fn moving_a_node() {
    let (mut p, r) = one_room();
    let north = wall_where(&p, |q| near(q.y, 120.0 + H));
    let corner = *p
        .nodes
        .iter()
        .find(|(_, n)| n.at.distance(v(96.0 + H, 120.0 + H)) < 1e-6)
        .unwrap()
        .0;
    let w = p.walls[&north].clone();
    // 20" from the corner being moved, along the north wall.
    let center = if w.a == corner { 20.0 } else { 96.0 + T - 20.0 };
    let o = add_opening(&mut p, door(north, center, 10.0)).unwrap();
    let from_west = opening_at(&p, o).x + H;
    assert!(move_node(&mut p, corner, v(96.0 + H + 30.0, 120.0 + H)));
    check(&p).unwrap();
    let area = derive(&p).rooms[&r].area;
    assert!(
        area > 96.0 * 120.0 + 1500.0 && area < 96.0 * 120.0 + 2000.0,
        "{area}"
    );
    assert!(
        near(opening_at(&p, o).x + H, from_west),
        "it keeps its distance from the end that stayed"
    );
    // Not through the room, not to nowhere, not a node that isn't there.
    let before = p.clone();
    assert!(!move_node(&mut p, corner, v(-50.0, -50.0)));
    assert!(!move_node(&mut p, corner, v(f64::NAN, 0.0)));
    assert!(!move_node(&mut p, NodeId(999), v(0.0, 0.0)));
    assert_eq!(p, before);
    // Onto the next corner: the wall between has gone, and the room is a triangle.
    assert!(move_node(&mut p, corner, v(96.0 + H, -H)));
    check(&p).unwrap();
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (3, 3, 1));
    assert!(p.rooms.contains_key(&r));
}

#[test]
fn openings_and_items_are_kept_on_their_wall() {
    let (mut p, _) = one_room();
    let south = wall_where(&p, |q| near(q.y, -H));
    let len = 96.0 + T;
    // Clear of the corners: between the faces of the walls at each end.
    assert!(near(clamp_to_wall(&p, south, 0.0, 36.0), T / 2.0 + 18.0));
    assert!(near(
        clamp_to_wall(&p, south, 500.0, 36.0),
        len - T / 2.0 - 18.0
    ));
    assert!(near(clamp_to_wall(&p, south, 50.0, 36.0), 50.0));
    assert!(
        near(clamp_to_wall(&p, south, 50.0, 500.0), len / 2.0),
        "too wide: centred"
    );
    assert!(near(clamp_to_wall(&p, south, f64::NAN, 36.0), len / 2.0));
    assert_eq!(clamp_to_wall(&p, WallId(999), 7.0, 1.0), 7.0);
    let o = add_opening(&mut p, door(south, -40.0, 36.0)).unwrap();
    assert!(near(p.openings[&o].center, H + 18.0));
    assert!(add_opening(&mut p, door(south, 50.0, 200.0)).is_none());
    assert!(add_opening(&mut p, door(south, 50.0, 0.0)).is_none());
    assert!(add_opening(&mut p, door(WallId(999), 50.0, 30.0)).is_none());
    let i = add_item(&mut p, thing(south, Side::Left, 1000.0));
    let Host::Wall { along, .. } = p.items[&i].host else {
        panic!()
    };
    assert!(near(along, len - H));
    // A wall is not made shorter than its door; down to the door it is, and the door stays on.
    let east = wall_where(&p, |q| near(q.x, 96.0 + H));
    let out = if ends(&p, east).unwrap().0.y < 0.0 {
        -1.0
    } else {
        1.0
    };
    let before = p.clone();
    assert!(!move_wall(&mut p, east, -70.0 * out));
    assert_eq!(p, before);
    assert!(move_wall(&mut p, east, -(60.0 + T) * out));
    check(&p).unwrap();
    assert!(near(
        ends(&p, south).map(|(a, b)| a.distance(b)).unwrap(),
        36.0
    ));
    assert!(
        near(p.openings[&o].center, 18.0),
        "{}",
        p.openings[&o].center
    );
    delete(&mut p, &Ref::Opening(o));
    delete(&mut p, &Ref::Item(i));
    assert!(p.openings.is_empty() && p.items.is_empty());
}

#[test]
fn deleting_other_things() {
    let (mut p, r) = one_room();
    p.rooms.get_mut(&r).unwrap().walls.wainscot = Some(Band {
        height: 48.0,
        finish: "T-1".into(),
    });
    p.rooms.get_mut(&r).unwrap().walls.cap = Some("TR-1".into());
    let d = derive(&p);
    let face = *d.room_of.keys().next().unwrap();
    delete(&mut p, &Ref::Band(face, "wainscot"));
    let own = &p.rooms[&r].faces[&face_key(face)];
    assert!(own.wainscot.is_none() && own.cap.is_none() && own.field == "PT-1");
    assert!(
        p.rooms[&r].walls.wainscot.is_some(),
        "the room's other walls keep theirs"
    );
    delete(&mut p, &Ref::Band(face, "field"));
    delete(&mut p, &Ref::Face(face));
    assert_eq!(p.walls.len(), 4);
    // A node between two walls in a line: they become one. A corner: its walls go.
    let mid = add_walls(&mut p, &[v(40.0, -H), v(40.0, -60.0)], T)[0];
    assert_eq!(p.walls.len(), 6);
    delete_wall(&mut p, mid);
    assert_eq!(p.walls.len(), 4);
    let corner = *p
        .nodes
        .iter()
        .find(|(_, n)| n.at.distance(v(-H, -H)) < 1e-6)
        .unwrap()
        .0;
    delete(&mut p, &Ref::Node(corner));
    check(&p).unwrap();
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (2, 3, 0));
}

#[derive(Clone, Debug)]
enum Op {
    Rect(i32, i32, i32, i32),
    Walls(Vec<(i32, i32)>, bool),
    Move(usize, f64),
    Nudge(usize, f64, f64),
    Delete(usize),
    Door(usize, f64, f64),
    Thing(usize, f64, bool),
}

fn op() -> impl Strategy<Value = Op> {
    let rect = (0..8i32, 0..8i32, 2..6i32, 2..6i32).prop_map(|(x, y, w, h)| Op::Rect(x, y, w, h));
    prop_oneof![
        3 => rect,
        2 => (prop::collection::vec((0..12i32, 0..12i32), 2..5), any::<bool>()).prop_map(|(pts, thick)| Op::Walls(pts, thick)),
        4 => (any::<usize>(), prop_oneof![-60.0..60.0f64, (-5..6i32).prop_map(|n| f64::from(n) * 12.0)]).prop_map(|(i, by)| Op::Move(i, by)),
        1 => (any::<usize>(), -30.0..30.0f64, -30.0..30.0f64).prop_map(|(i, x, y)| Op::Nudge(i, x, y)),
        2 => any::<usize>().prop_map(Op::Delete),
        1 => (any::<usize>(), 0.0..1.0f64, 12.0..40.0f64).prop_map(|(i, f, w)| Op::Door(i, f, w)),
        1 => (any::<usize>(), 0.0..1.0f64, any::<bool>()).prop_map(|(i, f, left)| Op::Thing(i, f, left)),
    ]
}

/// Rooms and walls on a 2' grid of centrelines, so that rooms share walls, cross and nest.
const GRID: f64 = 24.0;

fn apply(p: &mut Project, op: &Op) {
    let pick_wall = |p: &Project, i: usize| p.walls.keys().nth(i % p.walls.len().max(1)).copied();
    match op {
        Op::Rect(x, y, w, h) => {
            let lo = v(f64::from(*x) * GRID + H, f64::from(*y) * GRID + H);
            let hi = v(f64::from(x + w) * GRID - H, f64::from(y + h) * GRID - H);
            add_room_rect(p, lo, hi);
        }
        Op::Walls(pts, thick) => {
            let pts: Vec<DVec2> = pts
                .iter()
                .map(|(x, y)| v(f64::from(*x) * GRID, f64::from(*y) * GRID))
                .collect();
            add_walls(p, &pts, if *thick { 8.0 } else { T });
        }
        Op::Move(i, by) => {
            if let Some(w) = pick_wall(p, *i) {
                move_wall(p, w, *by);
            }
        }
        Op::Nudge(i, x, y) => {
            if let Some((&n, node)) = p.nodes.iter().nth(i % p.nodes.len().max(1)) {
                let to = node.at + v(*x, *y);
                move_node(p, n, to);
            }
        }
        Op::Delete(i) => {
            if let Some(w) = pick_wall(p, *i) {
                delete_wall(p, w);
            }
        }
        Op::Door(i, f, width) => {
            if let Some(w) = pick_wall(p, *i) {
                let len = ends(p, w).map_or(0.0, |(a, b)| a.distance(b));
                add_opening(p, door(w, len * f, *width));
            }
        }
        Op::Thing(i, f, left) => {
            if let Some(w) = pick_wall(p, *i) {
                let len = ends(p, w).map_or(0.0, |(a, b)| a.distance(b));
                add_item(
                    p,
                    thing(w, if *left { Side::Left } else { Side::Right }, len * f),
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    #[test]
    fn edits_keep_the_model_well_formed(
        rooms in prop::collection::vec((0..8i32, 0..8i32, 2..6i32, 2..6i32), 1..5),
        ops in prop::collection::vec(op(), 0..14),
    ) {
        let mut p = Project::default();
        for (x, y, w, h) in rooms {
            apply(&mut p, &Op::Rect(x, y, w, h));
            if let Err(e) = check(&p) {
                prop_assert!(false, "after a room: {e}");
            }
        }
        prop_assert!(!p.rooms.is_empty());
        for op in &ops {
            let names: Vec<(RoomId, String)> = p.rooms.iter().map(|(id, r)| (*id, r.name.clone())).collect();
            apply(&mut p, op);
            if let Err(e) = check(&p) {
                prop_assert!(false, "after {op:?}: {e}");
            }
            // Only taking a wall away loses a room; a room that stays keeps its name.
            for (id, name) in names {
                match p.rooms.get(&id) {
                    Some(r) => prop_assert_eq!(&r.name, &name),
                    None => prop_assert!(matches!(op, Op::Delete(_)), "{} lost by {:?}", id, op),
                }
            }
        }
    }

    /// Rooms in a row and a column, sharing walls: areas are exact, and stay so as walls move.
    #[test]
    fn rooms_in_a_row_share_walls(widths in prop::collection::vec(36.0..200.0f64, 1..6), depth in 40.0..200.0f64, moves in prop::collection::vec((any::<usize>(), -20.0..20.0f64), 0..6)) {
        let mut p = Project::default();
        let mut x = 0.0;
        let mut ids = Vec::new();
        for w in &widths {
            ids.push(add_room_rect(&mut p, v(x, 0.0), v(x + w, depth)).unwrap());
            x += w + T;
        }
        let n = widths.len();
        prop_assert_eq!(p.rooms.len(), n);
        prop_assert_eq!(p.walls.len(), 3 * n + 1);
        prop_assert_eq!(p.nodes.len(), 2 * n + 2);
        let d = derive(&p);
        for (id, w) in ids.iter().zip(&widths) {
            prop_assert!((d.rooms[id].area - w * depth).abs() < 1e-6);
        }
        let clear = |p: &Project| derive(p).rooms.values().map(|g| g.area).sum::<f64>();
        for (i, by) in moves {
            // The walls between rooms: moving one takes from one room what it gives the next.
            let between: Vec<WallId> = p.walls.iter().filter(|(_, w)| {
                let (a, b) = (p.nodes[&w.a].at, p.nodes[&w.b].at);
                (a.x - b.x).abs() < 1e-9 && a.x > 0.0 && a.x < x - T
            }).map(|(&id, _)| id).collect();
            if between.is_empty() { break; }
            let before = clear(&p);
            if move_wall(&mut p, between[i % between.len()], by) {
                prop_assert!((clear(&p) - before).abs() < 1e-6);
            }
            if let Err(e) = check(&p) {
                prop_assert!(false, "{e}");
            }
            prop_assert_eq!(p.rooms.len(), n);
        }
    }
}
