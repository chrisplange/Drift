//! Picking and moving: G with a picked midpoint (#154), X / Y locks in a mouse drag (#155),
//! and areas outlined by hidden curves never picked (#153).

use drift_core::EntityId;

use super::*;

/// A line from `a` to `b`, with its end points.
fn line(h: &mut Harness<'_, DriftApp>, a: DVec2, b: DVec2) -> (EntityId, EntityId, EntityId) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let (pa, pb) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let l = ed.doc.add_line(pa, pb).unwrap();
    ed.commit("Line");
    (l, pa, pb)
}

fn at(h: &Harness<'_, DriftApp>, p: EntityId) -> DVec2 {
    h.state().drawing.editor.doc.point(p).unwrap()
}

/// Show the drawing from `min` to `max`, without grid snapping (pointer offsets are exact).
fn view(h: &mut Harness<'_, DriftApp>, min: DVec2, max: DVec2) {
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds { min, max });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
}

#[test]
fn g_moves_a_line_picked_by_its_midpoint() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (l, a, b) = line(&mut h, v(0.0, 0.0), v(40.0, 20.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    // Picked by its midpoint, nothing else.
    click_world(&mut h, v(20.0, 10.0));
    assert_eq!(h.state().drawing.editor.selected_midpoints, [l].into());
    assert!(h.state().drawing.editor.selection.is_empty());
    // G: the line follows the pointer from its midpoint; a click places it.
    h.hover_at(screen(&h, v(20.0, 10.0)));
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal(), "a move began");
    h.hover_at(screen(&h, v(35.0, -5.0)));
    h.run();
    click_world(&mut h, v(35.0, -5.0));
    let (pa, pb) = (at(&h, a), at(&h, b));
    let moved = pa - v(0.0, 0.0);
    assert!(moved.distance(v(15.0, -15.0)) < 0.5, "{moved:?}");
    assert!(
        (pb - v(40.0, 20.0)).distance(moved) < 1e-9,
        "both ends, rigidly"
    );
    // G, X, a typed 12, Enter: exactly 12 along X.
    h.state_mut().drawing.editor.selected_midpoints = [l].into();
    h.state_mut().drawing.editor.selection.clear();
    h.hover_at(screen(&h, v(40.0, 0.0)));
    h.run();
    h.key_press(Key::G);
    h.run();
    h.hover_at(screen(&h, v(45.0, 3.0)));
    h.run();
    h.key_press(Key::X);
    h.run();
    type_text(&mut h, "12");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(at(&h, a), pa + v(12.0, 0.0));
    assert_eq!(at(&h, b), pb + v(12.0, 0.0));
    // One undo step each.
    h.state_mut().undo();
    assert_eq!(at(&h, a), pa);
}

#[test]
fn x_or_y_locks_a_mouse_drag_to_an_axis() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (_, a, b) = line(&mut h, v(0.0, 0.0), v(40.0, 20.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    // Drag the end point; X halfway through locks it to the X axis.
    let from = screen(&h, v(40.0, 20.0));
    let mid = screen(&h, v(48.0, 26.0));
    let to = screen(&h, v(55.0, 31.0));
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
    assert!(
        h.state().tool.axis_lock().is_some(),
        "locked, with the guide"
    );
    assert!(
        h.state().tool.hint().contains("X locked"),
        "{}",
        h.state().tool.hint()
    );
    for k in 1..=3 {
        h.hover_at(mid + (to - mid) * (k as f32 / 3.0));
        h.run();
    }
    save_png("drift_ui_drag_axis_locked.png", &mut h);
    button(&h, to, false);
    h.run();
    let end = at(&h, b);
    assert_eq!(end.y, 20.0, "only x changed");
    assert!((end.x - 55.0).abs() < 0.5, "{end:?}");
    assert_eq!(at(&h, a), v(0.0, 0.0));
    // Y, then X again unlocks: a drag that ends free.
    h.state_mut().undo();
    assert_eq!(at(&h, b), v(40.0, 20.0));
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    h.hover_at(mid);
    h.run();
    h.key_press(Key::Y);
    h.run();
    h.hover_at(to);
    h.run();
    assert_eq!(at(&h, b).x, 40.0, "Y locked: only y changes");
    h.key_press(Key::Y);
    h.run();
    assert!(h.state().tool.axis_lock().is_none(), "unlocked");
    h.hover_at(to + egui::vec2(1.0, 0.0));
    h.run();
    button(&h, to + egui::vec2(1.0, 0.0), false);
    h.run();
    assert!(at(&h, b).x > 50.0 && at(&h, b).y > 25.0, "{:?}", at(&h, b));
    // Locked, a typed distance and Enter place it exactly.
    h.state_mut().undo();
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    h.hover_at(mid);
    h.run();
    h.key_press(Key::X);
    h.run();
    type_text(&mut h, "7");
    h.key_press(Key::Enter);
    h.run();
    button(&h, mid, false);
    h.run();
    assert_eq!(at(&h, b), v(47.0, 20.0));
    assert!(!h.state().tool.is_busy());
}

#[test]
fn an_area_outlined_by_hidden_curves_is_not_picked() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    // A rectangle on layer 0, a line on layer B away from it.
    let sides: Vec<EntityId> = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.change_rules(|r| r.regions_need_fill = false);
        ed.doc.begin();
        let p =
            [v(0.0, 0.0), v(40.0, 0.0), v(40.0, 30.0), v(0.0, 30.0)].map(|q| ed.doc.add_point(q));
        let sides = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        ed.commit("Rectangle");
        sides
    };
    let (shelf, sa, sb) = line(&mut h, v(60.0, 10.0), v(90.0, 10.0));
    let b = h.state_mut().drawing.editor.add_layer("B");
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        for id in [shelf, sa, sb] {
            ed.doc.set_entity_layer(id, b).unwrap();
        }
        ed.commit("To B");
    }
    view(&mut h, v(-10.0, -10.0), v(100.0, 40.0));
    let picked = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        (ed.selected_region.is_some(), ed.selection.len())
    };
    // Everything shown: a click inside the rectangle picks its area (and outline).
    click_world(&mut h, v(20.0, 15.0));
    assert_eq!(picked(&h), (true, 4));
    assert!(h.state_mut().drawing.editor.region().is_some());
    h.key_press(Key::Escape);
    h.run();
    // B isolated: the rectangle is hidden, and a click there picks nothing.
    let before = h.state_mut().drawing.editor.isolate_layer(b);
    h.run();
    click_world(&mut h, v(20.0, 15.0));
    assert_eq!(picked(&h), (false, 0));
    // Nor when its layer is hidden the usual way.
    h.state_mut()
        .drawing
        .editor
        .set_layers_visible(&before, "End isolate");
    let zero = h.state().drawing.editor.doc.layer_of(sides[0]).clone();
    let layer0 = h
        .state()
        .drawing
        .editor
        .doc
        .layers()
        .find(|(_, l)| **l == zero)
        .map(|(id, _)| id)
        .unwrap();
    h.state_mut()
        .drawing
        .editor
        .set_layers_visible(&[(layer0, false)], "Hide");
    h.run();
    click_world(&mut h, v(20.0, 15.0));
    assert_eq!(picked(&h), (false, 0));
    // A picked area whose layer is hidden afterwards isn't highlighted (or moved) either.
    h.state_mut()
        .drawing
        .editor
        .set_layers_visible(&[(layer0, true)], "Show");
    h.run();
    click_world(&mut h, v(20.0, 15.0));
    assert_eq!(picked(&h), (true, 4));
    h.state_mut()
        .drawing
        .editor
        .set_layers_visible(&[(layer0, false)], "Hide");
    assert!(h.state_mut().drawing.editor.region().is_none());
}

/// Pick line `l` by its midpoint at `mid` and press G with the pointer at `from`.
fn press_g(h: &mut Harness<'_, DriftApp>, mid: DVec2, from: DVec2) {
    click_world(h, mid);
    h.hover_at(screen(h, from));
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal(), "a move began");
}

#[test]
fn g_grabs_freely_with_the_base_point_preference_off() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (_, a, _) = line(&mut h, v(0.0, 0.0), v(40.0, 20.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    assert!(!h.state().g_base_point, "off by default");
    press_g(&mut h, v(20.0, 10.0), v(20.0, 10.0));
    // The line follows the pointer at once.
    h.hover_at(screen(&h, v(30.0, -5.0)));
    h.run();
    assert!(at(&h, a).distance(v(10.0, -15.0)) < 0.5, "{:?}", at(&h, a));
    click_world(&mut h, v(30.0, -5.0));
    assert!(!h.state().tool.is_modal());
    assert!(at(&h, a).distance(v(10.0, -15.0)) < 0.5, "{:?}", at(&h, a));
}

#[test]
fn g_picks_a_base_point_first_with_the_preference_on() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (_, a, b) = line(&mut h, v(0.0, 0.0), v(40.0, 20.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    h.state_mut().g_base_point = true;
    press_g(&mut h, v(20.0, 10.0), v(20.0, 10.0));
    // Nothing moves until the base point is picked.
    h.hover_at(screen(&h, v(30.0, -5.0)));
    h.run();
    assert_eq!(at(&h, a), v(0.0, 0.0));
    // Base point: the line's end (snapped), then the destination.
    click_world(&mut h, v(0.3, 0.2));
    assert!(
        h.state().tool.is_modal(),
        "still moving after the base point"
    );
    assert_eq!(at(&h, a), v(0.0, 0.0));
    h.hover_at(screen(&h, v(25.0, -15.0)));
    h.run();
    click_world(&mut h, v(25.0, -15.0));
    assert!(!h.state().tool.is_modal());
    let moved = at(&h, a);
    assert!(moved.distance(v(25.0, -15.0)) < 0.5, "{moved:?}");
    assert!((at(&h, b) - v(40.0, 20.0)).distance(moved) < 1e-9);

    // Esc while picking the base point leaves everything as it was.
    let (pa, pb) = (at(&h, a), at(&h, b));
    let mid = (pa + pb) / 2.0;
    press_g(&mut h, mid, mid);
    h.hover_at(screen(&h, mid + v(10.0, 10.0)));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().tool.is_modal(), "Esc cancels");
    assert_eq!((at(&h, a), at(&h, b)), (pa, pb));
}

/// A modal move (G) carries on past the canvas's edge: the pointer is put back at the other
/// side and the move goes on as if it had kept going (Blender's continuous grab); out over a
/// panel the move doesn't stop either.
#[test]
fn g_carries_on_past_the_canvas_edge() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (l, a, _) = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    h.state_mut().drawing.editor.selection = [l].into();
    let canvas = h.state().drawing.view.canvas_rect;
    let y = screen(&h, v(5.0, 0.0)).y;
    let from = egui::pos2(canvas.center().x, y);
    h.hover_at(from);
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal());
    let world_x = |h: &Harness<'_, DriftApp>, x: f32| {
        let map = crate::overlay::ScreenMap {
            rect: h.state().drawing.view.canvas_rect,
            camera: h.state().drawing.view.camera,
        };
        map.to_world(egui::pos2(x, y)).x
    };
    let was = at(&h, a).x;
    // To the right edge: the cursor is put back at the left (here, the test moves it there,
    // as the system would).
    let edge = canvas.right() - 1.0;
    h.hover_at(egui::pos2(edge, y));
    h.run();
    let moved = at(&h, a).x - was;
    let expected = world_x(&h, edge) - world_x(&h, from.x);
    assert!((moved - expected).abs() < 0.5, "{moved} vs {expected}");
    let back = egui::pos2(canvas.left() + 15.0, y);
    h.hover_at(back);
    h.run();
    assert!(
        (at(&h, a).x - was - expected).abs() < 0.5,
        "no jump when the cursor is put back"
    );
    // On 40 more points: the line carries on past where the edge was.
    h.hover_at(back + egui::vec2(40.0, 0.0));
    h.run();
    let on = world_x(&h, edge + 40.0) - world_x(&h, from.x);
    assert!(
        (at(&h, a).x - was - on).abs() < 0.5,
        "carried on past the edge"
    );
    assert!(h.state().tool.is_modal(), "still moving");
    // Flicked out over the side panel in one move: the move goes on, still modal.
    h.hover_at(egui::pos2(canvas.right() + 120.0, y));
    h.run();
    assert!(h.state().tool.is_modal(), "a panel doesn't stop it");
    assert!(at(&h, a).x - was > on, "it went on to the right");
    h.key_press(Key::Escape);
    h.run();
    assert!((at(&h, a).x - was).abs() < 1e-9, "Esc puts it back");
}

/// A mouse drag of the selection carries on past the canvas's edge too, and ends where the
/// carried-on pointer is.
#[test]
fn a_drag_move_carries_on_past_the_canvas_edge() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (l, a, _) = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    h.state_mut().drawing.editor.selection = [l].into();
    let canvas = h.state().drawing.view.canvas_rect;
    let grip = screen(&h, v(3.0, 0.0));
    let world_x = |h: &Harness<'_, DriftApp>, x: f32| {
        let map = crate::overlay::ScreenMap {
            rect: h.state().drawing.view.canvas_rect,
            camera: h.state().drawing.view.camera,
        };
        map.to_world(egui::pos2(x, grip.y)).x
    };
    let was = at(&h, a).x;
    h.hover_at(grip);
    h.run();
    button(&h, grip, true);
    h.run();
    for x in [grip.x + 20.0, canvas.right() - 1.0] {
        h.hover_at(egui::pos2(x, grip.y));
        h.run();
    }
    let back = egui::pos2(canvas.left() + 15.0, grip.y);
    h.hover_at(back);
    h.run();
    let end = back + egui::vec2(30.0, 0.0);
    h.hover_at(end);
    h.run();
    button(&h, end, false);
    h.run();
    let expected = world_x(&h, canvas.right() - 1.0 + 30.0) - world_x(&h, grip.x);
    let moved = at(&h, a).x - was;
    assert!((moved - expected).abs() < 1.0, "{moved} vs {expected}");
    assert!(!h.state().tool.is_busy(), "the drag ended");
}

/// Round again and again: three times to the left, then four to the right, with a mouse that
/// has always moved on from where the cursor was put by the time it is read (as a real one
/// has); then out of the window at the left, past the rail, and back in at the right.
#[test]
fn g_goes_round_again_and_again_left_then_right() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let (l, a, _) = line(&mut h, v(0.0, 0.0), v(10.0, 0.0));
    view(&mut h, v(-30.0, -30.0), v(90.0, 60.0));
    h.state_mut().drawing.editor.selection = [l].into();
    let canvas = h.state().drawing.view.canvas_rect;
    let y = screen(&h, v(5.0, 0.0)).y;
    let from = egui::pos2(canvas.center().x, y);
    h.hover_at(from);
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal());
    let per_point = {
        let map = screen_map(&h);
        map.to_world(egui::pos2(1.0, y)).x - map.to_world(egui::pos2(0.0, y)).x
    };
    let was = at(&h, a).x;
    // Where the real cursor is, and how far the mouse has gone in all.
    let mut real = from.x;
    let mut gone = 0.0_f32;
    let check = |h: &Harness<'_, DriftApp>, gone: f32, what: &str| {
        let moved = at(h, a).x - was;
        let expected = f64::from(gone) * per_point;
        assert!(
            (moved - expected).abs() < 0.5,
            "{what}: {moved} vs {expected}"
        );
        assert!(h.state().tool.is_modal(), "{what}: still moving");
    };
    for (dir, rounds) in [(-1.0_f32, 3), (1.0, 4)] {
        for round in 0..rounds {
            let what = format!("{} round {round}", if dir < 0.0 { "left" } else { "right" });
            let edge = if dir < 0.0 {
                canvas.left() + 1.0
            } else {
                canvas.right() - 1.0
            };
            gone += edge - real;
            h.hover_at(egui::pos2(edge, y));
            h.run();
            check(&h, gone, &format!("{what}, at the edge"));
            // Put back at the other side (15 points in), and already 25 on from there.
            let put = if dir < 0.0 {
                canvas.right() - 15.0
            } else {
                canvas.left() + 15.0
            };
            real = put + dir * 25.0;
            gone += dir * 25.0;
            h.hover_at(egui::pos2(real, y));
            h.run();
            check(&h, gone, &format!("{what}, put back"));
        }
    }
    // A quick move left from near the rail: seen once more, then out of the window.
    let near = canvas.left() + 60.0;
    gone += near - real;
    h.hover_at(egui::pos2(near, y));
    h.run();
    let last = canvas.left() + 20.0;
    gone += last - near;
    h.event(Event::PointerMoved(egui::pos2(last, y)));
    h.event(Event::PointerGone);
    h.run();
    check(&h, gone, "out of the window");
    h.run();
    check(&h, gone, "held while it is out");
    // Brought back in at the right, and 30 on to the left.
    gone -= 30.0;
    h.hover_at(egui::pos2(canvas.right() - 15.0 - 30.0, y));
    h.run();
    check(&h, gone, "back in at the right");
    h.key_press(Key::Escape);
    h.run();
    assert!((at(&h, a).x - was).abs() < 1e-9, "Esc puts it back");
}

/// G, then B: the centroid of what is picked is marked, and a click there makes it the base.
#[test]
fn the_centroid_is_marked_and_picked_as_the_base_point() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let corners = [v(0.0, 0.0), v(60.0, 0.0), v(0.0, 30.0)].map(|p| ed.doc.add_point(p));
    let sides: Vec<_> = (0..3)
        .map(|i| ed.doc.add_line(corners[i], corners[(i + 1) % 3]).unwrap())
        .collect();
    ed.commit("Triangle");
    ed.selection = sides.into_iter().collect();
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: v(-10.0, -10.0),
        max: v(70.0, 40.0),
    });
    h.run();
    h.run();
    let at = |h: &mut Harness<'_, DriftApp>, p: DVec2| {
        let to = screen(h, p);
        h.hover_at(to);
        h.run();
        to
    };
    at(&mut h, v(58.0, 2.0));
    h.key_press(Key::G);
    h.run();
    h.key_press(Key::B);
    h.run();
    at(&mut h, v(40.0, 25.0));
    save_png("drift_ui_centroid_mark.png", &mut h);
    let to = at(&mut h, v(20.2, 10.1));
    save_png("drift_ui_centroid_snap.png", &mut h);
    let snap = h.state().drawing.view.pointer.unwrap().snap.unwrap();
    assert!(snap.at.distance(v(20.0, 10.0)) < 1e-9);
    button(&h, to, true);
    button(&h, to, false);
    h.run();
    assert!(matches!(
        h.state().tool.overlay(),
        Some(drift_edit::tools::Overlay::Move { base, to: Some(_) }) if base.distance(v(20.0, 10.0)) < 1e-9
    ));
}
