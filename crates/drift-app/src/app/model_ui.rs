//! Drawing views from a 3D model (drift-releases#35, a prototype): File → Import of an OBJ or
//! STL file asks which views to draw, shows them, and brings them in as curves with a view of
//! each, on a new sheet if wanted, all in one undo step.

use drift_core::Viewport;
use drift_io::model::{self, Angle, Ink, Mesh, Options, Side, Up, ViewSet};

use crate::app::import_ui::{ImportAs, reading};
use crate::*;

/// A model waiting for its dialog.
pub(crate) struct PendingModel {
    pub name: String,
    mesh: Mesh,
    pub options: Options,
    pub new_drawing: bool,
    /// Put the views on a new sheet, at one scale.
    pub sheet: bool,
    /// The views as last drawn, and what with.
    drawn: Option<(Options, Result<ViewSet, String>)>,
}

impl PendingModel {
    /// The views as the options have them, drawn again only when those change.
    pub fn views(&mut self) -> &Result<ViewSet, String> {
        let views = match self.drawn.take() {
            Some((options, views)) if options == self.options => views,
            _ => reading(|| model::views(&self.mesh, &self.options)),
        };
        &self.drawn.insert((self.options.clone(), views)).1
    }
}

/// The units a model may be in, with their millimetres.
const UNITS: [(&str, f64); 5] = [
    ("mm", 1.0),
    ("cm", 10.0),
    ("m", 1000.0),
    ("in", 25.4),
    ("ft", 304.8),
];

/// Over this many curves, the mesh is more likely a sculpt than a part.
const MANY_CURVES: usize = 20_000;

impl DriftApp {
    /// Read a model file and ask which views to draw.
    pub(crate) fn begin_model(
        &mut self,
        name: &str,
        bytes: &[u8],
        as_: Option<ImportAs>,
        now: f64,
    ) {
        match reading(|| Mesh::read(name, bytes)) {
            Ok(mesh) => {
                self.pending_model = Some(PendingModel {
                    name: name.to_owned(),
                    mesh,
                    options: Options::new(name),
                    new_drawing: as_ == Some(ImportAs::NewDrawing),
                    sheet: true,
                    drawn: None,
                });
            }
            Err(e) => self.set_status(format!("Could not import {name}: {e}"), true, now),
        }
    }

    pub(crate) fn model_dialog(&mut self, ctx: &egui::Context) {
        let units = self.drawing.editor.doc.units();
        let Some(pending) = &mut self.pending_model else {
            return;
        };
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let modal = egui::Modal::new(egui::Id::new("model_import"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(620.0);
                theme::dialog_title(ui, &format!("Drawing views from {}", pending.name), false);
                let ready = preview(ui, pending);
                ui.add_space(6.0);
                if let Ok(set) = pending.views() {
                    let size = set.size.to_array().map(|v| units.format_length(v));
                    let count = set.curve_count();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} wide × {} deep × {} high, {count} curves",
                            size[0], size[1], size[2]
                        ))
                        .weak(),
                    );
                    let amber = theme::amber(ui.visuals().dark_mode);
                    for note in &set.notes {
                        ui.colored_label(amber, note);
                    }
                    if count > MANY_CURVES {
                        ui.colored_label(
                            amber,
                            "That is a lot of curves: the drawing will be slow to work in",
                        );
                    }
                }
                ui.add_space(6.0);
                egui::Grid::new("model_options")
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        let options = &mut pending.options;
                        ui.label("Views");
                        ui.horizontal_wrapped(|ui| {
                            for side in Side::ALL.into_iter().filter(|s| !s.is_section()) {
                                side_box(ui, options, side, side.label());
                            }
                        });
                        ui.end_row();
                        ui.label("Sections");
                        ui.horizontal(|ui| {
                            side_box(ui, options, Side::SectionFront, "From the front");
                            side_box(ui, options, Side::SectionSide, "From the right");
                            side_box(ui, options, Side::SectionPlan, "From above");
                            let mut through = options.cut * 100.0;
                            ui.add_enabled_ui(options.sides.iter().any(|s| s.is_section()), |ui| {
                                ui.label("cut at");
                                let field = egui::DragValue::new(&mut through)
                                    .range(0.0..=100.0)
                                    .max_decimals(1)
                                    .suffix(" %");
                                theme::drag_sized(ui, 60.0, field)
                                    .on_hover_text("How far through the model, from the near side");
                            });
                            options.cut = through / 100.0;
                        });
                        ui.end_row();
                        ui.label("Projection");
                        ui.horizontal(|ui| {
                            let third = "Third angle (ASME)";
                            theme::radio_value(ui, &mut options.angle, Angle::Third, third);
                            let first = "First angle (ISO)";
                            theme::radio_value(ui, &mut options.angle, Angle::First, first);
                        });
                        ui.end_row();
                        ui.label("The file's unit");
                        ui.horizontal(|ui| {
                            for (label, mm) in UNITS {
                                theme::radio_value(ui, &mut options.unit_mm, mm, label);
                            }
                        })
                        .response
                        .on_hover_text("OBJ and STL files don't say what unit they are in");
                        ui.end_row();
                        ui.label("Up in the file");
                        ui.horizontal(|ui| {
                            theme::radio_value(ui, &mut options.up, Up::Z, "Z");
                            theme::radio_value(ui, &mut options.up, Up::Y, "Y");
                        });
                        ui.end_row();
                    });
                ui.add_space(4.0);
                theme::checkbox(ui, &mut pending.options.hidden, "Hidden lines")
                    .on_hover_text("Dashed, in all but the sections and the isometric view");
                theme::checkbox(ui, &mut pending.sheet, "Put the views on a new sheet");
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let go = theme::primary_button("Draw views", ui.visuals().dark_mode);
                    if ui.add_enabled(ready, go).clicked() {
                        choice = Some(true);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if choice.is_some()
            && let Some(pending) = self.pending_model.take()
            && choice == Some(true)
        {
            self.finish_model(pending, ctx.input(|i| i.time));
        }
    }

    /// Bring the views in, as the dialog says.
    pub(crate) fn finish_model(&mut self, mut pending: PendingModel, now: f64) {
        let set = match pending.views().clone() {
            Ok(set) => set,
            Err(e) => {
                let e = format!("Could not import {}: {e}", pending.name);
                self.set_status(e, true, now);
                return;
            }
        };
        if pending.new_drawing {
            let stem = pending.name.rsplit_once('.').map_or("", |(s, _)| s);
            let name = format!("{stem}.{}", drift_io::EXTENSION);
            let doc = self.new_document();
            self.open_drawing(doc, name, None, Metadata::default(), true);
        }
        self.abort_operation();
        let imperial = self.imperial();
        let all = set.bounds();
        // Beside what is drawn already.
        let empty = self.drawing.editor.doc.iter().next().is_none();
        let at = if empty {
            DVec2::ZERO
        } else {
            let drawn = self.fit_bounds();
            DVec2::new(
                drawn.max.x - all.min.x + set.size.max_element() * 0.5,
                drawn.center().y - all.center().y,
            )
        };
        self.drawing.editor.doc.begin();
        // The sheet first: its paper sets the scale.
        let sheet = pending.sheet.then(|| self.push_sheet());
        let area = sheet
            .and_then(|id| self.drawing.editor.doc.sheet(id))
            .map(drift_draft::sheet::view_area);
        let mut style = self.drawing.editor.doc.draft_style();
        let margin = DVec2::splat(set.size.max_element() * 0.32);
        let scale = match &area {
            Some(area) => drift_core::sheets::fit_scale(all.size() + margin, area.size(), imperial),
            None => style.scale,
        };
        if empty {
            // Notes and dimensions on the canvas at the size they will have on the sheet.
            style.scale = scale;
            self.drawing.editor.doc.set_draft_style(style);
        }
        let added = model::add_to_document(&mut self.drawing.editor.doc, &set, at, scale);
        for id in &added.views {
            if let Some(view) = self.drawing.editor.doc.view(*id).cloned() {
                self.drawing
                    .editor
                    .doc
                    .set_view(*id, view.annotated_for(style.scale));
            }
        }
        if let (Some(id), Some(area)) = (sheet, area)
            && let Some(mut sheet) = self.drawing.editor.doc.sheet(id).cloned()
        {
            // As they are laid out, so the views still line up on the paper.
            let middle = at + all.center();
            for view in &added.views {
                if let Some(v) = self.drawing.editor.doc.view(*view) {
                    let mut port =
                        Viewport::new(*view, area.center() + (v.center - middle) / scale);
                    port.title = true;
                    sheet.viewports.push(port);
                }
            }
            self.drawing.editor.doc.set_sheet(id, sheet);
        }
        self.drawing.editor.commit_import("Import 3D model views");
        self.report_import(&pending.name, &added.report, now);
        if let Some(id) = sheet {
            self.drawing.view.active_sheet = Some(id);
            self.drawing.view.sheet_view = 0;
        }
    }
}

fn side_box(ui: &mut egui::Ui, options: &mut Options, side: Side, label: &str) {
    let mut on = options.sides.contains(&side);
    if theme::checkbox(ui, &mut on, label).changed() {
        if on {
            options.sides.insert(side);
        } else {
            options.sides.remove(&side);
        }
    }
}

/// The views as they will be drawn. Whether there is anything to bring in.
fn preview(ui: &mut egui::Ui, pending: &mut PendingModel) -> bool {
    let size = egui::vec2(ui.available_width(), 300.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let ink = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let say = |text: &str, color| {
        let font = egui::FontId::proportional(13.0);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            color,
        );
    };
    let set = match pending.views() {
        Ok(set) if set.views.is_empty() => {
            say("Tick a view to draw", faint);
            return false;
        }
        Ok(set) => set,
        Err(e) => {
            say(e, ui.visuals().error_fg_color);
            return false;
        }
    };
    let all = set.bounds();
    let room = rect.shrink(14.0);
    let k = (f64::from(room.width()) / all.size().x.max(1e-9))
        .min(f64::from(room.height()) / all.size().y.max(1e-9));
    let at = |p: DVec2| {
        let d = (p - all.center()) * k;
        rect.center() + egui::vec2(d.x as f32, -d.y as f32)
    };
    for (shape, kind) in set.views.iter().flat_map(|v| &v.shapes) {
        let points: Vec<egui::Pos2> = match *shape {
            Shape::Line { a, b } => vec![at(a), at(b)],
            Shape::Circle { center, radius } => {
                let u = DVec2::new(radius, 0.0);
                round(center, u, radius, 0.0, std::f64::consts::TAU)
                    .map(at)
                    .collect()
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => round(center, DVec2::new(radius, 0.0), radius, start, sweep)
                .map(at)
                .collect(),
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => round(center, major, minor, start, sweep).map(at).collect(),
            Shape::Point(_) | Shape::Bezier { .. } => continue,
        };
        match kind {
            Ink::Hidden => {
                let stroke = egui::Stroke::new(0.8, faint);
                painter.extend(egui::Shape::dashed_line(&points, stroke, 3.0, 2.0));
            }
            Ink::Visible => {
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, ink)));
            }
            Ink::Cut => {
                painter.add(egui::Shape::line(points, egui::Stroke::new(2.0, ink)));
            }
        }
    }
    true
}

/// Points along an ellipse.
fn round(
    center: DVec2,
    major: DVec2,
    minor: f64,
    start: f64,
    sweep: f64,
) -> impl Iterator<Item = DVec2> {
    let across = major.normalize_or_zero().perp() * minor;
    let steps = (sweep / 0.1).ceil().max(2.0) as u32;
    (0..=steps).map(move |i| {
        let t = start + sweep * f64::from(i) / f64::from(steps);
        center + major * t.cos() + across * t.sin()
    })
}
