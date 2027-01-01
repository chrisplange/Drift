//! Sweeps in the editor (#1013): keeping them made as the drawing changes
//! ([`Editor::follow_sweeps`], run by every commit and drag step after the offsets and arrays,
//! whose curves can be a sweep's path), what is a sweep's, picking one whole, copies, Detach,
//! and putting right on opening what an older build edited. The Sweep tool
//! (`tools/sweep.rs`) makes them, and the Inspector changes them
//! ([`Editor::edit_sweeps`]).
//!
//! The geometry is `drift_geom::sweeps`; the record is `drift_core::Sweep`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::blocks::AS_DRAWN;
use drift_core::{
    Amount, BlockId, Document, EntityId, Kind, LayerId, Sweep, SweepId, SweepPart, ViewThing,
};

use crate::editor::{EditError, Editor};

/// Why what a sweep made can't be edited by itself.
pub(crate) const FOLLOWS: &str =
    "A sweep's lines follow its path and its profile: change those instead";

impl Editor {
    /// The sweep an entity is a curve (or a point) of.
    pub fn sweep_of(&self, id: EntityId) -> Option<SweepId> {
        if !self.doc.has_sweeps() {
            return None;
        }
        self.wall_owners().sweep(id)
    }

    /// A sweep's curves: its lines, mitres and caps.
    pub fn sweep_curves(&self, s: SweepId) -> BTreeSet<EntityId> {
        self.doc
            .sweep(s)
            .map(|s| s.made.curves.values().copied().collect())
            .unwrap_or_default()
    }

    /// What picking a sweep selects: every curve of it, and a path drawn for it, by which it is
    /// moved and copied.
    pub fn sweep_pick_set(&self, s: SweepId) -> BTreeSet<EntityId> {
        let mut out = self.sweep_curves(s);
        if let Some(s) = self.doc.sweep(s).filter(|s| s.own_path) {
            out.extend(s.source.iter().filter(|c| self.doc.contains(**c)));
        }
        out
    }

    /// The run of its path that a curve of a sweep is along, or ends: the path's curve.
    pub fn trim_run(&self, id: EntityId) -> Option<(SweepId, EntityId)> {
        let of = self.sweep_of(id)?;
        let s = self.doc.sweep(of)?;
        let (part, _) = s.made.curves.iter().find(|(_, c)| **c == id)?;
        Some((of, run_of(&self.doc, s, *part)?))
    }

    /// What a click on a line of a sweep picks: the run it is along, which is the trim's lines
    /// there with the path drawn for them. (All of it, where that is one run; a double-click
    /// picks it all.)
    pub fn trim_run_set(&self, id: EntityId) -> Option<BTreeSet<EntityId>> {
        let (of, run) = self.trim_run(id)?;
        let s = self.doc.sweep(of)?;
        if s.source.len() < 2 {
            return Some(self.sweep_pick_set(of));
        }
        Some(self.runs_set(of, &[run].into()))
    }

    /// The lines of sweep `s` along the runs `runs` of its path, with the path drawn for them.
    pub(crate) fn runs_set(&self, s: SweepId, runs: &BTreeSet<EntityId>) -> BTreeSet<EntityId> {
        let Some(s) = self.doc.sweep(s) else {
            return BTreeSet::new();
        };
        if s.source.iter().all(|c| runs.contains(c)) {
            return s.made.curves.values().copied().chain(own_path(s)).collect();
        }
        let next = |after: EntityId| {
            let at = s.source.iter().position(|c| *c == after)?;
            s.source.get((at + 1) % s.source.len())
        };
        let along = |part: &SweepPart| match part {
            // (With the runs on both its sides.)
            SweepPart::Mitre { after, .. } => {
                runs.contains(after) && next(*after).is_some_and(|n| runs.contains(n))
            }
            part => run_of(&self.doc, s, *part).is_some_and(|c| runs.contains(&c)),
        };
        let lines = s.made.curves.iter().filter(|(part, _)| along(part));
        lines
            .map(|(_, c)| *c)
            .chain(own_path(s).filter(|c| runs.contains(c)))
            .collect()
    }

    /// Just copied, trim is picked by more than the path drawn for it: by its lines too.
    pub(crate) fn pick_trim_of_paths(&mut self) {
        let of: Vec<SweepId> = (self.doc.sweeps())
            .filter(|(_, s)| s.own_path && s.source.iter().all(|c| self.selection.contains(c)))
            .map(|(id, _)| id)
            .collect();
        for id in of {
            let all = self.sweep_pick_set(id);
            self.selection.extend(all);
        }
    }

    /// Miters are picked with both the runs they join: not once one of those isn't.
    pub(crate) fn drop_lone_miters(&mut self) {
        for (id, runs) in self.picked_runs() {
            let of = self.sweep_curves(id);
            let set = self.runs_set(id, &runs);
            self.selection
                .retain(|c| !of.contains(c) || set.contains(c));
        }
    }

    /// The runs picked of each sweep picked, by its lines.
    pub(crate) fn picked_runs(&self) -> BTreeMap<SweepId, BTreeSet<EntityId>> {
        let mut out: BTreeMap<SweepId, BTreeSet<EntityId>> = BTreeMap::new();
        for id in self.selected_sweeps() {
            let Some(s) = self.doc.sweep(id) else {
                continue;
            };
            let picked = s.made.curves.iter().filter(|(p, c)| {
                !matches!(p, SweepPart::Mitre { .. }) && self.selection.contains(c)
            });
            let runs = picked.filter_map(|(p, _)| run_of(&self.doc, s, *p));
            out.insert(id, runs.collect());
        }
        out
    }

    /// Pick the lines `runs` of sweeps have now, after an edit made others.
    pub(crate) fn pick_runs(&mut self, runs: &BTreeMap<SweepId, BTreeSet<EntityId>>) {
        for (id, runs) in runs {
            let set = self.runs_set(*id, runs);
            self.selection.extend(set);
        }
    }

    /// Before the picks are deleted, in the open transaction: a sweep of which only some runs
    /// are picked is cut there, and what is left either side goes on as trim. The curves to
    /// delete for it, in place of its picked lines.
    pub(crate) fn cut_picked_trim(&mut self) -> (BTreeSet<EntityId>, Vec<EntityId>) {
        let (mut keep, mut delete) = (BTreeSet::new(), Vec::new());
        if !self.doc.has_sweeps() {
            return (keep, delete);
        }
        // (A run goes with a path drawn for it, and all that is along that path loses it.)
        let picked = self.picked_runs();
        let mut going = self.selection.clone();
        for (id, runs) in &picked {
            if let Some(s) = self.doc.sweep(*id) {
                going.extend(own_path(s).filter(|c| runs.contains(c)));
            }
        }
        let all: Vec<(SweepId, Sweep)> =
            (self.doc.sweeps()).map(|(id, s)| (id, s.clone())).collect();
        for (id, s) in all {
            let of = picked.get(&id);
            let goes = |c: &EntityId| of.is_some_and(|r| r.contains(c)) || going.contains(c);
            let (runs, left): (BTreeSet<EntityId>, BTreeSet<EntityId>) =
                s.source.iter().copied().partition(goes);
            if runs.is_empty() || left.is_empty() {
                continue;
            }
            let pieces = pieces_of(&self.doc, &s, &left);
            let Some((first, rest)) = pieces.split_first() else {
                continue;
            };
            let kept: BTreeSet<EntityId> = pieces
                .iter()
                .flat_map(|p| p.made.curves.values().copied())
                .collect();
            delete.extend(s.made.curves.values().filter(|c| !kept.contains(c)));
            delete.extend(own_path(&s).filter(|c| runs.contains(c)));
            keep.extend(s.made.curves.values().copied());
            // (One that can't be made now is put back as it was before the edit, with the run that
            // goes: what is left of it is trim of its own instead, which keeps what it has.)
            let fits = (pieces.iter()).all(|p| drift_geom::sweeps::can_be_made(&self.doc, p));
            let rest = if fits && drift_geom::sweeps::can_be_made(&self.doc, &s) {
                let _ = self.doc.set_sweep(id, first.clone());
                rest
            } else {
                &pieces[..]
            };
            let more: Vec<ViewThing> = (rest.iter())
                .filter_map(|p| self.doc.add_sweep(p.clone()).ok())
                .map(ViewThing::Sweep)
                .collect();
            if !more.is_empty() {
                let of: Vec<_> = more.into_iter().chain([ViewThing::Sweep(id)]).collect();
                self.doc.carry_thing(ViewThing::Sweep(id), &of);
            }
            if rest.len() == pieces.len() {
                self.doc.remove_sweep(id);
            }
        }
        (keep, delete)
    }

    /// The sweeps picked: any line of one is all of it (a line that comes back with an undo, or
    /// that an edit makes, isn't picked itself).
    pub fn selected_sweeps(&self) -> BTreeSet<SweepId> {
        if !self.doc.has_sweeps() {
            return BTreeSet::new();
        }
        let owners = self.wall_owners();
        let picked = self.selection.iter();
        picked.filter_map(|id| owners.sweep(*id)).collect()
    }

    /// Change sweeps' records (one undo step). One that could be made and couldn't be as `f`
    /// leaves it refuses them all, saying why. Whether anything changed.
    pub fn edit_sweeps(
        &mut self,
        sweeps: &[SweepId],
        label: &str,
        mut f: impl FnMut(&mut Sweep),
    ) -> Result<bool, EditError> {
        let mut changed: Vec<(SweepId, Sweep)> = Vec::new();
        for id in sweeps {
            let Some(was) = self.doc.sweep(*id) else {
                continue;
            };
            let mut s = was.clone();
            f(&mut s);
            if s == *was {
                continue;
            }
            if let Err(why) = drift_geom::sweeps::check(&self.doc, &s)
                && drift_geom::sweeps::can_be_made(&self.doc, was)
            {
                return Err(EditError::Invalid(format!("Not changed: {why}")));
            }
            changed.push((*id, s));
        }
        if changed.is_empty() {
            return Ok(false);
        }
        let picked = self.picked_runs();
        self.doc.begin();
        for (id, s) in changed {
            if let Err(e) = self.doc.set_sweep(id, s) {
                self.doc.rollback();
                self.sync();
                return Err(EditError::Invalid(e.to_string()));
            }
        }
        let ok = self.commit(label);
        // (Its lines can be others now: what was picked still is, whole.)
        self.pick_runs(&picked);
        Ok(ok)
    }

    /// Set how far from their paths sweeps start, from typed text (a length, or an expression
    /// of variables, which is kept and worked out again when they change).
    pub fn set_sweep_reveal(&mut self, sweeps: &[SweepId], text: &str) -> Result<(), EditError> {
        let reveal = self.array_amount(text, Kind::Length)?;
        self.edit_sweeps(sweeps, "Reveal", |s| s.reveal = reveal.clone())?;
        Ok(())
    }

    /// Draw sweeps with another profile, as its type of the same name if it has one.
    pub fn set_sweep_profile(
        &mut self,
        sweeps: &[SweepId],
        block: BlockId,
    ) -> Result<(), EditError> {
        let types: HashMap<(BlockId, u32), String> = (self.doc.sweeps())
            .filter_map(|(_, s)| {
                let b = self.doc.block(s.profile)?;
                let name = b.sets.get(&b.type_of(s.set)?)?.name.clone();
                Some(((s.profile, s.set), name))
            })
            .collect();
        let Some(to) = self.doc.block(block).cloned() else {
            return Ok(());
        };
        self.edit_sweeps(sweeps, "Profile", |s| {
            if s.profile != block {
                let same = types.get(&(s.profile, s.set));
                s.set = same.and_then(|n| to.type_named(n)).unwrap_or(AS_DRAWN);
                s.profile = block;
            }
        })?;
        Ok(())
    }

    /// Whether `id` only follows something else (an offset's source, an array's, a sweep's
    /// path): what a trim or an extend meets there isn't joined to it, nor held on it.
    pub(crate) fn only_follows(&self, id: EntityId) -> bool {
        self.offset_of(id).is_some() || self.array_of(id).is_some() || self.sweep_of(id).is_some()
    }

    /// Detach sweeps: what they made becomes plain curves (looks kept) and the records go, one
    /// undo step. The curves are picked after.
    pub fn detach_sweeps(&mut self, sweeps: &[SweepId]) -> bool {
        if sweeps.is_empty() {
            return false;
        }
        let mut curves: BTreeSet<EntityId> = BTreeSet::new();
        self.doc.begin();
        let own: Vec<EntityId> = sweeps.iter().flat_map(|s| self.sweep_curves(*s)).collect();
        self.keep_in_edit(&own);
        for s in sweeps {
            let own = self.sweep_curves(*s);
            let of: Vec<_> = own.iter().map(|e| ViewThing::Curve(*e)).collect();
            self.doc.carry_thing(ViewThing::Sweep(*s), &of);
            curves.extend(own);
            self.doc.remove_sweep(*s);
        }
        let ok = self.commit("Detach sweep");
        if ok {
            self.selection = curves;
            self.selected_fills.clear();
            self.selected_region = None;
        }
        ok
    }

    /// Made curves about to be plain ones stay in the group or block that is open: they were in
    /// it by what made them. Call inside a transaction, before the records go.
    pub(crate) fn keep_in_edit(&mut self, curves: &[EntityId]) {
        if let (Some(group), Some(scope)) = (self.edit_group(), self.edit_scope()) {
            let within = curves.iter().copied().filter(|c| scope.contains(c));
            let _ = (self.doc).add_group_members(group, within.collect::<Vec<_>>());
        }
    }

    // ----- Keeping sweeps made -----------------------------------------------------------

    /// Make again the sweeps the open transaction touched: their records, their paths (or
    /// those curves' points), their profiles, or what they made. Run after the offsets and
    /// arrays. Nothing to do, and nothing paid, on a drawing without sweeps. Whether any was
    /// (so driven dimensions on them want measuring again).
    ///
    /// One that can't be made (too wide for its path now) keeps what it had when the edit began,
    /// where it was, and says why.
    pub(crate) fn follow_sweeps(&mut self) -> bool {
        if !self.doc.has_sweeps() || !self.doc.in_transaction() {
            return false;
        }
        let records: HashSet<SweepId> = (self.doc.sweeps_touched_in_transaction())
            .into_iter()
            .collect();
        let profiles = self.doc.blocks_touched_in_transaction();
        let touched: HashSet<EntityId> = (self.doc.entities_touched_in_transaction())
            .into_iter()
            .collect();
        let hit = |c: &EntityId| {
            touched.contains(c)
                || (self.doc.get(*c)).is_some_and(|e| e.kind.points().any(|p| touched.contains(&p)))
        };
        let which: BTreeSet<SweepId> = (self.doc.sweeps())
            .filter(|(id, s)| {
                records.contains(id)
                    || profiles.contains(&s.profile)
                    || s.source.iter().any(hit)
                    || s.made.entities().any(|e| touched.contains(&e))
            })
            .map(|(id, _)| id)
            .collect();
        if which.is_empty() {
            return false;
        }
        let report = drift_geom::sweeps::regenerate_some(&mut self.doc, &which);
        if let Some(n) = report.notices.first() {
            self.out.notice.get_or_insert_with(|| n.clone());
        }
        // (Arrays, and offsets an older build made, come before the sweeps, whose paths can be
        // theirs; those of a sweep's lines follow them.)
        if report.changed && self.sweeps_are_followed() {
            self.follow_offsets();
            self.follow_arrays();
        }
        true
    }

    /// Make the sweeps again in a turn in progress, and tell the index. (The arrays wait for
    /// what turns them.)
    pub(crate) fn follow_sweeps_live(&mut self) {
        let before = self.doc.revision();
        if self.follow_sweeps() && self.doc.revision() != before {
            self.index
                .update_moved_with_curves(&self.doc, self.doc.entities_touched_in_transaction());
        }
    }

    /// Whether an offset or an array is of a sweep's lines.
    fn sweeps_are_followed(&self) -> bool {
        let sources = (self.doc.offsets().flat_map(|(_, o)| &o.source))
            .chain(self.doc.arrays().flat_map(|(_, a)| &a.source))
            .chain(self.doc.arrays().flat_map(|(_, a)| a.layout.path()));
        let mut sources = sources.peekable();
        if sources.peek().is_none() {
            return false;
        }
        let owners = self.wall_owners();
        sources.any(|c| owners.sweep(*c).is_some())
    }

    /// Re-evaluate the expressions reveals come from (inside a transaction, before a solve).
    pub(crate) fn apply_sweep_reveals(&mut self) -> Result<(), EditError> {
        let linked: Vec<(SweepId, Sweep, String)> = (self.doc.sweeps())
            .filter_map(|(id, s)| Some((id, s.clone(), s.reveal.expr.clone()?)))
            .collect();
        if linked.is_empty() {
            return Ok(());
        }
        let eval = drift_core::params::evaluate(&self.doc);
        for (id, mut s, expr) in linked {
            let value = drift_core::params::evaluate_text(&self.doc, &eval, &expr, Kind::Length)
                .map_err(|e| EditError::Invalid(format!("Sweep {id}'s reveal: {}", e.0)))?
                .value;
            if value.is_finite() && value != s.reveal.value {
                s.reveal = Amount {
                    value,
                    expr: Some(expr),
                };
                let _ = self.doc.set_sweep(id, s);
            }
        }
        Ok(())
    }

    /// Copies of sweeps for copied curves, inside the open transaction: a sweep all of whose
    /// path was copied (`curves` gives each curve's copy, of those `picked`), or runs of one whose
    /// path was drawn for it, is a sweep along the copies. A
    /// `mirrored` copy lies on the other side of its path.
    pub(crate) fn copy_sweeps_onto(
        &mut self,
        picked: &BTreeSet<EntityId>,
        curves: &dyn Fn(EntityId) -> Option<EntityId>,
        mirrored: bool,
    ) {
        if !self.doc.has_sweeps() {
            return;
        }
        let src = self.doc.clone();
        for (_, s) in along_copied(&src, picked) {
            copy_sweep(
                &src,
                &s,
                &mut self.doc,
                curves,
                (s.profile, s.set),
                mirrored,
                &mut |_, l| l,
            );
        }
    }

    /// On opening a file: every sweep made again, so what an older build edited outside it is
    /// put back. How many curves and points had to be changed, made or removed.
    pub(crate) fn repair_sweeps(&mut self) -> usize {
        if !self.doc.has_sweeps() {
            return 0;
        }
        let r = drift_geom::sweeps::regenerate(&mut self.doc);
        r.rebuilt + r.created + r.deleted
    }
}

/// The point an open sweep's path starts or (`last`) ends at, and the curve that ends there.
pub(crate) fn sweep_end(doc: &Document, s: &Sweep, last: bool) -> Option<(EntityId, EntityId)> {
    let ends = |c: EntityId| doc.get(c)?.kind.ends();
    let n = s.source.len();
    let (at, next) = match last {
        false => (0, 1),
        true => (n.checked_sub(1)?, n.wrapping_sub(2)),
    };
    let curve = *s.source.get(at)?;
    let own = ends(curve)?;
    if n == 1 {
        return Some((own[usize::from(last)], curve));
    }
    let joined = ends(*s.source.get(next)?)?;
    let end = own.into_iter().find(|p| !joined.contains(p))?;
    Some((end, curve))
}

/// The path of a sweep, if it was drawn for it.
fn own_path(s: &Sweep) -> impl Iterator<Item = EntityId> + '_ {
    (s.source.iter().copied()).filter(|_| s.own_path)
}

/// The curve of its path that a part of a sweep is along, ends, or comes after.
fn run_of(doc: &Document, s: &Sweep, part: SweepPart) -> Option<EntityId> {
    match part {
        SweepPart::Along { of, .. } | SweepPart::CarriedOn { of, .. } => Some(of),
        SweepPart::Mitre { after, .. } => Some(after),
        SweepPart::Cap { last } => Some(sweep_end(doc, s, last)?.1),
    }
}

/// `s` along only the curves of its path in `left`: a sweep for each stretch of them that hangs
/// together, holding what is made along it. An end that is new is capped if any was.
fn pieces_of(doc: &Document, s: &Sweep, left: &BTreeSet<EntityId>) -> Vec<Sweep> {
    let Some((chain, closed)) = drift_geom::sweeps::path(doc, s) else {
        return Vec::new();
    };
    let gap = chain.iter().position(|(c, _)| !left.contains(c));
    let mut chain = chain;
    if let (true, Some(gap)) = (closed, gap) {
        chain.rotate_left(gap);
    }
    let ends = [chain.first().copied(), chain.last().copied()];
    let new_cap = s.caps != [false, false];
    chain
        .split(|(c, _)| !left.contains(c))
        .filter(|run| !run.is_empty())
        .map(|run| {
            let is_end =
                |at: Option<&(EntityId, bool)>, k: usize| !closed && at.copied() == ends[k];
            let start = is_end(run.first(), 0);
            let end = is_end(run.last(), 1);
            let mut caps = [
                if start { s.caps[0] } else { new_cap },
                if end { s.caps[1] } else { new_cap },
            ];
            let mut side = s.side;
            // (Alone, a curve goes by how it is stored.)
            let turned = matches!(run, [(_, false)]);
            if turned {
                side = side.flipped();
                caps.reverse();
            }
            let along: Vec<EntityId> = run.iter().map(|(c, _)| *c).collect();
            let mut made = s.made.clone();
            made.curves.retain(|part, _| match *part {
                SweepPart::Along { of, .. } | SweepPart::CarriedOn { of, .. } => {
                    along.contains(&of)
                }
                SweepPart::Mitre { after, .. } => along
                    .split_last()
                    .is_some_and(|(_, but)| but.contains(&after)),
                SweepPart::Cap { last } => !turned && if last { end } else { start },
            });
            let used = doc.defining_points(made.curves.values().copied());
            made.points.retain(|_, p| used.contains(p));
            Sweep {
                source: along,
                side,
                caps,
                made,
                ..s.clone()
            }
        })
        .collect()
}

/// The sweeps of `doc` that copying `curves` copies as sweeps: all of whose path is among them,
/// or of one whose path was drawn for it, each stretch of runs that is. (Not one that can't be made as it is, too wide for its path now: its lines, which are from
/// before, are copied plain.)
pub(crate) fn along_copied(doc: &Document, curves: &BTreeSet<EntityId>) -> Vec<(SweepId, Sweep)> {
    let mut out = Vec::new();
    for (id, s) in doc.sweeps() {
        let taken: BTreeSet<EntityId> = (s.source.iter().copied())
            .filter(|c| curves.contains(c))
            .collect();
        if taken.is_empty() || !drift_geom::sweeps::can_be_made(doc, s) {
            continue;
        }
        if s.source.iter().all(|c| taken.contains(c)) {
            out.push((id, s.clone()));
        } else if s.own_path {
            // (Runs of the trim picked, not only their path.)
            let picked: BTreeSet<EntityId> = (s.made.curves.iter())
                .filter(|(_, c)| curves.contains(c))
                .filter_map(|(part, _)| run_of(doc, s, *part))
                .filter(|c| taken.contains(c))
                .collect();
            out.extend(pieces_of(doc, s, &picked).into_iter().map(|p| (id, p)));
        }
    }
    out
}

/// A copy in `dst` of `s`, a sweep of `src`, along the copies of its path that `curves` gives, of
/// `profile` (a block of `dst`, and one of its sets), made there with each line looking as the
/// one it is a copy of (on the layer of `dst` that `layer` gives). None where not all of its path
/// was copied, or nothing can be made.
pub(crate) fn copy_sweep(
    src: &Document,
    s: &Sweep,
    dst: &mut Document,
    curves: &dyn Fn(EntityId) -> Option<EntityId>,
    (profile, set): (BlockId, u32),
    mirrored: bool,
    layer: &mut dyn FnMut(&mut Document, LayerId) -> LayerId,
) -> Option<SweepId> {
    let source: Vec<EntityId> = s.source.iter().map(|c| curves(*c)).collect::<Option<_>>()?;
    let (side, turned) = match mirrored {
        true => crate::offsets::mirrored_side(dst, &source, s.side),
        false => (s.side, false),
    };
    let [start, end] = s.caps;
    let copy = Sweep {
        side,
        caps: if turned { [end, start] } else { s.caps },
        profile,
        set,
        made: Default::default(),
        source,
        ..s.clone()
    };
    let id = dst.add_sweep(copy).ok()?;
    drift_geom::sweeps::regenerate_some(dst, &[id].into());
    let made = dst.sweep(id)?.made.curves.clone();
    if made.is_empty() {
        dst.remove_sweep(id);
        return None;
    }
    for (part, of) in &s.made.curves {
        let copy = part.along(curves).and_then(|p| made.get(&p));
        if let (Some(&copy), Some(of)) = (copy, src.get(*of)) {
            let to = layer(dst, of.layer);
            let _ = dst.set_entity_layer(copy, to);
            dst.set_style(copy, of.style);
            let _ = dst.set_appearance(copy, of.appearance);
        }
    }
    Some(id)
}

#[cfg(test)]
#[path = "sweeps_tests.rs"]
mod tests;
