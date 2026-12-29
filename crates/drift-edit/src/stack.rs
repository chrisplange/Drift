//! What draws over what: one stacking order, followed alike by the canvas and by every
//! output (printing, PDF, SVG, DXF).
//!
//! With the drawing's rule "Fills cover what is beneath them" ([`Rules::stacked_fills`]),
//! layers stack in their order, and on each layer its fills, curves and placed pictures
//! stack by their `order` (higher on top; at the same order fills first, then copies'
//! fills, pictures, and curves). A fill draws with the curves of its outline, so it covers
//! everything beneath it and its own outline shows; a curve outlining several fills draws
//! with the topmost. Points, text and copies' curves go at the top of their layer. Pictures
//! of underlays not placed on a layer are beneath the whole drawing.
//!
//! A copy whose block draws curves under its fills (a chair tucked under a table top) puts
//! those curves just beneath its fills, over every copy's such curves at the same order; and
//! the block's fills [under](drift_core::Fill::under) those curves (the chair's seat) just
//! beneath them.
//!
//! Without the rule, every fill is beneath every curve (a CAD overlay): the canvas and the
//! outputs draw all fills first, then all curves, and this order isn't used.
//!
//! [`Rules::stacked_fills`]: drift_core::Rules

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use drift_core::{EntityId, FillId, InstanceId, LayerId, SheetAnnotationId, SheetId, UnderlayId};

use crate::build::BuildHit;
use crate::editor::Editor;

/// A fill as it is drawn: the sketch's own, or one of a copy of a block (the copy and the
/// fill's place in the block).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FillRef {
    Fill(FillId),
    Copy(InstanceId, usize),
}

/// One step of the stack: a fill (if any) and the curves drawn right over it, or pictures,
/// or a run of loose curves. Each draws over every group before it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StackGroup {
    /// The layer it stacks on (`None`: beneath the drawing).
    pub layer: Option<LayerId>,
    /// The category slot it stacks in on its layer (prototype, #1022): `None` for the
    /// layer's own things, else the rank of the copies' category. A layer's slots stack
    /// over its own things, lower ranks first.
    pub slot: Option<i32>,
    pub fill: Option<FillRef>,
    pub pictures: Vec<UnderlayId>,
    pub curves: Vec<EntityId>,
    /// Copies whose curves under their blocks' fills draw here.
    pub under: Vec<InstanceId>,
}

impl StackGroup {
    /// A run of loose curves, which more can join.
    fn loose(&self) -> bool {
        self.fill.is_none() && self.pictures.is_empty() && self.under.is_empty()
    }
}

/// The drawing's stacking order, bottom first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stack {
    pub groups: Vec<StackGroup>,
    /// The group each curve draws in.
    pub curve_group: HashMap<EntityId, usize>,
    /// Each layer's top group: where its points, text and copies' curves draw.
    pub tops: HashMap<LayerId, usize>,
    /// The group each copy's curves under its block's fills draw in.
    pub under: HashMap<InstanceId, usize>,
    /// Each category slot's top group on a layer: where the curves and text of the copies
    /// in it draw (prototype, #1022).
    pub slot_tops: HashMap<(LayerId, i32), usize>,
    /// The slot of each copy that is in one.
    pub copy_slot: HashMap<InstanceId, i32>,
}

impl Stack {
    /// The group something tagged with `entity` on `layer` draws in: the curve's own, else
    /// the top of the layer.
    pub fn group_of(&self, entity: Option<EntityId>, layer: LayerId) -> Option<usize> {
        entity
            .and_then(|e| self.curve_group.get(&e))
            .or_else(|| self.tops.get(&layer))
            .copied()
    }

    /// The group a copy's curves and text draw in: the top of its category slot on its
    /// layer, else the top of the layer.
    pub fn copy_top(&self, copy: InstanceId, layer: LayerId) -> Option<usize> {
        self.copy_slot
            .get(&copy)
            .and_then(|slot| self.slot_tops.get(&(layer, *slot)))
            .or_else(|| self.tops.get(&layer))
            .copied()
    }

    /// The group an item draws in: a copy's (see [`copy_top`](Self::copy_top)), else as
    /// [`group_of`](Self::group_of).
    pub fn group_of_item(
        &self,
        entity: Option<EntityId>,
        copy: Option<InstanceId>,
        layer: LayerId,
    ) -> Option<usize> {
        match copy {
            Some(copy) if entity.is_none() => self.copy_top(copy, layer),
            _ => self.group_of(entity, layer),
        }
    }

    /// Whether group `k` is where the copies in `slot` on `layer` draw their curves.
    pub fn is_slot_top(&self, k: usize, layer: LayerId, slot: i32) -> bool {
        self.slot_tops.get(&(layer, slot)) == Some(&k)
    }
}

/// Something that stacks on a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Unit {
    Fill(FillId),
    /// A copy's fill under its block's curves under its other fills.
    UnderFill(InstanceId, usize),
    /// A copy's curves under its block's fills.
    Under(InstanceId),
    Copy(InstanceId, usize),
    Picture(UnderlayId),
    Curve(EntityId),
}

impl Unit {
    /// Its place on its layer: by order, then (at the same order) fills, copies' fills,
    /// pictures and curves, then by id.
    fn key(self, order: i64) -> (i64, Unit) {
        (order, self)
    }
}

/// A unit with the key it sorts by on its layer (its own, or for an array's copy its source's).
type Keyed = ((i64, Unit), Unit);

/// Where a curve without an order of its own stacks: over everything else on its layer
/// (above any order a fill can have).
const TOP: i64 = i32::MAX as i64 + 1;

/// A curve's place on its layer, as an order to sort by.
fn curve_order(order: Option<i32>) -> i64 {
    order.map_or(TOP, i64::from)
}

impl Editor {
    /// The copies with curves under their block's fills, kept while the drawing doesn't
    /// change. Each block's curves are looked through once for each set of values shown,
    /// however many copies show it.
    pub fn tucked(&self) -> Rc<BTreeSet<InstanceId>> {
        let revision = self.doc.revision();
        if let Some((r, tucked)) = &*self.tucked.borrow()
            && *r == revision
        {
            return tucked.clone();
        }
        let mut known = HashMap::new();
        let tucked: BTreeSet<InstanceId> = self
            .doc
            .instances()
            .filter(|(_, copy)| {
                *known.entry((copy.block, copy.set)).or_insert_with(|| {
                    self.doc
                        .drawn_block(copy)
                        .is_some_and(|(items, _)| items.iter().any(|i| i.under && !i.hidden))
                })
            })
            .map(|(id, _)| id)
            .collect();
        let tucked = Rc::new(tucked);
        *self.tucked.borrow_mut() = Some((revision, tucked.clone()));
        tucked
    }

    /// Prototype (#1022): give a block a category rank (or take it away). Its copies then
    /// stack in that rank's slot on their layer: over the layer's own things, and over
    /// every copy of a lower rank, curves and text as well as fills.
    pub fn set_block_rank(&mut self, block: drift_core::BlockId, rank: Option<i32>) {
        match rank {
            Some(rank) => self.block_ranks.insert(block, rank),
            None => self.block_ranks.remove(&block),
        };
        self.stack = None;
    }

    /// The drawing's stacking order (see the [module](self)), kept while the drawing
    /// doesn't change.
    pub fn stack(&mut self) -> Rc<Stack> {
        let revision = self.doc.revision();
        if let Some((r, stack)) = &self.stack
            && *r == revision
        {
            return stack.clone();
        }
        let stack = Rc::new(self.build_stack());
        self.stack = Some((revision, stack.clone()));
        stack
    }

    fn build_stack(&mut self) -> Stack {
        let tucked = self.tucked();
        let shapes = self.fill_shapes();
        let copies = self.copy_fills();
        let doc = &self.doc;
        let layers: Vec<LayerId> = doc.layers().map(|(id, _)| id).collect();
        // An array's copies stack right over their source: at its order nothing comes between,
        // whenever it was drawn. (So Arrange, which moves the source, needn't look at them.)
        let mut copied: HashMap<Unit, Unit> = HashMap::new();
        for (_, a) in doc.arrays() {
            let curves = a.made.curves.iter();
            copied.extend(curves.map(|((_, of), c)| (Unit::Curve(*c), Unit::Curve(*of))));
            let fills = a.made.fills.iter();
            copied.extend(fills.map(|((_, of), f)| (Unit::Fill(*f), Unit::Fill(*of))));
        }
        // (Prototype, #1022: a copy of a block with a category rank stacks in that rank's
        // slot on its layer, over the layer's own things.)
        let ranks = &self.block_ranks;
        let copy_slot: HashMap<InstanceId, i32> = if ranks.is_empty() {
            HashMap::new()
        } else {
            doc.instances()
                .filter_map(|(id, c)| Some((id, *ranks.get(&c.block)?)))
                .collect()
        };
        let slot_of = |unit: Unit| match unit {
            Unit::Copy(i, _) | Unit::UnderFill(i, _) | Unit::Under(i) => copy_slot.get(&i).copied(),
            _ => None,
        };
        let mut units: HashMap<(LayerId, Option<i32>), Vec<Keyed>> = HashMap::new();
        let mut put = |layer: LayerId, order: i64, unit: Unit| {
            let place = copied.get(&unit).copied().unwrap_or(unit);
            units
                .entry((layer, slot_of(unit)))
                .or_default()
                .push((place.key(order), unit));
        };
        for (id, fill) in doc.fills() {
            put(fill.layer, fill.order.into(), Unit::Fill(id));
        }
        for c in copies.iter().filter(|c| !c.fill.under) {
            put(
                c.fill.layer,
                c.fill.order.into(),
                Unit::Copy(c.instance, c.index),
            );
        }
        // (A copy's curves under its block's fills go just below the lowest of them, and its
        // fills under those curves just below them.)
        if !tucked.is_empty() {
            let mut lowest: HashMap<InstanceId, i32> = HashMap::new();
            for c in copies
                .iter()
                .filter(|c| !c.fill.under && tucked.contains(&c.instance))
            {
                let order = lowest.entry(c.instance).or_insert(c.fill.order);
                *order = (*order).min(c.fill.order);
            }
            for c in copies.iter().filter(|c| c.fill.under) {
                let order = lowest.get(&c.instance).copied().unwrap_or(0);
                put(
                    c.fill.layer,
                    order.into(),
                    Unit::UnderFill(c.instance, c.index),
                );
            }
            for id in tucked.iter() {
                if let Some(copy) = doc.instance(*id) {
                    let order = lowest.get(id).copied().unwrap_or(0);
                    put(copy.layer, order.into(), Unit::Under(*id));
                }
            }
        }
        let mut beneath = Vec::new();
        for (id, u) in doc.underlays() {
            match u.layer.filter(|l| doc.layer(*l).is_some()) {
                Some(layer) => put(layer, u.order.into(), Unit::Picture(id)),
                None => beneath.push(id),
            }
        }
        // Outline curves draw with their fill, so they aren't stacked on their own.
        let outlines: std::collections::BTreeSet<EntityId> = shapes
            .iter()
            .filter(|(id, _)| doc.fill(**id).is_some())
            .flat_map(|(_, s)| s.curves.iter().copied())
            .collect();
        for (id, e) in doc.iter() {
            if !e.kind.is_point() && !outlines.contains(&id) {
                put(e.layer, curve_order(e.order), Unit::Curve(id));
            }
        }

        let mut stack = Stack::default();
        if !beneath.is_empty() {
            stack.groups.push(StackGroup {
                pictures: beneath,
                ..StackGroup::default()
            });
        }
        // (Things on a layer that no longer exists, if any, go on top.)
        let mut order = layers.clone();
        order.extend(
            units
                .keys()
                .map(|(l, _)| l)
                .filter(|l| !layers.contains(l))
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
        );
        // Each layer's slots: its own things, then a slot for each rank a copy on it has
        // (whether or not the copy has fills: its curves need the slot's top).
        let mut slots: HashMap<LayerId, BTreeSet<i32>> = HashMap::new();
        for (id, slot) in &copy_slot {
            if let Some(copy) = doc.instance(*id) {
                slots.entry(copy.layer).or_default().insert(*slot);
            }
        }
        let order: Vec<(LayerId, Option<i32>)> = order
            .into_iter()
            .flat_map(|layer| {
                let of = slots.remove(&layer).unwrap_or_default();
                std::iter::once((layer, None)).chain(of.into_iter().map(move |s| (layer, Some(s))))
            })
            .collect();
        for (layer, slot) in order {
            let mut list = units.remove(&(layer, slot)).unwrap_or_default();
            list.sort_unstable();
            for (_, unit) in list {
                match unit {
                    Unit::Fill(id) => stack.groups.push(StackGroup {
                        layer: Some(layer),
                        slot,
                        fill: Some(FillRef::Fill(id)),
                        ..StackGroup::default()
                    }),
                    Unit::Copy(i, k) | Unit::UnderFill(i, k) => stack.groups.push(StackGroup {
                        layer: Some(layer),
                        slot,
                        fill: Some(FillRef::Copy(i, k)),
                        ..StackGroup::default()
                    }),
                    Unit::Under(id) => {
                        // (Those at the same order share a step.)
                        if !stack.groups.last().is_some_and(|g| {
                            g.layer == Some(layer) && g.slot == slot && !g.under.is_empty()
                        }) {
                            stack.groups.push(StackGroup {
                                layer: Some(layer),
                                slot,
                                ..StackGroup::default()
                            });
                        }
                        stack.under.insert(id, stack.groups.len() - 1);
                        if let Some(g) = stack.groups.last_mut() {
                            g.under.push(id);
                        }
                    }
                    Unit::Picture(id) => stack.groups.push(StackGroup {
                        layer: Some(layer),
                        slot,
                        pictures: vec![id],
                        ..StackGroup::default()
                    }),
                    Unit::Curve(id) => {
                        if !stack
                            .groups
                            .last()
                            .is_some_and(|g| g.layer == Some(layer) && g.slot == slot && g.loose())
                        {
                            stack.groups.push(StackGroup {
                                layer: Some(layer),
                                slot,
                                ..StackGroup::default()
                            });
                        }
                        stack.curve_group.insert(id, stack.groups.len() - 1);
                        if let Some(g) = stack.groups.last_mut() {
                            g.curves.push(id);
                        }
                    }
                }
            }
            // The layer's top: a run of loose curves, made empty if needed.
            if !stack
                .groups
                .last()
                .is_some_and(|g| g.layer == Some(layer) && g.slot == slot && g.loose())
            {
                stack.groups.push(StackGroup {
                    layer: Some(layer),
                    slot,
                    ..StackGroup::default()
                });
            }
            match slot {
                None => stack.tops.insert(layer, stack.groups.len() - 1),
                Some(slot) => stack
                    .slot_tops
                    .insert((layer, slot), stack.groups.len() - 1),
            };
        }
        // Each outline curve draws with the topmost fill it outlines.
        for (k, g) in stack.groups.iter().enumerate() {
            if let Some(FillRef::Fill(id)) = g.fill
                && let Some(shape) = shapes.get(&id)
            {
                for c in &shape.curves {
                    stack.curve_group.insert(*c, k);
                }
            }
        }
        let owned: Vec<(EntityId, usize)> = stack
            .curve_group
            .iter()
            .filter(|(c, _)| outlines.contains(c))
            .map(|(c, k)| (*c, *k))
            .collect();
        let mut owned = owned;
        owned.sort();
        for (c, k) in owned {
            stack.groups[k].curves.push(c);
        }
        stack.copy_slot = copy_slot;
        stack
    }
}

/// How an Arrange command moves what is picked in its layer's stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    /// Over the next thing above it that it overlaps.
    Forward,
    /// Under the next thing beneath it that it overlaps.
    Backward,
    /// Over everything on its layer.
    ToFront,
    /// Under everything on its layer.
    ToBack,
}

impl Arrange {
    pub const ALL: [Arrange; 4] = [
        Arrange::ToFront,
        Arrange::Forward,
        Arrange::Backward,
        Arrange::ToBack,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Arrange::Forward => "Bring forward",
            Arrange::Backward => "Send backward",
            Arrange::ToFront => "Bring to front",
            Arrange::ToBack => "Send to back",
        }
    }

    fn up(self) -> bool {
        matches!(self, Arrange::Forward | Arrange::ToFront)
    }
}

/// A movable thing on a layer, with its order and bounds.
type Placed = (Unit, i64, drift_core::Bounds);

impl Editor {
    /// What an Arrange command would move: the picked fills, the picked curves (a curve of
    /// a fill's outline stands for its fill: the shape moves as one), and the picked
    /// underlay's pictures where they are placed on a layer.
    fn arranged(&mut self) -> Vec<Unit> {
        let stack = self.stack();
        let mut out = std::collections::BTreeSet::new();
        for id in &self.selected_fills {
            if self.doc.fill(*id).is_some() {
                out.insert(Unit::Fill(*id));
            }
        }
        // A picked underlay's pictures, where they are placed on a layer.
        if let Some(id) = self.selected_underlay
            && self.doc.underlay(id).is_some_and(|u| u.layer.is_some())
        {
            out.insert(Unit::Picture(id));
        }
        // A picked wall arranges its cluster's poché (the walls joined to it too).
        for id in &self.selection {
            if self.doc.get(*id).is_none_or(|e| e.kind.is_point()) {
                continue;
            }
            if let Some(w) = self.build_at(*id).and_then(BuildHit::centre) {
                if let Some(f) = self.wall_fill(w) {
                    out.insert(Unit::Fill(f));
                }
                continue;
            }
            let of_fill = stack
                .curve_group
                .get(id)
                .and_then(|k| stack.groups[*k].fill);
            out.insert(match of_fill {
                Some(FillRef::Fill(f)) => Unit::Fill(f),
                _ => Unit::Curve(*id),
            });
        }
        out.into_iter().collect()
    }

    /// Whether an Arrange command has anything to move.
    pub fn can_arrange(&mut self) -> bool {
        !self.arranged().is_empty()
    }

    /// Move the picked fills and shapes in their layers' stacks (one undo step). Returns
    /// whether anything moved.
    pub fn arrange(&mut self, how: Arrange) -> bool {
        let mut picked = self.arranged();
        // An array's copies are drawn where their source is: they are none of what is stacked.
        let owners = self.doc.has_arrays().then(|| self.wall_owners());
        let copied = |u: &Unit| {
            owners.as_ref().is_some_and(|o| match u {
                Unit::Fill(f) => o.array_fills.contains_key(f),
                Unit::Curve(c) => o.array(*c).is_some(),
                _ => false,
            })
        };
        let any = !picked.is_empty();
        picked.retain(|u| !copied(u));
        if picked.is_empty() {
            if any {
                self.out.notice = Some(crate::arrays::FOLLOWS.into());
            }
            return false;
        }
        let shapes = self.fill_shapes();
        let stack = self.stack();
        let doc = &self.doc;
        // Each layer's movable things, with their order and bounds.
        let mut layers: HashMap<LayerId, Vec<Placed>> = HashMap::new();
        for (id, f) in doc.fills() {
            let b = shapes.get(&id).map_or(drift_core::Bounds::EMPTY, |s| {
                crate::fills::region_bounds(&s.region)
            });
            layers
                .entry(f.layer)
                .or_default()
                .push((Unit::Fill(id), f.order.into(), b));
        }
        for (id, u) in doc.underlays() {
            if let Some(l) = u.layer {
                layers
                    .entry(l)
                    .or_default()
                    .push((Unit::Picture(id), u.order.into(), u.bounds()));
            }
        }
        for (id, e) in doc.iter() {
            let outline = stack
                .curve_group
                .get(&id)
                .is_some_and(|k| stack.groups[*k].fill.is_some());
            if !e.kind.is_point() && !outline {
                let b = self
                    .index
                    .shape(id)
                    .map_or(drift_core::Bounds::EMPTY, |s| s.bounds());
                layers
                    .entry(e.layer)
                    .or_default()
                    .push((Unit::Curve(id), curve_order(e.order), b));
            }
        }
        let mut changes: Vec<(Unit, i64)> = Vec::new();
        for list in layers.values_mut() {
            if !list.iter().any(|(u, ..)| picked.contains(u)) {
                continue;
            }
            list.retain(|(u, ..)| !copied(u));
            list.sort_by_key(|(u, o, _)| u.key(*o));
            let moved = restack(list, &picked, how);
            if moved
                .iter()
                .map(|(u, ..)| u)
                .eq(list.iter().map(|(u, ..)| u))
            {
                continue;
            }
            // Whichever way changes fewer (and stays in range).
            let fewer = [renumber(&moved, how.up()), renumber(&moved, !how.up())]
                .into_iter()
                .flatten()
                .min_by_key(Vec::len);
            changes.extend(fewer.unwrap_or_default());
        }
        if changes.is_empty() {
            return false;
        }
        self.doc.begin();
        for (unit, order) in changes {
            match unit {
                Unit::Fill(id) => {
                    if let Some(mut f) = self.doc.fill(id).cloned() {
                        f.order = order as i32;
                        self.doc.set_fill(id, f);
                    }
                }
                Unit::Picture(id) => {
                    if let Some(mut u) = self.doc.underlay(id).cloned() {
                        u.order = order as i32;
                        self.doc.set_underlay(id, u);
                    }
                }
                Unit::Curve(id) => {
                    let _ = self
                        .doc
                        .set_order(id, (order != TOP).then_some(order as i32));
                }
                Unit::Under(_) | Unit::UnderFill(..) | Unit::Copy(..) => {}
            }
        }
        self.commit(how.label())
    }
}

impl Editor {
    /// Move the annotations `picked` of `sheet` among all it draws, as [`Self::arrange`] does
    /// on a layer: one undoable step. `boxes` are what each covers on the paper (mm), to step
    /// past the next one that overlaps. False (and no step) if nothing moved.
    pub fn arrange_on_sheet(
        &mut self,
        sheet: SheetId,
        picked: &[SheetAnnotationId],
        boxes: &BTreeMap<SheetAnnotationId, drift_core::Bounds>,
        how: Arrange,
    ) -> bool {
        let Some(mut s) = self.doc.sheet(sheet).cloned() else {
            return false;
        };
        let was = s.drawing_order();
        let list: Vec<_> = was
            .iter()
            .map(|id| {
                let b = boxes.get(id).copied();
                (*id, 0, b.unwrap_or(drift_core::Bounds::EMPTY))
            })
            .collect();
        let now: Vec<SheetAnnotationId> = restack(&list, picked, how)
            .into_iter()
            .map(|(id, ..)| id)
            .collect();
        if now == was {
            return false;
        }
        s.set_drawing_order(now);
        self.doc.begin();
        self.doc.set_sheet(sheet, s);
        self.commit(how.label())
    }
}

/// A layer's things in their new order, the picked ones moved as `how` says (keeping their
/// order among themselves).
fn restack<K: Copy + PartialEq>(
    list: &[(K, i64, drift_core::Bounds)],
    picked: &[K],
    how: Arrange,
) -> Vec<(K, i64, drift_core::Bounds)> {
    let is_picked = |u: &K| picked.contains(u);
    let mut out = list.to_vec();
    match how {
        Arrange::ToFront | Arrange::ToBack => {
            let (moving, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|x| is_picked(&x.0));
            out = if how == Arrange::ToFront {
                rest.into_iter().chain(moving).collect()
            } else {
                moving.into_iter().chain(rest).collect()
            };
        }
        Arrange::Forward => {
            // From the top down, each picked thing goes just over the next unpicked thing
            // above it that it overlaps (or the next one, if it overlaps none).
            for i in (0..out.len()).rev() {
                if !is_picked(&out[i].0) {
                    continue;
                }
                let b = out[i].2;
                let above: Vec<usize> = (i + 1..out.len())
                    .filter(|j| !is_picked(&out[*j].0))
                    .collect();
                if let Some(&to) = above
                    .iter()
                    .find(|j| out[**j].2.intersects(&b))
                    .or(above.first())
                {
                    let x = out.remove(i);
                    out.insert(to, x);
                }
            }
        }
        Arrange::Backward => {
            // From the bottom up, each picked thing goes just under the next unpicked thing
            // beneath it that it overlaps (or the next one, if it overlaps none).
            for i in 0..out.len() {
                if !is_picked(&out[i].0) {
                    continue;
                }
                let b = out[i].2;
                let below: Vec<usize> = (0..i).rev().filter(|j| !is_picked(&out[*j].0)).collect();
                if let Some(&to) = below
                    .iter()
                    .find(|j| out[**j].2.intersects(&b))
                    .or(below.first())
                {
                    let x = out.remove(i);
                    out.insert(to, x);
                }
            }
        }
    }
    out
}

/// New orders for a layer's things in a new stacking sequence (bottom first), changing as
/// few as it can: going up, each keeps its order unless it must rise over the one beneath;
/// going down, each keeps it unless it must sink under the one above. Returns the changes,
/// or `None` if that would take an order out of range (only a curve can be at [`TOP`]).
fn renumber(seq: &[Placed], up: bool) -> Option<Vec<(Unit, i64)>> {
    let mut changes = Vec::new();
    let mut last: Option<(i64, Unit)> = None;
    let steps: Vec<&Placed> = if up {
        seq.iter().collect()
    } else {
        seq.iter().rev().collect()
    };
    for &&(unit, order, _) in &steps {
        let fits = |o: i64| last.is_none_or(|l| if up { unit.key(o) > l } else { unit.key(o) < l });
        let new = match last {
            Some((lo, lu)) if !fits(order) => match (up, if up { unit > lu } else { unit < lu }) {
                (_, true) => lo,
                (true, false) => lo + 1,
                (false, false) => lo - 1,
            },
            _ => order,
        };
        let curve = matches!(unit, Unit::Curve(_));
        if !(i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&new) && !(curve && new == TOP) {
            return None;
        }
        if new != order {
            changes.push((unit, new));
        }
        last = Some(unit.key(new));
    }
    Some(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{DVec2, Document, Fill, FillKind};

    /// A filled square at `x`, its curves, and its fill.
    fn square(doc: &mut Document, x: f64) -> (Vec<EntityId>, FillId) {
        let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
            .map(|(px, py)| doc.add_point(DVec2::new(x + px, py)));
        let lines: Vec<EntityId> = (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let fill = doc.add_fill(Fill::new(
            lines.clone(),
            DVec2::new(x + 5.0, 5.0),
            FillKind::Solid,
        ));
        (lines, fill)
    }

    fn order(ed: &mut Editor) -> Vec<(Option<FillRef>, Vec<EntityId>)> {
        ed.stack()
            .groups
            .iter()
            .filter(|g| g.fill.is_some() || !g.curves.is_empty())
            .map(|g| (g.fill, g.curves.clone()))
            .collect()
    }

    #[test]
    fn fills_stack_with_their_outlines_and_loose_curves_on_top() {
        let mut doc = Document::new();
        let (a_lines, a) = square(&mut doc, 0.0);
        let (b_lines, b) = square(&mut doc, 5.0);
        let p = doc.add_point(DVec2::new(-5.0, 5.0));
        let q = doc.add_point(DVec2::new(20.0, 5.0));
        let across = doc.add_line(p, q).unwrap();
        let mut ed = Editor::new(doc);
        assert_eq!(
            order(&mut ed),
            [
                (Some(FillRef::Fill(a)), a_lines.clone()),
                (Some(FillRef::Fill(b)), b_lines.clone()),
                (None, vec![across]),
            ]
        );

        // The first square brought forward: over the second, still under the loose line.
        ed.selected_fills = [a].into();
        assert!(ed.arrange(Arrange::Forward));
        assert_eq!(
            order(&mut ed),
            [
                (Some(FillRef::Fill(b)), b_lines.clone()),
                (Some(FillRef::Fill(a)), a_lines.clone()),
                (None, vec![across]),
            ]
        );
        // Picked by an outline curve, the shape moves as one: to the front, over the line.
        ed.selected_fills.clear();
        ed.selection = [b_lines[2]].into();
        assert!(ed.arrange(Arrange::ToFront));
        assert_eq!(
            order(&mut ed),
            [
                (Some(FillRef::Fill(a)), a_lines.clone()),
                (None, vec![across]),
                (Some(FillRef::Fill(b)), b_lines.clone()),
            ]
        );
        // The line sent to the back; again: nothing moves, no undo step.
        ed.selection = [across].into();
        assert!(ed.arrange(Arrange::ToBack));
        assert!(!ed.arrange(Arrange::ToBack));
        assert_eq!(order(&mut ed)[0], (None, vec![across]));
        // Only the line's order changed for that.
        assert!(ed.doc.get(across).unwrap().order.is_some());
        assert_eq!(ed.doc.get(a_lines[0]).unwrap().order, None);
        // One undo step each.
        ed.undo();
        ed.undo();
        ed.undo();
        assert_eq!(order(&mut ed)[2], (None, vec![across]));
    }

    /// A rug (a fill, its border, a loose line and a text) and a bed (a paper fill, its
    /// outline and a loose line) over part of it, both on the one layer, the rug placed
    /// last. The editor, the layer, and the two copies.
    fn rug_and_bed() -> (Editor, LayerId, InstanceId, InstanceId) {
        use drift_core::{Block, BlockItem, Instance, LineKind, Shape, SketchText};
        let line = |a: (f64, f64), b: (f64, f64)| BlockItem {
            shape: Shape::Line {
                a: DVec2::new(a.0, a.1),
                b: DVec2::new(b.0, b.1),
            },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        };
        let square = |x: f64, w: f64| {
            let c = [(x, x), (x + w, x), (x + w, x + w), (x, x + w)];
            (0..4)
                .map(|k| line(c[k], c[(k + 1) % 4]))
                .collect::<Vec<_>>()
        };
        let mut doc = Document::new();
        doc.begin();
        let mut items = square(0.0, 100.0);
        items.push(line((0.0, 110.0), (100.0, 110.0)));
        let rug = doc.add_block(Block {
            name: "Rug".into(),
            items,
            fills: vec![Fill::new(
                Vec::new(),
                DVec2::new(50.0, 50.0),
                FillKind::Solid,
            )],
            texts: vec![SketchText::new("RUG", DVec2::new(30.0, 30.0), 5.0)],
            ..Default::default()
        });
        let mut items = square(20.0, 40.0);
        items.push(line((20.0, 50.0), (60.0, 50.0)));
        let bed = doc.add_block(Block {
            name: "Bed".into(),
            items,
            fills: vec![Fill::new(
                Vec::new(),
                DVec2::new(40.0, 30.0),
                FillKind::Paper,
            )],
            ..Default::default()
        });
        let bed = doc.add_instance(Instance::new(bed, DVec2::ZERO)).unwrap();
        let rug = doc.add_instance(Instance::new(rug, DVec2::ZERO)).unwrap();
        let layer = doc.current_layer();
        let mut ed = Editor::new(doc);
        ed.commit("Copies");
        (ed, layer, rug, bed)
    }

    /// Prototype (#1022): with a category rank on each block, the lower rank's copy is
    /// under the other's whole: its curves and text as well as its fills, whichever was
    /// placed last. Without ranks every copy's curves draw at the top of the layer.
    #[test]
    fn a_copy_of_a_lower_category_is_wholly_under_one_of_a_higher() {
        let (mut ed, layer, rug, bed) = rug_and_bed();
        let block = |ed: &Editor, copy| ed.doc.instance(copy).unwrap().block;
        let fill = |stack: &Stack, copy| {
            let of = |g: &StackGroup| matches!(g.fill, Some(FillRef::Copy(c, _)) if c == copy);
            stack.groups.iter().position(of).expect("the copy's fill")
        };
        // Where each of a copy's items draws on the canvas.
        let drawn = |ed: &Editor, stack: &Stack, copy| -> BTreeSet<usize> {
            ed.items_tagged(true, false)
                .iter()
                .filter(|t| t.copy == Some(copy))
                .map(|t| stack.group_of_item(t.entity, t.copy, t.layer).unwrap())
                .collect()
        };

        // As it is today: both copies' curves at the layer's top, over both fills, so the
        // rug's border and text are over the bed.
        let stack = ed.stack();
        let top = stack.tops[&layer];
        assert_eq!(stack.copy_top(rug, layer), Some(top));
        assert_eq!(drawn(&ed, &stack, rug), [top].into());
        assert!(fill(&stack, bed) < top);

        for (low, high) in [(rug, bed), (bed, rug)] {
            ed.set_block_rank(block(&ed, low), Some(0));
            ed.set_block_rank(block(&ed, high), Some(1));
            let stack = ed.stack();
            let (low_top, high_top) = (
                stack.copy_top(low, layer).unwrap(),
                stack.copy_top(high, layer).unwrap(),
            );
            // The layer's own things, then the lower copy whole, then the higher.
            assert!(stack.tops[&layer] < fill(&stack, low));
            assert!(fill(&stack, low) < low_top);
            assert!(low_top < fill(&stack, high));
            assert!(fill(&stack, high) < high_top);
            // Every curve and letter of each copy draws at its slot's top.
            assert_eq!(drawn(&ed, &stack, low), [low_top].into());
            assert_eq!(drawn(&ed, &stack, high), [high_top].into());
        }

        // A copy without a rank stays with its layer, under every slot.
        ed.set_block_rank(block(&ed, rug), None);
        let stack = ed.stack();
        assert_eq!(stack.copy_top(rug, layer), Some(stack.tops[&layer]));
        assert!(fill(&stack, rug) < stack.tops[&layer]);
        assert!(stack.tops[&layer] < fill(&stack, bed));
    }

    /// Prototype (#1022): what category slots cost. 4000 copies (half rugs, half beds) on
    /// one layer; the stack built without ranks, then with.
    #[test]
    #[ignore = "perf probe: run with --release --ignored --nocapture"]
    fn perf_stack_slots() {
        let (mut ed, _, rug, bed) = rug_and_bed();
        let (rug, bed) = (
            ed.doc.instance(rug).unwrap().block,
            ed.doc.instance(bed).unwrap().block,
        );
        ed.doc.begin();
        for k in 0..1999 {
            let at = DVec2::new(f64::from(k % 50) * 150.0, f64::from(k / 50 + 1) * 150.0);
            for block in [bed, rug] {
                let copy = drift_core::Instance::new(block, at);
                ed.doc.add_instance(copy).unwrap();
            }
        }
        ed.commit("Copies");
        let _ = ed.copy_fills();
        let mut time = |ed: &mut Editor, what: &str| {
            let mut best = f64::MAX;
            let mut groups = 0;
            for _ in 0..20 {
                ed.stack = None;
                let t = std::time::Instant::now();
                groups = ed.stack().groups.len();
                best = best.min(t.elapsed().as_secs_f64() * 1e3);
            }
            println!("{what}: {best:.2} ms, {groups} groups");
        };
        time(&mut ed, "no ranks");
        ed.set_block_rank(rug, Some(0));
        ed.set_block_rank(bed, Some(1));
        time(&mut ed, "two ranks");
    }
}
