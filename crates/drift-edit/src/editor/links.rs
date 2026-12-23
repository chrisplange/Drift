//! Linked views following an edit (docs/linked-views-design.md §5.2, §5.3).
//!
//! What is drawn on a view's guides, a *target*, is solved after they have moved, never
//! before: solved against guides still where they were, it could refuse an edit it can follow,
//! or lose its shape. So a drawing with links is solved in order. The rest of it comes first
//! ([`Editor::solve_commit`]), with the targets whose guides stay; then, as the edit is
//! committed ([`Editor::follow_links`]), view after view, the guides move and what is drawn on
//! them follows.
//!
//! A target that can't follow keeps the shape it had, and its relations go unmet: the edit of
//! what it follows stands. An edit that would make a view follow itself is refused
//! ([`Editor::makes_a_tie`]).

use drift_core::{LinkId, LinkSource, LinkedViewId};
use drift_geom::links::{
    Broken, Names, in_place, is_blocked, regenerate_with, source_roots, wanted,
};

use super::*;

/// What a relation, dimension or join is refused with when it would make a view follow what is
/// drawn on its own guides.
pub(crate) const TIES_PLAN: &str = "This would tie the plan to guides that come from it";

type Scope = std::rc::Rc<HashSet<EntityId>>;

/// How far each guide that moved did.
type Shifts = HashMap<LinkId, DVec2>;

/// What is drawn on some guides: a part of the drawing nothing but them joins to the rest.
struct Target {
    own: HashSet<EntityId>,
    /// `own`, with the guides and whatever else holds it: what is solved.
    scope: Scope,
    guides: Vec<LinkId>,
    /// It is solved once the views of this level have moved their guides (0: it is on none that
    /// move).
    level: usize,
}

/// The drawing's links in the order they follow in.
pub(crate) struct LinkOrder {
    /// The drawing but for the targets.
    plan: Scope,
    targets: Vec<Target>,
    target_of: HashMap<EntityId, usize>,
    /// The links that follow together, level by level: those of a level follow the plan, or
    /// targets of the levels before it.
    levels: Vec<BTreeSet<LinkId>>,
    /// The views that can't follow: each follows itself, or one that does.
    tied: BTreeSet<LinkedViewId>,
    /// Of those, the ones that follow themselves.
    circular: BTreeSet<LinkedViewId>,
}

/// How the drawing's links stand, as of the last [`sync`](Editor::sync).
#[derive(Clone, Default)]
pub(crate) struct LinkState {
    revision: Option<u64>,
    broken: BTreeMap<LinkId, Broken>,
    circular: BTreeSet<LinkedViewId>,
}

/// What following did.
#[derive(Default)]
pub(crate) struct Followed {
    /// Guides that moved or were made.
    pub guides: usize,
    /// Targets that couldn't follow their guides and kept their shape.
    pub held: usize,
    /// A target the edit itself left impossible, no guide of it having moved.
    pub refused: bool,
    pub changed: bool,
}

/// Which targets to solve.
struct Solved {
    report: SolveReport,
    /// Those that didn't meet their relations, put back as they were.
    failed: Vec<(usize, SolveReport)>,
}

impl Editor {
    /// The links in order, kept while the drawing's make-up is the same.
    fn link_order(&self) -> std::rc::Rc<LinkOrder> {
        let at = self.doc.make_up();
        if let Some((made, order)) = &*self.link_order.borrow()
            && *made == at
        {
            return order.clone();
        }
        let order = std::rc::Rc::new(self.order_links());
        *self.link_order.borrow_mut() = Some((at, order.clone()));
        order
    }

    /// The names links' sources go by, kept likewise.
    fn link_names(&self) -> std::rc::Rc<Names> {
        let at = self.doc.make_up();
        if let Some((made, names)) = &*self.link_names.borrow()
            && *made == at
        {
            return names.clone();
        }
        let names = std::rc::Rc::new(Names::of(&self.doc));
        *self.link_names.borrow_mut() = Some((at, names.clone()));
        names
    }

    fn order_links(&self) -> LinkOrder {
        let doc = &self.doc;
        let mut cut = doc.generated_entities();
        cut.extend(doc.held_entities());
        let parts = drift_solver::parts_cut_at(doc, &cut, self.lowering().as_deref());
        let part_of: HashMap<EntityId, usize> = parts
            .iter()
            .enumerate()
            .flat_map(|(k, p)| p.own.iter().map(move |id| (*id, k)))
            .collect();
        let parts_of = |ids: &mut dyn Iterator<Item = EntityId>| -> BTreeSet<usize> {
            ids.filter_map(|id| part_of.get(&id).copied()).collect()
        };
        let guides: Vec<Vec<LinkId>> = parts
            .iter()
            .map(|p| {
                let of = p.touched.iter();
                of.filter_map(|id| doc.link_of_guide(*id)).collect()
            })
            .collect();
        // The parts the offsets each part is joined to are made from.
        let made_from: Vec<BTreeSet<usize>> = parts
            .iter()
            .map(|p| {
                let joined: HashSet<&EntityId> = p.touched.iter().collect();
                doc.offsets()
                    .filter(|(_, o)| o.made.entities().any(|m| joined.contains(&m)))
                    .flat_map(|(_, o)| parts_of(&mut o.source.iter().copied()))
                    .collect()
            })
            .collect();
        // The views a part waits for: those whose guides it is on, or what an offset it is
        // joined to is made from is on. (A part joined to its own offset waits for nothing more
        // by that.)
        let waits_for = |part: usize| -> BTreeSet<LinkedViewId> {
            let mut seen = BTreeSet::new();
            let mut ask = vec![part];
            let mut views = BTreeSet::new();
            while let Some(k) = ask.pop() {
                if seen.insert(k) {
                    views.extend(guides[k].iter().filter_map(|l| Some(doc.link(*l)?.view)));
                    ask.extend(&made_from[k]);
                }
            }
            views
        };
        // What each view follows, in views.
        let mut follows: BTreeMap<LinkedViewId, BTreeSet<LinkedViewId>> = BTreeMap::new();
        for (_, l) in doc.links() {
            let roots = parts_of(&mut source_roots(doc, &l.source).into_iter());
            let from = roots.into_iter().flat_map(waits_for);
            follows.entry(l.view).or_default().extend(from);
        }
        // Levels, from the views that follow the plan on; what is left waits for itself, or for
        // one that does.
        let mut view_level: BTreeMap<LinkedViewId, usize> = BTreeMap::new();
        loop {
            let before = view_level.len();
            for (view, from) in &follows {
                let levels: Option<Vec<usize>> =
                    from.iter().map(|v| view_level.get(v).copied()).collect();
                if let Some(levels) = levels {
                    view_level.insert(*view, levels.into_iter().max().unwrap_or(0) + 1);
                }
            }
            if view_level.len() == before {
                break;
            }
        }
        let mut levels = vec![BTreeSet::new(); view_level.values().max().map_or(0, |l| l + 1)];
        for (id, l) in doc.links() {
            if let Some(level) = view_level.get(&l.view) {
                levels[*level].insert(id);
            }
        }
        let tied: BTreeSet<LinkedViewId> = follows
            .keys()
            .copied()
            .filter(|v| !view_level.contains_key(v))
            .collect();
        let reaches_itself = |view: &LinkedViewId| {
            let mut seen = BTreeSet::new();
            let mut ask: Vec<LinkedViewId> = follows[view].iter().copied().collect();
            while let Some(v) = ask.pop() {
                if v == *view {
                    return true;
                }
                if seen.insert(v) {
                    ask.extend(follows.get(&v).into_iter().flatten());
                }
            }
            false
        };
        let circular = tied.iter().copied().filter(|v| reaches_itself(v)).collect();
        let mut plan: HashSet<EntityId> = doc.iter().map(|(id, _)| id).collect();
        let mut targets = Vec::new();
        let mut target_of = HashMap::new();
        for (k, part) in parts.into_iter().enumerate() {
            if guides[k].is_empty() {
                continue;
            }
            // (Those of a view that can't follow stay: it waits for the others.)
            let views = waits_for(k);
            let level = views.iter().filter_map(|v| view_level.get(v)).max();
            let level = level.copied().unwrap_or(0);
            for id in &part.own {
                plan.remove(id);
                target_of.insert(*id, targets.len());
            }
            let scope = part.own.iter().chain(&part.touched).copied().collect();
            targets.push(Target {
                own: part.own.into_iter().collect(),
                scope: std::rc::Rc::new(scope),
                guides: guides[k].clone(),
                level,
            });
        }
        LinkOrder {
            plan: std::rc::Rc::new(plan),
            targets,
            target_of,
            levels,
            tied,
            circular,
        }
    }

    // ----- How the links stand --------------------------------------------------------------

    /// The links whose guides don't follow their sources, and why, as of the last
    /// [`sync`](Self::sync).
    pub fn broken_links(&self) -> &BTreeMap<LinkId, Broken> {
        &self.link_state.broken
    }

    /// Look again at how the links stand (outside a transaction).
    pub(super) fn refresh_link_state(&mut self) {
        let revision = Some(self.doc.revision());
        if self.link_state.revision == revision {
            return;
        }
        self.link_state = LinkState {
            revision,
            ..Default::default()
        };
        if !self.doc.has_links() {
            return;
        }
        let (order, names) = (self.link_order(), self.link_names());
        self.link_state.circular.clone_from(&order.circular);
        self.link_state.broken = self
            .doc
            .links()
            .filter_map(|(id, l)| {
                let why = if order.tied.contains(&l.view) {
                    Broken::Tied
                } else {
                    match (wanted(&self.doc, &names, l), l.made) {
                        (Err(why), _) => why,

                        (Ok(ends), Some(made)) if !in_place(&self.doc, made, ends, false) => {
                            // (Every other guide was put in place by the edit that moved its
                            // source.)
                            debug_assert!(is_blocked(&self.doc, made), "{id} was left behind");
                            Broken::Locked
                        }
                        _ => return None,
                    }
                };
                Some((id, why))
            })
            .collect();
    }

    /// Whether the edit made a view follow what is drawn on its own guides, be it through other
    /// views. (Not where a view already did, as a file may have it; nor where a saved state of
    /// the drawing was restored.)
    pub(crate) fn makes_a_tie(&self) -> bool {
        self.doc.has_links()
            && !self.doc.restored_in_transaction()
            && !self
                .link_order()
                .circular
                .is_subset(&self.link_state.circular)
    }

    /// Say what an edit did to linked views: which of their guides no longer follow (`was`: how
    /// they stood before it), and what couldn't follow them.
    pub(crate) fn tell_links(&mut self, was: &BTreeMap<LinkId, Broken>, held: usize) {
        let now = &self.link_state.broken;
        let newly: Vec<Broken> = now
            .iter()
            .filter(|(id, _)| !was.contains_key(id))
            .map(|(_, why)| *why)
            .collect();
        let mut said = Vec::new();
        if let Some(first) = newly.first() {
            let n = newly.len();
            let guides = if n == 1 { "guide" } else { "guides" };
            let why = if newly.iter().all(|w| w == first) {
                format!(": {}", broken_why(*first))
            } else {
                String::new()
            };
            said.push(format!("{n} {guides} of a linked view broken{why}"));
        }
        if held > 0 {
            said.push(
                "What is drawn on a linked view's guides can't follow them all: it keeps its shape"
                    .into(),
            );
        }
        if said.is_empty() {
            return;
        }
        let said = said.join(" · ");
        self.out.notice = Some(match self.out.notice.take() {
            Some(before) => format!("{before} · {said}"),
            None => said,
        });
    }

    // ----- Solving --------------------------------------------------------------------------

    /// [`solve_commit`](Self::solve_commit) in a drawing with links: the plan, then the targets
    /// the edit may have changed, but for those whose guides are about to move. They wait for
    /// [`follow_links`](Self::follow_links).
    pub(super) fn solve_commit_linked(&mut self) -> SolveReport {
        let order = self.link_order();
        let mut report = self.solve_commit_in(Some(order.plan.clone()), None);
        let reach = self.doc.solve_reach_in_transaction();
        let touched: BTreeSet<usize> = match &reach {
            Some(reach) => reach
                .iter()
                .filter_map(|id| order.target_of.get(id).copied())
                .collect(),
            None => (0..order.targets.len()).collect(),
        };
        if touched.is_empty() {
            return report;
        }
        let names = self.link_names();
        // The guides about to move, and the targets that wait for them.
        let mut moving: HashSet<LinkId> = HashSet::new();
        let mut waits: BTreeSet<usize> = BTreeSet::new();
        for (level, links) in order.levels.iter().enumerate() {
            for id in links {
                let Some(l) = self.doc.link(*id) else {
                    continue;
                };
                // (What walls and offsets make follows them only later in the commit: it may
                // yet move. Waiting for a guide that then stays does no harm.)
                let generated = !matches!(l.source, LinkSource::Point(_) | LinkSource::Edge { .. });
                let off = || match (wanted(&self.doc, &names, l), l.made) {
                    (Ok(ends), Some(made)) => !in_place(&self.doc, made, ends, true),
                    _ => false,
                };
                // (So may what is drawn in a view and hasn't been solved yet.)
                let from_target = || {
                    source_roots(&self.doc, &l.source).iter().any(|r| {
                        let target = order.target_of.get(r);
                        target.is_some_and(|t| waits.contains(t) || touched.contains(t))
                    })
                };
                if generated || off() || from_target() {
                    moving.insert(*id);
                }
            }
            let here = order.targets.iter().enumerate();
            let here = here.filter(|(_, t)| t.level == level);
            let here = here.filter(|(_, t)| t.guides.iter().any(|g| moving.contains(g)));
            waits.extend(here.map(|(k, _)| k).collect::<Vec<_>>());
        }
        for k in touched.intersection(&waits) {
            self.links_waiting.extend(&order.targets[*k].own);
        }
        let now: Vec<usize> = touched.difference(&waits).copied().collect();
        let solved = self.solve_targets(&order, &now, &Shifts::new());
        report.converged &= solved.report.converged;
        report.iterations = report.iterations.max(solved.report.iterations);
        if self.doc.restored_in_transaction() {
            // (A saved state may hold a target that couldn't follow: that is how it was saved.)
            for (k, _) in solved.failed {
                self.links_waiting.extend(&order.targets[k].own);
            }
        } else {
            self.links_refused = solved
                .failed
                .iter()
                .any(|(k, _)| self.left_unmet(&order, *k));
            for (_, r) in solved.failed {
                report.converged = false;
                report.unwritten |= r.unwritten;
                report.unsourced_failure |= r.unsourced_failure;
                report.conflicts.extend(r.conflicts);
                report.exposed.extend(r.exposed);
            }
            report.exposed.sort_unstable();
            report.exposed.dedup();
        }
        report
    }

    /// Solve targets `which` of `order`, each from the shape it has. One whose relations can't
    /// be met is put back as it was.
    ///
    /// `shifts`: how far the guides that moved did. A target follows them, so it has no call to
    /// go further than they went. One that does was sent off: a line whose guides changed sides
    /// is kept pointing as it did, which its ends can only do by running far up and down them.
    /// It is solved again with what is on each guide carried along first, and the solve that
    /// moves it least stands.
    fn solve_targets(&mut self, order: &LinkOrder, which: &[usize], shifts: &Shifts) -> Solved {
        let mut out = Solved {
            report: SolveReport {
                converged: true,
                ..Default::default()
            },
            failed: Vec::new(),
        };
        if which.is_empty() {
            return out;
        }
        let collapsed: HashSet<EntityId> = drift_solver::degenerate_entities(&self.doc)
            .into_iter()
            .collect();
        // All at once: most edits leave nothing unmet, and the parts are the solver's own.
        let all: HashSet<EntityId> = which
            .iter()
            .flat_map(|k| order.targets[*k].scope.iter().copied())
            .collect();
        let start = self.geometry_of(&all);
        let own = |id: &EntityId| order.target_of.get(id).is_some_and(|k| which.contains(k));
        let relations = self.relations_of(own);
        let scope = std::rc::Rc::new(all.clone());
        out.report = self.solve_commit_in(Some(scope), Some(relations.clone()));
        let went_far = |ed: &Self, k: usize, start: &Geometry| {
            let t = &order.targets[k];
            let far = t.guides.iter().filter_map(|g| shifts.get(g));
            let far = far.map(|d| d.length()).fold(0.0, f64::max);
            far > 0.0 && ed.moved_from(start, &t.own) > far * (1.0 + 1e-6)
        };
        if out.report.converged
            && self.stands(&all, &relations, &collapsed)
            && !which.iter().any(|k| went_far(self, *k, &start))
        {
            return out;
        }
        self.restore_geometry(&start);
        out.report.converged = true;
        for &k in which {
            let scope = &order.targets[k].scope;
            let start = self.geometry_of(scope);
            let relations = self.relations_of(|id| order.target_of.get(id) == Some(&k));
            let mut report = self.solve_commit_in(Some(scope.clone()), Some(relations.clone()));
            let mut stands = report.converged && self.stands(scope, &relations, &collapsed);
            if went_far(self, k, &start) || !stands {
                let (first, moved) = (self.geometry_of(scope), self.moved_from(&start, scope));
                self.restore_geometry(&start);
                if self.carry_along(&order.targets[k], shifts) {
                    let again = self.solve_commit_in(Some(scope.clone()), Some(relations.clone()));
                    let better = again.converged
                        && self.stands(scope, &relations, &collapsed)
                        && (!stands || self.moved_from(&start, scope) < moved);
                    if better {
                        (report, stands) = (again, true);
                    } else {
                        self.restore_geometry(&first);
                    }
                } else {
                    self.restore_geometry(&first);
                }
            }
            if !stands {
                self.restore_geometry(&start);
                if report.converged {
                    // (It landed where the geometry can't be: the relations it doesn't meet
                    // are the conflict.)
                    report.converged = false;
                    report.conflicts = self.unmet_in(scope);
                    report.unsourced_failure |= report.conflicts.is_empty();
                }
                out.failed.push((k, report));
            }
        }
        out
    }

    /// How far the furthest point of `of` is from where it was in `start`.
    fn moved_from(&self, start: &Geometry, of: &HashSet<EntityId>) -> f64 {
        let was = start.points.iter().filter(|(id, _)| of.contains(id));
        was.filter_map(|(id, p)| Some(self.doc.point(*id).ok()?.distance(*p)))
            .fold(0.0, f64::max)
    }

    /// Move the points of `target` held on a guide as far as the guide went. Whether any was.
    fn carry_along(&mut self, target: &Target, shifts: &Shifts) -> bool {
        let mut moves: BTreeMap<EntityId, DVec2> = BTreeMap::new();
        for (id, c) in self.doc.constraints() {
            if let Constraint::PointOnCurve { point, curve } = *c
                && !self.doc.is_driven(id)
                && target.own.contains(&point)
                && let Some(by) = self.doc.link_of_guide(curve).and_then(|l| shifts.get(&l))
                && let Ok(at) = self.doc.point(point)
            {
                moves.insert(point, at + *by);
            }
        }
        for (id, to) in &moves {
            let _ = self.doc.set_point(*id, *to);
        }
        !moves.is_empty()
    }

    /// The driving relations of what is `own`: not those between two things that hold still,
    /// which no solve of it can meet or miss.
    fn relations_of(
        &self,
        own: impl Fn(&EntityId) -> bool,
    ) -> std::rc::Rc<drift_solver::Relations> {
        let mut relations = drift_solver::relations(&self.doc, self.lowering().as_deref());
        relations.retain(|(_, l)| l.entities().iter().any(&own));
        std::rc::Rc::new(relations)
    }

    /// Whether the edit leaves a relation or size it added or changed on target `k` unmet: one
    /// that couldn't follow before takes no edit that does nothing.
    fn left_unmet(&self, order: &LinkOrder, k: usize) -> bool {
        let changed = self.doc.constraints_touched_in_transaction();
        let unmet = self.unmet_in(&order.targets[k].scope);
        unmet.iter().any(|id| changed.binary_search(id).is_ok())
    }

    /// Whether what a solve wrote in `scope` meets its `relations`, and collapsed nothing that
    /// wasn't (`collapsed`). (A solve can land on a radius of nothing, which isn't written.)
    fn stands(
        &self,
        scope: &HashSet<EntityId>,
        relations: &drift_solver::Relations,
        collapsed: &HashSet<EntityId>,
    ) -> bool {
        let gone = |id: &EntityId| scope.contains(id) && !collapsed.contains(id);
        self.meets(scope, relations)
            && !drift_solver::degenerate_entities(&self.doc)
                .iter()
                .any(gone)
    }

    fn meets(&self, scope: &HashSet<EntityId>, relations: &drift_solver::Relations) -> bool {
        let lowering = self.lowering();
        drift_solver::meets_within(&self.doc, scope, relations, lowering.as_deref(), None)
            && !self.gap_unmet(|id| scope.contains(&id))
    }

    fn unmet_in(&self, scope: &HashSet<EntityId>) -> Vec<ConstraintId> {
        let within = |id: &ConstraintId| {
            let c = self.doc.constraint(*id);
            c.is_some_and(|c| c.entities().all(|e| scope.contains(&e)))
        };
        let bar = drift_solver::Tolerances::default().length;
        let unmet = drift_solver::unmet_with(&self.doc, bar, self.lowering().as_deref());
        let mut unmet: Vec<ConstraintId> = unmet.into_iter().filter(within).collect();
        unmet.sort_unstable();
        unmet
    }

    /// The targets that couldn't follow before this edit, and where they are, but for those
    /// `working` is on: for [`keep_held_shapes`](Self::keep_held_shapes).
    pub(super) fn held_shapes(&self, working: &HashSet<EntityId>) -> Vec<(Scope, Geometry)> {
        let known = &self.analysis().conflicts;
        if known.is_empty() || !self.doc.has_links() {
            return Vec::new();
        }
        let order = self.link_order();
        let held: BTreeSet<usize> = known
            .iter()
            .filter_map(|id| self.doc.constraint(*id))
            .flat_map(|c| c.entities())
            .filter_map(|id| order.target_of.get(&id).copied())
            .filter(|k| order.targets[*k].own.is_disjoint(working))
            .collect();
        held.into_iter()
            .map(|k| {
                let scope = order.targets[k].scope.clone();
                let shape = self.geometry_of(&order.targets[k].own);
                (scope, shape)
            })
            .collect()
    }

    /// After a solve of more than the plan: the [held shapes](Self::held_shapes) that still
    /// can't be met are put back (a solve that fails leaves a compromise).
    pub(super) fn keep_held_shapes(&mut self, held: &[(Scope, Geometry)]) {
        for (scope, shape) in held {
            let order = self.link_order();
            let target = scope.iter().find_map(|id| order.target_of.get(id));
            let relations = self.relations_of(|id| {
                let k = order.target_of.get(id);
                k.is_some() && k == target
            });
            if !self.meets(scope, &relations) {
                self.restore_geometry(shape);
            }
        }
    }

    /// `scope`, of a drag of `ids`, without the targets on the same guides that aren't dragged:
    /// guides hold still, so nothing moves them, and one that can't follow keeps its shape.
    pub(super) fn without_other_targets(
        &self,
        scope: HashSet<EntityId>,
        ids: &[EntityId],
    ) -> HashSet<EntityId> {
        let order = self.link_order();
        let idle: HashSet<usize> = scope
            .iter()
            .filter_map(|id| order.target_of.get(id).copied())
            .filter(|k| !ids.iter().any(|id| order.targets[*k].scope.contains(id)))
            .collect();
        if idle.is_empty() {
            return scope;
        }
        let stays = |id: &EntityId| order.target_of.get(id).is_none_or(|k| !idle.contains(k));
        scope.into_iter().filter(stays).collect()
    }

    /// Move the guides to where their sources are now, view after view, and solve what is
    /// drawn on them, inside the open transaction.
    pub(crate) fn follow_links(&mut self) -> Followed {
        let mut out = Followed::default();
        let waiting = std::mem::take(&mut self.links_waiting);
        if !self.doc.has_links() {
            return out;
        }
        let mut written: HashSet<LinkId> = HashSet::new();
        let mut shifts = Shifts::new();
        let mut level = 0;
        loop {
            // (Made again where a guide was made: the geometry it adds is in no part yet.)
            let order = self.link_order();
            let Some(links) = order.levels.get(level) else {
                break;
            };
            let names = self.link_names();
            let start = |ed: &Self, id: &LinkId| {
                let made = ed.doc.link(*id)?.made?;
                ed.doc.point(made.a).ok()
            };
            let were: Vec<(LinkId, DVec2)> = links
                .iter()
                .filter_map(|id| Some((*id, start(self, id)?)))
                .collect();
            let report = regenerate_with(&mut self.doc, links, &names);
            let by = were
                .into_iter()
                .filter_map(|(id, was)| Some((id, start(self, &id)? - was)));
            shifts.extend(by.filter(|(_, by)| *by != DVec2::ZERO));
            out.guides += report.moved + report.created;
            out.changed |= report.changed;
            written.extend(report.written);
            let order = self.link_order();
            let moved = |t: &Target| t.guides.iter().any(|g| written.contains(g));
            let which: Vec<usize> = (0..order.targets.len())
                .filter(|k| {
                    let t = &order.targets[*k];
                    t.level == level && (moved(t) || t.own.iter().any(|id| waiting.contains(id)))
                })
                .collect();
            if !which.is_empty() {
                out.changed = true;
                for (k, report) in self.solve_targets(&order, &which, &shifts).failed {
                    if moved(&order.targets[k]) || self.doc.restored_in_transaction() {
                        out.held += 1;
                    } else if self.new_conflicts(&report) || self.left_unmet(&order, k) {
                        out.refused = true;
                        return out;
                    }
                }
                self.follow_offsets();
            }
            level += 1;
        }
        if out.changed {
            self.refresh_driven();
        }
        out
    }
}

/// Why a guide is broken, as it is said after "broken: ".
pub fn broken_why(why: Broken) -> &'static str {
    match why {
        Broken::Gone => "its source is gone",
        Broken::OffCurve => "its arc no longer reaches that edge",
        Broken::NoPlace => "it would be too far out to draw",
        Broken::Locked => "it is joined to geometry on a locked layer",
        Broken::Tied => "its view follows what is drawn on its own guides, or one that does",
    }
}
