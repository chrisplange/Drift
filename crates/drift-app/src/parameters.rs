//! The Parameters tab (variables with sliders, options, pinned measurements) and the canvas
//! overlays that go with it (free-direction arrows, option ghosts).

use std::collections::{BTreeSet, HashMap};

use drift_core::units::FRACTIONS;
use drift_core::{
    EntityId, Kind, LengthFormat, Shape, SketchItem, VariableId, VariantId, dimension_kind,
};
use drift_solver::Freedom;
use eframe::egui::{self, Color32, Pos2, Stroke, Vec2, vec2};

use crate::DriftApp;
use crate::overlay::ScreenMap;

/// Edit buffers and view state for the Parameters tab.
#[derive(Default)]
pub struct ParamUi {
    new_name: String,
    new_expr: String,
    new_kind: Kind,
    /// Expression / name text being edited, per variable.
    expr_text: HashMap<VariableId, String>,
    name_text: HashMap<VariableId, String>,
    /// The slider being dragged: its range is fixed for the drag.
    slider_held: Option<VariableId>,
    /// The range a slider was last dragged in, kept after the drag (see [`KeptRange`]).
    slider_ranges: HashMap<VariableId, KeptRange>,
    option_name: String,
    /// Whether a new option keeps the whole sketch (or only the variable values).
    option_whole: bool,
    /// An option being renamed, and the name typed so far.
    renaming: Option<(VariantId, String)>,
    /// Options drawn faintly as ghosts (for the session, like other view switches).
    pub ghosted: BTreeSet<VariantId>,
    pub show_free: bool,
    /// Each ghost's geometry as of a document revision (`None`: it doesn't solve).
    ghosts: HashMap<VariantId, (u64, Option<Vec<SketchItem>>)>,
    /// How many times a ghost's geometry was worked out (tests count them).
    pub(crate) ghost_computations: usize,
    free: Option<(u64, HashMap<EntityId, Freedom>)>,
}

/// The range a slider was dragged in, and the value it was made around (`origin`, the
/// middle of the track). It is kept after the drag, so the knob stays where it was let go
/// and a drag back to the middle, or a double-click, brings the original value back. A new
/// value typed into the field gets a range of its own, as does one set any other way that
/// is off the track.
#[derive(Clone, Copy)]
struct KeptRange {
    lo: f64,
    hi: f64,
    origin: f64,
}

impl KeptRange {
    /// Whether `value` is on the track.
    fn holds(&self, value: f64) -> bool {
        let near = 1e-9 * (self.hi - self.lo);
        self.lo - near <= value && value <= self.hi + near
    }
}

/// A slider range around a value, so a short drag makes a small change: half as much again
/// either way (45° for an angle, ±1 for a number at zero). A length's never reaches zero
/// (#742); a length at zero or below gets no slider.
fn slider_range(kind: Kind, v: f64) -> (f64, f64) {
    match kind {
        Kind::Angle => (v - 45.0, v + 45.0),
        _ if v > 0.0 => (v * 0.5, v * 1.5),
        _ if v < 0.0 => (v * 1.5, v * 0.5),
        _ => (-1.0, 1.0),
    }
}

/// Whether a variable of `kind` at `v` gets a slider (see [`slider_range`]).
fn has_slider(kind: Kind, v: f64) -> bool {
    kind != Kind::YesNo && (kind != Kind::Length || v > 0.0)
}

/// A variable's expression as its field shows it: a plain yes/no value as `Yes` or `No`.
fn shown_expression(kind: Kind, expr: &str) -> String {
    let tidy = drift_core::units::tidy_expression(expr);
    match (kind, tidy.as_str()) {
        (Kind::YesNo, "1") => "Yes".to_owned(),
        (Kind::YesNo, "0") => "No".to_owned(),
        _ => tidy,
    }
}

/// How wide the Parameters panel's name column is, in a panel `room` wide whose longest
/// name is `widest` wide as text: what the name takes with its field's margins, no less than
/// short names had (three tenths of the panel, 64 to 110), no more than six tenths of it.
fn name_column(room: f32, widest: f32) -> f32 {
    let least = (room * 0.3).clamp(64.0, 110.0);
    let most = (room * 0.6).max(least);
    (widest + 12.0).clamp(least, most).floor()
}

impl DriftApp {
    pub(crate) fn parameters_panel(&mut self, ui: &mut egui::Ui, now: f64) {
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        let output = crate::theme::pane_scroll(ui, area, |ui| {
            // The drawing's units and drafting standard are in Preferences: this tab is
            // for what drives the sketch.
            self.variables_section(ui, now);
            self.options_section(ui, now);
            self.measurements_section(ui);
            self.patterns_section(ui);
        });
        self.panel_scrolled(ui, crate::dock::Panel::Parameters, &output);
    }

    fn patterns_section(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Hatch patterns");
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        let custom: Vec<(String, String)> = self
            .hatch_patterns
            .custom()
            .iter()
            .map(|p| (p.name.clone(), p.description.clone()))
            .collect();
        if custom.is_empty() {
            ui.label(
                egui::RichText::new(format!(
                    "{} built-in patterns. Import AutoCAD or Revit .pat files to add your own; \
                     they are saved in the drawing.",
                    drift_draft::builtin().len()
                ))
                .weak(),
            );
        }
        let mut remove = None;
        for (name, description) in &custom {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::theme::ROW_HEIGHT);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tip = "Remove this pattern from the drawing";
                    if crate::theme::delete_button(ui, "×", tip).clicked() {
                        remove = Some(name.clone());
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(name).family(crate::theme::bold()));
                        ui.add(
                            egui::Label::new(egui::RichText::new(description).weak()).truncate(),
                        );
                    });
                });
            });
        }
        if let Some(name) = remove {
            self.remove_pattern(&name);
        }
        if ui.button("Import .pat…").clicked() {
            self.pick_file(crate::app::document::Picking::Patterns);
        }
    }

    pub(crate) fn units_section(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Units");
        let mut units = self.drawing.editor.doc.units();
        let before = units;
        let metric = units.length.is_metric();
        match crate::theme::segmented(ui, metric, &[(true, "Metric"), (false, "Imperial")]) {
            Some(true) if !metric => units.length = LengthFormat::Millimetre,
            Some(false) if metric => units.length = LengthFormat::Inch,
            _ => {}
        }
        ui.add_space(4.0);
        let formats: &[LengthFormat] = if units.length.is_metric() {
            &LengthFormat::METRIC
        } else {
            &LengthFormat::IMPERIAL
        };
        crate::theme::row(ui, "Format", |ui| {
            egui::ComboBox::from_id_salt("length_format")
                .icon(crate::theme::combo_icon)
                .selected_text(units.length.label())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for &f in formats {
                        ui.selectable_value(&mut units.length, f, f.label());
                    }
                });
        });
        if units.length.is_fractional() {
            crate::theme::row(ui, "Round to", |ui| {
                egui::ComboBox::from_id_salt("fraction")
                    .icon(crate::theme::combo_icon)
                    .selected_text(format!("1/{}\"", units.fraction))
                    .show_ui(ui, |ui| {
                        for f in FRACTIONS {
                            ui.selectable_value(&mut units.fraction, f, format!("1/{f}\""));
                        }
                    });
                crate::theme::checkbox(ui, &mut units.zero_feet, "Show 0'");
            });
        } else {
            crate::theme::row(ui, "Decimals", |ui| {
                crate::theme::drag(ui, egui::DragValue::new(&mut units.decimals).range(0..=8));
            });
        }
        crate::theme::row(ui, "Text sizes", |ui| {
            let options = drift_core::TextSizeUnit::ALL.map(|u| (u, u.symbol()));
            if let Some(u) = crate::theme::segmented(ui, units.text_size_unit(), &options) {
                units.text_size = Some(u);
            }
        })
        .response
        .on_hover_text(
            "What paper text sizes are shown in: the drafting text height, notes and the \
             Text tool. Any of them can be typed whatever this is",
        );
        crate::theme::row(ui, "Angles", |ui| {
            crate::theme::drag(
                ui,
                egui::DragValue::new(&mut units.angle_decimals)
                    .range(0..=8)
                    .suffix(" decimals"),
            );
        });
        if units != before {
            self.drawing.editor.set_units(units);
        }
    }

    fn variables_section(&mut self, ui: &mut egui::Ui, now: f64) {
        crate::theme::section(ui, "Variables");
        let units = self.drawing.editor.doc.units();
        let vars: Vec<_> = self
            .drawing
            .editor
            .doc
            .variables()
            .map(|(id, v)| (id, v.clone()))
            .collect();
        if vars.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Name values (width = 120) and use them in dimensions: type \
                     =width or width/2 into a dimension.",
                )
                .weak(),
            );
        }
        let mut status = None;
        let mut remove = None;
        // One grid for the rows and for the new variable under them: the name, "=", and the
        // value taking what is left.
        // The name column is as wide as the longest name (ShelfOpening1 and ShelfOpening2
        // must read apart), up to six tenths of the panel: a longer one scrolls in its field
        // and is said whole when pointed at.
        let room = ui.available_width();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let widest = (vars.iter())
            .map(|(_, v)| {
                let text = ui.painter().layout_no_wrap(
                    v.name.clone(),
                    font.clone(),
                    egui::Color32::PLACEHOLDER,
                );
                text.size().x
            })
            .fold(0.0, f32::max);
        let name_width = name_column(room, widest);
        for (id, var) in &vars {
            let value = self
                .drawing
                .editor
                .evaluation()
                .value(&self.drawing.editor.doc, *id);
            let mut value_left = 0.0;
            ui.horizontal(|ui| {
                // Name (renamed on Enter or when focus leaves).
                let name = self
                    .drawing
                    .params
                    .name_text
                    .entry(*id)
                    .or_insert_with(|| var.name.clone());
                let r = crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(name).desired_width(name_width),
                )
                .on_hover_text(format!(
                    "{}: a {}",
                    var.name,
                    var.kind.label().to_lowercase()
                ));
                if r.lost_focus() {
                    let text = std::mem::take(name);
                    self.drawing.params.name_text.remove(id);
                    if text.trim() != var.name
                        && let Err(e) = self.drawing.editor.rename_variable(*id, &text)
                    {
                        status = Some(format!("Can't rename {}: {e}", var.name));
                    }
                } else if !r.has_focus() {
                    *name = var.name.clone();
                }
                ui.label(egui::RichText::new("=").weak());
                let shown = shown_expression(var.kind, &var.expr);
                let expr = self
                    .drawing
                    .params
                    .expr_text
                    .entry(*id)
                    .or_insert_with(|| shown.clone());
                value_left = ui.cursor().left();
                let room = ui.available_width() - 20.0 - ui.spacing().item_spacing.x;
                let r = crate::theme::field(
                    ui,
                    egui::TextEdit::singleline(expr)
                        .desired_width(room)
                        .id(egui::Id::new(("var_expr", id.0))),
                );
                if r.lost_focus() {
                    let text = std::mem::take(expr);
                    self.drawing.params.expr_text.remove(id);
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && text.trim() != shown {
                        // (A typed value is a new original for its slider.)
                        self.drawing.params.slider_ranges.remove(id);
                        if let Err(e) = self.drawing.editor.set_variable(*id, &text) {
                            status = Some(format!("Can't set {}: {e}", var.name));
                        }
                    }
                } else if !r.has_focus() {
                    *expr = shown;
                }
                if crate::theme::delete_button(ui, "Delete variable", "Delete variable").clicked() {
                    remove = Some(*id);
                }
            });
            // A plain value gets a slider to scrub it; an expression shows what it comes to.
            match value {
                // A plain yes/no value is a box to tick (#820).
                Some(Ok(v))
                    if var.kind == Kind::YesNo && self.drawing.editor.is_scrubbable(*id) =>
                {
                    ui.horizontal(|ui| {
                        let indent = value_left - ui.cursor().left() + 4.0;
                        ui.add_space(indent - ui.spacing().item_spacing.x);
                        let mut on = drift_core::units::is_yes(v);
                        let tick = crate::theme::checkbox(ui, &mut on, "Ticked").on_hover_text(
                            "A yes/no value: what a block shows or hides by it, and 1 or 0 in \
                             a formula",
                        );
                        if tick.changed()
                            && let Err(e) = self
                                .drawing
                                .editor
                                .set_variable(*id, if on { "yes" } else { "no" })
                        {
                            status = Some(format!("Can't set {}: {e}", var.name));
                        }
                    });
                }
                Some(Ok(v))
                    if self.drawing.editor.is_scrubbable(*id) && has_slider(var.kind, v) =>
                {
                    self.slider(ui, *id, var.kind, v);
                }
                Some(Ok(v)) => {
                    ui.horizontal(|ui| {
                        // Under the expression it comes from.
                        let indent = value_left - ui.cursor().left() + 4.0;
                        ui.add_space(indent - ui.spacing().item_spacing.x);
                        ui.label(
                            egui::RichText::new(format!("= {}", units.format(var.kind, v))).weak(),
                        );
                    });
                }
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                }
                None => {}
            }
            ui.add_space(2.0);
        }
        if let Some(id) = remove
            && let Err(e) = self.drawing.editor.remove_variable(id)
        {
            status = Some(format!("Can't delete it: {e}"));
        }
        // Add a variable.
        ui.add_space(4.0);
        let mut enter = false;
        ui.horizontal(|ui| {
            crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut self.drawing.params.new_name)
                    .hint_text("name")
                    .desired_width(name_width),
            );
            ui.label(egui::RichText::new("=").weak());
            let r = crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut self.drawing.params.new_expr)
                    .hint_text("value or expression")
                    .desired_width(ui.available_width()),
            );
            enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("new_kind")
                .icon(crate::theme::combo_icon)
                .selected_text(self.drawing.params.new_kind.label())
                .width(name_width)
                .show_ui(ui, |ui| {
                    for k in Kind::ALL {
                        ui.selectable_value(&mut self.drawing.params.new_kind, k, k.label());
                    }
                });
            if ui.button("Add").clicked() || enter {
                match self.drawing.editor.add_variable(
                    &self.drawing.params.new_name,
                    &self.drawing.params.new_expr,
                    self.drawing.params.new_kind,
                ) {
                    Ok(_) => {
                        self.drawing.params.new_name.clear();
                        self.drawing.params.new_expr.clear();
                    }
                    Err(e) => status = Some(format!("Can't add it: {e}")),
                }
            }
        });
        if let Some(text) = status {
            self.set_status(text, true, now);
        }
    }

    fn slider(&mut self, ui: &mut egui::Ui, id: VariableId, kind: Kind, value: f64) {
        let held = self.drawing.params.slider_held == Some(id);
        let kept = self.drawing.params.slider_ranges.get(&id).copied();
        let (lo, hi, origin) = match kept {
            Some(k) if held || k.holds(value) => (k.lo, k.hi, k.origin),
            _ => {
                let (lo, hi) = slider_range(kind, value);
                (lo, hi, value)
            }
        };
        // In the drawing's unit, so it stops at round numbers of what is shown.
        let unit = match kind {
            Kind::Length => self.drawing.editor.doc.units().length.mm_per_unit(),
            _ => 1.0,
        };
        let mut v = value / unit;
        let width = ui.spacing().slider_width;
        ui.spacing_mut().slider_width = ui.available_width();
        let r = crate::theme::slider_bare(
            ui,
            egui::Slider::new(&mut v, lo / unit..=hi / unit).clamping(egui::SliderClamping::Always),
        );
        ui.spacing_mut().slider_width = width;
        let at = if hi > lo {
            (v * unit - lo) / (hi - lo)
        } else {
            0.0
        };
        crate::theme::paint_slider(ui, &r, at as f32);
        // (Held from the press: a click on the track changes it too, and ends below.)
        if r.drag_started() || r.changed() {
            self.drawing.params.slider_held = Some(id);
            (self.drawing.params.slider_ranges).insert(id, KeptRange { lo, hi, origin });
        }
        if r.changed() && v != value / unit {
            // (A value within rounding of zero is zero: an angle or number range spans it.)
            let v = if v.abs() <= 1e-9 * (hi - lo) / unit {
                0.0
            } else {
                v
            };
            self.drawing.editor.scrub_variable(id, v * unit);
        }
        // A double-click puts back the value the range was made around. (Its presses may
        // have nudged the value: that and the way back are one undo step.)
        // (Asked of the pointer: a slider senses drags only, never clicks.)
        let twice = r.contains_pointer()
            && ui.input(|i| {
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
            });
        if twice && kept.is_some() {
            self.drawing.params.slider_held = Some(id);
            self.drawing.editor.scrub_variable(id, origin);
        }
        // Only this slider's own drag ends here: every other slider is drawn, not dragged,
        // while this one is, and ending the scrub from there let go of this one's range. It
        // was then made around each new value, frame by frame, and the value ran down to
        // zero (#742).
        let owns = self.drawing.params.slider_held == Some(id);
        if owns && !r.dragged() {
            self.drawing.params.slider_held = None;
            if self.drawing.editor.is_scrubbing() {
                self.drawing.editor.end_scrub();
            }
        }
    }

    fn options_section(&mut self, ui: &mut egui::Ui, now: f64) {
        crate::theme::section(ui, "Options");
        let active = self.drawing.editor.active_variant();
        let options: Vec<_> = self
            .drawing
            .editor
            .doc
            .variants()
            .map(|(id, v)| (id, v.name.clone(), v.is_sketch()))
            .collect();
        if options.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Save the drawing as it is to come back to it in one step: its variable \
                     values, or the whole sketch.",
                )
                .weak(),
            );
        }
        let mut status = None;
        for (id, name, whole) in options {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::theme::ROW_HEIGHT);
                let kind = if whole { "Whole sketch" } else { "Values only" };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if crate::theme::delete_button(ui, "×", "Delete").clicked() {
                        self.drawing.editor.remove_variant(id);
                        self.drawing.params.ghosted.remove(&id);
                    }
                    let update_tip = if whole {
                        "Store the sketch as it is now in this option"
                    } else {
                        "Store the current values in this option"
                    };
                    if ui
                        .small_button("Update")
                        .on_hover_text(update_tip)
                        .clicked()
                    {
                        self.drawing.editor.update_variant(id);
                    }
                    let mut shown = self.drawing.params.ghosted.contains(&id);
                    let tip = if active == Some(id) {
                        "Ghost: the drawing is in this option now"
                    } else {
                        "Show this option faintly behind the drawing"
                    };
                    if crate::layers_ui::icon_toggle(
                        ui,
                        &mut shown,
                        crate::icons::Glyph::Eye,
                        true,
                        tip,
                    ) {
                        if shown {
                            self.drawing.params.ghosted.insert(id);
                        } else {
                            self.drawing.params.ghosted.remove(&id);
                        }
                    }
                    ui.label(
                        egui::RichText::new(if whole { "sketch" } else { "values" })
                            .size(crate::theme::size::CAPTION)
                            .color(crate::theme::neutrals(ui.visuals().dark_mode).tertiary),
                    );
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if let Some((rid, text)) = &mut self.drawing.params.renaming
                            && *rid == id
                        {
                            let r = crate::theme::field(
                                ui,
                                egui::TextEdit::singleline(text)
                                    .desired_width(ui.available_width()),
                            );
                            if r.lost_focus() {
                                let text = std::mem::take(text);
                                self.drawing.params.renaming = None;
                                if !text.trim().is_empty() && text.trim() != name {
                                    self.drawing.editor.rename_variant(id, &text);
                                }
                            } else {
                                r.request_focus();
                            }
                        } else {
                            let r = crate::theme::radio(ui, active == Some(id), &name)
                                .on_hover_text(format!(
                                    "{kind}. Click to apply; double-click to rename"
                                ));
                            if r.double_clicked() {
                                self.drawing.params.renaming = Some((id, name.clone()));
                            } else if r.clicked()
                                && active != Some(id)
                                && let Err(e) = self.drawing.editor.apply_variant(id)
                            {
                                status = Some(format!("Can't apply {name}: {e}"));
                            }
                        }
                    });
                });
            });
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            crate::theme::field(
                ui,
                egui::TextEdit::singleline(&mut self.drawing.params.option_name)
                    .hint_text("name")
                    .desired_width(ui.available_width() - 118.0 - ui.spacing().item_spacing.x),
            );
            egui::ComboBox::from_id_salt("option_kind")
                .icon(crate::theme::combo_icon)
                .width(118.0)
                .selected_text(if self.drawing.params.option_whole {
                    "Whole sketch"
                } else {
                    "Values only"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.drawing.params.option_whole,
                        false,
                        "Values only",
                    )
                    .on_hover_text("The variables' values, applied over the sketch as it is");
                    ui.selectable_value(
                        &mut self.drawing.params.option_whole,
                        true,
                        "Whole sketch",
                    )
                    .on_hover_text("Everything in the drawing, to return to as it was");
                });
        });
        if ui
            .button("Save current")
            .on_hover_text("Save the drawing as it is now as an option (saved in the file)")
            .clicked()
        {
            let n = self.drawing.editor.doc.variants().count() + 1;
            let name = if self.drawing.params.option_name.trim().is_empty() {
                format!("Option {n}")
            } else {
                std::mem::take(&mut self.drawing.params.option_name)
            };
            self.drawing
                .editor
                .save_option(&name, self.drawing.params.option_whole);
        }
        if let Some(text) = status {
            self.set_status(text, true, now);
        }
    }

    fn measurements_section(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Pinned measurements");
        let units = self.drawing.editor.doc.units();
        let pinned: Vec<_> = self
            .drawing
            .editor
            .doc
            .measurements()
            .map(|(id, c)| (id, *c))
            .collect();
        if pinned.is_empty() {
            ui.label(
                egui::RichText::new("Select geometry and use Pin measurement in the Inspector.")
                    .weak(),
            );
        }
        let mut unpin = None;
        for (id, c) in pinned {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::theme::ROW_HEIGHT);
                let value = drift_solver::measure(&self.drawing.editor.doc, &c)
                    .map_or("—".into(), |v| units.format(dimension_kind(&c), v));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Unpin").clicked() {
                        unpin = Some(id);
                    }
                    ui.label(value);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let name = crate::constraint_label(&self.drawing.editor.doc, &c);
                        ui.add(egui::Label::new(egui::RichText::new(name).weak()).truncate());
                    });
                });
            });
        }
        if let Some(id) = unpin {
            self.drawing.editor.unpin_measurement(id);
        }
    }

    /// Free-direction arrows on under-defined points.
    pub(crate) fn paint_free_directions(&mut self, painter: &egui::Painter, map: &ScreenMap) {
        // Hidden mid-drag (and mid-scrub): they would be stale, and recomputing them every
        // frame would slow the drag on large sketches.
        if !self.drawing.params.show_free || self.drawing.editor.doc.in_transaction() {
            return;
        }
        let revision = self.drawing.editor.doc.revision();
        if self
            .drawing
            .params
            .free
            .as_ref()
            .is_none_or(|(r, _)| *r != revision)
        {
            self.drawing.params.free = Some((
                revision,
                drift_solver::free_directions_with(
                    &self.drawing.editor.doc,
                    self.drawing.editor.lowering().as_deref(),
                ),
            ));
        }
        let Some((_, free)) = &self.drawing.params.free else {
            return;
        };
        let color = Color32::from_rgb(0x3d, 0xa5, 0xf5);
        let stroke = Stroke::new(1.5, color);
        let arrow = |from: Pos2, dir: Vec2| {
            let tip = from + dir * 13.0;
            painter.line_segment([from + dir * 4.0, tip], stroke);
            let n = dir.rot90() * 3.0;
            painter.line_segment([tip, tip - dir * 4.0 + n], stroke);
            painter.line_segment([tip, tip - dir * 4.0 - n], stroke);
        };
        for (id, freedom) in free {
            let Ok(p) = self.drawing.editor.doc.point(*id) else {
                continue;
            };
            let at = map.to_screen(p);
            if !map.rect.contains(at) {
                continue;
            }
            match freedom {
                Freedom::Line(d) => {
                    let dir = map.way(*d);
                    arrow(at, dir);
                    arrow(at, -dir);
                }
                Freedom::Plane => {
                    for dir in [
                        vec2(1.0, 0.0),
                        vec2(-1.0, 0.0),
                        vec2(0.0, 1.0),
                        vec2(0.0, -1.0),
                    ] {
                        arrow(at, dir * 0.8);
                    }
                }
            }
        }
    }

    /// The ghosts' geometry, worked out again after each committed edit (never during a
    /// drag or any edit under way, which would cost a solve per option per frame).
    pub(crate) fn refresh_ghosts(&mut self) {
        let doc = &self.drawing.editor.doc;
        self.drawing
            .params
            .ghosted
            .retain(|id| doc.variant(*id).is_some());
        let ghosted = &self.drawing.params.ghosted;
        self.drawing
            .params
            .ghosts
            .retain(|id, _| ghosted.contains(id));
        if doc.in_transaction() {
            return;
        }
        let revision = doc.revision();
        for &id in &self.drawing.params.ghosted {
            if self
                .drawing
                .params
                .ghosts
                .get(&id)
                .is_none_or(|(r, _)| *r != revision)
            {
                self.drawing.params.ghost_computations += 1;
                let items = self.drawing.editor.variant_geometry(id);
                self.drawing.params.ghosts.insert(id, (revision, items));
            }
        }
    }

    /// The options picked as ghosts, drawn faintly behind the sketch (not the one the
    /// drawing is in: it would cover the drawing exactly).
    pub(crate) fn paint_ghosts(&mut self, painter: &egui::Painter, map: &ScreenMap) {
        if self.drawing.params.ghosted.is_empty() {
            return;
        }
        self.refresh_ghosts();
        let active = self.drawing.editor.active_variant();
        let palette = [
            Color32::from_rgb(0xb3, 0x88, 0xff),
            Color32::from_rgb(0xff, 0x9e, 0x5e),
            Color32::from_rgb(0x4d, 0xd0, 0xc4),
            Color32::from_rgb(0xf0, 0x6e, 0xaa),
        ];
        let order: Vec<VariantId> = self
            .drawing
            .editor
            .doc
            .variants()
            .map(|(id, _)| id)
            .collect();
        for (i, id) in order.iter().enumerate() {
            if Some(*id) == active {
                continue;
            }
            let Some((_, Some(items))) = self.drawing.params.ghosts.get(id) else {
                continue;
            };
            let stroke = Stroke::new(1.2, palette[i % palette.len()].gamma_multiply(0.55));
            for item in items {
                paint_shape(painter, map, &item.shape, stroke);
            }
        }
    }
}

pub(crate) fn paint_shape(painter: &egui::Painter, map: &ScreenMap, shape: &Shape, stroke: Stroke) {
    match *shape {
        Shape::Line { a, b } => {
            painter.line_segment([map.to_screen(a), map.to_screen(b)], stroke);
        }
        Shape::Circle { center, radius } => {
            painter.circle_stroke(
                map.to_screen(center),
                (radius * map.camera.scale) as f32,
                stroke,
            );
        }
        Shape::Arc { .. } | Shape::Ellipse { .. } | Shape::Bezier { .. } => {
            let tol = drift_core::tolerance::FLATTEN_PX / map.camera.scale;
            let points = shape
                .flatten(tol)
                .into_iter()
                .map(|p| map.to_screen(p))
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
        Shape::Point(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name column fits the longest name, so names that differ at their end read
    /// apart; short names keep the width they had, and no name takes the whole panel.
    #[test]
    fn the_name_column_fits_the_longest_name() {
        assert_eq!(name_column(300.0, 20.0), 90.0, "short names: as before");
        assert_eq!(name_column(300.0, 130.0), 142.0, "ShelfOpening1 whole");
        assert_eq!(name_column(300.0, 400.0), 180.0, "six tenths at most");
        assert_eq!(name_column(150.0, 400.0), 90.0);
    }

    #[test]
    fn slider_ranges_bracket_the_value() {
        assert_eq!(slider_range(Kind::Length, 20.0), (10.0, 30.0));
        assert_eq!(slider_range(Kind::Number, -4.0), (-6.0, -2.0));
        assert_eq!(slider_range(Kind::Number, 0.0), (-1.0, 1.0));
        assert_eq!(slider_range(Kind::Angle, 30.0), (-15.0, 75.0));
        // A length's slider never reaches zero, and a length at zero or below has none.
        for v in [1e-6, 0.3, 1828.8, 1e7] {
            let (lo, hi) = slider_range(Kind::Length, v);
            assert!(lo > 0.0 && lo < v && v < hi, "{v}: {lo}..{hi}");
        }
        assert!(!has_slider(Kind::Length, 0.0) && !has_slider(Kind::Length, -5.0));
        assert!(has_slider(Kind::Angle, 0.0) && has_slider(Kind::Number, -5.0));
    }
}
