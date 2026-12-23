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

use drift_core::{LinkId, LinkedViewId};
use drift_geom::links::{Broken, Names, in_place, regenerate_with, source_roots, wanted};

use super::*;

/// What a relation, dimension or join is refused with when it would make a view follow what is
/// drawn on its own guides.
pub(crate) const TIES_PLAN: &str = "This would tie the plan to guides that come from it";

type Scope = std::rc::Rc<HashSet<EntityId>>;

/// What is drawn on some guides: a part of the drawing nothing but them joins to the rest.
struct Target {
    own: HashSet<EntityId>,
    /// `own`, with the guides and whatever else holds it: what is solved.
    scope: Scope,
    guides: Vec<LinkId>,
    /// It is solved once the views of this level have moved their guides (0: it never waits).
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
}

/// How the drawing's links stand, as of the last [`sync`](Editor::sync).
#[derive(Clone, Default)]
pub(crate) struct LinkState {
    revision: Option<u64>,
    broken: BTreeMap<LinkId, Broken>,
    tied: BTreeSet<LinkedViewId>,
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
        let parts_of = |ids: BTreeSet<EntityId>| -> BTreeSet<usize> {
            ids.iter()
                .filter_map(|id| part_of.get(id).copied())
                .collect()
        };
        // What each view follows, and what each part does: the views whose guides it is on,
        // and (through an offset's piece it is joined to) the parts that offset is made from.
        let mut follows: BTreeMap<LinkedViewId, BTreeSet<usize>> = BTreeMap::new();
        for (_, l) in doc.links() {
            let roots = parts_of(source_roots(doc, &l.source));
            follows.entry(l.view).or_default().extend(roots);
        }
        let guides: Vec<Vec<LinkId>> = parts
            .iter()
            .map(|p| {
                p.touched
                    .iter()
                    .filter_map(|id| doc.link_of_guide(*id))
                    .collect()
            })
            .collect();
        let made_from: Vec<BTreeSet<usize>> = parts
            .iter()
            .map(|p| {
                let pieces: BTreeSet<EntityId> = p
                    .touched
                    .iter()
                    .copied()
                    .filter(|id| doc.has_offsets() && doc.link_of_guide(*id).is_none())
                    .collect();
                doc.offsets()
                    .filter(|(_, o)| o.made.entities().any(|m| pieces.contains(&m)))
                    .flat_map(|(_, o)| parts_of(o.source.iter().copied().collect()))
                    .collect()
            })
            .collect();
        let view_of = |l: &LinkId| doc.link(*l).map(|l| l.view);
        // Levels, from what waits for nothing on; what is left waits for itself.
        let mut part_level: Vec<Option<usize>> = (0..parts.len())
            .map(|k| (guides[k].is_empty() && made_from[k].is_empty()).then_some(0))
            .collect();
        let mut view_level: BTreeMap<LinkedViewId, usize> = BTreeMap::new();
        loop {
            let mut any = false;
            for (view, from) in &follows {
                if view_level.contains_key(view) {
                    continue;
                }
                let levels: Option<Vec<usize>> = from.iter().map(|k| part_level[*k]).collect();
                if let Some(levels) = levels {
                    view_level.insert(*view, levels.into_iter().max().unwrap_or(0) + 1);
                    any = true;
                }
            }
            for k in 0..parts.len() {
                if part_level[k].is_some() {
                    continue;
                }
                let views = guides[k].iter().filter_map(view_of);
                let views = views.map(|v| view_level.get(&v).copied());
                let from = made_from[k].iter().map(|p| part_level[*p]);
                let levels: Option<Vec<usize>> = views.chain(from).collect();
                if let Some(levels) = levels {
                    part_level[k] = Some(levels.into_iter().max().unwrap_or(0));
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
        let mut levels = vec![BTreeSet::new(); view_level.values().max().map_or(0, |l| l + 1)];
        for (id, l) in doc.links() {
            if let Some(level) = view_level.get(&l.view) {
                levels[*level].insert(id);
            }
        }
        let tied = follows
            .into_keys()
            .filter(|v| !view_level.contains_key(v))
            .collect();
        let mut plan: HashSet<EntityId> = doc.iter().map(|(id, _)| id).collect();
        let mut targets = Vec::new();
        let mut target_of = HashMap::new();
        for (k, part) in parts.into_iter().enumerate() {
            if guides[k].is_empty() {
                continue;
            }
            for id in &part.own {
                plan.remove(id);
                target_of.insert(*id, targets.len());
            }
            let scope = part.own.iter().chain(&part.touched).copied().collect();
            targets.push(Target {
                own: part.own.into_iter().collect(),
                scope: std::rc::Rc::new(scope),
                guides: guides[k].clone(),
                level: part_level[k].unwrap_or(0),
            });
        }
        LinkOrder {
            plan: std::rc::Rc::new(plan),
            targets,
            target_of,
            levels,
            tied,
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
        self.link_state.tied.clone_from(&order.tied);
        self.link_state.broken = self
            .doc
            .links()
            .filter_map(|(id, l)| {
                let why = if order.tied.contains(&l.view) {
                    Broken::Tied
                } else {
                    match (wanted(&self.doc, &names, l), l.made) {
                        (Err(why), _) => why,
                        // (Every other guide is put in place by the edit that moved its source.)
                        (Ok(ends), Some(made)) if !in_place(&self.doc, made, ends, false) => {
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
            && !self.link_order().tied.is_subset(&self.link_state.tied)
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
        self.links_waiting.clear();
        let mut report = self.solve_commit_in(Some(order.plan.clone()));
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
                let off = match (wanted(&self.doc, &names, l), l.made) {
                    (Ok(ends), Some(made)) => !in_place(&self.doc, made, ends, true),
                    _ => false,
                };
                let from_waiting = || {
                    source_roots(&self.doc, &l.source)
                        .iter()
                        .any(|r| order.target_of.get(r).is_some_and(|t| waits.contains(t)))
                };
                if off || from_waiting() {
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
        let solved = self.solve_targets(&order, &now);
        report.converged &= solved.report.converged;
        report.iterations = report.iterations.max(solved.report.iterations);
        // (A saved state may hold a target that couldn't follow: that is how it was saved.)
        if !self.doc.restored_in_transaction() {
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
    fn solve_targets(&mut self, order: &LinkOrder, which: &[usize]) -> Solved {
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
        out.report = self.solve_commit_in(Some(std::rc::Rc::new(all.clone())));
        if out.report.converged && self.stands(&all, &collapsed) {
            return out;
        }
        self.restore_geometry(&start);
        out.report.converged = true;
        for &k in which {
            let scope = &order.targets[k].scope;
            let start = self.geometry_of(scope);
            let mut report = self.solve_commit_in(Some(scope.clone()));
            if !(report.converged && self.stands(scope, &collapsed)) {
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

    /// Whether what a solve wrote in `scope` meets its relations, and collapsed nothing that
    /// wasn't (`collapsed`). (A solve can land on a radius of nothing, which isn't written.)
    fn stands(&self, scope: &HashSet<EntityId>, collapsed: &HashSet<EntityId>) -> bool {
        let gone = |id: &EntityId| scope.contains(id) && !collapsed.contains(id);
        self.meets(scope)
            && !drift_solver::degenerate_entities(&self.doc)
                .iter()
                .any(gone)
    }

    fn meets(&self, scope: &HashSet<EntityId>) -> bool {
        let lowering = self.lowering();
        let mut relations = drift_solver::relations(&self.doc, lowering.as_deref());
        relations.retain(|(_, l)| l.entities().iter().all(|e| scope.contains(e)));
        drift_solver::meets_within(&self.doc, scope, &relations, lowering.as_deref(), None)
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
                let shape = self.geometry_of(&scope);
                (scope, shape)
            })
            .collect()
    }

    /// After a solve of more than the plan: the [held shapes](Self::held_shapes) that still
    /// can't be met are put back (a solve that fails leaves a compromise).
    pub(super) fn keep_held_shapes(&mut self, held: &[(Scope, Geometry)]) {
        for (scope, shape) in held {
            if !self.meets(scope) {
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
        let mut level = 0;
        loop {
            // (Made again where a guide was made: the geometry it adds is in no part yet.)
            let order = self.link_order();
            let Some(links) = order.levels.get(level) else {
                break;
            };
            let names = self.link_names();
            let report = regenerate_with(&mut self.doc, links, &names);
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
                for (k, report) in self.solve_targets(&order, &which).failed {
                    if moved(&order.targets[k]) || self.doc.restored_in_transaction() {
                        out.held += 1;
                    } else if self.new_conflicts(&report) {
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
        Broken::Tied => "its view follows what is drawn on its own guides",
    }
}
