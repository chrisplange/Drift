//! Blocks: geometry defined once and placed many times (furniture, fixtures, symbols).
//!
//! A [`Block`] holds rigid curves in its own coordinates, with its base point at the origin.
//! An [`Instance`] places a block with a position, rotation, scale, mirror and layer. Copies
//! aren't solved: they're drawn, picked and snapped through their transform, and editing the
//! block updates every copy. A block can also hold fills and hatches of areas its curves
//! enclose.
//!
//! A block can keep how it was drawn: its `sketch`, a drawing of its own (in block
//! coordinates) with the relations, dimensions and variables that say how the shape behaves.
//! Such a block can be drawn with other values of those variables: each [`ValueSet`] holds
//! one set of values and the block solved with them, and a copy names the set it shows. The
//! sketch is solved when a set is made or the block is edited, never with the drawing: to
//! the drawing a copy is rigid whatever its values (#607).

use std::collections::BTreeMap;

use glam::DVec2;

use crate::document::{Document, VariableId};
use crate::drafting::{Fill, FillKind};
use crate::layers::{Appearance, LayerId};
use crate::shape::{LineKind, Shape};
use crate::shared::Shared;

/// Stable identifier of a block definition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

impl std::fmt::Display for BlockId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "b{}", self.0)
    }
}

/// Stable identifier of a placed copy of a block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceId(pub u32);

impl std::fmt::Display for InstanceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "i{}", self.0)
    }
}

/// In a block, the `path` of a fill that filled a shape (curves drawn as one) where the
/// block was made: exploded, its curves become a shape again.
pub const SHAPE_FILL: crate::PathId = crate::PathId(0);

/// One curve of a block, in block coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockItem {
    pub shape: Shape,
    pub style: LineKind,
    pub appearance: Appearance,
    /// Drawn beneath the block's fills, which hide it where they cover it (a chair tucked
    /// under a table top). Such a curve bounds none of them.
    pub under: bool,
    /// Left out of what a copy draws: a yes/no value of the block hides it (#820). It keeps
    /// its place among the block's curves, and isn't drawn, picked, snapped to, printed or
    /// exported, and bounds no fill.
    pub hidden: bool,
}

/// When a curve or fill of a parametric block is shown: while a yes/no variable of the
/// block's sketch says yes (`is`), or while it says no (#820).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownWhen {
    pub variable: VariableId,
    pub is: bool,
}

impl ShownWhen {
    /// Whether it shows what it is on, when its variable's value is `value`.
    pub fn shows(&self, value: f64) -> bool {
        crate::units::is_yes(value) == self.is
    }
}

impl BlockItem {
    /// The curves as the block's fills find their areas among them, curve for curve: those
    /// drawn [`under`](Self::under) the fills when `under` (where the fills that are
    /// [under](Fill::under) too find theirs), else the rest. The others, and the
    /// [hidden](Self::hidden) ones, are left out (as points, which bound nothing).
    pub fn outlines(items: &[BlockItem], under: bool) -> Vec<Shape> {
        items
            .iter()
            .map(|item| {
                if item.under == under && !item.hidden {
                    item.shape
                } else {
                    Shape::Point(DVec2::ZERO)
                }
            })
            .collect()
    }
}

/// The set a copy shows when it has no values of its own: the block as it was drawn.
pub const AS_DRAWN: u32 = 0;

/// A parametric block drawn with other values of its sketch's variables. Either a **type**
/// (it has a name: "Queen"), which says what every value is and is listed for copies to
/// pick; or one copy's **own values** (no name), which are the changes that copy makes to
/// its type (or to the block as drawn).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValueSet {
    /// A type's name ("" for a copy's own values).
    pub name: String,
    /// Own values only: the type they change ([`None`]: the block as drawn). A copy with
    /// own values is still of that type.
    pub base: Option<u32>,
    /// A type's place in the block's list of types (ties by id).
    pub order: u32,
    /// The sketch's variables and their expressions. A type's: each variable it sets, which
    /// is every one that is a plain value in the sketch (so editing the block as drawn
    /// doesn't change the type); one that follows a formula in the sketch only when the
    /// type says otherwise. Own values': those that differ from `base`.
    pub values: BTreeMap<VariableId, String>,
    /// The block's curves and fills with these values (as [`Block::items`] and
    /// [`Block::fills`] are, curve for curve).
    pub items: Vec<BlockItem>,
    pub fills: Vec<Fill>,
    /// Why the sketch couldn't take these values when it or they last changed: the curves
    /// are the last that could be drawn.
    pub failed: Option<String>,
    /// A type's: how high the block is with these values, where that isn't the block's own
    /// (a cabinet's Base and Tall). Never on a copy's own values.
    pub height: Option<crate::Height>,
}

impl ValueSet {
    /// Whether this is a type (named, listed), not one copy's own values.
    pub fn is_type(&self) -> bool {
        !self.name.is_empty()
    }
}

/// The values a parametric block's variable may take (#607 slice 3), in the variable's
/// stored unit (mm for a length, degrees for an angle, plain for a number). Each is optional.
/// A value is on the step when it is a whole number of steps from the least (from zero with
/// no least).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ValueLimits {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

/// How a value breaks its [`ValueLimits`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutOfLimits {
    /// Below the least it may be.
    Below(f64),
    /// Above the most it may be.
    Above(f64),
    /// Between two steps: the nearest on either side.
    OffStep(f64, f64),
}

impl ValueLimits {
    /// Whether it says nothing.
    pub fn is_empty(&self) -> bool {
        self.min.is_none() && self.max.is_none() && self.step.is_none()
    }

    /// Whether `value` keeps to them, and if not, how it doesn't. (A millionth of a step,
    /// or of a millimetre or degree, is allowed for: values come from typed text.)
    pub fn check(&self, value: f64) -> Result<(), OutOfLimits> {
        const SLACK: f64 = 1e-6;
        if let Some(min) = self.min
            && value < min - SLACK
        {
            return Err(OutOfLimits::Below(min));
        }
        if let Some(max) = self.max
            && value > max + SLACK
        {
            return Err(OutOfLimits::Above(max));
        }
        if let Some(step) = self.step.filter(|s| *s > 0.0) {
            let from = self.min.unwrap_or(0.0);
            let k = (value - from) / step;
            if (k - k.round()).abs() > SLACK {
                return Err(OutOfLimits::OffStep(
                    from + k.floor() * step,
                    from + k.ceil() * step,
                ));
            }
        }
        Ok(())
    }

    /// `value` brought within them: to the nearest step, then into the range (onto a step
    /// inside it, where there is one).
    pub fn clamp(&self, value: f64) -> f64 {
        let mut v = value;
        let from = self.min.unwrap_or(0.0);
        let step = self.step.filter(|s| *s > 0.0);
        if let Some(step) = step {
            v = from + ((v - from) / step).round() * step;
        }
        if let Some(max) = self.max
            && v > max
        {
            v = match step {
                Some(step) => from + ((max - from) / step).floor() * step,
                None => max,
            };
        }
        if let Some(min) = self.min
            && v < min
        {
            v = min;
        }
        v
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub name: String,
    pub items: Vec<BlockItem>,
    /// Fills and hatches, bottom first. Each fills the area of the block's curves around
    /// its `seed` (in block coordinates); its `boundary`, `layer` and `order` aren't used
    /// (a copy's fills are on the copy's layer).
    pub fills: Vec<Fill>,
    /// Written to the drawing's Blender profiles file on save, to sweep or lathe there.
    pub profile: bool,
    /// How the block was drawn, for a parametric block: its curves as entities in block
    /// coordinates, with their relations, dimensions and variables (and nothing else of a
    /// drawing). `items` is this sketch's curves, in entity order.
    pub sketch: Option<Shared<Document>>,
    /// The block with other values of its sketch's variables, by id (never
    /// [`AS_DRAWN`]). Only a block with a sketch has any.
    pub sets: BTreeMap<u32, ValueSet>,
    /// Each curve's lasting id, curve for curve with `items`, which editing the block keeps
    /// (so a dimension on a copy's curve stays on it, #485). Empty until a curve's place and
    /// its id differ: each curve's id is then its place in `items`.
    pub curve_ids: Vec<u32>,
    /// What each of its sketch's variables may be (#607 slice 3): none for one that may be
    /// anything. Only a block with a sketch has any.
    pub limits: BTreeMap<VariableId, ValueLimits>,
    /// Text of the block, in block coordinates: each copy draws it through its placement
    /// (scaled with the copy; in a mirrored copy it still reads forwards, over the same
    /// place). Its `layer` isn't used (a copy's text is on the copy's layer), and with no
    /// colour of its own it takes that layer's. The same whatever values a copy shows.
    pub texts: Vec<crate::texts::SketchText>,
    /// The layers of the drawing the block was made of (a whole drawing placed as a block),
    /// each shown or not in the block's copies. What is on one that isn't shown is
    /// [hidden](BlockItem::hidden): kept, and not drawn, picked, snapped to, printed or
    /// exported. Only a block without a sketch has any.
    pub layers: Vec<BlockLayer>,
    /// The layer each curve is of, curve for curve with `items`: its place in `layers`.
    /// Likewise `fill_layers` for `fills` and `text_layers` for `texts`. A block whose
    /// lists don't match what it holds has no layers to show or hide
    /// ([`has_layers`](Block::has_layers)).
    pub item_layers: Vec<u16>,
    pub fill_layers: Vec<u16>,
    pub text_layers: Vec<u16>,
    /// The file the block follows (a linked file, as an XREF is): what it is drawn from, and
    /// drawn again from when the file changes. The block holds the file's curves as it last
    /// read them, so the drawing needs nothing but itself to open.
    pub link: Option<BlockLink>,
    /// What the block is: one of the drawing's categories (#1019).
    pub category: Option<crate::CategoryId>,
    /// How high it is, where that isn't its category's.
    pub height: Option<crate::Height>,
}

/// A layer of the drawing a block was made of: its name there, and whether the block's
/// copies show what was on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockLayer {
    pub name: String,
    pub shown: bool,
}

/// The file a block follows, and which of its versions the block holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockLink {
    /// The file in full, where it was last found.
    pub path: String,
    /// The same from the folder of the drawing as it was last saved, with `/` between
    /// folders ("" where there is no such way: a drawing never saved, another disk). Looked
    /// for first, so a project moved or copied whole keeps its own files.
    pub relative: String,
    /// Which of the file's blocks, by name ("": the whole drawing, or the only block a
    /// block's own file holds).
    pub block: String,
    /// A sum of the file as the block has it ([`BlockLink::sum_of`]). None before it is
    /// known: the file is then read again.
    pub sum: Option<u64>,
}

impl BlockLink {
    /// A sum of a file's contents that is the same wherever and whenever it is worked out
    /// (FNV-1a, 64 bits), so it can be kept in the drawing.
    pub fn sum_of(contents: &[u8]) -> u64 {
        let mut sum: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in contents {
            sum ^= u64::from(*byte);
            sum = sum.wrapping_mul(0x0000_0100_0000_01b3);
        }
        sum
    }

    /// The file's name, without its folders.
    pub fn file_name(&self) -> &str {
        let path = if self.path.is_empty() {
            &self.relative
        } else {
            &self.path
        };
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    }
}

impl Block {
    /// Whether the block says which layer each thing it holds was on, so they can be shown
    /// and hidden layer by layer.
    pub fn has_layers(&self) -> bool {
        let known = |of: &[u16]| of.iter().all(|k| usize::from(*k) < self.layers.len());
        !self.layers.is_empty()
            && self.sketch.is_none()
            && self.item_layers.len() == self.items.len()
            && self.fill_layers.len() == self.fills.len()
            && self.text_layers.len() == self.texts.len()
            && known(&self.item_layers)
            && known(&self.fill_layers)
            && known(&self.text_layers)
    }

    /// Hide what is on the layers that aren't shown, and show the rest: after a layer's
    /// switch changes, and whenever the block is read or made. Nothing for a block
    /// without layers.
    pub fn apply_layers(&mut self) {
        if !self.has_layers() {
            return;
        }
        let shown: Vec<bool> = self.layers.iter().map(|l| l.shown).collect();
        for (item, layer) in self.items.iter_mut().zip(&self.item_layers) {
            item.hidden = !shown[usize::from(*layer)];
        }
        for (fill, layer) in self.fills.iter_mut().zip(&self.fill_layers) {
            fill.hidden = !shown[usize::from(*layer)];
        }
    }

    /// Whether the block's `k`th text is shown (its layer is, or the block has no layers).
    pub fn text_shown(&self, k: usize) -> bool {
        if !self.has_layers() {
            return true;
        }
        self.text_layers
            .get(k)
            .is_none_or(|layer| self.layers[usize::from(*layer)].shown)
    }

    /// The texts the block's copies show, each with its place among the block's texts.
    pub fn shown_texts(&self) -> impl Iterator<Item = (usize, &crate::texts::SketchText)> {
        let texts = self.texts.iter().enumerate();
        texts.filter(|(k, _)| self.text_shown(*k))
    }

    /// Show all the block holds and forget which layer each thing was on: a block that is
    /// changed here has none.
    pub fn clear_layers(&mut self) {
        if self.has_layers() {
            for layer in &mut self.layers {
                layer.shown = true;
            }
            self.apply_layers();
        }
        self.layers.clear();
        self.item_layers.clear();
        self.fill_layers.clear();
        self.text_layers.clear();
    }

    /// Whether the block keeps relations and dimensions, so its copies can take values.
    pub fn is_parametric(&self) -> bool {
        self.sketch.is_some()
    }

    /// The lasting id of the block's `k`th curve.
    pub fn curve_id(&self, k: usize) -> u32 {
        match self.curve_ids.get(k) {
            Some(id) if self.curve_ids.len() == self.items.len() => *id,
            _ => k as u32,
        }
    }

    /// Where the curve with lasting id `id` is among the block's curves.
    pub fn curve_index(&self, id: u32) -> Option<usize> {
        if self.curve_ids.len() == self.items.len() {
            self.curve_ids.iter().position(|x| *x == id)
        } else {
            Some(id as usize).filter(|k| *k < self.items.len())
        }
    }

    /// Give the block's curves these lasting ids, curve for curve; a curve without one (new
    /// to the block) gets one that neither a curve of `before` nor any in `ids` has.
    pub fn set_curve_ids(&mut self, before: &Block, ids: &[Option<u32>]) {
        let mut next = (0..before.items.len())
            .map(|k| before.curve_id(k))
            .chain(ids.iter().flatten().copied())
            .max()
            .map_or(0, |top| top.saturating_add(1));
        let mut used = std::collections::BTreeSet::new();
        let ids: Vec<u32> = ids
            .iter()
            .map(|id| match id {
                Some(id) if used.insert(*id) => *id,
                _ => {
                    let id = next;
                    next = next.saturating_add(1);
                    id
                }
            })
            .collect();
        let by_place = ids.iter().enumerate().all(|(k, id)| *id == k as u32);
        self.curve_ids = if by_place { Vec::new() } else { ids };
    }

    /// The curves and fills a copy showing `set` is drawn with: the set's, or the block's
    /// own for [`AS_DRAWN`] and for a set that is gone.
    pub fn drawn(&self, set: u32) -> (&[BlockItem], &[Fill]) {
        match self.sets.get(&set) {
            Some(s) => (&s.items, &s.fills),
            None => (&self.items, &self.fills),
        }
    }

    /// The extent of the block drawn with `set`, in its own coordinates.
    pub fn bounds_of(&self, set: u32) -> crate::Bounds {
        let mut b = crate::Bounds::EMPTY;
        for item in self.drawn(set).0.iter().filter(|i| !i.hidden) {
            let s = item.shape.bounds();
            b.include(s.min);
            b.include(s.max);
        }
        b
    }

    /// The block's types, in their order.
    pub fn types(&self) -> Vec<(u32, &ValueSet)> {
        let mut types: Vec<(u32, &ValueSet)> = self
            .sets
            .iter()
            .filter(|(_, s)| s.is_type())
            .map(|(id, s)| (*id, s))
            .collect();
        types.sort_by_key(|(id, s)| (s.order, *id));
        types
    }

    /// The type called `name`.
    pub fn type_named(&self, name: &str) -> Option<u32> {
        self.sets
            .iter()
            .find(|(_, s)| s.is_type() && s.name == name)
            .map(|(id, _)| *id)
    }

    /// The type a copy showing `set` is of: `set` itself when it is a type, the type its
    /// own values change, or none (the block as drawn).
    pub fn type_of(&self, set: u32) -> Option<u32> {
        let s = self.sets.get(&set)?;
        if s.is_type() {
            return Some(set);
        }
        s.base
            .filter(|b| self.sets.get(b).is_some_and(ValueSet::is_type))
    }

    /// Whether a copy showing `set` has values of its own (on top of its type's).
    pub fn has_own_values(&self, set: u32) -> bool {
        self.sets
            .get(&set)
            .is_some_and(|s| !s.is_type() && !s.values.is_empty())
    }

    /// Every value a copy showing `set` is drawn with that the set or its type says (the
    /// sketch says the rest): the type's, with the copy's own over them.
    pub fn values_of(&self, set: u32) -> BTreeMap<VariableId, String> {
        let Some(s) = self.sets.get(&set) else {
            return BTreeMap::new();
        };
        let mut values = match self.type_of(set) {
            Some(t) if t != set => self.sets[&t].values.clone(),
            _ => BTreeMap::new(),
        };
        values.extend(s.values.iter().map(|(v, e)| (*v, e.clone())));
        values
    }

    /// The own values (never a type) that change `base` by exactly `values`, if a copy
    /// already has them. Two copies with the same changes to the same type show one set.
    pub fn own_set_with(
        &self,
        base: Option<u32>,
        values: &BTreeMap<VariableId, String>,
    ) -> Option<u32> {
        self.sets
            .iter()
            .find(|(id, s)| !s.is_type() && self.type_of(**id) == base && s.values == *values)
            .map(|(id, _)| *id)
    }

    /// The order a new type goes in at: after every other.
    pub fn next_type_order(&self) -> u32 {
        self.sets
            .values()
            .filter(|s| s.is_type())
            .map(|s| s.order + 1)
            .max()
            .unwrap_or(0)
    }

    /// An id no set has.
    pub fn free_set_id(&self) -> u32 {
        self.sets.keys().next_back().map_or(1, |k| k + 1)
    }

    /// The block's extent in its own coordinates.
    pub fn bounds(&self) -> crate::Bounds {
        let mut b = crate::Bounds::EMPTY;
        for item in self.items.iter().filter(|i| !i.hidden) {
            let s = item.shape.bounds();
            b.include(s.min);
            b.include(s.max);
        }
        b
    }
}

/// A unit rotor for `degrees`, exact for multiples of 90° (to within
/// [`QUARTER_TURN`](crate::tolerance::QUARTER_TURN)).
pub fn exact_rotor(degrees: f64) -> DVec2 {
    let quarter = degrees / 90.0;
    if (quarter - quarter.round()).abs() <= crate::tolerance::QUARTER_TURN {
        match (quarter.round() as i64).rem_euclid(4) {
            0 => DVec2::X,
            1 => DVec2::Y,
            2 => -DVec2::X,
            _ => -DVec2::Y,
        }
    } else {
        DVec2::from_angle(degrees.to_radians())
    }
}

/// Whether a turn is a whole number of quarter turns: the turns [`exact_rotor`] makes exact.
pub fn is_quarter_turn(degrees: f64) -> bool {
    let q = degrees / 90.0;
    (q - q.round()).abs() <= crate::tolerance::QUARTER_TURN
}

/// How a shape is placed: mirrored across its own vertical axis, scaled, turned, then moved.
/// The one rule for block copies, exported inserts and placed regions, with quarter turns
/// exact (see [`exact_rotor`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Where the origin lands.
    pub at: DVec2,
    /// Rotation in degrees, counter-clockwise.
    pub angle: f64,
    pub scale: f64,
    /// Mirrored across the vertical axis (before rotating).
    pub mirror: bool,
}

impl Placement {
    pub const IDENTITY: Placement = Placement {
        at: DVec2::ZERO,
        angle: 0.0,
        scale: 1.0,
        mirror: false,
    };

    /// The placement whose local x axis lands along the unit direction `x` (and y a
    /// quarter turn on from it, or a quarter turn back when `mirror`), at `at`, unscaled.
    /// An axis-aligned `x` gives an exact quarter turn.
    pub fn from_axes(at: DVec2, x: DVec2, mirror: bool) -> Placement {
        let angle = x.y.atan2(x.x).to_degrees();
        Placement {
            at,
            // Mirroring flips local x; the extra half turn puts it back along `x`.
            angle: if mirror { angle + 180.0 } else { angle },
            scale: 1.0,
            mirror,
        }
    }

    pub fn rotor(&self) -> DVec2 {
        exact_rotor(self.angle)
    }

    /// Where local x and y point in the world (unit length times the scale).
    pub fn axes(&self) -> (DVec2, DVec2) {
        let r = self.rotor() * self.scale;
        if self.mirror {
            (-r, r.perp())
        } else {
            (r, r.perp())
        }
    }

    /// The turn in radians (as arc and text angles are kept).
    pub fn radians(&self) -> f64 {
        self.angle.to_radians()
    }

    /// A local point in the world.
    pub fn apply(&self, p: DVec2) -> DVec2 {
        let p = if self.mirror {
            DVec2::new(-p.x, p.y)
        } else {
            p
        };
        self.at + self.rotor().rotate(p * self.scale)
    }

    /// A world point in local coordinates.
    pub fn invert(&self, w: DVec2) -> DVec2 {
        let r = self.rotor();
        let p = DVec2::new(r.x, -r.y).rotate(w - self.at) / self.scale;
        if self.mirror {
            DVec2::new(-p.x, p.y)
        } else {
            p
        }
    }

    /// The start angle of a placed arc: mirroring reverses it (φ becomes π − φ), and the
    /// turn is added. Its sweep is unchanged.
    pub fn arc_start(&self, start: f64, sweep: f64) -> f64 {
        let start = if self.mirror {
            std::f64::consts::PI - (start + sweep)
        } else {
            start
        };
        start + self.radians()
    }

    /// The start of a placed ellipse's parameter range: mirroring reverses the direction
    /// (t becomes −t); the turn is in the placed major axis.
    pub fn ellipse_start(&self, start: f64, sweep: f64) -> f64 {
        if self.mirror { -(start + sweep) } else { start }
    }

    /// A local shape in the world.
    pub fn shape(&self, s: &Shape) -> Shape {
        match *s {
            Shape::Point(p) => Shape::Point(self.apply(p)),
            Shape::Line { a, b } => Shape::Line {
                a: self.apply(a),
                b: self.apply(b),
            },
            Shape::Circle { center, radius } => Shape::Circle {
                center: self.apply(center),
                radius: radius * self.scale,
            },
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => Shape::Arc {
                center: self.apply(center),
                radius: radius * self.scale,
                start: self.arc_start(start, sweep),
                sweep,
            },
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let c = self.apply(center);
                Shape::Ellipse {
                    center: c,
                    major: self.apply(center + major) - c,
                    minor: minor * self.scale,
                    start: self.ellipse_start(start, sweep),
                    sweep,
                }
            }
            Shape::Bezier { p } => Shape::Bezier {
                p: p.map(|q| self.apply(q)),
            },
        }
    }
}

/// A placed copy of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub block: BlockId,
    /// Where the block's base point lands.
    pub at: DVec2,
    /// Rotation in degrees, counter-clockwise.
    pub angle: f64,
    pub scale: f64,
    /// Mirrored across the block's vertical axis (before rotating).
    pub mirror: bool,
    pub layer: LayerId,
    /// The [`ValueSet`] of a parametric block the copy shows: a type, or its own values
    /// ([`AS_DRAWN`] for the block as it was drawn).
    pub set: u32,
}

impl Instance {
    pub fn new(block: BlockId, at: DVec2) -> Self {
        Self {
            block,
            at,
            angle: 0.0,
            scale: 1.0,
            mirror: false,
            layer: LayerId::DEFAULT,
            set: AS_DRAWN,
        }
    }

    /// How the copy places the block's geometry.
    pub fn placement(&self) -> Placement {
        Placement {
            at: self.at,
            angle: self.angle,
            scale: self.scale,
            mirror: self.mirror,
        }
    }

    /// A block-coordinate point in the world.
    pub fn apply(&self, p: DVec2) -> DVec2 {
        self.placement().apply(p)
    }

    /// A world point in block coordinates.
    pub fn invert(&self, w: DVec2) -> DVec2 {
        self.placement().invert(w)
    }

    /// A block-coordinate shape in the world.
    pub fn apply_shape(&self, s: &Shape) -> Shape {
        self.placement().shape(s)
    }

    /// A block's text in the world, on the copy's layer: moved, turned and scaled with the
    /// copy. In a mirrored copy it reads forwards all the same, over the place its mirror
    /// image would take: it runs the other way from its anchor (left for right), turned
    /// the other way.
    pub fn apply_text(&self, t: &crate::texts::SketchText) -> crate::texts::SketchText {
        use crate::texts::TextAlign;
        let mut t = t.clone();
        t.at = self.apply(t.at);
        t.height *= self.scale;
        t.wrap = t.wrap.map(|w| w * self.scale);
        t.layer = self.layer;
        if self.mirror {
            t.angle = self.angle - t.angle;
            t.align = match t.align {
                TextAlign::Left => TextAlign::Right,
                TextAlign::Right => TextAlign::Left,
                TextAlign::Center => TextAlign::Center,
            };
        } else {
            t.angle += self.angle;
        }
        t
    }

    /// A block's fill in the world, on the copy's layer: its seed and its hatch go with the
    /// copy (the pattern turns and mirrors with it, and a model pattern scales with it).
    pub fn apply_fill(&self, f: &Fill) -> Fill {
        let mut f = f.clone();
        f.seed = self.apply(f.seed);
        f.layer = self.layer;
        f.path = None;
        if let FillKind::Hatch(h) = &mut f.kind {
            h.origin = self.apply(h.origin);
            let angle = if self.mirror {
                180.0 - h.angle
            } else {
                h.angle
            };
            h.angle = (angle + self.angle).rem_euclid(360.0);
            if h.model {
                h.scale *= self.scale;
            }
        }
        f
    }

    /// A world fill in block coordinates (the inverse of [`apply_fill`](Self::apply_fill)),
    /// without its boundary, layer and order.
    pub fn invert_fill(&self, f: &Fill) -> Fill {
        let mut f = f.clone();
        f.seed = self.invert(f.seed);
        f.boundary.clear();
        f.layer = LayerId::DEFAULT;
        f.order = 0;
        f.path = f.path.map(|_| SHAPE_FILL);
        if let FillKind::Hatch(h) = &mut f.kind {
            h.origin = self.invert(h.origin);
            let angle = h.angle - self.angle;
            h.angle = if self.mirror { 180.0 - angle } else { angle }.rem_euclid(360.0);
            if h.model {
                h.scale /= self.scale;
            }
        }
        f
    }

    /// A world shape in block coordinates (the inverse of [`apply_shape`](Self::apply_shape)).
    pub fn invert_shape(&self, s: &Shape) -> Shape {
        match *s {
            Shape::Point(p) => Shape::Point(self.invert(p)),
            Shape::Line { a, b } => Shape::Line {
                a: self.invert(a),
                b: self.invert(b),
            },
            Shape::Circle { center, radius } => Shape::Circle {
                center: self.invert(center),
                radius: radius / self.scale,
            },
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let start = start - self.angle.to_radians();
                let start = if self.mirror {
                    std::f64::consts::PI - (start + sweep)
                } else {
                    start
                };
                Shape::Arc {
                    center: self.invert(center),
                    radius: radius / self.scale,
                    start,
                    sweep,
                }
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let start = if self.mirror { -(start + sweep) } else { start };
                let c = self.invert(center);
                Shape::Ellipse {
                    center: c,
                    major: self.invert(center + major) - c,
                    minor: minor / self.scale,
                    start,
                    sweep,
                }
            }
            Shape::Bezier { p } => Shape::Bezier {
                p: p.map(|q| self.invert(q)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_place_exactly_and_mirrored_arcs_reverse() {
        let p = Placement {
            at: DVec2::new(10.0, 20.0),
            angle: 90.0,
            scale: 2.0,
            mirror: false,
        };
        assert_eq!(p.apply(DVec2::new(1.0, 0.0)), DVec2::new(10.0, 22.0));
        assert_eq!(p.apply(DVec2::new(0.0, 1.0)), DVec2::new(8.0, 20.0));
        assert_eq!(
            p.invert(p.apply(DVec2::new(3.0, -4.0))),
            DVec2::new(3.0, -4.0)
        );
        assert!(is_quarter_turn(270.0) && !is_quarter_turn(45.0));
        // One rule: a turn a hair off a quarter (typed, or worked out) is one, and exact.
        for (deg, quarter) in [
            (90.0 + 5e-8, true),
            (-180.0 - 5e-8, true),
            (90.0 + 1e-6, false),
        ] {
            assert_eq!(is_quarter_turn(deg), quarter, "{deg}");
            let r = exact_rotor(deg);
            assert_eq!(r.x == 0.0 || r.y == 0.0, quarter, "{deg}: {r}");
        }
        let m = Placement {
            mirror: true,
            ..Placement::IDENTITY
        };
        let arc = Shape::Arc {
            center: DVec2::ZERO,
            radius: 1.0,
            start: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        };
        // A quarter arc from +x to +y, mirrored across y, runs from +y to −x.
        let Shape::Arc { start, sweep, .. } = m.shape(&arc) else {
            panic!("an arc")
        };
        assert!((start - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(sweep, std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn a_placement_from_axes_turns_quarter_turns_exactly() {
        let at = DVec2::new(1234.5, -678.25);
        let p = DVec2::new(3.5, 7.25);
        // Up the y axis: local x → +y, local y → −x, bit for bit.
        let up = Placement::from_axes(at, DVec2::Y, false);
        assert_eq!(up.apply(p), at + DVec2::new(-7.25, 3.5));
        assert_eq!(up.axes(), (DVec2::Y, -DVec2::X));
        // Along −x, mirrored (local y runs −x.perp() = +y): x → −x, y → +y.
        let back = Placement::from_axes(at, -DVec2::X, true);
        assert_eq!(back.apply(p), at + DVec2::new(-3.5, 7.25));
        assert_eq!(back.axes(), (-DVec2::X, DVec2::Y));
        // Every axis direction, either hand, lands its axes exactly.
        for x in [DVec2::X, DVec2::Y, -DVec2::X, -DVec2::Y] {
            for mirror in [false, true] {
                let (ax, ay) = Placement::from_axes(at, x, mirror).axes();
                assert_eq!(ax, x);
                assert_eq!(ay, if mirror { -x.perp() } else { x.perp() });
            }
        }
        // Off the axes, it is the rotation to `x`.
        let d = DVec2::new(3.0, 4.0) / 5.0;
        let (ax, ay) = Placement::from_axes(at, d, true).axes();
        assert!(close(ax, d) && close(ay, -d.perp()));
    }

    fn close(a: DVec2, b: DVec2) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn transforms_round_trip() {
        let mut i = Instance::new(BlockId(1), DVec2::new(100.0, 50.0));
        i.angle = 90.0;
        i.scale = 2.0;
        assert!(close(
            i.apply(DVec2::new(10.0, 0.0)),
            DVec2::new(100.0, 70.0)
        ));
        i.mirror = true;
        assert!(close(
            i.apply(DVec2::new(10.0, 0.0)),
            DVec2::new(100.0, 30.0)
        ));
        for p in [DVec2::new(3.0, -4.0), DVec2::new(-7.5, 2.25)] {
            assert!(close(i.invert(i.apply(p)), p));
        }
        // A quarter arc from 0° to 90°, mirrored then turned 90°: its ends follow its points.
        let arc = Shape::Arc {
            center: DVec2::ZERO,
            radius: 5.0,
            start: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        };
        let world = i.apply_shape(&arc);
        let Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } = world
        else {
            panic!()
        };
        let ends = [
            center + DVec2::from_angle(start) * radius,
            center + DVec2::from_angle(start + sweep) * radius,
        ];
        for p in [DVec2::new(5.0, 0.0), DVec2::new(0.0, 5.0)] {
            assert!(ends.iter().any(|e| close(*e, i.apply(p))), "{ends:?}");
        }
        assert_eq!(i.invert_shape(&world), arc);
    }

    #[test]
    fn blocks_and_copies_in_a_document() {
        use crate::{Document, History};
        let mut doc = Document::new();
        let mut history = History::default();
        let chair = Block {
            name: "Chair".into(),
            items: vec![BlockItem {
                under: false,
                hidden: false,
                shape: Shape::Line {
                    a: DVec2::new(-200.0, 0.0),
                    b: DVec2::new(200.0, 0.0),
                },
                style: LineKind::Solid,
                appearance: Appearance::default(),
            }],
            ..Default::default()
        };
        doc.begin();
        let b = doc.add_block(chair);
        let mut i = Instance::new(b, DVec2::new(1000.0, 500.0));
        i.angle = 90.0;
        let id = doc.add_instance(i).unwrap();
        history.push(doc.commit("Place"));
        assert_eq!(doc.block_named("chair"), Some(b));
        let items = doc.instance_items(id);
        assert_eq!(
            items[0].shape,
            Shape::Line {
                a: DVec2::new(1000.0, 300.0),
                b: DVec2::new(1000.0, 700.0)
            }
        );
        assert!(
            doc.add_instance(Instance::new(BlockId(99), DVec2::ZERO))
                .is_err()
        );
        // Deleting the block deletes its copies; undo brings both back.
        doc.begin();
        doc.remove_block(b);
        history.push(doc.commit("Delete block"));
        assert!(doc.instance(id).is_none());
        history.undo(&mut doc);
        assert!(doc.instance(id).is_some() && doc.block(b).is_some());
    }
}
