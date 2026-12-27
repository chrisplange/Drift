//! Click picks: single curve or whole chain (#924). What the hover lights, and what a click, a
//! double-click, a drag and Tab take.

use drift_core::Layer;

use super::*;
use crate::editor::{PickFilter, PickKind};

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

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

type Ids = BTreeSet<EntityId>;

/// An editor with whole chains on, or off, and nothing in it.
fn editor(chains: bool) -> Editor {
    let mut ed = Editor::default();
    ed.prefs.pick_chains = chains;
    ed
}

/// The lines from each of `at` to the next (and back to the first, `closed`), one shape.
fn polyline(ed: &mut Editor, at: &[DVec2], closed: bool) -> Vec<EntityId> {
    ed.doc.begin();
    let ps: Vec<EntityId> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    let n = ps.len() - usize::from(!closed);
    let ids = (0..n)
        .map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % ps.len()]).unwrap())
        .collect();
    ed.commit("Lines");
    ids
}

/// A rectangle `w` by `h` from `at`: its bottom, right, top and left sides.
fn rect(ed: &mut Editor, at: DVec2, w: f64, h: f64) -> [EntityId; 4] {
    let corners = [at, at + v(w, 0.0), at + v(w, h), at + v(0.0, h)];
    polyline(ed, &corners, true).try_into().unwrap()
}

/// A 40 × 20 rectangle at the origin, with whole chains on or off.
fn one_rect(chains: bool) -> (Editor, SelectTool, [EntityId; 4]) {
    let mut ed = editor(chains);
    let sides = rect(&mut ed, DVec2::ZERO, 40.0, 20.0);
    (ed, SelectTool::default(), sides)
}

/// On the bottom side of [`one_rect`], away from its ends and its middle.
const BOTTOM: DVec2 = DVec2::new(10.0, 0.0);
/// On its right side, the same.
const RIGHT: DVec2 = DVec2::new(40.0, 5.0);

fn hover(ed: &mut Editor, sel: &mut SelectTool, at: DVec2) {
    sel.handle(Input::Hover(Pointer::new(at, TOL)), ed);
}

fn click(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    hover(ed, sel, at);
    sel.handle(Input::Click(Pointer::new(at, TOL), mods), ed);
    ed.sync();
}

/// A double-click as the app sends it: a click, then a click and the double-click.
fn double_click(ed: &mut Editor, sel: &mut SelectTool, at: DVec2, mods: Modifiers) {
    click(ed, sel, at, mods);
    click(ed, sel, at, mods);
    let mut p = Pointer::new(at, TOL);
    (p.shift, p.command, p.alt) = (mods.shift, mods.command, mods.alt);
    sel.handle(Input::DoubleClick(p), ed);
    ed.sync();
}

/// A drag of the mouse from `from` by `by`, in steps.
fn drag(ed: &mut Editor, sel: &mut SelectTool, from: DVec2, by: DVec2, mods: Modifiers) {
    sel.handle(Input::DragStart(Pointer::new(from, TOL), mods), ed);
    for k in 1..=5 {
        let at = from + by * (f64::from(k) / 5.0);
        sel.handle(Input::Drag(Pointer::new(at, TOL)), ed);
    }
    sel.handle(Input::DragEnd(Pointer::new(from + by, TOL), mods), ed);
    ed.sync();
}

fn set(ids: &[EntityId]) -> Ids {
    ids.iter().copied().collect()
}

fn lit(ed: &Editor) -> Ids {
    ed.lit_chain().cloned().unwrap_or_default()
}

/// A line's ends.
fn ends(ed: &Editor, line: EntityId) -> [DVec2; 2] {
    match ed.doc.shape(line) {
        Some(Shape::Line { a, b }) => [a, b],
        other => panic!("a line, not {other:?}"),
    }
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

/// Each line's ends are where `was` has them, moved by `by`.
fn moved_by(ed: &Editor, lines: &[EntityId], was: &[[DVec2; 2]], by: DVec2) -> bool {
    lines
        .iter()
        .zip(was)
        .all(|(l, was)| (0..2).all(|k| near(ends(ed, *l)[k], was[k] + by)))
}

// ---- Off: as before. ----

#[test]
fn off_a_click_hover_and_drag_take_the_one_curve() {
    let (mut ed, mut sel, sides) = one_rect(false);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.hovered, Some(sides[0]));
    assert!(ed.lit_chain().is_none() && ed.chain_to_pick(sides[0]).is_none());
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert_eq!(ed.active(), Some(sides[0]));
    click(&mut ed, &mut sel, RIGHT, SHIFT);
    assert_eq!(ed.selection, set(&sides[..2]));
    click(&mut ed, &mut sel, RIGHT, CTRL);
    assert_eq!(ed.selection, set(&sides[..1]));
    ed.selection.clear();
    // An unpicked side dragged moves alone, its neighbours stretching.
    drag(&mut ed, &mut sel, BOTTOM, v(0.0, -5.0), PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert!(near(ends(&ed, sides[0])[0], v(0.0, -5.0)));
    assert!(near(ends(&ed, sides[2])[0], v(40.0, 20.0)));
}

#[test]
fn off_tab_then_a_click_picks_the_chain_with_none_active() {
    let (mut ed, mut sel, sides) = one_rect(false);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.preview_chain(), Some(4));
    assert!(!ed.tab_took_one_curve() && ed.lit_chain().is_none());
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides));
    assert_eq!(ed.active(), None);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.preview_chain(), Some(4));
    assert_eq!(ed.preview_chain(), Some(0));
    assert!(!ed.tab_took_one_curve());
}

#[test]
fn off_a_double_click_on_a_curve_changes_nothing() {
    let (mut ed, mut sel, sides) = one_rect(false);
    double_click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    // All four picked: the click picks the one, the double-click no more.
    ed.selection = set(&sides);
    double_click(&mut ed, &mut sel, BOTTOM, SHIFT);
    assert_eq!(ed.selection, set(&sides));
}

#[test]
fn turned_off_nothing_stays_lit() {
    let (mut ed, mut sel, sides) = one_rect(true);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.preview_chain(), Some(0));
    ed.prefs.pick_chains = false;
    assert!(!ed.tab_took_one_curve());
    hover(&mut ed, &mut sel, BOTTOM);
    assert!(ed.lit_chain().is_none());
    ed.prefs.pick_chains = true;
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(lit(&ed), set(&sides), "Tab's one curve went with it");
}

// ---- Hover and click. ----

#[test]
fn a_hover_lights_the_chain_and_a_click_picks_it() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let lone = polyline(&mut ed, &[v(0.0, 50.0), v(40.0, 50.0)], false)[0];
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.hovered, Some(sides[0]), "still the one curve");
    assert_eq!(lit(&ed), set(&sides));
    let lit_items = |ed: &Editor| {
        let items = ed.items().into_iter();
        items
            .filter(|i| matches!(i.shape, Shape::Line { .. }))
            .filter(|i| i.emphasis == drift_core::Emphasis::Hovered)
            .count()
    };
    assert_eq!(lit_items(&ed), 4);
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides));
    assert_eq!(ed.active(), Some(sides[0]));
    // Clicked again on the spot, there is nothing more: the same.
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides));
    // A line on its own: as ever.
    hover(&mut ed, &mut sel, v(10.0, 50.0));
    assert!(ed.lit_chain().is_none());
    click(&mut ed, &mut sel, v(10.0, 50.0), PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&[lone]), Some(lone)));
    // And off it all.
    hover(&mut ed, &mut sel, v(80.0, 80.0));
    assert!(ed.lit_chain().is_none());
    click(&mut ed, &mut sel, v(80.0, 80.0), PLAIN);
    assert!(ed.selection.is_empty() && ed.active().is_none());
}

#[test]
fn shift_adds_a_chain_and_ctrl_takes_it_away() {
    let (mut ed, mut sel, a) = one_rect(true);
    let b = rect(&mut ed, v(60.0, 0.0), 40.0, 20.0);
    let both = set(&[a, b].concat());
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    click(&mut ed, &mut sel, v(70.0, 0.0), SHIFT);
    assert_eq!((&ed.selection, ed.active()), (&both, Some(b[0])));
    // Another edge of one picked already: that edge is the active one.
    click(&mut ed, &mut sel, RIGHT, SHIFT);
    assert_eq!((&ed.selection, ed.active()), (&both, Some(a[1])));
    // Ctrl takes a chain away by any of its edges, and adds one that isn't picked.
    click(&mut ed, &mut sel, v(100.0, 5.0), CTRL);
    assert_eq!(ed.selection, set(&a));
    click(&mut ed, &mut sel, v(100.0, 5.0), CTRL);
    assert_eq!((&ed.selection, ed.active()), (&both, Some(b[1])));
    click(&mut ed, &mut sel, BOTTOM, CTRL);
    click(&mut ed, &mut sel, v(100.0, 5.0), CTRL);
    assert!(ed.selection.is_empty());
}

#[test]
fn the_clicked_side_is_active() {
    let (mut ed, mut sel, sides) = one_rect(true);
    for (at, side) in [
        (BOTTOM, 0),
        (RIGHT, 1),
        (v(10.0, 20.0), 2),
        (v(0.0, 5.0), 3),
    ] {
        click(&mut ed, &mut sel, at, PLAIN);
        assert_eq!(ed.active(), Some(sides[side]), "clicked");
        click(&mut ed, &mut sel, v(80.0, 80.0), PLAIN);
        click(&mut ed, &mut sel, at, SHIFT);
        assert_eq!(ed.active(), Some(sides[side]), "with Shift");
        click(&mut ed, &mut sel, v(80.0, 80.0), PLAIN);
        click(&mut ed, &mut sel, at, CTRL);
        assert_eq!(ed.active(), Some(sides[side]), "with Ctrl");
        click(&mut ed, &mut sel, v(80.0, 80.0), PLAIN);
        drag(&mut ed, &mut sel, at, v(3.0, 0.0), PLAIN);
        assert_eq!(ed.active(), Some(sides[side]), "dragged");
        assert!(ed.undo());
        ed.selection.clear();
        assert!(ed.pick_chain_at(sides[side]), "right-clicked");
        assert_eq!(
            (&ed.selection, ed.active()),
            (&set(&sides), Some(sides[side]))
        );
        ed.selection.clear();
    }
}

#[test]
fn a_corner_and_a_middle_pick_on_their_own() {
    let (mut ed, mut sel, sides) = one_rect(true);
    hover(&mut ed, &mut sel, v(0.2, 0.2));
    let corner = ed.hovered.expect("the corner");
    assert!(ed.doc.get(corner).unwrap().kind.is_point());
    assert!(ed.lit_chain().is_none());
    click(&mut ed, &mut sel, v(0.2, 0.2), PLAIN);
    assert_eq!(ed.selection, set(&[corner]));
    // The bottom's middle: its midpoint, and nothing lit; clicked again, the chain.
    let middle = v(20.0, 0.1);
    hover(&mut ed, &mut sel, middle);
    assert_eq!((ed.hovered, ed.hovered_midpoint), (None, Some(sides[0])));
    assert!(ed.lit_chain().is_none());
    click(&mut ed, &mut sel, middle, PLAIN);
    assert_eq!(ed.selected_midpoints, set(&sides[..1]));
    assert!(ed.selection.is_empty());
    click(&mut ed, &mut sel, middle, PLAIN);
    assert!(ed.selected_midpoints.is_empty());
    assert_eq!((&ed.selection, ed.active()), (&set(&sides), Some(sides[0])));
    // A drag from the middle moves the shape.
    ed.selection.clear();
    let was = sides.map(|s| ends(&ed, s));
    drag(&mut ed, &mut sel, middle, v(3.0, 4.0), PLAIN);
    assert!(moved_by(&ed, &sides, &was, v(3.0, 4.0)));
}

// ---- Tab. ----

#[test]
fn tab_then_a_click_picks_the_one_side() {
    let (mut ed, mut sel, sides) = one_rect(true);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(ed.preview_chain(), Some(0));
    assert!(ed.tab_took_one_curve() && ed.chain_preview.is_none());
    hover(&mut ed, &mut sel, BOTTOM);
    assert!(ed.lit_chain().is_none());
    // Again: the chain, and again the one curve.
    assert_eq!(ed.preview_chain(), Some(4));
    assert_eq!(lit(&ed), set(&sides));
    assert_eq!(ed.preview_chain(), Some(0));
    // It goes along the chain with the pointer.
    hover(&mut ed, &mut sel, RIGHT);
    assert!(ed.lit_chain().is_none());
    click(&mut ed, &mut sel, RIGHT, PLAIN);
    assert_eq!(
        (&ed.selection, ed.active()),
        (&set(&sides[1..2]), Some(sides[1]))
    );
    // It was for the one click.
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(lit(&ed), set(&sides));
    // With Shift the one side is added, with Ctrl it is taken away.
    ed.preview_chain();
    click(&mut ed, &mut sel, BOTTOM, SHIFT);
    assert_eq!(ed.selection, set(&sides[..2]));
    ed.preview_chain();
    click(&mut ed, &mut sel, BOTTOM, CTRL);
    assert_eq!(ed.selection, set(&sides[1..2]));
    // Off the chain it is forgotten.
    ed.preview_chain();
    hover(&mut ed, &mut sel, v(80.0, 80.0));
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(lit(&ed), set(&sides));
}

/// A click near a corner picked the chain; Tab and a click there pick the side under the
/// pointer, not the one next to it (which would be the next thing on the spot).
#[test]
fn tab_near_a_corner_does_not_pick_the_neighbour() {
    let (mut ed, mut sel, sides) = one_rect(true);
    // In reach of both sides, out of reach of the corner (1.17 off).
    let at = v(0.9, 0.75);
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selection, set(&sides));
    hover(&mut ed, &mut sel, at);
    assert_eq!(ed.preview_chain(), Some(0));
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]), "the nearer side");
    // Without Tab the two sides there are one thing.
    ed.pick_cycle.reset();
    for _ in 0..3 {
        click(&mut ed, &mut sel, at, PLAIN);
        assert_eq!(ed.selection, set(&sides));
        assert_eq!(ed.out.info.take(), None);
    }
}

#[test]
fn tabs_one_curve_lasts_over_a_middle_and_a_corner() {
    let (mut ed, mut sel, sides) = one_rect(true);
    hover(&mut ed, &mut sel, BOTTOM);
    ed.preview_chain();
    for at in [v(20.0, 0.1), v(30.0, 0.0), v(39.9, 0.1), RIGHT] {
        hover(&mut ed, &mut sel, at);
        assert!(ed.tab_took_one_curve() && ed.lit_chain().is_none(), "{at}");
    }
    click(&mut ed, &mut sel, RIGHT, PLAIN);
    assert_eq!(ed.selection, set(&sides[1..2]));
}

/// Tab over a side's middle goes to the one curve and back, rather than widening what is
/// picked; at a corner it goes back.
#[test]
fn tab_at_a_middle_or_a_corner_swaps_too() {
    let (mut ed, mut sel, sides) = one_rect(true);
    ed.selection = set(&sides[..1]);
    hover(&mut ed, &mut sel, v(20.0, 0.1));
    assert_eq!(ed.preview_chain(), Some(0));
    assert_eq!(ed.preview_chain(), Some(4));
    assert_eq!(ed.preview_chain(), Some(0));
    hover(&mut ed, &mut sel, v(39.9, 0.1));
    assert_eq!(ed.preview_chain(), Some(4));
    assert!(!ed.tab_took_one_curve());
    assert_eq!(ed.selection, set(&sides[..1]));
    // At a corner with nothing taken alone, and over nothing: as ever.
    assert_eq!(ed.preview_chain(), None);
    hover(&mut ed, &mut sel, v(80.0, 80.0));
    assert_eq!(ed.preview_chain(), None);
}

/// Two crossing rectangles, and where the first's bottom crosses the second's left, nearer
/// the first.
fn crossing(chains: bool) -> (Editor, SelectTool, [EntityId; 4], [EntityId; 4], DVec2) {
    let (mut ed, sel, a) = one_rect(chains);
    let b = rect(&mut ed, v(10.0, -6.0), 40.0, 20.0);
    (ed, sel, a, b, v(10.4, 0.2))
}

/// With the second shape on the spot lit, Tab takes the second's side: for the hover, a click,
/// a Shift+click, a double-click and a drag; and again, its chain.
#[test]
fn tab_where_shapes_cross_keeps_to_the_one_lit() {
    let on_second = || {
        let (mut ed, mut sel, a, b, at) = crossing(true);
        click(&mut ed, &mut sel, at, PLAIN);
        assert_eq!(ed.selection, set(&a));
        hover(&mut ed, &mut sel, at);
        assert_eq!(lit(&ed), set(&b));
        assert_eq!(ed.preview_chain(), Some(0));
        // (The pointer need not be still.)
        for at in [at, at + v(0.1, 0.0), at] {
            hover(&mut ed, &mut sel, at);
            assert_eq!(ed.hovered, Some(b[3]));
            assert!(ed.tab_took_one_curve() && ed.lit_chain().is_none());
        }
        (ed, sel, a, b, at)
    };
    let (mut ed, mut sel, _, b, at) = on_second();
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&[b[3]]), Some(b[3])));
    let (mut ed, mut sel, a, b, at) = on_second();
    click(&mut ed, &mut sel, at, SHIFT);
    assert_eq!(ed.selection, set(&[&a[..], &[b[3]]].concat()));
    let (mut ed, mut sel, _, b, at) = on_second();
    double_click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selection, set(&[b[3]]));
    let (mut ed, mut sel, a, b, at) = on_second();
    let was = a.map(|s| ends(&ed, s));
    drag(&mut ed, &mut sel, at, v(-4.0, 0.0), PLAIN);
    assert_eq!(ed.selection, set(&[b[3]]));
    assert!(near(ends(&ed, b[3])[1], v(6.0, -6.0)), "stretched");
    assert!(moved_by(&ed, &a, &was, DVec2::ZERO));
    // Back up: the second's chain.
    let (mut ed, mut sel, _, b, at) = on_second();
    assert_eq!(ed.preview_chain(), Some(4));
    hover(&mut ed, &mut sel, at);
    assert_eq!(lit(&ed), set(&b));
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&b), Some(b[3])));
}

/// With no click there before: Tab's one curve stays under a pointer that moves on to where
/// the other shape is nearer, till it is out of its reach.
#[test]
fn tabs_one_curve_stays_where_another_shape_is_nearer() {
    let (mut ed, mut sel, a, b, nearer_a) = crossing(true);
    hover(&mut ed, &mut sel, v(10.0, 0.6));
    assert_eq!(lit(&ed), set(&b));
    ed.preview_chain();
    hover(&mut ed, &mut sel, nearer_a);
    assert_eq!(ed.hovered, Some(b[3]));
    click(&mut ed, &mut sel, nearer_a, PLAIN);
    assert_eq!(ed.selection, set(&[b[3]]));
    hover(&mut ed, &mut sel, v(10.0, 0.6));
    ed.preview_chain();
    hover(&mut ed, &mut sel, v(13.0, 0.0));
    assert!(!ed.tab_took_one_curve());
    assert_eq!(lit(&ed), set(&a));
}

/// A dimension on the spot comes first; the click past it takes Tab's one curve.
#[test]
fn the_click_past_a_dimension_after_tab_picks_the_one_curve() {
    let (mut ed, mut sel, a, b, at) = crossing(true);
    let p = Pointer::new(at, TOL);
    for (skip, want) in [(0, a[0]), (1, b[3])] {
        ed.pick_cycle.reset();
        assert!(!click_past_annotation(&mut ed, &p), "the dimension first");
        ed.pick_cycle.end_frame(true);
        for _ in 0..skip {
            assert!(click_past_annotation(&mut ed, &p));
            sel.handle(Input::Click(p, PLAIN), &mut ed);
            ed.pick_cycle.end_frame(true);
        }
        hover(&mut ed, &mut sel, at);
        assert_eq!(ed.preview_chain(), Some(0));
        hover(&mut ed, &mut sel, at);
        assert!(ed.pick_cycle.hover_passes_annotation());
        // The app's order: the annotation's click, the hover, then the tool's.
        assert!(click_past_annotation(&mut ed, &p));
        click(&mut ed, &mut sel, at, PLAIN);
        ed.pick_cycle.end_frame(true);
        assert_eq!(ed.selection, set(&[want]));
    }
}

/// At a line's middle Tab takes the line, not its midpoint; and again, the chain.
#[test]
fn tab_at_a_middle_then_a_click_picks_the_line() {
    let middle = v(20.0, 0.1);
    let (mut ed, mut sel, sides) = one_rect(true);
    for picked_first in [false, true] {
        ed.pick_cycle.reset();
        clear_picks(&mut ed);
        if picked_first {
            click(&mut ed, &mut sel, middle, PLAIN);
            assert_eq!(ed.selected_midpoints, set(&sides[..1]));
        } else {
            hover(&mut ed, &mut sel, middle);
            assert_eq!(ed.hovered_midpoint, Some(sides[0]));
        }
        assert_eq!(ed.preview_chain(), Some(0));
        hover(&mut ed, &mut sel, middle);
        assert_eq!((ed.hovered, ed.hovered_midpoint), (Some(sides[0]), None));
        click(&mut ed, &mut sel, middle, PLAIN);
        assert_eq!(ed.selection, set(&sides[..1]), "{picked_first}");
        assert!(ed.selected_midpoints.is_empty());
    }
    // Back up, the chain is lit and picked.
    ed.pick_cycle.reset();
    clear_picks(&mut ed);
    hover(&mut ed, &mut sel, middle);
    assert_eq!(ed.preview_chain(), Some(0));
    assert_eq!(ed.preview_chain(), Some(4));
    assert_eq!(lit(&ed), set(&sides));
    hover(&mut ed, &mut sel, middle);
    assert_eq!(lit(&ed), set(&sides));
    click(&mut ed, &mut sel, middle, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&sides), Some(sides[0])));
    assert!(ed.selected_midpoints.is_empty());
    // Off the middle, that is over: the middle picks on its own again.
    ed.pick_cycle.reset();
    hover(&mut ed, &mut sel, middle);
    ed.preview_chain();
    ed.preview_chain();
    hover(&mut ed, &mut sel, BOTTOM);
    hover(&mut ed, &mut sel, middle);
    assert_eq!(ed.hovered_midpoint, Some(sides[0]));
    assert!(ed.lit_chain().is_none());
}

/// Pressed just off the side and dragged outward, the pointer is out of its reach before the
/// drag begins: it still takes the one side.
#[test]
fn tabs_one_curve_lasts_while_the_button_is_down() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let press = v(10.0, -0.7);
    hover(&mut ed, &mut sel, press);
    ed.preview_chain();
    ed.pointer_down = true;
    hover(&mut ed, &mut sel, press);
    hover(&mut ed, &mut sel, v(10.0, -1.4));
    assert_eq!(ed.hovered, None);
    drag(&mut ed, &mut sel, press, v(0.0, -5.0), PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert!(near(ends(&ed, sides[2])[0], v(40.0, 20.0)), "stretched");
    // With the button up, off the chain it goes.
    ed.pointer_down = false;
    assert!(!ed.tab_took_one_curve(), "for the one drag");
    let at = v(10.0, -5.0);
    hover(&mut ed, &mut sel, at);
    ed.preview_chain();
    hover(&mut ed, &mut sel, v(10.0, -7.0));
    assert!(!ed.tab_took_one_curve());
}

// ---- Double-click. ----

#[test]
fn a_double_click_picks_the_one_side() {
    let (mut ed, mut sel, sides) = one_rect(true);
    double_click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(
        (&ed.selection, ed.active()),
        (&set(&sides[..1]), Some(sides[0]))
    );
    // The chain picked by a click before it.
    click(&mut ed, &mut sel, RIGHT, PLAIN);
    double_click(&mut ed, &mut sel, RIGHT, PLAIN);
    assert_eq!(ed.selection, set(&sides[1..2]));
    // With Ctrl, the two clicks add it and take it away.
    ed.selection.clear();
    double_click(&mut ed, &mut sel, BOTTOM, CTRL);
    assert!(ed.selection.is_empty());
}

/// Two shapes crossing: on the second one's turn, a double-click takes the second's side.
#[test]
fn a_double_click_after_cycling_takes_the_one_it_was_on() {
    let (mut ed, mut sel, a) = one_rect(true);
    let b = rect(&mut ed, v(10.0, -6.0), 40.0, 20.0);
    // Where the first's bottom crosses the second's left, nearer the first.
    let at = v(10.4, 0.2);
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selection, set(&a));
    // The double-click's first click goes on to the second shape, its second back.
    double_click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&[b[3]]), Some(b[3])));
    // (Which of the two was clicked is moot now.)
    assert_eq!(ed.out.info.take(), None);
}

/// Where the double-click's first click picked something with no chain, it stays picked, though
/// a chain's side is nearer: as with single curves.
#[test]
fn a_double_click_after_cycling_to_a_lone_line_or_a_text_keeps_it() {
    for chains in [false, true] {
        let (mut ed, mut sel, sides) = one_rect(chains);
        let lone = polyline(&mut ed, &[v(10.0, -10.0), v(10.0, 9.0)], false)[0];
        let at = v(10.4, 0.2);
        click(&mut ed, &mut sel, at, PLAIN);
        assert!(ed.selection.contains(&sides[0]));
        double_click(&mut ed, &mut sel, at, PLAIN);
        assert_eq!((&ed.selection, ed.active()), (&set(&[lone]), Some(lone)));

        let (mut ed, mut sel, _) = one_rect(chains);
        ed.doc.begin();
        let text = drift_core::SketchText::new("Words here", v(5.0, -2.0), 5.0);
        let text = ed.doc.add_text(text);
        ed.commit("Text");
        click(&mut ed, &mut sel, v(8.0, 0.2), PLAIN);
        assert!(ed.selected_texts.is_empty());
        double_click(&mut ed, &mut sel, v(8.0, 0.2), PLAIN);
        assert_eq!(ed.selected_texts, [text].into());
        assert!(ed.selection.is_empty());
    }
}

/// The same for another shape's fill.
#[test]
fn a_double_click_after_cycling_to_another_shapes_fill_keeps_it() {
    let (mut ed, mut sel, _) = one_rect(true);
    let big = rect(&mut ed, v(-50.0, -50.0), 200.0, 200.0);
    let fill = ed.add_fill_at(v(-20.0, -20.0)).unwrap();
    ed.selection.clear();
    ed.selected_fills.clear();
    let at = v(10.0, -0.3);
    click(&mut ed, &mut sel, at, PLAIN);
    double_click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selected_fills, [fill].into());
    assert_eq!(ed.selection, set(&big));
}

#[test]
fn a_double_click_at_a_lines_middle_picks_the_line() {
    let (mut ed, mut sel, sides) = one_rect(true);
    double_click(&mut ed, &mut sel, v(20.0, 0.1), PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert!(ed.selected_midpoints.is_empty());
}

#[test]
fn a_shift_double_click_keeps_the_other_picks() {
    let (mut ed, mut sel, a) = one_rect(true);
    let b = rect(&mut ed, v(60.0, 0.0), 40.0, 20.0);
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    double_click(&mut ed, &mut sel, v(100.0, 5.0), SHIFT);
    let mut want = set(&a);
    want.insert(b[1]);
    assert_eq!((&ed.selection, ed.active()), (&want, Some(b[1])));
    // At a side's middle the clicks add its midpoint, which goes for the side itself.
    double_click(&mut ed, &mut sel, v(20.0, 0.1), SHIFT);
    assert_eq!(ed.selection, set(&[a[0], b[1]]));
    assert!(ed.selected_midpoints.is_empty());
}

// ---- Drags. ----

#[test]
fn dragging_an_unpicked_side_moves_the_rectangle_whole() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let was = sides.map(|s| ends(&ed, s));
    drag(&mut ed, &mut sel, BOTTOM, v(7.0, -5.0), PLAIN);
    assert_eq!(ed.selection, set(&sides));
    assert!(moved_by(&ed, &sides, &was, v(7.0, -5.0)));
    assert!(ed.undo());
    assert!(moved_by(&ed, &sides, &was, DVec2::ZERO));
    // With Shift it is added to what is picked, and all of it moves.
    let b = rect(&mut ed, v(60.0, 0.0), 40.0, 20.0);
    let all = [sides, b].concat();
    let was: Vec<_> = all.iter().map(|s| ends(&ed, *s)).collect();
    ed.selection = set(&b);
    drag(&mut ed, &mut sel, BOTTOM, v(0.0, -5.0), SHIFT);
    assert_eq!(ed.selection, set(&all));
    assert!(moved_by(&ed, &all, &was, v(0.0, -5.0)));
}

#[test]
fn dragging_a_side_picked_alone_stretches_it() {
    let (mut ed, mut sel, sides) = one_rect(true);
    double_click(&mut ed, &mut sel, BOTTOM, PLAIN);
    drag(&mut ed, &mut sel, BOTTOM, v(0.0, -5.0), PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert_eq!(ends(&ed, sides[0]).map(|p| p.y), [-5.0, -5.0]);
    assert_eq!(ends(&ed, sides[2]).map(|p| p.y), [20.0, 20.0]);
}

/// Tab to the one side, then a drag of it: not picked, picked with its whole chain, or picked
/// with another side.
#[test]
fn a_drag_after_tab_takes_the_one_side() {
    for before in [0, 1, 2, 4] {
        let (mut ed, mut sel, sides) = one_rect(true);
        ed.selection = set(&sides[..before]);
        ed.set_active((before == 1).then_some(sides[0]));
        hover(&mut ed, &mut sel, BOTTOM);
        assert_eq!(ed.preview_chain(), Some(0));
        drag(&mut ed, &mut sel, BOTTOM, v(0.0, -5.0), PLAIN);
        assert_eq!(
            (&ed.selection, ed.active()),
            (&set(&sides[..1]), Some(sides[0])),
            "{before} picked before"
        );
        assert_eq!(ends(&ed, sides[0]).map(|p| p.y), [-5.0, -5.0]);
        assert_eq!(ends(&ed, sides[2]).map(|p| p.y), [20.0, 20.0]);
        // For the one drag: the next, from another side, has the whole.
        ed.selection.clear();
        hover(&mut ed, &mut sel, v(0.0, 5.0));
        assert_eq!(lit(&ed), set(&sides));
    }
}

/// An unpicked fillet's arc is a side like any other; picked alone it is re-sized.
#[test]
fn a_fillets_arc_moves_the_shape_unless_it_is_picked_alone() {
    let filleted = || {
        let (mut ed, sel, sides) = one_rect(true);
        let corner = match ed.doc.get(sides[1]).unwrap().kind {
            EntityKind::Line { b, .. } => b,
            _ => panic!("a line"),
        };
        let arc = ed.fillet(corner, 6.0).unwrap();
        ed.selection.clear();
        // The arc's middle: 6 from its centre at (34, 14).
        let on = v(34.0, 14.0) + v(1.0, 1.0).normalize() * 6.0;
        (ed, sel, sides, arc, on)
    };
    let radius = |ed: &Editor, arc| match ed.doc.shape(arc) {
        Some(Shape::Arc { radius, .. }) => radius,
        other => panic!("an arc, not {other:?}"),
    };
    let (mut ed, mut sel, sides, arc, on) = filleted();
    assert!(!ed.drags_alone(arc));
    let was = sides.map(|s| ends(&ed, s));
    drag(&mut ed, &mut sel, on, v(3.0, 3.0), PLAIN);
    assert_eq!((ed.selection.len(), ed.active()), (5, Some(arc)));
    assert!(moved_by(&ed, &sides, &was, v(3.0, 3.0)));
    assert!((radius(&ed, arc) - 6.0).abs() < 1e-9);
    // Picked alone, or taken alone by Tab with the whole shape picked.
    for tab in [false, true] {
        let (mut ed, mut sel, sides, arc, on) = filleted();
        if tab {
            click(&mut ed, &mut sel, on, PLAIN);
            assert!(!ed.drags_alone(arc));
            hover(&mut ed, &mut sel, on);
            ed.preview_chain();
        } else {
            double_click(&mut ed, &mut sel, on, PLAIN);
        }
        assert!(ed.drags_alone(arc));
        let was = ends(&ed, sides[3]);
        drag(&mut ed, &mut sel, on, v(-3.0, -3.0), PLAIN);
        assert_eq!(ed.selection, set(&[arc]));
        assert!(radius(&ed, arc) > 7.0, "Tab: {tab}");
        assert_eq!(ends(&ed, sides[3]), was);
    }
}

/// An offset from before #247 (plain lines with a hidden family of distances): a drag of a side
/// not picked moves the lines whole, one picked alone changes the distance.
#[test]
fn a_side_of_an_old_offset_changes_it_only_when_picked_alone() {
    let made = || {
        let mut ed = editor(true);
        let base = polyline(&mut ed, &[v(0.0, 0.0), v(40.0, 0.0), v(40.0, 30.0)], false);
        let sides = polyline(
            &mut ed,
            &[v(0.0, -5.0), v(45.0, -5.0), v(45.0, 30.0)],
            false,
        );
        ed.doc.begin();
        for (k, (side, orig)) in sides.iter().zip(&base).enumerate() {
            let point = match ed.doc.get(*side).unwrap().kind {
                EntityKind::Line { a, .. } => a,
                _ => panic!("a line"),
            };
            let (a, b, line) = (*orig, *side, *orig);
            ed.doc
                .add_constraint(Constraint::Parallel { a, b })
                .unwrap();
            let d = ed
                .doc
                .add_constraint(Constraint::PointLineDistance {
                    point,
                    line,
                    value: 5.0,
                })
                .unwrap();
            let shown = drift_core::Shown {
                canvas: k == 0,
                sheets: k == 0,
            };
            ed.doc
                .set_shown(drift_core::AnnotationRef::Dimension(d), shown);
        }
        ed.commit("Old offset");
        assert!(ed.offset_side_of(sides[0]).is_some());
        (ed, SelectTool::default(), base, sides)
    };
    let gap = |ed: &Editor| {
        let (family, _) = ed.offset_side_of(ed.selection.first().copied().unwrap())?;
        ed.doc.constraint(family[0])?.value()
    };
    let at = v(10.0, -5.0);
    let (mut ed, mut sel, base, sides) = made();
    let was: Vec<_> = base.iter().chain(&sides).map(|b| ends(&ed, *b)).collect();
    drag(&mut ed, &mut sel, at, v(-4.0, -4.0), PLAIN);
    assert_eq!(ed.selection, set(&sides), "the chain is dragged");
    assert_eq!(gap(&ed), Some(5.0), "the distance is held");
    // (What it is offset from is free here, and comes along.)
    let all = [&base[..], &sides].concat();
    assert!(moved_by(&ed, &all, &was, v(-4.0, -4.0)));
    // Picked alone, or taken alone by Tab with the whole chain picked.
    for tab in [false, true] {
        let (mut ed, mut sel, base, sides) = made();
        let was: Vec<_> = base.iter().map(|b| ends(&ed, *b)).collect();
        if tab {
            click(&mut ed, &mut sel, at, PLAIN);
            assert_eq!(ed.selection, set(&sides));
            hover(&mut ed, &mut sel, at);
            ed.preview_chain();
        } else {
            double_click(&mut ed, &mut sel, at, PLAIN);
            assert_eq!(ed.selection, set(&sides[..1]));
        }
        drag(&mut ed, &mut sel, at, v(0.0, -4.0), PLAIN);
        assert_eq!(ed.selection, set(&sides[..1]));
        assert!(
            gap(&ed).is_some_and(|g| g > 5.5),
            "Tab: {tab}, {:?}",
            gap(&ed)
        );
        assert!(moved_by(&ed, &base, &was, DVec2::ZERO));
    }
}

// ---- Which curves are a chain. ----

#[test]
fn the_chain_stays_on_its_layer_in_its_figure_and_in_the_open_group() {
    // Two shapes drawn separately that share a corner.
    let (mut ed, mut sel, a) = one_rect(true);
    let corner = match ed.doc.get(a[1]).unwrap().kind {
        EntityKind::Line { b, .. } => b,
        _ => panic!("a line"),
    };
    ed.doc.begin();
    let p = [v(60.0, 20.0), v(60.0, 40.0)].map(|q| ed.doc.add_point(q));
    let b = [(corner, p[0]), (p[0], p[1]), (p[1], corner)]
        .map(|(from, to)| ed.doc.add_line(from, to).unwrap());
    ed.commit("Triangle");
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&a));
    click(&mut ed, &mut sel, v(45.0, 20.0), PLAIN);
    assert_eq!(ed.selection, set(&b));
    // One side on another layer: the other three.
    ed.doc.begin();
    let other = ed.doc.add_layer(Layer::new("Other"));
    let _ = ed.doc.set_entity_layer(a[2], other);
    ed.commit("Layer");
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&[a[0], a[1], a[3]]));
    // That one alone, joined to nothing on its layer.
    click(&mut ed, &mut sel, v(10.0, 20.0), PLAIN);
    assert_eq!(ed.selection, set(&[a[2]]));
    // Two sides in a group: closed, it is picked as a group, and with the chain that goes
    // on into it; open, its own.
    ed.doc.begin();
    ed.doc
        .set_entity_layer(a[2], ed.doc.get(a[0]).unwrap().layer)
        .unwrap();
    ed.commit("Back");
    ed.selection = set(&a[..2]);
    let g = ed.make_group().unwrap();
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&a[..2]), None));
    hover(&mut ed, &mut sel, v(10.0, 20.0));
    assert_eq!(lit(&ed), set(&a));
    click(&mut ed, &mut sel, v(10.0, 20.0), PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&a), Some(a[2])));
    double_click(&mut ed, &mut sel, BOTTOM, PLAIN);
    assert_eq!((ed.open_group, &ed.selection), (Some(g), &set(&a[..1])));
    click(&mut ed, &mut sel, RIGHT, PLAIN);
    assert_eq!(
        (&ed.selection, ed.active()),
        (&set(&a[..2]), Some(a[1])),
        "the open group's part of the chain"
    );
    double_click(&mut ed, &mut sel, RIGHT, PLAIN);
    assert_eq!((ed.open_group, &ed.selection), (Some(g), &set(&a[1..2])));
}

/// On plain curves a click's chain is the one Tab lights, whatever they are joined like.
#[test]
fn whole_chain_is_chain_of_on_plain_curves() {
    let mut rng = 0x9e37_79b9_u64;
    let mut next = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        usize::try_from(rng % n as u64).unwrap()
    };
    let mut chains = 0;
    for _ in 0..40 {
        let mut ed = editor(true);
        ed.doc.begin();
        let layers = [
            ed.doc.get(EntityId(0)).map(|e| e.layer),
            Some(ed.doc.add_layer(Layer::new("Other"))),
        ];
        let points: Vec<EntityId> = (0..12)
            .map(|_| {
                let at = v(next(100) as f64, next(100) as f64);
                ed.doc.add_point(at)
            })
            .collect();
        ed.commit("Points");
        let mut curves = Vec::new();
        // A few edits, each a shape or two of its own.
        for _ in 0..4 {
            ed.doc.begin();
            for _ in 0..3 {
                let (a, b, c) = (points[next(12)], points[next(12)], points[next(12)]);
                let made = if next(4) == 0 {
                    ed.doc.add_arc(c, a, b)
                } else {
                    ed.doc.add_line(a, b)
                };
                let Ok(id) = made else { continue };
                if let Some(layer) = layers[next(2)] {
                    let _ = ed.doc.set_entity_layer(id, layer);
                }
                curves.push(id);
            }
            ed.commit("Curves");
        }
        for id in curves {
            let whole = ed.whole_chain(id).map(|c| (*c).clone());
            let tab = ed.chain_of(id);
            chains += usize::from(whole.is_some());
            assert_eq!(whole, (tab.len() > 1).then_some(tab));
        }
        for p in points {
            assert!(ed.whole_chain(p).is_none());
        }
    }
    assert!(chains > 50, "{chains}");
}

#[test]
fn a_change_of_layer_or_group_finds_the_chain_again_and_a_move_does_not() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let before = ed.whole_chain(sides[0]).unwrap();
    // One set for all its curves, and through a drag's frames.
    assert!(std::rc::Rc::ptr_eq(
        &before,
        &ed.whole_chain(sides[2]).unwrap()
    ));
    sel.handle(Input::DragStart(Pointer::new(BOTTOM, TOL), PLAIN), &mut ed);
    sel.handle(Input::Drag(Pointer::new(v(12.0, 3.0), TOL)), &mut ed);
    ed.sync();
    assert!(std::rc::Rc::ptr_eq(
        &before,
        &ed.whole_chain(sides[0]).unwrap()
    ));
    sel.handle(
        Input::DragEnd(Pointer::new(v(12.0, 3.0), TOL), PLAIN),
        &mut ed,
    );
    // Resting lets it go.
    assert!(ed.rest());
    ed.wake();
    assert_eq!(*ed.whole_chain(sides[0]).unwrap(), set(&sides));
    // Locked: none of it can be picked.
    let layer = ed.doc.get(sides[0]).unwrap().layer;
    let mut locked = ed.doc.layer(layer).unwrap().clone();
    locked.locked = true;
    ed.doc.begin();
    ed.doc.set_layer(layer, locked);
    ed.commit("Lock");
    assert!(ed.whole_chain(sides[0]).is_none());
    assert!(ed.undo());
    assert_eq!(*ed.whole_chain(sides[0]).unwrap(), set(&sides));
    ed.selection = set(&sides[..2]);
    let g = ed.make_group().unwrap();
    assert!(ed.whole_chain(sides[0]).is_none(), "in a closed group");
    ed.open_group = Some(g);
    // (One outside it has none, which says nothing of those in it.)
    assert!(ed.whole_chain(sides[2]).is_none());
    assert_eq!(*ed.whole_chain(sides[0]).unwrap(), set(&sides[..2]));
    ed.open_group = None;
    assert!(ed.whole_chain(sides[0]).is_none());
    // A side deleted: the three left.
    ed.doc.begin();
    ed.doc.remove_group(g);
    ed.commit("Ungroup");
    ed.selection = set(&sides[..1]);
    ed.delete_selection();
    assert_eq!(*ed.whole_chain(sides[2]).unwrap(), set(&sides[1..]));
}

// ---- Fills. ----

#[test]
fn a_filled_shapes_edge_picks_its_outline_then_its_fill() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let fill = ed.add_fill_at(v(20.0, 10.0)).unwrap();
    ed.selection.clear();
    ed.selected_fills.clear();
    let at = v(10.0, 0.3);
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selection, set(&sides));
    assert!(ed.selected_fills.is_empty());
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!(ed.selected_fills, [fill].into());
    assert_eq!(ed.active(), None);
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&set(&sides), Some(sides[0])));
    assert!(ed.selected_fills.is_empty());
    // Inside it: the fill and the outline.
    click(&mut ed, &mut sel, v(20.0, 10.0), PLAIN);
    assert_eq!(ed.selected_fills, [fill].into());
    assert_eq!(ed.selection, set(&sides));
    assert_eq!(ed.active(), None);
}

/// What takes a shape's outline away, or down to one side, takes the fill it was picked with
/// too: a Delete would have it otherwise.
#[test]
fn no_fill_stays_picked_without_its_outline() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let fill = ed.add_fill_at(v(20.0, 10.0)).unwrap();
    let inside = v(20.0, 10.0);
    // The edge's own click before the double-click puts the fill first.
    for clicks in 0..3 {
        ed.pick_cycle.reset();
        for _ in 0..clicks {
            click(&mut ed, &mut sel, v(10.0, 0.3), PLAIN);
        }
        double_click(&mut ed, &mut sel, v(10.0, 0.3), PLAIN);
        assert_eq!(ed.selection, set(&sides[..1]), "after {clicks}");
        assert!(ed.selected_fills.is_empty(), "after {clicks}");
    }
    click(&mut ed, &mut sel, inside, PLAIN);
    assert_eq!(ed.selected_fills, [fill].into());
    double_click(&mut ed, &mut sel, v(10.0, -0.3), SHIFT);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert!(ed.selected_fills.is_empty());
    click(&mut ed, &mut sel, inside, PLAIN);
    click(&mut ed, &mut sel, v(10.0, -0.3), CTRL);
    assert!(ed.selection.is_empty() && ed.selected_fills.is_empty());
    // By Tab and a drag.
    click(&mut ed, &mut sel, inside, PLAIN);
    hover(&mut ed, &mut sel, v(10.0, -0.3));
    ed.preview_chain();
    drag(&mut ed, &mut sel, v(10.0, -0.3), v(0.0, -4.0), PLAIN);
    assert_eq!(ed.selection, set(&sides[..1]));
    assert!(ed.selected_fills.is_empty());
}

/// A chain that goes on into a closed group whose shape is filled: let go to the one curve, the
/// group's fill goes too.
#[test]
fn a_groups_fill_goes_with_the_chain() {
    let mut ed = editor(true);
    let sides = rect(&mut ed, DVec2::ZERO, 40.0, 20.0);
    let fill = ed.add_fill_at(v(20.0, 10.0)).unwrap();
    // A line on from a corner, in the rectangle's figure.
    let corner = match ed.doc.get(sides[1]).unwrap().kind {
        EntityKind::Line { a, .. } => a,
        _ => panic!("a line"),
    };
    ed.doc.begin();
    let p = ed.doc.add_point(v(80.0, 0.0));
    let tail = ed.doc.add_line(corner, p).unwrap();
    ed.doc.commit("Tail");
    ed.doc.begin();
    ed.doc.set_figure(tail, ed.doc.figure_of(sides[0]));
    ed.commit("One figure");
    ed.selection = set(&sides);
    ed.make_group().unwrap();
    ed.selection.clear();
    ed.selected_fills.clear();
    let mut sel = SelectTool::default();
    let at = v(50.0, 0.0);
    let mut all = set(&sides);
    all.insert(tail);
    click(&mut ed, &mut sel, at, PLAIN);
    assert_eq!((&ed.selection, ed.active()), (&all, Some(tail)));
    assert_eq!(ed.selected_fills, [fill].into());
    for mods in [PLAIN, SHIFT] {
        double_click(&mut ed, &mut sel, at, mods);
        assert_eq!(ed.selection, set(&[tail]));
        assert!(ed.selected_fills.is_empty());
    }
    ed.selection.clear();
    assert!(ed.pick_chain_at(tail));
    assert_eq!(ed.selected_fills, [fill].into());
}

// ---- What picks its own way, with it on as with it off. ----

/// Everything a pick can hold.
fn all_picks(ed: &Editor) -> String {
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        ed.selection,
        ed.active(),
        ed.selected_midpoints,
        ed.selected_fills,
        ed.selected_instances,
        ed.selected_texts,
        ed.open_group,
        ed.open_array(),
        ed.picked_segs(),
    )
}

/// Hover, click (three times on the spot), Shift, Ctrl, double-click, Tab and a click, and a
/// drag at each of `at`, in the drawing `make` makes: the same picks and the same drawing
/// after each with whole chains on as off.
fn same_either_way(make: impl Fn(&mut Editor), at: &[DVec2]) {
    let run = |chains: bool| {
        let mut out = Vec::new();
        for &p in at {
            for gesture in 0..7 {
                let mut ed = editor(chains);
                make(&mut ed);
                clear_picks(&mut ed);
                let mut sel = SelectTool::default();
                let (mut said, sel) = (Vec::new(), &mut sel);
                hover(&mut ed, sel, p);
                assert!(ed.lit_chain().is_none(), "{p}: nothing lit");
                match gesture {
                    0 => {
                        for _ in 0..3 {
                            click(&mut ed, sel, p, PLAIN);
                            said.push(all_picks(&ed));
                        }
                    }
                    1 => {
                        for mods in [SHIFT, CTRL, CTRL] {
                            click(&mut ed, sel, p, mods);
                            said.push(all_picks(&ed));
                        }
                    }
                    2 => double_click(&mut ed, sel, p, PLAIN),
                    3 => double_click(&mut ed, sel, p, SHIFT),
                    4 => {
                        said.push(format!("{:?}", ed.preview_chain()));
                        click(&mut ed, sel, p, PLAIN);
                    }
                    5 => drag(&mut ed, sel, p, v(3.0, 4.0), PLAIN),
                    _ => {
                        click(&mut ed, sel, p, PLAIN);
                        drag(&mut ed, sel, p, v(3.0, 4.0), PLAIN);
                    }
                }
                said.push(all_picks(&ed));
                let shapes: Vec<String> = ed
                    .doc
                    .iter()
                    .map(|(id, _)| format!("{id:?} {:?}", ed.doc.shape(id)))
                    .collect();
                said.push(shapes.join("\n"));
                out.push((p, gesture, said));
            }
        }
        out
    };
    for (on, off) in run(true).into_iter().zip(run(false)) {
        assert_eq!(on, off, "at {}, gesture {}", on.0, on.1);
    }
}

fn clear_picks(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_fills.clear();
    ed.selected_instances.clear();
    ed.selected_texts.clear();
    ed.selected_midpoints.clear();
    ed.set_active(None);
}

#[test]
fn a_closed_group_picks_as_before() {
    same_either_way(
        |ed| {
            ed.selection = set(&rect(ed, DVec2::ZERO, 40.0, 20.0));
            ed.make_group().unwrap();
        },
        &[BOTTOM, v(20.0, 0.0), v(0.0, 0.0)],
    );
}

#[test]
fn an_offset_picks_as_before() {
    same_either_way(
        |ed| {
            let sides = rect(ed, DVec2::ZERO, 40.0, 20.0);
            ed.offset(sides[0], 5.0, v(20.0, -5.0)).unwrap();
        },
        &[v(10.0, -5.0), v(45.0, 5.0)],
    );
}

#[test]
fn an_arrays_copy_picks_as_before() {
    let array = |ed: &mut Editor| {
        let sides = rect(ed, DVec2::ZERO, 40.0, 20.0);
        crate::arrays_tests::array(ed, &sides, crate::arrays_tests::row(3.0, 100.0));
        sides
    };
    same_either_way(
        |ed| {
            array(ed);
        },
        &[v(110.0, 0.0), v(240.0, 5.0)],
    );
    // Its source's curves are a chain like any others.
    let mut ed = editor(true);
    let sides = array(&mut ed);
    clear_picks(&mut ed);
    click(&mut ed, &mut SelectTool::default(), BOTTOM, PLAIN);
    assert_eq!(ed.selection, set(&sides));
}

#[test]
fn a_wall_picks_as_before() {
    let wall = |ed: &mut Editor| {
        ed.prefs.auto_relations = false;
        ed.prefs.wall_thickness = 4.0;
        let mut tool = ToolKind::Wall.create();
        for at in [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 50.0)] {
            tool.handle(Input::Hover(Pointer::new(at, TOL)), ed);
            tool.handle(Input::Click(Pointer::new(at, TOL), PLAIN), ed);
        }
        tool.handle(Input::Finish, ed);
        assert_eq!(ed.doc.walls().count(), 1);
    };
    // A face, inside the wall, and (shown) its centreline.
    same_either_way(wall, &[v(10.0, 2.0), v(10.0, 1.0), v(62.0, 20.0)]);
    same_either_way(
        |ed| {
            wall(ed);
            ed.show_centrelines = true;
        },
        &[v(10.0, 0.0), v(60.0, 20.0)],
    );
    // Tab then a click, and a double-click, still pick the whole wall.
    let mut ed = editor(true);
    wall(&mut ed);
    clear_picks(&mut ed);
    let mut sel = SelectTool::default();
    click(&mut ed, &mut sel, v(10.0, 2.0), PLAIN);
    assert_eq!(ed.selection.len(), 1);
    hover(&mut ed, &mut sel, v(10.0, 2.0));
    assert!(ed.preview_chain().is_some_and(|n| n > 1));
    click(&mut ed, &mut sel, v(10.0, 2.0), PLAIN);
    assert_eq!(ed.selection.len(), 2);
    click(&mut ed, &mut sel, v(80.0, 80.0), PLAIN);
    double_click(&mut ed, &mut sel, v(10.0, 2.0), PLAIN);
    assert_eq!(ed.selection.len(), 2);
}

#[test]
fn a_block_copy_a_text_and_a_lone_curve_pick_as_before() {
    same_either_way(
        |ed| {
            ed.selection = set(&rect(ed, DVec2::ZERO, 40.0, 20.0));
            ed.make_block("Desk").unwrap();
            ed.doc.begin();
            ed.doc.add_text(drift_core::SketchText::new(
                "Words here",
                v(100.0, 0.0),
                5.0,
            ));
            let c = ed.doc.add_point(v(0.0, 100.0));
            ed.doc.add_circle(c, 10.0).unwrap();
            ed.commit("Text and circle");
            polyline(ed, &[v(60.0, 60.0), v(100.0, 60.0)], false);
        },
        &[
            BOTTOM,
            v(103.0, 2.0),
            v(10.0, 100.0),
            v(70.0, 60.0),
            v(80.0, 60.0),
        ],
    );
}

/// A box, Select All and Select Layer take what they always did, none of it active.
#[test]
fn boxes_and_select_all_do_not_widen_to_chains() {
    let (mut ed, mut sel, sides) = one_rect(true);
    click(&mut ed, &mut sel, BOTTOM, PLAIN);
    // A window round the bottom side alone.
    drag(&mut ed, &mut sel, v(-5.0, -5.0), v(50.0, 10.0), PLAIN);
    assert_eq!(ed.selection.iter().filter(|c| sides.contains(c)).count(), 1);
    assert_eq!(ed.active(), None);
    ed.prefs.pick_filter = PickFilter::only(PickKind::Edges);
    // A crossing one over the right side.
    drag(&mut ed, &mut sel, v(45.0, 12.0), v(-10.0, -4.0), PLAIN);
    assert_eq!(ed.selection, set(&sides[1..2]));
    // Ctrl's box takes that one away.
    drag(&mut ed, &mut sel, v(45.0, 12.0), v(-10.0, -4.0), CTRL);
    assert!(ed.selection.is_empty());
    let lone = polyline(&mut ed, &[v(0.0, 50.0), v(40.0, 50.0)], false)[0];
    ed.select_all();
    assert_eq!(ed.selection, set(&[&sides[..], &[lone]].concat()));
    assert_eq!(ed.active(), None);
}

#[test]
fn a_filter_without_edges_picks_no_chain() {
    let (mut ed, mut sel, sides) = one_rect(true);
    ed.prefs.pick_filter = PickFilter::only(PickKind::Points);
    hover(&mut ed, &mut sel, BOTTOM);
    assert!(ed.hovered.is_none() && ed.lit_chain().is_none());
    ed.prefs.pick_filter = PickFilter::only(PickKind::Edges);
    click(&mut ed, &mut sel, v(20.0, 0.0), PLAIN);
    assert_eq!(ed.selection, set(&sides), "with no middles to pick");
}

/// A click on the spot of one that picked a dimension goes past it, to the chain.
#[test]
fn the_click_past_a_dimension_picks_the_chain() {
    let (mut ed, mut sel, sides) = one_rect(true);
    let p = Pointer::new(BOTTOM, TOL);
    assert!(!click_past_annotation(&mut ed, &p), "the dimension first");
    ed.pick_cycle.end_frame(true);
    hover(&mut ed, &mut sel, BOTTOM);
    assert_eq!(lit(&ed), set(&sides), "what the next click picks");
    assert!(click_past_annotation(&mut ed, &p));
    sel.handle(Input::Click(p, PLAIN), &mut ed);
    assert_eq!((&ed.selection, ed.active()), (&set(&sides), Some(sides[0])));
}

/// The Select tool's hint says what Tab does.
#[test]
fn the_hint_says_what_tab_takes() {
    let (mut ed, mut sel, _) = one_rect(true);
    for (chains, lasso, tab) in [
        (false, false, "Tab: chain"),
        (true, false, "Tab: one curve"),
        (false, true, "Tab: chain"),
        (true, true, "Tab: one curve"),
    ] {
        ed.prefs.pick_chains = chains;
        ed.prefs.select_lasso = lasso;
        hover(&mut ed, &mut sel, BOTTOM);
        assert!(sel.hint().ends_with(tab), "{}", sel.hint());
        assert_eq!(sel.hint().starts_with("Lasso"), lasso);
    }
}

// ---- Imported plans. ----

/// A plan read from a DXF of `LINE`s on one layer, and the lengths of its curves' chains, most
/// first.
fn imported(lines: &[(DVec2, DVec2)]) -> Vec<usize> {
    let mut text = String::from("0\nSECTION\n2\nENTITIES\n");
    for (a, b) in lines {
        text += &format!(
            "0\nLINE\n8\nWALLS\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.x, a.y, b.x, b.y
        );
    }
    text += "0\nENDSEC\n0\nEOF\n";
    let import = drift_io::dxf::read(&text, 1.0).expect("read");
    let mut ed = editor(true);
    ed.doc.begin();
    drift_io::dxf::add_to_document(&mut ed.doc, &import);
    ed.commit_import("Import");
    let mut left: Ids = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(left.len(), lines.len());
    let mut chains = Vec::new();
    while let Some(id) = left.first().copied() {
        let chain = ed.whole_chain(id).map_or([id].into(), |c| (*c).clone());
        left.retain(|c| !chain.contains(c));
        chains.push(chain.len());
    }
    chains.sort_unstable_by(|a, b| b.cmp(a));
    chains
}

/// Lines of an imported file that end at the same place share that point and come in as one
/// figure, so a plan whose walls are broken where they meet is one chain, on each layer;
/// one whose walls run on past where others end on them is not.
#[test]
fn an_imported_plans_lines_chain_where_their_ends_meet() {
    const N: usize = 4;
    let at = |x: usize, y: usize| v(x as f64 * 3000.0, y as f64 * 3000.0);
    // 16 rooms: 5 walls each way, broken at each corner.
    let mut broken = Vec::new();
    for i in 0..=N {
        for k in 0..N {
            broken.push((at(k, i), at(k + 1, i)));
            broken.push((at(i, k), at(i, k + 1)));
        }
    }
    assert_eq!(imported(&broken), [2 * N * (N + 1)], "all of it");
    // The outline, and walls across it that end on it.
    let mut through = vec![
        (at(0, 0), at(N, 0)),
        (at(N, 0), at(N, N)),
        (at(N, N), at(0, N)),
        (at(0, N), at(0, 0)),
    ];
    for i in 1..N {
        through.push((at(i, 0), at(i, N)));
        through.push((at(0, i), at(N, i)));
    }
    assert_eq!(imported(&through), [4, 1, 1, 1, 1, 1, 1]);
}
