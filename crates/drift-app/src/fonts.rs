//! Fonts in the app: keeping the fonts a drawing uses inside it, the drawing's own font for
//! dimensions, notes and sheets, and making that font known to the screen's text renderer.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use drift_core::TextFont;

use drift_draft::font::Face;
use eframe::egui::{self, FontFamily, FontId};

use crate::Editor;

thread_local! {
    /// Whether the screen's text renderer has the drawing's font (and a bold face for it),
    /// under the family names below.
    static ON_SCREEN: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    /// The families it has for notes in fonts of their own ([`note_family`]).
    static FOR_NOTES: RefCell<HashSet<String>> = RefCell::default();
}

const NOTE: &str = "note:";
const NOTE_BOLD: &str = "note-bold:";

fn note_family(font: &TextFont, bold: bool) -> String {
    let kind = if bold { NOTE_BOLD } else { NOTE };
    format!("{kind}{}", font.name())
}

/// The font a note's text is set in at `size`, in `font` or the drawing's (`None`): its bold face
/// for `bold`, if it has one.
pub fn note_font(size: f32, font: Option<&TextFont>, bold: bool) -> FontId {
    let Some(font) = font else {
        return drafting_font(size, bold);
    };
    FOR_NOTES.with(|f| {
        let have = f.borrow();
        let name = |bold| Some(note_family(font, bold)).filter(|n| have.contains(n));
        match name(bold).or_else(|| name(false)) {
            Some(n) => FontId::new(size, FontFamily::Name(n.into())),
            None => drafting_font(size, bold),
        }
    })
}

/// The font of a note's own a family is of, if it is of one.
fn font_of(family: &FontFamily) -> Option<(TextFont, bool)> {
    let FontFamily::Name(name) = family else {
        return None;
    };
    let of = |kind| name.strip_prefix(kind).and_then(TextFont::from_name);
    let regular = of(NOTE).map(|f| (f, false));
    regular.or_else(|| of(NOTE_BOLD).map(|f| (f, true)))
}

/// The face text in `family` is shown in on screen, to outline it: see [`screen_face`].
pub fn face_of_family(family: &FontFamily) -> Option<Face> {
    let Some((font, bold)) = font_of(family) else {
        return screen_face(is_bold(family));
    };
    let (data, index) = drift_draft::outline::face_of(&font, bold)?;
    Face::new(data, index)
}

const FAMILY: &str = "drawing";
const FAMILY_BOLD: &str = "drawing-bold";

/// The font for annotation and sheet text on screen at `size`: the drawing's own once the
/// renderer has it, else the interface font.
/// Whether a font family is a bold one (the drawing's bold face, or the interface's).
pub fn is_bold(family: &FontFamily) -> bool {
    *family == FontFamily::Name(FAMILY_BOLD.into())
        || *family == crate::theme::bold()
        || font_of(family).is_some_and(|f| f.1)
}

pub fn drafting_font(size: f32, bold: bool) -> FontId {
    let (ready, has_bold) = ON_SCREEN.with(Cell::get);
    let family = match (ready, bold) {
        (true, true) if has_bold => FontFamily::Name(FAMILY_BOLD.into()),
        (true, _) => FontFamily::Name(FAMILY.into()),
        (false, true) => crate::theme::bold(),
        (false, false) => FontFamily::Proportional,
    };
    FontId::new(size, family)
}

/// The fonts the screen's text renderer is given: the drawing's (by where it is kept), and those
/// notes have of their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Given {
    drawing: Option<usize>,
    notes: Vec<NoteFaces>,
}

/// A font notes have of their own: its name, and where its face and its bold one are kept (each
/// with its index), so a file added for it later is given too.
type NoteFaces = (String, [Option<(usize, u32)>; 2]);

/// The faces `font` is set in here, the bold one if it has one.
fn faces(font: &TextFont) -> [Option<(Arc<Vec<u8>>, u32)>; 2] {
    [false, true].map(|bold| drift_draft::outline::face_of(font, bold))
}

/// Whether `font` has a bold face that is known.
pub fn has_bold(font: &TextFont) -> bool {
    drift_draft::outline::face_of(font, true).is_some()
}

/// Where the screen's text renderer is with the drawing's fonts.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ScreenFont {
    /// The interface font (no font of the drawing's).
    #[default]
    Standard,
    /// Given to the renderer this frame, with these families for notes: usable from the next.
    Loading(Given, HashSet<String>),
    Ready(Given),
}

/// Bring the screen's text renderer in step with the drawing's fonts, and set its own as the font
/// text is measured in. Call once a frame, before anything is laid out. True when what was laid
/// out before is to be laid out again, in fonts it has now.
pub(crate) fn sync_screen(ctx: &egui::Context, editor: &Editor, state: &mut ScreenFont) -> bool {
    let font = editor.drawing_font();
    drift_draft::font::set_drawing_font(font.clone());
    let mut own: Vec<TextFont> = editor.doc.note_fonts().cloned().collect();
    own.sort_by_key(TextFont::name);
    own.dedup();
    let want = Given {
        drawing: font.as_ref().map(|f| Rc::as_ptr(f) as usize),
        notes: own
            .iter()
            .map(|f| {
                editor.ensure_text_font(f, true);
                let at = |(data, index): (Arc<Vec<u8>>, u32)| (Arc::as_ptr(&data) as usize, index);
                (f.name(), faces(f).map(|face| face.map(at)))
            })
            .collect(),
    };
    if want == Given::default() {
        *state = ScreenFont::Standard;
        ON_SCREEN.with(|s| s.set((false, false)));
        FOR_NOTES.with(|f| f.borrow_mut().clear());
        return false;
    }
    match state {
        ScreenFont::Ready(have) if *have == want => false,
        // Handed over last frame: the renderer has it now.
        ScreenFont::Loading(have, families) if *have == want => {
            let families = std::mem::take(families);
            FOR_NOTES.with(|f| *f.borrow_mut() = families);
            *state = ScreenFont::Ready(want);
            let bold = font.as_ref().is_some_and(|f| f.bold.is_some());
            ON_SCREEN.with(|s| s.set((font.is_some(), bold)));
            true
        }
        ScreenFont::Standard | ScreenFont::Ready(_) | ScreenFont::Loading(..) => {
            // (The drawing's own is there still, if it is the one there was: only what is new is
            // waited for.)
            let had = match &*state {
                ScreenFont::Ready(have) => have.drawing,
                // (What was handed over last frame is there now, in place of what notes had.)
                ScreenFont::Standard | ScreenFont::Loading(..) => {
                    FOR_NOTES.with(|f| f.borrow_mut().clear());
                    None
                }
            };
            if had.is_none() || had != want.drawing {
                ON_SCREEN.with(|s| s.set((false, false)));
            }
            // The interface's fonts again, plus the drawing's with them behind it for the
            // characters it lacks.
            let mut fonts = crate::theme::font_definitions();
            let mut insert = |data: &Arc<Vec<u8>>, index: u32, family: &str, behind| {
                let mut data = egui::FontData::from_owned(data.to_vec());
                data.index = index;
                fonts.font_data.insert(family.to_owned(), data.into());
                let mut list = vec![family.to_owned()];
                list.extend(fonts.families.get(&behind).cloned().unwrap_or_default());
                fonts.families.insert(FontFamily::Name(family.into()), list);
            };
            if let Some(font) = &font {
                let face = &font.regular;
                insert(&face.data, face.index, FAMILY, FontFamily::Proportional);
                if let Some(face) = &font.bold {
                    insert(&face.data, face.index, FAMILY_BOLD, crate::theme::bold());
                }
            }
            let mut families = HashSet::new();
            for f in &own {
                for (bold, face) in [false, true].into_iter().zip(faces(f)) {
                    let behind = if bold {
                        crate::theme::bold()
                    } else {
                        FontFamily::Proportional
                    };
                    if let Some((data, index)) = face {
                        let family = note_family(f, bold);
                        insert(&data, index, &family, behind);
                        families.insert(family);
                    }
                }
            }
            ctx.set_fonts(fonts);
            *state = ScreenFont::Loading(want, families);
            ctx.request_repaint();
            false
        }
    }
}

/// The face annotation text is shown in on screen, when it is the drawing's font (the
/// standard one included) and the screen's text renderer has it: what large text is
/// outlined in. `None` while the screen still shows the interface font.
pub fn screen_face(bold: bool) -> Option<Face> {
    let (ready, has_bold) = ON_SCREEN.with(Cell::get);
    if !ready {
        return None;
    }
    drift_draft::font::drawing_font().map(|f| f.face(bold && has_bold).clone())
}

/// Capital height over the em of the font annotation text is shown in on screen: the
/// drawing's own once the renderer has it, else the interface font's.
pub fn screen_cap_ratio() -> f64 {
    if ON_SCREEN.with(Cell::get).0 {
        drift_draft::font::cap_ratio()
    } else {
        crate::theme::interface_cap_ratio()
    }
}

/// How much bigger to set text on screen so its capitals stand as high as the drawing's font
/// prints them (1 when the screen shows the drawing's font).
pub fn cap_correction(family: &FontFamily) -> f32 {
    // (One of a note's own is on screen what it is on paper.)
    if font_of(family).is_some() {
        1.0
    } else {
        screen_cap_correction()
    }
}

/// [`cap_correction`], in the drawing's font.
pub fn screen_cap_correction() -> f32 {
    let screen = screen_cap_ratio();
    if screen > 0.0 {
        (drift_draft::font::cap_ratio() / screen) as f32
    } else {
        1.0
    }
}

/// Fetch the fonts the browser build needs before it starts: Liberation Sans, which drawings are
/// measured and set in, and the families the preset styles are set in. The app mustn't start
/// without the first (an error); the others are asked for again later.
#[cfg(target_arch = "wasm32")]
pub async fn load_fonts() -> Result<(), String> {
    use drift_platform::fonts::web;

    let standard = web::fetch([
        "fonts/standard/LiberationSans-Regular.ttf",
        "fonts/standard/LiberationSans-Bold.ttf",
    ]);
    // (All are sent for before any is waited for.)
    let presets = web::fetch_first();
    let standard = standard.await?;
    presets.await;
    if drift_draft::font::set_standard_font(standard) {
        Ok(())
    } else {
        Err("the standard font's files aren't fonts".to_owned())
    }
}

/// Forget that the renderer has a drawing font (a new window starts without one).
pub(crate) fn reset_screen() {
    ON_SCREEN.with(|s| s.set((false, false)));
    FOR_NOTES.with(|f| f.borrow_mut().clear());
    drift_draft::font::set_drawing_font(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fonts of notes changed again and again, a frame apart: what a note is set in is always
    /// there (egui panics at a family it hasn't), and is right two frames after.
    #[test]
    fn a_notes_font_changed_every_frame_is_always_there() {
        reset_screen();
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let editor = |font: Option<TextFont>| {
            let mut doc = drift_core::Document::new();
            doc.add_annotation(drift_core::Annotation::Note {
                text: "A".into(),
                at: drift_core::DVec2::ZERO,
                leaders: Vec::new(),
                style: drift_core::NoteStyle {
                    font,
                    ..Default::default()
                },
            })
            .unwrap();
            Editor::new(doc)
        };
        let (mono, sans) = (TextFont::Mono, TextFont::Sans);
        let eds = [
            editor(Some(mono.clone())),
            editor(Some(sans.clone())),
            editor(None),
        ];
        let mut state = ScreenFont::default();
        let mut frame = |ed: &Editor| {
            let mut now = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                sync_screen(ui.ctx(), ed, &mut state);
                for font in [&mono, &sans] {
                    for bold in [false, true] {
                        let id = note_font(12.0, Some(font), bold);
                        now = Some(id.family.clone())
                            .filter(|f| font_of(f).is_some())
                            .or(now.take());
                        let _ = ui
                            .painter()
                            .layout_no_wrap("A".into(), id, egui::Color32::WHITE);
                    }
                }
            });
            out.textures_delta.clear();
            now
        };
        for order in [
            [0, 0, 0, 1, 0, 1, 0],
            [0, 1, 2, 0, 2, 1, 0],
            [0, 0, 2, 2, 0, 0, 1],
        ] {
            for k in order {
                frame(&eds[k]);
            }
        }
        for (k, want) in [(0, &mono), (1, &sans)] {
            frame(&eds[k]);
            frame(&eds[k]);
            let family = frame(&eds[k]).unwrap();
            assert_eq!(font_of(&family), Some((want.clone(), false)));
        }
        reset_screen();
    }
}
