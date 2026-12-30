//! What catalog things are made of: a few kinds of solid, in the thing's own frame.
//!
//! **An item's frame** (inches): the origin is on the wall face, at the item's middle along
//! the wall, at its reference height. `x` runs to the right as you face the wall, `y` out of
//! the wall into the room, `z` up. A thing standing free has the same frame, as if a wall were
//! behind it: its origin on the floor under the middle of its back.

use glam::{DVec2, DVec3};

/// An axis of a thing's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// How a solid is drawn in line drawings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// White, outlined.
    Solid,
    /// Glass or a mirror: outlined, with the diagonal strokes drafters draw on glass.
    Glass,
    /// Outlined only, nothing hidden behind it (a wire shelf, a towel bar's shadow line).
    Wire,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A box from `min` to `max`.
    Box { min: DVec3, max: DVec3 },
    /// A cylinder of `radius` along `axis` from `from` to `to` (coordinates on that axis),
    /// centred at `center` on the other two (in the order x, y, z without the axis).
    Cylinder { axis: Axis, center: DVec2, radius: f64, from: f64, to: f64 },
    /// A closed outline (counter-clockwise, in the plane square to `axis`, its two coordinates
    /// in the order x, y, z without the axis) pushed along `axis` from `from` to `to`.
    Extrude { axis: Axis, outline: Vec<DVec2>, from: f64, to: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub shape: Shape,
    pub look: Look,
    /// Which part of the thing it is (`bowl`, `tank`, `door 1`): lines of one part are one object
    /// to pick, and edges inside a part between solids that touch may be left out.
    pub part: &'static str,
}

/// A size a catalog entry takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub name: &'static str,
    pub label: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

/// Which line of a thing its mounting height is measured to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    Bottom,
    Center,
    Top,
    /// It stands on the floor: its height isn't set.
    Floor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Plumbing,
    Accessories,
    Lighting,
    Casework,
    Furniture,
    Trim,
}

/// A kind of thing.
pub struct Entry {
    pub key: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub sizes: &'static [Size],
    pub reference: Reference,
    /// The usual mounting height of its reference line (inches above the floor).
    pub height: f64,
    /// What its code on drawings starts with (`HW`, `D`, `MW`), if it is tagged.
    pub code: &'static str,
    /// What its mounting height is called on a dimension, if anything other than the bare
    /// number (`J. BOX O.C.` for a light).
    pub dim_note: &'static str,
    /// Its solids, in its frame, for these sizes (every size present).
    pub solids: fn(&dyn Fn(&str) -> f64) -> Vec<Solid>,
}
