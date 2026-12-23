//! Temporary dimensions, as in Revit: with one curve picked, dimensions from it to its
//! neighbours show (a line's length and the nearest parallel line on each side; a circle's
//! diameter or an arc's radius). Typing a value moves the picked curve, the other end
//! staying put; one can be made permanent; and its far end can be moved to other geometry.
//!
//! With a wall picked they are its segment's, clicked last ([`Editor::picked_seg`]): its
//! length (a curved one's radius), how far it is from the nearest wall on each side, and the
//! wall's thickness. Lengths and distances read between faces, the clear distance, or
//! between centrelines, as Preferences has it and as an end is clicked ([`TempEnd`]); what
//! moves is a centreline either way.
//!
//! Where openings split the segment, the piece of its face clicked shows its length too
//! ([`Piece`]).
//!
//! With a door, window or opening picked alone they are its width and how far it is each way
//! along its wall from the next opening, wall or end; typing one slides it along the wall.

use drift_core::{
    Constraint, ConstraintId, DVec2, Entity, EntityId, EntityKind, LineKind, OpeningId, Part,
    PropertyDim, PropertyRef, SegEnd, Shape, WallId,
};
use drift_geom::walls::Seg;
use drift_solver::Param;

use crate::build::{BuildHit, BuildObject};
use crate::editor::{EditError, Editor};

mod ends;
#[cfg(test)]
mod ends_tests;
mod pieces;
#[cfg(test)]
mod pieces_tests;
pub use ends::{OpeningEnds, TempDimPrefs, TempEnd, TempLine, WallEnds};
pub use pieces::{LeftOut, Piece, WallRowSet, WallRows};

/// How far along its segment a wall's thickness shows (a fraction of its length): off the
/// middle, where the other dimensions are.
const THICKNESS_ALONG: f64 = 0.25;

/// What temporary dimensions are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempSubject {
    /// The curve: one picked alone, or the picked wall segment's centreline.
    pub curve: EntityId,
    /// The segment of a picked wall it is of.
    pub seg: Option<(WallId, u16)>,
    /// The picked opening they are about (`curve` is the centreline it is on).
    pub opening: Option<OpeningId>,
    /// The piece of the wall segment's face clicked, where openings split it.
    pub piece: Option<Piece>,
}

impl From<EntityId> for TempSubject {
    fn from(curve: EntityId) -> Self {
        Self {
            curve,
            seg: None,
            opening: None,
            piece: None,
        }
    }
}

/// What typing a value into a temporary dimension changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TempMove {
    /// Shift `curve` along `dir` (unit): a larger value moves it that way.
    Shift { curve: EntityId, dir: DVec2 },
    /// Move `point` (a line's end) along `dir`.
    End { point: EntityId, dir: DVec2 },
    /// A circle's or an arc's size (the value is a diameter when `diameter`).
    Size { curve: EntityId, diameter: bool },
    /// The wall's thickness, shown across its segment `seg`.
    Thickness { wall: WallId, seg: u16 },
    /// Slide an opening along its wall, away from its segment's end `toward` as the value
    /// grows.
    Slide { opening: OpeningId, toward: SegEnd },
    /// An opening's width, about its middle.
    Width { opening: OpeningId },
}

/// One temporary dimension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempDim {
    /// The dimension it stands for (its value is measured when it's shown; a thickness's
    /// faces are found again then too, as regenerating a wall can remake them). For a wall it
    /// names the centrelines, which are what typing a value moves; an opening's names nothing.
    pub constraint: Constraint,
    pub moves: TempMove,
    /// The far end's geometry, which can be swapped for other geometry (`None`: it can't).
    pub reference: Option<EntityId>,
    /// The wall segment whose own size it is (its label keeps clear of the faces).
    pub seg: Option<(WallId, u16)>,
    /// What the picked geometry's end, and the far one, measure to.
    pub own: TempEnd,
    pub far: TempEnd,
    /// The face of its wall it runs along, for a piece of it between openings (an opening's
    /// own run along the face it doesn't swing to).
    pub face: Option<Part>,
}

impl TempDim {
    /// The dimension at the value it reads now (none for a thickness shown already).
    pub fn measured(&self, ed: &Editor) -> Option<Constraint> {
        if let TempMove::Thickness { wall, seg } = self.moves {
            return ed.thickness_across(wall, seg);
        }
        Some(self.constraint.with_value(self.value(ed)?))
    }

    /// Where its far end is (for its handle).
    pub fn reference_point(&self, ed: &Editor) -> Option<DVec2> {
        ed.doc.ref_point(self.reference?)
    }

    /// Whether it is a wall's thickness.
    pub fn is_thickness(&self) -> bool {
        matches!(self.moves, TempMove::Thickness { .. })
    }

    /// Whether it can be made a real dimension (a curved wall's thickness can't, nor one from
    /// the middle of an opening).
    pub fn can_keep(&self, ed: &Editor) -> bool {
        match (self.moves, self.constraint) {
            (TempMove::Thickness { .. }, Constraint::RadialGap { .. }) => false,
            (TempMove::Thickness { .. }, _) => true,
            _ => ed.kept(self).is_some(),
        }
    }
}

/// Two unit directions are parallel (or opposite).
fn parallel(u: DVec2, v: DVec2) -> bool {
    u.perp_dot(v).abs() <= 1e-6
}

impl Editor {
    fn line_ends(&self, line: EntityId) -> Option<(EntityId, EntityId, DVec2, DVec2)> {
        let Some(EntityKind::Line { a, b }) = self.doc.get(line).map(|e| e.kind) else {
            return None;
        };
        Some((a, b, self.doc.point(a).ok()?, self.doc.point(b).ok()?))
    }

    /// What temporary dimensions are about: one curve picked, nothing else; or, with a wall
    /// picked and nothing else, its segment clicked last (its only one, if it has one); or
    /// one opening, picked without its wall.
    pub fn temp_dims_subject(&self) -> Option<TempSubject> {
        if !self.selected_instances.is_empty()
            || !self.selected_fills.is_empty()
            || self.picks_annotations()
            || self.selected_region.is_some()
            || !self.selected_midpoints.is_empty()
        {
            return None;
        }
        if let Some(opening) = self.opening_picked_only() {
            let o = self.doc.opening(opening)?;
            return Some(TempSubject {
                curve: self.seg_curve(o.wall, o.seg)?,
                seg: None,
                opening: Some(opening),
                piece: None,
            });
        }
        if let Some((wall, seg)) = self.picked_seg() {
            let picks = self.build_picks(BuildObject::Wall(wall));
            let curve = *self.wall_curves(wall).get(usize::from(seg))?;
            // (A segment on a locked or hidden layer isn't picked with the rest.)
            return (self.selection.contains(&curve) && self.selection.is_subset(&picks))
                .then_some(TempSubject {
                    curve,
                    seg: Some((wall, seg)),
                    opening: None,
                    piece: self.picked_piece(),
                });
        }
        let mut picked = self.selection.iter();
        let (Some(&curve), None) = (picked.next(), picked.next()) else {
            return None;
        };
        self.doc.get(curve).filter(|e| !e.kind.is_point())?;
        // A wall of one segment is picked with its centreline, however that was picked.
        let seg = match self.build_at(curve) {
            Some(hit @ BuildHit::Wall { wall, seg, .. })
                if hit.centre().is_some() && self.wall_curves(wall).len() == 1 =>
            {
                Some((wall, seg))
            }
            _ => None,
        };
        Some(TempSubject {
            curve,
            seg,
            opening: None,
            piece: None,
        })
    }

    /// The one opening picked, with nothing else.
    fn opening_picked_only(&self) -> Option<OpeningId> {
        let BuildHit::Opening { opening, .. } = self.build_at(*self.selection.first()?)? else {
            return None;
        };
        (self.selection == self.build_picks(BuildObject::Opening(opening))).then_some(opening)
    }

    /// The temporary dimensions for what's picked (none unless it's one curve or a wall's
    /// segment). Those a dimension already shows are left out.
    pub fn temp_dims(&self) -> Vec<TempDim> {
        let Some(TempSubject {
            curve: id,
            seg,
            opening,
            piece,
        }) = self.temp_dims_subject()
        else {
            return Vec::new();
        };
        if let Some(o) = opening {
            let mut out = self.opening_temp_dims(o);
            out.retain(|t| !self.kept(t).is_some_and(|c| self.dimension_shown(&c)));
            return out;
        }
        let mut out = Vec::new();
        match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => {
                if let Some((_, _, pa, pb)) = self.line_ends(id)
                    && let Some(u) = (pb - pa).try_normalize()
                {
                    let moves = match self.seg_end_to_move(id) {
                        Some(end) if end == a => TempMove::End { point: a, dir: -u },
                        _ => TempMove::End { point: b, dir: u },
                    };
                    let end = seg.map_or(TempEnd::Itself, |(wall, seg)| TempEnd::Length {
                        wall,
                        seg,
                        line: self.prefs.temp_dims.wall(),
                    });
                    out.push(TempDim {
                        constraint: Constraint::Distance { a, b, value: 0.0 },
                        moves,
                        reference: None,
                        own: end,
                        far: end,
                        face: None,
                        seg: match self.build_at(id) {
                            Some(BuildHit::Wall { wall, seg, .. }) => Some((wall, seg)),
                            _ => None,
                        },
                    });
                    let centre = self.build_at(id).and_then(BuildHit::centre).is_some();
                    let others = if centre {
                        self.nearest_walls(id)
                    } else {
                        self.nearest_parallels(id)
                    };
                    for other in others.into_iter().flatten() {
                        let t = self.wall_dim(id, other);
                        out.extend(t.map(|t| match seg {
                            Some(own) => self.between_walls(t, own, other),
                            None => t,
                        }));
                    }
                }
            }
            Some(EntityKind::Circle { .. }) => out.push(TempDim {
                constraint: Constraint::Diameter {
                    curve: id,
                    value: 0.0,
                },
                moves: TempMove::Size {
                    curve: id,
                    diameter: true,
                },
                reference: None,
                seg: None,
                own: TempEnd::Itself,
                far: TempEnd::Itself,
                face: None,
            }),
            Some(EntityKind::Arc { .. }) => out.push(TempDim {
                constraint: Constraint::Radius {
                    curve: id,
                    value: 0.0,
                },
                moves: TempMove::Size {
                    curve: id,
                    diameter: false,
                },
                reference: None,
                seg: None,
                own: TempEnd::Itself,
                far: TempEnd::Itself,
                face: None,
            }),
            _ => {}
        }
        out.retain(|t| !self.kept(t).is_some_and(|c| self.dimension_shown(&c)));
        if let Some((wall, seg)) = seg
            && let Some(constraint) = self.thickness_across(wall, seg)
        {
            out.push(TempDim {
                constraint,
                moves: TempMove::Thickness { wall, seg },
                reference: None,
                seg: Some((wall, seg)),
                own: TempEnd::Itself,
                far: TempEnd::Itself,
                face: None,
            });
        }
        out.extend(piece.and_then(|p| self.piece_dim(p)));
        out
    }

    /// A picked wall segment's thickness, as a dimension between its faces. None once the
    /// wall's thickness dimension shows it (wherever along the wall that is).
    fn thickness_across(&self, wall: WallId, seg: u16) -> Option<Constraint> {
        let target = PropertyRef::WallThickness(wall);
        let shown = |d: &PropertyDim| {
            d.target == target && crate::walls::thickness_dimension(&self.doc, d).is_some()
        };
        if self.doc.property_dims().any(|(_, d)| shown(d)) {
            return None;
        }
        let across = PropertyDim {
            target,
            seg,
            along: THICKNESS_ALONG,
            out: 0.0,
        };
        if let Some((c, _)) = crate::walls::thickness_dimension(&self.doc, &across) {
            return Some(c);
        }
        // A curved segment: between its two faces' arcs.
        let w = self.doc.wall(wall)?;
        let face = |part| {
            let mut pieces = w.made.curves.iter();
            let (_, id) = pieces.find(|(k, _)| k.seg == seg && k.part == part)?;
            matches!(self.doc.get(*id)?.kind, EntityKind::Arc { .. }).then_some(*id)
        };
        Some(Constraint::RadialGap {
            a: face(drift_core::Part::Left)?,
            b: face(drift_core::Part::Right)?,
            value: w.thickness,
        })
    }

    /// A wall's segment, as its wall runs.
    fn wall_seg(&self, wall: WallId, seg: u16) -> Option<Seg> {
        let wall = self.doc.wall(wall)?;
        let (segs, ..) = drift_geom::walls::regen::centreline(&self.doc, wall).ok()?;
        segs.get(usize::from(seg)).copied()
    }

    /// The end of a wall's straight centreline curve that typing its length moves: the free
    /// one (nothing joins it), so the corners stay; else the one the wall runs to. None for
    /// any other curve.
    fn seg_end_to_move(&self, curve: EntityId) -> Option<EntityId> {
        let BuildHit::Wall { wall, seg, .. } = self.build_at(curve)? else {
            return None;
        };
        let (a, b, pa, _) = self.line_ends(curve)?;
        let forward = self.wall_seg(wall, seg)?.start() == pa;
        let (start, end) = if forward { (a, b) } else { (b, a) };
        let ends = &self.doc.wall(wall)?.ends;
        let last = self.wall_curves(wall).len().checked_sub(1)?;
        let free = |point: EntityId, which: usize| {
            let at_end = usize::from(seg) == [0, last][which];
            // (Fixed, on a curve, at another point...: anything it is named in holds it.)
            let held = self
                .doc
                .constraints_on(point)
                .any(|c| !self.doc.is_driven(c));
            at_end && ends[which].tee.is_none() && !held && self.doc.users_of(point).count() == 1
        };
        Some(if free(start, 0) && !free(end, 1) {
            start
        } else {
            end
        })
    }

    /// Whether a dimension already measures what `c` does (the same geometry, any piece of a
    /// wall's face standing for the face).
    fn dimension_shown(&self, c: &Constraint) -> bool {
        let named = |c: &Constraint| {
            let mut all: Vec<EntityId> = c.entities().map(|e| self.whole_face(e)).collect();
            all.sort_unstable();
            all
        };
        let want = named(c);
        self.doc.constraints().any(|(_, d)| {
            d.is_dimension()
                && std::mem::discriminant(d) == std::mem::discriminant(c)
                && named(d) == want
        })
    }

    /// The first piece of the wall's face `id` is a piece of; `id` itself if it is none.
    fn whole_face(&self, id: EntityId) -> EntityId {
        let Some(BuildHit::Wall { wall, .. }) = self.build_at(id).filter(|h| h.is_face()) else {
            return id;
        };
        let made = self.doc.wall(wall).map(|w| &w.made.curves);
        let first = made.and_then(|m| {
            let (key, _) = m.iter().find(|(_, e)| **e == id)?;
            m.iter()
                .find(|(k, _)| k.seg == key.seg && k.part == key.part)
        });
        first.map_or(id, |(_, e)| *e)
    }

    /// The nearest line parallel to `line` on each side of it (left of its direction, then
    /// right) that runs alongside it.
    fn nearest_parallels(&self, line: EntityId) -> [Option<EntityId>; 2] {
        self.nearest_alongside(line, self.doc.iter(), |_, e| {
            e.style != LineKind::Construction
        })
    }

    /// The same for a wall's centreline: the nearest other wall segment on each side, by its
    /// centreline. On a side with none, the nearest line that is no part of a wall.
    fn nearest_walls(&self, line: EntityId) -> [Option<EntityId>; 2] {
        let centres = self
            .doc
            .walls()
            .filter_map(|(_, w)| self.doc.path(w.centre))
            .flat_map(|p| p.curves.iter())
            .filter_map(|id| Some((*id, self.doc.get(*id)?)));
        let walls = self.nearest_alongside(line, centres, |_, _| true);
        if walls.iter().all(Option::is_some) {
            return walls;
        }
        let builds = self.builds();
        let lines = self.nearest_alongside(line, self.doc.iter(), |id, e| {
            e.style != LineKind::Construction && builds.at(id).is_none()
        });
        [walls[0].or(lines[0]), walls[1].or(lines[1])]
    }

    /// The nearest of `among` parallel to `line` on each side of it (left of its direction,
    /// then right) that runs alongside it (overlapping it, measured along it), is shown and
    /// `takes` passes. One pass, looking at lines only (a big drawing has tens of thousands
    /// of entities).
    fn nearest_alongside<'a>(
        &self,
        line: EntityId,
        among: impl Iterator<Item = (EntityId, &'a Entity)>,
        takes: impl Fn(EntityId, &Entity) -> bool,
    ) -> [Option<EntityId>; 2] {
        let Some((a, b, pa, pb)) = self.line_ends(line) else {
            return [None; 2];
        };
        let len = pa.distance(pb);
        let u = (pb - pa) / len;
        let n = u.perp();
        let tol = 1e-9 * (1.0 + len);
        let mut best: [Option<(EntityId, f64)>; 2] = [None; 2];
        for (other, e) in among {
            let EntityKind::Line { a: oa, b: ob } = e.kind else {
                continue;
            };
            if other == line || [oa, ob].iter().any(|p| *p == a || *p == b) {
                continue;
            }
            let (Ok(qa), Ok(qb)) = (self.doc.point(oa), self.doc.point(ob)) else {
                continue;
            };
            if !(qb - qa).try_normalize().is_some_and(|d| parallel(u, d)) {
                continue;
            }
            let s = (qa - pa).dot(n);
            let (ta, tb) = ((qa - pa).dot(u), (qb - pa).dot(u));
            if !(ta.max(tb) > tol && ta.min(tb) < len - tol)
                || s.abs() <= tol
                || !self.doc.layer(e.layer).is_none_or(|l| l.visible)
                || !takes(other, e)
            {
                continue;
            }
            let k = usize::from(s < 0.0);
            // (Ties go to the first, as `min_by` gave.)
            if best[k].is_none_or(|(_, d)| s.abs() < d) {
                best[k] = Some((other, s.abs()));
            }
        }
        best.map(|b| b.map(|(id, _)| id))
    }

    /// The distance from `line` to a parallel `other`: from `other`'s middle if that is
    /// alongside `line` (where the dimension then shows), else from its end nearer the middle
    /// of where they run alongside.
    fn wall_dim(&self, line: EntityId, other: EntityId) -> Option<TempDim> {
        let (_, _, pa, pb) = self.line_ends(line)?;
        let (oa, ob, qa, qb) = self.line_ends(other)?;
        let len = pa.distance(pb);
        let u = (pb - pa) / len;
        let (ta, tb) = ((qa - pa).dot(u), (qb - pa).dot(u));
        let middle = (ta.min(tb).max(0.0) + ta.max(tb).min(len)) * 0.5;
        let point = if (0.0..=len).contains(&((ta + tb) * 0.5)) {
            other
        } else if (ta - middle).abs() <= (tb - middle).abs() {
            oa
        } else {
            ob
        };
        self.point_dim(line, point)
    }

    /// The distance from `line` to `point` (a point, or a line standing for its middle).
    fn point_dim(&self, line: EntityId, point: EntityId) -> Option<TempDim> {
        let (_, _, pa, pb) = self.line_ends(line)?;
        let n = (pb - pa).try_normalize()?.perp();
        let q = self.doc.ref_point(point)?;
        let s = (q - pa).dot(n);
        if s.abs() <= 1e-9 * (1.0 + pa.distance(pb)) {
            return None;
        }
        Some(TempDim {
            constraint: Constraint::PointLineDistance {
                point,
                line,
                value: 0.0,
            },
            // A larger distance moves the picked line away from the other end.
            moves: TempMove::Shift {
                curve: line,
                dir: -n * s.signum(),
            },
            reference: Some(point),
            seg: None,
            own: TempEnd::Itself,
            far: TempEnd::Itself,
            face: None,
        })
    }

    /// The same temporary dimension measured to `target` instead (a point, or a line: one
    /// parallel to the picked one, else its middle). `None` if it can't be: to a picked wall
    /// segment's own faces, jambs or corners, say.
    ///
    /// From a wall to another's face or centreline it stays between the walls, on that line of
    /// the other; an opening's goes to anything along its wall.
    pub fn retarget_temp_dim(&self, t: &TempDim, target: EntityId) -> Option<TempDim> {
        if t.on_opening().is_some() {
            return self.retarget_opening_dim(t, target);
        }
        let TempMove::Shift { curve, .. } = t.moves else {
            return None;
        };
        if target == curve || self.of_same_segment(curve, target) {
            return None;
        }
        let ends = self.line_ends(curve)?;
        if target == ends.0 || target == ends.1 {
            return None;
        }
        let u = (ends.3 - ends.2).try_normalize()?;
        if matches!(t.own, TempEnd::Wall { .. }) {
            // The way back to the picked wall, from another's centreline.
            let back = |other: EntityId| {
                let (_, _, qa, qb) = self.line_ends(other)?;
                let level = parallel(u, (qb - qa).try_normalize()?);
                let s = ((qa + qb) * 0.5 - ends.2).dot(u.perp());
                level.then(|| u.perp() * -s.signum())
            };
            if let Some((other, far)) = self.wall_dropped_on(target, back)
                && back(other).is_some()
            {
                let moved = TempDim {
                    own: t.own,
                    far,
                    ..self.wall_dim(curve, other)?
                };
                return moved.value(self).is_some_and(|v| v > 1e-6).then_some(moved);
            }
        }
        let moved = match self.doc.get(target)?.kind {
            EntityKind::Line { .. } => {
                let (_, _, qa, qb) = self.line_ends(target)?;
                if parallel(u, (qb - qa).try_normalize()?) {
                    self.wall_dim(curve, target)
                } else {
                    self.point_dim(curve, target)
                }
            }
            k if k.is_point() => self.point_dim(curve, target),
            _ => None,
        }?;
        Some(TempDim {
            own: t.own,
            ..moved
        })
    }

    /// Whether `target` is made by the wall segment whose centreline `curve` is (its faces and
    /// ends, the openings in it, and the corners of those).
    fn of_same_segment(&self, curve: EntityId, target: EntityId) -> bool {
        let segment = |id| match self.build_at(id)? {
            BuildHit::Wall { wall, seg, .. } => Some((wall, seg)),
            BuildHit::Opening { opening, .. } => self.doc.opening(opening).map(|o| (o.wall, o.seg)),
        };
        let Some(own) = segment(curve) else {
            return false;
        };
        let made =
            |id| self.build_at(id).is_some_and(BuildHit::generated) && segment(id) == Some(own);
        // (A corner two segments share is down as one's: by its faces, it is both's.)
        made(target) || self.doc.users_of(target).any(made)
    }

    /// What the value editor of a temporary dimension starts with: its value, or the
    /// expression a wall's thickness or an opening's width comes from.
    pub fn temp_dim_text(&self, t: &TempDim) -> Option<String> {
        if let TempMove::Thickness { wall, .. } = t.moves
            && let Some(expr) = &self.doc.wall(wall)?.thickness_expr
        {
            return Some(expr.clone());
        }
        if let TempMove::Width { opening } = t.moves
            && let Some(expr) = &self.doc.opening(opening)?.width_expr
        {
            return Some(expr.clone());
        }
        let value = t.measured(self)?.value()?;
        Some(self.doc.units().format_length(value))
    }

    /// [`set_temp_dim`](Self::set_temp_dim) from typed text. (A wall's thickness and an
    /// opening's width keep an expression of variables, as typed in the Inspector.)
    pub fn type_temp_dim(&mut self, t: &TempDim, text: &str) -> Result<(), String> {
        if let TempMove::Thickness { wall, .. } = t.moves {
            return self
                .set_wall_thickness(&[wall], text)
                .map_err(|e| e.to_string());
        }
        if let TempMove::Width { opening } = t.moves {
            return self
                .set_opening_width(opening, text)
                .map_err(|e| e.to_string());
        }
        let v = self
            .evaluate_text(text, drift_core::Kind::Length)
            .map_err(|e| e.to_string())?;
        self.set_temp_dim(t, v.value)
    }

    /// Type a value into a temporary dimension: the picked curve moves (or resizes) to suit,
    /// one undo step. Nothing is kept holding it.
    pub fn set_temp_dim(&mut self, t: &TempDim, value: f64) -> Result<(), String> {
        if let TempMove::Thickness { .. } | TempMove::Width { .. } = t.moves {
            return self.type_temp_dim(t, &format!("{value} mm"));
        }
        let current = t.value(self).ok_or("what it measures is gone")?;
        let positive = matches!(t.moves, TempMove::End { .. } | TempMove::Size { .. });
        if !value.is_finite() || value < 0.0 || (positive && value <= 0.0) {
            return Err("it must be more than zero".into());
        }
        let delta = value - current;
        if delta.abs() <= 1e-12 * (1.0 + value) {
            return Ok(());
        }
        let held = || "its relations hold it in place".to_owned();
        // Between a wall's faces: the same change between its centrelines.
        let between = drift_solver::measure(&self.doc, &t.constraint).map(|c| c + delta);
        match t.moves {
            TempMove::Thickness { .. } | TempMove::Width { .. } => {} // (Above.)
            TempMove::Slide { opening, toward } => {
                let (u0, _) = self
                    .opening_span(opening)
                    .ok_or("what it measures is gone")?;
                let to = match toward {
                    SegEnd::Start => u0 + delta,
                    SegEnd::End => u0 - delta,
                };
                self.slide_opening_typed(opening, to)
                    .map_err(|e| e.to_string())?;
            }
            TempMove::End { point, dir } if matches!(t.own, TempEnd::Length { .. }) => {
                if !self.lengthen_to(t, point, dir, value) {
                    return Err(held());
                }
            }
            TempMove::End { point, dir } => {
                let to = self.doc.point(point).map_err(|e| e.to_string())? + dir * delta;
                if !self.move_point_to(point, to) {
                    return Err(held());
                }
            }
            TempMove::Size { curve, diameter } => {
                let radius = if diameter { value / 2.0 } else { value };
                // An arc's radius is where its points are: solved for, as one typed in the
                // Inspector is.
                if let Some(EntityKind::Arc { .. }) = self.doc.get(curve).map(|e| e.kind) {
                    self.resize_once(t.constraint, &format!("{radius} mm"))
                        .map_err(|_| held())?;
                    // (The commit can still undo it.)
                    let reached = drift_solver::radius_of(&self.doc, curve)
                        .is_some_and(|r| (r - radius).abs() <= 1e-6 * (1.0 + radius));
                    return if reached { Ok(()) } else { Err(held()) };
                }
                self.doc.begin();
                if !self.drag_radius(curve, radius) {
                    self.doc.rollback();
                    self.sync();
                    return Err(held());
                }
                self.commit("Resize");
            }
            TempMove::Shift { curve, dir } => {
                let value = between.ok_or("what it measures is gone")?;
                // The geometry it is measured from stays where it is (#673): held there, the
                // move is the picked side's alone. Else the solve shares each step between
                // the two sides (a picked line tangent to an arc concentric with one tangent
                // to the other side moved that side too), and the typed value was missed
                // and refused. Only where nothing but moving that side too can reach the
                // value is it let go, as before.
                let own = self.doc.defining_points([curve]);
                let measured_from: Vec<EntityId> = t
                    .reference
                    .map(|r| self.doc.defining_points([r]))
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| !own.contains(p))
                    .collect();
                let went = (!measured_from.is_empty()
                    && self.shift_to(t, curve, dir, value, &measured_from))
                    || self.shift_to(t, curve, dir, value, &[]);
                if !went {
                    return Err(held());
                }
                self.commit("Move");
            }
        }
        Ok(())
    }

    /// Move a wall segment's end along `dir` until the length `t` reads `value` (one undo
    /// step). A wall it meets there can turn with it, which moves the corner on the face: what
    /// is left is closed after. False, with nothing changed, if it can't.
    fn lengthen_to(&mut self, t: &TempDim, point: EntityId, dir: DVec2, value: f64) -> bool {
        const ROUNDS: usize = 8;
        let dragged: Vec<Param> = Param::point(point).into_iter().collect();
        self.doc.begin();
        for _ in 0..ROUNDS {
            let Some(now) = t.value(self) else {
                break;
            };
            if (value - now).abs() < 1e-10 {
                break;
            }
            let step = dir * (value - now);
            if !self.drag_to(&[point], step, &dragged) {
                // Too far for one solve: go in steps.
                const STEPS: u32 = 16;
                for _ in 0..STEPS {
                    self.drag_to(&[point], step / f64::from(STEPS), &dragged);
                }
            }
        }
        let reached = t
            .value(self)
            .is_some_and(|now| (now - value).abs() <= 1e-6 * (1.0 + value));
        if !reached {
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.commit("Move point")
    }

    /// Shift `curve` along `dir` until `t` measures `value`, in a transaction it opens and
    /// leaves open if it gets there, with `held` points pinned where they are for the move
    /// alone (the pins are gone again either way). False, with nothing changed, if it can't.
    fn shift_to(
        &mut self,
        t: &TempDim,
        curve: EntityId,
        dir: DVec2,
        value: f64,
        held: &[EntityId],
    ) -> bool {
        let Some(current) = drift_solver::measure(&self.doc, &t.constraint) else {
            return false;
        };
        let delta = value - current;
        self.doc.begin();
        let pins: Vec<ConstraintId> = held
            .iter()
            .filter_map(|&point| {
                let at = self.doc.point(point).ok()?;
                self.doc.add_constraint(Constraint::Fix { point, at }).ok()
            })
            .collect();
        let dragged: Vec<Param> = self
            .doc
            .defining_points([curve])
            .iter()
            .copied()
            .flat_map(Param::point)
            .collect();
        if !self.drag_to(&[curve], dir * delta, &dragged) {
            // Too far for one solve: go in steps.
            const STEPS: u32 = 16;
            for _ in 0..STEPS {
                self.drag_to(&[curve], dir * delta / f64::from(STEPS), &dragged);
            }
        }
        // A drag follows closely rather than exactly: close what's left.
        for _ in 0..4 {
            let Some(now) = drift_solver::measure(&self.doc, &t.constraint) else {
                break;
            };
            if (value - now).abs() < 1e-10 {
                break;
            }
            self.drag_to(&[curve], dir * (value - now), &dragged);
        }
        for pin in pins {
            self.doc.remove_constraint(pin);
        }
        let reached = drift_solver::measure(&self.doc, &t.constraint)
            .is_some_and(|now| (now - value).abs() <= 1e-6 * (1.0 + value));
        if !reached {
            self.doc.rollback();
            self.sync();
        }
        reached
    }

    /// Make a temporary dimension a real one where it shows: `out` off what it measures.
    pub fn keep_temp_dim(
        &mut self,
        t: &TempDim,
        out: f64,
    ) -> Result<(Option<ConstraintId>, bool), String> {
        let c = match t.moves {
            TempMove::Thickness { .. } => t.measured(self),
            _ => self.kept(t),
        };
        let anchor = c.and_then(|c| crate::labels::dimension_anchor(&self.doc, &c));
        let offset = label_spot(self, t, out).zip(anchor).map(|(l, a)| l - a);
        self.make_temp_dim_permanent(t, offset)
    }

    /// Make a temporary dimension a real one, its label `offset` from its anchor. If it would
    /// over-define the sketch it's added as driven (a reference); the flag says so. (A wall's
    /// thickness becomes its thickness dimension, which is no constraint; an opening's holds
    /// the opening where it can, see [`crate::opening_dims`].)
    pub fn make_temp_dim_permanent(
        &mut self,
        t: &TempDim,
        offset: Option<DVec2>,
    ) -> Result<(Option<ConstraintId>, bool), String> {
        let c = match t.moves {
            TempMove::Thickness { .. } => t.measured(self),
            _ => self.kept(t),
        };
        let c = c.ok_or("there is nothing in the drawing there to dimension")?;
        // A piece of wall between openings only measures.
        if t.on_opening().is_some() && t.face.is_some() {
            return self
                .add_driven_dimension(c, offset)
                .map(|id| (Some(id), true))
                .map_err(|e| e.to_string());
        }
        // A picked opening's: it holds the opening where it can, else it only measures (#777).
        if t.on_opening().is_some() {
            return self
                .add_dimension(c, offset)
                .map(|id| (Some(id), self.doc.is_driven(id)))
                .map_err(|e| e.to_string());
        }
        if let TempMove::Thickness { wall, seg } = t.moves {
            let label = offset
                .zip(crate::labels::dimension_anchor(&self.doc, &c))
                .map(|(offset, anchor)| anchor + offset)
                .or_else(|| label_spot(self, t, self.doc.wall(wall)?.thickness));
            return match label {
                Some(at) if self.place_thickness_dimension(wall, seg, at) => Ok((None, false)),
                _ => Err("a curved wall's thickness has no dimension".into()),
            };
        }
        match self.add_dimension(c, offset) {
            // (Driven where walls can't be held by it: to sketch geometry, or a corner.)
            Ok(id) => Ok((Some(id), self.doc.is_driven(id))),
            Err(EditError::Redundant | EditError::Conflict) => {
                self.out.pending_driven = None;
                self.add_driven_dimension(c, offset)
                    .map(|id| (Some(id), true))
                    .map_err(|e| e.to_string())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The shape a temporary dimension's label sits beside (for placing it).
pub fn label_spot(ed: &Editor, t: &TempDim, out: f64) -> Option<DVec2> {
    if let TempMove::Thickness { wall, seg } = t.moves {
        let s = ed.wall_seg(wall, seg)?;
        let u = s.length() * THICKNESS_ALONG;
        // On the right of its centreline curve: a length shows on the left. (The curve may
        // run the other way to its wall.)
        let curve = *ed.wall_curves(wall).get(usize::from(seg))?;
        let back = ed
            .line_ends(curve)
            .is_some_and(|(_, _, a, b)| (b - a).dot(s.tangent(u)) < 0.0);
        let (left, right) = ed.doc.wall(wall)?.offsets();
        // (Its length shows inside its corners: then on the other side of that.)
        let on_left = match ed.outer_face(wall, seg) {
            Some(part) if ed.prefs.temp_dims.walls == WallEnds::Faces => {
                part == drift_core::Part::Left
            }
            _ => back,
        };
        let off = if on_left { left + out } else { right - out };
        return Some(s.at(u) + s.tangent(u).perp() * off);
    }
    if let Some(gap) = t.gap(ed, out) {
        return Some(gap.label);
    }
    match t.constraint {
        Constraint::Distance { a, b, .. } => {
            let (pa, pb) = (ed.doc.point(a).ok()?, ed.doc.point(b).ok()?);
            let n = (pb - pa).try_normalize()?.perp();
            // On the side away from a neighbour, if one is close; beyond a wall's face.
            let wall = t.seg.and_then(|(w, _)| ed.doc.wall(w));
            let face = wall.map_or(0.0, |w| w.offsets().0.abs().max(w.offsets().1.abs()));
            // (Past the row its pieces between openings show in.)
            let split = t.seg.is_some_and(|(w, seg)| ed.has_openings(w, seg));
            let rows = if split { 2.0 } else { 1.0 };
            Some((pa + pb) * 0.5 + n * (face + out * rows))
        }
        Constraint::PointLineDistance { point, line, .. } => {
            let q = ed.doc.ref_point(point)?;
            let foot = crate::labels::foot(&ed.doc, q, line)?;
            // Halfway between, where the lines run alongside.
            let Some(Shape::Line { a, b }) = ed.doc.shape(line) else {
                return Some((q + foot) * 0.5);
            };
            let len = a.distance(b);
            let u = (b - a) / len;
            let t = (foot - a).dot(u).clamp(0.0, len);
            Some(a + u * t + (q - foot) * 0.5)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::Document;
    use std::collections::HashMap;

    /// Two walls 100 apart (y = 0 and y = 100), 400 long, and a third further up.
    fn walls() -> (Editor, [EntityId; 3]) {
        let mut doc = Document::new();
        let mut line = |y: f64, x0: f64, x1: f64| {
            let a = doc.add_point(DVec2::new(x0, y));
            let b = doc.add_point(DVec2::new(x1, y));
            doc.add_line(a, b).unwrap()
        };
        let lines = [
            line(0.0, 0.0, 400.0),
            line(100.0, 0.0, 400.0),
            line(250.0, 100.0, 300.0),
        ];
        (Editor::new(doc), lines)
    }

    fn value(ed: &Editor, t: &TempDim) -> f64 {
        t.measured(ed).unwrap().value().unwrap()
    }

    #[test]
    fn a_picked_line_shows_its_length_and_its_neighbours() {
        let (mut ed, [low, mid, high]) = walls();
        ed.selection = [mid].into();
        let dims = ed.temp_dims();
        let values: Vec<f64> = dims.iter().map(|t| value(&ed, t)).collect();
        assert_eq!(values, [400.0, 150.0, 100.0]);
        assert_eq!(
            dims[1]
                .reference
                .and_then(|p| ed.doc.ref_point(p))
                .unwrap()
                .y,
            250.0
        );
        let _ = (low, high);
        // Nothing else picked only.
        ed.selected_fills.insert(drift_core::FillId(1));
        assert!(ed.temp_dims().is_empty());
    }

    #[test]
    fn typing_a_value_moves_the_picked_line_only() {
        let (mut ed, [low, mid, _]) = walls();
        ed.selection = [mid].into();
        let below = ed.temp_dims()[2];
        ed.set_temp_dim(&below, 120.0).unwrap();
        assert!((value(&ed, &below) - 120.0).abs() < 1e-9);
        let y = |ed: &Editor, l| match ed.doc.shape(l) {
            Some(Shape::Line { a, .. }) => a.y,
            _ => f64::NAN,
        };
        assert_eq!(y(&ed, low), 0.0, "the other end stays");
        assert!((y(&ed, mid) - 120.0).abs() < 1e-9);
        assert!(ed.doc.constraints().next().is_none(), "nothing is kept");
        // The length moves its far end.
        let length = ed.temp_dims()[0];
        ed.set_temp_dim(&length, 250.0).unwrap();
        assert!((value(&ed, &length) - 250.0).abs() < 1e-9);
        // One undo each.
        ed.undo();
        ed.undo();
        assert_eq!(y(&ed, mid), 100.0);
        assert!(ed.set_temp_dim(&length, -5.0).is_err());
    }

    #[test]
    fn a_held_line_says_so() {
        let (mut ed, [_, mid, _]) = walls();
        let Some(EntityKind::Line { a, b }) = ed.doc.get(mid).map(|e| e.kind) else {
            panic!("not a line")
        };
        ed.doc.begin();
        for p in [a, b] {
            ed.doc
                .add_constraint(Constraint::Fix {
                    point: p,
                    at: ed.doc.point(p).unwrap(),
                })
                .unwrap();
        }
        ed.commit("Fix");
        ed.selection = [mid].into();
        let below = ed.temp_dims()[2];
        assert!(ed.set_temp_dim(&below, 120.0).is_err());
        assert!((value(&ed, &below) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn the_far_end_can_move_and_it_can_be_made_permanent() {
        let (mut ed, [low, mid, high]) = walls();
        ed.selection = [mid].into();
        let above = ed.temp_dims()[1];
        // Onto the lower wall instead, then onto a point.
        let to_low = ed.retarget_temp_dim(&above, low).unwrap();
        assert_eq!(value(&ed, &to_low), 100.0);
        let Some(EntityKind::Line { a: corner, .. }) = ed.doc.get(high).map(|e| e.kind) else {
            panic!("not a line")
        };
        assert_eq!(
            value(&ed, &ed.retarget_temp_dim(&above, corner).unwrap()),
            150.0
        );
        assert!(ed.retarget_temp_dim(&above, mid).is_none(), "not itself");
        // Permanent: a real dimension; then it isn't shown as a temporary one.
        let (id, driven) = ed.make_temp_dim_permanent(&to_low, None).unwrap();
        assert!(!driven);
        assert_eq!(ed.doc.constraint(id.unwrap()).unwrap().value(), Some(100.0));
        assert_eq!(ed.temp_dims().len(), 2);
    }

    /// A quarter arc of radius 10, its start on the end of a line tangent to it.
    fn arc_on_a_line() -> (Editor, EntityId, EntityId) {
        let mut doc = Document::new();
        let c = doc.add_point(DVec2::ZERO);
        let [far, start, end] =
            [(10.0, -30.0), (10.0, 0.0), (0.0, 10.0)].map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let line = doc.add_line(far, start).unwrap();
        let arc = doc.add_arc(c, start, end).unwrap();
        (Editor::new(doc), line, arc)
    }

    #[test]
    fn typing_an_arcs_radius_resizes_it() {
        let radius = |ed: &Editor, arc| drift_solver::radius_of(&ed.doc, arc).unwrap();
        for tangent in [false, true] {
            let (mut ed, line, arc) = arc_on_a_line();
            if tangent {
                ed.add_constraints("Tangent", &[Constraint::Tangent { a: line, b: arc }])
                    .unwrap();
            }
            let held = ed.doc.constraint_count();
            ed.selection = [arc].into();
            let dim = ed.temp_dims()[0];
            for r in [16.0, 4.0] {
                ed.set_temp_dim(&dim, r).unwrap();
                assert!((radius(&ed, arc) - r).abs() < 1e-6, "{}", radius(&ed, arc));
                assert_eq!(ed.doc.constraint_count(), held, "nothing is kept");
            }
            // One undo each.
            ed.undo();
            assert!((radius(&ed, arc) - 16.0).abs() < 1e-6);
            ed.undo();
            assert!((radius(&ed, arc) - 10.0).abs() < 1e-9);
            assert!(ed.set_temp_dim(&dim, 0.0).is_err());
        }
    }

    #[test]
    fn a_held_arc_keeps_its_radius_and_says_so() {
        let (mut ed, _, arc) = arc_on_a_line();
        let Some(EntityKind::Arc { center, start, .. }) = ed.doc.get(arc).map(|e| e.kind) else {
            panic!("not an arc")
        };
        ed.doc.begin();
        for point in [center, start] {
            let at = ed.doc.point(point).unwrap();
            ed.doc
                .add_constraint(Constraint::Fix { point, at })
                .unwrap();
        }
        ed.commit("Fix");
        ed.selection = [arc].into();
        let dim = ed.temp_dims()[0];
        assert!(ed.set_temp_dim(&dim, 16.0).is_err());
        assert!((value(&ed, &dim) - 10.0).abs() < 1e-9);
        assert_eq!(ed.doc.constraint_count(), 2);
    }

    #[test]
    fn circles_resize() {
        let mut doc = Document::new();
        let c = doc.add_point(DVec2::ZERO);
        let circle = doc.add_circle(c, 10.0).unwrap();
        let mut ed = Editor::new(doc);
        ed.selection = [circle].into();
        let dims = ed.temp_dims();
        assert_eq!(dims.len(), 1);
        assert_eq!(value(&ed, &dims[0]), 20.0);
        ed.set_temp_dim(&dims[0], 30.0).unwrap();
        assert!((drift_solver::radius_of(&ed.doc, circle).unwrap() - 15.0).abs() < 1e-9);
    }

    /// Two parallel level lines with concentric arcs tangent to them (#673), at `o`: `low`
    /// from (-13380, 0) to (0, 0), held level, with an arc of radius 4553 about (0, 4553)
    /// starting at its end, tangent to it, and ending on an upright line tangent to it; a
    /// second arc about its own centre, held concentric with the first, of radius 3214,
    /// starting at (0, 1339), where `high` starts, held parallel to `low` and tangent to that
    /// arc and running to (-8839, 1339), and ending on a second upright line, held parallel
    /// to the first and tangent to it. As (editor, low, high, first arc, second arc).
    fn concentric_between_parallels(o: DVec2) -> (Editor, EntityId, EntityId, EntityId, EntityId) {
        let mut doc = Document::new();
        let p = |doc: &mut Document, x: f64, y: f64| doc.add_point(o + DVec2::new(x, y));
        let (l0, l1) = (p(&mut doc, -13380.0, 0.0), p(&mut doc, 0.0, 0.0));
        let low = doc.add_line(l0, l1).unwrap();
        let (c1, e1) = (p(&mut doc, 0.0, 4553.0), p(&mut doc, 4553.0, 4553.0));
        let first = doc.add_arc(c1, l1, e1).unwrap();
        let t1 = p(&mut doc, 4553.0, 11051.0);
        let up1 = doc.add_line(e1, t1).unwrap();
        let (c2, s2, e2) = (
            p(&mut doc, 0.0, 4553.0),
            p(&mut doc, 0.0, 1339.0),
            p(&mut doc, 3214.0, 4553.0),
        );
        let second = doc.add_arc(c2, s2, e2).unwrap();
        let h1 = p(&mut doc, -8839.0, 1339.0);
        let high = doc.add_line(s2, h1).unwrap();
        let t2 = p(&mut doc, 3214.0, 10732.0);
        let up2 = doc.add_line(e2, t2).unwrap();
        let mut ed = Editor::new(doc);
        ed.add_constraints(
            "Relations",
            &[
                Constraint::Horizontal { line: low },
                Constraint::Tangent { a: low, b: first },
                Constraint::Vertical { line: up1 },
                Constraint::Tangent { a: up1, b: first },
                Constraint::Concentric {
                    a: first,
                    b: second,
                },
                Constraint::Parallel { a: low, b: high },
                Constraint::Tangent { a: high, b: second },
                Constraint::Parallel { a: up1, b: up2 },
                Constraint::Tangent { a: up2, b: second },
            ],
        )
        .unwrap();
        (ed, low, high, first, second)
    }

    /// A typed distance between parallel lines moves the picked line to exactly that value,
    /// and the line it is measured from stays put (#673): the arcs between take up the
    /// change. Before, nothing held `low`, the solve shared each step of the move between
    /// the two, and the typed value was refused as held in place.
    #[test]
    fn a_typed_distance_moves_the_picked_line_and_not_the_one_measured_from() {
        for (o, wanted) in [
            (DVec2::ZERO, 1339.85),
            (DVec2::ZERO, 1500.0),
            (DVec2::ZERO, 1000.0),
            (DVec2::new(-36630.0, 24387.0), 1339.85),
        ] {
            let (mut ed, low, high, ..) = concentric_between_parallels(o);
            let low_was = ed.doc.shape(low).unwrap();
            ed.selection = [high].into();
            let dim = *ed
                .temp_dims()
                .iter()
                .find(|t| t.reference == Some(low))
                .expect("the distance to low");
            assert!((value(&ed, &dim) - 1339.0).abs() < 1e-6);
            ed.set_temp_dim(&dim, wanted)
                .unwrap_or_else(|e| panic!("{wanted}: {e}"));
            assert!(
                (value(&ed, &dim) - wanted).abs() <= 1e-6 * wanted,
                "{wanted}: {}",
                value(&ed, &dim)
            );
            assert_eq!(ed.doc.shape(low).unwrap(), low_was, "{wanted}: low moved");
            assert!(ed.analysis().conflicts.is_empty());
            ed.undo();
            assert!((value(&ed, &dim) - 1339.0).abs() < 1e-6, "one undo");
        }
    }

    /// One that can't be reached is still refused, saying why: past the inner arc's
    /// centre the outer arc would have to turn inside out (its radius can't go below the
    /// inner arc's when the lines are pinned apart by a fixed low line and a fixed centre).
    #[test]
    fn a_typed_distance_that_cant_be_reached_is_refused() {
        let (mut ed, low, high, inner, outer) = concentric_between_parallels(DVec2::ZERO);
        let Some(EntityKind::Arc { center, .. }) = ed.doc.get(outer).map(|e| e.kind) else {
            panic!("not an arc")
        };
        let Some(EntityKind::Line { a, b }) = ed.doc.get(low).map(|e| e.kind) else {
            panic!("not a line")
        };
        ed.doc.begin();
        for point in [a, b, center] {
            let at = ed.doc.point(point).unwrap();
            ed.doc
                .add_constraint(Constraint::Fix { point, at })
                .unwrap();
        }
        let r = drift_solver::radius_of(&ed.doc, outer).unwrap();
        ed.doc
            .add_constraint(Constraint::Radius {
                curve: outer,
                value: r,
            })
            .unwrap();
        ed.commit("Fix");
        let _ = inner;
        ed.selection = [high].into();
        let dim = *ed
            .temp_dims()
            .iter()
            .find(|t| t.reference == Some(low))
            .unwrap();
        assert_eq!(
            ed.set_temp_dim(&dim, 1500.0),
            Err("its relations hold it in place".to_owned())
        );
        assert!((value(&ed, &dim) - 1339.0).abs() < 1e-6);
    }

    /// Typing a line's length moves its free end; its other end stays (#673's check of the
    /// other kinds): `high`'s start is on the outer arc, tangent there.
    #[test]
    fn a_typed_length_keeps_the_other_end() {
        let (mut ed, _, high, ..) = concentric_between_parallels(DVec2::ZERO);
        let Some(EntityKind::Line { a, .. }) = ed.doc.get(high).map(|e| e.kind) else {
            panic!("not a line")
        };
        let start = ed.doc.point(a).unwrap();
        ed.selection = [high].into();
        let dim = ed.temp_dims()[0];
        assert!(matches!(dim.moves, TempMove::End { .. }));
        ed.set_temp_dim(&dim, 9000.0).unwrap();
        assert!((value(&ed, &dim) - 9000.0).abs() <= 1e-6 * 9000.0);
        assert_eq!(ed.doc.point(a).unwrap(), start, "the other end moved");
    }

    /// Typing an arc's radius reaches it exactly and isn't refused (#673's check of the
    /// other kinds: a Size has no side it is measured from to drift; it is solved as one
    /// typed in the Inspector is).
    #[test]
    fn a_typed_radius_between_the_parallels_is_reached() {
        let (mut ed, _, _, _, second) = concentric_between_parallels(DVec2::ZERO);
        ed.selection = [second].into();
        let dim = ed.temp_dims()[0];
        assert!(matches!(dim.moves, TempMove::Size { .. }));
        for r in [3000.0, 3500.0] {
            ed.set_temp_dim(&dim, r).unwrap();
            // (To the solver's bar: a billionth of the sketch, here about 5e-6 mm.)
            assert!((drift_solver::radius_of(&ed.doc, second).unwrap() - r).abs() < 1e-8 * r);
            assert!(ed.analysis().conflicts.is_empty());
        }
    }

    /// #678: a radius typed in an under-defined sketch moves only what it must, as in
    /// SolidWorks, Onshape and Fusion. In #673's setup (two level lines, concentric arcs
    /// tangent to them, plumb lines tangent at the arcs' far ends; nothing fixed), the outer
    /// arc's centre stays where it is, the lines tangent to it move by the radius's change
    /// alone (the level one up or down, the plumb one sideways), and nothing else moves.
    /// Before, the solve shared the change over everything free: the centre moved and the
    /// tangent lines shifted about 120 mm. Typed in the temporary dimension and in the
    /// Inspector alike.
    #[test]
    fn a_typed_radius_keeps_the_centre_and_moves_the_tangent_lines_by_the_change() {
        for inspector in [false, true] {
            for wanted in [3000.0, 3500.0] {
                let (mut ed, low, high, first, second) = concentric_between_parallels(DVec2::ZERO);
                let was: HashMap<EntityId, DVec2> = ed
                    .doc
                    .iter()
                    .filter(|(_, e)| e.kind.is_point())
                    .map(|(id, _)| (id, ed.doc.point(id).unwrap()))
                    .collect();
                let r0 = drift_solver::radius_of(&ed.doc, second).unwrap();
                let change = wanted - r0;
                ed.selection = [second].into();
                if inspector {
                    ed.set_size(
                        Constraint::Radius {
                            curve: second,
                            value: wanted,
                        },
                        &format!("{wanted}"),
                    )
                    .unwrap();
                } else {
                    let dim = ed.temp_dims()[0];
                    assert!(matches!(dim.moves, TempMove::Size { .. }));
                    ed.set_temp_dim(&dim, wanted).unwrap();
                }
                let how = if inspector { "inspector" } else { "temporary" };
                let r = drift_solver::radius_of(&ed.doc, second).unwrap();
                // (To the solver's bar, about 5e-6 mm here; and every move to a tenth of a µm.)
                assert!(
                    (r - wanted).abs() < 1e-8 * wanted,
                    "{how} {wanted}: radius {r}"
                );
                assert!(ed.analysis().conflicts.is_empty());
                let moved = |p: EntityId| ed.doc.point(p).unwrap() - was[&p];
                let Some(EntityKind::Arc { center, start, end }) =
                    ed.doc.get(second).map(|e| e.kind)
                else {
                    panic!("not an arc")
                };
                assert!(
                    moved(center).length() < 1e-4,
                    "{how} {wanted}: the centre moved {}",
                    moved(center)
                );
                // The level line tangent at the arc's start goes down by the change, the
                // plumb one at its end out by it.
                let Some(EntityKind::Line { a: h0, b: h1 }) = ed.doc.get(high).map(|e| e.kind)
                else {
                    panic!("not a line")
                };
                for p in [start, h0, h1] {
                    assert!(
                        moved(p).distance(DVec2::new(0.0, -change)) < 1e-4,
                        "{how} {wanted}: {p} moved {}",
                        moved(p)
                    );
                }
                let up2 = ed
                    .doc
                    .iter()
                    .find_map(|(id, e)| match e.kind {
                        EntityKind::Line { a, b } if a == end => Some((id, b)),
                        _ => None,
                    })
                    .unwrap();
                for p in [end, up2.1] {
                    assert!(
                        moved(p).distance(DVec2::new(change, 0.0)) < 1e-4,
                        "{how} {wanted}: {p} moved {}",
                        moved(p)
                    );
                }
                // Nothing else moves: the level line below, the inner arc and its plumb line.
                let others = ed.doc.defining_points([low, first]);
                let rest: Vec<EntityId> = was
                    .keys()
                    .copied()
                    .filter(|p| ![center, start, end, h0, h1, up2.1].contains(p))
                    .collect();
                assert!(others.iter().all(|p| rest.contains(p)));
                for p in rest {
                    assert!(
                        moved(p).length() < 1e-4,
                        "{how} {wanted}: {p} moved {}",
                        moved(p)
                    );
                }
            }
        }
    }

    /// #678: a radius that can be met only by moving the centre still is. With the far ends
    /// of the two lines tangent to the outer arc fixed, the lines stay where they are (each
    /// is held level or plumb by its parallel), so the arc can't shrink about its centre:
    /// the centre moves into the corner the lines make, to (214, 4339) for 3000, the radius
    /// is met, and the fixed ends don't move.
    #[test]
    fn a_typed_radius_that_needs_the_centre_moved_still_is_met() {
        for inspector in [false, true] {
            let (mut ed, _, high, _, second) = concentric_between_parallels(DVec2::ZERO);
            let Some(EntityKind::Arc { center, end, .. }) = ed.doc.get(second).map(|e| e.kind)
            else {
                panic!("not an arc")
            };
            let up2 = ed
                .doc
                .iter()
                .find_map(|(id, e)| match e.kind {
                    EntityKind::Line { a, .. } if a == end => Some(id),
                    _ => None,
                })
                .unwrap();
            let far = |line: EntityId| match ed.doc.get(line).map(|e| e.kind) {
                Some(EntityKind::Line { b, .. }) => b,
                _ => panic!("not a line"),
            };
            let fixed = [far(high), far(up2)];
            ed.doc.begin();
            for &point in &fixed {
                let at = ed.doc.point(point).unwrap();
                ed.doc
                    .add_constraint(Constraint::Fix { point, at })
                    .unwrap();
            }
            ed.commit("Fix");
            let was: Vec<DVec2> = fixed.iter().map(|p| ed.doc.point(*p).unwrap()).collect();
            let c0 = ed.doc.point(center).unwrap();
            ed.selection = [second].into();
            let wanted = 3000.0;
            if inspector {
                ed.set_size(
                    Constraint::Radius {
                        curve: second,
                        value: wanted,
                    },
                    &format!("{wanted}"),
                )
                .unwrap();
            } else {
                let dim = ed.temp_dims()[0];
                ed.set_temp_dim(&dim, wanted).unwrap();
            }
            let r = drift_solver::radius_of(&ed.doc, second).unwrap();
            assert!((r - wanted).abs() < 1e-8 * wanted, "radius {r}");
            let c1 = ed.doc.point(center).unwrap();
            assert!(c0 != c1);
            assert!(
                c1.distance(DVec2::new(214.0, 4339.0)) < 1e-4,
                "the centre went to {c1}"
            );
            for (p, at) in fixed.iter().zip(was) {
                assert_eq!(ed.doc.point(*p).unwrap(), at);
            }
        }
    }

    /// #678's Done when 2 where the centre must move (the review of #687): in #673's setup
    /// with only the low line's start fixed, R1 typed from 4553 to 5000 must raise its
    /// centre by 447, and nothing makes it go sideways. The temporary dimension and the
    /// Inspector move everything the same, to the bit, and the centre goes up by the change
    /// and sideways by under a millimetre (the temporary dimension moved it 63.9 mm sideways,
    /// shared out by a solve of the whole sketch, where the Inspector's moved it 0.11 mm).
    #[test]
    fn a_typed_radius_that_must_move_the_centre_moves_it_the_same_both_ways() {
        let mut landed: Vec<Vec<(EntityId, DVec2)>> = Vec::new();
        for inspector in [false, true] {
            let how = if inspector { "inspector" } else { "temporary" };
            let (mut ed, low, _, first, _) = concentric_between_parallels(DVec2::ZERO);
            let Some(EntityKind::Line { a, .. }) = ed.doc.get(low).map(|e| e.kind) else {
                panic!("not a line")
            };
            let Some(EntityKind::Arc { center, .. }) = ed.doc.get(first).map(|e| e.kind) else {
                panic!("not an arc")
            };
            ed.doc.begin();
            let at = ed.doc.point(a).unwrap();
            ed.doc
                .add_constraint(Constraint::Fix { point: a, at })
                .unwrap();
            ed.commit("Fix");
            let c0 = ed.doc.point(center).unwrap();
            let r0 = drift_solver::radius_of(&ed.doc, first).unwrap();
            assert!((r0 - 4553.0).abs() < 1e-6);
            let wanted = 5000.0;
            ed.selection = [first].into();
            if inspector {
                ed.set_size(
                    Constraint::Radius {
                        curve: first,
                        value: wanted,
                    },
                    &format!("{wanted}"),
                )
                .unwrap();
            } else {
                let dim = ed.temp_dims()[0];
                assert!(matches!(dim.moves, TempMove::Size { .. }));
                ed.set_temp_dim(&dim, wanted).unwrap();
            }
            let r = drift_solver::radius_of(&ed.doc, first).unwrap();
            assert!((r - wanted).abs() < 1e-8 * wanted, "{how}: radius {r}");
            assert!(ed.analysis().conflicts.is_empty(), "{how}");
            assert_eq!(ed.doc.point(a).unwrap(), at, "{how}: the fixed end moved");
            let moved = ed.doc.point(center).unwrap() - c0;
            assert!(
                (moved.y - (wanted - r0)).abs() < 1e-4 && moved.x.abs() < 1.0,
                "{how}: the centre moved {moved}"
            );
            let mut points: Vec<(EntityId, DVec2)> = ed
                .doc
                .iter()
                .filter(|(_, e)| e.kind.is_point())
                .map(|(id, _)| (id, ed.doc.point(id).unwrap()))
                .collect();
            points.sort_by_key(|(id, _)| *id);
            landed.push(points);
        }
        assert_eq!(landed[0], landed[1], "the two ways landed apart");
    }
    /// The review of #687: a circle (R20) tangent to a level line and a plumb one, the plumb
    /// line's top end held sideways (by a horizontal distance to a fixed point, by `FixX`, or
    /// on a fixed plumb line). Kept, the centre would let the circle grow only with the plumb
    /// line slid hundreds of millimetres along itself (111 mm for R20.1, 1,027 for R30), so
    /// the centre moves instead, as on main and in SolidWorks, Onshape and Fusion: by the
    /// change, both lines staying. Nothing moves more than twice the change, through the
    /// Inspector and the temporary dimension, for a circle and for an arc filleting the corner.
    #[test]
    fn a_typed_radius_that_would_fling_a_tangent_line_moves_the_centre() {
        for arc in [false, true] {
            for hold in 0..3 {
                for inspector in [false, true] {
                    for wanted in [20.1, 21.0, 30.0, 16.0] {
                        let mut doc = Document::new();
                        let mut p = |x: f64, y: f64| doc.add_point(DVec2::new(x, y));
                        let (a, b) = (p(-100.0, 0.0), p(if arc { 0.0 } else { 100.0 }, 0.0));
                        let (d, e) = (p(20.0, if arc { 20.0 } else { -50.0 }), p(20.0, 90.0));
                        let (c, o) = (p(0.0, 20.0), p(-150.0, -50.0));
                        let (v0, v1) = (p(20.0, -300.0), p(20.0, 300.0));
                        let level = doc.add_line(a, b).unwrap();
                        let plumb = doc.add_line(d, e).unwrap();
                        let fence = doc.add_line(v0, v1).unwrap();
                        let round = if arc {
                            doc.add_arc(c, b, d).unwrap()
                        } else {
                            doc.add_circle(c, 20.0).unwrap()
                        };
                        let mut ed = Editor::new(doc);
                        let mut rel = vec![
                            Constraint::Horizontal { line: level },
                            Constraint::Tangent { a: level, b: round },
                            Constraint::Tangent { a: plumb, b: round },
                        ];
                        for point in [o, v0, v1] {
                            let at = ed.doc.point(point).unwrap();
                            rel.push(Constraint::Fix { point, at });
                        }
                        rel.push(match hold {
                            0 => Constraint::HorizontalDistance {
                                a: o,
                                b: e,
                                value: 170.0,
                            },
                            1 => Constraint::FixX { point: e, x: 20.0 },
                            _ => Constraint::PointOnCurve {
                                point: e,
                                curve: fence,
                            },
                        });
                        ed.add_constraints("Relations", &rel).unwrap();
                        let how = format!(
                            "{} held {hold} by {} to {wanted}",
                            if arc { "arc" } else { "circle" },
                            if inspector { "inspector" } else { "temporary" }
                        );
                        let was: Vec<DVec2> = [a, b, d, e, c]
                            .iter()
                            .map(|q| ed.doc.point(*q).unwrap())
                            .collect();
                        ed.selection = [round].into();
                        if inspector {
                            ed.set_size(
                                Constraint::Radius {
                                    curve: round,
                                    value: wanted,
                                },
                                &format!("{wanted} mm"),
                            )
                            .unwrap_or_else(|e| panic!("{how}: {e}"));
                        } else {
                            let dim = *ed
                                .temp_dims()
                                .iter()
                                .find(|t| matches!(t.moves, TempMove::Size { .. }))
                                .unwrap();
                            let value =
                                if matches!(dim.moves, TempMove::Size { diameter: true, .. }) {
                                    2.0 * wanted
                                } else {
                                    wanted
                                };
                            ed.set_temp_dim(&dim, value)
                                .unwrap_or_else(|e| panic!("{how}: {e}"));
                        }
                        let r = drift_solver::radius_of(&ed.doc, round).unwrap();
                        assert!((r - wanted).abs() < 1e-6 * wanted, "{how}: radius {r}");
                        let change = (wanted - 20.0_f64).abs();
                        for (q, w) in [a, b, d, e, c].iter().zip(&was) {
                            let moved = ed.doc.point(*q).unwrap().distance(*w);
                            assert!(moved <= 2.0 * change + 1e-6, "{how}: {q} moved {moved}");
                        }
                        // The plumb line stays where it is held.
                        assert!(
                            (ed.doc.point(e).unwrap().x - 20.0).abs() < 1e-6,
                            "{how}: the held end left"
                        );
                    }
                }
            }
        }
    }
    /// A circle (R20, centre at (300, 200)) in a corner: tangent to `ang`° lines from a point
    /// on its left, the lower one level, and a radius typed `wanted` in the Inspector, or by
    /// editing a radius dimension already there (`edit`). Returns how far the centre moved and
    /// the most any point moved, each over the radius's change.
    fn typed_in_a_corner(triangle: bool, wanted: f64, edit: bool) -> (f64, f64) {
        let (r0, c0) = (20.0, DVec2::new(300.0, 200.0));
        let dir = |a: f64| DVec2::new(a.to_radians().cos(), a.to_radians().sin());
        let mut doc = Document::new();
        let c = doc.add_point(c0);
        let round = doc.add_circle(c, r0).unwrap();
        let mut rel = Vec::new();
        if triangle {
            // A 30°, 60°, 90° triangle about the circle, its 30° corner fixed.
            let (p, q) = (30.0_f64, 60.0_f64);
            let a0 = c0 + DVec2::new(-r0 / (p / 2.0).to_radians().tan(), -r0);
            let b0 = c0 + DVec2::new(r0 / (q / 2.0).to_radians().tan(), -r0);
            let side = (b0.x - a0.x) * q.to_radians().sin() / (p + q).to_radians().sin();
            let (a, b) = (doc.add_point(a0), doc.add_point(b0));
            let d = doc.add_point(a0 + dir(p) * side);
            for (x, y) in [(a, b), (b, d), (d, a)] {
                let line = doc.add_line(x, y).unwrap();
                rel.push(Constraint::Tangent { a: line, b: round });
            }
            rel.push(Constraint::Fix { point: a, at: a0 });
        } else {
            // Two lines from a corner at 60°, the lower one level.
            let apex = c0 + DVec2::new(-r0 / 30.0_f64.to_radians().tan(), -r0);
            let a = doc.add_point(apex);
            let b = doc.add_point(apex + dir(0.0) * 250.0);
            let d = doc.add_point(apex + dir(60.0) * 250.0);
            let level = doc.add_line(a, b).unwrap();
            let slant = doc.add_line(a, d).unwrap();
            rel.push(Constraint::Tangent { a: level, b: round });
            rel.push(Constraint::Tangent { a: slant, b: round });
            rel.push(Constraint::Horizontal { line: level });
        }
        let mut ed = Editor::new(doc);
        ed.add_constraints("Relations", &rel).unwrap();
        if edit {
            ed.add_constraints(
                "Radius",
                &[Constraint::Radius {
                    curve: round,
                    value: r0,
                }],
            )
            .unwrap();
        }
        let points: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let was: Vec<DVec2> = points.iter().map(|p| ed.doc.point(*p).unwrap()).collect();
        ed.selection = [round].into();
        ed.set_size(
            Constraint::Radius {
                curve: round,
                value: wanted,
            },
            &format!("{wanted} mm"),
        )
        .unwrap();
        let r = drift_solver::radius_of(&ed.doc, round).unwrap();
        assert!((r - wanted).abs() < 1e-6 * wanted, "radius {r}");
        let change = (wanted - r0).abs();
        let most = points
            .iter()
            .zip(&was)
            .map(|(p, w)| ed.doc.point(*p).unwrap().distance(*w))
            .fold(0.0, f64::max);
        (
            ed.doc.point(c).unwrap().distance(c0) / change,
            most / change,
        )
    }

    /// The review of #687: a circle in a 60° corner keeps its centre whatever radius is typed,
    /// and the corner's lines move to meet it (the corner by the change over sin 30°, twice
    /// it). With the limit at twice the change, round-off decided: 20.1, 24 and 30 kept the
    /// centre and 21 moved it. Typed and edited alike.
    #[test]
    fn a_typed_radius_in_a_sixty_degree_corner_keeps_its_centre_at_any_size() {
        for edit in [false, true] {
            for wanted in [20.1, 21.0, 24.0, 30.0, 16.0] {
                let (centre, most) = typed_in_a_corner(false, wanted, edit);
                assert!(
                    centre < 1e-6 && (most - 2.0).abs() < 1e-6,
                    "{wanted} (edit {edit}): the centre moved {centre}, a point {most} times the change"
                );
            }
        }
    }

    /// The review of #687: a circle in a 30°, 60°, 90° triangle whose 30° corner is fixed
    /// keeps its centre, moving points at most 2.85 times the radius's change. With the limit
    /// at twice it, the centre moved instead, and points 5.5 times the change: further.
    #[test]
    fn a_typed_radius_in_a_triangle_fixed_at_its_sharp_corner_keeps_its_centre() {
        for edit in [false, true] {
            for wanted in [20.1, 21.0, 24.0, 30.0, 16.0] {
                let (centre, most) = typed_in_a_corner(true, wanted, edit);
                assert!(
                    centre < 1e-6 && most < 3.0,
                    "{wanted} (edit {edit}): the centre moved {centre}, a point {most} times the change"
                );
            }
        }
    }

    /// #690: a slot, two R20 arcs with centres (300, 200) and (400, 200) joined by lines
    /// tangent to both (sharing the arcs' ends), with nothing else: no Equal, no Fix. The
    /// first arc's radius typed `wanted` in the Inspector (0), by editing a radius dimension
    /// already there (1) or in the temporary dimension (2). Returns the editor, the points
    /// as they were, the two arcs and their centres.
    fn typed_in_a_slot(
        equal: bool,
        how: usize,
        wanted: f64,
    ) -> (Editor, Vec<(EntityId, DVec2)>, [EntityId; 4]) {
        let mut doc = Document::new();
        let mut p = |x: f64, y: f64| doc.add_point(DVec2::new(x, y));
        let (c1, c2) = (p(300.0, 200.0), p(400.0, 200.0));
        let (t1, b1) = (p(300.0, 220.0), p(300.0, 180.0));
        let (t2, b2) = (p(400.0, 220.0), p(400.0, 180.0));
        let first = doc.add_arc(c1, t1, b1).unwrap();
        let second = doc.add_arc(c2, b2, t2).unwrap();
        let top = doc.add_line(t1, t2).unwrap();
        let bottom = doc.add_line(b1, b2).unwrap();
        let mut ed = Editor::new(doc);
        let mut rel: Vec<Constraint> = [top, bottom]
            .iter()
            .flat_map(|&a| [first, second].map(|b| Constraint::Tangent { a, b }))
            .collect();
        if equal {
            rel.push(Constraint::Equal {
                a: first,
                b: second,
            });
        }
        ed.add_constraints("Relations", &rel).unwrap();
        let radius = Constraint::Radius {
            curve: first,
            value: wanted,
        };
        if how == 1 {
            ed.add_constraints("Radius", &[radius.with_value(20.0)])
                .unwrap();
        }
        let was: Vec<(EntityId, DVec2)> = ed
            .doc
            .iter()
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| (id, ed.doc.point(id).unwrap()))
            .collect();
        ed.selection = [first].into();
        let what = format!("equal {equal}, way {how}, {wanted}");
        if how == 2 {
            let dim = *ed
                .temp_dims()
                .iter()
                .find(|t| matches!(t.moves, TempMove::Size { .. }))
                .unwrap();
            let value = if matches!(dim.moves, TempMove::Size { diameter: true, .. }) {
                2.0 * wanted
            } else {
                wanted
            };
            ed.set_temp_dim(&dim, value)
                .unwrap_or_else(|e| panic!("{what}: {e}"));
        } else {
            ed.set_size(radius, &format!("{wanted} mm"))
                .unwrap_or_else(|e| panic!("{what}: {e}"));
        }
        (ed, was, [first, second, c1, c2])
    }

    /// #690: a radius typed on one end of a slot whose ends aren't Equal moves the sketch on
    /// the order of the change, as SolidWorks, Onshape and Fusion do: the arc grows about its
    /// centre, the other end (its centre and radius) stays, and the lines turn a little to
    /// stay tangent to both. Before, every way of typing it slid the arc about 108 mm,
    /// whatever the change (20.1: 107.7 mm; 30: 108.2). With the ends Equal, both grow and
    /// every point moves by the change exactly, as before.
    #[test]
    fn a_typed_radius_on_one_end_of_a_slot_moves_it_by_about_the_change() {
        for equal in [false, true] {
            for how in 0..3 {
                for wanted in [20.1, 21.0, 24.0, 30.0, 16.0, 45.0, 60.0] {
                    let what = format!("equal {equal}, way {how}, {wanted}");
                    let (ed, was, [first, second, c1, c2]) = typed_in_a_slot(equal, how, wanted);
                    let r = drift_solver::radius_of(&ed.doc, first).unwrap();
                    assert!((r - wanted).abs() < 1e-6 * wanted, "{what}: radius {r}");
                    assert!(ed.analysis().conflicts.is_empty(), "{what}");
                    let change = (wanted - 20.0_f64).abs();
                    let moved = |p: EntityId| {
                        let w = was.iter().find(|(q, _)| *q == p).unwrap().1;
                        ed.doc.point(p).unwrap().distance(w)
                    };
                    assert!(moved(c1) < 1e-6, "{what}: the centre moved {}", moved(c1));
                    let most = was.iter().map(|(p, _)| moved(*p)).fold(0.0, f64::max);
                    if equal {
                        let r2 = drift_solver::radius_of(&ed.doc, second).unwrap();
                        assert!(
                            (r2 - wanted).abs() < 1e-6 * wanted,
                            "{what}: the other {r2}"
                        );
                        assert!(
                            (most - change).abs() < 1e-6,
                            "{what}: a point moved {most}, not the change"
                        );
                    } else {
                        let r2 = drift_solver::radius_of(&ed.doc, second).unwrap();
                        assert!(
                            (r2 - 20.0).abs() < 1e-6,
                            "{what}: the other end's radius {r2}"
                        );
                        assert!(
                            moved(c2) < 1e-6,
                            "{what}: the other centre moved {}",
                            moved(c2)
                        );
                        // (#763: a large size typed slid the round 2.97 times the change (60:
                        // 119 mm), under the four a small one is held to.)
                        let limit = if change > 20.0 { 1.5 } else { 4.0 };
                        assert!(
                            most <= limit * change,
                            "{what}: a point moved {most}, {} times the change",
                            most / change
                        );
                    }
                }
            }
        }
    }
}
