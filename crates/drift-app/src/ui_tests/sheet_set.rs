//! The drawing's own fields that every sheet has, and groups of sheets.

use std::sync::Arc;

use drift_core::{
    DVec2, RevisionTable, SheetId, TemplateDraw, TemplateItem, TextAlign, TextLook,
    TitleBlockTemplate,
};
use drift_draft::page::Prim;
use egui_kittest::kittest::NodeT as _;

use super::issue_set::{THREE, with_sheets};
use super::sheet_setup::{choose, focus_row};
use super::sheets_panel::{click_with, menu_item, right_click, sheet_row_at};
use super::*;

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// The sheets as "group:number", in order.
fn set(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    doc.sheets()
        .map(|(_, s)| format!("{}:{}", s.set_group, s.fields.number))
        .collect()
}

fn undo(h: &mut Harness<'_, DriftApp>) {
    h.state_mut().step_history(true);
    h.run();
    h.run();
}

/// The texts of the page shown.
fn page(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    let texts = d.items.iter().filter_map(|i| match &i.prim {
        Prim::Text { text, .. } => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

fn template(text: &str) -> TitleBlockTemplate {
    TitleBlockTemplate {
        name: "Studio".into(),
        border: None,
        size: DVec2::new(100.0, 20.0),
        stretch: false,
        items: vec![TemplateItem::new(TemplateDraw::Text {
            at: DVec2::new(5.0, 5.0),
            height: 4.0,
            align: TextAlign::Left,
            look: TextLook::default(),
            width: None,
            text: text.into(),
        })],
        revisions: RevisionTable::Boxed,
    }
}

/// The app at a height Sheet setup and Drawing settings show whole, with [`THREE`] sheets.
fn three() -> Option<(Harness<'static, DriftApp>, Vec<SheetId>)> {
    let (mut h, ids) = with_sheets(&THREE)?;
    h.set_size(egui::vec2(1280.0, 1100.0));
    // (The whole dock for one panel: a dock this tall otherwise keeps the Inspector over
    // the other panels' tabs.)
    h.state_mut().layout.top = [None, None];
    h.run();
    Some((h, ids))
}

#[test]
fn a_custom_field_fills_its_token_in_the_title_block() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    for id in &ids {
        let doc = &mut h.state_mut().drawing.editor.doc;
        let mut s = doc.sheet(*id).unwrap().clone();
        s.set_template(Some(Arc::new(template("Phase {Phase}"))));
        doc.set_sheet(*id, s);
    }
    h.state_mut().show_sheet(Some(ids[0]));
    h.run();
    assert_eq!(page(&mut h), ["Phase {Phase}"]);
    // Added in Drawing settings, with what every sheet reads.
    let steps = depth(&h);
    let ctx = h.ctx.clone();
    h.state_mut().open_drawing_settings(&ctx);
    h.run();
    h.run();
    h.get_by_label("Add field").scroll_to_me();
    h.run();
    h.run();
    focus_row(&mut h, "Add field");
    h.event(Event::Text("Title".into()));
    h.run();
    assert!(h.query_by_label("{Title} is a name Drift uses").is_some());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(depth(&h), steps, "refused");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(Event::Text("Phase".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(depth(&h), steps + 1);
    // The keyboard is where the next name goes, not in the new field.
    h.event(Event::Text("Stage".into()));
    h.run();
    assert_eq!(h.state().drawing.new_field, "Stage");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run();
    focus_row(&mut h, "Phase");
    for c in ["T", "wo"] {
        h.event(Event::Text(c.into()));
        h.run();
    }
    save_png("drift_ui_sheet_fields.png", &mut h);
    assert_eq!(depth(&h), steps + 2, "typed in one go");
    assert_eq!(page(&mut h), ["Phase Two"]);
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    // A sheet's own value, in its setup, is that sheet's alone.
    h.state_mut().open_sheet_setup(&ctx, ids[0]);
    h.run();
    h.run();
    h.get_by_label("Phase").scroll_to_me();
    h.run();
    h.run();
    focus_row(&mut h, "Phase");
    h.event(Event::Text("3".into()));
    h.run();
    save_png("drift_ui_sheet_own_field.png", &mut h);
    assert_eq!(page(&mut h), ["Phase 3"]);
    assert_eq!(depth(&h), steps + 3);
    h.state_mut().show_sheet(Some(ids[1]));
    h.run();
    assert_eq!(page(&mut h), ["Phase Two"]);
    h.state_mut().show_sheet(Some(ids[0]));
    undo(&mut h);
    assert_eq!(page(&mut h), ["Phase Two"]);
}

#[test]
fn removing_a_custom_field_is_one_undo_step() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut project = doc.project().clone();
    project.custom.push(drift_core::CustomField {
        name: "Phase".into(),
        value: "2".into(),
    });
    doc.set_project(project.clone());
    let mut s = doc.sheet(ids[1]).unwrap().clone();
    s.custom.insert("Phase".into(), "3".into());
    doc.set_sheet(ids[1], s);
    let steps = depth(&h);
    h.state_mut().remove_sheet_field("Phase");
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.project().custom.is_empty());
    assert!(doc.sheet(ids[1]).unwrap().custom.is_empty());
    assert_eq!(depth(&h), steps + 1);
    undo(&mut h);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.project(), &project);
    assert_eq!(doc.sheet(ids[1]).unwrap().custom["Phase"], "3");
}

/// Drag a row of the Sheets list to `y`.
fn drag_row(h: &mut Harness<'_, DriftApp>, sheet: SheetId, y: f32) {
    let from = sheet_row_at(h, sheet);
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(egui::pos2(from.x, from.y + (y - from.y) * (k as f32 / 6.0)));
        h.run();
    }
    button(h, egui::pos2(from.x, y), false);
    h.run();
    h.run();
}

/// The sheet numbered `number`.
fn numbered(h: &Harness<'_, DriftApp>, number: &str) -> SheetId {
    let mut sheets = h.state().drawing.editor.doc.sheets();
    sheets.find(|(_, s)| s.fields.number == number).unwrap().0
}

#[test]
fn a_sheet_dropped_in_a_group_joins_it() {
    let sheets = [
        ("1", "One"),
        ("2", "Two"),
        ("3", "Three"),
        ("4", "Four"),
        ("5", "Five"),
    ];
    let Some((mut h, _)) = with_sheets(&sheets) else {
        return;
    };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    for (group, of) in [("Plans", ["1", "2"]), ("Details", ["3", "4"])] {
        let ids = of.map(|n| numbered(&h, n));
        h.state_mut().group_sheets(&ids, group);
    }
    h.run();
    h.run();
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:3", "Details:4", ":5"]
    );
    save_png("drift_ui_sheet_groups.png", &mut h);
    let steps = depth(&h);
    let heading = |h: &Harness<'_, DriftApp>, name: &str| h.get_by_label(name).rect();
    // The last of a group, let go of under the next one's heading: the same place, and there.
    let y = heading(&h, "Details, 2 sheets").bottom() - 4.0;
    let two = numbered(&h, "2");
    drag_row(&mut h, two, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Details:2", "Details:3", "Details:4", ":5"]
    );
    assert_eq!(depth(&h), steps + 1);
    // And from the group after, above that heading.
    let y = heading(&h, "Details, 3 sheets").top() + 4.0;
    let two = numbered(&h, "2");
    drag_row(&mut h, two, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:3", "Details:4", ":5"]
    );
    // One of none, right under a heading, joins that group.
    let y = heading(&h, "Details, 2 sheets").bottom() - 4.0;
    let five = numbered(&h, "5");
    drag_row(&mut h, five, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:5", "Details:3", "Details:4"]
    );
    // Folded, a group's rows go, and what is dropped on it goes in it.
    let at = heading(&h, "Plans, 2 sheets").center();
    super::sheet_annotations::click(&mut h, at);
    h.run();
    assert!(h.query_by_label("Plans, 2 sheets").is_some());
    let y = heading(&h, "Plans, 2 sheets").bottom() - 4.0;
    let four = numbered(&h, "4");
    drag_row(&mut h, four, y);
    let now = set(&h);
    assert_eq!(now[..3], ["Plans:4", "Plans:1", "Plans:2"]);
    assert_eq!(now[3..], ["Details:5", "Details:3"]);
    // To the top of the group under a folded one, that group stays where it is.
    let y = sheet_row_at(&h, numbered(&h, "5")).y - 8.0;
    let three = numbered(&h, "3");
    drag_row(&mut h, three, y);
    let now = set(&h);
    assert_eq!(now[..3], ["Plans:4", "Plans:1", "Plans:2"]);
    assert_eq!(now[3..], ["Details:3", "Details:5"]);
    let steps = depth(&h);
    let first = sheet_row_at(&h, numbered(&h, "3"));
    let three = numbered(&h, "3");
    drag_row(&mut h, three, first.y + 3.0);
    assert_eq!((set(&h), depth(&h)), (now, steps), "let go where it was");
}

/// Move later goes into the next group before it goes on in it; and a new group from the menu,
/// or a sheet's setup, with what is open on a sheet following it to its new place.
#[test]
fn sheets_are_grouped_from_their_menu_and_setup() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let at = sheet_row_at(&h, ids[2]);
    right_click(&mut h, at);
    let row = menu_item(&h, "Group", at).expect("Group");
    super::sheet_annotations::click(&mut h, row);
    h.run();
    h.get_by_label("New group…").click();
    h.run();
    h.run();
    h.event(Event::Text("Sections".into()));
    h.run();
    save_png("drift_ui_new_sheet_group.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(set(&h), [":A-101", ":A-102", "Sections:A-201"]);
    // Undone and done again, the sheet shown is the one that was, wherever it goes.
    let first = numbered(&h, "A-101");
    h.state_mut().show_sheet(Some(first));
    h.state_mut().group_sheets(&[first], "Sections");
    let steps_now = depth(&h);
    for undone in [true, false, true] {
        h.state_mut().step_history(undone);
        h.run();
        let shown = h.state().current_sheet().unwrap();
        assert_eq!(shown, numbered(&h, "A-101"), "undo: {undone}");
    }
    assert_eq!(depth(&h), steps_now - 1);
    let steps = depth(&h);
    h.state_mut().step_sheet(ids[1], 2);
    assert_eq!(set(&h), [":A-101", "Sections:A-102", "Sections:A-201"]);
    h.state_mut().step_sheet(ids[1], 2);
    assert_eq!(set(&h), [":A-101", "Sections:A-201", "Sections:A-102"]);
    assert_eq!(depth(&h), steps + 2);
    // From its setup: it goes after the others of the group, and is the sheet shown still.
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, ids[0]);
    h.run();
    h.run();
    // (Its Group menu, over that of its title block's master, which is None too.)
    let menus: Vec<_> = h.get_all_by_value("None").map(|n| n.rect()).collect();
    assert_eq!(menus.len(), 2);
    assert!(menus[0].top() < menus[1].top());
    h.get_all_by_value("None").next().unwrap().click();
    h.run();
    h.get_by_label("Sections").click();
    h.run();
    h.run();
    assert_eq!(
        set(&h),
        ["Sections:A-201", "Sections:A-102", "Sections:A-101"]
    );
    let shown = h.state().current_sheet().unwrap();
    assert_eq!(shown, numbered(&h, "A-101"));
    // A new sheet is in the last one's group.
    h.state_mut().add_sheet();
    assert_eq!(set(&h)[3], "Sections:A-103");
}

const CTRL: egui::Modifiers = egui::Modifiers::COMMAND;
const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;

/// Click a sheet's row with `modifiers` held (clear of any click before).
fn pick(h: &mut Harness<'_, DriftApp>, number: &str, modifiers: egui::Modifiers) {
    let at = sheet_row_at(h, numbered(h, number));
    for _ in 0..4 {
        h.step();
    }
    click_with(h, at, modifiers);
    h.run();
}

fn picked(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    let list = &h.state().drawing.sheets_list.picked;
    let sheets = doc.sheets().filter(|(id, _)| list.contains(id));
    sheets.map(|(_, s)| s.fields.number.clone()).collect()
}

/// Choose `item` in the right-click menu of sheet `number`'s row.
fn from_menu(h: &mut Harness<'_, DriftApp>, number: &str, item: &str) {
    let at = sheet_row_at(h, numbered(h, number));
    right_click(h, at);
    let row = menu_item(h, item, at).expect(item);
    super::sheet_annotations::click(h, row);
    h.run();
    h.run();
}

/// [`three`] with the Sheets panel open and the first on the canvas.
fn listed() -> Option<(Harness<'static, DriftApp>, Vec<SheetId>)> {
    let (mut h, ids) = three()?;
    h.state_mut().show_sheet(Some(ids[0]));
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
    Some((h, ids))
}

#[test]
fn renumbering_three_sheets_is_one_undo_step() {
    let Some((mut h, _)) = listed() else {
        return;
    };
    // Picked with Shift from the one shown, which stays on the canvas.
    pick(&mut h, "A-201", SHIFT);
    assert_eq!(picked(&h), ["A-101", "A-102", "A-201"]);
    assert_eq!(h.state().current_sheet(), Some(numbered(&h, "A-101")));
    save_png("drift_ui_sheets_picked.png", &mut h);
    let steps = depth(&h);
    from_menu(&mut h, "A-102", "Renumber…");
    assert!(h.query_by_label("Renumber 3 sheets").is_some());
    h.key_press_modifiers(CTRL, Key::A);
    h.event(Event::Text("B-09".into()));
    h.run();
    assert!(h.query_by_label("A-201 → B-11  Sections").is_some());
    save_png("drift_ui_renumber.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(set(&h), [":B-09", ":B-10", ":B-11"]);
    assert_eq!(depth(&h), steps + 1);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("Renumbered 3 sheets"));
    undo(&mut h);
    assert_eq!(set(&h), [":A-101", ":A-102", ":A-201"]);
    // Two of them, onto a number the third has: said, and allowed.
    pick(&mut h, "A-201", CTRL);
    assert_eq!(picked(&h), ["A-101", "A-102"]);
    from_menu(&mut h, "A-102", "Renumber…");
    h.key_press_modifiers(CTRL, Key::A);
    h.event(Event::Text("A-200".into()));
    h.run();
    assert!(h.query_by_label("Another sheet is number A-201").is_some());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(set(&h), [":A-101", ":A-102", ":A-201"]);
    // A plain click shows a sheet and lets go of them.
    pick(&mut h, "A-102", egui::Modifiers::NONE);
    assert!(picked(&h).is_empty());
}

#[test]
fn a_duplicate_sheet_number_is_flagged() {
    let Some((mut h, ids)) = listed() else {
        return;
    };
    let flagged = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let rows = h.query_all_by(|n| n.description().is_some_and(|d| d.starts_with("Another")));
        rows.filter_map(|n| n.accesskit_node().description())
            .collect()
    };
    assert!(flagged(&h).is_empty());
    let number = |h: &mut Harness<'_, DriftApp>, id: SheetId, n: &str| {
        let doc = &mut h.state_mut().drawing.editor.doc;
        let mut s = doc.sheet(id).unwrap().clone();
        s.fields.number = n.into();
        doc.set_sheet(id, s);
        h.run();
        h.run();
    };
    number(&mut h, ids[1], " a-101 ");
    assert_eq!(flagged(&h).len(), 2);
    save_png("drift_ui_duplicate_number.png", &mut h);
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, ids[0]);
    h.run();
    h.run();
    assert!(h.query_by_label("Another sheet is number A-101").is_some());
    number(&mut h, ids[1], "A-102");
    assert!(h.query_by_label("Another sheet is number A-101").is_none());
    assert!(flagged(&h).is_empty());
    // Without numbers, none is flagged.
    for id in &ids {
        number(&mut h, *id, "");
    }
    assert!(flagged(&h).is_empty());
}

#[test]
fn two_sheets_take_one_paper_size_from_sheet_setup() {
    use drift_core::PaperSize;
    let Some((mut h, ids)) = listed() else {
        return;
    };
    let papers = |h: &Harness<'_, DriftApp>| {
        ids.iter()
            .map(|id| h.state().drawing.editor.doc.sheet(*id).unwrap().paper)
            .collect::<Vec<_>>()
    };
    let label = crate::app::sheet_setup::paper_label;
    pick(&mut h, "A-102", CTRL);
    from_menu(&mut h, "A-101", "Set up 2 sheets…");
    save_png("drift_ui_several_setup.png", &mut h);
    let steps = depth(&h);
    choose(&mut h, &label(PaperSize::A3), &label(PaperSize::A1));
    assert_eq!(papers(&h), [PaperSize::A1, PaperSize::A1, PaperSize::A3]);
    assert_eq!(depth(&h), steps + 1);
    // From different ones, the size the first of them has already.
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut s = doc.sheet(ids[1]).unwrap().clone();
    s.paper = PaperSize::A4;
    doc.set_sheet(ids[1], s);
    h.run();
    h.run();
    choose(&mut h, "Mixed", &label(PaperSize::A1));
    assert_eq!(papers(&h), [PaperSize::A1, PaperSize::A1, PaperSize::A3]);
    assert_eq!(depth(&h), steps + 2);
}

#[test]
fn typing_in_several_sheets_setup_is_one_undo_step() {
    let Some((mut h, ids)) = listed() else {
        return;
    };
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut s = doc.sheet(ids[2]).unwrap().clone();
    s.fields.author = "Kim".into();
    doc.set_sheet(ids[2], s);
    pick(&mut h, "A-201", SHIFT);
    from_menu(&mut h, "A-201", "Set up 3 sheets…");
    let steps = depth(&h);
    focus_row(&mut h, "Drawn by");
    for c in ["J", "o"] {
        h.event(Event::Text(c.into()));
        h.run();
    }
    let by = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let sheets = doc.sheets().map(|(_, s)| s.fields.author.clone());
        sheets.collect::<Vec<_>>()
    };
    assert_eq!(by(&h), ["Jo", "Jo", "Jo"]);
    assert_eq!(depth(&h), steps + 1);
    // Put in a folded group they are picked still, so the window stays, and undo follows.
    h.state_mut().fold_sheet_group("Plans");
    let two = [ids[0], ids[1], ids[2]];
    h.state_mut().group_sheets(&two, "Plans");
    h.run();
    h.run();
    assert_eq!(picked(&h).len(), 3);
    assert!(h.query_by_label("3 sheets").is_some());
    undo(&mut h);
    undo(&mut h);
    assert_eq!(by(&h), ["", "", "Kim"]);
}

#[test]
fn picked_sheets_follow_a_move_and_its_undo() {
    let Some((mut h, ids)) = listed() else {
        return;
    };
    pick(&mut h, "A-102", CTRL);
    h.state_mut().move_sheet(ids[0], 2);
    h.run();
    h.run();
    assert_eq!(set(&h), [":A-102", ":A-201", ":A-101"]);
    assert_eq!(picked(&h), ["A-102", "A-101"]);
    undo(&mut h);
    assert_eq!(picked(&h), ["A-101", "A-102"]);
    // One of them deleted, the other isn't several.
    let gone = numbered(&h, "A-102");
    h.state_mut().delete_sheet(gone);
    h.run();
    h.run();
    assert_eq!(picked(&h), ["A-101"]);
    assert!(h.state().several_sheets().is_none());
}

#[test]
fn the_sheets_filter_narrows_the_list_and_a_drop_lands_in_the_right_place() {
    let sheets = [
        ("A-1", "Ground"),
        ("S-1", "Stair"),
        ("A-2", "First"),
        ("S-2", "Roof"),
    ];
    let Some((mut h, _)) = with_sheets(&sheets) else {
        return;
    };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    pick(&mut h, "S-1", CTRL);
    pick(&mut h, "A-2", CTRL);
    h.state_mut().drawing.sheets_list.filter = "a-".into();
    h.run();
    h.run();
    assert!(h.query_by_label("2 of 4").is_some());
    assert_eq!(picked(&h), ["A-2"], "one filtered away is let go of");
    // The second row dropped over the first: before it, among all of them.
    let y = sheet_row_at(&h, numbered(&h, "A-1")).y - 10.0;
    let two = numbered(&h, "A-2");
    drag_row(&mut h, two, y);
    assert_eq!(set(&h), [":A-2", ":A-1", ":S-1", ":S-2"]);
    // Let go where it was, it stays there, whatever the filter hides between.
    let stair = numbered(&h, "S-1");
    h.state_mut().move_sheet(stair, 1);
    h.run();
    h.run();
    let (now, steps) = (set(&h), depth(&h));
    assert_eq!(now, [":A-2", ":S-1", ":A-1", ":S-2"]);
    let row = sheet_row_at(&h, numbered(&h, "A-1"));
    let one = numbered(&h, "A-1");
    drag_row(&mut h, one, row.y + 3.0);
    assert_eq!((set(&h), depth(&h)), (now, steps));
    // By its group, folded or not.
    let ids = ["S-1", "S-2"].map(|n| numbered(&h, n));
    h.state_mut().group_sheets(&ids, "Structure");
    h.state_mut().fold_sheet_group("Structure");
    h.state_mut().drawing.sheets_list.filter = "struct".into();
    h.run();
    h.run();
    assert!(h.query_by_label("Structure, 2 sheets").is_some());
    assert!(h.query_by_label("2 of 4").is_some());
    h.state_mut().drawing.sheets_list.filter = "zzz".into();
    h.run();
    h.run();
    assert!(h.query_by_label("No sheets match the filter.").is_some());
    assert!(h.query_by_label("Structure, 2 sheets").is_none());
    // With one sheet left the filter is there still, to clear.
    for n in ["A-1", "A-2", "S-1"] {
        let id = numbered(&h, n);
        h.state_mut().delete_sheet(id);
    }
    h.run();
    h.run();
    assert!(h.query_by_label("0 of 1").is_some());
}

/// Undo in a text of several sheets is the drawing's: each has its own back.
#[test]
fn undo_in_a_mixed_text_gives_each_sheet_its_own_back() {
    let Some((mut h, ids)) = listed() else {
        return;
    };
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut project = doc.project().clone();
    project.custom.push(drift_core::CustomField {
        name: "Drawn by".into(),
        value: String::new(),
    });
    doc.set_project(project);
    for (id, by) in ids.iter().zip(["Kim", "Jo"]) {
        let mut s = doc.sheet(*id).unwrap().clone();
        s.fields.author = by.into();
        doc.set_sheet(*id, s);
    }
    pick(&mut h, "A-102", CTRL);
    from_menu(&mut h, "A-101", "Set up 2 sheets…");
    let by = |h: &Harness<'_, DriftApp>| {
        let of = |id: &SheetId| {
            let s = h.state().drawing.editor.doc.sheet(*id).unwrap();
            (s.fields.author.clone(), s.custom.len())
        };
        [of(&ids[0]), of(&ids[1])]
    };
    let was = by(&h);
    // (The first of the two rows of that name: the field of your own is below it.)
    let row = h
        .get_all_by_label("Drawn by")
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    let at = egui::pos2(row.right() + 160.0, row.center().y);
    super::sheet_annotations::click(&mut h, at);
    h.event(Event::Text("x".into()));
    h.run();
    h.run();
    assert_eq!(by(&h), [("x".to_owned(), 0), ("x".to_owned(), 0)]);
    h.key_press_modifiers(CTRL, Key::Z);
    h.run();
    h.run();
    assert_eq!(by(&h), was);
    // Esc closes it for good.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup && !h.state().drawing.sheets_list.setup);
}

/// Sheets alike but for their numbers, renumbered and undone: none has moved.
#[test]
fn undoing_a_renumber_leaves_the_sheet_shown_and_the_picks() {
    let alike = [("1", "Plan"), ("3", "Plan"), ("4", "Plan"), ("5", "Plan")];
    let Some((mut h, ids)) = with_sheets(&alike) else {
        return;
    };
    h.state_mut().show_sheet(Some(ids[2]));
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.state_mut().drawing.sheets_list.picked = ids[1..].iter().copied().collect();
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::RenumberSheets);
    h.run();
    h.key_press_modifiers(CTRL, Key::A);
    h.event(Event::Text("2".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(set(&h), [":1", ":2", ":3", ":4"]);
    for undone in [true, false] {
        h.state_mut().step_history(undone);
        h.run();
        assert_eq!(h.state().current_sheet(), Some(ids[2]));
        assert_eq!(h.state().drawing.sheets_list.picked.len(), 3);
    }
}

#[test]
fn a_new_sheet_never_takes_a_number_in_use() {
    let Some((mut h, ids)) = with_sheets(&[("A-102", "One"), ("A-103", "Two"), ("A-101", "Three")])
    else {
        return;
    };
    h.state_mut().add_sheet();
    assert_eq!(set(&h)[3], ":A-104");
    h.state_mut().duplicate_sheet(ids[0], false);
    assert_eq!(set(&h)[1], ":A-105");
}

#[test]
fn a_group_is_renamed_and_moved_from_its_heading() {
    let Some((mut h, ids)) = listed() else {
        return;
    };
    h.state_mut().group_sheets(&ids[..1], "Plans");
    h.state_mut().group_sheets(&ids[2..], "Sections");
    h.run();
    h.run();
    assert_eq!(set(&h), ["Plans:A-101", ":A-102", "Sections:A-201"]);
    let heading = |h: &mut Harness<'_, DriftApp>, name: &str, item: &str| {
        let at = h.get_by_label(name).rect().center();
        right_click(h, at);
        let row = menu_item(h, item, at).expect(item);
        super::sheet_annotations::click(h, row);
        h.run();
        h.run();
    };
    heading(&mut h, "Sections, 1 sheet", "Move earlier");
    assert_eq!(set(&h), ["Plans:A-101", "Sections:A-201", ":A-102"]);
    let steps = depth(&h);
    heading(&mut h, "Sections, 1 sheet", "Rename…");
    h.key_press_modifiers(CTRL, Key::A);
    h.event(Event::Text("Cuts".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(set(&h), ["Plans:A-101", "Cuts:A-201", ":A-102"]);
    assert_eq!(depth(&h), steps + 1);
}
