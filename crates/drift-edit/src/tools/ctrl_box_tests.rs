//! A selection box with Ctrl toggles what's in it (#614); with Shift it adds, and a plain one
//! replaces.

use super::*;
use drift_core::{
    FillId, InstanceId, LayerId, LineKind, Offset, Opening, Path, Side, SketchText, TextId, Wall,
};

use crate::build::BuildObject;
use crate::editor::{PickFilter, PickKind};
use crate::picks::BoxMode;

const TOL: f64 = 0.5;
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

thread_local! {
    /// Whether [`boxed`] draws its box as a lasso round the same corners (the lasso tests
    /// run every box here so, to show a lasso picks as a box does).
    pub(super) static AS_LASSO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn boxed(ed: &mut Editor, from: DVec2, to: DVec2, m: Modifiers) {
    ed.out.box_pick = None;
    let mut sel = SelectTool::default();
    if AS_LASSO.get() {
        // Along the sides, first sideways: a window going right, crossing going left.
        let corners = [v(to.x, from.y), to, v(from.x, to.y)];
        let start = Pointer::new(from, TOL);
        sel.handle(Input::Hover(start), ed);
        let alt = Modifiers { alt: true, ..m };
        sel.handle(Input::DragStart(start, alt), ed);
        for c in corners {
            sel.handle(Input::Drag(Pointer::new(c, TOL)), ed);
        }
        sel.handle(Input::DragEnd(Pointer::new(corners[2], TOL), m), ed);
        let pick = ed.out.box_pick.as_ref().expect("a lasso");
        assert!(pick.lasso.is_some());
        assert_eq!(pick.crossing, to.x < from.x);
        return;
    }
    let (from, to) = (Pointer::new(from, TOL), Pointer::new(to, TOL));
    sel.handle(Input::Hover(from), ed);
    sel.handle(Input::DragStart(from, m), ed);
    sel.handle(Input::Drag(to), ed);
    sel.handle(Input::DragEnd(to, m), ed);
    assert!(ed.out.box_pick.is_some(), "a box");
}

/// A window (left to right) or crossing box (right to left) between two corners.
fn sweep(ed: &mut Editor, min: DVec2, max: DVec2, crossing: bool, m: Modifiers) {
    let (from, to) = if crossing { (max, min) } else { (min, max) };
    boxed(ed, from, to, m);
}

fn click(ed: &mut Editor, at: DVec2, m: Modifiers) {
    let mut sel = SelectTool::default();
    let p = Pointer::new(at, TOL);
    sel.handle(Input::Hover(p), ed);
    sel.handle(Input::Click(p, m), ed);
}

/// Level lines 20 long, at y = 0, 10, 20 and 30.
fn four_lines() -> (Editor, [EntityId; 4]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let lines = [0.0, 10.0, 20.0, 30.0].map(|y| {
        let a = ed.doc.add_point(v(0.0, y));
        let b = ed.doc.add_point(v(20.0, y));
        ed.doc.add_line(a, b).unwrap()
    });
    ed.commit("Lines");
    (ed, lines)
}

#[test]
pub(super) fn a_ctrl_box_swaps_curves_and_leaves_the_rest() {
    for crossing in [false, true] {
        let (mut ed, [a, b, c, d]) = four_lines();
        ed.selection = [a, b].into();
        // Over b (picked) and c (not): a, outside it, stays picked, and d unpicked.
        let (min, max) = (v(-2.0, 5.0), v(25.0, 25.0));
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [a, c].into(), "crossing {crossing}");
        assert_eq!(
            ed.out.box_pick.take().unwrap().mode,
            BoxMode::Toggle,
            "for the app"
        );
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [a, b].into(), "and back");
        // Shift only adds; a plain box replaces.
        sweep(&mut ed, min, max, crossing, SHIFT);
        assert_eq!(ed.selection, [a, b, c].into());
        assert_eq!(ed.out.box_pick.take().unwrap().mode, BoxMode::Add);
        ed.selection.insert(d);
        sweep(&mut ed, min, max, crossing, PLAIN);
        assert_eq!(ed.selection, [b, c].into());
        assert_eq!(ed.out.box_pick.take().unwrap().mode, BoxMode::Replace);
        // Shift and Ctrl: as Ctrl, as for a click.
        let both = Modifiers {
            shift: true,
            ..CTRL
        };
        sweep(&mut ed, min, max, crossing, both);
        assert!(ed.selection.is_empty());
        // Over nothing: nothing changes.
        ed.selection = [a, b].into();
        sweep(&mut ed, v(50.0, 50.0), v(60.0, 60.0), crossing, CTRL);
        assert_eq!(ed.selection, [a, b].into());
    }
}

/// Filled rectangles 10 wide at x = 0 and 20 (path shapes), as drawn.
fn two_shapes() -> (Editor, [(Vec<EntityId>, FillId); 2]) {
    let mut ed = Editor::default();
    let shapes = [0.0, 20.0].map(|x| {
        ed.doc.begin();
        let ps = [(x, 0.0), (x + 10.0, 0.0), (x + 10.0, 10.0), (x, 10.0)]
            .map(|(x, y)| ed.doc.add_point(v(x, y)));
        let curves: Vec<EntityId> = (0..4)
            .map(|k| ed.doc.add_line(ps[k], ps[(k + 1) % 4]).unwrap())
            .collect();
        let path = ed
            .doc
            .add_path(Path {
                curves: curves.clone(),
                closed: true,
            })
            .unwrap();
        let mut fill =
            drift_core::Fill::new(curves.clone(), v(x + 5.0, 5.0), drift_core::FillKind::Solid);
        fill.path = Some(path);
        let fill = ed.doc.add_fill(fill);
        ed.commit("Shape");
        assert_eq!(ed.shape_outline(fill), Some(curves.clone()));
        (curves, fill)
    });
    (ed, shapes)
}

fn set(ids: &[&[EntityId]]) -> BTreeSet<EntityId> {
    ids.iter().flat_map(|s| s.iter().copied()).collect()
}

#[test]
pub(super) fn a_ctrl_box_takes_a_fill_with_its_outline() {
    for crossing in [false, true] {
        let (mut ed, [(one, f), (two, g)]) = two_shapes();
        let all = (v(-5.0, -5.0), v(35.0, 15.0));
        click(&mut ed, v(5.0, 5.0), PLAIN);
        assert_eq!(ed.selected_fills, [f].into());
        assert_eq!(ed.selection, set(&[&one]));
        sweep(&mut ed, all.0, all.1, crossing, CTRL);
        assert_eq!(ed.selected_fills, [g].into(), "crossing {crossing}");
        assert_eq!(ed.selection, set(&[&two]));
        sweep(&mut ed, all.0, all.1, crossing, CTRL);
        assert_eq!(ed.selected_fills, [f].into());
        assert_eq!(ed.selection, set(&[&one]));
        // Shift adds; a plain box replaces.
        sweep(&mut ed, v(15.0, -5.0), all.1, crossing, SHIFT);
        assert_eq!(ed.selected_fills, [f, g].into());
        sweep(&mut ed, v(15.0, -5.0), all.1, crossing, PLAIN);
        assert_eq!(ed.selected_fills, [g].into());
        assert_eq!(ed.selection, set(&[&two]));
    }
    // A crossing box over one side takes the whole shape, as a click in it.
    let (mut ed, [(one, f), _]) = two_shapes();
    let side = (v(8.0, 2.0), v(15.0, 8.0));
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert_eq!(
        (ed.selected_fills.clone(), ed.selection.clone()),
        ([f].into(), set(&[&one]))
    );
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert!(ed.selected_fills.is_empty() && ed.selection.is_empty());
    // Picked by its fill alone, or its outline alone, it is let go whole.
    ed.pick_fill_alone(f);
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert!(ed.selected_fills.is_empty() && ed.selection.is_empty());
    ed.selection = set(&[&one]);
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert!(ed.selected_fills.is_empty() && ed.selection.is_empty());
    // Only an edge of it picked: picked whole.
    ed.selection = set(&[&one[..1]]);
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert_eq!(ed.selected_fills, [f].into());
    assert_eq!(ed.selection, set(&[&one]));
    // With edges filtered out, fills alone.
    ed.prefs.pick_filter = PickFilter::only(PickKind::Fills);
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert!(ed.selected_fills.is_empty());
    assert_eq!(ed.selection, set(&[&one]));
    sweep(&mut ed, side.0, side.1, true, CTRL);
    assert_eq!(ed.selected_fills, [f].into());
}

#[test]
pub(super) fn a_grouped_shape_goes_with_its_group() {
    let (mut ed, [(one, f), (two, g)]) = two_shapes();
    ed.selection = set(&[&one, &two]);
    ed.make_group().expect("grouped");
    ed.selection.clear();
    ed.selected_fills.clear();
    // Over parts of both: the group and its fills, once each way.
    let (min, max) = (v(8.0, -3.0), v(35.0, 5.0));
    // (With edges filtered out too: a group is picked by the Blocks kind.)
    let blocks = PickFilter::only(PickKind::Fills).with(PickKind::Blocks, true);
    for filter in [PickFilter::ALL, blocks] {
        ed.prefs.pick_filter = filter;
        sweep(&mut ed, min, max, true, CTRL);
        assert_eq!(ed.selection, set(&[&one, &two]));
        assert_eq!(ed.selected_fills, [f, g].into());
        sweep(&mut ed, min, max, true, CTRL);
        assert!(ed.selection.is_empty() && ed.selected_fills.is_empty());
    }
}

#[test]
pub(super) fn a_group_goes_whole_and_once() {
    for crossing in [false, true] {
        let (mut ed, [a, b, c, d]) = four_lines();
        ed.selection = [a, b, c].into();
        let g = ed.make_group().expect("grouped");
        ed.selection = [d].into();
        // Over two of its three lines: picked whole, and let go whole.
        let (min, max) = (v(-2.0, 5.0), v(25.0, 25.0));
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [a, b, c, d].into());
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [d].into());
        // Shift adds it whole, and a plain box has it alone.
        sweep(&mut ed, min, max, crossing, SHIFT);
        assert_eq!(ed.selection, [a, b, c, d].into());
        sweep(&mut ed, min, max, crossing, PLAIN);
        assert_eq!(ed.selection, [a, b, c].into());
        // Partly picked: picked whole. Open for editing: each line its own.
        ed.selection = [b].into();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [a, b, c].into());
        ed.open_group = Some(g);
        ed.selection = [b].into();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, [c].into());
    }
}

fn centreline(
    doc: &mut drift_core::Document,
    points: &[(f64, f64)],
) -> (drift_core::WallId, Vec<EntityId>) {
    let ps: Vec<EntityId> = points
        .iter()
        .map(|(x, y)| doc.add_point(v(*x, *y)))
        .collect();
    let curves: Vec<EntityId> = ps
        .windows(2)
        .map(|w| {
            let l = doc.add_line(w[0], w[1]).unwrap();
            doc.set_style(l, LineKind::Construction);
            l
        })
        .collect();
    let path = Path {
        curves: curves.clone(),
        closed: false,
    };
    let path = doc.add_path(path).unwrap();
    let wall = doc
        .add_wall(Wall::new(path, 200.0, LayerId::DEFAULT))
        .unwrap();
    (wall, curves)
}

#[test]
pub(super) fn a_wall_an_opening_and_an_offset_go_whole_and_once() {
    for crossing in [false, true] {
        let mut doc = drift_core::Document::new();
        // An L-shaped wall with a door in its first run, a wall apart, and an offset.
        let (wall, _) = centreline(&mut doc, &[(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)]);
        let (apart, _) = centreline(&mut doc, &[(0.0, 9000.0), (4000.0, 9000.0)]);
        let mut o = Opening::new(wall, 0, 2000.0);
        o.leaf = 900.0;
        let door = doc.add_opening(o).unwrap();
        let ps = [(10e3, 0.0), (11e3, 0.0), (11e3, 1e3), (10e3, 1e3)]
            .map(|(x, y)| doc.add_point(v(x, y)));
        let source: Vec<EntityId> = (0..4)
            .map(|k| doc.add_line(ps[k], ps[(k + 1) % 4]).unwrap())
            .collect();
        let offset = doc
            .add_offset(Offset::new(source.clone(), Side::Right, 100.0))
            .unwrap();
        let mut ed = Editor::new(doc);
        ed.doc.begin();
        ed.commit("Setup");
        ed.sync();
        let walled = ed.build_picks(BuildObject::Wall(wall));
        let apart = ed.build_picks(BuildObject::Wall(apart));
        let opening = ed.build_picks(BuildObject::Opening(door));
        assert_eq!((walled.len(), apart.len()), (2, 1));
        assert!(opening.len() > 1);
        let pieces: BTreeSet<EntityId> = ed.offset_curves(offset).into_iter().collect();
        assert_eq!(pieces.len(), 4);
        let lit = |sets: &[&BTreeSet<EntityId>]| -> BTreeSet<EntityId> {
            sets.iter().flat_map(|s| s.iter().copied()).collect()
        };
        // Round the L (both faces, the corner, its ends and the door): once each, whole; the
        // wall apart stays picked.
        let (min, max) = (v(-500.0, -2000.0), v(4500.0, 3500.0));
        ed.selection = apart.clone();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, lit(&[&apart, &walled, &opening]));
        // (Picked, its centreline shows and is in the box too.)
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, apart);
        // The wall picked, its door not: swapped.
        ed.selection = walled.clone();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, opening);
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, walled);
        // One of its segments picked: the wall, whole.
        ed.selection = walled.iter().take(1).copied().collect();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, lit(&[&walled, &opening]));
        // A picked wall in part of a box, its centreline's part included.
        // Its active segment goes with it.
        ed.selection = walled.clone();
        ed.set_active(walled.first().copied());
        sweep(&mut ed, v(3500.0, 1000.0), v(4500.0, 3500.0), true, CTRL);
        assert!(ed.selection.is_empty());
        sweep(&mut ed, v(3500.0, 1000.0), v(4500.0, 3500.0), true, CTRL);
        assert_eq!((ed.selection.clone(), ed.active()), (walled.clone(), None));
        // Shift adds it whole, and a plain box has it alone.
        ed.selection = apart.clone();
        sweep(&mut ed, min, max, crossing, SHIFT);
        assert_eq!(ed.selection, lit(&[&apart, &walled, &opening]));
        sweep(&mut ed, min, max, crossing, PLAIN);
        assert_eq!(ed.selection, lit(&[&walled, &opening]));
        // The offset and its source.
        let (min, max) = (v(9.5e3, -500.0), v(11.5e3, 1.5e3));
        ed.selection = pieces.clone();
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, source.iter().copied().collect());
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selection, pieces);
        // Shift only adds.
        sweep(&mut ed, min, max, crossing, SHIFT);
        assert!(pieces.iter().all(|p| ed.selection.contains(p)));
        // A crossing box over two of its pieces (its corner): all four.
        ed.selection.clear();
        for picked in [4, 0] {
            boxed(&mut ed, v(11.3e3, 1.3e3), v(10.85e3, 0.85e3), CTRL);
            let on = pieces.iter().filter(|p| ed.selection.contains(p)).count();
            assert_eq!(on, picked);
        }
    }
}

#[test]
pub(super) fn a_ctrl_box_toggles_texts_and_copies_of_blocks() {
    for crossing in [false, true] {
        let (mut ed, [a, ..]) = four_lines();
        ed.doc.begin();
        let text =
            |ed: &mut Editor, at| -> TextId { ed.doc.add_text(SketchText::new("Hall", at, 3.0)) };
        let (near, far) = (text(&mut ed, v(0.0, 100.0)), text(&mut ed, v(0.0, 150.0)));
        ed.commit("Texts");
        ed.selection = [a].into();
        let first: InstanceId = ed.make_block("Box").unwrap();
        ed.doc.begin();
        let copy = {
            let mut c = *ed.doc.instance(first).unwrap();
            c.at += v(100.0, 100.0);
            ed.doc.add_instance(c).unwrap()
        };
        ed.commit("Copy");
        ed.selection.clear();
        ed.selected_instances = [first, copy].into();
        ed.selected_texts = [near].into();
        // Round the texts and the second copy: the first, outside, stays.
        let (min, max) = (v(-10.0, 80.0), v(200.0, 200.0));
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selected_texts, [far].into());
        assert_eq!(ed.selected_instances, [first].into());
        sweep(&mut ed, min, max, crossing, CTRL);
        assert_eq!(ed.selected_texts, [near].into());
        assert_eq!(ed.selected_instances, [first, copy].into());
        // Shift only adds; a plain box replaces.
        ed.selected_instances = [first].into();
        sweep(&mut ed, min, max, crossing, SHIFT);
        assert_eq!(ed.selected_texts, [near, far].into());
        assert_eq!(ed.selected_instances, [first, copy].into());
        sweep(&mut ed, min, max, crossing, PLAIN);
        assert_eq!(ed.selected_texts, [near, far].into());
        assert_eq!(ed.selected_instances, [copy].into());
    }
}

/// Put `ids` on a new layer, hidden or locked.
fn onto_layer(ed: &mut Editor, ids: &[EntityId], hidden: bool) {
    let layer = ed.add_layer("Other");
    ed.doc.begin();
    for id in ids {
        ed.doc.set_entity_layer(*id, layer).unwrap();
    }
    let mut l = ed.doc.layer(layer).unwrap().clone();
    l.visible = !hidden;
    l.locked = !hidden;
    ed.doc.set_layer(layer, l);
    ed.commit("Layer");
    ed.sync();
}

const ROUND_ONE: (DVec2, DVec2) = (DVec2::new(-5.0, -5.0), DVec2::new(15.0, 15.0));

#[test]
pub(super) fn an_area_goes_with_its_outline() {
    let (mut ed, [(one, f), _]) = two_shapes();
    ed.doc.begin();
    ed.doc.remove_fill(f);
    ed.commit("No fill");
    ed.prefs.pick_any_area = true;
    click(&mut ed, v(5.0, 5.0), PLAIN);
    assert!(ed.region().is_some());
    assert_eq!(ed.selection, set(&[&one]));
    // A box elsewhere leaves it; one round it lets it go.
    sweep(&mut ed, v(50.0, 0.0), v(60.0, 10.0), false, CTRL);
    assert!(ed.region().is_some());
    sweep(&mut ed, ROUND_ONE.0, ROUND_ONE.1, false, CTRL);
    assert!(ed.selection.is_empty());
    assert!(ed.region().is_none());
}

#[test]
pub(super) fn a_group_with_a_point_that_cant_stay_picked_is_let_go() {
    let (mut ed, [a, ..]) = four_lines();
    ed.doc.begin();
    let lone = ed.doc.add_point(v(5.0, 5.0));
    ed.commit("Point");
    ed.selection = [a, lone].into();
    ed.make_group().expect("grouped");
    ed.doc.begin();
    let end = ed.doc.add_point(v(5.0, -50.0));
    let hidden = ed.doc.add_line(lone, end).unwrap();
    ed.commit("Line");
    onto_layer(&mut ed, &[hidden], true);
    let (min, max) = (v(-2.0, -2.0), v(25.0, 2.0));
    ed.selection.clear();
    for picked in [true, false, true, false] {
        sweep(&mut ed, min, max, false, CTRL);
        ed.sync();
        assert_eq!(ed.selection.contains(&a), picked);
        assert!(!ed.selection.contains(&lone), "it can't stay picked");
    }
}

#[test]
pub(super) fn a_shape_with_a_locked_side_is_let_go() {
    let (mut ed, [(one, f), _]) = two_shapes();
    onto_layer(&mut ed, &one[..1], false);
    ed.selection = set(&[&one[1..]]);
    ed.selected_fills.clear();
    sweep(&mut ed, ROUND_ONE.0, ROUND_ONE.1, true, CTRL);
    assert!(ed.selection.is_empty() && ed.selected_fills.is_empty());
    sweep(&mut ed, ROUND_ONE.0, ROUND_ONE.1, true, CTRL);
    assert_eq!(ed.selected_fills, [f].into());
    assert_eq!(ed.selection, set(&[&one[1..]]));
}

#[test]
pub(super) fn a_shape_partly_in_a_group_leaves_the_rest_of_the_group() {
    let (mut ed, [(one, f), (two, _)]) = two_shapes();
    // Its left side, with a side of the other shape.
    ed.selection = [one[3], two[1]].into();
    ed.make_group().expect("grouped");
    ed.selection = set(&[&one, &two[1..2]]);
    ed.selected_fills = [f].into();
    // Over its right side alone.
    sweep(&mut ed, v(8.0, 2.0), v(15.0, 8.0), true, CTRL);
    assert!(ed.selected_fills.is_empty());
    assert_eq!(ed.selection, [two[1]].into());
}

#[test]
pub(super) fn a_grouped_fill_with_a_locked_outline_toggles_alone() {
    let (mut ed, [(one, f), _]) = two_shapes();
    ed.selection = set(&[&one]);
    ed.make_group().expect("grouped");
    onto_layer(&mut ed, &one, false);
    ed.selection.clear();
    ed.selected_fills.clear();
    for picked in [true, false, true] {
        sweep(&mut ed, ROUND_ONE.0, ROUND_ONE.1, true, CTRL);
        assert_eq!(ed.selected_fills.contains(&f), picked);
        assert!(ed.selection.is_empty());
    }
}

#[test]
pub(super) fn another_groups_fill_stays_as_it_was() {
    let (mut ed, [(one, f), (two, g)]) = two_shapes();
    ed.selection = set(&[&one]);
    ed.make_group().expect("grouped");
    // Its fill alone, and (the group picked) its fill let go.
    for outline in [false, true] {
        ed.selection = if outline { set(&[&one]) } else { set(&[]) };
        ed.selected_fills = if outline { [].into() } else { [f].into() };
        let was = (ed.selection.clone(), ed.selected_fills.clone());
        for _ in 0..2 {
            sweep(&mut ed, v(15.0, -5.0), v(35.0, 15.0), true, CTRL);
        }
        assert_eq!((ed.selection.clone(), ed.selected_fills.clone()), was);
        sweep(&mut ed, v(15.0, -5.0), v(35.0, 15.0), true, CTRL);
        assert_eq!(ed.selected_fills.contains(&f), !outline);
        assert!(ed.selected_fills.contains(&g) && ed.selection.is_superset(&set(&[&two])));
    }
}

#[test]
pub(super) fn a_fill_that_is_no_shapes_toggles_apart_from_its_boundary() {
    let mut ed = Editor::default();
    ed.doc.begin();
    // Lines that cross, bounding the square between them.
    let one = [
        (v(-3.0, 0.0), v(13.0, 0.0)),
        (v(10.0, -3.0), v(10.0, 13.0)),
        (v(13.0, 10.0), v(-3.0, 10.0)),
        (v(0.0, 13.0), v(0.0, -3.0)),
    ]
    .map(|(a, b)| {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(a, b).unwrap()
    });
    let f = ed.doc.add_fill(drift_core::Fill::new(
        one.to_vec(),
        v(5.0, 5.0),
        drift_core::FillKind::Solid,
    ));
    ed.commit("Fill");
    assert_eq!(ed.shape_outline(f), None);
    ed.selection = set(&[&one]);
    sweep(&mut ed, ROUND_ONE.0, ROUND_ONE.1, false, CTRL);
    assert!(ed.selection.is_empty());
    assert_eq!(ed.selected_fills, [f].into());
}

#[test]
pub(super) fn inside_an_open_block_only_whats_in_it_toggles() {
    let (mut ed, [a, b, ..]) = four_lines();
    ed.selection = [a, b].into();
    let copy = ed.make_block("Pair").unwrap();
    ed.edit_block(copy);
    ed.sync();
    let scope = ed.edit_scope().expect("a scope").clone();
    ed.selection.clear();
    for picked in [true, false] {
        sweep(&mut ed, v(-5.0, -5.0), v(25.0, 35.0), true, CTRL);
        assert_eq!(ed.selection.is_empty(), !picked);
        assert!(ed.selection.iter().all(|id| scope.contains(id)));
        assert!(ed.selected_instances.is_empty());
    }
}

/// A wall from (0, 0) to (4000, 0), and a line apart.
fn wall_and_line() -> (Editor, drift_core::WallId, EntityId, EntityId) {
    let mut doc = drift_core::Document::new();
    let (wall, curves) = centreline(&mut doc, &[(0.0, 0.0), (4000.0, 0.0)]);
    let a = doc.add_point(v(0.0, 9000.0));
    let b = doc.add_point(v(4000.0, 9000.0));
    let line = doc.add_line(a, b).unwrap();
    let mut ed = Editor::new(doc);
    ed.doc.begin();
    ed.commit("Setup");
    ed.sync();
    (ed, wall, curves[0], line)
}

#[test]
pub(super) fn a_grouped_wall_goes_with_its_group_once() {
    let (mut ed, _, centre, line) = wall_and_line();
    ed.selection = [centre, line].into();
    ed.make_group().expect("grouped");
    ed.selection.clear();
    // Over the wall alone, and over it and the line.
    for max in [v(4500.0, 500.0), v(4500.0, 9500.0)] {
        for picked in [true, false] {
            sweep(&mut ed, v(-500.0, -500.0), max, false, CTRL);
            let want = if picked {
                [centre, line].into()
            } else {
                BTreeSet::new()
            };
            assert_eq!(ed.selection, want);
        }
    }
}

#[test]
pub(super) fn a_wall_with_centrelines_shown_goes_whole() {
    let (mut ed, _, centre, _) = wall_and_line();
    ed.show_centrelines = true;
    for picked in [true, false] {
        for crossing in [false, true] {
            ed.selection = if picked {
                BTreeSet::new()
            } else {
                [centre].into()
            };
            sweep(&mut ed, v(-500.0, -500.0), v(4500.0, 500.0), crossing, CTRL);
            assert_eq!(ed.selection.contains(&centre), picked);
        }
    }
}

#[test]
pub(super) fn a_walls_grips_go_with_it_with_points_alone() {
    let (mut ed, _, centre, _) = wall_and_line();
    ed.show_centrelines = true;
    ed.prefs.pick_filter = PickFilter::only(PickKind::Points);
    let (min, max) = (v(-500.0, -500.0), v(4500.0, 500.0));
    ed.selection = [centre].into();
    sweep(&mut ed, min, max, false, CTRL);
    assert!(ed.selection.is_empty(), "{:?}", ed.selection);
    // As a plain box picks them, and let go again.
    sweep(&mut ed, min, max, false, CTRL);
    let toggled = ed.selection.clone();
    sweep(&mut ed, min, max, false, PLAIN);
    assert_eq!(ed.selection, toggled);
    sweep(&mut ed, min, max, false, CTRL);
    assert!(ed.selection.is_empty());
    // A grip with none of its wall in the box is its own.
    sweep(&mut ed, v(-50.0, -50.0), v(50.0, 50.0), false, CTRL);
    assert_eq!(ed.selection.len(), 1);
    sweep(&mut ed, v(-50.0, -50.0), v(50.0, 50.0), false, CTRL);
    assert!(ed.selection.is_empty());
}

/// A box takes nothing on a locked or hidden layer: no curve, shape or fill, block copy or
/// text, and no such member of a group whose other members it takes.
#[test]
pub(super) fn a_box_takes_nothing_on_a_locked_or_hidden_layer() {
    for (locked, crossing) in [(true, false), (true, true), (false, false), (false, true)] {
        let (mut ed, [(sides, fill), (other, _)]) = two_shapes();
        // The second shape becomes a block copy.
        ed.selection = other.iter().copied().collect();
        let copy = ed.make_block("Plate").unwrap();
        ed.selection.clear();
        ed.selected_instances.clear();
        ed.doc.begin();
        let text = ed.doc.add_text(SketchText::new("NOTE", v(0.0, 30.0), 5.0));
        let ends = [(0.0, 50.0), (20.0, 50.0), (0.0, 60.0), (20.0, 60.0)]
            .map(|(x, y)| ed.doc.add_point(v(x, y)));
        let open = ed.doc.add_line(ends[0], ends[1]).unwrap();
        let shut = ed.doc.add_line(ends[2], ends[3]).unwrap();
        ed.commit("More");
        ed.selection = [open, shut].into();
        ed.make_group().unwrap();
        ed.selection.clear();
        let layer = ed.add_layer("Off limits");
        let what = crate::editor::LayerMove {
            entities: sides.iter().copied().chain([shut]).collect(),
            fills: [fill].into(),
            instances: [copy].into(),
            texts: [text].into(),
        };
        ed.put_on_layer(layer, &what).unwrap();
        let mut l = ed.doc.layer(layer).cloned().unwrap();
        if locked {
            l.locked = true;
        } else {
            l.visible = false;
        }
        ed.update_layer(layer, l);
        let off: BTreeSet<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| e.layer == layer)
            .map(|(id, _)| id)
            .collect();

        sweep(&mut ed, v(-5.0, -5.0), v(60.0, 70.0), crossing, PLAIN);
        let case = format!("locked {locked}, crossing {crossing}");
        let taken: Vec<_> = ed.selection.intersection(&off).collect();
        assert!(taken.is_empty(), "{case}: curves {taken:?}");
        assert!(!ed.selected_fills.contains(&fill), "{case}: the fill");
        assert!(!ed.selected_instances.contains(&copy), "{case}: the copy");
        assert!(!ed.selected_texts.contains(&text), "{case}: the text");
        assert!(
            ed.selection.contains(&open),
            "{case}: the open member is taken"
        );
    }
}
