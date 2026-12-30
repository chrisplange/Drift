//! A hatch pattern as one rectangular tile, for programs whose patterns are a tile laid edge
//! to edge (Illustrator's swatches), not families of lines.
//!
//! A rectangle `w` × `h` is a tile of a pattern when moving the pattern by `(w, 0)` and by
//! `(0, h)` puts it onto itself. Not every pattern has one of a size worth drawing: families
//! at odd angles, or whose dashes step by lengths with nothing in common, repeat only over
//! metres, or never.

use drift_core::{DVec2, tolerance};
use drift_geom::regions::Region;

use crate::hatch::{Hatching, Placement, hatch};
use crate::pattern::{PatLine, Pattern, Tile};

/// How far (mm, at scale 1) a pattern may be from itself one tile on: pattern files give their
/// sizes to four or five places.
const NEAR: f64 = 5e-4;

/// How many of its own steps a family, or the whole tile, may take to come round.
const STEPS: i64 = 60;

/// The most lines and arcs in a tile.
const LIMIT: usize = 5_000;

/// The moves along one axis that put a part of a pattern onto itself.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Repeat {
    /// Any: lines along the axis.
    Any,
    /// The multiples of this.
    Every(f64),
    /// None within reach.
    Never,
}

/// `v` is a whole multiple of `step`.
fn multiple(v: f64, step: f64) -> bool {
    ((v / step).round() * step - v).abs() <= NEAR
}

fn of_family(l: &PatLine, axis: DVec2) -> Repeat {
    let d = DVec2::from_angle(l.angle.to_radians());
    // How far a unit along the axis goes across the lines, and along them.
    let (across, on) = (axis.dot(d.perp()), axis.dot(d));
    let period: f64 = l.dashes.iter().map(|v| v.abs()).sum();
    let dashed = period > tolerance::NONE;
    if across.abs() < tolerance::SAME_ANGLE {
        return if dashed {
            Repeat::Every(period)
        } else {
            Repeat::Any
        };
    }
    if l.delta.y.abs() < tolerance::NONE {
        return Repeat::Never;
    }
    let step = l.delta.y / across;
    (1..=STEPS)
        .map(|k| (k as f64, step * k as f64))
        .find(|(k, w)| !dashed || multiple(w * on - k * l.delta.x, period))
        .map_or(Repeat::Never, |(_, w)| Repeat::Every(w.abs()))
}

fn of_tile(t: &Tile, axis: DVec2) -> Repeat {
    let mut least = f64::INFINITY;
    for i in 0..=STEPS {
        for j in -STEPS..=STEPS {
            let v = t.a * i as f64 + t.b * j as f64;
            let w = v.dot(axis).abs();
            if v.perp_dot(axis).abs() <= NEAR && w > NEAR {
                least = least.min(w);
            }
        }
    }
    if least.is_finite() {
        Repeat::Every(least)
    } else {
        Repeat::Never
    }
}

/// The shortest move along `axis` that puts the whole pattern onto itself.
fn along(pattern: &Pattern, axis: DVec2) -> Repeat {
    let mut steps = Vec::new();
    let parts = (pattern.lines.iter().map(|l| of_family(l, axis)))
        .chain(pattern.tile.iter().map(|t| of_tile(t, axis)));
    for part in parts {
        match part {
            Repeat::Any => {}
            Repeat::Every(w) => steps.push(w),
            Repeat::Never => return Repeat::Never,
        }
    }
    let longest = steps.iter().copied().fold(0.0, f64::max);
    if longest <= 0.0 {
        return Repeat::Any;
    }
    (1..=STEPS)
        .map(|m| longest * m as f64)
        .find(|w| steps.iter().all(|s| multiple(*w, *s)))
        .map_or(Repeat::Never, Repeat::Every)
}

/// The width and height of `pattern`'s rectangular tile, at scale 1 and angle 0; `None` when
/// it has none of a size worth drawing.
pub fn tile_size(pattern: &Pattern) -> Option<DVec2> {
    match (along(pattern, DVec2::X), along(pattern, DVec2::Y)) {
        (Repeat::Every(w), Repeat::Every(h)) => Some(DVec2::new(w, h)),
        // (Lines along an axis: a tile as long as it is wide.)
        (Repeat::Every(v), Repeat::Any) | (Repeat::Any, Repeat::Every(v)) => Some(DVec2::splat(v)),
        _ => None,
    }
}

/// What is drawn in `pattern`'s tile (from (0, 0) to its [size](tile_size), at scale 1 and
/// angle 0) and `margin` past it all round: a line cut off at the edge would show a notch
/// where it meets the next tile's. `None` when it has no tile, or one with too much in it.
pub fn tile(pattern: &Pattern, margin: f64) -> Option<(DVec2, Hatching)> {
    let size = tile_size(pattern)?;
    let margin = DVec2::splat(margin);
    let area = Region::rectangle(-margin, size + margin);
    let drawn = hatch(&area, pattern, &Placement::default(), None, LIMIT);
    (!drawn.truncated && !(drawn.segments.is_empty() && drawn.arcs.is_empty()))
        .then_some((size, drawn))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::builtin;

    /// Every built-in pattern with a tile draws the same one tile along, and one tile up: each
    /// piece of its lines and arcs has a piece of the moved pattern where it is.
    #[test]
    fn a_tile_repeats_the_pattern_both_ways() {
        let mut without = Vec::new();
        for p in builtin() {
            let Some((size, _)) = tile(p, 0.0) else {
                without.push(p.name.as_str());
                continue;
            };
            let window = Region::rectangle(size * 0.21, size * 0.21 + size.min(DVec2::splat(60.0)));
            let at = |origin| {
                let placement = Placement {
                    origin,
                    ..Placement::default()
                };
                hatch(&window, p, &placement, None, 100_000)
            };
            let still = at(DVec2::ZERO);
            for by in [DVec2::new(size.x, 0.0), DVec2::new(0.0, size.y)] {
                let moved = at(by);
                // (Lengths, not pieces: a dash that just reaches the window is there or not by
                // a rounding.)
                let length = |h: &Hatching| {
                    let lines = h.segments.iter().map(|[a, b]| a.distance(*b));
                    let arcs = h.arcs.iter().map(|a| a.radius * a.sweep);
                    lines.chain(arcs).sum::<f64>()
                };
                let (a, b) = (length(&still), length(&moved));
                assert!(
                    (a - b).abs() <= 0.002 * a + 0.01,
                    "{} {size}: {a} {b}",
                    p.name
                );
                for [a, b] in still.segments.iter().filter(|[a, b]| a.distance(*b) > 0.05) {
                    let mid = (*a + *b) / 2.0;
                    let near = moved.segments.iter().any(|[c, d]| {
                        let along = (*d - *c).normalize_or_zero();
                        let t = (mid - *c).dot(along).clamp(0.0, c.distance(*d));
                        (*c + along * t).distance(mid) < 0.01
                    });
                    assert!(near, "{} {size}: nothing at {mid} moved by {by}", p.name);
                }
            }
        }
        // (Exported as lines.)
        let no_tile = [
            "CONCRETE",
            "CONCRETE-LT",
            "SAND",
            "STONE",
            "PLYWOOD",
            "PLASTER",
            "ASHLAR-COURSED",
            "MULCH",
        ];
        assert_eq!(without, no_tile);
    }

    #[test]
    fn tiles_are_the_size_the_pattern_repeats_at() {
        let size = |name| tile_size(crate::find(name).unwrap());
        let near = |name, w: f64, h: f64| {
            let s = size(name).unwrap_or_else(|| panic!("{name} has no tile"));
            assert!(s.distance(DVec2::new(w, h)) < 1e-3, "{name}: {s}");
        };
        let diagonal = 3.175 * std::f64::consts::SQRT_2;
        near("ANSI31", diagonal, diagonal);
        near("ANSI37", diagonal, diagonal);
        near("LINES", 3.175, 3.175);
        near("GRID", 3.175, 3.175);
        near("DOTS", 3.175, 3.175);
        near("ISO03W100", 30.0, 5.0);
        near("GRASS", 11.0, 14.0);
        near("TILE:600x300:3:0", 600.0, 900.0);
        assert_eq!(size("CONCRETE"), None);
    }
}
