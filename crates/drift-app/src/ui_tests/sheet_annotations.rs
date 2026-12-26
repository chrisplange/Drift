//! A sheet's own annotations in the app (#432): the Note and Dimension tools on a sheet tab,
//! and picking, moving, editing and deleting what they make there.

use drift_core::{SheetAnnotation, SheetAnnotationId, SheetId};

use super::*;
use crate::app::sheet_editor::SheetPick;
use crate::sheet_notes::tests::{Plan, plan};

pub(super) const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing the plan's sheet: a 1000 mm line in a 1:10 view, the line from (150, 150)
/// to (250, 150) on the paper.
pub(super) fn on_sheet() -> Option<(Harness<'static, DriftApp>, Plan)> {
    on_sheet_in(harness()?)
}

/// [`on_sheet`], in the window of `h`.
fn on_sheet_in(mut h: Harness<'static, DriftApp>) -> Option<(Harness<'static, DriftApp>, Plan)> {
    let p = plan();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    Some((h, p))
}

/// How tall a window shows all of the Inspector for a sheet's note.
pub(super) const TALL: f32 = 1200.0;

/// Where a paper point is on screen in the sheet editor.
pub(super) fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

pub(super) fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

/// A click with no time between the press and the release.
fn quick_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.step();
    button(h, at, false);
    h.run();
}

/// [`quick_click`] at a paper point of the sheet shown.
fn quick_click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    quick_click(h, at);
}

/// A click at a paper point of the sheet shown.
fn click_paper(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    click(h, at);
}

pub(super) fn drag(h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2) {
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
    h.state()
        .drawing
        .editor
        .doc
        .sheet(sheet)
        .expect("the sheet")
        .annotations
        .iter()
        .map(|(id, a)| (*id, a.clone()))
        .collect()
}

pub(super) fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// Where annotation `id` is on screen: the middle of its text.
pub(super) fn text_of(h: &Harness<'_, DriftApp>, sheet: SheetId, id: SheetAnnotationId) -> Pos2 {
    let app = h.state();
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        app.drawing.view.canvas_rect,
    );
    let doc = &app.drawing.editor.doc;
    let map = app.paper_map(app.drawing.view.canvas_rect);
    let layouts = crate::sheet_notes::layout_sheet_annotations(
        &painter,
        doc,
        doc.sheet(sheet).unwrap(),
        &map,
    );
    let l = layouts.iter().find(|l| l.id == id).expect("laid out");
    match &l.shape {
        crate::sheet_notes::SheetShape::Dimension(d) => d.text_rect.center(),
        crate::sheet_notes::SheetShape::Note(n) => n.text.as_ref().expect("text").rect.center(),
        crate::sheet_notes::SheetShape::Line(l) => l.bounds().center(),
    }
}

#[test]
fn the_dimension_tool_works_on_a_sheet_and_what_it_makes_is_picked_moved_and_deleted_there() {
    let Some((mut h, p)) = on_sheet() else { return };
    // The rail's Dimension tool stays on the sheet.
    h.get_by_label("Dimension").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    assert!(
        h.state().drawing.view.sheet_preview,
        "it stays on the sheet"
    );
    let before = depth(&h);
    // The line inside the view (off its middle), then under it for the label.
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    click_paper(&mut h, V(200.0, 135.0));
    let made = annotations(&h, p.sheet);
    assert_eq!(made.len(), 1, "{made:?}");
    let id = made[0].0;
    let SheetAnnotation::Dimension { label, .. } = &made[0].1 else {
        panic!("a dimension: {made:?}");
    };
    let label = label.expect("placed");
    assert!(
        (label.y + 15.0).abs() < 0.5,
        "15 mm under the line: {label}"
    );
    assert_eq!(depth(&h), before + 1, "one undo step");
    // Picked, in the Inspector; the model got nothing; no value editor opened.
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));
    assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 0);
    assert!(h.state().drawing.editor.on_sheet.is_none());
    assert!(h.query_by_label("Sheet dimension").is_some());

    // Esc: back to Select, still on the sheet. Then it is picked by its text and dragged.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!(h.state().drawing.view.sheet_preview);
    click_paper(&mut h, V(60.0, 40.0));
    assert_eq!(
        h.state().picked_sheet_annotation(),
        None,
        "the paper is picked"
    );
    let at = text_of(&h, p.sheet, id);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::Annotation);
    let before = depth(&h);
    let zoom = h.state().drawing.view.preview.zoom;
    // By its line: the label alone would come off it (#780).
    let on = beside_label(&sheet_dim_layout(&h, p.sheet, id));
    drag(&mut h, on, on + egui::vec2(0.0, 10.0 * zoom));
    let SheetAnnotation::Dimension { label: moved, .. } = &annotations(&h, p.sheet)[0].1 else {
        panic!("a dimension");
    };
    let moved = moved.expect("placed");
    assert!(
        (moved.y - (label.y - 10.0)).abs() < 0.5,
        "10 mm further down: {moved}"
    );
    assert_eq!(depth(&h), before + 1, "a drag is one undo step");
    // The view it measures through did not move with it.
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    assert_eq!(sheet.viewports[0].at, V(200.0, 150.0));

    // Delete deletes it (not the view); undo brings it back; redo takes it again.
    let before = depth(&h);
    h.key_press(Key::Delete);
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before + 1);
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    assert_eq!(sheet.viewports.len(), 1, "the view stays");
    h.state_mut().undo();
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 1);
    h.state_mut().redo();
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
}

#[test]
fn the_note_tool_works_on_a_sheet_and_its_text_is_typed_and_restyled() {
    let Some((mut h, p)) = on_sheet() else { return };
    h.get_by_label("Note").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Note);
    assert!(h.state().drawing.view.sheet_preview);
    // The line inside the view, for a leader; then the paper above it, for the text.
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    click_paper(&mut h, V(120.0, 230.0));
    let made = annotations(&h, p.sheet);
    assert_eq!(made.len(), 1, "{made:?}");
    let id = made[0].0;
    let SheetAnnotation::Note {
        at, leaders, text, ..
    } = &made[0].1
    else {
        panic!("a note: {made:?}");
    };
    assert!(at.distance(V(120.0, 230.0)) < 0.5, "{at}");
    assert!(text.is_empty());
    assert_eq!(leaders.len(), 1);
    assert_eq!(leaders[0].leader.to.entity(), Some(p.line));
    assert!(leaders[0].port.is_some(), "tied through the view");
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 0);
    // It is typed on the sheet straight away (#431): typing goes into the note, joining
    // the step that placed it.
    assert!(h.state().typing_sheet_note(), "typing on the sheet");
    h.run();
    let before = depth(&h);
    for word in ["SEE ", "DETAIL 3"] {
        h.event(Event::Text(word.into()));
        h.run();
    }
    let text_now = |h: &Harness<'_, DriftApp>| match &annotations(h, p.sheet)[0].1 {
        SheetAnnotation::Note { text, .. } => text.clone(),
        _ => panic!("not a note"),
    };
    let style_now = |h: &Harness<'_, DriftApp>| match &annotations(h, p.sheet)[0].1 {
        SheetAnnotation::Note { style, .. } => (style.bold, style.italic),
        _ => panic!("not a note"),
    };
    assert_eq!(text_now(&h), "SEE DETAIL 3");
    assert_eq!(
        depth(&h),
        before,
        "typing joins the step that placed the note"
    );
    save_png("drift_ui_sheet_note_typing.png", &mut h);
    // Ctrl+B and Ctrl+I while typing: the whole note bold, then italic, a step each.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::B);
    h.run();
    assert_eq!(style_now(&h), (true, false));
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::I);
    h.run();
    assert_eq!(style_now(&h), (true, true));
    assert_eq!(depth(&h), before + 2, "a style change is its own step");
    assert!(h.state().typing_sheet_note(), "still typing");
    // Esc: done, the text kept.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().typing_sheet_note());
    assert_eq!(text_now(&h), "SEE DETAIL 3");
    // The Inspector's Bold does the same as Ctrl+B.
    h.get_by_label("B").click();
    h.run();
    assert_eq!(style_now(&h), (false, true));
    assert_eq!(depth(&h), before + 3);
    // Undo: the styles one at a time, then the note and its text together.
    for _ in 0..3 {
        h.state_mut().undo();
    }
    h.run();
    assert_eq!(text_now(&h), "SEE DETAIL 3");
    assert_eq!(style_now(&h), (false, false));
    assert_eq!(annotations(&h, p.sheet)[0].0, id);
    h.state_mut().undo();
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
}

#[test]
fn a_sheet_note_is_picked_dragged_and_deleted_and_an_empty_one_is_not_left_behind() {
    let Some((mut h, p)) = on_sheet() else { return };
    // A note on the paper alone, with text.
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let id = ed
            .doc
            .add_sheet_annotation(
                p.sheet,
                SheetAnnotation::note("ISSUED FOR PERMIT", V(100.0, 60.0)),
            )
            .unwrap();
        ed.commit("Note");
        id
    };
    h.run();
    h.run();
    let at = text_of(&h, p.sheet, id);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));
    assert!(h.query_by_label("Sheet note").is_some());
    let before = depth(&h);
    let zoom = h.state().drawing.view.preview.zoom;
    drag(&mut h, at, at + egui::vec2(20.0 * zoom, 0.0));
    assert!(matches!(
        &annotations(&h, p.sheet)[0].1,
        SheetAnnotation::Note { at, .. } if at.distance(V(120.0, 60.0)) < 0.5
    ));
    assert_eq!(depth(&h), before + 1);
    // The Inspector's Delete.
    // (Below the note's rows, it can be off the foot of a short window.)
    h.get_by_label("Delete").scroll_to_me();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::Paper);
    h.state_mut().undo();
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 1);

    // A note placed and left without text, then the pick moved off it: it goes.
    h.get_by_label("Note").click();
    h.run();
    click_paper(&mut h, V(60.0, 250.0));
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    // Esc finishes the typing (the empty note goes), Esc again puts the tool down.
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert_eq!(annotations(&h, p.sheet).len(), 1, "the empty note is gone");
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
}

#[test]
fn in_the_model_the_tools_are_the_models_and_a_drawing_tool_stays_on_the_sheet() {
    let Some((mut h, p)) = on_sheet() else { return };
    // A drawing tool picked on a sheet never leaves it: Line draws on the paper, and one
    // with nothing to draw there (Polygon) is not taken.
    let ctx = h.ctx.clone();
    for kind in [ToolKind::Line, ToolKind::Polygon] {
        h.state_mut()
            .run_command(&ctx, crate::commands::Command::Tool(kind));
        h.run();
        assert!(h.state().drawing.view.sheet_preview, "{kind:?}");
        assert_eq!(h.state().tool.kind(), ToolKind::Select, "{kind:?}");
    }
    assert!(status(&h).contains("works in the model"), "{}", status(&h));
    // The Note tool picked on the sheet, then the Model tab: it is the model's tool there.
    h.state_mut().set_tool(ToolKind::Note);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    // A leader started on the sheet is let go when the model is shown.
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    assert!(!h.state().tool.is_busy());
    assert!(h.state().drawing.editor.on_sheet.is_none());
    // A note clicked in the model is the model's: the sheet gets nothing.
    let model_notes = h.state().drawing.editor.doc.annotations().count();
    let rect = h.state().drawing.view.canvas_rect;
    let empty = rect.center() + egui::vec2(0.0, -rect.height() * 0.3);
    click(&mut h, empty);
    h.run();
    assert_eq!(
        h.state().drawing.editor.doc.annotations().count(),
        model_notes + 1
    );
    assert!(annotations(&h, p.sheet).is_empty());
}

/// The sheet's dimensions and the leaders of its notes, counted.
fn tied(h: &Harness<'_, DriftApp>, sheet: SheetId) -> (usize, usize) {
    let all = annotations(h, sheet);
    let dimensions = all
        .iter()
        .filter(|(_, a)| matches!(a, SheetAnnotation::Dimension { .. }))
        .count();
    let leaders = all
        .iter()
        .map(|(_, a)| match a {
            SheetAnnotation::Note { leaders, .. } => leaders.len(),
            SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => 0,
        })
        .sum();
    (dimensions, leaders)
}

#[test]
fn removing_views_deleting_geometry_and_copying_sheets_leave_nothing_dangling() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    // A dimension of the line and a note with a leader to it, both through the view.
    p.dimension();
    p.note();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    assert_eq!(tied(&h, p.sheet), (1, 1));
    let sound = |h: &mut Harness<'_, DriftApp>| {
        // Drawn (the sheet is shown), and nothing on any sheet names what isn't there.
        h.run();
        h.run();
        let doc = &h.state().drawing.editor.doc;
        for (_, s) in doc.sheets() {
            for a in s.annotations.values() {
                assert!(
                    a.ports()
                        .iter()
                        .all(|port| doc.port_view(s, *port).is_some())
                );
                assert!(a.entities().iter().all(|e| doc.get(*e).is_some()));
            }
        }
    };
    let whole = h.state().drawing.editor.doc.clone();

    // The view taken off the sheet: the dimension goes, the note keeps its text and loses
    // its leader. One undo brings all of it back; redo takes it again.
    h.state_mut().drawing.view.sheet_pick = SheetPick::View;
    h.state_mut().remove_viewport(p.sheet);
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (0, 0));
    assert_eq!(annotations(&h, p.sheet).len(), 1, "the note's text stays");
    h.state_mut().undo();
    sound(&mut h);
    assert_eq!(h.state().drawing.editor.doc, whole);
    h.state_mut().redo();
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (0, 0));
    h.state_mut().undo();

    // The view deleted from the drawing: the same, in one step.
    h.state_mut().delete_view(p.view);
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (0, 0));
    h.state_mut().undo();
    sound(&mut h);
    assert_eq!(h.state().drawing.editor.doc, whole);

    // The view moved on the sheet and rescaled: everything stays tied, nothing is lost.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
        s.viewports[0].at = V(260.0, 120.0);
        ed.doc.set_sheet(p.sheet, s);
        let mut v = ed.doc.view(p.view).unwrap().clone();
        v.scale = 25.0;
        ed.doc.set_view(p.view, v);
        ed.commit("Move and rescale");
    }
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (1, 1));
    h.state_mut().undo();

    // The line deleted in the model: the dimension goes with it and the leader lets go;
    // undo brings them back; redo takes them again.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.delete([p.line]);
        ed.commit("Delete");
    }
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (0, 0));
    h.state_mut().undo();
    sound(&mut h);
    assert_eq!(h.state().drawing.editor.doc, whole);
    h.state_mut().redo();
    sound(&mut h);
    assert_eq!(tied(&h, p.sheet), (0, 0));
    h.state_mut().undo();

    // Duplicate sheet with its views: the copy has its own, tied to its own view.
    let sheets = |h: &Harness<'_, DriftApp>| -> Vec<SheetId> {
        h.state()
            .drawing
            .editor
            .doc
            .sheets()
            .map(|(id, _)| id)
            .collect()
    };
    let before = sheets(&h);
    h.state_mut().duplicate_sheet(p.sheet, true);
    sound(&mut h);
    let copy = h.state().current_sheet().expect("the copy is shown");
    assert_eq!(sheets(&h).len(), before.len() + 1);
    assert_eq!(tied(&h, copy), (1, 1));
    assert_eq!(tied(&h, p.sheet), (1, 1));
    let doc = &h.state().drawing.editor.doc;
    let (first, second) = (doc.sheet(p.sheet).unwrap(), doc.sheet(copy).unwrap());
    assert_ne!(first.viewports[0].view, second.viewports[0].view);
    assert_ne!(first.viewports[0].id, second.viewports[0].id);
    assert!(
        first
            .annotations
            .keys()
            .all(|a| !second.annotations.contains_key(a)),
        "ids of its own"
    );
    h.state_mut().undo();
    sound(&mut h);
    assert_eq!(sheets(&h), before);

    // Duplicate without views: nothing tied comes along; the note's text does.
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().duplicate_sheet(p.sheet, false);
    sound(&mut h);
    let copy = h.state().current_sheet().expect("the copy is shown");
    assert_eq!(tied(&h, copy), (0, 0));
    assert_eq!(annotations(&h, copy).len(), 1);
    assert_eq!(tied(&h, p.sheet), (1, 1));
}

/// A second sheet for the plan: an unrelated view "Elsewhere" at 1:2, placed where the
/// first sheet's view is.
fn sheet_elsewhere(h: &mut Harness<'_, DriftApp>, other: SheetId) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let view = ed.doc.add_view(drift_core::View::new(
        "Elsewhere",
        drift_core::Bounds {
            min: V(5000.0, 5000.0),
            max: V(5400.0, 5300.0),
        },
        2.0,
    ));
    let mut s = ed.doc.sheet(other).unwrap().clone();
    s.viewports
        .push(drift_core::Viewport::new(view, V(200.0, 150.0)));
    ed.doc.set_sheet(other, s);
    ed.commit("Elsewhere");
}

fn all_annotations(h: &Harness<'_, DriftApp>) -> usize {
    let doc = &h.state().drawing.editor.doc;
    doc.sheets().map(|(_, s)| s.annotations.len()).sum()
}

#[test]
fn a_pick_made_on_one_sheet_is_not_finished_on_another() {
    let Some((mut h, p)) = on_sheet() else { return };
    sheet_elsewhere(&mut h, p.other);
    h.run();
    // The Dimension tool: the line picked in Plan on the first sheet, then the other
    // sheet's tab, then a click there.
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    assert!(
        !h.state().tool.is_busy(),
        "the pick is let go with the sheet"
    );
    click_paper(&mut h, V(200.0, 135.0));
    assert_eq!(all_annotations(&h), 0, "nothing is made on either sheet");

    // The Note tool: a leader started on the first sheet, then the other sheet's tab. The
    // click there places a note on the paper, with no leader carried over.
    h.state_mut().show_sheet(Some(p.sheet));
    h.state_mut().set_tool(ToolKind::Note);
    h.run();
    h.run();
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    assert!(!h.state().tool.is_busy());
    click_paper(&mut h, V(60.0, 60.0));
    assert!(annotations(&h, p.sheet).is_empty());
    let made = annotations(&h, p.other);
    assert!(
        matches!(&made[..], [(_, SheetAnnotation::Note { leaders, .. })] if leaders.is_empty()),
        "{made:?}"
    );
}

#[test]
fn an_undo_between_a_leaders_click_and_its_text_lets_the_leader_go() {
    let Some((mut h, p)) = on_sheet() else { return };
    // A second view put on the sheet, as one undo step; the leader is picked through it.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
        s.viewports
            .insert(0, drift_core::Viewport::new(p.view, V(200.0, 60.0)));
        ed.doc.set_sheet(p.sheet, s);
        ed.commit("Place view on sheet");
    }
    h.run();
    h.state_mut().set_tool(ToolKind::Note);
    h.run();
    // The line in the new viewport (the first in the list): it is at y = 60 there.
    click_paper(&mut h, V(170.0, 60.0));
    assert!(h.state().tool.is_busy());
    // Undo takes that viewport off again: the one left is now first in the list.
    h.state_mut().undo();
    h.run();
    h.run();
    assert_eq!(
        h.state()
            .drawing
            .editor
            .doc
            .sheet(p.sheet)
            .unwrap()
            .viewports
            .len(),
        1
    );
    assert!(!h.state().tool.is_busy(), "the leader is let go");
    // The text click places a plain note: nothing is tied through the other viewport.
    click_paper(&mut h, V(60.0, 250.0));
    let made = annotations(&h, p.sheet);
    assert!(
        matches!(&made[..], [(_, SheetAnnotation::Note { leaders, .. })] if leaders.is_empty()),
        "{made:?}"
    );

    // A Dimension tool's pick whose viewport is moved (by a change that is not an undo)
    // before the label is placed: let go the same way, and nothing is made.
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    click_paper(&mut h, V(170.0, 150.0));
    assert!(h.state().tool.is_busy());
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
        s.viewports[0].at = V(260.0, 150.0);
        ed.doc.set_sheet(p.sheet, s);
        ed.commit("Move view on sheet");
    }
    click_paper(&mut h, V(200.0, 135.0));
    assert!(!h.state().tool.is_busy());
    // (The note left empty above went with the first click; no dimension was made.)
    assert_eq!(all_annotations(&h), 0);
}

#[test]
fn undo_during_a_drag_puts_the_note_back_and_keeps_the_history() {
    let Some((mut h, p)) = on_sheet() else { return };
    // One step in the history: a note added.
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let id = ed
            .doc
            .add_sheet_annotation(
                p.sheet,
                SheetAnnotation::note("ISSUED FOR PERMIT", V(100.0, 60.0)),
            )
            .unwrap();
        ed.commit("Note");
        id
    };
    h.run();
    h.run();
    let before = depth(&h);
    let at = text_of(&h, p.sheet, id);
    // Press on it, move 30 points, and undo with the button still down.
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    for k in 1..=3 {
        h.hover_at(at + egui::vec2(10.0 * k as f32, 0.0));
        h.run();
    }
    assert!(h.state().drawing.view.sheet_anno_drag.is_some());
    h.state_mut().undo();
    assert!(
        h.state().drawing.view.sheet_anno_drag.is_none(),
        "the drag is given up"
    );
    assert!(!h.state().drawing.editor.doc.in_transaction());
    // The undo took the step before the drag (the note), whole; the drag left no step.
    assert_eq!(depth(&h), before - 1);
    assert!(annotations(&h, p.sheet).is_empty());
    // Moving on and letting go changes nothing more.
    h.hover_at(at + egui::vec2(60.0, 0.0));
    h.run();
    button(&h, at + egui::vec2(60.0, 0.0), false);
    h.run();
    assert_eq!(depth(&h), before - 1);
    assert!(annotations(&h, p.sheet).is_empty());
    // Redo is still there, and brings the note back where it was.
    h.state_mut().redo();
    h.run();
    assert!(matches!(
        &annotations(&h, p.sheet)[..],
        [(_, SheetAnnotation::Note { at, .. })] if *at == V(100.0, 60.0)
    ));
    assert_eq!(depth(&h), before);

    // Redo during a drag: the same. (Undo, then drag the note... there is none to drag, so
    // drag it now and redo with nothing to redo: the drag is given up, nothing changes.)
    let at = text_of(&h, p.sheet, id);
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    h.hover_at(at + egui::vec2(25.0, 0.0));
    h.run();
    h.hover_at(at + egui::vec2(40.0, 0.0));
    h.run();
    assert!(h.state().drawing.view.sheet_anno_drag.is_some());
    h.state_mut().redo();
    assert!(h.state().drawing.view.sheet_anno_drag.is_none());
    assert!(!h.state().drawing.editor.doc.in_transaction());
    button(&h, at + egui::vec2(40.0, 0.0), false);
    h.run();
    assert_eq!(depth(&h), before);
    assert!(matches!(
        &annotations(&h, p.sheet)[..],
        [(_, SheetAnnotation::Note { at, .. })] if *at == V(100.0, 60.0)
    ));
}

#[test]
fn an_empty_note_is_not_brought_back_by_undo() {
    let Some((mut h, p)) = on_sheet() else { return };
    h.get_by_label("Note").click();
    h.run();
    click_paper(&mut h, V(60.0, 250.0));
    assert_eq!(annotations(&h, p.sheet).len(), 1);
    // Nothing typed; Esc out of the field, the tool and the pick.
    for _ in 0..3 {
        h.key_press(Key::Escape);
        h.run();
    }
    assert!(annotations(&h, p.sheet).is_empty());
    // Undo, as often as there is anything to undo, never shows an empty note again; nor
    // does redo.
    for _ in 0..3 {
        h.state_mut().undo();
        h.run();
        assert!(annotations(&h, p.sheet).is_empty());
    }
    for _ in 0..3 {
        h.state_mut().redo();
        h.run();
        assert!(annotations(&h, p.sheet).is_empty());
    }
    // And none is saved.
    let text = drift_io::save(
        &h.state().drawing.editor.doc,
        &drift_io::Metadata::default(),
    );
    assert!(!text.contains("\"annotations\""), "{text}");
}

#[test]
fn two_notes_placed_without_typing_leave_no_empty_note_for_undo() {
    let Some((mut h, p)) = on_sheet() else { return };
    let empty = |h: &Harness<'_, DriftApp>| {
        annotations(h, p.sheet)
            .iter()
            .filter(|(_, a)| matches!(a, SheetAnnotation::Note { text, .. } if text.is_empty()))
            .count()
    };
    h.state_mut().set_tool(ToolKind::Note);
    h.run();
    // Note A, nothing typed; then note B: the click finishes A, which goes, and places B.
    click_paper(&mut h, V(60.0, 250.0));
    let a = annotations(&h, p.sheet)[0].0;
    // (A quick click: the caret's blink keeps frames coming while it's typed.)
    quick_click_paper(&mut h, V(60.0, 60.0));
    h.run();
    let now = annotations(&h, p.sheet);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_ne!(now[0].0, a, "the one left is B");
    // Undo takes B back and does not bring A back; further undos and redos never show A.
    h.state_mut().undo();
    h.run();
    assert!(
        annotations(&h, p.sheet).is_empty(),
        "{:?}",
        annotations(&h, p.sheet)
    );
    for _ in 0..3 {
        h.state_mut().undo();
        h.run();
        assert!(annotations(&h, p.sheet).iter().all(|(id, _)| *id != a));
    }
    for _ in 0..4 {
        h.state_mut().redo();
        h.run();
        assert!(annotations(&h, p.sheet).iter().all(|(id, _)| *id != a));
    }
    // A note with text placed before an empty one is not touched by the empty one going.
    for _ in 0..4 {
        h.state_mut().undo();
    }
    h.run();
    click_paper(&mut h, V(60.0, 250.0));
    h.run();
    h.event(Event::Text("KEEP".into()));
    h.run();
    quick_click_paper(&mut h, V(60.0, 60.0));
    quick_click_paper(&mut h, V(120.0, 60.0));
    h.run();
    let texts: Vec<String> = annotations(&h, p.sheet)
        .iter()
        .map(|(_, a)| match a {
            SheetAnnotation::Note { text, .. } => text.clone(),
            SheetAnnotation::Dimension { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => String::new(),
        })
        .collect();
    assert_eq!(
        texts.iter().filter(|t| *t == "KEEP").count(),
        1,
        "{texts:?}"
    );
    assert_eq!(
        empty(&h),
        1,
        "only the note just placed is empty: {texts:?}"
    );
    h.state_mut().undo();
    h.run();
    assert_eq!(empty(&h), 0, "undo brings no empty note back");
    assert_eq!(annotations(&h, p.sheet).len(), 1);
}

pub(super) fn secondary_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

#[test]
fn a_models_dimension_is_moved_onto_the_sheet_from_its_right_click_menu() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (dim, note) = crate::sheet_notes::tests::annotate_model(&mut p);
    // Laid out for the view's own scale, 1:10 (#426), its label 10 mm of paper off there.
    let style = p.ed.doc.draft_style();
    p.ed.doc.begin();
    p.ed.doc.set_draft_style(drift_core::DraftStyle {
        scale: 10.0,
        ..style
    });
    p.ed.doc.set_placement(dim, V(0.0, -10.0)).unwrap();
    p.ed.commit("Annotation scale");
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    let before = depth(&h);
    // Right-click the model's dimension where the view shows it: on its line, 10 mm of
    // paper under the geometry.
    let at = on_paper(&h, V(165.0, 140.0));
    secondary_click(&mut h, at);
    assert_eq!(
        h.state().drawing.view.sheet_model_hit.map(|(_, r)| r),
        Some(drift_core::AnnotationRef::Dimension(dim))
    );
    h.get_by_label("Move this dimension onto the sheet").click();
    h.run();
    h.run();
    let made = annotations(&h, p.sheet);
    assert!(
        matches!(&made[..], [(_, SheetAnnotation::Dimension { label: Some(l), .. })] if *l == V(0.0, -10.0)),
        "{made:?}"
    );
    assert_eq!(depth(&h), before + 1, "one undo step");
    // It is picked on the sheet; the model keeps the relation (it drives the line) but the
    // view prints it no more; the note is untouched.
    assert_eq!(
        h.state().picked_sheet_annotation(),
        Some((p.sheet, made[0].0))
    );
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.constraint(dim).is_some());
    assert!(!doc.view_prints_dimension(p.view, dim));
    assert!(doc.annotation(note).is_some());

    // The view's Inspector moves the rest (the note) with one button.
    h.state_mut().drawing.view.sheet_pick = SheetPick::View;
    h.run();
    h.get_by_label("Move onto sheet").scroll_to_me();
    h.run();
    h.get_by_label("Move onto sheet").click();
    h.run();
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    assert!(h.state().drawing.editor.doc.annotation(note).is_none());
    assert_eq!(depth(&h), before + 2);
    assert_eq!(h.state().view_annotation_count(), 0);
    // Undo, twice: the model is as it was and the sheet has none.
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(h.state().drawing.editor.doc, p.ed.doc);
}

/// Through a view on a sheet, the pointer snaps to the kinds the snap pie has on, as it does
/// on the model canvas.
#[test]
fn snapping_through_a_view_keeps_to_the_snap_kinds() {
    use drift_geom::{SnapKind, SnapKinds};
    let Some((mut h, _)) = on_sheet() else { return };
    h.get_by_label("Note").click();
    h.run();
    let snap_at = |h: &mut Harness<'_, DriftApp>, p: DVec2| {
        let at = on_paper(h, p);
        h.hover_at(at);
        h.run();
        h.state().drawing.view.pointer.and_then(|p| p.snap)
    };
    // The line's middle is on the paper at (200, 150).
    let s = snap_at(&mut h, V(200.0, 150.3)).expect("a snap");
    assert_eq!(s.kind, SnapKind::Midpoint);
    h.state_mut().drawing.editor.prefs.snap_kinds = SnapKinds::ALL.with(SnapKind::Midpoint, false);
    let s = snap_at(&mut h, V(200.0, 150.2)).expect("a snap");
    assert_eq!(s.kind, SnapKind::OnCurve, "the line itself, not its middle");
}

/// A note at `at`, put on the plan's sheet.
fn add_note(h: &mut Harness<'_, DriftApp>, p: &Plan, at: DVec2) -> SheetAnnotationId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed
        .doc
        .add_sheet_annotation(p.sheet, SheetAnnotation::note("SEE A", at))
        .unwrap();
    ed.commit("Note");
    h.run();
    h.run();
    id
}

fn add_dimension(h: &mut Harness<'_, DriftApp>, p: &Plan) -> SheetAnnotationId {
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    click_paper(h, V(170.0, 150.0));
    click_paper(h, V(200.0, 135.0));
    h.state_mut().set_tool(ToolKind::Select);
    h.state_mut().pick_sheet_annotation(None);
    h.run();
    annotations(h, p.sheet)
        .into_iter()
        .find(|(_, a)| matches!(a, SheetAnnotation::Dimension { .. }))
        .expect("made")
        .0
}

fn note_at(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> DVec2 {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Note { at, .. }) => *at,
        other => panic!("not a note: {other:?}"),
    }
}

fn view_at(h: &Harness<'_, DriftApp>, p: &Plan) -> DVec2 {
    h.state()
        .drawing
        .editor
        .doc
        .sheet(p.sheet)
        .unwrap()
        .viewports[0]
        .at
}

fn shift_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::SHIFT));
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
}

#[test]
fn the_sheet_tools_light_what_a_click_would_pick_in_the_view() {
    let Some((mut h, p)) = on_sheet() else { return };
    for tool in [ToolKind::Note, ToolKind::Dimension] {
        h.state_mut().set_tool(tool);
        let on = on_paper(&h, V(170.0, 150.0));
        h.hover_at(on);
        h.run();
        assert_eq!(h.state().drawing.editor.hovered, Some(p.line), "{tool:?}");
        save_png(&format!("drift_ui_sheet_hover_{tool:?}.png"), &mut h);
        let off = on_paper(&h, V(60.0, 40.0));
        h.hover_at(off);
        h.run();
        if tool == ToolKind::Note {
            assert_eq!(h.state().drawing.editor.hovered, None);
        }
    }
}

#[test]
fn a_picked_sheet_dimension_names_the_geometry_it_lights() {
    let Some((mut h, p)) = on_sheet() else { return };
    let dim = add_dimension(&mut h, &p);
    let a = annotations(&h, p.sheet)
        .into_iter()
        .find(|(id, _)| *id == dim)
        .unwrap()
        .1;
    assert!(!crate::app::sheet_annot_ui::tied_geometry(&a).is_empty());
    let at = text_of(&h, p.sheet, dim);
    click(&mut h, at);
    save_png("drift_ui_sheet_dim_lights.png", &mut h);
}

#[test]
fn a_note_picked_with_a_view_moves_with_it_and_alone_it_stays() {
    let Some((mut h, p)) = on_sheet() else { return };
    let note = add_note(&mut h, &p, V(100.0, 60.0));
    let dim = add_dimension(&mut h, &p);
    let label = |h: &Harness<'_, DriftApp>| match h
        .state()
        .drawing
        .editor
        .doc
        .sheet_annotation(p.sheet, dim)
    {
        Some(SheetAnnotation::Dimension { label, .. }) => *label,
        _ => panic!("a dimension"),
    };
    let was_label = label(&h);
    let view = on_paper(&h, V(230.0, 160.0));
    click(&mut h, view);
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    let (was_view, was_note) = (view_at(&h, &p), note_at(&h, &p, note));
    // Alone: the note stays.
    h.key_press(Key::ArrowLeft);
    h.run();
    assert_eq!(view_at(&h, &p), was_view - V(1.0, 0.0));
    assert_eq!(note_at(&h, &p, note), was_note);
    // With the note and dimension: they go along, the dimension only with its view.
    for id in [note, dim] {
        let at = text_of(&h, p.sheet, id);
        shift_click(&mut h, at);
    }
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(h.state().picked_sheet_annotations(), [note, dim].into());
    let before = depth(&h);
    let (view0, note0) = (view_at(&h, &p), note_at(&h, &p, note));
    h.key_press(Key::ArrowUp);
    h.run();
    assert_eq!(view_at(&h, &p), view0 + V(0.0, 1.0));
    assert_eq!(note_at(&h, &p, note), note0 + V(0.0, 1.0));
    assert_eq!(label(&h), was_label, "it follows its view already");
    assert_eq!(depth(&h), before + 1);
    // Dragged by the view, and then by the note.
    let zoom = h.state().drawing.view.preview.zoom;
    let grabs = [
        on_paper(&h, V(230.0, 160.0)),
        text_of(&h, p.sheet, note) + egui::vec2(-8.0 * zoom, 0.0),
    ];
    for from in grabs {
        let (v, n) = (view_at(&h, &p), note_at(&h, &p, note));
        drag(&mut h, from, from + egui::vec2(-8.0 * zoom, 0.0));
        let (dv, dn) = (view_at(&h, &p) - v, note_at(&h, &p, note) - n);
        assert!(dv.x < -4.0, "{dv}");
        assert!(dv.distance(dn) < 1e-6, "{dv} {dn}");
        assert_eq!(h.state().picked_sheet_annotations(), [note, dim].into());
    }
    // A plain click on the view picks it alone.
    let v = on_paper(&h, view_at(&h, &p) + V(30.0, 10.0));
    click(&mut h, v);
    assert!(h.state().picked_sheet_annotations().is_empty());
    // Ctrl+A, Delete: all of it, one step.
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.run();
    assert_eq!(h.state().picked_sheet_annotations().len(), 2);
    let before = depth(&h);
    h.key_press(Key::Delete);
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(depth(&h), before + 1);
    h.state_mut().undo();
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 2);
}

#[test]
fn a_box_picks_notes_as_well_as_views() {
    let Some((mut h, p)) = on_sheet() else { return };
    let note = add_note(&mut h, &p, V(60.0, 40.0));
    let (a, b) = (on_paper(&h, V(30.0, 55.0)), on_paper(&h, V(90.0, 25.0)));
    drag(&mut h, a, b);
    assert_eq!(h.state().picked_sheet_annotations(), [note].into());
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, note)));
}

#[test]
fn sheet_annotations_are_duplicated_copied_cut_and_pasted() {
    let Some((mut h, p)) = on_sheet() else { return };
    let note = add_note(&mut h, &p, V(100.0, 60.0));
    let dim = add_dimension(&mut h, &p);
    // Shift+D holds a copy; nothing is in the drawing until the click. Esc lets it go.
    let at = text_of(&h, p.sheet, note);
    click(&mut h, at);
    let before = depth(&h);
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::D);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none());
    assert_eq!(depth(&h), before);
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::D);
    h.run();
    let to = at + egui::vec2(0.0, -40.0);
    click(&mut h, to);
    let copy = h.state().picked_sheet_annotation().expect("picked").1;
    assert_ne!(copy, note);
    assert!(note_at(&h, &p, copy).y > 61.0);
    assert_eq!(note_at(&h, &p, note), V(100.0, 60.0));
    assert_eq!(depth(&h), before + 1);
    // Copy and paste a dimension: it still measures, its label where it was put.
    let at = text_of(&h, p.sheet, dim);
    click(&mut h, at);
    h.event(Event::Copy);
    h.run();
    h.event(Event::Paste("Drift sheet dimension".into()));
    h.run();
    let to = on_paper(&h, V(200.0, 120.0));
    click(&mut h, to);
    let pasted = h.state().picked_sheet_annotation().expect("picked").1;
    let SheetAnnotation::Dimension { port, label, .. } = h
        .state()
        .drawing
        .editor
        .doc
        .sheet_annotation(p.sheet, pasted)
        .unwrap()
        .clone()
    else {
        panic!("a dimension")
    };
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert_eq!(sheet.viewports[0].id, Some(port));
    assert!((label.unwrap().y + 30.0).abs() < 4.0, "{label:?}");
    // Other text on the clipboard isn't mistaken for it.
    h.event(Event::Paste("something else".into()));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none());
    // Cut takes it away; paste in place puts it back where it was.
    h.event(Event::Cut);
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 3);
    let ctx = h.ctx.clone();
    h.state_mut().paste_on_sheet(&ctx, None, true);
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 4);
}

#[test]
fn a_note_with_a_leader_into_a_view_follows_when_the_view_is_moved() {
    let Some((mut h, p)) = on_sheet() else { return };
    let free = add_note(&mut h, &p, V(100.0, 60.0));
    let tied = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let port = ed.doc.tie_viewport(p.sheet, 0).unwrap();
        let mut note = SheetAnnotation::note("EDGE", V(120.0, 230.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(drift_core::SheetLeader::through(
                port,
                drift_core::Anchor::Curve {
                    curve: p.line,
                    t: 0.5,
                },
            ));
        }
        let id = ed.doc.add_sheet_annotation(p.sheet, note).unwrap();
        ed.commit("Note");
        id
    };
    h.run();
    h.run();
    let (v, t) = (view_at(&h, &p), note_at(&h, &p, tied));
    let before = depth(&h);
    let zoom = h.state().drawing.view.preview.zoom;
    let from = on_paper(&h, V(230.0, 160.0));
    drag(&mut h, from, from + egui::vec2(-10.0 * zoom, 0.0));
    let moved = view_at(&h, &p) - v;
    assert!(moved.x < -5.0, "{moved}");
    assert!((note_at(&h, &p, tied) - t).distance(moved) < 1e-6);
    assert_eq!(note_at(&h, &p, free), V(100.0, 60.0), "a free note stays");
    assert_eq!(depth(&h), before + 1);
    h.state_mut().undo();
    h.run();
    assert_eq!(note_at(&h, &p, tied), t);
    assert_eq!(view_at(&h, &p), v);
}

/// The leaders of note `id`.
fn leaders(
    h: &Harness<'_, DriftApp>,
    p: &Plan,
    id: SheetAnnotationId,
) -> Vec<drift_core::SheetLeader> {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Note { leaders, .. }) => leaders.clone(),
        other => panic!("not a note: {other:?}"),
    }
}

#[test]
fn a_blocks_curve_lights_in_a_view_and_a_leader_attaches_to_it() {
    let Some((mut h, p)) = on_sheet() else { return };
    {
        // A copy of a block: one line 300 mm above the plan's (30 mm up the paper).
        let ed = &mut h.state_mut().drawing.editor;
        let a = ed.doc.add_point(V(0.0, 300.0));
        let b = ed.doc.add_point(V(1000.0, 300.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.sync();
        ed.selection = [line].into_iter().collect();
        ed.make_block("Bar").unwrap();
        assert!(ed.doc.get(line).is_none());
    }
    h.run();
    h.state_mut().set_tool(ToolKind::Note);
    let on = on_paper(&h, V(190.0, 180.0));
    h.hover_at(on);
    h.run();
    assert!(h.state().tool.sheet_hover_shape().is_some());
    let accent = crate::theme::accent(h.ctx.theme() == egui::Theme::Dark);
    let image = h.render().expect("an image");
    let scale = h.ctx.pixels_per_point();
    let probe = on_paper(&h, V(165.0, 180.0));
    let near = (-3..=3).any(|dy| {
        let px = image.get_pixel(
            (probe.x * scale) as u32,
            ((probe.y * scale) as i32 + dy) as u32,
        );
        (0..3).all(|i| px.0[i].abs_diff(accent.to_array()[i]) < 40)
    });
    assert!(near, "the block's line is drawn in the accent");
    save_png("drift_ui_sheet_hover_block.png", &mut h);
    click(&mut h, on);
    assert!(h.state().tool.is_busy(), "a leader is started on it");
    click_paper(&mut h, V(190.0, 220.0));
    let id = h.state().picked_sheet_annotation().expect("placed").1;
    let l = leaders(&h, &p, id)[0];
    assert_eq!(l.port, Some(p.port));
    let drift_core::Anchor::Free(at) = l.leader.to else {
        panic!("{l:?}")
    };
    assert!((at.y - 300.0).abs() < 1e-6, "on the block's line: {at}");
}

#[test]
fn a_sheet_notes_leaders_are_added_re_attached_and_removed() {
    use drift_core::Anchor;
    // (Tall enough for the Inspector's last rows in any computer's font.)
    let Some((mut h, p)) = harness_tabs_only(1280.0, TALL).and_then(on_sheet_in) else {
        return;
    };
    let id = add_note(&mut h, &p, V(200.0, 230.0));
    h.run();
    let text = text_of(&h, p.sheet, id);
    click(&mut h, text);
    let plus = {
        let app = h.state();
        let sheet = app.drawing.editor.doc.sheet(p.sheet).unwrap().clone();
        let layouts = app.sheet_layouts(&h.ctx, &sheet);
        let crate::sheet_notes::SheetShape::Note(n) = &layouts[0].shape else {
            panic!("a note")
        };
        crate::app::note_ui::note_layout_grips(n)
            .into_iter()
            .find(|(_, g)| matches!(g, crate::app::note_ui::LeaderGrip::New(_)))
            .expect("a +")
            .0
    };
    // Dragged from the +: a leader to the line, through the view.
    let before = depth(&h);
    let on_line = on_paper(&h, V(170.0, 150.0));
    h.hover_at(plus);
    h.run();
    button(&h, plus, true);
    h.run();
    for at in [plus + (on_line - plus) * 0.5, on_line] {
        h.hover_at(at);
        h.run();
    }
    save_png("drift_ui_sheet_leader_drag.png", &mut h);
    button(&h, on_line, false);
    h.run();
    let l = leaders(&h, &p, id);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].port, Some(p.port));
    assert_eq!(l[0].leader.to.entity(), Some(p.line));
    assert_eq!(depth(&h), before + 1);
    assert_eq!(note_at(&h, &p, id), V(200.0, 230.0), "the text stays");

    // Add leader in the Inspector, then a click on the line's end.
    h.get_by_label("Add leader").click();
    h.run();
    click_paper(&mut h, V(250.0, 150.0));
    let l = leaders(&h, &p, id);
    assert_eq!(l.len(), 2);
    assert_eq!(l[1].leader.to, Anchor::Point(p.b));
    save_png("drift_ui_sheet_leader_grips.png", &mut h);

    // The second's end is dragged to the other end of the line; off the view, to the paper.
    let (from, to) = (on_paper(&h, V(250.0, 150.0)), on_paper(&h, V(150.0, 150.0)));
    drag(&mut h, from, to);
    assert_eq!(leaders(&h, &p, id)[1].leader.to, Anchor::Point(p.a));
    let from = on_paper(&h, V(150.0, 150.0));
    let to = on_paper(&h, V(60.0, 40.0));
    drag(&mut h, from, to);
    let l = leaders(&h, &p, id)[1];
    assert_eq!(l.port, None);
    assert!(matches!(l.leader.to, Anchor::Free(at) if at.distance(V(60.0, 40.0)) < 0.5));

    // Aimed, then Esc: nothing changes and the note stays picked.
    let before = depth(&h);
    h.get_by_label("Add leader").click();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.sheet_leader_aim.is_none());
    assert_eq!(h.state().picked_sheet_note(), Some((p.sheet, id)));
    assert_eq!(depth(&h), before);

    // A leader clicked and deleted: the note and its other leader stay.
    let on = on_paper(&h, V(60.0, 40.0).lerp(V(200.0, 230.0), 0.3));
    let tip = on_paper(&h, V(60.0, 40.0));
    click(&mut h, on);
    if h.state().picked_sheet_leader().is_none() {
        // (The leader lands at the text's edge, so its middle isn't quite that line's.)
        let again = on_paper(&h, V(200.0, 230.0));
        click(&mut h, again);
        click(&mut h, tip);
    }
    assert_eq!(h.state().picked_sheet_leader(), Some((p.sheet, id, 1)));
    h.key_press(Key::Delete);
    h.run();
    let l = leaders(&h, &p, id);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].leader.to.entity(), Some(p.line));
    h.state_mut().undo();
    h.run();
    assert_eq!(leaders(&h, &p, id).len(), 2);
    // With no leader picked, Delete takes the note.
    let text = text_of(&h, p.sheet, id);
    click(&mut h, text);
    assert!(h.state().picked_sheet_leader().is_none());
    h.key_press(Key::Delete);
    h.run();
    assert!(annotations(&h, p.sheet).is_empty());
}

#[test]
fn a_sheet_dimension_stops_at_its_views_border_with_a_break_mark() {
    let Some((mut h, p)) = on_sheet() else { return };
    let dim = add_dimension(&mut h, &p);
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut v = doc.view(p.view).unwrap().clone();
    v.center = V(250.0, 0.0);
    v.size = V(700.0, 600.0);
    doc.set_view(p.view, v);
    h.run();
    h.run();
    let app = h.state();
    let sheet = app.drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    let layouts = app.sheet_layouts(&h.ctx, &sheet);
    let l = layouts.iter().find(|l| l.id == dim).expect("drawn");
    let crate::sheet_notes::SheetShape::Dimension(d) = &l.shape else {
        panic!("a dimension")
    };
    assert_eq!(d.cut, [false, true]);
    // Still picked by its label.
    let at = text_of(&h, p.sheet, dim);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, dim)));
    click_paper(&mut h, V(60.0, 40.0));
    save_png("drift_ui_sheet_dim_cut.png", &mut h);
}

// ----- The annotation scale on sheets (#426) ---------------------------------------------

pub(super) fn double_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    // (The two clicks land three of the harness's quarter-second frames apart here.)
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.run();
    // (The harness's frames are a quarter of a second apart: leave longer than that since
    // any click before.)
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..2 {
        button(h, at, true);
        h.step();
        button(h, at, false);
        h.step();
    }
    h.run();
}

/// The plan's line, as long as it is now.
fn line_length(h: &Harness<'_, DriftApp>, p: &Plan) -> f64 {
    let doc = &h.state().drawing.editor.doc;
    doc.point(p.a).unwrap().distance(doc.point(p.b).unwrap())
}

/// The plan's view with its Dimensions and Notes switches set to `on`.
pub(super) fn view_switches(h: &mut Harness<'_, DriftApp>, p: &Plan, on: bool) {
    let ed = &mut h.state_mut().drawing.editor;
    let mut v = ed.doc.view(p.view).unwrap().clone();
    v.dimensions = on;
    v.notes = on;
    ed.doc.begin();
    ed.doc.set_view(p.view, v);
    ed.commit("View");
    h.run();
    h.run();
}

/// Type `value` over a dimension's open value and press Enter.
fn type_value(h: &mut Harness<'_, DriftApp>, value: &str) {
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(h, value);
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

#[test]
fn a_driving_dimension_seen_through_a_view_is_set_from_the_sheet() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (dim, _) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    // A double-click on the model's dimension where the view shows it: its value opens on
    // the sheet.
    let at = on_paper(&h, V(165.0, 140.0));
    double_click(&mut h, at);
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim),
        "its value to type"
    );
    let before = depth(&h);
    type_value(&mut h, "1200");
    assert!(
        (line_length(&h, &p) - 1200.0).abs() < 1e-6,
        "it drives the model"
    );
    assert_eq!(depth(&h), before + 1, "one undo step");
    assert!(h.state().drawing.dimension_edit.is_none());
    save_png("drift_ui_sheet_driving_dim.png", &mut h);
}

#[test]
fn a_sheet_dimension_brought_from_a_driving_one_sets_the_model() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (dim, _) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    // Copied onto the sheet, and the view's own switched off: only the sheet's shows.
    let port = drift_edit::sheet_annotations::SheetPort::of(
        h.state().drawing.editor.doc.sheet(p.sheet).unwrap(),
        0,
    )
    .unwrap();
    h.state_mut()
        .drawing
        .editor
        .bring_to_sheet(
            p.sheet,
            port,
            &[drift_core::AnnotationRef::Dimension(dim)],
            drift_edit::sheet_annotations::ToSheet::Copy,
        )
        .unwrap();
    view_switches(&mut h, &p, false);
    let made = annotations(&h, p.sheet);
    assert_eq!(made.len(), 1);
    let at = text_of(&h, p.sheet, made[0].0);
    double_click(&mut h, at);
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim),
        "the model's dimension it measures"
    );
    type_value(&mut h, "800");
    assert!((line_length(&h, &p) - 800.0).abs() < 1e-6);
    // With the model's dimension gone, the sheet's only measures: the status bar says so.
    h.state_mut().undo();
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.remove_constraint(dim);
    ed.commit("Delete");
    h.run();
    h.run();
    double_click(&mut h, at);
    assert!(h.state().drawing.dimension_edit.is_none());
    assert!((line_length(&h, &p) - 1000.0).abs() < 1e-6);
}

#[test]
fn a_view_at_another_scale_offers_to_bring_the_models_annotations_onto_the_sheet() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (_, note) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    // The view is 1:10 and the annotation scale 1:1: a new view there leaves them off.
    view_switches(&mut h, &p, false);
    h.state_mut().drawing.view.sheet_pick = SheetPick::View;
    h.run();
    h.run();
    assert_eq!(
        h.state().view_annotation_count(),
        2,
        "the dimension and the note"
    );
    assert!(h.query_by_label("Move onto sheet").is_none());
    let before = depth(&h);
    h.get_by_label("Bring onto sheet").scroll_to_me();
    h.run();
    h.get_by_label("Bring onto sheet").click();
    h.run();
    h.run();
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    assert_eq!(depth(&h), before + 1, "one undo step");
    // A copy: the model keeps its own.
    assert!(h.state().drawing.editor.doc.annotation(note).is_some());
    save_png("drift_ui_sheet_bring_off_scale.png", &mut h);
}

#[test]
fn the_annotation_scale_is_in_the_status_bar_on_a_sheet_and_the_model() {
    let Some((mut h, _)) = on_sheet() else {
        return;
    };
    // On a sheet: the status bar has it, and a click opens Drawing settings, where it is set.
    h.state_mut().drawing.view.sheet_pick = SheetPick::Paper;
    h.run();
    h.run();
    assert!(
        h.query_by_label("Annotations 1:1").is_some(),
        "the status bar"
    );
    h.get_by_label("Annotations 1:1").click();
    h.run();
    assert!(h.state().show_drawing_settings);
    h.state_mut().show_drawing_settings = false;
    // On the model too.
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    h.get_by_label("Annotations 1:1").click();
    h.run();
    assert!(h.state().show_drawing_settings);
}

#[test]
fn add_view_from_a_sheet_leaves_the_view_as_drawn_and_off_the_sheet() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // Drawn with the View tool at the annotation scale, 1:1: it shows the model's
    // annotations, as a view at that scale does.
    let crop = drift_core::Bounds {
        min: V(-100.0, -100.0),
        max: V(1100.0, 600.0),
    };
    let ed = &mut h.state_mut().drawing.editor;
    let scale = ed.doc.draft_style().scale;
    ed.doc.begin();
    let view = ed
        .doc
        .add_view(drift_core::View::new("Added", crop, scale).annotated_for(scale));
    ed.commit("View");
    let placed = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .doc
            .sheet(p.sheet)
            .unwrap()
            .viewports
            .len()
    };
    let before = placed(&h);
    // Asked for from the sheet, it goes in the Views list, picked: on no sheet, at the scale
    // it was drawn at, its switches as they were (a view goes on a sheet when dragged there).
    h.state_mut().drawing.add_view_on = Some(p.sheet);
    assert!(h.state_mut().view_drawn(view));
    assert_eq!(placed(&h), before);
    assert_eq!(h.state().drawing.picked_view, Some(view));
    let v = h.state().drawing.editor.doc.view(view).unwrap().clone();
    assert_eq!(v.scale, scale);
    assert!(v.dimensions && v.notes);
}

#[test]
fn a_double_click_on_a_sheet_reaches_as_far_as_on_the_canvas() {
    // Near the dimension's line and its text, as near as the canvas picks (#426), with the
    // second click a few pixels from the first.
    for (base, off) in [(V(165.0, 140.0), 7.0), (V(200.0, 141.5), 8.0)] {
        let Some((mut h, mut p)) = on_sheet() else {
            return;
        };
        let (dim, _) = crate::sheet_notes::tests::annotate_model(&mut p);
        h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
        h.run();
        h.run();
        let at = on_paper(&h, base) + egui::vec2(0.0, off);
        h.ctx
            .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
        h.hover_at(at);
        h.run();
        for _ in 0..4 {
            h.step();
        }
        for k in 0..2 {
            let q = at + egui::vec2(3.0 * k as f32, 0.0);
            button(&h, q, true);
            h.step();
            button(&h, q, false);
            h.step();
        }
        h.run();
        assert_eq!(
            h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
            Some(dim),
            "{off} px off"
        );
    }
}

#[test]
fn a_double_click_just_off_a_sheet_notes_text_types_in_it() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (_, note) = crate::sheet_notes::tests::annotate_model(&mut p);
    let port =
        drift_edit::sheet_annotations::SheetPort::of(p.ed.doc.sheet(p.sheet).unwrap(), 0).unwrap();
    p.ed.bring_to_sheet(
        p.sheet,
        port,
        &[drift_core::AnnotationRef::Annotation(note)],
        drift_edit::sheet_annotations::ToSheet::Move,
    )
    .unwrap();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    let made = annotations(&h, p.sheet);
    // Its text's middle, then 5 px under the text's foot (the text is under 20 px high).
    let rect = {
        let app = h.state();
        let painter = egui::Painter::new(
            h.ctx.clone(),
            egui::LayerId::background(),
            app.drawing.view.canvas_rect,
        );
        let doc = &app.drawing.editor.doc;
        let map = app.paper_map(app.drawing.view.canvas_rect);
        crate::sheet_notes::layout_sheet_annotations(
            &painter,
            doc,
            doc.sheet(p.sheet).unwrap(),
            &map,
        )
        .into_iter()
        .find(|l| l.id == made[0].0)
        .and_then(|l| l.text_rect())
        .expect("its text")
    };
    let at = egui::pos2(rect.center().x, rect.bottom() + 5.0);
    double_click(&mut h, at);
    assert!(
        h.state().drawing.note_edit.is_some(),
        "typing into the note"
    );
}

#[test]
fn the_sheet_holds_still_when_the_canvas_changes_size() {
    let Some((mut h, _)) = on_sheet() else {
        return;
    };
    let paper = V(180.0, 150.0);
    let rect = h.state().drawing.view.canvas_rect;
    let before = on_paper(&h, paper);
    // A narrower window (as when a panel opens beside the canvas): the same paper point
    // stays at the same place on screen, so a click's second half lands where its first did.
    let size = h.ctx.content_rect().size();
    h.set_size(size - egui::vec2(200.0, 0.0));
    h.run();
    h.run();
    assert_ne!(
        h.state().drawing.view.canvas_rect,
        rect,
        "the canvas changed"
    );
    let after = on_paper(&h, paper);
    assert!((after - before).length() < 1e-3, "{before:?} -> {after:?}");
}

#[test]
fn two_double_clicks_in_a_row_both_open_the_value() {
    // Four quick clicks: egui calls the third and fourth triple-clicks; counted in pairs
    // (#426), the first two open the dimension's value and, once it is put away, the last
    // two open it again.
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (dim, _) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    let at = on_paper(&h, V(165.0, 140.0));
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    for k in 0..4 {
        button(&h, at, true);
        h.step();
        button(&h, at, false);
        h.step();
        if k == 1 {
            assert_eq!(
                h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
                Some(dim),
                "open after the first pair"
            );
            h.state_mut().drawing.dimension_edit = None;
        }
    }
    h.run();
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim),
        "open again after the second pair"
    );
}

#[test]
fn a_views_sheet_dimensions_are_picked_moved_and_set() {
    // A view at another scale, its model dimensions off, with a dimension brought onto the
    // sheet through it: that dimension is what it shows, and it is worked on.
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let (dim, _) = crate::sheet_notes::tests::annotate_model(&mut p);
    let port =
        drift_edit::sheet_annotations::SheetPort::of(p.ed.doc.sheet(p.sheet).unwrap(), 0).unwrap();
    p.ed.bring_to_sheet(
        p.sheet,
        port,
        &[drift_core::AnnotationRef::Dimension(dim)],
        drift_edit::sheet_annotations::ToSheet::Copy,
    )
    .unwrap();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    view_switches(&mut h, &p, false);
    let made = annotations(&h, p.sheet);
    let at = text_of(&h, p.sheet, made[0].0);
    // A click picks it.
    click(&mut h, at);
    assert_eq!(
        h.state().picked_sheet_annotation(),
        Some((p.sheet, made[0].0))
    );
    // A drag moves its label, one undo step.
    let before = depth(&h);
    drag(&mut h, at, at + egui::vec2(0.0, 20.0));
    assert_eq!(depth(&h), before + 1);
    let at = text_of(&h, p.sheet, made[0].0);
    // A double-click opens the value of the model's dimension it measures.
    double_click(&mut h, at);
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim)
    );
    type_value(&mut h, "1100");
    assert!((line_length(&h, &p) - 1100.0).abs() < 1e-6);
}

/// Two more points on the plan's line, at x = 400 and 700 in the model (190 and 220 on the
/// paper): with its ends, four along the row.
fn row_points(h: &mut Harness<'_, DriftApp>) -> [drift_core::EntityId; 2] {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = [400.0, 700.0].map(|x| ed.doc.add_point(V(x, 0.0)));
    ed.commit("Points");
    h.run();
    ids
}

/// The sheet's dimensions in the order made: what each measures now and its label (paper
/// mm from its anchor).
fn sheet_dims(h: &Harness<'_, DriftApp>, sheet: SheetId) -> Vec<(SheetAnnotationId, f64, DVec2)> {
    let doc = &h.state().drawing.editor.doc;
    annotations(h, sheet)
        .into_iter()
        .filter_map(|(id, a)| match a {
            SheetAnnotation::Dimension { measure, label, .. } => {
                Some((id, drift_solver::measure(doc, &measure)?, label?))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn chain_dimensions_run_along_a_row_on_a_sheet() {
    let Some((mut h, p)) = on_sheet() else { return };
    row_points(&mut h);
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    // The tool's Chain mode, as in the model.
    h.get_by_label("Chain").click();
    h.run();
    assert_eq!(
        h.state().drawing.editor.prefs.dim_mode,
        drift_edit::editor::DimMode::Chain
    );
    h.state_mut().drawing.editor.prefs.dim_overall = false;
    let before = depth(&h);
    // The line's end, the first point, and the label under them.
    click_paper(&mut h, V(150.0, 150.0));
    click_paper(&mut h, V(190.0, 150.0));
    click_paper(&mut h, V(170.0, 135.0));
    assert_eq!(sheet_dims(&h, p.sheet).len(), 1);
    // Each click adds the next, from the one before, through the same view.
    assert!(!h.state().tool.is_busy());
    click_paper(&mut h, V(220.0, 150.0));
    click_paper(&mut h, V(250.0, 150.0));
    let dims = sheet_dims(&h, p.sheet);
    assert_eq!(
        dims.iter().map(|d| d.1).collect::<Vec<_>>(),
        vec![400.0, 300.0, 300.0]
    );
    for d in &dims {
        assert!((d.2.y - dims[0].2.y).abs() < 1e-6, "one line: {dims:?}");
    }
    assert_eq!(depth(&h), before + 3, "one undo step each");
    assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 0);
    // B: baseline from here on (from the row's base, a step further out); B again: chain.
    h.key_press(Key::B);
    h.run();
    assert!(
        h.state().tool.hint().contains("baseline"),
        "{}",
        h.state().tool.hint()
    );
    h.key_press(Key::B);
    h.run();
    // A click on the paper off the row is let go; Esc ends the row and keeps the tool.
    click_paper(&mut h, V(60.0, 40.0));
    assert_eq!(sheet_dims(&h, p.sheet).len(), 3);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    assert!(!h.state().tool.holds_viewport());
    // The next click starts afresh; a row ended by Enter has its overall (Overall on).
    h.state_mut().drawing.editor.prefs.dim_overall = true;
    click_paper(&mut h, V(150.0, 150.0));
    assert!(h.state().tool.is_busy());
    click_paper(&mut h, V(190.0, 150.0));
    click_paper(&mut h, V(170.0, 110.0));
    click_paper(&mut h, V(220.0, 150.0));
    assert_eq!(sheet_dims(&h, p.sheet).len(), 5);
    h.key_press(Key::Enter);
    h.run();
    let dims = sheet_dims(&h, p.sheet);
    assert_eq!(dims.len(), 6, "{dims:?}");
    assert_eq!(dims[5].1, 700.0, "the overall");
    assert!(!h.state().tool.holds_viewport());
    assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
}

/// Three horizontal sheet dimensions along the row, their labels 10, 13 and 30 mm under it.
fn stacked(h: &mut Harness<'_, DriftApp>, p: &Plan) -> Vec<SheetAnnotationId> {
    let [m, n] = row_points(h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = [(p.a, m, 10.0), (m, n, 13.0), (n, p.b, 30.0)]
        .map(|(a, b, below)| {
            let c = drift_core::Constraint::HorizontalDistance { a, b, value: 0.0 };
            ed.doc
                .add_sheet_annotation(
                    p.sheet,
                    SheetAnnotation::dimension(p.port, c, Some(V(0.0, -below))),
                )
                .unwrap()
        })
        .to_vec();
    ed.commit("Dimensions");
    h.run();
    ids
}

#[test]
fn picked_sheet_dimensions_align_and_space_evenly() {
    let Some((mut h, p)) = on_sheet() else { return };
    let ids = stacked(&mut h, &p);
    let ctx = h.ctx.clone();
    // One picked: nothing to line up.
    h.state_mut().pick_sheet_annotation(Some(ids[0]));
    h.run();
    assert_eq!(h.state().can_align_dimensions(), (false, false));
    h.state_mut()
        .pick_sheet_annotations(ids.iter().copied().collect());
    h.run();
    assert_eq!(h.state().can_align_dimensions(), (true, true));
    let before = depth(&h);
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::AlignDimensions);
    h.run();
    let ys: Vec<f64> = sheet_dims(&h, p.sheet).iter().map(|d| d.2.y).collect();
    assert_eq!(ys, vec![-10.0, -10.0, -10.0], "on the first one's line");
    assert_eq!(depth(&h), before + 1, "one undo step");
    h.state_mut().undo();
    h.run();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::SpaceDimensions);
    h.run();
    let ys: Vec<f64> = sheet_dims(&h, p.sheet).iter().map(|d| d.2.y).collect();
    assert!(
        (ys[0] + 10.0).abs() < 1e-9 && (ys[1] + 20.0).abs() < 1e-9 && (ys[2] + 30.0).abs() < 1e-9,
        "evenly between the outermost: {ys:?}"
    );
    // The model's dimensions are untouched by it: there are none, and none were made.
    assert_eq!(h.state().drawing.editor.doc.constraints().count(), 0);
    // Right-click on the sheet offers both.
    let at = text_of(&h, p.sheet, ids[0]);
    secondary_click(&mut h, at);
    assert!(h.query_by_label("Align dimensions").is_some());
    assert!(h.query_by_label("Space dimensions evenly").is_some());
}

#[test]
fn a_dragged_sheet_dimension_snaps_level_with_another() {
    let Some((mut h, p)) = on_sheet() else { return };
    let ids = stacked(&mut h, &p);
    // The third one dragged up 19.8 mm by its line (#780): 0.2 mm short of the first's.
    let from = beside_label(&sheet_dim_layout(&h, p.sheet, ids[2]));
    let zoom = h.state().drawing.view.preview.zoom;
    assert!(0.2 * zoom <= 6.0, "within the snap at this zoom: {zoom}");
    let to = from + egui::vec2(0.0, -19.8 * zoom);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    assert!(
        h.state().drawing.view.sheet_dim_guide.is_some(),
        "a guide shows what it snapped to"
    );
    save_png("drift_ui_sheet_dimension_snap.png", &mut h);
    button(&h, to, false);
    h.run();
    let ys: Vec<f64> = sheet_dims(&h, p.sheet).iter().map(|d| d.2.y).collect();
    assert!((ys[2] + 10.0).abs() < 1e-9, "level with the first: {ys:?}");
    assert!(h.state().drawing.view.sheet_dim_guide.is_none());
    // Ctrl places freely.
    h.state_mut().undo();
    h.run();
    h.hover_at(from);
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::COMMAND));
    button(&h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    assert!(h.state().drawing.view.sheet_dim_guide.is_none());
    button(&h, to, false);
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
    let ys: Vec<f64> = sheet_dims(&h, p.sheet).iter().map(|d| d.2.y).collect();
    assert!((ys[2] + 10.2).abs() < 0.05, "where it was put: {ys:?}");
}

/// Sheet dimension `id` as laid out on screen in the sheet editor.
fn sheet_dim_layout(
    h: &Harness<'_, DriftApp>,
    sheet: SheetId,
    id: SheetAnnotationId,
) -> crate::annotations::DimLayout {
    let app = h.state();
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        app.drawing.view.canvas_rect,
    );
    let doc = &app.drawing.editor.doc;
    let map = app.paper_map(app.drawing.view.canvas_rect);
    let layouts = crate::sheet_notes::layout_sheet_annotations(
        &painter,
        doc,
        doc.sheet(sheet).unwrap(),
        &map,
    );
    match &layouts.iter().find(|l| l.id == id).expect("laid out").shape {
        crate::sheet_notes::SheetShape::Dimension(d) => (**d).clone(),
        _ => panic!("a dimension"),
    }
}

/// Its dimension line on screen.
fn dim_line(d: &crate::annotations::DimLayout) -> [Pos2; 2] {
    match &d.shape {
        crate::annotations::DimShape::Linear { d, .. } => *d,
        _ => panic!("a linear dimension"),
    }
}

/// A point on its dimension line beside its label.
fn beside_label(d: &crate::annotations::DimLayout) -> Pos2 {
    let line = dim_line(d);
    let clear = d.text_rect.expand(crate::annotations::TEXT_REACH);
    (0..=20)
        .map(|k| line[0] + (line[1] - line[0]) * (0.05 + 0.045 * k as f32))
        .find(|p| !clear.contains(*p))
        .expect("line beside the label")
}

fn spot_of(
    h: &Harness<'_, DriftApp>,
    p: &Plan,
    id: SheetAnnotationId,
) -> Option<drift_core::LabelSpot> {
    match h.state().drawing.editor.doc.sheet_annotation(p.sheet, id) {
        Some(SheetAnnotation::Dimension { spot, .. }) => *spot,
        _ => panic!("a sheet dimension"),
    }
}

/// A sheet dimension's value dragged off its line (#780): it stays where dropped with a
/// leader, its line where it was; its line drags the line, the label along; near its line
/// it goes back on.
#[test]
fn a_sheet_dimensions_label_is_dragged_off_its_line_and_back() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = add_dimension(&mut h, &p);
    let dim = sheet_dim_layout(&h, p.sheet, id);
    let y = dim_line(&dim)[0].y;
    let from = dim.text_rect.center();
    let to = from + egui::vec2(50.0, 70.0);
    drag(&mut h, from, to);
    let spot = spot_of(&h, &p, id).expect("off its line");
    assert!(spot.leader);
    let moved = sheet_dim_layout(&h, p.sheet, id);
    assert!((dim_line(&moved)[0].y - y).abs() < 0.5, "the line stayed");
    assert!(
        moved.text_rect.center().distance(to) < 3.0,
        "{:?} {to:?}",
        moved.text_rect
    );
    assert_eq!(moved.off_line, Some(true));
    save_png("drift_ui_sheet_label_off_line.png", &mut h);
    // One undo step.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert!(spot_of(&h, &p, id).is_none());
    h.key_press_modifiers(EguiModifiers::COMMAND | EguiModifiers::SHIFT, Key::Z);
    h.run();
    assert!(spot_of(&h, &p, id).is_some());
    // Its line moves the line, and the label with it.
    let dim = sheet_dim_layout(&h, p.sheet, id);
    let (on, label) = (beside_label(&dim), dim.text_rect.center());
    drag(&mut h, on, on + egui::vec2(0.0, -25.0));
    let after = sheet_dim_layout(&h, p.sheet, id);
    assert!(
        (dim_line(&after)[0].y - (y - 25.0)).abs() < 2.0,
        "the line moved"
    );
    assert!(
        (after.text_rect.center().y - (label.y - 25.0)).abs() < 2.0,
        "the label followed"
    );
    // Dropped close to its line, it goes back on.
    let near = egui::pos2(after.text_rect.center().x, dim_line(&after)[0].y + 3.0);
    drag(&mut h, after.text_rect.center(), near);
    assert!(spot_of(&h, &p, id).is_none());
}

/// A row of dimensions placed on a sheet stays picked once ended, and dragging one moves
/// them all, in one undo step (#782).
#[test]
fn a_row_placed_on_a_sheet_stays_picked_and_moves_together() {
    let Some((mut h, p)) = on_sheet() else { return };
    row_points(&mut h);
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    h.get_by_label("Chain").click();
    h.run();
    h.state_mut().drawing.editor.prefs.dim_overall = false;
    click_paper(&mut h, V(150.0, 150.0));
    click_paper(&mut h, V(190.0, 150.0));
    click_paper(&mut h, V(170.0, 135.0));
    click_paper(&mut h, V(220.0, 150.0));
    click_paper(&mut h, V(250.0, 150.0));
    h.key_press(Key::Escape);
    h.run();
    let row: Vec<SheetAnnotationId> = annotations(&h, p.sheet)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(row.len(), 3);
    let picked = h.state().picked_sheet_annotations();
    for id in &row {
        assert!(
            picked.contains(id),
            "{id:?} picked with its row: {picked:?}"
        );
    }
    // Still in the Dimension tool: drag the middle one by its line, up 20 px.
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    let before: Vec<f32> = row
        .iter()
        .map(|id| dim_line(&sheet_dim_layout(&h, p.sheet, *id))[0].y)
        .collect();
    let on = beside_label(&sheet_dim_layout(&h, p.sheet, row[1]));
    let undo_before = depth(&h);
    drag(&mut h, on, on + egui::vec2(0.0, -20.0));
    for (id, b) in row.iter().zip(&before) {
        let y = dim_line(&sheet_dim_layout(&h, p.sheet, *id))[0].y;
        assert!(
            (y - (b - 20.0)).abs() < 2.0,
            "{id:?} moved with the row: {b} -> {y}"
        );
    }
    assert_eq!(depth(&h), undo_before + 1, "one undo step");
}

/// The words the page of the sheet shown has on its annotation layer.
fn page_words(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    crate::sheet_notes::tests::texts(d)
        .into_iter()
        .map(|t| t.0)
        .collect()
}

#[test]
fn the_inspector_inserts_a_field_into_a_sheet_note() {
    let Some((mut h, p)) = on_sheet() else { return };
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
        s.fields.number = "A-101".into();
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, s);
        ed.commit("Number");
    }
    let id = add_note(&mut h, &p, V(120.0, 230.0));
    let text_now = |h: &Harness<'_, DriftApp>| match annotations(h, p.sheet)
        .into_iter()
        .find(|(a, _)| *a == id)
    {
        Some((_, SheetAnnotation::Note { text, .. })) => text,
        other => panic!("not a note: {other:?}"),
    };
    assert_eq!(page_words(&h), ["SEE A"]);
    let at = text_of(&h, p.sheet, id);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));
    // Insert field › The drawing number: its token goes into the note (at the end: the box
    // was never typed in), in one step, and the page reads the sheet's number there.
    let before = depth(&h);
    h.get_by_label("Insert field").click();
    h.run();
    save_png("drift_ui_sheet_note_field_menu.png", &mut h);
    h.get_by_label("The drawing number {number}").click();
    h.run();
    h.run();
    assert_eq!(text_now(&h), "SEE A{number}");
    assert_eq!(depth(&h), before + 1, "one step");
    assert_eq!(page_words(&h), ["SEE AA-101"]);
    save_png("drift_ui_sheet_note_field.png", &mut h);
    // The sheet renumbered: the note follows, itself unchanged.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut s = ed.doc.sheet(p.sheet).unwrap().clone();
        s.fields.number = "A-201".into();
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, s);
        ed.commit("Number");
    }
    h.run();
    h.run();
    assert_eq!(page_words(&h), ["SEE AA-201"]);
    assert_eq!(text_now(&h), "SEE A{number}");
    // Typed in place it is as written, token and all: the page leaves it to the typing,
    // and what is typed goes into the note's own text.
    let at = text_of(&h, p.sheet, id);
    double_click(&mut h, at);
    assert!(h.state().typing_sheet_note(), "typing on the sheet");
    h.run();
    assert_eq!(h.state().drawing.view.sheet_note_written, Some(id));
    assert!(page_words(&h).is_empty(), "{:?}", page_words(&h));
    save_png("drift_ui_sheet_note_field_typing.png", &mut h);
    h.key_press(Key::End);
    h.run();
    h.event(Event::Text("!".into()));
    h.run();
    assert_eq!(text_now(&h), "SEE A{number}!");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().typing_sheet_note());
    assert_eq!(h.state().drawing.view.sheet_note_written, None);
    assert_eq!(page_words(&h), ["SEE AA-201!"]);
    // Undo: the typing, the renumbering, then the field.
    let now = depth(&h);
    for _ in 0..3 {
        h.state_mut().undo();
    }
    h.run();
    h.run();
    assert_eq!(depth(&h), now - 3);
    assert_eq!(text_now(&h), "SEE A");
    assert_eq!(page_words(&h), ["SEE A"]);
}

/// The plan's sheet with a note of `words` at `at`, in the app.
fn add_worded_note(
    h: &mut Harness<'_, DriftApp>,
    p: &Plan,
    words: &str,
    at: DVec2,
) -> SheetAnnotationId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed
        .doc
        .add_sheet_annotation(p.sheet, SheetAnnotation::note(words, at))
        .unwrap();
    ed.commit("Note");
    h.run();
    h.run();
    id
}

fn note_words(h: &Harness<'_, DriftApp>, sheet: SheetId, id: SheetAnnotationId) -> String {
    match annotations(h, sheet).into_iter().find(|(a, _)| *a == id) {
        Some((_, SheetAnnotation::Note { text, .. })) => text,
        other => panic!("not a note: {other:?}"),
    }
}

/// Insert field › `row` in the Inspector.
fn insert_field(h: &mut Harness<'_, DriftApp>, row: &str) {
    h.get_by_label("Insert field").click();
    h.run();
    h.get_by_label(row).scroll_to_me();
    h.run();
    h.run();
    h.get_by_label(row).click();
    h.run();
    h.run();
}

/// The Inspector's box for the picked note's text.
fn note_box<'a>(h: &'a Harness<'_, DriftApp>) -> egui_kittest::Node<'a> {
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
}

#[test]
fn insert_field_writes_at_the_inspector_boxs_caret_and_over_its_selection() {
    let Some((mut h, p)) = on_sheet() else { return };
    // (A character of more than one byte before the caret.)
    let id = add_worded_note(&mut h, &p, "Ø5 SEE A", V(120.0, 230.0));
    let other = add_worded_note(&mut h, &p, "NORTH", V(120.0, 60.0));
    let at = text_of(&h, p.sheet, id);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, id)));
    // The caret put after "Ø5 " in the Inspector's box: the field goes there.
    note_box(&h).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Home);
    h.run();
    for _ in 0..3 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    let before = depth(&h);
    insert_field(&mut h, "The drawing number {number}");
    assert_eq!(note_words(&h, p.sheet, id), "Ø5 {number}SEE A");
    assert_eq!(depth(&h), before + 1, "one step");
    // The box has the keyboard again, its caret after the field: typing goes on from there.
    h.event(Event::Text(" ".into()));
    h.run();
    assert_eq!(note_words(&h, p.sheet, id), "Ø5 {number} SEE A");
    // "SEE" selected: the field is written over it.
    for _ in 0..3 {
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowRight);
        h.run();
    }
    insert_field(&mut h, "The latest revision (- with none) {rev}");
    assert_eq!(note_words(&h, p.sheet, id), "Ø5 {number} {rev} A");
    // Another note's box has its own caret: never typed in, the field goes at its end.
    let at = text_of(&h, p.sheet, other);
    click(&mut h, at);
    assert_eq!(h.state().picked_sheet_annotation(), Some((p.sheet, other)));
    insert_field(&mut h, "The sheet's own name {name}");
    assert_eq!(note_words(&h, p.sheet, other), "NORTH{name}");
    assert_eq!(note_words(&h, p.sheet, id), "Ø5 {number} {rev} A");
}

#[test]
fn insert_field_writes_at_the_caret_of_the_note_typed_on_the_sheet() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = add_worded_note(&mut h, &p, "SEE Ø ON SHEET", V(120.0, 230.0));
    let at = text_of(&h, p.sheet, id);
    double_click(&mut h, at);
    assert!(h.state().typing_sheet_note(), "typing on the sheet");
    h.run();
    // The caret put after "SEE Ø " on the sheet.
    h.key_press(Key::Home);
    h.run();
    for _ in 0..6 {
        h.key_press(Key::ArrowRight);
        h.run();
    }
    let caret = h
        .state()
        .drawing
        .note_edit
        .as_ref()
        .and_then(|e| e.cursor());
    assert_eq!(caret, Some((6, 6)));
    // Insert field in the Inspector: the field goes where that caret is, the typing on the
    // sheet is done, and the Inspector's box goes on from after the field.
    insert_field(&mut h, "The drawing number {number}");
    assert_eq!(note_words(&h, p.sheet, id), "SEE Ø {number}ON SHEET");
    assert!(!h.state().typing_sheet_note(), "the typing ended");
    assert_eq!(h.state().drawing.view.sheet_note_written, None);
    h.event(Event::Text(" ".into()));
    h.run();
    assert_eq!(note_words(&h, p.sheet, id), "SEE Ø {number} ON SHEET");
    // Typed at the note's end with a space after: the space is kept before the field,
    // though ending the typing trims the note.
    h.key_press(Key::Escape);
    h.run();
    let at = text_of(&h, p.sheet, id);
    double_click(&mut h, at);
    assert!(h.state().typing_sheet_note(), "typing on the sheet again");
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::End);
    h.run();
    h.event(Event::Text(" REV ".into()));
    h.run();
    assert_eq!(note_words(&h, p.sheet, id), "SEE Ø {number} ON SHEET REV ");
    insert_field(&mut h, "The latest revision (- with none) {rev}");
    assert_eq!(
        note_words(&h, p.sheet, id),
        "SEE Ø {number} ON SHEET REV {rev}"
    );
    assert!(!h.state().typing_sheet_note());
    // The page reads the fields.
    assert_eq!(page_words(&h), ["SEE Ø  ON SHEET REV -"]);
}

// ----- Copies of views -------------------------------------------------------------------------

/// The viewports of a sheet, as `(view, middle, id)`.
fn ports_on(
    h: &Harness<'_, DriftApp>,
    sheet: SheetId,
) -> Vec<(drift_core::ViewId, DVec2, Option<drift_core::PortId>)> {
    let doc = &h.state().drawing.editor.doc;
    let s = doc.sheet(sheet).expect("the sheet");
    s.viewports.iter().map(|p| (p.view, p.at, p.id)).collect()
}

/// The dimensions of a sheet, as `(viewport, label)`.
fn dimensions_on(
    h: &Harness<'_, DriftApp>,
    sheet: SheetId,
) -> Vec<(drift_core::PortId, Option<DVec2>)> {
    annotations(h, sheet)
        .into_iter()
        .filter_map(|(_, a)| match a {
            SheetAnnotation::Dimension { port, label, .. } => Some((port, label)),
            SheetAnnotation::Note { .. }
            | SheetAnnotation::Line { .. }
            | SheetAnnotation::Region { .. }
            | SheetAnnotation::Symbol { .. }
            | SheetAnnotation::Table(_)
            | SheetAnnotation::Cloud(_) => None,
        })
        .collect()
}

/// Pick the plan's view alone, by a click inside its frame clear of the line.
fn pick_view(h: &mut Harness<'_, DriftApp>, p: &Plan) {
    let at = on_paper(h, view_at(h, p) + V(30.0, 10.0));
    click(h, at);
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert!(h.state().picked_sheet_annotations().is_empty());
}

#[test]
fn a_view_pasted_in_place_on_another_sheet_lands_at_the_same_spot_with_its_dimensions() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    // A note of the sheet's own: it isn't the view's, so it stays behind.
    add_note(&mut h, &p, V(60.0, 40.0));
    let label = dimensions_on(&h, p.sheet)[0].1.expect("placed");
    pick_view(&mut h, &p);
    let before = depth(&h);
    h.event(Event::Copy);
    h.run();
    assert_eq!(depth(&h), before, "copying changes nothing");
    let (copies, text) = h
        .state()
        .drawing
        .view
        .sheet_clipboard
        .clone()
        .expect("held");
    assert_eq!((copies.views(), copies.annotations()), (1, 1));
    // Ctrl+Shift+V on the other sheet.
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    h.event(Event::ModifiersChanged(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    ));
    h.event(Event::Paste(text));
    h.run();
    h.event(Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none(), "put at once");
    assert_eq!(depth(&h), before + 1);
    let ports = ports_on(&h, p.other);
    assert_eq!(ports.len(), 1);
    let (view, at, id) = ports[0];
    assert_eq!((view, at), (p.view, V(200.0, 150.0)));
    let id = id.expect("its dimension is tied to it");
    assert_ne!(id, p.port, "an id of its own");
    assert_eq!(dimensions_on(&h, p.other), vec![(id, Some(label))]);
    assert_eq!(annotations(&h, p.other).len(), 1, "the sheet's note stayed");
    // It is picked there, with its dimension.
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(h.state().drawing.view.sheet_view, 0);
    assert_eq!(h.state().picked_sheet_annotations().len(), 1);
    // The first sheet is as it was.
    assert_eq!(
        ports_on(&h, p.sheet),
        vec![(p.view, V(200.0, 150.0), Some(p.port))]
    );
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    // One step takes the view and its dimension away again.
    h.state_mut().undo();
    h.run();
    assert!(ports_on(&h, p.other).is_empty());
    assert!(annotations(&h, p.other).is_empty());
}

#[test]
fn a_cut_view_goes_with_its_dimensions_and_pastes_onto_another_sheet() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    pick_view(&mut h, &p);
    let before = depth(&h);
    h.event(Event::Cut);
    h.run();
    assert_eq!(depth(&h), before + 1);
    assert!(ports_on(&h, p.sheet).is_empty());
    assert!(annotations(&h, p.sheet).is_empty());
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::Paper);
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut().paste_on_sheet(&ctx, None, true);
    h.run();
    assert_eq!(depth(&h), before + 2);
    let ports = ports_on(&h, p.other);
    assert_eq!((ports.len(), ports[0].1), (1, V(200.0, 150.0)));
    assert_eq!(dimensions_on(&h, p.other).len(), 1);
    assert_eq!(dimensions_on(&h, p.other)[0].0, ports[0].2.unwrap());
}

#[test]
fn shift_d_duplicates_a_placed_view() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    let label = dimensions_on(&h, p.sheet)[0].1;
    pick_view(&mut h, &p);
    let before = depth(&h);
    // Shift+D holds the copy; the sheet has nothing new until the click. Esc lets it go.
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::D);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    assert_eq!(ports_on(&h, p.sheet).len(), 1);
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_none());
    assert_eq!((depth(&h), ports_on(&h, p.sheet).len()), (before, 1));
    // Again, and a click 60 mm right and 40 mm up puts it there.
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::D);
    h.run();
    let to = on_paper(&h, view_at(&h, &p) + V(90.0, 50.0));
    click(&mut h, to);
    assert!(h.state().drawing.view.sheet_grab.is_none());
    assert_eq!(depth(&h), before + 1);
    let ports = ports_on(&h, p.sheet);
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0], (p.view, V(200.0, 150.0), Some(p.port)));
    let (view, at, id) = ports[1];
    assert_eq!(view, p.view, "the same view placed again, not a new one");
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);
    assert!(at.distance(V(260.0, 190.0)) < 1.0, "{at}");
    // The dimension on it came too, on the copy, where it was beside its view.
    let id = id.expect("tied");
    let mut dims = dimensions_on(&h, p.sheet);
    dims.sort_by_key(|(port, _)| *port != p.port);
    assert_eq!(dims, vec![(p.port, label), (id, label)]);
    // The copy is what is picked.
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(h.state().drawing.view.sheet_view, 1);
    h.state_mut().undo();
    h.run();
    assert_eq!(ports_on(&h, p.sheet).len(), 1);
    assert_eq!(dimensions_on(&h, p.sheet).len(), 1);
}

#[test]
fn moving_a_view_to_another_sheet_takes_its_sheet_dimensions() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    let free = add_note(&mut h, &p, V(60.0, 40.0));
    let label = dimensions_on(&h, p.sheet)[0].1;
    let before = depth(&h);
    h.state_mut().move_view_to_sheet(p.sheet, 0, p.other);
    h.run();
    assert_eq!(depth(&h), before + 1);
    assert_eq!(h.state().current_sheet(), Some(p.other));
    // The old sheet keeps only its own note.
    assert!(ports_on(&h, p.sheet).is_empty());
    let left: Vec<_> = annotations(&h, p.sheet).into_iter().map(|a| a.0).collect();
    assert_eq!(left, vec![free]);
    // The new one has the view where it was, and its dimension as it was.
    let ports = ports_on(&h, p.other);
    assert_eq!(ports.len(), 1);
    assert_eq!((ports[0].0, ports[0].1), (p.view, V(200.0, 150.0)));
    let id = ports[0].2.expect("tied");
    assert_eq!(dimensions_on(&h, p.other), vec![(id, label)]);
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    // One step back: all of it where it was.
    h.state_mut().undo();
    h.run();
    assert_eq!(
        ports_on(&h, p.sheet),
        vec![(p.view, V(200.0, 150.0), Some(p.port))]
    );
    assert_eq!(dimensions_on(&h, p.sheet), vec![(p.port, label)]);
    assert_eq!(annotations(&h, p.sheet).len(), 2);
    assert!(ports_on(&h, p.other).is_empty());
    assert!(annotations(&h, p.other).is_empty());
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

/// Copy what is picked on the sheet shown; what the system clipboard got.
fn copy(h: &mut Harness<'_, DriftApp>) -> String {
    h.event(Event::Copy);
    h.run();
    let held = h.state().drawing.view.sheet_clipboard.clone();
    held.expect("held").1
}

#[test]
fn views_pasted_onto_a_smaller_sheet_are_slid_inside_its_border() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    let label = dimensions_on(&h, p.sheet)[0].1;
    // The other sheet is A4: the view's frame (x 100 to 300 on the paper) runs off it.
    let ed = &mut h.state_mut().drawing.editor;
    let mut small = ed.doc.sheet(p.other).expect("the sheet").clone();
    small.paper = drift_core::PaperSize::A4;
    let area = drift_draft::sheet::drawing_area(&small);
    assert!(area.max.x < 300.0 && area.max.y >= 200.0, "{area:?}");
    ed.doc.begin();
    ed.doc.set_sheet(p.other, small);
    ed.commit("Paper");
    h.run();
    pick_view(&mut h, &p);
    copy(&mut h);
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    // In place: as near where it was as the border lets it be, its dimension still beside it.
    let ctx = h.ctx.clone();
    h.state_mut().paste_on_sheet(&ctx, None, true);
    h.run();
    let inside = V(area.max.x - 100.0, 150.0);
    let ports = ports_on(&h, p.other);
    assert_eq!(ports.len(), 1);
    assert!(ports[0].1.distance(inside) < 1e-9, "{}", ports[0].1);
    assert_eq!(
        dimensions_on(&h, p.other),
        vec![(ports[0].2.expect("tied"), label)]
    );
    // By the pointer, put down far to the right: held at the border the same.
    h.state_mut().paste_on_sheet(&ctx, None, false);
    h.run();
    assert!(h.state().drawing.view.sheet_grab.is_some());
    let to = on_paper(&h, V(area.max.x - 5.0, 150.0));
    click(&mut h, to);
    assert!(h.state().drawing.view.sheet_grab.is_none());
    let ports = ports_on(&h, p.other);
    assert_eq!(ports.len(), 2);
    assert!((ports[1].1.x - inside.x).abs() < 1e-6, "{}", ports[1].1);
    let frame = (ports[1].1 - V(100.0, 50.0), ports[1].1 + V(100.0, 50.0));
    assert!(frame.0.cmpge(area.min).all() && frame.1.cmple(area.max + 1e-6).all());
}

#[test]
fn a_view_pasted_in_place_on_its_own_sheet_is_a_second_placement_that_redo_restores() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    let label = dimensions_on(&h, p.sheet)[0].1;
    pick_view(&mut h, &p);
    copy(&mut h);
    let before = depth(&h);
    let ctx = h.ctx.clone();
    h.state_mut().paste_on_sheet(&ctx, None, true);
    h.run();
    assert_eq!(depth(&h), before + 1);
    let ports = ports_on(&h, p.sheet);
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0], (p.view, V(200.0, 150.0), Some(p.port)));
    let id = ports[1].2.expect("tied");
    assert_ne!(id, p.port);
    assert_eq!((ports[1].0, ports[1].1), (p.view, V(200.0, 150.0)));
    let mut dims = dimensions_on(&h, p.sheet);
    dims.sort_by_key(|(port, _)| *port != p.port);
    assert_eq!(dims, vec![(p.port, label), (id, label)]);
    // The copy is what is picked, so Delete takes it and not the one under it.
    assert_eq!(h.state().drawing.view.sheet_view, 1);
    let placed = (ports, dims);
    h.state_mut().undo();
    h.run();
    assert_eq!(ports_on(&h, p.sheet).len(), 1);
    assert_eq!(dimensions_on(&h, p.sheet), vec![(p.port, label)]);
    h.state_mut().redo();
    h.run();
    let mut dims = dimensions_on(&h, p.sheet);
    dims.sort_by_key(|(port, _)| *port != p.port);
    assert_eq!((ports_on(&h, p.sheet), dims), placed, "the same id again");
}

#[test]
fn a_view_deleted_after_it_was_copied_is_not_pasted_and_the_status_says_why() {
    let Some((mut h, p)) = on_sheet() else { return };
    add_dimension(&mut h, &p);
    pick_view(&mut h, &p);
    copy(&mut h);
    h.state_mut().delete_view(p.view);
    h.state_mut().show_sheet(Some(p.other));
    h.run();
    h.run();
    let before = depth(&h);
    let ctx = h.ctx.clone();
    for in_place in [false, true] {
        h.state_mut().status = None;
        h.state_mut().paste_on_sheet(&ctx, None, in_place);
        h.run();
        assert!(h.state().drawing.view.sheet_grab.is_none());
        let said = status(&h);
        assert!(said.contains("no longer in the drawing"), "{said}");
        assert!(!said.contains("doesn't show"), "{said}");
    }
    assert_eq!(depth(&h), before);
    assert!(ports_on(&h, p.other).is_empty());
    assert!(annotations(&h, p.other).is_empty());
}

#[test]
fn what_a_sheets_copy_leaves_on_the_clipboard_is_not_pasted_into_the_model_as_text() {
    let Some((mut h, p)) = on_sheet() else { return };
    // A view with nothing on it, then a dimension: neither has words of its own.
    pick_view(&mut h, &p);
    let view = copy(&mut h);
    let dim = add_dimension(&mut h, &p);
    let at = text_of(&h, p.sheet, dim);
    click(&mut h, at);
    let dimension = copy(&mut h);
    assert_ne!(view, dimension);
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    let before = depth(&h);
    for text in [view, dimension] {
        h.state_mut().status = None;
        h.event(Event::Paste(text));
        h.run();
        assert_eq!(h.state().drawing.editor.doc.texts().count(), 0);
        assert!(status(&h).contains("Copied from a sheet"), "{}", status(&h));
    }
    assert_eq!(depth(&h), before);
    // Any other words still paste as text.
    h.event(Event::Paste("Drift sheet views are fine".into()));
    h.run();
    assert_eq!(h.state().drawing.editor.doc.texts().count(), 1);
}

#[test]
fn a_view_picked_alone_on_a_sheet_enables_copy_cut_and_duplicate_and_nothing_else() {
    use crate::commands::{When, registry};
    let Some((mut h, p)) = on_sheet() else { return };
    let dim = add_dimension(&mut h, &p);
    let when = |id: &str| {
        let spec = registry().iter().find(|s| s.id == id);
        spec.unwrap_or_else(|| panic!("{id}")).when
    };
    let takes_views = ["edit.cut", "edit.copy", "edit.duplicate"];
    // (Delete there would delete the view from the model, where the Delete key takes it off
    // the sheet; the others have nothing to do with a view.)
    let not_views = [
        "edit.delete",
        "modify.move",
        "view.zoom_selection",
        "layers.make_picked_current",
    ];
    click_paper(&mut h, V(60.0, 40.0));
    for id in takes_views.iter().chain(&not_views) {
        assert!(!when(id).holds(h.state_mut()), "{id} with nothing picked");
    }
    pick_view(&mut h, &p);
    for id in takes_views {
        assert!(when(id).holds(h.state_mut()), "{id} with a view picked");
    }
    for id in not_views {
        assert!(!when(id).holds(h.state_mut()), "{id} with a view picked");
    }
    // With a dimension picked they all run, as before.
    let at = text_of(&h, p.sheet, dim);
    click(&mut h, at);
    for id in takes_views.iter().chain(&not_views) {
        assert!(
            when(id).holds(h.state_mut()),
            "{id} with a dimension picked"
        );
    }
    // In the model, Copy and Cut go by what is picked there.
    h.state_mut().show_sheet(None);
    h.run();
    assert!(!When::Copyable.holds(h.state_mut()));
    h.state_mut().drawing.editor.selection = [p.line].into_iter().collect();
    assert!(When::Copyable.holds(h.state_mut()));
}
