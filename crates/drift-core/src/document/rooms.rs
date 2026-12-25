//! The drawing's rooms.

use super::*;
use crate::openings::mark_order;
use crate::{Room, RoomId};

impl Document {
    /// The drawing's rooms, in the order they were made.
    pub fn rooms(&self) -> impl ExactSizeIterator<Item = (RoomId, &Room)> {
        self.rooms.iter().map(|(id, r)| (*id, r))
    }

    pub fn room(&self, id: RoomId) -> Option<&Room> {
        self.rooms.get(&id)
    }

    /// Its rooms as a schedule lists them: by number, those with none last, then by name.
    pub fn rooms_in_order(&self) -> Vec<(RoomId, &Room)> {
        let mut all: Vec<_> = self.rooms().collect();
        all.sort_by_cached_key(|(id, r)| {
            let (before, n, whole) = mark_order(&r.number);
            let number = (before, n, whole.to_owned());
            (r.number.is_empty(), number, r.name.to_lowercase(), *id)
        });
        all
    }

    pub fn add_room(&mut self, room: Room) -> RoomId {
        let id = RoomId(self.next_drafting());
        self.touch_key(Key::Room(id));
        self.rooms.insert(id, room.settled());
        id
    }

    /// Add a room with a known id (loading a file).
    pub fn insert_room(&mut self, id: RoomId, room: Room) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        self.touch_key(Key::Room(id));
        self.rooms.insert(id, room.settled());
    }

    pub fn set_room(&mut self, id: RoomId, room: Room) {
        let room = room.settled();
        if self.rooms.get(&id).is_some_and(|r| *r != room) {
            self.touch_key(Key::Room(id));
            self.rooms.insert(id, room);
        }
    }

    pub fn remove_room(&mut self, id: RoomId) {
        if self.rooms.contains_key(&id) {
            self.touch_key(Key::Room(id));
            self.rooms.remove(&id);
        }
    }
}
