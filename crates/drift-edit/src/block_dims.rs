//! Dimensions on the geometry of block copies (#485): what the Dimension tool points at on
//! a copy, how it lights up, and the dimensions that go with copies copied. They measure
//! only: see [`drift_core::BlockRef`].

use std::collections::BTreeMap;

use drift_core::{
    AnnotationRef, BlockRef, BlockSpot, Constraint, DVec2, Document, Emphasis, EntityId,
    InstanceId, Shape, SketchItem,
};

use crate::editor::{Editor, TaggedItem};

/// Geometry of a copy under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CopyHit {
    pub of: BlockRef,
    /// A line by its middle.
    pub midpoint: bool,
    /// Points before midpoints before curves, as picks go.
    pub rank: u8,
    pub distance: f64,
}

/// The points of a copy itself that can be picked: its box's and its insertion point.
const COPY_SPOTS: [BlockSpot; 10] = [
    BlockSpot::Corner1,
    BlockSpot::Corner2,
    BlockSpot::Corner3,
    BlockSpot::Corner4,
    BlockSpot::Side1,
    BlockSpot::Side2,
    BlockSpot::Side3,
    BlockSpot::Side4,
    BlockSpot::BoxCentre,
    BlockSpot::Insert,
];

/// The points of a curve that can be picked, in the curve's own coordinates (ends and
/// centres: the handles of ellipses and Béziers aren't).
fn spots(shape: &Shape) -> Vec<(BlockSpot, DVec2)> {
    match *shape {
        Shape::Point(p) => vec![(BlockSpot::Curve, p)],
        Shape::Line { a, b } => vec![(BlockSpot::Start, a), (BlockSpot::End, b)],
        Shape::Circle { center, .. } => vec![(BlockSpot::Centre, center)],
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => vec![
            (BlockSpot::Centre, center),
            (BlockSpot::Start, center + DVec2::from_angle(start) * radius),
            (
                BlockSpot::End,
                center + DVec2::from_angle(start + sweep) * radius,
            ),
        ],
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let (_, ends) = drift_core::shape::ellipse_handles(center, major, minor, start, sweep);
            let mut out = vec![(BlockSpot::Centre, center)];
            if let Some([s, e]) = ends {
                out.extend([(BlockSpot::Start, s), (BlockSpot::End, e)]);
            }
            out
        }
        Shape::Bezier { p } => vec![(BlockSpot::Start, p[0]), (BlockSpot::End, p[3])],
    }
}

impl Editor {
    /// The geometry of a block copy within `tol` of `p` that a dimension can be on (a line's
    /// middle within `middle`): points first, then middles, then curves, the nearest of them.
    /// A copy's box corners, box middle and insertion point count as points, and the middles
    /// of its box's sides as middles, as snapping offers them; where one is on a point or
    /// middle of a curve, the curve's is taken (it is what is drawn).
    /// Hidden copies, the copy being edited and, on a sheet, copies the view doesn't show are
    /// passed over; so is every copy while a group or block is open for editing (copies are
    /// outside it).
    pub(crate) fn copy_geometry_at(&self, p: DVec2, tol: f64, middle: f64) -> Option<CopyHit> {
        let hidden = match self.on_sheet {
            None if self.edit_scope().is_some() => return None,
            None => None,
            Some(_) => Some(self.left_out_on_sheet()?),
        };
        let editing = self.block_edit.map(|e| e.instance);
        let mut best: Option<CopyHit> = None;
        for (copy, i) in self.doc.instances() {
            if Some(copy) == editing
                || !self.doc.layer(i.layer).is_none_or(|l| l.visible)
                || hidden
                    .as_ref()
                    .is_some_and(|h| h.layer(i.layer) || h.copy(copy))
            {
                continue;
            }
            // (The insertion point can be off the box.)
            let b = self.instance_bounds(copy);
            if (b.is_empty()
                || p.x < b.min.x - tol
                || p.x > b.max.x + tol
                || p.y < b.min.y - tol
                || p.y > b.max.y + tol)
                && i.at.distance(p) > tol
            {
                continue;
            }
            let (Some(block), Some((items, _))) =
                (self.doc.block(i.block), self.doc.drawn_block(i))
            else {
                continue;
            };
            let mut offer = |of, midpoint, rank, distance: f64, within: f64| {
                if distance <= within
                    && best
                        .as_ref()
                        .is_none_or(|b| (rank, distance) < (b.rank, b.distance))
                {
                    best = Some(CopyHit {
                        of,
                        midpoint,
                        rank,
                        distance,
                    });
                }
            };
            // (Where the curves' points and line middles are: a box point there gives way.)
            let mut taken: Vec<DVec2> = Vec::new();
            for (k, item) in items.iter().enumerate().filter(|(_, i)| !i.hidden) {
                let curve = block.curve_id(k);
                taken.extend(spots(&item.shape).into_iter().map(|(_, at)| i.apply(at)));
                if let Shape::Line { a, b } = item.shape {
                    taken.push(i.apply((a + b) * 0.5));
                }
                let mut offer = |spot, midpoint, rank, distance: f64, within: f64| {
                    offer(
                        BlockRef { copy, curve, spot },
                        midpoint,
                        rank,
                        distance,
                        within,
                    );
                };
                for (spot, at) in spots(&item.shape) {
                    offer(spot, false, 0, i.apply(at).distance(p), tol);
                }
                if let Shape::Line { a, b } = item.shape {
                    let d = i.apply((a + b) * 0.5).distance(p);
                    offer(BlockSpot::Curve, true, 1, d, middle);
                }
                if !matches!(item.shape, Shape::Point(_)) {
                    let d = drift_geom::distance(&i.apply_shape(&item.shape), p);
                    offer(BlockSpot::Curve, false, 2, d, tol);
                }
            }
            // A curve's point or middle in the same place (to rounding) wins.
            for spot in COPY_SPOTS {
                let Some(at) = self.doc.copy_point(copy, spot) else {
                    continue;
                };
                let same = drift_core::tolerance::same(at.abs().max_element());
                if taken.iter().any(|t| t.distance(at) <= same) {
                    continue;
                }
                let side = matches!(
                    spot,
                    BlockSpot::Side1 | BlockSpot::Side2 | BlockSpot::Side3 | BlockSpot::Side4
                );
                let (rank, within) = if side { (1, middle) } else { (0, tol) };
                offer(
                    BlockRef::of_copy(copy, spot),
                    false,
                    rank,
                    at.distance(p),
                    within,
                );
            }
        }
        best
    }

    /// The geometry of block copies that is hovered or lit up, as drawn over everything (the
    /// copies' own items stay as they are).
    pub(crate) fn lit_copy_geometry(&self) -> Vec<TaggedItem> {
        let mut lit: Vec<EntityId> = self
            .hovered
            .into_iter()
            .chain(self.highlight.iter().copied())
            .filter(|id| self.doc.is_block_ref(*id))
            .collect();
        lit.sort_unstable();
        lit.dedup();
        lit.into_iter()
            .filter_map(|id| {
                let e = self.doc.get(id)?;
                let layer = self.doc.layer(e.layer)?;
                let of = self.doc.block_ref_of(id)?;
                if !layer.visible || self.block_edit.is_some_and(|x| x.instance == of.copy) {
                    return None;
                }
                let mut item = SketchItem::new(self.doc.shape(id)?)
                    .with_kind(e.style)
                    .with_look(
                        None,
                        e.appearance.weight.unwrap_or(layer.weight).0,
                        e.appearance.line_type.unwrap_or(layer.line_type),
                    )
                    .with_emphasis(Emphasis::Hovered);
                if e.kind.is_point() && of.spot != BlockSpot::Curve {
                    item = item.as_vertex();
                }
                Some(TaggedItem {
                    under: None,
                    entity: Some(id),
                    layer: e.layer,
                    item,
                })
            })
            .collect()
    }
}

/// A block copy's geometry, and the curve it is of as the block has it, or for a point of
/// the copy itself, where it is in the block's coordinates.
type OnCopy = (BlockRef, Option<Shape>, Option<DVec2>);

/// A dimension on a block copy's geometry, taken to be put on a copy of what it is on.
pub(crate) struct CopyDim {
    id: drift_core::ConstraintId,
    c: Constraint,
    /// What it is on, and for a block copy's geometry what that is, and the curve as the
    /// block has it.
    ends: Vec<(EntityId, Option<OnCopy>)>,
    placement: Option<DVec2>,
    ext: [Option<f64>; 2],
    spot: Option<drift_core::LabelSpot>,
    note: Option<drift_core::DimNote>,
    shown: drift_core::Shown,
    pub(crate) style: drift_core::StyleOverride,
}

/// The dimensions on any of `copies`' geometry.
pub(crate) fn dimensions_on(doc: &Document, copies: &[InstanceId]) -> Vec<CopyDim> {
    if copies.is_empty() {
        return Vec::new();
    }
    doc.constraints()
        .filter(|(_, c)| {
            c.entities().any(|e| {
                doc.block_ref_of(e)
                    .is_some_and(|r| copies.contains(&r.copy))
            })
        })
        .map(|(id, c)| CopyDim {
            id,
            c: *c,
            ends: c
                .entities()
                .map(|e| {
                    let of = doc.block_ref_of(e).map(|r| {
                        let local = r
                            .spot
                            .of_copy()
                            .then(|| Some(doc.instance(r.copy)?.invert(doc.point(e).ok()?)))
                            .flatten();
                        (r, doc.block_curve(r.copy, r.curve).map(|i| i.shape), local)
                    });
                    (e, of)
                })
                .collect(),
            placement: doc.placement(id),
            ext: doc.extension_starts(id),
            spot: doc.label_spot(id),
            note: doc.dim_note(id).cloned(),
            shown: doc.shown(AnnotationRef::Dimension(id)),
            style: doc.style_override(AnnotationRef::Dimension(id)),
        })
        .collect()
}

/// The id of the point of copy `copy` itself that the point of another copy at `local` (in
/// block coordinates) is: the insertion point is the insertion point; a box point is the
/// one of this copy's box that is where `local` is placed now (a mirrored copy's lower left
/// corner is its lower right one), and none if no point of its box is there (a copy turned
/// other than by quarter turns has another box).
fn copy_spot(
    doc: &mut Document,
    copy: InstanceId,
    spot: BlockSpot,
    local: Option<DVec2>,
) -> Option<EntityId> {
    let spot = if spot == BlockSpot::Insert {
        spot
    } else {
        let at = doc.instance(copy)?.apply(local?);
        let same = drift_core::tolerance::same(at.abs().max_element());
        COPY_SPOTS.into_iter().find(|s| {
            *s != BlockSpot::Insert
                && doc
                    .copy_point(copy, *s)
                    .is_some_and(|p| p.distance(at) <= same)
        })?
    };
    doc.block_ref(BlockRef::of_copy(copy, spot))
}

/// Put those of `dims` whose ends were all copied on the copies: `entity` is what an entity
/// became, `copy` what a block copy became, `change` the dimension as the copying changes it
/// (none: it can't be kept). `labels`: their labels where the originals' are.
pub(crate) fn add_dimensions(
    doc: &mut Document,
    dims: &[CopyDim],
    entity: &dyn Fn(EntityId) -> Option<EntityId>,
    copy: &dyn Fn(InstanceId) -> Option<InstanceId>,
    change: &dyn Fn(Constraint) -> Option<Constraint>,
    labels: bool,
) -> Vec<(drift_core::ConstraintId, drift_core::ConstraintId)> {
    let mut made = Vec::new();
    'dims: for d in dims {
        let mut to: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for (e, of) in &d.ends {
            let new = match of {
                None => entity(*e),
                // (A block of the same name in another drawing may be drawn otherwise: only
                // on a curve that is the same there.)
                Some((of, _, local)) if of.spot.of_copy() => {
                    copy(of.copy).and_then(|copy| copy_spot(doc, copy, of.spot, *local))
                }
                Some((of, shape, _)) => copy(of.copy).and_then(|copy| {
                    let there = doc.block_curve(copy, of.curve).map(|i| i.shape);
                    (there.is_some() && there == *shape)
                        .then(|| doc.block_ref(BlockRef { copy, ..*of }))
                        .flatten()
                }),
            };
            let Some(new) = new else { continue 'dims };
            to.insert(*e, new);
        }
        // (An angle follows its lines' order, so the change comes after.)
        let Some(c) = change(d.c.map_entities(|e| to[&e])) else {
            continue;
        };
        let Ok(new) = doc.add_constraint(c) else {
            continue;
        };
        if labels && let Some(p) = d.placement {
            let _ = doc.set_placement(new, p);
        }
        for (end, start) in d.ext.into_iter().enumerate() {
            if labels && start.is_some() {
                let _ = doc.set_extension_start(new, end, start);
            }
        }
        if labels && d.spot.is_some() {
            let _ = doc.set_label_spot(new, d.spot);
        }
        if d.note.is_some() {
            doc.set_dim_note(new, d.note.clone());
        }
        doc.set_shown(AnnotationRef::Dimension(new), d.shown);
        doc.set_style_override(AnnotationRef::Dimension(new), d.style);
        made.push((d.id, new));
    }
    made
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use drift_core::{Block, BlockId, BlockItem, ConstraintId, Instance, LayerId};

    use super::*;
    use crate::editor::Pointer;
    use crate::tools::{DimensionTool, Input, Modifiers, Tool};

    const TOL: f64 = 2.0;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn item(shape: Shape) -> BlockItem {
        BlockItem {
            hidden: false,
            under: false,
            shape,
            style: drift_core::LineKind::Solid,
            appearance: Default::default(),
        }
    }

    /// A table 200 by 100 (its curves: bottom, right, top, left, a round sink, a quarter arc
    /// at the lower left, a lone point), a copy of it at (1000, 500), and a vertical sketch
    /// line at x = 0 from (0, 0) to (0, 800).
    fn setup() -> (Editor, BlockId, InstanceId, EntityId) {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(v(0.0, 0.0));
        let b = ed.doc.add_point(v(0.0, 800.0));
        let line = ed.doc.add_line(a, b).unwrap();
        let side = |a, b| item(Shape::Line { a, b });
        let block = ed.doc.add_block(Block {
            name: "Table".into(),
            items: vec![
                side(v(0.0, 0.0), v(200.0, 0.0)),
                side(v(200.0, 0.0), v(200.0, 100.0)),
                side(v(200.0, 100.0), v(0.0, 100.0)),
                side(v(0.0, 100.0), v(0.0, 0.0)),
                item(Shape::Circle {
                    center: v(140.0, 50.0),
                    radius: 20.0,
                }),
                item(Shape::Arc {
                    center: v(40.0, 40.0),
                    radius: 20.0,
                    start: 0.0,
                    sweep: std::f64::consts::FRAC_PI_2,
                }),
                item(Shape::Point(v(100.0, 80.0))),
            ],
            ..Default::default()
        });
        let copy = ed
            .doc
            .add_instance(Instance::new(block, v(1000.0, 500.0)))
            .unwrap();
        ed.commit("Setup");
        (ed, block, copy, line)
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

    fn value(ed: &Editor, id: ConstraintId) -> f64 {
        ed.dimension_value(id).unwrap()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// A dimension of the table's bottom edge, and one from the line to its lower left
    /// corner.
    fn two(ed: &mut Editor) -> (ConstraintId, ConstraintId) {
        let edge = dimension(ed, &[v(1040.0, 500.0), v(950.0, 450.0)]);
        let gap = dimension(ed, &[v(0.0, 200.0), v(1000.0, 500.0), v(500.0, 600.0)]);
        (edge, gap)
    }

    #[test]
    fn the_tool_dimensions_a_copys_geometry_as_references() {
        let (mut ed, _, _, _) = setup();
        let entities = ed.doc.len();
        let edge = dimension(&mut ed, &[v(1040.0, 500.0), v(1100.0, 450.0)]);
        assert!(near(value(&ed, edge), 200.0));
        assert!(ed.doc.is_driven(edge));
        assert!(ed.out.pending_edit.is_none(), "no value to type");
        assert!(ed.doc.placement(edge).is_some());
        // Sketch line to a corner; corner to a midpoint; two edges of one copy; circles.
        let gap = dimension(&mut ed, &[v(0.0, 200.0), v(1000.0, 500.0), v(500.0, 600.0)]);
        assert!(near(value(&ed, gap), 1000.0));
        let mid = dimension(
            &mut ed,
            &[v(1000.0, 500.0), v(1100.0, 600.0), v(1050.0, 640.0)],
        );
        assert!(near(value(&ed, mid), 100.0), "{}", value(&ed, mid));
        let apart = dimension(
            &mut ed,
            &[v(1040.0, 500.0), v(1040.0, 600.0), v(950.0, 550.0)],
        );
        assert!(near(value(&ed, apart), 100.0));
        let sink = dimension(&mut ed, &[v(1140.0, 570.0), v(1140.0, 640.0)]);
        assert!(near(value(&ed, sink), 40.0));
        let round = dimension(
            &mut ed,
            &[
                v(1040.0, 540.0) + DVec2::from_angle(0.6) * 20.0,
                v(1040.0, 460.0),
            ],
        );
        assert!(matches!(
            ed.doc.constraint(round),
            Some(Constraint::Radius { .. })
        ));
        assert!(near(value(&ed, round), 20.0));
        let centre = dimension(
            &mut ed,
            &[v(1140.0, 550.0), v(1000.0, 500.0), v(1070.0, 480.0)],
        );
        assert!(near(value(&ed, centre), 140.0), "{}", value(&ed, centre));
        // (The lone point too.)
        let lone = dimension(
            &mut ed,
            &[v(1100.0, 580.0), v(1000.0, 500.0), v(1050.0, 480.0)],
        );
        assert!(near(value(&ed, lone), 100.0));
        // Each its own undo step; nothing was added to the drawing but dimensions.
        assert_eq!(ed.doc.len(), entities);
        assert_eq!(ed.doc.constraint_count(), 8);
        assert!(ed.doc.constraints().all(|(id, _)| ed.doc.is_driven(id)));
        for left in (0..8).rev() {
            assert!(ed.undo());
            assert_eq!(ed.doc.constraint_count(), left);
        }
        for _ in 0..8 {
            assert!(ed.redo());
        }
        assert!(near(value(&ed, gap), 1000.0));
    }

    /// A lamp: a round shade of radius 20 at (50, 50) off its insertion point, so its box
    /// runs (30, 30) to (70, 70); a copy of it at (2000, 0).
    fn lamp(ed: &mut Editor) -> InstanceId {
        ed.doc.begin();
        let block = ed.doc.add_block(Block {
            name: "Lamp".into(),
            items: vec![item(Shape::Circle {
                center: v(50.0, 50.0),
                radius: 20.0,
            })],
            ..Default::default()
        });
        let copy = ed
            .doc
            .add_instance(Instance::new(block, v(2000.0, 0.0)))
            .unwrap();
        ed.commit("Lamp");
        copy
    }

    /// The spots of copies dimension `id` is on.
    fn spots(ed: &Editor, id: ConstraintId) -> Vec<BlockSpot> {
        ed.doc
            .constraint(id)
            .unwrap()
            .entities()
            .filter_map(|e| ed.doc.block_ref_of(e))
            .map(|r| r.spot)
            .collect()
    }

    #[test]
    fn a_copys_box_and_insertion_point_are_dimension_ends() {
        let (mut ed, _, table, _) = setup();
        lamp(&mut ed);
        let entities = ed.doc.len();
        // The lamp's insertion point to its box's lower left corner.
        let corner = dimension(&mut ed, &[v(2000.0, 0.0), v(2030.0, 30.0), v(2100.0, 0.0)]);
        // (The label off to the right: how far up.)
        assert!(near(value(&ed, corner), 30.0), "{}", value(&ed, corner));
        assert_eq!(spots(&ed, corner), [BlockSpot::Insert, BlockSpot::Corner1]);
        assert!(ed.doc.is_driven(corner) && ed.doc.measures_block_copy(corner));
        // The table's box middle to the middle of the lamp's box's left side.
        let middle = dimension(
            &mut ed,
            &[v(1100.0, 550.0), v(2030.0, 50.0), v(1500.0, 700.0)],
        );
        assert_eq!(spots(&ed, middle), [BlockSpot::BoxCentre, BlockSpot::Side4]);
        assert!(near(value(&ed, middle), 930.0), "{}", value(&ed, middle));
        // Its upper right corner and the middle of its top.
        let top = dimension(
            &mut ed,
            &[v(2070.0, 70.0), v(2050.0, 70.0), v(2060.0, 120.0)],
        );
        assert_eq!(spots(&ed, top), [BlockSpot::Corner3, BlockSpot::Side3]);
        assert!(near(value(&ed, top), 20.0));
        // Nothing but dimensions was added; each is one undo step.
        assert_eq!(ed.doc.len(), entities);
        assert_eq!(ed.doc.constraint_count(), 3);
        assert!(ed.undo());
        assert_eq!(ed.doc.constraint_count(), 2);
        assert!(ed.redo());
        let _ = table;
    }

    #[test]
    fn a_curves_own_point_or_middle_wins_over_the_box_in_the_same_place() {
        let (mut ed, _, table, _) = setup();
        let lamp = lamp(&mut ed);
        let at = |ed: &Editor, p| ed.copy_geometry_at(p, TOL, 4.0 * TOL).map(|h| h.of);
        // The table's insertion point and box corner are its outline's corner.
        let hit = at(&ed, v(1000.0, 500.0)).unwrap();
        assert!(!hit.spot.of_copy() && hit.copy == table, "{hit:?}");
        let hit = at(&ed, v(1200.0, 600.0)).unwrap();
        assert!(!hit.spot.of_copy(), "{hit:?}");
        // The middle of its box's bottom is the middle of its bottom line.
        let hit = ed
            .copy_geometry_at(v(1100.0, 500.0), TOL, 4.0 * TOL)
            .unwrap();
        assert!(hit.midpoint && hit.of.spot == BlockSpot::Curve, "{hit:?}");
        // The lamp's box middle is its shade's centre.
        let hit = at(&ed, v(2050.0, 50.0)).unwrap();
        assert_eq!(hit.spot, BlockSpot::Centre);
        // The middle of the box's bottom is on the shade: the middle before the curve.
        assert_eq!(
            at(&ed, v(2050.0, 30.0)),
            Some(BlockRef::of_copy(lamp, BlockSpot::Side1))
        );
        // Off the table's own points, its box's middle.
        assert_eq!(
            at(&ed, v(1100.0, 550.0)),
            Some(BlockRef::of_copy(table, BlockSpot::BoxCentre))
        );
    }

    #[test]
    fn box_dimensions_follow_the_copy_its_block_and_its_angle() {
        let (mut ed, block, _, _) = setup();
        let lamp = lamp(&mut ed);
        let corner = dimension(&mut ed, &[v(2000.0, 0.0), v(2030.0, 30.0), v(2100.0, 0.0)]);
        let set = |ed: &mut Editor, f: &dyn Fn(&mut Instance)| {
            let mut i = *ed.doc.instance(lamp).unwrap();
            f(&mut i);
            ed.doc.begin();
            ed.doc.set_instance(lamp, i).unwrap();
            assert!(ed.commit("Change"));
        };
        // (How far up, as the label is to the right.)
        set(&mut ed, &|i| i.at += v(500.0, 500.0));
        assert!(near(value(&ed, corner), 30.0));
        assert_eq!(
            ed.doc.constraint(corner).unwrap().value(),
            Some(value(&ed, corner))
        );
        // Twice the size: the box twice as far from the insertion point.
        set(&mut ed, &|i| i.scale = 2.0);
        assert!(near(value(&ed, corner), 60.0));
        // Turned a half turn: the box is on the other side; its lower left corner is now
        // (-140, -140) off the insertion point.
        set(&mut ed, &|i| i.angle = 180.0);
        assert!(near(value(&ed, corner), 140.0), "{}", value(&ed, corner));
        assert!(ed.undo());
        assert!(near(value(&ed, corner), 60.0));
        // Showing another block keeps what is on the box and insertion point (the table's
        // box: its lower left corner is the insertion point).
        ed.selected_instances = [lamp].into();
        ed.replace_block(block);
        assert_eq!(ed.doc.constraint_count(), 1);
        assert!(near(value(&ed, corner), 0.0), "{}", value(&ed, corner));
        assert!(ed.undo());
        assert!(near(value(&ed, corner), 60.0));
        // Deleting the copy takes it; undo brings it back.
        ed.selected_instances = [lamp].into();
        ed.delete_selection();
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(ed.undo());
        assert!(near(value(&ed, corner), 60.0));
    }

    #[test]
    fn exploding_keeps_box_dimensions_on_a_drawn_point_there() {
        let (mut ed, _, table, line) = setup();
        // The line to the table's insertion point (its outline's corner: picked off the
        // box by hand, as hovering takes the outline's), and to its box middle (nothing is
        // drawn there).
        let start = match ed.doc.get(line).unwrap().kind {
            drift_core::EntityKind::Line { a, .. } => a,
            _ => panic!("not a line"),
        };
        let mut put = |spot| {
            let to = ed.doc.block_ref(BlockRef::of_copy(table, spot)).unwrap();
            ed.doc.begin();
            let c = ed
                .doc
                .add_constraint(Constraint::Distance {
                    a: start,
                    b: to,
                    value: 1.0,
                })
                .unwrap();
            ed.doc.set_driven(c, true).unwrap();
            ed.commit("Dimension");
            c
        };
        let insert = put(BlockSpot::Insert);
        let middle = put(BlockSpot::BoxCentre);
        assert!(near(value(&ed, insert), v(1000.0, 500.0).length()));
        ed.selected_instances = [table].into();
        ed.explode_selected();
        // The first is on the outline's corner now; the second had nothing to go to.
        assert!(ed.doc.constraint(middle).is_none());
        let c = ed.doc.constraint(insert).unwrap();
        assert!(c.entities().all(|e| ed.doc.contains(e)));
        assert!(ed.doc.is_driven(insert));
        assert!(near(value(&ed, insert), v(1000.0, 500.0).length()));
        assert!(ed.undo());
        assert!(ed.doc.measures_block_copy(middle));
    }

    /// A driven aligned distance between two points of copy `copy` itself.
    fn between(ed: &mut Editor, copy: InstanceId, a: BlockSpot, b: BlockSpot) -> ConstraintId {
        let a = ed.doc.block_ref(BlockRef::of_copy(copy, a)).unwrap();
        let b = ed.doc.block_ref(BlockRef::of_copy(copy, b)).unwrap();
        ed.doc.begin();
        let c = ed
            .doc
            .add_constraint(Constraint::Distance { a, b, value: 1.0 })
            .unwrap();
        ed.doc.set_driven(c, true).unwrap();
        ed.commit("Dimension");
        c
    }

    #[test]
    fn a_mirror_image_measures_the_image_of_the_box_point() {
        let (mut ed, _, _, line) = setup();
        let lamp = lamp(&mut ed);
        // Insertion point (2000, 0) to the box's lower left corner (2030, 30).
        let d = between(&mut ed, lamp, BlockSpot::Insert, BlockSpot::Corner1);
        assert!(near(value(&ed, d), 30.0 * 2f64.sqrt()));
        // Mirrored about x = 0: the image of that corner is the image box's lower right.
        ed.mirror_with(&[], &[lamp], line, &Default::default())
            .unwrap();
        let new = ed
            .doc
            .constraints()
            .map(|(id, _)| id)
            .find(|id| *id != d)
            .expect("the image's dimension");
        assert_eq!(spots(&ed, new), [BlockSpot::Insert, BlockSpot::Corner2]);
        assert!(
            near(value(&ed, new), 30.0 * 2f64.sqrt()),
            "{}",
            value(&ed, new)
        );
    }

    #[test]
    fn a_turned_copy_measures_its_box_only_by_quarter_turns() {
        let (mut ed, _, _, _) = setup();
        let lamp = lamp(&mut ed);
        between(&mut ed, lamp, BlockSpot::Insert, BlockSpot::Corner1);
        // Eight about the origin: every other one a quarter turn on.
        ed.circular_array_with(&[], &[lamp], &Default::default(), 8, v(0.0, 0.0), 360.0)
            .unwrap();
        let lamps = ed.doc.instance(lamp).unwrap().block;
        let mut quarter = 0;
        for (copy, i) in ed.doc.instances().filter(|(_, i)| i.block == lamps) {
            let on: Vec<ConstraintId> = ed
                .doc
                .constraints()
                .filter(|(_, c)| {
                    c.entities()
                        .any(|e| ed.doc.block_ref_of(e).is_some_and(|r| r.copy == copy))
                })
                .map(|(id, _)| id)
                .collect();
            let turns = i.angle.rem_euclid(360.0) / 90.0;
            if (turns - turns.round()).abs() < 1e-9 {
                assert_eq!(on.len(), 1, "a copy at {}°", i.angle);
                assert!(near(value(&ed, on[0]), 30.0 * 2f64.sqrt()));
                quarter += 1;
            } else {
                assert!(on.is_empty(), "a copy at {}° has another box", i.angle);
            }
        }
        assert!(quarter >= 2, "{quarter}");
    }

    #[test]
    fn a_line_middle_wins_over_the_box_side_whatever_the_rounding() {
        let (mut ed, _, table, _) = setup();
        for (k, at) in [
            v(1000.1, 500.3),
            v(1234.567, -89.01),
            v(-7.3, 0.7),
            v(98765.4321, 1234.5678),
        ]
        .into_iter()
        .enumerate()
        {
            for angle in [0.0, 90.0, 180.0, 270.0] {
                let mut i = *ed.doc.instance(table).unwrap();
                i.at = at;
                i.angle = angle;
                ed.doc.begin();
                ed.doc.set_instance(table, i).unwrap();
                ed.commit("Place");
                // Right on each side's middle as the box has it (each a side's middle).
                for side in [
                    BlockSpot::Side1,
                    BlockSpot::Side2,
                    BlockSpot::Side3,
                    BlockSpot::Side4,
                ] {
                    let p = ed.doc.copy_point(table, side).unwrap();
                    let hit = ed.copy_geometry_at(p, TOL, 4.0 * TOL).unwrap();
                    assert!(
                        hit.midpoint && hit.of.spot == BlockSpot::Curve,
                        "{k} at {angle}°, {side:?}: {hit:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn copies_of_a_copy_take_its_box_dimensions() {
        let (mut ed, _, _, _) = setup();
        let lamp = lamp(&mut ed);
        dimension(&mut ed, &[v(2000.0, 0.0), v(2070.0, 70.0), v(2100.0, 0.0)]);
        ed.selected_instances = [lamp].into();
        ed.duplicate_selection();
        assert_eq!(ed.doc.constraint_count(), 2);
        assert!(
            ed.doc
                .constraints()
                .all(|(id, _)| ed.doc.is_driven(id) && near(value(&ed, id), 70.0))
        );
        // And into another drawing.
        let text = ed.copy_selection().unwrap();
        let mut other = Editor::default();
        other.paste(&text, None).unwrap();
        assert_eq!(other.doc.constraint_count(), 1);
    }

    #[test]
    fn what_is_pointed_at_lights_up_and_pointing_is_no_edit() {
        let (mut ed, _, copy, line) = setup();
        let (revision, depth, entities) =
            (ed.doc.revision(), ed.history.undo_depth(), ed.doc.len());
        let before = ed.doc.clone();
        let mut tool = DimensionTool::default();
        tool.handle(Input::Hover(Pointer::new(v(1040.0, 501.0), TOL)), &mut ed);
        let lit = ed.hovered.expect("the copy's edge");
        assert_eq!(
            ed.doc.block_ref_of(lit),
            Some(BlockRef {
                copy,
                curve: 0,
                spot: BlockSpot::Curve
            })
        );
        ed.sync();
        assert_eq!(ed.hovered, Some(lit), "it stays lit");
        let items = ed.items_tagged(false, false);
        let shown: Vec<_> = items.iter().filter(|t| t.entity == Some(lit)).collect();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].item.emphasis, Emphasis::Hovered);
        // (And in the frame's own lists.)
        let mut cache = crate::frame_items::ItemsCache::default();
        assert_eq!(cache.prepare(&ed, false, false, None), vec![shown[0].item]);
        // The drawing is what it was.
        assert_eq!(ed.doc, before);
        assert_eq!(ed.doc.revision(), revision);
        assert_eq!(ed.history.undo_depth(), depth);
        assert_eq!(ed.doc.len(), entities);
        assert!(!ed.doc.contains(lit));
        assert!(ed.doc.iter().all(|(id, _)| id != lit));
        assert!(ed.doc.block_refs_in_use().is_empty());
        // The same edge is the same id; a midpoint is marked by its line.
        tool.handle(Input::Hover(Pointer::new(v(1030.0, 501.0), TOL)), &mut ed);
        assert_eq!(ed.hovered, Some(lit));
        tool.handle(Input::Hover(Pointer::new(v(1100.0, 500.2), TOL)), &mut ed);
        assert_eq!(ed.hovered_midpoint, Some(lit));
        // Sketch geometry as near wins.
        tool.handle(Input::Hover(Pointer::new(v(0.5, 300.0), TOL)), &mut ed);
        assert_eq!(ed.hovered, Some(line));
        // A hidden copy isn't pointed at, nor is one outside what is being edited.
        ed.set_layers_visible(&[(LayerId::DEFAULT, false)], "Hide");
        tool.handle(Input::Hover(Pointer::new(v(1040.0, 501.0), TOL)), &mut ed);
        assert_eq!(ed.hovered, None);
    }

    #[test]
    fn dimensions_follow_the_copy() {
        let (mut ed, block, copy, _) = setup();
        let (edge, gap) = two(&mut ed);
        let set = |ed: &mut Editor, f: &dyn Fn(&mut Instance)| {
            let mut i = *ed.doc.instance(copy).unwrap();
            f(&mut i);
            ed.doc.begin();
            ed.doc.set_instance(copy, i).unwrap();
            assert!(ed.commit("Change"));
        };
        set(&mut ed, &|i| i.at.x += 300.0);
        assert!(near(value(&ed, gap), 1300.0) && near(value(&ed, edge), 200.0));
        // Saved values follow too, and undo takes them back.
        assert_eq!(ed.doc.constraint(gap).unwrap().value(), Some(1300.0));
        assert!(ed.undo());
        assert!(near(value(&ed, gap), 1000.0));
        assert!(ed.redo());
        assert!(near(value(&ed, gap), 1300.0));
        set(&mut ed, &|i| i.scale = 2.0);
        assert!(near(value(&ed, edge), 400.0));
        set(&mut ed, &|i| i.angle = 90.0);
        assert!(near(value(&ed, edge), 400.0) && near(value(&ed, gap), 1300.0));
        // Mirrored: every end is where the block's own end is drawn.
        set(&mut ed, &|i| i.mirror = true);
        let i = *ed.doc.instance(copy).unwrap();
        for (spot, at) in [
            (BlockSpot::Start, v(60.0, 40.0)),
            (BlockSpot::End, v(40.0, 60.0)),
        ] {
            let id = ed
                .doc
                .block_ref(BlockRef {
                    copy,
                    curve: 5,
                    spot,
                })
                .unwrap();
            assert!(ed.doc.point(id).unwrap().distance(i.apply(at)) < 1e-9);
        }
        let arc = ed
            .doc
            .block_ref(BlockRef {
                copy,
                curve: 5,
                spot: BlockSpot::Curve,
            })
            .unwrap();
        let (Some(Shape::Arc { sweep, .. }), Shape::Arc { sweep: want, .. }) = (
            ed.doc.shape(arc),
            i.apply_shape(&ed.doc.block(block).unwrap().items[5].shape),
        ) else {
            panic!("arcs");
        };
        assert!(near(sweep, want), "the same quarter, not the other three");
        // Its layer too (a sheet's view hides what is on a hidden layer).
        ed.doc.begin();
        let layer = ed.doc.add_layer(drift_core::Layer::new("Furniture"));
        ed.commit("Layer");
        set(&mut ed, &|i| i.layer = layer);
        assert_eq!(ed.doc.get(arc).unwrap().layer, layer);
        ed.doc.begin();
        ed.doc.remove_layer(layer).unwrap();
        ed.commit("Delete layer");
        assert_eq!(ed.doc.get(arc).unwrap().layer, LayerId::DEFAULT);
        assert!(ed.undo());
        assert_eq!(ed.doc.get(arc).unwrap().layer, layer);
    }

    #[test]
    fn deleting_the_copy_takes_its_dimensions_and_undo_brings_them_back() {
        let (mut ed, _, copy, line) = setup();
        let (edge, gap) = two(&mut ed);
        let before = ed.doc.clone();
        ed.doc.begin();
        ed.doc.remove_instance(copy);
        ed.commit("Delete");
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(ed.undo());
        assert_eq!(ed.doc, before);
        assert!(near(value(&ed, edge), 200.0) && near(value(&ed, gap), 1000.0));
        assert!(ed.redo());
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(ed.undo());
        // Deleting the sketch end takes the one on it.
        ed.selection = [line].into();
        ed.delete_selection();
        assert!(ed.doc.constraint(gap).is_none() && ed.doc.constraint(edge).is_some());
        assert!(ed.undo());
        assert_eq!(ed.doc, before);
    }

    #[test]
    fn editing_the_block_keeps_dimensions_on_the_curves_that_stay() {
        let (mut ed, block, copy, _) = setup();
        let (edge, gap) = two(&mut ed);
        let sink = dimension(&mut ed, &[v(1140.0, 570.0), v(1140.0, 640.0)]);
        let depth_of = |ed: &Editor| ed.doc.block(block).unwrap().items.len();
        ed.edit_block(copy);
        // The right end out by 50, and the left side deleted.
        let at = |ed: &Editor, p: DVec2| {
            ed.doc
                .iter()
                .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Point(q) if q == p))
                .map(|(id, _)| id)
                .unwrap()
        };
        let line_at = |ed: &Editor, a: DVec2, b: DVec2| {
            ed.doc
                .iter()
                .find(|(id, _)| {
                    matches!(ed.doc.shape(*id), Some(Shape::Line { a: p, b: q })
                        if (p, q) == (a, b) || (p, q) == (b, a))
                })
                .map(|(id, _)| id)
                .unwrap()
        };
        let corner = at(&ed, v(1200.0, 500.0));
        ed.doc.begin();
        ed.doc.set_point(corner, v(1250.0, 500.0)).unwrap();
        ed.commit("Stretch");
        let left = line_at(&ed, v(1000.0, 600.0), v(1000.0, 500.0));
        ed.selection = [left].into();
        ed.delete_selection();
        ed.finish_block_edit();
        assert_eq!(depth_of(&ed), 6);
        assert!(near(value(&ed, edge), 250.0) && near(value(&ed, gap), 1000.0));
        // The sink is still the sink, though it is now the block's fourth curve.
        assert!(near(value(&ed, sink), 40.0));
        assert_eq!(ed.doc.block(block).unwrap().curve_index(4), Some(3));
        // Deleting a measured curve in the block takes its dimension, and only that.
        ed.edit_block(copy);
        let circle = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, drift_core::EntityKind::Circle { .. }))
            .unwrap()
            .0;
        ed.selection = [circle].into();
        ed.delete_selection();
        assert!(ed.doc.constraint(sink).is_some(), "until editing finishes");
        ed.finish_block_edit();
        assert!(ed.doc.constraint(sink).is_none());
        assert!(near(value(&ed, edge), 250.0));
        assert!(ed.undo());
        assert!(near(value(&ed, sink), 40.0));
    }

    #[test]
    fn making_unique_keeps_and_replacing_drops() {
        let (mut ed, block, copy, _) = setup();
        let (edge, gap) = two(&mut ed);
        ed.selected_instances = [copy].into();
        ed.make_unique().unwrap();
        assert!(near(value(&ed, edge), 200.0) && near(value(&ed, gap), 1000.0));
        ed.selected_instances = [copy].into();
        ed.replace_block(block);
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(ed.undo());
        assert!(near(value(&ed, edge), 200.0));
        // Turning a copy into geometry: they measure that, still as references.
        ed.selected_instances = [copy].into();
        ed.explode_selected();
        assert!(near(value(&ed, edge), 200.0) && near(value(&ed, gap), 1000.0));
        assert!(ed.doc.is_driven(edge) && !ed.doc.measures_block_copy(edge));
        assert!(
            ed.doc
                .constraint(edge)
                .unwrap()
                .entities()
                .all(|e| ed.doc.contains(e))
        );
        // Now it could drive.
        ed.set_driven(edge, false).unwrap();
        assert!(ed.undo() && ed.undo());
        assert!(ed.doc.measures_block_copy(edge));
        assert!(near(value(&ed, gap), 1000.0));
    }

    /// Another size of a library door is drawn with the same curves: what is measured on the
    /// copy stays, and reads the new size. One drawn with others loses it, as any other
    /// block does.
    #[test]
    fn another_library_size_keeps_the_dimensions_on_a_copy() {
        use crate::library::{INCH, entry};
        let mut ed = Editor::default();
        ed.doc.set_units(drift_core::Units::architectural());
        let size = |name: &str| entry(name).unwrap();
        let place = |ed: &mut Editor, name: &str, at: DVec2| {
            ed.place_library(size(name), at, 0.0, false);
            let copy = ed.doc.instances().map(|(id, _)| id).max().unwrap();
            ed.selected_instances = [copy].into();
        };
        // The door's clear width, jamb to jamb.
        place(&mut ed, "Door – Single Swing – 36\"", DVec2::ZERO);
        let wide = dimension(
            &mut ed,
            &[
                v(0.0, 2.0 * INCH),
                v(36.0 * INCH, 2.0 * INCH),
                v(18.0 * INCH, 20.0 * INCH),
            ],
        );
        assert!(near(value(&ed, wide), 36.0 * INCH), "{}", value(&ed, wide));
        let steps = ed.history.undo_depth();
        ed.replace_with_library(size("Door – Single Swing – 28\""));
        assert_eq!(ed.history.undo_depth(), steps + 1);
        assert_eq!(ed.doc.constraint_count(), 1);
        assert!(near(value(&ed, wide), 28.0 * INCH), "{}", value(&ed, wide));
        assert!(ed.undo());
        assert!(near(value(&ed, wide), 36.0 * INCH));
        assert!(ed.redo());
        assert!(near(value(&ed, wide), 28.0 * INCH));
        // A wide bifold has two pairs of panels, a narrow one one.
        ed.doc = Default::default();
        place(&mut ed, "Door – Bifold – 36\"", DVec2::ZERO);
        let bifold = dimension(
            &mut ed,
            &[
                v(0.0, 2.0 * INCH),
                v(36.0 * INCH, 2.0 * INCH),
                v(18.0 * INCH, 20.0 * INCH),
            ],
        );
        assert!(ed.doc.constraint(bifold).is_some());
        ed.replace_with_library(size("Door – Bifold – 30\""));
        assert!(near(value(&ed, bifold), 30.0 * INCH));
        ed.replace_with_library(size("Door – Bifold – 60\""));
        assert_eq!(ed.doc.constraint_count(), 0);
    }

    #[test]
    fn copies_of_a_copy_take_its_dimensions() {
        let (mut ed, _, copy, line) = setup();
        let (edge, gap) = two(&mut ed);
        // Alone: those wholly on it.
        ed.selected_instances = [copy].into();
        ed.duplicate_selection();
        assert_eq!(ed.doc.constraint_count(), 3);
        // (The new one is on the new copy.)
        let new = ed
            .doc
            .constraints()
            .map(|(id, _)| id)
            .find(|id| *id != edge && *id != gap)
            .unwrap();
        let on = |ed: &Editor, id| -> BTreeSet<InstanceId> {
            ed.doc
                .constraint(id)
                .unwrap()
                .entities()
                .filter_map(|e| ed.doc.block_ref_of(e))
                .map(|r| r.copy)
                .collect()
        };
        assert!(!on(&ed, new).contains(&copy));
        assert!(ed.doc.is_driven(new) && near(value(&ed, new), 200.0));
        assert!(ed.undo());
        // With the line: both. Pasted into another drawing, too.
        ed.selected_instances = [copy].into();
        ed.selection = [line].into();
        let text = ed.copy_selection().unwrap();
        ed.paste(&text, Some(v(5000.0, 0.0))).unwrap();
        assert_eq!(ed.doc.constraint_count(), 4);
        let mut other = Editor::default();
        other.paste(&text, None).unwrap();
        assert_eq!(other.doc.constraint_count(), 2);
        let mut values: Vec<f64> = other
            .doc
            .constraints()
            .map(|(id, _)| value(&other, id))
            .collect();
        values.sort_by(f64::total_cmp);
        assert!(
            near(values[0], 200.0) && near(values[1], 1000.0),
            "{values:?}"
        );
        assert!(ed.undo());
        // An array and a mirror image.
        ed.linear_array_with(&[], &[copy], &Default::default(), 3, v(0.0, 700.0))
            .unwrap();
        assert_eq!(ed.doc.constraint_count(), 4);
        assert!(ed.undo());
        ed.mirror_with(&[], &[copy], line, &Default::default())
            .unwrap();
        assert!(ed.doc.constraint_count() >= 3);
        assert!(
            ed.doc
                .constraints()
                .filter(|(id, _)| *id != gap)
                .all(|(id, _)| near(value(&ed, id), 200.0)
                    || !ed.doc.measures_block_copy(id)
                    || near(value(&ed, id), 1000.0))
        );
    }

    #[test]
    fn they_never_drive_and_take_no_relations() {
        let (mut ed, _, copy, line) = setup();
        let (edge, gap) = two(&mut ed);
        assert!(ed.set_driven(edge, false).is_err());
        assert!(ed.set_dimension_text(edge, "300").is_err());
        assert!(ed.type_dimension_text(gap, "W").is_err());
        assert!(ed.set_dimension(edge, 300.0).is_err());
        let id = ed
            .doc
            .block_ref(BlockRef {
                copy,
                curve: 0,
                spot: BlockSpot::Curve,
            })
            .unwrap();
        for c in [
            Constraint::Horizontal { line: id },
            Constraint::Parallel { a: id, b: line },
        ] {
            assert!(ed.add_constraints("Relate", &[c]).is_err());
        }
        // Nor geometry: no line from it, and it isn't moved.
        let end = match ed.doc.get(id).unwrap().kind {
            drift_core::EntityKind::Line { a, .. } => a,
            _ => panic!("not a line"),
        };
        let own = ed.doc.iter().next().unwrap().0;
        assert!(ed.doc.add_line(own, end).is_err());
        assert!(ed.doc.add_circle(end, 5.0).is_err());
        assert!(ed.doc.set_point(end, v(0.0, 0.0)).is_err());
        // The solver sees none of it: the line is as free as without them, and the copy
        // stays where it is.
        let dof = ed.analysis().dof;
        assert!(ed.undo() && ed.undo());
        ed.sync();
        assert_eq!(ed.analysis().dof, dof);
        assert!(ed.redo() && ed.redo());
        let (a, _) = match ed.doc.get(line).unwrap().kind {
            drift_core::EntityKind::Line { a, b } => (a, b),
            _ => panic!("not a line"),
        };
        let was = *ed.doc.instance(copy).unwrap();
        ed.doc.begin();
        ed.doc.set_point(a, v(-100.0, 0.0)).unwrap();
        assert!(ed.commit("Move"));
        assert_eq!(ed.doc.point(a).unwrap(), v(-100.0, 0.0));
        assert_eq!(*ed.doc.instance(copy).unwrap(), was);
        // It can't be picked.
        ed.selection = [id].into();
        ed.sync();
        assert!(ed.selection.is_empty());
    }

    #[test]
    fn they_save_and_open() {
        let (mut ed, block, copy, _) = setup();
        let (edge, gap) = two(&mut ed);
        // (With a curve whose lasting id isn't its place.)
        ed.doc.begin();
        let mut b = ed.doc.block(block).unwrap().clone();
        let before = b.clone();
        b.items.remove(3);
        let ids: Vec<Option<u32>> = [0, 1, 2, 4, 5, 6].map(Some).into();
        b.set_curve_ids(&before, &ids);
        ed.doc.set_block(block, b);
        ed.commit("Edit");
        let sink = dimension(&mut ed, &[v(1140.0, 570.0), v(1140.0, 640.0)]);
        let text = drift_io::save(&ed.doc, &Default::default());
        let (doc, _) = drift_io::load(&text).unwrap();
        assert_eq!(doc, ed.doc);
        assert_eq!(drift_io::save(&doc, &Default::default()), text);
        let mut ed = Editor::new(doc);
        assert!(near(value(&ed, edge), 200.0));
        assert!(near(value(&ed, sink), 40.0));
        assert!(ed.doc.is_driven(gap) && ed.doc.measures_block_copy(gap));
        // It still follows.
        let mut i = *ed.doc.instance(copy).unwrap();
        i.at.x += 10.0;
        ed.doc.begin();
        ed.doc.set_instance(copy, i).unwrap();
        ed.commit("Move");
        assert!(near(value(&ed, gap), 1010.0));

        // A file whose copy is gone, or whose dimension says it drives, still opens.
        let gone = text.replace("\"copy\":\"i", "\"copy\":\"i99");
        let (doc, _, notes) = drift_io::load_with_notes(&gone).unwrap();
        assert_eq!(doc.constraint_count(), 0);
        assert!(notes.len() >= 3, "{notes:?}");
        let driving = text.replace(",\"driven\":true", "");
        let (doc, _) = drift_io::load(&driving).unwrap();
        assert!(doc.constraints().all(|(id, _)| doc.is_driven(id)));
    }

    /// #607: a copy's own values (and its type) are followed too.
    #[test]
    fn dimensions_follow_a_copys_values() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(v(0.0, 0.0));
        let b = ed.doc.add_point(v(600.0, 0.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Bar");
        ed.add_constraints("Level", &[Constraint::Horizontal { line }])
            .unwrap();
        let size = ed
            .add_dimension(Constraint::Distance { a, b, value: 600.0 }, None)
            .unwrap();
        ed.type_dimension_text(size, "Width").unwrap();
        ed.selection = [line].into();
        let copy = ed.make_block("Bar").unwrap();
        let of = |spot| BlockRef {
            copy,
            curve: 0,
            spot,
        };
        let (s, e) = (
            ed.doc.block_ref(of(BlockSpot::Start)).unwrap(),
            ed.doc.block_ref(of(BlockSpot::End)).unwrap(),
        );
        let c = Constraint::Distance {
            a: s,
            b: e,
            value: 1.0,
        };
        let id = ed.add_dimension(c, None).unwrap();
        assert!(near(value(&ed, id), 600.0));
        ed.selected_instances = [copy].into();
        let width = ed.copy_values()[0].variable;
        ed.set_copy_value(width, "900").unwrap();
        assert!(near(value(&ed, id), 900.0));
        ed.reset_copy_values();
        assert!(near(value(&ed, id), 600.0));
        // Editing a parametric block keeps it on its curve.
        ed.edit_block(copy);
        let w = ed.doc.variable_named("Width").unwrap();
        ed.set_variable(w, "700").unwrap();
        ed.finish_block_edit();
        assert!(near(value(&ed, id), 700.0));
        assert!(ed.undo());
        assert!(near(value(&ed, id), 600.0));
    }

    #[test]
    fn an_option_keeps_its_own() {
        let (mut ed, _, copy, _) = setup();
        let (_, gap) = two(&mut ed);
        let sketch = ed.doc.sketch_copy();
        ed.doc.begin();
        ed.doc.remove_instance(copy);
        ed.commit("Delete");
        ed.doc.begin();
        ed.doc.restore_sketch(&sketch);
        ed.commit("Apply");
        assert!(near(value(&ed, gap), 1000.0));
        assert!(ed.doc.same_sketch(&sketch));
        // Into a drawing that never handed the ids out.
        let mut other = Editor::default();
        other.doc.begin();
        other.doc.restore_sketch(&sketch);
        other.commit("Apply");
        assert!(near(value(&other, gap), 1000.0));
    }
}
