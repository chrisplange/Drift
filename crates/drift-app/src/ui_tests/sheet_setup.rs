//! Sheet setup (#662): the dialog that holds what is set once for a sheet, the Inspector's
//! one-line summary of it, the places that open it, and its undo steps.

use super::*;
use drift_core::{PaperSize, Sheet, SheetColours, SheetId};

/// Two empty sheets, the first on the canvas with its paper picked, in a window `w` by `h`.
fn on_a_sheet(w: f32, h: f32) -> Option<(Harness<'static, DriftApp>, [SheetId; 2])> {
    let mut h = harness_sized(w, h)?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    let a = h.state_mut().add_sheet();
    let b = h.state_mut().add_sheet();
    h.state_mut().show_sheet(Some(a));
    whole_view(&mut h);
    h.state_mut().show_panel(Panel::Inspector);
    h.state_mut().status = None;
    h.run();
    h.run();
    Some((h, [a, b]))
}

fn sheet(h: &Harness<'_, DriftApp>, id: SheetId) -> Sheet {
    h.state().drawing.editor.doc.sheet(id).unwrap().clone()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// Choose `item` in the menu showing `now`.
fn choose(h: &mut Harness<'_, DriftApp>, now: &str, item: &str) {
    h.get_by_value(now).click();
    h.run();
    h.get_by_label(item).click();
    h.run();
    h.run();
}

/// Click in the text field on the row named `label`, at its end.
fn focus_row(h: &mut Harness<'_, DriftApp>, label: &str) {
    let row = h.get_by_label(label).rect();
    let at = h
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .find(|r| r.y_range().contains(row.center().y) && r.left() >= row.right())
        .expect("a field on the row");
    let at = at.right_center() - egui::vec2(12.0, 0.0);
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

fn right_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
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

#[test]
fn the_inspector_sums_the_sheet_up_and_opens_its_setup() {
    let Some((mut h, [a, _])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    assert!(h.query_by_label("A3 landscape · Color").is_some());
    for gone in ["Number", "Size", "Checked", "Logo", "Add revision", "Load…"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} in the Inspector");
    }
    save_png("drift_ui_sheet_summary.png", &mut h);
    h.get_by_label("Sheet setup…").click();
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    // The menus, each choice an undo step, and the summary follows.
    let before = depth(&h);
    choose(&mut h, "A3 (297 × 420 mm)", "ANSI B (11 × 17 in)");
    choose(&mut h, "Landscape", "Portrait");
    choose(&mut h, "Color", "Grayscale");
    let s = sheet(&h, a);
    assert_eq!(s.paper, PaperSize::AnsiB);
    assert!(s.portrait);
    assert_eq!(s.colours, SheetColours::Greyscale);
    assert_eq!(depth(&h), before + 3, "a step for each");
    assert!(h.query_by_label("ANSI B portrait · Grayscale").is_some());
}

#[test]
fn each_visit_to_a_field_is_one_undo_step() {
    let Some((mut h, [a, b])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    h.state_mut().open_sheet_setup(a);
    h.run();
    h.run();
    let (before, was) = (depth(&h), sheet(&h, a));
    focus_row(&mut h, "Name");
    for c in [" ", "p", "l", "a", "n"] {
        type_text(&mut h, c);
    }
    assert_eq!(sheet(&h, a).name, format!("{} plan", was.name));
    assert_eq!(depth(&h), before + 1, "one step, not one a letter");
    focus_row(&mut h, "Drawn by");
    type_text(&mut h, "C");
    type_text(&mut h, "P");
    assert_eq!(sheet(&h, a).fields.author, "CP");
    assert_eq!(depth(&h), before + 2, "another field, another step");
    // A revision: added in one step, by whoever drew the sheet.
    h.get_by_label("Add revision").scroll_to_me();
    h.run();
    h.get_by_label("Add revision").click();
    h.run();
    let s = sheet(&h, a);
    assert_eq!((s.revisions.len(), depth(&h)), (1, before + 3));
    assert_eq!((&*s.revisions[0].rev, &*s.revisions[0].by), ("A", "CP"));
    // Esc closes it and keeps what was typed; undo then steps back through it.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup);
    assert_eq!(sheet(&h, a), s);
    for _ in 0..3 {
        h.state_mut().undo();
    }
    assert_eq!(sheet(&h, a), was);
    assert_eq!(sheet(&h, b).name, "Sheet 2", "the other sheet is untouched");
}

#[test]
fn esc_closes_an_open_menu_before_the_dialog() {
    let Some((mut h, [a, _])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    h.state_mut().open_sheet_setup(a);
    h.run();
    h.run();
    let before = depth(&h);
    h.get_by_value("Landscape").click();
    h.run();
    assert!(h.query_by_label("Portrait").is_some());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.query_by_label("Portrait").is_none(), "the menu closed");
    assert!(h.state().show_sheet_setup, "the dialog stays");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup);
    assert_eq!(depth(&h), before, "nothing changed");
}

#[test]
fn sheet_setup_opens_from_a_tab_the_paper_and_the_palette() {
    let Some((mut h, [a, b])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    // Another sheet's tab: that sheet shows, with its setup.
    let tab = h
        .query_all_by_label("A-102  Sheet 2")
        .map(|n| n.rect())
        .min_by(|p, q| p.top().total_cmp(&q.top()))
        .expect("its tab");
    right_click(&mut h, tab.center());
    let item = |h: &Harness<'_, DriftApp>, near: Pos2| {
        h.query_all_by_label("Sheet setup…")
            .map(|n| n.rect().center())
            .min_by(|p, q| p.distance(near).total_cmp(&q.distance(near)))
            .expect("in the menu")
    };
    let at = item(&h, tab.center());
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    button(&h, at, false);
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    assert_eq!(h.state().current_sheet(), Some(b));
    h.key_press(Key::Escape);
    h.run();
    // Bare paper.
    h.state_mut().show_sheet(Some(b));
    h.run();
    let middle = h.state().drawing.view.canvas_rect.center();
    right_click(&mut h, middle);
    let at = item(&h, middle);
    assert!(at.distance(middle) < 200.0, "a menu at the pointer");
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    button(&h, at, false);
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    // Showing another sheet shows its setup; the model closes it.
    h.state_mut().show_sheet(Some(a));
    h.run();
    assert!(h.state().show_sheet_setup);
    h.state_mut().show_sheet(None);
    h.run();
    assert!(!h.state().show_sheet_setup);
    // The command: only on a sheet.
    use crate::commands::When;
    assert!(!When::Sheet.holds(h.state_mut()));
    h.state_mut().show_sheet(Some(a));
    assert!(When::Sheet.holds(h.state_mut()));
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::K);
    h.run();
    type_text(&mut h, "sheet setup");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().show_sheet_setup);
}

/// The dialog and the summary at the window sizes the interface is reviewed at, in both looks.
#[test]
fn sheet_setup_fits_the_window() {
    for (w, tall) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        let Some((mut h, [a, _])) = on_a_sheet(w, tall) else {
            return;
        };
        for dark in [true, false] {
            h.ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            h.state_mut().open_sheet_setup(a);
            h.run();
            if dark {
                for _ in 0..2 {
                    h.get_by_label("Add revision").click();
                    h.run();
                }
            }
            h.run();
            h.run();
            let add = h.get_by_label("Add revision").rect();
            let dialog = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new("Sheet setup")))
                .expect("the dialog");
            assert!(
                dialog.contains_rect(add) && dialog.top() >= 0.0 && dialog.bottom() <= tall,
                "all of it shows: {add:?} in {dialog:?}"
            );
            let look = if dark { "dark" } else { "light" };
            save_png(&format!("drift_ui_sheet_setup_{w}_{look}.png"), &mut h);
        }
        // Project settings opens Drawing settings in front of it; Esc closes the front one.
        h.get_by_label("Project settings…").click();
        h.run();
        h.run();
        save_png(&format!("drift_ui_sheet_setup_{w}_project.png"), &mut h);
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().show_drawing_settings && h.state().show_sheet_setup);
        h.get_by_label("Project settings…").click();
        h.run();
        h.run();
        // (Its title, showing to the left of the other: the window has the same name.)
        let title = h
            .query_all_by_label("Sheet setup")
            .map(|n| n.rect())
            .min_by(|a, b| a.height().total_cmp(&b.height()))
            .expect("its title")
            .left_center();
        h.hover_at(title);
        h.run();
        button(&h, title, true);
        h.run();
        button(&h, title, false);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().show_drawing_settings && !h.state().show_sheet_setup);
    }
}
