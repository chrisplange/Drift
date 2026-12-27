//! The quick-constrain bar (the relations and dimensions that fit what is picked, on a bar
//! at the foot of the canvas), the message that keeps clear of it, and the hint on an empty
//! canvas.

use super::*;
use crate::app::quick_bar;
use drift_core::{Constraint, EntityId};

/// Two slanted lines that aren't parallel, well clear of the foot of the canvas, both picked.
fn two_lines(h: &mut Harness<'_, DriftApp>) -> [EntityId; 2] {
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ends = [
        (v(-40.0, 10.0), v(0.0, 25.0)),
        (v(-40.0, -10.0), v(10.0, -5.0)),
    ];
    let lines = ends.map(|(a, b)| {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(a, b).expect("a line")
    });
    ed.commit("two lines");
    ed.selection = lines.into_iter().collect();
    h.run();
    h.run();
    lines
}

fn constraints(h: &Harness<'_, DriftApp>) -> Vec<Constraint> {
    let doc = &h.state().drawing.editor.doc;
    doc.constraints().map(|(_, c)| *c).collect()
}

/// Where the bar was drawn on the last frame, if it was.
fn bar(h: &Harness<'_, DriftApp>) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(quick_bar::rect_id()))
}

fn toast(h: &Harness<'_, DriftApp>) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(crate::overlay::toast_rect_id()))
}

fn shows(h: &Harness<'_, DriftApp>) -> bool {
    h.query_by_label("Constrain: Parallel").is_some()
}

/// Where the picked curves show on the canvas: the box round them all.
fn picks(h: &Harness<'_, DriftApp>) -> egui::Rect {
    let map = screen_map(h);
    let ed = &h.state().drawing.editor;
    ed.selection
        .iter()
        .filter_map(|id| ed.doc.shape(*id))
        .map(|shape| shape.bounds())
        .map(|b| egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max)))
        .reduce(|a, b| a.union(b))
        .expect("something is picked")
}

#[test]
fn the_bar_shows_under_two_picked_lines_and_at_the_foot_when_they_are_out_of_view() {
    let Some(mut h) = harness() else { return };
    assert!(!shows(&h) && bar(&h).is_none(), "nothing is picked");
    two_lines(&mut h);
    let canvas = h.state().drawing.view.canvas_rect;
    let at = bar(&h).expect("the bar shows");
    assert!(canvas.contains_rect(at), "{at:?} in {canvas:?}");
    assert_eq!(at.height(), quick_bar::HEIGHT);
    // Where the work is: centred under what is picked, a little clear of it. (The bar is
    // as wide as it was measured to be before it was placed, so it is centred exactly.)
    let picked = picks(&h);
    assert!(canvas.contains_rect(picked));
    assert!(
        (at.top() - (picked.bottom() + quick_bar::NEAR)).abs() <= 1.0,
        "{at:?} under {picked:?}"
    );
    assert!(
        (at.center().x - picked.center().x).abs() <= 1.0,
        "{at:?} under {picked:?}"
    );
    // The same at both ends: 12 from the bar's edge to the caption, and to the last chip.
    let last = h.get_by_label("Dimension: Angle").rect();
    assert!(
        (at.right() - last.right() - 12.0).abs() <= 0.5,
        "{last:?} in {at:?}"
    );
    // Each relation has a tile of its own to point at, 28 by 26.
    let tile = h.get_by_label("Constrain: Parallel").rect();
    assert_eq!(tile.size(), egui::vec2(28.0, 26.0));
    // A button for each relation the Inspector offers, and a chip for each dimension, all
    // inside the bar.
    let offered: Vec<&str> = {
        let app = h.state();
        app.drawing
            .editor
            .relation_options()
            .iter()
            .map(|o| o.label)
            .collect()
    };
    assert!(offered.contains(&"Parallel") && offered.contains(&"Perpendicular"));
    for name in &offered {
        let button = h.get_by_label(&format!("Constrain: {name}")).rect();
        assert!(at.contains_rect(button), "{name}: {button:?} in {at:?}");
    }
    let angle = h.get_by_label("Dimension: Angle").rect();
    assert!(at.contains_rect(angle));
    // The relations come first.
    assert!(h.get_by_label("Constrain: Parallel").rect().right() <= angle.left());
    // With what is picked out of view the bar is at the foot of the canvas, in the middle.
    h.state_mut().drawing.view.fit_target = None;
    h.state_mut().drawing.view.camera.center += DVec2::new(5000.0, 0.0);
    h.run();
    h.run();
    assert!(!canvas.intersects(picks(&h)), "the picks are out of view");
    let at = bar(&h).expect("the bar still shows");
    assert!((at.bottom() - (canvas.bottom() - quick_bar::MARGIN)).abs() <= 0.5);
    assert!((at.center().x - canvas.center().x).abs() <= 1.0, "{at:?}");
}

#[test]
fn the_bars_parallel_does_what_the_inspectors_chip_does() {
    let Some(mut bar_h) = harness() else { return };
    let Some(mut chip_h) = harness() else { return };
    let lines = two_lines(&mut bar_h);
    two_lines(&mut chip_h);
    assert!(constraints(&bar_h).is_empty());
    bar_h.get_by_label("Constrain: Parallel").click();
    bar_h.run();
    chip_h.get_by_label("Parallel").click();
    chip_h.run();
    let added = constraints(&bar_h);
    assert!(
        matches!(added.as_slice(), [Constraint::Parallel { a, b }]
            if [*a, *b].iter().all(|l| lines.contains(l))),
        "{added:?}"
    );
    assert_eq!(added, constraints(&chip_h), "the same relation either way");
    // One undo step, as from the Inspector.
    bar_h.state_mut().drawing.editor.undo();
    assert!(constraints(&bar_h).is_empty());
    // Once it holds, asking again says so (as the Inspector's chip does).
    bar_h.state_mut().drawing.editor.redo();
    bar_h.run();
    if bar_h.query_by_label("Constrain: Parallel").is_some() {
        bar_h.get_by_label("Constrain: Parallel").click();
        bar_h.run();
        assert_eq!(constraints(&bar_h).len(), 1);
    }
}

#[test]
fn a_dimension_chip_adds_the_dimension_and_its_value_is_typed_straight_away() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    h.get_by_label("Dimension: Angle").click();
    h.run();
    h.run();
    let angle = |h: &Harness<'_, DriftApp>| {
        constraints(h).iter().find_map(|c| match c {
            Constraint::Angle { degrees, .. } => Some(*degrees),
            _ => None,
        })
    };
    let before = angle(&h).expect("an angle between the lines");
    assert!((before - 30.0).abs() > 1.0, "{before}");
    // The Inspector's field for it has the keyboard: type the value and press Enter.
    assert!(h.state().drawing.focus_dimension.is_none(), "taken up");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "30");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let after = angle(&h).expect("still there");
    assert!((after - 30.0).abs() < 1e-6, "{after}");
}

#[test]
fn with_the_inspector_out_of_view_a_new_dimension_is_typed_on_the_canvas() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    h.state_mut().show_panel(Panel::Layers);
    h.run();
    h.run();
    assert!(!h.state().layout.is_shown(Panel::Inspector));
    h.get_by_label("Dimension: Angle").click();
    h.run();
    assert_eq!(constraints(&h).len(), 1);
    assert!(h.state().drawing.focus_dimension.is_none());
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value is typed on the dimension itself"
    );
    // (And the bar is out of the way while it is.)
    h.run();
    assert!(bar(&h).is_none());
}

#[test]
fn the_bar_is_hidden_whenever_it_would_be_in_the_way() {
    let Some(mut h) = harness() else { return };
    let lines = two_lines(&mut h);
    assert!(shows(&h));
    // Nothing picked.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "nothing picked");
    h.state_mut().drawing.editor.selection = lines.into_iter().collect();
    h.run();
    h.run();
    assert!(shows(&h));
    // A drawing tool.
    h.key_press(Key::L);
    h.run();
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "the Line tool");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().set_tool(ToolKind::Select);
    h.state_mut().drawing.editor.selection = lines.into_iter().collect();
    h.run();
    h.run();
    assert!(shows(&h));
    // While the pointer is down on the canvas: a click, a drag, a box.
    let from = screen(&h, DVec2::new(40.0, 40.0));
    h.hover_at(from);
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::SHIFT));
    button(&h, from, true);
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "a press on the canvas");
    h.hover_at(from + egui::vec2(30.0, 20.0));
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "a drag on the canvas");
    button(&h, from + egui::vec2(30.0, 20.0), false);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.selection.len(), 2, "still picked");
    assert!(shows(&h), "back once the pointer is up");
    // The command palette.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::K);
    h.run();
    h.run();
    assert!(h.state().palette.is_some());
    assert!(!shows(&h) && bar(&h).is_none(), "the palette is open");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(shows(&h));
    // The relations pie.
    let ctx = h.ctx.clone();
    h.state_mut().open_pie(&ctx);
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "the pie is open");
    h.state_mut().pie = None;
    h.run();
    h.run();
    assert!(shows(&h));
    // A dialog.
    h.state_mut().show_settings = true;
    h.run();
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "Preferences is open");
    h.state_mut().show_settings = false;
    h.run();
    h.run();
    assert!(shows(&h));
    // On a sheet.
    h.state_mut().new_sheet_shown();
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert!(!shows(&h), "on a sheet");
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    h.state_mut().drawing.editor.selection = lines.into_iter().collect();
    h.run();
    h.run();
    assert!(shows(&h));
    // The preference, which is kept.
    assert!(h.state().view_prefs().contains(";quickbar=1"));
    h.state_mut().apply_view_prefs("quickbar=0");
    h.run();
    h.run();
    assert!(!shows(&h) && bar(&h).is_none(), "turned off");
    assert!(h.state().view_prefs().contains(";quickbar=0"));
    // (The Inspector's chips are there all along.)
    h.get_by_label("Parallel");
    h.state_mut().apply_view_prefs("quickbar=1");
    h.run();
    h.run();
    assert!(shows(&h));
}

#[test]
fn the_bar_needs_a_canvas_wide_enough() {
    if harness().is_none() {
        return;
    }
    let mut h = Harness::builder()
        .with_size([440.0, 800.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| DriftApp::new(cc));
    h.run();
    two_lines(&mut h);
    assert!(h.state().drawing.view.canvas_rect.width() < 420.0);
    assert!(!shows(&h) && bar(&h).is_none());
}

#[test]
fn a_message_sits_above_the_bar_and_never_on_it() {
    let Some(mut h) = harness() else { return };
    // With no bar the message is at the foot of the canvas.
    let now = h.ctx.input(|i| i.time);
    h.state_mut()
        .set_status("Nothing to undo".into(), false, now);
    h.run();
    let canvas = h.state().drawing.view.canvas_rect;
    let alone = toast(&h).expect("the message shows");
    assert!((alone.bottom() - (canvas.bottom() - 24.0)).abs() < 0.5);
    assert!((alone.center().x - canvas.center().x).abs() < 1.0);
    // With the bar under what is picked, in the middle of the canvas, it stays where it is:
    // the two are nowhere near each other.
    two_lines(&mut h);
    let now = h.ctx.input(|i| i.time);
    h.state_mut()
        .set_status("Nothing to undo".into(), false, now);
    h.run();
    let at = bar(&h).expect("the bar shows");
    assert_eq!(toast(&h), Some(alone));
    assert!(!alone.intersects(at));
    // With the bar at the foot of the canvas (what is picked is out of view) the message
    // moves up, clear of it; a long one that wraps too.
    h.state_mut().drawing.view.fit_target = None;
    h.state_mut().drawing.view.camera.center += DVec2::new(5000.0, 0.0);
    h.run();
    for text in [
        "Parallel: redundant",
        "A much longer message that says a good deal about what went wrong and what to do \
         about it, so that it wraps on to a second line of the card it is shown on, and more",
    ] {
        let now = h.ctx.input(|i| i.time);
        h.state_mut().set_status(text.into(), true, now);
        h.run();
        let at = bar(&h).expect("the bar shows");
        let message = toast(&h).expect("the message shows");
        assert!(!message.intersects(at), "{message:?} over {at:?}");
        assert!(
            message.bottom() <= at.top() - 4.0,
            "{message:?} above {at:?}"
        );
        assert!(canvas.contains_rect(message));
    }
    save_png("drift_ui_quick_bar_toast.png", &mut h);
    // The message gone, nothing is remembered of it.
    h.state_mut().status = None;
    h.run();
    assert!(toast(&h).is_none());
}

#[test]
fn the_bars_names_are_its_own_beside_the_inspectors_chips() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    assert!(h.state().layout.is_shown(Panel::Inspector));
    let at = bar(&h).expect("the bar shows");
    let names: Vec<&str> = {
        let ed = &h.state().drawing.editor;
        ed.relation_options()
            .iter()
            .chain(ed.dimension_options().iter())
            .map(|o| o.label)
            .collect()
    };
    assert!(names.len() >= 4, "{names:?}");
    for name in names {
        // Exactly one of each (`get_by_label` panics on two): the Inspector's chip by the
        // bare name, in the dock; the bar's by its own.
        let chip = h.get_by_label(name).rect();
        assert!(!at.intersects(chip), "{name} is the Inspector's");
        let dimension = format!("Dimension: {name}");
        let relation = format!("Constrain: {name}");
        let on_bar = h
            .query_by_label(&relation)
            .or_else(|| h.query_by_label(&dimension))
            .unwrap_or_else(|| panic!("{name} is on the bar"))
            .rect();
        assert!(at.contains_rect(on_bar));
    }
    // The caption is paint, not a thing with a name.
    assert!(h.query_by_label("Constrain").is_none());
}

/// Where the bar goes, for picks anywhere on the canvas: inside the canvas and never over a
/// pick; under them, else over them, else at the foot of the canvas, else at its top.
#[test]
fn the_bar_is_placed_inside_the_canvas_and_never_over_a_pick() {
    let canvas = egui::Rect::from_min_max(egui::pos2(48.0, 74.0), egui::pos2(970.0, 772.0));
    let size = egui::vec2(349.0, quick_bar::HEIGHT);
    let pick = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    };
    let under =
        |at: egui::Rect, p: egui::Rect| (at.top() - p.bottom() - quick_bar::NEAR).abs() < 1.0;
    let over =
        |at: egui::Rect, p: egui::Rect| (p.top() - at.bottom() - quick_bar::NEAR).abs() < 1.0;
    let foot = |at: egui::Rect| (canvas.bottom() - quick_bar::MARGIN - at.bottom()).abs() < 1.0;
    let top = |at: egui::Rect| (at.top() - canvas.top() - quick_bar::MARGIN).abs() < 1.0;
    // In the middle: under it, centred on it.
    let p = pick(400.0, 300.0, 120.0, 80.0);
    let at = quick_bar::place(canvas, size, &[p], &[], &[]);
    assert!(under(at, p) && (at.center().x - p.center().x).abs() < 1.0);
    // The same again: the same place.
    assert_eq!(at, quick_bar::place(canvas, size, &[p], &[], &[]));
    // Against the canvas's side: still under it, pushed inside.
    for p in [
        pick(50.0, 300.0, 40.0, 80.0),
        pick(940.0, 300.0, 200.0, 80.0),
    ] {
        let at = quick_bar::place(canvas, size, &[p], &[], &[]);
        assert!(under(at, p) && canvas.shrink(quick_bar::MARGIN - 0.5).contains_rect(at));
    }
    // At the foot of the canvas, where there is no room under it: over it.
    let p = pick(400.0, 700.0, 120.0, 60.0);
    let at = quick_bar::place(canvas, size, &[p], &[], &[]);
    assert!(over(at, p) && !at.intersects(p));
    // Filling the canvas from top to bottom, off to one side: the foot, in the middle.
    let p = pick(60.0, 80.0, 100.0, 690.0);
    let at = quick_bar::place(canvas, size, &[p], &[], &[]);
    assert!(foot(at) && !at.intersects(p));
    assert!((at.center().x - canvas.center().x).abs() < 1.0);
    // Two picks far apart, with one where the foot's bar would be: the top.
    let picks = [
        pick(300.0, 80.0, 20.0, 20.0),
        pick(450.0, 730.0, 80.0, 30.0),
    ];
    let at = quick_bar::place(canvas, size, &picks, &[], &[]);
    assert!(top(at) && picks.iter().all(|p| !at.intersects(*p)));
    // Out of view: the foot.
    let at = quick_bar::place(canvas, size, &[pick(4000.0, 300.0, 100.0, 50.0)], &[], &[]);
    assert!(foot(at));
    // A dimension's label where the bar would go under the pick: over the pick instead; and
    // with one there too, the foot. The bar is never on something that is clicked.
    let p = pick(400.0, 300.0, 120.0, 80.0);
    let under_it = pick(440.0, 410.0, 40.0, 16.0);
    let over_it = pick(440.0, 250.0, 40.0, 16.0);
    let at = quick_bar::place(canvas, size, &[p], &[under_it], &[]);
    assert!(over(at, p) && !at.intersects(under_it));
    let at = quick_bar::place(canvas, size, &[p], &[under_it, over_it], &[]);
    assert!(foot(at) && !at.intersects(under_it) && !at.intersects(over_it));
    // Whatever the picks, the bar is inside the canvas.
    for x in [-200.0, 48.0, 500.0, 900.0, 1200.0] {
        for y in [-100.0, 74.0, 400.0, 700.0, 900.0] {
            let at = quick_bar::place(canvas, size, &[pick(x, y, 60.0, 40.0)], &[], &[]);
            assert!(canvas.contains_rect(at), "{at:?} for a pick at {x}, {y}");
        }
    }
}

#[test]
fn the_bar_slides_clear_of_a_floating_panel() {
    let r = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    };
    let canvas = r(0.0, 0.0, 1600.0, 900.0);
    let size = egui::vec2(300.0, quick_bar::HEIGHT);
    let picks = [r(1100.0, 200.0, 300.0, 200.0)];
    // Without panels: centred under the picks.
    let free = quick_bar::place(canvas, size, &picks, &[], &[]);
    assert_eq!(free.center().x.round(), 1250.0);
    // A panel over that place: just beside it, still under the picks.
    let panel = r(1180.0, 50.0, 300.0, 600.0);
    let bar = quick_bar::place(canvas, size, &picks, &[], &[panel]);
    assert!(!bar.intersects(panel), "{bar:?}");
    assert_eq!(bar.top(), free.top());
    assert!(canvas.contains_rect(bar));
    // A panel down the whole canvas over the middle: the bar is beside it at the foot, or
    // anywhere clear of it.
    let wall = r(600.0, 0.0, 400.0, 900.0);
    let picks = [r(700.0, 300.0, 200.0, 100.0)];
    let bar = quick_bar::place(canvas, size, &picks, &[], &[wall]);
    assert!(
        !bar.intersects(wall) && canvas.contains_rect(bar),
        "{bar:?}"
    );
}

#[test]
fn the_bar_keeps_clear_of_picks_at_the_foot_of_the_canvas() {
    let Some(mut h) = harness() else { return };
    let canvas = h.state().drawing.view.canvas_rect;
    let map = screen_map(&h);
    // Two lines across the foot of the canvas, where the bar would be.
    let y = canvas.bottom() - quick_bar::MARGIN - quick_bar::HEIGHT / 2.0;
    let ends = [
        (
            egui::pos2(canvas.center().x - 120.0, y - 6.0),
            egui::pos2(canvas.center().x + 40.0, y + 2.0),
        ),
        (
            egui::pos2(canvas.center().x - 60.0, y + 8.0),
            egui::pos2(canvas.center().x + 120.0, y - 4.0),
        ),
    ];
    let lines = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let lines = ends.map(|(a, b)| {
            let (a, b) = (
                ed.doc.add_point(map.to_world(a)),
                ed.doc.add_point(map.to_world(b)),
            );
            ed.doc.add_line(a, b).expect("a line")
        });
        ed.commit("two lines");
        ed.selection = lines.into_iter().collect();
        lines
    };
    h.run();
    h.run();
    // No room under them: the bar is over them, as near, and not on them.
    let at = bar(&h).expect("the bar shows");
    let picked = picks(&h);
    assert!(canvas.contains_rect(at) && !at.intersects(picked));
    assert!(
        (picked.top() - at.bottom() - quick_bar::NEAR).abs() <= 1.0,
        "{at:?} over {picked:?}"
    );
    // So what is picked can still be clicked: a click on one of the lines picks it alone.
    let on_line = ends[0].0 + (ends[0].1 - ends[0].0) * 0.25;
    h.hover_at(on_line);
    h.run();
    button(&h, on_line, true);
    h.run();
    button(&h, on_line, false);
    h.run();
    h.run();
    let picked: Vec<EntityId> = h.state().drawing.editor.selection.iter().copied().collect();
    assert_eq!(picked, vec![lines[0]]);
}

#[test]
fn with_the_panels_hidden_a_new_dimension_is_typed_on_the_canvas() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    h.state_mut().dock_view.hide_all = true;
    h.run();
    h.run();
    // (The Inspector is still the front tab of its dock: it just isn't shown.)
    assert!(h.state().layout.is_shown(Panel::Inspector));
    assert!(h.query_by_label("Inspector").is_none());
    h.get_by_label("Dimension: Angle").click();
    h.run();
    assert_eq!(constraints(&h).len(), 1);
    assert!(
        h.state().drawing.focus_dimension.is_none(),
        "nothing is left waiting for a field that isn't shown"
    );
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value is typed on the dimension itself"
    );
}

/// The bar is where it belongs from the first frame it shows, and stays there: it doesn't
/// start somewhere else and jump.
#[test]
fn the_bar_shows_in_its_place_at_once_and_stays() {
    let Some(mut h) = harness() else { return };
    let canvas = h.state().drawing.view.canvas_rect;
    let map = screen_map(&h);
    // Two short lines at the foot of the canvas, just beside where a bar in the middle ends.
    let y = canvas.bottom() - quick_bar::MARGIN - quick_bar::HEIGHT / 2.0;
    let x = canvas.center().x;
    let ends = [
        (
            egui::pos2(x + 184.0, y - 10.0),
            egui::pos2(x + 185.0, y + 10.0),
        ),
        (
            egui::pos2(x + 186.0, y - 10.0),
            egui::pos2(x + 187.0, y + 10.0),
        ),
    ];
    let lines = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let lines = ends.map(|(a, b)| {
            let (a, b) = (
                ed.doc.add_point(map.to_world(a)),
                ed.doc.add_point(map.to_world(b)),
            );
            ed.doc.add_line(a, b).expect("a line")
        });
        ed.commit("two lines");
        lines
    };
    h.run();
    assert!(bar(&h).is_none());
    for round in 0..2 {
        h.state_mut().drawing.editor.selection = lines.into_iter().collect();
        h.step();
        let first = bar(&h).expect("the bar shows on the first frame");
        for frame in 0..4 {
            h.step();
            let now = bar(&h).expect("the bar shows");
            assert_eq!(now, first, "round {round}, frame {frame}: it moved");
        }
        assert!(canvas.contains_rect(first));
        // Gone, and nothing is left of it.
        h.state_mut().drawing.editor.selection.clear();
        h.step();
        h.step();
        assert!(bar(&h).is_none());
    }
}

/// Not with the start panel. (The panel is asked for here over a drawing with something
/// picked: it goes again by itself at the end of the frame, the drawing not being empty,
/// and in that frame the bar isn't drawn under it.)
#[test]
fn the_bar_is_hidden_while_the_start_panel_shows() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    assert!(shows(&h));
    h.state_mut().show_start = true;
    h.step();
    assert!(!shows(&h) && bar(&h).is_none(), "the start panel is up");
    h.run();
    h.run();
    assert!(!h.state().show_start, "gone again: there is a drawing");
    assert!(shows(&h));
}

#[test]
fn the_bar_keeps_off_a_picked_curves_temporary_dimensions() {
    let Some(mut h) = harness() else { return };
    // One level line: its length shows as a temporary dimension beside it, where the bar
    // would otherwise go.
    for offset in [0.0, 30.0, -30.0] {
        let v = DVec2::new;
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(v(-30.0, offset)),
            ed.doc.add_point(v(30.0, offset)),
        );
        let line = ed.doc.add_line(a, b).expect("a line");
        ed.commit("a line");
        ed.selection = [line].into_iter().collect();
        h.run();
        h.run();
        let at = bar(&h).expect("the bar shows");
        let values = h.state().drawing.temp_dims.values.clone();
        assert!(
            !values.is_empty(),
            "the line shows its temporary dimensions"
        );
        for (_, value) in values {
            // (The value's text, roughly: the bar is clear of all of it.)
            let text = egui::Rect::from_center_size(value, egui::vec2(36.0, 16.0));
            assert!(!at.intersects(text), "{at:?} is on the value at {value:?}");
        }
    }
}

/// With its switch on Once, the bar puts the other pick on the line picked last, or parallel to
/// it, and no relation is left. With no line picked last it says how to pick one.
#[test]
fn once_on_the_bar_keeps_the_last_picked_and_adds_nothing() {
    let Some(mut h) = harness() else { return };
    let [first, last] = two_lines(&mut h);
    let was = [first, last].map(|id| line_ends(&h, id));
    h.get_by_label("Relations: Once").click();
    h.run();
    h.get_by_label("Constrain: Parallel").click();
    h.run();
    assert_eq!(
        status(&h),
        "Parallel: Shift-click the one that should stay, then try again"
    );
    assert_eq!([first, last].map(|id| line_ends(&h, id)), was);
    for name in ["Constrain: Collinear", "Constrain: Parallel"] {
        h.state_mut().drawing.editor.set_active(Some(last));
        h.run();
        let on = h.get_by_label(name).rect();
        assert!(bar(&h).expect("the bar").contains_rect(on));
        h.get_by_label(name).click();
        h.run();
        assert_eq!(line_ends(&h, last), was[1], "the last picked stays");
        let ([a, b], [c, d]) = (line_ends(&h, first), line_ends(&h, last));
        let u = (d - c).normalize();
        assert!((b - a).normalize().perp_dot(u).abs() < 1e-9);
        let off = u.perp_dot(a - c).abs().max(u.perp_dot(b - c).abs());
        assert_eq!(off < 1e-9, name.ends_with("Collinear"), "{off}");
        assert_eq!(constraints(&h), [], "no relation");
        assert_eq!(h.state().drawing.editor.selection.len(), 2, "still picked");
        // Again: it is there.
        h.get_by_label(name).click();
        h.run();
        assert!(status(&h).starts_with("Already "), "{}", status(&h));
        // One step back.
        h.state_mut().undo();
        h.run();
        assert_eq!(line_ends(&h, first), was[0]);
    }
}

fn line_ends(h: &Harness<'_, DriftApp>, id: EntityId) -> [DVec2; 2] {
    match h.state().drawing.editor.doc.shape(id) {
        Some(drift_core::Shape::Line { a, b }) => [a, b],
        other => panic!("a line, not {other:?}"),
    }
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

/// Whether the one called `name` is the picked one of its switch.
fn is_on(h: &Harness<'_, DriftApp>, name: &str) -> bool {
    use egui_kittest::kittest::NodeT as _;
    let node = h.get_by_label(name);
    node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

fn alt_click(h: &mut Harness<'_, DriftApp>, name: &str) {
    let at = h.get_by_label(name).rect().center();
    super::sheets_panel::click_with(h, at, EguiModifiers::ALT);
}

/// #925: Keep to start with, and then the bar and the Inspector show the one switch.
#[test]
fn the_switch_starts_on_keep_and_is_one_for_the_bar_and_the_inspector() {
    let Some(mut h) = harness() else { return };
    assert!(!h.state().relate_once);
    two_lines(&mut h);
    let on = |h: &Harness<'_, DriftApp>| {
        ["Relations: Keep", "Keep", "Relations: Once", "Once"].map(|name| is_on(h, name))
    };
    assert_eq!(on(&h), [true, true, false, false]);
    // (The headings are painted, with no name to find them by.)
    let heading = |h: &mut Harness<'_, DriftApp>| {
        let offered = h.state_mut().relations_offered();
        h.state().relations_heading(&offered)
    };
    assert_eq!(heading(&mut h), "Add relation");
    // In the bar, before the relations.
    let at = bar(&h).expect("the bar");
    let half = h.get_by_label("Relations: Once").rect();
    assert!(at.contains_rect(half));
    assert!(half.right() < h.get_by_label("Constrain: Horizontal").rect().left());
    h.get_by_label("Relations: Once").click();
    h.run();
    assert_eq!(on(&h), [false, false, true, true]);
    // The heading says it too, and what is drawn heavier goes by it.
    assert_eq!(heading(&mut h), "Relate once");
    assert!(h.state().drawing.editor.marks_once);
    h.get_by_label("Keep").click();
    h.run();
    assert_eq!(on(&h), [true, true, false, false]);
    assert!(!h.state().drawing.editor.marks_once);
    h.get_by_label("Once").click();
    h.run();
    assert_eq!(on(&h), [false, false, true, true]);
    assert!(h.state().relate_once);
}

/// Alt+click does what the switch doesn't say, on the bar and in the Inspector, and leaves the
/// switch as it is.
#[test]
fn alt_click_does_the_other_one_both_ways() {
    let Some(mut h) = harness() else { return };
    let [first, last] = two_lines(&mut h);
    let was = line_ends(&h, first);
    for once in [false, true] {
        for name in ["Constrain: Parallel", "Parallel"] {
            for alt in [false, true] {
                h.state_mut().relate_once = once;
                h.state_mut().drawing.editor.set_active(Some(last));
                h.run();
                if alt {
                    alt_click(&mut h, name);
                } else {
                    h.get_by_label(name).click();
                }
                h.run();
                let [a, b] = line_ends(&h, first);
                let [c, d] = line_ends(&h, last);
                let what = format!("{name}, once {once}, Alt {alt}");
                assert!((b - a).perp_dot(d - c).abs() < 1e-6, "{what}: it moved");
                let kept = constraints(&h).len() == 1;
                assert_eq!(kept, once == alt, "{what}");
                assert_eq!(h.state().relate_once, once, "{what}");
                h.state_mut().undo();
                h.run();
                assert_eq!(line_ends(&h, first), was, "{what}: one step");
                assert_eq!(constraints(&h), []);
            }
        }
    }
}

/// Two shapes of a line and an arc, at these places across, picked as in a box, neither's edge
/// clicked: more can be made once than the bar has room for, and none of it kept.
fn line_and_arc_shapes(h: &mut Harness<'_, DriftApp>, across: [f64; 2]) {
    line_and_arc_shapes_from(h, across, [0.0, 10.0]);
}

/// The same, from one of these heights to the other.
fn line_and_arc_shapes_from(h: &mut Harness<'_, DriftApp>, across: [f64; 2], [lo, hi]: [f64; 2]) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut picks = std::collections::BTreeSet::new();
    for x in across {
        let at = [lo, hi, (lo + hi) / 2.0].map(|y| ed.doc.add_point(DVec2::new(x, y)));
        picks.insert(ed.doc.add_line(at[1], at[0]).unwrap());
        picks.insert(ed.doc.add_arc(at[2], at[0], at[1]).unwrap());
    }
    ed.commit("Two shapes");
    ed.selection = picks;
    h.run();
    h.run();
}

/// The bar is as wide as what is offered, which the switch changes: clicked, it stays under the
/// pointer, so a second click there is never on a relation. Near the canvas's right edge too.
#[test]
fn the_switch_stays_under_the_pointer_when_it_is_clicked() {
    for across in [[-30.0, 20.0], [60.0, 85.0], [-90.0, -70.0]] {
        let Some(mut h) = harness() else { return };
        line_and_arc_shapes(&mut h, across);
        let canvas = h.state().drawing.view.canvas_rect;
        let narrow = bar(&h).expect("the bar");
        for (name, once) in [("Relations: Once", true), ("Relations: Keep", false)] {
            let at = h.get_by_label(name).rect().center();
            super::sheets_panel::click_with(&mut h, at, EguiModifiers::NONE);
            assert_eq!(h.state().relate_once, once);
            let (half, now) = (h.get_by_label(name).rect(), bar(&h).expect("the bar"));
            assert!(half.contains(at), "{across:?}, {name}: {half:?}, {at:?}");
            assert!(canvas.contains_rect(now), "{across:?}: {now:?}");
            assert_eq!(now.width() == narrow.width(), !once, "{across:?}");
            // Again on the same spot: nothing made, and nothing said.
            super::sheets_panel::click_with(&mut h, at, EguiModifiers::NONE);
            assert_eq!(h.state().relate_once, once);
            assert_eq!((constraints(&h), status(&h)), (vec![], String::new()));
        }
        assert_eq!(bar(&h), Some(narrow));
        // Something else picked, it is under that.
        h.get_by_label("Relations: Once").click();
        h.run();
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection.pop_last();
        ed.selection.pop_last();
        h.run();
        h.run();
        let middle = picks(&h).center().x;
        if (canvas.center().x - middle).abs() < 200.0 {
            assert!((bar(&h).unwrap().center().x - middle).abs() <= 1.0);
        }
    }
}

/// Also where the picks fill the canvas, so that the bar lies on one wherever it is.
#[test]
fn the_switch_stays_under_the_pointer_over_picks_that_fill_the_canvas() {
    for (across, heights) in [
        ([-900.0, 900.0], [-2000.0, 2000.0]),
        ([-20.0, 30.0], [-900.0, 900.0]),
    ] {
        let Some(mut h) = harness() else { return };
        line_and_arc_shapes_from(&mut h, across, heights);
        let narrow = bar(&h).expect("the bar");
        let canvas = h.state().drawing.view.canvas_rect;
        let all = picks(&h);
        assert!(all.top() < canvas.top() && all.bottom() > canvas.bottom());
        assert!(all.intersects(narrow), "{all:?}, {narrow:?}");
        let was = h.state().drawing.editor.doc.clone();
        for (name, once) in [("Relations: Once", true), ("Relations: Keep", false)] {
            let at = h.get_by_label(name).rect().center();
            for _ in 0..3 {
                super::sheets_panel::click_with(&mut h, at, EguiModifiers::NONE);
                assert_eq!(h.state().relate_once, once);
                let half = h.get_by_label(name).rect();
                assert!(half.contains(at), "{across:?}, {name}: {half:?}, {at:?}");
            }
            assert_eq!(h.state().drawing.editor.doc, was);
            assert_eq!(status(&h), "");
        }
        assert_eq!(bar(&h), Some(narrow));
    }
}

/// But not where it would come over a pick it wasn't on: then it goes where it would have been
/// placed at first, with as much on it as there is room for there.
#[test]
fn the_bar_leaves_the_pointer_rather_than_come_over_a_pick() {
    let Some(mut h) = harness_sized(850.0, 800.0) else {
        return;
    };
    // A narrow bar at the foot, between two tall shapes: a line, and a small arc on its end.
    let tall = |h: &mut Harness<'_, DriftApp>, across: [f32; 2]| {
        let map = screen_map(h);
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut picks = std::collections::BTreeSet::new();
        for x in across.map(|x| map.to_world(egui::pos2(x, 0.0)).x) {
            let at = [-900.0, 900.0, 902.0, 901.0].map(|y| ed.doc.add_point(DVec2::new(x, y)));
            picks.insert(ed.doc.add_line(at[0], at[1]).unwrap());
            picks.insert(ed.doc.add_arc(at[3], at[1], at[2]).unwrap());
        }
        ed.commit("Two shapes");
        ed.selection = picks;
        h.run();
        h.run();
    };
    let middle = h.state().drawing.view.canvas_rect.center().x;
    tall(&mut h, [middle - 130.0, middle + 100.0]);
    let narrow = bar(&h).expect("the bar");
    assert!(narrow.right() < middle + 90.0, "{narrow:?}");
    let shown = |h: &Harness<'_, DriftApp>| h.query_all_by_label_contains("Constrain: ").count();
    h.get_by_label("Relations: Once").click();
    h.run();
    h.run();
    let (now, count) = (bar(&h).expect("the bar"), shown(&h));
    assert!(
        now.right() > middle + 100.0 && now.min != narrow.min,
        "{now:?}"
    );
    // As it is with the switch on Once from the start.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = ed
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    h.run();
    h.run();
    assert_eq!((bar(&h), shown(&h)), (Some(now), count));
}

/// On a canvas too narrow for all that is offered, the rest goes under More: the bar keeps its
/// margin, and the switch.
#[test]
fn a_narrow_canvas_puts_relations_under_more() {
    for width in [818.0, 1280.0] {
        let Some(mut h) = harness_sized(width, 800.0) else {
            return;
        };
        line_and_arc_shapes(&mut h, [-30.0, 20.0]);
        h.state_mut().relate_once = true;
        h.run();
        h.run();
        let canvas = h.state().drawing.view.canvas_rect;
        let room = canvas.shrink2(egui::vec2(quick_bar::MARGIN, 0.0));
        let at = bar(&h).expect("the bar");
        let narrow = width < 1000.0;
        assert_eq!(room.width() < 420.0, narrow, "{room:?}");
        assert!(room.expand(0.5).contains_rect(at), "{at:?} in {room:?}");
        for name in [
            "Relations: Once",
            "Constrain: Horizontal",
            "More constraints",
        ] {
            assert!(at.contains_rect(h.get_by_label(name).rect()), "{name}");
        }
        let shown = h.query_all_by_label_contains("Constrain: ").count();
        assert_eq!(shown < 8, narrow, "{shown}");
        h.get_by_label("More constraints").click();
        h.run();
        let offered = h.state_mut().relations_offered().len();
        assert_eq!(
            h.query_all_by_label_contains("Constrain: ").count(),
            offered
        );
    }
}

/// The half of the switch with the keyboard's focus has a ring round it.
#[test]
fn the_switch_shows_which_half_has_the_focus() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    let half = h.get_by_label("Relations: Once").rect();
    let edge = |h: &mut Harness<'_, DriftApp>| {
        let image = h.render().expect("render");
        let scale = h.ctx.pixels_per_point();
        let y = (half.center().y * scale) as u32;
        let x = (half.left() * scale) as u32;
        (x..x + 3)
            .map(|x| image.get_pixel(x, y).0)
            .collect::<Vec<_>>()
    };
    let without = edge(&mut h);
    h.get_by_label("Relations: Once").focus();
    h.run();
    save_png("drift_quick_switch_focus.png", &mut h);
    assert_ne!(edge(&mut h), without);
    h.key_press(Key::Space);
    h.run();
    assert!(h.state().relate_once);
}

/// Of a relation's tooltip: what it does with these picks, what is to be clicked first, and
/// Alt+click only where the other way offers that relation.
#[test]
fn the_tooltips_fit_the_picks() {
    let Some(mut h) = harness() else { return };
    let tip = |h: &mut Harness<'_, DriftApp>, once: bool, label: &str| {
        h.state_mut().relate_once = once;
        let tips = h.state_mut().relation_tips();
        h.state().relation_tip(&tips, label).unwrap_or_default()
    };
    let fix = "Holds what is picked where it is. Always kept.";
    let [first, last] = two_lines(&mut h);
    // As from a box: none was picked last.
    let turns = "Turns it parallel to the one picked last.";
    assert_eq!(
        tip(&mut h, true, "Parallel"),
        format!(
            "{turns} None was picked last: Shift-click the one that should stay. \
             Alt+click: keep it."
        )
    );
    let level = "Turns each picked line level, the last one too. Alt+click: keep it.";
    assert_eq!(tip(&mut h, true, "Horizontal"), level);
    for once in [false, true] {
        assert_eq!(tip(&mut h, once, "Fix"), fix);
    }
    h.state_mut().drawing.editor.set_active(Some(last));
    let keep = "Alt+click: keep it.";
    assert_eq!(tip(&mut h, true, "Parallel"), format!("{turns} {keep}"));
    assert!(tip(&mut h, false, "Parallel").ends_with(". Alt+click: once."));
    // One line.
    h.state_mut().drawing.editor.selection = [first].into();
    assert_eq!(
        tip(&mut h, true, "Horizontal"),
        format!("Turns it level. {keep}")
    );
    // A rectangle picked whole, and a line: Perpendicular can be made once, not kept.
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p = [v(60.0, 0.0), v(80.0, 0.0), v(80.0, 10.0), v(60.0, 10.0)].map(|p| ed.doc.add_point(p));
    let r = [0, 1, 2, 3].map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap());
    let rounds = [-60.0, -80.0].map(|x| {
        let c = ed.doc.add_point(v(x, 0.0));
        ed.doc.add_circle(c, 5.0).unwrap()
    });
    ed.commit("A rectangle and circles");
    ed.prefs.pick_chains = true;
    ed.sync();
    assert!(ed.pick_chain_at(r[1]));
    assert_eq!(
        tip(&mut h, true, "Vertical"),
        format!("Turns it upright. {keep}")
    );
    h.state_mut().apply_relation("Vertical", false, 0.0);
    assert_eq!(status(&h), "One side of it is already upright");
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection.insert(last);
    ed.set_active(Some(last));
    let square = "Turns it square to the one picked last.";
    assert_eq!(tip(&mut h, true, "Perpendicular"), square);
    h.state_mut().apply_relation("Perpendicular", true, 0.0);
    assert_eq!(status(&h), "Perpendicular doesn't fit this selection");
    // Circles have no sides.
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = rounds.into();
    ed.set_active(Some(rounds[0]));
    let size = "Gives it the last one's size.";
    assert_eq!(tip(&mut h, true, "Equal"), format!("{size} {keep}"));
    // Kept, a tangent within a shape picked whole can't be made once: it says the same.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p =
        [v(-30.0, 40.0), v(0.0, 40.0), v(10.0, 50.0), v(0.0, 50.0)].map(|p| ed.doc.add_point(p));
    ed.doc.add_line(p[0], p[1]).unwrap();
    let arc = ed.doc.add_arc(p[3], p[1], p[2]).unwrap();
    ed.commit("A line and an arc");
    ed.sync();
    assert!(ed.pick_chain_at(arc));
    let tangent = tip(&mut h, false, "Tangent");
    assert!(!tangent.contains("Alt"), "{tangent}");
    h.state_mut().apply_relation("Tangent", true, 0.0);
    assert_eq!(status(&h), "Tangent doesn't fit this selection");
}

/// The bar's More menu reads Alt too.
#[test]
fn alt_click_counts_under_more() {
    let Some(mut h) = harness() else { return };
    line_and_arc_shapes(&mut h, [-30.0, 20.0]);
    h.state_mut().relate_once = true;
    h.run();
    h.run();
    for (alt, says) in [
        (
            false,
            "Coradial: Shift-click the one that should stay, then try again",
        ),
        (true, "Coradial doesn't fit this selection"),
    ] {
        assert!(h.query_by_label("Constrain: Coradial").is_none());
        h.get_by_label("More constraints").click();
        h.run();
        if alt {
            alt_click(&mut h, "Constrain: Coradial");
        } else {
            h.get_by_label("Constrain: Coradial").click();
        }
        h.run();
        assert_eq!(status(&h), says);
    }
}

/// Fix is kept, whatever the switch says and with Alt too.
#[test]
fn fix_is_kept_with_once_on() {
    let Some(mut h) = harness() else { return };
    two_lines(&mut h);
    h.state_mut().relate_once = true;
    h.run();
    for alt in [false, true] {
        if alt {
            alt_click(&mut h, "Constrain: Fix");
        } else {
            h.get_by_label("Constrain: Fix").click();
        }
        h.run();
        let made = constraints(&h);
        assert!(!made.is_empty(), "Alt {alt}");
        assert!(made.iter().all(|c| matches!(c, Constraint::Fix { .. })));
        h.state_mut().undo();
        h.run();
    }
}

/// On Keep the bar adds the relation, the last picked staying, as it always has.
#[test]
fn keep_adds_the_relation_as_before() {
    let Some(mut h) = harness() else { return };
    let [first, last] = two_lines(&mut h);
    h.state_mut().drawing.editor.set_active(Some(last));
    h.run();
    let was = line_ends(&h, last);
    h.get_by_label("Constrain: Parallel").click();
    h.run();
    let related = |c: &Constraint| match *c {
        Constraint::Parallel { a, b } => [a, b] == [first, last] || [b, a] == [first, last],
        _ => false,
    };
    let made = constraints(&h);
    assert!(made.len() == 1 && related(&made[0]), "{made:?}");
    assert_eq!(line_ends(&h, last), was);
}

/// The switch stays where Once has nothing to offer, or there would be no way back, and isn't
/// there for a pick with no relation but Fix.
#[test]
fn the_switch_shows_while_either_way_has_a_relation() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    // A line going on into an arc, picked whole by the arc: one round thing, once.
    let p = [v(-30.0, 0.0), v(0.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let line = ed.doc.add_line(p[0], p[1]).unwrap();
    let arc = ed.doc.add_arc(p[3], p[1], p[2]).unwrap();
    let lone = ed.doc.add_point(v(-20.0, 20.0));
    ed.commit("A line and an arc");
    ed.prefs.pick_chains = true;
    ed.sync();
    assert!(ed.pick_chain_at(arc));
    assert_eq!(ed.selection, [line, arc].into());
    assert!(ed.once_options().is_empty());
    h.state_mut().relate_once = true;
    h.run();
    h.run();
    assert!(h.query_by_label("Constrain: Tangent").is_none());
    assert!(h.query_by_label("Constrain: Fix").is_some());
    for name in ["Relations: Keep", "Keep"] {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
    h.get_by_label("Relations: Keep").click();
    h.run();
    assert!(h.query_by_label("Constrain: Tangent").is_some());
    h.state_mut().drawing.editor.selection = [lone].into();
    h.run();
    h.run();
    assert!(h.query_by_label("Constrain: Fix").is_some());
    assert!(h.query_by_label("Relations: Keep").is_none());
    assert!(h.query_by_label("Keep").is_none());
}
