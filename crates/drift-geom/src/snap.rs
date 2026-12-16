use std::f64::consts::{FRAC_PI_2, PI};

use drift_core::{DVec2, EntityId, Shape};

use crate::index::{PointRole, SceneIndex};
use crate::primitives::{angle_in_sweep, nearest_point};

/// Declares [`SnapKind`] and [`SnapKind::EVERY`] from one list, so no kind can be left out
/// of `EVERY` (and so out of [`SnapKinds::ALL`], never snapping).
macro_rules! snap_kinds {
    ($($(#[$doc:meta])* $kind:ident,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum SnapKind {
            $($(#[$doc])* $kind,)*
        }

        impl SnapKind {
            /// Every kind, in declaration order. Each also has its own bit in
            /// `SnapKinds::bit`.
            pub const EVERY: [SnapKind; [$(SnapKind::$kind),*].len()] = [$(SnapKind::$kind),*];
        }
    };
}

snap_kinds! {
    /// End of a line or arc. `entity` is the point.
    Endpoint,
    /// A standalone sketch point. `entity` is the point.
    Point,
    /// Centre of a circle or arc. `entity` is the centre point.
    Center,
    /// Midpoint of a line. `entity` is the line.
    Midpoint,
    /// 0°/90°/180°/270° point of a circle or arc. `entity` is the curve.
    Quadrant,
    /// Nearest point on a curve. `entity` is the curve.
    OnCurve,
    /// The sketch's origin, (0, 0). No entity.
    Origin,
    /// Grid intersection.
    Grid,
    /// Foot of the perpendicular from the segment's start onto a line (within it), or the
    /// point along the radius on a circle or arc. `entity` is the curve.
    Perpendicular,
    /// Where a line from the segment's start touches a circle or arc. `entity` is the curve.
    Tangent,
    /// Where two curves cross. `entity` is one of them.
    Intersection,
}

impl SnapKind {
    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Endpoint => "Endpoint",
            SnapKind::Point => "Point",
            SnapKind::Center => "Center",
            SnapKind::Midpoint => "Midpoint",
            SnapKind::Quadrant => "Quadrant",
            SnapKind::OnCurve => "On curve",
            SnapKind::Origin => "Origin",
            SnapKind::Grid => "Grid",
            SnapKind::Perpendicular => "Perpendicular",
            SnapKind::Tangent => "Tangent",
            SnapKind::Intersection => "Intersection",
        }
    }

    /// True if the snap target is an existing point entity, which tools can reuse.
    pub fn is_point(self) -> bool {
        matches!(
            self,
            SnapKind::Endpoint | SnapKind::Point | SnapKind::Center
        )
    }

    /// Lower is stronger: points beat crossings, which beat perpendicular / tangent points, which beat other derived
    /// points, which beat on-curve, which beats grid.
    pub fn priority(self) -> u8 {
        match self {
            SnapKind::Endpoint | SnapKind::Point | SnapKind::Center => 0,
            SnapKind::Intersection => 1,
            SnapKind::Perpendicular | SnapKind::Tangent => 2,
            SnapKind::Midpoint | SnapKind::Quadrant | SnapKind::Origin => 3,
            SnapKind::OnCurve => 4,
            SnapKind::Grid => 5,
        }
    }
}

/// Which [`SnapKind`]s the pointer snaps to: all of them by default. Grid snapping and
/// perpendicular/tangent snapping also need [`SnapOptions::grid`] and [`SnapOptions::from`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapKinds(u16);

impl Default for SnapKinds {
    fn default() -> Self {
        Self::ALL
    }
}

impl SnapKinds {
    /// Every kind.
    pub const ALL: SnapKinds = {
        let mut bits = 0;
        let mut i = 0;
        while i < SnapKind::EVERY.len() {
            bits |= Self::bit(SnapKind::EVERY[i]);
            i += 1;
        }
        // No two kinds share a bit.
        assert!(bits.count_ones() as usize == SnapKind::EVERY.len());
        SnapKinds(bits)
    };

    /// Each kind's own bit, fixed: saved preferences name kinds by these.
    const fn bit(kind: SnapKind) -> u16 {
        1 << match kind {
            SnapKind::Endpoint => 0,
            SnapKind::Point => 1,
            SnapKind::Center => 2,
            SnapKind::Midpoint => 3,
            SnapKind::Quadrant => 4,
            SnapKind::OnCurve => 5,
            SnapKind::Origin => 6,
            SnapKind::Grid => 7,
            SnapKind::Perpendicular => 8,
            SnapKind::Tangent => 9,
            SnapKind::Intersection => 10,
        }
    }

    pub fn has(self, kind: SnapKind) -> bool {
        self.0 & Self::bit(kind) != 0
    }

    /// With `kind` turned on or off.
    pub fn with(self, kind: SnapKind, on: bool) -> Self {
        if on {
            Self(self.0 | Self::bit(kind))
        } else {
            Self(self.0 & !Self::bit(kind))
        }
    }

    /// The kinds turned off, as a number, for saving: a kind added later is on for
    /// preferences saved before it.
    pub fn off_bits(self) -> u16 {
        Self::ALL.0 & !self.0
    }

    /// From [`off_bits`](Self::off_bits) (unknown bits dropped).
    /// Crossings came later than curves, and go with them: off in what was saved with
    /// curves off.
    pub fn from_off_bits(bits: u16) -> Self {
        let kinds = Self(Self::ALL.0 & !bits);
        let curves = kinds.has(SnapKind::OnCurve);
        kinds.with(
            SnapKind::Intersection,
            curves && kinds.has(SnapKind::Intersection),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub at: DVec2,
    pub kind: SnapKind,
    pub entity: Option<EntityId>,
}

/// How much further a snap the pointer already has reaches, against a new one (#498): it
/// holds until the pointer is this many times as far from it as the rule would otherwise
/// allow, so the snap doesn't flicker between two targets on a small pointer move.
pub const SNAP_HOLD: f64 = 1.25;

/// Whether the snap `prev` (last frame's) holds against `fresh` (what the snap rule picks
/// now) with the pointer at `p` and capture radius `tol` (#498). The rule is the snap rule's
/// own, priority then distance, with `prev`'s distance shortened by [`SNAP_HOLD`]: geometry
/// still comes before a grid point, and a stronger kind still takes over at once, but between
/// equals, or from geometry back to the grid, the pointer has to move clearly away first.
/// Only snaps at a fixed spot hold (not one that follows the pointer along a curve).
pub fn snap_holds(prev: Snap, fresh: Option<Snap>, p: DVec2, tol: f64) -> bool {
    let fixed = !matches!(
        prev.kind,
        SnapKind::OnCurve | SnapKind::Perpendicular | SnapKind::Tangent
    );
    let d_prev = prev.at.distance(p);
    if !fixed || d_prev > tol * SNAP_HOLD {
        return false;
    }
    match fresh {
        None => true,
        Some(f) if f == prev => true,
        Some(f) => {
            (prev.kind.priority(), d_prev / SNAP_HOLD) <= (f.kind.priority(), f.at.distance(p))
        }
    }
}

/// How many of the curves at the pointer are looked at for where they cross.
const CROSSED: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapOptions {
    /// Capture radius in world units (usually a fixed number of screen pixels / zoom).
    pub tolerance: f64,
    /// Grid spacing to snap to when nothing else is in range, if grid snapping is on.
    pub grid: Option<f64>,
    /// Where the segment being drawn starts, for perpendicular and tangent snaps (`None`: off).
    pub from: Option<DVec2>,
}

/// Feet of perpendiculars from `from` onto a curve: on a line, where the perpendicular meets
/// it (only within the line); on a circle or arc, both points along the radius through `from`
/// (those within the arc).
pub fn perpendicular_feet(shape: &Shape, from: DVec2) -> Vec<DVec2> {
    match *shape {
        Shape::Line { a, b } => {
            let d = b - a;
            let len2 = d.length_squared();
            if len2 == 0.0 {
                return Vec::new();
            }
            let t = (from - a).dot(d) / len2;
            if (0.0..=1.0).contains(&t) {
                vec![a + d * t]
            } else {
                Vec::new()
            }
        }
        Shape::Circle { center, radius } => radial_points(center, radius, from, None),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => radial_points(center, radius, from, Some((start, sweep))),
        _ => Vec::new(),
    }
}

/// Points where lines from `from` touch a circle or arc (none from inside the circle).
pub fn tangent_points(shape: &Shape, from: DVec2) -> Vec<DVec2> {
    let (center, radius, sweep) = match *shape {
        Shape::Circle { center, radius } => (center, radius, None),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => (center, radius, Some((start, sweep))),
        _ => return Vec::new(),
    };
    let d = from - center;
    let dist = d.length();
    if radius <= 0.0 || dist <= radius * (1.0 + 1e-12) {
        return Vec::new();
    }
    let toward = d.y.atan2(d.x);
    let spread = (radius / dist).acos();
    on_circle(center, radius, [toward - spread, toward + spread], sweep)
}

/// The two points of a circle on the line through its centre and `from`.
fn radial_points(center: DVec2, radius: f64, from: DVec2, sweep: Option<(f64, f64)>) -> Vec<DVec2> {
    let d = from - center;
    if d.length_squared() == 0.0 || radius <= 0.0 {
        return Vec::new();
    }
    let toward = d.y.atan2(d.x);
    on_circle(center, radius, [toward, toward + PI], sweep)
}

/// The points of a circle at `angles`, keeping those within an arc's sweep (if any).
fn on_circle(
    center: DVec2,
    radius: f64,
    angles: [f64; 2],
    sweep: Option<(f64, f64)>,
) -> Vec<DVec2> {
    angles
        .into_iter()
        .filter(|t| sweep.is_none_or(|(start, sweep)| angle_in_sweep(*t, start, sweep)))
        .map(|t| center + radius * DVec2::from_angle(t))
        .collect()
}

/// An on-curve snap `on` with the pointer at `p` and grid snapping on, spacing `g`: the grid
/// isn't lost where a curve passes. Along the curve the snap goes in grid steps, to where the
/// curve crosses a grid line (nearest the pointer's place on it). A grid point the pointer is
/// nearer to than to the curve comes first, unless the curve passes through it. Where no
/// crossing is within a grid step or so, the snap stays.
pub fn on_curve_to_grid(on: Snap, shape: &Shape, p: DVec2, g: f64) -> Snap {
    let grid_point = |q: DVec2| (q / g).round() * g;
    let same = crate::intersect::tolerance(p.abs().max_element() + g);
    let at = grid_point(p);
    if at.distance(p) < on.at.distance(p) && nearest_point(shape, at).distance(at) > same {
        return Snap {
            at,
            kind: SnapKind::Grid,
            entity: None,
        };
    }
    let q = on.at;
    let reach = DVec2::splat(1.5 * g);
    let (lo, hi) = (q - reach, q + reach);
    let (low, high) = ((q / g).floor() * g, (q / g).ceil() * g);
    let line = |a, b| Shape::Line { a, b };
    let across = [
        line(DVec2::new(low.x, lo.y), DVec2::new(low.x, hi.y)),
        line(DVec2::new(high.x, lo.y), DVec2::new(high.x, hi.y)),
        line(DVec2::new(lo.x, low.y), DVec2::new(hi.x, low.y)),
        line(DVec2::new(lo.x, high.y), DVec2::new(hi.x, high.y)),
    ];
    let nearest = across
        .iter()
        .flat_map(|l| crate::intersect::intersect(shape, l))
        .map(|hit| hit.at)
        .min_by(|a, b| a.distance(q).total_cmp(&b.distance(q)));
    let Some(c) = nearest else { return on };
    // Through a grid point: that point exactly.
    let exact = grid_point(c);
    let at = if exact.distance(c) <= same { exact } else { c };
    Snap { at, ..on }
}

/// The places on a curve that stay put wherever the pointer is: a line's middle, and the
/// quadrants of a circle, an arc or an ellipse. (Its ends and centre are points of their own.)
pub fn fixed_snaps(shape: &Shape, offer: &mut impl FnMut(DVec2, SnapKind)) {
    let quarters = (0..4).map(|k| f64::from(k) * FRAC_PI_2);
    match *shape {
        Shape::Line { a, b } => offer((a + b) * 0.5, SnapKind::Midpoint),
        Shape::Circle { center, radius } => {
            for t in quarters {
                offer(center + radius * DVec2::from_angle(t), SnapKind::Quadrant);
            }
        }
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            for t in quarters.filter(|t| angle_in_sweep(*t, start, sweep)) {
                offer(center + radius * DVec2::from_angle(t), SnapKind::Quadrant);
            }
        }
        // The ends of both axes (the two given ones are points already).
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            for t in quarters.filter(|t| angle_in_sweep(*t, start, sweep)) {
                offer(
                    drift_core::shape::ellipse_point(center, major, minor, t),
                    SnapKind::Quadrant,
                );
            }
        }
        // Curves snap to their anchors (points) and along themselves.
        Shape::Bezier { .. } | Shape::Point(_) => {}
    }
}

impl SceneIndex {
    /// Find the best snap target near `p`. Entities for which `exclude` returns true are
    /// ignored (e.g. the geometry being dragged).
    pub fn snap(
        &self,
        p: DVec2,
        options: SnapOptions,
        exclude: impl Fn(EntityId) -> bool,
    ) -> Option<Snap> {
        self.snap_to(p, options, SnapKinds::ALL, exclude)
    }

    /// [`snap`](Self::snap) to only the `kinds` given: a nearer target of a kind that is off
    /// gives way to the best one of a kind that is on.
    pub fn snap_to(
        &self,
        p: DVec2,
        options: SnapOptions,
        kinds: SnapKinds,
        exclude: impl Fn(EntityId) -> bool,
    ) -> Option<Snap> {
        let tol = options.tolerance;
        let mut best: Option<(Snap, f64)> = None;
        let mut offer = |snap: Snap| {
            let d = snap.at.distance(p);
            if d > tol || !kinds.has(snap.kind) {
                return;
            }
            let better = match &best {
                None => true,
                Some((b, bd)) => (snap.kind.priority(), d) < (b.kind.priority(), *bd),
            };
            if better {
                best = Some((snap, d));
            }
        };

        // Derived points (centres, quadrants) can be up to a radius away from the curve, so
        // query the index by bounding box rather than by distance to the curve.
        let query = drift_core::Bounds::from_center_half_size(p, DVec2::splat(tol));
        let crossings = kinds.has(SnapKind::Intersection);
        let mut close: Vec<(EntityId, &Shape)> = Vec::new();
        for id in self.query(query) {
            if exclude(id) {
                continue;
            }
            let Some(shape) = self.shape(id) else {
                continue;
            };
            match *shape {
                Shape::Point(at) => {
                    let kind = match self.role(id) {
                        Some(PointRole::Endpoint) => SnapKind::Endpoint,
                        Some(PointRole::Center) => SnapKind::Center,
                        // Handles shape curves; they aren't places to snap to.
                        Some(PointRole::Handle) => continue,
                        _ => SnapKind::Point,
                    };
                    offer(Snap {
                        at,
                        kind,
                        entity: Some(id),
                    });
                }
                _ => fixed_snaps(shape, &mut |at, kind| {
                    offer(Snap {
                        at,
                        kind,
                        entity: Some(id),
                    });
                }),
            }
            if !matches!(shape, Shape::Point(_)) {
                let at = nearest_point(shape, p);
                offer(Snap {
                    at,
                    kind: SnapKind::OnCurve,
                    entity: Some(id),
                });
                if crossings && close.len() < CROSSED && at.distance(p) <= tol {
                    close.push((id, shape));
                }
            }
            // Perpendicular and tangent points, seen from the segment's start (none so close
            // to it that the segment would vanish).
            if let Some(from) = options.from {
                let far = |q: &DVec2| q.distance(from) > tol;
                for at in perpendicular_feet(shape, from).into_iter().filter(far) {
                    offer(Snap {
                        at,
                        kind: SnapKind::Perpendicular,
                        entity: Some(id),
                    });
                }
                for at in tangent_points(shape, from).into_iter().filter(far) {
                    offer(Snap {
                        at,
                        kind: SnapKind::Tangent,
                        entity: Some(id),
                    });
                }
            }
        }

        // Where curves near the pointer cross (a point there is stronger).
        if close.len() > 1 && best.is_none_or(|(b, _)| b.kind.priority() > 0) {
            for (i, (id, a)) in close.iter().enumerate() {
                for (_, b) in &close[i + 1..] {
                    for hit in crate::intersect::intersect(a, b) {
                        let d = hit.at.distance(p);
                        let key = (SnapKind::Intersection.priority(), d);
                        if d <= tol && best.is_none_or(|(b, bd)| key < (b.kind.priority(), bd)) {
                            best = Some((
                                Snap {
                                    at: hit.at,
                                    kind: SnapKind::Intersection,
                                    entity: Some(*id),
                                },
                                d,
                            ));
                        }
                    }
                }
            }
        }
        if let Some((snap, _)) = best {
            return Some(snap);
        }
        // The grid, last, and only while Grid is one of the kinds.
        let grid = options
            .grid
            .filter(|g| *g > 0.0 && kinds.has(SnapKind::Grid));
        grid.map(|g| Snap {
            at: (p / g).round() * g,
            kind: SnapKind::Grid,
            entity: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use drift_core::Document;

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    #[test]
    fn a_snap_holds_with_a_small_hysteresis() {
        let at = |x: f64, y: f64, kind| Snap {
            at: v(x, y),
            kind,
            entity: None,
        };
        let vertex = at(0.0, 0.0, SnapKind::Endpoint);
        let grid = at(2.0, 0.0, SnapKind::Grid);
        // Geometry holds a little past the capture radius against the grid...
        assert!(snap_holds(vertex, Some(grid), v(1.1, 0.0), 1.0));
        assert!(snap_holds(vertex, None, v(1.2, 0.0), 1.0));
        // ...but not far past it.
        assert!(!snap_holds(vertex, Some(grid), v(1.3, 0.0), 1.0));
        // The grid gives way to geometry at once: geometry comes first.
        assert!(!snap_holds(grid, Some(vertex), v(1.0, 0.0), 1.0));
        // Between equals, the new one has to be clearly nearer.
        let other = at(1.0, 0.0, SnapKind::Endpoint);
        assert!(snap_holds(vertex, Some(other), v(0.55, 0.0), 1.0));
        assert!(!snap_holds(vertex, Some(other), v(0.6, 0.0), 1.0));
        // A stronger kind takes over at once.
        let mid = at(0.0, 0.0, SnapKind::Midpoint);
        assert!(!snap_holds(mid, Some(other), v(0.6, 0.0), 1.0));
        // A snap that follows the pointer along a curve doesn't hold.
        let on = at(0.0, 0.0, SnapKind::OnCurve);
        assert!(!snap_holds(on, None, v(0.1, 0.0), 1.0));
    }

    fn options(tolerance: f64) -> SnapOptions {
        SnapOptions {
            tolerance,
            grid: None,
            from: None,
        }
    }

    fn fixture() -> (Document, EntityId, EntityId, EntityId) {
        let mut doc = Document::new();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let c = doc.add_point(v(20.0, 0.0));
        doc.add_circle(c, 5.0).unwrap();
        (doc, a, line, c)
    }

    #[test]
    fn snaps_to_endpoints_midpoints_and_centres() {
        let (doc, a, line, c) = fixture();
        let index = SceneIndex::build(&doc);

        let s = index.snap(v(0.4, 0.3), options(1.0), |_| false).unwrap();
        assert_eq!(
            (s.kind, s.entity, s.at),
            (SnapKind::Endpoint, Some(a), v(0.0, 0.0))
        );

        let s = index.snap(v(5.2, 0.3), options(1.0), |_| false).unwrap();
        assert_eq!(
            (s.kind, s.entity, s.at),
            (SnapKind::Midpoint, Some(line), v(5.0, 0.0))
        );

        let s = index.snap(v(20.3, -0.2), options(1.0), |_| false).unwrap();
        assert_eq!((s.kind, s.entity), (SnapKind::Center, Some(c)));

        let s = index.snap(v(25.2, 0.4), options(1.0), |_| false).unwrap();
        assert_eq!(s.kind, SnapKind::Quadrant);
        assert!((s.at - v(25.0, 0.0)).length() < 1e-12);
    }

    #[test]
    fn kinds_turned_off_give_way_to_the_next_best() {
        let (doc, _, line, _) = fixture();
        let index = SceneIndex::build(&doc);
        // By the end: with endpoints off, the line itself.
        let kinds = SnapKinds::ALL.with(SnapKind::Endpoint, false);
        let s = index
            .snap_to(v(0.4, 0.3), options(1.0), kinds, |_| false)
            .unwrap();
        assert_eq!((s.kind, s.entity), (SnapKind::OnCurve, Some(line)));
        // By the midpoint: with midpoints and on-curve off, nothing.
        let kinds = SnapKinds::ALL
            .with(SnapKind::Midpoint, false)
            .with(SnapKind::OnCurve, false);
        assert!(
            index
                .snap_to(v(5.2, 0.3), options(1.0), kinds, |_| false)
                .is_none()
        );
    }

    #[test]
    fn snap_kinds_keep_their_saved_bits() {
        // Every kind is in ALL, on its own bit.
        let mut seen = 0u16;
        for kind in SnapKind::EVERY {
            assert!(SnapKinds::ALL.has(kind), "{kind:?}");
            let off = SnapKinds::ALL.with(kind, false).off_bits();
            assert_eq!(off.count_ones(), 1, "{kind:?}");
            assert_eq!(seen & off, 0, "{kind:?}");
            seen |= off;
        }
        assert_eq!(seen, SnapKinds::ALL.0);
        // Saved bits name the same kinds in every build.
        let kinds = SnapKinds::ALL
            .with(SnapKind::Midpoint, false)
            .with(SnapKind::Tangent, false);
        assert_eq!(kinds.off_bits(), (1 << 3) | (1 << 9));
        assert_eq!(SnapKinds::from_off_bits(kinds.off_bits()), kinds);
        // Saved before crossings were a kind, with curves off: both are.
        let curves = SnapKinds::ALL.with(SnapKind::OnCurve, false);
        assert!(!SnapKinds::from_off_bits(curves.off_bits()).has(SnapKind::Intersection));
        // Nothing off is every kind; bits no kind has are dropped.
        assert_eq!(SnapKinds::ALL.off_bits(), 0);
        assert_eq!(SnapKinds::from_off_bits(0), SnapKinds::ALL);
        assert_eq!(SnapKinds::from_off_bits(1 << 15), SnapKinds::ALL);
        assert_eq!(
            SnapKinds::from_off_bits(u16::MAX).off_bits(),
            SnapKinds::ALL.0
        );
    }

    #[test]
    fn falls_back_to_curve_then_grid() {
        let (doc, ..) = fixture();
        let index = SceneIndex::build(&doc);
        let s = index.snap(v(2.5, 0.4), options(0.5), |_| false).unwrap();
        assert_eq!((s.kind, s.at), (SnapKind::OnCurve, v(2.5, 0.0)));

        assert_eq!(index.snap(v(50.0, 50.0), options(0.5), |_| false), None);
        let grid = SnapOptions {
            tolerance: 0.5,
            grid: Some(10.0),
            from: None,
        };
        let s = index.snap(v(47.0, 52.0), grid, |_| false).unwrap();
        assert_eq!((s.kind, s.at), (SnapKind::Grid, v(50.0, 50.0)));
        // Grid off: no grid either.
        let no_grid = SnapKinds::ALL.with(SnapKind::Grid, false);
        assert_eq!(index.snap_to(v(47.0, 52.0), grid, no_grid, |_| false), None);
    }

    #[test]
    fn along_a_curve_the_grid_still_snaps() {
        let on = |shape: &Shape, p: DVec2| {
            let at = nearest_point(shape, p);
            let snap = Snap {
                at,
                kind: SnapKind::OnCurve,
                entity: None,
            };
            let s = on_curve_to_grid(snap, shape, p, 10.0);
            (s.kind, s.at)
        };
        let line = |a, b| Shape::Line { a, b };
        // A line on the grid: its grid points, from beside it too.
        let level = line(v(0.0, 20.0), v(100.0, 20.0));
        let want = (SnapKind::OnCurve, v(30.0, 20.0));
        assert_eq!(on(&level, v(33.0, 20.5)), want);
        assert_eq!(on(&level, v(30.1, 21.0)), want);
        // One off the grid: across from the grid, unless a grid point is nearer.
        let off = line(v(0.0, 24.0), v(100.0, 24.0));
        assert_eq!(on(&off, v(32.0, 24.5)), (SnapKind::OnCurve, v(30.0, 24.0)));
        assert_eq!(on(&off, v(30.5, 21.0)), (SnapKind::Grid, v(30.0, 20.0)));
        // A sloped line: where it crosses either way, a grid point exactly.
        let slope = line(v(0.0, 0.0), v(100.0, 50.0));
        assert_eq!(
            on(&slope, v(21.0, 10.2)),
            (SnapKind::OnCurve, v(20.0, 10.0))
        );
        let (kind, at) = on(&slope, v(29.0, 14.6));
        assert_eq!(kind, SnapKind::OnCurve);
        assert!(at.distance(v(30.0, 15.0)) < 1e-9, "{at}");
        // A circle: on it, in line with the grid.
        let circle = Shape::Circle {
            center: v(0.0, 0.0),
            radius: 25.0,
        };
        let (kind, at) = on(&circle, v(14.5, 20.3));
        assert_eq!(kind, SnapKind::OnCurve);
        assert!((at.length() - 25.0).abs() < 1e-9, "{at}");
        assert!(at.distance(v(15.0, 20.0)) < 1e-9, "{at}");
        // Nothing crosses a short line inside one square: anywhere along it.
        let short = line(v(4.0, 4.0), v(6.0, 4.0));
        assert_eq!(on(&short, v(4.7, 4.1)), (SnapKind::OnCurve, v(4.7, 4.0)));
    }

    #[test]
    fn excluded_entities_are_ignored() {
        let (doc, a, line, _) = fixture();
        let index = SceneIndex::build(&doc);
        let s = index.snap(v(0.4, 0.3), options(1.0), |id| id == a || id == line);
        assert_eq!(s, None);
    }

    fn upper_half_arc() -> Shape {
        Shape::Arc {
            center: v(0.0, 0.0),
            radius: 5.0,
            start: 0.0,
            sweep: PI,
        }
    }

    #[test]
    fn perpendicular_feet_on_lines_circles_and_arcs() {
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(10.0, 0.0),
        };
        assert_eq!(perpendicular_feet(&line, v(3.0, 4.0)), vec![v(3.0, 0.0)]);
        // Beyond the line's ends: none (the extension doesn't count).
        assert!(perpendicular_feet(&line, v(12.0, 4.0)).is_empty());

        let circle = Shape::Circle {
            center: v(0.0, 0.0),
            radius: 5.0,
        };
        let feet = perpendicular_feet(&circle, v(10.0, 0.0));
        assert_eq!(feet.len(), 2);
        assert!(feet[0].distance(v(5.0, 0.0)) < 1e-12);
        assert!(feet[1].distance(v(-5.0, 0.0)) < 1e-12);
        // From the centre every direction is radial: no foot.
        assert!(perpendicular_feet(&circle, v(0.0, 0.0)).is_empty());

        // Only the far foot of a point below the upper half lies on it.
        let feet = perpendicular_feet(&upper_half_arc(), v(0.0, -10.0));
        assert_eq!(feet.len(), 1);
        assert!(feet[0].distance(v(0.0, 5.0)) < 1e-12);
    }

    #[test]
    fn tangent_points_from_outside() {
        let circle = Shape::Circle {
            center: v(0.0, 0.0),
            radius: 5.0,
        };
        let from = v(10.0, 0.0);
        let points = tangent_points(&circle, from);
        assert_eq!(points.len(), 2);
        for q in &points {
            // On the circle, and the radius there is square to the line from `from`.
            assert!((q.length() - 5.0).abs() < 1e-12);
            assert!(q.dot(from - *q).abs() < 1e-9);
        }
        // From inside or on the circle: none.
        assert!(tangent_points(&circle, v(1.0, 1.0)).is_empty());
        assert!(tangent_points(&circle, v(5.0, 0.0)).is_empty());

        // The upper half only keeps the upper tangent point.
        let points = tangent_points(&upper_half_arc(), from);
        assert_eq!(points.len(), 1);
        assert!(points[0].y > 0.0);
    }

    #[test]
    fn snaps_perpendicular_and_tangent_from_the_segment_start() {
        let (doc, _, line, _) = fixture();
        let index = SceneIndex::build(&doc);
        let from = |at| SnapOptions {
            tolerance: 0.5,
            grid: None,
            from: Some(at),
        };
        // Square onto the line, from above it.
        let s = index
            .snap(v(3.2, 0.3), from(v(3.0, 6.0)), |_| false)
            .unwrap();
        assert_eq!(
            (s.kind, s.entity, s.at),
            (SnapKind::Perpendicular, Some(line), v(3.0, 0.0))
        );
        // Without a start point the same spot is only on the curve.
        let s = index.snap(v(3.2, 0.3), options(0.5), |_| false).unwrap();
        assert_eq!(s.kind, SnapKind::OnCurve);

        // Tangent to the circle (centre (20, 0), radius 5) from (20, 15): the touching points
        // are 25 / 15 above the centre.
        let touch_y: f64 = 25.0 / 15.0;
        let touch = v(20.0 + (25.0 - touch_y * touch_y).sqrt(), touch_y);
        let s = index
            .snap(touch + v(0.2, 0.1), from(v(20.0, 15.0)), |_| false)
            .unwrap();
        assert_eq!(s.kind, SnapKind::Tangent);
        assert!(s.at.distance(touch) < 1e-9);

        // An end point still wins over a perpendicular foot at the same spot.
        let s = index
            .snap(v(0.1, 0.1), from(v(0.0, 6.0)), |_| false)
            .unwrap();
        assert_eq!(s.kind, SnapKind::Endpoint);
        // A foot at the segment's own start is no target.
        let s = index
            .snap(v(3.1, 0.1), from(v(3.0, 0.0)), |_| false)
            .unwrap();
        assert_eq!(s.kind, SnapKind::OnCurve);
    }
}
