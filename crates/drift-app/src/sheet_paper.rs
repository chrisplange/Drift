//! What a sheet's paper looks like on screen: white, as it prints, or as the app's theme is.
//! Only the look: what is printed or exported is never drawn through this.

use drift_core::Rgb;
use eframe::egui::{self, Color32};

use crate::{DriftApp, theme};

/// The app's setting for it (Preferences, Interface).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SheetPaper {
    #[default]
    White,
    /// Dark while the app is.
    Theme,
}

impl SheetPaper {
    pub(crate) const ALL: [SheetPaper; 2] = [SheetPaper::White, SheetPaper::Theme];

    pub(crate) fn label(self) -> &'static str {
        match self {
            SheetPaper::White => "White",
            SheetPaper::Theme => "Match theme",
        }
    }

    /// Its name in the saved preferences.
    pub(crate) fn key(self) -> &'static str {
        match self {
            SheetPaper::White => "white",
            SheetPaper::Theme => "theme",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

/// What black is on dark paper.
const INK: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xeb);

/// The contrast with the paper that is enough for a line or a word to be seen well.
const READS: f32 = 3.0;

/// The colour `c` of a page is shown in on `dark` paper: white is the paper, black a light
/// ink, and what is between is as far from one to the other. A colour keeps what sets it
/// apart from grey, so red is red; a dark blue is a light one, and a pale fill is a deep one
/// that light text still reads on. On white paper, `c` itself.
pub(crate) fn shown(c: Rgb, dark: bool) -> Color32 {
    let Rgb([r, g, b]) = c;
    if !dark {
        return Color32::from_rgb(r, g, b);
    }
    let paper = theme::canvas(true);
    let [r, g, b] = [r, g, b].map(f32::from);
    let grey = (r.max(g).max(b) + r.min(g).min(b)) / 2.0;
    let channel = |v: f32, ink: u8, paper: u8| {
        let (ink, paper) = (f32::from(ink), f32::from(paper));
        (ink + (paper - ink) * grey / 255.0 + v - grey).round() as u8
    };
    let turned = Color32::from_rgb(
        channel(r, INK.r(), paper.r()),
        channel(g, INK.g(), paper.g()),
        channel(b, INK.b(), paper.b()),
    );
    // Blues and violets are darker to the eye than their numbers: one that reads on white is
    // made light enough to read here. (A pale colour, which doesn't, is left a deep one.)
    let contrast = crate::annotations::contrast_ratio;
    let Rgb([r, g, b]) = c;
    let wanted = contrast(Color32::from_rgb(r, g, b), Color32::WHITE).min(READS);
    (0..=10)
        .map(|k| theme::mix(turned, INK, k as f32 / 10.0))
        .find(|shown| contrast(*shown, paper) >= wanted)
        .unwrap_or(INK)
}

impl DriftApp {
    /// Whether sheets are shown on dark paper now.
    pub(crate) fn paper_is_dark(&self, ctx: &egui::Context) -> bool {
        self.sheet_paper == SheetPaper::Theme && ctx.style_of(ctx.theme()).visuals.dark_mode
    }

    /// Preferences' rows for it.
    pub(crate) fn sheet_paper_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Sheet paper");
        let options = SheetPaper::ALL.map(|p| (p, p.label()));
        if let Some(paper) = theme::segmented(ui, self.sheet_paper, &options) {
            self.sheet_paper = paper;
        }
        theme::hint(
            ui,
            "On screen only: sheets print and export the same. White shows them as they print.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_paper_turns_greys_over_and_keeps_colours_apart() {
        let on = |r, g, b| shown(Rgb([r, g, b]), true);
        assert_eq!(on(255, 255, 255), theme::canvas(true), "white is the paper");
        assert_eq!(on(0, 0, 0), INK);
        let light = |c: Color32| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
        assert!(light(on(60, 60, 60)) > light(on(200, 200, 200)));
        let red = on(255, 0, 0);
        assert!(red.r() > 240 && red.g() < 16 && red.b() < 16, "{red:?}");
        // A dark blue can be seen, and is blue; a cream fill is dark enough for light text.
        let blue = on(0, 0, 128);
        assert!(blue.b() > 200 && blue.b() > blue.r() + 80, "{blue:?}");
        let cream = on(0xd0, 0xc0, 0xa0);
        assert!(
            crate::annotations::contrast_ratio(cream, INK) > 4.5,
            "{cream:?}"
        );
        // Blues and violets that read on white read here, and are still blue.
        for c in [
            [0x63, 0x66, 0xf1],
            [0x60, 0x60, 0xff],
            [0x8b, 0x5c, 0xf6],
            [0x22, 0x22, 0xff],
        ] {
            let to = shown(Rgb(c), true);
            let contrast = crate::annotations::contrast_ratio(to, theme::canvas(true));
            assert!(contrast >= READS && to.b() > to.g() + 30, "{c:?}: {to:?}");
        }
        // White paper changes nothing.
        assert_eq!(shown(Rgb([1, 2, 3]), false), Color32::from_rgb(1, 2, 3));
    }
}
