//! Drawing on the paper itself: Line, Rectangle, Circle and Arc while a sheet is shown, which
//! make the sheet's own linework ([`SheetAnnotation::Line`]) in paper millimetres, tied to
//! nothing in the model, and Fill, which makes a filled area ([`SheetAnnotation::Region`]).
//! Also a picked one's grips, and its rows in the Inspector.
//!
//! On a sheet with no view entered these are what the model's Line, Rectangle, Circle, Arc
//! and Fill are, by the same keys, menus and names: picking a tool never leaves the sheet. A
//! message at the foot of the canvas says the line is the sheet's, and a tool with nothing
//! to draw on paper says it works in the model ([`DriftApp::tool_on_sheet`]). Inside an
//! entered view the tools are the model's.

use drift_core::{
    DVec2, LeaderEnd, LineType, LineWeight, PaperPen, PaperShape, PlacedView, Sheet,
    SheetAnnotation, SheetAnnotationId, SheetId,
};
use eframe::egui::{self, PointerButton};

use crate::app::drafting_ui::differ;
use crate::app::sheet_editor::SheetPick;
use crate::icons::Glyph;
use crate::overlay::ScreenMap;
use crate::sheet_symbols::SymbolPick;
use crate::*;
use drift_core::TableSource;

/// How near the pointer (screen points) a point on the paper takes it.
const SNAP_REACH: f32 = 10.0;
/// How far (screen points) the pointer may stray in a click.
const CLICK_REACH: f32 = 6.0;
/// How near the pointer a picked line's grip is taken hold of.
const GRIP_REACH: f32 = 7.0;
/// The steps Shift holds a line's direction to.
const ANGLE_STEP: f64 = std::f64::consts::FRAC_PI_4;

/// Said at the foot of a sheet for as long as a paper tool is in hand, beside a dot in the
/// warning colour: short, since it stays up while the tool is worked with.
pub(crate) const ON_THE_SHEET: &str = "Drawing on sheet";
/// Said, after its name, of a tool picked on a sheet that has nothing to do on paper.
pub(crate) const IN_THE_MODEL: &str = "works in the model";

/// What is drawn on the paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaperTool {
    /// A line, or with more clicks a polyline.
    Line,
    Rectangle,
    Circle,
    /// Centre, start, end; the way round follows the pointer.
    Arc,
    /// A filled area: a rectangle dragged, or a polygon clicked corner by corner.
    Fill,
    /// A symbol: one click, or a break line's two ends.
    Symbol(SymbolPick),
    /// A table: one click, its top left corner.
    Table(TableSource),
    /// A revision cloud: a rectangle dragged, or a polygon clicked corner by corner.
    Cloud,
}

impl PaperTool {
    /// The tools with a button of their own on the sheet's rail (symbols share one, and tables).
    pub(crate) const ALL: [PaperTool; 5] = [
        PaperTool::Line,
        PaperTool::Rectangle,
        PaperTool::Circle,
        PaperTool::Arc,
        PaperTool::Fill,
    ];

    /// What the model's tool `kind` is on a sheet's paper, if it has anything there. (The
    /// paper has one arc: each of the model's arcs is it.)
    pub(crate) fn of(kind: ToolKind) -> Option<Self> {
        match kind {
            ToolKind::Line => Some(PaperTool::Line),
            ToolKind::Rectangle => Some(PaperTool::Rectangle),
            ToolKind::Circle => Some(PaperTool::Circle),
            ToolKind::Arc | ToolKind::ThreePointArc | ToolKind::TangentArc => Some(PaperTool::Arc),
            ToolKind::Fill => Some(PaperTool::Fill),
            _ => None,
        }
    }

    /// Its name on the sheet's rail: the model tool's.
    pub(crate) fn label(self) -> &'static str {
        match self {
            PaperTool::Line => "Line",
            PaperTool::Rectangle => "Rectangle",
            PaperTool::Circle => "Circle",
            PaperTool::Arc => "Arc",
            PaperTool::Fill => "Fill",
            PaperTool::Symbol(pick) => pick.label(),
            PaperTool::Table(source) => source.label(),
            PaperTool::Cloud => "Revision cloud",
        }
    }

    /// The key shown with it on the sheet's rail: the model tool's.
    pub(crate) fn key(self) -> &'static str {
        match self {
            PaperTool::Line => "L",
            PaperTool::Rectangle => "R",
            PaperTool::Circle => "C",
            PaperTool::Arc => "A",
            PaperTool::Fill => "H",
            PaperTool::Symbol(_) | PaperTool::Table(_) | PaperTool::Cloud => "",
        }
    }

    /// The model tool for the same shape, whose icon it wears on the rail (none for a
    /// symbol, a table or a cloud).
    pub(crate) fn icon(self) -> Option<ToolKind> {
        match self {
            PaperTool::Line => Some(ToolKind::Line),
            PaperTool::Rectangle => Some(ToolKind::Rectangle),
            PaperTool::Circle => Some(ToolKind::Circle),
            PaperTool::Arc => Some(ToolKind::Arc),
            PaperTool::Fill => Some(ToolKind::Fill),
            PaperTool::Symbol(_) | PaperTool::Table(_) | PaperTool::Cloud => None,
        }
    }

    /// The icon of one that has no model tool.
    pub(crate) fn glyph(self) -> Glyph {
        match self {
            PaperTool::Table(_) => Glyph::Table,
            PaperTool::Cloud => Glyph::Cloud,
            _ => Glyph::Symbol,
        }
    }

    pub(crate) fn tip(self) -> &'static str {
        match self {
            PaperTool::Line => {
                "A line on this sheet's paper: click its points, then Enter or right-click. \
                 It shows only on this sheet and follows no view"
            }
            PaperTool::Rectangle => {
                "A rectangle on this sheet's paper: click two opposite corners (Shift: a square)"
            }
            PaperTool::Circle => {
                "A circle on this sheet's paper: click its centre, then a point on it"
            }
            PaperTool::Arc => {
                "An arc on this sheet's paper: click its centre, where it starts, then where \
                 it ends"
            }
            PaperTool::Fill => {
                "A fill, a hatch or a white-out on this sheet's paper: drag a rectangle, or \
                 click corners. H again switches solid and hatch"
            }
            PaperTool::Symbol(_) => "A symbol on this sheet's paper",
            PaperTool::Table(_) => "A table on this sheet's paper",
            PaperTool::Cloud => {
                "A cloud round what a revision changed: drag a box, or click its corners. \
                 Inside a view it follows that view"
            }
        }
    }

    /// What its step is called in Undo.
    fn step(self) -> &'static str {
        match self {
            PaperTool::Line => "Draw line on sheet",
            PaperTool::Rectangle => "Draw rectangle on sheet",
            PaperTool::Circle => "Draw circle on sheet",
            PaperTool::Arc => "Draw arc on sheet",
            PaperTool::Fill => "Draw fill on sheet",
            PaperTool::Symbol(pick) => match pick {
                SymbolPick::NorthArrow => "Place north arrow",
                SymbolPick::ScaleBar => "Place scale bar",
                SymbolPick::BreakLine => "Place break line",
                SymbolPick::Block(_) => "Place block on sheet",
            },
            PaperTool::Table(_) => "Place table",
            PaperTool::Cloud => "Draw revision cloud",
        }
    }
}

/// Linework being drawn on a sheet: nothing of it is in the drawing until it is finished.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PaperDraw {
    pub sheet: SheetId,
    pub kind: PaperTool,
    /// The points clicked so far (paper mm).
    pub points: Vec<DVec2>,
    /// Where the next click would go, and whether that is a point it snapped to.
    pub hover: Option<(DVec2, bool)>,
    /// An arc's way round from its start, once the pointer has shown it.
    pub anticlockwise: Option<bool>,
    /// The last click was the first on the tool with nothing begun: a second right after
    /// it, on a view, is a double-click that enters the view.
    pub fresh: bool,
    /// A fill's rectangle is being dragged out from its one point: where on screen the
    /// button went down.
    pub boxed: Option<egui::Pos2>,
}

impl PaperDraw {
    /// Whether it is made corner by corner until it is finished.
    fn open_ended(&self) -> bool {
        matches!(self.kind, PaperTool::Line) || self.shuts_in()
    }

    /// Whether it is an area: a rectangle dragged, or corners clicked.
    fn shuts_in(&self) -> bool {
        matches!(self.kind, PaperTool::Fill | PaperTool::Cloud)
    }

    /// Whether Enter or a right-click would finish it as it is.
    fn can_finish(&self) -> bool {
        match self.kind {
            PaperTool::Line => self.points.len() >= 2,
            PaperTool::Fill | PaperTool::Cloud => self.boxed.is_none() && self.points.len() >= 3,
            PaperTool::Rectangle
            | PaperTool::Circle
            | PaperTool::Arc
            | PaperTool::Symbol(_)
            | PaperTool::Table(_) => false,
        }
    }

    /// It with nothing clicked yet.
    fn emptied(&self) -> Self {
        Self {
            sheet: self.sheet,
            kind: self.kind,
            points: Vec::new(),
            hover: None,
            anticlockwise: None,
            fresh: false,
            boxed: None,
        }
    }

    /// What a click at `at` would make of it, if that is a shape (`None`: more clicks are
    /// needed, or it has no size yet). A line is what it has so far with `at` added.
    fn shape_with(&self, at: DVec2) -> Option<PaperShape> {
        let shape = match (self.kind, &self.points[..]) {
            (PaperTool::Line, [_, ..]) => {
                let mut points = self.points.clone();
                if points.last() != Some(&at) {
                    points.push(at);
                }
                PaperShape::Polyline {
                    points,
                    closed: false,
                }
            }
            (PaperTool::Rectangle, [a]) if a.x != at.x && a.y != at.y => {
                PaperShape::rectangle(*a, at)
            }
            (PaperTool::Fill | PaperTool::Cloud, [a])
                if self.boxed.is_some() && a.x != at.x && a.y != at.y =>
            {
                PaperShape::rectangle(*a, at)
            }
            (PaperTool::Fill | PaperTool::Cloud, [_, _, ..]) => {
                let mut points = self.points.clone();
                if points.last() != Some(&at) && points.first() != Some(&at) {
                    points.push(at);
                }
                PaperShape::Polyline {
                    points,
                    closed: true,
                }
            }
            (PaperTool::Circle, [c]) => PaperShape::Circle {
                center: *c,
                radius: c.distance(at),
            },
            (PaperTool::Arc, [c, start]) => {
                let (a, b) = ((*start - *c).to_angle(), (at - *c).to_angle());
                // (An end where the start is, a second click on it, is no arc yet: a whole
                // turn is the circle tool's.)
                if a == b {
                    return None;
                }
                let (from, to) = if self.anticlockwise.unwrap_or(true) {
                    (a, b)
                } else {
                    (b, a)
                };
                PaperShape::Arc {
                    center: *c,
                    radius: c.distance(*start),
                    from,
                    to,
                }
            }
            _ => return None,
        };
        shape.is_valid().then_some(shape)
    }

    /// What to do next. `hatch`: a fill would be a hatch now.
    fn hint(&self, hatch: bool) -> &'static str {
        match (self.kind, self.points.len()) {
            (PaperTool::Symbol(pick), n) => match pick {
                SymbolPick::NorthArrow => "North arrow: click where it goes · Esc for Select",
                SymbolPick::ScaleBar => "Scale bar: click on or beside its view · Esc for Select",
                SymbolPick::BreakLine if n == 0 => {
                    "Break line: click where it starts · Esc for Select"
                }
                SymbolPick::BreakLine => "Click where it ends · Shift: 45° steps · Esc cancels",
                SymbolPick::Block(_) => "Block: click where it goes · Esc for Select",
            },
            (PaperTool::Table(source), _) => crate::sheet_tables::hint(source),
            (PaperTool::Cloud, 0) => {
                "Revision cloud: drag a box, or click its corners · Esc for Select"
            }
            (PaperTool::Cloud, n) if n >= 3 && self.boxed.is_none() => {
                "Click the next corner, or the start to close · Enter or right-click finishes"
            }
            (PaperTool::Cloud, _) if self.boxed.is_none() => "Click the next corner · Esc cancels",
            (PaperTool::Fill, 0) if hatch => {
                "Fill: drag a rectangle, or click corners · H: solid · Esc for Select"
            }
            (PaperTool::Fill, 0) => {
                "Fill: drag a rectangle, or click corners · H: hatch · Esc for Select"
            }
            (PaperTool::Fill | PaperTool::Cloud, _) if self.boxed.is_some() => {
                "Let go at the opposite corner · Shift: a square · Esc cancels"
            }
            (PaperTool::Fill | PaperTool::Cloud, _) => {
                "Click the next corner, or the start to close · Esc cancels"
            }
            (PaperTool::Line, 0) => "Line: click where it starts · Esc for Select",
            (PaperTool::Line, 1) => "Click the next point · Shift: 45° steps · Esc cancels",
            (PaperTool::Line, _) => {
                "Click the next point, or the start to close · Enter or right-click finishes"
            }
            (PaperTool::Rectangle, 0) => "Rectangle: click a corner · Esc for Select",
            (PaperTool::Rectangle, _) => "Click the opposite corner · Shift: a square",
            (PaperTool::Circle, 0) => "Circle: click its centre · Esc for Select",
            (PaperTool::Circle, _) => "Click a point on the circle · Esc cancels",
            (PaperTool::Arc, 0) => "Arc: click its centre · Esc for Select",
            (PaperTool::Arc, 1) => "Click where the arc starts · Esc cancels",
            (PaperTool::Arc, _) => "Click where the arc ends · Esc cancels",
        }
    }
}

/// A grip of a picked line being dragged.
#[derive(Clone, Debug)]
pub(crate) struct PaperGripDrag {
    sheet: SheetId,
    id: SheetAnnotationId,
    grip: usize,
    /// The line as it was when the drag began.
    was: SheetAnnotation,
}

/// The points on `sheet`'s paper a point being placed snaps to: the corners, side middles
/// and middle of each view's frame and of the drawing area, each note's text, each table's
/// corners, and each line's corners, ends and centre (a circle's quarter points too). `skip`: a line being
/// edited, which doesn't snap to itself.
fn snap_points(
    doc: &drift_core::Document,
    facts: &std::rc::Rc<drift_edit::legends::SheetFacts>,
    sheet: &Sheet,
    views: &[PlacedView],
    skip: Option<SheetAnnotationId>,
) -> Vec<DVec2> {
    let boxes = views
        .iter()
        .map(|v| v.frame.bounds())
        .chain([drift_draft::sheet::drawing_area(sheet)]);
    let mut out = Vec::new();
    for b in boxes {
        let (lo, hi, mid) = (b.min, b.max, b.center());
        for x in [lo.x, mid.x, hi.x] {
            for y in [lo.y, mid.y, hi.y] {
                out.push(DVec2::new(x, y));
            }
        }
    }
    for (id, a) in &sheet.annotations {
        if Some(*id) == skip {
            continue;
        }
        match a {
            SheetAnnotation::Note { at, .. } => out.push(*at),
            SheetAnnotation::Dimension { .. } => {}
            SheetAnnotation::Cloud(c) => {
                // (Where its scallops are drawn.)
                let shown = crate::sheet_clouds::drawn(doc, sheet, c);
                if shown.is_some_and(|d| !d.arcs.is_empty()) {
                    out.extend(doc.cloud_ring(sheet, c).unwrap_or_default());
                }
            }
            SheetAnnotation::Table(t) => {
                let on = crate::sheet_notes::SheetFields::of(doc, sheet).with_facts(facts.clone());
                let b = crate::sheet_tables::boxes(&on, t).outer;
                let (lo, hi) = (b.min, b.max);
                out.extend([lo, hi, DVec2::new(lo.x, hi.y), DVec2::new(hi.x, lo.y)]);
            }
            SheetAnnotation::Symbol { what, at, angle } => {
                out.push(*at);
                if let drift_core::PaperSymbol::BreakLine { length } = what {
                    let along = drift_core::blocks::exact_rotor(*angle);
                    out.push(*at + along * *length);
                }
            }
            SheetAnnotation::Line { shape, .. } | SheetAnnotation::Region { shape, .. } => {
                match shape {
                    PaperShape::Polyline { points, .. } => out.extend(points),
                    PaperShape::Circle { center, radius } => {
                        out.push(*center);
                        out.extend((0..4).map(|k| {
                            *center
                                + DVec2::from_angle(f64::from(k) * std::f64::consts::FRAC_PI_2)
                                    * *radius
                        }));
                    }
                    // (Its centre and two ends: not the grip at its middle.)
                    PaperShape::Arc { .. } => out.extend(shape.grips().into_iter().take(3)),
                }
            }
        }
    }
    out
}

/// `p`, or the nearest of `points` within `reach` of it; else on the `guides` within reach. And
/// whether it is a point, or where two guides cross.
fn snapped(points: &[DVec2], guides: &drift_core::Guides, p: DVec2, reach: f64) -> (DVec2, bool) {
    let point = points
        .iter()
        .map(|q| (q.distance(p), *q))
        .filter(|(d, _)| *d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, q)) = point {
        return (q, true);
    }
    let near = [0, 1].map(|k| {
        let off = |g: &f64| (g - p[k]).abs();
        let all = guides.along(k).iter().copied().filter(|g| off(g) <= reach);
        all.min_by(|a, b| off(a).total_cmp(&off(b)))
    });
    let at = DVec2::new(near[0].unwrap_or(p.x), near[1].unwrap_or(p.y));
    (at, near.iter().all(Option::is_some))
}

/// `p` held to the 45° step from `from` nearest the way it lies.
fn on_step(from: DVec2, p: DVec2) -> DVec2 {
    let d = p - from;
    if d == DVec2::ZERO {
        return p;
    }
    let along = DVec2::from_angle((d.to_angle() / ANGLE_STEP).round() * ANGLE_STEP);
    from + along * d.dot(along)
}

/// `p` moved so the box from `corner` to it is square, on the side of `corner` it is on.
fn square_from(corner: DVec2, p: DVec2) -> DVec2 {
    let d = p - corner;
    let side = d.abs().max_element();
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    corner + DVec2::new(sign(d.x), sign(d.y)) * side
}

/// Whether the tool `kind` does anything with a sheet shown: it draws on the paper, or
/// works on a sheet as it is.
pub(crate) fn works_on_sheet(kind: ToolKind) -> bool {
    PaperTool::of(kind).is_some()
        || matches!(
            kind,
            ToolKind::Select
                | ToolKind::Note
                | ToolKind::Dimension
                | ToolKind::Measure
                | ToolKind::View
        )
}

impl DriftApp {
    /// The tool `kind`, picked while a sheet is shown (by its key, the rail, a menu or the
    /// palette): the sheet stays. Line, Rectangle, Circle and Arc draw on the paper; View is
    /// Add view; a tool with nothing to do on paper is not taken, and says where it works.
    /// Returns false for the tools that work on a sheet as they are (and off a sheet).
    pub(crate) fn tool_on_sheet(&mut self, kind: ToolKind) -> bool {
        let Some(sheet) = self
            .current_sheet()
            .filter(|_| self.drawing.view.sheet_preview)
        else {
            return false;
        };
        if let Some(tool) = PaperTool::of(kind) {
            self.start_paper_draw(sheet, tool);
            return true;
        }
        if kind == ToolKind::View {
            self.start_add_view(sheet);
            return true;
        }
        let refused = self.tool_refused_on_sheet(kind);
        if refused {
            self.say_in_the_model(kind);
        }
        refused
    }

    /// Whether `kind`, picked now, would not be taken: a sheet is shown and the tool has
    /// nothing to do on its paper.
    pub(crate) fn tool_refused_on_sheet(&self, kind: ToolKind) -> bool {
        self.drawing.view.sheet_preview && self.current_sheet().is_some() && !works_on_sheet(kind)
    }

    /// Say that `kind` works in the model: it is not taken on a sheet.
    fn say_in_the_model(&mut self, kind: ToolKind) {
        self.status_next = Some(format!("{} {IN_THE_MODEL}", kind.label()));
    }

    /// A tool a panel starts for the model (a block to place, a picture to calibrate),
    /// while a sheet is shown: it is not started and the sheet stays, as for a tool picked
    /// there. Returns whether it was refused.
    pub(crate) fn model_tool_refused_on_sheet(&mut self, kind: ToolKind) -> bool {
        if !self.drawing.view.sheet_preview {
            return false;
        }
        self.say_in_the_model(kind);
        true
    }

    /// What the foot of a sheet says while a line is being drawn on its paper.
    pub(crate) fn paper_draw_notice(&self) -> Option<&'static str> {
        self.drawing.view.paper_draw.as_ref().map(|_| ON_THE_SHEET)
    }

    /// What to do next with the tool in hand on the paper, if one is.
    pub(crate) fn paper_draw_hint(&self) -> Option<&'static str> {
        let kind = &self.drawing.editor.prefs.fill_style.kind;
        let hatch = matches!(kind, drift_core::FillKind::Hatch(_));
        let draft = self.drawing.view.paper_draw.as_ref()?;
        Some(draft.hint(hatch))
    }

    /// A double-click on a view with a paper tool that had nothing begun: the tool is put
    /// down, so the double-click is the sheet's and enters the view. Returns the model's
    /// tool for the same shape, to take up in the view.
    pub(crate) fn paper_double_click(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> Option<ToolKind> {
        let draft = self.drawing.view.paper_draw.as_ref()?;
        if !draft.fresh || draft.points.len() > 1 || !self.double_clicked(response) {
            return None;
        }
        let pos = crate::release_pos(ui, PointerButton::Primary)
            .or_else(|| response.interact_pointer_pos())?;
        if ui.input(|i| i.modifiers.any()) {
            return None;
        }
        let (_, grip) = self.view_grip_at(rect, sheet, views, pos, false)?;
        if matches!(grip, crate::app::sheets_ui::ViewGrip::Resize(..)) {
            return None;
        }
        // (A symbol has no tool in the model to go on with.)
        let kind = draft.kind.icon()?;
        self.drawing.view.paper_draw = None;
        Some(kind)
    }

    /// Line, Rectangle, Circle, Arc or Fill on a sheet: the next clicks draw it on the paper of
    /// `sheet`.
    pub(crate) fn start_paper_draw(&mut self, sheet: SheetId, kind: PaperTool) {
        self.set_tool(ToolKind::Select);
        self.abort_operation();
        self.pick_sheet_annotation(None);
        self.drawing.view.paper_draw = Some(PaperDraw {
            sheet,
            kind,
            points: Vec::new(),
            hover: None,
            anticlockwise: None,
            fresh: false,
            boxed: None,
        });
    }

    /// Take the tool that puts symbol `pick` on the sheet shown. Without a view on it there
    /// is no scale for a bar to read: that is said, and the tool isn't taken.
    pub(crate) fn start_symbol(&mut self, pick: SymbolPick) {
        let Some(id) = self
            .current_sheet()
            .filter(|_| self.drawing.view.sheet_preview)
        else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let views = doc
            .sheet(id)
            .is_some_and(|s| !doc.placed_views(s).is_empty());
        if pick == SymbolPick::ScaleBar && !views {
            self.status_next = Some("Place a view first".into());
            return;
        }
        self.start_paper_draw(id, PaperTool::Symbol(pick));
    }

    /// What is being drawn on the paper, if anything is.
    pub(crate) fn paper_tool(&self) -> Option<PaperTool> {
        self.drawing.view.paper_draw.as_ref().map(|d| d.kind)
    }

    /// Give up what is under way on the paper: a grip being dragged goes back, and a shape
    /// being drawn lets go of the points clicked so far. The tool stays in hand (an undo in
    /// the middle of a line doesn't put it down). Returns whether there was anything.
    pub(crate) fn cancel_paper_points(&mut self) -> bool {
        if self.drawing.view.paper_grip.take().is_some() {
            self.drawing.editor.doc.rollback();
            self.drawing.editor.sync();
            return true;
        }
        match &mut self.drawing.view.paper_draw {
            Some(d) if !d.points.is_empty() => {
                d.points.clear();
                d.anticlockwise = None;
                d.boxed = None;
                true
            }
            _ => false,
        }
    }

    /// Esc with nothing under way on the paper: the tool in hand there is put down. Returns
    /// whether there was one.
    pub(crate) fn end_paper_draw(&mut self) -> bool {
        self.drawing.view.paper_draw.take().is_some()
    }

    /// Enter while a line is being drawn on the paper: it is finished with the points it
    /// has. Returns whether one was being drawn.
    pub(crate) fn finish_paper_line(&mut self) -> bool {
        let Some(draft) = self.drawing.view.paper_draw.clone() else {
            return false;
        };
        if draft.can_finish() {
            let shape = PaperShape::Polyline {
                points: draft.points.clone(),
                closed: draft.shuts_in(),
            };
            self.add_paper_line(&draft, shape);
        }
        true
    }

    /// Put `shape` on the draft's sheet as one undoable step, pick it, and leave the tool in
    /// hand for the next. One the drawing refuses is said and not made.
    fn add_paper_line(&mut self, draft: &PaperDraw, shape: PaperShape) {
        if draft.kind == PaperTool::Cloud {
            self.add_cloud(draft, &shape);
            return;
        }
        let line = if draft.kind == PaperTool::Fill {
            SheetAnnotation::Region {
                shape,
                fill: self.fill_on_paper(),
                outline: None,
            }
        } else {
            SheetAnnotation::line(shape, PaperPen::default())
        };
        self.add_paper_item(draft, |_| Some(line));
    }

    /// Put a revision cloud round `shape` on the draft's sheet.
    fn add_cloud(&mut self, draft: &PaperDraw, shape: &PaperShape) {
        let PaperShape::Polyline { points, .. } = shape else {
            return;
        };
        let doc = &self.drawing.editor.doc;
        let Some(sheet) = doc.sheet(draft.sheet) else {
            return;
        };
        let (mut cloud, view) = crate::sheet_clouds::new_cloud(doc, sheet, points.clone());
        // (One of a revision whose clouds aren't shown would seem not to be drawn at all.)
        let issue = cloud.issue.and_then(|i| doc.issue(i));
        let hidden = issue.and_then(|i| {
            let rev = i.rev.trim();
            match i.clouds {
                drift_core::CloudShow::All => None,
                drift_core::CloudShow::TagOnly => {
                    Some(format!("Revision {rev} shows its clouds' tags only"))
                }
                drift_core::CloudShow::Hidden => {
                    Some(format!("Revision {rev}'s clouds are hidden"))
                }
            }
        });
        let on = draft.sheet;
        self.add_paper_item(draft, move |doc| {
            if let Some(i) = view {
                cloud.port = Some(doc.tie_viewport(on, i)?);
            }
            Some(SheetAnnotation::Cloud(cloud))
        });
        if let Some(why) = hidden {
            self.status_next = Some(why);
        }
    }

    /// The symbol a click at `at` puts down, and the index of the viewport a scale bar reads
    /// (its `port` is a stand-in until that has an id). `None`: a click that makes none.
    fn symbol_at(
        &self,
        draft: &PaperDraw,
        sheet: &Sheet,
        at: DVec2,
    ) -> Option<(SheetAnnotation, Option<(usize, PlacedView)>)> {
        let PaperTool::Symbol(pick) = draft.kind else {
            return None;
        };
        let doc = &self.drawing.editor.doc;
        let (from, along) = match (pick, draft.points.first()) {
            (SymbolPick::BreakLine, Some(from)) => (*from, at - *from),
            (SymbolPick::BreakLine, None) => return None,
            _ => (at, DVec2::ZERO),
        };
        let view = (pick == SymbolPick::ScaleBar)
            .then(|| crate::sheet_symbols::bar_view(doc, sheet, at))
            .flatten();
        let port = drift_core::PortId::default();
        let what = crate::sheet_symbols::new_symbol(doc, sheet, pick, port, along.length())?;
        // (A new north arrow points as the view it is for lies.)
        let north = (pick == SymbolPick::NorthArrow)
            .then(|| drift_edit::view_turn::arrow_view(doc, sheet, at))
            .flatten()
            .and_then(|i| sheet.viewports.get(i));
        let north = north.map_or(0.0, |p| p.turn.degrees());
        let symbol = SheetAnnotation::Symbol {
            what,
            at: from,
            angle: along.to_angle().to_degrees() + (north + 180.0).rem_euclid(360.0) - 180.0,
        };
        symbol.is_valid().then_some((symbol, view))
    }

    /// Put down the symbol in hand at `at`.
    fn place_symbol(&mut self, draft: &PaperDraw, sheet: &Sheet, at: DVec2) {
        let Some((mut symbol, view)) = self.symbol_at(draft, sheet, at) else {
            return;
        };
        let on = draft.sheet;
        self.add_paper_item(draft, move |doc| {
            if let SheetAnnotation::Symbol {
                what: drift_core::PaperSymbol::ScaleBar { port, .. },
                ..
            } = &mut symbol
            {
                // (A view of an older drawing has no id until something is tied to it.)
                *port = doc.tie_viewport(on, view?.0)?;
            }
            Some(symbol)
        });
    }

    /// Put what `make` gives on the draft's sheet, as [`Self::add_paper_line`] does.
    fn add_paper_item(
        &mut self,
        draft: &PaperDraw,
        make: impl FnOnce(&mut drift_core::Document) -> Option<SheetAnnotation>,
    ) {
        let ed = &mut self.drawing.editor;
        let unmarked = ed.doc.unmarked_openings();
        ed.doc.begin();
        let Some(line) = make(&mut ed.doc) else {
            ed.doc.rollback();
            ed.sync();
            return;
        };
        match ed.doc.add_sheet_annotation(draft.sheet, line) {
            Ok(id) => {
                ed.commit(draft.kind.step());
                self.pick_sheet_annotation(Some(id));
                self.show_panel(crate::dock::Panel::Inspector);
                self.say_marked(unmarked);
            }
            Err(e) => {
                ed.doc.rollback();
                ed.sync();
                self.status_next = Some(format!("Not drawn: {e}"));
            }
        }
        self.drawing.view.paper_draw = Some(draft.emptied());
    }

    /// The Fill tool's own style, as a new fill on the paper has it.
    fn fill_on_paper(&self) -> drift_core::FillStyle {
        let ed = &self.drawing.editor;
        crate::app::fill_ui::style_on_paper(&ed.prefs.fill_style, ed.doc.draft_style().scale)
    }

    /// While something is being drawn on the paper: its clicks. True while it is, so the
    /// pointer does nothing else.
    pub(crate) fn paper_draw_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        id: SheetId,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> bool {
        let Some(mut draft) = self.drawing.view.paper_draw.clone() else {
            return false;
        };
        // (A block that went, by an undo, can't be placed.)
        let gone = matches!(draft.kind, PaperTool::Symbol(SymbolPick::Block(b))
            if self.drawing.editor.doc.block(b).is_none());
        if draft.sheet != id || gone {
            self.drawing.view.paper_draw = None;
            return false;
        }
        // A right-click finishes a line that has two points; with nothing begun it puts the
        // tool down, and otherwise lets go of what was clicked.
        if response.clicked_by(PointerButton::Secondary) {
            if draft.can_finish() {
                self.finish_paper_line();
            } else if !self.cancel_paper_points() {
                self.end_paper_draw();
            }
            return true;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        let Some(pos) = response.interact_pointer_pos().or(response.hover_pos()) else {
            draft.hover = None;
            self.drawing.view.paper_draw = Some(draft);
            return true;
        };
        let map = self.paper_map(rect);
        let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
        let raw = map.to_world(pos);
        let reach = f64::from(SNAP_REACH) / map.camera.scale;
        // A fill dragged from the first is a rectangle, from where the button went down.
        if draft.shuts_in()
            && draft.points.is_empty()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            let from = map.to_world(press);
            let corner = if alt {
                from
            } else {
                snapped(
                    &snap_points(
                        &self.drawing.editor.doc,
                        &self.drawing.view.facts,
                        sheet,
                        views,
                        None,
                    ),
                    &self.sheet_guides(sheet),
                    from,
                    reach,
                )
                .0
            };
            draft.points.push(corner);
            draft.boxed = Some(press);
        }
        // Shift holds a line to 45° steps and a rectangle square; else the point snaps to
        // what is on the paper (Alt: exactly where the pointer is).
        let held = match (draft.kind, &draft.points[..]) {
            (PaperTool::Fill | PaperTool::Cloud, [corner]) if shift && draft.boxed.is_some() => {
                Some(square_from(*corner, raw))
            }
            (
                PaperTool::Line | PaperTool::Fill | PaperTool::Cloud | PaperTool::Symbol(_),
                [.., last],
            ) if shift => Some(on_step(*last, raw)),
            (PaperTool::Rectangle, [corner]) if shift => Some(square_from(*corner, raw)),
            _ => None,
        };
        let (at, on_point) = match held {
            Some(p) => (p, false),
            None if alt => (raw, false),
            None => {
                let mut points = snap_points(
                    &self.drawing.editor.doc,
                    &self.drawing.view.facts,
                    sheet,
                    views,
                    None,
                );
                // (Its own start, to close it.)
                if draft.open_ended() && draft.points.len() >= 3 {
                    points.push(draft.points[0]);
                }
                snapped(&points, &self.sheet_guides(sheet), raw, reach)
            }
        };
        draft.hover = Some((at, on_point));
        // An arc goes the way the pointer leaves its start.
        if let (PaperTool::Arc, [c, start]) = (draft.kind, &draft.points[..]) {
            let turn = (at - *c).to_angle() - (*start - *c).to_angle();
            let turn = (turn + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
            if turn.abs() > 1e-6 && turn.abs() < std::f64::consts::FRAC_PI_2 {
                draft.anticlockwise = Some(turn > 0.0);
            }
        }
        let down = response.clicked_by(PointerButton::Primary)
            || response.drag_stopped_by(PointerButton::Primary);
        if !down {
            self.drawing.view.paper_draw = Some(draft);
            return true;
        }
        if draft.shuts_in() && response.drag_stopped_by(PointerButton::Primary) {
            if let Some(press) = draft.boxed {
                // A slow click, let go where it went down: its first corner.
                if press.distance(pos) <= CLICK_REACH {
                    draft.boxed = None;
                    self.drawing.view.paper_draw = Some(draft);
                    return true;
                }
                // (One with no size is let go of.)
                match draft.shape_with(at) {
                    Some(shape) => self.add_paper_line(&draft, shape),
                    None => self.drawing.view.paper_draw = Some(draft.emptied()),
                }
                return true;
            }
            // The end of a drag given up with Esc makes nothing.
            if draft.points.is_empty() {
                self.drawing.view.paper_draw = Some(draft);
                return true;
            }
        }
        if let PaperTool::Table(source) = draft.kind {
            // One, then the tool is put down: tables aren't placed in runs.
            let table = drift_core::PaperTable::new(source, at);
            self.add_paper_item(&draft, |_| Some(SheetAnnotation::Table(table)));
            self.end_paper_draw();
            // (A second quick click is no double-click on the new table.)
            self.drawing.view.last_click = None;
            return true;
        }
        if let PaperTool::Symbol(pick) = draft.kind {
            if pick == SymbolPick::BreakLine && draft.points.is_empty() {
                draft.points.push(at);
                self.drawing.view.paper_draw = Some(draft);
            } else if self.double_clicked(response) {
                // (The second of two quick clicks: one symbol, or no break line yet.)
                self.drawing.view.paper_draw = Some(draft);
            } else {
                self.drawing.view.paper_draw = Some(draft.clone());
                self.place_symbol(&draft, sheet, at);
            }
            return true;
        }
        // (A second click right after the first on an untouched tool may be a double-click
        // on a view: see `paper_double_click`.)
        draft.fresh = draft.points.is_empty();
        let needs = match draft.kind {
            PaperTool::Line
            | PaperTool::Fill
            | PaperTool::Cloud
            | PaperTool::Symbol(_)
            | PaperTool::Table(_) => usize::MAX,
            PaperTool::Rectangle | PaperTool::Circle => 1,
            PaperTool::Arc => 2,
        };
        if draft.open_ended() {
            match draft.points[..] {
                // On its last point again (a double-click): finished there.
                [.., last] if last.distance(at) < reach * 0.2 => {
                    self.drawing.view.paper_draw = Some(draft);
                    self.finish_paper_line();
                }
                // On its start: closed.
                [first, _, _, ..] if first == at => {
                    let shape = PaperShape::Polyline {
                        points: draft.points.clone(),
                        closed: true,
                    };
                    self.add_paper_line(&draft, shape);
                }
                _ => {
                    draft.points.push(at);
                    self.drawing.view.paper_draw = Some(draft);
                }
            }
        } else if draft.points.len() < needs {
            // (An arc's start can't be its centre.)
            if draft.points.last() != Some(&at) {
                draft.points.push(at);
            }
            self.drawing.view.paper_draw = Some(draft);
        } else if let Some(shape) = draft.shape_with(at) {
            self.add_paper_line(&draft, shape);
        } else {
            self.drawing.view.paper_draw = Some(draft);
        }
        true
    }

    /// What is being drawn on the paper, as it would be with a click where the pointer is,
    /// and what to do next; and the picked line's grips.
    pub(crate) fn paint_paper_draw(&self, painter: &egui::Painter, rect: egui::Rect, dark: bool) {
        let map = self.paper_map(rect);
        let accent = theme::accent(dark);
        if let Some(draft) = &self.drawing.view.paper_draw {
            let stroke = egui::Stroke::new(1.5, accent);
            let tolerance = 0.5 / map.camera.scale.max(1e-9);
            let to_screen = |points: Vec<DVec2>| -> Vec<egui::Pos2> {
                points.into_iter().map(|p| map.to_screen(p)).collect()
            };
            let on = self.drawing.editor.doc.sheet(draft.sheet);
            if let Some((at, on_point)) = draft.hover {
                let symbol = on.and_then(|s| self.symbol_at(draft, s, at));
                if let Some((SheetAnnotation::Symbol { what, at, angle }, view)) = &symbol {
                    let doc = &self.drawing.editor.doc;
                    let scale = view.as_ref().map_or(1.0, |(_, v)| v.scale);
                    // The view a scale bar would read, outlined.
                    if let Some((_, v)) = view {
                        let b = v.frame.bounds();
                        let r =
                            egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
                        painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
                    }
                    let colors = crate::annotations::AnnotationColors::new(dark);
                    crate::sheet_symbols::layout(&map, doc, what, *at, *angle, scale).paint(
                        painter,
                        crate::annotations::AnnotationState::Preview,
                        &colors,
                    );
                }
                // A table as big as it will be.
                if let PaperTool::Table(source) = draft.kind
                    && let Some(id) = self.current_sheet()
                    && let Some(sheet) = self.drawing.editor.doc.sheet(id)
                {
                    let table = drift_core::PaperTable::new(source, at);
                    let doc = &self.drawing.editor.doc;
                    let on = crate::sheet_notes::SheetFields::at(doc, sheet, id)
                        .with_facts(self.drawing.view.facts.clone());
                    let b = crate::sheet_tables::boxes(&on, &table).outer;
                    let r = egui::Rect::from_two_pos(map.to_screen(b.min), map.to_screen(b.max));
                    painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
                }
                match draft.shape_with(at) {
                    _ if symbol.is_some() => {}
                    Some(shape) => {
                        painter.add(egui::Shape::line(
                            to_screen(shape.outline(tolerance)),
                            stroke,
                        ));
                    }
                    // (An arc's radius, until it has a start.)
                    None => {
                        if let Some(from) = draft.points.last() {
                            let faint = egui::Stroke::new(1.0, accent.gamma_multiply(0.6));
                            painter.line_segment([map.to_screen(*from), map.to_screen(at)], faint);
                        }
                    }
                }
                if on_point {
                    let r = egui::Rect::from_center_size(map.to_screen(at), egui::Vec2::splat(9.0));
                    painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
                }
            }
            for p in &draft.points {
                painter.circle_filled(map.to_screen(*p), 2.5, accent);
            }
            // (Its step is in the status bar, and the toast says it is on the sheet.)
            return;
        }
        for at in self.paper_grips(&map) {
            let r = egui::Rect::from_center_size(at, egui::Vec2::splat(7.0));
            painter.rect_filled(
                r,
                1.0,
                crate::annotations::AnnotationColors::new(dark).text_background,
            );
            painter.rect_stroke(
                r,
                1.0,
                egui::Stroke::new(1.2, accent),
                egui::StrokeKind::Inside,
            );
        }
    }

    /// The grips of the one line, fill or symbol picked on the sheet shown (none with several
    /// things picked), on screen.
    fn paper_grips(&self, map: &ScreenMap) -> Vec<egui::Pos2> {
        let doc = &self.drawing.editor.doc;
        self.picked_paper_item()
            .filter(|(sheet, id, _)| {
                let sheet = doc.sheet(*sheet);
                sheet.is_some_and(|s| !self.annotation_stays(s, *id))
            })
            .and_then(|(sheet, _, a)| {
                if let SheetAnnotation::Cloud(c) = a {
                    let sheet = doc.sheet(sheet)?;
                    // (Its corners show with its scallops only.)
                    let drawn = crate::sheet_clouds::drawn(doc, sheet, c)?;
                    return doc.cloud_ring(sheet, c).filter(|_| !drawn.arcs.is_empty());
                }
                Some(match a.paper_shape() {
                    Some(shape) => shape.grips(),
                    None => crate::sheet_symbols::grips(doc, doc.sheet(sheet)?, a),
                })
            })
            .unwrap_or_default()
            .into_iter()
            .map(|p| map.to_screen(p))
            .collect()
    }

    /// The one line, fill or symbol picked on the sheet shown, when it is all that is picked.
    fn picked_paper_item(&self) -> Option<(SheetId, SheetAnnotationId, &SheetAnnotation)> {
        if self.drawing.view.sheet_pick != SheetPick::Annotation
            || self.picked_sheet_annotations().len() != 1
        {
            return None;
        }
        let (sheet, id) = self.picked_sheet_annotation()?;
        match self.drawing.editor.doc.sheet_annotation(sheet, id)? {
            SheetAnnotation::Note { .. } | SheetAnnotation::Dimension { .. } => None,
            a => Some((sheet, id, a)),
        }
    }

    /// Dragging a grip of the picked line: a corner, an end, a centre, a radius. One undo
    /// step a drag. True while the pointer is on a grip or dragging one.
    pub(crate) fn paper_grip_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        sheet: &Sheet,
        views: &[PlacedView],
    ) -> bool {
        let map = self.paper_map(rect);
        if let Some(drag) = self.drawing.view.paper_grip.clone() {
            if let Some(pos) = response.interact_pointer_pos() {
                let raw = map.to_world(pos);
                let reach = f64::from(SNAP_REACH) / map.camera.scale;
                let at = if ui.input(|i| i.modifiers.alt) {
                    raw
                } else {
                    snapped(
                        &snap_points(
                            &self.drawing.editor.doc,
                            &self.drawing.view.facts,
                            sheet,
                            views,
                            Some(drag.id),
                        ),
                        &self.sheet_guides(sheet),
                        raw,
                        reach,
                    )
                    .0
                };
                // (A place that would leave no shape, a radius of nothing, is passed over:
                // the line stays as the drag last left it.)
                // (Shift holds a symbol's angle to 45° steps.)
                let steps = ui.input(|i| i.modifiers.shift);
                let doc = &self.drawing.editor.doc;
                let to = if let SheetAnnotation::Cloud(c) = &drag.was {
                    doc.sheet(drag.sheet)
                        .and_then(|s| crate::sheet_clouds::with_corner(doc, s, c, drag.grip, at))
                        .map(SheetAnnotation::Cloud)
                } else {
                    match drag.was.paper_shape() {
                        Some(shape) => shape.with_grip(drag.grip, at).map(|shape| {
                            let mut to = drag.was.clone();
                            to.set_paper_shape(shape);
                            to
                        }),
                        None => doc.sheet(drag.sheet).and_then(|s| {
                            crate::sheet_symbols::with_grip(doc, s, &drag.was, drag.grip, at, steps)
                        }),
                    }
                };
                if let Some(to) = to {
                    let _ = self
                        .drawing
                        .editor
                        .doc
                        .set_sheet_annotation(drag.sheet, drag.id, to);
                }
            }
            if !response.dragged_by(PointerButton::Primary) {
                self.drawing.view.paper_grip = None;
                let doc = &self.drawing.editor.doc;
                if doc.sheet_annotation(drag.sheet, drag.id) == Some(&drag.was) {
                    self.drawing.editor.doc.rollback();
                    self.drawing.editor.sync();
                } else {
                    self.drawing.editor.commit(match drag.was {
                        SheetAnnotation::Region { .. } => "Edit sheet fill",
                        SheetAnnotation::Symbol { .. } => "Edit sheet symbol",
                        SheetAnnotation::Cloud(_) => "Edit revision cloud",
                        _ => "Edit sheet line",
                    });
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            return true;
        }
        let grips = self.paper_grips(&map);
        let near = |p: egui::Pos2| grips.iter().position(|g| g.distance(p) <= GRIP_REACH);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && let Some(grip) = near(from)
            && let Some((sheet, id, _)) = self.picked_paper_item()
            && let Some(was) = self.drawing.editor.doc.sheet_annotation(sheet, id).cloned()
        {
            self.drawing.view.paper_grip = Some(PaperGripDrag {
                sheet,
                id,
                grip,
                was,
            });
            self.drawing.editor.doc.begin();
            return true;
        }
        if response.hover_pos().and_then(near).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            // (A click on a grip is the line's still: it stays picked.)
            return !response.clicked();
        }
        false
    }
}

/// A menu of `all` showing what `values` have ("Mixed" when they differ): the one chosen.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    salt: &str,
    values: &[T],
    all: &[T],
    label: impl Fn(T) -> String,
) -> Option<T> {
    let first = *values.first()?;
    let mixed = differ(values.iter().copied());
    let mut chosen = None;
    egui::ComboBox::from_id_salt(salt)
        .icon(crate::theme::combo_icon)
        .selected_text(if mixed {
            "Mixed".to_owned()
        } else {
            label(first)
        })
        .width(ui.available_width())
        .height(crate::theme::HEADS_MENU)
        .show_ui(ui, |ui| {
            for v in all {
                let on = !mixed && first == *v;
                if ui.selectable_label(on, label(*v)).clicked() && !on {
                    chosen = Some(*v);
                }
            }
        });
    chosen
}

/// The Inspector's rows for lines on a sheet: their weight, line type and colour, and (if
/// any is `open`, with two ends) the head at each end. A change goes to every one of
/// `lines`.
pub(crate) fn line_rows(
    ui: &mut egui::Ui,
    open: bool,
    lines: &mut [(&mut PaperPen, &mut [LeaderEnd; 2])],
    dark: bool,
) {
    let pens: Vec<PaperPen> = lines.iter().map(|(p, _)| **p).collect();
    let Some(first) = pens.first().copied() else {
        return;
    };
    theme::row(ui, "Weight", |ui| {
        let weights: Vec<LineWeight> = pens.iter().map(|p| p.weight).collect();
        // (The ISO weights, and its own if it came with another.)
        let mut all = LineWeight::ISO.to_vec();
        if !all.contains(&first.weight) {
            all.push(first.weight);
            all.sort();
        }
        if let Some(w) = choice(ui, "sheet-line-weight", &weights, &all, LineWeight::label) {
            for (pen, _) in lines.iter_mut() {
                pen.weight = w;
            }
        }
    });
    theme::row(ui, "Line type", |ui| {
        let types: Vec<LineType> = pens.iter().map(|p| p.line_type).collect();
        let name = |t: LineType| crate::theme::us(t.label()).to_string();
        if let Some(t) = choice(ui, "sheet-line-type", &types, &LineType::ALL, name) {
            for (pen, _) in lines.iter_mut() {
                pen.line_type = t;
            }
        }
    });
    theme::row(ui, "Color", |ui| {
        let width = ui.available_width();
        // Lines of different colours show no one colour's: "Mixed", until one is chosen
        // for them all (its own swatch in the picker changes nothing).
        let mixed = differ(pens.iter().map(|p| p.color));
        let (shown, unset) = if mixed {
            (None, crate::colour::Unset::Named("Mixed"))
        } else {
            (first.color, crate::colour::Unset::Ink)
        };
        let chosen =
            crate::colour::colour_button(ui, "Line color", shown, unset, None, dark, width);
        if let Some(c) = chosen.filter(|c| !mixed || c.is_some()) {
            for (pen, _) in lines.iter_mut() {
                pen.color = c;
            }
        }
    });
    if !open {
        return;
    }
    for (k, name, salt) in [
        (0, "Start", "sheet-line-start"),
        (1, "End", "sheet-line-end"),
    ] {
        theme::row(ui, name, |ui| {
            let heads: Vec<LeaderEnd> = lines.iter().map(|(_, e)| e[k]).collect();
            let label = |e: LeaderEnd| e.label().to_owned();
            if let Some(e) = choice(ui, salt, &heads, &LeaderEnd::ALL, label) {
                for (_, ends) in lines.iter_mut() {
                    ends[k] = e;
                }
            }
        });
    }
}

/// The Inspector's rows for filled areas on a sheet: their fill and their outline. They all
/// take the style shown once it is changed, each keeping where its own pattern starts.
/// `scale`: the drawing's (1 : n).
pub(crate) fn region_rows(
    ui: &mut egui::Ui,
    patterns: &drift_edit::fills::PatternLibrary,
    scale: f64,
    regions: &mut [(&mut drift_core::FillStyle, &mut Option<PaperPen>)],
) {
    use crate::app::fill_ui::{FillOn, fill_style_editor, rescale_on_paper};
    use drift_core::FillKind;
    let dark = ui.visuals().dark_mode;
    let Some((first, _)) = regions.first() else {
        return;
    };
    let was = (*first).clone();
    let mut style = was.clone();
    theme::section(ui, "Fill");
    if fill_style_editor(
        ui,
        &mut style,
        patterns,
        FillOn::Paper,
        dark,
        "sheet-fill",
        true,
    ) {
        rescale_on_paper(&was, &mut style, patterns, scale);
        for (fill, _) in regions.iter_mut() {
            let origin = match &fill.kind {
                FillKind::Hatch(h) => h.origin,
                _ => DVec2::ZERO,
            };
            **fill = style.clone();
            if let FillKind::Hatch(h) = &mut fill.kind {
                h.origin = origin;
            }
        }
    }
    theme::section(ui, "Outline");
    let mixed = differ(regions.iter().map(|(_, o)| o.is_some()));
    let mut on = regions.iter().all(|(_, o)| o.is_some());
    let tick = theme::Checkbox::new(&mut on, "Outline").indeterminate(mixed);
    if ui
        .add(tick)
        .on_hover_text("A line round its edge")
        .changed()
    {
        for (_, outline) in regions.iter_mut() {
            **outline = on.then(|| outline.unwrap_or_default());
        }
    }
    let mut ends = vec![[LeaderEnd::None; 2]; regions.len()];
    let mut lines: Vec<_> = regions
        .iter_mut()
        .zip(&mut ends)
        .filter_map(|((_, outline), ends)| Some((outline.as_mut()?, ends)))
        .collect();
    line_rows(ui, false, &mut lines, dark);
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: fn(f64, f64) -> DVec2 = DVec2::new;

    fn draft(kind: PaperTool, points: &[DVec2]) -> PaperDraw {
        PaperDraw {
            sheet: SheetId(1),
            kind,
            points: points.to_vec(),
            hover: None,
            anticlockwise: None,
            fresh: false,
            boxed: None,
        }
    }

    #[test]
    fn shift_holds_a_line_to_steps_and_a_rectangle_square() {
        let p = on_step(V(10.0, 10.0), V(60.0, 13.0));
        assert!((p - V(60.0, 10.0)).length() < 1e-9, "{p}");
        let p = on_step(V(0.0, 0.0), V(10.0, 12.0));
        assert!((p.x - p.y).abs() < 1e-9 && (p.x - 11.0).abs() < 1e-9, "{p}");
        assert_eq!(square_from(V(10.0, 10.0), V(40.0, 25.0)), V(40.0, 40.0));
        assert_eq!(square_from(V(10.0, 10.0), V(-5.0, 30.0)), V(-10.0, 30.0));
    }

    #[test]
    fn a_point_snaps_to_the_nearest_within_reach() {
        let points = [V(0.0, 0.0), V(10.0, 0.0)];
        let none = drift_core::Guides::default();
        let guides = drift_core::Guides {
            x: vec![9.5, 30.0],
            y: vec![20.0],
        };
        let at = |p| snapped(&points, &guides, p, 2.0);
        assert_eq!(
            at(V(9.0, 1.0)),
            (V(10.0, 0.0), true),
            "a point before a guide"
        );
        assert_eq!(at(V(31.0, 5.0)), (V(30.0, 5.0), false), "along one guide");
        assert_eq!(at(V(31.0, 21.0)), (V(30.0, 20.0), true), "where two cross");
        assert_eq!(
            snapped(&points, &none, V(9.0, 1.0), 2.0),
            (V(10.0, 0.0), true)
        );
        assert_eq!(
            snapped(&points, &none, V(5.0, 4.0), 2.0),
            (V(5.0, 4.0), false)
        );
    }

    #[test]
    fn each_tool_makes_its_shape_from_its_clicks() {
        // A line needs a start; then it is what it has, with the next point.
        assert_eq!(draft(PaperTool::Line, &[]).shape_with(V(1.0, 1.0)), None);
        assert_eq!(
            draft(PaperTool::Line, &[V(0.0, 0.0)]).shape_with(V(5.0, 0.0)),
            Some(PaperShape::line(V(0.0, 0.0), V(5.0, 0.0)))
        );
        // A rectangle with no width isn't one.
        let r = draft(PaperTool::Rectangle, &[V(0.0, 0.0)]);
        assert_eq!(r.shape_with(V(0.0, 5.0)), None);
        assert_eq!(
            r.shape_with(V(4.0, 5.0)),
            Some(PaperShape::rectangle(V(0.0, 0.0), V(4.0, 5.0)))
        );
        // A circle of no radius isn't one.
        let c = draft(PaperTool::Circle, &[V(1.0, 1.0)]);
        assert_eq!(c.shape_with(V(1.0, 1.0)), None);
        assert_eq!(
            c.shape_with(V(4.0, 5.0)),
            Some(PaperShape::Circle {
                center: V(1.0, 1.0),
                radius: 5.0
            })
        );
        // An arc goes anticlockwise from its start unless the pointer went the other way.
        let mut a = draft(PaperTool::Arc, &[V(0.0, 0.0), V(10.0, 0.0)]);
        let Some(PaperShape::Arc {
            from, to, radius, ..
        }) = a.shape_with(V(0.0, 7.0))
        else {
            panic!();
        };
        assert_eq!((from, radius), (0.0, 10.0));
        assert!((to - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        a.anticlockwise = Some(false);
        let Some(PaperShape::Arc { from, to, .. }) = a.shape_with(V(0.0, 7.0)) else {
            panic!();
        };
        assert!((from - std::f64::consts::FRAC_PI_2).abs() < 1e-12 && to == 0.0);
        // A second click on its start (or out along the same ray) ends nothing: an arc
        // isn't a whole turn by accident.
        assert_eq!(a.shape_with(V(10.0, 0.0)), None);
        assert_eq!(a.shape_with(V(25.0, 0.0)), None);
    }
}
