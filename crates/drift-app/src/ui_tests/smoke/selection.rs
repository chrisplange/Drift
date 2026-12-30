//! Picking and moving: the Selection filter, G from a picked midpoint, X and Y locks in a
//! mouse drag, an area on a hidden layer, and Alt-click on a layer's lock or snap.

use crate::ui_tests::layer_toggles::{LOCK, SNAP, alt_toggle};
use drift_edit::editor::{PickFilter, PickKind};

use super::*;

/// A line from `a` to `b` drawn with the Line tool; back to Select. Returns it.
fn line(h: &mut Harness<'_, DriftApp>, a: DVec2, b: DVec2) -> EntityId {
    let before = ids(h);
    h.key_press(Key::L);
    h.run();
    click_world(h, a);
    click_world(h, b);
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let new = curves(h, &added(h, &before));
    assert_eq!(new.len(), 1, "a line drawn");
    h.state_mut().drawing.editor.selection.clear();
    new[0]
}

/// drift-releases#9: each kind alone (Alt-click its toggle), two kinds together, and what a
/// click picks with them.
#[test]
fn smoke_selection_filters_one_kind_or_several() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(110.0, 50.0));
    let (sides, fill) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::Solid);
    let fill = fill.unwrap();
    let loose = line(&mut h, DVec2::new(60.0, 0.0), DVec2::new(100.0, 20.0));
    for kind in PickKind::ALL {
        pick_only(&mut h, kind.label());
        assert_eq!(
            h.state().drawing.editor.prefs.pick_filter,
            PickFilter::only(kind),
            "{kind:?}"
        );
        assert!(
            h.query_by_label("Selection filter on").is_some(),
            "the badge"
        );
    }
    // Fills alone: a click in the shape picks its fill, not its outline; the line isn't picked.
    pick_only(&mut h, "Fills");
    click_world(&mut h, DVec2::new(20.0, 15.0));
    assert_eq!(h.state().drawing.editor.selected_fills, [fill].into());
    assert!(h.state().drawing.editor.selection.is_empty());
    click_world(&mut h, DVec2::new(80.0, 10.0));
    assert!(
        h.state().drawing.editor.selection.is_empty(),
        "edges are off"
    );
    // Edges as well: the line picks too.
    pick_toggle(&mut h, "Pick Edges");
    assert_eq!(
        h.state().drawing.editor.prefs.pick_filter,
        PickFilter::only(PickKind::Fills).with(PickKind::Edges, true)
    );
    click_world(&mut h, DVec2::new(80.0, 10.0));
    assert_eq!(h.state().drawing.editor.selection, [loose].into());
    // All: everything again, and a click in the shape picks it whole.
    pick_toggle(&mut h, "Pick everything");
    assert!(h.state().drawing.editor.prefs.pick_filter.is_all());
    assert!(h.query_by_label("Selection filter on").is_none());
    click_world(&mut h, DVec2::new(20.0, 15.0));
    assert_eq!(
        h.state().drawing.editor.selection,
        sides.iter().copied().collect()
    );
}

/// #154: G with a line picked by its midpoint moves the line. #155: X locks a mouse drag to
/// the x axis.
#[test]
fn smoke_selection_g_from_a_midpoint_and_axis_lock_in_a_drag() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-30.0, -30.0), DVec2::new(90.0, 60.0));
    let l = line(&mut h, DVec2::ZERO, DVec2::new(40.0, 20.0));
    let (a, b) = ends(&h, l);
    // (Clicked, its ends are where the pointer was: within a pixel's rounding.)
    let (a0, b0) = (at(&h, a), at(&h, b));
    click_world(&mut h, DVec2::new(20.0, 10.0));
    assert_eq!(h.state().drawing.editor.selected_midpoints, [l].into());
    h.hover_at(screen(&h, DVec2::new(20.0, 10.0)));
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal(), "G moves it");
    h.hover_at(screen(&h, DVec2::new(25.0, 12.0)));
    h.run();
    h.key_press(Key::X);
    h.run();
    type_text(&mut h, "12");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(at(&h, a), a0 + DVec2::new(12.0, 0.0));
    assert_eq!(at(&h, b), b0 + DVec2::new(12.0, 0.0));
    // A mouse drag of the end point, X pressed on the way: only x changes.
    h.key_press(Key::Escape);
    h.run();
    let (from, mid, to) = (
        screen(&h, DVec2::new(52.0, 20.0)),
        screen(&h, DVec2::new(58.0, 26.0)),
        screen(&h, DVec2::new(65.0, 31.0)),
    );
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=3 {
        h.hover_at(from + (mid - from) * (k as f32 / 3.0));
        h.run();
    }
    h.key_press(Key::X);
    h.run();
    assert!(h.state().tool.axis_lock().is_some(), "locked mid-drag");
    for k in 1..=3 {
        h.hover_at(mid + (to - mid) * (k as f32 / 3.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    let end = at(&h, b);
    assert_eq!(end.y, b0.y, "only x changed: {end:?}");
    assert!((end.x - 65.0).abs() < 0.5, "{end:?}");
    assert_eq!(at(&h, a), a0 + DVec2::new(12.0, 0.0));
}

/// drift-releases#25: a mouse drag of a line, once it has left its base point, shows how far
/// it has moved and takes a typed distance along the way it is heading, in mm and in feet
/// and inches.
#[test]
fn smoke_selection_mouse_drag_typed_distance() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(80.0, 60.0));
    let l = line(&mut h, DVec2::new(0.0, 0.0), DVec2::new(40.0, 20.0));
    let (a, b) = ends(&h, l);
    let (a0, b0) = (at(&h, a), at(&h, b));
    // Pressed on the line's middle and moved 3 right, 4 up (5 along).
    let drag_and_type = |h: &mut Harness<'_, DriftApp>, typed: &str| -> String {
        let (from, to) = (
            screen(h, DVec2::new(20.0, 10.0)),
            screen(h, DVec2::new(23.0, 14.0)),
        );
        h.hover_at(from);
        h.run();
        button(h, from, true);
        h.run();
        for k in 1..=4 {
            h.hover_at(from + (to - from) * (k as f32 / 4.0));
            h.run();
        }
        let hint = h.state().tool.hint();
        type_text(h, typed);
        h.key_press(Key::Enter);
        h.run();
        button(h, to, false);
        h.run();
        hint
    };
    let hint = drag_and_type(&mut h, "25");
    assert!(hint.starts_with("Moving · 5.0"), "{hint}");
    assert!(hint.contains(" mm · type a distance"), "{hint}");
    // Exactly 25 along (3, 4) / 5 (as near as whole pixels point it), both ends alike.
    let moved = at(&h, a) - a0;
    assert!((moved.length() - 25.0).abs() < 1e-9, "{moved:?}");
    assert!(
        (moved / 25.0 - DVec2::new(0.6, 0.8)).length() < 1e-3,
        "{moved:?}"
    );
    assert!((at(&h, b) - b0 - moved).length() < 1e-9, "{:?}", at(&h, b));
    undo(&mut h);
    assert_eq!(at(&h, a), a0);

    // Feet and inches: the distance as the Inspector shows it, and 24 (inches) typed.
    h.state_mut()
        .drawing
        .editor
        .set_units(drift_core::Units::architectural());
    h.run();
    click_world(&mut h, DVec2::new(10.0, 5.0));
    let hint = drag_and_type(&mut h, "24");
    assert!(
        hint.starts_with("Moving · 3/16\" · type a distance"),
        "{hint}"
    );
    let moved = at(&h, a) - a0;
    assert!((moved.length() - 24.0 * 25.4).abs() < 1e-9, "{moved:?}");
}

/// #153: an area whose outline is on a hidden layer can't be picked.
#[test]
fn smoke_selection_hidden_layer_area_is_not_picked() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .drawing
        .editor
        .change_rules(|r| r.regions_need_fill = false);
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    click_world(&mut h, DVec2::new(20.0, 15.0));
    assert!(
        h.state().drawing.editor.selected_region.is_some(),
        "the area"
    );
    h.key_press(Key::Escape);
    h.run();
    let layer = h.state().drawing.editor.doc.current_layer();
    h.state_mut()
        .drawing
        .editor
        .set_layers_visible(&[(layer, false)], "Hide");
    h.run();
    click_world(&mut h, DVec2::new(20.0, 15.0));
    let ed = &h.state().drawing.editor;
    assert!(ed.selected_region.is_none() && ed.selection.is_empty());
}

/// drift-releases#10: Alt-click a layer's lock locks every other layer; its snap, snaps to
/// that layer only.
#[test]
fn smoke_selection_alt_click_layer_lock_and_snap() {
    let Some(mut h) = harness() else { return };
    let layers = many_layers(&mut h, 3);
    let others = |h: &Harness<'_, DriftApp>, f: fn(&drift_core::Layer) -> bool| {
        h.state()
            .drawing
            .editor
            .doc
            .layers()
            .filter(|(id, l)| *id != layers[1] && f(l))
            .count()
    };
    let total = h.state().drawing.editor.doc.layers().count();
    let name = h
        .state()
        .drawing
        .editor
        .doc
        .layer(layers[1])
        .unwrap()
        .name
        .clone();
    alt_toggle(&mut h, &name, LOCK);
    assert_eq!(others(&h, |l| l.locked), total - 1, "the others locked");
    assert!(
        !h.state()
            .drawing
            .editor
            .doc
            .layer(layers[1])
            .unwrap()
            .locked
    );
    h.state_mut().undo();
    h.run();
    assert_eq!(others(&h, |l| l.locked), 0);
    alt_toggle(&mut h, &name, SNAP);
    assert_eq!(others(&h, |l| l.snappable), 0, "snapping to this one only");
    assert!(
        h.state()
            .drawing
            .editor
            .doc
            .layer(layers[1])
            .unwrap()
            .snappable
    );
}

/// The radius of a circle.
fn radius(h: &Harness<'_, DriftApp>, c: EntityId) -> f64 {
    match h.state().drawing.editor.doc.shape(c) {
        Some(drift_core::Shape::Circle { radius, .. }) => radius,
        other => panic!("not a circle: {other:?}"),
    }
}

/// Press at `from`, move to `to` and let go, with `mods` held throughout.
fn handle_drag(h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2, mods: EguiModifiers) {
    h.hover_at(from);
    h.run();
    h.event(Event::ModifiersChanged(mods));
    let press = |h: &mut Harness<'_, DriftApp>, pos: Pos2, pressed: bool| {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: mods,
        });
        h.run();
    };
    press(h, from, true);
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run();
    }
    press(h, to, false);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
}

/// #221: one picked circle shows the transform box; its edge still resizes it (the box sits
/// clear of it), its corner and side handles scale it as a circle, and one picked line has no
/// box. A circle whose radius is dimensioned keeps it and says why; with Alt the dimension
/// scales too.
#[test]
fn smoke_selection_one_circle_has_a_box_and_one_line_none() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-40.0, -40.0), v(40.0, 40.0));
    let c = circle(&mut h, DVec2::ZERO, 10.0);
    click_world(&mut h, v(10.0, 0.0));
    assert_eq!(h.state().drawing.editor.selection, [c].into());
    let frame = h.state_mut().drawing.editor.transform_box().expect("a box");
    assert!(frame.lone && frame.uniform, "{frame:?}");
    save_png("drift_smoke_circle_box.png", &mut h);
    let cursor = |h: &Harness<'_, DriftApp>| h.output().platform_output.cursor_icon;
    // The top-right corner handle sits twice the pick radius out from the circle's bounds.
    let handle = screen(&h, v(10.0, 10.0)) + egui::vec2(16.0, -16.0);
    h.hover_at(handle);
    h.run();
    assert_eq!(cursor(&h), egui::CursorIcon::ResizeNeSw);

    // Its edge, at the top where the box's middle handle is nearest, still resizes it.
    let top = screen(&h, v(0.0, 10.0));
    let out = screen(&h, v(0.0, 14.0));
    handle_drag(&mut h, top, out, EguiModifiers::NONE);
    assert!((radius(&h, c) - 14.0).abs() < 0.2, "{}", radius(&h, c));
    h.state_mut().undo();
    h.run();
    assert_eq!(radius(&h, c), 10.0);

    // The corner handle, half as far again from the opposite corner: half as big again,
    // about that corner.
    let corner = screen(&h, v(-10.0, -10.0));
    handle_drag(
        &mut h,
        handle,
        corner + (handle - corner) * 1.5,
        EguiModifiers::NONE,
    );
    assert!((radius(&h, c) - 15.0).abs() < 0.1, "{}", radius(&h, c));
    let centre = |h: &Harness<'_, DriftApp>| match h.state().drawing.editor.doc.shape(c) {
        Some(drift_core::Shape::Circle { center, .. }) => center,
        other => panic!("{other:?}"),
    };
    assert!(centre(&h).distance(v(5.0, 5.0)) < 0.1, "{:?}", centre(&h));
    h.state_mut().undo();
    h.run();

    // A side handle scales it the same way both ways: still a circle, not left as it was.
    let side = screen(&h, v(10.0, 0.0)) + egui::vec2(16.0, 0.0);
    let left = screen(&h, v(-10.0, 0.0));
    handle_drag(
        &mut h,
        side,
        left + (side - left) * 1.5,
        EguiModifiers::NONE,
    );
    assert!((radius(&h, c) - 15.0).abs() < 0.1, "{}", radius(&h, c));
    h.state_mut().undo();
    h.run();

    // One line: no box.
    let l = line(&mut h, v(-30.0, -30.0), v(-15.0, -25.0));
    // (A third of the way along: its middle would pick its midpoint.)
    click_world(&mut h, v(-25.0, -30.0 + 5.0 / 3.0));
    assert_eq!(h.state().drawing.editor.selection, [l].into());
    assert!(h.state_mut().drawing.editor.transform_box().is_none());

    // The circle's radius dimensioned at 10: the box keeps it, and says so.
    let dim = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let dim = ed
            .doc
            .add_constraint(drift_core::Constraint::Radius {
                curve: c,
                value: 10.0,
            })
            .unwrap();
        // (Clear of the box's handles: its label would take the drag.)
        ed.doc.set_placement(dim, v(25.0, -12.0)).unwrap();
        ed.commit("Radius");
        dim
    };
    click_world(&mut h, v(10.0, 0.0));
    assert_eq!(h.state().drawing.editor.selection, [c].into());
    let depth = h.state().drawing.editor.history.undo_depth();
    handle_drag(
        &mut h,
        handle,
        corner + (handle - corner) * 1.5,
        EguiModifiers::NONE,
    );
    assert_eq!(radius(&h, c), 10.0);
    assert_eq!(
        h.state().drawing.editor.history.undo_depth(),
        depth,
        "no step"
    );
    assert!(
        status(&h).contains("held by a dimension") && status(&h).contains("Alt"),
        "{}",
        status(&h)
    );
    // With Alt, the dimension scales with it.
    handle_drag(
        &mut h,
        handle,
        corner + (handle - corner) * 1.5,
        EguiModifiers::ALT,
    );
    assert!((radius(&h, c) - 15.0).abs() < 0.1, "{}", radius(&h, c));
    let value = h
        .state()
        .drawing
        .editor
        .doc
        .constraint(dim)
        .unwrap()
        .value()
        .unwrap();
    assert!((value - radius(&h, c)).abs() < 1e-6, "{value}");
}

/// #262: with something picked, the right-click menu offers Zoom to selection, and it fits
/// the view to what is picked.
#[test]
fn smoke_selection_right_click_zooms_to_the_selection() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-400.0, -300.0), DVec2::new(400.0, 300.0));
    let (a, b) = (DVec2::new(0.0, 0.0), DVec2::new(100.0, 0.0));
    let l = line(&mut h, a, b);
    let across = |h: &Harness<'_, DriftApp>| (screen(h, b) - screen(h, a)).length();
    let before = across(&h);
    let on = screen(&h, DVec2::new(30.0, 0.0));
    h.hover_at(on);
    h.run();
    right_click(&mut h, on);
    assert_eq!(
        h.state().drawing.editor.selection,
        [l].into(),
        "the line picked"
    );
    h.get_by_label_contains("Zoom to selection").click();
    for _ in 0..3 {
        h.run();
    }
    let after = across(&h);
    assert!(
        after > before * 3.0,
        "zoomed in on the line: {before} → {after}"
    );
}

/// #498: in a drag, nothing that moves with it is a snap target or the start of a guide (a
/// corner dragged across its own rectangle, pulling its neighbours along), and a point dragged
/// along the grid past a vertex keeps its snap on small pointer moves instead of flickering
/// between the vertex and the grid.
#[test]
fn smoke_selection_drag_snaps_skip_itself_and_hold() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-30.0, -40.0), DVec2::new(90.0, 50.0));
    let tol = crate::PICK_RADIUS / h.state().drawing.view.camera.scale;
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let start = positions(&h);
    let corner = |at: DVec2| {
        start
            .iter()
            .find(|(_, p)| p.distance(at) < 0.5)
            .map(|(id, _)| *id)
            .unwrap()
    };
    let top_right = corner(DVec2::new(40.0, 30.0));
    // A guide could start from where the corner beside it was (snapped to before).
    let beside = at(&h, corner(DVec2::new(0.0, 30.0)));
    h.state_mut().drawing.guide_sources.add(drift_geom::Snap {
        at: beside,
        kind: drift_geom::SnapKind::Endpoint,
        entity: None,
    });
    // The top right corner dragged left, toward the left side: the corner beside it follows
    // (its side stays level), and the pointer comes within reach of where it is and was.
    let (from, to) = (at(&h, top_right), DVec2::new(beside.x + 0.4 * tol, 20.0));
    let (a, b) = (screen(&h, from), screen(&h, to));
    h.hover_at(a);
    h.run();
    button(&h, a, true);
    h.run();
    let steps = 24;
    for k in 1..=steps {
        h.hover_at(a + (b - a) * (k as f32 / steps as f32));
        h.run();
        let app = h.state();
        let doc = &app.drawing.editor.doc;
        let moved = |id: EntityId| {
            let was = |p: EntityId| start.iter().find(|(q, _)| *q == p).map(|(_, at)| *at);
            let gone = |p: EntityId| was(p).is_none_or(|w| doc.point(p).unwrap() != w);
            match doc.get(id).map(|e| e.kind) {
                Some(k) if k.is_point() => gone(id),
                Some(k) => k.points().any(gone),
                None => false,
            }
        };
        let p = app.drawing.view.pointer.expect("on the canvas");
        if let Some(e) = p.snap.and_then(|s| s.entity) {
            assert!(
                !moved(e),
                "step {k}: snapped to {e:?}, which moves with the drag"
            );
        }
        if let Some(g) = p.guide {
            for q in g.from.into_iter().flatten() {
                assert!(q.distance(beside) > 1e-6, "step {k}: a guide from {q:?}");
            }
        }
    }
    button(&h, b, false);
    h.run();
    assert!(at(&h, top_right).distance(to) < 0.5 * tol, "dragged there");
    undo(&mut h);

    // A loose line, and another whose end is dragged past the first's end with the grid on.
    let fixed = line(&mut h, DVec2::new(10.0, -30.0), DVec2::new(30.0, -20.0));
    let loose = line(&mut h, DVec2::new(50.0, -5.0), DVec2::new(60.0, 0.0));
    let vertex = at(&h, ends(&h, fixed).1);
    let dragged = at(&h, ends(&h, loose).1);
    h.state_mut().grid_snap = true;
    h.run();
    // Pointer spots to the right of the vertex, `d` capture radii from it.
    let spot = |h: &Harness<'_, DriftApp>, d: f64| screen(h, vertex + DVec2::new(d * tol, 0.0));
    let from = screen(&h, dragged);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    let first = spot(&h, 3.0);
    for k in 1..=6 {
        h.hover_at(from + (first - from) * (k as f32 / 6.0));
        h.run();
    }
    let snap_at = |h: &mut Harness<'_, DriftApp>, d: f64| {
        let pos = spot(h, d);
        h.hover_at(pos);
        h.run();
        h.state().drawing.view.pointer.and_then(|p| p.snap)
    };
    let on_vertex = |s: Option<drift_geom::Snap>| {
        s.is_some_and(|s| s.kind == drift_geom::SnapKind::Endpoint && s.at == vertex)
    };
    assert!(on_vertex(snap_at(&mut h, 0.5)), "within reach: the vertex");
    // Small moves about the edge of reach keep it.
    for d in [1.1, 0.95, 1.15, 1.05, 1.2] {
        assert!(on_vertex(snap_at(&mut h, d)), "held at {d} radii");
    }
    // Clearly away, it lets go, and only comes back within reach (geometry first).
    assert!(!on_vertex(snap_at(&mut h, 2.0)), "let go");
    assert!(!on_vertex(snap_at(&mut h, 1.1)), "not back yet");
    assert!(on_vertex(snap_at(&mut h, 0.9)), "back within reach");
    button(&h, spot(&h, 0.9), false);
    h.run();
}

/// A shape dragged near another lines up with it, without resting on anything: its middle goes
/// exactly level with the other's.
#[test]
fn smoke_selection_a_dragged_shape_lines_up_with_its_neighbour() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 60.0));
    let (moved, _) = rectangle(&mut h, v(0.0, 0.0), v(20.0, 10.0), Fill::No);
    let (other, _) = rectangle(&mut h, v(50.0, 15.0), v(80.0, 35.0), Fill::No);
    let (moved, other) = (curves(&h, &moved), curves(&h, &other));
    h.state_mut().drawing.editor.selection = moved.iter().copied().collect();
    h.run();
    // By its top side, away from its ends and middle.
    let (a, b) = (screen(&h, v(6.0, 10.0)), screen(&h, v(11.0, 30.3)));
    h.hover_at(a);
    h.run();
    button(&h, a, true);
    h.run();
    for k in 1..=8 {
        h.hover_at(a + (b - a) * (k as f32 / 8.0));
        h.run();
    }
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert!(p.objects[1].is_some(), "level with it: {p:?}");
    button(&h, b, false);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let middle = |ids: &[EntityId]| {
        ids.iter()
            .map(|id| doc.shape(*id).unwrap().bounds())
            .reduce(|a, b| a.union(b))
            .unwrap()
            .center()
    };
    let off = middle(&moved).y - middle(&other).y;
    assert!(off.abs() < 1e-9, "off by {off}");
}

/// A line's end dragged out nearly along the line lengthens it without turning it, and says so;
/// with smart guides off it goes where the pointer does.
#[test]
fn smoke_selection_a_dragged_end_keeps_the_lines_direction() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 60.0));
    for on in [true, false] {
        h.state_mut().smart_guides.on = on;
        let drawn = line(&mut h, v(10.0, 10.0), v(40.0, 20.0));
        let (a, b) = ends(&h, drawn);
        let (from, was) = (at(&h, a), at(&h, b));
        let u = (was - from).normalize();
        let (p, q) = (
            screen(&h, was),
            screen(&h, from + u * 65.0 + u.perp() * 0.6),
        );
        h.hover_at(p);
        h.run();
        button(&h, p, true);
        h.run();
        for k in 1..=6 {
            h.hover_at(p + (q - p) * (k as f32 / 6.0));
            h.run();
        }
        button(&h, q, false);
        h.run();
        let now = (at(&h, b) - from).normalize();
        assert_eq!(now.perp_dot(u).abs() < 1e-9, on, "{now:?} {u:?}");
        assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
        undo(&mut h);
        undo(&mut h);
    }
}

/// Moving, a slanted line rested on changes nothing until X is pressed again: then X, a distance
/// and Enter go that far along it, and nothing ties the two (#774).
#[test]
fn smoke_selection_a_move_goes_along_a_line_rested_on() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let hover_world = |h: &mut Harness<'_, DriftApp>, p: DVec2| {
        h.hover_at(screen(h, p));
        h.run();
    };
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut add = |a: DVec2, b: DVec2| {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        (ed.doc.add_line(a, b).unwrap(), a, b)
    };
    let (_, w0, w1) = add(v(20.0, 20.0), v(60.0, 50.0));
    let (moved, a, b) = add(v(0.0, 0.0), v(10.0, 0.0));
    ed.commit("Lines");
    ed.selection = [moved].into();
    h.run();
    hover_world(&mut h, v(0.0, 0.0));
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.local_axes().is_none());
    hover_world(&mut h, v(36.0, 32.0));
    h.run_steps(8);
    assert_eq!(h.state().drawing.guide_sources.lines().count(), 1);
    assert!(h.state().tool.local_axes().is_none(), "lit, no more");
    // Rested on again, it stays (a move is often along that very line).
    hover_world(&mut h, v(30.0, 10.0));
    hover_world(&mut h, v(44.0, 38.0));
    h.run_steps(8);
    assert_eq!(h.state().drawing.guide_sources.lines().count(), 1);
    hover_world(&mut h, v(30.0, 10.0));
    assert_eq!(h.state().tool.fields(), ["dX", "dY"]);
    assert!(!h.state().show_began, "no outline unless asked for");
    h.key_press(Key::X);
    h.run();
    assert!(h.state().tool.local_axes().is_none(), "global first");
    assert_eq!(h.state().tool.axis_dirs(), [DVec2::X, DVec2::Y]);
    save_png("drift_ui_local_axis_offered.png", &mut h);
    h.key_press(Key::X);
    h.run();
    assert!(h.state().tool.local_axes().is_some(), "its axes are drawn");
    save_png("drift_ui_local_axis_locked.png", &mut h);
    type_text(&mut h, "25");
    h.key_press(Key::Enter);
    h.run();
    assert!(at(&h, a).distance(v(20.0, 15.0)) < 1e-9, "{:?}", at(&h, a));
    assert!(at(&h, b).distance(v(30.0, 15.0)) < 1e-9, "{:?}", at(&h, b));
    assert_eq!(at(&h, w0), v(20.0, 20.0), "the line rested on stays");
    assert_eq!(at(&h, w1), v(60.0, 50.0));
    assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
    assert!(
        h.state().drawing.guide_sources.is_empty(),
        "only for this move"
    );
}

/// A line rested on while moving lights up as a guide, but X and Y stay global (#774): X, a
/// distance and Enter go along global X.
#[test]
fn smoke_selection_a_line_passed_over_leaves_x_global() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    line(&mut h, v(20.0, 20.0), v(60.0, 50.0));
    let moved = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    let ends = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let Some(drift_core::Shape::Line { a, b }) = ed.doc.shape(moved) else {
            panic!("a line")
        };
        (a, b)
    };
    h.state_mut().drawing.editor.selection = [moved].into();
    h.run();
    h.hover_at(screen(&h, v(0.0, 0.0)));
    h.run();
    h.key_press(Key::G);
    h.run();
    h.hover_at(screen(&h, v(36.0, 32.0)));
    h.run_steps(8);
    assert_eq!(h.state().drawing.guide_sources.lines().count(), 1, "lit");
    assert!(h.state().tool.local_axes().is_none(), "no axes of its own");
    assert_eq!(h.state().tool.axis_dirs(), [DVec2::X, DVec2::Y]);
    h.key_press(Key::X);
    h.run();
    assert!(h.state().tool.local_axes().is_none(), "locked global");
    type_text(&mut h, "25");
    h.key_press(Key::Enter);
    h.run();
    let (a, b) = ends(&h);
    assert!(a.distance(v(25.0, 0.0)) < 1e-9, "{a:?}");
    assert!(b.distance(v(35.0, 0.0)) < 1e-9, "{b:?}");
}

/// Resting on a line's middle while moving lends its direction too, and lights the line.
#[test]
fn smoke_selection_a_lines_middle_gives_a_move_its_direction() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    line(&mut h, v(20.0, 20.0), v(60.0, 50.0));
    let moved = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    h.state_mut().drawing.editor.selection = [moved].into();
    h.hover_at(screen(&h, v(0.0, 0.0)));
    h.run();
    h.key_press(Key::G);
    h.run();
    h.hover_at(screen(&h, v(40.0, 35.0)));
    h.run_steps(8);
    assert_eq!(h.state().drawing.guide_sources.lines().count(), 1);
    h.key_press(Key::X);
    h.run();
    h.key_press(Key::X);
    h.run();
    let [x, _] = h.state().tool.axis_dirs();
    assert!(x.distance(v(0.8, 0.6)) < 1e-3, "{x}");
    h.state_mut().show_began = true;
    h.hover_at(screen(&h, v(30.0, 10.0)));
    h.run();
    assert_eq!(h.state().tool.began_at().len(), 1);
    save_png("drift_ui_show_began.png", &mut h);
}

/// A coordinate base: moves follow the picked line, one after another, with nothing rested on, until the
/// status bar's button lets go. With smart guides off too.
#[test]
fn smoke_selection_moves_follow_the_coordinate_base() {
    use crate::commands::Command;
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut add = |a: DVec2, b: DVec2| {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        (ed.doc.add_line(a, b).unwrap(), a)
    };
    let (wall, _) = add(v(20.0, 20.0), v(60.0, 50.0));
    let (moved, a) = add(v(0.0, 0.0), v(10.0, 0.0));
    ed.commit("Lines");
    ed.selection = [wall].into();
    h.state_mut().smart_guides.on = false;
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    h.run();
    assert!(h.state().base_axes().is_some());
    save_png("drift_ui_coordinate_base.png", &mut h);
    h.state_mut().drawing.editor.selection = [moved].into();
    for n in 1..=2 {
        let now = at(&h, a);
        h.hover_at(screen(&h, now));
        h.run();
        h.key_press(Key::G);
        h.run();
        h.key_press(Key::X);
        h.run();
        assert!(
            h.state().tool.local_axes().is_none(),
            "they stay on the base"
        );
        h.hover_at(screen(&h, now + v(30.0, 5.0)));
        h.run();
        save_png("drift_ui_coordinate_base_move.png", &mut h);
        type_text(&mut h, "10");
        h.key_press(Key::Enter);
        h.run();
        let to = v(8.0, 6.0) * f64::from(n);
        assert!(at(&h, a).distance(to) < 1e-9, "{:?}", at(&h, a));
    }
    h.get_by_label("Base at 36.87°").click();
    h.run();
    assert!(h.state().base_axes().is_none());
    // Level, there is nothing to keep.
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    h.run();
    assert!(h.state().base_axes().is_none());
}

/// Move from a button, a menu or the palette follows the coordinate base just as G does: with
/// another tool in hand, and with no pointer over the canvas since the base was set or cleared.
#[test]
fn smoke_selection_move_from_a_button_follows_the_coordinate_base() {
    use crate::commands::Command;
    use drift_edit::tools::ToolKind;
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    // (Clicked, so a hair off.)
    let base = line(&mut h, v(20.0, 20.0), v(60.0, 50.0));
    let moved = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    let start = |h: &Harness<'_, DriftApp>| match h.state().drawing.editor.doc.shape(moved) {
        Some(drift_core::Shape::Line { a, .. }) => a,
        other => panic!("{other:?}"),
    };
    let ctx = h.ctx.clone();
    h.hover_at(screen(&h, v(5.0, 10.0)));
    h.run();
    let ten_along_x = |h: &mut Harness<'_, DriftApp>| {
        h.state_mut().drawing.editor.selection = [moved].into();
        h.state_mut().run_command(&ctx, Command::Move);
        h.key_press(Key::X);
        h.run();
        let [x, _] = h.state().tool.axis_dirs();
        type_text(h, "10");
        h.key_press(Key::Enter);
        h.run();
        x
    };
    // Another tool in hand as the button is pressed.
    h.state_mut().drawing.editor.selection = [base].into();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    h.state_mut().set_tool(ToolKind::Line);
    h.run();
    let x = ten_along_x(&mut h);
    assert!(x.distance(v(0.8, 0.6)) < 1e-5, "{x}");
    assert!(start(&h).distance(v(8.0, 6.0)) < 1e-5, "{}", start(&h));
    // The base cleared, then set, and Move at once.
    h.state_mut().drawing.editor.selection.clear();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    assert!(h.state().base_axes().is_none());
    assert_eq!(ten_along_x(&mut h), DVec2::X, "global again");
    h.state_mut().drawing.editor.selection = [base].into();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    let x = ten_along_x(&mut h);
    assert!(x.distance(v(0.8, 0.6)) < 1e-5, "{x}");
    assert!(start(&h).distance(v(26.0, 12.0)) < 1e-5, "{}", start(&h));
}

/// A block copy gives its own turn: turned, it slides along its own side.
#[test]
fn smoke_selection_a_turned_block_slides_along_its_own_side() {
    use crate::commands::Command;
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let l = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = [l].into();
    ed.make_block("Chair").unwrap();
    let copy = ed.doc.instances().next().unwrap().0;
    let was = *ed.doc.instance(copy).unwrap();
    ed.doc.begin();
    let turned = drift_core::Instance { angle: 90.0, ..was };
    ed.doc.set_instance(copy, turned).unwrap();
    ed.commit("Turn");
    ed.selection.clear();
    ed.selected_instances = [copy].into();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    h.hover_at(screen(&h, was.at));
    h.run();
    h.key_press(Key::G);
    h.run();
    h.key_press(Key::X);
    h.run();
    type_text(&mut h, "10");
    h.key_press(Key::Enter);
    h.run();
    let now = h.state().drawing.editor.doc.instance(copy).unwrap().at;
    assert!(now.distance(was.at + v(0.0, 10.0)) < 1e-9, "{now}");
}

/// Shift+right-click sets the coordinate base to what is under the pointer and keeps what is
/// picked; on nothing it clears it. Turned off, it opens the menu. Shift+B sets it to what is
/// picked, whatever is under the pointer, and again clears it.
#[test]
fn smoke_selection_the_coordinate_base_is_set_at_the_pointer() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let wall = line(&mut h, v(20.0, 20.0), v(60.0, 50.0));
    let moved = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    h.state_mut().drawing.editor.selection = [moved].into();
    let click = |h: &mut Harness<'_, DriftApp>, p: DVec2| {
        let pos = screen(h, p);
        h.hover_at(pos);
        h.run();
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::SHIFT,
            });
        }
        h.run();
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        h.run();
    };
    let (on, off) = (v(28.0, 26.0), v(80.0, 5.0));
    click(&mut h, on);
    assert!(h.state().base_axes().is_some());
    assert_eq!(h.state().drawing.editor.selection, [moved].into());
    assert!(h.query_by_label("Select chain").is_none(), "no menu");
    click(&mut h, off);
    assert!(h.state().base_axes().is_none(), "cleared");
    let shift_b = |h: &mut Harness<'_, DriftApp>| {
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::B);
        h.run();
    };
    // The pointer on the slanted line, the level one picked: that is global already.
    h.hover_at(screen(&h, on));
    h.run();
    shift_b(&mut h);
    assert!(h.state().base_axes().is_none(), "not what is hovered");
    h.hover_at(screen(&h, off));
    h.state_mut().drawing.editor.selection = [wall].into();
    h.run();
    shift_b(&mut h);
    assert!(h.state().base_axes().is_some());
    shift_b(&mut h);
    assert!(h.state().base_axes().is_none(), "cleared");
    h.state_mut().shift_click_base = false;
    click(&mut h, on);
    assert!(h.state().base_axes().is_none(), "the menu, as ever");
}

/// A wall's face gives the wall's own line, which lasts when its faces are made again.
#[test]
fn smoke_selection_a_walls_face_gives_its_direction() {
    use drift_edit::tools::CoordinateBase;
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-50.0, -50.0), v(500.0, 350.0));
    let centre = line(&mut h, v(0.0, 0.0), v(400.0, 300.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = [centre].into();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::WallsFromCurves);
    h.run();
    let ed = &mut h.state_mut().drawing.editor;
    let faces: Vec<_> = ed
        .doc
        .iter()
        .map(|(id, _)| id)
        .filter(|id| {
            ed.is_made(*id) && matches!(ed.doc.shape(*id), Some(drift_core::Shape::Line { .. }))
        })
        .collect();
    assert!(faces.len() >= 2, "{faces:?}");
    let mut found = 0;
    for face in faces {
        ed.hovered = Some(face);
        if let Some(CoordinateBase::Line(id)) = CoordinateBase::under_pointer(ed) {
            assert!(!ed.is_made(id));
            found += 1;
        }
    }
    assert!(found >= 2, "both long faces");
}
