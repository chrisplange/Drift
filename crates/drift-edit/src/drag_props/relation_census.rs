//! The relation-adding census (the audit's PR 6, #350; #333's corpus): random sketches from
//! the drag properties' generator, each given one new relation or dimension between random
//! picks, with the last pick active or with none, as the app adds them. It prints one line per
//! case, for `scripts/solver-bar/relations.py` to compare two builds by:
//!
//! ```text
//! cargo test --release -p drift-edit --lib drag_props::relation_census::relation_census -- --ignored --exact --nocapture
//! ```
//!
//! `CENSUS_N` cases (default 4,000), then `CENSUS_GAPS` (an eighth as many) of a gap between two
//! arcs made concentric, numbered from 1,000,000. Drawn with their own seed, so the drag censuses' case
//! numbers stay as they are. `CENSUS_CASE` runs that case alone and prints the drawing before
//! and after; `CENSUS_POS` adds a `P <case>` line of every point's position, to compare two
//! builds point by point. An `S <case>` line lists the edit's second-stage endings where one
//! stopped with the shapes' projected gradient still above the bar, or at the cap, and
//! `S2 TOTAL` sums them (`drift_solver::exits::STAGE2`: the PR 3 review's items 1 and 2). Each line: `R <case> <kind> <active> <result>`, then (where the
//! relation was added) `mv` how far the farthest point moved, `pts` how many points moved, and
//! for the lines and the arcs, apart for the geometry the relation names (`n…`: a line counts
//! if it or one of its ends is named) and the rest
//! (`r…`): how many changed length or radius (`nl`, `rl`, `na`, `ra`) and by at most how much
//! (`ndl`, `rdl`, `nda`, `rda`), and how far the rest's lines turned at most (`rturn`, in
//! degrees), and how many curves it left collapsed (`col`: a line's length or an arc's radius
//! now under the bar). A change counts where it is over 1e-6 of the sketch's size. Positions are in mm
//! on a sketch some 10 to 100 mm across.

use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

use drift_core::{ConstraintId, EntityKind};

use crate::editor::EditError;

use super::*;

/// What is added: a relation between picks, or a size typed for one.
#[derive(Clone, Copy, Debug)]
enum Add {
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    EqualLines,
    Collinear,
    Coincident,
    OnCurve,
    Midpoint,
    Tangent,
    EqualArcs,
    Concentric,
    /// A line's length dimensioned at `factor` times what it is.
    Length(f64),
    /// An arc's radius dimensioned at `factor` times what it is.
    Radius(f64),
    /// A dimension already on the sketch (its length dimension, or else a new length dimension
    /// added at its value first) typed `factor` times what it is (`Editor::set_dimension`).
    Retype(f64),
    /// Two arcs made Concentric, then the gap between them dimensioned at `factor` times what
    /// it is (#523). Drawn on its own ([`gap_cases`]), so the other cases keep their numbers.
    RadialGap(f64),
    /// An angle about a point typed `factor` times what it is, round the circle (#805). Drawn on
    /// its own too ([`hinge_cases`]).
    PointAngle(f64),
}

fn add() -> impl Strategy<Value = Add> {
    let factor = || prop_oneof![0.5..0.9, 1.1..1.8];
    prop_oneof![
        Just(Add::Horizontal),
        Just(Add::Vertical),
        Just(Add::Parallel),
        Just(Add::Perpendicular),
        Just(Add::EqualLines),
        Just(Add::Collinear),
        Just(Add::Coincident),
        Just(Add::OnCurve),
        Just(Add::Midpoint),
        Just(Add::Tangent),
        Just(Add::EqualArcs),
        Just(Add::Concentric),
        factor().prop_map(Add::Length),
        factor().prop_map(Add::Radius),
        factor().prop_map(Add::Retype),
    ]
}

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The two-element pick `seed` makes from `n` things, distinct, as indices.
fn two(seed: u64, n: usize) -> Option<(usize, usize)> {
    if n < 2 {
        return None;
    }
    let a = (seed % n as u64) as usize;
    let b = ((seed / 977) % (n as u64 - 1)) as usize;
    Some((a, if b >= a { b + 1 } else { b }))
}

/// The constraint `add` makes from `built`'s geometry with picks `seed`, and the picks in the
/// order they were made (the last is the active one).
fn constraint(built: &Built, add: Add, seed: u64) -> Option<(Constraint, Vec<EntityId>)> {
    let lines: Vec<EntityId> = built
        .sketch
        .lines()
        .into_iter()
        .map(|i| built.curves[i])
        .collect();
    let arcs: Vec<EntityId> = built
        .sketch
        .arcs()
        .into_iter()
        .map(|i| built.curves[i])
        .collect();
    let doc = &built.ed.doc;
    let pick = |v: &[EntityId], k: u64| v.get((k % v.len().max(1) as u64) as usize).copied();
    let ends = |line: EntityId| match doc.get(line).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) => Some((a, b)),
        _ => None,
    };
    // Points that are ends or centres of curves, as a user would pick them.
    let mut points: Vec<EntityId> = built
        .curves
        .iter()
        .flat_map(|c| {
            doc.get(*c)
                .map(|e| e.kind.points().collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .collect();
    points.sort_unstable();
    points.dedup();
    let two_of = |v: &[EntityId]| two(seed, v.len()).map(|(a, b)| (v[a], v[b]));
    Some(match add {
        Add::Horizontal => {
            let l = pick(&lines, seed)?;
            (Constraint::Horizontal { line: l }, vec![l])
        }
        Add::Vertical => {
            let l = pick(&lines, seed)?;
            (Constraint::Vertical { line: l }, vec![l])
        }
        Add::Parallel => {
            let (a, b) = two_of(&lines)?;
            (Constraint::Parallel { a, b }, vec![a, b])
        }
        Add::Perpendicular => {
            let (a, b) = two_of(&lines)?;
            (Constraint::Perpendicular { a, b }, vec![a, b])
        }
        Add::EqualLines => {
            let (a, b) = two_of(&lines)?;
            (Constraint::Equal { a, b }, vec![a, b])
        }
        Add::Collinear => {
            let (a, b) = two_of(&lines)?;
            (Constraint::Collinear { a, b }, vec![a, b])
        }
        Add::Coincident => {
            let (a, b) = two_of(&points)?;
            (Constraint::Coincident { a, b }, vec![a, b])
        }
        Add::OnCurve => {
            let curves: Vec<EntityId> = lines.iter().chain(&arcs).copied().collect();
            let curve = pick(&curves, seed)?;
            let own: Vec<EntityId> = doc.get(curve)?.kind.points().collect();
            let others: Vec<EntityId> = points
                .iter()
                .copied()
                .filter(|p| !own.contains(p))
                .collect();
            let point = pick(&others, seed / 31)?;
            (
                Constraint::PointOnCurve { point, curve },
                vec![point, curve],
            )
        }
        Add::Midpoint => {
            let line = pick(&lines, seed)?;
            let (a, b) = ends(line)?;
            let others: Vec<EntityId> = points
                .iter()
                .copied()
                .filter(|p| *p != a && *p != b)
                .collect();
            let point = pick(&others, seed / 31)?;
            (Constraint::Midpoint { point, line }, vec![point, line])
        }
        Add::Tangent => {
            let line = pick(&lines, seed)?;
            let arc = pick(&arcs, seed / 31)?;
            let order = if seed & 1 == 0 {
                vec![line, arc]
            } else {
                vec![arc, line]
            };
            (Constraint::Tangent { a: line, b: arc }, order)
        }
        Add::EqualArcs => {
            let (a, b) = two_of(&arcs)?;
            (Constraint::Equal { a, b }, vec![a, b])
        }
        Add::Concentric => {
            let (a, b) = two_of(&arcs)?;
            (Constraint::Concentric { a, b }, vec![a, b])
        }
        Add::Length(f) => {
            let line = pick(&lines, seed)?;
            let (a, b) = ends(line)?;
            let value = doc.point(a).ok()?.distance(doc.point(b).ok()?) * f;
            (Constraint::Distance { a, b, value }, vec![line])
        }
        Add::Retype(_) => {
            let line = pick(&lines, seed)?;
            let (a, b) = ends(line)?;
            let value = doc.point(a).ok()?.distance(doc.point(b).ok()?);
            (Constraint::Distance { a, b, value }, vec![line])
        }
        Add::Radius(f) => {
            let arc = pick(&arcs, seed)?;
            let value = drift_solver::radius_of(doc, arc)? * f;
            (Constraint::Radius { curve: arc, value }, vec![arc])
        }
        // (Its value is read once the arcs are concentric: see `apply`.)
        Add::RadialGap(_) => {
            let (a, b) = two_of(&arcs)?;
            (Constraint::RadialGap { a, b, value: 1.0 }, vec![a, b])
        }
        Add::PointAngle(f) => {
            let n = built.points.len();
            let (a, b) = two(seed, n)?;
            let at = (0..n).find(|k| *k != a && *k != b)?;
            let [at, a, b] = [at, a, b].map(|k| built.points[k]);
            let c = Constraint::PointAngle {
                at,
                a,
                b,
                degrees: 0.0,
            };
            let value = drift_solver::measure(doc, &c)? * f;
            (c.with_value(value), vec![at, a, b])
        }
    })
}

/// A line by id, and its ends.
type LineEnds = (EntityId, DVec2, DVec2);

/// Each line's ends and each arc's radius, by id.
fn shapes(ed: &Editor) -> (Vec<LineEnds>, Vec<(EntityId, f64)>) {
    let mut lines = Vec::new();
    let mut arcs = Vec::new();
    for (id, e) in ed.doc.iter() {
        match e.kind {
            EntityKind::Line { a, b } => {
                lines.push((id, ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap()));
            }
            EntityKind::Arc { .. } => {
                arcs.push((id, drift_solver::radius_of(&ed.doc, id).unwrap_or(0.0)));
            }
            _ => {}
        }
    }
    (lines, arcs)
}

/// The census's cases, in order: a sketch's plan, what is added, the picks' seed and whether
/// the last pick is active.
fn cases() -> impl FnMut() -> (Plan, Add, u64, bool) {
    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        TestRng::from_seed(RngAlgorithm::ChaCha, &[33u8; 32]),
    );
    let strategy = (plan(true), add(), any::<u64>(), any::<bool>());
    move || strategy.new_tree(&mut runner).unwrap().current()
}

/// The number of the first gap case, past any the other cases reach.
const GAP_CASES: usize = 1_000_000;

/// The census's gap cases, numbered from [`GAP_CASES`], as [`cases`] gives the others: only
/// sketches with two arcs to put a gap between.
fn gap_cases() -> impl FnMut() -> (Plan, Add, u64, bool) {
    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        TestRng::from_seed(RngAlgorithm::ChaCha, &[52u8; 32]),
    );
    let factor = prop_oneof![0.5..0.9, 1.1..1.8].prop_map(Add::RadialGap);
    let strategy = (plan(true), factor, any::<u64>(), any::<bool>());
    move || {
        loop {
            let case = strategy.new_tree(&mut runner).unwrap().current();
            if case.0.sketch().is_some_and(|s| s.arcs().len() >= 2) {
                return case;
            }
        }
    }
}

/// Where the angles' cases are numbered from.
const HINGE_CASES: usize = 2_000_000;

/// Sketches and an angle about one of their points, from a seed of their own.
fn hinge_cases() -> impl FnMut() -> (Plan, Add, u64, bool) {
    let mut runner = TestRunner::new_with_rng(
        Config::default(),
        TestRng::from_seed(RngAlgorithm::ChaCha, &[45u8; 32]),
    );
    let factor = prop_oneof![0.2..0.9, 1.1..3.0].prop_map(Add::PointAngle);
    let strategy = (plan(true), factor, any::<u64>(), any::<bool>());
    move || {
        loop {
            let case = strategy.new_tree(&mut runner).unwrap().current();
            if case.0.sketch().is_some_and(|s| s.points.len() >= 3) {
                return case;
            }
        }
    }
}

/// Add `add` (made into `c`, between `picks`) as the app does: a relation or a new dimension
/// between the picks, or the sketch's dimension retyped.
fn apply(
    ed: &mut Editor,
    add: Add,
    c: Constraint,
    picks: &[EntityId],
) -> Result<Vec<ConstraintId>, EditError> {
    if let Add::Retype(f) = add {
        // The sketch's own length dimension, or one added at the line's length (moving
        // nothing), then typed.
        let existing = ed
            .doc
            .constraints()
            .find(|(_, c)| matches!(c, Constraint::Distance { .. }))
            .map(|(id, c)| (id, *c));
        let found = match existing {
            Some(found) => Some(found),
            None => ed
                .add_constraints("Length", &[c])
                .ok()
                .map(|ids| (ids[0], c)),
        };
        match found {
            None => Err(EditError::Redundant),
            Some((id, c)) => {
                let value = c.value().unwrap_or(0.0) * f;
                ed.set_dimension(id, value)
            }
        }
        .map(|()| Vec::new())
    } else if let (Add::RadialGap(f), Constraint::RadialGap { a, b, .. }) = (add, c) {
        ed.add_picked_constraints("Concentric", &[Constraint::Concentric { a, b }])?;
        let gap = drift_solver::measure(&ed.doc, &c).unwrap_or(0.0);
        ed.add_picked_constraints(c.type_name(), &[c.with_value(gap * f)])
    } else {
        let _ = picks;
        ed.add_picked_constraints(c.type_name(), &[c])
    }
}

/// Edits that move geometry far in the census (the PR 3 review's item 3), and two its second
/// stage stalls in, each added to its sketch shifted by −6…+6 ulps in x and
/// −3, 0, +3 in y (39 copies, as `e_result_depends_on_size_flung_centre_whatever_the_round_off`
/// nudges a drag): every copy is added or refused alike, and the copies end within 1e-6 of
/// the sketch of one another (round-off doesn't pick where an edit lands). How far an edit
/// moves geometry isn't bounded: a relation or a typed size may rightly move it far; only
/// the preferences' steps are bounded together.
#[test]
fn edits_agree_whatever_the_round_off() {
    nudged_edits_agree(&[3188, 4561, 2281, 16381]);
}

/// Two edits whose second stage stops short at a point round-off picks (the PR 3 review's
/// items 1 and 2: it ends by the "nearer" or region stop with the shapes' projected gradient
/// still above the bar): case 18502 (a Concentric) lands in three places up to 58 mm apart
/// across the 39 copies, case 18672 (a Coincident) in two. Main agrees on both, keeping fewer
/// shapes. For the stage-2 stall's own PR to un-ignore.
#[test]
#[ignore = "PR 3 review items 1 and 2: the second stage stalls at a round-off-picked point"]
fn edits_that_stall_agree_whatever_the_round_off() {
    nudged_edits_agree(&[18502, 18672]);
}

/// Each of the census's `cases`, added to its sketch shifted by −6…+6 ulps in x and −3, 0, +3
/// in y: every copy added or refused alike, and ending within 1e-6 of the sketch of the first.
fn nudged_edits_agree(cases_wanted: &[usize]) {
    let mut next = cases();
    let mut fails = Vec::new();
    for case in 0..=cases_wanted.iter().copied().max().unwrap() {
        let (plan, add, seed, active) = next();
        if !cases_wanted.contains(&case) {
            continue;
        }
        let sketch = plan.sketch().expect("the case builds");
        let base = DVec2::new(100.0, 100.0);
        let ulp = |x: f64, k: i64| f64::from_bits((x.to_bits() as i64 + k) as u64);
        let mut reference: Option<(bool, Vec<DVec2>)> = None;
        for dy in [-3i64, 0, 3] {
            for dx in -6i64..=6 {
                let shift = DVec2::new(ulp(base.x, dx), ulp(base.y, dy));
                let t = Similarity {
                    scale: 1.0,
                    turn: 0.0,
                    shift,
                };
                let mut built = Built::new(&sketch, t).expect("the case builds");
                let (c, picks) = constraint(&built, add, seed).expect("the case picks");
                let start: Vec<DVec2> = built.positions();
                let mid = start.iter().sum::<DVec2>() / start.len() as f64;
                let size = 2.0 * start.iter().map(|p| p.distance(mid)).fold(0.0, f64::max);
                let ed = &mut built.ed;
                ed.selection = picks.iter().copied().collect();
                ed.set_active(if active { picks.last().copied() } else { None });
                let added = apply(ed, add, c, &picks).is_ok();
                let end: Vec<DVec2> = built.positions().iter().map(|p| *p - shift).collect();
                match &reference {
                    None => reference = Some((added, end)),
                    Some((was_added, was)) => {
                        let off = was
                            .iter()
                            .zip(&end)
                            .map(|(a, b)| a.distance(*b))
                            .fold(0.0, f64::max);
                        if *was_added != added || off > 1e-6 * size {
                            fails.push(format!(
                                "case {case} dx {dx} dy {dy}: added {added} (first {was_added}), \
                                 {off:.3e} from the first copy"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(
        fails.is_empty(),
        "{} nudges differ:\n{}",
        fails.len(),
        fails.join("\n")
    );
}

/// The review of #760: relations added with the active element that can't stay are solved
/// once, as on main, not again from where the first solve landed (that retry is a typed
/// radius's alone, #690). Solved twice, case 242 (a Perpendicular) ended stalled, moving a
/// point 19 mm and another arc's radius 15 mm, and case 3886 (a Parallel) folded a line back
/// onto its neighbour; both are refused as conflicting, as on main.
#[test]
fn relations_with_the_active_element_are_solved_once() {
    const CASES: [usize; 2] = [242, 3886];
    let mut next = cases();
    for case in 0..=CASES[1] {
        let (plan, add, seed, active) = next();
        if !CASES.contains(&case) {
            continue;
        }
        assert!(
            active && matches!(add, Add::Perpendicular | Add::Parallel),
            "case {case}: {add:?}, active {active}"
        );
        let sketch = plan.sketch().expect("the case builds");
        let mut built = Built::new(&sketch, Similarity::IDENTITY).expect("the case builds");
        let (c, picks) = constraint(&built, add, seed).expect("the case picks");
        let ed = &mut built.ed;
        ed.selection = picks.iter().copied().collect();
        ed.set_active(picks.last().copied());
        let result = apply(ed, add, c, &picks);
        assert!(
            matches!(result, Err(EditError::Conflict)),
            "case {case}: {result:?}"
        );
    }
}

/// Edits the census found adding a relation or a typed size by shrinking a curve nearly to
/// nothing (a 30 mm line, arcs of radius 8 and 20, a line beside a typed size, a corner
/// made square), each refused or solved as before on main: no line or radius ends under a
/// thousandth of what it was, short of the zero read as collapsed.
#[test]
fn no_edit_leaves_a_sliver() {
    const CASES: [usize; 5] = [206, 389, 911, 18319, 19049];
    let mut next = cases();
    let mut fails = Vec::new();
    for case in 0..=CASES.iter().copied().max().unwrap() {
        let (plan, add, seed, active) = next();
        if !CASES.contains(&case) {
            continue;
        }
        let sketch = plan.sketch().expect("the case builds");
        let mut built = Built::new(&sketch, Similarity::IDENTITY).expect("the case builds");
        let (c, picks) = constraint(&built, add, seed).expect("the case picks");
        let (lines0, arcs0) = shapes(&built.ed);
        let ed = &mut built.ed;
        ed.selection = picks.iter().copied().collect();
        ed.set_active(if active { picks.last().copied() } else { None });
        let added = apply(ed, add, c, &picks).is_ok();
        let (lines1, arcs1) = shapes(&built.ed);
        for ((id, a0, b0), (_, a1, b1)) in lines0.iter().zip(&lines1) {
            let (l0, l1) = (a0.distance(*b0), a1.distance(*b1));
            if l1 < 1e-3 * l0 {
                fails.push(format!(
                    "case {case} (added {added}): line {id:?} {l0} -> {l1:e}"
                ));
            }
        }
        for ((id, r0), (_, r1)) in arcs0.iter().zip(&arcs1) {
            if *r1 < 1e-3 * r0 {
                fails.push(format!(
                    "case {case} (added {added}): arc {id:?} {r0} -> {r1:e}"
                ));
            }
        }
    }
    assert!(
        fails.is_empty(),
        "{}",
        fails.join(
            "
"
        )
    );
}

/// Gaps typed between two arcs of a random sketch made concentric (#523): each is met as
/// typed, the inner arc still inside, or refused with the sketch as it was.
#[test]
fn a_gap_between_a_sketchs_arcs_is_met_or_refused_whole() {
    let mut next = gap_cases();
    let mut met = 0;
    for case in 0..60 {
        let (plan, add, seed, active) = next();
        let Add::RadialGap(f) = add else {
            unreachable!()
        };
        let sketch = plan.sketch().expect("the case builds");
        let Some(mut built) = Built::new(&sketch, Similarity::IDENTITY) else {
            continue;
        };
        let (c, picks) = constraint(&built, add, seed).expect("the case picks");
        let Constraint::RadialGap { a, b, .. } = c else {
            unreachable!()
        };
        let ed = &mut built.ed;
        ed.selection = picks.iter().copied().collect();
        ed.set_active(if active { picks.last().copied() } else { None });
        if ed
            .add_picked_constraints("Concentric", &[Constraint::Concentric { a, b }])
            .is_err()
        {
            continue;
        }
        let radii = |ed: &Editor| {
            let r = |id| drift_solver::radius_of(&ed.doc, id).unwrap();
            (r(a), r(b))
        };
        let (ra, rb) = radii(ed);
        let typed = (rb - ra).abs() * f;
        let points = |ed: &Editor| -> Vec<DVec2> {
            ed.doc
                .iter()
                .filter(|(_, e)| e.kind.is_point())
                .map(|(id, _)| ed.doc.point(id).unwrap())
                .collect()
        };
        let was = points(ed);
        match ed.add_picked_constraints("Gap", &[c.with_value(typed)]) {
            Ok(_) => {
                met += 1;
                let (na, nb) = radii(ed);
                let gap = (nb - na) * (rb - ra).signum();
                assert!(
                    (gap - typed).abs() < 1e-6 * typed.max(1.0),
                    "case {case}: {gap}, not {typed} (radii {ra}, {rb} -> {na}, {nb})"
                );
            }
            Err(_) => assert_eq!(points(ed), was, "case {case}: refused, but moved"),
        }
    }
    assert!(met >= 15, "only {met} gaps met");
}

/// Angles typed about a random sketch's points (#805): each is met as typed, the right way round,
/// or refused with the sketch as it was.
#[test]
fn an_angle_about_a_sketchs_point_is_met_or_refused_whole() {
    let mut next = hinge_cases();
    let (mut met, mut far) = (0, 0);
    for case in 0..200 {
        let (plan, add, seed, _) = next();
        let sketch = plan.sketch().expect("the case builds");
        let Some(mut built) = Built::new(&sketch, Similarity::IDENTITY) else {
            continue;
        };
        let Some((c, picks)) = constraint(&built, add, seed) else {
            continue;
        };
        let was = built.positions();
        let drawn = drift_solver::measure(&built.ed.doc, &c).unwrap();
        let typed = c.value().unwrap();
        match apply(&mut built.ed, add, c, &picks) {
            Ok(_) => {
                met += 1;
                let turn = (typed - drawn).rem_euclid(360.0);
                far += usize::from(turn.min(360.0 - turn) > 90.0);
                let now = drift_solver::measure(&built.ed.doc, &c).unwrap();
                let off = (now - typed).rem_euclid(360.0);
                assert!(
                    off.min(360.0 - off) < 1e-5,
                    "case {case}: {now}, not {typed} {c:?} {:?} {:?} was {was:?}",
                    built.positions(),
                    built.sketch
                );
                assert!(broken(&built.ed.doc, None).is_none(), "case {case}");
            }
            Err(_) => assert_eq!(built.positions(), was, "case {case}: refused, but moved"),
        }
    }
    assert!(
        met >= 100 && far >= 15,
        "only {met} met, {far} past a quarter turn"
    );
}

#[test]
#[ignore = "census: run in release with --ignored --exact --nocapture"]
fn relation_census() {
    let n: usize = env_or("CENSUS_N", 4_000);
    let gaps: usize = env_or("CENSUS_GAPS", n / 8);
    let hinges: usize = env_or("CENSUS_HINGES", n / 8);
    let (mut next, mut next_gap, mut next_hinge) = (cases(), gap_cases(), hinge_cases());
    let mut total = drift_solver::exits::Stage2Counts::default();
    let own = (GAP_CASES..GAP_CASES + gaps).chain(HINGE_CASES..HINGE_CASES + hinges);
    for case in (0..n).chain(own) {
        let (plan, add, seed, active) = match case {
            HINGE_CASES.. => next_hinge(),
            GAP_CASES.. => next_gap(),
            _ => next(),
        };
        let only: Option<usize> = std::env::var("CENSUS_CASE")
            .ok()
            .and_then(|v| v.parse().ok());
        if only.is_some_and(|o| o != case) {
            continue;
        }
        let kind = format!("{add:?}");
        let kind = kind.split('(').next().unwrap_or("?");
        let act = if active { "act" } else { "none" };
        let Some(sketch) = plan.sketch() else {
            println!("R {case} {kind} {act} BUILD");
            continue;
        };
        let Some(mut built) = Built::new(&sketch, Similarity::IDENTITY) else {
            println!("R {case} {kind} {act} BUILD");
            continue;
        };
        let Some((c, picks)) = constraint(&built, add, seed) else {
            println!("R {case} {kind} {act} NOPICK");
            continue;
        };
        let start_points: Vec<(EntityId, DVec2)> = built
            .ed
            .doc
            .iter()
            .filter(|(_, e)| e.kind.is_point())
            .map(|(id, _)| (id, built.ed.doc.point(id).unwrap()))
            .collect();
        let mid =
            start_points.iter().map(|(_, p)| *p).sum::<DVec2>() / start_points.len().max(1) as f64;
        let size = 2.0
            * start_points
                .iter()
                .map(|(_, p)| p.distance(mid))
                .fold(0.0, f64::max);
        let tol = 1e-6 * size.max(1e-9);
        let (lines0, arcs0) = shapes(&built.ed);
        let named: HashSet<EntityId> = c.entities().collect();
        let ed = &mut built.ed;
        ed.selection = picks.iter().copied().collect();
        ed.set_active(if active { picks.last().copied() } else { None });
        let show = |ed: &Editor, when: &str| {
            if only.is_some() {
                eprintln!("{when}:");
                for (id, e) in ed.doc.iter() {
                    eprintln!("  {id:?} {:?}", e.kind);
                }
                for (id, c) in ed.doc.constraints() {
                    eprintln!("  {id:?} {c:?}");
                }
            }
        };
        show(ed, &format!("before {c:?}, picks {picks:?}"));
        let _ = drift_solver::exits::take_stage2();
        let result = apply(ed, add, c, &picks);
        show(ed, "after");
        // How the edit's solves' second stages ended: a stall (stopped with the shapes'
        // projected gradient above the bar) or a cap is printed, case by case.
        let s2 = drift_solver::exits::take_stage2();
        for k in 0..7 {
            total.other[k] += s2.other[k];
            total.other_stalled[k] += s2.other_stalled[k];
        }
        let stalled: u64 = s2.other_stalled.iter().sum();
        if stalled > 0 || s2.other[6] > 0 {
            println!(
                "S {case} {kind} {act} stalled {stalled} cap {} ends {:?} stalls {:?}",
                s2.other[6], s2.other, s2.other_stalled
            );
        }
        let result = match result {
            Ok(_) => "ok".to_owned(),
            Err(e) => format!("{e:?}")
                .split(['(', ' '])
                .next()
                .unwrap_or("err")
                .to_owned(),
        };
        if result != "ok" {
            println!("R {case} {kind} {act} {result}");
            continue;
        }
        let mut mv: f64 = 0.0;
        let mut pts = 0;
        for (id, p) in &start_points {
            let d = ed.doc.point(*id).map_or(0.0, |q| q.distance(*p));
            mv = mv.max(d);
            if d > tol {
                pts += 1;
            }
        }
        let (lines1, arcs1) = shapes(ed);
        if std::env::var_os("CENSUS_POS").is_some() {
            let pos: Vec<String> = start_points
                .iter()
                .map(|(id, _)| {
                    let p = ed.doc.point(*id).unwrap();
                    format!("{:.9},{:.9}", p.x, p.y)
                })
                .collect();
            println!("P {case} {}", pos.join(";"));
        }
        let (mut nl, mut rl, mut ndl, mut rdl, mut rturn) = (0, 0, 0.0f64, 0.0f64, 0.0f64);
        for ((id, a0, b0), (_, a1, b1)) in lines0.iter().zip(&lines1) {
            let dl = (a1.distance(*b1) - a0.distance(*b0)).abs();
            // (A line counts with what the relation names if it or one of its ends is named.)
            let ends_named = match ed.doc.get(*id).map(|e| e.kind) {
                Some(EntityKind::Line { a, b }) => named.contains(&a) || named.contains(&b),
                _ => false,
            };
            if named.contains(id) || ends_named {
                ndl = ndl.max(dl);
                nl += usize::from(dl > tol);
            } else {
                rdl = rdl.max(dl);
                rl += usize::from(dl > tol);
                let (u, w) = (*b0 - *a0, *b1 - *a1);
                if u.length() > tol && w.length() > tol {
                    rturn = rturn.max(u.angle_to(w).abs().to_degrees());
                }
            }
        }
        // Curves the relation left collapsed (a line or radius under the change bar that wasn't).
        let mut col = 0;
        for ((_, a0, b0), (_, a1, b1)) in lines0.iter().zip(&lines1) {
            col += usize::from(a1.distance(*b1) <= tol && a0.distance(*b0) > tol);
        }
        for ((_, r0), (_, r1)) in arcs0.iter().zip(&arcs1) {
            col += usize::from(*r1 <= tol && *r0 > tol);
        }
        let (mut na, mut ra, mut nda, mut rda) = (0, 0, 0.0f64, 0.0f64);
        for ((id, r0), (_, r1)) in arcs0.iter().zip(&arcs1) {
            let dr = (r1 - r0).abs();
            if named.contains(id) {
                nda = nda.max(dr);
                na += usize::from(dr > tol);
            } else {
                rda = rda.max(dr);
                ra += usize::from(dr > tol);
            }
        }
        println!(
            "R {case} {kind} {act} ok size {size:.3} mv {mv:.6} pts {pts} nl {nl} ndl {ndl:.6} \
             rl {rl} rdl {rdl:.6} na {na} nda {nda:.6} ra {ra} rda {rda:.6} rturn {rturn:.4} col {col}"
        );
    }
    println!(
        "S2 TOTAL ends {:?} stalled {:?} ({:?})",
        total.other,
        total.other_stalled,
        drift_solver::exits::STAGE2
    );
}

/// [`edits_agree_whatever_the_round_off`] over the census's first `CENSUS_N` cases (default
/// 4,000), three copies each (−1, 0, +1 ulp in x): prints `N <case> <kind> <act> <off>` for each
/// case whose copies disagree (added differently, or ending more than 1e-6 of the sketch apart)
/// and a total.
#[test]
#[ignore = "census: run in release with --ignored --exact --nocapture"]
fn edit_round_off_census() {
    let n: usize = env_or("CENSUS_N", 4_000);
    let mut next = cases();
    let (mut tried, mut differ) = (0, 0);
    for case in 0..n {
        let (plan, add, seed, active) = next();
        let Some(sketch) = plan.sketch() else {
            continue;
        };
        let base = DVec2::new(100.0, 100.0);
        let ulp = |x: f64, k: i64| f64::from_bits((x.to_bits() as i64 + k) as u64);
        let mut ends: Vec<(bool, Vec<DVec2>, f64)> = Vec::new();
        for dx in [-1i64, 0, 1] {
            let shift = DVec2::new(ulp(base.x, dx), base.y);
            let t = Similarity {
                scale: 1.0,
                turn: 0.0,
                shift,
            };
            let Some(mut built) = Built::new(&sketch, t) else {
                break;
            };
            let Some((c, picks)) = constraint(&built, add, seed) else {
                break;
            };
            let start = built.positions();
            let mid = start.iter().sum::<DVec2>() / start.len() as f64;
            let size = 2.0 * start.iter().map(|p| p.distance(mid)).fold(0.0, f64::max);
            let ed = &mut built.ed;
            ed.selection = picks.iter().copied().collect();
            ed.set_active(if active { picks.last().copied() } else { None });
            let added = apply(ed, add, c, &picks).is_ok();
            let end = built.positions().iter().map(|p| *p - shift).collect();
            ends.push((added, end, size));
        }
        if ends.len() < 3 || !ends.iter().any(|e| e.0) {
            continue;
        }
        tried += 1;
        let (a0, e0, size) = &ends[0];
        let off = ends[1..]
            .iter()
            .map(|(a, e, _)| {
                if a != a0 {
                    f64::INFINITY
                } else {
                    e0.iter()
                        .zip(e)
                        .map(|(p, q)| p.distance(*q))
                        .fold(0.0, f64::max)
                }
            })
            .fold(0.0, f64::max);
        if off > 1e-6 * size {
            differ += 1;
            let kind = format!("{add:?}");
            let act = if active { "act" } else { "none" };
            println!(
                "N {case} {} {act} {:.3e}",
                kind.split('(').next().unwrap_or("?"),
                off / size
            );
        }
    }
    println!("N TOTAL {differ} of {tried} added cases differ");
}
