//! The selection lasso: Lasso in the Select tool's flyout (or Alt+drag with Select)
//! draws a freehand outline from nothing, which picks as a selection box does (Shift adds,
//! Ctrl toggles).

use drift_core::EntityId;

use super::*;

/// A level line 20 long at height `y`.
fn line(h: &mut Harness<'_, DriftApp>, y: f64) -> EntityId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(DVec2::new(0.0, y));
    let b = ed.doc.add_point(DVec2::new(20.0, y));
    let l = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    l
}

/// Drag a lasso through the world points `path` with Lasso in hand, with `end` held
/// when it is let go. Whether a lasso showed on the way.
fn lasso(h: &mut Harness<'_, DriftApp>, path: &[DVec2], end: EguiModifiers) -> bool {
    drag_through(h, path, EguiModifiers::NONE, end)
}

/// Drag through `path` with `held` down from the press, and `end` too when it is let go.
fn drag_through(
    h: &mut Harness<'_, DriftApp>,
    path: &[DVec2],
    held: EguiModifiers,
    end: EguiModifiers,
) -> bool {
    let start = screen(h, path[0]);
    h.event(Event::ModifiersChanged(held));
    h.hover_at(start);
    h.run();
    button(h, start, true);
    h.run();
    let mut shown = false;
    // Each side in a few steps, as a hand draws it.
    for w in path.windows(2) {
        for k in 1..=4 {
            let p = w[0] + (w[1] - w[0]) * (f64::from(k) / 4.0);
            h.hover_at(screen(h, p));
            h.run();
            shown |= matches!(
                h.state().tool.overlay(),
                Some(Overlay::SelectionLasso { .. })
            );
        }
    }
    h.event(Event::ModifiersChanged(held | end));
    h.run();
    let last = screen(h, path[path.len() - 1]);
    button(h, last, false);
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    shown
}

/// Round the lines at y = `lo` .. `hi`, as a diamond (no box's shape), drawn rightwards
/// first: a window lasso.
fn round(lo: f64, hi: f64) -> Vec<DVec2> {
    let mid = (lo + hi) / 2.0;
    let v = DVec2::new;
    // (It starts well clear of the lines: a press near the corner of what is picked would
    // take hold of its handle there.)
    vec![
        v(-14.0, mid),
        v(10.0, lo - 6.0),
        v(34.0, mid),
        v(10.0, hi + 6.0),
        v(-14.0, mid + 0.5),
    ]
}

#[test]
fn a_lasso_drag_with_shift_adds_and_with_ctrl_toggles() {
    let Some(mut h) = harness() else { return };
    let [a, b, c] = [0.0, 6.0, 30.0].map(|y| line(&mut h, y));
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-60.0, -60.0),
        max: DVec2::new(80.0, 90.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    let picked = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.selection.clone();
    // Lasso, from the Select tool's flyout.
    h.get_by_label("Select").click_secondary();
    h.run();
    h.get_all_by_label("Lasso").next().unwrap().click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!(h.state().drawing.editor.prefs.select_lasso);
    // A plain lasso round a and b.
    assert!(
        lasso(&mut h, &round(0.0, 6.0), EguiModifiers::NONE),
        "a lasso showed"
    );
    assert!(h.state().tool.overlay().is_none(), "none left on screen");
    assert!(!h.state().tool.is_busy());
    assert_eq!(picked(&h), [a, b].into());
    // Shift: c too.
    lasso(&mut h, &round(30.0, 30.0), EguiModifiers::SHIFT);
    assert_eq!(picked(&h), [a, b, c].into());
    // Ctrl: b let go; and again, picked again.
    lasso(&mut h, &round(6.0, 6.0), EguiModifiers::COMMAND);
    assert_eq!(picked(&h), [a, c].into());
    lasso(&mut h, &round(6.0, 6.0), EguiModifiers::COMMAND);
    assert_eq!(picked(&h), [a, b, c].into());
    // Plain again: only what's in it.
    lasso(&mut h, &round(30.0, 30.0), EguiModifiers::NONE);
    assert_eq!(picked(&h), [c].into());
    // With nothing picked (picked, S scales), S again switches Select's box and lasso,
    // as C does the circles.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    for lasso in [false, true, false] {
        h.key_press(Key::S);
        h.run();
        assert_eq!(h.state().drawing.editor.prefs.select_lasso, lasso);
    }
    // With Select, Alt+drag still draws a lasso.
    assert!(drag_through(
        &mut h,
        &round(0.0, 6.0),
        EguiModifiers::ALT,
        EguiModifiers::NONE
    ));
    assert_eq!(picked(&h), [a, b].into());
}

/// The Select tool's flyout, and a concave lasso half drawn, window then crossing, for
/// review (target/tmp).
#[test]
fn a_lasso_as_drawn() {
    let Some(mut h) = harness() else { return };
    h.get_by_label("Select").click_secondary();
    h.run();
    let row = h.get_all_by_label("Lasso").next().unwrap().rect().center();
    h.hover_at(row);
    h.run();
    save_png("drift_ui_lasso_flyout.png", &mut h);
    // (Its tooltip is named so too.)
    h.get_all_by_label("Lasso").next().unwrap().click();
    h.run();
    for y in [0.0, 6.0, 30.0] {
        line(&mut h, y);
    }
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-60.0, -60.0),
        max: DVec2::new(80.0, 90.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    let v = DVec2::new;
    for (name, path) in [
        (
            "drift_ui_lasso_window.png",
            [
                v(-10.0, -10.0),
                v(30.0, -10.0),
                v(30.0, 40.0),
                v(10.0, 15.0),
                v(-10.0, 40.0),
            ],
        ),
        (
            "drift_ui_lasso_crossing.png",
            [
                v(30.0, -10.0),
                v(-10.0, -10.0),
                v(-10.0, 40.0),
                v(10.0, 15.0),
                v(30.0, 40.0),
            ],
        ),
    ] {
        // (Nothing picked: no quick bar under the press.)
        h.state_mut().drawing.editor.selection.clear();
        h.run();
        let start = screen(&h, path[0]);
        h.event(Event::ModifiersChanged(EguiModifiers::NONE));
        h.hover_at(start);
        h.run();
        button(&h, start, true);
        h.run();
        for w in path.windows(2) {
            for k in 1..=6 {
                h.hover_at(screen(&h, w[0] + (w[1] - w[0]) * (f64::from(k) / 6.0)));
                h.run();
            }
        }
        save_png(name, &mut h);
        button(&h, screen(&h, path[4]), false);
        h.run();
        h.event(Event::ModifiersChanged(EguiModifiers::NONE));
        h.run();
    }
}
