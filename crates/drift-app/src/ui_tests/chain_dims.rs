//! Chain dimensions as in SolidWorks (#700): with the Dimension tool in Chain mode, click a
//! base and then further points or lines in a row; each click adds the next dimension, from
//! the entity before, all on one line, until Esc, Enter or a right-click.

use drift_core::{Constraint, ConstraintId, DVec2, EntityId};

use super::*;

/// The view on `min`..`max`, without grid snap.
fn view(h: &mut Harness<'_, DriftApp>, min: DVec2, max: DVec2) {
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds { min, max });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
}

/// Points at `at`, in one step.
fn points(h: &mut Harness<'_, DriftApp>, at: &[DVec2]) -> Vec<EntityId> {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    ed.commit("Setup");
    ids
}

/// D, and Chain in the tool's bar.
fn chain_mode(h: &mut Harness<'_, DriftApp>) {
    h.key_press(Key::D);
    h.run();
    h.get_by_label("Chain").click();
    h.run();
    assert_eq!(
        h.state().drawing.editor.prefs.dim_mode,
        drift_edit::editor::DimMode::Chain
    );
}

/// The drawing's dimensions, in the order added.
fn dims(h: &Harness<'_, DriftApp>) -> Vec<(ConstraintId, Constraint)> {
    h.state()
        .drawing
        .editor
        .doc
        .constraints()
        .filter(|(_, c)| c.is_dimension())
        .map(|(id, c)| (id, *c))
        .collect()
}

/// Where each dimension's line is drawn on screen (the middle of its dimension line).
fn handles(h: &Harness<'_, DriftApp>) -> Vec<egui::Pos2> {
    let app = h.state();
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        app.drawing.view.canvas_rect,
    );
    app.layout_dimensions(&painter, &screen_map(h))
        .into_iter()
        .map(|l| match l.shape {
            crate::annotations::DimShape::Linear { d, .. } => d[0].lerp(d[1], 0.5),
            _ => panic!("a linear dimension"),
        })
        .collect()
}

fn right_click(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let pos = screen(h, p);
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
}

#[test]
fn clicking_points_in_a_row_chains_dimensions_on_one_line_until_esc() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -30.0), DVec2::new(70.0, 30.0));
    // Five points along a row, not quite level.
    let at = [
        DVec2::new(0.0, 0.0),
        DVec2::new(10.0, 0.0),
        DVec2::new(25.0, 4.0),
        DVec2::new(40.0, 0.0),
        DVec2::new(55.0, -3.0),
    ];
    let p = points(&mut h, &at);
    chain_mode(&mut h);
    // N = 5 clicks in a row, one that misses in the middle (let go).
    for (i, q) in at.iter().enumerate() {
        click_world(&mut h, *q);
        if i == 2 {
            click_world(&mut h, DVec2::new(30.0, -20.0));
        }
        assert!(
            h.state().drawing.dimension_edit.is_none(),
            "no value box in the way of the next click"
        );
    }
    h.key_press(Key::Escape);
    h.run();
    // N − 1 = 4 horizontal dimensions, each from the point before to the next.
    let got: Vec<_> = dims(&h)
        .into_iter()
        .map(|(_, c)| match c {
            Constraint::HorizontalDistance { a, b, value } => (a, b, value),
            other => panic!("a horizontal dimension, not {other:?}"),
        })
        .collect();
    let want = [(0, 1, 10.0), (1, 2, 15.0), (2, 3, 15.0), (3, 4, 15.0)];
    assert_eq!(got.len(), want.len(), "{got:?}");
    for ((a, b, value), (i, j, v)) in got.iter().zip(want) {
        assert_eq!((*a, *b), (p[i], p[j]));
        assert!((value - v).abs() < 1e-9, "{value} {v}");
    }
    // All on one line, above the points.
    let ys: Vec<f32> = handles(&h).iter().map(|q| q.y).collect();
    assert!(
        ys.iter().all(|y| (y - ys[0]).abs() < 0.5),
        "one line: {ys:?}"
    );
    assert!(ys[0] < screen(&h, at[2]).y, "above the row");
    save_png("drift_ui_chain_dimensions.png", &mut h);
    // Esc ended the chain and kept the tool: the next point starts afresh.
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    click_world(&mut h, at[0]);
    click_world(&mut h, at[4]);
    assert_eq!(dims(&h).len(), 4, "no link from the ended chain");
}

#[test]
fn a_chain_goes_vertical_from_its_first_pair_and_undo_takes_back_one_link() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-30.0, -10.0), DVec2::new(30.0, 60.0));
    let at = [
        DVec2::new(0.0, 0.0),
        DVec2::new(1.0, 12.0),
        DVec2::new(0.0, 30.0),
        DVec2::new(-2.0, 50.0),
    ];
    let p = points(&mut h, &at);
    chain_mode(&mut h);
    for q in &at[..3] {
        click_world(&mut h, *q);
    }
    assert_eq!(dims(&h).len(), 2);
    // Ctrl+Z takes back the last link; the next click chains on from the point before it.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(dims(&h).len(), 1, "one undo step per link");
    click_world(&mut h, at[3]);
    // Enter ends it.
    h.key_press(Key::Enter);
    h.run();
    let got: Vec<_> = dims(&h)
        .into_iter()
        .map(|(_, c)| match c {
            Constraint::VerticalDistance { a, b, value } => (a, b, value),
            other => panic!("a vertical dimension, not {other:?}"),
        })
        .collect();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!((got[0].0, got[0].1), (p[0], p[1]));
    assert!((got[0].2 - 12.0).abs() < 1e-9);
    assert_eq!((got[1].0, got[1].1), (p[1], p[3]), "from the point before");
    assert!((got[1].2 - 38.0).abs() < 1e-9);
    let xs: Vec<f32> = handles(&h).iter().map(|q| q.x).collect();
    assert!(
        xs.iter().all(|x| (x - xs[0]).abs() < 0.5),
        "one line: {xs:?}"
    );
}

#[test]
fn a_chain_from_a_line_runs_square_to_the_lines_until_a_right_click() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -20.0), DVec2::new(90.0, 40.0));
    // Four upright lines (wall faces, say) at x = 0, 20, 50, 80.
    let xs = [0.0, 20.0, 50.0, 80.0];
    let lines: Vec<EntityId> = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let ls = xs
            .iter()
            .map(|x| {
                let a = ed.doc.add_point(DVec2::new(*x, 0.0));
                let b = ed.doc.add_point(DVec2::new(*x, 20.0));
                ed.doc.add_line(a, b).unwrap()
            })
            .collect();
        ed.commit("Setup");
        ls
    };
    chain_mode(&mut h);
    // Click each line at a height that isn't its midpoint.
    for x in xs {
        click_world(&mut h, DVec2::new(x, 5.0));
    }
    right_click(&mut h, DVec2::new(40.0, -15.0));
    let got: Vec<_> = dims(&h)
        .into_iter()
        .map(|(_, c)| match c {
            Constraint::PointLineDistance { line, value, .. } => (line, value),
            other => panic!("a distance square to the lines, not {other:?}"),
        })
        .collect();
    assert_eq!(
        got.iter().map(|g| g.0).collect::<Vec<_>>(),
        lines[1..].to_vec(),
        "each to the next line"
    );
    for (g, v) in got.iter().zip([20.0, 30.0, 30.0]) {
        assert!((g.1 - v).abs() < 1e-9, "{got:?}");
    }
    let ys: Vec<f32> = handles(&h).iter().map(|q| q.y).collect();
    assert!(
        ys.iter().all(|y| (y - ys[0]).abs() < 0.5),
        "one line: {ys:?}"
    );
    // The right-click ended it, and the tool stays.
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    assert!(!h.state().tool.is_busy());
}
