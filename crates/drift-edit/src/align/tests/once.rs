//! Relations made once (#925). What is asked for is checked with formulas of these tests' own.

use super::*;
use crate::align::once::{GoBy, OncePick};
use drift_core::{DimNote, Document};

/// A pick of a curve or a point alone.
fn alone(id: EntityId) -> OncePick {
    OncePick {
        go_by: GoBy::Entity(id),
        moves: [id].into(),
        whole: false,
    }
}

/// A shape picked whole, going by `id`.
fn whole(id: EntityId, ids: &[EntityId]) -> OncePick {
    OncePick {
        go_by: GoBy::Entity(id),
        moves: ids.iter().copied().collect(),
        whole: true,
    }
}

fn at(ed: &Editor, p: EntityId) -> DVec2 {
    ed.doc.point(p).unwrap()
}

fn circle(ed: &mut Editor, c: DVec2, r: f64) -> EntityId {
    ed.doc.begin();
    let c = ed.doc.add_point(c);
    let id = ed.doc.add_circle(c, r).unwrap();
    ed.commit("Circle");
    ed.sync();
    id
}

fn point(ed: &mut Editor, p: DVec2) -> EntityId {
    ed.doc.begin();
    let id = ed.doc.add_point(p);
    ed.commit("Point");
    ed.sync();
    id
}

/// A circle's or an arc's centre and radius.
fn round(ed: &Editor, id: EntityId) -> (DVec2, f64) {
    match ed.doc.get(id).unwrap().kind {
        EntityKind::Circle { center, radius } => (at(ed, center), radius),
        EntityKind::Arc { center, start, .. } => {
            (at(ed, center), at(ed, center).distance(at(ed, start)))
        }
        _ => panic!("{id:?} is no round"),
    }
}

fn line_of(ed: &Editor, id: EntityId) -> (DVec2, DVec2) {
    let e = edge(ed, id);
    (e.a, e.b)
}

/// Everything about some geometry, to the bit.
fn bits(ed: &Editor, ids: &[EntityId]) -> Vec<u64> {
    let mut out = Vec::new();
    for p in ed.doc.defining_points(ids.iter().copied()) {
        out.extend([at(ed, p).x.to_bits(), at(ed, p).y.to_bits()]);
    }
    for id in ids {
        if let EntityKind::Circle { radius, .. } = ed.doc.get(*id).unwrap().kind {
            out.push(radius.to_bits());
        }
    }
    out
}

/// The solver's bar, worked out here again: a billionth of a quarter of the size, twice the
/// furthest from the middle, or eight ulps of the largest coordinate.
fn bar(ed: &Editor, ids: &[EntityId]) -> f64 {
    let mut all: Vec<EntityId> = ids.to_vec();
    for id in ids {
        if ed.doc.point(*id).is_ok() {
            all.extend(ed.doc.users_of(*id));
        }
    }
    let points: Vec<DVec2> = ed
        .doc
        .defining_points(all.iter().copied())
        .into_iter()
        .map(|p| at(ed, p))
        .collect();
    let middle = points.iter().sum::<DVec2>() / points.len() as f64;
    let mut far = points
        .iter()
        .map(|p| p.distance(middle))
        .fold(0.0, f64::max);
    for id in all {
        if matches!(
            ed.doc.get(id).unwrap().kind,
            EntityKind::Circle { .. } | EntityKind::Arc { .. }
        ) {
            let (c, r) = round(ed, id);
            far = far.max(c.distance(middle) + r);
        }
    }
    let largest = points
        .iter()
        .map(|p| p.x.abs().max(p.y.abs()))
        .fold(0.0, f64::max);
    (far * 2.0 / 4.0 * 1e-9).max(largest * 8.0 * f64::EPSILON)
}

/// How many bars off `label` is between `stays` and `moves` (`axis`: Symmetric's line). A
/// relation is met at one or less.
fn off_by(
    ed: &Editor,
    label: &str,
    stays: Option<EntityId>,
    moves: EntityId,
    axis: Option<EntityId>,
) -> f64 {
    let is_point = |id: EntityId| ed.doc.point(id).is_ok();
    let is_line = |id: EntityId| matches!(ed.doc.shape(id), Some(Shape::Line { .. }));
    let is_round = |id: EntityId| {
        matches!(
            ed.doc.shape(id),
            Some(Shape::Circle { .. } | Shape::Arc { .. })
        )
    };
    let ids: Vec<EntityId> = stays.into_iter().chain([moves]).chain(axis).collect();
    let bar = bar(ed, &ids);
    let Some(stays) = stays else {
        let (a, b) = line_of(ed, moves);
        let off = match label {
            "Horizontal" => a.y - b.y,
            "Vertical" => a.x - b.x,
            _ => panic!("{label} of one"),
        };
        return off.abs() / bar;
    };
    let sine = |(a, b): (DVec2, DVec2), (c, d): (DVec2, DVec2)| {
        // How far the end of the shorter is from where the angle has it.
        (b - a).perp_dot(d - c).abs() / a.distance(b).max(c.distance(d))
    };
    let from_line = |p: DVec2, (a, b): (DVec2, DVec2)| (b - a).perp_dot(p - a) / a.distance(b);
    let off = match label {
        "Horizontal" => (at(ed, stays).y - at(ed, moves).y).abs(),
        "Vertical" => (at(ed, stays).x - at(ed, moves).x).abs(),
        "Coincident" => at(ed, stays).distance(at(ed, moves)),
        "Parallel" => sine(line_of(ed, stays), line_of(ed, moves)),
        "Perpendicular" => {
            let (a, b) = line_of(ed, stays);
            sine((a, a + (b - a).perp()), line_of(ed, moves))
        }
        "Collinear" => {
            let (r, t) = (line_of(ed, stays), line_of(ed, moves));
            // (Read off the reference's own length, further out it is as much less sure.)
            let reach = |p: DVec2| 1.0 + p.distance(r.0) / r.0.distance(r.1);
            sine(r, t)
                .max(from_line(t.0, r).abs() / (2.0 * reach(t.0)))
                .max(from_line(t.1, r).abs() / (2.0 * reach(t.1)))
        }
        "Midpoint" => {
            let (p, l) = if is_point(stays) {
                (stays, moves)
            } else {
                (moves, stays)
            };
            let (a, b) = line_of(ed, l);
            let d = (a - at(ed, p) + (b - at(ed, p))) / 2.0;
            d.x.abs().max(d.y.abs())
        }
        "On curve" => {
            let (p, c) = if is_point(stays) {
                (stays, moves)
            } else {
                (moves, stays)
            };
            if is_line(c) {
                from_line(at(ed, p), line_of(ed, c)).abs()
            } else {
                let (c, r) = round(ed, c);
                (at(ed, p).distance(c) - r).abs()
            }
        }
        "Tangent" if is_round(stays) && is_round(moves) => {
            let ((c, r), (k, s)) = (round(ed, stays), round(ed, moves));
            let d = c.distance(k);
            (d - (r + s)).abs().min((d - (r - s).abs()).abs()) / 2.0
        }
        "Tangent" if is_round(stays) || is_round(moves) => {
            let (l, c) = if is_line(stays) {
                (stays, moves)
            } else {
                (moves, stays)
            };
            let (c, r) = round(ed, c);
            (from_line(c, line_of(ed, l)).abs() - r).abs() / 2.0
        }
        "Concentric" => round(ed, stays).0.distance(round(ed, moves).0),
        "Coradial" => {
            let (a, b) = (round(ed, stays), round(ed, moves));
            a.0.distance(b.0).max((a.1 - b.1).abs())
        }
        "Equal" if is_line(stays) => {
            let ((a, b), (c, d)) = (line_of(ed, stays), line_of(ed, moves));
            (a.distance(b) - c.distance(d)).abs()
        }
        "Equal" => (round(ed, stays).1 - round(ed, moves).1).abs(),
        "Symmetric" => {
            let (a, b) = line_of(ed, axis.unwrap());
            let (p, q) = (at(ed, stays), at(ed, moves));
            let u = (b - a) / a.distance(b);
            // Square to the axis, and as far on either side.
            let across = (q - p).dot(u).abs();
            let even = (from_line(p, (a, b)) + from_line(q, (a, b))).abs() / 2.0;
            across.max(even) / 2.0
        }
        _ => panic!("{label}"),
    };
    off / bar
}

const FAR: DVec2 = DVec2::new(1_000_000.0, -700_000.0);

/// Make `label` once and check all of it: it holds, what stays is as it was to the bit, no
/// relation was added, and one undo puts everything back (then done again, to look at).
fn made(ed: &mut Editor, label: &str, stays: &OncePick, others: &[OncePick]) {
    let by = |p: &OncePick| match p.go_by {
        GoBy::Entity(id) | GoBy::Midpoint(id) => id,
        GoBy::Unknown => panic!("which edge?"),
    };
    let still: Vec<EntityId> = stays.moves.iter().copied().collect();
    let (before, was) = (ed.doc.clone(), bits(ed, &still));
    let relations = ed.doc.constraints().count();
    let steps = ed.history.undo_depth();
    let done = ed.relate_once_with(label, Some(stays), others);
    assert_eq!(done, Ok(Aligned::Moved), "{label}");
    for other in others {
        let off = off_by(ed, label, Some(by(stays)), by(other), None);
        assert!(off <= 1.0, "{label}: {off} bars off");
    }
    assert_eq!(bits(ed, &still), was, "{label}: what stays");
    assert!(ed.doc.constraints().count() <= relations, "{label}");
    assert_eq!(ed.history.undo_depth(), steps + 1);
    let label = format!("{label} once");
    assert_eq!(ed.history.undo_label(), Some(label.as_str()));
    assert!(ed.undo());
    assert_eq!(ed.doc, before, "{label}: one step back");
    assert!(ed.redo());
}

/// Refused, saying `why`, with nothing changed and nothing left to say.
fn refused(
    ed: &mut Editor,
    label: &str,
    stays: Option<&OncePick>,
    others: &[OncePick],
    why: &str,
) -> Refusal {
    ed.out = Default::default();
    let (before, steps) = (ed.doc.clone(), ed.history.undo_depth());
    let refusal = ed.relate_once_with(label, stays, others).unwrap_err();
    assert_eq!(refusal.why, why, "{label}");
    assert_eq!(ed.doc, before, "{label}");
    assert_eq!(ed.history.undo_depth(), steps, "{label}");
    assert!(!ed.out.has_message(), "{label}");
    refusal
}

fn relate(ed: &mut Editor, c: Constraint) -> ConstraintId {
    ed.add_constraints("Tie", &[c]).unwrap()[0]
}

fn arc(ed: &mut Editor, c: DVec2, from: DVec2, to: DVec2) -> EntityId {
    ed.doc.begin();
    let [c, a, b] = [c, from, to].map(|p| ed.doc.add_point(p));
    let id = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    ed.sync();
    id
}

/// Two lines meeting at a shared corner: `a` to `corner`, and on to `b`.
fn ell(ed: &mut Editor, a: DVec2, corner: DVec2, b: DVec2) -> [EntityId; 2] {
    ed.doc.begin();
    let [a, k, b] = [a, corner, b].map(|p| ed.doc.add_point(p));
    let ids = [
        ed.doc.add_line(a, k).unwrap(),
        ed.doc.add_line(k, b).unwrap(),
    ];
    ed.commit("L");
    ed.sync();
    ids
}

// ----- Each relation -------------------------------------------------------------------------

/// Lines turned and moved to one that stays, near the origin and a kilometre out.
#[test]
fn lines_get_there_and_the_last_stays() {
    for o in [DVec2::ZERO, FAR] {
        for label in ["Parallel", "Perpendicular", "Collinear", "Equal"] {
            let mut ed = Editor::default();
            let stays = line(&mut ed, o, o + v(100.0, 35.0));
            let one = line(&mut ed, o + v(20.0, 60.0), o + v(45.0, 52.0));
            let two = line(&mut ed, o + v(-30.0, 20.0), o + v(-31.0, -9.0));
            let both = [alone(one), alone(two)];
            let several = label != "Perpendicular";
            let length = |ed: &Editor, id| line_of(ed, id).0.distance(line_of(ed, id).1);
            let was = length(&ed, one);
            made(
                &mut ed,
                label,
                &alone(stays),
                if several { &both } else { &both[..1] },
            );
            if label != "Equal" {
                assert!((length(&ed, one) - was).abs() < 1e-8, "{label}");
            }
            let again = ed.relate_once_with(label, Some(&alone(stays)), &both[..1]);
            assert_eq!(again, Ok(Aligned::Already), "{label}");
        }
    }
}

/// Joined lines are each made level or upright, whichever way round they were drawn, one about
/// the corner it shares with the next. One that is pinned, or there already, stays.
#[test]
fn joined_lines_are_all_made_level() {
    let corners = [v(0.0, 0.0), v(40.0, 3.0), v(80.0, -3.0), v(120.0, 9.0)];
    // (Which are drawn backwards, and the order they were made in.)
    for (back, order) in [
        (0b000, [0, 1, 2]),
        (0b010, [0, 2, 1]),
        (0b101, [2, 0, 1]),
        (0b111, [1, 2, 0]),
    ] {
        for (label, i) in [("Horizontal", 1), ("Vertical", 0)] {
            for fixed in [false, true] {
                for o in [DVec2::ZERO, FAR] {
                    let mut ed = Editor::default();
                    ed.doc.begin();
                    let turn = |p: DVec2| if i == 1 { p } else { p.perp() };
                    let p = corners.map(|p| ed.doc.add_point(o + turn(p)));
                    let lines = order.map(|k: usize| {
                        let (a, b) = (p[k], p[k + 1]);
                        let (a, b) = if back >> k & 1 == 1 { (b, a) } else { (a, b) };
                        ed.doc.add_line(a, b).unwrap()
                    });
                    ed.commit("Lines");
                    ed.sync();
                    let pin = at(&ed, p[3]);
                    if fixed {
                        relate(
                            &mut ed,
                            Constraint::Fix {
                                point: p[3],
                                at: pin,
                            },
                        );
                    }
                    let picks = lines.map(alone);
                    let done = ed.relate_once_with(label, None, &picks);
                    let what = format!("{label}, {back:b}, {order:?}, fixed {fixed}");
                    assert_eq!(done, Ok(Aligned::Moved), "{what}");
                    for id in lines {
                        assert!(off_by(&ed, label, None, id, None) <= 1.0, "{what}");
                    }
                    // In a row still, none folded back.
                    let along = p.map(|p| at(&ed, p).to_array()[1 - i]);
                    let up = along.windows(2).all(|w| w[1] > w[0] + 30.0);
                    let down = along.windows(2).all(|w| w[1] < w[0] - 30.0);
                    assert!(up || down, "{what}: {along:?}");
                    if fixed {
                        assert_eq!(at(&ed, p[3]), pin, "{what}");
                    }
                    let done = ed.relate_once_with(label, None, &picks);
                    assert_eq!(done, Ok(Aligned::Already), "{what}");
                }
            }
        }
    }
    // An L: the level leg stays, and the other goes on from it.
    for back in [false, true] {
        let mut ed = Editor::default();
        let [a, b] = if back {
            let [b, a] = ell(&mut ed, v(40.0, 30.0), v(40.0, 0.0), v(0.0, 0.0));
            [a, b]
        } else {
            ell(&mut ed, v(0.0, 0.0), v(40.0, 0.0), v(40.0, 30.0))
        };
        let was = bits(&ed, &[a]);
        let done = ed.relate_once_with("Horizontal", None, &[alone(a), alone(b)]);
        assert_eq!(done, Ok(Aligned::Moved));
        assert_eq!(bits(&ed, &[a]), was);
        let (from, to) = line_of(&ed, b);
        assert!(from.max(to).distance(v(70.0, 0.0)) < 1e-9, "{from} {to}");
    }
}

/// A run of lines through `at`, `back` telling which are drawn backwards, and joined by
/// shared points or (`related`) by Coincident ones. The lines, and the ends of each in order.
fn run_of(
    ed: &mut Editor,
    at: &[DVec2],
    back: usize,
    related: bool,
) -> (Vec<EntityId>, Vec<[EntityId; 2]>) {
    ed.doc.begin();
    let mut ends: Vec<[EntityId; 2]> = Vec::new();
    for p in at.windows(2) {
        let start = match ends.last() {
            Some([_, b]) if !related => *b,
            _ => ed.doc.add_point(p[0]),
        };
        if let (true, Some([_, a])) = (related, ends.last().copied()) {
            let c = Constraint::Coincident { a, b: start };
            ed.doc.add_constraint(c).unwrap();
        }
        ends.push([start, ed.doc.add_point(p[1])]);
    }
    let line = |(k, [a, b]): (usize, &[EntityId; 2])| {
        let (a, b) = if back >> k & 1 == 1 { (b, a) } else { (a, b) };
        ed.doc.add_line(*a, *b).unwrap()
    };
    let lines = ends.iter().enumerate().map(line).collect();
    ed.commit("Run");
    ed.sync();
    (lines, ends)
}

/// `label` made of a run of joined lines: each is as long as it was and points along the axis,
/// they are joined still, and one undo puts it back. Which way each goes along the axis.
fn straightened(
    ed: &mut Editor,
    label: &str,
    lines: &[EntityId],
    ends: &[[EntityId; 2]],
) -> Vec<f64> {
    let lengths = |ed: &Editor| -> Vec<f64> {
        let ends = lines.iter().map(|id| line_of(ed, *id));
        ends.map(|(a, b)| a.distance(b)).collect()
    };
    let (before, was) = (ed.doc.clone(), lengths(ed));
    let picks: Vec<OncePick> = lines.iter().map(|id| alone(*id)).collect();
    let done = ed.relate_once_with(label, None, &picks);
    assert_eq!(done, Ok(Aligned::Moved), "{label}");
    let bar = bar(ed, lines);
    for ((id, was), now) in lines.iter().zip(&was).zip(lengths(ed)) {
        assert!(off_by(ed, label, None, *id, None) <= 1.0, "{label}");
        assert!((now - was).abs() <= bar, "{label}: {now} long, was {was}");
    }
    for pair in ends.windows(2) {
        assert!(at(ed, pair[0][1]).distance(at(ed, pair[1][0])) <= bar);
    }
    let along = usize::from(label == "Vertical");
    let ways = ends.iter().map(|[a, b]| {
        let by = at(ed, *b) - at(ed, *a);
        by.to_array()[along].signum()
    });
    let ways = ways.collect();
    let again = ed.relate_once_with(label, None, &picks);
    assert_eq!(again, Ok(Aligned::Already), "{label}");
    assert!(ed.undo());
    assert_eq!(ed.doc, before, "{label}");
    ways
}

/// A run that carries on does so once it is level or upright, each line as long as it was:
/// also one square to the way it is to go, where either way round is as near.
#[test]
fn a_run_carries_on_and_keeps_its_lengths() {
    let level = [v(0.0, 0.0), v(40.0, 0.0), v(80.0, 0.0), v(120.0, 0.0)];
    let bent = [v(0.0, 0.0), v(40.0, 3.0), v(80.0, -3.0)];
    // (A staircase, a U on its side, one that goes round, and one that leans back a little.)
    let stairs = [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 10.0), v(60.0, 10.0)];
    let side = [v(0.0, 0.0), v(30.0, 0.0), v(30.0, 20.0), v(0.0, 20.0)];
    let round =
        [0.0, 40.0, 80.0, 120.0, 160.0].map(|a: f64| DVec2::from_angle(a.to_radians()) * 50.0);
    let back = [v(0.0, 0.0), v(30.0, 0.0), v(26.0, 25.0)];
    for (run, what) in [
        (&level[..], "level"),
        (&level[..3], "two level"),
        (&bent, "bent"),
        (&stairs, "stairs"),
        (&side, "a U"),
        (&round, "round"),
        (&back, "back"),
    ] {
        for backwards in 0..1 << (run.len() - 1) {
            for (o, related) in [(DVec2::ZERO, false), (FAR, false), (FAR, true)] {
                let mut ed = Editor::default();
                let run: Vec<DVec2> = run.iter().map(|p| o + *p).collect();
                let (lines, ends) = run_of(&mut ed, &run, backwards, related);
                for label in ["Horizontal", "Vertical"] {
                    if what.ends_with("level") && label == "Horizontal" {
                        continue;
                    }
                    let ways = straightened(&mut ed, label, &lines, &ends);
                    let one_way = ways.iter().all(|w| *w == ways[0]);
                    assert!(one_way, "{what}, {backwards:b}, {label}: {ways:?}");
                }
            }
        }
    }
    // Turned half way round, a line held level is level still, and is held so.
    let mut ed = Editor::default();
    let side = [v(0.0, 0.0), v(40.0, 0.0), v(38.0, 30.0), v(0.0, 30.0)];
    let (lines, ends) = run_of(&mut ed, &side, 0, false);
    for line in [lines[0], lines[2]] {
        relate(&mut ed, Constraint::Horizontal { line });
    }
    let ways = straightened(&mut ed, "Horizontal", &lines, &ends);
    assert_eq!(ways, [1.0; 3]);
    assert!(ed.redo());
    assert_eq!(ed.doc.constraints().count(), 2);
    // One that clearly doubles back goes the nearer way: it folds as it did.
    let mut ed = Editor::default();
    let (lines, ends) = run_of(
        &mut ed,
        &[v(0.0, 0.0), v(40.0, 6.0), v(5.0, 20.0)],
        0,
        false,
    );
    assert_eq!(
        straightened(&mut ed, "Horizontal", &lines, &ends),
        [1.0, -1.0]
    );
    // What isn't picked stretches: its far end stays.
    let mut ed = Editor::default();
    let at_ = [v(0.0, 0.0), v(40.0, 3.0), v(80.0, -3.0), v(95.0, 30.0)];
    let (lines, ends) = run_of(&mut ed, &at_, 0, false);
    straightened(&mut ed, "Horizontal", &lines[..2], &ends[..2]);
    assert!(ed.redo());
    assert_eq!(line_of(&ed, lines[2]).1, at_[3]);
    assert!(ed.undo());
    // Unless it is held: then nothing changes, and it says by what.
    let [a, b] = ends[2];
    let value = at_[2].distance(at_[3]);
    relate(&mut ed, Constraint::Distance { a, b, value });
    for p in [b, ends[0][0]] {
        let at = at(&ed, p);
        relate(&mut ed, Constraint::Fix { point: p, at });
    }
    let picks: Vec<OncePick> = lines[..2].iter().map(|id| alone(*id)).collect();
    refused(&mut ed, "Vertical", None, &picks, "held by Distance");
    // Lines that go right round can't all be level, each as long as it is.
    let mut ed = Editor::default();
    let sides = ring(&mut ed, &[v(0.0, 0.0), v(40.0, 0.0), v(9.0, 30.0)], false);
    let picks: Vec<OncePick> = sides.iter().map(|id| alone(*id)).collect();
    let why = "they can't all get there: try one at a time";
    refused(&mut ed, "Horizontal", None, &picks, why);
}

/// Lines that aren't joined but are related, as the solver would stretch one of them: they
/// all get there as long as they were.
#[test]
fn related_lines_that_are_not_joined_keep_their_lengths() {
    let lengths = |ed: &Editor, lines: &[EntityId]| -> Vec<f64> {
        lines.iter().map(|id| long(ed, *id)).collect()
    };
    let check = |ed: &mut Editor, label: &str, stays: Option<EntityId>, lines: &[EntityId]| {
        let (before, was) = (ed.doc.clone(), lengths(ed, lines));
        let picks: Vec<OncePick> = lines.iter().map(|id| alone(*id)).collect();
        let done = ed.relate_once_with(label, stays.map(alone).as_ref(), &picks);
        assert_eq!(done, Ok(Aligned::Moved), "{label}");
        for ((id, was), now) in lines.iter().zip(&was).zip(lengths(ed, lines)) {
            let off = off_by(ed, label, stays, *id, None);
            assert!(off <= 1.0, "{label}: {off} bars off");
            assert!((now - was).abs() < 1e-7, "{label}: {now} long, was {was}");
        }
        let kept = |ed: &Editor| ed.doc.constraints().count();
        assert_eq!(kept(ed), before.constraints().count(), "{label}");
        assert!(ed.undo());
        assert_eq!(ed.doc, before, "{label}");
    };
    for turn in [0.1, 0.17, 0.4, 0.5, 0.7] {
        for o in [DVec2::ZERO, FAR] {
            let u = DVec2::from_angle(turn);
            // Two parallel lines, made level, and parallel to a third.
            let mut ed = Editor::default();
            let a = line(&mut ed, o, o + u * 40.0);
            let b = line(&mut ed, o + v(70.0, 20.0), o + v(70.0, 20.0) + u * 40.0);
            relate(&mut ed, Constraint::Parallel { a, b });
            check(&mut ed, "Horizontal", None, &[a, b]);
            check(&mut ed, "Vertical", None, &[a, b]);
            let c = line(&mut ed, o + v(0.0, 90.0), o + v(30.0, 90.0));
            for label in ["Parallel", "Collinear"] {
                check(&mut ed, label, Some(c), &[a, b]);
            }
            // Two L shapes, leg parallel to leg.
            let mut ed = Editor::default();
            let mut legs = Vec::new();
            for at in [o, o + v(90.0, 30.0)] {
                let corner = at + u * 40.0;
                legs.extend(ell(&mut ed, at, corner, corner + u.perp() * 40.0));
            }
            for k in 0..2 {
                let (a, b) = (legs[k], legs[k + 2]);
                relate(&mut ed, Constraint::Parallel { a, b });
            }
            check(&mut ed, "Horizontal", None, &legs);
            check(&mut ed, "Vertical", None, &legs);
        }
    }
    // Two sides of a shape held square turn it with them.
    let mut ed = Editor::default();
    let u = DVec2::from_angle(0.3);
    let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 20.0), v(0.0, 20.0)];
    let sides = ring(&mut ed, &corners.map(|p| u.rotate(p)), false);
    for k in 0..3 {
        let (a, b) = (sides[k], sides[k + 1]);
        relate(&mut ed, Constraint::Perpendicular { a, b });
    }
    check(&mut ed, "Horizontal", None, &[sides[0], sides[2]]);
    // Where the lengths can't be kept, nothing changes.
    let mut ed = Editor::default();
    let plumb = line(&mut ed, v(0.0, 0.0), v(0.0, 30.0));
    let slanted = line(&mut ed, v(50.0, 10.0), v(70.0, 50.0));
    let (a, b) = (ends(&ed, plumb)[0], ends(&ed, slanted)[0]);
    relate(&mut ed, Constraint::VerticalDistance { a, b, value: 10.0 });
    let why = "they can't all get there: try one at a time";
    let picks = [alone(plumb), alone(slanted)];
    refused(&mut ed, "Vertical", None, &picks, why);
}

/// A turned 40 x 20 rectangle at `o`, held square by relations.
fn held_square(ed: &mut Editor, o: DVec2, turn: f64) -> Vec<EntityId> {
    let u = DVec2::from_angle(turn);
    let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 20.0), v(0.0, 20.0)];
    let sides = ring(ed, &corners.map(|p| o + u.rotate(p)), false);
    for k in 0..3 {
        let (a, b) = (sides[k], sides[k + 1]);
        relate(ed, Constraint::Perpendicular { a, b });
    }
    sides
}

/// A slot turned at the origin, 40 between its centres, as the Slot tool relates it: its two
/// sides, its two round ends and its axis.
fn turned_slot(ed: &mut Editor, turn: f64) -> Vec<EntityId> {
    let u = DVec2::from_angle(turn);
    ed.doc.begin();
    let mut p = |x, y| ed.doc.add_point(u.rotate(v(x, y)));
    let (e1, e2) = (p(0.0, 0.0), p(40.0, 0.0));
    let (p1, p2) = (p(0.0, 8.0), p(40.0, 8.0));
    let (p3, p4) = (p(40.0, -8.0), p(0.0, -8.0));
    let ids = [
        ed.doc.add_line(p1, p2),
        ed.doc.add_line(p3, p4),
        ed.doc.add_arc(e2, p3, p2),
        ed.doc.add_arc(e1, p1, p4),
        ed.doc.add_line(e1, e2),
    ];
    let ids = ids.map(Result::unwrap).to_vec();
    ed.commit("Slot");
    ed.sync();
    for (line, arc) in [(0, 3), (0, 2), (1, 3), (1, 2)] {
        let (a, b) = (ids[line], ids[arc]);
        relate(ed, Constraint::Tangent { a, b });
    }
    let (a, b) = (ids[3], ids[2]);
    relate(ed, Constraint::Equal { a, b });
    ids
}

/// Lines and arcs through `at`, turned at the origin: from which point to which, and an arc's
/// centre.
fn turned_shape(
    ed: &mut Editor,
    turn: f64,
    at: &[DVec2],
    curves: &[(usize, usize, Option<usize>)],
) -> Vec<EntityId> {
    let u = DVec2::from_angle(turn);
    ed.doc.begin();
    let p: Vec<EntityId> = at.iter().map(|p| ed.doc.add_point(u.rotate(*p))).collect();
    let curve = |&(a, b, centre): &(usize, usize, Option<usize>)| match centre {
        Some(c) => ed.doc.add_arc(p[c], p[a], p[b]).unwrap(),
        None => ed.doc.add_line(p[a], p[b]).unwrap(),
    };
    let ids = curves.iter().map(curve).collect();
    ed.commit("Shape");
    ed.sync();
    ids
}

/// A turned 40 x 30 L at `o`, held square by relations.
fn turned_l(ed: &mut Editor, o: DVec2, turn: f64) -> Vec<EntityId> {
    let u = DVec2::from_angle(turn);
    let corners = [
        v(0.0, 0.0),
        v(40.0, 0.0),
        v(40.0, 15.0),
        v(15.0, 15.0),
        v(15.0, 30.0),
        v(0.0, 30.0),
    ];
    let sides = ring(ed, &corners.map(|p| o + u.rotate(p)), false);
    for pair in sides.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        relate(ed, Constraint::Perpendicular { a, b });
    }
    sides
}

/// A 40 x 20 rectangle with corners rounded by 4, held square and tangent by relations, no
/// radius said: its sides and then its corners.
fn turned_rounded(ed: &mut Editor, turn: f64) -> Vec<EntityId> {
    let at = [
        v(4.0, 0.0),
        v(36.0, 0.0),
        v(40.0, 4.0),
        v(40.0, 16.0),
        v(36.0, 20.0),
        v(4.0, 20.0),
        v(0.0, 16.0),
        v(0.0, 4.0),
        v(36.0, 4.0),
        v(36.0, 16.0),
        v(4.0, 16.0),
        v(4.0, 4.0),
    ];
    let sides = [0, 1, 2, 3].map(|k| (2 * k, 2 * k + 1, None));
    let corners = [0, 1, 2, 3].map(|k| (2 * k + 1, (2 * k + 2) % 8, Some(8 + k)));
    let ids = turned_shape(ed, turn, &at, &[sides, corners].concat());
    for k in 0..4 {
        for side in [k, (k + 1) % 4] {
            let (a, b) = (ids[side], ids[4 + k]);
            relate(ed, Constraint::Tangent { a, b });
        }
    }
    for k in 0..3 {
        let (a, b) = (ids[k], ids[k + 1]);
        relate(ed, Constraint::Perpendicular { a, b });
    }
    ids
}

/// A house: walls square to its floor, and a roof whose two sides are held only as long as
/// each other.
fn turned_house(ed: &mut Editor, turn: f64) -> Vec<EntityId> {
    let at = [
        v(0.0, 0.0),
        v(40.0, 0.0),
        v(40.0, 25.0),
        v(20.0, 40.0),
        v(0.0, 25.0),
    ];
    let u = DVec2::from_angle(turn);
    let ids = ring(ed, &at.map(|p| u.rotate(p)), false);
    for b in [ids[1], ids[4]] {
        relate(ed, Constraint::Perpendicular { a: ids[0], b });
    }
    for (a, b) in [(1, 4), (2, 3)] {
        let (a, b) = (ids[a], ids[b]);
        relate(ed, Constraint::Equal { a, b });
    }
    ids
}

/// How long a line is, or a round's radius.
fn size(ed: &Editor, id: EntityId) -> f64 {
    match ed.doc.shape(id) {
        Some(Shape::Line { a, b }) => a.distance(b),
        _ => round(ed, id).1,
    }
}

/// One side of a shape held by relations, picked alone, turns the shape with it at any angle:
/// it gets there, and the rest is as big as it was.
#[test]
fn a_side_of_one_shape_turns_it_and_does_not_stretch_it() {
    type Draw = fn(&mut Editor, f64) -> Vec<EntityId>;
    let square: Draw = |ed, turn| held_square(ed, DVec2::ZERO, turn);
    let turned = |draw: Draw, turn: i32| {
        let mut ed = Editor::default();
        let ids = draw(&mut ed, f64::from(turn).to_radians());
        let stays = line(&mut ed, v(0.0, 60.0), v(30.0, 60.0));
        (ed, ids, stays)
    };
    let shapes: [(&str, Draw); 5] = [
        ("slot", turned_slot),
        ("square", square),
        ("L", |ed, turn| turned_l(ed, DVec2::ZERO, turn)),
        ("rounded", turned_rounded),
        ("house", turned_house),
    ];
    for (name, draw) in shapes {
        for label in ["Horizontal", "Vertical", "Parallel", "Perpendicular"] {
            for (turn, side) in (5..=175).step_by(10).flat_map(|t| [(t, 0), (t, 1)]) {
                let (mut ed, ids, stays) = turned(draw, turn);
                let was: Vec<f64> = ids.iter().map(|id| size(&ed, *id)).collect();
                let related = matches!(label, "Parallel" | "Perpendicular");
                let stays = related.then(|| alone(stays));
                let done = ed.relate_once_with(label, stays.as_ref(), &[alone(ids[side])]);
                let what = format!("{name}, {label}, {turn}, side {side}");
                assert_eq!(done, Ok(Aligned::Moved), "{what}");
                for (id, was) in ids.iter().zip(&was) {
                    let now = size(&ed, *id);
                    assert!((now - was).abs() < 1e-6, "{what}: {was} is now {now}");
                }
            }
        }
    }
    // Nor, brought along a line, is a side that no dimension holds left next to nothing.
    for turn in (5..=175).step_by(5) {
        let mut ed = Editor::default();
        let sides = turned_l(&mut ed, DVec2::ZERO, f64::from(turn).to_radians());
        let was: Vec<f64> = sides.iter().map(|id| long(&ed, *id)).collect();
        for (id, value) in sides.iter().zip(&was).take(4) {
            let [a, b] = ends(&ed, *id);
            let value = *value;
            relate(&mut ed, Constraint::Distance { a, b, value });
        }
        let stays = line(&mut ed, v(0.0, 60.0), v(30.0, 60.0));
        made(&mut ed, "Collinear", &alone(stays), &[alone(sides[0])]);
        for (id, was) in sides.iter().zip(&was) {
            let now = long(&ed, *id);
            assert!((now - was).abs() < 1e-6, "{turn}: {was} is now {now}");
        }
    }
    // Brought to a line further off, it turns first: only the sides that join it are pulled
    // long, and the one across from it stays.
    for turn in (5..=175).step_by(10) {
        for side in [0, 1] {
            let (mut ed, ids, stays) = turned(square, turn);
            let across = ids[side + 2];
            let was = long(&ed, across);
            made(&mut ed, "Collinear", &alone(stays), &[alone(ids[side])]);
            let grown = long(&ed, across) / was;
            assert!((0.9..1.1).contains(&grown), "{turn}, side {side}: {grown}");
        }
    }
}

/// One side of each of several shapes that nothing ties together ends exactly as it does with
/// that shape picked alone; and if one of them is refused, all are.
#[test]
fn a_side_of_each_of_several_shapes_goes_as_each_does_alone() {
    for label in ["Horizontal", "Vertical", "Parallel"] {
        for turn in (5..=85).step_by(10) {
            for (side, held) in [(0, false), (0, true), (1, false), (1, true)] {
                let mut ed = Editor::default();
                let stays = line(&mut ed, v(0.0, 300.0), v(30.0, 300.0));
                let shapes: Vec<Vec<EntityId>> = (0..3)
                    .map(|k| {
                        let turn = f64::from(turn + 2 * k).to_radians();
                        held_square(&mut ed, v(150.0 * f64::from(k), 0.0), turn)
                    })
                    .collect();
                if held {
                    // The side across from it can't go with it.
                    for point in ends(&ed, shapes[1][side + 2]) {
                        let at = at(&ed, point);
                        relate(&mut ed, Constraint::Fix { point, at });
                    }
                }
                let stays = (label == "Parallel").then(|| alone(stays));
                let picks: Vec<OncePick> = shapes.iter().map(|s| alone(s[side])).collect();
                let what = format!("{label}, {turn}, side {side}, held {held}");
                let before = ed.doc.clone();
                let each: Vec<Option<Vec<f64>>> = (picks.iter().zip(&shapes))
                    .map(|(pick, sides)| {
                        let pick = std::slice::from_ref(pick);
                        ed.relate_once_with(label, stays.as_ref(), pick).ok()?;
                        let lengths = sides.iter().map(|id| long(&ed, *id)).collect();
                        assert!(ed.undo());
                        Some(lengths)
                    })
                    .collect();
                assert_eq!(ed.doc, before, "{what}");
                let ok = each.iter().map(Option::is_some).collect::<Vec<_>>();
                assert_eq!(ok, [true, !held, true], "{what}");
                let done = ed.relate_once_with(label, stays.as_ref(), &picks);
                let Some(each) = each.into_iter().collect::<Option<Vec<_>>>() else {
                    assert!(done.is_err(), "{what}");
                    assert_eq!(ed.doc, before, "{what}");
                    continue;
                };
                assert_eq!(done, Ok(Aligned::Moved), "{what}");
                for (sides, alone) in shapes.iter().zip(&each) {
                    for (id, alone) in sides.iter().zip(alone) {
                        let now = long(&ed, *id);
                        assert!((now - alone).abs() < 1e-9, "{what}: {now}, not {alone}");
                    }
                }
            }
        }
    }
}

/// Where the shapes are tied together, they go at once, and the sides that weren't picked are
/// as long as they were.
#[test]
fn a_side_of_each_of_several_related_shapes_does_not_stretch_the_rest() {
    for label in ["Horizontal", "Vertical", "Parallel"] {
        for (turn, draw) in (5..=85)
            .step_by(10)
            .flat_map(|t| [(t, held_square as fn(&mut _, _, _) -> _), (t, turned_l)])
        {
            for (side, tie) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
                let mut ed = Editor::default();
                let stays = line(&mut ed, v(0.0, 300.0), v(30.0, 300.0));
                let turn = f64::from(turn).to_radians();
                let one: Vec<EntityId> = draw(&mut ed, v(0.0, 0.0), turn);
                let two: Vec<EntityId> = draw(&mut ed, v(150.0, 0.0), turn);
                let all = [&one[..], &two].concat();
                let was: Vec<f64> = all.iter().map(|id| long(&ed, *id)).collect();
                let (a, b) = (one[0], two[0]);
                let tied = match tie {
                    0 => Constraint::Parallel { a, b },
                    1 => Constraint::Equal { a, b },
                    _ => Constraint::HorizontalDistance {
                        a: ends(&ed, a)[0],
                        b: ends(&ed, b)[0],
                        value: 150.0,
                    },
                };
                relate(&mut ed, tied);
                let stays = (label == "Parallel").then(|| alone(stays));
                let picks = [alone(one[side]), alone(two[side])];
                let done = ed.relate_once_with(label, stays.as_ref(), &picks);
                let what = format!("{label}, {turn}, side {side}, tie {tie}");
                assert_eq!(done, Ok(Aligned::Moved), "{what}");
                for (id, was) in all.iter().zip(&was) {
                    let now = long(&ed, *id);
                    assert!((now - was).abs() < 1e-6, "{what}: {was} is now {now}");
                }
            }
        }
    }
    // Also a long row of them, which the solver takes to a coarser bar.
    let mut ed = Editor::default();
    let row: Vec<Vec<EntityId>> = (0..100)
        .map(|k| held_square(&mut ed, v(150.0 * f64::from(k), 0.0), 0.7))
        .collect();
    for pair in row.windows(2) {
        let (a, b) = (pair[0][0], pair[1][0]);
        relate(&mut ed, Constraint::Parallel { a, b });
    }
    let picks: Vec<OncePick> = row.iter().map(|sides| alone(sides[0])).collect();
    let done = ed.relate_once_with("Horizontal", None, &picks);
    assert_eq!(done, Ok(Aligned::Moved));
    for sides in &row {
        assert!((long(&ed, sides[0]) - 40.0).abs() < 1e-7);
        assert!((18.0..22.0).contains(&long(&ed, sides[1])));
    }
}

/// A line hanging from an end of the picked side leaves the shape free to turn about that end,
/// also where the line is the one that stays, is level, is fixed at its far end, or carries on
/// into another shape, and where it is held as long as the side. So does the end of the one that stays, held on the picked side.
#[test]
fn a_line_hanging_from_a_shape_does_not_keep_it_from_turning() {
    type Draw = fn(&mut Editor, f64) -> Vec<EntityId>;
    let shapes: [(&str, Draw); 4] = [
        ("square", |ed, turn| held_square(ed, DVec2::ZERO, turn)),
        ("L", |ed, turn| turned_l(ed, DVec2::ZERO, turn)),
        ("slot", turned_slot),
        ("house", turned_house),
    ];
    let hangs = [
        "stays",
        "stays, equal",
        "level",
        "level, equal",
        "sized",
        "fixed",
        "link",
    ];
    // (What stays is only for Parallel.)
    let hangs = hangs
        .iter()
        .map(|hang| (*hang, "Parallel"))
        .chain(hangs[2..].iter().map(|hang| (*hang, "Horizontal")));
    for (name, draw) in shapes {
        for (hang, label) in hangs.clone() {
            for (turn, side, end) in (5..=175)
                .step_by(40)
                .flat_map(|t| [(t, 0, 0), (t, 0, 1), (t, 1, 0), (t, 1, 1)])
            {
                let mut ed = Editor::default();
                let ids = draw(&mut ed, f64::from(turn).to_radians());
                let corner = ends(&ed, ids[side])[end];
                let from = at(&ed, corner);
                let equal = hang.ends_with("equal");
                let far = if equal { long(&ed, ids[side]) } else { 60.0 };
                let hung = line(&mut ed, from, from + v(far, 0.0));
                let [a, b] = ends(&ed, hung);
                relate(&mut ed, Constraint::Coincident { a: corner, b: a });
                if equal {
                    let (a, b) = (hung, ids[side]);
                    relate(&mut ed, Constraint::Equal { a, b });
                }
                let hung_stays = hang.starts_with("stays");
                match hang {
                    _ if hung_stays => {}
                    "fixed" => {
                        let at = at(&ed, b);
                        relate(&mut ed, Constraint::Fix { point: b, at });
                    }
                    _ => {
                        relate(&mut ed, Constraint::Horizontal { line: hung });
                    }
                }
                if matches!(hang, "sized" | "link") {
                    relate(&mut ed, Constraint::Distance { a, b, value: 60.0 });
                }
                if hang == "link" {
                    let next = held_square(&mut ed, from + v(60.0, 0.0), 0.5);
                    let a = ends(&ed, next[0])[0];
                    relate(&mut ed, Constraint::Coincident { a, b });
                }
                let stays = if hung_stays {
                    hung
                } else {
                    line(&mut ed, v(0.0, 90.0), v(30.0, 90.0))
                };
                let was: Vec<f64> = ids.iter().map(|id| size(&ed, *id)).collect();
                let stays = (label == "Parallel").then(|| alone(stays));
                let done = ed.relate_once_with(label, stays.as_ref(), &[alone(ids[side])]);
                let what = format!("{name}, {hang}, {label}, {turn}, side {side}, end {end}");
                assert_eq!(done, Ok(Aligned::Moved), "{what}");
                for (id, was) in ids.iter().zip(&was) {
                    let now = size(&ed, *id);
                    assert!((now - was).abs() < 1e-6, "{what}: {was} is now {now}");
                }
            }
        }
    }
    for turn in [5, 155, 165, 175] {
        let mut ed = Editor::default();
        let ids = turned_l(&mut ed, DVec2::ZERO, f64::from(turn).to_radians());
        let stays = line(&mut ed, v(0.0, 60.0), v(30.0, 60.0));
        let (point, curve) = (ends(&ed, stays)[0], ids[0]);
        let on = Constraint::PointOnCurve { point, curve };
        assert!(ed.add_constraints("On curve", &[on]).is_ok());
        let was: Vec<f64> = ids.iter().map(|id| size(&ed, *id)).collect();
        made(&mut ed, "Perpendicular", &alone(stays), &[alone(ids[0])]);
        for (id, was) in ids.iter().zip(&was) {
            let now = size(&ed, *id);
            assert!((now - was).abs() < 1e-6, "{turn}: {was} is now {now}");
        }
    }
}

/// Two squares that share a corner, with something as large as the other's on each (a hole, or
/// a line hanging from it): a side of one at that corner turns to one of the other, which stays.
#[test]
fn a_turn_does_not_go_by_equal_to_the_shape_that_stays() {
    for hole in [true, false] {
        for turn in [20, 65, 110, 155] {
            for (side, other, label) in [
                (0, 0, "Parallel"),
                (0, 3, "Perpendicular"),
                (3, 0, "Perpendicular"),
                (3, 3, "Parallel"),
            ] {
                let mut ed = Editor::default();
                let mine = held_square(&mut ed, DVec2::ZERO, f64::from(turn).to_radians());
                let its = held_square(&mut ed, DVec2::ZERO, 3.4);
                let corner = |ed: &Editor, sides: &[EntityId], k: usize| ends(ed, sides[k])[0];
                let (a, b) = (corner(&ed, &mine, 0), corner(&ed, &its, 0));
                relate(&mut ed, Constraint::Coincident { a, b });
                let mut on = |sides: &[EntityId]| {
                    let corner = corner(&ed, sides, 2);
                    let from = at(&ed, corner);
                    let (id, b) = if hole {
                        let id = circle(&mut ed, from, 3.0);
                        let mut points = ed.doc.defining_points([id]).into_iter();
                        (id, points.next().expect("its centre"))
                    } else {
                        let id = line(&mut ed, from, from + v(0.0, 25.0));
                        (id, ends(&ed, id)[0])
                    };
                    relate(&mut ed, Constraint::Coincident { a: corner, b });
                    id
                };
                let (a, b) = (on(&mine), on(&its));
                relate(&mut ed, Constraint::Equal { a, b });
                let was: Vec<_> = its.iter().map(|id| line_of(&ed, *id)).collect();
                made(&mut ed, label, &alone(its[other]), &[alone(mine[side])]);
                let what = format!("hole {hole}, {turn}, {side}, {other}, {label}");
                for (id, was) in its.iter().zip(&was) {
                    assert_eq!(line_of(&ed, *id), *was, "{what}");
                }
                for (id, was) in mine.iter().zip([40.0, 20.0, 40.0, 20.0]) {
                    assert!((long(&ed, *id) - was).abs() < 1e-6, "{what}");
                }
            }
        }
    }
}

/// Lines that hang from the shape that turns go with it at their lengths, also where they are
/// as long as a side of the shape that stays.
#[test]
fn a_line_as_long_as_a_side_of_the_shape_that_stays_keeps_its_length() {
    for further in [false, true] {
        let mut ed = Editor::default();
        let mine = held_square(&mut ed, DVec2::ZERO, 0.3);
        let its = held_square(&mut ed, v(200.0, 0.0), 1.0);
        let mut from = ends(&ed, mine[2])[0];
        let mut hung = Vec::new();
        for (far, b) in [(20.0, its[1]), (40.0, mine[0])] {
            let there = at(&ed, from);
            let a = line(&mut ed, there, there + v(far, 0.0));
            let [near, end] = ends(&ed, a);
            relate(&mut ed, Constraint::Coincident { a: from, b: near });
            relate(&mut ed, Constraint::Equal { a, b });
            hung.push((a, far));
            from = end;
            if !further {
                break;
            }
        }
        let was: Vec<_> = its.iter().map(|id| line_of(&ed, *id)).collect();
        made(&mut ed, "Parallel", &alone(its[0]), &[alone(mine[0])]);
        for (id, was) in its.iter().zip(&was) {
            assert_eq!(line_of(&ed, *id), *was);
        }
        let mine = mine.iter().copied().zip([40.0, 20.0, 40.0, 20.0]);
        for (id, was) in mine.chain(hung) {
            assert!((long(&ed, id) - was).abs() < 1e-6, "{further}: {was}");
        }
    }
}

/// A trapezoid on a level base, its legs as long as each other.
fn level_trapezoid(ed: &mut Editor) -> Vec<EntityId> {
    let at = [v(0.0, 0.0), v(40.0, 0.0), v(34.0, 20.0), v(6.0, 20.0)];
    let sides = ring(ed, &at, false);
    relate(ed, Constraint::Horizontal { line: sides[0] });
    let (a, b) = (sides[1], sides[3]);
    relate(ed, Constraint::Equal { a, b });
    sides
}

/// Four sides that all keep their lengths, on a base that is fixed or else level.
fn four_bars(ed: &mut Editor, fixed: bool) -> Vec<EntityId> {
    let at = [v(0.0, 0.0), v(40.0, 0.0), v(45.0, 17.5), v(5.0, 20.0)];
    let sides = ring(ed, &at, false);
    if fixed {
        for point in ends(ed, sides[0]) {
            let at = self::at(ed, point);
            relate(ed, Constraint::Fix { point, at });
        }
    } else {
        relate(ed, Constraint::Horizontal { line: sides[0] });
    }
    for id in &sides[usize::from(fixed)..] {
        let ([a, b], value) = (ends(ed, *id), long(ed, *id));
        relate(ed, Constraint::Distance { a, b, value });
    }
    sides
}

/// A shape on a base that is level, or fixed at both ends, can't turn with another of its
/// sides: it bends to that side from where it is. No side ends far from its size, no corner
/// turns inside out where the turn is a small one, and what is tied to the base stays.
#[test]
fn a_side_of_a_shape_that_cannot_turn_bends_it_from_where_it_is() {
    type Draw = fn(&mut Editor) -> Vec<EntityId>;
    type Case = (&'static str, Draw, &'static [usize], i32, i32, f64);
    // Which way each corner turns.
    let corners = |ed: &Editor, sides: &[EntityId]| -> Vec<bool> {
        let along = sides.iter().map(|id| line_of(ed, *id));
        let along: Vec<DVec2> = along.map(|(a, b)| b - a).collect();
        let next = along.iter().cycle().skip(1);
        let turns = along.iter().zip(next);
        turns.map(|(a, b)| a.perp_dot(*b) > 0.0).collect()
    };
    // The sides that are picked, the most they turn, the most that keeps the corners, and how
    // much a side may grow or shrink.
    let cases: [Case; 3] = [
        ("trapezoid", level_trapezoid, &[1, 2, 3], 85, 25, 0.6),
        (
            "level bars",
            |ed| four_bars(ed, false),
            &[1, 3],
            50,
            50,
            1e-6,
        ),
        (
            "fixed bars",
            |ed| four_bars(ed, true),
            &[1, 3],
            50,
            50,
            1e-6,
        ),
    ];
    for (name, draw, picks, most, keeps, slack) in cases {
        for (turn, side) in (-most..=most)
            .step_by(5)
            .flat_map(|turn| picks.iter().map(move |side| (turn, *side)))
        {
            // (A side of the fixed one turns, but can't be slid along as well.)
            let labels = ["Parallel", "Collinear"];
            for label in &labels[..if name == "fixed bars" { 1 } else { 2 }] {
                let mut ed = Editor::default();
                let sides = draw(&mut ed);
                let tied = turned_l(&mut ed, v(150.0, 0.0), 0.0);
                let (a, b) = (sides[0], tied[0]);
                relate(&mut ed, Constraint::Parallel { a, b });
                let (a, b) = line_of(&ed, sides[side]);
                let u = DVec2::from_angle(f64::from(turn).to_radians());
                let u = u.rotate((b - a).normalize());
                let from = if *label == "Collinear" {
                    a.midpoint(b)
                } else {
                    v(0.0, 300.0)
                };
                let stays = line(&mut ed, from + u * 200.0, from + u * 230.0);
                let was: Vec<f64> = sides.iter().map(|id| long(&ed, *id)).collect();
                let turned = corners(&ed, &sides);
                let of_tied = |ed: &Editor| tied.iter().map(|id| line_of(ed, *id).0).collect();
                let there: Vec<DVec2> = of_tied(&ed);
                let picks = [alone(sides[side])];
                let what = format!("{name}, {label}, {turn}, side {side}");
                let done = ed.relate_once_with(label, Some(&alone(stays)), &picks);
                assert!(done.is_ok(), "{what}: {done:?}");
                for (id, was) in sides.iter().zip(&was) {
                    let now = long(&ed, *id);
                    let grown = (now / was).max(was / now);
                    assert!(grown < 1.0 + slack, "{what}: {was} is now {now}");
                }
                assert!(
                    turn.abs() > keeps || corners(&ed, &sides) == turned,
                    "{what}"
                );
                for (now, was) in of_tied(&ed).iter().zip(&there) {
                    assert!(now.distance(*was) < 1e-6, "{what}: {was} is now {now}");
                }
            }
        }
    }
}

/// A shape picked whole with a line that runs on from it: both turn, the shape keeping its size
/// and what holds it square, and the line its length, still joined.
#[test]
fn a_shape_and_the_line_joined_to_it_go_together() {
    for level in [false, true] {
        for (label, square) in [("Horizontal", "Vertical"), ("Vertical", "Horizontal")] {
            let mut ed = Editor::default();
            let turn = DVec2::from_angle(if level { 0.0 } else { 0.3 });
            let to = |x: f64, y: f64| turn.rotate(v(x, y));
            let corners = [to(0.0, 0.0), to(40.0, 0.0), to(40.0, 25.0), to(0.0, 25.0)];
            let sides = ring(&mut ed, &corners, level);
            let corner = ends(&ed, sides[1])[1];
            ed.doc.begin();
            let end = ed.doc.add_point(to(70.0, 38.0));
            let tail = ed.doc.add_line(corner, end).unwrap();
            ed.commit("Tail");
            ed.sync();
            let long = |ed: &Editor, id| line_of(ed, id).0.distance(line_of(ed, id).1);
            let all = [&sides[..], &[tail]].concat();
            let was: Vec<f64> = all.iter().map(|id| long(&ed, *id)).collect();
            let relations = ed.doc.constraints().count();
            let picks = [whole(sides[0], &sides), alone(tail)];
            let done = ed.relate_once_with(label, None, &picks);
            assert_eq!(done, Ok(Aligned::Moved), "{label}, {level}");
            for (id, axis) in [
                (sides[0], label),
                (tail, label),
                (sides[1], square),
                (sides[2], label),
            ] {
                assert!(off_by(&ed, axis, None, id, None) <= 1.0, "{label}, {level}");
            }
            for (id, was) in all.iter().zip(&was) {
                assert!((long(&ed, *id) - was).abs() < 1e-7, "{label}, {level}");
            }
            assert_eq!(ed.doc.constraints().count(), relations, "{label}, {level}");
            assert_eq!(ends(&ed, tail)[0], ends(&ed, sides[1])[1]);
        }
    }
}

/// Open runs at random, however they bend: no length changes, and none folds over the one
/// before unless it doubled back on it.
#[test]
fn runs_at_random_keep_their_lengths() {
    for seed in 0..600 {
        let mut dice = Dice(seed * 0x9E37_79B9 + 7);
        for _ in 0..4 {
            dice.unit();
        }
        let o = if seed % 3 == 2 { FAR } else { DVec2::ZERO };
        let bend = dice.of(&[0.2, 1.5, 3.1]);
        let mut way = dice.between(0.0, 6.2);
        let mut at_ = vec![dice.place(o)];
        for _ in 0..2 + dice.below(5) {
            let length = dice.between(3.0, 60.0);
            at_.push(at_[at_.len() - 1] + DVec2::from_angle(way) * length);
            way += dice.between(-bend, bend);
        }
        let backwards = dice.below(1 << (at_.len() - 1));
        let mut ed = Editor::default();
        let (mut lines, ends) = run_of(&mut ed, &at_, backwards, dice.odds(0.3));
        // (Picked in any order.)
        for k in (1..lines.len()).rev() {
            lines.swap(k, dice.below(k + 1));
        }
        for label in ["Horizontal", "Vertical"] {
            let ways = straightened(&mut ed, label, &lines, &ends);
            for (k, w) in ways.windows(2).enumerate() {
                let turned = (at_[k + 1] - at_[k]).dot(at_[k + 2] - at_[k + 1]);
                assert!(w[0] == w[1] || turned < 0.0, "seed {seed}, {label}: {k}");
            }
        }
    }
}

/// Horizontal and Vertical turn every line picked, the last too; points go to the last.
#[test]
fn level_and_plumb_turn_every_line_and_bring_points_to_the_last() {
    for o in [DVec2::ZERO, FAR] {
        for (label, i) in [("Horizontal", 0), ("Vertical", 1)] {
            let mut ed = Editor::default();
            let one = line(&mut ed, o, o + v(10.0, 6.0));
            let two = line(&mut ed, o + v(30.0, 0.0), o + v(38.0, -11.0));
            let middle = |ed: &Editor, id| {
                let (a, b) = line_of(ed, id);
                (a + b) / 2.0
            };
            let was = middle(&ed, two);
            let before = ed.doc.clone();
            let done = ed.relate_once_with(label, Some(&alone(two)), &[alone(one)]);
            assert_eq!(done, Ok(Aligned::Moved));
            for id in [one, two] {
                assert!(off_by(&ed, label, None, id, None) <= 1.0, "{label}");
            }
            assert!(middle(&ed, two).distance(was) < 1e-8, "about its middle");
            assert_eq!(ed.doc.constraints().count(), 0);
            assert!(ed.undo());
            assert_eq!(ed.doc, before);
            // One alone needs nothing to stay.
            let done = ed.relate_once_with(label, None, &[alone(one)]);
            assert_eq!(done, Ok(Aligned::Moved));

            let [p, q, r] =
                [v(3.0, 4.0), v(9.0, -2.0), v(-8.0, 1.0)].map(|p| point(&mut ed, o + p));
            let was = at(&ed, p);
            made(&mut ed, label, &alone(r), &[alone(p), alone(q)]);
            // Only the one way.
            assert_eq!(at(&ed, p).to_array()[i], was.to_array()[i], "{label}");
        }
    }
}

#[test]
fn points_get_there_and_the_last_stays() {
    for o in [DVec2::ZERO, FAR] {
        let mut ed = Editor::default();
        let l = line(&mut ed, o, o + v(40.0, 17.0));
        let c = circle(&mut ed, o + v(-30.0, 8.0), 11.0);
        let [p, q] = [v(3.0, 25.0), v(90.0, -2.0)].map(|p| point(&mut ed, o + p));
        made(&mut ed, "Coincident", &alone(q), &[alone(p)]);
        assert_eq!(ed.doc.constraints().count(), 0, "they aren't joined");
        ed.undo();
        // To a line as it runs on past its ends, and to a circle; or it to the point.
        for curve in [l, c] {
            made(&mut ed, "On curve", &alone(curve), &[alone(p), alone(q)]);
            ed.undo();
            made(&mut ed, "On curve", &alone(p), &[alone(curve)]);
            ed.undo();
        }
        made(&mut ed, "Midpoint", &alone(l), &[alone(p)]);
        ed.undo();
        made(&mut ed, "Midpoint", &alone(p), &[alone(l)]);
        ed.undo();
        // The nearest place on them.
        let (a, b) = line_of(&ed, l);
        let foot = a + (b - a) * ((at(&ed, p) - a).dot(b - a) / (b - a).length_squared());
        made(&mut ed, "On curve", &alone(l), &[alone(p)]);
        assert!(at(&ed, p).distance(foot) < 1e-8);
    }
}

/// With the middle of a line clicked last, the line stays and the point goes to it.
#[test]
fn with_the_middle_clicked_last_the_point_moves() {
    let mut ed = Editor::default();
    let l = line(&mut ed, v(0.0, 0.0), v(40.0, 17.0));
    let p = point(&mut ed, v(3.0, 25.0));
    let middle = OncePick {
        go_by: GoBy::Midpoint(l),
        ..alone(l)
    };
    made(&mut ed, "Midpoint", &middle, &[alone(p)]);
    assert_eq!(at(&ed, p), v(20.0, 8.5));
    ed.undo();
    refused(
        &mut ed,
        "On curve",
        Some(&middle),
        &[alone(p)],
        "doesn't fit this selection",
    );
}

#[test]
fn rounds_get_there_and_the_last_stays() {
    for o in [DVec2::ZERO, FAR] {
        for label in ["Concentric", "Equal", "Coradial"] {
            let mut ed = Editor::default();
            let stays = circle(&mut ed, o + v(3.0, 4.0), 12.5);
            let one = circle(&mut ed, o + v(-40.0, 9.0), 3.1);
            let two = arc(
                &mut ed,
                o + v(50.0, 0.0),
                o + v(57.0, 0.0),
                o + v(50.0, 7.0),
            );
            let was = (round(&ed, one), round(&ed, two));
            made(&mut ed, label, &alone(stays), &[alone(one), alone(two)]);
            let now = (round(&ed, one), round(&ed, two));
            if label == "Concentric" {
                assert_eq!(now.0.1, was.0.1);
                assert!((now.1.1 - was.1.1).abs() < 1e-8);
            }
            if label == "Equal" {
                assert!(now.0.0.distance(was.0.0) < 1e-8, "about its centre");
                assert!(now.1.0.distance(was.1.0) < 1e-8, "about its centre");
            }
        }
    }
}

/// A line and a circle slide together, whichever stays, on the side they are on; two circles
/// touch outside or inside, whichever is nearer.
#[test]
fn tangent_slides_the_short_way() {
    for o in [DVec2::ZERO, FAR] {
        for side in [1.0, -1.0] {
            let mut ed = Editor::default();
            let l = line(&mut ed, o, o + v(40.0, 0.0));
            let c = circle(&mut ed, o + v(10.0, 30.0 * side), 6.0);
            made(&mut ed, "Tangent", &alone(l), &[alone(c)]);
            let (centre, r) = round(&ed, c);
            assert!((centre - o).distance(v(10.0, 6.0 * side)) < 1e-8);
            assert_eq!(r, 6.0);
            ed.undo();
            made(&mut ed, "Tangent", &alone(c), &[alone(l)]);
            assert!((line_of(&ed, l).0 - o).distance(v(0.0, 24.0 * side)) < 1e-8);
        }
        for (x, r, to) in [(30.0, 4.0, 14.0), (3.0, 4.0, 6.0), (3.0, 10.0, 20.0)] {
            let mut ed = Editor::default();
            let stays = circle(&mut ed, o, 10.0);
            let c = circle(&mut ed, o + v(x, 0.0), r);
            made(&mut ed, "Tangent", &alone(stays), &[alone(c)]);
            assert!((round(&ed, c).0 - o).distance(v(to, 0.0)) < 1e-8, "{x} {r}");
        }
    }
    // Several circles to the line, but not a line that isn't last with several.
    let mut ed = Editor::default();
    let l = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    let k = line(&mut ed, v(0.0, 90.0), v(40.0, 95.0));
    let c = circle(&mut ed, v(10.0, 30.0), 6.0);
    let d = circle(&mut ed, v(20.0, -30.0), 7.0);
    made(&mut ed, "Tangent", &alone(l), &[alone(c), alone(d)]);
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(c)),
        &[alone(d), alone(k)],
        "pick the line last",
    );
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(l)),
        &[alone(c), alone(k)],
        "pick the circle last",
    );
}

/// Where the two meet at an end, one turns there until they run straight on, and doesn't fold
/// back over the other.
#[test]
fn tangent_turns_where_they_meet() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let mut p = |x, y| ed.doc.add_point(v(x, y));
    let (a, b, k, e) = (p(0.0, 0.0), p(20.0, 0.0), p(23.0, 4.0), p(28.0, 4.0));
    let (c, f, g, h) = (p(20.0, 50.0), p(24.0, 53.0), p(30.0, 52.0), p(33.0, 60.0));
    let d = p(0.0, 47.0);
    let l = ed.doc.add_line(a, b).unwrap();
    let r = ed.doc.add_arc(k, b, e).unwrap();
    let m = ed.doc.add_line(d, c).unwrap();
    let pen = ed.doc.add_bezier(c, f, g, h).unwrap();
    ed.commit("Curves");
    ed.sync();
    for (stays, moves, corner) in [(l, r, b), (r, l, b), (m, pen, c), (pen, m, c)] {
        let (before, there) = (ed.doc.clone(), at(&ed, corner));
        let still = bits(&ed, &[stays]);
        let done = ed.relate_once_with("Tangent", Some(&alone(stays)), &[alone(moves)]);
        assert_eq!(done, Ok(Aligned::Moved));
        let way = |id| ed.doc.end_direction(id, corner).unwrap();
        assert!(
            (way(stays).dot(way(moves)) + 1.0).abs() < 1e-12,
            "straight on"
        );
        assert_eq!(at(&ed, corner), there);
        assert_eq!(bits(&ed, &[stays]), still);
        assert!(ed.undo());
        assert_eq!(ed.doc, before);
    }
    // An end that only touches a circle, sharing nothing with it: it turns there too.
    let mut ed = Editor::default();
    let c = circle(&mut ed, v(0.0, 0.0), 5.0);
    let l = line(&mut ed, v(3.0, 4.0), v(20.0, 9.0));
    made(&mut ed, "Tangent", &alone(c), &[alone(l)]);
    assert!(line_of(&ed, l).0.distance(v(3.0, 4.0)) < 1e-12);
    // Right across it, it meets it twice.
    let across = line(&mut ed, v(-3.0, 4.0), v(4.0, 3.0));
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(c)),
        &[alone(across)],
        "it meets the other in two places",
    );
}

/// A kilometre out, an end half a micron off a circle doesn't touch it: the line slides (the
/// solver told these apart wrongly once, #362).
#[test]
fn an_end_near_a_circle_far_out_is_not_on_it() {
    let mut ed = Editor::default();
    let c = circle(&mut ed, FAR, 5.0);
    let l = line(&mut ed, FAR + v(3.0, 4.0 + 5e-7), FAR + v(20.0, 9.0));
    let was = edge(&ed, l).direction();
    made(&mut ed, "Tangent", &alone(c), &[alone(l)]);
    assert!(
        edge(&ed, l).direction().perp_dot(was).abs() < 1e-9,
        "it slid"
    );
}

/// The line stays, and of the points the one clicked later, wherever the line comes.
#[test]
fn symmetric_moves_the_point_clicked_first_wherever_the_axis_comes() {
    for o in [DVec2::ZERO, FAR] {
        let mut ed = Editor::default();
        let axis = line(&mut ed, o, o + v(40.0, 17.0));
        let first = point(&mut ed, o + v(3.0, 25.0));
        let later = point(&mut ed, o + v(30.0, -8.0));
        let (f, l, a) = (alone(first), alone(later), alone(axis));
        for order in [[&f, &l, &a], [&f, &a, &l], [&a, &f, &l]] {
            let before = ed.doc.clone();
            let was = bits(&ed, &[later, axis]);
            let others = [order[0].clone(), order[1].clone()];
            let done = ed.relate_once_with("Symmetric", Some(order[2]), &others);
            assert_eq!(done, Ok(Aligned::Moved));
            assert!(off_by(&ed, "Symmetric", Some(later), first, Some(axis)) <= 1.0);
            assert_eq!(bits(&ed, &[later, axis]), was);
            assert!(ed.undo());
            assert_eq!(ed.doc, before);
        }
        let picks = [f, l, a];
        let why = "Shift-click the point that should stay";
        refused(&mut ed, "Symmetric", None, &picks, why);
    }
}

/// The solver calls an unmet Coincident, Horizontal, Vertical or Concentric met: it has no row
/// for them. Once can't go by that.
#[test]
fn met_is_false_for_an_unmet_coincident_level_or_concentric() {
    let mut ed = Editor::default();
    let line = line(&mut ed, v(0.0, 0.0), v(10.0, 1.0));
    let [a, b] = ends(&ed, line);
    let (p, q) = (
        circle(&mut ed, v(0.0, 9.0), 2.0),
        circle(&mut ed, v(1.0, 9.0), 2.0),
    );
    for c in [
        Constraint::Coincident { a, b },
        Constraint::Horizontal { line },
        Constraint::Vertical { line },
        Constraint::HorizontalPoints { a, b },
        Constraint::VerticalPoints { a, b },
        Constraint::Concentric { a: p, b: q },
        Constraint::Coradial { a: p, b: q },
    ] {
        assert!(!ed.is_met(&c), "{c:?}");
    }
    assert!(ed.is_met(&Constraint::Equal { a: p, b: q }));
    // Two circles' Equal it holds to their distance from the origin, not to their size.
    let p = circle(&mut ed, FAR, 2.0);
    let q = circle(&mut ed, FAR + v(9.0, 0.0), 2.0 + 1e-5);
    assert!(!ed.is_met(&Constraint::Equal { a: p, b: q }));
}

// ----- What moves ------------------------------------------------------------------------------

/// A rectangle picked whole turns as one by the side clicked, keeping its size and its square
/// corners, and stays square after.
#[test]
fn a_rectangle_picked_as_a_chain_turns_rigid_by_the_clicked_side() {
    for o in [DVec2::ZERO, FAR] {
        for level in [false, true] {
            for k in 0..4 {
                for label in ["Parallel", "Perpendicular", "Collinear"] {
                    let mut ed = Editor::default();
                    let stays = line(&mut ed, o, o + v(100.0, 35.0));
                    let sides = rect(&mut ed, o + v(20.0, 60.0), o + v(50.0, 75.0), level);
                    let shape = lengths(&ed, &sides);
                    made(&mut ed, label, &alone(stays), &[whole(sides[k], &sides)]);
                    assert!(near(&shape, &lengths(&ed, &sides)), "{label} {k}");
                }
            }
        }
    }
}

#[test]
fn a_dragged_corner_after_it_stays_square() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    made(
        &mut ed,
        "Parallel",
        &alone(stays),
        &[whole(sides[0], &sides)],
    );
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Turned: its level and plumb relations now hold it square")
    );
    let corner = ends(&ed, sides[2])[0];
    ed.doc.begin();
    ed.drag(&[corner], v(9.0, 4.0), &Param::point(corner));
    ed.commit("Pull");
    for i in 0..4 {
        let (a, b) = (edge(&ed, sides[i]), edge(&ed, sides[(i + 1) % 4]));
        assert!(a.direction().dot(b.direction()).abs() < 1e-9, "square");
    }
}

/// Of a shape with no edge clicked, the one nearest to the way asked for counts; where that
/// says nothing, it asks for one.
#[test]
fn a_shape_with_no_edge_clicked_goes_by_the_nearest() {
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 0.0), v(100.0, 10.0));
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), false);
    let round = circle(&mut ed, v(-40.0, 0.0), 5.0);
    let boxed = OncePick {
        go_by: GoBy::Unknown,
        ..whole(sides[0], &sides)
    };
    let done = ed.relate_once_with(
        "Collinear",
        Some(&alone(stays)),
        std::slice::from_ref(&boxed),
    );
    assert_eq!(done, Ok(Aligned::Moved));
    // The lower side: as near to parallel as the upper, and nearer.
    assert!(off_by(&ed, "Collinear", Some(stays), sides[0], None) <= 1.0);
    ed.undo();
    let edge = "Shift-click the edge to go by, then the one that stays";
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(round)),
        std::slice::from_ref(&boxed),
        edge,
    );
    refused(&mut ed, "Parallel", Some(&boxed), &[alone(stays)], edge);
    // The one circle in a shape is no question.
    let all: Vec<EntityId> = sides.iter().copied().chain([round]).collect();
    let boxed = OncePick {
        go_by: GoBy::Unknown,
        ..whole(round, &all)
    };
    let other = circle(&mut ed, v(200.0, 0.0), 8.0);
    let done = ed.relate_once_with("Concentric", Some(&boxed), &[alone(other)]);
    assert_eq!(done, Ok(Aligned::Moved));
}

#[test]
fn one_side_picked_moves_alone_and_its_neighbours_stretch() {
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 50.0), v(10.0, 50.0));
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    made(&mut ed, "Collinear", &alone(stays), &[alone(sides[0])]);
    assert_eq!(line_of(&ed, sides[2]), (v(50.0, 75.0), v(20.0, 75.0)));
    ed.undo();
    // It turns too, where nothing holds it level.
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), false);
    made(&mut ed, "Parallel", &alone(stays), &[alone(sides[0])]);
    assert_eq!(line_of(&ed, sides[2]), (v(50.0, 75.0), v(20.0, 75.0)));
}

/// Equal in a shape changes the side clicked; the rest stretches, square as it was.
#[test]
fn equal_sizes_the_clicked_side() {
    for level in [false, true] {
        let mut ed = Editor::default();
        let stays = line(&mut ed, v(0.0, 0.0), v(0.0, 42.0));
        let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), level);
        made(&mut ed, "Equal", &alone(stays), &[whole(sides[0], &sides)]);
        let long = |ed: &Editor, k: usize| long(ed, sides[k]);
        assert!((long(&ed, 1) - 15.0).abs() < 1e-6);
        assert!((long(&ed, 2) - 42.0).abs() < 1e-6);
        ed.undo();
        // The next side made as long: what stays is the side it meets, whichever that is.
        for (moves, stays) in [(0, 1), (1, 0), (0, 3), (3, 0)] {
            made(
                &mut ed,
                "Equal",
                &alone(sides[stays]),
                &[alone(sides[moves])],
            );
            assert!((long(&ed, 0) - long(&ed, 1)).abs() < 1e-6, "a square");
            ed.undo();
        }
    }
    // The end that hangs is the one that goes.
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 0.0), v(0.0, 42.0));
    let [a, b] = ell(&mut ed, v(20.0, 60.0), v(50.0, 60.0), v(60.0, 80.0));
    made(&mut ed, "Equal", &alone(stays), &[alone(a)]);
    assert_eq!(line_of(&ed, b), (v(50.0, 60.0), v(60.0, 80.0)));
}

/// A line's length.
fn long(ed: &Editor, id: EntityId) -> f64 {
    line_of(ed, id).0.distance(line_of(ed, id).1)
}

/// The next side slides along with the end only where that keeps the shape: in a chain that
/// bends gently, or where it would turn the side after it round, the end goes alone.
#[test]
fn equal_moves_only_the_end_where_the_next_corner_would_be_thrown() {
    for o in [DVec2::ZERO, FAR] {
        let mut ed = Editor::default();
        let stays = line(&mut ed, o + v(0.0, 80.0), o + v(30.0, 80.0));
        ed.doc.begin();
        let points = [
            v(-40.0, -3.0),
            v(0.0, 0.0),
            v(40.0, 0.0),
            v(79.4, 6.9),
            v(118.7, 14.5),
            v(150.0, 30.0),
        ]
        .map(|p| ed.doc.add_point(o + p));
        let sides: Vec<EntityId> = points
            .windows(2)
            .map(|p| ed.doc.add_line(p[0], p[1]).unwrap())
            .collect();
        ed.commit("Chain");
        ed.sync();
        let was = points.map(|p| at(&ed, p));
        made(&mut ed, "Equal", &alone(stays), &[whole(sides[1], &sides)]);
        for (k, p) in points.into_iter().enumerate() {
            let to = if k == 2 { o + v(30.0, 0.0) } else { was[k] };
            assert!(at(&ed, p).distance(to) < 1e-6, "{k}: {}", at(&ed, p));
        }

        let mut ed = Editor::default();
        let stays = line(&mut ed, o + v(0.0, 80.0), o + v(42.0, 80.0));
        let corners = [v(0.0, 0.0), v(60.0, 0.0), v(35.0, 25.0), v(25.0, 25.0)].map(|p| o + p);
        let sides = ring(&mut ed, &corners, false);
        made(&mut ed, "Equal", &alone(stays), &[alone(sides[0])]);
        assert!(line_of(&ed, sides[0]).1.distance(o + v(42.0, 0.0)) < 1e-6);
        assert_eq!(line_of(&ed, sides[2]), (corners[2], corners[3]));

        // Going past the next corner, it takes that along instead of folding the side back.
        let mut ed = Editor::default();
        let stays = line(&mut ed, o + v(0.0, 80.0), o + v(40.0, 80.0));
        let corners = [v(0.0, 0.0), v(20.0, 0.0), v(25.0, 5.0), v(25.0, 60.0)].map(|p| o + p);
        let sides = ring(&mut ed, &corners, false);
        made(&mut ed, "Equal", &alone(stays), &[alone(sides[0])]);
        assert!(line_of(&ed, sides[1]).0.distance(o + v(40.0, 0.0)) < 1e-6);
        assert!(line_of(&ed, sides[1]).1.distance(o + v(45.0, 5.0)) < 1e-6);
        assert_eq!(line_of(&ed, sides[3]), (corners[3], corners[0]));
    }
}

/// Equal between opposite sides of a free shape: the clicked one grows along itself, and the
/// one that stays isn't pulled at.
#[test]
fn equal_to_the_opposite_side_does_not_tilt_the_clicked_one() {
    for o in [DVec2::ZERO, FAR] {
        for (corners, label) in [
            (
                [v(0.0, 0.0), v(60.0, 0.0), v(45.0, 25.0), v(15.0, 25.0)],
                "even",
            ),
            (
                [v(0.0, 0.0), v(100.0, 0.0), v(70.0, 20.0), v(30.0, 20.0)],
                "wide",
            ),
            (
                [v(0.0, 0.0), v(60.0, 8.0), v(41.0, 25.0), v(15.0, 21.0)],
                "askew",
            ),
        ] {
            for (clicked, stays) in [(0, 2), (2, 0), (1, 3), (3, 1)] {
                let mut ed = Editor::default();
                let sides = ring(&mut ed, &corners.map(|p| o + p), false);
                if (long(&ed, sides[clicked]) - long(&ed, sides[stays])).abs() < 1e-6 {
                    continue;
                }
                let was = edge(&ed, sides[clicked]);
                made(
                    &mut ed,
                    "Equal",
                    &alone(sides[stays]),
                    &[alone(sides[clicked])],
                );
                let now = edge(&ed, sides[clicked]);
                let what = format!("{label}: {clicked} to {stays}");
                assert!(was.direction().distance(now.direction()) < 1e-9, "{what}");
                assert!(was.a.distance(now.a) < 1e-9, "{what}: one end stays");
            }
        }
    }
}

/// So it is where relations hold the two level.
#[test]
fn equal_to_the_opposite_side_of_a_level_shape_moves_one_end() {
    for clicked in [0, 2] {
        let mut ed = Editor::default();
        let corners = [v(0.0, 0.0), v(60.0, 0.0), v(45.0, 25.0), v(15.0, 25.0)];
        let sides = ring(&mut ed, &corners, false);
        for line in [sides[0], sides[2]] {
            relate(&mut ed, Constraint::Horizontal { line });
        }
        let (a, _) = line_of(&ed, sides[clicked]);
        made(
            &mut ed,
            "Equal",
            &alone(sides[2 - clicked]),
            &[alone(sides[clicked])],
        );
        assert!(line_of(&ed, sides[clicked]).0.distance(a) < 1e-9);
    }
}

/// Many free lines are sized without a solve each, so a big drawing takes as many as any
/// other relation; lines with relations on them are solved for one by one, and past a few it
/// says so before it starts.
#[test]
fn equal_on_many_lines_of_a_big_drawing_is_only_for_free_ones() {
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, -80.0), v(42.0, -80.0));
    ed.doc.begin();
    let mut lines = Vec::new();
    for k in 0..60 {
        let o = v(20.0 * f64::from(k), 0.0);
        let (a, b) = (ed.doc.add_point(o), ed.doc.add_point(o + v(3.0, 9.0)));
        lines.push(ed.doc.add_line(a, b).unwrap());
    }
    for k in 0..19_760 {
        ed.doc.add_point(v(f64::from(k), 500.0));
    }
    ed.commit("Many");
    ed.sync();
    let picks: Vec<OncePick> = lines.iter().map(|l| alone(*l)).collect();
    made(&mut ed, "Equal", &alone(stays), &picks);
    ed.undo();
    ed.doc.begin();
    for l in &lines[..60] {
        let (a, b) = line_of(&ed, *l);
        let value = a.distance(b) / 2.0;
        let on = ends(&ed, *l)[0];
        let m = ed.doc.add_point(a.midpoint(b));
        let c = Constraint::Distance { a: on, b: m, value };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.commit("Tie");
    ed.sync();
    refused(
        &mut ed,
        "Equal",
        Some(&alone(stays)),
        &picks,
        "more than 49 picked with relations on them: take fewer at a time",
    );
}

/// In a large part, whose solves are held to a coarser bar, two short lines are still made
/// equal to theirs.
#[test]
fn equal_in_a_large_connected_part_is_met() {
    let mut ed = Editor::default();
    let sides = rect(&mut ed, v(0.0, 0.0), v(90_000.0, 60_000.0), true);
    let corner = ends(&ed, sides[0])[0];
    let short = line(&mut ed, v(100.0, 100.0), v(103.0, 104.0));
    let other = line(&mut ed, v(200.0, 100.0), v(203.3, 101.7));
    let [a, _] = ends(&ed, short);
    for (p, value) in [(a, 141.0), (ends(&ed, other)[0], 223.0)] {
        relate(
            &mut ed,
            Constraint::Distance {
                a: corner,
                b: p,
                value,
            },
        );
    }
    made(&mut ed, "Equal", &alone(short), &[alone(other)]);
}

#[test]
fn an_l_turns_about_its_corner() {
    let mut ed = Editor::default();
    let corner = v(30.0, 10.0);
    let [a, b] = ell(&mut ed, v(0.0, 0.0), corner, v(38.0, 25.0));
    made(&mut ed, "Perpendicular", &alone(a), &[alone(b)]);
    assert_eq!(line_of(&ed, b).0, corner);
    assert!((line_of(&ed, b).1.distance(corner) - 17.0).abs() < 1e-9);
    // A tee turns about where it stands on the other.
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    let tee = line(&mut ed, v(20.0, 0.0), v(26.0, 8.0));
    made(&mut ed, "Perpendicular", &alone(stays), &[alone(tee)]);
    assert_eq!(line_of(&ed, tee), (v(20.0, 0.0), v(20.0, 10.0)));
}

/// Two lines that meet, made parallel or collinear, run on from each other however sharp the
/// corner: the one doesn't fold over the other.
#[test]
fn two_lines_meeting_carry_on_and_do_not_fold() {
    for label in ["Parallel", "Collinear"] {
        for end in [v(38.0, 25.0), v(5.0, 9.0), v(0.0, 1.0)] {
            let mut ed = Editor::default();
            let corner = v(30.0, 0.0);
            let [a, b] = ell(&mut ed, v(0.0, 0.0), corner, end);
            made(&mut ed, label, &alone(a), &[alone(b)]);
            let far = corner + v(corner.distance(end), 0.0);
            assert_eq!(line_of(&ed, b).0, corner);
            assert!(line_of(&ed, b).1.distance(far) < 1e-9, "{label} {end}");
        }
    }
}

/// A line of fixed length brought by its end to a place that far from its start turns there:
/// its start doesn't move, though nothing holds it.
#[test]
fn a_point_brought_somewhere_does_not_drag_its_line_along() {
    let mut ed = Editor::default();
    let l = line(&mut ed, v(0.0, 0.0), v(25.0, 0.0));
    let [a, b] = ends(&ed, l);
    let value = 25.0;
    relate(&mut ed, Constraint::Distance { a, b, value });
    let to = point(&mut ed, v(-7.0, 24.0));
    made(&mut ed, "Coincident", &alone(to), &[alone(b)]);
    assert!(at(&ed, a).length() < 1e-9, "{}", at(&ed, a));
}

// ----- What holds it ---------------------------------------------------------------------------

/// A turn, a move and a size that Fix holds are refused, and nothing changes.
#[test]
fn held_by_fix_is_refused_and_nothing_changes() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let one = line(&mut ed, v(20.0, 60.0), v(45.0, 52.0));
    let round = circle(&mut ed, v(-40.0, 9.0), 3.0);
    let big = circle(&mut ed, v(-90.0, 9.0), 8.0);
    let mut fixes = Vec::new();
    for p in ends(&ed, one) {
        let at = at(&ed, p);
        fixes.push(relate(&mut ed, Constraint::Fix { point: p, at }));
    }
    for label in ["Parallel", "Collinear", "Equal"] {
        let refusal = refused(
            &mut ed,
            label,
            Some(&alone(stays)),
            &[alone(one)],
            "held by Fix",
        );
        assert_eq!(refusal.held_by, fixes, "{label}");
    }
    let EntityKind::Circle { center, .. } = ed.doc.get(round).unwrap().kind else {
        panic!()
    };
    let here = at(&ed, center);
    relate(
        &mut ed,
        Constraint::Fix {
            point: center,
            at: here,
        },
    );
    for label in ["Concentric", "Coradial"] {
        refused(
            &mut ed,
            label,
            Some(&alone(big)),
            &[alone(round)],
            "held by Fix",
        );
    }
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(stays)),
        &[alone(round)],
        "held by Fix",
    );
    // With one end fixed, it turns about that.
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let one = line(&mut ed, v(20.0, 60.0), v(45.0, 52.0));
    let point = ends(&ed, one)[1];
    let to = v(45.0, 52.0);
    relate(&mut ed, Constraint::Fix { point, at: to });
    made(&mut ed, "Parallel", &alone(stays), &[alone(one)]);
    assert_eq!(at(&ed, point), to);
}

/// A size a dimension holds is named as that; one that only measures holds nothing.
#[test]
fn a_dimension_holds_its_size_unless_it_only_measures() {
    let mut ed = Editor::default();
    let big = circle(&mut ed, v(-90.0, 9.0), 8.0);
    let round = circle(&mut ed, v(-40.0, 9.0), 3.0);
    let size = relate(
        &mut ed,
        Constraint::Diameter {
            curve: round,
            value: 6.0,
        },
    );
    let why = "its size is held by a dimension";
    let refusal = refused(&mut ed, "Equal", Some(&alone(big)), &[alone(round)], why);
    assert_eq!(refusal.held_by, [size]);
    refused(&mut ed, "Coradial", Some(&alone(big)), &[alone(round)], why);
    ed.doc.begin();
    ed.doc.set_driven(size, true).unwrap();
    ed.commit("Reference");
    ed.sync();
    made(&mut ed, "Equal", &alone(big), &[alone(round)]);
    assert_eq!(ed.doc.constraint(size).unwrap().value(), Some(16.0));
}

/// A circle moved keeps its size: held against a fixed line, it can't take another centre by
/// growing to stay tangent.
#[test]
fn a_circle_keeps_its_radius_or_is_refused() {
    let mut ed = Editor::default();
    let l = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    for p in ends(&ed, l) {
        let at = at(&ed, p);
        relate(&mut ed, Constraint::Fix { point: p, at });
    }
    let c = circle(&mut ed, v(10.0, 5.0), 5.0);
    relate(&mut ed, Constraint::Tangent { a: l, b: c });
    let high = circle(&mut ed, v(30.0, 20.0), 2.0);
    refused(
        &mut ed,
        "Concentric",
        Some(&alone(high)),
        &[alone(c)],
        "held by Tangent",
    );
    // Along the line it can.
    let level = circle(&mut ed, v(30.0, 5.0), 2.0);
    made(&mut ed, "Concentric", &alone(level), &[alone(c)]);
    assert_eq!(round(&ed, c).1, 5.0);
}

/// One dimensioned off the line it is to lie on isn't slid along sideways to get there, nor
/// is the line that stays moved.
#[test]
fn a_target_tied_by_a_dimension_is_not_slid_sideways() {
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    let one = line(&mut ed, v(0.0, 20.0), v(30.0, 20.0));
    let (a, b) = (ends(&ed, stays)[0], ends(&ed, one)[0]);
    let tie = relate(&mut ed, Constraint::Distance { a, b, value: 20.0 });
    let why = "the one picked last would have to move";
    let refusal = refused(
        &mut ed,
        "Collinear",
        Some(&alone(stays)),
        &[alone(one)],
        why,
    );
    assert_eq!(refusal.held_by, [tie]);
}

/// One side of a shape held level doesn't turn: that would take its relation off. A line of
/// its own does, and says so.
#[test]
fn a_level_side_of_a_joined_shape_does_not_turn() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let (s, pick) = (alone(stays), [alone(sides[0])]);
    let refusal = refused(&mut ed, "Parallel", Some(&s), &pick, "held by Horizontal");
    assert_eq!(refusal.held_by.len(), 1);
    refused(
        &mut ed,
        "Perpendicular",
        Some(&s),
        &pick,
        "held by Horizontal",
    );
    refused(
        &mut ed,
        "Parallel",
        Some(&s),
        &[alone(sides[1])],
        "held by Vertical",
    );
    refused(
        &mut ed,
        "Vertical",
        Some(&pick[0]),
        &[],
        "held by Horizontal",
    );
    // So does a driving level dimension on it, but not one that only measures.
    let sides = rect(&mut ed, v(20.0, 160.0), v(50.0, 175.0), false);
    let [a, b] = ends(&ed, sides[0]);
    let size = relate(
        &mut ed,
        Constraint::HorizontalDistance { a, b, value: 30.0 },
    );
    let pick = [alone(sides[0])];
    refused(
        &mut ed,
        "Parallel",
        Some(&s),
        &pick,
        "held by Horizontal distance",
    );
    ed.doc.begin();
    ed.doc.set_driven(size, true).unwrap();
    ed.commit("Reference");
    ed.sync();
    made(&mut ed, "Parallel", &s, &pick);
    assert!(ed.doc.constraints().any(|(id, c)| ed.doc.is_driven(id)
        && matches!(c, Constraint::HorizontalDistance { value, .. } if *value < 29.0)));
}

/// A turn that is only rounding isn't made: a side held upright goes to a line an ulp off
/// plumb, and a slanted one with a width goes along itself, its dimension left alone.
#[test]
fn a_turn_of_rounding_size_is_no_turn() {
    // (Not the same number as 0.3.)
    let x = 0.1 + 0.2;
    let mut ed = Editor::default();
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let stays = line(&mut ed, v(x, 0.0), v(0.3, 40.0));
    let relations = ed.doc.constraints().count();
    for pick in [alone(sides[1]), whole(sides[1], &sides)] {
        made(&mut ed, "Collinear", &alone(stays), &[pick]);
        assert_eq!(ed.doc.constraints().count(), relations);
        ed.undo();
    }

    let d = v(30.0, 17.3);
    // (All below its middle, or picked whole it would turn over.)
    for along in [v(-7.0, 30.0), v(13.0, 44.0), v(31.7, -9.1), v(3.3, 61.7)] {
        let mut ed = Editor::default();
        let a = v(20.0, 60.0);
        let corners = [a, a + d, a + d + v(-9.0, 21.0), a + v(-9.0, 21.0)];
        let sides = ring(&mut ed, &corners, false);
        let [p, q] = ends(&ed, sides[0]);
        let c = Constraint::HorizontalDistance {
            a: p,
            b: q,
            value: 30.0,
        };
        let width = relate(&mut ed, c);
        let stays = line(&mut ed, along, along + d * 1.7);
        for pick in [alone(sides[0]), whole(sides[0], &sides)] {
            made(&mut ed, "Collinear", &alone(stays), &[pick]);
            assert_eq!(ed.doc.constraint(width), Some(&c), "{along}");
            ed.undo();
        }
    }
}

/// A turn too small for Rotate, which rounds it off, but not for the solver's bar is made all
/// the same: by itself, after a quarter turn, and of a shape held level.
#[test]
fn a_hair_of_a_turn_is_made() {
    for off in [6e-8, 1e-7, 1.5e-7, 1e-6] {
        let hair = v(100.0, off);
        for (label, to) in [("Parallel", hair), ("Perpendicular", hair.perp())] {
            for lone in [true, false] {
                let mut ed = Editor::default();
                let stays = line(&mut ed, v(0.0, 0.0), to);
                let sides = if lone {
                    vec![line(&mut ed, v(0.0, 20.0), v(100.0, 20.0))]
                } else {
                    ring(
                        &mut ed,
                        &[v(0.0, 20.0), v(100.0, 20.0), v(80.0, 70.0)],
                        false,
                    )
                };
                made(&mut ed, label, &alone(stays), &[whole(sides[0], &sides)]);
            }
        }
        // Upright, and to lie level: a quarter turn and the hair.
        let mut ed = Editor::default();
        let stays = line(&mut ed, v(0.0, 0.0), hair);
        let plumb = line(&mut ed, v(10.0, 20.0), v(10.0, 120.0));
        relate(&mut ed, Constraint::Vertical { line: plumb });
        made(&mut ed, "Perpendicular", &alone(plumb), &[alone(stays)]);
        ed.undo();
        made(&mut ed, "Parallel", &alone(stays), &[alone(plumb)]);
        // On its own, level.
        let mut ed = Editor::default();
        let one = line(&mut ed, v(0.0, 20.0), v(0.0, 20.0) + hair);
        let done = ed.relate_once_with("Horizontal", Some(&alone(one)), &[]);
        assert_eq!(done, Ok(Aligned::Moved), "{off}");
        assert!(off_by(&ed, "Horizontal", None, one, None) <= 1.0);
        // A level base lets go, as for any other turn. (The least is in the bar as it is.)
        if off < 1e-7 {
            continue;
        }
        let mut ed = Editor::default();
        let corners = [v(0.0, 0.0), v(80.0, 0.0), v(0.0, 60.0)];
        let sides = ring(&mut ed, &corners, false);
        relate(&mut ed, Constraint::Horizontal { line: sides[0] });
        let at = v(150.0, 20.0);
        let along = v(-80.0, 60.0) + v(0.6, 0.8) * off;
        let stays = line(&mut ed, at, at + along);
        made(
            &mut ed,
            "Collinear",
            &alone(stays),
            &[whole(sides[1], &sides)],
        );
        assert_eq!(
            ed.out.info.as_deref(),
            Some("Turned: one level or plumb relation no longer applied")
        );
    }
    // One side of a shape that is held level isn't turned, by a hair either.
    let mut ed = Editor::default();
    let sides = rect(&mut ed, v(0.0, 20.0), v(100.0, 60.0), true);
    let stays = line(&mut ed, v(0.0, 0.0), v(100.0, 1e-7));
    refused(
        &mut ed,
        "Parallel",
        Some(&alone(stays)),
        &[alone(sides[0])],
        "held by Horizontal",
    );
}

#[test]
fn a_lone_level_line_turns_and_says_so() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let one = line(&mut ed, v(20.0, 60.0), v(45.0, 60.0));
    relate(&mut ed, Constraint::Horizontal { line: one });
    let done = ed.relate_once_with("Parallel", Some(&alone(stays)), &[alone(one)]);
    assert_eq!(done, Ok(Aligned::Moved));
    assert_eq!(ed.doc.constraints().count(), 0);
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Turned: one level or plumb relation no longer applied")
    );
}

#[test]
fn several_targets_are_all_or_none() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let one = rect(&mut ed, v(20.0, 60.0), v(40.0, 75.0), true);
    let two = rect(&mut ed, v(60.0, 70.0), v(80.0, 90.0), false);
    let picks = [whole(one[0], &one), whole(two[0], &two)];
    made(&mut ed, "Collinear", &alone(stays), &picks);
    ed.undo();
    for p in ends(&ed, two[0]) {
        let at = at(&ed, p);
        relate(&mut ed, Constraint::Fix { point: p, at });
    }
    refused(
        &mut ed,
        "Collinear",
        Some(&alone(stays)),
        &picks,
        "held by Fix",
    );
    // Two that can't both be there: each alone, but not with the other.
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let (a, b) = (
        line(&mut ed, v(20.0, 60.0), v(45.0, 60.0)),
        line(&mut ed, v(20.0, 90.0), v(45.0, 95.0)),
    );
    relate(
        &mut ed,
        Constraint::Angle {
            a,
            b,
            degrees: 5.0_f64.atan2(25.0).to_degrees(),
        },
    );
    let refusal = ed
        .relate_once_with("Parallel", Some(&alone(stays)), &[alone(a), alone(b)])
        .unwrap_err();
    assert!(
        [
            "held by Angle",
            "they can't all get there: try one at a time"
        ]
        .contains(&refusal.why.as_str()),
        "{refusal:?}"
    );
}

/// What it says of picks it can't take.
#[test]
fn what_cannot_be_done_says_why() {
    let mut ed = Editor::default();
    let l = line(&mut ed, v(0.0, 0.0), v(40.0, 0.0));
    let k = line(&mut ed, v(0.0, 20.0), v(40.0, 25.0));
    let m = line(&mut ed, v(0.0, 40.0), v(40.0, 45.0));
    let c = circle(&mut ed, v(100.0, 0.0), 5.0);
    let middle = point(&mut ed, v(100.0, 0.0));
    let p = point(&mut ed, v(70.0, 0.0));
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), false);
    let unfit = "doesn't fit this selection";
    let s = alone(l);
    let last = "Shift-click the one that should stay, then try again";
    refused(&mut ed, "Parallel", None, &[alone(k)], last);
    refused(&mut ed, "Fix", Some(&s), &[alone(k)], unfit);
    refused(&mut ed, "Parallel", Some(&s), &[], unfit);
    refused(&mut ed, "Parallel", Some(&s), &[alone(c)], unfit);
    refused(
        &mut ed,
        "Perpendicular",
        Some(&s),
        &[alone(k), alone(m)],
        unfit,
    );
    refused(&mut ed, "Concentric", Some(&s), &[alone(c)], unfit);
    refused(&mut ed, "Horizontal", Some(&s), &[alone(p)], unfit);
    let ends = ends(&ed, l);
    let its = [alone(ends[0])];
    refused(
        &mut ed,
        "On curve",
        Some(&s),
        &its,
        "that point is one of its own",
    );
    refused(
        &mut ed,
        "Midpoint",
        Some(&s),
        &its,
        "that point is one of its ends",
    );
    let several = "pick the curve last, to bring several points to it";
    refused(
        &mut ed,
        "On curve",
        Some(&alone(p)),
        &[alone(middle), alone(c)],
        several,
    );
    let nowhere = "no nearest place: move it off the centre first";
    refused(
        &mut ed,
        "On curve",
        Some(&alone(c)),
        &[alone(middle)],
        nowhere,
    );
    let inner = circle(&mut ed, v(100.0, 0.0), 2.0);
    refused(
        &mut ed,
        "Tangent",
        Some(&alone(c)),
        &[alone(inner)],
        nowhere,
    );
    let one = "they are part of one thing";
    let shape = whole(sides[0], &sides);
    refused(
        &mut ed,
        "Parallel",
        Some(&alone(sides[1])),
        std::slice::from_ref(&shape),
        one,
    );
    refused(&mut ed, "Parallel", Some(&shape), &[alone(sides[1])], one);
    // Both ends of a line to one place.
    let gone = "it would leave a curve with no length";
    refused(&mut ed, "Coincident", Some(&alone(ends[1])), &its, gone);
    let many: Vec<OncePick> = (0..201).map(|_| alone(k)).collect();
    refused(
        &mut ed,
        "Parallel",
        Some(&s),
        &many,
        "more than 200 picked: take fewer at a time",
    );
}

/// What is on a locked layer stays, and so does what is joined to it.
#[test]
fn a_locked_layer_holds_what_is_on_it_and_what_joins_it() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let [a, b] = ell(&mut ed, v(20.0, 60.0), v(45.0, 52.0), v(50.0, 90.0));
    ed.doc.begin();
    let locked = ed.doc.add_layer(Layer {
        name: "Site".into(),
        locked: true,
        ..ed.doc.layer_of(a).clone()
    });
    ed.doc.set_entity_layer(b, locked).unwrap();
    ed.commit("Lock");
    ed.sync();
    let joined = "it is joined to something on a locked layer";
    for label in ["Parallel", "Collinear"] {
        refused(
            &mut ed,
            label,
            Some(&alone(stays)),
            &[alone(b)],
            "the layer Site is locked",
        );
        refused(&mut ed, label, Some(&alone(stays)), &[alone(a)], joined);
    }
    let corner = ends(&ed, a)[1];
    refused(
        &mut ed,
        "On curve",
        Some(&alone(stays)),
        &[alone(corner)],
        joined,
    );
}

/// A piece of an offset follows its source, but can be what stays.
#[test]
fn an_offsets_piece_stays_but_is_not_moved() {
    let mut ed = Editor::default();
    let source = line(&mut ed, v(0.0, 0.0), v(40.0, 10.0));
    let other = line(&mut ed, v(0.0, 60.0), v(40.0, 65.0));
    let id = ed.offset(source, 5.0, v(20.0, 30.0)).unwrap();
    let made_of = ed.doc.offset(id).unwrap().made.clone();
    let piece = made_of
        .entities()
        .find(|e| ed.doc.get(*e).is_some_and(|e| !e.kind.is_point()))
        .unwrap();
    let why = "an offset's curves follow their source: pick the source";
    refused(
        &mut ed,
        "Parallel",
        Some(&alone(other)),
        &[alone(piece)],
        why,
    );
    for label in ["Collinear", "Perpendicular", "Equal"] {
        made(&mut ed, label, &alone(piece), &[alone(other)]);
        ed.undo();
    }
}

/// Nor is an array's copy moved, nor a guide.
#[test]
fn an_arrays_copy_and_a_guide_stay() {
    use drift_core::{ArrayBase, ArrayLayout, Sizing};
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let source = line(&mut ed, v(0.0, 0.0), v(10.0, 0.0));
    let row = ArrayLayout::Linear {
        direction: 90.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 50.0.into(),
        },
        clear: false,
        across: None,
    };
    let draft = ed.array_draft(&[source], &[], row, ArrayBase::default());
    ed.make_array(draft).unwrap();
    let is_line = |id: EntityId| matches!(ed.doc.shape(id), Some(Shape::Line { .. }));
    let copies = ed.doc.iter().map(|(id, _)| id);
    let copy = { copies }
        .find(|id| is_line(*id) && ed.array_of(*id).is_some())
        .unwrap();
    let s = alone(stays);
    let why = "an array's copies follow their source: pick the source";
    refused(&mut ed, "Parallel", Some(&s), &[alone(copy)], why);
    let guide = line(&mut ed, v(0.0, 300.0), v(10.0, 300.0));
    ed.doc.set_constants([guide]);
    let why = "a guide stays where it is";
    refused(&mut ed, "Parallel", Some(&s), &[alone(guide)], why);
    let free = line(&mut ed, v(0.0, 400.0), v(10.0, 410.0));
    made(&mut ed, "Parallel", &alone(guide), &[alone(free)]);
}

/// A closed group goes whole, by the edge clicked.
#[test]
fn a_group_goes_whole() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let mut all = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let inner = circle(&mut ed, v(30.0, 65.0), 3.0);
    all.push(inner);
    ed.selection = all.iter().copied().collect();
    ed.make_group().unwrap();
    let (a, _) = line_of(&ed, all[0]);
    let was = round(&ed, inner).0.distance(a);
    made(&mut ed, "Parallel", &alone(stays), &[whole(all[0], &all)]);
    let (a, _) = line_of(&ed, all[0]);
    assert!((round(&ed, inner).0.distance(a) - was).abs() < 1e-9);
    assert_eq!(round(&ed, inner).1, 3.0);
}

/// A closed group of an array's source and its copies turns whole, the row's direction with it:
/// alone, with a line that hangs from it, or tied to another such group.
#[test]
fn a_grouped_array_turns_with_its_row() {
    use drift_core::{ArrayBase, ArrayLayout, Sizing};
    for (count, tail) in [(1, false), (2, false), (1, true), (2, true)] {
        let mut ed = Editor::default();
        let stays = slanted(&mut ed);
        let groups: Vec<_> = (0..count)
            .map(|k| {
                let o = v(200.0, 200.0 * f64::from(k));
                let sides = rect(&mut ed, o, o + v(10.0, 6.0), false);
                let row = ArrayLayout::Linear {
                    direction: 90.0.into(),
                    sizing: Sizing::Spacing {
                        count: 3.0.into(),
                        spacing: 50.0.into(),
                    },
                    clear: false,
                    across: None,
                };
                let draft = ed.array_draft(&sides, &[], row, ArrayBase::default());
                // (Which leaves the copies picked.)
                let id = ed.make_array(draft).unwrap();
                ed.selection.extend(sides.iter().copied());
                ed.make_group().unwrap();
                ed.selection.clear();
                if tail {
                    ed.doc.begin();
                    let end = ed.doc.add_point(o + v(-30.0, -5.0));
                    ed.doc.add_line(ends(&ed, sides[0])[0], end).unwrap();
                    ed.commit("Tail");
                    ed.sync();
                }
                (sides, id)
            })
            .collect();
        if let [(one, _), (two, _)] = &groups[..] {
            let (a, b) = (one[0], two[0]);
            relate(&mut ed, Constraint::Parallel { a, b });
        }
        let place = |ed: &Editor| -> Vec<DVec2> {
            let of = |(sides, id): &(Vec<EntityId>, _)| {
                // Where the last copy is, as the source's own side sees it.
                let (p, q) = line_of(ed, sides[0]);
                let far = ed.doc.array(*id).unwrap().made.points[&(2, ends(ed, sides[0])[0])];
                let u = (q - p).normalize();
                let d = at(ed, far) - p;
                v(u.dot(d), u.perp_dot(d))
            };
            groups.iter().map(of).collect()
        };
        let before = place(&ed);
        let picks: Vec<OncePick> = groups.iter().map(|(s, _)| whole(s[0], s)).collect();
        // (Two that are tied may be refused, but no copy is left where it was.)
        let doc = ed.doc.clone();
        let done = ed.relate_once_with("Parallel", Some(&alone(stays)), &picks);
        if done.is_err() && count == 2 {
            assert_eq!(ed.doc, doc, "{count}, {tail}");
            continue;
        }
        assert_eq!(done, Ok(Aligned::Moved), "{count}, {tail}");
        for (now, was) in place(&ed).iter().zip(&before) {
            assert!(
                now.distance(*was) < 1e-6,
                "{count}, {tail}: {now} was {was}"
            );
        }
    }
}

/// Two lines from (100, 50), 40 long to the right and 30 long at `degrees` from it, held so by an
/// angle about the point they share, which goes by a variable.
fn hinge(ed: &mut Editor, degrees: f64) -> ([EntityId; 2], ConstraintId) {
    let c = v(100.0, 50.0);
    let b = c + DVec2::from_angle(degrees.to_radians()) * 30.0;
    let [a, b] = ell(ed, v(140.0, 50.0), c, b);
    let ([p, at], [_, q]) = (ends(ed, a), ends(ed, b));
    let id = relate(
        ed,
        Constraint::PointAngle {
            at,
            a: p,
            b: q,
            degrees,
        },
    );
    let value = degrees.to_string();
    ed.add_variable("swing", &value, drift_core::Kind::Angle)
        .unwrap();
    ed.set_dimension_text(id, "swing").unwrap();
    ed.out = Default::default();
    ([a, b], id)
}

/// The angle as it is, in degrees.
fn swung(ed: &Editor, id: ConstraintId) -> f64 {
    drift_solver::measure(&ed.doc, ed.doc.constraint(id).unwrap()).unwrap()
}

/// An angle about a point is kept, with its variable: a side that turns takes the other with
/// it, and one that is sized leaves it where it is. One that only measures reads what it comes to.
#[test]
fn an_angle_about_a_point_is_kept() {
    let same = |a: f64, b: f64| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() < 1e-6;
    for degrees in [30.0, 90.0, 200.0, 300.0] {
        for way in [0.4, 1.5, 3.0] {
            let to = DVec2::from_angle(way) * 25.0;
            for driven in [false, true] {
                let mut ed = Editor::default();
                let (sides, id) = hinge(&mut ed, degrees);
                let stays = alone(line(&mut ed, v(0.0, 0.0), to));
                if driven {
                    ed.doc.begin();
                    ed.doc.set_driven(id, true).unwrap();
                    ed.commit("Reference");
                }
                for (label, pick) in [
                    ("Parallel", alone(sides[0])),
                    ("Perpendicular", alone(sides[1])),
                    ("Collinear", whole(sides[1], &sides)),
                    ("Equal", alone(sides[0])),
                ] {
                    let what = format!("{label}, {degrees}, {way}, driven {driven}");
                    let was = sides.map(|s| line_of(&ed, s));
                    made(&mut ed, label, &stays, std::slice::from_ref(&pick));
                    let angle = ed.doc.constraint(id).unwrap().value().unwrap();
                    assert!(same(swung(&ed, id), angle), "{what}");
                    if !driven {
                        assert_eq!(ed.doc.expression(id), Some("swing"), "{what}");
                    }
                    if !driven || pick.whole || label == "Equal" {
                        assert!(same(angle, degrees), "{what}: {angle}");
                    } else {
                        // Alone, it leaves the end of the other where it is.
                        let far = if pick == alone(sides[0]) { 1 } else { 0 };
                        let end = |(a, b): (DVec2, DVec2)| [a, b][far];
                        assert_eq!(end(line_of(&ed, sides[far])), end(was[far]), "{what}");
                    }
                    for (side, (a, b)) in sides.iter().zip(was) {
                        let sized = label == "Equal" && *side == sides[0];
                        let kept = (long(&ed, *side) - a.distance(b)).abs() < 1e-6;
                        assert!(kept || sized || driven, "{what}");
                    }
                    assert!(ed.undo());
                }
                // What the angle doesn't allow is refused, and it says so.
                let both = sides.map(alone);
                if !driven && degrees != 90.0 {
                    let was = ed.doc.clone();
                    let done = ed.relate_once_with("Parallel", Some(&stays), &both);
                    assert!(done.is_err() && ed.doc == was, "{degrees}, {way}: {done:?}");
                    let why = "the one picked last would have to move";
                    let other = &both[1..];
                    let refusal = refused(&mut ed, "Perpendicular", Some(&both[0]), other, why);
                    assert_eq!(refusal.held_by, [id]);
                }
            }
        }
    }
}

// ----- Walls -------------------------------------------------------------------------------------

/// The centreline of wall `k`.
fn centreline(ed: &Editor, k: usize) -> Vec<EntityId> {
    let id = ed.doc.walls().nth(k).unwrap().0;
    ed.wall_curves(id)
}

#[test]
fn a_wall_turns_whole_or_says_why() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(3000.0, 0.0), v(3000.0, 2000.0)]);
    let stays = line(&mut ed, v(0.0, 5000.0), v(4000.0, 6000.0));
    let run = centreline(&ed, 0);
    let shape = |ed: &Editor| {
        let (a, b) = line_of(ed, run[0]);
        let (_, c) = line_of(ed, run[1]);
        [a.distance(b), b.distance(c), a.distance(c)]
    };
    let was = shape(&ed);
    // Picked by a face of the second run: it goes by that one's centreline.
    let near_second = face(&ed, v(3060.0, 1000.0));
    let Source::Entity(second) = near_second.of else {
        panic!()
    };
    for label in ["Parallel", "Perpendicular", "Collinear"] {
        let before = ed.doc.clone();
        let done = ed.relate_once_with(label, Some(&alone(stays)), &[alone(second)]);
        assert_eq!(done, Ok(Aligned::Moved), "{label}");
        assert!(
            off_by(&ed, label, Some(stays), run[1], None) <= 1.0,
            "{label}"
        );
        assert!(near(&shape(&ed), &was), "{label}: whole");
        assert!(ed.undo());
        assert_eq!(ed.doc, before);
    }
    let done = ed.relate_once_with("Vertical", None, &[alone(run[0])]);
    assert_eq!(done, Ok(Aligned::Moved));
    assert!(off_by(&ed, "Vertical", None, run[0], None) <= 1.0);
    ed.undo();
    let only = "walls take only Horizontal, Vertical, Parallel, Perpendicular and Collinear once";
    refused(
        &mut ed,
        "Equal",
        Some(&alone(stays)),
        &[alone(run[0])],
        only,
    );
    let corner = ends(&ed, run[0])[0];
    refused(
        &mut ed,
        "On curve",
        Some(&alone(stays)),
        &[alone(corner)],
        only,
    );
    let faces = "walls line up by their faces: use Align (Shift+A)";
    refused(
        &mut ed,
        "Collinear",
        Some(&alone(run[0])),
        &[alone(stays)],
        faces,
    );
    refused(
        &mut ed,
        "Equal",
        Some(&alone(run[0])),
        &[alone(stays)],
        only,
    );
    // With another wall on its corner it doesn't turn.
    wall(&mut ed, &[v(3000.0, 2000.0), v(6000.0, 2000.0)]);
    refused(
        &mut ed,
        "Parallel",
        Some(&alone(stays)),
        &[alone(run[0])],
        "other walls join it: turn it with Rotate",
    );
}

/// A wall's round run takes no relation once, moving or staying.
#[test]
fn a_walls_round_run_is_refused() {
    let mut ed = Editor::default();
    let round = arc(&mut ed, v(0.0, 0.0), v(900.0, 0.0), v(0.0, 900.0));
    ed.doc.begin();
    let path = drift_core::Path {
        curves: vec![round],
        closed: false,
    };
    let path = ed.doc.add_path(path).unwrap();
    let wall = drift_core::Wall::new(path, 100.0, drift_core::LayerId::DEFAULT);
    ed.doc.add_wall(wall).unwrap();
    ed.commit("Wall");
    ed.sync();
    let c = circle(&mut ed, v(2000.0, 0.0), 50.0);
    let (round, c, pick) = (alone(round), alone(c), [alone(round)]);
    let only = "walls take only Horizontal, Vertical, Parallel, Perpendicular and Collinear once";
    refused(&mut ed, "Concentric", Some(&c), &pick, only);
    refused(&mut ed, "Concentric", Some(&round), &[c], only);
    refused(&mut ed, "Horizontal", None, &pick, only);
}

#[test]
fn a_wall_that_stays_is_where_it_was_after_the_commit() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(3000.0, 700.0)]);
    wall(&mut ed, &[v(0.0, 3000.0), v(3000.0, 3000.0)]);
    let l = line(&mut ed, v(500.0, 9000.0), v(900.0, 9100.0));
    let (a, b) = (centreline(&ed, 0)[0], centreline(&ed, 1)[0]);
    made(&mut ed, "Parallel", &alone(a), &[alone(b), alone(l)]);
    made(&mut ed, "Perpendicular", &alone(b), &[alone(a)]);
}

// ----- A quarter turn --------------------------------------------------------------------------------

/// What a rectangle's level and plumb dimensions say goes with them through a quarter turn: a
/// variable, a note, where the label is, and that one only measures. With one that drives and
/// one that measures on the same two points, each keeps its own.
#[test]
fn a_quarter_turn_keeps_a_variable_a_note_and_a_reference_dimension() {
    for once in [true, false] {
        let mut ed = Editor::default();
        let stays = line(&mut ed, v(0.0, 0.0), v(0.0, 40.0));
        let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
        let [a, b] = ends(&ed, sides[0]);
        let [_, c] = ends(&ed, sides[1]);
        let of = Constraint::HorizontalDistance { a, b, value: 30.0 };
        // The one that measures first, so the driving one isn't the last by chance.
        ed.doc.begin();
        let measures = ed.doc.add_constraint(of).unwrap();
        ed.doc.set_driven(measures, true).unwrap();
        ed.doc.set_placement(measures, v(0.0, 12.0)).unwrap();
        let spot = drift_core::LabelSpot {
            at: v(3.0, 4.0),
            leader: true,
        };
        ed.doc.set_label_spot(measures, Some(spot)).unwrap();
        ed.commit("Reference");
        ed.sync();
        let width = relate(&mut ed, of);
        ed.add_variable("w", "10 mm", drift_core::Kind::Length)
            .unwrap();
        ed.set_dimension_text(width, "w * 3").unwrap();
        ed.place_dimension(width, v(0.0, -6.0));
        let height = relate(
            &mut ed,
            Constraint::VerticalDistance {
                a: b,
                b: c,
                value: 15.0,
            },
        );
        ed.doc.begin();
        let note = DimNote {
            suffix: "TYP".into(),
            ..Default::default()
        };
        ed.doc.set_dim_note(height, Some(note.clone()));
        ed.doc.set_extension_start(height, 1, Some(2.5)).unwrap();
        ed.commit("Note");
        ed.sync();
        if once {
            let picks = [whole(sides[0], &sides)];
            made(&mut ed, "Parallel", &alone(stays), &picks);
        } else {
            let (on, target) = (edge(&ed, stays), edge(&ed, sides[0]));
            assert_eq!(ed.align(&on, &target, PARALLEL), Ok(Aligned::Moved));
        }
        let dims: Vec<(ConstraintId, Constraint)> = ed
            .doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .map(|(id, c)| (id, *c))
            .collect();
        assert_eq!(dims.len(), 3, "{dims:?}");
        let find = |level: bool, driven: bool| {
            let found = dims.iter().find(|(id, c)| {
                matches!(c, Constraint::HorizontalDistance { .. }) == level
                    && ed.doc.is_driven(*id) == driven
            });
            found
                .unwrap_or_else(|| panic!("{level} {driven}: {dims:?}"))
                .0
        };
        let (width, measures, height) = (find(false, false), find(false, true), find(true, false));
        assert_eq!(ed.doc.expression(width), Some("w * 3"));
        assert_eq!(ed.doc.expression(measures), None);
        assert_eq!(ed.doc.dim_note(height), Some(&note));
        assert_eq!(ed.doc.extension_starts(height), [None, Some(2.5)]);
        assert_eq!(ed.doc.label_spot(measures), Some(spot));
        let turned = edge(&ed, sides[0]).direction();
        for (id, was) in [(width, -6.0), (measures, 12.0)] {
            let label = ed.doc.placement(id).unwrap();
            assert!(label.distance(turned.perp() * was) < 1e-9, "{label}");
        }
        // The variable still drives it.
        let w = ed.doc.variables().next().unwrap().0;
        ed.set_variable(w, "12 mm").unwrap();
        let e = edge(&ed, sides[0]);
        assert!((e.a.distance(e.b) - 36.0).abs() < 1e-9);
        let read = ed.doc.constraint(measures).unwrap().value().unwrap();
        assert!((read - 36.0).abs() < 1e-9);
    }
}

/// Turned any other way, a dimension that only measures goes on measuring the same.
#[test]
fn a_turn_keeps_a_reference_dimension() {
    let mut ed = Editor::default();
    let stays = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let [a, b] = ends(&ed, sides[0]);
    ed.doc.begin();
    let c = Constraint::HorizontalDistance { a, b, value: 30.0 };
    let id = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(id, true).unwrap();
    ed.commit("Reference");
    ed.sync();
    let (on, target) = (edge(&ed, stays), edge(&ed, sides[0]));
    assert_eq!(ed.align(&on, &target, PARALLEL), Ok(Aligned::Moved));
    let (id, c) = ed
        .doc
        .constraints()
        .find(|(_, c)| c.is_dimension())
        .unwrap();
    assert!(ed.doc.is_driven(id));
    let across = edge(&ed, sides[0]);
    assert!((c.value().unwrap() - (across.b.x - across.a.x)).abs() < 1e-9);
}

// ----- At random ---------------------------------------------------------------------------

/// The same numbers every run.
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }

    fn odds(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.unit() * (hi - lo)
    }

    fn place(&mut self, o: DVec2) -> DVec2 {
        o + v(self.between(-80.0, 80.0), self.between(-80.0, 80.0))
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

const LABELS: [&str; 13] = [
    "Horizontal",
    "Vertical",
    "Parallel",
    "Perpendicular",
    "Collinear",
    "Coincident",
    "Midpoint",
    "On curve",
    "Tangent",
    "Concentric",
    "Equal",
    "Coradial",
    "Symmetric",
];

/// A shape drawn at random: its curves, joined end to end. `kinds`: which it may be.
fn shape(ed: &mut Editor, dice: &mut Dice, o: DVec2, kinds: &[u8]) -> Vec<EntityId> {
    let c = dice.place(o);
    let size = dice.between(4.0, 40.0);
    let turn = DVec2::from_angle(if dice.odds(0.4) {
        0.0
    } else {
        dice.between(0.0, 6.0)
    });
    let to = |x: f64, y: f64| c + turn.rotate(v(x, y) * size);
    match dice.of(kinds) {
        0 => vec![line(ed, to(0.0, 0.0), to(1.0, 0.0))],
        1 => {
            // A slot: two sides and two round ends, held tangent.
            ed.doc.begin();
            let mut p = |x, y| ed.doc.add_point(to(x, y));
            let (a, b, c, d) = (p(0.0, 0.0), p(1.0, 0.0), p(1.0, 0.4), p(0.0, 0.4));
            let (k, l) = (p(1.0, 0.2), p(0.0, 0.2));
            let ids = [
                ed.doc.add_line(a, b).unwrap(),
                ed.doc.add_arc(k, b, c).unwrap(),
                ed.doc.add_line(c, d).unwrap(),
                ed.doc.add_arc(l, d, a).unwrap(),
            ];
            for (line, arc) in [(0, 1), (0, 3), (2, 1), (2, 3)] {
                let c = Constraint::Tangent {
                    a: ids[line],
                    b: ids[arc],
                };
                ed.doc.add_constraint(c).unwrap();
            }
            ed.commit("Slot");
            ed.sync();
            ids.to_vec()
        }
        2 => rect(ed, c, c + v(size, size * 0.6), true),
        3 => ring(
            ed,
            &[to(0.0, 0.0), to(1.0, 0.0), to(1.0, 0.6), to(0.0, 0.6)],
            false,
        ),
        4 => vec![circle(ed, c, size * 0.5)],
        9 => {
            // A chain that bends a little at each corner, or a lot.
            let bend = dice.of(&[0.2, 1.2]);
            ed.doc.begin();
            let (mut p, mut way) = (v(0.0, 0.0), 0.0);
            let mut points = vec![ed.doc.add_point(to(0.0, 0.0))];
            for _ in 0..5 {
                way += dice.between(-bend, bend);
                p += DVec2::from_angle(way) * dice.between(0.5, 1.2);
                points.push(ed.doc.add_point(to(p.x, p.y)));
            }
            let ids = points.windows(2).map(|p| ed.doc.add_line(p[0], p[1]));
            let ids = ids.map(Result::unwrap).collect();
            ed.commit("Chain");
            ed.sync();
            ids
        }
        10 => {
            // Four sides, no two of a length or parallel.
            let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 0.8), (0.0, 0.8)].map(|(x, y)| {
                let by = v(dice.between(-0.25, 0.25), dice.between(-0.25, 0.25));
                to(x + by.x, y + by.y)
            });
            ring(ed, &corners, false)
        }
        kind => {
            // Open: an L, an L with a round corner, an arc, or a line into a pen curve.
            ed.doc.begin();
            let mut p = |x, y| ed.doc.add_point(to(x, y));
            let ids = match kind {
                5 => {
                    let (a, b, c) = (p(0.0, 0.0), p(1.0, 0.0), p(1.3, 0.8));
                    vec![ed.doc.add_line(a, b), ed.doc.add_line(b, c)]
                }
                6 => {
                    let (a, b, k) = (p(0.0, 0.0), p(0.7, 0.0), p(0.7, 0.3));
                    let (c, d) = (p(1.0, 0.3), p(1.0, 1.0));
                    vec![
                        ed.doc.add_line(a, b),
                        ed.doc.add_arc(k, b, c),
                        ed.doc.add_line(c, d),
                    ]
                }
                7 => {
                    let (k, a, b) = (p(0.0, 0.0), p(0.6, 0.0), p(0.0, 0.6));
                    vec![ed.doc.add_arc(k, a, b)]
                }
                _ => {
                    let (a, b) = (p(0.0, 0.0), p(1.0, 0.0));
                    let (h, k, e) = (p(1.2, 0.4), p(1.5, 0.5), p(1.9, 0.2));
                    vec![ed.doc.add_line(a, b), ed.doc.add_bezier(b, h, k, e)]
                }
            };
            ed.commit("Shape");
            ed.sync();
            ids.into_iter().map(Result::unwrap).collect()
        }
    }
}

/// A relation or a dimension at random, of the drawing as it is or near it.
fn tie(ed: &mut Editor, dice: &mut Dice, curves: &[EntityId]) {
    let points: Vec<EntityId> = ed
        .doc
        .defining_points(curves.iter().copied())
        .into_iter()
        .collect();
    let (p, q) = (dice.of(&points), dice.of(&points));
    let (c, d) = (dice.of(curves), dice.of(curves));
    let is_line = |id: EntityId| matches!(ed.doc.shape(id), Some(Shape::Line { .. }));
    let (pp, qq) = (at(ed, p), at(ed, q));
    let relation = match dice.below(11) {
        0 => Constraint::Fix { point: p, at: pp },
        1 | 2 => Constraint::Distance {
            a: p,
            b: q,
            value: pp.distance(qq),
        },
        3 => Constraint::HorizontalDistance {
            a: p,
            b: q,
            value: (pp.x - qq.x).abs(),
        },
        4 => Constraint::VerticalDistance {
            a: p,
            b: q,
            value: (pp.y - qq.y).abs(),
        },
        5 if is_line(c) => Constraint::Horizontal { line: c },
        5 => Constraint::Radius {
            curve: c,
            value: drift_solver::radius_of(&ed.doc, c).unwrap_or(1.0),
        },
        6 if is_line(c) && is_line(d) => Constraint::Parallel { a: c, b: d },
        6 => Constraint::Tangent {
            a: if is_line(c) { c } else { d },
            b: if is_line(c) { d } else { c },
        },
        7 => Constraint::Equal { a: c, b: d },
        8 => Constraint::PointOnCurve { point: p, curve: c },
        9 => Constraint::Coincident { a: p, b: q },
        _ => Constraint::Perpendicular { a: c, b: d },
    };
    // (One that doesn't fit is refused, which changes nothing.)
    let _ = ed.add_constraints("Tie", &[relation]);
}

/// What a random case came to.
#[derive(Default, Debug)]
struct Tally {
    moved: usize,
    already: usize,
    refused: std::collections::BTreeMap<String, usize>,
}

/// A few shapes, some related, fixed, dimensioned or grouped, and picks of them at random.
fn random_case(seed: u64, label: &str, tied: bool, far: bool, tally: &mut Tally) {
    // (Mostly shapes with something in them the relation takes.)
    let of: &[u8] = match label {
        "Concentric" | "Coradial" => &[1, 4, 4, 6, 7],
        "Tangent" => &[0, 1, 4, 6, 7, 8, 8],
        "On curve" => &[0, 1, 2, 3, 4, 5, 6, 7],
        "Equal" => &[0, 1, 2, 3, 4, 5, 6, 7, 9, 10, 10],
        _ => &[0, 0, 1, 2, 3, 5, 6],
    };
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1CE);
    for _ in 0..4 {
        dice.unit();
    }
    let what = format!("{label}, seed {seed}, tied {tied}, far {far}");
    let o = if far {
        v(1_000_000.0, -700_000.0)
    } else {
        DVec2::ZERO
    };
    let mut ed = Editor::default();
    let count = 2 + dice.below(3);
    let shapes: Vec<Vec<EntityId>> = (0..count)
        .map(|_| shape(&mut ed, &mut dice, o, of))
        .collect();
    let spot = {
        let p = dice.place(o);
        point(&mut ed, p)
    };
    let curves: Vec<EntityId> = shapes.iter().flatten().copied().collect();
    let mut grouped = None;
    if tied {
        for _ in 0..1 + dice.below(4) {
            tie(&mut ed, &mut dice, &curves);
        }
        if dice.odds(0.2) {
            let k = dice.below(count);
            ed.selection = shapes[k].iter().copied().collect();
            if ed.make_group().is_some() {
                grouped = Some(k);
            }
            ed.selection.clear();
        }
    }
    ed.out = Default::default();

    // The picks: a curve or a point of each, its shape with it or not.
    let kinds = |ed: &Editor, id: EntityId| match ed.doc.shape(id) {
        Some(Shape::Point(_)) => 'p',
        Some(Shape::Line { .. }) => 'l',
        Some(Shape::Circle { .. } | Shape::Arc { .. }) => 'r',
        _ => 'o',
    };
    // What each label takes, the one that stays first.
    let wants: &[&str] = match label {
        "Horizontal" | "Vertical" => &["pp", "l", "ll", "ppp"],
        "Coincident" => &["pp", "ppp"],
        "Parallel" | "Collinear" => &["ll", "lll"],
        "Perpendicular" => &["ll"],
        "Midpoint" => &["lp", "pl"],
        "On curve" => &["lp", "rp", "pl", "pr", "lpp"],
        "Tangent" => &["lr", "rl", "rr", "lrr", "rll", "ol", "lo"],
        "Concentric" | "Coradial" => &["rr", "rrr"],
        "Equal" => &["ll", "rr", "lll"],
        _ => &["ppl"],
    };
    let want = dice.of(wants);
    let mut picks: Vec<(OncePick, EntityId)> = Vec::new();
    let mut used: Vec<usize> = Vec::new();
    for kind in want.chars() {
        let fits = |id: &EntityId| kinds(&ed, *id) == kind;
        let mut all: Vec<(usize, EntityId)> = Vec::new();
        for (k, ids) in shapes.iter().enumerate() {
            if kind == 'p' {
                all.extend(
                    ed.doc
                        .defining_points(ids.iter().copied())
                        .into_iter()
                        .map(|p| (k, p)),
                );
            } else {
                all.extend(ids.iter().filter(|id| fits(id)).map(|id| (k, *id)));
            }
        }
        if kind == 'p' {
            all.push((usize::MAX, spot));
        }
        all.retain(|(_, id)| !picks.iter().any(|(_, by)| by == id));
        if all.is_empty() {
            return;
        }
        // (Mostly of different shapes.)
        let others: Vec<(usize, EntityId)> = (all.iter().copied())
            .filter(|(k, _)| !used.contains(k))
            .collect();
        let (k, id) = if others.is_empty() || dice.odds(0.15) {
            dice.of(&all)
        } else {
            dice.of(&others)
        };
        used.push(k);
        let pick = if kind != 'p' && (grouped == Some(k) || dice.odds(0.5)) {
            let mut pick = whole(id, &shapes[k]);
            // (A lone circle is one curve.)
            pick.whole = shapes[k].len() > 1;
            pick
        } else {
            alone(id)
        };
        picks.push((pick, id));
    }
    let both = (label == "Horizontal" || label == "Vertical") && !want.contains('p');
    let (stays, others) = picks.split_first().unwrap();
    let list: Vec<OncePick> = others.iter().map(|(p, _)| p.clone()).collect();

    let before: Document = ed.doc.clone();
    let radii = |ed: &Editor| -> Vec<Option<f64>> {
        curves
            .iter()
            .map(|c| drift_solver::radius_of(&ed.doc, *c))
            .collect()
    };
    let (was, sizes) = (state(&ed), radii(&ed));
    let steps = ed.history.undo_depth();
    let still: Vec<EntityId> = if stays.0.whole {
        stays.0.moves.iter().copied().collect()
    } else {
        vec![stays.1]
    };
    let (still_was, relations) = (
        bits(&ed, &still),
        ed.doc
            .constraints()
            .map(|(id, _)| id)
            .collect::<BTreeSet<_>>(),
    );
    let placed = |ed: &Editor, ids: &[EntityId]| -> Vec<DVec2> {
        let points = ed.doc.defining_points(ids.iter().copied());
        points.into_iter().map(|p| at(ed, p)).collect()
    };
    let spans = |ed: &Editor, ids: &BTreeSet<EntityId>| -> Vec<f64> {
        let at = placed(ed, &ids.iter().copied().collect::<Vec<_>>());
        at.iter()
            .flat_map(|p| at.iter().map(|q| p.distance(*q)))
            .collect()
    };
    // (Nothing a pick isn't joined or related to moves.)
    let reached = drift_solver::connected(&ed.doc, picks.iter().flat_map(|(p, _)| p.moves.clone()));
    let apart: Vec<EntityId> = curves
        .iter()
        .copied()
        .filter(|c| !reached.contains(c))
        .collect();
    let apart_was = placed(&ed, &apart);
    let spans_were: Vec<Vec<f64>> = picks.iter().map(|(p, _)| spans(&ed, &p.moves)).collect();

    let done = ed.relate_once_with(label, Some(&stays.0), &list);

    // The relation, by this file's own reading of it.
    let (reference, axis, targets): (Option<EntityId>, Option<EntityId>, Vec<EntityId>) =
        if label == "Symmetric" {
            // (Clicked: first point, the line, and last the point that stays.)
            (Some(stays.1), Some(others[1].1), vec![others[0].1])
        } else if both {
            (None, None, picks.iter().map(|(_, id)| *id).collect())
        } else {
            (
                Some(stays.1),
                None,
                others.iter().map(|(_, id)| *id).collect(),
            )
        };
    let already = done == Ok(Aligned::Already);
    let met = |ed: &Editor| {
        for t in &targets {
            if kinds(ed, *t) == 'o' || reference.is_some_and(|r| kinds(ed, r) == 'o') {
                // At the end they share, both run the same way.
                let r = reference.unwrap();
                let (a, b) = (ed.doc.get(*t).unwrap().kind, ed.doc.get(r).unwrap().kind);
                let end = a.shared_end(&b).expect("still joined");
                let way = |id| ed.doc.end_direction(id, end).unwrap();
                // (A relation kept calls one folded back on the other tangent too, so one
                // drawn so is left.)
                let folded = way(*t).dot(way(r)) > 0.0;
                assert!(!folded || already, "{what}: carries on");
                assert!(way(*t).perp_dot(way(r)).abs() < 1e-9, "{what}");
                continue;
            }
            let off = off_by(ed, label, reference, *t, axis);
            assert!(off <= 1.0, "{what}: {t:?} is {off} bars off");
        }
    };
    match done {
        Err(refusal) => {
            assert_eq!(ed.doc, before, "{what}: {refusal:?}");
            assert_eq!(state(&ed), was, "{what}");
            assert_eq!(radii(&ed), sizes, "{what}");
            assert_eq!(ed.history.undo_depth(), steps, "{what}");
            assert!(!ed.out.has_message(), "{what}: {:?}", ed.out.notice);
            *tally.refused.entry(refusal.why).or_default() += 1;
        }
        Ok(Aligned::Already) => {
            assert_eq!(ed.doc, before, "{what}");
            assert_eq!(ed.history.undo_depth(), steps, "{what}");
            met(&ed);
            tally.already += 1;
        }
        Ok(Aligned::Moved) => {
            met(&ed);
            if !both {
                assert_eq!(bits(&ed, &still), still_was, "{what}: what stays moved");
            }
            // (Any commit solves the whole drawing: what isn't joined stays to its bar.)
            for (p, q) in placed(&ed, &apart).iter().zip(&apart_was) {
                assert!(
                    p.distance(*q) <= bar(&ed, &apart),
                    "{what}: what isn't joined"
                );
            }
            let sized = matches!(label, "Equal" | "Coradial");
            // Sized where nothing is related, no corner goes much further than the ends of
            // what was clicked, and a side clicked alone points the way it did.
            if label == "Equal" && !tied && want.starts_with('l') {
                let length = |doc: &Document, id: EntityId| match doc.shape(id) {
                    Some(Shape::Line { a, b }) => a.distance(b),
                    _ => 0.0,
                };
                let way = |doc: &Document, id: EntityId| match doc.shape(id) {
                    Some(Shape::Line { a, b }) => (b - a).normalize(),
                    _ => DVec2::ZERO,
                };
                let grown: f64 = targets
                    .iter()
                    .map(|t| (length(&ed.doc, *t) - length(&before, *t)).abs())
                    .sum();
                for p in ed.doc.defining_points(curves.iter().copied()) {
                    let gone = at(&ed, p).distance(before.point(p).unwrap());
                    let most = 1.5 * grown + bar(&ed, &curves);
                    assert!(gone <= most, "{what}: {p:?} went {gone}, {grown} grown");
                }
                if let [t] = targets[..] {
                    let turned = way(&ed.doc, t).distance(way(&before, t));
                    assert!(turned < 1e-6, "{what}: {t:?} turned {turned}");
                }
                // The others point the way they did, but the next one if the end went past it.
                let ends = ed.doc.defining_points(targets.iter().copied());
                for c in curves.iter().filter(|c| !targets.contains(c)) {
                    if way(&ed.doc, *c).dot(way(&before, *c)) < 0.0 {
                        let next = !ed.doc.defining_points([*c]).is_disjoint(&ends);
                        assert!(
                            next && length(&before, *c) <= grown,
                            "{what}: {c:?} turned round"
                        );
                    }
                }
            }
            for (k, (pick, id)) in picks.iter().enumerate() {
                let moves = both || k > 0 && Some(*id) != axis;
                if !moves || sized {
                    continue;
                }
                // Whole shapes keep their shape, and a line alone its length, whatever ties one
                // to another. (Each point to four bars, so two of them to eight.)
                let bar_ = 9.0 * bar(&ed, &pick.moves.iter().copied().collect::<Vec<_>>());
                let now = spans(&ed, &pick.moves);
                for (a, b) in now.iter().zip(&spans_were[k]) {
                    assert!((a - b).abs() <= bar_, "{what}: {id:?} {a} was {b}");
                }
                for (c, r) in curves.iter().zip(&sizes) {
                    if let Some(r) = r
                        && pick.moves.contains(c)
                    {
                        let now = drift_solver::radius_of(&ed.doc, *c).unwrap();
                        let bar = 5.0 * bar(&ed, &pick.moves.iter().copied().collect::<Vec<_>>());
                        assert!((now - r).abs() <= bar, "{what}: {c:?} {now} was {r}");
                    }
                }
            }
            // Nothing new ties one pick to another.
            for (id, c) in ed.doc.constraints() {
                if !relations.contains(&id) {
                    let on: BTreeSet<EntityId> = c.entities().collect();
                    let within = |(p, _): &(OncePick, EntityId)| {
                        let points = ed.doc.defining_points(p.moves.iter().copied());
                        on.iter().all(|e| p.moves.contains(e) || points.contains(e))
                    };
                    assert!(picks.iter().any(within), "{what}: {c:?}");
                }
            }
            assert_eq!(ed.history.undo_depth(), steps + 1, "{what}");
            assert!(ed.undo(), "{what}");
            assert_eq!(ed.doc, before, "{what}: undone");
            tally.moved += 1;
        }
    }
}

/// `seeds` drawings of each of `labels`, with relations in them and without.
fn sweep(labels: &[&str], seeds: std::ops::Range<u64>) {
    for label in labels {
        for tied in [false, true] {
            let mut tally = Tally::default();
            for seed in seeds.clone() {
                random_case(seed, label, tied, seed % 3 == 2, &mut tally);
            }
            println!("{label}, tied {tied}: {tally:#?}");
            // (Refusing everything would pass the rest.)
            let least = seeds.clone().count() / if tied { 5 } else { 3 };
            assert!(tally.moved >= least, "{label}, tied {tied}: {tally:#?}");
        }
    }
}

/// Random drawings and picks: whatever is done is done exactly, whatever isn't changes
/// nothing. (In three, to run side by side.)
#[test]
fn lines_at_random_are_exact_or_nothing_changes() {
    sweep(&LABELS[..5], 0..15);
}

#[test]
fn points_at_random_are_exact_or_nothing_changes() {
    sweep(&LABELS[5..8], 0..15);
    sweep(&LABELS[12..], 0..15);
}

#[test]
fn rounds_at_random_are_exact_or_nothing_changes() {
    sweep(&LABELS[8..12], 0..15);
}

/// Cases the long sweep found wrong once: a side almost of no length far out, which the
/// commit's solve turned by an ulp after the last check; circles kept equal far out; and those
/// said below.
#[test]
fn what_went_wrong_at_random_once() {
    for (label, seed) in [("On curve", 1001), ("Horizontal", 1805), ("Coradial", 2801)] {
        random_case(seed, label, true, true, &mut Tally::default());
    }
    // And lines whose turn is about as small as the bar.
    for seed in [1348, 1767] {
        random_case(seed, "Collinear", true, false, &mut Tally::default());
    }
    // And sides made equal that threw the next corner away or turned one round.
    for seed in [118, 130, 182, 386] {
        random_case(seed, "Equal", false, false, &mut Tally::default());
    }
    // And lines alone that another pick stretched.
    random_case(1384, "Horizontal", true, false, &mut Tally::default());
    random_case(2565, "Collinear", false, false, &mut Tally::default());
}

/// `cargo test --release -p drift-edit at_random_deep -- --ignored`: a minute or two.
#[test]
#[ignore = "a long sweep of random drawings"]
fn at_random_deep() {
    std::thread::scope(|threads| {
        for labels in LABELS.chunks(3) {
            threads.spawn(move || sweep(labels, 1_000..3_000));
        }
    });
}
