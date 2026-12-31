//! The drawing's categories, and the blocks that are of them.

use super::*;
use crate::{Block, Category, CategoryId, Height, Instance};

impl Document {
    /// The drawing's categories, in the order of its list.
    pub fn categories(&self) -> impl Iterator<Item = (CategoryId, &Category)> {
        let mut all: Vec<(CategoryId, &Category)> =
            self.categories.iter().map(|(id, c)| (*id, c)).collect();
        all.sort_by_key(|(id, c)| (c.order, *id));
        all.into_iter()
    }

    pub fn category(&self, id: CategoryId) -> Option<&Category> {
        self.categories.get(&id)
    }

    /// The category with this name, whatever its letters' case.
    pub fn category_called(&self, name: &str) -> Option<CategoryId> {
        let name = name.trim().to_lowercase();
        let mut found = self.categories();
        found
            .find(|(_, c)| c.name.to_lowercase() == name)
            .map(|(id, _)| id)
    }

    /// `name`, or `name 2`, `name 3`... if a category other than `but` has it.
    fn free_category_name(&self, name: &str, but: Option<CategoryId>) -> String {
        let name = match name.trim() {
            "" => "Category",
            n => n,
        };
        std::iter::once(name.to_owned())
            .chain((2..).map(|n| format!("{name} {n}")))
            .find(|n| self.category_called(n).is_none_or(|id| Some(id) == but))
            .unwrap_or_default()
    }

    /// `category` as the drawing keeps it: a name of its own, and no height that can't be one.
    fn kept_category(&self, mut category: Category, id: Option<CategoryId>) -> Category {
        category.name = self.free_category_name(&category.name, id);
        category.height = category.height.filter(Height::is_valid);
        category
    }

    /// Add a category, at the end of the list. A name that is blank, or that another has, is
    /// made one of its own.
    pub fn add_category(&mut self, category: Category) -> CategoryId {
        let mut category = self.kept_category(category, None);
        let last = self.categories.values().map(|c| c.order + 1).max();
        category.order = last.unwrap_or(0);
        let id = CategoryId(self.next_drafting());
        self.touch_key(Key::Categories);
        self.categories.insert(id, category);
        id
    }

    /// The category called `name`, added (with `height`) if the drawing has none.
    pub fn category_or_add(&mut self, name: &str, height: Option<Height>) -> CategoryId {
        match self.category_called(name) {
            Some(id) => id,
            None => self.add_category(Category::new(name, height)),
        }
    }

    /// Add a category with a known id and place in the list (loading a file).
    pub fn insert_category(&mut self, id: CategoryId, category: Category) {
        self.next_drafting_id = self.next_drafting_id.max(id.0.saturating_add(1));
        let category = self.kept_category(category, Some(id));
        self.touch_key(Key::Categories);
        self.categories.insert(id, category);
    }

    /// Change a category: its name, its height or its place in the list.
    pub fn set_category(&mut self, id: CategoryId, category: Category) {
        if !self.categories.contains_key(&id) {
            return;
        }
        let category = self.kept_category(category, Some(id));
        if self.categories.get(&id) != Some(&category) {
            self.touch_key(Key::Categories);
            self.categories.insert(id, category);
        }
    }

    /// Move a category to `index` in the list (0 first).
    pub fn reorder_category(&mut self, id: CategoryId, index: usize) {
        let mut list: Vec<CategoryId> = self.categories().map(|(c, _)| c).collect();
        let Some(from) = list.iter().position(|c| *c == id) else {
            return;
        };
        list.remove(from);
        list.insert(index.min(list.len()), id);
        for (rank, c) in list.into_iter().enumerate() {
            if let Some(mut category) = self.categories.get(&c).cloned() {
                category.order = i32::try_from(rank).unwrap_or(i32::MAX);
                self.set_category(c, category);
            }
        }
    }

    /// Take a category off the list. Its blocks are then of none.
    pub fn remove_category(&mut self, id: CategoryId) {
        self.move_blocks(id, None);
        if self.categories.contains_key(&id) {
            self.touch_key(Key::Categories);
            self.categories.remove(&id);
        }
    }

    /// Make every block of `from` one of `into`, and take `from` off the list. `into` keeps
    /// its own name, height and place.
    pub fn merge_category(&mut self, from: CategoryId, into: CategoryId) {
        if from == into || !self.categories.contains_key(&into) {
            return;
        }
        self.move_blocks(from, Some(into));
        if self.categories.contains_key(&from) {
            self.touch_key(Key::Categories);
            self.categories.remove(&from);
        }
    }

    fn move_blocks(&mut self, from: CategoryId, to: Option<CategoryId>) {
        let of: Vec<BlockId> = self
            .blocks()
            .filter(|(_, b)| b.category == Some(from))
            .map(|(id, _)| id)
            .collect();
        for id in of {
            self.set_block_category(id, to);
        }
    }

    /// Give a block a category (one of the drawing's), or none.
    pub fn set_block_category(&mut self, block: BlockId, category: Option<CategoryId>) {
        let category = category.filter(|c| self.categories.contains_key(c));
        if let Some(mut b) = self.block(block).cloned()
            && b.category != category
        {
            b.category = category;
            self.set_block(block, b);
        }
    }

    /// Make `block`, which is of the drawing `from`, one for this drawing: of this drawing's
    /// category of the same name, which is added (as `from` has it) if there is none. As
    /// it is here it keeps: the category here keeps its own height.
    pub fn bring_category(&mut self, from: &Document, block: &mut Block) {
        let was = block.category.take().and_then(|id| from.category(id));
        if let Some(was) = was {
            block.category = Some(self.category_or_add(&was.name, was.height));
        }
    }

    /// How many blocks are of a category.
    pub fn category_uses(&self, id: CategoryId) -> usize {
        self.blocks()
            .filter(|(_, b)| b.category == Some(id))
            .count()
    }

    /// The category a copy is of: its block's.
    pub fn category_of(&self, copy: &Instance) -> Option<CategoryId> {
        self.block(copy.block)?.category
    }

    /// How high a copy is, from the nearest that says: the type it shows, its block, its
    /// block's category.
    pub fn copy_height(&self, copy: &Instance) -> Option<Height> {
        let block = self.block(copy.block)?;
        let of_type = block
            .type_of(copy.set)
            .and_then(|t| block.sets.get(&t))
            .and_then(|s| s.height);
        of_type
            .or(block.height)
            .or_else(|| self.category(block.category?)?.height)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Block, Category, DVec2, Document, Height, History, Instance, ValueSet};

    fn named(doc: &Document) -> Vec<&str> {
        doc.categories().map(|(_, c)| c.name.as_str()).collect()
    }

    #[test]
    fn categories_keep_names_of_their_own_and_their_order() {
        let mut doc = Document::new();
        let a = doc.add_category(Category::new(" Furniture ", Some(Height::to(750.0))));
        let b = doc.add_category(Category::new("furniture", None));
        let c = doc.add_category(Category::new("", None));
        assert_eq!(named(&doc), ["Furniture", "furniture 2", "Category"]);
        assert_eq!(doc.category_called("FURNITURE"), Some(a));
        assert_eq!(doc.category_or_add("Furniture", None), a);
        // Renamed to another's name, it gets one of its own; to its own, it keeps it.
        doc.set_category(c, Category::new("Furniture", None));
        assert_eq!(doc.category(c).unwrap().name, "Furniture 3");
        let mut same = doc.category(b).unwrap().clone();
        same.height = Some(Height::to(10.0));
        doc.set_category(b, same);
        assert_eq!(doc.category(b).unwrap().name, "furniture 2");
        // A height that can't be one is none.
        let upside_down = Height::between(900.0, 100.0);
        doc.set_category(b, Category::new("Rugs", Some(upside_down)));
        assert_eq!(doc.category(b).unwrap().height, None);
        let not_a_number = Height::to(f64::NAN);
        assert!(!not_a_number.is_valid());
    }

    #[test]
    fn deleting_and_merging_move_the_blocks_and_undo_as_one_step() {
        let mut doc = Document::new();
        let furniture = doc.add_category(Category::new("Furniture", Some(Height::to(750.0))));
        let seating = doc.add_category(Category::new("Seating", Some(Height::to(450.0))));
        let block = |doc: &mut Document, name: &str, category| {
            doc.add_block(Block {
                name: name.into(),
                category: Some(category),
                ..Default::default()
            })
        };
        let (bed, chair) = (
            block(&mut doc, "Bed", furniture),
            block(&mut doc, "Chair", seating),
        );
        doc.commit("Made");
        let mut history = History::default();
        assert_eq!(doc.category_uses(seating), 1);

        // Merged: the chair is furniture, at furniture's height, and Seating is gone.
        doc.begin();
        doc.merge_category(seating, furniture);
        history.push(doc.commit("Merge"));
        assert_eq!(named(&doc), ["Furniture"]);
        assert_eq!(doc.block(chair).unwrap().category, Some(furniture));
        assert_eq!(doc.category_uses(furniture), 2);
        assert!(history.undo(&mut doc));
        assert_eq!(named(&doc), ["Furniture", "Seating"]);
        assert_eq!(doc.block(chair).unwrap().category, Some(seating));

        // Deleted: its blocks are of none.
        doc.begin();
        doc.remove_category(furniture);
        history.push(doc.commit("Delete"));
        assert_eq!(doc.block(bed).unwrap().category, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc.block(bed).unwrap().category, Some(furniture));
        // A category the drawing doesn't have can't be given.
        doc.set_block_category(bed, Some(crate::CategoryId(9999)));
        assert_eq!(doc.block(bed).unwrap().category, None);
    }

    #[test]
    fn a_copy_is_as_high_as_the_nearest_that_says() {
        let mut doc = Document::new();
        let casework = doc.add_category(Category::new("Casework", Some(Height::to(900.0))));
        let tall = ValueSet {
            name: "Tall".into(),
            height: Some(Height::to(2100.0)),
            ..Default::default()
        };
        let base = ValueSet {
            name: "Base".into(),
            ..Default::default()
        };
        // (A copy's own values, of the tall type.)
        let own = ValueSet {
            base: Some(1),
            ..Default::default()
        };
        let cabinet = doc.add_block(Block {
            name: "Cabinet".into(),
            category: Some(casework),
            sets: [(1, tall), (2, base), (3, own)].into(),
            ..Default::default()
        });
        let high = |doc: &Document, set| {
            let copy = Instance {
                set,
                ..Instance::new(cabinet, DVec2::ZERO)
            };
            doc.copy_height(&copy).map(|h| (h.bottom, h.top()))
        };
        // The type's; with none, the category's.
        assert_eq!(high(&doc, 1), Some((0.0, 2100.0)));
        assert_eq!(high(&doc, 3), Some((0.0, 2100.0)));
        assert_eq!(high(&doc, 2), Some((0.0, 900.0)));
        assert_eq!(high(&doc, 0), Some((0.0, 900.0)));
        // The block's own comes before its category's, as a pair.
        let mut block = doc.block(cabinet).unwrap().clone();
        block.height = Some(Height::between(1400.0, 2100.0));
        doc.set_block(cabinet, block);
        assert_eq!(high(&doc, 2), Some((1400.0, 2100.0)));
        assert_eq!(high(&doc, 1), Some((0.0, 2100.0)));
        // Without a category or a height of its own, it has none.
        let plain = doc.add_block(Block::default());
        assert_eq!(doc.copy_height(&Instance::new(plain, DVec2::ZERO)), None);
    }
}
