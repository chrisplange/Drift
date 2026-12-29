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

/// A file name with no spaces to break at, as an underlay's often is.
const LONG_FILE: &str =
    "Ground_floor_plan_with_the_furniture_layout_and_finishes_schedule_rev_C.pdf";

/// The Layers panel docked on the right and in front, at the dock's own width. Returns the
/// canvas's right edge (the dock's left).
fn layers_docked(h: &mut Harness<'_, DriftApp>) -> f32 {
    h.state_mut()
        .layout
        .move_to(Panel::Layers, Place::Dock(crate::dock::Side::Right), None);
    h.state_mut().layout.active[1] = Some(Panel::Layers);
    h.run_steps(6);
    h.state().drawing.view.canvas_rect.right()
}

/// An underlay with a long name and file name, its pictures on a layer with a long name: the
/// picked card ends each of them in "…" (the whole in a tooltip), with the Arrange steps as
/// icon buttons and the quarter turns beside the angle, so the docked Layers panel doesn't grow for it and nothing runs past its edge (#531).
#[test]
fn smoke_a_long_named_underlay_fits_the_layers_panel() {
    let Some(mut h) = harness() else { return };
    let edge = layers_docked(&mut h);
    {
        let ed = &mut h.state_mut().drawing.editor;
        let layer = ed.add_layer(LONG);
        let mut u =
            drift_core::Underlay::new(LONG_FILE, format!("{LONG_FILE}, page 2"), Vec::new());
        u.images = std::sync::Arc::new(vec![drift_core::underlays::UnderlayImage {
            width: 1,
            height: 1,
            rgba: std::sync::Arc::new(vec![0, 255, 255, 255]),
            at: DVec2::ZERO,
            across: DVec2::new(24.0, 0.0),
            down: DVec2::new(0.0, -10.0),
            jpeg: None,
        }]);
        u.layer = Some(layer);
        ed.doc.begin();
        let id = ed.doc.add_underlay(u);
        ed.commit("Underlay");
        ed.selected_underlay = Some(id);
    }
    h.run_steps(6);
    save_png("drift_ui_long_underlay.png", &mut h);
    let over = h.state().panel_overflow(Panel::Layers);
    let now = h.state().drawing.view.canvas_rect.right();
    assert!(over < 0.5, "the card runs {over} past the panel");
    assert!(
        now >= edge - 0.5,
        "the dock grew for the card: its edge moved from {edge} to {now}"
    );
    assert!(
        h.query_by_label("Send to back").is_some()
            && h.query_by_label("Turn 90° clockwise").is_some()
            && h.query_by_label("Turn 90° anticlockwise").is_some(),
        "the last Arrange button and both turn buttons are there"
    );
}

/// Open the view's menu by a right-click on its row in the Views list.
fn open_view_menu(h: &mut Harness<'_, DriftApp>, view: drift_core::ViewId) {
    let title = h
        .state()
        .drawing
        .editor
        .doc
        .view(view)
        .unwrap()
        .title()
        .to_owned();
    h.get_all_by_label(&title).last().unwrap().scroll_to_me();
    h.run();
    let at = h.get_all_by_label(&title).last().unwrap().rect().center();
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

/// A menu item naming a sheet with a long name: no wider than the cap, its name ending in "…",
/// and the whole in its tooltip (#531). A short name has no tooltip.
#[test]
fn smoke_a_long_sheet_name_in_a_menu_is_capped() {
    let Some(mut h) = harness() else { return };
    let ids = sheet_and_view(&mut h);
    let (_, view) = ids;
    rename(&mut h, ids, LONG);
    h.state_mut().drawing.picked_view = Some(view);
    h.run();
    open_view_menu(&mut h, view);
    let label = format!("Place again on A-101  {LONG}");
    let item = h
        .query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Place again on")))
        .map(|n| n.rect())
        .next()
        .expect("Place again on the view's menu");
    assert!(
        item.width() <= crate::theme::MENU_NAME_WIDTH + 0.5,
        "the item is {} wide",
        item.width()
    );
    let before = labelled(&h, &label);
    hold(&mut h, item.center());
    assert_eq!(
        labelled(&h, &label),
        before + 1,
        "the tooltip names the sheet"
    );
    h.key_press(Key::Escape);
    h.run();
    // A short name fits: no tooltip.
    rename(&mut h, ids, "Plan");
    open_view_menu(&mut h, view);
    let item = h
        .query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Place again on")))
        .map(|n| n.rect())
        .next()
        .expect("Place again on the view's menu");
    hold(&mut h, item.center());
    assert_eq!(tooltips(&h), 0, "no tooltip for a short name");
}

/// A dialog whose title names the file: a long file name with no spaces wraps inside the
/// dialog instead of running past its edge (#531). A dialog with a close button keeps its
/// title and button on one line.
#[test]
fn smoke_a_long_file_name_wraps_in_a_dialog_title() {
    let Some(mut h) = harness() else { return };
    h.state_mut().drawing.file.name = LONG_FILE.to_owned();
    h.state_mut().drawing.lossy_save = Some(false);
    h.run_steps(3);
    save_png("drift_ui_long_dialog_title.png", &mut h);
    let title = h
        .query_by_label(&format!("Save {LONG_FILE}?"))
        .expect("the dialog's title")
        .rect();
    let cancel = h.get_by_label("Cancel").rect();
    assert!(
        title.right() <= cancel.right() + 0.5,
        "the title {title:?} runs past the dialog's buttons {cancel:?}"
    );
    assert!(title.height() > 30.0, "it wraps: {title:?}");
    h.get_by_label("Cancel").click();
    h.run();
    // A closable dialog: its short title and the close button share the first line.
    h.state_mut().show_shortcuts = true;
    h.run_steps(3);
    save_png("drift_ui_shortcuts_title.png", &mut h);
    // (The window is named so too: the title is the smaller of the two.)
    let title = h
        .query_all_by_label("Keyboard shortcuts")
        .map(|n| n.rect())
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the dialog's title");
    let close = h
        .query_all_by_label("Close window")
        .map(|n| n.rect())
        .find(|r| (r.center().y - title.center().y).abs() < 12.0)
        .expect("the close button beside the title");
    assert!(close.left() > title.right(), "{title:?} {close:?}");
}

/// Screens for #531's first "Done when": the app at 3440×1440, at 4K and in a narrow window,
/// with long names everywhere a user names something (a sheet, a view, a layer, an underlay,
/// a block found by the Blocks search), each panel in front in turn. Writes
/// `target/tmp/drift_531_<size>_<panel>.png` and says how far each panel's contents ran past
/// it (0 everywhere is the goal). Ignored: rendering 4K is slow under the software renderer.
/// `cargo test -p drift-app screens_531 -- --ignored --nocapture`
#[test]
#[ignore = "writes screenshots for review (#531)"]
fn screens_531_long_names_at_each_size() {
    if !crate::test_gpu::available() {
        return;
    }
    let mut over_all = Vec::new();
    for (tag, size) in [
        ("3440x1440", [3440.0, 1440.0]),
        ("4k", [3840.0, 2160.0]),
        ("narrow", [900.0, 700.0]),
    ] {
        let mut h = Harness::builder()
            .with_size(size)
            .wgpu_setup(crate::test_gpu::setup())
            .build_eframe(|cc| DriftApp::new(cc));
        h.run();
        let ids = sheet_and_view(&mut h);
        rename(&mut h, ids, LONG);
        {
            let ed = &mut h.state_mut().drawing.editor;
            let start = ed.doc.current_layer();
            let layer = ed.add_layer(LONG);
            ed.set_current_layer(start);
            let mut u =
                drift_core::Underlay::new(LONG_FILE, format!("{LONG_FILE}, page 2"), Vec::new());
            u.layer = Some(layer);
            ed.doc.begin();
            let id = ed.doc.add_underlay(u);
            let a = ed.doc.add_point(DVec2::new(200.0, 0.0));
            let b = ed.doc.add_point(DVec2::new(260.0, 0.0));
            let line = ed.doc.add_line(a, b).unwrap();
            ed.doc.set_entity_layer(line, layer).unwrap();
            ed.commit("Long names");
            ed.selected_underlay = Some(id);
            ed.selection = [line].into();
        }
        h.state_mut().drawing.file.name = LONG_FILE.to_owned();
        h.state_mut().block_search = "ground".into();
        for panel in [
            Panel::Inspector,
            Panel::Layers,
            Panel::Sheets,
            Panel::Blocks,
            Panel::Parameters,
        ] {
            h.state_mut().show_panel(panel);
            h.run_steps(6);
            save_png(
                &format!("drift_531_{tag}_{panel:?}.png").to_lowercase(),
                &mut h,
            );
            let over = h.state().panel_overflow(panel);
            eprintln!("{tag} {panel:?}: runs {over:.1} past the panel");
            over_all.push((tag, panel, over));
        }
    }
    let past: Vec<_> = over_all.iter().filter(|(_, _, o)| *o >= 0.5).collect();
    assert!(
        past.is_empty(),
        "panels whose contents run past them: {past:?}"
    );
}
