use glam::DVec2;

use super::*;
use crate::graph::{add_item, add_opening, add_room_rect, add_walls};
use crate::{Band, Head, Opening, OpeningKind, Project};

const T: f64 = 4.875;
const H: f64 = T / 2.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn near2(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-9
}

fn bbox(ring: &[DVec2]) -> (DVec2, DVec2) {
    ring.iter()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        })
}

/// The wall whose centreline has both ends where `on` says.
fn wall_where(p: &Project, on: impl Fn(DVec2) -> bool) -> WallId {
    let found: Vec<WallId> = p
        .walls
        .iter()
        .filter(|(_, w)| on(p.nodes[&w.a].at) && on(p.nodes[&w.b].at))
        .map(|(&id, _)| id)
        .collect();
    assert_eq!(found.len(), 1, "one wall wanted, found {found:?}");
    found[0]
}

fn door(wall: WallId, center: f64, width: f64) -> Opening {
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

fn one_room() -> (Project, RoomId) {
    let mut p = Project::default();
    let r = add_room_rect(&mut p, v(0.0, 0.0), v(96.0, 120.0)).unwrap();
    (p, r)
}

#[test]
fn one_room_8_by_10() {
    let (p, r) = one_room();
    assert_eq!((p.nodes.len(), p.walls.len(), p.rooms.len()), (4, 4, 1));
    assert_eq!(p.rooms[&r].name, "Room 1");
    assert_eq!(p.rooms[&r].walls.field, "PT-1");
    assert_eq!(p.rooms[&r].ceiling, 108.0);
    let d = derive(&p);
    let g = &d.rooms[&r];
    assert_eq!(g.polygon.len(), 4);
    assert_eq!(g.outline.len(), 4);
    let (lo, hi) = bbox(&g.polygon);
    // Inside dimensions exactly 96 x 120 between faces.
    assert!(
        near2(lo, v(0.0, 0.0)) && near2(hi, v(96.0, 120.0)),
        "{lo} {hi}"
    );
    assert!(near(g.area, 96.0 * 120.0));
    assert!(near2(g.centroid, v(48.0, 60.0)));
    assert!(signed_area(&g.polygon) > 0.0);
    for e in &g.outline {
        // The room is on the left of each edge, and the normal points into it.
        assert!(near2((e.to - e.from).normalize().perp(), e.inward));
        assert!(contains(g, (e.from + e.to) / 2.0 + e.inward));
        assert_eq!(d.room_of[&e.face], r);
    }
    assert_eq!(d.room_of.len(), 4, "the outside faces belong to no room");

    let views = elevations(&p, &d, r);
    assert_eq!(
        views.iter().map(|e| e.dir).collect::<Vec<_>>(),
        [90, 0, 270, 180],
        "north, east, south, west"
    );
    let widths: Vec<f64> = views.iter().map(|e| e.width).collect();
    for (w, want) in widths.iter().zip([96.0, 120.0, 96.0, 120.0]) {
        assert!(near(*w, want), "{widths:?}");
    }
    for (e, deep) in views.iter().zip([120.0, 96.0, 120.0, 96.0]) {
        assert_eq!(e.height, 108.0);
        assert!(near(e.depth, deep));
        assert_eq!(e.faces.len(), 1);
        let f = &e.faces[0];
        assert!(near(f.u0, 0.0) && near(f.u1, e.width) && near(f.depth, deep));
        assert!(f.edge.inward.dot(e.look) < -0.99);
        assert!(near2(e.right, v(e.look.y, -e.look.x)));
    }
    // Looking north: right is east, and the north-west inside corner is at u = 0, far away.
    let north = &views[0];
    assert_eq!((north.look, north.right), (DVec2::Y, DVec2::X));
    let (u, depth) = north.to_view(v(0.0, 120.0));
    assert!(near(u, 0.0) && near(depth, 120.0));
    assert!(near2(north.to_plan(96.0, 0.0), v(96.0, 0.0)));
    // Looking east, right is south.
    assert!(near2(views[1].to_plan(0.0, 96.0), v(96.0, 120.0)));
}

#[test]
fn elevation_by_direction() {
    let (p, r) = one_room();
    let d = derive(&p);
    assert_eq!(
        elevation(&p, &d, r, 90),
        elevations(&p, &d, r).into_iter().next()
    );
    assert_eq!(elevation(&p, &d, r, -90).unwrap().dir, 270);
    // No wall faces this way, but two are seen from it.
    let skew = elevation(&p, &d, r, 45).unwrap();
    assert_eq!(skew.faces.len(), 2);
    assert!(skew.faces.iter().all(|f| f.u0 < f.u1));
    for q in [v(10.0, 20.0), v(90.0, 3.0)] {
        let (u, depth) = skew.to_view(q);
        assert!(near2(skew.to_plan(u, depth), q));
        assert!(u > 0.0 && u < skew.width && depth > 0.0 && depth < skew.depth);
    }
    assert!(elevation(&p, &d, RoomId(999), 90).is_none());
}

#[test]
fn two_rooms_sharing_a_wall() {
    let (mut p, a) = one_room();
    let b = add_room_rect(&mut p, v(96.0 + T, 0.0), v(96.0 + T + 60.0, 120.0)).unwrap();
    assert_ne!(a, b);
    assert_eq!((p.nodes.len(), p.walls.len(), p.rooms.len()), (6, 7, 2));
    let d = derive(&p);
    assert!(near(d.rooms[&a].area, 96.0 * 120.0));
    assert!(near(d.rooms[&b].area, 60.0 * 120.0));
    let shared = wall_where(&p, |q| near(q.x, 96.0 + H));
    let (l, r) = (
        FaceId {
            wall: shared,
            side: Side::Left,
        },
        FaceId {
            wall: shared,
            side: Side::Right,
        },
    );
    let both = [d.room_of[&l], d.room_of[&r]];
    assert!(both.contains(&a) && both.contains(&b));
    // Each room sees its own face of the shared wall, at its own side.
    let g = &d.walls[&shared];
    assert!(
        near(g.left[0].x.min(g.right[0].x), 96.0) && near(g.left[0].x.max(g.right[0].x), 96.0 + T)
    );
    assert_eq!(room_at(&d, v(10.0, 10.0)), Some(a));
    assert_eq!(room_at(&d, v(120.0, 10.0)), Some(b));
    assert_eq!(room_at(&d, v(96.0 + H, 10.0)), None, "inside the wall");
    assert_eq!(room_at(&d, v(-50.0, 10.0)), None);
    // One piece of poché with two holes.
    assert_eq!(d.poche.len(), 1);
    assert_eq!(d.poche[0].len(), 3);
}

#[test]
fn l_shaped_room() {
    let mut p = Project::default();
    let pts = [
        v(0.0, 0.0),
        v(200.0, 0.0),
        v(200.0, 100.0),
        v(100.0, 100.0),
        v(100.0, 200.0),
        v(0.0, 200.0),
        v(0.0, 0.0),
    ];
    let walls = add_walls(&mut p, &pts, T);
    assert_eq!(walls.len(), 6);
    assert_eq!(p.rooms.len(), 1);
    let r = *p.rooms.keys().next().unwrap();
    let d = derive(&p);
    let g = &d.rooms[&r];
    assert_eq!(g.outline.len(), 6, "six edges");
    assert_eq!(g.polygon.len(), 6);
    assert!(is_simple(&g.polygon) && signed_area(&g.polygon) > 0.0);
    // The inside corner of the L is mitred to both faces.
    assert!(
        g.polygon.iter().any(|q| near2(*q, v(100.0 - H, 100.0 - H))),
        "{:?}",
        g.polygon
    );
    let (w, s) = (200.0 - T, 100.0 - T);
    assert!(near(g.area, w * s + s * 100.0));
    assert!(
        contains(g, p.rooms[&r].seed),
        "the seed is inside though the corner cuts in"
    );
    assert!(contains(g, interior_point(g)));

    let views = elevations(&p, &d, r);
    assert_eq!(
        views.iter().map(|e| e.dir).collect::<Vec<_>>(),
        [90, 0, 270, 180],
        "four elevations"
    );
    let north = &views[0];
    assert!(near(north.width, w) && near(north.depth, w));
    assert_eq!(north.faces.len(), 2);
    let (far, nearer) = (&north.faces[0], &north.faces[1]);
    assert!(far.depth > nearer.depth, "far to near");
    assert!(near(far.depth, 200.0 - T) && near(nearer.depth, 100.0 - T));
    assert!(near(far.u0, 0.0) && near(far.u1, 100.0 - T));
    assert!(near(nearer.u0, 100.0 - T) && near(nearer.u1, 200.0 - T));
    assert!(near(far.edge.from.y, 200.0 - H) && near(nearer.edge.from.y, 100.0 - H));
    // South sees one wall the whole width; east sees two.
    assert_eq!(views[2].faces.len(), 1);
    assert_eq!(views[1].faces.len(), 2);
    assert!(views.iter().flat_map(|e| &e.faces).all(|f| f.u0 < f.u1));
}

#[test]
fn peninsula_wall_runs_round_its_end() {
    let (mut p, r) = one_room();
    let stub = add_walls(&mut p, &[v(48.0, -H), v(48.0, 60.0)], T);
    assert_eq!(stub.len(), 1);
    assert_eq!((p.rooms.len(), p.walls.len(), p.nodes.len()), (1, 6, 6));
    let d = derive(&p);
    let g = &d.rooms[&r];
    assert!(is_simple(&g.polygon) && signed_area(&g.polygon) > 0.0);
    assert_eq!(g.polygon.len(), 8, "{:?}", g.polygon);
    for q in [
        v(48.0 + H, 0.0),
        v(48.0 + H, 60.0),
        v(48.0 - H, 60.0),
        v(48.0 - H, 0.0),
    ] {
        assert!(
            g.polygon.iter().any(|x| near2(*x, q)),
            "{q} missing from {:?}",
            g.polygon
        );
    }
    // Up one face, round the end, down the other, in that order going counter-clockwise.
    let at = |q: DVec2| g.polygon.iter().position(|x| near2(*x, q)).unwrap();
    assert_eq!((at(v(48.0 - H, 0.0)) + 1) % 8, at(v(48.0 - H, 60.0)));
    assert_eq!((at(v(48.0 - H, 60.0)) + 1) % 8, at(v(48.0 + H, 60.0)));
    assert_eq!((at(v(48.0 + H, 60.0)) + 1) % 8, at(v(48.0 + H, 0.0)));
    assert!(near(g.area, 96.0 * 120.0 - T * 60.0));
    // Both faces of the stub look into the room; its end is no face.
    assert_eq!(g.outline.len(), 7);
    assert_eq!(
        d.room_of[&FaceId {
            wall: stub[0],
            side: Side::Left
        }],
        r
    );
    assert_eq!(
        d.room_of[&FaceId {
            wall: stub[0],
            side: Side::Right
        }],
        r
    );
    // Its footprint butts the south wall's face and ends square.
    let (lo, hi) = bbox(&d.walls[&stub[0]].outline);
    assert!(
        near2(lo, v(48.0 - H, 0.0)) && near2(hi, v(48.0 + H, 60.0)),
        "{lo} {hi}"
    );
    assert_eq!(d.walls[&stub[0]].outline.len(), 4);
    // Looking east the stub's west face is nearer than the east wall.
    let east = elevation(&p, &d, r, 0).unwrap();
    assert_eq!(east.faces.len(), 2);
    assert!(near(east.faces[0].depth, 96.0) && near(east.faces[1].depth, 48.0 - H));
    assert!(
        near(east.faces[1].u0, 60.0) && near(east.faces[1].u1, 120.0),
        "{:?}",
        east.faces[1]
    );
    assert!(!contains(g, v(48.0, 30.0)) && contains(g, v(48.0, 90.0)));
}

#[test]
fn walls_of_different_thickness_mitre() {
    let mut p = Project::default();
    add_walls(&mut p, &[v(0.0, 0.0), v(100.0, 0.0)], 4.0);
    add_walls(&mut p, &[v(100.0, 0.0), v(100.0, 100.0)], 8.0);
    add_walls(&mut p, &[v(100.0, 100.0), v(0.0, 100.0)], 4.0);
    add_walls(&mut p, &[v(0.0, 100.0), v(0.0, 0.0)], 8.0);
    assert_eq!((p.walls.len(), p.nodes.len(), p.rooms.len()), (4, 4, 1));
    let d = derive(&p);
    let g = d.rooms.values().next().unwrap();
    let (lo, hi) = bbox(&g.polygon);
    assert!(near2(lo, v(4.0, 2.0)) && near2(hi, v(96.0, 98.0)));
    assert_eq!(g.polygon.len(), 4);
    // The poché's outside is mitred too.
    let (lo, hi) = bbox(&d.poche[0][0]);
    assert!(near2(lo, v(-4.0, -2.0)) && near2(hi, v(104.0, 102.0)));
    assert_eq!(d.poche[0][0].len(), 4);
    // A footprint is a trapezium between its mitres.
    let south = wall_where(&p, |q| near(q.y, 0.0));
    assert!(near(
        signed_area(&d.walls[&south].outline),
        (108.0 + 92.0) / 2.0 * 4.0
    ));
}

#[test]
fn walls_at_an_angle_mitre() {
    let mut p = Project::default();
    add_walls(
        &mut p,
        &[v(0.0, 0.0), v(100.0, 0.0), v(0.0, 100.0), v(0.0, 0.0)],
        4.0,
    );
    assert_eq!(p.rooms.len(), 1);
    let d = derive(&p);
    let (&r, g) = d.rooms.iter().next().unwrap();
    let k = 98.0 - 2.0 * 2f64.sqrt();
    assert_eq!(g.polygon.len(), 3);
    for q in [v(2.0, 2.0), v(k, 2.0), v(2.0, k)] {
        assert!(
            g.polygon.iter().any(|x| near2(*x, q)),
            "{q} missing from {:?}",
            g.polygon
        );
    }
    // Three walls, three ways of looking: the slanted wall is looked at up and to the right.
    let views = elevations(&p, &d, r);
    assert_eq!(
        views.iter().map(|e| e.dir).collect::<Vec<_>>(),
        [45, 270, 180]
    );
    let slant = &views[0];
    assert!(near(slant.look.x, slant.look.y), "square on to the wall");
    assert!(near(
        slant.faces[0].u1 - slant.faces[0].u0,
        (k - 2.0) * 2f64.sqrt()
    ));
    // The sharp corners outside are cut square, not run out to a point.
    let (lo, hi) = bbox(&d.poche[0][0]);
    assert!(
        hi.x < 100.0 + 4.0 * 2.0 + 1e-9
            && hi.y < 100.0 + 4.0 * 2.0 + 1e-9
            && lo.x > -2.1
            && lo.y > -2.1
    );
}

#[test]
fn poche_and_footprints() {
    let (mut p, _) = one_room();
    let d = derive(&p);
    assert_eq!(d.poche.len(), 1);
    assert_eq!(d.poche[0].len(), 2);
    assert!(
        near(
            signed_area(&d.poche[0][0]),
            (96.0 + 2.0 * T) * (120.0 + 2.0 * T)
        ),
        "outer ring counter-clockwise"
    );
    assert!(
        near(signed_area(&d.poche[0][1]), -96.0 * 120.0),
        "hole clockwise"
    );
    // The four footprints tile the poché exactly.
    let total: f64 = d.walls.values().map(|w| signed_area(&w.outline)).sum();
    assert!(near(
        total,
        (96.0 + 2.0 * T) * (120.0 + 2.0 * T) - 96.0 * 120.0
    ));
    for (id, w) in &d.walls {
        assert_eq!(w.outline.len(), 4, "{id}");
        assert!(near(w.length, w.a.distance(w.b)) && near2(w.a + w.dir * w.length, w.b));
        // Faces run the wall's way, the left one on its left.
        assert!(
            (w.left[1] - w.left[0]).dot(w.dir) > 0.0 && (w.right[1] - w.right[0]).dot(w.dir) > 0.0
        );
        assert!(
            near((w.left[0] - w.a).dot(w.dir.perp()), H)
                && near((w.right[1] - w.b).dot(w.dir.perp()), -H)
        );
    }
    // A wall standing by itself: a rectangle, square at both ends.
    add_walls(&mut p, &[v(300.0, 0.0), v(300.0, 50.0)], 6.0);
    let d = derive(&p);
    assert_eq!(d.poche.len(), 2);
    let alone = d.poche.iter().find(|rings| rings.len() == 1).unwrap();
    assert!(near(signed_area(&alone[0]), 300.0));
    let (lo, hi) = bbox(&alone[0]);
    assert!(near2(lo, v(297.0, 0.0)) && near2(hi, v(303.0, 50.0)));
}

#[test]
fn t_junction_footprints_butt() {
    let (mut p, _) = one_room();
    let stem = add_walls(&mut p, &[v(40.0, -H), v(40.0, 120.0 + H)], T);
    assert_eq!(stem.len(), 1);
    let d = derive(&p);
    // The stem stops at the faces of the walls it runs between.
    let (lo, hi) = bbox(&d.walls[&stem[0]].outline);
    assert!(near2(lo, v(40.0 - H, 0.0)) && near2(hi, v(40.0 + H, 120.0)));
    // The pieces of the walls it lands on are rectangles meeting square at the node.
    let total: f64 = d.walls.values().map(|w| signed_area(&w.outline)).sum();
    let poche: f64 = d.poche.iter().flatten().map(|ring| signed_area(ring)).sum();
    assert!(near(total, poche), "{total} {poche}");
    let east_piece = wall_where(&p, |q| near(q.y, -H) && q.x > 39.0);
    let (lo, hi) = bbox(&d.walls[&east_piece].outline);
    assert!(
        near2(lo, v(40.0, -T)) && near2(hi, v(96.0 + T, 0.0)),
        "it runs to the node, under the stem"
    );
    assert!(near(
        signed_area(&d.walls[&east_piece].outline),
        (56.0 + T + 56.0) / 2.0 * T
    ));
    // Its face in the room stops at the stem's face.
    let g = &d.walls[&east_piece];
    let xs = [g.left[0].x, g.left[1].x, g.right[0].x, g.right[1].x];
    assert!(
        xs.iter().any(|x| near(*x, 40.0 + H)) && xs.iter().any(|x| near(*x, 40.0)),
        "{xs:?}"
    );
    assert_eq!(d.rooms.len(), 2);
    let areas: f64 = d.rooms.values().map(|g| g.area).sum();
    assert!(near(areas, 96.0 * 120.0 - T * 120.0));
}

#[test]
fn a_room_inside_a_room_is_a_hole_in_it() {
    let mut p = Project::default();
    let outer = add_room_rect(&mut p, v(0.0, 0.0), v(240.0, 240.0)).unwrap();
    let inner = add_room_rect(&mut p, v(96.0, 96.0), v(144.0, 144.0)).unwrap();
    assert_ne!(outer, inner);
    assert_eq!(p.rooms[&outer].name, "Room 1");
    assert_eq!(p.rooms[&inner].name, "Room 2");
    let d = derive(&p);
    let g = &d.rooms[&outer];
    assert_eq!(g.holes.len(), 1);
    assert!(signed_area(&g.holes[0]) < 0.0);
    let side = 48.0 + 2.0 * T;
    assert!(near(g.area, 240.0 * 240.0 - side * side));
    assert_eq!(
        g.outline.len(),
        8,
        "the four outside faces of the inner room face the outer one"
    );
    assert_eq!(room_at(&d, v(120.0, 120.0)), Some(inner));
    assert_eq!(room_at(&d, v(10.0, 10.0)), Some(outer));
    assert_eq!(room_at(&d, v(96.0 - H, 120.0)), None);
    assert_eq!(d.poche.len(), 2);
    assert!(contains(g, p.rooms[&outer].seed));
    // Looking north in the outer room: its north wall, and nearer, the inner room's south side.
    let north = elevation(&p, &d, outer, 90).unwrap();
    assert_eq!(north.faces.len(), 2);
    assert!(near(north.faces[1].depth, 96.0 - T) && near(north.faces[1].u0, 96.0 - T));
}

#[test]
fn item_frame_for_both_sides_of_a_wall() {
    let (mut p, r) = one_room();
    let east = wall_where(&p, |q| near(q.x, 96.0 + H));
    let d = derive(&p);
    let g = d.walls[&east].clone();
    let inside = if d.room_of.get(&FaceId {
        wall: east,
        side: Side::Left,
    }) == Some(&r)
    {
        Side::Left
    } else {
        Side::Right
    };
    let along = (v(96.0 + H, 30.0) - g.a).dot(g.dir);
    let mut frames = Vec::new();
    for side in [inside, inside.other()] {
        let item = Item {
            kind: "mirror".into(),
            host: Host::Wall {
                face: FaceId { wall: east, side },
                along,
                z: 40.0,
            },
            sizes: Default::default(),
            code: String::new(),
            finish: None,
        };
        let id = add_item(&mut p, item);
        frames.push(item_frame(&p, &d, &p.items[&id]).unwrap());
    }
    // In the room: on the face at x = 96, out of the wall is west, and facing the wall (east)
    // right is south.
    assert!(near2(frames[0].origin, v(96.0, 30.0)), "{:?}", frames[0]);
    assert!(near2(frames[0].y, v(-1.0, 0.0)) && near2(frames[0].x, v(0.0, -1.0)));
    assert_eq!(frames[0].z, 40.0);
    // Outside: on the other face, out is east, right is north.
    assert!(near2(frames[1].origin, v(96.0 + T, 30.0)));
    assert!(near2(frames[1].y, v(1.0, 0.0)) && near2(frames[1].x, v(0.0, 1.0)));
    // The frame agrees with the elevation that looks at the face: x is the view's right.
    let view = elevation(&p, &d, r, 0).unwrap();
    assert!(near2(frames[0].x, view.right) && near2(frames[0].y, -view.look));
    // Standing free: at angle 0 the back is to the north; turned 90, to the west.
    let mut free = Item {
        kind: "chair".into(),
        host: Host::Floor {
            at: v(50.0, 50.0),
            angle: 0.0,
            z: 0.0,
        },
        sizes: Default::default(),
        code: String::new(),
        finish: None,
    };
    let f = item_frame(&p, &d, &free).unwrap();
    assert_eq!(
        (f.origin, f.x, f.y),
        (v(50.0, 50.0), v(1.0, 0.0), v(0.0, -1.0))
    );
    free.host = Host::Floor {
        at: v(50.0, 50.0),
        angle: 90.0,
        z: 0.0,
    };
    let f = item_frame(&p, &d, &free).unwrap();
    assert!(near2(f.x, v(0.0, 1.0)) && near2(f.y, v(1.0, 0.0)));
    // No wall, no frame.
    free.host = Host::Wall {
        face: FaceId {
            wall: WallId(999),
            side: Side::Left,
        },
        along: 0.0,
        z: 0.0,
    };
    assert!(item_frame(&p, &d, &free).is_none());
}

#[test]
fn opening_span_left_to_right_from_each_side() {
    let (mut p, r) = one_room();
    let north = wall_where(&p, |q| near(q.y, 120.0 + H));
    let d = derive(&p);
    let g = d.walls[&north].clone();
    let center = (v(48.0, 120.0 + H) - g.a).dot(g.dir);
    let id = add_opening(&mut p, door(north, center, 36.0)).unwrap();
    let o = &p.openings[&id];
    let inside = if d.room_of.get(&FaceId {
        wall: north,
        side: Side::Left,
    }) == Some(&r)
    {
        Side::Left
    } else {
        Side::Right
    };
    // From the room, looking north: west end first, on the inside face.
    let span = opening_span(&p, &d, o, inside).unwrap();
    assert!(
        near2(span[0], v(30.0, 120.0)) && near2(span[1], v(66.0, 120.0)),
        "{span:?}"
    );
    // From outside, looking south: east end first, on the outside face.
    let span = opening_span(&p, &d, o, inside.other()).unwrap();
    assert!(
        near2(span[0], v(66.0, 120.0 + T)) && near2(span[1], v(30.0, 120.0 + T)),
        "{span:?}"
    );
    // In the elevation of that wall it runs left to right.
    let view = elevation(&p, &d, r, 90).unwrap();
    let span = opening_span(&p, &d, o, inside).unwrap();
    assert!(view.to_view(span[0]).0 < view.to_view(span[1]).0);
    let mut lost = o.clone();
    lost.wall = WallId(999);
    assert!(opening_span(&p, &d, &lost, Side::Left).is_none());
}

#[test]
fn face_scheme_and_wall_height() {
    let (mut p, a) = one_room();
    let b = add_room_rect(&mut p, v(96.0 + T, 0.0), v(200.0, 120.0)).unwrap();
    p.rooms.get_mut(&b).unwrap().ceiling = 120.0;
    let shared = wall_where(&p, |q| near(q.x, 96.0 + H));
    let west = wall_where(&p, |q| near(q.x, -H));
    let d = derive(&p);
    assert_eq!(
        wall_height(&p, &d, shared),
        120.0,
        "the higher ceiling beside it"
    );
    assert_eq!(wall_height(&p, &d, west), 108.0);
    p.walls.get_mut(&west).unwrap().height = Some(42.0);
    assert_eq!(wall_height(&p, &d, west), 42.0);
    assert_eq!(wall_height(&p, &d, WallId(999)), 108.0);

    let face = [Side::Left, Side::Right]
        .map(|side| FaceId { wall: shared, side })
        .into_iter()
        .find(|f| d.room_of[f] == a)
        .unwrap();
    let (room, scheme) = face_scheme(&p, &d, face).unwrap();
    assert_eq!((room, scheme.field.as_str()), (a, "PT-1"));
    let mut tiled = p.rooms[&a].walls.clone();
    tiled.wainscot = Some(Band {
        height: 48.0,
        finish: "T-1".into(),
    });
    p.rooms
        .get_mut(&a)
        .unwrap()
        .faces
        .insert(crate::face_key(face), tiled.clone());
    assert_eq!(face_scheme(&p, &d, face).unwrap().1, &tiled);
    let other = FaceId {
        wall: shared,
        side: face.side.other(),
    };
    assert_eq!(face_scheme(&p, &d, other).unwrap().0, b);
    let outside = [Side::Left, Side::Right]
        .map(|side| FaceId { wall: west, side })
        .into_iter()
        .find(|f| !d.room_of.contains_key(f))
        .unwrap();
    assert!(face_scheme(&p, &d, outside).is_none());
}

#[test]
fn bad_models_do_not_panic() {
    let mut p = Project::default();
    p.nodes.insert(NodeId(1), crate::Node { at: v(0.0, 0.0) });
    p.nodes.insert(
        NodeId(2),
        crate::Node {
            at: v(f64::NAN, 0.0),
        },
    );
    p.nodes.insert(NodeId(3), crate::Node { at: v(0.0, 0.0) });
    for (id, a, b) in [(4, 1, 2), (5, 1, 3), (6, 1, 1), (7, 1, 9)] {
        p.walls.insert(
            WallId(id),
            crate::Wall {
                a: NodeId(a),
                b: NodeId(b),
                thickness: f64::NAN,
                height: None,
            },
        );
    }
    let d = derive(&p);
    assert!(d.walls.is_empty() && d.rooms.is_empty() && d.poche.is_empty());
    assert!(elevations(&p, &d, RoomId(1)).is_empty());
    assert_eq!(room_at(&d, v(0.0, 0.0)), None);
}
