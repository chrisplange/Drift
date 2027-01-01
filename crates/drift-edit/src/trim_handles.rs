//! The handles of a picked sweep (#1013): on the trim's own corners, its ends and the middles
//! of its straight legs, in place of the transform box, whose handles stand off what they
//! scale. A corner or an end moves that point of the path, a leg's middle moves the leg square
//! to itself, and what is dragged is the handle: it lands on what it snaps to.
//!
//! Of a sweep along a path that is there, they move that path, as dragging it would. Where it
//! can't be moved by itself (a wall's edge, an offset, a locked layer), they set the reveal.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::{
    Constraint, DVec2, EntityId, EntityKind, Shape, Sweep, SweepId, SweepPart, tolerance,
};

use drift_solver::Param;

use crate::editor::Editor;

/// More sweeps than this picked together move as one, without handles.
const MOST: usize = 24;

/// Handles closer together than this many pick radii are one: the first of them.
const APART: f64 = 1.5;

/// A turn (radians) up to this is a smooth join.
const SMOOTH: f64 = 0.01;

/// The least an arc bows, for its half chord: less is a line.
const FLAT: f64 = 1e-3;

/// What a handle is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimSpot {
    Corner,
    End,
    /// The middle of a run (of a whole circle, its right side).
    Leg,
}

/// How a drag of trim moves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TrimMove {
    /// The path's point or curve goes as far as the pointer does.
    Along,
    /// The path's point goes where it takes to put `line` of the profile, turning there between
    /// `curves` that turn as it goes, under the pointer.
    Corner { line: u16, curves: Vec<EntityId> },
    /// An arc is bent more or less between its ends.
    Bend,
    /// A circle's radius.
    Radius { was: f64 },
    /// The reveal, from what it was: by as much, where `out` is 1, or as much less, at -1.
    Reveal { was: f64, out: f64 },
}

/// How an arc is changed by a drag of its middle: the way out from its chord, its middle, and
/// half its chord.
fn bow(center: DVec2, start: DVec2, end: DVec2) -> Option<(DVec2, DVec2, f64)> {
    let mid = (start + end) / 2.0;
    let half = start.distance(end) / 2.0;
    // (Arcs run counter-clockwise: their bow is to the right of the way across.)
    let out = -(end - start).normalize_or_zero().perp();
    let radius = center.distance(start);
    (out != DVec2::ZERO && radius.is_finite()).then_some((out, mid, half))
}

/// A handle of a picked sweep.
#[derive(Clone, Debug, PartialEq)]
pub struct TrimHandle {
    pub sweep: SweepId,
    pub spot: TrimSpot,
    /// Where it is: on a line of the trim, or on its path.
    pub at: DVec2,
    /// The only way it goes (a unit vector), if it doesn't go anywhere.
    pub along: Option<DVec2>,
    pub(crate) how: TrimMove,
    /// The point of the path it moves, or the leg's curve.
    pub(crate) moves: EntityId,
    /// It is that point of the path itself, which can join what it is dropped on.
    pub(crate) on_path: bool,
}

/// The curves a sweep made for `line` of its profile along `curve` of its path.
fn made_along(s: &Sweep, line: u16, curve: EntityId) -> impl Iterator<Item = EntityId> + '_ {
    let part = move |n| SweepPart::Along { line, of: curve, n };
    let on = [false, true].map(|last| SweepPart::CarriedOn {
        line,
        of: curve,
        last,
    });
    let along = s.made.curves.range(part(0)..=part(u16::MAX));
    along.map(|(_, c)| *c).chain(
        on.into_iter()
            .filter_map(|p| s.made.curves.get(&p).copied()),
    )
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
        // (Too many, as all of a big drawing picked can be: told before looking at each.)
        let owners = self.wall_owners();
        let mut seen = HashSet::new();
        let many = self
            .selection
            .iter()
            .any(|c| owners.sweep(*c).is_some_and(|s| seen.insert(s)) && seen.len() > MOST);
        if many {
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
            let Some(s) = self.doc.sweep(id) else {
                continue;
            };
            if s.made.is_empty() || s.made.curves.values().any(|c| self.is_locked(*c)) {
                continue;
            }
            self.handles_of(id, s, &runs, &mut all);
        }
        let apart = APART * tol;
        if apart <= 0.0 {
            return all;
        }
        // (Kept by the square each is in, to look only round it.)
        let square = |p: DVec2| ((p.x / apart).floor() as i64, (p.y / apart).floor() as i64);
        let mut kept: HashMap<(i64, i64), Vec<DVec2>> = HashMap::new();
        all.retain(|h| {
            let (x, y) = square(h.at);
            let mut round = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j)));
            let crowded = round.any(|(i, j)| {
                let near = kept.get(&(x.saturating_add(i), y.saturating_add(j)));
                near.is_some_and(|k| k.iter().any(|o| o.distance(h.at) <= apart))
            });
            if !crowded {
                kept.entry((x, y)).or_default().push(h.at);
            }
            !crowded
        });
        all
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
        let free = self.path_moves(s);
        let level = self.lines_kept_level();
        for (&point, curves) in corners.iter().filter(|_| free) {
            if !curves.iter().any(|c| runs.contains(c)) {
                continue;
            }
            let Ok(v) = self.doc.point(point) else {
                continue;
            };
            let held = curves.iter().all(|c| level.contains(c));
            let end = curves.len() == 1;
            // (An end of a run that is held level or plumb only makes it longer.)
            let along = match self.doc.shape(curves[0]) {
                Some(Shape::Line { a, b }) if end && held => Some((b - a).normalize_or_zero()),
                _ => None,
            };
            let mut at: Vec<(DVec2, TrimMove)> = (edges.iter())
                .filter_map(|&line| {
                    let at = self.corner_of(s, line, curves, v)?;
                    // (With its runs held in their directions, or on the path, it goes just as
                    // far as the point of the path does.)
                    let how = match held || at.distance(v) <= tolerance::NEAR {
                        true => TrimMove::Along,
                        false => TrimMove::Corner {
                            line,
                            curves: curves.clone(),
                        },
                    };
                    Some((at, how))
                })
                .collect();
            at.sort_by(|a, b| a.0.distance(v).total_cmp(&b.0.distance(v)));
            if at.is_empty() {
                at.push((v, TrimMove::Along));
            }
            for (rank, (at, how)) in ranks.iter_mut().zip(at) {
                rank.push(TrimHandle {
                    sweep,
                    spot: if end { TrimSpot::End } else { TrimSpot::Corner },
                    at,
                    along,
                    how,
                    moves: point,
                    on_path: at.distance(v) <= tolerance::NEAR && along.is_none(),
                });
            }
        }
        let mut legs: [Vec<TrimHandle>; 2] = Default::default();
        for c in s.source.iter().filter(|c| runs.contains(c)) {
            let Some((foot, across)) = self.leg_way(*c, None) else {
                continue;
            };
            let mut mids: Vec<DVec2> = (edges.iter())
                .filter_map(|line| self.middle_of(s, *line, *c, across))
                .collect();
            let off = |m: &DVec2| across.dot(*m - foot).abs();
            mids.sort_by(|m, n| off(m).total_cmp(&off(n)));
            let Some(how) = self.leg_move(s, *c, across, free) else {
                continue;
            };
            for (rank, at) in legs.iter_mut().zip(mids) {
                rank.push(TrimHandle {
                    sweep,
                    spot: TrimSpot::Leg,
                    at,
                    along: Some(across),
                    how: how.clone(),
                    moves: *c,
                    on_path: false,
                });
            }
        }
        out.extend(ranks.into_iter().flatten());
        out.extend(legs.into_iter().flatten());
    }

    /// The lines relations hold level or plumb.
    fn lines_kept_level(&self) -> HashSet<EntityId> {
        let held = self.doc.constraints().filter_map(|(_, c)| match *c {
            Constraint::Horizontal { line } | Constraint::Vertical { line } => Some(line),
            _ => None,
        });
        held.collect()
    }

    /// The ends of what `line` of the profile made along `curve`.
    fn ends_along(&self, s: &Sweep, line: u16, curve: EntityId) -> Vec<DVec2> {
        made_along(s, line, curve)
            .filter_map(|c| self.doc.get(c)?.kind.ends())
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

    /// The middle of `line` of the profile along `curve`, whose own is `across` its way there.
    fn middle_of(&self, s: &Sweep, line: u16, curve: EntityId, across: DVec2) -> Option<DVec2> {
        made_along(s, line, curve)
            .filter_map(|c| match self.doc.shape(c)? {
                Shape::Line { a, b } => Some((a.distance(b), (a + b) / 2.0)),
                Shape::Arc {
                    center,
                    radius,
                    sweep,
                    ..
                } => Some((radius * sweep.abs(), center + across * radius)),
                Shape::Circle { center, radius } => Some((f64::INFINITY, center + across * radius)),
                _ => None,
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at)| at)
    }

    /// Whether each curve of a sweep's path can be moved by itself, with what joins it.
    pub(crate) fn path_moves(&self, s: &Sweep) -> bool {
        s.source.iter().all(|&c| {
            let grouped = || (self.doc.group_of(c)).is_some_and(|g| self.open_group != Some(g));
            !self.is_locked(c)
                && (s.own_path || !self.is_made(c) && self.build_at(c).is_none() && !grouped())
        })
    }

    /// A place on a run of a path, and the way square to it there: its middle, or that nearest
    /// `by`. None for a pen curve or an ellipse.
    pub(crate) fn leg_way(&self, curve: EntityId, by: Option<DVec2>) -> Option<(DVec2, DVec2)> {
        let (at, across) = match self.doc.shape(curve)? {
            Shape::Line { a, b } => (a, (b - a).normalize_or_zero().perp()),
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let middle = DVec2::from_angle(start + sweep / 2.0);
                let out = by.map_or(middle, |by| (by - center).normalize_or(middle));
                (center + out * radius, out)
            }
            Shape::Circle { center, radius } => {
                let out = by.map_or(DVec2::X, |by| (by - center).normalize_or(DVec2::X));
                (center + out * radius, out)
            }
            _ => return None,
        };
        (across != DVec2::ZERO).then_some((at, across))
    }

    /// How a run of a sweep's path, which `across` is square to, is moved by its middle (`free`: if [it can
    /// be](Self::path_moves)). None
    /// where it can't be.
    pub(crate) fn leg_move(
        &self,
        s: &Sweep,
        curve: EntityId,
        across: DVec2,
        free: bool,
    ) -> Option<TrimMove> {
        if !free {
            // The way the trim goes from its path: as its profile does across, unless flipped.
            let place = |line: u16| Some(self.middle_of(s, line, curve, across)?.dot(across));
            let by_place = |a: &(&u16, &f64), b: &(&u16, &f64)| a.1.total_cmp(b.1);
            let (low, high) = (
                s.lines.iter().min_by(by_place)?,
                s.lines.iter().max_by(by_place)?,
            );
            let way = place(*high.0)? - place(*low.0)?;
            let out = if s.flip { -way } else { way }.signum();
            return Some(TrimMove::Reveal {
                was: s.reveal.value,
                out,
            });
        }
        Some(match self.doc.shape(curve)? {
            Shape::Circle { radius, .. } => TrimMove::Radius { was: radius },
            Shape::Arc { .. } if !self.keeps_its_bend(curve) => TrimMove::Bend,
            _ => TrimMove::Along,
        })
    }

    /// Whether an arc goes whole, its ends with it: its radius is given, it is held tangent, or
    /// it runs smoothly out of a line at both its ends, as an arch does from its jambs.
    fn keeps_its_bend(&self, arc: EntityId) -> bool {
        let related = self.doc.constraints_on(arc).any(|id| {
            !self.doc.is_driven(id)
                && matches!(
                    self.doc.constraint(id),
                    Some(
                        Constraint::Tangent { .. }
                            | Constraint::Radius { .. }
                            | Constraint::Diameter { .. }
                    )
                )
        });
        let Some(EntityKind::Arc { center, start, end }) = self.doc.get(arc).map(|e| e.kind) else {
            return related;
        };
        let Ok(c) = self.doc.point(center) else {
            return related;
        };
        let smooth = |p: EntityId| {
            let Ok(at) = self.doc.point(p) else {
                return false;
            };
            self.doc.users_of(p).any(|line| match self.doc.shape(line) {
                Some(Shape::Line { a, b }) => {
                    let (u, r) = ((b - a).normalize_or_zero(), (at - c).normalize_or_zero());
                    u != DVec2::ZERO && u.dot(r).abs() <= SMOOTH
                }
                _ => false,
            })
        };
        related || smooth(start) && smooth(end)
    }

    /// Where a corner of sweep `sweep` is now, dragged by `line` of its profile.
    pub(crate) fn trim_corner_now(
        &self,
        sweep: SweepId,
        line: u16,
        curves: &[EntityId],
        point: EntityId,
    ) -> Option<DVec2> {
        let s = self.doc.sweep(sweep)?;
        self.corner_of(s, line, curves, self.doc.point(point).ok()?)
    }

    /// Bend an arc between its ends, inside the open transaction, so that its middle is `by`
    /// farther out than when the arc was `was`. False, with nothing changed, where its
    /// relations won't have it, or it would be flat.
    pub(crate) fn bend_arc(&mut self, arc: EntityId, was: &Shape, by: f64) -> bool {
        let Some(EntityKind::Arc { center, start, end }) = self.doc.get(arc).map(|e| e.kind) else {
            return false;
        };
        let (Ok(c), Ok(a), Ok(b)) = (
            self.doc.point(center),
            self.doc.point(start),
            self.doc.point(end),
        ) else {
            return false;
        };
        let (
            Some((out, mid, half)),
            Shape::Arc {
                center: c0, radius, ..
            },
        ) = (bow(c, a, b), was)
        else {
            return false;
        };
        let height = (*c0 - mid).dot(out) + radius + by;
        if height <= FLAT * half {
            return false;
        }
        let radius = (height * height + half * half) / (2.0 * height);
        let to = mid + out * (height - radius);
        let points = [(center, to), (start, a), (end, b)];
        let _ = self.doc.set_point(center, to);
        let dragged: Vec<Param> = points.iter().flat_map(|(p, _)| Param::point(*p)).collect();
        let report = self.solve(&dragged);
        let near = tolerance::NEAR * radius.max(1.0);
        let ok = !self.new_conflicts(&report)
            && (points.iter()).all(|(p, at)| {
                self.doc
                    .point(*p)
                    .is_ok_and(|now| now.distance(*at) <= near)
            });
        if !ok {
            for (p, at) in [(center, c), (start, a), (end, b)] {
                let _ = self.doc.set_point(p, at);
            }
            self.solve(&dragged);
        }
        self.index.update(&self.doc);
        self.follow_arrays_live();
        self.follow_sweeps_live();
        ok
    }

    /// Set a sweep's reveal inside the open transaction, as a drag does (in place of any formula
    /// it came from). False, with nothing changed, where the trim has no room.
    pub(crate) fn drag_reveal(&mut self, sweep: SweepId, reveal: f64) -> bool {
        let Some(s) = self.doc.sweep(sweep).cloned() else {
            return false;
        };
        let to = Sweep {
            reveal: drift_core::Amount::new(reveal),
            ..s
        };
        if !reveal.is_finite() || drift_geom::sweeps::check(&self.doc, &to).is_err() {
            return false;
        }
        let ok = self.doc.set_sweep(sweep, to).is_ok();
        self.follow_sweeps_live();
        ok
    }
}

#[cfg(test)]
#[path = "trim_handles_tests.rs"]
mod tests;
