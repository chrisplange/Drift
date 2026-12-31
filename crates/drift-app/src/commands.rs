//! The command registry: every action Drift offers, in one table.
//!
//! Each command has a stable id, a title and a line of description, palette aliases (AutoCAD's
//! MOVE / M, ROTATE / RO… as well as Drift's own words), a category, its keys, an icon and
//! when it can run. The command palette, the menus (main and right-click), the shortcuts
//! window, the shortcut dispatch and `docs/guide/reference/keyboard-shortcuts.md` are all made
//! from it, so a new tool is added here once and re-binding a key is a one-line change in
//! [`table`].
//!
//! What runs is [`Command`], dispatched by `DriftApp::run_command` (`app/palette.rs`).
//!
//! **The boundary.** The registry dispatches plain commands. Keys that mean something only
//! inside a tool stay with the tools and are listed in [`OTHER_KEYS`] for the shortcuts list:
//! X / Y axis locks, B base point, Tab between typed fields, typed values, G and R while
//! something is picked (a grab or a turn: [`Spec::modal`] shows them), Esc, Enter and the
//! arrows. Ctrl+C / X / V arrive as the system's clipboard events, so they are shown here but
//! handled in `app/edit.rs`. Q's pie is a command whose key the pie reads itself (hold or tap).
//!
//! The keys in [`table`] are Drift's defaults; the user's own keys and presets (#499) are in
//! `keymap.rs`, read through [`Spec::shortcuts`].

use crate::sheet_symbols::SymbolPick;
use drift_core::TableSource;
use std::sync::LazyLock;

use eframe::egui::Key;

use crate::DriftApp;
use crate::app::view_align::AlignTo;
use crate::dock::Panel;
use crate::icons::Glyph;
use drift_edit::distribute::Axis;
use drift_edit::editor::{PickFilter, PickKind};
use drift_edit::stack::Arrange;
use drift_edit::tags::TagKind;
use drift_edit::tools::ToolKind;

/// Something Drift can do. The registry describes each; `DriftApp::run_command` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Tool(ToolKind),
    /// The select tool as Lasso (a drag from nothing draws a lasso).
    LassoSelect,
    /// The Dimension tool in its Angle mode.
    AngleByPoints,
    Arrange(Arrange),
    Toggle(ViewFlag),
    /// Step which relations show their symbols: off, picked only, all.
    Relations,
    /// The relations pie, to click (its key is held to flick, or tapped).
    RelationsPie,
    /// The Selection filter pie, to click (its key is held to flick, or tapped).
    SelectionFilterPie,
    /// The snap pie, to click (its key is held to flick, or tapped).
    SnapPie,
    /// Every kind of snap but the grid's, off or back on.
    ObjectSnaps,
    Panel(Panel),
    HideAllPanels,
    ResetPanels,
    New,
    Open,
    OpenExample,
    /// Close the drawing in front (its tab).
    CloseDrawing,
    /// Bring the next open drawing to the front, or the one before.
    NextDrawing,
    PreviousDrawing,
    ShowStart,
    Save,
    SaveAs,
    Import,
    ExportPdf,
    ExportSvg,
    ExportAi,
    ExportDxf,
    ExportProfiles,
    /// Keep a file of the drawing beside it for Blender to follow, or stop.
    BlenderLink,
    /// Link the drawing, and start Blender with it.
    OpenInBlender,
    ExportModelSvg,
    ExportModelAi,
    ExportModelPdf,
    ExportPng,
    CopyPng,
    Print,
    Undo,
    Redo,
    SelectAll,
    SelectOverlapping,
    Simplify,
    SimplifyOriginal,
    /// Reduce the picked curves, or the whole drawing, to their outline.
    ReduceToOutline,
    /// Pick everything that looks like the one note, dimension or text picked.
    SelectSimilar,
    /// The window that finds words in texts, notes and dimensions, and replaces them.
    FindReplace,
    /// The picked note's or dimension's look, given to the ones clicked next.
    MatchProperties,
    MakePickedLayerCurrent,
    CheckSketch,
    HideAnnotations,
    AnnotationsOffSheets,
    AlignDimensions,
    SpaceDimensions,
    /// Every dimension drawn in one chain with the picked one, picked.
    SelectDimensionChain,
    /// A whole grid at once, from the spaces between its lines.
    GridSystem,
    /// The picked lines made grid lines, named on from those there are.
    MakeGridLines,
    /// On a sheet: the next clicks add a point to the picked dimension's chain.
    AddChainPoint,
    /// On a sheet: the next clicks take a point out of it.
    RemoveChainPoint,
    /// "EQ" in place of the value of every dimension of the chain, or off again.
    ChainEq,
    /// The rest of the turn from an angle by three points.
    OtherAngle,
    /// The picked objects spaced evenly, once: which way, by their centers or their gaps.
    Distribute(Axis, Even),
    /// The window that spaces them by a typed gap.
    DistributeGap,
    /// The handles at the picked joints moved until the curvature matches, once.
    EvenCurvature,
    /// On a sheet: the picked views' and notes' edges or middles put in line.
    AlignOnSheet(AlignTo),
    /// On a sheet: the picked views and notes spaced evenly, across or down the page.
    SpaceOnSheet(Axis, Even),
    ClearRelations,
    ClearDimensions,
    PickFilter(PickFilter),
    Cut,
    Copy,
    Paste,
    PasteInPlace,
    Delete,
    DeleteView,
    RemoveFromSheet,
    /// On a sheet: the picked views drawn over the sheet's other views (`true`), or under
    /// them.
    ArrangeViews(bool),
    /// On a sheet: a tag for each thing of a kind the picked view shows without one.
    TagAll(drift_edit::tags::TagKind),
    /// Turn the picked views on their sheet.
    TurnViews(drift_core::QuarterTurn),
    Duplicate,
    Group,
    Rename,
    Ungroup,
    MakeBlock,
    Explode,
    BlockFromGroup,
    ExplodeToGroup,
    /// The type picker, for the picked copies of a parametric block.
    ChangeType,
    /// The types table of the picked copies' parametric block.
    EditTypes,
    /// Delete the drawing's blocks that have no copies (#615).
    PurgeBlocks,
    /// The block of the picked copy, saved to a file of its own (#775).
    SaveBlock,
    /// A newer version of the picked copies' block, from a file (#872).
    ReplaceBlock,
    /// A block from a file, to place (#775).
    InsertBlock,
    InsertPicture,
    PinPicture,
    UnpinPicture,
    /// A drawing, or a block of one, placed as a block that follows its file (an XREF).
    LinkFile,
    /// The blocks that follow files, and how they stand.
    LinkedFiles,
    /// Views of a 3D model drawn again from its changed file.
    UpdateModelViews,
    /// The built-in block library written to a folder (#775).
    ExportLibrary,
    /// Walls along the picked curves.
    WallsFromCurves,
    /// Walls found among the picked lines (pairs of faces).
    WallsFromLines,
    /// The picked walls as plain geometry.
    ExplodeWalls,
    /// The picked offsets' curves as plain curves, no longer following their source (#247).
    DetachOffset,
    /// The picked sweeps' lines as plain curves, no longer following their path (#1013).
    DetachSweep,
    /// Two picked walls' nearest ends joined (an L or a T).
    JoinWalls,
    /// X and Y follow the picked line or block copy, or global coordinates.
    CoordinateBase,
    /// The picked area fill's corners that touch but aren't one point, joined (#202).
    JoinCorners,
    /// The picked closed shapes added, subtracted, intersected or divided (#754).
    Combine(drift_edit::combine::Op),
    /// The picked points made one, at the active point or at their centre.
    Weld(drift_edit::weld::WeldAt),
    /// The picked shape's fill picked on its own, as a double-click inside it does (#223).
    EditFill,
    /// The picked walls' ends set not to join.
    UnjoinWalls,
    /// Grab the selection (G).
    Move,
    /// Turn the selection (R with a selection).
    Rotate,
    /// Scale with the selection's handles.
    Scale,
    /// The Inspector's array of the selection: linear, or (true) circular.
    Array(bool),
    /// An array of the selection along a path, picked next.
    PathArray,
    /// Save the drawing as a new option: the whole sketch, or the values only.
    SaveOption(bool),
    ApplyOption(drift_core::VariantId),
    /// Show or hide an option's ghost.
    GhostOption(drift_core::VariantId),
    Construction,
    ZoomToFit,
    ZoomToSelection,
    ZoomLifeSize,
    /// The model's annotations as big as they print.
    ZoomPrintSize,
    SheetPreview,
    BackToSheet,
    Palette,
    Shortcuts,
    Preferences,
    DrawingSettings,
    /// The window with the drawing's keynotes, and the picker that puts one on a sheet.
    Keynotes,
    Keynote,
    /// The window with the drawing's categories.
    Categories,
    /// Make the sheets' own revisions the drawing's.
    CollectRevisions,
    SheetSetup,
    RenumberSheets,
    /// Lock what is picked on the sheet shown, or unlock it.
    LockOnSheet(bool),
    TracePreviousSheet,
    StopTracing,
    /// Put a symbol on the sheet shown.
    SheetSymbol(crate::sheet_symbols::SymbolPick),
    /// Draw a revision cloud on the sheet shown.
    SheetCloud,
    /// Put a table of this on the sheet's paper.
    SheetTable(drift_core::TableSource),
    About,
    UserGuide,
    ReportProblem,
    ShowLogs,
    Benchmark,
    Theme(crate::theme::Look),
}

/// What Distribute makes even.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Even {
    Centers,
    Gaps,
}

/// On/off view settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewFlag {
    Grid,
    Axes,
    Snap,
    SmartGuides,
    Thin,
    Status,
    Endpoints,
    Dimensions,
    Hidden,
    Free,
    Combs,
    Crops,
    /// The guide lines of sheets' title block masters.
    SheetGuides,
    AutoRelations,
    AutoMerge,
    /// A click picks the whole chain a curve belongs to, not the curve alone (#924).
    PickChains,
    /// Walls' centrelines shown.
    Centrelines,
}

/// Where a command belongs: its menu, and its section in the palette and the shortcuts list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    File,
    Edit,
    View,
    Draw,
    /// Walls, and later doors, windows and rooms; blocks.
    Build,
    Modify,
    Annotate,
    Arrange,
    Layers,
    Help,
    Labs,
}

impl Category {
    pub(crate) const ALL: [Category; 11] = [
        Category::File,
        Category::Edit,
        Category::View,
        Category::Draw,
        Category::Build,
        Category::Modify,
        Category::Annotate,
        Category::Arrange,
        Category::Layers,
        Category::Help,
        Category::Labs,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Category::File => "File",
            Category::Edit => "Edit",
            Category::View => "View",
            Category::Draw => "Draw",
            Category::Build => "Build",
            Category::Modify => "Modify",
            Category::Annotate => "Annotate",
            Category::Arrange => "Arrange",
            Category::Layers => "Layers",
            Category::Help => "Help",
            Category::Labs => "Labs",
        }
    }
}

/// A key with modifiers. `command` is Ctrl (⌘ on macOS); `typed` matches the character the
/// key types (? is Shift+/ on most layouts but not all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shortcut {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub typed: bool,
    pub key: Key,
}

const fn keys(command: bool, shift: bool, alt: bool, key: Key) -> Shortcut {
    Shortcut {
        command,
        shift,
        alt,
        typed: false,
        key,
    }
}
const fn plain(key: Key) -> Shortcut {
    keys(false, false, false, key)
}
const fn shift(key: Key) -> Shortcut {
    keys(false, true, false, key)
}
const fn alt(key: Key) -> Shortcut {
    keys(false, false, true, key)
}
const fn shift_alt(key: Key) -> Shortcut {
    keys(false, true, true, key)
}
const fn cmd(key: Key) -> Shortcut {
    keys(true, false, false, key)
}
const fn cmd_shift(key: Key) -> Shortcut {
    keys(true, true, false, key)
}
const fn typed(key: Key) -> Shortcut {
    Shortcut {
        typed: true,
        ..plain(key)
    }
}

impl Shortcut {
    /// How it reads: "Ctrl+Shift+Z" (⇧⌘Z on a Mac), "Shift+G", "Alt+D", "W".
    pub(crate) fn text(self, mac: bool) -> String {
        let name = key_name(self.key, mac);
        if self.typed {
            return name.to_owned();
        }
        if self.command {
            return cmd_text(name, self.shift, mac);
        }
        let mut out = String::new();
        if self.shift {
            out.push_str("Shift+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        out.push_str(name);
        out
    }

    /// How many modifiers it takes (the more specific shortcuts are tried first, as egui's
    /// matching ignores extra Shift and Alt).
    fn weight(self) -> u8 {
        self.command as u8 + self.shift as u8 + self.alt as u8
    }

    /// A single letter or key with no modifiers (as typed into the palette).
    pub(crate) fn single(self) -> Option<char> {
        let name = self.key.name();
        (!self.command && !self.shift && !self.alt && !self.typed && name.chars().count() == 1)
            .then(|| name.chars().next())
            .flatten()
    }
}

/// A Ctrl shortcut as the platform writes it: ⌘ / ⇧ on macOS, Ctrl / Shift elsewhere.
pub(crate) fn cmd_text(key: &str, shift: bool, mac: bool) -> String {
    if mac {
        format!("{}⌘{key}", if shift { "⇧" } else { "" })
    } else {
        format!("Ctrl+{}{key}", if shift { "Shift+" } else { "" })
    }
}

fn key_name(key: Key, mac: bool) -> &'static str {
    match key {
        Key::Quote => "'",
        Key::Backslash => "\\",
        Key::Comma => ",",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Questionmark => "?",
        Key::Delete if mac => "⌫",
        Key::Delete => "Del",
        _ => key.name(),
    }
}

/// When a command can run (menus grey it out, the palette dims it and says why).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum When {
    Always,
    /// Geometry, block copies or annotations picked.
    Picked,
    /// Geometry or block copies picked.
    Selection,
    /// Geometry picked.
    Curves,
    /// Something Duplicate copies: geometry, or on a sheet its views, notes and dimensions.
    Duplicable,
    /// What Delete takes: what [`When::Picked`] is, or a room.
    Deletable,
    /// Something Copy and Cut take: what [`When::Picked`] is, or on a sheet a view too.
    Copyable,
    /// Geometry picked, or a drawing tool in hand (it then draws construction geometry).
    ConstructionTarget,
    TwoCurves,
    Grouped,
    /// Something picked on the sheet shown that isn't locked.
    LockableOnSheet,
    /// Something that is.
    LockedOnSheet,
    ConvertibleGroup,
    Copies,
    /// A picture picked that isn't pinned.
    UnpinnedPicture,
    /// A pinned picture picked.
    PinnedPicture,
    /// Copies of one parametric block picked (and nothing else).
    TypedCopies,
    /// The drawing has a block with no copies.
    UnusedBlocks,
    Clipboard,
    CanUndo,
    CanRedo,
    Arrangeable,
    RelationsOnSelection,
    DimensionsOnSelection,
    AlignableDimensions,
    SpaceableDimensions,
    /// A dimension picked: the model's, or on a sheet the sheet's own.
    PickedDimension,
    /// One angle by three points picked, that no formula sets.
    OtherAngle,
    /// A sheet's own dimension along a line picked.
    SheetChain,
    /// A sheet is traced under the one shown.
    Tracing,
    /// Three or more objects picked.
    Distributable,
    /// A joint of a pen curve and another curve picked.
    EvenJoint,
    /// Two or more views and notes picked on the sheet shown.
    AlignableOnSheet,
    /// Three or more of them.
    SpaceableOnSheet,
    PickedAnnotations,
    /// One note or dimension picked, in the model or on the sheet shown: or Match properties
    /// in hand (the command then lets it go).
    MatchSource,
    /// One note or dimension picked, in the model or on the sheet shown, or one text.
    SimilarSource,
    /// Walls picked.
    Walls,
    /// An offset is picked (all of its pieces).
    Offsets,
    Sweeps,
    /// A view picked: its crop in the model (nothing else picked), or on the sheet shown.
    PickedView,
    /// A view picked on the sheet shown.
    ViewOnSheet,
    /// An area fill picked whose outline's corners touch but aren't joined.
    JoinableCorners,
    /// One straight line or block copy picked, or one set as the coordinate base.
    CoordinateBase,
    /// A line picked that could be a grid line: not a wall's, and not one already.
    LinesForGrid,
    /// The drawing has views of a 3D model that remember their file.
    ModelViews,
    /// Two or more closed shapes picked. (Or things that can't be combined with them: it says
    /// why when it is run.)
    ClosedShapes,
    /// Two or more points picked, the one to weld to picked last.
    WeldToActive,
    /// Two or more points picked.
    WeldPoints,
    /// A shape with a fill picked whole (its fill can be picked on its own).
    FilledShape,
    /// The model on the canvas, not a sheet.
    Model,
    /// A sheet on the canvas.
    Sheet,
    /// The model on the canvas, got to from a sheet with Zoom to view.
    BackToSheet,
    /// Only in development builds (and hidden elsewhere).
    Debug,
    /// Only on the desktop (hidden in the browser).
    Desktop,
}

impl When {
    pub(crate) fn holds(self, app: &mut DriftApp) -> bool {
        let ed = &app.drawing.editor;
        let curves = !ed.selection.is_empty();
        let selection = curves || !ed.selected_instances.is_empty();
        match self {
            When::Always => true,
            When::Duplicable if app.drawing.view.sheet_preview => app.picks_on_sheet(),
            When::Duplicable => selection,
            When::Copyable if app.drawing.view.sheet_preview => app.picks_on_sheet(),
            When::Picked if app.drawing.view.sheet_preview => {
                !app.picked_sheet_annotations().is_empty()
            }
            When::Deletable => When::Picked.holds(app) || app.picked_room().is_some(),
            When::Picked | When::Copyable => selection || ed.picks_annotations(),
            When::Selection => selection,
            When::Curves => curves,
            When::ConstructionTarget => curves || app.tool.kind().draws_curves(),
            When::TwoCurves if app.drawing.view.sheet_preview => app.sheet_holds()[0],
            When::Grouped if app.drawing.view.sheet_preview => app.sheet_holds()[1],
            When::LockableOnSheet => app.sheet_holds()[2],
            When::LockedOnSheet => app.sheet_holds()[3],
            When::TwoCurves => ed.selection.len() >= 2,
            When::Grouped => ed.selection.iter().any(|id| ed.doc.group_of(*id).is_some()),
            When::ConvertibleGroup => ed.convertible_group().is_some(),
            When::Copies => !ed.selected_instances.is_empty(),
            When::UnpinnedPicture | When::PinnedPicture => ed
                .selected_underlay
                .filter(|id| ed.is_placed_picture(*id))
                .is_some_and(|id| ed.picture_pinned(id) == (self == When::PinnedPicture)),
            When::TypedCopies => ed.picked_parametric_block().is_some(),
            When::UnusedBlocks => !ed.unused_blocks().is_empty(),
            When::Clipboard if app.drawing.view.sheet_preview => {
                app.drawing.view.sheet_clipboard.is_some()
            }
            When::Clipboard => app.clipboard.is_some(),
            When::CanUndo => ed.history.can_undo(),
            When::CanRedo => ed.history.can_redo(),
            When::Arrangeable if app.drawing.view.sheet_preview => {
                !app.picked_sheet_annotations().is_empty()
            }
            When::Arrangeable => app.drawing.editor.can_arrange(),
            When::RelationsOnSelection => !ed.selection_constraints().0.is_empty(),
            When::DimensionsOnSelection => !ed.selection_constraints().1.is_empty(),
            When::AlignableDimensions => app.can_align_dimensions().0,
            When::SpaceableDimensions => app.can_align_dimensions().1,
            When::PickedDimension => app.dimension_picked(),
            When::OtherAngle => app.other_angle_picked(),
            When::SheetChain => app.sheet_chain_picked(),
            When::Distributable => app.can_distribute(),
            When::EvenJoint => app.can_even_curvature(),
            When::AlignableOnSheet => app.can_align_on_sheet().0,
            When::SpaceableOnSheet => app.can_align_on_sheet().1,
            When::PickedAnnotations => !app.picked_annotations().is_empty(),
            When::MatchSource => app.matching_properties() || app.one_annotated().is_some(),
            When::SimilarSource => app.can_select_similar(),
            When::Walls => !app.drawing.editor.selected_walls().is_empty(),
            When::Offsets => !app.drawing.editor.selected_offsets().is_empty(),
            When::Sweeps => !app.drawing.editor.selected_sweeps().is_empty(),
            When::PickedView => {
                app.drawing
                    .picked_view
                    .is_some_and(|v| ed.doc.view(v).is_some())
                    && if app.drawing.view.sheet_preview {
                        When::ViewOnSheet.holds(app)
                    } else {
                        !selection && app.drawing.selected_constraint.is_none()
                    }
            }
            When::ViewOnSheet => {
                app.drawing.view.sheet_preview
                    && app.drawing.view.sheet_pick == crate::app::sheet_editor::SheetPick::View
                    && app
                        .current_sheet()
                        .and_then(|id| app.drawing.editor.doc.sheet(id))
                        .is_some_and(|s| !s.viewports.is_empty())
            }
            When::JoinableCorners => app.drawing.editor.joinable_fill().is_some(),
            When::CoordinateBase => app.base_to_set().is_some() || app.base_axes().is_some(),
            When::LinesForGrid => {
                !app.drawing.view.sheet_preview && !ed.lines_for_grid().is_empty()
            }
            When::ModelViews => app.has_model_views(),
            When::ClosedShapes => app.can_combine() != Err(drift_edit::combine::NoCombine::Few),
            When::WeldToActive => ed.can_weld(drift_edit::weld::WeldAt::Active),
            When::WeldPoints => ed.can_weld(drift_edit::weld::WeldAt::Centre),
            When::FilledShape => app.drawing.editor.picked_shape_fill().is_some(),
            When::Model => !app.drawing.view.sheet_preview,
            When::Sheet => app.drawing.view.sheet_preview && app.current_sheet().is_some(),
            When::BackToSheet => app.back_sheet().is_some(),
            When::Tracing => app.tracing(),
            When::Desktop => cfg!(not(target_arch = "wasm32")),
            When::Debug => cfg!(debug_assertions),
        }
    }

    /// Why it can't run, for the palette and repeat-last.
    pub(crate) fn reason(self) -> &'static str {
        match self {
            When::Always | When::Debug | When::Desktop => "",
            When::Picked
            | When::Deletable
            | When::Duplicable
            | When::Copyable
            | When::Selection => "Pick something first",
            When::Curves => "Pick some curves first",
            When::ConstructionTarget => "Pick some curves, or take a drawing tool",
            When::TwoCurves => "Pick two or more things",
            When::LockableOnSheet => "Pick something on a sheet",
            When::LockedOnSheet => "Pick something locked on a sheet",
            When::Grouped => "Pick something in a group",
            When::ConvertibleGroup => "Pick a group",
            When::Copies => "Pick a block copy",
            When::UnpinnedPicture => "Pick a picture that isn't pinned",
            When::PinnedPicture => "Pick a pinned picture",
            When::TypedCopies => "Pick copies of one parametric block",
            When::UnusedBlocks => "Every block in the drawing is in use",
            When::Clipboard => "Nothing copied yet",
            When::CanUndo => "Nothing to undo",
            When::CanRedo => "Nothing to redo",
            When::Arrangeable => "Pick something to arrange",
            When::RelationsOnSelection => "The selection has no relations",
            When::DimensionsOnSelection => "The selection has no dimensions",
            When::AlignableDimensions => "Pick two or more parallel dimensions",
            When::SpaceableDimensions => "Pick three or more stacked parallel dimensions",
            When::PickedDimension => "Pick a dimension",
            When::OtherAngle => "Pick one angle by three points that no formula sets",
            When::SheetChain => "Pick a dimension along a line on a sheet",
            When::Distributable => "Pick three or more objects on the model",
            When::EvenJoint => "Pick a point where a pen curve meets another curve",
            When::AlignableOnSheet => "Pick two or more views, notes or tables on a sheet",
            When::SpaceableOnSheet => "Pick three or more views, notes or tables on a sheet",
            When::PickedAnnotations => "Pick some dimensions or notes",
            When::MatchSource => "Pick one note or dimension first",
            When::SimilarSource => "Pick one note, dimension or text first",
            When::Walls => "Pick a wall",
            When::Offsets => "Pick an offset",
            When::Sweeps => "Pick a sweep",
            When::PickedView => "Pick a view's crop, or a view on a sheet",
            When::ViewOnSheet => "Pick a view on a sheet",
            When::JoinableCorners => "Pick an area fill whose corners aren't joined",
            When::CoordinateBase => "Pick one straight line or block copy",
            When::LinesForGrid => "Pick some lines first",
            When::ModelViews => {
                "The drawing has no views of a 3D model (they are in Preferences \u{2192} \
                 Experimental)"
            }
            When::ClosedShapes => "Pick two or more closed shapes",
            When::WeldToActive => "Pick two or more points, the one to weld to last",
            When::WeldPoints => "Pick two or more points",
            When::FilledShape => "Pick a shape that has a fill",
            When::Model => "Only on the model, not on a sheet",
            When::Sheet => "Show a sheet first",
            When::BackToSheet => "Go from a sheet to one of its views in the model first",
            When::Tracing => "No sheet is traced: right-click a sheet's tab to trace it",
        }
    }

    /// Not offered at all in this build.
    pub(crate) fn hidden(self) -> bool {
        (self == When::Debug && !cfg!(debug_assertions))
            || (self == When::Desktop && cfg!(target_arch = "wasm32"))
    }
}

/// How a shortcut is guarded when pressed on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guard {
    Any,
    /// Not while a tool is in the middle of something.
    Idle,
    /// Idle, and no widget has the keyboard.
    IdleUnfocused,
}

/// A small picture for the palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Tool(ToolKind),
    Glyph(Glyph),
}

/// One command in the registry.
#[derive(Clone, Debug)]
pub(crate) struct Spec {
    /// Stable: for links, tests and (later) user key bindings.
    #[cfg_attr(not(test), allow(dead_code))]
    pub id: &'static str,
    pub command: Command,
    pub category: Category,
    pub title: &'static str,
    /// The menu's shorter label, when it differs ("PDF…" in File → Export).
    pub menu: &'static str,
    pub description: &'static str,
    /// Exact names the palette ranks first: AutoCAD's command names and aliases.
    pub aliases: &'static [&'static str],
    /// More words the palette searches.
    pub words: &'static str,
    /// The keys Drift comes with, the first one shown in menus. What runs it is
    /// [`Spec::shortcuts`]: the user's keys (#499).
    pub default_keys: &'static [Shortcut],
    /// Whether the user can give it other keys (the clipboard's keys are the system's).
    pub assignable: bool,
    /// Whether the registry dispatches the keys (Ctrl+C / X / V come as clipboard events).
    pub dispatched: bool,
    /// Pressed on the canvas: the Ctrl shortcuts act before a text field is checked for.
    pub global: bool,
    /// Pressed on the canvas: acts during a grab or a turn too.
    pub in_grab: bool,
    /// Once per press, not per key repeat.
    pub once: bool,
    pub guard: Guard,
    /// Keys a tool handles itself, shown with the command ("G", "R with a selection").
    pub modal: &'static str,
    pub icon: Option<Icon>,
    pub when: When,
    /// Enter or Space with nothing in hand does it again.
    pub repeatable: bool,
}

impl Spec {
    fn new(
        id: &'static str,
        category: Category,
        command: Command,
        title: &'static str,
        description: &'static str,
    ) -> Spec {
        let icon = match command {
            Command::Tool(kind) => Some(Icon::Tool(kind)),
            Command::Panel(p) => Some(Icon::Glyph(crate::app::dock_ui::glyph(p))),
            Command::Delete => Some(Icon::Glyph(Glyph::Delete)),
            Command::Move => Some(Icon::Glyph(Glyph::Move)),
            Command::Rotate => Some(Icon::Glyph(Glyph::Rotate)),
            Command::Scale => Some(Icon::Glyph(Glyph::Scale)),
            Command::Array(_) | Command::PathArray => Some(Icon::Glyph(Glyph::Array)),
            Command::LassoSelect => Some(Icon::Glyph(Glyph::Lasso)),
            Command::AngleByPoints => Some(Icon::Tool(ToolKind::Dimension)),
            Command::WallsFromCurves | Command::WallsFromLines => Some(Icon::Tool(ToolKind::Wall)),
            _ => None,
        };
        Spec {
            id,
            command,
            category,
            title,
            menu: title,
            description,
            aliases: &[],
            words: "",
            default_keys: &[],
            assignable: true,
            dispatched: true,
            global: false,
            in_grab: false,
            once: false,
            guard: Guard::Any,
            modal: "",
            icon,
            when: When::Always,
            repeatable: matches!(
                category,
                Category::Draw
                    | Category::Build
                    | Category::Modify
                    | Category::Annotate
                    | Category::Arrange
            ),
        }
    }

    fn keys(mut self, keys: &'static [Shortcut]) -> Self {
        self.default_keys = keys;
        self
    }
    fn global(mut self) -> Self {
        self.global = true;
        self
    }
    fn in_grab(mut self) -> Self {
        self.in_grab = true;
        self
    }
    fn once(mut self) -> Self {
        self.once = true;
        self
    }
    fn guard(mut self, guard: Guard) -> Self {
        self.guard = guard;
        self
    }
    /// Shown, but the system's clipboard events do it.
    fn clipboard(mut self) -> Self {
        self.dispatched = false;
        self.assignable = false;
        self
    }
    /// Its keys are read where they act (Q's pie: hold or tap), not by the dispatch.
    fn own_keys(mut self) -> Self {
        self.dispatched = false;
        self
    }
    fn modal(mut self, keys: &'static str) -> Self {
        self.modal = keys;
        self
    }
    fn aliases(mut self, aliases: &'static [&'static str]) -> Self {
        self.aliases = aliases;
        self
    }
    fn words(mut self, words: &'static str) -> Self {
        self.words = words;
        self
    }
    fn menu(mut self, label: &'static str) -> Self {
        self.menu = label;
        self
    }
    fn when(mut self, when: When) -> Self {
        self.when = when;
        self
    }
    fn repeat(mut self, on: bool) -> Self {
        self.repeatable = on;
        self
    }

    /// Whether it can ever do anything with this canvas, a sheet (`sheet`) or the model.
    /// The top bar's menus leave out what can't; what only lacks a pick is shown greyed.
    /// (The palette lists everything.)
    pub(crate) fn on_canvas(&self, sheet: bool) -> bool {
        use When as W;
        if matches!(
            self.when,
            W::Sheet
                | W::ViewOnSheet
                | W::SheetChain
                | W::LockableOnSheet
                | W::LockedOnSheet
                | W::AlignableOnSheet
                | W::SpaceableOnSheet
        ) {
            return sheet;
        }
        if !sheet {
            return true;
        }
        if let Command::Tool(kind) = self.command {
            // (The paper has one arc, from its centre: the other two arcs are it, under
            // names that say otherwise.)
            return crate::app::sheet_draw::works_on_sheet(kind)
                && !matches!(kind, ToolKind::ThreePointArc | ToolKind::TangentArc);
        }
        // These work on what is picked in the model, or start a tool of the model's.
        // (A block from a file goes on the paper as a symbol, so it stays.)
        !matches!(
            self.when,
            W::Model
                | W::LinesForGrid
                | W::Walls
                | W::Curves
                | W::ConstructionTarget
                | W::ConvertibleGroup
                | W::Copies
                | W::TypedCopies
                | W::Selection
                | W::Distributable
                | W::UnpinnedPicture
                | W::PinnedPicture
                | W::CoordinateBase
                | W::JoinableCorners
                | W::WeldToActive
                | W::WeldPoints
                | W::EvenJoint
                | W::ClosedShapes
                | W::Offsets
                | W::Sweeps
                | W::FilledShape
        ) && !matches!(
            self.command,
            Command::Move
                | Command::ZoomToSelection
                | Command::InsertPicture
                | Command::HideAnnotations
                | Command::AnnotationsOffSheets
        )
    }

    /// The keys as a menu shows them: the first shortcut, or a tool's modal key. A tool in
    /// a cycle (C: circle, ellipse, partial ellipse) shows the cycle's key.
    pub(crate) fn key_text(&self, mac: bool) -> String {
        if let Some(k) = self.shortcuts().first() {
            return k.text(mac);
        }
        if !self.modal.is_empty() {
            return self.modal.split(' ').next().unwrap_or_default().to_owned();
        }
        match self.command {
            Command::Tool(kind) if kind.cycle_head() != kind => {
                spec(Command::Tool(kind.cycle_head())).map_or_else(String::new, |s| s.key_text(mac))
            }
            _ => String::new(),
        }
    }

    /// Every key, for the shortcuts list: "Ctrl+Shift+Z / Ctrl+Y", or the modal keys.
    pub(crate) fn all_keys(&self, mac: bool) -> String {
        let keys = self.shortcuts();
        if keys.is_empty() {
            return self.modal.to_owned();
        }
        let keys: Vec<String> = keys.iter().map(|k| k.text(mac)).collect();
        keys.join(" / ")
    }

    /// Its keys now: the user's (#499), Drift's own until changed.
    pub(crate) fn shortcuts(&self) -> Vec<Shortcut> {
        crate::keymap::with(|m| m.keys_of(self))
    }

    /// What the shortcuts list says it does: the description, and a cycle's other tools.
    pub(crate) fn does(&self) -> String {
        let mut out = self.description.to_owned();
        if let Command::Tool(kind) = self.command
            && let Some(again) = cycle_hint(kind)
            && !self.description.contains(" again")
        {
            out.push_str(". ");
            out.push_str(&again);
        }
        out
    }
}

/// The key the command `id` has now ("" for none), for hints that name it.
pub(crate) fn key_of(id: &str) -> String {
    spec_by_id(id).map_or_else(String::new, |s| s.key_text(cfg!(target_os = "macos")))
}

/// " · Shift+G": the key the command `id` has now, to end a tooltip ("" for none).
pub(crate) fn key_suffix(id: &str) -> String {
    let key = key_of(id);
    if key.is_empty() {
        key
    } else {
        format!(" · {key}")
    }
}

/// The registry, in menu order within each category.
pub(crate) fn registry() -> &'static [Spec] {
    static REGISTRY: LazyLock<Vec<Spec>> = LazyLock::new(table);
    &REGISTRY
}

/// The registry's entry for a command (`None` for an option's own entries, which come from
/// the drawing).
pub(crate) fn spec(command: Command) -> Option<&'static Spec> {
    registry().iter().find(|s| s.command == command)
}

/// Ids a command had before, and the id it has now: links, saved key bindings and history
/// that name the old one still find it.
const OLD_IDS: &[(&str, &str)] = &[
    ("modify.linear_pattern", "modify.linear_array"),
    ("modify.circular_pattern", "modify.circular_array"),
];

/// The registry's entry with the stable id `id`, or the one an old id now names.
pub(crate) fn spec_by_id(id: &str) -> Option<&'static Spec> {
    let id = OLD_IDS
        .iter()
        .find(|(old, _)| *old == id)
        .map_or(id, |(_, new)| new);
    registry().iter().find(|s| s.id == id)
}

/// A place on the tool rail: a command, and the commands in its flyout (a family: the circle's
/// ellipses, Trim's Extend and Split). The slot shows whichever of them was used last.
pub(crate) struct Slot {
    pub head: Command,
    pub more: &'static [Command],
}

impl Slot {
    const fn one(head: Command) -> Slot {
        Slot { head, more: &[] }
    }

    /// The head, then the flyout.
    pub(crate) fn commands(&self) -> impl Iterator<Item = Command> + '_ {
        std::iter::once(self.head).chain(self.more.iter().copied())
    }

    /// [`commands`](Self::commands) without those this build doesn't offer.
    pub(crate) fn offered(&self) -> impl Iterator<Item = Command> + '_ {
        self.commands()
            .filter(|c| spec(*c).is_none_or(|s| !s.when.hidden()))
    }

    /// Whether it has a flyout in this build.
    pub(crate) fn is_family(&self) -> bool {
        self.offered().nth(1).is_some()
    }

    pub(crate) fn holds(&self, command: Command) -> bool {
        self.commands().any(|c| c == command)
    }
}

/// A group of places on the tool rail: the menu its commands are in (none for Select), and
/// the caption over it when the rail shows names (none: a hairline).
pub(crate) struct RailGroup {
    #[cfg_attr(not(test), allow(dead_code))]
    pub category: Option<Category>,
    pub caption: Option<&'static str>,
    pub slots: &'static [Slot],
}

/// The tool rail, in the menus' order (one menu can be more than one group: Modify's
/// transforms and its edits, as Rhino, Onshape and Illustrator keep them apart). At the top,
/// apart from the menus: Select, and Measure, which adds nothing to the drawing either.
/// Commands left off it are in the menus and the palette only.
pub(crate) const RAIL: &[RailGroup] = {
    use Command as K;
    use ToolKind as T;
    const fn tool(kind: ToolKind) -> Command {
        Command::Tool(kind)
    }
    &[
        RailGroup {
            category: None,
            caption: None,
            slots: &[
                Slot {
                    head: tool(T::Select),
                    more: &[K::LassoSelect],
                },
                Slot::one(tool(T::Measure)),
            ],
        },
        RailGroup {
            category: Some(Category::Draw),
            caption: Some("Draw"),
            slots: &[
                Slot::one(tool(T::Line)),
                Slot::one(tool(T::Pen)),
                Slot {
                    head: tool(T::Rectangle),
                    more: &[tool(T::Polygon), tool(T::Slot)],
                },
                Slot {
                    head: tool(T::Circle),
                    more: &[tool(T::Ellipse), tool(T::EllipseArc)],
                },
                Slot {
                    head: tool(T::ThreePointArc),
                    more: &[tool(T::TangentArc), tool(T::Arc)],
                },
                Slot::one(tool(T::Point)),
                Slot::one(tool(T::Text)),
                Slot::one(tool(T::Fill)),
            ],
        },
        RailGroup {
            category: Some(Category::Build),
            caption: Some("Build"),
            slots: &[
                Slot {
                    head: tool(T::Wall),
                    more: &[K::WallsFromCurves, K::WallsFromLines, tool(T::Sweep)],
                },
                Slot {
                    head: tool(T::Opening),
                    more: &[tool(T::Room)],
                },
                Slot::one(tool(T::Block)),
            ],
        },
        RailGroup {
            category: Some(Category::Modify),
            caption: Some("Transform"),
            slots: &[
                Slot::one(K::Move),
                Slot::one(K::Rotate),
                Slot::one(K::Scale),
                Slot {
                    head: tool(T::Mirror),
                    more: &[tool(T::Align)],
                },
                Slot {
                    head: K::Array(false),
                    more: &[K::Array(true), K::PathArray],
                },
            ],
        },
        RailGroup {
            category: Some(Category::Modify),
            caption: Some("Modify"),
            slots: &[
                Slot::one(tool(T::Offset)),
                Slot {
                    head: tool(T::Trim),
                    more: &[tool(T::Extend), tool(T::Split)],
                },
                Slot {
                    head: tool(T::Fillet),
                    more: &[tool(T::Chamfer)],
                },
            ],
        },
        RailGroup {
            category: Some(Category::Annotate),
            caption: Some("Annotate"),
            slots: &[
                Slot {
                    head: tool(T::Dimension),
                    more: &[tool(T::Ordinate), tool(T::Spot)],
                },
                Slot {
                    head: tool(T::Note),
                    more: &[tool(T::Callout)],
                },
                Slot {
                    head: tool(T::Section),
                    more: &[tool(T::Elevation), tool(T::Grid), tool(T::CentreMark)],
                },
                Slot::one(tool(T::View)),
            ],
        },
    ]
};

pub(crate) fn rail_slot(command: Command) -> Option<&'static Slot> {
    RAIL.iter()
        .flat_map(|g| g.slots.iter())
        .find(|s| s.holds(command))
}

/// Where a category's menu has separators: round each family of the rail, and between the
/// rail's commands and the rest. Returns the commands a separator goes before.
pub(crate) fn menu_breaks(category: Category) -> Vec<Command> {
    let mut breaks = Vec::new();
    // The previous command's slot (by address), and whether it was a family.
    let mut last: Option<Option<*const Slot>> = None;
    let mut last_family = false;
    for spec in registry().iter().filter(|s| s.category == category) {
        let slot = rail_slot(spec.command);
        let here = slot.map(|s| s as *const Slot);
        let family = slot.is_some_and(|s| s.is_family());
        if let Some(prev) = last
            && prev != here
            && (family || last_family || here.is_none() != prev.is_none())
        {
            breaks.push(spec.command);
        }
        last = Some(here);
        last_family = family;
    }
    breaks
}

/// The key that picks a tool, for its tooltip and the toolbar (`None` for a tool in a cycle
/// other than the first, and a tool with no key).
pub(crate) fn tool_key(kind: ToolKind) -> Option<Shortcut> {
    spec(Command::Tool(kind))?.shortcuts().first().copied()
}

/// The single key that picks a tool (`None` for Shift+T and tools without a key). A tool in
/// a cycle has the cycle's key.
fn tool_char(kind: ToolKind) -> Option<char> {
    tool_key(kind.cycle_head())?.single()
}

/// For a tool in a cycle (C: circle, ellipse, partial ellipse), how its key steps through
/// the cycle.
pub(crate) fn cycle_hint(kind: ToolKind) -> Option<String> {
    let key = tool_char(kind)?;
    let cycle: Vec<&str> = ToolKind::ALL
        .iter()
        .filter(|k| tool_char(**k) == Some(key))
        .map(|k| k.label())
        .collect();
    (cycle.len() > 1).then(|| {
        format!(
            "{key} again switches through: {}",
            cycle.join(", ").to_lowercase()
        )
    })
}

/// The registry's table. Re-binding a key is changing its `.keys(...)` here; the tests catch
/// two commands on one key.
fn table() -> Vec<Spec> {
    use Category as C;
    use Command as K;
    let tool = |id, category, kind: ToolKind| {
        Spec::new(
            id,
            category,
            Command::Tool(kind),
            kind.label(),
            kind.description(),
        )
    };
    vec![
        // File.
        Spec::new(
            "file.new",
            C::File,
            K::New,
            "New sketch",
            "Start a new, empty drawing",
        )
        .menu("New")
        .keys(const { &[cmd(Key::N)] })
        .global()
        .aliases(&["NEW", "QNEW"]),
        Spec::new(
            "file.open",
            C::File,
            K::Open,
            "Open…",
            "Open a Drift sketch, or a drawing to import",
        )
        .keys(const { &[cmd(Key::O)] })
        .global()
        .aliases(&["OPEN"]),
        Spec::new(
            "file.open_example",
            C::File,
            K::OpenExample,
            "Open example",
            "A sample drawing to look around in",
        ),
        Spec::new(
            "file.start_panel",
            C::File,
            K::ShowStart,
            "Show the start panel",
            "New, recent and example drawings, over an empty sketch",
        ),
        Spec::new(
            "file.close",
            C::File,
            K::CloseDrawing,
            "Close drawing",
            "Close the drawing in front; the others stay open",
        )
        .menu("Close")
        .keys(const { &[cmd(Key::W)] })
        .global()
        .aliases(&["CLOSE"]),
        Spec::new(
            "file.next_drawing",
            C::File,
            K::NextDrawing,
            "Next drawing",
            "Bring the next open drawing to the front (also Ctrl+Tab)",
        ),
        Spec::new(
            "file.previous_drawing",
            C::File,
            K::PreviousDrawing,
            "Previous drawing",
            "Bring the open drawing before this one to the front (also Ctrl+Shift+Tab)",
        ),
        Spec::new("file.save", C::File, K::Save, "Save", "Save the drawing")
            .keys(const { &[cmd(Key::S)] })
            .global()
            .aliases(&["SAVE", "QSAVE"]),
        Spec::new(
            "file.save_as",
            C::File,
            K::SaveAs,
            "Save as…",
            "Save the drawing under a new name",
        )
        .keys(const { &[cmd_shift(Key::S)] })
        .global()
        .aliases(&["SAVEAS"]),
        Spec::new(
            "file.drawing_settings",
            C::File,
            K::DrawingSettings,
            "Drawing settings…",
            "Units, how areas and fills behave, drafting style, and the project and its \
             revisions: saved with this drawing",
        )
        .aliases(&["UNITS", "UN", "ANNOSCALE", "CANNOSCALE"])
        .words("revisions issue master guides"),
        Spec::new(
            "file.collect_revisions",
            C::File,
            K::CollectRevisions,
            "Collect revisions",
            "Put the revisions typed on single sheets in the drawing's one list (Drawing \
             settings). No sheet's table changes",
        )
        .words("issues sheets"),
        Spec::new(
            "file.sheet_setup",
            C::File,
            K::SheetSetup,
            "Sheet setup…",
            "The sheet's number and name, paper size, orientation, plot style, title block and \
             revisions",
        )
        .when(When::Sheet)
        .aliases(&["PAGESETUP"])
        .words("page paper size orientation landscape portrait plot style title block master guides revision"),
        Spec::new(
            "file.renumber_sheets",
            C::File,
            K::RenumberSheets,
            "Renumber sheets…",
            "Number the sheets picked in the Sheets panel, or all of them, one after another \
             from a number you type",
        )
        .when(When::Sheet)
        .words("number sequence order"),
        Spec::new(
            "file.import",
            C::File,
            K::Import,
            "Import…",
            "Bring in a DWG, DXF, SVG, PDF or Illustrator drawing: as curves, fills and text to \
             edit, or as an underlay to trace over",
        )
        .aliases(&["IMPORT", "ATTACH"])
        .words("underlay trace dwg dxf svg pdf illustrator ai drawing"),
        Spec::new(
            "file.export_pdf",
            C::File,
            K::ExportPdf,
            "Export PDF…",
            "The sheets you choose at true scale, in one file or one each (or the drawing \
             fitted to A3)",
        )
        .menu("PDF…")
        .aliases(&["EXPORTPDF", "PLOT"]),
        Spec::new(
            "file.export_svg",
            C::File,
            K::ExportSvg,
            "Export SVG…",
            "The sheets you choose, a file each",
        )
        .menu("SVG…"),
        Spec::new(
            "file.export_ai",
            C::File,
            K::ExportAi,
            "Export Illustrator…",
            "The sheets you choose, an Adobe Illustrator file each (or, with no sheets, the \
             drawing at true size): the drawing's layers as Illustrator's layers, with paths \
             and text to edit there",
        )
        .menu("Illustrator…")
        .words("ai adobe illustrator layers vector"),
        Spec::new(
            "file.export_dxf",
            C::File,
            K::ExportDxf,
            "Export DWG / DXF…",
            "The model at full size with its layers, blocks, fills and hatches, and your sheets as \
             layouts: DWG or DXF for AutoCAD 2018 and later, or DXF R12 (the model only) for \
             laser cutters and older software",
        )
        .menu("DWG / DXF…")
        .aliases(&["DXFOUT", "DWGOUT", "EXPORT"])
        .words("dwg dxf autocad cad r12 r2018 layout viewport paper space sheets"),
        Spec::new(
            "file.export_model_svg",
            C::File,
            K::ExportModelSvg,
            "Export model as SVG…",
            "The selection (or everything that prints) at true size on a page fitted to it, a \
             group per layer",
        )
        .menu("Model as SVG…"),
        Spec::new(
            "file.export_model_ai",
            C::File,
            K::ExportModelAi,
            "Export model as Illustrator…",
            "The selection (or everything that prints) at true size as an Adobe Illustrator \
             file, a layer for each of the drawing's",
        )
        .menu("Model as Illustrator…")
        .words("ai adobe illustrator layers vector"),
        Spec::new(
            "file.export_model_pdf",
            C::File,
            K::ExportModelPdf,
            "Export model as PDF…",
            "The selection (or everything that prints) at true size on a page fitted to it",
        )
        .menu("Model as PDF…"),
        Spec::new(
            "file.export_png",
            C::File,
            K::ExportPng,
            "Export PNG…",
            "The selection (or everything that prints) as a picture, cropped tight on a clear \
             background, at a size or PPI you choose: for slides, Canva and the like",
        )
        .menu("PNG…")
        .aliases(&["PNGOUT"])
        .words("png image picture raster transparent canva slides"),
        Spec::new(
            "file.open_in_blender",
            C::File,
            K::OpenInBlender,
            "Open in Blender",
            "Start Blender with the drawing in it, its walls in 3D, following the drawing as you \
             work: the .blend you left it in, once there is one. Drift's add-on for Blender is \
             installed from here, after asking",
        )
        .when(When::Desktop)
        .words("start launch blender 3d walls add-on"),
        Spec::new(
            "file.blender_link",
            C::File,
            K::BlenderLink,
            "Link to Blender",
            "Keep a file of the drawing beside it, with its curves, blocks and walls, for the \
             Drift add-on: Blender follows the drawing as you work. Again to stop",
        )
        .when(When::Desktop)
        .words("live link blender 3d walls add-on"),
        Spec::new(
            "file.export_profiles",
            C::File,
            K::ExportProfiles,
            "Export Blender profiles…",
            "The blocks marked as Blender profiles, for the Drift add-on (they are kept \
             beside the drawing too)",
        )
        .menu("Blender profiles…"),
        Spec::new(
            "file.print",
            C::File,
            K::Print,
            "Print…",
            "Print the sheets (as a PDF)",
        )
        .keys(const { &[cmd(Key::P)] })
        .global()
        .once()
        .aliases(&["PRINT", "PLOT"]),
        // Edit.
        Spec::new(
            "edit.undo",
            C::Edit,
            K::Undo,
            "Undo",
            "Undo the last change",
        )
        .keys(const { &[cmd(Key::Z)] })
        .global()
        .when(When::CanUndo)
        .aliases(&["UNDO", "U"]),
        Spec::new(
            "edit.redo",
            C::Edit,
            K::Redo,
            "Redo",
            "Redo what was undone",
        )
        .keys(const { &[cmd_shift(Key::Z), cmd(Key::Y)] })
        .global()
        .when(When::CanRedo)
        .aliases(&["REDO"]),
        Spec::new(
            "edit.cut",
            C::Edit,
            K::Cut,
            "Cut",
            "Copy the selection and delete it",
        )
        .keys(const { &[cmd(Key::X)] })
        .clipboard()
        .when(When::Copyable)
        .aliases(&["CUTCLIP"]),
        Spec::new(
            "edit.copy",
            C::Edit,
            K::Copy,
            "Copy",
            "Copy the selection; works between windows",
        )
        .keys(const { &[cmd(Key::C)] })
        .clipboard()
        .when(When::Copyable)
        .aliases(&["COPYCLIP"]),
        Spec::new(
            "edit.copy_png",
            C::Edit,
            K::CopyPng,
            "Copy as PNG",
            "The selection (or everything that prints) as a picture on the clipboard, cropped \
             tight on a clear background at Export PNG's size: paste it into Canva, slides and \
             the like",
        )
        .keys(const { &[cmd_shift(Key::C)] })
        .words("png image picture clipboard transparent canva slides"),
        Spec::new(
            "edit.paste",
            C::Edit,
            K::Paste,
            "Paste",
            "Under the pointer, or in the middle of the view",
        )
        .keys(const { &[cmd(Key::V)] })
        .clipboard()
        .when(When::Clipboard)
        .aliases(&["PASTECLIP"]),
        Spec::new(
            "edit.paste_in_place",
            C::Edit,
            K::PasteInPlace,
            "Paste in place",
            "Where it was copied from",
        )
        .keys(const { &[cmd_shift(Key::V)] })
        .clipboard()
        .when(When::Clipboard)
        .aliases(&["PASTEORIG"]),
        Spec::new(
            "edit.check_sketch",
            C::Edit,
            K::CheckSketch,
            "Check sketch (gaps, short ends)…",
            "Find ends that nearly meet but don't, ends short of a curve, and curves of no \
             length, and fix them",
        )
        .menu("Check sketch…")
        .aliases(&["AUDIT", "OVERKILL"]),
        Spec::new(
            "edit.delete",
            C::Edit,
            K::Delete,
            "Delete selection",
            "Delete the selection, or the picked relation or dimension",
        )
        .menu("Delete")
        .keys(const { &[plain(Key::Delete), plain(Key::Backspace)] })
        .guard(Guard::Idle)
        .when(When::Deletable)
        .aliases(&["ERASE", "E"]),
        Spec::new(
            "edit.delete_view",
            C::Edit,
            K::DeleteView,
            "Delete view…",
            "Delete the picked view from the model, and so from every sheet it is on (asking \
             first if it is on one)",
        )
        .guard(Guard::Idle)
        .when(When::PickedView),
        Spec::new(
            "edit.remove_from_sheet",
            C::Edit,
            K::RemoveFromSheet,
            "Remove view from sheet",
            "Take the picked view off this sheet; it stays in the model, for placing again",
        )
        .menu("Remove from sheet")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet),
        Spec::new(
            "edit.lock_on_sheet",
            C::Edit,
            K::LockOnSheet(true),
            "Lock on sheet",
            "Keep what is picked where it is on the sheet: it isn't moved, resized or taken off \
             until it is unlocked",
        )
        .menu("Lock")
        .guard(Guard::Idle)
        .when(When::LockableOnSheet),
        Spec::new(
            "edit.unlock_on_sheet",
            C::Edit,
            K::LockOnSheet(false),
            "Unlock on sheet",
            "Let what is picked on the sheet move again",
        )
        .menu("Unlock")
        .guard(Guard::Idle)
        .when(When::LockedOnSheet),
        Spec::new(
            "edit.construction",
            C::Edit,
            K::Construction,
            "Toggle construction",
            "Make the picked curves construction geometry, or geometry again (with a drawing \
             tool: draw construction geometry)",
        )
        .keys(const { &[alt(Key::C)] })
        .when(When::ConstructionTarget),
        Spec::new(
            "edit.group",
            C::Edit,
            K::Group,
            "Group",
            "Group the picked curves (double-click a group to enter it), or on a sheet what is \
             picked there, to pick and move together",
        )
        .keys(const { &[cmd(Key::G)] })
        .global()
        .when(When::TwoCurves)
        .aliases(&["GROUP", "G"]),
        Spec::new(
            "edit.ungroup",
            C::Edit,
            K::Ungroup,
            "Ungroup",
            "Ungroup the picked groups",
        )
        .keys(const { &[cmd_shift(Key::G)] })
        .global()
        .when(When::Grouped)
        .aliases(&["UNGROUP"]),
        Spec::new(
            "edit.distribute_centers_horizontal",
            C::Edit,
            K::Distribute(Axis::Horizontal, Even::Centers),
            "Distribute centers horizontally",
            "Space the picked objects between the leftmost and the rightmost, their centers \
             evenly apart. No relation is added.",
        )
        .menu("Horizontal centers")
        .guard(Guard::Idle)
        .when(When::Distributable)
        .aliases(&["DISTRIBUTE"])
        .words("space evenly spread align"),
        Spec::new(
            "edit.distribute_centers_vertical",
            C::Edit,
            K::Distribute(Axis::Vertical, Even::Centers),
            "Distribute centers vertically",
            "Space the picked objects between the topmost and the bottommost, their centers \
             evenly apart. No relation is added.",
        )
        .menu("Vertical centers")
        .guard(Guard::Idle)
        .when(When::Distributable)
        .aliases(&["DISTRIBUTE"])
        .words("space evenly spread align"),
        Spec::new(
            "edit.distribute_gaps_horizontal",
            C::Edit,
            K::Distribute(Axis::Horizontal, Even::Gaps),
            "Distribute gaps horizontally",
            "Space the picked objects between the leftmost and the rightmost, with equal gaps \
             between them. No relation is added.",
        )
        .menu("Horizontal gaps")
        .guard(Guard::Idle)
        .when(When::Distributable)
        .aliases(&["DISTRIBUTE"])
        .words("space evenly spread spacing equal"),
        Spec::new(
            "edit.distribute_gaps_vertical",
            C::Edit,
            K::Distribute(Axis::Vertical, Even::Gaps),
            "Distribute gaps vertically",
            "Space the picked objects between the topmost and the bottommost, with equal gaps \
             between them. No relation is added.",
        )
        .menu("Vertical gaps")
        .guard(Guard::Idle)
        .when(When::Distributable)
        .aliases(&["DISTRIBUTE"])
        .words("space evenly spread spacing equal"),
        Spec::new(
            "edit.distribute_gap",
            C::Edit,
            K::DistributeGap,
            "Distribute by a set gap…",
            "Space the picked objects by a gap you type: the leftmost or the topmost stays. No \
             relation is added.",
        )
        .menu("Set gap…")
        .guard(Guard::Idle)
        .when(When::Distributable)
        .aliases(&["DISTRIBUTE"])
        .words("space spacing typed distance"),
        Spec::new(
            "edit.align_on_sheet_left",
            C::Edit,
            K::AlignOnSheet(AlignTo::Left),
            "Align left edges on sheet",
            "Put the left edges of the picked views and notes in line. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Left")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.align_on_sheet_center",
            C::Edit,
            K::AlignOnSheet(AlignTo::Centre),
            "Align centers on sheet",
            "Put the middles of the picked views and notes in line, one above the other. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Center")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.align_on_sheet_right",
            C::Edit,
            K::AlignOnSheet(AlignTo::Right),
            "Align right edges on sheet",
            "Put the right edges of the picked views and notes in line. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Right")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.align_on_sheet_top",
            C::Edit,
            K::AlignOnSheet(AlignTo::Top),
            "Align top edges on sheet",
            "Put the top edges of the picked views and notes level. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Top")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.align_on_sheet_middle",
            C::Edit,
            K::AlignOnSheet(AlignTo::Middle),
            "Align middles on sheet",
            "Put the middles of the picked views and notes level, side by side. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Middle")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.align_on_sheet_bottom",
            C::Edit,
            K::AlignOnSheet(AlignTo::Bottom),
            "Align bottom edges on sheet",
            "Put the bottom edges of the picked views and notes level. The view clicked last \
             stays (with only notes picked, the first one picked).",
        )
        .menu("Bottom")
        .guard(Guard::Idle)
        .when(When::AlignableOnSheet)
        .words("line up views notes viewports"),
        Spec::new(
            "edit.space_on_sheet_centers_across",
            C::Edit,
            K::SpaceOnSheet(Axis::Horizontal, Even::Centers),
            "Space centers across the sheet",
            "Space the picked views and notes between the leftmost and the rightmost, their \
             middles evenly apart.",
        )
        .menu("Centers across")
        .guard(Guard::Idle)
        .when(When::SpaceableOnSheet)
        .words("distribute spread spacing equal views notes viewports"),
        Spec::new(
            "edit.space_on_sheet_centers_down",
            C::Edit,
            K::SpaceOnSheet(Axis::Vertical, Even::Centers),
            "Space centers down the sheet",
            "Space the picked views and notes between the topmost and the bottommost, their \
             middles evenly apart.",
        )
        .menu("Centers down")
        .guard(Guard::Idle)
        .when(When::SpaceableOnSheet)
        .words("distribute spread spacing equal views notes viewports"),
        Spec::new(
            "edit.space_on_sheet_gaps_across",
            C::Edit,
            K::SpaceOnSheet(Axis::Horizontal, Even::Gaps),
            "Space gaps across the sheet",
            "Space the picked views and notes between the leftmost and the rightmost, with \
             equal gaps between them.",
        )
        .menu("Gaps across")
        .guard(Guard::Idle)
        .when(When::SpaceableOnSheet)
        .words("distribute spread spacing equal views notes viewports"),
        Spec::new(
            "edit.space_on_sheet_gaps_down",
            C::Edit,
            K::SpaceOnSheet(Axis::Vertical, Even::Gaps),
            "Space gaps down the sheet",
            "Space the picked views and notes between the topmost and the bottommost, with \
             equal gaps between them.",
        )
        .menu("Gaps down")
        .guard(Guard::Idle)
        .when(When::SpaceableOnSheet)
        .words("distribute spread spacing equal views notes viewports"),
        Spec::new(
            "edit.edit_fill",
            C::Edit,
            K::EditFill,
            "Edit fill",
            "Pick the picked shape's fill on its own, to restyle or move it apart from its \
             outline (a double-click inside the shape does the same)",
        )
        .guard(Guard::Idle)
        .when(When::FilledShape)
        .words("fill hatch inside alone pick"),
        Spec::new(
            "edit.duplicate",
            C::Edit,
            K::Duplicate,
            "Duplicate",
            "Copy the selection in place, then move the copy",
        )
        .keys(const { &[shift(Key::D)] })
        .guard(Guard::Idle)
        .when(When::Duplicable)
        .repeat(true)
        .aliases(&["COPY", "CO", "CP"]),
        Spec::new(
            "edit.rename",
            C::Edit,
            K::Rename,
            "Rename block or group…",
            "Rename the picked group, or the block of the picked copies",
        )
        .keys(const { &[plain(Key::F2)] })
        .guard(Guard::IdleUnfocused)
        .aliases(&["RENAME", "REN"]),
        Spec::new(
            "edit.make_block",
            C::Edit,
            K::MakeBlock,
            "Make block",
            "A block from the selection (name it in the Blocks tab)",
        )
        .when(When::Curves)
        .aliases(&["BLOCK", "B"]),
        Spec::new(
            "edit.block_from_group",
            C::Edit,
            K::BlockFromGroup,
            "Make block from group",
            "The picked group as a block: named after it, with its fills",
        )
        .when(When::ConvertibleGroup),
        Spec::new(
            "edit.explode",
            C::Edit,
            K::Explode,
            "Explode block copies",
            "Turn the picked copies back into plain geometry",
        )
        .menu("Explode")
        .when(When::Copies)
        .aliases(&["EXPLODE", "X"]),
        Spec::new(
            "edit.explode_to_group",
            C::Edit,
            K::ExplodeToGroup,
            "Explode block copies to groups",
            "Turn each picked copy into a group named after its block",
        )
        .menu("Explode to group")
        .when(When::Copies),
        Spec::new(
            "edit.change_type",
            C::Edit,
            K::ChangeType,
            "Change type…",
            "Pick another of the block's types for the picked copies",
        )
        .keys(const { &[alt(Key::T)] })
        .when(When::TypedCopies)
        .aliases(&["TYPE"]),
        Spec::new(
            "edit.edit_types",
            C::Edit,
            K::EditTypes,
            "Edit types…",
            "The types of the picked copies' block, as a table",
        )
        .keys(const { &[shift_alt(Key::T)] })
        .when(When::TypedCopies)
        .aliases(&["TYPES"]),
        Spec::new(
            "edit.purge_blocks",
            C::Edit,
            K::PurgeBlocks,
            "Purge unused blocks",
            "Delete the drawing's blocks that have no copies",
        )
        .when(When::UnusedBlocks)
        .aliases(&["PURGE", "PU"]),
        Spec::new(
            "edit.save_block",
            C::Edit,
            K::SaveBlock,
            "Save block as…",
            "The picked copy's block as a file of its own: a Drift drawing with everything it \
             has, or a DWG or DXF",
        )
        .when(When::Copies)
        .aliases(&["WBLOCK", "W"]),
        Spec::new(
            "edit.replace_block",
            C::Edit,
            K::ReplaceBlock,
            "Replace block from file…",
            "A newer version of the picked copy's block, from a Drift, DWG or DXF file, in its \
             place: every copy follows, where it is",
        )
        .when(When::Copies)
        .words("update revised version swap definition redefine dwg dxf"),
        Spec::new(
            "file.insert_block",
            C::File,
            K::InsertBlock,
            "Insert block from file…",
            "Place a Drift, DWG or DXF drawing as a block, or a block it holds; a 3D model (OBJ, \
             STL, or faces in a DWG or DXF) as its plan, front or side",
        )
        .aliases(&["INSERT", "I"])
        .words("block library dwg dxf place"),
        Spec::new(
            "file.insert_picture",
            C::File,
            K::InsertPicture,
            "Insert picture…",
            "Place a PNG or JPEG picture on the drawing: click a corner, then the opposite one \
             or type its width; Enter takes the size the file says",
        )
        .aliases(&["IMAGEATTACH", "IMAGE"])
        .words("image photo png jpeg jpg raster bitmap logo place attach scan"),
        Spec::new(
            "modify.pin_picture",
            C::Modify,
            K::PinPicture,
            "Pin picture",
            "Hold the picked picture where it is: a click still picks it, but it can't be moved, \
             turned, scaled, cropped or deleted, and a drag over it starts a selection box",
        )
        .when(When::UnpinnedPicture)
        .aliases(&["PIN", "PN"])
        .words("lock hold fix background image photo"),
        Spec::new(
            "modify.unpin_picture",
            C::Modify,
            K::UnpinPicture,
            "Unpin picture",
            "Let the picked picture move again",
        )
        .when(When::PinnedPicture)
        .aliases(&["UNPIN", "UP"])
        .words("unlock release free image photo"),
        Spec::new(
            "file.link_file",
            C::File,
            K::LinkFile,
            "Link a file…",
            "Place a Drift, DWG or DXF drawing, or a block it holds, as a block that follows \
             the file: saved again, its copies here change with it",
        )
        .aliases(&["XATTACH", "XA"])
        .words("xref external reference linked attach follow update dwg dxf block")
        .when(When::Desktop),
        Spec::new(
            "file.linked_files",
            C::File,
            K::LinkedFiles,
            "Linked files…",
            "The blocks that follow files: update, relink, open or unlink each",
        )
        .aliases(&["XREF", "XR", "EXTERNALREFERENCES", "ER"])
        .words("xref external reference manager links relink reload bind detach missing"),
        Spec::new(
            "file.update_model_views",
            C::File,
            K::UpdateModelViews,
            "Update 3D views…",
            "Draw the views of a 3D model again from its changed file, in place: dimensions and \
             notes stay on what is still there, and what can't be kept is named first",
        )
        .words("model obj stl refresh reload changed file view section redraw blender")
        .when(When::ModelViews),
        Spec::new(
            "file.export_library",
            C::File,
            K::ExportLibrary,
            "Export block library…",
            "Write Drift's built-in blocks to a folder, a file for each",
        )
        .when(When::Desktop)
        .words("blocks folder"),
        Spec::new(
            "edit.coordinate_base",
            C::Edit,
            K::CoordinateBase,
            "Set as coordinate base",
            "Moves and drawing follow the picked line or block copy until this is cleared: X goes \
             along it, Y square to it.",
        )
        .keys(const { &[shift(Key::B)] })
        .guard(Guard::Idle)
        .when(When::CoordinateBase)
        .aliases(&["UCS"])
        .words("local axes axis direction coordinates system use as x clear cursor angle slanted rotated global reset"),
        Spec::new(
            "edit.select_all",
            C::Edit,
            K::SelectAll,
            "Select all",
            "Pick everything the Selection filter lets through",
        )
        .keys(const { &[cmd(Key::A)] })
        .in_grab()
        .aliases(&["ALL"]),
        Spec::new(
            "edit.pick_chains",
            C::Edit,
            K::Toggle(ViewFlag::PickChains),
            "Click picks whole chain",
            "A click takes all the curves joined end to end with the one under the pointer, not \
             that curve alone. Tab takes the other for one click",
        )
        .keys(const { &[shift_alt(Key::C)] })
        .guard(Guard::Idle)
        .when(When::Model)
        .words("single curve select joined connected direct selection group loop"),
        Spec::new(
            "edit.select_overlapping",
            C::Edit,
            K::SelectOverlapping,
            "Select overlapping curves",
            "Pick the curves that lie on top of others; Delete removes them",
        )
        .aliases(&["OVERKILL"]),
        Spec::new(
            "edit.simplify",
            C::Edit,
            K::Simplify,
            "Simplify",
            "Clean up the picked curves, or the whole drawing if nothing is picked: curves \
             drawn twice or with no length go, lines and arcs in pieces become one, segments \
             round a circle become an arc, ends that miss by a hair meet. One undo step",
        )
        .aliases(&["CLEANUP"])
        .words("clean tidy heal repair fix import overlapping duplicate segments arcs join merge"),
        Spec::new(
            "edit.simplify_original",
            C::Edit,
            K::SimplifyOriginal,
            "Show original geometry",
            "After Simplify: show or hide what it changed as it was, dashed over the drawing, \
             so every difference can be seen. It shows until the drawing changes again",
        )
        .words("simplify before compare difference overlay ghost changed"),
        Spec::new(
            "edit.reduce_to_outline",
            C::Edit,
            K::ReduceToOutline,
            "Reduce to outline",
            "Leave the picked curves, or the whole drawing if nothing is picked, as their \
             silhouette and the lines between their large parts: for a thing drawn in more \
             detail than a block wants (every rib of a shade, a mesh). Small and thin closed \
             areas become one with their neighbours and loose strokes go. It removes drawn \
             detail; one undo step. Simplify first, so that outlines are closed",
        )
        .aliases(&["OUTLINE"])
        .words("silhouette simplify block detail ribs texture manufacturer clean fewer lines"),
        Spec::new(
            "edit.select_similar",
            C::Edit,
            K::SelectSimilar,
            "Select similar",
            "Pick every note or dimension that looks like the one picked: the same text \
             height and, for notes, frame, bold and italic; for dimensions, arrows. On a \
             sheet, the sheet's own; in the model, a picked text finds the texts set the same.",
        )
        .guard(Guard::Idle)
        .when(When::SimilarSource)
        .aliases(&["SELECTSIMILAR"])
        .words("same alike all instances type style notes dimensions texts"),
        Spec::new(
            "edit.find_replace",
            C::Edit,
            K::FindReplace,
            "Find and replace…",
            "Find words in texts, notes and the text around dimensions' values, in the model \
             and on every sheet, and replace them in one step. Also lists the dimensions \
             whose value is replaced by text.",
        )
        .keys(const { &[cmd(Key::F)] })
        .global()
        .guard(Guard::Idle)
        .aliases(&["FIND"])
        .words("search text notes dimensions prefix suffix replaced value override eq"),
        Spec::new(
            "edit.match_properties",
            C::Edit,
            K::MatchProperties,
            "Match properties",
            "Give the look of the picked note or dimension to the ones you click next, one \
             undo step each, until Esc: its drafting settings, a note's text settings and \
             how its leaders end. Never its words.",
        )
        .guard(Guard::Idle)
        .when(When::MatchSource)
        .aliases(&["MATCHPROP", "MA", "PAINTER"])
        .words("copy style format painter eyedropper look notes dimensions"),
        Spec::new(
            "edit.clear_relations",
            C::Edit,
            K::ClearRelations,
            "Clear relations on the selection",
            "Remove the relations on the picked curves, as one step",
        )
        .menu("Clear relations")
        .when(When::RelationsOnSelection)
        .aliases(&["DELCON"]),
        Spec::new(
            "edit.clear_dimensions",
            C::Edit,
            K::ClearDimensions,
            "Clear dimensions on the selection",
            "Remove the dimensions on the picked curves, as one step",
        )
        .menu("Clear dimensions")
        .when(When::DimensionsOnSelection),
        Spec::new(
            "edit.pick.points",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Points)),
            "Selection filter: Points only",
            "Selection filter: clicks and boxes pick points only",
        ),
        Spec::new(
            "edit.pick.edges",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Edges)),
            "Selection filter: Edges only",
            "Selection filter: clicks and boxes pick curves only",
        ),
        Spec::new(
            "edit.pick.fills",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Fills)),
            "Selection filter: Fills only",
            "Selection filter: clicks and boxes pick fills and hatches only",
        ),
        Spec::new(
            "edit.pick.areas",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Areas)),
            "Selection filter: Areas only",
            "Selection filter: clicks pick closed areas only",
        ),
        Spec::new(
            "edit.pick.blocks",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Blocks)),
            "Selection filter: Blocks & groups only",
            "Selection filter: clicks and boxes pick block copies and groups only",
        ),
        Spec::new(
            "edit.pick.text",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Text)),
            "Selection filter: Text only",
            "Selection filter: clicks and boxes pick text only",
        ),
        Spec::new(
            "edit.pick.annotations",
            C::Edit,
            K::PickFilter(PickFilter::only(PickKind::Annotations)),
            "Selection filter: Annotations only",
            "Selection filter: clicks and boxes pick dimensions and notes only",
        ),
        Spec::new(
            "edit.pick.all",
            C::Edit,
            K::PickFilter(PickFilter::ALL),
            "Pick everything (Selection filter off)",
            "Selection filter: clicks and boxes pick everything again",
        ),
        Spec::new(
            "edit.save_option_values",
            C::Edit,
            K::SaveOption(false),
            "Save option (values only)",
            "Keep the variables' values as an option, to switch back to",
        )
        .words("variant parameters"),
        Spec::new(
            "edit.save_option_sketch",
            C::Edit,
            K::SaveOption(true),
            "Save option (whole sketch)",
            "Keep the whole sketch as an option, to switch back to",
        )
        .words("variant parameters"),
        Spec::new(
            "edit.relations_pie",
            C::Edit,
            K::RelationsPie,
            "Relations pie",
            "Relate what is picked: hold the key and flick towards a relation, or tap it and click",
        )
        .keys(const { &[plain(Key::Q)] })
        .own_keys()
        .when(When::Model)
        .repeat(false)
        .words("constraint relate"),
        Spec::new(
            "edit.selection_filter_pie",
            C::Edit,
            K::SelectionFilterPie,
            "Selection filter pie",
            "Choose what Select picks: hold the key and flick towards a kind to pick only it, or tap it and click kinds on and off",
        )
        .keys(const { &[shift(Key::Q)] })
        .own_keys()
        .when(When::Model)
        .repeat(false)
        .words("pick filter kinds points edges fills"),
        Spec::new(
            "edit.snap_pie",
            C::Edit,
            K::SnapPie,
            "Snap pie",
            "Turn kinds of snap on and off: hold the key and flick towards one, or tap it and click",
        )
        .keys(const { &[shift(Key::S)] })
        .own_keys()
        .when(When::Model)
        .repeat(false)
        .words("snapping snaps endpoint midpoint center grid perpendicular tangent"),
        tool("edit.select", C::Edit, ToolKind::Select)
            .keys(const { &[plain(Key::S)] })
            .repeat(false)
            .aliases(&["SELECT"]),
        Spec::new(
            "edit.lasso_select",
            C::Edit,
            K::LassoSelect,
            "Lasso",
            "Select by drawing round things freehand: drag right first for a window, left for \
             crossing; Space swaps, Alt draws a box. S again switches it with Select",
        )
        .repeat(false)
        .aliases(&["LASSO"])
        .words("freehand select selection loop"),
        Spec::new(
            "edit.preferences",
            C::Edit,
            K::Preferences,
            "Preferences…",
            "Theme, pointer, drawing aids, keyboard shortcuts and updates",
        )
        .keys(const { &[cmd(Key::Comma)] })
        .global()
        .aliases(&["OPTIONS", "OP", "SETTINGS"]),
        // View.
        Spec::new(
            "view.palette",
            C::View,
            K::Palette,
            "Command palette…",
            "Any tool, setting, panel or command, by name",
        )
        .keys(const { &[cmd(Key::K), cmd_shift(Key::P)] })
        .global(),
        Spec::new(
            "view.sheet",
            C::View,
            K::SheetPreview,
            "Sheet preview",
            "Show the drawing on its sheet, as it prints",
        )
        .menu("Sheet")
        .aliases(&["LAYOUT"]),
        Spec::new(
            "view.back_to_sheet",
            C::View,
            K::BackToSheet,
            "Back to sheet",
            "Back to the sheet you went to the model from, as it was left",
        )
        .when(When::BackToSheet)
        .words("return layout paper"),
        Spec::new(
            "view.trace_previous_sheet",
            C::View,
            K::TracePreviousSheet,
            "Start tracing the previous sheet",
            "Ghost the sheet before this one under it, to line views up with its views (any \
             other sheet: right-click its tab). Nothing of it is saved or printed",
        )
        .when(When::Sheet)
        .words("trace reference onion skin ghost overlay compare sheet underneath"),
        Spec::new(
            "view.stop_tracing",
            C::View,
            K::StopTracing,
            "Stop tracing",
            "Take away the sheet ghosted under the one shown (right-click a sheet's tab to \
             trace it)",
        )
        .when(When::Tracing)
        .words("trace reference onion skin ghost overlay compare sheet underneath"),
        Spec::new(
            "view.zoom_fit",
            C::View,
            K::ZoomToFit,
            "Zoom to fit",
            "Fit the view to the drawing (or double middle-click)",
        )
        .keys(const { &[shift(Key::F)] })
        .aliases(&["ZOOM", "Z", "ZE"]),
        Spec::new(
            "view.zoom_selection",
            C::View,
            K::ZoomToSelection,
            "Zoom to selection",
            "Fit the view to what is picked",
        )
        .keys(const { &[shift(Key::Z)] })
        .when(When::Picked)
        .aliases(&["ZO"]),
        Spec::new(
            "view.zoom_life_size",
            C::View,
            K::ZoomLifeSize,
            "Zoom to 100% (life size)",
            "Life size on a 96 dpi screen",
        ),
        Spec::new(
            "view.zoom_print_size",
            C::View,
            K::ZoomPrintSize,
            "Zoom to print size",
            "Show the model as big as it prints at the annotation scale, its dimensions and \
             notes with it",
        ),
        Spec::new(
            "view.grid",
            C::View,
            K::Toggle(ViewFlag::Grid),
            "Grid",
            "Show or hide the grid",
        )
        .keys(const { &[cmd(Key::Quote)] })
        .global()
        .aliases(&["GRID"]),
        Spec::new(
            "view.axes",
            C::View,
            K::Toggle(ViewFlag::Axes),
            "Origin axes",
            "Show or hide the X and Y axes through the origin",
        ),
        Spec::new(
            "view.snap",
            C::View,
            K::Toggle(ViewFlag::Snap),
            "Snap to grid",
            "Snap to the grid",
        )
        .keys(const { &[shift(Key::G)] })
        .in_grab()
        .aliases(&["SNAP", "SN"]),
        Spec::new(
            "view.object_snaps",
            C::View,
            K::ObjectSnaps,
            "Object snaps",
            "Turn every kind of snap but the grid's off, or back on as they were",
        )
        .in_grab()
        .words("osnap endpoint midpoint perpendicular tangent")
        .aliases(&["OSNAP"]),
        Spec::new(
            "view.smart_guides",
            C::View,
            K::Toggle(ViewFlag::SmartGuides),
            "Smart guides",
            "Line up with points and lines you rest on, and with objects near what you move",
        )
        .in_grab()
        .words("inference align alignment object tracking extension parallel perpendicular tangent")
        .aliases(&["OTRACK", "AUTOSNAP"]),
        Spec::new(
            "view.thin",
            C::View,
            K::Toggle(ViewFlag::Thin),
            "Thin lines",
            "Thin lines: every line one pixel wide",
        )
        .keys(const { &[shift_alt(Key::W)] })
        .aliases(&["LWDISPLAY"]),
        Spec::new(
            "view.status_colours",
            C::View,
            K::Toggle(ViewFlag::Status),
            "Sketch status colors",
            "Color curves by sketch status, or by their own and their layer's colors",
        )
        .keys(const { &[shift(Key::C)] })
        .in_grab(),
        Spec::new(
            "view.endpoints",
            C::View,
            K::Toggle(ViewFlag::Endpoints),
            "Always show end points",
            "Show every end point, or only those of hovered and picked curves",
        )
        .keys(const { &[shift_alt(Key::V)] }),
        Spec::new(
            "view.dimensions",
            C::View,
            K::Toggle(ViewFlag::Dimensions),
            "Dimensions and notes",
            "Show or hide dimensions and notes (shown again at each start)",
        )
        .keys(const { &[alt(Key::D)] }),
        Spec::new(
            "view.hidden_annotations",
            C::View,
            K::Toggle(ViewFlag::Hidden),
            "Hidden things (faded)",
            "Show what is hidden, faded, to pick and show it again",
        )
        .keys(const { &[alt(Key::H)] }),
        Spec::new(
            "view.relations",
            C::View,
            K::Relations,
            "Relations",
            "Relation symbols: off, for what is picked only, or all (each press steps on)",
        )
        .keys(const { &[alt(Key::R)] }),
        Spec::new(
            "view.free",
            C::View,
            K::Toggle(ViewFlag::Free),
            "Free directions",
            "Arrows for the ways geometry can still move",
        ),
        Spec::new(
            "view.combs",
            C::View,
            K::Toggle(ViewFlag::Combs),
            "Curvature combs",
            "Quills on the outside of picked curves' bends, as long as the curve is tight, a \
             ring where it bends the other way, and how smoothly curves meet (G0 to G3)",
        ),
        Spec::new(
            "view.crops",
            C::View,
            K::Toggle(ViewFlag::Crops),
            "View crops",
            "Show or hide views' crops and names on the canvas",
        )
        .keys(const { &[shift_alt(Key::B)] }),
        Spec::new(
            "view.sheet_guides",
            C::View,
            K::Toggle(ViewFlag::SheetGuides),
            "Sheet guides",
            "Show or hide the guide lines of title block masters on sheets",
        ),
        Spec::new(
            "view.wall_centrelines",
            C::View,
            K::Toggle(ViewFlag::Centrelines),
            "Wall centerlines",
            "Show every wall's centerline (otherwise only a picked or hovered wall's)",
        ),
        Spec::new(
            "view.auto_relations",
            C::View,
            K::Toggle(ViewFlag::AutoRelations),
            "Automatic relations",
            "Add relations automatically while drawing, or not",
        )
        .keys(const { &[shift_alt(Key::R)] }),
        Spec::new(
            "view.auto_merge",
            C::View,
            K::Toggle(ViewFlag::AutoMerge),
            "Auto merge",
            "Join a point dropped on another point, and lines or arcs drawn on another shape's point, or only place them there",
        )
        .keys(const { &[shift_alt(Key::M)] }),
        Spec::new(
            "view.theme_midnight",
            C::View,
            K::Theme(crate::theme::Look::Midnight),
            "Midnight appearance",
            "The original dark colors: cool grays with a blue accent",
        ),
        Spec::new(
            "view.theme_obsidian",
            C::View,
            K::Theme(crate::theme::Look::Obsidian),
            "Obsidian appearance",
            "Dark neutral grays with an orange accent",
        ),
        Spec::new(
            "view.theme_light",
            C::View,
            K::Theme(crate::theme::Look::Light),
            "Light appearance",
            "Light colors",
        ),
        Spec::new(
            "view.theme_system",
            C::View,
            K::Theme(crate::theme::Look::System),
            "Appearance follows the system",
            "Dark or light as the system is",
        ),
        Spec::new(
            "view.panel.inspector",
            C::View,
            K::Panel(Panel::Inspector),
            "Inspector panel",
            Panel::Inspector.description(),
        )
        .menu(Panel::Inspector.title())
        .aliases(&["PROPERTIES", "PR"]),
        Spec::new(
            "view.panel.parameters",
            C::View,
            K::Panel(Panel::Parameters),
            "Parameters panel",
            Panel::Parameters.description(),
        )
        .menu(Panel::Parameters.title())
        .aliases(&["PARAMETERS"]),
        Spec::new(
            "view.panel.sheets",
            C::View,
            K::Panel(Panel::Sheets),
            "Sheets panel",
            Panel::Sheets.description(),
        )
        .menu(Panel::Sheets.title()),
        Spec::new(
            "view.panel.blocks",
            C::View,
            K::Panel(Panel::Blocks),
            "Blocks panel",
            Panel::Blocks.description(),
        )
        .menu(Panel::Blocks.title())
        .aliases(&["INSERT"]),
        Spec::new(
            "view.hide_panels",
            C::View,
            K::HideAllPanels,
            "Hide all panels",
            "Hide every panel for a clear view, and bring them back",
        )
        .keys(const { &[cmd(Key::Backslash)] })
        .global(),
        Spec::new(
            "view.reset_panels",
            C::View,
            K::ResetPanels,
            "Reset panel layout",
            "Every panel back in the right dock",
        ),
        // Draw.
        tool("draw.line", C::Draw, ToolKind::Line)
            .keys(const { &[plain(Key::L)] })
            .aliases(&["LINE", "L", "PLINE", "PL"]),
        tool("draw.pen", C::Draw, ToolKind::Pen)
            .keys(const { &[plain(Key::P)] })
            .aliases(&["SPLINE", "SPL"]),
        tool("draw.rectangle", C::Draw, ToolKind::Rectangle)
            .keys(const { &[plain(Key::R)] })
            .aliases(&["RECTANGLE", "REC", "RECTANG"]),
        tool("draw.polygon", C::Draw, ToolKind::Polygon)
            .keys(const { &[plain(Key::K)] })
            .aliases(&["POLYGON", "POL"]),
        tool("draw.slot", C::Draw, ToolKind::Slot).keys(const { &[plain(Key::U)] }),
        tool("draw.circle", C::Draw, ToolKind::Circle)
            .keys(const { &[plain(Key::C)] })
            .aliases(&["CIRCLE", "C"]),
        tool("draw.ellipse", C::Draw, ToolKind::Ellipse).aliases(&["ELLIPSE", "EL"]),
        tool("draw.partial_ellipse", C::Draw, ToolKind::EllipseArc),
        tool("draw.three_point_arc", C::Draw, ToolKind::ThreePointArc)
            .keys(const { &[plain(Key::A)] })
            .aliases(&["ARC", "A"]),
        tool("draw.tangent_arc", C::Draw, ToolKind::TangentArc),
        tool("draw.arc", C::Draw, ToolKind::Arc),
        tool("draw.point", C::Draw, ToolKind::Point)
            .keys(const { &[plain(Key::V)] })
            .aliases(&["POINT", "PO"]),
        tool("draw.text", C::Draw, ToolKind::Text)
            .keys(const { &[shift(Key::T)] })
            .aliases(&["TEXT", "DT", "MTEXT", "MT"]),
        tool("draw.fill", C::Draw, ToolKind::Fill)
            .keys(const { &[plain(Key::H)] })
            .aliases(&["HATCH", "H", "BHATCH"]),
        // On a sheet's paper.
        Spec::new(
            "sheet.index",
            C::Draw,
            K::SheetTable(TableSource::Sheets),
            "Sheet index",
            "A list of the drawing's sheets on this sheet's paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table drawing list register"),
        Spec::new(
            "sheet.revision_list",
            C::Draw,
            K::SheetTable(TableSource::Revisions),
            "Revision list",
            "A list of every sheet's revisions on this sheet's paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table issues register"),
        Spec::new(
            "sheet.view_list",
            C::Draw,
            K::SheetTable(TableSource::Views),
            "View list",
            "A list of the views on the drawing's sheets on this sheet's paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table drawings register"),
        Spec::new(
            "sheet.opening_schedule",
            C::Draw,
            K::SheetTable(TableSource::Openings),
            "Opening schedule",
            "The drawing's doors, windows and openings by type, with their marks, on this \
             sheet's paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table door window schedule marks"),
        Spec::new(
            "sheet.block_schedule",
            C::Draw,
            K::SheetTable(TableSource::Blocks),
            "Block schedule",
            "How many copies there are of each block and type, on this sheet's paper, kept up \
             to date",
        )
        .when(When::Sheet)
        .words("table count quantities furniture schedule"),
        Spec::new(
            "sheet.area_schedule",
            C::Draw,
            K::SheetTable(TableSource::Areas),
            "Area schedule",
            "The drawing's rooms with their numbers and areas, and the total, on this sheet's \
             paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table room schedule floor area total"),
        Spec::new(
            "sheet.keynote_legend",
            C::Draw,
            K::SheetTable(TableSource::Keynotes),
            "Keynote legend",
            "The keys and texts of the keynotes on this sheet, on its paper, kept up to date",
        )
        .when(When::Sheet)
        .words("table list notes key"),
        Spec::new(
            "sheet.pattern_legend",
            C::Draw,
            K::SheetTable(TableSource::Patterns),
            "Pattern legend",
            "The hatches and fills the views on this sheet draw, each beside a sample",
        )
        .when(When::Sheet)
        .words("table key hatch material fill"),
        Spec::new(
            "sheet.line_type_legend",
            C::Draw,
            K::SheetTable(TableSource::LineTypes),
            "Line type legend",
            "The line types the views on this sheet draw, each beside a sample",
        )
        .when(When::Sheet)
        .words("table key dashes"),
        Spec::new(
            "sheet.layer_legend",
            C::Draw,
            K::SheetTable(TableSource::Layers),
            "Layer legend",
            "The layers the views on this sheet draw, each with its line",
        )
        .when(When::Sheet)
        .words("table key"),
        Spec::new(
            "sheet.block_legend",
            C::Draw,
            K::SheetTable(TableSource::BlockTypes),
            "Block type legend",
            "The blocks the views on this sheet show and their types, each beside its symbol",
        )
        .when(When::Sheet)
        .words("table key symbol furniture"),
        Spec::new(
            "file.keynotes",
            C::File,
            K::Keynotes,
            "Keynotes\u{2026}",
            "The drawing's list of keynotes: type them, paste rows from a spreadsheet, or import \
             a file",
        )
        .words("import revit list notes specification"),
        Spec::new(
            "file.categories",
            C::File,
            K::Categories,
            "Categories\u{2026}",
            "The drawing's categories: what its blocks are, whatever layer their copies are on, \
             and how high",
        )
        .aliases(&["CATEGORIES"])
        .words("type kind furniture casework family object height classify"),
        Spec::new(
            "sheet.table",
            C::Draw,
            K::SheetTable(TableSource::Typed),
            "Typed table",
            "A table you type on this sheet's paper: double-click a cell to type in it",
        )
        .when(When::Sheet)
        .words("grid cells rows columns"),
        // Build.
        tool("build.wall", C::Build, ToolKind::Wall)
            .keys(const { &[plain(Key::W)] })
            .aliases(&["WALL", "WA"]),
        Spec::new(
            "build.walls_from_curves",
            C::Build,
            K::WallsFromCurves,
            "Walls from curves",
            "Walls along the picked lines and arcs, at the Wall tool's settings",
        )
        .when(When::Curves)
        .words("pick lines centreline centerline"),
        Spec::new(
            "build.walls_from_lines",
            C::Build,
            K::WallsFromLines,
            "Walls from lines",
            "Walls found among the picked lines: pairs of parallel faces, as imported plans draw them",
        )
        .when(When::Curves)
        .words("convert faces import dwg dxf plan pairs"),
        tool("build.sweep", C::Build, ToolKind::Sweep)
            .keys(const { &[shift(Key::W)] })
            .aliases(&["SWEEP"])
            .words(
                "trim casing baseboard skirting chair rail crown cornice moulding molding \
                 architrave profile miter mitre",
            ),
        Spec::new(
            "build.detach_sweep",
            C::Build,
            K::DetachSweep,
            "Detach sweep",
            "Turn the picked trim into plain curves that no longer follow their path",
        )
        .when(When::Sweeps)
        .aliases(&["DETACHSWEEP"])
        .words("explode plain curves trim"),
        tool("build.opening", C::Build, ToolKind::Opening)
            .keys(const { &[shift(Key::O)] })
            .aliases(&["DOOR", "DR", "WINDOW", "WN", "OPENING"])
            .words("door window opening wall swing"),
        tool("build.room", C::Build, ToolKind::Room)
            .aliases(&["ROOM", "RM"])
            .words("space zone area name number tag label"),
        tool("build.block", C::Build, ToolKind::Block)
            .keys(const { &[plain(Key::I)] })
            .aliases(&["INSERT", "I"]),
        Spec::new(
            "build.join_walls",
            C::Build,
            K::JoinWalls,
            "Join walls",
            "Join two picked walls where they come nearest: an L, or a T",
        )
        .when(When::Walls)
        .aliases(&["JOINWALL", "WALLJOIN"]),
        Spec::new(
            "build.unjoin_walls",
            C::Build,
            K::UnjoinWalls,
            "Unjoin walls",
            "Stop the picked walls joining where they meet: their ends are capped",
        )
        .when(When::Walls)
        .aliases(&["UNJOINWALL", "DISALLOWJOIN"]),
        Spec::new(
            "build.explode_walls",
            C::Build,
            K::ExplodeWalls,
            "Explode walls",
            "Turn the picked walls into plain lines, arcs and fills",
        )
        .when(When::Walls)
        .aliases(&["EXPLODEWALL"]),
        // Modify.
        Spec::new(
            "modify.move",
            C::Modify,
            K::Move,
            "Move",
            "Move the selection: X / Y lock an axis (again: along a line rested on), type dX Tab dY, B picks the base point",
        )
        .modal("G")
        .when(When::Picked)
        .aliases(&["MOVE", "M"])
        .words("grab"),
        Spec::new(
            "modify.rotate",
            C::Modify,
            K::Rotate,
            "Rotate",
            "Turn the selection: type an angle, B picks the pivot, R again rotates by reference",
        )
        .modal("R (with a selection)")
        .when(When::Selection)
        .aliases(&["ROTATE", "RO"])
        .words("turn spin"),
        Spec::new(
            "modify.scale",
            C::Modify,
            K::Scale,
            "Scale",
            "Scale the selection: point or type a factor, B picks the base point, R scales by \
             reference to a length; Alt scales the dimensions too",
        )
        .modal("S (with a selection)")
        .when(When::Selection)
        .aliases(&["SCALE", "SC"])
        .words("resize stretch"),
        tool("modify.mirror", C::Modify, ToolKind::Mirror)
            .keys(const { &[plain(Key::M)] })
            .aliases(&["MIRROR", "MI"]),
        tool("modify.align", C::Modify, ToolKind::Align)
            .keys(const { &[shift(Key::A)] })
            .aliases(&["ALIGN", "AL"])
            .words("flush parallel line up collinear edge wall"),
        Spec::new(
            "modify.linear_array",
            C::Modify,
            K::Array(false),
            "Linear array…",
            "Copies of the selection in a row, a set distance apart, previewed until applied (in the Inspector)",
        )
        .when(When::Selection)
        .aliases(&["ARRAY", "AR", "ARRAYRECT"])
        .words("pattern copies repeat rectangular"),
        Spec::new(
            "modify.circular_array",
            C::Modify,
            K::Array(true),
            "Circular array…",
            "Copies of the selection round a center, previewed until applied (in the Inspector)",
        )
        .when(When::Selection)
        .aliases(&["ARRAYPOLAR", "AR"])
        .words("pattern polar radial copies repeat"),
        Spec::new(
            "modify.path_array",
            C::Modify,
            K::PathArray,
            "Path array…",
            "Copies of the selection along a line or a curve, which you click next",
        )
        .when(When::Selection)
        .aliases(&["ARRAYPATH", "AR"])
        .words("pattern along curve divide measure copies repeat follow"),
        tool("modify.offset", C::Modify, ToolKind::Offset)
            .keys(const { &[plain(Key::O)] })
            .aliases(&["OFFSET", "O"]),
        Spec::new(
            "modify.detach_offset",
            C::Modify,
            K::DetachOffset,
            "Detach offset",
            "Turn the picked offset into plain curves that no longer follow their source",
        )
        .when(When::Offsets)
        .aliases(&["DETACHOFFSET"])
        .words("explode plain curves"),
        tool("modify.trim", C::Modify, ToolKind::Trim)
            .keys(const { &[plain(Key::T)] })
            .aliases(&["TRIM", "TR"]),
        tool("modify.extend", C::Modify, ToolKind::Extend)
            .keys(const { &[plain(Key::E)] })
            .aliases(&["EXTEND", "EX"]),
        tool("modify.split", C::Modify, ToolKind::Split).aliases(&["BREAKATPOINT", "BR"]),
        tool("modify.fillet", C::Modify, ToolKind::Fillet)
            .keys(const { &[plain(Key::F)] })
            .aliases(&["FILLET", "F"]),
        tool("modify.chamfer", C::Modify, ToolKind::Chamfer).aliases(&["CHAMFER", "CHA"]),
        Spec::new(
            "modify.union",
            C::Modify,
            K::Combine(drift_edit::combine::Op::Add),
            "Add shapes",
            "Make the picked closed shapes one, on the bottom shape's layer and with its look",
        )
        .menu("Add")
        .when(When::ClosedShapes)
        .aliases(&["UNION", "UNI"])
        .words("combine unite merge boolean pathfinder region"),
        Spec::new(
            "modify.subtract",
            C::Modify,
            K::Combine(drift_edit::combine::Op::Subtract),
            "Subtract shapes",
            "Cut the picked closed shapes out of the bottom one (the one drawn beneath)",
        )
        .menu("Subtract")
        .when(When::ClosedShapes)
        .aliases(&["SUBTRACT", "SU"])
        .words("combine cut minus difference boolean pathfinder region hole"),
        Spec::new(
            "modify.intersect",
            C::Modify,
            K::Combine(drift_edit::combine::Op::Intersect),
            "Intersect shapes",
            "Keep only what is in every picked closed shape",
        )
        .menu("Intersect")
        .when(When::ClosedShapes)
        .aliases(&["INTERSECT", "IN"])
        .words("combine common overlap boolean pathfinder region"),
        Spec::new(
            "modify.divide",
            C::Modify,
            K::Combine(drift_edit::combine::Op::Divide),
            "Divide shapes",
            "Part the picked closed shapes where their outlines cross: each part is a shape",
        )
        .menu("Divide")
        .when(When::ClosedShapes)
        .words("combine split parts boolean pathfinder region"),
        Spec::new(
            "modify.join_corners",
            C::Modify,
            K::JoinCorners,
            "Join corners",
            "Join the picked area fill's corners that touch but aren't one point: its outline \
             then makes a shape",
        )
        .when(When::JoinableCorners)
        .words("weld close shape corners ends"),
        Spec::new(
            "modify.weld",
            C::Modify,
            K::Weld(drift_edit::weld::WeldAt::Active),
            "Weld to active point",
            "Make the picked points one point, where the point picked last is: the curves \
             ending at the others now end there",
        )
        .keys(const { &[plain(Key::Num1)] })
        .guard(Guard::Idle)
        .when(When::WeldToActive)
        .words("merge join points vertices collapse"),
        Spec::new(
            "modify.weld_centre",
            C::Modify,
            K::Weld(drift_edit::weld::WeldAt::Centre),
            "Weld at centre",
            "Make the picked points one point, at the middle of where they are",
        )
        .keys(const { &[shift(Key::Num1)] })
        .guard(Guard::Idle)
        .when(When::WeldPoints)
        .words("merge join points vertices collapse average centre center"),
        Spec::new(
            "modify.even_curvature",
            C::Modify,
            K::EvenCurvature,
            "Even curvature",
            "Move the handles where the picked curves meet until the curvature matches (G2). \
             Nothing is stored.",
        )
        .guard(Guard::Idle)
        .when(When::EvenJoint)
        .words("continuity g2 smooth pen curve comb handle fair"),
        // Annotate.
        tool("annotate.dimension", C::Annotate, ToolKind::Dimension)
            .keys(const { &[plain(Key::D)] })
            .aliases(&["DIMENSION", "DIM", "DLI", "DAL", "DRA", "DDI", "DAN"]),
        Spec::new(
            "annotate.angle_points",
            C::Annotate,
            K::AngleByPoints,
            "Angle by three points",
            "Dimension the angle about a point: click the corner, then a point on each side",
        )
        .aliases(&["DIMANGULAR"])
        .words("dimension corner vertex reflex degrees"),
        // Ordinate dimensions and callouts are kept out of release builds until they're wanted
        // again (files holding them still open and save them).
        tool("annotate.ordinate", C::Annotate, ToolKind::Ordinate)
            .aliases(&["DIMORDINATE", "DOR"])
            .when(When::Debug),
        tool("annotate.spot", C::Annotate, ToolKind::Spot)
            .words("elevation height datum coordinates slope gradient fall pitch"),
        tool("annotate.note", C::Annotate, ToolKind::Note)
            .keys(const { &[plain(Key::N)] })
            .aliases(&["LEADER", "LE", "MLEADER", "MLD"]),
        tool("annotate.callout", C::Annotate, ToolKind::Callout).when(When::Debug),
        Spec::new(
            "sheet.keynote",
            C::Annotate,
            K::Keynote,
            "Keynote",
            "A numbered note from the drawing's list of keynotes: choose one, click what it is \
             about, then where it goes",
        )
        .when(When::Sheet)
        .words("note tag number legend specification"),
        tool("annotate.section", C::Annotate, ToolKind::Section),
        tool("annotate.elevation", C::Annotate, ToolKind::Elevation),
        tool("annotate.grid", C::Annotate, ToolKind::Grid)
            .aliases(&["GRIDLINE", "COLUMNGRID"])
            .words("column axis bubble"),
        tool("annotate.centre_mark", C::Annotate, ToolKind::CentreMark).aliases(&[
            "DIMCENTER",
            "DCE",
            "CENTERMARK",
        ]),
        Spec::new(
            "sheet.north_arrow",
            C::Annotate,
            K::SheetSymbol(SymbolPick::NorthArrow),
            "North arrow",
            "A north arrow on this sheet's paper: click where it goes",
        )
        .when(When::Sheet)
        .words("symbol compass orientation"),
        Spec::new(
            "sheet.scale_bar",
            C::Annotate,
            K::SheetSymbol(SymbolPick::ScaleBar),
            "Scale bar",
            "A graphic scale on this sheet's paper, for the view you click on or beside. It \
             follows that view's scale",
        )
        .when(When::Sheet)
        .words("symbol graphic scale ruler"),
        Spec::new(
            "sheet.break_line",
            C::Annotate,
            K::SheetSymbol(SymbolPick::BreakLine),
            "Break line",
            "A break line on this sheet's paper: click its two ends",
        )
        .when(When::Sheet)
        .words("symbol zigzag cut"),
        tool("annotate.view", C::Annotate, ToolKind::View).aliases(&["VIEWBASE", "MVIEW", "MV"]),
        Spec::new(
            "annotate.make_grid_lines",
            C::Annotate,
            K::MakeGridLines,
            "Make grid lines",
            "Name the picked lines: each becomes a center line with its name in a bubble",
        )
        .when(When::LinesForGrid)
        .words("grid line convert picked column axis bubble name"),
        Spec::new(
            "annotate.grid_system",
            C::Annotate,
            K::GridSystem,
            "Grid system…",
            "A whole grid at once, from the spaces between its lines",
        )
        .when(When::Model)
        .words("column axis lines bubbles rows columns"),
        // Measure without adding a dimension (#694).
        tool("annotate.measure", C::Annotate, ToolKind::Measure)
            .keys(const { &[cmd(Key::D)] })
            .aliases(&["MEASUREGEOM", "MEA", "DIST", "DI", "AREA", "AA"])
            .words("tape distance area angle perimeter inquiry"),
        Spec::new(
            "annotate.align_dimensions",
            C::Annotate,
            K::AlignDimensions,
            "Align picked dimensions",
            "Put the picked parallel dimensions on the first one's line",
        )
        .menu("Align dimensions")
        .when(When::AlignableDimensions)
        .aliases(&["DIMSPACE"]),
        Spec::new(
            "annotate.space_dimensions",
            C::Annotate,
            K::SpaceDimensions,
            "Space picked dimensions evenly",
            "Space three or more stacked parallel dimensions evenly between the outermost two",
        )
        .menu("Space dimensions evenly")
        .when(When::SpaceableDimensions)
        .aliases(&["DIMSPACE"]),
        Spec::new(
            "annotate.select_chain",
            C::Annotate,
            K::SelectDimensionChain,
            "Select the dimension's chain",
            "Pick every dimension on the picked one's line, drawn with it as one chain",
        )
        .menu("Select dimension chain")
        .when(When::PickedDimension)
        .words("row string witness continuous"),
        Spec::new(
            "annotate.chain_add_point",
            C::Annotate,
            K::AddChainPoint,
            "Add a point to the dimension chain",
            "On a sheet: click a point in the view. The dimension across it becomes two, \
             or the chain grows at its end",
        )
        .menu("Add point to chain")
        .when(When::SheetChain)
        .words("row string witness extension line split"),
        Spec::new(
            "annotate.chain_remove_point",
            C::Annotate,
            K::RemoveChainPoint,
            "Remove a point from the dimension chain",
            "On a sheet: click one of the chain's points. The two dimensions that meet \
             there become one",
        )
        .menu("Remove point from chain")
        .when(When::SheetChain)
        .words("row string witness extension line join merge"),
        Spec::new(
            "sheet.revision_cloud",
            C::Annotate,
            K::SheetCloud,
            "Revision cloud",
            "A cloud round what a revision changed on this sheet, tagged with the drawing's open \
             revision: drag a box, or click its corners",
        )
        .when(When::Sheet)
        .aliases(&["REVCLOUD"])
        .words("bubble change issue delta tag"),
        Spec::new(
            "annotate.tag_all_doors",
            C::Annotate,
            K::TagAll(TagKind::Doors),
            "Tag all doors",
            "A tag with its mark for each door the picked view shows that has none",
        )
        .menu("Doors")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("mark schedule label"),
        Spec::new(
            "annotate.tag_all_windows",
            C::Annotate,
            K::TagAll(TagKind::Windows),
            "Tag all windows",
            "A tag with its mark for each window the picked view shows that has none",
        )
        .menu("Windows")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("mark schedule label"),
        Spec::new(
            "annotate.tag_all_openings",
            C::Annotate,
            K::TagAll(TagKind::Openings),
            "Tag all openings",
            "A tag with its mark for each cased opening the picked view shows that has none",
        )
        .menu("Openings")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("mark label"),
        Spec::new(
            "annotate.tag_all_blocks",
            C::Annotate,
            K::TagAll(TagKind::Blocks),
            "Tag all blocks",
            "A tag with its type for each block the picked view shows that has none",
        )
        .menu("Blocks")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("symbol type label"),
        Spec::new(
            "annotate.tag_all_walls",
            C::Annotate,
            K::TagAll(TagKind::Walls),
            "Tag all walls",
            "A tag with its thickness for each wall the picked view shows that has none",
        )
        .menu("Walls")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("thickness label"),
        Spec::new(
            "annotate.tag_all_fills",
            C::Annotate,
            K::TagAll(TagKind::Fills),
            "Tag all fills",
            "A tag with its area for each fill the picked view shows that has none",
        )
        .menu("Fills")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("area hatch label"),
        Spec::new(
            "annotate.tag_all_rooms",
            C::Annotate,
            K::TagAll(TagKind::Rooms),
            "Tag all rooms",
            "A tag with its number, name and area for each room the picked view shows that has \
             none",
        )
        .menu("Rooms")
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("area space label"),
        Spec::new(
            "annotate.other_angle",
            C::Annotate,
            K::OtherAngle,
            drift_edit::point_angles::OTHER_ANGLE,
            "Show the rest of the turn at the corner of an angle by three points: nothing moves",
        )
        .when(When::OtherAngle)
        .words("reflex outside inside supplement flip 360"),
        Spec::new(
            "annotate.chain_eq",
            C::Annotate,
            K::ChainEq,
            "Mark the dimension chain equal (EQ)",
            "Every dimension of the chain reads EQ in place of its value, which still \
             holds. Again: the values",
        )
        .menu("EQ on chain")
        .when(When::PickedDimension)
        .words("equal equality equidistant"),
        Spec::new(
            "annotate.hide",
            C::Annotate,
            K::HideAnnotations,
            "Hide picked dimensions and notes on the canvas",
            "They stay in the drawing (Alt+H shows them faded)",
        )
        .menu("Hide on canvas")
        .when(When::PickedAnnotations),
        Spec::new(
            "annotate.off_sheets",
            C::Annotate,
            K::AnnotationsOffSheets,
            "Leave picked dimensions and notes off sheets",
            "Sheets, PDF, SVG, DXF and print leave them out",
        )
        .menu("Leave off sheets")
        .when(When::PickedAnnotations),
        // Arrange.
        Spec::new(
            "arrange.to_front",
            C::Arrange,
            K::Arrange(Arrange::ToFront),
            Arrange::ToFront.label(),
            "Bring the picked fills and shapes to the front of their layer",
        )
        .keys(const { &[cmd_shift(Key::CloseBracket)] })
        .global()
        .when(When::Arrangeable)
        .aliases(&["DRAWORDER", "DR"]),
        Spec::new(
            "arrange.forward",
            C::Arrange,
            K::Arrange(Arrange::Forward),
            Arrange::Forward.label(),
            "Bring the picked fills and shapes forward one step on their layer",
        )
        .keys(const { &[cmd(Key::CloseBracket)] })
        .global()
        .when(When::Arrangeable),
        Spec::new(
            "arrange.backward",
            C::Arrange,
            K::Arrange(Arrange::Backward),
            Arrange::Backward.label(),
            "Send the picked fills and shapes backward one step on their layer",
        )
        .keys(const { &[cmd(Key::OpenBracket)] })
        .global()
        .when(When::Arrangeable),
        Spec::new(
            "arrange.to_back",
            C::Arrange,
            K::Arrange(Arrange::ToBack),
            Arrange::ToBack.label(),
            "Send the picked fills and shapes to the back of their layer",
        )
        .keys(const { &[cmd_shift(Key::OpenBracket)] })
        .global()
        .when(When::Arrangeable)
        .aliases(&["DRAWORDER", "DR"]),
        Spec::new(
            "arrange.turn_view_clockwise",
            C::Arrange,
            K::TurnViews(drift_core::QuarterTurn::Right),
            "Turn view clockwise on sheet",
            "Turn the picked views a quarter turn on this sheet, each about its middle; their \
             titles stay level",
        )
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("rotate rotation viewport landscape portrait"),
        Spec::new(
            "arrange.turn_view_counterclockwise",
            C::Arrange,
            K::TurnViews(drift_core::QuarterTurn::Left),
            "Turn view counterclockwise on sheet",
            "Turn the picked views a quarter turn on this sheet, each about its middle; their \
             titles stay level",
        )
        .guard(Guard::Idle)
        .when(When::ViewOnSheet)
        .words("rotate rotation viewport landscape portrait"),
        Spec::new(
            "arrange.view_to_front",
            C::Arrange,
            K::ArrangeViews(true),
            "View to front",
            "Draw the picked view over the other views on its sheet; every view keeps its number",
        )
        .guard(Guard::Idle)
        .when(When::ViewOnSheet),
        Spec::new(
            "arrange.view_to_back",
            C::Arrange,
            K::ArrangeViews(false),
            "View to back",
            "Draw the picked view under the other views on its sheet; every view keeps its number",
        )
        .guard(Guard::Idle)
        .when(When::ViewOnSheet),
        // Layers.
        Spec::new(
            "layers.panel",
            C::Layers,
            K::Panel(Panel::Layers),
            "Layers panel",
            Panel::Layers.description(),
        )
        .menu(Panel::Layers.title())
        .keys(const { &[cmd(Key::L)] })
        .global()
        .aliases(&["LAYER", "LA"]),
        // No key (the user, 2026-10-29): the right-click menu and the palette.
        Spec::new(
            "layers.make_picked_current",
            C::Layers,
            K::MakePickedLayerCurrent,
            "Make its layer current",
            "Make the picked object's layer the current layer, and show it in the Layers panel",
        )
        .when(When::Picked)
        .aliases(&["LAYMCUR"]),
        // Help.
        Spec::new(
            "help.guide",
            C::Help,
            K::UserGuide,
            "User guide",
            "The user guide, in your browser",
        )
        .aliases(&["HELP"]),
        Spec::new(
            "help.report",
            C::Help,
            K::ReportProblem,
            "Report a problem or ask for a feature",
            "A report to send by email, with Drift's log, or on GitHub",
        )
        .menu("Report a problem…"),
        Spec::new(
            "help.logs",
            C::Help,
            K::ShowLogs,
            "Show logs folder",
            "Drift's log and crash log, to send with a report",
        )
        .when(When::Desktop),
        Spec::new(
            "help.shortcuts",
            C::Help,
            K::Shortcuts,
            "Keyboard shortcuts",
            "This list, with a filter",
        )
        .keys(const { &[typed(Key::Questionmark)] })
        .in_grab(),
        Spec::new(
            "help.benchmark",
            C::Help,
            K::Benchmark,
            "Run solver benchmark",
            "For development",
        )
        .when(When::Debug),
        Spec::new(
            "help.about",
            C::Help,
            K::About,
            "About Drift",
            "Version, licenses and credits",
        ),
    ]
}

/// Keys that aren't commands: they act inside a tool or with the mouse. Shown in the
/// shortcuts list and the guide after the commands, by section.
pub(crate) const OTHER_KEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "While drawing",
        &[
            (
                "X / Y",
                "Lock the segment to the X or Y axis, or along or square to the coordinate base (press \
                 again to unlock)",
            ),
            ("0–9 . - (", "Start typing a value"),
            (
                "=",
                "Start typing with a variable name or expression, such as `=width/2`",
            ),
            ("Tab", "Next field (length → angle, width → height…)"),
            (
                "Enter",
                "Apply the typed values; with nothing typed, finish a polyline",
            ),
            ("Right-click", "Finish a polyline"),
            (
                "A / L",
                "In a polyline: switch to a tangent arc, or back to lines, from the last point; \
                 drawing walls: an arc or a straight segment next",
            ),
            ("W", "Drawing walls: straight or arc segments"),
            (
                "Space",
                "Drawing walls: the orientation (Left → Right → Centre)",
            ),
            ("Backspace", "Drawing walls: take back the last segment"),
            (
                "Alt (hold)",
                "Place without snapping (also no perpendicular or tangent snaps)",
            ),
            (
                "Esc",
                "Stop typing, cancel the step, or (pressed again) go back to Select",
            ),
        ],
    ),
    (
        "Selection",
        &[
            (
                "Click / drag",
                "Select, or box-select (right: window, left: crossing); Shift adds (the last \
                 picked is active), Ctrl toggles (a whole box too)",
            ),
            (
                "Tab",
                "Highlight the chain under the pointer (click to pick it), or with clicks \
                 picking the whole chain, the one curve; with nothing under the pointer, widen the \
                 selection to whole chains",
            ),
            (
                "Double-click a curve",
                "With clicks picking the whole chain: pick that curve alone",
            ),
            ("Click near a line's middle", "Pick its midpoint"),
            ("Arrow keys", "Nudge one grid step; Shift+arrow, ten"),
            ("Double-click text", "Type into it in place"),
            (
                "Double-click an array's copy",
                "Pick copies of the array one by one (Esc: the whole array again)",
            ),
            (
                "Enter or Space",
                "With nothing in hand: the last command or tool again",
            ),
            (
                "Esc",
                "Cancel the operation (a copy just made with Shift+D or Paste is removed), \
                 finish editing a block or group, or clear the selection; with a dialog or \
                 window open, close it (and nothing else)",
            ),
            (
                "Right-click",
                "In a drawing tool, finish (as Enter does); while placing a block, end the \
                 placement; in Select, the canvas menu; in a move or rotate, cancel",
            ),
            (
                "Shift+right-click",
                "In Select, set the coordinate base to the straight line, wall or block copy \
                 there (on it again, or on nothing: clear it); Preferences → Input turns this off",
            ),
        ],
    ),
    (
        "Dimensions",
        &[
            (
                "Chain mode: click entities in a row",
                "Each click dimensions from the one before, all on one line; Esc, Enter or \
                 right-click ends; Ctrl+Z takes back the last",
            ),
            (
                "Along wall mode: click a wall, then beside it",
                "A row of dimensions along that side of the wall, through every jamb",
            ),
            (
                "Along wall mode: Shift+click more walls in line",
                "Dimension them together, in rows: every jamb, the walls, the overall",
            ),
            (
                "Angle (3 points) mode: click the corner, then a point on each side",
                "The angle about the corner, up to 360°; click inside it to place it, or \
                 outside for the other way round",
            ),
            (
                "Shift+click (after a horizontal or vertical dimension)",
                "Chain dimensions along the row; B switches to baseline",
            ),
            ("Double-click a dimension", "Edit its value"),
            ("Drag a dimension", "Move its label"),
        ],
    ),
    (
        "Mouse",
        &[
            ("Double middle-click", "Zoom to fit"),
            ("Middle drag", "Pan"),
            (
                "Scroll / pinch",
                "Zoom at the pointer (two fingers on a trackpad pan)",
            ),
            (
                "Drag a panel's tab",
                "Onto the canvas to float it, or onto either side to dock it",
            ),
        ],
    ),
    (
        "Sheet preview",
        &[
            ("V", "Add a view, by its region in the model"),
            ("Shift+F", "Fit the sheet"),
            ("Shift/Ctrl+click, drag a box", "Pick several views"),
            ("Ctrl+A", "Pick every view on the sheet"),
            (
                "Arrow keys",
                "Nudge the picked views 1 mm of paper; Shift+arrow, 10",
            ),
            (
                "Delete or Backspace",
                "Take the picked views off the sheet (they stay in the drawing)",
            ),
            (
                "Esc",
                "Cancel the Note or Dimension tool, then let go of a picked annotation or \
                 several picked views (it never leaves the sheet)",
            ),
            (
                "Ctrl+PgDn / Ctrl+PgUp",
                "The next or previous canvas tab (the model, then each sheet)",
            ),
        ],
    ),
];

/// A row of the shortcuts list: the keys, the command (empty for a tool's own keys) and
/// what it does.
pub(crate) type ShortcutRow = (String, String, String);

/// The shortcuts list, by section: the categories' commands with keys, then [`OTHER_KEYS`].
/// Rows are (keys, command, what it does).
pub(crate) fn shortcut_sections(mac: bool) -> Vec<(&'static str, Vec<ShortcutRow>)> {
    let mut out = Vec::new();
    for category in Category::ALL {
        let rows: Vec<_> = registry()
            .iter()
            .filter(|s| s.category == category && !s.when.hidden())
            .filter(|s| !s.shortcuts().is_empty() || !s.modal.is_empty())
            .map(|s| (s.all_keys(mac), s.title.to_owned(), s.does()))
            .collect();
        if !rows.is_empty() {
            out.push((category.label(), rows));
        }
    }
    for (section, rows) in OTHER_KEYS {
        let rows = rows
            .iter()
            .map(|(k, does)| (k.to_string(), String::new(), does.to_string()))
            .collect();
        out.push((*section, rows));
    }
    out
}

/// The tables in `docs/guide/reference/keyboard-shortcuts.md`, between its markers.
#[cfg(test)]
pub(crate) fn docs_tables() -> String {
    let cell = |s: &str| s.replace('|', "\\|");
    let mut out = String::new();
    for (section, rows) in shortcut_sections(false) {
        // The commands' sections have a column for the command; the others don't.
        let commands = rows.iter().any(|(_, title, _)| !title.is_empty());
        out.push_str(&format!("\n## {section}\n\n"));
        out.push_str(if commands {
            "| Key | Command | Does |\n|---|---|---|\n"
        } else {
            "| Key | Does |\n|---|---|\n"
        });
        for (keys, title, does) in rows {
            let (keys, does) = (cell(&keys), cell(&does));
            if commands {
                let title = cell(&title);
                out.push_str(&format!("| {keys} | **{title}** | {does} |\n"));
            } else {
                out.push_str(&format!("| {keys} | {does} |\n"));
            }
        }
        // The tools and commands with no key of their own, in the menus and the palette.
        let keyless: Vec<String> = registry()
            .iter()
            // The guide describes release builds, so what only debug builds offer is left out.
            .filter(|s| s.category.label() == section && s.when != When::Debug)
            .filter(|s| {
                matches!(
                    s.category,
                    Category::Draw | Category::Build | Category::Modify | Category::Annotate
                )
            })
            .filter(|s| s.key_text(false).is_empty())
            .map(|s| format!("**{}**", s.title.trim_end_matches('…')))
            .collect();
        if !keyless.is_empty() {
            out.push_str(&format!(
                "\nWith no key (use the {section} menu or the command palette): {}.\n",
                keyless.join(", ")
            ));
        }
    }
    out
}

/// The dispatch table: each key and its command.
pub(crate) type Dispatch = std::rc::Rc<Vec<(Shortcut, &'static Spec)>>;

/// The commands whose keys the canvas dispatches, the more specific shortcuts first. Made
/// again when the user's keys change.
pub(crate) fn dispatched() -> Dispatch {
    thread_local! {
        static KEYS: std::cell::RefCell<Option<(u64, Dispatch)>> =
            const { std::cell::RefCell::new(None) };
    }
    let now = crate::keymap::generation();
    KEYS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((made, keys)) = &*cache
            && *made == now
        {
            return keys.clone();
        }
        let mut keys: Vec<_> = registry()
            .iter()
            .filter(|s| s.dispatched)
            .flat_map(|s| s.shortcuts().into_iter().map(move |k| (k, s)))
            .collect();
        keys.sort_by_key(|(k, _)| std::cmp::Reverse(k.weight()));
        let keys = std::rc::Rc::new(keys);
        *cache = Some((now, keys.clone()));
        keys
    })
}

/// How well a palette query matches a command. Exact names first: a command's own key ("M"
/// is Mirror), then an alias (AutoCAD's "RO"), then its title; then prefixes and words.
pub(crate) fn rank(query: &str, spec: &Spec) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    // (G is Drift's move, though AutoCAD's G groups.)
    let own_key = spec
        .shortcuts()
        .iter()
        .filter_map(|k| k.single())
        .any(|c| c.to_lowercase().eq(q.chars()));
    if own_key || (spec.modal.len() == 1 && spec.modal.eq_ignore_ascii_case(&q)) {
        return Some(2100);
    }
    if spec.aliases.iter().any(|a| a.to_lowercase() == q) {
        return Some(2000);
    }
    let title = spec.title.trim_end_matches('…').to_lowercase();
    if title == q {
        return Some(1900);
    }
    let alias = spec
        .aliases
        .iter()
        .filter(|a| a.len() > 2)
        .filter_map(|a| score(&q, a).filter(|s| *s >= 800).map(|s| s - 100))
        .max();
    let title = score(&q, spec.title);
    let group = score(&q, spec.category.label()).map(|s| s / 3);
    let words = (q.len() >= 3
        && (spec.words.contains(q.as_str()) || spec.description.to_lowercase().contains(&q)))
    .then_some(150);
    title.max(alias).max(group).max(words)
}

/// How well `query` matches `text`: whole-word and prefix matches first, then substrings,
/// then letters in order. `None` when it doesn't match. Letters in order may cross words for
/// a short query only ("pta" finds "3-pt arc"); five or more letters stay in one word, so
/// "rotate" doesn't find "Report a problem".
pub(crate) fn score(query: &str, text: &str) -> Option<i32> {
    let q = query.to_lowercase();
    let t = text.to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    if t.starts_with(&q) {
        return Some(1000 - t.len() as i32);
    }
    if let Some(at) = t.find(&q) {
        let word_start = at == 0 || !t.as_bytes()[at - 1].is_ascii_alphanumeric();
        return Some(if word_start { 800 } else { 500 } - at as i32);
    }
    if q.chars().count() >= 5 {
        return t
            .split(|c: char| !c.is_alphanumeric())
            .filter_map(|word| scattered(&q, word))
            .max()
            .map(|s| s - t.len() as i32 / 4);
    }
    scattered(&q, &t).map(|s| s - t.len() as i32 / 4)
}

/// Letters of `q` in order in `t`, preferring those that start words.
fn scattered(q: &str, t: &str) -> Option<i32> {
    let mut chars = t.chars();
    let mut total = 0;
    let mut prev = ' ';
    for qc in q.chars() {
        loop {
            let c = chars.next()?;
            let starts = !prev.is_alphanumeric();
            prev = c;
            if c == qc {
                total += if starts { 12 } else { 2 };
                break;
            }
        }
    }
    Some(100 + total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_beat_substrings_beat_scattered_letters() {
        let prefix = score("rec", "Rectangle").unwrap();
        let word = score("arc", "3-pt arc").unwrap();
        let inner = score("ang", "Rectangle").unwrap();
        let scattered = score("rct", "Rectangle").unwrap();
        assert!(prefix > word && word > inner && inner > scattered);
        assert!(score("xyz", "Rectangle").is_none());
        assert_eq!(score("", "Anything"), Some(0));
    }

    #[test]
    fn long_queries_dont_match_across_words() {
        assert!(score("rotate", "Report a problem or ask for a feature").is_none());
        // Within a word they still do, and short ones may cross words.
        assert!(score("rctngl", "Rectangle").is_some());
        assert!(score("pta", "3-pt arc").is_some());
    }

    #[test]
    fn ids_are_unique_and_every_command_is_registered_once() {
        let mut ids = std::collections::HashSet::new();
        let mut commands = Vec::new();
        for s in registry() {
            assert!(ids.insert(s.id), "two commands are {}", s.id);
            assert!(
                !commands.contains(&s.command),
                "{:?} is registered twice",
                s.command
            );
            commands.push(s.command);
            assert!(!s.title.is_empty() && !s.description.is_empty(), "{}", s.id);
        }
        // Every command on the rail is registered.
        for group in RAIL {
            for c in group.slots.iter().flat_map(|s| s.commands()) {
                assert!(spec(c).is_some(), "{c:?}");
            }
        }
    }

    /// Every tool is on the rail once; the rail's groups are their menus, in the same
    /// order (a menu may be more than one group in a row); and a menu lists the rail's
    /// commands in the rail's order.
    #[test]
    fn the_rail_holds_every_tool_once_in_menu_order() {
        let on_rail: Vec<Command> = RAIL
            .iter()
            .flat_map(|g| g.slots.iter().flat_map(|s| s.commands()))
            .collect();
        for kind in ToolKind::ALL {
            let n = on_rail
                .iter()
                .filter(|c| **c == Command::Tool(kind))
                .count();
            assert_eq!(n, 1, "{kind:?} is on the rail {n} times");
        }
        // The groups of each menu, together.
        let mut menus: Vec<(Category, Vec<Command>)> = Vec::new();
        for g in RAIL {
            let Some(category) = g.category else { continue };
            let commands = g.slots.iter().flat_map(|s| s.commands());
            match menus.last_mut() {
                Some((c, on)) if *c == category => on.extend(commands),
                _ => menus.push((category, commands.collect())),
            }
        }
        let mut categories = Category::ALL.iter();
        for (category, on) in &menus {
            assert!(
                categories.any(|c| c == category),
                "{category:?} is out of the menus' order"
            );
            let in_menu: Vec<Command> = registry()
                .iter()
                .filter(|s| s.category == *category)
                .map(|s| s.command)
                .filter(|c| on.contains(c))
                .collect();
            assert_eq!(
                &in_menu, on,
                "{category:?}: the menu's order isn't the rail's"
            );
        }
        // Select is the Edit menu's.
        assert_eq!(
            spec(Command::Tool(ToolKind::Select)).unwrap().category,
            Category::Edit
        );
    }

    /// No two commands share a key (walls wanting W would fail here while W is thin lines),
    /// and no command takes a key a tool uses while it is in hand.
    #[test]
    fn no_two_commands_share_a_shortcut() {
        let mut seen: Vec<(Shortcut, &str)> = Vec::new();
        for s in registry() {
            for k in s.default_keys {
                if let Some((_, other)) = seen.iter().find(|(o, _)| o == k) {
                    panic!("{} and {} are both {}", other, s.id, k.text(false));
                }
                seen.push((*k, s.id));
            }
        }
        // W is the Wall tool; thin lines are Shift+Alt+W.
        assert_eq!(
            seen.iter()
                .find(|(k, _)| *k == plain(Key::W))
                .map(|(_, id)| *id),
            Some("build.wall"),
            "W is the Wall tool"
        );
        assert_eq!(
            spec(Command::Toggle(ViewFlag::Thin)).unwrap().default_keys,
            &[shift_alt(Key::W)]
        );
        // The tools' own keys: X / Y lock, G grabs, B picks a base point, Q's pie, Tab,
        // Enter / Space (finish, repeat), Esc and the arrows.
        for reserved in [
            Key::X,
            Key::Y,
            Key::G,
            Key::B,
            Key::Tab,
            Key::Enter,
            Key::Space,
            Key::Escape,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ] {
            if let Some((_, id)) = seen.iter().find(|(k, _)| *k == plain(reserved)) {
                panic!("{id} takes {}, which tools use", reserved.name());
            }
        }
    }

    #[test]
    fn exact_names_rank_first_and_drifts_own_keys_win() {
        let best = |q: &str| {
            registry()
                .iter()
                .filter_map(|s| rank(q, s).map(|r| (r, s.id)))
                .enumerate()
                .max_by_key(|(i, (r, _))| (*r, std::cmp::Reverse(*i)))
                .map(|(_, x)| x)
                .map(|(_, id)| id)
        };
        assert_eq!(best("RO"), Some("modify.rotate"));
        assert_eq!(best("rotate"), Some("modify.rotate"));
        assert_eq!(best("SC"), Some("modify.scale"));
        assert_eq!(best("TR"), Some("modify.trim"));
        assert_eq!(best("EX"), Some("modify.extend"));
        assert_eq!(best("CHA"), Some("modify.chamfer"));
        assert_eq!(best("REC"), Some("draw.rectangle"));
        assert_eq!(best("DIM"), Some("annotate.dimension"));
        assert_eq!(best("AR"), Some("modify.linear_array"));
        // M is Drift's Mirror, though AutoCAD's M moves; MOVE finds Move.
        assert_eq!(best("m"), Some("modify.mirror"));
        assert_eq!(best("move"), Some("modify.move"));
        // G is Drift's move too, though AutoCAD's G groups.
        assert_eq!(best("g"), Some("modify.move"));
        // Every single-key shortcut finds its own command.
        for s in registry() {
            for c in s.default_keys.iter().filter_map(|k| k.single()) {
                assert_eq!(best(&c.to_string()), Some(s.id), "{c}");
            }
        }
        // "rotate" no longer finds the problem report at all.
        let report = spec(Command::ReportProblem).unwrap();
        assert!(rank("rotate", report).is_none());
    }

    #[test]
    fn modify_commands_are_registered() {
        for id in [
            "modify.move",
            "modify.rotate",
            "modify.scale",
            "modify.mirror",
            "modify.linear_array",
            "modify.circular_array",
            "modify.offset",
            "modify.trim",
            "modify.extend",
            "modify.fillet",
            "modify.chamfer",
        ] {
            let s = registry().iter().find(|s| s.id == id).expect(id);
            assert_eq!(s.category, Category::Modify, "{id}");
        }
    }

    /// #455: the pattern commands became arrays; their old ids still find them.
    #[test]
    fn old_pattern_ids_find_the_array_commands() {
        assert_eq!(
            spec_by_id("modify.linear_pattern").map(|s| s.command),
            Some(Command::Array(false))
        );
        assert_eq!(
            spec_by_id("modify.circular_pattern").map(|s| s.command),
            Some(Command::Array(true))
        );
        assert_eq!(
            spec_by_id("modify.linear_array").map(|s| s.id),
            Some("modify.linear_array")
        );
        for (old, new) in OLD_IDS {
            assert!(registry().iter().all(|s| s.id != *old), "{old} is reused");
            assert!(spec_by_id(new).is_some(), "{new}");
        }
    }

    /// The guide's shortcut tables are made from the registry. After changing a key or a
    /// description, run with `DRIFT_BLESS_DOCS=1` to rewrite them.
    #[test]
    fn docs_shortcuts_match_the_registry() {
        const BEGIN: &str = "<!-- BEGIN commands: made from crates/drift-app/src/commands.rs -->";
        const END: &str = "<!-- END commands -->";
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/guide/reference/keyboard-shortcuts.md"
        );
        let text = std::fs::read_to_string(path).expect("the shortcuts page");
        let start = text.find(BEGIN).expect("the BEGIN marker") + BEGIN.len();
        let end = text.find(END).expect("the END marker");
        let made = format!("\n{}\n", docs_tables());
        if text[start..end] != made {
            if std::env::var_os("DRIFT_BLESS_DOCS").is_some() {
                let text = format!("{}{made}{}", &text[..start], &text[end..]);
                std::fs::write(path, text).expect("write the shortcuts page");
            } else {
                panic!(
                    "docs/guide/reference/keyboard-shortcuts.md is out of date with the command \
                     registry: run `DRIFT_BLESS_DOCS=1 cargo test -p drift-app docs_shortcuts` \
                     and check the diff"
                );
            }
        }
    }
}
