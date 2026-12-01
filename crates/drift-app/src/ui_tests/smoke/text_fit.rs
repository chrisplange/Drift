//! Text that doesn't fit its room (#531): a name too long for its row ends in "…" at the row's
//! edge, and the row gives the whole of it in a tooltip; a name that fits has no tooltip.

use super::*;
use crate::theme::bar;
use egui_kittest::kittest::NodeT as _;

const LONG: &str = "Ground floor plan with the furniture layout and the finishes schedule";

/// The tab's hint.
const HINT: &str = "Drag to reorder; right-click for more";

/// A sheet showing a rectangle through one view, the Sheets panel in front. Returns the sheet
/// and its view.
fn sheet_and_view(h: &mut Harness<'_, DriftApp>) -> (drift_core::SheetId, drift_core::ViewId) {
    view(h, DVec2::new(-10.0, -10.0), DVec2::new(130.0, 90.0));
    rectangle(h, DVec2::ZERO, DVec2::new(120.0, 80.0), Fill::No);
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_by_label("New sheet").click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(h);
    let sheet = h.state().current_sheet().expect("a sheet");
    let view = h.state().drawing.editor.doc.sheet(sheet).unwrap().viewports[0].view;
    (sheet, view)
}

/// Name the sheet and the view `name`, and bring the Sheets panel to the front.
fn rename(
    h: &mut Harness<'_, DriftApp>,
    (sheet, view): (drift_core::SheetId, drift_core::ViewId),
    name: &str,
) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut s = ed.doc.sheet(sheet).unwrap().clone();
    s.name = name.to_owned();
    ed.doc.set_sheet(sheet, s);
    let mut v = ed.doc.view(view).unwrap().clone();
    v.name = name.to_owned();
    ed.doc.set_view(view, v);
    ed.commit("Rename");
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.run();
}

/// Tooltips showing now.
fn tooltips(h: &Harness<'_, DriftApp>) -> usize {
    h.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .iter()
            .filter(|l| l.order == egui::Order::Tooltip)
            .count()
    })
}

/// Hold the pointer still at `at` long enough for a tooltip.
fn hold(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    for _ in 0..30 {
        h.step();
    }
}

/// Move the pointer off onto the canvas, where no tooltip shows.
fn away(h: &mut Harness<'_, DriftApp>) {
    let off = h.state().drawing.view.canvas_rect.center();
    h.hover_at(off);
    for _ in 0..5 {
        h.step();
    }
}

/// The rows labelled `label` in the side panel (right of the canvas), top to bottom.
fn panel_rows(h: &Harness<'_, DriftApp>, label: &str) -> Vec<egui::Rect> {
    let canvas = h.state().drawing.view.canvas_rect;
    let mut rows: Vec<egui::Rect> = h
        .query_all_by_label(label)
        .map(|n| n.rect())
        .filter(|r| r.left() >= canvas.right())
        .collect();
    rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rows
}

/// The sheet's tab in the top bar.
fn tab(h: &Harness<'_, DriftApp>, label: &str) -> egui::Rect {
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .find(|r| r.bottom() <= bar::TOP)
        .expect("the sheet's tab")
}

/// Nodes labelled exactly `label` (a tooltip saying it adds one).
fn labelled(h: &Harness<'_, DriftApp>, label: &str) -> usize {
    h.query_all_by_label(label).count()
}

/// The Sheets panel's rows: a sheet or view name too long for the panel ends in "…" and its
/// row says the whole in a tooltip; a short one has none.
#[test]
fn smoke_long_sheet_and_view_names_have_a_tooltip() {
    let Some(mut h) = harness() else { return };
    let ids = sheet_and_view(&mut h);
    rename(&mut h, ids, LONG);
    let sheet = format!("A-101  {LONG}");
    // The sheet's row, in the list of sheets.
    let row = panel_rows(&h, &sheet)[0];
    let before = labelled(&h, &sheet);
    hold(&mut h, row.center());
    assert_eq!(tooltips(&h), 1, "a tooltip over the long sheet's row");
    assert_eq!(
        labelled(&h, &sheet),
        before + 1,
        "the tooltip names the sheet in full"
    );
    away(&mut h);
    // The view's row in the Views list (the last row named so: the one under its sheet comes
    // first), with its scale and where it is placed.
    let row = *panel_rows(&h, LONG).last().expect("the view's row");
    hold(&mut h, row.center());
    assert_eq!(tooltips(&h), 1, "a tooltip over the long view's row");
    away(&mut h);
    // Short names fit: no tooltips.
    rename(&mut h, ids, "Plan");
    let row = panel_rows(&h, "A-101  Plan")[0];
    hold(&mut h, row.center());
    assert_eq!(tooltips(&h), 0, "no tooltip over the short sheet's row");
    away(&mut h);
    let row = *panel_rows(&h, "Plan").last().expect("the view's row");
    hold(&mut h, row.center());
    assert_eq!(tooltips(&h), 0, "no tooltip over the short view's row");
}

/// A sheet's tab in the top bar too narrow for its name: the name ends in "…" and the tab's
/// tooltip gives it whole, above the tab's hint.
#[test]
fn smoke_a_long_sheet_tab_names_the_sheet_in_its_tooltip() {
    let Some(mut h) = harness() else { return };
    let ids = sheet_and_view(&mut h);
    rename(&mut h, ids, LONG);
    let label = format!("A-101  {LONG}");
    let at = tab(&h, &label).center();
    hold(&mut h, at);
    assert_eq!(
        labelled(&h, &format!("{label}\n{HINT}")),
        1,
        "the tab's tooltip names the sheet"
    );
    away(&mut h);
    // A short name fits its tab: the tooltip is the hint alone.
    rename(&mut h, ids, "Plan");
    let at = tab(&h, "A-101  Plan").center();
    hold(&mut h, at);
    assert_eq!(labelled(&h, HINT), 1, "the short tab's tooltip is its hint");
}

/// The palette open in a window `width` wide, `query` typed. Returns the harness and the label
/// and rect of the first row whose label starts with `query`.
fn palette_at(width: f32, query: &str) -> (Harness<'static, DriftApp>, String, egui::Rect) {
    let mut h = Harness::builder()
        .with_size([width, 800.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| DriftApp::new(cc));
    h.run();
    h.event(Event::Key {
        key: Key::K,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.run();
    h.run();
    type_text(&mut h, query);
    h.run();
    let (title, row) = h
        .query_all_by(|n| n.label().is_some_and(|l| l.starts_with(query)))
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .next()
        .expect("the command's row");
    (h, title, row)
}

/// The command palette in a narrow window: a command that can't run says why at the right of
/// its row; with no room for all of it, the reason ends in "…" and the row's tooltip gives the
/// command and the whole reason. In a wide window it fits, and there is no tooltip.
#[test]
fn smoke_a_cut_short_palette_row_says_it_all_in_a_tooltip() {
    const WHY: &str = "Pick two or more parallel dimensions";
    let Some(_) = harness() else { return };
    // Wide: the palette is 600 wide and the reason fits.
    let (mut h, title, row) = palette_at(1280.0, "Align picked dimensions");
    // The interface font is the system's (Segoe UI, SF, Noto or DejaVu), so how wide the reason
    // is differs by platform; measure it in that font.
    let why = h.ctx.fonts_mut(|f| {
        f.layout_no_wrap(
            WHY.to_owned(),
            egui::FontId::proportional(crate::theme::size::CAPTION),
            egui::Color32::WHITE,
        )
        .size()
        .x
    });
    hold(&mut h, row.center());
    assert_eq!(
        labelled(
            &h,
            &format!(
                "{title}
{WHY}"
            )
        ),
        0,
        "no tooltip at 1280 wide (the reason is {why} wide)"
    );
    // Narrow: below 632 the palette is the window less 32, its rows that less 16, and the reason
    // has half of a row less its icon (36) and right pad (8): (width - 92) / 2. Make that 16 short
    // of the reason, or 440 if that is narrower already.
    let narrow = (2.0 * (why - 16.0) + 92.0).min(440.0);
    let (mut h, title, row) = palette_at(narrow, "Align picked dimensions");
    assert!(
        (row.width() - (narrow - 48.0)).abs() < 1.0,
        "the row is the window less 48 (it is {} at {narrow})",
        row.width()
    );
    hold(&mut h, row.center());
    assert_eq!(
        labelled(
            &h,
            &format!(
                "{title}
{WHY}"
            )
        ),
        1,
        "a tooltip at {narrow} wide (the reason is {why} wide)"
    );
}
