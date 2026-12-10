//! Dimensions to the centroids of fills (#485): which centroid the Dimension tool points at,
//! and the marks it shows on the fills under the pointer. They measure only: see
//! [`drift_core::Document::fill_centroid_ref`].

use drift_core::{DVec2, FillId};

use crate::editor::Editor;

impl Editor {
    /// The fills whose centroids a dimension can be on now, each with its centroid: those on
    /// layers that show, not walls' pochés. None while a group or block is open for editing
    /// (fills are outside it); on a sheet, none on layers the view hides.
    fn centroids(&mut self) -> Vec<(FillId, DVec2)> {
        let hidden = match self.on_sheet {
            None if self.block_edit.is_some() || self.open_group.is_some() => return Vec::new(),
            None => None,
            Some(on) => {
                let Some(view) = on.viewport.and_then(|v| self.doc.view(v.view)) else {
                    return Vec::new();
                };
                Some(view.hidden_layers.clone())
            }
        };
        if self.doc.fills().next().is_none() {
            return Vec::new();
        }
        let shapes = self.fill_shapes();
        let walls = self.doc.has_walls().then(|| self.wall_owners());
        self.doc
            .fills()
            .filter(|(id, f)| {
                self.doc.layer(f.layer).is_none_or(|l| l.visible)
                    && !hidden.as_ref().is_some_and(|h| h.contains(&f.layer))
                    && !walls.as_ref().is_some_and(|w| w.fills.contains_key(id))
            })
            .filter_map(|(id, _)| Some((id, shapes.get(&id)?.region.centroid)))
            .collect()
    }

    /// The fill whose centroid is nearest `p`, within `tol` of it, and the centroid.
    pub(crate) fn fill_centroid_at(&mut self, p: DVec2, tol: f64) -> Option<(FillId, DVec2)> {
        self.centroids()
            .into_iter()
            .map(|(id, c)| (id, c, c.distance(p)))
            .filter(|(.., d)| *d <= tol)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(id, c, _)| (id, c))
    }

    /// The centroids of the fills under `p` that a dimension can be on: marks for the
    /// Dimension tool to show where they are (one may lie outside its area).
    pub(crate) fn centroid_marks(&mut self, p: DVec2) -> Vec<DVec2> {
        let under = self.fills_at(p);
        if under.is_empty() {
            return Vec::new();
        }
        self.centroids()
            .into_iter()
            .filter(|(id, _)| under.contains(id))
            .map(|(_, c)| c)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use drift_core::{Constraint, ConstraintId, Document, EntityId};

    use super::*;
    use crate::editor::Pointer;
    use crate::tools::{DimensionTool, Input, Modifiers, Tool};

    const TOL: f64 = 2.0;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// A 40 by 20 plate with its corner at the origin (its corners and sides) and a lone
    /// point at (80, 10).
    fn plate(ed: &mut Editor) -> (Vec<EntityId>, Vec<EntityId>, EntityId) {
        ed.doc.begin();
        let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 20.0), v(0.0, 20.0)];
        let p: Vec<EntityId> = corners.iter().map(|c| ed.doc.add_point(*c)).collect();
        let sides = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let lone = ed.doc.add_point(v(80.0, 10.0));
        ed.commit("Plate");
        (p, sides, lone)
    }

    /// The plate, filled; the fill.
    fn filled() -> (Editor, Vec<EntityId>, Vec<EntityId>, EntityId, FillId) {
        let mut ed = Editor::new(Document::new());
        let (corners, sides, lone) = plate(&mut ed);
        let fill = ed.add_fill_at(v(10.0, 10.0)).unwrap();
        (ed, corners, sides, lone, fill)
    }

    fn click(ed: &mut Editor, tool: &mut DimensionTool, at: DVec2) {
        let p = Pointer::new(at, TOL);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }

    /// Dimension by clicking `at` (picks, then where the label goes); its id.
    fn dimension(ed: &mut Editor, at: &[DVec2]) -> ConstraintId {
        let before: BTreeSet<_> = ed.doc.constraints().map(|(id, _)| id).collect();
        let mut tool = DimensionTool::default();
        for p in at {
            click(ed, &mut tool, *p);
        }
        ed.doc
            .constraints()
            .map(|(id, _)| id)
            .find(|id| !before.contains(id))
            .unwrap_or_else(|| panic!("no dimension: {:?}", ed.out.notice))
    }

    /// From the plate's centroid to the lone point.
    fn to_lone(ed: &mut Editor) -> ConstraintId {
        dimension(ed, &[v(20.0, 10.0), v(80.0, 10.0), v(50.0, 30.0)])
    }

    fn value(ed: &Editor, id: ConstraintId) -> f64 {
        ed.doc.constraint(id).and_then(|c| c.value()).unwrap()
    }

    /// The end of dimension `id` that is a fill's centroid.
    fn centroid_end(ed: &Editor, id: ConstraintId) -> EntityId {
        let c = ed.doc.constraint(id).unwrap();
        c.entities().find(|e| ed.doc.is_fill_ref(*e)).unwrap()
    }

    #[test]
    fn the_tool_dimensions_a_fills_centroid_as_a_reference() {
        let (mut ed, _, _, lone, fill) = filled();
        let mut tool = DimensionTool::default();
        tool.handle(Input::Hover(Pointer::new(v(10.0, 5.0), TOL)), &mut ed);
        assert_eq!(
            tool.centroid_marks(),
            &[v(20.0, 10.0)],
            "a mark on the fill"
        );
        let id = to_lone(&mut ed);
        assert!(ed.doc.is_driven(id) && ed.doc.measures_fill_centroid(id));
        assert!(near(value(&ed, id), 60.0), "{}", value(&ed, id));
        let at = centroid_end(&ed, id);
        assert_eq!(ed.doc.fill_ref_of(at), Some(fill));
        assert!(ed.doc.constraint(id).unwrap().entities().any(|e| e == lone));
        assert_eq!(ed.out.pending_edit, None, "no value to type");
        // (Not an entity: nothing that lists the drawing's entities sees it.)
        assert!(!ed.doc.contains(at) && ed.doc.iter().all(|(e, _)| e != at));
        assert_eq!(ed.doc.fill_refs_in_use(), vec![(at, fill, v(20.0, 10.0))]);
    }

    #[test]
    fn points_of_the_sketch_win_over_a_centroid() {
        let (mut ed, ..) = filled();
        ed.doc.begin();
        let p = ed.doc.add_point(v(20.5, 10.0));
        ed.commit("Point");
        let mut tool = DimensionTool::default();
        tool.handle(Input::Hover(Pointer::new(v(20.0, 10.0), TOL)), &mut ed);
        assert_eq!(ed.hovered, Some(p));
    }

    #[test]
    fn centroid_dimension_follows_an_edit() {
        let (mut ed, corners, _, _, _) = filled();
        let id = to_lone(&mut ed);
        let at = centroid_end(&ed, id);
        ed.doc.begin();
        ed.doc.set_point(corners[1], v(60.0, 0.0)).unwrap();
        ed.doc.set_point(corners[2], v(60.0, 20.0)).unwrap();
        assert!(ed.commit("Widen"));
        assert_eq!(ed.doc.point(at).unwrap(), v(30.0, 10.0));
        assert!(near(value(&ed, id), 50.0), "{}", value(&ed, id));
        assert!(ed.undo());
        assert_eq!(ed.doc.point(at).unwrap(), v(20.0, 10.0));
        assert!(near(value(&ed, id), 60.0));
        assert!(ed.redo());
        assert_eq!(ed.doc.point(at).unwrap(), v(30.0, 10.0));
        assert!(near(value(&ed, id), 50.0));
    }

    #[test]
    fn deferred_areas_still_follow() {
        let mut ed = Editor::new(Document::new());
        ed.areas.defer = Some(true);
        let (corners, sides, _) = plate(&mut ed);
        // An area fill, as an import brings one (a shape's would follow its own path).
        let mut boundary = sides.clone();
        boundary.sort_unstable();
        let fill = drift_core::Fill::new(boundary, v(10.0, 10.0), drift_core::FillKind::Solid);
        ed.doc.begin();
        let fill = ed.doc.add_fill(fill);
        assert!(ed.commit_import("Fill"));
        ed.settle_areas();
        assert!(ed.doc.fill(fill).unwrap().path.is_none());
        let id = to_lone(&mut ed);
        let at = centroid_end(&ed, id);
        ed.doc.begin();
        ed.doc.set_point(corners[1], v(60.0, 0.0)).unwrap();
        ed.doc.set_point(corners[2], v(60.0, 20.0)).unwrap();
        assert!(ed.commit("Widen"));
        ed.settle_areas();
        assert_eq!(ed.doc.point(at).unwrap(), v(30.0, 10.0));
        assert!(near(value(&ed, id), 50.0), "{}", value(&ed, id));
        assert!(ed.undo());
        assert_eq!(ed.doc.point(at).unwrap(), v(20.0, 10.0));
        assert!(near(value(&ed, id), 60.0));
    }

    #[test]
    fn deleting_the_fill_takes_the_dimension_and_undo_brings_it_back() {
        let (mut ed, _, _, _, fill) = filled();
        let id = to_lone(&mut ed);
        let at = centroid_end(&ed, id);
        ed.selection.clear();
        ed.selected_fills = [fill].into();
        ed.delete_selection();
        assert!(ed.doc.fill(fill).is_none());
        assert!(ed.doc.constraint(id).is_none(), "gone with its fill");
        assert!(ed.doc.get(at).is_none());
        assert!(ed.undo());
        assert!(ed.doc.fill(fill).is_some());
        assert!(ed.doc.is_driven(id) && near(value(&ed, id), 60.0));
        assert_eq!(ed.doc.point(at).unwrap(), v(20.0, 10.0));
    }

    #[test]
    fn deleting_the_outline_takes_the_dimension() {
        let (mut ed, _, sides, _, fill) = filled();
        let id = to_lone(&mut ed);
        ed.selection = sides.iter().copied().collect();
        ed.selected_fills.clear();
        ed.delete_selection();
        assert!(ed.doc.fill(fill).is_none());
        assert!(ed.doc.constraint(id).is_none());
        assert!(ed.undo());
        assert!(ed.doc.constraint(id).is_some());
    }

    #[test]
    fn they_never_drive_and_take_no_relations() {
        let (mut ed, _, _, lone, _) = filled();
        let id = to_lone(&mut ed);
        let at = centroid_end(&ed, id);
        assert!(ed.set_driven(id, false).is_err());
        assert!(ed.set_dimension(id, 10.0).is_err());
        assert!(ed.set_dimension_text(id, "10").is_err());
        assert!(ed.doc.is_driven(id));
        let held = Constraint::Coincident { a: at, b: lone };
        assert!(ed.doc.validate(&held).is_err());
        assert!(ed.add_constraints("Coincident", &[held]).is_err());
        // A line can't end on it.
        ed.doc.begin();
        assert!(ed.doc.add_line(at, lone).is_err());
        ed.doc.rollback();
    }

    #[test]
    fn duplicates_take_the_dimension_only_with_the_fill() {
        let (mut ed, _, sides, lone, fill) = filled();
        let id = to_lone(&mut ed);
        let count = |ed: &Editor| {
            ed.doc
                .constraints()
                .filter(|(c, _)| ed.doc.measures_fill_centroid(*c))
                .count()
        };
        // The point alone: the fill isn't copied, nor the dimension.
        ed.selection = [lone].into();
        ed.duplicate_selection();
        assert_eq!(count(&ed), 1);
        // The plate and the point: the copy of the fill has its own.
        ed.selection = sides.iter().copied().chain([lone]).collect();
        ed.duplicate_selection();
        assert_eq!(count(&ed), 2);
        let copy = ed
            .doc
            .constraints()
            .map(|(c, _)| c)
            .find(|c| *c != id && ed.doc.measures_fill_centroid(*c))
            .unwrap();
        let on = ed.doc.fill_ref_of(centroid_end(&ed, copy)).unwrap();
        assert_ne!(on, fill);
        assert!(ed.doc.is_driven(copy) && near(value(&ed, copy), 60.0));
    }

    #[test]
    fn a_linear_array_takes_the_dimension_to_each_copy() {
        let (mut ed, _, sides, lone, _) = filled();
        to_lone(&mut ed);
        let ids: Vec<EntityId> = sides.iter().copied().chain([lone]).collect();
        ed.linear_array(&ids, 3, v(0.0, 100.0)).unwrap();
        let on: Vec<ConstraintId> = ed
            .doc
            .constraints()
            .filter(|(c, _)| ed.doc.measures_fill_centroid(*c))
            .map(|(c, _)| c)
            .collect();
        assert_eq!(on.len(), 3);
        for c in on {
            assert!(near(value(&ed, c), 60.0), "{}", value(&ed, c));
        }
    }

    #[test]
    fn nothing_is_offered_on_hidden_layers_or_in_an_open_group() {
        let (mut ed, ..) = filled();
        assert!(ed.fill_centroid_at(v(20.0, 10.0), TOL).is_some());
        ed.open_group = Some(drift_core::GroupId(99));
        assert!(ed.fill_centroid_at(v(20.0, 10.0), TOL).is_none());
        ed.open_group = None;
        let layer = ed.doc.current_layer();
        let mut l = ed.doc.layer(layer).unwrap().clone();
        l.visible = false;
        ed.doc.begin();
        ed.doc.set_layer(layer, l);
        ed.commit("Hide");
        assert!(ed.fill_centroid_at(v(20.0, 10.0), TOL).is_none());
    }

    /// The dimensions on fills' centroids, with the fill each is on and its value.
    fn on_centroids(ed: &Editor) -> Vec<(FillId, f64)> {
        ed.doc
            .constraints()
            .filter(|(c, _)| ed.doc.measures_fill_centroid(*c))
            .map(|(c, _)| {
                let fill = ed.doc.fill_ref_of(centroid_end(ed, c)).unwrap();
                (fill, value(ed, c))
            })
            .collect()
    }

    #[test]
    fn a_centroid_found_before_an_undo_is_found_again_where_it_is() {
        let (mut ed, corners, ..) = filled();
        let mut tool = DimensionTool::default();
        tool.handle(Input::Hover(Pointer::new(v(20.0, 10.0), TOL)), &mut ed);
        ed.doc.begin();
        ed.doc.set_point(corners[1], v(60.0, 0.0)).unwrap();
        ed.doc.set_point(corners[2], v(60.0, 20.0)).unwrap();
        assert!(ed.commit("Widen"));
        tool.handle(Input::Hover(Pointer::new(v(30.0, 10.0), TOL)), &mut ed);
        let (fill, _) = ed.fill_centroid_at(v(30.0, 10.0), TOL).unwrap();
        let id = ed.doc.fill_centroid_id(fill).unwrap();
        assert_eq!(ed.doc.point(id).unwrap(), v(30.0, 10.0));
        // Undone: the id nothing measures stays where it was found, until the tool points
        // there again.
        assert!(ed.undo());
        let mut tool = DimensionTool::default();
        tool.handle(Input::Hover(Pointer::new(v(20.0, 10.0), TOL)), &mut ed);
        assert_eq!(ed.hovered, Some(id));
        assert_eq!(ed.doc.point(id).unwrap(), v(20.0, 10.0));
        let dim = to_lone(&mut ed);
        assert!(near(value(&ed, dim), 60.0), "{}", value(&ed, dim));
    }

    #[test]
    fn a_paste_takes_the_dimension_here_and_into_another_drawing() {
        let (mut ed, _, sides, lone, fill) = filled();
        to_lone(&mut ed);
        ed.selection = sides.iter().copied().chain([lone]).collect();
        let text = ed.copy_selection().unwrap();
        ed.paste(&text, Some(v(1000.0, 1000.0))).unwrap();
        let on = on_centroids(&ed);
        assert_eq!(on.len(), 2);
        let (copy, size) = *on.iter().find(|(f, _)| *f != fill).unwrap();
        assert!(near(size, 60.0), "{size}");
        // Where the copy's area is: the plate and point span 0..80 by 0..20.
        let at = ed.doc.fill_centroid_id(copy).unwrap();
        assert_eq!(ed.doc.point(at).unwrap(), v(980.0, 1000.0));
        // Into a drawing of its own, where it was.
        let mut other = Editor::new(Document::new());
        other.paste(&text, None).unwrap();
        let on = on_centroids(&other);
        assert_eq!(on.len(), 1);
        assert!(near(on[0].1, 60.0), "{}", on[0].1);
        let at = other.doc.fill_centroid_id(on[0].0).unwrap();
        assert_eq!(other.doc.point(at).unwrap(), v(20.0, 10.0));
    }

    #[test]
    fn a_mirror_takes_the_dimension_to_the_mirrored_fill() {
        let (mut ed, _, sides, lone, fill) = filled();
        to_lone(&mut ed);
        let ids: Vec<EntityId> = sides.iter().copied().chain([lone]).collect();
        ed.mirror_about(
            &ids,
            &[],
            crate::modify::MirrorAxis::Points(v(100.0, 0.0), v(100.0, 1.0)),
            &Default::default(),
        )
        .unwrap();
        let on = on_centroids(&ed);
        assert_eq!(on.len(), 2);
        let (copy, size) = *on.iter().find(|(f, _)| *f != fill).unwrap();
        assert!(near(size, 60.0), "{size}");
        let at = ed.doc.fill_centroid_id(copy).unwrap();
        assert_eq!(ed.doc.point(at).unwrap(), v(180.0, 10.0));
    }

    #[test]
    fn a_polar_array_takes_the_dimension_to_each_copy() {
        let (mut ed, _, sides, lone, fill) = filled();
        // An aligned dimension: one along x or y would not keep its sense turned.
        let at = ed.doc.fill_centroid_ref(fill, v(20.0, 10.0)).unwrap();
        ed.doc.begin();
        let dim = ed
            .doc
            .add_constraint(Constraint::Distance {
                a: at,
                b: lone,
                value: 60.0,
            })
            .unwrap();
        assert!(ed.commit("Dimension") && ed.doc.is_driven(dim));
        let ids: Vec<EntityId> = sides.iter().copied().chain([lone]).collect();
        ed.circular_array(&ids, 4, v(0.0, -100.0), 360.0).unwrap();
        let on = on_centroids(&ed);
        assert_eq!(on.len(), 4);
        for (_, size) in on {
            assert!((size - 60.0).abs() < 1e-6, "{size}");
        }
    }

    #[test]
    fn nothing_is_offered_while_a_block_is_open_or_on_a_walls_poche() {
        let (mut ed, ..) = filled();
        ed.block_edit = Some(crate::blocks::BlockEdit {
            block: drift_core::BlockId(99),
            instance: drift_core::InstanceId(99),
            group: drift_core::GroupId(99),
            upright: false,
        });
        assert!(ed.fill_centroid_at(v(20.0, 10.0), TOL).is_none());
        ed.block_edit = None;
        // A wall round a room: its poché has a centroid, but none is offered.
        ed.doc.begin();
        let corners: Vec<EntityId> = [
            v(1000.0, 0.0),
            v(5000.0, 0.0),
            v(5000.0, 3000.0),
            v(1000.0, 3000.0),
        ]
        .iter()
        .map(|p| ed.doc.add_point(*p))
        .collect();
        let curves: Vec<EntityId> = (0..4)
            .map(|i| {
                let c = ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap();
                ed.doc.set_style(c, drift_core::LineKind::Construction);
                c
            })
            .collect();
        let path = ed
            .doc
            .add_path(drift_core::Path {
                curves,
                closed: true,
            })
            .unwrap();
        ed.doc
            .add_wall(drift_core::Wall::new(
                path,
                200.0,
                drift_core::LayerId::DEFAULT,
            ))
            .unwrap();
        assert!(ed.commit("Walls"));
        let poches: Vec<FillId> = ed.wall_owners().fills.keys().copied().collect();
        assert!(!poches.is_empty());
        let offered: Vec<FillId> = ed.centroids().into_iter().map(|(f, _)| f).collect();
        assert!(!offered.is_empty(), "the plate's");
        assert!(offered.iter().all(|f| !poches.contains(f)));
        assert!(ed.fill_centroid_at(v(3000.0, 1500.0), 50.0).is_none());
    }

    #[test]
    fn the_tool_dimensions_a_centroid_on_a_sheet() {
        use crate::sheet_annotations::{OnSheet, SheetPort};
        use drift_core::{Bounds, Sheet, SheetAnnotation, View, Viewport};
        let (mut ed, _, _, lone, fill) = filled();
        ed.doc.begin();
        let view = ed.doc.add_view(View::new(
            "Plan",
            Bounds {
                min: v(-10.0, -10.0),
                max: v(90.0, 30.0),
            },
            1.0,
        ));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, v(200.0, 150.0)));
        let sheet = ed.doc.add_sheet(s);
        ed.commit("Sheet");
        let constraints = ed.doc.constraint_count();
        let mut tool = DimensionTool::default();
        for world in [v(20.0, 10.0), v(80.0, 10.0), v(50.0, 30.0)] {
            let s = ed.doc.sheet(sheet).unwrap();
            let paper = ed.doc.placed_views(s)[0].to_paper(world);
            ed.on_sheet = Some(OnSheet {
                sheet,
                viewport: SheetPort::of(s, 0),
                paper,
            });
            let p = Pointer::new(world, TOL);
            tool.handle(Input::Hover(p), &mut ed);
            if world == v(20.0, 10.0) {
                assert_eq!(tool.centroid_marks(), &[v(20.0, 10.0)], "marked");
            }
            tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        }
        assert_eq!(ed.doc.constraint_count(), constraints, "on the sheet");
        let measures: Vec<Constraint> = ed
            .doc
            .sheet(sheet)
            .unwrap()
            .annotations
            .values()
            .filter_map(|a| match a {
                SheetAnnotation::Dimension { measure, .. } => Some(*measure),
                _ => None,
            })
            .collect();
        assert_eq!(measures.len(), 1, "{:?}", ed.out.notice);
        let m = measures[0];
        assert!(m.entities().any(|e| e == lone));
        let at = m.entities().find(|e| ed.doc.is_fill_ref(*e)).unwrap();
        assert_eq!(ed.doc.fill_ref_of(at), Some(fill));
        assert_eq!(drift_solver::measure(&ed.doc, &m), Some(60.0));
    }
}
