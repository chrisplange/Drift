//! Drawing views from a 3D model (drift-releases#35, a prototype): File → Import of an OBJ or
//! STL file asks which views to draw, shows the sheet they make, and brings them in as curves
//! with a view of each, on that sheet if wanted, all in one undo step. Beside the sheet is the
//! model in 3D; clicking a face in either makes it the front.

use std::collections::BTreeSet;

use drift_core::{Document, Sheet, SheetId, TitleBlock, ViewId, Viewport};
use drift_draft::page::Drawing;
use drift_io::model::{
    self, Angle, Faces, Ink, Mesh, Options, Seen, Side, Solid, Target, Turn, ViewSet,
};

use eframe::egui::Color32;

use crate::app::import_ui::{ImportAs, reading};
use crate::app::model_3d::{Model3d, Subject, pointed_at};
use crate::app::sheets_ui::ImportSummary;
use crate::icons::Glyph;
use crate::*;

/// A model waiting for its dialog.
pub(crate) struct PendingModel {
    pub name: String,
    mesh: Mesh,
    pub options: Options,
    /// Whether Blender wrote the file.
    blender: bool,
    pub new_drawing: bool,
    /// Put the views on a new sheet, at one scale.
    pub sheet: bool,
    /// The views as last drawn, and what with.
    drawn: Option<(Options, Result<ViewSet, String>)>,
    /// The page they make, and what it was made with (no page if they have too many lines to
    /// make it each time, or it couldn't be made).
    page: Option<(Options, bool, Option<Page>)>,
    faces: Faces,
    /// Which of them is seen where, and what that was made with: the options, and how much of
    /// the views is a pixel.
    seen: Option<(Options, f64, Seen)>,
    /// How the model was turned before each change to that, the latest last.
    turns: Vec<Turn>,
    /// And before each of those was undone, for redoing.
    undone: Vec<Turn>,
    /// The model in 3D.
    solid: Model3d,
    /// What the pointer was over in the sheet, for the model to light up too.
    over: Option<Target>,
    /// Where the preview was drawn last.
    #[cfg(test)]
    shown: Option<Shown>,
    /// How tall the dialog was drawn last.
    tall: f32,
}

/// What the preview shows: the views as they will be on the sheet, or (with no sheet) as they
/// lie in the drawing, with their names and where those go.
struct Page {
    drawing: Drawing,
    paper: bool,
    names: Vec<(DVec2, &'static str)>,
    /// Where the middle of the views is on it, and their scale (1 : `scale`).
    middle: DVec2,
    scale: f64,
}

/// Where the preview shows the views: their middle, and its place and pixels to a millimetre.
#[derive(Clone, Copy)]
struct Shown {
    middle: DVec2,
    at: egui::Pos2,
    px: f64,
}

impl Shown {
    fn place(&self, p: DVec2) -> egui::Pos2 {
        let d = (p - self.middle) * self.px;
        self.at + egui::vec2(d.x as f32, -d.y as f32)
    }

    fn found(&self, p: egui::Pos2) -> DVec2 {
        let d = p - self.at;
        self.middle + DVec2::new(f64::from(d.x), -f64::from(d.y)) / self.px
    }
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

    /// Turn the model another way, which can be undone.
    fn turn_to(&mut self, turn: Turn) {
        if turn != self.options.turn {
            self.turns.push(self.options.turn);
            self.undone.clear();
            self.options.turn = turn;
        }
    }

    fn undo_turn(&mut self) {
        if let Some(turn) = self.turns.pop() {
            self.undone.push(self.options.turn);
            self.options.turn = turn;
        }
    }

    fn redo_turn(&mut self) {
        if let Some(turn) = self.undone.pop() {
            self.turns.push(self.options.turn);
            self.options.turn = turn;
        }
    }

    /// The face seen at `p` in the views, and where it shows. `step` is a pixel's worth of them.
    fn pointed(&mut self, p: DVec2, step: f64) -> Option<(Target, Vec<drift_core::Bounds>)> {
        let made = self.seen.as_ref();
        if !made.is_some_and(|(o, s, _)| (o, s) == (&self.options, &step)) {
            let set = self.views().as_ref().ok()?.clone();
            let seen = reading(|| Ok(Seen::new(&self.mesh, &self.faces, &set, step)));
            self.seen = Some((self.options.clone(), step, seen.unwrap_or_default()));
        }
        let (.., seen) = self.seen.as_ref()?;
        let target = seen.at(p)?;
        Some((target, seen.shown(&target)))
    }

    /// Make a face the front.
    fn face(&mut self, target: &Target) {
        self.turn_to(target.faced(&self.faces, &self.options.turn));
    }

    /// Where a view is on the screen.
    #[cfg(test)]
    pub(crate) fn view_shown(&self, side: Side) -> Option<egui::Rect> {
        let (_, set) = self.drawn.as_ref()?;
        let view = set.as_ref().ok()?.views.iter().find(|v| v.side == side)?;
        let shown = self.shown?;
        let (min, max) = (view.bounds.min, view.bounds.max);
        Some(egui::Rect::from_two_pos(shown.place(min), shown.place(max)))
    }

    /// Where the model is shown in 3D.
    #[cfg(test)]
    pub(crate) fn solid_shown(&self) -> egui::Rect {
        self.solid.rect
    }

    #[cfg(test)]
    pub(crate) fn page_shown(&self) -> Option<&Drawing> {
        self.page.as_ref()?.2.as_ref().map(|page| &page.drawing)
    }

    /// The model's name, without its extension.
    fn stem(&self) -> &str {
        self.name.rsplit_once('.').map_or(&self.name, |(s, _)| s)
    }
}

/// The units a model may be in: what the dialog calls them, and their millimetres.
const UNITS: [(&str, &str, f64); 5] = [
    ("mm", "millimeters", 1.0),
    ("cm", "centimeters", 10.0),
    ("m", "meters", METRE),
    ("in", "inches", INCH),
    ("ft", "feet", 304.8),
];
const METRE: f64 = 1000.0;
const INCH: f64 = 25.4;

/// Over this many curves, the mesh is more likely a sculpt than a part.
const MANY_CURVES: usize = 20_000;
/// Over this many, the preview shows the lines without making the page.
const TOO_MANY_TO_PREVIEW: usize = 5_000;

/// A unit's name in the preferences.
pub(crate) fn unit_key(unit_mm: f64) -> Option<&'static str> {
    UNITS.iter().find(|(.., mm)| *mm == unit_mm).map(|u| u.0)
}

/// The unit [`unit_key`] named.
pub(crate) fn unit_of_key(key: &str) -> Option<f64> {
    UNITS.iter().find(|(name, ..)| *name == key).map(|u| u.2)
}

/// Whether a file is an OBJ that Blender wrote, which says so at its top. Blender's unit is the
/// meter unless the modeller took its numbers for something else.
fn from_blender(name: &str, bytes: &[u8]) -> bool {
    name.to_ascii_lowercase().ends_with(".obj") && bytes.starts_with(b"# Blender")
}

/// The unit the dialog starts with, for a model `longest` units of its file across: the one
/// `last` used if that gives a likely size, else meters for one from Blender that isn't too
/// big for that, else millimeters.
fn starting_unit(longest: f64, blender: bool, last: Option<f64>) -> f64 {
    // (Under 100 mm, a file from Blender is more likely still in meters.)
    let least = if blender { 100.0 } else { 3.0 };
    match last {
        Some(unit) if (least..=100.0 * METRE).contains(&(longest * unit)) => unit,
        _ if blender && longest <= 100.0 => METRE,
        _ => 1.0,
    }
}

/// The units a model is more likely in than the one chosen, the likeliest first, by its longest
/// side as that has it: a part under 3 mm is likely in meters (as Blender writes them) or
/// inches, and one over 100 m in millimeters. In an `imperial` drawing inches are likelier, and
/// asked after for parts of up to a foot of them. One from Blender that is over 10 m in meters
/// may be a part drawn in millimeters. Empty when the size is a likely one.
fn likelier_units(
    longest_mm: f64,
    unit_mm: f64,
    imperial: bool,
    blender: bool,
) -> Vec<(&'static str, f64)> {
    let in_file = longest_mm / unit_mm;
    let small = if imperial { 12.0 } else { 3.0 };
    let to: &[f64] = if unit_mm < INCH && longest_mm > 0.0 && longest_mm < small {
        if imperial {
            &[INCH, METRE]
        } else {
            &[METRE, INCH]
        }
    } else if (unit_mm > 1.0 && longest_mm > 100.0 * METRE)
        || (blender && unit_mm == METRE && longest_mm > 10.0 * METRE)
    {
        &[1.0]
    } else {
        &[]
    };
    // (Only those that give a likelier size.)
    to.iter()
        .filter(|mm| (3.0..=100.0 * METRE).contains(&(in_file * **mm)))
        .filter_map(|to| UNITS.into_iter().find(|(.., mm)| mm == to))
        .map(|(_, name, mm)| (name, mm))
        .collect()
}

/// A length to three figures, for a size that may be tiny or vast (`0.12 mm`, `120 m`, `4.7 in`).
fn rough_length(mm: f64, imperial: bool) -> String {
    let (v, unit) = match mm {
        _ if imperial && mm >= 24.0 * INCH => (mm / 304.8, "ft"),
        _ if imperial => (mm / INCH, "in"),
        _ if mm >= 1e6 => (mm / 1e6, "km"),
        _ if mm >= 1e4 => (mm / 1e3, "m"),
        _ => (mm, "mm"),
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

/// Whether there is nothing at all in a drawing, so its views can go at the origin and set its
/// scale.
fn is_bare(doc: &Document) -> bool {
    doc.is_empty()
        && doc.instances().next().is_none()
        && doc.texts().next().is_none()
        && doc.annotations().next().is_none()
        && doc.underlays().next().is_none()
        && doc.views().next().is_none()
        && doc.sheets().all(|(_, s)| s.annotations.is_empty())
}

/// Draw `set` in `doc`, moved by `at`, with a view of each on sheet `on` (or none), inside the
/// caller's transaction. In a `bare` drawing they set its scale. The views made, and theirs.
fn place(
    doc: &mut Document,
    set: &ViewSet,
    on: Option<SheetId>,
    at: DVec2,
    bare: bool,
) -> model::Placement {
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
    if bare {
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

/// What a 3D model says while they are off.
pub(crate) const OFF: &str = "Views from 3D models are experimental: turn them on in \
                              Preferences → Experimental";

/// The preference that turns them on.
pub(crate) const SWITCH: &str = "Draw views from 3D models";

/// Whether a palette query is one of the words for a 3D model.
pub(crate) fn is_searched_by(query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.len() >= 2
        && [
            "3d model", "model", "obj", "stl", "mesh", "views", "section",
        ]
        .iter()
        .any(|w| w.starts_with(&query))
}

impl DriftApp {
    /// Preferences → Experimental: drawing views from 3D models.
    pub(crate) fn model_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "3D models");
        let small = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(text).small().weak());
        };
        small(ui, "Still taking shape: it may change between versions.");
        theme::checkbox(ui, &mut self.model_views, SWITCH)
            .on_hover_text("File → Import and Open take OBJ and STL files, and dropped ones too");
        if !self.model_views {
            return;
        }
        small(
            ui,
            "Import an OBJ or STL file to draw its front, top and other views on a sheet.",
        );
        let angles = [
            (Angle::Third, "Third angle (ASME)"),
            (Angle::First, "First angle (ISO)"),
        ];
        theme::row(ui, "Layout", |ui| {
            if let Some(angle) = theme::segmented(ui, self.new_drawing.projection, &angles) {
                self.new_drawing.projection = angle;
            }
        });
        small(
            ui,
            "In third angle the top view goes above the front one, in first angle below.",
        );
    }

    /// Read a model file and ask which views to draw.
    pub(crate) fn begin_model(
        &mut self,
        name: &str,
        bytes: &[u8],
        as_: Option<ImportAs>,
        now: f64,
    ) {
        if !self.model_views {
            self.set_status(OFF.into(), true, now);
            return;
        }
        if as_ == Some(ImportAs::Underlay) {
            let why = "a 3D model can't be an underlay: use File → Import to draw views of it";
            self.set_status(format!("Could not import {name}: {why}"), true, now);
            return;
        }
        let read = || {
            let mesh = Mesh::read(name, bytes)?;
            let faces = Faces::new(&mesh);
            let solid = Solid::new(&mesh, &faces);
            Ok((mesh, faces, solid))
        };
        match reading(read) {
            Ok((mesh, faces, solid)) => {
                let mut options = Options::new(name);
                options.angle = self.new_drawing.projection;
                let blender = from_blender(name, bytes);
                let (lo, hi) = mesh.bounds();
                options.unit_mm = starting_unit((hi - lo).max_element(), blender, self.model_unit);
                self.pending_model = Some(PendingModel {
                    name: name.to_owned(),
                    mesh,
                    options,
                    blender,
                    new_drawing: as_ == Some(ImportAs::NewDrawing),
                    sheet: true,
                    drawn: None,
                    page: None,
                    faces,
                    seen: None,
                    turns: Vec::new(),
                    undone: Vec::new(),
                    solid: Model3d::new(solid),
                    over: None,
                    #[cfg(test)]
                    shown: None,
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
        let stem = pending.stem().to_owned();
        let set = pending
            .views()
            .as_ref()
            .ok()
            .filter(|set| !set.views.is_empty() && set.curve_count() <= TOO_MANY_TO_PREVIEW);
        let page = set.cloned().and_then(|set| {
            reading(|| Ok(self.draw_model_page(pending, &set, stem, painter))).ok()
        });
        // (The page was set in the scratch drawing's font.)
        drift_draft::font::set_drawing_font(self.drawing.editor.drawing_font());
        pending.page = Some((pending.options.clone(), pending.sheet, page));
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
            // (Of that drawing: this one's masters aren't there.)
            sheet = self.fresh_sheet_in(&doc, "Sheet 1");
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
            doc.set_draft_style(own.draft_style());
            // Its layers for models are used again, as they are now.
            for (_, layer) in own
                .layers()
                .filter(|(_, l)| model::LAYERS.contains(&&*l.name))
            {
                doc.add_layer(layer.clone());
            }
        }
        // The first sheet names the project, as in `push_sheet`.
        if !sheet.fields.title.is_empty() {
            let mut project = doc.project().clone();
            project.name = std::mem::take(&mut sheet.fields.title);
            doc.set_project(project);
        }
        let bare = pending.new_drawing || is_bare(&self.drawing.editor.doc);
        if !pending.sheet {
            sheet = Sheet {
                title_block: TitleBlock::None,
                ..Sheet::new("")
            };
        }
        doc.begin();
        let id = doc.add_sheet(sheet);
        let added = place(&mut doc, set, Some(id), DVec2::ZERO, bare);
        doc.commit("Views");
        let mut ed = Editor::new(doc);
        let mut sheet = ed.doc.sheet(id).cloned().unwrap_or_else(|| Sheet::new(""));
        let mut names = Vec::new();
        let middle = drift_draft::sheet::view_area(&sheet).center();
        if !pending.sheet {
            for port in &mut sheet.viewports {
                port.title = false;
            }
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
            middle,
            scale: added.scale,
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
        // The layers it will use that don't show.
        let off: Vec<String> = if pending.new_drawing {
            Vec::new()
        } else {
            let layers = self.drawing.editor.doc.layers().map(|(_, l)| l);
            layers
                .filter(|l| model::LAYERS.contains(&&*l.name) && !(l.visible && l.printable))
                .map(|l| l.name.clone())
                .collect()
        };
        let animate = self.animates();
        // (Asked before the dialog is drawn: a number field lets go of the keyboard at Enter.)
        let keyboard_free = ctx.memory(|m| m.focused().is_none());
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let window = ctx.content_rect().size();
        let modal = egui::Modal::new(egui::Id::new("model_import"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((window.x - 64.0).clamp(280.0, 860.0));
                theme::dialog_title(ui, &format!("Drawing views from {}", pending.name), false);
                // The preview takes what a small window has left; past that, all but the title
                // and the buttons scrolls.
                let mut ready = false;
                let most = (window.y - 140.0).max(80.0);
                // (A bar that stays: a small window may cut the options off between two rows,
                // where nothing else shows there are more.)
                ui.spacing_mut().scroll.floating = false;
                let output = egui::ScrollArea::vertical()
                    .max_height(most)
                    // (Or it takes only the room the dialog had last frame, and the dialog grows
                    // to its height bit by bit.)
                    .min_scrolled_height(most)
                    .show(ui, |ui| {
                        let tall = (window.y - 480.0).clamp(140.0, 380.0);
                        ready = previews(ui, &mut pending, tall, animate);
                        ui.add_space(6.0);
                        about(ui, &mut pending, units);
                        for name in &off {
                            let amber = theme::amber(ui.visuals().dark_mode);
                            ui.colored_label(
                                amber,
                                format!("The layer {name} is off or not printed"),
                            );
                        }
                        ui.add_space(6.0);
                        choices(ui, &mut pending, units);
                    });
                theme::fade_bottom(ui, &output, frame.fill);
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let go = theme::primary_button("Draw views", ui.visuals().dark_mode);
                    // (Enter draws them, unless it is for the control with the keyboard.)
                    let enter = keyboard_free && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.add_enabled(ready, go).clicked() || (ready && enter) {
                        choice = Some(true);
                    }
                });
            });
        // (Not while a number is being typed: that has an undo of its own.)
        if !ctx.text_edit_focused() {
            use egui::{Key, Modifiers};
            // (Redo first: undo's keys are also in it.)
            let redo = ctx.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y)
            });
            if redo {
                pending.redo_turn();
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                pending.undo_turn();
            }
        }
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
    pub(crate) fn finish_model(&mut self, pending: PendingModel, now: f64) {
        let name = pending.name.clone();
        if drift_platform::crash::catch(|| self.draw_model(pending, now)).is_err() {
            self.import_failed(&name, now);
        }
    }

    /// [`DriftApp::finish_model`], unguarded.
    fn draw_model(&mut self, mut pending: PendingModel, now: f64) {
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
        let bare = is_bare(&self.drawing.editor.doc);
        let at = if bare {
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
        let added = place(&mut self.drawing.editor.doc, &set, sheet, at, bare);
        self.model_unit = Some(pending.options.unit_mm);
        if !self.drawing.editor.commit_import("Import 3D model views") {
            // (Taken back, with a notice of its own.)
            return;
        }
        let far = std::mem::take(&mut self.drawing.editor.out.far_off);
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
        } else {
            self.show_sheet(None);
        }
        // (After the sheet is shown: leaving a view that was entered puts back what the model
        // showed before.)
        self.drawing.view.fit_target = Some(self.fit_bounds());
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
    let imperial = !units.length.is_metric();
    let longest = size.max_element();
    let likelier = likelier_units(longest, pending.options.unit_mm, imperial, pending.blender);
    if likelier.is_empty() {
        let [w, d, h] = size.to_array().map(|v| units.format_length(v));
        let unit = if imperial {
            String::new()
        } else {
            format!(" {}", units.length.symbol())
        };
        ui.label(format!("{w} × {d} × {h}{unit} (wide × deep × high)"));
    } else {
        let names: Vec<&str> = likelier.iter().map(|(name, _)| *name).collect();
        ui.colored_label(
            amber,
            format!(
                "That is {} across. Is the file in {}?",
                rough_length(longest, imperial),
                names.join(" or ")
            ),
        );
        ui.horizontal_wrapped(|ui| {
            for (name, mm) in &likelier {
                let size = rough_length(longest / pending.options.unit_mm * mm, imperial);
                let button = followed(ui.button(format!("Use {name} ({size})")));
                if button.clicked() {
                    pending.options.unit_mm = *mm;
                }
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

fn choices(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units) {
    let size = pending.views().as_ref().ok().map(|set| set.size);
    egui::Grid::new("model_options")
        .num_columns(2)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            ui.label("Make front");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for side in [Side::Top, Side::Right, Side::Left, Side::Bottom, Side::Back] {
                    let button = followed(ui.button(side.label()));
                    let name = format!("Make {} the front", side_name(side));
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
                    });
                    if button.on_hover_text(&name).clicked() {
                        pending.turn_to(pending.options.turn.from_side(side));
                    }
                }
            });
            ui.end_row();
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
            ui.vertical(|ui| {
                for (side, label) in [
                    (Side::SectionFront, "From the front"),
                    (Side::SectionSide, "From the right"),
                    (Side::SectionPlan, "From above"),
                ] {
                    ui.horizontal(|ui| {
                        side_box(ui, &mut options.sides, side, label);
                        if let Some(size) = size
                            && options.sides.contains(&side)
                        {
                            cut_field(ui, options, side, size, units);
                        }
                    });
                }
            });
            ui.end_row();
            ui.label("File's unit");
            let named = |name: &str| format!("{}{}", name[..1].to_uppercase(), &name[1..]);
            let now = UNITS.iter().find(|(.., mm)| *mm == options.unit_mm);
            let menu = egui::ComboBox::from_id_salt("model_unit")
                .icon(theme::combo_icon)
                .selected_text(now.map_or_else(String::new, |(_, name, _)| named(name)))
                .show_ui(ui, |ui| {
                    for (symbol, name, mm) in UNITS {
                        let label = format!("{} ({symbol})", named(name));
                        ui.selectable_value(&mut options.unit_mm, mm, label);
                    }
                });
            followed(menu.response)
                .on_hover_text("OBJ and STL files don't say what unit they are in");
            ui.end_row();
        });
    ui.add_space(4.0);
    followed(theme::checkbox(
        ui,
        &mut pending.options.hidden,
        "Hidden lines",
    ))
    .on_hover_text("Dashed, in all but the sections and the isometric view");
    let sheet = "Put the views on a new sheet";
    followed(theme::checkbox(ui, &mut pending.sheet, sheet));
    ui.horizontal_wrapped(|ui| {
        let (now, other, to) = match pending.options.angle {
            Angle::Third => ("Laid out in third angle.", Angle::First, "Use first angle"),
            Angle::First => ("Laid out in first angle.", Angle::Third, "Use third angle"),
        };
        ui.label(egui::RichText::new(now).weak());
        if followed(ui.link(to))
            .on_hover_text("Kept for next time (also in Preferences → Experimental)")
            .clicked()
        {
            pending.options.angle = other;
        }
    });
}

/// Where the section `side` cuts, as a length in the drawing's units: a level one by its height,
/// the others by how far in from the side they are seen from. `size` is the model's.
fn cut_field(
    ui: &mut egui::Ui,
    options: &mut Options,
    side: Side,
    size: drift_core::DVec3,
    units: drift_core::Units,
) {
    let depth = size.dot(side.camera().toward.abs());
    if depth <= 0.0 {
        return;
    }
    let level = side == Side::SectionPlan;
    let through = options.cut(side);
    let mut at = depth * if level { 1.0 - through } else { through };
    let (name, after, hover) = match side {
        Side::SectionPlan => (
            "Height of the section from above",
            "above the bottom",
            "How high it cuts, from the lowest point of the model",
        ),
        Side::SectionSide => (
            "Depth of the section from the right",
            "from the right side",
            "How far in it cuts, from the model's right side",
        ),
        _ => (
            "Depth of the section from the front",
            "from the front side",
            "How far in it cuts, from the model's front",
        ),
    };
    let value = egui::DragValue::new(&mut at)
        .range(0.0..=depth)
        .speed(depth / 300.0)
        .custom_formatter(move |mm, _| units.format_length(mm))
        .custom_parser(move |text| {
            let none = |_: &str| None;
            drift_core::expr::evaluate_input(text, drift_core::Kind::Length, units.length, &none)
                .ok()
                .map(|r| r.value)
                .filter(|mm| mm.is_finite())
        });
    ui.label("cut at");
    let field = followed(theme::drag_sized(ui, 80.0, value));
    // (Its value in millimetres would be read out otherwise, whatever the units.)
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, name);
        info.current_text_value = Some(units.format_length(at));
        info
    });
    if field.on_hover_text(hover).changed() {
        let through = at / depth;
        let through = if level { 1.0 - through } else { through };
        options.cuts.insert(side, through);
    }
    ui.label(egui::RichText::new(after).weak());
}

/// Scrolled to when the keyboard gets to it.
fn followed(response: egui::Response) -> egui::Response {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

fn side_box(ui: &mut egui::Ui, sides: &mut BTreeSet<Side>, side: Side, label: &str) {
    let mut on = sides.contains(&side);
    if followed(theme::checkbox(ui, &mut on, label)).changed() {
        if on {
            sides.insert(side);
        } else {
            sides.remove(&side);
        }
    }
}

/// What a side of the model is called in a sentence.
fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "the top",
        Side::Bottom => "the bottom",
        Side::Left => "the left side",
        Side::Right => "the right side",
        Side::Back => "the back",
        _ => "this side",
    }
}

/// The model in 3D and the views as they will be, side by side, and what turns it under them.
/// Whether there is anything to bring in.
fn previews(ui: &mut egui::Ui, pending: &mut PendingModel, height: f32, animate: bool) -> bool {
    let mut ready = false;
    let mut over = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let size = egui::vec2((ui.available_width() * 0.4).round(), height);
        // (Its size as it would be in the file's units; none if the views can't be drawn.)
        let unit = pending.options.unit_mm;
        let half = pending
            .views()
            .as_ref()
            .map_or(drift_core::DVec3::ZERO, |set| set.size * 0.5 / unit);
        let subject = Subject {
            mesh: &pending.mesh,
            faces: &pending.faces,
            turn: pending.options.turn,
            half,
            lit: pending.over,
            animate,
        };
        let pointed = pending.solid.show(ui, size, &subject);
        over = pointed.over;
        let on_sheet;
        (ready, on_sheet) = preview(ui, pending, height);
        if pending.over != on_sheet {
            pending.over = on_sheet;
            ui.ctx().request_repaint();
        }
        if let Some(target) = pointed.over
            && pointed.clicked
        {
            pending.face(&target);
            ui.ctx().request_repaint();
        }
        over = over.or(on_sheet);
    });
    let said = match over.map(|target| target.side) {
        Some(Some(Side::Front)) => "This is the front".to_owned(),
        Some(Some(side)) => format!("Click to make {} the front", side_name(side)),
        Some(None) => "Click to make this slanted face the front".to_owned(),
        None => "Click a face to make it the front".to_owned(),
    };
    ui.add_space(4.0);
    turning(ui, pending, &said, animate);
    ready
}

/// The views as they will be: on their sheet, or as they lie in the drawing. A face clicked in
/// one becomes the front. Whether there is anything to bring in, and what the pointer is over.
fn preview(ui: &mut egui::Ui, pending: &mut PendingModel, height: f32) -> (bool, Option<Target>) {
    let size = egui::vec2(ui.available_width(), height);
    // (The keyboard has the buttons for it: a stop here would do nothing.)
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::CLICK);
    let dark = ui.visuals().dark_mode;
    let ink = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    let painter = ui.painter_at(rect);
    let back = if dark {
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
    let (ready, clickable) = match pending.views() {
        Ok(set) if set.views.is_empty() => {
            say("Tick a view to draw", faint);
            (false, false)
        }
        Ok(set) => (true, set.views.iter().any(|v| !v.side.is_section())),
        Err(e) => {
            say(e, ui.visuals().error_fg_color);
            (false, false)
        }
    };
    let mut over = None;
    if ready {
        let middle = pending
            .views()
            .as_ref()
            .map_or(DVec2::ZERO, |set| set.bounds().center());
        let shown = if let Some((.., Some(page))) = &pending.page {
            page.paint(ui, &painter, rect, middle)
        } else if let Ok(set) = pending.views() {
            sketch(&painter, rect, set, ink, faint)
        } else {
            return (false, None);
        };
        #[cfg(test)]
        {
            pending.shown = Some(shown);
        }
        if let Some(p) = pointed_at(&response).filter(|_| clickable) {
            let step = 1.0 / (shown.px * f64::from(ui.ctx().pixels_per_point()));
            over = pending.pointed(shown.found(p), step);
        }
        if let Some((target, boxes)) = &over
            && target.side != Some(Side::Front)
        {
            // (On the paper it is on white, whatever the theme.)
            let paper = matches!(&pending.page, Some((.., Some(page))) if page.paper);
            let color = theme::accent(dark && !paper).gamma_multiply(0.35);
            painter.add(highlight(boxes, &shown, color));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                pending.face(target);
                ui.ctx().request_repaint();
            }
        }
    }
    // A new drawing comes up out of the paper as the model swings round to it.
    let shows = pending.solid.unveiled(ui.input(|i| i.time)) as f32;
    if shows < 1.0 {
        let paper = matches!(&pending.page, Some((.., Some(page))) if page.paper);
        let color = if paper { Color32::WHITE } else { back };
        let page = if paper {
            page_rect(pending, rect)
        } else {
            rect
        };
        painter.rect_filled(page, 0.0, color.gamma_multiply(1.0 - shows));
    }
    (ready, over.map(|(target, _)| target))
}

/// Under the preview: what a click there does, and the buttons that turn the front upright and
/// take turns back.
fn turning(ui: &mut egui::Ui, pending: &mut PendingModel, said: &str, animate: bool) {
    let usual = Turn::usual(&pending.name);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 26.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // (From the right, so the last of them comes first.)
            let turn = pending.options.turn;
            let reset = ui.add_enabled(
                turn != usual || pending.solid.is_moved(),
                egui::Button::new("Reset"),
            );
            if followed(reset)
                .on_hover_text("Turn it back to how the file has it")
                .clicked()
            {
                pending.turn_to(usual);
                pending.solid.go_home(ui.input(|i| i.time), animate);
                ui.ctx().request_repaint();
            }
            let keys = if cfg!(target_os = "macos") {
                "⌘Z"
            } else {
                "Ctrl+Z"
            };
            let undo = ui.add_enabled(!pending.turns.is_empty(), egui::Button::new("Undo"));
            undo.widget_info(|| {
                let on = !pending.turns.is_empty();
                egui::WidgetInfo::labeled(egui::WidgetType::Button, on, "Undo turn")
            });
            if followed(undo)
                .on_hover_text(format!("Take back the last turn ({keys})"))
                .clicked()
            {
                pending.undo_turn();
            }
            for (label, glyph, clockwise) in [
                ("Turn clockwise", Glyph::TurnCw, true),
                ("Turn counterclockwise", Glyph::TurnCcw, false),
            ] {
                let button = icons::button(ui, 26.0, false, label, |p, r, c| {
                    icons::glyph(p, r, glyph, c);
                });
                if followed(button)
                    .on_hover_text(format!("{label}, a quarter, seen from the front"))
                    .clicked()
                {
                    pending.turn_to(turn.rolled(clockwise));
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(said).weak()).truncate());
            });
        },
    );
}

/// The place a face shows, tinted.
fn highlight(boxes: &[drift_core::Bounds], shown: &Shown, color: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for b in boxes {
        let rect = egui::Rect::from_two_pos(shown.place(b.min), shown.place(b.max));
        mesh.add_colored_rect(rect, color);
    }
    egui::Shape::mesh(mesh)
}

/// Where the sheet's paper is in the preview.
fn page_rect(pending: &PendingModel, rect: egui::Rect) -> egui::Rect {
    match &pending.page {
        Some((.., Some(page))) => {
            let (px, size) = (page.px(rect), page.drawing.size);
            let size = egui::vec2(size.x as f32, size.y as f32) * px;
            egui::Rect::from_center_size(rect.center(), size)
        }
        _ => rect,
    }
}

impl Page {
    /// Pixels to a millimetre of it, shown in `rect`.
    fn px(&self, rect: egui::Rect) -> f32 {
        let (size, room) = (self.drawing.size, rect.shrink(10.0));
        (room.width() / size.x as f32).min(room.height() / size.y as f32)
    }

    /// Paint it, and say where that puts the views, whose middle is `middle`.
    fn paint(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: egui::Rect,
        middle: DVec2,
    ) -> Shown {
        let size = self.drawing.size;
        let px = self.px(rect);
        let at = |p: DVec2| {
            let d = p - size * 0.5;
            rect.center() + egui::vec2(d.x as f32, -d.y as f32) * px
        };
        if self.paper {
            let paper = egui::Rect::from_two_pos(at(DVec2::ZERO), at(size));
            let edge = ui.visuals().widgets.noninteractive.bg_stroke;
            painter.rect(paper, 0.0, Color32::WHITE, edge, egui::StrokeKind::Outside);
        }
        if self.paper {
            crate::output::paint_drawing(painter, &self.drawing, at, px);
        } else {
            // On the canvas: no white behind the views, and lines that show on it.
            let mut drawing = self.drawing.clone();
            drawing
                .items
                .retain(|i| !matches!(i.prim, drift_draft::page::Prim::Fill { mask: true, .. }));
            if ui.visuals().dark_mode {
                let [r, g, b, _] = ui.visuals().text_color().to_array();
                for i in &mut drawing.items {
                    if drift_core::sheets::luminance(i.pen.color) < 60 {
                        i.pen.color = drift_core::Rgb([r, g, b]);
                    }
                }
            }
            crate::output::paint_drawing(painter, &drawing, at, px);
        }
        for (p, name) in &self.names {
            let font = egui::FontId::proportional(11.0);
            let below = at(*p) + egui::vec2(0.0, 4.0);
            let color = ui.visuals().weak_text_color();
            painter.text(below, egui::Align2::CENTER_TOP, name, font, color);
        }
        Shown {
            middle,
            at: at(self.middle),
            px: f64::from(px) / self.scale,
        }
    }
}

/// The views' lines alone, for a model with too many to make its page at each change.
fn sketch(
    painter: &egui::Painter,
    rect: egui::Rect,
    set: &ViewSet,
    ink: Color32,
    faint: Color32,
) -> Shown {
    let all = set.bounds();
    let room = rect.shrink(14.0);
    let k = (f64::from(room.width()) / all.size().x.max(1e-9))
        .min(f64::from(room.height()) / all.size().y.max(1e-9));
    let shown = Shown {
        middle: all.center(),
        at: rect.center(),
        px: k,
    };
    let at = |p: DVec2| shown.place(p);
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
    shown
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
    fn an_unlikely_size_asks_after_the_likelier_units() {
        let to = |longest: f64, unit: f64, imperial: bool| -> Vec<&str> {
            likelier_units(longest, unit, imperial, false)
                .iter()
                .map(|(name, _)| *name)
                .collect()
        };
        // A 120 mm part from Blender, in meters; it might be 3 mm in inches.
        assert_eq!(to(0.12, 1.0, false), ["meters", "inches"]);
        assert_eq!(to(0.05, 1.0, false), ["meters"]);
        // Parts of 2 and 5 inches read as millimeters.
        assert_eq!(to(2.0, 1.0, false), ["meters", "inches"]);
        assert_eq!(to(2.0, 1.0, true), ["inches", "meters"]);
        assert_eq!(to(5.0, 1.0, true), ["inches", "meters"]);
        assert!(to(5.0, 1.0, false).is_empty(), "a size a part has");
        // A 120 mm part read as meters.
        assert_eq!(to(120_000.0, 1000.0, false), ["millimeters"]);
        for (longest, unit) in [
            (120.0, 1.0),
            (3.0, 1.0),
            (60_000.0, 1000.0),
            (5e6, 1.0),
            (1.0, 25.4),
            // Unlikely whichever it is in.
            (1e-9, 1.0),
            (0.0, 1.0),
        ] {
            assert!(to(longest, unit, false).is_empty(), "{longest} {unit}");
        }
    }

    #[test]
    fn a_model_from_blender_starts_in_meters_unless_it_is_too_big() {
        // (The longest side in the file's units, from Blender or not, the unit last used.)
        for (longest, blender, last, unit) in [
            // A house, and a chair.
            (8.6, true, None, METRE),
            (0.5, true, None, METRE),
            // A part drawn with millimeter numbers.
            (120.0, true, None, 1.0),
            // A file that doesn't say where it is from.
            (8.6, false, None, 1.0),
            // The unit last used, where the size it gives is a likely one.
            (8.6, false, Some(METRE), METRE),
            (8.6, true, Some(1.0), METRE),
            (120.0, true, Some(1.0), 1.0),
            (120.0, true, Some(METRE), 1.0),
            (30.0, true, Some(INCH), INCH),
        ] {
            assert_eq!(
                starting_unit(longest, blender, last),
                unit,
                "{longest} {blender} {last:?}"
            );
        }
        assert!(from_blender("house.OBJ", b"# Blender 5.3.1\n"));
        assert!(!from_blender("house.obj", b"v 0 0 0\n"));
        assert!(!from_blender("house.stl", b"# Blender"));
        // A small part drawn with millimeter numbers reads as large in meters: asked.
        let asked = likelier_units(20_000.0, METRE, false, true);
        assert_eq!(asked.first().map(|u| u.0), Some("millimeters"));
        assert!(likelier_units(8_600.0, METRE, false, true).is_empty());
        assert!(likelier_units(20_000.0, METRE, false, false).is_empty());
    }

    #[test]
    fn rough_lengths_read_as_people_say_them() {
        for (mm, text, inches) in [
            (0.12, "0.12 mm", "0.00472 in"),
            (2.0, "2 mm", "0.0787 in"),
            (50.8, "50.8 mm", "2 in"),
            (120_000.0, "120 m", "394 ft"),
            (4_500_000.0, "4.5 km", "14764 ft"),
        ] {
            assert_eq!(rough_length(mm, false), text);
            assert_eq!(rough_length(mm, true), inches);
        }
    }
}
