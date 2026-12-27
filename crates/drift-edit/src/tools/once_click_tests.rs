//! Relations made once (#925), by what was clicked: which edge of each thing picked it goes
//! by, what moves with it, and which one stays. (That they get there exactly is tested on the
//! engine, in `align/tests/once.rs`.)

use super::*;
use crate::align::Aligned;

const TOL: f64 = 1.0;

const PLAIN: Modifiers = Modifiers {
    shift: false,
    command: false,
    alt: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..PLAIN
};
const CTRL: Modifiers = Modifiers {
    command: true,
    ..PLAIN
};

const UNKNOWN: &str = "Shift-click the one that should stay, then try again";

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

type Ids = BTreeSet<EntityId>;

fn set(ids: &[EntityId]) -> Ids {
    ids.iter().copied().collect()
}

fn editor(chains: bool) -> (Editor, SelectTool) {
    let mut ed = Editor::default();
    ed.prefs.pick_chains = chains;
    (ed, SelectTool::default())
}

/// The lines from each of `at` to the next (and back to the first, `closed`), one shape.
fn lines(ed: &mut Editor, at: &[DVec2], closed: bool) -> Vec<EntityId> {
    ed.doc.begin();
    let ps: Vec<EntityId> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = ps.len() - usize::from(!closed);
    let ids = (0..n)
        .map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % ps.len()]).unwrap())
        .collect();
    ed.commit("Lines");
    ed.sync();
    ids
}

/// A 40 × 20 rectangle with a corner at `at`, turned by `degrees`.
fn rect(ed: &mut Editor, at: DVec2, degrees: f64) -> Vec<EntityId> {
    let turn = DVec2::from_angle(degrees.to_radians());
    let corners = [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 20.0), v(0.0, 20.0)];
    lines(ed, &corners.map(|c| at + turn.rotate(c)), true)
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

fn at(ed: &Editor, p: EntityId) -> DVec2 {
    ed.doc.point(p).unwrap()
}

fn ends(ed: &Editor, line: EntityId) -> [DVec2; 2] {
    match ed.doc.shape(line) {
        Some(Shape::Line { a, b }) => [a, b],
        other => panic!("a line, not {other:?}"),
    }
}

fn way(ed: &Editor, line: EntityId) -> DVec2 {
    let [a, b] = ends(ed, line);
    (b - a).normalize()
}

fn parallel(ed: &Editor, a: EntityId, b: EntityId) -> bool {
    way(ed, a).perp_dot(way(ed, b)).abs() < 1e-9
}

fn square(ed: &Editor, a: EntityId, b: EntityId) -> bool {
    way(ed, a).dot(way(ed, b)).abs() < 1e-9
}

/// On a line, clear of its ends and its middle.
fn on(ed: &Editor, line: EntityId) -> DVec2 {
    let [a, b] = ends(ed, line);
    a.lerp(b, 0.3)
}

/// Every point where it is, every circle's size, and how many relations.
fn state(ed: &Editor) -> (Vec<(EntityId, [u64; 2])>, usize) {
    let bits = ed.doc.iter().filter_map(|(id, e)| match e.kind {
        EntityKind::Point(p) => Some((id, [p.x.to_bits(), p.y.to_bits()])),
        EntityKind::Circle { radius, .. } => Some((id, [radius.to_bits(), 0])),
        _ => None,
    });
    (bits.collect(), ed.doc.constraints().count())
}

fn hover(ed: &mut Editor, sel: &mut SelectTool, at: DVec2) {
    sel.handle(Input::Hover(Pointer::new(at, TOL)), ed);
}

fn click(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    hover(ed, sel, at);
    sel.handle(Input::Click(Pointer::new(at, TOL), mods), ed);
    ed.sync();
}

/// Tab over `at`, then a click there.
fn tab_click(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    hover(ed, sel, at);
    ed.preview_chain().unwrap();
    click(ed, sel, at, mods);
}

/// Drag a box from `from` to `to`.
fn boxed(ed: &mut Editor, sel: &mut SelectTool, from: DVec2, to: DVec2, mods: Modifiers) {
    sel.handle(Input::DragStart(Pointer::new(from, TOL), mods), ed);
    sel.handle(Input::Drag(Pointer::new(to, TOL)), ed);
    sel.handle(Input::DragEnd(Pointer::new(to, TOL), mods), ed);
    ed.sync();
}

/// Pick the whole chain of the curve at `at`, by that curve: a click with whole chains on,
/// Tab and a click without.
fn click_chain(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    if ed.prefs.pick_chains {
        click(ed, sel, at, mods);
    } else {
        tab_click(ed, sel, at, mods);
    }
}

/// Pick the one curve at `at`, not its chain.
fn click_one(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    if ed.prefs.pick_chains {
        tab_click(ed, sel, at, mods);
    } else {
        click(ed, sel, at, mods);
    }
}

fn why(ed: &mut Editor, label: &str) -> String {
    let before = state(ed);
    let why = ed.relate_once(label).unwrap_err().why;
    assert_eq!(state(ed), before, "{label}: refused, and changed");
    why
}

#[test]
fn the_edge_clicked_on_each_chain_is_the_one_used() {
    for chains in [true, false] {
        for first in 0..4 {
            for last in 0..4 {
                let (mut ed, mut sel) = editor(chains);
                let a = rect(&mut ed, v(0.0, 0.0), 12.0);
                let b = rect(&mut ed, v(100.0, 0.0), 31.0);
                let (on_a, on_b) = (on(&ed, a[first]), on(&ed, b[last]));
                click_chain(&mut ed, &mut sel, on_a, PLAIN);
                click_chain(&mut ed, &mut sel, on_b, SHIFT);
                assert_eq!(ed.selection, set(&[a.clone(), b.clone()].concat()));
                let stays = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
                let sizes = [ends(&ed, a[0]), ends(&ed, a[1])].map(|[p, q]| p.distance(q));
                assert_eq!(ed.relate_once("Collinear"), Ok(Aligned::Moved));
                let what = format!("whole chains {chains}, sides {first} and {last}");
                let (u, from) = (way(&ed, b[last]), ends(&ed, b[last])[0]);
                for p in ends(&ed, a[first]) {
                    assert!(u.perp_dot(p - from).abs() < 1e-9, "{what}");
                }
                let now = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
                assert_eq!(now, stays, "{what}: the last picked stays");
                // Whole: the size it was, and square.
                assert!(square(&ed, a[0], a[1]) && parallel(&ed, a[0], a[2]));
                let after = [ends(&ed, a[0]), ends(&ed, a[1])].map(|[p, q]| p.distance(q));
                assert!((after[0] - sizes[0]).abs() + (after[1] - sizes[1]).abs() < 1e-9);
                assert_eq!(ed.doc.constraints().count(), 0);
            }
        }
    }
}

/// Of a rectangle picked whole and a line: a relation kept goes on every side, and flattens
/// it, as the guide says; made once, it turns the rectangle whole.
#[test]
fn keep_relates_every_side_of_a_chain_and_once_turns_it_whole() {
    let (mut ed, mut sel) = editor(true);
    let r = rect(&mut ed, v(0.0, 0.0), 0.0);
    let l = lines(&mut ed, &[v(60.0, 0.0), v(80.0, 30.0)], false)[0];
    let (side, last) = (on(&ed, r[0]), on(&ed, l));
    click(&mut ed, &mut sel, side, PLAIN);
    click(&mut ed, &mut sel, last, SHIFT);
    let was = state(&ed);
    let kept = ed.relation_options();
    // (Perpendicular is of two lines.)
    assert!(!kept.iter().any(|o| o.label == "Perpendicular"));
    assert!(ed.once_options().contains(&"Perpendicular"));
    let parallel_to = kept.iter().find(|o| o.label == "Parallel").unwrap();
    ed.add_picked_constraints("Parallel", &parallel_to.constraints)
        .unwrap();
    assert_eq!(ed.doc.constraints().count(), 4);
    assert!(r.iter().all(|side| parallel(&ed, *side, l)));
    assert!(ed.undo());
    ed.sync();
    assert_eq!(state(&ed), was);
    assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
    assert!(parallel(&ed, r[0], l) && square(&ed, r[0], r[1]));
    assert_eq!(ed.doc.constraints().count(), 0);
}

#[test]
fn clicking_a_chain_again_changes_its_edge() {
    for chains in [true, false] {
        // A second click on the chain, or on the one curve of it.
        for whole in [true, false] {
            let (mut ed, mut sel) = editor(chains);
            let a = rect(&mut ed, v(0.0, 0.0), 12.0);
            let b = lines(&mut ed, &[v(100.0, 0.0), v(140.0, 30.0)], false)[0];
            let (first, then, last) = (on(&ed, a[0]), on(&ed, a[1]), on(&ed, b));
            click_chain(&mut ed, &mut sel, first, PLAIN);
            if whole {
                click_chain(&mut ed, &mut sel, then, SHIFT);
            } else {
                click_one(&mut ed, &mut sel, then, SHIFT);
            }
            assert_eq!(ed.selection, set(&a), "still the one chain");
            click(&mut ed, &mut sel, last, SHIFT);
            assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
            assert!(parallel(&ed, a[1], b) && square(&ed, a[0], a[1]));
            // And of the one that stays.
            click(&mut ed, &mut sel, last, PLAIN);
            let edge = on(&ed, a[0]);
            click_chain(&mut ed, &mut sel, edge, SHIFT);
            let edge = on(&ed, a[1]);
            if whole {
                click_chain(&mut ed, &mut sel, edge, SHIFT);
            } else {
                click_one(&mut ed, &mut sel, edge, SHIFT);
            }
            let was = state(&ed);
            assert_eq!(ed.relate_once("Perpendicular"), Ok(Aligned::Moved));
            assert!(square(&ed, a[1], b));
            assert!(ed.undo());
            assert_eq!(state(&ed), was);
        }
    }
}

/// Tab+click on a chain, a click inside a fill and a click on a closed group make nothing
/// active: a relation that is kept is as it was. Made once, what was clicked last stays all
/// the same.
#[test]
fn what_was_clicked_last_stays_though_it_is_not_active() {
    for how in ["Tab", "a group", "a fill", "a group's fill"] {
        let (mut ed, mut sel) = editor(false);
        let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 71.0)], false)[0];
        let r = rect(&mut ed, v(0.0, 0.0), 0.0);
        if how.contains("fill") {
            ed.add_fill_at(v(20.0, 10.0)).unwrap();
            ed.settle_areas();
        }
        if how.contains("group") {
            ed.selection = set(&r);
            ed.make_group().unwrap();
            ed.sync();
        }
        let on_l = on(&ed, l);
        click(&mut ed, &mut sel, on_l, PLAIN);
        match how {
            "Tab" => tab_click(&mut ed, &mut sel, v(10.0, 0.0), SHIFT),
            "a group" => click(&mut ed, &mut sel, v(10.0, 0.0), SHIFT),
            _ => click(&mut ed, &mut sel, v(12.0, 7.0), SHIFT),
        }
        assert_eq!(ed.selection.len(), 5, "{how}");
        // Kept, the line is still the active one, or none is.
        let active = (how != "a group").then_some(l);
        assert_eq!(ed.active(), active, "{how}");
        if how.contains("fill") {
            // Which edge isn't known: it says so, and a click on the edge tells.
            assert_eq!(
                why(&mut ed, "Parallel"),
                "Shift-click the edge to go by, then the one that stays"
            );
            click(&mut ed, &mut sel, v(10.0, 0.0), SHIFT);
            assert_eq!(ed.selection.len(), 5, "{how}");
        }
        let was = r.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved), "{how}");
        let now = r.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
        assert_eq!(now, was, "{how}: the last picked stays");
        assert!(parallel(&ed, l, r[0]));
    }
}

/// A box, Select all and the like pick no edge: one clicked before isn't gone by.
#[test]
fn a_box_or_select_all_forgets_the_edge_clicked_before() {
    for chains in [true, false] {
        for how in [
            "a box",
            "Select all",
            "Tab",
            "another way",
            "Shift and a box",
        ] {
            let (mut ed, mut sel) = editor(chains);
            // Its long sides are the nearer to level, and a short one is clicked.
            let r = rect(&mut ed, v(0.0, 0.0), 10.0);
            let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 60.0)], false)[0];
            let side = on(&ed, r[1]);
            click_chain(&mut ed, &mut sel, side, PLAIN);
            assert_eq!(ed.selection, set(&r));
            let from = v(-30.0, -30.0);
            match how {
                "a box" => boxed(&mut ed, &mut sel, from, v(80.0, 80.0), PLAIN),
                "Select all" => ed.select_all(),
                "Tab" => {
                    hover(&mut ed, &mut sel, v(200.0, 200.0));
                    assert_eq!(ed.select_chain(), 4);
                    ed.selection.insert(l);
                }
                // (As from a list of groups, or of what a check found.)
                "another way" => ed.selection = set(&[r.clone(), vec![l]].concat()),
                _ => {
                    // It is still the edge of its own shape, but nothing was picked last.
                    boxed(&mut ed, &mut sel, v(-10.0, 50.0), v(80.0, 80.0), SHIFT);
                    assert_eq!(ed.selection.len(), 5);
                    assert_eq!(why(&mut ed, "Parallel"), UNKNOWN);
                    let on_l = on(&ed, l);
                    click(&mut ed, &mut sel, on_l, SHIFT);
                    assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
                    assert!(parallel(&ed, r[1], l));
                    continue;
                }
            }
            ed.sync();
            assert_eq!(ed.selection.len(), 5, "{how}");
            assert_eq!(why(&mut ed, "Parallel"), UNKNOWN, "{how}");
            let on_l = on(&ed, l);
            click_one(&mut ed, &mut sel, on_l, SHIFT);
            assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved), "{how}");
            assert!(parallel(&ed, r[0], l), "{how}: by the nearest side");
        }
    }
}

/// Let go with Ctrl and picked again by a box, it is a box's.
#[test]
fn an_edge_let_go_is_forgotten() {
    let (mut ed, mut sel) = editor(false);
    let r = rect(&mut ed, v(0.0, 0.0), 10.0);
    let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 60.0)], false)[0];
    let (side, on_l) = (on(&ed, r[1]), on(&ed, l));
    click(&mut ed, &mut sel, on_l, PLAIN);
    tab_click(&mut ed, &mut sel, side, SHIFT);
    tab_click(&mut ed, &mut sel, side, CTRL);
    assert_eq!(ed.selection, set(&[l]));
    // The line is the last picked again.
    assert_eq!(ed.once_options(), ["Horizontal", "Vertical"]);
    boxed(&mut ed, &mut sel, v(-30.0, -30.0), v(80.0, 40.0), SHIFT);
    assert_eq!(ed.selection.len(), 5);
    assert_eq!(why(&mut ed, "Parallel"), UNKNOWN);
    click(&mut ed, &mut sel, on_l, SHIFT);
    assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
    assert!(parallel(&ed, r[0], l));
}

/// What a chain is, for relations between its own curves: one shape where a click took it
/// whole, and its curves where they were picked one by one, or by a box.
#[test]
fn an_l_is_one_shape_or_two_lines_by_how_it_was_picked() {
    for chains in [true, false] {
        for how in ["the chain", "one by one", "a box, then one"] {
            let (mut ed, mut sel) = editor(chains);
            let l = lines(&mut ed, &[v(0.0, 0.0), v(40.0, 0.0), v(48.0, 30.0)], false);
            let (one, other) = (on(&ed, l[0]), on(&ed, l[1]));
            match how {
                "the chain" => click_chain(&mut ed, &mut sel, other, PLAIN),
                "one by one" => {
                    click_one(&mut ed, &mut sel, one, PLAIN);
                    click_one(&mut ed, &mut sel, other, SHIFT);
                }
                _ => {
                    boxed(&mut ed, &mut sel, v(-10.0, -10.0), v(80.0, 80.0), PLAIN);
                    click_one(&mut ed, &mut sel, other, SHIFT);
                }
            }
            assert_eq!(ed.selection, set(&l));
            let offered = ed.once_options();
            if how == "the chain" {
                assert_eq!(offered, ["Horizontal", "Vertical"]);
                assert_eq!(ed.relate_once("Vertical"), Ok(Aligned::Moved));
                assert!(way(&ed, l[1]).x.abs() < 1e-9, "by the edge clicked");
                continue;
            }
            assert!(offered.contains(&"Perpendicular"), "{how}: {offered:?}");
            let was = ends(&ed, l[1]);
            assert_eq!(ed.relate_once("Perpendicular"), Ok(Aligned::Moved));
            assert_eq!(ends(&ed, l[1]), was, "{how}: the last picked stays");
            assert!(square(&ed, l[0], l[1]));
        }
    }
}

/// A shape taken whole by a click is still one where two pieces of a side of it became one.
#[test]
fn a_shape_picked_whole_is_still_one_with_a_curve_of_it_gone() {
    let corners = [v(0.0, 0.0), v(25.0, 0.0), v(40.0, 0.0), v(48.0, 30.0)];
    for clicked in 0..3 {
        let (mut ed, mut sel) = editor(true);
        let l = lines(&mut ed, &corners, false);
        let there = on(&ed, l[clicked]);
        click_chain(&mut ed, &mut sel, there, PLAIN);
        assert_eq!(ed.selection, set(&l));
        let options = drift_geom::simplify::Options::new(1e-3);
        assert!(ed.simplify(None, &options).is_ok());
        let left: Vec<EntityId> = l
            .iter()
            .copied()
            .filter(|id| ed.doc.get(*id).is_some())
            .collect();
        assert_eq!(left.len(), 2, "the two pieces are one line");
        assert_eq!(ed.selection, set(&left));
        assert_eq!(ed.once_options(), ["Horizontal", "Vertical"], "{clicked}");
        let sizes = left
            .iter()
            .map(|id| ends(&ed, *id))
            .map(|[a, b]| a.distance(b));
        let sizes: Vec<f64> = sizes.collect();
        assert_eq!(ed.relate_once("Vertical"), Ok(Aligned::Moved));
        let (a, b) = (way(&ed, left[0]), way(&ed, left[1]));
        assert!(a.perp_dot(b).abs() > 0.5, "{clicked}: it turned whole");
        for (id, was) in left.iter().zip(sizes) {
            let [a, b] = ends(&ed, *id);
            assert!((a.distance(b) - was).abs() < 1e-9);
        }
    }
}

/// But where what is left of it isn't joined any more, it is as many lines as there are.
#[test]
fn a_shape_picked_whole_is_two_with_the_middle_of_it_gone() {
    let corners = [v(0.0, 0.0), v(25.0, 0.0), v(40.0, 20.0), v(48.0, 50.0)];
    for clicked in 0..3 {
        let (mut ed, mut sel) = editor(true);
        let l = lines(&mut ed, &corners, false);
        let there = on(&ed, l[clicked]);
        click_chain(&mut ed, &mut sel, there, PLAIN);
        ed.doc.begin();
        ed.doc.delete([l[1]]);
        ed.commit("Trim");
        ed.sync();
        assert_eq!(ed.selection, set(&[l[0], l[2]]));
        let offered = ed.once_options();
        assert!(offered.contains(&"Parallel"), "{clicked}: {offered:?}");
        if clicked == 1 {
            assert_eq!(why(&mut ed, "Parallel"), UNKNOWN);
        } else {
            assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved), "{clicked}");
            assert!(way(&ed, l[0]).perp_dot(way(&ed, l[2])).abs() < 1e-9);
        }
    }
}

/// Nor does it matter which curve of what is left was drawn first: one of a closed group, or
/// of a wall, says as well that the rest is joined. Where the last thing clicked was that
/// shape, by the curve that went, nothing takes its place as the one that stays.
#[test]
fn a_shape_with_a_group_in_it_or_a_wall_is_still_one_with_a_curve_of_it_gone() {
    let corners = [
        v(0.0, 0.0),
        v(25.0, 0.0),
        v(40.0, 12.0),
        v(48.0, 30.0),
        v(90.0, 40.0),
    ];
    for what in ["group first", "group last", "wall"] {
        let (mut ed, mut sel) = editor(true);
        let other = lines(&mut ed, &[v(0.0, 90.0), v(30.0, 101.0)], false)[0];
        let run = if what == "wall" {
            ed.prefs.wall_thickness = 4.0;
            let mut tool = WallTool::default();
            for p in corners {
                tool.handle(Input::Hover(Pointer::new(p, TOL)), &mut ed);
                tool.handle(Input::Click(Pointer::new(p, TOL), PLAIN), &mut ed);
            }
            tool.handle(Input::Finish, &mut ed);
            ed.sync();
            let id = ed.doc.walls().next().unwrap().0;
            ed.wall_curves(id)
        } else {
            let mut at = corners;
            if what == "group last" {
                at.reverse();
            }
            let mut run = lines(&mut ed, &at, false);
            if what == "group last" {
                run.reverse();
            }
            ed.selection = set(&run[..2]);
            ed.make_group().unwrap();
            ed.selection.clear();
            run
        };
        assert_eq!(run.len(), 4);
        let there = on(&ed, other);
        click_one(&mut ed, &mut sel, there, PLAIN);
        let there = on(&ed, run[3]);
        if what == "wall" {
            let face = there + way(&ed, run[3]).perp() * 2.0;
            tab_click(&mut ed, &mut sel, face, SHIFT);
        } else {
            click(&mut ed, &mut sel, there, SHIFT);
        }
        assert!(ed.selection.is_superset(&set(&run)), "{what}");
        ed.doc.begin();
        ed.doc.delete([run[3]]);
        ed.commit("Trim");
        ed.sync();
        let left = set(&[&run[..3], &[other]].concat());
        assert_eq!(ed.selection, left, "{what}");
        let before = state(&ed);
        let no_edge = "Shift-click the edge to go by, then the one that stays";
        assert_eq!(why(&mut ed, "Parallel"), no_edge, "{what}");
        assert_eq!(state(&ed), before, "{what}");
    }
}

/// Two shapes in a box, then a Shift-click on an edge of one: that shape stays, by that edge,
/// and the other goes whole.
#[test]
fn a_box_round_two_shapes_then_a_click_on_one() {
    let (mut ed, mut sel) = editor(false);
    let a = rect(&mut ed, v(0.0, 0.0), 12.0);
    let b = rect(&mut ed, v(100.0, 0.0), 31.0);
    boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(200.0, 90.0), PLAIN);
    assert_eq!(ed.selection.len(), 8);
    let edge = on(&ed, b[0]);
    click(&mut ed, &mut sel, edge, SHIFT);
    let was = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
    assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
    let now = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
    assert_eq!(now, was);
    assert!(parallel(&ed, a[0], b[0]) && square(&ed, a[0], a[1]));
}

/// Clicks on several sides of a shape a box picked only choose the edge to go by: the shape
/// that stays isn't touched, whichever sides they were.
#[test]
fn choosing_another_edge_does_not_bend_the_shape_that_stays() {
    for chains in [true, false] {
        for how in ["a box", "Select all", "another way"] {
            for (first, then) in [(1, 0), (3, 0), (2, 0), (0, 1)] {
                let (mut ed, mut sel) = editor(chains);
                let a = rect(&mut ed, v(0.0, 0.0), 12.0);
                let b = rect(&mut ed, v(100.0, 0.0), 31.0);
                match how {
                    "a box" => {
                        boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(200.0, 90.0), PLAIN);
                    }
                    "Select all" => ed.select_all(),
                    _ => ed.selection = set(&[a.clone(), b.clone()].concat()),
                }
                ed.sync();
                assert_eq!(ed.selection.len(), 8);
                for side in [first, then] {
                    let edge = on(&ed, b[side]);
                    click_one(&mut ed, &mut sel, edge, SHIFT);
                }
                let was = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
                for label in ["Parallel", "Collinear"] {
                    let what = format!("{how}, {first} then {then}, {label}");
                    assert_eq!(ed.relate_once(label), Ok(Aligned::Moved), "{what}");
                    let now = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
                    assert_eq!(now, was, "{what}");
                    assert!(square(&ed, a[0], a[1]) && parallel(&ed, a[0], a[2]));
                    assert!(parallel(&ed, a[0], b[then]) || square(&ed, a[0], b[then]));
                    assert!(ed.undo());
                    ed.sync();
                }
            }
        }
    }
    // Nor where one of its sides was picked by a click of its own, before a box took the rest,
    // or let go and picked again after it.
    for before in [true, false] {
        let (mut ed, mut sel) = editor(false);
        let a = rect(&mut ed, v(0.0, 0.0), 12.0);
        let b = rect(&mut ed, v(100.0, 0.0), 31.0);
        let (corner, far) = (v(-20.0, -20.0), v(200.0, 90.0));
        let side = on(&ed, b[1]);
        if before {
            click(&mut ed, &mut sel, side, PLAIN);
            boxed(&mut ed, &mut sel, corner, far, SHIFT);
        } else {
            boxed(&mut ed, &mut sel, corner, far, PLAIN);
            click(&mut ed, &mut sel, side, CTRL);
            assert_eq!(ed.selection.len(), 7);
            click(&mut ed, &mut sel, side, SHIFT);
        }
        assert_eq!(ed.selection.len(), 8);
        let edge = on(&ed, b[0]);
        click(&mut ed, &mut sel, edge, SHIFT);
        let was = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        let now = b.iter().map(|s| ends(&ed, *s)).collect::<Vec<_>>();
        assert_eq!(now, was, "clicked before the box: {before}");
        assert!(square(&ed, a[0], a[1]) && parallel(&ed, a[0], a[2]));
    }
    // Lines of an L clicked one by one are each picked by that, and each goes to the last, also
    // once an earlier one is clicked again to be the last.
    for again in [false, true] {
        let (mut ed, mut sel) = editor(false);
        let l = lines(&mut ed, &[v(0.0, 0.0), v(40.0, 0.0), v(48.0, 30.0)], false);
        let k = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 71.0)], false)[0];
        for (i, id) in [k, l[0], l[1]].into_iter().enumerate() {
            let spot = on(&ed, id);
            click(&mut ed, &mut sel, spot, if i == 0 { PLAIN } else { SHIFT });
        }
        if again {
            for id in [l[0], l[1]] {
                let spot = on(&ed, id);
                click(&mut ed, &mut sel, spot, SHIFT);
            }
        }
        let was = ends(&ed, l[1]);
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        assert_eq!(ends(&ed, l[1]), was);
        assert!(
            parallel(&ed, k, l[1]) && parallel(&ed, l[0], l[1]),
            "{again}"
        );
    }
}

/// Horizontal turns every line of a joined run, clicked one by one or in a box, and doesn't
/// say it is level before all of them are. A shape with a way round turns as one.
#[test]
fn a_run_of_joined_lines_is_all_made_level() {
    let at = [v(0.0, 0.0), v(40.0, 3.0), v(80.0, -3.0), v(120.0, 9.0)];
    for n in [3, 4] {
        for how in ["one by one", "a box", "a box, then one"] {
            let (mut ed, mut sel) = editor(false);
            let run = lines(&mut ed, &at[..n], false);
            if how == "one by one" {
                for (i, id) in run.iter().enumerate() {
                    let spot = on(&ed, *id);
                    click(&mut ed, &mut sel, spot, if i == 0 { PLAIN } else { SHIFT });
                }
            } else {
                boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(150.0, 40.0), PLAIN);
            }
            if how == "a box, then one" {
                let spot = on(&ed, run[1]);
                click(&mut ed, &mut sel, spot, SHIFT);
            }
            assert_eq!(ed.selection, set(&run), "{how}");
            for (label, along) in [("Horizontal", DVec2::X), ("Vertical", DVec2::Y)] {
                assert!(ed.once_options().contains(&label));
                assert_eq!(ed.relate_once(label), Ok(Aligned::Moved), "{how}");
                for id in &run {
                    assert!(way(&ed, *id).perp_dot(along).abs() < 1e-9, "{how}: {label}");
                }
                assert_eq!(ed.relate_once(label), Ok(Aligned::Already), "{how}");
                assert!(ed.undo());
                ed.sync();
            }
            assert!(!ed.once_picked().level_one && !ed.once_picked().level_shape);
        }
    }
    let (mut ed, mut sel) = editor(false);
    let r = rect(&mut ed, v(0.0, 0.0), 12.0);
    boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(80.0, 80.0), PLAIN);
    assert!(ed.once_picked().level_one && ed.once_picked().level_shape);
    assert_eq!(ed.relate_once("Horizontal"), Ok(Aligned::Moved));
    assert!(way(&ed, r[0]).y.abs() < 1e-9 && square(&ed, r[0], r[1]));
    // Nor does a closed group come apart: joined to a line, the two turn as one.
    let (mut ed, mut sel) = editor(false);
    let run = lines(&mut ed, &at, false);
    ed.selection = set(&run[1..]);
    ed.make_group().unwrap();
    ed.selection.clear();
    ed.sync();
    boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(150.0, 40.0), PLAIN);
    assert_eq!(ed.selection, set(&run));
    let turn = way(&ed, run[1]).dot(way(&ed, run[2]));
    assert_eq!(ed.relate_once("Horizontal"), Ok(Aligned::Moved));
    assert!((way(&ed, run[1]).dot(way(&ed, run[2])) - turn).abs() < 1e-9);
}

/// Joined lines in a box are offered what there is between them, and asked for the one that
/// stays; then they are as if clicked.
#[test]
fn joined_lines_in_a_box_are_offered_what_is_between_them() {
    let (mut ed, mut sel) = editor(false);
    let l = lines(&mut ed, &[v(0.0, 0.0), v(40.0, 0.0), v(48.0, 30.0)], false);
    boxed(&mut ed, &mut sel, v(-20.0, -20.0), v(80.0, 80.0), PLAIN);
    let all = [
        "Horizontal",
        "Vertical",
        "Parallel",
        "Perpendicular",
        "Collinear",
        "Equal",
    ];
    assert_eq!(ed.once_options(), all);
    let picked = ed.once_picked();
    assert!(
        !picked.stays
            && picked
                .hint
                .starts_with("Shift-click the one that should stay")
    );
    for label in ["Parallel", "Perpendicular", "Collinear", "Equal"] {
        assert_eq!(why(&mut ed, label), UNKNOWN);
    }
    let leg = on(&ed, l[1]);
    click(&mut ed, &mut sel, leg, SHIFT);
    assert_eq!(ed.once_options(), all);
    assert!(ed.once_picked().stays);
    assert_eq!(ed.relate_once("Perpendicular"), Ok(Aligned::Moved));
    assert!(square(&ed, l[0], l[1]));
}

/// Symmetric about a shape with no edge clicked asks for the edge.
#[test]
fn symmetric_about_a_shape_asks_for_its_edge() {
    let edge = "Shift-click the edge to go by, then the one that stays";
    for fill in [false, true] {
        let (mut ed, mut sel) = editor(false);
        let r = rect(&mut ed, v(0.0, 0.0), 0.0);
        let p = point(&mut ed, v(60.0, 10.0));
        let q = point(&mut ed, v(-50.0, 90.0));
        if fill {
            ed.add_fill_at(v(20.0, 10.0)).unwrap();
            ed.settle_areas();
            click(&mut ed, &mut sel, v(60.0, 10.0), PLAIN);
            click(&mut ed, &mut sel, v(-50.0, 90.0), SHIFT);
            click(&mut ed, &mut sel, v(12.0, 7.0), SHIFT);
        } else {
            boxed(&mut ed, &mut sel, v(-10.0, -10.0), v(70.0, 30.0), PLAIN);
            click(&mut ed, &mut sel, v(-50.0, 90.0), SHIFT);
        }
        assert_eq!(ed.selection, set(&[r.clone(), vec![p, q]].concat()));
        assert!(ed.once_options().contains(&"Symmetric"));
        assert_eq!(why(&mut ed, "Symmetric"), edge, "fill {fill}");
        let side = on(&ed, r[1]);
        click(&mut ed, &mut sel, side, SHIFT);
        if !fill {
            click(&mut ed, &mut sel, v(60.0, 10.0), SHIFT);
        }
        let stays = if fill { q } else { p };
        let was = (at(&ed, stays), ends(&ed, r[1]));
        assert_eq!(ed.relate_once("Symmetric"), Ok(Aligned::Moved));
        assert_eq!((at(&ed, stays), ends(&ed, r[1])), was);
    }
}

/// With relations made once, the one drawn heavier is the one that stays, not the active one;
/// and none is where it stays by no edge of its own.
#[test]
fn what_stays_is_drawn_heavier() {
    use drift_core::Emphasis;
    for how in ["Tab", "a group", "a fill"] {
        let (mut ed, mut sel) = editor(false);
        let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 71.0)], false)[0];
        let r = rect(&mut ed, v(0.0, 0.0), 0.0);
        if how == "a fill" {
            ed.add_fill_at(v(20.0, 10.0)).unwrap();
            ed.settle_areas();
        }
        if how == "a group" {
            ed.selection = set(&r);
            ed.make_group().unwrap();
            ed.sync();
        }
        let on_l = on(&ed, l);
        click(&mut ed, &mut sel, on_l, PLAIN);
        match how {
            "Tab" => tab_click(&mut ed, &mut sel, v(10.0, 0.0), SHIFT),
            "a group" => click(&mut ed, &mut sel, v(10.0, 0.0), SHIFT),
            _ => click(&mut ed, &mut sel, v(12.0, 7.0), SHIFT),
        }
        hover(&mut ed, &mut sel, v(300.0, 300.0));
        // As the canvas has them, from the lists it keeps: they follow the switch.
        let mut cache = crate::frame_items::ItemsCache::default();
        let mut heavier = |ed: &Editor| -> Vec<Shape> {
            let lit = cache.prepare(ed, false, false, None);
            cache.restore();
            let lit = lit.iter().filter(|i| i.emphasis == Emphasis::Active);
            lit.map(|i| i.shape).collect()
        };
        let shape = |id: EntityId| ed.doc.shape(id).unwrap();
        let kept: Vec<Shape> = if how == "a group" {
            vec![]
        } else {
            vec![shape(l)]
        };
        let once: Vec<Shape> = if how == "a fill" {
            vec![]
        } else {
            vec![shape(r[0])]
        };
        assert_eq!(heavier(&ed), kept, "{how}");
        ed.marks_once = true;
        assert_eq!(heavier(&ed), once, "{how}");
        // Another edge clicked, and what stays has changed: so has the heavier one.
        click(&mut ed, &mut sel, on_l, SHIFT);
        hover(&mut ed, &mut sel, v(300.0, 300.0));
        assert_eq!(heavier(&ed), [ed.doc.shape(l).unwrap()], "{how}");
        ed.marks_once = false;
        assert_eq!(heavier(&ed), [ed.doc.shape(l).unwrap()], "{how}");
    }
}

/// One side picked on its own, with whole chains on or off, moves alone, and its neighbours
/// stretch.
#[test]
fn one_side_picked_by_a_click_moves_alone() {
    for chains in [true, false] {
        let (mut ed, mut sel) = editor(chains);
        let r = rect(&mut ed, v(0.0, 0.0), 0.0);
        let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 64.0)], false)[0];
        let (side, on_l) = (on(&ed, r[2]), on(&ed, l));
        click_one(&mut ed, &mut sel, side, PLAIN);
        assert_eq!(ed.selection, set(&r[2..3]));
        click(&mut ed, &mut sel, on_l, SHIFT);
        let bottom = ends(&ed, r[0]);
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        assert!(parallel(&ed, r[2], l));
        assert_eq!(ends(&ed, r[0]), bottom, "the opposite side stays");
    }
}

#[test]
fn symmetric_moves_the_point_clicked_first_wherever_the_line_comes() {
    for place in 0..3 {
        let (mut ed, mut sel) = editor(false);
        let axis = lines(&mut ed, &[v(0.0, -20.0), v(10.0, 80.0)], false)[0];
        let (p, q) = (
            point(&mut ed, v(-30.0, 10.0)),
            point(&mut ed, v(40.0, 25.0)),
        );
        let mut order = vec![at(&ed, p), at(&ed, q)];
        order.insert(place, on(&ed, axis));
        for (i, to) in order.into_iter().enumerate() {
            click(&mut ed, &mut sel, to, if i == 0 { PLAIN } else { SHIFT });
        }
        assert_eq!(ed.selection, set(&[p, q, axis]));
        assert!(ed.once_options().contains(&"Symmetric"));
        let stays = (at(&ed, q), ends(&ed, axis));
        assert_eq!(ed.relate_once("Symmetric"), Ok(Aligned::Moved));
        assert_eq!((at(&ed, q), ends(&ed, axis)), stays, "line at {place}");
        let (u, [a, _]) = (way(&ed, axis), ends(&ed, axis));
        let (p, q) = (at(&ed, p) - a, at(&ed, q) - a);
        assert!((p.dot(u) - q.dot(u)).abs() < 1e-9);
        assert!((p.perp_dot(u) + q.perp_dot(u)).abs() < 1e-9);
    }
    // In a box, with the line clicked last: which point was picked later isn't known.
    let (mut ed, mut sel) = editor(false);
    let axis = lines(&mut ed, &[v(0.0, -20.0), v(10.0, 80.0)], false)[0];
    let (p, q) = (
        point(&mut ed, v(-30.0, 10.0)),
        point(&mut ed, v(40.0, 25.0)),
    );
    boxed(&mut ed, &mut sel, v(-50.0, -50.0), v(90.0, 90.0), PLAIN);
    assert_eq!(ed.selection, set(&[p, q, axis]));
    let on_axis = on(&ed, axis);
    click(&mut ed, &mut sel, on_axis, SHIFT);
    let point = "Shift-click the point that should stay";
    assert_eq!(why(&mut ed, "Symmetric"), point);
    let (stays, moves) = (at(&ed, p), at(&ed, q));
    click(&mut ed, &mut sel, stays, SHIFT);
    assert_eq!(ed.relate_once("Symmetric"), Ok(Aligned::Moved));
    assert_eq!(at(&ed, p), stays);
    assert_ne!(at(&ed, q), moves);
}

#[test]
fn with_a_middle_picked_the_last_of_the_two_stays() {
    for point_last in [false, true] {
        let (mut ed, mut sel) = editor(false);
        let l = lines(&mut ed, &[v(0.0, 0.0), v(40.0, 10.0)], false)[0];
        let p = point(&mut ed, v(70.0, 40.0));
        let middle = v(20.0, 5.0);
        let clicks = if point_last {
            [middle, v(70.0, 40.0)]
        } else {
            [v(70.0, 40.0), middle]
        };
        click(&mut ed, &mut sel, clicks[0], PLAIN);
        click(&mut ed, &mut sel, clicks[1], SHIFT);
        assert_eq!(ed.selected_midpoints, set(&[l]));
        assert_eq!(ed.selection, set(&[p]));
        assert_eq!(ed.once_options(), ["Midpoint"]);
        let (was, line) = (at(&ed, p), ends(&ed, l));
        assert_eq!(ed.relate_once("Midpoint"), Ok(Aligned::Moved));
        let [a, b] = ends(&ed, l);
        assert!((a.midpoint(b)).distance(at(&ed, p)) < 1e-9);
        if point_last {
            assert_eq!(at(&ed, p), was);
            assert!((a - line[0]).distance(b - line[1]) < 1e-9, "it only slides");
        } else {
            assert_eq!([a, b], line);
        }
    }
}

/// What is offered goes by the same things: a rectangle picked whole counts as the edge
/// clicked.
#[test]
fn what_is_offered_once_goes_by_the_edges_clicked() {
    let (mut ed, mut sel) = editor(true);
    let r = rect(&mut ed, v(0.0, 0.0), 12.0);
    let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 64.0)], false)[0];
    let c = circle(&mut ed, v(100.0, 40.0), 8.0);
    let (on_r, on_l) = (on(&ed, r[0]), on(&ed, l));
    click(&mut ed, &mut sel, on_r, PLAIN);
    assert_eq!(ed.once_options(), ["Horizontal", "Vertical"]);
    click(&mut ed, &mut sel, on_l, SHIFT);
    let kept: Vec<&str> = ed.relation_options().iter().map(|o| o.label).collect();
    assert!(!kept.contains(&"Perpendicular"), "five lines: {kept:?}");
    let lines = [
        "Horizontal",
        "Vertical",
        "Parallel",
        "Perpendicular",
        "Collinear",
        "Equal",
    ];
    assert_eq!(ed.once_options(), lines);
    click(&mut ed, &mut sel, on_l, PLAIN);
    click(&mut ed, &mut sel, v(108.0, 40.0), SHIFT);
    assert_eq!(ed.selection, set(&[l, c]));
    assert_eq!(ed.once_options(), ["Tangent"]);
    // Nothing between points and curves is offered but what they have.
    click(&mut ed, &mut sel, v(300.0, 300.0), PLAIN);
    assert!(ed.selection.is_empty() && ed.once_options().is_empty());
}

/// A wall goes whole, by the segment clicked last.
#[test]
fn a_wall_goes_by_the_segment_clicked() {
    let (mut ed, mut sel) = editor(false);
    ed.prefs.wall_thickness = 4.0;
    let mut tool = WallTool::default();
    for p in [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 40.0)] {
        tool.handle(Input::Hover(Pointer::new(p, TOL)), &mut ed);
        tool.handle(Input::Click(Pointer::new(p, TOL), PLAIN), &mut ed);
    }
    tool.handle(Input::Finish, &mut ed);
    ed.sync();
    let id = ed.doc.walls().next().unwrap().0;
    let run = ed.wall_curves(id);
    assert_eq!(run.len(), 2);
    let l = lines(&mut ed, &[v(0.0, 90.0), v(30.0, 101.0)], false)[0];
    let on_l = on(&ed, l);
    for (k, face) in [v(20.0, 2.0), v(62.0, 25.0)].into_iter().enumerate() {
        click(&mut ed, &mut sel, face, PLAIN);
        click(&mut ed, &mut sel, on_l, SHIFT);
        let before = ed.doc.clone();
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        assert!(parallel(&ed, run[k], l), "segment {k}");
        assert!(square(&ed, run[0], run[1]));
        ed.doc = before;
        ed.sync();
    }
    // Clicked last, it stays: also where Tab took it whole.
    for whole in [false, true] {
        click(&mut ed, &mut sel, on_l, PLAIN);
        let face = v(62.0, 25.0);
        if whole {
            tab_click(&mut ed, &mut sel, face, SHIFT);
        } else {
            click(&mut ed, &mut sel, face, SHIFT);
        }
        let (before, was) = (ed.doc.clone(), ends(&ed, run[1]));
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        assert_eq!(ends(&ed, run[1]), was, "whole {whole}");
        assert!(parallel(&ed, run[1], l), "whole {whole}");
        ed.doc = before;
        ed.sync();
    }
}

/// A click in an open area picks the curves round it: one shape where they are joined, and
/// several lines, none the last, where they only cross.
#[test]
fn an_area_is_one_shape_only_where_its_curves_are_joined() {
    for joined in [true, false] {
        let (mut ed, mut sel) = editor(false);
        ed.change_rules(|r| r.regions_need_fill = false);
        let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 71.0)], false)[0];
        let around = if joined {
            rect(&mut ed, v(0.0, 0.0), 0.0)
        } else {
            let ends = [
                [v(-5.0, 0.0), v(45.0, 0.0)],
                [v(40.0, -5.0), v(40.0, 25.0)],
                [v(45.0, 20.0), v(-5.0, 20.0)],
                [v(0.0, 25.0), v(0.0, -5.0)],
            ];
            ends.map(|e| lines(&mut ed, &e, false)[0]).to_vec()
        };
        ed.settle_areas();
        let on_l = on(&ed, l);
        click(&mut ed, &mut sel, on_l, PLAIN);
        click(&mut ed, &mut sel, v(12.0, 7.0), SHIFT);
        assert_eq!(ed.selection, set(&[around.clone(), vec![l]].concat()));
        let no_edge = "Shift-click the edge to go by, then the one that stays";
        let expected = if joined { no_edge } else { UNKNOWN };
        assert_eq!(why(&mut ed, "Parallel"), expected);
        // The line stays: the shape goes whole, or each of the lines goes to it.
        click(&mut ed, &mut sel, on_l, SHIFT);
        assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
        assert_eq!(parallel(&ed, around[0], around[1]), !joined);
        assert!(parallel(&ed, around[0], l));
    }
}

/// An array is picked whole and has no active curve. Clicked last, it stays, by the curve
/// clicked.
#[test]
fn an_array_clicked_last_stays() {
    use drift_core::{ArrayBase, ArrayLayout, Sizing};
    let (mut ed, mut sel) = editor(false);
    let source = lines(&mut ed, &[v(0.0, 0.0), v(20.0, 5.0)], false);
    let l = lines(&mut ed, &[v(0.0, 60.0), v(30.0, 71.0)], false)[0];
    let row = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 50.0.into(),
        },
        clear: false,
        across: None,
    };
    let draft = ed.array_draft(&source, &[], row, ArrayBase::default());
    ed.make_array(draft).unwrap();
    ed.selection.clear();
    ed.sync();
    let on_l = on(&ed, l);
    click(&mut ed, &mut sel, on_l, PLAIN);
    click(&mut ed, &mut sel, v(106.0, 1.5), SHIFT);
    assert!(ed.selection.len() > 2 && ed.active().is_none());
    assert_eq!(ed.relate_once("Parallel"), Ok(Aligned::Moved));
    assert!(parallel(&ed, l, source[0]));
    assert_eq!(ends(&ed, source[0]), [v(0.0, 0.0), v(20.0, 5.0)]);
}

/// More than are gone through: it says so, loose or in one chain, whichever was clicked.
#[test]
fn too_many_picked_says_so() {
    for joined in [true, false] {
        let (mut ed, mut sel) = editor(false);
        let at: Vec<DVec2> = (0..=300)
            .map(|i| v(f64::from(i) * 20.0, f64::from(i % 2) * 7.0))
            .collect();
        let all = if joined {
            lines(&mut ed, &at, false)
        } else {
            let each = at.windows(2).map(|w| [w[0], w[1] - v(5.0, 0.0)]);
            each.flat_map(|e| lines(&mut ed, &e, false)).collect()
        };
        for last in [all[0], all[299]] {
            boxed(&mut ed, &mut sel, v(-50.0, -50.0), v(6500.0, 50.0), PLAIN);
            assert_eq!(ed.selection.len(), 300);
            let spot = on(&ed, last);
            click(&mut ed, &mut sel, spot, SHIFT);
            assert!(ed.once_options().contains(&"Parallel"));
            assert!(why(&mut ed, "Parallel").starts_with("more than 200 picked"));
        }
    }
}

/// Clicks, boxes and the rest at random, then whatever is offered: each does it, the one
/// clicked last staying to the bit, or says why and changes nothing. What is offered always
/// fits.
#[test]
fn whatever_is_offered_does_it_or_says_why() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut below = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let (mut done, mut refused, mut clicks_last) = (0, 0, 0);
    for round in 0..500 {
        let (mut ed, mut sel) = editor(round % 2 == 0);
        let mut curves = rect(&mut ed, v(0.0, 0.0), 12.0);
        curves.extend(rect(&mut ed, v(100.0, 0.0), 31.0));
        ed.selection = set(&curves[4..8]);
        ed.make_group().unwrap();
        curves.extend(lines(
            &mut ed,
            &[v(0.0, 80.0), v(40.0, 86.0), v(48.0, 116.0)],
            false,
        ));
        curves.extend(lines(&mut ed, &[v(90.0, 80.0), v(130.0, 95.0)], false));
        let c = [
            circle(&mut ed, v(180.0, 20.0), 9.0),
            circle(&mut ed, v(180.0, 80.0), 14.0),
        ];
        let loose = [
            point(&mut ed, v(-40.0, 20.0)),
            point(&mut ed, v(-50.0, 90.0)),
        ];
        ed.forget_clicks();
        ed.selection.clear();
        ed.sync();
        // The spot last clicked, and what is there.
        let mut last: Option<EntityId> = None;
        for step in 0..1 + below(4) {
            let mods = if step == 0 { PLAIN } else { SHIFT };
            let id = match below(4) {
                0 => loose[below(2)],
                1 => c[below(2)],
                _ => curves[below(curves.len())],
            };
            let spot = match ed.doc.shape(id).unwrap() {
                Shape::Line { a, b } => a.lerp(b, 0.3),
                Shape::Circle { center, radius } => center + v(radius, 0.0),
                Shape::Point(p) => p,
                _ => panic!(),
            };
            match below(8) {
                0 => {
                    let to = spot + v(70.0, 60.0);
                    boxed(&mut ed, &mut sel, spot - v(9.0, 9.0), to, mods);
                    last = None;
                }
                1 if ed.doc.get(id).unwrap().kind.ends().is_some() => {
                    tab_click(&mut ed, &mut sel, spot, mods);
                    last = Some(id);
                }
                _ => {
                    click(&mut ed, &mut sel, spot, mods);
                    last = Some(id);
                }
            }
        }
        for label in ed.once_options() {
            let before = state(&ed);
            let stays = last.map(|id| match ed.doc.get(id).unwrap().kind {
                EntityKind::Circle { radius, .. } => (ed.doc.shape(id), Some(radius)),
                _ => (ed.doc.shape(id), None),
            });
            let of_lines = last.is_some_and(|id| ed.doc.point(id).is_err());
            let levels = matches!(label, "Horizontal" | "Vertical") && of_lines;
            match ed.relate_once(label) {
                Ok(Aligned::Moved) => {
                    done += 1;
                    if let (Some(id), Some((shape, _))) = (last, stays)
                        && !levels
                        && label != "Symmetric"
                    {
                        clicks_last += 1;
                        assert_eq!(ed.doc.shape(id), shape, "round {round}: {label}");
                    }
                    assert_eq!(ed.doc.constraints().count(), 0);
                    assert!(ed.undo());
                    ed.sync();
                }
                Ok(Aligned::Already) => {}
                Err(refusal) => {
                    refused += 1;
                    let why = refusal.why;
                    assert!(
                        !why.contains("doesn't fit"),
                        "round {round}: {label} is offered, and {why}"
                    );
                }
            }
            assert_eq!(state(&ed), before, "round {round}: {label}");
        }
    }
    assert!(
        done > 60 && refused > 5 && clicks_last > 30,
        "{done} {refused} {clicks_last}"
    );
}
