//! Whole chains under the pointer (#924): with Click picks on Whole chain
//! ([`EditPrefs::pick_chains`]), the hover, a click, a drag and a right-click take all the
//! curves joined end to end with the one under the pointer. Tab goes down to the one curve
//! and back. With it off nothing here picks or lights anything.
//!
//! `hovered` stays the one curve: what is lit with it is [`Editor::lit_chain`].

use std::rc::Rc;

use drift_core::GroupId;

use super::*;

/// What a chain found holds for: the drawing's make-up, the group open and the one being
/// edited, and the pick filter. (Not its revision: a move leaves chains as they are.)
type ChainKey = (u64, Option<GroupId>, Option<GroupId>, PickFilter);

/// The chains found so far, one shared by all its curves (None: that curve has none), and the
/// group of every grouped entity, once it is asked for.
#[derive(Default)]
pub(crate) struct ChainCache {
    key: Option<ChainKey>,
    of: HashMap<EntityId, Option<Rc<BTreeSet<EntityId>>>>,
    groups: Option<Rc<HashMap<EntityId, GroupId>>>,
}

impl Editor {
    /// What picking the chain of curve `id` picks, whatever the preference: the curves joined
    /// end to end with it ([`chain_of`](Self::chain_of)) that can be picked, with the closed
    /// groups any of them are in. None for a point, a circle, a curve joined to nothing,
    /// and what is picked whole its own way: a wall or opening, an offset, an array's copy
    /// and a closed group.
    pub fn whole_chain(&self, id: EntityId) -> Option<Rc<BTreeSet<EntityId>>> {
        // (On a sheet the model isn't picked.)
        if self.on_sheet.is_some() {
            return None;
        }
        self.doc.get(id)?.kind.ends()?;
        if let Some(found) = self.chains_now().of.get(&id) {
            return found.clone();
        }
        let (chain, shared_by) = self.find_whole_chain(id);
        let mut cache = self.chains_now();
        for c in shared_by {
            cache.of.insert(c, chain.clone());
        }
        cache.of.insert(id, chain.clone());
        chain
    }

    /// What was found so far for the drawing as it is.
    fn chains_now(&self) -> std::cell::RefMut<'_, ChainCache> {
        let key = (
            self.doc.make_up(),
            self.open_group,
            self.edit_group(),
            self.prefs.pick_filter,
        );
        let mut cache = self.chain_cache.borrow_mut();
        if cache.key != Some(key) {
            *cache = ChainCache {
                key: Some(key),
                ..Default::default()
            };
        }
        cache
    }

    /// Whether `id` is in a closed group, looked up in a map of them all: it is made once, not
    /// for each of hundreds of picks.
    pub(super) fn in_closed_group(&self) -> impl Fn(&EntityId) -> bool + use<> {
        let groups = self
            .chains_now()
            .groups
            .get_or_insert_with(|| Rc::new(self.doc.group_index()))
            .clone();
        let open = self.open_group;
        move |id| groups.get(id).is_some_and(|g| open != Some(*g))
    }

    /// [`whole_chain`](Self::whole_chain), and the curves it is the chain of (only `id`, to
    /// have none: another may, where `id` is outside the group being edited).
    fn find_whole_chain(&self, id: EntityId) -> (Option<Rc<BTreeSet<EntityId>>>, Vec<EntityId>) {
        let own_way = |id: EntityId| self.is_made(id) || self.build_at(id).is_some();
        let closed = self.in_closed_group();
        if own_way(id) || closed(&id) {
            return (None, Vec::new());
        }
        // (The index knows the curves on a point; the document looks through them all.)
        let mut chain = if self.index.is_current(&self.doc) {
            self.walk_chain(id, |p| self.index.users_of(p).collect())
        } else {
            self.chain_of(id)
        };
        chain.retain(|c| self.in_pick_scope(*c) && !own_way(*c));
        let single: Vec<EntityId> = chain.iter().copied().filter(|c| !closed(c)).collect();
        let mut set = if single.len() < chain.len() {
            self.pick_sets(chain)
        } else {
            chain
        };
        set.retain(|c| self.can_stay_picked(*c));
        if set.len() < 2 || !set.contains(&id) {
            return (None, Vec::new());
        }
        (Some(Rc::new(set)), single)
    }

    /// The chain a click on curve `id` picks: its whole one, with Click picks on Whole chain
    /// and Tab not having gone down to the one curve.
    pub fn chain_to_pick(&self, id: EntityId) -> Option<Rc<BTreeSet<EntityId>>> {
        if !self.prefs.pick_chains {
            return None;
        }
        self.whole_chain(id)
            .filter(|c| !self.chain_single.is_some_and(|s| c.contains(&s)))
    }

    /// Whether Tab went down to one curve of the chain `id` is in: a click or a drag there
    /// takes `id` alone.
    pub(crate) fn tab_took(&self, id: EntityId) -> bool {
        self.prefs.pick_chains
            && self
                .chain_single
                .is_some_and(|s| self.whole_chain(id).is_some_and(|c| c.contains(&s)))
    }

    /// Whether the last Tab went down to one curve of its chain (for the status bar).
    pub fn tab_took_one_curve(&self) -> bool {
        self.prefs.pick_chains && self.chain_single.is_some()
    }

    /// Whether a plain drag from curve `id` would have it alone, to re-size a circle or a
    /// fillet, rather than move more with it.
    pub fn drags_alone(&self, id: EntityId) -> bool {
        if self.selection.contains(&id) {
            self.selection.len() == 1 || self.tab_took(id)
        } else {
            self.chain_to_pick(id).is_none()
        }
    }

    /// The pointer is over `hovered`: light the chain a click there picks (`still`: nothing
    /// is being dragged). Tab's one curve lasts while the pointer is on its chain (its
    /// lines' middles and its corners too), or the button is down (a drag takes what was
    /// lit when it was pressed), or a click past an annotation is about to take it.
    pub(crate) fn light_chain(&mut self, still: bool) {
        self.chain_hover = None;
        if !self.prefs.pick_chains {
            self.chain_single = None;
            self.chain_again = None;
            return;
        }
        if let Some(single) = self.chain_single
            && !self.pointer_down
            && !self.pick_cycle.is_handing()
            && !self.on_chain_of(single)
        {
            self.chain_single = None;
        }
        if still && let Some(h) = self.hovered {
            self.chain_hover = self.chain_to_pick(h).map(|chain| (h, chain));
        }
    }

    /// Whether the pointer is on the whole chain of curve `id`: a curve of it, a line's
    /// middle or an end point.
    fn on_chain_of(&self, id: EntityId) -> bool {
        let Some(chain) = self.whole_chain(id) else {
            return false;
        };
        let Some(at) = self.hovered.or(self.hovered_midpoint) else {
            return false;
        };
        chain.contains(&at)
            || self.index.users_of(at).any(|c| {
                chain.contains(&c)
                    && self
                        .doc
                        .get(c)
                        .and_then(|e| e.kind.ends())
                        .is_some_and(|ends| ends.contains(&at))
            })
    }

    /// The chain lit up under the pointer, which a click there picks.
    pub fn lit_chain(&self) -> Option<&BTreeSet<EntityId>> {
        self.chain_hover
            .as_ref()
            .filter(|(h, _)| self.hovered == Some(*h))
            .map(|(_, chain)| &**chain)
    }

    /// No chain is lit until the pointer is next over one (the app calls it each frame,
    /// before the hover: the pointer may have left the canvas, or something else may have
    /// taken it).
    pub fn clear_chain_hover(&mut self) {
        self.chain_hover = None;
    }

    /// Nothing lit, and nothing of Tab's: the tool is changed or the pointer is gone.
    pub fn forget_chain_hover(&mut self) {
        self.chain_hover = None;
        self.forget_tab();
    }

    /// What Tab took is for one click or drag.
    pub(crate) fn forget_tab(&mut self) {
        self.chain_single = None;
        self.chain_again = None;
    }

    /// Tab over a curve with a whole chain, with Click picks on Whole chain: down to the one
    /// curve, or back up. How many curves are lit then (0: the one). None elsewhere.
    pub(super) fn tab_whole_chain(&mut self) -> Option<usize> {
        if !self.prefs.pick_chains {
            return None;
        }
        // (At a line's middle too, and at a corner with the one curve taken already.)
        let curve = self
            .hovered
            .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point()));
        let h = curve.or(self.hovered_midpoint).or(self.chain_single)?;
        let chain = self.whole_chain(h)?;
        self.chain_preview = None;
        // (At a line's middle, the line: a click there takes it now, not its midpoint.)
        if curve.is_none() && self.hovered_midpoint == Some(h) {
            self.hovered = Some(h);
            self.hovered_midpoint = None;
        }
        // (The click-again cycle goes on from where it was, so what is lit on the spot of the
        // last click is still what the next one there picks.)
        let back = self.chain_single.is_some_and(|s| chain.contains(&s));
        self.chain_single = (!back).then_some(h);
        self.chain_again = (back && self.hovered == Some(h)).then_some(h);
        let n = if back { chain.len() } else { 0 };
        self.chain_hover = (back && self.hovered == Some(h)).then_some((h, chain));
        Some(n)
    }

    /// Pick the whole chain a click on curve `id` picks, `id` active (a right-click there).
    /// False, with nothing changed, where a click picks no chain.
    pub fn pick_chain_at(&mut self, id: EntityId) -> bool {
        let Some(chain) = self.chain_to_pick(id) else {
            return false;
        };
        self.set_picked_seg(None);
        self.selection = (*chain).clone();
        self.note_click(clicked::On::Part(id), chain.iter().copied());
        self.set_active(Some(id));
        self.sync_group_fills();
        true
    }
}
