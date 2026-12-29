//! Importing DWG, DXF, SVG, PDF and Illustrator drawings: one dialog for how it comes in
//! (as curves to edit or as an underlay to trace, which page or artboard, the scale it was
//! drawn at — found from its dimensions where it can be — whether its pictures come too,
//! and whether edges that only bound a fill print), then the import and its report.
//!
//! An Illustrator file is read through the PDF copy of its artwork that Illustrator saves in
//! it, one page an artboard, or from Illustrator's own data where it has none
//! ([`drift_io::pdf_import`]); one in the PostScript form
//! (Illustrator 8 and earlier, and what other programs export) is read as it is
//! ([`drift_io::ai`]).

use drift_io::dxf::DxfImport;
use drift_io::vector::{Artwork, ImportOptions, ScaleGuess};

use crate::*;

pub(crate) enum ImportSource {
    Svg(String),
    Pdf(Vec<u8>),
    /// An Illustrator file in its PostScript form (Illustrator 8 and earlier, and what other
    /// programs export as `.ai`).
    Ai(Vec<u8>),
    /// A DXF drawing's text.
    Dxf(String),
    /// A DWG drawing's bytes.
    Dwg(Vec<u8>),
}

/// What File → Import takes: CAD drawings, and artwork from Illustrator and the like.
pub(crate) const IMPORT_FILE: FileType = FileType {
    name: "DWG, DXF, SVG, PDF or Illustrator",
    extensions: &["dwg", "dxf", "svg", "pdf", "ai"],
};

/// What File → Open takes: sketches, and every drawing Import takes (each opens as a new
/// drawing, through the import dialog).
pub(crate) const OPEN_FILE: FileType = FileType {
    name: "Drift sketch, DWG, DXF, SVG, PDF or Illustrator",
    extensions: &[drift_io::EXTENSION, "dwg", "dxf", "svg", "pdf", "ai"],
};

/// [`IMPORT_FILE`], with 3D models to draw views of if `models` are on.
pub(crate) fn import_file(models: bool) -> FileType {
    if !models {
        return IMPORT_FILE;
    }
    FileType {
        name: "DWG, DXF, SVG, PDF, Illustrator or 3D model",
        extensions: &["dwg", "dxf", "svg", "pdf", "ai", "obj", "stl"],
    }
}

/// [`OPEN_FILE`], with 3D models to draw views of if `models` are on.
pub(crate) fn open_file(models: bool) -> FileType {
    if !models {
        return OPEN_FILE;
    }
    FileType {
        name: "Drift sketch, DWG, DXF, SVG, PDF, Illustrator or 3D model",
        extensions: &[
            drift_io::EXTENSION,
            "dwg",
            "dxf",
            "svg",
            "pdf",
            "ai",
            "obj",
            "stl",
        ],
    }
}

/// Scales this close (as a fraction) are the same scale.
const SAME_SCALE: f64 = 1e-9;

/// Where a drawing being imported goes: the import dialog's choice, which can be made
/// before the file is picked (the Underlays section's Import…, the drop dialog).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportAs {
    /// A new drawing of its own, made from it.
    NewDrawing,
    /// Editable geometry in this drawing.
    Geometry,
    /// An underlay in this drawing, to trace.
    Underlay,
}

/// What to do with a file dropped on the window.
#[derive(Clone, Copy)]
enum Dropped {
    /// Open the sketch.
    Open,
    Import(ImportAs),
    /// Place it as a block, or a block it holds.
    Block,
    /// The same, as a block that follows the file (a linked file).
    Linked,
}

/// A file waiting for the import dialog.
pub(crate) struct PendingImport {
    pub name: String,
    pub source: ImportSource,
    pub pages: u32,
    pub page: u32,
    /// Where it goes: a new drawing, or this one as curves or as an underlay.
    pub mode: ImportAs,
    /// The scale it was drawn at, 1 : n.
    pub scale: f64,
    pub construction_edges: bool,
    /// Pick two points of known distance on it once it's in, to set its scale.
    pub calibrate: bool,
    /// Bring the pictures of a PDF or SVG in (as an underlay beneath it).
    pub images: bool,
    /// An Illustrator file: its pages are artboards.
    pub illustrator: bool,
    /// The scale has been chosen (so a scale found from the dimensions doesn't replace it).
    pub scale_chosen: bool,
    /// The drawing's unit (mm), for CAD files that don't say theirs.
    unit_mm: f64,
    /// The page read so far, and which page it is.
    art: Option<(u32, Result<Artwork, String>)>,
    /// The scale its dimensions show, and the page that is of.
    guess: Option<(u32, Option<ScaleGuess>)>,
    /// A DXF or DWG drawing as read, at full size.
    cad: Option<Result<DxfImport, String>>,
}

impl PendingImport {
    fn stem(&self) -> &str {
        self.name
            .rsplit_once('.')
            .map_or(self.name.as_str(), |(s, _)| s)
    }

    /// As an underlay rather than curves.
    pub fn underlay(&self) -> bool {
        self.mode == ImportAs::Underlay
    }

    /// A DXF or DWG drawing, rather than artwork.
    pub fn is_cad(&self) -> bool {
        matches!(self.source, ImportSource::Dxf(_) | ImportSource::Dwg(_))
    }

    /// The artwork of the chosen page, read the first time it is asked for (SVG, PDF and
    /// Illustrator files).
    fn art(&mut self) -> &Result<Artwork, String> {
        let read = match self.art.take() {
            Some((page, read)) if page == self.page => read,
            _ => self.read_art(),
        };
        &self.art.insert((self.page, read)).1
    }

    /// Read the artwork of the chosen page.
    fn read_art(&self) -> Result<Artwork, String> {
        let stem = self.stem().to_owned();
        reading(|| match &self.source {
            ImportSource::Svg(text) => drift_io::svg_import::read(text, &stem),
            ImportSource::Pdf(bytes) => drift_io::pdf_import::read_artwork(bytes, self.page, &stem),
            ImportSource::Ai(bytes) => drift_io::ai::read(bytes, &stem),
            ImportSource::Dxf(_) | ImportSource::Dwg(_) => {
                Err("a CAD drawing has no artwork".into())
            }
        })
    }

    /// A DXF or DWG drawing read at 1 : `drawn_at`.
    fn read_cad(&self, drawn_at: f64) -> Result<DxfImport, String> {
        reading(|| match &self.source {
            ImportSource::Dxf(text) => drift_io::dxf::read_at(text, self.unit_mm, drawn_at),
            ImportSource::Dwg(bytes) => {
                drift_edit::underlays::read_dwg_at(bytes, self.unit_mm, drawn_at)
            }
            ImportSource::Svg(_) | ImportSource::Pdf(_) | ImportSource::Ai(_) => {
                Err("not a CAD drawing".into())
            }
        })
    }

    /// The DXF or DWG drawing at full size, read the first time it is asked for.
    fn cad(&mut self) -> &Result<DxfImport, String> {
        let read = self.take_cad();
        self.cad.insert(read)
    }

    /// The DXF or DWG drawing at full size, taken out: as read before, or read now.
    fn take_cad(&mut self) -> Result<DxfImport, String> {
        match self.cad.take() {
            Some(read) => read,
            None => self.read_cad(1.0),
        }
    }

    /// The scale the page's dimensions show (bare figures in `unit_mm`), found once a page.
    /// Until a scale is chosen, it becomes the scale. None for CAD drawings.
    fn guess(&mut self, unit_mm: f64) -> Option<ScaleGuess> {
        if self.is_cad() {
            return None;
        }
        if self.guess.is_none_or(|(page, _)| page != self.page) {
            let found = self
                .art()
                .as_ref()
                .ok()
                .and_then(|art| drift_io::vector::guess_scale(art, unit_mm));
            if let Some(g) = found
                && !self.scale_chosen
            {
                self.scale = g.scale;
            }
            self.guess = Some((self.page, found));
        }
        self.guess.and_then(|(_, g)| g)
    }
}

/// What an import says when reading the file hit a bug in Drift (a panic, caught).
const CANT_READ: &str = "the file uses something Drift can't read yet (the details are in \
                         Drift's log)";

/// Read an imported file with `read`, a panic in it (a bug, not the file's fault) becoming
/// an error like any other: the window stays open and the drawing as it was.
pub(crate) fn reading<T>(read: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    drift_platform::crash::catch(|| {
        #[cfg(test)]
        if PANIC_IN_READER.get() {
            panic!("a reader's bug (injected)");
        }
        read()
    })
    .unwrap_or_else(|_| Err(CANT_READ.into()))
}

#[cfg(test)]
thread_local! {
    /// Tests: make the next file read panic, as a bug in a reader would.
    pub(crate) static PANIC_IN_READER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a file name is one Import takes, or a 3D model's (on or not: see
/// [`DriftApp::begin_model`]).
pub(crate) fn importable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IMPORT_FILE
        .extensions
        .iter()
        .any(|e| lower.ends_with(&format!(".{e}")))
        || drift_io::model::is_model(name)
}

impl DriftApp {
    /// Open the file picker for an import: File → Import… (`underlay` false), or the
    /// Underlays section's Import… (the dialog then starts on Underlay).
    pub(crate) fn pick_import_file(&mut self, underlay: bool) {
        self.import_as = Some(if underlay {
            ImportAs::Underlay
        } else {
            ImportAs::Geometry
        });
        // (Tests pick their files themselves: no system dialog.)
        #[cfg(not(test))]
        self.files.open(import_file(self.model_views && !underlay));
    }

    /// A file opened to import: ask how it should come in, starting on `as_` (editable
    /// geometry if not given). The file is read here, so one that can't be read is said so
    /// and changes nothing.
    pub(crate) fn begin_import(
        &mut self,
        name: &str,
        bytes: Vec<u8>,
        as_: Option<ImportAs>,
        now: f64,
    ) {
        if drift_platform::crash::catch(|| self.read_import(name, bytes, as_, now)).is_err() {
            self.import_failed(name, now);
        }
    }

    /// A panic while importing `name` was caught: undo what it had begun, and say so.
    pub(crate) fn import_failed(&mut self, name: &str, now: f64) {
        if self.drawing.editor.doc.in_transaction() {
            self.drawing.editor.doc.rollback();
        }
        self.pending_import = None;
        self.drawing.editor.sync();
        self.set_status(format!("Could not import {name}: {CANT_READ}"), true, now);
    }

    /// [`DriftApp::begin_import`], unguarded.
    fn read_import(&mut self, name: &str, bytes: Vec<u8>, as_: Option<ImportAs>, now: f64) {
        if drift_io::model::is_model(name) {
            // A 3D model has views to choose: a dialog of its own.
            self.begin_model(name, &bytes, as_, now);
            return;
        }
        let lower = name.to_ascii_lowercase();
        let illustrator = lower.ends_with(".ai");
        let postscript = drift_io::ai::is_postscript(&bytes);
        if illustrator && !postscript && !bytes.starts_with(b"%PDF") {
            let why = "it isn't an Illustrator file Drift can read";
            self.set_status(format!("Could not import {name}: {why}"), true, now);
            return;
        }
        let (source, pages) = if postscript {
            (ImportSource::Ai(bytes), 1)
        } else if bytes.starts_with(b"%PDF") {
            match drift_io::pdf_import::page_count(&bytes) {
                Ok(0) => {
                    self.set_status(format!("{name} has no pages"), true, now);
                    return;
                }
                Ok(pages) => (ImportSource::Pdf(bytes), pages),
                Err(e) => {
                    self.set_status(format!("Could not import {name}: {e}"), true, now);
                    return;
                }
            }
        } else if lower.ends_with(".dxf") {
            (ImportSource::Dxf(drift_io::dxf::decode(&bytes)), 1)
        } else if lower.ends_with(".dwg") {
            (ImportSource::Dwg(bytes), 1)
        } else {
            (
                ImportSource::Svg(String::from_utf8_lossy(&bytes).into_owned()),
                1,
            )
        };
        let cad = matches!(source, ImportSource::Dxf(_) | ImportSource::Dwg(_));
        let unit_mm = self.drawing.editor.doc.units().length.mm_per_unit();
        self.pending_import = Some(PendingImport {
            name: name.to_owned(),
            source,
            pages,
            page: 1,
            mode: as_.unwrap_or(ImportAs::Geometry),
            scale: 1.0,
            // A CAD drawing's fill edges print, as they did in it.
            construction_edges: !cad,
            calibrate: false,
            images: true,
            illustrator,
            scale_chosen: false,
            unit_mm,
            art: None,
            guess: None,
            cad: None,
        });
    }

    /// The import dialog, while a file is waiting for it.
    pub(crate) fn import_dialog(&mut self, ctx: &egui::Context) {
        // A new drawing from an import, once unsaved changes were dealt with.
        if self.import_new.as_ref().is_some_and(|(_, go)| *go)
            && let Some((mut pending, _)) = self.import_new.take()
        {
            let now = ctx.input(|i| i.time);
            self.finish_import(&mut pending, now);
        }
        let units = self.drawing.editor.doc.units();
        let imperial = !units.length.is_metric();
        let Some(pending) = &mut self.pending_import else {
            return;
        };
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let modal = egui::Modal::new(egui::Id::new("vector_import"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                let title = match pending.mode {
                    ImportAs::NewDrawing => format!("Open {} as a new drawing", pending.name),
                    _ => format!("Import {}", pending.name),
                };
                theme::dialog_title(ui, &title, false);
                if let Some(mode) = theme::segmented(
                    ui,
                    pending.mode,
                    &[
                        (ImportAs::NewDrawing, "New drawing"),
                        (ImportAs::Geometry, "Editable geometry"),
                        (ImportAs::Underlay, "Underlay to trace"),
                    ],
                ) {
                    pending.mode = mode;
                }
                ui.label(
                    egui::RichText::new(match pending.mode {
                        ImportAs::NewDrawing => {
                            "A new drawing of its own, with its curves, fills and text to edit."
                        }
                        ImportAs::Geometry => {
                            "Into this drawing, as curves, fills and text on their layers, to \
                             edit."
                        }
                        ImportAs::Underlay => "Behind this drawing, to snap to and trace over.",
                    })
                    .weak(),
                );
                ui.add_space(6.0);
                if pending.pages > 1 {
                    ui.horizontal(|ui| {
                        ui.label(if pending.illustrator {
                            "Artboard"
                        } else {
                            "Page"
                        });
                        theme::drag_sized(
                            ui,
                            56.0,
                            egui::DragValue::new(&mut pending.page).range(1..=pending.pages),
                        );
                        ui.label(format!("of {}", pending.pages));
                    });
                }
                // Found before the scale is shown, so it can set it.
                let guess = pending.guess(units.length.mm_per_unit());
                let before = pending.scale;
                ui.horizontal(|ui| {
                    ui.label("Drawn at").on_hover_text(
                        "The scale the drawing is at on its paper: 1:50 makes 1 mm on the \
                         paper 50 mm in the sketch",
                    );
                    crate::app::scale_menu::scale_menu(
                        ui,
                        "import_scale",
                        &mut pending.scale,
                        imperial,
                        150.0,
                    );
                });
                if pending.scale != before {
                    pending.scale_chosen = true;
                }
                if pending.is_cad() {
                    ui.label(
                        egui::RichText::new(
                            "DWG and DXF drawings are usually drawn full size, at 1 : 1.",
                        )
                        .weak(),
                    );
                }
                if let Some(g) = guess {
                    let label = drift_core::sheets::scale_label(g.scale, imperial);
                    let sure = g.confidence();
                    let how = if g.written {
                        format!(
                            "written on the drawing ({} of {} scale labels)",
                            g.agreeing, g.measured
                        )
                    } else {
                        format!(
                            "from its dimensions: {} of {} agree{}",
                            g.agreeing,
                            g.measured,
                            if g.confirmed > 0 {
                                ", as its scale label says"
                            } else {
                                ""
                            }
                        )
                    };
                    let confidence = if sure >= 0.7 {
                        "high confidence"
                    } else if sure >= 0.4 {
                        "medium confidence"
                    } else {
                        "low confidence: its views may be at different scales"
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Suggested: {label}, {how} ({confidence})"
                            ))
                            .weak(),
                        );
                        if ((pending.scale - g.scale) / g.scale).abs() > SAME_SCALE
                            && ui.small_button("Use").clicked()
                        {
                            pending.scale = g.scale;
                        }
                    });
                    if let Some((other, n)) = g.runner_up {
                        ui.label(
                            egui::RichText::new(format!(
                                "Some views look to be at {} ({n}): check the scale is the one \
                             for the view you want",
                                drift_core::sheets::scale_label(other, imperial)
                            ))
                            .weak(),
                        );
                    }
                }
                theme::checkbox(
                    ui,
                    &mut pending.calibrate,
                    "Then calibrate: pick two points on it and type their real distance",
                )
                .on_hover_text("For a drawing whose scale you don't know, or to check it");
                let (ready, pictures) = if pending.is_cad() {
                    (cad_summary(ui, pending), false)
                } else {
                    art_summary(ui, pending, units)
                };
                // A PDF's pictures come in with it either way; an SVG's only as geometry.
                let pdf = matches!(pending.source, ImportSource::Pdf(_));
                if pictures && (pdf || !pending.underlay()) {
                    theme::checkbox(ui, &mut pending.images, "Bring in images as pictures")
                        .on_hover_text(
                            "Photos and scans in the file come in as pictures on an underlay \
                             beneath the drawing",
                        );
                }
                if !pending.underlay() {
                    ui.add_space(6.0);
                    ui.label("Edges of shapes that are filled but not outlined:");
                    theme::radio_value(
                        ui,
                        &mut pending.construction_edges,
                        true,
                        "Construction: they shape the fill, and don't print",
                    );
                    theme::radio_value(
                        ui,
                        &mut pending.construction_edges,
                        false,
                        "Lines: they print, in the layer's style",
                    );
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let dark = ui.visuals().dark_mode;
                    let go = if pending.mode == ImportAs::NewDrawing {
                        "Open"
                    } else {
                        "Import"
                    };
                    if ui
                        .add_enabled(ready, theme::primary_button(go, dark))
                        .clicked()
                    {
                        choice = Some(true);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if choice == Some(true)
            && let Some(mut pending) = self.pending_import.take()
        {
            if pending.mode == ImportAs::NewDrawing && self.is_dirty() {
                // Asks first; saved or not, it goes on in `import_dialog`.
                self.import_new = Some((pending, false));
                self.request(Pending::ImportNew);
            } else {
                let now = ctx.input(|i| i.time);
                self.finish_import(&mut pending, now);
            }
        } else if choice == Some(false) {
            self.pending_import = None;
        }
    }

    /// Bring the chosen page in, as the dialog says.
    pub(crate) fn finish_import(&mut self, pending: &mut PendingImport, now: f64) {
        let started = web_time::Instant::now();
        if drift_platform::crash::catch(|| self.bring_in(pending, now)).is_err() {
            let name = pending.name.clone();
            self.import_failed(&name, now);
        } else {
            log::info!(
                "import of {} took {} ms",
                pending.name,
                started.elapsed().as_millis()
            );
        }
    }

    /// [`DriftApp::finish_import`], unguarded.
    fn bring_in(&mut self, pending: &mut PendingImport, now: f64) {
        let name = pending.name.clone();
        let scale = pending.scale;
        if pending.underlay() {
            let result = match &pending.source {
                ImportSource::Pdf(bytes) => self.drawing.editor.import_pdf_underlay(
                    &name,
                    bytes,
                    pending.page,
                    scale,
                    pending.images,
                ),
                ImportSource::Svg(_) | ImportSource::Ai(_) => match pending.art() {
                    Ok(art) => {
                        let art = art.clone();
                        self.drawing.editor.import_svg_underlay(&name, &art, scale)
                    }
                    Err(e) => Err(e.clone()),
                },
                ImportSource::Dxf(_) | ImportSource::Dwg(_) => match pending.take_cad() {
                    Ok(import) => self
                        .drawing
                        .editor
                        .import_cad_underlay(&name, &import, scale),
                    Err(e) => Err(e),
                },
            };
            let ok = result.is_ok();
            self.underlay_imported(&name, result, now);
            if ok && pending.calibrate {
                self.set_tool(ToolKind::Calibrate);
            }
            return;
        }
        let label = match pending.source {
            ImportSource::Svg(_) => "Import SVG",
            ImportSource::Pdf(_) => "Import PDF",
            ImportSource::Ai(_) => "Import Illustrator file",
            ImportSource::Dxf(_) => "Import DXF",
            ImportSource::Dwg(_) => "Import DWG",
        };
        let read = if pending.is_cad() {
            // As read for the dialog, at full size: brought to its scale.
            let read = pending.take_cad();
            read.map(|import| {
                if (scale - 1.0).abs() < SAME_SCALE {
                    import
                } else {
                    import.scaled(scale)
                }
            })
            .map(|mut import| {
                import.fill_edges_construction = pending.construction_edges;
                (import, Vec::new())
            })
        } else {
            let options = ImportOptions {
                scale,
                construction_edges: pending.construction_edges,
            };
            let images = pending.images;
            pending.art().as_ref().map_err(Clone::clone).map(|art| {
                let pictures = if images {
                    art.images.clone()
                } else {
                    Vec::new()
                };
                (drift_io::vector::to_import(art, &options), pictures)
            })
        };
        let (import, images) = match read {
            Ok(read) => read,
            Err(e) => {
                self.set_status(format!("Could not import {name}: {e}"), true, now);
                return;
            }
        };
        if pending.mode == ImportAs::NewDrawing {
            // Read first: a file that can't be read leaves the drawing open now as it is.
            let doc = self.new_document();
            let name = format!("{}.{}", pending.stem(), drift_io::EXTENSION);
            self.open_drawing(doc, name, None, Metadata::default(), true);
        }
        self.abort_operation();
        let before: std::collections::BTreeSet<_> =
            self.drawing.editor.doc.iter().map(|(id, _)| id).collect();
        let texts_before: std::collections::BTreeSet<_> =
            self.drawing.editor.doc.texts().map(|(id, _)| id).collect();
        let fills_before: std::collections::BTreeSet<_> =
            self.drawing.editor.doc.fills().map(|(id, _)| id).collect();
        self.drawing.editor.doc.begin();
        let report = drift_io::dxf::add_to_document(&mut self.drawing.editor.doc, &import);
        // Its pictures come in as an underlay in the same step, placed over its fills.
        let pictures = drift_edit::underlays::picture_underlay(&name, &images, scale, DVec2::ZERO)
            .map(|u| self.drawing.editor.doc.add_underlay(u));
        if let Some(id) = pictures {
            drift_edit::underlays::place_pictures(&mut self.drawing.editor.doc, id, &fills_before);
        }
        self.drawing.editor.commit_import(label);
        // The files it references (XREFs) are linked where it places them, where they are
        // found from its folder.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(from) = self.import_path.take() {
            self.link_xrefs(&import.xrefs, &from);
        }
        let imported = drift_edit::underlays::Imported {
            underlays: pictures.into_iter().collect(),
            entities: self
                .drawing
                .editor
                .doc
                .iter()
                .map(|(id, _)| id)
                .filter(|id| !before.contains(id))
                .collect(),
            texts: self
                .drawing
                .editor
                .doc
                .texts()
                .map(|(id, _)| id)
                .filter(|id| !texts_before.contains(id))
                .collect(),
        };
        self.report_import(&name, &report, now);
        if pending.calibrate && !imported.entities.is_empty() {
            // What came in stays picked, to see what is being calibrated.
            self.drawing.editor.selection = imported
                .entities
                .iter()
                .copied()
                .filter(|id| {
                    self.drawing
                        .editor
                        .doc
                        .get(*id)
                        .is_some_and(|e| !e.kind.is_point())
                })
                .collect();
            self.set_tool(ToolKind::Calibrate);
            self.tool = Box::new(drift_edit::tools::UnderlayTool::new(
                drift_edit::tools::UnderlayMode::CalibrateImport,
            ));
        }
        // What came in is cleaned up at once, as a step of its own (#918). (Not while it is
        // being calibrated: that tool is at work on it.)
        let cleaned =
            (self.simplify_imports && !pending.calibrate).then(|| imported.entities.clone());
        self.drawing.editor.last_import = Some(imported);
        if let Some(entities) = cleaned {
            self.simplify_imported(&entities, now);
        }
    }

    /// A drawing dropped on the window: open it as a new drawing, or import it into this
    /// one. The import dialog follows either way, set to what was chosen.
    pub(crate) fn drop_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.dropped else {
            return;
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // A sketch opens, or goes in as a block; a CAD drawing can also be imported.
        let sketch = crate::app::document::is_sketch_file(path);
        let as_block = crate::app::block_files_ui::holds_blocks(&name);
        let model = drift_io::model::is_model(&name);
        let title = if sketch {
            name.clone()
        } else {
            format!("Import {name}")
        };
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let modal = egui::Modal::new(egui::Id::new("dropped_file"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                theme::dialog_title(ui, &title, false);
                ui.label("Open it as a drawing of its own, or bring it into this one?");
                ui.add_space(6.0);
                let wide = egui::vec2(ui.available_width(), 0.0);
                let options = [
                    (
                        Dropped::Import(ImportAs::NewDrawing),
                        !sketch,
                        "Open as new drawing",
                        if model {
                            "Choose which views of it to draw, in a new drawing"
                        } else {
                            "A new drawing of its own, with its curves, fills and text to edit"
                        },
                    ),
                    (
                        Dropped::Open,
                        sketch,
                        "Open",
                        "Open it, in place of this drawing",
                    ),
                    (
                        Dropped::Import(ImportAs::Geometry),
                        !sketch,
                        "Import into this drawing…",
                        if model {
                            "Choose which views of it to draw, in this one"
                        } else {
                            "As curves to edit, or as an underlay to trace: the import dialog asks"
                        },
                    ),
                    (
                        Dropped::Block,
                        as_block,
                        "Insert as a block",
                        "Place it in this drawing as one block, or pick a block it holds",
                    ),
                    (
                        Dropped::Linked,
                        as_block,
                        "Link as a block",
                        "The same, as a block that follows the file: saved again, its copies \
                         here change with it",
                    ),
                ];
                for (what, offered, label, hint) in options {
                    if offered
                        && ui
                            .add(egui::Button::new(label).min_size(wide))
                            .on_hover_text(hint)
                            .clicked()
                    {
                        choice = Some(Some(what));
                    }
                }
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(None);
                    }
                });
            });
        if modal.should_close() && choice.is_none() {
            choice = Some(None);
        }
        let Some(choice) = choice else {
            return;
        };
        // Checked at the top: the dialog shows only while a file is dropped.
        let Some(path) = self.dropped.take() else {
            return;
        };
        match choice {
            Some(Dropped::Import(as_)) => {
                // The import dialog follows, once the file is read.
                self.import_as = Some(as_);
                self.files.open_path(&path);
            }
            Some(Dropped::Open) => self.open_file(path),
            Some(Dropped::Block) => {
                self.picking = Some(crate::app::document::Picking::Block);
                self.files.open_path(&path);
            }
            Some(Dropped::Linked) => {
                self.picking = Some(crate::app::document::Picking::Linked);
                self.files.open_path(&path);
            }
            None => {}
        }
    }

    /// Import a file as editable geometry at the defaults (page 1, the scale its dimensions
    /// show), without asking.
    #[cfg(test)]
    pub(crate) fn import_now(&mut self, name: &str, bytes: Vec<u8>, now: f64) {
        self.begin_import(name, bytes, Some(ImportAs::Geometry), now);
        if let Some(mut pending) = self.pending_import.take() {
            let unit_mm = pending.unit_mm;
            pending.guess(unit_mm);
            self.finish_import(&mut pending, now);
        }
    }
}

/// What the artwork of an SVG, PDF or Illustrator file holds, and what won't come across.
/// Whether it can be imported, and whether it has pictures.
fn art_summary(
    ui: &mut egui::Ui,
    pending: &mut PendingImport,
    units: drift_core::Units,
) -> (bool, bool) {
    let scale = pending.scale;
    let underlay = pending.underlay();
    match pending.art() {
        Ok(art) => {
            let paths = art.paths.len();
            let texts = art.texts.len();
            let size = art.size;
            let mut about = if size.x > 0.0 && size.y > 0.0 {
                format!(
                    "Paper {} × {} mm, {} in the sketch.",
                    fmt_mm(size.x),
                    fmt_mm(size.y),
                    if (scale - 1.0).abs() < SAME_SCALE {
                        "the same".to_owned()
                    } else {
                        // Metric lengths are written without their unit.
                        let unit = if units.length.is_metric() {
                            format!(" {}", units.length.symbol())
                        } else {
                            String::new()
                        };
                        format!(
                            "{} × {}{unit}",
                            units.format_length(size.x * scale),
                            units.format_length(size.y * scale)
                        )
                    }
                )
            } else {
                String::new()
            };
            about.push_str(&format!(
                " {paths} path{}{}, on {} layer{}.",
                if paths == 1 { "" } else { "s" },
                if texts > 0 {
                    format!(" and {texts} text{}", if texts == 1 { "" } else { "s" })
                } else {
                    String::new()
                },
                art.layers.len().max(1),
                if art.layers.len() > 1 { "s" } else { "" }
            ));
            ui.label(egui::RichText::new(about.trim()).weak());
            // What won't come across as it looks, said before it's imported.
            let mut heads_up: Vec<String> = art
                .notes
                .iter()
                .filter(|n| !n.starts_with("Page ") && !n.starts_with("Sized as"))
                .cloned()
                .collect();
            heads_up.extend(
                art.skipped
                    .iter()
                    .map(|(what, n)| format!("{n} × {what} left out")),
            );
            let fits = curve_limits(ui, &mut heads_up, art.curve_count(), underlay);
            (paths + texts > 0 && fits, !art.images.is_empty())
        }
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e.as_str());
            (false, false)
        }
    }
}

/// What a DXF or DWG drawing holds, and what won't come across. Whether it can be imported.
fn cad_summary(ui: &mut egui::Ui, pending: &mut PendingImport) -> bool {
    let underlay = pending.underlay();
    match pending.cad() {
        Ok(import) => {
            let curves = import.entities.len();
            let texts = import.texts.len();
            let copies = import.inserts.len();
            let mut about = format!("{curves} curve{}", if curves == 1 { "" } else { "s" });
            if texts > 0 {
                about.push_str(&format!(
                    ", {texts} text{}",
                    if texts == 1 { "" } else { "s" }
                ));
            }
            if copies > 0 {
                about.push_str(&format!(
                    ", {copies} block cop{}",
                    if copies == 1 { "y" } else { "ies" }
                ));
            }
            let layers = import.layers.len().max(1);
            about.push_str(&format!(
                ", on {layers} layer{}.",
                if layers > 1 { "s" } else { "" }
            ));
            ui.label(egui::RichText::new(about).weak());
            let mut heads_up = import.notes.clone();
            heads_up.extend(
                import
                    .skipped
                    .iter()
                    .map(|(what, n)| format!("{n} × {what} left out")),
            );
            let fits = curve_limits(ui, &mut heads_up, curves, underlay);
            let any = curves + texts + copies + import.hatches.len() > 0;
            any && fits
        }
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e.as_str());
            false
        }
    }
}

/// Say what won't come across, and warn of (or refuse) more curves than a sketch can take.
/// Whether it fits.
fn curve_limits(
    ui: &mut egui::Ui,
    heads_up: &mut Vec<String>,
    curves: usize,
    underlay: bool,
) -> bool {
    let too_many = !underlay && curves > TOO_MANY_CURVES;
    if !underlay && curves > MANY_CURVES && !too_many {
        heads_up.push(format!(
            "About {curves} curves: the import may take a while, and the sketch be slow to \
             work in (an underlay is lighter)"
        ));
    }
    if !heads_up.is_empty() {
        let amber = crate::theme::amber(ui.visuals().dark_mode);
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Before you import").strong());
        for line in heads_up.iter() {
            ui.horizontal_wrapped(|ui| {
                warning_mark(ui, amber);
                ui.label(line);
            });
        }
    }
    if too_many {
        ui.add_space(4.0);
        ui.colored_label(
            ui.visuals().error_fg_color,
            format!(
                "About {curves} curves is more than a sketch can work with (over \
                 {TOO_MANY_CURVES}): import it as an underlay to trace, or split the drawing \
                 first"
            ),
        );
    }
    !too_many
}

/// A warning's mark before its line: a triangle with an exclamation mark, painted (the
/// font has no such sign).
fn warning_mark(ui: &mut egui::Ui, color: egui::Color32) {
    let height = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, height), egui::Sense::hover());
    let c = rect.center();
    let stroke = egui::Stroke::new(1.3, color);
    ui.painter().add(egui::Shape::closed_line(
        vec![
            c + egui::vec2(0.0, -6.0),
            c + egui::vec2(6.5, 5.5),
            c + egui::vec2(-6.5, 5.5),
        ],
        stroke,
    ));
    ui.painter().line_segment(
        [c + egui::vec2(0.0, -2.0), c + egui::vec2(0.0, 1.5)],
        stroke,
    );
    ui.painter()
        .circle_filled(c + egui::vec2(0.0, 3.6), 0.9, color);
}

/// Above this many curves an import as geometry is warned about, and above the second it is
/// refused (an underlay takes it).
const MANY_CURVES: usize = 50_000;
const TOO_MANY_CURVES: usize = 400_000;

/// Millimetres on paper, to a tenth.
fn fmt_mm(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_owned)
}
