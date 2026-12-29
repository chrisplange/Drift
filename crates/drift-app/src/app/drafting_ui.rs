//! Drafting settings (the Drafting section of File → Drawing settings), the inspector for a
//! picked dimension's prefix, suffix and tolerance, and the Style section where picked
//! dimensions and annotations set their own style over the drawing's.

use crate::app::inspector::{Delete, Foot, Skeleton};
use std::collections::BTreeMap;

use drift_core::{
    AngleFormat, AnnotationRef, ArrowStyle, DimTextAt, DraftStyle, ExtensionLines, LengthFormat,
    LineWeight, MOST_DECIMALS, MarkStyle, NamedStyle, NoteStyle, Standard, StyleId, StyleOverride,
    Tolerance, Units,
};
use drift_edit::match_props::Annotated;
use drift_edit::named_styles::StylePick;

use crate::*;

/// A millimetre size field for paper sizes other than text (arrows, gaps): mm whatever the
/// display units. Text sizes use [`crate::theme::text_size`].
fn mm_field(ui: &mut egui::Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> bool {
    let width = ui.available_width();
    mm_field_mixed(ui, width, value, range, false).changed()
}

/// [`mm_field`] at a width, for several values at once: `mixed` shows "Mixed" until it is
/// changed.
pub(crate) fn mm_field_mixed(
    ui: &mut egui::Ui,
    width: f32,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    mixed: bool,
) -> egui::Response {
    let field = egui::DragValue::new(value)
        .speed(0.05)
        .range(range)
        // (A file's own value past the range stays until another is typed: showing it is not
        // an edit.)
        .clamp_existing_to_range(false)
        .max_decimals(3);
    let field = if mixed {
        field.custom_formatter(|_, _| "Mixed".to_owned())
    } else {
        field.suffix(" mm")
    };
    crate::theme::drag_sized(ui, width, field)
}

/// `style` under a new dimension `standard`: the standard's preset, keeping what belongs to
/// the drawing rather than to the standard (its scale, alternate units, colour and mark
/// style).
#[cfg(test)]
fn restandard(style: DraftStyle, standard: Standard) -> DraftStyle {
    restandard_in(style, standard, false)
}

/// [`restandard`] for a drawing in millimetres or (`imperial`) in feet and inches: the
/// architectural preset comes in each.
pub(crate) fn restandard_in(style: DraftStyle, standard: Standard, imperial: bool) -> DraftStyle {
    DraftStyle {
        scale: style.scale,
        alt_units: style.alt_units,
        color: style.color,
        mark: style.mark,
        // (Neither standard says.)
        line_weight: style.line_weight,
        extensions: style.extensions,
        extension_length: style.extension_length,
        text_mask: style.text_mask,
        ..DraftStyle::preset_in(standard, imperial)
    }
}

impl DriftApp {
    /// Preferences' Drafting section: the drawing's dimension standard and its settings.
    pub(crate) fn drafting_section(&mut self, ui: &mut egui::Ui) {
        theme::section_tip(
            ui,
            "Drafting",
            "How the drawing's dimensions and notes are drawn. ISO 129 and ASME Y14.5 are \
             mechanical standards, with filled arrowheads; Architectural is ticks and smaller \
             text, in the drawing's units. Picking another sets its sizes. A picked dimension \
             or note can set its own in the Inspector.",
        );
        let mut style = self.drawing.editor.doc.draft_style();
        let before = style;
        let imperial = self.imperial();
        if let Some(standard) = theme::segmented(
            ui,
            style.standard,
            &[
                (Standard::Iso, "ISO 129"),
                (Standard::Asme, "ASME Y14.5"),
                (Standard::Architectural, "Architectural"),
            ],
        ) && standard != style.standard
        {
            style = restandard_in(style, standard, imperial);
        }
        ui.add_space(4.0);
        // (Its whole name, which the rows' label column would cut short.)
        ui.horizontal(|ui| {
            ui.set_min_height(theme::ROW_HEIGHT);
            ui.label(egui::RichText::new("Annotation scale").color(ui.visuals().weak_text_color()));
            crate::app::scale_menu::scale_menu(
                ui,
                "drawing_scale",
                &mut style.scale,
                imperial,
                ui.available_width(),
            );
        })
        .response
        .on_hover_text(
            "The annotation scale: the model is always full size, and its dimensions and notes \
             are laid out for this scale. They show at their printed size for it, views at it \
             show them on sheets (views at other scales get the sheet's own), and new text, \
             drafting hatches and new views follow it",
        );
        if theme::fold_header(ui, "drafting_text", "Text", true) {
            let unit = self.drawing.editor.doc.units().text_size_unit();
            theme::row(ui, "Text height", |ui| {
                let w = ui.available_width();
                crate::theme::text_size(ui, w, &mut style.text_height, unit, 1.0..=20.0, false);
            });
            self.drawing_font_row(ui);
            self.kept_fonts_note(ui);
        }
        if theme::fold_header(ui, "drafting_arrows", "Arrows and marks", true) {
            theme::row(ui, "Arrows", |ui| {
                egui::ComboBox::from_id_salt("arrow_style")
                    .icon(crate::theme::combo_icon)
                    .selected_text(style.arrow.label())
                    .width(ui.available_width())
                    .height(crate::theme::HEADS_MENU)
                    .show_ui(ui, |ui| {
                        for a in ArrowStyle::ALL {
                            ui.selectable_value(&mut style.arrow, a, a.label());
                        }
                    });
            });
            theme::row(ui, "Arrow size", |ui| {
                mm_field(ui, &mut style.arrow_size, 0.5..=20.0);
            });
            theme::row(ui, "Marks", |ui| {
                let paper = ui.visuals().window_fill;
                egui::ComboBox::from_id_salt("mark_style")
                    .icon(crate::theme::combo_icon)
                    .selected_text(style.mark.label())
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for m in MarkStyle::ALL {
                            ui.horizontal(|ui| {
                                crate::flags::preview(ui, m, paper);
                                ui.selectable_value(&mut style.mark, m, m.label())
                            })
                            .inner
                            .on_hover_text(m.description());
                        }
                    });
            })
            .response
            .on_hover_text(
                "How section and elevation marks are drawn: a ring with a solid pointer, one \
             solid teardrop with the text cut out, or a ring with the sheet beside it",
            );
        }
        if theme::fold_header(ui, "drafting_extensions", "Extension lines", false) {
            theme::row(ui, "Ext. gap", |ui| {
                mm_field(ui, &mut style.extension_gap, 0.0..=10.0);
            })
            .response
            .on_hover_text("Gap between the geometry and an extension line");
            theme::row(ui, "Ext. past", |ui| {
                mm_field(ui, &mut style.extension_overshoot, 0.0..=10.0);
            })
            .response
            .on_hover_text("How far extension lines run past the dimension line");
            theme::row(ui, "Ext. lines", |ui| {
                let w = ui.available_width();
                if let Some(e) = extensions_menu(ui, w, &[style.extensions]) {
                    style.extensions = e;
                }
            });
            theme::row(ui, "Ext. length", |ui| {
                let w = ui.available_width();
                if let Some(mm) = extension_length_field(ui, w, &[style.extension_length]) {
                    style.extension_length = mm;
                }
            });
            theme::row(ui, "Dim. lines", |ui| {
                let w = ui.available_width();
                if let Some(v) = line_weight_menu(ui, w, &[style.line_weight]) {
                    style.line_weight = v;
                }
            });
        }
        if theme::fold_header(ui, "drafting_values", "Values", false) {
            theme::row(ui, "Value", |ui| {
                let w = ui.available_width();
                if let Some(at) = text_at_menu(ui, w, &[style.text_at]) {
                    style.text_at = at;
                }
            });
            theme::row(ui, "Background", |ui| {
                crate::theme::checkbox(ui, &mut style.text_mask, "Filled").on_hover_text(MASK_HINT);
            });
            theme::row(ui, "Reference", |ui| {
                crate::theme::checkbox(ui, &mut style.brackets, "In brackets").on_hover_text(
                    "Write the value of a dimension that only measures as (3600). ISO and ASME \
                     start with this on, Architectural with it off",
                );
            });
            theme::row(ui, "Zeros", |ui| {
                crate::theme::checkbox(ui, &mut style.trailing_zeros, "Trailing")
                    .on_hover_text("Pad decimals to the display precision: 1.500");
                crate::theme::checkbox(ui, &mut style.leading_zero, "Leading")
                    .on_hover_text("Write 0.5 rather than .5");
            });
            theme::row(ui, "Dual units", |ui| {
                let text = style.alt_units.map_or("None", LengthFormat::label);
                egui::ComboBox::from_id_salt("alt_units")
                    .icon(crate::theme::combo_icon)
                    .selected_text(text)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut style.alt_units, None, "None");
                        for f in LengthFormat::METRIC
                            .into_iter()
                            .chain(LengthFormat::IMPERIAL)
                        {
                            ui.selectable_value(&mut style.alt_units, Some(f), f.label());
                        }
                    });
            });
            let dark = ui.visuals().dark_mode;
            theme::row(ui, "Color", |ui| {
                if let Some(color) = crate::layers_ui::color_choice(
                    ui,
                    "Dimension color",
                    style.color,
                    "Default",
                    Some(crate::colour::Follows::Ink),
                    dark,
                ) {
                    style.color = color;
                }
            })
            .response
            .on_hover_text(
                "What dimensions and notes are drawn in on the canvas. Default: white on the \
             dark canvas, charcoal on the light one",
            );
        }
        if style != before {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.set_draft_style(style);
            self.drawing.editor.commit("Drafting style");
        }
    }

    /// The inspector for a picked dimension: prefix, suffix and tolerance. Returns true if a
    /// dimension is picked.
    pub(crate) fn dimension_inspector(&mut self, ui: &mut egui::Ui, sk: &mut Skeleton) -> bool {
        let Some(id) = self.drawing.selected_constraint else {
            return false;
        };
        let Some(c) = self.drawing.editor.doc.constraint(id).copied() else {
            return false;
        };
        if !c.is_dimension() {
            return false;
        }
        let angle = c.is_angle();
        let label = annotations::dimension_label(&self.drawing.editor.doc, Some(id), &c);
        let shown = match &label.stack {
            Some((u, l)) => format!("{} {u} / {l}{}", label.before, label.after),
            None => format!("{}{}", label.before, label.after),
        };
        sk.title(
            ui,
            Some(ToolKind::Dimension),
            crate::constraint_label(&self.drawing.editor.doc, &c),
            &shown,
        );
        let now = ui.input(|i| i.time);
        // Driven: a reference that reports the geometry's size rather than setting it.
        let driven = self.drawing.editor.doc.is_driven(id);
        let mut want = driven;
        if crate::theme::checkbox(ui, &mut want, "Driven (reference)")
            .on_hover_text(
                "A driven dimension reports the geometry's size, drawn gray, and doesn't \
                 hold it. Untick to make it drive the geometry again",
            )
            .changed()
        {
            if want {
                if let Err(e) = self.drawing.editor.set_driven(id, true) {
                    self.set_status(format!("Can't make it driven: it {e}"), true, now);
                }
            } else {
                self.make_driving(id, now);
            }
        }
        // Extension lines start past geometry they would run along, unless dragged.
        if self.drawing.editor.doc.extension_starts(id) != [None, None]
            && ui
                .button("Reset extension lines")
                .on_hover_text(
                    "Start the extension lines automatically again: a gap past the end of \
                     geometry they would run along, else a gap from the measured points",
                )
                .clicked()
        {
            self.drawing.editor.doc.begin();
            for end in 0..2 {
                let _ = self.drawing.editor.doc.set_extension_start(id, end, None);
            }
            self.drawing.editor.commit("Reset extension lines");
        }
        self.label_spot_items(ui, &[drift_core::AnnotationRef::Dimension(id)]);
        let mut note = self
            .drawing
            .editor
            .doc
            .dim_note(id)
            .cloned()
            .unwrap_or_default();
        let before = note.clone();
        if theme::fold_header(ui, "inspector_dimension_text", "Text", true) {
            theme::row(ui, "Prefix", |ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut note.prefix)
                        .hint_text("e.g. 4×")
                        .desired_width(ui.available_width()),
                );
            });
            theme::row(ui, "Suffix", |ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut note.suffix)
                        .hint_text("e.g. THRU")
                        .desired_width(ui.available_width()),
                );
            });
            dimension_chips(ui, &mut note);
            theme::row(ui, "Over line", |ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut note.above)
                        .hint_text("e.g. CLEAR OPENING")
                        .desired_width(ui.available_width()),
                )
                .on_hover_text("A line of text over the dimension line");
            });
            theme::row(ui, "Under line", |ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut note.below)
                        .hint_text("e.g. TO FACE OF STUD")
                        .desired_width(ui.available_width()),
                )
                .on_hover_text("A line of text under the dimension line");
            });
            theme::row(ui, "Show instead", |ui| {
                crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(&mut note.text)
                        .hint_text("e.g. EQ (the value still holds)")
                        .desired_width(ui.available_width()),
                )
                .on_hover_text(
                    "Text shown in place of the value, such as EQ or VARIES. The dimension still \
                 holds its value",
                );
            });
            if !note.text.is_empty() {
                let value = format!("{}{}", label.before, label.after);
                ui.label(
                    egui::RichText::new(format!(
                        "Holds {}",
                        self.drawing.editor.dimension_edit_text(id).unwrap_or(value)
                    ))
                    .small()
                    .weak(),
                );
            }
            let units = self.drawing.editor.doc.units();
            tolerance_rows(ui, &mut note.tolerance, false, angle, units);
        }
        if note != before {
            self.drawing.editor.doc.begin();
            self.drawing.editor.doc.set_dim_note(id, Some(note));
            self.drawing.editor.commit("Dimension text");
        }
        self.visibility_section(ui);
        self.style_section(ui);
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(if angle {
                "Double-click the dimension on the canvas to change its value."
            } else {
                "Double-click the dimension on the canvas to change its value. Drag the squares \
                 at the extension lines' starts to move them; double-click one to reset it."
            })
            .small()
            .weak(),
        );
        // (The bar over the canvas has no bin for a dimension.)
        sk.foot(Foot {
            delete: Some(Delete::Dimension(id)),
            ..Foot::default()
        });
        true
    }
}

/// What the Tolerance rows were used for this frame.
#[derive(Clone, Copy, Default)]
pub(crate) struct ToleranceChange {
    /// A kind was chosen from the menu. With several picked that differ, the one chosen may
    /// be what `tolerance` already held: it still goes to them all.
    pub chosen: bool,
    /// A size or the fit was typed or dragged: a run of these is one undo step.
    pub typed: bool,
}

/// A dimension's tolerance: a menu that starts at None, and under it the sizes of the kind
/// chosen, in the display unit (degrees for an `angle`). `mixed`: the picked dimensions don't
/// share one, and the menu says so until one is chosen for them all.
pub(crate) fn tolerance_rows(
    ui: &mut egui::Ui,
    tolerance: &mut Tolerance,
    mixed: bool,
    angle: bool,
    units: drift_core::Units,
) -> ToleranceChange {
    let mut change = ToleranceChange::default();
    let kinds = [
        Tolerance::None,
        Tolerance::Symmetric(0.1),
        Tolerance::Deviation {
            upper: 0.1,
            lower: 0.0,
        },
        Tolerance::Limits {
            upper: 0.1,
            lower: 0.1,
        },
        Tolerance::Fit("H7".into()),
    ];
    theme::row(ui, "Tolerance", |ui| {
        egui::ComboBox::from_id_salt("tolerance_kind")
            .icon(crate::theme::combo_icon)
            .selected_text(if mixed { "Mixed" } else { tolerance.label() })
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for k in kinds {
                    let same =
                        !mixed && std::mem::discriminant(&k) == std::mem::discriminant(tolerance);
                    if ui.selectable_label(same, k.label()).clicked() && !same {
                        *tolerance = k;
                        change.chosen = true;
                    }
                }
            });
    })
    .response
    .on_hover_text("What the size may be off by, written after the value");
    if mixed {
        return change;
    }
    let scale = if angle {
        1.0
    } else {
        units.length.mm_per_unit()
    };
    let unit = if angle { "°" } else { units.length.symbol() };
    let mut typed = false;
    let mut field = |ui: &mut egui::Ui, label: &str, v: &mut f64| {
        theme::row(ui, label, |ui| {
            let mut shown = *v / scale;
            if crate::theme::drag(
                ui,
                egui::DragValue::new(&mut shown)
                    .speed(0.001)
                    .max_decimals(4)
                    .suffix(format!(" {unit}")),
            )
            .changed()
            {
                *v = shown * scale;
                typed = true;
            }
        });
    };
    match tolerance {
        Tolerance::None => {}
        Tolerance::Symmetric(t) => field(ui, "±", t),
        Tolerance::Deviation { upper, lower } | Tolerance::Limits { upper, lower } => {
            field(ui, "Upper +", upper);
            field(ui, "Lower −", lower);
        }
        Tolerance::Fit(f) => {
            theme::row(ui, "Fit", |ui| {
                typed |= crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(f)
                        .hint_text("H7, g6…")
                        .desired_width(80.0),
                )
                .changed();
            });
        }
    }
    change.typed = typed;
    change
}

/// The quick texts for a dimension: before the value (×, Ø, ±) and after it (TYP, REF,
/// MIN, MAX, VIF, THRU), and EQ in place of the value. A chip already there comes off.
pub(crate) fn dimension_chips(ui: &mut egui::Ui, note: &mut drift_core::DimNote) {
    // (text, where it goes: -1 before, 1 after, 0 instead of the value, what it means)
    const CHIPS: [(&str, i8, &str); 10] = [
        ("×", -1, "Before the value: a count, such as 4×"),
        ("Ø", -1, "Before the value: a diameter"),
        ("±", -1, "Before the value"),
        ("TYP", 1, "Typical: the same elsewhere"),
        ("REF", 1, "Reference only"),
        ("MIN", 1, "Minimum"),
        ("MAX", 1, "Maximum"),
        ("VIF", 1, "Verify in field"),
        ("THRU", 1, "Through"),
        (
            "EQ",
            0,
            "Equal: shown instead of the value, which still holds",
        ),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (text, place, hint) in CHIPS {
            let on = match place {
                -1 => note.prefix.contains(text),
                1 => note.suffix.split_whitespace().any(|w| w == text),
                _ => note.text == text,
            };
            if theme::select_chip(ui, on, text)
                .on_hover_text(hint)
                .clicked()
            {
                match place {
                    0 => note.text = if on { String::new() } else { text.to_owned() },
                    -1 if on => note.prefix = note.prefix.replace(text, "").trim().to_owned(),
                    -1 => note.prefix.push_str(text),
                    _ if on => {
                        note.suffix = note
                            .suffix
                            .split_whitespace()
                            .filter(|w| *w != text)
                            .collect::<Vec<_>>()
                            .join(" ");
                    }
                    _ => {
                        if !note.suffix.is_empty() && !note.suffix.ends_with(' ') {
                            note.suffix.push(' ');
                        }
                        note.suffix.push_str(text);
                    }
                }
            }
        }
    });
}

/// One change to the picked dimensions' and annotations' own settings.
pub(crate) type StyleEdit = Box<dyn Fn(&mut StyleOverride)>;

/// A setting's row in the Drafting style section: the label (in the accent when the picked ones set it
/// themselves), the control, and a reset arrow when overridden. Returns whether reset was
/// clicked.
const RESET: f32 = 22.0;

/// The width a menu or a field takes in a [`style_row`]: what is left of the row, less the reset arrow
/// of a setting the picked ones set themselves.
pub(crate) fn style_menu_width(ui: &egui::Ui, overridden: bool) -> f32 {
    let reset = if overridden {
        RESET + ui.spacing().item_spacing.x
    } else {
        0.0
    };
    (ui.available_width() - reset).max(60.0)
}

pub(crate) fn style_row(
    ui: &mut egui::Ui,
    label: &str,
    overridden: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut reset = false;
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW_HEIGHT);
        let dark = ui.visuals().dark_mode;
        ui.allocate_ui_with_layout(
            egui::vec2(theme::LABEL_WIDTH, theme::ROW_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(theme::LABEL_WIDTH);
                let color = if overridden {
                    theme::accent(dark)
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.label(egui::RichText::new(label).color(color));
            },
        );
        add(ui);
        if overridden {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                reset = icons::button(ui, RESET, false, "Reset", |p, r, c| {
                    icons::glyph(p, r, icons::Glyph::Reset, c)
                })
                .on_hover_text("Back to the style's setting")
                .clicked();
            });
        }
    });
    reset
}

/// Whether a dimension has a head at each of two ends: all but a radius.
pub(crate) fn has_two_ends(c: &drift_core::Constraint) -> bool {
    c.is_dimension() && !matches!(c, drift_core::Constraint::Radius { .. })
}

/// What the Drafting style rows are shown for: the picked dimensions and annotations of the
/// model, or of a sheet.
pub(crate) struct StyleRows<'a> {
    /// The drawing's own style.
    pub drawing: DraftStyle,
    /// What each picked one sets itself, over the drawing's.
    pub own: &'a [StyleOverride],
    /// The drawing's named styles.
    pub styles: drift_core::Shared<BTreeMap<StyleId, NamedStyle>>,
    /// The style each could follow is one for notes, or one for the rest (`None`: some of
    /// each are picked).
    pub for_notes: Option<bool>,
    /// How their text is set: each one's, in the order of `own` (`None`: it isn't a note).
    pub notes: &'a [Option<NoteStyle>],
    /// These are a named style's own settings, not something's that is picked.
    pub of_style: bool,
    /// The Text height row (notes have their own, with their text).
    pub text_height: bool,
    /// The Arrows row. Not for notes alone: a note's leaders each have an end of their own,
    /// and only the arrow size reaches them.
    pub arrows: bool,
    /// Each of them has two ends (dimensions, none of them a radius): the heads can differ.
    pub two_ends: bool,
    /// The row for a dimension's other units: Dual units.
    pub numbers: bool,
    /// The rows for how a length is written, if they are of lengths: Units, Decimals, Round to and Zeros.
    pub lengths: bool,
    /// The rows for how an angle is, if some are of angles: Decimals and Angles.
    pub angles: bool,
    /// The drawing's units.
    pub units: Units,
    /// The rows for a dimension's lines and where its value goes.
    pub extension: bool,
    /// The unit text sizes are shown in.
    pub unit: drift_core::TextSizeUnit,
}

/// What the Drafting style rows asked for.
pub(crate) struct StyleChange {
    /// The change to make to each picked one's own settings.
    pub edit: Option<StyleEdit>,
    /// What to do about the named style they follow.
    pub pick: Option<StylePick>,
    /// "Drawing style…" was clicked.
    pub open_settings: bool,
}

impl StyleChange {
    /// Nothing asked for.
    pub(crate) const NONE: Self = Self {
        edit: None,
        pick: None,
        open_settings: false,
    };
}

/// The named style of what has the settings `own`: the look it gives, or no settings at all.
fn base_of(styles: &BTreeMap<StyleId, NamedStyle>, own: &StyleOverride) -> StyleOverride {
    let style = own.named.and_then(|id| styles.get(&id));
    style.map(|s| s.look).unwrap_or_default()
}

/// The menu of named styles, over the Drafting style rows: the one the picked ones follow, the
/// others there are, and a field for the name of a new one that looks as they do.
fn named_style_row(ui: &mut egui::Ui, rows: &StyleRows<'_>, notes: bool) -> Option<StylePick> {
    let mut pick = None;
    let first = rows.own.first()?.named;
    let mixed = differ(rows.own.iter().map(|o| o.named));
    let name = |id: Option<StyleId>| {
        id.and_then(|id| rows.styles.get(&id))
            .map_or("None", |s| &s.name)
    };
    theme::row(ui, "Named style", |ui| {
        let typed = ui.id().with("new_named_style");
        egui::ComboBox::from_id_salt("named_style")
            .icon(crate::theme::combo_icon)
            .selected_text(if mixed { "Mixed" } else { name(first) })
            .width(ui.available_width())
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let for_these = rows.styles.iter().filter(|(_, s)| s.for_notes() == notes);
                let all = std::iter::once(None).chain(for_these.map(|(id, _)| Some(*id)));
                for id in all {
                    let on = !mixed && first == id;
                    if ui.selectable_label(on, name(id)).clicked() {
                        if !on {
                            pick = Some(StylePick::Follow(id));
                        }
                        ui.close();
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let mut text: String = ui.data(|d| d.get_temp(typed)).unwrap_or_default();
                    let field = crate::theme::field(
                        ui,
                        egui::TextEdit::singleline(&mut text)
                            .hint_text("New from this")
                            .desired_width(130.0),
                    );
                    field.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::TextEdit,
                            true,
                            "New style name",
                        )
                    });
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let named = !text.trim().is_empty();
                    let add = ui
                        .add_enabled(named, egui::Button::new("Add style"))
                        .on_hover_text("A style that looks as this does, for others to follow");
                    if named && (enter || add.clicked()) {
                        pick = Some(StylePick::New(std::mem::take(&mut text)));
                        ui.close();
                    }
                    ui.data_mut(|d| d.insert_temp(typed, text));
                });
            });
    });
    pick
}

/// Whether `values` aren't all the same.
pub(crate) fn differ<T: PartialEq>(values: impl IntoIterator<Item = T>) -> bool {
    let mut values = values.into_iter();
    let first = values.next();
    values.any(|v| Some(&v) != first.as_ref())
}

/// Whether the picked ones are drawn with different values of one setting.
fn varies<T: PartialEq>(shown: &[DraftStyle], of: impl Fn(&DraftStyle) -> T) -> bool {
    differ(shown.iter().map(of))
}

/// What was chosen in a menu of a dimension's heads.
enum HeadChoice {
    Head(ArrowStyle),
    /// A head of its own for each end.
    Apart,
}

/// A menu of heads showing what `heads` are ("Mixed" when they differ); with `split` it ends
/// with "Different ends". `own`: the row has a reset arrow beside it.
fn head_menu(
    ui: &mut egui::Ui,
    salt: &str,
    own: bool,
    heads: &[ArrowStyle],
    split: bool,
) -> Option<HeadChoice> {
    let shown = heads.first().copied().unwrap_or_default();
    let mixed = differ(heads.iter().copied());
    let mut chosen = None;
    egui::ComboBox::from_id_salt(salt)
        .icon(crate::theme::combo_icon)
        .selected_text(if mixed { "Mixed" } else { shown.label() })
        .width(style_menu_width(ui, own))
        .height(crate::theme::HEADS_MENU)
        .show_ui(ui, |ui| {
            for a in ArrowStyle::ALL {
                if ui
                    .selectable_label(!mixed && shown == a, a.label())
                    .clicked()
                {
                    chosen = Some(HeadChoice::Head(a));
                }
            }
            if split {
                ui.separator();
                if ui.selectable_label(false, "Different ends").clicked() {
                    chosen = Some(HeadChoice::Apart);
                }
            }
        });
    chosen
}

const MASK_HINT: &str = "Hides what is behind a dimension's text. Its own line always stops at \
                         text set in it";

/// A menu of `all` in a row of a dimension's settings, showing what `values` are ("Mixed" when
/// they differ). What was picked.
fn choice_menu<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    salt: &str,
    (width, hint): (f32, &str),
    values: &[T],
    all: &[(T, String)],
    label: impl Fn(T) -> String,
) -> Option<T> {
    let shown = *values.first()?;
    let mixed = differ(values.iter().copied());
    let mut chosen = None;
    let text = if mixed {
        "Mixed".to_owned()
    } else {
        label(shown)
    };
    egui::ComboBox::from_id_salt(salt)
        .icon(crate::theme::combo_icon)
        .selected_text(text)
        .width(width)
        .height(crate::theme::HEADS_MENU)
        .show_ui(ui, |ui| {
            for (v, name) in all {
                let on = !mixed && *v == shown;
                if ui.selectable_label(on, name).clicked() && !on {
                    chosen = Some(*v);
                }
            }
        })
        .response
        .on_hover_text(hint);
    chosen
}

fn line_weight_menu(ui: &mut egui::Ui, width: f32, values: &[LineWeight]) -> Option<LineWeight> {
    let mut all: Vec<LineWeight> = LineWeight::ISO.to_vec();
    // (One it came with that isn't among them.)
    all.extend(values.iter().filter(|w| !LineWeight::ISO.contains(w)));
    all.sort_unstable();
    all.dedup();
    let all: Vec<_> = all.into_iter().map(|w| (w, w.label())).collect();
    let hint = "How thick a dimension's lines print. Filled arrowheads keep their size";
    choice_menu(
        ui,
        "dim_weight",
        (width, hint),
        values,
        &all,
        LineWeight::label,
    )
}

fn extensions_menu(
    ui: &mut egui::Ui,
    width: f32,
    values: &[ExtensionLines],
) -> Option<ExtensionLines> {
    let all = ExtensionLines::ALL.map(|e| (e, e.label().to_owned()));
    let hint = "Which extension lines are drawn. Start is at the first point measured";
    let label = |e: ExtensionLines| e.label().to_owned();
    choice_menu(ui, "dim_extensions", (width, hint), values, &all, label)
}

fn text_at_menu(ui: &mut egui::Ui, width: f32, values: &[DimTextAt]) -> Option<DimTextAt> {
    let all = DimTextAt::ALL.map(|t| (t, t.label().to_owned()));
    let hint = "Where a linear dimension's value goes: along its line, or level in a break in it";
    let label = |t: DimTextAt| t.label().to_owned();
    choice_menu(ui, "dim_text_at", (width, hint), values, &all, label)
}

/// The length a dimension's extension lines start out with, once they have one of their own.
const EXTENSION_LENGTH: f64 = 8.0;

/// Whether extension lines run to the geometry or are a length of their own, and that length
/// beside it. What was set: 0 to the geometry.
fn extension_length_field(ui: &mut egui::Ui, width: f32, values: &[f64]) -> Option<f64> {
    let fixed: Vec<bool> = values.iter().map(|v| *v > 0.0).collect();
    let all_fixed = fixed.iter().all(|f| *f);
    let field = 64.0;
    let menu = if all_fixed {
        (width - field - 6.0).max(60.0)
    } else {
        width
    };
    let all = [
        (false, "To geometry".to_owned()),
        (true, "Fixed".to_owned()),
    ];
    let hint = "Fixed: each runs this far back from the dimension line, and stops short of the \
                geometry. One dragged by its grip stays where it was put";
    let label = |f: bool| if f { "Fixed" } else { "To geometry" }.to_owned();
    let mut set = None;
    ui.horizontal(|ui| {
        let to = choice_menu(ui, "dim_ext_length", (menu, hint), &fixed, &all, label);
        // (The length one of them has, for them all.)
        let length = values.iter().copied().find(|v| *v > 0.0);
        let length = length.unwrap_or(EXTENSION_LENGTH);
        set = to.map(|f| if f { length } else { 0.0 });
        if all_fixed && let Some(&first) = values.first() {
            let mut v = first;
            let mixed = differ(values.iter().copied());
            if mm_field_mixed(ui, field, &mut v, 1.0..=100.0, mixed).changed() {
                set = Some(v);
            }
        }
    });
    set
}

/// The Drafting style section: each setting shows what the picked ones are drawn with (the
/// drawing's style unless they set it themselves; "Mixed" when they differ). Changing one
/// makes it theirs, marked in the accent with a reset arrow beside it. The model's Inspector
/// and a sheet's both show these rows; each writes the change where its annotations live.
pub(crate) fn style_rows(ui: &mut egui::Ui, rows: &StyleRows<'_>) -> StyleChange {
    let mut change = StyleChange::NONE;
    let own = rows.own;
    let Some(first) = own.first() else {
        return change;
    };
    let drawing = rows.drawing;
    let all: Vec<DraftStyle> = own.iter().map(|o| o.apply(&drawing)).collect();
    let Some(&shown) = all.first() else {
        return change;
    };
    // A setting is their own where it isn't the named style's (with none, where it is set at
    // all), and Reset takes it back to that.
    let set = |f: fn(&StyleOverride, &StyleOverride) -> bool| {
        own.iter().any(|o| f(o, &base_of(&rows.styles, o)))
    };
    let reset = |f: fn(&mut StyleOverride, &StyleOverride)| -> Option<StyleEdit> {
        let styles = rows.styles.clone();
        Some(Box::new(move |o| {
            let base = base_of(&styles, o);
            f(o, &base);
        }))
    };
    let style_of = |o: &StyleOverride| o.named.and_then(|id| rows.styles.get(&id));
    let overridden = own
        .iter()
        .enumerate()
        .map(|(k, o)| match style_of(o) {
            Some(style) => style.own_settings(o, rows.notes.get(k).and_then(Option::as_ref)),
            None => o.count(),
        })
        .max()
        .unwrap_or(0);
    let standard = drawing.standard.label();
    // (In an Inspector, a section that folds; a named style's own rows have no heading.)
    if !rows.of_style && !theme::fold_header(ui, "inspector_drafting_style", "Drafting style", true)
    {
        return change;
    }
    let edit = &mut change.edit;
    let follows = first.named.filter(|_| !differ(own.iter().map(|o| o.named)));
    let follows = follows.and_then(|id| rows.styles.get(&id));
    if !rows.of_style {
        if let Some(notes) = rows.for_notes {
            change.pick = named_style_row(ui, rows, notes);
        }
        // (On its own line, so it wraps in a narrow Inspector.)
        let of = match follows {
            Some(s) => s.name.clone(),
            None if own.iter().any(|o| o.named.is_some()) => "Different styles".to_owned(),
            None => format!("The drawing's style ({standard})"),
        };
        let text = if overridden == 0 {
            of
        } else {
            format!(
                "{of}, {overridden} setting{} changed here",
                if overridden == 1 { "" } else { "s" }
            )
        };
        theme::hint(ui, &text);
    }
    if rows.text_height {
        let mut v = shown.text_height;
        let mixed = varies(&all, |s| s.text_height);
        let own_height = set(|o, b| o.text_height != b.text_height);
        if style_row(ui, "Text height", own_height, |ui| {
            let w = style_menu_width(ui, own_height);
            if crate::theme::text_size(ui, w, &mut v, rows.unit, 0.5..=100.0, mixed).changed() {
                *edit = Some(Box::new(move |o| o.text_height = Some(v)));
            }
        }) {
            *edit = reset(|o, b| o.text_height = b.text_height);
        }
    }
    // With different ends there is a row for each, called as a sheet line's are.
    let apart = rows.two_ends && own.iter().any(|o| o.arrow_far.is_some());
    let own_far = set(|o, b| o.arrow_far != b.arrow_far);
    let own_arrow = set(|o, b| o.arrow != b.arrow);
    let heads: Vec<ArrowStyle> = all.iter().map(|s| s.arrow).collect();
    let name = if apart { "Start" } else { "Arrows" };
    if rows.arrows
        && style_row(ui, name, own_arrow, |ui| {
            let split = rows.two_ends && !apart;
            match head_menu(ui, "own_arrow", own_arrow, &heads, split) {
                Some(HeadChoice::Head(a)) => *edit = Some(Box::new(move |o| o.arrow = Some(a))),
                // (Each begins with the head it has.)
                Some(HeadChoice::Apart) => {
                    *edit = Some(Box::new(move |o| {
                        o.arrow_far = Some(o.apply(&drawing).arrow);
                    }));
                }
                None => {}
            }
        })
    {
        *edit = reset(|o, b| o.arrow = b.arrow);
    }
    if rows.arrows && apart {
        let heads: Vec<ArrowStyle> = all.iter().map(|s| s.arrow_far.unwrap_or(s.arrow)).collect();
        if style_row(ui, "End", own_far, |ui| {
            if let Some(HeadChoice::Head(a)) =
                head_menu(ui, "own_arrow_far", own_far, &heads, false)
            {
                *edit = Some(Box::new(move |o| o.arrow_far = Some(a)));
            }
        }) {
            *edit = reset(|o, b| o.arrow_far = b.arrow_far);
        }
    }
    let mut v = shown.arrow_size;
    let mixed = varies(&all, |s| s.arrow_size);
    let own_size = set(|o, b| o.arrow_size != b.arrow_size);
    if style_row(ui, "Arrow size", own_size, |ui| {
        let w = style_menu_width(ui, own_size);
        if mm_field_mixed(ui, w, &mut v, 0.5..=20.0, mixed).changed() {
            *edit = Some(Box::new(move |o| o.arrow_size = Some(v)));
        }
    }) {
        *edit = reset(|o, b| o.arrow_size = b.arrow_size);
    }
    if rows.extension {
        let mut v = shown.extension_gap;
        let mixed = varies(&all, |s| s.extension_gap);
        let own_gap = set(|o, b| o.extension_gap != b.extension_gap);
        if style_row(ui, "Ext. gap", own_gap, |ui| {
            let w = style_menu_width(ui, own_gap);
            if mm_field_mixed(ui, w, &mut v, 0.0..=10.0, mixed)
                .on_hover_text("Gap between the geometry and an extension line")
                .changed()
            {
                *edit = Some(Box::new(move |o| o.extension_gap = Some(v)));
            }
        }) {
            *edit = reset(|o, b| o.extension_gap = b.extension_gap);
        }
        let mut v = shown.extension_overshoot;
        let mixed = varies(&all, |s| s.extension_overshoot);
        let own_past = set(|o, b| o.extension_overshoot != b.extension_overshoot);
        if style_row(ui, "Ext. past", own_past, |ui| {
            let w = style_menu_width(ui, own_past);
            if mm_field_mixed(ui, w, &mut v, 0.0..=10.0, mixed)
                .on_hover_text("How far extension lines run past the dimension line")
                .changed()
            {
                *edit = Some(Box::new(move |o| o.extension_overshoot = Some(v)));
            }
        }) {
            *edit = reset(|o, b| o.extension_overshoot = b.extension_overshoot);
        }
    }
    if rows.extension {
        let own_ext = set(|o, b| o.extensions != b.extensions);
        let values: Vec<_> = all.iter().map(|s| s.extensions).collect();
        if style_row(ui, "Ext. lines", own_ext, |ui| {
            let w = style_menu_width(ui, own_ext);
            if let Some(e) = extensions_menu(ui, w, &values) {
                *edit = Some(Box::new(move |o| o.extensions = Some(e)));
            }
        }) {
            *edit = reset(|o, b| o.extensions = b.extensions);
        }
        let own_length = set(|o, b| o.extension_length != b.extension_length);
        let values: Vec<_> = all.iter().map(|s| s.extension_length).collect();
        if style_row(ui, "Ext. length", own_length, |ui| {
            let w = style_menu_width(ui, own_length);
            if let Some(mm) = extension_length_field(ui, w, &values) {
                *edit = Some(Box::new(move |o| o.extension_length = Some(mm)));
            }
        }) {
            *edit = reset(|o, b| o.extension_length = b.extension_length);
        }
        let own_weight = set(|o, b| o.line_weight != b.line_weight);
        let values: Vec<_> = all.iter().map(|s| s.line_weight).collect();
        if style_row(ui, "Line weight", own_weight, |ui| {
            let w = style_menu_width(ui, own_weight);
            if let Some(v) = line_weight_menu(ui, w, &values) {
                *edit = Some(Box::new(move |o| o.line_weight = Some(v)));
            }
        }) {
            *edit = reset(|o, b| o.line_weight = b.line_weight);
        }
        let own_at = set(|o, b| o.text_at != b.text_at);
        let values: Vec<_> = all.iter().map(|s| s.text_at).collect();
        if style_row(ui, "Value", own_at, |ui| {
            let w = style_menu_width(ui, own_at);
            if let Some(at) = text_at_menu(ui, w, &values) {
                *edit = Some(Box::new(move |o| o.text_at = Some(at)));
            }
        }) {
            *edit = reset(|o, b| o.text_at = b.text_at);
        }
        // (A mixed tick is a dash, and a click turns it on for them all.)
        let mixed = varies(&all, |s| s.text_mask);
        let mut mask = shown.text_mask && !mixed;
        let own_mask = set(|o, b| o.text_mask != b.text_mask);
        if style_row(ui, "Background", own_mask, |ui| {
            let tick = crate::theme::Checkbox::new(&mut mask, "Filled").indeterminate(mixed);
            if ui.add(tick).on_hover_text(MASK_HINT).changed() {
                *edit = Some(Box::new(move |o| o.text_mask = Some(mask)));
            }
        }) {
            *edit = reset(|o, b| o.text_mask = b.text_mask);
        }
    }
    if rows.lengths || rows.angles {
        value_rows(ui, rows, &all, edit);
    }
    if rows.lengths {
        let trailing_mixed = varies(&all, |s| s.trailing_zeros);
        let leading_mixed = varies(&all, |s| s.leading_zero);
        let mut trailing = shown.trailing_zeros && !trailing_mixed;
        let mut leading = shown.leading_zero && !leading_mixed;
        let zeros =
            set(|o, b| o.trailing_zeros != b.trailing_zeros || o.leading_zero != b.leading_zero);
        if style_row(ui, "Zeros", zeros, |ui| {
            // Side by side, or one over the other in a narrow pane.
            let mut both = |ui: &mut egui::Ui| {
                let tick = crate::theme::Checkbox::new(&mut trailing, "Trailing")
                    .indeterminate(trailing_mixed);
                if ui.add(tick).changed() {
                    *edit = Some(Box::new(move |o| o.trailing_zeros = Some(trailing)));
                }
                let tick = crate::theme::Checkbox::new(&mut leading, "Leading")
                    .indeterminate(leading_mixed);
                if ui.add(tick).changed() {
                    *edit = Some(Box::new(move |o| o.leading_zero = Some(leading)));
                }
            };
            if style_menu_width(ui, zeros) >= 170.0 {
                both(ui);
            } else {
                ui.vertical(both);
            }
        }) {
            *edit = reset(|o, b| {
                o.trailing_zeros = b.trailing_zeros;
                o.leading_zero = b.leading_zero;
            });
        }
    }
    if rows.numbers {
        let alt = shown.alt_units;
        let mixed = varies(&all, |s| s.alt_units);
        let own_alt = set(|o, b| o.alt_units != b.alt_units);
        if style_row(ui, "Dual units", own_alt, |ui| {
            egui::ComboBox::from_id_salt("own_alt_units")
                .icon(crate::theme::combo_icon)
                .selected_text(if mixed {
                    "Mixed"
                } else {
                    alt.map_or("None", LengthFormat::label)
                })
                .width(style_menu_width(ui, own_alt))
                .show_ui(ui, |ui| {
                    let options = std::iter::once(None).chain(
                        LengthFormat::METRIC
                            .into_iter()
                            .chain(LengthFormat::IMPERIAL)
                            .map(Some),
                    );
                    for f in options {
                        let label = f.map_or("None", LengthFormat::label);
                        if ui.selectable_label(!mixed && alt == f, label).clicked() {
                            *edit = Some(Box::new(move |o| o.alt_units = Some(f)));
                        }
                    }
                });
        }) {
            *edit = reset(|o, b| o.alt_units = b.alt_units);
        }
    }
    // Colour: the drawing's, or one of its own.
    let own_color = first.color.flatten();
    let mixed = differ(own.iter().map(|o| o.color));
    let dark = ui.visuals().dark_mode;
    let own_colour = set(|o, b| o.color != b.color);
    if style_row(ui, "Color", own_colour, |ui| {
        let custom = own_color.is_some();
        // (Less the swatch of a colour of its own.)
        let swatch = if custom && !mixed {
            ui.spacing().interact_size.x + ui.spacing().item_spacing.x + 16.0
        } else {
            0.0
        };
        let text = match (mixed, custom) {
            (true, _) => "Mixed",
            (false, true) => "Custom",
            (false, false) => "Drawing's",
        };
        egui::ComboBox::from_id_salt("own_colour")
            .icon(crate::theme::combo_icon)
            .selected_text(text)
            .width((style_menu_width(ui, own_colour) - swatch).max(60.0))
            .show_ui(ui, |ui| {
                let (follows, own) = (!mixed && !custom, !mixed && custom);
                if ui.selectable_label(follows, "Drawing's").clicked() && !follows {
                    *edit = Some(Box::new(|o| o.color = None));
                }
                if ui.selectable_label(own, "Custom").clicked() && !own {
                    let red = drift_core::Rgb([0xd0, 0x40, 0x40]);
                    *edit = Some(Box::new(move |o| o.color = Some(Some(red))));
                }
            });
        if let Some(c) = own_color.filter(|_| !mixed) {
            let c = crate::layers_ui::to_color32(Some(c), dark);
            let mut rgb = [c.r(), c.g(), c.b()];
            if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                let c = drift_core::Rgb(rgb);
                *edit = Some(Box::new(move |o| o.color = Some(Some(c))));
            }
        }
    }) {
        *edit = reset(|o, b| o.color = b.color);
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if rows.of_style {
            return;
        }
        if overridden > 0
            && ui
                .button("Reset all")
                .on_hover_text("Back to the style for everything")
                .clicked()
        {
            change.pick = Some(StylePick::Reset);
        }
        if let (Some(style), [_], true) = (follows, own, overridden > 0)
            && ui
                .button("Update style")
                .on_hover_text(format!(
                    "Make this how {} looks, for all that follows it",
                    style.name
                ))
                .clicked()
        {
            change.pick = Some(StylePick::Update);
        }
        if ui
            .button("Drawing style…")
            .on_hover_text("Change the style for the whole drawing (File → Drawing settings)")
            .clicked()
        {
            change.open_settings = true;
        }
    });
    change
}

/// The steps offered to round a length to (mm), for a drawing in metric or in inches.
fn steps(metric: bool) -> Vec<f64> {
    let inch = drift_core::units::MM_PER_INCH;
    if metric {
        vec![0.5, 1.0, 5.0, 10.0, 25.0, 50.0, 100.0]
    } else {
        [0.125, 0.25, 0.5, 1.0, 3.0, 6.0, 12.0]
            .map(|v| v * inch)
            .to_vec()
    }
}

/// The Drafting style rows for how a value is written: its unit, decimal places and step, and
/// how an angle is.
fn value_rows(
    ui: &mut egui::Ui,
    rows: &StyleRows<'_>,
    all: &[DraftStyle],
    edit: &mut Option<StyleEdit>,
) {
    let Some(shown) = all.first() else {
        return;
    };
    let own = |f: fn(&StyleOverride, &StyleOverride) -> bool| {
        rows.own.iter().any(|o| f(o, &base_of(&rows.styles, o)))
    };
    let reset = |f: fn(&mut StyleOverride, &StyleOverride)| -> Option<StyleEdit> {
        let styles = rows.styles.clone();
        Some(Box::new(move |o| {
            let base = base_of(&styles, o);
            f(o, &base);
        }))
    };
    let in_decimals = |s: &&DraftStyle| !s.units(&rows.units).length.is_fractional();
    if rows.lengths {
        let own_unit = own(|o, b| o.unit != b.unit);
        let mixed = varies(all, |s| s.unit);
        let name = |u: Option<LengthFormat>| u.map_or("Drawing's", LengthFormat::label);
        if style_row(ui, "Units", own_unit, |ui| {
            egui::ComboBox::from_id_salt("own_unit")
                .icon(crate::theme::combo_icon)
                .selected_text(if mixed { "Mixed" } else { name(shown.unit) })
                .width(style_menu_width(ui, own_unit))
                .show_ui(ui, |ui| {
                    let known = LengthFormat::METRIC
                        .into_iter()
                        .chain(LengthFormat::IMPERIAL);
                    for u in std::iter::once(None).chain(known.map(Some)) {
                        let on = !mixed && shown.unit == u;
                        if ui.selectable_label(on, name(u)).clicked() {
                            *edit = Some(Box::new(move |o| o.unit = u));
                        }
                    }
                });
        }) {
            *edit = reset(|o, b| o.unit = b.unit);
        }
    }
    // (A length in fractions of an inch has none.)
    if rows.angles || all.iter().any(|s| in_decimals(&s)) {
        let places = |s: &DraftStyle| {
            let u = s.units(&rows.units);
            match (rows.lengths, s.angles) {
                (true, _) => u.decimals,
                (false, AngleFormat::Decimal) => u.angle_decimals,
                (false, AngleFormat::Dms) => s.decimals.unwrap_or(0),
            }
        };
        let own_places = own(|o, b| o.decimals != b.decimals);
        // (A length and an angle have different ones of the drawing's: it says whose they are.)
        let both = rows.lengths && rows.angles;
        let mixed = if both {
            varies(all, |s| s.decimals)
        } else {
            varies(all, places)
        };
        let drawings = both && shown.decimals.is_none();
        let mut n = places(all.iter().find(in_decimals).unwrap_or(shown));
        if style_row(ui, "Decimals", own_places, |ui| {
            let mut field = egui::DragValue::new(&mut n)
                .speed(0.05)
                .range(0..=MOST_DECIMALS);
            if mixed {
                field = field.custom_formatter(|_, _| "Mixed".to_owned());
            } else if drawings {
                field = field.custom_formatter(|_, _| "Drawing's".to_owned());
            }
            let w = style_menu_width(ui, own_places);
            if crate::theme::drag_sized(ui, w, field).changed() {
                *edit = Some(Box::new(move |o| o.decimals = Some(n)));
            }
        }) {
            *edit = reset(|o, b| o.decimals = b.decimals);
        }
    }
    if rows.lengths {
        let own_step = own(|o, b| o.round != b.round);
        let mixed = varies(all, |s| s.round);
        let name = |step: Option<f64>| match step {
            None => "Not rounded".to_owned(),
            Some(mm) => {
                // (To places enough to say what it is.)
                let mut units = Units {
                    fraction: 64,
                    ..rows.units
                };
                while !units.is_exact(mm) && units.decimals < MOST_DECIMALS {
                    units.decimals += 1;
                }
                let mark = match units.length.is_metric() {
                    true => format!(" {}", units.length.symbol()),
                    // (In inches and feet the number has it.)
                    false => String::new(),
                };
                format!("Nearest {}{mark}", units.format_length(mm))
            }
        };
        if style_row(ui, "Round to", own_step, |ui| {
            egui::ComboBox::from_id_salt("own_step")
                .icon(crate::theme::combo_icon)
                .selected_text(if mixed {
                    "Mixed".to_owned()
                } else {
                    name(shown.round)
                })
                .width(style_menu_width(ui, own_step))
                .show_ui(ui, |ui| {
                    let known = steps(rows.units.length.is_metric());
                    for step in std::iter::once(None).chain(known.into_iter().map(Some)) {
                        let on = !mixed && shown.round == step;
                        if ui.selectable_label(on, name(step)).clicked() {
                            *edit = Some(Box::new(move |o| o.round = step));
                        }
                    }
                });
        }) {
            *edit = reset(|o, b| o.round = b.round);
        }
    }
    if rows.angles {
        let own_angles = own(|o, b| o.angles != b.angles);
        let mixed = varies(all, |s| s.angles);
        if style_row(ui, "Angles", own_angles, |ui| {
            egui::ComboBox::from_id_salt("own_angles")
                .icon(crate::theme::combo_icon)
                .selected_text(if mixed { "Mixed" } else { shown.angles.label() })
                .width(style_menu_width(ui, own_angles))
                .show_ui(ui, |ui| {
                    for a in AngleFormat::ALL {
                        let on = !mixed && shown.angles == a;
                        if ui.selectable_label(on, a.label()).clicked() {
                            *edit = Some(Box::new(move |o| o.angles = Some(a)));
                        }
                    }
                });
        }) {
            *edit = reset(|o, b| o.angles = b.angles);
        }
    }
}

impl DriftApp {
    /// The Drafting style section for the picked dimensions and annotations: [`style_rows`],
    /// written to the drawing's own table of what each sets itself.
    pub(crate) fn style_section(&mut self, ui: &mut egui::Ui) {
        let refs = self.picked_annotations();
        if refs.is_empty() {
            return;
        }
        let doc = &self.drawing.editor.doc;
        let own: Vec<StyleOverride> = refs.iter().map(|r| doc.style_override(*r)).collect();
        // What the picked ones are: dimensions (and ordinates) show numbers; notes have their
        // own text height in their Text section.
        let numbers = refs.iter().all(|r| match r {
            AnnotationRef::Dimension(_) => true,
            AnnotationRef::Annotation(id) => {
                matches!(
                    doc.annotation(*id),
                    Some(drift_core::Annotation::Ordinate { .. })
                )
            }
        });
        let notes = refs.iter().any(|r| match r {
            AnnotationRef::Annotation(id) => {
                matches!(
                    doc.annotation(*id),
                    Some(drift_core::Annotation::Note { .. })
                )
            }
            AnnotationRef::Dimension(_) => false,
        });
        let only_notes = refs.iter().all(|r| match r {
            AnnotationRef::Annotation(id) => {
                matches!(
                    doc.annotation(*id),
                    Some(drift_core::Annotation::Note { .. })
                )
            }
            AnnotationRef::Dimension(_) => false,
        });
        // What each writes: a length, an angle, or neither.
        let writes = |r: &AnnotationRef| -> (bool, bool) {
            use drift_core::{Annotation, Constraint, SlopeFormat, SpotKind};
            match r {
                AnnotationRef::Dimension(id) => {
                    let angle = doc.constraint(*id).is_some_and(Constraint::is_angle);
                    (!angle, angle)
                }
                AnnotationRef::Annotation(id) => match doc.annotation(*id) {
                    Some(
                        Annotation::Ordinate { .. }
                        | Annotation::HoleCallout { .. }
                        | Annotation::ChamferCallout { .. },
                    ) => (true, false),
                    Some(Annotation::Spot { what, .. }) => match what {
                        SpotKind::Slope { show } => (false, *show == SlopeFormat::Degrees),
                        SpotKind::Level { .. } | SpotKind::Coordinates { .. } => (true, false),
                    },
                    _ => (false, false),
                },
            }
        };
        let write = refs.iter().all(|r| writes(r) != (false, false));
        let lengths = write && refs.iter().any(|r| writes(r).0);
        let angles = write && refs.iter().any(|r| writes(r).1);
        let extension = refs
            .iter()
            .all(|r| matches!(r, AnnotationRef::Dimension(_)));
        let two_ends = refs.iter().all(|r| match r {
            AnnotationRef::Dimension(id) => doc.constraint(*id).is_some_and(has_two_ends),
            AnnotationRef::Annotation(_) => false,
        });
        let texts: Vec<Option<NoteStyle>> = refs
            .iter()
            .map(|r| match r {
                AnnotationRef::Annotation(id) => match doc.annotation(*id)? {
                    drift_core::Annotation::Note { style, .. } => Some(style.clone()),
                    _ => None,
                },
                AnnotationRef::Dimension(_) => None,
            })
            .collect();
        let change = style_rows(
            ui,
            &StyleRows {
                drawing: doc.draft_style(),
                own: &own,
                styles: doc.named_styles_shared(),
                for_notes: (only_notes || !notes).then_some(only_notes),
                notes: &texts,
                of_style: false,
                text_height: !notes,
                arrows: !only_notes,
                two_ends,
                numbers,
                lengths,
                angles,
                units: doc.units(),
                extension,
                unit: doc.units().text_size_unit(),
            },
        );
        if let Some(edit) = change.edit {
            self.drawing.editor.doc.begin();
            for r in &refs {
                let mut o = self.drawing.editor.doc.style_override(*r);
                edit(&mut o);
                self.drawing.editor.doc.set_style_override(*r, o);
            }
            // A value dragged is one undo step.
            self.commit_typing("Annotation style", Some("annotation style"));
        }
        if let Some(pick) = change.pick {
            let picked: Vec<Annotated> = refs.iter().map(|r| Annotated::Model(*r)).collect();
            self.pick_named_style(ui.ctx(), &picked, &pick);
        }
        if change.open_settings {
            self.open_drawing_settings_at(ui.ctx(), crate::app::start_ui::DrawingPage::Drafting);
        }
    }
}

impl DriftApp {
    /// Leader and Reset Label Position, for those of `refs` whose label was dragged off its
    /// line (#780). Whether one was used.
    pub(crate) fn label_spot_items(
        &mut self,
        ui: &mut egui::Ui,
        refs: &[drift_core::AnnotationRef],
    ) -> bool {
        let doc = &self.drawing.editor.doc;
        let off: Vec<(drift_core::ConstraintId, drift_core::LabelSpot)> = refs
            .iter()
            .filter_map(|r| match *r {
                drift_core::AnnotationRef::Dimension(id) => Some((id, doc.label_spot(id)?)),
                _ => None,
            })
            .collect();
        if off.is_empty() {
            return false;
        }
        let mut used = false;
        let mut leader = off.iter().all(|(_, s)| s.leader);
        if crate::theme::checkbox(ui, &mut leader, "Leader")
            .on_hover_text("A line from the moved label back to its dimension line")
            .changed()
        {
            self.drawing.editor.doc.begin();
            for (id, spot) in &off {
                let spot = drift_core::LabelSpot { leader, ..*spot };
                let _ = self.drawing.editor.doc.set_label_spot(*id, Some(spot));
            }
            self.drawing.editor.commit("Dimension leader");
            used = true;
        }
        if ui
            .button("Reset Label Position")
            .on_hover_text("Put the label back on its dimension line")
            .clicked()
        {
            self.drawing.editor.doc.begin();
            for (id, _) in &off {
                let _ = self.drawing.editor.doc.set_label_spot(*id, None);
            }
            self.drawing.editor.commit("Reset label position");
            used = true;
        }
        used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Switching ISO 129 / ASME Y14.5 takes the standard's preset but keeps the drawing's
    /// own choices, the mark style among them.
    #[test]
    fn a_new_standard_keeps_the_drawings_own_settings() {
        for mark in MarkStyle::ALL {
            let style = DraftStyle {
                scale: 20.0,
                color: Some(drift_core::Rgb([10, 20, 30])),
                mark,
                ..DraftStyle::preset(Standard::Iso)
            };
            let asme = restandard(style, Standard::Asme);
            assert_eq!(asme.standard, Standard::Asme);
            assert_eq!(asme.mark, mark);
            assert_eq!(asme.scale, 20.0);
            assert_eq!(asme.color, style.color);
            assert_eq!(restandard(asme, Standard::Iso).mark, mark);
        }
    }
}
