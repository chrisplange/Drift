//! Walls read as split by their openings (#777): the pieces of a face between its corners,
//! jambs and the walls that meet it, the temporary dimension of one, and a row of dimensions
//! through them all. A wall's faces are drawn in these pieces already; the wall stays one.

use drift_core::{Constraint, DVec2, EntityId, FaceKey, OpeningId, Part, SegEnd, WallId};
use drift_geom::walls::Seg;

use super::ends::SAME;
use super::{TempDim, TempEnd, TempLine, TempMove};
use crate::build::BuildHit;
use crate::editor::{EditError, Editor};

/// A piece of a wall's face, as pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub wall: WallId,
    pub key: FaceKey,
    /// The end of it nearer the pointer: with an opening at each end, typing its length
    /// slides that one.
    pub near: SegEnd,
}

/// Where a stop along a face is (mm along its segment), and the corner there.
type Stop = (f64, EntityId);

/// Wall segments within this (the sine of the angle between them) run the same way, and a
/// row within it of level or upright is that: as loose as [`SAME`], for walls that are so
/// only as nearly as they were solved or brought in.
const PARALLEL: f64 = 1e-6;

/// Which rows of dimensions go along walls, besides the overall (which chains share).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallRows {
    /// Through every jamb, and all the rest.
    pub openings: bool,
    /// Through the walls' corners and the walls that meet them only.
    pub faces: bool,
}

impl Default for WallRows {
    fn default() -> Self {
        Self {
            openings: true,
            faces: false,
        }
    }
}

/// Rows of dimensions along walls ([`Editor::wall_rows`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WallRowSet {
    /// Every row's dimensions, row by row from the walls out, each with its label's offset.
    pub dims: Vec<(Constraint, DVec2)>,
    /// How many rows they are in.
    pub rows: usize,
    /// The segments asked for that are in none.
    pub left_out: LeftOut,
}

/// How many wall segments are in no row along the first of them, by why.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Curved.
    pub curved: usize,
    /// Not parallel to the first.
    pub across: usize,
    /// On a slant, with a face that is not in line with the first's.
    pub off_line: usize,
    /// Alongside a wall of the row, off its line: the other side of a room, say.
    pub beside: usize,
}

impl LeftOut {
    /// How many in all.
    pub fn total(&self) -> usize {
        self.curved + self.across + self.off_line + self.beside
    }

    /// What to tell the user: how many, and why. None with none left out.
    pub fn describe(&self) -> Option<String> {
        let why = [
            (self.curved, "curved"),
            (self.across, "not parallel to the first"),
            (self.off_line, "with a face out of line on a slanted row"),
            (self.beside, "alongside another, off its line"),
        ];
        let why: Vec<String> = (why.iter().filter(|(n, _)| *n > 0))
            .map(|(n, why)| format!("{n} {why}"))
            .collect();
        let segments = match self.total() {
            0 => return None,
            1 => "1 wall segment".to_owned(),
            n => format!("{n} wall segments"),
        };
        Some(format!("left out {segments}: {}", why.join(", ")))
    }
}

/// Why a wall segment has no stations along a row.
enum NoStations {
    /// It is no longer there.
    Gone,
    Curved,
    Across,
}

/// A stop of a row along walls.
#[derive(Clone, Copy, Debug)]
struct Station {
    /// Along the row, and out from the first wall's centreline start (mm).
    u: f64,
    v: f64,
    point: EntityId,
    /// The jamb of an opening, and nothing else.
    jamb: bool,
}

impl Editor {
    /// Whether a wall's segment has an opening in it.
    pub(super) fn has_openings(&self, wall: WallId, seg: u16) -> bool {
        self.doc
            .openings()
            .any(|(_, o)| (o.wall, o.seg) == (wall, seg))
    }

    /// The two ends of a piece of a straight segment's face, as the segment runs.
    fn piece_stops(&self, wall: WallId, key: FaceKey) -> Option<[Stop; 2]> {
        let s = self
            .wall_seg(wall, key.seg)
            .filter(|s| matches!(s, Seg::Line { .. }))?;
        let id = self.doc.wall(wall)?.made.curves.get(&key)?;
        let [a, b] = self.doc.get(*id)?.kind.ends()?;
        let stop = |p| Some((s.param(self.doc.point(p).ok()?), p));
        let (a, b) = (stop(a)?, stop(b)?);
        Some(if a.0 <= b.0 { [a, b] } else { [b, a] })
    }

    /// The piece of wall segment `(wall, seg)`'s faces nearest `p`, where the segment is
    /// straight and has openings.
    fn piece_near(&self, wall: WallId, seg: u16, p: DVec2) -> Option<Piece> {
        if !self.has_openings(wall, seg) {
            return None;
        }
        let made = self.doc.wall(wall)?.made.curves.iter();
        let (key, _) = made
            .filter(|(k, _)| k.seg == seg && matches!(k.part, Part::Left | Part::Right))
            .filter_map(|(k, id)| Some((*k, drift_geom::distance(&self.doc.shape(*id)?, p))))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let [lo, hi] = self.piece_stops(wall, key)?;
        let u = self.wall_seg(wall, seg)?.param(p);
        let near = if u - lo.0 <= hi.0 - u {
            SegEnd::Start
        } else {
            SegEnd::End
        };
        Some(Piece { wall, key, near })
    }

    /// Remember which piece of the wall segment just clicked the click at `p` was on.
    pub(crate) fn note_piece(&mut self, p: DVec2) {
        let piece = self.picked_seg().and_then(|(wall, seg)| {
            // (A Ctrl click that took another segment away wasn't on this one.)
            let curve = self.doc.shape(self.seg_curve(wall, seg)?)?;
            let reach = 2.0 * self.doc.wall(wall)?.thickness;
            (drift_geom::distance(&curve, p) <= reach)
                .then(|| self.piece_near(wall, seg, p))
                .flatten()
        });
        if let Some(pick) = self.seg_pick.last_mut() {
            pick.piece = piece;
        }
    }

    /// The temporary dimension of the piece of wall under the pointer at `p`, to read only.
    /// None in a segment with no openings, where a dimension shows it already, and in the
    /// segment of the piece or opening picked, but for the picked segment's other pieces.
    pub fn hovered_piece_dim(&self, p: DVec2) -> Option<TempDim> {
        if !self.doc.has_walls() {
            return None;
        }
        let hit = match self.hovered {
            Some(id) => self.build_at(id),
            None => self.hovered_fill.and(self.hovered_seg),
        };
        let BuildHit::Wall { wall, seg, .. } = hit? else {
            return None;
        };
        let piece = self.piece_near(wall, seg, p)?;
        if let Some(subject) = self.temp_dims_subject() {
            let same = subject
                .piece
                .is_some_and(|s| (s.wall, s.key) == (wall, piece.key));
            let beside = subject.opening.and_then(|o| self.doc.opening(o));
            if same || beside.is_some_and(|o| (o.wall, o.seg) == (wall, seg)) {
                return None;
            }
        }
        self.piece_dim(piece)
    }

    /// The temporary dimension of a piece's length: the distance of an opening it stops at
    /// from what is at its other end, along that face. None if it stops at no opening, or a
    /// dimension shows it.
    pub(super) fn piece_dim(&self, piece: Piece) -> Option<TempDim> {
        let Piece { wall, key, near } = piece;
        let [lo, hi] = self.piece_stops(wall, key)?;
        let length = hi.0 - lo.0;
        let along = Constraint::Distance {
            a: lo.1,
            b: hi.1,
            value: 0.0,
        };
        if length <= SAME || self.dimension_shown(&along) {
            return None;
        }
        let jamb = |u: f64, last: bool| -> Option<OpeningId> {
            let mut here = self
                .doc
                .openings()
                .filter(|(_, o)| (o.wall, o.seg) == (wall, key.seg));
            here.find_map(|(id, _)| {
                let (a, b) = self.opening_span(id)?;
                ((if last { b } else { a } - u).abs() <= SAME).then_some(id)
            })
        };
        // (An opening before the piece slides off from what is after it, and so on.)
        let (before, after) = (jamb(lo.0, true), jamb(hi.0, false));
        let (opening, other, toward, corner) = match (before, after, near) {
            (Some(o), None, _) => (o, None, SegEnd::End, hi),
            (Some(o), Some(n), SegEnd::Start) => (o, Some(n), SegEnd::End, hi),
            (Some(n), Some(o), SegEnd::End) => (o, Some(n), SegEnd::Start, lo),
            (None, Some(o), _) => (o, None, SegEnd::Start, lo),
            (None, None, _) => return None,
        };
        let met = self.wall_at((wall, key.seg), corner.0);
        let on_wall = |line| met.map(|(wall, seg, _)| TempEnd::Wall { wall, seg, line });
        let ends = match other {
            Some(opening) => [
                Some(TempEnd::Opening {
                    opening,
                    line: TempLine::Near,
                }),
                None,
                None,
            ],
            None => [
                on_wall(TempLine::Near),
                on_wall(TempLine::Far),
                Some(TempEnd::Entity(corner.1)),
            ],
        };
        ends.into_iter()
            .flatten()
            .map(|far| TempDim {
                constraint: along,
                moves: TempMove::Slide { opening, toward },
                reference: None,
                seg: None,
                own: TempEnd::Opening {
                    opening,
                    line: TempLine::Near,
                },
                far,
                face: Some(key.part),
            })
            .find(|t| {
                let reads = t.value(self);
                reads.is_some_and(|v| (v - length).abs() <= SAME * (1.0 + length))
            })
    }

    // ----- A row of dimensions ----------------------------------------------------------------

    /// Whether a wall's segment is straight: one a row of dimensions goes along.
    pub fn is_straight_seg(&self, wall: WallId, seg: u16) -> bool {
        let s = self.wall_seg(wall, seg);
        s.is_some_and(|s| matches!(s, Seg::Line { .. }))
    }

    /// The straight wall segment at `p`, inside it or within `tol` of it.
    pub fn wall_seg_at(&self, p: DVec2, tol: f64) -> Option<(WallId, u16)> {
        let mut best: Option<(f64, (WallId, u16))> = None;
        for (id, w) in self.doc.walls() {
            if !self.doc.layer(w.layer).is_none_or(|l| l.visible) {
                continue;
            }
            let (l, r) = w.offsets();
            for (_, seg) in self.wall_curves(id).iter().zip(0u16..) {
                let Some(s) = self
                    .wall_seg(id, seg)
                    .filter(|s| matches!(s, Seg::Line { .. }))
                else {
                    continue;
                };
                let u = s.param(p);
                let side = s.tangent(0.0).perp().dot(p - s.start());
                let along = u >= -tol - w.thickness && u <= s.length() + tol + w.thickness;
                if !along || side > l.max(r) + tol || side < l.min(r) - tol {
                    continue;
                }
                // (At a corner, the segment it is alongside.)
                let past = (-u).max(u - s.length()).max(0.0);
                let off = past + (side - (l + r) / 2.0).abs() * 1e-3;
                if best.is_none_or(|(d, _)| off < d) {
                    best = Some((off, (id, seg)));
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// Where a face of a wall segment stops, in order along it: its corners, the jambs of its
    /// openings, and the faces of the walls that meet it on that side.
    fn face_stops(&self, wall: WallId, seg: u16, part: Part) -> Vec<Stop> {
        let Some(w) = self.doc.wall(wall) else {
            return Vec::new();
        };
        let mut stops: Vec<Stop> = (w.made.curves.keys())
            .filter(|k| k.seg == seg && k.part == part)
            .filter_map(|k| self.piece_stops(wall, *k))
            .flatten()
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        stops.dedup_by(|a, b| (a.0 - b.0).abs() <= SAME);
        stops
    }

    /// Where the face of a straight wall segment on the side of `at` stops, along `dir` from
    /// `origin` and `out` from it; or why it has none.
    fn stations(
        &self,
        (wall, seg): (WallId, u16),
        at: DVec2,
        [origin, dir, out]: [DVec2; 3],
    ) -> Result<Vec<Station>, NoStations> {
        let s = self.wall_seg(wall, seg).ok_or(NoStations::Gone)?;
        if !matches!(s, Seg::Line { .. }) {
            return Err(NoStations::Curved);
        }
        let along = s.tangent(0.0);
        if along.perp_dot(dir).abs() > PARALLEL {
            return Err(NoStations::Across);
        }
        let (l, r) = self.doc.wall(wall).ok_or(NoStations::Gone)?.offsets();
        let off = along.perp().dot(at - s.start());
        let part = if off >= (l + r) / 2.0 {
            Part::Left
        } else {
            Part::Right
        };
        let jambs: Vec<f64> = (self.doc.openings())
            .filter(|(_, o)| (o.wall, o.seg) == (wall, seg))
            .filter_map(|(id, _)| self.opening_span(id))
            .flat_map(|(a, b)| [a, b])
            .collect();
        let stops = self.face_stops(wall, seg, part);
        let last = stops.len().saturating_sub(1);
        let station = |(k, (u, point)): (usize, &Stop)| {
            let p = self.doc.point(*point).ok()? - origin;
            // (The face's own ends are the wall's corners, whatever stops there.)
            let jamb = k != 0 && k != last && jambs.iter().any(|j| (j - u).abs() <= SAME);
            Some(Station {
                u: p.dot(dir),
                v: p.dot(out),
                point: *point,
                jamb,
            })
        };
        let stations: Option<Vec<Station>> = stops.iter().enumerate().map(station).collect();
        stations.ok_or(NoStations::Gone)
    }

    /// Rows of dimensions along the faces of straight wall segments on the side of `at`,
    /// measured along the first of them: through every jamb, then through the walls' corners
    /// and the walls that meet them only, then the `overall`, each `step` further out than
    /// the one before, the first in line with `at`. A row that would repeat the one before
    /// is left out, as is a segment that is curved or not parallel to the first. One whose
    /// face is not in line with the first's is in a horizontal or vertical row only, since
    /// only those measure between points that are not in line, and only where it goes on
    /// from the walls of the row: alongside one of them (across a room from it, say) it is
    /// another row's, and left out. [`WallRowSet::left_out`] counts each.
    pub fn wall_rows(
        &self,
        segs: &[(WallId, u16)],
        at: DVec2,
        which: WallRows,
        overall: bool,
        step: f64,
    ) -> WallRowSet {
        let mut set = WallRowSet::default();
        let straight = |&(wall, seg): &(WallId, u16)| {
            let s = self.wall_seg(wall, seg)?;
            matches!(s, Seg::Line { .. }).then_some((s, self.doc.wall(wall)?))
        };
        let Some((s, w)) = segs.iter().find_map(straight) else {
            set.left_out.curved = (segs.iter())
                .filter(|(wall, seg)| self.wall_seg(*wall, *seg).is_some())
                .count();
            return set;
        };
        let dir = s.tangent(0.0);
        let (l, r) = w.offsets();
        let off = dir.perp().dot(at - s.start());
        let (out, face) = if off >= (l + r) / 2.0 {
            (dir.perp(), l)
        } else {
            (-dir.perp(), -r)
        };
        let frame = [s.start(), dir, out];
        // Horizontal and vertical dimensions measure between points that are not in line.
        let level = dir.y.abs() <= PARALLEL;
        let upright = dir.x.abs() <= PARALLEL;
        let in_line = |a: f64, b: f64| (a - b).abs() <= SAME * (1.0 + a.abs().max(b.abs()));
        let mut stations: Vec<Station> = Vec::new();
        // How far along the row each wall in it reaches, and how thick it is.
        let mut spans: Vec<[f64; 3]> = Vec::new();
        for (k, at_seg) in segs.iter().enumerate() {
            // (Picked twice, a segment is still one.)
            if segs[..k].contains(at_seg) {
                continue;
            }
            let stops = match self.stations(*at_seg, at, frame) {
                Ok(stops) => stops,
                Err(NoStations::Gone) => continue,
                Err(NoStations::Curved) => {
                    set.left_out.curved += 1;
                    continue;
                }
                Err(NoStations::Across) => {
                    set.left_out.across += 1;
                    continue;
                }
            };
            let from = stops.iter().map(|s| s.u).fold(f64::INFINITY, f64::min);
            let to = stops.iter().map(|s| s.u).fold(f64::NEG_INFINITY, f64::max);
            let thick = (self.doc.wall(at_seg.0)).map_or(0.0, |w| {
                let (l, r) = w.offsets();
                (l - r).abs()
            });
            if !stops.iter().all(|s| in_line(s.v, face)) {
                if !(level || upright) {
                    set.left_out.off_line += 1;
                    continue;
                }
                // (Walls that go on from each other past a step lap by a thickness at most.)
                let laps = |[a, b, t]: &[f64; 3]| to.min(*b) - from.max(*a) > thick.max(*t) + SAME;
                if spans.iter().any(laps) {
                    set.left_out.beside += 1;
                    continue;
                }
            }
            spans.push([from, to, thick]);
            stations.extend(stops);
        }
        stations.sort_by(|a, b| a.u.total_cmp(&b.u));
        // (Two walls end to end share the station between them: a corner if either's is.)
        let mut stops: Vec<Station> = Vec::new();
        for s in stations {
            match stops.last_mut() {
                Some(last) if (s.u - last.u).abs() <= SAME => last.jamb &= s.jamb,
                _ => stops.push(s),
            }
        }
        let corners: Vec<Station> = stops.iter().filter(|s| !s.jamb).copied().collect();
        let ends: Vec<Station> = match &stops[..] {
            [first, .., last] => vec![*first, *last],
            _ => Vec::new(),
        };
        let rows = [
            (which.openings, &stops),
            (which.faces, &corners),
            (overall, &ends),
        ];
        let first = out.dot(at - s.start()) - face;
        let mut made: Vec<Vec<EntityId>> = Vec::new();
        for (_, row) in rows.into_iter().filter(|(on, row)| *on && row.len() >= 2) {
            let points: Vec<EntityId> = row.iter().map(|s| s.point).collect();
            if made.contains(&points) {
                continue;
            }
            let line = face + first + (made.len() as f64 * step).copysign(first);
            for pair in row.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let value = b.u - a.u;
                let (a, b, mid) = (a.point, b.point, (a.u + b.u) * 0.5);
                let c = if in_line(pair[0].v, pair[1].v) {
                    Constraint::Distance { a, b, value }
                } else if level {
                    Constraint::HorizontalDistance { a, b, value }
                } else {
                    Constraint::VerticalDistance { a, b, value }
                };
                let Some(anchor) = crate::labels::dimension_anchor(&self.doc, &c) else {
                    continue;
                };
                let offset = s.start() + dir * mid + out * line - anchor;
                let offset = crate::labels::centred_offset(&self.doc, &c, offset);
                set.dims.push((c, offset));
            }
            made.push(points);
        }
        set.rows = made.len();
        set
    }

    /// Add a row of dimensions (from [`wall_rows`](Self::wall_rows)) as references, one undo
    /// step: a wall's corners and jambs only measure.
    pub fn add_wall_row(
        &mut self,
        row: &[(Constraint, DVec2)],
    ) -> Result<Vec<drift_core::ConstraintId>, EditError> {
        self.doc.begin();
        let mut add = || -> Result<Vec<_>, drift_core::DocumentError> {
            let mut ids = Vec::new();
            for (c, offset) in row {
                let id = self.doc.add_constraint(*c)?;
                self.doc.set_driven(id, true)?;
                self.doc.set_placement(id, self.paper_offset(*offset))?;
                ids.push(id);
            }
            Ok(ids)
        };
        match add() {
            Ok(ids) => {
                self.commit("Dimension wall");
                Ok(ids)
            }
            Err(e) => {
                self.doc.rollback();
                self.sync();
                Err(EditError::Invalid(e.to_string()))
            }
        }
    }
}
