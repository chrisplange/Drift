//! "Why won't this move?" (#513): which relations, dimensions and fixes hold a point or curve,
//! and which one, taken away alone, would let it move the way it was tried.
//!
//! A read-only query. It never changes the drawing: it builds the solver's system for the
//! item's connected part again with some relations left out, and asks the null space of the
//! linearised relations whether the item can move. Rebuilding (rather than dropping rows from
//! one system) is what lets relations the system folds into its unknowns count as holders too:
//! coincidents, horizontals and verticals merge parameters, and fixes pin them, so they are no
//! rows of their own.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use drift_core::{ConstraintId, DVec2, Document, EntityId};

use crate::lowering::{Lowered, Lowering};
use crate::system::System;
use crate::{Param, null_basis};

/// What holds an item, for the way it was tried.
#[derive(Clone, Debug, PartialEq)]
pub enum Hold {
    /// Nothing holds it that way: it can move.
    Free,
    /// It can't move that way.
    Held(Holders),
    /// Its part of the sketch is too large to analyse (the dense analysis cap of
    /// [`crate::free_directions_with`]), or has too many relations to try taking each away.
    TooLarge,
    /// It is made from other geometry (a wall's faces, an offset's pieces): never moved by
    /// itself, it follows what it is made from.
    Generated,
}

/// The relations, dimensions and fixes holding an item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holders {
    /// Relations and dimensions that hold it on their own (with what is locked), none of
    /// which can be left out: not always the fewest that would, but the nearest the item are
    /// kept over farther ones. Nearest the item first.
    pub holders: Vec<ConstraintId>,
    /// Those of `holders` whose removal alone would let it move that way, nearest first.
    /// Empty when no single removal would.
    pub releases: Vec<ConstraintId>,
    /// Geometry on a locked layer that holds it: the item's own, or geometry the holders tie
    /// it to.
    pub locked: Vec<EntityId>,
    /// Constants (guides) that hold it, the same way.
    pub constants: Vec<EntityId>,
    /// Asked with no direction: it is held some ways but can still move one way (slide).
    pub slides: bool,
}

/// Relations of one part more than this aren't each tried: the answer would take too long.
const CANDIDATE_LIMIT: usize = 200;

/// The most work one question may take, counted as tries × unknowns³ (each try ranks the
/// part again, densely). A rigid strip of 140 unknowns, every relation holding it, is about a
/// quarter of this, and answers in about 0.1 s (`perf_why_held_on_a_rigid_strip`). More, and
/// the part is too large to explain while the pointer waits.
const WORK_LIMIT: f64 = 3e9;

/// Why the item made of `points` (a point, or a curve's defining points, moving as one) won't
/// move along `direction`, or, with no direction, in every direction. Relations are read
/// through `lowering` where one is given.
pub fn why_held(
    doc: &Document,
    lowering: Option<&Lowering>,
    points: &[EntityId],
    direction: Option<DVec2>,
) -> Hold {
    let mut points: Vec<EntityId> = points
        .iter()
        .copied()
        .filter(|p| doc.get(*p).is_some_and(|e| e.kind.is_point()))
        .collect();
    points.sort_unstable();
    points.dedup();
    if points.is_empty() {
        return Hold::Free;
    }
    // (Never unknowns of the solver: nothing to ask its relations about. Only when all of it
    // is: a curve of one's own drawn from a wall's corner shares that corner, pinned, and its
    // own end answers for it.)
    let generated = doc.generated_entities();
    if points.iter().all(|p| generated.contains(p)) {
        return Hold::Generated;
    }
    let motions: Vec<DVec2> = match direction.and_then(DVec2::try_normalize) {
        Some(d) => vec![d],
        None => vec![DVec2::X, DVec2::Y],
    };
    let scope = crate::connected_with(doc, points.iter().copied(), lowering);
    let all: Vec<(Option<ConstraintId>, Lowered)> = crate::lowering::relations(doc, lowering)
        .into_iter()
        .filter(|(_, l)| l.entities().iter().any(|e| scope.contains(e)))
        .collect();
    let query = Query {
        doc,
        lowering,
        scope: &scope,
        points: &points,
        motions: &motions,
        work: std::cell::Cell::new(0.0),
    };
    let Some((base, unknowns)) = query.rank(&all) else {
        return Hold::TooLarge;
    };
    if base == motions.len() {
        return Hold::Free;
    }
    let distance = distances(doc, &scope, &points, &all);
    let mut candidates: Vec<ConstraintId> = all.iter().filter_map(|(id, _)| *id).collect();
    candidates.sort_unstable();
    candidates.dedup();
    // (At most each taken away once, then each holder alone. Taking away merges can make
    // later tries larger: `rank` counts what each really costs too.)
    let tries = 2.0 * candidates.len() as f64;
    if candidates.len() > CANDIDATE_LIMIT || tries * (unknowns as f64).powi(3) > WORK_LIMIT {
        return Hold::TooLarge;
    }
    let far = |id: &ConstraintId| distance.get(id).copied().unwrap_or(usize::MAX);
    // Nearest first, and among equals the oldest first.
    candidates.sort_by_key(|id| (far(id), *id));
    let without = |left_out: &HashSet<ConstraintId>| -> Vec<(Option<ConstraintId>, Lowered)> {
        all.iter()
            .filter(|(id, _)| id.is_none_or(|id| !left_out.contains(&id)))
            .copied()
            .collect()
    };
    // Take away the farthest first, keeping each that is needed to hold it: what is left
    // holds it on its own, and none of it can go.
    let mut left_out: HashSet<ConstraintId> = HashSet::new();
    for &id in candidates.iter().rev() {
        left_out.insert(id);
        match query.rank(&without(&left_out)) {
            Some((r, _)) if r <= base => {}
            Some(_) => {
                left_out.remove(&id);
            }
            None => return Hold::TooLarge,
        }
    }
    let holders: Vec<ConstraintId> = candidates
        .iter()
        .copied()
        .filter(|id| !left_out.contains(id))
        .collect();
    // A relation whose removal alone frees it is in every set that holds it, so in this one.
    let mut releases = Vec::new();
    for &id in &holders {
        match query.rank(&without(&HashSet::from([id]))) {
            Some((r, _)) if r > base => releases.push(id),
            Some(_) => {}
            None => return Hold::TooLarge,
        }
    }
    // Held geometry among the item and what its holders relate.
    let held = doc.held_entities_in(&scope);
    let constant = doc.constants_in(&scope);
    let mut tied: HashSet<EntityId> = points.iter().copied().collect();
    for (id, l) in &all {
        if id.is_some_and(|id| holders.contains(&id)) {
            for e in l.entities() {
                tied.insert(e);
                if let Some(entity) = doc.get(e) {
                    tied.extend(entity.kind.points());
                }
            }
        }
    }
    let mut tied: Vec<EntityId> = tied.into_iter().filter(|e| held.contains(e)).collect();
    tied.sort_unstable();
    let (constants, locked) = tied.into_iter().partition(|e| constant.contains(e));
    Hold::Held(Holders {
        holders,
        releases,
        locked,
        constants,
        slides: base > 0,
    })
}

/// One item and the motions tried for it, in one part of the drawing.
struct Query<'a> {
    doc: &'a Document,
    lowering: Option<&'a Lowering>,
    scope: &'a HashSet<EntityId>,
    points: &'a [EntityId],
    motions: &'a [DVec2],
    /// The work done so far, as unknowns³ summed over the tries (see [`WORK_LIMIT`]).
    work: std::cell::Cell<f64>,
}

impl Query<'_> {
    /// How many of the motions (independently) the item can make with `relations` alone, and
    /// how many unknowns the part has; None when it is too large to analyse, or the question
    /// has taken all the work it may.
    fn rank(&self, relations: &[(Option<ConstraintId>, Lowered)]) -> Option<(usize, usize)> {
        let sys = System::build_in(
            self.doc,
            &[],
            &[],
            Some(self.scope),
            &HashMap::new(),
            self.lowering,
            Some(relations),
            None,
        );
        let (basis, skipped) = null_basis(&sys);
        let group = |p: Param| sys.param_index.get(&p).map(|&i| sys.group_of[i]);
        // Each motion as group → component (points merged into one group add up).
        let mut vectors: Vec<BTreeMap<usize, f64>> = Vec::new();
        for d in self.motions {
            let mut v: BTreeMap<usize, f64> = BTreeMap::new();
            for &p in self.points {
                for (param, c) in [(Param::X(p), d.x), (Param::Y(p), d.y)] {
                    if c == 0.0 {
                        continue;
                    }
                    // (A coordinate the system doesn't have is pinned: a generated corner
                    // some curve was drawn from.)
                    let Some(g) = group(param) else { continue };
                    if skipped.contains(&g) {
                        return None;
                    }
                    *v.entry(g).or_insert(0.0) += c;
                }
            }
            vectors.push(v);
        }
        // The Gram matrix of the motions projected on the basis (each vector normalised): its
        // rank is how many independent ways of those the item can move.
        let k = vectors.len();
        let norms: Vec<f64> = vectors
            .iter()
            .map(|v| v.values().map(|x| x * x).sum::<f64>().sqrt())
            .collect();
        let mut gram = [[0.0f64; 2]; 2];
        for b in &basis {
            let norm = b.values().map(|x| x * x).sum::<f64>().sqrt();
            if norm == 0.0 {
                continue;
            }
            let a: Vec<f64> = vectors
                .iter()
                .zip(&norms)
                .map(|(v, n)| {
                    if *n == 0.0 {
                        return 0.0;
                    }
                    v.iter()
                        .map(|(g, x)| x * b.get(g).copied().unwrap_or(0.0))
                        .sum::<f64>()
                        / (n * norm)
                })
                .collect();
            for i in 0..k {
                for j in 0..k {
                    gram[i][j] += a[i] * a[j];
                }
            }
        }
        let unknowns = sys.groups.iter().filter(|g| !g.fixed).count();
        self.work.set(self.work.get() + (unknowns as f64).powi(3));
        if self.work.get() > WORK_LIMIT {
            return None;
        }
        let rank = match k {
            1 => usize::from(gram[0][0] > FREE),
            _ => {
                let (a, b, c) = (gram[0][0], gram[0][1], gram[1][1]);
                let trace = a + c;
                if trace <= FREE {
                    0
                } else {
                    let disc = (((a - c) / 2.0).powi(2) + b * b).sqrt();
                    let (l1, l2) = (trace / 2.0 + disc, trace / 2.0 - disc);
                    if l2 > 1e-6 * l1 { 2 } else { 1 }
                }
            }
        };
        Some((rank, unknowns))
    }
}

/// Below this (a squared cosine summed over the null space) a motion counts as impossible, as
/// in [`crate::free_directions_with`].
const FREE: f64 = 1e-12;

/// How far each relation is from the item: the fewest steps (from a curve to its points, from
/// any of a relation's entities to the others) from one of `points` to one of its entities.
fn distances(
    doc: &Document,
    scope: &HashSet<EntityId>,
    points: &[EntityId],
    relations: &[(Option<ConstraintId>, Lowered)],
) -> HashMap<ConstraintId, usize> {
    let mut next: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
    let mut link = |a: EntityId, b: EntityId| {
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    };
    for &id in scope {
        if let Some(e) = doc.get(id) {
            for p in e.kind.points() {
                link(id, p);
            }
        }
    }
    for (_, l) in relations {
        let entities = l.entities();
        for (i, &a) in entities.iter().enumerate() {
            for &b in &entities[i + 1..] {
                link(a, b);
            }
        }
    }
    let mut steps: HashMap<EntityId, usize> = points.iter().map(|p| (*p, 0)).collect();
    let mut queue: VecDeque<EntityId> = points.iter().copied().collect();
    while let Some(at) = queue.pop_front() {
        let d = steps[&at];
        for &n in next.get(&at).map(Vec::as_slice).unwrap_or(&[]) {
            if let std::collections::hash_map::Entry::Vacant(slot) = steps.entry(n) {
                slot.insert(d + 1);
                queue.push_back(n);
            }
        }
    }
    let mut out: HashMap<ConstraintId, usize> = HashMap::new();
    for (id, l) in relations {
        let Some(id) = id else { continue };
        let d = l
            .entities()
            .iter()
            .filter_map(|e| steps.get(e).copied())
            .min()
            .unwrap_or(usize::MAX);
        let slot = out.entry(*id).or_insert(usize::MAX);
        *slot = (*slot).min(d);
    }
    out
}
