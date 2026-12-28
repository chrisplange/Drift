//! The context bar under the menu (the active tool and its options, or quick actions for the
//! selection, as in Affinity's context toolbar) and the canvas's right-click menu.

use crate::app::palette::{Command, ViewFlag};
use crate::app::view::ShowRelations;
use crate::icons::{self, Glyph};
use crate::*;
use drift_edit::tools::SlotMode;

use crate::theme::{bar_caption as caption, group_divider as divider};

/// How wide [`choice`] is.
fn choice_width<T>(ui: &egui::Ui, options: &[(T, &str)]) -> f32 {
    let font = egui::FontId::proportional(12.0);
    let labels: f32 = options
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font.clone(), egui::Color32::WHITE)
                .size()
                .x
                + 22.0
        })
        .sum();
    labels + 4.0
}

/// A segmented choice sized to its labels (for the bar, where the full width isn't ours).
pub(super) fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
    choice_tipped(ui, current, options, None)
}

/// [`choice`], with a tooltip on the whole control (for the key that switches it).
fn keyed_choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
    tip: &str,
) -> Option<T> {
    choice_tipped(ui, current, options, Some(tip))
}

fn choice_tipped<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: T,
    options: &[(T, &str)],
    tip: Option<&str>,
) -> Option<T> {
    let width = choice_width(ui, options);
    let mut out = None;
    ui.allocate_ui(egui::vec2(width, 24.0), |ui| {
        out = theme::segmented_tipped(ui, current, options, tip);
    });
    out
}

/// A colour change made from a swatch: to the selection's own colour, or its layer's
/// (`None` is "by layer" / automatic).
enum Edit {
    Own(Option<drift_core::Rgb>),
    Layer(Option<drift_core::Rgb>),
}

/// A colour swatch on the bar.
struct Swatch<'a> {
    name: &'a str,
    /// The colour in effect.
    shown: egui::Color32,
    /// Filled (a fill) or a ring (a stroke).
    solid: bool,
    /// The layer's name.
    layer: &'a str,
    /// The selection's own colour, if it can have one (`Some(None)` = follows its layer).
    own: Option<Option<drift_core::Rgb>>,
    layer_color: Option<drift_core::Rgb>,
    /// What the layer's colour is called when it isn't set.
    layer_auto: &'a str,
}

/// A captioned swatch that opens a colour editor: for the selection or for its layer.
fn swatch(ui: &mut egui::Ui, s: Swatch<'_>) -> Option<Edit> {
    caption(ui, s.name);
    let (r, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, s.name));
    let inner = r.shrink(2.0);
    if s.solid {
        ui.painter().rect_filled(inner, 5.0, s.shown);
    } else {
        ui.painter().rect_stroke(
            inner.shrink(1.5),
            4.0,
            egui::Stroke::new(3.0, s.shown),
            egui::StrokeKind::Middle,
        );
    }
    let edge = if response.hovered() {
        ui.visuals().strong_text_color()
    } else {
        theme::hairline(ui)
    };
    ui.painter().rect_stroke(
        inner,
        5.0,
        egui::Stroke::new(1.0, edge),
        egui::StrokeKind::Outside,
    );
    let response = response.on_hover_text(format!(
        "{} color: of the selection, or of its layer",
        s.name
    ));
    let mut out = None;
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(220.0);
            // Which colour is being edited: the selection's own, or its layer's.
            let key = ui.id().with(("swatch_layer", s.name));
            let mut on_layer =
                s.own.is_none() || ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
            if s.own.is_some() {
                let tabs = [(false, "Selection"), (true, "Layer")];
                if let Some(v) = theme::segmented(ui, on_layer, &tabs) {
                    on_layer = v;
                    ui.data_mut(|d| d.insert_temp(key, v));
                }
                ui.add_space(4.0);
            }
            let (value, auto_label) = if on_layer {
                ui.label(
                    egui::RichText::new(format!(
                        "Layer {}: everything on it follows unless it has its own color",
                        s.layer
                    ))
                    .small()
                    .weak(),
                );
                (s.layer_color, s.layer_auto)
            } else {
                (s.own.flatten(), "By layer")
            };
            let mut edited = None;
            let mut auto = value.is_none();
            if crate::theme::checkbox(ui, &mut auto, auto_label).changed() {
                edited = Some(if auto {
                    None
                } else {
                    Some(drift_core::Rgb([s.shown.r(), s.shown.g(), s.shown.b()]))
                });
            }
            if let Some(drift_core::Rgb([r, g, b])) = value {
                let mut c = egui::Color32::from_rgb(r, g, b);
                if egui::color_picker::color_picker_color32(
                    ui,
                    &mut c,
                    egui::color_picker::Alpha::Opaque,
                ) {
                    edited = Some(Some(drift_core::Rgb([c.r(), c.g(), c.b()])));
                }
            }
            if let Some(c) = edited {
                out = Some(if on_layer {
                    Edit::Layer(c)
                } else {
                    Edit::Own(c)
                });
            }
        });
    out
}

/// Dash lengths of a line type's sample (points; empty for a continuous line).
fn sample_dashes(t: drift_core::LineType) -> &'static [f32] {
    use drift_core::LineType as T;
    match t {
        T::Continuous => &[],
        T::Dashed => &[6.0, 3.0],
        T::Hidden => &[3.0, 2.0],
        T::Center => &[9.0, 2.0, 2.0, 2.0],
        T::Phantom => &[9.0, 2.0, 2.0, 2.0, 2.0, 2.0],
        // No stroke: faint dots, as the canvas shows it picked.
        T::None => &[1.0, 3.0],
    }
}

/// A line drawn across `rect`, as a sample of a weight (mm; 0 is the hairline) and type.
fn line_sample(ui: &egui::Ui, rect: egui::Rect, mm: f64, t: drift_core::LineType) {
    let width = ((mm as f32) * crate::annotations::PT_PER_MM).clamp(0.6, 7.0);
    let stroke = egui::Stroke::new(width, ui.visuals().text_color());
    let (a, b) = (rect.left_center(), rect.right_center());
    let dashes = sample_dashes(t);
    if dashes.is_empty() {
        ui.painter().line_segment([a, b], stroke);
        return;
    }
    let mut x = a.x;
    'row: loop {
        for pair in dashes.chunks(2) {
            if x >= b.x {
                break 'row;
            }
            let end = (x + pair[0]).min(b.x);
            ui.painter()
                .line_segment([egui::pos2(x, a.y), egui::pos2(end, a.y)], stroke);
            x = end + pair.get(1).copied().unwrap_or(2.0);
        }
    }
}

/// A menu of stroke settings on the bar: "By layer" (showing what the layer gives), then
/// each option with a sample of the line. Returns the pick.
#[allow(clippy::too_many_arguments)]
fn stroke_menu<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    current: Option<T>,
    from_layer: T,
    options: &[T],
    label: impl Fn(T) -> String,
    sample: impl Fn(&egui::Ui, egui::Rect, T),
    hover: &str,
) -> Option<Option<T>> {
    let mut picked = None;
    let shown = current.unwrap_or(from_layer);
    let closed = egui::ComboBox::from_id_salt(id)
        .icon(crate::theme::combo_icon)
        .width(width)
        // Every option at once: nothing to scroll for.
        .height(420.0)
        .selected_text("")
        .show_ui(ui, |ui| {
            ui.set_min_width(170.0);
            let mut row = |ui: &mut egui::Ui, value: Option<T>, text: String| {
                let r = ui.selectable_label(current == value, text);
                let room = egui::Rect::from_min_max(
                    egui::pos2(r.rect.right() - 62.0, r.rect.top()),
                    egui::pos2(r.rect.right() - 8.0, r.rect.bottom()),
                );
                sample(ui, room, value.unwrap_or(from_layer));
                if r.clicked() {
                    picked = Some(value);
                }
            };
            row(ui, None, "By layer".to_owned());
            ui.separator();
            for &option in options {
                row(ui, Some(option), label(option));
            }
        })
        .response;
    // The closed menu shows the line itself, dimmed while it comes from the layer.
    let room = closed.rect.shrink2(egui::vec2(8.0, 0.0));
    let room = egui::Rect::from_min_max(room.min, egui::pos2(room.right() - 14.0, room.bottom()));
    if current.is_none() {
        ui.scope(|ui| {
            ui.set_opacity(0.55);
            sample(ui, room, shown);
        });
    } else {
        sample(ui, room, shown);
    }
    closed.on_hover_text(format!(
        "{hover}: {}{}",
        label(shown),
        if current.is_none() { " (by layer)" } else { "" }
    ));
    picked
}

impl DriftApp {
    /// The selection's layer, stroke and fill, as in a drawing program's control bar: a
    /// layer menu and two colour swatches. Each swatch edits the colour of the selection
    /// itself or of its layer (which everything on the layer follows unless overridden).
    fn selection_look(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.drawing;
        let curves = d.pick_memo.curves(&d.editor);
        let mixed = !d.pick_memo.one_layer(&d.editor);
        let ed = &d.editor;
        let dark = ui.visuals().dark_mode;
        let fills: Vec<drift_core::FillId> = ed
            .selected_fills
            .iter()
            .copied()
            .filter(|id| ed.doc.fill(*id).is_some())
            .collect();
        let first = curves.first().and_then(|id| ed.doc.get(*id)).copied();
        let first_fill = fills.first().and_then(|id| ed.doc.fill(*id)).cloned();
        let Some(layer_id) = first
            .map(|e| e.layer)
            .or(first_fill.as_ref().map(|f| f.layer))
        else {
            return;
        };
        let Some(layer) = ed.doc.layer(layer_id).cloned() else {
            return;
        };
        let layers: Vec<(drift_core::LayerId, String)> = ed
            .doc
            .layers()
            .map(|(id, l)| (id, l.name.clone()))
            .collect();

        // Layer.
        caption(ui, "Layer");
        let mut target = None;
        egui::ComboBox::from_id_salt("bar_layer")
            .icon(crate::theme::combo_icon)
            .selected_text(if mixed {
                "(mixed)".to_owned()
            } else {
                layer.name.clone()
            })
            .width(92.0)
            .show_ui(ui, |ui| {
                for (id, name) in layers {
                    if ui
                        .selectable_label(!mixed && id == layer_id, name)
                        .clicked()
                    {
                        target = Some(id);
                    }
                }
            })
            .response
            .on_hover_text("The selection's layer: pick another to move it there");
        if let Some(id) = target {
            self.drawing.editor.move_selection_to_layer(id);
        }

        // Stroke: the curves' own colour, or their layer's.
        if let Some(entity) = first {
            let own = entity.appearance.color;
            let shown = crate::layers_ui::to_color32(own.or(layer.color), dark);
            let edit = swatch(
                ui,
                Swatch {
                    name: "Stroke",
                    shown,
                    solid: false,
                    layer: &layer.name,
                    own: Some(own),
                    layer_color: layer.color,
                    layer_auto: "Automatic (black or white)",
                },
            );
            match edit {
                Some(Edit::Own(c)) => self
                    .drawing
                    .editor
                    .update_selection_appearance(|a| a.color = c),
                Some(Edit::Layer(c)) => {
                    let mut l = layer.clone();
                    l.color = c;
                    self.drawing.editor.update_layer(layer_id, l);
                }
                None => {}
            }
            // Its weight and line type, beside it: the curves' own, or the layer's.
            let look = entity.appearance;
            caption(ui, "Weight");
            let weight = stroke_menu(
                ui,
                "bar_weight",
                58.0,
                look.weight,
                layer.weight,
                &drift_core::LineWeight::ISO,
                |w: drift_core::LineWeight| w.label(),
                |ui, rect, w| line_sample(ui, rect, w.mm(), drift_core::LineType::Continuous),
                "Stroke weight",
            );
            if let Some(w) = weight {
                self.drawing
                    .editor
                    .update_selection_appearance(|a| a.weight = w);
            }
            caption(ui, "Type");
            let kind = stroke_menu(
                ui,
                "bar_line_type",
                58.0,
                look.line_type,
                layer.line_type,
                &drift_core::LineType::ALL,
                |t: drift_core::LineType| theme::us(t.label()).to_owned(),
                |ui, rect, t| line_sample(ui, rect, 0.35, t),
                "Line type",
            );
            if let Some(t) = kind {
                self.drawing
                    .editor
                    .update_selection_appearance(|a| a.line_type = t);
            }
        }

        // Fill: the picked fills' own colour, or the layer's fill colour.
        let own = first_fill.as_ref().and_then(|f| f.color);
        let shown = crate::layers_ui::to_color32(own.or(layer.fill_colour()), dark);
        let edit = swatch(
            ui,
            Swatch {
                name: "Fill",
                shown,
                solid: true,
                layer: &layer.name,
                // Without a fill picked there is only the layer's colour to set.
                own: first_fill.as_ref().map(|_| own),
                layer_color: layer.fill_color,
                layer_auto: "Same as the layer's stroke",
            },
        );
        match edit {
            Some(Edit::Own(c)) => {
                for id in fills {
                    if let Some(mut f) = self.drawing.editor.doc.fill(id).cloned() {
                        f.color = c;
                        self.drawing.editor.update_fill(id, f);
                    }
                }
            }
            Some(Edit::Layer(c)) => {
                let mut l = layer.clone();
                l.fill_color = c;
                self.drawing.editor.update_layer(layer_id, l);
            }
            None => {}
        }
    }

    /// The options bar: the tool's icon and name, then its options (or, with the select tool,
    /// actions for the selection). Always there, so the canvas never jumps when the tool
    /// changes.
    pub(crate) fn context_bar(&mut self, ui: &mut egui::Ui) {
        let kind = self.tool.kind();
        let row = ui.max_rect();
        // The Selection filter, with every tool, at the bar's right end, a group of its own (on a
        // sheet the model isn't picked from). Its caption goes in a narrow window with
        // something picked, where the selection's controls need the room.
        let row = if self.drawing.view.sheet_preview {
            row
        } else {
            let picked = !self.drawing.editor.selection.is_empty()
                || !self.drawing.editor.selected_instances.is_empty()
                || !self.drawing.editor.selected_fills.is_empty();
            let compact = picked && row.width() < 1400.0;
            let filter = self.drawing.editor.prefs.pick_filter;
            let width = crate::app::pick_filter_ui::pick_filter_width(ui, filter, compact);
            let right = row.right() - 10.0;
            let area = egui::Rect::from_min_max(
                egui::pos2(right - width, row.top()),
                egui::pos2(right, row.bottom()),
            );
            let mut set = None;
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    set = crate::app::pick_filter_ui::pick_filter_control(ui, filter, compact);
                },
            );
            if let Some(f) = set {
                self.set_pick_filter(f);
            }
            // A hairline before it; the tool's options stop short of it.
            let hairline = |ui: &egui::Ui, left: f32| {
                let x = left - 9.0;
                theme::paint_bar_divider(
                    ui,
                    egui::Rect::from_center_size(
                        egui::pos2(x, row.center().y),
                        egui::vec2(1.0, 16.0),
                    ),
                );
                x
            };
            let mut right = hairline(ui, area.left());
            // With Select, left of the filter: whether a click takes a curve or its chain.
            if kind == ToolKind::Select {
                let small = picked && row.width() < 1100.0;
                let left = self.pick_chains_switch(ui, row, right - 8.0, small);
                right = hairline(ui, left);
            }
            egui::Rect::from_min_max(row.min, egui::pos2(right - 6.0, row.bottom()))
        };
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(row)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Whatever doesn't fit is cut off rather than drawn over the window's edge.
                ui.set_clip_rect(row.intersect(ui.clip_rect()));
                let accent = theme::accent(ui.visuals().dark_mode);
                let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                // (A detail being called out on a sheet is a tool to whoever is using it.)
                let calling_out =
                    self.drawing.view.sheet_preview && self.drawing.view.detail_draft.is_some();
                // (And so is one that draws on the paper.)
                let drawing = self
                    .paper_tool()
                    .filter(|_| self.drawing.view.sheet_preview);
                let lasso = kind == ToolKind::Select && self.drawing.editor.prefs.select_lasso;
                if calling_out {
                    icons::glyph(ui.painter(), r, icons::Glyph::DetailView, accent);
                } else if let Some(tool) = drawing {
                    match tool.icon() {
                        Some(kind) => icons::tool(ui.painter(), r, kind, accent),
                        None => icons::glyph(ui.painter(), r, tool.glyph(), accent),
                    }
                } else if lasso {
                    icons::glyph(ui.painter(), r, icons::Glyph::Lasso, accent);
                } else {
                    icons::tool(ui.painter(), r, kind, accent);
                }
                // Painted rather than a label, so the toolbar keeps the only "Select"
                // (etc.) button for assistive tech.
                let name = ui.painter().layout_no_wrap(
                    if calling_out {
                        "Detail view".to_owned()
                    } else if let Some(tool) = drawing {
                        tool.label().to_owned()
                    } else if lasso {
                        "Lasso".to_owned()
                    } else {
                        kind.label().to_owned()
                    },
                    egui::FontId::new(theme::size::BODY, theme::bold()),
                    ui.visuals().strong_text_color(),
                );
                let (r, _) = ui.allocate_exact_size(name.size(), egui::Sense::hover());
                ui.painter().galley(r.min, name, egui::Color32::WHITE);
                // A hairline before the options, when the tool or the selection has any.
                let line = theme::group_divider_slot(ui);
                let before = ui.min_rect().right();
                self.tool_options(ui, kind);
                if ui.min_rect().right() > before {
                    theme::paint_bar_divider(ui, line);
                }
            },
        );
    }

    /// The bar's Curve | Chain switch, ending at `right`: what a click with Select takes. Only
    /// a lit or unlit button when `small`. Returns its left edge.
    fn pick_chains_switch(
        &mut self,
        ui: &mut egui::Ui,
        row: egui::Rect,
        right: f32,
        small: bool,
    ) -> f32 {
        const OPTIONS: [(bool, &str); 2] = [(false, "Curve"), (true, "Chain")];
        let chains = self.drawing.editor.prefs.pick_chains;
        let width = if small {
            24.0
        } else {
            choice_width(ui, &OPTIONS)
        };
        let area = egui::Rect::from_min_max(
            egui::pos2(right - width, row.top()),
            egui::pos2(right, row.bottom()),
        );
        let tip = format!(
            "What a click takes: the curve under the pointer, or all the curves joined end to \
             end with it. Tab takes the other for one click{}",
            crate::commands::key_suffix("edit.pick_chains")
        );
        let mut set = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                if small {
                    let name = "Click picks whole chain";
                    let button = icons::button(ui, 24.0, chains, name, |p, r, c| {
                        icons::glyph(p, r, Glyph::Chain, c);
                    });
                    if button.on_hover_text(tip).clicked() {
                        set = Some(!chains);
                    }
                } else {
                    set = keyed_choice(ui, chains, &OPTIONS, &tip);
                }
            },
        );
        if let Some(on) = set {
            self.set_pick_chains(on, ui.input(|i| i.time));
        }
        area.left()
    }

    /// Options for the active tool.
    fn tool_options(&mut self, ui: &mut egui::Ui, kind: ToolKind) {
        let units = self.drawing.editor.doc.units();
        // What a drawing tool draws: geometry, or construction guides.
        if kind.draws_curves()
            && let Some(c) = keyed_choice(
                ui,
                self.drawing.editor.prefs.draw_construction,
                &[(false, "Geometry"), (true, "Construction")],
                "Draw geometry, or construction guides that don't print (Alt+C)",
            )
        {
            self.drawing.editor.prefs.draw_construction = c;
        }
        // (A hairline after it, when the tool has options of its own.)
        let lead = kind
            .draws_curves()
            .then(|| (theme::group_divider_slot(ui), ui.min_rect().right()));
        match kind {
            // On a sheet the model's selection isn't what is being worked on.
            ToolKind::Select if self.drawing.view.sheet_preview => {
                if self.drawing.view.detail_draft.is_some()
                    && let Some(shape) = keyed_choice(
                        ui,
                        self.drawing.view.detail_shape,
                        &[
                            (drift_core::DetailShape::Circle, "Circle"),
                            (drift_core::DetailShape::Rectangle, "Rectangle"),
                        ],
                        "The detail's shape (Shift+V again switches)",
                    )
                {
                    self.set_detail_shape(shape);
                }
                if self.paper_tool() == Some(crate::app::sheet_draw::PaperTool::Fill) {
                    self.fill_style_bar(ui);
                }
            }
            ToolKind::Select => self.selection_actions(ui),
            ToolKind::Circle | ToolKind::Ellipse | ToolKind::EllipseArc => {
                if let Some(k) = keyed_choice(
                    ui,
                    kind,
                    &[
                        (ToolKind::Circle, "Circle"),
                        (ToolKind::Ellipse, "Ellipse"),
                        (ToolKind::EllipseArc, "Partial ellipse"),
                    ],
                    "C again switches to the next",
                ) {
                    self.switch_tool(k);
                }
            }
            ToolKind::Arc | ToolKind::ThreePointArc | ToolKind::TangentArc => {
                if let Some(k) = keyed_choice(
                    ui,
                    kind,
                    &[
                        (ToolKind::ThreePointArc, "3-point"),
                        (ToolKind::TangentArc, "Tangent"),
                        (ToolKind::Arc, "Center"),
                    ],
                    "A again switches to the next",
                ) {
                    self.switch_tool(k);
                }
            }
            ToolKind::Polygon => {
                caption(ui, "Sides");
                let mut sides = if self.drawing.editor.prefs.polygon_sides == 0 {
                    6
                } else {
                    self.drawing.editor.prefs.polygon_sides
                };
                if ui
                    .add(egui::DragValue::new(&mut sides).range(3..=64).speed(0.1))
                    .changed()
                {
                    self.drawing.editor.prefs.polygon_sides = sides;
                }
                if let Some(c) = keyed_choice(
                    ui,
                    self.drawing.editor.prefs.polygon_circumscribed,
                    &[(false, "Inscribed"), (true, "Circumscribed")],
                    "X switches while drawing",
                ) {
                    self.drawing.editor.prefs.polygon_circumscribed = c;
                }
            }
            ToolKind::Slot => {
                if let Some(m) = keyed_choice(
                    ui,
                    self.drawing.editor.prefs.slot_mode,
                    &[
                        (SlotMode::Straight, "Straight"),
                        (SlotMode::Centre, "Center"),
                        (SlotMode::Arc, "Arc"),
                    ],
                    "U again switches to the next",
                ) {
                    self.drawing.editor.prefs.slot_mode = m;
                    self.tool_cancel();
                }
            }
            ToolKind::Fillet | ToolKind::Chamfer => {
                if let Some(k) = keyed_choice(
                    ui,
                    kind,
                    &[(ToolKind::Fillet, "Fillet"), (ToolKind::Chamfer, "Chamfer")],
                    "F again switches",
                ) {
                    self.switch_tool(k);
                }
            }
            ToolKind::Trim | ToolKind::Extend | ToolKind::Split => {
                if let Some(k) = keyed_choice(
                    ui,
                    kind,
                    &[
                        (ToolKind::Trim, "Trim"),
                        (ToolKind::Extend, "Extend"),
                        (ToolKind::Split, "Split"),
                    ],
                    "T trims, E extends; Split has no key",
                ) {
                    self.switch_tool(k);
                }
            }
            ToolKind::Text => {
                // A paper height (in the drawing's text-size unit), at the drawing scale.
                caption(ui, "Height");
                let style = self.drawing.editor.doc.draft_style();
                let set = self.drawing.editor.prefs.text_height;
                let mut paper = if set > 0.0 { set } else { style.text_height };
                let unit = units.text_size_unit();
                if crate::theme::text_size(ui, 72.0, &mut paper, unit, 0.1..=100.0, false)
                    .on_hover_text(
                        "Cap height of new text on paper; in the model it is this at the \
                         annotation scale",
                    )
                    .changed()
                {
                    self.drawing.editor.prefs.text_height = paper;
                }
                let model = self.drawing.editor.new_text_height();
                ui.label(
                    egui::RichText::new(format!(
                        "= {} at {}",
                        units.format_length(model),
                        drift_core::sheets::scale_label(style.scale, self.imperial())
                    ))
                    .weak(),
                );
                if set > 0.0
                    && ui
                        .small_button("Default")
                        .on_hover_text("Back to the drawing's drafting text height")
                        .clicked()
                {
                    self.drawing.editor.prefs.text_height = 0.0;
                }
            }
            ToolKind::Fill => self.fill_tool_bar(ui),
            ToolKind::Wall => self.wall_tool_bar(ui),
            ToolKind::Align => self.align_tool_bar(ui),
            ToolKind::Opening => self.opening_tool_bar(ui),
            ToolKind::Room => {
                let lines = &mut self.drawing.editor.room_lines;
                crate::theme::checkbox(ui, lines, "Drawn lines bound it")
                    .on_hover_text("Walls always do. For an open plan divided by lines.");
            }
            ToolKind::Pen => {
                crate::theme::checkbox(ui, &mut self.show_combs, "Curvature combs").on_hover_text(
                    "On picked curves: quills on the outside of the bend, as long as the \
                         curve is tight. They cross over where it bends the other way (ring). \
                         Where curves meet: G0 a corner, G1 one direction, G2 one curvature, \
                         G3 as one curve.",
                );
                if self.show_combs {
                    crate::theme::checkbox(ui, &mut self.comb_normalize, "Normalize")
                        .on_hover_text(
                            "Stop every quill at half the curves' usual length, so a sharp \
                             spot or a small fillet can't run off the screen",
                        );
                    ui.add(
                        egui::DragValue::new(&mut self.comb_gain)
                            .range(super::COMB_GAIN.0..=super::COMB_GAIN.1)
                            .speed(0.02)
                            .max_decimals(2)
                            .prefix("Comb scale ×"),
                    )
                    .on_hover_text(
                        "How tall the combs stand. They keep their size in the drawing, \
                         so they zoom with the curve.",
                    );
                }
            }
            ToolKind::Dimension | ToolKind::Ordinate | ToolKind::Note | ToolKind::Callout => {
                if kind == ToolKind::Dimension {
                    // How horizontal and vertical dimensions go on.
                    if let Some(m) = choice(
                        ui,
                        self.drawing.editor.prefs.dim_mode,
                        &drift_edit::editor::DimMode::ALL.map(|m| (m, m.label())),
                    ) {
                        self.drawing.editor.prefs.dim_mode = m;
                    }
                    // Along walls: which rows, from the walls out, the overall last.
                    if self.drawing.editor.prefs.dim_mode == drift_edit::editor::DimMode::Wall {
                        let rows = &mut self.drawing.editor.prefs.dim_wall_rows;
                        crate::theme::checkbox(ui, &mut rows.openings, "Openings")
                            .on_hover_text("A row through every jamb, corner to corner");
                        crate::theme::checkbox(ui, &mut rows.faces, "Wall faces").on_hover_text(
                            "A row through the walls' corners and the walls that meet them, \
                             past the openings",
                        );
                    }
                    ui.add_enabled(
                        matches!(
                            self.drawing.editor.prefs.dim_mode,
                            drift_edit::editor::DimMode::Chain | drift_edit::editor::DimMode::Wall
                        ),
                        crate::theme::Checkbox::new(
                            &mut self.drawing.editor.prefs.dim_overall,
                            "Overall",
                        ),
                    )
                    .on_hover_text(
                        "When a chain ends, or along a wall, add the overall dimension outside \
                         it (as a reference: the chain already holds it)",
                    );
                    divider(ui);
                }
                // Dimensioning goes better with the dimensions and relations in view.
                if matches!(kind, ToolKind::Dimension | ToolKind::Ordinate) {
                    crate::theme::checkbox(ui, &mut self.show_dimensions, "Show dimensions")
                        .on_hover_text("Alt+D");
                    ui.label("Relations").on_hover_text("Alt+R");
                    if let Some(m) = choice(
                        ui,
                        self.show_relations,
                        &ShowRelations::ALL.map(|m| (m, m.label())),
                    ) {
                        self.show_relations = m;
                    }
                }
            }
            // Tools without options: the bar names the tool, the status bar says what to do.
            _ => {}
        }
        // Tools that draw closed shapes can fill them as they go.
        if matches!(
            kind,
            ToolKind::Rectangle
                | ToolKind::Polygon
                | ToolKind::Circle
                | ToolKind::Ellipse
                | ToolKind::Slot
                | ToolKind::Pen
        ) {
            // (Its own hairline, unless the one after Geometry | Construction is right there.)
            if lead.is_none_or(|(_, before)| ui.min_rect().right() > before) {
                divider(ui);
            }
            self.new_shape_fill_bar(ui);
        }
        if let Some((line, before)) = lead
            && ui.min_rect().right() > before
        {
            theme::paint_bar_divider(ui, line);
        }
    }

    /// Set whether a click takes the whole chain of the curve under the pointer, or the curve
    /// alone. What is picked stays; what Tab had lit for the next click doesn't.
    pub(crate) fn set_pick_chains(&mut self, on: bool, now: f64) {
        let ed = &mut self.drawing.editor;
        if ed.prefs.pick_chains == on {
            return;
        }
        ed.prefs.pick_chains = on;
        ed.chain_preview = None;
        ed.forget_chain_hover();
        let text = if on {
            "Clicks pick the whole chain · Tab: one curve"
        } else {
            "Clicks pick one curve · Tab: its chain"
        };
        self.set_status(text.to_owned(), false, now);
    }

    /// Set what the select tool picks; what is picked now keeps only what the filter allows.
    pub(crate) fn set_pick_filter(&mut self, filter: drift_edit::editor::PickFilter) {
        let ed = &mut self.drawing.editor;
        ed.prefs.pick_filter = filter;
        let doc = &ed.doc;
        ed.selection.retain(|id| filter.allows(doc, *id));
        if !filter.fills() {
            ed.selected_fills.clear();
        }
        if !filter.blocks() {
            ed.selected_instances.clear();
        }
        if !filter.areas() {
            ed.selected_region = None;
        }
        if !filter.midpoints() {
            ed.selected_midpoints.clear();
        }
        if !filter.texts() {
            ed.selected_texts.clear();
        }
        if !filter.annotations() {
            ed.selected_annotation = None;
            ed.annotation_picks.clear();
            self.drawing.selected_leader = None;
            // A picked relation stays with the geometry filters.
            if !filter.geometry()
                || self
                    .drawing
                    .selected_constraint
                    .and_then(|id| self.drawing.editor.doc.constraint(id))
                    .is_some_and(|c| c.is_dimension())
            {
                self.drawing.selected_constraint = None;
            }
        } else if !filter.geometry() {
            // Annotations only: a picked relation goes, a picked dimension stays.
            if self
                .drawing
                .selected_constraint
                .and_then(|id| self.drawing.editor.doc.constraint(id))
                .is_some_and(|c| !c.is_dimension())
            {
                self.drawing.selected_constraint = None;
            }
        }
    }

    /// Quick actions for the selection (the select tool's options).
    fn selection_actions(&mut self, ui: &mut egui::Ui) {
        let ed = &self.drawing.editor;
        let n = ed.selection.len() + ed.selected_instances.len();
        if n == 0 && !ed.selected_fills.is_empty() {
            let fills = ed.selected_fills.len();
            caption(
                ui,
                &if fills == 1 {
                    "1 fill selected".to_owned()
                } else {
                    format!("{fills} fills selected")
                },
            );
            divider(ui);
            self.selection_look(ui);
            return;
        }
        if n == 0
            && let Some(id) = self
                .drawing
                .picked_view
                .filter(|id| ed.doc.view(*id).is_some())
        {
            self.view_actions(ui, id);
            return;
        }
        if n == 0 {
            return;
        }
        let grouped = ed.selection.iter().any(|id| ed.doc.group_of(*id).is_some());
        let curves = !ed.selection.is_empty();
        // Construction shows as on when everything picked is construction.
        let construction = ed.selection.iter().all(|id| {
            ed.doc
                .get(*id)
                .is_none_or(|e| e.kind.is_point() || e.style == drift_core::LineKind::Construction)
        });
        // (Text and annotations picked with the geometry count too.)
        let all = n + ed.selected_texts.len() + self.picked_annotations().len();
        caption(ui, &format!("{all} selected"));
        divider(ui);
        self.selection_look(ui);
        divider(ui);
        // Construction is a property of the curves; the things to do with them are in a menu
        // (and on the right-click menu and their keys), so the bar stays about what is picked.
        if curves
            && theme::toggle_chip(ui, construction, "Construction")
                .on_hover_text(
                    "Construction geometry: guides, off sheets unless a view shows them (Alt+C)",
                )
                .clicked()
        {
            self.drawing.editor.toggle_construction();
        }
        ui.menu_button(egui::RichText::new("Actions").size(12.5), |ui| {
            ui.set_min_width(190.0);
            self.command_items(
                ui,
                &[
                    Some(Command::Duplicate),
                    Some(Command::Move),
                    Some(Command::Rotate),
                ],
            );
            if curves {
                self.command_items(
                    ui,
                    &[
                        Some(Command::Scale),
                        Some(Command::Tool(ToolKind::Mirror)),
                        None,
                    ],
                );
            }
            if curves && self.drawing.editor.selection.len() >= 2 {
                self.command_item(ui, Command::Group);
            }
            if grouped {
                self.command_item(ui, Command::Ungroup);
            }
            if curves {
                self.command_item(ui, Command::MakeBlock);
            }
            if self.drawing.editor.convertible_group().is_some() {
                self.command_item(ui, Command::BlockFromGroup);
            }
        })
        .response
        .on_hover_text("Duplicate, move, rotate, scale, mirror, group, make a block");
        divider(ui);
        if icons::button(ui, 24.0, false, "Delete", |p, r, c| {
            icons::glyph(p, r, Glyph::Delete, c)
        })
        .on_hover_text("Delete the selection (Del)")
        .clicked()
        {
            self.drawing.editor.delete_selection();
        }
    }

    /// Duplicate the selection in place and grab the copy (Shift+D). Esc then removes the
    /// copy again and picks the originals, rather than leave it stacked on them (#264).
    ///
    /// Nothing is copied where the copy couldn't then be moved: with something picked on a
    /// locked layer, or with no pointer on the canvas yet (off the canvas, the move starts
    /// from where the pointer last was there). If the move still doesn't start, the copy is
    /// taken back, and not kept on Redo either: Redo would bring back a stacked copy the
    /// user never saw.
    pub(crate) fn duplicate_and_grab(&mut self) {
        if let Some(layer) = self.drawing.editor.picked_locked_layer() {
            self.drawing.editor.out.notice = Some(format!(
                "On locked layer {}: unlock the layer to duplicate",
                layer.name
            ));
            return;
        }
        let Some(pointer) = self.drawing.view.pointer.or(self.drawing.view.last_pointer) else {
            self.drawing
                .editor
                .out
                .inform("Duplicate: point at the canvas and press Shift+D");
            return;
        };
        self.ensure_select_tool();
        let originals = self.drawing.editor.picked();
        if self.drawing.editor.duplicate_selection() == 0 {
            return;
        }
        self.tool_modal_key_at(ToolKey::G, Some(pointer));
        if self.tool.is_busy() {
            self.tool.grab_from_copy(originals);
            return;
        }
        let ed = &mut self.drawing.editor;
        if ed.history.undo_label() == Some("Duplicate") && ed.undo() {
            ed.history.forget_redo();
            ed.pick(&originals);
            ed.out.notice = Some("Can't duplicate this: the copy couldn't be moved".into());
        }
    }

    /// The canvas's right-click menu (with the select tool): actions for the selection, or
    /// for the view when nothing is picked.
    pub(crate) fn canvas_menu(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.set_min_width(210.0);
        let n = self.drawing.editor.selection.len() + self.drawing.editor.selected_instances.len();
        // A picked view: its actions first.
        if commands::When::PickedView.holds(self) {
            let name = self
                .drawing
                .picked_view
                .and_then(|v| self.drawing.editor.doc.view(v))
                .map(|v| v.name.clone())
                .unwrap_or_default();
            ui.label(egui::RichText::new(name).small().weak());
            // (The one list of a view's actions, less what needs it on a sheet.)
            if let Some(view) = self.drawing.picked_view {
                let actions = crate::app::sheets_ui::ViewActions {
                    place: self.place_target(view),
                    templates: self.template_choices(&[view]),
                    duplicate: true,
                    delete: Some(!self.drawing.editor.doc.sheets_showing(view).is_empty()),
                    ..Default::default()
                };
                if let Some(a) = crate::app::sheets_ui::view_actions(ui, &actions) {
                    self.run_view_action(view, None, a);
                }
            }
            ui.separator();
        }
        // Picked dimensions and notes: where they show.
        let refs = self.picked_annotations();
        if n == 0 && !refs.is_empty() {
            let doc = &self.drawing.editor.doc;
            let all = |f: fn(drift_core::Shown) -> bool| refs.iter().all(|r| f(doc.shown(*r)));
            let (canvas, sheets) = (all(|s| s.canvas), all(|s| s.sheets));
            let what = if refs.len() == 1 {
                "1 picked".to_owned()
            } else {
                format!("{} picked", refs.len())
            };
            ui.label(egui::RichText::new(what).small().weak());
            let canvas_label = if canvas {
                "Hide on canvas"
            } else {
                "Show on canvas"
            };
            if ui.button(canvas_label).clicked() {
                self.set_annotations_shown(&refs, Some(!canvas), None, now);
                ui.close();
            }
            let sheets_label = if sheets {
                "Leave off sheets"
            } else {
                "Show on sheets"
            };
            if ui
                .button(sheets_label)
                .on_hover_text("Sheets, PDF, SVG, DXF and print")
                .clicked()
            {
                self.set_annotations_shown(&refs, None, Some(!sheets), now);
                ui.close();
            }
            self.hide_picked_menu(ui);
            // Labels dragged off their lines (#780).
            if self.label_spot_items(ui, &refs) {
                ui.close();
            }
            // A section or elevation mark: a view of what it looks at.
            if let [drift_core::AnnotationRef::Annotation(id)] = refs[..]
                && self.drawing.editor.doc.annotation(id).is_some_and(|a| {
                    matches!(
                        a,
                        drift_core::Annotation::Section { .. }
                            | drift_core::Annotation::Elevation { .. }
                    )
                })
            {
                ui.separator();
                if ui
                    .button("Make view")
                    .on_hover_text(
                        "A model view of what the mark looks at, linked to the mark: its flag \
                         reads the view's number and sheet once it is placed",
                    )
                    .clicked()
                {
                    self.make_view_from_mark(id);
                    ui.close();
                }
            }
            if !self.picked_dimensions().is_empty() {
                ui.separator();
                self.command_items(
                    ui,
                    &[Some(Command::SelectDimensionChain), Some(Command::ChainEq)],
                );
                self.other_angle_item(ui);
            }
            let (align, space) = self.can_align_dimensions();
            if align || space {
                ui.separator();
                self.command_items(
                    ui,
                    &[
                        Some(Command::AlignDimensions),
                        Some(Command::SpaceDimensions),
                        None,
                    ],
                );
            }
            self.command_items(ui, &[Some(Command::Toggle(ViewFlag::Hidden)), None]);
        }
        // A fill picked alone: its hatch in one step.
        if n == 0 && !self.drawing.editor.selected_fills.is_empty() {
            self.hatch_menu(ui);
            ui.separator();
        }
        if n == 0 {
            // (Texts or fills alone.)
            if refs.is_empty() {
                self.hide_picked_menu(ui);
            }
            if commands::When::Distributable.holds(self) {
                ui.menu_button("Distribute", |ui| self.distribute_items(ui));
                ui.separator();
            }
            // (A line picked by its middle has a direction to take.)
            if commands::When::CoordinateBase.holds(self) {
                self.command_item(ui, Command::CoordinateBase);
                ui.separator();
            }
            if self.clipboard.is_some() {
                self.command_item(ui, Command::Paste);
            }
            self.command_items(
                ui,
                &[
                    Some(Command::SelectAll),
                    Some(Command::ZoomToFit),
                    None,
                    Some(Command::Toggle(ViewFlag::Grid)),
                    Some(Command::Toggle(ViewFlag::Snap)),
                    Some(Command::ObjectSnaps),
                    Some(Command::Toggle(ViewFlag::SmartGuides)),
                    None,
                    Some(Command::Palette),
                ],
            );
            return;
        }
        ui.label(egui::RichText::new(format!("{n} selected")).small().weak());
        if self.command_item(ui, Command::Cut) {
            return;
        }
        self.command_item(ui, Command::Copy);
        if self.clipboard.is_some() && self.command_item(ui, Command::Paste) {
            return;
        }
        self.command_item(ui, Command::ZoomToSelection);
        self.hide_picked_menu(ui);
        self.command_items(
            ui,
            &[
                Some(Command::Duplicate),
                Some(Command::Move),
                Some(Command::Rotate),
            ],
        );
        let curves = !self.drawing.editor.selection.is_empty();
        if curves {
            self.command_items(
                ui,
                &[Some(Command::Scale), Some(Command::Tool(ToolKind::Mirror))],
            );
        }
        // A filled shape: its fill on its own, as a double-click inside picks it (#223).
        if commands::When::FilledShape.holds(self) {
            self.command_item(ui, Command::EditFill);
        }
        if !self.drawing.editor.selected_fills.is_empty() {
            self.hatch_menu(ui);
        }
        if self.drawing.editor.can_arrange() {
            self.arrange_menu(ui);
        }
        let (on_relations, on_dims) = self.drawing.editor.selection_constraints();
        if !on_relations.is_empty() {
            self.command_item(ui, Command::ClearRelations);
        }
        if !on_dims.is_empty() {
            self.command_item(ui, Command::ClearDimensions);
        }
        // Which way X goes in moves.
        if commands::When::CoordinateBase.holds(self) {
            self.command_item(ui, Command::CoordinateBase);
        }
        // Spaced evenly, with no relation.
        if commands::When::Distributable.holds(self) {
            ui.menu_button("Distribute", |ui| self.distribute_items(ui));
        }
        if commands::When::EvenJoint.holds(self) {
            self.command_item(ui, Command::EvenCurvature);
        }
        // Relations and dimensions that fit the selection.
        let relations = self.relations_offered();
        let dimensions = self.drawing.editor.dimension_options();
        if !relations.is_empty() || !dimensions.is_empty() {
            ui.separator();
        }
        if !relations.is_empty() {
            let tips = self.relation_tips();
            ui.menu_button(self.relations_heading(&relations), |ui| {
                for label in &relations {
                    let mut response = ui.button(*label);
                    if let Some(tip) = self.relation_tip(&tips, label) {
                        response = response.on_hover_text(tip);
                    }
                    if response.clicked() {
                        self.apply_relation(label, ui.input(|i| i.modifiers.alt), now);
                        ui.close();
                    }
                }
            });
        }
        if !dimensions.is_empty() {
            ui.menu_button("Add dimension", |ui| {
                for option in &dimensions {
                    if ui.button(option.label).clicked() {
                        if let Some(id) = self.apply_constraint_option(option, true, now) {
                            self.open_dimension_edit(id);
                        }
                        ui.close();
                    }
                }
            });
        }
        if curves {
            ui.separator();
            let grouped = self
                .drawing
                .editor
                .selection
                .iter()
                .any(|id| self.drawing.editor.doc.group_of(*id).is_some());
            if self.drawing.editor.selection.len() >= 2 {
                self.command_item(ui, Command::Group);
            }
            if grouped {
                self.command_item(ui, Command::Ungroup);
            }
            let cut = (self.drawing.editor.selection.len() == 1)
                .then(|| self.drawing.editor.selection.iter().next().copied())
                .flatten()
                .and_then(|id| {
                    if self.drawing.editor.fillet_at(id).is_some() {
                        Some((id, "Remove fillet"))
                    } else if self.drawing.editor.chamfer_at(id).is_some() {
                        Some((id, "Remove chamfer"))
                    } else {
                        None
                    }
                });
            if let Some((id, label)) = cut
                && ui.button(label).clicked()
            {
                ui.close();
                if let Err(e) = self.drawing.editor.remove_corner_cut(id) {
                    self.set_status(format!("{label}: {e}"), true, now);
                }
            }
            self.command_item(ui, Command::Construction);
            if self.can_ask_why()
                && ui
                    .button("Why won't this move?")
                    .on_hover_text("Show the relations and dimensions holding it")
                    .clicked()
            {
                self.why_picked();
                ui.close();
            }
            if ui
                .add(egui::Button::new("Select chain").shortcut_text("Tab"))
                .clicked()
            {
                self.drawing.editor.select_chain();
                ui.close();
            }
            if ui
                .add(
                    egui::Button::new("Relations…").shortcut_text(
                        crate::commands::spec(crate::commands::Command::RelationsPie)
                            .map(|s| s.key_text(cfg!(target_os = "macos")))
                            .unwrap_or_default(),
                    ),
                )
                .clicked()
            {
                ui.close();
                self.open_pie(ui.ctx());
            }
            let layers: Vec<(drift_core::LayerId, String)> = self
                .drawing
                .editor
                .doc
                .layers()
                .map(|(id, l)| (id, l.name.clone()))
                .collect();
            ui.menu_button("Move to layer", |ui| {
                for (id, name) in layers {
                    if ui.button(name).clicked() {
                        self.drawing.editor.move_selection_to_layer(id);
                        ui.close();
                    }
                }
            });
            self.command_item(ui, Command::MakePickedLayerCurrent);
            self.command_item(ui, Command::MakeBlock);
            if self.drawing.editor.convertible_group().is_some() {
                self.command_item(ui, Command::BlockFromGroup);
            }
        }
        if !self.drawing.editor.selected_instances.is_empty() {
            self.command_items(ui, &[Some(Command::Explode), Some(Command::ExplodeToGroup)]);
            if self.drawing.editor.picked_parametric_block().is_some() {
                self.command_items(ui, &[Some(Command::ChangeType), Some(Command::EditTypes)]);
            }
            self.command_items(ui, &[Some(Command::SaveBlock), Some(Command::ReplaceBlock)]);
        }
        ui.separator();
        // Delete in red (its label and keys from the registry).
        if let Some(spec) = crate::commands::spec(Command::Delete) {
            let red = ui.visuals().error_fg_color;
            let keys = spec.key_text(cfg!(target_os = "macos"));
            if ui
                .add(
                    egui::Button::new(egui::RichText::new(spec.menu).color(red))
                        .shortcut_text(keys),
                )
                .on_hover_text(spec.description)
                .clicked()
            {
                ui.close();
                let ctx = ui.ctx().clone();
                self.run_command(&ctx, Command::Delete);
            }
        }
    }
}
