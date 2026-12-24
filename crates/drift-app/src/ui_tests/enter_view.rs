//! A view on a sheet, entered: a double-click on it shows the model canvas in its frame, to
//! draw and edit the model there; Esc, a double-click outside or Finish goes back.

use super::sheet_annotations::{
    V, click, depth, double_click, drag, on_paper, on_sheet, text_of, view_switches,
};
use super::*;
use crate::app::sheet_editor::SheetPick;
use crate::sheet_notes::tests::Plan;
use crate::theme::bar;
use drift_core::PlacedView;
use egui_kittest::kittest::NodeT;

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

    // With the Line tool, a click on the pale page starts nothing.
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

    // A message shows over the pale page, where the frame does not reach.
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
        // And a thick line on the sheet itself, clear of the view.
        let bar = drift_core::SheetAnnotation::Line {
            shape: drift_core::PaperShape::Polyline {
                points: vec![V(300.0, 60.0), V(360.0, 60.0)],
                closed: false,
            },
            pen: drift_core::PaperPen {
                weight: drift_core::LineWeight(211),
                ..Default::default()
            },
            ends: Default::default(),
        };
        let doc = &mut h.state_mut().drawing.editor.doc;
        doc.add_sheet_annotation(p.sheet, bar).unwrap();
        h.run();
        h.run();
        // The paper as the sheet shows it, before the view is entered.
        let (far, on_bar) = (V(350.0, 150.0), V(330.0, 60.0));
        let at = [on_paper(&h, far), on_paper(&h, on_bar)];
        let [sheet, line] = pixels(&mut h, at);
        assert_eq!(sheet, [0xff; 3]);
        assert!(line[0] < 0x40, "the sheet's own line: {line:?}");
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
            on_paper(&h, on_bar),
            on_paper(&h, V(edge + 3.0, 150.0)),
            on_paper(&h, V(edge - 3.0, 150.0)),
            on_paper(&h, V(edge - 3.0, 170.0)),
            egui::pos2(frame.center().x, frame.top() - 0.5),
        ];
        let [outside, pale, past, inside, clear, outline] = pixels(&mut h, at);
        // One white page, inside the frame and round it, in either theme: the white that a
        // paper fill or the gap behind a dimension's text is painted in.
        let paper = crate::theme::canvas(false);
        let paper = [paper.r(), paper.g(), paper.b()];
        assert!(paper.iter().all(|c| *c > 0xf8));
        assert_eq!((outside, clear), (paper, paper), "the paper stays paper");
        // What else is on the sheet goes pale; the model is drawn at full strength.
        assert!(pale[0] > 0x80 && pale[0] < 0xf0, "{pale:?}");
        assert!(
            inside.iter().any(|c| *c < 0x60),
            "the line shows: {inside:?}"
        );
        // Just past the frame's edge, where the line would go on: the paper, not the line.
        assert_eq!(past, paper, "the line stops at the frame");
        // The frame is outlined, and the chip is shown.
        let accent = crate::theme::accent(dark);
        assert_eq!(outline, [accent.r(), accent.g(), accent.b()], "outlined");
        assert!(h.query_by_label("Finish").is_some(), "the chip");
        assert!(h.query_by_label_contains("Plan · 1:10").is_some());
    }
}

/// Enter whatever view is at [`INSIDE`] on the sheet shown.
fn enter_shown(h: &mut Harness<'_, DriftApp>) {
    let at = on_paper(h, INSIDE);
    double_click(h, at);
    h.run();
    assert!(in_view(h), "a view is entered");
}

/// The tab of that name in the top bar, and whether it reads as the one shown.
fn tab(h: &Harness<'_, DriftApp>, label: &str) -> (egui::Rect, bool) {
    h.query_all_by_label(label)
        .find(|n| n.rect().bottom() <= bar::TOP)
        .map(|n| {
            let node = n.accesskit_node();
            let shown = node.is_selected() == Some(true)
                || node.toggled() == Some(egui::accesskit::Toggled::True);
            (n.rect(), shown)
        })
        .expect("the tab")
}

/// What is picked on the plan's sheet: how, which view, and the Views list's pick.
fn picked(
    h: &Harness<'_, DriftApp>,
    sheet: drift_core::SheetId,
) -> (SheetPick, Vec<usize>, Option<drift_core::ViewId>) {
    let app = h.state();
    let s = app.drawing.editor.doc.sheet(sheet).unwrap();
    (
        app.drawing.view.sheet_pick,
        app.picked_views(s).into_iter().collect(),
        app.drawing.picked_view,
    )
}

#[test]
fn the_tab_strip_shows_the_views_sheet_and_its_tab_finishes() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    let was = picked(&h, p.sheet);
    assert_eq!(was.0, SheetPick::View);
    let label = {
        let doc = &h.state().drawing.editor.doc;
        crate::app::sheet_editor::sheet_label(doc.sheet(p.sheet).unwrap())
    };
    enter(&mut h, &p);
    h.run();
    assert!(tab(&h, &label).1, "the sheet's tab reads as shown");
    assert!(!tab(&h, "Model").1, "the Model tab does not");
    // The paper is looked at closer while inside; the tab, clicked, is Finish, and the
    // paper stays there.
    h.state_mut().drawing.view.preview.zoom *= 1.5;
    h.run();
    let inside = (h.state().drawing.view.preview.zoom, on_paper(&h, INSIDE));
    let spot = tab(&h, &label).0.center();
    click(&mut h, spot);
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert_eq!(picked(&h, p.sheet), was, "what was picked on the sheet");
    let now = (h.state().drawing.view.preview.zoom, on_paper(&h, INSIDE));
    assert_eq!(now.0, inside.0, "the paper stays as zoomed inside");
    assert!((now.1 - inside.1).length() < 0.01, "{inside:?} -> {now:?}");
    assert!(tab(&h, &label).1);

    // The Model tab, clicked from inside, leaves for the model.
    enter(&mut h, &p);
    let spot = tab(&h, "Model").0.center();
    click(&mut h, spot);
    h.run();
    let app = h.state();
    assert!(!app.in_view() && !app.drawing.view.sheet_preview);
    assert!(tab(&h, "Model").1);
}

#[test]
fn a_sheet_moved_while_inside_is_still_the_one_gone_back_to() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    let was = picked(&h, p.sheet);
    assert_eq!(was.0, SheetPick::View);
    // The sheet with the view, whichever id it has.
    let home = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheets()
            .find(|(_, s)| !s.viewports.is_empty())
            .map(|(id, _)| id)
            .expect("the plan's sheet")
    };

    // Moved after the other sheet while inside: Finish goes to it, its view picked.
    enter(&mut h, &p);
    h.state_mut().move_sheet(p.sheet, 1);
    h.run();
    let moved = home(&h);
    assert_ne!(moved, p.sheet, "the sheet has another id now");
    assert!(in_view(&h), "still in the view");
    assert_eq!(h.state().shown_tab(), Some(moved));
    h.state_mut().leave_view();
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(moved));
    assert_eq!(picked(&h, moved), was, "the view is picked as before");

    // Moved back while inside again, then Zoom to view: Back to sheet is that sheet, as it
    // was picked and as it was looked at from inside.
    enter_shown(&mut h);
    h.state_mut().move_sheet(moved, 0);
    h.run();
    assert_eq!(home(&h), p.sheet);
    h.state_mut().drawing.view.preview.zoom *= 1.5;
    h.run();
    let zoom = h.state().drawing.view.preview.zoom;
    h.state_mut().zoom_to_view(p.view);
    h.run();
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert_eq!(app.tool.kind(), ToolKind::Select);
    assert_eq!(app.back_sheet(), Some(p.sheet), "Back to sheet is offered");
    h.state_mut().back_to_sheet();
    h.run();
    let app = h.state();
    assert!(app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert_eq!(picked(&h, p.sheet), was);
    assert_eq!(app.drawing.view.preview.zoom, zoom);
}

#[test]
fn sheet_preview_add_view_and_a_view_placed_end_it() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, INSIDE);
    click(&mut h, at);
    let was = picked(&h, p.sheet);
    let scale = h.state().drawing.view.camera.scale;
    let ctx = h.ctx.clone();

    // The Sheet preview command is Finish: the picks back, the paper where it is.
    enter(&mut h, &p);
    h.state_mut().drawing.view.preview.zoom *= 1.4;
    h.run();
    let zoom = h.state().drawing.view.preview.zoom;
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::SheetPreview);
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert_eq!(app.drawing.view.preview.zoom, zoom, "not fitted again");
    assert_eq!(picked(&h, p.sheet), was);

    // Add view leaves for the model with the View tool, the model's own camera back.
    enter(&mut h, &p);
    h.state_mut().start_add_view(p.sheet);
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert_eq!(app.tool.kind(), ToolKind::View);
    assert_eq!(app.drawing.add_view_on, Some(p.sheet));
    assert_eq!(app.drawing.view.camera.scale, scale);
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();

    // A view placed from its menu shows a sheet without asking the view: it is left on the
    // next frame, with nothing of it kept.
    enter(&mut h, &p);
    h.key_press(Key::L);
    h.run();
    let from = on_paper(&h, V(160.0, 170.0));
    click(&mut h, from);
    assert!(h.state().tool.is_busy(), "a line half drawn");
    let (steps, count) = (depth(&h), lines(&h));
    h.state_mut().run_view_action(
        p.view,
        None,
        crate::app::sheets_ui::ViewAction::Place(p.other),
    );
    h.run();
    h.run();
    let app = h.state();
    assert!(!app.in_view(), "the view is left");
    assert!(app.drawing.view.sheet_preview, "a sheet is shown");
    assert_eq!(app.tool.kind(), ToolKind::Select);
    assert!(!app.tool.is_busy() && !app.drawing.editor.doc.in_transaction());
    assert_eq!(app.drawing.view.camera.scale, scale, "the model's camera");
    assert_eq!(lines(&h), count, "the half-drawn line is given up");
    assert_eq!(depth(&h), steps + 1, "only the placing is a step");
    assert_eq!(placed(&h, p.other).len(), 1);
    assert!(h.state().drawing.finished_preview.is_none());
}

#[test]
fn a_middle_double_click_and_zoom_to_selection_fit_in_the_frame() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // (More in the model than the plan's line, so the line is not the whole of it.)
    let far = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(V(1000.0, 0.0));
        let b = ed.doc.add_point(V(4000.0, 300.0));
        let far = ed.doc.add_line(a, b).unwrap();
        let c = ed.doc.add_point(V(0.0, -300.0));
        let d = ed.doc.add_point(V(100.0, -300.0));
        ed.doc.add_line(c, d).unwrap();
        assert!(ed.commit("More lines"));
        far
    };
    h.run();
    enter(&mut h, &p);
    let framed = |h: &Harness<'_, DriftApp>| {
        let canvas = h.state().drawing.view.canvas_rect;
        (canvas, h.state().view_rect(canvas, &placed_view(h, &p)))
    };

    // Looked at far too close; a middle double-click shows the view's frame.
    h.state_mut().drawing.view.preview.zoom = 20.0;
    h.run();
    let (canvas, frame) = framed(&h);
    assert!(!canvas.contains_rect(frame));
    let at = canvas.center();
    h.hover_at(at);
    h.run();
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Middle,
                pressed,
                modifiers: EguiModifiers::NONE,
            });
            h.step();
        }
    }
    h.run();
    let (canvas, frame) = framed(&h);
    assert!(canvas.contains_rect(frame), "{frame:?} in {canvas:?}");
    assert!(frame.width() > canvas.width() * 0.5, "{frame:?}");
    assert_model_on_the_paper(&h, &p, "fitted by the middle button");
    assert!(in_view(&h));

    // Zoom to Selection shows the picked line across the canvas, still on the paper.
    let on_line = on_paper(&h, V(180.0, 150.0));
    click(&mut h, on_line);
    assert_eq!(h.state().drawing.editor.selection.len(), 1);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ZoomToSelection);
    h.run();
    let canvas = h.state().drawing.view.canvas_rect;
    let (a, b) = (screen(&h, V(0.0, 0.0)), screen(&h, V(1000.0, 0.0)));
    assert!(canvas.contains(a) && canvas.contains(b), "{a:?} {b:?}");
    assert!(
        b.x - a.x > canvas.width() * 0.8,
        "the line fills the canvas: {a:?} to {b:?} in {canvas:?}"
    );
    assert_model_on_the_paper(&h, &p, "fitted to the line");

    // Part of what is picked is outside the frame: only what is in the frame is fitted.
    h.state_mut().drawing.editor.selection.insert(far);
    h.run();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ZoomToSelection);
    h.run();
    let (canvas, frame) = framed(&h);
    let edge = frame.right();
    assert!(
        edge > canvas.center().x && edge <= canvas.right(),
        "the frame's edge is where the fit ends: {frame:?} in {canvas:?}"
    );
    assert!(canvas.contains(screen(&h, V(0.0, 0.0))));
    assert_model_on_the_paper(&h, &p, "fitted to what is in the frame");
}

#[test]
fn a_view_before_it_removed_says_the_views_changed() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The plan's view placed twice more, the first of them before the one entered.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(p.sheet).unwrap().clone();
        let port = |y| drift_core::Viewport::new(p.view, V(200.0, y));
        sheet.viewports.insert(0, port(40.0));
        sheet.viewports.push(port(260.0));
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, sheet);
        ed.commit("Place views");
    }
    h.run();
    enter_shown(&mut h);
    let entered = h.state().drawing.view.entered_view.as_ref();
    assert_eq!(entered.map(|e| e.index), Some(1), "the middle one");
    // The first goes: the index would now be the third's, which shows the same view.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(p.sheet).unwrap().clone();
        sheet.viewports.remove(0);
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, sheet);
        ed.commit("Remove view from sheet");
    }
    h.step();
    h.step();
    let app = h.state();
    assert!(!app.in_view(), "not carried to another placement");
    assert!(app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    let said = app.status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        said.as_deref(),
        Some("The sheet's views changed: back on the sheet")
    );

    // The view deleted from the model: it is no longer on the sheet.
    enter_shown(&mut h);
    h.state_mut().delete_view(p.view);
    h.step();
    h.step();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    let said = app.status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("The view is no longer on the sheet"));
}

#[test]
fn find_from_inside_a_view_looks_in_the_model_and_showing_a_find_leaves() {
    let Some((mut h, mut p)) = on_sheet() else {
        return;
    };
    let sheet_note = p.note();
    let (_, note) = crate::sheet_notes::tests::annotate_model(&mut p);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.run();
    h.run();
    // (Clear of the model's note and dimension, which a double-click would open.)
    let enter = |h: &mut Harness<'static, DriftApp>| {
        let at = on_paper(h, V(120.0, 190.0));
        double_click(h, at);
        h.run();
        assert!(in_view(h), "the view is entered");
    };
    use crate::app::find_replace::LookIn;
    use drift_edit::find_text::TextSpot;
    let ctx = h.ctx.clone();

    // Inside a view the canvas is the model's: Find opens looking there.
    enter(&mut h);
    h.state_mut().open_find_replace(&ctx);
    h.run();
    assert_eq!(h.state().drawing.find.look_in, LookIn::Model);
    assert!(in_view(&h), "opening Find does not leave the view");
    // (Closed again: the window is over the view.)
    h.state_mut().drawing.find.close();
    // A find on the view's own sheet shows the sheet, with the note picked.
    h.state_mut()
        .show_found(TextSpot::SheetNote(p.sheet, sheet_note), 0.0);
    h.run();
    let app = h.state();
    assert!(!app.in_view() && app.drawing.view.sheet_preview);
    assert_eq!(app.current_sheet(), Some(p.sheet));
    assert_eq!(app.picked_sheet_annotations(), [sheet_note].into());

    // A find in the model shows the model, the note picked there.
    enter(&mut h);
    h.state_mut().show_found(TextSpot::Note(note), 0.0);
    h.run();
    h.run();
    let app = h.state();
    assert!(
        !app.in_view() && !app.drawing.view.sheet_preview,
        "the model"
    );
    assert_eq!(app.drawing.editor.selected_annotation, Some(note));
    assert_eq!(app.tool.kind(), ToolKind::Select);
}

/// What building the page costs: the page is built again a moment after each change
/// made inside a view. The mounting plate in four views on a sheet.
/// `cargo test -p drift-app probe_entered_page_rebuild -- --ignored --nocapture`
#[test]
#[ignore]
fn probe_entered_page_rebuild() {
    let Some(mut h) = harness() else { return };
    h.state_mut().drawing.editor =
        drift_edit::editor::Editor::new(drift_core::demo::mounting_plate());
    let id = h.state_mut().add_sheet();
    let crop = h.state().fit_bounds();
    let view = {
        let doc = &mut h.state_mut().drawing.editor.doc;
        doc.add_view(drift_core::View::new("Plate", crop, 2.0))
    };
    for _ in 0..4 {
        h.state_mut().place_view(id, view, None);
    }
    h.state_mut().show_sheet(Some(id));
    h.run();
    let sheet = h.state().drawing.editor.doc.sheet(id).unwrap().clone();
    let painter = painter(&h);
    let mut times: Vec<f64> = (0..25)
        .map(|_| {
            h.state_mut().drawing.preview_cache = None;
            let start = std::time::Instant::now();
            h.state_mut().refresh_preview_cache(&painter, id, &sheet);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!(
        "page rebuild, {} views: median {:.2} ms, worst {:.2} ms",
        sheet.viewports.len(),
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

/// The grid and the origin axes are the model's: a view on a sheet shows paper until they are
/// asked for there, and that changes nothing in the model.
#[test]
fn the_grid_is_off_in_a_view_until_it_is_asked_for() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    assert!(h.state().show_grid && h.state().show_axes);
    enter(&mut h, &p);
    assert_eq!(h.state().grid_and_axes(), (false, false));
    let said = |h: &Harness<'_, DriftApp>| h.state().status.as_ref().map(|s| s.text.clone());
    assert_ne!(said(&h).as_deref(), Some("Grid hidden"));
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Quote);
    h.run();
    assert_eq!(h.state().grid_and_axes(), (true, false));
    assert_eq!(said(&h).as_deref(), Some("Grid shown"));
    h.state_mut().leave_view();
    h.run();
    assert_eq!(h.state().grid_and_axes(), (true, true), "the model's own");
    assert_eq!(said(&h).as_deref(), Some("Grid shown"));
}

/// What is typed on the canvas shows on a view's paper in the dark theme: the text and its
/// caret, and a dimension's words, are dark there and not the dark canvas's white.
#[test]
fn text_typed_in_a_view_shows_on_the_paper_in_the_dark_theme() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    h.ctx.set_theme(egui::Theme::Dark);
    h.run();
    assert!(h.state().canvas_is_dark(&h.ctx), "the model's canvas");
    enter(&mut h, &p);
    assert!(!h.state().canvas_is_dark(&h.ctx));
    h.state_mut().set_tool(ToolKind::Text);
    h.run();
    let at = on_paper(&h, V(180.0, 170.0));
    click(&mut h, at);
    // (Big enough here to be typed where it is, and not in a box beside it.)
    let ed = &mut h.state_mut().drawing.editor;
    let (id, mut text) = ed
        .doc
        .texts()
        .next()
        .map(|(id, t)| (id, t.clone()))
        .expect("a text");
    text.height = 120.0;
    ed.doc.begin();
    ed.doc.set_text(id, text);
    ed.commit("Height");
    h.run();
    h.event(Event::Text("MMMM".into()));
    h.run();
    h.state_mut().status = None;
    h.run();
    save_png("drift_ui_view_typing_dark.png", &mut h);
    // The caret is past the letters, well clear of the crosshair where the click was.
    let image = h.render().expect("render");
    let ppp = h.ctx.pixels_per_point();
    let dark = (110..140)
        .flat_map(|x| (-30..10).map(move |y| (x, y)))
        .filter(|(x, y)| {
            let (px, py) = ((at.x + *x as f32) * ppp, (at.y + *y as f32) * ppp);
            image.get_pixel(px as u32, py as u32).0[..3]
                .iter()
                .all(|c| *c < 0x60)
        })
        .count();
    assert!(dark > 10, "{dark} dark pixels");
}

/// Preferences' Sheet paper: white in the dark theme unless it is set to match, and then a
/// sheet and a view worked in on it are one dark page, with what is black on it light.
#[test]
fn sheet_paper_matches_the_theme_when_asked_to() {
    use crate::sheet_paper::SheetPaper;
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    // The model's lines in their own colours, not by what holds them.
    h.state_mut().status_colors = false;
    let pages = |h: &mut Harness<'_, DriftApp>| {
        h.state_mut().status = None;
        h.hover_at(egui::pos2(5.0, 400.0));
        h.run();
        // The page, and what stands out most from it across the (thin) line.
        let (page, on) = (on_paper(h, V(350.0, 90.0)), on_paper(h, V(200.0, 150.0)));
        let across = [-2.0, -1.0, 0.0, 1.0, 2.0].map(|y| on + egui::vec2(0.0, y));
        let [page] = pixels(h, [page]);
        let off = |c: &[u8; 3]| i32::from(c[0]) - i32::from(page[0]);
        let line = pixels(h, across).iter().map(off).max_by_key(|d| d.abs());
        (page, line.expect("a line"))
    };
    let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
    let lit = |line: i32| line > 60;
    let inked = |line: i32| line < -60;
    for (theme, paper, dark) in [
        (egui::Theme::Light, SheetPaper::Theme, false),
        (egui::Theme::Dark, SheetPaper::White, false),
        (egui::Theme::Dark, SheetPaper::Theme, true),
    ] {
        h.ctx.set_theme(theme);
        h.state_mut().sheet_paper = paper;
        h.run();
        let (page, line) = pages(&mut h);
        if dark {
            assert_eq!(page, rgb(crate::theme::canvas(true)));
            assert!(lit(line), "{line:?}");
            save_png("drift_ui_sheet_dark_paper.png", &mut h);
        } else {
            assert_eq!(page, [0xff; 3], "{theme:?} {paper:?}");
            assert!(inked(line), "{line:?}");
        }
        enter(&mut h, &p);
        let (page, line) = pages(&mut h);
        assert_eq!(page, rgb(crate::theme::canvas(dark)), "{theme:?} {paper:?}");
        assert_eq!((lit(line), inked(line)), (dark, !dark), "{line:?}");
        if dark {
            save_png("drift_ui_view_dark_paper.png", &mut h);
        }
        h.state_mut().leave_view();
        h.run();
    }
    // It is kept with the app's other preferences.
    let kept = h.state().view_prefs();
    h.state_mut().sheet_paper = SheetPaper::White;
    h.state_mut().apply_view_prefs(&kept);
    assert_eq!(h.state().sheet_paper, SheetPaper::Theme);
}
