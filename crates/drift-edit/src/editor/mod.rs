//! Editing state independent of the UI toolkit: document, history, selection, picking and
//! constraint solving.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::params::{self, Evaluation};
use drift_core::{
    Bounds, Constraint, ConstraintId, DVec2, Document, DofState, Emphasis, EntityId, EntityKind,
    History, Kind, LineKind, MeasurementId, Shape, SketchItem, Units, Variable, VariableId,
    Variant, VariantId, dimension_kind,
};
use drift_geom::{IdSet, PointRole, SceneIndex, Snap};
use drift_solver::{Definition, Param, SolveOptions, SolveReport};

#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    reason = "solver-tier files: their sites are fixed in their own solver PR (#442)"
)]
mod drag;
use drag::DragSession;
#[cfg(test)]
mod active_tests;
mod caches;
mod chains;
pub(crate) mod clicked;
#[cfg(test)]
mod constant_tests;
mod constraints;
#[cfg(test)]
mod drag_speed_tests;
mod edit_prefs;
mod filter;
#[cfg(test)]
mod hidden_points_tests;
mod items;
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented,
    reason = "solver-tier files: their sites are fixed in their own solver PR (#442)"
)]
#[cfg(test)]
mod kept_shapes_tests;
mod layers;
mod lifted;
mod links;
#[cfg(test)]
mod point_angle_tests;
pub use constraints::ANGLE_RANGE;
pub use links::broken_why;
#[cfg(test)]
mod links_tests;
mod muted_points;
pub(crate) mod ways;
pub use muted_points::MutedKind;
#[cfg(test)]
mod locked_tests;
mod options;
mod outbox;
#[cfg(test)]
mod picked_layer_tests;
mod pointer;
#[cfg(any(test, feature = "test-support"))]
mod probes;
mod regions;
mod scope;
mod selection;
pub use selection::PickedLayer;
mod solve;
mod swap;
pub use swap::Swap;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typed_size_tests;
mod variables;

pub use clicked::{OnceKey, OncePicked};
use drift_core::blocks::exact_rotor;
pub use drift_core::blocks::is_quarter_turn;
pub use edit_prefs::EditPrefs;
pub use filter::{DimMode, PickFilter, PickKind};
pub(crate) use items::ItemLook;
pub use items::TaggedItem;
pub use items::contrast;
pub use layers::PickedShapes;
pub use layers::{LayerFlag, LayerMove, point_layers, point_on_layer, points_share_layer};
pub use lifted::Lifted;
pub use options::ConstraintOption;
pub use outbox::{FilteredOut, Outbox, Stuck};
pub use pointer::{Anchor, Guide, GuideKind, Pointer, Steer};
pub(crate) use regions::RegionsKey;
pub(crate) use regions::interior_point;
pub use regions::{RegionMotion, Regions};
pub use scope::EditScope;

/// Where some geometry is, to put it back after a drag step that went wrong
/// ([`Editor::drag`]), and what the drag keeps.
#[derive(Clone, Default)]
pub(crate) struct Geometry {
    points: Vec<(EntityId, DVec2)>,
    circles: Vec<(EntityId, f64)>,
    /// Arcs' radii.
    radii: std::collections::HashMap<EntityId, f64>,
    /// Lines' lengths to keep where they can (when a move of curves carries them along).
    lengths: std::collections::HashMap<EntityId, f64>,
    /// Lines a move of curves keeps from turning round (all but those with a dragged end,
    /// and those too short to see as the drag begins), each with its length as the drag began.
    lines: Vec<(EntityId, f64)>,
    /// Where the dragged points are asked to be as a step of a drag begins, where that isn't
    /// where they are: the drag's start plus the whole offset, for the solve that settles a
    /// frame by the pointer (see `Editor::settle_by_the_pointer`). Empty for any other step,
    /// which is aimed from where the points are.
    asked: std::collections::HashMap<EntityId, DVec2>,
}

/// Why an edit was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The constraint can't be satisfied together with the existing ones.
    Conflict,
    /// The constraint is already implied by existing ones.
    Redundant,
    /// Satisfying it would collapse geometry (e.g. a line to zero length).
    Degenerate,
    /// The selection doesn't fit the constraint, or a value is invalid.
    Invalid(String),
    /// Fix found nothing left to pin: what was picked ("this line is", …) can't move already.
    FullyDefined(String),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::Conflict => write!(f, "conflicts with existing constraints"),
            EditError::Redundant => write!(f, "already implied by existing constraints"),
            EditError::Degenerate => write!(f, "would collapse geometry to zero size"),
            EditError::Invalid(why) => write!(f, "{why}"),
            EditError::FullyDefined(what) => write!(f, "{what} already fully defined"),
        }
    }
}

/// Each copy of a block's extent in the world.
pub(crate) type InstanceBounds =
    std::rc::Rc<std::collections::HashMap<drift_core::InstanceId, Bounds>>;

/// The maps the drawing's regions are looked up by, and the regions and their curves they
/// were made from (see `Editor::areas_of`).
type KeptAreaMaps = (
    Regions,
    std::rc::Rc<Vec<EntityId>>,
    std::rc::Rc<crate::fills::AreaMaps>,
);

/// A drag's cached scope: the dragged ids, the drawing's make-up it was worked out for, the
/// connected entities, and the same split into parts nothing joins to one another.
type DragScope = (
    Vec<EntityId>,
    u64,
    std::rc::Rc<std::collections::HashSet<EntityId>>,
    DragParts,
);

/// The parts of a drag's scope ([`drift_solver::connected_parts_with`]), each solved on its
/// own ([`Editor::drag`]).
pub(crate) type DragParts = std::rc::Rc<Vec<std::rc::Rc<std::collections::HashSet<EntityId>>>>;

/// The curves of a block as drawn with one set of values, and the areas among them.
pub(crate) type BlockAreas = (
    Vec<drift_core::BlockItem>,
    std::rc::Rc<crate::blocks::ItemAreas>,
);

/// A variable's slider being dragged.
struct Scrub {
    id: VariableId,
    /// What was picked when it began: copies that come and go with the slider stay picked.
    curves: BTreeSet<EntityId>,
    blocks: BTreeSet<drift_core::InstanceId>,
    /// The arrays picked whole, and the open one.
    arrays: BTreeSet<drift_core::ArrayId>,
    open: Option<drift_core::ArrayId>,
}

#[derive(Default)]
pub struct Editor {
    pub doc: Document,
    /// The angles about a point whose values the variables changed in the edit being made.
    turned_angles: Vec<ConstraintId>,
    /// The tool preferences this drawing is edited with (the app copies them in when it
    /// opens a drawing).
    pub prefs: EditPrefs,
    /// Messages for the UI, each taken once.
    pub out: Outbox,
    /// The drag in progress, if any ([`Editor::drag`]).
    drag_session: Option<DragSession>,
    /// How many solves the last drag call ran (for the perf tests).
    pub(crate) drag_solves: u32,
    /// Of those, how many didn't finish (see [`Editor::unfinished`]; for the tests).
    pub(crate) drag_unfinished: u32,
    /// Whether a drag leaves the curves holding its dragged points where they are rather than
    /// carry them (see `DragFrame::holding`; for the tests: a drag as it was without).
    pub(crate) drag_no_carry: bool,
    /// How many times the last drag call tried a frame again with the solver's fold steps
    /// (see `Editor::drag_frame`; for the tests).
    pub(crate) drag_folds: u32,
    /// Of those tries, the ones kept (they landed).
    pub(crate) drag_folds_kept: u32,
    /// The drag call in hand moves to a place that was typed or worked out, not one the
    /// pointer went to (see `Editor::drag_to`).
    pub(crate) drag_to_a_place: bool,
    /// The transaction in which a drag last refused a frame: a modal move confirmed in it
    /// keeps its preview (see [`Editor::drag_stopped_in_move`]).
    pub(crate) stopped_in: Option<u64>,
    /// Whether a drag never tries a frame with the fold steps (for the tests: a drag as it
    /// was without).
    pub(crate) drag_no_fold: bool,
    /// Whether a drag undoes every try with the fold steps, landed or not (for the tests: a
    /// try that isn't kept must leave its step exactly as it was).
    pub(crate) drag_undo_folds: bool,
    /// How many times the last drag call tried a frame again to keep a hanging line's length,
    /// how many of those it kept, and the solves the tries ran (see `Editor::keep_lengths`;
    /// for the tests).
    pub(crate) drag_length_tries: (u32, u32, u32),
    /// Whether a drag never tries to keep a hanging line's length (for the tests: a drag as it
    /// was without).
    pub(crate) drag_no_length_try: bool,
    /// Whether the modal move's confirm never keeps the open move (for the tests: the move
    /// rolled back and made again from the start, as it was; see `Editor::land_whole_move`).
    pub(crate) land_whole_off: bool,
    /// How many modal moves were kept open on release (for the tests; see
    /// `Editor::land_whole_move`).
    pub(crate) landed_whole: u32,
    /// Whether a drag always looks at its points to tell it goes on (for the tests: as it
    /// was, without telling from the drawing's geometry counter; see `Editor::drag`).
    pub(crate) drag_always_look: bool,
    /// How many entities those solves took in, all told (for the tests: what a frame of a
    /// drag costs).
    pub(crate) drag_solved: usize,
    /// Each drag solve's bar and the bar of the part as its frame began, in order, once a test
    /// sets it to `Some` (see `DragFrame::bar`).
    #[cfg(test)]
    pub(crate) drag_bars: Option<Vec<f64>>,
    /// The last constraints added: whether they kept the active element where it was, and how
    /// many iterations the solve they were checked with took (for the tests: none, where it
    /// was kept).
    pub(crate) relation_kept: Option<(bool, usize)>,
    /// How many times the drawing's areas were found here, and crossed fills' and walls'
    /// pochés' areas (for the tests: what an edit or a frame looked for again).
    pub(crate) regions_found: usize,
    /// How many times the open group's own areas were found (see
    /// [`scoped_areas`](Editor::scoped_areas)).
    pub(crate) scoped_regions_found: usize,
    pub(crate) uncrossed_found: std::cell::Cell<usize>,
    /// How many times a fill's last shape was looked inside, for an area to follow it (see
    /// [`fill_shapes`](Editor::fill_shapes)).
    pub(crate) fill_near_points: std::cell::Cell<usize>,
    pub(crate) wall_fills_found: std::cell::Cell<usize>,
    pub history: History,
    pub selection: BTreeSet<EntityId>,
    /// The active element: the one picked last, by a click, which a relation added between
    /// picked elements keeps (#333). Editor state, not saved; see [`active`](Self::active).
    active: Option<EntityId>,
    /// What was clicked of what is picked, in order: what a relation made once goes by
    /// (#925). Editor state, not saved.
    clicks: clicked::Clicks,
    /// The relation buttons make a relation once: what stays then is drawn heavier, not the
    /// [`active`](Self::active) one (#925). The app's switch, set before the canvas is drawn.
    pub marks_once: bool,
    /// The segment clicked of each wall picked by a click, last clicked last (see
    /// [`picked_seg`](Self::picked_seg) and [`picked_segs`](Self::picked_segs)).
    pub(crate) seg_pick: Vec<crate::build::SegPick>,
    pub hovered: Option<EntityId>,
    /// A curve hovered last whose centre stays shown and pickable while the pointer stays
    /// within its circle and over nothing else, on its way to the centre (#259).
    pub reach: Option<EntityId>,
    /// Lines whose midpoints are selected (midpoints aren't entities, but can be picked).
    pub selected_midpoints: BTreeSet<EntityId>,
    /// The line whose midpoint is under the pointer.
    pub hovered_midpoint: Option<EntityId>,
    pub index: SceneIndex,
    /// Degrees-of-freedom analysis of the document at `analyzed`, kept cluster by cluster
    /// so an edit analyses again only what it changed.
    analysis_cache: drift_solver::AnalysisCache,
    analyzed: Option<u64>,
    /// The order linked views follow in, and the names their sources go by, each as of a
    /// make-up of the drawing.
    link_order: std::cell::RefCell<Option<(u64, std::rc::Rc<links::LinkOrder>)>>,
    link_names: std::cell::RefCell<Option<(u64, std::rc::Rc<drift_geom::links::Names>)>>,
    link_state: links::LinkState,
    /// What the edit in hand changed that is drawn on guides about to move: not solved yet
    /// (see [`follow_links`](Self::follow_links)).
    links_waiting: std::collections::HashSet<EntityId>,
    /// The edit in hand put something held off its guides back where it was.
    links_stayed: bool,

    /// Entities to emphasise because a related constraint is hovered or selected.
    pub highlight: BTreeSet<EntityId>,
    /// Entities the tool's preview stands in for this frame (a wall's pieces the Wall
    /// tool's next segment would change): not drawn.
    pub preview_hidden: BTreeSet<EntityId>,
    /// Variable and linked-dimension values as of the last [`sync`](Self::sync).
    evaluation: Evaluation,
    evaluated: Option<u64>,
    /// Expressions typed into a tool's fields (index = field) that use variables, so the
    /// dimensions the tool creates can stay linked to them.
    pub typed_exprs: [Option<String>; 2],
    /// The option the drawing is in, as of a document revision (comparing whole sketches
    /// isn't free, so not every frame).
    active_option: std::cell::Cell<Option<(u64, Option<VariantId>)>>,
    /// A variable being scrubbed with a slider: its expression before the scrub started.
    scrubbing: Option<Scrub>,
    /// Closed regions of the solid curves, and what they were found from.
    pub(crate) regions: Option<(RegionsKey, Regions)>,
    /// The picked region as a move found it (see [`region`](Editor::region)).
    pub(crate) region_moving: Option<regions::RegionMoving>,
    /// The areas among the open group's curves alone, while one is open (see
    /// [`scoped_areas`](Editor::scoped_areas)): (group, its scope, key, areas, the entity
    /// of each curve index).
    #[allow(clippy::type_complexity)]
    pub(crate) scoped_regions: Option<(
        drift_core::GroupId,
        EditScope,
        RegionsKey,
        Regions,
        std::rc::Rc<Vec<EntityId>>,
    )>,
    /// Areas found lately, and the thread finding an edit's.
    pub(crate) areas: regions::AreasState,
    /// A point inside the selected region (regions are recomputed, so they're picked by a
    /// point rather than an id).
    pub selected_region: Option<DVec2>,
    /// A move or turn in progress, which the selected region's point follows until it is
    /// confirmed (or cancelled).
    pub region_motion: Option<RegionMotion>,
    /// Tab over a curve: its chain, highlighted to be picked by the next click (the curve
    /// the pointer was on, and the chain).
    pub chain_preview: Option<(EntityId, BTreeSet<EntityId>)>,
    /// The curve under the pointer and its chain, lit up for a click to pick, with
    /// [`pick_chains`](EditPrefs::pick_chains) on (see [`lit_chain`](Self::lit_chain)).
    chain_hover: Option<(EntityId, std::rc::Rc<BTreeSet<EntityId>>)>,
    /// The curve Tab took alone, out of the chain lit up.
    pub(crate) chain_single: Option<EntityId>,
    /// The curve Tab went back up from to its chain, while a click there still takes that
    /// chain and not what it otherwise would (the line's midpoint).
    pub(crate) chain_again: Option<EntityId>,
    /// The primary button is down (kept up to date by the app): what Tab took alone stays so
    /// on the way to a drag.
    pub pointer_down: bool,
    chain_cache: std::cell::RefCell<chains::ChainCache>,
    /// The tool in hand draws curves (kept up to date by the app): with
    /// [`draw_construction`](EditPrefs::draw_construction), what it adds is construction.
    pub drawing_curves: bool,
    /// The curves bounding the selected region when it was last found, so it can be found
    /// again when a move takes it somewhere its point doesn't follow (a dimension held part
    /// of it back).
    region_outline: Option<BTreeSet<EntityId>>,
    /// The entity each curve passed to the region finder came from (by index).
    region_ids: std::rc::Rc<Vec<EntityId>>,
    pub selected_fills: BTreeSet<drift_core::FillId>,
    pub hovered_fill: Option<drift_core::FillId>,
    /// The wall segment under the pointer, where `hovered_fill` is a wall's poché.
    pub hovered_seg: Option<crate::build::BuildHit>,
    /// A fill whose boundary the Fill tool's next click re-picks.
    pub repick_fill: Option<drift_core::FillId>,
    /// The Fill tool's next click picks up a fill's style instead of filling.
    pub fill_eyedropper: bool,
    /// Set while a sheet is shown and the tools work on it (#432): the Note and Dimension
    /// tools then make the sheet's own annotations. See
    /// [`OnSheet`](crate::sheet_annotations::OnSheet).
    pub on_sheet: Option<crate::sheet_annotations::OnSheet>,
    pub selected_annotation: Option<drift_core::AnnotationId>,
    /// Dimensions and annotations picked besides the primary ones (the app's picked
    /// dimension and `selected_annotation`): added with Shift, or by a box.
    pub annotation_picks: Vec<drift_core::AnnotationRef>,
    pub hovered_annotation: Option<drift_core::AnnotationId>,
    /// Where the last plain Select click was, to pick the next under it on a click there
    /// again.
    pub pick_cycle: crate::pick_cycle::PickCycle,
    /// The group being edited (its members pick one by one).
    pub open_group: Option<drift_core::GroupId>,
    /// The array open for its copies to be picked one by one (see
    /// [`open_array`](Self::open_array)).
    pub(crate) open_array: Option<drift_core::ArrayId>,
    /// Picked and hovered copies of blocks.
    pub selected_instances: BTreeSet<drift_core::InstanceId>,
    /// The array being set out on the canvas, while the Array tool is in hand (#874).
    pub array_on_canvas: Option<crate::arrays::OnCanvas>,
    /// The arrays the drag frame going on leaves to be placed after it.
    pub(crate) arrays_going: BTreeSet<drift_core::ArrayId>,
    pub hovered_instance: Option<drift_core::InstanceId>,
    /// A block being edited in place.
    pub block_edit: Option<crate::blocks::BlockEdit>,
    /// Every block edit begun in this drawing, by its group: an undo or redo that brings
    /// the group back is back in that edit (#319). (Group ids aren't used twice.)
    pub(crate) block_edits: HashMap<drift_core::GroupId, crate::blocks::BlockEdit>,
    /// The variables each block edit has in the drawing, by its group (see
    /// [`EditVariables`](crate::parametric::EditVariables)).
    pub(crate) block_edit_vars: HashMap<drift_core::GroupId, crate::parametric::EditVariables>,
    /// The copies the last commit turned into a block's curves, inside a block edit (a
    /// block holds no copies, #318), and the curves each became.
    pub(crate) exploded: HashMap<drift_core::InstanceId, Vec<EntityId>>,
    /// What the Base point tool's click is for: a block's new base point, or the base point
    /// of a block being made.
    pub base_point_pick: Option<crate::blocks::BasePointPick>,
    /// The block the Place block tool places.
    pub place_block: Option<drift_core::BlockId>,
    /// The type of it the copies show (a set of a parametric block; 0 for the block as
    /// drawn).
    pub place_set: u32,
    /// The profile chosen for the Sweep tool (see [`trim_profile_now`](Self::trim_profile_now)).
    pub trim_profile: Option<crate::trim_profiles::TrimProfile>,
    /// The side the Sweep tool draws on, if not its profile's own (see
    /// [`trim_side_now`](Self::trim_side_now)).
    pub trim_side: Option<drift_core::Side>,
    /// The Sweep tool follows a path that is there, instead of one being drawn.
    pub sweep_picks: bool,
    /// The blocks made of the profiles to start with.
    pub(crate) starter_blocks: Vec<(crate::trim_profiles::Starter, drift_core::BlockId)>,
    /// The profiles drawn, or taken from picked shapes, since the drawing was opened.
    pub(crate) own_profiles: Vec<drift_core::BlockId>,
    /// The copies put in the drawing to edit a profile through.
    pub(crate) profile_copies: crate::trim_profiles::ProfileCopies,
    pub(crate) fill_shapes: Option<crate::fills::FillShapesCache>,
    /// The fills' shapes as the open transaction found them (its serial, the shapes): what
    /// a drag moving a fill and all round it as one moves along (see `moved_fill_shapes`).
    pub(crate) fill_shapes_at_begin: Option<(
        u64,
        std::rc::Rc<std::collections::BTreeMap<drift_core::FillId, crate::fills::FillShape>>,
    )>,
    /// The picks [`sync`](Self::sync) last found can all stay picked, if they are many
    /// ([`MANY_PICKED`]), and the drawing (its lineage and make-up) it found that in.
    pub(crate) kept_picks: Option<((u64, u64), BTreeSet<EntityId>)>,
    /// The transform box of many picks, as last found (see `Editor::transform_box`).
    pub(crate) many_box: Option<crate::transform::ManyBox>,
    /// The sketch's solid curves, by [`Document::geometry`](drift_core::Document::geometry).
    pub(crate) solid_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<crate::fills::SolidCurves>)>>,
    /// Each copy of a block's extent in the world, by document structure.
    pub(crate) instance_bounds_cache: std::cell::RefCell<Option<(u64, InstanceBounds)>>,
    /// The fills of copies of blocks, in the world (by document revision).
    pub(crate) copy_fills: Option<(u64, std::rc::Rc<Vec<crate::fills::CopyFill>>)>,
    /// The areas among each block's curves, with the curves they were found among (kept
    /// across revisions: a block's curves rarely change).
    pub(crate) block_areas: std::collections::HashMap<(drift_core::BlockId, u32), BlockAreas>,
    /// What draws over what (by document revision).
    pub(crate) stack: Option<crate::stack::KeptStack>,
    /// The copies with curves under their block's fills (by document revision).
    pub(crate) tucked:
        std::cell::RefCell<Option<(u64, std::rc::Rc<BTreeSet<drift_core::InstanceId>>)>>,
    /// Each fill's last region, kept for when its boundary is lost.
    pub(crate) last_fill_shapes:
        std::collections::HashMap<drift_core::FillId, crate::fills::FillShape>,
    /// Whether each fill was last found kept whole across curves that cross it, so an edit
    /// that newly divides its area can be told from one that leaves it as it was.
    pub(crate) fill_crossed: std::collections::HashMap<drift_core::FillId, bool>,
    /// The maps the drawing's regions are looked up by, for the regions and curves they were
    /// made from (see `Editor::areas_of`).
    pub(crate) area_maps: std::cell::RefCell<Option<KeptAreaMaps>>,
    /// The points drawn as muted construction crosses (kept corners, fillet centres: #501),
    /// as of a document structure.
    pub(crate) muted_points:
        std::cell::RefCell<Option<(u64, std::rc::Rc<muted_points::MutedPoints>)>>,
    /// Each crossed fill's area as last found among the curves near it, with what it was
    /// found from: found again only when those change (an edit elsewhere leaves it).
    pub(crate) uncrossed_memo: std::cell::RefCell<
        std::collections::HashMap<drift_core::FillId, crate::fills::UncrossedFound>,
    >,
    /// Each wall poché's area as last found, with what it was found from: found again only
    /// when its outline's curves change (dragging what isn't a wall leaves it).
    pub(crate) wall_fill_memo: std::cell::RefCell<
        std::collections::HashMap<drift_core::FillId, crate::walls::WallFillFound>,
    >,
    /// The curves round the holes of each shape's fill, as last found (sorted): what tells
    /// an edit that cut a hole's outline open from one that moved a hole (#201).
    pub(crate) shape_holes: std::collections::HashMap<drift_core::FillId, Vec<EntityId>>,
    /// An import is being committed: its area fills don't become shapes (#202).
    pub(crate) importing: bool,
    /// The last [`fill_kind`](Editor::fill_kind) found: (revision, fill, kind).
    pub(crate) fill_kind_cache: std::cell::RefCell<Option<crate::fills::FillKindFound>>,
    /// The underlay picked in the Layers tab (calibrate and move act on it).
    pub selected_underlay: Option<drift_core::UnderlayId>,
    /// What the last SVG or PDF import brought in, to calibrate its scale.
    pub last_import: Option<crate::underlays::Imported>,
    pub(crate) underlay_cache: crate::underlays::UnderlayCache,
    /// The point the pointer has snapped to while drawing (lit up like a hovered one).
    pub snapped_point: Option<EntityId>,
    /// What a drag of these entities can move (connected through points and relations), kept
    /// while the sketch's make-up apart from fills stays the same: (dragged ids, the
    /// make-up, the connected set and its parts).
    drag_scope: std::cell::RefCell<Option<DragScope>>,
    /// What the relations reach through shared points and relations (see
    /// `Editor::kept_shapes`), while the sketch's make-up stays the same: (the make-up, the
    /// set).
    related_reach: std::cell::RefCell<Option<(u64, std::rc::Rc<HashSet<EntityId>>)>>,
    /// What tools see while a group or block is open for editing (see
    /// [`edit_scope`](Editor::edit_scope)), by group and document structure.
    edit_scope_cache: std::cell::RefCell<Option<(drift_core::GroupId, u64, EditScope)>>,
    /// The sketch texts picked, and the one under the pointer.
    pub selected_texts: BTreeSet<drift_core::TextId>,
    pub hovered_text: Option<drift_core::TextId>,
    pub(crate) text_cache: std::cell::RefCell<crate::texts::TextCache>,
    /// What lies on a fill the theme's line colour doesn't show against, as last found.
    pub(crate) on_fill: std::cell::RefCell<Option<crate::on_fill::OnFillCache>>,
    /// The drawing's font as loaded, by its family and file.
    #[allow(clippy::type_complexity)]
    pub(crate) font_cache: std::cell::RefCell<
        Option<(
            (String, usize),
            Option<std::rc::Rc<drift_draft::font::DrawingFont>>,
        )>,
    >,
    /// Overlapping curves, as of a document revision.
    pub(crate) overlap_cache: std::cell::RefCell<Option<selection::Overlaps>>,
    /// Block copies stacked on others, found once per change (see
    /// [`Editor::overlapping_instances`]).
    pub(crate) copy_overlap_cache: std::cell::RefCell<Option<selection::CopyOverlaps>>,
    /// The text being typed in place on the canvas (just placed, or double-clicked).
    pub editing_text: Option<drift_core::TextId>,
    /// Where the caret was asked to go in the text being typed (a click that began it).
    pub text_caret_at: Option<DVec2>,
    /// Bézier handles and their owners, by document structure.
    pub(crate) handle_cache: std::cell::RefCell<Option<crate::curves::HandleCache>>,
    /// Walls' centrelines show (the Wall or Dimension tool is in hand, or View → Wall
    /// centrelines is on); otherwise only a picked or hovered wall's do.
    pub show_centrelines: bool,
    /// Who owns which entity among the walls, by document revision.
    /// The room that is picked (see [`Self::picked_room`]), and one whose area the next click
    /// with the Room tool gives.
    pub selected_room: Option<drift_core::RoomId>,
    pub repick_room: Option<drift_core::RoomId>,
    /// Whether the Room tool bounds new rooms by drawn lines too.
    pub room_lines: bool,
    /// What the walls enclose, by the drawing's geometry; the rooms' areas, by its revision;
    /// and the rooms as the next edit finds them.
    pub(crate) room_walls: Option<(u64, std::rc::Rc<drift_geom::rooms::RoomWalls>)>,
    pub(crate) room_curves: Option<(u64, std::rc::Rc<drift_geom::rooms::RoomLines>)>,
    pub(crate) room_searches: crate::rooms::Searches,
    /// A block's curves are being put on the drawing, for it to be edited.
    pub(crate) opening_block: bool,
    pub(crate) room_shapes: Option<(
        crate::rooms::RoomsKey,
        std::rc::Rc<crate::rooms::RoomShapes>,
    )>,
    pub(crate) rooms_were: Option<crate::rooms::RoomsWere>,
    /// The rows of legends ([`Self::legend_rows`]) as they were found last, and how many times
    /// they were looked for.
    pub(crate) legends_kept: Vec<crate::legends::Kept>,
    pub legend_walks: usize,
    /// What views leave out ([`Self::left_out`]), at a revision of the document.
    pub(crate) left_out_cache: std::cell::RefCell<crate::view_things::LeftOutCache>,
    /// Arrays that couldn't be made when the file was opened: an edit isn't refused for them.
    pub(crate) arrays_unmade: BTreeSet<drift_core::ArrayId>,
    /// Why the last follow of the arrays left one unmade that could be before.
    pub(crate) array_refused: Option<String>,
    pub(crate) wall_owner_cache: std::cell::RefCell<Option<(u64, std::rc::Rc<drift_core::Owners>)>>,
    /// The parts of every wall and opening, by document revision (see
    /// [`Editor::build_at`]).
    pub(crate) build_cache: std::cell::RefCell<Option<(u64, std::rc::Rc<crate::build::Builds>)>>,
    /// Relations on walls' faces as the solver sees them, by document revision.
    pub(crate) lowering_cache: std::cell::RefCell<LoweringCache>,
}

/// Walls' face relations lowered onto their centrelines (None: there are none), and the
/// revision they were lowered at.
pub(crate) type LoweringCache = Option<(u64, Option<std::rc::Rc<drift_solver::Lowering>>)>;

impl Editor {
    /// An editor over `doc` with `prefs` and nothing worked out yet (no snap index, no
    /// analysis): what only reads the drawing, such as output, needs no more.
    pub(crate) fn bare(doc: Document, prefs: EditPrefs) -> Self {
        let mut editor = Self {
            doc,
            turned_angles: Vec::new(),
            prefs,
            ..Default::default()
        };
        editor.seed_last_fill_shapes();
        editor
    }

    pub fn new(doc: Document) -> Self {
        let mut editor = Self {
            doc,
            prefs: EditPrefs {
                auto_relations: true,
                ..Default::default()
            },
            ..Default::default()
        };
        // Lost fills show the last shapes the file kept (#464).
        editor.seed_last_fill_shapes();
        // Bring linked dimensions up to date with their expressions (not an undo step), and
        // check the walls: a file stores what they made, so nothing should change unless an
        // older build edited it.
        editor.doc.begin();
        // A drawing from before categories (#1020): its library blocks are given theirs.
        crate::library::kinds::classify_all(&mut editor.doc);
        // (Before the solve, which mustn't move what an older build tied to a wall.)
        let cut = editor.cut_ties();
        let in_options = editor.cut_ties_in_options();
        let value = |ed: &Self, id| ed.doc.constraint(id).and_then(Constraint::value);
        let angles: Vec<(ConstraintId, Option<f64>)> = (editor.doc.constraints())
            .filter(|(id, c)| c.is_angle() && editor.doc.expression(*id).is_some())
            .map(|(id, c)| (id, c.value()))
            .collect();
        editor.turned_angles.clear();
        let unlinked = editor.unlink_lost_heights();
        if editor.apply_parameters().is_ok() {
            editor.solve_commit();
        }
        let turned = std::mem::take(&mut editor.turned_angles);
        let turned = (angles.iter())
            .filter(|(id, was)| {
                let now = value(&editor, *id).zip(*was);
                turned.contains(id) && now.is_some_and(|(now, was)| (now - was).abs() > 1e-6)
            })
            .count();
        let repaired = editor.repair_walls();
        let mut offsets_repaired = editor.repair_offsets();
        let arrays_repaired = editor.repair_arrays();
        let sweeps_repaired = editor.repair_sweeps();
        // (An older build knows a sweep's lines as plain ones, and can have made offsets and
        // arrays of them: those follow what was put back.)
        if sweeps_repaired > 0 {
            offsets_repaired += editor.repair_offsets();
            editor.repair_arrays();
        }
        let angles_gone = editor.drop_made_angles();
        let guides = editor.follow_links();
        // (What the solve and the repairs moved, or an older build saved out of date.)
        editor.refresh_driven();
        editor.doc.commit("Load");
        editor.note_rooms();
        let mut notices = Vec::new();
        if !cut.is_empty() {
            notices.push(cut.notice());
        }
        if !in_options.is_empty() {
            notices.push(format!("In saved options: {}", in_options.notice()));
        }
        // (Its file has it at another value: an older build's formula was worth more or less than
        // half a turn, and it took it for the other angle there.)
        if turned > 0 {
            let angles = if turned == 1 {
                "An angle by three points was"
            } else {
                "Angles by three points were"
            };
            notices.push(format!("{angles} turned to what the formula says"));
        }
        notices.extend(unlinked);
        if angles_gone > 0 {
            notices.push(crate::sandbox::ANGLES_GONE.to_owned());
        }
        if repaired > 0 {
            notices.push(format!(
                "Walls were brought up to date: {repaired} faces or corners rebuilt"
            ));
        }
        if sweeps_repaired > 0 {
            notices.push(format!(
                "Sweeps were repaired: {sweeps_repaired} lines or corners edited outside the \
                 sweep were rebuilt"
            ));
        }
        if arrays_repaired > 0 {
            notices.push(format!(
                "Arrays were repaired: {arrays_repaired} copies edited outside the array were \
                 rebuilt"
            ));
        }
        if !editor.arrays_unmade.is_empty() {
            let which: Vec<String> = (editor.arrays_unmade.iter())
                .map(ToString::to_string)
                .collect();
            notices.push(format!(
                "Array {} can't be made as it is set: its copies are left as they were. Pick \
                 its source to change it",
                which.join(", ")
            ));
        }
        if offsets_repaired > 0 {
            notices.push(format!(
                "Offsets were repaired: {offsets_repaired} curves edited outside the offset \
                 were rebuilt"
            ));
        }
        let guides_moved = guides.guides;
        if guides_moved > 0 {
            notices.push(format!(
                "Linked views were brought up to date: {guides_moved} {}",
                if guides_moved == 1 { "guide" } else { "guides" }
            ));
        }
        editor.refresh_link_state();
        let n = editor.broken_links().len();
        if n > 0 {
            notices.push(format!(
                "{n} {} of linked views can't follow their sources and stay where they were",
                if n == 1 { "guide" } else { "guides" }
            ));
        }
        if !notices.is_empty() {
            editor.out.inform(notices.join(" · "));
        }
        editor.sync();
        editor
    }

    /// The document revision [`analysis`](Self::analysis) is of.
    pub(crate) fn analyzed(&self) -> Option<u64> {
        self.analyzed
    }

    /// Refresh caches after document changes. Cheap when nothing changed.
    pub fn sync(&mut self) {
        self.index.update(&self.doc);
        if self.analyzed != Some(self.doc.revision()) && !self.doc.in_transaction() {
            let lowering = self.lowering();
            drift_solver::analyze_cached(&self.doc, lowering.as_deref(), &mut self.analysis_cache);
            self.analyzed = Some(self.doc.revision());
        }
        if !self.doc.in_transaction() {
            self.links_waiting.clear();
            self.refresh_link_state();
        }
        if self.evaluated != Some(self.doc.revision()) {
            self.evaluation = params::evaluate(&self.doc);
            self.evaluated = Some(self.doc.revision());
        }
        let doc = &self.doc;
        let index = &self.index;
        // Hidden or locked geometry can't stay selected, nor a point the index leaves out
        // because only curves on hidden layers use it (#359: Delete would take them along).
        let keep = |id: &EntityId| can_stay_picked(doc, index, *id);
        // (That depends only on the pick and the drawing's make-up: the same big pick in the
        // same make-up, on the next frame of a drag say, isn't gone through again, #253.)
        let of = (doc.lineage(), doc.make_up());
        let kept = self
            .kept_picks
            .as_ref()
            .is_some_and(|(o, picks)| *o == of && *picks == self.selection);
        if kept {
            debug_assert!(
                self.selection.iter().all(keep),
                "a pick kept, that can't be"
            );
        } else {
            self.selection.retain(keep);
            self.kept_picks =
                (self.selection.len() >= MANY_PICKED).then(|| (of, self.selection.clone()));
        }
        if self.active.is_some_and(|id| !self.selection.contains(&id)) {
            self.active = None;
        }
        let is_line =
            |id: &EntityId| matches!(doc.get(*id).map(|e| e.kind), Some(EntityKind::Line { .. }));
        self.selected_midpoints.retain(is_line);
        if self.hovered_midpoint.is_some_and(|id| !is_line(&id)) {
            self.hovered_midpoint = None;
        }
        if self.hovered.is_some_and(|id| doc.get(id).is_none()) {
            self.hovered = None;
        }
        if self.reach.is_some_and(|id| !doc.contains(id)) {
            self.reach = None;
        }
        self.drop_stale_seg();
        // (With the same big pick as before, they are as they were.)
        if !kept {
            self.settle_clicks();
        }
        // (Once what is gone is picked no more.)
        self.settle_open_array();
    }

    /// Whether `id` stays picked (as of the last [`sync`](Self::sync)).
    pub(crate) fn can_stay_picked(&self, id: EntityId) -> bool {
        can_stay_picked(&self.doc, &self.index, id)
    }

    /// The degrees-of-freedom analysis of the document as of the last [`sync`](Self::sync).
    pub fn analysis(&self) -> &SolveReport {
        self.analysis_cache.report()
    }
}

/// Picks from which [`Editor::sync`] keeps what it found of them (fewer are gone through
/// again in no time).
const MANY_PICKED: usize = 256;

/// Whether an entity can stay picked: it is shown and not locked, and not a point the index
/// leaves out.
fn can_stay_picked(doc: &Document, index: &SceneIndex, id: EntityId) -> bool {
    // (A block copy's geometry is never picked.)
    doc.contains(id)
        && doc
            .get(id)
            .is_some_and(|e| !e.kind.is_point() || index.shape(id).is_some())
        && doc.is_visible(id)
        && !doc.layer_of(id).locked
}
