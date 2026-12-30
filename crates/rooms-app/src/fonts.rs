//! The drawings' font in the app: the files sheets are set in ([`rooms_draw::font`]),
//! registered with egui so the canvas shows notes and titles in the faces they print in,
//! as wide on screen as on paper.

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// The family the canvas sets notes in.
pub const REGULAR: &str = "rooms";
/// The family it sets titles, bubble numbers and keys in.
pub const BOLD: &str = "rooms-bold";

/// Register the drawings' font with egui as two families, `"rooms"` (regular) and
/// `"rooms-bold"`: `FontFamily::Name("rooms".into())`. egui's own families (the chrome's
/// text) are left as they are. Call it once, before the first frame (from the app's
/// creation); the families can be used from the frame after it is called.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = ctx.fonts(|f| f.definitions().clone());
    add(&mut fonts);
    ctx.set_fonts(fonts);
}

/// The two families added to a set of definitions (each falling back to egui's own
/// proportional fonts for a character the face lacks).
pub fn add(fonts: &mut FontDefinitions) {
    for (name, bytes) in [
        (REGULAR, rooms_draw::font::REGULAR),
        (BOLD, rooms_draw::font::BOLD),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        let mut family = vec![name.to_owned()];
        if let Some(rest) = fonts.families.get(&FontFamily::Proportional) {
            family.extend(rest.iter().filter(|f| f.as_str() != name).cloned());
        }
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
}

/// The family for a weight, if [`install_fonts`] has taken effect in `ctx`; egui's
/// proportional family until then (so text can always be set).
pub fn family(ctx: &egui::Context, bold: bool) -> FontFamily {
    let family = FontFamily::Name(if bold { BOLD } else { REGULAR }.into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        family
    } else {
        FontFamily::Proportional
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_families_are_registered_and_lead_with_their_own_face() {
        let mut fonts = FontDefinitions::default();
        let before = fonts.families.clone();
        add(&mut fonts);
        for name in [REGULAR, BOLD] {
            let family = &fonts.families[&FontFamily::Name(name.into())];
            assert_eq!(family[0], name);
            assert!(family.len() > 1, "falls back to egui's fonts");
            assert!(fonts.font_data.contains_key(name));
        }
        assert_ne!(
            fonts.font_data[REGULAR].font, fonts.font_data[BOLD].font,
            "two faces"
        );
        // The chrome's own families are untouched.
        for (family, list) in &before {
            assert_eq!(&fonts.families[family], list);
        }
        // Adding twice changes nothing more.
        let once = fonts.clone();
        add(&mut fonts);
        assert_eq!(fonts.families, once.families);
    }

    #[test]
    fn the_families_are_used_once_installed_and_text_is_as_wide_as_on_paper() {
        let ctx = egui::Context::default();
        assert_eq!(family(&ctx, false), FontFamily::Proportional);
        install_fonts(&ctx);
        // (Fonts take effect at the start of the next frame.)
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let mut widths = Vec::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            assert_eq!(family(ctx, false), FontFamily::Name(REGULAR.into()));
            assert_eq!(family(ctx, true), FontFamily::Name(BOLD.into()));
            for bold in [false, true] {
                let font = egui::FontId::new(40.0, family(ctx, bold));
                let galley = ctx.fonts_mut(|f| {
                    f.layout_no_wrap("Toilet Room - View 2".into(), font, egui::Color32::BLACK)
                });
                widths.push(f64::from(galley.size().x));
            }
        });
        let paper = |bold: bool| rooms_draw::font::width("Toilet Room - View 2", 40.0, bold);
        // The same advances as the sheet's (egui may kern and round a little).
        assert!((widths[0] / paper(false) - 1.0).abs() < 0.03, "{} {}", widths[0], paper(false));
        assert!((widths[1] / paper(true) - 1.0).abs() < 0.03, "{} {}", widths[1], paper(true));
        assert!(widths[1] > widths[0] * 1.03, "bold is the bold face");
    }
}
