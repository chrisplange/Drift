//! Copying what is placed on a sheet (Copy, Paste and Duplicate there): its views and its own
//! annotations. Also moving annotations along with other things picked there, and a view
//! with its annotations to another sheet.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{
    Anchor, Bounds, DVec2, NamedStyle, PaperSymbol, PortId, Sheet, SheetAnnotation,
    SheetAnnotationId, SheetId, SheetItem, SheetLeader, StyleId, ViewId, Viewport,
};

use crate::editor::{EditError, Editor};
use crate::sheet_annotations::Now;
use crate::sheet_leaders::{port_at, stand_in_ports};

/// A view as it was placed on the sheet it was copied off, whole (its id is what the copied
/// annotations named it by, if any did).
#[derive(Clone, Debug, PartialEq)]
struct CopiedPort(Viewport);

/// Views and annotations copied off a sheet, with the view each viewport the annotations were
/// tied to showed. They hold ids of the drawing they came from, so they are only good in that
/// drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetCopies {
    pub from: SheetId,
    views: Vec<CopiedPort>,
    items: Vec<SheetAnnotation>,
    ports: Vec<(PortId, ViewId)>,
    /// Where each note's leaders pointed on the paper.
    tips: Vec<Vec<Option<DVec2>>>,
    /// The named styles the annotations followed, as they were.
    styles: BTreeMap<StyleId, NamedStyle>,
    /// What was grouped among them, by place in `views` and in `items`.
    groups: Vec<(Vec<usize>, Vec<usize>)>,
    /// What stays locked, by place in `items`: of what is moved to another sheet (a copy
    /// isn't locked).
    locked: Vec<usize>,
}

impl SheetCopies {
    /// What the legends among them list, and whose.
    pub fn legends(&self) -> Vec<(drift_core::TableSource, drift_core::Shows)> {
        let all = self.items.iter().filter_map(|a| match a {
            SheetAnnotation::Table(t) if t.source.is_legend() => Some((t.source, t.shows)),
            _ => None,
        });
        all.collect()
    }

    /// Whether some of the annotations draw a block `doc` no longer has.
    pub fn lost_block(&self, doc: &drift_core::Document) -> bool {
        let mut blocks = self.items.iter().filter_map(SheetAnnotation::block);
        blocks.any(|b| doc.block(b).is_none())
    }

    /// With what `sheet` groups grouped among the copies too: `views` (indices) and `ids`
    /// are what they were copied from, in order.
    #[must_use]
    pub fn grouped_as(mut self, sheet: &Sheet, views: &[usize], ids: &[SheetAnnotationId]) -> Self {
        let places = |g: &BTreeSet<SheetItem>| {
            let port = |i: &usize| sheet.view_item(*i).is_some_and(|v| g.contains(&v));
            let views = views.iter().enumerate().filter(|(_, i)| port(i));
            let its = |a: &SheetAnnotationId| g.contains(&SheetItem::Annotation(*a));
            let items = ids.iter().enumerate().filter(|(_, a)| its(a));
            (
                views.map(|(k, _)| k).collect::<Vec<_>>(),
                items.map(|(k, _)| k).collect::<Vec<_>>(),
            )
        };
        self.groups = sheet.groups.iter().map(places).collect();
        self.groups.retain(|(v, i)| v.len() + i.len() > 1);
        self
    }

    /// How many annotations.
    pub fn annotations(&self) -> usize {
        self.items.len()
    }

    /// How many views.
    pub fn views(&self) -> usize {
        self.views.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.views.is_empty()
    }
}

/// What putting [`SheetCopies`] on a sheet made there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedCopies {
    /// The new viewports' indices on the sheet.
    pub views: Vec<usize>,
    pub annotations: Vec<SheetAnnotationId>,
}

impl PlacedCopies {
    pub fn is_empty(&self) -> bool {
        self.views.is_empty() && self.annotations.is_empty()
    }
}

/// [`SheetCopies`] as they would be put down on a sheet: `sheet` is that sheet with an id on every
/// viewport they need (a stand-in where it has none yet), for laying them out before they
/// are there.
#[derive(Clone, Debug)]
pub struct FittedCopies {
    pub sheet: Sheet,
    /// The copied views, by their indices in `sheet` (they come after the ones it has).
    pub views: Vec<usize>,
    pub items: Vec<SheetAnnotation>,
    /// Dimensions left out: the sheet doesn't show their view, or their geometry went.
    pub left: usize,
    /// What was grouped, by place in `views` and in `items`.
    groups: Vec<(Vec<usize>, Vec<usize>)>,
    /// What stays locked, by place in `items`.
    locked: Vec<usize>,
}

/// `a` moved whole by `by` (paper mm), as part of a group: a note with its leaders' paper
/// tips (one through a view stays on what it points at), a dimension's label (from
/// `now.label` if it hasn't been placed), or a line drawn on the paper.
pub fn moved_whole(a: &SheetAnnotation, by: DVec2, now: Now) -> SheetAnnotation {
    let mut a = crate::sheet_annotations::moved(a, by, now);
    if let SheetAnnotation::Note { leaders, .. } = &mut a {
        for l in leaders.iter_mut().filter(|l| l.port.is_none()) {
            if let Anchor::Free(p) = &mut l.leader.to {
                *p += by;
            }
        }
    }
    a
}

/// `a` with each viewport it is tied to swapped for `f` of it.
pub(crate) fn with_ports(mut a: SheetAnnotation, f: &dyn Fn(PortId) -> PortId) -> SheetAnnotation {
    match &mut a {
        SheetAnnotation::Note { leaders, .. } => {
            for port in leaders.iter_mut().filter_map(|l| l.port.as_mut()) {
                *port = f(*port);
            }
        }
        SheetAnnotation::Dimension { port, .. }
        | SheetAnnotation::Symbol {
            what: PaperSymbol::ScaleBar { port, .. },
            ..
        } => *port = f(*port),
        SheetAnnotation::Cloud(c) => c.port = c.port.map(f),
        SheetAnnotation::Line { .. }
        | SheetAnnotation::Region { .. }
        | SheetAnnotation::Symbol { .. }
        | SheetAnnotation::Table(_) => {}
    }
    a
}

/// The annotations of `sheet` that belong to its viewports `views` (indices): the dimensions
/// through them and the scale bars that read them, and the notes whose leaders all point through them (a note with no leader,
/// or with one to the paper or into another view, is the sheet's).
pub fn annotations_of_views(sheet: &Sheet, views: &[usize]) -> Vec<SheetAnnotationId> {
    let among = |port| sheet.port(port).is_some_and(|(i, _)| views.contains(&i));
    sheet
        .annotations
        .iter()
        .filter(|(_, a)| match a {
            SheetAnnotation::Note { leaders, .. } => {
                !leaders.is_empty() && leaders.iter().all(|l| l.port.is_some_and(among))
            }
            SheetAnnotation::Dimension { port, .. }
            | SheetAnnotation::Symbol {
                what: PaperSymbol::ScaleBar { port, .. },
                ..
            } => among(*port),
            SheetAnnotation::Cloud(c) => c.port.is_some_and(among),
            // (Drawn on the paper: the sheet's.)
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_) => false,
        })
        .map(|(id, _)| *id)
        .collect()
}

impl Editor {
    /// Copies of the viewports `views` (indices) and of `items` of `sheet` (`None` if neither
    /// is there). An item tied to one of those viewports is tied to its copy wherever the
    /// copies are put. Give a dimension that hasn't been placed its label where it is now, so
    /// its copy can be moved from there.
    pub fn copy_from_sheet(
        &self,
        sheet: SheetId,
        views: &[usize],
        items: impl IntoIterator<Item = SheetAnnotation>,
    ) -> Option<SheetCopies> {
        let s = self.doc.sheet(sheet)?;
        let items: Vec<SheetAnnotation> = items.into_iter().collect();
        let views: Vec<CopiedPort> = views
            .iter()
            .filter_map(|i| s.viewports.get(*i))
            .map(|p| CopiedPort(p.clone()))
            .collect();
        let mut ports: Vec<(PortId, ViewId)> = Vec::new();
        for id in items.iter().flat_map(SheetAnnotation::ports) {
            if let Some((_, p)) = s.port(id)
                && ports.iter().all(|(known, _)| *known != id)
            {
                ports.push((id, p.view));
            }
        }
        let tips = items
            .iter()
            .map(|a| match a {
                SheetAnnotation::Note { leaders, .. } => leaders
                    .iter()
                    .map(|l| self.doc.sheet_leader_tip(s, l))
                    .collect(),
                // (Its corners on the paper, for where its view isn't shown.)
                SheetAnnotation::Cloud(c) => {
                    let ring = self.doc.cloud_ring(s, c).unwrap_or_default();
                    ring.into_iter().map(Some).collect()
                }
                SheetAnnotation::Dimension { .. }
                | SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Table(_) => Vec::new(),
            })
            .collect();
        let styles = items
            .iter()
            .filter_map(|a| a.look().named)
            .filter_map(|id| Some((id, self.doc.named_style(id)?.clone())))
            .collect();
        let copies = SheetCopies {
            styles,
            groups: Vec::new(),
            locked: Vec::new(),
            from: sheet,
            views,
            items,
            ports,
            tips,
        };
        (!copies.is_empty()).then_some(copies)
    }

    /// The paper the copied views of `copies` cover where they were copied (empty with none).
    pub fn copied_frames(&self, copies: &SheetCopies) -> Bounds {
        copies
            .views
            .iter()
            .filter_map(|CopiedPort(p)| {
                let half = p.paper_size(self.doc.view(p.view)?) * 0.5;
                Some(Bounds {
                    min: p.at - half,
                    max: p.at + half,
                })
            })
            .collect()
    }

    /// `copies` as they would be on `sheet`, moved by `by` (paper mm). A copied view is placed
    /// again (one whose view is gone is left out), and what was tied through it is tied
    /// through its copy. Any other annotation stays tied through the viewport it was tied
    /// through, or on another sheet through one of the same view. A dimension with neither is
    /// left out. A note's leader that comes to another view (or had its own view left behind)
    /// points at what is there instead: geometry within `reach` (paper mm) of its tip, else
    /// that spot.
    pub fn fit_sheet_copies(
        &self,
        copies: &SheetCopies,
        sheet: SheetId,
        by: DVec2,
        reach: f64,
    ) -> Option<FittedCopies> {
        let now = self.doc.sheet(sheet)?;
        let mut with = now.clone();
        let mut map: Vec<(PortId, usize)> = Vec::new();
        let mut views = Vec::new();
        // (Which of the copied ones each is: some may be left out.)
        let mut views_from = Vec::new();
        for (k, CopiedPort(was)) in copies
            .views
            .iter()
            .enumerate()
            .filter(|(_, c)| self.doc.view(c.0.view).is_some())
        {
            views_from.push(k);
            // (All of it as it was, but for where it is and what it is named by.)
            let port = Viewport {
                at: was.at + by,
                id: None,
                number: None,
                ..was.clone()
            };
            map.extend(was.id.map(|id| (id, with.viewports.len())));
            views.push(with.viewports.len());
            with.viewports.push(port);
        }
        let s = stand_in_ports(&with);
        for (id, view) in &copies.ports {
            if map.iter().any(|(known, _)| known == id) {
                continue;
            }
            let index = now
                .viewports
                .iter()
                .position(|p| sheet == copies.from && p.id == Some(*id) && p.view == *view)
                .or_else(|| now.viewports.iter().position(|p| p.view == *view));
            map.extend(index.map(|i| (*id, i)));
        }
        let doc = &self.doc;
        let place = |p: PortId| map.iter().find(|(from, _)| *from == p).map(|(_, i)| *i);
        let leader = |l: &SheetLeader, tip: Option<DVec2>| -> Option<SheetLeader> {
            let Some(port) = l.port else {
                return Some(*l);
            };
            let tip = tip.map(|t| t + by);
            let own = place(port).filter(|_| doc.anchor_pos(&l.leader.to).is_some());
            let lands = tip.and_then(|t| port_at(doc, &s, t)).map(|(i, _)| i);
            // (Through a copied view it stays with that view, whatever lies over it.)
            if let Some(i) = own
                && (views.contains(&i) || lands.is_none_or(|at| at == i))
            {
                return Some(SheetLeader {
                    port: s.viewports.get(i).and_then(|p| p.id),
                    ..*l
                });
            }
            let to = self.sheet_spot(&s, tip?, reach, true).leader(&s);
            let mut l = *l;
            l.port = to.port;
            l.leader.to = to.leader.to;
            let room = match (l.host, to.leader.to) {
                // (A tag of a room, put on it in another view.)
                (Some(drift_core::TagHost::Room(_)), Anchor::Free(p)) if to.port.is_some() => {
                    self.room_round(p).map(drift_core::TagHost::Room)
                }
                _ => None,
            };
            (l.host, l.spot) = (room.or(to.host), None);
            Some(l)
        };
        // What followed a style that was changed since is as the style is now.
        let copied: Vec<SheetAnnotation> = copies
            .items
            .iter()
            .map(|a| {
                let mut a = a.clone();
                if let Some(id) = a.look().named
                    && let (Some(was), Some(now)) = (copies.styles.get(&id), doc.named_style(id))
                {
                    a.restyle(&|look, note| now.instead_of(was, look, note));
                }
                a
            })
            .collect();
        let fit = |a: &SheetAnnotation, tips: &Vec<Option<DVec2>>| match a {
            SheetAnnotation::Dimension { port, measure, .. } => {
                let i = place(*port)?;
                let to = s.viewports.get(i)?.id?;
                // (Its label is kept from its view, so with a copied view it has moved.)
                let by = if views.contains(&i) { DVec2::ZERO } else { by };
                measure.entities().all(|e| doc.contains(e)).then(|| {
                    let turn = s.viewports.get(i).map_or_else(Default::default, |p| p.turn);
                    let now = Now {
                        turn,
                        ..Now::default()
                    };
                    moved_whole(&with_ports(a.clone(), &|_| to), by, now)
                })
            }
            SheetAnnotation::Note { .. } => {
                // (Moved first: a leader re-attached to the paper is where it goes already.)
                let mut a = moved_whole(a, by, Now::default());
                if let SheetAnnotation::Note { leaders, .. } = &mut a {
                    *leaders = leaders
                        .iter()
                        .zip(tips)
                        .filter_map(|(l, tip)| leader(l, *tip))
                        .collect();
                }
                Some(a)
            }
            // (Its place is on the paper, so it moves as far as its view does.)
            SheetAnnotation::Symbol {
                what: PaperSymbol::ScaleBar { port, .. },
                ..
            } => {
                let to = s.viewports.get(place(*port)?)?.id?;
                Some(moved_whole(
                    &with_ports(a.clone(), &|_| to),
                    by,
                    Now::default(),
                ))
            }
            SheetAnnotation::Cloud(c) => {
                let mut c = c.clone();
                if let Some(port) = c.port {
                    match place(port).and_then(|i| Some((i, s.viewports.get(i)?))) {
                        Some((i, p)) => {
                            // (With its view copied too it is on the same of the model.)
                            if !views.contains(&i) {
                                let by = p.turn.undo(by) * doc.framed(p)?.scale;
                                c.ring.iter_mut().for_each(|q| *q += by);
                                // (Its tag is off its corner on the paper, as that view lies.)
                                let from = doc.sheet(copies.from).and_then(|s| s.port(port));
                                let was = from.map_or(p.turn, |(_, q)| q.turn);
                                c.tag = c.tag.map(|t| p.turn.apply(was.undo(t)));
                            }
                            c.port = Some(p.id?);
                        }
                        // Its view isn't there: on the paper, where it would have been.
                        None => {
                            let ring: Option<Vec<DVec2>> = tips.iter().copied().collect();
                            c.ring = ring.filter(|r| !r.is_empty())?;
                            c.ring.iter_mut().for_each(|q| *q += by);
                            c.port = None;
                        }
                    }
                } else {
                    c.ring.iter_mut().for_each(|q| *q += by);
                }
                Some(SheetAnnotation::Cloud(c))
            }
            // (One whose block has gone since is left out.)
            _ if a.block().is_some_and(|b| doc.block(b).is_none()) => None,
            SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_) => Some(moved_whole(a, by, Now::default())),
        };
        let (items_from, items): (Vec<usize>, Vec<SheetAnnotation>) = copied
            .iter()
            .zip(&copies.tips)
            .enumerate()
            .filter_map(|(k, (a, tips))| Some((k, fit(a, tips)?)))
            .unzip();
        let left = copies.items.len() - items.len();
        let now_at = |from: &[usize], was: &[usize]| -> Vec<usize> {
            was.iter()
                .filter_map(|k| from.iter().position(|f| f == k))
                .collect()
        };
        let groups = copies
            .groups
            .iter()
            .map(|(v, i)| (now_at(&views_from, v), now_at(&items_from, i)))
            .collect();
        Some(FittedCopies {
            sheet: s,
            views,
            items,
            left,
            groups,
            locked: now_at(&items_from, &copies.locked),
        })
    }

    /// Put `copies` on `sheet`, moved by `by` (paper mm; `reach` as in
    /// [`Self::fit_sheet_copies`]), as one undoable step named `label`. Returns what was made
    /// (no step if nothing was).
    pub fn add_sheet_copies(
        &mut self,
        sheet: SheetId,
        copies: &SheetCopies,
        by: DVec2,
        reach: f64,
        label: &str,
    ) -> Result<PlacedCopies, EditError> {
        let fitted = self
            .fit_sheet_copies(copies, sheet, by, reach)
            .ok_or_else(|| EditError::Invalid("the sheet is gone".into()))?;
        self.doc.begin();
        // (A copy of an issued revision's cloud is a new cloud.)
        let mut fitted = fitted;
        for a in &mut fitted.items {
            self.renew_cloud(a);
        }
        let made = self.place_fitted(sheet, &fitted);
        if made.is_empty() {
            self.doc.rollback();
            self.sync();
        } else {
            self.commit(label);
        }
        Ok(made)
    }

    /// `a`, a copy about to be put down: a cloud of a revision that has been issued is for the
    /// one that is open now, as a new cloud is, or for none.
    pub(crate) fn renew_cloud(&self, a: &mut SheetAnnotation) {
        if self.doc.cloud_locked(a).is_some()
            && let SheetAnnotation::Cloud(c) = a
        {
            c.issue = self.doc.open_issue();
        }
    }

    /// Put `fitted` on `sheet` (the sheet it was fitted to, with the viewports it had then),
    /// in the open step.
    fn place_fitted(&mut self, sheet: SheetId, fitted: &FittedCopies) -> PlacedCopies {
        let mut made = PlacedCopies::default();
        if let Some(mut s) = self.doc.sheet(sheet).cloned()
            && !fitted.views.is_empty()
        {
            // (Each gets an id and a number of its own as the sheet is put back.)
            for port in fitted
                .views
                .iter()
                .filter_map(|i| fitted.sheet.viewports.get(*i))
            {
                let mut port = port.clone();
                port.id = None;
                port.number = None;
                made.views.push(s.viewports.len());
                s.viewports.push(port);
            }
            self.doc.set_sheet(sheet, s);
        }
        let mut ids: Vec<Option<SheetAnnotationId>> = Vec::new();
        for a in &fitted.items {
            let a = self.tie_stand_ins(sheet, &fitted.sheet, a.clone());
            // (One whose geometry changed kind since it was copied is left out.)
            let id = self.doc.add_sheet_annotation(sheet, a).ok();
            made.annotations.extend(id);
            ids.push(id);
        }
        // What was grouped is, among the copies.
        if let Some(mut s) = self.doc.sheet(sheet).cloned()
            && !(fitted.groups.is_empty() && fitted.locked.is_empty())
        {
            let locked = fitted.locked.iter().filter_map(|k| *ids.get(*k)?);
            s.locked.extend(locked.map(SheetItem::Annotation));
            for (views, items) in &fitted.groups {
                let views = views
                    .iter()
                    .filter_map(|k| s.view_item(*made.views.get(*k)?));
                let items = items.iter().filter_map(|k| *ids.get(*k)?);
                let group = views.chain(items.map(SheetItem::Annotation)).collect();
                s.group(group);
            }
            self.doc.set_sheet(sheet, s);
        }
        // They keep the order they were given in (it is what they were drawn in): where the
        // sheet would draw them in another, they go on top of the rest in theirs.
        if let Some(mut s) = self.doc.sheet(sheet).cloned() {
            let order = s.drawing_order();
            let (copies, rest): (Vec<_>, Vec<_>) = order
                .into_iter()
                .partition(|id| made.annotations.contains(id));
            if copies != made.annotations {
                s.set_drawing_order(rest.into_iter().chain(made.annotations.clone()).collect());
                self.doc.set_sheet(sheet, s);
            }
        }
        made
    }

    /// Move viewport `index` of sheet `from` onto sheet `to`, `by` (paper mm) from where it
    /// was, with the annotations that belong to it (see [`annotations_of_views`]): one
    /// undoable step. A note that also points elsewhere stays, without its leaders into the
    /// view. Returns the view's index on `to`.
    pub fn move_viewport_to_sheet(
        &mut self,
        from: SheetId,
        index: usize,
        to: SheetId,
        by: DVec2,
        reach: f64,
    ) -> Option<usize> {
        let source = self.doc.sheet(from).filter(|_| from != to)?;
        // (In the order they are drawn, which they keep on the other sheet.)
        // (A locked note stays; what is on the view itself goes with it, locked or not.)
        let mut own = annotations_of_views(source, &[index]);
        own.retain(|a| {
            !matches!(
                source.annotations.get(a),
                Some(SheetAnnotation::Note { .. })
            ) || !self.doc.stays_on_sheet(source, SheetItem::Annotation(*a))
        });
        let mut ids = source.drawing_order();
        ids.retain(|id| own.contains(id));
        let items = ids
            .iter()
            .filter_map(|id| source.annotations.get(id).cloned());
        let mut copies =
            self.copy_from_sheet(from, &[index], items)?
                .grouped_as(source, &[index], &ids);
        let is_locked = |a: &SheetAnnotationId| {
            let item = SheetItem::Annotation(*a);
            source.locked.contains(&item)
        };
        copies.locked = (0..ids.len()).filter(|k| is_locked(&ids[*k])).collect();
        let fitted = self.fit_sheet_copies(&copies, to, by, reach)?;
        if fitted.views.is_empty() {
            return None;
        }
        let was = source.viewports[index].id;
        self.doc.begin();
        for id in ids {
            self.doc.remove_sheet_annotation(from, id);
        }
        if let Some(mut source) = self.doc.sheet(from).cloned() {
            source.viewports.remove(index);
            self.doc.set_sheet(from, source);
        }
        let made = self.place_fitted(to, &fitted);
        // (What names this placement goes on naming it.)
        if let (Some(was), Some(index)) = (was, made.views.first())
            && let Some(now) = self.doc.tie_viewport(to, *index)
        {
            self.doc.repoint(was, now);
        }
        self.commit("Move view to sheet");
        made.views.first().copied()
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Bounds, Constraint, Document, SheetLeader, View, Viewport};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A line in a view on two sheets, and a third sheet without it; a dimension and a note
    /// with one tied and one paper leader on the first.
    fn setup() -> (Editor, [SheetId; 3], [SheetAnnotationId; 2]) {
        let mut doc = Document::new();
        let a = doc.add_point(V(0.0, 0.0));
        let b = doc.add_point(V(1000.0, 0.0));
        doc.add_line(a, b).unwrap();
        let bounds = Bounds {
            min: V(-100.0, -100.0),
            max: V(1100.0, 100.0),
        };
        let view = doc.add_view(View::new("Plan", bounds, 10.0));
        let sheets = [true, true, false].map(|shows| {
            let mut s = Sheet::new("S");
            if shows {
                s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
            }
            doc.add_sheet(s)
        });
        let port = doc.tie_viewport(sheets[0], 0).unwrap();
        let measure = Constraint::Distance { a, b, value: 1.0 };
        let dim = SheetAnnotation::dimension(port, measure, Some(V(0.0, -8.0)));
        let mut note = SheetAnnotation::note("SEE", V(100.0, 60.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(SheetLeader::through(port, Anchor::Point(a)));
            leaders.push(SheetLeader::on_paper(V(90.0, 50.0)));
        }
        let ids = [dim, note].map(|x| doc.add_sheet_annotation(sheets[0], x).unwrap());
        (Editor::new(doc), sheets, ids)
    }

    fn copies(ed: &Editor, sheet: SheetId, ids: &[SheetAnnotationId]) -> SheetCopies {
        let items = ids
            .iter()
            .map(|id| ed.doc.sheet_annotation(sheet, *id).unwrap().clone());
        ed.copy_from_sheet(sheet, &[], items).unwrap()
    }

    fn cloud(
        ring: [DVec2; 3],
        port: Option<PortId>,
        issue: drift_core::IssueId,
    ) -> SheetAnnotation {
        SheetAnnotation::Cloud(drift_core::RevisionCloud {
            ring: ring.to_vec(),
            port,
            issue: Some(issue),
            tag: None,
            arc: 8.0,
        })
    }

    fn ring_of(a: Option<&SheetAnnotation>) -> (Vec<DVec2>, Option<PortId>) {
        match a {
            Some(SheetAnnotation::Cloud(c)) => (c.ring.clone(), c.port),
            other => panic!("a cloud: {other:?}"),
        }
    }

    const RING: [DVec2; 3] = [
        DVec2::new(100.0, 0.0),
        DVec2::new(300.0, 0.0),
        DVec2::new(200.0, 80.0),
    ];

    #[test]
    fn a_cloud_moves_on_the_paper_and_through_its_view() {
        let (mut ed, sheets, _) = setup();
        let issue = ed.doc.add_issue(drift_core::Issue::default());
        let port = ed.doc.tie_viewport(sheets[0], 0);
        let by = V(10.0, 0.0);
        let on_paper = moved_whole(&cloud(RING, None, issue), by, Now::default());
        assert_eq!(ring_of(Some(&on_paper)).0[0], V(110.0, 0.0));
        let now = Now {
            scale: Some(50.0),
            ..Now::default()
        };
        let tied = cloud(RING, port, issue);
        let through = moved_whole(&tied, by, now);
        assert_eq!(ring_of(Some(&through)).0[0], V(600.0, 0.0));
        // Its view moved: it is on the same of the model.
        let id = ed
            .doc
            .add_sheet_annotation(sheets[0], tied.clone())
            .unwrap();
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        s.viewports[0].at += by;
        ed.doc.set_sheet(sheets[0], s);
        assert_eq!(ed.doc.sheet_annotation(sheets[0], id), Some(&tied));
    }

    #[test]
    fn a_cloud_pasted_where_its_view_is_not_shown_lies_on_the_paper() {
        let (mut ed, sheets, _) = setup();
        let issue = ed.doc.add_issue(drift_core::Issue::default());
        let port = ed.doc.tie_viewport(sheets[0], 0);
        let id = ed
            .doc
            .add_sheet_annotation(sheets[0], cloud(RING, port, issue))
            .unwrap();
        let c = copies(&ed, sheets[0], &[id]);
        let put = |ed: &mut Editor, on: SheetId| {
            let by = V(5.0, 7.0);
            let made = ed.add_sheet_copies(on, &c, by, 1.0, "Paste").unwrap();
            ring_of(ed.doc.sheet_annotation(on, made.annotations[0]))
        };
        // The view's middle, model (500, 0), is at (200, 150) at 1:10.
        assert_eq!(
            put(&mut ed, sheets[2]),
            (
                vec![V(165.0, 157.0), V(185.0, 157.0), V(175.0, 165.0)],
                None
            )
        );
        // Where it is shown, through it there: 5 mm of paper is 50 of the model.
        let (ring, port) = put(&mut ed, sheets[1]);
        assert_eq!(ring[0], V(150.0, 70.0));
        assert!(port.is_some());
    }

    #[test]
    fn a_copy_of_an_issued_cloud_takes_the_open_revision() {
        let (mut ed, sheets, _) = setup();
        let issued = drift_core::Issue {
            issued: true,
            ..drift_core::Issue::default()
        };
        let old = ed.doc.add_issue(issued);
        let port = ed.doc.tie_viewport(sheets[0], 0);
        let id = ed
            .doc
            .add_sheet_annotation(sheets[0], cloud(RING, port, old))
            .unwrap();
        let c = copies(&ed, sheets[0], &[id]);
        let issue_of =
            |ed: &Editor, on: SheetId, id: SheetAnnotationId| match ed.doc.sheet_annotation(on, id)
            {
                Some(SheetAnnotation::Cloud(c)) => c.issue,
                other => panic!("a cloud: {other:?}"),
            };
        let paste = |ed: &mut Editor| {
            let made = ed.add_sheet_copies(sheets[0], &c, V(5.0, 5.0), 1.0, "Paste");
            made.unwrap().annotations[0]
        };
        let none = paste(&mut ed);
        assert_eq!(issue_of(&ed, sheets[0], none), None);
        let open = ed.doc.add_issue(drift_core::Issue::default());
        let new = paste(&mut ed);
        assert_eq!(issue_of(&ed, sheets[0], new), Some(open));
        // Moved to another sheet with its view, it is the same cloud.
        ed.move_viewport_to_sheet(sheets[0], 0, sheets[2], DVec2::ZERO, 1.0)
            .unwrap();
        let on = ed.doc.sheet(sheets[2]).unwrap();
        let theirs: Vec<_> = on
            .annotations
            .values()
            .filter_map(|a| match a {
                SheetAnnotation::Cloud(c) => Some(c.issue),
                _ => None,
            })
            .collect();
        assert!(theirs.contains(&Some(old)), "{theirs:?}");
    }

    #[test]
    fn copies_on_the_same_sheet_keep_their_ties_and_are_one_step() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        let depth = ed.history.undo_depth();
        let made = ed
            .add_sheet_copies(sheets[0], &c, V(5.0, 7.0), 1.0, "Paste")
            .unwrap()
            .annotations;
        assert_eq!(made.len(), 2);
        assert_eq!(ed.history.undo_depth(), depth + 1);
        let was = ed.doc.sheet_annotation(sheets[0], ids[0]).unwrap().clone();
        let SheetAnnotation::Dimension { port, label, .. } =
            ed.doc.sheet_annotation(sheets[0], made[0]).unwrap()
        else {
            panic!("a dimension")
        };
        assert_eq!(vec![*port], was.ports());
        assert_eq!(*label, Some(V(5.0, -1.0)));
        let SheetAnnotation::Note { at, leaders, .. } =
            ed.doc.sheet_annotation(sheets[0], made[1]).unwrap()
        else {
            panic!("a note")
        };
        assert_eq!(*at, V(105.0, 67.0));
        assert!(matches!(leaders[0].leader.to, Anchor::Point(_)));
        assert_eq!(leaders[1].leader.to, Anchor::Free(V(95.0, 57.0)));
        ed.undo();
        assert_eq!(ed.doc.sheet(sheets[0]).unwrap().annotations.len(), 2);
    }

    #[test]
    fn copies_tie_to_the_same_view_on_another_sheet() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        let made = ed
            .add_sheet_copies(sheets[1], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap()
            .annotations;
        assert_eq!(made.len(), 2);
        let s = ed.doc.sheet(sheets[1]).unwrap();
        let id = s.viewports[0].id.expect("tied now");
        assert!(id.0 < u32::MAX - 100, "a real id, not the stand-in");
        assert_eq!(s.annotations[&made[0]].ports(), vec![id]);
    }

    #[test]
    fn without_the_view_dimensions_are_left_out_and_a_tied_leader_is_the_papers() {
        let (mut ed, sheets, ids) = setup();
        let c = copies(&ed, sheets[0], &ids);
        assert_eq!(
            ed.fit_sheet_copies(&c, sheets[2], DVec2::ZERO, 1.0)
                .unwrap()
                .left,
            1
        );
        let made = ed
            .add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap()
            .annotations;
        assert_eq!(made.len(), 1);
        let SheetAnnotation::Note { leaders, .. } =
            ed.doc.sheet_annotation(sheets[2], made[0]).unwrap()
        else {
            panic!("a note")
        };
        assert_eq!(leaders.len(), 2);
        assert_eq!(leaders[0].port, None);
        assert_eq!(leaders[0].leader.to, Anchor::Free(V(150.0, 150.0)));
        // Dimensions alone: nothing made, no step.
        let depth = ed.history.undo_depth();
        let c = copies(&ed, sheets[0], &ids[..1]);
        assert!(
            ed.add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
                .unwrap()
                .is_empty()
        );
        assert_eq!(ed.history.undo_depth(), depth);
    }

    #[test]
    fn a_leader_that_comes_to_another_view_points_at_what_is_there() {
        let (mut ed, sheets, ids) = setup();
        // A second view of another line, 100 mm under the first on the same sheet.
        let a = ed.doc.add_point(V(0.0, -5000.0));
        let b = ed.doc.add_point(V(1000.0, -5000.0));
        ed.doc.add_line(a, b).unwrap();
        let bounds = Bounds {
            min: V(-100.0, -5100.0),
            max: V(1100.0, -4900.0),
        };
        let view = ed.doc.add_view(View::new("Other", bounds, 10.0));
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        s.viewports.push(Viewport::new(view, V(200.0, 50.0)));
        ed.doc.set_sheet(sheets[0], s);
        ed.sync();
        let c = copies(&ed, sheets[0], &ids[1..]);
        let put = |ed: &mut Editor, by| {
            let made = ed
                .add_sheet_copies(sheets[0], &c, by, 1.0, "Paste")
                .unwrap()
                .annotations;
            let s = ed.doc.sheet(sheets[0]).unwrap();
            let SheetAnnotation::Note { leaders, .. } = &s.annotations[&made[0]] else {
                panic!("a note")
            };
            (leaders[0], s.viewports[1].id)
        };
        // Onto the other line's end: tied to it, through its view.
        let (l, port) = put(&mut ed, V(0.0, -100.0));
        assert!(port.is_some_and(|p| p.0 < u32::MAX - 100));
        assert_eq!(l.port, port);
        assert_eq!(l.leader.to, Anchor::Point(a));
        // Clear of it: that spot of the model.
        let (l, port) = put(&mut ed, V(0.0, -95.0));
        assert_eq!(l.port, port);
        let Anchor::Free(p) = l.leader.to else {
            panic!("{l:?}")
        };
        assert!(p.distance(V(0.0, -4950.0)) < 1e-6, "{p}");
    }

    /// The first sheet's view with what belongs to it, as Copy takes a picked view.
    fn view_copies(ed: &Editor, sheet: SheetId) -> SheetCopies {
        let s = ed.doc.sheet(sheet).unwrap();
        let items = annotations_of_views(s, &[0])
            .into_iter()
            .map(|id| s.annotations[&id].clone());
        ed.copy_from_sheet(sheet, &[0], items).unwrap()
    }

    #[test]
    fn copies_of_a_view_keep_their_dimensions_tied_to_the_copy() {
        let (mut ed, sheets, ids) = setup();
        // The note has a leader on the paper, so it is the sheet's: the dimension alone
        // belongs to the view.
        let s = ed.doc.sheet(sheets[0]).unwrap();
        assert_eq!(annotations_of_views(s, &[0]), vec![ids[0]]);
        let c = view_copies(&ed, sheets[0]);
        assert_eq!((c.views(), c.annotations()), (1, 1));
        let frames = ed.copied_frames(&c);
        assert_eq!((frames.min, frames.max), (V(140.0, 140.0), V(260.0, 160.0)));
        // On a sheet that shows the view already: a second placement, and the dimension is
        // through that one, not the one that was there.
        let depth = ed.history.undo_depth();
        let before_paste = ed.doc.sheet(sheets[1]).unwrap().viewports[0].clone();
        let made = ed
            .add_sheet_copies(sheets[1], &c, V(0.0, -60.0), 1.0, "Paste")
            .unwrap();
        assert_eq!(ed.history.undo_depth(), depth + 1);
        assert_eq!((made.views.clone(), made.annotations.len()), (vec![1], 1));
        let s = ed.doc.sheet(sheets[1]).unwrap();
        assert_eq!(s.viewports.len(), 2);
        let there = s.viewports[0].id;
        assert_eq!(
            (there, s.viewports[0].number.as_deref()),
            (before_paste.id, Some("1")),
            "the one there is left alone"
        );
        let copy = &s.viewports[1];
        assert_eq!(copy.number.as_deref(), Some("2"), "the next free number");
        assert_eq!(copy.at, V(200.0, 90.0));
        let id = copy.id.expect("tied");
        assert!(id.0 < u32::MAX - 100, "a real id, not the stand-in");
        let was = ed.doc.sheet_annotation(sheets[0], ids[0]).unwrap().clone();
        assert_ne!(vec![id], was.ports());
        let SheetAnnotation::Dimension { port, label, .. } = &s.annotations[&made.annotations[0]]
        else {
            panic!("a dimension")
        };
        assert_eq!(*port, id);
        // Its label is kept from the view, which moved: not moved again.
        assert_eq!(*label, Some(V(0.0, -8.0)));
        // On a sheet without the view: the view comes too, so nothing is left out.
        let fitted = ed
            .fit_sheet_copies(&c, sheets[2], DVec2::ZERO, 1.0)
            .unwrap();
        assert_eq!((fitted.views.clone(), fitted.left), (vec![0], 0));
        let made = ed
            .add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        let s = ed.doc.sheet(sheets[2]).unwrap();
        assert_eq!(s.viewports[0].at, V(200.0, 150.0));
        assert_eq!(
            s.annotations[&made.annotations[0]].ports(),
            vec![s.viewports[0].id.unwrap()]
        );
        ed.undo();
        assert!(ed.doc.sheet(sheets[2]).unwrap().viewports.is_empty());
        // The source is as it was throughout.
        let s = ed.doc.sheet(sheets[0]).unwrap();
        assert_eq!((s.viewports.len(), s.annotations.len()), (1, 2));
    }

    #[test]
    fn a_copied_view_alone_is_placed_with_its_own_id_and_a_note_into_it_follows() {
        let (mut ed, sheets, ids) = setup();
        let c = ed.copy_from_sheet(sheets[0], &[0], []).unwrap();
        let made = ed
            .add_sheet_copies(sheets[2], &c, V(10.0, 0.0), 1.0, "Paste")
            .unwrap();
        assert_eq!((made.views.len(), made.annotations.len()), (1, 0));
        // (An id of its own, not the one it was copied with, and the first number there.)
        let from = ed.doc.sheet(sheets[0]).unwrap().viewports[0].id;
        let port = &ed.doc.sheet(sheets[2]).unwrap().viewports[0];
        assert_eq!(port.at, V(210.0, 150.0));
        assert!(port.id.is_some() && port.id != from);
        assert_eq!(port.number.as_deref(), Some("1"));
        // The note, copied with its view: its tied leader is through the copy, on the same
        // point, and its paper leader moved with it.
        let s = ed.doc.sheet(sheets[0]).unwrap();
        let c = ed
            .copy_from_sheet(sheets[0], &[0], [s.annotations[&ids[1]].clone()])
            .unwrap();
        let made = ed
            .add_sheet_copies(sheets[0], &c, V(0.0, 100.0), 1.0, "Duplicate")
            .unwrap();
        let s = ed.doc.sheet(sheets[0]).unwrap();
        let SheetAnnotation::Note { at, leaders, .. } = &s.annotations[&made.annotations[0]] else {
            panic!("a note")
        };
        assert_eq!(*at, V(100.0, 160.0));
        assert_eq!(leaders[0].port, s.viewports[1].id);
        assert_ne!(leaders[0].port, s.viewports[0].id);
        assert!(matches!(leaders[0].leader.to, Anchor::Point(_)));
        assert_eq!(leaders[1].leader.to, Anchor::Free(V(90.0, 150.0)));
    }

    #[test]
    fn a_view_moved_to_another_sheet_takes_what_belongs_to_it_in_one_step() {
        let (mut ed, sheets, ids) = setup();
        // A second note, all of whose leaders point into the view: it belongs to it.
        let port = ed.doc.sheet(sheets[0]).unwrap().viewports[0].id.unwrap();
        let a = ed
            .doc
            .sheet_annotation(sheets[0], ids[0])
            .unwrap()
            .entities()[0];
        let mut own = SheetAnnotation::note("END", V(120.0, 170.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut own {
            leaders.push(SheetLeader::through(port, Anchor::Point(a)));
        }
        let own = ed.doc.add_sheet_annotation(sheets[0], own).unwrap();
        // (How it is labelled goes with it.)
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        (s.viewports[0].title, s.viewports[0].border) = (true, true);
        let was = s.viewports[0].clone();
        ed.doc.set_sheet(sheets[0], s);
        ed.sync();
        let depth = ed.history.undo_depth();
        let index = ed.move_viewport_to_sheet(sheets[0], 0, sheets[2], V(-20.0, 5.0), 1.0);
        assert_eq!(index, Some(0));
        assert_eq!(ed.history.undo_depth(), depth + 1);
        // The old sheet keeps the note that also points at the paper, without its leader
        // into the view.
        let s = ed.doc.sheet(sheets[0]).unwrap();
        assert!(s.viewports.is_empty());
        assert_eq!(s.annotations.keys().copied().collect::<Vec<_>>(), [ids[1]]);
        let SheetAnnotation::Note { leaders, .. } = &s.annotations[&ids[1]] else {
            panic!("a note")
        };
        assert_eq!(leaders.len(), 1);
        // The new one has the view, its dimension and its note, tied through a fresh id.
        let s = ed.doc.sheet(sheets[2]).unwrap();
        let id = s.viewports[0].id.expect("tied");
        assert_ne!(id, port);
        let expected = Viewport {
            at: V(180.0, 155.0),
            id: Some(id),
            ..was
        };
        assert_eq!(
            s.viewports[0], expected,
            "all of it, but for its place and id"
        );
        assert_eq!(s.annotations.len(), 2);
        assert!(s.annotations.values().all(|a| a.ports() == vec![id]));
        assert!(s.annotations.values().any(|a| matches!(
            a,
            SheetAnnotation::Note { at, .. } if *at == V(100.0, 175.0)
        )));
        let moved = s.clone();
        ed.undo();
        let s = ed.doc.sheet(sheets[0]).unwrap();
        assert_eq!((s.viewports.len(), s.annotations.len()), (1, 3));
        assert!(s.annotations.contains_key(&own));
        assert!(ed.doc.sheet(sheets[2]).unwrap().viewports.is_empty());
        // And forward again: the same, fresh id and all.
        ed.redo();
        assert_eq!(ed.doc.sheet(sheets[2]), Some(&moved));
        assert!(ed.doc.sheet(sheets[0]).unwrap().viewports.is_empty());
        ed.undo();
        // Onto itself, or a view that isn't there: nothing, no step.
        let depth = ed.history.undo_depth();
        assert_eq!(
            ed.move_viewport_to_sheet(sheets[0], 0, sheets[0], DVec2::ZERO, 1.0),
            None
        );
        assert_eq!(
            ed.move_viewport_to_sheet(sheets[0], 7, sheets[2], DVec2::ZERO, 1.0),
            None
        );
        assert_eq!(ed.history.undo_depth(), depth);
    }

    #[test]
    fn views_copied_together_keep_their_arrangement_and_redo_brings_them_back() {
        let (mut ed, sheets, _) = setup();
        // The view a second time, 90 mm lower, with its title and border on.
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        let mut lower = Viewport::new(s.viewports[0].view, V(200.0, 60.0));
        (lower.title, lower.border) = (true, true);
        s.viewports.push(lower);
        ed.doc.set_sheet(sheets[0], s);
        ed.sync();
        let s = ed.doc.sheet(sheets[0]).unwrap();
        let items = annotations_of_views(s, &[0, 1])
            .into_iter()
            .map(|id| s.annotations[&id].clone());
        let c = ed.copy_from_sheet(sheets[0], &[0, 1], items).unwrap();
        assert_eq!((c.views(), c.annotations()), (2, 1));
        // Their frames are where they were copied, whatever they are moved by later.
        let frames = ed.copied_frames(&c);
        assert_eq!((frames.min, frames.max), (V(140.0, 50.0), V(260.0, 160.0)));
        let made = ed
            .add_sheet_copies(sheets[2], &c, V(10.0, 5.0), 1.0, "Paste")
            .unwrap();
        assert_eq!(
            (made.views.clone(), made.annotations.len()),
            (vec![0, 1], 1)
        );
        assert_eq!(ed.copied_frames(&c), frames);
        let placed = ed.doc.sheet(sheets[2]).unwrap().clone();
        let [upper, lower] = &placed.viewports[..] else {
            panic!("two views")
        };
        assert_eq!((upper.at, lower.at), (V(210.0, 155.0), V(210.0, 65.0)));
        assert_eq!((upper.title, upper.border), (false, false));
        assert_eq!((lower.title, lower.border), (true, true));
        // Each has an id of its own; the dimension is through the upper one's.
        let id = upper.id.expect("tied");
        assert!(lower.id.is_some_and(|other| other != id));
        assert_eq!(placed.annotations[&made.annotations[0]].ports(), vec![id]);
        // Undo takes all of it away, and redo brings back the same: the id and its dimension.
        ed.undo();
        let s = ed.doc.sheet(sheets[2]).unwrap();
        assert!(s.viewports.is_empty() && s.annotations.is_empty());
        ed.redo();
        assert_eq!(ed.doc.sheet(sheets[2]), Some(&placed));
    }

    #[test]
    fn a_copied_view_deleted_since_is_left_out_with_its_dimensions() {
        let (mut ed, sheets, _) = setup();
        let c = view_copies(&ed, sheets[0]);
        let view = ed.doc.sheet(sheets[0]).unwrap().viewports[0].view;
        ed.doc.begin();
        ed.doc.remove_view(view);
        ed.commit("Delete view");
        assert!(ed.copied_frames(&c).is_empty());
        let fitted = ed
            .fit_sheet_copies(&c, sheets[2], DVec2::ZERO, 1.0)
            .unwrap();
        assert!(fitted.views.is_empty() && fitted.items.is_empty());
        assert_eq!(fitted.left, 1);
        let depth = ed.history.undo_depth();
        let made = ed
            .add_sheet_copies(sheets[2], &c, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        assert!(made.is_empty());
        assert_eq!(ed.history.undo_depth(), depth);
        assert!(ed.doc.sheet(sheets[2]).unwrap().viewports.is_empty());
    }

    #[test]
    fn pasted_items_keep_their_order_among_themselves() {
        use drift_core::{FillStyle, PaperPen, PaperShape};
        let (mut ed, sheets, [_, note]) = setup();
        let square = SheetAnnotation::Region {
            shape: PaperShape::rectangle(V(0.0, 0.0), V(10.0, 10.0)),
            fill: FillStyle::solid(),
            outline: None,
        };
        let line = PaperShape::line(V(0.0, 5.0), V(10.0, 5.0));
        let line = SheetAnnotation::line(line, PaperPen::default());
        let [line, square] =
            [line, square].map(|a| ed.doc.add_sheet_annotation(sheets[0], a).unwrap());
        let kinds = |ed: &Editor, sheet: SheetId| -> Vec<&'static str> {
            let s = ed.doc.sheet(sheet).unwrap();
            let order = s.drawing_order();
            order.iter().map(|a| s.annotations[a].type_name()).collect()
        };
        // In their usual order nothing is said of it where they go.
        let usual = copies(&ed, sheets[0], &[square, line]);
        ed.add_sheet_copies(sheets[1], &usual, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        assert_eq!(kinds(&ed, sheets[1]), ["Sheet fill", "Sheet line"]);
        assert!(ed.doc.sheet(sheets[1]).unwrap().order.is_empty());
        // The square brought over the line and the note: so are their copies, over the rest.
        let turned = copies(&ed, sheets[0], &[line, note, square]);
        let depth = ed.history.undo_depth();
        ed.add_sheet_copies(sheets[1], &turned, DVec2::ZERO, 1.0, "Paste")
            .unwrap();
        assert_eq!(
            kinds(&ed, sheets[1]),
            [
                "Sheet fill",
                "Sheet line",
                "Sheet line",
                "Sheet leader note",
                "Sheet fill"
            ]
        );
        assert_eq!(ed.history.undo_depth(), depth + 1);
    }

    #[test]
    fn a_scale_bar_comes_with_a_copied_view() {
        let (mut ed, sheets, _) = setup();
        let port = ed.doc.sheet(sheets[0]).unwrap().viewports[0].id.unwrap();
        let bar = SheetAnnotation::Symbol {
            what: PaperSymbol::ScaleBar { port, length: 60.0 },
            at: V(30.0, 10.0),
            angle: 0.0,
        };
        let id = ed.doc.add_sheet_annotation(sheets[0], bar.clone()).unwrap();
        let s = ed.doc.sheet(sheets[0]).unwrap().clone();
        assert!(annotations_of_views(&s, &[0]).contains(&id));
        // With its view it reads the copy, as far from it.
        let by = V(5.0, 7.0);
        let c = ed.copy_from_sheet(sheets[0], &[0], [bar.clone()]).unwrap();
        let made = ed
            .add_sheet_copies(sheets[0], &c, by, 1.0, "Paste")
            .unwrap();
        let s = ed.doc.sheet(sheets[0]).unwrap();
        let new = &s.viewports[made.views[0]];
        assert_eq!(new.at - s.viewports[0].at, by);
        let Some(SheetAnnotation::Symbol {
            what: PaperSymbol::ScaleBar { port: on, .. },
            at,
            ..
        }) = s.annotations.get(&made.annotations[0])
        else {
            panic!("the bar's copy");
        };
        assert_eq!((Some(*on), *at), (new.id, V(30.0, 10.0) + by));
        // On a sheet without that view it is left out, and counted.
        let alone = ed.copy_from_sheet(sheets[0], &[], [bar]).unwrap();
        let fitted = ed
            .fit_sheet_copies(&alone, sheets[2], DVec2::ZERO, 1.0)
            .unwrap();
        assert_eq!((fitted.items.len(), fitted.left), (0, 1));
        // Nor is a symbol whose block has gone since it was copied.
        let block = ed.doc.add_block(drift_core::Block::default());
        let seat = SheetAnnotation::Symbol {
            what: PaperSymbol::Block { block, scale: 1.0 },
            at: V(10.0, 10.0),
            angle: 0.0,
        };
        let c = ed.copy_from_sheet(sheets[0], &[], [seat]).unwrap();
        assert!(!c.lost_block(&ed.doc));
        ed.doc.remove_block(block);
        assert!(c.lost_block(&ed.doc));
        let fitted = ed
            .fit_sheet_copies(&c, sheets[0], DVec2::ZERO, 1.0)
            .unwrap();
        assert_eq!((fitted.items.len(), fitted.left), (0, 1));
    }

    #[test]
    fn duplicating_a_view_duplicates_its_scale_bar() {
        let (mut ed, sheets, _) = setup();
        let sheet = ed.doc.sheet(sheets[0]).unwrap();
        let (port, view) = (sheet.viewports[0].id.unwrap(), sheet.viewports[0].view);
        let bar = SheetAnnotation::Symbol {
            what: PaperSymbol::ScaleBar { port, length: 60.0 },
            at: V(30.0, 10.0),
            angle: 0.0,
        };
        ed.doc.add_sheet_annotation(sheets[0], bar).unwrap();
        let from = ed.doc.sheet(sheets[0]).unwrap().viewports[0].at;
        let to = from + V(40.0, 0.0);
        ed.duplicate_view(view, Some((sheets[0], 0, to))).unwrap();
        let s = ed.doc.sheet(sheets[0]).unwrap();
        let bars: Vec<(PortId, DVec2)> = s
            .annotations
            .values()
            .filter_map(|a| match a {
                SheetAnnotation::Symbol {
                    what: PaperSymbol::ScaleBar { port, .. },
                    at,
                    ..
                } => Some((*port, *at)),
                _ => None,
            })
            .collect();
        let new = s.viewports.last().unwrap().id.unwrap();
        assert_eq!(bars, [(port, V(30.0, 10.0)), (new, V(70.0, 10.0))]);
    }

    #[test]
    fn a_block_used_as_a_symbol_is_not_purged() {
        let (mut ed, sheets, _) = setup();
        let block = ed.doc.add_block(drift_core::Block {
            name: "Seat".into(),
            ..Default::default()
        });
        assert_eq!(ed.unused_blocks(), [block]);
        let what = PaperSymbol::Block { block, scale: 1.0 };
        let symbol = SheetAnnotation::Symbol {
            what,
            at: V(10.0, 10.0),
            angle: 0.0,
        };
        let id = ed.doc.add_sheet_annotation(sheets[0], symbol).unwrap();
        assert!(ed.unused_blocks().is_empty());
        assert_eq!(ed.purge_unused_blocks(), 0);
        ed.doc.remove_sheet_annotation(sheets[0], id);
        assert_eq!(ed.unused_blocks(), [block]);
    }

    /// Copied, and its named style (#805) changed before it is pasted: it is as the style is
    /// now, but for what it has of its own.
    #[test]
    fn a_copy_pasted_after_its_style_changed_looks_as_the_style_does_now() {
        use drift_core::{ArrowStyle, StyleOverride};
        let (mut ed, sheets, [dim, _]) = setup();
        let look = |arrow| StyleOverride {
            arrow: Some(arrow),
            ..Default::default()
        };
        let style = |arrow| NamedStyle {
            name: "Sizes".into(),
            look: look(arrow),
            note: None,
        };
        let id = ed.doc.add_named_style(style(ArrowStyle::Tick)).unwrap();
        let mut a = ed.doc.sheet_annotation(sheets[0], dim).unwrap().clone();
        a.set_look(StyleOverride {
            named: Some(id),
            text_height: Some(9.0),
            ..look(ArrowStyle::Tick)
        });
        ed.doc.set_sheet_annotation(sheets[0], dim, a).unwrap();
        let held = copies(&ed, sheets[0], &[dim]);
        ed.doc.set_named_style(id, style(ArrowStyle::Open)).unwrap();
        let made = ed
            .add_sheet_copies(sheets[0], &held, V(0.0, 10.0), 2.0, "Paste")
            .unwrap();
        let got = ed.doc.sheet_annotation(sheets[0], made.annotations[0]);
        let got = got.unwrap().look();
        assert_eq!((got.named, got.arrow), (Some(id), Some(ArrowStyle::Open)));
        assert_eq!(got.text_height, Some(9.0));
    }

    /// What is grouped on the sheet is grouped among the copies, less what was left out, and
    /// none of it is locked.
    #[test]
    fn copies_are_grouped_as_what_they_were_copied_from() {
        let (mut ed, sheets, ids) = setup();
        let view = ed.doc.sheet(sheets[0]).unwrap().view_item(0).unwrap();
        let [dim, note] = ids.map(SheetItem::Annotation);
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        s.group([view, dim, note].into());
        s.locked.insert(view);
        ed.doc.set_sheet(sheets[0], s.clone());
        let all = |ed: &Editor, views: &[usize]| {
            let items = ids.map(|id| s.annotations[&id].clone());
            let c = ed.copy_from_sheet(sheets[0], views, items).unwrap();
            c.grouped_as(&s, views, &ids)
        };
        let copies = all(&ed, &[0]);
        let made = ed
            .add_sheet_copies(sheets[1], &copies, V(5.0, 5.0), 2.0, "Paste")
            .unwrap();
        let on = ed.doc.sheet(sheets[1]).unwrap();
        let mut want: BTreeSet<SheetItem> = made
            .annotations
            .iter()
            .copied()
            .map(SheetItem::Annotation)
            .collect();
        want.insert(on.view_item(made.views[0]).unwrap());
        assert_eq!((want.len(), &on.groups), (3, &vec![want]));
        assert!(on.locked.is_empty());
        // Without the view, the dimension has nowhere to go on the third sheet: one is left.
        let copies = all(&ed, &[]);
        let made = ed
            .add_sheet_copies(sheets[2], &copies, V(5.0, 5.0), 2.0, "Paste")
            .unwrap();
        assert_eq!(made.annotations.len(), 1);
        assert!(ed.doc.sheet(sheets[2]).unwrap().groups.is_empty());
    }

    /// A view moved to another sheet leaves a locked note where it is; a locked dimension
    /// through the view goes with it, and is locked there.
    #[test]
    fn a_moved_view_leaves_a_locked_note_and_takes_its_dimensions_lock() {
        let (mut ed, sheets, [dim, note]) = setup();
        let mut s = ed.doc.sheet(sheets[0]).unwrap().clone();
        if let Some(SheetAnnotation::Note { leaders, .. }) = s.annotations.get_mut(&note) {
            leaders.truncate(1);
        }
        s.locked = [dim, note].map(SheetItem::Annotation).into();
        ed.doc.set_sheet(sheets[0], s);
        ed.move_viewport_to_sheet(sheets[0], 0, sheets[2], DVec2::ZERO, 2.0)
            .unwrap();
        let from = ed.doc.sheet(sheets[0]).unwrap();
        assert_eq!(from.annotations.keys().collect::<Vec<_>>(), [&note]);
        assert_eq!(from.locked, [SheetItem::Annotation(note)].into());
        let to = ed.doc.sheet(sheets[2]).unwrap();
        let there: BTreeSet<SheetItem> = to
            .annotations
            .keys()
            .copied()
            .map(SheetItem::Annotation)
            .collect();
        assert_eq!((there.len(), &to.locked), (1, &there));
    }

    #[test]
    fn moving_a_view_to_another_sheet_keeps_the_marks_that_name_it() {
        let (mut ed, sheets, _) = setup();
        let view = ed.doc.views().next().unwrap().0;
        let port = ed.doc.sheet(sheets[0]).unwrap().viewports[0].id;
        let mark = drift_core::Annotation::Section {
            a: V(0.0, 0.0),
            b: V(100.0, 0.0),
            via: Vec::new(),
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: Some(view),
            set: drift_core::MarkSet {
                port,
                ..Default::default()
            },
        };
        let mark = ed.doc.add_annotation(mark).unwrap();
        let mut note = SheetAnnotation::note("{view_sheet}", V(300.0, 60.0));
        if let SheetAnnotation::Note { reads, .. } = &mut note {
            *reads = Some(drift_core::ViewRef { view, port });
        }
        let note = ed.doc.add_sheet_annotation(sheets[1], note).unwrap();
        ed.sync();
        let depth = ed.history.undo_depth();
        ed.move_viewport_to_sheet(sheets[0], 0, sheets[2], DVec2::ZERO, 1.0);
        assert_eq!(ed.history.undo_depth(), depth + 1);
        let now = ed.doc.sheet(sheets[2]).unwrap().viewports[0].id;
        assert!(now.is_some() && now != port);
        let named = |ed: &Editor| {
            let link = ed.doc.annotation(mark).unwrap().links()[0].1;
            match ed.doc.sheet_annotation(sheets[1], note) {
                Some(SheetAnnotation::Note { reads, .. }) => [link, reads.unwrap().port],
                _ => panic!("the note"),
            }
        };
        assert_eq!(named(&ed), [now; 2]);
        ed.undo();
        assert_eq!(named(&ed), [port; 2]);
    }
}
