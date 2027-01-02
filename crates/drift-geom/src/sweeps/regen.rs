//! Writing sweeps into a document: what [`sweep`] makes of each, as entities recorded by key
//! in the sweep's [`SweepMade`], so regenerating updates the same ones. What is unchanged
//! isn't touched, so a commit journals only what an edit changed. (As
//! [`crate::offsets::regen`].)
//!
//! A key names a line of the profile by its lasting number and a curve of the path by its id,
//! so neither a line put into the profile nor a curve put into the path renames the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use drift_core::{
    DVec2, Document, EntityId, EntityKind, LineKind, Shape, Side, Sweep, SweepId, SweepMade,
    SweepPart, SweepPoint, tolerance,
};

use super::{Part, Settings, SweepError, block_lines, sweep};
use crate::offsets::{Report, piece_end, rechain};

/// Every sweep made again, in id order.
pub fn regenerate(doc: &mut Document) -> Report {
    let ids: BTreeSet<SweepId> = doc.sweeps().map(|(id, _)| id).collect();
    regenerate_some(doc, &ids)
}

/// The sweeps `ids` made again.
pub fn regenerate_some(doc: &mut Document, ids: &BTreeSet<SweepId>) -> Report {
    let mut report = Report::default();
    for id in ids {
        if let Some(s) = doc.sweep(*id).cloned() {
            regenerate_one(doc, *id, s, &mut report);
        }
    }
    report
}

/// Whether `s` can be made as its path and profile are now.
pub fn can_be_made(doc: &Document, s: &Sweep) -> bool {
    check(doc, s).is_ok()
}

/// Why `s` can't be made as its path and profile are now, if it can't.
pub fn check(doc: &Document, s: &Sweep) -> Result<(), SweepError> {
    let (chain, closed) = path_of(doc, s).ok_or(SweepError::NoPath)?;
    let block = doc.block(s.profile).ok_or(SweepError::NoWidth)?;
    let lines = block_lines(block.drawn(s.set).0);
    let settings = Settings {
        side: side_now(doc, s),
        ..settings(s)
    };
    sweep(doc, &chain, closed, &lines, &settings).map(|_| ())
}

/// The path of `s` in travel order, each curve with whether it runs as stored, and whether it
/// closes.
pub fn path(doc: &Document, s: &Sweep) -> Option<(Vec<(EntityId, bool)>, bool)> {
    path_of(doc, s)
}

/// Whether the path of `s` closes.
pub fn path_closes(doc: &Document, s: &Sweep) -> bool {
    path_of(doc, s).is_some_and(|(_, closed)| closed)
}

fn settings(s: &Sweep) -> Settings {
    Settings {
        side: s.side,
        reveal: s.reveal.value,
        flip: s.flip,
        caps: s.caps,
        mitres: s.mitres,
    }
}

/// The lasting numbers of a profile's lines, now at `now` (rising), which were at `was`. As
/// many as there were are the same lines, moved (another type of it). Else those that haven't
/// moved are the same, the outer two stay the outer two, and what is between two that are the
/// same is matched in order; a line left over is new, with a number none of them has.
fn numbered(was: &BTreeMap<u16, f64>, now: &[f64]) -> Vec<u16> {
    let mut old: Vec<(u16, f64)> = was.iter().map(|(n, x)| (*n, *x)).collect();
    old.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<Option<u16>> = vec![None; now.len()];
    if old.len() == now.len() {
        return old.into_iter().map(|(n, _)| n).collect();
    }
    if let (Some(first), Some(last)) = (old.first(), old.last())
        && old.len() > 1
        && now.len() > 1
    {
        // Pairs that are the same line, rising in both.
        let mut same: Vec<(usize, usize)> = vec![(0, 0)];
        for (i, (_, x)) in old.iter().enumerate().take(old.len() - 1).skip(1) {
            let near = |j: &usize| (now[*j] - x).abs() <= tolerance::NEAR;
            let from = same.last().map_or(0, |s| s.1) + 1;
            if let Some(j) = (from..now.len() - 1).find(near) {
                same.push((i, j));
            }
        }
        same.push((old.len() - 1, now.len() - 1));
        for w in same.windows(2) {
            let ((i0, j0), (i1, j1)) = (w[0], w[1]);
            for k in 1..(i1 - i0).min(j1 - j0) {
                out[j0 + k] = Some(old[i0 + k].0);
            }
            out[j0] = Some(old[i0].0);
        }
        out[0] = Some(first.0);
        out[now.len() - 1] = Some(last.0);
    }
    let mut next = old.iter().map(|o| u32::from(o.0) + 1).max().unwrap_or(0);
    out.into_iter()
        .map(|n| {
            n.unwrap_or_else(|| {
                let n = u16::try_from(next).unwrap_or(u16::MAX);
                next += 1;
                n
            })
        })
        .collect()
}

fn add(doc: &mut Document, kind: EntityKind) -> Option<EntityId> {
    match kind {
        EntityKind::Line { a, b } => doc.add_line(a, b),
        EntityKind::Circle { center, radius } => doc.add_circle(center, radius),
        EntityKind::Arc { center, start, end } => doc.add_arc_exact(center, start, end),
        EntityKind::Bezier { a, c1, c2, b } => doc.add_bezier(a, c1, c2, b),
        _ => return None,
    }
    .ok()
}

/// The path of `s` as it is now. One that closed and is broken where it starts (that corner
/// rounded, its last curve or a whole circle split) still closes, by what has come in there.
fn path_of(doc: &Document, s: &Sweep) -> Option<(Vec<(EntityId, bool)>, bool)> {
    let now = path_now(doc, &s.source);
    if !matches!(now, Some((_, false))) || !closed_before(doc, s) {
        return now;
    }
    rechain(doc, &s.source)
        .filter(|(_, closed)| *closed)
        .or(now)
}

/// The side of its path `s` lies on now. A whole circle's or ellipse's left is outward, and that
/// of the arcs it is split or trimmed into, which run counter-clockwise, is inward.
fn side_now(doc: &Document, s: &Sweep) -> Side {
    let ends = |c: &EntityId| doc.get(*c).is_some_and(|e| e.kind.ends().is_some());
    let was_whole = matches!(s.source.as_slice(), [one] if ends(one)) && closed_before(doc, s);
    if was_whole { s.side.flipped() } else { s.side }
}

/// Whether the path of `s` closed when it was last made: one of its lines, round the corners
/// too, has no end.
fn closed_before(doc: &Document, s: &Sweep) -> bool {
    let line_of = |p: &SweepPart| match *p {
        SweepPart::Along { line, .. } | SweepPart::CarriedOn { line, .. } => Some(line),
        SweepPart::Mitre { .. } | SweepPart::Cap { .. } => None,
    };
    let Some(line) = s.made.curves.keys().find_map(line_of) else {
        return false;
    };
    let mut met: HashMap<EntityId, u32> = HashMap::new();
    for (_, c) in s
        .made
        .curves
        .iter()
        .filter(|(p, _)| line_of(p) == Some(line))
    {
        let Some(e) = doc.get(*c) else {
            return false;
        };
        for p in e.kind.ends().into_iter().flatten() {
            *met.entry(p).or_default() += 1;
        }
    }
    met.values().all(|n| *n == 2)
}

/// The path as it is now, in travel order, and whether it closes. While all its curves are
/// there and still meet end to end it is those, whatever else has come to end at a corner (a
/// line drawn from there: the chain through a curve stops where more than two meet), or is
/// joined to both its ends. Else what an offset makes of its source ([`rechain`]).
fn path_now(doc: &Document, source: &[EntityId]) -> Option<(Vec<(EntityId, bool)>, bool)> {
    let ends: Option<Vec<[EntityId; 2]>> = source
        .iter()
        .map(|c| doc.get(*c).and_then(|e| e.kind.ends()))
        .collect();
    // One curve is all of its path, and two between the same points close: as the first is
    // stored. (A circle has no ends.)
    match (source, ends.as_deref()) {
        ([one], Some(_)) => return Some((vec![(*one, true)], false)),
        ([a, b], Some([e, f])) if same_ends(*e, *f) => {
            return Some((vec![(*a, true), (*b, f[0] == e[1])], true));
        }
        _ => {}
    }
    let known = ends.filter(|e| e.len() > 1);
    let joined = known.and_then(|ends| {
        let meets = |e: [EntityId; 2], next: [EntityId; 2]| next.contains(&e[1]);
        let first = ends[0];
        let start = meets(first, ends[1]) || !meets([first[1], first[0]], ends[1]);
        let mut at = first[usize::from(start)];
        let from = first[usize::from(!start)];
        let mut chain = vec![(source[0], start)];
        for (c, e) in source.iter().zip(&ends).skip(1) {
            let forward = e[0] == at;
            if !forward && e[1] != at {
                return None;
            }
            at = e[usize::from(forward)];
            chain.push((*c, forward));
        }
        Some((chain, at == from))
    });
    joined.or_else(|| rechain(doc, source))
}

fn same_ends(a: [EntityId; 2], b: [EntityId; 2]) -> bool {
    a == b || a == [b[1], b[0]]
}

/// What one curve is written as.
struct Plan {
    part: SweepPart,
    shape: Shape,
    /// The points it starts and ends at as stored (none for a circle), and its handles.
    ends: Option<[SweepPoint; 2]>,
    /// What an arc or a circle is round.
    center: Option<SweepPoint>,
}

fn regenerate_one(doc: &mut Document, id: SweepId, mut s: Sweep, report: &mut Report) {
    // 1. The path and the profile as they are now (nothing left: the prune step takes it).
    let Some((chain, closed)) = path_of(doc, &s) else {
        return;
    };
    let Some(block) = doc.block(s.profile) else {
        return;
    };
    let was = s.clone();
    s.side = side_now(doc, &s);
    s.source = chain.iter().map(|(c, _)| *c).collect();
    let lines = block_lines(block.drawn(s.set).0);
    // 2. The curves; a sweep that can't be made keeps what it had when the edit began.
    let made = match sweep(doc, &chain, closed, &lines, &settings(&s)) {
        Ok(made) => made,
        Err(e) => {
            report
                .notices
                .push(format!("Sweep {id} can't be made: {e}"));
            // (Its side is told by its path as it was: they change together.)
            if s.side != was.side {
                s = was;
            }
            let revision = doc.revision();
            let _ = doc.set_sweep(id, s);
            doc.put_back_sweep(id);
            report.changed |= doc.revision() != revision;
            return;
        }
    };
    let numbers = numbered(&s.lines, &lines);
    s.lines = numbers.iter().copied().zip(lines).collect();
    // 3. Keys, and the points: one place has one point, whatever ends there.
    let line = |l: u16| numbers.get(usize::from(l)).copied().unwrap_or(l);
    let of = |k: usize| chain[k].0;
    let mut points: Vec<(SweepPoint, DVec2)> = Vec::new();
    let mut centres: Vec<(SweepPoint, DVec2)> = Vec::new();
    let mut plans: Vec<Plan> = Vec::with_capacity(made.len());
    for piece in &made {
        let part = match piece.part {
            Part::Along { line: l, source, n } => SweepPart::Along {
                line: line(l),
                of: of(source),
                n,
            },
            Part::CarriedOn {
                line: l,
                source,
                last,
            } => SweepPart::CarriedOn {
                line: line(l),
                of: of(source),
                last,
            },
            Part::Mitre { after, n } => SweepPart::Mitre {
                after: of(after),
                n,
            },
            Part::Cap { last } => SweepPart::Cap { last },
        };
        let mut point = |key: SweepPoint, at: DVec2| {
            let near = |(_, p): &&(SweepPoint, DVec2)| p.distance(at) <= tolerance::NEAR;
            match points.iter().find(near) {
                Some((key, _)) => *key,
                None => {
                    points.push((key, at));
                    key
                }
            }
        };
        let ends = (!matches!(piece.shape, Shape::Circle { .. })).then(|| {
            let [a, b] = [false, true].map(|last| piece_end(&piece.shape, piece.forward, last));
            let ends = [
                point(SweepPoint::Start(part), a),
                point(SweepPoint::End(part), b),
            ];
            // (Lines and pen curves are in travel order already; an arc is stored
            // counter-clockwise.)
            match piece.shape {
                Shape::Arc { .. } if !piece.forward => [ends[1], ends[0]],
                _ => ends,
            }
        });
        let center = match piece.shape {
            Shape::Arc { center, .. } | Shape::Circle { center, .. } => {
                let near = |(_, p): &&(SweepPoint, DVec2)| p.distance(center) <= tolerance::NEAR;
                let known = centres.iter().find(near).map(|(key, _)| *key);
                Some(known.unwrap_or_else(|| {
                    let key = SweepPoint::Handle(part, 0);
                    centres.push((key, center));
                    key
                }))
            }
            _ => None,
        };
        plans.push(Plan {
            part,
            shape: piece.shape,
            ends,
            center,
        });
    }
    // (Handles are never shared: a line's end on one isn't tied to it. Nor is a centre, but by
    // the arcs round it. It isn't the path's own: so a sweep that can't follow its path stays
    // whole, and nothing joins the two in a solve.)
    points.extend(centres);
    for plan in &plans {
        if let Shape::Bezier { p } = plan.shape {
            points.push((SweepPoint::Handle(plan.part, 0), p[1]));
            points.push((SweepPoint::Handle(plan.part, 1), p[2]));
        }
    }
    // 4. Write: points first (moved or new), then the curves on them.
    let old = std::mem::take(&mut s.made);
    let mut new = SweepMade::default();
    for (key, at) in points {
        let kept = old.points.get(&key).copied().filter(|p| doc.contains(*p));
        let p = match kept {
            Some(p) => {
                if doc.point(p).ok() != Some(at) {
                    let _ = doc.set_point(p, at);
                    report.rebuilt += 1;
                    report.changed = true;
                }
                p
            }
            None => {
                report.created += 1;
                report.changed = true;
                doc.add_point(at)
            }
        };
        new.points.insert(key, p);
    }
    // What a new curve looks like: another of the same line, else any, else the path's.
    let is_curve = |doc: &Document, c: EntityId| doc.get(c).is_some_and(|e| !e.kind.is_point());
    let line_of = |p: &SweepPart| match *p {
        SweepPart::Along { line, .. } | SweepPart::CarriedOn { line, .. } => Some(line),
        SweepPart::Mitre { .. } | SweepPart::Cap { .. } => None,
    };
    let mut looks: HashMap<Option<u16>, EntityId> = HashMap::new();
    for (part, c) in old.curves.iter().filter(|(_, c)| is_curve(doc, **c)) {
        looks.entry(line_of(part)).or_insert(*c);
    }
    let any = old.curves.values().copied().find(|c| is_curve(doc, *c));
    for plan in plans {
        let at = |p: SweepPoint| new.points.get(&p).copied();
        let ends = plan.ends.and_then(|[a, b]| Some((at(a)?, at(b)?)));
        let center = plan.center.and_then(at);
        let kind = match (plan.shape, ends, center) {
            (Shape::Line { .. }, Some((a, b)), _) => EntityKind::Line { a, b },
            (Shape::Circle { radius, .. }, _, Some(center)) => {
                EntityKind::Circle { center, radius }
            }
            (Shape::Arc { .. }, Some((start, end)), Some(center)) => {
                EntityKind::Arc { center, start, end }
            }
            (Shape::Bezier { .. }, Some((a, b)), _) => {
                let handle = |h| at(SweepPoint::Handle(plan.part, h));
                let (Some(c1), Some(c2)) = (handle(0), handle(1)) else {
                    continue;
                };
                EntityKind::Bezier { a, c1, c2, b }
            }
            _ => continue,
        };
        let kept = old.curves.get(&plan.part).copied();
        if let Some(c) = kept.filter(|c| is_curve(doc, *c)) {
            if doc.get(c).map(|e| e.kind) != Some(kind) {
                // (An arc's ends are as made: none is moved onto its circle.)
                let set = match kind {
                    EntityKind::Arc { .. } => doc.set_entity_kind_exact(c, kind),
                    _ => doc.set_entity_kind(c, kind),
                };
                // (Too short to be a curve now: left out, and the old one goes.)
                if set.is_err() {
                    continue;
                }
                report.rebuilt += 1;
                report.changed = true;
            }
            new.curves.insert(plan.part, c);
            continue;
        }
        let Some(c) = add(doc, kind) else {
            continue;
        };
        match looks.get(&line_of(&plan.part)).copied().or(any) {
            Some(like) => doc.copy_look(like, c),
            None => {
                // (A path is often a construction line; the trim along it is drawn.)
                doc.copy_look(s.source[0], c);
                doc.set_style(c, LineKind::Solid);
            }
        }
        new.curves.insert(plan.part, c);
        report.created += 1;
        report.changed = true;
    }
    // 5. The record first (so the prune step sees the curves that are there), then what has
    // gone.
    let kept: BTreeSet<EntityId> = new.entities().collect();
    let gone = |doc: &Document, ids: Vec<EntityId>| -> Vec<EntityId> {
        let ids = ids.into_iter().filter(|e| !kept.contains(e));
        ids.filter(|e| doc.contains(*e)).collect()
    };
    let stale = gone(doc, old.curves.values().copied().collect());
    s.made = new;
    if s != was && doc.set_sweep(id, s).is_ok() {
        report.changed = true;
    }
    if !stale.is_empty() {
        report.deleted += stale.len();
        report.changed = true;
        doc.delete(stale);
    }
    let mut stale = gone(doc, old.points.values().copied().collect());
    stale.retain(|p| doc.users_of(*p).next().is_none());
    if !stale.is_empty() {
        report.deleted += stale.len();
        report.changed = true;
        doc.delete(stale);
    }
}

#[cfg(test)]
#[path = "regen_tests.rs"]
mod tests;
