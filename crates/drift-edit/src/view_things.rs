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
            // (One with no stroke prints nothing: what it bounds is what is seen there.)
            let layer = ed.doc.layer_of(e);
            let look = v.layer_looks.get(&x.layer).and_then(|l| l.line_type);
            let stroke = x.appearance.line_type.or(look).unwrap_or(layer.line_type);
            let drawn = (x.style != LineKind::Construction
                || (v.construction && !edges.contains(&e) && !of_wall))
                && (hidden || of_wall || stroke.is_stroked());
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

    /// Whether `v` would draw `t` if it didn't hide it: by its switches, and its layers.
    pub fn thing_would_draw(&self, v: &PlacedView, t: ViewThing) -> bool {
        let doc = &self.doc;
        let on = |l: LayerId| {
            !v.hidden_layers.contains(&l) && doc.layer(l).is_some_and(|l| l.visible && l.printable)
        };
        let made = |all: &mut dyn Iterator<Item = &drift_core::EntityId>| {
            let mut all = all;
            Iterator::any(&mut all, |e| doc.get(*e).is_some_and(|e| on(e.layer)))
        };
        match t {
            ViewThing::Curve(e) => doc.get(e).is_some_and(|x| {
                let construction = x.style == LineKind::Construction;
                on(x.layer) && (!construction || v.construction && !self.fill_edges().contains(&e))
            }),
            ViewThing::Text(id) => v.texts && doc.text(id).is_some_and(|t| on(t.layer)),
            ViewThing::Fill(id) => v.fills && doc.fill(id).is_some_and(|f| on(f.layer)),
            ViewThing::Copy(id) => doc.instance(id).is_some_and(|i| on(i.layer)),
            ViewThing::Wall(id) => {
                let wall = doc.wall(id);
                wall.is_some_and(|w| made(&mut w.made.curves.values()))
            }
            ViewThing::Opening(id) => {
                let opening = doc.opening(id);
                opening.is_some_and(|o| made(&mut o.made.curves.values()))
            }
            ViewThing::Offset(id) => {
                let offset = doc.offset(id);
                offset.is_some_and(|o| made(&mut o.made.curves.values()))
            }
            ViewThing::Sweep(id) => {
                let sweep = doc.sweep(id);
                sweep.is_some_and(|s| made(&mut s.made.curves.values()))
            }
            ViewThing::Mark(r) => self.view_marks(v, true).contains(&r),
        }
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
            ViewThing::Sweep(s) => {
                let curves = doc
                    .sweep(s)
                    .into_iter()
                    .flat_map(|s| s.made.curves.values());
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

    /// A wall with a door, on its own or joined to another.
    fn walls() -> (
        Editor,
        Vec<drift_core::WallId>,
        drift_core::OpeningId,
        ViewId,
    ) {
        let mut doc = Document::new();
        doc.begin();
        let p = [V(0.0, 0.0), V(4000.0, 0.0), V(4000.0, 3000.0)].map(|p| doc.add_point(p));
        let mut made = Vec::new();
        for k in 0..2 {
            let path = drift_core::Path {
                curves: vec![doc.add_line(p[k], p[k + 1]).unwrap()],
                closed: false,
            };
            let path = doc.add_path(path).unwrap();
            let wall = drift_core::Wall::new(path, 200.0, LayerId::DEFAULT);
            made.push(doc.add_wall(wall).unwrap());
        }
        let mut door = drift_core::Opening::new(made[0], 0, 900.0);
        door.at = drift_core::OpeningAt::from_start(1000.0);
        door.symbol = drift_core::Symbol::Library {
            family: "door.single".into(),
            type_name: String::new(),
        };
        let door = doc.add_opening(door).unwrap();
        let crop = Bounds {
            min: V(-500.0, -500.0),
            max: V(4500.0, 3500.0),
        };
        let view = doc.add_view(View::new("Plan", crop, 50.0));
        doc.commit("");
        let mut ed = Editor::new(doc);
        // (An edit, for the walls to make their faces and the door its symbol.)
        ed.doc.begin();
        let at = ed.doc.point(p[2]).unwrap();
        ed.doc.set_point(p[2], at + V(0.0, 10.0)).unwrap();
        ed.commit("Move");
        (ed, made, door, view)
    }

    fn red(weight: Option<u16>) -> drift_core::LayerLook {
        drift_core::LayerLook {
            color: weight.is_none().then_some(drift_core::Rgb([200, 0, 0])),
            weight: weight.map(drift_core::LineWeight),
            ..Default::default()
        }
    }

    #[test]
    fn exploded_walls_look_in_a_view_as_they_did() {
        let (mut ed, walls, door, view) = walls();
        let mut v = ed.doc.view(view).unwrap().clone();
        for w in &walls {
            v.thing_looks.insert(ViewThing::Wall(*w), red(None));
        }
        v.thing_looks
            .insert(ViewThing::Opening(door), red(Some(70)));
        ed.doc.set_view(view, v);
        let looks = |ed: &Editor| {
            let v = ed.doc.view(view).unwrap();
            let all = ed.doc.thing_looks_of(&v.thing_looks, &ed.doc.left_out(v));
            let mut lines: Vec<_> = all.entities.into_iter().collect();
            lines.sort_by_key(|(e, _)| *e);
            (lines, all.fills)
        };
        let was = looks(&ed);
        assert!(
            was.0
                .iter()
                .any(|(_, l)| l.color.is_some() && l.weight.is_some())
        );
        // (The door cuts it in two.)
        assert_eq!(was.1.len(), 2, "their fill");
        assert!(ed.explode_walls(&walls));
        assert_eq!(looks(&ed), was);
    }

    #[test]
    fn exploding_one_hidden_wall_leaves_the_others_fill_its_own() {
        let (mut ed, walls, _, view) = walls();
        let both: Vec<_> = walls.iter().map(|w| ViewThing::Wall(*w)).collect();
        assert!(ed.hide_in_view(view, &both, true));
        let lead = *ed.wall_owners().fills.values().next().unwrap();
        let other = *walls.iter().find(|w| **w != lead).unwrap();
        assert!(ed.explode_walls(&[other]));
        let fills = |ed: &Editor| {
            let now = hidden(ed, view);
            now.iter()
                .filter(|t| matches!(t, ViewThing::Fill(_)))
                .count()
        };
        assert_eq!(fills(&ed), 0);
        // And with the last, its fill (in two, at the door) is hidden with it.
        let its = ed.wall_owners().fills.len();
        assert!(ed.explode_walls(&[lead]));
        assert_eq!(fills(&ed), its);
    }

    #[test]
    fn an_exploded_copy_stays_hidden_with_its_fills() {
        let (mut ed, _, [plan, other]) = plan();
        let line = |a, b| drift_core::BlockItem {
            shape: Shape::Line { a, b },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        };
        let c = [V(0.0, 0.0), V(10.0, 0.0), V(10.0, 10.0), V(0.0, 10.0)];
        ed.doc.begin();
        let block = ed.doc.add_block(drift_core::Block {
            name: "Post".into(),
            items: (0..4).map(|k| line(c[k], c[(k + 1) % 4])).collect(),
            fills: vec![drift_core::Fill::new(
                Vec::new(),
                V(5.0, 5.0),
                drift_core::FillKind::Solid,
            )],
            ..Default::default()
        });
        let copy = drift_core::Instance::new(block, V(20.0, -30.0));
        let copy = ed.doc.add_instance(copy).unwrap();
        ed.commit("Copy");
        assert!(ed.hide_in_view(plan, &[ViewThing::Copy(copy)], true));
        ed.selected_instances = [copy].into();
        ed.explode_selected();
        assert!(ed.doc.instance(copy).is_none());
        let fill = ed.doc.fills().next().expect("its fill").0;
        let now = hidden(&ed, plan);
        assert!(now.contains(&ViewThing::Fill(fill)), "{now:?}");
        assert_eq!(now.len(), 2 + 4 + 1);
        assert!(hidden(&ed, other).is_empty());
    }

    #[test]
    fn a_duplicate_hides_the_copy_of_the_offset_that_was_hidden() {
        let (mut ed, line, [plan, _]) = plan();
        ed.doc.begin();
        let side = drift_core::offsets::Side::Left;
        let two = [5.0, 15.0].map(|d| {
            let o = drift_core::Offset::new(vec![line], side, d);
            ed.doc.add_offset(o).unwrap()
        });
        ed.commit("Offset");
        assert!(ed.hide_in_view(plan, &[ViewThing::Offset(two[0])], true));
        let made = ed.duplicate_view(plan, None).unwrap();
        let now = hidden(&ed, made.view);
        let far: Vec<f64> = now
            .iter()
            .filter_map(|t| match t {
                ViewThing::Offset(x) => Some(ed.doc.offset(*x)?.distance),
                _ => None,
            })
            .collect();
        assert_eq!(far, [5.0], "{now:?}");
    }

    #[test]
    fn a_leader_goes_to_the_line_that_shows_not_the_hidden_one_there() {
        let (mut ed, line, [plan, _]) = plan();
        // Another line on from the end of the hidden one, that shows.
        ed.doc.begin();
        let ends = [V(100.0, 0.0), V(100.0, 40.0)].map(|p| ed.doc.add_point(p));
        let shows = ed.doc.add_line(ends[0], ends[1]).unwrap();
        ed.commit("Line");
        let mut sheet = drift_core::Sheet::new("A-101");
        let port = drift_core::Viewport::new(plan, V(100.0, 100.0));
        sheet.viewports.push(port);
        let v = ed.doc.placed_views(&sheet).remove(0);
        // (A little up it, so its own end isn't the nearest.)
        let spot = ed.sheet_spot(&sheet, v.to_paper(V(98.0, 12.0)), 0.5, true);
        assert_eq!(spot.to.entity(), Some(shows));
        let spot = ed.sheet_spot(&sheet, v.to_paper(V(50.0, 0.0)), 0.5, true);
        assert_eq!(spot.to.entity(), None, "{:?} is hidden", line);
    }

    #[test]
    fn a_curve_kept_by_combine_is_in_a_view_as_the_shape_it_joins() {
        let (mut ed, line, [plan, _]) = plan();
        ed.doc.begin();
        let ends = [V(0.0, 40.0), V(50.0, 40.0)].map(|p| ed.doc.add_point(p));
        let shown = ed.doc.add_line(ends[0], ends[1]).unwrap();
        ed.doc
            .match_thing(ViewThing::Curve(shown), ViewThing::Curve(line));
        ed.commit("Combine");
        assert!(!hidden(&ed, plan).contains(&ViewThing::Curve(line)));
    }
}
