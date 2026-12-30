//! Sweeps in the editor (#1013): what is a sweep's, picking one whole, Detach, and putting
//! right on opening what an older build edited. Nothing makes a sweep here yet, and none
//! follows an edit while it is made (that is the next slice): what a file holds is kept whole.
//!
//! The geometry is `drift_geom::sweeps`; the record is `drift_core::Sweep`.

use std::collections::BTreeSet;

use drift_core::{EntityId, SweepId, ViewThing};

use crate::editor::Editor;

/// Why what a sweep made can't be edited by itself.
pub(crate) const FOLLOWS: &str =
    "A sweep's lines follow its path and profile: change those, or Detach the sweep";

impl Editor {
    /// The sweep an entity is a curve (or a point) of.
    pub fn sweep_of(&self, id: EntityId) -> Option<SweepId> {
        if !self.doc.has_sweeps() {
            return None;
        }
        self.wall_owners().sweep(id)
    }

    /// What picking a sweep selects: every curve of it.
    pub fn sweep_pick_set(&self, s: SweepId) -> BTreeSet<EntityId> {
        self.doc
            .sweep(s)
            .map(|s| s.made.curves.values().copied().collect())
            .unwrap_or_default()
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
            let own = self.sweep_pick_set(*s);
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

#[cfg(test)]
#[path = "sweeps_tests.rs"]
mod tests;
