//! Where a room's label goes: as near the middle as it can without covering anything drawn.

use std::collections::HashSet;

use drift_core::{Bounds, DVec2, Document, EntityId, LayerId, LineKind, Shape};
use drift_edit::editor::Editor;

use super::args;
use super::layout::{With, floor, footprint};

/// The least air wanted round a label, and what is enough, in heights of its capitals.
const LEAST: f64 = 0.35;
const ENOUGH: f64 = 1.0;
/// How much further from the middle a label goes for each part of the air it lacks.
const AIR: f64 = 3.0;
/// The places tried from the middle to each side, at first and when none of those will do,
/// and the cells a room is split into to tell its parts.
const TRIES: f64 = 40.0;
const MORE_TRIES: f64 = 150.0;
const CELLS: usize = 32;
/// A shape round more of a room than this isn't something in it.
const MOST: f64 = 0.98;

/// A room, for its label: its outline inside, and what trims took off it or left of it (what
/// lies inside an outline goes, or what lies outside it).
#[derive(Clone, Debug, Default)]
pub(super) struct Room {
    pub outline: Vec<DVec2>,
    pub trims: Vec<(bool, Vec<DVec2>)>,
}

impl Room {
    fn holds(&self, p: DVec2) -> bool {
        inside(&self.outline, p) && (self.trims.iter()).all(|(gone, by)| inside(by, p) != *gone)
    }

    fn bounds(&self) -> Bounds {
        bounds(&self.outline)
    }
}

/// Where a label goes.
pub(super) struct Spot {
    /// The middle of its box.
    pub at: DVec2,
    /// How much it covers there (0: nothing).
    pub covers: f64,
}

/// Something a label shouldn't cover: an area, or a line (two points).
struct Thing {
    points: Vec<DVec2>,
    bounds: Bounds,
    /// How bad covering it is, where something must be.
    weight: f64,
}

impl Thing {
    fn new(points: Vec<DVec2>, weight: f64) -> Self {
        Self {
            bounds: bounds(&points),
            points,
            weight,
        }
    }

    fn edges(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        let n = self.points.len();
        let sides = if n == 2 { 1 } else { n };
        (0..sides).map(move |i| (self.points[i], self.points[(i + 1) % n]))
    }

    /// How far the box `b` is from its own box, at least: under 0 where they overlap.
    fn off(&self, b: &Bounds) -> f64 {
        let apart = (self.bounds.min - b.max).max(b.min - self.bounds.max);
        apart.max_element()
    }

    /// How far the box `b` is from it: 0 where they meet.
    fn gap(&self, b: &Bounds) -> f64 {
        if self.holds(b.center()) || self.edges().any(|(p, q)| meets(b, p, q)) {
            return 0.0;
        }
        // (Apart, so nearest at a corner of one or the other.)
        let corners = corners(b);
        let mine = self
            .points
            .iter()
            .map(|p| p.distance(p.clamp(b.min, b.max)));
        let its = self
            .edges()
            .flat_map(|(p, q)| corners.map(|c| to_segment(c, p, q)));
        mine.chain(its).fold(f64::MAX, f64::min)
    }

    fn holds(&self, p: DVec2) -> bool {
        self.points.len() > 2 && inside(&self.points, p)
    }
}

fn bounds(points: &[DVec2]) -> Bounds {
    let mut b = Bounds::EMPTY;
    points.iter().for_each(|p| b.include(*p));
    b
}

fn corners(b: &Bounds) -> [DVec2; 4] {
    [
        b.min,
        DVec2::new(b.max.x, b.min.y),
        b.max,
        DVec2::new(b.min.x, b.max.y),
    ]
}

/// Whether a segment goes through a box.
fn meets(b: &Bounds, p: DVec2, q: DVec2) -> bool {
    let d = q - p;
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (from, by, lo, hi) in [(p.x, d.x, b.min.x, b.max.x), (p.y, d.y, b.min.y, b.max.y)] {
        if by == 0.0 {
            if from < lo || from > hi {
                return false;
            }
        } else {
            let (a, z) = ((lo - from) / by, (hi - from) / by);
            t0 = t0.max(a.min(z));
            t1 = t1.min(a.max(z));
        }
    }
    t0 <= t1
}

pub(super) fn to_segment(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 {
        ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + d * t)
}

/// Whether `p` is inside a closed outline (even-odd).
pub(super) fn inside(outline: &[DVec2], p: DVec2) -> bool {
    let n = outline.len();
    (0..n).fold(false, |odd, i| {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        let crosses =
            (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
        odd != crosses
    })
}

/// The area a closed outline takes.
pub(super) fn area(outline: &[DVec2]) -> f64 {
    let n = outline.len();
    let twice: f64 = (0..n)
        .map(|i| outline[i].perp_dot(outline[(i + 1) % n]))
        .sum();
    twice.abs() / 2.0
}

/// Whether two segments cross. (A point on the other's line is to one side of it, so a wall
/// on a line of cells still parts them.)
fn cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let left = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p) > 0.0;
    left(a, b, c) != left(a, b, d) && left(c, d, a) != left(c, d, b)
}

/// A text's box: its widest line across, from its first line's capitals to its last line's
/// tails.
#[derive(Clone, Copy, Debug)]
pub(super) struct TextBox {
    pub size: DVec2,
    /// From its bottom up to its first line's baseline.
    pub base: f64,
}

/// The box of `text`, its capitals `height` tall.
pub(super) fn text_box(t: &drift_core::SketchText) -> TextBox {
    let lines =
        drift_draft::outline::styled_paragraph_lines(&t.text, &t.font, t.bold, t.height, t.wrap);
    let across = |l: &String| {
        let l = l.trim_end();
        // (Letters the font may not have, as Chinese and Japanese ones, are about square.)
        let wide = l.chars().filter(|c| *c >= '\u{1100}').count() as f64;
        drift_draft::outline::styled_line_width(l, &t.font, t.bold, t.height)
            .max(wide * 1.4 * t.height)
    };
    let width = lines.iter().map(across).fold(0.0, f64::max);
    let tails = lines
        .last()
        .is_some_and(|l| l.contains(['g', 'j', 'p', 'q', 'y', ',', ';', '(', ')']));
    let below = if tails { 0.3 * t.height } else { 0.0 };
    let base = below + lines.len().saturating_sub(1) as f64 * t.spacing * t.height;
    TextBox {
        size: DVec2::new(width, base + t.height),
        base,
    }
}

/// The corners of a text as it is drawn.
fn text_corners(t: &drift_core::SketchText) -> Vec<DVec2> {
    let b = text_box(t);
    let x = -t.align.factor() * b.size.x;
    let turn = DVec2::from_angle(t.angle.to_radians());
    let box_ = Bounds {
        min: DVec2::new(x, -b.base),
        max: DVec2::new(x + b.size.x, b.size.y - b.base),
    };
    corners(&box_).map(|c| t.at + turn.rotate(c)).to_vec()
}

/// The closed shapes drawn by hand, each as its outline.
fn closed_shapes(doc: &Document, drawn: &[EntityId]) -> Vec<Vec<DVec2>> {
    let mut seen: HashSet<EntityId> = HashSet::new();
    let mut out = Vec::new();
    for &id in drawn {
        if seen.contains(&id) {
            continue;
        }
        let (chain, closed) = drift_geom::offsets::chain_through(doc, id);
        seen.extend(chain.iter().map(|(c, _)| *c));
        if !closed {
            continue;
        }
        let mut outline = Vec::new();
        for (c, forward) in chain {
            let mut line = doc.shape(c).map(|s| args::polyline(&s)).unwrap_or_default();
            if !forward {
                line.reverse();
            }
            outline.extend(line);
        }
        if outline.len() > 2 {
            out.push(outline);
        }
    }
    out
}

/// What is drawn in and round a room, and the part of it a label goes in.
fn things(ed: &Editor, room: &Room) -> (Vec<Thing>, Part) {
    let doc = &ed.doc;
    let near = room.bounds();
    let seen = |l: LayerId| doc.layer(l).is_none_or(|l| l.visible);
    let mut out: Vec<Thing> = Vec::new();
    // Its own sides, also where an opening leaves nothing drawn.
    let n = room.outline.len();
    let side = |i: usize| vec![room.outline[i], room.outline[(i + 1) % n]];
    out.extend((0..n).map(|i| Thing::new(side(i), 1.0)));
    let floor = floor(ed);
    let mut axes = Vec::new();
    for w in &floor.walls {
        if doc.wall(w.wall).is_some_and(|w| seen(w.layer)) {
            axes.push(w.axis);
            out.push(Thing::new(w.body.to_vec(), 4.0));
        }
    }
    let part = Part::largest(room, &axes);
    // (A shape round most of it, as a plan made a block is, or what a trim left it inside, is
    // not in the way: its lines are.)
    let round_it = |shape: &[DVec2]| part.share_in(shape) > MOST;
    for (with, at) in floor.doors {
        if let With::Swing(o) = with
            && let Some(o) = doc.opening(o)
            && (o.layer.or_else(|| Some(doc.wall(o.wall)?.layer))).is_none_or(seen)
        {
            out.push(Thing::new(at, 3.0));
        }
    }
    let line = |out: &mut Vec<Thing>, shape: &Shape| {
        let line = args::polyline(shape);
        out.extend(line.windows(2).map(|w| Thing::new(w.to_vec(), 0.5)));
    };
    for (id, i) in doc.instances().filter(|(_, i)| seen(i.layer)) {
        let Some(at) = footprint(doc, id) else {
            continue;
        };
        if round_it(&at) {
            if let Some(b) = doc.block(i.block) {
                for item in b.drawn(i.set).0 {
                    line(&mut out, &i.apply_shape(&item.shape));
                }
            }
        } else {
            out.push(Thing::new(at.to_vec(), 1.0));
        }
    }
    for (_, t) in doc.texts().filter(|(_, t)| seen(t.layer)) {
        out.push(Thing::new(text_corners(t), 3.0));
    }
    let made = doc.generated_entities();
    let mut by_hand = Vec::new();
    for (id, e) in doc.iter() {
        if e.kind.is_point() || e.style != LineKind::Solid || !doc.is_visible(id) {
            continue;
        }
        let Some(shape) = doc.shape(id) else { continue };
        line(&mut out, &shape);
        if !made.contains(&id) {
            by_hand.push(id);
        }
    }
    // What is drawn closed is as solid as furniture.
    out.extend(
        closed_shapes(doc, &by_hand)
            .into_iter()
            .filter(|shape| !round_it(shape))
            .map(|shape| Thing::new(shape, 1.0)),
    );
    out.retain(|t| t.off(&near) <= 0.0);
    (out, part)
}

/// The largest part of a room that walls inside it leave, by cells.
struct Part {
    from: DVec2,
    cell: DVec2,
    is_in: Vec<bool>,
    middle: DVec2,
}

impl Part {
    fn largest(room: &Room, axes: &[[DVec2; 2]]) -> Self {
        let b = room.bounds();
        let cell = b.size() / CELLS as f64;
        let at = |k: usize| {
            b.min + cell * DVec2::new((k % CELLS) as f64 + 0.5, (k / CELLS) as f64 + 0.5)
        };
        let open: Vec<bool> = (0..CELLS * CELLS).map(|k| room.holds(at(k))).collect();
        let cuts: Vec<_> = axes
            .iter()
            .filter(|[p, q]| p.min(*q).cmple(b.max).all() && p.max(*q).cmpge(b.min).all())
            .collect();
        let walled = |i: usize, j: usize| cuts.iter().any(|[p, q]| cross(at(i), at(j), *p, *q));
        let mut seen = vec![false; open.len()];
        let mut best: Vec<usize> = Vec::new();
        for k in 0..open.len() {
            if !open[k] || seen[k] {
                continue;
            }
            seen[k] = true;
            let mut part = vec![k];
            let mut next = 0;
            while let Some(&i) = part.get(next) {
                next += 1;
                let (x, y) = (i % CELLS, i / CELLS);
                let sides = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < CELLS).then_some(i + 1),
                    (y > 0).then(|| i - CELLS),
                    (y + 1 < CELLS).then_some(i + CELLS),
                ];
                for j in sides.into_iter().flatten() {
                    if open[j] && !seen[j] && !walled(i, j) {
                        seen[j] = true;
                        part.push(j);
                    }
                }
            }
            if part.len() > best.len() {
                best = part;
            }
        }
        // (A room in one part has its own middle, not that of its cells.)
        let whole = room.trims.is_empty() && best.len() == open.iter().filter(|o| **o).count();
        let mean = |sum: DVec2, n: usize| sum / n.max(1) as f64;
        let middle = if whole {
            mean(room.outline.iter().copied().sum(), room.outline.len())
        } else {
            mean(best.iter().map(|k| at(*k)).sum(), best.len())
        };
        let mut is_in = vec![false; open.len()];
        best.iter().for_each(|k| is_in[*k] = true);
        Self {
            from: b.min,
            cell,
            is_in,
            middle,
        }
    }

    fn holds(&self, p: DVec2) -> bool {
        let c = ((p - self.from) / self.cell).floor();
        let n = CELLS as f64;
        (0.0..n).contains(&c.x)
            && (0.0..n).contains(&c.y)
            && self.is_in[c.y as usize * CELLS + c.x as usize]
    }

    /// How much of it lies inside an outline, of 1.
    fn share_in(&self, outline: &[DVec2]) -> f64 {
        let cells = (0..self.is_in.len()).filter(|k| self.is_in[*k]);
        let (mut all, mut within) = (0.0, 0.0);
        for k in cells {
            let c = DVec2::new((k % CELLS) as f64 + 0.5, (k / CELLS) as f64 + 0.5);
            all += 1.0;
            within += f64::from(u8::from(inside(outline, self.from + self.cell * c)));
        }
        within / f64::max(all, 1.0)
    }

    /// Places all over it, `step` apart, out from its middle.
    fn places(&self, step: DVec2) -> Vec<DVec2> {
        let size = self.cell * CELLS as f64;
        let n = (size / step).ceil().min(DVec2::splat(MORE_TRIES * 2.0));
        let (nx, ny) = (n.x as i32, n.y as i32);
        (-ny..=ny)
            .flat_map(|j| (-nx..=nx).map(move |i| DVec2::new(f64::from(i), f64::from(j))))
            .map(|k| self.middle + k * step)
            .filter(|c| self.holds(*c))
            .collect()
    }
}

/// Where a dimension across a room goes.
pub(super) struct Band {
    /// Its line, across the way it measures.
    pub at: f64,
    /// What it takes of the room, with its number.
    pub outline: Vec<DVec2>,
    line: Bounds,
    number: Bounds,
}

/// A dimension line at `at` across `room`, with its number (over a level line, to the left of
/// an upright one).
fn band(room: &Bounds, at: f64, level: bool, height: f64) -> Bounds {
    let (min, max) = (room.min, room.max);
    let (near, far) = (0.4 * height, 1.5 * height);
    if level {
        Bounds {
            min: DVec2::new(min.x, at - near),
            max: DVec2::new(max.x, at + far),
        }
    } else {
        Bounds {
            min: DVec2::new(at - far, min.y),
            max: DVec2::new(at + near, max.y),
        }
    }
}

/// The place for a dimension of a room's width (`level`) or depth: across as little as can be,
/// its number (`wide`) first of all, and near a wall. None where the room is too small for the
/// number, or for it and one of `others`.
pub(super) fn clear_band(
    ed: &Editor,
    room: &Room,
    others: &[Band],
    level: bool,
    height: f64,
    wide: f64,
) -> Option<Band> {
    const PARTS: usize = 40;
    let (mut things, _) = things(ed, room);
    // (Its own ends are on the walls.)
    let b = room.bounds();
    let inset = Bounds {
        min: b.min + DVec2::splat(1.0),
        max: b.max - DVec2::splat(1.0),
    };
    things.retain(|t| t.off(&inset) <= 0.0);
    let ([lo, hi], length) = if level {
        ([b.min.y, b.max.y], b.size().x)
    } else {
        ([b.min.x, b.max.x], b.size().y)
    };
    let across = band(&b, 0.0, level, height).size();
    if wide > length || if level { across.y } else { across.x } > hi - lo {
        return None;
    }
    // (More on the side its number is: over a level line, to the left of an upright one.)
    let (near, far) = (1.5 * height, 3.0 * height);
    let (from, to) = if level {
        (lo + near, hi - far)
    } else {
        (lo + far, hi - near)
    };
    let tries = ((to - from) / (0.5 * height)).clamp(0.0, 200.0) as usize;
    let place = |k: usize| {
        if tries == 0 {
            (lo + hi) / 2.0 + if level { -0.5 } else { 0.5 } * height
        } else {
            from + (to - from) * k as f64 / tries as f64
        }
    };
    // Its line, and its number in the middle of it.
    let parts = |at: f64| -> [Bounds; 2] {
        let whole = band(&b, at, level, height);
        let c = whole.center();
        let (mut line, mut number) = (whole, whole);
        if level {
            (line.min.y, line.max.y) = (at - 0.1 * height, at + 0.1 * height);
            (number.min.x, number.max.x) = (c.x - wide / 2.0, c.x + wide / 2.0);
        } else {
            (line.min.x, line.max.x) = (at - 0.1 * height, at + 0.1 * height);
            (number.min.y, number.max.y) = (c.y - wide / 2.0, c.y + wide / 2.0);
        }
        [line, number]
    };
    let meet = |a: &Bounds, b: &Bounds| {
        a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
    };
    let covers = |at: f64| -> f64 {
        let whole = band(&inset, at, level, height);
        let near: Vec<&Thing> = things.iter().filter(|t| t.off(&whole) < 0.0).collect();
        let (size, share) = (whole.size(), wide / length / 2.0);
        (0..PARTS)
            .map(|k| {
                let (t0, t1) = (k as f64 / PARTS as f64, (k + 1) as f64 / PARTS as f64);
                let mut part = whole;
                if level {
                    part.min.x = whole.min.x + size.x * t0;
                    part.max.x = whole.min.x + size.x * t1;
                } else {
                    part.min.y = whole.min.y + size.y * t0;
                    part.max.y = whole.min.y + size.y * t1;
                }
                let number = t1 > 0.5 - share && t0 < 0.5 + share;
                let hit = near
                    .iter()
                    .any(|t| t.off(&part) < 0.0 && t.gap(&part) <= 0.0);
                match (hit, number) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) => 4.0,
                }
            })
            .sum()
    };
    let at = (0..=tries)
        .map(place)
        .filter(|at| {
            let [line, number] = parts(*at);
            // (Two lines may cross, but neither the other's number.)
            others.iter().all(|o| {
                !(meet(&number, &o.number) || meet(&number, &o.line) || meet(&line, &o.number))
            })
        })
        .map(|at| (covers(at), (at - lo).min(hi - at), at))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(.., at)| at)?;
    let [line, number] = parts(at);
    Some(Band {
        at,
        outline: corners(&band(&b, at, level, height)).to_vec(),
        line,
        number,
    })
}

/// Where a label `size` big, its capitals `height` tall, goes in a room, clear of `bands` too.
pub(super) fn clear_spot(
    ed: &Editor,
    room: &Room,
    bands: &[Vec<DVec2>],
    size: DVec2,
    height: f64,
) -> Spot {
    let (mut things, part) = things(ed, room);
    things.extend(bands.iter().map(|b| Thing::new(b.clone(), 1.0)));
    let whole = room.bounds().size();
    let boxed = |c: DVec2| Bounds {
        min: c - size / 2.0,
        max: c + size / 2.0,
    };
    let step = |tries: f64| (whole / tries).max(DVec2::splat(0.5 * height));
    let coarse = part.places(step(TRIES));
    let clear = |places: &[DVec2]| -> Option<DVec2> {
        // The nearest to the middle, or further for more air round it.
        let enough = ENOUGH * height;
        let mut best: Option<(f64, DVec2)> = None;
        for &c in places {
            let off = c.distance(part.middle);
            if best.is_some_and(|(s, _)| off >= s) {
                continue;
            }
            let at = boxed(c);
            let mut air = enough;
            for t in &things {
                if t.off(&at) < air {
                    air = air.min(t.gap(&at));
                }
                if air < LEAST * height {
                    break;
                }
            }
            let score = off + AIR * (enough - air);
            if air >= LEAST * height && best.is_none_or(|(s, _)| score < s) {
                best = Some((score, c));
            }
        }
        best.map(|(_, c)| c)
    };
    if let Some(at) = clear(&coarse).or_else(|| clear(&part.places(step(2.0 * MORE_TRIES)))) {
        return Spot { at, covers: 0.0 };
    }
    // Nowhere is: where it covers least. One too long for the room stays in its middle that
    // way, over as much of the wall on each side.
    let covers = |c: DVec2| -> f64 {
        let at = boxed(c);
        let points = (0..55).map(|k| DVec2::new(f64::from(k % 11) + 0.5, f64::from(k / 11) + 0.5));
        let points: Vec<DVec2> = points
            .map(|p| at.min + size * p / DVec2::new(11.0, 5.0))
            .collect();
        things
            .iter()
            .filter(|t| t.off(&at) < 0.0 && t.gap(&at) <= 0.0)
            .map(|t| {
                let under = points.iter().filter(|p| t.holds(**p)).count() as f64;
                t.weight * (0.05 + under / points.len() as f64)
            })
            .sum()
    };
    let mut least: Option<(f64, f64, DVec2)> = None;
    for mut c in coarse.into_iter().chain([part.middle]) {
        if size.x > whole.x {
            c.x = part.middle.x;
        }
        if size.y > whole.y {
            c.y = part.middle.y;
        }
        let (over, off) = (covers(c), c.distance(part.middle));
        if least.is_none_or(|(o, d, _)| (over, off) < (o, d)) {
            least = Some((over, off, c));
        }
    }
    least.map_or(
        Spot {
            at: part.middle,
            covers: 0.0,
        },
        |(covers, _, at)| Spot { at, covers },
    )
}

/// The extent of a text as it is drawn.
#[cfg(test)]
pub(super) fn text_bounds(ed: &Editor, id: drift_core::TextId) -> Option<Bounds> {
    let mut b = Bounds::EMPTY;
    text_corners(ed.doc.text(id)?)
        .into_iter()
        .for_each(|p| b.include(p));
    Some(b)
}
