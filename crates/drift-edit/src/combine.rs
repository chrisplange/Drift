//! Combining picked closed shapes (#754): Add, Subtract, Intersect and Divide, each one undo
//! step. The geometry is [`drift_geom::combine`]; here is what counts as a shape, which one
//! is at the bottom, and what becomes of the curves, fills, relations and groups.
//!
//! - A shape is a closed path, a closed chain of curves, a circle or an ellipse; or a picked
//!   area of the sketch, with its holes. Curves that share sides (two rooms and the wall
//!   between them), all picked, are the areas they make. A group whose outlines keep clear of each other
//!   counts as one shape with holes, unless it is all that is picked. A result with a hole is
//!   made a group, so it is still one shape the next time.
//! - The bottom shape is the one drawn beneath the others ([`Editor::stack`]). The result
//!   takes its layer, its look and its fill.
//! - A curve the result keeps whole stays the curve it was, with its relations and
//!   dimensions; the others are replaced, and what was on them goes.
//! - A wall or an offset can't be combined by its lines, but an area they bound can, picked
//!   by its fill or a click: the result has curves and points of its own there, and what
//!   follows something else is left alone (#313), so it may be on a locked layer. The result
//!   never goes on one: where the bottom shape's curves are, it goes on the layer of that
//!   shape's fill, else on the current one.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use drift_core::{
    Bounds, Constraint, ConstraintId, DVec2, Entity, EntityId, Fill, FillId, GroupId, LayerId,
    LineKind, Path, PathId, Shape, tolerance,
};
use drift_geom::combine::{self, Piece, Refusal, Ring};
use drift_geom::regions::{Edge, Loop, Region};

pub use drift_geom::combine::Op;

use crate::build::BuildHit;
use crate::editor::Editor;
use crate::stack::FillRef;

/// Why the picks can't be combined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCombine {
    /// Fewer than two closed shapes are picked.
    Few,
    /// Two or more things are, but not all of them can be: why, and what to do.
    Refused(String),
}

impl NoCombine {
    pub fn reason(self) -> String {
        match self {
            NoCombine::Few => "Pick two or more closed shapes".into(),
            NoCombine::Refused(why) => why,
        }
    }
}

fn refused(why: &str) -> NoCombine {
    NoCombine::Refused(why.to_owned())
}

/// What a combine did.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub op: Op,
    /// How many shapes went in, and how many areas came out.
    pub shapes: usize,
    pub areas: usize,
    /// How many relations, dimensions and annotations went with the curves replaced.
    pub relations: usize,
    pub dimensions: usize,
    pub annotations: usize,
    /// How many dimensions the result implies already, kept as references.
    pub references: usize,
}

impl Report {
    /// "Added 2 shapes; dropped 3 relations and 1 dimension on replaced curves".
    pub fn summary(&self) -> String {
        let many = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let into = match self.areas {
            1 => String::new(),
            n => format!(" into {n}"),
        };
        let mut text = match self.op {
            Op::Add => format!("Added {}{into}", many(self.shapes, "shape")),
            Op::Subtract => {
                let left = match self.areas {
                    1 => String::new(),
                    n => format!(", leaving {n}"),
                };
                let cut = many(self.shapes - 1, "shape");
                format!("Subtracted {cut} from the bottom one{left}")
            }
            Op::Intersect => format!("Intersected {}{into}", many(self.shapes, "shape")),
            Op::Divide => format!("Divided {} into {}", many(self.shapes, "shape"), self.areas),
        };
        let dropped: Vec<String> = [
            (self.relations, "relation"),
            (self.dimensions, "dimension"),
            (self.annotations, "annotation"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| many(n, what))
        .collect();
        let list = match &dropped[..] {
            [] => None,
            [one] => Some(one.clone()),
            [rest @ .., last] => Some(format!("{} and {last}", rest.join(", "))),
        };
        if let Some(list) = list {
            text += &format!("; dropped {list} on replaced curves");
        }
        if self.references > 0 {
            text += &format!(
                "; kept {} as reference only",
                many(self.references, "dimension")
            );
        }
        text
    }
}

/// The name of an operation as an undo step.
fn label(op: Op) -> &'static str {
    match op {
        Op::Add => "Add shapes",
        Op::Subtract => "Subtract shapes",
        Op::Intersect => "Intersect shapes",
        Op::Divide => "Divide shapes",
    }
}

/// A curve of a picked shape, or the piece of one that bounds a picked area.
#[derive(Clone, Copy, Debug)]
struct Part {
    id: EntityId,
    shape: Shape,
    /// All of a curve that is the shape's own: the result may keep it, and it goes if not.
    /// (Never one that follows a wall or an offset's source.)
    whole: bool,
}

/// A picked closed shape.
#[derive(Clone, Debug, Default)]
struct Picked {
    parts: Vec<Part>,
    /// The area fill it was picked by.
    fill: Option<FillId>,
    /// Other picked fills of the same area: they go with it.
    more_fills: Vec<FillId>,
    /// Curves it was picked by that are not whole parts of it, but bound nothing except it
    /// and the shapes beside it: they are replaced with it.
    spent: Vec<EntityId>,
}

impl Picked {
    /// The curves that are all its own.
    fn whole(&self) -> BTreeSet<EntityId> {
        #[cfg(test)]
        WHOLE_ASKED.set(WHOLE_ASKED.get() + 1);
        self.parts
            .iter()
            .filter(|p| p.whole)
            .map(|p| p.id)
            .collect()
    }

    /// The curves that go with it.
    fn own(&self) -> BTreeSet<EntityId> {
        let mut own = self.whole();
        own.extend(&self.spent);
        own
    }

    /// The box round it.
    fn bounds(&self) -> Bounds {
        let boxes = self.parts.iter().map(|p| p.shape.bounds());
        boxes
            .reduce(|a, b| Bounds {
                min: a.min.min(b.min),
                max: a.max.max(b.max),
            })
            .unwrap_or(Bounds {
                min: DVec2::ZERO,
                max: DVec2::ZERO,
            })
    }

    /// Take `fill`, a fill of the same area.
    fn add_fill(&mut self, fill: Option<FillId>) {
        if self.fill.is_none() {
            self.fill = fill;
        } else if self.fill != fill {
            self.more_fills.extend(fill);
        }
    }

    /// Whether it has the same outline, curve for curve.
    fn same_outline(&self, other: &Picked, near: f64) -> bool {
        let same = |a: &Shape, b: &Shape| {
            [0.0, 0.5, 1.0].iter().all(|f| {
                a.point_at(end_of(a) * f)
                    .distance(b.point_at(end_of(b) * f))
                    <= near
            })
        };
        self.parts.len() == other.parts.len()
            && (self.parts.iter()).all(|p| other.parts.iter().any(|q| same(&p.shape, &q.shape)))
    }
}

/// Which shapes have which curves as their own, to look up many outlines at once.
struct WholeCurves(HashMap<EntityId, Vec<usize>>);

impl WholeCurves {
    fn of(shapes: &[Picked]) -> Self {
        let mut of: HashMap<EntityId, Vec<usize>> = HashMap::new();
        for (i, s) in shapes.iter().enumerate() {
            for c in s.whole() {
                of.entry(c).or_default().push(i);
            }
        }
        Self(of)
    }

    /// The shapes that have every curve of `outline`.
    fn holding<'a>(&'a self, outline: &'a [EntityId]) -> impl Iterator<Item = usize> + 'a {
        let having = |c: &EntityId| self.0.get(c).map_or(&[][..], |s| &s[..]);
        let (first, rest) = outline.split_first().unzip();
        first
            .map_or(&[][..], having)
            .iter()
            .copied()
            .filter(move |i| {
                let rest = rest.into_iter().flatten();
                rest.into_iter().all(|c| having(c).binary_search(i).is_ok())
            })
    }
}

#[cfg(test)]
thread_local! {
    /// How often a shape's own curves were gathered: they are few, but asked of every shape
    /// for every fill they add up.
    static WHOLE_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The parameter at a curve's end (see [`Shape::point_at`]).
pub(crate) fn end_of(shape: &Shape) -> f64 {
    match *shape {
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
        Shape::Circle { .. } => std::f64::consts::TAU,
        _ => 1.0,
    }
}

/// Relative to the coordinates' size, how close ends are that meet: as close as a solve
/// leaves them (and as far apart as [`drift_geom::combine`] takes them for one).
const MEET: f64 = 1e-7;

/// How many outlines in a group are looked at as one shape with holes.
const MOST_IN_GROUP: usize = 64;

/// How far apart ends are that meet, among `shapes`.
fn meeting(shapes: &[Shape]) -> f64 {
    let extent = shapes
        .iter()
        .map(|s| {
            let b = s.bounds();
            b.min.abs().max(b.max.abs()).max_element()
        })
        .fold(0.0, f64::max);
    MEET * tolerance::scale(extent)
}

impl Editor {
    /// Whether the picks can be combined: two or more closed shapes, and nothing that can't
    /// be. Asked as the picks and the drawing change, so it never waits for the areas of an
    /// edit still being found: until they are in, a picked area counts as a shape.
    pub fn can_combine(&mut self) -> Result<(), NoCombine> {
        self.shapes_to_combine().map(|_| ())
    }

    /// Combine the picked closed shapes, as one undo step: the result is picked, and what was
    /// done comes back (the outbox says it too). When refused nothing changes and the reason
    /// comes back.
    pub fn combine_shapes(&mut self, op: Op) -> Result<Report, String> {
        // (The last edit's fills follow it first: until then a picked one has no area.)
        self.settle_areas();
        let shapes = self.shapes_to_combine().map_err(NoCombine::reason)?;
        let (shapes, layers) = self.bottom_first(shapes);
        let outlines: Vec<Vec<Shape>> = shapes
            .iter()
            .map(|s| s.parts.iter().map(|p| p.shape).collect())
            .collect();
        let made = combine::combine(&outlines, op).map_err(|why| match why {
            Refusal::Open(_) => "A picked shape isn't closed: join its ends first".to_owned(),
            Refusal::Apart => match op {
                Op::Add => "The shapes don't overlap or share an edge: there is nothing to add",
                Op::Subtract => "Nothing overlaps the bottom shape: there is nothing to subtract",
                Op::Intersect => "The shapes don't overlap: nothing would be left",
                Op::Divide => "The shapes don't overlap: there is nothing to divide",
            }
            .to_owned(),
            Refusal::Empty => match op {
                // (Send to back goes no lower than the bottom of the shape's own layer.)
                Op::Subtract => {
                    let (bottom, others) = layers.split_first().unzip();
                    let others = others.unwrap_or_default();
                    let beside = others.iter().any(|l| Some(l) == bottom);
                    let above = others.iter().any(|l| Some(l) != bottom);
                    match (beside, above) {
                        (_, false) => {
                            "Nothing would be left: the others cover the bottom shape. To cut \
                             the other way, send the shape to keep to the back first"
                        }
                        (false, true) => {
                            "Nothing would be left: the others cover the bottom shape, which is \
                             on a lower layer. To cut the other way, drag the layer of the shape \
                             to keep below it in the Layers panel first"
                        }
                        (true, true) => {
                            "Nothing would be left: the others cover the bottom shape. To cut \
                             the other way, send the shape to keep to the back first; if it is \
                             on a higher layer, drag that layer below in the Layers panel"
                        }
                    }
                }
                _ => "Nothing would be left: no part is in every shape",
            }
            .to_owned(),
            Refusal::Unclear => {
                "The outlines run too close together to combine: move one slightly".to_owned()
            }
        })?;
        let edit = Replacing::new(self, shapes)?;
        self.replace_shapes(op, edit, &made)
    }

    /// The picked closed shapes.
    fn shapes_to_combine(&mut self) -> Result<Vec<Picked>, NoCombine> {
        let picked: Vec<EntityId> = self
            .selection
            .iter()
            .copied()
            .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        // What only follows something else can't be combined, nor what isn't curves.
        let poches = self.wall_owners();
        let walls: HashSet<_> = picked
            .iter()
            .filter_map(|c| self.build_at(*c).map(BuildHit::wall))
            .chain((self.selected_fills.iter()).filter_map(|f| poches.fills.get(f).copied()))
            .collect();
        let offsets: HashSet<_> = picked.iter().filter_map(|c| self.offset_of(*c)).collect();
        let own: Vec<EntityId> = picked
            .iter()
            .copied()
            .filter(|c| self.build_at(*c).is_none())
            .filter(|c| self.offset_of(*c).is_none() && self.sweep_of(*c).is_none())
            .collect();
        let (mut shapes, left) = self.closed_shapes_among(&own);
        let (made, stray) = self.areas_among(&mut shapes, left);
        let (areas, unclear) = self.picked_areas(&mut shapes, made);
        // (Until the areas are in, what is picked by one is taken for a shape.)
        let waiting = self.areas.pending.is_some();
        self.join_groups(&mut shapes, areas.len() + unclear);
        shapes.extend(areas);
        let others = walls.len() + offsets.len() + self.selected_instances.len() + unclear;
        if shapes.len() + others < 2 {
            return Err(NoCombine::Few);
        }
        if !self.selected_instances.is_empty() {
            return Err(refused(
                "A block copy can't be combined: explode it into curves first",
            ));
        }
        if !walls.is_empty() {
            return Err(refused(
                "A wall can't be combined: its lines follow it. Explode it first",
            ));
        }
        if let Some(why) = self.array_in_the_way(picked.iter().copied()) {
            return Err(refused(why));
        }
        if !offsets.is_empty() {
            return Err(refused(
                "An offset can't be combined: its curves follow their source. Detach it first",
            ));
        }
        if stray {
            return Err(refused(
                "A picked curve isn't part of a closed shape, or runs on past it",
            ));
        }
        if unclear > 0 && !waiting {
            return Err(refused(
                "A picked fill or area isn't closed: close its outline, or pick its curves instead",
            ));
        }
        // (What only bounds a picked area stays as it is: it may be locked, or a guide.)
        let own: Vec<EntityId> = shapes.iter().flat_map(Picked::own).collect();
        if own.iter().any(|c| self.is_locked(*c)) {
            return Err(refused(
                "A picked shape is on a locked layer: unlock the layer first",
            ));
        }
        if own.iter().any(|c| self.doc.is_constant(*c)) {
            return Err(refused("A guide can't be combined"));
        }
        let ids: Vec<EntityId> = shapes
            .iter()
            .flat_map(|s| s.parts.iter().map(|p| p.id).chain(s.spent.iter().copied()))
            .collect();
        self.refuse_outside(&ids)
            .map_err(|e| NoCombine::Refused(e.to_string()))?;
        Ok(shapes)
    }

    /// The shapes in the order they draw in, the bottom one first: each by its group in the
    /// stack (its own fill's, if it has one), then those that only draw with a fill round them
    /// after that fill's own, then by their place in the group. Also the layer each stacks on.
    fn bottom_first(&mut self, shapes: Vec<Picked>) -> (Vec<Picked>, Vec<Option<LayerId>>) {
        let stack = self.stack();
        let mut fill_group: HashMap<FillId, usize> = HashMap::new();
        let mut place: HashMap<EntityId, (usize, bool, usize)> = HashMap::new();
        for (k, g) in stack.groups.iter().enumerate() {
            if let Some(FillRef::Fill(f)) = g.fill {
                fill_group.insert(f, k);
            }
            for (i, c) in g.curves.iter().enumerate() {
                place.insert(*c, (k, g.fill.is_some(), i));
            }
        }
        let fills = self.fills_of(&shapes);
        let mut ranked: Vec<((usize, bool, usize), Picked)> = shapes
            .into_iter()
            .zip(fills)
            .map(|(s, fill)| {
                let rank = match fill.and_then(|f| fill_group.get(&f)) {
                    Some(k) => (*k, false, 0),
                    None => s
                        .parts
                        .iter()
                        .filter_map(|p| place.get(&p.id).copied())
                        .min()
                        .unwrap_or((usize::MAX, true, 0)),
                };
                (rank, s)
            })
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked
            .into_iter()
            .map(|((k, ..), s)| (s, stack.groups.get(k).and_then(|g| g.layer)))
            .unzip()
    }

    /// Each shape's fill: the one it was picked by, else the one whose outline is among its
    /// own curves (the largest, if holes are filled too).
    fn fills_of(&mut self, shapes: &[Picked]) -> Vec<Option<FillId>> {
        let found = self.fill_shapes();
        let whole = WholeCurves::of(shapes);
        let mut best: Vec<Option<(f64, FillId)>> = vec![None; shapes.len()];
        for (id, f) in self.doc.fills() {
            let area = found.get(&id).map_or(0.0, |s| s.region.area);
            for i in whole.holding(self.outline(f)) {
                let larger = |(a, b): (f64, FillId)| area.total_cmp(&a).then(id.cmp(&b)).is_gt();
                if best[i].is_none_or(larger) {
                    best[i] = Some((area, id));
                }
            }
        }
        shapes
            .iter()
            .zip(best)
            .map(|(s, best)| s.fill.or(best.map(|(_, id)| id)))
            .collect()
    }

    /// The curves of a fill's outline.
    fn outline<'a>(&'a self, fill: &'a Fill) -> &'a [EntityId] {
        match fill.path.and_then(|p| self.doc.path(p)) {
            Some(p) => &p.curves,
            None => &fill.boundary,
        }
    }

    /// Whether every curve of a fill's outline is among `curves`.
    fn outlined_by(&self, fill: &Fill, curves: &BTreeSet<EntityId>) -> bool {
        let outline = self.outline(fill);
        !outline.is_empty() && outline.iter().all(|c| curves.contains(c))
    }

    fn whole_part(&self, id: EntityId) -> Option<Part> {
        Some(Part {
            id,
            shape: self.doc.shape(id)?,
            whole: !self.follows_something(id),
        })
    }

    /// Whether a curve is a wall's (its centreline's too) or an offset's: never one a combine
    /// may keep, change or delete.
    fn follows_something(&self, id: EntityId) -> bool {
        self.build_at(id).is_some() || self.only_follows(id)
    }

    /// The closed shapes the curves `picked` make, each all picked, and the curves left over.
    fn closed_shapes_among(&self, picked: &[EntityId]) -> (Vec<Picked>, BTreeSet<EntityId>) {
        let mut left: BTreeSet<EntityId> = picked.iter().copied().collect();
        let mut shapes: Vec<Vec<EntityId>> = Vec::new();
        for (_, path) in self.doc.paths().filter(|(_, p)| p.closed) {
            if !path.curves.is_empty() && path.curves.iter().all(|c| left.contains(c)) {
                for c in &path.curves {
                    left.remove(c);
                }
                shapes.push(path.curves.clone());
            }
        }
        // The rest end to end: first those drawn as one figure, so shapes that share corners
        // stay apart, then whatever is left.
        let mut figures: BTreeMap<_, Vec<EntityId>> = BTreeMap::new();
        for &c in &left {
            if let Some(f) = self.doc.figure_of(c) {
                figures.entry(f).or_default().push(c);
            }
        }
        for curves in figures.into_values().chain([Vec::new()]) {
            let curves = if curves.is_empty() {
                left.iter().copied().collect()
            } else {
                curves
            };
            for ring in self.rings(&curves) {
                for c in &ring {
                    left.remove(c);
                }
                shapes.push(ring);
            }
        }
        let shapes = shapes
            .into_iter()
            .map(|curves| Picked {
                parts: curves.iter().filter_map(|c| self.whole_part(*c)).collect(),
                ..Picked::default()
            })
            .collect();
        (shapes, left)
    }

    /// The areas that the curves `left` over make with each other and with the `shapes` they
    /// end on, which those areas take the place of: rooms side by side, whose curves are no
    /// closed chain. Also whether any curve is still left over: one that is no edge of such
    /// an area, or runs on past it.
    fn areas_among(
        &self,
        shapes: &mut Vec<Picked>,
        left: BTreeSet<EntityId>,
    ) -> (Vec<Picked>, bool) {
        if left.is_empty() {
            return (Vec::new(), false);
        }
        // Every curve, and what it is in: a shape, or itself.
        let mut curves: Vec<(EntityId, Shape)> = Vec::new();
        let mut unit: Vec<usize> = Vec::new();
        for (i, s) in shapes.iter().enumerate() {
            curves.extend(s.parts.iter().map(|p| (p.id, p.shape)));
            unit.resize(curves.len(), i);
        }
        let first = curves.len();
        curves.extend(left.iter().filter_map(|c| Some((*c, self.doc.shape(*c)?))));
        unit.extend((first..curves.len()).map(|c| shapes.len() + c - first));
        let all: Vec<Shape> = curves.iter().map(|(_, s)| *s).collect();
        let near = meeting(&all);
        let boxes = drift_geom::BoxIndex::new(all.iter().map(Shape::bounds));
        let mut joined = drift_core::polygon::UnionFind::new(shapes.len() + curves.len() - first);
        for c in first..curves.len() {
            for t in [0.0, end_of(&all[c])] {
                let p = all[c].point_at(t);
                let mut loose = true;
                for o in boxes.near(&around(&Bounds { min: p, max: p }, near)) {
                    if o != c && drift_geom::distance(&all[o], p) <= near {
                        joined.join(unit[c], unit[o]);
                        loose = false;
                    }
                }
                // (It ends on nothing: no need to look for areas.)
                if loose {
                    return (Vec::new(), true);
                }
            }
        }
        // (Construction curves bound no areas, but those a fill has for its edges.)
        let edges = self.fill_edges();
        let bounds_areas = |id: &EntityId| {
            let solid = |e: &Entity| e.style == LineKind::Solid;
            self.doc.get(*id).is_some_and(solid) || edges.contains(id)
        };
        let mut together: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (c, &u) in unit.iter().enumerate() {
            together.entry(joined.find(u)).or_default().push(c);
        }
        let mut made = Vec::new();
        let mut replaced: BTreeSet<usize> = BTreeSet::new();
        for members in together.into_values() {
            if members.last().is_none_or(|c| *c < first) {
                continue;
            }
            let own: Vec<(EntityId, Shape)> = members.iter().map(|c| curves[*c]).collect();
            if !own.iter().all(|(id, _)| bounds_areas(id)) {
                return (Vec::new(), true);
            }
            let outlines: Vec<Shape> = own.iter().map(|(_, s)| *s).collect();
            let mut areas = Vec::new();
            for region in drift_geom::regions::regions(&outlines) {
                let mut along: Vec<usize> = std::iter::once(&region.outer)
                    .chain(&region.holes)
                    .flat_map(Loop::curves)
                    .collect();
                along.sort_unstable();
                along.dedup();
                let along: Vec<EntityId> = along.into_iter().map(|i| own[i].0).collect();
                let Some(parts) = self.area_parts(&region, &along) else {
                    return (Vec::new(), true);
                };
                areas.push(Picked {
                    parts,
                    ..Picked::default()
                });
            }
            let parts: Vec<Shape> = (areas.iter())
                .flat_map(|a: &Picked| a.parts.iter().map(|p| p.shape))
                .collect();
            let of_parts = drift_geom::BoxIndex::new(parts.iter().map(Shape::bounds));
            let covered = |c: &usize| {
                let beside: Vec<&Shape> = (of_parts.near(&around(&all[*c].bounds(), near)))
                    .into_iter()
                    .map(|i| &parts[i])
                    .collect();
                runs_along(&all[*c], &beside, near)
            };
            if !members.iter().filter(|c| **c >= first).all(covered) {
                return (Vec::new(), true);
            }
            if let Some(a) = areas.first_mut() {
                a.spent = own.iter().map(|(id, _)| *id).collect();
            }
            made.extend(areas);
            replaced.extend(members.iter().filter(|c| **c < first).map(|c| unit[*c]));
        }
        let mut i = 0;
        shapes.retain(|_| {
            i += 1;
            !replaced.contains(&(i - 1))
        });
        (made, false)
    }

    /// The closed rings `curves` make, meeting at their ends (at one point, or where a
    /// relation holds them together). Curves joined to a loose end are in none.
    fn rings(&self, curves: &[EntityId]) -> Vec<Vec<EntityId>> {
        let curves: Vec<(EntityId, Shape)> = curves
            .iter()
            .filter_map(|c| Some((*c, self.doc.shape(*c)?)))
            .collect();
        let shapes: Vec<Shape> = curves.iter().map(|(_, s)| *s).collect();
        let near = meeting(&shapes);
        let mut rings = Vec::new();
        let mut ends: Vec<(DVec2, usize)> = Vec::new();
        for (i, (id, s)) in curves.iter().enumerate() {
            let (a, b) = (s.point_at(0.0), s.point_at(end_of(s)));
            if s.is_closed() || a.distance(b) <= near && s.length() > 4.0 * near {
                rings.push(vec![*id]);
            } else {
                ends.extend([(a, i), (b, i)]);
            }
        }
        // Ends that meet, as one node.
        let mut order: Vec<usize> = (0..ends.len()).collect();
        order.sort_by(|&a, &b| ends[a].0.x.total_cmp(&ends[b].0.x));
        let mut nodes = drift_core::polygon::UnionFind::new(ends.len());
        for (k, &i) in order.iter().enumerate() {
            for &j in order[..k].iter().rev() {
                if ends[i].0.x - ends[j].0.x > near {
                    break;
                }
                if ends[i].0.distance(ends[j].0) <= near {
                    nodes.join(i, j);
                }
            }
        }
        let node: Vec<usize> = (0..ends.len()).map(|i| nodes.find(i)).collect();
        let mut at: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, n) in node.iter().enumerate() {
            at.entry(*n).or_default().push(i);
        }
        // (The ends of a curve are entries 2k and 2k + 1.)
        let mut used = vec![false; ends.len()];
        for start in 0..ends.len() {
            if used[start] {
                continue;
            }
            // Everything joined to it: open if any node has a loose end.
            let mut joined = vec![start];
            let mut seen: HashSet<usize> = [start, start ^ 1].into();
            let mut queue = vec![start, start ^ 1];
            while let Some(i) = queue.pop() {
                for &j in &at[&node[i]] {
                    if seen.insert(j) {
                        seen.insert(j ^ 1);
                        joined.push(j);
                        queue.extend([j, j ^ 1]);
                    }
                }
            }
            for i in &seen {
                used[*i] = true;
            }
            if seen.iter().any(|i| at[&node[*i]].len() % 2 == 1) {
                continue;
            }
            // Walk it, parting it wherever it comes back to a node.
            let mut walked: HashSet<usize> = HashSet::new();
            for &first in &joined {
                if walked.contains(&(first / 2)) {
                    continue;
                }
                let mut walk: Vec<usize> = Vec::new();
                let mut i = first;
                loop {
                    walked.insert(i / 2);
                    walk.push(i);
                    let to = node[i ^ 1];
                    if let Some(k) = walk.iter().position(|e| node[*e] == to) {
                        let ring = walk.split_off(k);
                        rings.push(ring.iter().map(|e| curves[ends[*e].1].0).collect());
                    }
                    match at[&to].iter().find(|e| !walked.contains(&(**e / 2))) {
                        Some(next) => i = *next,
                        None => break,
                    }
                }
            }
        }
        rings
    }

    /// A group all picked whose outlines keep clear of each other is one shape (an outline and
    /// its holes), if there is anything else to combine it with (`others` more, or a shape not
    /// in it).
    fn join_groups(&self, shapes: &mut Vec<Picked>, others: usize) {
        if self.doc.groups().next().is_none() {
            return;
        }
        let open = self.edit_group();
        let index = self.doc.group_index();
        let group_of = |s: &Picked| -> Option<GroupId> {
            let g = *index.get(&s.parts.first()?.id)?;
            (Some(g) != open && s.parts.iter().all(|p| index.get(&p.id) == Some(&g))).then_some(g)
        };
        let mut groups: BTreeMap<GroupId, Vec<usize>> = BTreeMap::new();
        for (i, s) in shapes.iter().enumerate() {
            if let Some(g) = group_of(s) {
                groups.entry(g).or_default().push(i);
            }
        }
        let count = shapes.len() + others;
        let mut gone: BTreeSet<usize> = BTreeSet::new();
        for members in groups.into_values() {
            if !(2..=MOST_IN_GROUP).contains(&members.len()) || members.len() == count {
                continue;
            }
            let outlines: Vec<Vec<Shape>> = members
                .iter()
                .map(|&i| shapes[i].parts.iter().map(|p| p.shape).collect())
                .collect();
            if !combine::clear_of_each_other(&outlines) {
                continue;
            }
            let [first, rest @ ..] = &members[..] else {
                continue;
            };
            for &i in rest {
                let parts = std::mem::take(&mut shapes[i].parts);
                shapes[*first].parts.extend(parts);
                gone.insert(i);
            }
        }
        let mut i = 0;
        shapes.retain(|_| {
            i += 1;
            !gone.contains(&(i - 1))
        });
    }

    /// The picked areas that aren't one of the `shapes` picked by their curves: those `made`
    /// by picked curves that share sides, picked fills, and the area a click inside picked. A
    /// shape picked by its fill alone joins `shapes`. Also how many picked fills and areas no
    /// closed outline is found for: every one not a shape's own while an edit's areas are
    /// still being found.
    fn picked_areas(
        &mut self,
        shapes: &mut Vec<Picked>,
        made: Vec<Picked>,
    ) -> (Vec<Picked>, usize) {
        let outlines: Vec<Shape> = (made.iter())
            .flat_map(|a| a.parts.iter().map(|p| p.shape))
            .collect();
        let near = meeting(&outlines);
        let by_curves = drift_geom::BoxIndex::new(made.iter().map(Picked::bounds));
        let mut areas = made;
        // (An area its curves are picked for too is one area, with its fill.)
        let mut add = |area: Picked| {
            let beside = by_curves.near(&around(&area.bounds(), near));
            match (beside.into_iter()).find(|&i| areas[i].same_outline(&area, near)) {
                Some(i) => areas[i].add_fill(area.fill),
                None => areas.push(area),
            }
        };
        let waiting = self.areas.pending.is_some();
        let mut unclear = 0;
        let poches = self.wall_owners();
        let fills: Vec<(FillId, Option<(PathId, &Path)>)> = (self.selected_fills.iter())
            .filter(|f| !poches.fills.contains_key(f))
            .filter_map(|f| {
                let path = self.doc.fill(*f)?.path;
                Some((*f, path.and_then(|p| Some((p, self.doc.path(p)?)))))
            })
            .collect();
        let mut without_path = Vec::new();
        // The outlines that are shapes by a fill already.
        let mut taken: HashSet<PathId> = HashSet::new();
        for (id, path) in fills {
            let Some((outline, path)) = path else {
                without_path.push(id);
                continue;
            };
            if !path.closed {
                unclear += 1;
                continue;
            }
            // (With all of its curves picked too it is the shape, or the areas, those make.
            // With only some, they are another shape's sides, and it is one more.)
            let curves: BTreeSet<EntityId> = path.curves.iter().copied().collect();
            if taken.contains(&outline) || curves.iter().all(|c| self.selection.contains(c)) {
                continue;
            }
            let shape = Picked {
                parts: curves.iter().filter_map(|c| self.whole_part(*c)).collect(),
                ..Picked::default()
            };
            if shape.parts.iter().all(|p| p.whole) {
                taken.insert(outline);
                shapes.push(shape);
            } else {
                // (Along a wall or an offset: an area, the fill all that is its own.)
                add(Picked {
                    fill: Some(id),
                    ..shape
                });
            }
        }
        if waiting {
            unclear += without_path.len() + usize::from(self.selected_region.is_some());
        } else {
            let found = if without_path.is_empty() {
                Default::default()
            } else {
                self.fill_shapes()
            };
            for id in without_path {
                let parts = (found.get(&id).filter(|s| !s.lost))
                    .and_then(|s| self.area_parts(&s.region, &s.curves));
                match parts {
                    Some(parts) => add(Picked {
                        parts,
                        fill: Some(id),
                        ..Picked::default()
                    }),
                    None => unclear += 1,
                }
            }
            if self.selected_region.is_some()
                && let Some(region) = self.region()
            {
                let curves = self.region_curves(&region);
                match self.area_parts(&region, &curves) {
                    Some(parts) => add(Picked {
                        parts,
                        ..Picked::default()
                    }),
                    None => unclear += 1,
                }
            }
        }
        // (An area picked twice is one, and one whose outline is picked too is the shape its
        // curves make.)
        let mut known: HashMap<Vec<EntityId>, Vec<usize>> = HashMap::new();
        let ids = |s: &Picked| {
            let mut ids: Vec<EntityId> = s.parts.iter().map(|p| p.id).collect();
            ids.sort_unstable();
            ids
        };
        for (i, s) in shapes.iter().enumerate() {
            known.entry(ids(s)).or_default().push(i);
        }
        let first = shapes.len();
        let mut new: Vec<Picked> = Vec::new();
        for area in areas {
            let outline: Vec<Shape> = area.parts.iter().map(|p| p.shape).collect();
            let near = meeting(&outline);
            let same = known.entry(ids(&area)).or_default();
            let at = |i: usize| shapes.get(i).unwrap_or_else(|| &new[i - first]);
            match same.iter().find(|i| at(**i).same_outline(&area, near)) {
                // (A fill of a shape its curves make goes with those.)
                Some(i) if *i >= first => {
                    new[*i - first].add_fill(area.fill);
                    new[*i - first].more_fills.extend(area.more_fills);
                    new[*i - first].spent.extend(area.spent);
                }
                Some(_) => {}
                None => {
                    same.push(first + new.len());
                    new.push(area);
                }
            }
        }
        (new, unclear)
    }

    /// The curves among `curves` that bound `region`, each cut to the stretch that does.
    /// None if some edge of it lies on none of them.
    fn area_parts(&self, region: &Region, curves: &[EntityId]) -> Option<Vec<Part>> {
        let curves: Vec<(EntityId, Shape)> = curves
            .iter()
            .filter_map(|c| Some((*c, self.doc.shape(*c)?)))
            .collect();
        let shapes: Vec<Shape> = curves.iter().map(|(_, s)| *s).collect();
        let near = meeting(&shapes);
        let mut out = Vec::new();
        for lp in std::iter::once(&region.outer).chain(&region.holes) {
            loop_parts(lp, &curves, near, &mut out)?;
        }
        for part in &mut out {
            part.whole &= !self.follows_something(part.id);
        }
        Some(out)
    }
}

/// `b` with `by` more on every side.
fn around(b: &Bounds, by: f64) -> Bounds {
    Bounds {
        min: b.min - DVec2::splat(by),
        max: b.max + DVec2::splat(by),
    }
}

/// Whether all of `curve` runs along one or another of `parts`.
fn runs_along(curve: &Shape, parts: &[&Shape], near: f64) -> bool {
    stretches(curve, parts, near).into_iter().all(|[from, to]| {
        let p = curve.point_at((from + to) / 2.0);
        parts.iter().any(|s| drift_geom::distance(s, p) <= near)
    })
}

/// The stretches of `curve`, longer than `near`, that the ends of `parts` on it cut it into:
/// all of one runs along a part, or none of it does.
pub(crate) fn stretches(curve: &Shape, parts: &[&Shape], near: f64) -> Vec<[f64; 2]> {
    let mut stops = vec![0.0, end_of(curve)];
    for s in parts {
        let ends = [s.point_at(0.0), s.point_at(end_of(s))];
        stops.extend(
            (ends.into_iter())
                .filter(|p| drift_geom::distance(curve, *p) <= near)
                .map(|p| combine::param_at(curve, p)),
        );
    }
    stops.sort_by(f64::total_cmp);
    stops
        .windows(2)
        .map(|w| [w[0], w[1]])
        .filter(|[from, to]| {
            let middle = curve.point_at((from + to) / 2.0);
            curve.point_at(*from).distance(middle) > near
        })
        .collect()
}

/// The curve of `curves` an edge of an area runs along: a chord of an ellipse or a Bézier
/// only has its ends on it.
fn curve_along(edge: &Edge, curves: &[(EntityId, Shape)], near: f64) -> Option<usize> {
    let shape = edge.shape();
    let (a, b) = (edge.start(), edge.end());
    let middle = match shape {
        Shape::Arc { sweep, .. } => shape.point_at(sweep / 2.0),
        _ => (a + b) / 2.0,
    };
    let on = |c: &Shape, p: DVec2| drift_geom::distance(c, p) <= near;
    let free = |c: &Shape| matches!(c, Shape::Ellipse { .. } | Shape::Bezier { .. });
    let both = |c: &Shape| on(c, a) && on(c, b);
    curves
        .iter()
        .position(|(_, c)| !free(c) && both(c) && on(c, middle))
        .or_else(|| curves.iter().position(|(_, c)| free(c) && both(c)))
}

/// The stretches of `curves` a loop of an area runs along, onto `out`.
fn loop_parts(
    lp: &Loop,
    curves: &[(EntityId, Shape)],
    near: f64,
    out: &mut Vec<Part>,
) -> Option<()> {
    use std::f64::consts::TAU;
    let on: Vec<usize> = lp
        .edges
        .iter()
        .map(|e| curve_along(e, curves, near))
        .collect::<Option<_>>()?;
    let n = on.len();
    // Edges one after another along one curve are one stretch: begin where the curve changes.
    let begin = (0..n).find(|&i| on[i] != on[(i + n - 1) % n]);
    let Some(begin) = begin else {
        let (id, shape) = curves[*on.first()?];
        // (All of it: a circle, or a pen curve closed on itself.)
        out.push(Part {
            id,
            shape,
            whole: true,
        });
        return Some(());
    };
    let mut i = 0;
    while i < n {
        let c = on[(begin + i) % n];
        let mut j = i + 1;
        while j < n && on[(begin + j) % n] == c {
            j += 1;
        }
        let (first, last) = (&lp.edges[(begin + i) % n], &lp.edges[(begin + j - 1) % n]);
        let (id, shape) = curves[c];
        let t = |p: DVec2| combine::param_at(&shape, p);
        let (mut a, mut b) = (t(first.start()), t(last.end()));
        if shape.is_closed() {
            // Which way round it goes: the way its first edge does.
            let turn = (t(first.end()) - a + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            let turn = match *first {
                Edge::Arc { sweep, .. } => sweep,
                Edge::Line { .. } => turn,
            };
            if turn < 0.0 {
                (a, b) = (b, a);
            }
            if b <= a {
                b += TAU;
            }
        } else if a > b {
            (a, b) = (b, a);
        }
        let end = match shape {
            Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
            _ => 1.0,
        };
        let whole = !shape.is_closed()
            && shape.point_at(a).distance(shape.point_at(0.0)) <= near
            && shape.point_at(b).distance(shape.point_at(end)) <= near;
        out.push(Part {
            id,
            shape: if whole {
                shape
            } else {
                crate::modify::piece(&shape, a, b)
            },
            whole,
        });
        i = j;
    }
    Some(())
}

/// What a combine replaces, found before anything changes.
struct Replacing {
    /// The shapes, the bottom one first.
    shapes: Vec<Picked>,
    /// The curves that are kept or go: all of the shapes' own.
    curves: BTreeSet<EntityId>,
    /// The bottom shape's look, for what isn't a piece of one of its curves.
    look: EntityId,
    /// The bottom shape's fill, which the result takes.
    fill: Option<(FillId, Fill)>,
    /// Fills of areas among the shapes, each with its area: with no fill of the bottom
    /// shape's own, a part of the result takes the one it is in.
    areas: Vec<(FillId, Fill, Region)>,
    /// Every fill of the shapes: they go (the result's takes the place of one).
    fills: Vec<FillId>,
    paths: Vec<PathId>,
    /// Groups all of whose curves are replaced.
    groups: Vec<GroupId>,
    /// The bottom shape's group, where other things are in it too.
    joins: Option<GroupId>,
    /// Ends of the shapes' own curves that a wall or an offset makes: the result never takes
    /// one.
    made_ends: HashSet<EntityId>,
    /// The bottom shape's edges that are a wall's: its centreline is no line to look like.
    of_walls: HashSet<EntityId>,
    /// The layer for what would go on a locked one, as the bottom shape's edges are there: its
    /// fill's, else the current one, where anything drawn goes. None if both are closed.
    open_layer: Option<LayerId>,
}

impl Replacing {
    fn new(ed: &mut Editor, shapes: Vec<Picked>) -> Result<Self, String> {
        let bottom = shapes.first().ok_or("Pick two or more closed shapes")?;
        let look = bottom
            .parts
            .first()
            .map(|p| p.id)
            .ok_or("Pick two or more closed shapes")?;
        let fill_id = ed.fills_of(&shapes[..1]).into_iter().next().flatten();
        // A curve that bounds a picked area whole, but another fill too (two rooms' wall),
        // stays for that one.
        let mut curves: BTreeSet<EntityId> = BTreeSet::new();
        for s in &shapes {
            curves.extend(s.own());
        }
        let picked: BTreeSet<FillId> = shapes
            .iter()
            .flat_map(|s| s.fill.iter().chain(&s.more_fills).copied())
            .collect();
        let shared: BTreeSet<EntityId> = ed
            .doc
            .fills()
            .filter(|(id, f)| !picked.contains(id) && !ed.outlined_by(f, &curves))
            .flat_map(|(_, f)| f.boundary.iter().copied())
            .collect();
        // (Whose a fill is goes by the shapes as picked, before a shared curve is let go.)
        let whole = WholeCurves::of(&shapes);
        let fills: BTreeSet<FillId> = (ed.doc.fills())
            .filter(|(id, f)| picked.contains(id) || ed.outlined_by(f, &curves))
            .map(|(id, _)| id)
            .collect();
        let mut shapes = shapes;
        let by_curves: BTreeSet<EntityId> = ed.selection.iter().copied().collect();
        for part in shapes.iter_mut().flat_map(|s| &mut s.parts) {
            if shared.contains(&part.id) && !by_curves.contains(&part.id) {
                part.whole = false;
                curves.remove(&part.id);
            }
        }
        if ed
            .doc
            .offsets()
            .any(|(_, o)| o.source.iter().any(|c| curves.contains(c)))
        {
            return Err("An offset follows a picked shape: detach the offset first".into());
        }
        if (ed.doc.sweeps()).any(|(_, s)| s.source.iter().any(|c| curves.contains(c))) {
            return Err("A sweep follows a picked shape: delete the sweep first".into());
        }
        if let Some(why) = ed.array_in_the_way(curves.iter().copied()) {
            return Err(why.into());
        }
        let found = ed.fill_shapes();
        let mut areas = Vec::new();
        for (id, f) in ed.doc.fills().filter(|(id, _)| fills.contains(id)) {
            if whole.holding(ed.outline(f)).next().is_none()
                && let Some(shape) = found.get(&id)
            {
                areas.push((id, f.clone(), shape.region.clone()));
            }
        }
        let locked = |f: &FillId| {
            let layer = ed.doc.fill(*f).and_then(|f| ed.doc.layer(f.layer));
            layer.is_some_and(|l| l.locked)
        };
        if fills.iter().any(locked) {
            return Err(
                "A picked shape's fill is on a locked layer: unlock the layer first".into(),
            );
        }
        let paths = ed
            .doc
            .paths()
            .filter(|(_, p)| p.curves.iter().any(|c| curves.contains(c)))
            .map(|(id, _)| id)
            .collect();
        let open = ed.edit_group();
        let of_bottom = ed.doc.group_of(look);
        let mut groups = Vec::new();
        let mut joins = None;
        for (id, g) in ed.doc.groups().filter(|(id, _)| Some(*id) != open) {
            let mut inside = g.members.iter().map(|m| curves.contains(m));
            if inside.clone().all(|x| x) {
                groups.push(id);
            } else if inside.any(|x| x) && of_bottom == Some(id) {
                joins = Some(id);
            }
        }
        let made_ends = curves
            .iter()
            .filter_map(|c| ed.doc.get(*c)?.kind.ends())
            .flatten()
            .filter(|p| ed.is_made(*p))
            .collect();
        let of_walls = (shapes[0].parts.iter().map(|p| p.id))
            .filter(|c| ed.build_at(*c).is_some())
            .collect();
        let fill = fill_id.and_then(|id| Some((id, ed.doc.fill(id)?.clone())));
        let open_layer = (fill.iter().map(|(_, f)| f.layer))
            .chain([ed.doc.current_layer()])
            .find(|l| ed.doc.layer(*l).is_some_and(|l| l.visible && !l.locked));
        if open_layer.is_none() && shapes[0].parts.iter().any(|p| ed.is_locked(p.id)) {
            return Err(
                "The result would go on a locked layer: unlock it, or make a layer that is shown \
                 and not locked the current one"
                    .into(),
            );
        }
        Ok(Self {
            look,
            fill,
            areas,
            fills: fills.into_iter().collect(),
            paths,
            groups,
            joins,
            made_ends,
            of_walls,
            open_layer,
            curves,
            shapes,
        })
    }

    /// The curve a piece is all of, if it is one of the shapes' own.
    fn kept(&self, piece: &Piece) -> Option<EntityId> {
        let (s, i) = piece.source.filter(|_| piece.whole)?;
        let part = self.shapes.get(s)?.parts.get(i)?;
        (part.whole && self.curves.contains(&part.id)).then_some(part.id)
    }
}

/// The curves and points of a result as they are made.
#[derive(Default)]
struct Making {
    /// Curves and points in use by a ring already: no two rings share any.
    taken: HashSet<EntityId>,
    /// Ends kept curves let go of, each with the point they end at now.
    loose: Vec<(EntityId, EntityId)>,
}

/// A result as put in the drawing.
struct Put {
    curves: Vec<EntityId>,
    fills: Vec<FillId>,
    /// Relations that held together points that are now one: nothing went with them.
    joined: HashSet<ConstraintId>,
    /// How many dimensions became references.
    references: usize,
}

impl Editor {
    fn replace_shapes(
        &mut self,
        op: Op,
        edit: Replacing,
        made: &combine::Combined,
    ) -> Result<Report, String> {
        let before: Vec<(ConstraintId, bool)> = self
            .doc
            .constraints()
            .map(|(id, c)| (id, c.is_dimension()))
            .collect();
        let annotations = self.doc.annotations().count();
        self.doc.begin();
        let result = self.put_result(&edit, made);
        let Put {
            curves,
            fills,
            joined,
            references,
        } = match result {
            Ok(r) => r,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(format!("The shapes can't be combined: {e}"));
            }
        };
        self.out.info = None;
        if !self.commit(label(op)) {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or_else(|| "The result doesn't fit the drawing's relations".into()));
        }
        let gone = |dimension: bool| {
            before
                .iter()
                .filter(|(id, d)| *d == dimension && self.doc.constraint(*id).is_none())
                .filter(|(id, _)| dimension || !joined.contains(id))
                .count()
        };
        let report = Report {
            op,
            shapes: edit.shapes.len(),
            areas: made.areas.len(),
            relations: gone(false),
            dimensions: gone(true),
            annotations: annotations.saturating_sub(self.doc.annotations().count()),
            references,
        };
        self.selection = curves.into_iter().collect();
        self.selected_fills = fills.into_iter().collect();
        self.selected_fills.retain(|f| self.doc.fill(*f).is_some());
        self.selected_region = None;
        self.selected_midpoints.clear();
        self.selected_texts.clear();
        self.set_active(None);
        // (What the edit did to other fills is said after it.)
        let more = self.out.info.take();
        self.out.inform(match more {
            Some(more) => format!("{}. {more}", report.summary()),
            None => report.summary(),
        });
        Ok(report)
    }

    /// Put a result in place of the shapes, inside the open transaction.
    fn put_result(
        &mut self,
        edit: &Replacing,
        made: &combine::Combined,
    ) -> Result<Put, drift_core::DocumentError> {
        for f in &edit.fills {
            self.doc.remove_fill(*f);
        }
        for p in &edit.paths {
            self.doc.remove_path(*p);
        }
        for g in &edit.groups {
            self.doc.remove_group(*g);
        }
        let mut making = Making::default();
        // Each area's rings, the outer one first.
        let mut areas: Vec<Vec<Vec<EntityId>>> = Vec::new();
        for a in &made.areas {
            let rings = std::iter::once(&a.outer)
                .chain(&a.holes)
                .map(|r| self.put_ring(edit, &made.points, r, &mut making))
                .collect::<Result<_, _>>()?;
            areas.push(rings);
        }
        let curves: Vec<EntityId> = areas.iter().flatten().flatten().copied().collect();
        // (Into the group or block being edited before the old ones go: it goes with its last
        // member.)
        if let Some(g) = self.edit_group() {
            self.doc.add_group_members(g, curves.iter().copied())?;
        }
        let gone: Vec<EntityId> = edit
            .curves
            .iter()
            .copied()
            .filter(|c| !making.taken.contains(c))
            .collect();
        let (moved, joined) = self.carry_relations(edit, &making, &curves, &gone);
        self.doc.delete(gone);
        for (p, _) in making.loose {
            self.doc.remove_if_orphaned(p);
        }
        let references = self.settle_moved(moved);
        // Points go with their curves (but one that other curves end at stays on its layer).
        let made_here: HashSet<EntityId> = curves.iter().copied().collect();
        for &c in &curves {
            let Some(e) = self.doc.get(c).copied() else {
                continue;
            };
            for p in e.kind.points() {
                if self.doc.get(p).is_some_and(|x| x.layer != e.layer)
                    && self.doc.users_of(p).all(|u| made_here.contains(&u))
                {
                    self.doc.set_entity_layer(p, e.layer)?;
                }
            }
        }
        let mut fills = Vec::new();
        let mut used: HashSet<FillId> = HashSet::new();
        for (a, rings) in made.areas.iter().zip(&areas) {
            let mut outline = None;
            for ring in rings {
                let path = self.doc.add_path(Path {
                    curves: ring.clone(),
                    closed: true,
                })?;
                outline.get_or_insert(path);
                // Each ring is a figure of its own.
                let figure = self.doc.fresh_figure();
                for c in ring {
                    if self.doc.get(*c).is_some_and(|e| e.kind.ends().is_some()) {
                        self.doc.set_figure(*c, Some(figure));
                    }
                }
            }
            let from = edit.fill.clone().or_else(|| {
                let in_area = |(_, _, r): &&(FillId, Fill, Region)| r.contains(a.inside);
                let (id, fill, _) = edit.areas.iter().find(in_area)?;
                Some((*id, fill.clone()))
            });
            if let (Some((id, mut fill)), Some(ring)) = (from, rings.first()) {
                fill.boundary = ring.clone();
                fill.boundary.sort_unstable();
                fill.boundary.dedup();
                fill.path = outline;
                fill.seed = a.inside;
                fill.divided = false;
                fill.last = None;
                if used.insert(id) {
                    self.doc.insert_fill(id, fill)?;
                    fills.push(id);
                } else {
                    // (One more like it, on its layer and in its place in the stack.)
                    let new = self.doc.add_fill(fill.clone());
                    self.doc.set_fill(new, fill);
                    let of = drift_core::ViewThing::Fill;
                    self.doc.carry_thing(of(id), &[of(new)]);
                    fills.push(new);
                }
            }
        }
        if let Some(g) = edit.joins {
            self.doc.add_group_members(g, curves.iter().copied())?;
        } else if self.edit_group().is_none() {
            // An outline with its holes moves, and is combined again, as one.
            for rings in areas.iter().filter(|r| r.len() > 1) {
                let n = self.doc.groups().count() + 1;
                self.doc.add_group(drift_core::Group {
                    name: format!("Group {n}"),
                    members: rings.iter().flatten().copied().collect(),
                })?;
            }
        }
        Ok(Put {
            curves,
            fills,
            joined,
            references,
        })
    }

    /// Move what is related, measured or noted at a corner's old points onto the point the
    /// result has there, before the old ones go: those kept curves let go of, and those of the
    /// curves `gone` that a Coincident relation holds to one of the result's (as a corner the
    /// curves share stays with the one that is kept). A point some other curve still uses is
    /// left. Returns the relations moved to a point nothing had held theirs to, and those that
    /// went because the points they held together are one.
    fn carry_relations(
        &mut self,
        edit: &Replacing,
        making: &Making,
        curves: &[EntityId],
        gone: &[EntityId],
    ) -> (BTreeSet<ConstraintId>, HashSet<ConstraintId>) {
        // Points held together, as one place.
        let ties: Vec<[EntityId; 2]> = (self.doc.constraints())
            .filter_map(|(_, c)| match *c {
                Constraint::Coincident { a, b } => Some([a, b]),
                _ => None,
            })
            .collect();
        let mut node: HashMap<EntityId, usize> = HashMap::new();
        for p in ties.iter().flatten() {
            let n = node.len();
            node.entry(*p).or_insert(n);
        }
        let mut held = drift_core::polygon::UnionFind::new(node.len());
        for [a, b] in &ties {
            held.join(node[a], node[b]);
        }
        let place: HashMap<EntityId, usize> =
            node.iter().map(|(p, n)| (*p, held.find(*n))).collect();
        let ends = |c: &EntityId| self.doc.get(*c).and_then(|e| e.kind.ends());
        let result: HashSet<EntityId> = curves.iter().filter_map(ends).flatten().collect();
        // The result's point at each place.
        let mut at: HashMap<usize, EntityId> = HashMap::new();
        let ours = curves.iter().filter_map(ends).flatten().map(|p| (p, p));
        for (old, new) in ours.chain(making.loose.iter().copied()) {
            if let Some(k) = place.get(&old) {
                at.entry(*k).or_insert(new);
            }
        }
        let mut moves: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for (old, new) in &making.loose {
            moves.entry(*old).or_insert(*new);
        }
        for old in gone.iter().filter_map(ends).flatten() {
            if let Some(new) = place.get(&old).and_then(|k| at.get(k)) {
                moves.entry(old).or_insert(*new);
            }
        }
        moves.retain(|old, _| !result.contains(old) && !edit.made_ends.contains(old));
        if moves.is_empty() {
            return Default::default();
        }
        // (Everything found at once: asking point by point looks through the whole drawing
        // for each.)
        let going: HashSet<EntityId> = gone.iter().copied().collect();
        let mut users: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for (id, e) in self.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            for p in e.kind.points().filter(|p| moves.contains_key(p)) {
                users.entry(p).or_default().push(id);
            }
        }
        moves.retain(|old, _| (users.get(old)).is_none_or(|u| u.iter().all(|c| going.contains(c))));
        let mut moved = BTreeSet::new();
        let before: Vec<ConstraintId> = self.doc.constraints().map(|(id, _)| id).collect();
        for (id, c) in self.doc.constraints() {
            let loosely = |p: EntityId| {
                moves.get(&p).is_some_and(|new| {
                    let (a, b) = (place.get(&p), place.get(new));
                    a.is_none() || a != b
                })
            };
            if c.entities().any(loosely) {
                moved.insert(id);
            }
        }
        for (old, new) in moves {
            // (The curves going end there meanwhile: merging finds none at the old point, so
            // it chains no other curve's figure to theirs.)
            for c in users.get(&old).into_iter().flatten() {
                if let Some(mut kind) = self.doc.get(*c).map(|e| e.kind) {
                    kind.replace_point(old, new);
                    let _ = self.doc.set_entity_kind_exact(*c, kind);
                }
            }
            // (Where it can't be merged it stays as it was, and goes if nothing names it.)
            let _ = self.doc.merge_points(old, new);
        }
        let joined = (before.into_iter())
            .filter(|id| self.doc.constraint(*id).is_none())
            .collect();
        (moved, joined)
    }

    /// Of the relations `moved` onto points of the result, make a dimension the rest already
    /// imply a reference, and take off any other they do, so the drawing isn't over-defined.
    /// How many dimensions became references.
    fn settle_moved(&mut self, moved: BTreeSet<ConstraintId>) -> usize {
        let moved: Vec<(ConstraintId, Constraint)> = moved
            .into_iter()
            .filter(|id| !self.doc.is_driven(*id))
            .filter_map(|id| Some((id, *self.doc.constraint(id)?)))
            .collect();
        if moved.is_empty() {
            return 0;
        }
        let lowering = self.lowering();
        let seeds: Vec<EntityId> = moved.iter().flat_map(|(_, c)| c.entities()).collect();
        let scope = drift_solver::connected_with(&self.doc, seeds, lowering.as_deref());
        let options = drift_solver::SolveOptions {
            analyze: true,
            scope: Some(Rc::new(scope)),
            lowering,
            ..Default::default()
        };
        let solved = |doc: &drift_core::Document| drift_solver::solve(&mut doc.clone(), &options);
        let implied = |r: &drift_solver::SolveReport, base: usize, id: &ConstraintId| {
            r.dependent_equations > base || r.redundant.contains(id) || r.conflicts.contains(id)
        };
        let mut trial = self.doc.clone();
        for (id, _) in &moved {
            trial.remove_constraint(*id);
        }
        let base = solved(&trial).dependent_equations;
        // Usually all of them say something new.
        let all = solved(&self.doc);
        if !moved.iter().any(|(id, _)| implied(&all, base, id)) {
            return 0;
        }
        let mut references = 0;
        for (id, c) in moved {
            let put = trial.insert_constraint(id, c).is_ok();
            if put && !implied(&solved(&trial), base, &id) {
                continue;
            }
            trial.remove_constraint(id);
            if c.is_dimension() {
                self.doc.set_expression(id, None);
                if self.doc.set_driven(id, true).is_ok() {
                    references += 1;
                    continue;
                }
            }
            self.doc.remove_constraint(id);
        }
        references
    }

    /// Put a ring of the result: the curves it keeps whole as they are, joined at points of
    /// the ring's own, and new ones for the rest. Returns its curves in order round it.
    fn put_ring(
        &mut self,
        edit: &Replacing,
        points: &[DVec2],
        ring: &Ring,
        making: &mut Making,
    ) -> Result<Vec<EntityId>, drift_core::DocumentError> {
        let kept: Vec<Option<(EntityId, Entity)>> = ring
            .pieces
            .iter()
            .map(|p| {
                let id = edit.kept(p).filter(|c| making.taken.insert(*c))?;
                Some((id, *self.doc.get(id)?))
            })
            .collect();
        // A piece's points from its shape's start to its end.
        let ends_of = |p: &Piece| {
            if p.reversed {
                [p.to, p.from]
            } else {
                [p.from, p.to]
            }
        };
        // Each point round the ring is an end a kept curve has there, the bottom shape's
        // before another's; else a new one.
        let mut at: HashMap<usize, EntityId> = HashMap::new();
        for of_bottom in [true, false] {
            for (piece, kept) in ring.pieces.iter().zip(&kept) {
                if (piece.operand == 0) != of_bottom || piece.from == piece.to {
                    continue;
                }
                let ends = kept.and_then(|(_, e)| e.kind.ends());
                for (v, p) in ends_of(piece).into_iter().zip(ends.into_iter().flatten()) {
                    if !at.contains_key(&v)
                        && !edit.made_ends.contains(&p)
                        && making.taken.insert(p)
                    {
                        at.insert(v, p);
                    }
                }
            }
        }
        let mut out = Vec::with_capacity(ring.pieces.len());
        for (piece, kept) in ring.pieces.iter().zip(kept) {
            // The look of the curve it is a piece of, if the bottom shape's; else of that
            // shape's first.
            let look = match piece.source {
                Some((0, i)) => edit.shapes[0].parts[i].id,
                _ => edit.look,
            };
            if piece.from == piece.to {
                let id = match kept {
                    Some((id, _)) => id,
                    None => self.put_closed(&piece.shape)?,
                };
                self.put_look(edit, look, id)?;
                out.push(id);
                continue;
            }
            let ends = ends_of(piece)
                .map(|v| *at.entry(v).or_insert_with(|| self.doc.add_point(points[v])));
            let id = match kept {
                Some((id, e)) => {
                    let mut kind = e.kind;
                    if let Some(old) = e.kind.ends() {
                        for (from, to) in old.into_iter().zip(ends) {
                            if from != to {
                                kind.replace_point(from, to);
                                making.loose.push((from, to));
                            }
                        }
                    }
                    if kind != e.kind {
                        self.doc.set_entity_kind(id, kind)?;
                    }
                    id
                }
                None => self.put_curve(&piece.shape, ends)?,
            };
            self.put_look(edit, look, id)?;
            out.push(id);
        }
        Ok(out)
    }

    /// Give a curve of the result the look of `from`: drawn solid where that is a wall's
    /// centreline, and on an open layer (at the top of it) where that is on a locked one.
    fn put_look(
        &mut self,
        edit: &Replacing,
        from: EntityId,
        to: EntityId,
    ) -> Result<(), drift_core::DocumentError> {
        self.doc.copy_look(from, to);
        // (And each view has it as it has that: a curve kept from another shape too.)
        if self.doc.contains(from) {
            let of = self.doc.thing_of(&self.wall_owners(), from);
            self.doc.match_thing(of, drift_core::ViewThing::Curve(to));
        }
        if let Some(open) = edit.open_layer.filter(|_| self.is_locked(from)) {
            self.doc.set_entity_layer(to, open)?;
            self.doc.set_order(to, None)?;
        }
        if edit.of_walls.contains(&from) {
            self.doc.set_style(to, LineKind::Solid);
        }
        Ok(())
    }

    /// A new curve along `shape` between two points.
    fn put_curve(
        &mut self,
        shape: &Shape,
        [a, b]: [EntityId; 2],
    ) -> Result<EntityId, drift_core::DocumentError> {
        let doc = &mut self.doc;
        match *shape {
            Shape::Arc { center, .. } => {
                let c = doc.add_point(center);
                doc.add_arc(c, a, b)
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                ..
            } => {
                let [c, m, n] = [center, center + major, minor_end(center, major, minor)]
                    .map(|p| doc.add_point(p));
                doc.add_ellipse_arc(c, m, n, a, b)
            }
            Shape::Bezier { p } => {
                let (c1, c2) = (doc.add_point(p[1]), doc.add_point(p[2]));
                doc.add_bezier(a, c1, c2, b)
            }
            _ => doc.add_line(a, b),
        }
    }

    /// A new curve that is closed on its own.
    fn put_closed(&mut self, shape: &Shape) -> Result<EntityId, drift_core::DocumentError> {
        match *shape {
            Shape::Circle { center, radius } => {
                let c = self.doc.add_point(center);
                self.doc.add_circle(c, radius)
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                ..
            } => {
                let [c, m, n] = [center, center + major, minor_end(center, major, minor)]
                    .map(|p| self.doc.add_point(p));
                self.doc.add_ellipse(c, m, n)
            }
            // (A pen curve that ends where it starts has two end points there.)
            _ => {
                let ends = [0.0, 1.0].map(|t| self.doc.add_point(shape.point_at(t)));
                self.put_curve(shape, ends)
            }
        }
    }
}

/// The end of an ellipse's other semi-axis.
fn minor_end(center: DVec2, major: DVec2, minor: f64) -> DVec2 {
    center + major.perp().normalize_or_zero() * minor
}

#[cfg(test)]
mod tests;
