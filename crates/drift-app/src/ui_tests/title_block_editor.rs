//! The title block template editor (#846): opened from Sheet setup, items picked and dragged in
//! its preview, added and deleted, and the result applied as one undo step or let go.

use super::*;
use drift_core::title_template::edit::ItemKind;
use drift_core::{SheetId, TemplateDraw, TitleBlock, TitleBlockTemplate};
use egui::accesskit::Role;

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

/// Show the title block on paper `to`, from `from`. (Sheet setup behind the editor has the
/// sheet's own size, so the last menu of that name is the editor's.)
fn show_on(h: &mut Harness<'_, DriftApp>, from: &str, to: &str) {
    h.get_all_by_value(from).last().unwrap().click();
    h.run();
    press(h, to);
}

/// The controls of `role` on the editor's row named `row`, from the left.
fn on_row(h: &Harness<'_, DriftApp>, row: &str, role: Role) -> Vec<egui::Rect> {
    // (Sheet setup, behind, has rows of the same names: the settings are right of the list.)
    let left = h.get_by_label("Block and border").rect().right();
    let mut labels = h.query_all_by_label(row).map(|n| n.rect());
    let label = labels.rfind(|r| r.left() > left);
    let label = label.unwrap_or_else(|| panic!("the {row} row"));
    let mut found: Vec<egui::Rect> = h
        .query_all_by_role(role)
        .map(|n| n.rect())
        .filter(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
        .collect();
    found.sort_by(|a, b| a.left().total_cmp(&b.left()));
    found.dedup();
    found
}

/// Bring the row named `row` into view.
fn to_row(h: &mut Harness<'_, DriftApp>, row: &str) {
    let left = h.get_by_label("Block and border").rect().right();
    let last = h.query_all_by_label(row).rfind(|n| n.rect().left() > left);
    last.unwrap_or_else(|| panic!("the {row} row"))
        .scroll_to_me();
    h.run();
    h.run();
}

/// Type `text` over what is in the field at `field`.
fn type_over(h: &mut Harness<'_, DriftApp>, field: egui::Rect, text: &str) {
    click(h, field.center());
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.event(Event::Text(text.into()));
    h.run();
}

/// Type `text` into the number `n` along on the row named `row`, and press Enter.
fn type_number(h: &mut Harness<'_, DriftApp>, row: &str, n: usize, text: &str) {
    to_row(h, row);
    let field = on_row(h, row, Role::SpinButton)[n];
    type_over(h, field, text);
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

/// Type `text` into the text field on the row named `row`.
fn type_text(h: &mut Harness<'_, DriftApp>, row: &str, text: &str) {
    to_row(h, row);
    let field = on_row(h, row, Role::TextInput)[0];
    type_over(h, field, text);
}

/// Click `label`, on the editor's row named `row`.
fn pick_on_row(h: &mut Harness<'_, DriftApp>, row: &str, label: &str) {
    to_row(h, row);
    let left = h.get_by_label("Block and border").rect().right();
    let named = |h: &Harness<'_, DriftApp>, name: &str| -> Vec<egui::Rect> {
        let rects = h.query_all_by_label(name).map(|n| n.rect());
        rects.filter(|r| r.left() > left).collect()
    };
    let y = named(h, row).last().unwrap().center().y;
    let found = named(h, label);
    let to = found.iter().rfind(|r| (r.center().y - y).abs() < 8.0);
    let to = to.unwrap_or_else(|| panic!("{label} on {row}")).center();
    click(h, to);
}

/// Whether what is edited reads back the same from a file and in a drawing.
fn reads_back(h: &Harness<'_, DriftApp>) -> bool {
    let t = template(h);
    let text = drift_io::title_blocks::save_title_block(&t, None);
    drift_io::title_blocks::load_title_block(&text).is_ok_and(|(back, _)| back == t)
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
    assert!((now.x - min.x - 20.0).abs() < 1e-9, "{min} to {now}");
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
    assert!((wide.x - far.x - 31.5).abs() < 1e-9, "{far} to {wide}");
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
    show_on(&mut h, "A3 (297 × 420 mm)", "A1 (594 × 841 mm)");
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
    // With room for a few of the items and settings, not just the preview.
    let (first, add) = (
        h.get_by_label("Block and border").rect(),
        h.get_by_label("Add").rect(),
    );
    assert!(add.top() - first.top() > 120.0, "{first} to {add}");
    let apply = h.get_by_label("Apply").rect();
    let screen = h.ctx.content_rect();
    save_png("drift_ui_title_block_editor_small.png", &mut h);
    assert!(screen.contains_rect(apply), "{apply} in {screen}");
}

#[test]
fn a_box_typed_past_the_limits_still_saves() {
    let Some((mut h, id)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    for kind in [
        ItemKind::Box,
        ItemKind::Fill,
        ItemKind::Cell,
        ItemKind::Spot,
        ItemKind::Logo,
    ] {
        add(&mut h, kind);
        let i = picked(&h).unwrap();
        type_number(&mut h, "Size", 0, "20000");
        assert!(reads_back(&h), "{kind:?} by its width");
        type_number(&mut h, "Position", 1, "20000");
        assert!(reads_back(&h), "{kind:?} by its place");
        type_number(&mut h, "Position", 0, "-20000");
        assert!(reads_back(&h), "{kind:?} by its place");
        let (min, max) = template(&h).items[i].draw.corners().unwrap();
        assert!(max.cmpge(min).all(), "{min} to {max}");
    }
    // And the drawing it is on opens.
    press(&mut h, "Apply");
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(id).unwrap().clone();
    let text = drift_io::save(doc, &Default::default());
    let (back, _) = drift_io::load(&text).expect("the drawing opens");
    let same = back.sheets().any(|(_, s)| s.template() == sheet.template());
    assert!(same);
}

#[test]
fn the_settings_change_what_they_say() {
    let Some((mut h, _)) = editing(TitleBlock::Modern, 1280.0, 1000.0) else {
        return;
    };
    // The block and its border.
    type_text(&mut h, "Name", "Studio");
    type_number(&mut h, "Laid out at", 0, "390");
    type_number(&mut h, "Height", 0, "30");
    pick_on_row(&mut h, "Revisions", "Capitals");
    type_number(&mut h, "Left margin", 0, "20");
    type_number(&mut h, "Other sides", 0, "12");
    type_number(&mut h, "Pen", 0, "0.5");
    let t = template(&h);
    assert_eq!((t.name.as_str(), t.stretch), ("Studio", true));
    assert_eq!(t.size, DVec2::new(390.0, 30.0));
    assert_eq!(t.revisions, drift_core::RevisionTable::BoxedCaps);
    let b = t.border.unwrap();
    assert_eq!((b.left, b.margin, b.pen), (20.0, 12.0, 0.5));
    // A field, with every number of its own.
    add(&mut h, ItemKind::Field);
    type_text(&mut h, "Label", "Job");
    type_text(&mut h, "Value", "{project}");
    type_number(&mut h, "Position", 0, "11");
    type_number(&mut h, "Position", 1, "7");
    type_number(&mut h, "Height", 0, "3");
    type_number(&mut h, "Width", 0, "33");
    pick_on_row(&mut h, "Style", "Capitals");
    type_number(&mut h, "Tracking", 0, "0.1");
    pick_on_row(&mut h, "Keeps to", "Right");
    type_number(&mut h, "Shown from", 0, "200 mm");
    type_number(&mut h, "Shown below", 0, "500");
    pick_on_row(&mut h, "In drawings", "Without one");
    let t = template(&h);
    let item = t.items.last().unwrap();
    let want = drift_core::TemplateItem {
        draw: TemplateDraw::Field {
            at: DVec2::new(11.0, 7.0),
            label: "Job".into(),
            value: "{project}".into(),
            size: 3.0,
            width: 33.0,
            look: drift_core::TextLook {
                caps: true,
                tracking: 0.1,
                ..Default::default()
            },
            label_color: None,
        },
        pin: drift_core::Pin::Right,
        min_width: 200.0,
        max_width: 500.0,
        logo: Some(false),
    };
    assert_eq!(*item, want);
    // Back to any width, typed as it is shown.
    type_number(&mut h, "Shown below", 0, "Any width");
    assert_eq!(template(&h).items.last().unwrap().max_width, 0.0);
    // A line's ends.
    add(&mut h, ItemKind::Line);
    type_number(&mut h, "From", 1, "4");
    type_number(&mut h, "To", 0, "99");
    let TemplateDraw::Line { a, b, .. } = template(&h).items.last().unwrap().draw.clone() else {
        panic!("a line")
    };
    assert_eq!((a.y, b.x), (4.0, 99.0));
    // A click spot's text start goes with it.
    add(&mut h, ItemKind::Spot);
    let start = |h: &Harness<'_, DriftApp>| match template(h).items.last().unwrap().draw {
        TemplateDraw::Spot { min, at, .. } => (min, at),
        _ => panic!("a spot"),
    };
    let (min, at) = start(&h);
    type_number(&mut h, "Position", 0, "50");
    let (now, then) = start(&h);
    assert_eq!(now.x, 50.0);
    assert_eq!(then - now, at - min);
}

#[test]
fn a_number_clicked_into_and_left_is_not_a_change() {
    let Some((mut h, _)) = editing(TitleBlock::Ansi, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    // (Its cells lie at fractions of an inch, shown to three decimals.)
    let cell = was.items.iter().position(|i| {
        let x = i.draw.corners().map_or(0.0, |c| c.1.x);
        i.draw.kind() == ItemKind::Cell && (x * 1000.0 - (x * 1000.0).round()).abs() > 0.01
    });
    let (min, max) = was.items[cell.unwrap()].draw.corners().unwrap();
    let to = at(&h, (min + max) / 2.0);
    click(&mut h, to);
    for (row, n) in [("Position", 0), ("Position", 1), ("Size", 0), ("Size", 1)] {
        let field = on_row(&h, row, Role::SpinButton)[n];
        click(&mut h, field.center());
        h.key_press(Key::Enter);
        h.run();
    }
    assert_eq!(template(&h), was);
}

#[test]
fn edit_again_and_quitting_keep_unapplied_changes() {
    let Some((mut h, id)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    // It says which sheet it is for, over its preview.
    let preview = h.get_by_label("Title block preview").rect();
    let mut names = h.query_all_by_label("A-101  Sheet 1").map(|n| n.rect());
    assert!(names.any(|r| (r.left() - preview.left()).abs() < 4.0));
    drop(names);
    add(&mut h, ItemKind::Line);
    let edited = template(&h);
    // Edit… again: the same editor.
    h.state_mut().edit_title_block(id);
    h.run();
    assert_eq!(template(&h), edited);
    assert!(h.query_by_label("Keep editing").is_none());
    // For another sheet, it asks first.
    let other = h.state_mut().add_sheet();
    h.state_mut().show_sheet(Some(other));
    h.run();
    h.state_mut().edit_title_block(other);
    h.run();
    assert_eq!(template(&h), edited);
    press(&mut h, "Keep editing");
    // Quitting, with the drawing itself saved, asks too, and doesn't go on.
    let revision = h.state().drawing.editor.doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(revision);
    h.state_mut().request(crate::Pending::Quit);
    h.run();
    assert!(!h.state().quit_confirmed);
    assert_eq!(template(&h), edited);
    assert!(h.query_by_label("Keep editing").is_some());
    // Applied, it is on its own sheet, which is shown.
    press(&mut h, "Apply");
    assert_eq!(h.state().current_sheet(), Some(id));
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet(id).unwrap().template(), Some(&edited));
    assert!(doc.sheet(other).unwrap().template() != Some(&edited));
    // With nothing waiting, it quits.
    let revision = doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(revision);
    h.state_mut().request(crate::Pending::Quit);
    assert!(h.state().quit_confirmed);
}

#[test]
fn what_was_typed_is_a_step_of_its_own() {
    let Some((mut h, _)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Text);
    let text = |h: &Harness<'_, DriftApp>| match &template(h).items[0].draw {
        TemplateDraw::Text { text, .. } => text.clone(),
        _ => panic!("a text"),
    };
    type_text(&mut h, "Text", "HELLO");
    press(&mut h, "Delete");
    press(&mut h, "Undo");
    assert_eq!(text(&h), "HELLO", "only the deleting is undone");
    press(&mut h, "Undo");
    assert_eq!(text(&h), "Text");
    // A new item's field has nothing of an old one's to undo to.
    press(&mut h, "Redo");
    h.get_by_label("Text · HELLO").click();
    h.run();
    press(&mut h, "Delete");
    add(&mut h, ItemKind::Text);
    to_row(&mut h, "Text");
    let field = on_row(&h, "Text", Role::TextInput)[0];
    click(&mut h, field.center());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(text(&h), "Text");
    // Undoing a copy leaves the next item alone.
    add(&mut h, ItemKind::Line);
    h.get_by_label("Text · Text").click();
    h.run();
    press(&mut h, "Duplicate");
    press(&mut h, "Undo");
    assert!(picked(&h).is_none_or(|i| i == 0), "{:?}", picked(&h));
}

#[test]
fn an_item_picked_in_the_list_takes_the_keys() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    h.get_by_label("Cell · Company").click();
    h.run();
    h.run();
    let i = picked(&h).unwrap();
    h.key_press(Key::ArrowLeft);
    h.run();
    let x = |t: &TitleBlockTemplate| t.items[i].draw.corners().unwrap().0.x;
    assert_eq!(x(&template(&h)), x(&was) - 0.5);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(template(&h).items.len(), was.items.len() - 1);
}

#[test]
fn a_drag_snaps_to_its_neighbours_and_alt_lets_go() {
    let Some((mut h, _)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    // A box at a place off the half millimetre, and a line to bring to it.
    add(&mut h, ItemKind::Box);
    type_number(&mut h, "Position", 0, "100.3");
    type_number(&mut h, "Position", 1, "20.2");
    add(&mut h, ItemKind::Line);
    for (row, n, to) in [
        ("From", 0, "10"),
        ("From", 1, "5.2"),
        ("To", 0, "50"),
        ("To", 1, "5.2"),
    ] {
        type_number(&mut h, row, n, to);
    }
    let ends = |h: &Harness<'_, DriftApp>| match template(h).items[1].draw {
        TemplateDraw::Line { a, b, .. } => (a, b),
        _ => panic!("a line"),
    };
    // Its end dragged sideways, a little off level, to near the box's side: level, and on it.
    let (from, to) = (
        at(&h, DVec2::new(50.0, 5.2)),
        at(&h, DVec2::new(100.0, 5.3)),
    );
    drag(&mut h, from, to);
    assert_eq!(ends(&h), (DVec2::new(10.0, 5.2), DVec2::new(100.3, 5.2)));
    // With Alt it goes where the pointer does.
    let (from, to) = (
        at(&h, DVec2::new(100.3, 5.2)),
        at(&h, DVec2::new(140.1, 9.1)),
    );
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    drag(&mut h, from, to);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    let b = ends(&h).1;
    assert!((b - DVec2::new(140.1, 9.1)).length() < 0.05, "{b}");
}

#[test]
fn a_strips_items_drag_true_on_other_paper() {
    let Some((mut h, _)) = editing(TitleBlock::Modern, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    // The black square at the right end, on paper more than twice as wide.
    show_on(&mut h, "A3 (297 × 420 mm)", "A1 (594 × 841 mm)");
    let fill = first(&was, ItemKind::Fill);
    let (min, max) = was.items[fill].draw.corners().unwrap();
    assert_eq!(was.items[fill].pin, drift_core::Pin::Right);
    let all = h.get_by_label("Title block preview").rect();
    let width = 841.0 - 20.0;
    let px = all.width() / (width + 8.0) as f32;
    let mid = (min + max) / 2.0 + DVec2::new(width - was.size.x, 0.0);
    let from = Pos2::new(
        all.left() + (mid.x + 4.0) as f32 * px,
        all.center().y + (was.size.y / 2.0 - mid.y) as f32 * px,
    );
    // (Picked in the list: the sheet number lies over it.)
    h.get_all_by_label("Fill").last().unwrap().click();
    h.run();
    h.run();
    // (With Alt, so no edge on the way takes it.)
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    drag(&mut h, from, from - egui::vec2(100.0 * px, 0.0));
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    let (now, far) = template(&h).items[fill].draw.corners().unwrap();
    assert_eq!(picked(&h), Some(fill));
    assert!(
        (now - min + DVec2::new(100.0, 0.0)).length() < 0.01,
        "{min} to {now}"
    );
    assert!((far - now - (max - min)).length() < 1e-9);
    // On A4 upright, an item for wider paper isn't drawn, and says so.
    show_on(&mut h, "A1 (594 × 841 mm)", "A4 (210 × 297 mm)");
    h.get_by_role_and_label(Role::CheckBox, "Portrait").click();
    h.run();
    let name = h
        .query_all_by(|n| n.label().is_some_and(|l| l.contains(" · from 260 mm")))
        .next()
        .unwrap();
    name.scroll_to_me();
    h.run();
    let row = h
        .query_all_by(|n| n.label().is_some_and(|l| l.contains(" · from 260 mm")))
        .next()
        .unwrap()
        .rect()
        .center();
    click(&mut h, row);
    assert!(h.query_by_label_contains("Not drawn as shown").is_some());
    save_png("drift_ui_title_block_editor_a4.png", &mut h);
}

/// A second drawing in front of the one being edited, with nothing in it yet.
fn another_drawing(h: &mut Harness<'_, DriftApp>) -> u64 {
    h.state_mut().request(crate::Pending::New);
    h.run();
    h.run();
    h.state().drawing.id
}

fn saved(h: &mut Harness<'_, DriftApp>) {
    let revision = h.state().drawing.editor.doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(revision);
}

#[test]
fn quitting_over_another_drawings_question_drops_that_question() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Line);
    let edited = template(&h);
    saved(&mut h);
    let first = h.state().drawing.id;
    let second = another_drawing(&mut h);
    assert_ne!(first, second);
    h.state_mut().add_sheet();
    h.state_mut().request(crate::Pending::Close(second));
    h.run();
    assert!(h.state().pending.is_some(), "it asks about the second");
    h.state_mut().request(crate::Pending::Quit);
    h.run();
    // The first is in front, its editor asking: not the save question, meant for the second.
    assert_eq!(h.state().drawing.id, first);
    assert!(h.state().pending.is_none());
    assert!(h.query_by_label("Don't save").is_none());
    assert!(h.query_by_label("Keep editing").is_some());
    assert_eq!(template(&h), edited);
    assert!(h.state().tab_of(second).is_some());
}

#[test]
fn closing_the_other_drawings_asks_about_unapplied_changes() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Line);
    let edited = template(&h);
    saved(&mut h);
    let first = h.state().drawing.id;
    let second = another_drawing(&mut h);
    h.state_mut().close_others(second);
    h.run();
    assert_eq!(h.state().drawing.id, first);
    assert_eq!(template(&h), edited);
    assert!(h.query_by_label("Keep editing").is_some());
    // Let go, there is nothing left to ask about.
    press(&mut h, "Discard");
    h.state_mut().close_others(second);
    assert!(h.state().tab_of(first).is_none());
}

#[test]
fn each_drag_is_one_undo_step() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    let was = template(&h);
    let cell = first(&was, ItemKind::Cell);
    let (min, max) = was.items[cell].draw.corners().unwrap();
    let mid = min + (max - min) * 0.25;
    // The first takes the keyboard from nothing, the second has it.
    for _ in 0..2 {
        let (from, to) = (at(&h, mid), at(&h, mid + DVec2::new(20.0, 0.0)));
        drag(&mut h, from, to);
        assert_ne!(template(&h), was);
        press(&mut h, "Undo");
        assert_eq!(template(&h), was);
    }
}

#[test]
fn an_item_picked_with_no_block_to_show_it_leaves_the_keyboard_alone() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    type_number(&mut h, "Width", 0, "0");
    press(&mut h, "Cell · Company");
    press(&mut h, "Block and border");
    to_row(&mut h, "Width");
    let field = on_row(&h, "Width", Role::SpinButton)[0];
    type_over(&mut h, field, "1");
    for c in ["8", "0"] {
        h.event(Event::Text(c.into()));
        h.run();
    }
    assert_eq!(template(&h).size.x, 180.0);
}

#[test]
fn applying_from_the_model_shows_the_sheet() {
    let Some((mut h, id)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Line);
    h.state_mut().show_sheet(None);
    h.run();
    assert!(!h.state().drawing.view.sheet_preview);
    press(&mut h, "Apply");
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().current_sheet(), Some(id));
}

#[test]
fn a_hands_wobble_leaves_a_level_drag_level() {
    let Some((mut h, _)) = editing(TitleBlock::Modern, 1280.0, 800.0) else {
        return;
    };
    // Modern's fields stand at heights of their own, with others near by.
    let was = template(&h);
    let all = h.get_by_label("Title block preview").rect();
    let px = all.width() / (was.size.x + 8.0) as f32;
    let fields = was.items.iter().enumerate().filter_map(|(i, item)| {
        let TemplateDraw::Field { at, size, .. } = &item.draw else {
            return None;
        };
        Some((i, *at + DVec2::new(3.0, size / 2.0)))
    });
    let fields: Vec<(usize, DVec2)> = fields.collect();
    assert!(fields.len() > 4);
    for (i, p) in fields {
        let from = Pos2::new(
            all.left() + (p.x + 4.0) as f32 * px,
            all.center().y + (was.size.y / 2.0 - p.y) as f32 * px,
        );
        for wobble in [-2.0, 1.0, 2.0] {
            drag(&mut h, from, from + egui::vec2(-37.0, wobble));
            let now = template(&h);
            let place = |t: &TitleBlockTemplate| match t.items[i].draw {
                TemplateDraw::Field { at, .. } => at,
                _ => panic!("a field"),
            };
            assert_eq!(picked(&h), Some(i));
            assert!(place(&now).x < place(&was).x - 5.0);
            assert_eq!(place(&now).y, place(&was).y, "{i} by {wobble}");
            press(&mut h, "Undo");
            assert_eq!(template(&h), was);
        }
    }
}

#[test]
fn a_lines_end_comes_level_with_its_other_end() {
    let Some((mut h, _)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Line);
    for (row, n, to) in [
        ("From", 0, "10"),
        ("From", 1, "5"),
        ("To", 0, "50"),
        ("To", 1, "6"),
    ] {
        type_number(&mut h, row, n, to);
    }
    let (from, to) = (at(&h, DVec2::new(50.0, 6.0)), at(&h, DVec2::new(80.0, 5.1)));
    drag(&mut h, from, to);
    let TemplateDraw::Line { a, b, .. } = template(&h).items[0].draw else {
        panic!("a line")
    };
    assert_eq!((a, b), (DVec2::new(10.0, 5.0), DVec2::new(80.0, 5.0)));
}

#[test]
fn a_box_from_a_file_lying_the_other_way_round_still_saves() {
    let Some((mut h, _)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    let e = h.state_mut().drawing.title_block_editor.as_mut().unwrap();
    e.template
        .items
        .push(drift_core::TemplateItem::new(TemplateDraw::Rect {
            min: DVec2::new(50.0, 20.0),
            max: DVec2::new(40.0, 10.0),
            pen: 0.25,
            color: None,
        }));
    e.picked = Some(e.template.items.len() - 1);
    h.run();
    h.run();
    let was = template(&h);
    // Clicked into and left, its size isn't changed, though it is out of range.
    for n in [0, 1] {
        let field = on_row(&h, "Size", Role::SpinButton)[n];
        click(&mut h, field.center());
        h.key_press(Key::Enter);
        h.run();
    }
    assert_eq!(template(&h), was);
    type_number(&mut h, "Position", 0, "-10000");
    assert_ne!(template(&h), was);
    assert!(reads_back(&h));
}

#[test]
fn a_number_dragged_beside_a_text_being_typed_is_a_step_of_its_own() {
    let Some((mut h, _)) = editing(TitleBlock::Border, 1280.0, 800.0) else {
        return;
    };
    add(&mut h, ItemKind::Text);
    type_text(&mut h, "Text", "HELLO");
    let mut steps = vec![template(&h)];
    let field = on_row(&h, "Position", Role::SpinButton)[0].center();
    for _ in 0..2 {
        drag(&mut h, field, field + egui::vec2(40.0, 0.0));
        assert_ne!(Some(&template(&h)), steps.last());
        steps.push(template(&h));
    }
    steps.pop();
    for step in steps.into_iter().rev() {
        press(&mut h, "Undo");
        assert_eq!(template(&h), step);
    }
}

#[test]
fn a_sheet_with_no_revisions_is_shown_with_a_sample() {
    let Some((mut h, id)) = editing(TitleBlock::Iso, 1280.0, 800.0) else {
        return;
    };
    let rows = |h: &Harness<'_, DriftApp>| {
        let app = h.state();
        let e = app.drawing.title_block_editor.as_ref().unwrap();
        let sheet = app.drawing.editor.doc.sheet(id).unwrap();
        assert!(sheet.revisions.is_empty());
        app.previewed_sheet(e, sheet).revisions.len()
    };
    assert_eq!(rows(&h), 0);
    press(&mut h, "Sheet");
    assert_eq!(rows(&h), 1);
}
