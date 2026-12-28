//! Writing arrays into a document (#874): the copies of each array's source, as entities,
//! block copies and fills recorded by key in its [`ArrayMade`], so regenerating updates the
//! same ones. What is unchanged isn't touched, so a commit journals only what an edit
//! changed. Offsets ([`crate::offsets::regen`]) set the pattern.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{
    Array, ArrayBase, ArrayId, ArrayLayout, ArrayMade, ArrayTie, ArrayTies, DVec2, Document,
    EntityId, EntityKind, Fill, FillId, FillKind, Instance, InstanceId, Path, PathId, PathPlaces,
    PathSizing, Placement, Shape, Step, Steps, tolerance,
};

/// What a regeneration did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Why an array isn't as asked (it keeps what it had).
    pub notices: Vec<String>,
    /// Curves, points and block copies that were changed, made and removed.
    pub rebuilt: usize,
    pub created: usize,
    pub deleted: usize,
    /// The arrays that couldn't be made.
    pub unmade: Vec<ArrayId>,
}

/// Regenerate every array of `doc`, inside its open transaction or outside one.
pub fn regenerate(doc: &mut Document) -> Report {
    let ids: BTreeSet<ArrayId> = doc.arrays().map(|(id, _)| id).collect();
    regenerate_some(doc, &ids)
}

/// [`regenerate`] for the arrays in `ids` only. One that can't be made keeps what it had.
pub fn regenerate_some(doc: &mut Document, ids: &BTreeSet<ArrayId>) -> Report {
    let mut report = Report::default();
    let filled = Filled::of(doc, ids);
    for &id in ids {
        if let Some(a) = doc.array(id).cloned() {
            regenerate_one(doc, id, a, &filled, &mut report);
        }
    }
    report
}

/// The shapes an array's source is drawn with.
fn source_shapes(doc: &Document, a: &Array) -> Vec<Shape> {
    a.source
        .iter()
        .filter_map(|c| doc.shape(*c))
        .chain(
            a.blocks
                .iter()
                .flat_map(|i| doc.instance_shown(*i))
                .map(|b| b.shape),
        )
        .collect()
}

/// How long `shapes` are together along the unit direction `along`.
fn extent(shapes: &[Shape], along: DVec2) -> f64 {
    let turned = Placement::from_axes(DVec2::ZERO, DVec2::new(along.x, -along.y), false);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for s in shapes {
        let b = turned.shape(s).bounds();
        lo = lo.min(b.min.x);
        hi = hi.max(b.max.x);
    }
    (hi - lo).max(0.0)
}

/// How far `shapes` go from `from` against the unit direction `way`, and along it.
pub fn reach(shapes: impl Iterator<Item = Shape>, from: DVec2, way: DVec2) -> (f64, f64) {
    let turned = Placement::from_axes(DVec2::ZERO, DVec2::new(way.x, -way.y), false);
    let at = turned.apply(from).x;
    let (mut back, mut on) = (0.0_f64, 0.0_f64);
    for s in shapes {
        let b = turned.shape(&s).bounds();
        back = back.max(at - b.min.x);
        on = on.max(b.max.x - at);
    }
    (back, on)
}

/// The array's layout worked out for its source as it is now, or why it can't be made.
pub fn steps(doc: &Document, a: &Array) -> Result<Steps, String> {
    if let ArrayLayout::Path {
        path,
        reverse,
        sizing,
        align,
    } = &a.layout
    {
        let base = base_point(doc, a).ok_or("it has nothing to copy")?;
        let on = PathWalk::new(doc, path, *reverse, base).ok_or("it has no path")?;
        return on.steps(base, sizing, *align);
    }
    a.layout
        .steps(|along| extent(&source_shapes(doc, a), along))
}

/// The array's ties that hold: to points there are, of what its layout has.
pub fn live_ties(doc: &Document, a: &Array) -> ArrayTies {
    let (mut ties, mut layout) = (a.ties, a.layout.clone());
    for (tie, to) in ties.each_mut() {
        *to = to.filter(|p| doc.point(*p).is_ok() && layout.tied_mut(tie).is_some());
    }
    ties
}

/// The array's layout with what its ties set where their points are now. The numbers are
/// plain ones: a tie comes instead of an expression.
pub fn tied_layout(doc: &Document, a: &Array) -> ArrayLayout {
    let mut layout = a.layout.clone();
    let mut ties = live_ties(doc, a);
    if ties == ArrayTies::default() {
        return layout;
    }
    let base = base_point(doc, a);
    for (tie, to) in ties.each_mut() {
        let Some(at) = to.and_then(|p| doc.point(p).ok()) else {
            continue;
        };
        // (The second direction's angle is from the first, which is set by now.)
        let first = match (&layout, tie) {
            (ArrayLayout::Linear { direction, .. }, ArrayTie::Across) => direction.value,
            _ => 0.0,
        };
        let Some([one, two]) = layout.tied_mut(tie) else {
            continue;
        };
        if tie == ArrayTie::Center {
            (*one, *two) = (at.x.into(), at.y.into());
        } else if let Some(way) = base.map(|b| at - b) {
            one.expr = None;
            if way != DVec2::ZERO {
                let degrees =
                    180.0 - (180.0 - way.to_angle().to_degrees() + first).rem_euclid(360.0);
                let degrees = (degrees * 1e9).round() / 1e9;
                // (The same way said otherwise, 270° for -90°, stays.)
                let off = (degrees - one.value).rem_euclid(360.0);
                if off.min(360.0 - off) > 1e-8 {
                    *one = degrees.into();
                }
            }
            *two = way.length().into();
        }
    }
    layout
}

/// A path as an array goes along it.
pub struct PathWalk(crate::walk::Walk);

impl PathWalk {
    /// The walk along the curves `path` as they are now (see [`path_run`]), or None if none is
    /// left.
    pub fn new(doc: &Document, path: &[EntityId], reverse: bool, base: DVec2) -> Option<Self> {
        let Run {
            curves: mut chain,
            closed,
        } = path_run(doc, path, base)?;
        if reverse {
            chain.reverse();
            for (_, forward) in &mut chain {
                *forward = !*forward;
            }
        }
        crate::walk::Walk::new(doc, &chain, closed).map(Self)
    }

    /// How much of it there is from where it is nearest `base` on.
    pub fn room(&self, base: DVec2) -> f64 {
        if self.0.is_closed() {
            self.0.length()
        } else {
            self.0.length() - self.0.nearest(base)
        }
    }

    /// How far along it, from where it is nearest `base`, it is nearest `to`.
    pub fn between(&self, base: DVec2, to: DVec2) -> f64 {
        let far = self.0.nearest(to) - self.0.nearest(base);
        if self.0.is_closed() {
            far.rem_euclid(self.0.length())
        } else {
            far.max(0.0)
        }
    }

    fn steps(&self, base: DVec2, sizing: &PathSizing, align: bool) -> Result<Steps, String> {
        let walk = &self.0;
        let from = walk.nearest(base);
        let (count, step) = sizing.places(self.room(base), walk.is_closed())?;
        let (start, way) = walk.at(from);
        let at = (1..count)
            .map(|k| {
                let (at, on) = walk.at(from + step * f64::from(k));
                let turn = if align {
                    let degrees = way.angle_to(on).to_degrees();
                    (degrees * 1e9).round() / 1e9
                } else {
                    0.0
                };
                (at, turn)
            })
            .collect();
        let path = Step::Path(std::sync::Arc::new(PathPlaces { from: start, at }));
        Ok(Steps::row(count, path))
    }
}

/// How far apart along its path the places of `a` are, if it goes along one.
pub fn path_step(doc: &Document, a: &Array) -> Option<f64> {
    let ArrayLayout::Path {
        path,
        reverse,
        sizing,
        ..
    } = &a.layout
    else {
        return None;
    };
    let base = base_point(doc, a)?;
    let on = PathWalk::new(doc, path, *reverse, base)?;
    let room = on.room(base);
    let (_, step) = sizing.places(room, on.0.is_closed()).ok()?;
    Some(step)
}

/// Curves joined end to end, each with whether it is walked as stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub curves: Vec<(EntityId, bool)>,
    pub closed: bool,
}

/// The runs that the curves of `list` make, joined where they share an end, whatever else in
/// the drawing is joined to them; `kind` says what each is (none: it is gone). A list in the
/// order its curves come is one run, walked in that order.
pub fn runs(list: &[EntityId], kind: impl Fn(EntityId) -> Option<EntityKind>) -> Vec<Run> {
    let list: Vec<(EntityId, Option<[EntityId; 2]>)> = (list.iter())
        .filter_map(|c| kind(*c).filter(|k| !k.is_point()).map(|k| (*c, k.ends())))
        .collect();
    let mut used = BTreeSet::new();
    let mut out = Vec::new();
    for (i, &(seed, ends)) in list.iter().enumerate() {
        if !used.insert(seed) {
            continue;
        }
        let Some([a, b]) = ends else {
            out.push(Run {
                curves: vec![(seed, true)],
                closed: true,
            });
            continue;
        };
        // (Towards the next one listed.)
        let after = |k: usize| list.get(i + k).and_then(|(_, ends)| *ends);
        let forward = match after(1) {
            // (It joins both ends: which way round, the one after it says, where the path
            // crosses its own corner.)
            Some(n) if n.contains(&a) && n.contains(&b) => {
                !after(2).is_some_and(|n| n.contains(&b) && !n.contains(&a))
            }
            Some(n) => !n.contains(&a),
            None => true,
        };
        let (mut front, mut back) = if forward { (a, b) } else { (b, a) };
        let mut curves = std::collections::VecDeque::from([(seed, forward)]);
        // The next curve at `at`, whether it starts there, and its other end.
        let mut on = |at: EntityId| {
            let (c, [a, b]) = (list.iter())
                .filter_map(|(c, ends)| Some((*c, (*ends)?)))
                .find(|(c, ends)| ends.contains(&at) && !used.contains(c))?;
            used.insert(c);
            Some((c, a == at, if a == at { b } else { a }))
        };
        // (Through a corner it has been at before, as long as there is more of the list.)
        while let Some((c, starts, end)) = on(back) {
            curves.push_back((c, starts));
            back = end;
        }
        while let Some((c, starts, end)) = on(front) {
            curves.push_front((c, !starts));
            front = end;
        }
        out.push(Run {
            closed: front == back,
            curves: curves.into(),
        });
    }
    out
}

/// Of the runs an array's path makes (one, but for a file made by hand or in the middle of an
/// edit), the one nearest its base point.
pub fn path_run(doc: &Document, path: &[EntityId], base: DVec2) -> Option<Run> {
    let off = |r: &Run| {
        (r.curves.iter())
            .filter_map(|(c, _)| doc.shape(*c))
            .map(|s| crate::nearest_point(&s, base).distance(base))
            .fold(f64::INFINITY, f64::min)
    };
    let mut best: Option<(f64, Run)> = None;
    for r in runs(path, |c| doc.get(c).map(|e| e.kind)) {
        let off = off(&r);
        if best
            .as_ref()
            .is_none_or(|(b, _)| off < b - tolerance::same(*b))
        {
            best = Some((off, r));
        }
    }
    best.map(|(_, r)| r)
}

/// The curves joined end to end with `on`, in order, as far as there is one way to go: not to
/// those `skip` says, which are as if they weren't there.
pub fn path_through(
    doc: &Document,
    on: EntityId,
    skip: impl Fn(EntityId) -> bool,
) -> Vec<EntityId> {
    let mut out = std::collections::VecDeque::from([on]);
    let mut had = std::collections::HashSet::from([on]);
    let Some([first, last]) = doc.get(on).and_then(|e| e.kind.ends()) else {
        return vec![on];
    };
    for (mut at, ahead) in [(last, true), (first, false)] {
        loop {
            let mut next = (doc.users_of(at))
                .filter(|c| !had.contains(c) && !skip(*c))
                .filter_map(|c| Some((c, doc.get(c)?.kind.ends()?)))
                .filter(|(_, ends)| ends.contains(&at));
            let (Some((c, [a, b])), None) = (next.next(), next.next()) else {
                break;
            };
            drop(next);
            had.insert(c);
            at = if a == at { b } else { a };
            if ahead {
                out.push_back(c);
            } else {
                out.push_front(c);
            }
        }
    }
    out.into()
}

/// How long the array's source is along the unit direction `along`.
pub fn source_extent(doc: &Document, a: &Array, along: DVec2) -> f64 {
    extent(&source_shapes(doc, a), along)
}

/// The middle of the box round the array's source.
pub fn middle(doc: &Document, a: &Array) -> Option<DVec2> {
    source_box(doc, a).map(|[min, max]| (min + max) * 0.5)
}

/// The corners of the box round the array's source.
pub fn source_box(doc: &Document, a: &Array) -> Option<[DVec2; 2]> {
    let mut shapes = source_shapes(doc, a).into_iter().map(|s| s.bounds());
    let first = shapes.next()?;
    let (min, max) = shapes.fold((first.min, first.max), |(lo, hi), b| {
        (lo.min(b.min), hi.max(b.max))
    });
    Some([min, max])
}

/// Where the array's base point is.
pub fn base_point(doc: &Document, a: &Array) -> Option<DVec2> {
    if let ArrayBase::Point(p) = a.base
        && let Ok(at) = doc.point(p)
    {
        return Some(at);
    }
    let from = match a.base {
        ArrayBase::Middle(d) => d,
        ArrayBase::Point(_) => DVec2::ZERO,
    };
    Some(middle(doc, a)? + from)
}

/// The base that is at `at`: the source's point there, or how far it is from the middle.
pub fn base_at(doc: &Document, a: &Array, at: DVec2) -> ArrayBase {
    let near = |p: &EntityId| {
        doc.point(*p)
            .is_ok_and(|q| q.distance(at) <= tolerance::same(at.abs().max_element()))
    };
    if let Some(p) = doc
        .defining_points(a.source.iter().copied())
        .into_iter()
        .find(near)
    {
        return ArrayBase::Point(p);
    }
    ArrayBase::Middle(middle(doc, a).map_or(DVec2::ZERO, |m| at - m))
}

/// The fills and paths wholly on the sources of the arrays being made: found once, not by
/// looking through the drawing's for each array.
struct Filled {
    fills: Vec<(FillId, Fill)>,
    paths: Vec<(PathId, Path)>,
}

impl Filled {
    fn of(doc: &Document, ids: &BTreeSet<ArrayId>) -> Self {
        let sources: BTreeSet<EntityId> = (ids.iter())
            .filter_map(|id| doc.array(*id))
            .flat_map(|a| a.source.iter().copied())
            .collect();
        let on =
            |curves: &[EntityId]| !curves.is_empty() && curves.iter().all(|c| sources.contains(c));
        if sources.is_empty() {
            return Self {
                fills: Vec::new(),
                paths: Vec::new(),
            };
        }
        Self {
            fills: (doc.fills().filter(|(_, f)| on(&f.boundary)))
                .map(|(id, f)| (id, f.clone()))
                .collect(),
            paths: (doc.paths().filter(|(_, p)| on(&p.curves)))
                .map(|(id, p)| (id, p.clone()))
                .collect(),
        }
    }
}

fn regenerate_one(
    doc: &mut Document,
    id: ArrayId,
    mut a: Array,
    filled: &Filled,
    report: &mut Report,
) {
    // 1. The source as it is now (nothing left: the prune step takes the record).
    a.source
        .retain(|c| doc.get(*c).is_some_and(|e| !e.kind.is_point()));
    a.blocks.retain(|i| doc.instance(*i).is_some());
    if a.source.is_empty() && a.blocks.is_empty() {
        return;
    }
    // (Where its ties are now. One whose point is gone lets go, the array as it was.)
    a.ties = live_ties(doc, &a);
    a.layout = tied_layout(doc, &a);
    let steps = match steps(doc, &a) {
        Ok(s) => s,
        Err(e) => {
            report
                .notices
                .push(format!("The array can't be made: {e}. It stays as it was"));
            report.unmade.push(id);
            return;
        }
    };
    let places: Vec<u32> = steps.places().filter(|k| !a.skip.contains(k)).collect();
    let old = std::mem::take(&mut a.made);
    let mut new = ArrayMade::default();
    let moved = write_curves(doc, &a, &steps, &places, &old, &mut new, report);
    write_blocks(doc, &a, &steps, &places, &old, &mut new, report);
    report.rebuilt += write_fills(doc, &a, &steps, &places, &old, &mut new, &moved, filled);

    // 2. The record first (so the prune step sees the copies that are there), then what has
    // gone.
    a.made = new;
    let gone = Gone::between(&old, &a.made);
    let _ = doc.set_array(id, a);
    for f in gone.fills {
        doc.remove_fill(f);
    }
    for p in gone.paths {
        doc.remove_path(p);
    }
    for i in gone.blocks {
        if doc.instance(i).is_some() {
            doc.remove_instance(i);
            report.deleted += 1;
        }
    }
    for (points, mut gone) in [(false, gone.curves), (true, gone.points)] {
        gone.retain(|e| doc.contains(*e) && !(points && doc.users_of(*e).next().is_some()));
        if !gone.is_empty() {
            report.deleted += gone.len();
            doc.delete(gone);
        }
    }
}

/// What an array made and makes no more.
struct Gone {
    curves: Vec<EntityId>,
    points: Vec<EntityId>,
    blocks: Vec<InstanceId>,
    fills: Vec<FillId>,
    paths: Vec<PathId>,
}

impl Gone {
    fn between(old: &ArrayMade, new: &ArrayMade) -> Self {
        fn gone<K: Ord, V: Copy + Ord>(old: &BTreeMap<K, V>, new: &BTreeMap<K, V>) -> Vec<V> {
            let kept: BTreeSet<V> = new.values().copied().collect();
            old.values()
                .copied()
                .filter(|v| !kept.contains(v))
                .collect()
        }
        Self {
            curves: gone(&old.curves, &new.curves),
            points: gone(&old.points, &new.points),
            blocks: gone(&old.blocks, &new.blocks),
            fills: gone(&old.fills, &new.fills),
            paths: gone(&old.paths, &new.paths),
        }
    }
}

/// The curves at each place; the places where one moved or is new.
fn write_curves(
    doc: &mut Document,
    a: &Array,
    steps: &Steps,
    places: &[u32],
    old: &ArrayMade,
    new: &mut ArrayMade,
    report: &mut Report,
) -> BTreeSet<u32> {
    let mut moved = BTreeSet::new();
    let points: Vec<(EntityId, DVec2)> = doc
        .defining_points(a.source.iter().copied())
        .into_iter()
        .filter_map(|p| Some((p, doc.point(p).ok()?)))
        .collect();
    for &k in places {
        let before = (report.rebuilt, report.created);
        let mut looks = 0;
        for &(p, at) in &points {
            let at = steps.point(k, at);
            let made = match old.points.get(&(k, p)).filter(|q| doc.contains(**q)) {
                Some(&q) => {
                    // (Within rounding is where it was: an arc's end is set on its circle.)
                    let near = tolerance::same(at.abs().max_element());
                    if doc.point(q).is_ok_and(|was| was.distance(at) > near) {
                        let _ = doc.set_point(q, at);
                        report.rebuilt += 1;
                    }
                    q
                }
                None => {
                    report.created += 1;
                    doc.add_point(at)
                }
            };
            new.points.insert((k, p), made);
        }
        for &of in &a.source {
            let Some(kind) = doc
                .get(of)
                .and_then(|e| on_points(e.kind, |p| new.points.get(&(k, p)).copied()))
            else {
                continue;
            };
            let kept = old
                .curves
                .get(&(k, of))
                .copied()
                .filter(|c| doc.contains(*c));
            let made = match kept {
                Some(c) => {
                    if doc.get(c).map(|e| e.kind) != Some(kind) {
                        let set = match kind {
                            EntityKind::Arc { .. } => doc.set_entity_kind_exact(c, kind),
                            _ => doc.set_entity_kind(c, kind),
                        };
                        report.rebuilt += usize::from(set.is_ok());
                    }
                    c
                }
                None => {
                    let Some(c) = add_curve(doc, kind) else {
                        continue;
                    };
                    report.created += 1;
                    c
                }
            };
            // (A look of its own goes back to the source's.)
            let look = |e: EntityId| {
                doc.get(e)
                    .map(|e| (e.style, e.layer, e.appearance, e.order))
            };
            let own_look = kept.is_some() && look(made) != look(of);
            doc.copy_look(of, made);
            looks += usize::from(own_look);
            new.curves.insert((k, of), made);
        }
        if before != (report.rebuilt, report.created) {
            moved.insert(k);
        }
        report.rebuilt += looks;
    }
    moved
}

/// `kind` on the points `to` gives for its own.
fn on_points(kind: EntityKind, to: impl Fn(EntityId) -> Option<EntityId>) -> Option<EntityKind> {
    Some(match kind {
        EntityKind::Point(_) => return None,
        EntityKind::Line { a, b } => EntityKind::Line {
            a: to(a)?,
            b: to(b)?,
        },
        EntityKind::Circle { center, radius } => EntityKind::Circle {
            center: to(center)?,
            radius,
        },
        EntityKind::Arc { center, start, end } => EntityKind::Arc {
            center: to(center)?,
            start: to(start)?,
            end: to(end)?,
        },
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => EntityKind::Ellipse {
            center: to(center)?,
            major: to(major)?,
            minor: to(minor)?,
        },
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => EntityKind::EllipseArc {
            center: to(center)?,
            major: to(major)?,
            minor: to(minor)?,
            start: to(start)?,
            end: to(end)?,
        },
        EntityKind::Bezier { a, c1, c2, b } => EntityKind::Bezier {
            a: to(a)?,
            c1: to(c1)?,
            c2: to(c2)?,
            b: to(b)?,
        },
    })
}

fn add_curve(doc: &mut Document, kind: EntityKind) -> Option<EntityId> {
    match kind {
        EntityKind::Point(_) => return None,
        EntityKind::Line { a, b } => doc.add_line(a, b),
        EntityKind::Circle { center, radius } => doc.add_circle(center, radius),
        EntityKind::Arc { center, start, end } => doc.add_arc(center, start, end),
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => doc.add_ellipse(center, major, minor),
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => doc.add_ellipse_arc(center, major, minor, start, end),
        EntityKind::Bezier { a, c1, c2, b } => doc.add_bezier(a, c1, c2, b),
    }
    .ok()
}

fn write_blocks(
    doc: &mut Document,
    a: &Array,
    steps: &Steps,
    places: &[u32],
    old: &ArrayMade,
    new: &mut ArrayMade,
    report: &mut Report,
) {
    for &of in &a.blocks {
        let Some(from) = doc.instance(of).copied() else {
            continue;
        };
        for &k in places {
            let turn = steps.placement(k).angle;
            let want = Instance {
                at: steps.point(k, from.at),
                angle: if turn == 0.0 {
                    from.angle
                } else {
                    (from.angle + turn).rem_euclid(360.0)
                },
                ..from
            };
            let made = match old
                .blocks
                .get(&(k, of))
                .copied()
                .filter(|i| doc.instance(*i).is_some())
            {
                Some(i) => {
                    if doc.instance(i) != Some(&want) {
                        report.rebuilt += 1;
                    }
                    i
                }
                None => match doc.add_instance(want) {
                    Ok(i) => {
                        report.created += 1;
                        i
                    }
                    Err(_) => continue,
                },
            };
            // (A new copy lands on the current layer: it goes on the source's.)
            let _ = doc.set_instance(made, want);
            new.blocks.insert((k, of), made);
        }
    }
}

/// The fills, and the paths they fill, at each place; how many had a look of their own.
#[allow(clippy::too_many_arguments)]
fn write_fills(
    doc: &mut Document,
    a: &Array,
    steps: &Steps,
    places: &[u32],
    old: &ArrayMade,
    new: &mut ArrayMade,
    moved: &BTreeSet<u32>,
    filled: &Filled,
) -> usize {
    let mut restyled = 0;
    if a.source.is_empty() {
        return restyled;
    }
    let curves: BTreeSet<EntityId> = a.source.iter().copied().collect();
    let on = |of: &[EntityId]| of.iter().all(|c| curves.contains(c));
    let paths = || filled.paths.iter().filter(|(_, p)| on(&p.curves));
    let fills: Vec<&(FillId, Fill)> = (filled.fills.iter())
        .filter(|(_, f)| on(&f.boundary))
        .collect();
    for &k in places {
        let to = |c: &EntityId| new.curves.get(&(k, *c)).copied();
        for (of, p) in paths() {
            let Some(on) = p.curves.iter().map(to).collect::<Option<Vec<_>>>() else {
                continue;
            };
            let want = Path {
                curves: on,
                closed: p.closed,
            };
            // (One the copy's fill was given is the copy's path too.)
            let had = old
                .paths
                .get(&(k, *of))
                .copied()
                .filter(|q| doc.path(*q).is_some())
                .or_else(|| doc.path_of(want.curves[0]));
            let made = match had {
                Some(q) => doc.set_path(q, want).ok().map(|()| q),
                None => doc.add_path(want).ok(),
            };
            if let Some(q) = made {
                new.paths.insert((k, *of), q);
            }
        }
        let place = steps.placement(k);
        for (of, f) in fills.iter().copied() {
            let Some(mut on) = f.boundary.iter().map(to).collect::<Option<Vec<_>>>() else {
                continue;
            };
            on.sort_unstable();
            let kept = old
                .fills
                .get(&(k, *of))
                .copied()
                .filter(|g| doc.fill(*g).is_some());
            let mut want = placed_fill(f, &place);
            want.boundary = on;
            want.path = match f.path {
                Some(p) => new.paths.get(&(k, p)).copied(),
                None => kept.and_then(|g| doc.fill(g)?.path),
            };
            // (Where nothing moved, a copy's fill has settled in its area, its hatch where the
            // area took it: what is within rounding of that, and its seed, stay.)
            if !moved.contains(&k)
                && let Some(had) = kept.and_then(|g| doc.fill(g))
            {
                want.seed = had.seed;
                if let (FillKind::Hatch(h), FillKind::Hatch(was)) = (&mut want.kind, &had.kind) {
                    let near = tolerance::same(h.origin.abs().max_element()).max(1e-9);
                    if h.origin.distance(was.origin) <= near {
                        h.origin = was.origin;
                    }
                    let turn = (h.angle - was.angle).rem_euclid(360.0);
                    if turn.min(360.0 - turn) <= 1e-7 {
                        h.angle = was.angle;
                    }
                }
            }
            // (One deleted by itself comes back.)
            restyled += usize::from(kept.is_none() && old.fills.contains_key(&(k, *of)));
            if let Some(had) = kept.and_then(|g| doc.fill(g)) {
                restyled += usize::from(style(had) != style(&want));
            }
            let made = kept.unwrap_or_else(|| doc.add_fill(want.clone()));
            // (On the source's layer, at its height there.)
            doc.set_fill(made, want);
            new.fills.insert((k, *of), made);
        }
    }
    restyled
}

/// How a fill looks, wherever it is.
fn style(f: &Fill) -> Fill {
    let mut kind = f.kind.clone();
    if let FillKind::Hatch(h) = &mut kind {
        (h.origin, h.angle) = (DVec2::ZERO, 0.0);
    }
    Fill {
        layer: f.layer,
        order: f.order,
        color: f.color,
        opacity: f.opacity,
        weight: f.weight,
        ..Fill::new(Vec::new(), DVec2::ZERO, kind)
    }
}

/// `fill` as a copy put by `place` has it: its seed, and a hatch's origin and angle.
fn placed_fill(fill: &Fill, place: &Placement) -> Fill {
    let mut fill = fill.clone();
    fill.seed = place.apply(fill.seed);
    fill.last = None;
    if let FillKind::Hatch(h) = &mut fill.kind {
        h.origin = place.apply(h.origin);
        if place.angle != 0.0 {
            h.angle = (h.angle + place.angle).rem_euclid(360.0);
        }
    }
    fill
}

#[cfg(test)]
mod tests {
    use super::*;
    use drift_core::{ArrayLayout, Sizing};

    fn row(doc: &mut Document, count: f64, spacing: f64) -> ArrayId {
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let center = doc.add_point(DVec2::new(5.0, 5.0));
        let circle = doc.add_circle(center, 2.0).unwrap();
        doc.add_array(Array {
            source: vec![line, circle],
            blocks: Vec::new(),
            layout: ArrayLayout::Linear {
                direction: 0.0.into(),
                sizing: Sizing::Spacing {
                    count: count.into(),
                    spacing: spacing.into(),
                },
                clear: false,
                across: None,
            },
            base: ArrayBase::default(),
            ties: ArrayTies::default(),
            skip: BTreeSet::new(),
            made: ArrayMade::default(),
        })
        .unwrap()
    }

    /// One copy's line hidden in a view is that line alone, and still it when the array is
    /// remade with more copies.
    #[test]
    fn a_copy_hidden_in_a_view_stays_hidden_when_the_array_is_remade() {
        use drift_core::ViewThing;
        let mut doc = Document::new();
        let id = row(&mut doc, 3.0, 20.0);
        regenerate(&mut doc);
        let made = |doc: &Document| doc.array(id).unwrap().made.curves.clone();
        let (key, second) = made(&doc).into_iter().next().unwrap();
        let thing = doc.thing_of(&doc.wall_owners(), second);
        assert_eq!(thing, ViewThing::Curve(second));
        assert!(doc.thing_exists(thing));
        let hidden = [thing].into();
        set_count(&mut doc, id, 5.0);
        regenerate(&mut doc);
        assert_eq!(made(&doc)[&key], second);
        let out = doc.left_out_of(&BTreeSet::new(), &hidden);
        let gone: Vec<_> = made(&doc)
            .into_values()
            .filter(|e| out.entity(&doc, *e))
            .collect();
        assert_eq!(gone, [second]);
    }

    fn set_count(doc: &mut Document, id: ArrayId, n: f64) {
        let mut a = doc.array(id).unwrap().clone();
        let ArrayLayout::Linear {
            sizing: Sizing::Spacing { count, .. },
            ..
        } = &mut a.layout
        else {
            panic!()
        };
        count.value = n;
        doc.set_array(id, a).unwrap();
    }

    #[test]
    fn copies_keep_their_ids_and_only_the_last_go() {
        let mut doc = Document::new();
        let id = row(&mut doc, 4.0, 50.0);
        let r = regenerate(&mut doc);
        assert_eq!((r.created, r.deleted), (3 * (3 + 2), 0));
        let before = doc.array(id).unwrap().made.clone();
        // Made again, nothing changes.
        assert_eq!(regenerate(&mut doc), Report::default());
        set_count(&mut doc, id, 3.0);
        let r = regenerate(&mut doc);
        // (The two curves; their points go with them.)
        assert_eq!((r.created, r.rebuilt, r.deleted), (0, 0, 2));
        assert!(
            before
                .points
                .iter()
                .all(|((k, _), p)| doc.contains(*p) == (*k < 3))
        );
        let now = &doc.array(id).unwrap().made;
        assert!(now.curves.iter().all(|(k, c)| before.curves[k] == *c));
        assert_eq!(now.curves.len(), 4);
        // One place: the array stays, with no copies, and can grow again.
        set_count(&mut doc, id, 1.0);
        regenerate(&mut doc);
        assert!(doc.array(id).unwrap().made.is_empty());
        set_count(&mut doc, id, 2.0);
        regenerate(&mut doc);
        assert_eq!(doc.array(id).unwrap().made.curves.len(), 2);
    }

    #[test]
    fn copies_follow_the_source_and_a_place_can_be_empty() {
        let mut doc = Document::new();
        let id = row(&mut doc, 4.0, 50.0);
        let mut a = doc.array(id).unwrap().clone();
        a.skip.insert(2);
        let (line, circle) = (a.source[0], a.source[1]);
        doc.set_array(id, a).unwrap();
        regenerate(&mut doc);
        let made = doc.array(id).unwrap().made.clone();
        assert!(!made.curves.contains_key(&(2, line)));
        let EntityKind::Circle { center, .. } = doc.get(circle).unwrap().kind else {
            panic!()
        };
        doc.set_point(center, DVec2::new(6.0, 7.0)).unwrap();
        doc.set_entity_kind(
            circle,
            EntityKind::Circle {
                center,
                radius: 3.0,
            },
        )
        .unwrap();
        regenerate(&mut doc);
        assert_eq!(
            doc.shape(made.curves[&(3, circle)]),
            Some(Shape::Circle {
                center: DVec2::new(156.0, 7.0),
                radius: 3.0
            })
        );
    }

    #[test]
    fn one_that_cant_be_made_keeps_its_copies() {
        let mut doc = Document::new();
        let id = row(&mut doc, 3.0, 50.0);
        regenerate(&mut doc);
        let made = doc.array(id).unwrap().made.clone();
        set_count(&mut doc, id, 0.0);
        let r = regenerate(&mut doc);
        assert_eq!(r.notices.len(), 1);
        assert_eq!(doc.array(id).unwrap().made, made);
    }

    #[test]
    fn the_base_follows_the_source() {
        let mut doc = Document::new();
        let id = row(&mut doc, 3.0, 50.0);
        let a = doc.array(id).unwrap().clone();
        assert_eq!(base_point(&doc, &a), Some(DVec2::new(5.0, 3.5)));
        let end = base_at(&doc, &a, DVec2::new(10.0, 0.0));
        assert!(matches!(end, ArrayBase::Point(_)));
        let off = base_at(&doc, &a, DVec2::new(7.0, 3.5));
        assert_eq!(off, ArrayBase::Middle(DVec2::new(2.0, 0.0)));
    }
}
