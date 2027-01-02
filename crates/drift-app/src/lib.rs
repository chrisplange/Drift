//! Drift application shell: UI chrome, canvas interaction, files and the GPU canvas callback.
//!
//! The same [`DriftApp`] runs natively and in the browser via eframe. Editing logic lives in
//! [`editor`] and [`tools`], which don't depend on egui.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

pub mod agent;
mod anno_crowding;
#[cfg(test)]
mod anno_scale_tests;
mod annotations;
mod app;
mod cad_dims;
mod canvas;
mod colour;
mod commands;
/// The UI control channel (`--control PORT`): scripts drive the interface for demo footage.
#[cfg(not(target_arch = "wasm32"))]
pub mod control;
#[cfg(test)]
mod corpus_build;
mod dim_crop;
mod dim_merge;
mod dock;
#[cfg(test)]
mod edit_session_tests;
#[cfg(test)]
mod export_crop_tests;
mod flags;
pub mod fonts;
/// Files opened while Drift runs go to the running one (Windows).
#[cfg(not(target_arch = "wasm32"))]
pub mod hand_off;
mod heads;
mod icons;
mod keymap;
mod layers_ui;
pub(crate) mod links;
#[cfg(test)]
mod mem_tests;
mod motion;
mod notes;
pub mod output;
mod overlay;
mod parameters;
#[cfg(test)]
mod perf_big;
#[cfg(test)]
mod perf_tests;
mod picks;
mod scale_bar;
mod sheet_clouds;
mod sheet_lines;
mod sheet_notes;
mod sheet_paper;
mod sheet_symbols;
mod sheet_tables;
mod soak;
#[cfg(test)]
mod test_gpu;
mod theme;
#[cfg(test)]
mod ui_tests;
#[cfg(not(target_arch = "wasm32"))]
mod update;
#[cfg(test)]
mod walls_from_lines_gallery;
#[cfg(test)]
mod walls_gallery;
mod zoom_ease;

use std::f64::consts::TAU;

use drift_core::{
    Bounds, Constraint, ConstraintId, DVec2, Document, Kind, LineKind, Shape, Units, demo,
};
use drift_geom::SnapOptions;
use drift_io::Metadata;
use drift_platform::version::Version;
use drift_platform::{FileEvent, FilePath, FileType, Files};
use drift_render::Camera;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers as EguiModifiers, PointerButton};

use drift_edit::prefs::KEY_VIEW;
use drift_edit::{checker, clipboard, fills, frame_items, library, texts};

use crate::annotations::{AnnotationColors, AnnotationState, DimLayout, GlyphKind};
use crate::canvas::CanvasPainter;
use crate::overlay::{OverlayColors, ScreenMap};
use drift_edit::editor::{EditPrefs, Editor, GuideKind, Pointer};
use drift_edit::tools::{Axis, Input, Modifiers, Overlay, Tool, ToolKey, ToolKind};

/// The steps angle snapping offers, in degrees.
pub(crate) const ANGLE_STEPS: [f64; 4] = [1.0, 5.0, 15.0, 45.0];

/// Zoom factor per logical point of scroll.
const SCROLL_ZOOM_SPEED: f64 = 0.0015;
/// Margin left around geometry when zooming to fit, in logical points.
const FIT_MARGIN: f64 = 40.0;
/// Pick and snap radius, in logical points.
const PICK_RADIUS: f64 = 8.0;
/// Seconds within which a second click makes a double-click with the select tool: half a
/// second (egui's own 0.3 s is quicker than most people double-click; Windows uses 0.5 s).
/// Slower clicks on one spot pick the next thing under the pointer (user, 2026-11-12).
const SELECT_DOUBLE_CLICK: f64 = 0.5;
/// The same with the drawing tools (Line, Wall, Tangent arc and the rest): egui's 0.3 s, so
/// two quick clicks on one spot don't finish or reset them.
const DRAW_DOUBLE_CLICK: f64 = 0.3;

/// Seconds within which a second click makes a double-click with `tool`.
fn double_click_delay(tool: ToolKind) -> f64 {
    if tool == ToolKind::Select {
        SELECT_DOUBLE_CLICK
    } else {
        DRAW_DOUBLE_CLICK
    }
}

/// Give egui the double-click time of `tool` when the tool has changed since the last call
/// (only then, so a time set otherwise in between, as the UI tests do, holds meanwhile).
fn sync_double_click(ctx: &egui::Context, tool: ToolKind) {
    let id = egui::Id::new("drift-double-click-tool");
    if ctx.data(|d| d.get_temp::<ToolKind>(id)) == Some(tool) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, tool));
    ctx.options_mut(|o| o.input_options.max_double_click_delay = double_click_delay(tool));
}
/// A picked shape's status line says how to edit its fill on its own until its fill has
/// been picked alone this many times.
const FILL_ALONE_HINTS: u32 = 3;
/// Below this window width the properties panel is hidden and the toolbar is compact.
const WIDE_LAYOUT: f32 = 760.0;
/// What an empty document shows.
const EMPTY_VIEW: Bounds = Bounds {
    min: DVec2::new(-100.0, -60.0),
    max: DVec2::new(100.0, 60.0),
};
/// What Save As writes (File → Open takes these and every importable drawing).
const DRIFT_FILE: FileType = FileType {
    name: "Drift sketch",
    extensions: &[drift_io::EXTENSION],
};
pub(crate) const FONT_FILE: FileType = FileType {
    name: "Font",
    extensions: &["ttf", "otf"],
};

const PAT_FILE: FileType = FileType {
    name: "Hatch patterns",
    extensions: &["pat"],
};
const UNTITLED: &str = "Untitled.drift";

// Session-restore keys in eframe's storage (a file natively, localStorage on the web).
const KEY_DOCUMENT: &str = "drift.document";
const KEY_NAME: &str = "drift.name";
const KEY_PATH: &str = "drift.path";
/// Which version of the file it is of (see `drift_platform::version`).
const KEY_FILE_TIME: &str = "drift.file_time";
const KEY_DIRTY: &str = "drift.dirty";
/// Recently opened or saved sketches, one path per line, newest first.
const KEY_RECENT: &str = "drift.recent";
/// Which dark look (Midnight or Obsidian) is chosen.
const KEY_DARK_LOOK: &str = "drift.dark_look";
/// Preferences → Interface → Animate solves ("1" or "0").
const KEY_ANIMATE_SOLVES: &str = "drift.animate_solves";
/// Preferences → Editing → G picks a base point first ("1" or "0").
const KEY_G_BASE_POINT: &str = "drift.g_base_point";
/// Preferences → Editing → Show where a move, rotate or scale began ("1" or "0").
const KEY_SHOW_BEGAN: &str = "drift.show_began";
/// Preferences → Editing → Simplify files as they are imported ("1" or "0"; on unless "0").
const KEY_SIMPLIFY_IMPORTS: &str = "drift.simplify_imports";
/// Preferences → Input → Shift+right-click sets the coordinate base ("1" or "0").
const KEY_SHIFT_CLICK_BASE: &str = "drift.shift_click_base";
/// Preferences → Editing → Arrow keys nudge by: "grid", or a length typed with its units
/// (empty: 1/16" or 1 mm) (#693).
const KEY_NUDGE: &str = "drift.nudge";
/// The Blocks tab's ⋯ menu → Thumbnails: "s", "m" or "l" (small, unless it says another).
const KEY_BLOCK_TILES: &str = "drift.block_tiles";
/// How many recent files are remembered.
const MAX_RECENT: usize = 10;

/// The open file and whether it has unsaved changes.
#[derive(Default)]
struct FileState {
    name: String,
    path: Option<FilePath>,
    // Kept for saving.
    meta: Metadata,
    /// Document revision at the last save or load. `None` means never saved.
    clean_revision: Option<u64>,
    /// Which version of its file the drawing comes from: as it was last read or written here.
    version: Version,
}

/// An action that may have to ask about unsaved changes first: closing a drawing or the
/// window does. The rest open a drawing in a tab of its own, which loses nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    New,
    Open,
    Example,
    /// Open the nth recent file.
    Recent(usize),
    /// Open a sketch by its path (`open_path`): dropped, or named on the command line.
    OpenPath,
    /// Make a new drawing from the import waiting in `import_new`.
    ImportNew,
    /// Close the window.
    Quit,
    /// Close the window and install the downloaded update.
    #[cfg(not(target_arch = "wasm32"))]
    Update,
    /// Close the drawing with this id (its tab).
    Close(u64),
}

impl Pending {
    /// Whether it closes the window, and so every open drawing.
    fn closes_window(self) -> bool {
        match self {
            Pending::Quit => true,
            #[cfg(not(target_arch = "wasm32"))]
            Pending::Update => true,
            _ => false,
        }
    }
}

/// A drawing that was read from a file, about to be shown.
struct OpenedDrawing {
    doc: Document,
    name: String,
    path: Option<FilePath>,
    meta: Metadata,
    /// What the status line says once it's shown.
    status: (String, bool),
    /// Which version of its file was read.
    version: Version,
}

/// The prompt for a dimension that would over-define the sketch (#244): what would drive,
/// and the driving dimensions that could turn driven to let it, nearest first.
struct SwapPrompt {
    adding: drift_edit::editor::Swap,
    placement: Option<DVec2>,
    /// Found once, when the prompt opened (each is a trial analysis).
    candidates: Vec<ConstraintId>,
    /// Which of `candidates` turns driven.
    pick: usize,
}

/// A dimension value being edited in place on the canvas.
struct DimensionEdit {
    id: ConstraintId,
    text: String,
    /// Focus (and select all) on the next frame.
    focus: bool,
    /// With the text around the value (before, after, the chips): when a dimension is
    /// opened to edit it, not when it opens just placed (where it would cover the next pick
    /// of a chain).
    extras: bool,
    /// Where it is opened on a sheet (screen), for a driving dimension edited there (#426);
    /// `None` on the canvas, where it sits on the dimension's label.
    at: Option<egui::Pos2>,
}

/// Numbers being typed into the active drawing tool.
struct Typing {
    fields: &'static [&'static str],
    values: [String; 2],
    active: usize,
}

impl Typing {
    fn new(fields: &'static [&'static str]) -> Self {
        Self {
            fields,
            values: Default::default(),
            active: 0,
        }
    }

    /// Each field's typed text evaluated with the document's variables and units: the value,
    /// and the expression text if it uses variables (so created dimensions can link to it).
    fn evaluate(&self, editor: &Editor) -> [FieldResult; 2] {
        [0, 1].map(|i| {
            let text = self.values[i].trim();
            if text.is_empty() || i >= self.fields.len() {
                return Ok(None);
            }
            editor
                .evaluate_text(text, field_kind(self.fields[i]))
                .map(|e| Some((e.value, (!e.references.is_empty()).then_some(e.text))))
                .map_err(|e| e.to_string())
        })
    }

    fn parsed(&self, editor: &Editor) -> [Option<f64>; 2] {
        self.evaluate(editor)
            .map(|r| r.ok().flatten().map(|(v, _)| v))
    }

    fn expressions(&self, editor: &Editor) -> [Option<String>; 2] {
        self.evaluate(editor)
            .map(|r| r.ok().flatten().and_then(|(_, e)| e))
    }
}

/// A typed field's value and its expression text if it uses variables; `None` if empty.
type FieldResult = Result<Option<(f64, Option<String>)>, String>;

/// The kind of value a typed field takes.
fn field_kind(label: &str) -> Kind {
    match label {
        "Angle" | "Sweep" => Kind::Angle,
        "Factor" => Kind::Number,
        _ => Kind::Length,
    }
}

struct Status {
    text: String,
    error: bool,
    until: f64,
}

/// One open drawing: its editor (the document, its undo history and caches), its file,
/// everything picked, typed into, dragged or shown of it, and the canvas view onto it.
/// Everything here belongs to one drawing; a new field of that kind goes here, not on
/// [`DriftApp`]. Preferences and view switches stay on the app.
///
/// Made by [`Drawing::new`], which takes everything but the editor and the file from
/// `Default`: a new field needs no line there.
/// What the last Simplify changed, as it was (#918): drawn over the drawing, so whatever
/// differs can be seen, until the drawing changes again.
struct SimplifiedFrom {
    /// The undo history as the Simplify left it: the drawing is as it left it for as long
    /// as the history reads the same. (Fills that follow an edit a frame later are part of
    /// the same step, and don't change it.)
    mark: app::simplify_ui::Mark,
    before: Vec<drift_core::Shape>,
    /// Put out of sight (Show original geometry).
    hidden: bool,
    /// `before` by pass, and when (egui's clock) the passes began to land one after the
    /// other on the canvas: a file just imported is shown being cleaned up. None: shown
    /// all at once.
    stages: Vec<(drift_geom::simplify::Pass, Vec<drift_core::Shape>)>,
    /// The passes are to land one after the other, and when the first began to: at the
    /// first frame the canvas showed them with nothing over it (set while painting), not
    /// when the file was read, which may have been seconds before anything was drawn.
    landing: bool,
    landing_from: std::cell::Cell<Option<f64>>,
}

#[derive(Default)]
struct Drawing {
    /// See [`SimplifiedFrom`].
    simplified_from: Option<SimplifiedFrom>,
    /// The Simplify review panel, while it is open (see `app::simplify_ui`).
    simplify_review: Option<app::simplify_ui::Review>,
    /// What an assistant proposes to change, waiting for the user's answer.
    #[cfg(not(target_arch = "wasm32"))]
    proposal: Option<app::proposal_ui::Proposal>,
    /// The Reduce to outline panel, while it is open (see `app::simplify_ui`).
    outline_review: Option<app::simplify_ui::OutlineReview>,
    /// Which of the open drawings this is: a number no other drawing gets while Drift runs.
    /// What finishes later (a save being written) finds its drawing by it, wherever that
    /// drawing is among the tabs by then.
    id: u64,
    editor: Editor,
    file: FileState,
    /// Whether it was started as a new drawing (File → New, an import as a new drawing, the
    /// blank one at start), not opened or restored: only such a drawing, while nothing has
    /// been done to it, follows a change to what new drawings start with.
    from_new: bool,
    /// Closing Drift, "Don't save" was the answer for this drawing as it was at this
    /// document revision: it isn't asked about again while the others are.
    discard_at: Option<u64>,
    /// Since when it has been in a tab behind (egui's time), and whether it has let go of
    /// its big caches since (see [`Drawing::rest`]).
    behind_since: Option<f64>,
    rested: bool,
    /// The files for Blender beside the drawing, kept up to date as it changes.
    blender: app::blender_link::LiveFiles,
    /// The files its blocks follow, as seen since it was opened here.
    links: app::linked_files::Links,
    /// The model that comes back from Blender.
    #[cfg(not(target_arch = "wasm32"))]
    model_follow: app::model_follow::ModelFollow,
    /// The files of its imported models, looked at as they change.
    #[cfg(not(target_arch = "wasm32"))]
    model_watch: app::model_watch::ModelWatch,
    /// Saving would leave out things from a newer Drift: the prompt asking first is up, for
    /// Save As (`true`) or Save.
    lossy_save: Option<bool>,
    /// Saving would go over a version of the file that something else has written since: the
    /// prompt asking first is up. Whether [`Self::lossy_save`]'s was answered with "Save
    /// anyway" before it.
    changed_save: Option<bool>,
    /// What the drawing carries from a newer Drift once the save in progress is written, what
    /// the file holds then (its time still to come) and the document revision that was written:
    /// edits made while Save As's picker was open aren't in the file, so they stay unsaved.
    saving: Option<(drift_io::Carried, u64, Version)>,
    /// The hint that the drawing scale leaves its annotations too small to read was closed
    /// (or acted on): it isn't shown again for this drawing.
    scale_hint_closed: bool,
    /// [`DriftApp::scale_too_small`]'s answer and what it was for (the drawing's make-up,
    /// its scale, the View switches and the canvas size): it walks the whole drawing.
    scale_hint_seen: Option<([u64; 5], bool)>,
    /// The revision open in Drawing settings.
    open_issue: Option<drift_core::IssueId>,
    /// The named style open there.
    open_style: Option<drift_core::StyleId>,
    /// The layer whose look in a view is open in that view's Inspector.
    open_look: Option<(app::view_templates_ui::LookOf, drift_core::LayerId)>,
    /// The thing whose look in a view is open in that view's Inspector.
    open_thing: Option<(drift_core::ViewId, drift_core::ViewThing)>,
    /// The view template open in Drawing settings.
    open_template: Option<drift_core::ViewTemplateId>,
    /// The title block master open in Drawing settings.
    open_master: Option<drift_core::SheetMasterId>,
    /// The style a value of is being typed or dragged there, as it was when that began.
    style_run: Option<drift_edit::named_styles::StyleRun>,
    /// Text being typed into dimension value fields.
    dimension_text: std::collections::HashMap<ConstraintId, String>,
    /// A dimension field to focus next frame (e.g. right after creating the dimension).
    focus_dimension: Option<ConstraintId>,
    /// A relation or dimension picked on the canvas (Delete removes it).
    selected_constraint: Option<ConstraintId>,
    /// The conflicting relations the status bar's pill picked, and the selection it made for
    /// them (#305): their rows in the Relations list show picked while that selection stands.
    picked_relations: Option<(
        Vec<ConstraintId>,
        std::collections::BTreeSet<drift_core::EntityId>,
    )>,
    hovered_constraint: Option<ConstraintId>,
    /// "Why won't this move?" (#513): what holds the geometry asked about, while shown.
    why_held: Option<crate::app::why_ui::WhyHeld>,
    /// A dimension being dragged by its label or (`true`) its dimension line, and the grab
    /// offset from the label or the line's place (world units).
    label_drag: Option<(ConstraintId, DVec2, bool)>,
    /// An array row's dimension being dragged, and where on it the pointer took it.
    array_dim_drag: Option<(drift_core::PropertyDimId, DVec2)>,
    /// Dimensions moved with the one dragged by its line (#782): it first, then the others
    /// picked with it, each with its label offset (world mm) when the drag began.
    row_drag: Vec<(ConstraintId, DVec2)>,
    /// The start of a dimension's extension line being dragged: the dimension and its end.
    ext_drag: Option<(ConstraintId, usize)>,
    /// While a label is dragged: the dimension it snapped level with (a guide, world).
    dim_guide: Option<[DVec2; 2]>,
    dimension_edit: Option<DimensionEdit>,
    /// The over-defining dimension prompt, while it is up.
    swap_prompt: Option<SwapPrompt>,
    /// A property dimension (a wall's thickness, a picked opening's offset) being typed
    /// into: its text, and whether to focus it on the next frame.
    property_edit: Option<(drift_core::PropertyDimId, String, bool)>,
    typing: Option<Typing>,
    /// The points smart guides start from.
    guide_sources: drift_edit::guides::GuideSources,
    /// What X and Y follow (Set as coordinate base), for this session; none: global coordinates.
    coordinate_base: Option<drift_edit::tools::CoordinateBase>,
    /// The Parameters tab's state.
    params: parameters::ParamUi,
    /// Layer names being edited in the Layers tab.
    layer_names: std::collections::HashMap<drift_core::LayerId, String>,
    /// The Layers panel's layers and curve counts, kept until the drawing changes.
    layer_counts: crate::layers_ui::LayerCounts,
    /// The drawing's colours offered in every colour picker, made while one is open.
    document_colours: crate::layers_ui::DocumentColours,
    /// What the Inspector shows for the picks that depends only on them and the drawing's
    /// make-up, kept while neither changes.
    pick_memo: app::panels::PickMemo,
    /// Whether what is picked can be combined, as last found.
    combine_memo: app::combine_ui::CombineMemo,
    /// Whether the picks can be distributed, and the Distribute window.
    distribute: app::distribute_ui::DistributeUi,
    grid_ui: app::grid_ui::GridUi,
    /// The level or coordinates whose point to measure from the next click picks.
    picking_from: Option<drift_core::AnnotationId>,
    /// The Find and replace window.
    find: app::find_replace::FindUi,
    /// Match properties in hand: the look the notes and dimensions clicked next are given.
    matching: Option<app::match_props::Matching>,
    /// A layer row being dragged to a new place in the order.
    layer_drag: Option<drift_core::LayerId>,
    /// The layer whose name is being edited.
    renaming_layer: Option<drift_core::LayerId>,
    /// The Layers panel's filter, isolated layer and row heights.
    layer_list: layers_ui::LayerList,
    /// Fill tessellations, kept while the document is unchanged.
    fill_meshes: fills::MeshCache,
    /// The sketch's items for the canvas, kept from frame to frame.
    sketch_items: frame_items::ItemsCache,
    /// An annotation label being dragged, and the grab offset (world units).
    note_drag: Option<(drift_core::AnnotationId, DVec2)>,
    /// A part of a mark dragged on its own (a grid line's bubble).
    mark_drag: Option<app::mark_grips::MarkDrag>,
    /// A picked note's leader (its index), a grip of the picked note being dragged, and a note
    /// waiting for a click to say what a new leader points to.
    selected_leader: Option<(drift_core::AnnotationId, usize)>,
    /// The message that a click or box hit only kinds the Selection filter leaves out (#496):
    /// while it shows, a click on it picks everything again.
    pick_all_offer: Option<String>,
    /// The copy value whose label is being dragged to step it: its steps join one undo step.
    scrubbing: Option<drift_core::VariableId>,
    /// The message that the current layer is locked or hidden, so the tool didn't start
    /// (#692), and that layer: while it shows, a click on it opens the layer.
    layer_offer: Option<(String, drift_core::LayerId)>,
    /// A drag the tool didn't start for that reason: its moves and release go nowhere.
    refused_drag: bool,
    leader_grip: Option<(drift_core::AnnotationId, app::note_ui::LeaderGrip)>,
    adding_leader: Option<drift_core::AnnotationId>,
    note_edit: Option<app::note_ui::NoteEdit>,
    /// A picked hatch's handle being dragged, and what its origin snapped to.
    hatch_drag: Option<(drift_core::FillId, app::hatch_ui::HatchGrip)>,
    hatch_snap: Option<drift_geom::Snap>,
    /// Align to edge… is waiting for a click on one of this hatch's outline curves.
    align_edge: Option<drift_core::FillId>,
    /// The previewed page, as of a document revision.
    preview_cache: Option<(u64, drift_core::SheetId, drift_draft::page::Drawing)>,
    /// The page of the sheet traced under the one shown (see `ViewState::trace`), in its
    /// tint.
    trace_cache: Option<app::sheet_trace::TracedPage>,
    /// The relation symbols as last laid out on the canvas.
    glyph_cache: std::cell::RefCell<annotations::GlyphCache>,
    /// While a block is edited in place, the drawing as if editing had finished, that the
    /// sheet preview draws (see [`Drawing::finished_for_preview`]), kept while the preview
    /// shows and the layers' switches stay as they were.
    finished_preview: Option<(PreviewKey, Editor)>,
    /// How many times `finished_preview` was made (for tests).
    finished_previews_made: usize,
    /// Delete was pressed with several views picked on a sheet: waiting for a yes.
    confirm_delete_set: bool,
    /// Add view from a sheet in progress: the sheet the view drawn next goes on.
    add_view_on: Option<drift_core::SheetId>,
    /// Add view was started with that sheet on the canvas: the sheet is shown again after.
    /// Started from the model (the Sheets panel), the canvas stays on the model.
    add_view_back_to_sheet: bool,
    /// Sheets left out of the PDF, SVG or print being made: as the drawing keeps them, until
    /// others are ticked in the output dialog.
    pdf_left_out: std::collections::BTreeSet<drift_core::SheetId>,
    /// Those ticked there are for this once, and aren't kept (This sheet).
    output_once: bool,
    /// The pattern of the files' names, as it is typed there.
    output_names: String,
    /// The output dialog choosing the sheets for a PDF or print, while open.
    output_dialog: Option<app::sheets_ui::Output>,
    /// The title block template editor, while open.
    title_block_editor: Option<app::title_block_editor::TitleBlockEditor>,
    /// The model view picked in the Views list or on the canvas (its crop shows grips).
    picked_view: Option<drift_core::ViewId>,
    /// The Sheets panel's Views list: its filter, and the views picked in it.
    views_list: app::sheets_ui::ViewsList,
    sheets_list: app::sheet_list_ui::SheetsList,
    /// The Renumber dialog, while open.
    renumber: Option<app::sheet_list_ui::Renumber>,
    /// A view placed on sheets that Delete was pressed for, waiting for a yes.
    confirm_delete_view: Option<drift_core::ViewId>,
    /// A sheet with views on it that Delete sheet was chosen for, waiting for a yes.
    confirm_delete_sheet: Option<drift_core::SheetId>,
    /// A block with copies that Delete block was chosen for, waiting for a yes (#615).
    confirm_delete_block: Option<drift_core::BlockId>,
    /// The Rename dialog (F2), while open.
    renaming: Option<app::rename_ui::Renaming>,
    /// The New group dialog of the Sheets list, while open.
    naming_group: Option<app::sheet_set_ui::NamingGroup>,
    /// The groups folded in the Sheets list.
    folded_groups: std::collections::BTreeSet<String>,
    /// The name being typed for a new field of the drawing's own.
    new_field: String,
    /// The type picker of the picked copies' block, while open.
    type_picker: Option<app::type_picker::TypePicker>,
    /// The types table of a parametric block, while its window is open.
    types_table: Option<app::types_table::TypesTable>,
    /// The Keynotes window and the picker of one, while they are open.
    keynotes_window: Option<app::keynotes_ui::KeynotesWindow>,
    /// The Categories window, while it is open.
    categories_window: Option<app::categories_ui::CategoriesWindow>,
    keynote_picker: Option<app::keynotes_ui::KeynotePicker>,
    /// The report of the last import, until it is closed.
    import_report: Option<app::sheets_ui::ImportSummary>,
    /// The temporary dimensions showing on a picked curve.
    temp_dims: app::temp_dims_ui::TempDims,
    /// The Check sketch window, while it is open.
    sketch_check: Option<app::checker_ui::SketchCheck>,
    /// The Inspector's thickness field being typed into, for the walls it was opened on.
    wall_thickness_text: Option<(Vec<drift_core::WallId>, String)>,
    /// The height or sill being typed into a field: whose it is, and the field.
    height_text: Option<(app::heights_ui::HeightOf, egui::Id, String)>,
    /// The Inspector's offset distance field while it is being typed into, for these offsets.
    offset_distance_text: Option<(Vec<drift_core::OffsetId>, String)>,
    /// The picked opening's offset (0) or width (1) being typed in the Inspector.
    opening_text: Option<(drift_core::OpeningId, u8, String)>,
    /// What is being typed into a picked room's fields, and whether its name takes the keyboard.
    room_text: Option<app::room_ui::RoomText>,
    room_naming: bool,
    /// The text being typed into (its edits merge into one undo step).
    text_typing: Option<drift_core::TextId>,
    /// The run of typing (or dragging) in a field that the last undo step came from.
    field_typing: Option<app::typing::FieldTyping>,
    /// The text whose in-place field has been given the keyboard.
    text_focused: Option<drift_core::TextId>,
    /// The caret in the text being typed on the canvas: the gap it is at, and the gap the
    /// selection runs from (the same when nothing is selected).
    text_cursor: Option<(usize, usize)>,
    /// A caret to give the text's field before it next reads the keyboard.
    text_set_cursor: Option<(usize, usize)>,
    /// The pointer went down in the text being typed and hasn't come up.
    text_grip: bool,
    /// The pointer was used in the text being typed this frame.
    text_touched: bool,
    /// When the caret last moved (it shows steadily for a moment, then blinks).
    text_blink: f64,
    /// The canvas onto this drawing.
    view: CanvasView,
}

/// A canvas onto a drawing: the camera and what the pointer is doing, and the sheet shown
/// instead of the model with its preview, view picks and drags. One per drawing until
/// several views of one drawing come (drift-releases#16). Not `View`: that name is
/// `drift_core::View`, a model view placed on a sheet.
struct CanvasView {
    camera: Camera,
    /// While set, the view keeps fitting these bounds as the canvas resizes (e.g. while the
    /// browser lays out the page), until the user pans or zooms.
    fit_target: Option<Bounds>,
    /// Where the view was before it went to a profile being edited: it goes back there after.
    before_profile: Option<Camera>,
    /// Last pointer position of an in-progress pan drag.
    pan_anchor: Option<egui::Pos2>,
    /// A zoom easing into place.
    zoom: zoom_ease::CanvasZoom,
    pointer: Option<Pointer>,
    /// Where the pointer last was on the canvas, for Move and Rotate from a menu.
    last_pointer: Option<Pointer>,
    /// A modal move, rotate or scale's pointer, put back at the other side of the canvas
    /// when it reaches an edge (Blender's continuous grab).
    wrap: Option<app::pointer_wrap::Wrap>,
    /// Where the canvas was laid out last frame.
    canvas_rect: egui::Rect,
    /// The fit last applied, and the window's rect then: a fit already shown is given up
    /// when the panels change the canvas (the drawing holds still), but kept when the window
    /// itself changes size (see `set_canvas_rect`).
    fitted: Option<Bounds>,
    screen_rect: egui::Rect,
    /// The sheet shown in the Sheets tab and the preview.
    active_sheet: Option<drift_core::SheetId>,
    /// The sheet traced under the one shown: its page ghosted on the paper, and its views'
    /// frames to line views up with. Of this session only: never saved, never printed.
    trace: Option<drift_core::SheetId>,
    /// How strongly the traced sheet shows (0–1).
    trace_strength: f32,
    /// The canvas shows the current sheet as it prints, instead of the model.
    sheet_preview: bool,
    /// The sheet Zoom to view left for the model: Back to sheet shows it again as it was.
    left_sheet: Option<app::sheets_ui::LeftSheet>,
    /// The view on a sheet that is entered: the model canvas shows in its frame, with the
    /// sheet pale round it (`sheet_preview` is false meanwhile). See `app::enter_view`.
    entered_view: Option<app::enter_view::EnteredView>,
    preview: app::sheets_ui::PreviewView,
    view_drag: Option<app::sheets_ui::ViewDrag>,
    /// The lines a view being dragged has snapped to.
    view_guides: Vec<app::view_align::AlignGuide>,
    /// The view the picked one is aligned with (the Views section's "Align with").
    align_with: Option<usize>,
    /// The view picked on the current sheet, and a change to its views to make.
    sheet_view: usize,
    /// What is picked on the sheet shown: a view, or the sheet itself.
    sheet_pick: app::sheet_editor::SheetPick,
    /// Several views picked on a sheet (by index; `sheet_view` is one of them). See
    /// [`DriftApp::picked_views`].
    view_set: Option<(drift_core::SheetId, std::collections::BTreeSet<usize>)>,
    /// A box being dragged on the sheet to pick views by (screen corners).
    view_box: Option<(egui::Pos2, egui::Pos2)>,
    /// The annotation picked on the sheet shown (while `sheet_pick` says an annotation is).
    sheet_annotation: Option<drift_core::SheetAnnotationId>,
    /// The sheet annotation under the pointer.
    sheet_anno_hover: Option<drift_core::SheetAnnotationId>,
    /// The sheet's field under the pointer, and the one being typed.
    field_hover: Option<drift_draft::sheet::FieldSpot>,
    field_edit: Option<app::sheet_fields::FieldEdit>,
    /// A sheet annotation being dragged.
    sheet_anno_drag: Option<app::sheet_annot_ui::AnnoDrag>,
    /// A sheet dimension's dragged label snapped level with another's: a guide between
    /// them (paper mm).
    sheet_dim_guide: Option<[DVec2; 2]>,
    /// Fit frame to drawing was chosen for this view of this sheet (its index): done at the
    /// start of the next frame, where there is a painter to lay the view out with.
    fit_frame: Option<(drift_core::SheetId, usize)>,
    /// The views picked on this sheet are to be turned, at the start of the next frame too.
    turn_views: Option<(drift_core::SheetId, drift_core::QuarterTurn)>,
    /// Annotations picked on the sheet with that one, or with its views.
    anno_set: Option<app::sheet_select::AnnoSet>,
    /// Copies held by the pointer on a sheet, and what was last copied on one (with the text
    /// put on the system clipboard for it).
    sheet_grab: Option<app::sheet_select::SheetGrab>,
    sheet_clipboard: Option<(drift_edit::sheet_copies::SheetCopies, String)>,
    /// The picked sheet note's picked leader, a grip of it being dragged, and the leader the
    /// next click points.
    sheet_leader: Option<(drift_core::SheetAnnotationId, usize)>,
    sheet_leader_drag: Option<app::sheet_leaders::SheetLeaderDrag>,
    sheet_leader_aim: Option<app::sheet_leaders::SheetLeaderAim>,
    /// The words a sheet note had when it was picked, for a locked one that is emptied.
    note_words: Option<(
        drift_core::SheetAnnotationId,
        String,
        Vec<drift_core::NoteRun>,
    )>,
    /// A font just chosen for notes, to be kept in the drawing.
    note_font: Option<String>,
    /// The chain of sheet dimensions the next clicks add a point to, or take one from.
    sheet_chain_aim: Option<app::dim_chain::ChainAim>,
    /// A detail view being called out on the sheet, and a callout being dragged.
    detail_draft: Option<app::detail_ui::DetailDraft>,
    /// The shape the next detail is drawn as.
    detail_shape: drift_core::DetailShape,
    callout_drag: Option<app::detail_ui::CalloutDrag>,
    /// The placement just chosen for something that names a view to read, till its other
    /// changes are written.
    placement_chosen: Option<app::placement_ui::Chosen>,
    /// Linework being drawn on the sheet's paper, and a picked line's grip being dragged.
    paper_draw: Option<app::sheet_draw::PaperDraw>,
    paper_grip: Option<app::sheet_draw::PaperGripDrag>,
    /// A picked table's column edge being dragged, and what of it was last right-clicked.
    table_edge: Option<app::sheet_table_ui::TableEdgeDrag>,
    /// A placed view's title being dragged.
    title_drag: Option<app::title_ui::TitleDrag>,
    table_part: Option<sheet_tables::TablePart>,
    /// The keynote the Note tool puts on the sheet, chosen in the picker.
    keynote_tool: Option<drift_core::KeynoteId>,
    /// The viewport of the sheet shown that the Note or Dimension tool sees the model
    /// through, as it was when the tool last used it (checked against the sheet every frame:
    /// see [`drift_edit::sheet_annotations::SheetPort`]).
    sheet_tool_port: Option<drift_edit::sheet_annotations::SheetPort>,
    /// The picked sheet note's text field takes the keyboard next frame (just placed, or
    /// double-clicked).
    focus_sheet_note: bool,
    /// The sheet annotation whose text is being typed: its typing merges into one undo step.
    sheet_note_typing: Option<drift_core::SheetAnnotationId>,
    /// Where the caret and the other end of the selection were last in a sheet note's text,
    /// in characters: in the Inspector's box for it while that had the keyboard, or on the
    /// sheet when typing it in place ended (with the spaces then trimmed off the note's
    /// end). Where Insert field writes.
    sheet_note_caret: Option<(drift_core::SheetAnnotationId, (usize, usize), String)>,
    /// The sheet note left off the page the sheet editor paints, drawn over it as it is
    /// written instead: the one being typed in place, while its `{fields}` would read
    /// otherwise filled.
    sheet_note_written: Option<drift_core::SheetAnnotationId>,
    /// What the tables and notes of the sheet shown read, as its page was last drawn.
    facts: std::rc::Rc<drift_edit::legends::SheetFacts>,
    /// The sheet note the Note tool placed last. While the last undo step is still the one
    /// that placed it, taking it back (it was left empty) is folded into that step.
    sheet_note_placed: Option<drift_core::SheetAnnotationId>,
    /// The last primary click not yet paired into a double-click: when (egui's time) and
    /// where. See [`DriftApp::pair_clicks`].
    last_click: Option<(f64, egui::Pos2)>,
    /// Whether this frame's primary click is the second of a pair: a double-click, counted
    /// as Windows does (two quick clicks, then counting starts again), where egui calls a
    /// third quick click a triple-click and every quick click after it another.
    paired_double: bool,
    /// The model's note or dimension a right-click on the sheet landed on, and the viewport
    /// it is seen through: what the menu's Move and Bring onto sheet act on.
    /// Where on the paper (mm) a sheet's menu was opened.
    menu_paper: Option<DVec2>,
    sheet_model_hit: Option<(
        drift_edit::sheet_annotations::SheetPort,
        drift_core::AnnotationRef,
    )>,
    /// What of the model a view's menu was opened on, and the view.
    sheet_thing_hit: Option<(drift_core::ViewId, drift_core::ViewThing)>,
    /// What the canvas showed last frame: a sheet, or the model (`None`). A tool's
    /// unfinished picks don't carry between the model and a sheet, or from one sheet to
    /// another.
    shown_last: Option<drift_core::SheetId>,
    /// A drag on a view's crop on the canvas.
    crop_drag: Option<app::views_ui::CropDrag>,
    /// Shift and Ctrl (Cmd) as they are held this frame, for the pointer.
    keys_held: (bool, bool),
}

impl Drawing {
    /// Whether it has unsaved changes.
    fn is_dirty(&self) -> bool {
        self.file.clean_revision != Some(self.editor.doc.revision())
    }

    /// Whether its title block is being edited, with changes not on the sheet yet: they aren't
    /// the document's, so [`Self::is_dirty`] doesn't know of them.
    fn has_unapplied(&self) -> bool {
        self.title_block_editor
            .as_ref()
            .is_some_and(|e| e.changed())
    }

    /// Whether closing the window still has to ask about it: unsaved changes that "Don't
    /// save" hasn't been said to.
    fn unanswered(&self) -> bool {
        self.is_dirty() && self.discard_at != Some(self.editor.doc.revision())
    }

    /// A drawing just opened or made: its editor with the app's tool preferences (the
    /// open drawing's editor holds the app's copy, so they carry over), nothing picked,
    /// typed into, dragged or shown yet, and a canvas view that fits it once the caller
    /// sets `view.fit_target`.
    fn new(doc: Document, file: FileState, prefs: &EditPrefs) -> Self {
        let mut editor = Editor::new(doc);
        editor.prefs = prefs.clone();
        Self {
            editor,
            file,
            ..Default::default()
        }
    }
}

impl Default for CanvasView {
    /// The model, not yet fitted, with no pointer on it and nothing picked on a sheet.
    /// (Written out, not derived: `egui::Rect` has no `Default`.)
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            fit_target: None,
            before_profile: None,
            zoom: Default::default(),
            pan_anchor: None,
            pointer: None,
            last_pointer: None,
            wrap: None,
            canvas_rect: egui::Rect::NOTHING,
            fitted: None,
            screen_rect: egui::Rect::NOTHING,
            active_sheet: None,
            trace: None,
            trace_strength: app::sheet_trace::STRENGTH,
            sheet_preview: false,
            left_sheet: None,
            entered_view: None,
            preview: Default::default(),
            view_drag: None,
            view_guides: Vec::new(),
            align_with: None,
            sheet_view: 0,
            view_set: None,
            view_box: None,
            sheet_annotation: None,
            sheet_anno_hover: None,
            field_hover: None,
            field_edit: None,
            sheet_anno_drag: None,
            sheet_dim_guide: None,
            fit_frame: None,
            turn_views: None,
            anno_set: None,
            sheet_grab: None,
            sheet_clipboard: None,
            sheet_leader: None,
            sheet_leader_drag: None,
            sheet_leader_aim: None,
            note_words: None,
            note_font: None,
            sheet_chain_aim: None,
            detail_draft: None,
            detail_shape: Default::default(),
            callout_drag: None,
            placement_chosen: None,
            paper_draw: None,
            paper_grip: None,
            table_edge: None,
            title_drag: None,
            table_part: None,
            keynote_tool: None,
            sheet_tool_port: None,
            focus_sheet_note: false,
            sheet_note_typing: None,
            sheet_note_caret: None,
            sheet_note_written: None,
            facts: Default::default(),
            sheet_note_placed: None,
            last_click: None,
            paired_double: false,
            sheet_model_hit: None,
            menu_paper: None,
            sheet_thing_hit: None,
            shown_last: None,
            sheet_pick: Default::default(),
            crop_drag: None,
            keys_held: (false, false),
        }
    }
}

pub struct DriftApp {
    /// The drawing in front, with its canvas view: the one every tool, panel and command
    /// works on.
    drawing: Drawing,
    /// The other open drawings, in the order of their tabs (the one in front left out).
    parked: Vec<Drawing>,
    /// Where the drawing in front sits among the tabs.
    front: usize,
    /// The id the next drawing gets (see [`Drawing::id`]).
    next_drawing: u64,
    /// The drawing whose file is being written: where [`FileEvent::Saved`] lands.
    save_for: Option<u64>,
    tool: Box<dyn Tool>,
    painter: CanvasPainter,
    /// What scrolling does over the canvas, and the gesture in progress.
    wheel: app::view::Wheel,
    grid_snap: bool,
    /// The kinds of snap that were on when all object snaps were last turned off at once.
    snaps_before: Option<drift_geom::SnapKinds>,
    smart_guides: app::smart_guides::SmartGuides,
    files: Files,
    /// When the system's file picker opened (egui time), while one is open.
    picker_since: Option<f64>,
    pending: Option<Pending>,
    status: Option<Status>,
    show_shortcuts: bool,
    /// The computer's font families (found when the font menu is first opened), and what is
    /// typed to narrow them down.
    font_families: Option<Vec<String>>,
    font_filter: String,
    /// Where the screen's text renderer is with the drawing's font.
    screen_font: fonts::ScreenFont,
    /// How many times fonts have arrived ([`drift_platform::fonts::arrivals`]), of those what
    /// is shown has been set again for.
    font_arrivals: usize,
    /// The relations pie (Q), while it is open.
    pie: Option<app::pie::Pie>,
    /// The Selection filter pie (Shift+Q), open.
    select_pie: Option<app::pie_style::PieState>,
    snap_pie: Option<app::pie_style::PieState>,
    /// The open pie's pills as last drawn (one pie is open at a time).
    pie_pills: [egui::Rect; 8],
    /// Text filtering the shortcuts list.
    shortcut_filter: String,
    /// Where the side panels are (docked, floating or hidden).
    layout: dock::Layout,
    dock_view: app::dock_ui::DockView,
    /// Recently opened or saved sketches, newest first.
    recent: Vec<FilePath>,
    /// What to do once the save in progress has finished (Save in the unsaved-changes
    /// prompt), and the document revision it was asked at.
    after_save: Option<(Pending, u64)>,
    /// Closing was confirmed (or nothing was unsaved): let the window close.
    quit_confirmed: bool,
    quit_sent: bool,
    /// "Don't save" on quitting: the session isn't kept for the next start.
    discard_session: bool,
    /// The last session couldn't be restored: the window saying so, while it is up.
    unrestored: Option<app::recovery::Unrestored>,
    /// The stored session couldn't be kept as a file either: it isn't autosaved over.
    hold_session: bool,
    /// This window's autosaved session file.
    #[cfg(not(target_arch = "wasm32"))]
    session_files: app::session::SessionFiles,
    /// The start panel over an empty sketch.
    show_start: bool,
    show_about: bool,
    /// Help → Report a problem: the window with the report to send.
    show_report: bool,
    /// About → Licences: the third-party notices.
    show_licences: bool,
    show_settings: bool,
    /// Preferences → Interface → Animate solves: geometry a solve moves eases into place
    /// (#514). Kept with the app's settings, not in drawings.
    animate_solves: bool,
    /// Preferences → Editing → G picks a base point first: G starts the B base-point move
    /// (pick a base point, then the destination) instead of the free grab (#532).
    g_base_point: bool,
    /// Preferences → Editing → Show where a move, rotate or scale began: a faint outline.
    show_began: bool,
    /// Preferences → Editing → Simplify files as they are imported (#918).
    simplify_imports: bool,
    /// Preferences → Input → Shift+right-click sets the coordinate base.
    shift_click_base: bool,
    /// Preferences → Editing → Arrow keys nudge by: a set distance or the grid step (#693).
    nudge: app::nudge::Nudge,
    /// The set nudge distance as typed, with its units (empty: the drawing's default).
    nudge_text: String,
    /// The solves easing into place on the canvas.
    solve_motion: motion::SolveMotion,
    /// File → Drawing settings: the units and drafting style saved with the drawing.
    show_drawing_settings: bool,
    /// Sheet setup, for the sheet shown (#662).
    show_sheet_setup: bool,
    /// What was last copied or cut here (for Edit → Paste).
    clipboard: Option<drift_core::Document>,
    /// The command palette, while open.
    palette: Option<app::palette::Palette>,
    recent_commands: Vec<app::palette::Command>,
    /// What Enter or Space with nothing in hand does again.
    last_command: Option<app::palette::Command>,
    /// The tool rail's families: the command each shows (the last used), by head.
    rail_shown: Vec<(app::palette::Command, app::palette::Command)>,
    /// The tool rail's open flyout.
    rail_flyout: Option<app::rail::Flyout>,
    /// The rail as a list with each tool's name and key, rather than icon tiles ("Show tool
    /// names" at its foot; kept with the view preferences).
    rail_names: bool,
    backend: String,
    window_title: String,
    /// Results of Help → Run solver benchmark (in development builds).
    benchmark: Option<Vec<String>>,
    show_dimensions: bool,
    show_relations: app::view::ShowRelations,
    /// The array fields in the properties panel, and their preview.
    arrays: app::arrays::ArrayUi,
    /// Draw every curve one pixel wide (Revit's thin lines).
    thin_lines: bool,
    /// Colour geometry by constraint status (under / fully defined) rather than by layer.
    status_colors: bool,
    show_grid: bool,
    /// Grid: fixed spacing (off: Auto, steps picked from the zoom).
    grid_fixed: bool,
    /// Fixed grid: the major square in mm, the text it was typed as, and its divisions.
    grid_spacing: f64,
    grid_spacing_text: String,
    grid_divisions: u32,
    show_axes: bool,
    /// The same inside a view entered on a sheet: off until asked for, as it is paper there.
    view_grid: bool,
    view_axes: bool,
    /// Built-in and imported hatch patterns.
    hatch_patterns: fills::PatternLibrary,
    /// The hatch the Fill tool had before it was set to Solid: H with the tool on, or the
    /// bar's Hatch, brings it back (#497).
    last_hatch: Option<drift_core::Hatch>,
    /// A message to show in the next frame (from code that doesn't know the time).
    status_next: Option<String>,
    /// An error to show in the next frame (from code that doesn't know the time).
    status_error_next: Option<String>,
    /// What was said of files dropped in the last frame that weren't opened, and whether it
    /// is an error, while one dropped with them opens.
    refused: Option<(String, bool)>,
    /// Model exports (SVG and PDF at 1 : 1) include dimensions and notes.
    model_annotations: bool,
    /// Which kinds of annotation Export PNG and Copy as PNG draw (the dialog's choices).
    png_shows: output::Annotated,
    /// Hatches go into Illustrator files as pattern swatches, not as lines.
    ai_swatches: bool,
    /// The Export PNG dialog, while open.
    png_dialog: Option<app::png_preview::PngPrompt>,
    /// Export PNG's choices, kept while Drift runs: how it's sized, its PPI and pixels,
    /// and what it's on (clear, white, or clear in white ink).
    png_mode: app::sheets_ui::PngMode,
    png_ppi: f64,
    png_px: u32,
    png_ground: agent::raster::Ground,
    /// Whether it's drawn by hand, and how.
    png_by_hand: bool,
    png_sketch_style: agent::sketch::SketchStyle,
    /// How heavy its lines are beside the drawing's own.
    png_weights: agent::raster::LineWeights,
    /// The Export DWG / DXF dialog is open, and the format it has chosen (for this session).
    cad_dialog: bool,
    /// Its tick for the sheets as layouts.
    cad_sheets: bool,
    /// What to say of the export being written, once it is.
    export_note: Option<String>,
    cad_format: output::CadFormat,
    /// Export PDF and Print with no sheets ask how to place the drawing (#245): the prompt,
    /// while open.
    pdf_place_dialog: Option<app::sheets_ui::PlacePrompt>,
    /// Show views' crops and names on the canvas (View → View crops).
    show_view_crops: bool,
    /// Whether sheets show the guide lines of their title block masters.
    show_sheet_guides: bool,
    /// What sheets' paper looks like on screen.
    sheet_paper: sheet_paper::SheetPaper,
    /// Dimensions and annotations hidden on the canvas are drawn (faded) and can be picked.
    show_hidden_annotations: bool,
    /// Temporary dimensions show on a picked curve (a preference).
    show_temp_dims: bool,
    /// The quick-constrain bar: the relations and dimensions that fit what is picked, on a
    /// bar floating at the foot of the canvas.
    show_quick_bar: bool,
    /// The relation buttons make a relation once: the picks move into place and nothing is
    /// stored (#925). Not saved: Drift starts with it off, on Keep.
    relate_once: bool,
    /// Where its switch keeps the quick bar, once clicked.
    bar_held: Option<app::quick_bar::Held>,
    /// What picking an object does in the Layers panel (a preference, drift-releases#19).
    layer_on_pick: layers_ui::LayerOnPick,
    /// The rules a new drawing starts with (how its areas and fills behave, its gap
    /// tolerance), and those an older file is given: kept on this computer.
    new_rules: drift_core::DrawingRules,
    /// The units and title block logo new drawings start with: kept on this computer.
    new_drawing: app::new_drawing::NewDrawing,
    /// Set by `new_document`, taken where its drawing is made: that drawing is new.
    next_from_new: std::cell::Cell<bool>,
    /// The View menu's switches as of the last frame, to say in the status bar when one
    /// changes (by a key, a menu, the status bar or the palette).
    view_seen: Option<(bool, [bool; app::document::VIEW_FLAGS])>,
    /// Which relations showed when the status bar last looked (see `view_seen`).
    relations_seen: Option<app::view::ShowRelations>,
    /// The name typed for a new block.
    new_block_name: String,
    /// The Blocks tab's search, over the drawing's blocks and the library.
    block_search: String,
    /// The library category the Blocks tab shows (`None`: all of them).
    library_category: Option<library::Category>,
    /// How large the Blocks tab's thumbnails are.
    block_tiles: app::blocks_ui::BlockTiles,
    /// The type last picked on a tile of the Blocks tab, by its block: what a click there
    /// places again.
    block_picks: std::collections::HashMap<String, String>,
    /// Curvature combs on picked curves.
    show_combs: bool,
    /// The user's factor on the combs' automatic length (the Inspector with a combed curve
    /// picked, and the Pen tool's bar; 1 at the start).
    comb_gain: f32,
    /// Every wall's centreline is shown (View → Wall centrelines).
    show_wall_centrelines: bool,
    /// The drawing crosshair's size and weight.
    crosshair: app::crosshair::Crosshair,
    /// Alt-scaling steps the picked geometry through round sizes (rather than any size).
    round_scale: bool,
    /// A text field had the keyboard at the end of the last frame.
    text_was_focused: bool,
    /// Lines are drawn at multiples of this many degrees (angle snapping), if on.
    angle_snap: Option<f64>,
    /// How the next file opened to import comes in, when that was chosen before it was
    /// picked (the Underlays section's Import…), or by how it came (dropped on the window).
    import_as: Option<app::import_ui::ImportAs>,
    /// A file waiting for the import dialog.
    pending_import: Option<app::import_ui::PendingImport>,
    /// A 3D model waiting for the dialog that asks which views of it to draw.
    pending_model: Option<app::model_ui::PendingModel>,
    /// A 3D model's changed file, waiting for its dialog.
    model_update: Option<app::model_update::ModelUpdate>,
    model_paths: app::model_update::ModelPaths,
    /// A sketch dropped on a drawing, asking whether to open it or put it in as a block.
    dropped: Option<FilePath>,
    /// A dropped sketch to open once unsaved changes are dealt with.
    open_path: Option<FilePath>,
    /// An import to open as a new drawing once unsaved changes are dealt with (and whether
    /// they have been).
    import_new: Option<(app::import_ui::PendingImport, bool)>,
    /// What the file picker open now was opened for (a logo, a font, hatch patterns).
    picking: Option<app::document::Picking>,
    /// What the folder picker open now was opened for.
    picking_folder: Option<app::document::FolderFor>,
    /// Files made and waiting for their folder.
    file_set: Option<app::issue_set::FileSet>,
    /// Sheets are exported as PDFs one by one, rather than in one.
    export_apart: bool,
    /// The Save block as… dialog.
    save_block: Option<app::block_files_ui::SaveBlock>,
    /// The format blocks were last saved in.
    block_format: app::block_files_ui::BlockFormat,
    /// A file whose block to place is being chosen.
    insert_block: Option<app::block_files_ui::InsertBlock>,
    /// A picture's trace being looked at (Trace… on a picked picture).
    trace: Option<app::trace_ui::Tracing>,
    /// The Replace block from file… dialog.
    replace_block: Option<app::block_files_ui::ReplaceBlock>,
    /// Where the file about to be imported is, when it is known: the import takes it.
    import_path: Option<FilePath>,
    /// File → Linked files… is open.
    show_linked_files: bool,
    /// An update of a linked block that loses something, waiting to be told to go ahead.
    link_review: Option<app::linked_files::LinkReview>,
    /// The library folders the Blocks tab lists (#775).
    #[cfg(not(target_arch = "wasm32"))]
    block_folders: app::block_folders::BlockFolders,
    /// Which Blender drawings are opened in.
    #[cfg(not(target_arch = "wasm32"))]
    blender_app: app::open_in_blender::BlenderApp,
    /// Maximise the window once its first frame is drawn (see [`DriftApp::maximize_when_shown`]).
    maximize: bool,
    /// Memory in use (bytes) as of the last check, when that was, and whether the user has
    /// been warned that it's high.
    memory: (u64, f64, bool),
    /// The self-driving soak test, when `DRIFT_SOAK` asks for one.
    soak: Option<soak::Soak>,
    /// Checking for, downloading and installing a newer Drift.
    #[cfg(not(target_arch = "wasm32"))]
    updates: app::update_ui::Updates,
    /// AI assistants may edit the open drawing through the live link (a preference).
    ai_link: bool,
    /// They may only propose changes to it, for the user to accept (a preference).
    ai_proposes: bool,
    /// Import takes 3D models, to draw views of (a preference, off: experimental).
    model_views: bool,
    /// The views at the drawing's marks are updated from Blender's model without asking (a
    /// preference, off).
    model_by_itself: bool,
    /// It was said that there is a model from Blender while [`Self::model_views`] is off.
    #[cfg(not(target_arch = "wasm32"))]
    said_model_views_off: bool,
    /// The unit (in mm) of the last 3D model views were drawn from.
    model_unit: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    link: app::link_ui::Link,
    /// The file last said to be waiting to open (see `open_waiting`).
    #[cfg(not(target_arch = "wasm32"))]
    waiting_file: Option<FilePath>,
    /// Where files the system asks for wait: `OPEN_QUEUE`, but for tests, which run at once.
    #[cfg(not(target_arch = "wasm32"))]
    open_queue: &'static std::sync::Mutex<Vec<FilePath>>,
}

/// Start the memory guard: past a hard limit the app ends itself rather than exhaust the
/// machine (see `drift_platform::memory`). Call once from the native entry point.
pub fn start_memory_guard() {
    drift_platform::memory::start_guard();
}

/// Log panics to `crash.log` in Drift's data folder (see `drift_platform::crash`), since the
/// release app has no console to print them to. Call once from the native entry point.
pub fn install_crash_log() {
    drift_platform::crash::install_hook();
}

/// Open a file the system handed the running app (macOS sends files opened from Finder as an
/// event, not on the command line; on Windows the Drift started for one hands it over, see
/// [`hand_off`]): in a tab of its own, or in place of a new drawing nothing has been done to,
/// on the next frame, or once what Drift is asking is answered. Any thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn queue_open(path: std::path::PathBuf) {
    log::info!("asked to open {}", drift_platform::file_name(&path));
    app::document::OPEN_QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(path);
    if let Some(ctx) = app::document::WAKE.get() {
        ctx.request_repaint();
    }
}

/// Where the logger writes: the console, when there is one, and `drift.log` in Drift's data
/// folder (see `drift_platform::log_file`).
#[cfg(not(target_arch = "wasm32"))]
pub fn log_writer() -> drift_platform::log_file::Writer {
    drift_platform::log_file::Writer::new()
}

impl DriftApp {
    /// Maximise the window once its first frame is drawn. A window created maximised is
    /// shown by Windows straight away, before anything is drawn in it (and then hidden again
    /// until the first frame is ready): a flash. So a window last left maximised is created
    /// at that size but not maximised, and maximised here.
    pub fn maximize_when_shown(&mut self) {
        self.maximize = true;
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        #[expect(
            clippy::expect_used,
            reason = "eframe is built with wgpu as its only renderer, so it always hands over a \
                      wgpu render state (a failed wgpu start ends in eframe, before this)"
        )]
        let render_state = cc
            .wgpu_render_state
            .as_ref()
            .expect("Drift requires the wgpu renderer");
        let painter = CanvasPainter::install(render_state);
        let backend = format!("{:?}", render_state.adapter.get_info().backend);
        log::info!("Drift renderer backend: {backend}");

        let ctx = cc.egui_ctx.clone();
        let files = Files::new(move || ctx.request_repaint());
        #[cfg(not(target_arch = "wasm32"))]
        let files = files.owned_by(cc);
        #[cfg(target_arch = "wasm32")]
        {
            let ctx = cc.egui_ctx.clone();
            drift_platform::fonts::web::on_arrival(move || ctx.request_repaint());
        }

        let mut app = Self {
            parked: Vec::new(),
            front: 0,
            next_drawing: 1,
            save_for: None,
            drawing: Drawing::new(
                Document::new(),
                FileState {
                    name: UNTITLED.into(),
                    path: None,
                    meta: Metadata::default(),
                    clean_revision: Some(0),
                    version: Version::default(),
                },
                // The app's starting tool preferences, as `Editor::new` sets them
                // (`auto_relations` on). The drawing in front holds the app's copy: it goes
                // with the front from one drawing to the next (`DriftApp::enter_drawing`).
                &EditPrefs {
                    auto_relations: true,
                    ..Default::default()
                },
            ),
            tool: ToolKind::Select.create(),
            painter,
            wheel: {
                // Asked now, so it is known by the first scroll.
                if !cfg!(test) {
                    drift_platform::no_touchpad();
                }
                Default::default()
            },
            grid_snap: false,
            snaps_before: None,
            smart_guides: Default::default(),
            files,
            picker_since: None,
            pending: None,
            status: None,
            show_shortcuts: false,
            font_families: None,
            font_filter: String::new(),
            screen_font: Default::default(),
            font_arrivals: drift_platform::fonts::arrivals(),
            pie: None,
            select_pie: None,
            snap_pie: None,
            pie_pills: [egui::Rect::NOTHING; 8],
            shortcut_filter: String::new(),
            layout: Default::default(),
            dock_view: Default::default(),
            recent: Vec::new(),
            after_save: None,
            quit_confirmed: false,
            quit_sent: false,
            discard_session: false,
            unrestored: None,
            hold_session: false,
            #[cfg(not(target_arch = "wasm32"))]
            session_files: Default::default(),
            // Tests drive the bare canvas.
            show_start: !cfg!(test),
            show_about: false,
            show_report: false,
            show_licences: false,
            show_settings: false,
            animate_solves: true,
            g_base_point: false,
            show_began: false,
            simplify_imports: true,
            shift_click_base: true,
            nudge: Default::default(),
            nudge_text: String::new(),
            solve_motion: Default::default(),
            show_drawing_settings: false,
            show_sheet_setup: false,
            clipboard: None,
            palette: None,
            recent_commands: Vec::new(),
            last_command: None,
            rail_shown: Vec::new(),
            rail_flyout: None,
            rail_names: false,
            backend,
            window_title: String::new(),
            benchmark: None,
            show_dimensions: true,
            show_relations: app::view::ShowRelations::All,
            arrays: Default::default(),
            thin_lines: false,
            status_colors: true,
            show_grid: true,
            grid_fixed: false,
            grid_spacing: 304.8,
            grid_spacing_text: "1'".into(),
            grid_divisions: 12,
            show_axes: true,
            view_grid: false,
            view_axes: false,
            hatch_patterns: Default::default(),
            last_hatch: None,
            status_next: None,
            status_error_next: None,
            refused: None,
            model_annotations: true,
            png_shows: output::Annotated::ALL,
            ai_swatches: true,
            png_dialog: None,
            png_mode: Default::default(),
            png_ppi: 300.0,
            png_px: 4000,
            png_ground: Default::default(),
            png_by_hand: false,
            png_sketch_style: Default::default(),
            png_weights: Default::default(),
            cad_dialog: false,
            cad_sheets: true,
            export_note: None,
            cad_format: Default::default(),
            pdf_place_dialog: None,
            show_view_crops: true,
            show_sheet_guides: true,
            sheet_paper: Default::default(),
            show_hidden_annotations: false,
            show_temp_dims: true,
            show_quick_bar: true,
            relate_once: false,
            bar_held: None,
            layer_on_pick: Default::default(),
            new_rules: drift_core::DrawingRules::default(),
            new_drawing: Default::default(),
            next_from_new: Default::default(),
            view_seen: None,
            relations_seen: None,
            new_block_name: String::new(),
            block_search: String::new(),
            library_category: Some(library::Category::Doors),
            block_tiles: Default::default(),
            block_picks: Default::default(),
            show_combs: true,
            comb_gain: 1.0,
            show_wall_centrelines: false,
            crosshair: Default::default(),
            round_scale: true,
            text_was_focused: false,
            angle_snap: None,
            import_as: None,
            pending_import: None,
            pending_model: None,
            model_update: None,
            model_paths: Default::default(),
            dropped: None,
            open_path: None,
            import_new: None,
            picking: None,
            picking_folder: None,
            file_set: None,
            export_apart: false,
            save_block: None,
            block_format: Default::default(),
            insert_block: None,
            trace: None,
            replace_block: None,
            import_path: None,
            show_linked_files: false,
            link_review: None,
            #[cfg(not(target_arch = "wasm32"))]
            block_folders: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            blender_app: app::open_in_blender::BlenderApp::new(),
            maximize: false,
            memory: (0, f64::NEG_INFINITY, false),
            soak: soak::Soak::from_env(),
            #[cfg(not(target_arch = "wasm32"))]
            updates: Default::default(),
            ai_link: false,
            ai_proposes: false,
            model_views: false,
            model_by_itself: false,
            #[cfg(not(target_arch = "wasm32"))]
            said_model_views_off: false,
            model_unit: None,
            #[cfg(not(target_arch = "wasm32"))]
            link: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            waiting_file: None,
            #[cfg(not(target_arch = "wasm32"))]
            open_queue: &app::document::OPEN_QUEUE,
        };
        // The blank drawing Drift starts with is a new one.
        app.drawing.from_new = true;
        app.drawing.view.fit_target = Some(EMPTY_VIEW);
        log::info!("Drift {} started", drift_platform::VERSION);
        if let Some(mb) = drift_platform::memory::take_stop_note() {
            app.drawing.editor.out.notice = Some(format!(
                "Drift stopped itself last time: it was using {:.1} GB of memory. Your last autosave has been restored.",
                mb as f64 / 1024.0
            ));
        }
        if let Some(message) = drift_platform::crash::take_note() {
            let log = drift_platform::crash::log_path()
                .map_or_else(|| "crash.log".into(), |p| p.display().to_string());
            app.drawing.editor.out.notice = Some(format!(
                "Drift crashed last time ({message}). Your last autosave has been restored. The details are in {log}."
            ));
        }
        theme::install_fonts(&cc.egui_ctx);
        fonts::reset_screen();
        if let Some(look) = cc
            .storage
            .and_then(|s| s.get_string(KEY_DARK_LOOK))
            .and_then(|v| theme::DarkLook::parse(&v))
        {
            theme::set_dark_look(look);
        }
        if let Some(storage) = cc.storage {
            app.load_motion_pref(storage);
            #[cfg(not(target_arch = "wasm32"))]
            app.block_folders.load(storage);
            #[cfg(not(target_arch = "wasm32"))]
            app.blender_app.load(storage);
            colour::load_prefs(storage);
        }
        theme::apply(&cc.egui_ctx);
        // The double-click time of the tool it starts with (see `sync_double_click`).
        sync_double_click(&cc.egui_ctx, app.tool.kind());
        // Each window autosaves to a session file of its own.
        #[cfg(all(not(target_arch = "wasm32"), not(test)))]
        {
            app.session_files.dir = drift_platform::crash::data_dir().map(|d| d.join("sessions"));
            // A window opened for a file (double-clicked) takes over only a session of that
            // file: the newest left behind is offered to the next window.
            app.session_files.opening = std::env::args_os()
                .nth(1)
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_file());
        }
        // A soak test starts from an empty sketch.
        if let Some(storage) = cc.storage
            && app.soak.is_none()
        {
            app.restore_session(storage);
            keymap::load(storage);
        }
        app
    }
}

impl DriftApp {
    /// Keep the open drawings for next time: each in its session file, or (without session
    /// files, or if the one in front can't be written) the drawing in front in eframe's
    /// storage.
    fn save_document(&mut self, storage: &mut dyn eframe::Storage) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.save_sessions() {
            // (A session from a Drift before session files isn't restored again.)
            storage.set_string(KEY_DOCUMENT, String::new());
            return;
        }
        // "Don't save" on closing the window: start fresh next time.
        if self.discard_session || (self.quit_confirmed && self.drawing.discard_at.is_some()) {
            storage.set_string(KEY_DOCUMENT, String::new());
            return;
        }
        // (With the last edit's fills followed: what is kept is a whole drawing.)
        self.drawing.editor.settle_areas();
        // A value that isn't a number would make the session unreadable: keep the last one.
        if let Some(id) = self.drawing.editor.doc.first_non_finite() {
            log::warn!("autosave skipped: {id} has a position that isn't a number");
            return;
        }
        storage.set_string(
            KEY_DOCUMENT,
            session_text(&mut self.drawing.editor, &self.drawing.file.meta),
        );
        storage.set_string(KEY_NAME, self.drawing.file.name.clone());
        let path = self
            .drawing
            .file
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        storage.set_string(KEY_PATH, path);
        let time = self.drawing.file.version.time;
        storage.set_string(KEY_FILE_TIME, time.map_or(String::new(), |t| t.to_string()));
        storage.set_string(KEY_DIRTY, if self.is_dirty() { "1" } else { "0" }.into());
    }
}

/// What a sheet preview's finished drawing was made from: the block edit's group and each
/// layer's shown and printed switches.
type PreviewKey = (drift_core::GroupId, Vec<(drift_core::LayerId, bool, bool)>);

/// The text an autosave keeps of the drawing: mid block edit, as if it had finished, so a
/// restored session isn't doubled (#322).
fn session_text(editor: &mut Editor, file_meta: &drift_io::Metadata) -> String {
    let mut meta = file_meta.clone();
    meta.generator = Some(format!("Drift {}", drift_platform::VERSION));
    drift_io::save(&editor.doc_as_saved(), &meta)
}

/// Time the solver on chained-rectangle sketches (one connected component each).
pub fn run_benchmark() -> Vec<String> {
    use web_time::Instant;
    // Warm up so WASM engines have compiled the solver with their optimising tier.
    for _ in 0..3 {
        let mut doc = drift_solver::bench::chained_rectangles(50);
        drift_solver::solve(&mut doc, &drift_solver::SolveOptions::default());
        drift_solver::analyze(&doc);
    }
    [25, 100, 250]
        .into_iter()
        .map(|n| {
            let mut doc = drift_solver::bench::chained_rectangles(n);
            let start = Instant::now();
            let report = drift_solver::solve(&mut doc, &drift_solver::SolveOptions::default());
            let solve = start.elapsed();
            let start = Instant::now();
            let analysis = drift_solver::analyze(&doc);
            let analyze = start.elapsed();
            format!(
                "{:>5} entities {:>5} constraints  solve {:>7.2} ms  DOF {:>7.2} ms  {}",
                doc.len(),
                doc.constraint_count(),
                solve.as_secs_f64() * 1e3,
                analyze.as_secs_f64() * 1e3,
                if report.converged && analysis.dof == Some(2) {
                    "ok"
                } else {
                    "FAILED"
                },
            )
        })
        .collect()
}

/// What a set of constraints is, by kind: "3 horizontal, 2 parallel, 1 fix".
fn constraint_summary(doc: &Document, ids: &[ConstraintId]) -> String {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for c in ids.iter().filter_map(|id| doc.constraint(*id)) {
        let name = constraint_label(doc, c);
        match counts.iter_mut().find(|(n, _)| *n == name) {
            Some((_, k)) => *k += 1,
            None => counts.push((name, 1)),
        }
    }
    counts
        .iter()
        .map(|(n, k)| format!("{k} {}", n.to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A readable name for a constraint: a distance between a line's end points is its length.
fn constraint_label(doc: &Document, c: &Constraint) -> &'static str {
    if let Constraint::Distance { a, b, .. } = c {
        let is_line = doc.iter().any(|(_, e)| {
            matches!(e.kind, drift_core::EntityKind::Line { a: la, b: lb }
                if (la == *a && lb == *b) || (la == *b && lb == *a))
        });
        if is_line {
            return "Length";
        }
    }
    c.type_name()
}

/// Where `button` was released this frame, from the raw input events.
fn release_pos(ui: &egui::Ui, button: PointerButton) -> Option<egui::Pos2> {
    ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton {
                pos,
                button: b,
                pressed: false,
                ..
            } if *b == button => Some(*pos),
            _ => None,
        })
    })
}

/// Read-only facts about a shape, beyond the values the inspector offers as fields
/// (lengths, radii, positions and a line's angle).
fn property_rows(ui: &mut egui::Ui, shape: &Shape, units: Units) {
    let row = |ui: &mut egui::Ui, name: &str, value: String| {
        theme::row(ui, name, |ui| {
            ui.label(value);
        });
    };
    let len = |v: f64| units.format_readout(v);
    let deg = |a: f64| format!("{:.4}°", a.to_degrees());
    match *shape {
        Shape::Point(_) | Shape::Line { .. } | Shape::Circle { .. } => {}
        Shape::Arc {
            radius,
            start,
            sweep,
            ..
        } => {
            row(ui, "Start angle", deg(start.rem_euclid(TAU)));
            row(ui, "End angle", deg((start + sweep).rem_euclid(TAU)));
            row(ui, "Sweep", deg(sweep));
            row(ui, "Arc length", len(radius * sweep));
        }
        Shape::Ellipse {
            major,
            minor,
            sweep,
            ..
        } => {
            row(
                ui,
                "Semi-axes",
                format!("{} × {}", len(major.length()), len(minor)),
            );
            row(ui, "Rotation", deg(major.y.atan2(major.x).rem_euclid(TAU)));
            if sweep < TAU {
                row(ui, "Sweep", deg(sweep));
            }
        }
        Shape::Bezier { p } => {
            row(ui, "Length", len(Shape::Bezier { p }.length()));
        }
    }
}

/// Windows says the pointer has left the window when Alt with a key (Alt+C) goes through its
/// menu handling, though it hasn't moved: the crosshair would go until it did. A leave from
/// inside the window, with Alt just down, isn't one.
fn keep_pointer_through_alt(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let id = egui::Id::new("alt_last_down");
    let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
    let (was_alt, at, window) =
        ctx.input(|i| (i.modifiers.alt, i.pointer.latest_pos(), i.content_rect()));
    let alt_now = raw.events.iter().any(|e| match e {
        egui::Event::ModifiersChanged(m) => m.alt,
        egui::Event::Key { modifiers, .. } => modifiers.alt,
        _ => false,
    });
    if alt_now || was_alt {
        ctx.data_mut(|d| d.insert_temp(id, now));
    }
    let recent = ctx
        .data(|d| d.get_temp::<f64>(id))
        .is_some_and(|t| now - t < 0.5);
    if recent && raw.focused && at.is_some_and(|p| window.shrink(8.0).contains(p)) {
        raw.events
            .retain(|e| !matches!(e, egui::Event::PointerGone));
    }
}

impl eframe::App for DriftApp {
    /// Runs every frame, including while the window is covered or minimised (when `ui`
    /// doesn't): a close request must be answered here or it goes through unasked.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_close(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        hand_off::tick(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_in_blender(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_linked_files(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_model(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.watch_models(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // On a sheet with no sheet tool in hand, clicks pick: the select tool's double-click
        // time, whatever tool the model was left with (#426).
        let clicking = if self.drawing.view.sheet_preview && !self.sheet_tool() {
            ToolKind::Select
        } else {
            self.tool.kind()
        };
        sync_double_click(&ctx, clicking);
        self.pair_clicks(&ctx);
        if std::mem::take(&mut self.maximize) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        let now = ctx.input(|i| i.time);
        // An edit on a big drawing is done before its areas are found; its fills follow it
        // once they are. Input that may begin another edit (or save, or copy) waits for that.
        let may_edit = ctx.input(|i| {
            !i.raw.dropped_files.is_empty()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerButton { .. }
                            | egui::Event::Key { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Paste(_)
                            | egui::Event::Copy
                            | egui::Event::Cut
                    )
                })
        });
        if may_edit {
            self.drawing.editor.settle_areas();
        } else if self.drawing.editor.poll_areas() {
            ctx.request_repaint_after(std::time::Duration::from_millis(15));
        }
        let before = self.ui_signature();
        self.end_stale_typing(&ctx);
        if let Some((sheet, by)) = self.drawing.view.turn_views.take() {
            self.turn_picked_views(ui.ctx(), sheet, by);
        }
        if let Some((sheet, index)) = self.drawing.view.fit_frame.take() {
            let painter = ctx.layer_painter(egui::LayerId::background());
            self.fit_frame_to_drawing(&painter, sheet, index);
        }
        let refused = self.refused.take();
        let said = refused
            .as_ref()
            .and(self.status.as_ref().map(|s| s.text.clone()));
        // What has been picked or read first: it may raise a question, which files the system
        // asks for wait for. Then those, shown at once: a question raised by this frame's input
        // is then about the one in front, not left under it.
        self.handle_file_events(now);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = app::document::WAKE.set(ctx.clone());
            self.open_queued();
        }
        self.handle_file_events(now);
        self.keep_note_font(now);
        let arrivals = drift_platform::fonts::arrivals();
        if self.font_arrivals != arrivals {
            self.font_arrivals = arrivals;
            self.drawing.fonts_arrived();
        }
        if fonts::sync_screen(&ctx, &self.drawing.editor, &mut self.screen_font) {
            // (A page set while they were on their way was set in another.)
            self.drawing.preview_cache = None;
        }
        // What an edit did, plainly; a refusal or failure as an error (shown over it).
        if let Some(info) = self.drawing.editor.out.info.take() {
            self.set_status(info, false, now);
        }
        if let Some(notice) = self.drawing.editor.out.notice.take() {
            self.set_status(notice, true, now);
        }
        self.update_why_held();
        // (The notice said what edits did to fills; only the assistant lists them.)
        self.drawing.editor.out.fill_changes.clear();
        // Far-off geometry from an edit (an import lists it in its report instead).
        if !self.drawing.editor.out.far_off.is_empty() {
            let far = std::mem::take(&mut self.drawing.editor.out.far_off);
            let what = checker::far_off_count(&self.drawing.editor.doc, &far);
            self.set_status(
                format!(
                    "More than 100,000 km from the origin now: {what}. Was a value mistyped? \
                     Undo takes it back"
                ),
                true,
                now,
            );
        }
        if let Some(text) = self.status_next.take() {
            self.set_status(text, false, now);
        }
        if let Some(text) = self.status_error_next.take() {
            self.set_status(text, true, now);
        }
        if let Some(refused) = refused {
            self.keep_refused(refused, said.as_deref(), now);
        }
        self.check_memory(now);
        if let Some(wait) = self.rest_drawings_behind(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.updates_tick(&ctx, now);
        #[cfg(not(target_arch = "wasm32"))]
        self.link_tick(&ctx, now);
        // A sketch dropped on the window opens; another drawing asks how it comes in.
        let dropped: Vec<_> = ctx.input(|i| {
            let files = i.raw.dropped_files.iter();
            files.map(|f| f.path().to_owned()).collect()
        });
        if !dropped.is_empty() {
            self.drop_files(dropped, now);
        }
        // Text placed but left empty goes once it's no longer picked.
        let keep = self.drawing.editor.sole_text();
        self.drawing.editor.drop_empty_texts(keep);
        self.match_properties_tick(&ctx, now);
        // Esc closes the frontmost window; while a dialog is open the canvas takes no keys
        // (but undo and redo, beside Sheet setup).
        self.close_top_dialog(&ctx);
        if !self.any_dialog_open() {
            if self.palette.is_none() {
                self.handle_typing(&ctx);
                self.shortcuts(&ctx);
            }
            // Before the panels, so it takes the arrow keys, Return and Esc first.
            self.palette_ui(&ctx);
        } else if self.only_sheet_setup_open() {
            self.history_keys(&ctx);
        }
        // The drawing's colours, offered first in every colour picker drawn this frame.
        self.publish_document_colours(&ctx);
        // (The pointer moving, or a wheel, picks nothing in the panels.)
        let quiet = ctx.input(|i| {
            i.events.iter().all(|e| {
                matches!(
                    e,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerGone
                        | egui::Event::MouseMoved(_)
                        | egui::Event::MouseWheel { .. }
                )
            })
        });
        self.drawing.pick_memo.panels_begin(quiet);

        let style = ui.style().clone();
        let frame = |x: i8, y: i8| {
            egui::Frame::side_top_panel(&style).inner_margin(egui::Margin::symmetric(x, y))
        };
        // The frame: three bars of a fixed height and the rail, each pane edged by a line the
        // frame paints itself (darker than the hairlines inside a pane, which egui's own
        // separator can't be).
        let top = egui::Panel::top("menu")
            .frame(frame(0, 0))
            .exact_size(theme::bar::TOP)
            .show_separator_line(false)
            .show(ui, |ui| self.top_bar(ui));
        theme::pane_edge(ui, top.response.rect, egui::Align2::CENTER_BOTTOM);
        let options = egui::Panel::top("context")
            .frame(frame(12, 0))
            .exact_size(theme::bar::OPTIONS)
            .show_separator_line(false)
            .show(ui, |ui| self.context_bar(ui));
        theme::pane_edge(ui, options.response.rect, egui::Align2::CENTER_BOTTOM);
        let status = egui::Panel::bottom("status")
            .frame(frame(12, 0))
            .exact_size(theme::bar::STATUS)
            .show_separator_line(false)
            .show(ui, |ui| self.status_bar(ui, now));
        theme::pane_edge(ui, status.response.rect, egui::Align2::CENTER_TOP);
        let wide = ctx.content_rect().width() >= WIDE_LAYOUT;
        // The rail is as wide as its layout: a slim column of tiles (two in a short window),
        // or the list with names. Its height is what the bars leave.
        let rail_layout =
            self.rail_layout(status.response.rect.top() - options.response.rect.bottom());
        let rail = egui::Panel::left("tools")
            .resizable(false)
            .frame(frame(rail_layout.margin(), app::rail::MARGIN_Y))
            .exact_size(rail_layout.width())
            .show_separator_line(false)
            .show(ui, |ui| self.toolbar(ui, rail_layout));
        theme::pane_edge(ui, rail.response.rect, egui::Align2::RIGHT_CENTER);
        self.begin_docks(wide);
        self.dock(ui, dock::Side::Left);
        self.dock(ui, dock::Side::Right);
        // The open drawings as tabs over the canvas, once there is more than one.
        if self.drawing_count() > 1 {
            let tabs = egui::Panel::top("drawings")
                .frame(frame(0, 0))
                .exact_size(app::drawings::STRIP)
                .show_separator_line(false)
                .show(ui, |ui| self.drawing_tabs(ui));
            theme::pane_edge(ui, tabs.response.rect, egui::Align2::CENTER_BOTTOM);
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // A view entered on a sheet that can no longer be shown is left first.
            self.check_entered();
            // Between the model and a sheet a tool starts afresh: a pick made in one means
            // nothing in the other. And nothing made in the model is ever the sheet's.
            let on_sheet = self.drawing.view.sheet_preview;
            // (A sheet shown, however it was got to, is nothing to go back to.)
            if on_sheet {
                self.drawing.view.left_sheet = None;
            }
            // (Another sheet counts as much as the model: what was picked through a view of
            // one sheet is not finished on another.)
            let shown = self.current_sheet().filter(|_| on_sheet);
            if shown != self.drawing.view.shown_last {
                self.drawing.view.shown_last = shown;
                self.abort_operation();
                self.drawing.view.sheet_tool_port = None;
                // Back in the model: a sheet note left without text goes.
                if !on_sheet
                    && self.drawing.view.sheet_pick == app::sheet_editor::SheetPick::Annotation
                {
                    self.pick_sheet_annotation(None);
                }
            }
            self.drawing.editor.on_sheet = None;
            self.drawing.pick_memo.panels_done();
            if on_sheet {
                self.sheet_canvas(ui);
            } else if self.in_view() {
                self.entered_canvas(ui);
            } else {
                self.canvas(ui);
            }
        });
        self.floating_panels(&ctx);
        self.pattern_browser_floating(&ctx);
        self.dock_drag(&ctx);
        // A new pick: its layer shown, or made current (Preferences → Editing).
        self.follow_pick(now);

        self.dialogs(&ctx);
        self.settle_height(&ctx);
        self.announce_view_changes(now);
        self.update_title(&ctx);
        self.text_was_focused = ctx.text_edit_focused();
        #[cfg(not(target_arch = "wasm32"))]
        control::publish_canvas(
            &ctx,
            overlay::ScreenMap {
                rect: self.drawing.view.canvas_rect,
                camera: self.drawing.view.camera,
            },
        );
        // Panels drawn earlier in the frame may show stale state if a later panel (e.g. the
        // canvas) changed it. egui only repaints on input, so ask for one more frame.
        if self.ui_signature() != before {
            ctx.request_repaint();
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.soak_input(ctx, raw_input);
        keep_pointer_through_alt(ctx, raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(KEY_VIEW, self.view_prefs());
        storage.set_string(KEY_DARK_LOOK, theme::dark_look().key().into());
        self.new_drawing.save(storage);
        keymap::save(storage);
        colour::save_prefs(storage);
        self.save_motion_pref(storage);
        #[cfg(not(target_arch = "wasm32"))]
        self.block_folders.save(storage);
        #[cfg(not(target_arch = "wasm32"))]
        self.blender_app.save(storage);
        // Every open drawing's file is among the recent ones: the next start brings back
        // only the drawing in front and unsaved work, and the rest are opened from there.
        let open: Vec<FilePath> = (0..self.drawing_count())
            .filter_map(|i| self.tab(i)?.file.path.clone())
            .filter(|p| !self.recent.contains(p))
            .collect();
        for path in open {
            self.remember(path);
        }
        let recent: Vec<String> = self
            .recent
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        storage.set_string(KEY_RECENT, recent.join("\n"));
        if self.hold_session {
            // The last session, which couldn't be opened or kept, stays as it was.
        } else {
            self.save_document(storage);
        }
    }

    /// A downloaded update starts installing as Drift goes.
    fn on_exit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        hand_off::stop();
        #[cfg(not(target_arch = "wasm32"))]
        self.leave_blender();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(plan) = self.updates.on_exit.take()
            && let Err(e) = update::install::launch(&plan)
        {
            log::error!("{e}");
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(10)
    }
}

impl DriftApp {
    /// Count this frame's primary click into pairs (see `CanvasView::paired_double`): the
    /// second of two clicks within the double-click time and a few points of each other is
    /// a double-click, and the next click starts a new pair.
    fn pair_clicks(&mut self, ctx: &egui::Context) {
        let (clicked, time, at) = ctx.input(|i| {
            (
                i.pointer.button_clicked(PointerButton::Primary),
                i.time,
                i.pointer.interact_pos(),
            )
        });
        let (delay, reach) = ctx.options(|o| {
            (
                o.input_options.max_double_click_delay,
                o.input_options.max_click_dist,
            )
        });
        let view = &mut self.drawing.view;
        view.paired_double = false;
        if !clicked {
            return;
        }
        let Some(at) = at else {
            return;
        };
        match view.last_click.take() {
            Some((t, p)) if time - t <= delay && p.distance(at) <= reach.max(6.0) => {
                view.paired_double = true;
            }
            _ => view.last_click = Some((time, at)),
        }
    }

    /// Whether `response` was double-clicked this frame, counting clicks in pairs (see
    /// `CanvasView::paired_double`).
    pub(crate) fn double_clicked(&self, response: &egui::Response) -> bool {
        self.drawing.view.paired_double && response.clicked_by(PointerButton::Primary)
    }

    /// Preferences → Interface → Animate solves, as saved with the app's settings.
    fn load_motion_pref(&mut self, storage: &dyn eframe::Storage) {
        if let Some(on) = storage.get_string(KEY_ANIMATE_SOLVES) {
            self.animate_solves = on != "0";
        }
        if let Some(on) = storage.get_string(KEY_G_BASE_POINT) {
            self.g_base_point = on == "1";
        }
        if let Some(on) = storage.get_string(KEY_SHOW_BEGAN) {
            self.show_began = on == "1";
        }
        if let Some(on) = storage.get_string(KEY_SIMPLIFY_IMPORTS) {
            self.simplify_imports = on != "0";
        }
        if let Some(on) = storage.get_string(KEY_SHIFT_CLICK_BASE) {
            self.shift_click_base = on != "0";
        }
        if let Some(nudge) = storage.get_string(KEY_NUDGE) {
            self.set_nudge_pref(&nudge);
        }
        if let Some(size) = storage
            .get_string(KEY_BLOCK_TILES)
            .and_then(|key| app::blocks_ui::BlockTiles::from_key(&key))
        {
            self.block_tiles = size;
        }
    }

    fn save_motion_pref(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string(
            KEY_ANIMATE_SOLVES,
            if self.animate_solves { "1" } else { "0" }.into(),
        );
        storage.set_string(
            KEY_G_BASE_POINT,
            if self.g_base_point { "1" } else { "0" }.into(),
        );
        storage.set_string(
            KEY_SHOW_BEGAN,
            if self.show_began { "1" } else { "0" }.into(),
        );
        storage.set_string(
            KEY_SIMPLIFY_IMPORTS,
            if self.simplify_imports { "1" } else { "0" }.into(),
        );
        storage.set_string(
            KEY_SHIFT_CLICK_BASE,
            if self.shift_click_base { "1" } else { "0" }.into(),
        );
        storage.set_string(KEY_NUDGE, self.nudge_pref());
        storage.set_string(KEY_BLOCK_TILES, self.block_tiles.key().into());
    }
}

/// Format a power-of-ten length compactly, e.g. `0.001`, `10`, `1e6`.
fn format_length(value: f64) -> String {
    if (1e-4..1e5).contains(&value) {
        let decimals = (-value.log10().floor()).max(0.0) as usize;
        format!("{value:.decimals$}")
    } else {
        format!("{value:e}")
    }
}

#[cfg(test)]
mod tests {
    use super::format_length;

    #[test]
    fn select_double_clicks_within_half_a_second_and_drawing_tools_within_0_3() {
        use super::{ToolKind, egui, sync_double_click};
        let ctx = egui::Context::default();
        let delay = |ctx: &egui::Context| ctx.options(|o| o.input_options.max_double_click_delay);
        sync_double_click(&ctx, ToolKind::Select);
        assert_eq!(delay(&ctx), 0.5);
        for tool in [ToolKind::Line, ToolKind::Wall, ToolKind::TangentArc] {
            sync_double_click(&ctx, tool);
            assert_eq!(delay(&ctx), 0.3, "{tool:?}");
        }
        sync_double_click(&ctx, ToolKind::Select);
        assert_eq!(delay(&ctx), 0.5);
        // Set otherwise (as the UI tests do), it holds while the tool stays the same.
        ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.6);
        sync_double_click(&ctx, ToolKind::Select);
        assert_eq!(delay(&ctx), 0.6);
    }

    /// A wrapped string that loses the `\` at the end of a line keeps the next line's indent
    /// as part of its text, and the user reads a run of spaces in the middle of a sentence.
    #[test]
    fn no_string_carries_the_indent_of_a_lost_line_break() {
        fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, found);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    let indent = line.len() - line.trim_start().len();
                    // rustfmt puts a continued line one column past the quote, so the lost
                    // break leaves the space before it and that indent: `indent + 2` spaces,
                    // with the sentence going on after them.
                    let gap = " ".repeat(indent + 2);
                    let lost = line.trim_start().starts_with('"')
                        && line[indent..].match_indices(&gap).any(|(at, _)| {
                            let before = line[indent..at + indent].chars().next_back();
                            let after = line[indent + at + gap.len()..].chars().next();
                            before.is_some_and(|c| c != ' ' && c != '"')
                                && after.is_some_and(|c| c.is_alphanumeric() || c == '(')
                        });
                    if lost {
                        found.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert!(
            found.is_empty(),
            "a string with a run of spaces in it: {found:?}"
        );
    }

    #[test]
    fn benchmark_sketches_solve() {
        let lines = super::run_benchmark();
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.ends_with("ok")), "{lines:#?}");
    }

    #[test]
    fn formats_grid_lengths() {
        assert_eq!(format_length(0.001), "0.001");
        assert_eq!(format_length(1.0), "1");
        assert_eq!(format_length(100.0), "100");
        assert_eq!(format_length(1e6), "1e6");
    }
}
