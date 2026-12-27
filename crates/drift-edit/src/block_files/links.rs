//! Linked files: a block that follows a file, as an XREF does. The block is the file's (the
//! whole drawing, or one block it holds), read into the drawing; when the file changes, the
//! block is put in its own place again from it ([`replace`](super::replace)), so every copy
//! keeps its place, turn, scale, layer, type and values, and what is measured on its curves.
//!
//! The drawing holds the curves as they were last read and needs nothing but itself to open.
//! Watching the file, and finding it again when it has moved, is the app's.

use drift_core::BlockLink;

use super::*;
use crate::editor::EditError;

/// A block of the drawing that follows a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedBlock {
    pub id: BlockId,
    pub name: String,
    pub link: BlockLink,
    /// How many copies of it the drawing has.
    pub copies: usize,
}

impl BlockFile {
    /// The file as a drawing links it: the whole drawing as its plain shape, as it is drawn
    /// there. Its relations, dimensions and variables are the file's own, to change there;
    /// what its values hide isn't part of it. A block the file holds keeps its types and
    /// values.
    pub fn as_linked(mut self) -> Self {
        if let Some(whole) = self.blocks.first_mut().filter(|_| self.whole) {
            let b = &mut whole.block;
            if b.is_parametric() {
                let keep: Vec<bool> = b.items.iter().map(|i| !i.hidden).collect();
                let kept = |of: &mut Vec<u16>, keep: &[bool]| {
                    if of.len() == keep.len() {
                        let mut k = keep.iter();
                        of.retain(|_| k.next().copied().unwrap_or(true));
                    }
                };
                kept(&mut b.item_layers, &keep);
                if b.curve_ids.len() == keep.len() {
                    let mut k = keep.iter();
                    b.curve_ids.retain(|_| k.next().copied().unwrap_or(true));
                }
                b.items.retain(|i| !i.hidden);
                let keep: Vec<bool> = b.fills.iter().map(|f| !f.hidden).collect();
                kept(&mut b.fill_layers, &keep);
                b.fills.retain(|f| !f.hidden);
                for fill in &mut b.fills {
                    fill.shown = None;
                }
                b.sketch = None;
                b.sets.clear();
                b.limits.clear();
                whole.set = AS_DRAWN;
            }
            b.apply_layers();
        }
        self
    }

    /// What a link says to follow the file's `which`th block: nothing for its first (the
    /// whole drawing, or the only block of a block's own file), else the block's name.
    pub fn link_name(&self, which: usize) -> String {
        match self.blocks.get(which) {
            Some(b) if which > 0 => b.block.name.trim().to_owned(),
            _ => String::new(),
        }
    }

    /// Which of the file's blocks `link` follows. An error if the file no longer has it.
    pub fn linked(&self, link: &BlockLink) -> Result<usize, String> {
        let wanted = link.block.trim();
        if wanted.is_empty() {
            return if self.blocks.is_empty() {
                Err("it has nothing to draw".into())
            } else {
                Ok(0)
            };
        }
        // (The whole drawing goes by the file's name, which says nothing of what it is.)
        let held = usize::from(self.whole);
        self.blocks
            .iter()
            .enumerate()
            .skip(held)
            .find(|(_, b)| b.block.name.trim().eq_ignore_ascii_case(wanted))
            .map(|(k, _)| k)
            .ok_or_else(|| format!("it no longer has a block called \u{201c}{wanted}\u{201d}"))
    }
}

impl Editor {
    /// The drawing's blocks that follow files, by name.
    pub fn linked_blocks(&self) -> Vec<LinkedBlock> {
        let mut out: Vec<LinkedBlock> = self
            .doc
            .blocks()
            .filter_map(|(id, b)| {
                Some(LinkedBlock {
                    id,
                    name: b.name.clone(),
                    link: b.link.clone()?,
                    copies: self.doc.instances().filter(|(_, i)| i.block == id).count(),
                })
            })
            .collect();
        out.sort_by_key(|b| (b.name.to_lowercase(), b.id));
        out
    }

    /// Why block `id` can't be changed here: it follows a file, where it is changed.
    pub fn linked_refusal(&self, id: BlockId) -> Option<String> {
        let block = self.doc.block(id)?;
        let link = block.link.as_ref()?;
        Some(format!(
            "\u{201c}{}\u{201d} follows {}: change it in that file, or unlink it first \
             (File \u{2192} Linked files\u{2026})",
            block.name,
            link.file_name()
        ))
    }

    /// [`linked_refusal`](Self::linked_refusal), as an edit's error.
    pub(crate) fn not_linked(&self, id: BlockId) -> Result<(), EditError> {
        match self.linked_refusal(id) {
            Some(why) => Err(EditError::Invalid(why)),
            None => Ok(()),
        }
    }

    /// The block that already follows the file and block `link` names, if the drawing has
    /// one (by the file's full path, or its path from the drawing where both have one).
    pub fn block_linked_to(&self, link: &BlockLink) -> Option<BlockId> {
        let same = |a: &str, b: &str| !a.is_empty() && a == b;
        self.doc
            .blocks()
            .find(|(_, b)| {
                b.link.as_ref().is_some_and(|has| {
                    has.block.trim().eq_ignore_ascii_case(link.block.trim())
                        && (same(&has.path, &link.path) || same(&has.relative, &link.relative))
                })
            })
            .map(|(id, _)| id)
    }

    /// Put a file's block in the drawing as one that follows the file (one undo step): the
    /// block it is, and the set of it to place copies with. The block that already follows
    /// that file is that one, as it is.
    pub fn link_file_block(
        &mut self,
        file: &FileBlock,
        link: BlockLink,
    ) -> Result<(BlockId, u32), String> {
        if let Some(id) = self.block_linked_to(&link) {
            let has = self.doc.block(id).ok_or("that block is gone")?;
            let set = file
                .block
                .type_of(file.set)
                .and_then(|t| has.type_named(&file.block.sets[&t].name))
                .unwrap_or(AS_DRAWN);
            return Ok((id, set));
        }
        self.insert_block_as(file, Some(link))
    }

    /// Work out what drawing block `id` again from `file` does, changing nothing: as
    /// [`plan_block_replacement`](Self::plan_block_replacement), with the file's base point
    /// the block's (the file says where things are), and the block following `link`
    /// afterwards. An error says why it can't be.
    pub fn plan_link_update(
        &self,
        id: BlockId,
        file: &BlockFile,
        link: BlockLink,
    ) -> Result<BlockReplacement, String> {
        let which = file.linked(&link)?;
        let block = file.blocks.get(which).ok_or("it has no such block")?;
        let plan = self.plan_block_replacement(id, block, Some(Placing::ByBasePoint))?;
        Ok(plan.linked(link))
    }

    /// Draw a block again from its file, as `plan` has it (one undo step). Refused when the
    /// drawing has changed since. Returns whether anything changed.
    pub fn update_linked_block(&mut self, plan: &BlockReplacement) -> Result<bool, String> {
        self.replace_block_as(plan, "Update linked file")
    }

    /// Show or hide what was on the layer `name` of the drawing block `id` was made of, in
    /// every copy (one undo step). Returns whether anything changed.
    pub fn show_block_layer(&mut self, id: BlockId, name: &str, shown: bool) -> bool {
        let Some(mut block) = self.doc.block(id).filter(|b| b.has_layers()).cloned() else {
            return false;
        };
        let Some(layer) = block.layers.iter_mut().find(|l| l.name == name) else {
            return false;
        };
        if layer.shown == shown {
            return false;
        }
        layer.shown = shown;
        block.apply_layers();
        self.doc.begin();
        self.doc.set_block(id, block);
        self.commit(if shown {
            "Show linked layer"
        } else {
            "Hide linked layer"
        })
    }

    /// Have block `id` follow `link`, or no file (`None`: it is then a block like any
    /// other, with what it last read). One undo step. Returns whether anything changed.
    pub fn set_block_link(&mut self, id: BlockId, link: Option<BlockLink>) -> bool {
        let Some(mut block) = self.doc.block(id).cloned() else {
            return false;
        };
        if block.link == link {
            return false;
        }
        let label = match (&block.link, &link) {
            (_, None) => "Unlink file",
            (None, _) => "Link file",
            _ => "Relink file",
        };
        block.link = link;
        // (A block of the drawing's own can be changed here, which its layers wouldn't
        // follow: it shows all it holds, and has none.)
        if block.link.is_none() {
            block.clear_layers();
        }
        self.doc.begin();
        self.doc.set_block(id, block);
        self.commit(label)
    }
}
