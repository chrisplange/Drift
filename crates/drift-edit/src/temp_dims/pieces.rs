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

    /// A row of dimensions along the face of a wall segment on the side of `at`, through
    /// every jamb, their labels in line with `at`; and, `overall` further out, one of its
    /// whole length. Each with its label's offset. Empty for a curved segment.
    pub fn wall_row(
        &self,
        wall: WallId,
        seg: u16,
        at: DVec2,
        overall: Option<f64>,
    ) -> Vec<(Constraint, DVec2)> {
        let Some((s, w)) = self.wall_seg(wall, seg).zip(self.doc.wall(wall)) else {
            return Vec::new();
        };
        let left = s.tangent(0.0).perp();
        let (l, r) = w.offsets();
        let off = left.dot(at - s.start());
        let (part, out, face) = if off >= (l + r) / 2.0 {
            (Part::Left, left, l)
        } else {
            (Part::Right, -left, -r)
        };
        let row = off * out.dot(left) - face;
        let dim = |a: Stop, b: Stop, out_by: f64| {
            let c = Constraint::Distance {
                a: a.1,
                b: b.1,
                value: b.0 - a.0,
            };
            let middle = (self.doc.point(a.1).ok()? + self.doc.point(b.1).ok()?) * 0.5;
            let anchor = crate::labels::dimension_anchor(&self.doc, &c)?;
            let offset = middle + out * out_by - anchor;
            Some((c, crate::labels::centred_offset(&self.doc, &c, offset)))
        };
        let stops = self.face_stops(wall, seg, part);
        let mut dims: Vec<_> = stops
            .windows(2)
            .filter_map(|p| dim(p[0], p[1], row))
            .collect();
        if let (Some(step), [first, _, .., last]) = (overall, &stops[..]) {
            dims.extend(dim(*first, *last, row + step.copysign(row)));
        }
        dims
    }

    /// Add a row of dimensions (from [`wall_row`](Self::wall_row)) as references, one undo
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
