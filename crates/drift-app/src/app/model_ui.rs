//! Drawing views from a 3D model (drift-releases#35, a prototype): File → Import of an OBJ or
//! STL file asks which views to draw, shows the sheet they make, and brings them in as curves
//! with a view of each, on that sheet if wanted, all in one undo step.

use std::collections::BTreeSet;

use drift_core::{Document, Sheet, SheetId, TitleBlock, ViewId, Viewport};
use drift_draft::page::Drawing;
use drift_io::model::{self, Angle, Ink, Mesh, Options, Side, Up, ViewSet};

use eframe::egui::Color32;

use crate::app::import_ui::{ImportAs, reading};
use crate::app::sheets_ui::ImportSummary;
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
    /// The page they make, and what it was made with.
    page: Option<(Options, bool, Page)>,
    /// How tall the dialog was drawn last.
    tall: f32,
}

/// What the preview shows: the views as they will be on the sheet, or (with no sheet) as they
/// lie in the drawing, with their names and where those go.
struct Page {
    drawing: Drawing,
    paper: bool,
    names: Vec<(DVec2, &'static str)>,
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

    #[cfg(test)]
    pub(crate) fn page_shown(&self) -> Option<&Drawing> {
        self.page.as_ref().map(|(.., page)| &page.drawing)
    }

    /// The model's name, without its extension.
    fn stem(&self) -> &str {
        self.name.rsplit_once('.').map_or(&self.name, |(s, _)| s)
    }
}

/// The units a model may be in: what the dialog calls them, and their millimetres.
const UNITS: [(&str, &str, f64); 5] = [
    ("mm", "millimetres", 1.0),
    ("cm", "centimetres", 10.0),
    ("m", "metres", METRE),
    ("in", "inches", 25.4),
    ("ft", "feet", 304.8),
];
const METRE: f64 = 1000.0;

/// Over this many curves, the mesh is more likely a sculpt than a part.
const MANY_CURVES: usize = 20_000;
/// Over this many, the preview shows the lines without making the page.
const TOO_MANY_TO_PREVIEW: usize = 5_000;

/// The unit a model is more likely in than the one chosen, by its longest side as that has it:
/// a part under 3 mm is likely in metres (as Blender writes them), and one over 100 m in
/// millimetres. `None` when the size is a likely one.
fn likelier_unit(longest_mm: f64, unit_mm: f64) -> Option<(&'static str, f64)> {
    let in_file = longest_mm / unit_mm;
    let to = if unit_mm < METRE && longest_mm > 0.0 && longest_mm < 3.0 {
        METRE
    } else if unit_mm > 1.0 && longest_mm > 100.0 * METRE {
        1.0
    } else {
        return None;
    };
    // (Only one that gives a likelier size.)
    let (_, name, mm) = UNITS.into_iter().find(|(.., mm)| *mm == to)?;
    (3.0..=100.0 * METRE)
        .contains(&(in_file * to))
        .then_some((name, mm))
}

/// Millimetres to three figures, for a size that may be tiny or vast (`0.12 mm`, `4.5 km`).
fn rough_length(mm: f64) -> String {
    let (v, unit) = if mm >= 1e6 {
        (mm / 1e6, "km")
    } else if mm >= 1e4 {
        (mm / 1e3, "m")
    } else {
        (mm, "mm")
    };
    let places = (2 - v.max(1e-9).log10().floor() as i32).clamp(0, 9) as usize;
    let text = format!("{v:.places$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    format!("{text} {unit}")
}

/// Draw `set` in `doc`, moved by `at`, with a view of each on sheet `on` (or none), inside the
/// caller's transaction. The views made, and their scale.
fn place(doc: &mut Document, set: &ViewSet, on: Option<SheetId>, at: DVec2) -> model::Placement {
    let empty = doc.iter().next().is_none();
    let all = set.bounds();
    let mut style = doc.draft_style();
    let area = on
        .and_then(|id| doc.sheet(id))
        .map(drift_draft::sheet::view_area);
    // (Room for the views' titles and dimensions.)
    let margin = DVec2::splat(set.size.max_element() * 0.32);
    let imperial = !doc.units().length.is_metric();
    let scale = match &area {
        Some(area) => drift_core::sheets::fit_scale(all.size() + margin, area.size(), imperial),
        None => style.scale,
    };
    if empty {
        // Notes and dimensions on the canvas at the size they will have on the sheet.
        style.scale = scale;
        doc.set_draft_style(style);
    }
    let added = model::add_to_document(doc, set, at, scale);
    for id in &added.views {
        if let Some(view) = doc.view(*id).cloned() {
            doc.set_view(*id, view.annotated_for(style.scale));
        }
    }
    if let (Some(id), Some(area)) = (on, area)
        && let Some(mut sheet) = doc.sheet(id).cloned()
    {
        // As they are laid out, so the views still line up on the paper.
        let middle = at + all.center();
        let port = |id: &ViewId| {
            let v = doc.view(*id)?;
            let mut port = Viewport::new(*id, area.center() + (v.center - middle) / scale);
            port.title = true;
            Some(port)
        };
        sheet.viewports.extend(added.views.iter().filter_map(port));
        doc.set_sheet(id, sheet);
    }
    added
}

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
                let mut options = Options::new(name);
                options.angle = self.new_drawing.projection;
                self.pending_model = Some(PendingModel {
                    name: name.to_owned(),
                    mesh,
                    options,
                    new_drawing: as_ == Some(ImportAs::NewDrawing),
                    sheet: true,
                    drawn: None,
                    page: None,
                    tall: 0.0,
                });
            }
            Err(e) => self.set_status(format!("Could not import {name}: {e}"), true, now),
        }
    }

    /// Make the page the preview shows, if what it was made with has changed: by drawing the
    /// views in a scratch drawing just as they will be in this one.
    fn update_model_page(&mut self, pending: &mut PendingModel, painter: &egui::Painter) {
        if pending
            .page
            .as_ref()
            .is_some_and(|(o, sheet, _)| (o, sheet) == (&pending.options, &pending.sheet))
        {
            return;
        }
        pending.page = None;
        let stem = pending.stem().to_owned();
        let set = match pending.views() {
            Ok(set) if !set.views.is_empty() && set.curve_count() <= TOO_MANY_TO_PREVIEW => {
                set.clone()
            }
            _ => return,
        };
        let page = reading(|| Ok(self.draw_model_page(pending, &set, stem, painter)));
        // (The page was set in the scratch drawing's font.)
        drift_draft::font::set_drawing_font(self.drawing.editor.drawing_font());
        if let Ok(page) = page {
            pending.page = Some((pending.options.clone(), pending.sheet, page));
        }
    }

    fn draw_model_page(
        &self,
        pending: &PendingModel,
        set: &ViewSet,
        stem: String,
        painter: &egui::Painter,
    ) -> Page {
        let mut doc = Document::new();
        let mut sheet = self.fresh_sheet("Sheet 1");
        let mut number = 1;
        if pending.new_drawing {
            self.new_drawing.apply(&mut doc);
            sheet.fields.number = crate::app::sheet_editor::next_sheet_number(None);
            sheet.fields.title = stem;
        } else {
            let own = &self.drawing.editor.doc;
            doc.set_units(own.units());
            doc.set_logo(own.logo().to_owned());
            doc.set_project(own.project().clone());
            doc.set_fonts(own.fonts().clone());
            number = own.sheets().count() + 1;
            sheet.name = format!("Sheet {number}");
            if !own.is_empty() {
                doc.set_draft_style(own.draft_style());
            }
        }
        if !pending.sheet {
            sheet = Sheet {
                title_block: TitleBlock::None,
                ..Sheet::new("")
            };
        }
        doc.begin();
        let id = doc.add_sheet(sheet);
        let added = place(&mut doc, set, Some(id), DVec2::ZERO);
        doc.commit("Views");
        let mut ed = Editor::new(doc);
        let mut sheet = ed.doc.sheet(id).cloned().unwrap_or_else(|| Sheet::new(""));
        let mut names = Vec::new();
        if !pending.sheet {
            for port in &mut sheet.viewports {
                port.title = false;
            }
            let middle = drift_draft::sheet::view_area(&sheet).center();
            names.extend(set.views.iter().map(|v| {
                let under = DVec2::new(v.bounds.center().x, v.bounds.min.y);
                let at = middle + (under - set.bounds().center()) / added.scale;
                (at, v.side.label())
            }));
        }
        let views = ed.doc.placed_views(&sheet);
        let drawing = crate::output::sheet_drawing(
            &mut ed,
            &self.hatch_patterns,
            painter,
            &sheet,
            &views,
            (number, number),
        );
        Page {
            drawing,
            paper: pending.sheet,
            names,
        }
    }

    pub(crate) fn model_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut pending) = self.pending_model.take() else {
            return;
        };
        self.update_model_page(&mut pending, &ctx.debug_painter());
        let units = if pending.new_drawing {
            self.new_drawing.units.units()
        } else {
            self.drawing.editor.doc.units()
        };
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let window = ctx.content_rect().size();
        let modal = egui::Modal::new(egui::Id::new("model_import"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((window.x - 64.0).clamp(280.0, 620.0));
                theme::dialog_title(ui, &format!("Drawing views from {}", pending.name), false);
                // The preview takes what a small window has left; past that, all but the title
                // and the buttons scrolls.
                let mut ready = false;
                let most = (window.y - 140.0).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(most)
                    // (Or it takes only the room the dialog had last frame, and the dialog grows
                    // to its height bit by bit.)
                    .min_scrolled_height(most)
                    .show(ui, |ui| {
                        ready = preview(ui, &mut pending, (window.y - 480.0).clamp(140.0, 380.0));
                        ui.add_space(8.0);
                        about(ui, &mut pending, units);
                        ui.add_space(6.0);
                        choices(ui, &mut pending);
                    });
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
        // It takes a few frames to find its height: drawn until it has, or its buttons would
        // move from under the first click.
        let tall = modal.response.rect.height();
        if (tall - pending.tall).abs() > 0.5 {
            pending.tall = tall;
            ctx.request_repaint();
        }
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        match choice {
            Some(true) => self.finish_model(pending, ctx.input(|i| i.time)),
            Some(false) => {}
            None => self.pending_model = Some(pending),
        }
    }

    /// Bring the views in, as the dialog says.
    pub(crate) fn finish_model(&mut self, mut pending: PendingModel, now: f64) {
        let name = pending.name.clone();
        let set = match pending.views().clone() {
            Ok(set) => set,
            Err(e) => {
                self.set_status(format!("Could not import {name}: {e}"), true, now);
                return;
            }
        };
        // Laid out the same way next time.
        self.new_drawing.projection = pending.options.angle;
        if pending.new_drawing {
            let file = format!("{}.{}", pending.stem(), drift_io::EXTENSION);
            let doc = self.new_document();
            self.open_drawing(doc, file, None, Metadata::default(), true);
        }
        self.abort_operation();
        let all = set.bounds();
        // Beside what is drawn already.
        let at = if self.drawing.editor.doc.iter().next().is_none() {
            DVec2::ZERO
        } else {
            let drawn = self.fit_bounds();
            DVec2::new(
                drawn.max.x - all.min.x + set.size.max_element() * 0.5,
                drawn.center().y - all.center().y,
            )
        };
        self.drawing.editor.doc.begin();
        let sheet = pending.sheet.then(|| self.push_sheet());
        let added = place(&mut self.drawing.editor.doc, &set, sheet, at);
        if !self.drawing.editor.commit_import("Import 3D model views") {
            // (Taken back, with a notice of its own.)
            return;
        }
        let far = std::mem::take(&mut self.drawing.editor.out.far_off);
        self.drawing.view.fit_target = Some(self.fit_bounds());
        let views = match added.views.len() {
            1 => "1 view".to_owned(),
            n => format!("{n} views"),
        };
        let mut summary = format!("Drew {views} of {}", pending.stem());
        if let Some(id) = sheet {
            let scale = drift_core::sheets::scale_label(added.scale, self.imperial());
            summary.push_str(&format!(" at {scale}"));
            self.show_sheet(Some(id));
            self.drawing.view.sheet_view = 0;
        }
        if !added.report.notes.is_empty() || !added.report.skipped.is_empty() || !far.is_empty() {
            let skipped = added.report.skipped.iter();
            self.drawing.import_report = Some(ImportSummary {
                title: name,
                summary: summary.clone(),
                skipped: skipped.map(|(kind, n)| format!("{n} × {kind}")).collect(),
                notes: added.report.notes.clone(),
                far,
            });
        }
        self.set_status(summary, false, now);
    }
}

/// How large the model is, a question if that looks wrong, and what else to know.
fn about(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units) {
    let Ok(set) = pending.views() else {
        return;
    };
    let (size, notes, count) = (set.size, set.notes.clone(), set.curve_count());
    let amber = theme::amber(ui.visuals().dark_mode);
    let [w, d, h] = size.to_array().map(|v| units.format_length(v));
    let unit = if units.length.is_metric() {
        format!(" {}", units.length.symbol())
    } else {
        String::new()
    };
    ui.label(format!("{w} wide × {d} deep × {h} high{unit}"));
    let longest = size.max_element();
    if let Some((unit, mm)) = likelier_unit(longest, pending.options.unit_mm) {
        ui.horizontal_wrapped(|ui| {
            let across = rough_length(longest);
            ui.colored_label(
                amber,
                format!("That is {across} across. Is the file in {unit}?"),
            );
            if ui.button(format!("Use {unit}")).clicked() {
                pending.options.unit_mm = mm;
            }
        });
    }
    for note in &notes {
        ui.colored_label(amber, note);
    }
    if count > MANY_CURVES {
        ui.colored_label(
            amber,
            "It has a great many edges: the drawing will be slow to work in",
        );
    }
}

fn choices(ui: &mut egui::Ui, pending: &mut PendingModel) {
    egui::Grid::new("model_options")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let options = &mut pending.options;
            ui.label("Views");
            ui.horizontal_wrapped(|ui| {
                for side in Side::ALL.into_iter().filter(|s| !s.is_section()) {
                    side_box(ui, &mut options.sides, side, side.label());
                }
            });
            ui.end_row();
            ui.label("Sections");
            ui.horizontal_wrapped(|ui| {
                side_box(ui, &mut options.sides, Side::SectionFront, "From the front");
                side_box(ui, &mut options.sides, Side::SectionSide, "From the right");
                side_box(ui, &mut options.sides, Side::SectionPlan, "From above");
                if options.sides.iter().any(|s| s.is_section()) {
                    let mut through = options.cut * 100.0;
                    ui.label("cut at");
                    let field = egui::DragValue::new(&mut through)
                        .range(0.0..=100.0)
                        .max_decimals(1)
                        .suffix(" %");
                    let field = theme::drag_sized(ui, 60.0, field)
                        .on_hover_text("How far through the model, from the near side");
                    if field.changed() {
                        options.cut = through / 100.0;
                    }
                }
            });
            ui.end_row();
            ui.label("File's unit");
            ui.horizontal_wrapped(|ui| {
                for (label, _, mm) in UNITS {
                    theme::radio_value(ui, &mut options.unit_mm, mm, label)
                        .on_hover_text("OBJ and STL files don't say what unit they are in");
                }
            });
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
    ui.horizontal_wrapped(|ui| {
        let (now, other, to) = match pending.options.angle {
            Angle::Third => ("Laid out in third angle.", Angle::First, "Use first angle"),
            Angle::First => ("Laid out in first angle.", Angle::Third, "Use third angle"),
        };
        ui.label(egui::RichText::new(now).weak());
        if ui
            .link(to)
            .on_hover_text("Kept for next time (also in Preferences › General)")
            .clicked()
        {
            pending.options.angle = other;
        }
    });
}

fn side_box(ui: &mut egui::Ui, sides: &mut BTreeSet<Side>, side: Side, label: &str) {
    let mut on = sides.contains(&side);
    if theme::checkbox(ui, &mut on, label).changed() {
        if on {
            sides.insert(side);
        } else {
            sides.remove(&side);
        }
    }
}

/// The views as they will be: on their sheet, or as they lie in the drawing. Whether there is
/// anything to bring in.
fn preview(ui: &mut egui::Ui, pending: &mut PendingModel, height: f32) -> bool {
    let size = egui::vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let ink = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    let painter = ui.painter_at(rect);
    let back = if ui.visuals().dark_mode {
        ui.visuals().extreme_bg_color
    } else {
        ui.visuals().faint_bg_color
    };
    painter.rect_filled(rect, 4.0, back);
    let say = |text: &str, color| {
        let font = egui::FontId::proportional(13.0);
        let middle = egui::Align2::CENTER_CENTER;
        painter.text(rect.center(), middle, text, font, color);
    };
    match pending.views() {
        Ok(set) if set.views.is_empty() => {
            say("Tick a view to draw", faint);
            return false;
        }
        Ok(_) => {}
        Err(e) => {
            say(e, ui.visuals().error_fg_color);
            return false;
        }
    }
    if let Some((.., page)) = &pending.page {
        page.paint(ui, &painter, rect);
    } else if let Ok(set) = pending.views() {
        sketch(&painter, rect, set, ink, faint);
    }
    true
}

impl Page {
    fn paint(&self, ui: &egui::Ui, painter: &egui::Painter, rect: egui::Rect) {
        let size = self.drawing.size;
        let room = rect.shrink(10.0);
        let px = (room.width() / size.x as f32).min(room.height() / size.y as f32);
        let at = |p: DVec2| {
            let d = p - size * 0.5;
            rect.center() + egui::vec2(d.x as f32, -d.y as f32) * px
        };
        if self.paper {
            let paper = egui::Rect::from_two_pos(at(DVec2::ZERO), at(size));
            let edge = ui.visuals().widgets.noninteractive.bg_stroke;
            painter.rect(paper, 0.0, Color32::WHITE, edge, egui::StrokeKind::Outside);
        }
        crate::output::paint_drawing(painter, &self.drawing, at, px);
        for (p, name) in &self.names {
            let font = egui::FontId::proportional(11.0);
            let below = at(*p) + egui::vec2(0.0, 4.0);
            let color = ui.visuals().weak_text_color();
            painter.text(below, egui::Align2::CENTER_TOP, name, font, color);
        }
    }
}

/// The views' lines alone, for a model with too many to make its page at each change.
fn sketch(painter: &egui::Painter, rect: egui::Rect, set: &ViewSet, ink: Color32, faint: Color32) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlikely_size_asks_after_the_likelier_unit() {
        let to = |longest: f64, unit: f64| likelier_unit(longest, unit).map(|(name, _)| name);
        // A 120 mm part from Blender, in metres.
        assert_eq!(to(0.12, 1.0), Some("metres"));
        assert_eq!(to(0.12 * 25.4, 25.4), None, "3 mm is a size a part has");
        // A 120 mm part read as metres.
        assert_eq!(to(120_000.0, 1000.0), Some("millimetres"));
        for (longest, unit) in [(120.0, 1.0), (3.0, 1.0), (60_000.0, 1000.0), (5e6, 1.0)] {
            assert_eq!(to(longest, unit), None, "{longest} {unit}");
        }
        // One that is unlikely either way isn't asked about.
        assert_eq!(to(1e-9, 1.0), None);
        assert_eq!(to(0.0, 1.0), None);
    }

    #[test]
    fn rough_lengths_read_as_people_say_them() {
        for (mm, text) in [
            (0.12, "0.12 mm"),
            (0.001234, "0.00123 mm"),
            (2.0, "2 mm"),
            (120_000.0, "120 m"),
            (100_000.4, "100 m"),
            (4_500_000.0, "4.5 km"),
        ] {
            assert_eq!(rough_length(mm), text);
        }
    }
}
