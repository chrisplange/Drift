//! Preferences in five pages, grouped as Blender's are: General, then Interface and Editing,
//! then Input, then Experimental. Each setting is on one page.

use super::*;

/// The pages down the left, in order, and a setting each one holds.
const PAGES: &[(&str, &str)] = &[
    ("General", "Check for updates when Drift starts"),
    ("Interface", "Animate solves"),
    ("Editing", "G picks a base point first"),
    (
        "Input",
        "The middle mouse button drags the view either way.",
    ),
    ("Experimental", "Let AI assistants edit the open drawing"),
];

/// A page's row in the sidebar: the leftmost node so named (Interface → Appearance has a
/// System choice too).
fn page_row(h: &Harness<'_, DriftApp>, page: &str) -> egui::Rect {
    h.query_all_by_label(page)
        .map(|n| n.rect())
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap_or_else(|| panic!("{page} in the sidebar"))
}

/// Click a page's row and let it draw.
fn open_page(h: &mut Harness<'_, DriftApp>, page: &str) {
    let at = page_row(h, page).center();
    // (Steps, not runs: a tooltip fading in keeps asking for frames.)
    h.hover_at(at);
    h.run_steps(1);
    button(h, at, true);
    h.run_steps(1);
    button(h, at, false);
    h.run_steps(2);
}

#[test]
fn preferences_are_in_grouped_pages_each_with_its_settings() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_settings = true;
    h.run_steps(3);
    // Down the left in order, a wider gap between groups than within one.
    let rows: Vec<egui::Rect> = PAGES.iter().map(|(page, _)| page_row(&h, page)).collect();
    let gaps: Vec<f32> = rows
        .windows(2)
        .map(|w| w[1].top() - w[0].bottom())
        .collect();
    assert!(gaps.iter().all(|g| *g > 0.0), "in order: {gaps:?}");
    let within = gaps[1];
    for after in [0, 2, 3] {
        assert!(
            gaps[after] > within + 6.0,
            "a group ends after {}: {gaps:?}",
            PAGES[after].0
        );
    }
    for (page, setting) in PAGES {
        open_page(&mut h, page);
        save_png(
            &format!(
                "drift_ui_prefs_{}.png",
                page.replace(' ', "_").to_lowercase()
            ),
            &mut h,
        );
        assert!(
            h.query_by_label_contains(setting).is_some(),
            "{setting} on {page}"
        );
        // Each setting is on its own page alone.
        for (other, theirs) in PAGES {
            if other != page {
                assert!(
                    h.query_by_label_contains(theirs).is_none(),
                    "{theirs} isn't on {page}"
                );
            }
        }
    }
    // Editing holds the drawing aids and the layer setting too. What the canvas shows and
    // snapping to the grid stay in the View menu, and a drawing's own rules in its settings.
    open_page(&mut h, "Editing");
    for setting in [
        "Add relations automatically while drawing",
        "Show temporary dimensions on the picked geometry",
        "picked object's layer",
    ] {
        assert!(h.query_by_label_contains(setting).is_some(), "{setting}");
    }
    for elsewhere in [
        "Show the grid",
        "Always show end points",
        "Snap to the grid",
        "Reset panel layout",
        "Find closed areas on each layer separately",
    ] {
        // (Input lists every command's keys, View's among them.)
        for (page, _) in PAGES.iter().filter(|(p, _)| *p != "Input") {
            open_page(&mut h, page);
            assert!(
                h.query_by_label(elsewhere).is_none(),
                "{elsewhere} on {page}"
            );
        }
    }
}
