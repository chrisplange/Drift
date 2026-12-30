//! A drawing, before it is on a screen or on paper: what the generators make from the model,
//! and what the app's canvas, the hit test and the sheet writer all read.
//!
//! Geometry is in the view's own inches at full size (a plan's x and y; an elevation's `u` to
//! the right and `z` up, the floor at 0). Annotations are placed in the same coordinates but
//! sized on paper: a text height is in points on the sheet, whatever the scale.

use glam::DVec2;
use rooms_model::Ref;

/// A pen, by what the line is: the sheet and the canvas each say how heavy that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pen {
    /// What the view cuts: the room's outline in an elevation, walls in a plan.
    Cut,
    /// The outline of a thing.
    Object,
    /// Edges within a thing, door panels, casings.
    Fine,
    /// Tile joints, boards, patterns.
    Joint,
    /// Hidden or overhead: dashed.
    Hidden,
    /// Dimension and leader lines, tag boxes.
    Note,
}

/// How an area is filled.
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    /// Not filled: what is behind shows.
    None,
    /// Paper: hides what is behind it.
    Paper,
    /// A flat tone, `#rrggbb` (poché, a finish's tint).
    Tone(String),
}

/// A line or an area. Areas hide what is drawn before them: shapes are in drawing order, far
/// to near.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Its outline (and holes after it, for an area); or, open, one polyline per ring.
    pub rings: Vec<Vec<DVec2>>,
    pub closed: bool,
    pub fill: Fill,
    pub pen: Option<Pen>,
    /// What of the model it is drawn from: what a click on it picks.
    pub of: Option<Ref>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextLook {
    /// A view's title.
    Title,
    /// A tag's code, a dimension's value, a note.
    Note,
    /// Small: a scale under a title.
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    None,
    /// A box round the text: a finish tag.
    Box,
    /// A circle: a view number.
    Circle,
}

/// What typing over a dimension's text changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Drives {
    /// A wall band's top (`"base"`, `"wainscot"`) in a room.
    BandHeight(rooms_model::RoomId, &'static str),
    Ceiling(rooms_model::RoomId),
    /// An item's mounting height.
    ItemHeight(rooms_model::ItemId),
    /// An opening's width, height or sill.
    OpeningWidth(rooms_model::OpeningId),
    OpeningHeight(rooms_model::OpeningId),
    OpeningSill(rooms_model::OpeningId),
    /// The distance between two parallel walls' faces, measured in a room: the second wall moves.
    RoomSpan { room: rooms_model::RoomId, fixed: rooms_model::WallId, moves: rooms_model::WallId },
    /// An item's or opening's distance along its wall from a face (the thing moves).
    ItemOffset { item: rooms_model::ItemId, from_start: bool },
    OpeningOffset { opening: rooms_model::OpeningId, from_start: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Text {
        at: DVec2,
        text: String,
        look: TextLook,
        anchor: Anchor,
        frame: Frame,
        /// Turned 90° counter-clockwise (a vertical dimension's text).
        upright: bool,
    },
    /// A tag: boxed text at `at`, with a leader to `to` if it has one.
    Tag { at: DVec2, to: Option<DVec2>, text: String },
    /// A dimension from `a` to `b`, its line `offset` inches (at full size) to the left of
    /// a → b. `text` is what it says (a length, or `EQ`), and `note` a second line (`VIF`,
    /// `J. BOX O.C.`).
    Dim { a: DVec2, b: DVec2, offset: f64, text: String, note: String, drives: Option<Drives> },
    /// A view's title under it: its number in a circle, its name over a rule, the scale below.
    Title { at: DVec2, number: String, title: String, scale: String, width: f64 },
    /// An elevation key in a plan: a diamond at `at` with the views' numbers round it.
    Key { at: DVec2, looks: Vec<(i32, String)>, sheet: String },
}

/// A note with the key the user's changes to it go by ([`rooms_model::ViewNotes`]) and what
/// of the model it is about.
#[derive(Clone, Debug, PartialEq)]
pub struct Noted {
    pub key: String,
    pub note: Note,
    pub of: Option<Ref>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    /// Far to near.
    pub shapes: Vec<Shape>,
    pub notes: Vec<Noted>,
    /// What the shapes cover (not the notes).
    pub min: DVec2,
    pub max: DVec2,
}
