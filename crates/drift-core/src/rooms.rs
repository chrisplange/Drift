//! Rooms: named areas. A room is a point; its area is what the walls round that point (and
//! drawn lines, if it says so) enclose, found in `drift-geom`'s `rooms`.

use crate::DVec2;

/// Stable identifier of a room (spelled as a named style's and a view template's: they are
/// numbered together).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoomId(pub u32);

impl std::fmt::Display for RoomId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "h{}", self.0)
    }
}

/// The longest name and number a room has (characters).
pub const NAME: usize = 100;
pub const NUMBER: usize = 20;

/// A room.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub name: String,
    /// `1`, `1.04`; empty for none.
    pub number: String,
    /// The point its area is found from; its label is there.
    pub at: DVec2,
    /// Drawn lines bound it too, not only walls (an open plan).
    pub lines: bool,
}

impl Room {
    /// What it is called: its number and name, or whichever it has.
    pub fn title(&self) -> String {
        format!("{} {}", self.number, self.name).trim().to_owned()
    }

    /// As a drawing keeps it: trimmed, and no longer than it can be.
    pub(crate) fn settled(mut self) -> Self {
        let cut = |s: &str, n: usize| -> String { s.trim().chars().take(n).collect() };
        self.name = cut(&self.name, NAME).trim_end().to_owned();
        self.number = cut(&self.number, NUMBER).trim_end().to_owned();
        self
    }
}
