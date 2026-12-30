//! The wall network and its edits. Every edit leaves the model well formed: no two nodes
//! within [`EPS`], no zero-length walls, no wall crossing another except at a shared node,
//! what is on a wall carried to the right piece when it is split or merged, and a room for
//! every enclosed area.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;

use crate::derive::{self, Topo};
use crate::{
    FaceId, Host, Item, ItemId, NodeId, Opening, OpeningId, Project, Ref, Room, RoomId, Side, Wall,
    WallId, WallScheme, face_key,
};

/// Nodes nearer than this are one node; a node this near a wall is on it.
pub const EPS: f64 = 0.01;
/// A rectangle narrower than this is no room.
const MIN_SIDE: f64 = 1.0;
/// A node slides along its other walls when a wall moves, unless they run this nearly along it.
const SLIDE: f64 = 0.2;

/// The wall faces round each room, as they were before an edit.
type Bounds = BTreeMap<RoomId, BTreeSet<FaceId>>;

fn at(p: &Project, n: NodeId) -> Option<DVec2> {
    p.nodes.get(&n).map(|n| n.at)
}

fn ends(p: &Project, w: WallId) -> Option<(DVec2, DVec2)> {
    let w = p.walls.get(&w)?;
    Some((at(p, w.a)?, at(p, w.b)?))
}

fn fresh_id(p: &mut Project) -> u32 {
    loop {
        let id = p.next_id();
        if !p.nodes.contains_key(&NodeId(id))
            && !p.walls.contains_key(&WallId(id))
            && !p.rooms.contains_key(&RoomId(id))
            && !p.openings.contains_key(&OpeningId(id))
            && !p.items.contains_key(&ItemId(id))
        {
            return id;
        }
    }
}

fn walls_at(p: &Project, n: NodeId) -> Vec<WallId> {
    p.walls
        .iter()
        .filter(|(_, w)| w.a == n || w.b == n)
        .map(|(&id, _)| id)
        .collect()
}

/// The node at a point: one already there, or a new one.
fn node_for(p: &mut Project, pt: DVec2) -> NodeId {
    let near = p
        .nodes
        .iter()
        .map(|(&id, n)| (n.at.distance(pt), id))
        .filter(|(d, _)| *d < EPS)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, id)) = near {
        return id;
    }
    let id = NodeId(fresh_id(p));
    p.nodes.insert(id, crate::Node { at: pt });
    id
}

fn new_wall(p: &mut Project, a: NodeId, b: NodeId, thickness: f64, height: Option<f64>) -> WallId {
    let id = WallId(fresh_id(p));
    p.walls.insert(
        id,
        Wall {
            a,
            b,
            thickness,
            height,
        },
    );
    id
}

fn thickness_or_default(p: &Project, t: f64) -> f64 {
    if t.is_finite() && t > 0.0 {
        t
    } else if p.settings.wall_thickness.is_finite() && p.settings.wall_thickness > 0.0 {
        p.settings.wall_thickness
    } else {
        4.875
    }
}

/// Move what is on `from` at places `keep` picks to `to`, each place mapped by `map`; `flip`
/// when `to` runs the other way (left and right change over).
fn rehost(
    p: &mut Project,
    from: WallId,
    to: WallId,
    keep: &dyn Fn(f64) -> bool,
    map: &dyn Fn(f64) -> f64,
    flip: bool,
) {
    for o in p.openings.values_mut() {
        if o.wall == from && keep(o.center) {
            o.wall = to;
            o.center = map(o.center);
            if flip {
                o.hinge_at_a = !o.hinge_at_a;
                o.swing = o.swing.other();
            }
        }
    }
    for i in p.items.values_mut() {
        if let Host::Wall { face, along, .. } = &mut i.host
            && face.wall == from
            && keep(*along)
        {
            face.wall = to;
            *along = map(*along);
            if flip {
                face.side = face.side.other();
            }
        }
    }
}

/// Give `to` the finishes `from`'s faces have of their own.
fn copy_overrides(p: &mut Project, from: WallId, to: WallId) {
    for room in p.rooms.values_mut() {
        for side in [Side::Left, Side::Right] {
            if let Some(s) = room
                .faces
                .get(&face_key(FaceId { wall: from, side }))
                .cloned()
            {
                room.faces.insert(face_key(FaceId { wall: to, side }), s);
            }
        }
    }
}

fn drop_overrides(p: &mut Project, wall: WallId) {
    for room in p.rooms.values_mut() {
        for side in [Side::Left, Side::Right] {
            room.faces.remove(&face_key(FaceId { wall, side }));
        }
    }
}

/// Take a wall out with everything on it.
fn remove_wall(p: &mut Project, wall: WallId) {
    p.walls.remove(&wall);
    p.openings.retain(|_, o| o.wall != wall);
    p.items
        .retain(|_, i| !matches!(&i.host, Host::Wall { face, .. } if face.wall == wall));
    drop_overrides(p, wall);
}

/// Split a wall at a node on it: the wall keeps the piece from its `a`, the rest is new and
/// takes what was on it.
fn split_wall(
    p: &mut Project,
    wall: WallId,
    m: NodeId,
    fresh: &mut BTreeSet<WallId>,
) -> Option<WallId> {
    let w = p.walls.get(&wall)?.clone();
    if m == w.a || m == w.b {
        return None;
    }
    let cut = at(p, w.a)?.distance(at(p, m)?);
    let id = new_wall(p, m, w.b, w.thickness, w.height);
    p.walls.get_mut(&wall)?.b = m;
    rehost(p, wall, id, &|c| c > cut, &|c| c - cut, false);
    copy_overrides(p, wall, id);
    if fresh.contains(&wall) {
        fresh.insert(id);
    }
    Some(id)
}

/// Make two walls that run straight through a node, and nothing else there, one wall again.
fn merge_at(p: &mut Project, node: NodeId) -> bool {
    let here = walls_at(p, node);
    let [keep, gone] = here[..] else { return false };
    let (Some(k), Some(g)) = (p.walls.get(&keep).cloned(), p.walls.get(&gone).cloned()) else {
        return false;
    };
    if (k.thickness - g.thickness).abs() > 1e-9 || k.height != g.height {
        return false;
    }
    let k_far = if k.a == node { k.b } else { k.a };
    let g_far = if g.a == node { g.b } else { g.a };
    if k_far == g_far || k_far == node || g_far == node {
        return false;
    }
    if p.walls
        .values()
        .any(|w| (w.a == k_far && w.b == g_far) || (w.a == g_far && w.b == k_far))
    {
        return false;
    }
    let (Some(v), Some(pk), Some(pg)) = (at(p, node), at(p, k_far), at(p, g_far)) else {
        return false;
    };
    let (dk, dg) = ((pk - v).normalize_or_zero(), (pg - v).normalize_or_zero());
    if dk.dot(dg) >= 0.0 || dk.perp_dot(dg).abs() > 1e-6 {
        return false;
    }
    let (lk, lg) = (pk.distance(v), pg.distance(v));
    if k.b == node {
        // keep: far → node, then gone carries on.
        if g.a == node {
            rehost(p, gone, keep, &|_| true, &|c| lk + c, false);
        } else {
            rehost(p, gone, keep, &|_| true, &|c| lk + lg - c, true);
        }
        if let Some(w) = p.walls.get_mut(&keep) {
            w.b = g_far;
        }
    } else {
        // keep: node → far; gone comes before it.
        rehost(p, keep, keep, &|_| true, &|c| c + lg, false);
        if g.b == node {
            rehost(p, gone, keep, &|_| true, &|c| c, false);
        } else {
            rehost(p, gone, keep, &|_| true, &|c| lg - c, true);
        }
        if let Some(w) = p.walls.get_mut(&keep) {
            w.a = g_far;
        }
    }
    p.walls.remove(&gone);
    drop_overrides(p, gone);
    p.nodes.remove(&node);
    true
}

fn merge_nodes(p: &mut Project) -> bool {
    let all: Vec<(NodeId, DVec2)> = p.nodes.iter().map(|(&id, n)| (id, n.at)).collect();
    let mut into: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    for i in 0..all.len() {
        if into.contains_key(&all[i].0) {
            continue;
        }
        for j in i + 1..all.len() {
            if !into.contains_key(&all[j].0) && all[i].1.distance(all[j].1) < EPS {
                into.insert(all[j].0, all[i].0);
            }
        }
    }
    for w in p.walls.values_mut() {
        if let Some(&n) = into.get(&w.a) {
            w.a = n;
        }
        if let Some(&n) = into.get(&w.b) {
            w.b = n;
        }
    }
    for n in into.keys() {
        p.nodes.remove(n);
    }
    !into.is_empty()
}

/// Drop walls with no length or no nodes, and all but one of walls between the same two
/// nodes (an old wall is kept before one in `fresh`; what was on the others moves to it).
fn drop_walls(p: &mut Project, fresh: &mut BTreeSet<WallId>) -> bool {
    let mut changed = false;
    let bad: Vec<WallId> = p
        .walls
        .iter()
        .filter(|(_, w)| {
            w.a == w.b
                || at(p, w.a).is_none_or(|v| !v.is_finite())
                || at(p, w.b).is_none_or(|v| !v.is_finite())
        })
        .map(|(&id, _)| id)
        .collect();
    for id in bad {
        remove_wall(p, id);
        fresh.remove(&id);
        changed = true;
    }
    let mut seen: BTreeMap<(NodeId, NodeId), WallId> = BTreeMap::new();
    let ids: Vec<WallId> = p.walls.keys().copied().collect();
    for id in ids {
        let Some(w) = p.walls.get(&id).cloned() else {
            continue;
        };
        let key = (w.a.min(w.b), w.a.max(w.b));
        let Some(&first) = seen.get(&key) else {
            seen.insert(key, id);
            continue;
        };
        let (keep, gone) = if fresh.contains(&first) && !fresh.contains(&id) {
            (id, first)
        } else {
            (first, id)
        };
        let flip = p
            .walls
            .get(&keep)
            .is_some_and(|k| p.walls.get(&gone).is_some_and(|g| k.a != g.a));
        let len = ends(p, keep).map_or(0.0, |(a, b)| a.distance(b));
        if flip {
            rehost(p, gone, keep, &|_| true, &|c| len - c, true);
        } else {
            rehost(p, gone, keep, &|_| true, &|c| c, false);
        }
        p.walls.remove(&gone);
        drop_overrides(p, gone);
        if fresh.remove(&gone) {
            fresh.insert(keep);
        }
        seen.insert(key, keep);
        changed = true;
    }
    changed
}

/// Split every wall at a node lying on it (the node is put exactly on the wall's line).
fn split_at_nodes(p: &mut Project, fresh: &mut BTreeSet<WallId>) -> bool {
    let mut changed = false;
    let ids: Vec<WallId> = p.walls.keys().copied().collect();
    for id in ids {
        let Some(w) = p.walls.get(&id).cloned() else {
            continue;
        };
        let Some((a, b)) = ends(p, id) else { continue };
        let len = a.distance(b);
        if len < EPS {
            continue;
        }
        let dir = (b - a) / len;
        let mut best: Option<(f64, NodeId)> = None;
        for (&n, node) in &p.nodes {
            if n == w.a || n == w.b {
                continue;
            }
            let v = node.at - a;
            let s = v.dot(dir);
            if s > EPS
                && s < len - EPS
                && dir.perp_dot(v).abs() <= EPS
                && best.is_none_or(|(t, _)| s < t)
            {
                best = Some((s, n));
            }
        }
        if let Some((s, n)) = best {
            if let Some(node) = p.nodes.get_mut(&n) {
                node.at = a + dir * s;
            }
            changed |= split_wall(p, id, n, fresh).is_some();
        }
    }
    changed
}

fn crossing(a1: DVec2, b1: DVec2, a2: DVec2, b2: DVec2) -> Option<DVec2> {
    let (r, s) = (b1 - a1, b2 - a2);
    let den = r.perp_dot(s);
    if den.abs() <= 1e-12 * r.length() * s.length() {
        return None;
    }
    let t = (a2 - a1).perp_dot(s) / den;
    let u = (a2 - a1).perp_dot(r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a1 + r * t)
}

/// Split walls that cross where they cross.
fn split_crossings(p: &mut Project, fresh: &mut BTreeSet<WallId>) -> bool {
    let mut changed = false;
    let ids: Vec<WallId> = p.walls.keys().copied().collect();
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            let (Some(w1), Some(w2)) = (p.walls.get(&ids[i]), p.walls.get(&ids[j])) else {
                continue;
            };
            if w1.a == w2.a || w1.a == w2.b || w1.b == w2.a || w1.b == w2.b {
                continue;
            }
            let (Some((a1, b1)), Some((a2, b2))) = (ends(p, ids[i]), ends(p, ids[j])) else {
                continue;
            };
            // A quick miss: most pairs are nowhere near each other.
            if a1.max(b1).cmplt(a2.min(b2)).any() || a2.max(b2).cmplt(a1.min(b1)).any() {
                continue;
            }
            let Some(x) = crossing(a1, b1, a2, b2) else {
                continue;
            };
            let m = node_for(p, x);
            let one = split_wall(p, ids[i], m, fresh).is_some();
            let two = split_wall(p, ids[j], m, fresh).is_some();
            changed |= one || two;
        }
    }
    changed
}

/// Keep what is on walls on them, and drop what is on walls that are gone.
fn clamp_hosted(p: &mut Project) {
    let gone = |p: &Project, w: WallId| ends(p, w).is_none();
    let lost: Vec<OpeningId> = p
        .openings
        .iter()
        .filter(|(_, o)| gone(p, o.wall))
        .map(|(&id, _)| id)
        .collect();
    for id in lost {
        p.openings.remove(&id);
    }
    let lost: Vec<ItemId> = p
        .items
        .iter()
        .filter(|(_, i)| matches!(&i.host, Host::Wall { face, .. } if gone(p, face.wall)))
        .map(|(&id, _)| id)
        .collect();
    for id in lost {
        p.items.remove(&id);
    }
    let moves: Vec<(OpeningId, f64)> = p
        .openings
        .iter()
        .map(|(&id, o)| (id, clamp_to_wall(p, o.wall, o.center, o.width)))
        .collect();
    for (id, c) in moves {
        if let Some(o) = p.openings.get_mut(&id) {
            o.center = c;
        }
    }
    let moves: Vec<(ItemId, f64)> = p
        .items
        .iter()
        .filter_map(|(&id, i)| match &i.host {
            Host::Wall { face, along, .. } => Some((id, clamp_to_wall(p, face.wall, *along, 0.0))),
            Host::Floor { .. } => None,
        })
        .collect();
    for (id, c) in moves {
        if let Some(Host::Wall { along, .. }) = p.items.get_mut(&id).map(|i| &mut i.host) {
            *along = c;
        }
    }
}

/// The openings wider than the wall they are in.
fn squeezed(p: &Project) -> Vec<OpeningId> {
    p.openings
        .iter()
        .filter(|(_, o)| ends(p, o.wall).is_some_and(|(a, b)| o.width > a.distance(b) + 1e-9))
        .map(|(&id, _)| id)
        .collect()
}

/// Make the walls well formed again after nodes or walls were added or moved. `fresh` names
/// walls just made: it follows them as they are split, and where one lies along an old wall
/// the old wall takes its place (in the model and in `fresh`).
fn heal(p: &mut Project, fresh: &mut BTreeSet<WallId>) {
    for _ in 0..1000 {
        let mut changed = merge_nodes(p);
        changed |= drop_walls(p, fresh);
        changed |= split_at_nodes(p, fresh);
        if !changed {
            changed = split_crossings(p, fresh);
        }
        if !changed {
            break;
        }
    }
    let used: BTreeSet<NodeId> = p.walls.values().flat_map(|w| [w.a, w.b]).collect();
    p.nodes.retain(|id, _| used.contains(id));
    fresh.retain(|w| p.walls.contains_key(w));
    clamp_hosted(p);
}

/// Which wall faces each room has round it now.
fn bounds(p: &Project) -> (Bounds, Topo) {
    let topo = derive::topology(p);
    let mut rooms = Bounds::new();
    let mut claimed = vec![false; topo.faces.len()];
    for (&id, room) in &p.rooms {
        if let Some(i) = topo.locate(room.seed)
            && !claimed[i]
        {
            claimed[i] = true;
            rooms.insert(id, topo.faces[i].sides.iter().copied().collect());
        }
    }
    (rooms, topo)
}

fn plain_room(p: &Project, seed: DVec2) -> Room {
    let n = (1..)
        .find(|n| !p.rooms.values().any(|r| r.name == format!("Room {n}")))
        .unwrap_or(1);
    Room {
        name: format!("Room {n}"),
        number: String::new(),
        seed,
        ceiling: p.settings.ceiling,
        floor_finish: None,
        ceiling_finish: None,
        walls: WallScheme {
            base: None,
            wainscot: None,
            cap: None,
            field: "PT-1".into(),
            crown: None,
        },
        faces: BTreeMap::new(),
    }
}

/// [`reconcile_rooms`], knowing which faces each room had before the edit: a room whose seed
/// a wall moved over, or that a new wall cut its seed out of, goes to the area that still has
/// its walls.
fn reconcile_with(p: &mut Project, before: Option<&Bounds>) {
    let topo = derive::topology(p);
    // (seed inside and its own walls round it, walls in common, seed inside, room, face)
    let mut wants: Vec<(bool, usize, bool, RoomId, usize)> = Vec::new();
    for (&id, room) in &p.rooms {
        let seed_face = topo.locate(room.seed);
        let old = before.and_then(|b| b.get(&id));
        for (i, f) in topo.faces.iter().enumerate() {
            if !f.ok {
                continue;
            }
            let common = old.map_or(0, |o| f.sides.iter().filter(|s| o.contains(s)).count());
            let seeded = seed_face == Some(i);
            if common > 0 || seeded {
                // Rooms still round their seeds come first, the oldest first; then rooms looking
                // for the area with most of their walls.
                let own = seeded && (common > 0 || old.is_none());
                wants.push((own, if own { 0 } else { common }, seeded, id, i));
            }
        }
    }
    wants.sort_by(|x, y| {
        (y.0, y.1, y.2)
            .cmp(&(x.0, x.1, x.2))
            .then(x.3.cmp(&y.3))
            .then(x.4.cmp(&y.4))
    });
    let mut room_of_face: Vec<Option<RoomId>> = vec![None; topo.faces.len()];
    let mut face_of_room: BTreeMap<RoomId, usize> = BTreeMap::new();
    for (_, _, _, id, i) in wants {
        if room_of_face[i].is_none() && !face_of_room.contains_key(&id) {
            room_of_face[i] = Some(id);
            face_of_room.insert(id, i);
        }
    }
    p.rooms.retain(|id, _| face_of_room.contains_key(id));
    for (id, &i) in &face_of_room {
        let g = &topo.faces[i].geom;
        if let Some(room) = p.rooms.get_mut(id)
            && !(derive::contains(g, room.seed) && topo.locate(room.seed) == Some(i))
        {
            room.seed = derive::interior_point(g);
        }
    }
    for (i, f) in topo.faces.iter().enumerate() {
        if f.ok && room_of_face[i].is_none() {
            let room = plain_room(p, derive::interior_point(&f.geom));
            let id = RoomId(fresh_id(p));
            p.rooms.insert(id, room);
        }
    }
}

/// Give every enclosed area a room and drop rooms whose area is gone: a room keeps its record
/// while its seed is inside an area (the seed is moved inside if a wall moved over it and one
/// area is clearly its own); a new area gets a room named "Room n" with the settings' ceiling
/// and a plain scheme (field "PT-1"). Called by every edit above.
pub fn reconcile_rooms(p: &mut Project) {
    reconcile_with(p, None);
}

fn kept_rooms(before: &Project, after: &Project) -> bool {
    before.rooms.keys().all(|id| after.rooms.contains_key(id))
}

/// Lay walls along `points` without yet joining them to what they meet.
fn lay(p: &mut Project, points: &[DVec2], thickness: f64, fresh: &mut BTreeSet<WallId>) {
    let mut last: Option<NodeId> = None;
    for &pt in points {
        if !pt.is_finite() {
            last = None;
            continue;
        }
        let n = node_for(p, pt);
        if let Some(m) = last
            && m != n
            && !p
                .walls
                .values()
                .any(|w| (w.a == m && w.b == n) || (w.a == n && w.b == m))
        {
            fresh.insert(new_wall(p, m, n, thickness, None));
        } else if let Some(m) = last
            && m != n
        {
            // Already a wall there: it is the wall along this stretch.
            fresh.extend(
                p.walls
                    .iter()
                    .filter(|(_, w)| (w.a == m && w.b == n) || (w.a == n && w.b == m))
                    .map(|(&id, _)| id),
            );
        }
        last = Some(n);
    }
}

/// The walls of `fresh` in the order they come along `points`.
fn in_order(p: &Project, fresh: &BTreeSet<WallId>, points: &[DVec2]) -> Vec<WallId> {
    let mut keyed: Vec<(usize, f64, WallId)> = Vec::new();
    for &id in fresh {
        let Some((a, b)) = ends(p, id) else { continue };
        let mid = (a + b) / 2.0;
        let mut best = (f64::INFINITY, 0, 0.0);
        for (i, pair) in points.windows(2).enumerate() {
            let v = pair[1] - pair[0];
            let l2 = v.length_squared();
            if l2.is_nan() || l2 <= 0.0 {
                continue;
            }
            let t = ((mid - pair[0]).dot(v) / l2).clamp(0.0, 1.0);
            let d = mid.distance(pair[0] + v * t);
            if d < best.0 {
                best = (d, i, t);
            }
        }
        keyed.push((best.1, best.2, id));
    }
    keyed.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(x.2.cmp(&y.2)));
    keyed.into_iter().map(|k| k.2).collect()
}

/// Where a run of walls that stops at `end`, coming from `from`, meets the centreline of a
/// wall it stops inside the thickness of (on its face, say, where one is drawn to): the run
/// is carried on, or cut back, to there. None if it stops clear of every wall or on a
/// centreline already.
fn onto_centreline(p: &Project, from: DVec2, end: DVec2) -> Option<DVec2> {
    let run = end - from;
    let reach = run.length();
    if !reach.is_finite() || reach < EPS {
        return None;
    }
    let d = run / reach;
    let mut best: Option<(f64, DVec2)> = None;
    for (&id, w) in &p.walls {
        let Some((a, b)) = ends(p, id) else { continue };
        let len = a.distance(b);
        if len < EPS || !w.thickness.is_finite() {
            continue;
        }
        let dir = (b - a) / len;
        let (along, off) = ((end - a).dot(dir), dir.perp_dot(end - a));
        // Inside the wall's thickness, and coming at it rather than along it.
        let sin = d.perp_dot(dir);
        if off.abs() > w.thickness / 2.0 + EPS
            || along < -EPS
            || along > len + EPS
            || sin.abs() < SLIDE
        {
            continue;
        }
        if off.abs() < EPS {
            return None;
        }
        // end + d t on the centreline.
        let t = (a - end).perp_dot(dir) / sin;
        let x = end + d * t;
        let s = (x - a).dot(dir);
        if t > -reach + EPS
            && s > -EPS
            && s < len + EPS
            && best.is_none_or(|(u, _)| t.abs() < u.abs())
        {
            best = Some((t, a + dir * s.clamp(0.0, len)));
        }
    }
    best.map(|b| b.1)
}

/// Walls along `points` (centrelines), joined to what they meet: split where they cross or
/// land on a wall, and sharing walls already along them. A run that stops inside a wall's
/// thickness (on its face) is taken to its centreline, so it joins it. Returns them, in
/// order. Nothing is added (and nothing returned) if a room there now would be left with no
/// floor.
pub fn add_walls(p: &mut Project, points: &[DVec2], thickness: f64) -> Vec<WallId> {
    let mut joined = points.to_vec();
    let n = joined.len();
    if n >= 2 && points[0].distance(points[n - 1]) > EPS {
        if let Some(x) = onto_centreline(p, points[1], points[0]) {
            joined[0] = x;
        }
        if let Some(x) = onto_centreline(p, points[n - 2], points[n - 1]) {
            joined[n - 1] = x;
        }
    }
    let points = &joined[..];
    let (before, _) = bounds(p);
    let mut q = p.clone();
    let mut fresh = BTreeSet::new();
    let t = thickness_or_default(p, thickness);
    lay(&mut q, points, t, &mut fresh);
    if fresh.is_empty() {
        return Vec::new();
    }
    heal(&mut q, &mut fresh);
    // A wall built through a doorway leaves no room for the door.
    for id in squeezed(&q) {
        q.openings.remove(&id);
    }
    reconcile_with(&mut q, Some(&before));
    if !kept_rooms(p, &q) {
        return Vec::new();
    }
    *p = q;
    in_order(p, &fresh, points)
}

/// The centreline of a wall already standing with its face along one side of a rectangle:
/// `across` is the face's x (if `upright`) or y, the room lying to the `sign` side of the
/// wall... the wall is on the other, and `lo..hi` the side's extent.
fn wall_behind(
    p: &Project,
    upright: bool,
    across: f64,
    sign: f64,
    lo: f64,
    hi: f64,
) -> Option<f64> {
    let pick = |v: DVec2| if upright { (v.x, v.y) } else { (v.y, v.x) };
    for (&id, w) in &p.walls {
        let Some((a, b)) = ends(p, id) else { continue };
        let ((ca, sa), (cb, sb)) = (pick(a), pick(b));
        if (ca - cb).abs() > EPS {
            continue;
        }
        let centre = (ca + cb) / 2.0;
        let face = centre + sign * w.thickness / 2.0;
        if (face - across).abs() < EPS && sa.max(sb).min(hi) - sa.min(sb).max(lo) > EPS {
            return Some(centre);
        }
    }
    None
}

/// A room of walls round the rectangle from `a` to `b` (its inside faces there). Walls that
/// would lie along existing ones share them. Returns the room made; None, and nothing done,
/// if the rectangle is too small or a room there now would be left with no floor.
pub fn add_room_rect(p: &mut Project, a: DVec2, b: DVec2) -> Option<RoomId> {
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    let (lo, hi) = (a.min(b), a.max(b));
    if hi.x - lo.x < MIN_SIDE || hi.y - lo.y < MIN_SIDE {
        return None;
    }
    let t = thickness_or_default(p, f64::NAN);
    let h = t / 2.0;
    let x0 = wall_behind(p, true, lo.x, 1.0, lo.y, hi.y).unwrap_or(lo.x - h);
    let x1 = wall_behind(p, true, hi.x, -1.0, lo.y, hi.y).unwrap_or(hi.x + h);
    let y0 = wall_behind(p, false, lo.y, 1.0, lo.x, hi.x).unwrap_or(lo.y - h);
    let y1 = wall_behind(p, false, hi.y, -1.0, lo.x, hi.x).unwrap_or(hi.y + h);
    let ring = [
        DVec2::new(x0, y0),
        DVec2::new(x1, y0),
        DVec2::new(x1, y1),
        DVec2::new(x0, y1),
        DVec2::new(x0, y0),
    ];

    let (before, _) = bounds(p);
    let mut q = p.clone();
    let mut fresh = BTreeSet::new();
    lay(&mut q, &ring, t, &mut fresh);
    heal(&mut q, &mut fresh);
    for id in squeezed(&q) {
        q.openings.remove(&id);
    }
    reconcile_with(&mut q, Some(&before));
    if !kept_rooms(p, &q) {
        return None;
    }
    let room = derive::room_at(&derive::derive(&q), (lo + hi) / 2.0)?;
    *p = q;
    Some(room)
}

/// The other walls at an end of a wall being moved: each with its far node's place and its
/// direction away from the end.
type Neighbours = Vec<(WallId, DVec2, DVec2)>;

fn neighbours(p: &Project, wall: WallId, node: NodeId) -> Neighbours {
    let Some(v) = at(p, node) else {
        return Vec::new();
    };
    walls_at(p, node)
        .into_iter()
        .filter(|&id| id != wall)
        .filter_map(|id| {
            let o = p.walls.get(&id)?;
            let far = at(p, if o.a == node { o.b } else { o.a })?;
            Some((id, far, (far - v).normalize_or_zero()))
        })
        .collect()
}

/// The line an end of a moving wall slides along: its neighbours' direction, if they all run
/// one way (a corner, or the stem of a T) and not too nearly along the wall itself.
fn slide(others: &Neighbours, normal: DVec2) -> Option<DVec2> {
    let d0 = others.first()?.2;
    (d0.dot(normal).abs() > SLIDE
        && others
            .iter()
            .all(|o| o.2.perp_dot(d0).abs() < 1e-6 && o.2 != DVec2::ZERO))
    .then_some(d0)
}

/// How far a wall can move the way of `by` before a neighbour it slides along is used up
/// (the wall has then reached that neighbour's far end): None if it never is.
fn first_stop(p: &Project, wall: WallId, by: f64) -> Option<f64> {
    let w = p.walls.get(&wall)?;
    let (a, b) = ends(p, wall)?;
    let normal = (b - a).normalize_or_zero().perp();
    let mut stop: Option<f64> = None;
    for node in [w.a, w.b] {
        let others = neighbours(p, wall, node);
        let Some(d0) = slide(&others, normal) else {
            continue;
        };
        let v = at(p, node)?;
        for (_, far, dir) in &others {
            // Moving by `s` takes the end `s / (d0 · normal)` along d0.
            let s = far.distance(v) * d0.dot(normal) / d0.dot(*dir);
            if s * by > 0.0 && stop.is_none_or(|t: f64| s.abs() < t.abs()) {
                stop = Some(s);
            }
        }
    }
    stop
}

/// One move of a wall, no further than the first neighbour used up (see [`first_stop`]).
fn move_wall_once(p: &Project, wall: WallId, by: f64) -> Option<Project> {
    let (w, (a, b)) = (p.walls.get(&wall)?.clone(), ends(p, wall)?);
    let len = a.distance(b);
    if len < EPS {
        return None;
    }
    let dir = (b - a) / len;
    let normal = dir.perp();
    let (before, _) = bounds(p);
    let mut q = p.clone();
    let mut fresh = BTreeSet::new();
    let mut a_along = 0.0;
    for (node, is_a) in [(w.a, true), (w.b, false)] {
        let v = at(&q, node)?;
        let others = neighbours(&q, wall, node);
        if others.is_empty() {
            if let Some(n) = q.nodes.get_mut(&node) {
                n.at = v + normal * by;
            }
        } else if let Some(d0) = slide(&others, normal) {
            let mut to = v + d0 * (by / d0.dot(normal));
            for (_, far, d) in &others {
                // A neighbour may shorten, or be used up exactly, but not turn round.
                let left = (*far - to).dot(*d);
                if left < -EPS {
                    return None;
                }
                if left < EPS {
                    to = *far;
                }
            }
            let delta = to - v;
            for (id, _, d) in &others {
                // What is on it stays where it is in the room.
                if q.walls.get(id).is_some_and(|o| o.a == node) {
                    let shift = delta.dot(*d);
                    rehost(&mut q, *id, *id, &|_| true, &|c| c - shift, false);
                }
            }
            if let Some(n) = q.nodes.get_mut(&node) {
                n.at = to;
            }
            if is_a {
                a_along = delta.dot(dir);
            }
        } else {
            let to = node_for(&mut q, v + normal * by);
            if to == node {
                continue;
            }
            if let Some(m) = q.walls.get_mut(&wall) {
                if is_a {
                    m.a = to;
                } else {
                    m.b = to;
                }
            }
            fresh.insert(new_wall(&mut q, node, to, w.thickness, w.height));
        }
    }
    let (na, nb) = ends(&q, wall)?;
    if q.walls.get(&wall).is_none_or(|m| m.a == m.b) || (nb - na).dot(dir) < EPS {
        return None;
    }
    if a_along != 0.0 {
        rehost(&mut q, wall, wall, &|_| true, &|c| c - a_along, false);
    }
    heal(&mut q, &mut fresh);
    // A wall is not made shorter than a door in it.
    if !squeezed(&q).is_empty() {
        return None;
    }
    reconcile_with(&mut q, Some(&before));
    kept_rooms(p, &q).then_some(q)
}

/// Move a wall square to itself by `by` inches (positive: to its left). Its neighbours stretch
/// (an end where the wall carries straight on, or meets walls going several ways, is joined
/// back with a short new wall; a short wall like that is taken up again when the wall is
/// moved back over it, and made the other way if it goes on past). What is on it goes with
/// it. Refused (false) if a room would close up, or a wall would be shorter than a door in it.
pub fn move_wall(p: &mut Project, wall: WallId, by: f64) -> bool {
    if !by.is_finite() || ends(p, wall).is_none_or(|(a, b)| a.distance(b) < EPS) {
        return false;
    }
    if by == 0.0 {
        return true;
    }
    let mut q = p.clone();
    let mut rest = by;
    // Each stop uses up a wall, so there are few; the count is only a guard.
    for _ in 0..16 {
        let step = match first_stop(&q, wall, rest) {
            Some(stop) if stop.abs() < rest.abs() + EPS => stop,
            _ => rest,
        };
        let Some(next) = move_wall_once(&q, wall, step) else {
            return false;
        };
        q = next;
        rest -= step;
        if rest.abs() < EPS {
            *p = q;
            return true;
        }
        if !q.walls.contains_key(&wall) {
            return false;
        }
    }
    false
}

/// Move a node; the walls at it turn and stretch (what is on them keeps its distance from
/// their other ends). Refused (false) if a room would close up or turn inside out, or a wall
/// would be shorter than a door in it.
pub fn move_node(p: &mut Project, node: NodeId, to: DVec2) -> bool {
    if !to.is_finite() {
        return false;
    }
    let Some(from) = at(p, node) else {
        return false;
    };
    let (before, topo) = bounds(p);
    let mut q = p.clone();
    for id in walls_at(&q, node) {
        let Some(w) = q.walls.get(&id).cloned() else {
            continue;
        };
        if w.a != node {
            continue;
        }
        let Some(far) = at(&q, w.b) else { continue };
        let grow = far.distance(to) - far.distance(from);
        rehost(&mut q, id, id, &|_| true, &|c| c + grow, false);
    }
    if let Some(n) = q.nodes.get_mut(&node) {
        n.at = to;
    }
    // No area the walls enclosed may turn inside out.
    for f in &topo.faces {
        if !f.nodes.contains(&node) {
            continue;
        }
        let ring: Vec<DVec2> = f.nodes.iter().filter_map(|&n| at(&q, n)).collect();
        if derive::signed_area(&ring) <= 1e-9 {
            return false;
        }
    }
    let mut fresh = BTreeSet::new();
    heal(&mut q, &mut fresh);
    if !squeezed(&q).is_empty() {
        return false;
    }
    reconcile_with(&mut q, Some(&before));
    if !kept_rooms(p, &q) {
        return false;
    }
    *p = q;
    true
}

/// Take a wall away with what is on it. A wall it ended on becomes one wall again; rooms it
/// parted become one (the older room keeps its record).
pub fn delete_wall(p: &mut Project, wall: WallId) {
    let Some(w) = p.walls.get(&wall).cloned() else {
        return;
    };
    let (before, _) = bounds(p);
    remove_wall(p, wall);
    for n in [w.a, w.b] {
        if walls_at(p, n).is_empty() {
            p.nodes.remove(&n);
        } else {
            merge_at(p, n);
        }
    }
    clamp_hosted(p);
    reconcile_with(p, Some(&before));
}

/// Put an opening in its wall, kept inside it. None if there is no such wall or it is too
/// short for the opening.
pub fn add_opening(p: &mut Project, mut o: Opening) -> Option<OpeningId> {
    let (a, b) = ends(p, o.wall)?;
    if !o.width.is_finite() || o.width <= 0.0 || !o.center.is_finite() || o.width > a.distance(b) {
        return None;
    }
    o.center = clamp_to_wall(p, o.wall, o.center, o.width);
    let id = OpeningId(fresh_id(p));
    p.openings.insert(id, o);
    Some(id)
}

/// Place an item (one on a wall is kept between the wall's ends).
pub fn add_item(p: &mut Project, mut i: Item) -> ItemId {
    if let Host::Wall { face, along, .. } = &mut i.host {
        *along = clamp_to_wall(p, face.wall, *along, 0.0);
    }
    let id = ItemId(fresh_id(p));
    p.items.insert(id, i);
    id
}

/// Delete what is pointed at. A node: its walls (two in a straight line become one). A room:
/// the walls no other room uses. A band: that band of that face's finish (the field stays).
/// A face: nothing.
pub fn delete(p: &mut Project, what: &Ref) {
    match what {
        Ref::Wall(w) => delete_wall(p, *w),
        Ref::Opening(o) => {
            p.openings.remove(o);
        }
        Ref::Item(i) => {
            p.items.remove(i);
        }
        Ref::Node(n) => {
            let (before, _) = bounds(p);
            if merge_at(p, *n) {
                clamp_hosted(p);
                reconcile_with(p, Some(&before));
            } else {
                for w in walls_at(p, *n) {
                    delete_wall(p, w);
                }
            }
        }
        Ref::Room(r) => {
            let d = derive::derive(p);
            let Some(g) = d.rooms.get(r) else {
                p.rooms.remove(r);
                reconcile_rooms(p);
                return;
            };
            let mut walls: BTreeSet<WallId> = g.outline.iter().map(|e| e.face.wall).collect();
            walls.retain(|&wall| {
                [Side::Left, Side::Right].into_iter().all(|side| {
                    d.room_of
                        .get(&FaceId { wall, side })
                        .is_none_or(|other| other == r)
                })
            });
            p.rooms.remove(r);
            for w in walls {
                delete_wall(p, w);
            }
            reconcile_rooms(p);
        }
        Ref::Band(face, band) => {
            let d = derive::derive(p);
            let Some(room) = d.room_of.get(face).and_then(|id| p.rooms.get_mut(id)) else {
                return;
            };
            let key = face_key(*face);
            let mut scheme = room
                .faces
                .get(&key)
                .cloned()
                .unwrap_or_else(|| room.walls.clone());
            match *band {
                "base" => scheme.base = None,
                "wainscot" => {
                    scheme.wainscot = None;
                    scheme.cap = None;
                }
                "crown" => scheme.crown = None,
                _ => return,
            }
            if scheme == room.walls {
                room.faces.remove(&key);
            } else {
                room.faces.insert(key, scheme);
            }
        }
        Ref::Face(_) => {}
    }
}

/// How far along a wall from `node` the faces of the other walls there reach.
fn corner_clear(p: &Project, wall: WallId, node: NodeId, out: DVec2, thickness: f64) -> f64 {
    let Some(v) = at(p, node) else { return 0.0 };
    let mut clear: f64 = 0.0;
    for (&id, w) in &p.walls {
        let far = if id == wall {
            continue;
        } else if w.a == node {
            w.b
        } else if w.b == node {
            w.a
        } else {
            continue;
        };
        let Some(f) = at(p, far) else { continue };
        let d = (f - v).normalize_or_zero();
        let (s, c) = (out.perp_dot(d).abs(), out.dot(d));
        if s > 1e-6 {
            clear = clear.max((w.thickness / 2.0 + thickness / 2.0 * c) / s);
        }
    }
    if clear.is_finite() { clear } else { 0.0 }
}

/// Keep an opening or a wall-hosted item on its wall: `center`/`along` clamped so it stays
/// between the wall's ends, clear of corners (the faces of the walls it meets). Something
/// wider than the wall is centred on it.
pub fn clamp_to_wall(p: &Project, wall: WallId, center: f64, width: f64) -> f64 {
    let (Some(w), Some((a, b))) = (p.walls.get(&wall), ends(p, wall)) else {
        return center;
    };
    let len = a.distance(b);
    if !len.is_finite() || len <= 0.0 {
        return 0.0;
    }
    let dir = (b - a) / len;
    let half = if width.is_finite() {
        width.max(0.0) / 2.0
    } else {
        0.0
    };
    let lo = corner_clear(p, wall, w.a, dir, w.thickness) + half;
    let hi = len - corner_clear(p, wall, w.b, -dir, w.thickness) - half;
    if lo <= hi && center.is_finite() {
        center.clamp(lo, hi)
    } else if half * 2.0 <= len {
        // No room clear of the corners: as near the middle of what is clear as stays on the wall.
        ((lo + hi) / 2.0).clamp(half, len - half)
    } else {
        len / 2.0
    }
}

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "graph_review_tests.rs"]
mod review_tests;
