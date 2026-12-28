//! Scroll bars come and go without moving what is beside them: a page is as wide scrolled as
//! not, and the rail's tiles keep their place when it scrolls.

use super::*;
use crate::app::start_ui::DrawingPage;

/// The scroll bars showing between `left` and `right`.
fn bars(h: &Harness<'_, DriftApp>, left: f32, right: f32) -> usize {
    h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ScrollBar))
        .filter(|n| n.rect().left() >= left && n.rect().right() <= right)
        .count()
}

/// The left and right edges of the menus in the dialog that is open, and whether it has a
/// scroll bar.
fn menus(h: &Harness<'_, DriftApp>) -> (Vec<(f32, f32)>, bool) {
    let right = h.get_by_label("Close window").rect().right();
    let left = right - 560.0;
    let all = h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ComboBox));
    let edges = all
        .map(|n| n.rect())
        // (Not the status bar's, behind it.)
        .filter(|r| r.left() > left && r.right() <= right && r.width() > 200.0)
        .map(|r| (r.left(), r.right()))
        .collect();
    (edges, bars(h, left, right) > 0)
}

#[test]
fn a_settings_page_is_as_wide_scrolled_as_not() {
    let Some(mut h) = harness() else { return };
    open_drawing_settings_on(&mut h, DrawingPage::Drafting);
    h.run_steps(3);
    let (fits, scrolls) = menus(&h);
    assert!(!fits.is_empty(), "the page has menus");
    assert!(!scrolls, "all of it shows at 1280 x 800");
    // Too short a window for all of it: the bar appears, and nothing moves sideways as it does.
    h.set_size(egui::vec2(1280.0, 360.0));
    let mut scrolled = false;
    for frame in 0..8 {
        h.run_steps(1);
        let (edges, scrolls) = menus(&h);
        scrolled |= scrolls;
        for edge in edges {
            assert!(
                fits.contains(&edge),
                "frame {frame}: {edge:?}, was {fits:?}"
            );
        }
    }
    assert!(scrolled, "it scrolls at 1280 x 360");
    assert!(!menus(&h).0.is_empty());
}

#[test]
fn the_rails_tiles_stay_put_when_it_scrolls() {
    let Some(mut h) = harness_sized(1280.0, 560.0) else {
        return;
    };
    let tile = |h: &Harness<'_, DriftApp>| {
        let mut lines = h.query_all_by_label("Line").map(|n| n.rect());
        lines.rfind(|r| r.left() < 100.0).expect("on the rail")
    };
    let edge = h.state().drawing.view.canvas_rect.left();
    let before = tile(&h);
    assert_eq!(bars(&h, 0.0, edge), 0, "it all shows");
    h.set_size(egui::vec2(1280.0, 400.0));
    h.run_steps(4);
    assert!(bars(&h, 0.0, edge) > 0, "it scrolls");
    assert_eq!(tile(&h).x_range(), before.x_range());
    // The bar is in the rail's margin, off the tiles.
    let bar = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ScrollBar))
        .map(|n| n.rect())
        .find(|r| r.right() <= edge)
        .unwrap();
    let tiles = h.query_all_by(|n| n.label().is_some()).map(|n| n.rect());
    for tile in tiles.filter(|r| r.right() < edge && r.top() > 100.0 && r.width() > 20.0) {
        assert!(tile.right() <= bar.left() + 0.5, "{tile:?} under {bar:?}");
    }
}

/// Preferences is as wide on every page, whatever keys a command has: the pages down its side
/// stay under the pointer.
#[test]
fn preferences_is_as_wide_on_every_page() {
    use crate::app::start_ui::PrefsPage;
    let Some(mut h) = harness() else { return };
    let ctx = h.ctx.clone();
    // A page's row in the list, and the button at the window's right.
    let placed = |h: &Harness<'_, DriftApp>| {
        ["Experimental", "Close window"].map(|l| h.get_by_label(l).rect().x_range())
    };
    let mut before = None;
    for page in PrefsPage::GROUPS.iter().copied().flatten() {
        h.state_mut().show_preferences(&ctx, *page);
        h.run_steps(4);
        assert_eq!(placed(&h), *before.get_or_insert(placed(&h)), "{page:?}");
    }
    // Redo's second key changed for a longer one: a preset of the user's own, whose buttons are
    // beside it, and a row with Reset, which is clear of the button for another key.
    h.state_mut().show_preferences(&ctx, PrefsPage::Input);
    h.run_steps(4);
    let change = "Change Redo key Ctrl+Y";
    if h.query_by_label(change).is_none() {
        return; // (A Mac's keys are written otherwise.)
    }
    h.get_by_label(change).click_accesskit();
    h.run_steps(2);
    let held = EguiModifiers::COMMAND | EguiModifiers::SHIFT;
    h.key_press_modifiers(held, egui::Key::F9);
    h.run_steps(4);
    assert!(h.query_by_label("Reset all").is_some(), "its own preset");
    let reset = h.get_by_label("Reset").rect();
    for add in h.query_all_by_label("+").map(|n| n.rect()) {
        assert!(!add.intersects(reset), "{add:?} under {reset:?}");
    }
    assert_eq!(Some(placed(&h)), before, "with a key changed");
}
