//! Blocks and their placed copies.

use super::*;

impl Document {
    pub fn blocks(&self) -> impl Iterator<Item = (BlockId, &Block)> {
        self.blocks.iter().map(|(id, b)| (*id, b))
    }

    pub fn block(&self, id: BlockId) -> Option<&Block> {
        self.blocks.get(&id)
    }

    pub fn block_named(&self, name: &str) -> Option<BlockId> {
        self.blocks
            .iter()
            .find(|(_, b)| b.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id)
    }

    /// `block` as the drawing keeps it: of one of its own categories, or of none (a block
    /// from another drawing comes by [`bring_category`](Self::bring_category)).
    fn kept_block(&self, mut block: Block) -> Block {
        block.category = block.category.filter(|c| self.category(*c).is_some());
        block
    }

    pub fn add_block(&mut self, block: Block) -> BlockId {
        let block = self.kept_block(block);
        let id = BlockId(self.next_drafting());
        self.touch_key(Key::Block(id));
        self.blocks.insert(id, block);
        self.follow_block(id);
        id
    }

    /// Insert a block with a known id (loading a file).
    pub fn insert_block(&mut self, id: BlockId, block: Block) {
        let block = self.kept_block(block);
        self.next_drafting_id = self.next_drafting_id.max(id.0 + 1);
        self.touch_key(Key::Block(id));
        self.blocks.insert(id, block);
        self.follow_block(id);
    }

    /// Change a block's definition: every copy updates.
    pub fn set_block(&mut self, id: BlockId, block: Block) {
        let block = self.kept_block(block);
        if self.blocks.get(&id).is_some_and(|b| *b != block) {
            // (A type that goes takes what legends say of it along: the next one made can have its
            // number.)
            let types = |b: &Block| -> BTreeSet<u32> { b.types().iter().map(|t| t.0).collect() };
            let had = self.blocks.get(&id).map(types).unwrap_or_default();
            let gone: BTreeSet<u32> = had.difference(&types(&block)).copied().collect();
            self.touch_key(Key::Block(id));
            self.blocks.insert(id, block);
            self.follow_block(id);
            self.settle_swept_sets(id);
            if !gone.is_empty() {
                self.forget_in_legends(|k| {
                    use crate::LegendKey::Block;
                    matches!(k, Block { block, of: Some(t) } if *block == id && gone.contains(t))
                });
            }
        }
    }

    /// Delete a block and every copy of it, in the model and on sheets. Sweeps of it are
    /// detached.
    pub fn remove_block(&mut self, id: BlockId) {
        let copies: Vec<InstanceId> = self
            .instances
            .iter()
            .filter(|(_, i)| i.block == id)
            .map(|(iid, _)| *iid)
            .collect();
        for i in copies {
            self.remove_instance(i);
        }
        if self.blocks.contains_key(&id) {
            self.detach_sweeps_of(id);
            self.touch_key(Key::Block(id));
            self.blocks.remove(&id);
            // Its symbols on sheets go with it.
            self.settle_sheets();
        }
    }

    pub fn instances(&self) -> impl Iterator<Item = (InstanceId, &Instance)> {
        self.instances.iter().map(|(id, i)| (*id, i))
    }

    pub fn instance(&self, id: InstanceId) -> Option<&Instance> {
        self.instances.get(&id)
    }

    pub(super) fn check_instance(&self, i: &Instance) -> Result<(), DocumentError> {
        if !self.blocks.contains_key(&i.block) {
            return Err(DocumentError::BadName(format!(
                "block {} does not exist",
                i.block
            )));
        }
        if !self.layers.contains_key(&i.layer) {
            return Err(DocumentError::MissingLayer(i.layer));
        }
        if !(i.at.is_finite() && i.angle.is_finite() && i.scale.is_finite() && i.scale > 0.0) {
            return Err(DocumentError::InvalidValue);
        }
        Ok(())
    }

    /// Place a copy of a block (on the current layer).
    pub fn add_instance(&mut self, mut i: Instance) -> Result<InstanceId, DocumentError> {
        i.layer = self.current_layer;
        self.check_instance(&i)?;
        let id = InstanceId(self.next_drafting());
        self.touch_key(Key::Instance(id));
        self.instances.insert(id, i);
        self.follow_copy(id);
        Ok(id)
    }

    /// Insert a copy with a known id (loading a file).
    pub fn insert_instance(&mut self, id: InstanceId, i: Instance) -> Result<(), DocumentError> {
        self.check_instance(&i)?;
        self.next_drafting_id = self.next_drafting_id.max(id.0 + 1);
        self.touch_key(Key::Instance(id));
        self.instances.insert(id, i);
        self.follow_copy(id);
        Ok(())
    }

    pub fn set_instance(&mut self, id: InstanceId, i: Instance) -> Result<(), DocumentError> {
        self.check_instance(&i)?;
        if self.instances.get(&id).is_some_and(|x| *x != i) {
            self.touch_key(Key::Instance(id));
            self.instances.insert(id, i);
            self.follow_copy(id);
        }
        Ok(())
    }

    pub fn remove_instance(&mut self, id: InstanceId) {
        if self.instances.contains_key(&id) {
            self.touch_key(Key::Instance(id));
            self.instances.remove(&id);
            self.follow_copy(id);
        }
    }

    /// The curves and fills a copy is drawn with, in block coordinates: its block's, with
    /// the values the copy shows.
    pub fn drawn_block(&self, i: &Instance) -> Option<(&[BlockItem], &[crate::Fill])> {
        Some(self.blocks.get(&i.block)?.drawn(i.set))
    }

    /// The curves a copy shows, in the world: [`instance_items`](Self::instance_items) less
    /// those its values hide. What is drawn, picked, snapped to and measured.
    pub fn instance_shown(&self, id: InstanceId) -> Vec<BlockItem> {
        let mut items = self.instance_items(id);
        items.retain(|i| !i.hidden);
        items
    }

    /// The text a copy shows, in the world (see [`Instance::apply_text`]).
    pub fn instance_texts(&self, id: InstanceId) -> Vec<crate::SketchText> {
        let Some(i) = self.instances.get(&id) else {
            return Vec::new();
        };
        let Some(b) = self.blocks.get(&i.block) else {
            return Vec::new();
        };
        b.shown_texts().map(|(_, t)| i.apply_text(t)).collect()
    }

    /// A copy's curves in the world, with their style and look, curve for curve with its
    /// block's (those its values hide are marked [`hidden`](BlockItem::hidden)).
    pub fn instance_items(&self, id: InstanceId) -> Vec<BlockItem> {
        let (Some(i), Some(b)) = (
            self.instances.get(&id),
            self.instances
                .get(&id)
                .and_then(|i| self.blocks.get(&i.block)),
        ) else {
            return Vec::new();
        };
        b.drawn(i.set)
            .0
            .iter()
            .map(|item| BlockItem {
                shape: i.apply_shape(&item.shape),
                ..*item
            })
            .collect()
    }
}
