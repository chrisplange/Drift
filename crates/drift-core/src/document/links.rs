//! Linked views and their links: the records, and the guides among the drawing's constants.

use super::*;
use crate::links::{Link, LinkId, LinkedView, LinkedViewId};

/// The links, and which of them each guide line is of (a solve asks for each of its curves).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Links {
    of: BTreeMap<LinkId, Link>,
    by_line: BTreeMap<EntityId, LinkId>,
}

impl Links {
    pub(super) fn get(&self, id: LinkId) -> Option<&Link> {
        self.of.get(&id)
    }

    pub(super) fn ids(&self) -> impl Iterator<Item = LinkId> + '_ {
        self.of.keys().copied()
    }

    /// The guides' lines, in id order.
    pub(super) fn lines(&self) -> impl Iterator<Item = &EntityId> {
        self.by_line.keys()
    }

    pub(super) fn is_line(&self, id: EntityId) -> bool {
        self.by_line.contains_key(&id)
    }

    /// Put `link` in as `id`, or take `id` out.
    pub(super) fn put(&mut self, id: LinkId, link: Option<Link>) {
        let was = match link {
            Some(l) => self.of.insert(id, l),
            None => self.of.remove(&id),
        };
        // (Undo puts links back one by one: another may have this one's old line already.)
        if let Some(was) = was.and_then(|l| l.made)
            && self.by_line.get(&was.line) == Some(&id)
        {
            self.by_line.remove(&was.line);
        }
        if let Some(made) = link.and_then(|l| l.made) {
            self.by_line.insert(made.line, id);
        }
    }
}

impl Document {
    pub fn linked_views(&self) -> impl Iterator<Item = (LinkedViewId, &LinkedView)> {
        self.linked_views.iter().map(|(id, v)| (*id, v))
    }

    pub fn linked_view(&self, id: LinkedViewId) -> Option<&LinkedView> {
        self.linked_views.get(&id)
    }

    fn check_linked_view(&self, v: &LinkedView) -> Result<(), DocumentError> {
        if !v.is_valid() {
            return Err(DocumentError::InvalidValue);
        }
        if v.mark.is_some_and(|m| !self.is_view_mark(m)) {
            return Err(DocumentError::Degenerate("linked view without its mark"));
        }
        Ok(())
    }

    /// Whether annotation `id` is a section or elevation mark.
    fn is_view_mark(&self, id: AnnotationId) -> bool {
        matches!(
            self.annotations.get(&id),
            Some(Annotation::Section { .. } | Annotation::Elevation { .. })
        )
    }

    pub fn add_linked_view(&mut self, v: LinkedView) -> Result<LinkedViewId, DocumentError> {
        self.check_linked_view(&v)?;
        let id = LinkedViewId(self.next_wall());
        self.touch_key(Key::LinkedView(id));
        self.linked_views.insert(id, v);
        Ok(id)
    }

    /// Insert a linked view with a known id (loading a file).
    pub fn insert_linked_view(
        &mut self,
        id: LinkedViewId,
        v: LinkedView,
    ) -> Result<(), DocumentError> {
        self.check_linked_view(&v)?;
        self.next_wall_id = self.next_wall_id.max(id.0.saturating_add(1));
        self.touch_key(Key::LinkedView(id));
        self.linked_views.insert(id, v);
        Ok(())
    }

    /// Replace a linked view's record. Its guides are put where it says by the links'
    /// regeneration (`drift_geom::links`), not here.
    pub fn set_linked_view(
        &mut self,
        id: LinkedViewId,
        v: LinkedView,
    ) -> Result<(), DocumentError> {
        if self.linked_views.get(&id).is_none_or(|was| *was == v) {
            return Ok(());
        }
        self.check_linked_view(&v)?;
        self.touch_key(Key::LinkedView(id));
        self.linked_views.insert(id, v);
        Ok(())
    }

    /// Remove a linked view and its links. Their guides stay, as plain construction lines,
    /// unless the caller deletes them.
    pub fn remove_linked_view(&mut self, id: LinkedViewId) {
        if !self.linked_views.contains_key(&id) {
            return;
        }
        let links: Vec<LinkId> = self
            .links()
            .filter(|(_, l)| l.view == id)
            .map(|(l, _)| l)
            .collect();
        for l in links {
            self.remove_link(l);
        }
        self.touch_key(Key::LinkedView(id));
        self.linked_views.remove(&id);
    }

    /// Views made from annotation `mark` let go of it, if it is no longer a mark.
    pub(super) fn unmark_linked_views(&mut self, mark: AnnotationId) {
        if self.is_view_mark(mark) {
            return;
        }
        let of_it: Vec<LinkedViewId> = self
            .linked_views()
            .filter(|(_, v)| v.mark == Some(mark))
            .map(|(id, _)| id)
            .collect();
        for id in of_it {
            self.touch_key(Key::LinkedView(id));
            if let Some(v) = self.linked_views.get_mut(&id) {
                v.mark = None;
            }
        }
    }

    pub fn links(&self) -> impl Iterator<Item = (LinkId, &Link)> {
        self.links.of.iter().map(|(id, l)| (*id, l))
    }

    pub fn link(&self, id: LinkId) -> Option<&Link> {
        self.links.get(id)
    }

    pub fn has_links(&self) -> bool {
        !self.links.of.is_empty()
    }

    /// The link whose guide line `id` is.
    pub fn link_of_guide(&self, id: EntityId) -> Option<LinkId> {
        self.links.by_line.get(&id).copied()
    }

    /// `l` as link `id` (None: a new one): in a view there is, its guide a line between its
    /// two points that is no other link's.
    fn check_link(&self, id: Option<LinkId>, l: &Link) -> Result<(), DocumentError> {
        if !self.linked_views.contains_key(&l.view) {
            return Err(DocumentError::Degenerate("link without its view"));
        }
        if let Some(g) = l.made {
            let ends = match self.entities.get(&g.line).map(|e| e.kind) {
                Some(EntityKind::Line { a, b }) => [a, b],
                Some(_) => {
                    return Err(DocumentError::WrongKind {
                        id: g.line,
                        expected: "a line",
                    });
                }
                None => return Err(DocumentError::Missing(g.line)),
            };
            if ends != [g.a, g.b] && ends != [g.b, g.a] {
                return Err(DocumentError::Degenerate("guide"));
            }
            if self.link_of_guide(g.line).is_some_and(|o| Some(o) != id) {
                return Err(DocumentError::Degenerate("guide of two links"));
            }
        }
        Ok(())
    }

    /// Add a link. Its guide is made by the links' regeneration (`drift_geom::links`), not
    /// here.
    pub fn add_link(&mut self, l: Link) -> Result<LinkId, DocumentError> {
        self.check_link(None, &l)?;
        let id = LinkId(self.next_wall());
        self.touch_key(Key::Link(id));
        self.links.put(id, Some(l));
        Ok(id)
    }

    /// Insert a link with a known id (loading a file).
    pub fn insert_link(&mut self, id: LinkId, l: Link) -> Result<(), DocumentError> {
        self.check_link(Some(id), &l)?;
        self.next_wall_id = self.next_wall_id.max(id.0.saturating_add(1));
        self.touch_key(Key::Link(id));
        self.links.put(id, Some(l));
        Ok(())
    }

    /// Replace a link's record (its source, or the guide it made).
    pub fn set_link(&mut self, id: LinkId, l: Link) -> Result<(), DocumentError> {
        if self.links.get(id).is_none_or(|was| *was == l) {
            return Ok(());
        }
        self.check_link(Some(id), &l)?;
        self.touch_key(Key::Link(id));
        self.links.put(id, Some(l));
        Ok(())
    }

    /// Remove a link. Its guide stays, as a plain construction line, unless the caller
    /// deletes it.
    pub fn remove_link(&mut self, id: LinkId) {
        if self.links.get(id).is_some() {
            self.touch_key(Key::Link(id));
            self.links.put(id, None);
        }
    }

    /// Links whose guide was deleted go (and come back with it on undo). One whose source
    /// was deleted stays: its guide is broken, not gone.
    pub(super) fn prune_links(&mut self) {
        let gone: Vec<LinkId> = self
            .links
            .by_line
            .iter()
            .filter(|(line, _)| !self.entities.contains_key(line))
            .map(|(_, id)| *id)
            .collect();
        for id in gone {
            self.remove_link(id);
        }
    }

    /// Links that follow point `from` follow `into`, which it was merged into.
    pub(super) fn relink(&mut self, from: EntityId, into: EntityId) {
        let changed: Vec<(LinkId, Link)> = self
            .links()
            .filter_map(|(id, l)| {
                let mut l2 = *l;
                l2.source.replace_point(from, into);
                (l2 != *l).then_some((id, l2))
            })
            .collect();
        for (id, l) in changed {
            self.touch_key(Key::Link(id));
            self.links.put(id, Some(l));
        }
    }
}
