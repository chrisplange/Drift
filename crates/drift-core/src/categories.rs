//! Categories: what a thing is, beside layers (#1019).
//!
//! A [`Category`] is a name in the drawing's one list ("Furniture", "Casework", or the
//! user's own), which a [block](crate::Block) can be given. It carries how high its things
//! are, a [`Height`], for those that have nothing nearer to say: a block can have a height
//! of its own, and so can one of a parametric block's types.

/// Stable identifier of a category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CategoryId(pub u32);

impl std::fmt::Display for CategoryId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "k{}", self.0)
    }
}

/// How high a thing is, in mm: where its bottom is above the floor, and how far up it goes
/// from there. (Its height and not its top is kept, so a thing set on another keeps its
/// own.) The top is the surface that hides what is under it: a chair's seat, not its back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Height {
    pub bottom: f64,
    pub height: f64,
}

impl Height {
    /// From the floor up to `top`.
    pub fn to(top: f64) -> Self {
        Self::between(0.0, top)
    }

    /// From `bottom` up to `top` (both above the floor).
    pub fn between(bottom: f64, top: f64) -> Self {
        Self {
            bottom,
            height: top - bottom,
        }
    }

    /// How far above the floor its top is.
    pub fn top(&self) -> f64 {
        self.bottom + self.height
    }

    /// Whether it can be a thing's height: both are numbers, and the top isn't below the
    /// bottom.
    pub fn is_valid(&self) -> bool {
        self.bottom.is_finite() && self.height.is_finite() && self.height >= 0.0
    }
}

/// A category of the drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub name: String,
    /// How high its things are, for those whose block doesn't say. `None`: it has no
    /// height (a symbol, or a discipline where height means nothing).
    pub height: Option<Height>,
    /// Its place in the drawing's list (ties by id): what settles two things of one height.
    pub order: i32,
}

impl Category {
    pub fn new(name: impl Into<String>, height: Option<Height>) -> Self {
        Self {
            name: name.into(),
            height,
            order: 0,
        }
    }
}
