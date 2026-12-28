//! Arrays: copies of a source set out in a row or round a center, made from it and following
//! it (#874). The copies are ordinary curves, fills and block copies the array owns, recorded
//! by key ([`ArrayMade`]) so regenerating updates the same ones instead of making new ones, as
//! offsets do ([`crate::offsets`]). The source stays ordinary geometry; the copies are placed
//! after the solve and are no part of it. The generator is `drift_geom::arrays`.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;

use crate::blocks::{InstanceId, Placement, exact_rotor};
use crate::document::EntityId;
use crate::drafting::FillId;
use crate::paths::PathId;
use crate::tolerance;

/// Stable identifier of an array, "A3" (every small letter names something else).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArrayId(pub u32);

impl std::fmt::Display for ArrayId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "A{}", self.0)
    }
}

/// A number an array is set by (mm, degrees or a count), or a wall's height or an opening's
/// sill (mm), and the expression it comes from, if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Amount {
    pub value: f64,
    pub expr: Option<String>,
}

impl Amount {
    pub fn new(value: f64) -> Self {
        Self { value, expr: None }
    }

    /// Whether it can be a wall's height.
    pub fn is_height(&self) -> bool {
        self.value > 0.0 && self.value.is_finite()
    }

    /// Whether it can be an opening's sill: on the floor or over it.
    pub fn is_sill(&self) -> bool {
        self.value >= 0.0 && self.value.is_finite()
    }
}

impl From<f64> for Amount {
    fn from(value: f64) -> Self {
        Self::new(value)
    }
}

/// How many places a row has and how far apart they are. The source stands at the first.
#[derive(Clone, Debug, PartialEq)]
pub enum Sizing {
    /// So many, so far apart.
    Spacing { count: Amount, spacing: Amount },
    /// So many, evenly over a length: from the first to the last.
    Length { count: Amount, length: Amount },
    /// As many as it takes to fill the length evenly, no further apart than `most`.
    Fill { most: Amount, length: Amount },
}

/// How an array's copies are set out.
#[derive(Clone, Debug, PartialEq)]
pub enum ArrayLayout {
    /// In a row, `direction` degrees from the x axis. With `clear`, a spacing is the gap left
    /// between one copy and the next, not the distance from center to center.
    Linear {
        direction: Amount,
        sizing: Sizing,
        clear: bool,
        /// The whole row repeated in a second direction, for a grid.
        across: Option<Across>,
    },
    /// Turned about a center, over `angle` degrees (360: evenly round the full circle, the
    /// last one step short of the source).
    Circular {
        center: [Amount; 2],
        count: Amount,
        angle: Amount,
    },
    /// Along a chain of curves: from where the path is nearest the source's base point on,
    /// each copy lying to the path as the source does. They end where an open path does.
    Path {
        path: Vec<EntityId>,
        /// Against the way the chain is listed.
        reverse: bool,
        sizing: PathSizing,
        /// The copies turn with the path; else they stay as the source is.
        align: bool,
    },
}

/// What an array along a path is sized by.
#[derive(Clone, Debug, PartialEq)]
pub enum PathSizing {
    /// A distance along the path from each to the next, as many as fit up to a count.
    Spacing { count: Amount, spacing: Amount },
    /// So many, evenly over what there is of the path.
    Even { count: Amount },
    /// As many as it takes for them to be no further apart than this, evenly.
    Fill { most: Amount },
}

impl PathSizing {
    /// How many places there are on `room` of a path from the source on, or all round a
    /// closed one, and how far along it each is from the last.
    pub fn places(&self, room: f64, closed: bool) -> Result<(u32, f64), String> {
        // (By rounding just short of the last place, it has it.)
        const NEAR: f64 = 1e-6;
        let none = room <= tolerance::NONE;
        Ok(match self {
            PathSizing::Spacing { count, spacing } => {
                let step = positive(spacing, "spacing")?;
                let most = places(count)?;
                let fit = if closed {
                    (room / step - NEAR).ceil().max(1.0)
                } else {
                    (room / step + NEAR).floor() + 1.0
                };
                (fit.min(f64::from(most)) as u32, step)
            }
            PathSizing::Even { count } => {
                let n = places(count)?;
                if none || n == 1 {
                    (1, 0.0)
                } else {
                    (n, room / f64::from(if closed { n } else { n - 1 }))
                }
            }
            PathSizing::Fill { most } => {
                let most = positive(most, "spacing")?;
                if none {
                    return Ok((1, 0.0));
                }
                let gaps = (room / most - NEAR).ceil().max(1.0);
                let n = if closed { gaps } else { gaps + 1.0 };
                (places(&Amount::new(n))?, room / gaps)
            }
        })
    }

    fn amounts_mut(&mut self) -> Vec<(&mut Amount, crate::Kind)> {
        use crate::Kind::{Length, Number};
        match self {
            PathSizing::Spacing { count, spacing } => vec![(count, Number), (spacing, Length)],
            PathSizing::Even { count } => vec![(count, Number)],
            PathSizing::Fill { most } => vec![(most, Length)],
        }
    }

    /// The distance it is set by, if it is by one.
    pub fn spacing_mut(&mut self) -> Option<&mut Amount> {
        match self {
            PathSizing::Spacing { spacing, .. } => Some(spacing),
            PathSizing::Fill { most } => Some(most),
            PathSizing::Even { .. } => None,
        }
    }
}

/// The second direction of a grid: how its rows are set out.
#[derive(Clone, Debug, PartialEq)]
pub struct Across {
    /// Degrees from the row's own direction, so a grid turns with it.
    pub angle: Amount,
    pub sizing: Sizing,
    pub clear: bool,
}

/// The point of the source an array is set out by, on the canvas: what the pointer carries,
/// and where its handles are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrayBase {
    /// A point of the source.
    Point(EntityId),
    /// This far from the middle of the source's box.
    Middle(DVec2),
}

impl Default for ArrayBase {
    fn default() -> Self {
        Self::Middle(DVec2::ZERO)
    }
}

/// The points of the drawing an array is tied to, each setting what of its layout it stands
/// for: the point moves, and the array with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArrayTies {
    /// A ring's center.
    pub center: Option<EntityId>,
    /// Where a row's last copy has its base point: the row's direction and length.
    pub end: Option<EntityId>,
    /// The same of a grid's second direction, by its last row.
    pub across: Option<EntityId>,
}

impl ArrayTies {
    pub fn points(&self) -> impl Iterator<Item = EntityId> + use<> {
        [self.center, self.end, self.across].into_iter().flatten()
    }

    pub fn each_mut(&mut self) -> [(ArrayTie, &mut Option<EntityId>); 3] {
        [
            (ArrayTie::Center, &mut self.center),
            (ArrayTie::End, &mut self.end),
            (ArrayTie::Across, &mut self.across),
        ]
    }
}

/// Which part of an array is tied to a point (see [`ArrayTies`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrayTie {
    Center,
    End,
    Across,
}

/// Which kind of array a layout is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArrayKind {
    Linear,
    Circular,
    Path,
}

/// What an array was when it was last another kind than it is now: made that kind again, it
/// goes back to this.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayWas {
    pub layout: ArrayLayout,
    pub ties: ArrayTies,
    /// The dimensions that went as it changed.
    pub dims: Vec<crate::PropertyDim>,
    /// The corners of the box its source had, so a center kept here goes along with a source
    /// moved since.
    pub source_box: [DVec2; 2],
}

/// What an array last was as each kind it has been. Kept while the drawing is open, and undone
/// with the rest, but not part of its content: files don't have it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArrayKinds(pub BTreeMap<ArrayKind, ArrayWas>);

/// An array of curves and block copies.
#[derive(Clone, Debug, PartialEq)]
pub struct Array {
    /// The curves copied (their fills go with them), and the block copies.
    pub source: Vec<EntityId>,
    pub blocks: Vec<InstanceId>,
    pub layout: ArrayLayout,
    pub base: ArrayBase,
    pub ties: ArrayTies,
    /// The places left empty (1 is the first copy).
    pub skip: BTreeSet<u32>,
    /// What the array made, by key.
    pub made: ArrayMade,
}

/// What an array generated: for each place (1 is the first copy) and thing of the source,
/// its copy there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArrayMade {
    pub curves: BTreeMap<(u32, EntityId), EntityId>,
    pub points: BTreeMap<(u32, EntityId), EntityId>,
    pub blocks: BTreeMap<(u32, InstanceId), InstanceId>,
    pub fills: BTreeMap<(u32, FillId), FillId>,
    pub paths: BTreeMap<(u32, PathId), PathId>,
}

impl ArrayMade {
    /// Every entity it holds: curves, then points.
    pub fn entities(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.curves.values().chain(self.points.values()).copied()
    }

    /// Nothing drawn: no curve and no block copy.
    pub fn is_empty(&self) -> bool {
        self.curves.is_empty() && self.blocks.is_empty()
    }
}

/// The most places an array may have, the source's among them.
pub const MOST_PLACES: u32 = 2000;

/// A place's number is its place along its row, and so many more for each row after the first
/// (20003 is place 3 of row 2, both from 0). So a place keeps its number as the counts change.
/// Files hold these numbers: this can't change.
const ROW: u32 = 10_000;
const _: () = assert!(MOST_PLACES < ROW, "a row's places run into the next's");

/// The number of place `along` its row, in row `row`.
pub fn place_at(along: u32, row: u32) -> u32 {
    row * ROW + along
}

/// A place's own place along its row, and its row (both from 0: the source is at 0, 0).
pub fn place_of(place: u32) -> (u32, u32) {
    (place % ROW, place / ROW)
}

/// An array's layout worked out: how many places, and the step from each to the next; and for
/// a grid, how many rows, and the move from each to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Steps {
    pub count: u32,
    pub step: Step,
    pub rows: u32,
    pub across: DVec2,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Move(DVec2),
    /// Degrees about a center.
    Turn {
        center: DVec2,
        degrees: f64,
    },
    /// Each somewhere of its own on a path.
    Path(std::sync::Arc<PathPlaces>),
}

/// The places along a path: where on it the source is, and for each copy where it is and how
/// far it is turned from the source (degrees).
#[derive(Clone, Debug, PartialEq)]
pub struct PathPlaces {
    pub from: DVec2,
    pub at: Vec<(DVec2, f64)>,
}

impl PathPlaces {
    fn get(&self, k: u32) -> (DVec2, f64) {
        (k.checked_sub(1)
            .and_then(|k| self.at.get(k as usize))
            .copied())
        .unwrap_or((self.from, 0.0))
    }
}

impl Steps {
    /// One row, or a ring.
    pub fn row(count: u32, step: Step) -> Self {
        Self {
            count,
            step,
            rows: 1,
            across: DVec2::ZERO,
        }
    }

    /// How many places there are, the source's too.
    pub fn total(&self) -> u32 {
        self.count.saturating_mul(self.rows)
    }

    /// Every place but the source's, row by row.
    pub fn places(&self) -> impl Iterator<Item = u32> + use<> {
        let count = self.count;
        (0..self.rows)
            .flat_map(move |row| (0..count).map(move |k| place_at(k, row)))
            .filter(|k| *k != 0)
    }

    /// Whether there is a copy at `place` (but for those left out).
    pub fn has(&self, place: u32) -> bool {
        let (along, row) = place_of(place);
        place != 0 && along < self.count && row < self.rows
    }

    /// Where place `k` (0: the source's own) takes the source.
    pub fn placement(&self, k: u32) -> Placement {
        let mut place = Placement::IDENTITY;
        let (k, row) = place_of(k);
        match &self.step {
            Step::Move(d) => place.at = *d * f64::from(k) + self.across * f64::from(row),
            Step::Turn { center, degrees } => {
                place.angle = *degrees * f64::from(k);
                place.at = *center - exact_rotor(place.angle).rotate(*center);
            }
            Step::Path(p) => {
                let (at, angle) = p.get(k);
                place.angle = angle;
                place.at = at - exact_rotor(angle).rotate(p.from);
            }
        }
        place
    }

    /// Where place `k` takes the point `p` (quarter turns exact).
    pub fn point(&self, k: u32, p: DVec2) -> DVec2 {
        let (k, row) = place_of(k);
        match &self.step {
            Step::Move(d) => p + *d * f64::from(k) + self.across * f64::from(row),
            Step::Turn { center, degrees } => {
                *center + exact_rotor(degrees * f64::from(k)).rotate(p - *center)
            }
            Step::Path(path) => {
                let (at, angle) = path.get(k);
                at + exact_rotor(angle).rotate(p - path.from)
            }
        }
    }
}

/// A count as typed or worked out, as a whole number of places: what is over is dropped
/// (`Width / 400 mm` is as many as fit).
fn places(count: &Amount) -> Result<u32, String> {
    let n = (count.value + 1e-6).floor();
    if !n.is_finite() || n < 1.0 {
        return Err("the count must be at least 1".into());
    }
    if n > f64::from(MOST_PLACES) {
        return Err(format!("the count can't be more than {MOST_PLACES}"));
    }
    Ok(n as u32)
}

fn full_circle(degrees: f64) -> bool {
    (degrees.abs() / 90.0 - 4.0).abs() <= tolerance::QUARTER_TURN
}

fn positive(a: &Amount, what: &str) -> Result<f64, String> {
    if a.value.is_finite() && a.value > tolerance::NONE {
        Ok(a.value)
    } else {
        Err(format!("the {what} must be more than 0"))
    }
}

impl Sizing {
    /// The numbers it is set by.
    fn amounts_mut(&mut self) -> [(&mut Amount, crate::Kind); 2] {
        use crate::Kind::{Length, Number};
        match self {
            Sizing::Spacing { count, spacing } => [(count, Number), (spacing, Length)],
            Sizing::Length { count, length } => [(count, Number), (length, Length)],
            Sizing::Fill { most, length } => [(most, Length), (length, Length)],
        }
    }

    /// How many places a row so sized has, and how far each is from the last, for a source
    /// `own` long along it (0 unless the spacing is a clear gap).
    fn row(&self, clear: bool, own: f64) -> Result<(u32, f64), String> {
        Ok(match self {
            Sizing::Spacing { count, spacing } => {
                let step = spacing.value + own;
                // (Backwards is a row the other way; a clear gap may be negative, to
                // overlap, but not so far as to turn the row round.)
                if step.abs() <= tolerance::NONE || (clear && step < 0.0) {
                    return Err("the spacing leaves the copies on top of each other".into());
                }
                (places(count)?, step)
            }
            Sizing::Length { count, length } => {
                let length = positive(length, "length")?;
                let n = places(count)?;
                (n, length / f64::from(n.max(2) - 1))
            }
            Sizing::Fill { most, length } => {
                let length = positive(length, "length")?;
                let most = most.value + own;
                if most <= tolerance::NONE {
                    return Err("the spacing must be more than 0".into());
                }
                let gaps = (length / most - 1e-6).ceil().max(1.0);
                (places(&Amount::new(gaps + 1.0))?, length / gaps)
            }
        })
    }
}

impl ArrayLayout {
    pub fn kind(&self) -> ArrayKind {
        match self {
            ArrayLayout::Linear { .. } => ArrayKind::Linear,
            ArrayLayout::Circular { .. } => ArrayKind::Circular,
            ArrayLayout::Path { .. } => ArrayKind::Path,
        }
    }

    /// The numbers it is set by.
    pub fn amounts_mut(&mut self) -> Vec<(&mut Amount, crate::Kind)> {
        use crate::Kind::{Angle, Length, Number};
        match self {
            ArrayLayout::Linear {
                direction,
                sizing,
                across,
                ..
            } => {
                let mut out = vec![(direction, Angle)];
                out.extend(sizing.amounts_mut());
                if let Some(a) = across {
                    out.push((&mut a.angle, Angle));
                    out.extend(a.sizing.amounts_mut());
                }
                out
            }
            ArrayLayout::Circular {
                center: [x, y],
                count,
                angle,
            } => vec![(x, Length), (y, Length), (count, Number), (angle, Angle)],
            ArrayLayout::Path { sizing, .. } => sizing.amounts_mut(),
        }
    }

    pub fn amounts(&self) -> Vec<Amount> {
        let mut own = self.clone();
        own.amounts_mut()
            .into_iter()
            .map(|(a, _)| a.clone())
            .collect()
    }

    /// The numbers a point tied as `tie` sets: a center's two, or a row's angle and length.
    /// None if there is no such thing in it (a row sized by its spacing has no end to tie).
    pub fn tied_mut(&mut self, tie: ArrayTie) -> Option<[&mut Amount; 2]> {
        fn row<'a>(angle: &'a mut Amount, sizing: &'a mut Sizing) -> Option<[&'a mut Amount; 2]> {
            match sizing {
                Sizing::Length { length, .. } | Sizing::Fill { length, .. } => {
                    Some([angle, length])
                }
                Sizing::Spacing { .. } => None,
            }
        }
        match (self, tie) {
            (ArrayLayout::Circular { center: [x, y], .. }, ArrayTie::Center) => Some([x, y]),
            (
                ArrayLayout::Linear {
                    direction, sizing, ..
                },
                ArrayTie::End,
            ) => row(direction, sizing),
            (
                ArrayLayout::Linear {
                    across: Some(x), ..
                },
                ArrayTie::Across,
            ) => row(&mut x.angle, &mut x.sizing),
            _ => None,
        }
    }

    /// Whether it has what `target` shows of its array.
    pub fn has(&self, target: crate::PropertyRef) -> bool {
        match target {
            crate::PropertyRef::ArrayRow { across, .. } => self.has_row(across),
            crate::PropertyRef::ArrayAngle(_) => matches!(self, ArrayLayout::Circular { .. }),
            _ => false,
        }
    }

    /// Whether it is a ring round the full circle, its copies as far from each other all the
    /// way.
    pub fn is_full_circle(&self) -> bool {
        matches!(self, ArrayLayout::Circular { angle, .. } if full_circle(angle.value))
    }

    /// Whether it has a row in its first direction (a ring has none), or its second.
    pub fn has_row(&self, second: bool) -> bool {
        matches!(self, ArrayLayout::Linear { across, .. } if !second || across.is_some())
    }

    /// Whether a spacing is a clear gap, so that it goes by the size of the source.
    pub fn sized_by_source(&self) -> bool {
        match self {
            ArrayLayout::Linear { clear, across, .. } => {
                *clear || across.as_ref().is_some_and(|x| x.clear)
            }
            ArrayLayout::Circular { .. } | ArrayLayout::Path { .. } => false,
        }
    }

    /// The curves of the path it goes along (none for any other).
    pub fn path(&self) -> &[EntityId] {
        match self {
            ArrayLayout::Path { path, .. } => path,
            _ => &[],
        }
    }

    /// The layout worked out for a source `extent` long in the direction of the row, or why
    /// it can't be made. (The extent matters only to clear gaps.) One along a path is worked
    /// out on the path: `drift_geom::arrays::steps`.
    pub fn steps(&self, extent: impl Fn(DVec2) -> f64) -> Result<Steps, String> {
        if self.amounts().iter().any(|a| !a.value.is_finite()) {
            return Err("a value isn't a number".into());
        }
        match self {
            ArrayLayout::Path { .. } => Err("it has no path".into()),
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
                across,
            } => {
                let row = |degrees: f64, sizing: &Sizing, clear: bool| {
                    let along = exact_rotor(degrees);
                    let own = if clear { extent(along) } else { 0.0 };
                    let (count, step) = sizing.row(clear, own)?;
                    Ok::<_, String>((count, along * step))
                };
                let (count, step) = row(direction.value, sizing, *clear)?;
                let mut steps = Steps::row(count, Step::Move(step));
                if let Some(a) = across {
                    // (Along the row its rows would lie on each other.)
                    if exact_rotor(a.angle.value).y.abs() <= 1e-6 {
                        return Err("the second direction can't run along the first".into());
                    }
                    (steps.rows, steps.across) =
                        row(direction.value + a.angle.value, &a.sizing, a.clear)?;
                    if steps.total() > MOST_PLACES {
                        return Err(format!("the counts can't come to more than {MOST_PLACES}"));
                    }
                }
                Ok(steps)
            }
            ArrayLayout::Circular {
                center,
                count,
                angle,
            } => {
                let count = places(count)?;
                let turn = angle.value;
                if turn.abs() <= tolerance::NONE {
                    return Err("the angle can't be zero".into());
                }
                let gaps = if full_circle(turn) {
                    count
                } else {
                    count.max(2) - 1
                };
                Ok(Steps::row(
                    count,
                    Step::Turn {
                        center: DVec2::new(center[0].value, center[1].value),
                        degrees: turn / f64::from(gaps),
                    },
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(sizing: Sizing, clear: bool) -> ArrayLayout {
        ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing,
            clear,
            across: None,
        }
    }

    fn step(l: &ArrayLayout) -> (u32, f64) {
        let s = l.steps(|_| 30.0).unwrap();
        match s.step {
            Step::Move(d) => (s.count, d.x),
            Step::Turn { degrees, .. } => (s.count, degrees),
            Step::Path(_) => panic!("a path"),
        }
    }

    #[test]
    fn a_row_is_sized_three_ways() {
        let spacing = |c: f64, s: f64| Sizing::Spacing {
            count: c.into(),
            spacing: s.into(),
        };
        assert_eq!(step(&row(spacing(8.0, 100.0), false)), (8, 100.0));
        // A clear gap adds the source's own length.
        assert_eq!(step(&row(spacing(8.0, 100.0), true)), (8, 130.0));
        // As many as fit.
        assert_eq!(step(&row(spacing(7.9, 100.0), false)).0, 7);
        assert_eq!(step(&row(spacing(3.0 - 1e-9, 1.0), false)).0, 3);
        let length = Sizing::Length {
            count: 5.0.into(),
            length: 1000.0.into(),
        };
        assert_eq!(step(&row(length, false)), (5, 250.0));
        let fill = |most: f64, length: f64| Sizing::Fill {
            most: most.into(),
            length: length.into(),
        };
        assert_eq!(step(&row(fill(400.0, 1000.0), false)), (4, 1000.0 / 3.0));
        // A length the spacing divides exactly gets no copy more.
        assert_eq!(step(&row(fill(250.0, 1000.0), false)), (5, 250.0));
        assert_eq!(step(&row(fill(170.0, 1000.0), true)), (6, 200.0));
    }

    #[test]
    fn what_cant_be_made_says_why() {
        let bad = |s: Sizing, clear| row(s, clear).steps(|_| 30.0).is_err();
        let spacing = |c: f64, s: f64| Sizing::Spacing {
            count: c.into(),
            spacing: s.into(),
        };
        assert!(bad(spacing(0.0, 10.0), false));
        assert!(bad(spacing(1e9, 10.0), false));
        assert!(bad(spacing(3.0, 0.0), false));
        assert!(bad(spacing(3.0, -30.0), true));
        assert!(bad(spacing(f64::NAN, 10.0), false));
        let fill = Sizing::Fill {
            most: 0.0.into(),
            length: 10.0.into(),
        };
        assert!(bad(fill, false));
    }

    #[test]
    fn a_ring_spreads_round_the_circle_or_over_an_angle() {
        let ring = |count: f64, angle: f64| ArrayLayout::Circular {
            center: [10.0.into(), 0.0.into()],
            count: count.into(),
            angle: angle.into(),
        };
        assert_eq!(step(&ring(4.0, 360.0)), (4, 90.0));
        assert_eq!(step(&ring(4.0, 90.0)), (4, 30.0));
        assert_eq!(step(&ring(4.0, -360.0)), (4, -90.0));
        let s = ring(4.0, 360.0).steps(|_| 0.0).unwrap();
        // Quarter turns are exact, by point and as a placement.
        assert_eq!(s.point(1, DVec2::new(20.0, 0.0)), DVec2::new(10.0, 10.0));
        assert_eq!(
            s.placement(1).apply(DVec2::new(20.0, 0.0)),
            DVec2::new(10.0, 10.0)
        );
        assert_eq!(s.placement(0), Placement::IDENTITY);
    }
}
