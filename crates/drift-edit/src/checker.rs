//! The sketch checker: ends that nearly meet but don't, ends that stop just short of a curve,
//! and curves of no length, each with a fix (as SolidWorks' Check Sketch for Feature finds
//! the gaps that keep a profile from closing).
//!
//! An open end is the end of a solid curve that nothing else uses, joins or holds on to (a
//! coincidence, a point-on-curve or a midpoint relation). Construction geometry and locked
//! curves are left alone.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Constraint, DVec2, EntityId, EntityKind, LineKind};
use drift_solver::Param;

use crate::editor::Editor;

/// What far-off geometry is, in words: "3 curves" (or points, where there are no curves).
pub fn far_off_count(doc: &drift_core::Document, ids: &[EntityId]) -> String {
    let curves = ids
        .iter()
        .filter(|id| doc.get(**id).is_some_and(|e| !e.kind.is_point()))
        .count();
    match (curves, ids.len()) {
        (1, _) => "1 curve".to_owned(),
        (0, 1) => "1 point".to_owned(),
        (0, n) => format!("{n} points"),
        (n, _) => format!("{n} curves"),
    }
}

/// Something the checker found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Issue {
    /// Two open ends `distance` apart that look meant to meet. Fixed by joining them into
    /// one point; `keep` is the one that stays where it is.
    Gap {
        keep: EntityId,
        join: EntityId,
        distance: f64,
    },
    /// An open end `distance` short of (or past) a curve. Fixed with a point-on-curve
    /// relation, which pulls it onto the curve; short of a wall, by moving it there (no
    /// relation holds sketch geometry to a wall: see [`crate::sandbox`]).
    Short {
        point: EntityId,
        curve: EntityId,
        distance: f64,
    },
    /// A line or arc with no length. Fixed by removing it (joining its ends).
    ZeroLength { curve: EntityId },
}

impl Issue {
    pub fn label(&self) -> &'static str {
        match self {
            Issue::Gap { .. } => "Gap between ends",
            Issue::Short { .. } => "End short of a curve",
            Issue::ZeroLength { .. } => "Curve of no length",
        }
    }

    /// The geometry it concerns (to pick and show).
    pub fn entities(&self) -> Vec<EntityId> {
        match *self {
            Issue::Gap { keep, join, .. } => vec![keep, join],
            Issue::Short { point, curve, .. } => vec![point, curve],
            Issue::ZeroLength { curve } => vec![curve],
        }
    }

    pub fn distance(&self) -> Option<f64> {
        match *self {
            Issue::Gap { distance, .. } | Issue::Short { distance, .. } => Some(distance),
            Issue::ZeroLength { .. } => None,
        }
    }
}

/// The two ends of a curve that has ends.
fn ends(kind: &EntityKind) -> Option<[EntityId; 2]> {
    match *kind {
        EntityKind::Line { a, b } | EntityKind::Bezier { a, b, .. } => Some([a, b]),
        EntityKind::Arc { start, end, .. } | EntityKind::EllipseArc { start, end, .. } => {
            Some([start, end])
        }
        _ => None,
    }
}

impl Editor {
    /// Of `ids`, the geometry reaching more than [`drift_core::FAR_MM`] from the origin (or
    /// not finite): the curves, or where there are none, the points.
    pub fn far_off_of(&self, ids: impl IntoIterator<Item = EntityId>) -> Vec<EntityId> {
        let mut curves = Vec::new();
        let mut points = Vec::new();
        for id in ids {
            let Some(e) = self.doc.get(id) else {
                continue;
            };
            let Some(shape) = self.doc.shape(id) else {
                continue;
            };
            if shape.bounds().is_far_off() {
                if e.kind.is_point() {
                    points.push(id);
                } else {
                    curves.push(id);
                }
            }
        }
        if curves.is_empty() { points } else { curves }
    }

    /// What the checker finds, nearest first within each kind: zero-length curves, then
    /// gaps, then ends short of a curve. `tolerance` is in mm.
    pub fn check_sketch(&self, tolerance: f64) -> Vec<Issue> {
        let doc = &self.doc;
        let solid = |id: EntityId| {
            doc.get(id)
                .is_some_and(|e| !e.kind.is_point() && e.style == LineKind::Solid)
                && !self.is_locked(id)
        };
        // Which solid curves each point ends.
        let mut ending: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        let mut issues = Vec::new();
        for (id, e) in doc.iter() {
            if !solid(id) {
                continue;
            }
            let Some([a, b]) = ends(&e.kind) else {
                continue;
            };
            ending.entry(a).or_default().push(id);
            ending.entry(b).or_default().push(id);
            let zero = match doc.shape(id) {
                Some(drift_core::Shape::Line { a, b }) => a.distance(b) < 1e-9,
                Some(drift_core::Shape::Arc { radius, sweep, .. }) => radius * sweep.abs() < 1e-9,
                _ => false,
            };
            if zero {
                issues.push(Issue::ZeroLength { curve: id });
            }
        }
        // Points held by a relation to something else are attached, not open.
        let attached: BTreeSet<EntityId> = doc
            .constraints()
            .flat_map(|(_, c)| match *c {
                Constraint::Coincident { a, b } => vec![a, b],
                Constraint::PointOnCurve { point, .. }
                | Constraint::Midpoint { point, .. }
                | Constraint::MidpointOf { point, .. }
                | Constraint::Corner { point, .. } => vec![point],
                _ => Vec::new(),
            })
            .collect();
        // Every other user of a point (a circle's centre, a curve's handle) counts too.
        let open: Vec<(EntityId, EntityId, DVec2)> = ending
            .iter()
            .filter(|(p, curves)| {
                curves.len() == 1 && !attached.contains(p) && doc.users_of(**p).count() == 1
            })
            .filter_map(|(p, curves)| Some((*p, curves[0], doc.point(*p).ok()?)))
            .collect();

        // Gaps: pairs of open ends within the tolerance, the closest first, each end in one
        // pair. Two ends of the same curve are its length, not a gap; ends on different
        // layers are never joined, so they aren't one either (#428).
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for i in 0..open.len() {
            for j in i + 1..open.len() {
                let d = open[i].2.distance(open[j].2);
                if d <= tolerance
                    && open[i].1 != open[j].1
                    && self.is_build(open[i].0) == self.is_build(open[j].0)
                    && crate::editor::points_share_layer(doc, open[i].0, open[j].0)
                {
                    pairs.push((d, i, j));
                }
            }
        }
        // (Those at an offset's end last: Fix leaves them, so they mustn't take an end that
        // another gap could close on.)
        let at_offset =
            |i: usize| self.offset_of(open[i].0).is_some() || self.array_of(open[i].0).is_some();
        let mut pairs: Vec<_> = pairs
            .into_iter()
            .map(|(d, i, j)| (at_offset(i) || at_offset(j), d, i, j))
            .collect();
        pairs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut used = vec![false; open.len()];
        let mut gaps = Vec::new();
        for (_, d, i, j) in pairs {
            if used[i] || used[j] {
                continue;
            }
            used[i] = true;
            used[j] = true;
            // The end more held by relations and dimensions stays; on a tie, the older.
            let held = |p: EntityId| doc.constraints_on(p).count();
            let (pi, pj) = (open[i].0, open[j].0);
            let (keep, join) = match held(pi).cmp(&held(pj)) {
                std::cmp::Ordering::Less => (pj, pi),
                std::cmp::Ordering::Greater => (pi, pj),
                std::cmp::Ordering::Equal if pi < pj => (pi, pj),
                std::cmp::Ordering::Equal => (pj, pi),
            };
            gaps.push(Issue::Gap {
                keep,
                join,
                distance: d,
            });
        }
        issues.extend(gaps);

        // Ends short of (or just past) another curve, among those not in a gap.
        let mut short = Vec::new();
        for (k, (p, own, at)) in open.iter().enumerate() {
            if used[k] {
                continue;
            }
            let nearest = self
                .index
                .near(*at, tolerance)
                .filter(|(id, _, d)| *id != *own && *d > 1e-9 && solid(*id))
                // (A wall's end isn't moved onto the sketch.)
                .filter(|(id, _, _)| !self.is_build(*p) || self.is_build(*id))
                // Not a curve it already shares a point with (a corner).
                .filter(|(id, _, _)| {
                    doc.get(*id).is_some_and(|e| {
                        !e.kind.points().any(|q| {
                            doc.get(*own)
                                .is_some_and(|o| o.kind.points().any(|r| r == q))
                        })
                    })
                })
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((curve, _, d)) = nearest {
                short.push(Issue::Short {
                    point: *p,
                    curve,
                    distance: d,
                });
            }
        }
        short.sort_by(|a, b| {
            a.distance()
                .unwrap_or(0.0)
                .total_cmp(&b.distance().unwrap_or(0.0))
        });
        issues.extend(short);
        issues
    }

    /// Fix one issue as one undo step. False (and nothing changed) if it can't be fixed
    /// without breaking a relation or dimension; the notice says why.
    pub fn fix_issue(&mut self, issue: &Issue) -> bool {
        let fixed = self.try_fix(issue, false, &mut Vec::new());
        if !fixed {
            let why = if self.at_offsets_end(issue) {
                "an end there belongs to an offset or an array, which follows what it came from"
            } else {
                "it conflicts with the relations or dimensions there"
            };
            self.out.notice = Some(format!(
                "Couldn't fix the {}: {why}",
                issue.label().to_lowercase()
            ));
        }
        fixed
    }

    /// Whether an issue is at an offset's own end: a gap there, or that end short of a curve.
    /// Fix leaves these: an offset makes its ends where its source puts them, so one joined
    /// would open again, or move the other curve off what holds it.
    pub fn at_offsets_end(&self, issue: &Issue) -> bool {
        match *issue {
            Issue::Gap { keep, join, .. } => [keep, join]
                .iter()
                .any(|p| self.offset_of(*p).is_some() || self.array_of(*p).is_some()),
            Issue::Short { point, .. } => {
                self.offset_of(point).is_some() || self.array_of(point).is_some()
            }
            Issue::ZeroLength { .. } => false,
        }
    }

    /// Fix every issue it can, as one undo step. Returns how many were fixed and how many
    /// were left (those that would break a relation or dimension, those at an offset's end,
    /// or those already gone).
    pub fn fix_issues(&mut self, issues: &[Issue]) -> (usize, usize) {
        let mut fixed = 0;
        let mut on_walls = Vec::new();
        for issue in issues {
            if self.try_fix(issue, fixed > 0, &mut on_walls) {
                fixed += 1;
            }
        }
        (fixed, issues.len() - fixed)
    }

    /// Apply a fix in its own transaction and keep it if the sketch still solves; `merge`
    /// folds it into the last undo step. `on_walls` is the ends this run has moved onto
    /// walls, and where: no relation holds them there, so a later fix mustn't move them.
    fn try_fix(
        &mut self,
        issue: &Issue,
        merge: bool,
        on_walls: &mut Vec<(EntityId, DVec2)>,
    ) -> bool {
        if self.at_offsets_end(issue) {
            return false;
        }
        self.doc.begin();
        // The end a gap closes on, and the one moved onto a wall.
        let mut kept = None;
        let mut placed = None;
        let applied = match *issue {
            Issue::Gap { keep, join, .. } => {
                kept = (crate::editor::points_share_layer(&self.doc, keep, join)
                    && self.is_build(keep) == self.is_build(join))
                .then(|| self.doc.join_points(join, keep).ok())
                .flatten();
                kept.is_some()
            }
            Issue::Short { point, curve, .. }
                if self.crosses_sandbox(&Constraint::PointOnCurve { point, curve }) =>
            {
                placed = self
                    .doc
                    .point(point)
                    .ok()
                    .zip(self.doc.shape(curve))
                    .filter(|_| !self.is_build(point))
                    .map(|(at, shape)| drift_geom::nearest_point(&shape, at));
                placed.is_some_and(|at| self.doc.set_point(point, at).is_ok())
            }
            Issue::Short { point, curve, .. } => {
                self.doc.contains(point)
                    && self.doc.contains(curve)
                    && self
                        .doc
                        .add_constraint(Constraint::PointOnCurve { point, curve })
                        .is_ok()
            }
            Issue::ZeroLength { curve } => match self.doc.get(curve).map(|e| e.kind) {
                Some(kind) => {
                    let [a, b] = ends(&kind).unwrap_or([curve, curve]);
                    self.release_from_fills(curve);
                    self.doc.delete([curve]);
                    // Whatever else met at its two ends now meets at one (or, between two
                    // constants, it can't, and the curve stays).
                    !(self.doc.contains(a) && self.doc.contains(b) && a != b)
                        || self.doc.join_points(b, a) != Err(drift_core::DocumentError::Constant)
                }
                None => false,
            },
        };
        if !applied {
            self.doc.rollback();
            self.sync();
            return false;
        }
        // What the fix moves onto stays where it is: the kept end, or the curve reached.
        let held: Vec<EntityId> = match *issue {
            Issue::Gap { .. } => kept.into_iter().collect(),
            Issue::Short { point, .. } if placed.is_some() => vec![point],
            Issue::Short { curve, .. } => self.doc.defining_points([curve]).into_iter().collect(),
            Issue::ZeroLength { .. } => Vec::new(),
        };
        let mut hold: Vec<Param> = held.into_iter().flat_map(Param::point).collect();
        if let Issue::Short { curve, .. } = *issue
            && matches!(
                self.doc.get(curve).map(|e| e.kind),
                Some(EntityKind::Circle { .. })
            )
        {
            hold.push(Param::Radius(curve));
        }
        let before = on_walls.len();
        if let (Issue::Short { point, .. }, Some(at)) = (*issue, placed) {
            on_walls.push((point, at));
        }
        hold.extend(on_walls.iter().flat_map(|(p, _)| Param::point(*p)));
        let report = self.solve(&hold);
        // (An end that something holds goes back where it was, and one brought to a wall
        // before may be pulled off it: not fixed.)
        let off_wall = on_walls.iter().any(|(p, at)| {
            let near = drift_geom::intersect::tolerance(at.abs().max_element());
            self.doc.point(*p).is_ok_and(|p| p.distance(*at) > near)
        });
        // (Nor does a fix move what is on a locked layer: see `Editor::commit`.)
        if self.new_conflicts(&report) || off_wall || self.doc.held_moved_in_transaction().is_some()
        {
            on_walls.truncate(before);
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.cut_ties();
        let tied = self.makes_a_tie();
        self.follow_offsets();
        self.follow_arrays();
        self.drop_made_angles();
        // (After the offsets: a reference may measure one.)
        self.refresh_driven();
        let was_broken = self.broken_links().clone();
        let followed = self.follow_links();
        let took_locked = followed.changed && self.doc.locked_moved_in_transaction().is_some();
        if tied || followed.refused || took_locked {
            on_walls.truncate(before);
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.follow_fills();
        self.settle_array_fills();
        let tx = self.doc.commit("Fix sketch");
        if merge {
            self.history.merge_into_last(tx);
        } else {
            self.history.push(tx);
        }
        self.sync();
        self.tell_links(&was_broken, followed.held);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new drawing's gap tolerance (mm).
    const DEFAULT_TOLERANCE: f64 = drift_core::DrawingRules::DEFAULT_GAP_TOLERANCE;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A 10 × 10 square of four lines whose top-right corner is 0.2 apart, with
    /// a line to the right that stops 0.3 short of the right side.
    fn nearly_closed(ed: &mut Editor) -> [EntityId; 5] {
        ed.doc.begin();
        let p = |ed: &mut Editor, at| ed.doc.add_point(at);
        let (a, b, c, c2, d) = (
            p(ed, v(0.0, 0.0)),
            p(ed, v(10.0, 0.0)),
            p(ed, v(10.0, 10.0)),
            p(ed, v(10.0, 10.2)),
            p(ed, v(0.0, 10.0)),
        );
        ed.doc.add_line(a, b).unwrap();
        ed.doc.add_line(b, c).unwrap();
        ed.doc.add_line(c2, d).unwrap();
        ed.doc.add_line(d, a).unwrap();
        let (e, f) = (p(ed, v(20.0, 5.0)), p(ed, v(10.3, 5.0)));
        ed.doc.add_line(e, f).unwrap();
        ed.commit("Setup");
        [c, c2, f, b, a]
    }

    #[test]
    fn finds_gaps_and_short_ends_and_fixes_them() {
        let mut ed = Editor::default();
        let [c, c2, f, ..] = nearly_closed(&mut ed);
        assert!(ed.regions().is_empty(), "the gap keeps it from closing");
        let issues = ed.check_sketch(DEFAULT_TOLERANCE);
        assert_eq!(issues.len(), 2, "{issues:?}");
        let Issue::Gap {
            keep,
            join,
            distance,
        } = issues[0]
        else {
            panic!("{issues:?}");
        };
        assert_eq!((keep, join), (c, c2), "the older end stays");
        assert!((distance - 0.2).abs() < 1e-9);
        let Issue::Short {
            point, distance, ..
        } = issues[1]
        else {
            panic!("{issues:?}");
        };
        assert_eq!(point, f);
        assert!((distance - 0.3).abs() < 1e-9);
        // A tighter tolerance finds only the gap; a looser one nothing more.
        assert_eq!(ed.check_sketch(0.25).len(), 1);

        // Fixing all: one undo step; the square closes and the line reaches the side.
        assert_eq!(ed.fix_issues(&issues), (2, 0));
        assert!(!ed.doc.contains(c2), "joined into one point");
        assert_eq!(ed.regions().len(), 1, "closed");
        assert!(
            (ed.doc.point(f).unwrap().x - 10.0).abs() < 1e-6,
            "on the side"
        );
        assert!(ed.check_sketch(DEFAULT_TOLERANCE).is_empty());
        ed.undo();
        assert!(ed.doc.contains(c2));
        assert_eq!(ed.check_sketch(DEFAULT_TOLERANCE).len(), 2);
    }

    /// Reference dimensions read the true distance straight after Fix and Fix all (#798), and
    /// undo puts back what they read before.
    #[test]
    fn reference_dimensions_follow_a_fix() {
        for all in [false, true] {
            let mut ed = Editor::default();
            let [c, c2, f, _, a] = nearly_closed(&mut ed);
            // (To both ends at the gap: the older one stays.)
            let ids = [f, c2, c].map(|b| {
                let across = Constraint::Distance { a, b, value: 0.0 };
                ed.add_driven_dimension(across, None).unwrap()
            });
            let read = |ed: &Editor| ids.map(|id| ed.doc.constraint(id).unwrap().value().unwrap());
            let before = read(&ed);
            let issues = ed.check_sketch(DEFAULT_TOLERANCE);
            assert_eq!(issues.len(), 2, "{issues:?}");
            if all {
                assert_eq!(ed.fix_issues(&issues), (2, 0));
            } else {
                assert!(issues.iter().all(|i| ed.fix_issue(i)));
            }
            // The short end is on the side now, and the corner is the older end's.
            let true_to = [v(10.0, 5.0), v(10.0, 10.0), v(10.0, 10.0)].map(|p| p.length());
            for (now, want) in read(&ed).into_iter().zip(true_to) {
                assert!((now - want).abs() < 1e-6, "{now} for {want}, all: {all}");
            }
            for _ in 0..if all { 1 } else { 2 } {
                assert!(ed.undo());
            }
            assert_eq!(read(&ed), before, "all: {all}");
        }
    }

    /// An offset follows a source that a fix moves, and a reference dimension on it reads where
    /// it is then; undo and redo take both along.
    #[test]
    fn an_offset_follows_a_fix() {
        for all in [false, true] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let [a, b, c, d] = [v(0.0, 0.0), v(100.0, 0.0), v(100.4, 0.6), v(100.0, 80.0)]
                .map(|at| ed.doc.add_point(at));
            ed.doc.add_line(a, b).unwrap();
            let source = ed.doc.add_line(c, d).unwrap();
            ed.commit("Setup");
            let x = ed.offset(source, 5.0, v(120.0, 40.0)).unwrap();
            let piece = ed.offset_curves(x)[0];
            let [low, _] = ends(&ed.doc.get(piece).unwrap().kind).unwrap();
            let across = |b| Constraint::Distance { a, b, value: 0.0 };
            let id = ed.add_driven_dimension(across(low), None).unwrap();
            // (Held by more, so the corner is `b` and the source's end moves.)
            ed.add_driven_dimension(across(b), None).unwrap();
            let read = |ed: &Editor| {
                let value = ed.doc.constraint(id).unwrap().value().unwrap();
                (ed.doc.point(low).unwrap(), value)
            };
            let before = read(&ed);
            let issues = ed.check_sketch(1.0);
            assert!(
                matches!(issues[..], [Issue::Gap { keep, .. }] if keep == b),
                "{issues:?}"
            );
            if all {
                assert_eq!(ed.fix_issues(&issues), (1, 0));
            } else {
                assert!(ed.fix_issue(&issues[0]));
            }
            let after = read(&ed);
            assert!(after.0.distance(v(105.0, 0.0)) < 1e-6, "{after:?}");
            assert!((after.1 - 105.0).abs() < 1e-6, "{after:?}");
            assert!(ed.undo());
            assert_eq!(read(&ed), before);
            assert!(ed.redo());
            assert_eq!(read(&ed), after);
        }
    }

    /// Fix and Fix all leave the gaps at an offset's end: nothing moves, there is no undo
    /// step, and the reason given is the offset.
    fn leaves_gaps_at_offsets(ed: &mut Editor, tolerance: f64, gaps: usize) {
        let issues = ed.check_sketch(tolerance);
        assert_eq!(issues.len(), gaps, "{issues:?}");
        let state = |ed: &Editor| (ed.doc.revision(), ed.history.recorded());
        let before = state(ed);
        for issue in &issues {
            assert!(ed.at_offsets_end(issue), "{issue:?}");
            assert!(!ed.fix_issue(issue));
            let why = ed.out.notice.take().unwrap();
            assert!(why.contains("offset") && !why.contains("conflict"), "{why}");
        }
        assert_eq!(ed.fix_issues(&issues), (0, gaps));
        assert_eq!(state(ed), before, "nothing changed");
        assert_eq!(ed.check_sketch(tolerance), issues);
    }

    /// The line (0,0) to (100,0) offset by 5, so the offset ends at (100, 5), and a line from
    /// (100.4, 5.2), drawn before it or after. The line's ends.
    fn a_line_near_an_offsets_end(ed: &mut Editor, line_first: bool) -> [EntityId; 2] {
        let line = |ed: &mut Editor, a, b| {
            ed.doc.begin();
            let [a, b] = [a, b].map(|at| ed.doc.add_point(at));
            let id = ed.doc.add_line(a, b).unwrap();
            ed.commit("Line");
            (id, [a, b])
        };
        let near = |ed: &mut Editor| line(ed, v(100.4, 5.2), v(150.0, 5.2)).1;
        let first = line_first.then(|| near(ed));
        let (source, _) = line(ed, v(0.0, 0.0), v(100.0, 0.0));
        ed.offset(source, 5.0, v(50.0, 20.0)).unwrap();
        first.unwrap_or_else(|| near(ed))
    }

    #[test]
    fn fix_leaves_gaps_at_an_offsets_end() {
        for line_first in [true, false] {
            // Free, held by a reference, fixed in place, and dimensioned.
            for held in 0..4 {
                let mut ed = Editor::default();
                let [a, b] = a_line_near_an_offsets_end(&mut ed, line_first);
                let across = Constraint::Distance { a, b, value: 49.6 };
                let at = ed.doc.point(a).unwrap();
                match held {
                    0 => {}
                    1 => drop(ed.add_driven_dimension(across, None).unwrap()),
                    2 => {
                        let fix = Constraint::Fix { point: a, at };
                        ed.add_constraints("Fix", &[fix]).unwrap();
                    }
                    _ => drop(ed.add_dimension(across, None).unwrap()),
                }
                leaves_gaps_at_offsets(&mut ed, 1.0, 1);
            }
        }
    }

    #[test]
    fn fix_leaves_gaps_between_offsets_and_from_a_line_to_its_own() {
        // Between two offsets' ends (and their sources', far enough off to be no gap).
        let mut ed = Editor::default();
        ed.doc.begin();
        let points = [v(0.0, 0.0), v(100.0, 0.0), v(105.3, 5.0), v(105.3, 80.0)]
            .map(|at| ed.doc.add_point(at));
        let one = ed.doc.add_line(points[0], points[1]).unwrap();
        let two = ed.doc.add_line(points[2], points[3]).unwrap();
        ed.commit("Setup");
        ed.offset(one, 5.0, v(50.0, 20.0)).unwrap();
        ed.offset(two, 5.0, v(50.0, 40.0)).unwrap();
        leaves_gaps_at_offsets(&mut ed, 1.0, 1);

        // A line within the tolerance of its own offset.
        let mut ed = Editor::default();
        ed.doc.begin();
        let [a, b] = [v(0.0, 0.0), v(100.0, 0.0)].map(|at| ed.doc.add_point(at));
        let source = ed.doc.add_line(a, b).unwrap();
        ed.commit("Setup");
        ed.offset(source, 0.4, v(50.0, 20.0)).unwrap();
        leaves_gaps_at_offsets(&mut ed, DEFAULT_TOLERANCE, 2);
    }

    /// An ordinary gap still closes where an offset's end is nearer, and Fix all counts only
    /// it.
    #[test]
    fn an_ordinary_gap_closes_beside_an_offsets_end() {
        let mut ed = Editor::default();
        let [a, _] = a_line_near_an_offsets_end(&mut ed, true);
        ed.doc.begin();
        let [c, d] = [v(100.4, 5.9), v(100.4, 60.0)].map(|at| ed.doc.add_point(at));
        ed.doc.add_line(c, d).unwrap();
        ed.commit("Other");
        let issues = ed.check_sketch(1.0);
        assert!(
            matches!(issues[0], Issue::Gap { keep, join, .. } if (keep, join) == (a, c)),
            "{issues:?}"
        );
        // (The offset's end is then short of the line: left, not said to be fixed.)
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(ed.at_offsets_end(&issues[1]));
        assert_eq!(ed.fix_issues(&issues), (1, 1));
        assert!(!ed.doc.contains(c));
        assert_eq!(ed.doc.point(a).unwrap(), v(100.4, 5.2));
    }

    #[test]
    fn the_held_end_stays_and_conflicts_are_left() {
        let mut ed = Editor::default();
        let [c, c2, ..] = nearly_closed(&mut ed);
        // The newer end is fixed where it is: it stays, the older one moves to it.
        ed.doc.begin();
        ed.doc
            .add_constraint(Constraint::Fix {
                point: c2,
                at: v(10.0, 10.2),
            })
            .unwrap();
        ed.commit("Fix");
        let gap = ed.check_sketch(DEFAULT_TOLERANCE)[0];
        assert!(matches!(gap, Issue::Gap { keep, join, .. } if keep == c2 && join == c));
        assert!(ed.fix_issue(&gap));
        assert_eq!(ed.doc.point(c2).unwrap(), v(10.0, 10.2));
        ed.undo();

        // Both ends fixed apart: joining them can't work, so it is reported and left.
        ed.doc.begin();
        ed.doc
            .add_constraint(Constraint::Fix {
                point: c,
                at: v(10.0, 10.0),
            })
            .unwrap();
        ed.commit("Fix");
        let gap = ed.check_sketch(DEFAULT_TOLERANCE)[0];
        let before = ed.history.undo_label().map(str::to_owned);
        assert!(!ed.fix_issue(&gap));
        assert!(ed.out.notice.is_some());
        assert!(ed.doc.contains(c) && ed.doc.contains(c2), "nothing changed");
        assert_eq!(ed.history.undo_label().map(str::to_owned), before);
    }

    #[test]
    fn corners_relations_and_construction_are_not_issues() {
        let mut ed = Editor::default();
        ed.doc.begin();
        // A closed triangle.
        let t = [v(0.0, 0.0), v(10.0, 0.0), v(5.0, 8.0)].map(|p| ed.doc.add_point(p));
        for i in 0..3 {
            ed.doc.add_line(t[i], t[(i + 1) % 3]).unwrap();
        }
        // A line whose end sits on the triangle's base by a relation.
        let (p, q) = (
            ed.doc.add_point(v(5.0, -6.0)),
            ed.doc.add_point(v(5.0, 0.0)),
        );
        ed.doc.add_line(p, q).unwrap();
        let base = ed
            .doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Line { a, b } if a == t[0] && b == t[1]))
            .unwrap()
            .0;
        ed.doc
            .add_constraint(Constraint::PointOnCurve {
                point: q,
                curve: base,
            })
            .unwrap();
        // Two construction lines nearly meeting.
        let c =
            [v(30.0, 0.0), v(40.0, 0.0), v(40.1, 0.0), v(50.0, 0.0)].map(|p| ed.doc.add_point(p));
        for (a, b) in [(c[0], c[1]), (c[2], c[3])] {
            let l = ed.doc.add_line(a, b).unwrap();
            ed.doc.set_style(l, LineKind::Construction);
        }
        ed.commit("Setup");
        assert_eq!(ed.check_sketch(DEFAULT_TOLERANCE), Vec::new());
    }

    #[test]
    fn zero_length_lines_are_removed_and_their_ends_joined() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let pts =
            [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 1.0), v(10.0, 5.0)].map(|p| ed.doc.add_point(p));
        ed.doc.add_line(pts[0], pts[1]).unwrap();
        let nothing = ed.doc.add_line(pts[1], pts[2]).unwrap();
        ed.doc.add_line(pts[2], pts[3]).unwrap();
        // Dragged down onto the other end (a line can't be made with no length).
        ed.doc.set_point(pts[2], v(10.0, 0.0)).unwrap();
        ed.commit("Setup");
        let issues = ed.check_sketch(DEFAULT_TOLERANCE);
        assert_eq!(issues, vec![Issue::ZeroLength { curve: nothing }]);
        assert!(ed.fix_issue(&issues[0]));
        assert!(!ed.doc.contains(nothing));
        // The two lines now share their corner.
        assert_eq!(ed.doc.users_of(pts[1]).count(), 2);
        assert!(ed.check_sketch(DEFAULT_TOLERANCE).is_empty());
    }

    /// #428: an end placed on another layer's end isn't a gap to close (points on two
    /// layers are never joined).
    #[test]
    fn ends_on_different_layers_are_not_a_gap() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let a = ed.doc.add_point(v(0.0, 0.0));
        let b = ed.doc.add_point(v(10.0, 0.0));
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        let other = ed.add_layer("Other");
        ed.set_current_layer(other);
        ed.doc.begin();
        let c = ed.doc.add_point(v(10.0, 0.0));
        let d = ed.doc.add_point(v(10.0, 10.0));
        ed.doc.add_line(c, d).unwrap();
        ed.commit("Line");
        let issues = ed.check_sketch(DEFAULT_TOLERANCE);
        assert!(
            !issues.iter().any(|i| matches!(i, Issue::Gap { .. })),
            "{issues:?}"
        );
        // Even asked to, a fix doesn't merge them.
        assert!(!ed.fix_issue(&Issue::Gap {
            keep: b,
            join: c,
            distance: 0.0
        }));
        assert!(ed.doc.contains(b) && ed.doc.contains(c));
    }
}
