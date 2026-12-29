//! The rows of dimensions round a floor plan: where a building's outline turns, its openings'
//! jambs and the walls inside that meet its outside walls, on each side.
//!
//! The outline is made from the walls as if nothing were cut in them, so a front door doesn't
//! open it, and as if they were all of one material, so a wall on a layer of its own doesn't
//! part it. What is measured is the walls' own points, so the dimensions follow them.

use std::collections::BTreeSet;

use drift_core::{
    ArrowStyle, Bounds, Constraint, ConstraintId, CornerKey, DVec2, DimTextAt, Document, EntityId,
    EntityKind, Station, WallId,
};
use drift_edit::editor::Editor;
use drift_geom::regions::{Edge, Loop, Region};
use drift_geom::walls::regen;

/// How near (mm) two places are to be one.
const SAME: f64 = 0.5;
/// How far a wall may be from level or plumb and still be measured along (as a sine).
const SQUARE: f64 = 1e-5;
/// The first row's distance from the building, from row to row, and round text (paper mm).
const FIRST: f64 = 12.0;
const STEP: f64 = 9.0;
const AIR: f64 = 1.75;
/// Between numbers one over the other (a fraction stands taller than its line).
const BETWEEN: f64 = 2.5;

/// A side of a plan, north up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Compass {
    South,
    East,
    North,
    West,
}

impl Compass {
    pub const ALL: [Compass; 4] = [Compass::South, Compass::East, Compass::North, Compass::West];

    pub fn name(self) -> &'static str {
        match self {
            Compass::South => "south",
            Compass::East => "east",
            Compass::North => "north",
            Compass::West => "west",
        }
    }

    fn out(self) -> DVec2 {
        match self {
            Compass::South => -DVec2::Y,
            Compass::East => DVec2::X,
            Compass::North => DVec2::Y,
            Compass::West => -DVec2::X,
        }
    }

    /// The way its rows run: rightward or upward.
    fn along(self) -> DVec2 {
        self.out().perp().abs()
    }

    /// Whether its rows measure across (rather than up).
    pub fn level(self) -> bool {
        matches!(self, Compass::South | Compass::North)
    }
}

/// What is measured to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    /// A corner of the building.
    Corner,
    /// A face of a wall inside that meets the outside wall.
    Inside,
    /// An opening's jamb.
    Jamb,
}

/// A place along a side.
#[derive(Clone, Copy, Debug)]
struct Stop {
    u: f64,
    what: What,
    point: EntityId,
    /// How far out the point is, and the building's face there.
    v: f64,
    face: f64,
}

/// One dimension of a row.
#[derive(Clone, Debug)]
pub(super) struct RowDim {
    pub a: EntityId,
    pub b: EntityId,
    /// Its label's offset from the middle of what it measures (model mm).
    pub offset: DVec2,
    /// Where its extension lines start, for a point inside the outside wall (model mm).
    pub starts: [Option<f64>; 2],
    /// Where its number goes off its line, where it is too wide for it (paper mm).
    pub spot: Option<DVec2>,
    /// The places along the side it measures between.
    pub span: [f64; 2],
    /// Whether it is said only where there is room.
    pub slight: bool,
}

/// The rows of one side of one building.
#[derive(Clone, Debug)]
pub(super) struct SideRows {
    pub side: Compass,
    pub dims: Vec<RowDim>,
    /// What it could measure too and doesn't, for want of room at this scale.
    pub left_out: Vec<[f64; 2]>,
    /// The dimensions of such rows the building has there already, and what each measures
    /// between.
    pub there: Vec<(ConstraintId, [f64; 2])>,
    /// Whether the whole couldn't be measured: an end of it is no corner to measure to.
    pub open: bool,
}

#[derive(Default)]
pub(super) struct PlanRows {
    pub sides: Vec<SideRows>,
    /// Buildings with a wall on the outside that is curved or neither level nor plumb.
    pub askew: bool,
    /// The driving sizes of the buildings' walls that show.
    pub sizes: Vec<ConstraintId>,
}

/// A stretch of a side: from and to along it, and how far out its face is.
#[derive(Clone, Copy, Debug)]
struct Run {
    lo: f64,
    hi: f64,
    /// At its start and its end.
    v: [f64; 2],
    /// Whether it is square to the side, so can be measured along.
    square: bool,
}

fn line(e: &Edge) -> Option<(DVec2, DVec2)> {
    match *e {
        Edge::Line { a, b } => Some((a, b)),
        Edge::Arc { .. } => None,
    }
}

/// The stretches of outlines (counter-clockwise) seen from a side: at each place along it,
/// the face furthest out.
fn seen_from(outlines: &[&Loop], side: Compass) -> Vec<Run> {
    let (out, along) = (side.out(), side.along());
    let mut facing: Vec<(Run, f64)> = Vec::new();
    let edges = outlines.iter().flat_map(|o| o.edges.iter());
    for (a, b) in edges.filter_map(line) {
        let Some(d) = (b - a).try_normalize() else {
            continue;
        };
        // (What it encloses is to its left.)
        let faces = -d.perp().dot(out);
        if faces <= SQUARE {
            continue;
        }
        let (p, q) = if a.dot(along) <= b.dot(along) {
            (a, b)
        } else {
            (b, a)
        };
        let run = Run {
            lo: p.dot(along),
            hi: q.dot(along),
            v: [p.dot(out), q.dot(out)],
            square: faces >= 1.0 - SQUARE,
        };
        let slope = (q - p).dot(out) / (run.hi - run.lo).max(1e-9);
        facing.push((run, slope));
    }
    let mut cuts: Vec<f64> = facing.iter().flat_map(|(r, _)| [r.lo, r.hi]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() <= SAME);
    let mut runs: Vec<Run> = Vec::new();
    for w in cuts.windows(2) {
        let mid = (w[0] + w[1]) / 2.0;
        let front = facing
            .iter()
            .filter(|(r, _)| r.lo < mid && mid < r.hi)
            .map(|(r, slope)| (r, slope, r.v[0] + slope * (mid - r.lo)))
            .max_by(|a, b| a.2.total_cmp(&b.2));
        let Some((r, slope, _)) = front else {
            continue;
        };
        let v = w.iter().map(|u| r.v[0] + slope * (u - r.lo));
        let v: Vec<f64> = v.collect();
        match runs.last_mut() {
            Some(last)
                if r.square
                    && last.square
                    && (last.v[1] - v[0]).abs() <= SAME
                    && (last.hi - w[0]).abs() <= SAME =>
            {
                last.hi = w[1];
                last.v[1] = v[1];
            }
            _ => runs.push(Run {
                lo: w[0],
                hi: w[1],
                v: [v[0], v[1]],
                square: r.square,
            }),
        }
    }
    runs
}

/// The points walls made, with their places and whether they are a jamb's.
struct Points(Vec<(DVec2, EntityId, bool)>);

impl Points {
    fn of(doc: &Document, walls: &BTreeSet<WallId>) -> Self {
        let jamb = |k: &CornerKey| match k {
            CornerKey::Own(e, _) | CornerKey::Node(e) => matches!(e.at, Station::Jamb(..)),
            CornerKey::Pair(a, b) | CornerKey::PairB(a, b) => {
                matches!(a.at, Station::Jamb(..)) || matches!(b.at, Station::Jamb(..))
            }
            CornerKey::Centre(..) => false,
        };
        let mut out = Vec::new();
        for (id, w) in doc.walls() {
            if !walls.contains(&id) {
                continue;
            }
            for (k, e) in &w.made.points {
                if matches!(k, CornerKey::Centre(..)) {
                    continue;
                }
                if let Ok(p) = doc.point(*e) {
                    out.push((p, *e, jamb(k)));
                }
            }
        }
        Self(out)
    }

    /// The point at a place.
    fn at(&self, p: DVec2) -> Option<EntityId> {
        self.0
            .iter()
            .map(|(q, id, _)| (p.distance(*q), *id))
            .filter(|(d, _)| *d <= SAME)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }
}

/// The places to measure on a side, in order.
fn stops(
    runs: &[Run],
    holes: &[&Loop],
    points: &Points,
    side: Compass,
    thick: &dyn Fn(DVec2) -> f64,
) -> Vec<Stop> {
    let (out, along) = (side.out(), side.along());
    let mut all: Vec<Stop> = Vec::new();
    // Corners: where a stretch starts or stops, at whichever face has its corner there.
    let mut corners: Vec<(f64, f64)> = Vec::new();
    for (k, r) in runs.iter().enumerate() {
        let before = k.checked_sub(1).map(|k| runs[k]);
        let after = runs.get(k + 1);
        let ends = [
            (r.lo, r.v[0], before.map(|o| (o.hi, o.v[1]))),
            (r.hi, r.v[1], after.map(|o| (o.lo, o.v[0]))),
        ];
        for (u, v, other) in ends {
            corners.push((u, thick(along * u + out * v)));
            let mut faces = vec![v];
            faces.extend(other.filter(|o| (o.0 - u).abs() <= SAME).map(|o| o.1));
            faces.sort_by(|a, b| b.total_cmp(a));
            let found = faces
                .iter()
                .find_map(|v| Some((*v, points.at(along * u + out * *v)?)));
            if let Some((v, point)) = found {
                all.push(Stop {
                    u,
                    what: What::Corner,
                    point,
                    v,
                    face: v,
                });
            }
        }
    }
    let on = |u: f64| {
        runs.iter()
            .find(|r| r.square && u > r.lo + SAME && u < r.hi - SAME)
    };
    for (p, id, _) in points.0.iter().filter(|(.., jamb)| *jamb) {
        let (u, v) = (p.dot(along), p.dot(out));
        if let Some(r) = on(u).filter(|r| (r.v[0] - v).abs() <= SAME) {
            all.push(Stop {
                u,
                what: What::Jamb,
                point: *id,
                v,
                face: r.v[0],
            });
        }
    }
    // Walls inside: the corners rooms have on the outside wall's inner face. (Those within a
    // wall's thickness of a corner of the building are that corner's own.)
    let inner = holes.iter().flat_map(|h| h.edges.iter().filter_map(line));
    for (p, _) in inner {
        let (u, v) = (p.dot(along), p.dot(out));
        let Some(r) = on(u) else { continue };
        let behind = r.v[0] - v;
        let own = (corners.iter()).any(|(c, thick)| (c - u).abs() <= thick + SAME);
        if behind > SAME
            && behind <= thick(along * u + out * r.v[0]) + SAME
            && !own
            && let Some(point) = points.at(p)
        {
            all.push(Stop {
                u,
                what: What::Inside,
                point,
                v,
                face: r.v[0],
            });
        }
    }
    all.sort_by(|a, b| a.u.total_cmp(&b.u).then(a.what.cmp(&b.what)));
    all.dedup_by(|b, a| (a.u - b.u).abs() <= SAME);
    all
}

/// The rows round the buildings the walls `of` are of (all of them, for none), on `sides`.
pub(super) fn rows(ed: &Editor, of: &BTreeSet<WallId>, sides: &[Compass]) -> PlanRows {
    let doc = &ed.doc;
    let shown = |w: WallId| {
        let layer = doc.wall(w).map(|w| w.layer);
        layer.is_some_and(|l| doc.layer(l).is_none_or(|l| l.visible))
    };
    let (mut walls, _) = regen::wall_inputs(doc);
    walls.retain(|w| shown(w.id));
    // As they are drawn, each material and layer an outline of its own (whose corners are
    // where the drawing has them), and as one, which says what is a building.
    let drawn_apart = drift_geom::walls::generate(&walls, regen::snap(doc)).regions();
    walls.iter_mut().for_each(|w| w.cluster = 0);
    let made = drift_geom::walls::generate(&walls, regen::snap(doc)).regions();
    let outline = |r: &Region| -> Vec<DVec2> {
        let lines = r.outer.edges.iter().filter_map(line);
        lines.map(|(a, _)| a).collect()
    };
    let mut plan = PlanRows::default();
    for (k, (_, _, building)) in made.iter().enumerate() {
        let its_outline = outline(building);
        let within = |p: DVec2| super::clear_spot::inside(&its_outline, p);
        // (A wall that stands free in a room is no building.)
        let in_another = made.iter().enumerate().any(|(j, (_, _, other))| {
            let first = its_outline.first();
            j != k && first.is_some_and(|p| super::clear_spot::inside(&outline(other), *p))
        });
        // (A wall by the middle of its first segment.)
        let its: BTreeSet<WallId> = walls
            .iter()
            .filter(|w| {
                w.segs.first().is_some_and(|s| {
                    let (l, r) = w.offsets;
                    let half = s.length() / 2.0;
                    within(s.at(half) + s.tangent(half).perp() * ((l + r) / 2.0))
                })
            })
            .map(|w| w.id)
            .collect();
        if in_another || its.is_empty() || !(of.is_empty() || its.iter().any(|w| of.contains(w))) {
            continue;
        }
        let parts: Vec<&Region> = (drawn_apart.iter())
            .filter(|(lead, ..)| its.contains(lead))
            .map(|(_, _, r)| r)
            .collect();
        let outers: Vec<&Loop> = parts.iter().map(|r| &r.outer).collect();
        // (A wall inside of another material has its corners on an outline of its own.)
        let holes: Vec<&Loop> = (building.holes.iter())
            .chain(parts.iter().flat_map(|r| r.holes.iter().chain([&r.outer])))
            .collect();
        let whole = parts.iter().map(|r| r.bounds).reduce(Bounds::union);
        let whole = whole.unwrap_or(building.bounds);
        plan.askew |= building.outer.edges.iter().any(|e| {
            line(e).is_none_or(|(a, b)| {
                let d = (b - a).normalize_or_zero();
                d.x.abs().min(d.y.abs()) > SQUARE
            })
        });
        // How thick the walls at a place are.
        let thick = |p: DVec2| {
            (walls.iter().filter(|w| its.contains(&w.id)))
                .filter(|w| {
                    // (A square corner is √2 of its walls' reach from where they meet.)
                    let reach = 1.5 * w.offsets.0.abs().max(w.offsets.1.abs()) + SAME;
                    w.segs.iter().any(|s| {
                        let at = |k: u32| s.at(s.length() * f64::from(k) / 16.0);
                        (0..16).any(|k| super::clear_spot::to_segment(p, at(k), at(k + 1)) <= reach)
                    })
                })
                .map(|w| (w.offsets.0 - w.offsets.1).abs())
                .fold(0.0, f64::max)
        };
        let points = Points::of(doc, &its);
        // The symbols of its openings reach past its walls: a door that opens out, a sill.
        let mut drawn = whole;
        for (_, o) in doc.openings().filter(|(_, o)| its.contains(&o.wall)) {
            for shape in o.made.curves.values().filter_map(|c| doc.shape(*c)) {
                drawn = drawn.union(shape.bounds());
            }
        }
        let own: BTreeSet<EntityId> = (points.0.iter().map(|(_, id, _)| *id))
            .chain((walls.iter().filter(|w| its.contains(&w.id))).flat_map(|w| w.points.clone()))
            .collect();
        plan.sizes.extend(sizes(doc, &own));
        // The rooms' corners.
        let rooms: BTreeSet<EntityId> = (building.holes.iter())
            .chain(parts.iter().flat_map(|r| r.holes.iter()))
            .flat_map(|h| h.edges.iter().filter_map(line))
            .filter_map(|(p, _)| points.at(p))
            .collect();
        for &side in sides {
            let runs = seen_from(&outers, side);
            let stops = stops(&runs, &holes, &points, side, &thick);
            let along = side.along();
            let ends = [whole.min.dot(along), whole.max.dot(along)];
            let at_end = |s: Option<&Stop>, end: f64| {
                s.is_some_and(|s| s.what == What::Corner && (s.u - end).abs() <= SAME)
            };
            let open = !(at_end(stops.first(), ends[0]) && at_end(stops.last(), ends[1]));
            let (dims, left_out) = lay_out(doc, &stops, side, &drawn, &thick, !open);
            if open || !dims.is_empty() {
                plan.sides.push(SideRows {
                    side,
                    dims,
                    left_out,
                    there: there(doc, side, &own, &rooms),
                    open,
                });
            }
        }
    }
    plan
}

/// The driving distances between points of a building's walls that show, but for those drawn
/// as `dim bed` draws them, which are where they were asked to be.
fn sizes(doc: &Document, own: &BTreeSet<EntityId>) -> Vec<ConstraintId> {
    // (A line, by an end of it.)
    let its = |e: EntityId| match doc.get(e).map(|e| e.kind) {
        Some(EntityKind::Line { a, .. }) => own.contains(&a),
        _ => own.contains(&e),
    };
    let is = |(id, c): &(ConstraintId, &Constraint)| {
        let (a, b) = match **c {
            Constraint::Distance { a, b, .. }
            | Constraint::HorizontalDistance { a, b, .. }
            | Constraint::VerticalDistance { a, b, .. } => (a, b),
            Constraint::PointLineDistance { point, line, .. } => (point, line),
            _ => return false,
        };
        let style = doc.style_override(drift_core::AnnotationRef::Dimension(*id));
        let (arrow, text_at) = drawn_as();
        its(a)
            && its(b)
            && (style.arrow, style.text_at) != (Some(arrow), Some(text_at))
            && !doc.is_driven(*id)
            && doc.shown(drift_core::AnnotationRef::Dimension(*id)).canvas
    };
    doc.constraints().filter(is).map(|(id, _)| id).collect()
}

/// How rows are drawn, whatever the drawing's own style, which is also how they are known
/// again: with ticks, and the number over its line.
pub(super) fn drawn_as() -> (ArrowStyle, DimTextAt) {
    (ArrowStyle::Tick, DimTextAt::Above)
}

/// How wide (model mm) a dimension's number is that reads `value`.
pub(super) fn number_width(doc: &Document, value: f64, driven: bool) -> f64 {
    let c = Constraint::HorizontalDistance {
        a: EntityId(0),
        b: EntityId(0),
        value,
    };
    let style = doc.draft_style();
    let label = crate::annotations::dimension_label(doc, None, &c);
    let mut text = format!("{}{}", label.before, label.after);
    if driven && style.brackets {
        text = format!("({text})");
    }
    drift_draft::page::text_width(&text, style.text_height) * style.scale
}

/// The rows of a side: its openings, its walls and the whole, each further out, but for one
/// that the next says again. (No `whole` where an end of it is no corner to measure to.)
/// With them, what there was no room for.
fn lay_out(
    doc: &Document,
    stops: &[Stop],
    side: Compass,
    drawn: &Bounds,
    thick: &dyn Fn(DVec2) -> f64,
    whole: bool,
) -> (Vec<RowDim>, Vec<[f64; 2]>) {
    let of = |keep: &[What]| -> Vec<Stop> {
        let kept = stops.iter().filter(|s| keep.contains(&s.what));
        kept.copied().collect()
    };
    let corners = of(&[What::Corner]);
    let ends = match &corners[..] {
        [first, .., last] => vec![*first, *last],
        _ => return Default::default(),
    };
    let all = [
        of(&[What::Corner, What::Jamb]),
        of(&[What::Corner, What::Inside]),
        if whole { ends } else { Vec::new() },
    ];
    let same = |a: &[Stop], b: &[Stop]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.u - b.u).abs() <= SAME)
    };
    let rows: Vec<&Vec<Stop>> = (all.iter().enumerate())
        .filter(|(k, row)| !all[k + 1..].iter().any(|later| same(row, later)))
        .map(|(_, row)| row)
        .collect();
    let style = doc.draft_style();
    let (out, along) = (side.out(), side.along());
    let text = style.text_height;
    // Text is above a level line and to the left of an upright one: beyond the line on the
    // north and west, and on the building's side of it on the others.
    let beyond = along.perp().dot(out) > 0.0;
    // Where the walls' row has a line the openings' doesn't, which its numbers keep clear of.
    let crossing: Vec<f64> = (stops.iter())
        .filter(|s| s.what == What::Inside)
        .map(|s| s.u)
        .collect();
    let edge = out.dot(drawn.min).max(out.dot(drawn.max));
    let mut line = edge + FIRST * style.scale;
    let (mut dims, mut left_out) = (Vec::new(), Vec::new());
    for row in rows {
        let inside = row.iter().any(|s| s.what == What::Inside);
        // The numbers so far, each with its height off the line (0: on it).
        let mut numbers: Vec<(u32, f64, f64)> = Vec::new();
        for pair in row.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let value = b.u - a.u;
            let wide = number_width(doc, value, true) + 2.0 * AIR * style.scale;
            let fits = wide <= value;
            // (A wall's own thickness, or a step where a thin wall goes on from a thick one,
            // isn't a size to build to: said only where there is room.)
            let near = |s: &Stop| thick(along * s.u + out * s.face);
            let slight = a.what != What::Jamb
                && b.what != What::Jamb
                && value <= near(&a).max(near(&b)) + SAME;
            if slight && !fits {
                left_out.push([a.u, b.u]);
                continue;
            }
            let middle = (a.u + b.u) / 2.0;
            let over = |at: f64| (at - wide / 2.0, at + wide / 2.0);
            let side_of_line = along.perp().dot(out);
            let spot = if fits {
                let at = if inside {
                    middle
                } else {
                    clear_of(&crossing, [a.u, b.u], wide)
                };
                let (lo, hi) = over(at);
                numbers.push((0, lo, hi));
                // (Along its line, where a number there is.)
                ((at - middle).abs() > SAME)
                    .then(|| DVec2::new((at - middle) / style.scale, AIR + text / 2.0))
            } else {
                // Off its line, at the least height where it is clear of the others'.
                let (lo, hi) = over(middle);
                let taken =
                    |up: u32| (numbers.iter()).any(|(at, l, h)| *at == up && *l < hi && lo < *h);
                let up = (1..).find(|up| !taken(*up)).unwrap_or(1);
                numbers.push((up, lo, hi));
                let up = f64::from(up);
                let clear = if beyond {
                    AIR + up * (text + BETWEEN) + text / 2.0
                } else {
                    BETWEEN + (up - 1.0) * (text + BETWEEN) + text / 2.0
                };
                Some(DVec2::new(0.0, side_of_line * clear))
            };
            let start = |s: &Stop| {
                (s.face - s.v > SAME).then_some(s.face - s.v + style.extension_gap * style.scale)
            };
            dims.push(RowDim {
                a: a.point,
                b: b.point,
                offset: out * (line - (a.v + b.v) / 2.0),
                starts: [start(&a), start(&b)],
                spot,
                span: [a.u, b.u],
                slight,
            });
        }
        let most = numbers.iter().map(|n| n.0).max().unwrap_or(0);
        line += (STEP + f64::from(most) * (text + BETWEEN)) * style.scale;
    }
    (dims, left_out)
}

/// Where a number `wide` goes between two places, as near their middle as is clear of the
/// lines that cross there (the middle, if nowhere is).
fn clear_of(crossing: &[f64], [lo, hi]: [f64; 2], wide: f64) -> f64 {
    let middle = (lo + hi) / 2.0;
    let mut cuts: Vec<f64> = (crossing.iter().copied())
        .filter(|u| *u > lo && *u < hi)
        .collect();
    cuts.extend([lo, hi]);
    cuts.sort_by(f64::total_cmp);
    cuts.windows(2)
        .filter(|w| w[1] - w[0] >= wide)
        .map(|w| middle.clamp(w[0] + wide / 2.0, w[1] - wide / 2.0))
        .min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()))
        .unwrap_or(middle)
}

/// The dimensions a building has already of rows on a side: drawn as those are, between points
/// of its walls and out from them on that side, though the building may have grown past them.
fn there(
    doc: &Document,
    side: Compass,
    own: &BTreeSet<EntityId>,
    rooms: &BTreeSet<EntityId>,
) -> Vec<(ConstraintId, [f64; 2])> {
    use Constraint::{HorizontalDistance, VerticalDistance};
    let (out, along) = (side.out(), side.along());
    let mut found = Vec::new();
    for (id, c) in doc.constraints() {
        let (a, b) = match *c {
            HorizontalDistance { a, b, .. } if side.level() => (a, b),
            VerticalDistance { a, b, .. } if !side.level() => (a, b),
            _ => continue,
        };
        let r = drift_core::AnnotationRef::Dimension(id);
        let style = doc.style_override(r);
        let (arrow, text_at) = drawn_as();
        let is_row = doc.is_driven(id)
            && doc.shown(r).canvas
            && (style.arrow, style.text_at) == (Some(arrow), Some(text_at))
            && own.contains(&a)
            && own.contains(&b);
        let (Ok(p), Ok(q)) = (doc.point(a), doc.point(b)) else {
            continue;
        };
        let Some(offset) = doc.model_placement(id).filter(|_| is_row) else {
            continue;
        };
        // (A room's width inside it is drawn so too: from corner to corner of the room, and
        // with no wall for its extension lines to start beyond.)
        let in_room =
            [a, b].iter().all(|e| rooms.contains(e)) && doc.extension_starts(id) == [None, None];
        let beyond = ((p + q) / 2.0 + offset).dot(out);
        let edge = (own.iter().filter_map(|e| doc.point(*e).ok()))
            .map(|p| p.dot(out))
            .fold(f64::MIN, f64::max);
        let from_it = beyond > p.dot(out).max(q.dot(out)) + SAME;
        if beyond > edge || (from_it && !in_room) {
            let (u, w) = (p.dot(along), q.dot(along));
            found.push((id, [u.min(w), u.max(w)]));
        }
    }
    found
}
