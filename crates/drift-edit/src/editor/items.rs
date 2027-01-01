//! The sketch as drawable items, styled and tagged for the canvas.

use super::*;

impl Editor {
    /// Render items: each entity with its layer's (or its own) weight and line type, and either
    /// constraint-status colours or layer colours (adjusted for contrast with the theme).
    pub fn items_styled(&self, status_colors: bool, dark: bool) -> Vec<SketchItem> {
        self.items_tagged(status_colors, dark)
            .into_iter()
            .map(|t| t.item)
            .collect()
    }

    /// [`items_styled`](Self::items_styled), each item with the entity and layer it draws:
    /// what stacking fills and curves by object needs. Lit-up (hovered, picked) items come
    /// last.
    pub fn items_tagged(&self, status_colors: bool, dark: bool) -> Vec<TaggedItem> {
        let look = self.item_look(status_colors, dark, false);
        let mut items = Vec::with_capacity(self.doc.len());
        let mut emphasized = Vec::new();
        let mut layer_of = None;
        for (id, entity) in self.in_draw_order() {
            if let Some(tagged) = self.entity_item(&look, id, entity, &mut layer_of) {
                if tagged.item.emphasis == Emphasis::Normal {
                    items.push(tagged);
                } else {
                    // Draw emphasized items last so they sit on top.
                    emphasized.push(tagged);
                }
            }
        }
        // Copies of blocks (not the one being edited in place).
        for (id, _) in self.doc.instances() {
            for tagged in self.instance_tagged(&look, id) {
                if tagged.item.emphasis == Emphasis::Normal {
                    items.push(tagged);
                } else {
                    emphasized.push(tagged);
                }
            }
        }
        emphasized.extend(self.lit_copy_geometry());
        items.extend(emphasized);
        items
    }

    /// What decides how items look this frame. `rest`: as if nothing were hovered (nothing
    /// lit up but what is picked), for lists kept from frame to frame (see
    /// [`ItemsCache`](crate::frame_items::ItemsCache)).
    pub(crate) fn item_look(&self, status_colors: bool, dark: bool, rest: bool) -> ItemLook {
        let mut hidden: IdSet = self.hidden_handles_in();
        hidden.extend(self.preview_hidden.iter().copied());
        let shown_ends = if rest {
            ShownEnds {
                all_ends: self.prefs.always_endpoints,
                shown: self.points_among(self.selection.iter().copied()).collect(),
            }
        } else {
            self.shown_ends()
        };
        let picked_pieces = self.picked_pieces();
        let hovered_pieces = if rest {
            IdSet::default()
        } else {
            self.hovered_pieces()
        };
        let hovered_offset = self.hovered_offset().filter(|_| !rest);
        let wall_owners = hovered_offset.is_some().then(|| self.wall_owners());
        ItemLook {
            status_colors,
            dark,
            on_fill: self.on_fill(dark),
            rest,
            muted: self.muted_points(),
            hidden,
            shown_ends,
            selected: self.selection.iter().copied().collect(),
            marked: self.marked(),
            picked_pieces,
            hovered_pieces,
            hovered_offset,
            wall_owners,
        }
    }

    /// Which end and centre points show now (with what is hovered): the same rule draws them
    /// and lets the select tool pick them (#259).
    pub(crate) fn shown_ends(&self) -> ShownEnds {
        ShownEnds {
            all_ends: self.prefs.always_endpoints,
            shown: self.touched_points_in(),
        }
    }

    /// Whether the select tool passes over point `id`: a centre that `ends` doesn't draw.
    /// (An end point is on its curve: the pointer on it lights the curve up, and so the point,
    /// as it does with only points pickable; so end points stay pickable.)
    pub(crate) fn end_unseen(&self, ends: &ShownEnds, id: EntityId) -> bool {
        let role = self.index.role(id);
        role == Some(PointRole::Center)
            && self.doc.get(id).is_some_and(|e| e.kind.is_point())
            && ends.hides(role, id)
    }

    /// A curve's centre point, and how far its circle reaches from it (an ellipse's: its
    /// longer half-axis): what [`reach`](Editor::reach) keeps in view.
    pub(crate) fn centre_and_reach(&self, curve: EntityId) -> Option<(EntityId, f64)> {
        let d = |a: EntityId, b: EntityId| -> Option<f64> {
            Some(self.doc.point(a).ok()?.distance(self.doc.point(b).ok()?))
        };
        match self.doc.get(curve)?.kind {
            EntityKind::Circle { center, radius } => Some((center, radius)),
            EntityKind::Arc { center, start, .. } => Some((center, d(center, start)?)),
            EntityKind::Ellipse {
                center,
                major,
                minor,
            }
            | EntityKind::EllipseArc {
                center,
                major,
                minor,
                ..
            } => Some((center, d(center, major)?.max(d(center, minor)?))),
            _ => None,
        }
    }

    /// The centre [`reach`](Editor::reach) keeps shown, if any.
    pub fn reach_centre(&self) -> Option<EntityId> {
        self.reach
            .and_then(|c| self.centre_and_reach(c))
            .map(|(centre, _)| centre)
    }

    /// After a select-tool hover that lit `hovered` at `at` (`empty`: nothing under the
    /// pointer but empty canvas or a fill): a curve with a centre is the one to reach
    /// into; its centre keeps it; empty canvas within its circle (and the pick radius)
    /// keeps it; anything else lets go (#259).
    pub(crate) fn update_reach(
        &mut self,
        hovered: Option<EntityId>,
        empty: bool,
        at: DVec2,
        tol: f64,
    ) {
        if let Some(h) = hovered
            && self.centre_and_reach(h).is_some()
        {
            self.reach = Some(h);
            return;
        }
        let keep = self
            .reach
            .and_then(|c| self.centre_and_reach(c))
            .is_some_and(|(centre, r)| {
                hovered == Some(centre)
                    || (empty
                        && hovered.is_none()
                        && self
                            .doc
                            .point(centre)
                            .is_ok_and(|c| c.distance(at) <= r + tol))
            });
        if !keep {
            self.reach = None;
        }
    }

    /// [`end_unseen`](Self::end_unseen) for one point under the pointer, without making the
    /// set of every lit point: a centre is drawn when it, or a curve it is a point of, is
    /// hovered, highlighted, picked or snapped to (as [`touched_points`](Self::touched_points)
    /// has it). Only a centre that nothing lights directly looks through the picked curves.
    pub(crate) fn centre_unseen(&self, id: EntityId) -> bool {
        if self.index.role(id) != Some(PointRole::Center)
            || !self.doc.get(id).is_some_and(|e| e.kind.is_point())
        {
            return false;
        }
        let lit = |c: &EntityId| *c == id;
        if self.selection.contains(&id)
            || self.hovered.iter().any(lit)
            || self.highlight.contains(&id)
            || self.snapped_point.iter().any(lit)
            || self.reach_centre() == Some(id)
        {
            return false;
        }
        let centres = |c: &EntityId| {
            self.doc
                .get(*c)
                .is_some_and(|e| !e.kind.is_point() && e.kind.points().any(|p| p == id))
        };
        !(self.hovered.iter().any(centres)
            || self.highlight.iter().any(centres)
            || self.selection.iter().any(centres))
    }

    /// The points of `ids`: points themselves, curves' defining points.
    pub(crate) fn points_of(&self, ids: impl IntoIterator<Item = EntityId>) -> BTreeSet<EntityId> {
        self.points_among(ids).collect()
    }

    /// [`points_of`](Self::points_of) one by one, as they come: a point more than once if
    /// several of `ids` have it.
    pub(crate) fn points_among(
        &self,
        ids: impl IntoIterator<Item = EntityId>,
    ) -> impl Iterator<Item = EntityId> {
        ids.into_iter()
            .filter_map(|id| Some((id, &self.doc.get(id)?.kind)))
            .flat_map(|(id, kind)| {
                // (A point has no points of its own.)
                let point = kind.is_point().then_some(id);
                point.into_iter().chain(kind.points())
            })
    }

    /// The sketch's entities layer by layer, in their draw order: one pass into each layer's
    /// list (sorting every entity each frame showed on big drawings with many layers).
    pub(crate) fn in_draw_order(&self) -> impl Iterator<Item = (EntityId, &drift_core::Entity)> {
        // (Sorted by layer to search: a drawing whose entities take turns between layers looks
        // one up for each.)
        let mut ranks: Vec<(drift_core::LayerId, usize)> = (self.doc.layers().enumerate())
            .map(|(rank, (l, _))| (l, rank))
            .collect();
        ranks.sort_unstable();
        // (All on one layer: in the order they come.)
        let one = ranks.len() < 2;
        let as_they_come = one.then(|| self.doc.iter()).into_iter().flatten();
        let mut by_rank: Vec<Vec<(EntityId, &drift_core::Entity)>> = vec![Vec::new(); ranks.len()];
        let mut last: Option<(drift_core::LayerId, usize)> = None;
        for (id, e) in (!one).then(|| self.doc.iter()).into_iter().flatten() {
            let rank = match last {
                Some((l, r)) if l == e.layer => r,
                _ => {
                    let r = ranks
                        .binary_search_by_key(&e.layer, |(l, _)| *l)
                        .map_or(0, |k| ranks[k].1);
                    last = Some((e.layer, r));
                    r
                }
            };
            by_rank[rank].push((id, e));
        }
        as_they_come.chain(by_rank.into_iter().flatten())
    }

    /// One entity's item, if it shows. `layer_of` remembers the last layer looked up.
    pub(crate) fn entity_item<'a>(
        &'a self,
        look: &ItemLook,
        id: EntityId,
        entity: &drift_core::Entity,
        layer_of: &mut Option<(drift_core::LayerId, &'a drift_core::Layer)>,
    ) -> Option<TaggedItem> {
        self.entity_item_with(look, id, entity, layer_of, true)
    }

    /// [`entity_item`](Self::entity_item) as if every end and centre point showed.
    pub(crate) fn entity_item_any_ends<'a>(
        &'a self,
        look: &ItemLook,
        id: EntityId,
        entity: &drift_core::Entity,
        layer_of: &mut Option<(drift_core::LayerId, &'a drift_core::Layer)>,
    ) -> Option<TaggedItem> {
        self.entity_item_with(look, id, entity, layer_of, false)
    }

    /// Whether `look` keeps an end or centre point out of the way (see
    /// [`entity_item`](Self::entity_item)).
    pub(crate) fn end_hidden(
        &self,
        look: &ItemLook,
        id: EntityId,
        entity: &drift_core::Entity,
    ) -> bool {
        entity.kind.is_point() && look.shown_ends.hides(self.index.role(id), id)
    }

    /// What the analysis says of an entity, as its item shows it: a conflict always, how far
    /// it is defined only with `status_colors`.
    pub(crate) fn shown_dof(&self, id: EntityId, status_colors: bool) -> DofState {
        match self.analysis().definitions.get(&id) {
            Some(Definition::Over) => DofState::Over,
            Some(Definition::Under) if status_colors => DofState::Under,
            Some(Definition::Full) if status_colors => DofState::Full,
            _ => DofState::Unknown,
        }
    }

    fn entity_item_with<'a>(
        &'a self,
        look: &ItemLook,
        id: EntityId,
        entity: &drift_core::Entity,
        layer_of: &mut Option<(drift_core::LayerId, &'a drift_core::Layer)>,
        ends: bool,
    ) -> Option<TaggedItem> {
        if look.hidden.contains(&id) {
            return None;
        }
        // (A curve has none.)
        let role = (entity.kind.is_point())
            .then(|| self.index.role(id))
            .flatten();
        // End and centre points of untouched curves stay out of the way.
        if ends && entity.kind.is_point() && look.shown_ends.hides(role, id) {
            return None;
        }
        let shape = self.index.shape(id)?;
        let layer = match *layer_of {
            Some((l, layer)) if l == entity.layer => layer,
            _ => {
                let layer = self.doc.layer_of(id);
                *layer_of = Some((entity.layer, layer));
                layer
            }
        };
        let look_of = entity.appearance;
        let color = if look.status_colors {
            None
        } else {
            look_of
                .color
                .or(layer.color)
                .map(|c| contrast(c.0, look.dark))
        };
        let mut item = SketchItem::new(*shape)
            .with_kind(entity.style)
            .with_dof(self.shown_dof(id, look.status_colors))
            .with_look(
                color.flatten(),
                look_of.weight.unwrap_or(layer.weight).0,
                look_of.line_type.unwrap_or(layer.line_type),
            );
        // On a fill the theme's line colour doesn't show against, the other theme's ink (a
        // curve still to be defined keeps its status colour, which shows).
        if item.color.is_none()
            && entity.style == drift_core::LineKind::Solid
            && !entity.kind.is_point()
            && !matches!(
                item.dof,
                drift_core::DofState::Under | drift_core::DofState::Over
            )
            && look.on_fill.curves.contains(&id)
        {
            item.color = Some(crate::on_fill::ink(look.dark));
        }
        // End and centre points are small markers; handles and lone points full size.
        if role.is_some_and(|r| r != PointRole::Standalone && r != PointRole::Handle) {
            item = item.as_vertex();
        }
        // A kept corner or a fillet's centre: a muted cross unless what it belongs to is
        // lit up (#501).
        if entity.kind.is_point()
            && look.muted.muted(id, |e| {
                look.selected.contains(&e)
                    || (!look.rest
                        && (self.hovered == Some(e)
                            || self.highlight.contains(&e)
                            || self.snapped_point == Some(e)))
            })
        {
            item = item.as_marker();
        }
        let owner = look.wall_owners.as_ref().and_then(|o| o.get(id));
        let offset = match owner {
            Some(drift_core::Owner::Offset(x)) => Some(x),
            _ => None,
        };
        let emphasis = if look.marked == Some(id) {
            Emphasis::Active
        } else if look.selected.contains(&id) || look.picked_pieces.contains(&id) {
            Emphasis::Selected
        } else if !look.rest
            && (look.hovered_pieces.contains(&id)
                || (offset.is_some() && offset == look.hovered_offset)
                || self.hovered == Some(id)
                || self.highlight.contains(&id)
                || self.snapped_point == Some(id)
                || self
                    .chain_preview
                    .as_ref()
                    .is_some_and(|(_, set)| set.contains(&id))
                || self.lit_chain().is_some_and(|set| set.contains(&id)))
        {
            Emphasis::Hovered
        } else {
            Emphasis::Normal
        };
        if emphasis != Emphasis::Normal {
            item = item.with_emphasis(emphasis);
        }
        Some(TaggedItem {
            entity: Some(id),
            layer: entity.layer,
            under: None,
            item,
        })
    }

    /// A copy of a block's items (none while it is edited in place or its layer is hidden).
    pub(crate) fn instance_tagged(
        &self,
        look: &ItemLook,
        id: drift_core::InstanceId,
    ) -> Vec<TaggedItem> {
        let editing = self.block_edit.map(|e| e.instance);
        let Some(i) = self.doc.instance(id) else {
            return Vec::new();
        };
        let Some(layer) = self.doc.layer(i.layer) else {
            return Vec::new();
        };
        if !layer.visible || Some(id) == editing {
            return Vec::new();
        }
        let emphasis = if self.selected_instances.contains(&id) {
            Emphasis::Selected
        } else if !look.rest && self.hovered_instance == Some(id) {
            Emphasis::Hovered
        } else {
            Emphasis::Normal
        };
        let mut out = Vec::new();
        for item in self.doc.instance_shown(id) {
            if matches!(item.shape, Shape::Point(_)) {
                continue;
            }
            let look_of = item.appearance;
            let color = if look.status_colors {
                None
            } else {
                look_of
                    .color
                    .or(layer.color)
                    .map(|c| contrast(c.0, look.dark))
            };
            let sketch = SketchItem::new(item.shape)
                .with_kind(item.style)
                .with_look(
                    color.flatten(),
                    look_of.weight.unwrap_or(layer.weight).0,
                    look_of.line_type.unwrap_or(layer.line_type),
                )
                .with_emphasis(emphasis);
            out.push(TaggedItem {
                entity: None,
                under: item.under.then_some(id),
                layer: i.layer,
                item: sketch,
            });
        }
        // Its block's text, as texts of the drawing are drawn: their letters' outlines.
        for (text, shapes) in self.instance_text_outlines(id) {
            let color = if look.status_colors {
                None
            } else {
                text.appearance
                    .color
                    .or(layer.color)
                    .and_then(|c| contrast(c.0, look.dark))
            };
            out.extend(shapes.into_iter().map(|shape| {
                TaggedItem {
                    entity: None,
                    under: None,
                    layer: i.layer,
                    item: SketchItem::new(shape)
                        .with_look(color, 0, drift_core::LineType::Continuous)
                        .with_emphasis(emphasis),
                }
            }));
        }
        out
    }
}

/// What decides how the sketch's items look (see [`Editor::item_look`]).
pub(crate) struct ItemLook {
    /// What is drawn in the other theme's ink: it lies on a fill the theme's own line
    /// colour doesn't show against.
    pub(crate) on_fill: std::rc::Rc<crate::on_fill::OnFill>,
    status_colors: bool,
    dark: bool,
    rest: bool,
    hidden: IdSet,
    shown_ends: ShownEnds,
    /// The editor's selection, for the same lookup.
    selected: IdSet,
    /// The one drawn heavier (see [`Editor::marked`]).
    marked: Option<EntityId>,
    /// What picked wall segments made (see [`Editor::picked_pieces`]), and the one hovered.
    picked_pieces: IdSet,
    hovered_pieces: IdSet,
    hovered_offset: Option<drift_core::OffsetId>,
    wall_owners: Option<std::rc::Rc<drift_core::Owners>>,
    /// The points drawn muted when nothing they belong to is lit (#501).
    muted: std::rc::Rc<super::muted_points::MutedPoints>,
}

/// Which end and centre points show (#259): every end point with View → End points on, and
/// the end and centre points of what is hovered, highlighted, picked or snapped to. A
/// centre shows only with its curve, the toggle or not.
pub(crate) struct ShownEnds {
    all_ends: bool,
    /// (Looked up once per entity of the drawing: hashed, not searched.)
    shown: IdSet,
}

impl ShownEnds {
    /// Whether a point in `role` stays out of the way (not drawn, not picked).
    pub(crate) fn hides(&self, role: Option<PointRole>, id: EntityId) -> bool {
        match role {
            Some(PointRole::Endpoint) => !self.all_ends && !self.shown.contains(&id),
            Some(PointRole::Center) => !self.shown.contains(&id),
            _ => false,
        }
    }
}

impl ItemLook {
    /// Entities hidden (handles not showing, a tool's preview standing in for them). Only
    /// a debug build's check reads it (`frame_items`), so a release build has none: a
    /// release test build with `-D warnings` (the solver bar's) would fail on dead code.
    #[cfg(debug_assertions)]
    pub(crate) fn hidden(&self) -> BTreeSet<EntityId> {
        self.hidden.iter().copied().collect()
    }
}

/// A render item with what it draws: the entity (none for a copy of a block) and its layer.
#[derive(Clone, Copy, Debug)]
pub struct TaggedItem {
    pub entity: Option<EntityId>,
    pub layer: drift_core::LayerId,
    /// A curve of this copy that draws under its block's fills.
    pub under: Option<drift_core::InstanceId>,
    pub item: SketchItem,
}

/// A layer colour that would be hard to see on the theme's background (WCAG contrast ratio
/// under 2:1, e.g. black on the dark theme) is shown as the theme's foreground instead
/// (`None`), like AutoCAD's colour 7.
pub fn contrast(c: [u8; 3], dark: bool) -> Option<[u8; 3]> {
    let linear = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2]);
    let background: f64 = if dark { 0.012 } else { 0.95 };
    let ratio = (lum.max(background) + 0.05) / (lum.min(background) + 0.05);
    (ratio >= 2.0).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entities draw layer by layer in the layers' order, not their ids', each layer's in
    /// id order; every one of them once.
    #[test]
    fn entities_draw_in_their_layers_order() {
        let mut ed = Editor::default();
        let drawn =
            |ed: &Editor| -> Vec<EntityId> { ed.in_draw_order().map(|(id, _)| id).collect() };
        let ids: Vec<EntityId> = (0..12)
            .map(|k| ed.doc.add_point(DVec2::new(k as f64, 0.0)))
            .collect();
        assert_eq!(drawn(&ed), ids, "one layer");

        let [a, b, c] = ["A", "B", "C"].map(|n| ed.doc.add_layer(drift_core::Layer::new(n)));
        // They take turns between the layers; the drawing's first layer is left empty.
        for (k, id) in ids.iter().enumerate() {
            ed.doc.set_entity_layer(*id, [a, b, c][k % 3]).unwrap();
        }
        let on = |turns: [usize; 3]| -> Vec<EntityId> {
            let of = |t: usize| ids.iter().copied().skip(t).step_by(3);
            turns.into_iter().flat_map(of).collect()
        };
        assert_eq!(drawn(&ed), on([0, 1, 2]), "as the layers were made");
        ed.doc.reorder_layer(c, 0);
        assert_eq!(drawn(&ed), on([2, 0, 1]), "C at the bottom");
        ed.doc.reorder_layer(a, 3);
        assert_eq!(drawn(&ed), on([2, 1, 0]), "A on top");
    }
}
