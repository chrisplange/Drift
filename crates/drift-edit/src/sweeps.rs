//! Sweeps in the editor (#1013): keeping them made as the drawing changes
//! ([`Editor::follow_sweeps`], run by every commit and drag step after the offsets and arrays,
//! whose curves can be a sweep's path), what is a sweep's, picking one whole, copies, Detach,
//! and putting right on opening what an older build edited. Nothing makes a sweep here yet.
//!
//! The geometry is `drift_geom::sweeps`; the record is `drift_core::Sweep`.

use std::collections::{BTreeSet, HashSet};

use drift_core::{Amount, BlockId, Document, EntityId, Kind, LayerId, Sweep, SweepId, ViewThing};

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
        self.doc.begin();
        let mut curves: BTreeSet<EntityId> = BTreeSet::new();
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
    /// path was copied (`curves` gives each curve's copy) is a sweep along the copies. A
    /// `mirrored` copy lies on the other side of its path.
    pub(crate) fn copy_sweeps_onto(
        &mut self,
        curves: &dyn Fn(EntityId) -> Option<EntityId>,
        mirrored: bool,
    ) {
        if !self.doc.has_sweeps() {
            return;
        }
        let src = self.doc.clone();
        for (_, s) in src.sweeps() {
            copy_sweep(
                &src,
                s,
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

/// The sweeps of `doc` that copying `curves` copies as sweeps: all of whose path is among them.
/// (Not one that can't be made as it is, too wide for its path now: its lines, which are from
/// before, are copied plain.)
pub(crate) fn along_copied<'a>(
    doc: &'a Document,
    curves: &'a BTreeSet<EntityId>,
) -> impl Iterator<Item = (SweepId, &'a Sweep)> {
    (doc.sweeps())
        .filter(|(_, s)| s.source.iter().all(|c| curves.contains(c)))
        .filter(|(_, s)| drift_geom::sweeps::can_be_made(doc, s))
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
