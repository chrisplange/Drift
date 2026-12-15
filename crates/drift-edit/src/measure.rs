//! Measuring without adding anything: a distance between two points, from a point to a line
//! or a circle, and the area of a closed region. The Measure tool reads its numbers from
//! here (#694); they are the same as the AI link's `measure` gives.

use drift_core::units::Units;
use drift_core::{DVec2, Document, EntityId, EntityKind};
use drift_geom::regions::{Region, region_at};

/// One measurement, in millimetres and degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measurement {
    /// From one point to another.
    Points { from: DVec2, to: DVec2 },
    /// From a point square to a line (through its ends, as far as it runs): `foot` is where
    /// the square meets it.
    ToLine {
        from: DVec2,
        foot: DVec2,
        distance: f64,
    },
    /// From a point to a circle or arc (its whole circle).
    ToCircle {
        from: DVec2,
        center: DVec2,
        radius: f64,
    },
    /// The closed region around `at`.
    Area {
        at: DVec2,
        area: f64,
        perimeter: f64,
        centroid: DVec2,
    },
}

impl Measurement {
    /// The distance measured (none for an area).
    pub fn distance(&self) -> Option<f64> {
        match *self {
            Measurement::Points { from, to } => Some(from.distance(to)),
            Measurement::ToLine { distance, .. } => Some(distance),
            Measurement::ToCircle {
                from,
                center,
                radius,
            } => Some((from.distance(center) - radius).abs()),
            Measurement::Area { .. } => None,
        }
    }

    /// The segment the distance runs along, for drawing it: from the first pick to the
    /// second, or to the nearest point of the line or circle.
    pub fn ends(&self) -> Option<(DVec2, DVec2)> {
        match *self {
            Measurement::Points { from, to } => Some((from, to)),
            Measurement::ToLine { from, foot, .. } => Some((from, foot)),
            Measurement::ToCircle {
                from,
                center,
                radius,
            } => {
                let away = (from - center).try_normalize().unwrap_or(DVec2::X);
                Some((from, center + away * radius))
            }
            Measurement::Area { .. } => None,
        }
    }

    /// How far the second pick is across and up from the first (between two points only).
    pub fn delta(&self) -> Option<DVec2> {
        match *self {
            Measurement::Points { from, to } => Some(to - from),
            _ => None,
        }
    }

    /// The direction from the first pick to the second, in degrees counter-clockwise from
    /// +x, in [0, 360) (between two points only).
    pub fn angle(&self) -> Option<f64> {
        self.delta()
            .filter(|d| *d != DVec2::ZERO)
            .map(|d| d.y.atan2(d.x).to_degrees().rem_euclid(360.0))
    }

    /// The measurement as one line of text, in the drawing's units.
    pub fn readout(&self, units: &Units) -> String {
        let len = |mm: f64| units.format_readout(mm);
        match *self {
            Measurement::Points { .. } => {
                let d = self.delta().unwrap_or_default();
                let mut s = format!(
                    "Distance {} · ΔX {} · ΔY {}",
                    len(self.distance().unwrap_or_default()),
                    len(d.x),
                    len(d.y)
                );
                if let Some(a) = self.angle() {
                    s.push_str(&format!(" · Angle {}", units.format_angle(a)));
                }
                s
            }
            Measurement::ToLine { distance, .. } => format!("To the line {}", len(distance)),
            Measurement::ToCircle { from, center, .. } => format!(
                "To the circle {} · to its center {}",
                len(self.distance().unwrap_or_default()),
                len(from.distance(center))
            ),
            Measurement::Area {
                area, perimeter, ..
            } => format!(
                "Area {} · Perimeter {}",
                units.format_area(area),
                len(perimeter)
            ),
        }
    }
}

/// From the point `from` to the line, circle or arc `curve`: `None` for any other curve.
pub fn to_curve(doc: &Document, from: DVec2, curve: EntityId) -> Option<Measurement> {
    match doc.get(curve)?.kind {
        EntityKind::Line { a, b } => {
            let (u, w) = (doc.point(a).ok()?, doc.point(b).ok()?);
            let d = (w - u).normalize_or_zero();
            if d == DVec2::ZERO {
                return None;
            }
            Some(Measurement::ToLine {
                from,
                foot: u + d * (from - u).dot(d),
                distance: (from - u).perp_dot(d).abs(),
            })
        }
        EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => {
            Some(Measurement::ToCircle {
                from,
                center: doc.point(center).ok()?,
                radius: drift_solver::radius_of(doc, curve)?,
            })
        }
        _ => None,
    }
}

/// The closed region around `at` (the smallest, where they nest).
pub fn area_at(regions: &[Region], at: DVec2) -> Option<Measurement> {
    region_at(regions, at).map(|r| Measurement::Area {
        at,
        area: r.area,
        perimeter: r.perimeter,
        centroid: r.centroid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_points_give_distance_deltas_and_angle() {
        let m = Measurement::Points {
            from: DVec2::new(10.0, 10.0),
            to: DVec2::new(40.0, 50.0),
        };
        assert_eq!(m.distance(), Some(50.0));
        assert_eq!(m.delta(), Some(DVec2::new(30.0, 40.0)));
        assert!((m.angle().unwrap() - 53.130_102_354).abs() < 1e-6);
        let back = Measurement::Points {
            from: DVec2::new(40.0, 50.0),
            to: DVec2::new(10.0, 50.0),
        };
        assert_eq!(back.angle(), Some(180.0));
        let units = Units::default();
        let text = m.readout(&units);
        assert!(text.starts_with("Distance 50"), "{text}");
        assert!(text.contains("ΔX 30") && text.contains("ΔY 40"), "{text}");
    }

    #[test]
    fn a_point_to_a_line_and_to_a_circle() {
        let mut doc = Document::new();
        doc.begin();
        let a = doc.add_point(DVec2::new(0.0, 0.0));
        let b = doc.add_point(DVec2::new(100.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let c = doc.add_point(DVec2::new(0.0, 0.0));
        let circle = doc.add_circle(c, 20.0).unwrap();
        doc.commit("Shapes");
        // Past the line's end: square to the line it runs on.
        let m = to_curve(&doc, DVec2::new(150.0, 30.0), line).unwrap();
        assert_eq!(m.distance(), Some(30.0));
        assert_eq!(m.ends().unwrap().1, DVec2::new(150.0, 0.0));
        let m = to_curve(&doc, DVec2::new(0.0, 50.0), circle).unwrap();
        assert_eq!(m.distance(), Some(30.0));
        assert_eq!(m.ends().unwrap().1, DVec2::new(0.0, 20.0));
    }
}
