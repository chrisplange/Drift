//! Sheets: add one, set its title block, give it a logo, see the model in its view, and print
//! and export it.

use super::*;
use crate::ui_tests::import::LOGO_SVG;

/// A rectangle drawn, then a sheet added from the Sheets panel, its settings in the Inspector.
fn a_sheet(h: &mut Harness<'_, DriftApp>) -> drift_core::SheetId {
    view(h, DVec2::new(-10.0, -10.0), DVec2::new(130.0, 90.0));
    rectangle(h, DVec2::ZERO, DVec2::new(120.0, 80.0), Fill::Solid);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(h);
    h.run();
    h.run();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.state().current_sheet().expect("a sheet")
}

/// What a sheet's page draws outside its frame and title block.
fn drawn(h: &mut Harness<'_, DriftApp>, page: usize) -> usize {
    let painter = painter(h);
    let pages = h.state_mut().pages(&painter);
    pages[page]
        .items
        .iter()
        .filter(|i| i.layer != drift_draft::sheet::FRAME_LAYER)
        .count()
}

/// #245: Export PDF with no sheets asks how to place the drawing: 1:1, labelled with its page
/// size, or fitted to A3 and labelled with the scale that gives. At 1:1 a 120 x 80 mm plate's
/// 120 mm side measures 120 mm, on a page of the plate plus a 5 mm margin; fitted, it is
/// today's A3 sheet. Cancel and Esc close the prompt, exporting nothing; Print asks the same.
/// A drawing whose 1:1 page is bigger than A0 has Fit chosen to start with.
#[test]
fn smoke_pdf_with_no_sheets_asks_and_prints_at_true_scale() {
    use crate::app::sheets_ui::Output;
    use crate::output::{PdfPlacement, pdf_page_and_lines, pdf_page_and_longest_line};
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(130.0, 90.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(120.0, 80.0), Fill::No);
    assert!(h.state().drawing.editor.doc.sheets().next().is_none());
    let open = |h: &mut Harness<'_, DriftApp>| {
        open_menu(h, "File");
        h.get_by_label_contains("Export").click();
        h.run();
        h.get_by_label("PDF…").click();
        h.run();
        h.run();
    };
    let kind = |h: &Harness<'_, DriftApp>| h.state().pdf_place_dialog.as_ref().map(|p| p.kind);
    let choice = |h: &Harness<'_, DriftApp>| h.state().pdf_place_dialog.as_ref().map(|p| p.choice);
    let labels = |h: &Harness<'_, DriftApp>| {
        let p = h.state().pdf_place_dialog.as_ref().expect("the prompt");
        (h.state().true_scale_label(p.page), p.fit.clone())
    };
    // File → Export → PDF… asks first, 1:1 chosen.
    open(&mut h);
    assert_eq!(kind(&h), Some(Output::Pdf), "PDF with no sheets asks");
    assert!(h.query_by_label("Export…").is_some());
    let (one, fit) = labels(&h);
    assert_eq!(one, "1:1 on a 130 x 90 mm page");
    assert!(fit.starts_with("Fit to A3 (1:"), "{fit}");
    assert!(h.query_by_label(&one).is_some() && h.query_by_label(&fit).is_some());
    assert_eq!(choice(&h), Some(PdfPlacement::TrueScale));
    h.get_by_label(&fit).click();
    h.run();
    assert_eq!(choice(&h), Some(PdfPlacement::Fit));
    h.get_by_label(&one).click();
    h.run();
    assert_eq!(choice(&h), Some(PdfPlacement::TrueScale));
    save_png("drift_smoke_pdf_placement.png", &mut h);
    // Cancel, and Esc, close it with nothing exported (no save dialog opened).
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(kind(&h), None, "Cancel closes it");
    assert!(!h.state().files.picker_open(), "nothing exported");
    open(&mut h);
    assert_eq!(kind(&h), Some(Output::Pdf));
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(kind(&h), None, "Esc closes it");
    assert!(!h.state().files.picker_open(), "nothing exported");
    // Print (Ctrl+P) asks the same; Cancel prints nothing.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::P);
    h.run();
    h.run();
    assert_eq!(kind(&h), Some(Output::Print));
    assert!(h.query_by_label("Print…").is_some());
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(kind(&h), None);
    assert!(!h.state().files.picker_open());
    // What each choice writes. 1:1: the plate at full size on a page of its own size.
    let painter = painter(&h);
    let pdf = h
        .state_mut()
        .placed_pdf_bytes(&painter, PdfPlacement::TrueScale);
    let (page, longest) = pdf_page_and_longest_line(&pdf);
    assert!(
        (longest - 120.0).abs() < 0.01,
        "the 120 mm side: {longest} mm"
    );
    assert!(
        (page.x - 130.0).abs() < 1.0 && (page.y - 90.0).abs() < 1.0,
        "the plate plus 5 mm all round: {page}"
    );
    // Fit, as before: an A3 sheet at the scale its label gives (1:1 for so small a plate).
    assert_eq!(fit, "Fit to A3 (1:1)");
    let fitted = h.state_mut().placed_pdf_bytes(&painter, PdfPlacement::Fit);
    let (page, lines) = pdf_page_and_lines(&fitted);
    assert!(
        (page.x - 420.0).abs() < 0.1 && (page.y - 297.0).abs() < 0.1,
        "A3: {page}"
    );
    assert!(
        lines.iter().any(|l| (l - 120.0).abs() < 0.01),
        "the 120 mm side at 1:1 on the sheet: {lines:?}"
    );
    // A drawing too big for A0 at 1:1 starts on Fit (1:1 is still there to pick).
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::new(0.0, 0.0));
        let b = ed.doc.add_point(DVec2::new(2000.0, 0.0));
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
    }
    h.run();
    open(&mut h);
    let (one, fit) = labels(&h);
    assert!(one.starts_with("1:1 on a 2010 x "), "{one}");
    assert!(fit.starts_with("Fit to A3 (1:"), "{fit}");
    assert_eq!(choice(&h), Some(PdfPlacement::Fit), "bigger than A0: Fit");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(kind(&h), None);
}

#[test]
fn smoke_sheet_with_a_view_title_block_and_export() {
    let Some(mut h) = harness() else { return };
    let id = a_sheet(&mut h);
    // A view of the model on it, which the page draws.
    assert_eq!(placed(&h, id).len(), 1, "a view of the model");
    assert!(drawn(&mut h, 0) > 0, "the rectangle is on the page");
    // The title block, from its menu in Sheet setup, opened from the Inspector.
    h.get_by_label("Sheet setup…").click();
    h.run();
    h.get_by_value("Modern").click();
    h.run();
    h.get_by_label("Border only").click();
    h.run();
    let sheet = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.sheet(id).unwrap().clone();
    assert_eq!(sheet(&h).title_block, drift_core::TitleBlock::Border);
    h.state_mut().undo();
    h.run();
    assert_eq!(sheet(&h).title_block, drift_core::TitleBlock::Modern);
    save_png("drift_smoke_sheet.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup, "Esc closes it");
    // PDF and SVG of it (what print sends to the viewer is the PDF).
    let painter = painter(&h);
    let pdf = h.state_mut().pdf_bytes(&painter);
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.starts_with("%PDF-1.6"));
    assert!(
        text.contains("/MediaBox [0 0 1190.551 841.89]"),
        "A3 landscape"
    );
    let svg = h.state_mut().svg_text(&painter);
    assert!(svg.contains(r#"width="420mm" height="297mm""#));
    // With two sheets, Print asks which first; Cancel prints nothing.
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    h.run();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::P);
    h.run();
    h.run();
    assert!(
        h.state().drawing.output_dialog.is_some(),
        "Print asks for the sheets"
    );
    // (The dialog's own Print…; the Sheets panel has none: Print is in the File menu.)
    assert_eq!(h.get_all_by_label("Print…").count(), 1);
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().drawing.output_dialog.is_none());
}

/// #151: an SVG chosen with Drawing settings → Project → Logo → Choose SVG… is the logo, not a
/// drawing to import.
#[test]
fn smoke_sheet_logo_chosen_as_svg_is_the_logo() {
    let Some(mut h) = harness() else { return };
    a_sheet(&mut h);
    let entities = h.state().drawing.editor.doc.iter().count();
    h.state_mut().show_drawing_settings = true;
    h.run();
    h.get_by_label("Choose SVG…").click();
    h.run();
    // (The file dialog is the system's: hand over the file it would.)
    let path = temp_file("logo", "logo.svg", LOGO_SVG.as_bytes());
    h.state().files.open_path(&path);
    h.run_steps(3);
    let app = h.state();
    assert!(app.pending_import.is_none(), "no import dialog");
    assert!(!app.drawing.editor.doc.logo().is_empty(), "it is the logo");
    assert_eq!(
        app.drawing.editor.doc.iter().count(),
        entities,
        "nothing drawn"
    );
    assert!(h.query_by_label("Replace…").is_some());
    // Said, with that new drawings start with it too (#429).
    assert_eq!(
        h.state().status.as_ref().map(|s| s.text.as_str()),
        Some("logo.svg is now the title block logo, for new drawings too")
    );
    save_png("drift_smoke_sheet_logo.png", &mut h);
    let _ = std::fs::remove_file(&path);
}

/// #208: right-click on a picked view offers its actions. In the model: Delete view…, which
/// asks first (it is on a sheet) and is one undo step; on the sheet: Remove from sheet.
#[test]
fn smoke_sheet_view_right_click_menu() {
    let Some(mut h) = harness() else { return };
    let sheet = a_sheet(&mut h);
    let (view, _) = h.state().drawing.editor.doc.views().next().expect("a view");
    let view_count = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.views().count();

    // On the sheet: right-click the view, Remove from sheet; it stays in the model.
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    let centre = h.state().drawing.view.canvas_rect.center();
    right_click(&mut h, centre);
    // (The Inspector has a Remove from sheet button too: the menu's is by the pointer.)
    h.get_all_by_label("Remove from sheet")
        .min_by_key(|n| (n.rect().left_top() - centre).length() as i32)
        .unwrap()
        .click();
    h.run();
    assert!(placed(&h, sheet).is_empty(), "off the sheet");
    assert_eq!(view_count(&h), 1, "still in the model");
    h.state_mut().undo();
    h.run();
    assert_eq!(placed(&h, sheet).len(), 1, "undo puts it back");

    // In the model: pick the view's crop, right-click, Delete view…, and confirm.
    h.state_mut().drawing.view.sheet_preview = false;
    h.state_mut().zoom_to_view(view);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.picked_view, Some(view));
    let corner = h.state().drawing.view.canvas_rect.left_top() + egui::vec2(40.0, 40.0);
    right_click(&mut h, corner);
    save_png("drift_smoke_view_menu.png", &mut h);
    h.get_by_label("Delete view…").click();
    h.run();
    assert_eq!(view_count(&h), 1, "on a sheet, it asks first");
    h.get_by_label("Delete view").click();
    h.run();
    assert_eq!(view_count(&h), 0, "the view is gone");
    assert!(placed(&h, sheet).is_empty(), "and off its sheet");
    h.state_mut().undo();
    h.run();
    assert_eq!(view_count(&h), 1, "one undo brings it back");
    assert_eq!(placed(&h, sheet).len(), 1, "on its sheet");
}

/// #228: views on a sheet picked together (Shift-click, a box, Select all) move together,
/// keeping their places relative to each other, in one undo step; arrows nudge them all.
#[test]
fn smoke_sheet_several_views_move_together() {
    let Some(mut h) = harness() else { return };
    let id = a_sheet(&mut h);
    // Two small views of a corner of the rectangle, side by side.
    for (name, at) in [
        ("A", DVec2::new(90.0, 200.0)),
        ("B", DVec2::new(170.0, 200.0)),
    ] {
        let view = {
            let ed = &mut h.state_mut().drawing.editor;
            ed.doc.begin();
            let crop = drift_core::Bounds {
                min: DVec2::ZERO,
                max: DVec2::new(40.0, 30.0),
            };
            let v = ed.doc.add_view(drift_core::View::new(name, crop, 1.0));
            ed.commit("View");
            v
        };
        h.state_mut().place_view(id, view, Some(at));
    }
    h.state_mut().show_sheet(Some(id));
    h.run();
    h.run();
    let first = placed(&h, id);
    assert_eq!(first.len(), 3);
    let on_screen = |h: &Harness<'_, DriftApp>, i: usize| {
        let app = h.state();
        let at = placed(h, id)[i].frame.at;
        app.paper_to_preview(app.drawing.view.canvas_rect, at)
    };
    // A click on A, Shift-click on B: both picked.
    let a = on_screen(&h, 1);
    click_with(&mut h, a, EguiModifiers::NONE);
    let b = on_screen(&h, 2);
    click_with(&mut h, b, EguiModifiers::SHIFT);
    let picked = |h: &Harness<'_, DriftApp>| {
        let app = h.state();
        app.picked_views(app.drawing.editor.doc.sheet(id).unwrap())
    };
    assert_eq!(picked(&h), [1, 2].into());
    assert!(
        h.query_by_label("2 views").is_some(),
        "the Inspector says so"
    );
    // A drag of A takes B along (Ctrl: no lining up, so the offset is the pointer's).
    let to = a + egui::vec2(-40.0, 30.0);
    h.event(Event::ModifiersChanged(EguiModifiers::COMMAND));
    drag_steps(&mut h, a, to, 6, None);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    let now = placed(&h, id);
    let moved = now[1].frame.at - first[1].frame.at;
    assert!(moved.length() > 5.0, "A moved: {moved:?}");
    assert!(
        (now[2].frame.at - first[2].frame.at - moved).length() < 1e-9,
        "B moved as far"
    );
    assert_eq!(now[0].frame, first[0].frame, "the other view stays");
    assert_eq!(picked(&h), [1, 2].into(), "still both picked");
    // The arrow keys nudge both.
    h.key_press(Key::ArrowRight);
    h.run();
    let nudged = placed(&h, id);
    for i in [1, 2] {
        assert_eq!(nudged[i].frame.at, now[i].frame.at + DVec2::X);
    }
    // One undo for the nudge, one for the drag.
    undo(&mut h);
    undo(&mut h);
    assert_eq!(placed(&h, id), first);
    // A box from the paper's corner round both picks them; Select all picks every view.
    h.key_press(Key::Escape);
    h.run();
    assert!(picked(&h).is_empty());
    let (a, b) = (on_screen(&h, 1), on_screen(&h, 2));
    let rect = h.state().drawing.view.canvas_rect;
    let from = egui::pos2(a.x - 60.0, a.y - 60.0).max(rect.min + egui::vec2(4.0, 4.0));
    drag_steps(&mut h, from, b + egui::vec2(60.0, 60.0), 4, None);
    assert_eq!(picked(&h), [1, 2].into(), "the box");
    // #614: with Ctrl, a box over B (and not A) lets it go, then picks it again; Shift only
    // adds; a plain one replaces.
    let mid = f32::midpoint(a.x, b.x);
    let round_b = [egui::pos2(mid, b.y - 60.0), b + egui::vec2(60.0, 60.0)];
    let mut boxed = |m: EguiModifiers, from: Pos2, to: Pos2| {
        h.event(Event::ModifiersChanged(m));
        drag_steps(&mut h, from, to, 4, None);
        h.event(Event::ModifiersChanged(EguiModifiers::NONE));
        h.run();
        picked(&h)
    };
    let [lo, hi] = round_b;
    assert_eq!(boxed(EguiModifiers::COMMAND, lo, hi), [1].into());
    assert_eq!(boxed(EguiModifiers::COMMAND, lo, hi), [1, 2].into());
    assert_eq!(boxed(EguiModifiers::SHIFT, lo, hi), [1, 2].into());
    assert_eq!(boxed(EguiModifiers::NONE, lo, hi), [2].into());
    assert_eq!(
        boxed(EguiModifiers::COMMAND, from, hi),
        [1].into(),
        "B let go, A picked"
    );
    assert_eq!(
        boxed(EguiModifiers::COMMAND, from, hi),
        [2].into(),
        "and back"
    );
    // A crossing box (from above B to its middle) touches the view that fills the paper
    // too: it and B swap, and swap back.
    let above = egui::pos2(hi.x, lo.y);
    let into = egui::pos2(mid, b.y);
    assert_eq!(boxed(EguiModifiers::COMMAND, above, into), [0].into());
    assert_eq!(boxed(EguiModifiers::COMMAND, above, into), [2].into());
    assert_eq!(
        boxed(EguiModifiers::COMMAND, lo, hi),
        [].into(),
        "none left"
    );
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    assert_eq!(picked(&h), [0, 1, 2].into(), "Select all");
}

/// A new sheet starts empty: no view is made or placed. The Inspector offers one for the whole
/// drawing, and one undo takes it off again.
#[test]
fn smoke_sheet_a_new_sheet_is_empty() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(130.0, 90.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(120.0, 80.0), Fill::Solid);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    h.run();
    h.run();
    let id = h.state().current_sheet().expect("a sheet");
    assert!(placed(&h, id).is_empty(), "nothing on it");
    assert_eq!(
        h.state().drawing.editor.doc.views().count(),
        0,
        "no view made"
    );
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.get_by_label("Add a view of the whole drawing").click();
    h.run();
    h.run();
    assert_eq!(placed(&h, id).len(), 1);
    undo(&mut h);
    assert!(placed(&h, id).is_empty());
}

/// #263: the Views list's names (and their detail lines) start at the left of their rows,
/// whatever their length, as in the other lists.
#[test]
fn smoke_sheet_views_list_is_left_justified() {
    let Some(mut h) = harness() else { return };
    let id = a_sheet(&mut h);
    {
        let ed = &mut h.state_mut().drawing.editor;
        let first = placed_first(ed, id);
        ed.doc.begin();
        let mut long = ed.doc.view(first).unwrap().clone();
        long.name = "A view with a much longer name".into();
        ed.doc.add_view(long);
        ed.commit("Another view");
    }
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    let names: Vec<String> = h
        .state()
        .drawing
        .editor
        .doc
        .views()
        .map(|(_, v)| v.title().to_owned())
        .collect();
    assert_eq!(names.len(), 2);
    for name in &names {
        let row = h
            .get_all_by_label_contains(name)
            .find(|n| {
                use egui_kittest::kittest::NodeT as _;
                n.accesskit_node().role() == egui::accesskit::Role::Button
            })
            .unwrap_or_else(|| panic!("the row of {name}"))
            .rect();
        let text_left = h
            .output()
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text.starts_with(name.as_str()) => {
                    Some(t.pos.x + t.galley.rect.min.x)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("the text of {name}"));
        // (After the view glyph; under a sheet, a step in, below the sheet's name.)
        assert!(
            text_left > row.left() && text_left - row.left() < 80.0,
            "{name}: text at {text_left}, row from {}",
            row.left()
        );
    }
}

fn placed_first(ed: &drift_edit::editor::Editor, id: drift_core::SheetId) -> drift_core::ViewId {
    ed.doc.sheet(id).unwrap().viewports[0].view
}

/// A sheet showing the model while a block is edited in place draws the block once, as it
/// now stands; the drawing it's made from is made again only when the model's geometry
/// changes, not on every change to the sheet.
#[test]
fn smoke_sheet_preview_during_a_block_edit() {
    let Some(mut h) = harness() else { return };
    let sheet = a_sheet(&mut h);
    // The rectangle made a block, edited in place, with a line drawn in it.
    h.state_mut().show_sheet(None);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .collect();
        let copy = ed.make_block("Box").unwrap();
        ed.edit_block(copy);
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(DVec2::new(10.0, 10.0)),
            ed.doc.add_point(DVec2::new(50.0, 10.0)),
        );
        ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
    }
    h.run();
    let made = |h: &Harness<'_, DriftApp>| h.state().drawing.finished_previews_made;
    let start = made(&h);
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    h.run();
    assert_eq!(made(&h), start + 1, "made once for the preview");
    let page = |h: &mut Harness<'_, DriftApp>| {
        let painter = painter(h);
        h.state_mut().pages(&painter).remove(0)
    };
    let preview = |h: &Harness<'_, DriftApp>| h.state().drawing.preview_cache.clone().unwrap().2;
    assert_eq!(
        preview(&h),
        page(&mut h),
        "the preview is the page as it prints"
    );
    // A change to the sheet alone: the preview follows, the drawing isn't made again.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut s = ed.doc.sheet(sheet).unwrap().clone();
        s.fields.title = "Changed".into();
        ed.doc.begin();
        ed.doc.set_sheet(sheet, s);
        ed.commit("Title");
    }
    h.run();
    h.run();
    assert_eq!(
        made(&h),
        start + 1,
        "not made again for a change to the sheet"
    );
    assert_eq!(preview(&h), page(&mut h));
    // A change to the model (the line undone, still editing): not made again meanwhile;
    // shown again, the preview is the page.
    h.state_mut().drawing.editor.undo();
    h.state_mut().drawing.editor.undo();
    h.run();
    h.run();
    assert!(
        h.state().drawing.editor.block_edit.is_some(),
        "still editing"
    );
    assert_eq!(
        made(&h),
        start + 1,
        "not made again while the preview shows"
    );
    h.state_mut().show_sheet(None);
    h.run();
    h.state_mut().show_sheet(Some(sheet));
    h.run();
    h.run();
    assert_eq!(made(&h), start + 2, "made again once, shown again");
    assert_eq!(preview(&h), page(&mut h));
}

/// #425: what a click in the Sheets panel asks for (a new sheet, a sheet from the list) keeps
/// the Sheets panel in front; it used to swap the dock to the Inspector, hiding the list being
/// worked in. A view picked on the paper still brings the Inspector forward.
#[test]
fn smoke_sheet_panel_clicks_keep_it_in_front() {
    use crate::app::sheet_editor::sheet_label;
    let Some(mut h) = harness() else { return };
    let first = a_sheet(&mut h);
    let front = |h: &Harness<'_, DriftApp>| h.state().layout.active[1];
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.run();
    assert_eq!(
        h.state().current_sheet(),
        Some(first),
        "a new sheet stays off screen"
    );
    assert_eq!(front(&h), Some(Panel::Sheets), "New sheet keeps the list");
    let newest = h
        .state()
        .drawing
        .editor
        .doc
        .sheets()
        .last()
        .map(|(id, _)| id);
    h.state_mut().show_sheet(newest);
    h.run();
    h.run();
    let second = h.state().current_sheet().expect("the new sheet");
    assert_ne!(second, first);
    assert_eq!(front(&h), Some(Panel::Sheets), "New sheet keeps the list");
    // The first sheet, from the list (not its tab over the canvas).
    let label = sheet_label(h.state().drawing.editor.doc.sheet(first).unwrap());
    let canvas = h.state().drawing.view.canvas_rect;
    h.get_all_by_label(&label)
        .find(|n| n.rect().left() > canvas.right())
        .expect("the first sheet's row")
        .click();
    h.run();
    h.run();
    assert_eq!(h.state().current_sheet(), Some(first), "the row shows it");
    assert_eq!(front(&h), Some(Panel::Sheets), "and keeps the list");
    // A view picked on the paper: its settings come forward.
    let views = h
        .state()
        .drawing
        .editor
        .doc
        .placed_views(h.state().drawing.editor.doc.sheet(first).unwrap());
    let at = h.state().paper_to_preview(canvas, views[0].frame.at);
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    button(&h, at, false);
    h.run();
    h.run();
    assert_eq!(
        front(&h),
        Some(Panel::Inspector),
        "a view picked on the paper"
    );
}

/// #425: a placed view's settings are in one place, the Inspector: the view itself (its name,
/// scale, what it shows, the crop on the model canvas), then how this sheet shows it. The
/// Sheets panel's list keeps only what to do with a view.
#[test]
fn smoke_sheet_view_settings_in_one_place() {
    use crate::app::sheet_editor::SheetPick;
    let Some(mut h) = harness() else { return };
    let id = a_sheet(&mut h);
    let view = placed_first(&h.state().drawing.editor, id);
    {
        let app = h.state_mut();
        app.drawing.view.sheet_view = 0;
        app.drawing.picked_view = Some(view);
        app.drawing.view.sheet_pick = SheetPick::View;
    }
    h.run();
    h.run();
    for label in [
        "Name",
        "Scale",
        "Show crop",
        "Title",
        "Border",
        "View actions",
    ] {
        assert!(
            h.query_by_label(label).is_some(),
            "the Inspector has {label}"
        );
    }
    // All settings: no list of the sheet's views, no action buttons, no empty Referenced by
    // (the actions are in the title's menu).
    for label in [
        "Fit",
        "Fill drawing area",
        "Remove from sheet",
        "Views on this sheet",
        "No marks",
    ] {
        assert!(
            h.query_by_label_contains(label).is_none(),
            "{label} isn't in the view's Inspector"
        );
    }
    // Its two sections, painted headers: the view itself (name to crop), then this sheet's
    // (title and border).
    let header = |h: &Harness<'_, DriftApp>, title: &str| {
        h.output()
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.job.text.eq_ignore_ascii_case(title) => {
                    Some(t.pos.y)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("the {title} section"))
    };
    let y = |h: &Harness<'_, DriftApp>, label: &str| h.get_by_label(label).rect().top();
    let (view_at, sheet_at) = (header(&h, "View"), header(&h, "On this sheet"));
    assert!(view_at < y(&h, "Name") && y(&h, "Show crop") < sheet_at);
    assert!(sheet_at < y(&h, "Title") && sheet_at < y(&h, "Border"));
    save_png("drift_smoke_sheet_view_inspector.png", &mut h);
    // The crop's switch is the view's own, and undoes.
    let crop = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .doc
            .view(view)
            .unwrap()
            .crop_visible
    };
    let was = crop(&h);
    h.get_by_label("Show crop").click();
    h.run();
    h.run();
    assert_eq!(crop(&h), !was, "Crop sets the view's crop");
    h.state_mut().undo();
    h.run();
    assert_eq!(crop(&h), was);
    // The Sheets panel's Views list: the view picked, and no second set of fields.
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.picked_view, Some(view));
    for label in ["Name", "Scale", "Show crop"] {
        assert!(
            h.query_by_label(label).is_none(),
            "no {label} in the Sheets panel"
        );
    }
    // A view on no sheet has no Inspector yet: the list keeps its name and scale.
    let unplaced = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let copy = ed.doc.view(view).unwrap().clone();
        let id = ed.doc.add_view(copy);
        ed.commit("Another view");
        id
    };
    h.state_mut().drawing.picked_view = Some(unplaced);
    h.run();
    h.run();
    assert!(h.query_by_label("Name").is_some() && h.query_by_label("Scale").is_some());
}
