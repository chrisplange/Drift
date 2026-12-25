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

/// A number an array is set by (mm, degrees or a count), and the expression it comes from,
/// if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Amount {
    pub value: f64,
    pub expr: Option<String>,
}

impl Amount {
    pub fn new(value: f64) -> Self {
        Self { value, expr: None }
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
    },
    /// Turned about a center, over `angle` degrees (360: evenly round the full circle, the
    /// last one step short of the source).
    Circular {
        center: [Amount; 2],
        count: Amount,
        angle: Amount,
    },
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

/// An array of curves and block copies.
#[derive(Clone, Debug, PartialEq)]
pub struct Array {
    /// The curves copied (their fills go with them), and the block copies.
    pub source: Vec<EntityId>,
    pub blocks: Vec<InstanceId>,
    pub layout: ArrayLayout,
    pub base: ArrayBase,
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

/// An array's layout worked out: how many places, and the step from each to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steps {
    pub count: u32,
    pub step: Step,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(DVec2),
    /// Degrees about a center.
    Turn {
        center: DVec2,
        degrees: f64,
    },
}

impl Steps {
    /// Where place `k` (0: the source's own) takes the source.
    pub fn placement(&self, k: u32) -> Placement {
        let mut place = Placement::IDENTITY;
        match self.step {
            Step::Move(d) => place.at = d * f64::from(k),
            Step::Turn { center, degrees } => {
                place.angle = degrees * f64::from(k);
                place.at = center - exact_rotor(place.angle).rotate(center);
            }
        }
        place
    }

    /// Where place `k` takes the point `p` (quarter turns exact).
    pub fn point(&self, k: u32, p: DVec2) -> DVec2 {
        match self.step {
            Step::Move(d) => p + d * f64::from(k),
            Step::Turn { center, degrees } => {
                center + exact_rotor(degrees * f64::from(k)).rotate(p - center)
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

fn positive(a: &Amount, what: &str) -> Result<f64, String> {
    if a.value.is_finite() && a.value > tolerance::NONE {
        Ok(a.value)
    } else {
        Err(format!("the {what} must be more than 0"))
    }
}

impl ArrayLayout {
    /// The numbers it is set by.
    pub fn amounts_mut(&mut self) -> Vec<(&mut Amount, crate::Kind)> {
        use crate::Kind::{Angle, Length, Number};
        match self {
            ArrayLayout::Linear {
                direction, sizing, ..
            } => {
                let [a, b] = match sizing {
                    Sizing::Spacing { count, spacing } => [(count, Number), (spacing, Length)],
                    Sizing::Length { count, length } => [(count, Number), (length, Length)],
                    Sizing::Fill { most, length } => [(most, Length), (length, Length)],
                };
                vec![(direction, Angle), a, b]
            }
            ArrayLayout::Circular {
                center: [x, y],
                count,
                angle,
            } => vec![(x, Length), (y, Length), (count, Number), (angle, Angle)],
        }
    }

    pub fn amounts(&self) -> Vec<Amount> {
        let mut own = self.clone();
        own.amounts_mut()
            .into_iter()
            .map(|(a, _)| a.clone())
            .collect()
    }

    /// The layout worked out for a source `extent` long in the direction of the row, or why
    /// it can't be made. (The extent matters only to clear gaps.)
    pub fn steps(&self, extent: impl Fn(DVec2) -> f64) -> Result<Steps, String> {
        if self.amounts().iter().any(|a| !a.value.is_finite()) {
            return Err("a value isn't a number".into());
        }
        match self {
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
            } => {
                let along = exact_rotor(direction.value);
                let own = if *clear { extent(along) } else { 0.0 };
                let (count, step) = match sizing {
                    Sizing::Spacing { count, spacing } => {
                        let step = spacing.value + own;
                        // (Backwards is a row the other way; a clear gap may be negative, to
                        // overlap, but not so far as to turn the row round.)
                        if step.abs() <= tolerance::NONE || (*clear && step < 0.0) {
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
                };
                Ok(Steps {
                    count,
                    step: Step::Move(along * step),
                })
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
                let full = (turn.abs() / 90.0 - 4.0).abs() <= tolerance::QUARTER_TURN;
                let gaps = if full { count } else { count.max(2) - 1 };
                Ok(Steps {
                    count,
                    step: Step::Turn {
                        center: DVec2::new(center[0].value, center[1].value),
                        degrees: turn / f64::from(gaps),
                    },
                })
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
        }
    }

    fn step(l: &ArrayLayout) -> (u32, f64) {
        let s = l.steps(|_| 30.0).unwrap();
        match s.step {
            Step::Move(d) => (s.count, d.x),
            Step::Turn { degrees, .. } => (s.count, degrees),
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
