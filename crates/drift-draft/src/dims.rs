//! Dimensions as a drawing for CAD keeps them (DWG and DXF R2018): which of its items each is
//! drawn with, what it measures, and what it says. The items stay in the drawing as they are,
//! so a format without dimensions of its own just draws them.

use std::ops::Range;

use drift_core::{DVec2, DimNote, DraftStyle, Units};

/// The dimensions of a drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dims {
    /// The style and units the drawing's dimensions have.
    pub style: DraftStyle,
    pub units: Units,
    /// In the order of their items, which no two share.
    pub list: Vec<Dimension>,
    /// How many of the drawing's dimensions aren't in the list, for nothing in CAD holds them:
    /// they are lines and text only.
    pub drawn: usize,
}

/// One dimension.
#[derive(Clone, Debug, PartialEq)]
pub struct Dimension {
    /// The items it is drawn with.
    pub items: Range<usize>,
    pub what: Measures,
    /// The middle of its text.
    pub text: DVec2,
    /// Where its text is put.
    pub place: TextPlace,
    /// What is written round its value.
    pub note: DimNote,
    /// What goes before all of its text: `Σ` for one an expression sets.
    pub lead: &'static str,
    /// What goes right before its value: `~` for one that is rounded, `-` for an ordinate on
    /// the far side of its origin.
    pub sign: &'static str,
    /// Only measured: its text is in brackets.
    pub driven: bool,
    /// The named style it follows, and how that looks.
    pub named: Option<(String, DraftStyle)>,
    /// How it looks itself.
    pub style: DraftStyle,
}

/// Where a dimension's text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextPlace {
    /// Midway along its line, where CAD puts it by itself.
    Middle,
    /// Moved along its line, or wherever a radius's is.
    Moved,
    /// Off its line, with a leader back to it or without.
    Off { leader: bool },
}

/// What a dimension measures, in the drawing's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measures {
    /// The distance between two points, its line passing through `line`: along that line
    /// (`turn`, radians), or with none straight from one to the other.
    Linear {
        from: DVec2,
        to: DVec2,
        line: DVec2,
        turn: Option<f64>,
    },
    /// The radius of a curve, at the point `on` it.
    Radius { center: DVec2, on: DVec2 },
    /// The diameter of a curve, between two points across it.
    Diameter { ends: [DVec2; 2] },
    /// The angle between two lines, on the side the point `arc` is.
    Angle {
        a: [DVec2; 2],
        b: [DVec2; 2],
        arc: DVec2,
    },
    /// How far `point` is from `origin` in x (or, not `x`, in y), written at `end`.
    Ordinate {
        origin: DVec2,
        point: DVec2,
        end: DVec2,
        x: bool,
    },
}

impl Measures {
    fn scale(&mut self, f: f64) {
        match self {
            Measures::Linear { from, to, line, .. } => {
                for p in [from, to, line] {
                    *p *= f;
                }
            }
            Measures::Radius { center, on } => {
                *center *= f;
                *on *= f;
            }
            Measures::Diameter { ends } => ends.iter_mut().for_each(|p| *p *= f),
            Measures::Angle { a, b, arc } => {
                a.iter_mut().chain(b).chain([arc]).for_each(|p| *p *= f);
            }
            Measures::Ordinate {
                origin, point, end, ..
            } => {
                for p in [origin, point, end] {
                    *p *= f;
                }
            }
        }
    }

    /// The length measured, or the angle (radians), as CAD works it out from the points.
    /// `None` when they measure nothing CAD can: two points in one place, parallel lines.
    pub fn value(&self) -> Option<f64> {
        /// Shorter than this (drawing units) is no length.
        const NOTHING: f64 = 1e-9;
        let v = match *self {
            Measures::Linear { from, to, turn, .. } => match turn {
                Some(t) => (to - from).dot(DVec2::from_angle(t)).abs(),
                None => to.distance(from),
            },
            Measures::Radius { center, on } => on.distance(center),
            Measures::Diameter { ends: [a, b] } => a.distance(b),
            Measures::Angle { a, b, arc } => {
                let (u, w) = (
                    (a[1] - a[0]).try_normalize()?,
                    (b[1] - b[0]).try_normalize()?,
                );
                let cross = u.perp_dot(w);
                if cross.abs() < 1e-6 {
                    return None;
                }
                let at = a[0] + u * ((b[0] - a[0]).perp_dot(w) / cross);
                let to = (arc - at).try_normalize()?;
                // `to` as so much along each line: which way along each it is says which of
                // the four angles it is in.
                let (s, t) = (to.perp_dot(w) / cross, u.perp_dot(to) / cross);
                (u * s.signum()).angle_to(w * t.signum()).abs()
            }
            // (An origin measured from itself is 0, which CAD holds.)
            Measures::Ordinate {
                origin, point, x, ..
            } => {
                let d = point - origin;
                let v = if x { d.x } else { d.y };
                return v.is_finite().then_some(v.abs());
            }
        };
        (v.is_finite() && v > NOTHING).then_some(v)
    }
}

impl Dims {
    /// Add the drawing's next dimension; `None` is one that is lines and text only.
    pub fn push(&mut self, dim: Option<Dimension>) {
        match dim.filter(|d| d.what.value().is_some() && !d.items.is_empty()) {
            Some(dim) => self.list.push(dim),
            None => self.drawn += 1,
        }
    }

    /// Every length about the origin multiplied by `f` (a style's sizes stay paper mm).
    pub(crate) fn scale(&mut self, f: f64) {
        for d in &mut self.list {
            d.what.scale(f);
            d.text *= f;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_angle_is_the_one_its_arc_is_in() {
        let v = DVec2::new;
        let lines = |arc| Measures::Angle {
            a: [v(0.0, 0.0), v(10.0, 0.0)],
            b: [v(0.0, 0.0), DVec2::from_angle(60f64.to_radians()) * 10.0],
            arc,
        };
        let degrees = |m: Measures| m.value().map(|r| (r.to_degrees() * 1e6).round() / 1e6);
        assert_eq!(degrees(lines(v(5.0, 2.0))), Some(60.0));
        assert_eq!(degrees(lines(v(-5.0, -2.0))), Some(60.0));
        assert_eq!(degrees(lines(v(-5.0, 2.0))), Some(120.0));
        assert_eq!(degrees(lines(v(5.0, -2.0))), Some(120.0));
        // Lines that run alongside each other have no angle CAD can show.
        let flat = Measures::Angle {
            a: [v(0.0, 0.0), v(10.0, 0.0)],
            b: [v(0.0, 5.0), v(10.0, 5.0)],
            arc: v(5.0, 2.0),
        };
        assert_eq!(flat.value(), None);
    }

    #[test]
    fn a_length_is_along_its_line() {
        let v = DVec2::new;
        let linear = |turn| Measures::Linear {
            from: v(0.0, 0.0),
            to: v(30.0, 40.0),
            line: v(0.0, 60.0),
            turn,
        };
        assert_eq!(linear(None).value(), Some(50.0));
        assert_eq!(linear(Some(0.0)).value(), Some(30.0));
        let upright = linear(Some(std::f64::consts::FRAC_PI_2)).value();
        assert!((upright.unwrap() - 40.0).abs() < 1e-12);
        let mut half = linear(None);
        half.scale(0.5);
        assert_eq!(half.value(), Some(25.0));
    }
}
