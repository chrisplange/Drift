//! The patterns finishes are drawn with: tile joints, hatches, stipple and board lines, at
//! true size in a view's inches, clipped to an area with holes.
//!
//! An area is a simple polygon (either way round, concave or not) and its holes likewise.
//! What lies along the area's own edge, or a hole's, is left out: the outline is drawn by
//! whoever draws the area. Bad input (too few points, no area, a size that is zero or not a
//! number) gives nothing, and so does a pattern so fine that it would be more than
//! [`MAX_LINES`] lines or [`MAX_DOTS`] dots: at that size it is a tone, not a pattern.

use glam::DVec2;
use rooms_model::{Tile, TilePattern};

/// Lengths nearer than this are the same.
const EPS: f64 = 1e-7;
/// The most lines a pattern is generated with before clipping.
pub const MAX_LINES: usize = 200_000;
/// The most dots.
pub const MAX_DOTS: usize = 500_000;

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn ring_ok(ring: &[DVec2]) -> bool {
    if ring.len() < 3 || ring.iter().any(|p| !p.is_finite()) {
        return false;
    }
    let mut twice = 0.0;
    for (i, p) in ring.iter().enumerate() {
        twice += cross(*p, ring[(i + 1) % ring.len()]);
    }
    twice.abs() > EPS
}

/// An area and its holes, checked.
struct Region<'a> {
    outer: &'a [DVec2],
    holes: Vec<&'a [DVec2]>,
    min: DVec2,
    max: DVec2,
}

impl<'a> Region<'a> {
    fn new(area: &'a [DVec2], holes: &'a [Vec<DVec2>]) -> Option<Self> {
        if !ring_ok(area) {
            return None;
        }
        let mut min = area[0];
        let mut max = area[0];
        for p in area {
            min = min.min(*p);
            max = max.max(*p);
        }
        let holes = holes
            .iter()
            .map(Vec::as_slice)
            .filter(|h| ring_ok(h))
            .collect();
        Some(Self {
            outer: area,
            holes,
            min,
            max,
        })
    }

    fn rings(&self) -> impl Iterator<Item = &'a [DVec2]> + '_ {
        std::iter::once(self.outer).chain(self.holes.iter().copied())
    }

    /// Strictly inside: in the area, in no hole, and on no edge.
    fn contains(&self, p: DVec2) -> bool {
        if self.rings().any(|r| on_ring(r, p)) {
            return false;
        }
        in_ring(self.outer, p) && !self.holes.iter().any(|h| in_ring(h, p))
    }

    /// The pieces of a → b inside, in order along it.
    fn clip(&self, a: DVec2, b: DVec2, out: &mut Vec<[DVec2; 2]>) {
        let d = b - a;
        let len = d.length();
        if !len.is_finite() || len < EPS {
            return;
        }
        let mut ts = vec![0.0, 1.0];
        for ring in self.rings() {
            for (i, &c) in ring.iter().enumerate() {
                let e = ring[(i + 1) % ring.len()];
                let f = e - c;
                let flen = f.length();
                if flen < EPS {
                    continue;
                }
                let denom = cross(d, f);
                if denom.abs() <= 1e-12 * len * flen {
                    // Parallel. If along the same line, the edge's ends are where things change.
                    if (cross(c - a, d) / len).abs() < EPS {
                        ts.push((c - a).dot(d) / (len * len));
                        ts.push((e - a).dot(d) / (len * len));
                    }
                    continue;
                }
                let t = cross(c - a, f) / denom;
                let u = cross(c - a, d) / denom;
                let slack = EPS / flen;
                if u >= -slack && u <= 1.0 + slack {
                    ts.push(t);
                }
            }
        }
        ts.retain(|t| t.is_finite() && (0.0..=1.0).contains(t));
        ts.sort_by(f64::total_cmp);
        let mut run: Option<(f64, f64)> = None;
        for w in ts.windows(2) {
            let (t0, t1) = (w[0], w[1]);
            if (t1 - t0) * len < EPS {
                continue;
            }
            if self.contains(a + d * ((t0 + t1) / 2.0)) {
                run = Some(match run {
                    Some((s, e)) if (t0 - e) * len < EPS => (s, t1),
                    Some((s, e)) => {
                        out.push([a + d * s, a + d * e]);
                        (t0, t1)
                    }
                    None => (t0, t1),
                });
            }
        }
        if let Some((s, e)) = run {
            out.push([a + d * s, a + d * e]);
        }
    }
}

/// Even-odd: is `p` inside the ring? (Not meaningful on its edge.)
fn in_ring(ring: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

fn on_ring(ring: &[DVec2], p: DVec2) -> bool {
    ring.iter().enumerate().any(|(i, &a)| {
        let b = ring[(i + 1) % ring.len()];
        let d = b - a;
        let l2 = d.length_squared();
        let t = if l2 > 0.0 {
            ((p - a).dot(d) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a + d * t).distance(p) < EPS
    })
}

/// The parts of `segments` inside `area` and outside `holes`. A segment a hole crosses comes
/// back as its pieces, in order; one along an edge is dropped.
pub fn clip_segments(
    segments: &[[DVec2; 2]],
    area: &[DVec2],
    holes: &[Vec<DVec2>],
) -> Vec<[DVec2; 2]> {
    let mut out = Vec::new();
    if let Some(region) = Region::new(area, holes) {
        for s in segments {
            if s[0].is_finite() && s[1].is_finite() {
                region.clip(s[0], s[1], &mut out);
            }
        }
    }
    out
}

/// Segments that lie along one line and touch or overlap, joined into one: a straight joint
/// drawn tile by tile becomes a single line. Each comes back running left to right (or
/// upward); lines are sorted, so the result doesn't depend on the order given.
pub fn merge_segments(segments: &[[DVec2; 2]]) -> Vec<[DVec2; 2]> {
    // A line is told by its direction and how far it is from the origin, both rounded.
    const Q: f64 = 1e6;
    struct Piece {
        angle: i64,
        off: i64,
        dir: DVec2,
        offset: f64,
        t0: f64,
        t1: f64,
    }
    let mut pieces: Vec<Piece> = Vec::with_capacity(segments.len());
    for s in segments {
        let d = s[1] - s[0];
        let len = d.length();
        if !len.is_finite() || len < EPS || !s[0].is_finite() {
            continue;
        }
        let mut dir = d / len;
        if dir.x < -EPS || (dir.x.abs() <= EPS && dir.y < 0.0) {
            dir = -dir;
        }
        // Square-on lines exactly so: their ends come back exact.
        if dir.x.abs() <= EPS {
            dir = DVec2::Y;
        } else if dir.y.abs() <= EPS {
            dir = DVec2::X;
        }
        let normal = DVec2::new(-dir.y, dir.x);
        let offset = normal.dot(s[0]);
        let (ta, tb) = (dir.dot(s[0]), dir.dot(s[1]));
        pieces.push(Piece {
            angle: (dir.y.atan2(dir.x) * Q).round() as i64,
            off: (offset * Q).round() as i64,
            dir,
            offset,
            t0: ta.min(tb),
            t1: ta.max(tb),
        });
    }
    pieces.sort_by(|a, b| {
        (a.angle, a.off)
            .cmp(&(b.angle, b.off))
            .then(a.t0.total_cmp(&b.t0))
    });
    let mut out: Vec<[DVec2; 2]> = Vec::new();
    let mut i = 0;
    while i < pieces.len() {
        let first = &pieces[i];
        let (mut t0, mut t1) = (first.t0, first.t1);
        let at = |t: f64| first.dir * t + DVec2::new(-first.dir.y, first.dir.x) * first.offset;
        let mut j = i + 1;
        while j < pieces.len() && (pieces[j].angle, pieces[j].off) == (first.angle, first.off) {
            if pieces[j].t0 <= t1 + EPS {
                t1 = t1.max(pieces[j].t1);
            } else {
                out.push([at(t0), at(t1)]);
                (t0, t1) = (pieces[j].t0, pieces[j].t1);
            }
            j += 1;
        }
        out.push([at(t0), at(t1)]);
        i = j;
    }
    out
}

/// Whole steps of `step` covering `lo..=hi` measured from `from`: the first and the last.
fn steps(lo: f64, hi: f64, from: f64, step: f64) -> (i64, i64) {
    (
        ((lo - from) / step - 1e-9).floor() as i64,
        ((hi - from) / step + 1e-9).ceil() as i64,
    )
}

fn count(range: (i64, i64)) -> usize {
    // Saturating: sizes no drawing has (1e30 inches of a 1e-6 tile) must not overflow.
    range.1.saturating_sub(range.0).saturating_add(1).max(0) as usize
}

/// Tile joints over an area: one line down the middle of each joint, at the tile's true
/// size, clipped to the area and its holes; a straight joint is one segment until a hole or
/// the area's edge breaks it.
///
/// A tile's `w` and `h` are its module: the size it takes up on the wall, joint included
/// (a 3 x 6 tile courses at 3", eleven courses to 33"). A full tile sits with its lower left
/// corner at `origin`, and the pattern runs from there in every direction. Courses run
/// along x. `Brick` shifts each course half a tile along from the one below, `Third` a third
/// (three courses to the repeat), `Herringbone` lays tiles alternately along and up, the
/// one at `origin` the way the tile's `w` and `h` say.
pub fn tile_joints(
    area: &[DVec2],
    holes: &[Vec<DVec2>],
    tile: &Tile,
    origin: DVec2,
) -> Vec<[DVec2; 2]> {
    let Some(region) = Region::new(area, holes) else {
        return Vec::new();
    };
    let (w, h) = (tile.w, tile.h);
    if !(w.is_finite() && h.is_finite() && origin.is_finite()) || w < 1e-6 || h < 1e-6 {
        return Vec::new();
    }
    let lines = match tile.pattern {
        TilePattern::Stack => coursed(&region, w, h, origin, 1),
        TilePattern::Brick => coursed(&region, w, h, origin, 2),
        TilePattern::Third => coursed(&region, w, h, origin, 3),
        TilePattern::Herringbone => herringbone(&region, w, h, origin),
    };
    let mut out = Vec::new();
    for s in merge_segments(&lines) {
        region.clip(s[0], s[1], &mut out);
    }
    out
}

/// Courses `h` high of tiles `w` long, each course `w / repeat` along from the one below,
/// back in line every `repeat` courses.
fn coursed(region: &Region, w: f64, h: f64, origin: DVec2, repeat: i64) -> Vec<[DVec2; 2]> {
    let rows = steps(region.min.y, region.max.y, origin.y, h);
    let cols = steps(region.min.x, region.max.x, origin.x, w);
    if count(rows).saturating_mul(count(cols) + 2) > MAX_LINES {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for k in rows.0..=rows.1 {
        let y = origin.y + k as f64 * h;
        lines.push([DVec2::new(region.min.x, y), DVec2::new(region.max.x, y)]);
        if k == rows.1 {
            break;
        }
        let shift = w * k.rem_euclid(repeat) as f64 / repeat as f64;
        // One more column on the left makes up for the shift.
        for m in cols.0 - 1..=cols.1 {
            let x = origin.x + shift + m as f64 * w;
            lines.push([DVec2::new(x, y), DVec2::new(x, y + h)]);
        }
    }
    lines
}

/// The tiles of a herringbone over the box `min..max` (measured from the pattern's origin),
/// as (lower left corner, size). `long` and `short` are the tile's sides; the tile at the
/// origin lies along x.
fn herringbone_tiles(min: DVec2, max: DVec2, long: f64, short: f64) -> Option<Vec<(DVec2, DVec2)>> {
    // An L of two tiles, one lying and one standing on its left end, repeats by (short,
    // short) up the stair and by (long, -long) from stair to stair.
    let reach = long + short;
    let i = steps(
        min.x + min.y - 2.0 * reach,
        max.x + max.y + reach,
        0.0,
        2.0 * short,
    );
    let j = steps(
        min.x - max.y - 2.0 * reach,
        max.x - min.y + reach,
        0.0,
        2.0 * long,
    );
    if count(i).saturating_mul(count(j)).saturating_mul(8) > MAX_LINES {
        return None;
    }
    let mut tiles = Vec::new();
    for a in i.0..=i.1 {
        for b in j.0..=j.1 {
            let at = DVec2::new(short, short) * a as f64 + DVec2::new(long, -long) * b as f64;
            for (corner, size) in [
                (at, DVec2::new(long, short)),
                (at + DVec2::new(0.0, short), DVec2::new(short, long)),
            ] {
                let far = corner + size;
                if far.x > min.x - EPS
                    && far.y > min.y - EPS
                    && corner.x < max.x + EPS
                    && corner.y < max.y + EPS
                {
                    tiles.push((corner, size));
                }
            }
        }
    }
    Some(tiles)
}

fn herringbone(region: &Region, w: f64, h: f64, origin: DVec2) -> Vec<[DVec2; 2]> {
    // A tile taller than it is long: the same pattern with x and y changed over.
    let turned = h > w;
    let turn = |p: DVec2| if turned { DVec2::new(p.y, p.x) } else { p };
    let (long, short) = (w.max(h), w.min(h));
    let (a, b) = (turn(region.min - origin), turn(region.max - origin));
    let Some(tiles) = herringbone_tiles(a.min(b), a.max(b), long, short) else {
        return Vec::new();
    };
    let mut lines = Vec::with_capacity(tiles.len() * 4);
    for (corner, size) in tiles {
        let p = [
            corner,
            corner + DVec2::new(size.x, 0.0),
            corner + size,
            corner + DVec2::new(0.0, size.y),
        ];
        for k in 0..4 {
            lines.push([origin + turn(p[k]), origin + turn(p[(k + 1) % 4])]);
        }
    }
    lines
}

/// Parallel lines `spacing` apart at `angle_deg` (counter-clockwise from +x) over an area.
/// The lines are placed from the view's origin, not the area's corner, so hatches of
/// neighbouring areas line up and an area that grows keeps the lines it had.
pub fn hatch(
    area: &[DVec2],
    holes: &[Vec<DVec2>],
    spacing: f64,
    angle_deg: f64,
) -> Vec<[DVec2; 2]> {
    let Some(region) = Region::new(area, holes) else {
        return Vec::new();
    };
    if !(spacing.is_finite() && angle_deg.is_finite()) || spacing < 1e-6 {
        return Vec::new();
    }
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    let snap = |v: f64| if v.abs() < 1e-12 { 0.0 } else { v };
    let dir = DVec2::new(snap(cos), snap(sin));
    let normal = DVec2::new(-dir.y, dir.x);
    let corners = [
        region.min,
        DVec2::new(region.max.x, region.min.y),
        region.max,
        DVec2::new(region.min.x, region.max.y),
    ];
    let span = |axis: DVec2| {
        corners
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| {
                (lo.min(axis.dot(*c)), hi.max(axis.dot(*c)))
            })
    };
    let (n0, n1) = span(normal);
    let (t0, t1) = span(dir);
    let k = steps(n0, n1, 0.0, spacing);
    if count(k) > MAX_LINES {
        return Vec::new();
    }
    let mut out = Vec::new();
    for k in k.0..=k.1 {
        let at = normal * (k as f64 * spacing);
        region.clip(at + dir * t0, at + dir * t1, &mut out);
    }
    out
}

/// Vertical board joints `width` apart over an area, a board's left edge at `origin`'s x.
pub fn board_lines(
    area: &[DVec2],
    holes: &[Vec<DVec2>],
    width: f64,
    origin: DVec2,
) -> Vec<[DVec2; 2]> {
    let Some(region) = Region::new(area, holes) else {
        return Vec::new();
    };
    if !(width.is_finite() && origin.x.is_finite()) || width < 1e-6 {
        return Vec::new();
    }
    let k = steps(region.min.x, region.max.x, origin.x, width);
    if count(k) > MAX_LINES {
        return Vec::new();
    }
    let mut out = Vec::new();
    for k in k.0..=k.1 {
        let x = origin.x + k as f64 * width;
        region.clip(
            DVec2::new(x, region.min.y),
            DVec2::new(x, region.max.y),
            &mut out,
        );
    }
    out
}

/// A number from 0 up to 1 for a cell of the stipple's grid: the same every time.
fn scatter(i: i64, j: i64, salt: u64) -> f64 {
    let mut z = (i as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add(salt.wrapping_mul(0x1656_67B1_9E37_79F9));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Dots scattered over an area, one to every `spacing` x `spacing` square on average: the
/// middle of each. They look random and aren't: a dot's place depends only on where it is
/// in the view, so the same area gives the same dots on every run, and an area that grows or
/// gains a hole keeps the dots it had. No two dots are nearer than about 0.6 of `spacing`
/// (the office's stipple at one dot to 10 square points has them 2.5 to 3.6 pt apart).
/// The points are what a [`crate::ir::Shape::dots`] takes.
pub fn stipple(area: &[DVec2], holes: &[Vec<DVec2>], spacing: f64) -> Vec<DVec2> {
    // Each cell of a grid has one dot, anywhere in it; then dots too near one another push
    // apart, a few times. A push reaches two cells further each time, so working that
    // many cells beyond the area makes the dots within it the same whatever its extent.
    const ROUNDS: i64 = 4;
    const MARGIN: i64 = 2 * ROUNDS + 2;
    /// Dots nearer than this (in cells) push apart.
    const REACH: f64 = 0.95;
    let Some(region) = Region::new(area, holes) else {
        return Vec::new();
    };
    if !spacing.is_finite() || spacing < 1e-6 {
        return Vec::new();
    }
    let cell = |v: f64| (v / spacing).floor() as i64;
    let i = (cell(region.min.x), cell(region.max.x));
    let j = (cell(region.min.y), cell(region.max.y));
    if count(i).saturating_mul(count(j)) > MAX_DOTS
        || i.0.checked_sub(MARGIN).is_none()
        || j.0.checked_sub(MARGIN).is_none()
        || i.1.checked_add(MARGIN).is_none()
        || j.1.checked_add(MARGIN).is_none()
    {
        return Vec::new();
    }
    let (i0, j0) = (i.0 - MARGIN, j.0 - MARGIN);
    let cols = count(i) + 2 * MARGIN as usize;
    let rows = count(j) + 2 * MARGIN as usize;
    // In cells, measured from the grid's corner cell (so the sums below are the same
    // numbers wherever the area starts: the cells are told by their own i and j).
    let mut at: Vec<DVec2> = Vec::with_capacity(cols * rows);
    for b in 0..rows {
        for a in 0..cols {
            let (ci, cj) = (i0 + a as i64, j0 + b as i64);
            at.push(DVec2::new(
                ci as f64 + scatter(ci, cj, 1),
                cj as f64 + scatter(ci, cj, 2),
            ));
        }
    }
    for _ in 0..ROUNDS {
        let before = at.clone();
        for b in 0..rows {
            for a in 0..cols {
                let p = before[b * cols + a];
                let mut push = DVec2::ZERO;
                // In a fixed order, so the sum is the same sum every time.
                for nb in b.saturating_sub(2)..=(b + 2).min(rows - 1) {
                    for na in a.saturating_sub(2)..=(a + 2).min(cols - 1) {
                        if (na, nb) == (a, b) {
                            continue;
                        }
                        let d = p - before[nb * cols + na];
                        let len = d.length();
                        if len < REACH && len > 1e-12 {
                            push += d / len * ((REACH - len) / 2.0);
                        }
                    }
                }
                // A dot stays within a cell of where it began: pushes reach no further.
                let home = DVec2::new((i0 + a as i64) as f64, (j0 + b as i64) as f64);
                at[b * cols + a] =
                    (p + push).clamp(home - DVec2::splat(0.5), home + DVec2::splat(1.5));
            }
        }
    }
    let m = MARGIN as usize;
    let mut out = Vec::new();
    // Dots of the cells just outside may have been pushed in, and are wanted too.
    for b in m - 1..rows - m + 1 {
        for a in m - 1..cols - m + 1 {
            let p = at[b * cols + a] * spacing;
            if region.contains(p) {
                out.push(p);
            }
        }
    }
    out
}

/// Dots as short strokes, each `length` long and level, centred on its dot: for a drawing
/// that has only lines. (A [`crate::ir::Shape::dots`] draws the points themselves as round
/// dots; this is kept for what cannot.)
pub fn dot_strokes(dots: &[DVec2], length: f64) -> Vec<[DVec2; 2]> {
    if !length.is_finite() || length <= 0.0 {
        return Vec::new();
    }
    let half = DVec2::new(length / 2.0, 0.0);
    dots.iter()
        .filter(|p| p.is_finite())
        .map(|p| [*p - half, *p + half])
        .collect()
}

/// Dots every `pitch` along segments (a dotted hatch): placed from the view's origin along
/// each line, so the dots of a line cut in two by a hole keep their rhythm.
pub fn dots_along(segments: &[[DVec2; 2]], pitch: f64) -> Vec<DVec2> {
    if !pitch.is_finite() || pitch < 1e-6 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for s in segments {
        let d = s[1] - s[0];
        let len = d.length();
        if !len.is_finite() || len < EPS || !s[0].is_finite() {
            continue;
        }
        let dir = d / len;
        let t0 = dir.dot(s[0]);
        let first = (t0 / pitch - 1e-9).ceil() as i64;
        let last = ((t0 + len) / pitch + 1e-9).floor() as i64;
        if out.len().saturating_add(count((first, last))) > MAX_DOTS {
            return Vec::new();
        }
        for k in first..=last {
            out.push(s[0] + dir * (k as f64 * pitch - t0).clamp(0.0, len));
        }
    }
    out
}

/// The dots of glass: rows of dots `pitch` apart along diagonals `spacing` apart at
/// `angle_deg` ([`hatch`], then [`dots_along`]), as points for a [`crate::ir::Shape::dots`].
/// Every length is in the view's inches (turn the style's points into them with
/// [`crate::style::paper_pt`]). Like [`stipple`], the dots depend only on where they are in
/// the view.
pub fn dotted_hatch(
    area: &[DVec2],
    holes: &[Vec<DVec2>],
    spacing: f64,
    angle_deg: f64,
    pitch: f64,
) -> Vec<DVec2> {
    dots_along(&hatch(area, holes, spacing, angle_deg), pitch)
}

#[cfg(test)]
#[path = "pattern_tests.rs"]
mod tests;
