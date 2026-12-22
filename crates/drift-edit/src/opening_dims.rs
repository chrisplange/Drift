//! Driving dimensions on openings (#777).
//!
//! A dimension from an opening's jamb to another wall's face, to a wall's end or corner, or
//! to another opening's jamb holds the opening that far from it; one across an opening's two
//! jambs holds its width. Jambs are generated, never solver unknowns, so the solver sees none
//! of this (`drift_geom::walls::lower` lowers a relation on a corner to nothing). Instead the
//! dimension's value is turned into the opening's own measure, its [`OpeningAt`] offset and
//! its width, every time walls are made again ([`Editor::follow_walls`]): once before, from
//! the centrelines as they are now, so an opening never waits where its wall no longer has
//! room for it, and once after, from the faces just made.
//!
//! What a dimension measures to is remembered by the dimension itself: its two ends, its
//! value and its expression, driving (not driven). Nothing is added to an opening's record,
//! and the file's layout is what it was. One dimension holds an opening's place and one its
//! width; a second is refused (it is added as a reference dimension, and says why).

use std::collections::HashMap;

use drift_core::{
    Constraint, ConstraintId, CornerKey, DVec2, EntityId, EntityKind, Opening, OpeningAt,
    OpeningId, Part, SegEnd, Station,
};
use drift_geom::walls::Seg;

use crate::editor::{EditError, Editor};

/// Closer than this (mm), an opening is where its dimension wants it.
const MET: f64 = 1e-7;

/// How many times walls are made again for the openings dimensions hold (a chain of
/// openings each held from the next settles one a round).
pub(crate) const HOLD_ROUNDS: usize = 16;

/// Why a dimension on an opening in a curved wall only measures.
const CURVED: &str = "An opening in a curved wall isn't held by a dimension";

/// Why a dimension square to an opening's wall only measures.
const NO_SLIDE: &str = "That distance doesn't change as the opening slides along its wall";

/// Why a dimension between two parts of one opening (not its width) only measures.
const OWN: &str = "That measures an opening against itself: dimension its two jambs along one \
     face for its width";

/// Why a dimension from a jamb to an opening's symbol only measures.
const SYMBOL: &str = "A door's or window's symbol follows its opening: dimension to a jamb";

/// What a driving dimension on an opening holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningHeld {
    /// Where it is along its wall.
    Place(OpeningId),
    Width(OpeningId),
}

impl OpeningHeld {
    pub fn opening(self) -> OpeningId {
        match self {
            OpeningHeld::Place(o) | OpeningHeld::Width(o) => o,
        }
    }
}

/// What a generated entity is of an opening's cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JambIs {
    /// The corner where a jamb meets a face of the wall (its left one, or its right).
    Corner { left: bool },
    /// The edge across the wall.
    Edge,
}

/// A jamb of an opening: 0 where its cut starts along the segment, 1 where it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Jamb {
    opening: OpeningId,
    n: u8,
    is: JambIs,
}

type Jambs = HashMap<EntityId, Jamb>;

/// A dimension that holds an opening: which, and by which of the dimension's ends.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hold {
    /// None: one not added yet.
    id: Option<ConstraintId>,
    c: Constraint,
    opening: OpeningId,
    /// The jamb of `opening` it names (a width's: its first).
    moving: EntityId,
    width: bool,
}

/// The dimensions holding openings, and those on openings that can't (with why).
#[derive(Clone, Debug, Default)]
struct Holds {
    list: Vec<Hold>,
    refused: Vec<(ConstraintId, String)>,
}

impl Holds {
    fn place(&self, o: OpeningId) -> Option<&Hold> {
        self.list.iter().find(|h| !h.width && h.opening == o)
    }

    fn width(&self, o: OpeningId) -> Option<&Hold> {
        self.list.iter().find(|h| h.width && h.opening == o)
    }
}

/// What a dimension on an opening can hold.
enum Class {
    Width(OpeningId, EntityId),
    /// The opening it holds the place of, with its jamb in the dimension: the one it names
    /// first (the one picked first), whatever else holds what, so which it is never changes.
    Place(OpeningId, EntityId),
}

/// An opening on its straight segment.
#[derive(Clone, Copy, Debug)]
struct Seat {
    /// The segment's start, and the way it runs.
    a: DVec2,
    t: DVec2,
    len: f64,
    /// How far the wall's left and right faces lie to the left of it.
    offsets: (f64, f64),
    span: (f64, f64),
}

impl Seat {
    fn along(&self, j: Jamb) -> f64 {
        if j.n == 0 { self.span.0 } else { self.span.1 }
    }

    /// Where a jamb's corner is; an edge: its middle.
    fn point(&self, j: Jamb) -> DVec2 {
        let off = match j.is {
            JambIs::Corner { left: true } => self.offsets.0,
            JambIs::Corner { left: false } => self.offsets.1,
            JambIs::Edge => (self.offsets.0 + self.offsets.1) / 2.0,
        };
        self.a + self.t * self.along(j) + self.t.perp() * off
    }
}

/// How a dimension's reading changes as its opening slides `s` along its segment (toward
/// the segment's end).
#[derive(Clone, Copy, Debug)]
enum Form {
    /// It reads `|g0 + k·s|`.
    Linear { g0: f64, k: f64 },
    /// Between two points: `along + s` along the wall, and `h2` (squared) off it.
    Radial { along: f64, h2: f64 },
}

fn sign(x: f64) -> f64 {
    if x >= 0.0 { 1.0 } else { -1.0 }
}

impl Form {
    fn reading(self) -> f64 {
        match self {
            Form::Linear { g0, .. } => g0.abs(),
            Form::Radial { along, h2 } => (along * along + h2).sqrt(),
        }
    }

    /// How far the opening goes for it to read `value`, what it measures to lying toward
    /// the segment's end from the jamb (`toward_end`) or its start. None if no place along
    /// the wall reads that.
    fn shift(self, value: f64, toward_end: bool) -> Option<f64> {
        let side = if toward_end { -1.0 } else { 1.0 };
        match self {
            Form::Linear { g0, k } => Some((side * sign(k) * value - g0) / k),
            Form::Radial { along, h2 } => {
                let reach = value * value - h2;
                (reach >= -1e-9).then(|| side * reach.max(0.0).sqrt() - along)
            }
        }
    }

    /// Whether what it measures to lies toward the segment's end from the jamb.
    fn toward_end(self) -> bool {
        match self {
            Form::Linear { g0, k } => sign(g0) * k < 0.0,
            Form::Radial { along, .. } => along < 0.0,
        }
    }

    fn slides(self) -> bool {
        match self {
            Form::Linear { k, .. } => k.abs() >= 1e-6,
            Form::Radial { along, h2 } => along.abs() > 1e-6 || h2 <= 1e-12,
        }
    }
}

/// What one hold wants done.
enum Step {
    Met,
    /// Not judged: what it measures to was made before something moved.
    Skipped,
    Unmet(String),
    Moved(Box<Opening>),
}

/// What a go over the holds did.
#[derive(Default)]
struct Go {
    changed: bool,
    /// Dimensions that can't be met as things are, with why.
    unmet: Vec<(ConstraintId, String)>,
    /// Driving dimensions on openings that can hold nothing, with why.
    refused: Vec<(ConstraintId, String)>,
}

fn is_linear(c: &Constraint) -> bool {
    matches!(
        c,
        Constraint::Distance { .. }
            | Constraint::HorizontalDistance { .. }
            | Constraint::VerticalDistance { .. }
            | Constraint::PointLineDistance { .. }
    )
}

/// Two dimensions between the same ends.
fn same_ends(a: &Constraint, b: &Constraint) -> bool {
    a.with_value(1.0) == b.with_value(1.0)
}

impl Editor {
    /// Whether any driving dimension could be on an opening (a quick no).
    fn may_hold_openings(&self) -> bool {
        self.doc.has_openings()
            && self.doc.constraints().any(|(id, c)| {
                is_linear(c) && !self.doc.is_driven(id) && c.entities().any(|e| self.is_made(e))
            })
    }

    /// The jambs walls made, by entity.
    fn jambs(&self) -> Jambs {
        let mut out = Jambs::new();
        for (_, wall) in self.doc.walls() {
            for (k, e) in &wall.made.points {
                if let CornerKey::Own(end, ccw) = k
                    && let Station::Jamb(opening, n) = end.at
                {
                    // (At its first jamb the wall leaves back along the segment, at its
                    // second forward: see `jamb_corners`.)
                    let left = if n == 0 { !*ccw } else { *ccw };
                    let is = JambIs::Corner { left };
                    out.insert(*e, Jamb { opening, n, is });
                }
            }
            for (k, e) in &wall.made.curves {
                if k.part == Part::Jamb
                    && let Station::Jamb(opening, n) = k.from
                {
                    let is = JambIs::Edge;
                    out.insert(*e, Jamb { opening, n, is });
                }
            }
        }
        out
    }

    /// An opening on its segment, from its record and its wall's centreline as they are now.
    /// None in a curved wall.
    fn seat(&self, o: OpeningId) -> Option<Seat> {
        let op = self.doc.opening(o)?;
        let host = self.opening_host(op.wall, op.seg)?;
        let Seg::Line { a, b } = host.seg else {
            return None;
        };
        let len = a.distance(b);
        Some(Seat {
            a,
            t: (b - a).try_normalize()?,
            len,
            offsets: host.offsets,
            span: op.span_on(len),
        })
    }

    /// Where a dimension's end is, as a point, and whether that is worked out from what is
    /// there now (not from what walls last made).
    fn hold_point(&self, jambs: &Jambs, e: EntityId) -> Option<(DVec2, bool)> {
        if let Some(j) = jambs.get(&e) {
            return Some((self.seat(j.opening)?.point(*j), true));
        }
        let live = !self.is_made(e);
        Some((self.doc.ref_point(e)?, live))
    }

    /// A dimension's end as a line: a point on it and the way it runs.
    fn hold_line(&self, jambs: &Jambs, e: EntityId) -> Option<((DVec2, DVec2), bool)> {
        if let Some(j) = jambs.get(&e) {
            let s = self.seat(j.opening)?;
            return Some(((s.a + s.t * s.along(*j), s.t.perp()), true));
        }
        // A wall's face: its centreline, offset by the wall's record (as relations on faces
        // are lowered), so a wall moved or re-thickened in this edit is where it is now.
        if let Some((w, seg, left)) = drift_geom::walls::lower::face_of(&self.doc, e) {
            let host = self.opening_host(w, seg)?;
            let Seg::Line { a, b } = host.seg else {
                return None;
            };
            let t = (b - a).try_normalize()?;
            let off = if left { host.offsets.0 } else { host.offsets.1 };
            return Some(((a + t.perp() * off, t), true));
        }
        let EntityKind::Line { a, b } = self.doc.get(e)?.kind else {
            return None;
        };
        let (pa, pb) = (self.doc.point(a).ok()?, self.doc.point(b).ok()?);
        let live = !self.is_made(e);
        Some(((pa, (pb - pa).try_normalize()?), live))
    }

    /// How a hold's dimension reads as its opening slides, and whether what it measures to
    /// is worked out from what is there now.
    fn hold_form(&self, jambs: &Jambs, h: &Hold) -> Result<(Form, bool), String> {
        let gone = || "What it measures is gone".to_owned();
        let j = *jambs.get(&h.moving).ok_or_else(gone)?;
        let seat = self.seat(h.opening).ok_or(CURVED)?;
        let (form, live) = match h.c {
            Constraint::Distance { a, b, .. }
            | Constraint::HorizontalDistance { a, b, .. }
            | Constraint::VerticalDistance { a, b, .. } => {
                let other = if a == h.moving { b } else { a };
                let (r, live) = self.hold_point(jambs, other).ok_or_else(gone)?;
                let w = seat.point(j) - r;
                let form = match h.c {
                    Constraint::HorizontalDistance { .. } => Form::Linear {
                        g0: w.x,
                        k: seat.t.x,
                    },
                    Constraint::VerticalDistance { .. } => Form::Linear {
                        g0: w.y,
                        k: seat.t.y,
                    },
                    _ => {
                        let along = w.dot(seat.t);
                        Form::Radial {
                            along,
                            h2: (w.length_squared() - along * along).max(0.0),
                        }
                    }
                };
                (form, live)
            }
            Constraint::PointLineDistance { point, line, .. } if point == h.moving => {
                let ((p, d), live) = self.hold_line(jambs, line).ok_or(CURVED)?;
                let n = d.perp();
                let form = Form::Linear {
                    g0: (seat.point(j) - p).dot(n),
                    k: seat.t.dot(n),
                };
                (form, live)
            }
            // From a point to the jamb's edge.
            Constraint::PointLineDistance { point, .. } => {
                let (r, live) = self.hold_point(jambs, point).ok_or_else(gone)?;
                let base = seat.a + seat.t * seat.along(j);
                let form = Form::Linear {
                    g0: (r - base).dot(seat.t),
                    k: -1.0,
                };
                (form, live)
            }
            _ => return Err(gone()),
        };
        if form.slides() {
            Ok((form, live))
        } else {
            Err(NO_SLIDE.to_owned())
        }
    }

    /// What a dimension that names an opening's jamb could hold. None for one that names
    /// none (or isn't a distance); Err for one that only measures.
    fn hold_class(&self, jambs: &Jambs, c: &Constraint) -> Option<Result<Class, String>> {
        if !is_linear(c) {
            return None;
        }
        let ents: Vec<EntityId> = c.entities().collect();
        let [e0, e1] = ents[..] else {
            return None;
        };
        let (j0, j1) = (jambs.get(&e0).copied(), jambs.get(&e1).copied());
        match (j0, j1) {
            (None, None) => None,
            // (To sketch geometry: walls and openings relate only to each other, #313.)
            _ if self.crosses_sandbox(c) => Some(Err(crate::sandbox::SANDBOX.to_owned())),
            (Some(x), Some(y)) if x.opening == y.opening => {
                let across = x.n != y.n
                    && match (c, x.is, y.is) {
                        (
                            Constraint::Distance { .. },
                            JambIs::Corner { left: l },
                            JambIs::Corner { left: r },
                        ) => l == r,
                        // (An edge as a point: its middle.)
                        (Constraint::Distance { .. }, JambIs::Edge, JambIs::Edge) => true,
                        (Constraint::PointLineDistance { .. }, _, JambIs::Edge) => true,
                        _ => false,
                    };
                Some(if across {
                    Ok(Class::Width(x.opening, e0))
                } else {
                    Err(OWN.to_owned())
                })
            }
            _ => {
                let (o, e, other) = match (j0, j1) {
                    (Some(j), _) => (j.opening, e0, e1),
                    (None, Some(j)) => (j.opening, e1, e0),
                    (None, None) => return None,
                };
                // (Not to a symbol, its own or another opening's: a jamb says where an
                // opening is.)
                let symbol = !jambs.contains_key(&other)
                    && matches!(
                        self.build_at(other),
                        Some(crate::build::BuildHit::Opening { .. })
                    );
                Some(if symbol {
                    Err(SYMBOL.to_owned())
                } else {
                    Ok(Class::Place(o, e))
                })
            }
        }
    }

    /// The opening a place hold is measured from, if it is from one.
    fn held_from(jambs: &Jambs, h: &Hold) -> Option<OpeningId> {
        h.c.entities()
            .filter(|e| *e != h.moving)
            .find_map(|e| jambs.get(&e))
            .map(|j| j.opening)
            .filter(|o| *o != h.opening)
    }

    /// What dimension `c` would hold beside the holds there are. None for one that isn't on
    /// an opening; Err for one that only measures, with why.
    fn claim(
        &self,
        jambs: &Jambs,
        holds: &Holds,
        id: Option<ConstraintId>,
        c: &Constraint,
    ) -> Option<Result<Hold, String>> {
        let name = |id: Option<ConstraintId>| match id {
            Some(id) => format!("dimension {id}"),
            None => "another dimension".to_owned(),
        };
        let class = match self.hold_class(jambs, c)? {
            Ok(class) => class,
            Err(why) => return Some(Err(why)),
        };
        let hold = |opening, moving, width| Hold {
            id,
            c: *c,
            opening,
            moving,
            width,
        };
        match class {
            Class::Width(o, e) => Some(if let Some(h) = holds.width(o) {
                Err(format!(
                    "Opening {o}'s width is already held by {}",
                    name(h.id)
                ))
            } else if self.seat(o).is_none() {
                Err(CURVED.to_owned())
            } else {
                Ok(hold(o, e, true))
            }),
            Class::Place(o, e) => {
                if let Some(h) = holds.place(o) {
                    return Some(Err(format!(
                        "Opening {o} is already held where it is by {}",
                        name(h.id)
                    )));
                }
                let h = hold(o, e, false);
                if let Err(why) = self.hold_form(jambs, &h) {
                    return Some(Err(why));
                }
                // Held from an opening that is (in the end) held from this one: neither could
                // be put anywhere.
                let mut from = Self::held_from(jambs, &h);
                let mut steps = 0;
                while let Some(p) = from {
                    let Some(next) = holds.place(p) else {
                        break;
                    };
                    from = Self::held_from(jambs, next);
                    steps += 1;
                    if from == Some(o) || steps > holds.list.len() {
                        return Some(Err(format!(
                            "It conflicts with {}: each opening would be held from the other",
                            name(next.id)
                        )));
                    }
                }
                Some(Ok(h))
            }
        }
    }

    /// Every driving dimension on an opening: those that hold one (the oldest first: a later
    /// one never takes an opening from it), and those that can't.
    fn opening_holds(&self, jambs: &Jambs) -> Holds {
        let mut holds = Holds::default();
        let driving: Vec<(ConstraintId, Constraint)> = self
            .doc
            .constraints()
            .filter(|(id, c)| is_linear(c) && !self.doc.is_driven(*id))
            .map(|(id, c)| (id, *c))
            .collect();
        for (id, c) in driving {
            match self.claim(jambs, &holds, Some(id), &c) {
                None => {}
                Some(Ok(h)) => holds.list.push(h),
                Some(Err(why)) => holds.refused.push((id, why)),
            }
        }
        holds
    }

    /// Whether a dimension on an opening's jamb could hold the opening: None for a
    /// dimension that names no jamb (the walls' own rules judge it), else whether it can,
    /// with why not.
    pub(crate) fn opening_dim_check(&self, c: &Constraint) -> Option<Result<(), String>> {
        if !self.doc.has_openings() || !is_linear(c) {
            return None;
        }
        let jambs = self.jambs();
        if !c.entities().any(|e| jambs.contains_key(&e)) {
            return None;
        }
        // (Beside the others: itself left out, where it is one of them already.)
        let mut holds = self.opening_holds(&jambs);
        holds.list.retain(|h| !same_ends(&h.c, c));
        self.claim(&jambs, &holds, None, c).map(|r| r.map(|_| ()))
    }

    /// [`opening_dim_check`](Self::opening_dim_check) for a dimension that isn't driving yet
    /// (one being added, or a reference): beside every hold there is.
    pub(crate) fn opening_dim_new(&self, c: &Constraint) -> Option<Result<(), String>> {
        if !self.doc.has_openings() || !is_linear(c) {
            return None;
        }
        let jambs = self.jambs();
        if !c.entities().any(|e| jambs.contains_key(&e)) {
            return None;
        }
        let holds = self.opening_holds(&jambs);
        self.claim(&jambs, &holds, None, c).map(|r| r.map(|_| ()))
    }

    /// What a dimension holds of an opening, if it is a driving dimension that does.
    pub fn opening_dimension(&self, id: ConstraintId) -> Option<OpeningHeld> {
        if !self.may_hold_openings() || self.doc.is_driven(id) {
            return None;
        }
        let holds = self.opening_holds(&self.jambs());
        let h = holds.list.iter().find(|h| h.id == Some(id))?;
        Some(if h.width {
            OpeningHeld::Width(h.opening)
        } else {
            OpeningHeld::Place(h.opening)
        })
    }

    /// The dimensions holding an opening: its place, and its width.
    pub fn opening_holders(&self, o: OpeningId) -> (Option<ConstraintId>, Option<ConstraintId>) {
        if !self.may_hold_openings() {
            return (None, None);
        }
        let holds = self.opening_holds(&self.jambs());
        (
            holds.place(o).and_then(|h| h.id),
            holds.width(o).and_then(|h| h.id),
        )
    }

    /// Why an opening a dimension holds in place doesn't slide.
    pub(crate) fn held_in_place(o: OpeningId, by: ConstraintId) -> String {
        format!(
            "Dimension {by} holds opening {o} where it is: change the dimension, or make it a \
             reference"
        )
    }

    /// What a dimension on an opening reads, from the opening's record (the value it is
    /// added at, so adding it moves nothing).
    fn hold_reading(&self, c: &Constraint) -> Option<f64> {
        let jambs = self.jambs();
        let holds = self.opening_holds(&jambs);
        let h = self.claim(&jambs, &holds, None, c)?.ok()?;
        if h.width {
            return Some(self.doc.opening(h.opening)?.width);
        }
        Some(self.hold_form(&jambs, &h).ok()?.0.reading())
    }

    /// The opening left without room when opening `o` (`op`) goes `width` wide with its first
    /// jamb `to` along its segment: itself, or one held from it (those on its segment go
    /// with it, as far as the jamb each is held from, and aren't in each other's way). None:
    /// they all fit.
    fn no_room(
        &self,
        jambs: &Jambs,
        holds: &Holds,
        (o, op): (OpeningId, &Opening),
        to: f64,
        width: f64,
    ) -> Option<OpeningId> {
        let followers = Self::followers(jambs, holds, o);
        let clear = crate::openings::CLEARANCE;
        let but = |x: OpeningId| x == o || followers.contains(&x);
        let spans = drift_geom::walls::free_spans_but(&self.doc, op.wall, op.seg, &but);
        let room = |to: f64, width: f64| {
            spans
                .iter()
                .any(|(a, b)| to >= a + clear - 1e-6 && to + width <= b - clear + 1e-6)
        };
        if !room(to, width) {
            return Some(o);
        }
        let (u0, u1) = self.opening_span(o)?;
        // How far each one's two jambs go.
        let mut gone: HashMap<OpeningId, (f64, f64)> = HashMap::new();
        gone.insert(o, (to - u0, to + width - u1));
        for f in followers {
            let from = holds.place(f).and_then(|h| {
                h.c.entities()
                    .filter(|e| *e != h.moving)
                    .find_map(|e| jambs.get(&e))
            });
            let Some(d) = from.and_then(|j| {
                let (d0, d1) = gone.get(&j.opening)?;
                Some(if j.n == 0 { *d0 } else { *d1 })
            }) else {
                continue;
            };
            gone.insert(f, (d, d));
            let (Some(other), Some((f0, _))) = (self.doc.opening(f), self.opening_span(f)) else {
                continue;
            };
            if (other.wall, other.seg) == (op.wall, op.seg)
                && d.abs() > MET
                && !room(f0 + d, other.width)
            {
                return Some(f);
            }
        }
        None
    }

    /// The openings held (in the end) from opening `o`.
    fn followers(jambs: &Jambs, holds: &Holds, o: OpeningId) -> Vec<OpeningId> {
        let mut out = vec![o];
        let mut k = 0;
        while k < out.len() {
            for h in holds.list.iter().filter(|h| !h.width) {
                if Self::held_from(jambs, h) == Some(out[k]) && !out.contains(&h.opening) {
                    out.push(h.opening);
                }
            }
            k += 1;
        }
        out.remove(0);
        out
    }

    /// What a place hold wants of its opening. `fresh`: the walls were made since anything
    /// moved, so the room there is and what they made can be trusted.
    fn place_held(&self, jambs: &Jambs, holds: &Holds, h: &Hold, fresh: bool) -> Step {
        let (form, live) = match self.hold_form(jambs, h) {
            Ok(x) => x,
            Err(why) => return Step::Unmet(why),
        };
        if !(live || fresh) {
            return Step::Skipped;
        }
        let o = h.opening;
        let (Some(op), Some(seat)) = (self.doc.opening(o).cloned(), self.seat(o)) else {
            return Step::Unmet(CURVED.to_owned());
        };
        // The side of what it is held from that it is on is the end its record measures
        // from (set so when the dimension began to hold it), not where things are now: a
        // wall moved past it in one step doesn't leave it on the other side.
        let toward_end = match op.at {
            OpeningAt::From { end, .. } => end == SegEnd::End,
            OpeningAt::Centred => form.toward_end(),
        };
        let Some(s) = form.shift(h.c.value().unwrap_or(0.0), toward_end) else {
            return Step::Unmet(format!(
                "Opening {o} can't be that close to what it is measured from"
            ));
        };
        let to = seat.span.0 + s;
        // Measured from the end of its segment that what it is held from lies toward: it
        // rides with that end until its place is worked out again.
        let at = if toward_end {
            OpeningAt::From {
                end: SegEnd::End,
                offset: seat.len - to - op.width,
                expr: None,
            }
        } else {
            OpeningAt::from_start(to)
        };
        let as_it_is = matches!(
            (&op.at, &at),
            (
                OpeningAt::From { end: was, expr: None, .. },
                OpeningAt::From { end: now, .. },
            ) if was == now
        );
        if s.abs() <= MET {
            if as_it_is {
                return Step::Met;
            }
        } else if let Some(x) = self.no_room(jambs, holds, (o, &op), to, op.width) {
            return if fresh {
                Step::Unmet(format!("There is no room for opening {x} there"))
            } else {
                Step::Skipped
            };
        }
        Step::Moved(Box::new(Opening { at, ..op }))
    }

    /// What a width hold wants of its opening: the cut grows from the jamb a dimension holds,
    /// else about its middle (as a width typed in the Inspector), the leaf with it.
    fn width_held(&self, jambs: &Jambs, holds: &Holds, h: &Hold, fresh: bool) -> Step {
        let o = h.opening;
        let (Some(op), Some(seat)) = (self.doc.opening(o).cloned(), self.seat(o)) else {
            return Step::Unmet(CURVED.to_owned());
        };
        let width = h.c.value().unwrap_or(op.width);
        let expr =
            h.id.and_then(|id| self.doc.expression(id))
                .map(str::to_owned);
        if (op.width - width).abs() <= MET {
            return if op.width_expr == expr {
                Step::Met
            } else {
                Step::Moved(Box::new(Opening {
                    width_expr: expr,
                    ..op
                }))
            };
        }
        let pinned = holds
            .place(o)
            .and_then(|p| jambs.get(&p.moving))
            .map(|j| j.n);
        let (u0, u1) = seat.span;
        let to = match pinned {
            Some(0) => u0,
            Some(_) => u1 - width,
            None => (u0 + u1 - width) / 2.0,
        };
        if let Some(x) = self.no_room(jambs, holds, (o, &op), to, width) {
            return if fresh {
                Step::Unmet(if x == o {
                    format!(
                        "No room for a {} opening there",
                        self.doc.units().format_readout(width)
                    )
                } else {
                    format!("There is no room for opening {x} there")
                })
            } else {
                Step::Skipped
            };
        }
        let at = match op.at {
            OpeningAt::Centred if pinned.is_none() => OpeningAt::Centred,
            OpeningAt::From {
                end: SegEnd::End, ..
            } => OpeningAt::From {
                end: SegEnd::End,
                offset: seat.len - to - width,
                expr: None,
            },
            _ => OpeningAt::from_start(to),
        };
        Step::Moved(Box::new(Opening {
            leaf: (op.leaf - (op.width - width)).clamp(0.0, width),
            width,
            width_expr: expr,
            at,
            ..op
        }))
    }

    /// Put every opening a dimension holds where (and as wide as) its dimension says, inside
    /// the open transaction. Openings held from other openings follow in the same go.
    fn hold_go(&mut self, fresh: bool) -> Go {
        let mut go = Go::default();
        if !self.doc.in_transaction() || !self.may_hold_openings() {
            return go;
        }
        let jambs = self.jambs();
        if jambs.is_empty() {
            return go;
        }
        let holds = self.opening_holds(&jambs);
        if fresh {
            go.refused.clone_from(&holds.refused);
        }
        if holds.list.is_empty() {
            return go;
        }
        // Widths first: a place is then worked out for the width it has.
        for width in [true, false] {
            for _ in 0..=holds.list.len() {
                let mut moved = false;
                let mut unmet = Vec::new();
                for h in holds.list.iter().filter(|h| h.width == width) {
                    let step = if width {
                        self.width_held(&jambs, &holds, h, fresh)
                    } else {
                        self.place_held(&jambs, &holds, h, fresh)
                    };
                    match step {
                        Step::Met | Step::Skipped => {}
                        Step::Unmet(why) => unmet.extend(h.id.map(|id| (id, why))),
                        Step::Moved(op) => {
                            if self.doc.set_opening(h.opening, *op).is_ok() {
                                moved = true;
                            }
                        }
                    }
                }
                go.changed |= moved;
                if !moved {
                    if fresh {
                        go.unmet.extend(unmet);
                    }
                    break;
                }
            }
        }
        go
    }

    /// Before walls are made again: openings go where their dimensions say, from the
    /// centrelines and records as they are now (what walls last made, a corner, is left to
    /// [`hold_openings_after`](Self::hold_openings_after)).
    pub(crate) fn hold_openings_before(&mut self) {
        self.hold_go(false);
    }

    /// After walls are made again: openings go where their dimensions say, from what was
    /// just made. Whether any moved (the walls then want making again). With `settle` (a
    /// commit, not a drag's frame), a dimension that can't be met as things are (no room
    /// left in the wall) becomes a reference dimension, and a notice says so.
    pub(crate) fn hold_openings_after(&mut self, settle: bool) -> bool {
        let go = self.hold_go(true);
        // (Only once nothing moves: the room there is was read from the walls as made.)
        if go.changed || !settle || (go.unmet.is_empty() && go.refused.is_empty()) {
            return go.changed;
        }
        let mut said: Option<String> = None;
        let mut count = 0;
        for (id, why) in go.unmet.iter().chain(&go.refused) {
            let Some(c) = self.doc.constraint(*id).copied() else {
                continue;
            };
            self.doc.set_expression(*id, None);
            if self.doc.set_driven(*id, true).is_err() {
                continue;
            }
            if let Some(v) = drift_solver::measure(&self.doc, &c) {
                let measured = c.with_value(v);
                if measured.value_is_valid() {
                    let _ = self.doc.set_constraint(*id, measured);
                }
            }
            count += 1;
            said.get_or_insert_with(|| format!("Dimension {id} is a reference now: {why}"));
        }
        if !self.out.has_message() {
            match (count, said) {
                (1, Some(text)) => self.out.inform(text),
                (n, Some(_)) if n > 1 => self.out.inform(format!(
                    "{n} dimensions on openings are references now: they could no longer \
                     be met"
                )),
                _ => {}
            }
        }
        false
    }

    /// Openings go where their dimensions say and the walls are made again, inside the open
    /// transaction, for an edit that typed a dimension: Err (why) if one can't be met.
    fn settle_opening_holds(&mut self) -> Result<(), String> {
        for _ in 0..HOLD_ROUNDS {
            let go = self.hold_go(true);
            if !go.changed {
                return match go.unmet.into_iter().next() {
                    Some((_, why)) => Err(why),
                    None => Ok(()),
                };
            }
            self.follow_walls_once(None);
        }
        Ok(())
    }

    /// Add a dimension that holds an opening (see [`opening_dim_check`]): at what it reads
    /// now, so nothing moves. One undo step. An opening's width expression becomes the
    /// dimension's.
    ///
    /// [`opening_dim_check`]: Self::opening_dim_check
    pub(crate) fn add_opening_dimension(
        &mut self,
        c: Constraint,
        placement: Option<DVec2>,
    ) -> Result<ConstraintId, EditError> {
        let c = match self.hold_reading(&c) {
            Some(v) => c.with_value(v),
            None => c,
        };
        let invalid = |e: drift_core::DocumentError| EditError::Invalid(e.to_string());
        self.doc.begin();
        let added = self.doc.add_constraint(c).and_then(|id| {
            if let Some(offset) = placement {
                self.doc.set_placement(id, self.paper_offset(offset))?;
            }
            Ok(id)
        });
        let id = match added {
            Ok(id) => id,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(invalid(e));
            }
        };
        self.take_width_expression(id);
        self.seat_held(id);
        if !self.commit(c.type_name()) {
            return Err(EditError::Conflict);
        }
        Ok(id)
    }

    /// A reference dimension on an opening made driving: it holds the opening from now on, at
    /// what it reads now. One undo step.
    pub(crate) fn drive_opening_dimension(&mut self, id: ConstraintId) -> Result<(), EditError> {
        let Some(c) = self.doc.constraint(id).copied() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        // (A reference's kept value can be behind what it measures.)
        let c = match self.hold_reading(&c) {
            Some(v) => c.with_value(v),
            None => c,
        };
        self.doc.begin();
        let set = self
            .doc
            .set_constraint(id, c)
            .and_then(|()| self.doc.set_driven(id, false));
        if let Err(e) = set {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(e.to_string()));
        }
        self.take_width_expression(id);
        self.seat_held(id);
        if !self.commit("Make driving") {
            return Err(EditError::Conflict);
        }
        Ok(())
    }

    /// As a dimension begins to hold an opening's place: the opening's record measures from
    /// the end of its segment that what it is held from lies toward, where it is now.
    fn seat_held(&mut self, id: ConstraintId) {
        let jambs = self.jambs();
        let holds = self.opening_holds(&jambs);
        let Some(h) = holds.list.iter().find(|h| h.id == Some(id) && !h.width) else {
            return;
        };
        let (Ok((form, _)), Some(op), Some(seat)) = (
            self.hold_form(&jambs, h),
            self.doc.opening(h.opening).cloned(),
            self.seat(h.opening),
        ) else {
            return;
        };
        let at = if form.toward_end() {
            OpeningAt::From {
                end: SegEnd::End,
                offset: seat.len - seat.span.1,
                expr: None,
            }
        } else {
            OpeningAt::from_start(seat.span.0)
        };
        let _ = self.doc.set_opening(h.opening, Opening { at, ..op });
    }

    /// The end each opening a dimension holds in place is measured from: which side of what
    /// it is held from it is on (before a structural edit re-seats openings).
    pub(crate) fn held_sides(&self) -> Vec<(OpeningId, SegEnd)> {
        if !self.may_hold_openings() {
            return Vec::new();
        }
        let holds = self.opening_holds(&self.jambs());
        let side = |h: &Hold| match self.doc.opening(h.opening)?.at {
            OpeningAt::From { end, .. } => Some((h.opening, end)),
            OpeningAt::Centred => None,
        };
        holds
            .list
            .iter()
            .filter(|h| !h.width)
            .filter_map(side)
            .collect()
    }

    /// After openings were re-seated: those in `sides` measure from the end they did, from
    /// where they are now.
    pub(crate) fn keep_held_sides(&mut self, sides: &[(OpeningId, SegEnd)]) {
        for (o, side) in sides {
            let Some(op) = self.doc.opening(*o).cloned() else {
                continue;
            };
            let Some(host) = self.opening_host(op.wall, op.seg) else {
                continue;
            };
            let len = host.seg.length();
            let (u0, u1) = op.span_on(len);
            let at = match (&op.at, side) {
                (OpeningAt::From { end, .. }, side) if end == side => continue,
                (_, SegEnd::Start) => OpeningAt::from_start(u0),
                (_, SegEnd::End) => OpeningAt::From {
                    end: SegEnd::End,
                    offset: len - u1,
                    expr: None,
                },
            };
            let _ = self.doc.set_opening(*o, Opening { at, ..op });
        }
    }

    /// A width dimension takes over the expression its opening's width comes from.
    fn take_width_expression(&mut self, id: ConstraintId) {
        if let Some(OpeningHeld::Width(o)) = self.opening_dimension(id)
            && let Some(expr) = self.doc.opening(o).and_then(|op| op.width_expr.clone())
            && self.doc.expression(id).is_none()
        {
            self.doc.set_expression(id, Some(expr));
        }
    }

    /// Type a value (a length, or an expression of variables) into a dimension that holds an
    /// opening: the opening moves, or its cut is resized, to suit. One undo step; refused,
    /// with nothing changed, where the wall has no room for it.
    pub(crate) fn type_opening_dimension(
        &mut self,
        id: ConstraintId,
        text: &str,
    ) -> Result<(), EditError> {
        let v = self.evaluate_text(text, drift_core::Kind::Length)?;
        let expr = (!v.references.is_empty()).then(|| v.text.clone());
        self.set_opening_dimension(id, v.value, expr)
    }

    /// [`type_opening_dimension`](Self::type_opening_dimension) with the value worked out.
    pub(crate) fn set_opening_dimension(
        &mut self,
        id: ConstraintId,
        value: f64,
        expr: Option<String>,
    ) -> Result<(), EditError> {
        let Some(c) = self.doc.constraint(id).copied() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        let wanted = c.with_value(value);
        if !wanted.value_is_valid() {
            return Err(EditError::Invalid("It must be more than zero".into()));
        }
        if c == wanted && self.doc.expression(id) == expr.as_deref() {
            return Ok(());
        }
        self.doc.begin();
        self.doc.set_expression(id, expr);
        let set = self
            .doc
            .set_constraint(id, wanted)
            .map_err(|e| e.to_string())
            .and_then(|()| self.settle_opening_holds());
        if let Err(why) = set {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(why));
        }
        if !self.commit("Change dimension") {
            return Err(EditError::Conflict);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "opening_dims_tests.rs"]
mod tests;
