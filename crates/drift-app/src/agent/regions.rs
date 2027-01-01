//! The closed areas of a set of curves, numbered: so that an assistant can say which is
//! which ("1 is the seat, 4 and 5 the arm pads") and fill them by number.
//!
//! The numbers go by size, the largest first, so they are the same every time for the same
//! curves. Each area comes with a point inside it, how deep it is nested in others, and its
//! twin where the curves are the same on both sides of a line.

use drift_core::{DVec2, Shape, Units};
use drift_geom::regions::Region;
use drift_geom::simplify::Mirror;
use serde_json::{Value, json};

use super::args::{num, pt};

/// Twins are as large as each other within this part of their size, and a twin's middle is
/// within this part of the whole shape's size of where the other's is seen in the line.
const TWIN_ALIKE: f64 = 0.10;
const TWIN_NEAR: f64 = 0.02;

/// A closed area is a sliver, no part of the thing, where it is this thin: narrower (its
/// area over half its boundary's length) than this part of the whole shape's size, and its
/// area this small beside a circle's with the same boundary. Two edges drawn nearly along
/// each other (a back's straight edge and a seat's curved one) close strips like that
/// between them; they are not numbered, listed or filled.
const SLIVER_WIDE: f64 = 3e-3;
const SLIVER_ROUND: f64 = 0.06;

/// Whether `region` is a sliver in a shape `size` across.
fn is_sliver(region: &Region, size: f64) -> bool {
    let (area, around) = (region.area, region.perimeter);
    if around <= 0.0 || around.is_nan() {
        return false;
    }
    let round = 4.0 * std::f64::consts::PI * area / (around * around);
    2.0 * area / around < size * SLIVER_WIDE && round < SLIVER_ROUND
}

/// The size of what `regions` cover.
fn size_of(regions: &[Region]) -> f64 {
    let mut size = drift_core::Bounds::EMPTY;
    for r in regions {
        size.include(r.bounds.min);
        size.include(r.bounds.max);
    }
    if size.is_empty() {
        0.0
    } else {
        (size.max - size.min).max_element()
    }
}

/// How many slivers `shapes` close: areas [`numbered`] leaves out.
pub(super) fn slivers(shapes: &[Shape]) -> usize {
    let regions = drift_geom::regions::regions(shapes);
    let size = size_of(&regions);
    regions.iter().filter(|r| is_sliver(r, size)).count()
}

/// One closed area. Its number is its place in the list, from 1.
pub(super) struct Numbered {
    pub region: Region,
    /// A point inside it (and in no area nested in it).
    pub at: DVec2,
    /// How many other areas it is inside.
    pub depth: usize,
    /// The number of the area it is seen as in the mirror line: its own, where it lies
    /// across that line.
    pub twin: Option<usize>,
}

/// A point inside `region`: its centroid where that is inside, else the middle of its
/// widest stretch along a level through it.
pub(super) fn inside(region: &Region) -> DVec2 {
    if region.contains(region.centroid) {
        return region.centroid;
    }
    let b = region.bounds;
    let flat = drift_core::tolerance::FLATTEN_MM;
    let outline = region.outer.polygon(flat);
    let mut best: Option<(f64, DVec2)> = None;
    for k in 1..16 {
        let y = b.min.y + (b.max.y - b.min.y) * f64::from(k) / 16.0;
        // Where the level crosses the outline, in order: inside between each pair.
        let mut xs: Vec<f64> = (0..outline.len())
            .filter_map(|i| {
                let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
                ((p.y > y) != (q.y > y)).then(|| p.x + (y - p.y) * (q.x - p.x) / (q.y - p.y))
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let p = DVec2::new((pair[0] + pair[1]) / 2.0, y);
            let width = pair[1] - pair[0];
            if region.contains(p) && best.is_none_or(|(w, _)| width > w) {
                best = Some((width, p));
            }
        }
    }
    best.map_or(region.centroid, |(_, p)| p)
}

/// The closed areas `shapes` make, numbered: all but the slivers ([`slivers`]).
pub(super) fn numbered(shapes: &[Shape]) -> Vec<Numbered> {
    let mut regions = drift_geom::regions::regions(shapes);
    let whole = size_of(&regions);
    regions.retain(|r| !is_sliver(r, whole));
    regions.sort_by(|a, b| {
        let by = |r: &Region| (r.centroid.x, r.centroid.y);
        b.area
            .total_cmp(&a.area)
            .then(by(a).0.total_cmp(&by(b).0))
            .then(by(a).1.total_cmp(&by(b).1))
    });
    let mut size = drift_core::Bounds::EMPTY;
    for r in &regions {
        size.include(r.bounds.min);
        size.include(r.bounds.max);
    }
    let size = if size.is_empty() {
        0.0
    } else {
        (size.max - size.min).max_element()
    };
    // A twin is about as large, and about where this one's middle is seen in the line.
    let near = size * TWIN_NEAR;
    let twin_in = |mirror: Mirror, k: usize| -> Option<usize> {
        let seen = mirror.of(regions[k].centroid);
        let alike = |r: &Region| (r.area - regions[k].area).abs() <= TWIN_ALIKE * regions[k].area;
        regions
            .iter()
            .enumerate()
            .filter(|(_, r)| alike(r) && r.centroid.distance(seen) <= near)
            .min_by(|a, b| {
                let d = |r: &Region| r.centroid.distance(seen);
                d(a.1).total_cmp(&d(b.1))
            })
            .map(|(j, _)| j)
    };
    // The line: the one the curves are the same on both sides of, to a hair; else, for a
    // shape that is only nearly so (a chair whose two arms were drawn apart), the level or
    // upright through the largest area's middle that pairs the most areas, two pairs at
    // least.
    let pairs = |mirror: Mirror| {
        let paired = |k: &usize| twin_in(mirror, *k).is_some_and(|j| j != *k);
        (0..regions.len()).filter(paired).count()
    };
    let mirror = Mirror::of_shapes(shapes, (size * 1e-3).min(1.0)).or_else(|| {
        let middle = regions.first()?.centroid;
        [true, false]
            .into_iter()
            .map(|level| Mirror {
                level,
                at: if level { middle.y } else { middle.x },
            })
            .map(|m| (pairs(m), m))
            .filter(|(n, _)| *n >= 4)
            .max_by_key(|(n, _)| *n)
            .map(|(_, m)| m)
    });
    let at: Vec<DVec2> = regions.iter().map(inside).collect();
    let depth = |k: usize| {
        let others = regions.iter().enumerate().filter(|(j, _)| *j != k);
        // (Its box first: testing every area's outline against every other is too many
        // where a finely drawn thing has hundreds.)
        let within = |r: &Region| {
            let (b, p) = (r.bounds, at[k]);
            p.x >= b.min.x && p.x <= b.max.x && p.y >= b.min.y && p.y <= b.max.y
        };
        others
            .filter(|(_, r)| within(r) && r.outer.contains(at[k]))
            .count()
    };
    let twin = |k: usize| twin_in(mirror?, k).map(|j| j + 1);
    let (depths, twins): (Vec<usize>, Vec<Option<usize>>) =
        (0..regions.len()).map(|k| (depth(k), twin(k))).unzip();
    regions
        .into_iter()
        .zip(at)
        .zip(depths.into_iter().zip(twins))
        .map(|((region, at), (depth, twin))| Numbered {
            region,
            at,
            depth,
            twin,
        })
        .collect()
}

/// The areas as a tool lists them; `filled` says what each is filled with, if it is.
pub(super) fn listing(
    areas: &[Numbered],
    units: Units,
    filled: impl Fn(&Numbered) -> Option<Value>,
) -> Value {
    let list: Vec<Value> = areas
        .iter()
        .enumerate()
        .map(|(k, a)| {
            let b = a.region.bounds;
            let mut v = json!({
                "n": k + 1,
                "area_mm2": num(a.region.area),
                "area": units.format_area(a.region.area),
                "at": pt(a.at),
                "bounds": [num(b.min.x), num(b.min.y), num(b.max.x), num(b.max.y)],
                "inside": a.depth,
            });
            match a.twin {
                Some(n) if n == k + 1 => v["twin"] = json!("itself"),
                Some(n) => v["twin"] = json!(n),
                None => {}
            }
            if let Some(fill) = filled(a) {
                v["fill"] = fill;
            }
            v
        })
        .collect();
    json!(list)
}

/// Where each area's number goes in a picture.
pub(super) fn marks(areas: &[Numbered]) -> Vec<(DVec2, String)> {
    let numbered = areas.iter().enumerate();
    numbered.map(|(k, a)| (a.at, (k + 1).to_string())).collect()
}
