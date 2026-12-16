//! The selection lasso (the Lasso tool in Select's flyout, or Alt+drag from nothing with
//! Select): it picks as a selection box does (window or crossing, Shift adds, Ctrl toggles,
//! locked and hidden layers left alone, groups, fills, walls, text and copies of blocks
//! whole), by its freehand outline.

use super::ctrl_box_tests as boxes;
use super::*;
use drift_core::InstanceId;

const TOL: f64 = 0.5;
const PLAIN: Modifiers = Modifiers {
    shift: false,
    command: false,
    alt: false,
};
const ALT: Modifiers = Modifiers { alt: true, ..PLAIN };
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

/// Every selection box of the box tests, drawn as a lasso round the same corners instead:
/// the same picks.
#[test]
fn a_lasso_picks_as_a_box_does() {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            boxes::AS_LASSO.set(false);
        }
    }
    let _reset = Reset;
    boxes::AS_LASSO.set(true);
    boxes::a_ctrl_box_swaps_curves_and_leaves_the_rest();
    boxes::a_ctrl_box_takes_a_fill_with_its_outline();
    boxes::a_grouped_shape_goes_with_its_group();
    boxes::a_group_goes_whole_and_once();
    boxes::a_wall_an_opening_and_an_offset_go_whole_and_once();
    boxes::a_ctrl_box_toggles_texts_and_copies_of_blocks();
    boxes::an_area_goes_with_its_outline();
    boxes::a_group_with_a_point_that_cant_stay_picked_is_let_go();
    boxes::a_shape_with_a_locked_side_is_let_go();
    boxes::a_shape_partly_in_a_group_leaves_the_rest_of_the_group();
    boxes::a_grouped_fill_with_a_locked_outline_toggles_alone();
    boxes::another_groups_fill_stays_as_it_was();
    boxes::a_fill_that_is_no_shapes_toggles_apart_from_its_boundary();
    boxes::inside_an_open_block_only_whats_in_it_toggles();
    boxes::a_grouped_wall_goes_with_its_group_once();
    boxes::a_wall_with_centrelines_shown_goes_whole();
    boxes::a_walls_grips_go_with_it_with_points_alone();
    boxes::a_box_takes_nothing_on_a_locked_or_hidden_layer();
}

/// Drag a lasso through `points` (Alt held at the press), letting go with `end` held.
fn lasso(ed: &mut Editor, points: &[DVec2], end: Modifiers) {
    ed.out.box_pick = None;
    let mut sel = SelectTool::default();
    let at = |p: DVec2| Pointer::new(p, TOL);
    sel.handle(Input::Hover(at(points[0])), ed);
    sel.handle(Input::DragStart(at(points[0]), ALT), ed);
    for p in &points[1..] {
        sel.handle(Input::Drag(at(*p)), ed);
    }
    let last = points[points.len() - 1];
    sel.handle(Input::DragEnd(at(last), end), ed);
}

/// A U 100 square with a notch from the top down to y = 20 between x = 40 and 60: drawn
/// rightwards first (a window lasso), or the other way round (crossing).
fn u_lasso(crossing: bool) -> Vec<DVec2> {
    let mut u = vec![
        v(0.0, 0.0),
        v(100.0, 0.0),
        v(100.0, 100.0),
        v(60.0, 100.0),
        v(60.0, 20.0),
        v(40.0, 20.0),
        v(40.0, 100.0),
        v(0.0, 100.0),
    ];
    if crossing {
        // From the bottom right corner, leftwards first.
        u.reverse();
        u.rotate_left(6);
    }
    u
}

struct Scene {
    ed: Editor,
    /// Wholly in the U.
    held: Vec<EntityId>,
    /// Partly in the U (across its notch or its sides).
    partly: Vec<EntityId>,
    /// In the notch: outside the U, though inside its box.
    outside: Vec<EntityId>,
    /// Block copies wholly in, partly in, and in the notch.
    copies: [InstanceId; 3],
}

fn scene() -> Scene {
    let mut ed = Editor::default();
    ed.doc.begin();
    let doc = &mut ed.doc;
    let line = |doc: &mut drift_core::Document, a: DVec2, b: DVec2| {
        let (a, b) = (doc.add_point(a), doc.add_point(b));
        doc.add_line(a, b).unwrap()
    };
    let under = line(doc, v(10.0, 10.0), v(90.0, 10.0));
    let over = line(doc, v(20.0, 80.0), v(80.0, 80.0));
    let in_notch = line(doc, v(45.0, 50.0), v(55.0, 60.0));
    let circle = |doc: &mut drift_core::Document, c: DVec2, r: f64| {
        let c = doc.add_point(c);
        doc.add_circle(c, r).unwrap()
    };
    let small = circle(doc, v(20.0, 50.0), 10.0);
    let cut = circle(doc, v(50.0, 50.0), 15.0);
    let notch_circle = circle(doc, v(50.0, 60.0), 5.0);
    let arc = |doc: &mut drift_core::Document, r: f64| {
        let c = doc.add_point(v(80.0, 50.0));
        let s = doc.add_point(v(80.0, 50.0 - r));
        let e = doc.add_point(v(80.0, 50.0 + r));
        doc.add_arc(c, s, e).unwrap()
    };
    // Bulging right: in the right arm, and out through the U's right side.
    let arc_in = arc(doc, 10.0);
    let arc_out = arc(doc, 25.0);
    let bezier = |doc: &mut drift_core::Document, p: [DVec2; 4]| {
        let [a, c1, c2, b] = p.map(|q| doc.add_point(q));
        doc.add_bezier(a, c1, c2, b).unwrap()
    };
    // From arm to arm, dipping under the notch; and the same pulled up over the top.
    let dips = bezier(
        doc,
        [v(20.0, 60.0), v(20.0, -5.0), v(80.0, -5.0), v(80.0, 60.0)],
    );
    let arches = bezier(
        doc,
        [v(20.0, 60.0), v(20.0, 130.0), v(80.0, 130.0), v(80.0, 60.0)],
    );
    // A small square, made a block: its copy in the left arm, one across the arm's side,
    // one in the notch.
    let ps = [(5.0, 30.0), (15.0, 30.0), (15.0, 40.0), (5.0, 40.0)].map(|(x, y)| v(x, y));
    let square: Vec<EntityId> = (0..4).map(|k| line(doc, ps[k], ps[(k + 1) % 4])).collect();
    ed.commit("Scene");
    ed.selection = square.into_iter().collect();
    let first = ed.make_block("Square").unwrap();
    ed.doc.begin();
    let mut copy = |by: DVec2| {
        let mut c = *ed.doc.instance(first).unwrap();
        c.at += by;
        ed.doc.add_instance(c).unwrap()
    };
    let (across, notched) = (copy(v(30.0, 0.0)), copy(v(42.0, 20.0)));
    ed.commit("Copies");
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.sync();
    Scene {
        ed,
        held: vec![under, small, arc_in, dips],
        partly: vec![over, cut, arc_out, arches],
        outside: vec![in_notch, notch_circle],
        copies: [first, across, notched],
    }
}

#[test]
fn a_concave_window_lasso_takes_what_is_wholly_inside() {
    let Scene {
        mut ed,
        held,
        partly,
        outside,
        copies: [first, across, notched],
    } = scene();
    lasso(&mut ed, &u_lasso(false), PLAIN);
    let pick = ed.out.box_pick.clone().expect("a lasso");
    assert!(!pick.crossing && pick.lasso.is_some());
    for id in &held {
        assert!(ed.selection.contains(id), "{id:?} is inside");
    }
    for id in partly.iter().chain(&outside) {
        assert!(!ed.selection.contains(id), "{id:?} is not all inside");
    }
    assert_eq!(ed.selected_instances, [first].into());
    assert!(!ed.selected_instances.contains(&across));
    assert!(!ed.selected_instances.contains(&notched));
}

#[test]
fn a_concave_crossing_lasso_takes_what_it_touches() {
    let Scene {
        mut ed,
        held,
        partly,
        outside,
        copies: [first, across, notched],
    } = scene();
    lasso(&mut ed, &u_lasso(true), PLAIN);
    assert!(ed.out.box_pick.as_ref().expect("a lasso").crossing);
    for id in held.iter().chain(&partly) {
        assert!(ed.selection.contains(id), "{id:?} is touched");
    }
    for id in &outside {
        assert!(!ed.selection.contains(id), "{id:?} is in the notch");
    }
    assert_eq!(ed.selected_instances, [first, across].into());
    assert!(!ed.selected_instances.contains(&notched));
}

#[test]
fn shift_adds_and_ctrl_toggles_with_a_lasso() {
    let Scene {
        mut ed,
        held,
        partly,
        copies: [first, ..],
        ..
    } = scene();
    let keep = partly[0];
    ed.selection = [keep].into();
    // Shift: what's in it is picked too.
    lasso(&mut ed, &u_lasso(false), SHIFT);
    assert!(ed.selection.contains(&keep));
    assert!(held.iter().all(|id| ed.selection.contains(id)));
    // Ctrl: what was in it and picked is let go.
    lasso(&mut ed, &u_lasso(false), CTRL);
    assert!(ed.selection.contains(&keep));
    assert!(held.iter().all(|id| !ed.selection.contains(id)));
    assert!(ed.selected_instances.is_empty());
    lasso(&mut ed, &u_lasso(false), CTRL);
    assert!(held.iter().all(|id| ed.selection.contains(id)));
    assert_eq!(ed.selected_instances, [first].into());
    // Plain: what's in it alone.
    lasso(&mut ed, &u_lasso(false), PLAIN);
    assert!(!ed.selection.contains(&keep));
}

#[test]
fn space_swaps_window_and_crossing() {
    let Scene { mut ed, partly, .. } = scene();
    let mut sel = SelectTool::default();
    let u = u_lasso(false);
    let at = |p: DVec2| Pointer::new(p, TOL);
    sel.handle(Input::DragStart(at(u[0]), ALT), &mut ed);
    for p in &u[1..] {
        sel.handle(Input::Drag(at(*p)), &mut ed);
    }
    let crossing = |sel: &SelectTool| match sel.overlay() {
        Some(Overlay::SelectionLasso { crossing, points }) => {
            assert_eq!(points.len(), u.len(), "each corner kept");
            crossing
        }
        other => panic!("a lasso overlay, not {other:?}"),
    };
    assert!(!crossing(&sel), "went right first");
    assert!(sel.key(ToolKey::Space, None, &mut ed));
    assert!(crossing(&sel));
    sel.handle(Input::DragEnd(at(u[u.len() - 1]), PLAIN), &mut ed);
    assert!(ed.out.box_pick.as_ref().unwrap().crossing);
    assert!(partly.iter().all(|id| ed.selection.contains(id)));
}

#[test]
fn the_pointer_path_is_thinned() {
    let mut ed = Editor::default();
    let mut sel = SelectTool::default();
    sel.handle(
        Input::DragStart(Pointer::new(v(0.0, 0.0), TOL), ALT),
        &mut ed,
    );
    // Many small steps round a circle 100 across: points about half a tolerance apart.
    let n = 20_000;
    for k in 1..=n {
        let a = std::f64::consts::TAU * f64::from(k) / f64::from(n);
        let p = v(50.0 - 50.0 * a.cos(), 50.0 * a.sin());
        sel.handle(Input::Drag(Pointer::new(p, TOL)), &mut ed);
    }
    let Some(Overlay::SelectionLasso { points, .. }) = sel.overlay() else {
        panic!("a lasso");
    };
    let length = std::f64::consts::PI * 100.0;
    assert!(points.len() as f64 <= length / (TOL * 0.5) + 2.0);
    assert!(points.len() > 100, "the outline is kept");
    // A very long one keeps at most a couple of thousand.
    for k in 0..100_000 {
        let p = v(f64::from(k % 1000), f64::from(k / 1000) * 3.0);
        sel.handle(Input::Drag(Pointer::new(p, TOL)), &mut ed);
    }
    let Some(Overlay::SelectionLasso { points, .. }) = sel.overlay() else {
        panic!("a lasso");
    };
    assert!(points.len() <= 2049, "{} points", points.len());
}

#[test]
fn a_lasso_that_encloses_nothing_picks_as_the_box_round_it() {
    let Scene { mut ed, held, .. } = scene();
    // Back and forth along a line, over nothing: a plain one lets go, as a thin box does.
    ed.selection = [held[0]].into();
    lasso(
        &mut ed,
        &[v(200.0, 0.0), v(300.0, 0.0), v(250.0, 0.0)],
        PLAIN,
    );
    assert!(ed.selection.is_empty());
    let pick = ed.out.box_pick.take().expect("picked as a box");
    assert!(pick.lasso.is_none());
    // With Shift, nothing changes.
    ed.selection = [held[0]].into();
    lasso(
        &mut ed,
        &[v(200.0, 0.0), v(300.0, 0.0), v(250.0, 0.0)],
        SHIFT,
    );
    assert_eq!(ed.selection, [held[0]].into());
    // Round nothing: a plain lasso lets go, as a plain box does.
    let empty = [v(200.0, 0.0), v(300.0, 0.0), v(300.0, 50.0), v(200.0, 50.0)];
    lasso(&mut ed, &empty, PLAIN);
    assert!(ed.selection.is_empty());
}

#[test]
fn esc_drops_a_lasso() {
    let Scene { mut ed, held, .. } = scene();
    let mut sel = SelectTool::default();
    let u = u_lasso(false);
    sel.handle(Input::DragStart(Pointer::new(u[0], TOL), ALT), &mut ed);
    for p in &u[1..] {
        sel.handle(Input::Drag(Pointer::new(*p, TOL)), &mut ed);
    }
    assert!(sel.cancel(&mut ed));
    assert!(sel.overlay().is_none());
    sel.handle(Input::DragEnd(Pointer::new(u[0], TOL), PLAIN), &mut ed);
    assert!(held.iter().all(|id| !ed.selection.contains(id)));
}

#[test]
fn a_lasso_takes_nothing_on_a_locked_or_hidden_layer() {
    for hidden in [false, true] {
        let Scene { mut ed, held, .. } = scene();
        let layer = ed.add_layer("Other");
        ed.doc.begin();
        ed.doc.set_entity_layer(held[0], layer).unwrap();
        let mut l = ed.doc.layer(layer).unwrap().clone();
        l.visible = !hidden;
        l.locked = !hidden;
        ed.doc.set_layer(layer, l);
        ed.commit("Layer");
        ed.sync();
        lasso(&mut ed, &u_lasso(true), PLAIN);
        assert!(!ed.selection.contains(&held[0]), "hidden {hidden}");
        assert!(ed.selection.contains(&held[1]));
    }
}

#[test]
fn lasso_select_lassos_a_plain_drag_and_alt_boxes() {
    let Scene { mut ed, held, .. } = scene();
    ed.prefs.select_lasso = true;
    let mut sel = SelectTool::default();
    let u = u_lasso(false);
    let at = |p: DVec2| Pointer::new(p, TOL);
    sel.handle(Input::Hover(at(u[0])), &mut ed);
    assert!(sel.hint().starts_with("Lasso"), "{}", sel.hint());
    sel.handle(Input::DragStart(at(u[0]), PLAIN), &mut ed);
    for p in &u[1..] {
        sel.handle(Input::Drag(at(*p)), &mut ed);
    }
    assert!(matches!(
        sel.overlay(),
        Some(Overlay::SelectionLasso { .. })
    ));
    sel.handle(Input::DragEnd(at(u[u.len() - 1]), PLAIN), &mut ed);
    assert!(held.iter().all(|id| ed.selection.contains(id)));
    // Alt: a box instead.
    sel.handle(Input::DragStart(at(v(-5.0, -5.0)), ALT), &mut ed);
    sel.handle(Input::Drag(at(v(105.0, 105.0))), &mut ed);
    assert!(matches!(sel.overlay(), Some(Overlay::SelectionBox { .. })));
    sel.handle(Input::DragEnd(at(v(105.0, 105.0)), PLAIN), &mut ed);
    assert!(ed.out.box_pick.as_ref().unwrap().lasso.is_none());
}
