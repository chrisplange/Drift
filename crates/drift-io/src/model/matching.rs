//! Which curve of a view drawn again is which of the view as it was: by where they are, what
//! they are and which side of them the model is on. In four steps, each with what the ones
//! before it left: what is the same; what is on the same line or circle; what joins what is
//! known already; and what has changed its size or moved whole. Two that could each be it are
//! neither: a dimension that is lost is said to be, one on the wrong edge isn't.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::TAU;

use drift_core::{CurveOrigin, DVec2, Shape};

use super::Ink;

/// A curve to match.
#[derive(Clone, Copy)]
pub(super) struct Curve<'a> {
    pub shape: Shape,
    pub ink: Ink,
    pub origin: &'a CurveOrigin,
}

/// Which parts of the model as it was are which of the model as it is: by name, since that is
/// all that lasts.
pub(super) struct Parts {
    /// For each one there was, which it is now.
    now: Vec<Option<u32>>,
    /// Whether each one there is was there before.
    known: Vec<bool>,
}

impl Parts {
    pub fn new(old: &[String], new: &[String]) -> Self {
        let place: HashMap<&str, u32> = new.iter().map(String::as_str).zip(0..).collect();
        let was: HashSet<&str> = old.iter().map(String::as_str).collect();
        Self {
            now: old.iter().map(|n| place.get(&**n).copied()).collect(),
            known: new.iter().map(|n| was.contains(&**n)).collect(),
        }
    }

    /// Whether a curve of these parts may be one of those now: one has to be of both, unless
    /// each is of one the other model doesn't have, which may have been given another name.
    fn may_be(&self, old: &[u32], new: &[u32]) -> bool {
        if old.is_empty() || new.is_empty() {
            return true;
        }
        let now = |p: &u32| self.now.get(*p as usize).copied().flatten();
        let known = |p: &u32| self.known.get(*p as usize).copied().unwrap_or(false);
        old.iter().filter_map(now).any(|p| new.contains(&p))
            || (old.iter().any(|p| now(p).is_none()) && new.iter().any(|p| !known(p)))
    }
}

/// More pairs than this aren't gone through: it would take longer than anyone waits. What
/// isn't the same is then taken for gone.
const MOST_PAIRS: usize = 40_000_000;

/// Nor are more than this of one kind looked at for how they moved.
const MOST_ALIKE: usize = 200;

/// How many of `old` are there as they were. (What tells how a changed model is laid over what
/// it was.)
pub(super) fn count_same(old: &[Curve], new: &[Curve], parts: &Parts, t: f64) -> usize {
    let mut m = Matching::new(old, new, parts, t);
    m.same();
    m.of.iter().flatten().count()
}

/// For each of `old`, which of `new` it is now. `t` is how far apart what is in one place may
/// be.
pub(super) fn matched(old: &[Curve], new: &[Curve], parts: &Parts, t: f64) -> Vec<Option<usize>> {
    let mut m = Matching::new(old, new, parts, t);
    m.same();
    let left = m.of.iter().filter(|o| o.is_none()).count();
    if left.saturating_mul(old.len() + new.len()) <= MOST_PAIRS {
        m.in_place();
        m.by_ends();
        m.resized();
        m.moved();
        // (What was found moved tells of what joins it.)
        m.by_ends();
    }
    m.of
}

struct Matching<'a> {
    old: &'a [Curve<'a>],
    new: &'a [Curve<'a>],
    parts: &'a Parts,
    t: f64,
    of: Vec<Option<usize>>,
    taken: Vec<bool>,
}

/// The ends of a curve that has any.
fn ends(shape: &Shape) -> Option<[DVec2; 2]> {
    match *shape {
        Shape::Line { a, b } => Some([a, b]),
        Shape::Bezier { p } => Some([p[0], p[3]]),
        Shape::Arc { sweep, .. } => Some([0.0, sweep].map(|t| shape.point_at(t))),
        Shape::Ellipse { sweep, .. } if sweep < TAU - 1e-9 => {
            Some([0.0, sweep].map(|t| shape.point_at(t)))
        }
        _ => None,
    }
}

/// Where a curve is looked up by.
fn middle(shape: &Shape) -> DVec2 {
    match *shape {
        Shape::Point(p) => p,
        Shape::Line { a, b } => a.midpoint(b),
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => center,
        Shape::Bezier { p } => p[0].midpoint(p[3]),
    }
}

/// A round's center, its longer axis (pointing right or up) and its shorter radius.
fn round(shape: &Shape) -> Option<(DVec2, DVec2, f64)> {
    match *shape {
        Shape::Circle { center, radius } | Shape::Arc { center, radius, .. } => {
            Some((center, DVec2::new(radius, 0.0), radius))
        }
        Shape::Ellipse {
            center,
            major,
            minor,
            ..
        } => {
            let back = major.x < -1e-9 * major.length() || (major.x.abs() <= 1e-9 && major.y < 0.0);
            Some((center, if back { -major } else { major }, minor))
        }
        _ => None,
    }
}

/// Where round itself a round begins, and how far it goes.
fn sweep(shape: &Shape) -> (f64, f64) {
    match *shape {
        Shape::Arc { start, sweep, .. } => (start, sweep),
        Shape::Ellipse {
            major,
            start,
            sweep,
            ..
        } => {
            let back = round(shape).is_some_and(|(_, m, _)| m != major);
            (if back { start + TAU / 2.0 } else { start }, sweep)
        }
        _ => (0.0, TAU),
    }
}

/// How much of a turn two stretches of one round share.
fn shared_sweep(a: &Shape, b: &Shape) -> f64 {
    let ((s, sweep_a), (t, sweep_b)) = (sweep(a), sweep(b));
    let from = (t - s).rem_euclid(TAU);
    let over = |from: f64| (from + sweep_b).min(sweep_a) - from.max(0.0);
    over(from).max(0.0) + over(from - TAU).max(0.0)
}

/// Whether two curves are one, to within `t`, whichever way round either is drawn.
pub fn same_curve(a: &Shape, b: &Shape, t: f64) -> bool {
    let near = |p: DVec2, q: DVec2| p.distance(q) <= t;
    match (a, b) {
        (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => {
            (near(*p, *r) && near(*q, *s)) || (near(*p, *s) && near(*q, *r))
        }
        (Shape::Bezier { p }, Shape::Bezier { p: q }) => {
            p.iter().zip(q).all(|(p, q)| near(*p, *q))
                || p.iter().rev().zip(q).all(|(p, q)| near(*p, *q))
        }
        _ => {
            one_round(a, b, t)
                && match (ends(a), ends(b)) {
                    (Some([p, q]), Some([r, s])) => near(p, r) && near(q, s),
                    (None, None) => true,
                    _ => false,
                }
        }
    }
}

/// Whether two rounds are on one circle or ellipse.
fn one_round(a: &Shape, b: &Shape, t: f64) -> bool {
    let (Some((c, m, n)), Some((d, o, p))) = (round(a), round(b)) else {
        return false;
    };
    c.distance(d) <= t && m.distance(o) <= t && (n - p).abs() <= t
}

impl<'a> Matching<'a> {
    fn new(old: &'a [Curve<'a>], new: &'a [Curve<'a>], parts: &'a Parts, t: f64) -> Self {
        Self {
            old,
            new,
            parts,
            t,
            of: vec![None; old.len()],
            taken: vec![false; new.len()],
        }
    }

    fn take(&mut self, i: usize, j: usize) {
        self.of[i] = Some(j);
        self.taken[j] = true;
    }

    /// Whether the two may be one curve, by what they are of the model.
    fn may_be(&self, a: &Curve, b: &Curve) -> bool {
        let (o, n) = (a.origin, b.origin);
        let mut beside = n.beside;
        if let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) = (a.shape, b.shape)
            && (q - p).dot(s - r) < 0.0
        {
            beside = CurveOrigin::turned(beside);
        }
        (o.beside == 0 || beside == 0 || o.beside & beside != 0)
            && self.parts.may_be(&o.parts, &n.parts)
    }

    /// Take pairs, the best first: each as (how good, old, new). Of those as good, the ones that
    /// come first.
    fn take_best(&mut self, mut pairs: Vec<(f64, usize, usize)>) {
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        for (_, i, j) in pairs {
            if self.of[i].is_none() && !self.taken[j] {
                self.take(i, j);
            }
        }
    }

    // ----- What is as it was -----------------------------------------------------------------

    fn same(&mut self) {
        let cell = |p: DVec2| {
            let c = p / (self.t * 4.0);
            (c.x.floor() as i64, c.y.floor() as i64)
        };
        let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (j, c) in self.new.iter().enumerate() {
            at.entry(cell(middle(&c.shape))).or_default().push(j);
        }
        let mut pairs = Vec::new();
        for (i, a) in self.old.iter().enumerate() {
            let (x, y) = cell(middle(&a.shape));
            let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy)));
            let near =
                around.filter_map(|(dx, dy)| at.get(&(x.saturating_add(dx), y.saturating_add(dy))));
            for &j in near.flatten() {
                let b = &self.new[j];
                if same_curve(&a.shape, &b.shape, self.t) && self.may_be(a, b) {
                    pairs.push((f64::from(u8::from(a.ink == b.ink)), i, j));
                }
            }
        }
        self.take_best(pairs);
    }

    // ----- What is on the same line or circle ------------------------------------------------

    /// How much of the one the other is along, where both are on one line or round. (An edge may
    /// be longer now, or come in two: either half is still where it was.)
    fn shared(&self, a: &Shape, b: &Shape) -> f64 {
        if let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) = (*a, *b) {
            // (By the longer, whose way is the surer.)
            let (p, q, r, s) = if p.distance(q) >= r.distance(s) {
                (p, q, r, s)
            } else {
                (r, s, p, q)
            };
            let along = (q - p).normalize_or_zero();
            let off = |x: DVec2| along.perp_dot(x - p).abs();
            if along == DVec2::ZERO || off(r) > self.t || off(s) > self.t {
                return 0.0;
            }
            let (from, to) = (along.dot(r - p), along.dot(s - p));
            let over = from.max(to).min(p.distance(q)) - from.min(to).max(0.0);
            // (Something else may lie across where an edge was. The edge itself kept an end, or
            // nearly all of its length.)
            let kept = |x: DVec2| x.distance(p).min(x.distance(q)) <= self.t;
            let it = kept(r) || kept(s) || over > p.distance(q) * 0.8;
            return if over > self.t && it { over } else { 0.0 };
        }
        match round(a) {
            Some((_, _, minor)) if one_round(a, b, self.t) => {
                let over = shared_sweep(a, b) * minor;
                if over > self.t { over } else { 0.0 }
            }
            _ => 0.0,
        }
    }

    fn in_place(&mut self) {
        for any_ink in [false, true] {
            let pairs = self.pairs(|a, b| {
                let over = self.shared(&a.shape, &b.shape);
                (over > 0.0 && (any_ink || a.ink == b.ink)).then_some(over)
            });
            self.take_best(pairs);
        }
    }

    /// The pairs of what is left that `good` says are any, and how good.
    fn pairs(&self, good: impl Fn(&Curve, &Curve) -> Option<f64>) -> Vec<(f64, usize, usize)> {
        let left: Vec<usize> = (0..self.new.len()).filter(|j| !self.taken[*j]).collect();
        let mut pairs = Vec::new();
        for i in (0..self.old.len()).filter(|i| self.of[*i].is_none()) {
            for &j in &left {
                let (a, b) = (&self.old[i], &self.new[j]);
                if let Some(good) = good(a, b).filter(|_| self.may_be(a, b)) {
                    pairs.push((good, i, j));
                }
            }
        }
        pairs
    }

    // ----- What joins what is known ----------------------------------------------------------

    /// Each curve that is known says where its ends went. A curve between two ends that are
    /// known is the one between them now; with one, it is the only one that goes off from there
    /// the same way.
    fn by_ends(&mut self) {
        let mut old_at = Corners::new(self.t);
        let mut new_at = Corners::new(self.t);
        let old_ends = old_at.of(self.old);
        let new_ends = new_at.of(self.new);
        // The corners each curve there is now ends at, to find those from one.
        let mut from: HashMap<usize, Vec<usize>> = HashMap::new();
        for (j, e) in new_ends.iter().enumerate() {
            for c in e.iter().flatten() {
                from.entry(*c).or_default().push(j);
            }
        }
        loop {
            let went = self.corners_went(&old_ends, &new_ends, &old_at, &new_at);
            let mut found: Vec<(usize, usize)> = Vec::new();
            for i in (0..self.old.len()).filter(|i| self.of[*i].is_none()) {
                let Some([p, q]) = old_ends[i] else { continue };
                let a = &self.old[i];
                let known = [went.get(&p), went.get(&q)];
                let mut could: Vec<usize> = Vec::new();
                for (k, c) in known.iter().enumerate() {
                    let Some(c) = c else { continue };
                    for &j in from.get(*c).into_iter().flatten() {
                        let b = &self.new[j];
                        if self.taken[j] || !self.may_be(a, b) || !alike(&a.shape, &b.shape) {
                            continue;
                        }
                        let Some([r, s]) = new_ends[j] else { continue };
                        let fits = match known {
                            [Some(p), Some(q)] => {
                                ((r, s) == (*p, *q) && turned_little(&a.shape, &b.shape, false))
                                    || ((r, s) == (*q, *p)
                                        && turned_little(&a.shape, &b.shape, true))
                            }
                            _ => {
                                let back = if k == 0 { r != **c } else { s != **c };
                                one_way(&a.shape, &b.shape, back)
                            }
                        };
                        if fits && !could.contains(&j) {
                            could.push(j);
                        }
                    }
                }
                if could.len() > 1 {
                    could.retain(|j| self.new[*j].ink == a.ink);
                }
                if let [j] = could[..] {
                    found.push((i, j));
                }
            }
            // One that two could be is neither.
            let mut times: HashMap<usize, usize> = HashMap::new();
            for (_, j) in &found {
                *times.entry(*j).or_default() += 1;
            }
            found.retain(|(_, j)| times[j] == 1);
            if found.is_empty() {
                return;
            }
            for (i, j) in found {
                self.take(i, j);
            }
        }
    }

    /// Where each corner the known curves end at went, where they agree. One that is still a
    /// corner of the same curve stays.
    fn corners_went(
        &self,
        old_ends: &[Option<[usize; 2]>],
        new_ends: &[Option<[usize; 2]>],
        old_at: &Corners,
        new_at: &Corners,
    ) -> HashMap<usize, usize> {
        let mut went: HashMap<usize, BTreeMap<usize, usize>> = HashMap::new();
        let mut stay: HashMap<usize, usize> = HashMap::new();
        for (i, j) in self
            .of
            .iter()
            .enumerate()
            .filter_map(|(i, j)| Some((i, (*j)?)))
        {
            let (Some([p, q]), Some([mut r, mut s])) = (old_ends[i], new_ends[j]) else {
                continue;
            };
            if turned(&self.old[i].shape, &self.new[j].shape) {
                std::mem::swap(&mut r, &mut s);
            }
            for (was, is) in [(p, r), (q, s)] {
                if old_at.places[was].distance(new_at.places[is]) <= self.t {
                    stay.insert(was, is);
                }
                *went.entry(was).or_default().entry(is).or_default() += 1;
            }
        }
        let agreed = went
            .into_iter()
            .filter_map(|(was, to)| match stay.get(&was) {
                Some(is) => Some((was, *is)),
                None if to.len() == 1 => to.into_keys().next().map(|is| (was, is)),
                None => None,
            });
        agreed.collect()
    }

    // ----- What has another size, or has moved -----------------------------------------------

    /// A round of another size about the same middle, where there is one there and there was. (Not
    /// past one between the two that is still there: a flange isn't the shaft it is on.)
    fn resized(&mut self) {
        for whole in [true, false] {
            let pairs = self.pairs(|a, b| {
                let (c, m, _) = round(&a.shape)?;
                let (d, o, _) = round(&b.shape)?;
                let level = m.normalize_or_zero().perp_dot(o.normalize_or_zero()).abs() < 1e-4;
                let both = ends(&a.shape).is_none() && ends(&b.shape).is_none();
                let there = a.ink == b.ink && c.distance(d) <= self.t && level && both == whole;
                (there && !self.between(c, (m.length(), o.length()))).then_some(0.0)
            });
            self.take_lone(&pairs);
        }
    }

    /// Whether a round that is known has its middle here and a size between these two.
    fn between(&self, middle: DVec2, (a, b): (f64, f64)) -> bool {
        self.of.iter().flatten().any(|j| {
            round(&self.new[*j].shape).is_some_and(|(c, m, _)| {
                let r = m.length();
                c.distance(middle) <= self.t && r > a.min(b) && r < a.max(b)
            })
        })
    }

    /// Take the pairs neither of which is in another.
    fn take_lone(&mut self, pairs: &[(f64, usize, usize)]) {
        let mut times: HashMap<(bool, usize), usize> = HashMap::new();
        for (_, i, j) in pairs {
            *times.entry((false, *i)).or_default() += 1;
            *times.entry((true, *j)).or_default() += 1;
        }
        for (_, i, j) in pairs {
            if times[&(false, *i)] == 1 && times[&(true, *j)] == 1 {
                self.take(*i, *j);
            }
        }
    }

    /// What is of one size and lies one way, but elsewhere: where all there are of a kind moved
    /// alike, and there is one such move only. It has to be less than half of what there is to
    /// any other of the kind, which didn't move.
    fn moved(&mut self) {
        let pairs = self
            .pairs(|a, b| (a.ink == b.ink && self.of_a_size(&a.shape, &b.shape)).then_some(0.0));
        let mut to: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (_, i, j) in pairs {
            to.entry(i).or_default().push(j);
        }
        // Those that could each be the same ones are of a kind.
        let mut kinds: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
        for (i, new) in to {
            kinds.entry(new).or_default().push(i);
        }
        // (No curve there is now may be of two of them.)
        let mut times: HashMap<usize, usize> = HashMap::new();
        for j in kinds.keys().flatten() {
            *times.entry(*j).or_default() += 1;
        }
        let mut found: Vec<(DVec2, Vec<usize>, Vec<usize>)> = Vec::new();
        for (new, old) in kinds {
            if new.len() != old.len() || new.len() > MOST_ALIKE || new.iter().any(|j| times[j] > 1)
            {
                continue;
            }
            let from = |i: usize| middle(&self.old[i].shape);
            let there = |j: usize| middle(&self.new[j].shape);
            let mut moves = new.iter().filter_map(|j| {
                let by = there(*j) - from(old[0]);
                let went = |i: &usize| {
                    let mut near = new.iter();
                    near.find(|j| there(**j).distance(from(*i) + by) <= self.t * 2.0)
                };
                let went: Option<Vec<usize>> = old.iter().map(|i| went(i).copied()).collect();
                Some((by, went?))
            });
            let (Some((by, went)), None) = (moves.next(), moves.next()) else {
                continue;
            };
            let clear = old.iter().zip(&went).all(|(i, j)| {
                let (a, b) = (&self.old[*i], &self.new[*j]);
                let far = |x: &Curve, y: &Curve| {
                    let d = middle(&x.shape).distance(middle(&y.shape));
                    !self.of_a_size(&x.shape, &y.shape)
                        || !self.may_be(x, y)
                        || d > by.length() * 2.0 + self.t
                };
                let was = self
                    .old
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !old.contains(k));
                let is = self
                    .new
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| !new.contains(k));
                was.into_iter().all(|(_, x)| far(x, b) && far(a, x))
                    && is.into_iter().all(|(_, x)| far(x, b) && far(a, x))
            });
            if clear {
                found.push((by, old, went));
            }
        }
        // (A lone line may only happen to be as long as one elsewhere. What moves has more to it,
        // which all went the same way: but a whole circle is enough by itself.)
        let alike = |by: DVec2| {
            let all = found
                .iter()
                .filter(|(b, ..)| b.distance(by) <= self.t * 2.0);
            let all: Vec<&Shape> = all
                .flat_map(|(_, old, _)| old.iter().map(|i| &self.old[*i].shape))
                .collect();
            // (Pieces of one line are one: what hides the rest of it hides it of another too.)
            all.iter().any(|s| !on_one_line(all[0], s, self.t))
        };
        let sure = found.iter().filter(|(by, old, _)| {
            let whole = |i: &usize| {
                let shape = &self.old[*i].shape;
                round(shape).is_some() && ends(shape).is_none()
            };
            old.iter().all(whole) || alike(*by)
        });
        let sure: Vec<(usize, usize)> = sure
            .flat_map(|(_, old, went)| old.iter().copied().zip(went.iter().copied()))
            .collect();
        for (i, j) in sure {
            self.take(i, j);
        }
    }

    /// Whether two curves would be the same if the one were moved.
    fn of_a_size(&self, a: &Shape, b: &Shape) -> bool {
        match (*a, *b) {
            (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => {
                let (v, w) = (q - p, s - r);
                v.distance(w) <= self.t || v.distance(-w) <= self.t
            }
            (Shape::Bezier { p }, Shape::Bezier { p: q }) => {
                let by = q[0] - p[0];
                p.iter().zip(q).all(|(p, q)| p.distance(q - by) <= self.t)
            }
            _ => match (round(a), round(b)) {
                (Some((_, m, n)), Some((_, o, p))) => {
                    let ((s, over), (t, over_too)) = (sweep(a), sweep(b));
                    let turn = (t - s + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
                    let whole = over >= TAU - 1e-9 && over_too >= TAU - 1e-9;
                    m.distance(o) <= self.t
                        && (n - p).abs() <= self.t
                        && (over - over_too).abs() * n <= self.t
                        && (whole || turn.abs() * n <= self.t)
                }
                _ => false,
            },
        }
    }
}

/// Whether two lines are along one.
fn on_one_line(a: &Shape, b: &Shape, t: f64) -> bool {
    let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) = (*a, *b) else {
        return false;
    };
    let way = (q - p).normalize_or_zero();
    [r, s].iter().all(|x| way.perp_dot(*x - p).abs() <= t * 2.0)
}

/// Whether two are of one kind: a round may be drawn whole or in part.
fn alike(a: &Shape, b: &Shape) -> bool {
    let kind = |s: &Shape| match s {
        Shape::Point(_) => 0,
        Shape::Line { .. } => 1,
        Shape::Circle { .. } | Shape::Arc { .. } => 2,
        Shape::Ellipse { .. } => 3,
        Shape::Bezier { .. } => 4,
    };
    kind(a) == kind(b)
}

/// Whether two that are one curve run opposite ways.
pub fn turned(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => (*q - *p).dot(*s - *r) < 0.0,
        (Shape::Bezier { p }, Shape::Bezier { p: q }) => {
            p[0].distance(q[3]) + p[3].distance(q[0]) < p[0].distance(q[0]) + p[3].distance(q[3])
        }
        _ => false,
    }
}

/// Whether a curve between two corners that are known, `back` if it now runs from the other,
/// may be the one there was: a slope may be steeper now, but a line across it is another. (Its
/// ends needn't be corners of the model. A line that goes behind something ends where that
/// begins, and that may have gone elsewhere.)
fn turned_little(a: &Shape, b: &Shape, back: bool) -> bool {
    let (Some([p, q]), Some([r, s])) = (ends(a), ends(b)) else {
        return false;
    };
    let (v, w) = (q - p, if back { r - s } else { s - r });
    v.dot(w) > v.length() * w.length() * std::f64::consts::FRAC_1_SQRT_2
}

/// Whether two lines from one corner go off the same way; `back`: the one now runs the other
/// way. (Of rounds and free curves too much may have changed to tell.)
fn one_way(a: &Shape, b: &Shape, back: bool) -> bool {
    let (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) = (a, b) else {
        return false;
    };
    let (v, w) = ((*q - *p).normalize_or_zero(), (*s - *r).normalize_or_zero());
    let w = if back { -w } else { w };
    v.dot(w) > 0.0 && v.perp_dot(w).abs() < 1e-4
}

/// Places curves end at, those within a tolerance one.
struct Corners {
    t: f64,
    places: Vec<DVec2>,
    at: HashMap<(i64, i64), Vec<usize>>,
}

impl Corners {
    fn new(t: f64) -> Self {
        Self {
            t,
            places: Vec::new(),
            at: HashMap::new(),
        }
    }

    fn of(&mut self, curves: &[Curve]) -> Vec<Option<[usize; 2]>> {
        let ends = curves.iter().map(|c| ends(&c.shape));
        ends.map(|e| e.map(|e| e.map(|p| self.corner(p)))).collect()
    }

    fn corner(&mut self, p: DVec2) -> usize {
        let c = p / (self.t * 2.0);
        let (x, y) = (c.x.floor() as i64, c.y.floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let there = self.at.get(&(x.saturating_add(dx), y.saturating_add(dy)));
                let near = |k: &&usize| self.places[**k].distance(p) <= self.t;
                if let Some(k) = there.into_iter().flatten().find(near) {
                    return *k;
                }
            }
        }
        self.places.push(p);
        let k = self.places.len() - 1;
        self.at.entry((x, y)).or_default().push(k);
        k
    }
}
