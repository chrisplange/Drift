//! Starter sets: named styles and view templates a drawing can be given in one step, in
//! place of an empty list.
//!
//! The **Studio** set is one quiet look, in the Swiss manner: fine lines, small text set
//! flush left, no frames, weight kept for titles and a warm grey for what is secondary. It is
//! Drift's own; it copies no office's standards.
//!
//! - Dimensions: a fine tick, a fine dot and a fine arrow, all at 0.13 mm with small text
//!   over the line; and a reference dimension, smaller and grey.
//! - Notes: a type scale of five sizes with a role each (Title, Heading, Subheading, Label,
//!   Body) and a grey Caption.
//! - View templates: what a view shows for presenting, working, bare linework and setting
//!   out. (Which layers show is each drawing's own: a preset can't know its layers.)
//!
//! The **Classic** set is the other way to draw: as a drawing was lettered and inked by hand
//! in the early twentieth century (the Prairie houses' sheets are the picture in mind; it
//! copies none of them). Dimension values sit in a break in their line, between open arrows,
//! dots or heavy ticks; one dimension is in red ink, as dimension lines were. Titles are
//! centred and underlined, a label is boxed, the body is typewritten (Geist Mono), a key
//! sits in a hexagon and a stamp is a red box. The lettering is Architects Daughter, a hand
//! that comes with Drift.
//!
//! Sizes are millimetres on paper; a drawing in feet and inches gets the nearest fractions
//! of an inch an imperial office draws by.

use drift_core::{
    ArrowStyle, DimTextAt, LineWeight, NamedStyle, NoteStyle, Rgb, StyleOverride, ViewTemplate,
};

use crate::DriftApp;

/// The grey of what is secondary (a reference dimension, a caption): warm, and dark enough
/// to print.
const GREY: Rgb = Rgb([0x8a, 0x82, 0x78]);

/// Red ink: a brick red, for a dimension's lines and a stamp.
const RED: Rgb = Rgb([0x9a, 0x2f, 0x23]);

const INCH: f64 = 25.4;

/// A size in millimetres, or the fraction of an inch (in 64ths) an imperial drawing has in
/// its place.
fn size(imperial: bool, mm: f64, sixty_fourths: f64) -> f64 {
    if imperial {
        INCH * sixty_fourths / 64.0
    } else {
        mm
    }
}

/// The Studio set's named styles: four for dimensions, six for notes.
pub(crate) fn studio_styles(imperial: bool) -> Vec<NamedStyle> {
    let s = |mm, n| size(imperial, mm, n);
    // Small text over a fine line, close to the geometry.
    let fine = |arrow: ArrowStyle, arrow_size: f64| StyleOverride {
        text_height: Some(s(2.0, 5.0)),
        arrow: Some(arrow),
        arrow_size: Some(arrow_size),
        extension_gap: Some(s(1.5, 4.0)),
        extension_overshoot: Some(s(1.5, 4.0)),
        line_weight: Some(LineWeight(13)),
        text_at: Some(DimTextAt::Above),
        text_mask: Some(true),
        ..StyleOverride::default()
    };
    let dimension = |name: &str, look: StyleOverride| NamedStyle {
        name: name.to_owned(),
        look,
        note: None,
    };
    let note = |name: &str, height: f64, bold: bool, grey: bool, body: bool| NamedStyle {
        name: name.to_owned(),
        look: StyleOverride {
            color: grey.then_some(Some(GREY)),
            ..StyleOverride::default()
        },
        note: Some(NoteStyle {
            height: Some(height),
            bold,
            // Running text gets air between its lines and paper behind it; a title sits
            // tight and bare.
            spacing: Some(if body { 1.4 } else { 1.1 }),
            mask: body,
            ..NoteStyle::default()
        }),
    };
    vec![
        dimension("Fine tick", fine(ArrowStyle::Tick, s(1.8, 5.0))),
        dimension("Fine dot", fine(ArrowStyle::Dot, s(1.0, 3.0))),
        dimension("Fine arrow", fine(ArrowStyle::Closed, s(1.8, 5.0))),
        dimension(
            "Reference",
            StyleOverride {
                text_height: Some(s(1.8, 4.0)),
                color: Some(Some(GREY)),
                ..fine(ArrowStyle::Tick, s(1.5, 4.0))
            },
        ),
        note("Title", s(7.0, 16.0), true, false, false),
        note("Heading", s(5.0, 12.0), true, false, false),
        note("Subheading", s(3.5, 8.0), true, false, false),
        note("Label", s(2.5, 6.0), true, false, true),
        note("Body", s(2.5, 6.0), false, false, true),
        note("Caption", s(2.0, 5.0), false, true, true),
    ]
}

/// The Classic set's named styles: four for dimensions, seven for notes. Each is named
/// "Classic …", so a drawing can have this set and the Studio one.
pub(crate) fn classic_styles(imperial: bool) -> Vec<NamedStyle> {
    use drift_core::{NoteFrame, TextAlign, TextFont};
    let s = |mm, n| size(imperial, mm, n);
    // The value in a break in an inked line, the lines well past the dimension line.
    let inked = |arrow: ArrowStyle, arrow_size: f64| StyleOverride {
        text_height: Some(s(2.5, 6.0)),
        arrow: Some(arrow),
        arrow_size: Some(arrow_size),
        extension_gap: Some(s(1.5, 4.0)),
        extension_overshoot: Some(s(2.5, 6.0)),
        line_weight: Some(LineWeight(18)),
        text_at: Some(DimTextAt::InLine),
        text_mask: Some(true),
        ..StyleOverride::default()
    };
    let dimension = |name: &str, look: StyleOverride| NamedStyle {
        name: name.to_owned(),
        look,
        note: None,
    };
    let note = |name: &str, look: StyleOverride, style: NoteStyle| NamedStyle {
        name: name.to_owned(),
        look,
        note: Some(style),
    };
    let ink = StyleOverride::default;
    let red = || StyleOverride {
        color: Some(Some(RED)),
        ..StyleOverride::default()
    };
    // Lettered by hand (a font that comes with Drift).
    let hand = || Some(TextFont::System("Architects Daughter".to_owned()));
    let centred = |height: f64| NoteStyle {
        height: Some(height),
        align: TextAlign::Center,
        font: hand(),
        ..NoteStyle::default()
    };
    vec![
        dimension("Classic arrow", inked(ArrowStyle::Open, s(2.5, 6.0))),
        dimension("Classic dot", inked(ArrowStyle::Dot, s(1.5, 4.0))),
        dimension("Classic tick", inked(ArrowStyle::HeavyTick, s(2.5, 6.0))),
        dimension(
            "Classic red line",
            StyleOverride {
                color: Some(Some(RED)),
                ..inked(ArrowStyle::Open, s(2.5, 6.0))
            },
        ),
        note(
            "Classic title",
            ink(),
            NoteStyle {
                bold: true,
                underline: true,
                ..centred(s(7.0, 16.0))
            },
        ),
        note(
            "Classic heading",
            ink(),
            NoteStyle {
                underline: true,
                ..centred(s(5.0, 12.0))
            },
        ),
        note(
            "Classic label",
            ink(),
            NoteStyle {
                bold: true,
                frame: NoteFrame::Box,
                mask: true,
                ..centred(s(2.5, 6.0))
            },
        ),
        note(
            "Classic body",
            ink(),
            NoteStyle {
                height: Some(s(2.5, 6.0)),
                font: Some(TextFont::System("Geist Mono".to_owned())),
                spacing: Some(1.3),
                mask: true,
                ..NoteStyle::default()
            },
        ),
        note(
            "Classic caption",
            ink(),
            NoteStyle {
                height: Some(s(2.0, 5.0)),
                font: hand(),
                ..NoteStyle::default()
            },
        ),
        note(
            "Classic key",
            ink(),
            NoteStyle {
                bold: true,
                frame: NoteFrame::Hexagon,
                mask: true,
                ..centred(s(2.5, 6.0))
            },
        ),
        note(
            "Classic stamp",
            red(),
            NoteStyle {
                bold: true,
                frame: NoteFrame::Box,
                ..centred(s(3.5, 8.0))
            },
        ),
    ]
}

/// The Studio set's view templates: what a view shows, for four uses. Each sets all six
/// switches and leaves the layers to the view.
pub(crate) fn studio_view_templates() -> Vec<ViewTemplate> {
    // (name, dimensions, notes, fills, text, opening marks, construction)
    [
        ("Presentation", false, false, true, true, false, false),
        ("Working", true, true, true, true, true, false),
        ("Linework", false, false, false, false, false, false),
        ("Setting out", true, false, false, false, false, true),
    ]
    .into_iter()
    .map(
        |(name, dimensions, notes, fills, texts, marks, construction)| ViewTemplate {
            name: name.to_owned(),
            dimensions: Some(dimensions),
            notes: Some(notes),
            fills: Some(fills),
            texts: Some(texts),
            opening_marks: Some(marks),
            construction: Some(construction),
            ..ViewTemplate::default()
        },
    )
    .collect()
}

impl DriftApp {
    /// Add the Studio set's named styles, in the drawing's units: one undo step, and a name
    /// the drawing has already is passed over.
    pub(crate) fn add_studio_styles(&mut self) {
        let styles = studio_styles(self.imperial());
        self.add_preset_styles(styles, "Add Studio styles");
    }

    /// Add the Classic set's named styles, as [`Self::add_studio_styles`] adds its own.
    pub(crate) fn add_classic_styles(&mut self) {
        let styles = classic_styles(self.imperial());
        self.add_preset_styles(styles, "Add Classic styles");
    }

    fn add_preset_styles(&mut self, styles: Vec<NamedStyle>, step: &str) {
        let doc = &mut self.drawing.editor.doc;
        let have: Vec<String> = doc
            .named_styles_shared()
            .values()
            .map(|s| s.name.clone())
            .collect();
        doc.begin();
        for style in styles {
            if !have.contains(&style.name) {
                let _ = doc.add_named_style(style);
            }
        }
        self.drawing.editor.commit(step);
    }

    /// Add the Studio set's view templates: one undo step, and a name the drawing has
    /// already is passed over.
    pub(crate) fn add_studio_view_templates(&mut self) {
        let doc = &mut self.drawing.editor.doc;
        let have: Vec<String> = doc
            .view_templates_shared()
            .values()
            .map(|t| t.name.clone())
            .collect();
        doc.begin();
        for template in studio_view_templates() {
            if !have.contains(&template.name) {
                let _ = doc.add_view_template(template);
            }
        }
        self.drawing.editor.commit("Add view templates");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_studio_styles_are_fine_small_and_plain() {
        for imperial in [false, true] {
            let styles = studio_styles(imperial);
            assert_eq!(styles.len(), 10);
            let (dims, notes): (Vec<_>, Vec<_>) = styles.iter().partition(|s| s.note.is_none());
            assert_eq!((dims.len(), notes.len()), (4, 6));
            for d in &dims {
                assert_eq!(d.look.line_weight, Some(LineWeight(13)), "{}", d.name);
                assert_eq!(d.look.text_at, Some(DimTextAt::Above), "{}", d.name);
                assert!(d.look.text_height.unwrap() <= 2.0, "{}", d.name);
            }
            // A scale: each size no smaller than the next, and only the heads are bold.
            let heights: Vec<f64> = notes
                .iter()
                .map(|n| n.note.as_ref().unwrap().height.unwrap())
                .collect();
            assert!(heights.windows(2).all(|w| w[0] >= w[1]), "{heights:?}");
            for n in &notes {
                let style = n.note.as_ref().unwrap();
                assert!(style.is_valid(), "{}", n.name);
                assert_eq!(style.frame, drift_core::NoteFrame::default(), "{}", n.name);
                assert_eq!(style.align, drift_core::TextAlign::default(), "{}", n.name);
            }
            // Only what is secondary is grey.
            let grey: Vec<&str> = styles
                .iter()
                .filter(|s| s.look.color.is_some())
                .map(|s| s.name.as_str())
                .collect();
            assert_eq!(grey, ["Reference", "Caption"]);
        }
        // In feet and inches: fractions of an inch. A title is 1/4", body text 3/32".
        let inch = studio_styles(true);
        let height = |name: &str| {
            let s = inch.iter().find(|s| s.name == name).unwrap();
            s.note.as_ref().unwrap().height.unwrap()
        };
        assert_eq!(height("Title"), 25.4 / 4.0);
        assert_eq!(height("Body"), 25.4 * 3.0 / 32.0);
    }

    #[test]
    fn the_classic_styles_are_inked_and_lettered_and_sit_beside_the_studio_ones() {
        for imperial in [false, true] {
            let styles = classic_styles(imperial);
            let (dims, notes): (Vec<_>, Vec<_>) = styles.iter().partition(|s| s.note.is_none());
            assert_eq!((dims.len(), notes.len()), (4, 7));
            // The value in a break in the line, as it was inked.
            for d in &dims {
                assert_eq!(d.look.text_at, Some(DimTextAt::InLine), "{}", d.name);
            }
            for n in &notes {
                assert!(n.note.as_ref().unwrap().is_valid(), "{}", n.name);
            }
            // No name is one of the Studio set's: a drawing can have both.
            let studio = studio_styles(imperial);
            for s in &styles {
                assert!(s.name.starts_with("Classic "), "{}", s.name);
                assert!(studio.iter().all(|t| t.name != s.name), "{}", s.name);
            }
            // Red ink is for one dimension and the stamp.
            let red: Vec<&str> = styles
                .iter()
                .filter(|s| s.look.color == Some(Some(RED)))
                .map(|s| s.name.as_str())
                .collect();
            assert_eq!(red, ["Classic red line", "Classic stamp"]);
        }
    }

    #[test]
    fn the_studio_view_templates_set_every_switch_and_no_layers() {
        let templates = studio_view_templates();
        let names: Vec<&str> = templates.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            ["Presentation", "Working", "Linework", "Setting out"]
        );
        for t in &templates {
            let set = [
                t.dimensions,
                t.notes,
                t.fills,
                t.texts,
                t.opening_marks,
                t.construction,
            ];
            assert!(set.iter().all(Option::is_some), "{}", t.name);
            assert!(
                t.hidden_layers.is_none() && t.layer_looks.is_none(),
                "{}",
                t.name
            );
        }
        // Presenting shows no dimensions; working shows them and no construction.
        assert_eq!(templates[0].dimensions, Some(false));
        assert_eq!(
            (templates[1].dimensions, templates[1].construction),
            (Some(true), Some(false))
        );
    }
}
