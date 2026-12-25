//! Rooms: their areas, found again when the drawing changes, and how each keeps to its own as
//! the walls round it move.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

use drift_core::{
    Anchor, Bounds, DVec2, EntityId, LineKind, Room, RoomId, Shape, SheetAnnotation, TagHost,
};
use drift_geom::rooms::{RoomArea, RoomEdge, RoomLines, RoomWalls, Search, point_inside};

use crate::editor::Editor;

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
        own.map(|a| a.region.exact_area())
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
    bounds: Bounds,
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

impl Was {
    /// Whether an area with `edges` is it or a part of it: with some of its own along it, and
    /// nothing that was there and wasn't.
    fn still(&self, edges: &BTreeSet<RoomEdge>, were: &RoomsWere) -> bool {
        let known = |e: &RoomEdge| self.edges.contains(e) || !were.has(e);
        !edges.is_disjoint(&self.edges) && edges.iter().all(known)
    }

    /// How much of what bounded it bounds an area its point isn't in, if that is it still: half
    /// at least.
    fn kept(&self, edges: &BTreeSet<RoomEdge>, were: &RoomsWere) -> Option<usize> {
        let own = edges.intersection(&self.edges).count();
        (own * 2 >= self.edges.len() && self.still(edges, were)).then_some(own)
    }
}

/// Searches among lines, by the point they were for.
pub(crate) type Searches = std::collections::HashMap<[u64; 2], Search>;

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

    /// The walls' faces and the drawn lines, to find areas among: all lines but walls' own and
    /// construction.
    fn room_lines_drawn(&mut self) -> Rc<RoomLines> {
        let geometry = self.doc.geometry();
        if let Some((g, lines)) = &self.room_curves
            && *g == geometry
        {
            return lines.clone();
        }
        let walls = self.room_walls();
        let owners = self.doc.wall_owners();
        let drawn = self.doc.iter().filter(|(id, e)| {
            !e.kind.is_point() && e.style == LineKind::Solid && owners.wall(*id).is_none()
        });
        let lines = drawn.filter_map(|(id, _)| Some((id, self.doc.shape(id)?)));
        let lines = Rc::new(RoomLines::new(&walls, lines));
        self.room_curves = Some((geometry, lines.clone()));
        lines
    }

    /// The area round `p`: by the walls, or by drawn lines too.
    pub fn room_area_at(&mut self, p: DVec2, lines: bool) -> Option<RoomArea> {
        let walls = self.room_walls();
        if !lines {
            return walls.at(p);
        }
        // (Found before, and nothing near it has changed since: a drawing can have many.)
        let drawn = self.room_lines_drawn();
        let key = [p.x.to_bits(), p.y.to_bits()];
        if let Some(s) = self.room_searches.get(&key)
            && drawn.as_was(s)
        {
            return s.area.clone();
        }
        let search = drawn.at(&walls, p, MOST_LINES);
        let area = search.area.clone();
        self.room_searches.insert(key, search);
        area
    }

    /// What a click at `p` with the Room tool would take, to show under the pointer.
    pub fn room_preview(&mut self, p: DVec2) -> Option<RoomArea> {
        if self.block_edit.is_some() {
            return None;
        }
        let again = self.repick_room.and_then(|id| self.doc.room(id));
        let lines = again.map_or(self.room_lines, |r| r.lines);
        let walled = self.room_area_at(p, false).filter(|_| !lines);
        walled.or_else(|| {
            let (walls, drawn) = (self.room_walls(), self.room_lines_drawn());
            drawn.at(&walls, p, FEW_LINES).area
        })
    }

    /// Whether `p` is inside a wall, where there is no room.
    pub fn in_a_wall(&mut self, p: DVec2) -> bool {
        self.room_walls().in_wall(p)
    }

    /// The rooms' areas. While something is being done (a drag, a block open for editing) they
    /// are as they last were.
    pub fn room_shapes(&mut self) -> Rc<RoomShapes> {
        if let Some((_, shapes)) = &self.room_shapes
            && (self.doc.in_transaction() || self.rooms_wait())
        {
            return shapes.clone();
        }
        self.rooms_now()
    }

    /// Whether a block is open for editing, or being opened: its curves are among the
    /// drawing's, and rooms are as they were before.
    fn rooms_wait(&self) -> bool {
        self.block_edit.is_some() || self.opening_block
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
        if self.rooms_wait() {
            return;
        }
        let shapes = self.rooms_now();
        let points = self.doc.rooms().map(|(_, r)| r.at);
        let points: HashSet<[u64; 2]> = points.map(|p| [p.x.to_bits(), p.y.to_bits()]).collect();
        self.room_searches.retain(|k, _| points.contains(k));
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
                bounds: area.region.bounds,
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
        if self.doc.rooms().len() == 0 || self.rooms_wait() {
            return;
        }
        self.move_rooms();
        self.note_rooms();
        self.seat_room_notes();
    }

    fn move_rooms(&mut self) {
        let Some(were) = self.rooms_were.take() else {
            return;
        };
        if were.geometry == self.doc.geometry() {
            return;
        }
        // (A saved option was put back, its rooms where it had them.)
        if self.doc.restored_in_transaction() {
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
            if now.as_ref().is_some_and(|a| was.still(&a.edges, &were)) {
                continue;
            }
            let Some((region, kept)) = self.room_from(was, &were, lines) else {
                if now.is_none() {
                    lost.push(room.title());
                }
                continue;
            };
            // (As much of it where the point is: it stays.)
            let own = |a: &RoomArea| a.edges.intersection(&was.edges).count();
            if now.as_ref().is_some_and(|n| own(n) >= kept) {
                continue;
            }
            let near = room.at + region.centroid - was.centroid;
            let at = point_inside(&region, near);
            if region.contains(at) {
                self.doc.set_room(id, Room { at, ..room });
            }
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
    }

    /// The area that is still the one a room had, with how much of what bounded it does.
    fn room_from(
        &mut self,
        was: &Was,
        were: &RoomsWere,
        lines: bool,
    ) -> Option<(drift_geom::regions::Region, usize)> {
        let walls = self.room_walls();
        // (Of as many, the nearest to where it was.)
        let best = |all: Vec<(drift_geom::regions::Region, usize)>, by: DVec2| {
            let far = |r: &drift_geom::regions::Region| r.centroid.distance(was.centroid + by);
            all.into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(far(&b.0).total_cmp(&far(&a.0))))
        };
        if !lines {
            let all = walls.along(&was.edges);
            let all = all.filter_map(|(r, e)| Some((r.clone(), was.kept(&e, were)?)));
            return best(all.collect(), DVec2::ZERO);
        }
        // Among all there is where it was, where its lines went, and where its walls are.
        let gone = was.lines.iter().filter_map(|(id, at)| {
            let now = self.doc.shape(*id)?;
            Some(middle(&now) - *at)
        });
        let mut gone: Vec<DVec2> = gone.collect();
        gone.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let by = gone.get(gone.len() / 2).copied().unwrap_or_default();
        let mut about = was.bounds;
        let mut join = |b: Bounds| {
            about.min = about.min.min(b.min);
            about.max = about.max.max(b.max);
        };
        for by in &gone {
            join(Bounds {
                min: was.bounds.min + *by,
                max: was.bounds.max + *by,
            });
        }
        let mut walled: Vec<(usize, Bounds)> = walls
            .along(&was.edges)
            .map(|(r, e)| (e.intersection(&was.edges).count(), r.bounds))
            .collect();
        walled.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        walled.iter().take(4).for_each(|(_, b)| join(*b));
        let pad = (about.max - about.min) * 0.05 + DVec2::ONE;
        let about = Bounds {
            min: about.min - pad,
            max: about.max + pad,
        };
        let there = self.room_lines_drawn().areas_in(&walls, &about, MOST_LINES);
        let there = there
            .into_iter()
            .filter_map(|a| Some((a.region, was.kept(&a.edges, were)?)));
        best(there.collect(), by)
    }

    /// Note `a` with its leaders on the rooms they are in, if it reads one and that changes it.
    pub fn seated_note(&self, a: &SheetAnnotation) -> Option<SheetAnnotation> {
        let SheetAnnotation::Note { text, leaders, .. } = a else {
            return None;
        };
        if self.doc.rooms().len() == 0 || !drift_core::tags::reads_host(text) {
            return None;
        }
        let room = |l: &drift_core::SheetLeader| match l.leader.to {
            Anchor::Free(p) if l.port.is_some() => self.room_for_leader(p, text, l.host),
            _ => None,
        };
        let rooms: Vec<Option<RoomId>> = leaders.iter().map(room).collect();
        if rooms.iter().all(Option::is_none) {
            return None;
        }
        let mut a = a.clone();
        if let SheetAnnotation::Note { leaders, .. } = &mut a {
            for (l, room) in leaders.iter_mut().zip(rooms) {
                if let Some(room) = room {
                    (l.host, l.spot) = (Some(TagHost::Room(room)), None);
                }
            }
        }
        Some(a)
    }

    /// Give the leaders of sheet notes that read a room the one they are in, where nothing they
    /// point at says it.
    fn seat_room_notes(&mut self) {
        let mut seated = Vec::new();
        for (sheet, s) in self.doc.sheets() {
            for (id, a) in &s.annotations {
                if let Some(a) = self.seated_note(a) {
                    seated.push((sheet, *id, a));
                }
            }
        }
        for (sheet, id, a) in seated {
            let _ = self.doc.set_sheet_annotation(sheet, id, a);
        }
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

    /// The room a sheet note's leader at the bare spot `p`, on `host`, is to be on instead: only
    /// for a note whose `text` reads what it points at, as rooms cover most of a plan and a
    /// leader on one goes with it. A fill keeps it, unless the note reads a room's name.
    pub fn room_for_leader(&self, p: DVec2, text: &str, host: Option<TagHost>) -> Option<RoomId> {
        let named = |t: &str| t == "room" || t == "room_number";
        let wants = match host {
            None => drift_core::tags::reads_host(text),
            Some(TagHost::Fill(_)) => drift_core::title_template::tokens(text).any(named),
            Some(_) => false,
        };
        self.room_round(p).filter(|_| wants)
    }

    /// The room `p` is in, as the rooms last were.
    pub fn room_round(&self, p: DVec2) -> Option<RoomId> {
        let (_, shapes) = self.room_shapes.as_ref()?;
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
        for off in [DVec2::ZERO, V(5.0e8, 6.0e8), V(5.0e9, 5.9e9)] {
            let mut f = flat_at(off);
            let big = f.ed.add_room_at(V(1000.0, 1000.0) + off, false).unwrap();
            let small = f.ed.add_room_at(V(5000.0, 1000.0) + off, false).unwrap();
            // (So far that the first room's point is in the second's place, or in none.)
            for by in [V(4000.0, 0.0), V(0.0, 90_000.0)] {
                slide(&mut f, &[0, 1, 2, 3, 4, 5], by);
                let near = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() < 100.0;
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

    /// Bays between one long wall along the bottom and one along the top, `lines` or not.
    fn bays(lines: bool) -> (Editor, Vec<WallId>, Vec<[EntityId; 2]>, Vec<RoomId>) {
        let mut doc = Document::new();
        let long = [0.0, 3000.0].map(|y| [-500.0, 9500.0].map(|x| doc.add_point(V(x, y))));
        for [a, b] in long {
            wall(&mut doc, a, b);
        }
        let mut across = Vec::new();
        let mut ends = Vec::new();
        for x in [0.0, 3000.0, 6000.0, 9000.0] {
            let p = [0.0, 3000.0].map(|y| doc.add_point(V(x, y)));
            across.push(wall(&mut doc, p[0], p[1]));
            ends.push(p);
        }
        drift_geom::walls::regenerate(&mut doc);
        let mut ed = Editor::new(doc);
        let at = [1500.0, 4500.0, 7500.0].map(|x| V(x, 1500.0));
        let rooms = at.map(|p| ed.add_room_at(p, lines).unwrap());
        (ed, across, ends, rooms.to_vec())
    }

    #[test]
    fn a_room_that_opens_stays_out_of_the_next_along_the_same_walls() {
        for lines in [false, true] {
            let (mut ed, across, _, rooms) = bays(lines);
            let was = ed.doc.room(rooms[2]).unwrap().at;
            // (As the user deletes it: its faces go with it.)
            let centre = ed.doc.path(ed.doc.wall(across[3]).unwrap().centre);
            ed.selection = centre.unwrap().curves.iter().copied().collect();
            ed.delete_selection();
            assert!(ed.doc.wall(across[3]).is_none());
            assert_eq!(ed.doc.room(rooms[2]).unwrap().at, was, "{lines}");
            assert_eq!(area(&mut ed, rooms[2]), None);
            assert_eq!(area(&mut ed, rooms[1]), Some(2800.0 * 2800.0));
        }
    }

    #[test]
    fn a_wall_moved_over_a_point_between_long_walls_keeps_every_room() {
        for lines in [false, true] {
            let (mut ed, _, ends, rooms) = bays(lines);
            step(&mut ed, |doc| {
                for p in ends[1] {
                    let at = doc.point(p).unwrap();
                    doc.set_point(p, at + V(-2000.0, 0.0)).unwrap();
                }
            });
            let areas: Vec<_> = rooms.iter().map(|r| area(&mut ed, *r)).collect();
            let want = [800.0, 4800.0, 2800.0].map(|w| Some(w * 2800.0));
            assert_eq!(areas, want, "{lines}");
        }
    }

    #[test]
    fn a_saved_option_puts_its_rooms_back_where_it_had_them() {
        for deferred in [false, true] {
            let (mut ed, _, ends, rooms) = bays(false);
            step(&mut ed, |doc| doc.remove_room(rooms[2]));
            if deferred {
                ed.add_fill_at(V(4500.0, 1500.0)).unwrap();
                ed.areas.defer = Some(true);
            }
            let was = ed.doc.room(rooms[0]).unwrap().at;
            let option = ed.save_option("A", true);
            ed.repick_room_at(rooms[0], V(7500.0, 1500.0)).unwrap();
            step(&mut ed, |doc| {
                let at = doc.point(ends[3][0]).unwrap();
                doc.set_point(ends[3][0], at + V(100.0, 0.0)).unwrap();
            });
            ed.settle_areas();
            ed.apply_variant(option).unwrap();
            ed.settle_areas();
            assert_eq!(ed.doc.room(rooms[0]).unwrap().at, was, "{deferred}");
            assert_eq!(area(&mut ed, rooms[0]), Some(2800.0 * 2800.0));
        }
    }

    #[test]
    fn a_note_that_reads_a_room_is_given_the_one_it_points_into() {
        let mut f = flat();
        let id = f.ed.add_room_at(V(1000.0, 1000.0), false).unwrap();
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(6500.0, 3500.0),
        };
        let doc = &mut f.ed.doc;
        let view = doc.add_view(drift_core::View::new("Plan", crop, 50.0));
        let mut s = drift_core::Sheet::new("A-101");
        s.viewports
            .push(drift_core::Viewport::new(view, V(150.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        let note = |text: &str| {
            let mut a = SheetAnnotation::note(text, V(20.0, 20.0));
            if let SheetAnnotation::Note { leaders, .. } = &mut a {
                let to = Anchor::Free(V(2000.0, 2000.0));
                leaders.push(drift_core::SheetLeader::through(port, to));
            }
            a
        };
        for (text, host) in [("SEE {room}", Some(TagHost::Room(id))), ("PLASTER", None)] {
            f.ed.doc.begin();
            let of = f.ed.doc.add_sheet_annotation(sheet, note(text)).unwrap();
            f.ed.commit("Note");
            let a = f.ed.doc.sheet_annotation(sheet, of).unwrap();
            assert_eq!(a.hosts().next(), host, "{text}");
        }
    }

    #[test]
    fn a_lone_room_of_lines_closed_again_has_its_area_back() {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (6000.0, 0.0), (6000.0, 3000.0), (0.0, 3000.0)]
            .map(|(x, y)| doc.add_point(V(x, y)));
        let sides: Vec<_> = (0..4)
            .map(|k| doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
            .collect();
        let mut ed = Editor::new(doc);
        let id = ed.add_room_at(V(1000.0, 1500.0), true).unwrap();
        assert_eq!(area(&mut ed, id), Some(18.0e6));
        ed.selection = [sides[1]].into();
        ed.delete_selection();
        assert_eq!(area(&mut ed, id), None);
        assert!(ed.undo());
        assert_eq!(area(&mut ed, id), Some(18.0e6));
    }

    #[test]
    fn a_room_divided_stays_on_its_points_side_however_small() {
        // A T: a bar across the top, and the room's point in the stem.
        let ring = [
            (0., 3000.),
            (3000., 3000.),
            (3000., 0.),
            (5000., 0.),
            (5000., 3000.),
            (8000., 3000.),
            (8000., 6000.),
            (0., 6000.),
        ];
        let mut doc = Document::new();
        let p = ring.map(|(x, y)| doc.add_point(V(x, y)));
        for k in 0..8 {
            wall(&mut doc, p[k], p[(k + 1) % 8]);
        }
        drift_geom::walls::regenerate(&mut doc);
        let mut ed = Editor::new(doc);
        let at = V(4000.0, 1000.0);
        let id = ed.add_room_at(at, false).unwrap();
        step(&mut ed, |doc| {
            wall(doc, p[1], p[4]);
        });
        assert_eq!(ed.doc.room(id).unwrap().at, at);
        assert_eq!(area(&mut ed, id), Some(1800.0 * 2800.0));
    }
}
