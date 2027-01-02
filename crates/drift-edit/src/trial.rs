//! Trying an edit on a copy of the drawing, which may then take its place (#1068).
//!
//! An editor knows more of its drawing than the document says: where each fill and room was
//! last found, so that they follow the curves round them, and which arrays couldn't be made. A
//! copy without that would do otherwise than the drawing itself, so it goes with it, both ways.

use drift_core::Transaction;

use crate::editor::Editor;

impl Editor {
    /// Make this editor, a new one, a copy of `live` to try edits on: its drawing, its
    /// preferences, and what it knows of its fills, rooms and arrays. `live` has
    /// [settled](Editor::settle_areas) what its last edit left to follow.
    pub fn try_on(&mut self, live: &Editor) {
        self.doc = live.doc.clone();
        self.prefs = live.prefs.clone();
        self.know_as(live);
    }

    /// Take the drawing of `tried`, a copy of this one ([`try_on`](Self::try_on)) that has made
    /// the edit `step` since, in place of this one: what `step` did is done, as an undo step.
    /// Which layer is current stays as it is here, unless the step says.
    pub fn take_over(&mut self, tried: Editor, step: Transaction) {
        let layer = self.doc.current_layer();
        let keeps = !step.sets_current_layer();
        self.doc = tried.doc.clone();
        if keeps && self.doc.layer(layer).is_some() {
            let _ = self.doc.set_current_layer_unrecorded(layer);
        }
        self.history.push(step);
        self.know_as(&tried);
    }

    /// Know of this drawing, the same as `other`'s, what `other` does.
    fn know_as(&mut self, other: &Editor) {
        self.last_fill_shapes = other.last_fill_shapes.clone();
        self.arrays_unmade = other.arrays_unmade.clone();
        // (As after an undo: found from the drawing as it is, for the next edit to go by.)
        self.fill_crossed.clear();
        self.refresh_shape_fills();
        self.fill_shapes();
        self.sync();
    }
}
