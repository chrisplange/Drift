//! Selecting by a freehand outline (a lasso), as box selection does by a rectangle: a window
//! takes what lies wholly inside, a crossing what any part of lies inside or touches.
//!
//! The outline closes from its last point back to its first, and may be concave or cross
//! itself (inside is by the even-odd rule). Its edges sit in a box tree, so a test touches
//! only the edges near what it tests; whatever is tested is first checked by its box against
//! the outline's.

use drift_core::{Bounds, DVec2, Shape};

use crate::BoxIndex;

/// A closed freehand outline to select by.
pub struct Lasso {
    points: Vec<DVec2>,
    bounds: Bounds,
    /// Edge `i` runs from `points[i]` to the next point (the last back to the first).
    edges: BoxIndex,
    /// How closely curves are followed with chords when they are tested.
    flatten: f64,
}

impl std::fmt::Debug for Lasso {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lasso")
            .field("points", &self.points.len())
            .field("bounds", &self.bounds)
            .finish()
    }
}

/// The parts of a selection: a box, or a lasso.
#[derive(Clone, Copy, Debug)]
pub enum SelectArea<'a> {
    Rect(Bounds),
    Lasso(&'a Lasso),
}

impl SelectArea<'_> {
    /// The box around the area.
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Rect(r) => *r,
            Self::Lasso(l) => l.bounds,
        }
    }

    /// Whether the area takes something whose extent is `b`: all of the box in it (a
    /// window) or any of it (crossing).
    pub fn takes_bounds(&self, b: &Bounds, crossing: bool) -> bool {
        match self {
            Self::Rect(r) if crossing => b.intersects(r),
            Self::Rect(r) => r.contains(b),
            Self::Lasso(l) if crossing => l.touches_bounds(b),
            Self::Lasso(l) => l.holds_bounds(b),
        }
    }

    /// Whether the area takes a shape: all of it inside (a window) or any of it inside or
    /// touching (crossing).
    pub fn takes_shape(&self, shape: &Shape, crossing: bool) -> bool {
        match self {
            Self::Rect(r) if crossing => crate::shape_intersects_rect(shape, r),
            Self::Rect(r) => crate::shape_within_rect(shape, r),
            Self::Lasso(l) if crossing => l.touches_shape(shape),
            Self::Lasso(l) => l.holds_shape(shape),
        }
    }
}

impl Lasso {
    /// A lasso through `points`, closed back to the first. `None` with fewer than three
    /// distinct points or no area to speak of (a stroke back and forth along a line).
    pub fn new(points: &[DVec2]) -> Option<Self> {
        let mut kept: Vec<DVec2> = Vec::with_capacity(points.len());
        for &p in points {
            if !p.is_finite() {
                return None;
            }
            if kept.last() != Some(&p) {
                kept.push(p);
            }
        }
        while kept.len() > 1 && kept.first() == kept.last() {
            kept.pop();
        }
        if kept.len() < 3 {
            return None;
        }
        let mut bounds = Bounds::EMPTY;
        for p in &kept {
            bounds.include(*p);
        }
        let size = bounds.size().max_element();
        // Twice the area of the triangles fanned from the first point, each counted however
        // it turns: an outline that encloses nothing (a scribble along a line) takes nothing.
        let o = kept[0];
        let area: f64 = kept
            .windows(2)
            .map(|w| (w[0] - o).perp_dot(w[1] - o).abs())
            .sum();
        if size <= 0.0 || area <= size * size * 1e-9 {
            return None;
        }
        let n = kept.len();
        let edges = BoxIndex::new((0..n).map(|i| {
            let mut b = Bounds::from_point(kept[i]);
            b.include(kept[(i + 1) % n]);
            b
        }));
        Some(Self {
            points: kept,
            bounds,
            edges,
            flatten: (size * 1e-4).max(drift_core::tolerance::FLATTEN_MM),
        })
    }

    /// The outline's points (it closes from the last back to the first).
    pub fn points(&self) -> &[DVec2] {
        &self.points
    }

    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    fn edge(&self, i: usize) -> (DVec2, DVec2) {
        (self.points[i], self.points[(i + 1) % self.points.len()])
    }

    /// Whether `p` is inside the outline (even-odd: where it crosses itself, a loop round
    /// twice is outside).
    pub fn contains_point(&self, p: DVec2) -> bool {
        if !point_in(p, &self.bounds) {
            return false;
        }
        // A ray from `p` to the right: only the edges whose box meets it can cross it.
        let ray = Bounds {
            min: p,
            max: DVec2::new(self.bounds.max.x, p.y),
        };
        let mut inside = false;
        for i in self.edges.near(&ray) {
            let (a, b) = self.edge(i);
            if (a.y > p.y) != (b.y > p.y) {
                let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
                if x > p.x {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// Whether segment `a`→`b` meets the outline.
    fn crosses_segment(&self, a: DVec2, b: DVec2) -> bool {
        let mut sb = Bounds::from_point(a);
        sb.include(b);
        if !sb.intersects(&self.bounds) {
            return false;
        }
        self.edges.near(&sb).into_iter().any(|i| {
            let (c, d) = self.edge(i);
            segments_meet(a, b, c, d)
        })
    }

    /// Whether all of a polyline (one point alone: that point) is inside the outline: every
    /// point inside, and no piece leaving it between them (the outline may be concave).
    pub fn holds_polyline(&self, points: &[DVec2]) -> bool {
        !points.is_empty()
            && points.iter().all(|p| self.contains_point(*p))
            && points.windows(2).all(|w| !self.crosses_segment(w[0], w[1]))
    }

    /// Whether any of a polyline is inside the outline or touches it.
    pub fn touches_polyline(&self, points: &[DVec2]) -> bool {
        points.iter().any(|p| self.contains_point(*p))
            || points.windows(2).any(|w| self.crosses_segment(w[0], w[1]))
    }

    /// Whether all of the box `b` is inside the outline.
    pub fn holds_bounds(&self, b: &Bounds) -> bool {
        self.bounds.contains(b) && self.holds_polyline(&ring(b))
    }

    /// Whether any of the box `b` is inside the outline or touches it: an edge of the box
    /// inside or across it, or the outline wholly inside the box.
    pub fn touches_bounds(&self, b: &Bounds) -> bool {
        b.intersects(&self.bounds) && (b.contains(&self.bounds) || self.touches_polyline(&ring(b)))
    }

    /// Whether all of a shape is inside the outline (a window lasso takes it).
    pub fn holds_shape(&self, shape: &Shape) -> bool {
        self.bounds.contains(&shape.bounds()) && self.holds_polyline(&shape.flatten(self.flatten))
    }

    /// Whether any of a shape is inside the outline or touches it (a crossing lasso takes
    /// it). As with a box, a closed curve round the whole outline is not touched by it.
    pub fn touches_shape(&self, shape: &Shape) -> bool {
        shape.bounds().intersects(&self.bounds)
            && (self.holds_shape(shape) || self.touches_polyline(&shape.flatten(self.flatten)))
    }
}

fn point_in(p: DVec2, b: &Bounds) -> bool {
    p.x >= b.min.x && p.x <= b.max.x && p.y >= b.min.y && p.y <= b.max.y
}

/// The box's corners, closed.
fn ring(b: &Bounds) -> [DVec2; 5] {
    [
        b.min,
        DVec2::new(b.max.x, b.min.y),
        b.max,
        DVec2::new(b.min.x, b.max.y),
        b.min,
    ]
}

/// Whether segments `a`→`b` and `c`→`d` meet (touching counts).
fn segments_meet(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    let on = |p: DVec2, q: DVec2, r: DVec2| {
        r.x >= p.x.min(q.x) && r.x <= p.x.max(q.x) && r.y >= p.y.min(q.y) && r.y <= p.y.max(q.y)
    };
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    (d1 == 0.0 && on(c, d, a))
        || (d2 == 0.0 && on(c, d, b))
        || (d3 == 0.0 && on(a, b, c))
        || (d4 == 0.0 && on(a, b, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A square lasso from (0,0) to (10,10).
    fn square() -> Lasso {
        Lasso::new(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)]).unwrap()
    }

    /// A U: the square with a notch from the top down to y = 2, between x = 4 and 6.
    fn u_shape() -> Lasso {
        Lasso::new(&[
            v(0.0, 0.0),
            v(10.0, 0.0),
            v(10.0, 10.0),
            v(6.0, 10.0),
            v(6.0, 2.0),
            v(4.0, 2.0),
            v(4.0, 10.0),
            v(0.0, 10.0),
        ])
        .unwrap()
    }

    fn line(a: DVec2, b: DVec2) -> Shape {
        Shape::Line { a, b }
    }

    #[test]
    fn too_few_points_or_no_area_is_no_lasso() {
        assert!(Lasso::new(&[]).is_none());
        assert!(Lasso::new(&[v(0.0, 0.0), v(1.0, 1.0)]).is_none());
        assert!(Lasso::new(&[v(0.0, 0.0), v(1.0, 1.0), v(0.0, 0.0)]).is_none());
        // Back and forth along a line.
        assert!(Lasso::new(&[v(0.0, 0.0), v(5.0, 0.0), v(10.0, 0.0), v(2.0, 0.0)]).is_none());
        assert!(Lasso::new(&[v(0.0, 0.0), v(f64::NAN, 0.0), v(0.0, 1.0)]).is_none());
        // It closes back to the first point: a repeated last point is the same lasso.
        let closed = Lasso::new(&[v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 0.0)]).unwrap();
        assert_eq!(closed.points().len(), 3);
    }

    #[test]
    fn points_inside_a_concave_lasso() {
        let u = u_shape();
        assert!(u.contains_point(v(2.0, 8.0)), "left arm");
        assert!(u.contains_point(v(8.0, 8.0)), "right arm");
        assert!(u.contains_point(v(5.0, 1.0)), "the bottom");
        assert!(!u.contains_point(v(5.0, 6.0)), "in the notch");
        assert!(!u.contains_point(v(-1.0, 5.0)));
        assert!(!u.contains_point(v(11.0, 5.0)));
    }

    #[test]
    fn lines_in_a_window_or_crossing_lasso() {
        let (sq, u) = (square(), u_shape());
        let inside = line(v(1.0, 1.0), v(9.0, 9.0));
        let across = line(v(-5.0, 5.0), v(15.0, 5.0));
        let outside = line(v(20.0, 0.0), v(30.0, 10.0));
        for (shape, window, crossing) in [(inside, true, true), (across, false, true)] {
            assert_eq!(SelectArea::Lasso(&sq).takes_shape(&shape, false), window);
            assert_eq!(SelectArea::Lasso(&sq).takes_shape(&shape, true), crossing);
        }
        assert!(!SelectArea::Lasso(&sq).takes_shape(&outside, true));
        // Concave: both ends in the U's arms, but the line passes over the notch.
        let over_notch = line(v(2.0, 8.0), v(8.0, 8.0));
        assert!(!u.holds_shape(&over_notch), "a window must hold all of it");
        assert!(u.touches_shape(&over_notch));
        // Under the notch: wholly inside.
        assert!(u.holds_shape(&line(v(2.0, 1.0), v(8.0, 1.0))));
        // Wholly in the notch: outside, though inside the lasso's box.
        let in_notch = line(v(4.5, 5.0), v(5.5, 9.0));
        assert!(!u.touches_shape(&in_notch));
        assert!(!u.holds_shape(&in_notch));
    }

    #[test]
    fn arcs_and_circles_in_a_lasso() {
        let (sq, u) = (square(), u_shape());
        let small = Shape::Circle {
            center: v(5.0, 5.0),
            radius: 2.0,
        };
        assert!(sq.holds_shape(&small));
        // The U's notch cuts it.
        assert!(!u.holds_shape(&small));
        assert!(u.touches_shape(&small));
        let big = Shape::Circle {
            center: v(5.0, 5.0),
            radius: 20.0,
        };
        // Round the whole lasso: not touched, as with a box.
        assert!(!sq.touches_shape(&big));
        let crossing_circle = Shape::Circle {
            center: v(10.0, 5.0),
            radius: 2.0,
        };
        assert!(sq.touches_shape(&crossing_circle));
        assert!(!sq.holds_shape(&crossing_circle));
        // An arc in the left arm of the U, bulging right towards the notch: held while it
        // stays clear, crossing once it bulges into the notch.
        let arc = |radius: f64| Shape::Arc {
            center: v(2.0, 6.0),
            radius,
            start: -std::f64::consts::FRAC_PI_2,
            sweep: std::f64::consts::PI,
        };
        assert!(u.holds_shape(&arc(1.5)));
        assert!(!u.holds_shape(&arc(3.0)));
        assert!(u.touches_shape(&arc(3.0)));
        // Bulging out of the square from its right side: it touches only at its ends.
        let out = Shape::Arc {
            center: v(10.0, 5.0),
            radius: 1.0,
            start: -std::f64::consts::FRAC_PI_2,
            sweep: std::f64::consts::PI,
        };
        assert!(sq.touches_shape(&out));
        assert!(!sq.holds_shape(&out));
    }

    #[test]
    fn splines_in_a_lasso() {
        let u = u_shape();
        // A Bézier from the left arm to the right arm, dipping under the notch.
        let under = Shape::Bezier {
            p: [v(2.0, 6.0), v(2.0, -1.0), v(8.0, -1.0), v(8.0, 6.0)],
        };
        assert!(u.holds_shape(&under));
        // The same ends pulled up over the notch instead.
        let over = Shape::Bezier {
            p: [v(2.0, 6.0), v(2.0, 12.0), v(8.0, 12.0), v(8.0, 6.0)],
        };
        assert!(!u.holds_shape(&over));
        assert!(u.touches_shape(&over));
        // One wholly outside, near a corner.
        let away = Shape::Bezier {
            p: [v(12.0, 12.0), v(14.0, 12.0), v(14.0, 14.0), v(12.0, 14.0)],
        };
        assert!(!u.touches_shape(&away));
    }

    #[test]
    fn boxes_in_a_lasso() {
        let u = u_shape();
        // A block's box in the left arm.
        let arm = Bounds {
            min: v(1.0, 3.0),
            max: v(3.0, 9.0),
        };
        assert!(u.holds_bounds(&arm));
        // Spanning the notch.
        let wide = Bounds {
            min: v(1.0, 5.0),
            max: v(9.0, 7.0),
        };
        assert!(!u.holds_bounds(&wide));
        assert!(u.touches_bounds(&wide));
        // In the notch.
        let notch = Bounds {
            min: v(4.5, 4.0),
            max: v(5.5, 8.0),
        };
        assert!(!u.touches_bounds(&notch));
        // Round the whole lasso: a crossing takes it (any of it is inside).
        let round = Bounds {
            min: v(-5.0, -5.0),
            max: v(15.0, 15.0),
        };
        assert!(u.touches_bounds(&round));
        assert!(!u.holds_bounds(&round));
    }

    #[test]
    fn a_self_crossing_lasso_goes_by_even_odd() {
        // A figure eight: two loops, the crossing at (5,5).
        let eight = Lasso::new(&[v(0.0, 0.0), v(10.0, 10.0), v(10.0, 0.0), v(0.0, 10.0)]).unwrap();
        assert!(eight.contains_point(v(2.0, 5.0)));
        assert!(eight.contains_point(v(8.0, 5.0)));
        assert!(!eight.contains_point(v(5.0, 9.0)));
    }

    #[test]
    fn a_rect_area_is_box_selection() {
        let r = Bounds {
            min: v(0.0, 0.0),
            max: v(10.0, 10.0),
        };
        let across = line(v(-5.0, 5.0), v(15.0, 5.0));
        assert!(SelectArea::Rect(r).takes_shape(&across, true));
        assert!(!SelectArea::Rect(r).takes_shape(&across, false));
        assert_eq!(
            SelectArea::Rect(r).takes_shape(&across, true),
            crate::shape_intersects_rect(&across, &r)
        );
    }
}
