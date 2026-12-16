//! Lining up whole objects (docs/smart-guides-design.md, §3.5): what moves, or is being
//! placed, offers its base point and its box's edges and middles; the objects near it, and
//! straight level or plumb edges such as a wall's face, offer theirs. Nothing has to be
//! rested on first.

use std::collections::{HashMap, HashSet};

use drift_core::{Bounds, DVec2, EntityId, InstanceId, Shape};
use drift_geom::SNAP_HOLD;

use crate::editor::{Editor, Pointer};

/// How many objects, and how many straight edges, the thing moved is compared with: those
/// nearest it.
const NEAREST: usize = 24;

/// Something to line up with, as it was when last looked at.
#[derive(Debug)]
struct Object {
    bounds: Bounds,
    /// The entities it is made of, and where each was (none for a block copy).
    parts: Vec<(EntityId, Bounds)>,
    /// A straight edge: across which axis it says something (0: plumb, so an x).
    edge: Option<usize>,
}

impl Object {
    /// Whether it is still where it was: what the move pulls along, or cuts anew, isn't.
    fn still(&self, ed: &Editor) -> bool {
        self.parts.iter().all(|(id, was)| {
            ed.doc.shape(*id).is_some_and(|s| {
                let now = s.bounds();
                let eps =
                    drift_core::tolerance::same(was.max.abs().max(was.min.abs()).max_element());
                now.min.distance(was.min) <= eps && now.max.distance(was.max) <= eps
            })
        })
    }
}

/// One way a move lines up with an object: the line both are on, for drawing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    /// The x (or y) they share.
    pub at: f64,
    /// What of the thing moved is there.
    pub side: Side,
    /// The guide, from one to the other.
    pub line: [DVec2; 2],
}

/// What of the thing moved lines up, the one that wins a tie first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Base,
    Middle,
    Low,
    High,
}

/// What is around a move or a block being placed.
#[derive(Debug, Default)]
pub struct Neighbours {
    seen: Option<(Bounds, u64)>,
    /// The view as it was last frame, if it isn't the one looked at.
    passing: Option<Bounds>,
    objects: Vec<Object>,
    edges: Vec<Object>,
}

impl Neighbours {
    /// Look at what `view` shows, if it isn't what was looked at last (at once if `stamp`
    /// changed too), passing over what moves.
    pub fn look(
        &mut self,
        ed: &Editor,
        view: Bounds,
        stamp: u64,
        skip: impl Fn(EntityId) -> bool,
        skip_copy: impl Fn(InstanceId) -> bool,
    ) {
        if self.seen == Some((view, stamp)) {
            return;
        }
        // While it pans or zooms, what was seen serves: looked at again once it is still.
        if self.seen.is_some_and(|(_, s)| s == stamp) && self.passing.replace(view) != Some(view) {
            return;
        }
        self.passing = None;
        self.seen = Some((view, stamp));
        self.objects.clear();
        self.edges.clear();
        let scope = ed.snap_scope();
        let hidden = ed.hidden_centrelines();
        let curves: Vec<(EntityId, Shape)> = ed
            .index
            .query(view)
            // (Curves only, before anything else is asked: a point's layers take a pass over the
            // drawing to find.)
            .filter_map(|id| Some((id, *ed.index.shape(id)?)))
            .filter(|(id, shape)| {
                !matches!(shape, Shape::Point(_))
                    && !hidden.contains(id)
                    && scope.as_ref().is_none_or(|s| s.contains(id))
                    && ed.snappable(*id)
                    && !skip(*id)
            })
            .collect();

        let mut in_loop = HashSet::new();
        for shape in closed_shapes(ed, &curves) {
            let mut bounds = Bounds::EMPTY;
            let parts: Vec<_> = shape
                .iter()
                .map(|&i| {
                    let b = curves[i].1.bounds();
                    bounds = bounds.union(b);
                    (curves[i].0, b)
                })
                .collect();
            // (Its box says what its outermost sides do.)
            for (id, b) in &parts {
                let on = |slot: usize| {
                    b.min[slot] == b.max[slot]
                        && (b.min[slot] == bounds.min[slot] || b.max[slot] == bounds.max[slot])
                };
                if on(0) || on(1) {
                    in_loop.insert(*id);
                }
            }
            self.objects.push(Object {
                bounds,
                parts,
                edge: None,
            });
        }
        for (id, shape) in &curves {
            let Shape::Line { a, b } = *shape else {
                continue;
            };
            let same = drift_core::tolerance::same(a.abs().max(b.abs()).max_element());
            let d = (b - a).abs();
            let edge = match (d.x <= same, d.y <= same) {
                (true, false) => 0,
                (false, true) => 1,
                _ => continue,
            };
            if !in_loop.contains(id) {
                let bounds = shape.bounds();
                self.edges.push(Object {
                    bounds,
                    parts: vec![(*id, bounds)],
                    edge: Some(edge),
                });
            }
        }
        if scope.is_some() {
            // Editing a block: only its own geometry is there.
            return;
        }
        for (_, group) in ed.doc.groups() {
            if group.members.iter().any(|id| skip(*id)) {
                continue;
            }
            let parts: Vec<_> = group
                .members
                .iter()
                .filter_map(|id| Some((*id, ed.index.shape(*id)?.bounds())))
                .collect();
            let bounds = parts.iter().fold(Bounds::EMPTY, |b, (_, p)| b.union(*p));
            if !bounds.is_empty() && bounds.intersects(&view) {
                self.objects.push(Object {
                    bounds,
                    parts,
                    edge: None,
                });
            }
        }
        for (id, copy) in ed.doc.instances() {
            let bounds = ed.instance_bounds(id);
            if !skip_copy(id)
                && ed.instance_visible(copy)
                && ed.instance_snappable(copy)
                && !bounds.is_empty()
                && bounds.intersects(&view)
            {
                self.objects.push(Object {
                    bounds,
                    parts: Vec::new(),
                    edge: None,
                });
            }
        }
    }

    /// How a thing moved with its base point to `at`, its box `own` from there (if it has
    /// one), lines up with what is near it, within `reach`: the x and the y its base point
    /// goes to, each with its guide.
    pub(crate) fn line_up(
        &self,
        ed: &Editor,
        p: &Pointer,
        at: DVec2,
        own: Option<Bounds>,
        reach: f64,
    ) -> [Option<(f64, Alignment)>; 2] {
        let own = own.map(|b| Bounds {
            min: b.min + at,
            max: b.max + at,
        });
        let here = own.unwrap_or_else(|| Bounds::from_point(at));
        let near = nearest(&self.objects, &here);
        let near = near.into_iter().chain(nearest(&self.edges, &here));
        // Of each axis: how far off, then what wins a tie (base first, then the nearer).
        let mut best: [Option<Found<'_>>; 2] = [None, None];
        for (far, object) in near {
            let mut still = None;
            for slot in [0, 1] {
                if object.edge.is_some_and(|e| e != slot) {
                    continue;
                }
                for (side, mark) in marks(at, own.as_ref(), slot) {
                    for c in matches(object, side, slot) {
                        let held = p.held_objects[slot].is_some_and(|h| {
                            h.side == side
                                && (h.at - c).abs() <= drift_core::tolerance::same(c.abs())
                        });
                        let off = (c - mark).abs() / if held { SNAP_HOLD } else { 1.0 };
                        // (So the same but for rounding is a tie.)
                        let key = ((off / (reach * 1e-6)).round(), side, far);
                        if off <= reach
                            && best[slot].as_ref().is_none_or(|(b, ..)| key < *b)
                            && *still.get_or_insert_with(|| object.still(ed))
                        {
                            best[slot] = Some((key, c, c - mark, object));
                        }
                    }
                }
            }
        }
        let shift = DVec2::new(
            best[0].as_ref().map_or(0.0, |b| b.2),
            best[1].as_ref().map_or(0.0, |b| b.2),
        );
        [0, 1].map(|slot| {
            let ((_, side, _), c, off, object) = best[slot]?;
            let along = 1 - slot;
            let (lo, hi) = if side == Side::Base {
                (at[along], at[along])
            } else {
                (here.min[along], here.max[along])
            };
            let ends = [
                object.bounds.min[along].min(lo + shift[along]),
                object.bounds.max[along].max(hi + shift[along]),
            ];
            let line = ends.map(|e| {
                if slot == 0 {
                    DVec2::new(c, e)
                } else {
                    DVec2::new(e, c)
                }
            });
            let to = if side == Side::Base {
                c
            } else {
                at[slot] + off
            };
            Some((to, Alignment { at: c, side, line }))
        })
    }
}

/// The best way to line up along an axis so far: its rank, the place shared, how far the move
/// goes to get there, and the object.
type Found<'a> = ((f64, Side, f64), f64, f64, &'a Object);

/// What the thing moved offers along an axis: its base point, then its box.
fn marks(at: DVec2, own: Option<&Bounds>, slot: usize) -> impl Iterator<Item = (Side, f64)> {
    let sides = own.map(|b| {
        [
            (Side::Middle, b.center()[slot]),
            (Side::Low, b.min[slot]),
            (Side::High, b.max[slot]),
        ]
    });
    std::iter::once((Side::Base, at[slot])).chain(sides.into_iter().flatten())
}

/// What of `object` a side lines up with: a middle with middles, an edge with edges, the base
/// point with either.
fn matches(object: &Object, side: Side, slot: usize) -> impl Iterator<Item = f64> {
    let b = &object.bounds;
    let edges = side != Side::Middle;
    let middle = matches!(side, Side::Base | Side::Middle) && object.edge.is_none();
    [
        edges.then_some(b.min[slot]),
        middle.then(|| b.center()[slot]),
        (edges && object.edge.is_none()).then_some(b.max[slot]),
    ]
    .into_iter()
    .flatten()
}

/// The objects nearest `here`, and how far from it each is.
fn nearest<'a>(objects: &'a [Object], here: &Bounds) -> Vec<(f64, &'a Object)> {
    let mut all: Vec<(f64, &Object)> = objects
        .iter()
        .map(|o| {
            let gap = (o.bounds.min - here.max)
                .max(here.min - o.bounds.max)
                .max(DVec2::ZERO);
            (gap.length(), o)
        })
        .collect();
    if all.len() > NEAREST {
        all.select_nth_unstable_by(NEAREST - 1, |a, b| a.0.total_cmp(&b.0));
        all.truncate(NEAREST);
    }
    all
}

/// The closed shapes among `curves` (as places in it): circles and ellipses, and rings of
/// curves joined end to end with nothing else joined on.
fn closed_shapes(ed: &Editor, curves: &[(EntityId, Shape)]) -> Vec<Vec<usize>> {
    use drift_core::EntityKind;
    let ends = |id: EntityId| match ed.doc.get(id)?.kind {
        EntityKind::Line { a, b } => Some([a, b]),
        EntityKind::Arc { start, end, .. } | EntityKind::EllipseArc { start, end, .. } => {
            Some([start, end])
        }
        EntityKind::Bezier { a, b, .. } => Some([a, b]),
        _ => None,
    };
    let mut shapes = Vec::new();
    let mut at: HashMap<EntityId, Vec<usize>> = HashMap::new();
    let mut open: Vec<Option<[EntityId; 2]>> = Vec::with_capacity(curves.len());
    for (i, (id, _)) in curves.iter().enumerate() {
        let e = ends(*id).filter(|[a, b]| a != b);
        match e {
            Some(e) => e.iter().for_each(|q| at.entry(*q).or_default().push(i)),
            None => shapes.push(vec![i]),
        }
        open.push(e);
    }
    let mut seen = vec![false; curves.len()];
    for first in 0..curves.len() {
        let Some([start, mut end]) = open[first].filter(|_| !seen[first]) else {
            continue;
        };
        seen[first] = true;
        let mut ring = vec![first];
        let mut now = first;
        while end != start {
            let [a, b] = at[&end][..] else { break };
            now = if a == now { b } else { a };
            if std::mem::replace(&mut seen[now], true) {
                break;
            }
            ring.push(now);
            let Some([a, b]) = open[now] else { break };
            end = if a == end { b } else { a };
        }
        if end == start && at[&start].len() == 2 {
            shapes.push(ring);
        }
    }
    shapes
}
