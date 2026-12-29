//! Importing DWG, DXF, SVG, PDF and Illustrator drawings: one dialog, whichever way the file
//! came in (picked, dropped, passed on the command line, or for a block to insert or link),
//! for how it comes in (a new drawing, curves to edit, an underlay to trace, a block, a
//! block that follows the file), which part of it (a page or artboard, a block a CAD drawing
//! holds, a view of its 3D model), the scale it was drawn at — found from its dimensions
//! where it can be — whether its pictures come too, and whether edges that only bound a fill
//! print), then the import and its report.
//!
//! An Illustrator file is read through the PDF copy of its artwork that Illustrator saves in
//! it, one page an artboard, or from Illustrator's own data where it has none
//! ([`drift_io::pdf_import`]); one in the PostScript form
//! (Illustrator 8 and earlier, and what other programs export) is read as it is
//! ([`drift_io::ai`]).

use drift_edit::block_files::{CadFile, CadPart, PartLook};
use drift_io::dxf::DxfImport;
use drift_io::model::Angle;
use drift_io::vector::{Artwork, ImportOptions, ScaleGuess};

use super::block_files_ui::part_tiles;
use super::blocks_ui::Tile;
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

/// CAD drawings.
pub(crate) const CAD: [&str; 2] = ["dwg", "dxf"];
/// Artwork, drawn on a page at a scale.
pub(crate) const PAGES: [&str; 3] = ["svg", "pdf", "ai"];
/// 3D models.
pub(crate) const MODELS: [&str; 2] = drift_io::model::EXTENSIONS;
/// Drift's own drawings.
pub(crate) const SKETCH: [&str; 1] = [drift_io::EXTENSION];

/// Lists of extensions as one, for a file picker. (`N` is how many they are together: another
/// number doesn't compile.)
pub(crate) const fn joined<const N: usize>(lists: &[&[&'static str]]) -> [&'static str; N] {
    let mut all = [""; N];
    let (mut n, mut i) = (0, 0);
    while i < lists.len() {
        let mut k = 0;
        while k < lists[i].len() {
            all[n] = lists[i][k];
            n += 1;
            k += 1;
        }
        i += 1;
    }
    assert!(n == N);
    all
}

/// What File → Import takes: CAD drawings, and artwork from Illustrator and the like.
pub(crate) const IMPORT_FILE: FileType = FileType {
    name: "DWG, DXF, SVG, PDF or Illustrator",
    extensions: &joined::<5>(&[&CAD, &PAGES]),
};

/// What File → Open takes: sketches, and every drawing Import takes (each opens as a new
/// drawing, through the import dialog).
pub(crate) const OPEN_FILE: FileType = FileType {
    name: "Drift sketch, DWG, DXF, SVG, PDF or Illustrator",
    extensions: &joined::<6>(&[&SKETCH, &CAD, &PAGES]),
};

/// [`IMPORT_FILE`], with 3D models to draw views of if `models` are on.
pub(crate) fn import_file(models: bool) -> FileType {
    if !models {
        return IMPORT_FILE;
    }
    FileType {
        name: "DWG, DXF, SVG, PDF, Illustrator or 3D model",
        extensions: &const { joined::<7>(&[&CAD, &PAGES, &MODELS]) },
    }
}

/// [`OPEN_FILE`], with 3D models to draw views of if `models` are on.
pub(crate) fn open_file(models: bool) -> FileType {
    if !models {
        return OPEN_FILE;
    }
    FileType {
        name: "Drift sketch, DWG, DXF, SVG, PDF, Illustrator or 3D model",
        extensions: &const { joined::<8>(&[&SKETCH, &CAD, &PAGES, &MODELS]) },
    }
}

/// Whether the extension of the file called `name` is in `extensions`, in small letters or
/// capitals.
pub(crate) fn is_one_of(name: &str, extensions: &[&str]) -> bool {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext);
    ext.is_some_and(|ext| extensions.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// Scales this close (as a fraction) are the same scale.
const SAME_SCALE: f64 = 1e-9;

/// Where a drawing being imported goes: the import dialog's choice, which can be made
/// before the file is picked (the Underlays section's Import…, Insert block from file…).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImportAs {
    /// A new drawing of its own, made from it.
    NewDrawing,
    /// Editable geometry in this drawing.
    Geometry,
    /// An underlay in this drawing, to trace.
    Underlay,
    /// One block, to place in this drawing.
    Block,
    /// The same, which follows the file (a linked file).
    Linked,
}

impl ImportAs {
    const ALL: [ImportAs; 5] = [
        ImportAs::NewDrawing,
        ImportAs::Geometry,
        ImportAs::Underlay,
        ImportAs::Block,
        ImportAs::Linked,
    ];

    fn label(self) -> &'static str {
        match self {
            ImportAs::NewDrawing => "New drawing",
            ImportAs::Geometry => "Editable geometry",
            ImportAs::Underlay => "Underlay to trace",
            ImportAs::Block => "Block to place",
            ImportAs::Linked => "Linked block",
        }
    }

    /// What comes of it.
    fn about(self) -> &'static str {
        match self {
            ImportAs::NewDrawing => {
                "A new drawing of its own, with its curves, fills and text to edit."
            }
            ImportAs::Geometry => {
                "Into this drawing, as curves, fills and text on their layers, to edit."
            }
            ImportAs::Underlay => "Behind this drawing, to snap to and trace over.",
            ImportAs::Block => "One block, at the file's own size: click where it goes.",
            ImportAs::Linked => {
                "A block that follows the file: saved again, its copies here change with it."
            }
        }
    }

    /// A block to place, of the drawing's own or following the file: at the file's own size,
    /// with nothing to choose of how it is drawn.
    pub fn is_block(self) -> bool {
        matches!(self, ImportAs::Block | ImportAs::Linked)
    }

    /// The button that does it.
    fn verb(self) -> &'static str {
        match self {
            ImportAs::NewDrawing => "Open",
            ImportAs::Geometry | ImportAs::Underlay => "Import",
            ImportAs::Block => "Place",
            ImportAs::Linked => "Link",
        }
    }
}

/// What to do with a sketch dropped on a drawing.
#[derive(Clone, Copy)]
enum Dropped {
    /// Open it.
    Open,
    /// Place it as a block, or a block it holds.
    Block,
    /// The same, as a block that follows the file (a linked file).
    Linked,
}

/// What was clicked in the import dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Cancel,
    Go,
    /// The dialog that draws views and sections of a 3D model, for the one the file holds.
    MoreViews,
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
    /// Where the file is, when that is known: the files it references (XREFs) are looked
    /// for from there, and a linked block follows it there.
    pub path: Option<FilePath>,
    /// The drawing's units, for CAD files that don't say theirs.
    units: drift_core::Units,
    /// The page read so far, and which page it is.
    art: Option<(u32, Result<Artwork, String>)>,
    /// The scale its dimensions show, and the page that is of.
    guess: Option<(u32, Option<ScaleGuess>)>,
    /// A DXF or DWG drawing as read, at full size.
    cad: Option<Result<CadFile, String>>,
    /// What of it can be brought in by itself, with pictures, once it is read.
    parts: Vec<PartLook>,
    /// Which of them is.
    pub part: CadPart,
    /// A part other than the whole drawing, as a drawing of its own.
    part_read: Option<(CadPart, DxfImport)>,
    /// How the views of a 3D model are laid out.
    angle: Angle,
    /// Where the dialog is.
    top: theme::DialogTop,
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

    /// Read the DXF or DWG drawing at full size, if it hasn't been, and find what of it can
    /// be brought in.
    pub fn read_cad(&mut self) -> &Result<CadFile, String> {
        if self.cad.is_none() {
            let read = reading(|| match &self.source {
                ImportSource::Dxf(text) => CadFile::of_dxf(&self.name, text, self.units),
                ImportSource::Dwg(bytes) => CadFile::of_dwg(&self.name, bytes, self.units),
                ImportSource::Svg(_) | ImportSource::Pdf(_) | ImportSource::Ai(_) => {
                    Err("not a CAD drawing".into())
                }
            });
            if let Ok(file) = &read {
                self.parts = file.parts();
                for look in &mut self.parts {
                    look.items = crate::app::blocks_ui::thumbnail(&look.items);
                }
                self.part = file.first_part();
            }
            self.cad = Some(read);
        }
        self.keep_to_offered();
        self.cad
            .get_or_insert_with(|| Err("not a CAD drawing".into()))
    }

    /// Whether `part` can come in as the dialog says: the views of a model all together are
    /// several things, and a block is one.
    fn offers(&self, part: &CadPart) -> bool {
        !(self.mode.is_block() && *part == CadPart::Views)
    }

    /// Choose another part if the one chosen can't come in as the dialog now says.
    fn keep_to_offered(&mut self) {
        if !self.offers(&self.part)
            && let Some(look) = self.parts.iter().find(|p| self.offers(&p.part))
        {
            self.part = look.part.clone();
        }
    }

    /// The chosen part of the DXF or DWG drawing at full size, read the first time it is
    /// asked for.
    fn chosen(&mut self) -> Result<&DxfImport, &str> {
        self.read_cad();
        let (part, angle) = (&self.part, self.angle);
        let file = match &self.cad {
            Some(Ok(file)) => file,
            Some(Err(e)) => return Err(e),
            None => return Err(CANT_READ),
        };
        if *part == CadPart::Whole {
            return Ok(file.import());
        }
        if self.part_read.as_ref().is_none_or(|(p, _)| p != part) {
            self.part_read = file.part(part, angle).map(|import| (part.clone(), import));
        }
        match &self.part_read {
            Some((_, import)) => Ok(import),
            None => Err("it has no such part"),
        }
    }

    /// The chosen part, taken out, and what it is called (none: it is the whole drawing).
    fn take_chosen(&mut self) -> Result<(DxfImport, Option<String>), String> {
        self.chosen()?;
        let read = self.cad.take().unwrap_or_else(|| Err(CANT_READ.into()));
        let file = read?;
        match self.part_read.take() {
            Some((part, import)) if part == self.part => {
                let name = file.part_name(&part);
                Ok((
                    import,
                    Some(name.unwrap_or_else(|| format!("{} (views)", self.stem()))),
                ))
            }
            _ => Ok((file.into_import(), None)),
        }
    }

    /// Whether there is nothing to choose or to know of the file before its block is placed.
    fn is_plain(&mut self) -> bool {
        self.read_cad();
        let Some(Ok(file)) = &self.cad else {
            return false;
        };
        let import = file.import();
        self.parts.len() == 1
            && import.skipped.is_empty()
            && import.notes.is_empty()
            && file.said().is_empty()
    }

    /// Why the file can't come in as `mode`, if it can't.
    fn cant_be(&self, mode: ImportAs) -> Option<&'static str> {
        match mode {
            ImportAs::Block | ImportAs::Linked if !self.is_cad() => {
                Some("Only a Drift, DWG or DXF drawing or a 3D model comes in as a block")
            }
            ImportAs::Linked if self.path.is_none() => {
                Some("A linked block follows its file where it is on disk, which isn't known")
            }
            _ => None,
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
    is_one_of(name, IMPORT_FILE.extensions) || is_one_of(name, &MODELS)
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
        self.import_path = None;
        self.drawing.editor.sync();
        self.set_status(format!("Could not import {name}: {CANT_READ}"), true, now);
    }

    /// [`DriftApp::begin_import`], unguarded.
    fn read_import(&mut self, name: &str, bytes: Vec<u8>, as_: Option<ImportAs>, now: f64) {
        if drift_io::model::is_model(name) {
            // A 3D model has views to choose: a dialog of its own, which keeps the path.
            self.begin_model(name, &bytes, as_, now);
            return;
        }
        let path = self.import_path.take();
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
            path,
            units: self.drawing.editor.doc.units(),
            art: None,
            guess: None,
            cad: None,
            parts: Vec::new(),
            part: CadPart::Whole,
            part_read: None,
            angle: self.new_drawing.projection,
            top: theme::DialogTop::default(),
        });
    }

    /// A CAD drawing picked to be placed as a block, or (`as_`) linked as one: placed at once
    /// when it holds one thing and nothing need be known of it first, and asked about
    /// otherwise.
    pub(crate) fn begin_block(
        &mut self,
        name: &str,
        bytes: Vec<u8>,
        as_: ImportAs,
        now: f64,
    ) -> Result<(), String> {
        self.begin_import(name, bytes, Some(as_), now);
        let Some(mut pending) = self.pending_import.take() else {
            return Ok(());
        };
        if let Err(e) = pending.read_cad() {
            return Err(e.clone());
        }
        if pending.is_plain() {
            self.finish_import(&mut pending, now);
        } else {
            self.pending_import = Some(pending);
        }
        Ok(())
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
        let models = self.model_views;
        let Some(pending) = &mut self.pending_import else {
            return;
        };
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let modal = pending
            .top
            .modal(ctx, egui::Id::new("vector_import"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                let title = match pending.mode {
                    ImportAs::NewDrawing => format!("Open {} as a new drawing", pending.name),
                    ImportAs::Block => format!("Insert {}", pending.name),
                    ImportAs::Linked => format!("Link {}", pending.name),
                    _ => format!("Import {}", pending.name),
                };
                theme::dialog_title(ui, &title, false);
                // (In a small window all but the title and the buttons scrolls. The bar's room
                // is kept whether it is there or not.)
                let most = (ctx.content_rect().height() - 140.0).max(80.0);
                let mut ready = false;
                let area = egui::ScrollArea::vertical()
                    .id_salt("import_choices")
                    .max_height(most)
                    // (Or it takes only the room the dialog had in the last frame.)
                    .min_scrolled_height(most)
                    .auto_shrink([false, true]);
                let output = theme::scroll(ui, area, |ui| {
                    let (may, more) = import_choices(ui, pending, units, models);
                    ready = may;
                    if more {
                        choice = Some(Choice::MoreViews);
                    }
                });
                theme::fade_bottom(ui, &output, frame.fill, theme::SCROLL_GUTTER);
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(Choice::Cancel);
                    }
                    let dark = ui.visuals().dark_mode;
                    let go = pending.mode.verb();
                    if ui
                        .add_enabled(ready, theme::primary_button(go, dark))
                        .clicked()
                    {
                        choice = Some(Choice::Go);
                    }
                });
            });
        pending.top.drawn(ctx, modal.response.rect);
        if modal.should_close() && choice.is_none() {
            choice = Some(Choice::Cancel);
        }
        if choice == Some(Choice::Go)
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
        } else if choice == Some(Choice::MoreViews) {
            if let Some(pending) = self.pending_import.take()
                && let Some(Ok(file)) = &pending.cad
                && let Some((mesh, unit)) = file.mesh()
            {
                let now = ctx.input(|i| i.time);
                self.ask_model(&pending.name, mesh.clone(), *unit, pending.mode, now);
            }
        } else if choice == Some(Choice::Cancel) {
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
        if pending.mode.is_block() {
            if let Err(e) = self.place_from(pending, now) {
                self.set_status(format!("Could not use {name}: {e}"), true, now);
            }
            return;
        }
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
                ImportSource::Dxf(_) | ImportSource::Dwg(_) => match pending.take_chosen() {
                    Ok((import, None)) => {
                        let ed = &mut self.drawing.editor;
                        ed.import_cad_underlay(&name, &import, scale)
                    }
                    Ok((import, Some(part))) => {
                        let ed = &mut self.drawing.editor;
                        ed.import_cad_part_underlay(&name, &part, &import, scale)
                    }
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
            let read = pending.take_chosen();
            read.map(|(import, _)| {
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
        if let Some(from) = &pending.path {
            self.link_xrefs(&import.xrefs, from);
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

    /// Place the chosen part of a CAD drawing as a block, or as one that follows the file.
    fn place_from(&mut self, pending: &mut PendingImport, now: f64) -> Result<(), String> {
        let read = pending
            .cad
            .take()
            .unwrap_or_else(|| Err(CANT_READ.into()))?;
        let wanted = read.part_name(&pending.part);
        let views = read.view_count();
        let (file, link) = if pending.mode == ImportAs::Linked {
            // (As it is on disk now, which is what it is compared with from here on.)
            let path = pending.path.as_deref().ok_or("where it is isn't known")?;
            let contents = std::fs::read(path).map_err(|e| e.to_string())?;
            let (file, from) = self.read_to_link(path, &contents)?;
            (file, Some(from))
        } else {
            (reading(|| read.blocks(pending.units))?, None)
        };
        let which = match wanted {
            // (Its one block may be all there is to it, before the views of its model: then
            // it isn't one itself.)
            None if file.whole || file.blocks.len() == views + 1 => 0,
            None => return Err("it shows nothing a block can be made of".into()),
            Some(name) => {
                let held = usize::from(file.whole);
                let mut blocks = file.blocks.iter().skip(held);
                let at = blocks.position(|b| b.block.name == name);
                held + at.ok_or("it has no such block")?
            }
        };
        self.insert_from(&file, which, None, link.as_ref(), now)
    }

    /// A sketch dropped on a drawing: open it, or put it in this one as a block.
    pub(crate) fn drop_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.dropped else {
            return;
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let modal = egui::Modal::new(egui::Id::new("dropped_file"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(360.0);
                theme::dialog_title(ui, &name, false);
                ui.label("Open it as a drawing of its own, or bring it into this one?");
                ui.add_space(6.0);
                let wide = egui::vec2(ui.available_width(), 0.0);
                let options = [
                    (Dropped::Open, "Open", "Open it, beside this drawing"),
                    (
                        Dropped::Block,
                        "Insert as a block",
                        "Place it in this drawing as one block, or pick a block it holds",
                    ),
                    (
                        Dropped::Linked,
                        "Link as a block",
                        "The same, as a block that follows the file: saved again, its copies \
                         here change with it",
                    ),
                ];
                for (what, label, hint) in options {
                    let button = egui::Button::new(label).min_size(wide);
                    if ui.add(button).on_hover_text(hint).clicked() {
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
            let unit_mm = pending.units.length.mm_per_unit();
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

/// Everything the import dialog asks, between its title and its buttons. Whether the file can
/// come in so, and whether more views of its 3D model are asked for.
fn import_choices(
    ui: &mut egui::Ui,
    pending: &mut PendingImport,
    units: drift_core::Units,
    models: bool,
) -> (bool, bool) {
    bring_in_as(ui, pending);
    ui.add_space(6.0);
    let more = pending.is_cad() && what_to_bring(ui, pending, models);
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
    // (A block is at the file's own size.)
    if !pending.mode.is_block() {
        scale_choice(ui, pending, units);
    }
    let (ready, pictures) = if pending.is_cad() {
        (cad_summary(ui, pending), false)
    } else {
        art_summary(ui, pending, units)
    };
    // A PDF's pictures come in with it either way; an SVG's only as geometry.
    let pdf = matches!(pending.source, ImportSource::Pdf(_));
    if pictures && (pdf || !pending.underlay()) {
        theme::checkbox(ui, &mut pending.images, "Bring in images as pictures").on_hover_text(
            "Photos and scans in the file come in as pictures on an underlay \
                 beneath the drawing",
        );
    }
    // (The views of a 3D model have no fills.)
    let lines_only = matches!(pending.part, CadPart::Views | CadPart::View(_));
    if !pending.underlay() && !pending.mode.is_block() && !lines_only {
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
    (ready, more)
}

/// The dialog's first choice: what the file comes in as. One it can't be is shown, saying why
/// under the pointer.
fn bring_in_as(ui: &mut egui::Ui, pending: &mut PendingImport) {
    ui.label("Bring it in as:");
    // (A drawing to work on in the first column, a block in the second.)
    ui.columns(2, |columns| {
        for mode in ImportAs::ALL {
            if mode == ImportAs::Linked && cfg!(target_arch = "wasm32") {
                continue;
            }
            let ui = &mut columns[usize::from(mode.is_block())];
            let why = pending.cant_be(mode);
            ui.add_enabled_ui(why.is_none(), |ui| {
                let row = theme::radio_value(ui, &mut pending.mode, mode, mode.label());
                if let Some(why) = why {
                    row.on_disabled_hover_text(why);
                }
            });
        }
    });
    pending.keep_to_offered();
    ui.label(egui::RichText::new(pending.mode.about()).weak());
}

/// Which part of a DXF or DWG drawing comes in, where it holds more than one thing: all of
/// it, a view of its 3D model, or a block. True when more views than those are asked for,
/// which is offered if `models` are on.
fn what_to_bring(ui: &mut egui::Ui, pending: &mut PendingImport, models: bool) -> bool {
    pending.read_cad();
    if pending.parts.len() < 2 {
        return false;
    }
    ui.label("What to bring in:");
    let looks: Vec<&PartLook> = (pending.parts.iter())
        .filter(|p| pending.offers(&p.part))
        .collect();
    let tiles: Vec<Tile<'_>> = looks
        .iter()
        .map(|look| {
            let name = match look.part {
                CadPart::Whole => "Whole drawing",
                CadPart::Views => "All views",
                CadPart::View(_) | CadPart::Block(_) => &look.name,
            };
            Tile {
                name,
                items: &look.items,
                caption: name,
                outlined: look.part == pending.part,
                ty: None,
            }
        })
        .collect();
    let room = (ui.ctx().content_rect().height() - 550.0).clamp(150.0, 250.0);
    let picked = part_tiles(ui, &tiles, room).map(|i| looks[i].part.clone());
    if let Some(part) = picked {
        pending.part = part;
    }
    let has_model = matches!(&pending.cad, Some(Ok(file)) if file.mesh().is_some());
    let here = matches!(pending.mode, ImportAs::NewDrawing | ImportAs::Geometry);
    let more = models && has_model && here;
    let more = more
        && ui
            .button("More views and sections\u{2026}")
            .on_hover_text("Choose which views and sections of its 3D model to draw, and how")
            .clicked();
    ui.add_space(6.0);
    more
}

/// The scale the drawing is at on its paper, with the one its dimensions show, and whether to
/// calibrate it once it is in.
fn scale_choice(ui: &mut egui::Ui, pending: &mut PendingImport, units: drift_core::Units) {
    let imperial = !units.length.is_metric();
    // Found before the scale is shown, so it can set it.
    let guess = pending.guess(units.length.mm_per_unit());
    let before = pending.scale;
    ui.horizontal(|ui| {
        ui.label("Drawn at").on_hover_text(
            "The scale the drawing is at on its paper: 1:50 makes 1 mm on the \
             paper 50 mm in the sketch",
        );
        crate::app::scale_menu::scale_menu(ui, "import_scale", &mut pending.scale, imperial, 150.0);
    });
    if pending.scale != before {
        pending.scale_chosen = true;
    }
    if pending.is_cad() {
        ui.label(
            egui::RichText::new("DWG and DXF drawings are usually drawn full size, at 1 : 1.")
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
                egui::RichText::new(format!("Suggested: {label}, {how} ({confidence})")).weak(),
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
}

/// What the chosen part of a DXF or DWG drawing holds, and what won't come across. Whether it
/// can be imported.
fn cad_summary(ui: &mut egui::Ui, pending: &mut PendingImport) -> bool {
    // (A block is one thing in the drawing, however many curves it has.)
    let light = pending.underlay() || pending.mode.is_block();
    let block = pending.mode.is_block() && matches!(pending.part, CadPart::Block(_));
    let unit = pending.units.length.symbol();
    let import = match pending.chosen() {
        Ok(import) => import,
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return false;
        }
    };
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
    let any = curves + texts + copies + import.hatches.len() > 0;
    let mut heads_up = import.notes.clone();
    if texts > 0 && block {
        heads_up.push(
            "Text in a block it holds doesn't come with it: bring in the whole drawing, or this \
             block as geometry, to keep it"
                .into(),
        );
    }
    heads_up.extend(
        import
            .skipped
            .iter()
            .map(|(what, n)| format!("{n} × {what} left out")),
    );
    if let Some(Ok(file)) = &pending.cad {
        // Its 3D model: how large it is where that is what comes in, and what of it doesn't.
        let of_model = matches!(pending.part, CadPart::Views | CadPart::View(_));
        if of_model && !file.about().is_empty() {
            about.push_str(&format!(" The model is {}.", file.about().join(", ")));
        }
        if of_model || pending.part == CadPart::Whole {
            heads_up.extend(file.said().iter().map(|s| sentence(s)));
        }
        if !file.import().says_unit {
            about.push_str(&format!(
                " The file doesn't say its unit: it is read in {unit}."
            ));
        }
    }
    ui.label(egui::RichText::new(about).weak());
    any && curve_limits(ui, &mut heads_up, curves, light)
}

/// `text` begun with a capital.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Say what won't come across, and warn of (or refuse) more curves than a sketch can take.
/// Whether it fits: one that comes in as a single thing (`light`) always does.
fn curve_limits(ui: &mut egui::Ui, heads_up: &mut Vec<String>, curves: usize, light: bool) -> bool {
    let too_many = !light && curves > TOO_MANY_CURVES;
    if !light && curves > MANY_CURVES && !too_many {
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
