//! The font the drawings are set in: Jost (SIL Open Font License 1.1; its licence is beside
//! the files in `assets/fonts/`), a geometric sans close to the office's, in a regular (400)
//! and a bold (700) face. Sheets embed it, and the canvas registers the same files with
//! egui, so text is as wide on screen as on paper.

use std::rc::Rc;
use std::sync::Arc;

use drift_draft::font::{DrawingFont, Face};

/// The family's name.
pub const FAMILY: &str = "Jost";
/// The regular face's file (TrueType).
pub const REGULAR: &[u8] = include_bytes!("../assets/fonts/Jost-Regular.ttf");
/// The bold face's.
pub const BOLD: &[u8] = include_bytes!("../assets/fonts/Jost-Bold.ttf");

thread_local! {
    static FONT: Option<Rc<DrawingFont>> = {
        // (The files call the family "Jost*", after their foundry's way; an SVG asks for it
        // by the name it is installed under everywhere else.)
        let face = |bytes: &'static [u8]| {
            Face::new(Arc::new(bytes.to_vec()), 0).map(|mut f| {
                f.family = FAMILY.to_owned();
                f
            })
        };
        face(REGULAR).map(|regular| {
            Rc::new(DrawingFont {
                regular,
                bold: face(BOLD),
            })
        })
    };
}

/// The font as a page's: what [`crate::sheet::blank`] and [`crate::sheet::to_page`] give a
/// page, so its text is measured in it and a PDF carries it (bold text in the bold face).
/// One copy per thread. (`None` only if the bundled files were not fonts, which the tests
/// rule out; text is then measured and drawn in `drift-draft`'s standard font.)
pub fn page_font() -> Option<Rc<DrawingFont>> {
    FONT.with(Clone::clone)
}

/// Capital height per font size (0.7 for Jost).
pub fn cap_ratio() -> f64 {
    page_font().map_or(drift_draft::page::CAP_HEIGHT, |f| f.regular.cap_ratio())
}

/// How wide a line of `text` is at font size `size`, in the units of `size`: the sum of the
/// glyphs' advances (no kerning: as the PDF sets it).
pub fn width(text: &str, size: f64, bold: bool) -> f64 {
    if !size.is_finite() {
        return 0.0;
    }
    match page_font() {
        Some(f) => {
            let face = f.face(bold);
            face.width(text, size * face.cap_ratio(), 0.0)
        }
        None => {
            let style = if bold {
                drift_draft::page::TextStyle::BOLD
            } else {
                drift_draft::page::TextStyle::REGULAR
            };
            drift_draft::page::styled_width(text, size * drift_draft::page::CAP_HEIGHT, style)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_files_are_the_family_in_two_weights_and_may_be_embedded() {
        let f = page_font().expect("the bundled font reads");
        let bold = f.bold.as_ref().expect("a bold face");
        assert_eq!(f.regular.family, FAMILY);
        assert_eq!(bold.family, FAMILY);
        assert!(!f.regular.bold && bold.bold);
        assert!(f.regular.embeddable() && bold.embeddable());
        // TrueType outlines: what the PDF writer embeds whole.
        assert!(!f.regular.cff && !bold.cff);
        assert!((cap_ratio() - 0.7).abs() < 0.02, "{}", cap_ratio());
    }

    #[test]
    fn bold_text_is_wider_and_widths_scale_with_size() {
        let (r, b) = (width("T-11", 8.0, false), width("T-11", 8.0, true));
        assert!(r > 8.0 && r < 24.0, "{r}");
        assert!(b > r * 1.03, "{b} {r}");
        assert!((width("T-11", 16.0, false) - 2.0 * r).abs() < 1e-9);
        assert_eq!(width("", 8.0, false), 0.0);
        assert_eq!(width("T-11", f64::NAN, false), 0.0);
        // Every character the notes use is in the font (none falls to the missing glyph).
        let f = page_font().unwrap();
        let all =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789 -'\"/.,()=:&#+@";
        for face in [&f.regular, f.bold.as_ref().unwrap()] {
            for (c, (gid, adv)) in all.chars().zip(face.glyphs(all)) {
                assert!(gid != 0 && adv > 0.0, "{c:?}");
            }
        }
    }
}
