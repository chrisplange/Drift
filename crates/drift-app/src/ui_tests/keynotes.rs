//! Keynotes on sheets: the window, the picker, placing one, and the list of them on the paper.

use drift_core::keynotes::NoteShows;
use drift_core::{Keynote, KeynoteId, NoteFrame, PaperTable, SheetAnnotation, TableSource};
use egui_kittest::kittest::Queryable;

use super::sheet_annotations::double_click;
use super::sheet_tables::{depth, on_paper, on_sheet, undo};
use super::*;
use crate::app::document::Picking;
use crate::app::keynotes_ui::PickFor;
use crate::sheet_notes::tests::Plan;

const V: fn(f64, f64) -> DVec2 = DVec2::new;

fn add(p: &mut Plan, key: &str, text: &str, group: &str) -> KeynoteId {
    let k = Keynote {
        key: key.into(),
        text: text.into(),
        group: group.into(),
    };
    p.ed.new_keynote(&k).unwrap()
}

fn list(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    let all = doc.keynotes_in_order();
    all.iter()
        .map(|(_, k)| format!("{}|{}|{}", k.key, k.text, k.group))
        .collect()
}

/// The words on the sheet's page.
fn page(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    let d: &drift_draft::page::Drawing = d;
    let texts = crate::sheet_notes::tests::texts(d).into_iter();
    texts.map(|t| t.0).collect()
}

/// The sheet's notes that write a keynote.
fn placed(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<SheetAnnotation> {
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    let all = sheet.annotations.values();
    all.filter(|a| a.writes_keynote().is_some())
        .cloned()
        .collect()
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

#[test]
fn importing_a_tab_separated_keynote_file_adds_its_rows() {
    let Some((mut h, _)) = on_sheet(|p| _ = add(p, "A1", "Old", "")) else {
        return;
    };
    let before = depth(&h);
    h.state_mut().pick_file(Picking::Keynotes);
    h.state().files.deliver(drift_platform::FileEvent::Opened {
        name: "spec.txt".into(),
        path: None,
        time: None,
        contents: b"09000\tFinishes\t\n09250.A1\t5/8\" board\t09000\nA1\tNew\t".to_vec(),
    });
    h.run();
    assert_eq!(
        list(&h),
        ["A1|New|", "09250.A1|5/8\" board|09000 Finishes"]
            .map(String::from)
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
    );
    assert_eq!(depth(&h), before + 1, "one undo step");
    let said = h.state().status.as_ref().unwrap();
    assert!(!said.error, "{}", said.text);
    assert_eq!(said.text, "Imported spec.txt: 1 new, 1 changed");
    undo(&mut h);
    assert_eq!(list(&h), ["A1|Old|"]);
    // One that is no list says so, and changes nothing.
    h.state_mut().pick_file(Picking::Keynotes);
    h.state().files.deliver(drift_platform::FileEvent::Opened {
        name: "letter.txt".into(),
        path: None,
        time: None,
        contents: b"Dear all".to_vec(),
    });
    h.run();
    assert!(h.state().status.as_ref().unwrap().error);
    assert_eq!(list(&h).len(), 1);
}

#[test]
fn placing_a_keynote_stays_on_the_sheet_and_is_one_undo_step() {
    let Some((mut h, p)) = on_sheet(|p| {
        add(p, "A3", "Gypsum board", "Walls");
        add(p, "A10", "Plywood", "Walls");
        let t = PaperTable::new(TableSource::Keynotes, V(20.0, 285.0));
        p.ed.doc
            .add_sheet_annotation(p.sheet, SheetAnnotation::Table(t))
            .unwrap();
    }) else {
        return;
    };
    h.get_by_label("Keynote").click();
    h.run();
    h.run();
    assert!(h.state().keynote_picker_open());
    save_png("drift_ui_keynote_picker.png", &mut h);
    // Found by its text, and chosen with Enter.
    h.event(Event::Text("ply".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().keynote_picker_open());
    assert_eq!(h.state().tool.kind(), ToolKind::Note);
    let before = depth(&h);
    // On the line, then where it goes.
    let at = on_paper(&h, V(170.0, 150.0));
    click(&mut h, at);
    let at = on_paper(&h, V(200.0, 235.0));
    click(&mut h, at);
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    assert!(h.state().drawing.note_edit.is_none(), "nothing to type");
    assert_eq!(depth(&h), before + 1);
    let all = placed(&h, &p);
    let [
        SheetAnnotation::Note {
            text,
            style,
            leaders,
            ..
        },
    ] = &all[..]
    else {
        panic!("{all:?}");
    };
    assert_eq!(
        (text.as_str(), style.frame),
        ("{keynote}", NoteFrame::Hexagon)
    );
    assert_eq!(leaders.len(), 1);
    assert_eq!(leaders[0].port, Some(p.port));
    // Its key on the page, and its row in the list.
    let words = page(&mut h);
    assert_eq!(words.iter().filter(|w| *w == "A10").count(), 2, "{words:?}");
    assert!(words.iter().any(|w| w == "Plywood") && !words.iter().any(|w| w == "A3"));
    // It is still in hand: the next is another.
    let at = on_paper(&h, V(60.0, 60.0));
    click(&mut h, at);
    assert_eq!(placed(&h, &p).len(), 2);
    save_png("drift_ui_keynote_placed.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    undo(&mut h);
    undo(&mut h);
    assert!(placed(&h, &p).is_empty());
    // The Note tool's own notes are plain.
    h.state_mut().set_tool(ToolKind::Note);
    assert_eq!(h.state().keynote_in_hand(), None);
}

#[test]
fn a_new_keynote_in_the_picker_is_added_and_placed() {
    let Some((mut h, p)) = on_sheet(|p| _ = add(p, "A9", "Board", "Walls")) else {
        return;
    };
    let at = egui::pos2(300.0, 200.0);
    h.state_mut().open_keynote_picker(at, PickFor::Place);
    h.run();
    h.run();
    h.get_by_label("New").click();
    h.run();
    h.run();
    // (Its key is the next one: only its text is typed.)
    h.event(Event::Text("Cement board".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(list(&h), ["A9|Board|Walls", "A10|Cement board|Walls"]);
    assert!(h.state().keynote_in_hand().is_some());
    let at = on_paper(&h, V(60.0, 60.0));
    click(&mut h, at);
    assert_eq!(placed(&h, &p).len(), 1);
    assert_eq!(page(&mut h), ["A10"]);
}

#[test]
fn double_clicking_a_keynote_opens_its_picker() {
    let mut ids = Vec::new();
    let Some((mut h, p)) = on_sheet(|p| {
        ids = vec![add(p, "A3", "Board", ""), add(p, "A4", "Plywood", "")];
        p.ed.add_sheet_keynote(p.sheet, &[], V(60.0, 60.0), ids[0])
            .unwrap();
    }) else {
        return;
    };
    let at = on_paper(&h, V(60.0, 60.0));
    double_click(&mut h, at);
    h.run();
    assert!(h.state().keynote_picker_open());
    assert!(h.state().drawing.note_edit.is_none());
    let before = depth(&h);
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(page(&mut h), ["A4"]);
    assert_eq!(depth(&h), before + 1);
    // What it shows, in the Inspector.
    let a = h.state().picked_sheet_note().expect("it is picked").1;
    let of =
        |h: &Harness<'_, DriftApp>| match h.state().drawing.editor.doc.sheet_annotation(p.sheet, a)
        {
            Some(SheetAnnotation::Note { text, style, .. }) => (NoteShows::of(text), style.frame),
            a => panic!("{a:?}"),
        };
    h.run();
    save_png("drift_ui_keynote_inspector.png", &mut h);
    let menu = h
        .query_all_by_label("Shows")
        .next()
        .expect("the Shows row")
        .rect();
    click(&mut h, egui::pos2(menu.left() + 200.0, menu.center().y));
    h.get_by_label("Key and text").click();
    h.run();
    h.run();
    assert_eq!(of(&h), (Some(NoteShows::Both), NoteFrame::None));
    assert_eq!(page(&mut h), ["A4 Plywood"]);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.history.undo_label(), Some("Change keynote"));
    // The next one placed is set as it is.
    let last = drift_edit::keynotes::last_look(&ed.doc).unwrap();
    assert_eq!(last.0, NoteShows::Both);
}

#[test]
fn the_window_takes_pasted_rows_and_changes_what_is_on_the_sheet() {
    let Some((mut h, p)) = on_sheet(|p| {
        let id = add(p, "A3", "Board", "");
        p.ed.add_sheet_keynote(p.sheet, &[], V(60.0, 60.0), id)
            .unwrap();
        let t = PaperTable::new(TableSource::Keynotes, V(20.0, 285.0));
        p.ed.doc
            .add_sheet_annotation(p.sheet, SheetAnnotation::Table(t))
            .unwrap();
    }) else {
        return;
    };
    let notes = h
        .state()
        .drawing
        .editor
        .doc
        .sheet(p.sheet)
        .unwrap()
        .annotations
        .len();
    h.state_mut().open_keynotes();
    h.run();
    h.run();
    let before = depth(&h);
    h.event(Event::Paste(
        "B1\tPaint\tFinishes\nB2\tTile\tFinishes".into(),
    ));
    h.run();
    h.run();
    assert_eq!(
        list(&h),
        ["A3|Board|", "B1|Paint|Finishes", "B2|Tile|Finishes"]
    );
    assert_eq!(depth(&h), before + 1);
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert_eq!(
        sheet.annotations.len(),
        notes,
        "nothing is pasted on the sheet"
    );
    save_png("drift_ui_keynotes_window.png", &mut h);
    // A key typed over is the note's and the list's at once.
    let field = h.get_by_label("Key of A3").rect().center();
    click(&mut h, field);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.event(Event::Text("C7".into()));
    h.run();
    assert_eq!(list(&h)[0], "A3|Board|", "not until it is done");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(depth(&h), before + 2);
    let words = page(&mut h);
    assert_eq!(words.iter().filter(|w| *w == "C7").count(), 2, "{words:?}");
    // One that is taken is refused, and says why.
    let field = h.get_by_label("Key of C7").rect().center();
    click(&mut h, field);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.event(Event::Text("b1".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(h.query_by_label("B1 is in the list already").is_some());
    assert_eq!(depth(&h), before + 2);
    // Esc closes it.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().keynotes_open());
    assert!(h.state().drawing.view.sheet_preview);
}

/// A cell being typed in: what is typed is kept when its row scrolls out of sight, and given up
/// with Esc though another window is open behind.
#[test]
fn what_is_typed_in_the_window_is_kept_or_given_up() {
    let Some((mut h, _)) = on_sheet(|p| {
        for n in 1..=60 {
            add(p, &format!("A{n}"), "Text", "");
        }
    }) else {
        return;
    };
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Sheets);
    h.run();
    h.state_mut().open_keynotes();
    h.run();
    h.run();
    let type_over = |h: &mut Harness<'_, DriftApp>, field: &str, text: &str| {
        let at = h.get_by_label(field).rect().center();
        click(h, at);
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        h.run();
        h.event(Event::Text(text.into()));
        h.run();
        at
    };
    type_over(&mut h, "Text of A2", "Wrong");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(list(&h)[1], "A2|Text|", "given up");
    assert!(h.state().keynotes_open() && h.state().show_drawing_settings);
    // Scrolled away: it is kept.
    let at = type_over(&mut h, "Text of A3", "Kept");
    h.hover_at(at);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -900.0),
        phase: egui::TouchPhase::Move,
        modifiers: EguiModifiers::NONE,
    });
    // (A tooltip on its way in keeps painting.)
    h.run_steps(8);
    let empty = h.state().drawing.view.canvas_rect.left_bottom();
    h.hover_at(empty + egui::vec2(4.0, -4.0));
    h.run_steps(8);
    assert!(h.query_by_label("Text of A3").is_none(), "out of sight");
    assert_eq!(list(&h)[2], "A3|Kept|");
    // A key changed: its row is still in sight, elsewhere in the list.
    let mut keys = (4..60).map(|n| format!("Key of A{n}"));
    let key = keys.find(|k| h.query_by_label(k).is_some()).unwrap();
    type_over(&mut h, &key, "Z9");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    h.run();
    assert!(h.query_by_label("Key of Z9").is_some());
    // Rows pasted while a field has the keyboard are the list's.
    let count = list(&h).len();
    let at = h.get_by_label("Group of Z9").rect().center();
    click(&mut h, at);
    h.event(Event::Paste("B1\tPaint\nB2\tTile".into()));
    h.run();
    h.run();
    assert_eq!(list(&h).len(), count + 2);
}

/// A key changed by clicking in another row: that row stays under the pointer, and is typed in. One
/// that is refused as the window closes says so.
#[test]
fn a_changed_key_leaves_the_field_clicked_next_alone() {
    let Some((mut h, _)) = on_sheet(|p| {
        for n in 1..=60 {
            add(p, &format!("A{n}"), "Text", "");
        }
    }) else {
        return;
    };
    h.state_mut().open_keynotes();
    h.run();
    h.run();
    let type_over = |h: &mut Harness<'_, DriftApp>, field: &str, text: &str| {
        let at = h.get_by_label(field).rect().center();
        click(h, at);
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        h.run();
        h.event(Event::Text(text.into()));
        h.run();
    };
    type_over(&mut h, "Key of A2", "Z9");
    type_over(&mut h, "Text of A4", "Typed");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let all = list(&h);
    assert_eq!(all.last().unwrap(), "Z9|Text|");
    assert!(all.contains(&"A4|Typed|".to_owned()), "{all:?}");
    type_over(&mut h, "Key of A1", "A3");
    let x = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Close window")
        .rect()
        .center();
    // (A window pressed on paints on, and it fades out.)
    h.hover_at(x);
    h.run();
    button(&h, x, true);
    h.run_steps(2);
    button(&h, x, false);
    h.run_steps(8);
    assert!(!h.state().keynotes_open());
    assert!(list(&h).contains(&"A1|Text|".to_owned()));
    let said = h.state().status.as_ref().expect("it is said");
    assert_eq!(said.text, "Keynote not changed: A3 is in the list already");
}

/// The one in hand undone: the next click doesn't make an ordinary note.
#[test]
fn a_keynote_in_hand_that_goes_is_put_down() {
    let Some((mut h, p)) = on_sheet(|p| _ = add(p, "A3", "Board", "")) else {
        return;
    };
    let id = h.state().drawing.editor.doc.keynote_by_key("A3").unwrap();
    h.state_mut().set_tool(ToolKind::Note);
    h.state_mut().drawing.view.keynote_tool = Some(id);
    h.run();
    assert_eq!(h.state().keynote_in_hand(), Some(id));
    h.state_mut().drawing.editor.delete_keynote(id);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    let at = on_paper(&h, V(60.0, 60.0));
    click(&mut h, at);
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap();
    assert!(sheet.annotations.is_empty());
}

/// While a block is edited in place, the page is drawn from a copy of the drawing: a keynote added
/// and placed meanwhile is on it as it will print.
#[test]
fn a_keynote_placed_while_a_block_is_edited_is_on_the_page() {
    let mut on_other = None;
    let Some((mut h, p)) = on_sheet(|p| {
        let id = add(p, "A3", "Board", "");
        on_other = Some(id);
        let a = p.ed.doc.add_point(V(0.0, 500.0));
        let b = p.ed.doc.add_point(V(100.0, 500.0));
        let line = p.ed.doc.add_line(a, b).unwrap();
        p.ed.selection = [line].into();
        p.ed.make_block("Bench").unwrap();
        let mut t = PaperTable::new(TableSource::Keynotes, V(20.0, 285.0));
        t.shows = drift_core::Shows::Sheets;
        p.ed.doc
            .add_sheet_annotation(p.sheet, SheetAnnotation::Table(t))
            .unwrap();
    }) else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    let copy = ed.doc.instances().next().unwrap().0;
    ed.edit_block(copy);
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    page(&mut h);
    assert!(
        h.state().drawing.finished_preview.is_some(),
        "drawn from a copy"
    );
    let ed = &mut h.state_mut().drawing.editor;
    let new = Keynote {
        key: "B7".into(),
        text: "Tile".into(),
        group: String::new(),
    };
    let new = ed.new_keynote(&new).unwrap();
    ed.add_sheet_keynote(p.sheet, &[], V(60.0, 60.0), new)
        .unwrap();
    ed.add_sheet_keynote(p.other, &[], V(60.0, 60.0), on_other.unwrap())
        .unwrap();
    let words = page(&mut h);
    assert_eq!(words.iter().filter(|w| *w == "B7").count(), 2, "{words:?}");
    assert!(words.iter().any(|w| w == "A3"), "{words:?}");
}

#[test]
fn the_window_keeps_its_height_as_a_search_narrows_the_list() {
    let Some((mut h, _)) = on_sheet(|p| {
        for i in 0..30 {
            add(p, &format!("A{i}"), &format!("Board {i}"), "");
        }
    }) else {
        return;
    };
    h.state_mut().open_keynotes();
    h.run();
    h.run();
    let placed_at = |h: &Harness<'_, DriftApp>| {
        (
            h.get_by_label("Close window").rect(),
            h.get_by_label("Copy list").rect(),
        )
    };
    let before = placed_at(&h);
    // One found, then none.
    for typed in ["Board 17", "zz"] {
        let mut window = h.state_mut().drawing.keynotes_window.take().unwrap();
        window.search = typed.into();
        h.state_mut().drawing.keynotes_window = Some(window);
        for frame in 0..4 {
            h.run_steps(1);
            assert_eq!(placed_at(&h), before, "{typed}, frame {frame}");
        }
    }
    assert!(h.query_by_label("No keynote matches").is_some());
}
