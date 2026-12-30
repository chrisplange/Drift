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
    /// The edge of a finish zone (a wainscot's rectangle, a pier, a stepped tile edge):
    /// between `Cut` and `Object` (`Style::zone`).
    Zone,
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

/// A line, an area or a scatter of dots. Areas hide what is drawn before them: shapes are in
/// drawing order, far to near.
///
/// Make one with [`Shape::line`], [`Shape::area`] or [`Shape::dots`], not as a literal: a
/// field added later then breaks nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Its outline (and holes after it, for an area); or, open, one polyline per ring; or,
    /// with `dots`, the dots' middles (every point of every ring is a dot).
    pub rings: Vec<Vec<DVec2>>,
    pub closed: bool,
    pub fill: Fill,
    pub pen: Option<Pen>,
    /// What of the model it is drawn from: what a click on it picks.
    pub of: Option<Ref>,
    /// `Some(diameter)`, in points on paper: the rings are points, each drawn as a filled
    /// round dot of that diameter in the pen's colour (the pen's width plays no part), in
    /// drawing order like any shape. No lines are drawn between them and nothing is filled;
    /// a click doesn't pick them. `None` for lines and areas.
    pub dots: Option<f64>,
}

impl Shape {
    /// Open lines in a pen: one polyline per ring.
    pub fn line(rings: Vec<Vec<DVec2>>, pen: Pen, of: Option<Ref>) -> Shape {
        Shape {
            rings,
            closed: false,
            fill: Fill::None,
            pen: Some(pen),
            of,
            dots: None,
        }
    }

    /// A closed area: its outline, then its holes; filled, outlined in `pen`, or both.
    pub fn area(rings: Vec<Vec<DVec2>>, fill: Fill, pen: Option<Pen>, of: Option<Ref>) -> Shape {
        Shape {
            rings,
            closed: true,
            fill,
            pen,
            of,
            dots: None,
        }
    }

    /// Round dots `diameter` points across on paper, in the pen's colour, at `points`.
    pub fn dots(points: Vec<DVec2>, diameter: f64, pen: Pen, of: Option<Ref>) -> Shape {
        Shape {
            rings: vec![points],
            closed: false,
            fill: Fill::None,
            pen: Some(pen),
            of,
            dots: Some(diameter),
        }
    }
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
    RoomSpan {
        room: rooms_model::RoomId,
        fixed: rooms_model::WallId,
        moves: rooms_model::WallId,
    },
    /// An item's or opening's distance along its wall from a face (the thing moves).
    ItemOffset {
        item: rooms_model::ItemId,
        from_start: bool,
    },
    OpeningOffset {
        opening: rooms_model::OpeningId,
        from_start: bool,
    },
}

/// An annotation. `at` and the other points are in the view's inches; every size (text, boxes,
/// arrowheads, bubbles) is the [`Style`](crate::style::Style)'s, in points on paper. The sheet
/// writer (`sheet.rs`) and the canvas place them the same way, as each variant says.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// Text. `at` is at the mid-height of the capitals, and at the text's start, middle or
    /// end by `anchor`. A frame goes round the text where it is (a `Circle` is the title
    /// bubble's size, wider for text that wouldn't fit). Text of several lines (`\n`) is
    /// stacked about `at` at the style's line pitch, each line placed by the anchor.
    Text {
        at: DVec2,
        text: String,
        look: TextLook,
        anchor: Anchor,
        frame: Frame,
        /// Turned 90° counter-clockwise about `at` (a vertical dimension's text): it reads
        /// upward.
        upright: bool,
    },
    /// A tag: boxed text with `at` the centre of the box, and a leader to `to` if it has
    /// one. The box is the text's width and font size plus the style's tag padding; text of
    /// several lines makes a taller box. The leader runs straight from where the line from
    /// the box's centre to `to` leaves the box, and ends at `to`; none is drawn when `to` is
    /// inside the box.
    Tag {
        at: DVec2,
        to: Option<DVec2>,
        text: String,
        /// Set in the style's small text (7 pt: hardware and trim tags); finish tags are
        /// its note text (8 pt).
        small: bool,
        /// The leader ends in a round dot centred on `to` (`Style::leader_dot` across), not
        /// an arrowhead: a door's paint tag.
        dot: bool,
    },
    /// A dimension from `a` to `b`, its line `offset` inches (at full size) to the left of
    /// a → b (negative: to the right; 0: on a → b, with no witness lines). Witness lines run
    /// from `a` and `b` to a little past the dimension line. `text` is what it says (a
    /// length, or `EQ`), and `note` a second line under it (`VIF`, `J. BOX O.C.`); they are
    /// in a paper box centred on the middle of the dimension line, never turned, or set
    /// beside the line (on the side away from what is measured) when the line is too short
    /// to hold the box between its arrowheads. A fraction in `text` is set small and stacked.
    Dim {
        a: DVec2,
        b: DVec2,
        offset: f64,
        text: String,
        note: String,
        drives: Option<Drives>,
    },
    /// A view's title under it: its number in a circle, its name over a rule, the scale below.
    /// `at` is the left end of the view's floor line: the rule hangs `Style::title_drop`
    /// on paper below it, the bubble centred on the rule with its left edge under `at`, the
    /// title's text starting `Style::title_indent` right of the bubble with its baseline
    /// `Style::title_lift` above the rule, and the scale (if not empty) with its baseline
    /// `Style::scale_drop` below the rule. `width` is how far the rule reaches from `at`, in
    /// inches of the view (a view's own width puts the rule's end under the view's right
    /// edge); 0 gives the rule the style's usual length from the bubble. The rule is never
    /// shorter than the title's text.
    Title {
        at: DVec2,
        number: String,
        title: String,
        scale: String,
        width: f64,
    },
    /// An elevation key in a plan: a diamond centred on `at` with a circle in it holding
    /// `sheet`, and the views' numbers round it: each `(dir, number)` has its number's
    /// middle `Style::key_number_out` from `at` towards `dir` (degrees counter-clockwise
    /// from +x, as an elevation's `dir`: the way that view looks).
    Key {
        at: DVec2,
        looks: Vec<(i32, String)>,
        sheet: String,
    },
}

impl Note {
    /// A finish tag: note-size text, and an arrowhead on its leader if it has one.
    pub fn tag(at: DVec2, to: Option<DVec2>, text: impl Into<String>) -> Note {
        Note::Tag {
            at,
            to,
            text: text.into(),
            small: false,
            dot: false,
        }
    }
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
