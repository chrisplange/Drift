//! Notes typed live on the canvas, as in a design app (#431): the caret and the selection on
//! the note itself, Return for a new line, Esc or a click away to finish keeping the text.

use drift_core::{Annotation, AnnotationId, NoteStyle};

use super::*;

fn painter(h: &Harness<'_, DriftApp>) -> egui::Painter {
    egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        egui::Rect::EVERYTHING,
    )
}

/// The note's text as it is laid out on the canvas now.
fn note_text(h: &Harness<'_, DriftApp>, id: AnnotationId) -> crate::notes::NoteText {
    let map = h.state().canvas_map();
    h.state()
        .layout_notes(&painter(h), &map)
        .into_iter()
        .find(|l| l.id == id)
        .and_then(|l| l.text)
        .expect("the note is laid out")
}

/// On the note's text, just after the boundary before character `k`.
fn at_char(h: &Harness<'_, DriftApp>, id: AnnotationId, k: usize) -> Pos2 {
    let [foot, head] = note_text(h, id).caret_map(&painter(h)).caret(k);
    foot.lerp(head, 0.5) + egui::vec2(1.0, 0.0)
}

fn notes(h: &Harness<'_, DriftApp>) -> Vec<(AnnotationId, String, NoteStyle)> {
    h.state()
        .drawing
        .editor
        .doc
        .annotations()
        .filter_map(|(id, a)| match a {
            Annotation::Note { text, style, .. } => Some((id, text.clone(), style.clone())),
            _ => None,
        })
        .collect()
}

fn words(h: &Harness<'_, DriftApp>, id: AnnotationId) -> String {
    notes(h)
        .into_iter()
        .find(|n| n.0 == id)
        .map(|n| n.1)
        .expect("the note")
}

fn cursor(h: &Harness<'_, DriftApp>) -> Option<(usize, usize)> {
    h.state()
        .drawing
        .note_edit
        .as_ref()
        .and_then(|e| e.cursor())
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// `n` clicks in a row at `at`, quick enough to count as a double or triple click.
fn clicks(h: &mut Harness<'_, DriftApp>, at: Pos2, n: usize) {
    h.hover_at(at);
    h.run();
    // (The harness's frames are a quarter of a second apart: allow that between clicks,
    // and leave longer than that since any click before.)
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 0.6);
    for _ in 0..4 {
        h.step();
    }
    for _ in 0..n {
        button(h, at, true);
        h.step();
        button(h, at, false);
        h.step();
    }
    h.run();
}

/// A note placed with the Note tool on empty canvas, typing at once.
fn place_note(h: &mut Harness<'_, DriftApp>) -> AnnotationId {
    h.state_mut().set_tool(ToolKind::Note);
    h.run();
    let had: Vec<AnnotationId> = notes(h).iter().map(|n| n.0).collect();
    let at = screen(h, DVec2::new(-40.0, 20.0));
    clicks(h, at, 1);
    let new: Vec<_> = notes(h)
        .into_iter()
        .filter(|n| !had.contains(&n.0))
        .collect();
    let [(id, text, _)] = new.as_slice() else {
        panic!("one note placed: {new:?}");
    };
    assert!(text.is_empty());
    assert!(
        h.state().drawing.note_edit.is_some(),
        "placing a note starts typing at once"
    );
    *id
}

#[test]
fn a_note_is_typed_straight_onto_the_canvas() {
    let Some(mut h) = harness() else { return };
    let before = depth(&h);
    let id = place_note(&mut h);
    let width = note_text(&h, id).rect.width();

    // Typing goes into the note as it is typed: its frame grows with it.
    h.event(Event::Text("SEE DETAIL".into()));
    h.run();
    assert_eq!(words(&h, id), "SEE DETAIL", "straight into the note");
    assert!(
        note_text(&h, id).rect.width() > width + 20.0,
        "the note's frame follows the text"
    );
    assert_eq!(cursor(&h), Some((10, 10)));
    // Return adds a line.
    h.key_press(Key::Enter);
    h.run();
    h.event(Event::Text("A-101".into()));
    h.run();
    assert_eq!(words(&h, id), "SEE DETAIL\nA-101");
    assert!(
        h.state().drawing.note_edit.is_some(),
        "Return doesn't finish"
    );
    assert_eq!(
        depth(&h),
        before + 1,
        "placing and typing are one undo step"
    );

    // A click on the text puts the caret at the character clicked.
    {
        let at = at_char(&h, id, 4);
        clicks(&mut h, at, 1);
    }
    assert_eq!(cursor(&h), Some((4, 4)), "the caret where the click was");
    assert_eq!(
        words(&h, id),
        "SEE DETAIL\nA-101",
        "the click typed nothing"
    );
    // Down, End, Home and Up go by the lines as set.
    h.key_press(Key::ArrowDown);
    h.run();
    let (down, _) = cursor(&h).unwrap();
    assert!((11..=16).contains(&down), "on the second line: {down}");
    h.key_press(Key::End);
    h.run();
    assert_eq!(cursor(&h), Some((16, 16)));
    h.key_press(Key::Home);
    h.run();
    assert_eq!(cursor(&h), Some((11, 11)));
    h.key_press(Key::ArrowUp);
    h.run();
    let (up, _) = cursor(&h).unwrap();
    assert!(up <= 10, "on the first line: {up}");
    save_png("drift_ui_note_caret.png", &mut h);

    // A double click selects a word, a triple click a line, Ctrl+A everything.
    {
        let at = at_char(&h, id, 6);
        clicks(&mut h, at, 2);
    }
    assert_eq!(cursor(&h), Some((10, 4)), "DETAIL");
    {
        let at = at_char(&h, id, 13);
        clicks(&mut h, at, 3);
    }
    assert_eq!(cursor(&h), Some((16, 11)), "the second line");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    let (a, b) = cursor(&h).unwrap();
    assert_eq!((a.min(b), a.max(b)), (0, 16), "all of it");
    save_png("drift_ui_note_selection.png", &mut h);

    // Ctrl+B and Ctrl+I switch the whole note's bold and italic, a step each.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::I);
    h.run();
    let style = notes(&h)[0].2.clone();
    assert!(style.bold && style.italic, "{style:?}");
    assert_eq!(depth(&h), before + 3);
    assert_eq!(words(&h, id), "SEE DETAIL\nA-101", "the keys typed nothing");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    assert!(!notes(&h)[0].2.bold, "Ctrl+B again: not bold");

    // Esc finishes and keeps the text.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.state().drawing.note_edit.is_none());
    assert_eq!(words(&h, id), "SEE DETAIL\nA-101", "Esc keeps the text");

    // Ctrl+Z undoes it: the styles, then the note and its words together.
    for _ in 0..3 {
        h.state_mut().undo();
    }
    h.run();
    assert_eq!(notes(&h)[0].2, NoteStyle::default());
    assert_eq!(words(&h, id), "SEE DETAIL\nA-101");
    h.state_mut().undo();
    h.run();
    assert!(notes(&h).is_empty());
    assert_eq!(depth(&h), before);
}

#[test]
fn a_note_is_typed_into_again_from_a_double_click_and_a_click_away_finishes() {
    let Some(mut h) = harness() else { return };
    let id = place_note(&mut h);
    h.event(Event::Text("TYP.".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().set_tool(ToolKind::Select);
    h.run();
    assert!(h.state().drawing.note_edit.is_none());
    let before = depth(&h);

    // A double click on the note types into it, the caret where it was clicked.
    {
        let at = at_char(&h, id, 3);
        clicks(&mut h, at, 2);
    }
    assert!(
        h.state().drawing.note_edit.is_some(),
        "typing into the note"
    );
    assert_eq!(cursor(&h), Some((3, 3)));
    h.event(Event::Text(" 4".into()));
    h.run();
    assert_eq!(words(&h, id), "TYP 4.");
    // A click away finishes, keeping the text. (On empty canvas, clear of the note: with the
    // slim rail the canvas's middle is further left, and the point this used fell on the
    // status bar's controls.)
    {
        let at = screen(&h, DVec2::new(60.0, -60.0));
        clicks(&mut h, at, 1);
    }
    assert!(h.state().drawing.note_edit.is_none());
    assert_eq!(words(&h, id), "TYP 4.");
    assert_eq!(depth(&h), before + 1, "the typing is one undo step");
    h.state_mut().undo();
    h.run();
    assert_eq!(words(&h, id), "TYP.");
}

#[test]
fn a_new_note_left_empty_goes_with_the_step_that_placed_it() {
    let Some(mut h) = harness() else { return };
    let before = depth(&h);
    place_note(&mut h);
    assert_eq!(depth(&h), before + 1);
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.state().drawing.note_edit.is_none());
    assert!(notes(&h).is_empty(), "the empty note is gone");
    assert_eq!(depth(&h), before, "and so is the step that placed it");

    // Typed into and emptied again: the same.
    place_note(&mut h);
    h.event(Event::Text("X".into()));
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(notes(&h).is_empty());
    assert_eq!(depth(&h), before);
}

/// A plain text's bold and italic, as a note's (#502): Ctrl+B and Ctrl+I while typing it, a
/// step each, and the inspector's buttons.
#[test]
fn a_plain_text_is_made_bold_and_italic_while_typing_and_from_the_inspector() {
    let Some(mut h) = harness() else { return };
    let text = |h: &Harness<'_, DriftApp>, id| {
        h.state()
            .drawing
            .editor
            .doc
            .text(id)
            .cloned()
            .expect("the text")
    };
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::T);
    h.run();
    click_world(&mut h, DVec2::new(-60.0, 10.0));
    h.run();
    let id = h
        .state()
        .drawing
        .editor
        .editing_text
        .expect("typing in place");
    h.event(Event::Text("HELLO".into()));
    h.run();
    let before = depth(&h);
    let plain_width = h.state().drawing.editor.text_outline(id).unwrap().bounds;

    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::I);
    h.run();
    let t = text(&h, id);
    assert!(t.bold && t.italic, "{t:?}");
    assert_eq!(t.text, "HELLO", "the keys typed nothing");
    assert_eq!(depth(&h), before + 2, "a step each");
    assert_eq!(
        h.state().drawing.editor.editing_text,
        Some(id),
        "still typing"
    );
    let bold = h.state().drawing.editor.text_outline(id).unwrap().bounds;
    assert!(
        bold.max.x - bold.min.x > plain_width.max.x - plain_width.min.x,
        "bold letters are wider: {bold:?} {plain_width:?}"
    );
    // Typing after it is a step of its own.
    h.event(Event::Text("!".into()));
    h.run();
    assert_eq!(text(&h, id).text, "HELLO!");
    assert_eq!(depth(&h), before + 3);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    assert!(!text(&h, id).bold, "Ctrl+B again: not bold");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.editing_text, None);

    // Undo steps back through them: bold again, the typing, italic, bold.
    h.state_mut().undo();
    h.run();
    assert!(text(&h, id).bold);
    h.state_mut().undo();
    h.run();
    assert_eq!(text(&h, id).text, "HELLO");
    h.state_mut().undo();
    h.run();
    assert!(!text(&h, id).italic && text(&h, id).bold);
    h.state_mut().undo();
    h.run();
    let t = text(&h, id);
    assert!(!t.bold && !t.italic && t.text == "HELLO", "{t:?}");

    // The inspector's buttons set them too.
    h.state_mut().drawing.editor.selected_texts = [id].into();
    h.run();
    h.get_by_label("B").click();
    h.run();
    assert!(text(&h, id).bold, "the inspector's B");
    h.get_by_label("I").click();
    h.run();
    assert!(text(&h, id).italic, "the inspector's I");
    h.state_mut().undo();
    h.run();
    assert!(!text(&h, id).italic && text(&h, id).bold, "a step each");
}

/// Ctrl+B with a word selected makes that word bold and leaves the rest: one undo step, and
/// again takes it off. Typing at its end goes on bold.
#[test]
fn ctrl_b_on_a_selection_bolds_only_that_part() {
    let Some(mut h) = harness() else { return };
    let id = place_note(&mut h);
    h.event(Event::Text("SEE DETAIL A".into()));
    h.run();
    let before = depth(&h);
    let at = at_char(&h, id, 6);
    clicks(&mut h, at, 2);
    assert_eq!(cursor(&h), Some((10, 4)), "DETAIL");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    let bold = |h: &Harness<'_, DriftApp>| {
        let style = notes(h)[0].2.clone();
        assert!(!style.bold, "the note itself isn't");
        let parts: Vec<_> = style.runs.iter().map(|r| (r.at, r.len, r.bold)).collect();
        parts
    };
    assert_eq!(bold(&h), [(4, 6, Some(true))]);
    assert_eq!(depth(&h), before + 1, "a step of its own");
    assert_eq!(cursor(&h), Some((10, 4)), "still selected");
    h.run();
    save_png("drift_ui_note_part_bold.png", &mut h);
    // Again: not bold.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    assert_eq!(bold(&h), []);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    // Typing at the end of it goes on being bold, and what is typed before it moves it.
    h.key_press(Key::ArrowRight);
    h.run();
    h.event(Event::Text("S".into()));
    h.run();
    assert_eq!(words(&h, id), "SEE DETAILS A");
    assert_eq!(bold(&h), [(4, 7, Some(true))]);
    h.key_press(Key::Home);
    h.run();
    h.event(Event::Text("X".into()));
    h.run();
    assert_eq!(bold(&h), [(5, 7, Some(true))]);
    // A letter taken off the end of the note leaves it bold, however the note was typed.
    h.key_press(Key::End);
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(words(&h, id), "XSEE DETAILS ");
    assert_eq!(bold(&h), [(5, 7, Some(true))]);
    h.event(Event::Text("A".into()));
    h.run();
    let at = at_char(&h, id, 7);
    clicks(&mut h, at, 2);
    h.event(Event::Text("Q".into()));
    h.run();
    assert_eq!(words(&h, id), "XSEE Q A");
    // Underlined with Ctrl+U, not deleted to the start of the line.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::U);
    h.run();
    assert_eq!(words(&h, id), "XSEE Q A");
    assert!(notes(&h)[0].2.underline);
}

/// Words deleted while typing and taken back with Ctrl+Z are bold where they were.
#[test]
fn words_taken_back_while_typing_are_bold_again() {
    let Some(mut h) = harness() else { return };
    let id = place_note(&mut h);
    h.event(Event::Text("SEE DETAIL A".into()));
    h.run();
    let at = at_char(&h, id, 6);
    clicks(&mut h, at, 2);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::B);
    h.run();
    let was = notes(&h)[0].2.clone();
    assert_eq!(was.runs.len(), 1);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(words(&h, id), "");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    h.run();
    assert_eq!(words(&h, id), "SEE DETAIL A");
    assert_eq!(notes(&h)[0].2, was);
}

/// The caret goes where a turned, numbered note is clicked, and stands as the note does.
#[test]
fn the_caret_is_on_a_turned_numbered_note() {
    let Some(mut h) = harness() else { return };
    let id = place_note(&mut h);
    h.event(Event::Text("ONE".into()));
    h.key_press(Key::Enter);
    h.run();
    h.event(Event::Text("TWO".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().set_tool(ToolKind::Select);
    h.run();
    {
        let doc = &mut h.state_mut().drawing.editor.doc;
        let mut a = doc.annotation(id).unwrap().clone();
        if let Annotation::Note { style, .. } = &mut a {
            style.angle = 60.0;
            style.list = drift_core::NoteList::Numbers;
        }
        doc.begin();
        doc.set_annotation(id, a).unwrap();
        h.state_mut().drawing.editor.commit("Turn");
    }
    h.run();
    let at = at_char(&h, id, 5);
    clicks(&mut h, at, 2);
    h.run();
    assert!(h.state().drawing.note_edit.is_some(), "typed into");
    let at = at_char(&h, id, 5);
    clicks(&mut h, at, 1);
    assert_eq!(cursor(&h), Some((5, 5)), "in TWO");
    let [foot, head] = note_text(&h, id).caret_map(&painter(&h)).caret(5);
    let up = (head - foot).normalized();
    let want = egui::Vec2::angled(-60f32.to_radians()).rot90();
    assert!((up - want).length() < 0.01, "{up:?} {want:?}");
    h.key_press(Key::End);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    save_png("drift_ui_note_turned_list.png", &mut h);
}
