//! A view on a sheet, entered: a double-click on it shows the model canvas in its frame, to
//! draw and edit the model there; Esc, a double-click outside or Finish goes back.

use super::sheet_annotations::{
    V, click, depth, double_click, drag, on_paper, on_sheet, text_of, view_switches,
};
use super::*;
use crate::app::sheet_editor::SheetPick;
use crate::sheet_notes::tests::Plan;
use drift_core::PlacedView;

/// A point of the plan's view clear of its line, on the paper.
const INSIDE: DVec2 = DVec2::new(200.0, 175.0);
/// A point of the paper outside the view's frame.
const OUTSIDE: DVec2 = DVec2::new(30.0, 250.0);

/// The plan's view as it is placed on its sheet.
fn placed_view(h: &Harness<'_, DriftApp>, p: &Plan) -> PlacedView {
    placed(h, p.sheet).remove(0)
}

/// The paper point shown at a screen position.
fn paper_at(h: &Harness<'_, DriftApp>, at: Pos2) -> DVec2 {
    let view = &h.state().drawing.view;
    let d = at - view.canvas_rect.center();
    view.preview.center + DVec2::new(f64::from(d.x), -f64::from(d.y)) / f64::from(view.preview.zoom)
}

/// Enter the plan's view by a double-click in it.
fn enter(h: &mut Harness<'_, DriftApp>, p: &Plan) {
    let at = on_paper(h, INSIDE);
    double_click(h, at);
    h.run();
    let entered = h.state().drawing.view.entered_view.as_ref();
    assert_eq!(
        entered.map(|e| (e.sheet, e.index, e.view)),
        Some((p.sheet, 0, p.view)),
        "the plan's view is entered"
    );
    assert!(!h.state().drawing.view.sheet_preview);
}

/// Two quick clicks at one place, a moment after any click before.
fn pair(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    double_click(h, at);
}

/// The model shows in the frame where the view shows it on the paper.
fn assert_model_on_the_paper(h: &Harness<'_, DriftApp>, p: &Plan, what: &str) {
    let view = placed_view(h, p);
    for world in [V(0.0, 0.0), V(1000.0, 0.0)] {
        let (canvas, paper) = (screen(h, world), on_paper(h, view.to_paper(world)));
        assert!(
            (canvas - paper).length() < 0.01,
            "{what}: {world:?} at {canvas:?}, on the paper at {paper:?}"
        );
    }
}

fn revision(h: &Harness<'_, DriftApp>) -> u64 {
    h.state().drawing.editor.doc.revision()
}

fn in_view(h: &Harness<'_, DriftApp>) -> bool {
    h.state().in_view()
}

fn esc(h: &mut Harness<'_, DriftApp>) {
    h.key_press(Key::Escape);
    h.run();
}

#[test]
fn double_click_enters_a_view_and_a_line_drawn_there_is_in_the_model() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let (steps, rev) = (depth(&h), revision(&h));
    enter(&mut h, &p);
    assert_eq!((depth(&h), revision(&h)), (steps, rev), "no undo step");
    assert_model_on_the_paper(&h, &p, "entered");

    // A line drawn in the frame, placed freely, is the model's: where the view shows it.
    h.state_mut().grid_snap = false;
    h.key_press(Key::L);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Line);
    let before = lines(&h);
    let ends = [V(160.0, 170.0), V(231.0, 187.0)].map(|paper| on_paper(&h, paper));
    for at in ends {
        click(&mut h, at);
    }
    esc(&mut h);
    assert_eq!(lines(&h), before + 1, "one more line");
    assert_eq!(depth(&h), steps + 1, "in one undo step");
    let view = placed_view(&h, &p);
    let doc = &h.state().drawing.editor.doc;
    let drawn = doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { a, b } if id != p.line => {
                Some([doc.point(a).unwrap(), doc.point(b).unwrap()])
            }
            _ => None,
        })
        .next()
        .expect("the line drawn");
    for (end, at) in drawn.iter().zip(ends) {
        let want = view.to_world(paper_at(&h, at));
        assert!((*end - want).length() < 1e-3, "{end:?}, wanted {want:?}");
    }
    assert!(in_view(&h), "still in the view");
}

#[test]
fn esc_gives_up_what_is_in_hand_then_leaves_and_the_sheet_is_as_it_was() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The sheet as it is left: looked at closer and off to one side, its view picked.
    {
        let view = &mut h.state_mut().drawing.view;
        view.preview.zoom *= 1.25;
        view.preview.center += DVec2::new(12.0, -7.0);
    }
    h.run();
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    let sheet = |h: &Harness<'_, DriftApp>| {
        let app = h.state();
        let s = app.drawing.editor.doc.sheet(p.sheet).unwrap();
        (
            app.drawing.view.sheet_pick,
            app.drawing.view.sheet_view,
            app.picked_views(s),
            app.drawing.picked_view,
        )
    };
    let was = sheet(&h);
    assert_eq!(was.0, SheetPick::View, "the view is picked");
    let preview = h.state().drawing.view.preview;
    let camera = h.state().drawing.view.camera;
    let (steps, rev) = (depth(&h), revision(&h));
    enter(&mut h, &p);

    // A picked line: Esc lets go of it.
    // (Not at its middle, which picks the midpoint.)
    let on_line = on_paper(&h, V(180.0, 150.0));
    click(&mut h, on_line);
    assert_eq!(h.state().drawing.editor.selection.len(), 1);
    esc(&mut h);
    assert!(h.state().drawing.editor.selection.is_empty());
    assert!(in_view(&h), "Esc with a line picked stays");
    // A tool in hand: Esc puts it down.
    h.key_press(Key::L);
    h.run();
    esc(&mut h);
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!(in_view(&h), "Esc with a tool in hand stays");
    // A line half drawn: Esc gives it up.
    h.key_press(Key::L);
    h.run();
    let from = on_paper(&h, V(160.0, 170.0));
    click(&mut h, from);
    assert!(h.state().tool.is_busy());
    esc(&mut h);
    assert!(!h.state().tool.is_busy());
    assert!(in_view(&h), "Esc with a line half drawn stays");
    esc(&mut h);
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!(in_view(&h));
    // With the button held down in the frame, Esc stays.
    let held = on_paper(&h, V(170.0, 180.0));
    h.hover_at(held);
    h.run();
    button(&h, held, true);
    h.run();
    esc(&mut h);
    esc(&mut h);
    assert!(in_view(&h), "Esc with the button down stays");
    button(&h, held, false);
    h.run();
    assert!(in_view(&h));

    // With nothing in hand, Esc leaves: the sheet as it was.
    esc(&mut h);
    h.run();
    let app = h.state();
    assert!(!app.in_view(), "Esc with nothing in hand leaves");
    assert!(app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert_eq!(app.tool.kind(), ToolKind::Select);
    assert!(!app.drawing.editor.doc.in_transaction());
    assert_eq!(sheet(&h), was, "what was picked on the sheet");
    let now = app.drawing.view.preview;
    assert_eq!(now.zoom, preview.zoom);
    assert!((now.center - preview.center).length() < 1e-6, "{now:?}");
    let model = app.drawing.view.camera;
    assert_eq!(model.scale, camera.scale);
    assert!((model.center - camera.center).length() < 1e-6, "{model:?}");
    assert_eq!((depth(&h), revision(&h)), (steps, rev), "no undo step");

    // One more Esc leaves the sheet shown.
    esc(&mut h);
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(p.sheet));
}

#[test]
fn outside_the_frame_one_click_does_nothing_two_leave_and_finish_leaves() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    enter(&mut h, &p);
    h.state_mut().grid_snap = false;
    let before = h.state().drawing.editor.doc.len();
    let outside = on_paper(&h, OUTSIDE);

    // With the Line tool, a click on the dimmed page starts nothing.
    h.key_press(Key::L);
    h.run();
    click(&mut h, outside);
    assert!(in_view(&h));
    assert!(!h.state().tool.is_busy(), "no line started outside");
    assert_eq!(h.state().drawing.editor.doc.len(), before);

    // A drag begun in the frame and let go of outside it still ends.
    esc(&mut h);
    let from = on_paper(&h, V(160.0, 180.0));
    drag(&mut h, from, outside);
    assert!(in_view(&h));
    assert!(!h.state().tool.is_busy(), "the drag ended");
    assert!(!h.state().drawing.editor.doc.in_transaction());

    // A click in the frame and a quick one just outside it are not a double-click outside.
    let frame = h
        .state()
        .view_rect(h.state().drawing.view.canvas_rect, &placed_view(&h, &p));
    let edge = egui::pos2(frame.left(), frame.center().y);
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    for _ in 0..4 {
        h.step();
    }
    for at in [edge + egui::vec2(2.0, 0.0), edge - egui::vec2(2.0, 0.0)] {
        h.hover_at(at);
        h.step();
        button(&h, at, true);
        h.step();
        button(&h, at, false);
        h.step();
    }
    h.run();
    assert!(in_view(&h), "one click each side of the frame's edge");

    // With a line half drawn, a double-click outside does not leave.
    h.key_press(Key::L);
    h.run();
    let start = on_paper(&h, V(160.0, 170.0));
    click(&mut h, start);
    assert!(h.state().tool.is_busy());
    pair(&mut h, outside);
    assert!(in_view(&h), "not with a line half drawn");
    esc(&mut h);
    esc(&mut h);
    assert!(in_view(&h));
    assert_eq!(h.state().tool.kind(), ToolKind::Select);

    // With nothing in hand it leaves, and the view is picked as before.
    pair(&mut h, outside);
    h.run();
    assert!(!in_view(&h), "a double-click outside leaves");
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(h.state().drawing.picked_view, Some(p.view));
    assert_eq!(h.state().drawing.editor.doc.len(), before, "nothing drawn");

    // Finish, at the top of the canvas, leaves; a second quick click there enters nothing.
    enter(&mut h, &p);
    let canvas = h.state().drawing.view.canvas_rect;
    let finish = h.get_by_label("Finish").rect();
    assert!(canvas.contains_rect(finish), "{finish:?} in {canvas:?}");
    let at = finish.center();
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    button(&h, at, true);
    h.step();
    button(&h, at, false);
    h.step();
    assert!(!in_view(&h), "Finish leaves");
    assert!(h.state().drawing.view.sheet_preview);
    button(&h, at, true);
    h.step();
    button(&h, at, false);
    h.step();
    h.run();
    let app = h.state();
    assert!(!app.in_view(), "the second click does not enter again");
    assert!(app.drawing.view.sheet_preview);
    assert!(app.drawing.dimension_edit.is_none() && app.drawing.note_edit.is_none());
    assert!(app.drawing.view.field_edit.is_none());
}

/// The plan with the model's own dimension and note, shown on its sheet.
fn annotated() -> Option<(
    Harness<'static, DriftApp>,
    Plan,
    drift_core::ConstraintId,
    drift_core::AnnotationId,
)> {
    let (mut h, mut p) = on_sheet()?;
    let (dim, note) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    Some((h, p, dim, note))
}

/// A painter to lay text out with.
fn painter(h: &Harness<'_, DriftApp>) -> egui::Painter {
    egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        h.state().drawing.view.canvas_rect,
    )
}

#[test]
fn a_double_click_on_a_dimension_a_note_or_a_field_does_not_enter() {
    // A driving dimension of the model's, seen through the view: its value opens.
    let Some((mut h, _, dim, _)) = annotated() else {
        return;
    };
    let at = on_paper(&h, V(165.0, 140.0));
    double_click(&mut h, at);
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim)
    );
    assert!(!in_view(&h), "a dimension's value, not the view");

    // A note of the model's, seen through the view: nothing opens, and the view is not
    // entered by a double-click meant for the note.
    let Some((mut h, p, _, _)) = annotated() else {
        return;
    };
    let at = {
        let app = h.state();
        let rect = app.drawing.view.canvas_rect;
        let (doc, map) = (&app.drawing.editor.doc, app.paper_map(rect));
        let view = placed_view(&h, &p);
        let shown = app.drawing.editor.view_shows(view.id);
        let from = on_paper(&h, view.to_paper(V(300.0, 250.0)));
        let painter = painter(&h);
        (0..40)
            .flat_map(|x| (0..20).map(move |y| from + egui::vec2(x as f32 * 2.0, y as f32 * 2.0)))
            .find(|at| {
                matches!(
                    crate::sheet_notes::model_annotation_at(
                        &painter, doc, &map, &view, &shown, *at
                    ),
                    Some(drift_core::AnnotationRef::Annotation(_))
                )
            })
            .expect("the model's note in the view")
    };
    double_click(&mut h, at);
    let app = h.state();
    assert!(!app.in_view(), "a model note, not the view");
    assert!(app.drawing.note_edit.is_none() && app.drawing.dimension_edit.is_none());

    // A note of the sheet's own: its text is typed.
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let note = p.note();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    let at = text_of(&h, p.sheet, note);
    double_click(&mut h, at);
    assert!(
        matches!(
            h.state().drawing.note_edit.as_ref().map(|e| e.target),
            Some(crate::app::note_ui::NoteTarget::Sheet(..))
        ),
        "typing the sheet note"
    );
    assert!(!in_view(&h), "a sheet note, not the view");

    // A field of the title block: it is typed.
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(p.sheet).unwrap().clone();
        sheet.title_block = drift_core::Sheet::new("A").title_block;
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, sheet);
        ed.commit("Title block");
    }
    h.run();
    h.run();
    let at = {
        let app = h.state();
        let doc = &app.drawing.editor.doc;
        let sheet = doc.sheet(p.sheet).unwrap();
        let views = doc.placed_views(sheet);
        let frame = views[0].frame.bounds();
        let spot = drift_draft::sheet::field_spots(sheet, doc.project(), &views, false, None)
            .into_iter()
            .map(|s| (s.area.min + s.area.max) * 0.5)
            .find(|c| {
                !(c.x > frame.min.x && c.x < frame.max.x && c.y > frame.min.y && c.y < frame.max.y)
            })
            .expect("a field clear of the view");
        on_paper(&h, spot)
    };
    double_click(&mut h, at);
    assert!(
        h.state().drawing.view.field_edit.is_some(),
        "typing the field"
    );
    assert!(!in_view(&h), "a field, not the view");
}

/// The model point shown at a screen position by the canvas's own camera.
fn world_at(h: &Harness<'_, DriftApp>, at: Pos2) -> DVec2 {
    let view = &h.state().drawing.view;
    ScreenMap {
        rect: view.canvas_rect,
        camera: view.camera,
    }
    .to_world(at)
}

#[test]
fn the_wheel_zooms_the_paper_and_the_model_stays_in_the_frame() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The model as it is looked at: somewhere of its own, not fitted.
    h.state_mut().show_sheet(None);
    h.run();
    {
        let view = &mut h.state_mut().drawing.view;
        view.fit_target = None;
        view.camera.center = DVec2::new(400.0, 100.0);
        view.camera.scale = 0.5;
    }
    h.run();
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    let spot = h.state().drawing.view.canvas_rect.center() + egui::vec2(50.0, 30.0);
    let (scale, shown) = (h.state().drawing.view.camera.scale, world_at(&h, spot));

    enter(&mut h, &p);
    let at = on_paper(&h, INSIDE);
    h.hover_at(at);
    h.run();
    // A wheel notch zooms the paper; the model is where the view shows it in every frame of
    // it, with no frame for the camera to catch up in.
    let before = h.state().drawing.view.preview;
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    });
    for _ in 0..4 {
        h.step();
        assert_model_on_the_paper(&h, &p, "zooming");
    }
    let zoomed = h.state().drawing.view.preview;
    assert!(zoomed.zoom > before.zoom * 1.01, "the paper is zoomed");
    h.run();
    // A middle drag pans the paper.
    let middle = |h: &Harness<'_, DriftApp>, pos, pressed| {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Middle,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
    };
    middle(&h, at, true);
    h.step();
    for k in 1..=3 {
        h.hover_at(at + egui::vec2(12.0 * k as f32, 7.0 * k as f32));
        h.step();
        assert_model_on_the_paper(&h, &p, "panning");
    }
    middle(&h, at + egui::vec2(36.0, 21.0), false);
    h.run();
    let panned = h.state().drawing.view.preview;
    assert!((panned.center - zoomed.center).length() > 1.0, "panned");
    assert_eq!(panned.zoom, zoomed.zoom);
    assert!(in_view(&h));

    // Zoom to Fit shows the view's frame.
    h.state_mut().drawing.view.preview.zoom = 20.0;
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ZoomToFit);
    h.run();
    let canvas = h.state().drawing.view.canvas_rect;
    let frame = h.state().view_rect(canvas, &placed_view(&h, &p));
    assert!(canvas.contains_rect(frame), "{frame:?} in {canvas:?}");
    assert!(frame.width() > canvas.width() * 0.5, "{frame:?}");
    assert_model_on_the_paper(&h, &p, "fitted");

    // A dock hidden while inside: the model's own camera followed the canvas, so the model
    // is where it was on the screen, at the scale it had.
    h.state_mut().dock_view.hide_all = true;
    h.run();
    h.run();
    assert_ne!(
        h.state().drawing.view.canvas_rect,
        canvas,
        "the canvas changed"
    );
    assert_model_on_the_paper(&h, &p, "the canvas changed");
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert_eq!(app.drawing.view.camera.scale, scale);
    let now = world_at(&h, spot);
    assert!((now - shown).length() < 1e-6, "{shown:?} -> {now:?}");
}

#[test]
fn two_double_clicks_on_one_spot_enter_then_open_the_value() {
    let Some((mut h, p, dim, _)) = annotated() else {
        return;
    };
    // The view leaves the model's dimensions out: a double-click where one is enters.
    view_switches(&mut h, &p, false);
    // Where its label is once inside: laid out as the model canvas lays it out.
    let at = {
        let app = h.state();
        let rect = app.drawing.view.canvas_rect;
        let map = crate::sheet_notes::port_map(&app.paper_map(rect), &placed_view(&h, &p));
        app.layout_dimensions(&painter(&h), &map)
            .into_iter()
            .find(|d| d.id == Some(dim))
            .expect("the dimension")
            .text_pos
    };
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    let pair = |h: &mut Harness<'_, DriftApp>| {
        for _ in 0..2 {
            button(h, at, true);
            h.step();
            button(h, at, false);
            h.step();
        }
    };
    pair(&mut h);
    assert!(in_view(&h), "the first pair enters");
    assert!(h.state().drawing.dimension_edit.is_none());
    h.step();
    h.step();
    pair(&mut h);
    h.run();
    assert!(in_view(&h));
    assert_eq!(
        h.state().drawing.dimension_edit.as_ref().map(|e| e.id),
        Some(dim),
        "the second pair opens the value"
    );
}

#[test]
fn the_keys_the_inspector_and_paste_are_the_models_in_a_view() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The paper off to one side, so the middle of the canvas is outside the view's frame.
    h.state_mut().drawing.view.preview.center += DVec2::new(130.0, 0.0);
    h.run();
    enter(&mut h, &p);
    h.state_mut().grid_snap = false;

    // The model's tool keys, and its Inspector for what is picked.
    h.key_press(Key::L);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Line);
    esc(&mut h);
    let on_line = on_paper(&h, V(180.0, 150.0));
    click(&mut h, on_line);
    assert_eq!(h.state().drawing.editor.selection.len(), 1);
    h.run();
    assert!(
        h.query_all_by_label("Length").next().is_some(),
        "the line's Inspector"
    );
    assert!(
        h.query_by_label("Sheet setup…").is_none() && h.query_by_label("Back to model").is_none(),
        "not the sheet's Inspector or rail"
    );

    // Copied, and pasted by the keyboard with the pointer off the canvas: it lands in the
    // middle of the view, not of the canvas.
    h.event(Event::Copy);
    h.run();
    let text = h.state().drawing.editor.copy_selection().expect("copied");
    let off = h.state().drawing.view.canvas_rect.right_center() + egui::vec2(120.0, 0.0);
    h.hover_at(off);
    h.run();
    assert!(h.state().drawing.view.pointer.is_none(), "off the canvas");
    let before = lines(&h);
    h.event(Event::Paste(text));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(lines(&h), before + 1, "pasted");
    let view = placed_view(&h, &p);
    let frame = view.frame.bounds();
    let (min, max) = (view.to_world(frame.min), view.to_world(frame.max));
    let doc = &h.state().drawing.editor.doc;
    let pasted = doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Line { a, b } if id != p.line => {
                Some([doc.point(a).unwrap(), doc.point(b).unwrap()])
            }
            _ => None,
        })
        .next()
        .expect("the pasted line");
    for end in pasted {
        assert!(
            end.x >= min.x && end.x <= max.x && end.y >= min.y && end.y <= max.y,
            "{end:?} in the view ({min:?} to {max:?})"
        );
    }
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(lines(&h), before, "undone");
    esc(&mut h);
    assert!(in_view(&h));

    // Delete removes the picked line, not the view; Ctrl+Z brings it back.
    click(&mut h, on_line);
    assert_eq!(h.state().drawing.editor.selection.len(), 1);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(lines(&h), before - 1, "the line is deleted");
    assert_eq!(placed(&h, p.sheet).len(), 1, "the view is still there");
    assert!(in_view(&h));
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(lines(&h), before);
    assert!(in_view(&h), "still in the view after an undo");

    // A message shows over the dimmed page, where the frame does not reach.
    h.state_mut().status = None;
    h.run();
    let canvas = h.state().drawing.view.canvas_rect;
    let frame = h.state().view_rect(canvas, &placed_view(&h, &p));
    h.state_mut().status_next = Some("A message while in the view".to_owned());
    h.step();
    h.step();
    let toast = h
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(crate::overlay::toast_rect_id()))
        .expect("the message");
    assert!(!frame.intersects(toast), "{toast:?} clear of {frame:?}");
    let across: [Pos2; 8] = std::array::from_fn(|k| {
        toast.left_center() + egui::vec2(toast.width() * (k as f32 + 0.5) / 8.0, 0.0)
    });
    let with = pixels(&mut h, across);
    h.state_mut().status = None;
    h.run();
    let without = pixels(&mut h, across);
    assert_ne!(with, without, "the message is painted outside the frame");
}

#[test]
fn entering_a_view_that_hides_the_current_layer_says_so() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let layer = ed.doc.add_layer(drift_core::Layer::new("Furniture"));
        ed.doc.set_current_layer(layer).unwrap();
        let mut view = ed.doc.view(p.view).unwrap().clone();
        view.hidden_layers.insert(layer);
        ed.doc.set_view(p.view, view);
        ed.commit("Layer");
    }
    h.run();
    let at = on_paper(&h, INSIDE);
    double_click(&mut h, at);
    assert!(in_view(&h));
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        said.as_deref()
            .is_some_and(|s| s.contains("this view hides the current layer")),
        "{said:?}"
    );
}

#[test]
fn a_view_or_sheet_that_goes_and_the_tabs_end_it() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    let no_snapshot = |h: &Harness<'_, DriftApp>| h.state().drawing.finished_preview.is_none();

    // A second placement of the view, in a step of its own: entered, then undone.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(p.sheet).unwrap().clone();
        sheet
            .viewports
            .push(drift_core::Viewport::new(p.view, V(200.0, 40.0)));
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, sheet);
        ed.commit("Place view");
    }
    h.run();
    let second = on_paper(&h, V(200.0, 30.0));
    double_click(&mut h, second);
    h.run();
    let entered = h.state().drawing.view.entered_view.as_ref();
    assert_eq!(entered.map(|e| e.index), Some(1), "the second placement");
    h.state_mut().undo();
    h.run();
    h.run();
    let app = h.state();
    assert!(!app.in_view(), "its view is no longer on the sheet");
    assert!(app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert!(no_snapshot(&h));

    // The sheet's own tab is Finish: the paper as it is looked at, the pick back.
    click(&mut h, at);
    h.state_mut().drawing.view.preview.zoom *= 1.3;
    h.run();
    let zoom = h.state().drawing.view.preview.zoom;
    enter(&mut h, &p);
    assert_eq!(h.state().shown_tab(), Some(p.sheet), "its sheet's tab");
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.drawing.view.preview.zoom, zoom);
    assert_eq!(app.drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(app.drawing.picked_view, Some(p.view));
    assert!(no_snapshot(&h));

    // Ctrl+PgDn steps from its sheet's tab to the next.
    enter(&mut h, &p);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::PageDown);
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.other), "the next sheet");
    assert!(no_snapshot(&h));
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();

    // The Model tab shows the model with its own camera.
    let spot = h.state().drawing.view.canvas_rect.center() + egui::vec2(40.0, -25.0);
    let (scale, shown) = (h.state().drawing.view.camera.scale, world_at(&h, spot));
    enter(&mut h, &p);
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert_eq!(app.drawing.view.camera.scale, scale);
    let now = world_at(&h, spot);
    assert!((now - shown).length() < 1e-6, "{shown:?} -> {now:?}");
    assert!(no_snapshot(&h));

    // Its sheet deleted from under it: the model.
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    enter(&mut h, &p);
    h.state_mut().delete_sheet(p.sheet);
    h.run();
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert!(app.drawing.editor.doc.sheet(p.sheet).is_none());
    assert!(no_snapshot(&h));
}

/// The colours on screen at each of `at`.
fn pixels<const N: usize>(h: &mut Harness<'_, DriftApp>, at: [Pos2; N]) -> [[u8; 3]; N] {
    let image = h.render().expect("render");
    let ppp = h.ctx.pixels_per_point();
    at.map(|p| {
        let px = image.get_pixel((p.x * ppp) as u32, (p.y * ppp) as u32).0;
        [px[0], px[1], px[2]]
    })
}

#[test]
fn a_view_entered_looks_right() {
    for (dark, name) in [
        (false, "drift_ui_view_entered.png"),
        (true, "drift_ui_view_entered_dark.png"),
    ] {
        let Some((mut h, p)) = on_sheet() else {
            return;
        };
        h.ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        h.run();
        // The view's frame stops short of the line's far end: the model is cut there.
        let mut view = placed_view(&h, &p);
        view.frame.size.x = 80.0;
        set_placed(&mut h, p.sheet, 0, &view, "Frame");
        h.run();
        // The paper as the sheet shows it, before the view is entered.
        let far = V(350.0, 150.0);
        let at = [on_paper(&h, far)];
        let [paper] = pixels(&mut h, at);
        enter(&mut h, &p);
        h.state_mut().status = None;
        h.run();
        save_png(name, &mut h);

        let edge = view.frame.bounds().max.x;
        let frame = h
            .state()
            .view_rect(h.state().drawing.view.canvas_rect, &view);
        let at = [
            on_paper(&h, far),
            on_paper(&h, V(edge + 3.0, 150.0)),
            on_paper(&h, V(edge - 3.0, 150.0)),
            egui::pos2(frame.center().x, frame.top() - 1.0),
        ];
        let [dimmed, past, inside, outline] = pixels(&mut h, at);
        // The page outside the frame is dimmed.
        assert_ne!(dimmed, paper, "the page is dimmed");
        // Just past the frame's edge, where the line would go on: the veil, not the line.
        assert_eq!(past, dimmed, "the line stops at the frame");
        assert_ne!(inside, dimmed, "the line shows in the frame");
        // The frame is outlined, and the chip is shown.
        let accent = crate::theme::accent(dark);
        assert_eq!(outline, [accent.r(), accent.g(), accent.b()], "outlined");
        assert!(h.query_by_label("Finish").is_some(), "the chip");
        assert!(h.query_by_label_contains("Plan · 1:10").is_some());
    }
}
