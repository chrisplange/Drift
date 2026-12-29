//! A dock tall enough keeps a panel (the Inspector, as it comes) over its other panels'
//! tabs, so a list and what is picked in it are both in sight.

use super::*;

/// A window tall enough for a dock to show its kept panel over its tabs.
fn tall() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness_sized(1440.0, 900.0)?;
    h.run();
    Some(h)
}

#[test]
fn a_tall_dock_shows_the_inspector_over_the_other_panels_tabs() {
    let Some(mut h) = tall() else { return };
    let app = h.state();
    assert!(app.layout.stacked[1], "the right dock has the height");
    assert!(app.layout.is_shown(Panel::Inspector) && app.layout.is_shown(Panel::Layers));
    // Another panel asked for comes forward under the Inspector, which stays.
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let app = h.state();
    assert!(app.layout.is_shown(Panel::Inspector) && app.layout.is_shown(Panel::Sheets));
    assert!(!app.layout.is_shown(Panel::Layers));
    // The Inspector has a header of its own, over the tabs.
    let header = h.get_by_label("Nothing selected").rect();
    let tab = h
        .query_all_by_label("Sheets")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the Sheets tab");
    assert!(header.bottom() < tab.top(), "{header:?} over {tab:?}");
}

#[test]
fn a_sheet_picked_in_the_list_shows_in_the_inspector_over_it() {
    let Some(mut h) = tall() else { return };
    h.state_mut().new_sheet();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let sheet = h.state().drawing.editor.doc.sheets().next().unwrap().0;
    let label =
        crate::app::sheet_editor::sheet_label(h.state().drawing.editor.doc.sheet(sheet).unwrap());
    // (Its row in the list: the lowest thing of that name.)
    let row = h
        .get_all_by_label(&label)
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap()
        .center();
    h.hover_at(row);
    h.run();
    button(&h, row, true);
    h.run();
    button(&h, row, false);
    h.run();
    h.run();
    let app = h.state();
    assert_eq!(app.current_sheet(), Some(sheet));
    assert!(app.layout.is_shown(Panel::Sheets), "the list stays");
    assert!(app.layout.is_shown(Panel::Inspector));
    assert!(
        h.query_by_label("Sheet setup\u{2026}").is_some(),
        "the sheet's Inspector is in sight"
    );
}

#[test]
fn a_short_dock_shows_its_kept_panel_as_a_tab() {
    let Some(mut h) = harness() else { return };
    h.run();
    let app = h.state();
    assert!(!app.layout.stacked[1]);
    assert!(app.layout.is_shown(Panel::Inspector) && !app.layout.is_shown(Panel::Layers));
    h.state_mut().show_panel(Panel::Layers);
    h.run();
    let app = h.state();
    assert!(app.layout.is_shown(Panel::Layers) && !app.layout.is_shown(Panel::Inspector));
}

/// Where the Sheets list's one row is: the lowest thing with the sheet's name.
fn sheet_row(h: &Harness<'_, DriftApp>) -> Pos2 {
    let doc = &h.state().drawing.editor.doc;
    let label = crate::app::sheet_editor::sheet_label(doc.sheets().next().unwrap().1);
    let rows = h.get_all_by_label(&label).map(|n| n.rect().center());
    rows.max_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
}

#[test]
fn folding_the_kept_inspector_gives_the_tabs_the_height_until_it_is_asked_for() {
    let Some(mut h) = tall() else { return };
    h.state_mut().new_sheet();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let open = h.get_by_label("Add view").rect().top();
    let header = h.get_by_label("Fold Inspector").rect();
    super::sheets_panel::click_at(&mut h, header.left_center() + egui::vec2(60.0, 0.0));
    assert!(h.state().layout.is_shut(Panel::Inspector));
    assert!(h.query_by_label("Nothing selected").is_none(), "folded");
    let folded = h.get_by_label("Add view").rect().top();
    assert!(
        open - folded > 250.0,
        "the list starts {folded}, was {open}"
    );

    // A sheet picked in the list, and paper picked on the canvas, leave it folded.
    let row = sheet_row(&h);
    super::sheets_panel::click_at(&mut h, row);
    assert!(h.state().current_sheet().is_some());
    assert!(h.state().layout.is_shut(Panel::Inspector));
    let paper = h.state().drawing.view.canvas_rect.center();
    super::sheets_panel::click_at(&mut h, paper);
    assert!(h.state().layout.is_shut(Panel::Inspector));
    assert!(h.query_by_label("Sheet setup\u{2026}").is_none());

    // Asked for by name (View > Panels), it opens.
    h.state_mut().toggle_panel(Panel::Inspector);
    h.run();
    h.run();
    assert!(h.state().layout.is_shown(Panel::Inspector));
    assert!(h.query_by_label("Sheet setup\u{2026}").is_some());
    // And its header folds and opens it again.
    for shut in [true, false] {
        let act = if shut {
            "Fold Inspector"
        } else {
            "Open Inspector"
        };
        let header = h.get_by_label(act).rect();
        super::sheets_panel::click_at(&mut h, header.center());
        assert_eq!(h.state().layout.is_shut(Panel::Inspector), shut);
    }
}

/// A command that sends the user to a folded panel, or to the folded Views list in it, opens
/// what it speaks of: folded, the button would seem to do nothing.
#[test]
fn a_command_that_sends_the_user_to_a_folded_panel_opens_it() {
    let Some(mut h) = tall() else { return };
    let name = "North elevation";
    let id = super::sheets_panel::loose_views(&mut h, &[name])[0];
    h.state_mut().layout.keep_above(Panel::Sheets, true);
    h.run();
    // The list folded, then the panel it is in.
    let headings = h.get_all_by_label("Views").map(|n| n.rect());
    let views = headings.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    super::sheets_panel::click_at(&mut h, views.left_center() + egui::vec2(8.0, 0.0));
    assert!(h.query_by_label(name).is_none(), "the list is folded");
    let header = h.get_by_label("Fold Sheets").rect();
    super::sheets_panel::click_at(&mut h, header.center());
    assert!(h.state().layout.is_shut(Panel::Sheets));

    // The bar over the canvas, for the view picked: Sheets…
    h.state_mut().drawing.picked_view = Some(id);
    h.run();
    let button = h.get_by_label("Sheets\u{2026}").rect();
    let filter = h.get_by_label("Curve").rect();
    assert!(button.right() < filter.left(), "{button:?} {filter:?}");
    h.get_by_label("Sheets\u{2026}").click();
    h.run();
    h.run();
    assert!(h.state().layout.is_shown(Panel::Sheets));
    assert!(h.query_by_label(name).is_some(), "its row is in sight");

    // And the Layers panel, by Make layer current.
    h.state_mut().layout.keep_above(Panel::Layers, true);
    h.state_mut().layout.toggle_kept(crate::dock::Side::Right);
    h.run();
    assert!(h.state().layout.is_shut(Panel::Layers));
    let line = line(&mut h);
    h.state_mut().drawing.editor.selection = [line].into();
    h.state_mut().make_picked_layer_current(0.0);
    assert!(h.state().layout.is_shown(Panel::Layers));
}

/// A line to pick.
fn line(h: &mut Harness<'_, DriftApp>) -> drift_core::EntityId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(DVec2::ZERO);
    let b = ed.doc.add_point(DVec2::new(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    line
}
