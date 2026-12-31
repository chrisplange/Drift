//! Duplicating a view with what it shows (#422): the model geometry inside its crop, with the
//! relations, dimensions, fills, text, block copies and notes that come with it, copied beside
//! everything else in the model, and a new view of the copy. Placed on a sheet, the copy goes
//! on the same sheet with copies of the sheet's own notes and dimensions through it. All of it
//! is one undo step.
//!
//! Also a second view of the same part of the model ([`Editor::copy_view`]): nothing in the
//! model is copied, only the view and, if asked, what is drawn in it alone.

use std::collections::BTreeSet;

use drift_core::{
    Anchor, Bounds, DVec2, EntityId, PortId, SheetAnnotation, SheetId, TagHost, ViewId, Viewport,
};

use crate::clipboard::{Copied, Picked};
use crate::editor::Editor;

/// What [`Editor::duplicate_view`] made.
pub struct DuplicatedView {
    /// The new view, of the copy.
    pub view: ViewId,
    /// Its place among the sheet's viewports, if it was placed on one.
    pub index: Option<usize>,
    /// How far the copy is from the original (world mm).
    pub offset: DVec2,
    /// The copies of the geometry and annotations.
    pub copied: Copied,
}

/// What [`Editor::copy_view`] made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopiedView {
    /// The new view, of the same part of the model.
    pub view: ViewId,
    /// Its place among the sheet's viewports, if it was placed on one.
    pub index: Option<usize>,
}

/// The gap left between the copy and the rest of the model, as a share of the crop's width.
const GAP: f64 = 0.25;

/// `name copy`, or `name copy 2`, `name copy 3`… if a view has that name already.
fn copy_name<'a>(title: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: BTreeSet<&str> = taken.map(str::trim).collect();
    let first = format!("{title} copy");
    if !taken.contains(first.as_str()) {
        return first;
    }
    // `taken` is finite, so one of the numbers is free and the loop ends.
    let mut n = 2;
    loop {
        let candidate = format!("{first} {n}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

impl Editor {
    /// What view `id` shows: the curves and standalone points that touch its crop, and the
    /// text, block copies and notes inside it (a callout too if its geometry is all picked).
    /// `None` if there is no such view.
    pub fn view_contents(&self, id: ViewId) -> Option<Picked> {
        Some(self.contents_of(self.doc.view(id)?.crop()))
    }

    /// [`Self::view_contents`] of a view with this crop.
    fn contents_of(&self, crop: Bounds) -> Picked {
        let inside = |p: DVec2| {
            p.x >= crop.min.x && p.x <= crop.max.x && p.y >= crop.min.y && p.y <= crop.max.y
        };
        let curves = self.index.select_in_rect(&crop, true);
        let mut covered: BTreeSet<EntityId> = BTreeSet::new();
        for &c in &curves {
            covered.insert(c);
            if let Some(e) = self.doc.get(c) {
                covered.extend(e.kind.points());
            }
        }
        let instances = self
            .doc
            .instances()
            .filter(|(_, i)| inside(i.at))
            .map(|(id, _)| id)
            .collect();
        let texts = self
            .doc
            .texts()
            .filter(|(_, t)| inside(t.at))
            .map(|(id, _)| id)
            .collect();
        let annotations = self
            .doc
            .annotations()
            .filter(|(_, a)| {
                let on = a.entities();
                crate::labels::label_world(&self.doc, a).is_some_and(inside)
                    || (!on.is_empty() && on.iter().all(|e| covered.contains(e)))
            })
            .map(|(id, _)| id)
            .collect();
        Picked {
            curves,
            instances,
            texts,
            fills: BTreeSet::new(),
            annotations,
        }
    }

    /// View `id` to be copied: as it is placed at `on` (a sheet and a viewport's index), in
    /// its own crop and scale there, if it is; the copy is a view with them.
    fn view_to_copy(
        &self,
        id: ViewId,
        on: Option<(SheetId, usize, DVec2)>,
    ) -> Option<drift_core::View> {
        let port = on
            .and_then(|(sheet, index, _)| self.doc.sheet(sheet)?.viewports.get(index))
            .filter(|p| p.view == id);
        match port {
            Some(p) => {
                let mut view = self.doc.framed(p)?.into_owned();
                // (With switches of the placement's own, it can't follow a template that sets
                // them otherwise and look as this does.)
                if self.doc.template_of(id).is_some_and(|t| !t.fits(&view)) {
                    view.template = None;
                }
                Some(view)
            }
            None => self.doc.view(id).cloned(),
        }
    }

    /// The extent of everything in the model: geometry, text, block copies, note labels and
    /// every view's crop (a copy placed past it overlaps nothing, and no view shows it).
    fn model_extent(&self) -> Bounds {
        let mut b: Bounds = self
            .doc
            .iter()
            .filter_map(|(id, _)| self.doc.shape(id))
            .map(|s| s.bounds())
            .filter(|b| b.min.is_finite() && b.max.is_finite())
            .collect();
        for (_, i) in self.doc.instances() {
            b.include(i.at);
        }
        for (_, t) in self.doc.texts() {
            b.include(t.at);
        }
        for (_, a) in self.doc.annotations() {
            if let Some(p) = crate::labels::label_world(&self.doc, a) {
                b.include(p);
            }
        }
        for (_, v) in self.doc.views() {
            b = b.union(v.crop());
        }
        // (And what placements with a crop of their own show.)
        for port in self.doc.sheets().flat_map(|(_, s)| &s.viewports) {
            if let Some(v) = self.doc.framed(port) {
                b = b.union(v.crop());
            }
        }
        b
    }

    /// Duplicate view `id` with what it shows, as one undo step ("Duplicate with contents"):
    /// the
    /// geometry, text, block copies and notes in its crop (see [`Self::view_contents`]) are
    /// copied to the right of everything in the model, level with the original, and a new
    /// view with the original's settings frames the copy. With `on` (a sheet, the index of
    /// the original's viewport on it, and a spot on the paper), the new view is placed there
    /// too, looking as the original does, and the sheet's notes and dimensions tied only to
    /// the original viewport are copied onto it, tied to the copied geometry. Returns `None`
    /// (and changes nothing) if there is no such view, or if the copy can't be solved (its
    /// relations add conflicts; the edit is rolled back and the editor's notice says why).
    pub fn duplicate_view(
        &mut self,
        id: ViewId,
        on: Option<(SheetId, usize, DVec2)>,
    ) -> Option<DuplicatedView> {
        let original = self.view_to_copy(id, on)?;
        let crop = original.crop();
        let picked = self.contents_of(crop);
        let extent = self.model_extent();
        // The copy's left edge (the crop's, or the geometry's that sticks out further) goes a
        // gap past the right of everything.
        let left = picked
            .curves
            .iter()
            .filter_map(|c| self.doc.shape(*c))
            .map(|s| s.bounds().min.x)
            .filter(|x| x.is_finite())
            .fold(crop.min.x, f64::min);
        let gap = crop.size().x.max(1.0) * GAP;
        let offset = DVec2::new(extent.max.x + gap - left, 0.0);
        let source = self.doc.clone();
        self.doc.begin();
        let copied = crate::clipboard::copy_into(&source, &mut self.doc, &picked, offset, true);
        let mut view = original.clone();
        view.center += offset;
        // (What it hides, or has look its own way, is of the copies now.)
        view.hidden_things = original
            .hidden_things
            .iter()
            .flat_map(|t| copied.things_of(&source, *t))
            .collect();
        view.thing_looks = original
            .thing_looks
            .iter()
            .flat_map(|(t, look)| {
                copied
                    .things_of(&source, *t)
                    .into_iter()
                    .map(|t| (t, *look))
            })
            .collect();
        // (What a detail's copy shows is not in the view it was called out from.)
        if let Some(d) = &mut view.detail {
            d.parent = None;
        }
        view.name = copy_name(
            original.title(),
            self.doc.views().map(|(_, v)| v.name.as_str()),
        );
        let new = self.doc.add_view(view);
        let index = on.and_then(|(sheet, index, at)| {
            self.place_duplicate(sheet, index, at, new, offset, &copied)
        });
        if !self.commit("Duplicate with contents") {
            return None;
        }
        Some(DuplicatedView {
            view: new,
            index,
            offset,
            copied,
        })
    }

    /// A second view of what view `id` shows, as one undo step ("Duplicate view"): the same
    /// crop, scale, layers and switches under a new name, with nothing in the model copied.
    /// With `detailing`, the dimensions and notes drawn in the original alone are drawn in
    /// the copy too. With `on` (a sheet, the index of the original's viewport on it, and a
    /// spot on the paper), the new view is placed there, looking as the original does, and
    /// with `detailing` the sheet's dimensions through the original viewport, and its notes
    /// that point only into it, are copied onto the new one (they stay on the same
    /// geometry). Returns `None`, changing nothing, if there is no such view (or if the step
    /// can't be solved: it is rolled back, and the editor's notice says why).
    pub fn copy_view(
        &mut self,
        id: ViewId,
        detailing: bool,
        on: Option<(SheetId, usize, DVec2)>,
    ) -> Option<CopiedView> {
        let original = self.view_to_copy(id, on)?;
        let mut view = original.clone();
        // (A detail's outline and letter in the view it was called out from stay the
        // original's: the copy is a view of its own.)
        if let Some(d) = &mut view.detail {
            d.parent = None;
        }
        view.name = copy_name(
            original.title(),
            self.doc.views().map(|(_, v)| v.name.as_str()),
        );
        self.doc.begin();
        let new = self.doc.add_view(view);
        if detailing {
            let only: Vec<(drift_core::AnnotationRef, BTreeSet<ViewId>)> = self
                .doc
                .only_in_settings()
                .filter(|(_, views)| views.contains(&id))
                .map(|(r, views)| (r, views.clone()))
                .collect();
            for (r, mut views) in only {
                views.insert(new);
                self.doc.set_only_in(r, views);
            }
        }
        let index = on
            .and_then(|(sheet, index, at)| self.place_view_copy(sheet, index, at, new, detailing));
        if !self.commit("Duplicate view") {
            return None;
        }
        Some(CopiedView { view: new, index })
    }

    /// Place view `new`, of the same part of the model as the view of `sheet`'s viewport
    /// `index`, at `at`, looking as that viewport does; with `detailing`, with copies of the
    /// sheet annotations that belong to that viewport (see
    /// [`annotations_of_views`](crate::sheet_copies::annotations_of_views)), moved as far
    /// as the frame is. Returns the new viewport's index.
    fn place_view_copy(
        &mut self,
        sheet: SheetId,
        index: usize,
        at: DVec2,
        new: ViewId,
        detailing: bool,
    ) -> Option<usize> {
        let mut s = self.doc.sheet(sheet)?.clone();
        let (from, placed) = viewport_like(&mut s, index, new, at)?;
        let theirs: Vec<SheetAnnotation> = if detailing {
            crate::sheet_copies::annotations_of_views(&s, &[index])
                .iter()
                .filter_map(|a| s.annotations.get(a).cloned())
                .collect()
        } else {
            Vec::new()
        };
        self.doc.set_sheet(sheet, s);
        let Some(old) = from.id.filter(|_| !theirs.is_empty()) else {
            return Some(placed);
        };
        let port = self.doc.tie_viewport(sheet, placed)?;
        for a in theirs {
            let now = crate::sheet_annotations::Now::default();
            let mut a = crate::sheet_copies::moved_whole(&a, at - from.at, now);
            self.renew_cloud(&mut a);
            let mut a = crate::sheet_copies::with_ports(a, &|p| if p == old { port } else { p });
            read_copy(&mut a, from.view, new, port);
            let _ = self.doc.add_sheet_annotation(sheet, a);
        }
        Some(placed)
    }

    /// Place view `new` on `sheet` at `at`, looking as the viewport at `index` does, with
    /// copies of the sheet annotations tied only to that viewport (geometry through
    /// `copied`, model points moved by `offset`). Returns the new viewport's index.
    fn place_duplicate(
        &mut self,
        sheet: SheetId,
        index: usize,
        at: DVec2,
        new: ViewId,
        offset: DVec2,
        copied: &Copied,
    ) -> Option<usize> {
        let mut s = self.doc.sheet(sheet)?.clone();
        let (from, placed) = viewport_like(&mut s, index, new, at)?;
        // What is tied to the original viewport, and to it alone.
        let tied: Vec<SheetAnnotation> = from
            .id
            .map(|old| {
                s.annotations
                    .values()
                    .filter(|a| {
                        let ports = a.ports();
                        !ports.is_empty() && ports.iter().all(|p| *p == old)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        self.doc.set_sheet(sheet, s);
        if tied.is_empty() {
            return Some(placed);
        }
        let port = self.doc.tie_viewport(sheet, placed)?;
        let paper = at - from.at;
        let map = |e: EntityId| copied.entities.get(&e).copied();
        for mut a in tied {
            read_copy(&mut a, from.view, new, port);
            let mut tagged = false;
            let kept = match &mut a {
                SheetAnnotation::Note { at, leaders, .. } => {
                    *at += paper;
                    let had = leaders.iter().any(|l| l.host.is_some());
                    leaders.retain_mut(|l| {
                        if l.port.is_none() {
                            // A leader to the paper moves with the note.
                            if let Anchor::Free(p) = &mut l.leader.to {
                                *p += paper;
                            }
                            return true;
                        }
                        l.port = Some(port);
                        // (What geometry belongs to is found again when this is committed.)
                        if let (Some(h), Anchor::Free(at)) = (l.host, l.leader.to) {
                            let now = match h {
                                TagHost::Copy(i) => {
                                    copied.copies.get(&i).map(|i| TagHost::Copy(*i))
                                }
                                TagHost::Fill(f) => {
                                    // (Its spot is by the copy's seed.)
                                    l.spot = l.spot.map(|p| p + offset);
                                    copied.fills_of.get(&f).map(|f| TagHost::Fill(*f))
                                }
                                TagHost::Opening(_) => {
                                    self.opening_at(at + offset).map(TagHost::Opening)
                                }
                                // (Rooms aren't copied with a view.)
                                TagHost::Wall(_) | TagHost::Room(_) => None,
                            };
                            // (Nothing to read there: it goes, and a tag with it.)
                            let Some(now) = now else {
                                return false;
                            };
                            l.host = Some(now);
                        } else {
                            (l.host, l.spot) = (None, None);
                        }
                        match &mut l.leader.to {
                            Anchor::Free(p) => {
                                *p += offset;
                                true
                            }
                            Anchor::Point(e) | Anchor::Curve { curve: e, .. } => match map(*e) {
                                Some(c) => {
                                    *e = c;
                                    true
                                }
                                None => false,
                            },
                        }
                    });
                    tagged = had && leaders.iter().all(|l| l.port.is_none());
                    true
                }
                SheetAnnotation::Dimension {
                    port: p, measure, ..
                } => {
                    *p = port;
                    // (On a block copy's geometry: the same on its copy.)
                    let ends: Vec<(EntityId, Option<EntityId>)> = measure
                        .entities()
                        .map(|e| {
                            let Some(of) = self.doc.block_ref_of(e) else {
                                return (e, map(e));
                            };
                            let to = copied.copies.get(&of.copy).copied();
                            let to = to.and_then(|copy| {
                                self.doc.block_ref(drift_core::BlockRef { copy, ..of })
                            });
                            (e, to)
                        })
                        .collect();
                    if ends.iter().all(|(_, to)| to.is_some()) {
                        *measure = measure.map_entities(|e| {
                            let to = ends.iter().find(|(x, _)| *x == e);
                            to.and_then(|(_, to)| *to).unwrap_or(e)
                        });
                        true
                    } else {
                        false
                    }
                }
                SheetAnnotation::Symbol {
                    what: drift_core::PaperSymbol::ScaleBar { port: p, .. },
                    at,
                    ..
                } => {
                    *p = port;
                    *at += paper;
                    true
                }
                SheetAnnotation::Cloud(c) => {
                    c.port = Some(port);
                    c.ring.iter_mut().for_each(|p| *p += offset);
                    true
                }
                // (A line on the paper is tied to no view, so it is never among these.)
                SheetAnnotation::Line { .. }
                | SheetAnnotation::Region { .. }
                | SheetAnnotation::Symbol { .. }
                | SheetAnnotation::Table(_) => false,
            };
            if kept && !(tagged && a.is_spent_tag()) {
                self.renew_cloud(&mut a);
                let _ = self.doc.add_sheet_annotation(sheet, a);
            }
        }
        Some(placed)
    }
}

/// Add to sheet `s` a viewport of view `new` at `at`, looking (title, border, plot
/// style) as its viewport `index` does. Returns that viewport as it was, and the new one's index.
fn viewport_like(
    s: &mut drift_core::Sheet,
    index: usize,
    new: ViewId,
    at: DVec2,
) -> Option<(Viewport, usize)> {
    let from = s.viewports.get(index)?.clone();
    let mut port = Viewport::new(new, at);
    port.title = from.title;
    port.border = from.border;
    port.caption.clone_from(&from.caption);
    (port.colours, port.halftone, port.clear) = (from.colours, from.halftone, from.clear);
    port.turn = from.turn;
    s.viewports.push(port);
    Some((from, s.viewports.len() - 1))
}

/// Note `a`, copied with view `old`, reads the copy `new` placed at `port` where it named the
/// view.
fn read_copy(a: &mut SheetAnnotation, old: ViewId, new: ViewId, port: PortId) {
    if let SheetAnnotation::Note { reads, .. } = a
        && reads.is_some_and(|r| r.view == old)
    {
        *reads = Some(drift_core::ViewRef {
            view: new,
            port: Some(port),
        });
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Annotation, Constraint, Document, Leader, Sheet, SheetLeader, View};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A 1000 × 500 rectangle with a width dimension and a note, a 1:10 view framing it
    /// placed on a sheet at (200, 150) with a sheet dimension and a sheet leader note through
    /// it, and a line far off to the right, outside the view.
    struct Plan {
        ed: Editor,
        lines: Vec<EntityId>,
        view: ViewId,
        sheet: SheetId,
    }

    fn plan() -> Plan {
        let mut doc = Document::new();
        doc.begin();
        let points: Vec<EntityId> = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0), (0.0, 500.0)]
            .into_iter()
            .map(|(x, y)| doc.add_point(V(x, y)))
            .collect();
        let lines: Vec<EntityId> = (0..4)
            .map(|i| doc.add_line(points[i], points[(i + 1) % 4]).unwrap())
            .collect();
        doc.add_constraint(Constraint::Distance {
            a: points[0],
            b: points[1],
            value: 1000.0,
        })
        .unwrap();
        doc.add_annotation(Annotation::Note {
            text: "Room".into(),
            at: V(500.0, 250.0),
            leaders: vec![],
            style: Default::default(),
        })
        .unwrap();
        let far_a = doc.add_point(V(5000.0, 0.0));
        let far_b = doc.add_point(V(5200.0, 0.0));
        doc.add_line(far_a, far_b).unwrap();
        let view = doc.add_view(View::new(
            "Plan",
            Bounds {
                min: V(-250.0, -250.0),
                max: V(1250.0, 750.0),
            },
            10.0,
        ));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let sheet = doc.add_sheet(s);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        doc.add_sheet_annotation(
            sheet,
            SheetAnnotation::dimension(
                port,
                Constraint::Distance {
                    a: points[1],
                    b: points[2],
                    value: 0.0,
                },
                None,
            ),
        )
        .unwrap();
        doc.add_sheet_annotation(
            sheet,
            SheetAnnotation::Note {
                reads: None,
                keynote: None,
                text: "Wall".into(),
                at: V(150.0, 220.0),
                leaders: vec![SheetLeader {
                    leader: Leader::to(Anchor::Curve {
                        curve: lines[0],
                        t: 0.5,
                    }),
                    port: Some(port),
                    host: None,
                    spot: None,
                }],
                style: Default::default(),
                look: Default::default(),
            },
        )
        .unwrap();
        // A note of the sheet's own, tied to nothing: it stays alone.
        doc.add_sheet_annotation(sheet, SheetAnnotation::note("General", V(20.0, 20.0)))
            .unwrap();
        let _ = doc.commit("Plan");
        Plan {
            ed: Editor::new(doc),
            lines,
            view,
            sheet,
        }
    }

    #[test]
    fn duplicate_view_copies_its_geometry_annotations_and_view_in_one_step() {
        let mut p = plan();
        let curves = p.ed.doc.iter().count();
        let constraints = p.ed.doc.constraints().count();
        let notes = p.ed.doc.annotations().count();
        let views = p.ed.doc.views().count();
        let made = p.ed.duplicate_view(p.view, None).unwrap();
        // The rectangle (4 points, 4 lines) is copied; the far line isn't (outside the crop).
        assert_eq!(p.ed.doc.iter().count(), curves + 8);
        assert!(p.lines.iter().all(|l| made.copied.entities.contains_key(l)));
        assert_eq!(p.ed.doc.constraints().count(), constraints + 1);
        assert_eq!(p.ed.doc.annotations().count(), notes + 1);
        assert_eq!(p.ed.doc.views().count(), views + 1);
        // The copy sits right of everything (the far line ends at x = 5200), level with the
        // original, and the new view frames it as the original frames the original.
        assert_eq!(made.offset.y, 0.0);
        let copy = p.ed.doc.shape(made.copied.entities[&p.lines[0]]).unwrap();
        assert!(copy.bounds().min.x > 5200.0);
        let new = p.ed.doc.view(made.view).unwrap().clone();
        let old = p.ed.doc.view(p.view).unwrap().clone();
        assert_eq!(new.name, "Plan copy");
        assert_eq!(new.scale, old.scale);
        assert_eq!(new.size, old.size);
        assert_eq!(new.center, old.center + made.offset);
        assert!(made.index.is_none());
        // One undo takes all of it back.
        assert!(p.ed.undo());
        assert_eq!(p.ed.doc.iter().count(), curves);
        assert_eq!(p.ed.doc.constraints().count(), constraints);
        assert_eq!(p.ed.doc.annotations().count(), notes);
        assert_eq!(p.ed.doc.views().count(), views);
    }

    #[test]
    fn duplicate_view_on_a_sheet_brings_the_sheets_own_notes_and_dimensions() {
        let mut p = plan();
        let before = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let made =
            p.ed.duplicate_view(p.view, Some((p.sheet, 0, V(320.0, 150.0))))
                .unwrap();
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        assert_eq!(made.index, Some(1));
        assert_eq!(sheet.viewports.len(), 2);
        let port = sheet.viewports[1].clone();
        assert_eq!(port.view, made.view);
        assert_eq!(port.at, V(320.0, 150.0));
        let new_port = port.id.expect("tied to its annotations");
        assert_ne!(Some(new_port), sheet.viewports[0].id);
        // The dimension and the leader note come along, through the new viewport and onto
        // the copied geometry; the untied note doesn't.
        assert_eq!(sheet.annotations.len(), before.annotations.len() + 2);
        let copies: Vec<&SheetAnnotation> = sheet
            .annotations
            .values()
            .filter(|a| a.ports() == vec![new_port])
            .collect();
        assert_eq!(copies.len(), 2);
        for a in copies {
            for e in a.entities() {
                assert!(made.copied.entities.values().any(|c| *c == e));
            }
            if let SheetAnnotation::Note { at, .. } = a {
                assert_eq!(*at, V(270.0, 220.0));
            }
        }
        // Still one undo step.
        assert!(p.ed.undo());
        assert_eq!(p.ed.doc.sheet(p.sheet).unwrap(), &before);
        assert_eq!(p.ed.doc.views().count(), 1);
    }

    #[test]
    fn copies_are_named_apart() {
        let mut p = plan();
        let a = p.ed.duplicate_view(p.view, None).unwrap().view;
        let b = p.ed.duplicate_view(p.view, None).unwrap().view;
        assert_eq!(p.ed.doc.view(a).unwrap().name, "Plan copy");
        assert_eq!(p.ed.doc.view(b).unwrap().name, "Plan copy 2");
        // The second copy is past the first: no view shows another's copy.
        let (ca, cb) = (
            p.ed.doc.view(a).unwrap().crop(),
            p.ed.doc.view(b).unwrap().crop(),
        );
        assert!(!ca.intersects(&cb));
        assert!(p.ed.duplicate_view(ViewId(9999), None).is_none());
    }

    #[test]
    fn copy_view_is_a_second_view_of_the_same_region_and_copies_nothing_in_the_model() {
        let mut p = plan();
        let curves = p.ed.doc.iter().count();
        let before = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let old = p.ed.doc.view(p.view).unwrap().clone();
        let depth = p.ed.history.undo_depth();
        let made = p.ed.copy_view(p.view, false, None).unwrap();
        assert_eq!(made.index, None);
        let new = p.ed.doc.view(made.view).unwrap().clone();
        assert_eq!(new.name, "Plan copy");
        assert_eq!(
            drift_core::View {
                name: old.name.clone(),
                ..new
            },
            old,
            "the same but for its name"
        );
        assert_eq!(p.ed.doc.iter().count(), curves, "no geometry copied");
        assert_eq!(p.ed.doc.sheet(p.sheet).unwrap(), &before);
        assert_eq!(p.ed.history.undo_depth(), depth + 1);
        assert!(p.ed.undo());
        assert_eq!(p.ed.doc.views().count(), 1);
        assert!(p.ed.copy_view(ViewId(9999), true, None).is_none());
        assert_eq!(
            p.ed.history.undo_depth(),
            depth,
            "no step for a view that is gone"
        );
    }

    #[test]
    fn copy_view_with_detailing_takes_what_is_drawn_in_it_alone_and_its_sheet_annotations() {
        let mut p = plan();
        let (width, _) = p.ed.doc.constraints().next().unwrap();
        let r = drift_core::AnnotationRef::Dimension(width);
        p.ed.doc.begin();
        p.ed.doc.set_only_in(r, BTreeSet::from([p.view]));
        p.ed.commit("Only in the plan");
        let before = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let depth = p.ed.history.undo_depth();

        // Without detailing, placed: the view alone, looking as the original does.
        let plain =
            p.ed.copy_view(p.view, false, Some((p.sheet, 0, V(320.0, 150.0))))
                .unwrap();
        assert_eq!(plain.index, Some(1));
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        assert_eq!(sheet.annotations.len(), before.annotations.len());
        assert_eq!(sheet.viewports[1].at, V(320.0, 150.0));
        assert_ne!(sheet.viewports[1].id, sheet.viewports[0].id);
        assert_eq!(sheet.view_numbers(), ["1", "2"]);
        assert!(!p.ed.doc.in_view(r, plain.view));
        assert!(p.ed.undo());

        let made =
            p.ed.copy_view(p.view, true, Some((p.sheet, 0, V(320.0, 150.0))))
                .unwrap();
        assert_eq!(p.ed.history.undo_depth(), depth + 1, "one step");
        assert!(p.ed.doc.in_view(r, made.view) && p.ed.doc.in_view(r, p.view));
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let new_port = sheet.viewports[1].id.expect("tied to its annotations");
        // The dimension and the leader note come along, through the new viewport and on the
        // same geometry; the untied note doesn't.
        assert_eq!(sheet.annotations.len(), before.annotations.len() + 2);
        let old_port = sheet.viewports[0].id.unwrap();
        let through = |port| -> Vec<&SheetAnnotation> {
            sheet
                .annotations
                .values()
                .filter(|a| a.ports() == vec![port])
                .collect()
        };
        let (was, now) = (through(old_port), through(new_port));
        assert_eq!((was.len(), now.len()), (2, 2));
        for (a, b) in was.iter().zip(&now) {
            assert_eq!(a.entities(), b.entities());
            if let (SheetAnnotation::Note { at: a, .. }, SheetAnnotation::Note { at: b, .. }) =
                (a, b)
            {
                assert_eq!(*b, *a + V(120.0, 0.0), "moved as far as the frame");
            }
        }
        assert!(p.ed.undo());
        assert_eq!(p.ed.doc.sheet(p.sheet).unwrap(), &before);
        assert_eq!(
            p.ed.doc.only_in(r),
            Some(&BTreeSet::from([p.view])),
            "and what was drawn in it alone is again"
        );
    }

    #[test]
    fn a_copy_that_cannot_be_solved_is_not_made() {
        // The rectangle's bottom also told to be 600 long: the drawing already conflicts,
        // and the copy's relations would conflict the same way, so the edit is undone.
        let Plan {
            ed, view, sheet, ..
        } = plan();
        let mut doc = ed.doc;
        let (a, b) = doc
            .constraints()
            .find_map(|(_, c)| match *c {
                Constraint::Distance { a, b, .. } => Some((a, b)),
                _ => None,
            })
            .unwrap();
        doc.begin();
        doc.add_constraint(Constraint::Distance { a, b, value: 600.0 })
            .unwrap();
        let _ = doc.commit("Conflict");
        let mut ed = Editor::new(doc);
        let before = ed.doc.clone();
        assert!(
            ed.duplicate_view(view, Some((sheet, 0, V(320.0, 150.0))))
                .is_none()
        );
        assert_eq!(ed.doc.views().count(), before.views().count());
        assert_eq!(ed.doc.iter().count(), before.iter().count());
        assert_eq!(ed.doc.constraints().count(), before.constraints().count());
        assert_eq!(ed.doc.sheet(sheet), before.sheet(sheet));
    }

    /// A placement with a crop and switches of its own, copied: the copy looks as it does, and
    /// follows the view's template only if it has all that sets.
    #[test]
    fn a_copy_of_a_placement_with_its_own_switches_keeps_them() {
        let mut p = plan();
        let template = drift_core::ViewTemplate {
            name: "Quiet".into(),
            notes: Some(false),
            ..Default::default()
        };
        let id = p.ed.doc.add_view_template(template).unwrap();
        let mut v = p.ed.doc.view(p.view).unwrap().clone();
        v.template = Some(id);
        p.ed.doc.set_view(p.view, v);
        for notes in [false, true] {
            let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
            let mut placed = p.ed.doc.placed_views(&sheet).remove(0);
            (placed.own, placed.notes) = (true, notes);
            p.ed.doc.set_placed_view(p.sheet, 0, &placed);
            let on = Some((p.sheet, 0, V(320.0, 150.0)));
            let copy = p.ed.copy_view(p.view, false, on).unwrap().view;
            let copy = p.ed.doc.view(copy).unwrap();
            assert_eq!(copy.notes, notes);
            assert_eq!(copy.template, (!notes).then_some(id));
        }
    }
}
