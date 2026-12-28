//! How smoothly curves carry on into each other where they meet: read off the geometry for
//! the canvas and the Inspector ([`Joint`]), and made even once
//! ([`Editor::even_curvature`]).
//!
//! - **G0**: they meet, at a corner.
//! - **G1**: they share a direction, and the curvature jumps (a line into an arc).
//! - **G2**: they share a curvature too: the combs meet at one height.
//! - **G3**: the curvature changes at the same rate as well: the combs meet with no corner.
//!
//! A cubic Bézier `P, B, B2, …` leaves `P` with the curvature `2/3 · d / b²`, `b` the length
//! of its handle and `d` how far its next control point stands off the tangent. So two pen
//! curves in line at `P` are G2 where `dA / a² = dB / b²`, and as neither `d` depends on the
//! handles' lengths, those lengths can be worked out outright.

use std::collections::{BTreeSet, HashSet};

use drift_core::{Constraint, DVec2, EntityId, EntityKind, LineKind, Shape};

use crate::align::Aligned;
use crate::combs::{Measured, at, curvature, settled, third};
use crate::curves::MAX_COMBED_CURVES;
use crate::editor::Editor;

// What a joint is read as. These are for show, not the solver's bar.

/// Curves turning less than this between them (radians; 0.05°) share a direction.
const IN_LINE: f64 = 0.05 * std::f64::consts::PI / 180.0;
/// Curvatures within this share of the larger are one.
const SAME_BEND: f64 = 0.01;
/// And their rates of change, over the shorter curve's length, within this.
const SAME_RATE: f64 = 0.02;
/// A curvature times the shorter curve's length under this is straight.
const FLAT: f64 = 1e-6;

/// How smoothly two curves carry on into each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Continuity {
    /// A corner.
    G0,
    /// One direction.
    G1,
    /// One direction and one curvature.
    G2,
    /// One direction, one curvature, and one rate of change of it.
    G3,
}

impl Continuity {
    pub fn label(self) -> &'static str {
        match self {
            Continuity::G0 => "G0",
            Continuity::G1 => "G1",
            Continuity::G2 => "G2",
            Continuity::G3 => "G3",
        }
    }
}

/// An end of a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveEnd {
    pub curve: EntityId,
    /// Its last point, not its first.
    pub last: bool,
}

/// Two curves' ends that meet, at one point or at points joined by Coincident: which, not
/// where. It depends only on the drawing's make-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meeting {
    pub ends: [CurveEnd; 2],
}

/// Where two curves meet, as they lie now, read from the first into the second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub at: DVec2,
    /// The way to the inside of the bend, clear of the combs (a unit vector).
    pub inside: DVec2,
    pub grade: Continuity,
    /// The two curvatures (1 / radius, positive turning left; infinite at a handle of no
    /// length).
    pub bends: [f64; 2],
    /// How far the direction turns there (radians).
    pub turn: f64,
}

/// A curve at one of its ends, seen going out from it.
struct Leaving {
    at: DVec2,
    /// The direction out (a unit vector).
    out: DVec2,
    /// The curvature going out; none where the curve has no limit to one.
    bend: Option<f64>,
    /// Its rate of change by length.
    rate: f64,
    length: f64,
}

fn leaving(shape: Shape, last: bool) -> Option<Leaving> {
    if let Shape::Line { a, b } = shape {
        let (from, to) = if last { (b, a) } else { (a, b) };
        return Some(Leaving {
            at: from,
            out: (to - from).try_normalize()?,
            bend: Some(0.0),
            rate: 0.0,
            length: from.distance(to),
        });
    }
    let shape = settled(shape);
    let length = Measured::new(shape).length();
    let t = if last { 1.0 } else { 0.0 };
    let [p, d1, d2] = at(&shape, t);
    let (out, bend, rate) = if d1.length() > 1e-9 * length {
        let speed2 = d1.length_squared();
        let turning = d1.perp_dot(third(&shape, t)) * speed2 - 3.0 * d1.perp_dot(d2) * d1.dot(d2);
        (
            d1,
            Some(curvature(d1, d2)),
            turning / (speed2 * speed2 * speed2),
        )
    } else {
        // A handle of no length: the curve starts towards its next control point, bending
        // without limit unless it is straight.
        let Shape::Bezier { p: c } = shape else {
            return None;
        };
        let to = c[drift_core::shape::bezier_end_handle(&c, last)] - p;
        let far = c[if last { 0 } else { 3 }] - p;
        let straight = to.perp_dot(far).abs() <= 1e-9 * to.length() * far.length();
        let d = if last { -to } else { to };
        (d, straight.then_some(0.0), 0.0)
    };
    let out = out.try_normalize()?;
    // (Gone along backwards, a curve turns the other way. The rate of that by length is the
    // same: both count the other way.)
    Some(Leaving {
        at: p,
        out: if last { -out } else { out },
        bend: bend.map(|k| if last { -k } else { k }),
        rate,
        length,
    })
    .filter(|l| l.length.is_finite() && l.at.is_finite())
}

fn joint(a: Leaving, b: Leaving) -> Joint {
    // In along the first, out along the second.
    let (ta, tb) = (-a.out, b.out);
    let turn = ta.perp_dot(tb).atan2(ta.dot(tb)).abs();
    let short = a.length.min(b.length);
    let bends = [a.bend.map(|k| -k), b.bend];
    let grade = match bends {
        _ if turn > IN_LINE => Continuity::G0,
        [Some(ka), Some(kb)] => {
            let most = ka.abs().max(kb.abs());
            let rates = (a.rate * short).abs().max((b.rate * short).abs());
            if (ka - kb).abs() > (SAME_BEND * most).max(FLAT / short) {
                Continuity::G1
            } else if (a.rate - b.rate).abs() * short
                > (SAME_RATE * most.max(rates)).max(FLAT / short)
            {
                Continuity::G2
            } else {
                Continuity::G3
            }
        }
        _ => Continuity::G1,
    };
    let bends = bends.map(|k| k.unwrap_or(f64::INFINITY));
    let inside = if grade == Continuity::G0 {
        (a.out + b.out).normalize_or(tb.perp())
    } else {
        let along = (ta + tb).normalize_or(tb);
        let sum = bends[0] + bends[1];
        if sum < 0.0 {
            -along.perp()
        } else {
            along.perp()
        }
    };
    Joint {
        at: a.at,
        inside,
        grade,
        bends,
        turn,
    }
}

/// How far a joint is from even curvature: nought where it is even, to rounding.
fn unevenness(a: &Leaving, b: &Leaving) -> f64 {
    let (Some(ka), Some(kb)) = (a.bend, b.bend) else {
        return f64::INFINITY;
    };
    let turn = a.out.perp_dot(-b.out).atan2(a.out.dot(-b.out)).abs();
    let short = a.length.min(b.length);
    turn + (ka + kb).abs() / ka.abs().max(kb.abs()).max(FLAT / short)
}

// ----- Evening ------------------------------------------------------------------------------

/// A handle is made at most this many times as long or as short as it was.
const MOST_SCALED: f64 = 3.0;
/// The handles turn at most this far from the direction they share (radians; 60°).
const MOST_TURNED: f64 = std::f64::consts::FRAC_PI_3;
/// How often a run of joints is gone over: evening one puts its neighbours off a little.
const SWEEPS: usize = 60;
/// How often the drawing's relations are solved and the joints gone over again.
const ROUNDS: usize = 40;

const OPPOSITE: &str = "The curves bend opposite ways here. Move their far handles first";
const HELD: &str = "The handles here are held in place";
const FOLLOWS: &str = "An array's copies and offsets follow their source: pick the source";
const NO_PEN: &str = "Even curvature needs a pen curve on at least one side";
const LINE_FAR: &str = "Against a straight line the far handle has to move too, and it can't here";
const STILL_OFF: &str = "The other relations here don't let the curvature match";

/// One side of a joint, with the way it is gone along there.
#[derive(Clone, Copy)]
enum Sided {
    /// A pen curve whose handle may move.
    Pen(Pen),
    /// Anything that stays: the direction through the joint, and the curvature along it.
    Stays(DVec2, f64),
}

/// A pen curve at a joint, seen from it.
#[derive(Clone, Copy)]
struct Pen {
    curve: EntityId,
    handle: EntityId,
    next: EntityId,
    far: EntityId,
    /// Its handle, next control point and far anchor, from the joint.
    h: DVec2,
    n: DVec2,
    f: DVec2,
    /// 1 where the joint is gone through into this curve, -1 where out of it.
    way: f64,
}

impl Pen {
    /// How long its handle is; one of no length counts as a third of the way to the next
    /// control point, as the Pen makes one.
    fn reach(&self) -> f64 {
        if self.has_handle() {
            self.h.length()
        } else {
            self.n.length() / 3.0
        }
    }

    fn has_handle(&self) -> bool {
        self.h.length() > 1e-9 * (self.n.length() + self.f.length())
    }

    /// The direction it goes through the joint in.
    fn through(&self) -> DVec2 {
        let out = if self.has_handle() { self.h } else { self.n };
        out.normalize_or(DVec2::X) * self.way
    }

    /// Where its handle is at `length` along `t`, from the joint.
    fn put(&self, t: DVec2, length: f64) -> DVec2 {
        t * (self.way * length)
    }
}

/// The handles' lengths that make two pen curves' curvatures one with both going through the
/// joint along `t`: both scaled as much, one up and one down. None if no lengths do.
fn lengths_along(a: &Pen, b: &Pen, t: DVec2) -> Option<[f64; 2]> {
    let (da, db) = (t.perp_dot(a.n), t.perp_dot(b.n));
    let (la, lb) = (a.reach(), b.reach());
    let straight = |d: f64, n: DVec2| d.abs() <= 1e-9 * n.length();
    if straight(da, a.n) && straight(db, b.n) {
        return Some([la, lb]);
    }
    if straight(da, a.n) || straight(db, b.n) || da.signum() != db.signum() {
        return None;
    }
    let s = (lb * lb * da / (la * la * db)).sqrt().sqrt();
    (1.0 / MOST_SCALED..=MOST_SCALED)
        .contains(&s)
        .then_some([la * s, lb / s])
}

/// Where the handles of two pen curves go to make their curvatures one, both giving way:
/// along the direction halfway between them if lengths alone do it, else turned from it to
/// where they move the least.
/// (`a` is gone out of there, `b` into.)
fn even_both(a: &Pen, b: &Pen) -> Result<[DVec2; 2], &'static str> {
    let middle = (a.through() + b.through()).try_normalize();
    let to = |t: DVec2| lengths_along(a, b, t).map(|[la, lb]| [a.put(t, la), b.put(t, lb)]);
    if let Some(moved) = middle.and_then(to) {
        return Ok(moved);
    }
    // Both bend one way along every direction between the one in from the first curve's next
    // control point and the one out to the second's.
    let (Some(u), Some(w)) = ((-a.n).try_normalize(), b.n.try_normalize()) else {
        return Err(OPPOSITE);
    };
    let wide = u.perp_dot(w).atan2(u.dot(w));
    let from = middle.unwrap_or(u);
    let cost = |x: f64| {
        let t = DVec2::from_angle(wide * x).rotate(u);
        let turned = from.perp_dot(t).atan2(from.dot(t)).abs();
        if turned > MOST_TURNED {
            return f64::INFINITY;
        }
        to(t).map_or(f64::INFINITY, |[ha, hb]| {
            let was = |p: &Pen| p.put(p.through(), p.reach());
            ha.distance_squared(was(a)) + hb.distance_squared(was(b))
        })
    };
    if wide.abs() < 1e-7 {
        // The next control points are in line through the joint: straight there, both.
        return if cost(0.5).is_finite() {
            to(DVec2::from_angle(wide * 0.5).rotate(u)).ok_or(OPPOSITE)
        } else {
            Err(OPPOSITE)
        };
    }
    const LOOKS: usize = 256;
    let step = 1.0 / LOOKS as f64;
    let best = (0..LOOKS)
        .map(|i| (i as f64 + 0.5) * step)
        .min_by(|x, y| cost(*x).total_cmp(&cost(*y)))
        .filter(|x| cost(*x).is_finite())
        .ok_or(OPPOSITE)?;
    let (mut lo, mut hi) = (best - step, best + step);
    for _ in 0..60 {
        let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if cost(x) <= cost(y) {
            hi = y;
        } else {
            lo = x;
        }
    }
    let x = [(lo + hi) / 2.0, best]
        .into_iter()
        .find(|x| cost(*x).is_finite())
        .ok_or(OPPOSITE)?;
    to(DVec2::from_angle(wide * x).rotate(u)).ok_or(OPPOSITE)
}

/// Where pen curve `p`'s handle (and next control point) goes to take the direction `t` and
/// the curvature `k` of what it meets.
fn even_one(p: &Pen, t: DVec2, k: f64) -> Result<[DVec2; 2], &'static str> {
    let d = t.perp_dot(p.n);
    let size = p.n.length() + p.f.length();
    if k.abs() * size <= FLAT {
        // Straight there: the next control point on the tangent, in front of the joint.
        let along = t.dot(p.n) * p.way;
        if along <= 0.1 * p.n.length() {
            return Err(LINE_FAR);
        }
        return Ok([p.put(t, p.reach()), p.put(t, along)]);
    }
    let length = (2.0 * d / (3.0 * k)).max(0.0).sqrt();
    if length <= 0.01 * size || length > 2.0 * size {
        return Err(OPPOSITE);
    }
    Ok([p.put(t, length), p.n])
}

impl Editor {
    /// Where `curves` meet another curve end to end, each once: only where exactly two ends
    /// meet, one point or points joined by Coincident. A curve that isn't among them counts
    /// (a construction line doesn't, unless it is).
    pub fn meetings(&self, curves: &[EntityId]) -> Vec<Meeting> {
        if curves.len() > MAX_COMBED_CURVES {
            return Vec::new();
        }
        let mut seen: HashSet<EntityId> = HashSet::new();
        let mut out = Vec::new();
        for curve in curves {
            let ends = self.doc.get(*curve).and_then(|e| e.kind.ends());
            for p in ends.into_iter().flatten() {
                if seen.contains(&p) {
                    continue;
                }
                let (points, meeting) = self.meeting_at(p, curves);
                seen.extend(points);
                out.extend(meeting);
            }
        }
        out
    }

    /// The points joined with `p`, and the two curves that meet there, if it is two.
    /// Construction curves count if they are among `picked`.
    fn meeting_at(&self, p: EntityId, picked: &[EntityId]) -> (HashSet<EntityId>, Option<Meeting>) {
        let points = self.joined([p]);
        let curves: BTreeSet<EntityId> = points
            .iter()
            .flat_map(|q| self.index.users_of(*q))
            .collect();
        let mut ends = Vec::new();
        for curve in curves {
            let Some(e) = self.doc.get(curve) else {
                continue;
            };
            if e.style == LineKind::Construction && !picked.contains(&curve) {
                continue;
            }
            for (i, end) in e.kind.ends().into_iter().flatten().enumerate() {
                if points.contains(&end) {
                    ends.push(CurveEnd {
                        curve,
                        last: i == 1,
                    });
                }
            }
        }
        let meeting = match ends[..] {
            [a, b] => Some(Meeting { ends: [a, b] }),
            _ => None,
        };
        (points, meeting)
    }

    fn leaving(&self, end: CurveEnd) -> Option<Leaving> {
        leaving(self.doc.shape(end.curve)?, end.last)
    }

    /// How two curves that meet lie now; none if one has no length.
    pub fn joint(&self, m: &Meeting) -> Option<Joint> {
        let [a, b] = m.ends;
        Some(joint(self.leaving(a)?, self.leaving(b)?))
    }

    /// The joint at point `p` of two curves, at least one of them curved.
    pub fn joint_at(&self, p: EntityId) -> Option<Joint> {
        let (_, meeting) = self.meeting_at(p, &[]);
        let meeting = meeting.filter(|m| self.any_curved(m))?;
        self.joint(&meeting)
    }

    fn any_curved(&self, m: &Meeting) -> bool {
        m.ends.iter().any(|end| {
            !matches!(
                self.doc.get(end.curve).map(|e| e.kind),
                Some(EntityKind::Line { .. })
            )
        })
    }

    /// The joints evening the curvature is of: those at the points picked, and those between
    /// two curves picked. Only where a pen curve can give way.
    pub fn joints_picked(&self) -> Vec<Meeting> {
        if self.selection.is_empty() || self.selection.len() > MAX_COMBED_CURVES {
            return Vec::new();
        }
        let bezier = |end: &CurveEnd| {
            matches!(
                self.doc.get(end.curve).map(|e| e.kind),
                Some(EntityKind::Bezier { .. })
            )
        };
        let mut out: Vec<Meeting> = Vec::new();
        let mut add = |m: Meeting| {
            let [a, b] = m.ends;
            if m.ends.iter().any(bezier) && a.curve != b.curve && !out.contains(&m) {
                out.push(m);
            }
        };
        let picked: Vec<EntityId> = self.selection.iter().copied().collect();
        let mut curves = Vec::new();
        for id in picked {
            match self.doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Point(_)) => {
                    self.meeting_at(id, &[]).1.into_iter().for_each(&mut add);
                }
                Some(_) => curves.push(id),
                None => {}
            }
        }
        if curves.len() > 1 {
            self.meetings(&curves)
                .into_iter()
                .filter(|m| m.ends.iter().all(|end| curves.contains(&end.curve)))
                .for_each(&mut add);
        }
        out
    }

    /// Whether a handle or control point can't be moved, whatever else gives way: one of an
    /// array's copy or an offset goes where its source puts it.
    fn handle_held(&self, curve: EntityId, point: EntityId) -> bool {
        self.is_locked(curve)
            || self.only_follows(point)
            || self.point_held_by(point, |c| c.is_point_fix())
    }

    /// Whether a dimension sets how long the handle `point` of `anchor` is.
    fn handle_sized(&self, point: EntityId, anchor: EntityId) -> bool {
        self.point_held_by(
            point,
            |c| matches!(*c, Constraint::Distance { a, b, .. } if a == anchor || b == anchor),
        )
    }

    /// Whether a relation on `point` that drives is one of those `which` asks for.
    fn point_held_by(&self, point: EntityId, which: impl Fn(&Constraint) -> bool) -> bool {
        self.doc
            .constraints_on(point)
            .any(|c| self.doc.constraint(c).is_some_and(&which) && !self.doc.is_driven(c))
    }

    /// One side of a joint: `way` as in [`Pen`]. `stays`: its curve is to stay as it is.
    fn side(&self, end: CurveEnd, way: f64, stays: bool) -> Option<Sided> {
        if let Some(EntityKind::Bezier { a, c1, c2, b }) = self.doc.get(end.curve).map(|e| e.kind) {
            let (anchor, handle, next, far) = if end.last {
                (b, c2, c1, a)
            } else {
                (a, c1, c2, b)
            };
            if !stays && !self.handle_held(end.curve, handle) {
                let p = self.doc.point(anchor).ok()?;
                let from = |id| self.doc.point(id).ok().map(|q| q - p);
                return Some(Sided::Pen(Pen {
                    curve: end.curve,
                    handle,
                    next,
                    far,
                    h: from(handle)?,
                    n: from(next)?,
                    f: from(far)?,
                    way,
                }));
            }
        }
        let l = self.leaving(end)?;
        Some(Sided::Stays(l.out * way, l.bend? * way))
    }

    /// Where the points go that make one joint even, with `stays` (a curve) as it is.
    fn even_joint(
        &self,
        m: &Meeting,
        stays: Option<EntityId>,
    ) -> Result<Vec<(EntityId, DVec2)>, &'static str> {
        let [a, b] = m.ends;
        let at = self.leaving(a).ok_or(OPPOSITE)?.at;
        let side = |end: CurveEnd, way| {
            let sized = match self.doc.get(end.curve).map(|e| e.kind) {
                Some(EntityKind::Bezier { a, c1, .. }) if !end.last => self.handle_sized(c1, a),
                Some(EntityKind::Bezier { c2, b, .. }) => self.handle_sized(c2, b),
                _ => false,
            };
            self.side(end, way, sized || stays == Some(end.curve))
                .ok_or(OPPOSITE)
        };
        let (pen, t, k) = match (side(a, -1.0)?, side(b, 1.0)?) {
            (Sided::Pen(a), Sided::Pen(b)) => {
                let [ha, hb] = even_both(&a, &b)?;
                return Ok(vec![(a.handle, at + ha), (b.handle, at + hb)]);
            }
            (Sided::Pen(p), Sided::Stays(t, k)) | (Sided::Stays(t, k), Sided::Pen(p)) => (p, t, k),
            _ if m.ends.iter().any(|end| self.only_follows(end.curve)) => return Err(FOLLOWS),
            _ => return Err(HELD),
        };
        let [h, n] = even_one(&pen, t, k)?;
        let mut moves = vec![(pen.handle, at + h)];
        if n.distance(pen.n) > 1e-12 * pen.n.length() {
            // (Not where that would put a corner in a smooth joint at its other end.)
            let far = self.meeting_at(pen.far, &[]).1;
            let smooth = far
                .and_then(|m| self.joint(&m))
                .is_some_and(|j| j.grade >= Continuity::G1);
            if smooth
                || self.handle_held(pen.curve, pen.next)
                || self.handle_sized(pen.next, pen.far)
            {
                return Err(LINE_FAR);
            }
            moves.push((pen.next, at + n));
        }
        Ok(moves)
    }

    /// Go over `joints` until they are all even to `exact`, relations aside.
    fn even_by_turns(
        &mut self,
        joints: &[Meeting],
        stays: Option<EntityId>,
        exact: f64,
    ) -> Result<(), &'static str> {
        for _ in 0..SWEEPS {
            let mut worst = 0.0_f64;
            for m in joints {
                let was = self.off_even(m);
                worst = worst.max(was);
                if was <= exact / 10.0 {
                    continue;
                }
                let moves = match self.even_joint(m, stays) {
                    Err(_) if stays.is_some() => self.even_joint(m, None),
                    moves => moves,
                }?;
                for (id, to) in moves {
                    self.doc.set_point(id, to).map_err(|_| HELD)?;
                }
            }
            if worst <= exact {
                break;
            }
        }
        Ok(())
    }

    /// How far a joint is from even curvature ([`unevenness`]).
    fn off_even(&self, m: &Meeting) -> f64 {
        match (self.leaving(m.ends[0]), self.leaving(m.ends[1])) {
            (Some(a), Some(b)) => unevenness(&a, &b),
            _ => f64::INFINITY,
        }
    }

    /// Move the handles at the picked joints ([`joints_picked`](Self::joints_picked)) until
    /// the curvature is the same on both sides (G2), once: nothing is stored, and it is one
    /// undo step. The anchors stay, and so do lines and arcs. Of two pen curves both handles
    /// give way, evenly, but the curve picked last stays where it can, and so does a handle
    /// that is fixed or locked. Refused, with nothing changed, where that can't be done.
    pub fn even_curvature(&mut self) -> Result<Aligned, String> {
        let joints = self.joints_picked();
        if joints.is_empty() {
            return Err("Pick a point where a pen curve meets another curve".into());
        }
        const EXACT: f64 = 1e-9;
        if joints.iter().all(|m| self.off_even(m) <= EXACT) {
            return Ok(Aligned::Already);
        }
        let pens = |ed: &Self| {
            let is_pen = |end: &CurveEnd| {
                matches!(
                    ed.doc.get(end.curve).map(|e| e.kind),
                    Some(EntityKind::Bezier { .. })
                )
            };
            joints.iter().all(|m| m.ends.iter().any(is_pen))
        };
        if !pens(self) {
            return Err(NO_PEN.into());
        }
        // The smooth joints at the evened curves' other ends: evening moves the handle that
        // sets the curvature there too.
        let curves: BTreeSet<EntityId> = joints
            .iter()
            .flat_map(|m| m.ends.map(|end| end.curve))
            .collect();
        let curves: Vec<EntityId> = curves.into_iter().collect();
        let mut beside = self.meetings(&curves);
        beside.retain(|m| !joints.contains(m));
        beside.retain(|m| self.joint(m).is_some_and(|j| j.grade >= Continuity::G2));

        // (Of several joints none is between what was picked first and last.)
        let stays = self.active().filter(|_| joints.len() == 1);
        self.doc.begin();
        let mut refused = None;
        // What isn't to move: all the curves' points but the handles.
        let anchors: BTreeSet<EntityId> = curves
            .iter()
            .filter_map(|id| self.doc.get(*id).map(|e| e.kind))
            .flat_map(|kind| match kind {
                EntityKind::Bezier { a, b, .. } => vec![a, b],
                other => other.points().collect(),
            })
            .collect();
        let anchors: Vec<(EntityId, DVec2)> = anchors
            .into_iter()
            .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
            .collect();
        let size = (anchors.iter())
            .map(|(_, p)| p.distance(anchors[0].1))
            .fold(0.0, f64::max);
        let start: Vec<(EntityId, DVec2)> = self
            .doc
            .iter()
            .filter_map(|(id, _)| Some((id, self.doc.point(id).ok()?)))
            .collect();
        let mut before = f64::INFINITY;
        for round in 0..ROUNDS {
            refused = self.even_by_turns(&joints, stays, EXACT).err();
            // Its relations have their say, as they will in the commit.
            if refused.is_some() || !drift_solver::anything_to_solve(&self.doc) {
                break;
            }
            let report = self.solve_commit();
            let strayed = |(p, was): &(EntityId, DVec2)| {
                (self.doc.point(*p)).is_ok_and(|now| now.distance(*was) > 1e-6 * size)
            };
            if self.new_conflicts(&report) || anchors.iter().any(strayed) {
                refused = Some(STILL_OFF);
                break;
            }
            // (A handle held to a mirrored one gives half the way each time: on, while that
            // brings it nearer.)
            let now = joints.iter().map(|m| self.off_even(m)).fold(0.0, f64::max);
            if now <= EXACT || now > 0.9 * before {
                if round > 0 {
                    // (What so many solves nudged by rounding alone goes back.)
                    for (id, was) in &start {
                        let nudge = self.doc.point(*id).map_or(0.0, |p| p.distance(*was));
                        if nudge > 0.0 && nudge <= 1e-6 * size {
                            let _ = self.doc.set_point(*id, *was);
                        }
                    }
                }
                break;
            }
            before = now;
        }
        let even = |ed: &Self, m: &Meeting| ed.joint(m).is_some_and(|j| j.grade >= Continuity::G2);
        if refused.is_none() && !joints.iter().all(|m| even(self, m)) {
            refused = Some(STILL_OFF);
        }
        if let Some(why) = refused {
            self.doc.rollback();
            self.sync();
            return Err(why.into());
        }
        if !self.commit("Even curvature") {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| STILL_OFF.into()));
        }
        if !beside.iter().all(|m| even(self, m)) && !self.out.has_message() {
            self.out
                .inform("Even here. The next joint along no longer is: pick both to even them");
        }
        Ok(Aligned::Moved)
    }

    // ----- Smooth ---------------------------------------------------------------------------

    /// The relation that makes the joint at `anchor` smooth (G1): Smooth between two pen
    /// curves' handles, or Tangent between a pen curve and the line or arc it runs into. The
    /// one there already, if it has one.
    pub fn smooth_relation(&self, anchor: EntityId) -> Option<Constraint> {
        if let Some(c) = self.smooth_at(anchor).and_then(|c| self.doc.constraint(c)) {
            return Some(*c);
        }
        let mut handles = Vec::new();
        let mut others = Vec::new();
        for id in self.index.users_of(anchor) {
            let Some(e) = self.doc.get(id) else { continue };
            match e.kind {
                EntityKind::Bezier { a, c1, c2, b } => {
                    handles.extend((a == anchor).then_some((id, c1)));
                    handles.extend((b == anchor).then_some((id, c2)));
                }
                EntityKind::Line { .. } | EntityKind::Arc { .. }
                    if e.kind.ends().is_some_and(|ends| ends.contains(&anchor))
                        && e.style != LineKind::Construction =>
                {
                    others.push(id);
                }
                _ => {}
            }
        }
        // (In the drawing's order.)
        handles.sort();
        let c = match (&handles[..], &others[..]) {
            (&[(_, a), (_, b)], _) => Constraint::Smooth {
                point: anchor,
                a,
                b,
            },
            (&[(curve, _)], &[other]) => Constraint::Tangent { a: other, b: curve },
            _ => return None,
        };
        self.doc.validate(&c).is_ok().then_some(c)
    }

    /// Smooth between two pen curves, at each end they share.
    pub(crate) fn smooth_between(&self, x: EntityId, y: EntityId) -> Vec<Constraint> {
        let kind = |id| self.doc.get(id).map(|e| e.kind);
        let (Some(kx @ EntityKind::Bezier { .. }), Some(ky @ EntityKind::Bezier { .. })) =
            (kind(x), kind(y))
        else {
            return Vec::new();
        };
        let shares = |p: &EntityId| ky.ends().is_some_and(|theirs| theirs.contains(p));
        let shared = kx.ends().into_iter().flatten().filter(shares);
        shared
            .filter_map(|p| self.smooth_relation(p))
            .filter(|c| matches!(c, Constraint::Smooth { .. }))
            .collect()
    }

    /// Turn the handles a new relation puts in line, so that they are before it is solved:
    /// each about the anchor at its own length, to the direction halfway between them. The
    /// relation alone also holds with both on the same side of the anchor, and from a sharp
    /// corner the solve would bring them there, a cusp. A handle that is fixed or locked, or
    /// of the curve picked last (`keep`), stays, and the other goes in line with it. `keep` may
    /// be the point the curves meet at.
    pub(crate) fn turn_in_line(&mut self, c: &Constraint, keep: Option<EntityId>) {
        let ends = match *c {
            Constraint::Smooth { point, a, b } => {
                let owner = |h: EntityId| {
                    self.index
                        .users_of(h)
                        .find_map(|id| match self.doc.get(id).map(|e| e.kind) {
                            Some(EntityKind::Bezier { a, c1, .. }) if c1 == h && a == point => {
                                Some(CurveEnd {
                                    curve: id,
                                    last: false,
                                })
                            }
                            Some(EntityKind::Bezier { c2, b, .. }) if c2 == h && b == point => {
                                Some(CurveEnd {
                                    curve: id,
                                    last: true,
                                })
                            }
                            _ => None,
                        })
                };
                owner(a).zip(owner(b))
            }
            Constraint::Tangent { a, b }
                if matches!(
                    self.doc.get(b).map(|e| e.kind),
                    Some(EntityKind::Bezier { .. })
                ) =>
            {
                let kinds = (self.doc.get(a), self.doc.get(b));
                kinds.0.zip(kinds.1).and_then(|(ea, eb)| {
                    let p = ea.kind.shared_end(&eb.kind)?;
                    let end = |curve, kind: &EntityKind| {
                        Some(CurveEnd {
                            curve,
                            last: kind.ends()?[1] == p,
                        })
                    };
                    end(a, &ea.kind).zip(end(b, &eb.kind))
                })
            }
            _ => None,
        };
        let Some((a, b)) = ends else { return };
        let Some(joint) = self.joint(&Meeting { ends: [a, b] }) else {
            return;
        };
        // (A tangency from less than square off is left to the solve, as it always was, but
        // for one asked for at the point: that is to stay where it is, and the solve would
        // move it and turn the line.)
        let at_point = (self.doc.get(b.curve).and_then(|e| e.kind.ends())).is_some_and(|ends| {
            let p = ends[usize::from(b.last)];
            keep == Some(p) || self.selection.len() == 1 && self.selection.contains(&p)
        });
        let tangent = matches!(c, Constraint::Tangent { .. }) && !at_point;
        if joint.grade > Continuity::G0 || tangent && joint.turn <= std::f64::consts::FRAC_PI_2 {
            return;
        }
        let stays = |end: CurveEnd| keep == Some(end.curve);
        let (Some(sa), Some(sb)) = (self.side(a, -1.0, stays(a)), self.side(b, 1.0, stays(b)))
        else {
            return;
        };
        let handles = |p: &Pen| p.has_handle();
        let moves: Vec<(EntityId, DVec2)> = match (&sa, &sb) {
            (Sided::Pen(pa), Sided::Pen(pb)) if handles(pa) && handles(pb) => {
                let t = (pa.through() + pb.through()).normalize_or(pb.through().perp());
                vec![
                    (pa.handle, pa.put(t, pa.reach())),
                    (pb.handle, pb.put(t, pb.reach())),
                ]
            }
            (Sided::Pen(p), Sided::Stays(t, _)) | (Sided::Stays(t, _), Sided::Pen(p))
                if handles(p) =>
            {
                vec![(p.handle, p.put(*t, p.reach()))]
            }
            _ => return,
        };
        for (id, to) in moves {
            // (One that can't be moved is for the solve to refuse.)
            let _ = self.doc.set_point(id, joint.at + to);
        }
    }
}

#[cfg(test)]
#[path = "continuity_tests.rs"]
mod tests;
