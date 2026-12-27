//! Smart Dimension: the dimension type follows the picks and the label position.

use super::picking::{Target, pick_target_or_copy, point_there};
use super::*;

/// What a dimension measures, before its exact type is chosen by where the label goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DimBase {
    /// Two points (or a line's ends): aligned, horizontal or vertical by label position.
    Points(EntityId, EntityId),
    /// A circle (diameter) or an arc (radius).
    Circular(EntityId, bool),
    Angle(EntityId, EntityId),
    PointLine(EntityId, EntityId),
    /// Two concentric circles or arcs: the gap between them.
    RadialGap(EntityId, EntityId),
    /// The angle about a point, up to a whole turn (#805): the corner and a point on each side.
    PointAngle([EntityId; 3]),
}

/// What a row of dimensions goes from and to: a point (or a line's midpoint), or a line
/// (measured square to it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Link {
    Point(EntityId),
    Line(EntityId),
}

/// How a row's dimensions run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    /// Horizontal (or vertical) distances between points; `line` is the label line's
    /// coordinate across them (y for horizontal ones).
    Axis { horizontal: bool, line: f64 },
    /// Distances square to parallel lines (walls), `dir` along them; the labels stand
    /// abreast of `at`.
    Square { dir: DVec2, at: DVec2 },
}

/// A dimension of a row: the model's own, or (on a sheet) the sheet's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RowDim {
    Model(ConstraintId),
    Sheet(drift_core::SheetId, drift_core::SheetAnnotationId),
}

/// Where a row's dimensions go: the model, or a sheet through one of its viewports.
type RowOn = Option<(drift_core::SheetId, crate::sheet_annotations::SheetPort)>;

/// A row of dimensions continuing from the last one placed: chained end to end, each from
/// the entity picked before (as SolidWorks' chain dimensions), or all from the same base
/// (baseline), each a step further out.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    base: Link,
    /// What each dimension of the row went to, and the dimension. Each is its own undo
    /// step: one undone drops off the end, and the row goes on from the one before.
    links: Vec<(Link, RowDim)>,
    way: Way,
    baseline: bool,
    /// On a sheet: the sheet and viewport the whole row is measured through.
    on: RowOn,
}

impl Run {
    /// The entity the next chain dimension goes from.
    fn last(&self) -> Link {
        self.links.last().map_or(self.base, |l| l.0)
    }
}

/// Baseline rows step out by this many pick radii.
const BASELINE_STEP: f64 = 3.5;

#[derive(Default)]
pub struct DimensionTool {
    /// The first entity (or midpoint) clicked, waiting for a possible second.
    pub(super) first: Option<Target>,
    /// The dimension being placed.
    pub(super) base: Option<DimBase>,
    /// Chain / baseline dimensioning after a horizontal or vertical dimension.
    pub(super) run: Option<Run>,
    /// On a sheet (#432): the sheet and viewport the picks so far were made through. A
    /// click on another sheet, or through a viewport that is no longer that one, starts
    /// afresh instead of finishing them there.
    picked_on: Option<(
        drift_core::SheetId,
        Option<crate::sheet_annotations::SheetPort>,
    )>,
    /// The row goes on with plain clicks (Chain or Baseline mode).
    continuous: bool,
    /// The last baseline step (for an overall placed when the row ends by a key).
    step: f64,
    /// What a click at the pointer would add to the row, for the preview.
    hover_link: Option<Link>,
    /// The second of the pair picked: a row goes on from it.
    second: Option<Target>,
    /// Wall mode: the wall segments taken, in the order taken, whose rows the next click
    /// beside them places along the first.
    pub(super) wall: Vec<(drift_core::WallId, u16)>,
    /// They are the walls that were picked when the tool came to Wall mode, none clicked
    /// with it yet: a click on a wall takes that one alone in their place.
    found: bool,
    /// Whether the tool was last used in Wall mode.
    walls: bool,
    /// Angle mode: the points taken, the corner and then the first side's.
    pub(super) about: Vec<EntityId>,
    /// Whether the tool was last used in Angle mode.
    angles: bool,
    /// Where the pointer was last, for its guides.
    pointer: Option<DVec2>,
}

/// Lines within this of parallel are dimensioned by the distance between them: lines drawn
/// by eye as parallel, without a relation, are rarely exact.
const PARALLEL_DEGREES: f64 = 1.0;

/// How far apart two links of a row are: between points, or from a point to a line.
fn link_distance(ed: &Editor, a: Link, b: Link) -> Option<f64> {
    let at = |l: Link| match l {
        Link::Point(p) => ed.doc.ref_point(p),
        Link::Line(l) => line_start(ed, l).and_then(|p| ed.doc.ref_point(p)),
    };
    match (a, b) {
        (Link::Line(l), other) | (other, Link::Line(l)) => {
            let p = at(other)?;
            Some(p.distance(crate::labels::foot(&ed.doc, p, l)?))
        }
        (Link::Point(_), Link::Point(_)) => Some(at(a)?.distance(at(b)?)),
    }
}

fn is_line(ed: &Editor, id: EntityId) -> bool {
    matches!(
        ed.doc.get(id).map(|e| e.kind),
        Some(EntityKind::Line { .. })
    )
}

/// A line's direction (unit).
fn line_dir(ed: &Editor, l: EntityId) -> Option<DVec2> {
    match ed.doc.shape(l)? {
        Shape::Line { a, b } => (b - a).try_normalize(),
        _ => None,
    }
}

/// The point a line starts at.
fn line_start(ed: &Editor, l: EntityId) -> Option<EntityId> {
    match ed.doc.get(l)?.kind {
        EntityKind::Line { a, .. } => Some(a),
        _ => None,
    }
}

/// Whether two lines are parallel, or nearly.
fn alongside(ed: &Editor, l1: EntityId, l2: EntityId) -> bool {
    let dir = |l| match ed.doc.shape(l) {
        Some(Shape::Line { a, b }) => (b - a).try_normalize(),
        _ => None,
    };
    match (dir(l1), dir(l2)) {
        (Some(u), Some(v)) => u.perp_dot(v).abs() <= PARALLEL_DEGREES.to_radians().sin(),
        _ => false,
    }
}

impl DimensionTool {
    /// The base implied by clicking one thing alone (a midpoint needs a second pick).
    pub(super) fn single(ed: &Editor, t: Target) -> Option<DimBase> {
        let Target::Entity(e) = t else { return None };
        match ed.doc.get(e)?.kind {
            EntityKind::Line { a, b } => Some(DimBase::Points(a, b)),
            EntityKind::Circle { .. } => Some(DimBase::Circular(e, true)),
            EntityKind::Arc { .. } => Some(DimBase::Circular(e, false)),
            // An ellipse: its first semi-axis (centre to major point).
            EntityKind::Ellipse { center, major, .. }
            | EntityKind::EllipseArc { center, major, .. } => Some(DimBase::Points(center, major)),
            // A curve: the distance between its ends.
            EntityKind::Bezier { a, b, .. } => Some(DimBase::Points(a, b)),
            EntityKind::Point(_) => None,
        }
    }

    /// The base implied by clicking `first` then `second`. Midpoints act as points.
    pub(super) fn pair(ed: &Editor, first: Target, second: Target) -> Option<DimBase> {
        let line_of = |t: Target| match t {
            Target::Entity(id) => match ed.doc.get(id)?.kind {
                EntityKind::Line { a, b } => Some((id, a, b)),
                _ => None,
            },
            Target::Midpoint(_) => None,
        };
        if let (Target::Entity(a), Target::Entity(b)) = (first, second)
            && drift_solver::concentric_pair(&ed.doc, a, b)
        {
            return Some(DimBase::RadialGap(a, b));
        }
        match (
            first.point_ref(ed),
            second.point_ref(ed),
            line_of(first),
            line_of(second),
        ) {
            (Some(p), Some(q), ..) if p != q => Some(DimBase::Points(p, q)),
            // Two lines: the angle between them, or, if they run alongside each other, the
            // distance between them (from the first line's start to the second line).
            (.., Some((l1, a1, _)), Some((l2, ..))) if l1 != l2 => {
                // (From a wall's face itself, not its corner: a corner follows the joins, and
                // the face is what the dimension is to hold.)
                let face = ed.build_at(l1).is_some_and(crate::build::BuildHit::is_face);
                if alongside(ed, l1, l2) {
                    Some(DimBase::PointLine(if face { l1 } else { a1 }, l2))
                } else {
                    Some(DimBase::Angle(l1, l2))
                }
            }
            (Some(p), None, None, Some((l, a, b))) | (None, Some(p), Some((l, a, b)), None)
                if p != l && p != a && p != b =>
            {
                Some(DimBase::PointLine(p, l))
            }
            _ => None,
        }
    }

    /// The dimension for `base` with its label at `at`, at the geometry's current value.
    pub(super) fn dimension(ed: &Editor, base: DimBase, at: DVec2) -> Option<Constraint> {
        let c = match base {
            DimBase::Points(a, b) => {
                let (pa, pb) = (ed.doc.ref_point(a)?, ed.doc.ref_point(b)?);
                let (lo, hi) = (pa.min(pb), pa.max(pb));
                let inside_x = at.x >= lo.x && at.x <= hi.x;
                let inside_y = at.y >= lo.y && at.y <= hi.y;
                if inside_x && !inside_y {
                    Constraint::HorizontalDistance { a, b, value: 0.0 }
                } else if inside_y && !inside_x {
                    Constraint::VerticalDistance { a, b, value: 0.0 }
                } else {
                    Constraint::Distance { a, b, value: 0.0 }
                }
            }
            DimBase::Circular(curve, true) => Constraint::Diameter { curve, value: 0.0 },
            DimBase::Circular(curve, false) => Constraint::Radius { curve, value: 0.0 },
            DimBase::Angle(a, b) => {
                let (a, b) = crate::labels::corner_order(&ed.doc, a, b);
                Constraint::Angle { a, b, degrees: 0.0 }
            }
            DimBase::PointLine(point, line) => Constraint::PointLineDistance {
                point,
                line,
                value: 0.0,
            },
            DimBase::RadialGap(a, b) => Constraint::RadialGap { a, b, value: 0.0 },
            DimBase::PointAngle(points) => crate::point_angles::angle_with(ed, points, at)?,
        };
        let value = drift_solver::measure(&ed.doc, &c)?;
        Some(c.with_value(value))
    }

    /// While a sheet is shown (#432): put `c` on the sheet as a dimension of its own,
    /// measured through the viewport the pointer is in, its label `offset` from its anchor
    /// (world mm). It is never a constraint. Returns whether it was added.
    fn add_to_sheet(
        ed: &mut Editor,
        on: crate::sheet_annotations::OnSheet,
        c: Constraint,
        offset: Option<DVec2>,
    ) -> Option<RowDim> {
        let added = match on.viewport {
            Some(viewport) => ed
                .add_sheet_dimension(on.sheet, viewport, c, offset)
                .map(|id| RowDim::Sheet(on.sheet, id)),
            None => Err(crate::editor::EditError::Invalid(
                "click inside a view to dimension it".into(),
            )),
        };
        match added {
            Ok(d) => Some(d),
            Err(e) => {
                ed.out.notice = Some(format!("{}: {e}", c.type_name()));
                None
            }
        }
    }

    /// Add the next dimension of a row: the model's (one that would over-define the
    /// sketch, or `driven`, goes in as a reference), or, with the row on a sheet, the
    /// sheet's through the row's viewport. Says why if it can't.
    fn add_row_dimension(
        ed: &mut Editor,
        on: RowOn,
        c: Constraint,
        offset: Option<DVec2>,
        driven: bool,
    ) -> Option<RowDim> {
        if let Some((sheet, port)) = on {
            let on = crate::sheet_annotations::OnSheet {
                keynote: None,
                sheet,
                viewport: Some(port),
                paper: DVec2::ZERO,
            };
            return Self::add_to_sheet(ed, on, c, offset);
        }
        let added = if driven {
            ed.add_driven_dimension(c, offset)
        } else {
            ed.add_dimension(c, offset)
        };
        match added {
            Ok(id) => Some(RowDim::Model(id)),
            Err(crate::editor::EditError::Redundant | crate::editor::EditError::Conflict)
                if !driven =>
            {
                ed.out.pending_driven = None;
                ed.add_driven_dimension(c, offset).ok().map(RowDim::Model)
            }
            Err(e) => {
                ed.out.notice = Some(format!("{}: {e}", c.type_name()));
                None
            }
        }
    }

    /// Whether a row's dimension is still there (not undone or deleted).
    fn row_dim_exists(ed: &Editor, d: RowDim) -> bool {
        match d {
            RowDim::Model(id) => ed.doc.constraint(id).is_some(),
            RowDim::Sheet(sheet, id) => ed.doc.sheet_annotation(sheet, id).is_some(),
        }
    }

    /// Place the dimension for `base` with its label at `at`. `ask_value` opens its value
    /// to type (not when it was placed by the next click of a chain, which goes on).
    pub(super) fn place(&mut self, ed: &mut Editor, base: DimBase, at: DVec2, ask_value: bool) {
        let second = self.second;
        self.reset(ed);
        let Some(c) = Self::dimension(ed, base, at) else {
            return;
        };
        let offset = crate::labels::dimension_anchor(&ed.doc, &c)
            .map(|anchor| crate::labels::centred_offset(&ed.doc, &c, at - anchor));
        // On a sheet: the sheet's own dimension, a reference by nature (no value to type),
        // measured through the viewport clicked in; a row goes on through the same one.
        let (added, on) = if let Some(on) = ed.on_sheet {
            (
                Self::add_to_sheet(ed, on, c, offset).ok_or(None),
                on.viewport.map(|port| (on.sheet, port)),
            )
        } else {
            // Across one wall, face to face: its thickness dimension.
            if ed.thickness_dimension_across(&c, at) {
                return;
            }
            (
                ed.add_dimension(c, offset).map(RowDim::Model).map_err(Some),
                None,
            )
        };
        match added {
            Ok(id) => {
                // (One on a block copy has no value to type.)
                if let RowDim::Model(id) = id
                    && ask_value
                    && !ed.doc.measures_block_copy(id)
                {
                    ed.out.pending_edit = Some(id);
                }
                // Horizontal and vertical dimensions, and those square to a line (between
                // walls), can continue as a chain or baseline row.
                let baseline = ed.prefs.dim_mode == crate::editor::DimMode::Baseline;
                let run = |base, last, way| Run {
                    base,
                    links: vec![(last, id)],
                    way,
                    baseline,
                    on,
                };
                self.run = match c {
                    Constraint::HorizontalDistance { a, b, .. } => Some(run(
                        Link::Point(a),
                        Link::Point(b),
                        Way::Axis {
                            horizontal: true,
                            line: at.y,
                        },
                    )),
                    Constraint::VerticalDistance { a, b, .. } => Some(run(
                        Link::Point(a),
                        Link::Point(b),
                        Way::Axis {
                            horizontal: false,
                            line: at.x,
                        },
                    )),
                    Constraint::PointLineDistance { point, line, .. } => {
                        line_dir(ed, line).map(|dir| {
                            // Between two walls: the row goes from the first wall (the line
                            // the point is the end of, alongside the second).
                            let from = if is_line(ed, point) && alongside(ed, point, line) {
                                // A wall picked at its midpoint is the wall.
                                Link::Line(point)
                            } else {
                                ed.doc
                                    .users_of(point)
                                    .find(|l| {
                                        *l != line && is_line(ed, *l) && alongside(ed, *l, line)
                                    })
                                    .map_or(Link::Point(point), Link::Line)
                            };
                            run(from, Link::Line(line), Way::Square { dir, at })
                        })
                    }
                    _ => None,
                };
                // The row goes on from the second pick (a dimension's ends may be the other
                // way round: a point to a line).
                if let (Some(run), Some(t)) = (&mut self.run, second) {
                    let picked = match t {
                        Target::Midpoint(l) => Link::Line(l),
                        Target::Entity(e) if is_line(ed, e) => Link::Line(e),
                        Target::Entity(e) => Link::Point(e),
                    };
                    if run.base == picked && run.links[0].0 != picked {
                        std::mem::swap(&mut run.base, &mut run.links[0].0);
                    }
                }
            }
            // (On a sheet, the reason was said already.)
            Err(Some(e)) => ed.out.notice = Some(format!("{}: {e}", c.type_name())),
            Err(None) => {}
        }
    }

    /// The dimension of a row from `from` to `to`, and where its label goes: `out` steps
    /// further from the geometry (a baseline row's later ones, or an overall).
    fn link_dimension(
        ed: &Editor,
        run: &Run,
        from: Link,
        to: Link,
        out: f64,
    ) -> Option<(Constraint, DVec2)> {
        if from == to {
            return None;
        }
        let (c, at) = match run.way {
            Way::Axis { horizontal, line } => {
                let (Link::Point(f), Link::Point(q)) = (from, to) else {
                    return None;
                };
                let (pf, pq) = (ed.doc.ref_point(f)?, ed.doc.ref_point(q)?);
                let base = match run.base {
                    Link::Point(b) => ed.doc.ref_point(b)?,
                    Link::Line(_) => pf,
                };
                // Rows step away from the geometry.
                let across = if horizontal { base.y } else { base.x };
                let away = if line >= across { 1.0 } else { -1.0 };
                let line = line + away * out;
                let mid = (pf + pq) * 0.5;
                if horizontal {
                    (
                        Constraint::HorizontalDistance {
                            a: f,
                            b: q,
                            value: 0.0,
                        },
                        DVec2::new(mid.x, line),
                    )
                } else {
                    (
                        Constraint::VerticalDistance {
                            a: f,
                            b: q,
                            value: 0.0,
                        },
                        DVec2::new(line, mid.y),
                    )
                }
            }
            Way::Square { dir, at } => {
                // Square to the lines: a point (or a line's start) to a line.
                let (point, line) = match (from, to) {
                    (Link::Line(lf), Link::Line(lq)) if alongside(ed, lf, lq) => {
                        (line_start(ed, lf)?, lq)
                    }
                    (Link::Line(lf), Link::Point(q)) => (q, lf),
                    (Link::Point(f), Link::Line(lq)) => (f, lq),
                    _ => return None,
                };
                let p = ed.doc.ref_point(point)?;
                let foot = crate::labels::foot(&ed.doc, p, line)?;
                let mid = (p + foot) * 0.5;
                // Abreast of where the row was placed, further along the lines for `out`.
                let along = (at - mid).dot(dir);
                let away = if along >= 0.0 { 1.0 } else { -1.0 };
                (
                    Constraint::PointLineDistance {
                        point,
                        line,
                        value: 0.0,
                    },
                    mid + dir * (along + away * out),
                )
            }
        };
        let c = c.with_value(drift_solver::measure(&ed.doc, &c)?);
        Some((c, at))
    }

    /// The next dimension of a run, to `q`, and where its label goes: a chain's from the
    /// entity picked before, on the row's line; a baseline's from the base, a step further
    /// out than the last.
    fn run_dimension(ed: &Editor, run: &Run, q: Link, step: f64) -> Option<(Constraint, DVec2)> {
        if run.baseline {
            let out = step * run.links.len() as f64;
            return Self::link_dimension(ed, run, run.base, q, out);
        }
        // (Nothing between an entity and itself, or one at the same place.)
        if link_distance(ed, run.last(), q).is_some_and(|d| d <= 1e-9) {
            return None;
        }
        Self::link_dimension(ed, run, run.last(), q, 0.0)
    }

    /// Continue the run to `q`. Dimensions that would over-define the sketch are added as
    /// driven (reference) dimensions.
    fn extend_run(&mut self, ed: &mut Editor, q: Link, step: f64) -> bool {
        // A point past the row's line moves the line out beyond it (the dimensions
        // already placed go with it, in the new one's undo step): the row stays one line.
        let moved = self.clear_line(ed, q);
        let Some(run) = &self.run else {
            return false;
        };
        let Some((c, at)) = Self::run_dimension(ed, run, q, step) else {
            return false;
        };
        let offset = crate::labels::dimension_anchor(&ed.doc, &c)
            .map(|anchor| crate::labels::centred_offset(&ed.doc, &c, at - anchor));
        let added = Self::add_row_dimension(ed, run.on, c, offset, false);
        let Some(id) = added else {
            if let (Some(run), Some(was)) = (&mut self.run, moved) {
                run.way = was;
            }
            return false;
        };
        if let Some(run) = &mut self.run {
            run.links.push((q, id));
            if moved.is_some() {
                Self::restack(ed, run);
            }
        }
        true
    }

    /// For a chain between points: if `q` reaches further toward the row's line than the
    /// points already in the row, move the line out by as much, keeping the row's clearance
    /// from its geometry. Returns the row's way before.
    fn clear_line(&mut self, ed: &Editor, q: Link) -> Option<Way> {
        let run = self.run.as_mut()?;
        let Way::Axis { horizontal, line } = run.way else {
            return None;
        };
        if run.baseline {
            return None;
        }
        let across = |l: Link| match l {
            Link::Point(p) => ed
                .doc
                .ref_point(p)
                .map(|p| if horizontal { p.y } else { p.x }),
            Link::Line(_) => None,
        };
        let away = if line >= across(run.base)? { 1.0 } else { -1.0 };
        let reach = |links: &mut dyn Iterator<Item = Link>| {
            links
                .filter_map(across)
                .map(|c| away * c)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let row = reach(&mut std::iter::once(run.base).chain(run.links.iter().map(|l| l.0)));
        let further = reach(&mut std::iter::once(q)) - row;
        if further.is_nan() || further <= 1e-9 {
            return None;
        }
        let was = run.way;
        run.way = Way::Axis {
            horizontal,
            line: line + away * further,
        };
        Some(was)
    }

    /// Put the row's dimensions on its line again (after the line moved), folded into the
    /// last undo step.
    fn restack(ed: &mut Editor, run: &Run) {
        let Way::Axis { horizontal, line } = run.way else {
            return;
        };
        // (A sheet's labels are kept in paper mm, through the row's view.)
        let sheet_scale = run
            .on
            .and_then(|(sheet, port)| {
                let sheet = ed.doc.sheet(sheet)?;
                ed.doc.framed(sheet.viewports.get(port.index_on(sheet)?)?)
            })
            .map(|v| v.scale)
            .filter(|n| n.is_finite() && *n > 0.0)
            .unwrap_or(1.0);
        ed.doc.begin();
        for (_, d) in &run.links {
            let c = match *d {
                RowDim::Model(id) => ed.doc.constraint(id).copied(),
                RowDim::Sheet(sheet, id) => match ed.doc.sheet_annotation(sheet, id) {
                    Some(drift_core::SheetAnnotation::Dimension { measure, .. }) => Some(*measure),
                    _ => None,
                },
            };
            let Some(c) = c else {
                continue;
            };
            let Some(anchor) = crate::labels::dimension_anchor(&ed.doc, &c) else {
                continue;
            };
            let at = if horizontal {
                DVec2::new(anchor.x, line)
            } else {
                DVec2::new(line, anchor.y)
            };
            let offset = crate::labels::centred_offset(&ed.doc, &c, at - anchor);
            match *d {
                RowDim::Model(id) => {
                    let _ = ed.doc.set_placement(id, ed.paper_offset(offset));
                }
                RowDim::Sheet(sheet, id) => {
                    if let Some(mut a) = ed.doc.sheet_annotation(sheet, id).cloned() {
                        if let drift_core::SheetAnnotation::Dimension { label, .. } = &mut a {
                            *label = Some(offset / sheet_scale);
                        }
                        let _ = ed.doc.set_sheet_annotation(sheet, id, a);
                    }
                }
            }
        }
        let tx = ed.doc.commit("Chain dimension");
        ed.history.merge_into_last(tx);
        ed.sync();
    }

    /// Drop the row's dimensions that are gone (undone) off its end: it goes on from the
    /// entity before them. With none left, there is no row.
    fn prune(&mut self, ed: &Editor) {
        let Some(run) = &mut self.run else { return };
        while run
            .links
            .last()
            .is_some_and(|(_, d)| !Self::row_dim_exists(ed, *d))
        {
            run.links.pop();
        }
        if run.links.is_empty() {
            self.run = None;
        }
    }

    /// Where the first dimension of a chain goes when the next click is on an entity rather
    /// than a place for it: horizontal or vertical as the pair runs (whichever way they're
    /// further apart), above or to the right of them; a distance square to a line, beside
    /// it.
    fn chain_place(ed: &Editor, base: DimBase, step: f64) -> Option<DVec2> {
        let off = 2.0 * step;
        match base {
            DimBase::Points(a, b) => {
                let (pa, pb) = (ed.doc.ref_point(a)?, ed.doc.ref_point(b)?);
                let (d, mid) = (pb - pa, (pa + pb) * 0.5);
                if d.length() <= 1e-9 {
                    None
                } else if d.x.abs() >= d.y.abs() {
                    Some(DVec2::new(mid.x, pa.y.max(pb.y) + off))
                } else {
                    Some(DVec2::new(pa.x.max(pb.x) + off, mid.y))
                }
            }
            DimBase::PointLine(point, line) => {
                let p = ed.doc.ref_point(point)?;
                let foot = crate::labels::foot(&ed.doc, p, line)?;
                Some((p + foot) * 0.5 + line_dir(ed, line)? * off)
            }
            _ => None,
        }
    }

    pub(super) fn reset(&mut self, ed: &mut Editor) {
        self.first = None;
        self.base = None;
        self.run = None;
        self.second = None;
        self.wall.clear();
        self.found = false;
        self.about.clear();
        ed.highlight.clear();
        ed.selected_midpoints.clear();
    }

    /// The rows a click at `at` places along the wall segments taken, each a step outside the
    /// one before: those that are on, the overall last.
    fn wall_rows(&self, ed: &Editor, at: DVec2) -> crate::temp_dims::WallRowSet {
        let which = ed.prefs.dim_wall_rows;
        ed.wall_rows(&self.wall, at, which, ed.prefs.dim_overall, self.step)
    }

    /// Wall mode, as the tool comes to it: with several straight wall segments picked
    /// already they are taken, those clicked first (a wall picked whole otherwise by all its
    /// segments), so that one click beside them places their rows. Curved ones picked with
    /// them come along to be counted as left out. One wall picked alone is not taken: the
    /// click that follows says which wall, as it always did.
    fn enter_wall_mode(&mut self, ed: &mut Editor) {
        let walls = ed.prefs.dim_mode == crate::editor::DimMode::Wall;
        let entered = walls && !self.walls;
        self.walls = walls;
        if !entered || self.is_busy() || self.run.is_some() {
            return;
        }
        let mut segs = ed.picked_segs();
        for wall in ed.selected_walls() {
            if segs.iter().all(|(w, _)| *w != wall) {
                segs.extend(
                    (0u16..)
                        .zip(ed.wall_curves(wall))
                        .map(|(seg, _)| (wall, seg)),
                );
            }
        }
        let straight = segs.iter().filter(|(w, s)| ed.is_straight_seg(*w, *s));
        if straight.count() < 2 {
            return;
        }
        self.found = true;
        self.wall = segs;
        self.show_walls(ed);
    }

    /// Highlight the wall segments taken.
    fn show_walls(&self, ed: &mut Editor) {
        ed.highlight.clear();
        let curves = (self.wall.iter()).filter(|(wall, seg)| ed.is_straight_seg(*wall, *seg));
        let curves: Vec<_> = curves
            .filter_map(|(wall, seg)| ed.seg_curve(*wall, *seg))
            .collect();
        ed.highlight.extend(curves);
    }

    /// A click in Wall mode: on a wall, it takes that segment (with Shift, as well as those
    /// taken, or no longer if it was one of them); then, beside them, it places their rows on
    /// that side, in one undo step, and leaves them picked. A Shift+click never places.
    fn click_wall(&mut self, ed: &mut Editor, p: &Pointer, mods: Modifiers) {
        let on = ed.wall_seg_at(p.raw, p.tolerance);
        // (A plain click on a wall, with those found picked, is on the one wall wanted.)
        if self.found && !mods.shift && on.is_some() {
            self.wall.clear();
        }
        if self.wall.is_empty() {
            self.reset(ed);
            let Some(at) = on else {
                ed.out.notice = Some("Dimension: click a straight wall".into());
                return;
            };
            self.wall.push(at);
            self.show_walls(ed);
            return;
        }
        if mods.shift {
            let Some(at) = on else {
                ed.out.notice = Some(
                    "Dimension: no straight wall there to add; click without Shift to place \
                     the rows"
                        .into(),
                );
                return;
            };
            self.found = false;
            match self.wall.iter().position(|s| *s == at) {
                Some(k) => {
                    self.wall.remove(k);
                }
                None => self.wall.push(at),
            }
            self.show_walls(ed);
            return;
        }
        // (Still on a wall taken, the second click of a double-click say: there is no side
        // yet.)
        if on.is_some_and(|at| self.wall.contains(&at)) {
            return;
        }
        let rows = ed.prefs.dim_wall_rows;
        if !(rows.openings || rows.faces || ed.prefs.dim_overall) {
            ed.out.notice =
                Some("Dimension: tick Openings, Wall faces or Overall for a row to place".into());
            return;
        }
        let set = self.wall_rows(ed, p.raw);
        let taken = std::mem::take(&mut self.wall);
        self.reset(ed);
        if set.dims.is_empty() {
            let none = match taken.len() {
                1 => "that wall has no face to dimension",
                _ => "those walls have no face to dimension",
            };
            ed.out.notice = Some(format!("Dimension: {none}"));
            return;
        }
        let failed = if let Some(on) = ed.on_sheet {
            let Some(viewport) = on.viewport else {
                self.wall = taken;
                self.show_walls(ed);
                ed.out.notice = Some("Dimension: click inside a view to dimension it".into());
                return;
            };
            let row: Vec<_> = set.dims.into_iter().map(|(c, o)| (c, Some(o))).collect();
            match ed.add_sheet_dimensions(on.sheet, viewport, &row) {
                Ok(ids) => {
                    if ids.len() >= 2 {
                        ed.out.sheet_row = Some((on.sheet, ids));
                    }
                    None
                }
                Err(e) => Some(e),
            }
        } else {
            match ed.add_wall_row(&set.dims) {
                Ok(ids) => {
                    let ids = ids.into_iter();
                    ed.annotation_picks = ids.map(drift_core::AnnotationRef::Dimension).collect();
                    None
                }
                Err(e) => Some(e),
            }
        };
        if let Some(e) = failed {
            ed.out.notice = Some(format!("Dimension: {e}"));
        } else if let Some(left_out) = set.left_out.describe() {
            ed.out.notice = Some(format!("Dimension: {left_out}"));
        }
    }

    /// End a chain: with Overall on and two or more dimensions in it, an overall dimension
    /// (a reference, since the chain already holds it) a step outside the row.
    fn end_run(&mut self, ed: &mut Editor, step: f64) {
        self.prune(ed);
        self.hover_link = None;
        let Some(run) = self.run.take() else {
            return;
        };
        // (Not through a viewport that has gone or changed since.)
        if let Some((sheet, port)) = run.on
            && ed.doc.sheet(sheet).and_then(|s| port.index_on(s)).is_none()
        {
            return;
        }
        let overall = if !ed.prefs.dim_overall
            || ed.prefs.dim_mode != crate::editor::DimMode::Chain
            || run.baseline
            || run.links.len() < 2
        {
            None
        } else {
            Self::link_dimension(ed, &run, run.base, run.last(), step).and_then(|(c, at)| {
                let offset = crate::labels::dimension_anchor(&ed.doc, &c)
                    .map(|anchor| crate::labels::centred_offset(&ed.doc, &c, at - anchor));
                // (A sheet's is a reference like the rest of them.)
                Self::add_row_dimension(ed, run.on, c, offset, true)
            })
        };
        Self::pick_row(ed, &run, overall);
    }

    /// A finished row of two or more is left picked, the overall too, so it can be moved at
    /// once (#782): in the model, dragging one's line moves them all; on a sheet the UI
    /// picks them (see [`crate::editor::Outbox::sheet_row`]), and they move together.
    fn pick_row(ed: &mut Editor, run: &Run, overall: Option<RowDim>) {
        if run.links.len() < 2 {
            return;
        }
        let row: Vec<drift_core::AnnotationRef> = run
            .links
            .iter()
            .map(|(_, d)| *d)
            .chain(overall)
            .filter_map(|d| match d {
                RowDim::Model(id) if ed.doc.constraint(id).is_some() => {
                    Some(drift_core::AnnotationRef::Dimension(id))
                }
                _ => None,
            })
            .collect();
        if row.len() >= 2 {
            ed.annotation_picks = row;
        }
        if let Some((sheet, _)) = run.on {
            let on_sheet: Vec<drift_core::SheetAnnotationId> = run
                .links
                .iter()
                .map(|(_, d)| *d)
                .chain(overall)
                .filter_map(|d| match d {
                    RowDim::Sheet(s, id)
                        if s == sheet && ed.doc.sheet_annotation(s, id).is_some() =>
                    {
                        Some(id)
                    }
                    _ => None,
                })
                .collect();
            if on_sheet.len() >= 2 {
                ed.out.sheet_row = Some((sheet, on_sheet));
            }
        }
    }

    /// What a pick adds to a row: for a row between points, a point or midpoint, or a line's
    /// end nearer `at`; for a row square to lines, a line alongside them, or a point.
    fn run_link(ed: &Editor, run: &Run, t: Target, at: DVec2) -> Option<Link> {
        match run.way {
            Way::Axis { .. } => Self::run_point(ed, t, at).map(Link::Point),
            Way::Square { .. } => match t {
                Target::Entity(id) | Target::Midpoint(id) if is_line(ed, id) => {
                    let (Link::Line(last) | Link::Point(last)) = run.last();
                    let parallel = match run.last() {
                        Link::Line(l) => alongside(ed, l, id),
                        Link::Point(_) => match run.base {
                            Link::Line(b) => alongside(ed, b, id),
                            Link::Point(_) => true,
                        },
                    };
                    (parallel && id != last).then_some(Link::Line(id))
                }
                _ => t.point_ref(ed).map(Link::Point),
            },
        }
    }

    /// The point a pick adds to a row: a point or midpoint, or a line's end nearer `at`.
    fn run_point(ed: &Editor, t: Target, at: DVec2) -> Option<EntityId> {
        if let Some(p) = t.point_ref(ed) {
            return Some(p);
        }
        let Target::Entity(id) = t else { return None };
        let EntityKind::Line { a, b } = ed.doc.get(id)?.kind else {
            return None;
        };
        let (pa, pb) = (ed.doc.point(a).ok()?, ed.doc.point(b).ok()?);
        Some(if pa.distance(at) <= pb.distance(at) {
            a
        } else {
            b
        })
    }

    /// The point a click in Angle mode takes: one there, or the nearer end of a line there; or
    /// why it can't be had, `None` where nothing is.
    fn angle_point(&self, ed: &mut Editor, p: &Pointer) -> Option<Result<EntityId, String>> {
        let t = pick_target_or_copy(ed, p)?;
        let on = match t {
            Target::Entity(id) | Target::Midpoint(id) => id,
        };
        let instead = |(why, instead): (String, &str)| format!("{why}: {instead}");
        // (A line drawn from a wall's corner has an end of its own there, which can be had.)
        let there = point_there(ed, on, |p| ed.no_angle_at(p).is_none());
        if let Some(why) = ed.no_angle_at(on)
            && there.is_none()
        {
            return Some(Err(instead(why)));
        }
        let t = there.map_or(t, Target::Entity);
        if matches!(t, Target::Midpoint(_)) {
            return Some(Err("Pick a point: a line's middle isn't one".into()));
        }
        let Some(point) = Self::run_point(ed, t, p.raw) else {
            return Some(Err("Pick a point: an end, a centre or a drawn point".into()));
        };
        if let Some(why) = ed.no_angle_at(point) {
            return Some(Err(instead(why)));
        }
        if self
            .about
            .first()
            .is_some_and(|c| ed.at_the_corner(*c, point))
        {
            return Some(Err(crate::point_angles::AT_CORNER.into()));
        }
        Some(Ok(point))
    }

    /// A click in Angle mode: the next point, or with all three, where the angle goes.
    fn click_angle(&mut self, ed: &mut Editor, p: &Pointer) {
        // (A row or picks from another mode are let go.)
        self.end_run(ed, self.step);
        self.continuous = false;
        if !matches!(self.base, None | Some(DimBase::PointAngle(_))) || self.first.is_some() {
            self.reset(ed);
        }
        if let Some(base) = self.base {
            self.place(ed, base, p.raw, true);
            return;
        }
        // (One deleted since, by an undo say.)
        if self.about.iter().any(|p| ed.doc.get(*p).is_none()) {
            self.reset(ed);
        }
        match self.angle_point(ed, p) {
            None => {}
            Some(Err(why)) => ed.out.notice = Some(why),
            Some(Ok(point)) => {
                Self::show_pick(ed, Target::Entity(point), self.about.is_empty());
                self.about.push(point);
                if let [at, a, b] = self.about[..] {
                    self.base = Some(DimBase::PointAngle([at, a, b]));
                }
            }
        }
    }

    /// Show what has been picked: entities highlighted, midpoints marked.
    pub(super) fn show_pick(ed: &mut Editor, t: Target, first: bool) {
        if first {
            ed.highlight.clear();
            ed.selected_midpoints.clear();
        }
        match t {
            Target::Entity(id) => {
                ed.highlight.insert(id);
            }
            Target::Midpoint(line) => {
                ed.selected_midpoints.insert(line);
            }
        }
    }
}

impl Tool for DimensionTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Dimension
    }

    fn is_busy(&self) -> bool {
        self.first.is_some()
            || self.base.is_some()
            || !self.wall.is_empty()
            || !self.about.is_empty()
    }

    fn holds_viewport(&self) -> bool {
        // (In Single mode a row goes on only by Shift+click: the next plain click may be in
        // another view, so the view isn't held for it.)
        self.is_busy() || (self.continuous && self.run.is_some())
    }

    fn hint(&self) -> String {
        if self.found {
            return "The walls that were picked are taken: click beside them to place their \
                    rows of dimensions, or click a wall to dimension it alone · Shift+click \
                    a wall in line to add it or take it out"
                .into();
        }
        if let [_] = self.wall[..] {
            return "Click beside the wall to place its row of dimensions, on the side they \
                    measure · Shift+click another wall in line to dimension them together"
                .into();
        }
        if !self.wall.is_empty() {
            return "Click beside the walls to place their rows of dimensions, on the side \
                    they measure · Shift+click a wall in line to add it or take it out"
                .into();
        }
        if self.walls {
            return "Click a wall to dimension it through every opening · Shift+click more \
                    in line to dimension them together"
                .into();
        }
        if self.angles {
            return match self.about.len() {
                0 => "Click the angle's corner point",
                1 => "Click a point on the first side",
                2 => "Click a point on the second side",
                _ => "Click inside or outside the angle to place it",
            }
            .into();
        }
        if let Some(run) = &self.run
            && self.first.is_none()
            && self.base.is_none()
        {
            return match (self.continuous, run.baseline) {
                (true, true) => "Click points or lines for baseline dimensions from the same \
                                 base · B: chain · Enter, Esc or right-click ends"
                    .into(),
                (true, false) => "Click the next point or line to chain on from the last · \
                                  B: baseline · Enter, Esc or right-click ends"
                    .into(),
                (false, true) => {
                    "Shift+click points for baseline dimensions from the same base (B: chain)"
                        .into()
                }
                (false, false) => {
                    "Shift+click points to chain dimensions along the row (B: baseline)".into()
                }
            };
        }
        match (self.first, self.base) {
            (None, None) => {
                "Click a line, circle or arc, or two points / lines / a point and a line".into()
            }
            (Some(_), None) => "Click a second point or line".into(),
            (_, Some(DimBase::Circular(..))) => {
                "Click to place the dimension, or a concentric circle or arc for the gap".into()
            }
            _ if self.continuous => {
                "Click to place the dimension, or click the next point or line to chain on".into()
            }
            _ => "Click to place the dimension, or click another entity to change it".into(),
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        match input {
            Input::Hover(p) => {
                ed.hovered = None;
                ed.hovered_midpoint = None;
                self.prune(ed);
                self.step = p.tolerance * BASELINE_STEP;
                // (The mode changed with picks in hand: they are none of the new one's.)
                let angles = ed.prefs.dim_mode == crate::editor::DimMode::Angle;
                let others = self.first.is_some()
                    || !matches!(self.base, None | Some(DimBase::PointAngle(_)));
                if angles && others {
                    self.end_run(ed, self.step);
                    self.reset(ed);
                } else if !angles && !self.about.is_empty() {
                    self.reset(ed);
                }
                self.enter_wall_mode(ed);
                if self.walls {
                    self.hover_link = None;
                    if self.wall.is_empty() {
                        let at = ed.wall_seg_at(p.raw, p.tolerance);
                        ed.hovered = at.and_then(|(wall, seg)| ed.seg_curve(wall, seg));
                    }
                    return;
                }
                self.angles = ed.prefs.dim_mode == crate::editor::DimMode::Angle;
                self.pointer = Some(p.raw);
                if self.angles {
                    self.hover_link = None;
                    if self.base.is_none() {
                        ed.hovered = self.angle_point(ed, &p).and_then(Result::ok);
                    }
                    return;
                }
                let picked = pick_target_or_copy(ed, &p);
                match picked {
                    Some(Target::Entity(id)) => ed.hovered = Some(id),
                    Some(Target::Midpoint(line)) => ed.hovered_midpoint = Some(line),
                    None => {}
                }
                self.hover_link = match &self.run {
                    Some(run) if !self.is_busy() => {
                        picked.and_then(|t| Self::run_link(ed, run, t, p.raw))
                    }
                    _ => None,
                };
            }
            Input::Click(p, mods) => {
                // On a sheet, picks belong to the sheet and viewport they were made through.
                if let Some(on) = ed.on_sheet {
                    let here = (on.sheet, on.viewport);
                    // A row on a sheet is let go (ended) when the sheet or its view changes.
                    if self.run.is_some() && self.picked_on.is_some_and(|was| was != here) {
                        self.end_run(ed, self.step);
                    }
                    if self.is_busy() && self.picked_on.is_some_and(|was| was != here) {
                        self.reset(ed);
                        ed.out.notice = Some(
                            "Dimension: the view changed since the first pick: pick again".into(),
                        );
                        return;
                    }
                    self.picked_on = Some(here);
                } else {
                    // (A row made on a sheet doesn't go on in the model.)
                    if self.run.as_ref().is_some_and(|r| r.on.is_some()) {
                        self.run = None;
                    }
                    self.picked_on = None;
                }
                self.enter_wall_mode(ed);
                if self.walls {
                    self.step = p.tolerance * BASELINE_STEP;
                    self.click_wall(ed, &p, mods);
                    return;
                }
                if !self.wall.is_empty() {
                    self.reset(ed);
                }
                self.angles = ed.prefs.dim_mode == crate::editor::DimMode::Angle;
                if self.angles {
                    self.click_angle(ed, &p);
                    return;
                }
                if !self.about.is_empty() {
                    self.reset(ed);
                }
                let picked = pick_target_or_copy(ed, &p);
                let step = p.tolerance * BASELINE_STEP;
                self.step = step;
                // Continuing a chain / baseline row: in Chain or Baseline mode a click on a
                // point or line adds the next one (Shift+click, in Single mode, where any
                // other click ends the row).
                self.continuous = ed.prefs.dim_mode != crate::editor::DimMode::Single;
                self.prune(ed);
                if self.run.is_some() && self.first.is_none() && self.base.is_none() {
                    let next = match &self.run {
                        Some(run) if mods.shift || self.continuous => {
                            picked.and_then(|t| Self::run_link(ed, run, t, p.raw))
                        }
                        _ => None,
                    };
                    if let Some(q) = next
                        && self.extend_run(ed, q, step)
                    {
                        return;
                    }
                    // In Chain or Baseline mode only Esc, Enter or a right-click ends the
                    // row: a click that misses, or on what can't join it, is let go.
                    if self.continuous {
                        if picked.is_some() && next.is_none() {
                            ed.out.notice =
                                Some("Dimension: click a point or line along the row".into());
                        }
                        return;
                    }
                    self.end_run(ed, step);
                }
                // Chain or Baseline mode, a pair picked and the next click on a point or line:
                // the first dimension goes in by itself (its way from the pair) and the click
                // chains on from it, so entities are clicked in a row.
                if self.continuous
                    && self.first.is_none()
                    && let Some(base) = self.base
                    && let Some(t) = picked
                    && Self::run_point(ed, t, p.raw).is_some()
                    && let Some(at) = Self::chain_place(ed, base, step)
                {
                    self.place(ed, base, at, false);
                    let next = self
                        .run
                        .as_ref()
                        .and_then(|run| Self::run_link(ed, run, t, p.raw));
                    if let Some(q) = next {
                        self.extend_run(ed, q, step);
                    }
                    return;
                }
                // A second pick combines with the first; otherwise a click places.
                if let (Some(first), Some(t)) = (self.first, picked)
                    && t != first
                    && let Some(base) = Self::pair(ed, first, t)
                {
                    self.base = Some(base);
                    self.first = None;
                    self.second = Some(t);
                    Self::show_pick(ed, t, false);
                    return;
                }
                if let Some(base) = self.base {
                    self.place(ed, base, p.raw, true);
                    return;
                }
                if let Some(t) = picked {
                    self.first = Some(t);
                    self.second = None;
                    self.base = Self::single(ed, t);
                    Self::show_pick(ed, t, true);
                }
            }
            Input::Finish => {
                self.end_run(ed, self.step);
                self.reset(ed);
            }
            _ => {}
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        // Esc ends a row (with its overall) and keeps the tool.
        let had = self.is_busy() || self.run.is_some();
        self.end_run(ed, self.step);
        self.reset(ed);
        had
    }

    fn wants_snap(&self) -> bool {
        false
    }

    /// Angle mode: from the corner through each point taken, and to the pointer.
    fn editor_preview(&self, ed: &Editor) -> Vec<SketchItem> {
        if self.base.is_some() {
            return Vec::new();
        }
        let Some(corner) = self.about.first().and_then(|p| ed.doc.point(*p).ok()) else {
            return Vec::new();
        };
        let taken = self.about[1..].iter().filter_map(|p| ed.doc.point(*p).ok());
        (taken.chain(self.pointer))
            .filter(|to| *to != corner)
            .map(|to| preview(Shape::Line { a: corner, b: to }))
            .collect()
    }

    fn key(&mut self, key: ToolKey, _pointer: Option<&Pointer>, _ed: &mut Editor) -> bool {
        match (&mut self.run, key) {
            (Some(run), ToolKey::B) => {
                run.baseline = !run.baseline;
                true
            }
            _ => false,
        }
    }

    fn pending_dimension(
        &self,
        ed: &Editor,
        pointer: Option<&Pointer>,
    ) -> Option<(Constraint, DVec2)> {
        // Chaining: the dimension a click on what's under the pointer would add.
        if let Some(run) = &self.run
            && !self.is_busy()
        {
            let (c, at) = Self::run_dimension(ed, run, self.hover_link?, self.step)?;
            let anchor = crate::labels::dimension_anchor(&ed.doc, &c)?;
            return Some((c, crate::labels::centred_offset(&ed.doc, &c, at - anchor)));
        }
        let at = pointer?.raw;
        let c = Self::dimension(ed, self.base?, at)?;
        let anchor = crate::labels::dimension_anchor(&ed.doc, &c)?;
        Some((c, crate::labels::centred_offset(&ed.doc, &c, at - anchor)))
    }

    fn pending_dimensions(
        &self,
        ed: &Editor,
        pointer: Option<&Pointer>,
    ) -> Vec<(Constraint, DVec2)> {
        if self.wall.is_empty() {
            return self.pending_dimension(ed, pointer).into_iter().collect();
        }
        let on_one = |p: &&Pointer| {
            let at = ed.wall_seg_at(p.raw, p.tolerance);
            at.is_some_and(|at| self.wall.contains(&at))
        };
        let beside = pointer.filter(|p| !on_one(p));
        beside.map_or_else(Vec::new, |p| self.wall_rows(ed, p.raw).dims)
    }
}
