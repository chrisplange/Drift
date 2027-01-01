//! Interactive tools as small state machines over [`Editor`].
//!
//! Tools receive pointer input already converted to world space and snapped, so they are
//! independent of the UI toolkit and can be tested by feeding them events.

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use drift_core::{
    Bounds, Constraint, ConstraintId, DVec2, Emphasis, EntityId, EntityKind, Shape, SketchItem,
    arc_shape,
};
use drift_solver::Param;

// Typed angles go through `exact_rotor`: exact for multiples of 90°, where `cos`/`sin` would
// leave ~1e-16 residue that the solver would then spread onto already-placed points.
use drift_core::blocks::exact_rotor;

use crate::editor::{Anchor, EditError, Editor, Guide, GuideKind, Pointer};

#[cfg(test)]
mod active_pick_tests;
mod align;
mod annotate;
mod arc;
mod array;
mod base_point;
mod circle;
pub mod corners;
#[cfg(test)]
mod cross_layer_tests;
#[cfg(test)]
mod ctrl_box_tests;
mod curve_ops;
mod dimension;
mod ellipse;
mod fill;
#[cfg(test)]
mod fillet_drag_tests;
#[cfg(test)]
mod lasso_tests;
mod line;
mod local_axes;
#[cfg(test)]
mod local_axes_tests;
mod measure;
#[cfg(test)]
mod mirror_tests;
mod offset_mirror;
#[cfg(test)]
mod once_click_tests;
mod opening;
#[cfg(test)]
mod opening_tests;
mod pen;
#[cfg(test)]
mod pick_chain_tests;
#[cfg(test)]
mod pick_cycle_tests;
mod picking;
mod picture;
mod place_block;
mod point;
mod polygon;
mod rectangle;
#[cfg(test)]
mod relation_motion_tests;
mod room;
mod rotate;
mod scale;
#[cfg(test)]
mod scale_tests;
mod select;
mod slot;
mod sweep;
#[cfg(test)]
mod sweep_tests;
mod tangent_arc;
#[cfg(test)]
mod tests;
mod text;
mod three_point_arc;
mod underlay;
pub mod view;

pub(crate) use annotate::leader_target_seen;
mod wall;
#[cfg(test)]
mod wall_snap_tests;
#[cfg(test)]
mod wall_tests;
#[cfg(test)]
mod wall_turn_tests;

pub use self::{
    align::AlignTool,
    annotate::{
        CalloutTool, CentreMarkTool, ElevationTool, GridTool, NoteTool, OrdinateTool, SectionTool,
        SpotTool,
    },
    array::ArrayTool,
    base_point::BasePointTool,
    corners::{ChamferTool, FilletTool},
    curve_ops::{ExtendTool, SplitTool, TrimTool},
    fill::FillTool,
    offset_mirror::{MirrorTool, OffsetTool},
    opening::OpeningTool,
    pen::PenTool,
    picture::PictureTool,
    place_block::BlockTool,
    polygon::PolygonTool,
    room::RoomTool,
    slot::{SlotMode, SlotTool},
    sweep::SweepTool,
    text::TextTool,
    underlay::{UnderlayMode, UnderlayTool},
    view::ViewTool,
    wall::WallTool,
};
pub use self::{
    arc::ArcTool,
    circle::CircleTool,
    dimension::DimensionTool,
    ellipse::EllipseTool,
    line::LineTool,
    measure::MeasureTool,
    point::PointTool,
    rectangle::RectangleTool,
    select::SelectTool,
    tangent_arc::{ArcMode, TangentArcTool},
    three_point_arc::ThreePointArcTool,
};
use local_axes::DrawLock;
pub use local_axes::{BaseAxes, CoordinateBase, GLOBAL};

pub(crate) use self::picking::Pick;

/// A plain Select click at `p` on an annotation (a dimension, relation or note): whether it
/// goes on to the next of what is under the pointer there, which the select tool then picks
/// with the click, rather than picking the annotation (click again to pick the next; see
/// [`crate::pick_cycle`]).
pub fn click_past_annotation(ed: &mut Editor, p: &Pointer) -> bool {
    match picking::cycle_step(ed, p, 1) {
        picking::Step::Lead => false,
        picking::Step::Tool(pick) => {
            ed.pick_cycle.hand(pick);
            true
        }
    }
}

/// Whether a point the select tool could pick is under the pointer: a point there comes
/// before a dimension's extension line running near it (#533).
pub fn point_under(ed: &Editor, p: &Pointer) -> bool {
    picking::pick_target_with(ed, p, ed.prefs.pick_filter)
        .and_then(|t| match t {
            picking::Target::Entity(id) => ed.doc.get(id),
            picking::Target::Midpoint(_) => None,
        })
        .is_some_and(|e| e.kind.is_point())
}

/// The geometry under the pointer that a temporary dimension's far end can measure to: a
/// point, or a line (picked at its middle, the line).
pub fn reference_at(ed: &Editor, p: &Pointer) -> Option<EntityId> {
    picking::pick_target_with(ed, p, crate::editor::PickFilter::ALL).map(|t| match t {
        picking::Target::Entity(id) | picking::Target::Midpoint(id) => id,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Add to the selection.
    pub shift: bool,
    /// Toggle in the selection (Ctrl, or Cmd on macOS).
    pub command: bool,
    /// Alt (Option on macOS): place freely, or the Fill tool's eyedropper.
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The pointer moved (or the frame was redrawn) with no button action.
    Hover(Pointer),
    Click(Pointer, Modifiers),
    DoubleClick(Pointer),
    /// A primary-button drag began. The pointer is at the press position.
    DragStart(Pointer, Modifiers),
    Drag(Pointer),
    DragEnd(Pointer, Modifiers),
    /// Finish the current operation (right click or Enter).
    Finish,
}

/// What the overlay should draw for the tool, beyond its preview geometry.
#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    /// The area a click with the Room tool would take.
    Room {
        at: DVec2,
    },
    /// The edge the Align tool lines things up with: it stays.
    Stays {
        edge: [DVec2; 2],
    },
    SelectionBox {
        rect: Bounds,
        crossing: bool,
    },
    /// A selection lasso being drawn: its points (it closes from the last back to the
    /// first), and whether it is a crossing lasso.
    SelectionLasso {
        points: Vec<DVec2>,
        crossing: bool,
    },
    /// A modal move: the base point and where it has been moved to (`None` while the user is
    /// picking a new base point).
    Move {
        base: DVec2,
        to: Option<DVec2>,
    },
    /// A modal rotate: the pivot, the reference direction's point, and the angle so far
    /// (`None` while a new pivot or the reference is being picked); the pointer, whether the
    /// reference point is being picked, and whether `from` is a picked reference point
    /// (#695).
    Rotate {
        pivot: DVec2,
        from: DVec2,
        degrees: Option<f64>,
        pointer: DVec2,
        picking_reference: bool,
        referenced: bool,
    },
    /// The Scale command: the base point, the pointer, a reference's length (from its first
    /// point to its second: to the pointer while the second is picked, and while the pointer
    /// sets the new length), and the factor (none while a point is picked).
    Scale {
        base: DVec2,
        pointer: DVec2,
        reference: Option<(DVec2, DVec2)>,
        factor: Option<f64>,
    },
    /// Highlight the closed area around a point (the Fill tool's preview).
    Region {
        at: DVec2,
    },
}

/// Keys that tools can claim (Blender-style modal keys). Unclaimed keys keep their global
/// meaning (e.g. R picks the rectangle tool).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKey {
    /// Lock to the X axis.
    X,
    /// Lock to the Y axis.
    Y,
    /// Grab: move the selection.
    G,
    /// Pick the base point of a move (or the pivot of a rotate).
    B,
    /// Rotate the selection.
    R,
    /// Space: the other side (a wall's face).
    Space,
    /// The tool's key pressed again (W: straight or arc walls).
    Again,
    /// A mid-run: an arc next.
    ArcNext,
    /// L mid-run: a straight segment next.
    LineNext,
    /// Start scaling the selection (the Scale command; no key of its own).
    Scale,
    /// Backspace: take back the last step.
    Backspace,
    /// Tab: the next of what is under the pointer.
    Next,
    /// Only parallel, or flush (Align).
    P,
}

impl ToolKey {
    /// The axis the key locks to.
    fn axis(self) -> Option<Axis> {
        match self {
            Self::X => Some(Axis::X),
            Self::Y => Some(Axis::Y),
            _ => None,
        }
    }
}

/// The axis a move or the segment being drawn is locked to (Blender-style X / Y keys): the global
/// one, or the coordinate base's ([`Tool::axis_dirs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

impl Axis {
    pub fn dir(self) -> DVec2 {
        match self {
            Axis::X => DVec2::X,
            Axis::Y => DVec2::Y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Line,
    Pen,
    Rectangle,
    Polygon,
    Circle,
    Ellipse,
    EllipseArc,
    /// Centre-point arc.
    Arc,
    ThreePointArc,
    TangentArc,
    Slot,
    /// Walls: a centreline drawn as a wall of a thickness, joined to the walls it meets.
    Wall,
    /// Trim run along a path: casing, baseboard, rails, crown.
    Sweep,
    Point,
    Text,
    Block,
    /// Doors, windows and openings hosted in walls.
    Opening,
    Dimension,
    Ordinate,
    Note,
    Callout,
    CentreMark,
    /// A section's cutting line, with a flag at each end.
    Section,
    /// An elevation's flag.
    Elevation,
    /// A grid line: a centre line with its name in a bubble.
    Grid,
    /// The height, the coordinates or the slope of what is clicked.
    Spot,
    /// A view of the model: its crop.
    View,
    /// Measure distances, angles and areas without adding anything (#694).
    Measure,
    Fill,
    Trim,
    Extend,
    Split,
    Fillet,
    Chamfer,
    Offset,
    Mirror,
    /// Line edges up with an edge that stays, leaving no relation.
    Align,
    /// Set an underlay's scale from two points and a known distance (from the Layers tab).
    Calibrate,
    /// Move an underlay by two points (from the Layers tab).
    MoveUnderlay,
    /// Place a picture chosen from a file or dropped (Insert picture…).
    PlacePicture,
    /// Cut a picture to a rectangle by two corners (from the Layers tab).
    CropPicture,
    /// Pick a block's base point (Set base point, or Make block).
    BasePoint,
    /// Name an area.
    Room,
    /// Set an array out on the canvas (from the Array section, or a drag of its handles).
    Array,
}

impl ToolKind {
    pub const ALL: [ToolKind; 39] = [
        ToolKind::Select,
        ToolKind::Line,
        ToolKind::Pen,
        ToolKind::Rectangle,
        ToolKind::Polygon,
        ToolKind::Circle,
        ToolKind::Ellipse,
        ToolKind::EllipseArc,
        ToolKind::ThreePointArc,
        ToolKind::TangentArc,
        ToolKind::Arc,
        ToolKind::Slot,
        ToolKind::Wall,
        ToolKind::Sweep,
        ToolKind::Point,
        ToolKind::Text,
        ToolKind::Block,
        ToolKind::Opening,
        ToolKind::Room,
        ToolKind::Dimension,
        ToolKind::Ordinate,
        ToolKind::Spot,
        ToolKind::Note,
        ToolKind::Callout,
        ToolKind::CentreMark,
        ToolKind::Section,
        ToolKind::Elevation,
        ToolKind::Grid,
        ToolKind::View,
        ToolKind::Measure,
        ToolKind::Fill,
        ToolKind::Trim,
        ToolKind::Extend,
        ToolKind::Split,
        ToolKind::Fillet,
        ToolKind::Chamfer,
        ToolKind::Offset,
        ToolKind::Mirror,
        ToolKind::Align,
    ];

    /// The circle tools, in the order pressing C cycles through them.
    pub const CIRCLES: [ToolKind; 3] = [ToolKind::Circle, ToolKind::Ellipse, ToolKind::EllipseArc];

    /// Whether the tool draws curves (which can be drawn as construction geometry).
    pub fn draws_curves(self) -> bool {
        matches!(
            self,
            ToolKind::Line
                | ToolKind::Pen
                | ToolKind::Rectangle
                | ToolKind::Polygon
                | ToolKind::Circle
                | ToolKind::Ellipse
                | ToolKind::EllipseArc
                | ToolKind::Arc
                | ToolKind::ThreePointArc
                | ToolKind::TangentArc
                | ToolKind::Slot
        )
    }

    /// The arc tools, in the order pressing A cycles through them.
    pub const ARCS: [ToolKind; 3] = [ToolKind::ThreePointArc, ToolKind::TangentArc, ToolKind::Arc];

    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Select => "Select",
            ToolKind::Line => "Line",
            ToolKind::Pen => "Pen",
            ToolKind::Rectangle => "Rectangle",
            ToolKind::Polygon => "Polygon",
            ToolKind::Slot => "Slot",
            ToolKind::Wall => "Wall",
            ToolKind::Sweep => "Sweep",
            ToolKind::Circle => "Circle",
            ToolKind::Ellipse => "Ellipse",
            ToolKind::EllipseArc => "Partial ellipse",
            ToolKind::Arc => "Center arc",
            ToolKind::ThreePointArc => "3-point arc",
            ToolKind::TangentArc => "Tangent arc",
            ToolKind::Point => "Point",
            ToolKind::Text => "Text",
            ToolKind::Block => "Place block",
            ToolKind::Opening => "Opening",
            ToolKind::Room => "Room",
            ToolKind::Dimension => "Dimension",
            ToolKind::Fill => "Fill / hatch",
            ToolKind::Ordinate => "Ordinate",
            ToolKind::Note => "Note",
            ToolKind::Callout => "Callout",
            ToolKind::CentreMark => "Center mark",
            ToolKind::Section => "Section mark",
            ToolKind::Elevation => "Elevation mark",
            ToolKind::Grid => "Grid line",
            ToolKind::Spot => "Level or spot",
            ToolKind::View => "View",
            ToolKind::Measure => "Measure",
            ToolKind::Trim => "Trim",
            ToolKind::Extend => "Extend",
            ToolKind::Split => "Split",
            ToolKind::Fillet => "Fillet",
            ToolKind::Chamfer => "Chamfer",
            ToolKind::Offset => "Offset",
            ToolKind::Mirror => "Mirror",
            ToolKind::Align => "Align",
            ToolKind::Calibrate => "Calibrate underlay",
            ToolKind::MoveUnderlay => "Move underlay",
            ToolKind::PlacePicture => "Place picture",
            ToolKind::CropPicture => "Crop picture",
            ToolKind::BasePoint => "Base point",
            ToolKind::Array => "Array",
        }
    }

    /// One line on what the tool does, for tooltips.
    pub fn description(self) -> &'static str {
        match self {
            ToolKind::Select => "Pick, drag and box-select geometry; G moves the selection",
            ToolKind::Line => "Draw connected lines; type a length, X / Y lock an axis",
            ToolKind::Pen => {
                "Curves: click for corners, drag for smooth points (Alt breaks the handle)"
            }
            ToolKind::Rectangle => "Two opposite corners, or type the width and height",
            ToolKind::Polygon => {
                "Regular polygon: centre, then a corner. Tab types sides; X: inscribed / circumscribed"
            }
            ToolKind::Slot => "Straight, centre or arc slot (press U again to switch), then width",
            ToolKind::Wall => {
                "Walls along a centreline: they join the walls they meet. W again: arcs; Space: \
                 orientation"
            }
            ToolKind::Sweep => {
                "Trim along a path: casing, baseboard, chair rail, crown, with its miters. \
                 Shift+W again: arcs, or pick a path"
            }
            ToolKind::Circle => "Centre, then a point on the circle (or type the diameter)",
            ToolKind::Ellipse => "Centre, one axis end, then the other axis (C again: partial)",
            ToolKind::EllipseArc => "An ellipse's centre and axes, then where it starts and ends",
            ToolKind::Arc => "Centre, start, then end",
            ToolKind::ThreePointArc => {
                "Start, end, then a point on the arc. Press A again for other arc types"
            }
            ToolKind::TangentArc => "Continues tangent from the end of a line, arc or curve",
            ToolKind::Point => "A sketch point, for reference or construction",
            ToolKind::Text => "A line of text drawn as outlines, convertible to curves",
            ToolKind::Block => "Place copies of a block from the Blocks tab; R turns, X mirrors",
            ToolKind::Opening => {
                "Doors, windows and openings in walls: hover a wall, click to place. Space: the \
                 way it opens; type the offset, Tab: width"
            }
            ToolKind::Room => "Name an area walls or lines enclose: click inside it",
            ToolKind::Dimension => "Click geometry, then place the label: the type follows",
            ToolKind::Fill => "Fill or hatch a closed area: click inside it",
            ToolKind::Ordinate => "X or Y distances from an origin point, in rows",
            ToolKind::Note => "Text, with a leader if you start on geometry",
            ToolKind::Callout => "Hole (4× Ø6 THRU) and chamfer (2 × 45°) callouts",
            ToolKind::CentreMark => "Center marks on circles; centre lines between features",
            ToolKind::Section => "A section's cutting line, with a lettered flag at each end",
            ToolKind::Elevation => "A numbered flag pointing the way an elevation looks",
            ToolKind::Spot => "A height above a datum, a point's coordinates or a line's slope",
            ToolKind::Grid => "A center line with its name in a bubble: A, B, … or 1, 2, …",
            ToolKind::View => "Drag a crop of the model: a named view at a scale, for sheets",
            ToolKind::Measure => {
                "Distance, angle and area between picks, shown and copied: nothing is added"
            }
            ToolKind::Trim => "Remove a piece up to the curves that cut it; drag to trim several",
            ToolKind::Extend => "Lengthen a line or arc to the next curve",
            ToolKind::Split => "Cut a curve in two at a point (a circle or ellipse into halves)",
            ToolKind::Fillet => "Round the corner where two lines meet",
            ToolKind::Chamfer => "Cut the corner where two lines meet",
            ToolKind::Offset => "A parallel copy of a curve and the curves connected to it",
            ToolKind::Mirror => {
                "Mirror the selection about a line (kept symmetric) or two clicked points"
            }
            ToolKind::Align => {
                "Click an edge that stays, then edges to put flush with it or parallel: nothing \
                 is left relating them"
            }
            ToolKind::Calibrate => {
                "Two points on the underlay, then the real distance between them"
            }
            ToolKind::MoveUnderlay => "A point on the underlay, then where it goes",
            ToolKind::PlacePicture => "A corner of the picture, then the opposite one or its width",
            ToolKind::CropPicture => "Two opposite corners of the part of the picture to keep",
            ToolKind::BasePoint => "Click the block's base point; Enter keeps the centre",
            ToolKind::Array => "Set an array's spacing, length or center on the canvas",
        }
    }

    /// The first tool of the cycle a key steps through: the circle for the ellipses, the
    /// 3-point arc for the other arcs, the fillet for the chamfer.
    pub fn cycle_head(self) -> ToolKind {
        match self {
            ToolKind::Ellipse | ToolKind::EllipseArc => ToolKind::Circle,
            ToolKind::TangentArc | ToolKind::Arc => ToolKind::ThreePointArc,
            ToolKind::Chamfer => ToolKind::Fillet,
            other => other,
        }
    }

    pub fn create(self) -> Box<dyn Tool> {
        match self {
            ToolKind::Select => Box::<SelectTool>::default(),
            ToolKind::Line => Box::<LineTool>::default(),
            ToolKind::Pen => Box::<PenTool>::default(),
            ToolKind::Rectangle => Box::<RectangleTool>::default(),
            ToolKind::Polygon => Box::<PolygonTool>::default(),
            ToolKind::Slot => Box::<SlotTool>::default(),
            ToolKind::Wall => Box::<WallTool>::default(),
            ToolKind::Sweep => Box::<SweepTool>::default(),
            ToolKind::Circle => Box::<CircleTool>::default(),
            ToolKind::Ellipse => Box::<EllipseTool>::default(),
            ToolKind::EllipseArc => Box::new(EllipseTool::partial()),
            ToolKind::Arc => Box::<ArcTool>::default(),
            ToolKind::ThreePointArc => Box::<ThreePointArcTool>::default(),
            ToolKind::TangentArc => Box::<TangentArcTool>::default(),
            ToolKind::Point => Box::<PointTool>::default(),
            ToolKind::Text => Box::<TextTool>::default(),
            ToolKind::Block => Box::<BlockTool>::default(),
            ToolKind::Opening => Box::<OpeningTool>::default(),
            ToolKind::Room => Box::<RoomTool>::default(),
            ToolKind::Dimension => Box::<DimensionTool>::default(),
            ToolKind::Fill => Box::<FillTool>::default(),
            ToolKind::Ordinate => Box::<OrdinateTool>::default(),
            ToolKind::Note => Box::<NoteTool>::default(),
            ToolKind::Callout => Box::<CalloutTool>::default(),
            ToolKind::CentreMark => Box::<CentreMarkTool>::default(),
            ToolKind::Section => Box::<SectionTool>::default(),
            ToolKind::Elevation => Box::<ElevationTool>::default(),
            ToolKind::Spot => Box::<SpotTool>::default(),
            ToolKind::Grid => Box::<GridTool>::default(),
            ToolKind::View => Box::<ViewTool>::default(),
            ToolKind::Measure => Box::<MeasureTool>::default(),
            ToolKind::Trim => Box::<TrimTool>::default(),
            ToolKind::Extend => Box::<ExtendTool>::default(),
            ToolKind::Split => Box::<SplitTool>::default(),
            ToolKind::Fillet => Box::<FilletTool>::default(),
            ToolKind::Chamfer => Box::<ChamferTool>::default(),
            ToolKind::Offset => Box::<OffsetTool>::default(),
            ToolKind::Align => Box::<AlignTool>::default(),
            ToolKind::Mirror => Box::<MirrorTool>::default(),
            ToolKind::Calibrate => Box::new(UnderlayTool::new(UnderlayMode::Calibrate)),
            ToolKind::MoveUnderlay => Box::new(UnderlayTool::new(UnderlayMode::Move)),
            ToolKind::PlacePicture => Box::<PictureTool>::default(),
            ToolKind::CropPicture => Box::new(UnderlayTool::new(UnderlayMode::Crop)),
            ToolKind::BasePoint => Box::<BasePointTool>::default(),
            ToolKind::Array => Box::<ArrayTool>::default(),
        }
    }
}

pub trait Tool {
    fn kind(&self) -> ToolKind;

    /// One-line instruction for the status bar.
    fn hint(&self) -> String;

    fn handle(&mut self, input: Input, ed: &mut Editor);

    /// Abandon the operation in progress (for the select tool with nothing in progress: clear
    /// the selection). Returns false if there was nothing to cancel.
    fn cancel(&mut self, ed: &mut Editor) -> bool;

    /// True while an operation is in progress (a drag, or a shape with points already placed).
    fn is_busy(&self) -> bool;

    /// On a sheet: whether the tool's picks so far tie it to the viewport they were made
    /// through (the pointer keeps seeing the model through it): while it is busy, and for
    /// the Dimension tool while a chain or baseline row goes on.
    fn holds_viewport(&self) -> bool {
        self.is_busy()
    }

    /// Geometry to draw for the operation in progress.
    fn preview(&self, _pointer: Option<&Pointer>) -> Vec<SketchItem> {
        Vec::new()
    }

    /// Previews that need the document (e.g. the piece a trim would remove).
    fn editor_preview(&self, _ed: &Editor) -> Vec<SketchItem> {
        Vec::new()
    }

    /// Entities the preview stands in for (drawn as they would be, not as they are).
    fn preview_hides(&self, _ed: &Editor) -> std::collections::BTreeSet<EntityId> {
        std::collections::BTreeSet::new()
    }

    /// A live measurement to show next to the cursor, e.g. a length.
    fn measurement(&self, _pointer: &Pointer) -> Option<String> {
        None
    }

    fn overlay(&self) -> Option<Overlay> {
        None
    }

    /// The centroid of what is being moved, turned or scaled, while its base point is picked:
    /// a place to snap to that nothing is drawn at.
    fn own_centre(&self) -> Option<DVec2> {
        None
    }

    /// Whether the pointer should snap right now.
    fn wants_snap(&self) -> bool {
        true
    }

    /// Whether a click or drop now on an existing point would join it (with Auto merge):
    /// the snap marker then shows a join.
    fn joins_points(&self) -> bool {
        false
    }

    /// The point a drop would join to another (the one being dragged), if any: else what
    /// is drawn joins, on the current layer.
    fn joins_from(&self) -> Option<EntityId> {
        None
    }

    /// Whether a click or drop now would join the point `onto` (with Auto merge on): only a
    /// point on the same layer is joined; one on another layer is snapped to and held there
    /// (#428).
    fn would_join(&self, ed: &Editor, onto: EntityId) -> bool {
        self.joins_points() && join_target(ed, self.joins_from(), onto).is_some()
    }

    /// Entities that must not be snapped to (e.g. the geometry being dragged).
    fn snap_excludes(&self, _ed: &Editor, _id: EntityId) -> bool {
        false
    }

    /// Whether an alignment guide must not start from `at` (within `tol`): where a point
    /// that moves with a drag started, or is now (#498).
    fn guide_excludes(&self, _ed: &Editor, _at: DVec2, _tol: f64) -> bool {
        false
    }

    /// The move just started by G was started on a copy just made (Duplicate or Paste) of
    /// `originals`: cancelling it removes the copy instead of leaving it stacked on them
    /// (#264). Only the select tool has such a move.
    fn grab_from_copy(&mut self, _originals: crate::clipboard::Picked) {}

    /// Copies of blocks that must not be snapped to (copies moving with the selection).
    fn snap_excludes_copy(&self, _id: drift_core::InstanceId) -> bool {
        false
    }

    /// Adjust the pointer after snapping (e.g. lock a line horizontal).
    fn refine_pointer(&self, _pointer: &mut Pointer) {}

    /// Points of what is being drawn that guides always start from, the last one last: a
    /// chain's start, and where it has got to if the tool doesn't keep the next segment level
    /// or plumb itself.
    fn guide_points(&self, _ed: &Editor) -> [Option<DVec2>; 2] {
        [None, None]
    }

    /// What an alignment guide lines up, with the pointer at `raw`: the pointer, or the base
    /// point of what is being moved.
    fn guided_point(&self, raw: DVec2) -> DVec2 {
        raw
    }

    /// Whether what the tool is moving got to where `guide` says: else it isn't drawn (a
    /// move its relations stopped short).
    fn reached_guide(&self, _ed: &Editor, _guide: &Guide) -> bool {
        true
    }

    /// Look at the objects in `view` that what is being moved or placed could line up with
    /// (each frame, before the pointer's place is decided).
    fn look_around(&mut self, _ed: &Editor, _view: Bounds) {}

    /// What is around the thing being moved or placed, and its box from its base point, with
    /// the pointer at `p` (none before a move has gone anywhere).
    fn neighbours(&self, _p: &Pointer) -> Option<(&crate::objects::Neighbours, Option<Bounds>)> {
        None
    }

    /// Where the segment being drawn starts, for perpendicular and tangent snaps.
    fn snap_from(&self) -> Option<DVec2> {
        None
    }

    /// A modal key was pressed with the pointer at `pointer` (if over the canvas). Returns
    /// false if the tool doesn't use the key, so it can do something else.
    fn key(&mut self, _key: ToolKey, _pointer: Option<&Pointer>, _ed: &mut Editor) -> bool {
        false
    }

    /// True during a modal operation (a grab): other shortcuts are suspended and right-click
    /// cancels it.
    fn is_modal(&self) -> bool {
        false
    }

    /// The existing point a chain of curves (polyline, tangent arcs) currently ends at, so
    /// switching between line and tangent arc can continue from it.
    fn chain_end(&self) -> Option<EntityId> {
        None
    }

    /// Continue a chain from an existing point (after switching tools mid-chain).
    fn continue_from(&mut self, _point: EntityId, _ed: &mut Editor) {}

    /// The active axis lock and the point the locked segment runs from, for the overlay.
    fn axis_lock(&self) -> Option<(DVec2, Axis)> {
        None
    }

    /// The directions X and Y go in: the global ones, the coordinate base's (for a tool that
    /// follows it), or during a move locked to a line rested on, along it and square to it.
    fn axis_dirs(&self) -> [DVec2; 2] {
        local_axes::GLOBAL
    }

    /// The coordinate base, whose directions X and Y follow in the moves and segments to come;
    /// none: the global ones.
    fn set_base_axes(&mut self, _base: Option<BaseAxes>) {}

    /// Whether X and Y go the coordinate base's way now (or would, in the next move or segment):
    /// its axes are then lit, else dim.
    fn follows_base(&self) -> bool {
        false
    }

    /// Where the axes of a line rested on are drawn, while the move is locked to it (X or Y
    /// pressed again): at the base point, where it has been moved to. (The coordinate base's
    /// stay on it.)
    fn local_axes(&self) -> Option<DVec2> {
        None
    }

    /// What is being moved, turned or scaled, as it was when that began (nothing while it is
    /// there still).
    fn began_at(&self) -> &[Shape] {
        &[]
    }

    /// Labels of the values the user can type right now (at most two), e.g. length and angle.
    fn fields(&self) -> &'static [&'static str] {
        &[]
    }

    /// The values typed so far (`None` = not typed), for previews and measurements.
    fn set_typed(&mut self, _values: [Option<f64>; 2]) {}

    /// Enter was pressed while typing: apply the typed values.
    fn commit_typed(&mut self, _pointer: &Pointer, _ed: &mut Editor) {}

    /// A right-click on the canvas while not modal: finishes what the tool is doing, as
    /// Enter does, unless the tool says otherwise.
    fn secondary_click(&mut self, ed: &mut Editor) {
        self.handle(Input::Finish, ed);
    }

    /// A dimension being placed (and its label offset), for the overlay to preview.
    fn pending_dimension(
        &self,
        _ed: &Editor,
        _pointer: Option<&Pointer>,
    ) -> Option<(Constraint, DVec2)> {
        None
    }

    /// Every dimension a click would place (each with its label offset), for the overlay to
    /// preview: [`pending_dimension`](Self::pending_dimension), or a whole row.
    fn pending_dimensions(
        &self,
        ed: &Editor,
        pointer: Option<&Pointer>,
    ) -> Vec<(Constraint, DVec2)> {
        self.pending_dimension(ed, pointer).into_iter().collect()
    }

    /// While a sheet is shown ([`Editor::on_sheet`]): what a sheet note being placed points
    /// at so far, for the sheet to preview its leaders.
    fn sheet_targets(&self) -> Vec<crate::sheet_annotations::SheetTarget> {
        Vec::new()
    }

    /// While a sheet is shown: the curve of a block's copy under the pointer that a click
    /// would point a leader at (model geometry is [`Editor::hovered`] instead).
    fn sheet_hover_shape(&self) -> Option<Shape> {
        None
    }

    /// Text Copy puts on the clipboard in place of the selection (the Measure tool's
    /// readout), if any.
    fn copy_text(&self, _ed: &Editor) -> Option<String> {
        None
    }

    /// How the Align tool lines things up, to show and change in its bar.
    fn align_ask(&mut self) -> Option<&mut crate::align::Ask> {
        None
    }

    /// What the Measure tool measured last, while it shows it.
    fn measured(&self) -> Option<crate::measure::Measurement> {
        None
    }

    /// While a sheet is shown: a line the tool shows on the paper (mm), from and to.
    fn paper_line(&self) -> Option<(DVec2, DVec2)> {
        None
    }
}

pub(crate) fn preview(shape: Shape) -> SketchItem {
    SketchItem::new(shape).with_emphasis(Emphasis::Preview)
}

fn preview_vertex(at: DVec2) -> SketchItem {
    preview(Shape::Point(at)).as_vertex()
}

// ---------------------------------------------------------------------------------------------
// Shared helpers for drawing tools

/// Field labels for typing the first point of a shape.
const XY: &[&str] = &["X", "Y"];

/// The typed coordinates, falling back to the pointer for any not typed.
fn typed_point(typed: [Option<f64>; 2], p: &Pointer) -> DVec2 {
    let at = p.pos();
    DVec2::new(typed[0].unwrap_or(at.x), typed[1].unwrap_or(at.y))
}

fn any_typed(typed: [Option<f64>; 2]) -> bool {
    typed.iter().any(Option::is_some)
}

/// A pointer at an exact location, without snaps (typed input creates new points).
fn exact(p: &Pointer, at: DVec2) -> Pointer {
    Pointer::new(at, p.tolerance)
}

/// The point a click or drop on point `onto` joins (with Auto merge): `onto` itself if it is
/// on the layer of `from` (the point dropped; else the current layer, drawn on), else the
/// point of that layer held to it or placed on it, else none: a point on another layer is
/// only snapped to (#428). Never a point a wall, opening or offset makes: that is only
/// snapped to too, but the point of that layer already placed on it is joined.
pub(crate) fn join_target(ed: &Editor, from: Option<EntityId>, onto: EntityId) -> Option<EntityId> {
    let layer = ed.doc.current_layer();
    // (Walls join walls, and the sketch the sketch: #313.)
    let build = from.is_some_and(|f| ed.is_build(f));
    let ours = |q: EntityId| {
        ed.is_build(q) == build
            && match from {
                Some(from) => q != from && ed.points_share_a_layer(from, q),
                None => ed.is_point_on_layer(q, layer),
            }
    };
    if ed.is_made(onto) {
        return ed.layer_twin(onto, ours);
    }
    if ours(onto) || from == Some(onto) {
        return Some(onto);
    }
    ed.layer_twin(onto, ours)
}

/// Add the automatic relation `relation` (from a snap or guide) to `line`, a segment a tool
/// has just drawn, if automatic relations are on. Left out, with a notice saying so, if the
/// relations already there imply it or it would conflict with them; the segment is drawn
/// either way (#204, #306). `onto_point`: the segment ends on an existing point (closing a
/// loop, say). `may_move`: all it is joined to was drawn with it, so it may be straightened to
/// meet the relation; else a relation it doesn't meet as drawn is left out, as meeting it would
/// move what was already there. Call inside the segment's transaction.
fn auto_relation(
    ed: &mut Editor,
    relation: Option<GuideKind>,
    line: EntityId,
    onto_point: bool,
    may_move: bool,
) {
    let Some(id) = add_auto_relation(ed, relation, line) else {
        return;
    };
    if !may_move && !holds_as_drawn(ed, id) {
        ed.doc.remove_constraint(id);
        return;
    }
    // Ending on a point, a side drawn a hair off level only meets its relation once solved,
    // so it is always checked. Elsewhere the relations already there are met as drawn, so
    // one the new geometry doesn't meet isn't implied by them (the commit's solve decides
    // it), and one it does meet can't conflict: it is checked unless a free end shows it
    // isn't implied either. Most segments drawn on from a chain end in a new point.
    if !onto_point && (!holds_as_drawn(ed, id) || has_free_end(ed, line, id)) {
        return;
    }
    // Solved on a copy, only the part the segment joins (what the relation can reach), and
    // judged against that part without it: the rest of the drawing has no say, and costs
    // nothing however big it is.
    let lowering = ed.lowering();
    let scope = std::rc::Rc::new(part_of(ed, line, lowering.as_deref()));
    let solved = |mut doc: drift_core::Document| {
        drift_solver::solve(
            &mut doc,
            &drift_solver::SolveOptions {
                analyze: true,
                scope: Some(scope.clone()),
                lowering: lowering.clone(),
                ..Default::default()
            },
        )
    };
    let report = solved(ed.doc.clone());
    let why = if ed.new_conflicts(&report) {
        EditError::Conflict
    } else if report.redundant.is_empty() && report.dependent_equations == 0 {
        return;
    } else {
        let mut without = ed.doc.clone();
        without.remove_constraint(id);
        let before = solved(without);
        if report
            .redundant
            .iter()
            .any(|c| !before.redundant.contains(c))
            || report.dependent_equations > before.dependent_equations
        {
            EditError::Redundant
        } else {
            return;
        }
    };
    let name = ed.doc.constraint(id).map_or("Relation", |c| c.type_name());
    ed.doc.remove_constraint(id);
    let text = format!("{name} not added: {why}");
    // (One that only repeats what the sketch holds already leaves nothing wrong.)
    if matches!(why, EditError::Redundant) {
        ed.out.inform(text);
    } else {
        ed.out.notice = Some(text);
    }
}

/// The relation [`auto_relation`] adds, added.
fn add_auto_relation(
    ed: &mut Editor,
    relation: Option<GuideKind>,
    line: EntityId,
) -> Option<ConstraintId> {
    if !ed.prefs.auto_relations {
        return None;
    }
    let constraint = match relation {
        Some(GuideKind::Horizontal) => Constraint::Horizontal { line },
        Some(GuideKind::Vertical) => Constraint::Vertical { line },
        Some(GuideKind::Perpendicular(curve)) => match ed.doc.get(curve).map(|e| e.kind) {
            Some(EntityKind::Line { .. }) => Constraint::Perpendicular { a: line, b: curve },
            // Square to a circle or arc: along its radius, so the line runs through the centre.
            Some(EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. }) => {
                Constraint::PointOnCurve {
                    point: center,
                    curve: line,
                }
            }
            _ => return None,
        },
        Some(GuideKind::Tangent(curve)) => Constraint::Tangent { a: line, b: curve },
        Some(GuideKind::Parallel(other)) => Constraint::Parallel { a: line, b: other },
        _ => return None,
    };
    ed.add_snap_relation(constraint)
}

/// Which curves use a point the open transaction made: only entities it touched can (one
/// it didn't touch is as it was, before the point was there), so no pass over the drawing
/// is needed. Other points' curves aren't known without one.
struct MadeHere {
    made: std::collections::HashSet<EntityId>,
    touched: Vec<EntityId>,
}

impl MadeHere {
    fn of(doc: &drift_core::Document) -> Self {
        Self {
            made: doc.created_in_transaction().into_iter().collect(),
            touched: doc.entities_touched_in_transaction(),
        }
    }

    /// The curves on `point`, if the transaction made it.
    fn users<'a>(
        &'a self,
        doc: &'a drift_core::Document,
        point: EntityId,
    ) -> Option<impl Iterator<Item = EntityId> + 'a> {
        self.made.contains(&point).then(|| {
            self.touched.iter().copied().filter(move |&id| {
                doc.get(id)
                    .is_some_and(|e| !e.kind.is_point() && e.kind.points().any(|p| p == point))
            })
        })
    }
}

/// Whether an end of `line` is free but for `relation`: a point nothing else holds. A line
/// holds nothing of itself, so that is a point no other relation (stored, or of the
/// geometry) names, directly or through a line it ends, and no curve with equations of its
/// own (an arc, say) uses. Every automatic relation moves both of a segment's ends across
/// it, so its equation is then the only one on that end's coordinates, and the others can't
/// imply it. (A rectangle's sides each have such an end but the last; a segment drawn on
/// from a chain, its new end.)
fn has_free_end(ed: &Editor, line: EntityId, relation: ConstraintId) -> bool {
    let Some(EntityKind::Line { a, b }) = ed.doc.get(line).map(|e| e.kind) else {
        return false;
    };
    let lowering = ed.lowering();
    let named = |id: EntityId| {
        ed.doc.constraints_on(id).any(|c| c != relation)
            || lowering
                .as_ref()
                .is_some_and(|l| l.extra.iter().any(|x| x.entities().contains(&id)))
    };
    if named(line) {
        return false;
    }
    let holds = |user: EntityId| {
        user != line
            && (!matches!(
                ed.doc.get(user).map(|e| e.kind),
                Some(EntityKind::Line { .. })
            ) || named(user))
    };
    let made = MadeHere::of(&ed.doc);
    // Ends the transaction made first: their curves are known without a pass.
    let mut ends = [a, b];
    ends.sort_by_key(|end| !made.made.contains(end));
    ends.into_iter().any(|end| {
        !named(end)
            && !match made.users(&ed.doc, end) {
                Some(mut users) => users.any(holds),
                None => ed.doc.users_of(end).any(holds),
            }
    })
}

/// What `line` is joined to through shared points and relations (stored, or of the
/// geometry): [`drift_solver::connected_with`]'s answer. Walked out from the line while
/// it meets only points the open transaction made (a shape drawn on its own, however big
/// the drawing), else left to `connected_with`.
fn part_of(
    ed: &Editor,
    line: EntityId,
    lowering: Option<&drift_solver::Lowering>,
) -> std::collections::HashSet<EntityId> {
    let relations: Vec<Vec<EntityId>> = drift_solver::relations(&ed.doc, lowering)
        .iter()
        .map(|(_, l)| l.entities())
        .collect();
    let made = MadeHere::of(&ed.doc);
    let mut part = std::collections::HashSet::from([line]);
    let mut todo = vec![line];
    while let Some(id) = todo.pop() {
        let Some(e) = ed.doc.get(id) else { continue };
        let mut near: Vec<EntityId> = e.kind.points().collect();
        if e.kind.is_point() {
            match made.users(&ed.doc, id) {
                Some(users) => near.extend(users),
                None => return drift_solver::connected_with(&ed.doc, [line], lowering),
            }
        }
        for joined in relations.iter().filter(|r| r.contains(&id)) {
            near.extend(joined);
        }
        for other in near {
            if part.insert(other) {
                todo.push(other);
            }
        }
    }
    part
}

/// Whether the geometry as drawn already meets `relation`, as a solve judges it (only it and
/// what it relates are read).
fn holds_as_drawn(ed: &Editor, relation: ConstraintId) -> bool {
    let Some(c) = ed.doc.constraint(relation).copied() else {
        return false;
    };
    let lowering = ed.lowering();
    let lowered: Vec<drift_solver::Lowered> =
        match lowering.as_ref().and_then(|l| l.of.get(&relation)) {
            Some(list) => list.clone(),
            None => vec![drift_solver::Lowered::Relation(c)],
        };
    let mut scope = std::collections::HashSet::new();
    for entity in lowered.iter().flat_map(drift_solver::Lowered::entities) {
        scope.insert(entity);
        if let Some(e) = ed.doc.get(entity) {
            scope.extend(e.kind.points());
        }
    }
    let relations: drift_solver::Relations =
        lowered.into_iter().map(|l| (Some(relation), l)).collect();
    // (Its scope is the relation's own entities and their points, not closed under shared
    // points: a point a locked curve outside it uses is pinned all the same, #674.)
    drift_solver::meets_within_open(&ed.doc, &scope, &relations, lowering.as_deref(), None)
}

/// Where a chain's next point goes (Line, Wall): typed length/angle from the `last` point,
/// else the pointer. `lock` is the direction the segment is locked to.
fn chain_target(
    last: Option<DVec2>,
    typed: [Option<f64>; 2],
    lock: Option<DrawLock>,
    p: &Pointer,
) -> DVec2 {
    let Some(last) = last else {
        return typed_point(typed, p);
    };
    if !any_typed(typed) {
        return p.pos();
    }
    let d = p.pos() - last;
    let len = typed[0].unwrap_or(d.length());
    let dir = match (typed[1], lock) {
        (Some(degrees), _) => exact_rotor(degrees),
        // Locked: along that way, towards the pointer's side.
        (None, Some(lock)) => {
            let u = lock.dir();
            if d.dot(u) < 0.0 { -u } else { u }
        }
        (None, None) if d.length() > 0.0 => d.normalize(),
        (None, None) => DVec2::X,
    };
    last + dir * len
}

/// Horizontal/vertical relation implied by a typed angle that is a multiple of 90°.
fn relation_for_angle(degrees: f64) -> Option<GuideKind> {
    if !drift_core::blocks::is_quarter_turn(degrees) {
        return None;
    }
    let quarter = degrees / 90.0;
    Some(if (quarter.round() as i64).rem_euclid(2) == 0 {
        GuideKind::Horizontal
    } else {
        GuideKind::Vertical
    })
}
