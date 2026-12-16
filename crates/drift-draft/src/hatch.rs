//! Hatch lines clipped exactly to a region.
//!
//! Each pattern family is a set of parallel lines. For each line, crossings with the region's
//! boundary edges (lines and arcs, holes included) are found analytically in `f64`, sorted,
//! and paired into inside intervals (even–odd), which the family's dash pattern then cuts into
//! segments. Arcs are split where they turn back across the scan direction, so every piece
//! crosses a scan line at most once.
//!
//! A pattern's tile (a cell of lines and arcs, repeated) is laid cell by cell over the region.
//! Its lines are cut the same way; an arc is cut where its circle meets the boundary, and the
//! pieces whose middle is inside are kept, so curves stay true arcs.

use std::f64::consts::{PI, TAU};

use drift_core::tolerance;
use drift_core::{Bounds, DVec2};
use drift_geom::regions::{Edge, Region};

use crate::pattern::{Pattern, SizedFinish, Tile, TileShape};

/// Where and how big a pattern is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub scale: f64,
    /// Degrees counter-clockwise.
    pub angle: f64,
    pub origin: DVec2,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            scale: 1.0,
            angle: 0.0,
            origin: DVec2::ZERO,
        }
    }
}

/// An arc of a hatch: counter-clockwise from `start` over `sweep` radians (2π: a circle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HatchArc {
    pub center: DVec2,
    pub radius: f64,
    pub start: f64,
    pub sweep: f64,
}

impl HatchArc {
    pub fn is_circle(&self) -> bool {
        self.sweep >= TAU - tolerance::SAME_ANGLE
    }
}

/// Hatch segments and arcs in world coordinates. A segment with equal ends is a dot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hatching {
    pub segments: Vec<[DVec2; 2]>,
    /// The curves of a pattern's tile.
    pub arcs: Vec<HatchArc>,
    /// The segment limit was reached (the pattern is too dense for the area asked for).
    pub truncated: bool,
}

/// Hatch `region` with `pattern`. Only the part inside `window` (if given) is generated, and
/// at most `limit` segments and arcs.
pub fn hatch(
    region: &Region,
    pattern: &Pattern,
    placement: &Placement,
    window: Option<Bounds>,
    limit: usize,
) -> Hatching {
    let mut out = Hatching::default();
    let scale = placement.scale.abs().max(tolerance::NONE);
    let rotation = DVec2::from_angle(placement.angle.to_radians());
    let mut bounds = Bounds::EMPTY;
    for p in region.outer.polygon(drift_core::tolerance::FLATTEN_MM) {
        bounds.include(p);
    }
    if bounds.is_empty() {
        return out;
    }
    let pad = bounds.size().max_element() * 0.01;
    bounds.min -= DVec2::splat(pad);
    bounds.max += DVec2::splat(pad);
    let area = match window {
        Some(w) if !w.intersects(&bounds) => return out,
        Some(w) => Bounds {
            min: bounds.min.max(w.min),
            max: bounds.max.min(w.max),
        },
        None => bounds,
    };
    let edges: Vec<&Edge> = std::iter::once(&region.outer)
        .chain(region.holes.iter())
        .flat_map(|l| l.edges.iter())
        .collect();

    for family in &pattern.lines {
        let d = DVec2::from_angle((family.angle + placement.angle).to_radians());
        let n = d.perp();
        let o = placement.origin + rotation.rotate(family.origin * scale);
        let dx = family.delta.x * scale;
        let dy = family.delta.y * scale;
        let dashes: Vec<f64> = family.dashes.iter().map(|v| v * scale).collect();
        // Which lines cross the area: v = k·dy across the family.
        let corners = [
            area.min,
            DVec2::new(area.max.x, area.min.y),
            area.max,
            DVec2::new(area.min.x, area.max.y),
        ];
        let vs = corners.map(|c| (c - o).dot(n));
        let (vmin, vmax) = (
            vs.iter().copied().fold(f64::INFINITY, f64::min),
            vs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        let (k0, k1) = if dy.abs() < tolerance::NONE {
            if vmin <= 0.0 && vmax >= 0.0 {
                (0, 0)
            } else {
                continue;
            }
        } else {
            let (a, b) = (vmin / dy, vmax / dy);
            (a.min(b).ceil() as i64, a.max(b).floor() as i64)
        };
        if k1 < k0 {
            continue;
        }
        // abs_diff: the line numbers can be as far apart as i64::MIN and i64::MAX (#708).
        if u128::from(k1.abs_diff(k0)) > limit as u128 {
            out.truncated = true;
            return out;
        }
        // Scan slightly off each line, so vertices exactly on it don't count twice.
        let nudge = tolerance::SAME * dy.abs().max(tolerance::TINY_MM);
        let mut crossings: Vec<f64> = Vec::new();
        for k in k0..=k1 {
            let c = k as f64 * dy;
            crossings.clear();
            for e in &edges {
                edge_crossings(e, o, d, n, c, c + nudge, &mut crossings);
            }
            if crossings.len() < 2 {
                continue;
            }
            crossings.sort_by(f64::total_cmp);
            let base = o + n * c;
            let (wu0, wu1) = match clip_to(area, base, d) {
                Some(r) => r,
                None => continue,
            };
            let phase = k as f64 * dx;
            for [a, b] in crossings.as_chunks::<2>().0 {
                let (ua, ub) = (a.max(wu0), b.min(wu1));
                if ub <= ua {
                    continue;
                }
                if !emit(&mut out, base, d, ua, ub, phase, &dashes, limit) {
                    out.truncated = true;
                    return out;
                }
            }
        }
    }
    if let Some(tile) = &pattern.tile
        && !lay_tiles(&mut out, tile, placement, &edges, area, limit)
    {
        out.truncated = true;
    }
    out
}

/// Lay `tile` over `area`, cell by cell, keeping what is inside the boundary `edges`. Returns
/// false at the limit.
fn lay_tiles(
    out: &mut Hatching,
    tile: &Tile,
    placement: &Placement,
    edges: &[&Edge],
    area: Bounds,
    limit: usize,
) -> bool {
    let scale = placement.scale.abs().max(tolerance::NONE);
    let rotation = DVec2::from_angle(placement.angle.to_radians());
    let to_world = |p: DVec2| placement.origin + rotation.rotate(p * scale);
    let to_tile =
        |w: DVec2| DVec2::new(rotation.x, -rotation.y).rotate(w - placement.origin) / scale;
    // What one cell draws, in the tile's coordinates.
    let mut content = Bounds::EMPTY;
    for s in &tile.shapes {
        match *s {
            TileShape::Line { a, b } => {
                content.include(a);
                content.include(b);
            }
            TileShape::Arc { center, radius, .. } => {
                content.include(center - DVec2::splat(radius));
                content.include(center + DVec2::splat(radius));
            }
        }
    }
    let det = tile.a.perp_dot(tile.b);
    if content.is_empty() || det.abs() <= tolerance::NONE {
        return true;
    }
    // The cells that can reach the area: cell (i, j) draws within content + i·a + j·b.
    let (mut lo, mut hi) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for w in [
        area.min,
        DVec2::new(area.max.x, area.min.y),
        area.max,
        DVec2::new(area.min.x, area.max.y),
    ] {
        for c in [
            content.min,
            DVec2::new(content.max.x, content.min.y),
            content.max,
            DVec2::new(content.min.x, content.max.y),
        ] {
            let p = to_tile(w) - c;
            let ij = DVec2::new(p.perp_dot(tile.b), tile.a.perp_dot(p)) / det;
            lo = lo.min(ij);
            hi = hi.max(ij);
        }
    }
    let (lo, hi) = (lo.floor(), hi.ceil());
    let cells = (hi.x - lo.x + 1.0) * (hi.y - lo.y + 1.0);
    if !cells.is_finite() || cells > limit as f64 {
        return false;
    }
    let mut cuts = Vec::new();
    for i in lo.x as i64..=hi.x as i64 {
        for j in lo.y as i64..=hi.y as i64 {
            let cell = tile.a * i as f64 + tile.b * j as f64;
            for s in &tile.shapes {
                match *s {
                    TileShape::Line { a, b } => {
                        let (a, b) = (to_world(a + cell), to_world(b + cell));
                        let mut reach = Bounds::EMPTY;
                        reach.include(a);
                        reach.include(b);
                        if reach.intersects(&area) {
                            clip_line(out, edges, a, b, &mut cuts);
                        }
                    }
                    TileShape::Arc {
                        center,
                        radius,
                        start,
                        sweep,
                    } => {
                        let center = to_world(center + cell);
                        let radius = radius * scale;
                        let reach = Bounds::from_center_half_size(center, DVec2::splat(radius));
                        if reach.intersects(&area) {
                            // Counter-clockwise, turned with the pattern.
                            let (start, sweep) = if sweep < 0.0 {
                                (start + sweep, -sweep)
                            } else {
                                (start, sweep)
                            };
                            let arc = HatchArc {
                                center,
                                radius,
                                start: (start + placement.angle).to_radians(),
                                sweep: sweep.to_radians().min(TAU),
                            };
                            clip_arc(out, edges, arc, &mut cuts);
                        }
                    }
                }
                if out.segments.len() + out.arcs.len() >= limit {
                    return false;
                }
            }
        }
    }
    true
}

/// Whether `p` is inside the boundary (even–odd, holes out): a ray from it along +x crosses
/// the edges an odd number of times.
fn inside(edges: &[&Edge], p: DVec2, cuts: &mut Vec<f64>) -> bool {
    cuts.clear();
    for e in edges {
        edge_crossings(e, p, DVec2::X, DVec2::Y, 0.0, tolerance::TINY_MM, cuts);
    }
    cuts.iter().filter(|u| **u > 0.0).count() % 2 == 1
}

/// The parts of the line from `a` to `b` inside the boundary.
fn clip_line(out: &mut Hatching, edges: &[&Edge], a: DVec2, b: DVec2, cuts: &mut Vec<f64>) {
    let len = a.distance(b);
    if len <= tolerance::NONE {
        return;
    }
    let d = (b - a) / len;
    cuts.clear();
    for e in edges {
        edge_crossings(e, a, d, d.perp(), 0.0, tolerance::TINY_MM, cuts);
    }
    cuts.sort_by(f64::total_cmp);
    for [ua, ub] in cuts.as_chunks::<2>().0 {
        let (ua, ub) = (ua.max(0.0), ub.min(len));
        if ub > ua {
            out.segments.push([a + d * ua, a + d * ub]);
        }
    }
}

/// The parts of `arc` inside the boundary: it is cut where its circle meets an edge, and each
/// piece is kept if it is inside (so a touch without a crossing cuts nothing off).
fn clip_arc(out: &mut Hatching, edges: &[&Edge], arc: HatchArc, cuts: &mut Vec<f64>) {
    let HatchArc {
        center,
        radius,
        start,
        sweep,
    } = arc;
    let whole = arc.is_circle();
    let mut stops: Vec<f64> = Vec::new();
    for e in edges {
        circle_hits(center, radius, e, &mut |p: DVec2| {
            let q = p - center;
            let t = (q.y.atan2(q.x) - start).rem_euclid(TAU);
            if whole || t < sweep {
                stops.push(t);
            }
        });
    }
    stops.sort_by(f64::total_cmp);
    // A circle is cut from its first crossing round (not at an angle of its own that nothing
    // crosses).
    let start = match stops.first() {
        Some(&first) if whole => {
            for t in &mut stops {
                *t -= first;
            }
            start + first
        }
        _ => {
            stops.insert(0, 0.0);
            start
        }
    };
    stops.push(sweep);
    let at = |t: f64| center + DVec2::from_angle(start + t) * radius;
    // A piece is all in or all out, but a point of it may touch the boundary without crossing
    // (a scallop whose top is on an edge), where in and out can't be told: two points are
    // asked, and a third if they disagree.
    let mut within = |a: f64, b: f64| {
        let mut ask = |f: f64| inside(edges, at(a + (b - a) * f), cuts);
        let (first, second) = (ask(0.3), ask(0.7));
        if first == second { first } else { ask(0.5) }
    };
    let mut run: Option<(f64, f64)> = None;
    for w in stops.windows(2) {
        if w[1] - w[0] <= tolerance::SAME_ANGLE {
            continue;
        }
        if within(w[0], w[1]) {
            run = Some((run.map_or(w[0], |r| r.0), w[1]));
        } else if let Some((a, b)) = run.take() {
            out.arcs.push(HatchArc {
                center,
                radius,
                start: start + a,
                sweep: b - a,
            });
        }
    }
    if let Some((a, b)) = run {
        out.arcs.push(HatchArc {
            center,
            radius,
            start: start + a,
            sweep: b - a,
        });
    }
}

/// Where the circle round `center` meets an edge.
fn circle_hits(center: DVec2, radius: f64, e: &Edge, hit: &mut impl FnMut(DVec2)) {
    match *e {
        Edge::Line { a, b } => {
            // |a + t·d − center|² = radius², for t in 0..1.
            let d = b - a;
            let f = a - center;
            let qa = d.length_squared();
            if qa <= tolerance::NONE {
                return;
            }
            let half_b = f.dot(d);
            let disc = half_b * half_b - qa * (f.length_squared() - radius * radius);
            if disc < 0.0 {
                return;
            }
            let root = disc.sqrt();
            for t in [(-half_b - root) / qa, (-half_b + root) / qa] {
                if (0.0..=1.0).contains(&t) {
                    hit(a + d * t);
                }
            }
        }
        Edge::Arc {
            center: other,
            radius: r2,
            start,
            sweep,
        } => {
            let between = other - center;
            let dist = between.length();
            if dist <= tolerance::NONE || dist > radius + r2 || dist < (radius - r2).abs() {
                return;
            }
            // Along the line of centres to the chord the circles share, then half the chord
            // either way.
            let along = (dist * dist + radius * radius - r2 * r2) / (2.0 * dist);
            let half = (radius * radius - along * along).max(0.0).sqrt();
            let u = between / dist;
            for side in [half, -half] {
                let p = center + u * along + u.perp() * side;
                let q = p - other;
                let phi = q.y.atan2(q.x);
                let t = if sweep >= 0.0 {
                    (phi - start).rem_euclid(TAU)
                } else {
                    (start - phi).rem_euclid(TAU)
                };
                if t <= sweep.abs() + tolerance::SAME_ANGLE {
                    hit(p);
                }
            }
        }
    }
}

/// Emit the dashes of one inside interval. Returns false at the segment limit.
#[allow(clippy::too_many_arguments)]
fn emit(
    out: &mut Hatching,
    base: DVec2,
    d: DVec2,
    ua: f64,
    ub: f64,
    phase: f64,
    dashes: &[f64],
    limit: usize,
) -> bool {
    let at = |u: f64| base + d * u;
    let period: f64 = dashes.iter().map(|v| v.abs()).sum();
    if dashes.is_empty() || period <= tolerance::NONE {
        out.segments.push([at(ua), at(ub)]);
        return out.segments.len() < limit;
    }
    let mut s = phase + ((ua - phase) / period).floor() * period;
    while s < ub {
        for &e in dashes {
            let len = e.abs();
            if e > 0.0 {
                let (a, b) = (s.max(ua), (s + len).min(ub));
                if b > a {
                    out.segments.push([at(a), at(b)]);
                }
            } else if e == 0.0 && s >= ua && s <= ub {
                out.segments.push([at(s), at(s)]);
            }
            if out.segments.len() >= limit {
                return false;
            }
            s += len;
            if s >= ub {
                break;
            }
        }
    }
    true
}

/// The `u` range of the line `base + u·d` inside `b`.
fn clip_to(b: Bounds, base: DVec2, d: DVec2) -> Option<(f64, f64)> {
    b.clip_line(base, d).filter(|(lo, hi)| hi > lo)
}

/// Crossings of the scan line `v = c` (in the frame of `o`, `d`, `n`) with an edge, as `u`
/// values along the line. Whether the edge crosses is decided at `side` (just off the line),
/// so a vertex on the line counts once; where it crosses is found on the line itself.
fn edge_crossings(e: &Edge, o: DVec2, d: DVec2, n: DVec2, c: f64, side: f64, out: &mut Vec<f64>) {
    match *e {
        Edge::Line { a, b } => {
            let (va, vb) = ((a - o).dot(n), (b - o).dot(n));
            if (va > side) != (vb > side) {
                let t = ((c - va) / (vb - va)).clamp(0.0, 1.0);
                out.push((a + (b - a) * t - o).dot(d));
            }
        }
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let vc = (center - o).dot(n);
            let beta = n.y.atan2(n.x);
            // Split where v turns (φ = β or β + π) so each piece is monotone.
            let mut ts = vec![0.0];
            for psi in [beta, beta + PI] {
                let t = if sweep >= 0.0 {
                    (psi - start).rem_euclid(TAU)
                } else {
                    -(start - psi).rem_euclid(TAU)
                };
                if t.abs() > tolerance::NONE && t.abs() < sweep.abs() - tolerance::NONE {
                    ts.push(t);
                }
            }
            ts.push(sweep);
            ts.sort_by(|a, b| {
                if sweep >= 0.0 {
                    a.total_cmp(b)
                } else {
                    b.total_cmp(a)
                }
            });
            let v = |phi: f64| vc + radius * (phi - beta).cos();
            for w in ts.windows(2) {
                let (p1, p2) = (start + w[0], start + w[1]);
                if (v(p1) > side) != (v(p2) > side) {
                    let x = ((c - vc) / radius).clamp(-1.0, 1.0);
                    let acos = x.acos();
                    let (lo, hi) = if p1 <= p2 { (p1, p2) } else { (p2, p1) };
                    let pick = [beta + acos, beta - acos]
                        .into_iter()
                        .flat_map(|phi| (-2..=2).map(move |m| phi + m as f64 * TAU))
                        .filter(|phi| {
                            *phi >= lo - tolerance::SAME_ANGLE && *phi <= hi + tolerance::SAME_ANGLE
                        })
                        .min_by(|a, b| {
                            let mid = (lo + hi) / 2.0;
                            (a - mid).abs().total_cmp(&(b - mid).abs())
                        });
                    if let Some(phi) = pick {
                        let p = center + DVec2::from_angle(phi) * radius;
                        out.push((p - o).dot(d));
                    }
                }
            }
        }
    }
}

/// How many units of a finish made to size an area takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileCount {
    /// Units that fit whole.
    pub whole: usize,
    /// Units the outline cuts.
    pub cut: usize,
    /// The narrowest piece a cut leaves (so a layout can be moved off a sliver).
    pub smallest_cut: Option<f64>,
}

/// Count the units of `finish`, laid out as `placement` has it, in `region`: those wholly
/// inside and those its outline (or a hole) cuts. None if there are too many to count.
pub fn count_tiles(
    region: &Region,
    finish: &SizedFinish,
    placement: &Placement,
) -> Option<TileCount> {
    const LIMIT: usize = 20_000;
    let scale = placement.scale.abs().max(tolerance::NONE);
    let rotation = DVec2::from_angle(placement.angle.to_radians());
    let to_world = |p: DVec2| placement.origin + rotation.rotate(p * scale);
    let to_tile =
        |w: DVec2| DVec2::new(rotation.x, -rotation.y).rotate(w - placement.origin) / scale;
    let b = region.bounds;
    let mut area = Bounds::EMPTY;
    for corner in [
        b.min,
        DVec2::new(b.max.x, b.min.y),
        b.max,
        DVec2::new(b.min.x, b.max.y),
    ] {
        area.include(to_tile(corner));
    }
    let edges: Vec<&Edge> = std::iter::once(&region.outer)
        .chain(region.holes.iter())
        .flat_map(|l| l.edges.iter())
        .collect();
    let mut count = TileCount {
        whole: 0,
        cut: 0,
        smallest_cut: None,
    };
    let mut cuts = Vec::new();
    let mut inside_length = |a: DVec2, b: DVec2| {
        let mut part = Hatching::default();
        clip_line(&mut part, &edges, a, b, &mut cuts);
        part.segments
            .iter()
            .map(|[a, b]| a.distance(*b))
            .sum::<f64>()
    };
    let face = finish.face() * scale;
    // (A touch is not a cut: less than this of a unit inside is none of it.)
    let trace = 4.0 * tolerance::NEAR * face.min_element();
    // Asked a hair inside each unit, so an edge that lies along the outline is inside it.
    let hair = DVec2::splat(tolerance::NEAR * finish.face().min_element());
    for [low, high] in finish.faces(area, LIMIT)? {
        let (low, high) = (low + hair, high - hair);
        let corners = [
            to_world(low),
            to_world(DVec2::new(high.x, low.y)),
            to_world(high),
            to_world(DVec2::new(low.x, high.y)),
        ];
        // How much of each edge is inside: bottom, right, top, left.
        let along =
            inside_length(corners[0], corners[1]).max(inside_length(corners[3], corners[2]));
        let up = inside_length(corners[1], corners[2]).max(inside_length(corners[0], corners[3]));
        // Through its middle too, for a unit with the outline inside all four edges.
        let middle = (corners[0] + corners[2]) / 2.0;
        let (half_x, half_y) = (
            (corners[1] - corners[0]) / 2.0,
            (corners[3] - corners[0]) / 2.0,
        );
        let along = along.max(inside_length(middle - half_x, middle + half_x));
        let up = up.max(inside_length(middle - half_y, middle + half_y));
        if along >= face.x - trace && up >= face.y - trace {
            // Whole unless the outline dips into it between the lines asked.
            let whole = [(corners[0], corners[1]), (corners[3], corners[2])]
                .into_iter()
                .all(|(a, b)| inside_length(a, b) >= face.x - trace)
                && [(corners[1], corners[2]), (corners[0], corners[3])]
                    .into_iter()
                    .all(|(a, b)| inside_length(a, b) >= face.y - trace);
            if whole {
                count.whole += 1;
                continue;
            }
        }
        if along <= trace || up <= trace {
            continue;
        }
        count.cut += 1;
        let piece = along.min(up);
        if count.smallest_cut.is_none_or(|s| piece < s) {
            count.smallest_cut = Some(piece);
        }
    }
    Some(count)
}

/// Tessellate a region (holes excluded) into world-space triangles. Arcs are flattened to
/// chords within `tolerance` of them.
pub fn tessellate(region: &Region, tolerance: f64) -> Option<(Vec<DVec2>, Vec<u32>)> {
    use lyon_tessellation::math::point;
    use lyon_tessellation::path::Path;
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers,
    };

    // Tessellate relative to the region's centroid: lyon works in f32.
    let origin = region.centroid;
    let mut builder = Path::builder();
    for lp in std::iter::once(&region.outer).chain(&region.holes) {
        let poly = lp.polygon(tolerance);
        let Some(first) = poly.first() else {
            continue;
        };
        let to = |p: DVec2| {
            let d = p - origin;
            point(d.x as f32, d.y as f32)
        };
        builder.begin(to(*first));
        for p in &poly[1..] {
            builder.line_to(to(*p));
        }
        builder.close();
    }
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_tessellation::math::Point, u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path,
            &FillOptions::default()
                .with_fill_rule(FillRule::EvenOdd)
                .with_tolerance(1e-4),
            &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| v.position()),
        )
        .ok()?;
    let vertices = buffers
        .vertices
        .iter()
        .map(|v| origin + DVec2::new(f64::from(v.x), f64::from(v.y)))
        .collect();
    Some((vertices, buffers.indices))
}

#[cfg(test)]
mod tests {
    use drift_core::Shape;
    use drift_geom::regions::regions;

    use super::*;
    use crate::pattern::find;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Shape> {
        let c = [v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)];
        (0..4)
            .map(|i| Shape::Line {
                a: c[i],
                b: c[(i + 1) % 4],
            })
            .collect()
    }

    fn total_length(h: &Hatching) -> f64 {
        h.segments.iter().map(|[a, b]| a.distance(*b)).sum()
    }

    fn arc_length(h: &Hatching) -> f64 {
        h.arcs.iter().map(|a| a.radius * a.sweep).sum()
    }

    fn tile(text: &str) -> Pattern {
        crate::pattern::parse_pat(text).unwrap().remove(0)
    }

    fn region_of(curves: &[Shape]) -> Region {
        regions(curves).into_iter().next().unwrap()
    }

    #[test]
    fn whole_circles_stay_circles_and_cut_ones_are_arcs() {
        // Circles of radius 2 on a 10 grid: one whole in the middle of the square, one cut in
        // half by each side, a quarter in each corner.
        let p = tile("*T\n;%TILE=10,0,0,10\n;%CIRCLE=0,0,2\n");
        let r = region_of(&rect(-10.0, -10.0, 10.0, 10.0));
        let h = hatch(&r, &p, &Placement::default(), None, 10_000);
        assert!(!h.truncated && h.segments.is_empty());
        let whole: Vec<_> = h.arcs.iter().filter(|a| a.is_circle()).collect();
        assert_eq!(whole.len(), 1);
        assert_eq!(whole[0].center, v(0.0, 0.0));
        // 1 whole + 4 halves + 4 quarters = 4 circles in all.
        assert_eq!(h.arcs.len(), 9);
        assert!((arc_length(&h) - 4.0 * TAU * 2.0).abs() < 1e-9);
        // Every kept piece is inside.
        for a in &h.arcs {
            let mid = a.center + DVec2::from_angle(a.start + a.sweep / 2.0) * a.radius;
            assert!(mid.abs().max_element() <= 10.0 + 1e-9, "{a:?}");
        }
    }

    #[test]
    fn tiles_follow_scale_angle_and_origin() {
        let p = tile("*T\n;%TILE=10,0,0,10\n;%ARC=0,0,2,0,90\n;%LINE=0,0,2,0\n");
        let r = region_of(&rect(0.0, 0.0, 100.0, 100.0));
        let placement = Placement {
            scale: 2.0,
            angle: 90.0,
            origin: v(50.0, 50.0),
        };
        let h = hatch(&r, &p, &placement, None, 10_000);
        // The cell at the origin: its arc from 90° to 180°, radius 4; its line up from it.
        let a = h
            .arcs
            .iter()
            .find(|a| a.center.distance(v(50.0, 50.0)) < 1e-9)
            .unwrap();
        assert!((a.radius - 4.0).abs() < 1e-12);
        assert!((a.start - PI / 2.0).abs() < 1e-12 && (a.sweep - PI / 2.0).abs() < 1e-12);
        assert!(
            h.segments
                .iter()
                .any(|[a, b]| a.distance(v(50.0, 50.0)) < 1e-9 && b.distance(v(50.0, 54.0)) < 1e-9)
        );
    }

    #[test]
    fn tile_arcs_stop_at_holes_and_round_outlines() {
        // A ring: tiles between the circles only.
        let ring = [
            Shape::Circle {
                center: v(0.0, 0.0),
                radius: 30.0,
            },
            Shape::Circle {
                center: v(0.0, 0.0),
                radius: 12.0,
            },
        ];
        let r = regions(&ring)
            .into_iter()
            .find(|r| !r.holes.is_empty())
            .unwrap();
        let p = tile("*T\n;%TILE=7,0,3.5,6\n;%CIRCLE=0,0,3\n;%LINE=-3,0,3,0\n");
        let h = hatch(&r, &p, &Placement::default(), None, 10_000);
        assert!(!h.arcs.is_empty() && !h.segments.is_empty());
        let in_ring = |q: DVec2| q.length() <= 30.0 + 1e-6 && q.length() >= 12.0 - 1e-6;
        for a in &h.arcs {
            for t in [0.0, 0.5, 1.0] {
                let q = a.center + DVec2::from_angle(a.start + a.sweep * t) * a.radius;
                assert!(in_ring(q), "{a:?} at {t}");
            }
        }
        for [a, b] in &h.segments {
            assert!(in_ring(*a) && in_ring(*b) && in_ring((*a + *b) / 2.0));
        }
        // Some circles are cut by the outline or the hole, some are whole.
        assert!(h.arcs.iter().any(HatchArc::is_circle));
        assert!(h.arcs.iter().any(|a| !a.is_circle()));
    }

    #[test]
    fn tiles_respect_the_window_and_the_limit() {
        let p = find("PENNY").unwrap();
        let r = region_of(&rect(0.0, 0.0, 3000.0, 3000.0));
        // A floor of pennies is too much...
        assert!(hatch(&r, p, &Placement::default(), None, 5_000).truncated);
        // ...but the part in view isn't, and only that is made.
        let view = Bounds {
            min: v(1000.0, 1000.0),
            max: v(1200.0, 1200.0),
        };
        let h = hatch(&r, p, &Placement::default(), Some(view), 5_000);
        assert!(!h.truncated && !h.arcs.is_empty());
        for a in &h.arcs {
            assert!(a.center.x > 980.0 && a.center.x < 1220.0, "{a:?}");
        }
    }

    #[test]
    fn an_arc_that_only_touches_the_outline_from_outside_is_left_out() {
        // The row of scallops below the area has its tops on the bottom edge.
        let p = find("FISHSCALE").unwrap();
        for x in [0.0, 700.0, 1234.5] {
            let r = region_of(&rect(x, 0.0, x + 600.0, 600.0));
            let h = hatch(&r, p, &Placement::default(), None, 10_000);
            assert!(!h.arcs.is_empty());
            for a in &h.arcs {
                for t in [0.25, 0.75] {
                    let q = a.center + DVec2::from_angle(a.start + a.sweep * t) * a.radius;
                    assert!(q.y > -1e-6 && q.y < 600.0 + 1e-6, "{a:?} from {x}");
                    assert!(q.x > x - 1e-6 && q.x < x + 600.0 + 1e-6, "{a:?} from {x}");
                }
            }
        }
    }

    #[test]
    fn tiles_are_counted_whole_and_cut() {
        // 100 mm tile, stacked, on a 350 × 250 floor from a tile's corner: 3 × 2 whole, and
        // a half tile along the right and the top (4 + 3 cut, the corner one among them).
        let tile = SizedFinish::parse("TILE:100x100:0:0").unwrap();
        let r = region_of(&rect(0.0, 0.0, 350.0, 250.0));
        let c = count_tiles(&r, &tile, &Placement::default()).unwrap();
        assert_eq!((c.whole, c.cut), (6, 6));
        assert!((c.smallest_cut.unwrap() - 50.0).abs() < 1e-3);
        // Moved 25 along: a 25 sliver at the left, 25 less at the right.
        let moved = Placement {
            origin: v(25.0, 0.0),
            ..Placement::default()
        };
        let c = count_tiles(&r, &tile, &moved).unwrap();
        assert_eq!((c.whole, c.cut), (6, 9));
        assert!((c.smallest_cut.unwrap() - 25.0).abs() < 1e-3);
        // A floor of whole tiles has no cuts; turned with the floor's tile it still has none.
        let r = region_of(&rect(0.0, 0.0, 300.0, 200.0));
        let c = count_tiles(&r, &tile, &Placement::default()).unwrap();
        assert_eq!((c.whole, c.cut, c.smallest_cut), (6, 0, None));
        // With 10 mm joints a unit is 90 across: three and a bit fit in 350.
        let jointed = SizedFinish::parse("TILE:100x100:0:10").unwrap();
        let r = region_of(&rect(0.0, 0.0, 350.0, 90.0));
        let c = count_tiles(&r, &jointed, &Placement::default()).unwrap();
        assert_eq!((c.whole, c.cut), (3, 1));
        assert!((c.smallest_cut.unwrap() - 50.0).abs() < 1e-3);
        // Too many to count is said, not waited for.
        let r = region_of(&rect(0.0, 0.0, 100_000.0, 100_000.0));
        assert!(count_tiles(&r, &tile, &Placement::default()).is_none());
    }

    #[test]
    fn fish_scales_meet_the_row_below() {
        let p = find("FISHSCALE").unwrap();
        let r = region_of(&rect(0.0, 0.0, 762.0, 381.0));
        let h = hatch(&r, p, &Placement::default(), None, 10_000);
        // Each scallop ends on the tops of the two below it.
        let tops: Vec<DVec2> = h
            .arcs
            .iter()
            .filter(|a| (a.sweep - PI).abs() < 1e-9)
            .map(|a| a.center + DVec2::Y * a.radius)
            .collect();
        let a = h
            .arcs
            .iter()
            .find(|a| (a.center - v(190.5, 114.3)).length() < 1e-6)
            .unwrap();
        let end = a.center + DVec2::from_angle(a.start) * a.radius;
        assert!(tops.iter().any(|t| t.distance(end) < 1e-6));
    }

    #[test]
    fn ansi31_fills_a_square_exactly() {
        let r = &regions(&rect(0.0, 0.0, 10.0, 10.0))[0];
        let h = hatch(
            r,
            find("ANSI31").unwrap(),
            &Placement::default(),
            None,
            10_000,
        );
        assert!(!h.truncated);
        // Parallel lines cover area / spacing in length.
        let expected = 100.0 / 3.175;
        assert!(
            (total_length(&h) - expected).abs() < 3.175 * 1.5,
            "{}",
            total_length(&h)
        );
        for [a, b] in &h.segments {
            for p in [a, b] {
                let on_edge = p.x.abs() < 1e-9
                    || (p.x - 10.0).abs() < 1e-9
                    || p.y.abs() < 1e-9
                    || (p.y - 10.0).abs() < 1e-9;
                assert!(on_edge, "{p:?} should be on the boundary");
            }
            assert!(r.contains((*a + *b) * 0.5));
        }
    }

    #[test]
    fn holes_and_arcs_are_respected() {
        let mut curves = rect(0.0, 0.0, 20.0, 20.0);
        curves.push(Shape::Circle {
            center: v(10.0, 10.0),
            radius: 5.0,
        });
        let all = regions(&curves);
        let plate = all.iter().find(|r| !r.holes.is_empty()).unwrap();
        let h = hatch(
            plate,
            find("ANSI37").unwrap(),
            &Placement::default(),
            None,
            100_000,
        );
        assert!(!h.segments.is_empty());
        for [a, b] in &h.segments {
            let mid = (*a + *b) * 0.5;
            assert!(mid.distance(v(10.0, 10.0)) >= 5.0 - 1e-9, "inside the hole");
            for p in [a, b] {
                let r = p.distance(v(10.0, 10.0));
                let on_circle = (r - 5.0).abs() < 1e-9;
                let on_square = p.x.abs() < 1e-9
                    || (p.x - 20.0).abs() < 1e-9
                    || p.y.abs() < 1e-9
                    || (p.y - 20.0).abs() < 1e-9;
                assert!(on_circle || on_square, "{p:?} r={r}");
            }
        }
        // The disc itself hatches inside the circle only.
        let disc = all.iter().find(|r| r.holes.is_empty()).unwrap();
        let h = hatch(
            disc,
            find("ANSI31").unwrap(),
            &Placement::default(),
            None,
            10_000,
        );
        let expected = std::f64::consts::PI * 25.0 / 3.175;
        assert!((total_length(&h) - expected).abs() < 3.175 * 2.0);
    }

    #[test]
    fn dashes_scale_and_window() {
        let r = &regions(&rect(0.0, 0.0, 50.0, 50.0))[0];
        let solid = hatch(
            r,
            find("ANSI31").unwrap(),
            &Placement::default(),
            None,
            100_000,
        );
        let dashed = hatch(
            r,
            find("ANSI36").unwrap(),
            &Placement::default(),
            None,
            100_000,
        );
        // ANSI36: dash 7.9375 of a 11.1125 period (plus dots).
        let ratio = total_length(&dashed) / total_length(&solid);
        assert!((ratio - 7.9375 / 11.1125).abs() < 0.05, "{ratio}");
        let coarse = hatch(
            r,
            find("ANSI31").unwrap(),
            &Placement {
                scale: 2.0,
                ..Placement::default()
            },
            None,
            100_000,
        );
        assert!((total_length(&coarse) * 2.0 - total_length(&solid)).abs() < 10.0);
        let window = Bounds {
            min: v(0.0, 0.0),
            max: v(10.0, 10.0),
        };
        let part = hatch(
            r,
            find("ANSI31").unwrap(),
            &Placement::default(),
            Some(window),
            100_000,
        );
        assert!(total_length(&part) < total_length(&solid) / 10.0);
        assert!(
            part.segments
                .iter()
                .flatten()
                .all(|p| p.x <= 10.0 + 1e-9 && p.y <= 10.0 + 1e-9)
        );
        let capped = hatch(r, find("ANSI31").unwrap(), &Placement::default(), None, 5);
        assert!(capped.truncated);
    }

    #[test]
    fn rotation_and_origin_move_the_lines() {
        let r = &regions(&rect(0.0, 0.0, 10.0, 10.0))[0];
        let p = crate::pattern::parse_pat("*H\n0, 0,0, 0,2\n").unwrap();
        let flat = hatch(r, &p[0], &Placement::default(), None, 1000);
        assert!(flat.segments.iter().all(|[a, b]| (a.y - b.y).abs() < 1e-12));
        assert!(flat.segments.iter().any(|[a, _]| (a.y - 2.0).abs() < 1e-12));
        let shifted = hatch(
            r,
            &p[0],
            &Placement {
                origin: v(0.0, 0.5),
                ..Placement::default()
            },
            None,
            1000,
        );
        assert!(
            shifted
                .segments
                .iter()
                .any(|[a, _]| (a.y - 2.5).abs() < 1e-12)
        );
        let turned = hatch(
            r,
            &p[0],
            &Placement {
                angle: 90.0,
                ..Placement::default()
            },
            None,
            1000,
        );
        assert!(
            turned
                .segments
                .iter()
                .all(|[a, b]| (a.x - b.x).abs() < 1e-9)
        );
    }

    #[test]
    fn lines_too_many_to_count_are_cut_short_not_a_crash() {
        // #708. An area reaching 1e300 either side of the family's origin: the line numbers either
        // side run past what i64 holds, and counting them overflowed.
        let p = tile("*LINES\n0, 0,0, 0,1\n");
        let r = Region::rectangle(v(-1e300, -1e300), v(1e300, 1e300));
        let h = hatch(&r, &p, &Placement::default(), None, 1000);
        assert!(h.truncated && h.segments.is_empty());
    }
}
