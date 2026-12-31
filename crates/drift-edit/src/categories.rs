//! The drawing's categories as they are edited (#1020): made, named, given a height, put in
//! order, combined and deleted, and given to blocks, each one undo step.

use drift_core::{BlockId, Category, CategoryId, Height, Kind};

use crate::editor::{EditError, Editor};

/// What a height's two fields say when nothing can be made of them.
const BELOW: &str = "A height can't be less than 0";

impl Editor {
    /// A new category at the end of the list, with no height. `name` is made one of its own
    /// if another has it.
    pub fn add_category(&mut self, name: &str) -> CategoryId {
        self.doc.begin();
        let id = self.doc.add_category(Category::new(name, None));
        self.commit("Add category");
        id
    }

    /// Rename a category. A name another has is made one of its own; a blank one changes
    /// nothing. Whether it changed.
    pub fn rename_category(&mut self, id: CategoryId, name: &str) -> bool {
        let Some(was) = self.doc.category(id).cloned() else {
            return false;
        };
        if name.trim().is_empty() || name.trim() == was.name {
            return false;
        }
        self.doc.begin();
        let name = name.trim().to_owned();
        self.doc.set_category(id, Category { name, ..was });
        self.commit("Rename category")
    }

    /// A height from its two fields as typed, lengths in the drawing's units: where the
    /// bottom is above the floor (nothing typed: on it) and how far up it goes. No height
    /// typed is no height at all.
    pub fn stands_typed(&self, bottom: &str, height: &str) -> Result<Option<Height>, EditError> {
        if height.trim().is_empty() {
            return Ok(None);
        }
        let length = |text: &str| -> Result<f64, EditError> {
            Ok(self.evaluate_text(text, Kind::Length)?.value)
        };
        let bottom = match bottom.trim() {
            "" => 0.0,
            typed => length(typed)?,
        };
        let h = Height {
            bottom,
            height: length(height)?,
        };
        if h.is_valid() {
            Ok(Some(h))
        } else {
            Err(EditError::Invalid(BELOW.into()))
        }
    }

    /// Set how high a category's things are (those whose block doesn't say), or that it has
    /// no height.
    pub fn set_category_height(&mut self, id: CategoryId, height: Option<Height>) -> bool {
        let Some(was) = self.doc.category(id).cloned() else {
            return false;
        };
        if was.height == height || height.is_some_and(|h| !h.is_valid()) {
            return false;
        }
        self.doc.begin();
        self.doc.set_category(id, Category { height, ..was });
        self.commit("Category height")
    }

    /// Move a category to `index` in the list (0 first).
    pub fn move_category(&mut self, id: CategoryId, index: usize) -> bool {
        let list: Vec<CategoryId> = self.doc.categories().map(|(c, _)| c).collect();
        let at = list.iter().position(|c| *c == id);
        if at.is_none() || at == Some(index.min(list.len().saturating_sub(1))) {
            return false;
        }
        self.doc.begin();
        self.doc.reorder_category(id, index);
        self.commit("Reorder categories")
    }

    /// Delete a category. Its blocks are then of none.
    pub fn delete_category(&mut self, id: CategoryId) -> bool {
        if self.doc.category(id).is_none() {
            return false;
        }
        self.doc.begin();
        self.doc.remove_category(id);
        self.commit("Delete category")
    }

    /// Combine `from` into `into`: its blocks become `into`'s, which keeps its own name,
    /// height and place, and `from` goes.
    pub fn merge_category(&mut self, from: CategoryId, into: CategoryId) -> bool {
        if from == into || self.doc.category(from).is_none() || self.doc.category(into).is_none() {
            return false;
        }
        self.doc.begin();
        self.doc.merge_category(from, into);
        self.commit("Combine categories")
    }

    /// Give blocks a category, or none. How many changed.
    pub fn set_blocks_category(&mut self, blocks: &[BlockId], to: Option<CategoryId>) -> usize {
        let to = to.filter(|c| self.doc.category(*c).is_some());
        let changed: Vec<BlockId> = blocks
            .iter()
            .copied()
            .filter(|b| self.doc.block(*b).is_some_and(|b| b.category != to))
            .collect();
        if changed.is_empty() {
            return 0;
        }
        self.doc.begin();
        for b in &changed {
            self.doc.set_block_category(*b, to);
        }
        self.commit("Block category");
        changed.len()
    }

    /// Set how high a block is where that isn't its category's, or leave it to its category.
    pub fn set_block_height(&mut self, block: BlockId, height: Option<Height>) -> bool {
        let Some(mut b) = self.doc.block(block).cloned() else {
            return false;
        };
        if b.height == height || height.is_some_and(|h| !h.is_valid()) {
            return false;
        }
        b.height = height;
        self.doc.begin();
        self.doc.set_block(block, b);
        self.commit("Block height")
    }

    /// The categories no block is of.
    pub fn unused_categories(&self) -> Vec<CategoryId> {
        let all = self.doc.categories().map(|(id, _)| id);
        all.filter(|id| self.doc.category_uses(*id) == 0).collect()
    }

    /// Delete the categories no block is of. How many went.
    pub fn purge_unused_categories(&mut self) -> usize {
        let unused = self.unused_categories();
        if unused.is_empty() {
            return 0;
        }
        self.doc.begin();
        for id in &unused {
            self.doc.remove_category(*id);
        }
        self.commit("Purge categories");
        unused.len()
    }

    /// Pick every copy of every block of a category (and nothing else). How many.
    pub fn select_category(&mut self, id: CategoryId) -> usize {
        let of: std::collections::BTreeSet<drift_core::InstanceId> = (self.doc.instances())
            .filter(|(_, i)| self.doc.category_of(i) == Some(id))
            .map(|(copy, _)| copy)
            .collect();
        if self.edit_scope().is_some() {
            self.out.notice = Some("Finish editing to pick the copies".into());
            return 0;
        }
        let n = of.len();
        self.selection.clear();
        self.selected_instances = of;
        n
    }

    /// The category of each of `blocks`, if they share one: `Some(None)` for none at all,
    /// `None` where they differ (or there are no blocks).
    pub fn common_category(&self, blocks: &[BlockId]) -> Option<Option<CategoryId>> {
        let mut of = blocks
            .iter()
            .filter_map(|b| self.doc.block(*b).map(|b| b.category));
        let first = of.next()?;
        of.all(|c| c == first).then_some(first)
    }

    /// How many copies there are of the blocks of a category.
    pub fn category_copies(&self, id: CategoryId) -> usize {
        let of = |i: &drift_core::Instance| self.doc.category_of(i) == Some(id);
        self.doc.instances().filter(|(_, i)| of(i)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{Block, DVec2, Document};

    fn names(ed: &Editor) -> Vec<String> {
        (ed.doc.categories()).map(|(_, c)| c.name.clone()).collect()
    }

    fn block(ed: &mut Editor, name: &str) -> BlockId {
        ed.doc.add_block(Block {
            name: name.into(),
            ..Default::default()
        })
    }

    /// A category of the user's own: made, given three blocks at once, renamed, combined
    /// into another and deleted, each one undo step.
    #[test]
    fn a_category_is_made_given_blocks_renamed_combined_and_deleted() {
        let mut ed = Editor::new(Document::new());
        let blocks = ["A", "B", "C"].map(|n| block(&mut ed, n));
        ed.commit("Blocks");
        let steps = |ed: &Editor| ed.history.undo_depth();
        let start = steps(&ed);

        let gear = ed.add_category("Equipment");
        let more = ed.add_category("equipment");
        assert_eq!(names(&ed), ["Equipment", "equipment 2"]);
        assert_eq!(steps(&ed), start + 2);

        assert_eq!(ed.set_blocks_category(&blocks, Some(gear)), 3);
        assert_eq!(ed.set_blocks_category(&blocks, Some(gear)), 0, "already");
        assert_eq!(steps(&ed), start + 3);
        assert_eq!(ed.common_category(&blocks), Some(Some(gear)));
        assert_eq!(ed.doc.category_uses(gear), 3);
        ed.undo();
        assert_eq!(ed.common_category(&blocks), Some(None));
        ed.redo();

        assert!(ed.rename_category(gear, " Machines "));
        assert!(!ed.rename_category(gear, "Machines"));
        assert!(!ed.rename_category(gear, "  "));
        assert_eq!(names(&ed), ["Machines", "equipment 2"]);

        assert!(ed.move_category(more, 0));
        assert!(!ed.move_category(more, 0));
        assert_eq!(names(&ed), ["equipment 2", "Machines"]);

        assert!(ed.merge_category(gear, more));
        assert_eq!(names(&ed), ["equipment 2"]);
        assert_eq!(ed.common_category(&blocks), Some(Some(more)));
        ed.undo();
        assert_eq!(names(&ed), ["equipment 2", "Machines"]);
        assert_eq!(ed.common_category(&blocks), Some(Some(gear)));

        assert!(ed.delete_category(gear));
        assert_eq!(ed.common_category(&blocks), Some(None));
        ed.undo();
        assert_eq!(ed.common_category(&blocks), Some(Some(gear)));

        // Purge takes those no block is of, in one step.
        ed.add_category("Spare");
        assert_eq!(ed.unused_categories().len(), 2);
        assert_eq!(ed.purge_unused_categories(), 2);
        assert_eq!(names(&ed), ["Machines"]);
        assert_eq!(ed.purge_unused_categories(), 0);
        ed.undo();
        assert_eq!(names(&ed).len(), 3);
    }

    /// Heights are typed as lengths in the drawing's units; no height typed is none.
    #[test]
    fn heights_are_typed_in_the_drawings_units() {
        let mut ed = Editor::new(Document::new());
        let shelf = ed.add_category("Shelves");
        let typed = |ed: &Editor, bottom: &str, height: &str| {
            let h = ed.stands_typed(bottom, height);
            h.map(|h| h.map(|h| (h.bottom, h.top())))
        };
        assert_eq!(typed(&ed, "", "").unwrap(), None);
        assert_eq!(typed(&ed, "1400", "").unwrap(), None);
        assert_eq!(typed(&ed, "", "900").unwrap(), Some((0.0, 900.0)));
        assert_eq!(typed(&ed, "1400", "700").unwrap(), Some((1400.0, 2100.0)));
        assert_eq!(
            typed(&ed, "1.4 m", "70 cm").unwrap(),
            Some((1400.0, 2100.0))
        );
        assert!(typed(&ed, "0", "-5").is_err());
        assert!(typed(&ed, "0", "tall").is_err());

        let high = ed.stands_typed("1400", "700").unwrap();
        assert!(ed.set_category_height(shelf, high));
        assert!(!ed.set_category_height(shelf, high), "already");
        assert_eq!(ed.doc.category(shelf).unwrap().height, high);
        // A block's own comes before it; cleared, the category's shows again.
        let b = block(&mut ed, "Shelf");
        ed.set_blocks_category(&[b], Some(shelf));
        ed.place_instance(b, DVec2::ZERO, 0.0, false);
        let copy_top = |ed: &Editor| {
            let copy = ed.doc.instances().next().unwrap().1;
            ed.doc.copy_height(copy).map(|h| h.top())
        };
        assert_eq!(copy_top(&ed), Some(2100.0));
        assert!(ed.set_block_height(b, Some(Height::to(300.0))));
        assert_eq!(copy_top(&ed), Some(300.0));
        assert!(ed.set_block_height(b, None));
        assert_eq!(copy_top(&ed), Some(2100.0));
        assert_eq!(ed.category_copies(shelf), 1);

        // In feet and inches.
        ed.doc.set_units(drift_core::Units::architectural());
        assert_eq!(typed(&ed, "", "3'").unwrap(), Some((0.0, 914.4)));
    }
}
