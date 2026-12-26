//! A row of a sheet's dimensions edited as one: a point added to it (the dimension that
//! spans it becomes two, or the row grows at an end) and a point taken out (two neighbours
//! become one, or the row loses its end).
//!
//! A row is not kept anywhere: its dimensions stay each its own, and which ones make a row
//! is what is drawn as one chain (the app finds that, see `dim_merge`). What is given here
//! is those dimensions, the one clicked first: the ones measured through its viewport, the
//! same kind, along the same direction, are the row.

use drift_core::{
    Constraint, DVec2, Document, EntityId, EntityKind, SheetAnnotation, SheetAnnotationId, SheetId,
};

use crate::editor::{EditError, Editor};
use crate::labels::{dimension_anchor, foot};

/// How near (mm in the model, along the row) two of a row's points are to be the same one.
const SAME: f64 = 1e-6;

/// How far from parallel (the sine of the angle) two directions are still the same one.
const ON_LINE: f64 = 1e-6;

/// Lines within this of parallel run alongside each other (as the Dimension tool takes them).
const ALONGSIDE_DEGREES: f64 = 1.0;

/// Which way a linear dimension measures (unit, pointing right or up, so opposite
/// directions compare equal), or `None` for radii, angles and the like.
pub fn measure_dir(doc: &Document, c: &Constraint) -> Option<DVec2> {
    let p = |id| doc.ref_point(id);
    let u = match *c {
        Constraint::HorizontalDistance { .. } => DVec2::X,
        Constraint::VerticalDistance { .. } => DVec2::Y,
        Constraint::Distance { a, b, .. } => (p(b)? - p(a)?).try_normalize()?,
        Constraint::PointLineDistance { point, line, .. } => {
            let q = p(point)?;
            (q - foot(doc, q, line)?).try_normalize()?
        }
        _ => return None,
    };
    Some(if u.x < -1e-12 || (u.x.abs() <= 1e-12 && u.y < 0.0) {
        -u
    } else {
        u
    })
}

/// What a dimension of a row goes from or to: a point (or a line standing for its
/// midpoint), or a line it is measured square to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowEnd {
    Point(EntityId),
    Line(EntityId),
}

/// The two ends of a linear dimension, and where each is in the model.
fn ends(doc: &Document, c: &Constraint) -> Option<[(RowEnd, DVec2); 2]> {
    let p = |id| doc.ref_point(id);
    Some(match *c {
        Constraint::Distance { a, b, .. }
        | Constraint::HorizontalDistance { a, b, .. }
        | Constraint::VerticalDistance { a, b, .. } => {
            [(RowEnd::Point(a), p(a)?), (RowEnd::Point(b), p(b)?)]
        }
        Constraint::PointLineDistance { point, line, .. } => {
            let q = p(point)?;
            [
                (RowEnd::Point(point), q),
                (RowEnd::Line(line), foot(doc, q, line)?),
            ]
        }
        _ => return None,
    })
}

/// A linear dimension's ends along the way it measures: the lower and the higher.
pub fn span(doc: &Document, c: &Constraint) -> Option<(f64, f64)> {
    let u = measure_dir(doc, c)?;
    let [a, b] = ends(doc, c)?;
    let (ta, tb) = (a.1.dot(u), b.1.dot(u));
    Some((ta.min(tb), ta.max(tb)))
}

/// Of the linear dimensions `all`, drawn on one line, those that reach the first end to
/// end, through each other: the first, and every one whose ends touch (or overlap) what is
/// reached so far. One past a gap is another chain. The first is always among them.
pub fn joined<K: Copy>(doc: &Document, all: &[(K, Constraint)]) -> Vec<K> {
    let spans: Vec<(K, Option<(f64, f64)>)> = all.iter().map(|(k, c)| (*k, span(doc, c))).collect();
    let Some((first, Some((mut low, mut high)))) = spans.first().copied() else {
        return all.first().map(|(k, _)| *k).into_iter().collect();
    };
    let slack = |low: f64, high: f64| 1e-6 * (1.0 + low.abs().max(high.abs()));
    let mut taken = vec![false; spans.len()];
    let mut out = vec![first];
    loop {
        let mut grew = false;
        for ((k, s), took) in spans.iter().zip(taken.iter_mut()).skip(1) {
            let Some((a, b)) = *s else { continue };
            let e = slack(low, high);
            if !*took && a <= high + e && b >= low - e {
                (*took, grew) = (true, true);
                (low, high) = (low.min(a), high.max(b));
                out.push(*k);
            }
        }
        if !grew {
            return out;
        }
    }
}

fn line_points(doc: &Document, line: EntityId) -> Option<(EntityId, EntityId)> {
    match doc.get(line)?.kind {
        EntityKind::Line { a, b } => Some((a, b)),
        _ => None,
    }
}

fn line_dir(doc: &Document, line: EntityId) -> Option<DVec2> {
    let (a, b) = line_points(doc, line)?;
    (doc.point(b).ok()? - doc.point(a).ok()?).try_normalize()
}

/// Whether `line` runs square to `u` (alongside the lines of a row measured along `u`).
fn square_to(doc: &Document, line: EntityId, u: DVec2) -> bool {
    line_dir(doc, line).is_some_and(|d| d.dot(u).abs() <= ALONGSIDE_DEGREES.to_radians().sin())
}

/// A line square to `u` that ends at point `p`: what a distance square to the row's lines
/// is measured to, from a point that has none of its own.
fn line_through(doc: &Document, p: EntityId, u: DVec2) -> Option<EntityId> {
    doc.users_of(p)
        .find(|l| line_points(doc, *l).is_some() && square_to(doc, *l, u))
}

/// The dimension from `from` to `to`, of the kind `like` is, along `u`.
fn link(
    doc: &Document,
    like: &Constraint,
    u: DVec2,
    from: RowEnd,
    to: RowEnd,
) -> Option<Constraint> {
    let value = 0.0;
    let c = match (*like, from, to) {
        // An aligned one measures along the line between its points: only points on the
        // row's line make one that runs along the row.
        (Constraint::Distance { .. }, RowEnd::Point(a), RowEnd::Point(b)) => {
            let c = Constraint::Distance { a, b, value };
            if !measure_dir(doc, &c).is_some_and(|v| u.perp_dot(v).abs() <= ON_LINE) {
                return None;
            }
            c
        }
        (Constraint::HorizontalDistance { .. }, RowEnd::Point(a), RowEnd::Point(b)) => {
            Constraint::HorizontalDistance { a, b, value }
        }
        (Constraint::VerticalDistance { .. }, RowEnd::Point(a), RowEnd::Point(b)) => {
            Constraint::VerticalDistance { a, b, value }
        }
        (Constraint::PointLineDistance { .. }, RowEnd::Point(point), RowEnd::Line(line))
        | (Constraint::PointLineDistance { .. }, RowEnd::Line(line), RowEnd::Point(point)) => {
            Constraint::PointLineDistance { point, line, value }
        }
        // Between two lines: from the first one's start, as the Dimension tool's rows.
        (Constraint::PointLineDistance { .. }, RowEnd::Line(first), RowEnd::Line(line)) => {
            Constraint::PointLineDistance {
                point: line_points(doc, first)?.0,
                line,
                value,
            }
        }
        // Between two points: to a line of the row's through either.
        (Constraint::PointLineDistance { .. }, RowEnd::Point(a), RowEnd::Point(b)) => {
            let (point, line) = line_through(doc, a, u)
                .map(|l| (b, l))
                .or_else(|| line_through(doc, b, u).map(|l| (a, l)))?;
            Constraint::PointLineDistance { point, line, value }
        }
        _ => return None,
    };
    let value = drift_solver::measure(doc, &c)?;
    (value.abs() > SAME).then(|| c.with_value(value))
}

/// One dimension of a row: its ends, the lower along the row first.
#[derive(Clone, Debug)]
struct Link {
    id: SheetAnnotationId,
    was: SheetAnnotation,
    ends: [RowEnd; 2],
    t: [f64; 2],
}

/// The row a sheet dimension is in.
struct Row {
    port: drift_core::PortId,
    like: Constraint,
    u: DVec2,
    /// Where the row's line is across `u`, on the paper (mm).
    level: f64,
    view: drift_core::PlacedView,
    /// Its dimensions, in order along the row.
    links: Vec<Link>,
}

impl Row {
    /// Where a new dimension's label goes (paper mm from its anchor) to be on the row's
    /// line, in the middle of the dimension.
    fn label(&self, doc: &Document, measure: &Constraint) -> Option<DVec2> {
        let n = self.u.perp();
        let anchor = self.view.to_paper(dimension_anchor(doc, measure)?);
        // (The row's line is across the way it runs on the paper; a label is kept along the
        // model's axes.)
        Some(n * (self.level - anchor.dot(self.view.paper_way(n))))
    }

    /// `end` along the row.
    fn along(&self, doc: &Document, end: RowEnd) -> Option<f64> {
        match end {
            RowEnd::Point(p) => Some(doc.ref_point(p)?.dot(self.u)),
            RowEnd::Line(l) => {
                let (a, _) = line_points(doc, l)?;
                Some(doc.point(a).ok()?.dot(self.u))
            }
        }
    }

    /// Whether `end` is on the line through the row's own points (for a row between points).
    fn on_line(&self, doc: &Document, end: RowEnd) -> bool {
        let RowEnd::Point(p) = end else {
            return false;
        };
        let at = |e: RowEnd| match e {
            RowEnd::Point(q) => doc.ref_point(q),
            RowEnd::Line(_) => None,
        };
        let (Some(p), Some(first)) = (
            doc.ref_point(p),
            self.links.first().and_then(|l| at(l.ends[0])),
        ) else {
            return false;
        };
        let reach = self
            .links
            .iter()
            .flat_map(|l| l.t)
            .chain([p.dot(self.u)])
            .fold(1.0_f64, |m, t| m.max((t - first.dot(self.u)).abs()));
        (p - first).perp_dot(self.u).abs() <= ON_LINE * reach
    }

    /// `was` measuring `measure` instead, on the row's line.
    fn remeasured(
        &self,
        doc: &Document,
        was: &SheetAnnotation,
        measure: Constraint,
    ) -> Option<SheetAnnotation> {
        let mut a = was.clone();
        let SheetAnnotation::Dimension {
            measure: m,
            label,
            spot,
            ..
        } = &mut a
        else {
            return None;
        };
        *label = Some(self.label(doc, &measure)?);
        *m = measure;
        *spot = None;
        Some(a)
    }

    fn ids(&self) -> Vec<SheetAnnotationId> {
        self.links.iter().map(|l| l.id).collect()
    }
}

/// Said when a row's dimension is gone or no longer measures anything.
const GONE: &str = "the dimension is no longer there";

impl Editor {
    /// The row of `ids` (the first is the one clicked, whose label is `label` paper mm from
    /// its anchor now, placed or not).
    fn sheet_row(
        &self,
        sheet: SheetId,
        ids: &[SheetAnnotationId],
        label: DVec2,
    ) -> Result<Row, EditError> {
        let gone = || EditError::Invalid(GONE.into());
        let doc = &self.doc;
        let s = doc.sheet(sheet).ok_or_else(gone)?;
        let first = ids.first().ok_or_else(gone)?;
        let Some(SheetAnnotation::Dimension { port, measure, .. }) = s.annotations.get(first)
        else {
            return Err(gone());
        };
        let (port, like) = (*port, *measure);
        let u = measure_dir(doc, &like).ok_or_else(|| {
            EditError::Invalid("only a dimension along a line has a chain of points".into())
        })?;
        let view = doc.port_view(s, port).ok_or_else(gone)?;
        let anchor = dimension_anchor(doc, &like).ok_or_else(gone)?;
        let level = (view.to_paper(anchor) + view.paper_way(label)).dot(view.paper_way(u.perp()));
        let mut links: Vec<Link> = ids
            .iter()
            .filter_map(|id| {
                let was = s.annotations.get(id)?;
                let SheetAnnotation::Dimension {
                    port: p, measure, ..
                } = was
                else {
                    return None;
                };
                let alike = *p == port
                    && std::mem::discriminant(measure) == std::mem::discriminant(&like)
                    && measure_dir(doc, measure).is_some_and(|v| u.perp_dot(v).abs() <= ON_LINE);
                let [a, b] = ends(doc, measure).filter(|_| alike)?;
                let (ta, tb) = (a.1.dot(u), b.1.dot(u));
                Some(if ta <= tb {
                    Link {
                        id: *id,
                        was: was.clone(),
                        ends: [a.0, b.0],
                        t: [ta, tb],
                    }
                } else {
                    Link {
                        id: *id,
                        was: was.clone(),
                        ends: [b.0, a.0],
                        t: [tb, ta],
                    }
                })
            })
            .collect();
        links.sort_by(|a, b| a.t[0].total_cmp(&b.t[0]).then(a.t[1].total_cmp(&b.t[1])));
        if links.is_empty() {
            return Err(gone());
        }
        Ok(Row {
            port,
            like,
            u,
            level,
            view,
            links,
        })
    }

    /// Whether `pick` can be a point of the row sheet dimension `id` is in: a point for a
    /// row between points; for a row square to lines, a line alongside them too.
    pub fn row_takes(&self, sheet: SheetId, id: SheetAnnotationId, pick: RowEnd) -> bool {
        let Some(SheetAnnotation::Dimension { measure, .. }) = self.doc.sheet_annotation(sheet, id)
        else {
            return false;
        };
        match (pick, measure) {
            (RowEnd::Point(p), _) => self.doc.ref_point(p).is_some(),
            (RowEnd::Line(l), Constraint::PointLineDistance { .. }) => {
                measure_dir(&self.doc, measure).is_some_and(|u| square_to(&self.doc, l, u))
            }
            (RowEnd::Line(_), _) => false,
        }
    }

    /// Add `pick` to the row of sheet dimensions `ids` (the first is the one clicked, its
    /// label `label` paper mm from its anchor now): the dimension that spans it becomes two,
    /// or, past the row's ends, a new one reaches it from the nearer end. One undoable step.
    /// Returns the row's dimensions after, in order along it.
    pub fn add_row_point(
        &mut self,
        sheet: SheetId,
        ids: &[SheetAnnotationId],
        label: DVec2,
        pick: RowEnd,
    ) -> Result<Vec<SheetAnnotationId>, EditError> {
        let row = self.sheet_row(sheet, ids, label)?;
        let doc = &self.doc;
        let refuse = |why: &str| Err(EditError::Invalid(why.into()));
        if let RowEnd::Line(l) = pick
            && !(matches!(row.like, Constraint::PointLineDistance { .. })
                && square_to(doc, l, row.u))
        {
            return refuse("click a point, or a line alongside the chain's lines");
        }
        let Some(t) = row.along(doc, pick) else {
            return refuse("that can't be dimensioned to");
        };
        let ends = row.links.iter().flat_map(|l| l.ends.into_iter().zip(l.t));
        if ends
            .clone()
            .any(|(e, at)| e == pick || (at - t).abs() <= SAME)
        {
            return refuse("the chain already has a point there");
        }
        let unmade = "no dimension can be made to there along the chain";
        // An aligned chain measures between its points: one off its line would make
        // dimensions that run askew of it.
        if matches!(row.like, Constraint::Distance { .. }) && !row.on_line(doc, pick) {
            return refuse(
                "that point is off the chain's line: an aligned chain takes points on its line",
            );
        }
        // The dimension that spans it becomes two; else the nearest end reaches it.
        let spans = row
            .links
            .iter()
            .enumerate()
            .find(|(_, l)| l.t[0] < t && t < l.t[1]);
        let (changed, added) = match spans {
            Some((k, l)) => {
                let (Some(low), Some(high)) = (
                    link(doc, &row.like, row.u, l.ends[0], pick),
                    link(doc, &row.like, row.u, pick, l.ends[1]),
                ) else {
                    return refuse(unmade);
                };
                (Some((k, l, low)), high)
            }
            None => {
                let Some((end, at)) =
                    ends.min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs()))
                else {
                    return refuse(unmade);
                };
                let (from, to) = if at < t { (end, pick) } else { (pick, end) };
                let Some(new) = link(doc, &row.like, row.u, from, to) else {
                    return refuse(unmade);
                };
                (None, new)
            }
        };
        // The new one looks as the one it came from (or the one clicked) does.
        let source = changed.as_ref().map(|(_, l, _)| *l).or(row.links.first());
        let Some(SheetAnnotation::Dimension { look, .. }) = source.map(|l| &l.was) else {
            return refuse(GONE);
        };
        let Some(at) = row.label(doc, &added) else {
            return refuse(unmade);
        };
        let mut new = SheetAnnotation::dimension(row.port, added, Some(at));
        if let SheetAnnotation::Dimension { look: l, .. } = &mut new {
            *l = *look;
        }
        let change = match &changed {
            Some((_, l, low)) => match row.remeasured(doc, &l.was, *low) {
                Some(a) => Some((l.id, a)),
                None => return refuse(unmade),
            },
            None => None,
        };
        let mut after = row.ids();
        let split = changed.as_ref().map(|(k, ..)| *k);
        let made = self.sheet_step("Add point to dimension chain", |ed| {
            if let Some((id, a)) = change {
                ed.doc.set_sheet_annotation(sheet, id, a)?;
            }
            ed.doc.add_sheet_annotation(sheet, new)
        })?;
        // In order along the row: after the one it was split from, else at the end it grew.
        let place = match split {
            Some(k) => k + 1,
            None if row.links.first().is_some_and(|l| t < l.t[0]) => 0,
            None => after.len(),
        };
        after.insert(place.min(after.len()), made);
        Ok(after)
    }

    /// Take the point nearest `at` (in the model, within `reach` along the row) out of the
    /// row of sheet dimensions `ids` (as for [`add_row_point`](Self::add_row_point)): the
    /// two dimensions that meet there become one, or the row's end dimension goes. One
    /// undoable step. Returns the row's dimensions after, in order along it.
    pub fn remove_row_point(
        &mut self,
        sheet: SheetId,
        ids: &[SheetAnnotationId],
        label: DVec2,
        at: DVec2,
        reach: f64,
    ) -> Result<Vec<SheetAnnotationId>, EditError> {
        let row = self.sheet_row(sheet, ids, label)?;
        let doc = &self.doc;
        let refuse = |why: &str| Err(EditError::Invalid(why.into()));
        let t = at.dot(row.u);
        let Some(point) = row
            .links
            .iter()
            .flat_map(|l| l.t)
            .filter(|p| (p - t).abs() <= reach)
            .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
        else {
            return refuse("click one of the chain's points");
        };
        let meeting = |end: bool| -> Vec<&Link> {
            let at = |l: &Link| if end { l.t[1] } else { l.t[0] };
            row.links
                .iter()
                .filter(|l| (at(l) - point).abs() <= SAME)
                .collect()
        };
        let (below, above) = (meeting(true), meeting(false));
        let (keep, drop) = match (below.as_slice(), above.as_slice()) {
            (&[la], &[lb]) => {
                let merged = link(doc, &row.like, row.u, la.ends[0], lb.ends[1])
                    .and_then(|m| row.remeasured(doc, &la.was, m));
                let Some(merged) = merged else {
                    return refuse("no dimension can be made across that point");
                };
                (Some((la.id, merged)), lb.id)
            }
            (&[end], &[]) | (&[], &[end]) if row.links.len() > 1 => (None, end.id),
            (&[_], &[]) | (&[], &[_]) => {
                return refuse("that would leave no chain: delete the dimension instead");
            }
            _ => return refuse("more than two dimensions meet there"),
        };
        self.sheet_step("Remove point from dimension chain", |ed| {
            if let Some((id, a)) = keep {
                ed.doc.set_sheet_annotation(sheet, id, a)?;
            }
            ed.doc.remove_sheet_annotation(sheet, drop);
            Ok(())
        })?;
        Ok(row.ids().into_iter().filter(|id| *id != drop).collect())
    }

    /// What a click at `paper` adds to the row sheet dimension `id` is in, picked through
    /// that dimension's viewport within `reach` (paper mm): a point (a line's nearer end
    /// for a row between points), or for a row square to lines a line alongside them.
    pub fn row_pick(
        &self,
        sheet: SheetId,
        id: SheetAnnotationId,
        paper: DVec2,
        reach: f64,
    ) -> Option<RowEnd> {
        let s = self.doc.sheet(sheet)?;
        let SheetAnnotation::Dimension { port, measure, .. } = s.annotations.get(&id)? else {
            return None;
        };
        let v = self.doc.port_view(s, *port)?;
        let world = v.to_world(paper);
        let out = self.left_out(&v.hidden_layers, &v.hidden_things);
        let mut p = crate::editor::Pointer::new(world, reach * v.scale);
        p.snap = self
            .sketch_snap(
                world,
                drift_geom::SnapOptions {
                    tolerance: p.tolerance,
                    grid: None,
                    from: None,
                },
                |e| out.entity(&self.doc, e),
            )
            .filter(|s| s.kind.is_point() && s.kind != drift_geom::SnapKind::Grid);
        let (to, ..) = self.leader_spot(&p, &out)?;
        let pick = match to {
            drift_core::Anchor::Point(p) => RowEnd::Point(p),
            drift_core::Anchor::Curve { curve, .. } => {
                let (a, b) = line_points(&self.doc, curve)?;
                if matches!(measure, Constraint::PointLineDistance { .. }) {
                    RowEnd::Line(curve)
                } else {
                    let d = |q: EntityId| self.doc.point(q).map(|q| q.distance(world)).ok();
                    RowEnd::Point(if d(a)? <= d(b)? { a } else { b })
                }
            }
            drift_core::Anchor::Free(_) => return None,
        };
        self.row_takes(sheet, id, pick).then_some(pick)
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Bounds, Sheet, View, Viewport};

    use super::*;
    use crate::sheet_annotations::SheetPort;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    /// Points at x = 0, 100, 250 and 400 and upright lines at x = 0, 200 and 500, in a 1:10
    /// view on a sheet.
    struct Plan {
        ed: Editor,
        points: Vec<EntityId>,
        lines: Vec<EntityId>,
        sheet: SheetId,
        port: SheetPort,
    }

    fn plan() -> Plan {
        let mut doc = Document::new();
        let points: Vec<EntityId> = [0.0, 100.0, 250.0, 400.0]
            .into_iter()
            .map(|x| doc.add_point(V(x, 600.0)))
            .collect();
        let lines = [0.0, 200.0, 500.0]
            .into_iter()
            .map(|x| {
                let (a, b) = (doc.add_point(V(x, 0.0)), doc.add_point(V(x, 300.0)));
                doc.add_line(a, b).unwrap()
            })
            .collect();
        let view = doc.add_view(View::new(
            "Plan",
            Bounds {
                min: V(-250.0, -250.0),
                max: V(750.0, 750.0),
            },
            10.0,
        ));
        let mut s = Sheet::new("A-101");
        s.viewports.push(Viewport::new(view, V(200.0, 150.0)));
        let port = SheetPort::of(&s, 0).unwrap();
        let sheet = doc.add_sheet(s);
        Plan {
            ed: Editor::new(doc),
            points,
            lines,
            sheet,
            port,
        }
    }

    impl Plan {
        fn horizontal(&mut self, a: usize, b: usize) -> SheetAnnotationId {
            let c = Constraint::HorizontalDistance {
                a: self.points[a],
                b: self.points[b],
                value: 0.0,
            };
            self.ed
                .add_sheet_dimension(self.sheet, self.port, c, Some(V(0.0, 200.0)))
                .unwrap()
        }

        /// What it measures, reading what the geometry measures now (a sheet dimension
        /// keeps no value of its own).
        fn measure(&self, id: SheetAnnotationId) -> Constraint {
            match self.ed.doc.sheet_annotation(self.sheet, id) {
                Some(SheetAnnotation::Dimension { measure, .. }) => {
                    measure.with_value(drift_solver::measure(&self.ed.doc, measure).unwrap())
                }
                other => panic!("a dimension, not {other:?}"),
            }
        }

        /// Where its dimension line is across the row, on the paper.
        fn level(&self, id: SheetAnnotationId) -> f64 {
            let s = self.ed.doc.sheet(self.sheet).unwrap();
            let Some(SheetAnnotation::Dimension {
                port,
                measure,
                label,
                ..
            }) = s.annotations.get(&id)
            else {
                panic!("a dimension")
            };
            let view = self.ed.doc.port_view(s, *port).unwrap();
            let u = measure_dir(&self.ed.doc, measure).unwrap();
            let anchor = view.to_paper(dimension_anchor(&self.ed.doc, measure).unwrap());
            (anchor + label.unwrap()).dot(u.perp())
        }

        fn count(&self) -> usize {
            self.ed.doc.sheet(self.sheet).unwrap().annotations.len()
        }
    }

    fn span(c: Constraint) -> (EntityId, EntityId, f64) {
        match c {
            Constraint::HorizontalDistance { a, b, value } => (a, b, value),
            other => panic!("a horizontal dimension, not {other:?}"),
        }
    }

    /// A row in a turned view stays on its line, its labels as they are in a level one.
    #[test]
    fn a_row_split_in_a_turned_view_stays_on_its_line() {
        let labels = |turn| {
            let mut p = plan();
            let mut s = p.ed.doc.sheet(p.sheet).unwrap().clone();
            s.viewports[0].turn = turn;
            p.ed.doc.set_sheet(p.sheet, s);
            let d = p.horizontal(0, 2);
            let end = RowEnd::Point(p.points[1]);
            let row =
                p.ed.add_row_point(p.sheet, &[d], V(0.0, 20.0), end)
                    .unwrap();
            let label = |id| match p.ed.doc.sheet_annotation(p.sheet, id) {
                Some(SheetAnnotation::Dimension { label: Some(l), .. }) => *l,
                other => panic!("{other:?}"),
            };
            [label(row[0]), label(row[1])]
        };
        let level = labels(drift_core::QuarterTurn::None);
        for turn in drift_core::QuarterTurn::ALL {
            let turned = labels(turn);
            for (a, b) in level.iter().zip(&turned) {
                assert!(a.distance(*b) < 1e-9, "{turn:?}: {a} {b}");
            }
        }
    }

    #[test]
    fn a_point_inside_a_dimension_splits_it_and_one_past_the_end_grows_the_row() {
        let mut p = plan();
        let d = p.horizontal(0, 2);
        let level = p.level(d);
        let depth = p.ed.history.undo_depth();
        let label = V(0.0, 20.0);
        // Inside: two dimensions, on the same line.
        let row =
            p.ed.add_row_point(p.sheet, &[d], label, RowEnd::Point(p.points[1]))
                .unwrap();
        assert_eq!(row.len(), 2);
        assert_eq!(row[0], d, "the one clicked keeps the lower part");
        assert_eq!(span(p.measure(row[0])), (p.points[0], p.points[1], 100.0));
        assert_eq!(span(p.measure(row[1])), (p.points[1], p.points[2], 150.0));
        for id in &row {
            assert!((p.level(*id) - level).abs() < 1e-9);
        }
        assert_eq!(p.ed.history.undo_depth(), depth + 1, "one step");
        // Past the end: the row grows from its last point.
        let row =
            p.ed.add_row_point(p.sheet, &row, label, RowEnd::Point(p.points[3]))
                .unwrap();
        assert_eq!(row.len(), 3);
        assert_eq!(span(p.measure(row[2])), (p.points[2], p.points[3], 150.0));
        assert!((p.level(row[2]) - level).abs() < 1e-9);
        // A point already in the row is refused, and nothing changes.
        let depth = p.ed.history.undo_depth();
        assert!(
            p.ed.add_row_point(p.sheet, &row, label, RowEnd::Point(p.points[1]))
                .is_err()
        );
        assert_eq!((p.count(), p.ed.history.undo_depth()), (3, depth));
        // Undo takes back the growth, then the split.
        p.ed.undo();
        assert_eq!(p.count(), 2);
        p.ed.undo();
        assert_eq!(p.count(), 1);
        assert_eq!(span(p.measure(d)), (p.points[0], p.points[2], 250.0));
    }

    #[test]
    fn a_point_taken_out_joins_its_neighbours_and_an_end_point_drops_the_end() {
        let mut p = plan();
        let row = [p.horizontal(0, 1), p.horizontal(1, 2), p.horizontal(2, 3)];
        let label = V(0.0, 20.0);
        let depth = p.ed.history.undo_depth();
        // Nowhere near a point of the row: refused.
        assert!(
            p.ed.remove_row_point(p.sheet, &row, label, V(180.0, 0.0), 10.0)
                .is_err()
        );
        // The point at x = 100, clicked anywhere on its extension line.
        let after =
            p.ed.remove_row_point(p.sheet, &row, label, V(103.0, 900.0), 10.0)
                .unwrap();
        assert_eq!(after, vec![row[0], row[2]]);
        assert_eq!(span(p.measure(row[0])), (p.points[0], p.points[2], 250.0));
        assert_eq!(p.ed.history.undo_depth(), depth + 1, "one step");
        // The row's last point: its end dimension goes.
        let after =
            p.ed.remove_row_point(p.sheet, &after, label, V(400.0, 0.0), 10.0)
                .unwrap();
        assert_eq!(after, vec![row[0]]);
        assert_eq!(p.count(), 1);
        // The last dimension's own ends stay: it is deleted as a dimension.
        assert!(
            p.ed.remove_row_point(p.sheet, &after, label, V(0.0, 0.0), 10.0)
                .is_err()
        );
        assert_eq!(p.count(), 1);
    }

    #[test]
    fn a_row_square_to_lines_takes_a_line_alongside_them() {
        let mut p = plan();
        // From the first line to the last, square to them.
        let (start, _) = line_points(&p.ed.doc, p.lines[0]).unwrap();
        let c = Constraint::PointLineDistance {
            point: start,
            line: p.lines[2],
            value: 0.0,
        };
        let d =
            p.ed.add_sheet_dimension(p.sheet, p.port, c, Some(V(0.0, -400.0)))
                .unwrap();
        assert!(p.ed.row_takes(p.sheet, d, RowEnd::Line(p.lines[1])));
        let row =
            p.ed.add_row_point(p.sheet, &[d], V(0.0, -40.0), RowEnd::Line(p.lines[1]))
                .unwrap();
        assert_eq!(row.len(), 2);
        let got: Vec<_> = row
            .iter()
            .map(|id| match p.measure(*id) {
                Constraint::PointLineDistance { line, value, .. } => (line, value),
                other => panic!("square to the lines, not {other:?}"),
            })
            .collect();
        assert_eq!(got, vec![(p.lines[1], 200.0), (p.lines[2], 300.0)]);
        assert!((p.level(row[0]) - p.level(row[1])).abs() < 1e-9);
        // And the line taken out again: one dimension, first line to last.
        let after =
            p.ed.remove_row_point(p.sheet, &row, V(0.0, -40.0), V(200.0, 50.0), 5.0)
                .unwrap();
        assert_eq!(after, vec![d]);
        match p.measure(d) {
            Constraint::PointLineDistance { point, line, value } => {
                assert_eq!((point, line), (start, p.lines[2]));
                assert!((value - 500.0).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_aligned_row_takes_only_points_on_its_line() {
        let mut p = plan();
        // Along a sloping line (3 : 4): its ends 200 apart, a point midway, and one off it
        // whose foot on the line is 100 along.
        let [a, mid, b, off] = [V(0.0, 0.0), V(80.0, 60.0), V(160.0, 120.0), V(50.0, 100.0)]
            .map(|at| p.ed.doc.add_point(at));
        let c = Constraint::Distance { a, b, value: 0.0 };
        let d =
            p.ed.add_sheet_dimension(p.sheet, p.port, c, Some(V(-6.0, 8.0)))
                .unwrap();
        let (count, depth) = (p.count(), p.ed.history.undo_depth());
        let label = V(-6.0, 8.0);
        let refused =
            p.ed.add_row_point(p.sheet, &[d], label, RowEnd::Point(off))
                .unwrap_err();
        assert!(
            refused.to_string().contains("off the chain's line"),
            "{refused}"
        );
        assert_eq!((p.count(), p.ed.history.undo_depth()), (count, depth));
        // On the line: two that run along it, and add up.
        let row =
            p.ed.add_row_point(p.sheet, &[d], label, RowEnd::Point(mid))
                .unwrap();
        let got: Vec<_> = row
            .iter()
            .map(|id| match p.measure(*id) {
                Constraint::Distance { a, b, value } => (a, b, value),
                other => panic!("aligned, not {other:?}"),
            })
            .collect();
        assert_eq!(got, vec![(a, mid, 100.0), (mid, b, 100.0)]);
        assert!((p.level(row[0]) - p.level(row[1])).abs() < 1e-9);
    }

    #[test]
    fn dimensions_that_meet_end_to_end_are_joined_and_one_past_a_gap_is_not() {
        let mut p = plan();
        let far = p.ed.doc.add_point(V(600.0, 600.0));
        let h = |a, b| Constraint::HorizontalDistance { a, b, value: 0.0 };
        let (c01, c12, c23) = (
            h(p.points[0], p.points[1]),
            h(p.points[1], p.points[2]),
            h(p.points[2], p.points[3]),
        );
        let gap = h(p.points[3], far);
        let doc = &p.ed.doc;
        // 0-100 and 100-250 meet; 400-600 is past a gap.
        assert_eq!(joined(doc, &[(0, c01), (2, gap), (1, c12)]), vec![0, 1]);
        // With 250-400 between, they are all one (found through each other).
        assert_eq!(
            joined(doc, &[(2, gap), (0, c01), (3, c23), (1, c12)]),
            vec![2, 3, 1, 0]
        );
        // One alone is itself.
        assert_eq!(joined(doc, &[(7, gap)]), vec![7]);
    }
}
