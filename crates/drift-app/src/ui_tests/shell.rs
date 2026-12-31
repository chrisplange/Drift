//! The frame: one top bar (menus, undo and redo, the sheet tabs, search, the panels' switch),
//! the options bar under it, and the status bar.

use super::*;
use crate::theme::bar;

fn harness_at(w: f32, h: f32) -> Option<Harness<'static, DriftApp>> {
    harness_sized(w, h)
}

fn rect(h: &Harness<'_, DriftApp>, label: &str) -> egui::Rect {
    h.get_by_label(label).rect()
}

/// The tab of a sheet (or the model's) in the top bar, if it has one. (The Sheets panel and
/// the "More sheets" menu name sheets too, lower down.)
fn tab(h: &Harness<'_, DriftApp>, label: &str) -> Option<egui::Rect> {
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .find(|r| r.bottom() <= bar::TOP)
}

fn lines(h: &Harness<'_, DriftApp>) -> usize {
    h.state()
        .drawing
        .editor
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .count()
}

/// One row holds the menus, undo and redo, the tabs, the search field and the panels'
/// switch, in that order; the tabs sit in the middle of the window; the canvas starts right
/// under the options bar. (At 1920 × 1080, the smallest window the bar is laid out for: in a
/// narrower one the menus can push the tabs off the middle.)
#[test]
fn the_top_bar_is_one_row_with_the_tabs_in_the_middle() {
    let Some(mut h) = harness_at(1920.0, 1080.0) else {
        return;
    };
    let row = [
        "File",
        "Help",
        "Undo last change",
        "Redo last change",
        "Model",
        "Add a sheet",
        "Search commands",
        "Show or hide panels",
    ]
    .map(|name| (name, rect(&h, name)));
    for (name, r) in row {
        assert!(
            r.top() >= 0.0 && r.bottom() <= bar::TOP,
            "{name} {r:?} is in the top bar"
        );
    }
    for pair in row.windows(2) {
        assert!(
            pair[0].1.right() <= pair[1].1.left() + 0.5,
            "{} {:?} is left of {} {:?}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1
        );
    }
    let (model, plus) = (rect(&h, "Model"), rect(&h, "Add a sheet"));
    let middle = (model.left() + plus.right()) / 2.0;
    assert!((middle - 960.0).abs() < 1.5, "the tabs' middle: {middle}");
    let canvas = h.state().drawing.view.canvas_rect;
    assert!(
        (canvas.top() - (bar::TOP + bar::OPTIONS + crate::app::drawings::STRIP)).abs() < 0.5,
        "the canvas starts under the two bars and the drawings' tabs: {canvas:?}"
    );
    // A sheet's tab joins the model's, and the tab shown is the selected one.
    h.get_by_label("Add a sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    h.run();
    h.run();
    let sheet = tab(&h, "A-101  Sheet 1").expect("the new sheet's tab");
    assert!(rect(&h, "Model").right() <= sheet.left() + 0.5);
    assert!(sheet.right() <= rect(&h, "Add a sheet").left() + 0.5);
    assert!(h.state().drawing.view.sheet_preview);
    h.get_by_label("Model").click();
    h.run();
    assert!(!h.state().drawing.view.sheet_preview);
}

/// Undo and redo in the top bar do what the Edit menu's do, and the panels' switch hides
/// every panel and brings them back.
#[test]
fn the_top_bar_buttons_undo_redo_and_switch_the_panels() {
    let Some(mut h) = harness() else { return };
    assert!(!h.state().drawing.editor.history.can_undo());
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, DVec2::new(-20.0, 0.0));
    click_world(&mut h, DVec2::new(20.0, 10.0));
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let drawn = lines(&h);
    assert!(drawn >= 1, "a line was drawn");
    h.get_by_label("Undo last change").click();
    h.run();
    assert!(lines(&h) < drawn, "the button undid it");
    assert!(h.state().drawing.editor.history.can_redo());
    h.get_by_label("Redo last change").click();
    h.run();
    assert_eq!(lines(&h), drawn, "and redid it");

    assert!(h.query_by_label("Inspector").is_some());
    h.get_by_label("Show or hide panels").click();
    h.run();
    h.run();
    assert!(h.state().dock_view.hide_all);
    assert!(h.query_by_label("Inspector").is_none());
    h.get_by_label("Show or hide panels").click();
    h.run();
    h.run();
    assert!(!h.state().dock_view.hide_all);
    assert!(h.query_by_label("Inspector").is_some());
}

/// With more sheets than the bar has room for, the tabs stay between the bar's two ends: the
/// sheet shown keeps its tab, and the rest are one click away under "More sheets".
#[test]
fn sheets_without_room_for_a_tab_go_under_more_sheets() {
    let Some(mut h) = harness() else { return };
    assert!(h.query_by_label("More sheets").is_none());
    for _ in 0..9 {
        h.state_mut().new_sheet_shown();
    }
    h.run();
    h.run();
    let more = rect(&h, "More sheets");
    let (from, to) = (
        rect(&h, "Redo last change").right(),
        rect(&h, "Search commands").left(),
    );
    let label = |k: usize| format!("A-10{k}  Sheet {k}");
    let tabs: Vec<(usize, egui::Rect)> = (1..=9)
        .filter_map(|k| tab(&h, &label(k)).map(|r| (k, r)))
        .collect();
    assert!(tabs.len() < 9, "not every sheet has room: {tabs:?}");
    assert!(
        tabs.iter().any(|(k, _)| *k == 9),
        "the sheet shown keeps its tab: {tabs:?}"
    );
    let model = tab(&h, "Model").expect("the model's tab");
    for r in tabs
        .iter()
        .map(|(_, r)| *r)
        .chain([model, more, rect(&h, "Add a sheet")])
    {
        assert!(
            r.left() >= from && r.right() <= to,
            "{r:?} is between the bar's ends ({from}..{to})"
        );
    }
    // A sheet without a tab, from the menu: it is shown, and has its tab now.
    let hidden = (1..=9)
        .find(|k| tabs.iter().all(|(t, _)| t != k))
        .expect("a sheet without a tab");
    h.get_by_label("More sheets").click();
    h.run();
    h.get_by_label(&label(hidden)).click();
    h.run();
    h.run();
    let shown = h.state().current_sheet().expect("a sheet is shown");
    assert_eq!(
        crate::app::sheet_editor::sheet_label(h.state().drawing.editor.doc.sheet(shown).unwrap()),
        label(hidden)
    );
    assert!(tab(&h, &label(hidden)).is_some());
}

/// In a narrow window the bar is still one row: every menu, the model's tab and the +, and
/// the search as a button of the same name; nothing runs off the window.
#[test]
fn a_narrow_window_keeps_the_top_bar_in_one_row() {
    for width in [900.0, 720.0] {
        let Some(h) = harness_at(width, 700.0) else {
            return;
        };
        let search = rect(&h, "Search commands");
        assert!(search.width() < 40.0, "{width}: search is a button");
        let row = [
            "File", "Edit", "View", "Draw", "Build", "Modify", "Object", "Annotate", "Inspect",
            "Help",
        ]
        .map(|name| {
            h.get_all_by_label(name)
                .next()
                .expect("a menu of that name")
                .rect()
        })
        .into_iter()
        .chain([
            tab(&h, "Model").expect("the model's tab"),
            rect(&h, "Add a sheet"),
            search,
            rect(&h, "Show or hide panels"),
        ])
        .collect::<Vec<_>>();
        for pair in row.windows(2) {
            assert!(
                pair[0].right() <= pair[1].left() + 0.5,
                "{width}: {:?} is left of {:?}",
                pair[0],
                pair[1]
            );
        }
        for r in &row {
            assert!(
                r.left() >= 0.0 && r.right() <= width && r.bottom() <= bar::TOP,
                "{width}: {r:?} is in the bar"
            );
        }
    }
}

/// The status bar, left to right: the hint, the snaps, what the drawing shows, the units'
/// menu, and zoom out / in round the scale bar (a percentage, on a sheet); the zoom buttons
/// zoom the canvas (the sheet, on a sheet).
#[test]
fn the_status_bar_reads_hint_snaps_shows_and_zoom() {
    let Some(mut h) = harness() else { return };
    let canvas = h.state().drawing.view.canvas_rect;
    let hint = rect(&h, &h.state().tool.hint());
    assert!(hint.left() < 20.0, "the hint starts the bar: {hint:?}");
    let order = [
        "Snap to grid",
        "Angle snap",
        "Auto relations",
        "Grid",
        "Origin axes",
        "End points",
        "Thin lines",
        "Status colors",
        "Zoom out",
        "Zoom in",
    ]
    .map(|name| (name, rect(&h, name)));
    assert!(hint.right() <= order[0].1.left());
    for (name, r) in order {
        assert!(
            r.top() > canvas.bottom() && r.bottom() <= 800.0,
            "{name} {r:?} is in the status bar"
        );
    }
    for pair in order.windows(2) {
        assert!(
            pair[0].1.right() <= pair[1].1.left() + 0.5,
            "{} is left of {}",
            pair[0].0,
            pair[1].0
        );
    }
    assert!(
        h.query_by_label_contains("Pointer").is_some(),
        "the pointer's position is read out"
    );

    let scale = h.state().drawing.view.camera.scale;
    h.get_by_label("Zoom in").click();
    h.run();
    let zoomed = h.state().drawing.view.camera.scale;
    assert!((zoomed / scale - 1.25).abs() < 1e-9, "{scale} to {zoomed}");
    h.get_by_label("Zoom out").click();
    h.run();
    assert!((h.state().drawing.view.camera.scale / scale - 1.0).abs() < 1e-9);

    // On a sheet the same buttons zoom the sheet, and leave the model's view alone.
    h.state_mut().new_sheet_shown();
    h.run();
    h.run();
    let paper = h.state().drawing.view.preview.zoom;
    h.get_by_label("Zoom in").click();
    h.run();
    let closer = h.state().drawing.view.preview.zoom;
    assert!((closer / paper - 1.25).abs() < 1e-4, "{paper} to {closer}");
    assert!((h.state().drawing.view.camera.scale / scale - 1.0).abs() < 1e-9);
}

/// Between the zoom buttons the model has a scale bar: a round length in the drawing's units
/// that is at most 60 pt on screen, and follows the zoom and the units. It opens the zoom
/// menu. A sheet, which is paper, has the percentage of its real size.
#[test]
fn the_status_bar_has_a_scale_bar_on_the_model() {
    let Some(mut h) = harness() else { return };
    let bar = |h: &Harness<'_, DriftApp>| {
        let scale = h.state().drawing.view.camera.scale;
        let units = h.state().drawing.editor.doc.units();
        crate::scale_bar::scale_bar(60.0 / scale, units.length).expect("a bar")
    };
    let read = |h: &Harness<'_, DriftApp>| format!(": the bar is {}", bar(h).label);
    let first = bar(&h);
    assert!(h.query_by_label_contains(&read(&h)).is_some(), "{first:?}");
    let on_screen = first.mm * h.state().drawing.view.camera.scale;
    assert!((24.0..=60.0).contains(&on_screen), "{on_screen} pt");

    // Zoomed well out, it stands for more.
    h.state_mut().zoom_to_percent(1.0);
    h.run();
    h.run();
    let far = bar(&h);
    assert!(far.mm > first.mm, "{far:?} after {first:?}");
    assert!(h.query_by_label_contains(&read(&h)).is_some(), "{far:?}");
    assert!(h.query_by_label_contains(&read(&h)).is_some());

    // It opens the zoom menu.
    h.get_by_label_contains(": the bar is").click();
    h.run();
    assert!(h.query_by_label("100% (life size)").is_some());
    h.key_press(egui::Key::Escape);
    h.run();

    // A sheet has the percentage.
    h.state_mut().new_sheet_shown();
    h.run();
    h.run();
    assert!(h.query_by_label_contains(": the bar is").is_none());
}

/// With more sheets than tabs, the sheet shown has its tab after the others, out of its
/// place among the sheets. Pressing that tab and letting go with a small wobble of the
/// pointer is a drop on its own spot: no sheet moves, and nothing is added to undo.
#[test]
fn a_tab_dropped_on_its_own_spot_moves_no_sheet() {
    let Some(mut h) = harness() else { return };
    for _ in 0..9 {
        h.state_mut().new_sheet_shown();
    }
    h.run();
    h.run();
    let order = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let doc = &h.state().drawing.editor.doc;
        doc.sheets()
            .map(|(_, s)| crate::app::sheet_editor::sheet_label(s))
            .collect()
    };
    let before = order(&h);
    let label = |k: usize| format!("A-10{k}  Sheet {k}");
    let shown = tab(&h, &label(9)).expect("the sheet shown keeps its tab");
    assert!(tab(&h, &label(8)).is_none(), "its neighbour has no tab");
    let undo = h
        .state()
        .drawing
        .editor
        .history
        .undo_label()
        .map(str::to_owned);
    let from = shown.center();
    drag_steps(&mut h, from, from + egui::vec2(9.0, 2.0), 3, None);
    assert_eq!(order(&h), before, "no sheet moved");
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        undo.as_deref()
    );
    assert_ne!(
        h.state().drawing.editor.history.undo_label(),
        Some("Move sheet")
    );
    // A real move still works: the tab dragged in front of the first sheet's.
    let from = tab(&h, &label(9)).expect("still there").center();
    let target = tab(&h, &label(1)).expect("the first sheet's tab");
    drag_steps(
        &mut h,
        from,
        egui::pos2(target.left() + 6.0, from.y),
        8,
        None,
    );
    assert_eq!(order(&h)[0], label(9));
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Move sheet")
    );
}

/// Undo and redo in the top bar say they can't be used while there is nothing to take back.
#[test]
fn undo_and_redo_with_nothing_to_undo_read_as_disabled() {
    use egui_kittest::kittest::NodeT as _;
    let Some(mut h) = harness() else { return };
    assert!(
        h.get_by_label("Undo last change")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        h.get_by_label("Redo last change")
            .accesskit_node()
            .is_disabled()
    );
    h.state_mut().new_sheet_shown();
    h.run();
    h.run();
    assert!(
        !h.get_by_label("Undo last change")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        h.get_by_label("Redo last change")
            .accesskit_node()
            .is_disabled()
    );
}

/// On a sheet, its paper and scale are said in the status bar, under the canvas: nothing
/// sits over the paper (a chip there covered its corner). In the model it isn't shown.
#[test]
fn a_sheets_paper_and_scale_are_in_the_status_bar() {
    let Some(mut h) = harness_at(1280.0, 700.0) else {
        return;
    };
    h.run();
    assert!(h.query_by_label("A3 landscape · No views").is_none());
    h.state_mut().new_sheet_shown();
    h.run();
    h.run();
    let canvas = h.state().drawing.view.canvas_rect;
    let said = h
        .query_all_by_label_contains("A3 landscape · ")
        .map(|n| n.rect())
        .find(|r| r.top() >= canvas.bottom())
        .expect("the paper and scale in the status bar");
    assert!(said.right() < rect(&h, "Zoom out").left());
}
