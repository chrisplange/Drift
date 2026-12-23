//! Lines drawn on a sheet's own paper: Line, Rectangle, Circle and Arc while a sheet is shown,
//! what they print, and picking, moving, copying, editing and deleting what they made, with the
//! sheet's notes.

use drift_core::{
    LeaderEnd, LineType, LineWeight, PaperPen, PaperShape, SheetAnnotation, SheetAnnotationId,
    SheetId,
};
use drift_draft::page::Prim;
use egui::accesskit::Role;

use super::*;
use crate::app::sheet_draw::PaperTool;
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet: a 1:10 view whose frame is from (100, 100) to
/// (300, 200) on the paper.
fn on_sheet() -> Option<(Harness<'static, DriftApp>, Plan)> {
    let mut h = harness()?;
    let p = plan();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    Some((h, p))
}

fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    click(h, at);
}

fn drag(h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2) {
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

fn annotations(
    h: &Harness<'_, DriftApp>,
    sheet: SheetId,
) -> Vec<(SheetAnnotationId, SheetAnnotation)> {
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(sheet).expect("the sheet");
    sheet
        .annotations
        .iter()
        .map(|(id, a)| (*id, a.clone()))
        .collect()
}

/// The lines on the sheet: each one's shape, pen and heads.
fn lines(h: &Harness<'_, DriftApp>, sheet: SheetId) -> Vec<(PaperShape, PaperPen, [LeaderEnd; 2])> {
    annotations(h, sheet)
        .into_iter()
        .filter_map(|(_, a)| match a {
            SheetAnnotation::Line { shape, pen, ends } => Some((shape, pen, ends)),
            _ => None,
        })
        .collect()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 0.05
}

/// A polyline's corners (panics for a circle or an arc).
fn corners(shape: &PaperShape) -> (Vec<DVec2>, bool) {
    match shape {
        PaperShape::Polyline { points, closed } => (points.clone(), *closed),
        other => panic!("not a polyline: {other:?}"),
    }
}

/// The menu on the Inspector row labelled `row`.
fn menu_on(h: &Harness<'_, DriftApp>, row: &str) -> egui::Rect {
    let label = h
        .query_all_by_label(row)
        .map(|n| n.rect())
        .find(|r| r.left() > h.state().drawing.view.canvas_rect.right())
        .unwrap_or_else(|| panic!("the {row} row"));
    h.query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .map(|n| n.rect())
        .find(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
        .unwrap_or_else(|| panic!("the {row} menu"))
}

/// Open the menu on row `row` and choose `item` from it.
fn choose(h: &mut Harness<'_, DriftApp>, row: &str, item: &str) {
    let menu = menu_on(h, row);
    click(h, menu.center());
    let at = h
        .query_all_by_label(item)
        .map(|n| n.rect())
        .filter(|r| !menu.contains(r.center()))
        .map(|r| r.center())
        .min_by(|a, b| {
            a.distance(menu.center())
                .total_cmp(&b.distance(menu.center()))
        })
        .unwrap_or_else(|| panic!("{item} in the menu"));
    click(h, at);
}

/// The page the sheet's preview shows: what prints.
fn page(h: &mut Harness<'_, DriftApp>) -> drift_draft::page::Drawing {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    d.clone()
}

#[test]
fn a_line_drawn_on_a_sheet_prints_with_its_weight_and_arrowhead() {
    let Some((mut h, p)) = on_sheet() else { return };
    let before = depth(&h);
    // Line, from the sheet's rail: two clicks on the paper and Enter.
    h.get_by_label("Line").click();
    h.run();
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    click_paper(&mut h, V(40.0, 60.0));
    click_paper(&mut h, V(90.0, 60.0));
    // (Nothing is in the drawing until it is finished.)
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before);
    h.key_press(Key::Enter);
    h.run();
    let all = lines(&h, p.sheet);
    let [(shape, pen, ends)] = &all[..] else {
        panic!("one line: {all:?}");
    };
    let (points, closed) = corners(shape);
    assert!(!closed && points.len() == 2, "{points:?}");
    assert!(
        near(points[0], V(40.0, 60.0)) && near(points[1], V(90.0, 60.0)),
        "{points:?}"
    );
    assert_eq!((*pen, *ends), (PaperPen::default(), [LeaderEnd::None; 2]));
    assert_eq!(depth(&h), before + 1, "one step");
    // It is the sheet's alone: nothing was made in the model.
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.iter().count(), plan().ed.doc.iter().count());
    assert!(doc.sheet(p.other).unwrap().annotations.is_empty());
    // It is picked, with the tool still in hand for the next; Esc puts the tool down.
    let id = h.state().picked_sheet_annotation().expect("picked").1;
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Line));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_tool(), None);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));

    // The Inspector: a heavy line with an arrowhead at its end, one step each.
    choose(&mut h, "Weight", "0.70 mm");
    choose(&mut h, "End", "Arrow");
    let all = lines(&h, p.sheet);
    assert_eq!(all[0].1.weight, LineWeight(70));
    assert_eq!(all[0].2, [LeaderEnd::None, LeaderEnd::Arrow]);
    assert_eq!(depth(&h), before + 3);

    // The page: the line in its weight, stopping inside its head, and the head solid with
    // its tip where the line ends.
    let d = page(&mut h);
    let heavy: Vec<_> = d
        .items
        .iter()
        .filter(|i| (i.pen.width - 0.7).abs() < 1e-9)
        .collect();
    let stroke = heavy
        .iter()
        .find_map(|i| match i.prim {
            Prim::Line(a, b) => Some((a, b, i.pen)),
            _ => None,
        })
        .expect("the line on the page");
    assert!(near(stroke.0, V(40.0, 60.0)), "{stroke:?}");
    assert!((stroke.1.y - 60.0).abs() < 0.05 && stroke.1.x < 89.9 && stroke.1.x > 85.0);
    assert_eq!(stroke.2.line_type, LineType::Continuous);
    let head = heavy
        .iter()
        .find_map(|i| match &i.prim {
            Prim::Fill {
                rings, mask: false, ..
            } => Some(rings[0].clone()),
            _ => None,
        })
        .expect("its arrowhead on the page");
    assert_eq!(head.len(), 3);
    assert!(near(head[1], V(90.0, 60.0)), "{head:?}");
    assert!(head[0].x < 88.0 && head[2].x < 88.0, "{head:?}");

    // A line type and it prints dashed.
    choose(&mut h, "Line type", "Phantom");
    let d = page(&mut h);
    assert!(d.items.iter().any(|i| matches!(i.prim, Prim::Line(..))
        && i.pen.line_type == LineType::Phantom
        && (i.pen.width - 0.7).abs() < 1e-9));

    // Undo takes each step back, the line last.
    for _ in 0..3 {
        h.state_mut().undo();
        h.run();
    }
    assert_eq!(lines(&h, p.sheet)[0].1, PaperPen::default());
    h.state_mut().undo();
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before);
}

#[test]
fn rectangles_circles_arcs_and_polylines_are_drawn_on_the_paper() {
    let Some((mut h, p)) = on_sheet() else { return };
    let before = depth(&h);
    // The rail has the four of them, and each stays on the sheet.
    for tool in PaperTool::ALL {
        assert!(
            h.query_all_by_label(tool.label()).next().is_some(),
            "{tool:?} on the rail"
        );
    }
    // A rectangle: two corners.
    h.state_mut()
        .start_paper_draw(p.sheet, PaperTool::Rectangle);
    h.run();
    click_paper(&mut h, V(30.0, 30.0));
    assert!(annotations(&h, p.sheet).is_empty());
    click_paper(&mut h, V(70.0, 55.0));
    let (points, closed) = corners(&lines(&h, p.sheet)[0].0);
    assert!(closed && points.len() == 4);
    for (got, want) in points
        .iter()
        .zip([(30.0, 30.0), (70.0, 30.0), (70.0, 55.0), (30.0, 55.0)])
    {
        assert!(near(*got, V(want.0, want.1)), "{points:?}");
    }
    assert_eq!(depth(&h), before + 1);
    // A circle: its centre, then a point on it.
    h.state_mut().start_paper_draw(p.sheet, PaperTool::Circle);
    h.run();
    click_paper(&mut h, V(340.0, 60.0));
    click_paper(&mut h, V(340.0, 75.0));
    let PaperShape::Circle { center, radius } = lines(&h, p.sheet)[1].0.clone() else {
        panic!("a circle");
    };
    assert!(near(center, V(340.0, 60.0)) && (radius - 15.0).abs() < 0.05);
    // An arc: centre, start, and its end the way the pointer went (clockwise here).
    h.state_mut().start_paper_draw(p.sheet, PaperTool::Arc);
    h.run();
    click_paper(&mut h, V(60.0, 230.0));
    click_paper(&mut h, V(80.0, 230.0));
    // (A second click on its start, a double-click, makes no whole-turn arc: it still
    // waits for its end.)
    click_paper(&mut h, V(80.0, 230.0));
    assert_eq!(lines(&h, p.sheet).len(), 2);
    assert_eq!(depth(&h), before + 2);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Arc));
    for y in [228.0, 224.0, 218.0] {
        let at = on_paper(&h, V(79.0, y));
        h.hover_at(at);
        h.run();
    }
    click_paper(&mut h, V(60.0, 210.0));
    let PaperShape::Arc {
        center,
        radius,
        from,
        to,
    } = lines(&h, p.sheet)[2].0.clone()
    else {
        panic!("an arc");
    };
    assert!(near(center, V(60.0, 230.0)) && (radius - 20.0).abs() < 0.05);
    // Clockwise from 0° to −90° is anticlockwise from −90° to 0°.
    assert!(
        (from + std::f64::consts::FRAC_PI_2).abs() < 0.01 && to.abs() < 0.01,
        "{from} {to}"
    );
    assert_eq!(depth(&h), before + 3);
    // A polyline closed on its start; a right-click then puts the tool down.
    h.state_mut().start_paper_draw(p.sheet, PaperTool::Line);
    h.run();
    for at in [
        V(330.0, 220.0),
        V(370.0, 220.0),
        V(350.0, 250.0),
        V(330.2, 220.2),
    ] {
        click_paper(&mut h, at);
    }
    let (points, closed) = corners(&lines(&h, p.sheet)[3].0);
    assert!(closed && points.len() == 3, "{points:?}");
    assert_eq!(depth(&h), before + 4);
    // Esc with a point clicked lets go of the point, not the tool, and makes nothing.
    click_paper(&mut h, V(380.0, 100.0));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Line));
    assert!(
        h.state()
            .drawing
            .view
            .paper_draw
            .as_ref()
            .unwrap()
            .points
            .is_empty()
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_tool(), None);
    assert_eq!(lines(&h, p.sheet).len(), 4);
    assert_eq!(depth(&h), before + 4);
    // Each prints as what it is.
    let d = page(&mut h);
    let has = |f: &dyn Fn(&Prim) -> bool| d.items.iter().any(|i| f(&i.prim));
    assert!(has(
        &|p| matches!(p, Prim::Polyline { points, closed: true } if points.len() == 4)
    ));
    assert!(has(
        &|p| matches!(p, Prim::Circle { radius, .. } if (radius - 15.0).abs() < 0.05)
    ));
    assert!(has(
        &|p| matches!(p, Prim::Arc { radius, .. } if (radius - 20.0).abs() < 0.05)
    ));
    // A model drawing tool still goes back to the model, and draws nothing on the sheet.
    h.state_mut().set_tool(ToolKind::Line);
    h.run();
    assert!(!h.state().drawing.view.sheet_preview);
}

/// A line from (40, 60) to (90, 60) and a note at (60, 40) on the plan's sheet.
fn with_line_and_note(
    h: &mut Harness<'_, DriftApp>,
    p: &Plan,
) -> (SheetAnnotationId, SheetAnnotationId) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let line = ed
        .doc
        .add_sheet_annotation(
            p.sheet,
            SheetAnnotation::line(
                PaperShape::line(V(40.0, 60.0), V(90.0, 60.0)),
                PaperPen::default(),
            ),
        )
        .unwrap();
    let note = ed
        .doc
        .add_sheet_annotation(p.sheet, SheetAnnotation::note("KEEP", V(60.0, 40.0)))
        .unwrap();
    ed.commit("Set up");
    h.run();
    h.run();
    (line, note)
}

fn line_points(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> Vec<DVec2> {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Line { shape, .. }) => corners(shape).0,
        other => panic!("not a line: {other:?}"),
    }
}

#[test]
fn a_sheet_line_is_picked_moved_copied_and_deleted_with_notes() {
    let Some((mut h, p)) = on_sheet() else { return };
    let (line, note) = with_line_and_note(&mut h, &p);
    let before = depth(&h);
    // A click on the line picks it; one beside it doesn't.
    click_paper(&mut h, V(65.0, 60.0));
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, line)));
    // (Named in the Inspector for what it is; the rail's tool is Line, as in the model.)
    assert_eq!(h.query_all_by_label("Sheet line").count(), 1);
    assert_eq!(h.query_all_by_label("Line").count(), 1);
    click_paper(&mut h, V(65.0, 80.0));
    assert_eq!(h.state().picked_sheet_annotation(), None);
    // Dragged by its middle it moves whole, in one step.
    let (a, b) = (on_paper(&h, V(65.0, 60.0)), on_paper(&h, V(75.0, 80.0)));
    drag(&mut h, a, b);
    let moved = line_points(&h, &p, line);
    assert!(
        near(moved[0], V(50.0, 80.0)) && near(moved[1], V(100.0, 80.0)),
        "{moved:?}"
    );
    assert_eq!(depth(&h), before + 1);
    // Dragged by an end's grip, that end alone moves.
    let (a, b) = (on_paper(&h, V(100.0, 80.0)), on_paper(&h, V(95.0, 70.0)));
    drag(&mut h, a, b);
    let edited = line_points(&h, &p, line);
    assert!(
        near(edited[0], V(50.0, 80.0)) && near(edited[1], V(95.0, 70.0)),
        "{edited:?}"
    );
    assert_eq!(depth(&h), before + 2);
    h.state_mut().undo();
    h.run();
    assert_eq!(line_points(&h, &p, line), moved);
    // An arrow key nudges it a millimetre of paper.
    h.key_press(Key::ArrowRight);
    h.run();
    let nudged = line_points(&h, &p, line);
    assert!(near(nudged[0], moved[0] + V(1.0, 0.0)), "{nudged:?}");
    h.state_mut().undo();
    h.run();
    assert_eq!(line_points(&h, &p, line), moved);
    // A box round the line and the note picks both.
    let (a, b) = (on_paper(&h, V(20.0, 95.0)), on_paper(&h, V(110.0, 25.0)));
    drag(&mut h, a, b);
    assert_eq!(h.state().picked_sheet_annotations(), [line, note].into());
    // Shift+D holds copies of both; a click puts them down as one step.
    let at_depth = depth(&h);
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::D);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    let to = on_paper(&h, V(200.0, 250.0));
    click(&mut h, to);
    let all = annotations(&h, p.sheet);
    assert_eq!(all.len(), 4);
    assert_eq!(lines(&h, p.sheet).len(), 2);
    assert_eq!(depth(&h), at_depth + 1);
    // The copy is the same line, elsewhere: its pen and its length kept.
    let copy = lines(&h, p.sheet)
        .into_iter()
        .map(|(shape, ..)| corners(&shape).0)
        .find(|c| !near(c[0], moved[0]))
        .expect("the copy");
    assert!(near(copy[1] - copy[0], moved[1] - moved[0]), "{copy:?}");
    // Delete takes the picked copies away together, in one step.
    assert_eq!(h.state().picked_sheet_annotations().len(), 2);
    h.key_press(Key::Delete);
    h.run();
    let left: Vec<_> = annotations(&h, p.sheet)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(left, [line, note]);
    assert_eq!(depth(&h), at_depth + 2);
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

/// The middle of a two-point line.
fn middle(points: &[DVec2]) -> DVec2 {
    (points[0] + points[1]) * 0.5
}

#[test]
fn a_sheet_line_is_copied_and_pasted_on_its_sheet_and_another() {
    let Some((mut h, p)) = on_sheet() else { return };
    let (line, _) = with_line_and_note(&mut h, &p);
    let before = depth(&h);
    // Copy the line alone: the system clipboard gets its mark, not words; nothing changes.
    click_paper(&mut h, V(65.0, 60.0));
    assert_eq!(h.state().picked_sheet_annotations(), [line].into());
    h.event(Event::Copy);
    h.run();
    let held = h.state().drawing.view.sheet_clipboard.clone();
    let (copies, text) = held.expect("held");
    assert_eq!(text, crate::app::sheet_select::COPIED_LINE);
    assert_eq!((copies.views(), copies.annotations()), (0, 1));
    assert_eq!(depth(&h), before);
    // Ctrl+V: held by the pointer by its middle, and a click puts it down, one step.
    h.event(Event::Paste(text.clone()));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    assert_eq!(depth(&h), before);
    click_paper(&mut h, V(200.0, 250.0));
    assert!(h.state().drawing.view.sheet_grab.is_none());
    assert_eq!(depth(&h), before + 1);
    let pasted = h.state().picked_sheet_annotation().expect("picked").1;
    assert_ne!(pasted, line);
    let copy = line_points(&h, &p, pasted);
    assert!(near(middle(&copy), V(200.0, 250.0)), "{copy:?}");
    assert!(near(copy[1] - copy[0], V(50.0, 0.0)), "{copy:?}");
    assert_eq!(
        line_points(&h, &p, line),
        [V(40.0, 60.0), V(90.0, 60.0)],
        "the first stayed"
    );
    // Other words on the clipboard aren't taken for it.
    h.event(Event::Paste("something else".into()));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none());
    assert_eq!(lines(&h, p.sheet).len(), 2);
    // Ctrl+Shift+V on another sheet: there at once, where it was copied from, with its pen.
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    h.event(Event::ModifiersChanged(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    ));
    h.event(Event::Paste(text.clone()));
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none(), "put at once");
    assert_eq!(depth(&h), before + 2);
    let there = lines(&h, p.other);
    let [(shape, pen, ends)] = &there[..] else {
        panic!("one line on the other sheet: {there:?}");
    };
    assert_eq!(corners(shape).0, [V(40.0, 60.0), V(90.0, 60.0)]);
    assert_eq!((*pen, *ends), (PaperPen::default(), [LeaderEnd::None; 2]));
    assert_eq!(
        lines(&h, p.sheet).len(),
        2,
        "the first sheet's are as they were"
    );
    // In the model its mark isn't pasted as words: it says where it goes.
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    h.state_mut().status = None;
    h.event(Event::Paste(text));
    h.run();
    assert_eq!(h.state().drawing.editor.doc.texts().count(), 0);
    assert!(status(&h).contains("Copied from a sheet"), "{}", status(&h));
    assert_eq!(depth(&h), before + 2);
}

/// The model's lines, circles and arcs, counted.
fn model_curves(h: &Harness<'_, DriftApp>) -> usize {
    let doc = &h.state().drawing.editor.doc;
    doc.iter().filter(|(_, e)| !e.kind.is_point()).count()
}

/// Where the message at the foot of the canvas was painted, if one was.
fn toast(h: &Harness<'_, DriftApp>) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(crate::overlay::toast_rect_id()))
}

/// What the message at the foot of the sheet said this frame, if it was painted.
fn toast_text(h: &Harness<'_, DriftApp>) -> Option<String> {
    h.ctx.data(|d| d.get_temp(crate::overlay::toast_text_id()))
}

/// Enter the plan's view by a double-click in it.
fn enter(h: &mut Harness<'_, DriftApp>) {
    let at = on_paper(h, V(200.0, 175.0));
    super::sheet_annotations::double_click(h, at);
    h.run();
    assert!(h.state().in_view());
    assert!(!h.state().drawing.view.sheet_preview);
}

#[test]
fn l_on_a_sheet_draws_a_line_on_the_paper_and_stays_on_the_sheet() {
    let Some((mut h, p)) = on_sheet() else { return };
    let (before, curves) = (depth(&h), model_curves(&h));
    h.key_press(Key::L);
    h.run();
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Line));
    assert_eq!(h.state().tool.kind(), ToolKind::Select, "not the model's");
    click_paper(&mut h, V(40.0, 60.0));
    click_paper(&mut h, V(90.0, 60.0));
    h.key_press(Key::Enter);
    h.run();
    let all = lines(&h, p.sheet);
    let [(shape, ..)] = &all[..] else {
        panic!("one line on the sheet: {all:?}");
    };
    let (points, _) = corners(shape);
    assert!(
        near(points[0], V(40.0, 60.0)) && near(points[1], V(90.0, 60.0)),
        "{points:?}"
    );
    assert_eq!(model_curves(&h), curves, "nothing drawn in the model");
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    assert_eq!(depth(&h), before + 1, "one step");
    h.state_mut().undo();
    h.run();
    assert!(lines(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before);

    // The other three, by their keys (A is the paper's one arc).
    for (key, tool) in [
        (Key::R, PaperTool::Rectangle),
        (Key::C, PaperTool::Circle),
        (Key::A, PaperTool::Arc),
    ] {
        h.key_press(key);
        h.run();
        assert_eq!(h.state().paper_tool(), Some(tool));
        assert!(h.state().drawing.view.sheet_preview);
    }
    // The rail names them as the model does, with those keys.
    for name in ["Line", "Rectangle", "Circle", "Arc"] {
        assert_eq!(h.query_all_by_label(name).count(), 1, "{name}");
    }
    assert!(h.query_by_label("Sheet line").is_none());
}

#[test]
fn the_hint_says_a_line_is_drawn_on_the_sheet() {
    use crate::app::sheet_draw::ON_THE_SHEET;
    let Some((mut h, _)) = on_sheet() else { return };
    h.state_mut().status = None;
    h.run();
    assert_eq!(toast(&h), None, "nothing to say with nothing in hand");
    h.key_press(Key::L);
    h.run();
    h.run();
    // At the foot of the canvas, for as long as the tool is in hand.
    assert_eq!(h.state().paper_draw_notice(), Some(ON_THE_SHEET));
    assert_eq!(ON_THE_SHEET, "Drawing on sheet", "a few words: it stays up");
    assert_eq!(toast_text(&h).as_deref(), Some(ON_THE_SHEET), "as painted");
    // The status bar gives the tool's step, not the Select tool's.
    assert!(
        h.query_by_label_contains("Line: click where it starts")
            .is_some()
    );
    assert!(
        h.query_by_label_contains("Drag a view to move it")
            .is_none()
    );
    let canvas = h.state().drawing.view.canvas_rect;
    let shown = toast(&h).expect("the message");
    assert!(canvas.contains_rect(shown), "{shown:?} in {canvas:?}");
    assert!(shown.center().y > canvas.center().y + canvas.height() * 0.3);
    for _ in 0..40 {
        h.step();
    }
    assert_eq!(toast(&h), Some(shown), "it stays while the tool is in hand");
    super::save_png("drift_ui_sheet_line_hint.png", &mut h);
    // A message of the moment shows in its place, and it comes back after.
    h.state_mut().status_next = Some("Something else".to_owned());
    h.step();
    h.step();
    assert_ne!(toast(&h), Some(shown));
    assert!(toast(&h).is_some());
    assert_eq!(toast_text(&h).as_deref(), Some("Something else"));
    h.state_mut().status = None;
    h.run();
    assert_eq!(toast(&h), Some(shown));
    // It steps aside while the pointer works where it is, and is back when the pointer
    // has left.
    h.hover_at(shown.center());
    h.run();
    assert_eq!(toast(&h), None, "the paper under it shows");
    assert_eq!(toast_text(&h), None);
    h.hover_at(shown.center_top() - egui::vec2(0.0, 6.0));
    h.run();
    assert_eq!(toast(&h), None, "not flickering at its edge");
    h.hover_at(canvas.center());
    h.run();
    assert_eq!(toast(&h), Some(shown));
    // Once a line is begun the message is the same.
    click_paper(&mut h, V(40.0, 60.0));
    h.hover_at(canvas.center());
    h.run();
    assert_eq!(toast_text(&h).as_deref(), Some(ON_THE_SHEET));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(toast_text(&h).as_deref(), Some(ON_THE_SHEET));
    // The tool put down: nothing more to say.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_draw_notice(), None);
    assert_eq!(toast(&h), None);
    // Nor with the Note, Dimension or Measure tool, which work through the views.
    for (key, tool) in [(Key::N, ToolKind::Note), (Key::D, ToolKind::Dimension)] {
        h.key_press(key);
        h.run();
        assert_eq!(h.state().tool.kind(), tool);
        assert_eq!(h.state().paper_draw_notice(), None);
        assert_eq!((toast(&h), toast_text(&h)), (None, None), "{tool:?}");
    }
    h.key_press(Key::S);
    h.run();

    // Inside an entered view the tool is the model's, and so is what is said.
    enter(&mut h);
    h.state_mut().status = None;
    h.key_press(Key::L);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Line);
    assert_eq!(h.state().paper_draw_notice(), None);
    assert_eq!(toast(&h), None);
    assert!(!status(&h).contains("on the sheet"), "{}", status(&h));
}

#[test]
fn a_tool_with_no_paper_version_stays_on_the_sheet_and_says_why() {
    use crate::commands::Command;
    let Some((mut h, p)) = on_sheet() else { return };
    let (before, curves, rev) = (depth(&h), model_curves(&h), {
        h.state().drawing.editor.doc.revision()
    });
    let ctx = h.ctx.clone();
    // By its key (O is Offset, U is Slot) and from a menu or the palette.
    type Pick = Box<dyn Fn(&mut Harness<'_, DriftApp>)>;
    let picks: [(&str, Pick); 4] = [
        ("Offset", Box::new(|h| h.key_press(Key::O))),
        ("Slot", Box::new(|h| h.key_press(Key::U))),
        ("Trim", {
            let ctx = ctx.clone();
            Box::new(move |h| {
                h.state_mut()
                    .run_command(&ctx, Command::Tool(ToolKind::Trim));
            })
        }),
        ("Wall", {
            let ctx = ctx.clone();
            Box::new(move |h| {
                h.state_mut()
                    .run_command(&ctx, Command::Tool(ToolKind::Wall));
            })
        }),
    ];
    for (name, pick) in picks {
        h.state_mut().status = None;
        pick(&mut h);
        h.run();
        assert!(h.state().drawing.view.sheet_preview, "{name}: on the sheet");
        assert_eq!(h.state().tool.kind(), ToolKind::Select, "{name}: not taken");
        assert_eq!(h.state().paper_tool(), None);
        let said = status(&h);
        assert!(
            said == format!("{name} works in the model"),
            "{name}: {said}"
        );
        // It is shown, at the foot of the sheet.
        assert!(toast(&h).is_some(), "{name}");
    }
    // A click on the paper after it draws nothing anywhere.
    click_paper(&mut h, V(40.0, 60.0));
    click_paper(&mut h, V(90.0, 60.0));
    assert_eq!(model_curves(&h), curves);
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before);
    assert_eq!(h.state().drawing.editor.doc.revision(), rev);
    // A tool that was not taken is not what Enter repeats, back in the model.
    assert_ne!(
        h.state().last_command,
        Some(Command::Tool(ToolKind::Wall)),
        "never used"
    );
    // The tools that work on a sheet are taken as they were.
    h.key_press(Key::N);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Note);
    assert!(h.state().drawing.view.sheet_preview);
    // With one of them in hand a double-click is the tool's: the way to the model is
    // after an Esc, and the message says so.
    h.state_mut().status = None;
    h.key_press(Key::O);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Note, "still the Note tool");
    let said = status(&h);
    assert!(said == "Offset works in the model", "{said}");
    h.key_press(Key::S);
    h.run();

    // Measure works on a sheet: from the palette or by its key it is taken there.
    h.state_mut()
        .run_command(&ctx, Command::Tool(ToolKind::Measure));
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Measure);
    assert!(
        h.state().drawing.view.sheet_preview,
        "Measure: on the sheet"
    );
    h.key_press(Key::S);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::D);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Measure, "by its key");
    assert!(h.state().drawing.view.sheet_preview);
    h.key_press(Key::S);
    h.run();

    // A block picked in a panel goes on the paper (as a symbol: see `sheet_symbols.rs`), not
    // into the model.
    let block = h
        .state_mut()
        .drawing
        .editor
        .doc
        .add_block(drift_core::Block {
            name: "Square".into(),
            ..Default::default()
        });
    h.state_mut().start_placing_type(block, 0);
    h.run();
    assert!(
        h.state().drawing.view.sheet_preview,
        "Place block: on the sheet"
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert_eq!(h.state().drawing.editor.place_block, None);
    assert_eq!(h.state().paper_tool().map(PaperTool::label), Some("Block"));
    h.key_press(Key::Escape);
    h.run();
    // A tool a panel starts for the model is not started from a sheet: a block's base point.
    h.state_mut().status = None;
    h.state_mut().start_make_block("Table");
    h.run();
    assert!(
        h.state().drawing.view.sheet_preview,
        "Make block: on the sheet"
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!(status(&h).contains("works in the model"), "{}", status(&h));
}

#[test]
fn a_double_click_on_a_view_with_a_paper_tool_enters_it_to_draw_in_the_model() {
    // What the message at the foot of the sheet says to do, done.
    for (key, model) in [
        (Key::L, ToolKind::Line),
        (Key::R, ToolKind::Rectangle),
        (Key::C, ToolKind::Circle),
        (Key::A, ToolKind::Arc),
        (Key::H, ToolKind::Fill),
    ] {
        let Some((mut h, p)) = on_sheet() else { return };
        let (before, curves) = (depth(&h), model_curves(&h));
        h.key_press(key);
        h.run();
        assert!(h.state().paper_tool().is_some());
        let at = on_paper(&h, V(200.0, 175.0));
        super::sheet_annotations::double_click(&mut h, at);
        h.run();
        assert!(h.state().in_view(), "{model:?}: the view is entered");
        assert_eq!(h.state().paper_tool(), None, "the paper tool is put down");
        assert_eq!(h.state().tool.kind(), model, "with the model's tool");
        assert!(lines(&h, p.sheet).is_empty(), "nothing drawn on the paper");
        assert_eq!(model_curves(&h), curves, "nor in the model yet");
        assert_eq!(depth(&h), before, "no step");
    }

    let Some((mut h, p)) = on_sheet() else { return };
    // Off every view a double-click is the tool's: the sheet stays and the tool is kept.
    h.key_press(Key::L);
    h.run();
    let off = on_paper(&h, V(40.0, 60.0));
    super::sheet_annotations::double_click(&mut h, off);
    assert!(!h.state().in_view());
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Line));
    h.key_press(Key::Escape);
    h.run();
    // A line begun and ended on a view by two quick clicks is a line: the view is not
    // entered.
    click_paper(&mut h, V(40.0, 60.0));
    let on = on_paper(&h, V(200.0, 175.0));
    super::sheet_annotations::double_click(&mut h, on);
    assert!(!h.state().in_view(), "a line's last two clicks");
    assert_eq!(lines(&h, p.sheet).len(), 1);
    // As is a rectangle whose second corner is clicked twice there.
    h.key_press(Key::R);
    h.run();
    click_paper(&mut h, V(40.0, 40.0));
    let on = on_paper(&h, V(220.0, 150.0));
    super::sheet_annotations::double_click(&mut h, on);
    assert!(!h.state().in_view(), "a rectangle's second corner");
    assert_eq!(lines(&h, p.sheet).len(), 2);
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Rectangle));
}

#[test]
fn a_tool_key_during_a_view_drag_waits_for_the_drag() {
    let Some((mut h, p)) = on_sheet() else { return };
    let before = depth(&h);
    let frame = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet(p.sheet).expect("the sheet").viewports[0].clone()
    };
    let was = frame(&h);
    let (from, to) = (on_paper(&h, V(200.0, 150.0)), on_paper(&h, V(230.0, 160.0)));
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=3 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    assert!(h.state().drawing.view.view_drag.is_some(), "a view in hand");
    // R, N and L with the button still down: no tool is taken, and the drag goes on.
    for key in [Key::R, Key::N, Key::L] {
        h.key_press(key);
        h.run();
        assert_eq!(h.state().paper_tool(), None, "{key:?}");
        assert_eq!(h.state().tool.kind(), ToolKind::Select, "{key:?}");
        assert!(h.state().drawing.view.view_drag.is_some(), "{key:?}");
    }
    for k in 4..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    assert!(h.state().drawing.view.view_drag.is_none());
    assert_ne!(frame(&h), was, "the view moved");
    assert_eq!(depth(&h), before + 1, "in one step of its own");
    let history = &h.state().drawing.editor.history;
    assert_eq!(history.undo_label(), Some("Move view on sheet"));
    assert!(lines(&h, p.sheet).is_empty(), "nothing drawn");
    // The key after the drag takes the tool, and its shape is a step of its own.
    h.key_press(Key::R);
    h.run();
    assert_eq!(h.state().paper_tool(), Some(PaperTool::Rectangle));
    click_paper(&mut h, V(40.0, 40.0));
    click_paper(&mut h, V(80.0, 70.0));
    assert_eq!(lines(&h, p.sheet).len(), 1);
    assert_eq!(depth(&h), before + 2);
    h.state_mut().undo();
    h.run();
    assert!(lines(&h, p.sheet).is_empty());
    assert_ne!(frame(&h), was, "the view stays moved");
}

#[test]
fn the_same_key_inside_an_entered_view_draws_in_the_model() {
    let Some((mut h, p)) = on_sheet() else { return };
    enter(&mut h);
    let (before, curves) = (depth(&h), model_curves(&h));
    h.state_mut().grid_snap = false;
    h.key_press(Key::L);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Line, "the model's Line");
    assert_eq!(h.state().paper_tool(), None);
    for paper in [V(160.0, 170.0), V(231.0, 187.0)] {
        click_paper(&mut h, paper);
    }
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(model_curves(&h), curves + 1, "a line in the model");
    assert!(lines(&h, p.sheet).is_empty(), "none on the paper");
    assert_eq!(depth(&h), before + 1);
    assert!(h.state().in_view(), "still in the view");
    // O is Offset there, as in the model.
    h.key_press(Key::O);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Offset);
}

#[test]
fn the_models_tools_are_the_papers_on_a_sheet_and_a_held_grip_is_let_go_with_its_sheet() {
    use crate::commands::{Command, registry};
    let Some((mut h, p)) = on_sheet() else { return };
    let (line, _) = with_line_and_note(&mut h, &p);
    let ctx = h.ctx.clone();
    // Line, Rectangle, Circle and Arc from a menu or the palette are the paper's on the
    // sheet shown: there are no separate commands for them.
    for (kind, tool) in [
        (ToolKind::Line, PaperTool::Line),
        (ToolKind::Rectangle, PaperTool::Rectangle),
        (ToolKind::Circle, PaperTool::Circle),
        (ToolKind::Arc, PaperTool::Arc),
        (ToolKind::ThreePointArc, PaperTool::Arc),
    ] {
        h.state_mut().run_command(&ctx, Command::Tool(kind));
        h.run();
        assert_eq!(h.state().paper_tool(), Some(tool));
        assert_eq!(h.state().tool.kind(), ToolKind::Select);
        assert!(h.state().drawing.view.sheet_preview);
    }
    assert!(
        registry()
            .iter()
            .all(|s| !s.title.starts_with("Sheet line") && !s.id.starts_with("annotate.sheet_"))
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().paper_tool(), None);

    // A grip held mid-drag when another sheet is shown: the line goes back and the step
    // is closed, not carried onto the other sheet.
    let before = depth(&h);
    click_paper(&mut h, V(65.0, 60.0));
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, line)));
    let (from, to) = (on_paper(&h, V(90.0, 60.0)), on_paper(&h, V(95.0, 75.0)));
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    assert!(h.state().drawing.view.paper_grip.is_some());
    assert!(near(line_points(&h, &p, line)[1], V(95.0, 75.0)));
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    assert!(h.state().drawing.view.paper_grip.is_none());
    assert_eq!(
        line_points(&h, &p, line),
        [V(40.0, 60.0), V(90.0, 60.0)],
        "as it was"
    );
    button(&h, to, false);
    h.run();
    h.run();
    assert_eq!(depth(&h), before);
    assert_eq!(line_points(&h, &p, line), [V(40.0, 60.0), V(90.0, 60.0)]);
    assert!(lines(&h, p.other).is_empty());
    // In the model the same commands are the model's tools.
    h.state_mut().show_sheet(None);
    h.run();
    h.state_mut()
        .run_command(&ctx, Command::Tool(ToolKind::Line));
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Line);
    assert_eq!(h.state().paper_tool(), None);
    assert!(!h.state().drawing.view.sheet_preview);
}

#[test]
fn several_lines_picked_show_what_they_share_and_mixed_where_they_differ() {
    let Some((mut h, p)) = on_sheet() else { return };
    let (line, _) = with_line_and_note(&mut h, &p);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let red = PaperPen {
        color: Some(drift_core::Rgb([200, 0, 0])),
        ..PaperPen::default()
    };
    ed.doc
        .add_sheet_annotation(
            p.sheet,
            SheetAnnotation::line(PaperShape::line(V(40.0, 70.0), V(90.0, 70.0)), red),
        )
        .unwrap();
    ed.commit("Set up");
    h.run();
    // One line: its colour (none of its own: the ink's).
    click_paper(&mut h, V(65.0, 60.0));
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, line)));
    let colour = |h: &Harness<'_, DriftApp>| h.get_by_label("Line color").value();
    assert_eq!(colour(&h).as_deref(), Some("Ink"));
    // Both, by a box: one black and one red is neither's colour.
    let (a, b) = (on_paper(&h, V(20.0, 95.0)), on_paper(&h, V(110.0, 52.0)));
    drag(&mut h, a, b);
    assert_eq!(h.state().picked_sheet_annotations().len(), 2);
    assert_eq!(colour(&h).as_deref(), Some("Mixed"));
}

/// Note, Dimension and Measure in hand on a sheet say their step in the status bar, in
/// place of the line about dragging views; nothing in hand, that line is back.
#[test]
fn the_status_bar_gives_the_step_of_the_sheets_note_dimension_and_measure_tools() {
    let Some((mut h, _)) = on_sheet() else { return };
    let resting = "Drag a view to move it";
    assert!(h.query_by_label_contains(resting).is_some());
    assert_eq!(h.state().sheet_step_hint(), None);
    for (key, tool, step) in [
        (
            Key::N,
            ToolKind::Note,
            "Sheet note: click the paper, or geometry inside a view first for a leader",
        ),
        (
            Key::D,
            ToolKind::Dimension,
            "Sheet dimension: click a line, circle or arc inside a view, or two points",
        ),
    ] {
        h.key_press(key);
        h.run();
        h.run();
        assert_eq!(h.state().tool.kind(), tool);
        assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
        assert!(h.query_by_label_contains(step).is_some(), "{step}");
        assert!(h.query_by_label_contains(resting).is_none(), "{tool:?}");
        h.key_press(Key::Escape);
        h.run();
        h.run();
        assert_eq!(h.state().tool.kind(), ToolKind::Select);
        assert!(h.query_by_label_contains(step).is_none(), "{step}");
        assert!(h.query_by_label_contains(resting).is_some());
    }
    h.state_mut().set_tool(ToolKind::Measure);
    h.run();
    h.run();
    assert!(h.query_by_label_contains("Measure · ").is_some());
    assert!(h.query_by_label_contains(resting).is_none());
}

/// The step changes with the tool's: once a note has its leader, or a dimension what it
/// measures, the status bar says where the next click goes. Neither tool gets a message at
/// the foot of the sheet.
#[test]
fn the_status_bar_follows_a_sheet_note_and_dimension_through_their_steps() {
    let Some((mut h, _)) = on_sheet() else { return };
    for (key, first, second) in [
        (
            Key::N,
            "Sheet note: click the paper",
            "Click where the text goes · Shift+click more geometry for more leaders",
        ),
        (
            Key::D,
            "Sheet dimension: click a line, circle or arc inside a view",
            "Click where the dimension goes, or another point or line · Esc cancels",
        ),
    ] {
        h.key_press(key);
        h.run();
        h.state_mut().status = None;
        h.run();
        assert!(h.query_by_label_contains(first).is_some(), "{first}");
        assert_eq!(toast_text(&h), None, "no message at the foot for {first}");
        // The plan's line inside the view.
        click_paper(&mut h, V(170.0, 150.0));
        h.run();
        assert!(h.state().tool.is_busy());
        assert!(h.query_by_label_contains(second).is_some(), "{second}");
        assert!(h.query_by_label_contains(first).is_none(), "{first}");
        assert!(
            h.query_by_label_contains("Drag a view to move it")
                .is_none()
        );
        // Esc lets go of what was clicked, and the first step is back.
        h.key_press(Key::Escape);
        h.run();
        h.run();
        assert!(!h.state().tool.is_busy());
        assert!(h.query_by_label_contains(first).is_some(), "{first}");
        h.key_press(Key::Escape);
        h.run();
        h.run();
        assert_eq!(h.state().tool.kind(), ToolKind::Select);
    }
}

/// The sheet's steps are the sheet's alone: inside an entered view and in the model the
/// status bar gives the model's tools their own hints.
#[test]
fn the_sheets_steps_are_not_said_inside_a_view_or_in_the_model() {
    let Some((mut h, _)) = on_sheet() else { return };
    enter(&mut h);
    assert!(h.state().in_view());
    for model in [false, true] {
        if model {
            h.state_mut().show_sheet(None);
            h.run();
            assert!(!h.state().paper_shown());
        }
        for (kind, step) in [
            (ToolKind::Note, "Sheet note:"),
            (ToolKind::Dimension, "Sheet dimension:"),
            (ToolKind::Line, "Line: click where it starts"),
        ] {
            h.state_mut().set_tool(kind);
            h.run();
            h.run();
            assert_eq!(h.state().tool.kind(), kind);
            assert_eq!(h.state().sheet_step_hint(), None, "{kind:?}");
            assert!(h.query_by_label_contains(step).is_none(), "{step}");
            assert!(
                h.query_by_label_contains("Drag a view to move it")
                    .is_none()
            );
            let own = h.state().tool.hint();
            assert!(h.query_by_label_contains(&own).is_some(), "{own}");
        }
    }
}
