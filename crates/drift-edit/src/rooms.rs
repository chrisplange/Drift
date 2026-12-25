//! Rooms: their areas, found again when the drawing changes, and how each keeps to its own as
//! the walls round it move.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use drift_core::{DVec2, EntityId, LineKind, Room, RoomId, Shape};
use drift_geom::rooms::{RoomArea, RoomEdge, RoomWalls};

use crate::editor::{Editor, interior_point};

/// A room as it is in the drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomShape {
    /// Its area. None: no closed area is round its point.
    pub area: Option<RoomArea>,
    /// The room, made before it, that has this same area: it is that one's, counted once.
    pub shares: Option<RoomId>,
}

impl RoomShape {
    /// Its area in mm², if it is its own.
    pub fn own(&self) -> Option<f64> {
        let own = self.area.as_ref().filter(|_| self.shares.is_none());
        own.map(|a| a.region.area)
    }
}

pub type RoomShapes = BTreeMap<RoomId, RoomShape>;

/// What the rooms' areas come from: the drawing's curves, and each room's point and what bounds
/// it.
pub(crate) type RoomsKey = (u64, Vec<(RoomId, DVec2, bool)>);

/// The most curves about a point an area is looked for among: past it there is none (a drawing
/// that has so many before an area closes has no room there).
const MOST_LINES: usize = 20_000;
/// And while the pointer moves, for it not to lag.
const FEW_LINES: usize = 2_000;

/// The rooms as they were when the drawing's curves last changed: what an edit's rooms are
/// followed from.
pub(crate) struct RoomsWere {
    geometry: u64,
    rooms: BTreeMap<RoomId, Was>,
    /// All that bounded anything then: the faces of the walls, and the highest id a curve had.
    faces: HashSet<RoomEdge>,
    last: EntityId,
}

struct Was {
    edges: BTreeSet<RoomEdge>,
    centroid: DVec2,
    /// Where the drawn lines among them were.
    lines: Vec<(EntityId, DVec2)>,
}

impl RoomsWere {
    fn has(&self, e: &RoomEdge) -> bool {
        match e {
            RoomEdge::Curve(id) => *id <= self.last,
            face => self.faces.contains(face),
        }
    }
}

fn middle(shape: &Shape) -> DVec2 {
    let b = shape.bounds();
    (b.min + b.max) * 0.5
}

impl Editor {
    /// What the walls enclose, found again when the drawing's curves change.
    fn room_walls(&mut self) -> Rc<RoomWalls> {
        let geometry = self.doc.geometry();
        if let Some((g, walls)) = &self.room_walls
            && *g == geometry
        {
            return walls.clone();
        }
        let walls = Rc::new(RoomWalls::of(&self.doc));
        self.room_walls = Some((geometry, walls.clone()));
        walls
    }

    /// The drawn lines a room can be bounded by: all but walls' own and construction.
    fn room_lines_drawn(&mut self) -> Rc<Vec<(EntityId, Shape)>> {
        let geometry = self.doc.geometry();
        if let Some((g, lines)) = &self.room_curves
            && *g == geometry
        {
            return lines.clone();
        }
        let owners = self.doc.wall_owners();
        let drawn = self.doc.iter().filter(|(id, e)| {
            !e.kind.is_point() && e.style == LineKind::Solid && owners.wall(*id).is_none()
        });
        let lines = drawn.filter_map(|(id, _)| Some((id, self.doc.shape(id)?)));
        let lines: Rc<Vec<_>> = Rc::new(lines.collect());
        self.room_curves = Some((geometry, lines.clone()));
        lines
    }

    /// The area round `p`: by the walls, or by drawn lines too.
    pub fn room_area_at(&mut self, p: DVec2, lines: bool) -> Option<RoomArea> {
        self.room_area_among(p, lines, MOST_LINES)
    }

    fn room_area_among(&mut self, p: DVec2, lines: bool, most: usize) -> Option<RoomArea> {
        let walls = self.room_walls();
        if !lines {
            return walls.at(p);
        }
        let drawn = self.room_lines_drawn();
        walls.at_with_lines(p, &drawn, most)
    }

    /// What a click at `p` with the Room tool would take, to show under the pointer.
    pub fn room_preview(&mut self, p: DVec2) -> Option<RoomArea> {
        let walled = self
            .room_area_among(p, false, 0)
            .filter(|_| !self.room_lines);
        walled.or_else(|| self.room_area_among(p, true, FEW_LINES))
    }

    /// Whether `p` is inside a wall, where there is no room.
    pub fn in_a_wall(&mut self, p: DVec2) -> bool {
        self.room_walls().in_wall(p)
    }

    /// The rooms' areas. While something is being done (a drag, a block open for editing) they
    /// are as they last were.
    pub fn room_shapes(&mut self) -> Rc<RoomShapes> {
        if let Some((_, shapes)) = &self.room_shapes
            && (self.doc.in_transaction() || self.block_edit.is_some())
        {
            return shapes.clone();
        }
        self.rooms_now()
    }

    /// The rooms' areas as the drawing is now.
    fn rooms_now(&mut self) -> Rc<RoomShapes> {
        let rooms = self.doc.rooms().map(|(id, r)| (id, r.at, r.lines));
        let key: RoomsKey = (self.doc.geometry(), rooms.collect());
        if let Some((k, shapes)) = &self.room_shapes
            && *k == key
        {
            return shapes.clone();
        }
        let shapes = Rc::new(self.find_rooms());
        self.room_shapes = Some((key, shapes.clone()));
        shapes
    }

    fn find_rooms(&mut self) -> RoomShapes {
        let rooms: Vec<(RoomId, Room)> = self.doc.rooms().map(|(id, r)| (id, r.clone())).collect();
        if rooms.is_empty() {
            return RoomShapes::new();
        }
        // One room divided by lines divides the whole of what its walls enclose: the rest of
        // it is what the lines leave.
        let divided: Vec<RoomArea> = rooms
            .iter()
            .filter(|(_, r)| r.lines)
            .filter_map(|(_, r)| self.room_area_at(r.at, false))
            .collect();
        let mut out = RoomShapes::new();
        for (id, r) in &rooms {
            let lines = r.lines || divided.iter().any(|a| a.region.contains(r.at));
            let area = self.room_area_at(r.at, lines);
            let shares = area.as_ref().and_then(|area| {
                let same = |(id, s): (&RoomId, &RoomShape)| {
                    let theirs = s.area.as_ref().filter(|_| s.shares.is_none())?;
                    let one = theirs.region.bounds == area.region.bounds
                        && theirs.region.contains(r.at)
                        && theirs.edges == area.edges;
                    one.then_some(*id)
                };
                out.iter().find_map(same)
            });
            out.insert(*id, RoomShape { area, shares });
        }
        out
    }

    /// Remember the rooms as they are, for the next edit to follow them from.
    pub(crate) fn note_rooms(&mut self) {
        if self.doc.rooms().len() == 0 {
            self.rooms_were = None;
            return;
        }
        if self.block_edit.is_some() {
            return;
        }
        let shapes = self.rooms_now();
        let mut rooms = BTreeMap::new();
        for (id, s) in shapes.iter() {
            let Some(area) = s.area.clone() else {
                continue;
            };
            let lines = area.edges.iter().filter_map(|e| match e {
                RoomEdge::Curve(id) => Some((*id, middle(&self.doc.shape(*id)?))),
                RoomEdge::Face(..) => None,
            });
            let was = Was {
                lines: lines.collect(),
                centroid: area.region.centroid,
                edges: area.edges,
            };
            rooms.insert(*id, was);
        }
        let faces = self.room_walls().edges().collect();
        self.rooms_were = Some(RoomsWere {
            geometry: self.doc.geometry(),
            rooms,
            faces,
            last: self
                .doc
                .iter()
                .map(|(id, _)| id)
                .max()
                .unwrap_or(EntityId(0)),
        });
    }

    /// Follow the rooms through the edit under way, inside its step: each keeps to its own
    /// area, its point put back in it where a wall went over it or it all moved. One whose area
    /// was divided stays on its point's side, and one with none left stays where it is.
    pub(crate) fn follow_rooms(&mut self) {
        // (A block's own curves are among the drawing's while it is open.)
        if self.doc.rooms().len() == 0 || self.block_edit.is_some() {
            return;
        }
        let Some(were) = self.rooms_were.take() else {
            self.note_rooms();
            return;
        };
        if were.geometry == self.doc.geometry() {
            self.rooms_were = Some(were);
            return;
        }
        let rooms: Vec<(RoomId, Room)> = self.doc.rooms().map(|(id, r)| (id, r.clone())).collect();
        let mut lost = Vec::new();
        for (id, room) in rooms {
            let Some(was) = were.rooms.get(&id) else {
                continue;
            };
            let lines = room.lines || !was.lines.is_empty();
            let now = self.room_area_at(room.at, lines);
            let kept = |a: &RoomArea| a.edges.intersection(&was.edges).count();
            let still = |a: &RoomArea| {
                let known = |e: &RoomEdge| was.edges.contains(e) || !were.has(e);
                a.edges.iter().all(known) && kept(a) > 0
            };
            if now.as_ref().is_some_and(still) {
                continue;
            }
            let best = self.room_from(&room, was, lines).filter(|a| kept(a) > 0);
            let Some(best) = best else {
                if now.is_none() {
                    lost.push(room.title());
                }
                continue;
            };
            // (As much of it where the point is: it stays.)
            if now.as_ref().is_some_and(|n| kept(n) >= kept(&best)) {
                continue;
            }
            let near = room.at + best.region.centroid - was.centroid;
            let at = interior_point(&best.region, near);
            self.doc.set_room(id, Room { at, ..room });
        }
        if self.out.notice.is_none()
            && let Some(first) = lost.first()
        {
            let and = match lost.len() {
                1 => String::new(),
                n => format!(" and {} more", n - 1),
            };
            self.out
                .inform(format!("{first}{and} has no closed area now"));
        }
        self.note_rooms();
    }

    /// The area that has the most of what bounded `room`.
    fn room_from(&mut self, room: &Room, was: &Was, lines: bool) -> Option<RoomArea> {
        let kept = |a: &RoomArea| a.edges.intersection(&was.edges).count();
        if lines {
            // Where its lines went, it went.
            let gone = was.lines.iter().filter_map(|(id, at)| {
                let now = self.doc.shape(*id)?;
                Some(middle(&now) - *at)
            });
            let mut gone: Vec<DVec2> = gone.collect();
            gone.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
            let by = gone.get(gone.len() / 2).copied()?;
            let there = self.room_area_at(room.at + by, true);
            return there.or_else(|| self.room_area_at(was.centroid + by, true));
        }
        let walls = self.room_walls();
        let areas = walls.all().filter(|a| {
            let inside = interior_point(&a.region, a.region.centroid);
            kept(a) > 0 && !walls.in_wall(inside)
        });
        // (Of as many, the nearest to where it was.)
        let far = |a: &RoomArea| a.region.centroid.distance(was.centroid);
        areas.max_by(|a, b| kept(a).cmp(&kept(b)).then(far(b).total_cmp(&far(a))))
    }

    /// The room whose area `p` is in.
    pub fn room_at(&mut self, p: DVec2) -> Option<RoomId> {
        let shapes = self.room_shapes();
        let has = |s: &RoomShape| s.area.as_ref().is_some_and(|a| a.region.contains(p));
        shapes
            .iter()
            .find(|(_, s)| s.shares.is_none() && has(s))
            .map(|(id, _)| *id)
    }

    /// The room a sheet note's leader at the bare spot `p` is on: only for a note that reads a
    /// room (`text`) or a leader that was on one, as rooms cover most of a plan and a leader on
    /// one goes with it. As the rooms last were.
    pub fn room_for_leader(&self, p: DVec2, text: &str, was: bool) -> Option<RoomId> {
        let reads = was || drift_core::tags::reads_host(text);
        let (_, shapes) = self.room_shapes.as_ref().filter(|_| reads)?;
        let own = shapes.iter().filter(|(_, s)| s.shares.is_none());
        let mut has = own.filter(|(_, s)| {
            let area = s.area.as_ref();
            area.is_some_and(|a| a.region.contains(p))
        });
        has.next().map(|(id, _)| *id)
    }

    /// The number a new room gets: the one after the last made, that no room has.
    pub fn next_room_number(&self) -> String {
        let has = |n: &str| self.doc.rooms().any(|(_, r)| r.number == n);
        let last = self
            .doc
            .rooms()
            .map(|(_, r)| &r.number)
            .filter(|n| !n.is_empty())
            .last();
        let mut n = match last {
            Some(last) => crate::grids::name_after(last),
            None => "1".to_owned(),
        };
        while has(&n) {
            n = crate::grids::name_after(&n);
        }
        n
    }

    /// Name the area at `p`: a new room there (one undo step), or the one it is already. By its
    /// walls, unless `lines`; where no walls enclose it, by the lines round it.
    pub fn add_room_at(&mut self, p: DVec2, lines: bool) -> Result<RoomId, String> {
        let lines = self.room_bounds_at(p, lines)?;
        let there = self.room_at(p).filter(|id| {
            // (One divided by lines now isn't the whole of it.)
            self.doc.room(*id).is_some_and(|r| r.lines || !lines)
        });
        if let Some(id) = there {
            return Ok(id);
        }
        let room = Room {
            name: "Room".into(),
            number: self.next_room_number(),
            at: p,
            lines,
        };
        self.doc.begin();
        let id = self.doc.add_room(room);
        self.commit("Room");
        self.note_rooms();
        Ok(id)
    }

    /// Whether the area at `p` is found by drawn lines too, asked for or not, or why there is
    /// none.
    fn room_bounds_at(&mut self, p: DVec2, lines: bool) -> Result<bool, String> {
        if self.block_edit.is_some() {
            return Err("Finish editing the block first".into());
        }
        if self.in_a_wall(p) {
            return Err("That is inside a wall".into());
        }
        if !lines && self.room_area_at(p, false).is_some() {
            return Ok(false);
        }
        match self.room_area_at(p, true) {
            Some(_) => Ok(true),
            None => Err("Click inside a closed area".into()),
        }
    }

    /// Give room `id` the area at `p` instead (one undo step).
    pub fn repick_room_at(&mut self, id: RoomId, p: DVec2) -> Result<(), String> {
        let Some(room) = self.doc.room(id).cloned() else {
            return Ok(());
        };
        let lines = self.room_bounds_at(p, room.lines)?;
        let room = Room {
            at: p,
            lines,
            ..room
        };
        self.change_room(id, room, "Re-pick room area");
        Ok(())
    }

    /// Change room `id` as one undo step.
    pub fn change_room(&mut self, id: RoomId, room: Room, label: &str) {
        self.doc.begin();
        self.doc.set_room(id, room);
        self.commit(label);
        self.note_rooms();
    }

    /// The picked room, while nothing else is picked.
    pub fn picked_room(&self) -> Option<RoomId> {
        let other = !self.selection.is_empty()
            || !self.selected_fills.is_empty()
            || !self.selected_instances.is_empty()
            || !self.selected_texts.is_empty()
            || self.selected_annotation.is_some()
            || !self.annotation_picks.is_empty()
            || self.selected_region.is_some();
        let id = self.selected_room.filter(|_| !other)?;
        self.doc.room(id).map(|_| id)
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Document, LayerId, Path, Wall, WallId};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn wall(doc: &mut Document, a: EntityId, b: EntityId) -> WallId {
        let l = doc.add_line(a, b).unwrap();
        doc.set_style(l, LineKind::Construction);
        let path = Path {
            curves: vec![l],
            closed: false,
        };
        let path = doc.add_path(path).unwrap();
        doc.add_wall(Wall::new(path, 200.0, LayerId::DEFAULT))
            .unwrap()
    }

    /// Two rooms side by side, 3800 × 2800 and 1800 × 2800 inside their walls, with a wall
    /// between them. Its corners: along the bottom, then along the top.
    struct Flat {
        ed: Editor,
        p: [EntityId; 6],
        between: WallId,
    }

    fn flat_at(off: DVec2) -> Flat {
        let mut doc = Document::new();
        let xs = [0.0, 4000.0, 6000.0];
        let p: Vec<EntityId> = [0.0, 3000.0]
            .into_iter()
            .flat_map(|y| xs.map(|x| V(x, y) + off))
            .map(|at| doc.add_point(at))
            .collect();
        let p: [EntityId; 6] = p.try_into().unwrap();
        for (a, b) in [(0, 1), (1, 2), (3, 4), (4, 5), (0, 3), (2, 5)] {
            wall(&mut doc, p[a], p[b]);
        }
        let between = wall(&mut doc, p[1], p[4]);
        drift_geom::walls::regenerate(&mut doc);
        Flat {
            ed: Editor::new(doc),
            p,
            between,
        }
    }

    fn flat() -> Flat {
        flat_at(DVec2::ZERO)
    }

    fn step(ed: &mut Editor, f: impl FnOnce(&mut Document)) {
        ed.doc.begin();
        f(&mut ed.doc);
        ed.commit("Test");
    }

    fn slide(f: &mut Flat, points: &[usize], by: DVec2) {
        let ids: Vec<EntityId> = points.iter().map(|k| f.p[*k]).collect();
        step(&mut f.ed, |doc| {
            for id in ids {
                let at = doc.point(id).unwrap();
                doc.set_point(id, at + by).unwrap();
            }
        });
    }

    fn area(ed: &mut Editor, id: RoomId) -> Option<f64> {
        let shapes = ed.room_shapes();
        shapes[&id].own().map(f64::round)
    }

    #[test]
    fn a_rooms_area_follows_a_moved_wall() {
        let mut f = flat();
        let big = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        let small = f.ed.add_room_at(V(5000.0, 1000.0), false).unwrap();
        assert_eq!(area(&mut f.ed, big), Some(3800.0 * 2800.0));
        assert_eq!(area(&mut f.ed, small), Some(1800.0 * 2800.0));
        let steps = f.ed.history.undo_depth();
        slide(&mut f, &[1, 4], V(500.0, 0.0));
        assert_eq!(area(&mut f.ed, big), Some(4300.0 * 2800.0));
        assert_eq!(area(&mut f.ed, small), Some(1300.0 * 2800.0));
        assert_eq!(f.ed.history.undo_depth(), steps + 1);
        assert!(f.ed.undo());
        assert_eq!(area(&mut f.ed, big), Some(3800.0 * 2800.0));
        // A room is what is inside the walls, never the walls.
        let e = f.ed.add_room_at(V(4000.0, 1500.0), false).unwrap_err();
        assert_eq!(e, "That is inside a wall");
        let e = f.ed.add_room_at(V(9000.0, 1500.0), false).unwrap_err();
        assert_eq!(e, "Click inside a closed area");
        // A click in a room again is that room.
        assert_eq!(f.ed.add_room_at(V(200.0, 200.0), false), Ok(big));
        let numbers: Vec<_> = f.ed.doc.rooms().map(|(_, r)| r.number.clone()).collect();
        assert_eq!(numbers, ["1", "2"]);
    }

    #[test]
    fn a_wall_moved_over_the_point_keeps_the_room() {
        let mut f = flat();
        let big = f.ed.add_room_at(V(3700.0, 1000.0), false).unwrap();
        let small = f.ed.add_room_at(V(5000.0, 1000.0), false).unwrap();
        // The wall between them goes left past the point of the first.
        slide(&mut f, &[1, 4], V(-1000.0, 0.0));
        assert_eq!(area(&mut f.ed, big), Some(2800.0 * 2800.0));
        assert_eq!(area(&mut f.ed, small), Some(2800.0 * 2800.0));
        assert!(f.ed.doc.room(big).unwrap().at.x < 2900.0);
        assert_eq!(f.ed.doc.room(small).unwrap().at, V(5000.0, 1000.0));
        // In the one step: undone, its point is where it was.
        assert!(f.ed.undo());
        assert_eq!(f.ed.doc.room(big).unwrap().at, V(3700.0, 1000.0));
        assert_eq!(area(&mut f.ed, big), Some(3800.0 * 2800.0));
        // And after an undo they are followed as before.
        slide(&mut f, &[1, 4], V(-1000.0, 0.0));
        assert_eq!(area(&mut f.ed, big), Some(2800.0 * 2800.0));
    }

    #[test]
    fn rooms_go_with_a_plan_moved_whole() {
        for off in [DVec2::ZERO, V(5.0e8, 6.0e8)] {
            let mut f = flat_at(off);
            let big = f.ed.add_room_at(V(1000.0, 1000.0) + off, false).unwrap();
            let small = f.ed.add_room_at(V(5000.0, 1000.0) + off, false).unwrap();
            // (So far that the first room's point is in the second's place, or in none.)
            for by in [V(4000.0, 0.0), V(0.0, 90_000.0)] {
                slide(&mut f, &[0, 1, 2, 3, 4, 5], by);
                let near = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() < 1000.0;
                assert!(near(area(&mut f.ed, big), 3800.0 * 2800.0), "{off} {by}");
                assert!(near(area(&mut f.ed, small), 1800.0 * 2800.0), "{off} {by}");
            }
        }
    }

    #[test]
    fn a_room_whose_wall_goes_shares_and_one_opened_is_kept_without_an_area() {
        let mut f = flat();
        let big = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        let small = f.ed.add_room_at(V(5000.0, 1000.0), false).unwrap();
        let between = f.between;
        step(&mut f.ed, |doc| {
            doc.remove_wall(between);
        });
        let shapes = f.ed.room_shapes();
        assert_eq!(shapes[&big].own().map(f64::round), Some(5800.0 * 2800.0));
        assert_eq!(
            (shapes[&small].shares, shapes[&small].own()),
            (Some(big), None)
        );
        assert!(f.ed.undo());
        assert_eq!(area(&mut f.ed, small), Some(1800.0 * 2800.0));
        let end = f.ed.doc.walls().nth(5).unwrap().0;
        step(&mut f.ed, |doc| {
            doc.remove_wall(end);
        });
        assert_eq!(area(&mut f.ed, small), None);
        assert_eq!(area(&mut f.ed, big), Some(3800.0 * 2800.0));
        assert_eq!(
            f.ed.out.notice.as_deref().or(f.ed.out.info.as_deref()),
            Some("2 Room has no closed area now")
        );
        assert!(f.ed.doc.room(small).is_some());
    }

    #[test]
    fn a_door_changes_no_room() {
        let mut f = flat();
        let big = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        let wall = f.between;
        step(&mut f.ed, |doc| {
            let door = drift_core::Opening::new(wall, 0, 900.0);
            doc.add_opening(door).unwrap();
        });
        assert_eq!(area(&mut f.ed, big), Some(3800.0 * 2800.0));
    }

    #[test]
    fn drawn_lines_divide_a_room_that_asks_for_them() {
        let mut f = flat();
        let whole = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        let mut line = None;
        step(&mut f.ed, |doc| {
            let p = [100.0, 2900.0].map(|y| doc.add_point(V(1500.0, y)));
            line = Some(doc.add_line(p[0], p[1]).unwrap());
        });
        // Only walls bound a room, until one there says otherwise: then all there are divided.
        assert_eq!(area(&mut f.ed, whole), Some(3800.0 * 2800.0));
        let part = f.ed.add_room_at(V(3000.0, 1000.0), true).unwrap();
        assert_ne!(part, whole);
        assert_eq!(area(&mut f.ed, part), Some(2400.0 * 2800.0));
        assert_eq!(area(&mut f.ed, whole), Some(1400.0 * 2800.0));
        // The line moved, each keeps to its side.
        let line = line.unwrap();
        step(&mut f.ed, |doc| {
            let ends: Vec<_> = doc.get(line).unwrap().kind.points().collect();
            for p in ends {
                let at = doc.point(p).unwrap();
                doc.set_point(p, at + V(300.0, 0.0)).unwrap();
            }
        });
        assert_eq!(area(&mut f.ed, part), Some(2100.0 * 2800.0));
        assert_eq!(area(&mut f.ed, whole), Some(1700.0 * 2800.0));
    }

    #[test]
    fn lines_alone_make_a_room_far_from_the_rest() {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (9000.0, 0.0), (9000.0, 5000.0), (0.0, 5000.0)]
            .map(|(x, y)| doc.add_point(V(x, y)));
        for k in 0..4 {
            doc.add_line(p[k], p[(k + 1) % 4]).unwrap();
        }
        let far = [V(1.0e6, 1.0e6), V(1.1e6, 1.0e6)].map(|at| doc.add_point(at));
        doc.add_line(far[0], far[1]).unwrap();
        let mut ed = Editor::new(doc);
        let id = ed.add_room_at(V(500.0, 500.0), false).unwrap();
        assert!(ed.doc.room(id).unwrap().lines, "nothing else bounds it");
        assert_eq!(area(&mut ed, id), Some(45.0e6));
        assert!(ed.add_room_at(V(-500.0, 500.0), false).is_err());
        // All of it moved, on past where its point was.
        step(&mut ed, |doc| {
            for p in p {
                let at = doc.point(p).unwrap();
                doc.set_point(p, at + V(20_000.0, 0.0)).unwrap();
            }
        });
        assert_eq!(area(&mut ed, id), Some(45.0e6));
        assert_eq!(ed.doc.room(id).unwrap().at, V(20_500.0, 500.0));
    }

    #[test]
    fn a_picked_room_goes_only_when_it_is_all_that_is_picked() {
        let mut f = flat();
        let id = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        f.ed.selected_room = Some(id);
        let text = drift_core::SketchText::new("A", V(0.0, 0.0), 100.0);
        let text = f.ed.doc.add_text(text);
        f.ed.selected_texts = [text].into();
        f.ed.delete_selection();
        assert!(f.ed.doc.room(id).is_some() && f.ed.doc.text(text).is_none());
        f.ed.selected_room = Some(id);
        f.ed.delete_selection();
        assert!(f.ed.doc.room(id).is_none());
        assert!(f.ed.undo());
        assert_eq!(area(&mut f.ed, id), Some(3800.0 * 2800.0));
    }
}
