//! Chain dimensions as in SolidWorks (#700): with the Dimension tool in Chain mode, click a
//! base and then further points or lines in a row; each click adds the next dimension, from
//! the entity before, all on one line, until Esc, Enter or a right-click.
//!
//! And a sheet's chain edited as one afterwards: a point added or taken out, the chain moved
//! by one of its dimensions, EQ on all of it; a sheet radius switched to a diameter.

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

/// A finished row stays picked, and dragging any one's line moves them all at once, in one
/// undo step (#782).
#[test]
fn a_finished_row_stays_picked_and_moves_together() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -30.0), DVec2::new(70.0, 30.0));
    let at = [
        DVec2::new(0.0, 0.0),
        DVec2::new(15.0, 0.0),
        DVec2::new(30.0, 0.0),
        DVec2::new(45.0, 0.0),
    ];
    points(&mut h, &at);
    chain_mode(&mut h);
    for q in at {
        click_world(&mut h, q);
    }
    h.key_press(Key::Escape);
    h.run();
    let row: Vec<ConstraintId> = dims(&h).into_iter().map(|(id, _)| id).collect();
    assert!(row.len() >= 3, "{row:?}");
    for id in &row {
        assert!(
            h.state()
                .annotation_picked(drift_core::AnnotationRef::Dimension(*id)),
            "{id:?} picked with its row"
        );
    }
    let before = handles(&h);
    // Still in the Dimension tool: drag the second one's line, beside its label, up 30 px.
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    let app = h.state();
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        app.drawing.view.canvas_rect,
    );
    let second = app
        .layout_dimensions(&painter, &screen_map(&h))
        .into_iter()
        .nth(1)
        .unwrap();
    let from = match &second.shape {
        crate::annotations::DimShape::Linear { d, .. } => {
            let clear = second.text_rect.expand(crate::annotations::TEXT_REACH);
            (0..=20)
                .map(|k| d[0] + (d[1] - d[0]) * (0.05 + 0.045 * k as f32))
                .find(|p| !clear.contains(*p))
                .expect("line beside the label")
        }
        _ => panic!("not linear"),
    };
    let to = from + egui::vec2(0.0, -30.0);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    let after = handles(&h);
    for (b, a) in before.iter().zip(&after) {
        assert!(
            (a.y - (b.y - 30.0)).abs() < 2.0,
            "moved together: {b:?} -> {a:?}"
        );
    }
    // One undo puts them all back.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    for (b, a) in before.iter().zip(handles(&h)) {
        assert!((a.y - b.y).abs() < 0.5, "back: {b:?} -> {a:?}");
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

// ----- A sheet's chain, edited as one ---------------------------------------------------------

use crate::commands::Command;
use crate::sheet_notes::tests::{Plan, plan};
use drift_core::{SheetAnnotation, SheetAnnotationId};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// [`sheet_chain`]'s app, its plan, the points along the line and the chain's dimensions.
type SheetChain = (
    Harness<'static, DriftApp>,
    Plan,
    Vec<EntityId>,
    Vec<SheetAnnotationId>,
);

/// The app showing the plan's sheet (a 1000 mm line in a 1:10 view, from (150, 150) to
/// (250, 150) on the paper), with points along the line at `xs` (model mm) and a horizontal
/// sheet dimension between each two neighbours of its ends and those points, all 10 mm
/// under the line on the paper: one chain.
fn sheet_chain(xs: &[f64]) -> Option<SheetChain> {
    let mut h = harness()?;
    let p = plan();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut along = vec![p.a];
    along.extend(xs.iter().map(|x| ed.doc.add_point(V(*x, 0.0))));
    along.push(p.b);
    let ids = along
        .windows(2)
        .map(|w| {
            let c = Constraint::HorizontalDistance {
                a: w[0],
                b: w[1],
                value: 0.0,
            };
            let dim = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -10.0)));
            ed.doc.add_sheet_annotation(p.sheet, dim).unwrap()
        })
        .collect();
    ed.commit("Chain");
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    Some((h, p, along, ids))
}

/// Where a paper point is on screen in the sheet editor.
fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> egui::Pos2 {
    let app = h.state();
    app.paper_map(app.drawing.view.canvas_rect).to_screen(p)
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

/// The sheet's dimensions in order along the row: what each measures now (mm), where its
/// line is on the paper (y, mm) and its note.
fn links(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<(f64, f64, drift_core::DimNote)> {
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(p.sheet).unwrap();
    let mut out: Vec<_> = sheet
        .annotations
        .values()
        .filter_map(|a| match a {
            SheetAnnotation::Dimension {
                port,
                measure,
                label,
                note,
                ..
            } => {
                let view = doc.port_view(sheet, *port)?;
                let anchor = drift_edit::labels::dimension_anchor(doc, measure)?;
                let at = view.to_paper(anchor) + (*label)?;
                let value = drift_solver::measure(doc, measure)?;
                Some((at.x, value, at.y, note.clone()))
            }
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|(_, v, y, n)| (v, y, n)).collect()
}

fn lengths(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<f64> {
    links(h, p).into_iter().map(|l| l.0.round()).collect()
}

fn undo_depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn enabled(h: &mut Harness<'_, DriftApp>, command: Command) -> bool {
    let spec = crate::commands::spec(command).expect("a listed command");
    spec.when.holds(h.state_mut())
}

fn run_command(h: &mut Harness<'_, DriftApp>, command: Command) {
    let ctx = h.ctx.clone();
    assert!(enabled(h, command), "{command:?} can run");
    h.state_mut().run_command(&ctx, command);
    h.run();
}

/// A spot on sheet dimension `id`'s dimension line on screen, clear of its text.
fn on_line(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> egui::Pos2 {
    let app = h.state();
    let doc = &app.drawing.editor.doc;
    let layouts = app.sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
    let l = layouts.iter().find(|l| l.id == id).expect("laid out");
    let crate::sheet_notes::SheetShape::Dimension(d) = &l.shape else {
        panic!("a dimension")
    };
    let crate::annotations::DimShape::Linear { d: line, .. } = &d.shape else {
        panic!("a linear dimension")
    };
    let clear = d.text_rect.expand(crate::annotations::TEXT_REACH + 2.0);
    (0..=20)
        .map(|k| line[0] + (line[1] - line[0]) * (0.05 + 0.045 * k as f32))
        .find(|q| !clear.contains(*q))
        .expect("line beside the label")
}

fn drag(h: &mut Harness<'_, DriftApp>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    button(h, to, false);
    h.run();
}

#[test]
fn adding_a_point_to_a_sheet_chain_splits_one_link_in_one_undo_step() {
    // Two dimensions, 700 and 300, and a loose point at 400 under the first.
    let Some((mut h, p, _, ids)) = sheet_chain(&[700.0]) else {
        return;
    };
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.add_point(V(400.0, 0.0));
        ed.doc.add_point(V(1300.0, 0.0));
        ed.commit("Points");
    }
    h.run();
    assert_eq!(lengths(&h, &p), vec![700.0, 300.0]);
    // Nothing picked: the command has nothing to work on.
    assert!(!enabled(&mut h, Command::AddChainPoint));
    // Picked by the other dimension of the chain: the click still splits the one across it.
    h.state_mut().pick_sheet_annotation(Some(ids[1]));
    h.run();
    let depth = undo_depth(&h);
    run_command(&mut h, Command::AddChainPoint);
    assert!(h.state().drawing.view.sheet_chain_aim.is_some());
    assert_eq!(undo_depth(&h), depth, "nothing made yet");
    // The point at 400 mm: 190 mm across the paper.
    click_paper(&mut h, V(190.0, 150.0));
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0]);
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    // All still on the chain's line, and drawn as one chain.
    for (_, y, _) in links(&h, &p) {
        assert!((y - 140.0).abs() < 1e-9, "on the line: {y}");
    }
    let doc = &h.state().drawing.editor.doc;
    let layouts = h.state().sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
    assert_eq!(crate::sheet_notes::chain_of(&layouts, ids[0]).len(), 3);
    // A click on nothing adds nothing, and the next click still counts: past the end, the
    // chain grows (the point at 1300 mm, 280 mm across the paper).
    click_paper(&mut h, V(205.0, 165.0));
    assert_eq!(undo_depth(&h), depth + 1);
    click_paper(&mut h, V(280.0, 150.0));
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0, 300.0]);
    assert_eq!(undo_depth(&h), depth + 2);
    // Esc stops it; a click then adds nothing.
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.sheet_chain_aim.is_none());
    // Each undo takes back one point.
    h.state_mut().undo();
    h.run();
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0]);
    h.state_mut().undo();
    h.run();
    assert_eq!(lengths(&h, &p), vec![700.0, 300.0]);
    assert_eq!(undo_depth(&h), depth);
}

#[test]
fn removing_a_point_merges_two_links() {
    let Some((mut h, p, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0]);
    h.state_mut().pick_sheet_annotation(Some(ids[2]));
    h.run();
    let depth = undo_depth(&h);
    run_command(&mut h, Command::RemoveChainPoint);
    // Off every point of the chain: nothing goes.
    click_paper(&mut h, V(205.0, 140.0));
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0]);
    assert_eq!(undo_depth(&h), depth);
    // On the extension line of the point at 400 mm (190 mm across the paper).
    click_paper(&mut h, V(190.0, 143.0));
    assert_eq!(lengths(&h, &p), vec![700.0, 300.0]);
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    for (_, y, _) in links(&h, &p) {
        assert!((y - 140.0).abs() < 1e-9, "on the line: {y}");
    }
    // The chain's end point: its end dimension goes (the one the chain was found from),
    // and with one left there is no more to take out.
    click_paper(&mut h, V(250.0, 143.0));
    assert_eq!(lengths(&h, &p), vec![700.0]);
    assert_eq!(undo_depth(&h), depth + 2);
    assert!(h.state().drawing.view.sheet_chain_aim.is_none());
    assert_eq!(
        h.state().picked_sheet_annotation().map(|(_, id)| id),
        Some(ids[0]),
        "what is left is picked"
    );
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert_eq!(lengths(&h, &p), vec![400.0, 300.0, 300.0]);
}

/// (By its dimension line: by its text, a label slides alone, as #780 made it.)
#[test]
fn dragging_one_label_moves_the_whole_chain() {
    let Some((mut h, p, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    let zoom = f64::from(h.state().drawing.view.preview.zoom);
    let depth = undo_depth(&h);
    // None picked: the middle one dragged by its line, 30 points down the screen.
    let from = on_line(&h, &p, ids[1]);
    drag(&mut h, from, from + egui::vec2(0.0, 30.0));
    let want = 140.0 - 30.0 / zoom;
    for (_, y, _) in links(&h, &p) {
        assert!((y - want).abs() < 1e-6, "moved together: {y} {want}");
    }
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    assert_eq!(
        h.state().picked_sheet_annotations().len(),
        1,
        "only the one dragged is picked"
    );
    h.state_mut().undo();
    h.run();
    for (_, y, _) in links(&h, &p) {
        assert!((y - 140.0).abs() < 1e-9, "back: {y}");
    }
    // Alt: the one dragged leaves the chain.
    let from = on_line(&h, &p, ids[1]);
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    drag(&mut h, from, from + egui::vec2(0.0, 30.0));
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    let ys: Vec<f64> = links(&h, &p).into_iter().map(|l| l.1).collect();
    assert!((ys[0] - 140.0).abs() < 1e-9 && (ys[2] - 140.0).abs() < 1e-9);
    assert!((ys[1] - want).abs() < 1e-6, "alone: {ys:?}");
    assert_eq!(undo_depth(&h), depth + 1);
}

#[test]
fn eq_marks_every_link() {
    // Four dimensions of 250, and an overall under them.
    let Some((mut h, p, along, ids)) = sheet_chain(&[250.0, 500.0, 750.0]) else {
        return;
    };
    let overall = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let c = Constraint::HorizontalDistance {
            a: along[0],
            b: along[4],
            value: 0.0,
        };
        let dim = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -20.0)));
        let id = ed.doc.add_sheet_annotation(p.sheet, dim).unwrap();
        ed.commit("Overall");
        id
    };
    h.run();
    let note = |h: &Harness<'_, DriftApp>, id| match h
        .state()
        .drawing
        .editor
        .doc
        .sheet_annotation(p.sheet, id)
    {
        Some(SheetAnnotation::Dimension { note, .. }) => note.clone(),
        other => panic!("a dimension, not {other:?}"),
    };
    // Select chain from one of them: the four, not the overall on its own line.
    h.state_mut().pick_sheet_annotation(Some(ids[2]));
    h.run();
    let depth = undo_depth(&h);
    run_command(&mut h, Command::SelectDimensionChain);
    assert_eq!(
        h.state().picked_sheet_annotations(),
        ids.iter().copied().collect()
    );
    assert_eq!(undo_depth(&h), depth, "picking is no step");
    // EQ from one picked alone works on its chain too.
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    run_command(&mut h, Command::ChainEq);
    for id in &ids {
        assert_eq!(note(&h, *id).text, "EQ");
    }
    assert_eq!(note(&h, overall).text, "", "the overall keeps its value");
    assert_eq!(note(&h, overall).below, "4 \u{d7} 250");
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    // Drawn so: every one of the chain reads EQ.
    let doc = &h.state().drawing.editor.doc;
    let layouts = h.state().sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
    for l in layouts.iter().filter(|l| ids.contains(&l.id)) {
        let crate::sheet_notes::SheetShape::Dimension(d) = &l.shape else {
            panic!("a dimension")
        };
        assert_eq!(d.label.plain(), "EQ");
    }
    // Again: the values, and the overall's line goes.
    run_command(&mut h, Command::ChainEq);
    for id in ids.iter().chain([&overall]) {
        assert!(note(&h, *id).is_empty(), "{:?}", note(&h, *id));
    }
    assert_eq!(undo_depth(&h), depth + 2);
    h.state_mut().undo();
    h.run();
    assert_eq!(note(&h, ids[3]).text, "EQ");
    // What is written under the overall by hand is left alone.
    h.state_mut().undo();
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut a = ed.doc.sheet_annotation(p.sheet, overall).unwrap().clone();
        if let SheetAnnotation::Dimension { note, .. } = &mut a {
            note.below = "CLEAR".into();
        }
        ed.set_sheet_annotation(p.sheet, overall, a, "Text")
            .unwrap();
    }
    h.run();
    run_command(&mut h, Command::ChainEq);
    assert_eq!(note(&h, ids[1]).text, "EQ");
    assert_eq!(note(&h, overall).below, "CLEAR");
    // What EQ writes there is in the overall's own units (#805).
    h.state_mut().undo();
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut a = ed.doc.sheet_annotation(p.sheet, overall).unwrap().clone();
        a.set_look(drift_core::StyleOverride {
            unit: Some(drift_core::LengthFormat::Metre),
            decimals: Some(3),
            trailing_zeros: Some(true),
            ..Default::default()
        });
        if let SheetAnnotation::Dimension { note, .. } = &mut a {
            note.below.clear();
        }
        ed.set_sheet_annotation(p.sheet, overall, a, "Units")
            .unwrap();
    }
    h.run();
    run_command(&mut h, Command::ChainEq);
    assert_eq!(note(&h, overall).below, "4 \u{d7} 0.250");
}

#[test]
fn a_sheet_radius_switches_to_a_diameter() {
    let Some((mut h, p, _, _)) = sheet_chain(&[]) else {
        return;
    };
    // A circle of radius 200 in the view, and the sheet's radius dimension of it.
    let (circle, id) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let centre = ed.doc.add_point(V(500.0, 0.0));
        let circle = ed.doc.add_circle(centre, 200.0).unwrap();
        let c = Constraint::Radius {
            curve: circle,
            value: 0.0,
        };
        let dim = SheetAnnotation::dimension(p.port, c, Some(V(15.0, 15.0)));
        let id = ed.doc.add_sheet_annotation(p.sheet, dim).unwrap();
        ed.commit("Radius");
        (circle, id)
    };
    h.state_mut().pick_sheet_annotation(Some(id));
    h.run();
    h.run();
    let read = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let Some(SheetAnnotation::Dimension { measure, label, .. }) =
            doc.sheet_annotation(p.sheet, id)
        else {
            panic!("the dimension")
        };
        let layouts = h.state().sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
        let text = match &layouts.iter().find(|l| l.id == id).expect("laid out").shape {
            crate::sheet_notes::SheetShape::Dimension(d) => d.label.plain(),
            _ => panic!("a dimension"),
        };
        (*measure, *label, text)
    };
    let (was, label, text) = read(&h);
    assert!(matches!(was, Constraint::Radius { curve, .. } if curve == circle));
    assert_eq!(text, "R200");
    let depth = undo_depth(&h);
    // The Inspector's Radius | Diameter.
    h.get_by_label("Diameter").click();
    h.run();
    h.run();
    let (now, kept, text) = read(&h);
    assert!(
        matches!(now, Constraint::Diameter { curve, .. } if curve == circle),
        "{now:?}"
    );
    assert_eq!(kept, label, "its label stays where it was");
    assert_eq!(text, "\u{d8}400");
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    assert_eq!(
        h.state().picked_sheet_annotation().map(|(_, a)| a),
        Some(id),
        "still picked"
    );
    // And back.
    h.get_by_label("Radius").click();
    h.run();
    h.run();
    assert!(matches!(read(&h).0, Constraint::Radius { .. }));
    assert_eq!(undo_depth(&h), depth + 2);
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert!(matches!(read(&h).0, Constraint::Radius { .. }));
    assert_eq!(undo_depth(&h), depth);
}

#[test]
fn a_double_click_on_a_sheet_dimension_that_drives_nothing_picks_its_chain() {
    let Some((mut h, p, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    let depth = undo_depth(&h);
    let at = on_line(&h, &p, ids[1]);
    // (The harness's frames are a quarter of a second apart: the two clicks land within a
    // second, and longer than that after any click before.)
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..2 {
        button(&h, at, true);
        h.step();
        button(&h, at, false);
        h.step();
    }
    h.run();
    assert_eq!(
        h.state().picked_sheet_annotations(),
        ids.iter().copied().collect()
    );
    assert_eq!(
        h.state().picked_sheet_annotation().map(|(_, id)| id),
        Some(ids[1]),
        "the one clicked is the one shown"
    );
    assert!(h.state().drawing.dimension_edit.is_none());
    assert_eq!(undo_depth(&h), depth, "picking is no step");
    // Its right-click menu has the chain's commands.
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: EguiModifiers::NONE,
    });
    h.run();
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: EguiModifiers::NONE,
    });
    h.run();
    h.run();
    for item in [
        "Select dimension chain",
        "Add point to chain",
        "Remove point from chain",
        "EQ on chain",
    ] {
        assert!(h.query_by_label(item).is_some(), "{item} on the menu");
    }
}

#[test]
fn select_chain_and_eq_work_on_the_models_chain() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -30.0), DVec2::new(70.0, 30.0));
    let at = [0.0, 15.0, 30.0, 45.0].map(|x| DVec2::new(x, 0.0));
    points(&mut h, &at);
    chain_mode(&mut h);
    for q in at {
        click_world(&mut h, q);
    }
    h.key_press(Key::Escape);
    h.run();
    let row: Vec<ConstraintId> = dims(&h).into_iter().map(|(id, _)| id).collect();
    assert_eq!(row.len(), 3);
    // One of them picked alone.
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().drawing.editor.annotation_picks.clear();
    h.state_mut().drawing.selected_constraint = Some(row[1]);
    h.run();
    assert_eq!(h.state().picked_annotations().len(), 1);
    let depth = undo_depth(&h);
    run_command(&mut h, Command::SelectDimensionChain);
    for id in &row {
        assert!(
            h.state()
                .annotation_picked(drift_core::AnnotationRef::Dimension(*id)),
            "{id:?} picked with its chain"
        );
    }
    assert_eq!(undo_depth(&h), depth, "picking is no step");
    run_command(&mut h, Command::ChainEq);
    let text = |h: &Harness<'_, DriftApp>, id| {
        let doc = &h.state().drawing.editor.doc;
        doc.dim_note(id).map(|n| n.text.clone()).unwrap_or_default()
    };
    for id in &row {
        assert_eq!(text(&h, *id), "EQ");
    }
    assert_eq!(undo_depth(&h), depth + 1, "one undo step");
    // The dimensions still hold their values.
    assert!(dims(&h).iter().all(|(_, c)| c.value() == Some(15.0)));
    run_command(&mut h, Command::ChainEq);
    for id in &row {
        assert_eq!(text(&h, *id), "");
    }
    // The sheet's Add point has nothing to work on in the model.
    assert!(!enabled(&mut h, Command::AddChainPoint));
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

fn sheet_note(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> drift_core::DimNote {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Dimension { note, .. }) => note.clone(),
        other => panic!("a dimension, not {other:?}"),
    }
}

/// A horizontal sheet dimension between two new points at `x` (model mm), its line where
/// [`sheet_chain`]'s is.
fn loose(h: &mut Harness<'_, DriftApp>, p: &Plan, x: [f64; 2]) -> SheetAnnotationId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let [a, b] = x.map(|x| ed.doc.add_point(V(x, 0.0)));
    let c = Constraint::HorizontalDistance { a, b, value: 0.0 };
    let dim = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -10.0)));
    let id = ed.doc.add_sheet_annotation(p.sheet, dim).unwrap();
    ed.commit("Loose");
    h.run();
    id
}

/// A dimension on the chain's line that doesn't meet it (a gap between) is not of the
/// chain: it stays when the chain is dragged, and Select dimension chain leaves it.
#[test]
fn a_dimension_past_a_gap_on_the_line_is_not_of_the_chain() {
    let Some((mut h, p, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    let far = loose(&mut h, &p, [1150.0, 1350.0]);
    let doc = &h.state().drawing.editor.doc;
    let layouts = h.state().sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
    assert_eq!(
        crate::sheet_notes::chain_of(&layouts, ids[0]).len(),
        4,
        "drawn as one chain with the rest"
    );
    let zoom = f64::from(h.state().drawing.view.preview.zoom);
    let from = on_line(&h, &p, ids[1]);
    drag(&mut h, from, from + egui::vec2(0.0, 30.0));
    let ys: Vec<f64> = links(&h, &p).into_iter().map(|l| l.1).collect();
    let want = 140.0 - 30.0 / zoom;
    for y in &ys[..3] {
        assert!((y - want).abs() < 1e-6, "the chain moved: {ys:?}");
    }
    assert!((ys[3] - 140.0).abs() < 1e-9, "the far one stayed: {ys:?}");
    h.state_mut().undo();
    h.run();
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    run_command(&mut h, Command::SelectDimensionChain);
    assert_eq!(
        h.state().picked_sheet_annotations(),
        ids.iter().copied().collect()
    );
    // The far one is on its own.
    h.state_mut().pick_sheet_annotation(Some(far));
    h.run();
    run_command(&mut h, Command::SelectDimensionChain);
    assert_eq!(h.state().picked_sheet_annotations().len(), 1);
    assert!(status(&h).contains("on its own"), "{}", status(&h));
}

/// EQ's count under the overall goes with the EQ even after the geometry has changed, a
/// chain that isn't equal says so, and text written on a dimension is not written over.
#[test]
fn eq_keeps_text_of_its_own_and_takes_its_count_off_a_changed_chain() {
    let Some((mut h, p, along, ids)) = sheet_chain(&[250.0, 500.0, 750.0]) else {
        return;
    };
    let overall = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let c = Constraint::HorizontalDistance {
            a: along[0],
            b: along[4],
            value: 0.0,
        };
        let dim = SheetAnnotation::dimension(p.port, c, Some(V(0.0, -20.0)));
        let id = ed.doc.add_sheet_annotation(p.sheet, dim).unwrap();
        ed.commit("Overall");
        id
    };
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    run_command(&mut h, Command::ChainEq);
    assert_eq!(sheet_note(&h, &p, overall).below, "4 \u{d7} 250");
    assert!(!status(&h).contains("not all the same"), "{}", status(&h));
    // A point of the chain moves in the model: 250, 250, 300, 200.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.set_point(along[3], V(800.0, 0.0)).unwrap();
        ed.commit("Move");
    }
    h.run();
    // (With the overall, in order of their middles.)
    assert_eq!(lengths(&h, &p), [250.0, 250.0, 1000.0, 300.0, 200.0]);
    // Off: the values again, and the count under the overall goes though it is out of date.
    run_command(&mut h, Command::ChainEq);
    for id in ids.iter().chain([&overall]) {
        let note = sheet_note(&h, &p, *id);
        assert!(note.is_empty(), "{note:?}");
    }
    // One of them has text of its own. On again: it keeps it, the rest read EQ, nothing is
    // counted under the overall, and the status line says they differ.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut a = ed.doc.sheet_annotation(p.sheet, ids[1]).unwrap().clone();
        if let SheetAnnotation::Dimension { note, .. } = &mut a {
            note.text = "TYP".into();
        }
        ed.set_sheet_annotation(p.sheet, ids[1], a, "Text").unwrap();
    }
    h.run();
    run_command(&mut h, Command::ChainEq);
    let texts = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        ids.iter().map(|id| sheet_note(h, &p, *id).text).collect()
    };
    assert_eq!(texts(&h), ["EQ", "TYP", "EQ", "EQ"]);
    assert_eq!(sheet_note(&h, &p, overall).below, "");
    assert!(
        status(&h).contains("3 dimensions read EQ"),
        "{}",
        status(&h)
    );
    assert!(status(&h).contains("not all the same"), "{}", status(&h));
    assert!(
        status(&h).contains("1 with text of its own"),
        "{}",
        status(&h)
    );
    run_command(&mut h, Command::ChainEq);
    assert_eq!(texts(&h), ["", "TYP", "", ""]);
    // Picked together with their overall: the overall is not one of the equal ones.
    let all: std::collections::BTreeSet<_> = ids.iter().copied().chain([overall]).collect();
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.state_mut().pick_sheet_annotations(all);
    h.run();
    run_command(&mut h, Command::ChainEq);
    assert_eq!(texts(&h), ["EQ", "TYP", "EQ", "EQ"]);
    assert_eq!(sheet_note(&h, &p, overall).text, "");
}

/// While Remove point takes clicks they are the chain's: a right-click stops it and opens
/// no menu, and two quick clicks are no double-click on the dimension.
#[test]
fn a_right_click_stops_a_chain_taking_clicks_and_opens_no_menu() {
    let Some((mut h, p, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    run_command(&mut h, Command::RemoveChainPoint);
    assert!(status(&h).contains("Esc or right-click to stop"));
    // Two quick clicks on the extension line of the point at 400 mm, by the chain's line:
    // the point goes, and the second click neither picks the chain nor says anything else.
    let at = on_paper(&h, V(190.0, 140.5));
    h.hover_at(at);
    h.run();
    for _ in 0..2 {
        button(&h, at, true);
        h.step();
        button(&h, at, false);
        h.step();
    }
    h.run();
    assert_eq!(lengths(&h, &p), vec![700.0, 300.0]);
    assert_eq!(h.state().picked_sheet_annotations().len(), 1);
    assert!(!status(&h).contains("only measure"), "{}", status(&h));
    assert!(h.state().drawing.view.sheet_chain_aim.is_some());
    // A right-click on bare paper stops it; the dimension's menu does not open.
    let bare = on_paper(&h, V(205.0, 120.0));
    h.hover_at(bare);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: bare,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
    h.run();
    assert!(h.state().drawing.view.sheet_chain_aim.is_none());
    assert!(h.query_by_label("EQ on chain").is_none(), "no menu");
    assert_eq!(lengths(&h, &p), vec![700.0, 300.0]);
}

/// A sheet dimension switched to a diameter is still the model's radius dimension of that
/// circle, shown the other way: a double-click on it opens that dimension's value.
#[test]
fn a_sheet_diameter_of_a_circle_the_model_drives_by_its_radius_still_opens_its_value() {
    let Some((mut h, p, _, _)) = sheet_chain(&[]) else {
        return;
    };
    let (driving, id) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let centre = ed.doc.add_point(V(500.0, 0.0));
        let curve = ed.doc.add_circle(centre, 200.0).unwrap();
        let driving = ed
            .doc
            .add_constraint(Constraint::Radius {
                curve,
                value: 200.0,
            })
            .unwrap();
        let c = Constraint::Diameter { curve, value: 0.0 };
        let dim = SheetAnnotation::dimension(p.port, c, Some(V(15.0, 15.0)));
        let id = ed.doc.add_sheet_annotation(p.sheet, dim).unwrap();
        ed.commit("Diameter");
        (driving, id)
    };
    h.run();
    h.run();
    let at = {
        let doc = &h.state().drawing.editor.doc;
        let layouts = h.state().sheet_layouts(&h.ctx, doc.sheet(p.sheet).unwrap());
        match &layouts.iter().find(|l| l.id == id).expect("laid out").shape {
            crate::sheet_notes::SheetShape::Dimension(d) => d.text_rect.center(),
            _ => panic!("a dimension"),
        }
    };
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..2 {
        button(&h, at, true);
        h.step();
        button(&h, at, false);
        h.step();
    }
    h.run();
    let open = h.state().drawing.dimension_edit.as_ref().map(|e| e.id);
    assert_eq!(open, Some(driving));
}

/// A chain taking clicks says so in the status bar for as long as it does (the message at
/// the foot of the sheet goes after a moment), and nothing is painted over the paper for it.
#[test]
fn the_status_bar_says_a_chain_is_taking_clicks() {
    use crate::app::dim_chain::{ADD_HINT, REMOVE_HINT};
    let Some((mut h, _, _, ids)) = sheet_chain(&[400.0, 700.0]) else {
        return;
    };
    let resting = "Drag a view to move it";
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    assert!(h.query_by_label_contains(resting).is_some());
    for (command, step) in [
        (Command::AddChainPoint, ADD_HINT),
        (Command::RemoveChainPoint, REMOVE_HINT),
    ] {
        run_command(&mut h, command);
        // With the message of the moment gone, the status bar still says it.
        h.state_mut().status = None;
        h.run();
        h.run();
        assert!(h.state().drawing.view.sheet_chain_aim.is_some());
        assert_eq!(h.state().sheet_step_hint().as_deref(), Some(step));
        assert!(h.query_by_label_contains(step).is_some(), "{step}");
        assert!(h.query_by_label_contains(resting).is_none());
        h.key_press(Key::Escape);
        h.run();
        h.run();
        assert!(h.state().drawing.view.sheet_chain_aim.is_none());
        assert!(h.query_by_label_contains(step).is_none(), "{step}");
        assert!(h.query_by_label_contains(resting).is_some());
    }
    assert!(ADD_HINT.starts_with("Click a point in the view to add it to the chain"));
    // A tool taken up meanwhile gets the clicks, so its step is the one said.
    run_command(&mut h, Command::AddChainPoint);
    h.state_mut().status = None;
    h.run();
    assert!(h.query_by_label_contains(ADD_HINT).is_some());
    let sheet = h.state().current_sheet().expect("the sheet");
    h.state_mut()
        .start_paper_draw(sheet, crate::app::sheet_draw::PaperTool::Line);
    h.run();
    h.run();
    assert!(
        h.query_by_label_contains("Line: click where it starts")
            .is_some()
    );
    assert!(h.query_by_label_contains(ADD_HINT).is_none());
}
