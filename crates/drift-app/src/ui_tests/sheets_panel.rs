//! The Sheets tab's layout: views nest under the sheet they are on, a view's right-click menu
//! places, zooms to and deletes it, Add view sits with the Views, there is no Output section
//! (Export and Print are in the File menu), a sheet's right-click menu exports or prints
//! just that sheet, and a view under one sheet moves to another (its menu, or a drag). The
//! Views list filters, picks several views to place together, duplicates a view, and a
//! placement's view is swapped in the Inspector.

use super::*;

pub(super) fn right_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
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

/// Where the right-click menu's `label` item is: the picked view's buttons have the same
/// names, further down; the menu opens at the pointer, `at`.
pub(super) fn menu_item(h: &Harness<'_, DriftApp>, label: &str, at: Pos2) -> Option<Pos2> {
    // (Its label starts with `label`: Place names the sheet, Delete may end in "…". A wide
    // menu near the panel's edge opens to the left of the pointer.)
    h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with(label)))
        .map(|n| n.rect())
        .filter(|r| r.top() >= at.y - 4.0 && r.top() < at.y + 420.0)
        .map(|r| r.center())
        .next()
}

pub(super) fn click_at(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
    h.run();
}

/// The Sheets tab with one sheet holding one view of the example; the view's title.
pub(super) fn sheet_with_a_view(h: &mut Harness<'_, DriftApp>) -> String {
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    h.state_mut().status = None;
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_all_by_label("New sheet").next().unwrap().click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(h);
    h.state_mut().status = None;
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    let (_, view) = doc.views().next().expect("a view");
    view.title().to_owned()
}

#[test]
fn views_nest_under_their_sheet_and_the_panel_has_no_output_section() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    save_png("drift_ui_sheets_panel_tree.png", &mut h);

    // The view shows twice: under its sheet, and in the Views list.
    assert_eq!(h.get_all_by_label(&title).count(), 2, "nested and listed");
    // No Output section: Export and Print are in the File menu.
    for gone in [
        "Output",
        "Export",
        "Print…",
        "PDF…",
        "SVG…",
        "DWG / DXF…",
        "Model as SVG…",
        "Model as PDF…",
    ] {
        assert!(
            h.query_by_label(gone).is_none(),
            "{gone} isn't in the panel"
        );
    }
    // Add view stays put over the lists, beside New sheet, however long they are.
    // (The tool column has an Add view too: this one is in the panel, on the right.)
    let add = h
        .get_all_by_label("Add view")
        .map(|n| n.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    let listed = h.get_all_by_label(&title).next().unwrap().rect();
    assert!(add.bottom() <= listed.top(), "Add view is over the lists");

    // The chevron (at the left of the sheet's row, just above its first view) closes the
    // sheet's views.
    let nested = h.get_all_by_label(&title).next().unwrap().rect();
    let chevron = egui::pos2(
        nested.left() + 9.0,
        nested.top() - crate::theme::LIST_ROW / 2.0,
    );
    h.hover_at(chevron);
    h.run();
    button(&h, chevron, true);
    h.run();
    button(&h, chevron, false);
    h.run();
    h.run();
    assert_eq!(
        h.get_all_by_label(&title).count(),
        1,
        "the sheet's views closed"
    );
    assert!(
        h.state().drawing.view.sheet_preview,
        "the chevron doesn't leave or switch the sheet"
    );
}

#[test]
fn a_views_right_click_menu_zooms_places_and_deletes() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    let at = h.get_all_by_label(&title).last().unwrap().rect().center();
    right_click(&mut h, at);
    save_png("drift_ui_sheets_view_menu.png", &mut h);
    // The Views list row: Place names the sheet; nothing that needs a sheet.
    assert!(menu_item(&h, "Place again on ", at).is_some());
    assert!(menu_item(&h, "Delete view\u{2026}", at).is_some());
    assert!(menu_item(&h, "Remove from sheet", at).is_none());
    let item = menu_item(&h, "Zoom to view", at).unwrap();
    click_at(&mut h, item);
    h.run();
    assert!(
        !h.state().drawing.view.sheet_preview,
        "zoomed to it in the model"
    );

    // Delete, from the nested row: a placed view asks first.
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let at = h.get_all_by_label(&title).next().unwrap().rect().center();
    right_click(&mut h, at);
    save_png("drift_ui_sheets_nested_view_menu.png", &mut h);
    // The one list of a view's actions, in the same order as the Inspector's: Remove sits
    // by Delete.
    for item in [
        "Place again on ",
        "Fit scale to frame",
        "Fill drawing area",
        "Zoom to view",
        "Remove from sheet",
    ] {
        assert!(menu_item(&h, item, at).is_some(), "{item}");
    }
    let item = menu_item(&h, "Delete view\u{2026}", at).unwrap();
    click_at(&mut h, item);
    h.run();
    let view = h.state().drawing.editor.doc.views().next().unwrap().0;
    assert_eq!(h.state().drawing.confirm_delete_view, Some(view));
    // Asked in a dialog, where you are; Esc keeps it.
    save_png("drift_ui_delete_view_dialog.png", &mut h);
    assert!(h.query_by_label("Cancel").is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(h.state().drawing.confirm_delete_view, None);
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);

    // Remove from sheet, from the nested row: off the sheet, still in the model.
    let at = h.get_all_by_label(&title).next().unwrap().rect().center();
    right_click(&mut h, at);
    let item = menu_item(&h, "Remove from sheet", at).unwrap();
    click_at(&mut h, item);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);
    assert!(h.state().drawing.editor.doc.sheets_showing(view).is_empty());
}

#[test]
fn a_sheets_right_click_menu_exports_or_prints_just_that_sheet() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    h.get_all_by_label("New sheet").next().unwrap().click();
    h.run();
    h.state_mut().show_newest_sheet();
    h.run();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let sheets: Vec<drift_core::SheetId> = h
        .state()
        .drawing
        .editor
        .doc
        .sheets()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(sheets.len(), 2);
    // A choice made in the PDF dialog, which exporting one sheet leaves as it was.
    h.state_mut().drawing.pdf_left_out.insert(sheets[0]);

    // The menu offers both (choosing one opens a real save dialog, so it isn't clicked).
    let label = crate::app::sheet_editor::sheet_label(
        h.state().drawing.editor.doc.sheet(sheets[0]).unwrap(),
    );
    let row = h
        .get_all_by_label(&label)
        .map(|n| n.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    right_click(&mut h, row.center());
    save_png("drift_ui_sheet_row_menu.png", &mut h);
    assert!(h.query_by_label("Export PDF…").is_some());
    assert!(h.query_by_label("Print…").is_some());
    h.key_press(Key::Escape);
    h.run();

    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let kind = crate::app::sheets_ui::Output::Pdf;
    let (_, pdf) = h
        .state_mut()
        .sheet_files(&painter, &sheets[..1], kind)
        .remove(0);
    let pages = String::from_utf8_lossy(&pdf)
        .matches("/Type /Page ")
        .count();
    assert_eq!(pages, 1, "just the sheet");
    assert_eq!(
        h.state().drawing.pdf_left_out,
        [sheets[0]].into_iter().collect(),
        "the dialog's choice is kept"
    );
}

/// Two sheets, the first holding the example's view, shown in the Sheets tab; the sheets and
/// the view.
fn two_sheets(h: &mut Harness<'_, DriftApp>) -> (drift_core::SheetId, drift_core::SheetId, String) {
    let title = sheet_with_a_view(h);
    h.get_all_by_label("New sheet").next().unwrap().click();
    h.run();
    h.state_mut().show_newest_sheet();
    h.run();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let sheets: Vec<drift_core::SheetId> = h
        .state()
        .drawing
        .editor
        .doc
        .sheets()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(sheets.len(), 2);
    assert_eq!(
        h.state()
            .drawing
            .editor
            .doc
            .sheet(sheets[1])
            .unwrap()
            .viewports
            .len(),
        0
    );
    (sheets[0], sheets[1], title)
}

fn views_on(h: &Harness<'_, DriftApp>, sheet: drift_core::SheetId) -> usize {
    h.state()
        .drawing
        .editor
        .doc
        .sheet(sheet)
        .unwrap()
        .viewports
        .len()
}

/// Where a sheet's row is in the Sheets list (the tab bar has one of the same name, further
/// left).
pub(super) fn sheet_row_at(h: &Harness<'_, DriftApp>, sheet: drift_core::SheetId) -> Pos2 {
    let label =
        crate::app::sheet_editor::sheet_label(h.state().drawing.editor.doc.sheet(sheet).unwrap());
    h.get_all_by_label(&label)
        .map(|n| n.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap()
        .center()
}

#[test]
fn a_view_moves_to_another_sheet_from_its_right_click_menu() {
    let Some(mut h) = harness() else { return };
    let (one, two, title) = two_sheets(&mut h);
    let frame = h.state().drawing.editor.doc.sheet(one).unwrap().viewports[0].at;
    let at = h.get_all_by_label(&title).next().unwrap().rect().center();
    right_click(&mut h, at);
    // (A submenu's button carries its arrow in its label.)
    // (A wide menu near the panel's edge opens to the left of the pointer: find it by height.)
    let item = h
        .get_all_by_label_contains("Move to sheet")
        .map(|n| n.rect())
        .find(|r| r.top() >= at.y - 4.0 && r.top() < at.y + 300.0)
        .expect("Move to sheet on a placed view")
        .center();
    h.hover_at(item);
    h.run();
    h.run();
    save_png("drift_ui_sheets_move_to_sheet.png", &mut h);
    // (The submenu, beside the menu (on the left, at the panel's edge): the sheet's row, the
    // panel's width, and its tab in the top bar have the same name.)
    let label =
        crate::app::sheet_editor::sheet_label(h.state().drawing.editor.doc.sheet(two).unwrap());
    let to = h
        .get_all_by_label(&label)
        .map(|n| n.rect())
        .filter(|r| r.width() < 200.0 && r.top() >= at.y - 4.0)
        .map(|r| r.center())
        .next()
        .expect("the other sheet in the submenu");
    click_at(&mut h, to);
    assert_eq!(views_on(&h, one), 0, "off the first sheet");
    assert_eq!(views_on(&h, two), 1, "on the second");
    let moved = h.state().drawing.editor.doc.sheet(two).unwrap().viewports[0].at;
    assert!(
        moved.distance(frame) < 1e-9,
        "same spot on the same paper size"
    );
    assert_eq!(
        h.state().current_sheet(),
        Some(two),
        "the sheet it went to shows"
    );
    // One undo step.
    h.state_mut().undo();
    assert_eq!((views_on(&h, one), views_on(&h, two)), (1, 0));
}

#[test]
fn a_view_dragged_onto_another_sheet_moves_there() {
    let Some(mut h) = harness() else { return };
    let (one, two, title) = two_sheets(&mut h);
    let from = h.get_all_by_label(&title).next().unwrap().rect().center();
    let to = sheet_row_at(&h, two);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run();
    }
    // (Its name follows the pointer, on top: see the render.)
    assert!(egui::DragAndDrop::has_payload_of_type::<
        crate::app::sheets_ui::PlacedDrag,
    >(&h.ctx));
    save_png("drift_ui_sheets_view_drag.png", &mut h);
    button(&h, to, false);
    h.run();
    h.run();
    assert_eq!((views_on(&h, one), views_on(&h, two)), (0, 1));
    // Dragged back onto the sheet it is on: nothing changes.
    let from = h.get_all_by_label(&title).next().unwrap().rect().center();
    let to = sheet_row_at(&h, two);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    assert_eq!((views_on(&h, one), views_on(&h, two)), (0, 1));
}

/// The Inspector of the view on sheet `one`, picked.
fn view_inspector(h: &mut Harness<'_, DriftApp>, one: drift_core::SheetId) {
    let app = h.state_mut();
    app.show_sheet(Some(one));
    app.drawing.view.sheet_view = 0;
    app.drawing.picked_view = Some(app.drawing.editor.doc.sheet(one).unwrap().viewports[0].view);
    app.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    app.show_panel(Panel::Inspector);
    h.run();
    h.run();
}

#[test]
fn a_views_inspector_keeps_its_actions_in_the_title_menu() {
    let Some(mut h) = harness() else { return };
    let (one, two, _) = two_sheets(&mut h);
    // On a second sheet too: the title says so.
    let view = h.state().drawing.editor.doc.views().next().unwrap().0;
    h.state_mut().place_view(two, view, None);
    view_inspector(&mut h, one);
    save_png("drift_ui_view_inspector.png", &mut h);
    assert!(h.query_by_label_contains("also on A-102").is_some());

    h.get_by_label("View actions").click();
    h.run();
    save_png("drift_ui_view_inspector_actions.png", &mut h);
    for item in [
        "Fit scale to frame",
        "Fill drawing area",
        "Remove from sheet",
    ] {
        assert!(h.query_by_label(item).is_some(), "{item} in the menu");
    }
    assert!(h.query_by_label_contains("Move to sheet").is_some());
    // Delete asks first, in the one dialog.
    h.get_by_label("Delete view\u{2026}").click();
    h.run();
    assert!(h.query_by_label("Cancel").is_some());
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.query_by_label("Cancel").is_none());

    // Remove from sheet: off this sheet, still in the model.
    h.get_by_label("View actions").click();
    h.run();
    h.get_by_label("Remove from sheet").click();
    h.run();
    assert_eq!(views_on(&h, one), 0);
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);
}

#[test]
fn deleting_a_sheet_with_views_asks_first_and_an_empty_one_goes_at_once() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    // An empty copy of it, for later.
    h.state_mut().duplicate_sheet(sheet, false);
    h.run();
    let empty = h.state().current_sheet().unwrap();
    assert_ne!(empty, sheet);
    assert!(
        h.state()
            .drawing
            .editor
            .doc
            .sheet(empty)
            .unwrap()
            .viewports
            .is_empty()
    );
    // The same dialog as for a view: it says the views stay in the model.
    h.state_mut().request_delete_sheet(sheet);
    h.run();
    save_png("drift_ui_delete_sheet_dialog.png", &mut h);
    assert!(
        h.state().drawing.editor.doc.sheet(sheet).is_some(),
        "not yet"
    );
    assert!(h.query_by_label_contains("stays in the model").is_some());
    h.get_by_label("Delete sheet").click();
    h.run();
    assert!(h.state().drawing.editor.doc.sheet(sheet).is_none());
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);
    assert_eq!(h.state().drawing.confirm_delete_sheet, None);

    // Nothing on it: nothing to lose, so no question (undo still brings it back).
    h.state_mut().request_delete_sheet(empty);
    h.run();
    assert!(h.state().drawing.editor.doc.sheet(empty).is_none());
    assert!(h.query_by_label("Cancel").is_none());
}

/// How many rows labelled `label` read as selected (egui gives a selectable row's state to
/// AccessKit as toggled).
fn selected_rows(h: &Harness<'_, DriftApp>, label: &str) -> usize {
    h.query_all_by(|n| {
        n.label().as_deref() == Some(label) && format!("{:?}", n.toggled()) == "Some(True)"
    })
    .count()
}

#[test]
fn one_row_reads_as_picked_when_a_view_under_the_sheet_is() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    let sheet = h.state().current_sheet().unwrap();
    // Pick the view under its sheet: its row is the selection. The sheet stays shown (bold,
    // still read as the open one) without its fill, and the Views list doesn't fill it again.
    let at = h.get_all_by_label(&title).next().unwrap().rect().center();
    click_at(&mut h, at);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    save_png("drift_ui_sheets_one_selection.png", &mut h);
    assert_eq!(
        h.state().drawing.view.sheet_pick,
        crate::app::sheet_editor::SheetPick::View
    );
    assert_eq!(
        selected_rows(&h, &title),
        1,
        "the nested row is picked, not the Views list's row too"
    );
    let label =
        crate::app::sheet_editor::sheet_label(h.state().drawing.editor.doc.sheet(sheet).unwrap());
    assert_eq!(
        selected_rows(&h, &label),
        2,
        "the sheet still reads as the open one (its row, and its tab)"
    );
}

#[test]
fn a_layer_hidden_in_the_model_isnt_counted_as_left_out_of_the_view() {
    let Some(mut h) = harness() else { return };
    let (one, ..) = two_sheets(&mut h);
    let id = h.state_mut().drawing.editor.add_layer("Hidden");
    let mut layer = h.state().drawing.editor.doc.layer(id).cloned().unwrap();
    layer.visible = false;
    h.state_mut().drawing.editor.update_layer(id, layer);
    view_inspector(&mut h, one);
    // The view leaves nothing out: every layer that can show, shows.
    assert!(h.query_by_value("All visible layers").is_some());
}

/// A new sheet, from the panel or the top bar's +, is added without leaving the canvas: on
/// the model it stays on the model, and on a sheet it stays on that sheet.
#[test]
fn a_new_sheet_leaves_the_canvas_where_it_is() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.sheets().count(), 1);
    assert!(!h.state().drawing.view.sheet_preview, "still on the model");
    h.get_by_label("Add a sheet").click();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.sheets().count(), 2);
    assert!(!h.state().drawing.view.sheet_preview, "still on the model");
    // On the first sheet, a new one leaves it showing.
    let first = h
        .state()
        .drawing
        .editor
        .doc
        .sheets()
        .next()
        .map(|(id, _)| id);
    h.state_mut().show_sheet(first);
    h.run();
    h.get_by_label("Add a sheet").click();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.sheets().count(), 3);
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), first, "still on the first sheet");
}

#[test]
fn add_view_from_the_model_stays_on_the_model() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let sheet = h.state().drawing.view.active_sheet.expect("a sheet");
    let views = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .doc
            .sheet(sheet)
            .map_or(0, |s| s.viewports.len())
    };
    let before = views(&h);
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    // The panel's Add view (the rightmost: on the model there is no tool column's).
    let add = h
        .get_all_by_label("Add view")
        .map(|n| n.rect())
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap()
        .center();
    click_at(&mut h, add);
    assert_eq!(h.state().tool.kind(), ToolKind::View);
    let rect = h.state().drawing.view.canvas_rect;
    let (pa, pb) = (
        rect.center() - egui::vec2(80.0, 60.0),
        rect.center() + egui::vec2(80.0, 60.0),
    );
    h.hover_at(pa);
    h.run();
    button(&h, pa, true);
    h.run();
    for k in 1..=5 {
        h.hover_at(pa + (pb - pa) * (k as f32 / 5.0));
        h.run();
    }
    button(&h, pb, false);
    h.run();
    h.run();
    assert_eq!(
        views(&h),
        before,
        "the view is in the Views list, not on the sheet"
    );
    assert!(
        h.state().drawing.picked_view.is_some(),
        "picked in the list"
    );
    assert!(
        !h.state().drawing.view.sheet_preview,
        "the canvas stays on the model"
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
}

/// Views of the model on no sheet, 60 by 40 mm on paper at 1:10, named `names`.
pub(super) fn loose_views(
    h: &mut Harness<'_, DriftApp>,
    names: &[&str],
) -> Vec<drift_core::ViewId> {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = names
        .iter()
        .map(|name| {
            let crop = drift_core::Bounds {
                min: DVec2::new(0.0, 0.0),
                max: DVec2::new(600.0, 400.0),
            };
            ed.doc.add_view(drift_core::View::new(*name, crop, 10.0))
        })
        .collect();
    ed.commit("Views");
    h.run();
    h.run();
    ids
}

fn undo_depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// Click at `at` with `modifiers` held.
pub(super) fn click_with(h: &mut Harness<'_, DriftApp>, at: Pos2, modifiers: EguiModifiers) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event_modifiers(
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            },
            modifiers,
        );
        h.run();
    }
    h.run();
}

/// Where the Views list's row named `name` is (a placed view's row under its sheet comes
/// first).
fn listed(h: &Harness<'_, DriftApp>, name: &str) -> Pos2 {
    h.get_all_by_label(name).last().unwrap().rect().center()
}

#[test]
fn typing_in_the_views_filter_narrows_the_list() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    loose_views(&mut h, &["North elevation", "South elevation"]);
    assert_eq!(h.get_all_by_label(&title).count(), 2, "nested and listed");
    let depth = undo_depth(&h);
    let field =
        egui_kittest::kittest::By::new().predicate(|n| n.placeholder() == Some("Filter views"));
    h.get(field).click();
    h.run();
    type_text(&mut h, "ELEV");
    h.run();
    save_png("drift_ui_views_filter.png", &mut h);
    // Any case; the placed view is still under its sheet, but not listed.
    assert!(h.query_by_label("2 of 3").is_some());
    assert!(h.query_by_label("North elevation").is_some());
    assert!(h.query_by_label("South elevation").is_some());
    assert_eq!(
        h.get_all_by_label(&title).count(),
        1,
        "only under its sheet"
    );
    type_text(&mut h, " no");
    h.run();
    assert!(h.query_by_label("North elevation").is_none());
    assert!(h.query_by_label("South elevation").is_none());
    assert!(h.query_by_label("No views match the filter.").is_some());
    // Cleared by its button.
    h.get_by_label("\u{d7}").click();
    h.run();
    h.run();
    assert!(h.state().drawing.views_list.filter.is_empty());
    assert_eq!(h.get_all_by_label(&title).count(), 2);
    // And by Escape, typing in it.
    let field =
        egui_kittest::kittest::By::new().predicate(|n| n.placeholder() == Some("Filter views"));
    h.get(field).click();
    h.run();
    type_text(&mut h, "south");
    h.run();
    assert!(h.query_by_label("North elevation").is_none());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.state().drawing.views_list.filter.is_empty());
    assert!(h.query_by_label("North elevation").is_some());

    // Not placed: only the views on no sheet.
    h.get_by_label("Not placed").click();
    h.run();
    h.run();
    assert!(h.state().drawing.views_list.not_placed);
    assert!(h.query_by_label("2 of 3").is_some());
    assert_eq!(h.get_all_by_label(&title).count(), 1);
    assert!(h.query_by_label("North elevation").is_some());
    // A view picked in the list and then filtered away is let go of.
    let at = listed(&h, "North elevation");
    click_at(&mut h, at);
    let at = listed(&h, "South elevation");
    click_with(&mut h, at, EguiModifiers::COMMAND);
    assert_eq!(h.state().drawing.views_list.picked.len(), 2);
    h.state_mut().drawing.views_list.filter = "south".into();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.views_list.picked.len(), 1);
    h.state_mut().drawing.views_list.filter.clear();
    h.run();
    // Filtering changes nothing in the drawing.
    assert_eq!(undo_depth(&h), depth);
}

#[test]
fn two_views_dropped_on_a_sheet_land_clear_of_each_other_in_one_undo_step() {
    let Some(mut h) = harness() else { return };
    let (one, two, _) = two_sheets(&mut h);
    let views = loose_views(&mut h, &["North elevation", "South elevation"]);
    // Click the first, Shift-click the second: both picked.
    let north = listed(&h, "North elevation");
    click_at(&mut h, north);
    let south = listed(&h, "South elevation");
    click_with(&mut h, south, EguiModifiers::SHIFT);
    assert_eq!(
        h.state().drawing.views_list.picked,
        views.iter().copied().collect()
    );
    assert_eq!(selected_rows(&h, "North elevation"), 1);
    assert_eq!(selected_rows(&h, "South elevation"), 1);
    let depth = undo_depth(&h);

    // Dragged by one of them onto the empty sheet's row: both go.
    let to = sheet_row_at(&h, two);
    h.hover_at(south);
    h.run();
    button(&h, south, true);
    h.run();
    for k in 1..=8 {
        h.hover_at(south + (to - south) * (k as f32 / 8.0));
        h.run();
    }
    let held = egui::DragAndDrop::payload::<crate::app::sheets_ui::ViewsDrag>(&h.ctx)
        .expect("the picked views are carried");
    assert_eq!(held.0, views, "both, in the list's order");
    save_png("drift_ui_sheets_views_drag.png", &mut h);
    button(&h, to, false);
    h.run();
    h.run();

    assert_eq!(views_on(&h, one), 1, "the other sheet is as it was");
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(two).unwrap();
    let on: Vec<drift_core::ViewId> = sheet.viewports.iter().map(|p| p.view).collect();
    assert_eq!(on, views, "placed in order");
    let placed = doc.placed_views(sheet);
    let (a, b) = (placed[0].frame.bounds(), placed[1].frame.bounds());
    assert!(!a.intersects(&b), "clear of each other: {a:?} {b:?}");
    let area = drift_draft::sheet::view_area(sheet);
    for f in [a, b] {
        assert!(
            f.min.x >= area.min.x
                && f.min.y >= area.min.y
                && f.max.x <= area.max.x
                && f.max.y <= area.max.y,
            "inside the drawing area"
        );
    }
    assert_eq!(h.state().current_sheet(), Some(two), "that sheet shows");
    // One undo step for both.
    assert_eq!(undo_depth(&h), depth + 1);
    h.state_mut().undo();
    assert_eq!(views_on(&h, two), 0);
}

#[test]
fn several_picked_views_are_placed_from_the_menu_or_get_a_sheet_each() {
    let Some(mut h) = harness() else { return };
    let (_, two, _) = two_sheets(&mut h);
    let views = loose_views(&mut h, &["North elevation", "South elevation"]);
    let north = listed(&h, "North elevation");
    click_at(&mut h, north);
    let south = listed(&h, "South elevation");
    click_with(&mut h, south, EguiModifiers::COMMAND);
    assert_eq!(h.state().drawing.views_list.picked.len(), 2);
    let depth = undo_depth(&h);

    // The menu of one of them is the menu of both.
    right_click(&mut h, south);
    save_png("drift_ui_sheets_views_menu.png", &mut h);
    assert!(menu_item(&h, "Zoom to view", south).is_none());
    assert!(menu_item(&h, "Delete views", south).is_some());
    let item = menu_item(&h, "Place 2 views on ", south).expect("Place 2 views on the sheet");
    click_at(&mut h, item);
    assert_eq!(views_on(&h, two), 2);
    assert_eq!(undo_depth(&h), depth + 1, "one step");
    h.state_mut().undo();
    assert_eq!(views_on(&h, two), 0);

    // New sheet for each view: two more sheets, a view in the middle of each.
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let south = listed(&h, "South elevation");
    assert_eq!(h.state().drawing.views_list.picked.len(), 2, "still picked");
    right_click(&mut h, south);
    let item = menu_item(&h, "New sheet for each view", south).unwrap();
    click_at(&mut h, item);
    let doc = &h.state().drawing.editor.doc;
    let sheets: Vec<&drift_core::Sheet> = doc.sheets().map(|(_, s)| s).collect();
    assert_eq!(sheets.len(), 4);
    for (sheet, view) in sheets[2..].iter().zip(&views) {
        assert_eq!(sheet.viewports.len(), 1);
        assert_eq!(sheet.viewports[0].view, *view);
        let middle = drift_draft::sheet::view_area(sheet).center();
        assert!(sheet.viewports[0].at.distance(middle) < 1e-9);
    }
    assert_ne!(sheets[2].fields.number, sheets[3].fields.number);
    assert_eq!(undo_depth(&h), depth + 1, "one step for all of them");
    h.state_mut().undo();
    assert_eq!(h.state().drawing.editor.doc.sheets().count(), 2);
}

#[test]
fn duplicate_view_makes_a_second_view_of_the_same_region() {
    let Some(mut h) = harness() else { return };
    let title = sheet_with_a_view(&mut h);
    let (view, original) = {
        let doc = &h.state().drawing.editor.doc;
        let (id, v) = doc.views().next().unwrap();
        (id, v.clone())
    };
    let curves = h.state().drawing.editor.doc.iter().count();
    let depth = undo_depth(&h);
    // From the Views list: the copy is a view on no sheet, picked in the list.
    let at = listed(&h, &title);
    right_click(&mut h, at);
    save_png("drift_ui_sheets_duplicate_view.png", &mut h);
    assert!(
        h.query_by_label("Duplicate view with notes and dimensions")
            .is_some()
    );
    assert!(h.query_by_label("Duplicate with contents").is_some());
    h.get_by_label("Duplicate view").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.views().count(), 2);
    let (copy, new) = doc.views().find(|(id, _)| *id != view).unwrap();
    assert_eq!(new.name, format!("{title} copy"));
    assert_eq!(
        (new.center, new.size, new.scale),
        (original.center, original.size, original.scale),
        "the same region at the same scale"
    );
    assert_eq!(
        (new.dimensions, new.notes, new.construction),
        (original.dimensions, original.notes, original.construction)
    );
    assert_eq!(new.hidden_layers, original.hidden_layers);
    assert!(doc.sheets_showing(copy).is_empty(), "on no sheet");
    assert_eq!(doc.iter().count(), curves, "nothing in the model is copied");
    assert_eq!(
        h.state().drawing.picked_view,
        Some(copy),
        "the copy is picked"
    );
    assert_eq!(undo_depth(&h), depth + 1);

    // From the sheet it is picked on (the Inspector's menu): the copy goes on the sheet too.
    let one = h.state().current_sheet().unwrap();
    view_inspector(&mut h, one);
    h.get_by_label("View actions").click();
    h.run();
    h.get_by_label("Duplicate view").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.views().count(), 3);
    let sheet = doc.sheet(one).unwrap();
    assert_eq!(sheet.viewports.len(), 2);
    let placed = doc.view(sheet.viewports[1].view).unwrap();
    assert_eq!(placed.name, format!("{title} copy 2"));
    assert_eq!(placed.center, original.center);
    assert_eq!(
        (sheet.viewports[1].title, sheet.viewports[1].border),
        (sheet.viewports[0].title, sheet.viewports[0].border),
        "looking as the original does"
    );
    assert_eq!(undo_depth(&h), depth + 2);
    h.state_mut().undo();
    h.state_mut().undo();
    assert_eq!(h.state().drawing.editor.doc.views().count(), 1);
    assert_eq!(views_on(&h, one), 1);
}

#[test]
fn swapping_a_placements_view_keeps_its_place_and_title() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let one = h.state().current_sheet().unwrap();
    let other = loose_views(&mut h, &["North elevation"])[0];
    // The placement prints its border, and a sheet note points into it.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(one).unwrap().clone();
        sheet.viewports[0].border = true;
        sheet.viewports[0].title = true;
        ed.doc.begin();
        ed.doc.set_sheet(one, sheet);
        let port = ed.doc.tie_viewport(one, 0).unwrap();
        ed.doc
            .add_sheet_annotation(
                one,
                drift_core::SheetAnnotation::Note {
                    reads: None,
                    keynote: None,
                    text: "See spec".into(),
                    at: DVec2::new(40.0, 40.0),
                    leaders: vec![drift_core::SheetLeader {
                        host: None,
                        spot: None,
                        leader: drift_core::Leader::to(drift_core::Anchor::Free(DVec2::new(
                            100.0, 100.0,
                        ))),
                        port: Some(port),
                    }],
                    style: Default::default(),
                    look: Default::default(),
                },
            )
            .unwrap();
        ed.commit("Set up");
    }
    let before = h.state().drawing.editor.doc.sheet(one).unwrap().clone();
    let depth = undo_depth(&h);
    view_inspector(&mut h, one);
    // (The menu on the Inspector's Shows row, under On this sheet.)
    let rows: Vec<egui::Rect> = h.get_all_by_label("Shows").map(|n| n.rect()).collect();
    h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ComboBox))
        .find(|n| {
            let r = n.rect();
            rows.iter()
                .any(|row| (r.center().y - row.center().y).abs() < 6.0 && r.left() > row.right())
        })
        .expect("the Shows row's menu")
        .click();
    h.run();
    h.run();
    save_png("drift_ui_view_swap.png", &mut h);
    h.get_by_label_contains("North elevation \u{b7}").click();
    h.run();
    h.run();
    let sheet = h.state().drawing.editor.doc.sheet(one).unwrap().clone();
    assert_eq!(sheet.viewports.len(), 1);
    let (was, now) = (&before.viewports[0], &sheet.viewports[0]);
    assert_eq!(now.view, other, "it shows the other view");
    assert_eq!(now.at, was.at, "where it was");
    assert_eq!((now.title, now.border), (true, true));
    assert_eq!(now.id, was.id);
    assert_eq!(
        sheet.annotations, before.annotations,
        "the sheet's note through it is kept"
    );
    assert_eq!(h.state().drawing.picked_view, Some(other));
    assert_eq!(undo_depth(&h), depth + 1);
    h.state_mut().undo();
    assert_eq!(h.state().drawing.editor.doc.sheet(one).unwrap(), &before);
}

/// The view named `name`.
fn view_named(h: &Harness<'_, DriftApp>, name: &str) -> drift_core::ViewId {
    let doc = &h.state().drawing.editor.doc;
    doc.views().find(|(_, v)| v.title() == name).unwrap().0
}

#[test]
fn a_picked_view_filtered_away_is_let_go_of_in_the_drawing_too() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let views = loose_views(&mut h, &["North elevation", "South elevation"]);
    let (north, south) = (views[0], views[1]);
    // (On the model: Delete is the model's there.)
    h.state_mut().show_sheet(None);
    h.run();
    h.run();
    // North, then South with Ctrl: South is the drawing's picked view.
    let at = listed(&h, "North elevation");
    click_at(&mut h, at);
    let at = listed(&h, "South elevation");
    click_with(&mut h, at, EguiModifiers::COMMAND);
    assert_eq!(h.state().drawing.picked_view, Some(south));
    let views_before = h.state().drawing.editor.doc.views().count();

    // Filtered to North: South isn't listed, so it isn't picked anywhere; North, still
    // listed and picked, is the drawing's picked view and reads as picked.
    h.state_mut().drawing.views_list.filter = "north".into();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.views_list.picked, [north].into());
    assert_eq!(h.state().drawing.picked_view, Some(north));
    assert_eq!(selected_rows(&h, "North elevation"), 1);
    // Delete takes the view that is listed, never the hidden one.
    h.key_press(Key::Delete);
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.views().count(), views_before - 1);
    assert!(doc.view(south).is_some(), "the hidden view is kept");
    assert!(doc.view(north).is_none());
    h.state_mut().undo();
    h.run();

    // One picked alone and filtered away: nothing is picked.
    h.state_mut().drawing.views_list.filter.clear();
    h.run();
    h.run();
    let at = listed(&h, "South elevation");
    click_at(&mut h, at);
    assert_eq!(h.state().drawing.picked_view, Some(south));
    h.state_mut().drawing.views_list.filter = "north".into();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.picked_view, None);
    assert!(h.state().drawing.views_list.picked.is_empty());
    assert_eq!(selected_rows(&h, "North elevation"), 0);
}

#[test]
fn a_view_picked_elsewhere_lets_go_of_the_lists_picks_and_starts_the_next_run() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let names = ["Elevation A", "Elevation B", "Elevation C", "Elevation D"];
    let v = loose_views(&mut h, &names);
    // A is clicked in the list; then C is picked on the canvas.
    let at = listed(&h, "Elevation A");
    click_at(&mut h, at);
    h.state_mut().pick_view_alone(v[2]);
    h.run();
    h.run();
    assert!(h.state().drawing.views_list.picked.is_empty());
    assert_eq!(h.state().drawing.views_list.anchor, None);
    assert_eq!(selected_rows(&h, "Elevation C"), 1);
    // Shift-click D: the run is from C, the picked view, not from A.
    let at = listed(&h, "Elevation D");
    click_with(&mut h, at, EguiModifiers::SHIFT);
    assert_eq!(h.state().drawing.views_list.picked, [v[2], v[3]].into());
    assert_eq!(selected_rows(&h, "Elevation A"), 0);
    assert_eq!(selected_rows(&h, "Elevation B"), 0);

    // One of the picked ones picked on the canvas: it alone is picked, in the list too.
    h.state_mut().pick_view_alone(v[3]);
    h.run();
    h.run();
    assert!(h.state().drawing.views_list.picked.is_empty());
    assert_eq!(selected_rows(&h, "Elevation C"), 0);
    assert_eq!(selected_rows(&h, "Elevation D"), 1);
    assert_eq!(view_named(&h, "Elevation D"), v[3]);
}

#[test]
fn delete_takes_every_view_picked_in_the_list() {
    let Some(mut h) = harness() else { return };
    let (_, two, _) = two_sheets(&mut h);
    let names = ["Elevation A", "Elevation B", "Elevation C"];
    let v = loose_views(&mut h, &names);
    let all = h.state().drawing.editor.doc.views().count();
    let at = listed(&h, "Elevation A");
    click_at(&mut h, at);
    let at = listed(&h, "Elevation C");
    click_with(&mut h, at, EguiModifiers::SHIFT);
    assert_eq!(h.state().drawing.views_list.picked.len(), 3);
    let depth = undo_depth(&h);
    assert!(h.state().drawing.view.sheet_preview, "a sheet shows");
    // None is on a sheet: the Delete key takes all three at once, as one step.
    h.key_press(Key::Delete);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.views().count(), all - 3);
    assert_eq!(undo_depth(&h), depth + 1);
    assert_eq!(h.state().drawing.picked_view, None);
    h.state_mut().undo();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.views().count(), all);

    // One of them on a sheet: the menu's item asks first, for them all.
    h.state_mut().place_view(two, v[0], None);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let at = listed(&h, "Elevation A");
    click_at(&mut h, at);
    let at = listed(&h, "Elevation B");
    click_with(&mut h, at, EguiModifiers::COMMAND);
    assert_eq!(h.state().drawing.views_list.picked.len(), 2);
    let depth = undo_depth(&h);
    right_click(&mut h, at);
    let item = menu_item(&h, "Delete views\u{2026}", at).expect("Delete views…");
    click_at(&mut h, item);
    assert!(h.query_by_label("Delete 2 views?").is_some());
    assert_eq!(h.state().drawing.editor.doc.views().count(), all, "asked");
    h.get_by_label("Delete views").click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.views().count(), all - 2);
    assert!(doc.view(v[2]).is_some());
    assert_eq!(views_on(&h, two), 0);
    assert_eq!(undo_depth(&h), depth + 1);
}

#[test]
fn views_dropped_on_the_paper_go_at_the_pointer_and_then_on_free_paper() {
    let Some(mut h) = harness() else { return };
    let (_, two, _) = two_sheets(&mut h);
    let names = ["Elevation A", "Elevation B", "Elevation C"];
    let v = loose_views(&mut h, &names);
    assert_eq!(h.state().current_sheet(), Some(two));
    assert!(h.state().drawing.view.sheet_preview);
    let at = listed(&h, "Elevation A");
    click_at(&mut h, at);
    let from = listed(&h, "Elevation C");
    click_with(&mut h, from, EguiModifiers::SHIFT);
    assert_eq!(h.state().drawing.views_list.picked.len(), 3);
    let depth = undo_depth(&h);

    // Dragged onto the paper: a point well inside the drawing area.
    let area = {
        let doc = &h.state().drawing.editor.doc;
        drift_draft::sheet::view_area(doc.sheet(two).unwrap())
    };
    let spot = area.min + DVec2::new(70.0, 60.0);
    let rect = h.state().drawing.view.canvas_rect;
    let to = h.state().paper_to_preview(rect, spot);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    h.run();

    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(two).unwrap();
    let on: Vec<drift_core::ViewId> = sheet.viewports.iter().map(|p| p.view).collect();
    assert_eq!(on, v, "all three, in the list's order");
    // The first at the pointer (to a screen pixel), the others not.
    let px = 1.5 / f64::from(h.state().drawing.view.preview.zoom);
    assert!(
        sheet.viewports[0].at.distance(spot) <= px,
        "the first at the pointer: {:?} {spot:?}",
        sheet.viewports[0].at
    );
    let frames: Vec<drift_core::Bounds> = doc
        .placed_views(sheet)
        .iter()
        .map(|p| p.frame.bounds())
        .collect();
    for (i, a) in frames.iter().enumerate() {
        for b in &frames[i + 1..] {
            assert!(!a.intersects(b), "clear of each other: {a:?} {b:?}");
        }
        assert!(
            a.min.x >= area.min.x
                && a.min.y >= area.min.y
                && a.max.x <= area.max.x
                && a.max.y <= area.max.y,
            "inside the drawing area"
        );
    }
    assert_eq!(undo_depth(&h), depth + 1, "one step");
    h.state_mut().undo();
    assert_eq!(views_on(&h, two), 0);
}

#[test]
fn views_with_no_free_paper_left_are_not_piled_on_one_spot() {
    let Some(mut h) = harness() else { return };
    let (_, two, _) = two_sheets(&mut h);
    // Three views, each about as large as the sheet's drawing area.
    let area = {
        let doc = &h.state().drawing.editor.doc;
        drift_draft::sheet::view_area(doc.sheet(two).unwrap()).size()
    };
    let big: Vec<drift_core::ViewId> = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let ids = ["Plan A", "Plan B", "Plan C"]
            .iter()
            .map(|name| {
                let crop = drift_core::Bounds {
                    min: DVec2::ZERO,
                    max: area * 0.9 * 10.0,
                };
                ed.doc.add_view(drift_core::View::new(*name, crop, 10.0))
            })
            .collect();
        ed.commit("Views");
        ids
    };
    h.run();
    h.run();
    let at = listed(&h, "Plan A");
    click_at(&mut h, at);
    let at = listed(&h, "Plan C");
    click_with(&mut h, at, EguiModifiers::SHIFT);
    let depth = undo_depth(&h);
    h.state_mut().status = None;
    right_click(&mut h, at);
    let item = menu_item(&h, "Place 3 views on ", at).expect("Place 3 views on the sheet");
    click_at(&mut h, item);
    // The first takes the paper; the others are left off, and the status bar says so.
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(two).unwrap();
    assert_eq!(sheet.viewports.len(), 1);
    assert_eq!(sheet.viewports[0].view, big[0]);
    assert_eq!(undo_depth(&h), depth + 1);
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        status
            .as_deref()
            .is_some_and(|s| s.starts_with("Placed 1 of 3 views: no free paper on ")),
        "{status:?}"
    );
    // A view alone still goes on, as it always did.
    let n = h.state_mut().place_views(two, &[big[1]], None).len();
    assert_eq!(n, 1);
}

#[test]
fn duplicate_view_with_notes_and_dimensions_copies_the_sheets_note_through_it() {
    let Some(mut h) = harness() else { return };
    sheet_with_a_view(&mut h);
    let one = h.state().current_sheet().unwrap();
    // A sheet note points into the view.
    let port = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let port = ed.doc.tie_viewport(one, 0).unwrap();
        ed.doc
            .add_sheet_annotation(
                one,
                drift_core::SheetAnnotation::Note {
                    reads: None,
                    keynote: None,
                    text: "See spec".into(),
                    at: DVec2::new(40.0, 40.0),
                    leaders: vec![drift_core::SheetLeader {
                        host: None,
                        spot: None,
                        leader: drift_core::Leader::to(drift_core::Anchor::Free(DVec2::new(
                            100.0, 100.0,
                        ))),
                        port: Some(port),
                    }],
                    style: Default::default(),
                    look: Default::default(),
                },
            )
            .unwrap();
        ed.commit("Set up");
        port
    };
    let depth = undo_depth(&h);
    view_inspector(&mut h, one);
    h.get_by_label("View actions").click();
    h.run();
    h.get_by_label("Duplicate view with notes and dimensions")
        .click();
    h.run();
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.views().count(), 2);
    let sheet = doc.sheet(one).unwrap();
    assert_eq!(sheet.viewports.len(), 2);
    let new_port = sheet.viewports[1].id.expect("the copy's viewport is tied");
    assert_ne!(new_port, port);
    let ports: Vec<Option<_>> = sheet
        .annotations
        .values()
        .filter_map(|a| match a {
            drift_core::SheetAnnotation::Note { leaders, .. } => leaders.first().map(|l| l.port),
            _ => None,
        })
        .collect();
    assert_eq!(ports.len(), 2, "the note is copied");
    assert!(ports.contains(&Some(port)) && ports.contains(&Some(new_port)));
    assert_eq!(undo_depth(&h), depth + 1, "one step");
    h.state_mut().undo();
    let sheet = h.state().drawing.editor.doc.sheet(one).unwrap();
    assert_eq!((sheet.viewports.len(), sheet.annotations.len()), (1, 1));
}

/// Where a paper point is on screen in the sheet editor.
fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let d = (p - app.drawing.view.preview.center) * f64::from(app.drawing.view.preview.zoom);
    rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

/// Two sheets for tracing: the first with the example's view in a small frame up and left
/// of the drawing area's middle, the second (shown) with the same view in a frame of the
/// same size elsewhere. The sheets, and where the first's frame is.
fn sheets_to_trace(
    h: &mut Harness<'_, DriftApp>,
) -> (drift_core::SheetId, drift_core::SheetId, DVec2) {
    let (one, two, _) = two_sheets(h);
    let app = h.state_mut();
    let doc = &app.drawing.editor.doc;
    let sheet = doc.sheet(one).unwrap().clone();
    let mut placed = doc.placed_views(&sheet)[0].clone();
    let view = placed.id;
    let there = drift_draft::sheet::drawing_area(&sheet).center() + DVec2::new(-43.0, 27.0);
    placed.frame.at = there;
    placed.frame.size = DVec2::new(90.0, 60.0);
    app.drawing.editor.doc.begin();
    app.drawing.editor.doc.set_placed_view(one, 0, &placed);
    app.drawing.editor.commit("Resize view");
    app.place_views(two, &[view], None);
    let doc = &app.drawing.editor.doc;
    let mut here = doc.placed_views(doc.sheet(two).unwrap())[0].clone();
    here.frame.at = there + DVec2::new(61.0, -44.0);
    here.frame.size = placed.frame.size;
    app.drawing.editor.doc.begin();
    app.drawing.editor.doc.set_placed_view(two, 0, &here);
    app.drawing.editor.commit("Move view on sheet");
    app.show_sheet(Some(two));
    app.status = None;
    h.run();
    h.run();
    (one, two, there)
}

/// Choose `item` on the right-click menu of a sheet's row in the Sheets list.
fn sheet_row_menu(h: &mut Harness<'_, DriftApp>, sheet: drift_core::SheetId, item: &str) {
    let row = sheet_row_at(h, sheet);
    right_click(h, row);
    let at = menu_item(h, item, row).unwrap_or_else(|| panic!("{item} on the sheet's menu"));
    click_at(h, at);
}

/// Drag the one view on the sheet shown by its middle to 2 px right of and below `to` (on
/// the paper); where its frame then is.
fn drag_view_near(h: &mut Harness<'_, DriftApp>, sheet: drift_core::SheetId, to: DVec2) -> DVec2 {
    let at = |h: &Harness<'_, DriftApp>| {
        h.state().drawing.editor.doc.sheet(sheet).unwrap().viewports[0].at
    };
    let from = on_paper(h, at(h));
    let to = on_paper(h, to) + egui::vec2(2.0, 2.0);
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
    at(h)
}

#[test]
fn tracing_a_sheet_lets_a_view_snap_to_where_the_other_sheets_view_is() {
    let Some(mut h) = harness() else { return };
    let (one, two, there) = sheets_to_trace(&mut h);
    let page = |h: &Harness<'_, DriftApp>| h.state().drawing.preview_cache.clone().unwrap().2;

    // With nothing traced, a view let go of 2 px from where the other sheet's view sits
    // stays 2 px from it: nothing is there to line up with.
    let depth = undo_depth(&h);
    let loose = drag_view_near(&mut h, two, there);
    assert_eq!(undo_depth(&h), depth + 1);
    assert!(loose.distance(there) > 0.1, "not there: {loose:?}");
    h.state_mut().undo();
    h.run();
    let before = page(&h);

    // Tracing is of the session: no undo step, and the drawing is as it was.
    let revision = h.state().drawing.editor.doc.revision();
    sheet_row_menu(&mut h, one, "Trace under the current sheet");
    h.run();
    assert_eq!(h.state().drawing.view.trace, Some(one));
    assert_eq!(h.state().traced_sheet(), Some(one));
    assert_eq!(undo_depth(&h), depth);
    assert_eq!(h.state().drawing.editor.doc.revision(), revision);
    assert_eq!(h.state().current_sheet(), Some(two), "still on the second");
    save_png("drift_ui_sheet_trace.png", &mut h);

    // The traced page is painted from a page of its own: the sheet's page, which is what
    // prints and exports, has nothing of it.
    assert_eq!(page(&h), before, "the page as it prints is the same");
    let ghost = h
        .state()
        .drawing
        .trace_cache
        .clone()
        .expect("a traced page");
    assert_eq!(ghost.sheet, one);
    assert!(!ghost.page.items.is_empty());
    // Its view's frame, which doesn't print, is outlined with it: what a view snaps to
    // is there to see.
    let frames = h.state().traced_frames();
    assert_eq!(frames.len(), 1);
    assert!(frames[0].center().distance(there) < 1e-9, "{frames:?}");
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let app = h.state_mut();
    let sheet = app.drawing.editor.doc.sheet(two).unwrap().clone();
    let views = app.drawing.editor.doc.placed_views(&sheet);
    let printed = crate::output::sheet_drawing(
        &mut app.drawing.editor,
        &app.hatch_patterns,
        &painter,
        &sheet,
        &views,
        (2, 2),
    );
    assert_eq!(
        printed, before,
        "sheet_drawing has nothing of the traced sheet"
    );

    // The same drag now lands the view where its counterpart sits on the traced sheet.
    let snapped = drag_view_near(&mut h, two, there);
    assert!(snapped.distance(there) < 1e-6, "on it: {snapped:?}");
    assert_eq!(undo_depth(&h), depth + 1, "one step for the move");
    assert!(h.state().drawing.view.view_guides.is_empty());
    // The traced sheet's own view hasn't moved.
    let theirs = h.state().drawing.editor.doc.sheet(one).unwrap().viewports[0].at;
    assert!(theirs.distance(there) < 1e-9);
    // The traced page was not built again while the view was dragged over it, though the
    // document changed on every frame of the drag: nothing of that sheet did.
    let built = |h: &Harness<'_, DriftApp>| h.state().drawing.trace_cache.as_ref().unwrap().built;
    assert_eq!((ghost.built, built(&h)), (1, 1));
    // A change to the traced sheet itself builds it again.
    let app = h.state_mut();
    let doc = &app.drawing.editor.doc;
    let mut placed = doc.placed_views(doc.sheet(one).unwrap())[0].clone();
    placed.frame.at += DVec2::new(5.0, 0.0);
    app.drawing.editor.doc.begin();
    app.drawing.editor.doc.set_placed_view(one, 0, &placed);
    app.drawing.editor.commit("Move view on sheet");
    h.run();
    assert_eq!(built(&h), 2);
    let frames = h.state().traced_frames();
    assert!(frames[0].center().distance(placed.frame.at) < 1e-9);
}

#[test]
fn a_traced_sheet_stays_traced_through_a_reorder_and_its_undo() {
    let Some(mut h) = harness() else { return };
    let (one, two, _) = sheets_to_trace(&mut h);
    let number = |h: &Harness<'_, DriftApp>, id| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet(id).unwrap().fields.number.clone()
    };
    let (first, second) = (number(&h, one), number(&h, two));
    assert_ne!(first, second);
    let traced = |h: &Harness<'_, DriftApp>| {
        let t = h.state().traced_sheet().expect("a sheet traced");
        (t, number(h, t))
    };
    h.state_mut().trace_sheet(one);
    h.run();
    assert_eq!(traced(&h), (one, first.clone()));
    // Moved after the other, the sheets change ids: the same sheet is traced, under the
    // same sheet.
    h.state_mut().move_sheet(one, 1);
    h.run();
    assert_eq!(traced(&h), (two, first.clone()));
    assert_eq!(h.state().current_sheet(), Some(one));
    assert_eq!(number(&h, one), second);
    // Undone and redone, they change back and again: still that sheet. (The sheet shown is
    // shown by its place, as before.)
    h.state_mut().undo();
    assert_eq!(h.state().drawing.view.trace, Some(one));
    assert_eq!(number(&h, one), first);
    h.state_mut().redo();
    assert_eq!(h.state().drawing.view.trace, Some(two));
    h.run();
    assert_eq!(traced(&h), (two, first));
    // An undo that changes the traced sheet where it is leaves it traced.
    h.state_mut().undo();
    h.state_mut().undo();
    assert_eq!(h.state().drawing.view.trace, Some(one));
}

#[test]
fn stop_tracing_clears_it() {
    let Some(mut h) = harness() else { return };
    let (one, two, _) = sheets_to_trace(&mut h);
    let depth = undo_depth(&h);
    let number = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.sheet(one).unwrap().fields.number.clone()
    };
    let tile = format!("Tracing {}", number(&h));
    assert!(h.query_by_label(&tile).is_none(), "nothing traced yet");
    assert!(!crate::commands::When::Tracing.holds(h.state_mut()));

    sheet_row_menu(&mut h, one, "Trace under the current sheet");
    h.run();
    assert_eq!(h.state().traced_sheet(), Some(one));
    assert!(h.state().drawing.trace_cache.is_some());
    assert!(
        h.query_by_label(&tile).is_some(),
        "the rail says what is traced"
    );

    // Esc with nothing picked doesn't end it.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().traced_sheet(), Some(one));

    // On the traced sheet itself there is nothing under it; back on the other, it is.
    h.state_mut().show_sheet(Some(one));
    h.run();
    assert_eq!(h.state().traced_sheet(), None);
    assert!(h.state().drawing.trace_cache.is_none());
    h.state_mut().show_sheet(Some(two));
    h.run();
    assert!(h.state().drawing.trace_cache.is_some());

    // The rail's tile opens the strength and a close button, which stops it.
    let strength = h.state().drawing.view.trace_strength;
    h.get_by_label(&tile).click();
    h.run();
    h.run();
    save_png("drift_ui_sheet_trace_rail.png", &mut h);
    assert!(h.query_by_label("Trace strength").is_some());
    h.get_by_label("Stop tracing").click();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.view.trace, None);
    assert!(h.state().drawing.trace_cache.is_none());
    assert!(h.query_by_label(&tile).is_none());
    assert_eq!(h.state().drawing.view.trace_strength, strength);

    // Again, stopped from the traced sheet's own menu; and by the command.
    sheet_row_menu(&mut h, one, "Trace under the current sheet");
    h.run();
    assert_eq!(h.state().traced_sheet(), Some(one));
    h.state_mut().status = None;
    sheet_row_menu(&mut h, one, "Stop tracing");
    h.run();
    h.run();
    assert_eq!(h.state().drawing.view.trace, None);
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(status.as_deref(), Some("Stopped tracing"));
    // Started by the command: the sheet before the one shown.
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::TracePreviousSheet);
    h.run();
    assert_eq!(h.state().traced_sheet(), Some(one));
    assert!(crate::commands::When::Tracing.holds(h.state_mut()));
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::StopTracing);
    h.run();
    assert_eq!(h.state().drawing.view.trace, None);
    assert!(h.state().drawing.trace_cache.is_none());

    // A traced sheet that is deleted is traced no longer.
    h.state_mut().trace_sheet(one);
    h.run();
    h.state_mut().delete_sheet(one);
    h.run();
    assert_eq!(h.state().drawing.view.trace, None);
    assert!(h.state().drawing.trace_cache.is_none());
    // None of it was an undo step but the delete.
    assert_eq!(undo_depth(&h), depth + 1);
}

/// The header of the panel's `list`, which folds it (the tab of the same name is above).
fn list_header(h: &Harness<'_, DriftApp>, list: &str) -> egui::Rect {
    let named = h.get_all_by_label(list).map(|n| n.rect());
    named.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap()
}

fn click_list_header(h: &mut Harness<'_, DriftApp>, list: &str) {
    let at = list_header(h, list).left_center() + egui::vec2(8.0, 0.0);
    click_at(h, at);
}

#[test]
fn a_long_sheets_list_folds_away_for_the_views_and_the_views_for_it() {
    let Some(mut h) = harness_sized(1440.0, 900.0) else {
        return;
    };
    let views = loose_views(&mut h, &["North elevation", "South elevation"]);
    for _ in 0..40 {
        h.state_mut().add_sheet();
    }
    h.state_mut().show_sheet(None);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let bottom = h.ctx.content_rect().bottom();
    assert!(
        h.query_by_label("North elevation")
            .is_none_or(|n| n.rect().top() > bottom),
        "forty sheets push the views out of sight"
    );
    let doc = &h.state().drawing.editor.doc;
    let first = crate::app::sheet_editor::sheet_label(doc.sheets().next().unwrap().1);
    let rows = h.query_all_by_label(&first).count();
    click_list_header(&mut h, "Sheets");
    assert_eq!(h.query_all_by_label(&first).count(), rows - 1, "its row");
    assert!(listed(&h, "South elevation").y < bottom, "in sight");

    // Two picked, then folded away: they are let go of, so Delete can't take what isn't
    // listed, and the drawing's picked view stays.
    let at = listed(&h, "North elevation");
    click_at(&mut h, at);
    let at = listed(&h, "South elevation");
    click_with(&mut h, at, EguiModifiers::COMMAND);
    assert!(h.state().listed_views_picked().is_some());
    click_list_header(&mut h, "Views");
    assert!(h.query_by_label("North elevation").is_none(), "folded");
    assert!(h.state().listed_views_picked().is_none());
    assert_eq!(h.state().drawing.picked_view, Some(views[1]));
    // Opened again, it is still what is picked.
    click_list_header(&mut h, "Views");
    assert_eq!(h.state().drawing.picked_view, Some(views[1]));
    assert_eq!(selected_rows(&h, "South elevation"), 1);
}

#[test]
fn a_floating_stack_counts_the_row_over_the_sheets_lists() {
    let Some(mut h) = harness() else { return };
    h.state_mut().new_sheet();
    let layout = &mut h.state_mut().layout;
    layout.move_to(Panel::Sheets, crate::dock::Place::Float, None);
    layout.stack(Panel::Parameters, Panel::Sheets, true);
    // (A window appearing animates for a few frames.)
    h.run_steps(8);
    // The stack shares its height by what each holds: with room for all of the Sheets
    // panel, it isn't cut short by the row that stays put.
    let held = h.state().panel_height_held(Panel::Sheets);
    let first = h.get_by_label("New sheet").rect().top();
    let last = list_header(&h, "Views").bottom();
    assert!(
        held >= last - first,
        "holds {held}, {first} to {last} drawn"
    );
}
