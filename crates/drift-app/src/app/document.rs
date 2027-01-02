//! Opening, saving and restoring documents, and undo/redo.

use crate::*;
use drift_edit::prefs::rules_pref;
use drift_edit::temp_dims::{OpeningEnds, WallEnds};

/// How many switches the View menu has (see `view_flags`).
pub(crate) const VIEW_FLAGS: usize = 12;

/// What an older file's rules are taken from, said once as it opens.
pub(crate) const OLDER_RULES: &str =
    "Area and fill rules taken from your settings; save to keep them in the file";

/// Why a save asks first: the file isn't the version that was read or saved here.
pub(crate) const CHANGED_SAVE: &str = "Something else has changed this file since it was opened \
     or last saved here: another program or computer, or another Drift.";

/// Said before a save that would leave out things a newer Drift wrote (see `drift_io::Saved`).
pub(crate) const LOSSY_SAVE: &str = "This drawing has things from a newer Drift that this \
     version doesn't know; saving here may lose them.";

/// Why a `.drift` file's text couldn't be read.
pub(crate) enum Unreadable {
    /// The file is not one this Drift can read (it says why).
    File(drift_io::LoadError),
    /// Reading it hit a bug in Drift (a panic, caught and logged).
    Bug,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unreadable::File(e) => e.fmt(f),
            Unreadable::Bug => {
                f.write_str("reading it hit a bug in Drift (the details are in Drift's crash log)")
            }
        }
    }
}

/// Read a `.drift` file's text (see `drift_io::load_with_notes`). A bug in the reader (a
/// panic) is an error like any other: the window stays open and the drawing open now with it.
pub(crate) fn read_drawing(text: &str) -> Result<(Document, Metadata, Vec<String>), Unreadable> {
    drift_platform::crash::catch(|| {
        #[cfg(test)]
        if PANIC_IN_LOADER.get() {
            panic!("the loader's bug (injected)");
        }
        drift_io::load_with_notes(text)
    })
    .map_err(|_| Unreadable::Bug)?
    .map_err(Unreadable::File)
}

#[cfg(test)]
thread_local! {
    /// Tests: make the next `.drift` read panic, as a bug in the loader would.
    pub(crate) static PANIC_IN_LOADER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What a file picker was opened for: the file chosen there is used for that, whatever its
/// name (#151: a logo is an SVG, which Import also takes). Files opened otherwise (dropped,
/// File → Open, a recent file) go by their name and content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picking {
    /// The title block logo (Drawing settings → Logo → Choose SVG…).
    Logo,
    /// A font to keep in the drawing (Add a font file… in a font menu).
    Font,
    /// Hatch patterns (Parameters → Hatch patterns → Import .pat…).
    Patterns,
    /// A title block template for the sheet shown (Sheet → Title block → Load…).
    TitleBlock,
    /// A drawing to place as a block, or for a block it holds (Insert block from file…).
    Block,
    /// A newer version of the file underlay `id` of drawing `of` is from (Replace file…): of
    /// a CAD drawing (`cad`) or a page.
    Underlay {
        of: u64,
        id: drift_core::UnderlayId,
        cad: bool,
    },
    /// A newer version of a block of drawing `of` (Replace block from file…).
    BlockVersion { of: u64, id: drift_core::BlockId },
    /// Keynotes for the drawing's list (Keynotes → Import…).
    Keynotes,
    /// A picture to place on the drawing (Insert picture…).
    Picture,
    /// A drawing to place as a block that follows it (Link a file…).
    Linked,
    /// The file a linked block of drawing `of` follows from now on (Relink…).
    Relink { of: u64, id: drift_core::BlockId },
    /// The changed file of a 3D model drawing `of` has views of (Update 3D views…).
    Model { of: u64 },
}

/// What a folder picker was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderFor {
    /// The built-in block library, written there (Export block library…).
    Library,
    /// One more library folder (Preferences → Blocks).
    #[cfg(not(target_arch = "wasm32"))]
    Blocks,
    /// The files of a set of sheets, written there.
    #[cfg(not(target_arch = "wasm32"))]
    Set,
}

impl Picking {
    fn file_type(self) -> FileType {
        match self {
            Picking::Logo => crate::app::sheets_ui::SVG_FILE,
            Picking::Font => crate::FONT_FILE,
            Picking::Patterns => crate::PAT_FILE,
            Picking::TitleBlock => crate::app::sheets_ui::TITLE_BLOCK_FILE,
            Picking::Block
            | Picking::BlockVersion { .. }
            | Picking::Linked
            | Picking::Relink { .. } => crate::app::block_files_ui::BLOCK_FILE,
            Picking::Underlay { cad: true, .. } => crate::app::underlays_ui::CAD_FILE,
            Picking::Underlay { cad: false, .. } => crate::app::underlays_ui::PAGE_FILE,
            Picking::Keynotes => crate::app::keynotes_ui::KEYNOTES_FILE,
            Picking::Picture => crate::app::underlays_ui::PICTURE_FILE,
            Picking::Model { .. } => crate::app::model_update::MODEL_FILE,
        }
    }
}

/// What a save has been told to do all the same.
#[derive(Clone, Copy, Default)]
pub(crate) struct Confirmed {
    /// Leave out things from a newer Drift.
    pub(crate) lossy: bool,
    /// Go over a version of the file that something else has written.
    pub(crate) changed: bool,
}

/// Why a drawing holding a value that isn't a number wasn't saved.
pub(crate) fn not_saved_non_finite(id: drift_core::EntityId) -> String {
    format!(
        "Not saved: {id} has a position that isn't a number, and the file couldn't be opened \
         again. Undo the last change, or delete {id}, then save"
    )
}

/// Files the system asked to open (from Finder, or handed over by another Drift on Windows),
/// waiting until one can be taken.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) static OPEN_QUEUE: std::sync::Mutex<Vec<FilePath>> = std::sync::Mutex::new(Vec::new());

/// The app's context, to wake it when a file is queued.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) static WAKE: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

/// Whether a path names a sketch (by its extension).
pub(crate) fn is_sketch_file(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(drift_io::EXTENSION))
}

impl DriftApp {
    /// Once a second: note how much memory is in use, and warn (once) when it's far more
    /// than any sketch should need. The guard thread ends the app at the hard limit.
    pub(crate) fn check_memory(&mut self, now: f64) {
        use drift_platform::memory;
        let (_, checked, warned) = self.memory;
        if now - checked < 1.0 {
            return;
        }
        let used = memory::used().unwrap_or(0);
        // Only where the guard runs: a test process holds many app instances at once.
        let high = memory::guarded() && used > memory::WARN_BYTES;
        if high && !warned {
            let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
            self.set_status(
                format!(
                    "Drift is using {:.1} GB of memory, far more than usual. Save your work: it stops itself at {:.0} GB to protect the system.",
                    gb(used),
                    gb(memory::limit())
                ),
                true,
                now,
            );
        }
        // Warn again only after it has come back down.
        let warned = if used < memory::WARN_BYTES / 4 * 3 {
            false
        } else {
            warned || high
        };
        self.memory = (used, now, warned);
    }

    /// Whether the drawing in front has unsaved changes.
    pub(crate) fn is_dirty(&self) -> bool {
        self.drawing.is_dirty()
    }

    /// A drawing of `doc`, not yet among the tabs.
    fn make_drawing(
        &mut self,
        mut doc: Document,
        name: String,
        path: Option<FilePath>,
        meta: Metadata,
        clean: bool,
    ) -> Drawing {
        let from_new = self.next_from_new.take();
        // A file from before drawings kept their rules had this computer's.
        if meta.older_rules {
            doc.set_rules(self.new_rules);
            self.status_next = Some(OLDER_RULES.into());
        }
        let revision = doc.revision();
        let file = FileState {
            name,
            path,
            meta,
            clean_revision: clean.then_some(revision),
            version: Version::default(),
        };
        // The tool preferences carry over to the next drawing: the editor of the drawing in
        // front holds the app's copy. Nothing else of that drawing does: its ids name other
        // things, or nothing, in the next one. Preferences and view switches stay.
        let mut drawing = Drawing::new(doc, file, &self.drawing.editor.prefs);
        drawing.id = self.next_drawing;
        self.next_drawing += 1;
        drawing.from_new = from_new;
        drawing
    }

    /// Put `doc` in the place of the drawing in front, which goes (unsaved changes and
    /// all: the caller has asked). Opening a drawing beside the ones that are open is
    /// [`Self::open_drawing`].
    pub(crate) fn replace_document(
        &mut self,
        doc: Document,
        name: String,
        path: Option<FilePath>,
        meta: Metadata,
        clean: bool,
    ) {
        self.leave_drawing();
        let drawing = self.make_drawing(doc, name, path, meta, clean);
        let was = std::mem::replace(&mut self.drawing, drawing);
        self.enter_drawing(&was);
        // (Its place among the tabs, and so its autosaved session, is the new drawing's.)
        #[cfg(not(target_arch = "wasm32"))]
        self.session_files.hand_on(was.id, self.drawing.id);
        self.drawing.view.fit_target = Some(self.fit_bounds());
    }

    /// Open `doc` as a drawing of its own, in front: in a new tab, or in the place of a new
    /// drawing nothing has been done to.
    pub(crate) fn open_drawing(
        &mut self,
        doc: Document,
        name: String,
        path: Option<FilePath>,
        meta: Metadata,
        clean: bool,
    ) {
        if self.blank() {
            self.replace_document(doc, name, path, meta, clean);
            return;
        }
        self.leave_drawing();
        let drawing = self.make_drawing(doc, name, path, meta, clean);
        self.add_drawing(drawing);
        self.drawing.view.fit_target = Some(self.fit_bounds());
    }

    /// Preferences and view settings as `key=0|1` pairs (unknown keys are ignored when
    /// reading). Hidden dimensions aren't kept: they are back each start.
    pub(crate) fn view_prefs(&self) -> String {
        let rules = self.new_rules;
        let flags = [
            ("grid", self.show_grid),
            ("axes", self.show_axes),
            ("snap", self.grid_snap),
            ("guides", self.smart_guides.on),
            ("gpoints", self.smart_guides.points),
            ("gobjects", self.smart_guides.objects),
            ("thin", self.thin_lines),
            ("status", self.status_colors),
            ("auto", self.drawing.editor.prefs.auto_relations),
            ("merge", self.drawing.editor.prefs.auto_merge),
            ("ends", self.drawing.editor.prefs.always_endpoints),
            ("crops", self.show_view_crops),
            ("sheetguides", self.show_sheet_guides),
            ("combs", self.show_combs),
            ("rscale", self.round_scale),
            ("hidden", self.show_hidden_annotations),
            // The rules new drawings start with (they were preferences before format 39).
            ("rlayer", rules.regions_by_layer),
            ("rfill", rules.regions_need_fill),
            ("stack", rules.stacked_fills),
            ("dfollow", rules.follow_divided_fills),
            // The tool bars' Fill switch, as it was last left.
            ("newfill", self.drawing.editor.prefs.fill_new_shapes),
            // The Wall tool's poché switch, as it was last left.
            ("wpoche", self.drawing.editor.prefs.wall_poche.on),
            ("wcentre", self.show_wall_centrelines),
            ("tdims", self.show_temp_dims),
            // Where temporary dimensions measure from: walls' centrelines, openings' jambs
            // (else walls' faces, openings' middles).
            (
                "tdcentre",
                self.drawing.editor.prefs.temp_dims.walls == WallEnds::Centrelines,
            ),
            (
                "tdjambs",
                self.drawing.editor.prefs.temp_dims.openings == OpeningEnds::Jambs,
            ),
            ("ai", self.ai_link),
            ("aipropose", self.ai_proposes),
            ("models", self.model_views),
            ("modelfollows", self.model_by_itself),
            ("chainpick", self.drawing.editor.prefs.pick_chains),
        ];
        let mut prefs: Vec<String> = flags
            .iter()
            .map(|(k, v)| format!("{k}={}", u8::from(*v)))
            .collect();
        if let Some(key) = self.model_unit.and_then(app::model_ui::unit_key) {
            prefs.push(format!("modelunit={key}"));
        }
        prefs.push(format!("pnglook={}", u8::from(self.png_by_hand)));
        prefs.push(format!("pngsketch={}", self.png_sketch_style.to_pref()));
        prefs.push(format!("pngweights={}", self.png_weights.to_pref()));
        prefs.push(format!("rels={}", self.show_relations.key()));
        prefs.push(format!("paper={}", self.sheet_paper.key()));
        prefs.push(format!("wheel={}", self.wheel.mode.key()));
        prefs.push(format!("layerpick={}", self.layer_on_pick.key()));
        prefs.push(format!("asnap={}", self.angle_snap.unwrap_or(0.0)));
        prefs.push(format!("gaptol={}", rules.gap_tolerance));
        // The Wall tool's thickness (0: by the drawing's units) and justification.
        prefs.push(format!(
            "wthick={}",
            self.drawing.editor.prefs.wall_thickness
        ));
        prefs.push(format!(
            "wjust={}",
            match self.drawing.editor.prefs.wall_justify {
                drift_core::Justify::Centre => "c",
                drift_core::Justify::Left => "l",
                drift_core::Justify::Right => "r",
            }
        ));
        prefs.push(format!(
            "wlines={}",
            self.drawing.editor.prefs.wall_lines.key()
        ));
        // The snap pie's kinds, as those turned off.
        prefs.push(format!(
            "snapoff={}",
            self.drawing.editor.prefs.snap_kinds.off_bits()
        ));
        prefs.push(format!(
            "fillalone={}",
            self.drawing.editor.prefs.fill_alone_picks
        ));
        // Curvature combs: the user's factor on their height. (Builds that had a Normalize
        // switch wrote combnorm too; quills are always held now, and it is passed over.)
        prefs.push(format!("combscale={}", self.comb_gain));
        prefs.extend(self.crosshair.prefs());
        #[cfg(not(target_arch = "wasm32"))]
        {
            prefs.push(format!("upchk={}", u8::from(self.updates.auto_check)));
            if let Some(skipped) = &self.updates.skipped {
                prefs.push(format!("upskip={skipped}"));
            }
        }
        prefs.extend(self.layout.prefs());
        prefs.push(format!("quickbar={}", u8::from(self.show_quick_bar)));
        prefs.extend(self.grid_prefs());
        // The tool rail with names (off: the slim rail of icons).
        prefs.push(format!("railnames={}", u8::from(self.rail_names)));
        prefs.join(";")
    }

    pub(crate) fn apply_view_prefs(&mut self, text: &str) {
        let pairs: Vec<(&str, &str)> = text.split(';').filter_map(|p| p.split_once('=')).collect();
        self.layout.apply(&pairs);
        for pair in text.split(';') {
            let Some((key, value)) = pair.split_once('=') else {
                continue;
            };
            let on = value == "1";
            if self.crosshair.apply(key, value)
                || self.apply_grid_pref(key, value)
                || rules_pref(&mut self.new_rules, key, value)
            {
                continue;
            }
            match key {
                "asnap" => {
                    self.angle_snap = value
                        .parse::<f64>()
                        .ok()
                        .filter(|step| ANGLE_STEPS.contains(step));
                }
                // Export PNG's look, and how it's drawn by hand.
                "pnglook" => self.png_by_hand = on,
                "pngsketch" => {
                    if let Some(style) = crate::agent::sketch::SketchStyle::from_pref(value) {
                        self.png_sketch_style = style;
                    }
                }
                "pngweights" => {
                    if let Some(weights) = crate::agent::raster::LineWeights::from_pref(value) {
                        self.png_weights = weights;
                    }
                }
                "rels" => {
                    if let Some(mode) = crate::app::view::ShowRelations::from_key(value) {
                        self.show_relations = mode;
                    }
                }
                "paper" => {
                    if let Some(paper) = crate::sheet_paper::SheetPaper::from_key(value) {
                        self.sheet_paper = paper;
                    }
                }
                "wheel" => {
                    if let Some(mode) = crate::app::view::WheelMode::from_key(value) {
                        self.wheel.mode = mode;
                    }
                }
                "layerpick" => {
                    if let Some(mode) = crate::layers_ui::LayerOnPick::from_key(value) {
                        self.layer_on_pick = mode;
                    }
                }
                "grid" => self.show_grid = on,
                "axes" => self.show_axes = on,
                "snap" => self.grid_snap = on,
                "guides" => self.smart_guides.on = on,
                "gpoints" => self.smart_guides.points = on,
                "gobjects" => self.smart_guides.objects = on,
                "thin" => self.thin_lines = on,
                "status" => self.status_colors = on,
                "auto" => self.drawing.editor.prefs.auto_relations = on,
                "merge" => self.drawing.editor.prefs.auto_merge = on,
                "ends" => self.drawing.editor.prefs.always_endpoints = on,
                "chainpick" => self.drawing.editor.prefs.pick_chains = on,
                "crops" => self.show_view_crops = on,
                "sheetguides" => self.show_sheet_guides = on,
                "combs" => self.show_combs = on,
                "combscale" => {
                    if let Ok(gain) = value.parse::<f32>()
                        && gain.is_finite()
                    {
                        self.comb_gain = gain.clamp(app::COMB_GAIN.0, app::COMB_GAIN.1);
                    }
                }
                "rscale" => self.round_scale = on,
                "hidden" => self.show_hidden_annotations = on,
                "newfill" => self.drawing.editor.prefs.fill_new_shapes = on,
                "wpoche" => self.drawing.editor.prefs.wall_poche.on = on,
                "wcentre" => self.show_wall_centrelines = on,
                "wthick" => {
                    if let Ok(t) = value.parse::<f64>()
                        && t.is_finite()
                        && t >= 0.0
                    {
                        self.drawing.editor.prefs.wall_thickness = t;
                    }
                }
                "wjust" => {
                    self.drawing.editor.prefs.wall_justify = match value {
                        "l" => drift_core::Justify::Left,
                        "r" => drift_core::Justify::Right,
                        _ => drift_core::Justify::Centre,
                    };
                }
                "wlines" => {
                    if let Some(u) = drift_edit::walls_from_lines::UsedLines::from_key(value) {
                        self.drawing.editor.prefs.wall_lines = u;
                    }
                }
                "tdims" => self.show_temp_dims = on,
                "tdcentre" => {
                    self.drawing.editor.prefs.temp_dims.walls = if on {
                        WallEnds::Centrelines
                    } else {
                        WallEnds::Faces
                    };
                }
                "tdjambs" => {
                    self.drawing.editor.prefs.temp_dims.openings = if on {
                        OpeningEnds::Jambs
                    } else {
                        OpeningEnds::Middle
                    };
                }
                "quickbar" => self.show_quick_bar = on,
                "snapoff" => {
                    if let Ok(bits) = value.parse() {
                        // Grid stays on here: grid snapping is its own switch (grid_snap),
                        // and nothing in the app could turn this one back on.
                        self.drawing.editor.prefs.snap_kinds =
                            drift_geom::SnapKinds::from_off_bits(bits)
                                .with(drift_geom::SnapKind::Grid, true);
                    }
                }
                "fillalone" => {
                    if let Ok(n) = value.parse() {
                        self.drawing.editor.prefs.fill_alone_picks = n;
                    }
                }
                "ai" => self.ai_link = on,
                "aipropose" => self.ai_proposes = on,
                "models" => self.model_views = on,
                "modelfollows" => self.model_by_itself = on,
                "modelunit" => self.model_unit = app::model_ui::unit_of_key(value),
                "railnames" => self.rail_names = on,
                #[cfg(not(target_arch = "wasm32"))]
                "upchk" => self.updates.auto_check = on,
                #[cfg(not(target_arch = "wasm32"))]
                "upskip" => self.updates.skipped = semver::Version::parse(value).ok(),
                _ => {}
            }
        }
        // Perpendicular and tangent snaps had a switch of their own once: off, they stay off.
        // (After the snap pie's kinds, which that switch overruled.)
        if pairs.contains(&("ptsnap", "0")) {
            use drift_geom::SnapKind::{Perpendicular, Tangent};
            let kinds = &mut self.drawing.editor.prefs.snap_kinds;
            *kinds = kinds.with(Perpendicular, false).with(Tangent, false);
        }
    }

    pub(crate) fn restore_session(&mut self, storage: &dyn eframe::Storage) {
        self.restore_session_keeping_in(storage, drift_platform::crash::data_dir());
    }

    /// [`Self::restore_session`], keeping a session that can't be opened in `dir`.
    pub(crate) fn restore_session_keeping_in(
        &mut self,
        storage: &dyn eframe::Storage,
        dir: Option<std::path::PathBuf>,
    ) {
        if let Some(prefs) = storage.get_string(KEY_VIEW) {
            self.apply_view_prefs(&prefs);
        }
        self.new_drawing = app::new_drawing::NewDrawing::load(storage);
        self.start_with_new_rules();
        if let Some(recent) = storage.get_string(KEY_RECENT) {
            self.recent = recent
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(FilePath::from)
                .take(MAX_RECENT)
                .collect();
        }
        // This window's session files: what a window that has gone left behind is taken
        // over, every drawing that was open in it.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(sessions) = self.session_files.dir.clone() {
            let opening = self.session_files.opening.clone();
            match app::session::Window::claim(&sessions, opening.is_none(), opening.as_deref()) {
                Ok(claimed) => {
                    self.session_files.window = Some(claimed.window);
                    self.session_files.left_behind = claimed.others;
                    // The file the window was opened for, as it was left unsaved: it isn't
                    // opened again over it.
                    if claimed.same_file {
                        self.session_files.took_over = opening;
                    }
                    let found = !claimed.restored.is_empty();
                    let mut restored: Vec<String> = Vec::new();
                    // What is said of those that don't come back just as they were kept, and
                    // whether that is a warning.
                    let mut notes: Vec<String> = Vec::new();
                    let mut warn = false;
                    let mut patience = app::session::PATIENCE;
                    for (slot, kept) in claimed.restored {
                        let (kept, note) = self.beside_its_file(kept, &mut patience);
                        let name = kept.name.clone();
                        let file_time = kept.file_time;
                        let path = kept.path.map(|p| p.to_string_lossy().into_owned());
                        // (The first takes the place of the blank drawing Drift starts
                        // with; the rest get tabs of their own.)
                        let beside = !restored.is_empty();
                        let opened = self.restore_text(
                            &kept.text,
                            Some(kept.name),
                            path,
                            kept.dirty,
                            dir.clone(),
                            beside,
                        );
                        match opened {
                            Ok(()) => {
                                self.session_files.attach(self.drawing.id, slot);
                                self.drawing.file.version.time = file_time;
                                restored.push(name);
                                if let Some(note) = note {
                                    warn |= note.warn;
                                    notes.push(note.said);
                                }
                            }
                            // Not kept as a file elsewhere: nothing is written over it.
                            Err(true) => self.session_files.hold(slot),
                            Err(false) => slot.close(),
                        }
                    }
                    if !restored.is_empty() {
                        self.show_drawing(claimed.front.min(restored.len() - 1));
                        // Said, so drawings taken over don't appear unexplained (unless a
                        // note about the last run already says so, or there is something else
                        // to say and they are just as they were).
                        let quiet =
                            self.drawing.editor.out.has_message() || self.status_next.is_some();
                        if self.unrestored.is_none() && !(quiet && notes.is_empty()) {
                            let mut said = match restored.as_slice() {
                                [name] => format!("Restored {name} from your last session"),
                                all => format!(
                                    "Restored {} drawings from your last session",
                                    all.len()
                                ),
                            };
                            if !notes.is_empty() {
                                said += &format!(": {}", notes.join("; "));
                                // (With what opening them had to change, as in `show_opened`.)
                                let info = self.drawing.editor.out.info.take();
                                for more in info.into_iter().chain(self.status_next.take()) {
                                    said += &format!(" · {more}");
                                }
                            }
                            if warn {
                                self.status_error_next = Some(said);
                            } else {
                                self.status_next = Some(said);
                            }
                        }
                    }
                    // The list of what is open is there from the start.
                    self.list_sessions();
                    // Sessions there, none left behind: a new drawing. (None at all: the last
                    // session may be in eframe's storage, from a Drift before session files.)
                    if found || !claimed.first {
                        return;
                    }
                }
                Err(e) => log::error!("no session file ({e}): the session goes in the settings"),
            }
        }
        let Some(text) = storage.get_string(KEY_DOCUMENT).filter(|t| !t.is_empty()) else {
            return;
        };
        let dirty = storage.get_string(KEY_DIRTY).as_deref() == Some("1");
        let name = storage.get_string(KEY_NAME);
        let path = storage.get_string(KEY_PATH);
        let time = storage.get_string(KEY_FILE_TIME);
        match self.restore_text(&text, name, path, dirty, dir, false) {
            Ok(()) => self.drawing.file.version.time = time.and_then(|t| t.parse().ok()),
            Err(hold) => self.hold_session = hold,
        }
    }

    /// Restore a kept session's drawing `text`, named `name`, from `path`: in the place of
    /// the drawing in front, or `beside` the open drawings in a tab of its own. One that
    /// can't be opened is kept as a file in `dir` and said: the error is whether the stored
    /// session must be left alone (it wasn't kept as a file).
    pub(crate) fn restore_text(
        &mut self,
        text: &str,
        name: Option<String>,
        path: Option<String>,
        dirty: bool,
        dir: Option<std::path::PathBuf>,
        beside: bool,
    ) -> Result<(), bool> {
        match read_drawing(text) {
            Ok((doc, meta, _)) => {
                let name = name.unwrap_or_else(|| UNTITLED.into());
                let path = path
                    .filter(|p| !p.is_empty() && cfg!(not(target_arch = "wasm32")))
                    .map(FilePath::from)
                    .filter(|p| is_sketch_file(p));
                // An older build could leave an export's name here (e.g. "Plan.pdf").
                let name = if name.to_ascii_lowercase().ends_with(".drift") {
                    name
                } else {
                    let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                    format!("{stem}.drift")
                };
                if beside {
                    self.open_drawing(doc, name, path, meta, !dirty);
                } else {
                    self.replace_document(doc, name, path, meta, !dirty);
                }
                // A blank drawing kept from last time starts as new ones do now.
                self.kept_blank_restored();
                Ok(())
            }
            Err(e) => Err(self.keep_unrestored(text, &e, dir)),
        }
    }

    /// A new, empty drawing, with the rules, units and logo new drawings start with on this
    /// computer. The app's new drawings start here: File → New and a file imported as a new
    /// drawing. (The example is a drawing of its own, opened as it is. The assistant's
    /// `new_drawing` makes its own, with this computer's rules and the units it asks for.)
    pub(crate) fn new_document(&self) -> Document {
        let mut doc = Document::new();
        doc.set_rules(self.new_rules);
        self.new_drawing.apply(&mut doc);
        self.next_from_new.set(true);
        doc
    }

    /// Give the drawing open now (a new, untouched one) the rules, units and logo new
    /// drawings start with.
    pub(crate) fn start_with_new_rules(&mut self) {
        let clean = !self.is_dirty();
        self.drawing.editor.doc.set_rules(self.new_rules);
        self.new_drawing.apply(&mut self.drawing.editor.doc);
        if clean {
            self.drawing.file.clean_revision = Some(self.drawing.editor.doc.revision());
        }
    }

    /// Put a sketch at the top of the recent files.
    pub(crate) fn remember(&mut self, path: FilePath) {
        if !is_sketch_file(&path) {
            return;
        }
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }

    /// Files the system asked Drift to open while it runs (see [`crate::queue_open`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_queued(&mut self) {
        self.open_waiting(self.open_queue);
        // (Nothing need draw a frame when what a file waits for ends: look again soon.)
        if self.waiting_file.is_some()
            && let Some(ctx) = WAKE.get()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// Open the files in `queue`, one at a time, for as long as one can be taken: the rest
    /// wait there, and the status line says so. (On Windows not for long: see [`crate::hand_off`].)
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_waiting(&mut self, queue: &std::sync::Mutex<Vec<FilePath>>) {
        let mut took = false;
        loop {
            let may = self.may_take_file();
            // (What a picker just closed was answered comes first: it may raise a question.)
            if may && !took && self.files.has_events() {
                return;
            }
            let mut waiting = queue.lock().unwrap_or_else(|e| e.into_inner());
            let Some(next) = waiting.first().cloned() else {
                // (Windows: it waited too long, and the Drift started for it opens it.)
                if let Some(gone) = self.waiting_file.take()
                    && !took
                {
                    self.status_next = Some(format!(
                        "{} opens in a window of its own",
                        drift_platform::file_name(&gone)
                    ));
                }
                return;
            };
            if !may {
                drop(waiting);
                if self.waiting_file.as_ref() != Some(&next) {
                    self.status_next = Some(format!(
                        "{} opens once this is done",
                        drift_platform::file_name(&next)
                    ));
                    self.waiting_file = Some(next);
                }
                return;
            }
            waiting.remove(0);
            took = true;
            drop(waiting);
            self.open_requested(vec![next]);
        }
    }

    /// Whether a file the system asks for can be opened now. Not under a question, which is
    /// about the drawing in front (another one coming to the front would be answered for it),
    /// or a window that acts on that drawing, nor while a file is being picked or read for something, or saved before closing; and
    /// not in a window that is closing, which would take it along.
    #[cfg(not(target_arch = "wasm32"))]
    fn may_take_file(&self) -> bool {
        !self.quit_confirmed
            && !self.modal_open()
            && !self.window_on_front_open()
            && self.after_save.is_none()
            && self.picking.is_none()
            && self.import_as.is_none()
    }

    /// The drawing in front is a new one nothing has been done to yet: the next drawing
    /// opened takes its place instead of a tab of its own.
    fn blank(&self) -> bool {
        // (One an assistant proposes something for is in use.)
        #[cfg(not(target_arch = "wasm32"))]
        if self.drawing.proposal.is_some() {
            return false;
        }
        self.drawing.file.path.is_none()
            && self.drawing.editor.doc.is_empty()
            && self.drawing.editor.history.recorded() == 0
            && !self.is_dirty()
    }

    /// [`Self::blank`], with nothing waiting to open in its place.
    fn untouched(&self) -> bool {
        self.blank() && self.open_path.is_none()
    }

    /// A file was dropped on the window: opened as [`Self::open_file`] does, but a sketch
    /// dropped on a drawing asks first whether it opens or goes into it as a block (#775),
    /// and a drawing Import takes, dropped on a drawing, starts on geometry in it.
    pub(crate) fn drop_file(&mut self, path: FilePath) {
        if is_sketch_file(&path) && !self.untouched() {
            self.dropped = Some(path);
        } else if self.blank() {
            self.open_file(path);
        } else {
            self.open_as(path, app::import_ui::ImportAs::Geometry);
        }
    }

    /// Open files the system asked for, each in a tab of its own (one that is open already
    /// comes to the front instead). One left with unsaved changes by a window that has gone
    /// opens with them, as it does in a window started for it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_requested(&mut self, paths: Vec<FilePath>) {
        for path in paths {
            if self.tab_with_file(&path).is_none() && self.open_left_of(&path) {
                continue;
            }
            self.open_file(path);
        }
    }

    /// Open a file by its path (the command line, the system, a library folder). A drawing
    /// Import takes asks how it comes in, starting on a new drawing, as File → Open does. A
    /// sketch joins the recent files once it has been read.
    pub fn open_file(&mut self, path: FilePath) {
        self.open_as(path, app::import_ui::ImportAs::NewDrawing);
    }

    /// [`Self::open_file`], a drawing Import takes starting on `import_as`.
    fn open_as(&mut self, path: FilePath, import_as: app::import_ui::ImportAs) {
        // The window was opened for this file and took over its unsaved session instead.
        #[cfg(not(target_arch = "wasm32"))]
        if self.session_files.take_over_opening(&path) {
            return;
        }
        if is_sketch_file(&path) {
            self.open_path = Some(path);
            self.request(Pending::OpenPath);
        } else if let Some(said) = path
            .file_name()
            .and_then(|n| app::other_cad::refusal(&n.to_string_lossy(), self.model_views))
        {
            // (Known by its name: a file this big can take a while to read.)
            self.status_error_next = Some(said);
        } else if path
            .file_name()
            .is_some_and(|n| app::import_ui::importable(&n.to_string_lossy()))
        {
            // (A 3D model, while those are off, asks nothing: reading it says how to turn
            // them on.)
            let model = path
                .file_name()
                .is_some_and(|n| drift_io::model::is_model(&n.to_string_lossy()));
            if model && !self.model_views {
                self.status_next = Some(app::model_ui::OFF.into());
                return;
            }
            // (What a picker open now gives is for something else.)
            if self.picking.is_some() || self.files.picker_open() {
                self.status_error_next =
                    Some("Close the file dialog first, then drop the file again".into());
                return;
            }
            self.import_as = Some(import_as);
            self.files.open_path(&path);
        } else {
            // Fonts and hatch patterns go into the open sketch, which stays.
            self.files.open_path(&path);
        }
    }

    /// Read the sketch at `path` to open it; one that is open already comes to the front
    /// without being read again.
    fn open_sketch_path(&mut self, path: &FilePath) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(index) = self.tab_with_file(path) {
            self.show_drawing(index);
            let name = self.drawing.file.name.clone();
            self.status_next = Some(format!("{name} is already open"));
            return;
        }
        self.files.open_path(path);
    }

    /// Closing a drawing or the window was called off (Cancel, or a save that didn't
    /// happen): nothing waits on a save, and every drawing is asked about afresh next time.
    pub(crate) fn stop_closing(&mut self) {
        self.after_save = None;
        self.drawing.discard_at = None;
        self.drawing.changed_save = None;
        for drawing in &mut self.parked {
            drawing.discard_at = None;
            drawing.changed_save = None;
        }
    }

    /// The window was asked to close: with unsaved changes, hold it and ask first.
    pub(crate) fn handle_close(&mut self, ctx: &egui::Context) {
        if cfg!(target_arch = "wasm32") {
            return;
        }
        let asked = ctx.input(|i| i.viewport().close_requested());
        if asked && !self.quit_confirmed {
            // (Each drawing with unsaved changes is asked about in turn, in front.)
            self.request(Pending::Quit);
            if !self.quit_confirmed {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                // Bring the window up so the question is seen.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }
        if self.quit_confirmed && !asked && !self.quit_sent {
            self.quit_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Run `action` now, or ask first if it would discard unsaved changes: closing a
    /// drawing that has some, or the window while any drawing does. The drawing asked about
    /// comes to the front. Closing the window asks about each in turn: every answer comes
    /// back here for the next one.
    pub(crate) fn request(&mut self, action: Pending) {
        // A title block being edited, with changes not on its sheet yet, would go without a
        // word (the drawing itself may be saved): its editor asks, and closing waits.
        let edited = (0..self.drawing_count()).find(|i| {
            self.tab(*i).is_some_and(|d| {
                let goes = match action {
                    Pending::Close(id) => d.id == id,
                    _ => action.closes_window(),
                };
                goes && d.has_unapplied()
            })
        });
        if let Some(index) = edited {
            self.show_drawing(index);
            if let Some(e) = &mut self.drawing.title_block_editor {
                e.ask();
            }
            self.stop_closing();
            // (A question already up was about the drawing that was in front.)
            self.pending = None;
            return;
        }
        let ask = match action {
            Pending::Close(id) => self
                .tab_of(id)
                .filter(|i| self.tab(*i).is_some_and(Drawing::is_dirty)),
            _ if action.closes_window() => self.first_unsaved(),
            _ => None,
        };
        match ask {
            Some(index) => {
                self.show_drawing(index);
                self.pending = Some(action);
            }
            None => self.perform(action),
        }
    }

    pub(crate) fn perform(&mut self, action: Pending) {
        match action {
            Pending::New => {
                self.show_start = !cfg!(test);
                let doc = self.new_document();
                self.open_drawing(doc, UNTITLED.into(), None, Metadata::default(), true);
            }
            Pending::Open => {
                // (Tests hand over their files themselves: no system dialog.)
                #[cfg(not(test))]
                self.files.open(app::import_ui::open_file(self.model_views));
            }
            Pending::Recent(i) => {
                if let Some(path) = self.recent.get(i).cloned() {
                    self.open_sketch_path(&path);
                }
            }
            Pending::OpenPath => {
                if let Some(path) = self.open_path.take() {
                    self.open_sketch_path(&path);
                }
            }
            Pending::Close(id) => self.close_drawing(id),
            Pending::ImportNew => {
                // Made in the next frame (see `import_dialog`), which knows the time.
                if let Some((_, go)) = &mut self.import_new {
                    *go = true;
                }
            }
            Pending::Quit => self.quit_confirmed = true,
            #[cfg(not(target_arch = "wasm32"))]
            Pending::Update => self.install_update_and_quit(),
            Pending::Example => {
                self.open_drawing(
                    demo::mounting_plate(),
                    "Mounting plate.drift".into(),
                    None,
                    Metadata::default(),
                    false,
                );
            }
        }
    }

    fn saved(&mut self) -> drift_io::Saved {
        let mut meta = self.drawing.file.meta.clone();
        meta.generator = Some(format!("Drift {}", drift_platform::VERSION));
        // (Mid block edit, as if it had finished: the edit goes on here, #322.)
        let doc = self.drawing.editor.doc_as_saved().into_owned();
        // (Each linked file where it now is, and from the folder the drawing is saved in.)
        let doc = self.with_link_paths(std::borrow::Cow::Owned(doc));
        drift_io::save_checked(&doc, &meta)
    }

    pub(crate) fn save(&mut self) {
        self.write_file(false, Confirmed::default());
    }

    pub(crate) fn save_as(&mut self) {
        self.write_file(true, Confirmed::default());
    }

    /// Save, or Save As (`as_new`). When that would leave out things from a newer Drift that
    /// this one doesn't know (a record that held them was deleted), or go over a version of the
    /// file that something else has written since it was read or saved here, ask first, unless
    /// that was `confirmed`.
    pub(crate) fn write_file(&mut self, as_new: bool, confirmed: Confirmed) {
        // A value that isn't a number would make the file unreadable: write nothing.
        if let Some(id) = self.drawing.editor.doc.first_non_finite() {
            self.drawing.editor.out.notice = Some(not_saved_non_finite(id));
            self.stop_closing();
            return;
        }
        let saved = self.saved();
        if saved.loses_newer_data && !confirmed.lossy {
            self.drawing.lossy_save = Some(as_new);
            return;
        }
        let file = &self.drawing.file;
        if !as_new
            && !confirmed.changed
            && let Some(path) = file.path.as_deref().filter(|p| is_sketch_file(p))
            && file.version.changed(path)
        {
            self.drawing.changed_save = Some(confirmed.lossy);
            return;
        }
        // The file is this drawing's, whichever is in front once it is written.
        self.save_for = Some(self.drawing.id);
        let bytes = saved.text.into_bytes();
        let version = Version::new(None, &bytes);
        let revision = self.drawing.editor.doc.revision();
        self.drawing.saving = Some((saved.carried, revision, version));
        // Only ever overwrite a sketch file: never an export or an imported drawing.
        match &self.drawing.file.path {
            Some(path) if !as_new && is_sketch_file(path) => self.files.save_to(path, &bytes),
            // (Tests hand over the saved event themselves: no system dialog.)
            #[cfg(test)]
            _ => drop((DRIFT_FILE, bytes)),
            #[cfg(not(test))]
            _ => self
                .files
                .save_as(&self.drawing.file.name, DRIFT_FILE, bytes),
        }
    }

    /// The Blender profiles file's text, or `None` when no block is marked as a profile.
    pub(crate) fn profiles_text(&mut self) -> Option<String> {
        let doc = self.drawing.editor.doc_as_saved();
        drift_io::profiles::write(doc.blocks(), &self.drawing.file.name)
    }

    /// File → Export → Blender profiles: the profiles file, wherever it's wanted.
    pub(crate) fn export_profiles(&mut self) {
        match self.profiles_text() {
            Some(text) => {
                let name = format!("{}.{}", self.file_stem(), drift_io::profiles::EXTENSION);
                self.files.export(
                    &name,
                    crate::app::sheets_ui::PROFILES_FILE,
                    text.into_bytes(),
                );
            }
            None => {
                self.status_next = Some(
                    "No Blender profiles to export: mark a block as one in the Blocks panel or \
                     the Inspector"
                        .into(),
                );
            }
        }
    }

    /// Open the file picker for `what`: the file chosen comes back to be used for that.
    pub(crate) fn pick_file(&mut self, what: Picking) {
        self.picking = Some(what);
        // (Tests hand over their files themselves: no system dialog.)
        #[cfg(not(test))]
        self.files.open(what.file_type());
        #[cfg(test)]
        let _ = what.file_type();
    }

    /// Open the folder picker for `what`.
    pub(crate) fn pick_folder(&mut self, what: FolderFor) {
        self.picking_folder = Some(what);
        // (Tests hand over their folders themselves: no system dialog.)
        #[cfg(not(test))]
        self.files.pick_folder();
    }

    /// Use a file chosen in a picker opened for `what`.
    fn use_picked(
        &mut self,
        what: Picking,
        name: &str,
        path: Option<&std::path::Path>,
        contents: Vec<u8>,
        now: f64,
    ) {
        // (An id means something only in the drawing it was picked in.)
        if let Picking::Underlay { of, .. }
        | Picking::BlockVersion { of, .. }
        | Picking::Relink { of, .. }
        | Picking::Model { of } = what
            && of != self.drawing.id
        {
            let said = format!("{name} wasn't used: another drawing is in front now");
            self.set_status(said, true, now);
            return;
        }
        let done = match what {
            Picking::Logo => self
                .set_logo(&String::from_utf8_lossy(&contents))
                .map(|()| format!("{name} is now the title block logo, for new drawings too")),
            Picking::Font => self.drawing.editor.add_font_file(contents).map(|family| {
                format!("{family} is now kept in this drawing: pick it in a font menu")
            }),
            Picking::Patterns => self
                .import_patterns(&String::from_utf8_lossy(&contents))
                .map(|n| format!("Imported {n} hatch pattern(s) from {name}")),
            Picking::TitleBlock => self.load_title_block(&String::from_utf8_lossy(&contents)),
            Picking::Keynotes => self.import_keynotes(name, &contents),
            Picking::Picture => self.begin_picture(name, &contents),
            Picking::Block => {
                // (It says what it did itself: it may ask which block first.)
                match self.use_block_file(name, path, &contents, now) {
                    Ok(()) => return,
                    Err(e) => Err(e),
                }
            }
            Picking::Underlay { id, .. } => self.replace_underlay_file(id, name, &contents),
            Picking::BlockVersion { id, .. } => {
                // (Likewise: it asks first when something would be lost.)
                match self.read_block_version(id, name, &contents, now) {
                    Ok(()) => return,
                    Err(e) => Err(e),
                }
            }
            Picking::Model { .. } => {
                match self.read_model_update(name, path.map(FilePath::from), &contents) {
                    Ok(()) => return,
                    Err(e) => Err(e),
                }
            }
            Picking::Linked => match self.use_linked_file(name, path, &contents, now) {
                Ok(()) => return,
                Err(e) => Err(e),
            },
            Picking::Relink { id, .. } => match self.relink(id, path, now) {
                Ok(()) => return,
                Err(e) => Err(e),
            },
        };
        match done {
            Ok(said) => self.set_status(said, false, now),
            Err(e) => self.set_status(format!("Could not use {name}: {e}"), true, now),
        }
    }

    pub(crate) fn handle_file_events(&mut self, now: f64) {
        for event in self.files.take_events() {
            match event {
                FileEvent::Opened {
                    name,
                    path,
                    time,
                    contents,
                } => {
                    let lower = name.to_ascii_lowercase();
                    // Chosen in a picker opened for something: used for that.
                    if let Some(what) = self.picking.take() {
                        self.import_as = None;
                        self.use_picked(what, &name, path.as_deref(), contents, now);
                        continue;
                    }
                    // A drawing to import (a PDF by its content, not its name) asks how it
                    // should come in, starting where that was chosen before it was picked,
                    // or (opened with File → Open) on a new drawing.
                    let import_as = self.import_as.take();
                    if contents.starts_with(b"%PDF") || app::import_ui::importable(&name) {
                        let as_ = import_as.unwrap_or(app::import_ui::ImportAs::NewDrawing);
                        self.import_path = path;
                        self.begin_import(&name, contents, Some(as_), now);
                        continue;
                    }
                    // Another program's file, named in the picker: what to export instead.
                    if let Some(said) = app::other_cad::refusal(&name, self.model_views) {
                        self.set_status(said, true, now);
                        continue;
                    }
                    // Dropped fonts and hatch patterns go into the open sketch, by their name.
                    if lower.ends_with(".ttf") || lower.ends_with(".otf") {
                        self.use_picked(Picking::Font, &name, None, contents, now);
                        continue;
                    }
                    if lower.ends_with(".pat") {
                        self.use_picked(Picking::Patterns, &name, None, contents, now);
                        continue;
                    }
                    // A dropped picture (by how it starts or its name) is placed on the
                    // drawing in front.
                    if drift_io::picture::is_picture(&contents)
                        || drift_io::picture::is_picture_name(&name)
                    {
                        self.use_picked(Picking::Picture, &name, None, contents, now);
                        continue;
                    }
                    // A drawing that is open already comes to the front as it is.
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(index) = path.as_deref().and_then(|p| self.tab_with_file(p)) {
                        self.show_drawing(index);
                        self.set_status(format!("{name} is already open"), false, now);
                        continue;
                    }
                    let version = Version::new(time, &contents);
                    let text = String::from_utf8_lossy(&contents);
                    let started = web_time::Instant::now();
                    match read_drawing(&text) {
                        Ok((doc, meta, dropped)) => {
                            log::info!(
                                "opened {name}: {} KB in {} ms",
                                contents.len() / 1024,
                                started.elapsed().as_millis()
                            );
                            let status = if dropped.is_empty() {
                                format!("Opened {name}")
                            } else {
                                format!(
                                    "Opened {name}, leaving out what no longer applies: {}. Save \
                                     to keep it that way",
                                    dropped.join(", ")
                                )
                            };
                            let opened = OpenedDrawing {
                                doc,
                                name,
                                path,
                                meta,
                                version,
                                status: (status, !dropped.is_empty()),
                            };
                            let (status, warn) = opened.status.clone();
                            self.set_status(status, warn, now);
                            self.show_opened(opened);
                        }
                        Err(e) => {
                            // (Another kind of file altogether: what is wrong with it as a
                            // drawing says nothing.)
                            let said = app::other_cad::unknown(&name)
                                .unwrap_or_else(|| format!("Could not open {name}: {e}"));
                            self.set_status(said, true, now);
                        }
                    }
                }
                FileEvent::Saved { name, path } => {
                    #[cfg(not(target_arch = "wasm32"))]
                    self.block_folders.rescan();
                    if let Some(p) = &path {
                        self.remember(p.clone());
                    }
                    // The file is of the drawing it was written from, which may not be the
                    // one in front any more (and may have been closed since).
                    let id = self.save_for.take().unwrap_or(self.drawing.id);
                    let Some(drawing) = self.drawing_mut(id) else {
                        self.set_status(format!("Saved {name}"), false, now);
                        continue;
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    let profiles = match path.as_deref().filter(|p| is_sketch_file(p)) {
                        Some(p) => drawing.save_for_blender(p),
                        None => Ok(String::new()),
                    };
                    #[cfg(target_arch = "wasm32")]
                    let profiles: Result<String, String> = Ok(String::new());
                    drawing.file.name = name.clone();
                    let was_at = drawing.file.path.clone();
                    if path.is_some() {
                        drawing.file.path = path;
                    }
                    // What was written: edits made while Save As's picker was open stay
                    // unsaved.
                    let now_at = drawing.editor.doc.revision();
                    let mut written = now_at;
                    if let Some((carried, revision, version)) = drawing.saving.take() {
                        let path = drawing.file.path.as_deref();
                        drawing.file.version = Version {
                            time: path.and_then(drift_platform::version::file_time),
                            ..version
                        };
                        // The next save compares with this file.
                        drawing.file.meta.carried = carried;
                        written = revision;
                    }
                    drawing.file.clean_revision = Some(written);
                    match profiles {
                        Ok(more) => self.set_status(format!("Saved {name}{more}"), false, now),
                        Err(more) => self.set_status(format!("Saved {name}{more}"), true, now),
                    }
                    // Saved from the unsaved-changes prompt: carry on with what was asked
                    // (closing the window, with the next unsaved drawing).
                    if let Some((action, revision)) = self.after_save.take()
                        && revision == now_at
                    {
                        self.request(action);
                    } else if id == self.drawing.id
                        && written == now_at
                        && self.links_said_from(was_at.as_deref())
                    {
                        // Saved in another folder: its linked files are said from the old
                        // one in what was written, so it is written once more.
                        let confirmed = Confirmed {
                            lossy: true,
                            changed: true,
                        };
                        self.write_file(false, confirmed);
                    }
                }
                FileEvent::Exported { name } => {
                    let said = match self.export_note.take() {
                        Some(note) => format!("Exported {name}. {note}"),
                        None => format!("Exported {name}"),
                    };
                    self.set_status(said, false, now);
                    #[cfg(not(target_arch = "wasm32"))]
                    self.block_folders.rescan();
                }
                FileEvent::Shown { name } => {
                    self.set_status(format!("Opened {name} in the system viewer"), false, now);
                }
                FileEvent::Folder(path) => match self.picking_folder.take() {
                    #[cfg(not(target_arch = "wasm32"))]
                    Some(FolderFor::Library) => self.export_library(&path, now),
                    #[cfg(not(target_arch = "wasm32"))]
                    Some(FolderFor::Blocks) => self.block_folders.add(path),
                    #[cfg(not(target_arch = "wasm32"))]
                    Some(FolderFor::Set) => self.put_file_set(path, now),
                    #[cfg(target_arch = "wasm32")]
                    Some(FolderFor::Library) => drop(path),
                    None => {}
                },
                #[cfg(not(target_arch = "wasm32"))]
                FileEvent::Program(path) => self.choose_blender(&path),
                #[cfg(target_arch = "wasm32")]
                FileEvent::Program(_) => {}
                FileEvent::Failed(message) => {
                    // (A file that was to be picked for something couldn't be read.)
                    self.picking = None;
                    if self.picking_folder.take().is_some() {
                        self.file_set = None;
                    }
                    self.import_as = None;
                    self.export_note = None;
                    // A save that failed closes nothing.
                    self.stop_closing();
                    // A recent file that has gone is dropped from the list.
                    self.recent.retain(|p| p.exists());
                    self.set_status(message, true, now);
                }
                FileEvent::Cancelled => {
                    // What the picked file was to be for goes with it.
                    self.import_as = None;
                    self.export_note = None;
                    self.picking = None;
                    if self.picking_folder.take().is_some() {
                        self.file_set = None;
                    }
                    // Save was the answer to "Save changes?" and its picker was closed:
                    // nothing is closed after all, and what was answered is asked again.
                    self.stop_closing();
                }
            }
        }
    }

    /// Show a drawing that was read, in front.
    fn show_opened(&mut self, o: OpenedDrawing) {
        if let Some(p) = &o.path {
            self.remember(p.clone());
        }
        self.open_drawing(o.doc, o.name, o.path, o.meta, true);
        self.drawing.file.version = o.version;
        // What opening it had to change is said after what the file lost, not in its place.
        // (`status_next` is set where an old drawing takes Drift's rules.)
        let info = self.drawing.editor.out.info.take();
        let more: Vec<String> = info.into_iter().chain(self.status_next.take()).collect();
        if !more.is_empty() {
            let lost = o.status.1.then_some(o.status.0);
            let all: Vec<String> = lost.into_iter().chain(more).collect();
            self.status_next = Some(all.join(" · "));
        }
    }

    /// Add the patterns in a `.pat` file to the document (replacing same-named ones).
    /// Make an SVG the title blocks' logo (one undo step), if it can be read.
    pub(crate) fn set_logo(&mut self, svg: &str) -> Result<(), String> {
        drift_draft::logo::parse(svg)?;
        let had = self.drawing.editor.doc.logo() == svg;
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_logo(svg.to_owned());
        self.drawing.editor.commit("Title block logo");
        // New drawings start with it too (#429).
        self.new_drawing.choose_logo(svg, had);
        Ok(())
    }

    pub(crate) fn import_patterns(&mut self, text: &str) -> Result<usize, String> {
        let new = drift_draft::parse_pat(text)?;
        if new.is_empty() {
            return Err("no patterns found".into());
        }
        let mut all =
            drift_draft::parse_pat(self.drawing.editor.doc.custom_patterns()).unwrap_or_default();
        all.retain(|p| !new.iter().any(|n| n.name.eq_ignore_ascii_case(&p.name)));
        let count = new.len();
        all.extend(new);
        self.drawing.editor.doc.begin();
        self.drawing
            .editor
            .doc
            .set_custom_patterns(drift_draft::to_pat(&all));
        self.drawing.editor.commit("Import hatch patterns");
        Ok(count)
    }

    /// Remove an imported pattern (fills using it fall back to a tint until re-imported).
    pub(crate) fn remove_pattern(&mut self, name: &str) {
        let mut all =
            drift_draft::parse_pat(self.drawing.editor.doc.custom_patterns()).unwrap_or_default();
        all.retain(|p| p.name != name);
        let text = if all.is_empty() {
            String::new()
        } else {
            drift_draft::to_pat(&all)
        };
        self.drawing.editor.doc.begin();
        self.drawing.editor.doc.set_custom_patterns(text);
        self.drawing.editor.commit("Remove hatch pattern");
    }

    pub(crate) fn set_status(&mut self, text: String, error: bool, now: f64) {
        let until = now + if error { 12.0 } else { 4.0 };
        if error {
            log::warn!("{text}");
        }
        self.status = Some(Status { text, error, until });
    }

    /// The View menu's switches, with what the status bar says when each is turned on or
    /// off.
    fn view_flags(&self) -> [(bool, &'static str, &'static str); VIEW_FLAGS] {
        [
            (self.grid_and_axes().0, "Grid shown", "Grid hidden"),
            (
                self.grid_and_axes().1,
                "Origin axes shown",
                "Origin axes hidden",
            ),
            (
                self.grid_snap,
                "Snapping to the grid",
                "Not snapping to the grid",
            ),
            (self.thin_lines, "Thin lines", "Lines at their weights"),
            (
                self.status_colors,
                "Curves colored by constraint status",
                "Curves in their own and their layers' colors",
            ),
            (
                self.drawing.editor.prefs.always_endpoints,
                "End points always shown",
                "End points shown on hovered and picked curves",
            ),
            (
                self.show_dimensions,
                "Dimensions and notes shown",
                "Dimensions and notes hidden (Alt+D shows them)",
            ),
            (
                self.show_hidden_annotations,
                "Hidden things shown, faded",
                "Hidden things not shown",
            ),
            (
                self.show_combs,
                "Curvature combs shown",
                "Curvature combs hidden",
            ),
            (
                self.show_view_crops,
                "View crops shown",
                "View crops hidden",
            ),
            (
                self.show_sheet_guides,
                "Sheet guides shown",
                "Sheet guides hidden",
            ),
            (
                self.drawing.params.show_free,
                "Free directions shown",
                "Free directions hidden",
            ),
        ]
    }

    /// Say in the status bar which View switch just changed.
    pub(crate) fn announce_view_changes(&mut self, now: f64) {
        let flags = self.view_flags();
        let values = flags.map(|(on, _, _)| on);
        // (Going into a view on a sheet, or out, changes none: it has switches of its own.)
        let inside = self.in_view();
        if let Some((was_inside, seen)) = self.view_seen
            && was_inside == inside
            && let Some(changed) = (0..VIEW_FLAGS).find(|&i| seen[i] != values[i])
        {
            let (on, shown, hidden) = flags[changed];
            self.set_status(if on { shown } else { hidden }.into(), false, now);
        }
        self.view_seen = Some((inside, values));
        // (Relations have three states, each with its own words.)
        let relations = self.show_relations;
        if self.relations_seen.is_some_and(|seen| seen != relations) {
            self.set_status(relations.status().into(), false, now);
        }
        self.relations_seen = Some(relations);
    }

    /// Abort the active tool's operation in progress, keeping the selection.
    /// True if the document shows imperial units (for grid steps).
    pub(crate) fn imperial(&self) -> bool {
        !self.drawing.editor.doc.units().length.is_metric()
    }

    pub(crate) fn abort_operation(&mut self) {
        // A sheet annotation being dragged goes back first: its drag holds a step open, and
        // an undo, a redo or a change of tool inside it would end up in that step.
        self.cancel_sheet_annotation_drag();
        self.cancel_note_drag();
        self.drawing.picking_from = None;
        if self.tool.is_busy() {
            self.tool_cancel();
        }
    }

    pub(crate) fn set_tool(&mut self, kind: ToolKind) {
        // Another tool gives up a view being drawn for a sheet.
        if kind != ToolKind::View {
            self.drawing.add_view_on = None;
        }
        // As any tool does a detail being called out, or a line being drawn on the paper.
        self.drawing.view.detail_draft = None;
        self.drawing.view.paper_draw = None;
        self.drawing.view.keynote_tool = None;
        self.drawing.picking_from = None;
        self.drawing.editor.repick_room = None;
        // On a sheet the Note, Dimension and Measure tools work on the paper (#432, #694).
        // A tool picked there by its key, the rail, a menu or the palette never gets here
        // unless it does (`tool_on_sheet`), nor does one a panel starts for the model
        // (`model_tool_refused_on_sheet`); what is left is a file just brought in, to
        // calibrate in the model.
        let on_paper = matches!(
            kind,
            ToolKind::Select | ToolKind::Note | ToolKind::Dimension | ToolKind::Measure
        );
        if self.drawing.view.sheet_preview && !on_paper {
            self.show_sheet(None);
            self.status_next = Some("Back in the model to draw".to_owned());
        }
        if self.tool.kind() != kind {
            self.abort_operation();
            self.drawing.typing = None;
            self.drawing.guide_sources.clear();
            self.drawing.editor.highlight.clear();
            self.tool = kind.create();
            self.drawing.editor.pick_cycle.reset();
            self.drawing.editor.hovered = None;
            self.drawing.editor.forget_chain_hover();
            self.drawing.editor.reach = None;
            self.drawing.editor.hovered_fill = None;
        }
    }

    pub(crate) fn undo(&mut self) {
        self.abort_operation();
        self.step_history(true);
    }

    pub(crate) fn redo(&mut self) {
        self.abort_operation();
        self.step_history(false);
    }

    pub(crate) fn set_selection_style(&mut self, style: LineKind) {
        let ed = &mut self.drawing.editor;
        let ids: Vec<_> = ed
            .selection
            .iter()
            .copied()
            .filter(|id| ed.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        ed.doc.begin();
        for id in ids {
            ed.doc.set_style(id, style);
        }
        ed.commit("Change style");
    }
}
