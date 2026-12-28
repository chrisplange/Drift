//! Drawing: a loop closed onto its start keeps the closing side's direction relation (#204),
//! and the snap marker shows what a click will use, with an axis lock too (#200).

use drift_core::Constraint;
use drift_geom::SnapKind;

use super::*;

use drift_edit::editor::GuideKind;

/// Hover `p` and run, so the canvas works out the pointer there.
fn hover_world(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let pos = screen(h, p);
    h.hover_at(pos);
    h.run();
}

/// A rectangle drawn side by side with the Line tool, closed by clicking its start again:
/// the closing side gets its Horizontal relation like the others (the end-point snap used to
/// replace it), the HUD says so before the click, and changing the height keeps all four sides
/// level and plumb.
#[test]
fn smoke_drawing_closing_a_loop_keeps_its_direction_relation() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(60.0, 50.0));
    let before = ids(&h);
    h.key_press(Key::L);
    h.run();
    for p in [v(0.0, 0.0), v(0.0, 30.0), v(40.0, 30.0), v(40.0, 0.0)] {
        click_world(&mut h, p);
    }
    // On the start point: the end-point snap, and the relation the side will get.
    hover_world(&mut h, v(0.0, 0.0));
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert_eq!(p.snap.map(|s| s.kind), Some(SnapKind::Endpoint));
    assert_eq!(
        p.auto_relation(),
        Some(GuideKind::Horizontal),
        "Endpoint · Horizontal"
    );
    click_world(&mut h, v(0.0, 0.0));
    h.key_press(Key::Escape);
    h.run();
    let sides = curves(&h, &added(&h, &before));
    assert_eq!(sides.len(), 4, "a closed loop of four sides");
    let doc = &h.state().drawing.editor.doc;
    let count = |f: fn(&Constraint) -> bool| doc.constraints().filter(|(_, c)| f(c)).count();
    assert_eq!(count(|c| matches!(c, Constraint::Horizontal { .. })), 2);
    assert_eq!(count(|c| matches!(c, Constraint::Vertical { .. })), 2);
    assert_eq!(
        h.state().drawing.editor.out.notice,
        None,
        "nothing was left out"
    );
    save_png("drift_smoke_closed_loop.png", &mut h);

    // A height on the right side: the bottom stays level.
    let right = sides[2];
    let (a, b) = ends(&h, right);
    let ed = &mut h.state_mut().drawing.editor;
    let id = ed
        .add_constraints("Length", &[Constraint::Distance { a, b, value: 30.0 }])
        .unwrap()[0];
    ed.set_dimension(id, 45.0).unwrap();
    h.run();
    for side in &sides {
        let (a, b) = ends(&h, *side);
        let (p, q) = (at(&h, a), at(&h, b));
        assert!(
            (p.x - q.x).abs() < 1e-9 || (p.y - q.y).abs() < 1e-9,
            "every side still level or plumb: {p} {q}"
        );
    }
}

/// With X locked, hovering an end point off the axis marks it and the point on the axis the
/// click will use (the lock used to drop the snap, leaving no marker); in every draw tool an
/// end point hovered shows its marker.
#[test]
fn smoke_drawing_snap_markers_show_with_an_axis_lock() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(60.0, 50.0));
    // Something to snap to: a line from (30, 10) to (30, 25).
    let before = ids(&h);
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, v(30.0, 10.0));
    click_world(&mut h, v(30.0, 25.0));
    h.key_press(Key::Escape);
    h.run();
    let line = curves(&h, &added(&h, &before))[0];
    let (low, high) = ends(&h, line);
    let (low, high) = (at(&h, low), at(&h, high));
    // A new line from the origin, locked to X.
    click_world(&mut h, v(0.0, 0.0));
    h.key_press(Key::X);
    h.run();
    let start = h.state().tool.snap_from().expect("the line started");
    hover_world(&mut h, low);
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert_eq!(p.snap, None, "the lock decides where the point goes");
    assert_eq!(
        p.overridden.map(|s| (s.kind, s.at)),
        Some((SnapKind::Endpoint, low)),
        "the end point it lines up with is marked"
    );
    assert_eq!(
        p.pos(),
        v(low.x, start.y),
        "and the click lands on the axis below it"
    );
    save_png("drift_smoke_snap_with_x_lock.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();

    for tool in [
        ToolKind::Line,
        ToolKind::Rectangle,
        ToolKind::Pen,
        ToolKind::Arc,
    ] {
        h.state_mut().set_tool(tool);
        h.run();
        hover_world(&mut h, high);
        let p = h.state().drawing.view.pointer.expect("a pointer");
        assert_eq!(
            p.snap.map(|s| (s.kind, s.at)),
            Some((SnapKind::Endpoint, high)),
            "{tool:?}"
        );
    }

    // The centre-point arc ends on its circle: an end point off it is marked, with where the
    // click lands, on the circle toward it.
    h.state_mut().set_tool(ToolKind::Arc);
    h.run();
    click_world(&mut h, v(0.0, 0.0));
    click_world(&mut h, v(10.0, 0.0));
    hover_world(&mut h, high);
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert_eq!(p.snap, None, "the arc's circle decides where it ends");
    assert_eq!(
        p.overridden.map(|s| (s.kind, s.at)),
        Some((SnapKind::Endpoint, high))
    );
    let landing = p.pos();
    assert!(
        (landing.length() - 10.0).abs() < 0.05,
        "on the circle: {landing}"
    );
    assert!(
        landing.normalize().dot(high.normalize()) > 0.9999,
        "toward the end point: {landing}"
    );
    save_png("drift_smoke_arc_snap_off_circle.png", &mut h);
}

/// #222: trimming a circle that one line ends inside (crossed once) is refused with what is
/// wrong and what to do: it must be crossed in two places, it's crossed in 1, use Delete.
/// Hovering it rings the one crossing; nothing changes.
#[test]
fn smoke_drawing_trimming_a_circle_crossed_once_says_why() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-40.0, -40.0), v(40.0, 40.0));
    let c = circle(&mut h, DVec2::ZERO, 10.0);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(v(0.0, -30.0));
        let b = ed.doc.add_point(v(0.0, -4.0));
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
    }
    h.run();
    let before = positions(&h);
    let depth = h.state().drawing.editor.history.undo_depth();
    h.key_press(Key::T);
    h.run();
    hover_world(&mut h, v(0.0, 10.0));
    let rings: Vec<DVec2> = h
        .state()
        .tool
        .editor_preview(&h.state().drawing.editor)
        .iter()
        .filter_map(|item| match item.shape {
            drift_core::Shape::Circle { center, .. } => Some(center),
            _ => None,
        })
        .collect();
    assert_eq!(rings.len(), 1, "the one crossing ringed");
    assert!(rings[0].distance(v(0.0, -10.0)) < 1e-6, "{rings:?}");
    click_world(&mut h, v(0.0, 10.0));
    let said = status(&h);
    assert!(
        said.contains(
            "a circle must be crossed in two places to trim a piece; it's crossed in 1 here"
        ) && said.contains("Use Delete to remove it all"),
        "{said}"
    );
    assert!(h.state().drawing.editor.doc.contains(c));
    assert_eq!(positions(&h), before, "nothing changed");
    assert_eq!(
        h.state().drawing.editor.history.undo_depth(),
        depth,
        "no step"
    );
}

/// A right-click that wobbles on the way (pressed, moved past the click distance, released)
/// still finishes a line chain, and leaves the view where it was: the right button doesn't
/// pan.
#[test]
fn smoke_drawing_a_wobbly_right_click_finishes_without_panning() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(60.0, 50.0));
    h.key_press(Key::L);
    h.run();
    for p in [v(0.0, 0.0), v(30.0, 0.0)] {
        click_world(&mut h, p);
    }
    assert!(h.state().tool.is_busy(), "mid-chain");
    let origin = screen(&h, v(0.0, 0.0));
    let from = screen(&h, v(30.0, 20.0));
    let to = from + egui::vec2(25.0, 15.0);
    h.hover_at(from);
    h.run();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: EguiModifiers::NONE,
    });
    h.run();
    h.hover_at(to);
    h.run();
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: EguiModifiers::NONE,
    });
    h.run();
    assert!(!h.state().tool.is_busy(), "the chain finished");
    let moved = screen(&h, v(0.0, 0.0)) - origin;
    assert!(moved.length() < 0.5, "the view didn't pan: moved {moved:?}");
}

/// With grid snap on, a guide from a point off the grid takes the point off it too: the HUD
/// marks where the click lands, not the grid point.
#[test]
fn smoke_drawing_the_marker_is_where_the_click_lands_with_grid_snap() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    h.key_press(Key::L);
    h.run();
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(v(40.3, 0.0));
    ed.commit("Point");
    h.run();
    // Rested on, it is a source.
    hover_world(&mut h, v(40.2, 0.1));
    h.run_steps(4);
    h.state_mut().grid_snap = true;
    h.run();
    hover_world(&mut h, v(40.1, 50.0));
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert_eq!(p.pos(), v(40.3, 50.0), "on the guide and the grid line");
    assert_eq!(h.state().snap_mark().map(|(at, _)| at), Some(v(40.3, 50.0)));
    // On the grid alone, its own mark.
    hover_world(&mut h, v(60.1, 50.1));
    assert_eq!(
        h.state().snap_mark(),
        Some((v(60.0, 50.0), Some(SnapKind::Grid)))
    );
}

/// Passing over a point starts no guide; resting on it does, until the line is cancelled.
#[test]
fn smoke_drawing_guides_start_from_points_rested_on() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let end = v(50.0, 20.0);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(v(30.0, 10.0));
    let b = ed.doc.add_point(end);
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    h.run();
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, v(0.0, 50.0));
    // One frame on the point, then away.
    let (on, off) = (screen(&h, end), screen(&h, v(end.x + 0.2, 60.0)));
    h.hover_at(on);
    h.step();
    h.hover_at(off);
    h.step();
    assert!(h.state().drawing.guide_sources.is_empty());
    h.hover_at(on);
    h.run_steps(5);
    assert_eq!(h.state().drawing.guide_sources.iter().count(), 1);
    h.hover_at(off);
    h.run();
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert_eq!(p.pos().x, end.x, "plumb with it");
    while h.state().tool.is_busy() {
        h.key_press(Key::Escape);
        h.run();
    }
    assert!(h.state().drawing.guide_sources.is_empty(), "cancelled");
}

/// A level line near a slanted one ends where the two meet, on both.
#[test]
fn smoke_drawing_a_level_line_stops_on_the_line_it_meets() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(v(50.0, 0.0));
    let b = ed.doc.add_point(v(80.0, 60.0));
    let wall = ed.doc.add_line(a, b).unwrap();
    ed.commit("Wall");
    h.run();
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, v(0.0, 40.0));
    hover_world(&mut h, v(69.6, 40.5));
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert!(p.pos().distance(v(70.0, 40.0)) < 1e-9, "{:?}", p.pos());
    assert_eq!(p.snap.and_then(|s| s.entity), Some(wall));
    click_world(&mut h, v(69.6, 40.5));
    let doc = &h.state().drawing.editor.doc;
    let has = |f: &dyn Fn(&Constraint) -> bool| doc.constraints().any(|(_, c)| f(c));
    assert!(has(&|c| matches!(c, Constraint::Horizontal { .. })));
    assert!(has(
        &|c| matches!(c, Constraint::PointOnCurve { curve, .. } if *curve == wall)
    ));
    assert_eq!(doc.point(a).unwrap(), v(50.0, 0.0), "the wall stays put");
    assert_eq!(doc.point(b).unwrap(), v(80.0, 60.0));
}

/// Rested on, two slanted lines that don't reach each other show where they would meet, and a
/// click lands there.
#[test]
fn smoke_drawing_two_lines_rested_on_give_where_they_would_meet() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    for (a, b) in [(v(0.0, 0.0), v(20.0, 20.0)), (v(90.0, 10.0), v(70.0, 20.0))] {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(a, b).unwrap();
    }
    ed.commit("Lines");
    h.run();
    h.key_press(Key::L);
    h.run();
    for on in [v(6.0, 6.0), v(85.0, 12.5)] {
        hover_world(&mut h, on);
        h.run_steps(5);
    }
    assert_eq!(h.state().drawing.guide_sources.lines().count(), 2);
    // y = x and y = 55 - x / 2.
    let meet = v(110.0 / 3.0, 110.0 / 3.0);
    hover_world(&mut h, meet + v(0.4, -0.3));
    let p = h.state().drawing.view.pointer.expect("a pointer");
    assert!(p.pos().distance(meet) < 1e-9, "{:?}", p.pos());
    assert!(p.at_intersection(), "marked");
    // Its ring closes in once: moving about inside it doesn't start that again.
    let reached = |h: &Harness<'_, DriftApp>| {
        let id = egui::Id::new("intersection_reached");
        h.ctx
            .data(|d| d.get_temp::<(DVec2, f64)>(id))
            .expect("marked")
            .1
    };
    let since = reached(&h);
    for off in [v(0.2, 0.1), v(-0.7, 0.3), v(0.1, -0.9), v(0.9, 0.2)] {
        hover_world(&mut h, meet + off);
        assert_eq!(reached(&h), since, "still the same one at {off}");
    }
}

/// Off, no smart guide shows while drawing or moving, the switch is kept across a restart, and
/// its keys are F11 and Ctrl+U in the AutoCAD and Illustrator sets.
#[test]
fn smoke_drawing_smart_guides_turn_off_and_stay_off() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let before = ids(&h);
    rectangle(&mut h, v(40.0, 10.0), v(60.0, 20.0), Fill::No);
    let sides = curves(&h, &added(&h, &before));
    rectangle(&mut h, v(0.0, 40.0), v(10.0, 50.0), Fill::No);
    let toggle = |h: &mut Harness<'_, DriftApp>| {
        let ctx = h.ctx.clone();
        h.state_mut().run_command(
            &ctx,
            crate::commands::Command::Toggle(crate::commands::ViewFlag::SmartGuides),
        );
        h.run();
    };
    for on in [true, false] {
        if !on {
            toggle(&mut h);
        }
        assert_eq!(h.state().smart_guides.on, on);
        // Drawing, after resting on a corner and a side.
        h.key_press(Key::L);
        h.run();
        for rest in [v(60.0, 20.0), v(45.0, 10.0)] {
            hover_world(&mut h, rest);
            h.run_steps(5);
        }
        assert_eq!(h.state().drawing.guide_sources.is_empty(), !on);
        hover_world(&mut h, v(60.3, 60.0));
        let p = h.state().drawing.view.pointer.expect("a pointer");
        assert_eq!(p.guide.is_some(), on);
        h.key_press(Key::Escape);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        // Moving beside the other box.
        h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
        hover_world(&mut h, v(52.0, 13.0));
        h.key_press(Key::G);
        h.run();
        hover_world(&mut h, v(52.0, 43.3));
        let p = h.state().drawing.view.pointer.expect("a pointer");
        assert_eq!(p.objects[1].is_some(), on);
        h.key_press(Key::Escape);
        h.run();
    }
    let saved = h.state().view_prefs();
    toggle(&mut h);
    assert!(h.state().smart_guides.on);
    h.state_mut().apply_view_prefs(&saved);
    assert!(!h.state().smart_guides.on, "kept");
    assert!(h.state().smart_guides.points && h.state().smart_guides.objects);
}

/// With a coordinate base set, X goes along it while drawing, whose axes stay lit; the line gets
/// a Parallel relation to it with automatic relations on.
#[test]
fn smoke_drawing_x_goes_along_the_coordinate_base() {
    use crate::commands::Command;
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -20.0), v(100.0, 70.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ends = [v(20.0, 20.0), v(60.0, 50.0)].map(|p| ed.doc.add_point(p));
    let base = ed.doc.add_line(ends[0], ends[1]).unwrap();
    ed.commit("Line");
    let ctx = h.ctx.clone();
    h.state_mut().drawing.editor.selection = [base].into();
    h.state_mut().run_command(&ctx, Command::CoordinateBase);
    h.run();
    for (relate, from) in [(true, v(20.0, 0.0)), (false, v(50.0, 0.0))] {
        let ed = &mut h.state_mut().drawing.editor;
        ed.prefs.auto_relations = relate;
        let related = ed.doc.constraints().count();
        let before = ids(&h);
        h.key_press(Key::L);
        h.run();
        hover_world(&mut h, from);
        click_world(&mut h, from);
        h.key_press(Key::X);
        h.run();
        hover_world(&mut h, from + v(20.0, 4.0));
        let tool = &h.state().tool;
        assert!(tool.follows_base() && tool.axis_lock().is_some());
        save_png("drift_ui_coordinate_base_line.png", &mut h);
        type_text(&mut h, "25");
        h.key_press(Key::Enter);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        let drawn = curves(&h, &added(&h, &before));
        let [new] = drawn[..] else {
            panic!("{drawn:?}")
        };
        let doc = &h.state().drawing.editor.doc;
        let Some(drift_core::Shape::Line { a, b }) = doc.shape(new) else {
            panic!("not a line")
        };
        assert!((b - a).distance(v(20.0, 15.0)) < 1e-6, "{:?}", b - a);
        let parallel = doc
            .constraints()
            .skip(related)
            .any(|(_, c)| matches!(c, Constraint::Parallel { a, b } if (*a, *b) == (new, base)));
        assert_eq!(parallel, relate);
    }
}
