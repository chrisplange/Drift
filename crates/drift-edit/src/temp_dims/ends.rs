//! What a temporary dimension's two ends measure to where walls and openings are (#777): a
//! wall's near face, centreline or far face; an opening's near jamb, middle or far jamb.
//!
//! What typing a value moves is still a centreline (or an opening along one): these say
//! where the value is read. A wall's faces stay as far from its centreline as they are, so a
//! change typed between faces is the same change between centrelines.

use drift_core::{
    Constraint, CornerKey, DVec2, Dir, EndKey, EntityId, OpeningId, Part, SegEnd, Station,
    WallFace, WallId,
};
use drift_geom::walls::Seg;

use super::{TempDim, TempMove, parallel};
use crate::build::BuildHit;
use crate::editor::Editor;
use crate::offsets::Gap;

/// Closer than this (mm), two readings are the same.
pub(super) const SAME: f64 = 1e-6;

/// Which line of a wall or an opening an end is on, as seen from the dimension's other end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempLine {
    /// The wall's nearer face; the opening's nearer jamb. (A wall's own length: its shorter
    /// face, inside the corners.)
    Near,
    /// The centreline; the middle of the opening.
    Middle,
    /// The farther face or jamb. (A length: the longer face, outside the corners.)
    Far,
}

impl TempLine {
    fn next(self) -> Self {
        match self {
            TempLine::Near => TempLine::Middle,
            TempLine::Middle => TempLine::Far,
            TempLine::Far => TempLine::Near,
        }
    }
}

/// What an end of a temporary dimension is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TempEnd {
    /// The geometry its constraint names.
    Itself,
    /// An end of a wall segment's own length, on that line of it (both ends are).
    Length {
        wall: WallId,
        seg: u16,
        line: TempLine,
    },
    Wall {
        wall: WallId,
        seg: u16,
        line: TempLine,
    },
    Opening {
        opening: OpeningId,
        line: TempLine,
    },
    /// Where the faces an opening is in stop, that way along its segment, at no other wall.
    Stretch(SegEnd),
    /// Other geometry: a point, or a line standing for its middle.
    Entity(EntityId),
}

impl TempEnd {
    fn line(self) -> Option<TempLine> {
        match self {
            TempEnd::Length { line, .. }
            | TempEnd::Wall { line, .. }
            | TempEnd::Opening { line, .. } => Some(line),
            _ => None,
        }
    }

    fn on(mut self, to: TempLine) -> Self {
        if let TempEnd::Length { line, .. }
        | TempEnd::Wall { line, .. }
        | TempEnd::Opening { line, .. } = &mut self
        {
            *line = to;
        }
        self
    }
}

/// Where temporary dimensions measure walls from until an end is clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallEnds {
    /// Face to face: the clear distance.
    #[default]
    Faces,
    Centrelines,
}

/// Where temporary dimensions measure a picked opening from until an end is clicked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpeningEnds {
    #[default]
    Middle,
    Jambs,
}

/// Where temporary dimensions measure from, as Preferences has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TempDimPrefs {
    pub walls: WallEnds,
    pub openings: OpeningEnds,
}

impl TempDimPrefs {
    pub(super) fn wall(self) -> TempLine {
        match self.walls {
            WallEnds::Faces => TempLine::Near,
            WallEnds::Centrelines => TempLine::Middle,
        }
    }

    fn opening(self) -> TempLine {
        match self.openings {
            OpeningEnds::Middle => TempLine::Middle,
            OpeningEnds::Jambs => TempLine::Near,
        }
    }
}

/// A temporary dimension as it reads: its ends, its value, and which way its line stands off
/// them (nothing: it runs straight between them), in how many rows.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reading {
    pub own: DVec2,
    pub far: DVec2,
    pub value: f64,
    side: DVec2,
    rows: f64,
}

/// A face of a wall segment, end to end: how far along the segment each end is, and the
/// corner there.
#[derive(Clone, Copy, Debug)]
struct FaceSpan {
    lo: (f64, EntityId),
    hi: (f64, EntityId),
}

impl FaceSpan {
    fn length(&self) -> f64 {
        self.hi.0 - self.lo.0
    }
}

/// An opening on its segment, and the face its dimensions stand off: the one it doesn't
/// swing to, clear of a door's leaf.
struct OnSeg {
    wall: WallId,
    seg: u16,
    line: Seg,
    span: (f64, f64),
    part: Part,
    offset: f64,
}

impl OnSeg {
    /// The point `u` along the segment, on that face.
    fn at(&self, u: f64) -> DVec2 {
        self.line.at(u) + self.line.tangent(u).perp() * self.offset
    }

    /// Off the wall, at `u`.
    fn away(&self, u: f64) -> DVec2 {
        let left = self.line.tangent(u).perp();
        if self.part == Part::Left { left } else { -left }
    }
}

/// Along a segment, the jamb of `span` nearest its end `toward`, its middle or its other jamb.
fn along(span: (f64, f64), toward: SegEnd, line: TempLine) -> f64 {
    match (line, toward) {
        (TempLine::Middle, _) => (span.0 + span.1) / 2.0,
        (TempLine::Near, SegEnd::Start) | (TempLine::Far, SegEnd::End) => span.0,
        (TempLine::Near, SegEnd::End) | (TempLine::Far, SegEnd::Start) => span.1,
    }
}

fn opposite(end: SegEnd) -> SegEnd {
    match end {
        SegEnd::Start => SegEnd::End,
        SegEnd::End => SegEnd::Start,
    }
}

impl TempDim {
    /// What it reads now.
    pub fn value(&self, ed: &Editor) -> Option<f64> {
        match ed.temp_reading(self) {
            Some(r) => Some(r.value),
            None if self.on_opening().is_some() => None,
            None => drift_solver::measure(&ed.doc, &self.constraint),
        }
    }

    /// The opening it is of.
    pub fn on_opening(&self) -> Option<OpeningId> {
        match self.moves {
            TempMove::Slide { opening, .. } | TempMove::Width { opening } => Some(opening),
            _ => None,
        }
    }

    /// It drawn between the points it measures, its line `out` off the wall, where those
    /// aren't what its constraint names.
    pub fn gap(&self, ed: &Editor, out: f64) -> Option<Gap> {
        let r = ed.temp_reading(self)?;
        // (An opening's width sits off its middle, where the distances' extension line runs.)
        let along = match self.moves {
            TempMove::Width { .. } => 0.25,
            _ => 0.5,
        };
        Some(Gap {
            from: r.own,
            to: r.far,
            value: r.value,
            label: r.own.lerp(r.far, along) + r.side * (out * r.rows),
        })
    }

    /// Where the grip at one of its ends is (`own`: the picked geometry's; else the far
    /// one's), if clicking or dragging it does something.
    pub fn grip(&self, ed: &Editor, own: bool) -> Option<DVec2> {
        let at = match (ed.temp_reading(self), self.own) {
            (Some(r), _) => Some(if own { r.own } else { r.far }),
            (None, TempEnd::Length { wall, seg, .. }) => {
                let s = ed.wall_seg(wall, seg)?;
                Some(if own { s.start() } else { s.end() })
            }
            (None, _) => (!own).then(|| self.reference_point(ed)).flatten(),
        };
        at.filter(|_| ed.cycled(self, own).is_some() || (!own && self.can_retarget()))
    }

    /// Whether its far end can be dragged onto other geometry.
    pub fn can_retarget(&self) -> bool {
        matches!(self.moves, TempMove::Shift { .. } | TempMove::Slide { .. })
    }
}

impl Editor {
    /// What a temporary dimension of a wall or an opening reads. None for others, whose
    /// constraint says it, and where what it measures to is gone.
    pub(super) fn temp_reading(&self, t: &TempDim) -> Option<Reading> {
        match (t.moves, t.own) {
            (TempMove::Shift { curve, .. }, TempEnd::Wall { .. }) => self.shift_reading(t, curve),
            (TempMove::End { .. }, TempEnd::Length { wall, seg, line }) => {
                let (face, side) = self.length_face(wall, seg, line)?;
                Some(Reading {
                    own: self.doc.point(face.lo.1).ok()?,
                    far: self.doc.point(face.hi.1).ok()?,
                    value: face.length(),
                    side,
                    // Past the row its pieces between openings show in.
                    rows: if self.has_openings(wall, seg) {
                        2.0
                    } else {
                        1.0
                    },
                })
            }
            (TempMove::Width { opening }, _) => {
                let o = self.on_seg(opening)?;
                Some(Reading {
                    own: o.at(o.span.0),
                    far: o.at(o.span.1),
                    value: o.span.1 - o.span.0,
                    side: o.away((o.span.0 + o.span.1) / 2.0),
                    rows: 1.0,
                })
            }
            (TempMove::Slide { opening, toward }, TempEnd::Opening { line, .. }) => {
                let o = self.on_face(opening, t.face)?;
                let own = along(o.span, toward, line);
                let far = self.far_along(opening, &o, toward, t.far)?;
                Some(Reading {
                    own: o.at(own),
                    far: o.at(far),
                    value: match toward {
                        SegEnd::Start => own - far,
                        SegEnd::End => far - own,
                    },
                    side: o.away((own + far) / 2.0),
                    // Past the width's row.
                    rows: if t.face.is_some() { 1.0 } else { 2.0 },
                })
            }
            _ => None,
        }
    }

    /// The distance between a picked wall segment and what is beside it.
    fn shift_reading(&self, t: &TempDim, curve: EntityId) -> Option<Reading> {
        let (_, _, pa, pb) = self.line_ends(curve)?;
        let len = pa.distance(pb);
        let u = (pb - pa).try_normalize()?;
        let q = self.doc.ref_point(t.reference?)?;
        let s = (q - pa).dot(u.perp());
        let toward = u.perp() * s.signum();
        let at = pa + u * (q - pa).dot(u).clamp(0.0, len);
        let own = self.reach(t.own, toward)?;
        let far = self.reach(t.far, -toward)?;
        Some(Reading {
            own: at + toward * own,
            far: at + toward * (s.abs() - far),
            value: s.abs() - own - far,
            side: DVec2::ZERO,
            rows: 0.0,
        })
    }

    /// How far toward `dir` the line an end is on lies from its wall's centreline.
    fn reach(&self, end: TempEnd, dir: DVec2) -> Option<f64> {
        let TempEnd::Wall { wall, seg, line } = end else {
            return Some(0.0);
        };
        if line == TempLine::Middle {
            return Some(0.0);
        }
        let n = self.wall_seg(wall, seg)?.tangent(0.0).perp().dot(dir);
        let (l, r) = self.doc.wall(wall)?.offsets();
        let (l, r) = (l * n, r * n);
        Some(if line == TempLine::Near {
            l.max(r)
        } else {
            l.min(r)
        })
    }

    /// The faces a wall's temporary dimensions of its distance to `other` run between, as
    /// Preferences has it. Where the walls touch or overlap, the centrelines.
    pub(super) fn between_walls(&self, t: TempDim, own: (WallId, u16), other: EntityId) -> TempDim {
        let end = |(wall, seg): (WallId, u16), line| TempEnd::Wall { wall, seg, line };
        let far = match self.build_at(other) {
            Some(hit @ BuildHit::Wall { wall, seg, .. }) if hit.centre().is_some() => {
                Some((wall, seg))
            }
            _ => None,
        };
        let on = |line| TempDim {
            own: end(own, line),
            far: far.map_or(TempEnd::Itself, |f| end(f, line)),
            ..t
        };
        let wanted = on(self.prefs.temp_dims.wall());
        match self.temp_reading(&wanted) {
            Some(r) if r.value > SAME => wanted,
            _ => on(TempLine::Middle),
        }
    }

    /// Which line of the wall `target` is part of a distance dragged onto it measures to,
    /// and that wall's centreline: `toward` is the way back to the picked wall.
    pub(super) fn wall_dropped_on(
        &self,
        target: EntityId,
        toward: impl Fn(EntityId) -> Option<DVec2>,
    ) -> Option<(EntityId, TempEnd)> {
        let hit = self.build_at(target)?;
        let BuildHit::Wall { wall, seg, .. } = hit else {
            return None;
        };
        let curve = self.seg_curve(wall, seg)?;
        let line = if target == curve {
            TempLine::Middle
        } else if hit.is_face() {
            self.line_of_face(wall, seg, target, toward(curve)?)?
        } else {
            return None;
        };
        Some((curve, TempEnd::Wall { wall, seg, line }))
    }

    /// Whether a face piece is its wall's nearer or farther face from the way `toward`.
    fn line_of_face(
        &self,
        wall: WallId,
        seg: u16,
        face: EntityId,
        toward: DVec2,
    ) -> Option<TempLine> {
        let mut made = self.doc.wall(wall)?.made.curves.iter();
        let part = made.find(|(_, id)| **id == face)?.0.part;
        Some(if part == self.part_toward(wall, seg, toward)? {
            TempLine::Near
        } else {
            TempLine::Far
        })
    }

    /// The face of a wall segment on the side `toward`.
    fn part_toward(&self, wall: WallId, seg: u16, toward: DVec2) -> Option<Part> {
        let left = self.wall_seg(wall, seg)?.tangent(0.0).perp();
        Some(if left.dot(toward) >= 0.0 {
            Part::Left
        } else {
            Part::Right
        })
    }

    /// The geometry of the line an end is on, to hold a dimension: a wall's centreline, or
    /// the piece nearest `at` of the face toward `toward` (or away from it).
    fn end_entity(&self, end: TempEnd, toward: DVec2, at: DVec2) -> Option<EntityId> {
        match end {
            TempEnd::Entity(id) => Some(id),
            TempEnd::Wall { wall, seg, line } => {
                let part = match line {
                    TempLine::Middle => return self.seg_curve(wall, seg),
                    TempLine::Near => self.part_toward(wall, seg, toward)?,
                    TempLine::Far => self.part_toward(wall, seg, -toward)?,
                };
                self.face_piece(wall, seg, part, at)
            }
            _ => None,
        }
    }

    /// The piece nearest `at` of a wall segment's face.
    fn face_piece(&self, wall: WallId, seg: u16, part: Part, at: DVec2) -> Option<EntityId> {
        let made = &self.doc.wall(wall)?.made.curves;
        made.iter()
            .filter(|(k, _)| k.seg == seg && k.part == part)
            .filter_map(|(_, id)| Some((*id, drift_geom::distance(&self.doc.shape(*id)?, at))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    // ----- A wall's length --------------------------------------------------------------------

    /// A straight wall segment's two faces, corner to corner: left, then right.
    fn face_spans(&self, wall: WallId, seg: u16) -> Option<[FaceSpan; 2]> {
        let s = self
            .wall_seg(wall, seg)
            .filter(|s| matches!(s, Seg::Line { .. }))?;
        let made = &self.doc.wall(wall)?.made.curves;
        let span = |part: Part| {
            let ends: Vec<(f64, EntityId)> = made
                .iter()
                .filter(|(k, _)| k.seg == seg && k.part == part)
                .filter_map(|(_, id)| self.doc.get(*id)?.kind.ends())
                .flatten()
                .filter_map(|p| Some((s.param(self.doc.point(p).ok()?), p)))
                .collect();
            let by = |a: &&(f64, EntityId), b: &&(f64, EntityId)| a.0.total_cmp(&b.0);
            Some(FaceSpan {
                lo: *ends.iter().min_by(by)?,
                hi: *ends.iter().max_by(by)?,
            })
        };
        Some([span(Part::Left)?, span(Part::Right)?])
    }

    /// The face a wall segment's length is measured along, and which way is off it. None for
    /// its centreline.
    fn length_face(&self, wall: WallId, seg: u16, line: TempLine) -> Option<(FaceSpan, DVec2)> {
        if line == TempLine::Middle {
            return None;
        }
        let [left, right] = self.face_spans(wall, seg)?;
        let right_inside = right.length() < left.length() - SAME;
        let n = self.wall_seg(wall, seg)?.tangent(0.0).perp();
        Some(if right_inside == (line == TempLine::Near) {
            (right, -n)
        } else {
            (left, n)
        })
    }

    /// The face a segment's thickness shows beside: the longer one, as its length shows
    /// inside its corners. None where they are as long.
    pub(super) fn outer_face(&self, wall: WallId, seg: u16) -> Option<Part> {
        let [left, right] = self.face_spans(wall, seg)?;
        ((left.length() - right.length()).abs() > SAME).then_some(
            if left.length() > right.length() {
                Part::Left
            } else {
                Part::Right
            },
        )
    }

    /// A wall's length along a face, as a dimension that can hold it: between the faces of
    /// the walls it runs between, square to it (a free end: its centreline's end). Else
    /// between the face's corners, which can only measure.
    fn kept_length(&self, wall: WallId, seg: u16, line: TempLine) -> Option<Constraint> {
        let (face, _) = self.length_face(wall, seg, line)?;
        let s = self.wall_seg(wall, seg)?;
        let (a, b, pa, pb) = self.line_ends(self.seg_curve(wall, seg)?)?;
        let corners = Constraint::Distance {
            a: face.lo.1,
            b: face.hi.1,
            value: 0.0,
        };
        // (What holds an end, and whether it is a wall's face.)
        let hold = |(u, corner): (f64, EntityId)| -> Option<(EntityId, bool)> {
            if let Some((w, k, part)) = self.wall_at((wall, seg), u) {
                let square = parallel(self.wall_seg(w, k)?.tangent(0.0), s.tangent(0.0).perp());
                let at = self.doc.point(corner).ok()?;
                return Some((self.face_piece(w, k, part, at).filter(|_| square)?, true));
            }
            [(a, pa), (b, pb)]
                .into_iter()
                .find(|(_, p)| (s.param(*p) - u).abs() <= SAME)
                .map(|(id, _)| (id, false))
        };
        Some(match (hold(face.lo), hold(face.hi)) {
            (Some((point, _)), Some((line, true))) | (Some((line, true)), Some((point, false))) => {
                Constraint::PointLineDistance {
                    point,
                    line,
                    value: 0.0,
                }
            }
            (Some((a, false)), Some((b, false))) => Constraint::Distance { a, b, value: 0.0 },
            _ => corners,
        })
    }

    // ----- Along a wall -----------------------------------------------------------------------

    /// An opening on its segment.
    fn on_seg(&self, o: OpeningId) -> Option<OnSeg> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        let (part, offset) = match op.facing {
            WallFace::Left => (Part::Right, host.offsets.1),
            WallFace::Right => (Part::Left, host.offsets.0),
        };
        Some(OnSeg {
            wall: op.wall,
            seg: op.seg,
            line: host.seg,
            span: op.span_on(host.seg.length()),
            part,
            offset,
        })
    }

    /// An opening on its segment, along face `part` of it if one is given.
    fn on_face(&self, o: OpeningId, part: Option<Part>) -> Option<OnSeg> {
        let on = self.on_seg(o)?;
        let Some(part) = part else {
            return Some(on);
        };
        let (left, right) = self.doc.wall(on.wall)?.offsets();
        let offset = if part == Part::Left { left } else { right };
        Some(OnSeg { part, offset, ..on })
    }

    /// How far along a straight wall segment another wall's lines cross it, as met coming
    /// from the segment's other end to its end `toward`: near face, centreline, far face.
    fn crossing(
        &self,
        host: (WallId, u16),
        other: (WallId, u16),
        toward: SegEnd,
    ) -> Option<[f64; 3]> {
        let faces = self.crossing_faces(host, other)?;
        // (Askew, a face meets the segment's two faces at two places: the first met.)
        let first = |[a, b]: [f64; 2]| match toward {
            SegEnd::Start => a.max(b),
            SegEnd::End => a.min(b),
        };
        let (l, r) = (first(faces[0]), first(faces[1]));
        let near = first([l, r]);
        Some([near, faces[2][0], l + r - near])
    }

    /// Where another wall's left face, right face and centreline cross a straight wall
    /// segment's own left and right faces (the centreline: its centreline, twice).
    fn crossing_faces(&self, host: (WallId, u16), other: (WallId, u16)) -> Option<[[f64; 2]; 3]> {
        let straight = |(w, k)| {
            self.wall_seg(w, k)
                .filter(|s| matches!(s, Seg::Line { .. }))
        };
        let (s, x) = (straight(host)?, straight(other)?);
        let (t, n) = (s.tangent(0.0), x.tangent(0.0).perp());
        let across = t.dot(n);
        if across.abs() < 1e-3 {
            return None;
        }
        let (hl, hr) = self.doc.wall(host.0)?.offsets();
        let (ol, or) = self.doc.wall(other.0)?.offsets();
        let at = |o: f64, g: f64| (x.start() + n * o - s.start() - t.perp() * g).dot(n) / across;
        Some([
            [at(ol, hl), at(ol, hr)],
            [at(or, hl), at(or, hr)],
            [at(0.0, 0.0); 2],
        ])
    }

    /// The wall that a face of a segment stops at `u` along it, and which of its faces does.
    pub(super) fn wall_at(&self, host: (WallId, u16), u: f64) -> Option<(WallId, u16, Part)> {
        let s = self.wall_seg(host.0, host.1)?;
        let thick = self.doc.wall(host.0)?.thickness;
        self.doc.walls().find_map(|(w, wall)| {
            let segs = self.doc.path(wall.centre)?.curves.len();
            let reach = thick + wall.thickness;
            (0..segs as u16).find_map(|k| {
                if (w, k) == host {
                    return None;
                }
                let [l, r, c] = self.crossing_faces(host, (w, k))?;
                // It has to get there, not just point there.
                let x = self.wall_seg(w, k)?;
                let along = x.param(s.at(c[0]));
                if !(-reach..=x.length() + reach).contains(&along) {
                    return None;
                }
                let meets = |f: [f64; 2]| f.iter().any(|v| (v - u).abs() <= SAME);
                if meets(l) {
                    Some((w, k, Part::Left))
                } else if meets(r) {
                    Some((w, k, Part::Right))
                } else {
                    None
                }
            })
        })
    }

    /// How far along an opening's segment the far end of its distance `toward` is.
    fn far_along(
        &self,
        opening: OpeningId,
        o: &OnSeg,
        toward: SegEnd,
        far: TempEnd,
    ) -> Option<f64> {
        match far {
            TempEnd::Opening { opening: n, line } => {
                let other = self.doc.opening(n)?;
                ((other.wall, other.seg) == (o.wall, o.seg))
                    .then(|| Some(along(self.opening_span(n)?, opposite(toward), line)))?
            }
            TempEnd::Wall { wall, seg, line } => {
                let [near, middle, far] = self.crossing((o.wall, o.seg), (wall, seg), toward)?;
                Some(match line {
                    TempLine::Near => near,
                    TempLine::Middle => middle,
                    TempLine::Far => far,
                })
            }
            TempEnd::Stretch(end) => {
                let (lo, hi, _) = self.opening_offsets(opening)?;
                Some(if end == SegEnd::Start { lo } else { hi })
            }
            TempEnd::Entity(id) => Some(o.line.param(self.doc.ref_point(id)?)),
            TempEnd::Itself | TempEnd::Length { .. } => None,
        }
    }

    /// A picked opening's temporary dimensions: its width, and how far it is each way along
    /// its wall from the next opening, wall or end of the wall.
    pub(super) fn opening_temp_dims(&self, opening: OpeningId) -> Vec<TempDim> {
        // (What it measures has no entities of its own: only its value counts.)
        let stand_in = Constraint::Distance {
            a: EntityId(0),
            b: EntityId(0),
            value: 0.0,
        };
        let of = |moves, own, far| TempDim {
            constraint: stand_in,
            moves,
            reference: None,
            seg: None,
            own,
            far,
            face: None,
        };
        let mut out = vec![of(
            TempMove::Width { opening },
            TempEnd::Itself,
            TempEnd::Itself,
        )];
        let (Some(o), Some((lo, hi, _))) = (self.on_seg(opening), self.opening_offsets(opening))
        else {
            return out;
        };
        for toward in [SegEnd::Start, SegEnd::End] {
            // The nearest opening that way, before the corner.
            let beside = self
                .doc
                .openings()
                .filter(|(id, x)| *id != opening && (x.wall, x.seg) == (o.wall, o.seg))
                .filter_map(|(id, _)| Some((id, self.opening_span(id)?)))
                .filter_map(|(id, (a, b))| match toward {
                    SegEnd::Start => (a >= lo - SAME && b <= o.span.0 + SAME).then_some((id, -b)),
                    SegEnd::End => (b <= hi + SAME && a >= o.span.1 - SAME).then_some((id, a)),
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let far = if let Some((n, _)) = beside {
                TempEnd::Opening {
                    opening: n,
                    line: TempLine::Near,
                }
            } else {
                let u = if toward == SegEnd::Start { lo } else { hi };
                match self.wall_at((o.wall, o.seg), u) {
                    Some((wall, seg, _)) => TempEnd::Wall {
                        wall,
                        seg,
                        line: self.prefs.temp_dims.wall(),
                    },
                    None => TempEnd::Stretch(toward),
                }
            };
            let t = of(
                TempMove::Slide { opening, toward },
                TempEnd::Opening {
                    opening,
                    line: self.prefs.temp_dims.opening(),
                },
                far,
            );
            if self.temp_reading(&t).is_some_and(|r| r.value > SAME) {
                out.push(t);
            }
        }
        out
    }

    /// An opening's distance dragged onto `target`: another opening in the segment, a wall
    /// across it, or a point (a line parallel to its jambs, else its middle).
    pub(super) fn retarget_opening_dim(&self, t: &TempDim, target: EntityId) -> Option<TempDim> {
        let TempMove::Slide { opening, .. } = t.moves else {
            return None;
        };
        let o = self.on_seg(opening)?;
        let middle = (o.span.0 + o.span.1) / 2.0;
        let way = |u: f64| {
            if u < middle {
                SegEnd::Start
            } else {
                SegEnd::End
            }
        };
        let (toward, far) = match self.build_at(target) {
            Some(BuildHit::Opening { opening: n, .. }) if n != opening => {
                let (a, b) = self.opening_span(n)?;
                let far = TempEnd::Opening {
                    opening: n,
                    line: TempLine::Near,
                };
                (way((a + b) / 2.0), far)
            }
            // Its own symbol and jambs, and its segment's own faces and corners.
            Some(BuildHit::Opening { .. }) => return None,
            Some(BuildHit::Wall { wall, seg, .. }) if (wall, seg) == (o.wall, o.seg) => {
                return None;
            }
            Some(BuildHit::Wall { wall, seg, .. }) => {
                let [.., c] = self.crossing_faces((o.wall, o.seg), (wall, seg))?;
                let toward = way(c[0]);
                let back = match toward {
                    SegEnd::Start => o.line.tangent(c[0]),
                    SegEnd::End => -o.line.tangent(c[0]),
                };
                (toward, self.wall_dropped_on(target, |_| Some(back))?.1)
            }
            None => {
                let u = o.line.param(self.doc.ref_point(target)?);
                (way(u), TempEnd::Entity(target))
            }
        };
        let moved = TempDim {
            moves: TempMove::Slide { opening, toward },
            far,
            ..*t
        };
        (self.temp_reading(&moved)?.value > SAME).then_some(moved)
    }

    /// The corners of an opening's two jambs on a face of its wall.
    fn jamb_corners(&self, o: OpeningId, part: Part) -> Option<[EntityId; 2]> {
        let op = self.doc.opening(o)?;
        let left = part == Part::Left;
        // (At its first jamb the wall leaves back along the segment, at its second forward.)
        let corner = |n: u8, dir: Dir, ccw: bool| {
            let end = EndKey {
                wall: op.wall,
                seg: op.seg,
                at: Station::Jamb(o, n),
                dir,
            };
            let made = &self.doc.wall(op.wall)?.made.points;
            made.get(&CornerKey::Own(end, ccw)).copied()
        };
        Some([corner(0, Dir::Back, !left)?, corner(1, Dir::Fwd, left)?])
    }

    /// The corner a wall segment's face has `u` along it.
    fn corner_at(&self, o: &OnSeg, u: f64) -> Option<EntityId> {
        let made = &self.doc.wall(o.wall)?.made.curves;
        made.iter()
            .filter(|(k, _)| k.seg == o.seg && k.part == o.part)
            .filter_map(|(_, id)| self.doc.get(*id)?.kind.ends())
            .flatten()
            .find(|p| {
                let at = self.doc.point(*p);
                at.is_ok_and(|at| (o.line.param(at) - u).abs() <= SAME)
            })
    }

    /// An opening's temporary dimension on the drawing's geometry. None from or to the middle
    /// of an opening, where there is none.
    fn kept_opening(&self, t: &TempDim, r: &Reading) -> Option<Constraint> {
        let o = self.on_face(t.on_opening()?, t.face)?;
        let [j0, j1] = self.jamb_corners(t.on_opening()?, o.part)?;
        let between = |a, b| Constraint::Distance { a, b, value: 0.0 };
        let (TempMove::Slide { toward, .. }, TempEnd::Opening { line, .. }) = (t.moves, t.own)
        else {
            return Some(between(j0, j1));
        };
        let jamb = |line, toward, [j0, j1]: [EntityId; 2]| match (line, toward) {
            (TempLine::Middle, _) => None,
            (TempLine::Near, SegEnd::Start) | (TempLine::Far, SegEnd::End) => Some(j0),
            _ => Some(j1),
        };
        let own = jamb(line, toward, [j0, j1])?;
        Some(match t.far {
            TempEnd::Opening { opening, line } => between(
                own,
                jamb(line, opposite(toward), self.jamb_corners(opening, o.part)?)?,
            ),
            TempEnd::Stretch(_) => between(own, self.corner_at(&o, o.line.param(r.far))?),
            TempEnd::Wall { .. } => Constraint::PointLineDistance {
                point: own,
                line: self.end_entity(t.far, r.own - r.far, r.far)?,
                value: 0.0,
            },
            TempEnd::Entity(id) if self.doc.get(id)?.kind.is_point() => between(own, id),
            TempEnd::Entity(id) => Constraint::PointLineDistance {
                point: own,
                line: id,
                value: 0.0,
            },
            TempEnd::Itself | TempEnd::Length { .. } => return None,
        })
    }

    // ----- Both -------------------------------------------------------------------------------

    /// The real dimension a temporary one becomes, reading the same. None where the drawing
    /// has no geometry that would.
    pub(super) fn kept(&self, t: &TempDim) -> Option<Constraint> {
        let Some(r) = self.temp_reading(t) else {
            return t.measured(self);
        };
        let c = match (t.moves, t.own) {
            (_, TempEnd::Length { wall, seg, line }) => self.kept_length(wall, seg, line)?,
            (TempMove::Shift { curve, .. }, TempEnd::Wall { .. }) => {
                let toward = r.far - r.own;
                let far = match t.far {
                    TempEnd::Wall { line, .. } if line != TempLine::Middle => {
                        self.end_entity(t.far, -toward, r.far)?
                    }
                    _ => t.reference?,
                };
                let own = self.end_entity(t.own, toward, r.own).unwrap_or(curve);
                Constraint::PointLineDistance {
                    point: far,
                    line: own,
                    value: 0.0,
                }
            }
            _ => self.kept_opening(t, &r)?,
        };
        let measured = drift_solver::measure(&self.doc, &c)?;
        ((measured - r.value).abs() <= SAME * (1.0 + r.value)).then(|| c.with_value(measured))
    }

    /// The temporary dimension with one end on its next line, if it has another that reads
    /// differently.
    fn cycled(&self, t: &TempDim, own: bool) -> Option<TempDim> {
        let was = t.value(self)?;
        let mut line = if own { t.own } else { t.far }.line()?;
        for _ in 0..2 {
            line = line.next();
            let mut next = *t;
            // (Both ends of a length are on the same line.)
            let both = matches!(t.own, TempEnd::Length { .. });
            if own || both {
                next.own = t.own.on(line);
            }
            if !own || both {
                next.far = t.far.on(line);
            }
            let reads = next.value(self);
            if reads.is_some_and(|v| v > SAME && (v - was).abs() > SAME) {
                return Some(next);
            }
        }
        None
    }

    /// Step an end of temporary dimension `index` of `dims` to its next line: a wall's near
    /// face, centreline, far face; an opening's near jamb, middle, far jamb. A picked
    /// opening's two distances step their own ends together. False if there is none.
    pub fn cycle_temp_end(&self, dims: &mut [TempDim], index: usize, own: bool) -> bool {
        let Some(next) = dims.get(index).and_then(|t| self.cycled(t, own)) else {
            return false;
        };
        if let (true, TempEnd::Opening { opening, line }) = (own, next.own) {
            for t in dims.iter_mut() {
                if matches!(t.own, TempEnd::Opening { opening: o, .. } if o == opening) {
                    t.own = t.own.on(line);
                }
            }
        }
        dims[index] = next;
        true
    }
}
