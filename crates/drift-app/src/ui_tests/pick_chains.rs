//! Click picks: Single curve or Whole chain (#924), through the app: what lights up under the
//! pointer, clicks, double-clicks, drags and right-clicks, the bar's Curve | Chain switch with its key and
//! menu item, and the preference itself.

use std::collections::BTreeSet;

use drift_core::EntityId;

use super::*;

/// An 80 × 50 rectangle of four joined lines: its bottom, right, top and left. With whole
/// chains on, the pointer off it.
fn rectangle(h: &mut Harness<'_, DriftApp>) -> [EntityId; 4] {
    let ed = &mut h.state_mut().drawing.editor;
    ed.prefs.pick_chains = true;
    ed.doc.begin();
    let p = [
        DVec2::new(-40.0, -20.0),
        DVec2::new(40.0, -20.0),
        DVec2::new(40.0, 30.0),
        DVec2::new(-40.0, 30.0),
    ]
    .map(|at| ed.doc.add_point(at));
    let sides = [0, 1, 2, 3].map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap());
    ed.commit("Rectangle");
    h.hover_at(screen(h, OFF));
    h.run();
    sides
}

/// On its bottom, clear of the middle.
const BOTTOM: DVec2 = DVec2::new(20.0, -20.0);
/// Off it, inside.
const OFF: DVec2 = DVec2::new(10.0, 8.0);

fn lit(h: &Harness<'_, DriftApp>) -> usize {
    h.state()
        .drawing
        .editor
        .lit_chain()
        .map_or(0, BTreeSet::len)
}

fn picked(h: &Harness<'_, DriftApp>) -> BTreeSet<EntityId> {
    h.state().drawing.editor.selection.clone()
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

fn double_click(h: &mut Harness<'_, DriftApp>, at: DVec2) {
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 0.6);
    let pos = screen(h, at);
    h.hover_at(pos);
    h.run();
    for _ in 0..2 {
        button(h, pos, true);
        h.step();
        button(h, pos, false);
        h.step();
    }
    h.run();
}

/// The height of a level line.
fn height(h: &Harness<'_, DriftApp>, line: EntityId) -> f64 {
    match h.state().drawing.editor.doc.shape(line) {
        Some(drift_core::Shape::Line { a, b }) => {
            assert!((a.y - b.y).abs() < 1e-9, "level");
            a.y
        }
        other => panic!("a line, not {other:?}"),
    }
}

#[test]
fn a_hover_lights_the_whole_rectangle_and_a_click_picks_it() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    assert_eq!(lit(&h), 0);
    let before = h.render().expect("render");
    h.hover_at(screen(&h, BOTTOM));
    h.run();
    assert_eq!(lit(&h), 4);
    assert_eq!(h.state().drawing.editor.hovered, Some(sides[0]));
    save_png("drift_ui_chain_hover.png", &mut h);
    // Every side is drawn lit, not the one under the pointer alone.
    let after = h.render().expect("render");
    for at in [
        DVec2::new(-20.0, -20.0),
        DVec2::new(40.0, 10.0),
        DVec2::new(-20.0, 30.0),
        DVec2::new(-40.0, 10.0),
    ] {
        let at = screen(&h, at);
        let changed = (-2..=2).any(|d| {
            let (x, y) = (at.x as i32 + d, at.y as i32 + d);
            let (x, y) = (x.unsigned_abs(), y.unsigned_abs());
            before.get_pixel(x, y) != after.get_pixel(x, y)
        });
        assert!(changed, "lit at {at:?}");
    }
    click_world(&mut h, BOTTOM);
    assert_eq!(picked(&h), sides.into());
    assert_eq!(h.state().drawing.editor.active(), Some(sides[0]));
    save_png("drift_ui_chain_picked.png", &mut h);
}

#[test]
fn nothing_stays_lit_off_the_canvas_or_with_another_tool() {
    let Some(mut h) = harness() else { return };
    rectangle(&mut h);
    let on = screen(&h, BOTTOM);
    h.hover_at(on);
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().drawing.editor.tab_took_one_curve());
    // Off the canvas, over the menus; and back: the whole chain again.
    h.hover_at(Pos2::new(300.0, 4.0));
    h.run();
    assert_eq!(lit(&h), 0);
    assert!(!h.state().drawing.editor.tab_took_one_curve());
    h.hover_at(on);
    h.run();
    assert_eq!(lit(&h), 4);
    // Another tool, the pointer where it is.
    h.key_press(Key::L);
    // (Steps, not runs: a drawing tool's pointer keeps asking for frames.)
    h.run_steps(3);
    assert_eq!(h.state().tool.kind(), ToolKind::Line);
    assert_eq!(lit(&h), 0);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    h.hover_at(on);
    h.run();
    assert_eq!(lit(&h), 4);
}

#[test]
fn a_double_click_or_tab_takes_the_one_side() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    double_click(&mut h, BOTTOM);
    assert_eq!(picked(&h), [sides[0]].into());
    assert_eq!(h.state().drawing.editor.active(), Some(sides[0]));
    // Its neighbour, by Tab and a click.
    let right = DVec2::new(40.0, 20.0);
    h.hover_at(screen(&h, right));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(
        status(&h),
        "One curve: click to pick it · Tab again for its chain"
    );
    assert_eq!(lit(&h), 0);
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(
        status(&h),
        "A chain of 4: click to pick it · Tab again for the one curve"
    );
    assert_eq!(lit(&h), 4);
    h.key_press(Key::Tab);
    h.run();
    click_world(&mut h, right);
    assert_eq!(picked(&h), [sides[1]].into());
}

/// What the status bar says of Tab at a side's middle and a corner is what a click there does.
#[test]
fn tab_at_a_sides_middle_takes_the_side() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    let middle = DVec2::new(0.0, -20.0);
    let tab = |h: &mut Harness<'_, DriftApp>| {
        h.key_press(Key::Tab);
        h.run();
        status(h)
    };
    h.hover_at(screen(&h, middle));
    h.run();
    assert_eq!(lit(&h), 0);
    let one = "One curve: click to pick it · Tab again for its chain";
    let chain = "A chain of 4: click to pick it · Tab again for the one curve";
    assert_eq!(tab(&mut h), one);
    assert_eq!(tab(&mut h), chain);
    assert_eq!(lit(&h), 4);
    assert_eq!(tab(&mut h), one);
    click_world(&mut h, middle);
    assert_eq!(picked(&h), [sides[0]].into());
    assert!(h.state().drawing.editor.selected_midpoints.is_empty());
    // At a corner, back to the chain lights nothing: the click there takes the corner.
    h.hover_at(screen(&h, BOTTOM));
    h.run();
    assert_eq!(tab(&mut h), one);
    h.hover_at(screen(&h, DVec2::new(40.0, -20.0)));
    h.run();
    assert_eq!(
        tab(&mut h),
        "Clicks pick the chain of 4 again: point at a curve of it"
    );
    assert_eq!(lit(&h), 0);
}

/// Dragged by a side: the whole rectangle, picked or not; after Tab, the one side, though the
/// press is 5 pixels off it and the drag goes outward (6 pixels before egui calls it one), and
/// though the whole rectangle is picked.
#[test]
fn a_drag_moves_the_rectangle_and_after_tab_the_one_side() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    h.state_mut().grid_snap = false;
    h.state_mut().smart_guides.on = false;
    let drag_down = |h: &mut Harness<'_, DriftApp>, tab: bool| {
        let from = screen(h, BOTTOM) + egui::vec2(0.0, 5.0);
        h.hover_at(from);
        h.run();
        if tab {
            h.key_press(Key::Tab);
            h.run();
        }
        button(h, from, true);
        h.run();
        for k in 1..=16 {
            h.hover_at(from + egui::vec2(0.0, 2.5) * k as f32);
            h.run();
        }
        button(h, from + egui::vec2(0.0, 40.0), false);
        h.run();
    };
    let heights = |h: &Harness<'_, DriftApp>| (height(h, sides[0]), height(h, sides[2]));
    assert_eq!(heights(&h), (-20.0, 30.0));
    drag_down(&mut h, false);
    let (bottom, top) = heights(&h);
    assert!(bottom < -21.0, "{bottom}");
    assert!((top - bottom - 50.0).abs() < 1e-6, "moved whole");
    assert_eq!(picked(&h), sides.into());
    h.state_mut().undo();
    h.run();
    // Picked whole, then picked not at all.
    for clear in [false, true] {
        if clear {
            h.state_mut().drawing.editor.selection.clear();
        }
        drag_down(&mut h, true);
        let (bottom, top) = heights(&h);
        assert!(bottom < -21.0, "{bottom}");
        assert_eq!(top, 30.0, "the top stays");
        assert_eq!(picked(&h), [sides[0]].into());
        h.state_mut().undo();
        h.run();
        h.state_mut().drawing.editor.selection = sides.into();
    }
}

#[test]
fn a_right_click_picks_the_lit_chain() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    let pos = screen(&h, BOTTOM);
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
    assert_eq!(picked(&h), sides.into());
    assert_eq!(h.state().drawing.editor.active(), Some(sides[0]));
    assert!(
        h.query_by_label_contains("Toggle construction").is_some(),
        "its menu"
    );
}

/// The resize cursor over a fillet's arc shows only where a drag would re-size it.
#[test]
fn a_fillets_resize_cursor_shows_where_a_drag_re_sizes_it() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    {
        let ed = &mut h.state_mut().drawing.editor;
        let Some(EntityKind::Line { b, .. }) = ed.doc.get(sides[1]).map(|e| e.kind) else {
            panic!("a line");
        };
        ed.fillet(b, 15.0).unwrap();
        ed.selection.clear();
    }
    h.run();
    // The arc's middle, 15 from its centre.
    let on = DVec2::new(25.0, 15.0) + DVec2::splat(15.0 / 2_f64.sqrt());
    let resize = |h: &mut Harness<'_, DriftApp>| {
        h.hover_at(screen(h, on));
        h.run();
        h.output().platform_output.cursor_icon == egui::CursorIcon::ResizeNeSw
    };
    assert!(!resize(&mut h), "a drag moves the shape");
    assert_eq!(lit(&h), 5);
    h.key_press(Key::Tab);
    h.run();
    assert!(resize(&mut h), "Tab took the arc alone");
    double_click(&mut h, on);
    assert_eq!(picked(&h).len(), 1);
    assert!(resize(&mut h), "picked alone");
    h.state_mut().drawing.editor.selection.clear();
    h.state_mut().drawing.editor.prefs.pick_chains = false;
    assert!(resize(&mut h), "with single curves, as ever");
}

/// Preferences → Editing → Click picks, and back again after a restart.
#[test]
fn click_picks_whole_chain_is_chosen_and_reads_back() {
    let Some(mut h) = harness() else { return };
    assert!(!h.state().drawing.editor.prefs.pick_chains, "off at first");
    assert!(h.state().view_prefs().contains("chainpick=0"));
    h.state_mut().show_settings = true;
    h.run_steps(3);
    let editing = h
        .query_all_by_label("Editing")
        .map(|n| n.rect())
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("the page");
    let press = |h: &mut Harness<'_, DriftApp>, at: Pos2| {
        h.hover_at(at);
        h.run_steps(1);
        button(h, at, true);
        h.run_steps(1);
        button(h, at, false);
        h.run_steps(2);
    };
    press(&mut h, editing.center());
    h.get_by_label("Whole chain").scroll_to_me();
    h.run_steps(4);
    let whole = h.get_by_label("Whole chain").rect().center();
    press(&mut h, whole);
    assert!(h.state().drawing.editor.prefs.pick_chains);
    save_png("drift_ui_prefs_click_picks.png", &mut h);
    let saved = h.state().view_prefs();
    let Some(mut fresh) = harness() else { return };
    fresh.state_mut().apply_view_prefs(&saved);
    assert!(fresh.state().drawing.editor.prefs.pick_chains);
    // A new drawing keeps it.
    fresh.state_mut().open_drawing(
        drift_core::Document::new(),
        "Two".to_owned(),
        None,
        Default::default(),
        true,
    );
    assert!(fresh.state().drawing.editor.prefs.pick_chains);
    let single = h.get_by_label("Single curve").rect().center();
    press(&mut h, single);
    assert!(!h.state().drawing.editor.prefs.pick_chains);
    fresh.state_mut().apply_view_prefs(&h.state().view_prefs());
    assert!(!fresh.state().drawing.editor.prefs.pick_chains);
}

/// The Curve | Chain switch on the options bar.
#[test]
fn the_bars_switch_sets_what_a_click_takes() {
    let Some(mut h) = harness() else { return };
    let sides = rectangle(&mut h);
    let press = |h: &mut Harness<'_, DriftApp>, label: &str| {
        let at = h.get_by_label(label).rect().center();
        h.hover_at(at);
        h.run();
        button(h, at, true);
        h.run();
        button(h, at, false);
        h.run();
    };
    press(&mut h, "Curve");
    assert!(!h.state().drawing.editor.prefs.pick_chains);
    h.hover_at(screen(&h, BOTTOM));
    h.run();
    assert_eq!(lit(&h), 0);
    click_world(&mut h, BOTTOM);
    assert_eq!(picked(&h), [sides[0]].into());
    press(&mut h, "Chain");
    assert!(h.state().drawing.editor.prefs.pick_chains);
    assert_eq!(picked(&h), [sides[0]].into(), "what is picked stays");
    h.hover_at(screen(&h, BOTTOM));
    h.run();
    assert_eq!(lit(&h), 4);
    // Clear of the last click, or it would be the next of the click-again cycle.
    click_world(&mut h, DVec2::new(40.0, 20.0));
    assert_eq!(picked(&h), sides.into());
    save_png("drift_ui_chain_switch.png", &mut h);
}

/// The bar's switches say what they do, and their keys, wherever on them the pointer rests.
#[test]
fn the_bars_switches_have_tooltips() {
    let Some(mut h) = harness() else { return };
    let rest = |h: &mut Harness<'_, DriftApp>, label: &str| {
        let at = h.get_by_label(label).rect().center();
        h.hover_at(at);
        h.run_steps(6);
    };
    for label in ["Curve", "Chain"] {
        rest(&mut h, label);
        let tip = h.query_by_label_contains("What a click takes: the curve");
        assert!(tip.is_some(), "{label}");
    }
    save_png("drift_ui_chain_switch_tip.png", &mut h);
    h.state_mut().switch_tool(ToolKind::Line);
    h.run_steps(3);
    rest(&mut h, "Construction");
    let tip = h.query_by_label_contains("construction guides that don't print (Alt+C)");
    assert!(tip.is_some());
}

/// Shift+Alt+C, and Edit → Click picks whole chain; what Tab lit goes with the switch.
#[test]
fn the_key_and_the_edit_menu_switch_it_too() {
    let Some(mut h) = harness() else { return };
    rectangle(&mut h);
    let key = |h: &mut Harness<'_, DriftApp>| {
        h.key_press_modifiers(EguiModifiers::SHIFT | EguiModifiers::ALT, Key::C);
        h.run();
    };
    key(&mut h);
    assert!(!h.state().drawing.editor.prefs.pick_chains);
    assert_eq!(status(&h), "Clicks pick one curve · Tab: its chain");
    assert_eq!(h.state().tool.kind(), ToolKind::Select, "not C, the circle");
    // On one curve, Tab lights the chain for one click; the switch lets it go, both ways.
    h.hover_at(screen(&h, BOTTOM));
    h.run();
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().drawing.editor.chain_preview.is_some());
    key(&mut h);
    assert!(h.state().drawing.editor.prefs.pick_chains);
    assert_eq!(status(&h), "Clicks pick the whole chain · Tab: one curve");
    assert!(h.state().drawing.editor.chain_preview.is_none());
    h.key_press(Key::Tab);
    h.run();
    assert!(h.state().drawing.editor.tab_took_one_curve());
    key(&mut h);
    assert!(!h.state().drawing.editor.tab_took_one_curve());
    assert!(picked(&h).is_empty());
    // The menu.
    let item = |h: &mut Harness<'_, DriftApp>| {
        h.get_by_label("Edit").click();
        h.run();
        h.get_by_label_contains("Click picks whole chain").click();
        h.run();
        h.state().drawing.editor.prefs.pick_chains
    };
    assert!(item(&mut h));
    assert!(!item(&mut h));
}

/// The switch is Select's alone, on the model: the Selection filter beside it never moves.
#[test]
fn the_switch_shows_with_select_only_and_moves_nothing() {
    let Some(mut h) = harness() else { return };
    let filter = |h: &Harness<'_, DriftApp>| h.get_by_label("Selection filter").rect();
    let there = |h: &Harness<'_, DriftApp>| h.query_by_label("Curve").is_some();
    let place = filter(&h);
    assert!(there(&h));
    assert!(h.get_by_label("Chain").rect().right() < place.left());
    for kind in [ToolKind::Line, ToolKind::Dimension] {
        h.state_mut().switch_tool(kind);
        h.run_steps(3);
        assert!(!there(&h), "{kind:?}");
        assert_eq!(filter(&h), place);
    }
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::LassoSelect);
    h.run_steps(3);
    assert!(there(&h), "Lasso picks chains too");
    if let Some((h, _)) = super::sheet_annotations::on_sheet() {
        assert!(!there(&h), "not on a sheet");
    }
}

/// With something picked in a narrow window the switch is one button, so the selection's
/// controls keep the room.
#[test]
fn in_a_narrow_window_the_switch_is_one_button() {
    let Some(mut h) = harness_sized(740.0, 800.0) else {
        return;
    };
    let sides = rectangle(&mut h);
    let small = "Click picks whole chain";
    assert!(h.query_by_label("Chain").is_some());
    assert!(h.query_by_label(small).is_none());
    h.state_mut().drawing.editor.selection = [sides[0]].into();
    h.run();
    assert!(h.query_by_label("Chain").is_none());
    let filter = h.get_by_label("Selection filter").rect();
    let at = h.get_by_label(small).rect();
    assert!(at.right() < filter.left() && at.width() < 25.0, "{at:?}");
    h.get_by_label(small).click();
    h.run();
    assert!(!h.state().drawing.editor.prefs.pick_chains);
    assert_eq!(h.get_by_label("Selection filter").rect(), filter);
}
