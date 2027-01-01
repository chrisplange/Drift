//! The native `.drift` file format.
//!
//! A `.drift` file is UTF-8 JSON with one entity or constraint per line, so files diff and
//! merge cleanly in version control:
//!
//! ```json
//! {
//!   "format": "drift",
//!   "version": 54,
//!   "reader": 53,
//!   "meta": {"title":"Bracket","units":"mm","generator":"Drift 0.1.0"},
//!   "display": {"length":"architectural","fraction":16},
//!   "variables": [
//!     {"id":"v1","name":"width","expr":"120 mm","kind":"length"}
//!   ],
//!   "entities": [
//!     {"type":"point","id":"e1","at":[0.0,0.0]},
//!     {"type":"point","id":"e2","at":[120.0,0.0]},
//!     {"type":"line","id":"e3","a":"e1","b":"e2"}
//!   ],
//!   "constraints": [
//!     {"type":"horizontal","id":"c1","line":"e3"},
//!     {"type":"distance","id":"c2","a":"e1","b":"e2","value":120.0,"expr":"width"}
//!   ]
//! }
//! ```
//!
//! `display` (how lengths are shown), `variables`, `measurements` (pinned, measured-only
//! dimensions) and `options` (named sets of variable expressions, or whole sketches) are written
//! only when used.
//! Coordinates are always millimetres (`meta.units`), whatever the display units.
//!
//! Angles are stored in degrees, as the user typed them.
//!
//! Numbers use the shortest representation that round-trips exactly, so save → load is
//! bit-exact. Older versions are upgraded by [`migrate`] before parsing.
//!
//! `reader` is the oldest version that reads the file; a file whose `reader` is above this
//! build's [`FORMAT_VERSION`] is refused. Anything else this build doesn't know (a field or a
//! table a newer Drift added) is passed over when reading and written back when saving, where
//! the record that held it still exists (`carry.rs`).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

use std::collections::BTreeMap;

use drift_core::{
    Appearance, Constraint, ConstraintId, DVec2, Document, DocumentError, DrawingRules, Entity,
    EntityId, EntityKind, Kind, Layer, LayerId, LengthFormat, LineKind, LineType, LineWeight,
    MeasurementId, Rgb, Units, Variable, VariableId, Variant, VariantId,
};
use serde::{Deserialize, Serialize};

pub mod ai;
mod ai_groups;
pub mod ai_swatches;
mod ai_text;
pub mod blender_link;
mod blocks;
mod carry;
pub mod clip;
mod drafting;
mod layout;
mod lost_layers;
pub mod model;
mod models;
// DWG and DXF R2018 export.
#[cfg(feature = "dwg")]
pub mod cad;
#[cfg(feature = "dwg")]
pub mod dwg_import;
pub mod dxf;
mod dxf_import;
mod fonts;
mod icc;
mod keynotes;
mod legends;
mod openings;
pub mod pdf;
mod pdf_glyphs;
mod pdf_image;
pub mod pdf_import;
mod pdf_text;
pub mod picture;
mod point_angles;
mod preds;
pub mod profiles;
mod rooms;
mod sheets;
// What the CAD writers share: layer naming, line types, text escaping.
mod arrays;
mod links;
mod offsets;
mod style;
pub mod svg;
pub mod svg_import;
mod sweeps;
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    reason = "test-only fixtures (also built for drift-edit's tests): a bad one should fail loudly"
)]
pub mod test_plan;
mod texts;
pub mod title_blocks;
mod underlays;
pub mod vector;
mod walls;
pub mod zip;

use preds::{is_true, yes};

/// File extension, without the dot.
pub const EXTENSION: &str = "drift";
/// The version this build writes. A file with a higher version still opens when its `reader`
/// (see [`READER_VERSION`]) isn't higher; what this build doesn't know in it is kept.
///
/// History: 1 = entities only (M1); 2 = adds `constraints` (M2); 3 = adds diameter,
/// horizontal/vertical and point–line distances, and dimension `label` offsets (M3);
/// 4 = adds tangent, concentric, coradial, collinear, point-on-curve and symmetric relations,
/// and `driven` dimensions (M4); 5 = adds `display` units, `variables`, dimension `expr`,
/// `measurements` and `variants` (M5); 6 = adds `layers`, `current_layer`, and per-entity
/// `layer`, `color`, `weight` (mm) and `linetype` (M6); 7 = adds `drafting` (the dimension
/// style), `fills` (solid fills and hatches), `annotations` (notes, centre marks, callouts,
/// ordinate dimensions) and dimension `prefix`, `suffix` and `tol` (M7); 8 = adds `sheets`
/// (paper, scale, view, title block and revisions) (M8); 9 = adds `groups`; 10 = adds `blocks`
/// and `instances`; 11 = adds a layer's `fill` colour; 12 = adds `underlays` (M8.5); 13 = adds
/// `ellipse` entities; 14 = adds `bezier` curves and `smooth` relations; 15 = adds `texts`
/// (M9); 16 = adds the `modern` title block; 17 = adds sheet flags; 18 = adds a sheet's
/// `views`; 19 = adds `fonts` and a text's `align`, `spacing` and `wrap`; 20 = adds the
/// drafting style's `color`; 21 = adds `shown` (where dimensions and annotations show) and a
/// dimension's `below` and `text`; 22 = adds a block's `fills`; 23 = adds a layer's `snap`
/// (and layers are listed in draw order); 24 = notes have any number of `leaders` (each with a
/// `bend` or `bulge` and a shoulder) and a text style (`align`, `wrap`, `frame`, `mask`,
/// `bold`, `italic`, `height`); 25 = adds a sheet's `colours` (greyscale or black & white);
/// 26 = adds `styles` (a dimension's or annotation's own settings over the drafting style);
/// 27 = views are the model's (`views`: a named crop at a scale), placed on sheets by their
/// `viewports` (a sheet's own `views` become model views when read); 28 = adds a view's
/// `hidden_layers`; 29 = adds a section or elevation mark's `view` (the view it points at);
/// 30 = adds the `project` the sheets share (name, number, client, address, company and
/// field set) and a sheet's `status`; 31 = a `shown` entry's `views` (a dimension or
/// annotation drawn in those views only); 32 = adds a view's `construction` (construction
/// geometry shown on sheets); 33 = adds an underlay's `images` (pictures from a PDF page);
/// 34 = adds a dimension's `ext` (extension line starts set by hand); 35 = a sheet's
/// `title_block` can be `blank` (blank paper; `none` stays the border without a title block);
/// 36 = adds a block's `profile` flag (written to the Blender profiles file); 37 = adds a
/// fill's `divided` (an edit left it covering more than one area); 38 = adds `paths` (curves
/// drawn as one shape); 39 = adds `rules` (how closed areas and fills behave, and the gap
/// tolerance; they were the app's preferences before, so an older file gets the app's);
/// 40 = adds `stack` (where curves stack among their layer's fills, for those not at the top
/// of their layer) and an underlay's `layer` and `order` (where its pictures stack);
/// 41 = `variants` become `options`, which hold variable values or a whole `sketch` (a Drift
/// file of its own, leaving out the sections it has the `same` as the drawing), and a block's
/// fill can have `"path": "shape"` (it filled a shape, which exploding makes again);
/// 42 = adds `reader` (the oldest version that reads the file), and reading passes over what
/// it doesn't know and keeps it for saving (from here on, additions don't bump the version);
/// 43 = adds `fix_x` and `fix_y` relations (a point's x or y alone held where it is, by Fix on
/// geometry something else already partly holds); 44 = adds `corner` (a point held where two
/// curves cross: the sharp corner a fillet or chamfer cut off), `midpoint_of` (a point midway
/// between two points) and `equal_distance` (two point-to-point distances kept equal), so a
/// fillet or chamfer keeps what was measured to its corner and along its sides (#238);
/// 45 = adds a sheet's own `annotations` (notes, leaders and dimensions placed on the sheet in
/// paper mm, tied to model geometry through a viewport) and a viewport's `id` (what those
/// annotations name it by) (#432). Breaking: `reader` is 45 too (see [`READER_VERSION`]);
/// 46 = adds `radial_gap` (the gap between two concentric circles or arcs: the difference of
/// their radii); 47 = adds a fill's `last` (the shape a lost fill last had, so it shows the
/// same once opened again: #464). An addition (an older build passes over it and keeps it),
/// so `reader` stays 46; 48 = a block can be parametric (#607): its `sketch` (a Drift file of
/// its own: how it was drawn, with relations, dimensions and variables) and `sets` (the block
/// drawn with other values of the sketch's variables), and a copy's `set` (the one it shows).
/// Breaking: `reader` is 48 too (see [`READER_VERSION`]); 49 = dimensions on block copies
/// (#485): `block_points` (the ids dimensions name a copy's geometry by) and a block's
/// `curve_ids`. Breaking: `reader` is 49 too. An addition at 49 (fixture v49.2): a block curve
/// drawn `under` its block's fills, and a solid fill that is `paper` (opaque, in the paper's
/// colour). An older build draws the curve over the fill, and the fill as a plain translucent
/// one. Another at 49 (fixture v49.3): `display.text_size`, the unit paper text sizes are shown
/// in (#645); an older build passes over it and the drawing's units decide; 50 = a block
/// copy's box points and insertion point can be `block_points` too (#485): `spot` `corner1`
/// to `corner4`, `side1` to `side4`, `box_centre` or `insert`, with no `curve`. Breaking:
/// `reader` is 50 too. An addition at 50 (fixture v50.1): the drafting style's `mark` (how
/// section and elevation marks are drawn); an older build passes over it and draws its own.
/// Another at 50 (fixture v50.2): a parametric block's `limits` (what each of its values may
/// be: `min`, `max`, `step`, #607); an older build passes over them and keeps them; 51 =
/// walls and openings solve only with each other (#313): a wall's end has no `against` (a
/// sketch curve it stopped on), and no point or driving relation is a wall's and the sketch's
/// both. An older build reads such a file as it is, so `reader` stays 50; what it ties again
/// is cut when the drawing is next opened (drift-edit's `sandbox`); 52 = yes/no values that
/// show or hide part of a parametric block (#820): a variable's `kind` can be `yes_no`,
/// `shown_when` says which curves a yes/no variable shows in a block made of them (a block's
/// sketch has it; a block's fill has its own `shown_when`), and a block's curve or fill that
/// a set of values hides is `hidden`; and a sheet's `annotations` can be linework drawn on
/// the paper (`"type": "line"`: a polyline, a circle or an arc in paper mm, with a weight, a
/// line type, a colour and a head at each end). Breaking: `reader` is 52 too (see
/// [`READER_VERSION`]); 53 = the sheet work of #805 that shares one number: more heads for
/// dimensions, leaders and a sheet's lines (`heavy_tick`, `open_dot`, `box`, `triangle`,
/// `loop`; `none` for a dimension's `arrow` and `tick` for a leader's `end`), a dimension's
/// other head (`arrow_far`), a leader's own `size` and where it lands (`attach`), and note
/// frames `circle`, `hexagon`, `slot` and `triangle`; filled areas of a sheet's paper
/// (`"type": "region"` in its `annotations`: a closed polyline or a circle, its `fill` and
/// its `outline`) and symbols on it (`"type": "symbol"`: a north arrow, a scale bar, a break
/// line or a block) and tables on it (`"type": "table"`: typed, or a sheet index, a revision
/// list or a view list, which are worked out from the drawing), a sheet that tables don't
/// list (`"listed": false`), revision clouds on it (`"type": "cloud"`) with the drawing's
/// revisions (`issues`) they are for and the `issue` a sheet's row is of, and a sheet's `order` (what it draws over what, once arranged);
/// and marks in the model: grid lines (`"type": "grid"` in `annotations`: a line's name and bubbles) and levels,
/// coordinates and slopes (`"type": "spot"`), a section's corners (`via`) and the other ways an
/// elevation looks (`more`).
/// Breaking: `reader` is 53 too; 54 = linked views: `linked_views` (where a view's source is
/// looked at from, where it is drawn, and its range) and `links` (a source and the guide that
/// follows it), and how a placed view's title is set up (`title_offset` and the fields after
/// it in `viewports`), and named styles (`named_styles`) with the one a dimension or a note
/// follows (`named`), and how a value is written (`unit`, `decimals`, `round`, `angles`);
/// and how a view has layers look (`layer_looks`, `fills` and `texts` in `views`);
/// and a placement's own crop and scale (`framing` in a sheet's `viewports`);
/// and what is locked and grouped on a sheet (`locked` and `groups` there);
/// and openings' marks (`mark`, `opening_marks` in `views`, `only` and `each` in a table);
/// and how a placement prints (`colours`, `halftone` and `clear` in a sheet's `viewports`);
/// and what is exported (`exported` on a sheet, `file_names` in `project`).
/// 54.1 adds what a sheet note's leader points at (`host`, `host_at`, `host_spot`); 54.2 fields
/// of the drawing's own (`sheet_fields`) and a sheet's values of them and its group (`set`); 54.3 view templates
/// (`view_templates`) and the one a view follows (`template`); 54.4 what marks say and where they
/// are drawn (`port`, `coarsest`, `note`, `bubble`) and the view a sheet note reads (`reads`);
/// 54.5 arrays (`arrays`); 54.6 what a view hides and has look its own way, thing by
/// thing (`hidden_things`, `thing_looks`); 54.7 rooms (`rooms`), which a leader's
/// `host` can be;
/// 54.8 how dimensions are drawn (`text_at`,
/// `line_weight`, `extensions`, `extension_length` and `text_mask` in a style and in `drafting`),
/// and text over their line (`above`); 54.9 how a note's text is set (`font`, `underline`,
/// `spacing`, `list`, `angle`, and `runs`, its parts set their own way); 54.10 keynotes
/// (`keynotes`), the one a sheet note writes (`keynote`) and which a list of them has (`shows` in
/// a table); 54.11 what legends say (`legend_words`), and how each is arranged (`legend` in a
/// table); 54.12 how far a view is turned on a sheet (`turn` in a sheet's `viewports`);
/// 54.13 title block masters (`sheet_masters`) and the one a sheet follows (`master` in its `set`);
/// 54.14 an array's second direction (`across`); 54.15 its rows' dimensions (`dims`);
/// 54.16 the points it is tied to (`ties`);
/// 54.17 angles about a point (`by_points` and `reads` on an `angle`, `arm` on a line);
/// 54.18 a ring's angle among an array's `dims` (`angle`);
/// 54.19 the file a block follows (`link`); 54.20 a block's text (`texts`);
/// 54.21 arrays along a path (`path`);
/// 54.22 a drawing drawn by architectural practice (`practice` in `drafting`);
/// 54.23 the layers a block was made of (`layers`, `item_layers`, `fill_layers`, `text_layers`);
/// 54.24 how high walls are (`wall_height`, and `height` on a wall) and an opening's `sill`;
/// 54.25 where views of 3D models came from (`models`);
/// 54.26 an underlay's `jpegs` (pictures kept as the JPEG files they came as) and `crop`;
/// 54.27 whether driven dimensions are in brackets (`brackets` in `drafting`);
/// 54.28 where a 3D model's file was from the drawing (`relative` on a model);
/// 54.29 the drawing's `categories`, a block's `category`, and how high a category, a block
/// and a block's type are (`bottom` and `height`);
/// 54.30 a view of a model as one of its file's cameras, or over the plan (`camera`, `in_place`);
/// 54.31 profiles run along paths (`sweeps`).
/// Breaking: `reader` is 54 too.
pub const FORMAT_VERSION: u32 = 54;
/// The oldest version that reads what this build writes: the last breaking change, written as
/// a file's `"reader"`. A reader refuses a file only when its `reader` is above the reader's
/// own [`FORMAT_VERSION`] (a file without one, from before 42, gives its `version`).
///
/// History: 42 = files carry `reader` (the strict readers before 42 refused any field they
/// didn't know); 43 = `fix_x` and `fix_y` relations (a 42 reader refuses a relation type it
/// doesn't know); 44 = `corner`, `midpoint_of` and `equal_distance` relations (a 43 reader
/// refuses them the same way); 45 = a sheet's own `annotations`, tied to a viewport by its
/// `id` (#432). A 44 reader would pass them over and keep them, but it knows viewports only by
/// their place in the list: after it takes one view off a sheet and puts another on, the
/// `id` it kept sits on the other view, and the annotations are tied through the wrong one
/// with nothing to tell (and reordering sheets leaves a sheet's notes on another sheet). An
/// addition that can't survive an older build's edits is breaking, so a 44 reader refuses
/// the file instead; 46 = `radial_gap` dimensions (a 45 reader refuses a relation type it
/// doesn't know); 48 = parametric blocks (#607). A 47 reader would pass over a block's
/// `sketch` and `sets` and a copy's `set`, and keep them, but it edits a block's curves
/// without them: the sketch kept would no longer be the block that is drawn, and every copy
/// with values of its own would show the block as drawn. An addition that can't survive an
/// older build's edits is breaking, so a 47 reader refuses the file; 49 = dimensions on block
/// copies (#485): a 48 reader refuses a dimension on an id that is no entity; 50 = dimensions
/// on a block copy's box points and insertion point (#485): a 49 reader refuses a
/// `block_points` record with a `spot` it doesn't know, or with no `curve`; 52 = yes/no
/// values that show or hide part of a block (#820), and linework on a sheet. A 51 reader
/// would draw, pick and export every `hidden` curve, read a `yes_no` variable as a length,
/// and write a block's sketch again without its `shown_when` when the block is edited: the
/// block would then show everything in every copy, with nothing to tell. An addition that
/// can't survive an older build's edits is breaking, so a 51 reader refuses the file. It
/// also refuses a kind of sheet annotation it doesn't know (`"type": "line"`); 53 = more
/// arrowheads and note frames, and filled areas, symbols, tables and clouds among a sheet's annotations
/// (#805): a 52
/// reader refuses a head, a frame or a kind of sheet annotation it doesn't know; 54 = linked
/// views. A 53 reader would pass over the links and keep them, but it takes a guide for a free
/// line: an edit there could move the guide, and what is drawn on it, off its source, and
/// making the guides again on opening doesn't bring back what was drawn on them. An addition
/// that can't survive an older build's edits is breaking, so a 53 reader refuses the file.
pub const READER_VERSION: u32 = 54;
const FORMAT_TAG: &str = "drift";

/// Document-level properties stored alongside the geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Length unit of all coordinates. Only `"mm"` is supported for now.
    #[serde(default = "default_units")]
    pub units: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    /// The file is from before drawings kept their own [`rules`](Document::rules) (v39):
    /// they were the app's preferences then, so the app should apply its own.
    #[serde(skip)]
    pub older_rules: bool,
    /// What the file had that this build doesn't know, written back on saving.
    #[serde(skip)]
    pub carried: Carried,
    /// The ids the lines of angles about a point had in the file, for them to have again.
    #[serde(skip)]
    pub arms: ArmIds,
}

/// The ids a file had for the lines it wrote angles about a point between, where the drawing has no
/// line (see `point_angles`): each by the corner and the side point. (Two drawings are no different
/// for them.)
#[derive(Clone, Debug, Default)]
pub struct ArmIds(std::sync::Arc<point_angles::Ids>);

impl PartialEq for ArmIds {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What a file had that this build doesn't know (fields and tables from a newer Drift), kept
/// so that [`save`] writes it back. Empty for a drawing that has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried(Option<std::sync::Arc<carry::Kept>>);

impl Carried {
    /// The file had things from a newer Drift that this build doesn't know (they are kept
    /// where they can be: see [`save_checked`]).
    pub fn any(&self) -> bool {
        self.0.is_some()
    }
}

fn default_units() -> String {
    "mm".to_owned()
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: None,
            units: default_units(),
            generator: None,
            older_rules: false,
            carried: Carried::default(),
            arms: ArmIds::default(),
        }
    }
}

#[derive(Debug)]
pub enum LoadError {
    Json(serde_json::Error),
    NotADriftFile,
    UnsupportedVersion(u32),
    UnsupportedUnits(String),
    BadId(String),
    MissingField {
        id: String,
        field: &'static str,
    },
    /// A field is there but holds a value Drift can't use (a text height of zero, say).
    InvalidField {
        id: String,
        field: &'static str,
    },
    UnknownConstraint(String),
    DuplicateId(String),
    NonFinite(String),
    /// A sheet places a view the file doesn't have.
    UnknownView(String),
    Document(DocumentError),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Json(e) => write!(f, "invalid JSON: {e}"),
            LoadError::NotADriftFile => write!(f, "not a Drift file"),
            LoadError::UnsupportedVersion(v) => write!(
                f,
                "file version {v} is newer than this version of Drift supports ({FORMAT_VERSION}); \
                 please update Drift"
            ),
            LoadError::UnsupportedUnits(u) => write!(f, "unsupported units \"{u}\""),
            LoadError::BadId(id) => write!(f, "invalid entity id \"{id}\""),
            LoadError::MissingField { id, field } => write!(f, "{id} is missing \"{field}\""),
            LoadError::InvalidField { id, field } => {
                write!(f, "{id} has an invalid \"{field}\"")
            }
            LoadError::UnknownConstraint(kind) => write!(f, "unknown constraint type \"{kind}\""),
            LoadError::DuplicateId(id) => write!(f, "duplicate entity id \"{id}\""),
            LoadError::NonFinite(id) => write!(f, "entity {id} has a non-finite value"),
            LoadError::UnknownView(id) => {
                write!(f, "a sheet places view \"{id}\", which is missing")
            }
            LoadError::Document(e) => write!(f, "invalid geometry: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<serde_json::Error> for LoadError {
    fn from(e: serde_json::Error) -> Self {
        LoadError::Json(e)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Style {
    #[default]
    Solid,
    Construction,
    Center,
}

impl Style {
    fn is_solid(&self) -> bool {
        *self == Style::Solid
    }
}

impl From<LineKind> for Style {
    fn from(kind: LineKind) -> Self {
        match kind {
            LineKind::Solid => Style::Solid,
            LineKind::Construction => Style::Construction,
            LineKind::Center => Style::Center,
        }
    }
}

impl From<Style> for LineKind {
    fn from(style: Style) -> Self {
        match style {
            Style::Solid => LineKind::Solid,
            Style::Construction => LineKind::Construction,
            Style::Center => LineKind::Center,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum EntityRecord {
    Point {
        id: String,
        at: [f64; 2],
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
    },
    Line {
        id: String,
        a: String,
        b: String,
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
        /// Only an arm of an angle about a point (54.17; see [`point_angles`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        arm: bool,
    },
    Circle {
        id: String,
        center: String,
        radius: f64,
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
    },
    Arc {
        id: String,
        center: String,
        start: String,
        end: String,
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
    },
    /// A cubic Bézier curve (v14): end points `a` and `b`, handles `c1` and `c2`.
    Bezier {
        id: String,
        a: String,
        c1: String,
        c2: String,
        b: String,
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
    },
    /// An ellipse (v13); with `start` and `end`, the counter-clockwise part between them.
    Ellipse {
        id: String,
        center: String,
        major: String,
        minor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<String>,
        #[serde(default, skip_serializing_if = "Style::is_solid")]
        style: Style,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linetype: Option<String>,
    },
}

/// One constraint, as a flat record: `type` and `id` plus whichever fields that type uses.
/// Field order is fixed (struct order), so files stay stable and diff cleanly.
#[derive(Debug, Default, Serialize, Deserialize)]
struct ConstraintRecord {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    a: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    b: Option<String>,
    /// The second pair of points an `equal_distance` measures (v44).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    c: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    d: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    point: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    degrees: Option<f64>,
    /// It is the angle about the point its two lines share, from the way to the far end of the one
    /// to the way to that of the other (54.17; see [`point_angles`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    by_points: bool,
    /// Its whole value, where that is half a turn more than `degrees` (54.17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reads: Option<f64>,
    /// Dimension label offset from its anchor, in world mm at the drawing scale (as builds
    /// before `paper_label` read it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<[f64; 2]>,
    /// The same offset in paper mm, as it is kept: the same distance on every sheet whatever
    /// the view's scale. Used when `label` agrees with it (an older build that moved the
    /// label wrote `label` alone, and that wins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paper_label: Option<[f64; 2]>,
    /// A driven (reference) dimension: shown but not enforced.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    driven: bool,
    /// Where a linear dimension's extension lines start, set by hand (mm from each measured
    /// point toward the dimension line; `null` for an end left automatic).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ext: Option<[Option<f64>; 2]>,
    /// Where a linear dimension's label was dragged off its line (#780): paper mm from the
    /// dimension line's middle, along it and across it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label_at: Option<[f64; 2]>,
    /// `false` when a label off its line has no leader back to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label_leader: Option<bool>,
    /// The expression the dimension's value comes from (the value is its last result).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expr: Option<String>,
    /// Text before a dimension's value (e.g. `4×`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prefix: Option<String>,
    /// Text after a dimension's value (e.g. `THRU`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suffix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tol: Option<drafting::ToleranceRecord>,
    /// A line of text under the dimension line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    below: Option<String>,
    /// And over it (54.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    above: Option<String>,
    /// Text shown instead of the value (`EQ`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

/// How a drawing's closed areas and fills behave (v39). Every field is optional (defaults
/// apply).
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct RulesRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    areas_by_layer: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pick_filled_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stacked_fills: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    follow_divided: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gap_tolerance: Option<f64>,
    /// The door and window size set (an addition at 42: fixture v42.2). Unset: by the
    /// drawing's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size_set: Option<String>,
}

impl RulesRecord {
    /// Only what differs from the defaults.
    fn from_rules(rules: DrawingRules) -> Self {
        let d = DrawingRules::default();
        let differs = |a: bool, b: bool| (a != b).then_some(a);
        Self {
            areas_by_layer: differs(rules.regions_by_layer, d.regions_by_layer),
            pick_filled_only: differs(rules.regions_need_fill, d.regions_need_fill),
            stacked_fills: differs(rules.stacked_fills, d.stacked_fills),
            follow_divided: differs(rules.follow_divided_fills, d.follow_divided_fills),
            gap_tolerance: (rules.gap_tolerance != d.gap_tolerance).then_some(rules.gap_tolerance),
            size_set: rules.size_set.map(|s| s.to_string()),
        }
    }

    fn to_rules(&self) -> Result<DrawingRules, LoadError> {
        let d = DrawingRules::default();
        let gap_tolerance = self.gap_tolerance.unwrap_or(d.gap_tolerance);
        if !(gap_tolerance.is_finite() && gap_tolerance > 0.0) {
            return Err(LoadError::NonFinite("rules.gap_tolerance".into()));
        }
        Ok(DrawingRules {
            regions_by_layer: self.areas_by_layer.unwrap_or(d.regions_by_layer),
            regions_need_fill: self.pick_filled_only.unwrap_or(d.regions_need_fill),
            stacked_fills: self.stacked_fills.unwrap_or(d.stacked_fills),
            follow_divided_fills: self.follow_divided.unwrap_or(d.follow_divided_fills),
            gap_tolerance,
            // (An id this build can't hold is left unset: the drawing's units choose.)
            size_set: self
                .size_set
                .as_deref()
                .and_then(drift_core::SizeSetId::new),
        })
    }
}

/// How lengths and angles are displayed. Every field is optional (defaults apply).
#[derive(Debug, Default, Serialize, Deserialize)]
struct DisplayRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decimals: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fraction: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zero_feet: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    angle_decimals: Option<u8>,
    /// The unit paper text sizes are shown in (`in`, `mm`, `pt`); absent, the drawing's
    /// length unit decides (an addition at 49, fixture v49.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_size: Option<String>,
}

const LENGTH_FORMATS: [(LengthFormat, &str); 7] = [
    (LengthFormat::Millimetre, "mm"),
    (LengthFormat::Centimetre, "cm"),
    (LengthFormat::Metre, "m"),
    (LengthFormat::Inch, "in"),
    (LengthFormat::Foot, "ft"),
    (LengthFormat::Architectural, "architectural"),
    (LengthFormat::FractionalInch, "fractional_in"),
];

impl DisplayRecord {
    /// Only the settings that differ from the defaults.
    fn from_units(u: Units) -> Self {
        fn diff<T: PartialEq>(a: T, b: T) -> Option<T> {
            (a != b).then_some(a)
        }
        let d = Units::default();
        Self {
            length: (u.length != d.length).then(|| {
                LENGTH_FORMATS
                    .iter()
                    .find(|(f, _)| *f == u.length)
                    .map_or("mm", |(_, n)| n)
                    .to_owned()
            }),
            decimals: diff(u.decimals, d.decimals),
            fraction: diff(u.fraction, d.fraction),
            zero_feet: diff(u.zero_feet, d.zero_feet),
            angle_decimals: diff(u.angle_decimals, d.angle_decimals),
            text_size: u.text_size.map(|t| t.symbol().to_owned()),
        }
    }

    fn to_units(&self) -> Result<Units, LoadError> {
        let d = Units::default();
        let length = match &self.length {
            None => d.length,
            Some(name) => LENGTH_FORMATS
                .iter()
                .find(|(_, n)| n == name)
                .map(|(f, _)| *f)
                .ok_or_else(|| LoadError::UnsupportedUnits(name.clone()))?,
        };
        Ok(Units {
            length,
            decimals: self.decimals.unwrap_or(d.decimals).min(10),
            fraction: self
                .fraction
                .filter(|f| drift_core::units::FRACTIONS.contains(f))
                .unwrap_or(d.fraction),
            zero_feet: self.zero_feet.unwrap_or(d.zero_feet),
            angle_decimals: self.angle_decimals.unwrap_or(d.angle_decimals).min(10),
            // (A unit this build doesn't know leaves it to follow the drawing's units.)
            text_size: self
                .text_size
                .as_deref()
                .and_then(drift_core::TextSizeUnit::from_symbol),
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct LayerRecord {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// Fill and hatch colour (v11); absent uses the stroke colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fill: Option<String>,
    weight: f64,
    linetype: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    visible: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    locked: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    print: bool,
    /// Snapped to (v23); absent is yes.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    snap: bool,
}

pub(crate) fn parse_layer_id(s: &str) -> Result<LayerId, LoadError> {
    s.strip_prefix('l')
        .and_then(|n| n.parse::<u32>().ok())
        .map(LayerId)
        .ok_or_else(|| LoadError::BadId(s.to_owned()))
}

/// Per-entity layer and appearance fields, as stored.
struct Look {
    layer: Option<String>,
    color: Option<String>,
    weight: Option<f64>,
    linetype: Option<String>,
}

impl Look {
    fn of(entity: &Entity) -> Look {
        let a = entity.appearance;
        Look {
            layer: (entity.layer != LayerId::DEFAULT).then(|| entity.layer.to_string()),
            color: a.color.map(Rgb::hex),
            weight: a.weight.map(LineWeight::mm),
            linetype: a.line_type.map(|t| t.name().to_owned()),
        }
    }

    fn apply(self, id: &str, entity: &mut Entity) -> Result<(), LoadError> {
        if let Some(l) = self.layer {
            entity.layer = parse_layer_id(&l)?;
        }
        let bad = |field: &'static str| LoadError::MissingField {
            id: id.to_owned(),
            field,
        };
        entity.appearance = Appearance {
            color: match self.color {
                Some(c) => Some(Rgb::parse(&c).ok_or_else(|| bad("color"))?),
                None => None,
            },
            weight: self.weight.map(LineWeight::nearest_cad),
            line_type: match self.linetype {
                Some(t) => Some(LineType::from_name(&t).ok_or_else(|| bad("linetype"))?),
                None => None,
            },
        };
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct VariableRecord {
    id: String,
    name: String,
    expr: String,
    kind: String,
}

/// A design option (v41; `variants` before, which held values only).
#[derive(Debug, Serialize, Deserialize)]
struct OptionRecord {
    id: String,
    name: String,
    /// Variable id → expression, for an option of values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, String>,
    /// The whole sketch, as a Drift file of its own, for a whole-sketch option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sketch: Option<serde_json::Value>,
    /// Sections the sketch has the same as the drawing, left out of `sketch` (fonts,
    /// pictures, blocks: they would double the file).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    same: Vec<String>,
}

/// The sections a whole-sketch option shares with the drawing when they are the same.
const SHAREABLE: [&str; 5] = ["patterns", "logo", "fonts", "blocks", "underlays"];

const KINDS: [(Kind, &str); 4] = [
    (Kind::Length, "length"),
    (Kind::Angle, "angle"),
    (Kind::Number, "number"),
    (Kind::YesNo, "yes_no"),
];

fn kind_name(kind: Kind) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("length", |(_, n)| n)
}

/// Parse a prefixed id like `v12`.
fn parse_prefixed(s: &str, prefix: char) -> Result<u32, LoadError> {
    s.strip_prefix(prefix)
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| LoadError::BadId(s.to_owned()))
}

fn constraint_record(
    id: ConstraintId,
    c: &Constraint,
    label: Option<DVec2>,
    driven: bool,
) -> ConstraintRecord {
    let s = |e: EntityId| Some(e.to_string());
    let mut r = ConstraintRecord {
        id: id.to_string(),
        label: label.map(|l| l.to_array()),
        driven,
        expr: None,
        ..Default::default()
    };
    let kind = match *c {
        Constraint::Coincident { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "coincident"
        }
        Constraint::Horizontal { line } => {
            r.line = s(line);
            "horizontal"
        }
        Constraint::Vertical { line } => {
            r.line = s(line);
            "vertical"
        }
        Constraint::HorizontalPoints { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "horizontal_points"
        }
        Constraint::VerticalPoints { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "vertical_points"
        }
        Constraint::Parallel { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "parallel"
        }
        Constraint::Perpendicular { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "perpendicular"
        }
        Constraint::Equal { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "equal"
        }
        Constraint::Tangent { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "tangent"
        }
        Constraint::Concentric { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "concentric"
        }
        Constraint::Coradial { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "coradial"
        }
        Constraint::Collinear { a, b } => {
            (r.a, r.b) = (s(a), s(b));
            "collinear"
        }
        Constraint::PointOnCurve { point, curve } => {
            (r.point, r.curve) = (s(point), s(curve));
            "point_on_curve"
        }
        Constraint::Symmetric { a, b, axis } => {
            (r.a, r.b, r.line) = (s(a), s(b), s(axis));
            "symmetric"
        }
        Constraint::Midpoint { point, line } => {
            (r.line, r.point) = (s(line), s(point));
            "midpoint"
        }
        Constraint::Smooth { point, a, b } => {
            (r.a, r.b, r.point) = (s(a), s(b), s(point));
            "smooth"
        }
        Constraint::MidpointOf { point, a, b } => {
            (r.a, r.b, r.point) = (s(a), s(b), s(point));
            "midpoint_of"
        }
        Constraint::EqualDistance { a, b, c, d } => {
            (r.a, r.b, r.c, r.d) = (s(a), s(b), s(c), s(d));
            "equal_distance"
        }
        Constraint::Corner { point, a, b } => {
            (r.a, r.b, r.point) = (s(a), s(b), s(point));
            "corner"
        }
        Constraint::Fix { point, at } => {
            (r.point, r.at) = (s(point), Some(at.to_array()));
            "fix"
        }
        Constraint::FixX { point, x } => {
            (r.point, r.value) = (s(point), Some(x));
            "fix_x"
        }
        Constraint::FixY { point, y } => {
            (r.point, r.value) = (s(point), Some(y));
            "fix_y"
        }
        Constraint::FixRadius { curve, radius } => {
            (r.curve, r.radius) = (s(curve), Some(radius));
            "fix_radius"
        }
        Constraint::Distance { a, b, value } => {
            (r.a, r.b, r.value) = (s(a), s(b), Some(value));
            "distance"
        }
        Constraint::HorizontalDistance { a, b, value } => {
            (r.a, r.b, r.value) = (s(a), s(b), Some(value));
            "horizontal_distance"
        }
        Constraint::VerticalDistance { a, b, value } => {
            (r.a, r.b, r.value) = (s(a), s(b), Some(value));
            "vertical_distance"
        }
        Constraint::PointLineDistance { point, line, value } => {
            (r.point, r.line, r.value) = (s(point), s(line), Some(value));
            "point_line_distance"
        }
        Constraint::Radius { curve, value } => {
            (r.curve, r.value) = (s(curve), Some(value));
            "radius"
        }
        Constraint::Diameter { curve, value } => {
            (r.curve, r.value) = (s(curve), Some(value));
            "diameter"
        }
        Constraint::RadialGap { a, b, value } => {
            (r.a, r.b, r.value) = (s(a), s(b), Some(value));
            "radial_gap"
        }
        Constraint::Angle { a, b, degrees } => {
            (r.a, r.b, r.degrees) = (s(a), s(b), Some(degrees));
            "angle"
        }
        Constraint::PointAngle { at, a, b, degrees } => {
            (r.point, r.a, r.b, r.degrees) = (s(at), s(a), s(b), Some(degrees));
            point_angles::KIND
        }
    };
    r.kind = kind.to_owned();
    r
}

fn parse_constraint_id(s: &str) -> Result<ConstraintId, LoadError> {
    parse_prefixed(s, 'c').map(ConstraintId)
}

/// A parsed constraint, its label offset (if any) and whether it is driven.
type ParsedConstraint = (ConstraintId, Constraint, Option<DVec2>, bool);

fn parse_constraint(r: ConstraintRecord) -> Result<ParsedConstraint, LoadError> {
    let missing = |field: &'static str| LoadError::MissingField {
        id: r.id.clone(),
        field,
    };
    let entity = |v: &Option<String>, field| -> Result<EntityId, LoadError> {
        parse_id(v.as_deref().ok_or_else(|| missing(field))?)
    };
    let number = |v: Option<f64>, field| v.ok_or_else(|| missing(field));
    let (a, b) = (|| entity(&r.a, "a"), || entity(&r.b, "b"));
    let constraint = match r.kind.as_str() {
        "coincident" => Constraint::Coincident { a: a()?, b: b()? },
        "horizontal" => Constraint::Horizontal {
            line: entity(&r.line, "line")?,
        },
        "vertical" => Constraint::Vertical {
            line: entity(&r.line, "line")?,
        },
        "horizontal_points" => Constraint::HorizontalPoints { a: a()?, b: b()? },
        "vertical_points" => Constraint::VerticalPoints { a: a()?, b: b()? },
        "parallel" => Constraint::Parallel { a: a()?, b: b()? },
        "perpendicular" => Constraint::Perpendicular { a: a()?, b: b()? },
        "equal" => Constraint::Equal { a: a()?, b: b()? },
        "tangent" => Constraint::Tangent { a: a()?, b: b()? },
        "concentric" => Constraint::Concentric { a: a()?, b: b()? },
        "coradial" => Constraint::Coradial { a: a()?, b: b()? },
        "collinear" => Constraint::Collinear { a: a()?, b: b()? },
        "point_on_curve" => Constraint::PointOnCurve {
            point: entity(&r.point, "point")?,
            curve: entity(&r.curve, "curve")?,
        },
        "symmetric" => Constraint::Symmetric {
            a: a()?,
            b: b()?,
            axis: entity(&r.line, "line")?,
        },
        "smooth" => Constraint::Smooth {
            point: entity(&r.point, "point")?,
            a: a()?,
            b: b()?,
        },
        "midpoint" => Constraint::Midpoint {
            point: entity(&r.point, "point")?,
            line: entity(&r.line, "line")?,
        },
        "midpoint_of" => Constraint::MidpointOf {
            point: entity(&r.point, "point")?,
            a: a()?,
            b: b()?,
        },
        "equal_distance" => Constraint::EqualDistance {
            a: a()?,
            b: b()?,
            c: entity(&r.c, "c")?,
            d: entity(&r.d, "d")?,
        },
        "corner" => Constraint::Corner {
            point: entity(&r.point, "point")?,
            a: a()?,
            b: b()?,
        },
        "fix" => Constraint::Fix {
            point: entity(&r.point, "point")?,
            at: DVec2::from(r.at.ok_or_else(|| missing("at"))?),
        },
        "fix_x" => Constraint::FixX {
            point: entity(&r.point, "point")?,
            x: number(r.value, "value")?,
        },
        "fix_y" => Constraint::FixY {
            point: entity(&r.point, "point")?,
            y: number(r.value, "value")?,
        },
        "fix_radius" => Constraint::FixRadius {
            curve: entity(&r.curve, "curve")?,
            radius: number(r.radius, "radius")?,
        },
        "distance" => Constraint::Distance {
            a: a()?,
            b: b()?,
            value: number(r.value, "value")?,
        },
        "horizontal_distance" => Constraint::HorizontalDistance {
            a: a()?,
            b: b()?,
            value: number(r.value, "value")?,
        },
        "vertical_distance" => Constraint::VerticalDistance {
            a: a()?,
            b: b()?,
            value: number(r.value, "value")?,
        },
        "point_line_distance" => Constraint::PointLineDistance {
            point: entity(&r.point, "point")?,
            line: entity(&r.line, "line")?,
            value: number(r.value, "value")?,
        },
        "radius" => Constraint::Radius {
            curve: entity(&r.curve, "curve")?,
            value: number(r.value, "value")?,
        },
        "diameter" => Constraint::Diameter {
            curve: entity(&r.curve, "curve")?,
            value: number(r.value, "value")?,
        },
        "radial_gap" => Constraint::RadialGap {
            a: a()?,
            b: b()?,
            value: number(r.value, "value")?,
        },
        "angle" => Constraint::Angle {
            a: a()?,
            b: b()?,
            degrees: number(r.degrees, "degrees")?,
        },
        point_angles::KIND => Constraint::PointAngle {
            at: entity(&r.point, "point")?,
            a: a()?,
            b: b()?,
            degrees: number(r.degrees, "degrees")?,
        },
        other => return Err(LoadError::UnknownConstraint(other.to_owned())),
    };
    let label = r.label.map(DVec2::from);
    if label.is_some_and(|l| !l.is_finite()) {
        return Err(LoadError::NonFinite(r.id));
    }
    Ok((parse_constraint_id(&r.id)?, constraint, label, r.driven))
}

/// The whole file. (`format`, `version` and `reader` are checked by `migrate`; anything this
/// build doesn't know is passed over here and carried through by [`carry`].)
#[derive(Debug, Deserialize)]
struct FileRecord {
    #[serde(default)]
    meta: Metadata,
    #[serde(default)]
    display: Option<DisplayRecord>,
    #[serde(default)]
    drafting: Option<drafting::DraftRecord>,
    #[serde(default)]
    layers: Vec<LayerRecord>,
    #[serde(default)]
    current_layer: Option<String>,
    #[serde(default)]
    variables: Vec<VariableRecord>,
    #[serde(default)]
    entities: Vec<EntityRecord>,
    #[serde(default)]
    constraints: Vec<ConstraintRecord>,
    #[serde(default)]
    measurements: Vec<ConstraintRecord>,
    #[serde(default)]
    options: Vec<OptionRecord>,
    #[serde(default)]
    fills: Vec<drafting::FillRecord>,
    #[serde(default)]
    annotations: Vec<drafting::AnnotationRecord>,
    /// Dimensions and annotations not shown everywhere.
    #[serde(default)]
    shown: Vec<drafting::ShownRecord>,
    /// Dimensions and annotations with settings of their own over the drafting style.
    #[serde(default)]
    styles: Vec<drafting::StyleRecord>,
    /// The styles they can follow, by name.
    #[serde(default)]
    named_styles: Vec<drafting::NamedStyleRecord>,
    /// The drawing's view templates (54.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    view_templates: Vec<sheets::ViewTemplateRecord>,
    /// The drawing's categories, in the order of its list (54.29).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    categories: Vec<blocks::CategoryRecord>,
    /// The drawing's rooms (54.7).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rooms: Vec<rooms::RoomRecord>,
    /// The drawing's keynotes (54.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keynotes: Vec<keynotes::KeynoteRecord>,
    /// What its legends say (54.11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    legend_words: Vec<legends::LegendWordsRecord>,
    /// Its title block masters (54.13).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sheet_masters: Vec<sheets::SheetMasterRecord>,
    /// Imported hatch patterns, as `.pat` text.
    #[serde(default)]
    patterns: Option<String>,
    /// The title blocks' logo, as SVG text.
    #[serde(default)]
    logo: Option<String>,
    /// How closed areas and fills behave (v39).
    #[serde(default)]
    rules: Option<RulesRecord>,
    /// The project the sheets share.
    #[serde(default)]
    project: Option<sheets::ProjectRecord>,
    /// The fields of the drawing's own that every sheet has (54.2).
    #[serde(default)]
    sheet_fields: Vec<sheets::CustomFieldRecord>,
    /// The drawing's revisions, first to last (v53).
    #[serde(default)]
    issues: Vec<sheets::IssueRecord>,
    /// The fonts the drawing carries, and the one its annotations are set in.
    #[serde(default)]
    fonts: Option<fonts::FontsRecord>,
    #[serde(default)]
    views: Vec<sheets::ViewRecord>,
    #[serde(default)]
    sheets: Vec<sheets::SheetRecord>,
    #[serde(default)]
    groups: Vec<GroupRecord>,
    /// Curves drawn as one shape (v38).
    #[serde(default)]
    paths: Vec<PathRecord>,
    /// Where curves stack on their layer, for those not at its top (v40).
    #[serde(default)]
    stack: Vec<StackRecord>,
    /// The curves a yes/no variable shows or hides in a block made of them (v52).
    #[serde(default)]
    shown_when: Vec<ShownWhenRecord>,
    #[serde(default)]
    blocks: Vec<blocks::BlockRecord>,
    #[serde(default)]
    instances: Vec<blocks::InstanceRecord>,
    #[serde(default)]
    block_points: Vec<blocks::BlockPointRecord>,
    #[serde(default)]
    underlays: Vec<underlays::UnderlayRecord>,
    #[serde(default)]
    texts: Vec<texts::TextRecord>,
    /// Runs of wall and what they made (an addition at 42: fixture v42.1).
    #[serde(default)]
    walls: Vec<walls::WallRecord>,
    /// How high those without a height of their own are (54.24).
    #[serde(default)]
    wall_height: Option<arrays::AmountRecord>,
    /// Dimensions showing a wall's thickness (an addition at 42: fixture v42.1).
    #[serde(default)]
    property_dims: Vec<walls::PropertyDimRecord>,
    /// Doors, windows and openings in walls (an addition at 42: fixture v42.2).
    #[serde(default)]
    openings: Vec<openings::OpeningRecord>,
    /// Offsets of chains of curves and what they made (an addition at 44: fixture v44.1).
    #[serde(default)]
    offsets: Vec<offsets::OffsetRecord>,
    /// Arrays of curves and block copies and what they made (an addition at 54: fixture
    /// v54.5).
    #[serde(default)]
    arrays: Vec<arrays::ArrayRecord>,
    /// Profiles run along paths and what they made (an addition at 54: fixture v54.31).
    #[serde(default)]
    sweeps: Vec<sweeps::SweepRecord>,
    /// Drawings made against another part of the drawing, and what in them follows it (v54).
    #[serde(default)]
    linked_views: Vec<links::LinkedViewRecord>,
    #[serde(default)]
    links: Vec<links::LinkRecord>,
    /// Where views of 3D models came from, to draw them again (an addition at 54: fixture
    /// v54.25).
    #[serde(default)]
    models: Vec<models::ModelRecord>,
    /// Which shape, as it was drawn, each curve joined end to end is in (an addition at 45:
    /// fixture v45.1, #439).
    #[serde(default)]
    figures: Vec<FigureRecord>,
}

/// A named group of entities.
#[derive(Debug, Serialize, Deserialize)]
struct GroupRecord {
    id: String,
    name: String,
    members: Vec<String>,
}

/// Where a curve stacks among its layer's fills and curves.
#[derive(Debug, Serialize, Deserialize)]
struct StackRecord {
    id: String,
    order: i32,
}

/// A curve that a block made of it shows only while a yes/no variable says yes (or, with
/// `not`, while it says no).
#[derive(Debug, Serialize, Deserialize)]
struct ShownWhenRecord {
    id: String,
    #[serde(flatten)]
    when: ShownWhen,
}

/// When a block's curve or fill is shown: `variable` says yes, or (`not`) says no (v52).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ShownWhen {
    variable: String,
    #[serde(default, skip_serializing_if = "preds::is_false")]
    not: bool,
}

impl ShownWhen {
    pub(crate) fn of(s: drift_core::ShownWhen) -> Self {
        ShownWhen {
            variable: s.variable.to_string(),
            not: !s.is,
        }
    }

    pub(crate) fn parse(&self) -> Result<drift_core::ShownWhen, LoadError> {
        Ok(drift_core::ShownWhen {
            variable: VariableId(parse_prefixed(&self.variable, 'v')?),
            is: !self.not,
        })
    }
}

/// The curves of one figure: one shape as it was drawn (#439).
#[derive(Debug, Serialize, Deserialize)]
struct FigureRecord {
    id: String,
    curves: Vec<String>,
}

/// Curves drawn as one shape, in order round it.
#[derive(Debug, Serialize, Deserialize)]
struct PathRecord {
    id: String,
    curves: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    closed: bool,
}

/// The figures, each with its curves, in order.
fn figure_records(doc: &Document) -> Vec<FigureRecord> {
    let mut figures: BTreeMap<drift_core::FigureId, Vec<String>> = BTreeMap::new();
    for (id, e) in doc.iter() {
        if let Some(f) = e.figure
            && e.kind.ends().is_some()
        {
            figures.entry(f).or_default().push(id.to_string());
        }
    }
    figures
        .into_iter()
        .map(|(id, curves)| FigureRecord {
            id: id.to_string(),
            curves,
        })
        .collect()
}

/// Put the curves of the file's figures in them. A curve an older build deleted, or made
/// something without ends, is passed over (rule 3 of docs/file-format.md); a curve can be in
/// only one figure.
fn insert_figures(doc: &mut Document, figures: Vec<FigureRecord>) -> Result<(), LoadError> {
    let mut seen = std::collections::HashSet::new();
    for r in figures {
        // (Ids stay well short of the largest, so new figures always have room.)
        let id = drift_core::FigureId(
            Some(parse_prefixed(&r.id, 'd')?)
                .filter(|n| *n < 1 << 31)
                .ok_or_else(|| LoadError::BadId(r.id.clone()))?,
        );
        if !seen.insert(id) {
            return Err(LoadError::DuplicateId(r.id));
        }
        for c in &r.curves {
            let curve = parse_id(c)?;
            match doc.get(curve) {
                Some(e) if e.kind.ends().is_some() => {
                    if e.figure.is_some() {
                        return Err(LoadError::DuplicateId(c.clone()));
                    }
                    doc.set_figure(curve, Some(id));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn parse_id(s: &str) -> Result<EntityId, LoadError> {
    parse_prefixed(s, 'e').map(EntityId)
}

/// The words an error names a maker of entities by (walls, offsets) and what it made.
struct Maker {
    many: &'static str,
    curve: &'static str,
    point: &'static str,
}

/// An entity a file says `by` made: claimed once (`seen`), and of the kind it is listed as.
/// `None` for one an older build deleted: it is made again on opening.
fn take_made(
    doc: &Document,
    seen: &mut std::collections::HashSet<EntityId>,
    by: &Maker,
    e: &str,
    point: bool,
) -> Result<Option<EntityId>, LoadError> {
    let id = parse_id(e)?;
    if !seen.insert(id) {
        return Err(LoadError::BadId(format!("{e} is made by two {}", by.many)));
    }
    match doc.get(id) {
        None => Ok(None),
        Some(x) if x.kind.is_point() != point => Err(LoadError::BadId(format!(
            "{e} is {}, but isn't one",
            if point { by.point } else { by.curve }
        ))),
        Some(_) => Ok(Some(id)),
    }
}

fn record(id: EntityId, entity: &Entity) -> EntityRecord {
    let style = entity.style.into();
    let id = id.to_string();
    let Look {
        layer,
        color,
        weight,
        linetype,
    } = Look::of(entity);
    match entity.kind {
        EntityKind::Point(at) => EntityRecord::Point {
            id,
            at: at.to_array(),
            style,
            layer,
            color,
            weight,
            linetype,
        },
        EntityKind::Line { a, b } => EntityRecord::Line {
            id,
            a: a.to_string(),
            b: b.to_string(),
            style,
            layer,
            color,
            weight,
            linetype,
            arm: false,
        },
        EntityKind::Circle { center, radius } => EntityRecord::Circle {
            id,
            center: center.to_string(),
            radius,
            style,
            layer,
            color,
            weight,
            linetype,
        },
        EntityKind::Ellipse {
            center,
            major,
            minor,
        } => EntityRecord::Ellipse {
            id,
            center: center.to_string(),
            major: major.to_string(),
            minor: minor.to_string(),
            start: None,
            end: None,
            style,
            layer,
            color,
            weight,
            linetype,
        },
        EntityKind::EllipseArc {
            center,
            major,
            minor,
            start,
            end,
        } => EntityRecord::Ellipse {
            id,
            center: center.to_string(),
            major: major.to_string(),
            minor: minor.to_string(),
            start: Some(start.to_string()),
            end: Some(end.to_string()),
            style,
            layer,
            color,
            weight,
            linetype,
        },
        EntityKind::Bezier { a, c1, c2, b } => EntityRecord::Bezier {
            id,
            a: a.to_string(),
            c1: c1.to_string(),
            c2: c2.to_string(),
            b: b.to_string(),
            style,
            layer,
            color,
            weight,
            linetype,
        },
        EntityKind::Arc { center, start, end } => EntityRecord::Arc {
            id,
            center: center.to_string(),
            start: start.to_string(),
            end: end.to_string(),
            style,
            layer,
            color,
            weight,
            linetype,
        },
    }
}

/// Serialize a document to `.drift` JSON, with what this build didn't know in the file it was
/// read from written back (see [`save_checked`]).
pub fn save(doc: &Document, meta: &Metadata) -> String {
    save_checked(doc, meta).text
}

/// A saved drawing.
#[derive(Debug)]
pub struct Saved {
    pub text: String,
    /// Things from a newer Drift in the file it was read from couldn't be kept: the record
    /// that held them was deleted, the field cleared, or a list without ids changed length.
    /// (Records that were only changed keep them.)
    pub loses_newer_data: bool,
    /// What is carried from here on, once `text` is written: it goes in the drawing's
    /// [`Metadata::carried`], so that the next save compares with this file (and doesn't
    /// warn again about what this one left out).
    pub carried: Carried,
}

/// [`save`], also saying whether anything from a newer Drift had to be left out.
pub fn save_checked(doc: &Document, meta: &Metadata) -> Saved {
    let plain = write(doc, meta);
    match &meta.carried.0 {
        Some(kept) => {
            let holds = |id: &str| doc.holds_id(id);
            let (text, loses_newer_data) = kept.merge(&plain, holds);
            let carried = Carried(
                kept.after_saving(&text, plain, holds)
                    .map(std::sync::Arc::new),
            );
            Saved {
                text,
                loses_newer_data,
                carried,
            }
        }
        None => Saved {
            text: plain,
            loses_newer_data: false,
            carried: Carried::default(),
        },
    }
}

/// The whole file as this build writes it, in the order it is written. (`FileRecord` reads
/// it.) Tables a drawing doesn't use are left out; `entities` and `constraints` always come.
#[derive(Serialize)]
struct FileOut<'a> {
    format: &'static str,
    version: u32,
    reader: u32,
    meta: &'a Metadata,
    #[serde(skip_serializing_if = "Option::is_none")]
    display: Option<DisplayRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    patterns: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    logo: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rules: Option<RulesRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<sheets::ProjectRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sheet_fields: Vec<sheets::CustomFieldRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    issues: Vec<sheets::IssueRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fonts: Option<fonts::FontsRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drafting: Option<drafting::DraftRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layers: Option<Vec<LayerRecord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_layer: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    variables: Vec<VariableRecord>,
    entities: Vec<EntityRecord>,
    constraints: Vec<ConstraintRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    measurements: Vec<ConstraintRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    options: Vec<OptionRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    fills: Vec<drafting::FillRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<drafting::AnnotationRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shown: Vec<drafting::ShownRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    named_styles: Vec<drafting::NamedStyleRecord>,
    /// The drawing's view templates (54.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    view_templates: Vec<sheets::ViewTemplateRecord>,
    /// The drawing's categories, in the order of its list (54.29).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    categories: Vec<blocks::CategoryRecord>,
    /// The drawing's rooms (54.7).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rooms: Vec<rooms::RoomRecord>,
    /// The drawing's keynotes (54.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keynotes: Vec<keynotes::KeynoteRecord>,
    /// What its legends say (54.11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    legend_words: Vec<legends::LegendWordsRecord>,
    /// Its title block masters (54.13).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sheet_masters: Vec<sheets::SheetMasterRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    styles: Vec<drafting::StyleRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    views: Vec<sheets::ViewRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sheets: Vec<sheets::SheetRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    groups: Vec<GroupRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    paths: Vec<PathRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stack: Vec<StackRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shown_when: Vec<ShownWhenRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    blocks: Vec<blocks::BlockRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    instances: Vec<blocks::InstanceRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    block_points: Vec<blocks::BlockPointRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    underlays: Vec<underlays::UnderlayRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    texts: Vec<texts::TextRecord>,
    // (After the entities, paths and fills they name.)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    walls: Vec<walls::WallRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wall_height: Option<arrays::AmountRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    property_dims: Vec<walls::PropertyDimRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    openings: Vec<openings::OpeningRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    offsets: Vec<offsets::OffsetRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    arrays: Vec<arrays::ArrayRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sweeps: Vec<sweeps::SweepRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    linked_views: Vec<links::LinkedViewRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: Vec<links::LinkRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    models: Vec<models::ModelRecord>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    figures: Vec<FigureRecord>,
}

/// The drawing as this build writes it, without anything carried through.
fn write(doc: &Document, meta: &Metadata) -> String {
    layout::to_file(&file_out(doc, meta))
}

/// `file`, with `doc`'s angles about a point as builds before them know angles.
fn with_arms<'a>(doc: &Document, meta: &Metadata, mut file: FileOut<'a>) -> FileOut<'a> {
    let Some(mut arms) = point_angles::Arms::of(doc, &meta.arms.0) else {
        return file;
    };
    for table in [&mut file.constraints, &mut file.measurements] {
        table.retain_mut(|r| {
            let angle = r.kind == point_angles::KIND;
            let names = point_angles::Names {
                kind: &mut r.kind,
                point: &mut r.point,
                a: &mut r.a,
                b: &mut r.b,
                by_points: &mut r.by_points,
            };
            let written = arms.name(names);
            if angle && written {
                point_angles::halved(r);
            }
            written
        });
    }
    for sheet in &mut file.sheets {
        sheet.name_angles(&mut arms);
    }
    file.entities.extend(arms.records());
    file
}

/// The records of the file for `doc`.
fn file_out<'a>(doc: &'a Document, meta: &'a Metadata) -> FileOut<'a> {
    file_out_as_read(doc, meta, &AsRead::default())
}

/// What was repaired on reading, as the file had it.
#[derive(Default)]
struct AsRead {
    /// The sheets whose own annotations were (v45).
    sheets: Vec<(drift_core::SheetId, drift_core::Sheet)>,
    layers: lost_layers::LostLayers,
    /// The views that let go of their template, or whose layers were gone (54.3).
    views: Vec<(drift_core::ViewId, drift_core::View)>,
    /// The marks that let go of a view, or of a placement of one, that isn't there.
    marks: Vec<(drift_core::AnnotationId, drift_core::Annotation)>,
    /// The keynotes, if any was.
    keynotes: Option<Vec<keynotes::KeynoteRecord>>,
    /// What legends say, if any of it was dropped.
    legend_words: Option<Vec<legends::LegendWordsRecord>>,
    /// The sweeps, if there are any: one put right or left out isn't to come back (54.31).
    sweeps: Option<Vec<sweeps::SweepRecord>>,
}

/// [`file_out`], with what is in `as_read` written as it is there instead of as `doc` has it:
/// what this build writes for a file as it was read, before it was repaired (see
/// [`load_with_notes`]).
fn file_out_as_read<'a>(doc: &'a Document, meta: &'a Metadata, as_read: &AsRead) -> FileOut<'a> {
    let default_layers = {
        let mut layers = doc.layers();
        matches!(
            (layers.next(), layers.next()),
            (Some((LayerId::DEFAULT, l)), None) if *l == Layer::new(Layer::CAD_ZERO)
        )
    };
    let layers = (!default_layers).then(|| {
        doc.layers()
            .map(|(id, l)| LayerRecord {
                id: id.to_string(),
                name: l.name.clone(),
                color: l.color.map(Rgb::hex),
                fill: l.fill_color.map(Rgb::hex),
                weight: l.weight.mm(),
                linetype: l.line_type.name().to_owned(),
                visible: l.visible,
                locked: l.locked,
                print: l.printable,
                snap: l.snappable,
            })
            .collect()
    });
    let variables = doc
        .variables()
        .map(|(id, v)| VariableRecord {
            id: id.to_string(),
            name: v.name.clone(),
            expr: v.expr.clone(),
            kind: kind_name(v.kind).to_owned(),
        })
        .collect();
    let constraints = doc
        .constraints()
        .map(|(id, c)| {
            let mut r = constraint_record(id, c, doc.model_placement(id), doc.is_driven(id));
            r.paper_label = doc.placement(id).map(|l| l.to_array());
            r.expr = doc.expression(id).map(str::to_owned);
            let ext = doc.extension_starts(id);
            r.ext = (ext != [None, None]).then_some(ext);
            if let Some(spot) = doc.label_spot(id) {
                r.label_at = Some(spot.at.to_array());
                r.label_leader = (!spot.leader).then_some(false);
            }
            if let Some(n) = doc.dim_note(id) {
                r.prefix = (!n.prefix.is_empty()).then(|| n.prefix.clone());
                r.suffix = (!n.suffix.is_empty()).then(|| n.suffix.clone());
                r.tol = drafting::tolerance_record(&n.tolerance);
                r.below = (!n.below.is_empty()).then(|| n.below.clone());
                r.above = (!n.above.is_empty()).then(|| n.above.clone());
                r.text = (!n.text.is_empty()).then(|| n.text.clone());
            }
            r
        })
        .collect();
    let measurements = doc
        .measurements()
        .map(|(id, c)| {
            let mut r = constraint_record(ConstraintId(1), c, None, false);
            r.id = id.to_string();
            // Measurements have no value of their own.
            (r.value, r.degrees) = (None, None);
            r
        })
        .collect();
    let mut sections = None;
    let options = doc
        .variants()
        .map(|(id, v)| {
            let mut record = OptionRecord {
                id: id.to_string(),
                name: v.name.clone(),
                values: v
                    .values
                    .iter()
                    .map(|(var, e)| (var.to_string(), e.clone()))
                    .collect(),
                sketch: None,
                same: Vec::new(),
            };
            if let Some(sketch) = &v.sketch {
                let sections = sections.get_or_insert_with(|| shareable_sections(doc, as_read));
                let mut value = layout::record_value(&file_out(sketch, &Metadata::default()));
                if let Some(map) = value.as_object_mut() {
                    for key in SHAREABLE {
                        if map.get(key).is_some_and(|v| sections.get(key) == Some(v)) {
                            map.remove(key);
                            record.same.push(key.to_owned());
                        }
                    }
                }
                record.sketch = Some(value);
            }
            record
        })
        .collect();
    let shown_refs: std::collections::BTreeSet<drift_core::AnnotationRef> = doc
        .shown_settings()
        .map(|(r, _)| r)
        .chain(doc.only_in_settings().map(|(r, _)| r))
        .collect();
    let rules = RulesRecord::from_rules(doc.rules());
    let file = FileOut {
        format: FORMAT_TAG,
        version: FORMAT_VERSION,
        reader: READER_VERSION,
        meta,
        display: (doc.units() != Units::default()).then(|| DisplayRecord::from_units(doc.units())),
        patterns: Some(doc.custom_patterns()).filter(|p| !p.is_empty()),
        logo: Some(doc.logo()).filter(|l| !l.is_empty()),
        rules: (rules != RulesRecord::default()).then_some(rules),
        project: sheets::project_record(doc.project()),
        sheet_fields: doc
            .project()
            .custom
            .iter()
            .map(|f| sheets::CustomFieldRecord {
                name: f.name.clone(),
                value: f.value.clone(),
            })
            .collect(),
        issues: doc.issues().iter().map(sheets::issue_record).collect(),
        fonts: fonts::fonts_record(doc.fonts(), &doc.fonts_in_use()),
        drafting: drafting::draft_record(&doc.draft_style()),
        layers,
        current_layer: (doc.current_layer() != LayerId::DEFAULT)
            .then(|| doc.current_layer().to_string()),
        variables,
        entities: doc.iter().map(|(id, entity)| record(id, entity)).collect(),
        constraints,
        measurements,
        options,
        fills: doc
            .fills()
            .map(|(id, f)| {
                let mut r = drafting::fill_record(doc, id, f);
                if let Some(l) = as_read.layers.of(&r.id) {
                    r.layer = Some(l.clone());
                }
                r
            })
            .collect(),
        annotations: doc
            .annotations()
            .map(|(id, a)| {
                let was = as_read.marks.iter().find(|(i, _)| *i == id);
                drafting::annotation_record(id, was.map_or(a, |(_, a)| a))
            })
            .collect(),
        shown: shown_refs
            .into_iter()
            .map(|r| drafting::shown_record(r, doc.shown(r), doc.only_in(r)))
            .collect(),
        named_styles: doc
            .named_styles()
            .iter()
            .map(drafting::named_style_record)
            .collect(),
        view_templates: doc
            .view_templates()
            .iter()
            .map(sheets::view_template_record)
            .collect(),
        categories: doc.categories().map(blocks::category_record).collect(),
        rooms: doc.rooms().map(rooms::room_record).collect(),
        keynotes: match &as_read.keynotes {
            Some(as_read) => as_read.clone(),
            None => doc.keynotes().map(keynotes::keynote_record).collect(),
        },
        legend_words: match &as_read.legend_words {
            Some(as_read) => as_read.clone(),
            None => legends::words_out(doc),
        },
        sheet_masters: (doc.sheet_masters().iter())
            .map(sheets::sheet_master_record)
            .collect(),
        styles: doc
            .style_overrides()
            .map(|(r, s)| drafting::override_record(r, &s))
            .collect(),
        views: doc
            .views()
            .map(|(id, v)| {
                let was = as_read.views.iter().find(|(i, _)| *i == id);
                // (What is deleted since a view hid it isn't written: its id may be given
                // again once the drawing is opened.)
                let gone = |t: &drift_core::ViewThing| !doc.thing_exists(*t);
                let stale = v.hidden_things.iter().any(gone) || v.thing_looks.keys().any(gone);
                match was {
                    Some((_, was)) => sheets::view_record(id, was),
                    None if stale => {
                        let mut v = v.clone();
                        v.hidden_things.retain(|t| !gone(t));
                        v.thing_looks.retain(|t, _| !gone(t));
                        sheets::view_record(id, &v)
                    }
                    None => sheets::view_record(id, v),
                }
            })
            .collect(),
        sheets: doc
            .sheets()
            .map(|(id, s)| {
                let was = as_read.sheets.iter().find(|(i, _)| *i == id);
                match was {
                    Some((_, was)) => sheets::sheet_record(None, id, was),
                    None => sheets::sheet_record(Some(doc), id, s),
                }
            })
            .collect(),
        groups: doc
            .groups()
            .map(|(id, g)| GroupRecord {
                id: id.to_string(),
                name: g.name.clone(),
                members: g.members.iter().map(|e| e.to_string()).collect(),
            })
            .collect(),
        paths: doc
            .paths()
            .map(|(id, p)| PathRecord {
                id: id.to_string(),
                curves: p.curves.iter().map(|e| e.to_string()).collect(),
                closed: p.closed,
            })
            .collect(),
        stack: doc
            .iter()
            .filter_map(|(id, e)| Some((id, e.order?)))
            .map(|(id, order)| StackRecord {
                id: id.to_string(),
                order,
            })
            .collect(),
        shown_when: doc
            .shown_whens()
            .map(|(id, shown)| ShownWhenRecord {
                id: id.to_string(),
                when: ShownWhen::of(shown),
            })
            .collect(),
        blocks: doc
            .blocks()
            .map(|(id, b)| blocks::block_record(id, b))
            .collect(),
        instances: doc
            .instances()
            .map(|(id, i)| blocks::instance_record(id, i))
            .collect(),
        block_points: doc
            .block_refs_in_use()
            .into_iter()
            .map(|(id, of)| blocks::block_point_record(id, of))
            .collect(),
        underlays: doc
            .underlays()
            .map(|(id, u)| {
                let mut r = underlays::underlay_record(id, u);
                if let Some(l) = as_read.layers.of(&r.id) {
                    r.layer = Some(l.clone());
                }
                r
            })
            .collect(),
        texts: doc
            .texts()
            .map(|(id, t)| texts::text_record(id, t))
            .collect(),
        wall_height: doc.wall_height().and_then(arrays::amount),
        walls: doc
            .walls()
            .map(|(id, w)| {
                let mut r = walls::wall_record(doc, id, w);
                if let Some(l) = as_read.layers.of(&r.id) {
                    r.layer.clone_from(l);
                }
                r
            })
            .collect(),
        property_dims: doc
            .property_dims()
            .filter_map(|(id, d)| walls::property_dim_record(id, d))
            .collect(),
        openings: doc
            .openings()
            .map(|(id, o)| {
                let mut r = openings::opening_record(doc, id, o);
                if let Some(l) = as_read.layers.of(&r.id) {
                    r.layer = Some(l.clone());
                }
                r
            })
            .collect(),
        offsets: doc
            .offsets()
            .map(|(id, o)| offsets::offset_record(doc, id, o))
            .collect(),
        arrays: doc
            .arrays()
            .map(|(id, a)| arrays::array_record(doc, id, a))
            .collect(),
        sweeps: match &as_read.sweeps {
            Some(as_read) => as_read.clone(),
            None => sweeps::records(doc),
        },
        linked_views: doc
            .linked_views()
            .map(|(id, v)| links::linked_view_record(id, v))
            .collect(),
        links: doc
            .links()
            .map(|(id, l)| links::link_record(id, l))
            .collect(),
        models: models::records(doc),
        figures: figure_records(doc),
    };
    with_arms(doc, meta, file)
}

/// The drawing's [`SHAREABLE`] sections as [`file_out_as_read`] writes them.
fn shareable_sections(
    doc: &Document,
    as_read: &AsRead,
) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    if !doc.custom_patterns().is_empty() {
        map.insert("patterns".into(), doc.custom_patterns().into());
    }
    if !doc.logo().is_empty() {
        map.insert("logo".into(), doc.logo().into());
    }
    if let Some(record) = fonts::fonts_record(doc.fonts(), &doc.fonts_in_use()) {
        map.insert("fonts".into(), layout::record_value(&record));
    }
    let blocks: Vec<_> = doc
        .blocks()
        .map(|(id, b)| layout::record_value(&blocks::block_record(id, b)))
        .collect();
    if !blocks.is_empty() {
        map.insert("blocks".into(), blocks.into());
    }
    let underlays: Vec<_> = doc
        .underlays()
        .map(|(id, u)| {
            let mut r = underlays::underlay_record(id, u);
            if let Some(l) = as_read.layers.of(&r.id) {
                r.layer = Some(l.clone());
            }
            layout::record_value(&r)
        })
        .collect();
    if !underlays.is_empty() {
        map.insert("underlays".into(), underlays.into());
    }
    map
}

/// Parse `.drift` JSON, upgrading older versions.
pub fn load(text: &str) -> Result<(Document, Metadata), LoadError> {
    load_with_notes(text).map(|(doc, meta, _)| (doc, meta))
}

/// Load a file, also saying what had to be left out to open it: relations that had become
/// meaningless (a point held on a curve it is the end of), which older builds could save.
///
/// Fields and tables this build doesn't know are passed over; when the file has any, it is
/// kept in the [`Metadata`] so that [`save`] writes them back.
pub fn load_with_notes(text: &str) -> Result<(Document, Metadata, Vec<String>), LoadError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    // Older files were written by strict builds, whose fields this one knows.
    let may_carry = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .is_some_and(|v| v >= u64::from(FORMAT_VERSION));
    let (mut doc, mut meta, notes, as_read) = load_value_as_read(value)?;
    // What this build writes for the file as it was read: with what was repaired (a sheet's
    // annotations, a layer that is gone) written as the file had it. So a repair is a change (the next save
    // writes it), not something of the file's this build doesn't know (which it would keep,
    // and repair again on every opening).
    if may_carry
        && let Some(kept) = carry::Kept::find(
            text,
            layout::to_file(&file_out_as_read(&doc, &meta, &as_read)),
            |id| doc.holds_id(id),
        )
    {
        // What it names keeps referring to what the newer build meant, never to something
        // made here.
        doc.reserve_ids(kept.named());
        meta.carried = Carried(Some(std::sync::Arc::new(kept)));
    }
    Ok((doc, meta, notes))
}

/// [`load_with_notes`] from parsed JSON.
fn load_value(value: serde_json::Value) -> Result<(Document, Metadata, Vec<String>), LoadError> {
    load_value_as_read(value).map(|(doc, meta, notes, _)| (doc, meta, notes))
}

/// A drawing, its metadata, what was said on reading, and what was repaired, as the file had
/// it.
type Loaded = (Document, Metadata, Vec<String>, AsRead);

/// [`load_value`], with what was repaired on reading, as the file had it.
///
/// The phases below run in this order and no other: each reads what the ones before it put
/// in the drawing, and a file with several faults is refused for the first one met.
fn load_value_as_read(value: serde_json::Value) -> Result<Loaded, LoadError> {
    let older_rules = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .is_some_and(|v| v < 39);
    let mut value = migrate(value)?;
    let arms = point_angles::take_arms(&mut value);
    // What whole-sketch options share with the drawing.
    let sections: BTreeMap<&str, serde_json::Value> = SHAREABLE
        .into_iter()
        .filter_map(|key| Some((key, value.get(key)?.clone())))
        .collect();
    let mut file: FileRecord = serde_json::from_value(value)?;
    file.meta.older_rules = older_rules;
    if file.meta.units != "mm" {
        return Err(LoadError::UnsupportedUnits(file.meta.units));
    }
    let (layers, note) = lost_layers::LostLayers::mend(&mut file);

    let entities = read_entities(file.entities)?;
    let (constraints, mut aside) = read_constraints(file.constraints)?;
    let block_points = read_block_points(file.block_points)?;
    // Those on block copies wait for the copies.
    let points: std::collections::HashSet<EntityId> =
        block_points.iter().map(|(_, id, _)| *id).collect();
    let (on_copies, constraints): (Vec<_>, Vec<_>) = constraints
        .into_iter()
        .partition(|(_, c): &(_, Constraint)| c.entities().any(|e| points.contains(&e)));
    let (mut doc, dropped) = Document::from_parts_dropping_degenerate(entities, constraints)
        .map_err(LoadError::Document)?;
    let mut said: Vec<String> = note.into_iter().collect();
    // Layers, blocks and copies first: a dimension may be on a copy's geometry.
    read_layers(&mut doc, file.layers)?;
    // (Before the blocks, which are checked against them.)
    blocks::insert_categories(&mut doc, file.categories)?;
    doc.reserve_ids(layers.ids());
    read_blocks(
        &mut doc,
        &mut said,
        file.blocks,
        file.instances,
        block_points,
    )?;
    finish_constraints(&mut doc, &mut said, &mut aside, on_copies, dropped)?;
    if let Some(display) = &file.display {
        doc.set_units(display.to_units()?);
    }
    if let Some(rules) = &file.rules {
        doc.set_rules(rules.to_rules()?);
    }
    check_entity_layers(&doc)?;
    drafting::insert_all(&mut doc, file.fills, file.annotations)?;
    // (Before what follows them: a style that isn't there is let go of.)
    for r in file.named_styles {
        let (id, style) = drafting::parse_named_style(r)?;
        if doc.named_style(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_named_style(id, style);
    }
    let only_in = read_shown_and_styles(&mut doc, file.shown, file.styles)?;
    if let Some(p) = file.patterns {
        doc.set_custom_patterns(p);
    }
    if let Some(l) = file.logo {
        doc.set_logo(l);
    }
    if let Some(f) = file.fonts {
        doc.set_fonts(fonts::parse_fonts(f)?);
    }
    read_texts_and_underlays(&mut doc, file.texts, file.underlays)?;
    read_groups_and_paths(&mut doc, file.groups, file.stack, file.paths)?;
    insert_figures(&mut doc, file.figures)?;
    said.extend(walls::insert_walls(&mut doc, file.walls)?);
    doc.set_wall_height(file.wall_height.map(arrays::read_amount))
        .map_err(|_| LoadError::NonFinite("wall_height".into()))?;
    said.extend(offsets::insert_all(&mut doc, file.offsets)?);
    said.extend(arrays::insert_all(&mut doc, file.arrays)?);
    walls::insert_property_dims(&mut doc, file.property_dims)?;
    said.extend(openings::insert_all(&mut doc, file.openings)?);
    // (After all else that makes curves: none is made by two.)
    let sweeps_read = (!file.sweeps.is_empty()).then(|| file.sweeps.clone());
    said.extend(sweeps::insert_all(&mut doc, file.sweeps)?);
    links::insert_all(&mut doc, file.linked_views, file.links)?;
    // (Before the views, which are checked against them.)
    for r in file.view_templates {
        let (id, template) = sheets::parse_view_template(r)?;
        if doc.view_template(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_view_template(id, template);
    }
    for r in file.rooms {
        let (id, room) = rooms::parse_room(r)?;
        if doc.room(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_room(id, room);
    }
    let keynotes = keynotes::insert_all(&mut doc, file.keynotes, &mut said)?;
    let legend_words = legends::read_words(&mut doc, file.legend_words);
    let mut views = read_views(&mut doc, &mut said, file.views, only_in)?;
    models::insert_all(&mut doc, file.models)?;
    // (Before the sheets, whose rows are checked against it.)
    for r in file.issues {
        let (id, issue) = sheets::parse_issue(r)?;
        if doc.issue(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_issue(id, issue);
    }
    for r in file.sheet_masters {
        let (id, master) = sheets::parse_sheet_master(r)?;
        if doc.sheet_master(id).is_some() {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        doc.insert_sheet_master(id, master);
    }
    let mut sheets = read_sheets(&mut doc, &mut said, file.sheets)?;
    let marks = unpoint_marks(&mut doc, &mut views, &mut sheets)?;
    if let Some(d) = file.drafting {
        // As saved: the views' switches and the labels are read as they were (#426).
        doc.restore_draft_style(drafting::parse_draft(d)?);
    }
    // Label offsets, now the drawing scale, views and sheets are known.
    for (id, label, paper) in aside.labels {
        doc.set_placement(id, paper_placement(&doc, id, label, paper))
            .map_err(LoadError::Document)?;
    }
    match file.project {
        Some(p) => doc.set_project(sheets::parse_project(p)?),
        None => lift_project(&mut doc),
    }
    if !file.sheet_fields.is_empty() {
        let mut project = doc.project().clone();
        let field = |f: sheets::CustomFieldRecord| drift_core::CustomField {
            name: f.name,
            value: f.value,
        };
        project.custom = file.sheet_fields.into_iter().map(field).collect();
        doc.set_project(project);
    }
    if let Some(current) = &file.current_layer {
        doc.set_current_layer(parse_layer_id(current)?)
            .map_err(LoadError::Document)?;
    }
    read_variables(&mut doc, file.variables)?;
    // (A condition on a curve or by a variable that is gone is passed over: rule 3.)
    for s in file.shown_when {
        let (id, when) = (parse_id(&s.id)?, s.when.parse()?);
        if doc.variable(when.variable).is_some() {
            doc.set_shown_when(id, Some(when));
        }
    }
    let unknown: Vec<(drift_core::FillId, drift_core::Fill)> = doc
        .fills()
        .filter(|(_, f)| f.shown.is_some_and(|s| doc.variable(s.variable).is_none()))
        .map(|(id, f)| (id, f.clone()))
        .collect();
    for (id, fill) in unknown {
        doc.set_fill(
            id,
            drift_core::Fill {
                shown: None,
                ..fill
            },
        );
    }
    // Expressions, now the variables they name are there. `exprs` still lists the
    // constraints the drawing left out (`finish_constraints` doesn't prune it): asking the
    // drawing for the constraint is what passes over those.
    for (id, e) in aside.exprs {
        let is_dimension = doc.constraint(id).is_some_and(Constraint::is_dimension);
        if is_dimension && !doc.is_driven(id) {
            doc.set_expression(id, Some(e));
        }
    }
    read_measurements(&mut doc, &mut said, file.measurements)?;
    read_options(&mut doc, &mut said, file.options, &sections)?;
    // (No line drawn from here on is given one's id.)
    let ids: Vec<String> = arms.values().map(EntityId::to_string).collect();
    doc.reserve_ids(ids.iter().map(String::as_str));
    file.meta.arms = ArmIds(std::sync::Arc::new(arms));
    let as_read = AsRead {
        sheets,
        layers,
        views,
        marks,
        keynotes,
        legend_words,
        sweeps: sweeps_read,
    };
    Ok((doc, file.meta, said, as_read))
}

/// The file's entities, each checked on its own (its ids, its look, a position or radius
/// that is a number); what they refer to is checked when the drawing is made of them.
fn read_entities(records: Vec<EntityRecord>) -> Result<Vec<(EntityId, Entity)>, LoadError> {
    let mut entities = Vec::with_capacity(records.len());
    let mut seen = std::collections::HashSet::new();
    for rec in records {
        // What differs by type is the geometry; a fault in it is reported before one in the
        // look or the id, which every type has and are checked after, in that order.
        let (id_text, kind, style, look) = match rec {
            EntityRecord::Point {
                id,
                at,
                style,
                layer,
                color,
                weight,
                linetype,
            } => (
                id,
                EntityKind::Point(at.into()),
                style,
                Look {
                    layer,
                    color,
                    weight,
                    linetype,
                },
            ),
            EntityRecord::Line {
                id,
                a,
                b,
                style,
                layer,
                color,
                weight,
                linetype,
                // (Arms are taken out before this.)
                arm: _,
            } => {
                let kind = EntityKind::Line {
                    a: parse_id(&a)?,
                    b: parse_id(&b)?,
                };
                (
                    id,
                    kind,
                    style,
                    Look {
                        layer,
                        color,
                        weight,
                        linetype,
                    },
                )
            }
            EntityRecord::Circle {
                id,
                center,
                radius,
                style,
                layer,
                color,
                weight,
                linetype,
            } => {
                let kind = EntityKind::Circle {
                    center: parse_id(&center)?,
                    radius,
                };
                (
                    id,
                    kind,
                    style,
                    Look {
                        layer,
                        color,
                        weight,
                        linetype,
                    },
                )
            }
            EntityRecord::Bezier {
                id,
                a,
                c1,
                c2,
                b,
                style,
                layer,
                color,
                weight,
                linetype,
            } => {
                let kind = EntityKind::Bezier {
                    a: parse_id(&a)?,
                    c1: parse_id(&c1)?,
                    c2: parse_id(&c2)?,
                    b: parse_id(&b)?,
                };
                (
                    id,
                    kind,
                    style,
                    Look {
                        layer,
                        color,
                        weight,
                        linetype,
                    },
                )
            }
            EntityRecord::Ellipse {
                id,
                center,
                major,
                minor,
                start,
                end,
                style,
                layer,
                color,
                weight,
                linetype,
            } => {
                let (center, major, minor) =
                    (parse_id(&center)?, parse_id(&major)?, parse_id(&minor)?);
                let kind = match (start, end) {
                    (Some(s), Some(e)) => EntityKind::EllipseArc {
                        center,
                        major,
                        minor,
                        start: parse_id(&s)?,
                        end: parse_id(&e)?,
                    },
                    (None, None) => EntityKind::Ellipse {
                        center,
                        major,
                        minor,
                    },
                    _ => {
                        return Err(LoadError::MissingField { id, field: "end" });
                    }
                };
                (
                    id,
                    kind,
                    style,
                    Look {
                        layer,
                        color,
                        weight,
                        linetype,
                    },
                )
            }
            EntityRecord::Arc {
                id,
                center,
                start,
                end,
                style,
                layer,
                color,
                weight,
                linetype,
            } => {
                let kind = EntityKind::Arc {
                    center: parse_id(&center)?,
                    start: parse_id(&start)?,
                    end: parse_id(&end)?,
                };
                (
                    id,
                    kind,
                    style,
                    Look {
                        layer,
                        color,
                        weight,
                        linetype,
                    },
                )
            }
        };
        let mut entity = Entity {
            style: style.into(),
            ..Entity::new(kind)
        };
        look.apply(&id_text, &mut entity)?;
        let id = parse_id(&id_text)?;
        if !seen.insert(id) {
            return Err(LoadError::DuplicateId(id_text));
        }
        let finite = match entity.kind {
            EntityKind::Point(p) => p.is_finite(),
            EntityKind::Circle { radius, .. } => radius.is_finite() && radius > 0.0,
            _ => true,
        };
        if !finite {
            return Err(LoadError::NonFinite(id_text));
        }
        entities.push((id, entity));
    }
    Ok(entities)
}

/// What the constraint records hold beside the constraints themselves, set aside under the
/// constraint's id as the records are read and applied once what each needs is in the
/// drawing. The lists are parallel: a constraint the drawing leaves out has to be left out
/// of them too, which [`finish_constraints`] does for all but `exprs`.
#[derive(Default)]
struct Aside {
    /// Label offsets in world and in paper mm, placed once the drawing scale, the views and
    /// the sheets are known.
    labels: Vec<(ConstraintId, Option<DVec2>, Option<DVec2>)>,
    driven: Vec<ConstraintId>,
    /// Expressions, set once the variables are there. Never pruned: see where it is used.
    exprs: Vec<(ConstraintId, String)>,
    notes: Vec<(ConstraintId, drift_core::DimNote)>,
    exts: Vec<(ConstraintId, [Option<f64>; 2])>,
    spots: Vec<(ConstraintId, drift_core::LabelSpot)>,
}

/// The file's constraints, each checked on its own, and what their records hold beside them.
fn read_constraints(
    records: Vec<ConstraintRecord>,
) -> Result<(Vec<(ConstraintId, Constraint)>, Aside), LoadError> {
    let mut constraints = Vec::with_capacity(records.len());
    let mut seen = std::collections::HashSet::new();
    let mut aside = Aside::default();
    for mut rec in records {
        let expr = rec.expr.take();
        let ext = rec.ext.take();
        let label_at = rec.label_at.take().map(DVec2::from);
        let label_leader = rec.label_leader.take();
        let paper_label = rec.paper_label.take().map(DVec2::from);
        if paper_label.is_some_and(|l| !l.is_finite()) {
            return Err(LoadError::NonFinite(rec.id.clone()));
        }
        let note = drafting::dim_note(
            rec.prefix.take(),
            rec.suffix.take(),
            rec.tol.take(),
            rec.above.take(),
            rec.below.take(),
            rec.text.take(),
        );
        let (id, c, label, is_driven) = parse_constraint(rec)?;
        if let Some(e) = expr {
            aside.exprs.push((id, e));
        }
        if let Some(n) = note {
            aside.notes.push((id, n));
        }
        if is_driven {
            aside.driven.push(id);
        }
        if let Some(ext) = ext {
            if ext.iter().flatten().any(|s| !s.is_finite()) {
                return Err(LoadError::NonFinite(id.to_string()));
            }
            aside.exts.push((id, ext));
        }
        // A spot that isn't a number is read as none: the label goes back on its line.
        if let Some(at) = label_at.filter(|a| a.is_finite()) {
            aside.spots.push((
                id,
                drift_core::LabelSpot {
                    at,
                    leader: label_leader.unwrap_or(true),
                },
            ));
        }
        if !seen.insert(id) {
            return Err(LoadError::DuplicateId(id.to_string()));
        }
        constraints.push((id, c));
        if label.is_some() || paper_label.is_some() {
            aside.labels.push((id, label, paper_label));
        }
    }
    Ok((constraints, aside))
}

/// The ids dimensions name a block copy's geometry by, each as the file wrote it, as an id,
/// and with what it stands for.
fn read_block_points(
    records: Vec<blocks::BlockPointRecord>,
) -> Result<Vec<(String, EntityId, drift_core::BlockRef)>, LoadError> {
    records
        .into_iter()
        .map(|r| {
            let (id, of) = blocks::parse_block_point(&r)?;
            Ok((r.id, id, of))
        })
        .collect()
}

/// The file's layers, in draw order.
fn read_layers(doc: &mut Document, layers: Vec<LayerRecord>) -> Result<(), LoadError> {
    // A file that doesn't list its first layer (`l0`) has it as layer "0": every build
    // before #423 gave a drawing one, and left it out of a file that had no other layer.
    // (A new drawing's first layer is "Layer 1", and is listed.)
    doc.set_layer(LayerId::DEFAULT, Layer::new(Layer::CAD_ZERO));
    for (rank, l) in layers.into_iter().enumerate() {
        let id = parse_layer_id(&l.id)?;
        let line_type = LineType::from_name(&l.linetype).ok_or(LoadError::MissingField {
            id: l.id.clone(),
            field: "linetype",
        })?;
        let color = match &l.color {
            Some(c) => Some(Rgb::parse(c).ok_or(LoadError::MissingField {
                id: l.id.clone(),
                field: "color",
            })?),
            None => None,
        };
        let fill_color = match &l.fill {
            Some(c) => Some(Rgb::parse(c).ok_or(LoadError::MissingField {
                id: l.id.clone(),
                field: "fill",
            })?),
            None => None,
        };
        doc.set_layer(
            id,
            Layer {
                name: l.name,
                color,
                fill_color,
                weight: LineWeight::nearest_cad(l.weight),
                line_type,
                visible: l.visible,
                locked: l.locked,
                printable: l.print,
                snappable: l.snap,
                // The file lists layers in draw order, bottom first.
                order: i32::try_from(rank).unwrap_or(i32::MAX),
            },
        );
    }
    Ok(())
}

/// The file's blocks, their copies, and the ids that stand for the copies' geometry.
fn read_blocks(
    doc: &mut Document,
    said: &mut Vec<String>,
    records: Vec<blocks::BlockRecord>,
    copies: Vec<blocks::InstanceRecord>,
    block_points: Vec<(String, EntityId, drift_core::BlockRef)>,
) -> Result<(), LoadError> {
    for b in records {
        let id_text = b.id.clone();
        let (id, block, notes) = blocks::parse_block(b)?;
        said.extend(notes);
        if doc.block(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        doc.insert_block(id, block);
    }
    for i in copies {
        let id_text = i.id.clone();
        let (id, mut instance) = blocks::parse_instance(i)?;
        if doc.instance(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        // A set its block doesn't have: the block as drawn (and not whichever set is given
        // that number later).
        if !doc
            .block(instance.block)
            .is_some_and(|b| b.sets.contains_key(&instance.set))
        {
            instance.set = drift_core::blocks::AS_DRAWN;
        }
        doc.insert_instance(id, instance)
            .map_err(LoadError::Document)?;
    }
    for (id_text, id, of) in block_points {
        if !doc.insert_block_ref(id, of) {
            return Err(LoadError::DuplicateId(id_text));
        }
    }
    Ok(())
}

/// Put in the constraints on block copies, now the copies are there; say which constraints
/// the drawing left out (`dropped`, and those of `on_copies` that measure nothing); and
/// apply what was set aside for the rest and needs nothing more: driven dimensions,
/// extension line starts and notes. (`aside.labels` is pruned here and placed later.)
fn finish_constraints(
    doc: &mut Document,
    said: &mut Vec<String>,
    aside: &mut Aside,
    on_copies: Vec<(ConstraintId, Constraint)>,
    mut dropped: Vec<drift_core::document::Dropped>,
) -> Result<(), LoadError> {
    for (id, c) in on_copies {
        // (Never a reason to refuse the file: what isn't there isn't measured.)
        if doc.insert_constraint(id, c).is_err() {
            dropped.push((id, "what it measures on a block copy isn't there"));
        }
    }
    said.splice(
        0..0,
        dropped.iter().map(|(id, why)| format!("{id} ({why})")),
    );
    let gone = |id: &ConstraintId| dropped.iter().any(|(d, _)| d == id);
    aside.labels.retain(|(id, ..)| !gone(id));
    aside.driven.retain(|id| !gone(id));
    aside.exts.retain(|(id, _)| !gone(id));
    aside.spots.retain(|(id, _)| !gone(id));
    aside.notes.retain(|(id, _)| !gone(id));
    // `aside.exprs` is deliberately not pruned: an expression is only set on a dimension
    // the drawing holds, which is checked where the expressions are set (after the
    // variables), and that check is what passes over a constraint left out here.
    for id in aside.driven.drain(..) {
        doc.set_driven(id, true).map_err(LoadError::Document)?;
    }
    for (id, ext) in aside.exts.drain(..) {
        for (end, start) in ext.into_iter().enumerate() {
            doc.set_extension_start(id, end, start)
                .map_err(LoadError::Document)?;
        }
    }
    for (id, spot) in aside.spots.drain(..) {
        doc.set_label_spot(id, Some(spot))
            .map_err(LoadError::Document)?;
    }
    for (id, n) in aside.notes.drain(..) {
        doc.set_dim_note(id, Some(n));
    }
    Ok(())
}

/// Every entity is on a layer the file has.
fn check_entity_layers(doc: &Document) -> Result<(), LoadError> {
    for (_, e) in doc.iter() {
        if doc.layer(e.layer).is_none() {
            return Err(LoadError::Document(DocumentError::MissingLayer(e.layer)));
        }
    }
    Ok(())
}

/// Where dimensions and annotations show, and their own settings over the drafting style.
/// Handed back: those drawn in some views only, which wait for the views.
fn read_shown_and_styles(
    doc: &mut Document,
    shown: Vec<drafting::ShownRecord>,
    styles: Vec<drafting::StyleRecord>,
) -> Result<Vec<(drift_core::AnnotationRef, Vec<drift_core::ViewId>)>, LoadError> {
    let mut only_in = Vec::new();
    for r in shown {
        let (of, shown, views) = drafting::parse_shown(r)?;
        doc.set_shown(of, shown);
        if !views.is_empty() {
            only_in.push((of, views));
        }
    }
    for r in styles {
        let (of, style) = drafting::parse_override(r)?;
        doc.set_style_override(of, style);
    }
    Ok(only_in)
}

/// Texts, each on a layer the file has, and underlays.
fn read_texts_and_underlays(
    doc: &mut Document,
    text_records: Vec<texts::TextRecord>,
    underlay_records: Vec<underlays::UnderlayRecord>,
) -> Result<(), LoadError> {
    for t in text_records {
        let id_text = t.id.clone();
        let (id, text) = texts::parse_text(t)?;
        if doc.text(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        if doc.layer(text.layer).is_none() {
            return Err(LoadError::Document(DocumentError::MissingLayer(text.layer)));
        }
        doc.insert_text(id, text);
    }
    for u in underlay_records {
        let id_text = u.id.clone();
        let (id, underlay) = underlays::parse_underlay(u)?;
        if doc.underlay(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        doc.insert_underlay(id, underlay);
    }
    Ok(())
}

/// Groups, where curves stack on their layers, and curves drawn as one shape.
fn read_groups_and_paths(
    doc: &mut Document,
    groups: Vec<GroupRecord>,
    stack: Vec<StackRecord>,
    paths: Vec<PathRecord>,
) -> Result<(), LoadError> {
    for g in groups {
        let id = drift_core::GroupId(parse_prefixed(&g.id, 'g')?);
        if doc.group(id).is_some() {
            return Err(LoadError::DuplicateId(g.id));
        }
        let members = g
            .members
            .iter()
            .map(|m| parse_id(m))
            .collect::<Result<_, _>>()?;
        doc.insert_group(
            id,
            drift_core::Group {
                name: g.name,
                members,
            },
        )
        .map_err(LoadError::Document)?;
    }
    for s in stack {
        doc.set_order(parse_id(&s.id)?, Some(s.order))
            .map_err(LoadError::Document)?;
    }
    for p in paths {
        let id = drift_core::PathId(parse_prefixed(&p.id, 'p')?);
        if doc.path(id).is_some() {
            return Err(LoadError::DuplicateId(p.id));
        }
        let curves = p
            .curves
            .iter()
            .map(|c| parse_id(c))
            .collect::<Result<_, _>>()?;
        doc.insert_path(
            id,
            drift_core::Path {
                curves,
                closed: p.closed,
            },
        )
        .map_err(LoadError::Document)?;
    }
    Ok(())
}

/// The model's views, and what is drawn in some of them only (`only_in`, from
/// [`read_shown_and_styles`]). Handed back: those that were repaired, as the file had them.
fn read_views(
    doc: &mut Document,
    said: &mut Vec<String>,
    records: Vec<sheets::ViewRecord>,
    only_in: Vec<(drift_core::AnnotationRef, Vec<drift_core::ViewId>)>,
) -> Result<Vec<(drift_core::ViewId, drift_core::View)>, LoadError> {
    let mut as_read = Vec::new();
    for r in records {
        let id_text = r.id.clone();
        let unknown = sheets::unknown_things(&r);
        let (id, mut view) = sheets::parse_view(r)?;
        if unknown > 0 {
            said.push(format!(
                "View {}: {unknown} thing{} it hides or restyles that this version of Drift \
                 doesn't know {} let go of",
                view.title(),
                if unknown == 1 { "" } else { "s" },
                if unknown == 1 { "was" } else { "were" },
            ));
        }
        if doc.view(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        let before = view.clone();
        // A layer that's gone hides nothing.
        view.hidden_layers.retain(|l| doc.layer(*l).is_some());
        view.layer_looks.retain(|l, _| doc.layer(*l).is_some());
        view.hidden_things.retain(|t| doc.thing_exists(*t));
        view.thing_looks.retain(|t, _| doc.thing_exists(*t));
        // A view has what its template sets: one that doesn't was changed by a build that
        // doesn't know templates, and is as it was left there, following none.
        if let Some(t) = view.template.map(|t| doc.view_template(t).cloned()) {
            if let Some(t) = t.as_ref().filter(|t| !t.fits(&view)) {
                said.push(format!(
                    "View {}: its settings no longer matched view template {} and are its own now",
                    view.title(),
                    t.name,
                ));
            }
            if !t.is_some_and(|t| t.fits(&view)) {
                view.template = None;
            }
        }
        if view != before {
            as_read.push((id, before));
        }
        doc.insert_view(id, view);
    }
    // A detail of a view that's gone stays, with no callout.
    keep_views(&mut as_read, doc, &|v| {
        let parent = v.detail.as_ref().and_then(|d| d.parent);
        parent.is_some_and(|p| doc.view(p).is_none())
    });
    let orphans: Vec<_> = doc
        .views()
        .filter(|(_, v)| {
            let parent = v.detail.as_ref().and_then(|d| d.parent);
            parent.is_some_and(|p| doc.view(p).is_none())
        })
        .map(|(id, v)| (id, v.clone()))
        .collect();
    for (id, mut view) in orphans {
        if let Some(d) = &mut view.detail {
            d.parent = None;
        }
        doc.set_view(id, view);
    }
    // Drawn in some views only: those that are there. With none left, it stays off sheets.
    for (of, views) in only_in {
        let views: std::collections::BTreeSet<_> = views
            .into_iter()
            .filter(|v| doc.view(*v).is_some())
            .collect();
        if views.is_empty() {
            let mut shown = doc.shown(of);
            shown.sheets = false;
            doc.set_shown(of, shown);
        }
        doc.set_only_in(of, views);
    }
    Ok(as_read)
}

/// Keep, as the file had them, the views `which` says, but for those kept already.
fn keep_views(
    as_read: &mut Vec<(drift_core::ViewId, drift_core::View)>,
    doc: &Document,
    which: &dyn Fn(&drift_core::View) -> bool,
) {
    for (id, v) in doc.views().filter(|(_, v)| which(v)) {
        if as_read.iter().all(|(kept, _)| *kept != id) {
            as_read.push((id, v.clone()));
        }
    }
}

/// The file's sheets, and the model views made of the views a sheet held itself before v27.
/// Handed back: the sheets whose own annotations were repaired, as the file had them.
fn read_sheets(
    doc: &mut Document,
    said: &mut Vec<String>,
    records: Vec<sheets::SheetRecord>,
) -> Result<Vec<(drift_core::SheetId, drift_core::Sheet)>, LoadError> {
    let mut old_views = Vec::new();
    let mut sheet_annotation_ids = std::collections::BTreeSet::new();
    let mut sheets_as_read = Vec::new();
    let sets = sheets::sets_of(&records);
    // The sheets that let go of each title block master.
    let mut unlinked: BTreeMap<drift_core::SheetMasterId, Vec<String>> = BTreeMap::new();
    for (r, set) in records.into_iter().zip(sets) {
        let id_text = r.id.clone();
        let moved = sheets::moved_leaders(&r);
        let (id, sheet, old) = sheets::parse_sheet(r)?;
        if doc.sheet(id).is_some() {
            return Err(LoadError::DuplicateId(id_text));
        }
        if let Some(p) = sheet.viewports.iter().find(|p| doc.view(p.view).is_none()) {
            return Err(LoadError::UnknownView(p.view.to_string()));
        }
        // Its own annotations (v45), checked against the drawing as the document itself
        // keeps them: one tied to a viewport the sheet doesn't have, to geometry that isn't
        // there, or to geometry of a kind it can't measure (a radius of a line) goes, a note
        // keeping its text and losing that leader, and the file says so. Never a reason to
        // refuse the file: a drawing that held one must still open.
        let mut sheet = sheet;
        let before = sheet.clone();
        // (A reorder in a build that doesn't know them leaves these on other sheets.)
        (sheet.set_group, sheet.custom, sheet.master) = (set.group, set.custom, set.master);
        // One whose title block isn't its master's was given another by a build that doesn't know
        // masters: that is its own now. (Before it is settled, which gives it the master's.)
        if let Some(id) = sheet.master {
            match doc.sheet_master(id) {
                // (The same, and shared by them all.)
                Some(m) if m.fits(&sheet) => m.give(&mut sheet),
                Some(_) => {
                    let label = match sheet.fields.number.trim() {
                        "" => sheet.name.clone(),
                        n => n.to_owned(),
                    };
                    unlinked.entry(id).or_default().push(label);
                    sheet.master = None;
                }
                None => sheet.master = None,
            }
        }
        // A row from the drawing's list whose text isn't its entry's was changed by a build
        // that doesn't know the list: it is the sheet's own now, as it reads.
        for r in &mut sheet.revisions {
            let entry = r.issue.and_then(|i| doc.issue(i));
            if !entry.is_some_and(|e| e.reads_as(r)) {
                r.issue = None;
            }
        }
        // (What its leaders point at, first: a tag of what is gone goes, and is said.)
        let gone = doc.settle_read_hosts(&mut sheet, &moved);
        let hosted = sheet.clone();
        let repaired = doc.settle_sheet(&mut sheet)
            || sheet.revisions != before.revisions
            || hosted.annotations != before.annotations
            || sheet.master != before.master
            || (&sheet.set_group, &sheet.custom) != (&before.set_group, &before.custom);
        if repaired {
            let changed = hosted
                .annotations
                .iter()
                .filter(|(a, was)| match (sheet.annotations.get(a), was) {
                    // (What a legend was to do with rows it can't have isn't missed.)
                    (
                        Some(drift_core::SheetAnnotation::Table(now)),
                        drift_core::SheetAnnotation::Table(was),
                    ) => {
                        let (legend, shows) = (now.legend.clone(), now.shows);
                        let was = was.clone();
                        *now != drift_core::PaperTable {
                            legend,
                            shows,
                            ..was
                        }
                    }
                    (now, was) => now != Some(*was),
                })
                .count()
                + gone;
            if changed > 0 {
                said.push(format!(
                    "Sheet {}: {changed} annotation{} tied to a view, geometry, a block or a \
                     revision that is no longer there, or no longer fits, {} dropped or let go of \
                     it",
                    sheet.name,
                    if changed == 1 { "" } else { "s" },
                    if changed == 1 { "was" } else { "were" },
                ));
            }
            let links = |s: &drift_core::Sheet| {
                let linked = s.revisions.iter().filter(|r| r.issue.is_some());
                linked.count()
            };
            let own = links(&before).saturating_sub(links(&sheet));
            sheets_as_read.push((id, before));
            if own > 0 {
                said.push(format!(
                    "Sheet {}: {own} revision{} no longer matched the drawing's list and {} the \
                     sheet's own now",
                    sheet.name,
                    if own == 1 { "" } else { "s" },
                    if own == 1 { "is" } else { "are" },
                ));
            }
        }
        for aid in sheet.annotations.keys() {
            if !sheet_annotation_ids.insert(*aid) {
                return Err(LoadError::DuplicateId(aid.to_string()));
            }
        }
        doc.insert_sheet(id, sheet);
        old_views.push((id, old));
    }
    for (id, sheets) in unlinked {
        let master = doc.sheet_master(id).map_or("", |m| m.name.as_str());
        said.push(match sheets.as_slice() {
            [one] => format!(
                "Sheet {one}: its title block no longer matched master {master} and is its own now"
            ),
            all => format!(
                "{} sheets' title blocks no longer matched master {master} and are their own now",
                all.len()
            ),
        });
    }
    // Before v27 a sheet held its views itself: each becomes a model view of its own (never
    // merged, so every sheet prints as it did), named after its title or its sheet.
    for (id, old) in old_views {
        let Some(mut sheet) = doc.sheet(id).filter(|_| !old.is_empty()).cloned() else {
            continue;
        };
        let several = old.len() > 1;
        for (i, v) in old.iter().enumerate() {
            let name = match v.name.trim() {
                "" if several => format!("{} view {}", sheet.name, i + 1),
                "" => sheet.name.clone(),
                n => n.to_owned(),
            };
            let (view, mut port) = v.upgrade(&sheet, name);
            port.view = doc.add_view(view);
            sheet.viewports.push(port);
        }
        doc.insert_sheet(id, sheet);
    }
    Ok(sheets_as_read)
}

/// A mark pointing at a view that isn't there points at nothing, and what names a placement
/// that isn't there, or shows another view, names none: it reads the first, as a build that
/// doesn't know placements drew it. `views` and `sheets` are those repaired so far as the file
/// had them, and get these; handed back are the marks.
fn unpoint_marks(
    doc: &mut Document,
    views: &mut Vec<(drift_core::ViewId, drift_core::View)>,
    sheets: &mut Vec<(drift_core::SheetId, drift_core::Sheet)>,
) -> Result<Vec<(drift_core::AnnotationId, drift_core::Annotation)>, LoadError> {
    let loose = doc.loose_ports();
    let named = |id| loose.marks.iter().any(|(m, _)| *m == id);
    let as_read: Vec<_> = doc
        .annotations()
        .filter(|(id, a)| named(*id) || a.views().any(|v| doc.view(v).is_none()))
        .map(|(id, a)| (id, a.clone()))
        .collect();
    for (id, _) in &loose.views {
        let was = doc.view(*id).filter(|_| views.iter().all(|(v, _)| v != id));
        views.extend(was.map(|v| (*id, v.clone())));
    }
    for (id, _) in &loose.sheets {
        let was = doc
            .sheet(*id)
            .filter(|_| sheets.iter().all(|(s, _)| s != id));
        sheets.extend(was.map(|s| (*id, s.clone())));
    }
    for (id, a) in &as_read {
        let mut a = a.clone();
        a.unlink(&|v| doc.view(v).is_none());
        doc.set_annotation(*id, a).map_err(LoadError::Document)?;
    }
    doc.settle_ports();
    Ok(as_read)
}

/// The file's variables.
fn read_variables(doc: &mut Document, variables: Vec<VariableRecord>) -> Result<(), LoadError> {
    for v in variables {
        let id = VariableId(parse_prefixed(&v.id, 'v')?);
        let kind = KINDS
            .iter()
            .find(|(_, n)| *n == v.kind)
            .map(|(k, _)| *k)
            .ok_or_else(|| LoadError::MissingField {
                id: v.id.clone(),
                field: "kind",
            })?;
        if doc.variable(id).is_some() {
            return Err(LoadError::DuplicateId(v.id));
        }
        doc.insert_variable(
            id,
            Variable {
                name: v.name,
                expr: v.expr,
                kind,
            },
        )
        .map_err(LoadError::Document)?;
    }
    Ok(())
}

/// Pinned, measured-only dimensions.
fn read_measurements(
    doc: &mut Document,
    said: &mut Vec<String>,
    measurements: Vec<ConstraintRecord>,
) -> Result<(), LoadError> {
    for mut rec in measurements {
        let id_text = std::mem::replace(&mut rec.id, "c1".to_owned());
        let id = MeasurementId(parse_prefixed(&id_text, 'm')?);
        // Parse as a dimension with a placeholder value (measurements store none).
        if ["angle", point_angles::KIND].contains(&rec.kind.as_str()) {
            rec.degrees = Some(1.0);
        } else {
            rec.value = Some(1.0);
        }
        let (_, c, ..) = parse_constraint(rec)?;
        match doc.insert_measurement(id, c) {
            Ok(_) | Err(DocumentError::Degenerate(_)) => {}
            Err(why) if doc.on_block_copy(&c) => said.push(format!("{id} ({why})")),
            Err(e) => return Err(LoadError::Document(e)),
        }
    }
    Ok(())
}

/// Design options: sets of variable expressions, or whole sketches (each a file of its own,
/// with the `sections` it has the same as the drawing put back in).
fn read_options(
    doc: &mut Document,
    said: &mut Vec<String>,
    options: Vec<OptionRecord>,
    sections: &BTreeMap<&str, serde_json::Value>,
) -> Result<(), LoadError> {
    for v in options {
        let id = VariantId(parse_prefixed(&v.id, 'k')?);
        let mut values = BTreeMap::new();
        for (var, e) in v.values {
            let var_id = VariableId(parse_prefixed(&var, 'v')?);
            if doc.variable(var_id).is_none() {
                return Err(LoadError::Document(DocumentError::MissingVariable(var_id)));
            }
            values.insert(var_id, e);
        }
        let mut option = Variant::values(v.name, values);
        if let Some(mut sketch) = v.sketch {
            if let Some(map) = sketch.as_object_mut() {
                for key in &v.same {
                    if let Some(section) = sections.get(key.as_str()) {
                        map.insert(key.clone(), section.clone());
                    }
                }
            }
            let (sketch, _, notes) = load_value(sketch)?;
            said.extend(
                notes
                    .into_iter()
                    .map(|n| format!("{n}, in option {}", option.name)),
            );
            option.sketch = Some(sketch.sketch_copy().into());
        }
        doc.set_variant(id, option);
    }
    Ok(())
}

/// A file without a project (from before v30): a title or company every sheet shares
/// becomes the project's, and the sheets' own are cleared, so they print as before and a new
/// sheet gets them too.
fn lift_project(doc: &mut Document) {
    let sheets: Vec<(drift_core::SheetId, drift_core::Sheet)> =
        doc.sheets().map(|(id, s)| (id, s.clone())).collect();
    let shared = |get: fn(&drift_core::Sheet) -> &String| -> Option<String> {
        let first = get(&sheets.first()?.1).trim().to_owned();
        (!first.is_empty() && sheets.iter().all(|(_, s)| get(s).trim() == first)).then_some(first)
    };
    let title = shared(|s| &s.fields.title);
    let company = shared(|s| &s.fields.company);
    if title.is_none() && company.is_none() {
        return;
    }
    let mut project = doc.project().clone();
    for (id, mut sheet) in sheets {
        if let Some(t) = &title {
            project.name.clone_from(t);
            sheet.fields.title.clear();
        }
        if let Some(c) = &company {
            project.company.clone_from(c);
            sheet.fields.company.clear();
        }
        doc.set_sheet(id, sheet);
    }
    doc.set_project(project);
}

/// A dimension's label offset in paper mm, from what its record holds: `paper` when `label`
/// (world mm) agrees with it at the drawing scale, or there is no `label`; otherwise `label`,
/// written by a build from before offsets were kept on paper (or moved by one since), read
/// at the scale its sheets print it at so they look as they did.
fn paper_placement(
    doc: &Document,
    id: ConstraintId,
    label: Option<DVec2>,
    paper: Option<DVec2>,
) -> DVec2 {
    let n = doc.draft_style().scale;
    match (label, paper) {
        (None, Some(p)) => p,
        (Some(l), Some(p)) if (l - p * n).abs().max_element() <= 1e-6 => p,
        (Some(l), _) => l / doc.printed_scale(id),
        (None, None) => DVec2::ZERO,
    }
}

/// The rule every build from 42 on reads by: a build of format `build` refuses a file whose
/// `reader` is above it (and reads any other, passing over what it doesn't know).
fn refuses(reader: u32, build: u32) -> bool {
    reader > build
}

/// Upgrade a parsed file of any supported version to the current [`FORMAT_VERSION`].
pub fn migrate(value: serde_json::Value) -> Result<serde_json::Value, LoadError> {
    if value.get("format").and_then(|f| f.as_str()) != Some(FORMAT_TAG) {
        return Err(LoadError::NotADriftFile);
    }
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or(LoadError::NotADriftFile)?;
    let version = u32::try_from(version).map_err(|_| LoadError::UnsupportedVersion(u32::MAX))?;
    // The oldest version that reads the file (v42); before, the version itself.
    let reader = match value.get("reader") {
        None => version,
        Some(r) => r
            .as_u64()
            .and_then(|r| u32::try_from(r).ok())
            .filter(|r| *r > 0)
            .ok_or(LoadError::NotADriftFile)?,
    };
    if version == 0 || refuses(reader, FORMAT_VERSION) {
        return Err(LoadError::UnsupportedVersion(version.max(reader)));
    }
    let mut value = value;
    if version < 2 {
        // v1 → v2: constraints were introduced; a v1 file simply has none.
        value["constraints"] = serde_json::Value::Array(Vec::new());
    }
    if version < 41
        && let Some(variants) = value.as_object_mut().and_then(|m| m.remove("variants"))
    {
        // v40 → v41: variants (values only) are options.
        value["options"] = variants;
    }
    // v38 → v39: a drawing's rules were the app's preferences; the file is read with the
    // defaults, and `Metadata::older_rules` tells the app to apply its own.
    // v2 → v26 only added optional fields, sections and constraint types: nothing to convert
    // here (a sheet's own views, from before v27, are made model views as the file is read).
    // v42 → v43 added the `fix_x` and `fix_y` relation types: nothing to convert (nor
    // v45 → v46, which added `radial_gap`; nor v51 → v52, yes/no values and linework among a
    // sheet's annotations: a block from before has no such values and hides nothing, and no
    // older file has a `"type": "line"`; nor v52 → v53, more heads, frames and leader
    // settings, fills, symbols, tables and revision clouds among a sheet's annotations, and
    // the drawing's revisions: an older file has none, and is drawn as it was).
    value["version"] = FORMAT_VERSION.into();
    Ok(value)
}

#[cfg(test)]
mod tests {
    use drift_core::{DVec2, demo};

    use super::*;

    #[test]
    fn a_point_held_on_its_own_curve_is_left_out_on_opening() {
        // An alpha 2 file could hold one (left by joining points); it refused to open.
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let p = doc.add_point(DVec2::new(5.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        let held = doc
            .add_constraint(Constraint::PointOnCurve {
                point: p,
                curve: line,
            })
            .unwrap();
        doc.add_constraint(Constraint::Horizontal { line }).unwrap();
        let text = save(&doc, &Metadata::default());
        let bad = text.replace(
            &format!(r#""point":"{p}","curve":"{line}""#),
            &format!(r#""point":"{b}","curve":"{line}""#),
        );
        assert_ne!(bad, text);
        let (doc, _, notes) = load_with_notes(&bad).unwrap();
        assert_eq!(notes, [format!("{held} (point on its own curve)")]);
        assert_eq!(doc.constraints().count(), 1, "the horizontal stays");
        assert!(load(&bad).is_ok());
    }

    #[test]
    fn round_trip_is_exact() {
        let mut doc = demo::mounting_plate();
        // Values that are not exactly representable in decimal must still round-trip.
        let p = doc.add_point(DVec2::new(0.1 + 0.2, 1.0 / 3.0));
        let q = doc.add_point(DVec2::new(1.0e6 + 1e-9, -2.5e-12));
        doc.add_line(p, q).unwrap();
        let meta = Metadata {
            title: Some("Plate".into()),
            ..Default::default()
        };
        let text = save(&doc, &meta);
        let (loaded, loaded_meta) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(loaded_meta, meta);
        assert_eq!(save(&loaded, &loaded_meta), text, "saving is deterministic");
    }

    #[test]
    fn drawing_rules_round_trip() {
        let mut doc = demo::mounting_plate();
        let text = save(&doc, &Metadata::default());
        assert!(!text.contains("\"rules\""), "the defaults aren't written");
        let rules = DrawingRules {
            regions_by_layer: true,
            regions_need_fill: false,
            stacked_fills: false,
            follow_divided_fills: true,
            gap_tolerance: 0.25,
            size_set: drift_core::SizeSetId::new("din-18101"),
        };
        doc.set_rules(rules);
        let text = save(&doc, &Metadata::default());
        assert!(text.contains("\"rules\": {"), "{text}");
        let (loaded, meta) = load(&text).unwrap();
        assert_eq!(loaded.rules(), rules);
        assert!(!meta.older_rules);
        assert_eq!(save(&loaded, &meta), text);
        // A bad tolerance doesn't open.
        let bad = text.replace("\"gap_tolerance\":0.25", "\"gap_tolerance\":-1.0");
        assert_ne!(bad, text);
        assert!(load(&bad).is_err());
        assert!(text.contains("\"size_set\":\"din-18101\""), "{text}");
    }

    #[test]
    fn a_file_from_before_drawing_rules_opens_with_the_defaults_and_says_so() {
        let doc = demo::mounting_plate();
        let text = save(&doc, &Metadata::default());
        let old = text.replace(
            &format!(r#""version": {FORMAT_VERSION}"#),
            r#""version": 38"#,
        );
        assert_ne!(old, text);
        let (loaded, meta) = load(&old).unwrap();
        assert_eq!(loaded.rules(), DrawingRules::default());
        assert!(meta.older_rules, "the app applies its own");
        // Saved again, it is a current file.
        assert!(save(&loaded, &meta).contains(&format!(r#""version": {FORMAT_VERSION}"#)));
        let (_, meta) = load(&save(&loaded, &meta)).unwrap();
        assert!(!meta.older_rules);
    }

    #[test]
    fn writes_one_entity_per_line() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::new(0.0, 0.0));
        let b = doc.add_point(DVec2::new(10.5, 0.0));
        let l = doc.add_line(a, b).unwrap();
        doc.set_style(l, LineKind::Construction);
        doc.add_constraint(Constraint::Horizontal { line: l })
            .unwrap();
        doc.add_constraint(Constraint::Distance { a, b, value: 10.5 })
            .unwrap();
        let text = save(&doc, &Metadata::default());
        let expected = r#"{
  "format": "drift",
  "version": 54,
  "reader": 54,
  "meta": {"units":"mm"},
  "layers": [
    {"id":"l0","name":"Layer 1","weight":0.25,"linetype":"continuous"}
  ],
  "entities": [
    {"type":"point","id":"e1","at":[0.0,0.0]},
    {"type":"point","id":"e2","at":[10.5,0.0]},
    {"type":"line","id":"e3","a":"e1","b":"e2","style":"construction"}
  ],
  "constraints": [
    {"type":"horizontal","id":"c1","line":"e3"},
    {"type":"distance","id":"c2","a":"e1","b":"e2","value":10.5}
  ]
}
"#;
        assert_eq!(text, expected);
    }

    #[test]
    fn default_document_ids_are_loadable() {
        // Regression: `Document::default()` used to hand out `e0`, which files reject.
        let mut doc = Document::default();
        doc.add_point(DVec2::new(1.0, 2.0));
        let (loaded, _) = load(&save(&doc, &Metadata::default())).unwrap();
        assert_eq!(loaded, doc);
    }

    #[test]
    fn empty_document_round_trips() {
        let text = save(&Document::new(), &Metadata::default());
        assert!(text.contains("\"entities\": [],"));
        assert!(text.contains("\"constraints\": []"));
        let (doc, _) = load(&text).unwrap();
        assert!(doc.is_empty());
    }

    /// A gap a file spells outer first opens inner first, as one added is kept: the ring
    /// stays the right way out (Opus re-review of #521: it opened inverted, with no
    /// conflict to say so).
    #[test]
    fn a_gap_spelled_outer_first_opens_inner_first() {
        let mut doc = Document::new();
        let c = doc.add_point(DVec2::new(5.0, 5.0));
        let inner = doc.add_circle(c, 40.0).unwrap();
        let outer = doc.add_circle(c, 65.0).unwrap();
        doc.add_constraint(Constraint::RadialGap {
            a: inner,
            b: outer,
            value: 25.0,
        })
        .unwrap();
        let text = save(&doc, &Metadata::default());
        let (i, o) = (inner.to_string(), outer.to_string());
        let spelled = format!(r#""a":"{i}","b":"{o}""#);
        assert!(text.contains(&spelled), "{text}");
        let swapped = text.replace(&spelled, &format!(r#""a":"{o}","b":"{i}""#));
        let (back, _) = load(&swapped).unwrap();
        let gap = back
            .constraints()
            .find_map(|(_, c)| match *c {
                Constraint::RadialGap { a, b, .. } => Some((a, b)),
                _ => None,
            })
            .unwrap();
        assert_eq!(gap, (inner, outer));
    }

    #[test]
    fn every_constraint_kind_round_trips() {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let l1 = doc.add_line(p[0], p[1]).unwrap();
        let l2 = doc.add_line(p[1], p[2]).unwrap();
        let l3 = doc.add_line(p[2], p[3]).unwrap();
        let c = doc.add_point(DVec2::new(20.0, 0.0));
        let circle = doc.add_circle(c, 2.5).unwrap();
        let c2 = doc.add_point(DVec2::new(30.0, 0.0));
        let circle2 = doc.add_circle(c2, 2.5).unwrap();
        for constraint in [
            Constraint::Coincident { a: p[3], b: c },
            Constraint::Horizontal { line: l1 },
            Constraint::Vertical { line: l2 },
            Constraint::HorizontalPoints { a: p[0], b: c },
            Constraint::VerticalPoints { a: p[2], b: p[1] },
            Constraint::Parallel { a: l1, b: l3 },
            Constraint::Perpendicular { a: l1, b: l2 },
            Constraint::Equal {
                a: circle,
                b: circle2,
            },
            Constraint::Fix {
                point: p[0],
                at: DVec2::new(0.0, 0.0),
            },
            Constraint::FixRadius {
                curve: circle,
                radius: 2.5,
            },
            Constraint::Distance {
                a: p[0],
                b: p[1],
                value: 10.0,
            },
            Constraint::Radius {
                curve: circle2,
                value: 2.5,
            },
            Constraint::Angle {
                a: l1,
                b: l2,
                degrees: 90.0,
            },
            Constraint::Diameter {
                curve: circle,
                value: 5.0,
            },
            Constraint::HorizontalDistance {
                a: p[0],
                b: p[2],
                value: 10.0,
            },
            Constraint::VerticalDistance {
                a: p[0],
                b: p[2],
                value: 5.0,
            },
            Constraint::PointLineDistance {
                point: p[3],
                line: l1,
                value: 5.0,
            },
            Constraint::Midpoint { point: c, line: l3 },
            Constraint::Tangent { a: l1, b: circle },
            Constraint::Concentric {
                a: circle,
                b: circle2,
            },
            Constraint::Coradial {
                a: circle,
                b: circle2,
            },
            Constraint::RadialGap {
                a: circle,
                b: circle2,
                value: 2.5,
            },
            Constraint::Collinear { a: l1, b: l3 },
            Constraint::PointOnCurve {
                point: p[3],
                curve: circle,
            },
            Constraint::Symmetric {
                a: p[0],
                b: p[3],
                axis: l2,
            },
        ] {
            let id = doc.add_constraint(constraint).unwrap();
            if constraint.is_dimension() {
                doc.set_placement(id, DVec2::new(1.5, -2.25)).unwrap();
            }
            if matches!(constraint, Constraint::Diameter { .. }) {
                doc.set_driven(id, true).unwrap();
            }
        }
        let text = save(&doc, &Metadata::default());
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(loaded.constraint_count(), 25);
        assert!(text.contains(r#""label":[1.5,-2.25]"#));
        assert!(text.contains(r#""driven":true"#));
    }

    #[test]
    fn extension_line_starts_set_by_hand_round_trip() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::new(0.0, 0.0));
        let b = doc.add_point(DVec2::new(40.0, 0.0));
        let c = doc.add_point(DVec2::new(0.0, 30.0));
        let d = doc.add_point(DVec2::new(40.0, 30.0));
        let h = doc
            .add_constraint(Constraint::HorizontalDistance { a, b, value: 40.0 })
            .unwrap();
        let both = doc
            .add_constraint(Constraint::Distance {
                a: c,
                b: d,
                value: 40.0,
            })
            .unwrap();
        let auto = doc
            .add_constraint(Constraint::Distance {
                a,
                b: d,
                value: 50.0,
            })
            .unwrap();
        // One end set by hand, the other left automatic; both ends set; none.
        doc.set_extension_start(h, 1, Some(12.5)).unwrap();
        let spot = drift_core::LabelSpot {
            at: DVec2::new(-4.0, 9.5),
            leader: true,
        };
        doc.set_label_spot(h, Some(spot)).unwrap();
        doc.set_extension_start(both, 0, Some(-2.0)).unwrap();
        doc.set_extension_start(both, 1, Some(3.25)).unwrap();
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""ext":[null,12.5]"#), "{text}");
        assert!(text.contains(r#""ext":[-2.0,3.25]"#), "{text}");
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(loaded.extension_starts(h), [None, Some(12.5)]);
        assert_eq!(
            loaded.label_spot(h),
            Some(spot),
            "a label off its line (#780)"
        );
        assert_eq!(loaded.label_spot(both), None);
        assert_eq!(loaded.extension_starts(both), [Some(-2.0), Some(3.25)]);
        assert_eq!(loaded.extension_starts(auto), [None, None]);
        // Back to automatic: nothing written.
        let mut doc = loaded;
        doc.set_extension_start(h, 1, None).unwrap();
        assert!(!save(&doc, &Metadata::default()).contains(r#""ext":[null"#));
        // A file from before extension starts opens with them all automatic.
        let old = text.replace(r#","ext":[null,12.5]"#, "");
        let old = old.replace(r#","ext":[-2.0,3.25]"#, "");
        let old = old.replace(
            &format!(r#""version": {FORMAT_VERSION}"#),
            r#""version": 33"#,
        );
        let (loaded, _) = load(&old).unwrap();
        assert_eq!(loaded.extension_starts(h), [None, None]);
        assert_eq!(loaded.extension_starts(both), [None, None]);
    }

    #[test]
    fn parameters_round_trip() {
        let mut doc = Document::new();
        let p = doc.add_point(DVec2::ZERO);
        let q = doc.add_point(DVec2::new(10.0, 0.0));
        let r = doc.add_point(DVec2::new(10.0, 5.0));
        let line = doc.add_line(p, q).unwrap();
        let other = doc.add_line(q, r).unwrap();
        let d = doc
            .add_constraint(Constraint::Distance {
                a: p,
                b: q,
                value: 10.0,
            })
            .unwrap();
        let w = doc
            .add_variable(Variable {
                name: "width".into(),
                expr: "10 mm".into(),
                kind: Kind::Length,
            })
            .unwrap();
        doc.add_variable(Variable {
            name: "tilt".into(),
            expr: "30 deg".into(),
            kind: Kind::Angle,
        })
        .unwrap();
        doc.set_expression(d, Some("width".into()));
        doc.add_measurement(Constraint::Angle {
            a: line,
            b: other,
            degrees: 0.0,
        })
        .unwrap();
        doc.add_measurement(Constraint::Distance {
            a: p,
            b: r,
            value: 0.0,
        })
        .unwrap();
        doc.add_variant(Variant::values("Small", [(w, "5 mm".to_owned())].into()));
        doc.set_units(Units {
            length: LengthFormat::Architectural,
            fraction: 32,
            ..Units::default()
        });
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""display": {"length":"architectural","fraction":32}"#));
        assert!(text.contains(r#""expr":"width""#));
        let (loaded, _) = load(&text).unwrap();
        // Measurements store no value, so compare the rest field by field.
        assert_eq!(loaded.units(), doc.units());
        assert_eq!(
            loaded.variables().collect::<Vec<_>>(),
            doc.variables().collect::<Vec<_>>()
        );
        assert_eq!(loaded.expression(d), Some("width"));
        assert_eq!(
            loaded.variants().collect::<Vec<_>>(),
            doc.variants().collect::<Vec<_>>()
        );
        assert_eq!(loaded.measurements().count(), 2);
        assert_eq!(save(&loaded, &Metadata::default()), text);
        // New ids don't collide with loaded ones.
        let mut loaded = loaded;
        let v = loaded
            .add_variable(Variable {
                name: "h".into(),
                expr: "1 mm".into(),
                kind: Kind::Length,
            })
            .unwrap();
        assert!(loaded.variables().filter(|(id, _)| *id == v).count() == 1);
        assert!(v.0 > 5);
    }

    /// A drawing with a variable, an embedded font, a block placed once, and both kinds of
    /// option.
    fn optioned_drawing() -> (Document, VariantId, VariantId) {
        let mut doc = demo::mounting_plate();
        let w = doc
            .add_variable(Variable {
                name: "w".into(),
                expr: "10 mm".into(),
                kind: Kind::Length,
            })
            .unwrap();
        doc.set_fonts(drift_core::FontSet {
            embedded: [(
                "Big".to_owned(),
                drift_core::EmbeddedFont {
                    regular: drift_core::FontFile::new(vec![1, 2, 3, 4, 5], 0),
                    bold: None,
                },
            )]
            .into(),
            drawing: Some("Big".into()),
        });
        let block = doc.add_block(drift_core::Block {
            name: "Mark".into(),
            items: vec![drift_core::BlockItem {
                hidden: false,
                under: false,
                shape: drift_core::Shape::Line {
                    a: DVec2::ZERO,
                    b: DVec2::new(5.0, 0.0),
                },
                style: Default::default(),
                appearance: Default::default(),
            }],
            fills: Vec::new(),
            profile: false,
            ..Default::default()
        });
        doc.add_instance(drift_core::Instance::new(block, DVec2::new(1.0, 2.0)))
            .unwrap();
        let values = doc.add_variant(Variant::values("Narrow", [(w, "5 mm".to_owned())].into()));
        let whole = doc.add_variant(Variant::sketch("Before", &doc));
        // The drawing moves on from the copy.
        let first = doc.iter().find(|(_, e)| e.kind.is_point()).unwrap().0;
        doc.set_point(first, DVec2::new(-7.0, -7.0)).unwrap();
        (doc, values, whole)
    }

    #[test]
    fn options_of_both_kinds_round_trip() {
        let (doc, values, whole) = optioned_drawing();
        let text = save(&doc, &Metadata::default());
        assert!(text.contains("\"options\": ["), "{text}");
        assert!(!text.contains("\"variants\""));
        // The copy leaves out what it has the same as the drawing (the font, the block).
        assert!(
            text.contains(r#""same":["fonts","blocks"]"#),
            "{}",
            text.lines().find(|l| l.contains("Before")).unwrap_or("")
        );
        assert_eq!(
            text.matches("AQIDBAU").count(),
            1,
            "the font is written once"
        );
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        let sketch = loaded.variant(whole).unwrap().sketch.as_ref().unwrap();
        assert_eq!(sketch.fonts(), doc.fonts());
        assert_eq!(sketch.blocks().count(), 1);
        assert_eq!(sketch.variants().count(), 0);
        assert!(!loaded.variant(values).unwrap().is_sketch());
        assert_eq!(save(&loaded, &Metadata::default()), text);
    }

    #[test]
    fn a_whole_sketch_option_keeps_what_differs_from_the_drawing() {
        let (mut doc, _, whole) = optioned_drawing();
        doc.set_fonts(drift_core::FontSet::default());
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""same":["blocks"]"#), "{text}");
        let (loaded, _) = load(&text).unwrap();
        let sketch = loaded.variant(whole).unwrap().sketch.as_ref().unwrap();
        assert_eq!(sketch.fonts().drawing.as_deref(), Some("Big"));
        assert_eq!(loaded.fonts().drawing, None);
    }

    /// A picture whose layer an older build deleted goes to the first layer; the same picture
    /// in an option that still has that layer stays on it, saved and opened again.
    #[test]
    fn a_mended_layer_leaves_an_options_picture_on_its_own() {
        let mut doc = Document::new();
        let walls = doc.add_layer(Layer::new("Walls"));
        let mut picture = drift_core::Underlay::new("p", "p.png", Vec::new());
        picture.layer = Some(walls);
        let id = doc.add_underlay(picture.clone());
        let whole = doc.add_variant(Variant::sketch("Before", &doc));
        // As such a build left it.
        doc.remove_layer(walls).unwrap();
        doc.set_underlay(id, picture);
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""same":["underlays"]"#), "{text}");

        let mut text = text;
        for notes_wanted in [1, 0] {
            let (read, meta, notes) = load_with_notes(&text).unwrap();
            assert_eq!(notes.len(), notes_wanted, "{notes:?}");
            assert_eq!(read.underlay(id).unwrap().layer, Some(LayerId::DEFAULT));
            let option = read.variant(whole).unwrap().sketch.as_ref().unwrap();
            assert_eq!(option.underlay(id).unwrap().layer, Some(walls));
            assert!(!meta.carried.any(), "nothing in it is a newer build's");
            text = save(&read, &meta);
        }
    }

    /// A layer is the one its number says, however that is written.
    #[test]
    fn a_layer_id_written_another_way_is_not_a_deleted_layer() {
        let mut doc = Document::new();
        let walls = doc.add_layer(Layer::new("Walls"));
        let mut picture = drift_core::Underlay::new("p", "p.png", Vec::new());
        picture.layer = Some(walls);
        let id = doc.add_underlay(picture);
        let text = save(&doc, &Metadata::default());
        let at = format!(r#""layer":"{walls}""#);
        assert_eq!(text.matches(&at).count(), 1, "{text}");
        let text = text.replace(&at, &format!(r#""layer":"l0{}""#, walls.0));
        let (read, _, notes) = load_with_notes(&text).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(read.underlay(id).unwrap().layer, Some(walls));
    }

    #[test]
    fn a_block_fill_that_filled_a_shape_says_so() {
        let mut doc = Document::new();
        let mut fill = drift_core::Fill::new(
            Vec::new(),
            DVec2::new(1.0, 1.0),
            drift_core::FillKind::Solid,
        );
        fill.path = Some(drift_core::blocks::SHAPE_FILL);
        let area = drift_core::Fill::new(
            Vec::new(),
            DVec2::new(3.0, 3.0),
            drift_core::FillKind::Solid,
        );
        doc.add_block(drift_core::Block {
            name: "Tile".into(),
            items: Vec::new(),
            fills: vec![fill, area],
            profile: false,
            ..Default::default()
        });
        let text = save(&doc, &Metadata::default());
        assert_eq!(text.matches(r#""path":"shape""#).count(), 1, "{text}");
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
    }

    #[test]
    fn version_40_variants_open_as_options_of_values() {
        let mut doc = demo::mounting_plate();
        let w = doc
            .add_variable(Variable {
                name: "w".into(),
                expr: "10 mm".into(),
                kind: Kind::Length,
            })
            .unwrap();
        let k = doc.add_variant(Variant::values("Narrow", [(w, "5 mm".to_owned())].into()));
        let text = save(&doc, &Metadata::default());
        let old = text
            .replace(&format!("\"version\": {FORMAT_VERSION}"), "\"version\": 40")
            .replace("\"options\"", "\"variants\"");
        assert!(old.contains(r#""variants": ["#) && old.contains("\"version\": 40"));
        let (loaded, _) = load(&old).unwrap();
        let option = loaded.variant(k).unwrap();
        assert_eq!(option.name, "Narrow");
        assert_eq!(option.values, [(w, "5 mm".to_owned())].into());
        assert!(!option.is_sketch());
        assert_eq!(save(&loaded, &Metadata::default()), text);
    }

    #[test]
    fn layers_round_trip() {
        let mut doc = Document::new();
        let walls = doc.add_layer(Layer {
            name: "Walls".into(),
            color: Some(Rgb([200, 30, 40])),
            fill_color: Some(Rgb([250, 230, 200])),
            weight: LineWeight(50),
            line_type: LineType::Continuous,
            visible: true,
            locked: true,
            printable: true,
            snappable: false,
            order: 0,
        });
        let hidden = doc.add_layer(Layer {
            line_type: LineType::Hidden,
            visible: false,
            printable: false,
            ..Layer::new("Hidden lines")
        });
        doc.set_current_layer(walls).unwrap();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(10.0, 0.0));
        let line = doc.add_line(a, b).unwrap();
        doc.set_entity_layer(line, hidden).unwrap();
        doc.set_appearance(
            line,
            Appearance {
                color: Some(Rgb([1, 2, 3])),
                weight: Some(LineWeight(35)),
                line_type: Some(LineType::Phantom),
            },
        )
        .unwrap();
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""current_layer": "l1""#), "{text}");
        assert!(text.contains(r##""color":"#010203""##));
        assert!(text.contains(r##""fill":"#fae6c8""##), "{text}");
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(save(&loaded, &Metadata::default()), text);
        // A drawing with nothing but a plain layer 0 (as every drawing started before #423)
        // writes no layer section; a new drawing lists its "Layer 1".
        let mut plain = Document::new();
        plain.set_layer(LayerId::DEFAULT, Layer::new("0"));
        assert!(!save(&plain, &Metadata::default()).contains("layers"));
        let new = save(&Document::new(), &Metadata::default());
        assert!(new.contains(r#""name":"Layer 1""#), "{new}");
        // An entity on a missing layer is rejected.
        let broken = text.replace(r#""id":"l2""#, r#""id":"l9""#);
        assert!(load(&broken).is_err());
    }

    #[test]
    fn version_2_files_still_load() {
        let v2 = r#"{"format":"drift","version":2,"entities":[
            {"type":"point","id":"e1","at":[0,0]},{"type":"point","id":"e2","at":[3,4]},
            {"type":"line","id":"e3","a":"e1","b":"e2"}],
            "constraints":[{"type":"distance","id":"c1","a":"e1","b":"e2","value":5.0}]}"#;
        let (doc, _) = load(v2).unwrap();
        assert_eq!(doc.constraint_count(), 1);
    }

    #[test]
    fn reports_missing_fields_and_unknown_types() {
        let missing = r#"{"format":"drift","version":3,"entities":[
            {"type":"point","id":"e1","at":[0,0]}],
            "constraints":[{"type":"distance","id":"c1","a":"e1","value":5.0}]}"#;
        assert!(matches!(
            load(missing),
            Err(LoadError::MissingField { field: "b", .. })
        ));
        let unknown = r#"{"format":"drift","version":3,"entities":[],
            "constraints":[{"type":"tangent_ish","id":"c1"}]}"#;
        assert!(matches!(
            load(unknown),
            Err(LoadError::UnknownConstraint(_))
        ));
    }

    #[test]
    fn version_1_files_still_load() {
        let v1 = r#"{"format":"drift","version":1,"meta":{"units":"mm"},"entities":[
            {"type":"point","id":"e1","at":[1.5,2.0]}]}"#;
        let (doc, _) = load(v1).unwrap();
        assert_eq!(doc.len(), 1);
        assert_eq!(doc.constraint_count(), 0);
    }

    #[test]
    fn rejects_constraints_on_the_wrong_kind_of_entity() {
        let bad = r#"{"format":"drift","version":2,"entities":[
            {"type":"point","id":"e1","at":[0,0]}],
            "constraints":[{"type":"horizontal","id":"c1","line":"e1"}]}"#;
        assert!(matches!(load(bad), Err(LoadError::Document(_))));
    }

    #[test]
    fn rejects_newer_versions_and_foreign_files() {
        let newer = r#"{"format":"drift","version":99,"entities":[]}"#;
        assert!(matches!(
            load(newer),
            Err(LoadError::UnsupportedVersion(99))
        ));
        assert!(matches!(
            load(r#"{"hello":1}"#),
            Err(LoadError::NotADriftFile)
        ));
        assert!(matches!(load("not json"), Err(LoadError::Json(_))));
    }

    #[test]
    fn an_older_build_refuses_what_this_build_writes() {
        // A 45 build refuses a relation type it doesn't know (`radial_gap`), and a 44 build
        // would re-tie a sheet's annotations to another view (#432), so neither may open the
        // file; and a 47 build would edit a parametric block's curves without its sketch
        // (#607), and a 48 build refuses a dimension on an id that is no entity (#485), and a
        // 49 build refuses a dimension on a copy's box point (#485), and a 51 build would
        // show what a block's yes/no values hide (#820) and refuses linework among a sheet's
        // annotations, a 52 build refuses the heads and frames added at 53 (#805), and a 53
        // build would take a linked view's guides for free lines. Every file this build writes
        // says so: its `reader` is 54, and by the rule every build reads by, a build at 53
        // refuses that.
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(100.0, 0.0));
        let view = doc.add_view(drift_core::View::new(
            "Plan",
            drift_core::Bounds {
                min: DVec2::new(-50.0, -50.0),
                max: DVec2::new(150.0, 50.0),
            },
            1.0,
        ));
        let mut sheet = drift_core::Sheet::new("A-101");
        sheet
            .viewports
            .push(drift_core::Viewport::new(view, DVec2::new(200.0, 150.0)));
        let sheet = doc.add_sheet(sheet);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        doc.add_sheet_annotation(
            sheet,
            drift_core::SheetAnnotation::dimension(
                port,
                Constraint::Distance { a, b, value: 0.0 },
                None,
            ),
        )
        .unwrap();
        for doc in [doc, Document::new()] {
            let text = save(&doc, &Metadata::default());
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            let reader = u32::try_from(value["reader"].as_u64().unwrap()).unwrap();
            assert_eq!(reader, 54, "{text}");
            assert!(refuses(reader, 53), "a 53 build refuses it");
            assert!(!refuses(reader, FORMAT_VERSION));
            // The same rule, end to end in this build: a file asking for a newer reader
            // than this build is refused with "please update Drift".
            let newer = text.replacen(
                &format!("\"reader\": {READER_VERSION},"),
                &format!("\"reader\": {},", FORMAT_VERSION + 1),
                1,
            );
            assert_ne!(newer, text);
            let err = load(&newer).unwrap_err();
            assert!(matches!(err, LoadError::UnsupportedVersion(_)), "{err}");
            assert!(err.to_string().contains("please update Drift"), "{err}");
        }
    }

    #[test]
    fn rejects_dangling_and_duplicate_references() {
        let dangling = r#"{"format":"drift","version":1,"entities":[
            {"type":"point","id":"e1","at":[0,0]},
            {"type":"line","id":"e2","a":"e1","b":"e9"}]}"#;
        assert!(matches!(load(dangling), Err(LoadError::Document(_))));
        let duplicate = r#"{"format":"drift","version":1,"entities":[
            {"type":"point","id":"e1","at":[0,0]},
            {"type":"point","id":"e1","at":[1,0]}]}"#;
        assert!(matches!(load(duplicate), Err(LoadError::DuplicateId(_))));
        let bad_id = r#"{"format":"drift","version":1,"entities":[
            {"type":"point","id":"p1","at":[0,0]}]}"#;
        assert!(matches!(load(bad_id), Err(LoadError::BadId(_))));
    }

    #[test]
    fn new_entities_after_load_get_fresh_ids() {
        let text = r#"{"format":"drift","version":1,"entities":[
            {"type":"point","id":"e7","at":[0,0]}]}"#;
        let (mut doc, _) = load(text).unwrap();
        let id = doc.add_point(DVec2::ONE);
        assert_eq!(id, EntityId(8));
    }

    #[test]
    fn a_sheets_own_views_become_model_views() {
        use drift_core::{Bounds, ViewFrame};
        // v25: a sheet with a view filling its drawing area and a framed, titled detail; a
        // second sheet whose one view has no name.
        let v25 = r#"{
  "format": "drift",
  "version": 25,
  "meta": {"units":"mm"},
  "entities": [],
  "sheets": [
    {"id":"s1","name":"A-101","paper":"A3","views":[
      {"scale":50.0,"center":[1000.0,2000.0],"notes":false},
      {"name":"Detail A","scale":5.0,"center":[10.0,20.0],"at":[300.0,200.0],"size":[80.0,60.0],"title":true,"border":true}
    ],"title_block":"iso"},
    {"id":"s2","name":"A-102","paper":"A4","portrait":true,"views":[{"scale":2.0,"center":[0.0,0.0]}],"title_block":"modern"}
  ]
}"#;
        let (doc, _) = load(v25).unwrap();
        assert_eq!(doc.views().count(), 3, "one model view per sheet view");
        let sheets: Vec<_> = doc.sheets().map(|(_, s)| s.clone()).collect();
        let plan = doc.placed_views(&sheets[0]);
        assert_eq!(plan.len(), 2);
        // The view that filled the sheet is cropped to the drawing area, centred where it was.
        let area = drift_draft::sheet::drawing_area(&sheets[0]);
        assert_eq!(plan[0].name, "A-101 view 1");
        assert_eq!(
            plan[0].frame,
            ViewFrame {
                at: area.center(),
                size: area.size()
            }
        );
        assert_eq!(
            (plan[0].scale, plan[0].center),
            (50.0, DVec2::new(1000.0, 2000.0))
        );
        assert!(plan[0].dimensions && !plan[0].notes);
        let crop = doc.view(plan[0].id).unwrap().crop();
        assert!((crop.size() - area.size() * 50.0).abs().max_element() < 1e-9);
        // The framed detail keeps its place, size and labels.
        assert_eq!(plan[1].name, "Detail A");
        assert_eq!(
            plan[1].frame,
            ViewFrame {
                at: DVec2::new(300.0, 200.0),
                size: DVec2::new(80.0, 60.0)
            }
        );
        assert!(plan[1].title && plan[1].border);
        assert_eq!(
            doc.view(plan[1].id).unwrap().crop(),
            Bounds {
                min: DVec2::new(-190.0, -130.0),
                max: DVec2::new(210.0, 170.0)
            }
        );
        // An unnamed view alone on its sheet is named after the sheet.
        let other = doc.placed_views(&sheets[1]);
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].name, "A-102");
        // Saved, it is written the new way and reads back the same.
        let text = save(&doc, &Metadata::default());
        assert!(!text.contains(r#""at":[300.0,200.0],"size""#), "{text}");
        let (again, _) = load(&text).unwrap();
        assert_eq!(again, doc);

        // Before v18 a sheet had one view, in its own fields.
        let v17 = r#"{"format":"drift","version":17,"meta":{"units":"mm"},"entities":[],
            "sheets":[{"id":"s1","name":"Old","paper":"A3","scale":10.0,"center":[5.0,5.0],
            "dimensions":false,"title_block":"none"}]}"#;
        let (old, _) = load(v17).unwrap();
        let sheet = old.sheets().next().unwrap().1.clone();
        let views = old.placed_views(&sheet);
        assert_eq!(views.len(), 1);
        assert_eq!(
            (views[0].scale, views[0].center),
            (10.0, DVec2::new(5.0, 5.0))
        );
        assert!(!views[0].dimensions && views[0].notes);
        assert_eq!(
            views[0].frame.bounds(),
            drift_draft::sheet::drawing_area(&sheet)
        );

        // A sheet placing a view the file doesn't have is refused.
        let dangling = r#"{"format":"drift","version":26,"meta":{"units":"mm"},"entities":[],
            "sheets":[{"id":"s1","name":"S","paper":"A3","viewports":[{"view":"w9","at":[0.0,0.0]}],
            "title_block":"none"}]}"#;
        assert!(matches!(load(dangling), Err(LoadError::UnknownView(_))));
        let flat = r#"{"format":"drift","version":26,"meta":{"units":"mm"},"entities":[],
            "views":[{"id":"w1","scale":1.0,"center":[0.0,0.0],"size":[0.0,10.0]}]}"#;
        assert!(load(flat).is_err(), "a crop with no width");
    }

    #[test]
    fn a_blocks_profile_flag_round_trips_and_old_blocks_are_not_profiles() {
        let mut doc = Document::new();
        for (name, profile) in [("Crown", true), ("Chair", false)] {
            doc.add_block(drift_core::Block {
                name: name.into(),
                profile,
                ..Default::default()
            });
        }
        let text = save(&doc, &Metadata::default());
        assert_eq!(text.matches(r#""profile":true"#).count(), 1, "{text}");
        assert!(!text.contains(r#""profile":false"#), "{text}");
        let (again, _) = load(&text).unwrap();
        assert_eq!(again, doc);
        // A file from before the flag: its blocks aren't profiles.
        let v35 = r#"{"format":"drift","version":35,"meta":{"units":"mm"},"entities":[],
            "blocks":[{"id":"b1","name":"Old","items":[{"type":"line","a":[0,0],"b":[1,0]}]}]}"#;
        let (old, _) = load(v35).unwrap();
        assert!(!old.blocks().next().unwrap().1.profile);
    }

    #[test]
    fn blank_paper_round_trips_and_old_none_keeps_its_border() {
        use drift_core::{Sheet, TitleBlock};
        let mut doc = Document::new();
        for (name, title_block) in [("Blank", TitleBlock::None), ("Framed", TitleBlock::Border)] {
            let mut sheet = Sheet::new(name);
            sheet.title_block = title_block;
            doc.add_sheet(sheet);
        }
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""title_block":"blank""#), "{text}");
        assert!(text.contains(r#""title_block":"none""#), "{text}");
        let (again, _) = load(&text).unwrap();
        assert_eq!(again, doc);
        // A file from before blank paper: its "none" is the border, as it printed then.
        let v34 = r#"{"format":"drift","version":34,"meta":{"units":"mm"},"entities":[],
            "sheets":[{"id":"s1","name":"Old","paper":"A3","title_block":"none"}]}"#;
        let (old, _) = load(v34).unwrap();
        assert_eq!(
            old.sheets().next().unwrap().1.title_block,
            TitleBlock::Border
        );
    }

    #[test]
    fn sheet_colours_round_trip_and_default_to_colour() {
        use drift_core::{Sheet, SheetColours};
        let mut doc = Document::new();
        for (name, colours) in [
            ("Colour", SheetColours::Colour),
            ("Grey", SheetColours::Greyscale),
            ("Mono", SheetColours::BlackWhite),
        ] {
            let mut sheet = Sheet::new(name);
            sheet.colours = colours;
            doc.add_sheet(sheet);
        }
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""colours":"greyscale""#), "{text}");
        assert!(text.contains(r#""colours":"mono""#), "{text}");
        // Colour, the default, stays out of the file.
        assert_eq!(text.matches(r#""colours""#).count(), 2, "{text}");
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        let modes: Vec<_> = loaded.sheets().map(|(_, s)| s.colours).collect();
        assert_eq!(
            modes,
            [
                SheetColours::Colour,
                SheetColours::Greyscale,
                SheetColours::BlackWhite
            ]
        );
        // A sheet from before v25 prints in colour.
        let old = r#"{
  "format": "drift",
  "version": 24,
  "meta": {"units":"mm"},
  "entities": [],
  "sheets": [
    {"id":"s1","name":"Old","paper":"A3","views":[{"scale":1.0,"center":[0.0,0.0]}],"title_block":"modern"}
  ]
}"#;
        let (old, _) = load(old).unwrap();
        assert_eq!(old.sheets().next().unwrap().1.colours, SheetColours::Colour);
        // An unknown mode is refused.
        let bad = text.replace(r#""colours":"mono""#, r#""colours":"sepia""#);
        assert!(load(&bad).is_err());
    }

    /// Two sheets with the first of two revisions of the drawing's, the first sheet with a row
    /// of its own over it.
    fn with_issues() -> (Document, [drift_core::SheetId; 2], drift_core::IssueId) {
        let mut doc = Document::new();
        let issue = |rev: &str, what: &str| drift_core::Issue {
            rev: rev.into(),
            date: "2026-12-23".into(),
            description: what.into(),
            by: "CL".into(),
            ..Default::default()
        };
        let mut first = drift_core::Sheet::new("Plan");
        first.revisions.push(drift_core::Revision {
            rev: "0".into(),
            ..Default::default()
        });
        let on = [first, drift_core::Sheet::new("Section")].map(|s| doc.add_sheet(s));
        let a = doc.add_issue(issue("A", "First issue"));
        doc.add_issue(issue("B", "Doors"));
        for s in on {
            doc.put_issue_on(a, s, true);
        }
        (doc, on, a)
    }

    #[test]
    fn a_linked_revision_row_is_written_with_its_text() {
        let (doc, on, a) = with_issues();
        let text = save(&doc, &Metadata::default());
        let rest = r#""rev":"A","date":"2026-12-23","description":"First issue","by":"CL""#;
        let row = format!(r#"{{{rest},"issue":"{a}"}}"#);
        assert_eq!(text.matches(&row).count(), 2, "{text}");
        assert!(
            text.contains(&format!(r#"{{"id":"{a}",{rest}}}"#)),
            "{text}"
        );
        let (back, _) = load(&text).unwrap();
        assert!(back == doc);
        // A build without the list draws the same table from the row.
        let bare = text
            .replace(&format!(r#","issue":"{a}""#), "")
            .replace("\"issues\": [", "\"something_else\": [");
        let (old, _) = load(&bare).unwrap();
        assert!(old.issues().is_empty());
        for s in on {
            let read = |d: &Document| -> Vec<drift_core::Revision> {
                let rows = d.sheet(s).unwrap().revisions.clone();
                rows.into_iter()
                    .map(|r| drift_core::Revision { issue: None, ..r })
                    .collect()
            };
            assert_eq!(read(&old), read(&doc));
        }
        let text = save(&old, &Metadata::default());
        assert!(!text.contains("\"issues\"") && !text.contains("\"issue\""));
    }

    #[test]
    fn a_row_an_older_build_changed_is_unlinked() {
        let (doc, on, a) = with_issues();
        let text = save(&doc, &Metadata::default());
        let link = format!(r#","issue":"{a}""#);
        let row = format!(r#""description":"First issue","by":"CL"{link}"#);
        let changed = text.replacen(&row, &row.replace("First issue", "Changed"), 1);
        assert_ne!(changed, text);
        let (back, meta, notes) = load_with_notes(&changed).unwrap();
        let rows = |s| &back.sheet(s).unwrap().revisions;
        assert_eq!(
            (rows(on[0])[1].description.as_str(), rows(on[0])[1].issue),
            ("Changed", None)
        );
        assert_eq!(rows(on[1])[0].issue, Some(a));
        assert_eq!(back.issues(), doc.issues());
        assert_eq!(
            notes,
            [
                "Sheet Plan: 1 revision no longer matched the drawing's list and is the sheet's own \
              now"
            ]
        );
        // Nothing of the link is kept as something a newer Drift wrote.
        assert!(meta.carried.0.is_none());
        let again = save(&back, &meta);
        assert_eq!(again.matches(&link).count(), 1);
    }

    /// Three sheets, the first two on a master with a template, the third on a plain one.
    fn with_masters() -> (
        Document,
        [drift_core::SheetMasterId; 2],
        [drift_core::SheetId; 3],
    ) {
        let mut doc = Document::new();
        let template = drift_core::TitleBlockTemplate {
            name: "Office block".into(),
            border: None,
            size: DVec2::new(180.0, 40.0),
            stretch: false,
            items: Vec::new(),
            revisions: Default::default(),
        };
        let mut from = drift_core::Sheet::new("Plan");
        from.set_template(Some(std::sync::Arc::new(template)));
        let mut master = drift_core::SheetMaster::of("Studio", &from);
        master.guides.x = vec![30.0, 210.0];
        let studio = doc.add_sheet_master(master).unwrap();
        from.set_title_block(drift_core::TitleBlock::Iso);
        let plain = drift_core::SheetMaster::of("Plain", &from);
        let plain = doc.add_sheet_master(plain).unwrap();
        let on = [("A-101", studio), ("A-102", studio), ("A-103", plain)].map(|(n, master)| {
            let mut s = drift_core::Sheet::new(n);
            s.fields.number = n.into();
            s.master = Some(master);
            doc.add_sheet(s)
        });
        (doc, [studio, plain], on)
    }

    #[test]
    fn a_master_round_trips() {
        let (mut doc, [studio, plain], on) = with_masters();
        let text = save(&doc, &Metadata::default());
        let (back, meta, notes) = load_with_notes(&text).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert!(back == doc);
        let shared = |s| back.sheet(s).unwrap().template.clone().unwrap();
        assert!(std::sync::Arc::ptr_eq(&shared(on[0]), &shared(on[1])));
        assert_eq!(save(&back, &meta), text);
        assert_eq!(text.matches(r#""guides_x""#).count(), 1);
        // One with none names none.
        assert!(!save(&Document::new(), &Metadata::default()).contains("sheet_masters"));
        // Ids are ids, each once.
        let bad = text.replacen(&format!(r#""master":"{studio}""#), r#""master":"e1""#, 1);
        assert!(matches!(load(&bad), Err(LoadError::BadId(_))));
        let list = text.find(r#""sheet_masters""#).unwrap();
        let (before, after) = text.split_at(list);
        let twice = after.replacen(
            &format!(r#""id":"{plain}""#),
            &format!(r#""id":"{studio}""#),
            1,
        );
        let twice = format!("{before}{twice}");
        assert!(matches!(load(&twice), Err(LoadError::DuplicateId(_))));
        // Without its master a sheet stays as it looks, on none, for good.
        let looks = on.map(|s| doc.sheet(s).unwrap().template.clone());
        let gone = text.replacen(&format!(r#""id":"{studio}""#), r#""id":"h900""#, 1);
        let (back, meta, _) = load_with_notes(&gone).unwrap();
        assert_eq!(back.sheet(on[0]).unwrap().master, None);
        assert_eq!(on.map(|s| back.sheet(s).unwrap().template.clone()), looks);
        assert!(!save(&back, &meta).contains(&format!(r#""master":"{studio}""#)));
        doc.remove_sheet_master(studio);
        assert_eq!(doc.sheet(on[0]).unwrap().template, looks[0]);
    }

    #[test]
    fn a_sheet_whose_copy_differs_is_unlinked() {
        let (doc, [studio, _], on) = with_masters();
        let text = save(&doc, &Metadata::default());
        let link = format!(r#""master":"{studio}""#);
        // (Changed on the sheets alone: an older build never writes the masters.)
        let on_sheets = |from: &str, to: &str, n: usize| {
            let at = text.find(r#""sheets": ["#).unwrap();
            let (before, after) = text.split_at(at);
            let changed = after.replacen(from, to, n);
            assert_ne!(changed, after);
            format!("{before}{changed}")
        };
        let one = on_sheets("Office block", "Changed there", 1);
        let (back, meta, notes) = load_with_notes(&one).unwrap();
        let sheet = |s| back.sheet(s).unwrap();
        assert_eq!(sheet(on[0]).master, None);
        assert_eq!(sheet(on[0]).template().unwrap().name, "Changed there");
        assert_eq!(sheet(on[1]), doc.sheet(on[1]).unwrap());
        assert_eq!(back.sheet_masters(), doc.sheet_masters());
        assert_eq!(
            notes,
            ["Sheet A-101: its title block no longer matched master Studio and is its own now"]
        );
        assert!(meta.carried.0.is_none(), "nothing kept as a newer Drift's");
        assert_eq!(save(&back, &meta).matches(&link).count(), 1);
        let two = on_sheets("Office block", "Changed there", 2);
        let (_, _, notes) = load_with_notes(&two).unwrap();
        assert_eq!(
            notes,
            ["2 sheets' title blocks no longer matched master Studio and are their own now"]
        );
        // The built-in one alone changed.
        let iso = format!(r#""title_block":"{}""#, drift_core::TitleBlock::Iso.key());
        let asme = format!(
            r#""title_block":"{}""#,
            drift_core::TitleBlock::Modern.key()
        );
        let (back, _, notes) = load_with_notes(&on_sheets(&iso, &asme, 1)).unwrap();
        let s = back.sheet(on[2]).unwrap();
        assert_eq!(
            (s.master, s.title_block),
            (None, drift_core::TitleBlock::Modern)
        );
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_revision_row_naming_a_missing_issue_keeps_its_text() {
        let (doc, on, a) = with_issues();
        let text = save(&doc, &Metadata::default());
        let gone = text.replace(&format!(r#","issue":"{a}""#), r#","issue":"j999""#);
        let (back, _, notes) = load_with_notes(&gone).unwrap();
        let row = &back.sheet(on[1]).unwrap().revisions[0];
        assert_eq!((row.rev.as_str(), row.issue), ("A", None));
        assert_eq!(notes.len(), 2, "{notes:?}");
        let bad = text.replace(&format!(r#","issue":"{a}""#), r#","issue":"e1""#);
        assert!(matches!(load(&bad), Err(LoadError::BadId(_))));
    }

    #[test]
    fn the_drawings_revisions_keep_their_order_and_ids() {
        let (mut doc, _, a) = with_issues();
        doc.move_issue(a, 1);
        let text = save(&doc, &Metadata::default());
        let (mut back, _) = load(&text).unwrap();
        assert_eq!(back.issues(), doc.issues());
        assert_eq!(back.issues()[1].0, a);
        let new = back.add_issue(drift_core::Issue::default());
        assert!(doc.issues().iter().all(|(id, _)| *id != new));
        let b = doc.issues()[0].0;
        let twice = text.replacen(&format!(r#"{{"id":"{b}""#), &format!(r#"{{"id":"{a}""#), 1);
        assert!(matches!(load(&twice), Err(LoadError::DuplicateId(_))));
    }

    #[test]
    fn the_project_is_saved_and_older_sheets_share_theirs() {
        use drift_core::{FieldSet, Project, Sheet};
        let mut doc = Document::new();
        doc.set_project(Project {
            name: "Riverside house".into(),
            number: "2026-014".into(),
            client: "Harbour Trust".into(),
            address: "4 Quay Lane".into(),
            company: "Plange Studio".into(),
            fields: FieldSet::Architectural,
            file_names: "{number}".into(),
            custom: Vec::new(),
        });
        let mut sheet = Sheet::new("Ground floor");
        sheet.fields.status = "For permit".into();
        doc.add_sheet(sheet);
        let text = save(&doc, &Metadata::default());
        assert!(text.contains(r#""fields":"architectural""#), "{text}");
        assert!(text.contains(r#""status":"For permit""#), "{text}");
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        // No project: nothing written.
        let plain = save(&Document::new(), &Metadata::default());
        assert!(!plain.contains(r#""project""#));
        // Before v30, a title and company every sheet shares become the project's.
        let old = r#"{
  "format": "drift",
  "version": 29,
  "meta": {"units":"mm"},
  "entities": [],
  "sheets": [
    {"id":"s1","name":"One","paper":"A3","title_block":"modern","fields":{"title":"Plate","company":"Acme","number":"A-101"}},
    {"id":"s2","name":"Two","paper":"A3","title_block":"modern","fields":{"title":"Plate","company":"Other"}}
  ]
}"#;
        let (old, _) = load(old).unwrap();
        assert_eq!(old.project().name, "Plate");
        assert_eq!(old.project().company, "", "the companies differ");
        let sheets: Vec<_> = old.sheets().map(|(_, s)| s.fields.clone()).collect();
        assert!(sheets.iter().all(|f| f.title.is_empty()));
        assert_eq!(sheets[0].company, "Acme");
        assert_eq!(sheets[0].number, "A-101");
        // An unknown field set is refused.
        let bad = text.replace(r#""fields":"architectural""#, r#""fields":"nautical""#);
        assert!(load(&bad).is_err());
    }

    #[test]
    fn a_mark_linked_to_a_missing_view_loads_unlinked() {
        let text = r#"{
  "format": "drift",
  "version": 29,
  "meta": {"units":"mm"},
  "entities": [],
  "annotations": [
    {"type":"section","id":"n1","a":[0.0,0.0],"b":[10.0,0.0],"label":"A","view":"w9"},
    {"type":"elevation","id":"n2","at":[0.0,0.0],"angle":0.0,"label":"1","view":"w3"}
  ],
  "views": [
    {"id":"w3","name":"East","scale":50.0,"center":[0.0,0.0],"size":[100.0,100.0]}
  ]
}"#;
        let (doc, _) = load(text).unwrap();
        let views: Vec<_> = doc.annotations().map(|(_, a)| a.view()).collect();
        assert_eq!(views, [None, Some(drift_core::ViewId(3))]);
    }

    #[test]
    fn a_views_construction_switch_round_trips() {
        let mut doc = Document::new();
        let crop = drift_core::Bounds {
            min: DVec2::ZERO,
            max: DVec2::new(100.0, 50.0),
        };
        let plain = doc.add_view(drift_core::View::new("Plan", crop, 50.0));
        let mut guides = drift_core::View::new("Setting out", crop, 50.0);
        guides.construction = true;
        let guides = doc.add_view(guides);
        let text = save(&doc, &Metadata::default());
        // Written only when shown.
        assert_eq!(text.matches(r#""construction":true"#).count(), 1, "{text}");
        assert!(!text.contains(r#""construction":false"#));
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert!(!loaded.view(plain).unwrap().construction);
        assert!(loaded.view(guides).unwrap().construction);
    }

    #[test]
    fn a_view_from_before_v32_hides_construction() {
        let text = r#"{
  "format": "drift",
  "version": 31,
  "meta": {"units":"mm"},
  "entities": [],
  "views": [
    {"id":"w1","name":"Plan","scale":50.0,"center":[0.0,0.0],"size":[100.0,100.0]}
  ]
}"#;
        let (doc, _) = load(text).unwrap();
        assert!(!doc.view(drift_core::ViewId(1)).unwrap().construction);
    }

    #[test]
    fn a_note_with_its_one_leader_from_before_v24_loads() {
        let text = r#"{
  "format": "drift",
  "version": 23,
  "meta": {"units":"mm"},
  "entities": [
    {"type":"point","id":"e1","at":[0.0,0.0]}
  ],
  "annotations": [
    {"type":"note","id":"n1","text":"Old","at":[5.0,2.0],"leader":{"to":{"point":"e1"},"end":"dot"}}
  ]
}"#;
        let (doc, _) = load(text).unwrap();
        let (_, note) = doc.annotations().next().unwrap();
        let drift_core::Annotation::Note { leaders, at, .. } = note else {
            panic!("a note");
        };
        assert_eq!(leaders.len(), 1);
        assert_eq!(leaders[0].end, drift_core::LeaderEnd::Dot);
        assert!(leaders[0].shoulder);
        assert_eq!(*at, DVec2::new(5.0, 2.0));
        // Saved again, as a list.
        let saved = save(&doc, &Metadata::default());
        assert!(saved.contains(r#""leaders":["#) && !saved.contains(r#""leader":"#));
    }

    #[test]
    fn drafting_round_trips() {
        use drift_core::{
            Anchor, Annotation, ArrowStyle, DimNote, DraftStyle, Fill, FillKind, Hatch, Leader,
            LeaderEnd, OrdinateAxis, Tolerance,
        };
        let mut doc = demo::mounting_plate();
        let curves: Vec<EntityId> = doc
            .iter()
            .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .map(|(id, _)| id)
            .take(4)
            .collect();
        let circle = doc
            .iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. }))
            .map(|(id, _)| id)
            .unwrap();
        let point = doc
            .iter()
            .find(|(_, e)| e.kind.is_point())
            .map(|(id, _)| id)
            .unwrap();
        let mut solid = Fill::new(curves.clone(), DVec2::new(1.5, 2.5), FillKind::Solid);
        solid.opacity = 0.5;
        solid.color = Some(Rgb([10, 20, 30]));
        doc.add_fill(solid);
        let mut hatch = Hatch::new("ANSI31");
        hatch.scale = 2.5;
        hatch.angle = 15.0;
        hatch.origin = DVec2::new(1.0, -2.0);
        hatch.model = true;
        hatch.background = Some(Rgb([255, 255, 200]));
        let mut h = Fill::new(curves.clone(), DVec2::new(3.0, 4.0), FillKind::Hatch(hatch));
        h.weight = Some(LineWeight(35));
        h.divided = true;
        doc.add_fill(h);
        doc.add_annotation(Annotation::Note {
            text: "Deburr all edges\nBreak sharp corners".into(),
            at: DVec2::new(10.0, 20.0),
            leaders: Vec::new(),
            style: Default::default(),
        })
        .unwrap();
        doc.add_annotation(Annotation::Note {
            text: "Edge".into(),
            at: DVec2::new(-5.0, 3.0),
            leaders: vec![Leader {
                to: Anchor::Curve {
                    curve: curves[0],
                    t: 0.25,
                },
                end: LeaderEnd::Dot,
                shape: drift_core::LeaderShape::Straight,
                shoulder: true,
                shoulder_len: drift_core::Leader::SHOULDER,
                size: None,
                attach: drift_core::Attach::Top,
            }],
            style: Default::default(),
        })
        .unwrap();
        doc.add_annotation(Annotation::Note {
            text: "Here".into(),
            at: DVec2::new(1.0, 1.0),
            leaders: vec![
                Leader {
                    to: Anchor::Point(point),
                    end: LeaderEnd::Arrow,
                    shape: drift_core::LeaderShape::Straight,
                    shoulder: true,
                    shoulder_len: drift_core::Leader::SHOULDER,
                    size: None,
                    attach: drift_core::Attach::Top,
                },
                Leader {
                    to: Anchor::Free(DVec2::new(40.0, -2.0)),
                    end: LeaderEnd::OpenArrow,
                    shape: drift_core::LeaderShape::Bent(DVec2::new(3.0, 4.5)),
                    shoulder: false,
                    shoulder_len: drift_core::Leader::SHOULDER,
                    size: None,
                    attach: drift_core::Attach::Top,
                },
                Leader {
                    to: Anchor::Curve {
                        curve: curves[1],
                        t: 0.75,
                    },
                    end: LeaderEnd::None,
                    shape: drift_core::LeaderShape::Curved(-0.3),
                    shoulder: true,
                    shoulder_len: 6.25,
                    size: None,
                    attach: drift_core::Attach::Top,
                },
            ],
            style: drift_core::NoteStyle {
                align: drift_core::TextAlign::Center,
                wrap: Some(42.5),
                frame: drift_core::NoteFrame::Rounded,
                mask: true,
                bold: true,
                italic: true,
                height: Some(3.5),
                font: Some(drift_core::TextFont::System("Arial".into())),
                underline: true,
                spacing: Some(1.5),
                list: drift_core::NoteList::Bullets,
                angle: 30.0,
                runs: vec![drift_core::NoteRun {
                    at: 0,
                    len: 1,
                    bold: Some(false),
                    ..Default::default()
                }],
            },
        })
        .unwrap();
        doc.add_annotation(Annotation::CentreMark { curve: circle })
            .unwrap();
        doc.add_annotation(Annotation::Centreline {
            a: curves[0],
            b: curves[2],
        })
        .unwrap();
        doc.add_annotation(Annotation::HoleCallout {
            curve: circle,
            at: DVec2::new(8.0, 8.0),
            suffix: "THRU".into(),
        })
        .unwrap();
        doc.add_annotation(Annotation::ChamferCallout {
            line: curves[1],
            at: DVec2::new(4.0, -4.0),
        })
        .unwrap();
        doc.add_annotation(Annotation::Ordinate {
            origin: point,
            point,
            axis: OrdinateAxis::Y,
            at: -12.5,
        })
        .unwrap();
        let dims: Vec<ConstraintId> = doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .map(|(id, _)| id)
            .take(4)
            .collect();
        let tolerances = [
            Tolerance::Symmetric(0.05),
            Tolerance::Deviation {
                upper: 0.1,
                lower: 0.02,
            },
            Tolerance::Limits {
                upper: 0.2,
                lower: 0.0,
            },
            Tolerance::Fit("H7".into()),
        ];
        for (k, (id, t)) in dims.iter().zip(tolerances).enumerate() {
            doc.set_dim_note(
                *id,
                Some(DimNote {
                    prefix: "4×".into(),
                    suffix: "THRU".into(),
                    tolerance: t,
                    above: if k == 2 {
                        "CLEAR".into()
                    } else {
                        String::new()
                    },
                    // A line under one, text instead of the value on another.
                    below: if k == 0 {
                        "TO FACE OF STUD".into()
                    } else {
                        String::new()
                    },
                    text: if k == 1 { "EQ".into() } else { String::new() },
                }),
            );
        }
        // One hidden on the canvas, one left off sheets.
        doc.set_shown(
            drift_core::AnnotationRef::Dimension(dims[0]),
            drift_core::Shown {
                canvas: false,
                sheets: true,
            },
        );
        doc.set_shown(
            drift_core::AnnotationRef::Dimension(dims[1]),
            drift_core::Shown {
                canvas: true,
                sheets: false,
            },
        );
        let mut style = DraftStyle::asme();
        style.arrow = ArrowStyle::Tick;
        style.alt_units = Some(LengthFormat::Millimetre);
        style.scale = 50.0;
        style.color = Some(drift_core::Rgb([0x20, 0xa0, 0xff]));
        doc.set_draft_style(style);
        // One dimension with settings of its own: bigger text, open arrows, no dual units
        // (though the drawing has them) and its own colour.
        doc.set_style_override(
            drift_core::AnnotationRef::Dimension(dims[2]),
            drift_core::StyleOverride {
                text_height: Some(5.0),
                arrow: Some(ArrowStyle::Open),
                leading_zero: Some(false),
                alt_units: Some(None),
                color: Some(Some(drift_core::Rgb([0xc0, 0x30, 0x30]))),
                ..Default::default()
            },
        );
        doc.set_custom_patterns("*MINE, Mine\n0, 0,0, 0,2\n".into());
        doc.set_logo(
            r##"<svg viewBox="0 0 4 2"><rect width="4" height="2" fill="#f60"/></svg>"##.into(),
        );
        let mut sheet = drift_core::Sheet::new("Plate");
        sheet.paper = drift_core::PaperSize::Custom(500.0, 350.0);
        sheet.portrait = true;
        let crop = |min: [f64; 2], max: [f64; 2]| drift_core::Bounds {
            min: DVec2::from_array(min),
            max: DVec2::from_array(max),
        };
        let plan = doc.add_view(drift_core::View::new(
            "Plan",
            crop([-200.0, -300.0], [320.0, 380.0]),
            2.5,
        ));
        let mut detail_view =
            drift_core::View::new("Detail A", crop([-18.0, -14.5], [42.0, 30.5]), 0.5);
        detail_view.crop_visible = false;
        let detail_id = doc.add_view(detail_view);
        sheet
            .viewports
            .push(drift_core::Viewport::new(plan, DVec2::new(180.0, 250.0)));
        let mut port = drift_core::Viewport::new(detail_id, DVec2::new(400.0, 250.0));
        port.title = true;
        port.border = true;
        sheet.viewports.push(port);
        sheet.title_block = drift_core::TitleBlock::Ansi;
        sheet.colours = drift_core::SheetColours::BlackWhite;
        sheet.fields.title = "Mounting plate".into();
        sheet.fields.number = "DR-001".into();
        sheet.revisions.push(drift_core::Revision {
            rev: "A".into(),
            date: "2026-10-08".into(),
            description: "First issue".into(),
            by: "CP".into(),
            issue: None,
        });
        doc.add_sheet(sheet);
        let mut detail = drift_core::Sheet::new("Detail");
        detail.colours = drift_core::SheetColours::Greyscale;
        let mut bare = drift_core::View::new("Bare", crop([0.0, 0.0], [100.0, 50.0]), 1.0);
        bare.dimensions = false;
        bare.notes = false;
        let bare = doc.add_view(bare);
        detail
            .viewports
            .push(drift_core::Viewport::new(bare, DVec2::new(100.0, 100.0)));
        // A view can be on several sheets.
        detail.viewports.push(drift_core::Viewport::new(
            detail_id,
            DVec2::new(300.0, 150.0),
        ));
        doc.add_sheet(detail);
        // And on none.
        doc.add_view(drift_core::View::new(
            "Key plan",
            crop([0.0, 0.0], [10.0, 10.0]),
            200.0,
        ));
        doc.add_annotation(drift_core::Annotation::Section {
            set: Default::default(),
            via: Vec::new(),
            a: DVec2::new(-50.0, 0.0),
            b: DVec2::new(50.0, 0.0),
            label: "A".into(),
            sheet: String::new(),
            flip: true,
            view: Some(detail_id),
        })
        .unwrap();
        doc.add_annotation(drift_core::Annotation::Elevation {
            set: Default::default(),
            more: Vec::new(),
            at: DVec2::new(0.0, -60.0),
            angle: 90.0,
            label: "1".into(),
            sheet: "A-201".into(),
            view: None,
        })
        .unwrap();
        let chair = doc.add_block(drift_core::Block {
            name: "Chair".into(),
            profile: true,
            fills: vec![drift_core::Fill::new(
                Vec::new(),
                DVec2::new(0.0, 50.0),
                drift_core::FillKind::Hatch(drift_core::Hatch {
                    angle: 30.0,
                    origin: DVec2::new(5.0, 0.0),
                    ..drift_core::Hatch::new("AR-BRSTD")
                }),
            )],
            items: vec![
                drift_core::BlockItem {
                    hidden: false,
                    under: false,
                    shape: drift_core::Shape::Line {
                        a: DVec2::new(-200.0, 0.0),
                        b: DVec2::new(200.0, 0.0),
                    },
                    style: LineKind::Solid,
                    appearance: Appearance::default(),
                },
                drift_core::BlockItem {
                    hidden: false,
                    under: false,
                    shape: drift_core::Shape::Arc {
                        center: DVec2::ZERO,
                        radius: 200.0,
                        start: 0.0,
                        sweep: std::f64::consts::PI,
                    },
                    style: LineKind::Center,
                    appearance: Appearance {
                        color: Some(Rgb([1, 2, 3])),
                        weight: Some(LineWeight(35)),
                        line_type: Some(LineType::Dashed),
                    },
                },
            ],
            ..Default::default()
        });
        let mut placed = drift_core::Instance::new(chair, DVec2::new(500.0, 250.0));
        placed.angle = 37.5;
        placed.scale = 1.25;
        placed.mirror = true;
        doc.add_instance(placed).unwrap();
        doc.add_instance(drift_core::Instance::new(chair, DVec2::ZERO))
            .unwrap();
        doc.add_group(drift_core::Group {
            name: "Edges".into(),
            members: curves.iter().copied().take(2).collect(),
        })
        .unwrap();
        // A shape drawn as one, with its fill.
        let shape = doc
            .add_path(drift_core::Path {
                curves: curves.iter().copied().skip(2).take(2).collect(),
                closed: true,
            })
            .unwrap();
        let mut shaped = drift_core::Fill::new(
            Vec::new(),
            DVec2::new(1.0, 2.0),
            drift_core::FillKind::Solid,
        );
        shaped.path = Some(shape);
        doc.add_fill(shaped);
        // An ellipse and part of it, with every point exactly where adding them puts them.
        let [ec, em, en, es, ee] = [
            DVec2::new(300.0, 0.0),
            DVec2::new(340.0, 0.0),
            DVec2::new(300.0, 10.0),
            DVec2::new(300.0, -10.0),
            DVec2::new(260.0, 0.0),
        ]
        .map(|p| doc.add_point(p));
        doc.add_ellipse(ec, em, en).unwrap();
        doc.add_ellipse_arc(ec, em, en, es, ee).unwrap();
        // Two curves meeting at a smooth point.
        let [b0, b1, b2, b3, b4, b5, b6] = [
            (400.0, 0.0),
            (410.0, 10.0),
            (420.0, 10.0),
            (430.0, 0.0),
            (440.0, -10.0),
            (450.0, -10.0),
            (460.0, 0.0),
        ]
        .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        doc.add_bezier(b0, b1, b2, b3).unwrap();
        doc.add_bezier(b3, b4, b5, b6).unwrap();
        doc.add_constraint(Constraint::Smooth {
            point: b3,
            a: b2,
            b: b4,
        })
        .unwrap();
        let mut plan = drift_core::Underlay::new(
            "Plan",
            "plan.pdf, page 2",
            vec![
                drift_core::RefPrim::Line(DVec2::new(0.1, 0.2), DVec2::new(300.5, 0.2)),
                drift_core::RefPrim::Polyline(vec![
                    DVec2::new(0.0, 0.0),
                    DVec2::new(10.0, 0.0),
                    DVec2::new(10.0, 7.25),
                ]),
                drift_core::RefPrim::Circle {
                    center: DVec2::new(50.0, 50.0),
                    radius: 12.5,
                },
                drift_core::RefPrim::Arc {
                    center: DVec2::new(80.0, 20.0),
                    radius: 30.0,
                    start: 0.0,
                    sweep: std::f64::consts::FRAC_PI_2,
                },
            ],
        );
        plan.at = DVec2::new(-1000.0, 250.0);
        plan.scale = 17.6389;
        plan.angle = 12.0;
        plan.color = Some(Rgb([90, 120, 200]));
        plan.opacity = 0.45;
        plan.snap = false;
        plan.locked = true;
        doc.add_underlay(plan);
        // A survey with a picture only (two pixels, one half see-through).
        let mut survey = drift_core::Underlay::new("Survey", "", Vec::new());
        survey.images = std::sync::Arc::new(vec![drift_core::UnderlayImage {
            width: 2,
            height: 1,
            rgba: std::sync::Arc::new(vec![255, 0, 0, 255, 0, 0, 255, 128]),
            at: DVec2::new(0.0, 10.0),
            across: DVec2::new(20.0, 0.0),
            down: DVec2::new(0.0, -10.0),
            jpeg: None,
        }]);
        // Placed in the stack, on a layer among its fills.
        survey.layer = Some(LayerId::DEFAULT);
        survey.order = 3;
        doc.add_underlay(survey);
        // A curve with a place of its own in the stack.
        let first_curve = doc
            .iter()
            .find(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .unwrap();
        doc.set_order(first_curve, Some(-2)).unwrap();
        let mut sign = drift_core::SketchText::new("EXIT → 2", DVec2::new(5.0, -40.0), 12.5);
        sign.angle = 15.0;
        sign.font = drift_core::TextFont::Mono;
        sign.appearance.color = Some(Rgb([200, 10, 10]));
        doc.add_text(sign);
        doc.add_text(drift_core::SketchText::new("A", DVec2::ZERO, 3.0));

        let text = save(&doc, &Metadata::default());
        assert!(text.contains(&format!("\"version\": {FORMAT_VERSION}")));
        assert!(text.contains(r#""layer":"l0","order":3"#), "{text}");
        assert!(
            text.contains(&format!(
                r#""stack": [
    {{"id":"{first_curve}","order":-2}}"#
            )),
            "{text}"
        );
        // A fill an edit divided keeps its mark.
        assert!(text.contains(r#""divided":true"#), "{text}");
        // A mark points at its view.
        assert!(text.contains(r#""flip":true,"view":"w"#), "{text}");
        assert!(text.contains(r#""styles": ["#) && text.contains(r#""alt_units":"none""#));
        // Views are the model's; sheets place them.
        assert!(text.contains(r#""views": ["#) && text.contains(r#""crop":false"#));
        assert!(text.contains(r#""viewports":[{"view":"w"#), "{text}");
        assert!(
            text.contains(r#"{"a":[80.0,20.0,30.0,0.0,90.0]}"#),
            "{text}"
        );
        assert!(text.contains(r#""below":"TO FACE OF STUD""#) && text.contains(r#""text":"EQ""#));
        assert!(text.contains(r#""shown": ["#) && text.contains(r#""canvas":false"#));
        assert!(
            text.contains(
                r#""images":[{"at":[0.0,10.0],"across":[20.0,0.0],"down":[0.0,-10.0],"png":"iVBOR"#
            ),
            "{text}"
        );
        let (loaded, _) = load(&text).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(save(&loaded, &Metadata::default()), text);
        // Defaults stay out of the file.
        let plain = save(&demo::mounting_plate(), &Metadata::default());
        for absent in [
            "drafting",
            "fills",
            "annotations",
            "\"tol\"",
            "sheets",
            "views",
            "groups",
            "paths",
            "blocks",
            "instances",
            "underlays",
            "texts",
        ] {
            assert!(!plain.contains(absent), "{absent}");
        }
    }
}

#[cfg(test)]
mod detail_view_tests {
    use drift_core::{Bounds, DVec2, Detail, Document, View};

    #[test]
    fn detail_views_round_trip_and_lose_a_missing_parent() {
        let crop = Bounds {
            min: DVec2::ZERO,
            max: DVec2::splat(100.0),
        };
        let mut doc = Document::new();
        let plan = doc.add_view(View::new("Plan", crop, 10.0));
        let mut v = View::new("Detail A", crop, 5.0);
        v.detail = Some(Detail::new(plan, "A"));
        let id = doc.add_view(v.clone());
        let text = crate::save(&doc, &crate::Metadata::default());
        let read = crate::load(&text).unwrap().0;
        assert_eq!(read.view(id), Some(&v));
        // A rectangle keeps its shape.
        let mut wide = v.clone();
        wide.size = DVec2::new(100.0, 40.0);
        if let Some(d) = &mut wide.detail {
            d.shape = drift_core::DetailShape::Rectangle;
        }
        doc.set_view(id, wide.clone());
        let again = crate::load(&crate::save(&doc, &crate::Metadata::default())).unwrap();
        assert_eq!(again.0.view(id), Some(&wide));
        // An older build deleted the parent and reshaped the crop, keeping `detail`.
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        for view in json["views"].as_array_mut().unwrap() {
            if view["id"] == id.to_string() {
                view["size"] = serde_json::json!([100.0, 40.0]);
                view["detail"]["parent"] = "w999".into();
            }
        }
        let read = crate::load(&json.to_string()).unwrap().0;
        let got = read.view(id).unwrap();
        assert_eq!(got.size, DVec2::splat(40.0));
        assert_eq!(got.detail.as_ref().unwrap().parent, None);
    }

    #[test]
    fn mark_style_round_trips_and_old_files_get_the_solid_teardrop() {
        use drift_core::{DraftStyle, MarkStyle};
        let meta = crate::Metadata::default();
        // The default style writes no drafting record at all, as before.
        let plain = Document::new();
        assert_eq!(plain.draft_style().mark, MarkStyle::Solid);
        let text = crate::save(&plain, &meta);
        assert!(!text.contains("\"drafting\""), "{text}");
        // Each style reads back as written; the default one isn't written.
        for mark in MarkStyle::ALL {
            let mut doc = Document::new();
            doc.set_draft_style(DraftStyle {
                mark,
                scale: 20.0,
                ..DraftStyle::default()
            });
            let text = crate::save(&doc, &meta);
            assert_eq!(
                text.contains("\"mark\""),
                mark != MarkStyle::Solid,
                "{mark:?}: {text}"
            );
            let read = crate::load(&text).unwrap().0;
            assert_eq!(read.draft_style().mark, mark);
            assert_eq!(read.draft_style(), doc.draft_style());
        }
        // A file from before the setting (a drafting record without `mark`) gets the solid
        // teardrop, as does a value this build doesn't know.
        let mut doc = Document::new();
        doc.set_draft_style(DraftStyle {
            mark: MarkStyle::Ring,
            scale: 20.0,
            ..DraftStyle::default()
        });
        let mut json: serde_json::Value = serde_json::from_str(&crate::save(&doc, &meta)).unwrap();
        assert_eq!(json["drafting"]["mark"], "ring");
        json["drafting"]["mark"] = "hexagon".into();
        let read = crate::load(&json.to_string()).unwrap().0;
        assert_eq!(read.draft_style().mark, MarkStyle::Solid);
        json["drafting"].as_object_mut().unwrap().remove("mark");
        let read = crate::load(&json.to_string()).unwrap().0;
        assert_eq!(read.draft_style().mark, MarkStyle::Solid);
        assert_eq!(read.draft_style().scale, 20.0);
    }
}
