//! Drift document model and geometry primitives.
//!
//! All model geometry is stored in `f64` world units (millimetres). World space is y-up,
//! following the usual CAD convention.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::todo,
    clippy::unimplemented
)]

pub mod affine;
pub mod arrays;
pub mod blocks;
pub mod bounds;
pub mod categories;
pub mod constraint;
pub mod demo;
pub mod document;
pub mod drafting;
pub mod expr;
pub mod fonts;
pub mod groups;
pub mod id_map;
pub mod keynotes;
pub mod layers;
pub mod legends;
pub mod links;
pub mod models;
pub mod named_styles;
pub mod note_runs;
pub mod offsets;
pub mod openings;
pub mod params;
pub mod paths;
pub mod polygon;
pub mod quarter_turn;
pub mod rooms;
pub mod rules;
pub mod shape;
pub mod shared;
pub mod sheet_annotations;
pub mod sheet_masters;
pub mod sheets;
pub mod sweeps;
pub mod tables;
pub mod tags;
pub mod texts;
pub mod title_template;
pub mod tolerance;
pub mod underlays;
pub mod units;
pub mod view_templates;
pub mod view_things;
pub mod walls;

pub use affine::Affine2;
pub use arrays::{
    Across, Amount, Array, ArrayBase, ArrayId, ArrayKind, ArrayKinds, ArrayLayout, ArrayMade,
    ArrayTie, ArrayTies, ArrayWas, MOST_PLACES, PathPlaces, PathSizing, Sizing, Step, Steps,
};
pub use blocks::{
    Block, BlockId, BlockItem, BlockLayer, BlockLink, Instance, InstanceId, OutOfLimits, Placement,
    ShownWhen, ValueLimits, ValueSet,
};
pub use bounds::{Bounds, FAR_MM};
pub use categories::{Category, CategoryId, Height};
pub use constraint::{Constraint, ConstraintId, Slot};
pub use document::{
    BlockRef, BlockSpot, Changes, Document, DocumentError, Entity, EntityId, EntityKind, FigureId,
    History, MeasurementId, StepMark, StepThing, StepTouch, Transaction, Variable, VariableId,
    Variant, VariantId, arc_shape, dimension_kind,
};
pub use drafting::{
    Anchor, AngleFormat, Annotation, AnnotationId, AnnotationRef, Arm, ArrowStyle, Attach, DimNote,
    DimTextAt, DraftStyle, ExtensionLines, Fill, FillId, FillKind, FillStyle, GRID_SHIFT_MAX,
    Hatch, LabelSpot, LastShape, Leader, LeaderEnd, LeaderShape, MOST_ARMS, MOST_CORNERS,
    MOST_DECIMALS, MarkSet, MarkStyle, NoteFrame, NoteList, NoteStyle, OrdinateAxis, OutlineEdge,
    SPOT_REACH, Shown, SlopeFormat, SpotKind, SpotValue, Standard, StyleOverride, Tolerance,
};
pub use fonts::{EmbeddedFont, FontFile, FontSet};
pub use glam::{DVec2, DVec3};
pub use groups::{Group, GroupId};
pub use id_map::{IdBuild, IdHasher, IdMap, IdSet};
pub use keynotes::{Keynote, KeynoteError, KeynoteId};
pub use layers::{Appearance, Layer, LayerId, LayerLook, LineType, LineWeight, Rgb};
pub use legends::{LegendInk, LegendKey, LegendRow, LegendSet, Printed, Swatch};
pub use links::{
    CornerAt, GuideMade, LastingEnd, LastingStation, Link, LinkId, LinkSource, LinkedView,
    LinkedViewId, ViewPlace, ViewRange,
};
pub use models::{
    CurveOrigin, MARK_SIDE, MarkCut, ModelCurve, ModelHatch, ModelId, ModelInk, ModelSource,
    ModelView,
};
pub use named_styles::{NamedStyle, NamedStyleError, StyleId};
pub use note_runs::{NoteRun, RunKind};
pub use offsets::{Offset, OffsetId, OffsetMade, PieceKey, PointKey, Side};
pub use openings::{
    Hand, Opening, OpeningAt, OpeningId, OpeningMade, SegEnd, SizeSetId, Symbol, WallFace,
};
pub use paths::{Path, PathId};
pub use quarter_turn::QuarterTurn;
pub use rooms::{Room, RoomId};
pub use rules::DrawingRules;
pub use shape::{CanvasImage, DofState, Emphasis, FillMesh, LineKind, Shape, SketchItem};
pub use shared::Shared;
pub use sheet_annotations::{
    MAX_PAPER_POINTS, PAPER_REACH, PaperPen, PaperShape, PaperSymbol, PortId, RevisionCloud,
    SheetAnnotation, SheetAnnotationId, SheetLeader, Tie, ViewRef,
};
pub use sheet_masters::{Guides, SheetMaster, SheetMasterError, SheetMasterId};
pub use sheets::{
    CalloutBubble, Caption, CloudShow, CustomField, Detail, DetailCallout, DetailShape, FieldSet,
    Framing, Issue, IssueId, PaperSize, PlacedView, Project, Revision, Sheet, SheetColours,
    SheetId, SheetItem, TitleBlock, TitleFields, View, ViewFrame, ViewId, ViewNumberError,
    Viewport,
};
pub use sweeps::{Sweep, SweepId, SweepMade, SweepPart, SweepPoint};
pub use tables::{
    OpeningsShown, PaperTable, RowKind, Shows, TableColumn, TableOn, TableRow, TableSource,
};
pub use tags::TagHost;
pub use texts::{SketchText, TextAlign, TextFont, TextId};
pub use title_template::{
    Pin, RevisionTable, TemplateBorder, TemplateDraw, TemplateItem, TextLook, TitleBlockTemplate,
};
pub use underlays::{RefPrim, Underlay, UnderlayId, UnderlayImage};
pub use units::{Kind, LengthFormat, Quantity, TextSizeUnit, Units};
pub use view_templates::{ViewTemplate, ViewTemplateError, ViewTemplateId};
pub use view_things::{LeftOut, ThingLooks, ViewThing};
pub use walls::{
    CornerKey, Dir, EndKey, FaceKey, Justify, LoopKey, Made, Owner, Owners, Part, PropertyDim,
    PropertyDimId, PropertyRef, Station, Turn, Wall, WallEnd, WallId,
};
