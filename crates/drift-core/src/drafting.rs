//! Drafting content that annotates the sketch without constraining it: fills and hatches,
//! notes and leaders, centre marks, callouts, ordinate dimensions, dimension tolerances, and
//! the document's drafting standard.

use glam::DVec2;

use crate::document::EntityId;
use crate::layers::{LayerId, LineWeight, Rgb};
use crate::paths::PathId;
use crate::sheet_annotations::PortId;
use crate::sheets::ViewId;
use crate::units::{LengthFormat, Units};

/// Stable identifier of a fill or hatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FillId(pub u32);

impl std::fmt::Display for FillId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "f{}", self.0)
    }
}

/// A hatch pattern and how it is laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Hatch {
    /// Pattern name: a built-in pattern or one imported from a `.pat` file.
    pub pattern: String,
    /// Multiplies the pattern's spacing.
    pub scale: f64,
    /// Rotation of the whole pattern, in degrees counter-clockwise.
    pub angle: f64,
    /// Where the pattern's origin sits, in world units.
    pub origin: DVec2,
    /// Model patterns have a real-world size; drafting patterns keep their size on paper
    /// (scaled by the drawing scale).
    pub model: bool,
    /// A solid colour behind the pattern lines.
    pub background: Option<Rgb>,
}

impl Hatch {
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            scale: 1.0,
            angle: 0.0,
            origin: DVec2::ZERO,
            model: false,
            background: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FillKind {
    Solid,
    /// Opaque, in the colour of what is drawn on (the canvas's background, white paper):
    /// it hides what is beneath it. Its colour and opacity aren't used.
    Paper,
    Hatch(Hatch),
}

/// A solid fill or hatch of a closed region. It is associative: it stores the curves of the
/// region's outer boundary and is re-found among the sketch's regions when geometry changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    /// The curves of the region's outer boundary, sorted (holes are whatever lies inside).
    pub boundary: Vec<EntityId>,
    /// A point inside the region when it was picked, to choose between regions bounded by
    /// the same curves.
    pub seed: DVec2,
    pub kind: FillKind,
    pub layer: LayerId,
    /// `None` uses the layer's colour.
    pub color: Option<Rgb>,
    /// Opacity of a solid fill, 0–1.
    pub opacity: f64,
    /// Weight of hatch lines; `None` uses the thinnest line.
    pub weight: Option<LineWeight>,
    /// Draw order within the layer: higher draws on top.
    pub order: i32,
    /// An edit left it covering more than one area (it was kept whole and flagged, to be
    /// fitted to one area, split, or kept whole).
    pub divided: bool,
    /// The path (a shape drawn as one) whose inside it fills: it is found from that path's
    /// curves alone, and goes with it. None: an area among the sketch's curves.
    pub path: Option<PathId>,
    /// The shape it last had, saved while it is lost (an edit opened its outline) so it
    /// shows the same once the drawing is opened again (#464). Only in a drawing as read from
    /// or written to a file: an editor takes it out on opening the drawing
    /// ([`Document::take_last_shapes`]), keeps it itself, and writes it again when it saves.
    pub last: Option<std::sync::Arc<LastShape>>,
    /// In a block: it fills an area of the curves drawn [under](crate::BlockItem::under)
    /// the block's other fills, found among those curves alone, and draws beneath them (a
    /// chair's seat, part of it tucked under a table top). Always false in a drawing.
    pub under: bool,
    /// When it is shown, as a fill of a parametric block (#820): none, always. (On a fill
    /// of a block being edited in place, the variable is the drawing's.)
    pub shown: Option<crate::ShownWhen>,
    /// In a block: left out of what a copy draws (its own [`shown`](Self::shown) says so, or
    /// a curve of its outline is hidden). Always false in a drawing.
    pub hidden: bool,
}

/// A piece of a lost fill's [`LastShape`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutlineEdge {
    Line {
        a: DVec2,
        b: DVec2,
    },
    /// From `start` sweeping `sweep` radians (negative = clockwise).
    Arc {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

/// The shape a lost fill last had: its outline (counter-clockwise), the loops of its holes
/// (clockwise), the curves that moved with it (sorted), whether it was kept whole across
/// curves that cross it, and how many areas it covered (for a [`divided`](Fill::divided)
/// fill; 0 otherwise).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LastShape {
    pub outer: Vec<OutlineEdge>,
    pub holes: Vec<Vec<OutlineEdge>>,
    pub curves: Vec<EntityId>,
    pub crossed: bool,
    pub parts: usize,
}

impl Fill {
    pub fn new(mut boundary: Vec<EntityId>, seed: DVec2, kind: FillKind) -> Self {
        boundary.sort_unstable();
        boundary.dedup();
        Self {
            boundary,
            seed,
            kind,
            layer: LayerId::DEFAULT,
            color: None,
            opacity: 0.35,
            weight: None,
            order: 0,
            divided: false,
            path: None,
            last: None,
            under: false,
            shown: None,
            hidden: false,
        }
    }
}

/// How new fills look (the Fill tool's settings), and the editable part of a fill: also a
/// wall's poché.
#[derive(Clone, Debug, PartialEq)]
pub struct FillStyle {
    pub kind: FillKind,
    pub color: Option<Rgb>,
    pub opacity: f64,
    pub weight: Option<LineWeight>,
}

impl Default for FillStyle {
    fn default() -> Self {
        Self {
            kind: FillKind::Hatch(Hatch::new("ANSI31")),
            color: None,
            opacity: 1.0,
            weight: None,
        }
    }
}

impl FillStyle {
    /// Solid, in the layer's colour, opaque: a wall's poché unless set otherwise.
    pub fn solid() -> Self {
        Self {
            kind: FillKind::Solid,
            ..Self::default()
        }
    }

    pub fn of(fill: &Fill) -> Self {
        Self {
            kind: fill.kind.clone(),
            color: fill.color,
            opacity: fill.opacity,
            weight: fill.weight,
        }
    }

    pub fn apply(&self, fill: &mut Fill) {
        fill.kind = self.kind.clone();
        fill.color = self.color;
        fill.opacity = self.opacity;
        fill.weight = self.weight;
    }
}

/// Stable identifier of an annotation (note, centre mark, callout, ordinate dimension).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnnotationId(pub u32);

impl std::fmt::Display for AnnotationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "n{}", self.0)
    }
}

/// Where a leader points: a free spot, a sketch point, or a spot on a curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Free(DVec2),
    Point(EntityId),
    /// On a curve: for a line, the fraction from its start to its end; for an arc or circle,
    /// the angle in radians.
    Curve {
        curve: EntityId,
        t: f64,
    },
}

impl Anchor {
    pub fn entity(&self) -> Option<EntityId> {
        match *self {
            Anchor::Free(_) => None,
            Anchor::Point(id) | Anchor::Curve { curve: id, .. } => Some(id),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeaderEnd {
    /// A filled arrowhead.
    #[default]
    Arrow,
    /// An arrowhead of two lines, not filled.
    OpenArrow,
    Dot,
    /// An oblique stroke.
    Tick,
    /// An oblique stroke with a width of its own.
    HeavyTick,
    /// A ring.
    OpenDot,
    /// A filled square.
    Box,
    /// A filled datum triangle, its base on the tip.
    Triangle,
    /// An open oval.
    Loop,
    None,
}

impl LeaderEnd {
    pub const ALL: [LeaderEnd; 10] = [
        LeaderEnd::Arrow,
        LeaderEnd::OpenArrow,
        LeaderEnd::Tick,
        LeaderEnd::HeavyTick,
        LeaderEnd::Dot,
        LeaderEnd::OpenDot,
        LeaderEnd::Box,
        LeaderEnd::Triangle,
        LeaderEnd::Loop,
        LeaderEnd::None,
    ];

    /// The head it is drawn as: dimensions, leaders and lines on a sheet share one set.
    pub fn head(self) -> ArrowStyle {
        match self {
            LeaderEnd::Arrow => ArrowStyle::Closed,
            LeaderEnd::OpenArrow => ArrowStyle::Open,
            LeaderEnd::Dot => ArrowStyle::Dot,
            LeaderEnd::Tick => ArrowStyle::Tick,
            LeaderEnd::HeavyTick => ArrowStyle::HeavyTick,
            LeaderEnd::OpenDot => ArrowStyle::OpenDot,
            LeaderEnd::Box => ArrowStyle::Box,
            LeaderEnd::Triangle => ArrowStyle::Triangle,
            LeaderEnd::Loop => ArrowStyle::Loop,
            LeaderEnd::None => ArrowStyle::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LeaderEnd::Arrow => "Arrow",
            LeaderEnd::OpenArrow => "Open arrow",
            LeaderEnd::Dot => "Dot",
            LeaderEnd::Tick => "Tick",
            LeaderEnd::HeavyTick => "Heavy tick",
            LeaderEnd::OpenDot => "Open dot",
            LeaderEnd::Box => "Box",
            LeaderEnd::Triangle => "Triangle",
            LeaderEnd::Loop => "Loop",
            LeaderEnd::None => "None",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            LeaderEnd::Arrow => "arrow",
            LeaderEnd::OpenArrow => "open",
            LeaderEnd::Dot => "dot",
            LeaderEnd::Tick => "tick",
            LeaderEnd::HeavyTick => "heavy_tick",
            LeaderEnd::OpenDot => "open_dot",
            LeaderEnd::Box => "box",
            LeaderEnd::Triangle => "triangle",
            LeaderEnd::Loop => "loop",
            LeaderEnd::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.key() == s)
    }
}

/// The path a leader takes from its tip to the text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LeaderShape {
    /// A straight line.
    #[default]
    Straight,
    /// Straight lines through a bend, given from the tip (so it moves with the geometry).
    Bent(DVec2),
    /// An arc bowing to one side by this fraction of its length (negative: the other side).
    Curved(f64),
}

impl LeaderShape {
    pub fn label(self) -> &'static str {
        match self {
            LeaderShape::Straight => "Straight",
            LeaderShape::Bent(_) => "Bent",
            LeaderShape::Curved(_) => "Curved",
        }
    }
}

/// Where on a note's text a leader lands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Attach {
    /// The middle of its first line.
    #[default]
    Top,
    /// The middle of the text.
    Middle,
    /// The middle of its last line.
    Bottom,
    /// The foot of its first line, running on under it.
    Underline,
}

impl Attach {
    pub const ALL: [Attach; 4] = [
        Attach::Top,
        Attach::Middle,
        Attach::Bottom,
        Attach::Underline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Attach::Top => "Top",
            Attach::Middle => "Middle",
            Attach::Bottom => "Bottom",
            Attach::Underline => "Underline",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Attach::Top => "top",
            Attach::Middle => "middle",
            Attach::Bottom => "bottom",
            Attach::Underline => "underline",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leader {
    pub to: Anchor,
    pub end: LeaderEnd,
    pub shape: LeaderShape,
    /// A short horizontal shoulder where it meets the text.
    pub shoulder: bool,
    /// How long the shoulder is (paper mm).
    pub shoulder_len: f64,
    /// How big its end is (paper mm); `None` is the note's arrow size.
    pub size: Option<f64>,
    /// Where on the text it lands.
    pub attach: Attach,
}

impl Leader {
    /// A shoulder's length unless it is changed (paper mm).
    pub const SHOULDER: f64 = 2.5;

    /// A straight leader to `to`, with an arrow and a shoulder.
    pub fn to(to: Anchor) -> Self {
        Self {
            to,
            end: LeaderEnd::Arrow,
            shape: LeaderShape::Straight,
            shoulder: true,
            shoulder_len: Self::SHOULDER,
            size: None,
            attach: Attach::Top,
        }
    }

    /// Whether its end's size, if it has one, is one that can be drawn.
    pub fn size_is_valid(&self) -> bool {
        self.size.is_none_or(|s| s.is_finite() && s > 0.0)
    }
}

/// A frame round a note's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteFrame {
    #[default]
    None,
    Box,
    Rounded,
    Circle,
    /// Flat at the top and bottom, a point at each side.
    Hexagon,
    /// A box with half-round ends.
    Slot,
    /// Upright, its base under the text (a revision delta).
    Triangle,
}

impl NoteFrame {
    pub const ALL: [NoteFrame; 7] = [
        NoteFrame::None,
        NoteFrame::Box,
        NoteFrame::Rounded,
        NoteFrame::Circle,
        NoteFrame::Hexagon,
        NoteFrame::Slot,
        NoteFrame::Triangle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NoteFrame::None => "None",
            NoteFrame::Box => "Box",
            NoteFrame::Rounded => "Rounded",
            NoteFrame::Circle => "Circle",
            NoteFrame::Hexagon => "Hexagon",
            NoteFrame::Slot => "Slot",
            NoteFrame::Triangle => "Triangle",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            NoteFrame::None => "none",
            NoteFrame::Box => "box",
            NoteFrame::Rounded => "rounded",
            NoteFrame::Circle => "circle",
            NoteFrame::Hexagon => "hexagon",
            NoteFrame::Slot => "slot",
            NoteFrame::Triangle => "triangle",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// What the paragraphs of a note have before them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteList {
    #[default]
    None,
    Numbers,
    Bullets,
}

impl NoteList {
    pub const ALL: [NoteList; 3] = [NoteList::None, NoteList::Numbers, NoteList::Bullets];

    pub fn label(self) -> &'static str {
        match self {
            NoteList::None => "None",
            NoteList::Numbers => "Numbers",
            NoteList::Bullets => "Bullets",
        }
    }

    /// Its name in files.
    pub fn key(self) -> &'static str {
        match self {
            NoteList::None => "none",
            NoteList::Numbers => "numbers",
            NoteList::Bullets => "bullets",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == s)
    }
}

/// How a note's text is set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteStyle {
    pub align: crate::TextAlign,
    /// The width (paper mm) the text wraps to; `None` keeps each line whole.
    pub wrap: Option<f64>,
    pub frame: NoteFrame,
    /// Paper behind the text, so it reads over hatches and lines.
    pub mask: bool,
    pub bold: bool,
    pub italic: bool,
    /// Text height (paper mm); `None` uses the drafting style's.
    pub height: Option<f64>,
    /// `None`: the drawing's font.
    pub font: Option<crate::TextFont>,
    pub underline: bool,
    /// From one line to the next, in the font's own spacing; `None`: 1.
    pub spacing: Option<f64>,
    pub list: NoteList,
    /// How far it is turned about its middle (degrees, anticlockwise).
    pub angle: f64,
    /// The parts of it set otherwise than it is.
    pub runs: Vec<crate::NoteRun>,
}

impl NoteStyle {
    /// Whether its numbers are ones a note can have.
    pub fn is_valid(&self) -> bool {
        let size = |v: Option<f64>| v.is_none_or(|v| v.is_finite() && v > 0.0);
        size(self.wrap) && size(self.height) && size(self.spacing) && self.angle.is_finite()
    }
}

/// Which coordinate an ordinate dimension reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrdinateAxis {
    X,
    Y,
}

/// How a slope is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlopeFormat {
    /// `1:12`: up one in twelve along.
    #[default]
    Ratio,
    /// `8.3%`
    Percent,
    /// `4.8°`
    Degrees,
}

impl SlopeFormat {
    pub const ALL: [SlopeFormat; 3] = [
        SlopeFormat::Ratio,
        SlopeFormat::Percent,
        SlopeFormat::Degrees,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SlopeFormat::Ratio => "1:12",
            SlopeFormat::Percent => "%",
            SlopeFormat::Degrees => "°",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            SlopeFormat::Ratio => "ratio",
            SlopeFormat::Percent => "percent",
            SlopeFormat::Degrees => "degrees",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// What a spot marker reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotKind {
    /// The height of its point above the point `datum` (the drawing's origin without one).
    Level { datum: Option<EntityId> },
    /// Its point's X and Y from the point `base` (the drawing's origin without one).
    Coordinates { base: Option<EntityId> },
    /// How steep the line it is on is.
    Slope { show: SlopeFormat },
}

impl SpotKind {
    /// The point it measures from, for the kinds that do.
    pub fn from(self) -> Option<EntityId> {
        match self {
            SpotKind::Level { datum: from } | SpotKind::Coordinates { base: from } => from,
            SpotKind::Slope { .. } => None,
        }
    }

    /// The same, measuring from `to` (a slope measures from nothing).
    pub fn measured_from(self, to: Option<EntityId>) -> Self {
        match self {
            SpotKind::Level { .. } => SpotKind::Level { datum: to },
            SpotKind::Coordinates { .. } => SpotKind::Coordinates { base: to },
            slope @ SpotKind::Slope { .. } => slope,
        }
    }
}

/// What a spot marker reads now ([`crate::Document::spot_value`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpotValue {
    /// Height above the datum (mm).
    Level(f64),
    /// From the base point (mm).
    Coordinates(DVec2),
    /// Along the line, downhill.
    Slope(DVec2, SlopeFormat),
}

/// The furthest a spot marker's label can be from its point (paper mm, each way).
pub const SPOT_REACH: f64 = 10_000.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    /// Text, with an optional leader. With a leader, `at` is the text's offset from the
    /// leader's target (so it follows the geometry); without, it is a world position.
    /// Text, from any number of leaders. `at` is the text's position, from the first
    /// leader's tip when there are leaders (so the note follows that geometry).
    Note {
        text: String,
        at: DVec2,
        leaders: Vec<Leader>,
        style: NoteStyle,
    },
    /// A centre mark on a circle or arc, with centre lines just past its edge.
    CentreMark { curve: EntityId },
    /// A centre line midway between two lines, or through the centres of two circles, arcs
    /// or points.
    Centreline { a: EntityId, b: EntityId },
    /// `4× Ø6 THRU`: counts the holes of the same size; `at` is the text's offset from the
    /// hole's centre.
    HoleCallout {
        curve: EntityId,
        at: DVec2,
        suffix: String,
    },
    /// `2 × 45°` for a chamfer line; `at` is the text's offset from the line's midpoint.
    ChamferCallout { line: EntityId, at: DVec2 },
    /// The X or Y distance of `point` from `origin`, written at the end of a leader. `at` is
    /// where the label sits across the measured direction, relative to the origin (the label's
    /// y for an X ordinate, its x for a Y ordinate).
    Ordinate {
        origin: EntityId,
        point: EntityId,
        axis: OrdinateAxis,
        at: f64,
    },
    /// A section mark: the cutting line from `a` to `b`, with a flag at each end carrying
    /// its letter and, if given, the sheet the section is drawn on. The flags point the way
    /// the section looks: to the left of a → b, or the right if `flip`. Linked to a `view`,
    /// the flags read that view's number and sheet instead. `via` is the corners the line is
    /// jogged through, from `a` to `b`; it looks square to its first stretch.
    Section {
        a: DVec2,
        b: DVec2,
        via: Vec<DVec2>,
        label: String,
        sheet: String,
        flip: bool,
        view: Option<ViewId>,
        set: MarkSet,
    },
    /// An elevation mark at `at`: a flag pointing the way the elevation looks (`angle`,
    /// degrees counter-clockwise from +x), with its number and, if given, its sheet. Linked
    /// to a `view`, the flag reads that view's number and sheet instead. `more` is the other
    /// ways it looks, each with a number, a sheet and a view of its own.
    Elevation {
        at: DVec2,
        angle: f64,
        label: String,
        sheet: String,
        view: Option<ViewId>,
        more: Vec<Arm>,
        /// (Its placement is its first way's.)
        set: MarkSet,
    },
    /// What makes a line a grid line: its name, in a bubble past each end that has a head
    /// (the line's own first end, then its second). `shift` sets a bubble to one side, on an
    /// elbow (paper mm, to the left of the line's direction), where grid lines crowd.
    Grid {
        line: EntityId,
        name: String,
        heads: [bool; 2],
        shift: [f64; 2],
    },
    /// A level, a coordinate or a slope read off the drawing at `at`. `label` is where its
    /// text stands from there (paper mm; a level's stands at its own height, so only along).
    /// `prefix` and `suffix` go round the value; `text`, if any, is written in its place.
    Spot {
        at: Anchor,
        what: SpotKind,
        label: DVec2,
        prefix: String,
        suffix: String,
        text: String,
    },
}

/// What a mark that points at a view (a section, an elevation, a detail's callout) says
/// beside that view's number and sheet, and where it is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkSet {
    /// The placement of its view it reads (see
    /// [`Document::placement_read`](crate::Document::placement_read)). `None`: the first.
    pub port: Option<PortId>,
    /// The coarsest scale (1 : n) of the views it is drawn in, on sheets. `None`: any.
    pub coarsest: Option<f64>,
    /// Written beside it (`SIM`).
    pub note: String,
    /// What an elevation mark's first way sees, if that is set ([`Arm::range`] for its
    /// others). `None`: all there is on its side. Other marks have none.
    pub range: Option<MarkRange>,
}

/// What one way of an elevation mark sees, from where the mark stands (the drawing's mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkRange {
    /// Where its picture starts and ends, along the picture's right (to the right of the way
    /// it looks): `left` below `right`, and either may be on either side of the mark.
    pub left: f64,
    pub right: f64,
    /// How far it sees, above 0.
    pub depth: f64,
}

impl MarkRange {
    /// The least a range is wide or deep (mm).
    pub const LEAST: f64 = 1e-3;

    /// Whether a drawing can keep it.
    pub fn holds(&self) -> bool {
        let far = crate::FAR_MM;
        [self.left, self.right, self.depth]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= far)
            && self.right - self.left >= Self::LEAST
            && self.depth >= Self::LEAST
    }

    /// The range of a mark that looks along `angle` (degrees), as it is once the drawing is
    /// mapped by `lin` (the linear part of the map): as wide and deep as the map makes it,
    /// its sides swapped in a mirror.
    fn mapped(&self, angle: f64, lin: impl Fn(DVec2) -> DVec2, mirrored: bool) -> Self {
        let look = DVec2::from_angle(angle.to_radians());
        let (across, deep) = (lin(-look.perp()).length(), lin(look).length());
        let (left, right) = if mirrored {
            (-self.right, -self.left)
        } else {
            (self.left, self.right)
        };
        MarkRange {
            left: left * across,
            right: right * across,
            depth: self.depth * deep,
        }
    }
}

impl MarkSet {
    /// Whether it is drawn in a view at 1 : `scale`: one no coarser than its limit.
    pub fn drawn_at(&self, scale: f64) -> bool {
        let fits = |n: f64| scale <= n || crate::sheets::same_scale(scale, n);
        self.coarsest.is_none_or(fits)
    }

    /// Whether a drawing can keep it.
    pub fn holds(&self) -> bool {
        self.coarsest
            .is_none_or(|n| crate::sheets::SCALE_RANGE.contains(&n))
            && self.range.is_none_or(|r| r.holds())
    }
}

/// One of the ways an elevation mark looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    /// Degrees counter-clockwise from +x.
    pub angle: f64,
    pub label: String,
    pub sheet: String,
    pub view: Option<ViewId>,
    /// The placement of the view it reads. `None`: the first.
    pub port: Option<PortId>,
    /// What it sees, if that is set. `None`: all there is on its side.
    pub range: Option<MarkRange>,
}

/// The most ways an elevation mark looks besides its first.
pub const MOST_ARMS: usize = 3;
/// The most corners a section's cutting line has between its ends.
pub const MOST_CORNERS: usize = 50;

/// The most a grid bubble can be set to one side (paper mm).
pub const GRID_SHIFT_MAX: f64 = 500.0;

impl Annotation {
    /// Sketch entities the annotation depends on.
    pub fn entities(&self) -> Vec<EntityId> {
        match self {
            Annotation::Note { leaders, .. } => {
                leaders.iter().filter_map(|l| l.to.entity()).collect()
            }
            Annotation::CentreMark { curve } | Annotation::HoleCallout { curve, .. } => {
                vec![*curve]
            }
            Annotation::Centreline { a, b } => vec![*a, *b],
            Annotation::ChamferCallout { line, .. } | Annotation::Grid { line, .. } => vec![*line],
            Annotation::Ordinate { origin, point, .. } => vec![*origin, *point],
            Annotation::Section { .. } | Annotation::Elevation { .. } => Vec::new(),
            Annotation::Spot { at, what, .. } => {
                at.entity().into_iter().chain(what.from()).collect()
            }
        }
    }

    /// The entities it is hidden with: a view that leaves all of them out leaves it out. (A
    /// spot marker's datum isn't one: it is measured from, not on show.)
    pub fn shown_with(&self) -> Vec<EntityId> {
        match self {
            Annotation::Spot { at, .. } => at.entity().into_iter().collect(),
            _ => self.entities(),
        }
    }

    /// The view a section or elevation mark points at (an elevation's first way).
    pub fn view(&self) -> Option<ViewId> {
        match self {
            Annotation::Section { view, .. } | Annotation::Elevation { view, .. } => *view,
            _ => None,
        }
    }

    /// Every view a section or elevation mark points at, whichever way.
    pub fn views(&self) -> impl Iterator<Item = ViewId> + '_ {
        let more: &[Arm] = match self {
            Annotation::Elevation { more, .. } => more,
            _ => &[],
        };
        self.view()
            .into_iter()
            .chain(more.iter().filter_map(|arm| arm.view))
    }

    /// What a section or elevation mark says beside its view's number, and where it is drawn.
    pub fn set(&self) -> Option<&MarkSet> {
        match self {
            Annotation::Section { set, .. } | Annotation::Elevation { set, .. } => Some(set),
            _ => None,
        }
    }

    /// [`Self::set`], to change.
    pub fn set_mut(&mut self) -> Option<&mut MarkSet> {
        match self {
            Annotation::Section { set, .. } | Annotation::Elevation { set, .. } => Some(set),
            _ => None,
        }
    }

    /// The view and the placement of it each way of a section or elevation mark points at, its
    /// first way first.
    pub fn links_mut(&mut self) -> Vec<(&mut Option<ViewId>, &mut Option<PortId>)> {
        match self {
            Annotation::Section { view, set, .. } => vec![(view, &mut set.port)],
            Annotation::Elevation {
                view, set, more, ..
            } => std::iter::once((view, &mut set.port))
                .chain(more.iter_mut().map(|a| (&mut a.view, &mut a.port)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The view and the placement of it each way points at (see [`Self::links_mut`]).
    pub fn links(&self) -> Vec<(Option<ViewId>, Option<PortId>)> {
        match self {
            Annotation::Section { view, set, .. } => vec![(*view, set.port)],
            Annotation::Elevation {
                view, set, more, ..
            } => std::iter::once((*view, set.port))
                .chain(more.iter().map(|a| (a.view, a.port)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Set what way `k` of an elevation mark sees ([`Self::arms`]; `None`: all there is on
    /// its side). Nothing for other annotations, or a way it hasn't.
    pub fn set_range(&mut self, k: usize, range: Option<MarkRange>) {
        if let Annotation::Elevation { set, more, .. } = self {
            match k.checked_sub(1) {
                None => set.range = range,
                Some(k) => {
                    if let Some(arm) = more.get_mut(k) {
                        arm.range = range;
                    }
                }
            }
        }
    }

    /// Let go of the links to the views `gone` says.
    pub fn unlink(&mut self, gone: &dyn Fn(ViewId) -> bool) {
        for (view, port) in self.links_mut() {
            if view.is_some_and(gone) {
                (*view, *port) = (None, None);
            }
        }
    }

    /// The points of a section's cutting line, end to end (none for other annotations). One
    /// in the same place as the last is passed over.
    pub fn cutting_line(&self) -> Vec<DVec2> {
        let Annotation::Section { a, b, via, .. } = self else {
            return Vec::new();
        };
        let mut out = vec![*a];
        for p in via.iter().chain([b]) {
            if out.last() != Some(p) {
                out.push(*p);
            }
        }
        out
    }

    /// The ways an elevation mark looks, its first way first (none for other annotations).
    pub fn arms(&self) -> Vec<Arm> {
        let Annotation::Elevation {
            angle,
            label,
            sheet,
            view,
            more,
            set,
            ..
        } = self
        else {
            return Vec::new();
        };
        let first = Arm {
            angle: *angle,
            label: label.clone(),
            sheet: sheet.clone(),
            view: *view,
            port: set.port,
            range: set.range,
        };
        std::iter::once(first).chain(more.iter().cloned()).collect()
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Annotation::Note { leaders, .. } if leaders.is_empty() => "Note",
            Annotation::Note { .. } => "Leader note",
            Annotation::CentreMark { .. } => "Center mark",
            Annotation::Centreline { .. } => "Centre line",
            Annotation::HoleCallout { .. } => "Hole callout",
            Annotation::ChamferCallout { .. } => "Chamfer callout",
            Annotation::Ordinate { .. } => "Ordinate dimension",
            Annotation::Section { .. } => "Section mark",
            Annotation::Elevation { .. } => "Elevation mark",
            Annotation::Grid { .. } => "Grid line",
            Annotation::Spot { what, .. } => match what {
                SpotKind::Level { .. } => "Level",
                SpotKind::Coordinates { .. } => "Coordinates",
                SpotKind::Slope { .. } => "Slope",
            },
        }
    }

    /// The annotation moved, turned or mirrored by the affine map `f`: its free positions (a
    /// note's text and free leader tips, a section or elevation mark) and the offsets of
    /// labels from their geometry. What it points at on the geometry is left as it is.
    pub fn mapped(&self, f: &dyn Fn(DVec2) -> DVec2) -> Annotation {
        let origin = f(DVec2::ZERO);
        let lin = |v: DVec2| f(v) - origin;
        let mirrored = lin(DVec2::X).perp_dot(lin(DVec2::Y)) < 0.0;
        let mut a = self.clone();
        match &mut a {
            Annotation::Note { at, leaders, .. } => {
                match leaders.first().map(|l| l.to) {
                    None => *at = f(*at),
                    // From a free tip: the text keeps its place from the tip's new place.
                    Some(Anchor::Free(p)) => *at = f(p + *at) - f(p),
                    Some(_) => *at = lin(*at),
                }
                for l in leaders {
                    if let Anchor::Free(p) = &mut l.to {
                        *p = f(*p);
                    }
                }
            }
            Annotation::HoleCallout { at, .. } | Annotation::ChamferCallout { at, .. } => {
                *at = lin(*at);
            }
            Annotation::Ordinate { .. }
            | Annotation::CentreMark { .. }
            | Annotation::Centreline { .. } => {}
            Annotation::Section {
                a, b, via, flip, ..
            } => {
                for p in [a, b].into_iter().chain(via) {
                    *p = f(*p);
                }
                // Mirrored, the side it looks to swaps.
                if mirrored {
                    *flip = !*flip;
                }
            }
            Annotation::Elevation {
                at,
                angle,
                more,
                set,
                ..
            } => {
                *at = f(*at);
                let first = std::iter::once((angle, &mut set.range));
                let others = more.iter_mut().map(|m| (&mut m.angle, &mut m.range));
                for (angle, range) in first.chain(others) {
                    // (A range a map would make none of is let go.)
                    *range = range
                        .map(|r| r.mapped(*angle, lin, mirrored))
                        .filter(MarkRange::holds);
                    let d = lin(DVec2::from_angle(angle.to_radians()));
                    *angle = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                }
            }
            // (Its line runs the same way in the mirror, so left of it is the other side.)
            Annotation::Grid { shift, .. } => {
                if mirrored {
                    *shift = shift.map(|s| if s == 0.0 { 0.0 } else { -s });
                }
            }
            // (A turn or a mirror takes the label round its point; its distance is paper.)
            Annotation::Spot {
                at, label, what, ..
            } => {
                if !matches!(what, SpotKind::Level { .. }) {
                    // (Only moved, it is left exactly as it is.)
                    let turned = lin(*label);
                    if turned.distance(*label) > 1e-9 * label.length() {
                        let far = DVec2::splat(SPOT_REACH);
                        *label = (turned.normalize_or_zero() * label.length()).clamp(-far, far);
                    }
                } else if lin(DVec2::X).x < 0.0 {
                    // (It stands to one side of its point or the other.)
                    label.x = -label.x;
                }
                if let Anchor::Free(p) = at {
                    *p = f(*p);
                }
            }
        }
        a
    }

    /// The annotation on other geometry: `map` gives each entity's counterpart. A note's
    /// leader to geometry without one keeps its tip where it is now (`pos` says where an anchor
    /// is); other annotations need all their geometry (`None` otherwise).
    pub fn with_entities(
        &self,
        map: &dyn Fn(EntityId) -> Option<EntityId>,
        pos: &dyn Fn(&Anchor) -> Option<DVec2>,
    ) -> Option<Annotation> {
        let mut a = self.clone();
        match &mut a {
            Annotation::Note { leaders, .. } => {
                for l in leaders {
                    l.to = match l.to {
                        Anchor::Free(p) => Anchor::Free(p),
                        Anchor::Point(e) => match map(e) {
                            Some(to) => Anchor::Point(to),
                            None => Anchor::Free(pos(&l.to)?),
                        },
                        Anchor::Curve { curve, t } => match map(curve) {
                            Some(to) => Anchor::Curve { curve: to, t },
                            None => Anchor::Free(pos(&l.to)?),
                        },
                    };
                }
            }
            Annotation::CentreMark { curve } | Annotation::HoleCallout { curve, .. } => {
                *curve = map(*curve)?;
            }
            Annotation::Centreline { a, b } => {
                *a = map(*a)?;
                *b = map(*b)?;
            }
            Annotation::ChamferCallout { line, .. } | Annotation::Grid { line, .. } => {
                *line = map(*line)?;
            }
            Annotation::Ordinate { origin, point, .. } => {
                *origin = map(*origin)?;
                *point = map(*point)?;
            }
            Annotation::Section { .. } | Annotation::Elevation { .. } => {}
            Annotation::Spot { at, what, .. } => {
                *at = match *at {
                    Anchor::Free(p) => Anchor::Free(p),
                    Anchor::Point(e) => Anchor::Point(map(e)?),
                    Anchor::Curve { curve, t } => Anchor::Curve {
                        curve: map(curve)?,
                        t,
                    },
                };
                // (Copied without its datum, it reads from the same one.)
                if let Some(from) = what.from() {
                    *what = what.measured_from(Some(map(from).unwrap_or(from)));
                }
            }
        }
        Some(a)
    }

    pub(crate) fn replace_entity(&mut self, from: EntityId, into: EntityId) {
        let swap = |e: &mut EntityId| {
            if *e == from {
                *e = into;
            }
        };
        match self {
            Annotation::Note { leaders, .. } => {
                for l in leaders {
                    match &mut l.to {
                        Anchor::Point(e) | Anchor::Curve { curve: e, .. } => swap(e),
                        Anchor::Free(_) => {}
                    }
                }
            }
            Annotation::CentreMark { curve } | Annotation::HoleCallout { curve, .. } => swap(curve),
            Annotation::Centreline { a, b } => {
                swap(a);
                swap(b);
            }
            Annotation::ChamferCallout { line, .. } | Annotation::Grid { line, .. } => swap(line),
            Annotation::Ordinate { origin, point, .. } => {
                swap(origin);
                swap(point);
            }
            Annotation::Section { .. } | Annotation::Elevation { .. } => {}
            Annotation::Spot { at, what, .. } => {
                if let Anchor::Point(e) | Anchor::Curve { curve: e, .. } = at {
                    swap(e);
                }
                if what.from() == Some(from) {
                    *what = what.measured_from(Some(into));
                }
            }
        }
    }
}

/// A dimension's tolerance. Deviations are added to (`upper`) and subtracted from (`lower`)
/// the nominal value.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Tolerance {
    #[default]
    None,
    /// `25 ±0.1`
    Symmetric(f64),
    /// `25 +0.1 / −0.05`, stacked.
    Deviation { upper: f64, lower: f64 },
    /// The limits `25.1 / 24.95`, stacked.
    Limits { upper: f64, lower: f64 },
    /// An ISO fit such as `H7` or `g6`.
    Fit(String),
}

impl Tolerance {
    pub fn label(&self) -> &'static str {
        match self {
            Tolerance::None => "None",
            Tolerance::Symmetric(_) => "Symmetric",
            Tolerance::Deviation { .. } => "Deviation",
            Tolerance::Limits { .. } => "Limits",
            Tolerance::Fit(_) => "Fit",
        }
    }
}

/// Where a linear dimension's label sits once dragged off its line (#780): `at` is paper mm
/// from the middle of the dimension line, along it (toward its second end) and across it (a
/// quarter turn counter-clockwise from along, in the model), so the label follows the
/// dimension as its geometry and line move. `leader` draws a line from the label back to the
/// dimension line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelSpot {
    pub at: glam::DVec2,
    pub leader: bool,
}

/// Text around a dimension's value: a prefix (`4×`), a suffix (`THRU`), a tolerance, a line
/// of text under the dimension line (`TO FACE OF STUD`), and text shown instead of the value
/// (`EQ`; the dimension still holds its value).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimNote {
    pub prefix: String,
    pub suffix: String,
    pub tolerance: Tolerance,
    /// Over the dimension line, and under it.
    pub above: String,
    pub below: String,
    pub text: String,
}

impl DimNote {
    pub fn is_empty(&self) -> bool {
        self.prefix.is_empty()
            && self.suffix.is_empty()
            && self.tolerance == Tolerance::None
            && self.above.is_empty()
            && self.below.is_empty()
            && self.text.is_empty()
    }
}

/// A dimension or an annotation, for what applies to both (whether it is shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AnnotationRef {
    Dimension(crate::ConstraintId),
    Annotation(AnnotationId),
}

/// Where a dimension or annotation is shown: on the canvas, and on sheets (and so in
/// print and export). Hiding one never changes the geometry: a hidden dimension still holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub canvas: bool,
    pub sheets: bool,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            canvas: true,
            sheets: true,
        }
    }
}

impl Shown {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standard {
    #[default]
    Iso,
    Asme,
    /// Architectural practice rather than a mechanical standard: ticks for arrowheads and
    /// smaller text ([`DraftStyle::architectural`]).
    Architectural,
}

impl Standard {
    pub fn label(self) -> &'static str {
        match self {
            Standard::Iso => "ISO 129",
            Standard::Asme => "ASME Y14.5",
            Standard::Architectural => "Architectural",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowStyle {
    /// A filled, closed arrowhead.
    #[default]
    Closed,
    Open,
    /// An architectural tick (oblique stroke).
    Tick,
    Dot,
    /// A tick with a width of its own.
    HeavyTick,
    /// A ring.
    OpenDot,
    /// A filled square.
    Box,
    /// A filled datum triangle, its base on the tip.
    Triangle,
    /// An open oval.
    Loop,
    None,
}

impl ArrowStyle {
    pub const ALL: [ArrowStyle; 10] = [
        ArrowStyle::Closed,
        ArrowStyle::Open,
        ArrowStyle::Tick,
        ArrowStyle::HeavyTick,
        ArrowStyle::Dot,
        ArrowStyle::OpenDot,
        ArrowStyle::Box,
        ArrowStyle::Triangle,
        ArrowStyle::Loop,
        ArrowStyle::None,
    ];

    /// Whether it sits on the tip, the same whichever way the line runs.
    pub fn centred(self) -> bool {
        matches!(
            self,
            ArrowStyle::Tick
                | ArrowStyle::HeavyTick
                | ArrowStyle::Dot
                | ArrowStyle::OpenDot
                | ArrowStyle::Box
                | ArrowStyle::None
        )
    }

    /// Whether it is never turned round to point in from outside a short dimension.
    pub fn fits_any_length(self) -> bool {
        matches!(
            self,
            ArrowStyle::Tick | ArrowStyle::HeavyTick | ArrowStyle::None
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            ArrowStyle::Closed => "Closed arrow",
            ArrowStyle::Open => "Open arrow",
            ArrowStyle::Tick => "Tick",
            ArrowStyle::Dot => "Dot",
            ArrowStyle::HeavyTick => "Heavy tick",
            ArrowStyle::OpenDot => "Open dot",
            ArrowStyle::Box => "Box",
            ArrowStyle::Triangle => "Triangle",
            ArrowStyle::Loop => "Loop",
            ArrowStyle::None => "None",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ArrowStyle::Closed => "closed",
            ArrowStyle::Open => "open",
            ArrowStyle::Tick => "tick",
            ArrowStyle::Dot => "dot",
            ArrowStyle::HeavyTick => "heavy_tick",
            ArrowStyle::OpenDot => "open_dot",
            ArrowStyle::Box => "box",
            ArrowStyle::Triangle => "triangle",
            ArrowStyle::Loop => "loop",
            ArrowStyle::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == s)
    }
}

/// How section and elevation marks are drawn. Each is a circle with a wedge pointing the way
/// the mark looks, the wedge's sides tangent to the circle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkStyle {
    /// A ring with a solid wedge; the label over a short rule, the sheet under it.
    Ring,
    /// The circle and wedge as one solid shape, the label and sheet cut out of it.
    #[default]
    Solid,
    /// A ring with a solid wedge holding the label alone; the sheet written beside it.
    Caption,
}

impl MarkStyle {
    pub const ALL: [MarkStyle; 3] = [MarkStyle::Ring, MarkStyle::Solid, MarkStyle::Caption];

    pub fn label(self) -> &'static str {
        match self {
            MarkStyle::Ring => "Teardrop ring",
            MarkStyle::Solid => "Solid teardrop",
            MarkStyle::Caption => "Ring with caption",
        }
    }

    /// What the style looks like, in a line (for tooltips).
    pub fn description(self) -> &'static str {
        match self {
            MarkStyle::Ring => {
                "A ring with a solid pointer; the label over a short rule, the sheet under it"
            }
            MarkStyle::Solid => {
                "One solid teardrop; the label and the sheet cut out of it in the paper's colour"
            }
            MarkStyle::Caption => {
                "A ring with a solid pointer holding the label alone; the sheet beside the ring"
            }
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            MarkStyle::Ring => "ring",
            MarkStyle::Solid => "solid",
            MarkStyle::Caption => "caption",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == s)
    }
}

/// Where a linear dimension's value goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DimTextAt {
    /// Above its line and parallel to it (ISO).
    #[default]
    Above,
    /// In a break in the line, parallel to it.
    InLine,
    /// Under the line, parallel to it.
    Below,
    /// Level, in a break in the line (ASME).
    Horizontal,
}

impl DimTextAt {
    pub const ALL: [DimTextAt; 4] = [Self::Above, Self::InLine, Self::Below, Self::Horizontal];

    pub fn label(self) -> &'static str {
        match self {
            Self::Above => "Above",
            Self::InLine => "In line",
            Self::Below => "Below",
            Self::Horizontal => "Horizontal",
        }
    }

    /// Turned with the line.
    pub fn along(self) -> bool {
        self != Self::Horizontal
    }

    /// Off the line, on one side of it.
    pub fn beside(self) -> bool {
        matches!(self, Self::Above | Self::Below)
    }
}

/// Which of a dimension's extension lines are drawn: the start is at the first point measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtensionLines {
    #[default]
    Both,
    Start,
    End,
    None,
}

impl ExtensionLines {
    pub const ALL: [ExtensionLines; 4] = [Self::Both, Self::Start, Self::End, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "Both",
            Self::Start => "Start only",
            Self::End => "End only",
            Self::None => "None",
        }
    }

    /// Its name in files.
    pub fn key(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Start => "start",
            Self::End => "end",
            Self::None => "none",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.key() == s)
    }

    /// Whether the one at the start (0) or the end (1) is drawn.
    pub fn shows(self, end: usize) -> bool {
        match self {
            Self::Both => true,
            Self::Start => end == 0,
            Self::End => end == 1,
            Self::None => false,
        }
    }
}

/// The longest a fixed extension line is (mm on paper).
pub const EXTENSION_MOST: f64 = 1000.0;

/// How dimensions and annotations are drawn: an ISO or ASME preset, adjustable. Sizes are
/// millimetres on paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DraftStyle {
    pub standard: Standard,
    pub text_height: f64,
    pub arrow: ArrowStyle,
    /// The head at a dimension's second end; `None` is the same as `arrow`. Only a
    /// dimension's own setting: the drawing's style never has one.
    pub arrow_far: Option<ArrowStyle>,
    pub arrow_size: f64,
    /// Gap between the geometry and an extension line.
    pub extension_gap: f64,
    /// How far extension lines run past the dimension line.
    pub extension_overshoot: f64,
    /// Which extension lines are drawn, and how far back from the dimension line each runs
    /// (its part past the line not counted); 0: to the geometry.
    pub extensions: ExtensionLines,
    pub extension_length: f64,
    /// What a dimension's lines print at.
    pub line_weight: LineWeight,
    pub text_at: DimTextAt,
    /// The background is hidden behind a dimension's text.
    pub text_mask: bool,
    /// A driven (reference) dimension's value is in brackets, as mechanical standards have it
    /// and architects' drawings don't. The drawing's alone: no dimension sets its own.
    pub brackets: bool,
    /// Pad decimals to the display precision (`1.500`).
    pub trailing_zeros: bool,
    /// Write `0.5` rather than `.5`.
    pub leading_zero: bool,
    /// Also show the value in these units, in brackets.
    pub alt_units: Option<LengthFormat>,
    /// The unit, the decimal places and the step (mm) a value is written in, where they aren't
    /// as the drawing's units say, and how an angle is. Only a dimension's own settings: the
    /// drawing's style never has them.
    pub unit: Option<LengthFormat>,
    pub decimals: Option<u8>,
    pub round: Option<f64>,
    pub angles: AngleFormat,
    /// The drawing scale as 1 : `scale` (drafting hatch patterns are scaled by it).
    pub scale: f64,
    /// The colour dimensions and notes are drawn in on the canvas; `None` is the theme's
    /// (white on the dark canvas, charcoal on the light one).
    pub color: Option<crate::Rgb>,
    /// How section and elevation marks are drawn (the drawing's alone: no annotation sets
    /// its own).
    pub mark: MarkStyle,
}

impl DraftStyle {
    pub fn iso() -> Self {
        Self {
            standard: Standard::Iso,
            text_height: 3.5,
            arrow: ArrowStyle::Closed,
            arrow_far: None,
            arrow_size: 2.5,
            extension_gap: 0.8,
            extension_overshoot: 2.0,
            extensions: ExtensionLines::Both,
            extension_length: 0.0,
            line_weight: LineWeight::DIMENSION,
            text_at: DimTextAt::Above,
            text_mask: true,
            brackets: true,
            trailing_zeros: false,
            leading_zero: true,
            alt_units: None,
            unit: None,
            decimals: None,
            round: None,
            angles: AngleFormat::Decimal,
            scale: 1.0,
            color: None,
            mark: MarkStyle::Solid,
        }
    }

    pub fn asme() -> Self {
        Self {
            standard: Standard::Asme,
            text_height: 3.175,
            arrow: ArrowStyle::Closed,
            arrow_far: None,
            arrow_size: 3.175,
            extension_gap: 1.5,
            extension_overshoot: 3.175,
            extensions: ExtensionLines::Both,
            extension_length: 0.0,
            line_weight: LineWeight::DIMENSION,
            text_at: DimTextAt::Horizontal,
            text_mask: true,
            brackets: true,
            trailing_zeros: false,
            leading_zero: true,
            alt_units: None,
            unit: None,
            decimals: None,
            round: None,
            angles: AngleFormat::Decimal,
            scale: 1.0,
            color: None,
            mark: MarkStyle::Solid,
        }
    }

    /// The height new text takes in the model: the drafting text height (a cap height on
    /// paper) at the drawing scale, so it prints at that height in a view at the drawing
    /// scale. The Text tool, paste, the AI link and scripts all start from it.
    pub fn text_world_height(&self) -> f64 {
        self.text_height * self.scale
    }

    /// How architectural drawings are commonly dimensioned: ticks, text over the line, and
    /// the smallest text that prints clearly. In round millimetres, or (`imperial`) in the
    /// fractions of an inch an imperial office draws by: text 2.5 mm or 3/32", ticks 2.5 mm
    /// or 1/8", a gap of 1.5 mm or 1/16" at the geometry, and extension lines 2.5 mm or
    /// 3/32" past the dimension line.
    pub fn architectural(imperial: bool) -> Self {
        const INCH: f64 = 25.4;
        let (text, tick, gap, past) = if imperial {
            (
                INCH * 3.0 / 32.0,
                INCH / 8.0,
                INCH / 16.0,
                INCH * 3.0 / 32.0,
            )
        } else {
            (2.5, 2.5, 1.5, 2.5)
        };
        Self {
            standard: Standard::Architectural,
            text_height: text,
            arrow: ArrowStyle::Tick,
            arrow_size: tick,
            extension_gap: gap,
            extension_overshoot: past,
            text_at: DimTextAt::Above,
            brackets: false,
            ..Self::iso()
        }
    }

    /// A standard's preset. The architectural one comes in millimetres here: see
    /// [`Self::preset_in`] for a drawing in feet and inches.
    pub fn preset(standard: Standard) -> Self {
        Self::preset_in(standard, false)
    }

    /// A standard's preset, for a drawing in millimetres or (`imperial`) in feet and inches:
    /// only the architectural one differs by it.
    pub fn preset_in(standard: Standard, imperial: bool) -> Self {
        match standard {
            Standard::Iso => Self::iso(),
            Standard::Asme => Self::asme(),
            Standard::Architectural => Self::architectural(imperial),
        }
    }
}

/// How an angle is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AngleFormat {
    /// `45.5°`
    #[default]
    Decimal,
    /// `45°30'0"`
    Dms,
}

impl AngleFormat {
    pub const ALL: [AngleFormat; 2] = [AngleFormat::Decimal, AngleFormat::Dms];

    pub fn label(self) -> &'static str {
        match self {
            AngleFormat::Decimal => "Decimal degrees",
            AngleFormat::Dms => "Degrees, minutes, seconds",
        }
    }

    /// Its name in files.
    pub fn key(self) -> &'static str {
        match self {
            AngleFormat::Decimal => "decimal",
            AngleFormat::Dms => "dms",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// The most decimal places a dimension sets for itself.
pub const MOST_DECIMALS: u8 = 8;

/// What one dimension or annotation sets for itself, over the drawing's style. Each `None`
/// follows the drawing; the standard, the scale and the mark style are the drawing's alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StyleOverride {
    /// The named style it follows, if any: a change of that reaches those of these settings
    /// that are the style's ([`crate::Document::set_named_style`]). They are all written out
    /// here, so nothing that draws it need look the style up.
    pub named: Option<crate::StyleId>,
    pub text_height: Option<f64>,
    pub arrow: Option<ArrowStyle>,
    /// The head at the second end, where it is not the first one's.
    pub arrow_far: Option<ArrowStyle>,
    pub arrow_size: Option<f64>,
    pub extension_gap: Option<f64>,
    pub extension_overshoot: Option<f64>,
    pub extensions: Option<ExtensionLines>,
    pub extension_length: Option<f64>,
    pub line_weight: Option<LineWeight>,
    pub text_at: Option<DimTextAt>,
    pub text_mask: Option<bool>,
    pub trailing_zeros: Option<bool>,
    pub leading_zero: Option<bool>,
    /// `Some(None)`: no alternate units, whatever the drawing shows.
    pub alt_units: Option<Option<LengthFormat>>,
    /// The unit its lengths are written in, over the drawing's.
    pub unit: Option<LengthFormat>,
    /// Decimal places, of a length or an angle (of its seconds, in degrees, minutes and
    /// seconds).
    pub decimals: Option<u8>,
    /// Lengths are written to the nearest of this many mm.
    pub round: Option<f64>,
    pub angles: Option<AngleFormat>,
    /// `Some(None)`: the theme's colour, whatever the drawing's is.
    pub color: Option<Option<crate::Rgb>>,
}

impl StyleOverride {
    /// Nothing overridden: it follows the drawing entirely.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// How many settings are overridden.
    pub fn count(&self) -> usize {
        self.changed_from(&Self::default())
    }

    /// How many settings aren't as `from` has them.
    pub fn changed_from(&self, from: &Self) -> usize {
        [
            self.text_height != from.text_height,
            self.arrow != from.arrow,
            self.arrow_far != from.arrow_far,
            self.arrow_size != from.arrow_size,
            self.extension_gap != from.extension_gap,
            self.extension_overshoot != from.extension_overshoot,
            self.extensions != from.extensions,
            self.extension_length != from.extension_length,
            self.line_weight != from.line_weight,
            self.text_at != from.text_at,
            self.text_mask != from.text_mask,
            self.trailing_zeros != from.trailing_zeros,
            self.leading_zero != from.leading_zero,
            self.alt_units != from.alt_units,
            self.unit != from.unit,
            self.decimals != from.decimals,
            self.round != from.round,
            self.angles != from.angles,
            self.color != from.color,
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
    }

    /// The drawing's style with these settings in place of its own.
    pub fn apply(&self, style: &DraftStyle) -> DraftStyle {
        DraftStyle {
            text_height: self.text_height.unwrap_or(style.text_height),
            arrow: self.arrow.unwrap_or(style.arrow),
            arrow_far: self.arrow_far.or(style.arrow_far),
            arrow_size: self.arrow_size.unwrap_or(style.arrow_size),
            extension_gap: self.extension_gap.unwrap_or(style.extension_gap),
            extension_overshoot: self
                .extension_overshoot
                .unwrap_or(style.extension_overshoot),
            extensions: self.extensions.unwrap_or(style.extensions),
            extension_length: self.extension_length.unwrap_or(style.extension_length),
            line_weight: self.line_weight.unwrap_or(style.line_weight),
            text_at: self.text_at.unwrap_or(style.text_at),
            text_mask: self.text_mask.unwrap_or(style.text_mask),
            trailing_zeros: self.trailing_zeros.unwrap_or(style.trailing_zeros),
            leading_zero: self.leading_zero.unwrap_or(style.leading_zero),
            alt_units: self.alt_units.unwrap_or(style.alt_units),
            unit: self.unit.or(style.unit),
            decimals: self.decimals.or(style.decimals),
            round: self.round.or(style.round),
            angles: self.angles.unwrap_or(style.angles),
            color: self.color.unwrap_or(style.color),
            ..*style
        }
    }
}

impl DraftStyle {
    /// `units` with this style's own unit and decimal places in place.
    pub fn units(&self, units: &Units) -> Units {
        Units {
            length: self.unit.unwrap_or(units.length),
            decimals: self.decimals.unwrap_or(units.decimals),
            angle_decimals: self.decimals.unwrap_or(units.angle_decimals),
            ..*units
        }
    }

    /// `mm` to the nearest of the style's steps, if it has one.
    fn rounded(&self, mm: f64) -> f64 {
        match self.round {
            Some(step) if step > 0.0 => (mm / step).round() * step + 0.0,
            _ => mm,
        }
    }

    /// A tolerance on a length, or a limit of one, as [`length`](Self::length) writes a value
    /// but not to the style's step, and as finely as it takes to say what the drawing's own
    /// units would: rounded as the value is, it could come to nothing, or to more than it is.
    pub fn tolerance(&self, units: &Units, mm: f64) -> String {
        let own = self.units(units);
        if self.unit.is_none() && self.decimals.is_none() || own.is_exact(mm) {
            return self.write(&own, mm);
        }
        // (Where the drawing's units would round it too, it needn't be nearer than they are.)
        let step = units.length_step();
        let near = if units.is_exact(mm) {
            0.1 * step
        } else {
            0.5 * step
        };
        let finer_fractions = own.length.is_fractional().then(|| {
            let known = crate::units::FRACTIONS.into_iter();
            known
                .filter(|f| *f > own.fraction)
                .map(|fraction| Units { fraction, ..own })
        });
        // (What no fraction of an inch says is in decimals of one.)
        let in_decimals = match own.length {
            LengthFormat::Architectural | LengthFormat::FractionalInch => Units {
                length: LengthFormat::Inch,
                decimals: 0,
                ..own
            },
            _ => own,
        };
        let places =
            (in_decimals.decimals..=MOST_DECIMALS.max(in_decimals.decimals)).map(|decimals| {
                Units {
                    decimals,
                    ..in_decimals
                }
            });
        let says = |u: &Units| {
            let s = u.length_step();
            u.is_exact(mm)
                || (!u.length.is_fractional() && ((mm / s).round() * s - mm).abs() <= near)
        };
        let mut all = finer_fractions.into_iter().flatten().chain(places.clone());
        let fine = all
            .find(says)
            .or_else(|| places.clone().next_back())
            .unwrap_or(own);
        self.write(&fine, mm)
    }

    /// A tolerance on an angle, or a limit of one, likewise.
    pub fn angle_tolerance(&self, units: &Units, degrees: f64) -> String {
        let mut fine = *self;
        if self.angles == AngleFormat::Decimal && !self.is_exact_angle(units, degrees) {
            fine.decimals = self.decimals.map(|d| d.max(units.angle_decimals));
        }
        fine.angle(units, degrees)
    }

    /// An angle as dimensions show it under this style.
    pub fn angle(&self, units: &Units, degrees: f64) -> String {
        match self.angles {
            AngleFormat::Decimal => self.units(units).format_angle(degrees),
            AngleFormat::Dms => Units::format_dms(degrees, self.decimals.unwrap_or(0)),
        }
    }

    /// Whether [`length`](Self::length) shows `mm` without rounding it.
    pub fn is_exact(&self, units: &Units, mm: f64) -> bool {
        self.units(units).is_exact(mm) && self.is_on_step(units, mm)
    }

    /// Whether `mm` is on one of the style's steps, as finely as either its own units or the
    /// drawing's tell (always, without one).
    fn is_on_step(&self, units: &Units, mm: f64) -> bool {
        let to = self.rounded(mm);
        [*units, self.units(units)]
            .iter()
            .all(|u| u.is_same_length(to, mm))
    }

    /// Whether [`angle`](Self::angle) shows `degrees` without rounding it.
    pub fn is_exact_angle(&self, units: &Units, degrees: f64) -> bool {
        match self.angles {
            AngleFormat::Decimal => self.units(units).is_exact_angle(degrees),
            AngleFormat::Dms => Units::is_exact_dms(degrees, self.decimals.unwrap_or(0)),
        }
    }

    /// A length as dimensions show it under this style: the document's units, with trailing
    /// zeros padded to the display precision and the leading zero dropped if the style says
    /// so (decimal formats only).
    pub fn length(&self, units: &Units, mm: f64) -> String {
        self.write(&self.units(units), self.rounded(mm))
    }

    /// [`length`](Self::length), with a `~` before one the style's step rounds, so it isn't
    /// taken for what it is measured as: for what isn't a dimension, whose `~` says too that
    /// the places it is written to round it.
    pub fn stepped_length(&self, units: &Units, mm: f64) -> String {
        format!("{}{}", self.step_mark(units, mm), self.length(units, mm))
    }

    fn step_mark(&self, units: &Units, mm: f64) -> &'static str {
        match self.round {
            Some(_) if !self.is_on_step(units, mm) => "~",
            _ => "",
        }
    }

    /// `mm` in `units`, with this style's zeros.
    fn write(&self, units: &Units, mm: f64) -> String {
        let text = units.format_length(mm);
        if units.length.is_fractional() {
            return text;
        }
        let split = text
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(text.len());
        let (number, unit) = text.split_at(split);
        let mut number = number.to_owned();
        if self.trailing_zeros && units.decimals > 0 {
            let decimals = number.split_once('.').map_or(0, |(_, d)| d.len());
            if decimals == 0 {
                number.push('.');
            }
            for _ in decimals..usize::from(units.decimals) {
                number.push('0');
            }
        }
        if !self.leading_zero {
            if let Some(rest) = number.strip_prefix("0.") {
                number = format!(".{rest}");
            } else if let Some(rest) = number.strip_prefix("-0.") {
                number = format!("-.{rest}");
            }
        }
        format!("{number}{unit}")
    }

    /// A spot marker's value as it is written: `+2400`, `±0` or `-150`; `X` and `Y` on two
    /// lines; `1:12`, `8.3%` or `4.8°`.
    pub fn spot(&self, units: &Units, value: SpotValue) -> String {
        match value {
            SpotValue::Level(mm) => {
                let size = self.length(units, mm.abs());
                let mark = self.step_mark(units, mm);
                if size == self.length(units, 0.0) {
                    format!("{mark}±{size}")
                } else {
                    format!("{mark}{}{size}", if mm < 0.0 { '-' } else { '+' })
                }
            }
            SpotValue::Coordinates(p) => format!(
                "X {}\nY {}",
                self.stepped_length(units, p.x),
                self.stepped_length(units, p.y)
            ),
            SpotValue::Slope(downhill, show) => {
                let (run, rise) = (downhill.x.abs(), downhill.y.abs());
                // (To a tenth, as `12` and not `12.0`.)
                let tenth = |v: f64| {
                    let t = format!("{v:.1}");
                    t.strip_suffix(".0").map_or(t.clone(), str::to_owned)
                };
                let flat = rise <= run * 1e-9;
                let upright = run <= rise * 1e-9;
                match show {
                    SlopeFormat::Degrees => self.angle(units, rise.atan2(run).to_degrees()),
                    _ if upright => "Vertical".into(),
                    SlopeFormat::Percent => format!("{}%", tenth(100.0 * rise / run)),
                    SlopeFormat::Ratio if flat => "Level".into(),
                    SlopeFormat::Ratio if rise <= run => format!("1:{}", tenth(run / rise)),
                    SlopeFormat::Ratio => format!("{}:1", tenth(rise / run)),
                }
            }
        }
    }

    /// The value in the alternate units, if the style shows them (`[0.984"]`).
    pub fn alternate(&self, units: &Units, mm: f64) -> Option<String> {
        let length = self.alt_units?;
        let alt = Units { length, ..*units };
        // (Its unit, places and step are of the value, not of this.)
        let plain = Self {
            unit: None,
            decimals: None,
            round: None,
            ..*self
        };
        Some(format!("[{}]", plain.length(&alt, mm)))
    }
}

impl Default for DraftStyle {
    fn default() -> Self {
        Self::iso()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Constraint, Document, History};

    fn square(doc: &mut Document) -> Vec<EntityId> {
        let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect()
    }

    #[test]
    fn the_architectural_preset_is_ticks_and_small_text_in_either_units() {
        let (mm, inch) = (
            DraftStyle::architectural(false),
            DraftStyle::architectural(true),
        );
        for s in [mm, inch] {
            assert_eq!(s.standard, Standard::Architectural);
            assert_eq!((s.arrow, s.text_at), (ArrowStyle::Tick, DimTextAt::Above));
        }
        assert_eq!((mm.text_height, mm.arrow_size), (2.5, 2.5));
        // 3/32" text and 1/8" ticks.
        assert_eq!(inch.text_height, 25.4 * 3.0 / 32.0);
        assert_eq!(inch.arrow_size, 25.4 / 8.0);
        assert_eq!(DraftStyle::preset_in(Standard::Architectural, true), inch);
        assert_eq!(DraftStyle::preset(Standard::Iso), DraftStyle::iso());
    }

    #[test]
    fn what_an_elevation_sees_goes_with_its_mark() {
        let v = DVec2::new;
        let range = |left, right, depth| Some(MarkRange { left, right, depth });
        // Looking up the page, from 1 to its left to 3 to its right and 5 far; and to the
        // right, with no range.
        let mut mark = Annotation::Elevation {
            set: MarkSet {
                range: range(-1.0, 3.0, 5.0),
                ..Default::default()
            },
            at: v(2.0, 0.0),
            angle: 90.0,
            label: "1".into(),
            sheet: String::new(),
            view: None,
            more: vec![Arm {
                port: None,
                range: None,
                angle: 0.0,
                label: "2".into(),
                sheet: String::new(),
                view: None,
            }],
        };
        let seen = |a: &Annotation| a.arms().iter().map(|arm| arm.range).collect::<Vec<_>>();
        assert_eq!(seen(&mark), [range(-1.0, 3.0, 5.0), None]);
        // Moved or turned it is the same from the mark; twice the size, twice as much.
        let turn = |p: DVec2| v(-p.y, p.x) + v(10.0, 0.0);
        assert_eq!(seen(&mark.mapped(&turn)), [range(-1.0, 3.0, 5.0), None]);
        let twice = |p: DVec2| p * 2.0;
        assert_eq!(seen(&mark.mapped(&twice)), [range(-2.0, 6.0, 10.0), None]);
        // In a mirror, what was to its right is to its left.
        let mirror = |p: DVec2| v(-p.x, p.y);
        assert_eq!(seen(&mark.mapped(&mirror)), [range(-3.0, 1.0, 5.0), None]);
        // Each way has its own, and the cut a model is given says it.
        mark.set_range(1, range(0.0, 4.0, 2.5));
        mark.set_range(7, range(0.0, 1.0, 1.0));
        assert_eq!(seen(&mark), [range(-1.0, 3.0, 5.0), range(0.0, 4.0, 2.5)]);
        let cuts = crate::MarkCut::of(AnnotationId(1), &mark);
        assert_eq!(cuts[1].range, range(0.0, 4.0, 2.5));
        let mut all = mark.clone();
        all.set_range(1, None);
        let wider = crate::MarkCut::of(AnnotationId(1), &all);
        assert!(cuts[0].is_as(&wider[0]) && !cuts[1].is_as(&wider[1]));
        // One that is no range can't be kept.
        for none in [
            range(3.0, 3.0, 5.0),
            range(0.0, 1.0, 0.0),
            range(0.0, f64::NAN, 1.0),
        ] {
            assert!(!none.unwrap().holds());
        }
    }

    #[test]
    fn annotations_map_their_free_positions_and_entities() {
        let v = DVec2::new;
        let turn = |p: DVec2| v(-p.y, p.x);
        let mirror_x = |p: DVec2| v(-p.x, p.y);
        // A note from a free tip: the text keeps its place from the tip.
        let note = Annotation::Note {
            text: "A".into(),
            at: v(5.0, 0.0),
            leaders: vec![Leader::to(Anchor::Free(v(10.0, 0.0)))],
            style: NoteStyle::default(),
        };
        let Annotation::Note { at, leaders, .. } = note.mapped(&turn) else {
            panic!("the map keeps the annotation kind")
        };
        assert_eq!(leaders[0].to, Anchor::Free(v(0.0, 10.0)));
        assert!((at - v(0.0, 5.0)).length() < 1e-12, "{at}");
        // A section mark mirrored looks the other way; an elevation turns with the map.
        let section = Annotation::Section {
            set: Default::default(),
            a: v(1.0, 0.0),
            b: v(1.0, 5.0),
            via: vec![v(1.0, 2.0), v(3.0, 2.0)],
            label: "A".into(),
            sheet: String::new(),
            flip: false,
            view: None,
        };
        assert_eq!(
            section.mapped(&mirror_x).cutting_line(),
            [v(-1.0, 0.0), v(-1.0, 2.0), v(-3.0, 2.0), v(-1.0, 5.0)]
        );
        let Annotation::Section { a, b, flip, .. } = section.mapped(&mirror_x) else {
            panic!("the map keeps the annotation kind")
        };
        assert_eq!((a, b, flip), (v(-1.0, 0.0), v(-1.0, 5.0), true));
        let elevation = Annotation::Elevation {
            set: Default::default(),
            at: v(2.0, 0.0),
            angle: 0.0,
            label: "1".into(),
            sheet: String::new(),
            view: None,
            more: vec![Arm {
                port: None,
                range: None,
                angle: 270.0,
                label: "2".into(),
                sheet: String::new(),
                view: None,
            }],
        };
        let turned = elevation.mapped(&turn).arms();
        assert!(turned[1].angle.abs() < 1e-9 || (turned[1].angle - 360.0).abs() < 1e-9);
        let Annotation::Elevation { at, angle, .. } = elevation.mapped(&turn) else {
            panic!("the map keeps the annotation kind")
        };
        assert!((at - v(0.0, 2.0)).length() < 1e-12 && (angle - 90.0).abs() < 1e-9);
        // On other geometry: a leader to geometry with no counterpart keeps its tip.
        let (e1, e2) = (EntityId(1), EntityId(2));
        let leadered = Annotation::Note {
            text: "B".into(),
            at: v(1.0, 1.0),
            leaders: vec![Leader::to(Anchor::Point(e1)), Leader::to(Anchor::Point(e2))],
            style: NoteStyle::default(),
        };
        let map = |e: EntityId| (e == e1).then_some(EntityId(9));
        let pos = |_: &Anchor| Some(v(3.0, 3.0));
        let Some(Annotation::Note { leaders, .. }) = leadered.with_entities(&map, &pos) else {
            panic!("the map keeps the annotation kind")
        };
        assert_eq!(leaders[0].to, Anchor::Point(EntityId(9)));
        assert_eq!(leaders[1].to, Anchor::Free(v(3.0, 3.0)));
        // A centre mark needs its circle.
        let mark = Annotation::CentreMark { curve: e2 };
        assert_eq!(mark.with_entities(&map, &pos), None);
    }

    #[test]
    fn a_grid_survives_undo_and_is_listed_among_annotations() {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let lines = square(&mut doc);
        history.push(doc.commit("Square"));
        doc.begin();
        let grid = |name: &str| Annotation::Grid {
            line: lines[1],
            name: name.into(),
            heads: [false, true],
            shift: [0.0, 5.0],
        };
        let id = doc.add_annotation(grid("A")).unwrap();
        history.push(doc.commit("Grid line"));
        let listed: Vec<_> = doc.annotations().map(|(i, a)| (i, a.clone())).collect();
        assert_eq!(listed, [(id, grid("A"))]);
        assert_eq!(doc.grid_of(lines[1]), Some(id));
        assert_eq!(doc.grid_of(lines[0]), None);
        doc.begin();
        doc.set_annotation(id, grid("B")).unwrap();
        history.push(doc.commit("Rename"));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.annotation(id), Some(&grid("A")));
        assert!(history.undo(&mut doc));
        assert_eq!(doc.annotations().count(), 0);
        assert!(history.redo(&mut doc) && history.redo(&mut doc));
        assert_eq!(doc.annotation(id), Some(&grid("B")));
        // It goes with its line, and comes back with it.
        doc.begin();
        doc.delete([lines[1]]);
        history.push(doc.commit("Delete"));
        assert!(doc.annotation(id).is_none());
        assert!(history.undo(&mut doc));
        assert_eq!(doc.annotation(id), Some(&grid("B")));
        // Only a line can be one.
        let point = doc.add_point(DVec2::ZERO);
        assert!(
            doc.add_annotation(Annotation::Grid {
                line: point,
                name: "C".into(),
                heads: [true; 2],
                shift: [0.0; 2],
            })
            .is_err()
        );
    }

    /// A level on `at`, measured from `datum`.
    fn level(at: EntityId, datum: Option<EntityId>) -> Annotation {
        Annotation::Spot {
            at: Anchor::Point(at),
            what: SpotKind::Level { datum },
            label: DVec2::new(20.0, 0.0),
            prefix: String::new(),
            suffix: String::new(),
            text: String::new(),
        }
    }

    fn reads(doc: &Document, id: AnnotationId) -> String {
        let Some(Annotation::Spot { at, what, .. }) = doc.annotation(id) else {
            panic!("a spot marker");
        };
        let value = doc.spot_value(at, *what).expect("a value");
        doc.draft_style().spot(&doc.units(), value)
    }

    #[test]
    fn a_level_reads_the_height_above_its_datum_and_follows_the_point() {
        let mut doc = Document::new();
        let ground = doc.add_point(DVec2::new(0.0, 500.0));
        let floor = doc.add_point(DVec2::new(3000.0, 2900.0));
        let id = doc.add_annotation(level(floor, Some(ground))).unwrap();
        assert_eq!(reads(&doc, id), "+2400");
        doc.set_point(floor, DVec2::new(100.0, 350.0)).unwrap();
        assert_eq!(reads(&doc, id), "-150");
        doc.set_point(ground, DVec2::new(0.0, 350.0)).unwrap();
        assert_eq!(reads(&doc, id), "±0");
        // From the drawing's origin without a datum.
        doc.set_annotation(id, level(floor, None)).unwrap();
        assert_eq!(reads(&doc, id), "+350");
        // Merged into another point, it is that one's.
        let other = doc.add_point(DVec2::new(0.0, 40.0));
        doc.merge_points(floor, other).unwrap();
        assert_eq!(reads(&doc, id), "+40");
        // Without its datum it would read something else: it goes with it.
        doc.set_annotation(id, level(other, Some(ground))).unwrap();
        doc.begin();
        doc.delete([ground]);
        doc.commit("Delete");
        assert!(doc.annotation(id).is_none());
    }

    #[test]
    fn slopes_and_coordinates_read_as_written() {
        let mm = Units::default();
        let iso = DraftStyle::iso();
        let slope = |x: f64, y: f64, show| iso.spot(&mm, SpotValue::Slope(DVec2::new(x, y), show));
        use SlopeFormat::{Degrees, Percent, Ratio};
        for (x, y, ratio, percent, degrees) in [
            (1200.0, -100.0, "1:12", "8.3%", "4.76°"),
            (-125.0, -10.0, "1:12.5", "8%", "4.57°"),
            (100.0, -100.0, "1:1", "100%", "45°"),
            (100.0, -250.0, "2.5:1", "250%", "68.2°"),
            (100.0, 0.0, "Level", "0%", "0°"),
            (0.0, -100.0, "Vertical", "Vertical", "90°"),
        ] {
            assert_eq!(slope(x, y, Ratio), ratio);
            assert_eq!(slope(x, y, Percent), percent);
            assert_eq!(slope(x, y, Degrees), degrees);
        }
        let at = SpotValue::Coordinates(DVec2::new(1250.0, -30.0));
        assert_eq!(iso.spot(&mm, at), "X 1250\nY -30");
        let arch = Units::architectural();
        assert_eq!(
            iso.spot(&arch, SpotValue::Level(-18.5 * 25.4)),
            "-1'-6 1/2\""
        );
    }

    #[test]
    fn a_turned_marker_keeps_its_label_within_reach() {
        let mut doc = Document::new();
        let marker = |label| Annotation::Spot {
            at: Anchor::Free(DVec2::ZERO),
            what: SpotKind::Coordinates { base: None },
            label,
            prefix: String::new(),
            suffix: String::new(),
            text: String::new(),
        };
        let a = marker(DVec2::splat(8000.0));
        let turn = DVec2::from_angle(45f64.to_radians());
        let turned = a.mapped(&|p| turn.rotate(p));
        doc.add_annotation(turned).unwrap();
        // Moved, its label is exactly where it was.
        let moved = marker(DVec2::new(3.3, 0.7)).mapped(&|p| p + DVec2::new(1e6, 0.1));
        assert!(matches!(moved, Annotation::Spot { label, .. } if label == DVec2::new(3.3, 0.7)));
        for bad in [f64::NAN, 1e5] {
            assert!(doc.add_annotation(marker(DVec2::new(bad, 0.0))).is_err());
        }
    }

    #[test]
    fn a_slope_is_only_on_a_line() {
        let mut doc = Document::new();
        let (a, b) = (
            doc.add_point(DVec2::ZERO),
            doc.add_point(DVec2::new(1200.0, 100.0)),
        );
        let line = doc.add_line(a, b).unwrap();
        let circle = doc.add_circle(a, 5.0).unwrap();
        let slope = |at| Annotation::Spot {
            at,
            what: SpotKind::Slope {
                show: SlopeFormat::Ratio,
            },
            label: DVec2::new(0.0, 5.0),
            prefix: String::new(),
            suffix: String::new(),
            text: String::new(),
        };
        let on = |curve| slope(Anchor::Curve { curve, t: 0.5 });
        let id = doc.add_annotation(on(line)).unwrap();
        assert_eq!(reads(&doc, id), "1:12");
        for bad in [
            on(circle),
            slope(Anchor::Point(a)),
            slope(Anchor::Free(DVec2::ZERO)),
        ] {
            assert!(doc.add_annotation(bad).is_err());
        }
        // Whichever way the line runs, downhill is down.
        doc.set_point(b, DVec2::new(-300.0, 100.0)).unwrap();
        let Some(Annotation::Spot { at, what, .. }) = doc.annotation(id) else {
            panic!("the slope");
        };
        assert_eq!(
            doc.spot_value(at, *what),
            Some(SpotValue::Slope(
                DVec2::new(300.0, -100.0),
                SlopeFormat::Ratio
            ))
        );
        // A line that becomes an arc has no slope.
        doc.begin();
        let center = doc.add_point(DVec2::new(-150.0, 900.0));
        doc.set_entity_kind(
            line,
            crate::EntityKind::Arc {
                center,
                start: a,
                end: b,
            },
        )
        .unwrap();
        doc.commit("Arc");
        assert!(doc.annotation(id).is_none());
    }

    #[test]
    fn deleting_a_view_unlinks_the_arm_that_pointed_at_it() {
        let mut doc = Document::new();
        let mut history = History::default();
        let crop = crate::Bounds {
            min: DVec2::ZERO,
            max: DVec2::splat(100.0),
        };
        let [north, west, east] =
            ["North", "West", "East"].map(|n| doc.add_view(crate::View::new(n, crop, 10.0)));
        let arm = |angle, label: &str, view| Arm {
            port: None,
            range: None,
            angle,
            label: label.into(),
            sheet: String::new(),
            view: Some(view),
        };
        let id = doc
            .add_annotation(Annotation::Elevation {
                set: Default::default(),
                at: DVec2::ZERO,
                angle: 90.0,
                label: "1".into(),
                sheet: String::new(),
                view: Some(north),
                more: vec![arm(180.0, "2", west), arm(0.0, "3", east)],
            })
            .unwrap();
        for v in [north, west, east] {
            assert_eq!(doc.marks_of_view(v), [id]);
        }
        doc.begin();
        doc.remove_view(west);
        history.push(doc.commit("Delete view"));
        let links = |doc: &Document| -> Vec<Option<ViewId>> {
            let mark = doc.annotation(id).unwrap();
            mark.arms().iter().map(|arm| arm.view).collect()
        };
        assert_eq!(links(&doc), [Some(north), None, Some(east)]);
        assert!(doc.marks_of_view(west).is_empty());
        assert!(history.undo(&mut doc));
        assert_eq!(links(&doc), [Some(north), Some(west), Some(east)]);
        // The first way is no different.
        doc.remove_view(north);
        assert_eq!(links(&doc), [None, Some(west), Some(east)]);
    }

    #[test]
    fn fills_and_annotations_undo() {
        let mut doc = Document::new();
        let mut history = History::default();
        doc.begin();
        let lines = square(&mut doc);
        history.push(doc.commit("Square"));
        doc.begin();
        let fill = doc.add_fill(Fill::new(lines.clone(), DVec2::splat(5.0), FillKind::Solid));
        let note = doc
            .add_annotation(Annotation::Note {
                text: "Plate".into(),
                at: DVec2::new(3.0, 4.0),
                leaders: vec![Leader {
                    to: Anchor::Curve {
                        curve: lines[0],
                        t: 0.5,
                    },
                    end: LeaderEnd::Arrow,
                    shape: LeaderShape::Straight,
                    shoulder: true,
                    shoulder_len: Leader::SHOULDER,
                    size: None,
                    attach: Attach::Top,
                }],
                style: Default::default(),
            })
            .unwrap();
        history.push(doc.commit("Annotate"));
        assert!(doc.fill(fill).is_some());
        assert_eq!(
            doc.anchor_pos(&Anchor::Curve {
                curve: lines[0],
                t: 0.5
            }),
            Some(DVec2::new(5.0, 0.0))
        );
        history.undo(&mut doc);
        assert!(doc.fill(fill).is_none() && doc.annotation(note).is_none());
        history.redo(&mut doc);
        assert!(doc.fill(fill).is_some() && doc.annotation(note).is_some());
    }

    #[test]
    fn deleting_geometry_frees_notes_and_drops_marks() {
        let mut doc = Document::new();
        let lines = square(&mut doc);
        let c = doc.add_point(DVec2::new(5.0, 5.0));
        let circle = doc.add_circle(c, 2.0).unwrap();
        let mark = doc
            .add_annotation(Annotation::CentreMark { curve: circle })
            .unwrap();
        let note = doc
            .add_annotation(Annotation::Note {
                text: "Edge".into(),
                at: DVec2::new(0.0, -3.0),
                leaders: vec![Leader {
                    to: Anchor::Curve {
                        curve: lines[0],
                        t: 0.5,
                    },
                    end: LeaderEnd::Dot,
                    shape: LeaderShape::Straight,
                    shoulder: true,
                    shoulder_len: Leader::SHOULDER,
                    size: None,
                    attach: Attach::Top,
                }],
                style: Default::default(),
            })
            .unwrap();
        doc.delete([circle, lines[0]]);
        assert!(doc.annotation(mark).is_none());
        assert_eq!(
            doc.annotation(note),
            Some(&Annotation::Note {
                text: "Edge".into(),
                at: DVec2::new(5.0, -3.0),
                leaders: Vec::new(),
                style: Default::default(),
            })
        );
        // A fill goes with its whole boundary. With some of its curves left, it stays for the
        // editor to find its area again (#120).
        let fill = doc.add_fill(Fill::new(lines.clone(), DVec2::splat(5.0), FillKind::Solid));
        doc.delete([lines_first(&doc)]);
        assert!(doc.fill(fill).is_some());
        doc.delete(lines);
        assert!(doc.fill(fill).is_none());
    }

    #[test]
    fn a_note_loses_only_the_leaders_whose_geometry_goes() {
        let mut doc = Document::new();
        let lines = square(&mut doc);
        let on = |line, t| Leader::to(Anchor::Curve { curve: line, t });
        // Text 3 above the bottom edge's middle (5, 0); leaders to the bottom and the top.
        let note = doc
            .add_annotation(Annotation::Note {
                text: "Two".into(),
                at: DVec2::new(0.0, 3.0),
                leaders: vec![on(lines[0], 0.5), on(lines[2], 0.5)],
                style: Default::default(),
            })
            .unwrap();
        let text_at = |doc: &Document| match doc.annotation(note) {
            Some(Annotation::Note { at, leaders, .. }) => doc.note_text_pos(*at, leaders),
            _ => None,
        };
        assert_eq!(text_at(&doc), Some(DVec2::new(5.0, 3.0)));
        // The first leader's edge goes: the other leader stays, and so does the text.
        doc.delete([lines[0]]);
        let Some(Annotation::Note { leaders, .. }) = doc.annotation(note) else {
            panic!("the note stays");
        };
        assert_eq!(leaders.len(), 1);
        assert_eq!(leaders[0].to.entity(), Some(lines[2]));
        assert_eq!(text_at(&doc), Some(DVec2::new(5.0, 3.0)));
    }

    fn lines_first(doc: &Document) -> EntityId {
        doc.iter()
            .find(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .unwrap()
    }

    #[test]
    fn dimension_notes_go_with_their_dimension() {
        let mut doc = Document::new();
        let a = doc.add_point(DVec2::ZERO);
        let b = doc.add_point(DVec2::new(25.0, 0.0));
        let dim = doc
            .add_constraint(Constraint::Distance { a, b, value: 25.0 })
            .unwrap();
        doc.set_dim_note(
            dim,
            Some(DimNote {
                tolerance: Tolerance::Symmetric(0.1),
                ..DimNote::default()
            }),
        );
        assert!(doc.dim_note(dim).is_some());
        doc.set_dim_note(dim, Some(DimNote::default()));
        assert!(doc.dim_note(dim).is_none(), "an empty note is no note");
        doc.set_dim_note(
            dim,
            Some(DimNote {
                prefix: "2×".into(),
                ..DimNote::default()
            }),
        );
        doc.remove_constraint(dim);
        assert!(doc.dim_note(dim).is_none());
    }

    #[test]
    fn style_number_formats() {
        let mm = Units::default();
        let iso = DraftStyle::iso();
        assert_eq!(iso.length(&mm, 12.5), "12.5");
        let mut asme = DraftStyle::asme();
        asme.trailing_zeros = true;
        asme.leading_zero = false;
        let inch = Units {
            length: LengthFormat::Inch,
            ..Units::default()
        };
        assert_eq!(asme.length(&inch, 12.7), ".500\"");
        assert_eq!(asme.length(&inch, 25.4), "1.000\"");
        assert_eq!(asme.length(&mm, -0.5), "-.500");
        let arch = Units::architectural();
        assert_eq!(asme.length(&arch, 18.5 * 25.4), "1'-6 1/2\"");
        let mut dual = DraftStyle::iso();
        dual.alt_units = Some(LengthFormat::Inch);
        assert_eq!(dual.alternate(&mm, 25.4).as_deref(), Some("[1\"]"));
        assert_eq!(iso.alternate(&mm, 25.4), None);
    }

    #[test]
    fn merged_points_carry_annotations() {
        let mut doc = Document::new();
        let o = doc.add_point(DVec2::ZERO);
        let p = doc.add_point(DVec2::new(5.0, 2.0));
        let q = doc.add_point(DVec2::new(5.0, 2.0));
        let ord = doc
            .add_annotation(Annotation::Ordinate {
                origin: o,
                point: q,
                axis: OrdinateAxis::X,
                at: -5.0,
            })
            .unwrap();
        doc.merge_points(q, p).unwrap();
        assert!(matches!(
            doc.annotation(ord),
            Some(Annotation::Ordinate { point, .. }) if *point == p
        ));
    }

    #[test]
    fn a_dimension_rounds_to_its_own_increment_and_precision() {
        let mm = Units::default();
        let drawing = DraftStyle::iso();
        let with = |own: StyleOverride| own.apply(&drawing);
        let own = StyleOverride::default;
        // As the drawing has it, with nothing of its own.
        assert_eq!(drawing.length(&mm, 1234.5678), "1234.568");
        assert!(!drawing.is_exact(&mm, 1234.5678) && drawing.is_exact(&mm, 1234.567));
        // To two places, and to the nearest 5.
        let two = with(StyleOverride {
            decimals: Some(2),
            ..own()
        });
        assert_eq!(two.length(&mm, 1234.5678), "1234.57");
        assert!(!two.is_exact(&mm, 1234.567) && two.is_exact(&mm, 1234.56));
        let fives = with(StyleOverride {
            round: Some(5.0),
            ..own()
        });
        assert_eq!(fives.length(&mm, 1232.5), "1235");
        assert_eq!(fives.length(&mm, 1232.4), "1230");
        assert_eq!(fives.length(&mm, -1.0), "0", "never -0");
        assert!(!fives.is_exact(&mm, 1232.0) && fives.is_exact(&mm, 1235.0));
        // A solved value a hair off a step is on it.
        assert!(fives.is_exact(&mm, 1_234.999_999_99));
        // In metres of its own, zeros kept: a level.
        let metres = with(StyleOverride {
            unit: Some(LengthFormat::Metre),
            decimals: Some(3),
            trailing_zeros: Some(true),
            ..own()
        });
        assert_eq!(metres.length(&mm, 2400.0), "2.400");
        assert_eq!(metres.spot(&mm, SpotValue::Level(2400.0)), "+2.400");
        assert_eq!(metres.spot(&mm, SpotValue::Level(0.0)), "±0.000");
        assert_eq!(metres.spot(&mm, SpotValue::Level(-150.0)), "-0.150");
        // In inches of its own in a metric drawing, to the half.
        let halves = with(StyleOverride {
            unit: Some(LengthFormat::Architectural),
            round: Some(12.7),
            ..own()
        });
        assert_eq!(halves.length(&mm, 25.4 * 30.3), "2'-6 1/2\"");
        // A tolerance isn't rounded to the step, nor to nothing.
        let coarse = with(StyleOverride {
            round: Some(50.0),
            decimals: Some(0),
            ..own()
        });
        assert_eq!(coarse.tolerance(&mm, 0.25), "0.25");
        assert_eq!(coarse.tolerance(&mm, 2.0), "2");
        let bare_metres = with(StyleOverride {
            unit: Some(LengthFormat::Metre),
            decimals: Some(1),
            ..own()
        });
        assert_eq!(bare_metres.tolerance(&mm, 0.5), "0.0005");
        assert_eq!(
            drawing.tolerance(&mm, 0.0004),
            "0",
            "as it was, with nothing of its own"
        );
        // Nor to more than it is, in a drawing in fractions; nor to nothing in fractions.
        let arch = Units::architectural();
        let whole = with(StyleOverride {
            unit: Some(LengthFormat::Millimetre),
            decimals: Some(0),
            ..own()
        });
        assert_eq!(whole.tolerance(&arch, 25.4 / 16.0), "1.6");
        assert_eq!(whole.tolerance(&arch, 254.0 + 25.4 / 16.0), "255.6");
        assert_eq!(whole.tolerance(&arch, 5.0), "5");
        assert_eq!(halves.tolerance(&mm, 25.4 / 32.0), "1/32\"");
        assert_eq!(halves.tolerance(&mm, 0.127), "0.005\"");
        assert_ne!(halves.tolerance(&mm, 0.5), "0\"");
        // Off a step by what the drawing's units still show, it is rounded, however big it is.
        assert!(!fives.is_exact(&mm, 12_000.01) && fives.is_exact(&mm, 12_000.0));
        // What isn't a dimension says so where a step rounds it, and only there.
        assert_eq!(fives.stepped_length(&mm, 1232.0), "~1230");
        assert_eq!(fives.stepped_length(&mm, 1230.0), "1230");
        assert_eq!(two.stepped_length(&mm, 1234.5678), "1234.57");
        assert_eq!(fives.spot(&mm, SpotValue::Level(2.0)), "~±0");
        assert_eq!(fives.spot(&mm, SpotValue::Level(-2401.0)), "~-2400");
        let at = SpotValue::Coordinates(DVec2::new(12.0, 20.0));
        assert_eq!(fives.spot(&mm, at), "X ~10\nY 20");
        // The second units are the value's, not rounded with it.
        let dual = DraftStyle {
            alt_units: Some(LengthFormat::Inch),
            ..coarse
        };
        assert_eq!(dual.alternate(&mm, 30.0).as_deref(), Some("[1.181\"]"));
        // The unit is settled first, and the style of the drawing's is left alone.
        assert_eq!(two.angle(&mm, 33.6789), "33.68°");
        assert_eq!(coarse.angle(&mm, 33.6789), "34°");
        assert_eq!(coarse.angle_tolerance(&mm, 0.25), "0.25°");
    }

    #[test]
    fn an_angle_reads_in_degrees_minutes_seconds() {
        let mm = Units::default();
        let style = |decimals| {
            let own = StyleOverride {
                angles: Some(AngleFormat::Dms),
                decimals,
                ..Default::default()
            };
            own.apply(&DraftStyle::iso())
        };
        let read = |v: f64| style(None).angle(&mm, v);
        assert_eq!(read(45.5), "45°30'0\"");
        assert_eq!(read(0.0), "0°0'0\"");
        assert_eq!(read(33.690_067_5), "33°41'24\"");
        // Seconds that round up carry over, minutes too.
        assert_eq!(read(30.0 - 0.1 / 3600.0), "30°0'0\"");
        assert_eq!(read(59.0 / 60.0 + 59.9 / 3600.0), "1°0'0\"");
        assert_eq!(read(-12.25), "-12°15'0\"");
        assert_eq!(read(-0.1 / 3600.0), "0°0'0\"", "never -0");
        // Decimals are of the seconds.
        assert_eq!(
            style(Some(1)).angle(&mm, 1.0 / 60.0 + 59.9 / 3600.0),
            "0°1'59.9\""
        );
        assert_eq!(style(Some(1)).angle(&mm, 59.99 / 3600.0), "0°1'0.0\"");
        // Whether that is all of it, but for the noise a solve leaves.
        assert!(style(None).is_exact_angle(&mm, 45.5));
        assert!(style(None).is_exact_angle(&mm, 12.0 + 34.0 / 60.0 + 56.0 / 3600.0 + 1e-10));
        assert!(!style(None).is_exact_angle(&mm, 33.690_067_5));
        // A slope in degrees reads so too.
        let slope = SpotValue::Slope(DVec2::new(1.0, -1.0), SlopeFormat::Degrees);
        assert_eq!(style(None).spot(&mm, slope), "45°0'0\"");
    }
}
