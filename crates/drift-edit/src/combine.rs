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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::{
    Bounds, ConstraintId, DVec2, Entity, EntityId, Fill, FillId, GroupId, LineKind, Path, PathId,
    Shape, tolerance,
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
            [] => return text,
            [one] => one.clone(),
            [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        };
        text += &format!("; dropped {list} on replaced curves");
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
    whole: bool,
}

/// A picked closed shape.
#[derive(Clone, Debug)]
struct Picked {
    parts: Vec<Part>,
    /// The area fill it was picked by.
    fill: Option<FillId>,
    /// Curves it was picked by that are not whole parts of it, but bound nothing except it
    /// and the shapes beside it: they are replaced with it.
    spent: Vec<EntityId>,
}

impl Picked {
    /// The curves that are all its own.
    fn whole(&self) -> BTreeSet<EntityId> {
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

/// The parameter at a curve's end (see [`Shape::point_at`]).
fn end_of(shape: &Shape) -> f64 {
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
    /// be.
    pub fn can_combine(&mut self) -> Result<(), NoCombine> {
        self.shapes_to_combine().map(|_| ())
    }

    /// Combine the picked closed shapes, as one undo step: the result is picked, and what was
    /// done comes back (the outbox says it too). When refused nothing changes and the reason
    /// comes back.
    pub fn combine_shapes(&mut self, op: Op) -> Result<Report, String> {
        let shapes = self.shapes_to_combine().map_err(NoCombine::reason)?;
        let shapes = self.bottom_first(shapes);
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
                Op::Subtract => {
                    "Nothing would be left: the others cover the bottom shape. To cut the other \
                     way, send the shape to keep to the back first"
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
        let walls: HashSet<_> = picked
            .iter()
            .filter_map(|c| self.build_at(*c).map(BuildHit::wall))
            .collect();
        let offsets: HashSet<_> = picked.iter().filter_map(|c| self.offset_of(*c)).collect();
        let own: Vec<EntityId> = picked
            .iter()
            .copied()
            .filter(|c| self.build_at(*c).is_none() && self.offset_of(*c).is_none())
            .collect();
        let (mut shapes, left) = self.closed_shapes_among(&own);
        let (made, stray) = self.areas_among(&mut shapes, left);
        let areas = self.picked_areas(&mut shapes, made);
        self.join_groups(&mut shapes, areas.len());
        shapes.extend(areas);
        let others = walls.len() + offsets.len() + self.selected_instances.len();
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
        let ids: Vec<EntityId> = shapes
            .iter()
            .flat_map(|s| s.parts.iter().map(|p| p.id).chain(s.spent.iter().copied()))
            .collect();
        if ids.iter().any(|c| self.is_locked(*c)) {
            return Err(refused(
                "A picked shape is on a locked layer: unlock the layer first",
            ));
        }
        if ids.iter().any(|c| self.doc.is_constant(*c)) {
            return Err(refused("A guide can't be combined"));
        }
        self.refuse_outside(&ids)
            .map_err(|e| NoCombine::Refused(e.to_string()))?;
        Ok(shapes)
    }

    /// The shapes in the order they draw in, the bottom one first: each by its group in the
    /// stack (its own fill's, if it has one), then those that only draw with a fill round them
    /// after that fill's own, then by their place in the group.
    fn bottom_first(&mut self, shapes: Vec<Picked>) -> Vec<Picked> {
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
        let mut ranked: Vec<((usize, bool, usize), Picked)> = shapes
            .into_iter()
            .map(|s| {
                let fill = s.fill.or_else(|| self.fill_of(&s.whole()));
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
        ranked.into_iter().map(|(_, s)| s).collect()
    }

    /// The fill whose outline is among `curves`: the largest, if holes are filled too.
    fn fill_of(&mut self, curves: &BTreeSet<EntityId>) -> Option<FillId> {
        let shapes = self.fill_shapes();
        self.doc
            .fills()
            .filter(|(_, f)| self.outlined_by(f, curves))
            .map(|(id, _)| (id, shapes.get(&id).map_or(0.0, |s| s.region.area)))
            .max_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(id, _)| id)
    }

    /// Whether every curve of a fill's outline is among `curves`.
    fn outlined_by(&self, fill: &Fill, curves: &BTreeSet<EntityId>) -> bool {
        let outline = match fill.path.and_then(|p| self.doc.path(p)) {
            Some(p) => &p.curves,
            None => &fill.boundary,
        };
        !outline.is_empty() && outline.iter().all(|c| curves.contains(c))
    }

    fn whole_part(&self, id: EntityId) -> Option<Part> {
        Some(Part {
            id,
            shape: self.doc.shape(id)?,
            whole: true,
        })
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
                fill: None,
                spent: Vec::new(),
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
                    fill: None,
                    spent: Vec::new(),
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
        let open = self.edit_group();
        let group_of = |s: &Picked| -> Option<GroupId> {
            let g = self.doc.group_of(s.parts.first()?.id)?;
            (Some(g) != open && s.parts.iter().all(|p| self.doc.group_of(p.id) == Some(g)))
                .then_some(g)
        };
        if self.doc.groups().next().is_none() {
            return;
        }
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
    /// shape picked by its fill alone joins `shapes`.
    fn picked_areas(&mut self, shapes: &mut Vec<Picked>, made: Vec<Picked>) -> Vec<Picked> {
        let by_curves = made.len();
        let used: BTreeSet<EntityId> = made.iter().flat_map(Picked::own).collect();
        let outlines: Vec<Shape> = (made.iter())
            .flat_map(|a| a.parts.iter().map(|p| p.shape))
            .collect();
        let near = meeting(&outlines);
        let mut areas = made;
        // (An area its curves are picked for too is one area, with its fill.)
        let mut add = |area: Picked| {
            let known = (areas[..by_curves].iter_mut()).find(|a| a.same_outline(&area, near));
            match known {
                Some(a) => a.fill = a.fill.or(area.fill),
                None => areas.push(area),
            }
        };
        let fills: Vec<FillId> = self.selected_fills.iter().copied().collect();
        let found = if fills.is_empty() {
            Default::default()
        } else {
            self.fill_shapes()
        };
        let poches = self.wall_owners();
        for id in fills.into_iter().filter(|f| !poches.fills.contains_key(f)) {
            let Some(fill) = self.doc.fill(id) else {
                continue;
            };
            if let Some(path) = fill.path.and_then(|p| self.doc.path(p)) {
                let curves: BTreeSet<EntityId> = path.curves.iter().copied().collect();
                if path.closed
                    && used.is_disjoint(&curves)
                    && !shapes.iter().any(|s| !s.whole().is_disjoint(&curves))
                {
                    shapes.push(Picked {
                        parts: curves.iter().filter_map(|c| self.whole_part(*c)).collect(),
                        fill: None,
                        spent: Vec::new(),
                    });
                }
            } else if let Some(shape) = found.get(&id).filter(|s| !s.lost)
                && let Some(parts) = self.area_parts(&shape.region, &shape.curves)
            {
                add(Picked {
                    parts,
                    fill: Some(id),
                    spent: Vec::new(),
                });
            }
        }
        if self.selected_region.is_some()
            && let Some(region) = self.region()
        {
            let curves = self.region_curves(&region);
            if let Some(parts) = self.area_parts(&region, &curves) {
                add(Picked {
                    parts,
                    fill: None,
                    spent: Vec::new(),
                });
            }
        }
        // (An area whose outline is picked too is the shape its curves make.)
        let mut known: BTreeSet<BTreeSet<EntityId>> = shapes.iter().map(Picked::whole).collect();
        areas.retain(|a| {
            let whole = a.whole();
            let all_whole = a.parts.iter().all(|p| p.whole);
            let new = !(all_whole && known.contains(&whole));
            known.insert(whole);
            new
        });
        areas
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
    let end = end_of(curve);
    let on = |s: &Shape, p: DVec2| drift_geom::distance(s, p) <= near;
    let mut stops = vec![0.0, end];
    for s in parts {
        let ends = [s.point_at(0.0), s.point_at(end_of(s))];
        stops.extend(
            (ends.into_iter())
                .filter(|p| on(curve, *p))
                .map(|p| combine::param_at(curve, p)),
        );
    }
    stops.sort_by(f64::total_cmp);
    stops
        .windows(2)
        .map(|w| (curve.point_at(w[0]), curve.point_at((w[0] + w[1]) / 2.0)))
        .all(|(from, p)| from.distance(p) <= near || parts.iter().any(|s| on(s, p)))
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
}

impl Replacing {
    fn new(ed: &mut Editor, shapes: Vec<Picked>) -> Result<Self, String> {
        let bottom = shapes.first().ok_or("Pick two or more closed shapes")?;
        let look = bottom
            .parts
            .first()
            .map(|p| p.id)
            .ok_or("Pick two or more closed shapes")?;
        let fill_id = bottom.fill.or_else(|| ed.fill_of(&bottom.whole()));
        // A curve that bounds a picked area whole, but another fill too (two rooms' wall),
        // stays for that one.
        let mut curves: BTreeSet<EntityId> = BTreeSet::new();
        for s in &shapes {
            curves.extend(s.own());
        }
        let picked: BTreeSet<FillId> = shapes.iter().filter_map(|s| s.fill).collect();
        let shared: BTreeSet<EntityId> = ed
            .doc
            .fills()
            .filter(|(id, f)| !picked.contains(id) && !ed.outlined_by(f, &curves))
            .flat_map(|(_, f)| f.boundary.iter().copied())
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
        let found = ed.fill_shapes();
        let mut fills: BTreeSet<FillId> = picked;
        let mut areas = Vec::new();
        for (id, f) in ed.doc.fills() {
            if !fills.contains(&id) && !ed.outlined_by(f, &curves) {
                continue;
            }
            fills.insert(id);
            if !shapes.iter().any(|s| ed.outlined_by(f, &s.whole()))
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
        Ok(Self {
            look,
            fill: fill_id.and_then(|id| Some((id, ed.doc.fill(id)?.clone()))),
            areas,
            fills: fills.into_iter().collect(),
            paths,
            groups,
            joins,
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
    /// Ends curves let go of.
    loose: Vec<EntityId>,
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
        let (curves, fills) = match result {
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
                .count()
        };
        let report = Report {
            op,
            shapes: edit.shapes.len(),
            areas: made.areas.len(),
            relations: gone(false),
            dimensions: gone(true),
            annotations: annotations.saturating_sub(self.doc.annotations().count()),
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

    /// Put a result in place of the shapes, inside the open transaction. Returns its curves
    /// and fills.
    fn put_result(
        &mut self,
        edit: &Replacing,
        made: &combine::Combined,
    ) -> Result<(Vec<EntityId>, Vec<FillId>), drift_core::DocumentError> {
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
        self.doc.delete(gone);
        for p in making.loose {
            self.doc.remove_if_orphaned(p);
        }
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
        Ok((curves, fills))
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
                    if !at.contains_key(&v) && making.taken.insert(p) {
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
                self.doc.copy_look(look, id);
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
                                making.loose.push(from);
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
            self.doc.copy_look(look, id);
            out.push(id);
        }
        Ok(out)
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
