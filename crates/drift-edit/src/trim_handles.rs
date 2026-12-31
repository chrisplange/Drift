//! The handles of a picked sweep (#1013): on the trim's own corners, its ends and the middles
//! of its straight legs, in place of the transform box, whose handles stand off what they
//! scale. A corner or an end moves that point of the path, a leg's middle moves the leg square
//! to itself, and what is dragged is the handle: it lands on what it snaps to.
//!
//! Only of a sweep whose path was drawn for it. One along a path that is there follows that.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Constraint, DVec2, EntityId, Shape, Sweep, SweepId, SweepPart, tolerance};

use crate::editor::Editor;

/// More sweeps than this picked together move as one, without handles.
const MOST: usize = 24;

/// Handles closer together than this many pick radii are one: the first of them.
const APART: f64 = 1.5;

/// What a handle is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimSpot {
    Corner,
    End,
    /// The middle of a straight run.
    Leg,
}

/// A handle of a picked sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimHandle {
    pub sweep: SweepId,
    pub spot: TrimSpot,
    /// Where it is: on a line of the trim, or on its path.
    pub at: DVec2,
    /// The only way it goes (a unit vector), if it doesn't go anywhere.
    pub along: Option<DVec2>,
    /// The point of the path it moves, or the leg's curve.
    pub(crate) moves: EntityId,
    /// It is that point of the path itself, which can join what it is dropped on.
    pub(crate) on_path: bool,
}

/// A curve the sweep made along one of its path's.
fn runs_along(part: &SweepPart, line: u16, curve: EntityId) -> bool {
    match *part {
        SweepPart::Along { line: l, of, .. } | SweepPart::CarriedOn { line: l, of, .. } => {
            l == line && of == curve
        }
        _ => false,
    }
}

impl Editor {
    /// The handles of the picked sweeps, none nearer another than the pick radius `tol` lets
    /// them be told apart. None with anything else picked too.
    pub fn trim_handles(&self, tol: f64) -> Vec<TrimHandle> {
        if !self.doc.has_sweeps()
            || self.selection.is_empty()
            || !self.selected_instances.is_empty()
            || !self.selected_fills.is_empty()
            || self.picks_annotations()
        {
            return Vec::new();
        }
        let mut sweeps = self.picked_runs();
        // (Or by a path drawn for one.)
        for (id, s) in self.doc.sweeps().filter(|(_, s)| s.own_path) {
            let picked = s.source.iter().filter(|c| self.selection.contains(c));
            let mut picked = picked.copied().peekable();
            if picked.peek().is_some() {
                sweeps.entry(id).or_default().extend(picked);
            }
        }
        if sweeps.is_empty() || sweeps.len() > MOST {
            return Vec::new();
        }
        let own: BTreeSet<EntityId> = sweeps
            .keys()
            .flat_map(|s| self.sweep_pick_set(*s))
            .collect();
        if !self.selection.is_subset(&own) {
            return Vec::new();
        }
        let mut all: Vec<TrimHandle> = Vec::new();
        for (id, runs) in sweeps {
            let Some(s) = self.doc.sweep(id).filter(|s| s.own_path) else {
                continue;
            };
            if s.made.is_empty() || s.source.iter().any(|c| self.is_locked(*c)) {
                continue;
            }
            self.handles_of(id, s, &runs, &mut all);
        }
        let mut out: Vec<TrimHandle> = Vec::new();
        for h in all {
            if out.iter().all(|o| o.at.distance(h.at) > APART * tol) {
                out.push(h);
            }
        }
        out
    }

    /// The handle under `p`, the nearest within `tol`.
    pub fn trim_handle_at(&self, p: DVec2, tol: f64) -> Option<TrimHandle> {
        self.trim_handles(tol)
            .into_iter()
            .map(|h| (h.at.distance(p), h))
            .filter(|(d, _)| *d <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    }

    /// The handles of one sweep, the ones to keep first where they crowd: its corners and
    /// ends, on the path's side then the other, then its legs: of the picked `runs` of it.
    fn handles_of(
        &self,
        sweep: SweepId,
        s: &Sweep,
        runs: &BTreeSet<EntityId>,
        out: &mut Vec<TrimHandle>,
    ) {
        // Its two outer edges.
        let by_place = |a: &(&u16, &f64), b: &(&u16, &f64)| a.1.total_cmp(b.1);
        let (Some((&low, _)), Some((&high, _))) = (
            s.lines.iter().min_by(by_place),
            s.lines.iter().max_by(by_place),
        ) else {
            return;
        };
        let edges = [low, high];
        let mut corners: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        for c in &s.source {
            for p in (self.doc.get(*c).and_then(|e| e.kind.ends()))
                .into_iter()
                .flatten()
            {
                corners.entry(p).or_default().push(*c);
            }
        }
        // (In two ranks: the path's side of each, then the other.)
        let mut ranks: [Vec<TrimHandle>; 2] = Default::default();
        for (&point, curves) in &corners {
            if !curves.iter().any(|c| runs.contains(c)) {
                continue;
            }
            let Ok(v) = self.doc.point(point) else {
                continue;
            };
            let held = curves.iter().all(|c| self.keeps_its_way(*c));
            let end = curves.len() == 1;
            // (An end of a run that is held level or plumb only makes it longer.)
            let along = match self.doc.shape(curves[0]) {
                Some(Shape::Line { a, b }) if end && held => Some((b - a).normalize_or_zero()),
                _ => None,
            };
            let mut at: Vec<DVec2> = (edges.iter())
                .filter_map(|line| self.corner_of(s, *line, curves, v))
                .collect();
            at.sort_by(|a, b| a.distance(v).total_cmp(&b.distance(v)));
            let on_path = |at: DVec2| at.distance(v) <= tolerance::NEAR;
            // Off the path, a corner goes just where it is dragged only while its runs keep
            // their directions.
            at.retain(|at| held || on_path(*at));
            if at.is_empty() {
                at.push(v);
            }
            for (rank, at) in ranks.iter_mut().zip(at) {
                rank.push(TrimHandle {
                    sweep,
                    spot: if end { TrimSpot::End } else { TrimSpot::Corner },
                    at,
                    along,
                    moves: point,
                    on_path: on_path(at) && along.is_none(),
                });
            }
        }
        let mut legs: [Vec<TrimHandle>; 2] = Default::default();
        for c in s.source.iter().filter(|c| runs.contains(c)) {
            let Some(Shape::Line { a, b }) = self.doc.shape(*c) else {
                continue;
            };
            let across = (b - a).normalize_or_zero().perp();
            if across == DVec2::ZERO {
                continue;
            }
            let mut mids: Vec<DVec2> = (edges.iter())
                .filter_map(|line| self.middle_of(s, *line, *c))
                .collect();
            let off = |m: &DVec2| across.dot(*m - a).abs();
            mids.sort_by(|m, n| off(m).total_cmp(&off(n)));
            for (rank, at) in legs.iter_mut().zip(mids) {
                rank.push(TrimHandle {
                    sweep,
                    spot: TrimSpot::Leg,
                    at,
                    along: Some(across),
                    moves: *c,
                    on_path: false,
                });
            }
        }
        out.extend(ranks.into_iter().flatten());
        out.extend(legs.into_iter().flatten());
    }

    /// Whether relations hold a line level or plumb.
    fn keeps_its_way(&self, curve: EntityId) -> bool {
        self.doc.constraints_on(curve).any(|c| {
            matches!(
                self.doc.constraint(c),
                Some(Constraint::Horizontal { .. } | Constraint::Vertical { .. })
            )
        })
    }

    /// The ends of what `line` of the profile made along `curve`.
    fn ends_along(&self, s: &Sweep, line: u16, curve: EntityId) -> Vec<DVec2> {
        (s.made.curves.iter())
            .filter(|(part, _)| runs_along(part, line, curve))
            .filter_map(|(_, c)| self.doc.get(*c)?.kind.ends())
            .flatten()
            .filter_map(|p| self.doc.point(p).ok())
            .collect()
    }

    /// Where `line` of the profile turns, or stops, at the path's point `v` between `curves`.
    fn corner_of(&self, s: &Sweep, line: u16, curves: &[EntityId], v: DVec2) -> Option<DVec2> {
        let here = self.ends_along(s, line, curves[0]);
        match curves.get(1) {
            Some(next) => {
                let there = self.ends_along(s, line, *next);
                let met = |p: &DVec2| there.iter().any(|q| q.distance(*p) <= tolerance::NEAR);
                here.into_iter()
                    .filter(met)
                    .min_by(|a, b| a.distance(v).total_cmp(&b.distance(v)))
            }
            // Square to the path where it ends.
            None => {
                let way = match self.doc.shape(curves[0])? {
                    Shape::Line { a, b } => b - a,
                    Shape::Arc { center, .. } => (v - center).perp(),
                    _ => return None,
                }
                .normalize_or_zero();
                let off = |p: &DVec2| (*p - v).dot(way).abs();
                here.into_iter().min_by(|a, b| off(a).total_cmp(&off(b)))
            }
        }
    }

    /// The middle of `line` of the profile along the straight `curve`.
    fn middle_of(&self, s: &Sweep, line: u16, curve: EntityId) -> Option<DVec2> {
        (s.made.curves.iter())
            .filter(|(part, _)| runs_along(part, line, curve))
            .filter_map(|(_, c)| match self.doc.shape(*c)? {
                Shape::Line { a, b } => Some((a, b)),
                _ => None,
            })
            .max_by(|(a, b), (c, d)| a.distance(*b).total_cmp(&c.distance(*d)))
            .map(|(a, b)| (a + b) / 2.0)
    }
}

#[cfg(test)]
#[path = "trim_handles_tests.rs"]
mod tests;
