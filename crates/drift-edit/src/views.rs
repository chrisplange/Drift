//! Duplicating a view with what it shows (#422): the model geometry inside its crop, with the
//! relations, dimensions, fills, text, block copies and notes that come with it, copied beside
//! everything else in the model, and a new view of the copy. Placed on a sheet, the copy goes
//! on the same sheet with copies of the sheet's own notes and dimensions through it. All of it
//! is one undo step.

use std::collections::BTreeSet;

use drift_core::{Anchor, Bounds, DVec2, EntityId, SheetAnnotation, SheetId, ViewId, Viewport};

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

/// The gap left between the copy and the rest of the model, as a share of the crop's width.
const GAP: f64 = 0.25;

/// `name copy`, or `name copy 2`, `name copy 3`… if a view has that name already.
fn copy_name<'a>(title: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: BTreeSet<&str> = taken.map(str::trim).collect();
    let first = format!("{title} copy");
    if !taken.contains(first.as_str()) {
        return first;
    }
    (2..)
        .map(|n| format!("{first} {n}"))
        .find(|n| !taken.contains(n.as_str()))
        .expect("a free name")
}

impl Editor {
    /// What view `id` shows: the curves and standalone points that touch its crop, and the
    /// text, block copies and notes inside it (a callout too if its geometry is all picked).
    /// `None` if there is no such view.
    pub fn view_contents(&self, id: ViewId) -> Option<Picked> {
        let crop = self.doc.view(id)?.crop();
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
        Some(Picked {
            curves,
            instances,
            texts,
            fills: BTreeSet::new(),
            annotations,
        })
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
        b
    }

    /// Duplicate view `id` with what it shows, as one undo step ("Duplicate view"): the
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
        let original = self.doc.view(id)?.clone();
        let picked = self.view_contents(id)?;
        let crop = original.crop();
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
        if !self.commit("Duplicate view") {
            return None;
        }
        Some(DuplicatedView {
            view: new,
            index,
            offset,
            copied,
        })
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
        let from = s.viewports.get(index)?.clone();
        let mut port = Viewport::new(new, at);
        port.title = from.title;
        port.border = from.border;
        s.viewports.push(port);
        let placed = s.viewports.len() - 1;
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
            let kept = match &mut a {
                SheetAnnotation::Note { at, leaders, .. } => {
                    *at += paper;
                    leaders.retain_mut(|l| {
                        if l.port.is_none() {
                            // A leader to the paper moves with the note.
                            if let Anchor::Free(p) = &mut l.leader.to {
                                *p += paper;
                            }
                            return true;
                        }
                        l.port = Some(port);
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
                    true
                }
                SheetAnnotation::Dimension {
                    port: p, measure, ..
                } => {
                    *p = port;
                    // (On a block copy's geometry: the same on its copy. On a fill's
                    // centroid: its copy's, moved with it.)
                    let mut ends: Vec<(EntityId, Option<EntityId>)> = Vec::new();
                    for e in measure.entities() {
                        let to = if let Some(of) = self.doc.block_ref_of(e) {
                            let to = copied.copies.get(&of.copy).copied();
                            to.and_then(|copy| {
                                self.doc.block_ref(drift_core::BlockRef { copy, ..of })
                            })
                        } else if let Some(fill) = self.doc.fill_ref_of(e) {
                            let to = copied.fill_copies.get(&fill).copied();
                            let at = self.doc.point(e).ok();
                            to.zip(at).and_then(|(copy, at)| {
                                self.doc.fill_centroid_ref(copy, at + offset)
                            })
                        } else {
                            map(e)
                        };
                        ends.push((e, to));
                    }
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
            };
            if kept {
                let _ = self.doc.add_sheet_annotation(sheet, a);
            }
        }
        Some(placed)
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{
        Annotation, Constraint, Document, EntityKind, Leader, Sheet, SheetLeader, View,
    };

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
                text: "Wall".into(),
                at: V(150.0, 220.0),
                leaders: vec![SheetLeader {
                    leader: Leader::to(Anchor::Curve {
                        curve: lines[0],
                        t: 0.5,
                    }),
                    port: Some(port),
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
    fn duplicate_view_on_a_sheet_brings_a_dimension_on_a_fills_centroid() {
        let mut p = plan();
        let fill = p.ed.add_fill_at(V(500.0, 250.0)).unwrap();
        let Some(EntityKind::Line { b: corner, .. }) = p.ed.doc.get(p.lines[0]).map(|e| e.kind)
        else {
            panic!("a line");
        };
        let centroid = p.ed.doc.fill_centroid_ref(fill, V(500.0, 250.0)).unwrap();
        let port = p.ed.doc.sheet(p.sheet).unwrap().viewports[0].id.unwrap();
        p.ed.doc.begin();
        p.ed.doc
            .add_sheet_annotation(
                p.sheet,
                SheetAnnotation::dimension(
                    port,
                    Constraint::Distance {
                        a: centroid,
                        b: corner,
                        value: 0.0,
                    },
                    None,
                ),
            )
            .unwrap();
        assert!(p.ed.commit("Dimension"));
        let made =
            p.ed.duplicate_view(p.view, Some((p.sheet, 0, V(320.0, 150.0))))
                .unwrap();
        let sheet = p.ed.doc.sheet(p.sheet).unwrap().clone();
        let new_port = sheet.viewports[1].id.unwrap();
        let on: Vec<Constraint> = sheet
            .annotations
            .values()
            .filter(|a| a.ports() == vec![new_port])
            .filter_map(|a| match a {
                SheetAnnotation::Dimension { measure, .. } => Some(*measure),
                _ => None,
            })
            .filter(|m| m.entities().any(|e| p.ed.doc.is_fill_ref(e)))
            .collect();
        assert_eq!(on.len(), 1, "the centroid's dimension comes along");
        let m = on[0];
        let at = m.entities().find(|e| p.ed.doc.is_fill_ref(*e)).unwrap();
        let copy = p.ed.doc.fill_ref_of(at).unwrap();
        assert_ne!(copy, fill);
        assert_eq!(p.ed.doc.point(at).unwrap(), V(500.0, 250.0) + made.offset);
        assert!(m.entities().any(|e| e == made.copied.entities[&corner]));
        let size = drift_solver::measure(&p.ed.doc, &m).unwrap();
        assert!((size - 500.0f64.hypot(250.0)).abs() < 1e-6, "{size}");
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
}
