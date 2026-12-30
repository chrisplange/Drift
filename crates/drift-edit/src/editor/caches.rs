//! Letting go of the big caches of a drawing waiting in a tab behind (#766).

use super::*;

impl Editor {
    /// Let go of what is big and quickly made again: the scene index, the curves and maps the
    /// fills look their areas up in, and the underlays' indexes. The document, the undo
    /// history and the picks stay.
    ///
    /// So do the closed areas, the fills' shapes and the analysis: small, and slow to find
    /// again. (Measured on 70,000 curves: what goes is about 100 MB and takes 0.3 s to make
    /// again; those are under 50 MB and take over 2 s.)
    ///
    /// Call [`wake`](Self::wake) before the drawing is worked on again. False, with nothing
    /// let go, in the middle of an edit.
    pub fn rest(&mut self) -> bool {
        if self.doc.in_transaction() {
            return false;
        }
        // (An edit's fills still to follow it would need the index again.)
        self.settle_areas();
        self.index = SceneIndex::default();
        self.solid_cache.take();
        self.kept_picks = None;
        self.many_box = None;
        if let Some(c) = self.overlap_cache.get_mut() {
            c.rest();
        }
        self.area_maps.take();
        self.chain_cache.take();
        self.underlay_cache = Default::default();
        true
    }

    /// Ready to be worked on again after [`rest`](Self::rest): the index is made again now,
    /// the rest when it is first asked for.
    pub fn wake(&mut self) {
        self.sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_sketches::big_drawing;

    /// Rooms with arcs, circles, lines across them and solid fills.
    fn rooms() -> Editor {
        let mut ed = Editor::new(Document::new());
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &big_drawing(12));
        ed.commit_import("Import");
        ed.settle_areas();
        ed
    }

    /// What the canvas and the panels read, made with what `rest` lets go of. (Compared by value: some
    /// of it is in hash maps, whose order differs from one to the next.)
    #[derive(PartialEq)]
    struct Found {
        /// The areas, the fills' shapes and the curve under a point, as text.
        text: [String; 3],
        stack: std::rc::Rc<crate::stack::Stack>,
        overlapping: Vec<EntityId>,
        converged: bool,
        dof: Option<usize>,
        conflicts: usize,
        definitions: BTreeMap<EntityId, String>,
    }

    fn found(ed: &mut Editor) -> Found {
        let text = [
            format!("{:?}", ed.regions()),
            format!("{:?}", ed.fill_shapes()),
            format!(
                "{:?}",
                ed.index.pick(DVec2::new(1200.0, 0.0), 5.0, |_| true)
            ),
        ];
        let stack = ed.stack();
        let a = ed.analysis();
        Found {
            text,
            stack,
            overlapping: ed.overlapping().to_vec(),
            converged: a.converged,
            dof: a.dof,
            conflicts: a.conflicts.len(),
            definitions: a
                .definitions
                .iter()
                .map(|(id, d)| (*id, format!("{d:?}")))
                .collect(),
        }
    }

    /// Move the first room's corner, and what its fill did about it.
    fn move_a_corner(ed: &mut Editor) {
        let corner = ed
            .doc
            .iter()
            .find(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id)
            .expect("a point");
        let at = ed.doc.point(corner).expect("its place");
        assert!(ed.move_point_to(corner, at + DVec2::new(-90.0, -60.0)));
        ed.settle_areas();
    }

    #[test]
    fn a_rested_drawing_finds_the_same_things_again() {
        let mut ed = rooms();
        ed.select_all();
        let (picked, steps) = (ed.selection.clone(), ed.history.undo_depth());
        assert!(ed.doc.fills().count() > 0 && !picked.is_empty());
        let before = found(&mut ed);
        let doc = ed.doc.clone();
        assert!(ed.rest());
        assert!(
            ed.index
                .pick(DVec2::new(1200.0, 0.0), 5.0, |_| true)
                .is_none()
        );
        ed.wake();
        // (The fills' shapes afresh, from the maps and curves let go.)
        ed.forget_fill_shapes();
        assert!(found(&mut ed) == before);
        assert_eq!(ed.doc, doc);
        assert_eq!(ed.selection, picked);
        assert_eq!(ed.history.undo_depth(), steps);
    }

    /// An edit, its undo and its redo go as they would have without the rest between.
    #[test]
    fn edits_after_a_rest_go_as_without_it() {
        let (mut kept, mut rested) = (rooms(), rooms());
        for ed in [&mut kept, &mut rested] {
            found(ed);
            move_a_corner(ed);
        }
        assert!(rested.rest());
        rested.wake();
        for step in 0..3 {
            for ed in [&mut kept, &mut rested] {
                match step {
                    0 => assert!(ed.undo()),
                    1 => assert!(ed.redo()),
                    _ => move_a_corner(ed),
                }
            }
            assert_eq!(kept.doc, rested.doc, "step {step}");
            assert!(found(&mut kept) == found(&mut rested), "step {step}");
        }
    }

    #[test]
    fn nothing_is_let_go_in_the_middle_of_an_edit() {
        let mut ed = rooms();
        found(&mut ed);
        ed.doc.begin();
        assert!(!ed.rest());
        assert!(ed.index.is_current(&ed.doc));
    }
}
