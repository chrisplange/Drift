//! The inspector for fills and hatches, and the Fill tool's settings.

use drift_core::{FillId, FillKind, Hatch};
use drift_draft::{Pattern, Placement};

use crate::colour::Follows;
use crate::layers_ui::{color_choice, color_choice_of, fill_by_layer_follows, weight_combo};
use crate::*;
use drift_edit::fills::{FillStyle, PatternLibrary};

/// What a fill being edited is on, which says what a colour it hasn't set reads as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FillOn {
    /// A layer of the model, with what its fills' By layer colour shows as (see
    /// [`fill_by_layer_follows`]).
    Layer(Option<Follows>),
    /// A sheet's paper: there are no layers, and a pattern has one size.
    Paper,
}

impl FillOn {
    /// What no colour of its own is called, for a hatch's lines or a solid.
    fn unset(self, hatch: bool) -> &'static str {
        match self {
            FillOn::Layer(_) => "By layer",
            FillOn::Paper if hatch => "Ink",
            FillOn::Paper => "Default",
        }
    }

    /// What it shows as.
    fn shows(self, hatch: bool) -> Option<Follows> {
        match self {
            FillOn::Layer(follows) => follows,
            FillOn::Paper if hatch => Some(Follows::Ink),
            FillOn::Paper => Some(Follows::Colour(crate::output::DEFAULT_FILL)),
        }
    }
}

/// How much bigger pattern `h` is set in the model than on paper: one with a real size is
/// drawn at the drawing's scale (1 : `n`) there, so brick reads as brick.
fn paper_factor(patterns: &PatternLibrary, h: &Hatch, n: f64) -> f64 {
    if patterns.get(&h.pattern).is_some_and(|p| p.model) {
        1.0 / n
    } else {
        1.0
    }
}

/// `style`, a fill's in the model, for a new fill on a sheet's paper in a drawing at 1 : `n`:
/// its pattern from the paper's corner, so neighbouring hatches line up, and one at real size
/// at the drawing's scale.
pub(crate) fn style_on_paper(style: &FillStyle, n: f64) -> FillStyle {
    let mut style = style.clone();
    if let FillKind::Hatch(h) = &mut style.kind {
        if h.model {
            h.scale /= n;
        }
        h.model = false;
        h.origin = DVec2::ZERO;
    }
    style
}

/// `now`, edited from `was` on a sheet's paper: another pattern picked keeps how much its
/// scale was changed, not the scale that was right for the last one.
pub(crate) fn rescale_on_paper(
    was: &FillStyle,
    now: &mut FillStyle,
    patterns: &PatternLibrary,
    n: f64,
) {
    if let (FillKind::Hatch(a), FillKind::Hatch(b)) = (&was.kind, &mut now.kind) {
        if a.pattern != b.pattern {
            b.scale *= paper_factor(patterns, b, n) / paper_factor(patterns, a, n);
        }
        b.model = false;
    }
}

/// A small swatch of a hatch pattern, drawn with the painter.
pub(super) fn swatch(
    ui: &mut egui::Ui,
    pattern: Option<&Pattern>,
    size: egui::Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    paint_swatch(ui, rect, pattern, None);
    response
}

/// Draw a hatch pattern's swatch in `rect` (no pattern: a solid fill's): about five of its
/// rows, whatever its real size, or at `scale` (points to a millimetre of the pattern) where
/// swatches side by side are to show their sizes against each other.
pub(super) fn paint_swatch(
    ui: &egui::Ui,
    rect: egui::Rect,
    pattern: Option<&Pattern>,
    scale: Option<f64>,
) {
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    match pattern {
        None => {
            painter.rect_filled(
                rect.shrink(1.0),
                3.0,
                visuals.text_color().gamma_multiply(0.45),
            );
        }
        Some(pattern) => {
            let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
            // (The swatch itself, as a region: no need to find it among curves each paint.)
            let region = drift_geom::regions::Region::rectangle(DVec2::ZERO, DVec2::new(w, h));
            let spacing = pattern.min_spacing();
            let scale = match scale {
                Some(scale) => scale,
                None if spacing.is_finite() && spacing > 0.0 => {
                    (h / 5.0 / spacing).clamp(0.01, 40.0)
                }
                None => 1.0,
            };
            let placement = Placement {
                scale,
                ..Placement::default()
            };
            let hatching = drift_draft::hatch(&region, pattern, &placement, None, 6000);
            let stroke = egui::Stroke::new(1.0, visuals.text_color());
            let to = |p: DVec2| egui::pos2(rect.left() + p.x as f32, rect.bottom() - p.y as f32);
            for [a, b] in hatching.segments {
                if a == b {
                    painter.circle_filled(to(a), 0.8, stroke.color);
                } else {
                    painter.line_segment([to(a), to(b)], stroke);
                }
            }
            for a in hatching.arcs {
                // (Small on screen: a chord every 15° is round enough.)
                let steps = (a.sweep.to_degrees() / 15.0).ceil().max(1.0) as usize;
                let points = (0..=steps)
                    .map(|i| {
                        let t = a.start + a.sweep * i as f64 / steps as f64;
                        to(a.center + DVec2::from_angle(t) * a.radius)
                    })
                    .collect();
                painter.add(egui::Shape::line(points, stroke));
            }
        }
    }
    painter.rect_stroke(
        rect,
        3.0,
        egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );
}

/// A hatch's pattern: a button that opens the pattern browser.
fn pattern_combo(ui: &mut egui::Ui, h: &mut Hatch, patterns: &PatternLibrary, width: f32) {
    super::pattern_browser::pattern_button(ui, h, patterns, width);
}

/// Edit a fill style. Returns true if it changed. `on`: what it is on. `angle`: with a hatch's Angle
/// row (a hatch with its own Pattern alignment rows has it there).
pub(crate) fn fill_style_editor(
    ui: &mut egui::Ui,
    style: &mut FillStyle,
    patterns: &PatternLibrary,
    on: FillOn,
    dark: bool,
    id: &str,
    angle: bool,
) -> bool {
    let before = style.clone();
    let now = KindChoice::of(&style.kind);
    if let Some(choice) = theme::segmented(ui, now, &KINDS)
        && choice != now
    {
        style.kind = choice.kind();
    }
    ui.add_space(4.0);
    fill_style_fields(ui, style, patterns, on, dark, id, angle);
    *style != before
}

/// A fill's kind, as the controls offer it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KindChoice {
    Solid,
    Paper,
    Hatch,
}

const KINDS: [(KindChoice, &str); 3] = [
    (KindChoice::Solid, "Solid"),
    (KindChoice::Paper, "Paper"),
    (KindChoice::Hatch, "Hatch"),
];

impl KindChoice {
    fn of(kind: &FillKind) -> Self {
        match kind {
            FillKind::Solid => KindChoice::Solid,
            FillKind::Paper => KindChoice::Paper,
            FillKind::Hatch(_) => KindChoice::Hatch,
        }
    }

    /// A fill of this kind; a hatch of the default pattern.
    fn kind(self) -> FillKind {
        match self {
            KindChoice::Solid => FillKind::Solid,
            KindChoice::Paper => FillKind::Paper,
            KindChoice::Hatch => FillKind::Hatch(Hatch::new("ANSI31")),
        }
    }
}

/// What a fill style editor with a None choice did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FillEdit {
    Unchanged,
    Changed,
    /// None was chosen: the fill is to go.
    Removed,
}

/// Edit a fill style, with None (no fill) beside Solid and Hatch, as a shape's Fill.
pub(crate) fn fill_style_editor_or_none(
    ui: &mut egui::Ui,
    style: &mut FillStyle,
    patterns: &PatternLibrary,
    on: FillOn,
    dark: bool,
    id: &str,
    angle: bool,
) -> FillEdit {
    let before = style.clone();
    let now = KindChoice::of(&style.kind);
    let mut options = vec![(None, "None")];
    options.extend(KINDS.map(|(k, label)| (Some(k), label)));
    match theme::segmented(ui, Some(now), &options) {
        Some(None) => return FillEdit::Removed,
        Some(Some(choice)) if choice != now => style.kind = choice.kind(),
        _ => {}
    }
    ui.add_space(4.0);
    fill_style_fields(ui, style, patterns, on, dark, id, angle);
    if *style != before {
        FillEdit::Changed
    } else {
        FillEdit::Unchanged
    }
}

/// A fill style's fields: colour and opacity for a solid fill; pattern, scale, angle, size,
/// lines and background for a hatch.
fn fill_style_fields(
    ui: &mut egui::Ui,
    style: &mut FillStyle,
    patterns: &PatternLibrary,
    on: FillOn,
    dark: bool,
    id: &str,
    angle: bool,
) {
    match &mut style.kind {
        FillKind::Paper => {
            theme::row(ui, "Color", |ui| {
                ui.label("The paper's, opaque")
                    .on_hover_text("Hides what is beneath it; prints white");
            });
        }
        FillKind::Solid => {
            theme::row(ui, "Color", |ui| {
                if let Some(c) = color_choice(
                    ui,
                    "Fill color",
                    style.color,
                    on.unset(false),
                    on.shows(false),
                    dark,
                ) {
                    style.color = c;
                }
            });
            theme::row(ui, "Opacity", |ui| {
                let mut percent = (style.opacity * 100.0).round();
                if theme::value_slider(ui, &mut percent, 0.0..=100.0, "%", false).changed() {
                    style.opacity = percent / 100.0;
                }
            });
        }
        FillKind::Hatch(h) => {
            theme::row(ui, "Pattern", |ui| {
                ui.horizontal(|ui| {
                    swatch(ui, patterns.get(&h.pattern), egui::vec2(34.0, 20.0));
                    let width = ui.available_width();
                    pattern_combo(ui, h, patterns, width);
                });
            });
            theme::row(ui, "Scale", |ui| {
                crate::theme::drag(
                    ui,
                    egui::DragValue::new(&mut h.scale)
                        .speed(0.02)
                        .range(0.001..=10_000.0)
                        .prefix("× "),
                );
            });
            if angle {
                theme::row(ui, "Angle", |ui| {
                    crate::theme::drag(
                        ui,
                        egui::DragValue::new(&mut h.angle)
                            .speed(1.0)
                            .range(-360.0..=360.0)
                            .suffix("°"),
                    );
                });
            }
            // Drafting patterns keep their size on paper (scaled by the drawing scale); model
            // patterns have a real-world size and scale with the geometry.
            // (A finish is a real thing with a real size: it has no paper size to choose.)
            let finish = patterns
                .get(&h.pattern)
                .is_some_and(|p| p.model && p.section() == "Finishes");
            if on != FillOn::Paper && (!finish || !h.model) {
                theme::row(ui, "Size", |ui| {
                    if let Some(model) =
                        theme::segmented(ui, h.model, &[(false, "Paper size"), (true, "Real size")])
                    {
                        h.model = model;
                    }
                });
            }
            theme::row(ui, "Lines", |ui| {
                if let Some(c) = color_choice(
                    ui,
                    "Hatch line color",
                    style.color,
                    on.unset(true),
                    on.shows(true),
                    dark,
                ) {
                    style.color = c;
                }
            });
            theme::row(ui, "Weight", |ui| {
                let mut w = style.weight;
                if weight_combo(ui, ("hatch_weight", id), &mut w, None) {
                    style.weight = w;
                }
            });
            theme::row(ui, "Background", |ui| {
                let mut on = h.background.is_some();
                if crate::theme::checkbox(ui, &mut on, "").changed() {
                    h.background = on.then_some(drift_core::Rgb([0xff, 0xf4, 0xd6]));
                }
                if let Some(bg) = &mut h.background {
                    let mut rgb = bg.0;
                    if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                        *bg = drift_core::Rgb(rgb);
                    }
                }
            });
        }
    }
}

impl DriftApp {
    /// The inspector's fill sections: selected fills, the Fill tool's settings, or buttons to
    /// fill the selected region. Returns true if it showed something that replaces the usual
    /// "No selection" content.
    /// What is wrong with a fill, with what to do about it: its boundary lost, or an
    /// edit dividing its area.
    pub(crate) fn fill_notices(&mut self, ui: &mut egui::Ui, first: FillId) {
        let Some(fill) = self.drawing.editor.doc.fill(first).cloned() else {
            return;
        };
        let shapes = self.drawing.editor.fill_shapes();
        let shape = shapes.get(&first);
        if shape.is_none_or(|s| s.lost) {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Boundary lost: its curves no longer enclose an area. It keeps its last \
                 shape until you re-pick it.",
                )
                .color(crate::theme::error_color(ui.visuals().dark_mode))
                .small(),
            );
            if ui.button("Re-pick boundary").clicked()
                && !self.model_tool_refused_on_sheet(ToolKind::Fill)
            {
                self.drawing.editor.repick_fill = Some(first);
                self.set_tool(ToolKind::Fill);
            }
        }
        if let Some(parts) = shape.filter(|_| fill.divided).map(|s| s.parts) {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "Covers {parts} areas: an edit divided its area, and it was kept whole."
                ))
                .color(theme::warning_color(ui.visuals().dark_mode))
                .small(),
            );
            ui.horizontal_wrapped(|ui| {
                let result = if ui
                    .button("Fit to its seed's area")
                    .on_hover_text("Cover only the area where it was first clicked")
                    .clicked()
                {
                    Some(self.drawing.editor.fit_fill_to_seed(first))
                } else if ui
                    .button(format!("Split into {parts}"))
                    .on_hover_text("One fill per area, each in this style")
                    .clicked()
                {
                    Some(self.drawing.editor.split_fill(first).map(|_| ()))
                } else {
                    if ui
                        .button("Keep whole")
                        .on_hover_text("Clear the mark and keep covering every area")
                        .clicked()
                    {
                        self.drawing.editor.keep_fill_whole(first);
                    }
                    None
                };
                if let Some(Err(e)) = result {
                    self.drawing.editor.out.notice = Some(e);
                }
            });
        }
    }

    pub(crate) fn fill_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        let dark = ui.visuals().dark_mode;
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        let fills: Vec<FillId> = self
            .drawing
            .editor
            .selected_fills
            .iter()
            .copied()
            .filter(|id| self.drawing.editor.doc.fill(*id).is_some())
            .collect();
        // A picked group's shapes' fills come with it: the curves' inspector shows the group
        // and their Fill.
        if !self.drawing.editor.selection.is_empty()
            && fills
                .iter()
                .all(|f| self.drawing.editor.fill_group(*f).is_some())
        {
            return false;
        }
        if let Some(&first) = fills.first() {
            #[expect(
                clippy::expect_used,
                reason = "fills holds only ids the document has a fill for (filtered above)"
            )]
            let fill = self
                .drawing
                .editor
                .doc
                .fill(first)
                .cloned()
                .expect("exists");
            let shapes = self.drawing.editor.fill_shapes();
            let shape = shapes.get(&first).cloned();
            // Not a shape's (those have the shape inspector): an area fill, and why (#202).
            let kind = (fills.len() == 1).then(|| self.drawing.editor.fill_kind(first));
            let title = match (&fill.kind, fills.len()) {
                (FillKind::Solid | FillKind::Paper, 1) => "Area fill".to_owned(),
                (FillKind::Hatch(_), 1) => "Area hatch".to_owned(),
                (_, n) => format!("{n} fills"),
            };
            let why = match &kind {
                Some(Err(why)) => format!("Not a shape: {}", why.reason()),
                _ => String::new(),
            };
            app::panels::title(ui, Some(ToolKind::Fill), &title, &why);
            self.inspector_layer_row(ui);
            if let Some(Err(drift_edit::fills::NotAShape::Corners(_))) = kind
                && ui
                    .button("Join corners")
                    .on_hover_text("Join the corners that touch but aren't one point: a shape")
                    .clicked()
            {
                // (The registry's command, as in the palette and the Modify menu.)
                let ctx = ui.ctx().clone();
                self.run_command(&ctx, crate::commands::Command::JoinCorners);
                return true;
            }
            self.fill_notices(ui, first);
            if theme::fold_header(ui, "inspector_fill_style", "Style", true) {
                let mut style = FillStyle::of(&fill);
                let aligned = fills.len() == 1 && matches!(fill.kind, FillKind::Hatch(_));
                let doc = &self.drawing.editor.doc;
                let on = FillOn::Layer(fill_by_layer_follows(
                    doc,
                    fills.iter().filter_map(|f| doc.fill(*f)).map(|f| f.layer),
                ));
                if fill_style_editor(
                    ui,
                    &mut style,
                    &self.hatch_patterns,
                    on,
                    dark,
                    "selected",
                    !aligned,
                ) {
                    self.drawing.editor.doc.begin();
                    for id in &fills {
                        if let Some(mut f) = self.drawing.editor.doc.fill(*id).cloned() {
                            style.apply(&mut f);
                            self.drawing.editor.doc.set_fill(*id, f);
                        }
                    }
                    self.drawing.editor.commit("Edit fill");
                }
                if aligned {
                    self.made_to_size(ui, first);
                    self.pattern_alignment(ui, first);
                }
            }
            self.shown_when_section(ui);
            if theme::fold_header(ui, "inspector_arrange", "Arrange", true) {
                self.arrange_icons(ui);
            }
            if let Some(shape) = shape
                && theme::fold_header(ui, "inspector_area", "Area", true)
            {
                let units = self.drawing.editor.doc.units();
                let r = &shape.region;
                theme::row(ui, "Area", |ui| {
                    ui.label(units.format_area(r.area));
                });
                theme::row(ui, "Perimeter", |ui| {
                    ui.label(units.format_readout(r.perimeter));
                });
                theme::row(ui, "Centroid", |ui| {
                    ui.label(format!(
                        "{}, {}",
                        units.format_readout(r.centroid.x),
                        units.format_readout(r.centroid.y)
                    ));
                });
            }
            ui.add_space(12.0);
            if theme::danger_button(ui, "Delete").clicked() {
                self.drawing.editor.delete_selection();
            }
            return true;
        }
        false
    }

    /// The Fill tool's inspector: the style the next fill gets, whatever is selected (a
    /// fill just made is selected; clicking it again gives it this style).
    pub(crate) fn fill_tool_inspector(&mut self, ui: &mut egui::Ui) -> bool {
        if self.tool.kind() != ToolKind::Fill {
            return false;
        }
        let dark = ui.visuals().dark_mode;
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        app::panels::title(ui, Some(ToolKind::Fill), "Fill / hatch", "New fills");
        theme::hint(
            ui,
            if self.drawing.editor.repick_fill.is_some() {
                "Click inside the area that should be the fill's new boundary."
            } else if self.drawing.editor.fill_eyedropper {
                "Click a fill or hatch to pick up its style."
            } else {
                "Click inside a closed area to fill it with this style; click a fill again to \
                 give it this style. Alt+click a fill to pick up its style."
            },
        );
        theme::section(ui, "New fills");
        let mut style = self.drawing.editor.prefs.fill_style.clone();
        let on = self.new_fill_on();
        if fill_style_editor(ui, &mut style, &self.hatch_patterns, on, dark, "tool", true) {
            self.drawing.editor.prefs.fill_style = style;
        }
        ui.add_space(6.0);
        self.eyedropper_button(ui);
        true
    }

    /// Whether a click on the canvas would pick up a fill's style: the Fill tool with its
    /// eyedropper on, or Alt held.
    pub(crate) fn picking_up_fill_style(&self, ui: &egui::Ui) -> bool {
        self.tool.kind() == ToolKind::Fill
            && (self.drawing.editor.fill_eyedropper || ui.input(|i| i.modifiers.alt))
    }

    fn eyedropper_button(&mut self, ui: &mut egui::Ui) {
        let on = self.drawing.editor.fill_eyedropper;
        // The eyedropper, as the colour picker's (named for assistive tech and its tooltip).
        if crate::colour::icon_button(ui, "Pick up a style", on, crate::colour::paint_dropper)
            .on_hover_ui(|ui| {
                theme::command_tip(
                    ui,
                    "Pick up a style",
                    "Alt+click",
                    "Click a fill or hatch to use its style for new fills",
                );
            })
            .clicked()
        {
            self.drawing.editor.fill_eyedropper = !on;
        }
    }

    /// The Fill tool's bar: solid or hatch, the colour or pattern, and the eyedropper.
    pub(crate) fn fill_tool_bar(&mut self, ui: &mut egui::Ui) {
        self.fill_style_bar(ui);
        self.eyedropper_button(ui);
    }

    /// The drawing tools' Fill control: whether closed shapes come out filled as they are
    /// drawn, and in what style (the Fill tool's).
    pub(crate) fn new_shape_fill_bar(&mut self, ui: &mut egui::Ui) {
        crate::theme::checkbox(ui, &mut self.drawing.editor.prefs.fill_new_shapes, "Fill")
            .on_hover_text(
                "Closed shapes are filled or hatched as they are drawn, in this style (the \
                 Fill tool's); the fill is part of the shape's undo step",
            );
        if self.drawing.editor.prefs.fill_new_shapes {
            self.fill_style_bar(ui);
        }
    }

    /// Solid or hatch, and the colour or pattern, of the current fill style.
    pub(crate) fn fill_style_bar(&mut self, ui: &mut egui::Ui) {
        let mut style = self.drawing.editor.prefs.fill_style.clone();
        let on = if self.drawing.view.sheet_preview {
            FillOn::Paper
        } else {
            self.new_fill_on()
        };
        self.style_bar(ui, &mut style, on);
        if style != self.drawing.editor.prefs.fill_style {
            // Hatch after Solid brings back the pattern it had, not the default.
            if let (FillKind::Solid | FillKind::Paper, FillKind::Hatch(_)) =
                (&self.drawing.editor.prefs.fill_style.kind, &style.kind)
                && let Some(h) = self.last_hatch.clone()
            {
                style.kind = FillKind::Hatch(h);
            }
            self.set_fill_style(style);
        }
    }

    /// Make `style` the Fill tool's, remembering the hatch it replaces.
    fn set_fill_style(&mut self, style: FillStyle) {
        if let FillKind::Hatch(h) = &self.drawing.editor.prefs.fill_style.kind {
            self.last_hatch = Some(h.clone());
        }
        self.drawing.editor.prefs.fill_style = style;
    }

    /// Switch the Fill tool between Solid and the hatch it last had (H with the tool on,
    /// #497); returns what it is now, for the status line.
    pub(crate) fn toggle_fill_solid(&mut self) -> String {
        let mut style = self.drawing.editor.prefs.fill_style.clone();
        style.kind = match style.kind {
            FillKind::Hatch(_) => FillKind::Solid,
            FillKind::Solid | FillKind::Paper => FillKind::Hatch(
                self.last_hatch
                    .clone()
                    .unwrap_or_else(|| Hatch::new("ANSI31")),
            ),
        };
        self.set_fill_style(style);
        format!("Fill: {}", self.fill_tool_mode())
    }

    /// What the Fill tool fills with: "Solid" or "Hatch ANSI31" (for its hint).
    pub(crate) fn fill_tool_mode(&self) -> String {
        match &self.drawing.editor.prefs.fill_style.kind {
            FillKind::Solid => "Solid".to_owned(),
            FillKind::Paper => "Paper".to_owned(),
            FillKind::Hatch(h) => format!("Hatch {}", h.pattern),
        }
    }

    /// A new fill goes on the current layer: its By layer colour shows as that layer's.
    pub(crate) fn new_fill_on(&self) -> FillOn {
        let doc = &self.drawing.editor.doc;
        FillOn::Layer(fill_by_layer_follows(doc, [doc.current_layer()]))
    }

    /// Solid or hatch, and the colour or pattern, of a fill style, across a bar. `on`: what
    /// it is on.
    pub(crate) fn style_bar(&mut self, ui: &mut egui::Ui, style: &mut FillStyle, on: FillOn) {
        let dark = ui.visuals().dark_mode;
        self.style_kind(ui, style);
        match &mut style.kind {
            FillKind::Paper => {}
            FillKind::Solid => {
                if let Some(c) = color_choice_of(
                    ui,
                    "Fill color",
                    style.color,
                    on.unset(false),
                    on.shows(false),
                    dark,
                    90.0,
                ) {
                    style.color = c;
                }
            }
            FillKind::Hatch(h) => {
                swatch(
                    ui,
                    self.hatch_patterns.get(&h.pattern),
                    egui::vec2(34.0, 20.0),
                );
                pattern_combo(ui, h, &self.hatch_patterns, 120.0);
            }
        }
    }

    /// Whether a fill style is solid or a hatch.
    pub(crate) fn style_kind(&mut self, ui: &mut egui::Ui, style: &mut FillStyle) {
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        let now = KindChoice::of(&style.kind);
        if let Some(choice) = app::context_ui::choice(ui, now, &KINDS) {
            style.kind = choice.kind();
        }
    }

    /// The colour of a solid fill style or the pattern of a hatch, as a row of an inspector
    /// (what [`Self::style_bar`] shows after the kind).
    pub(crate) fn style_row(&mut self, ui: &mut egui::Ui, style: &mut FillStyle, on: FillOn) {
        let dark = ui.visuals().dark_mode;
        match &mut style.kind {
            FillKind::Paper => {}
            FillKind::Solid => {
                theme::row(ui, "Color", |ui| {
                    if let Some(c) = color_choice(
                        ui,
                        "Fill color",
                        style.color,
                        on.unset(false),
                        on.shows(false),
                        dark,
                    ) {
                        style.color = c;
                    }
                });
            }
            FillKind::Hatch(h) => {
                theme::row(ui, "Pattern", |ui| {
                    swatch(
                        ui,
                        self.hatch_patterns.get(&h.pattern),
                        egui::vec2(34.0, 20.0),
                    );
                    let width = ui.available_width();
                    pattern_combo(ui, h, &self.hatch_patterns, width);
                });
            }
        }
    }

    /// Buttons under a selected region's measurements: fill or hatch it.
    pub(crate) fn region_fill_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(seed) = self.drawing.editor.selected_region else {
            return;
        };
        ui.add_space(6.0);
        let mut make = None;
        ui.horizontal(|ui| {
            if ui
                .button("Fill")
                .on_hover_text("Fill this area with a solid color")
                .clicked()
            {
                make = Some(FillKind::Solid);
            }
            if ui
                .button("Hatch")
                .on_hover_text("Hatch this area with the Fill tool's pattern")
                .clicked()
            {
                make = Some(match &self.drawing.editor.prefs.fill_style.kind {
                    FillKind::Hatch(h) => FillKind::Hatch(h.clone()),
                    FillKind::Solid | FillKind::Paper => FillKind::Hatch(Hatch::new("ANSI31")),
                });
            }
        });
        if let Some(kind) = make {
            let saved = self.drawing.editor.prefs.fill_style.clone();
            self.drawing.editor.prefs.fill_style.kind = kind;
            let result = self.drawing.editor.add_fill_at(seed);
            self.drawing.editor.prefs.fill_style = saved;
            if let Err(e) = result {
                let now = ui.input(|i| i.time);
                self.set_status(e, true, now);
            }
        }
    }
}

impl DriftApp {
    /// The canvas menu's Hatch submenu for the picked fills: a pattern (or Solid) in one
    /// click, every picked fill in one undo step. A hatch keeps its scale, angle and origin.
    pub(crate) fn hatch_menu(&mut self, ui: &mut egui::Ui) {
        let fills: Vec<FillId> = self
            .drawing
            .editor
            .selected_fills
            .iter()
            .copied()
            .filter(|id| self.drawing.editor.doc.fill(*id).is_some())
            .collect();
        if fills.is_empty() {
            return;
        }
        let current = match self.drawing.editor.doc.fill(fills[0]).map(|f| &f.kind) {
            Some(FillKind::Hatch(h)) if fills.len() == 1 => Some(h.pattern.clone()),
            Some(FillKind::Solid) if fills.len() == 1 => Some(String::new()),
            _ => None,
        };
        let mut picked: Option<Option<(String, bool)>> = None;
        ui.menu_button("Hatch", |ui| {
            ui.set_min_width(180.0);
            if ui
                .selectable_label(current.as_deref() == Some(""), "Solid")
                .clicked()
            {
                picked = Some(None);
            }
            let mut row = |ui: &mut egui::Ui, p: &drift_draft::Pattern, label: &str| {
                ui.horizontal(|ui| {
                    swatch(ui, Some(p), egui::vec2(34.0, 18.0));
                    let on = current
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(&p.name));
                    if ui.selectable_label(on, label).clicked() {
                        picked = Some(Some((p.name.clone(), p.model)));
                    }
                });
            };
            // The patterns picked lately, a click away.
            let recent: Vec<_> = super::pattern_browser::recent(ui)
                .iter()
                .filter_map(|n| self.hatch_patterns.get(n))
                .take(6)
                .collect();
            if !recent.is_empty() {
                ui.separator();
                for p in recent {
                    row(ui, p, &format!("{} ", super::pattern_browser::title(p)));
                }
            }
            ui.separator();
            // The whole library is the browser's: a list of a hundred has no place in a menu.
            if ui
                .button("Browse patterns…")
                .on_hover_text("The pattern library: sections, search, favorites")
                .clicked()
            {
                let at = ui
                    .ctx()
                    .pointer_latest_pos()
                    .unwrap_or_else(|| ui.max_rect().left_top());
                super::pattern_browser::open_floating(ui.ctx(), at);
                ui.close();
            }
        });
        if let Some(Some((name, _))) = &picked {
            super::pattern_browser::remember(ui, name);
        }
        if let Some(choice) = picked {
            self.set_fills_pattern(&fills, choice.as_ref());
            ui.close();
        }
    }

    /// The pattern browser opened from the canvas menu: what is picked in it goes to every
    /// picked fill, in one undo step.
    pub(crate) fn pattern_browser_floating(&mut self, ctx: &egui::Context) {
        let ed = &self.drawing.editor;
        let fills: Vec<FillId> = ed
            .selected_fills
            .iter()
            .copied()
            .filter(|id| ed.doc.fill(*id).is_some())
            .collect();
        let current = match fills
            .first()
            .and_then(|id| ed.doc.fill(*id))
            .map(|f| &f.kind)
        {
            Some(FillKind::Hatch(h)) if fills.len() == 1 => h.pattern.clone(),
            _ => String::new(),
        };
        self.hatch_patterns
            .update(self.drawing.editor.doc.custom_patterns());
        let picked = super::pattern_browser::floating(
            ctx,
            &current,
            &self.hatch_patterns,
            !fills.is_empty(),
        )
        .map(|p| (p.name.clone(), p.model));
        if let Some(choice) = picked {
            self.set_fills_pattern(&fills, Some(&choice));
        }
    }

    /// Give fills a hatch pattern (its name, and whether it is real size), or make them
    /// solid, in one undo step. A hatch keeps its scale, angle and origin.
    fn set_fills_pattern(&mut self, fills: &[FillId], choice: Option<&(String, bool)>) {
        let ed = &mut self.drawing.editor;
        ed.doc.begin();
        for &id in fills {
            let Some(mut f) = ed.doc.fill(id).cloned() else {
                continue;
            };
            f.kind = match (choice, f.kind) {
                (None, _) => FillKind::Solid,
                (Some((name, model)), FillKind::Hatch(mut h)) => {
                    h.pattern = name.clone();
                    h.model = *model;
                    FillKind::Hatch(h)
                }
                (Some((name, model)), FillKind::Solid | FillKind::Paper) => {
                    let mut h = Hatch::new(name.clone());
                    h.model = *model;
                    FillKind::Hatch(h)
                }
            };
            ed.doc.set_fill(id, f);
        }
        ed.commit("Edit fill");
    }
}
