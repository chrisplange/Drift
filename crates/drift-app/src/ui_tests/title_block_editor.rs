//! The title block template editor (#846): opened from Sheet setup, items picked and dragged in
//! its preview, added and deleted, and the result applied as one undo step or let go.

use super::*;
use drift_core::title_template::edit::ItemKind;
use drift_core::{SheetId, TemplateDraw, TitleBlock, TitleBlockTemplate};

/// A sheet with title block `style`, its editor opened with the button in Sheet setup.
fn editing(style: TitleBlock, w: f32, h: f32) -> Option<(Harness<'static, DriftApp>, SheetId)> {
    let mut h = harness_sized(w, h)?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    let id = h.state_mut().add_sheet();
    let mut sheet = h.state().drawing.editor.doc.sheet(id).unwrap().clone();
    sheet.set_title_block(style);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_sheet(id, sheet);
    ed.commit("Style");
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, id);
    h.run();
    h.run();
    h.get_by_label("Edit…").click();
    h.run();
    h.run();
    assert!(h.state().drawing.title_block_editor.is_some());
    Some((h, id))
}

fn template(h: &Harness<'_, DriftApp>) -> TitleBlockTemplate {
    let e = h.state().drawing.title_block_editor.as_ref();
    e.expect("the editor").template.clone()
}

fn picked(h: &Harness<'_, DriftApp>) -> Option<usize> {
    let e = h.state().drawing.title_block_editor.as_ref();
    e.expect("the editor").picked
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// Where a place in a corner block (mm from its corner) is on the screen.
fn at(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    let all = h.get_by_label("Title block preview").rect();
    let size = template(h).size + DVec2::splat(8.0);
    let px = (all.width() / size.x as f32).min(all.height() / size.y as f32);
    let page =
        egui::Rect::from_center_size(all.center(), egui::vec2(size.x as f32, size.y as f32) * px);
    Pos2::new(
        page.left() + (p.x + 4.0) as f32 * px,
        page.bottom() - (p.y + 4.0) as f32 * px,
    )
}

fn drag(h: &mut Harness<'_, DriftApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    h.hover_at(from + (to - from) * 0.5);
    h.run();
    h.hover_at(to);
    h.run();
    button(h, to, false);
    h.run();
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    button(h, at, false);
    h.run();
    h.run();
}

fn press(h: &mut Harness<'_, DriftApp>, label: &str) {
    h.get_by_label(label).click();
    h.run();
    h.run();
}

/// Add an item from the editor's menu (the last of that name: the tool rail has a Line too).
fn add(h: &mut Harness<'_, DriftApp>, kind: ItemKind) {
    press(h, "Add");
    h.get_all_by_label(kind.label()).last().unwrap().click();
    h.run();
    h.run();
}

/// The first item of `kind`.
fn first(t: &TitleBlockTemplate, kind: ItemKind) -> usize {
    let found = t.items.iter().position(|i| i.draw.kind() == kind);
    found.expect("an item of the kind")
}

#[test]
fn a_built_in_block_is_edited_and_applied_as_one_undo_step() {
    let Some((mut h, id)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    save_png("drift_ui_title_block_editor.png", &mut h);
    let before = depth(&h);
    let was = template(&h);
    // A click picks the cell; it isn't moved.
    let cell = first(&was, ItemKind::Cell);
    let (min, max) = was.items[cell].draw.corners().unwrap();
    let to = at(&h, min + (max - min) * 0.25);
    click(&mut h, to);
    assert_eq!(picked(&h), Some(cell));
    assert_eq!(template(&h), was);
    save_png("drift_ui_title_block_editor_cell.png", &mut h);
    // A drag moves it, by half millimetres or to an edge near by.
    let (from, to) = (
        at(&h, min + DVec2::new(8.0, 4.0)),
        at(&h, min + DVec2::new(28.0, 4.0)),
    );
    drag(&mut h, from, to);
    let (now, far) = template(&h).items[cell].draw.corners().unwrap();
    assert!((now.x - min.x - 20.0).abs() < 2.0, "{min} to {now}");
    assert_eq!(now.y, min.y, "a level drag stays level");
    assert!(
        (far - now - (max - min)).length() < 1e-9,
        "its size is kept"
    );
    // Its right side dragged makes it wider.
    let side = DVec2::new(far.x, (now.y + far.y) / 2.0);
    let (from, to) = (at(&h, side), at(&h, side + DVec2::new(31.3, 0.0)));
    drag(&mut h, from, to);
    let (left, wide) = template(&h).items[cell].draw.corners().unwrap();
    assert_eq!(left, now);
    assert!((wide.x - far.x - 31.3).abs() < 2.0, "{far} to {wide}");
    // Nothing is on the sheet yet; Apply puts it there in one step.
    assert_eq!(depth(&h), before);
    let edited = template(&h);
    press(&mut h, "Apply");
    assert!(h.state().drawing.title_block_editor.is_none());
    assert_eq!(depth(&h), before + 1);
    let on = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.sheet(id).unwrap().clone();
    assert_eq!(on(&h).template(), Some(&edited));
    h.state_mut().step_history(true);
    assert!(on(&h).template().is_none());
    assert_eq!(on(&h).title_block, TitleBlock::Iso);
}

#[test]
fn items_are_added_reordered_and_deleted_with_an_undo_of_its_own() {
    let Some((mut h, _)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    assert!(was.items.is_empty() && !was.has_block());
    for (n, kind) in ItemKind::ALL.into_iter().enumerate() {
        add(&mut h, kind);
        let t = template(&h);
        assert!(t.has_block());
        assert_eq!(t.items.len(), n + 1);
        assert_eq!(t.items[n].draw.kind(), kind);
        assert_eq!(picked(&h), Some(n));
    }
    save_png("drift_ui_title_block_editor_added.png", &mut h);
    // What was made is a file that reads back the same.
    let text = drift_io::title_blocks::save_title_block(&template(&h), None);
    let (back, _) = drift_io::title_blocks::load_title_block(&text).unwrap();
    assert_eq!(back, template(&h));
    press(&mut h, "Move up");
    assert_eq!(picked(&h), Some(6));
    assert_eq!(template(&h).items[6].draw.kind(), ItemKind::Logo);
    press(&mut h, "Duplicate");
    assert_eq!(template(&h).items.len(), 9);
    press(&mut h, "Delete");
    assert_eq!(template(&h).items.len(), 8);
    assert_eq!(picked(&h), None);
    // Its own undo goes back a step at a time, to the start, and forward again.
    let made = template(&h);
    press(&mut h, "Undo");
    assert_eq!(template(&h).items.len(), 9);
    for _ in 0..10 {
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        h.run();
    }
    assert_eq!(template(&h), was);
    for _ in 0..11 {
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Y);
        h.run();
    }
    assert_eq!(template(&h), made);
}

#[test]
fn the_keys_nudge_and_delete_the_picked_item_not_the_drawing() {
    let Some((mut h, _)) = editing(TitleBlock::Ansi, 1280.0, 800.0) else {
        return;
    };
    let entities = h.state().drawing.editor.doc.iter().count();
    let was = template(&h);
    let cell = first(&was, ItemKind::Cell);
    let (min, max) = was.items[cell].draw.corners().unwrap();
    let to = at(&h, min + (max - min) * 0.25);
    click(&mut h, to);
    h.key_press(Key::ArrowRight);
    h.run();
    h.key_press(Key::ArrowUp);
    h.run();
    let now = template(&h).items[cell].draw.corners().unwrap().0;
    assert!((now - min - DVec2::splat(0.5)).length() < 1e-9);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(template(&h).items.len(), was.items.len() - 1);
    assert_eq!(h.state().drawing.editor.doc.iter().count(), entities);
}

#[test]
fn closing_with_changes_asks_and_cancel_changes_nothing() {
    let Some((mut h, id)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    let before = depth(&h);
    add(&mut h, ItemKind::Line);
    let edited = template(&h);
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.query_by_label("Keep editing").is_some());
    save_png("drift_ui_title_block_editor_discard.png", &mut h);
    press(&mut h, "Keep editing");
    assert_eq!(template(&h), edited);
    press(&mut h, "Cancel");
    assert!(h.state().drawing.title_block_editor.is_none());
    assert_eq!(depth(&h), before);
    let sheet = h.state().drawing.editor.doc.sheet(id).unwrap();
    assert!(sheet.template().is_none());
    // With nothing changed, Esc closes it, and Apply makes no step.
    for apply in [false, true] {
        press(&mut h, "Edit…");
        if apply {
            press(&mut h, "Apply");
        } else {
            h.key_press(Key::Escape);
            h.run();
        }
        assert!(h.state().drawing.title_block_editor.is_none());
        assert!(h.state().show_sheet_setup);
        assert_eq!(depth(&h), before);
    }
}

#[test]
fn a_strip_is_shown_on_other_paper_and_fields_go_in_at_the_caret() {
    let Some((mut h, _)) = editing(TitleBlock::Modern, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    assert!(was.stretch);
    save_png("drift_ui_title_block_editor_strip.png", &mut h);
    // (Sheet setup behind it has the sheet's own size.)
    let sizes = h.get_all_by_value("A3 (297 × 420 mm)");
    sizes.last().unwrap().click();
    h.run();
    press(&mut h, "A1 (594 × 841 mm)");
    save_png("drift_ui_title_block_editor_strip_a1.png", &mut h);
    press(&mut h, "Sheet");
    save_png("drift_ui_title_block_editor_sheet.png", &mut h);
    press(&mut h, "4×");
    save_png("drift_ui_title_block_editor_4x.png", &mut h);
    assert_eq!(template(&h), was, "looking changes nothing");
    // The logo's box takes clicks only where there is a logo: without one the title is there.
    let logo = first(&was, ItemKind::Logo);
    h.get_by_label("Logo").scroll_to_me();
    h.run();
    press(&mut h, "Logo");
    assert_eq!(picked(&h), Some(logo));
    let absent =
        |h: &Harness<'_, DriftApp>| h.query_by_label_contains("Not drawn as shown").is_some();
    assert!(absent(&h));
    // (The box over the preview, not the item's own setting of that name.)
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "With a logo")
        .click();
    h.run();
    h.run();
    assert!(!absent(&h));
    save_png("drift_ui_title_block_editor_logo.png", &mut h);
    add(&mut h, ItemKind::Text);
    press(&mut h, "Insert field in text");
    save_png("drift_ui_title_block_editor_tokens.png", &mut h);
    press(&mut h, "The drawing number {number}");
    let t = template(&h);
    let TemplateDraw::Text { text, .. } = &t.items.last().unwrap().draw else {
        panic!("a text")
    };
    assert_eq!(text, "Text{number}");
}

#[test]
fn the_editor_fits_a_small_window() {
    let Some((mut h, _)) = editing(TitleBlock::Modern, 800.0, 600.0) else {
        return;
    };
    let apply = h.get_by_label("Apply").rect();
    let screen = h.ctx.content_rect();
    save_png("drift_ui_title_block_editor_small.png", &mut h);
    assert!(screen.contains_rect(apply), "{apply} in {screen}");
}
