//! The sketch's items for the canvas, kept from frame to frame.
//!
//! Styling every entity and sorting it into its draw group each frame cost tens of
//! milliseconds on big imported drawings. The lists are made once for the drawing as it is,
//! with what is picked lit up but nothing hovered ("at rest"), and kept until something they
//! depend on changes. Each frame, only what hovering changes is patched in: the few entities
//! hovered, highlighted or snapped to (and their end points), which take their places in the
//! lists or join the lit-up items on top, in the order a full rebuild would give them. The
//! patches are undone once the frame is built.

use std::collections::{BTreeSet, HashMap};

use drift_core::{Emphasis, EntityId, InstanceId, LineKind, LineType, SketchItem};

use crate::editor::{Editor, TaggedItem};
use crate::stack::Stack;

/// Where an item goes among the lit-up ones: entities in draw order, then copies' items.
type Order = (u8, usize, usize);

/// What an entity's place in its list holds at rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Held {
    /// Its item.
    Item,
    /// A blank, its item being among the lit-up ones (picked).
    Lit,
    /// A blank: an end or centre point kept out of the way.
    Hidden,
}

/// An entity's place: its list, its index there, its place in draw order, and what the
/// place holds.
type Place = (usize, usize, usize, Held);

/// What the lists were made for.
#[derive(Clone)]
struct Key {
    revision: u64,
    structure: u64,
    lineage: u64,
    /// Where each copy of a block was (copies moving don't change the structure).
    copies: Vec<(InstanceId, drift_core::Instance)>,
    analyzed: Option<u64>,
    status_colors: bool,
    dark: bool,
    /// What was drawn in the other theme's ink ([`crate::on_fill::OnFill::stamp`]).
    inked: u64,
    /// The stack the lists are grouped by (none: one list).
    stack: Option<usize>,
    groups: usize,
    selection: BTreeSet<EntityId>,
    /// The one drawn heavier ([`Editor::marked`]).
    marked: Option<EntityId>,
    selected_instances: BTreeSet<InstanceId>,
    hidden: BTreeSet<EntityId>,
    always_endpoints: bool,
    editing: Option<InstanceId>,
}

/// The sketch's items at rest, grouped for drawing (see the [module](self)).
#[derive(Default)]
pub struct ItemsCache {
    key: Option<Key>,
    /// One list per stack group, then the top list (the only one without a stack).
    lists: Vec<Vec<SketchItem>>,
    /// Each entity's place (sorted by entity, to look up the few that hovering changes).
    slots: Vec<(EntityId, Place)>,
    /// Each copy's items' places, and its place among copies.
    copy_slots: HashMap<InstanceId, (Vec<(usize, usize)>, usize)>,
    /// The lit-up items at rest (what is picked), in order.
    lit: Vec<(Order, SketchItem)>,
    /// Items patched this frame, as they were.
    patched: Vec<((usize, usize), SketchItem)>,
    /// The lists' lengths before this frame added to them.
    lengths: Vec<usize>,
    /// How many times the items of what moved were made again in place (tests).
    remade: usize,
    /// How many of those gave every item its shape (most of the drawing moved; tests).
    remade_all: usize,
    /// The stack the lists are grouped by, as it was when they were made (a stack is made
    /// again with each revision, most often the same).
    stack: Option<Stack>,
}

/// A slot whose entity doesn't show (at rest, or this frame): an item that draws nothing.
fn blank() -> SketchItem {
    let mut item = SketchItem::new(drift_core::Shape::Point(drift_core::DVec2::ZERO));
    item.kind = LineKind::Solid;
    item.line_type = LineType::None;
    item
}

/// Whether two sets of lists hold the same items (a NaN in a shape equal to itself).
#[cfg(debug_assertions)]
fn same_items(a: &[Vec<SketchItem>], b: &[Vec<SketchItem>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(a, b)| a == b || format!("{a:?}") == format!("{b:?}"))
        })
}

/// How many lists come before the top one (see [`ItemsCache::lists`]).
fn group_count(ed: &Editor, stack: Option<&Stack>) -> usize {
    stack.map_or_else(|| usize::from(!ed.tucked().is_empty()), |s| s.groups.len())
}

impl ItemsCache {
    /// Bring the lists up to date for this frame, patch in what hovering changes, and return
    /// the lit-up items (drawn over everything). The lists are then [`lists`](Self::lists)
    /// until [`restore`](Self::restore).
    pub fn prepare(
        &mut self,
        ed: &Editor,
        status_colors: bool,
        dark: bool,
        stack: Option<&Stack>,
    ) -> Vec<SketchItem> {
        // What the lists are made from, compared where it is (cloned only when the lists are
        // made again): with tens of thousands of curves picked, copying the picks every
        // frame cost more than the rest of this.
        let mut hidden = ed.hidden_handles();
        hidden.extend(ed.preview_hidden.iter().copied());
        #[cfg(debug_assertions)]
        assert_eq!(
            hidden,
            ed.item_look(status_colors, dark, true).hidden(),
            "the lists' hidden set is the look's"
        );
        let stack_at = stack.map(|s| std::ptr::from_ref(s) as usize);
        let groups = group_count(ed, stack);
        let editing = ed.block_edit.map(|e| e.instance);
        // All but the revision, the analysis and the stack as the lists were made for.
        let inked = ed.on_fill(dark).stamp;
        let same_but_revision = |k: &Key| {
            k.status_colors == status_colors
                && k.dark == dark
                && k.inked == inked
                && k.groups == groups
                && k.marked == ed.marked()
                && k.always_endpoints == ed.prefs.always_endpoints
                && k.editing == editing
                && k.selection == ed.selection
                && k.selected_instances == ed.selected_instances
                && k.hidden == hidden
        };
        // (At the same revision the editor hands out the same stack: the one at that
        // address.)
        let current = self.key.as_ref().is_some_and(|k| {
            k.revision == ed.doc.revision()
                && k.analyzed == ed.analyzed()
                && k.stack == stack_at
                && same_but_revision(k)
        });
        if !current {
            // Only geometry moved since (a drag): the items of what moved take their new
            // shapes, in their places. (The drawing analyzed again, as when the drag ends:
            // every item takes what that says of it too.)
            let analyzed = (self.key.as_ref()).is_some_and(|k| k.analyzed != ed.analyzed());
            let moved = self
                .key
                .as_ref()
                .filter(|k| {
                    k.structure == ed.doc.make_up()
                        && k.lineage == ed.doc.lineage()
                        && same_but_revision(k)
                        // A stack made again for this revision that groups as the lists'
                        // did, judged by what it holds: a new one can come at the old one's
                        // address.
                        && stack == self.stack.as_ref()
                        && ed
                            .doc
                            .instances()
                            .map(|(c, i)| (c, *i))
                            .eq(k.copies.iter().copied())
                })
                .and_then(|k| ed.doc.changes_since(k.lineage, k.revision))
                .filter(|ch| !ch.layers);
            let dof = analyzed.then_some(status_colors);
            let remade = moved.is_some_and(|ch| self.reshape(ed, &ch.entities, dof));
            self.remade += usize::from(remade);
            // (The look at rest copies the picks: made only to make the lists afresh.)
            #[cfg(debug_assertions)]
            if remade {
                let mut fresh = Self::default();
                fresh.build(ed, &ed.item_look(status_colors, dark, true), stack);
                assert!(
                    same_items(&fresh.lists, &self.lists)
                        && fresh.slots == self.slots
                        && fresh.lit.len() == self.lit.len()
                        && fresh
                            .lit
                            .iter()
                            .zip(&self.lit)
                            .all(|(a, b)| { a.0 == b.0 && same_items(&[vec![a.1]], &[vec![b.1]]) }),
                    "the items reshaped differ from the items made afresh"
                );
            }
            if !remade {
                self.build(ed, &ed.item_look(status_colors, dark, true), stack);
                self.stack = stack.cloned();
            }
            self.key = Some(Key {
                revision: ed.doc.revision(),
                structure: ed.doc.make_up(),
                lineage: ed.doc.lineage(),
                copies: ed.doc.instances().map(|(c, i)| (c, *i)).collect(),
                analyzed: ed.analyzed(),
                status_colors,
                dark,
                inked,
                stack: stack_at,
                groups,
                selection: ed.selection.clone(),
                marked: ed.marked(),
                selected_instances: ed.selected_instances.clone(),
                hidden,
                always_endpoints: ed.prefs.always_endpoints,
                editing,
            });
        }
        self.lengths = self.lists.iter().map(Vec::len).collect();

        // What hovering changes: hovered, highlighted and snapped-to entities, a chain
        // being previewed, a hovered wall's parts, and all their points (which show
        // when their curve is lit up).
        // (The look with hovering, made only when something is hovered or lit: it copies the
        // picks.)
        let mut now = None;
        let mut lit_now: Vec<(Order, SketchItem)> = Vec::new();
        let mut moving: BTreeSet<EntityId> = BTreeSet::new();
        moving.extend(ed.hovered);
        moving.extend(ed.highlight.iter().copied());
        moving.extend(ed.snapped_point);
        moving.extend(ed.reach_centre());
        if let Some((_, chain)) = &ed.chain_preview {
            moving.extend(chain.iter().copied());
        }
        moving.extend(ed.hovered_pieces());
        if let Some(x) = ed.hovered_offset() {
            moving.extend(ed.offset_curves(x));
        }
        let points = ed.points_of(moving.iter().copied());
        moving.extend(points);
        // Kept corners and fillet centres their fillet or lines light up (#501).
        let muted = ed.muted_lit_by(&moving);
        moving.extend(muted);
        // (A whole chain lit for a click to pick, without its points: they don't show.)
        if let Some(chain) = ed.lit_chain() {
            moving.extend(chain.iter().copied());
        }
        for id in moving {
            let Ok(at) = self.slots.binary_search_by_key(&id, |(e, _)| *e) else {
                continue;
            };
            let (list, index, order, _) = self.slots[at].1;
            let Some(entity) = ed.doc.get(id) else {
                continue;
            };
            let look = now.get_or_insert_with(|| ed.item_look(status_colors, dark, false));
            let item = ed.entity_item(look, id, entity, &mut None);
            let in_list = match item {
                Some(TaggedItem { item, .. }) if item.emphasis == Emphasis::Normal => item,
                _ => blank(),
            };
            if let Some(TaggedItem { item, .. }) = item
                && item.emphasis == Emphasis::Hovered
            {
                lit_now.push(((0, order, 0), item));
            }
            let slot = &mut self.lists[list][index];
            if *slot != in_list {
                self.patched.push(((list, index), *slot));
                *slot = in_list;
            }
        }
        if let Some(copy) = ed.hovered_instance
            && !ed.selected_instances.contains(&copy)
            && let Some((places, order)) = self.copy_slots.get(&copy)
        {
            let look = now.get_or_insert_with(|| ed.item_look(status_colors, dark, false));
            // (At rest every item of a copy not picked is in its place, in order.)
            for (k, t) in ed.instance_tagged(look, copy).into_iter().enumerate() {
                // Under its block's fills it is lit where it is, hidden as it was.
                let in_place = if t.under.is_some() {
                    t.item
                } else {
                    lit_now.push(((1, *order, k), t.item));
                    blank()
                };
                if let Some(&(list, index)) = places.get(k) {
                    let slot = &mut self.lists[list][index];
                    self.patched.push(((list, index), *slot));
                    *slot = in_place;
                }
            }
        }
        for (k, t) in ed.lit_copy_geometry().into_iter().enumerate() {
            lit_now.push(((2, k, 0), t.item));
        }
        // Lit up at rest and now, merged in order.
        lit_now.sort_by_key(|(order, _)| *order);
        let mut lit = Vec::with_capacity(self.lit.len() + lit_now.len());
        let (mut a, mut b) = (self.lit.iter().peekable(), lit_now.iter().peekable());
        loop {
            let next = match (a.peek(), b.peek()) {
                (Some(x), Some(y)) if y.0 < x.0 => b.next(),
                (Some(_), _) => a.next(),
                (None, Some(_)) => b.next(),
                (None, None) => break,
            };
            lit.extend(next.map(|(_, item)| *item));
        }
        lit
    }

    /// The lists: one per stack group, then the top list. Without a stack, the top list,
    /// after one of the curves under copies' fills if any copy has some.
    pub fn lists(&self) -> &[Vec<SketchItem>] {
        &self.lists
    }

    /// Add an item to a list for this frame (text, which isn't kept).
    pub fn push(&mut self, list: usize, item: SketchItem) {
        self.lists[list].push(item);
    }

    /// The top list's index.
    pub fn top(&self) -> usize {
        self.lists.len() - 1
    }

    /// Undo this frame's patches and additions.
    pub fn restore(&mut self) {
        for ((list, index), item) in self.patched.drain(..).rev() {
            self.lists[list][index] = item;
        }
        for (list, len) in self.lists.iter_mut().zip(&self.lengths) {
            list.truncate(*len);
        }
    }

    /// Give the items of `changed`, and of the curves on changed points, their shapes as
    /// they are now, in their places: what a [`build`](Self::build) would give when only
    /// geometry changed since the lists were made (the same make-up, picks and look). An
    /// item's look comes from its entity's kind, style, layer, role, owner and what is
    /// picked, none of which a move changes, so only its shape is new, and its place holds
    /// what it held. With much of the drawing changed (a move of most of it), every item is
    /// given its shape: quicker than finding the curves on each changed point. With `dof`
    /// (the status colors shown or not) every item is, and what the analysis says of it
    /// with it. False (the lists then half made) if an entity shown has no shape now.
    fn reshape(&mut self, ed: &Editor, changed: &[EntityId], dof: Option<bool>) -> bool {
        if dof.is_some() || changed.len() > ed.doc.len() / 8 {
            self.remade_all += 1;
            for k in 0..self.slots.len() {
                let (id, place) = self.slots[k];
                if !self.reshape_one(ed, id, place, dof) {
                    return false;
                }
            }
            return true;
        }
        let mut ids: BTreeSet<EntityId> = changed.iter().copied().collect();
        for &id in changed {
            ids.extend(ed.index.users_of(id));
        }
        for id in ids {
            // (No place: not shown, as at rest, whatever its shape.)
            let Ok(at) = self.slots.binary_search_by_key(&id, |(e, _)| *e) else {
                continue;
            };
            if !self.reshape_one(ed, id, self.slots[at].1, None) {
                return false;
            }
        }
        true
    }

    /// [`reshape`](Self::reshape) for one entity at its place.
    fn reshape_one(&mut self, ed: &Editor, id: EntityId, place: Place, dof: Option<bool>) -> bool {
        let (list, index, order, held) = place;
        let item = match held {
            Held::Item => &mut self.lists[list][index],
            Held::Lit => match self.lit.binary_search_by_key(&(0, order, 0), |(o, _)| *o) {
                Ok(k) => &mut self.lit[k].1,
                Err(_) => return false,
            },
            // (An end or centre point kept out of the way, as most of a drawing's points
            // are: a blank, wherever it is.)
            Held::Hidden => return true,
        };
        let Some(shape) = ed.index.shape(id) else {
            return false;
        };
        item.shape = *shape;
        if let Some(status_colors) = dof {
            item.dof = ed.shown_dof(id, status_colors);
        }
        true
    }

    fn build(&mut self, ed: &Editor, rest: &crate::editor::ItemLook, stack: Option<&Stack>) {
        let groups = group_count(ed, stack);
        self.lists = vec![Vec::new(); groups + 1];
        self.slots.clear();
        self.copy_slots.clear();
        self.lit.clear();
        let top = groups;
        let list_of = |t: &TaggedItem| {
            let k = match (t.under, stack) {
                (Some(copy), Some(s)) => s.under.get(&copy).copied(),
                (Some(_), None) => Some(0),
                (None, s) => s.and_then(|s| s.group_of(t.entity, t.layer)),
            };
            k.filter(|k| *k < groups).unwrap_or(top)
        };
        let mut layer_of = None;
        self.slots.reserve(ed.doc.len());
        for (order, (id, entity)) in ed.in_draw_order().enumerate() {
            // A place for its item whether or not it shows at rest (an end point shows
            // when its curve is hovered), blank where it doesn't.
            let Some(t) = ed.entity_item_any_ends(rest, id, entity, &mut layer_of) else {
                continue;
            };
            let list = list_of(&t);
            let at = self.lists[list].len();
            let held = if ed.end_hidden(rest, id, entity) {
                self.lists[list].push(blank());
                Held::Hidden
            } else if t.item.emphasis == Emphasis::Normal {
                self.lists[list].push(t.item);
                Held::Item
            } else {
                self.lists[list].push(blank());
                self.lit.push(((0, order, 0), t.item));
                Held::Lit
            };
            self.slots.push((id, (list, at, order, held)));
        }
        for (order, (copy, _)) in ed.doc.instances().enumerate() {
            let mut places = Vec::new();
            for (k, t) in ed.instance_tagged(rest, copy).into_iter().enumerate() {
                if t.item.emphasis == Emphasis::Normal || t.under.is_some() {
                    let list = list_of(&t);
                    places.push((list, self.lists[list].len()));
                    self.lists[list].push(t.item);
                } else {
                    self.lit.push(((1, order, k), t.item));
                }
            }
            self.copy_slots.insert(copy, (places, order));
        }
        self.slots.sort_unstable_by_key(|(id, _)| *id);
    }
}

#[cfg(test)]
mod tests {
    use drift_core::blocks::{Block, BlockItem, Instance};
    use drift_core::{DVec2, Shape};

    use super::*;

    /// What gets drawn, list by list: items that draw nothing left out.
    fn drawn(items: &[SketchItem]) -> Vec<SketchItem> {
        items
            .iter()
            .filter(|i| {
                !(i.line_type == LineType::None
                    && i.kind == LineKind::Solid
                    && i.emphasis == Emphasis::Normal
                    && i.dof != drift_core::DofState::Over)
            })
            .copied()
            .collect()
    }

    /// The lists as the canvas made them every frame before they were kept.
    fn as_before(ed: &Editor, stack: Option<&Stack>) -> Vec<Vec<SketchItem>> {
        let groups = stack.map_or(0, |s| s.groups.len());
        let mut lists = vec![Vec::new(); groups + 1];
        for t in ed.items_tagged(true, false) {
            let at = (t.item.emphasis == Emphasis::Normal)
                .then(|| stack.and_then(|s| s.group_of(t.entity, t.layer)))
                .flatten()
                .filter(|k| *k < groups);
            lists[at.unwrap_or(groups)].push(t.item);
        }
        lists.iter().map(|l| drawn(l)).collect()
    }

    fn kept(cache: &mut ItemsCache, ed: &Editor, stack: Option<&Stack>) -> Vec<Vec<SketchItem>> {
        let lit = cache.prepare(ed, true, false, stack);
        let mut lists: Vec<Vec<SketchItem>> = cache.lists().iter().map(|l| drawn(l)).collect();
        lists.last_mut().unwrap().extend(drawn(&lit));
        cache.restore();
        lists
    }

    fn check(ed: &mut Editor, cache: &mut ItemsCache, what: &str) {
        for stacked in [false, true] {
            let stack = stacked.then(|| ed.stack());
            assert!(
                kept(cache, ed, stack.as_deref()) == as_before(ed, stack.as_deref()),
                "{what} (stacked: {stacked})"
            );
        }
    }

    #[test]
    fn kept_items_draw_as_a_full_rebuild_does() {
        let (mut doc, _) = crate::test_sketches::torture_sketch();
        let block = doc.add_block(Block {
            name: "Desk".into(),
            items: vec![BlockItem {
                hidden: false,
                under: false,
                shape: Shape::Line {
                    a: DVec2::ZERO,
                    b: DVec2::new(40.0, 10.0),
                },
                style: LineKind::Solid,
                appearance: Default::default(),
            }],
            ..Default::default()
        });
        let copies: Vec<InstanceId> = (0..3)
            .map(|k| {
                doc.add_instance(Instance::new(block, DVec2::new(-200.0, k as f64 * 60.0)))
                    .unwrap()
            })
            .collect();
        let mut ed = Editor::new(doc);
        ed.sync();
        let curves: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let points: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let mut cache = ItemsCache::default();
        check(&mut ed, &mut cache, "at rest");
        for k in 0..20 {
            ed.hovered = Some(curves[k * 37 % curves.len()]);
            check(&mut ed, &mut cache, "a curve hovered");
            ed.hovered = Some(points[k * 53 % points.len()]);
            check(&mut ed, &mut cache, "a point hovered");
        }
        ed.hovered = None;
        ed.highlight = curves.iter().step_by(101).copied().collect();
        ed.snapped_point = Some(points[7]);
        check(&mut ed, &mut cache, "highlight and a snap");
        ed.chain_preview = Some((curves[3], curves[3..9].iter().copied().collect()));
        check(&mut ed, &mut cache, "a chain previewed");
        ed.chain_preview = None;
        // A whole chain lit under the pointer (#924).
        ed.prefs.pick_chains = true;
        let seed = curves
            .iter()
            .copied()
            .find(|c| ed.whole_chain(*c).is_some())
            .expect("a chain");
        ed.hovered = Some(seed);
        ed.light_chain(true);
        assert!(ed.lit_chain().is_some_and(|c| c.len() > 1));
        check(&mut ed, &mut cache, "a whole chain lit");
        ed.selection = [seed].into();
        check(
            &mut ed,
            &mut cache,
            "a whole chain lit, one curve of it picked",
        );
        ed.selection.clear();
        ed.prefs.pick_chains = false;
        ed.light_chain(true);
        ed.selection = curves.iter().step_by(13).copied().collect();
        ed.hovered = Some(curves[13]);
        check(&mut ed, &mut cache, "picked and hovered");
        ed.hovered = Some(curves[14]);
        check(&mut ed, &mut cache, "picked, another hovered");
        // The active element is drawn apart (#333): another one, the selection the same,
        // lights at once (not only when something else makes the lists again).
        ed.set_active(Some(curves[26]));
        check(&mut ed, &mut cache, "an active element");
        let _ = kept(&mut cache, &ed, None);
        ed.set_active(Some(curves[39]));
        assert!(
            kept(&mut cache, &ed, None) == as_before(&ed, None),
            "another active element"
        );
        ed.hovered_instance = Some(copies[1]);
        check(&mut ed, &mut cache, "a copy hovered");
        ed.selected_instances = [copies[0]].into_iter().collect();
        ed.hovered_instance = Some(copies[0]);
        check(&mut ed, &mut cache, "a picked copy hovered");
        ed.prefs.always_endpoints = true;
        check(&mut ed, &mut cache, "end points always shown");
        // An edit: the lists are made again.
        ed.doc.begin();
        ed.doc
            .set_point(points[0], DVec2::new(-50.0, -50.0))
            .unwrap();
        ed.doc.commit("Move");
        ed.sync();
        check(&mut ed, &mut cache, "after an edit");
    }

    #[test]
    fn items_made_again_where_things_moved_draw_as_a_full_rebuild_does() {
        // Random steps on the torture sketch with a hidden and a locked layer and a few
        // fills: points moved inside a move (some, many, or most of the drawing), picks
        // changed mid-move, a fill restyled and reordered mid-move (as a carried hatch is
        // rewritten every frame), hovering, a move ended or undone, a layer shown or hidden.
        // After each, the kept lists draw as a full rebuild.
        let (doc, _) = crate::test_sketches::torture_sketch();
        let mut ed = Editor::new(doc);
        ed.sync();
        let curves: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let points: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let hidden = ed.doc.add_layer(drift_core::Layer::new("Hidden"));
        let locked = ed.doc.add_layer(drift_core::Layer::new("Locked"));
        ed.doc.begin();
        for (k, &c) in curves.iter().enumerate() {
            match k % 7 {
                1 => ed.doc.set_entity_layer(c, hidden).unwrap(),
                2 => ed.doc.set_entity_layer(c, locked).unwrap(),
                _ => {}
            }
        }
        for (id, visible, locked_now) in [(hidden, false, false), (locked, true, true)] {
            let mut layer = ed.doc.layer(id).unwrap().clone();
            layer.visible = visible;
            layer.locked = locked_now;
            ed.doc.set_layer(id, layer);
        }
        ed.doc.commit("Layers");
        ed.sync();
        let centroids: Vec<DVec2> = ed.regions().iter().take(3).map(|r| r.centroid).collect();
        for c in centroids {
            let _ = ed.add_fill_at(c);
        }
        ed.sync();
        let fills: Vec<drift_core::FillId> = ed.doc.fills().map(|(id, _)| id).collect();
        assert!(!fills.is_empty(), "fills to change");
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut cache = ItemsCache::default();
        for step in 0..250 {
            let what = match rnd(20) {
                0..=9 => "points moved",
                10 | 11 => "picks changed",
                12 | 13 => "hovered",
                14 => "move ended",
                15 => "move undone",
                16 => "a layer shown or hidden",
                17 => "most points moved",
                18 => "a fill changed",
                _ => "many points moved",
            };
            match what {
                "points moved" | "many points moved" | "most points moved" => {
                    if !ed.doc.in_transaction() {
                        ed.doc.begin();
                    }
                    let n = match what {
                        "points moved" => 1 + rnd(15),
                        "many points moved" => points.len() / 12,
                        _ => points.len() * 2,
                    };
                    let d = DVec2::new(rnd(9) as f64 - 4.0, rnd(9) as f64 - 4.0) * 0.5;
                    let mut moved = Vec::new();
                    for _ in 0..n {
                        let p = points[rnd(points.len())];
                        if let Ok(at) = ed.doc.point(p) {
                            ed.doc.set_point(p, at + d).unwrap();
                            moved.push(p);
                        }
                    }
                    // (As a drag tells the index: the curves on the points too.)
                    ed.index.update_moved_with_curves(&ed.doc, moved);
                }
                "a fill changed" => {
                    if !ed.doc.in_transaction() {
                        ed.doc.begin();
                    }
                    let id = fills[rnd(fills.len())];
                    if let Some(f) = ed.doc.fill(id) {
                        let mut f = f.clone();
                        f.order += rnd(3) as i32 - 1;
                        f.opacity = 0.25 + rnd(4) as f64 * 0.25;
                        ed.doc.set_fill(id, f);
                    }
                }
                "picks changed" => {
                    let (nc, np) = (rnd(60), rnd(4));
                    let mut picks = BTreeSet::new();
                    for _ in 0..nc {
                        picks.insert(curves[rnd(curves.len())]);
                    }
                    for _ in 0..np {
                        picks.insert(points[rnd(points.len())]);
                    }
                    ed.selection = picks;
                }
                "hovered" => {
                    ed.hovered = (rnd(3) > 0).then(|| curves[rnd(curves.len())]);
                }
                "move ended" => {
                    if ed.doc.in_transaction() {
                        ed.doc.commit("Move");
                        ed.sync();
                    }
                }
                "move undone" => {
                    if ed.doc.in_transaction() {
                        ed.doc.rollback();
                        ed.sync();
                    }
                }
                _ => {
                    if ed.doc.in_transaction() {
                        ed.doc.commit("Move");
                    }
                    let mut layer = ed.doc.layer(hidden).unwrap().clone();
                    layer.visible = !layer.visible;
                    ed.doc.begin();
                    ed.doc.set_layer(hidden, layer);
                    ed.doc.commit("Layer");
                    ed.sync();
                }
            }
            // (Stacked in every other run of 25 steps: a stack made again each revision.)
            let stack = ((step / 25) % 2 == 1).then(|| ed.stack());
            assert!(
                kept(&mut cache, &ed, stack.as_deref()) == as_before(&ed, stack.as_deref()),
                "step {step}: {what}"
            );
        }
        assert!(
            cache.remade > 30 && cache.remade_all > 3,
            "made again in place {} times, {} of them every item",
            cache.remade,
            cache.remade_all
        );
    }

    /// The drawing analyzed again as a move ends: the items keep their places and take what the
    /// analysis says now (here a conflict, and its end), as a full rebuild gives them.
    #[test]
    fn items_take_a_new_analysis_in_their_places() {
        let mut doc = drift_core::Document::new();
        let p = [(0.0, 0.0), (20.0, 0.0)].map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let line = doc.add_line(p[0], p[1]).unwrap();
        let at = DVec2::ZERO;
        for c in [
            drift_core::Constraint::Fix { point: p[0], at },
            drift_core::Constraint::Horizontal { line },
            drift_core::Constraint::Distance {
                a: p[0],
                b: p[1],
                value: 20.0,
            },
        ] {
            doc.add_constraint(c).unwrap();
        }
        let mut ed = Editor::new(doc);
        ed.selection = [line].into();
        let mut cache = ItemsCache::default();
        assert!(kept(&mut cache, &ed, None) == as_before(&ed, None));
        let lit = |cache: &mut ItemsCache, ed: &Editor| {
            let lit = cache.prepare(ed, true, false, None);
            cache.restore();
            lit[0].dof
        };
        let met = lit(&mut cache, &ed);
        for x in [47.0, 20.0] {
            ed.doc.begin();
            ed.doc.set_point(p[1], DVec2::new(x, 0.0)).unwrap();
            ed.sync();
            assert!(kept(&mut cache, &ed, None) == as_before(&ed, None));
            let (during, analyzed) = (cache.remade, ed.analyzed());
            ed.doc.commit("Move");
            ed.sync();
            assert_ne!(ed.analyzed(), analyzed);
            let now = lit(&mut cache, &ed);
            assert_eq!(
                now == met,
                x == 20.0,
                "{now:?} at {x}, {met:?} at its length"
            );
            assert!(kept(&mut cache, &ed, None) == as_before(&ed, None));
            assert_eq!(cache.remade, during + 1, "{x}: made afresh as it ended");
        }
    }

    #[test]
    fn items_regrouped_by_a_stack_made_again_draw_as_a_full_rebuild_does() {
        // Inside a move only a point moves, but the stack made again for it draws another
        // curve in another group (a fill's outline found otherwise): the lists follow it.
        // Three squares, two of them filled: a group for each fill and the layer's top.
        let mut doc = drift_core::Document::new();
        for k in 0..3 {
            let x = k as f64 * 30.0;
            let p = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
                .map(|(a, b)| doc.add_point(DVec2::new(x + a, b)));
            for i in 0..4 {
                doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
            }
        }
        let mut ed = Editor::new(doc);
        ed.sync();
        ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        ed.add_fill_at(DVec2::new(35.0, 5.0)).unwrap();
        ed.settle_areas();
        ed.sync();
        let mut cache = ItemsCache::default();
        let stack = ed.stack();
        assert!(kept(&mut cache, &ed, Some(&stack)) == as_before(&ed, Some(&stack)));
        let (curve, p) = ed
            .doc
            .iter()
            .find_map(|(id, e)| match e.kind {
                drift_core::EntityKind::Line { a, .. } => Some((id, a)),
                _ => None,
            })
            .unwrap();
        ed.doc.begin();
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at + DVec2::new(0.5, 0.0)).unwrap();
        ed.index.update_moved_with_curves(&ed.doc, [p]);
        let mut regrouped = (*ed.stack()).clone();
        // (A curve that didn't move: only the stack says it draws in another of its groups.)
        let _ = curve;
        assert!(regrouped.groups.len() >= 2);
        let other = ed
            .doc
            .iter()
            .find(|(id, e)| {
                !e.kind.is_point() && *id != curve && !ed.index.users_of(p).any(|u| u == *id)
            })
            .map(|(id, _)| id)
            .unwrap();
        let to = usize::from(
            ed.stack()
                .group_of(Some(other), ed.doc.get(other).unwrap().layer)
                == Some(0),
        );
        regrouped.curve_group.insert(other, to);
        assert!(
            kept(&mut cache, &ed, Some(&regrouped)) == as_before(&ed, Some(&regrouped)),
            "regrouped"
        );
        let same = (*ed.stack()).clone();
        assert!(
            kept(&mut cache, &ed, Some(&same)) == as_before(&ed, Some(&same)),
            "back"
        );
    }

    #[test]
    fn a_stack_made_again_at_the_old_ones_address_is_judged_by_what_it_holds() {
        // Inside a move a point moves and the stack made again for the new revision comes
        // at the old one's address (as an allocator can hand it back), grouping an unmoved
        // curve elsewhere: the lists follow what the stack holds, not where it is.
        let mut doc = drift_core::Document::new();
        for k in 0..3 {
            let x = k as f64 * 30.0;
            let p = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
                .map(|(a, b)| doc.add_point(DVec2::new(x + a, b)));
            for i in 0..4 {
                doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
            }
        }
        let mut ed = Editor::new(doc);
        ed.sync();
        ed.add_fill_at(DVec2::new(5.0, 5.0)).unwrap();
        ed.add_fill_at(DVec2::new(35.0, 5.0)).unwrap();
        ed.settle_areas();
        ed.sync();
        let mut cache = ItemsCache::default();
        // One stack value, kept at one address throughout.
        let mut stack = (*ed.stack()).clone();
        assert!(stack.groups.len() >= 2);
        assert!(kept(&mut cache, &ed, Some(&stack)) == as_before(&ed, Some(&stack)));
        let (p, other) = {
            let mut lines = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
            let (first, e) = lines.next().unwrap();
            let p = e.kind.points().next().unwrap();
            let other = lines
                .map(|(id, _)| id)
                .find(|id| *id != first && !ed.index.users_of(p).any(|u| u == *id))
                .unwrap();
            (p, other)
        };
        ed.doc.begin();
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at + DVec2::new(0.5, 0.0)).unwrap();
        ed.index.update_moved_with_curves(&ed.doc, [p]);
        let layer = ed.doc.get(other).unwrap().layer;
        let to = usize::from(stack.group_of(Some(other), layer) == Some(0));
        stack.curve_group.insert(other, to);
        assert!(
            kept(&mut cache, &ed, Some(&stack)) == as_before(&ed, Some(&stack)),
            "regrouped at the same address"
        );
    }

    #[test]
    fn kept_items_light_up_a_hovered_wall_as_a_full_rebuild_does() {
        let (doc, _) = crate::perf_tests::wall_floor();
        let mut ed = Editor::new(doc);
        ed.sync();
        let owners = ed.wall_owners();
        let mut walled: Vec<EntityId> = owners
            .of
            .iter()
            .filter(|(_, o)| matches!(o, drift_core::Owner::Wall(_)))
            .map(|(id, _)| *id)
            .collect();
        walled.sort_unstable();
        let mut cache = ItemsCache::default();
        check(&mut ed, &mut cache, "walls at rest");
        for k in 0..5 {
            ed.hovered = Some(walled[k * 97 % walled.len()]);
            check(&mut ed, &mut cache, "a wall hovered");
        }
        ed.selection = [walled[5]].into_iter().collect();
        check(&mut ed, &mut cache, "a wall picked");
    }
}
