//! Hiding and restyling single things in a view (`drift_core::view_things`): finding them on a
//! sheet, and hiding what is picked.

use std::collections::BTreeSet;
use std::rc::Rc;

use drift_core::{
    AnnotationRef, DVec2, LayerId, LeftOut, LineKind, PlacedView, Shape, ViewId, ViewThing,
};

use crate::build::BuildHit;
use crate::editor::Editor;

/// What views leave out, at a revision of the document: one for each set of layers and things
/// asked about.
#[derive(Default)]
pub(crate) struct LeftOutCache {
    revision: u64,
    all: Vec<(BTreeSet<LayerId>, BTreeSet<ViewThing>, Rc<LeftOut>)>,
}

/// As many as are kept.
const KEPT: usize = 64;

impl Editor {
    /// What a view that hides `layers` and `things` leaves out (kept until the document
    /// changes: it is asked for at every move of the pointer).
    pub fn left_out(
        &self,
        layers: &BTreeSet<LayerId>,
        things: &BTreeSet<ViewThing>,
    ) -> Rc<LeftOut> {
        let revision = self.doc.revision();
        let mut cache = self.left_out_cache.borrow_mut();
        if cache.revision != revision || cache.all.len() >= KEPT {
            cache.revision = revision;
            cache.all.clear();
        }
        let has = |(l, t, _): &&(_, _, _)| l == layers && t == things;
        if let Some((.., out)) = cache.all.iter().find(has) {
            return out.clone();
        }
        let out = Rc::new(self.doc.left_out_of(layers, things));
        cache
            .all
            .push((layers.clone(), things.clone(), out.clone()));
        out
    }

    /// What the view a tool works through on a sheet leaves out (none in the model, or off
    /// every view).
    pub fn left_out_on_sheet(&self) -> Option<Rc<LeftOut>> {
        let v = self.doc.view(self.on_sheet?.viewport?.view)?;
        Some(self.left_out(&v.hidden_layers, &v.hidden_things))
    }

    /// The thing of the model at `p` that `v` draws there, within `tol`; with `hidden`, one it
    /// hides by itself if there is one there. Locked layers are no bar: nothing in the model
    /// changes. A line of a rectangle or a group is that line.
    pub fn view_thing_at(
        &mut self,
        v: &PlacedView,
        p: DVec2,
        tol: f64,
        hidden: bool,
    ) -> Option<ViewThing> {
        if hidden
            && !v.hidden_things.is_empty()
            && let Some(t) = self.thing_at(v, p, tol, true)
        {
            return Some(t);
        }
        self.thing_at(v, p, tol, false)
    }

    /// [`Self::view_thing_at`]: those `v` draws, or only those it hides (`hidden`).
    fn thing_at(&mut self, v: &PlacedView, p: DVec2, tol: f64, hidden: bool) -> Option<ViewThing> {
        let copies = self.copy_fills();
        let shapes = self.fill_shapes();
        let ed = &*self;
        let out = ed.left_out(&v.hidden_layers, &v.hidden_things);
        let owners = ed.wall_owners();
        let on =
            |l: LayerId| !out.layer(l) && ed.doc.layer(l).is_some_and(|l| l.visible && l.printable);
        // (Hidden with something else, as a wall's openings are, it is that that is hidden.)
        let is = |t: ViewThing, gone: bool| {
            if hidden {
                v.hidden_things.contains(&t)
            } else {
                !gone
            }
        };
        let edges = ed.fill_edges();
        let scope = ed.snap_scope();
        let curve = ed.index.pick(p, tol, |e| {
            let Some(x) = ed.doc.get(e) else { return false };
            let t = ed.doc.thing_of(&owners, e);
            let of_wall = matches!(t, ViewThing::Wall(_) | ViewThing::Opening(_));
            let drawn = x.style != LineKind::Construction
                || (v.construction && !edges.contains(&e) && !of_wall);
            !x.kind.is_point()
                && ed.doc.contains(e)
                && drawn
                && on(x.layer)
                && scope.as_ref().is_none_or(|s| !s.contains(&e))
                && (is(t, out.hides(e)) || hidden && hidden_wall(ed, v, t))
        });
        if let Some(e) = curve {
            let t = ed.doc.thing_of(&owners, e);
            return Some(match t {
                // (An opening gone with its wall comes back with it.)
                ViewThing::Opening(o) if hidden && !v.hidden_things.contains(&t) => {
                    ViewThing::Wall(ed.doc.opening(o)?.wall)
                }
                t => t,
            });
        }
        let copy = ed.block_curve_in(p, tol, &|id, i| {
            on(i.layer) && is(ViewThing::Copy(id), out.copy(id))
        });
        if let Some((id, ..)) = copy {
            return Some(ViewThing::Copy(id));
        }
        let text = ed.texts_under(p, tol, &|id, t| {
            v.texts && on(t.layer) && is(ViewThing::Text(id), out.text(id))
        });
        if let Some(id) = text.first() {
            return Some(ViewThing::Text(*id));
        }
        if !v.fills || ed.block_edit.is_some() {
            return None;
        }
        let of_copy = copies.iter().rev().find(|c| {
            on(c.fill.layer)
                && is(ViewThing::Copy(c.instance), out.copy(c.instance))
                && c.region.contains(p)
        });
        if let Some(c) = of_copy {
            return Some(ViewThing::Copy(c.instance));
        }
        ed.fills_in_order().into_iter().rev().find_map(|id| {
            let f = ed.doc.fill(id)?;
            let shape = shapes.get(&id).filter(|s| !s.lost)?;
            if !on(f.layer) || !shape.region.contains(p) {
                return None;
            }
            if owners.fills.contains_key(&id) {
                // The wall under the pointer.
                let Some(BuildHit::Wall { wall, .. }) = ed.build_in_fill(id, p) else {
                    return None;
                };
                let t = ViewThing::Wall(wall);
                return is(t, out.host(drift_core::TagHost::Wall(wall))).then_some(t);
            }
            let t = ViewThing::Fill(id);
            is(t, out.fill(id)).then_some(t)
        })
    }

    /// The dimensions and annotations of the model `v` draws; with `hidden`, those it would
    /// but that it hides.
    pub fn view_marks(&self, v: &PlacedView, hidden: bool) -> Vec<AnnotationRef> {
        let doc = &self.doc;
        let out = self.left_out(&v.hidden_layers, &v.hidden_things);
        let wanted = |r: AnnotationRef| {
            let shown = if hidden {
                doc.hidden_in(r, v.id) && doc.only_in(r).is_none_or(|s| s.contains(&v.id))
            } else {
                doc.mark_in_view(r, v.id, v.scale)
            };
            shown && doc.shown(r).sheets
        };
        let dimensions = doc.constraints().filter_map(|(id, c)| {
            let r = AnnotationRef::Dimension(id);
            let entities: Vec<_> = c.entities().collect();
            let drawn = c.is_dimension() && v.dimensions && wanted(r) && !out.all(doc, &entities);
            drawn.then_some(r)
        });
        let annotations = doc.annotations().filter_map(|(id, a)| {
            use drift_core::Annotation as A;
            let r = AnnotationRef::Annotation(id);
            let on = match a {
                A::Ordinate { .. } => v.dimensions,
                A::CentreMark { .. } | A::Centreline { .. } => true,
                _ => v.notes,
            };
            (on && wanted(r) && !out.all(doc, &a.shown_with())).then_some(r)
        });
        dimensions.chain(annotations).collect()
    }

    /// The curves of `t`, to outline it by (a text's and a fill's box, their edges).
    pub fn thing_shapes(&mut self, t: ViewThing) -> Vec<Shape> {
        let doc = &self.doc;
        let drawn = |e: &drift_core::EntityId| {
            let is = doc.get(*e).is_some_and(|e| !e.kind.is_point());
            is.then(|| doc.shape(*e))?
        };
        match t {
            ViewThing::Curve(e) => drawn(&e).into_iter().collect(),
            ViewThing::Wall(w) => {
                let curves = doc.wall(w).into_iter().flat_map(|w| w.made.curves.values());
                curves.filter_map(drawn).collect()
            }
            ViewThing::Opening(o) => {
                let curves = doc
                    .opening(o)
                    .into_iter()
                    .flat_map(|o| o.made.curves.values());
                curves.filter_map(drawn).collect()
            }
            ViewThing::Offset(x) => {
                let curves = doc
                    .offset(x)
                    .into_iter()
                    .flat_map(|x| x.made.curves.values());
                curves.filter_map(drawn).collect()
            }
            ViewThing::Copy(i) => {
                let items = doc.instance_shown(i);
                items.into_iter().map(|i| i.shape).collect()
            }
            ViewThing::Text(id) => {
                let Some(b) = self.text_outline(id).map(|o| o.bounds) else {
                    return Vec::new();
                };
                let c = [
                    b.min,
                    DVec2::new(b.max.x, b.min.y),
                    b.max,
                    DVec2::new(b.min.x, b.max.y),
                ];
                (0..4)
                    .map(|k| Shape::Line {
                        a: c[k],
                        b: c[(k + 1) % 4],
                    })
                    .collect()
            }
            ViewThing::Fill(id) => {
                let shapes = self.fill_shapes();
                let Some(s) = shapes.get(&id) else {
                    return Vec::new();
                };
                let loops = std::iter::once(&s.region.outer).chain(&s.region.holes);
                loops
                    .flat_map(|l| &l.edges)
                    .map(|e| match *e {
                        drift_geom::regions::Edge::Line { a, b } => Shape::Line { a, b },
                        drift_geom::regions::Edge::Arc {
                            center,
                            radius,
                            start,
                            sweep,
                        } => Shape::Arc {
                            center,
                            radius,
                            start,
                            sweep,
                        },
                    })
                    .collect()
            }
            ViewThing::Mark(_) => Vec::new(),
        }
    }

    /// What is picked in the model, thing by thing (not points; a block being edited is not
    /// yet what it will be, so nothing then).
    pub fn picked_things(&self) -> Vec<ViewThing> {
        if self.block_edit.is_some() {
            return Vec::new();
        }
        let owners = self.wall_owners();
        let curves = self.selection.iter().filter(|e| {
            let curve = self.doc.get(**e).is_some_and(|e| !e.kind.is_point());
            curve && self.doc.contains(**e)
        });
        let mut out: BTreeSet<ViewThing> = curves.map(|e| self.doc.thing_of(&owners, *e)).collect();
        out.extend(self.selected_instances.iter().map(|i| ViewThing::Copy(*i)));
        out.extend(self.selected_texts.iter().map(|t| ViewThing::Text(*t)));
        for f in &self.selected_fills {
            let walls = self.walls_of_fill(*f);
            if walls.is_empty() {
                out.insert(ViewThing::Fill(*f));
            }
            out.extend(walls.into_iter().map(ViewThing::Wall));
        }
        out.retain(|t| self.doc.thing_exists(*t));
        out.into_iter().collect()
    }

    /// Have view `view` leave `things` out, or show them again: one undo step. Whether
    /// anything changed.
    pub fn hide_in_view(&mut self, view: ViewId, things: &[ViewThing], hide: bool) -> bool {
        let Some(v) = self.doc.view(view) else {
            return false;
        };
        if things.iter().all(|t| v.hidden_things.contains(t) == hide) {
            return false;
        }
        self.doc.begin();
        for t in things {
            self.doc.hide_thing(view, *t, hide);
        }
        self.commit(if hide { "Hide in view" } else { "Show in view" })
    }
}

/// Whether `t` is an opening in a wall `v` hides.
fn hidden_wall(ed: &Editor, v: &PlacedView, t: ViewThing) -> bool {
    let ViewThing::Opening(o) = t else {
        return false;
    };
    let wall = ed.doc.opening(o).map(|o| ViewThing::Wall(o.wall));
    wall.is_some_and(|w| v.hidden_things.contains(&w))
}

#[cfg(test)]
mod tests {
    use drift_core::{Bounds, Document, EntityId, View};

    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// A line 100 long with a text above it, both hidden in one view of two.
    fn plan() -> (Editor, EntityId, [ViewId; 2]) {
        let mut doc = Document::new();
        let p = [0.0, 100.0].map(|x| doc.add_point(V(x, 0.0)));
        let line = doc.add_line(p[0], p[1]).unwrap();
        let text = doc.add_text(drift_core::SketchText::new("HALL", V(0.0, 10.0), 5.0));
        let crop = Bounds {
            min: V(-50.0, -50.0),
            max: V(150.0, 50.0),
        };
        let views = ["Plan", "Other"].map(|n| doc.add_view(View::new(n, crop, 10.0)));
        let mut ed = Editor::new(doc);
        let things = [ViewThing::Curve(line), ViewThing::Text(text)];
        assert!(ed.hide_in_view(views[0], &things, true));
        assert!(
            !ed.hide_in_view(views[0], &things, true),
            "it has them already"
        );
        (ed, line, views)
    }

    fn hidden(ed: &Editor, view: ViewId) -> Vec<ViewThing> {
        let v = ed.doc.view(view).unwrap();
        let there = v.hidden_things.iter().filter(|t| ed.doc.thing_exists(**t));
        there.copied().collect()
    }

    #[test]
    fn a_hidden_line_cut_in_two_stays_hidden_in_both() {
        let (mut ed, line, [plan, other]) = plan();
        let steps = ed.history.undo_depth();
        ed.split_at(line, V(50.0, 0.0)).unwrap();
        assert_eq!(ed.history.undo_depth(), steps + 1);
        let now = hidden(&ed, plan);
        let lines = ed.doc.iter().filter(|(_, e)| !e.kind.is_point());
        let lines: Vec<_> = lines.map(|(id, _)| ViewThing::Curve(id)).collect();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|t| now.contains(t)), "{now:?}");
        assert!(hidden(&ed, other).is_empty());
        ed.undo();
        assert_eq!(hidden(&ed, plan).len(), 2);
    }

    #[test]
    fn a_view_duplicated_with_its_contents_hides_the_copies() {
        let (mut ed, line, [plan, _]) = plan();
        let made = ed.duplicate_view(plan, None).unwrap();
        let copy = ViewThing::Curve(made.copied.entities[&line]);
        let now = hidden(&ed, made.view);
        assert!(now.len() == 2 && now.contains(&copy), "{now:?}");
        assert!(now.iter().any(|t| matches!(t, ViewThing::Text(_))));
        assert!(!now.contains(&ViewThing::Curve(line)));
    }

    #[test]
    fn a_hidden_thing_is_found_only_when_hidden_ones_are_looked_for() {
        let (mut ed, line, [plan, other]) = plan();
        let mut sheet = drift_core::Sheet::new("A-101");
        for (v, x) in [(plan, 100.0), (other, 200.0)] {
            sheet
                .viewports
                .push(drift_core::Viewport::new(v, V(x, 100.0)));
        }
        let views = ed.doc.placed_views(&sheet);
        let at = V(30.0, 0.2);
        let thing = Some(ViewThing::Curve(line));
        assert_eq!(ed.view_thing_at(&views[0], at, 1.0, false), None);
        assert_eq!(ed.view_thing_at(&views[0], at, 1.0, true), thing);
        assert_eq!(ed.view_thing_at(&views[1], at, 1.0, true), thing);
        // On a locked layer all the same.
        let layer = ed.doc.get(line).unwrap().layer;
        let mut locked = ed.doc.layer(layer).unwrap().clone();
        locked.locked = true;
        ed.update_layer(layer, locked);
        assert_eq!(ed.view_thing_at(&views[1], at, 1.0, false), thing);
    }
}
