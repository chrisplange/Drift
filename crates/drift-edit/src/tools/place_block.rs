//! Place block (I): copies of the block picked in the Blocks tab follow the pointer; click to
//! place. R turns the next copy 90°, X mirrors it, Space steps through the block's types.

use super::*;

#[derive(Default)]
pub struct BlockTool {
    angle: f64,
    mirror: bool,
    hover: Option<DVec2>,
    /// The copy's box from its insertion point, and what it was worked out for.
    frame: Option<(Placed, Bounds)>,
    around: crate::objects::Neighbours,
}

/// What the box of the copy being placed depends on.
type Placed = (drift_core::Instance, u64);

impl BlockTool {
    fn copy_at(&self, ed: &Editor, at: DVec2) -> Option<drift_core::Instance> {
        let block = ed.place_block?;
        ed.doc.block(block)?;
        let mut i = drift_core::Instance::new(block, at);
        i.angle = self.angle;
        i.mirror = self.mirror;
        i.set = ed.place_set;
        Some(i)
    }
}

impl Tool for BlockTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Block
    }

    fn hint(&self) -> String {
        "Click to place the block (snaps by its base point) · R turns 90° · X mirrors · \
         Space: next type · pick another in the Blocks tab · Esc to finish"
            .into()
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Hover(p) | Input::Drag(p) => self.hover = Some(p.pos()),
            Input::Click(p, _) => match self.copy_at(ed, p.pos()) {
                Some(i) => ed.place_copy(i.block, i.set, i.at, i.angle, i.mirror),
                None => ed.out.notice = Some("Pick a block in the Blocks tab first".into()),
            },
            _ => {}
        }
    }

    fn look_around(&mut self, ed: &Editor, view: Bounds) {
        let structure = ed.doc.structure();
        let Some(copy) = self.copy_at(ed, DVec2::ZERO) else {
            self.frame = None;
            return;
        };
        if self
            .frame
            .as_ref()
            .is_none_or(|(f, _)| *f != (copy, structure))
        {
            let bounds = ed.doc.block(copy.block).map_or(Bounds::EMPTY, |block| {
                let items = block.drawn(copy.set).0.iter();
                items
                    .filter(|item| !item.hidden && !matches!(item.shape, Shape::Point(_)))
                    .fold(Bounds::EMPTY, |b, item| {
                        b.union(copy.apply_shape(&item.shape).bounds())
                    })
            });
            self.frame = Some(((copy, structure), bounds));
        }
        self.around.look(ed, view, structure, |_| false, |_| false);
    }

    fn neighbours(&self, _p: &Pointer) -> Option<(&crate::objects::Neighbours, Option<Bounds>)> {
        let (_, own) = self.frame.as_ref()?;
        Some((&self.around, Some(*own).filter(|b| !b.is_empty())))
    }

    fn cancel(&mut self, _ed: &mut Editor) -> bool {
        false
    }

    fn key(&mut self, key: ToolKey, _pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        match key {
            ToolKey::R => self.angle = (self.angle + 90.0).rem_euclid(360.0),
            ToolKey::X => self.mirror = !self.mirror,
            // The block's next type: through its types in their order, then the block as
            // drawn (no type), and round again.
            ToolKey::Space => {
                let Some(block) = ed.place_block.and_then(|b| ed.doc.block(b)) else {
                    return false;
                };
                let mut sets: Vec<u32> = block.types().into_iter().map(|(id, _)| id).collect();
                if sets.is_empty() {
                    return false;
                }
                sets.push(drift_core::blocks::AS_DRAWN);
                let now = block
                    .type_of(ed.place_set)
                    .unwrap_or(drift_core::blocks::AS_DRAWN);
                let at = sets
                    .iter()
                    .position(|s| *s == now)
                    .unwrap_or(sets.len() - 1);
                ed.place_set = sets[(at + 1) % sets.len()];
            }
            _ => return false,
        }
        true
    }

    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        let (Some(at), Some(copy)) = (self.hover, self.hover.and_then(|h| self.copy_at(ed, h)))
        else {
            return Vec::new();
        };
        let Some(block) = ed.doc.block(copy.block) else {
            return Vec::new();
        };
        let mut items: Vec<SketchItem> = block
            .drawn(copy.set)
            .0
            .iter()
            .filter(|item| !item.hidden && !matches!(item.shape, Shape::Point(_)))
            .map(|item| preview(copy.apply_shape(&item.shape)))
            .collect();
        items.push(preview_vertex(at));
        items
    }
}
