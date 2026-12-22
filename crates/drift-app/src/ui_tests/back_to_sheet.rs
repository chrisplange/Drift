//! Back to sheet: Zoom to view on a sheet goes to the model, and the rail then offers the
//! way back to that sheet, as it was left.

use super::sheets_panel::{click_at, menu_item, right_click, sheet_with_a_view};
use super::*;
use crate::app::palette::Command;
use crate::app::sheet_editor::SheetPick;
use drift_core::{SheetAnnotation, SheetId, ViewId};
use std::collections::BTreeSet;

/// The model rail's Back to sheet, if it is offered.
fn back(h: &Harness<'_, DriftApp>) -> Option<egui::Rect> {
    let canvas = h.state().drawing.view.canvas_rect;
    h.query_all_by(|n| n.label().is_some_and(|l| l == "Back to sheet"))
        .map(|n| n.rect())
        .find(|r| r.right() <= canvas.left() + 0.5)
}

/// Zoom to view, from the menu of the view's row under its sheet.
fn zoom_from_the_sheet(h: &mut Harness<'_, DriftApp>, title: &str) {
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let at = h.get_all_by_label(title).next().unwrap().rect().center();
    right_click(h, at);
    let item = menu_item(h, "Zoom to view", at).unwrap();
    click_at(h, item);
    h.run();
}

#[test]
fn zoom_to_view_offers_back_to_sheet() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    // The sheet as it is left: looked at closer and off to one side, its view picked.
    {
        let app = h.state_mut();
        let view = app.drawing.editor.doc.views().next().unwrap().0;
        app.pick_placed_view(sheet, 0, view);
        app.drawing.view.preview.zoom *= 1.5;
        app.drawing.view.preview.center += DVec2::new(20.0, -10.0);
    }
    h.run();
    assert_eq!(back(&h), None, "nothing to go back to on a sheet");
    let left = h.state().drawing.view.preview;
    let depth = h.state().drawing.editor.history.undo_depth();

    zoom_from_the_sheet(&mut h, &title);
    assert!(!h.state().drawing.view.sheet_preview, "in the model");
    save_png("drift_ui_back_to_sheet.png", &mut h);
    // Under the model's tools, in the rail.
    let tile = back(&h).expect("Back to sheet on the rail");
    assert!(tile.width() >= 36.0, "a tile like the tools': {tile:?}");
    click_at(&mut h, tile.center());

    // The sheet again, as it was left; nothing was changed, so nothing to undo.
    let app = h.state();
    assert!(app.drawing.view.sheet_preview, "back on the sheet");
    assert_eq!(app.current_sheet(), Some(sheet));
    let now = app.drawing.view.preview;
    assert_eq!((now.zoom, now.center), (left.zoom, left.center));
    assert_eq!(app.drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(app.drawing.view.sheet_view, 0);
    assert_eq!(app.drawing.editor.history.undo_depth(), depth);
    assert_eq!(back(&h), None, "not offered on the sheet");
    assert!(h.query_by_label("Back to model").is_some());

    // The rail with names has it as a row, and the palette's command does the same.
    zoom_from_the_sheet(&mut h, &title);
    h.get_by_label("Show tool names").click();
    h.run();
    let row = back(&h).expect("Back to sheet on the rail with names");
    assert!(row.width() > tile.width(), "a row with its name: {row:?}");
    save_png("drift_ui_back_to_sheet_names.png", &mut h);
    assert!(crate::commands::When::BackToSheet.holds(h.state_mut()));
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::BackToSheet);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(sheet));
}

#[test]
fn back_to_sheet_is_only_offered_after_zoom_to_view_on_a_sheet() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    let view = h.state().drawing.editor.doc.views().next().unwrap().0;

    // Left by Back to model, there is no sheet to go back to; nor after Zoom to view there.
    h.state_mut().show_sheet(None);
    h.run();
    assert_eq!(back(&h), None, "Back to model");
    h.state_mut().zoom_to_view(view);
    h.run();
    assert_eq!(back(&h), None, "Zoom to view in the model");
    assert!(!crate::commands::When::BackToSheet.holds(h.state_mut()));

    // Offered after Zoom to view on the sheet, until a sheet is shown another way.
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    zoom_from_the_sheet(&mut h, &title);
    assert!(back(&h).is_some());
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    h.state_mut().show_sheet(None);
    h.run();
    assert_eq!(back(&h), None, "the sheet was shown again since");

    // A sheet that is deleted meanwhile is not offered, and comes back with an undo.
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    zoom_from_the_sheet(&mut h, &title);
    assert!(back(&h).is_some());
    h.state_mut().delete_sheet(sheet);
    h.run();
    assert_eq!(back(&h), None, "its sheet is gone");
    h.state_mut().undo();
    h.run();
    assert!(back(&h).is_some(), "the sheet is back");
    let at = back(&h).unwrap().center();
    click_at(&mut h, at);
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(sheet));
}

/// Two more views of the model on `sheet`, beside its first: the three, in the sheet's order.
fn three_views(h: &mut Harness<'_, DriftApp>, sheet: SheetId) -> Vec<ViewId> {
    let app = h.state_mut();
    let first = app.drawing.editor.doc.views().next().unwrap();
    let (first, model) = (first.0, first.1.clone());
    for name in ["Second", "Third"] {
        let mut view = model.clone();
        view.name = name.to_owned();
        let ed = &mut app.drawing.editor;
        ed.doc.begin();
        let id = ed.doc.add_view(view);
        ed.commit("View");
        app.place_view(sheet, id, None).expect("placed");
    }
    h.run();
    let sheet = h.state().drawing.editor.doc.sheet(sheet).unwrap();
    let views: Vec<ViewId> = sheet.viewports.iter().map(|p| p.view).collect();
    assert_eq!(views.len(), 3);
    assert_eq!(views[0], first);
    views
}

/// The views picked on the sheet shown, and the one the Inspector follows.
fn picked(h: &Harness<'_, DriftApp>) -> (Vec<ViewId>, Option<ViewId>) {
    let app = h.state();
    let sheet = app.current_sheet().unwrap();
    let sheet = app.drawing.editor.doc.sheet(sheet).unwrap();
    let all = app.picked_views(sheet);
    let current = app.current_view(sheet);
    (
        all.iter().map(|i| sheet.viewports[*i].view).collect(),
        all.contains(&current)
            .then(|| sheet.viewports[current].view),
    )
}

/// Pick views `set` of `sheet` (by place), the Inspector on `current`.
fn pick(h: &mut Harness<'_, DriftApp>, sheet: SheetId, set: &[usize], current: usize) {
    let app = h.state_mut();
    let views = {
        let doc = &app.drawing.editor.doc;
        doc.placed_views(doc.sheet(sheet).unwrap())
    };
    app.pick_views(sheet, &views, set.iter().copied().collect(), current);
    h.run();
}

#[test]
fn back_to_sheet_brings_back_the_views_picked_whatever_the_model_did() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    let views = three_views(&mut h, sheet);

    // Two of three picked, the Inspector on the last: neither is the first, so nothing here
    // holds by default.
    pick(&mut h, sheet, &[1, 2], 2);
    {
        let app = h.state_mut();
        app.drawing.view.preview.zoom *= 1.7;
        app.drawing.view.preview.center += DVec2::new(-15.0, 8.0);
    }
    h.run();
    let left = h.state().drawing.view.preview;
    assert_eq!(picked(&h), (vec![views[1], views[2]], Some(views[2])));
    h.state_mut().zoom_to_view(views[1]);
    h.run();
    assert!(!h.state().drawing.view.sheet_preview);

    // In the model a new sheet is made (it becomes the current one) and the sheets are put
    // in another order (which moves them between ids).
    let name = |h: &Harness<'_, DriftApp>, id: SheetId| {
        h.state().drawing.editor.doc.sheet(id).unwrap().name.clone()
    };
    let was = name(&h, sheet);
    h.state_mut().new_sheet();
    h.run();
    let other = h.state().drawing.editor.doc.sheets().last().unwrap().0;
    assert_ne!(other, sheet);
    h.state_mut().move_sheet(sheet, 1);
    h.run();
    assert_ne!(name(&h, sheet), was, "the sheets moved between ids");
    assert!(back(&h).is_some(), "still offered");
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::BackToSheet);
    h.run();
    let app = h.state();
    assert!(app.drawing.view.sheet_preview);
    let now = app.current_sheet().unwrap();
    assert_eq!(name(&h, now), was, "the sheet that was left, not its id");
    let p = app.drawing.view.preview;
    assert_eq!(p.zoom, left.zoom);
    assert!((p.center - left.center).length() < 1e-9, "{p:?} {left:?}");
    assert_eq!(picked(&h), (vec![views[1], views[2]], Some(views[2])));
    let sheet = now;

    // A picked view taken off the sheet meanwhile is not picked on return, and no other
    // view is picked in its place: the ones left are, where they are now.
    pick(&mut h, sheet, &[0, 2], 2);
    h.state_mut().zoom_to_view(views[2]);
    h.run();
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut s = ed.doc.sheet(sheet).unwrap().clone();
        s.viewports.remove(0);
        ed.doc.begin();
        ed.doc.set_sheet(sheet, s);
        ed.commit("Remove view from sheet");
    }
    h.run();
    h.state_mut().back_to_sheet();
    h.run();
    assert_eq!(picked(&h), (vec![views[2]], Some(views[2])));
    assert_eq!(h.state().drawing.view.sheet_view, 1, "where it is now");

    // The only picked view gone: the paper is picked, not its neighbour.
    pick(&mut h, sheet, &[0], 0);
    assert_eq!(picked(&h), (vec![views[1]], Some(views[1])));
    h.state_mut().zoom_to_view(views[1]);
    h.run();
    h.state_mut().delete_view(views[1]);
    h.run();
    h.state_mut().back_to_sheet();
    h.run();
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::Paper);
    assert_eq!(picked(&h), (vec![], None));
}

#[test]
fn back_to_sheet_brings_back_the_notes_picked() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    let view = h.state().drawing.editor.doc.views().next().unwrap().0;
    let note = |h: &mut Harness<'_, DriftApp>, text: &str, at: DVec2| {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let id = ed
            .doc
            .add_sheet_annotation(sheet, SheetAnnotation::note(text, at))
            .unwrap();
        ed.commit("Note");
        h.run();
        id
    };
    let a = note(&mut h, "SEE A", DVec2::new(40.0, 40.0));
    let b = note(&mut h, "SEE B", DVec2::new(40.0, 60.0));
    let c = note(&mut h, "SEE C", DVec2::new(40.0, 80.0));

    // One note picked: picked again on return, with no undo step made on the way.
    h.state_mut().pick_sheet_annotation(Some(b));
    h.run();
    let depth = h.state().drawing.editor.history.undo_depth();
    h.state_mut().zoom_to_view(view);
    h.run();
    h.run();
    assert_eq!(h.state().picked_sheet_annotation(), None, "in the model");
    h.state_mut().back_to_sheet();
    h.run();
    assert_eq!(h.state().picked_sheet_annotation(), Some((sheet, b)));
    assert_eq!(h.state().picked_sheet_annotations(), BTreeSet::from([b]));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);

    // Several, with a view: all of them again, less a note deleted in the model.
    pick(&mut h, sheet, &[0], 0);
    h.state_mut().pick_sheet_annotations([a, b, c].into());
    h.run();
    assert_eq!(h.state().picked_sheet_annotations().len(), 3);
    h.state_mut().zoom_to_view(view);
    h.run();
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.remove_sheet_annotation(sheet, a);
        ed.commit("Delete note");
    }
    h.run();
    h.state_mut().back_to_sheet();
    h.run();
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(picked(&h), (vec![view], Some(view)));
    assert_eq!(h.state().picked_sheet_annotations(), BTreeSet::from([b, c]));
}

#[test]
fn the_palette_finds_back_to_sheet_and_says_why_it_is_not_offered() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    let view = h.state().drawing.editor.doc.views().next().unwrap().0;
    let found = |h: &mut Harness<'_, DriftApp>| {
        let matches = h.state_mut().palette_matches("back to sheet");
        let at = matches
            .iter()
            .position(|e| e.command == Command::BackToSheet)
            .expect("found by its name");
        (at, crate::commands::When::BackToSheet.holds(h.state_mut()))
    };

    // On the sheet there is nothing to go back to: found, greyed, and choosing it says why.
    assert!(!found(&mut h).1);
    h.state_mut().open_palette();
    h.run();
    h.event(Event::Text("back to sheet".into()));
    h.run();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        status.as_deref(),
        Some("Back to sheet: Go from a sheet to one of its views in the model first")
    );
    assert!(h.state().drawing.view.sheet_preview, "nothing happened");
    h.key_press(Key::Escape);
    h.run();

    // After Zoom to view it is the first match, and Enter goes back.
    h.state_mut().zoom_to_view(view);
    h.run();
    assert_eq!(found(&mut h), (0, true));
    h.state_mut().open_palette();
    h.run();
    h.event(Event::Text("back to sheet".into()));
    h.run();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(sheet));
}
