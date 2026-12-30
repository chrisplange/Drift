//! Drawing views from a 3D model (drift-releases#35, a prototype): File → Import of an OBJ or
//! STL file asks which views to draw, shows the sheet they make, and brings them in as curves
//! with a view of each, on that sheet if wanted, all in one undo step. Beside the sheet is the
//! model in 3D; clicking a face in either makes it the front, and a section's cut is dragged in
//! either: a pane through the model, a line across the views that see it edge-on.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Document, Sheet, SheetId, TitleBlock, ViewId, Viewport};
use drift_draft::page::Drawing;
use drift_edit::fills::PatternLibrary;
use drift_io::model::{
    self, Angle, Beside, Cut, Faces, Features, Ink, Level, Mesh, Model, ModelFile, Options, Seen,
    Side, Solid, Target, Turn, ViewSet,
};

use eframe::egui::Color32;

use crate::app::import_ui::{ImportAs, reading};
use crate::app::model_3d::{
    Model3d, Plane, SNAP_REACH, Subject, caught_mark, caught_said, cut_from, cut_length, cut_said,
    cut_step, on_level, pointed_at, resize_cursor, section_name, settled, tag,
};
use crate::app::sheets_ui::ImportSummary;
use crate::icons::Glyph;
use crate::*;

/// A model waiting for its dialog.
pub(crate) struct PendingModel {
    pub name: String,
    model: Model,
    /// Which file it is, for the drawing to remember, and where, for this session to. (None
    /// for one a CAD drawing holds.)
    file: Option<ModelFile>,
    path: Option<FilePath>,
    /// What else the add-on for Blender says of it: the cameras sent as views.
    extras: drift_io::model::Extras,
    /// What there is of it without the parts left out.
    parts: PartsShown,
    /// The hatch patterns there are to choose from: the drawing's, or for a new one, those
    /// every drawing has.
    patterns: PatternLibrary,
    pub options: Options,
    /// Whether Blender wrote the file.
    blender: bool,
    /// The file says its unit and which way is up, as the one the Drift add-on writes does.
    said: bool,
    pub new_drawing: bool,
    /// Put the views on a new sheet, at one scale.
    pub sheet: bool,
    /// The views as last drawn, and what with.
    drawn: Option<(Options, Result<ViewSet, String>)>,
    /// The page they make, and what it was made with (no page if they have too many lines to
    /// make it each time, or it couldn't be made).
    page: Option<(Options, bool, Option<Page>)>,
    /// The faces of what is shown.
    faces: Faces,
    /// Which of them is seen where, and what that was made with: the options, and how much of
    /// the views is a pixel.
    seen: Option<(Options, f64, Seen)>,
    /// How the model was turned and cut before each change to that, the latest last.
    turns: Vec<Step>,
    /// And before each of those was undone, for redoing.
    undone: Vec<Step>,
    /// The cuts as they were when last left alone: what a change to them is taken back to.
    settled: Cuts,
    /// The section the dialog is about just now: the one last pointed at, dragged or typed.
    cut_on: Option<Side>,
    /// The cut being dragged, and how far through the model it has got.
    held: Option<(Side, f64)>,
    /// The line being dragged on the sheet.
    grab: Option<Grab>,
    /// What the model has for a cut to be caught on, found when a section is first there.
    features: Option<Features>,
    /// Where those are along each section's way, and how the model was turned and sized when
    /// that was worked out.
    levels: Option<((Turn, f64), BTreeMap<Side, Levels>)>,
    /// The section whose number has the keyboard.
    typing: Option<Side>,
    /// How long it took to draw the views last, and the page of them, in seconds: a model
    /// whose take too long isn't drawn again at each move of a dragged cut.
    took: (f64, f64),
    /// What tells the time, in seconds.
    clock: Clock,
    /// The model in 3D.
    solid: Model3d,
    /// What the pointer was over in the sheet, for the model to light up too.
    over: Option<Target>,
    /// Where the preview was drawn last.
    #[cfg(test)]
    shown: Option<Shown>,
    /// And the cuts' lines on it.
    #[cfg(test)]
    lines: Vec<SheetCut>,
    /// Where the dialog is.
    top: theme::DialogTop,
    /// How tall its scrolled part has been at most, in a window of that size.
    tallest: (egui::Vec2, f32),
}

/// Where a model comes from, and what that says of it.
struct ModelFrom {
    file: Option<ModelFile>,
    path: Option<FilePath>,
    /// The unit it starts in, in millimetres.
    unit_mm: f64,
    blender: bool,
    said: Option<Beside>,
    extras: drift_io::model::Extras,
}

/// A model without the parts that are left out.
struct PartsShown {
    /// Which those are.
    left_out: BTreeSet<String>,
    /// Its mesh, or none with nothing left out: the model's own.
    mesh: Option<Mesh>,
    /// The materials there are in it, which can each have a hatch.
    materials: Vec<String>,
}

impl PartsShown {
    fn all(model: &Model) -> Self {
        Self::of(model, &BTreeSet::new())
    }

    fn of(model: &Model, left_out: &BTreeSet<String>) -> Self {
        let shown = model.without(left_out);
        Self {
            left_out: left_out.clone(),
            materials: shown.materials_shown().map(str::to_owned).collect(),
            mesh: match shown {
                std::borrow::Cow::Borrowed(_) => None,
                std::borrow::Cow::Owned(model) => Some(model.mesh),
            },
        }
    }
}

/// What tells the time, in seconds from whenever.
type Clock = Box<dyn Fn() -> f64>;
/// What there is along a section's way to catch its cut.
type Levels = std::rc::Rc<Vec<Level>>;
/// Where each section cuts, as [`Options::cuts`] has it.
type Cuts = BTreeMap<Side, f64>;
/// What Undo takes back to.
type Step = (Turn, Cuts);

/// A cut as a view on the sheet shows it, on the screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetCut {
    pub cut: Cut,
    pub through: f64,
    /// The view it is across.
    pub view: Side,
    pub a: egui::Pos2,
    pub b: egui::Pos2,
    /// How far a millimetre towards its looker goes on the screen, in points.
    pub toward: egui::Vec2,
    /// How large its arrows and dashes are drawn, 1 at most: less across a view shown small.
    size: f32,
    /// The sheet has the section's own mark here: this is drawn only as what is held.
    pub marked: bool,
}

/// A cut's line being dragged on the sheet: as it was when that began, and where the pointer was.
#[derive(Clone, Copy)]
struct Grab {
    line: SheetCut,
    origin: egui::Pos2,
}

/// How near the pointer has to be to a cut's line on the sheet to have it, in points.
const LINE_REACH: f32 = 6.0;
/// And a finger.
const LINE_REACH_TOUCH: f32 = 14.0;
/// How far a cut's line stands out past its view at each end, in points.
const LINE_OVER: f32 = 9.0;
/// A model whose views and page took longer than this to draw last, in seconds, isn't cut
/// afresh at each move of a drag, only when the cut is let go of: at under eight frames a
/// second the drag would lag the pointer. (Measured, not guessed from the model's size: what
/// takes long is hidden lines and many views as much as many triangles.)
const LIVE_SECONDS: f64 = 0.12;

/// What the preview shows: the views as they will be on the sheet, or (with no sheet) as they
/// lie in the drawing, with their names and where those go.
struct Page {
    drawing: Drawing,
    paper: bool,
    names: Vec<(DVec2, &'static str)>,
    /// The sections whose marks it shows, each with the view its mark is across.
    marks: Vec<(Side, Side)>,
    /// Where the middle of the views is on it, and their scale (1 : `scale`).
    middle: DVec2,
    scale: f64,
}

/// Where the preview shows the views: their middle, and its place and pixels to a millimetre.
#[derive(Clone, Copy)]
struct Shown {
    middle: DVec2,
    at: egui::Pos2,
    px: f64,
}

impl Shown {
    fn place(&self, p: DVec2) -> egui::Pos2 {
        let d = (p - self.middle) * self.px;
        self.at + egui::vec2(d.x as f32, -d.y as f32)
    }

    fn found(&self, p: egui::Pos2) -> DVec2 {
        let d = p - self.at;
        self.middle + DVec2::new(f64::from(d.x), -f64::from(d.y)) / self.px
    }
}

impl PendingModel {
    /// Take up which parts are left out, if that has changed: the picture, its faces and what
    /// catches a cut are of those that are shown.
    fn update_parts(&mut self) {
        if self.parts.left_out == self.options.left_out {
            return;
        }
        let made = reading(|| {
            let parts = PartsShown::of(&self.model, &self.options.left_out);
            let mesh = parts.mesh.as_ref().unwrap_or(&self.model.mesh);
            let faces = Faces::new(mesh);
            let solid = Solid::new(mesh, &faces);
            Ok((parts, faces, solid))
        });
        let Ok((parts, faces, solid)) = made else {
            // (They can't be shown so: back to what is.)
            self.options.left_out.clone_from(&self.parts.left_out);
            return;
        };
        (self.parts, self.faces) = (parts, faces);
        self.solid.show_parts(solid);
        // (Faces are told by their numbers, which are others now.)
        (self.features, self.levels, self.seen, self.over) = (None, None, None, None);
    }

    /// The mesh of what is shown.
    fn mesh(&self) -> &Mesh {
        self.parts.mesh.as_ref().unwrap_or(&self.model.mesh)
    }

    /// Whether no part is left to draw.
    fn is_bare(&self) -> bool {
        self.mesh().triangles.is_empty()
    }

    /// The views as the options have them, drawn again only when those change.
    pub fn views(&mut self) -> &Result<ViewSet, String> {
        let views = match self.drawn.take() {
            Some((options, views)) if options == self.options => views,
            _ => {
                let from = (self.clock)();
                let views = reading(|| self.model.views(&self.options));
                self.took.0 = (self.clock)() - from;
                views
            }
        };
        &self.drawn.insert((self.options.clone(), views)).1
    }

    /// Turn the model another way, which can be undone.
    fn turn_to(&mut self, turn: Turn) {
        if turn != self.options.turn {
            self.turns.push((self.options.turn, self.settled.clone()));
            self.undone.clear();
            self.options.turn = turn;
        }
    }

    /// Note a cut that was moved and then left alone, so it can be undone: one step for a whole
    /// drag, or a number typed.
    fn settle_cuts(&mut self, busy: bool) {
        if !busy && self.held.is_none() && self.options.cuts != self.settled {
            let before = std::mem::replace(&mut self.settled, self.options.cuts.clone());
            self.turns.push((self.options.turn, before));
            self.undone.clear();
        }
    }

    fn undo_turn(&mut self) {
        if let Some((turn, cuts)) = self.turns.pop() {
            self.undone
                .push((self.options.turn, self.options.cuts.clone()));
            self.restore(turn, cuts);
        }
    }

    fn redo_turn(&mut self) {
        if let Some((turn, cuts)) = self.undone.pop() {
            self.turns
                .push((self.options.turn, self.options.cuts.clone()));
            self.restore(turn, cuts);
        }
    }

    fn restore(&mut self, turn: Turn, cuts: Cuts) {
        self.options.turn = turn;
        self.options.cuts.clone_from(&cuts);
        self.settled = cuts;
        (self.held, self.grab) = (None, None);
    }

    /// How far through the model the section `side` cuts, as it is being dragged if it is.
    fn through(&self, side: Side) -> f64 {
        match self.held {
            Some((held, through)) if held == side => through,
            _ => self.options.cut(side),
        }
    }

    /// The sections that are on.
    fn sections(&self) -> impl Iterator<Item = Side> + '_ {
        let on = |side: &Side| self.options.sides.contains(side);
        SECTIONS.into_iter().map(|(side, _)| side).filter(on)
    }

    /// The section the dialog is about just now: the one last touched, or the first there is.
    fn current_cut(&self) -> Option<Side> {
        let on = self.cut_on.filter(|side| self.options.sides.contains(side));
        on.or_else(|| self.sections().next())
    }

    /// What there is along the way of the section `side` to catch its cut.
    fn levels(&mut self, side: Side) -> Levels {
        let key = (self.options.turn, self.options.unit_mm);
        if self.levels.as_ref().is_none_or(|(of, _)| *of != key) {
            self.levels = Some((key, BTreeMap::new()));
        }
        if let Some(levels) = self.levels.as_ref().and_then(|(_, l)| l.get(&side)) {
            return levels.clone();
        }
        let framing = self.views().as_ref().ok().map(ViewSet::framing);
        let found = framing.and_then(|framing| {
            let cut = Cut::new(side, framing.size())?;
            if self.features.is_none() {
                let found = reading(|| Ok(Features::new(self.mesh(), &self.faces)));
                self.features = Some(found.unwrap_or_default());
            }
            Some(self.features.as_ref()?.levels(&framing, &cut))
        });
        let found = Levels::new(found.unwrap_or_default());
        if let Some((_, levels)) = &mut self.levels {
            levels.insert(side, found.clone());
        }
        found
    }

    /// What there is to catch the cut of the section `side`.
    #[cfg(test)]
    pub(crate) fn cut_levels(&mut self, side: Side) -> Vec<Level> {
        self.levels(side).to_vec()
    }

    /// Places along the rim of the current cut's pane, in the 3D picture, clear of the model.
    #[cfg(test)]
    pub(crate) fn rim_shown(&self) -> Vec<egui::Pos2> {
        self.solid.rim_shown(1.0)
    }

    /// Where a point of the model, as its file has it, is in the 3D picture.
    #[cfg(test)]
    pub(crate) fn pictured(&self, p: drift_core::DVec3) -> Option<egui::Pos2> {
        self.solid.pictured(p, 1.0)
    }

    /// What the cut of the section `side` is on, if it is on something.
    #[cfg(test)]
    pub(crate) fn cut_caught(&mut self, side: Side) -> Option<model::Caught> {
        let through = self.through(side);
        on_level(&self.levels(side), through).map(|level| level.kind)
    }

    /// Whether the views are drawn again at each move of a dragged cut, not only once it is let
    /// go of: while drawing them is quick enough to keep up.
    pub(crate) fn is_live(&self) -> bool {
        self.took.0 + self.took.1 <= LIVE_SECONDS
    }

    /// Tell the time by `clock` from now on.
    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, clock: impl Fn() -> f64 + 'static) {
        self.clock = Box::new(clock);
    }

    /// A cut dragged to `through`: shown there at once, and the section drawn again unless that
    /// would hold the drag up.
    fn hold_cut(&mut self, side: Side, through: f64) {
        self.held = Some((side, through));
        self.cut_on = Some(side);
        if self.is_live() {
            self.options.cuts.insert(side, through);
        }
    }

    /// The cut being dragged, let go of where it is.
    fn drop_cut(&mut self) {
        if let Some((side, through)) = self.held.take() {
            self.options.cuts.insert(side, through);
        }
        self.grab = None;
    }

    /// The face seen at `p` in the views, and where it shows. `step` is a pixel's worth of them.
    fn pointed(&mut self, p: DVec2, step: f64) -> Option<(Target, Vec<drift_core::Bounds>)> {
        let made = self.seen.as_ref();
        if !made.is_some_and(|(o, s, _)| (o, s) == (&self.options, &step)) {
            let set = self.views().as_ref().ok()?.clone();
            let seen = reading(|| Ok(Seen::new(self.mesh(), &self.faces, &set, step)));
            self.seen = Some((self.options.clone(), step, seen.unwrap_or_default()));
        }
        let (.., seen) = self.seen.as_ref()?;
        let target = seen.at(p)?;
        Some((target, seen.shown(&target)))
    }

    /// Make a face the front.
    fn face(&mut self, target: &Target) {
        self.turn_to(target.faced(&self.faces, &self.options.turn));
    }

    /// Where a view is on the screen.
    #[cfg(test)]
    pub(crate) fn view_shown(&self, side: Side) -> Option<egui::Rect> {
        let (_, set) = self.drawn.as_ref()?;
        let view = set.as_ref().ok()?.views.iter().find(|v| v.side == side)?;
        let shown = self.shown?;
        let (min, max) = (view.bounds.min, view.bounds.max);
        Some(egui::Rect::from_two_pos(shown.place(min), shown.place(max)))
    }

    /// Where the cut of the section `side` is drawn across the view `view`.
    #[cfg(test)]
    pub(crate) fn cut_shown(&self, side: Side, view: Side) -> Option<SheetCut> {
        let found = |c: &&SheetCut| (c.cut.side, c.view) == (side, view);
        self.lines.iter().find(found).copied()
    }

    /// Where a section's handle is on the model in 3D, and how far a millimetre towards its
    /// looker goes there.
    #[cfg(test)]
    pub(crate) fn handle_shown(&self, side: Side) -> Option<(egui::Pos2, egui::Vec2)> {
        self.solid.handle_shown(side)
    }

    /// The section the dialog is about just now.
    #[cfg(test)]
    pub(crate) fn cut_current(&self) -> Option<Side> {
        self.current_cut()
    }

    /// Where the model is shown in 3D.
    #[cfg(test)]
    pub(crate) fn solid_shown(&self) -> egui::Rect {
        self.solid.rect
    }

    #[cfg(test)]
    pub(crate) fn page_shown(&self) -> Option<&Drawing> {
        self.page.as_ref()?.2.as_ref().map(|page| &page.drawing)
    }

    /// The model's name, without its extension.
    fn stem(&self) -> &str {
        self.name.rsplit_once('.').map_or(&self.name, |(s, _)| s)
    }
}

/// The units a model may be in: what the dialog calls them, and their millimetres.
pub(crate) const UNITS: [(&str, &str, f64); 5] = [
    ("mm", "millimeters", 1.0),
    ("cm", "centimeters", 10.0),
    ("m", "meters", METRE),
    ("in", "inches", INCH),
    ("ft", "feet", 304.8),
];
const METRE: f64 = 1000.0;
const INCH: f64 = 25.4;

/// The sections, as the dialog lists them.
const SECTIONS: [(Side, &str); 3] = [
    (Side::SectionFront, "From the front"),
    (Side::SectionSide, "From the right"),
    (Side::SectionPlan, "From above"),
];

/// Over this many curves, the mesh is more likely a sculpt than a part.
const MANY_CURVES: usize = 20_000;
/// Over this many, the preview shows the lines without making the page.
const TOO_MANY_TO_PREVIEW: usize = 5_000;

/// A unit's name in the preferences.
pub(crate) fn unit_key(unit_mm: f64) -> Option<&'static str> {
    UNITS.iter().find(|(.., mm)| *mm == unit_mm).map(|u| u.0)
}

/// The unit [`unit_key`] named.
pub(crate) fn unit_of_key(key: &str) -> Option<f64> {
    UNITS.iter().find(|(name, ..)| *name == key).map(|u| u.2)
}

/// Whether a file is an OBJ that Blender wrote, which says so at its top. Blender's unit is the
/// meter unless the modeller took its numbers for something else.
fn from_blender(name: &str, bytes: &[u8]) -> bool {
    name.to_ascii_lowercase().ends_with(".obj") && bytes.starts_with(b"# Blender")
}

/// The unit the dialog starts with, for a model `longest` units of its file across: the one
/// `last` used if that gives a likely size, else meters for one from Blender that isn't too
/// big for that, else millimeters.
fn starting_unit(longest: f64, blender: bool, last: Option<f64>) -> f64 {
    // (Under 100 mm, a file from Blender is more likely still in meters.)
    let least = if blender { 100.0 } else { 3.0 };
    match last {
        Some(unit) if (least..=100.0 * METRE).contains(&(longest * unit)) => unit,
        _ if blender && longest <= 100.0 => METRE,
        _ => 1.0,
    }
}

/// The units a model is more likely in than the one chosen, the likeliest first, by its longest
/// side as that has it: a part under 3 mm is likely in meters (as Blender writes them) or
/// inches, and one over 100 m in millimeters. In an `imperial` drawing inches are likelier, and
/// asked after for parts of up to a foot of them. One from Blender that is over 10 m in meters
/// may be a part drawn in millimeters. Empty when the size is a likely one.
fn likelier_units(
    longest_mm: f64,
    unit_mm: f64,
    imperial: bool,
    blender: bool,
) -> Vec<(&'static str, f64)> {
    let in_file = longest_mm / unit_mm;
    let small = if imperial { 12.0 } else { 3.0 };
    let to: &[f64] = if unit_mm < INCH && longest_mm > 0.0 && longest_mm < small {
        if imperial {
            &[INCH, METRE]
        } else {
            &[METRE, INCH]
        }
    } else if (unit_mm > 1.0 && longest_mm > 100.0 * METRE)
        || (blender && unit_mm == METRE && longest_mm > 10.0 * METRE)
    {
        &[1.0]
    } else {
        &[]
    };
    // (Only those that give a likelier size.)
    to.iter()
        .filter(|mm| (3.0..=100.0 * METRE).contains(&(in_file * **mm)))
        .filter_map(|to| UNITS.into_iter().find(|(.., mm)| mm == to))
        .map(|(_, name, mm)| (name, mm))
        .collect()
}

/// A length to three figures, for a size that may be tiny or vast (`0.12 mm`, `120 m`, `4.7 in`).
fn rough_length(mm: f64, imperial: bool) -> String {
    let (v, unit) = match mm {
        _ if imperial && mm >= 24.0 * INCH => (mm / 304.8, "ft"),
        _ if imperial => (mm / INCH, "in"),
        _ if mm >= 1e6 => (mm / 1e6, "km"),
        _ if mm >= 1e4 => (mm / 1e3, "m"),
        _ => (mm, "mm"),
    };
    let places = (2 - v.max(1e-9).log10().floor() as i32).clamp(0, 9) as usize;
    let text = format!("{v:.places$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    format!("{text} {unit}")
}

/// Whether there is nothing at all in a drawing, so its views can go at the origin and set its
/// scale.
fn is_bare(doc: &Document) -> bool {
    doc.is_empty()
        && doc.instances().next().is_none()
        && doc.texts().next().is_none()
        && doc.annotations().next().is_none()
        && doc.underlays().next().is_none()
        && doc.views().next().is_none()
        && doc.sheets().all(|(_, s)| s.annotations.is_empty())
}

/// The views a section's mark could be drawn across, of those `set` has, the likeliest first:
/// the plain view one would look for it in (the top view for an upright cut, the front view
/// for a level one), then the others that see the cut edge-on. None if none is drawn.
fn mark_views(set: &ViewSet, section: Side) -> Vec<&model::Placed> {
    let likely: &[Side] = match section {
        Side::SectionFront => &[Side::Top, Side::Bottom, Side::Right, Side::Left],
        Side::SectionSide => &[Side::Top, Side::Front, Side::Bottom, Side::Back],
        Side::SectionPlan => &[Side::Front, Side::Right, Side::Left, Side::Back],
        _ => &[],
    };
    let drawn = |side: &Side| set.views.iter().find(|v| v.side == *side);
    likely.iter().filter_map(drawn).collect()
}

/// How far a section mark's flag reaches from the end of its cutting line, on paper in
/// millimetres, as [`crate::flags`] draws it in the drawing's style: out along the line, to
/// the side the mark looks (its wedge), and to the other side. `level` for a line that runs
/// across the sheet, not up it; `sheet` is how many letters the sheet's number has, which one
/// style writes beside the flag.
fn flag_reach(style: &drift_core::DraftStyle, level: bool, sheet: usize) -> [f64; 3] {
    use crate::annotations::{PT_PER_MM, paper_font};
    use crate::flags::{TIP, flag_radius, line_gap};
    // (In the points it is laid out in.)
    let font = paper_font(style.text_height);
    let r = flag_radius(font);
    let mut reach = [2.0 * r + line_gap(r), TIP * r, r];
    if style.mark == drift_core::MarkStyle::Caption {
        // Its sheet is written beside the ring, level with it: out past the end of a level
        // line, or to one side of an upright one. As wide as a long sheet number.
        let size = (0.5 * r).max(0.72 * font);
        // (Capitals and figures are under three quarters of their size wide.)
        let beside = (0.35 * r).max(6.0) + sheet as f32 * 0.75 * size;
        if level {
            reach[0] += beside;
        } else {
            reach[1] = reach[1].max(r + beside);
            reach[2] = reach[2].max(r + beside);
        }
    }
    // (And the width of a line, and a hair.)
    reach.map(|way| f64::from(way / PT_PER_MM) + 0.6)
}

/// How far the view `across` can be widened each way before it shows something of another
/// view, or (with `titled`) its title runs into the one under it: to the left, right, down and
/// up, from what it draws, in the views' millimetres at 1 : `scale`.
fn room_round(set: &ViewSet, across: &model::Placed, scale: f64, titled: bool) -> [f64; 4] {
    let longest = set.size.max_element();
    // (One with no view beside it has the sheet that way. Views in line are this near.)
    let free = longest * 0.6;
    let keep = longest * 0.02;
    let (b, mut room) = (across.bounds, [f64::INFINITY; 4]);
    for other in set.views.iter().filter(|v| v.side != across.side) {
        let o = other.bounds;
        let level = o.min.y < b.max.y + free && o.max.y > b.min.y - free;
        let upright = o.min.x < b.max.x + free && o.max.x > b.min.x - free;
        if level && o.max.x <= b.min.x {
            room[0] = room[0].min(b.min.x - o.max.x - keep);
        }
        if level && o.min.x >= b.max.x {
            room[1] = room[1].min(o.min.x - b.max.x - keep);
        }
        if upright && o.max.y <= b.min.y {
            // (Its own title is under it, and goes down with its foot.)
            let title = (drift_draft::sheet::VIEW_TITLE_DEPTH + 2.0) * scale;
            let title = if titled { title } else { 0.0 };
            room[2] = room[2].min(b.min.y - o.max.y - keep - title);
        }
        if upright && o.min.y >= b.max.y {
            room[3] = room[3].min(o.min.y - b.max.y - keep);
        }
    }
    let least = longest * model::VIEW_MARGIN;
    room.map(|way| way.max(least))
}

/// A section's cutting line across a view, with whole flags: its ends, the way to the
/// section's looker, and how far the view can be widened each way (left, right, down, up).
struct MarkLine {
    a: DVec2,
    b: DVec2,
    toward: DVec2,
    room: [f64; 4],
}

/// The cutting line of `cut` across the view `across`, its flags clear of the view's own lines
/// where there is the room for that, or else as far apart as leaves them whole: `out` is how
/// far a flag reaches past an end, and `aside` to the side it looks and the other. None if
/// there isn't room for the flags whole, with a line between them.
fn mark_line(
    set: &ViewSet,
    (cut, through): (&Cut, f64),
    across: &model::Placed,
    ([out, look, back], scale): ([f64; 3], f64),
    titled: bool,
) -> Option<MarkLine> {
    let edge = cut.line(through, across, 0.0)?;
    let room = room_round(set, across, scale, titled);
    let [left, right, down, up] = room;
    let past = |way: DVec2| match (way.x.abs() > way.y.abs(), way.x < 0.0, way.y < 0.0) {
        (true, true, _) => left,
        (true, false, _) => right,
        (false, _, true) => down,
        (false, _, false) => up,
    };
    let along = (edge.b - edge.a).normalize_or_zero();
    // Each end as far past the view's lines as a flag leaves, a little at most.
    let most = set.size.max_element() * 0.03;
    let a = edge.a - along * (past(-along) - out).min(most);
    let b = edge.b + along * (past(along) - out).min(most);
    // To each side of the line, a flag's wedge and its back have to be in the view too.
    let beside = |way: DVec2, reach: f64| {
        let edge = across.bounds.center() + way * (across.bounds.size() * 0.5).dot(way.abs());
        (edge - a).dot(way) + past(way) >= reach
    };
    let sides = beside(-edge.toward, look) && beside(edge.toward, back);
    // (And enough of a line between the flags to be one.)
    (sides && (b - a).dot(along) >= out * 0.25).then_some(MarkLine {
        a,
        b,
        toward: edge.toward,
        room,
    })
}

/// A section mark for each section of `set`, at the cut and looking the way the section does,
/// linked to the section's own view (one of `views`, in the set's order, at 1 : `scale`) so its
/// flags read that view's number and sheet. Inside the caller's transaction. Which sections
/// got one, and in which view.
///
/// It goes across the likeliest of [`mark_views`] that has room for it whole: its flags clear
/// of the view's own lines, or failing that nearer each other, over them. The view is widened
/// to hold the flags, as far as it can be without showing its neighbours or sending its title
/// into the view under it. Where no view has that room (they are small on the paper) the title
/// is let go under, and where even that isn't enough the section gets no mark, rather than one
/// whose flags the view's edge cuts through: those sections are the second list.
fn add_section_marks(
    doc: &mut Document,
    set: &ViewSet,
    options: &Options,
    views: &[ViewId],
    (at, scale, sheet): (DVec2, f64, usize),
) -> (Vec<(Side, Side)>, Vec<Side>) {
    let mut marked = Vec::new();
    let mut cramped = Vec::new();
    // What each view has to show: what it draws, and the flags across it.
    let mut needs: Vec<drift_core::Bounds> = set
        .views
        .iter()
        .map(|v| drift_core::Bounds {
            min: v.bounds.min + at,
            max: v.bounds.max + at,
        })
        .collect();
    let style = doc.draft_style();
    for (section, view) in set.views.iter().zip(views) {
        let side = section.side;
        let Some(cut) = Cut::new(side, set.size) else {
            continue;
        };
        let cut = (&cut, options.cut(side));
        let likely = mark_views(set, side);
        let fits = |titled: bool| {
            let lines = likely.iter().copied().map(|across| {
                let level = cut.0.line(cut.1, across, 0.0)?.toward.x == 0.0;
                let reach = flag_reach(&style, level, sheet).map(|way| way * scale);
                let line = mark_line(set, cut, across, (reach, scale), titled)?;
                Some((across, line, reach))
            });
            lines.flatten().next()
        };
        let Some((across, line, [out, look, back])) = fits(true).or_else(|| fits(false)) else {
            if !likely.is_empty() {
                cramped.push(side);
            }
            continue;
        };
        // Its flags point to the left of a → b unless flipped; the section looks away from
        // its looker.
        let along = (line.b - line.a).normalize_or_zero();
        let mark = drift_core::Annotation::Section {
            a: line.a + at,
            b: line.b + at,
            via: Vec::new(),
            label: drift_edit::labels::next_mark_label(doc, true),
            sheet: String::new(),
            flip: along.perp().dot(line.toward) > 0.0,
            view: Some(*view),
            set: Default::default(),
        };
        if doc.add_annotation(mark).is_err() {
            continue;
        }
        marked.push((side, across.side));
        // The view it is across, widened to hold all of it: no further any way than there
        // is room.
        let k = set.views.iter().position(|v| v.side == across.side);
        let Some((id, need)) = k.and_then(|k| Some((views.get(k)?, needs.get_mut(k)?))) else {
            continue;
        };
        let Some(mut held) = doc.view(*id).cloned() else {
            continue;
        };
        let mut crop = held.crop();
        let [left, right, down, up] = line.room;
        let most = drift_core::Bounds {
            min: (across.bounds.min + at - DVec2::new(left, down)).min(crop.min),
            max: (across.bounds.max + at + DVec2::new(right, up)).max(crop.max),
        };
        for end in [line.a - along * out, line.b + along * out] {
            for aside in [-line.toward * look, line.toward * back, DVec2::ZERO] {
                let p = (end + at + aside).clamp(most.min, most.max);
                crop.include(p);
                need.include(p);
            }
        }
        held.center = crop.center();
        held.size = crop.size();
        doc.set_view(*id, held);
    }
    if !marked.is_empty() {
        let mut crops: Vec<drift_core::Bounds> = views
            .iter()
            .zip(&needs)
            .map(|(id, need)| doc.view(*id).map_or(*need, |v| v.crop()))
            .collect();
        part_crops(&mut crops, &needs);
        for (id, crop) in views.iter().zip(crops) {
            if let Some(mut view) = doc.view(*id).cloned()
                && view.crop() != crop
            {
                view.center = crop.center();
                view.size = crop.size();
                doc.set_view(*id, view);
            }
        }
    }
    (marked, cramped)
}

/// Take in the crops that overlap, so each view shows only what is its own (one widened for a
/// mark would have its neighbour show some of the mark too): to a line between them, clear of
/// what each `needs` to show. Two whose needs no such line parts are left as they are.
fn part_crops(crops: &mut [drift_core::Bounds], needs: &[drift_core::Bounds]) {
    for i in 0..crops.len() {
        for j in i + 1..crops.len() {
            // Each way they could be parted: how much of them overlaps that way, and which is
            // on the low side.
            let parted = [(0, i, j), (0, j, i), (1, i, j), (1, j, i)]
                .into_iter()
                .filter(|&(way, low, high)| needs[low].max[way] <= needs[high].min[way])
                .map(|(way, low, high)| {
                    let over = crops[low].max[way] - crops[high].min[way];
                    (over, way, low, high)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let apart = (0..2).any(|way| {
                crops[i].max[way] <= crops[j].min[way] || crops[j].max[way] <= crops[i].min[way]
            });
            if let Some((_, way, low, high)) = parted.filter(|_| !apart) {
                let between = (crops[low].max[way] + crops[high].min[way]) * 0.5;
                let between = between.clamp(needs[low].max[way], needs[high].min[way]);
                crops[low].max[way] = between;
                crops[high].min[way] = between;
            }
        }
    }
}

/// Draw `set` in `doc`, moved by `at`, with a view of each on sheet `on` (or none), inside the
/// caller's transaction. In a `bare` drawing they set its scale. Each section gets its mark
/// (see [`add_section_marks`]). The views made, and theirs; and the sections whose marks show
/// in a view on the sheet, with which.
fn place(
    doc: &mut Document,
    set: &ViewSet,
    options: &Options,
    on: Option<SheetId>,
    at: DVec2,
    bare: bool,
) -> (model::Placement, Vec<(Side, Side)>) {
    let all = set.bounds();
    let mut style = doc.draft_style();
    let area = on
        .and_then(|id| doc.sheet(id))
        .map(drift_draft::sheet::view_area);
    // (Room for the views' titles and dimensions.)
    let margin = DVec2::splat(set.size.max_element() * 0.32);
    let imperial = !doc.units().length.is_metric();
    let fit = |margin: DVec2| match &area {
        Some(area) => drift_core::sheets::fit_scale(all.size() + margin, area.size(), imperial),
        None => style.scale,
    };
    let mut scale = fit(margin);
    // And for the sections' marks, whose flags stand out past the views they are across: as
    // large as they are at the scale that would otherwise fit.
    if set
        .views
        .iter()
        .any(|v| !mark_views(set, v.side).is_empty())
    {
        let flag = flag_reach(&style, false, 0)[0] * scale + set.size.max_element() * 0.03;
        scale = fit(margin.max(DVec2::splat(2.0 * flag)));
    }
    if bare {
        // Notes and dimensions on the canvas at the size they will have on the sheet.
        style.scale = scale;
        doc.set_draft_style(style);
    }
    let added = model::add_to_document(doc, set, at, scale);
    for id in &added.views {
        if let Some(view) = doc.view(*id).cloned() {
            doc.set_view(*id, view.annotated_for(style.scale));
        }
    }
    // (Before the views are put on the sheet: a view widened for its mark is placed by where
    // its middle then is, so what it draws stays where it was.)
    let mut added = added;
    // (What a flag reads of the sheet: its number, or a dash.)
    let number = on
        .and_then(|id| doc.sheet(id))
        .map(|s| s.fields.number.trim().chars().count());
    let sheet = number.unwrap_or(1).max(1);
    let (mut marked, cramped) =
        add_section_marks(doc, set, options, &added.views, (at, scale, sheet));
    for side in cramped {
        added.report.notes.push(format!(
            "{}: its section mark was left out, as the views are too small on the paper for \
             its flags",
            side.label()
        ));
    }
    if let (Some(id), Some(area)) = (on, area)
        && let Some(mut sheet) = doc.sheet(id).cloned()
    {
        // As they are laid out, so the views still line up on the paper.
        let middle = at + all.center();
        let port = |id: &ViewId| {
            let v = doc.view(*id)?;
            let mut port = Viewport::new(*id, area.center() + (v.center - middle) / scale);
            port.title = true;
            Some(port)
        };
        sheet.viewports.extend(added.views.iter().filter_map(port));
        doc.set_sheet(id, sheet);
    }
    // (A view at another scale than the drawing's notes are set for leaves them out.)
    let shows = |side: Side| {
        let at = set.views.iter().position(|v| v.side == side);
        let view = at.and_then(|k| doc.view(*added.views.get(k)?));
        view.is_some_and(|v| v.notes)
    };
    marked.retain(|(_, across)| shows(*across));
    (added, marked)
}

/// What a 3D model says while they are off.
pub(crate) const OFF: &str = "Views from 3D models are experimental: turn them on in \
                              Preferences → Experimental";

/// The preference that turns them on.
pub(crate) const SWITCH: &str = "Draw views from 3D models";

/// Whether a palette query is one of the words for a 3D model.
pub(crate) fn is_searched_by(query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.len() >= 2
        && [
            "3d model", "model", "obj", "stl", "mesh", "views", "section",
        ]
        .iter()
        .any(|w| w.starts_with(&query))
}

impl DriftApp {
    /// Preferences → Experimental: drawing views from 3D models.
    pub(crate) fn model_prefs(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "3D models");
        let small = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(text).small().weak());
        };
        small(ui, "Still taking shape: it may change between versions.");
        theme::checkbox(ui, &mut self.model_views, SWITCH)
            .on_hover_text("File → Import and Open take OBJ and STL files, and dropped ones too");
        if !self.model_views {
            return;
        }
        small(
            ui,
            "Import an OBJ or STL file to draw its front, top and other views on a sheet.",
        );
        #[cfg(not(target_arch = "wasm32"))]
        theme::checkbox(
            ui,
            &mut self.model_by_itself,
            super::model_follow::BY_ITSELF,
        )
        .on_hover_text(
            "When the model beside a drawing linked to Blender changes, or a section or elevation \
             mark does, draw the views again without asking. If a dimension or a note on them \
             would be lost, Drift asks",
        );
        let angles = [
            (Angle::Third, "Third angle (ASME)"),
            (Angle::First, "First angle (ISO)"),
        ];
        theme::row(ui, "Layout", |ui| {
            if let Some(angle) = theme::segmented(ui, self.new_drawing.projection, &angles) {
                self.new_drawing.projection = angle;
            }
        });
        small(
            ui,
            "In third angle the top view goes above the front one, in first angle below.",
        );
    }

    /// Read a model file and ask which views to draw.
    pub(crate) fn begin_model(
        &mut self,
        name: &str,
        bytes: &[u8],
        as_: Option<ImportAs>,
        now: f64,
    ) {
        let path = self.import_path.take();
        if !self.model_views {
            self.set_status(OFF.into(), true, now);
            return;
        }
        if as_ == Some(ImportAs::Underlay) {
            let why = "a 3D model can't be an underlay: use File → Import to draw views of it";
            self.set_status(format!("Could not import {name}: {why}"), true, now);
            return;
        }
        let read = || {
            let said = Beside::said(bytes).transpose()?;
            Ok((said, Model::read(name, bytes)?))
        };
        match reading(read) {
            Ok((said, model)) => {
                let blender = from_blender(name, bytes);
                let (lo, hi) = model.mesh.bounds();
                let longest = (hi - lo).max_element();
                let from = ModelFrom {
                    file: Some(self.located_file(ModelFile::new(name, bytes), path.as_ref())),
                    path,
                    unit_mm: starting_unit(longest, blender, self.model_unit),
                    blender,
                    said,
                    extras: drift_io::model::Extras::said(bytes),
                };
                self.ask_views(name, model, from, as_.unwrap_or(ImportAs::Geometry), now);
            }
            Err(e) => self.set_status(format!("Could not import {name}: {e}"), true, now),
        }
    }

    /// Ask which views to draw of the 3D model a CAD drawing called `name` holds, with
    /// `unit_mm` millimetres to one of its unit.
    pub(crate) fn ask_model(
        &mut self,
        name: &str,
        mesh: Mesh,
        unit_mm: f64,
        as_: ImportAs,
        now: f64,
    ) {
        // (Its file isn't remembered: views are updated from OBJ and STL files only.)
        let from = ModelFrom {
            file: None,
            path: None,
            unit_mm,
            blender: false,
            said: None,
            extras: Default::default(),
        };
        self.ask_views(name, mesh.into(), from, as_, now);
    }

    /// Ask which views of `model` to draw.
    fn ask_views(&mut self, name: &str, model: Model, from: ModelFrom, as_: ImportAs, now: f64) {
        let ModelFrom {
            file,
            path,
            unit_mm,
            blender,
            said,
            extras,
        } = from;
        let read = || {
            let faces = Faces::new(&model.mesh);
            let solid = Solid::new(&model.mesh, &faces);
            Ok((faces, solid))
        };
        match reading(read) {
            Ok((faces, solid)) => {
                let mut options = Options::new(name);
                options.angle = self.new_drawing.projection;
                options.unit_mm = unit_mm;
                if let Some(said) = &said {
                    (options.unit_mm, options.turn) = (said.unit_mm, said.turn);
                }
                let new_drawing = as_ == ImportAs::NewDrawing;
                let mut patterns = PatternLibrary::default();
                if !new_drawing {
                    patterns.update(self.drawing.editor.doc.custom_patterns());
                }
                for material in &model.materials {
                    let kept = self.new_drawing.hatches.of(material);
                    if let Some(pattern) = kept.and_then(|name| patterns.get(name)) {
                        let hatch = drift_core::Hatch {
                            model: pattern.model,
                            ..drift_core::Hatch::new(&pattern.name)
                        };
                        options.hatches.insert(material.clone(), hatch);
                    }
                }
                // (In tests time stands still but where one sets a clock going: how long a
                // drawing takes there is no matter of theirs.)
                #[cfg(not(test))]
                let clock: Clock = {
                    let started = web_time::Instant::now();
                    Box::new(move || started.elapsed().as_secs_f64())
                };
                #[cfg(test)]
                let clock: Clock = Box::new(|| 0.0);
                self.pending_model = Some(PendingModel {
                    name: name.to_owned(),
                    file,
                    path,
                    extras,
                    parts: PartsShown::all(&model),
                    model,
                    patterns,
                    options,
                    blender,
                    said: said.is_some(),
                    new_drawing,
                    sheet: true,
                    drawn: None,
                    page: None,
                    faces,
                    seen: None,
                    turns: Vec::new(),
                    undone: Vec::new(),
                    settled: Cuts::new(),
                    cut_on: None,
                    held: None,
                    grab: None,
                    features: None,
                    levels: None,
                    typing: None,
                    took: (0.0, 0.0),
                    clock,
                    solid: Model3d::new(solid),
                    over: None,
                    #[cfg(test)]
                    shown: None,
                    #[cfg(test)]
                    lines: Vec::new(),
                    top: theme::DialogTop::default(),
                    tallest: (egui::Vec2::ZERO, 0.0),
                });
            }
            Err(e) => self.set_status(format!("Could not import {name}: {e}"), true, now),
        }
    }

    /// Make the page the preview shows, if what it was made with has changed: by drawing the
    /// views in a scratch drawing just as they will be in this one.
    fn update_model_page(&mut self, pending: &mut PendingModel, painter: &egui::Painter) {
        if pending
            .page
            .as_ref()
            .is_some_and(|(o, sheet, _)| (o, sheet) == (&pending.options, &pending.sheet))
        {
            return;
        }
        let stem = pending.stem().to_owned();
        let set = pending
            .views()
            .as_ref()
            .ok()
            .filter(|set| !set.views.is_empty() && set.curve_count() <= TOO_MANY_TO_PREVIEW);
        let set = set.cloned();
        let from = (pending.clock)();
        let page = set.and_then(|set| {
            reading(|| Ok(self.draw_model_page(pending, &set, stem, painter))).ok()
        });
        pending.took.1 = (pending.clock)() - from;
        // (The page was set in the scratch drawing's font.)
        drift_draft::font::set_drawing_font(self.drawing.editor.drawing_font());
        pending.page = Some((pending.options.clone(), pending.sheet, page));
    }

    fn draw_model_page(
        &self,
        pending: &PendingModel,
        set: &ViewSet,
        stem: String,
        painter: &egui::Painter,
    ) -> Page {
        let mut doc = Document::new();
        let mut sheet = self.fresh_sheet("Sheet 1");
        let mut number = 1;
        if pending.new_drawing {
            self.new_drawing.apply(&mut doc);
            // (Of that drawing: this one's masters aren't there.)
            sheet = self.fresh_sheet_in(&doc, "Sheet 1");
            sheet.fields.number = crate::app::sheet_editor::next_sheet_number(None);
            sheet.fields.title = stem;
        } else {
            let own = &self.drawing.editor.doc;
            doc.set_units(own.units());
            doc.set_logo(own.logo().to_owned());
            doc.set_project(own.project().clone());
            doc.set_fonts(own.fonts().clone());
            number = own.sheets().count() + 1;
            sheet.name = format!("Sheet {number}");
            doc.set_draft_style(own.draft_style());
            // Its layers for models are used again, as they are now.
            for (_, layer) in own
                .layers()
                .filter(|(_, l)| model::LAYERS.contains(&&*l.name))
            {
                doc.add_layer(layer.clone());
            }
        }
        // The first sheet names the project, as in `push_sheet`.
        if !sheet.fields.title.is_empty() {
            let mut project = doc.project().clone();
            project.name = std::mem::take(&mut sheet.fields.title);
            doc.set_project(project);
        }
        let bare = pending.new_drawing || is_bare(&self.drawing.editor.doc);
        if !pending.sheet {
            sheet = Sheet {
                title_block: TitleBlock::None,
                ..Sheet::new("")
            };
        }
        doc.begin();
        let id = doc.add_sheet(sheet);
        let (added, marks) = place(&mut doc, set, &pending.options, Some(id), DVec2::ZERO, bare);
        doc.commit("Views");
        let mut ed = Editor::new(doc);
        let mut sheet = ed.doc.sheet(id).cloned().unwrap_or_else(|| Sheet::new(""));
        let mut names = Vec::new();
        let middle = drift_draft::sheet::view_area(&sheet).center();
        if !pending.sheet {
            for port in &mut sheet.viewports {
                port.title = false;
            }
            names.extend(set.views.iter().map(|v| {
                let under = DVec2::new(v.bounds.center().x, v.bounds.min.y);
                let at = middle + (under - set.bounds().center()) / added.scale;
                (at, v.side.label())
            }));
        }
        let views = ed.doc.placed_views(&sheet);
        let drawing = crate::output::sheet_drawing(
            &mut ed,
            &self.hatch_patterns,
            painter,
            &sheet,
            &views,
            (number, number),
        );
        Page {
            drawing,
            paper: pending.sheet,
            names,
            marks,
            middle,
            scale: added.scale,
        }
    }

    pub(crate) fn model_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut pending) = self.pending_model.take() else {
            return;
        };
        pending.update_parts();
        self.update_model_page(&mut pending, &ctx.debug_painter());
        let units = if pending.new_drawing {
            self.new_drawing.units.units()
        } else {
            self.drawing.editor.doc.units()
        };
        // The layers it will use that don't show.
        let off: Vec<String> = if pending.new_drawing {
            Vec::new()
        } else {
            let layers = self.drawing.editor.doc.layers().map(|(_, l)| l);
            layers
                .filter(|l| model::LAYERS.contains(&&*l.name) && !(l.visible && l.printable))
                .map(|l| l.name.clone())
                .collect()
        };
        let animate = self.animates();
        // (Asked before the dialog is drawn: a number field lets go of the keyboard at Enter.)
        let keyboard_free = ctx.memory(|m| m.focused().is_none());
        let mut choice = None;
        let frame = theme::dialog_frame(&ctx.style_of(ctx.theme()));
        let window = ctx.content_rect().size();
        let modal = pending
            .top
            .modal(ctx, egui::Id::new("model_import"))
            .frame(frame)
            .show(ctx, |ui| {
                let width = (window.x - 64.0).clamp(280.0, 860.0);
                ui.set_width(width);
                theme::dialog_title(ui, &format!("Drawing views from {}", pending.name), false);
                // The preview takes what a small window has left; past that, all but the title
                // and the buttons scrolls.
                let mut ready = false;
                let most = (window.y - 140.0).max(80.0);
                let output = theme::scroll(
                    ui,
                    egui::ScrollArea::vertical()
                        .max_height(most)
                        // (Or it takes only the room the dialog had last frame, and the dialog grows
                        // to its height bit by bit.)
                        .min_scrolled_height(most),
                    |ui| {
                        // (Side by side the options are short, and the pictures get the room.)
                        let wide = width - theme::SCROLL_GUTTER >= TWO_COLUMNS;
                        let options = if wide { 420.0 } else { 480.0 };
                        let tall = (window.y - options).clamp(140.0, 420.0);
                        ready = previews(ui, &mut pending, tall, animate, units);
                        choices(ui, &mut pending, units, wide);
                        // (Last, so that one coming or going moves none of the options.)
                        notes(ui, &mut pending, &off);
                        // It keeps the height it has had: the dialog is centered, and would
                        // move the options under the pointer as a warning went.
                        if !ui.is_sizing_pass() {
                            let height = ui.min_rect().height();
                            let kept = &mut pending.tallest;
                            if kept.0 != window || kept.1 < height {
                                *kept = (window, height);
                            }
                            let top = ui.min_rect().top();
                            ui.expand_to_include_y(top + kept.1);
                        }
                    },
                );
                theme::fade_bottom(ui, &output, frame.fill, theme::SCROLL_GUTTER);
                theme::dialog_buttons(ui, |ui| {
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                    let go = theme::primary_button("Draw views", ui.visuals().dark_mode);
                    // (Enter draws them, unless it is for the control with the keyboard.)
                    let enter = keyboard_free && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.add_enabled(ready, go).clicked() || (ready && enter) {
                        choice = Some(true);
                    }
                });
            });
        // (Not while a number is being typed: that has an undo of its own.)
        if !ctx.text_edit_focused() {
            use egui::{Key, Modifiers};
            // (Redo first: undo's keys are also in it.)
            let redo = ctx.input_mut(|i| {
                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                    || i.consume_key(Modifiers::COMMAND, Key::Y)
            });
            if redo {
                pending.redo_turn();
            } else if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                pending.undo_turn();
            }
        }
        // (A cut is one step however far it was dragged: noted once the pointer lets go.)
        // (Nor while a number is being typed, which changes it at each key.)
        pending.settle_cuts(ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused());
        pending.top.drawn(ctx, modal.response.rect);
        if modal.should_close() && choice.is_none() {
            choice = Some(false);
        }
        match choice {
            Some(true) => self.finish_model(pending, ctx.input(|i| i.time)),
            Some(false) => {}
            None => self.pending_model = Some(pending),
        }
    }

    /// Bring the views in, as the dialog says.
    pub(crate) fn finish_model(&mut self, pending: PendingModel, now: f64) {
        let name = pending.name.clone();
        if drift_platform::crash::catch(|| self.draw_model(pending, now)).is_err() {
            self.import_failed(&name, now);
        }
    }

    /// [`DriftApp::finish_model`], unguarded.
    fn draw_model(&mut self, mut pending: PendingModel, now: f64) {
        let name = pending.name.clone();
        let set = match pending.views().clone() {
            Ok(set) => set,
            Err(e) => {
                self.set_status(format!("Could not import {name}: {e}"), true, now);
                return;
            }
        };
        // Laid out the same way next time.
        self.new_drawing.projection = pending.options.angle;
        // And its materials hatched the same.
        let patterns = &pending.patterns;
        for material in &pending.model.materials {
            let hatch = pending.options.hatches.get(material);
            let kept = &mut self.new_drawing.hatches;
            // (One kept that this drawing hasn't the pattern of wasn't offered: it stays.)
            if hatch.is_some() || kept.of(material).is_some_and(|p| patterns.get(p).is_some()) {
                kept.keep(material, hatch.map(|h| h.pattern.as_str()));
            }
        }
        if pending.new_drawing {
            let file = format!("{}.{}", pending.stem(), drift_io::EXTENSION);
            let doc = self.new_document();
            self.open_drawing(doc, file, None, Metadata::default(), true);
        }
        self.abort_operation();
        let all = set.bounds();
        // Beside what is drawn already.
        let bare = is_bare(&self.drawing.editor.doc);
        let at = if bare {
            DVec2::ZERO
        } else {
            let drawn = self.fit_bounds();
            DVec2::new(
                drawn.max.x - all.min.x + set.size.max_element() * 0.5,
                drawn.center().y - all.center().y,
            )
        };
        self.drawing.editor.doc.begin();
        let sheet = pending.sheet.then(|| self.push_sheet());
        let doc = &mut self.drawing.editor.doc;
        let (added, _) = place(doc, &set, &pending.options, sheet, at, bare);
        if let Some(file) = &pending.file {
            let options = &pending.options;
            pending
                .model
                .remember(doc, file, options, &set, (&added, at));
        }
        if !pending.said {
            self.model_unit = Some(pending.options.unit_mm);
        }
        if !self.drawing.editor.commit_import("Import 3D model views") {
            // (Taken back, with a notice of its own.)
            return;
        }
        if let Some(file) = &pending.file {
            self.model_paths.keep(file, pending.path.clone());
        }
        let far = std::mem::take(&mut self.drawing.editor.out.far_off);
        let views = match added.views.len() {
            1 => "1 view".to_owned(),
            n => format!("{n} views"),
        };
        let mut summary = format!("Drew {views} of {}", pending.stem());
        // What its cameras see, each a view of its own beside the drawing.
        if let Some(file) = &pending.file {
            let ed = &mut self.drawing.editor;
            let before = ed.history.undo_depth();
            let sighted = reading(|| Ok(ed.update_sights(&pending.model, file, &pending.extras)));
            // (With the views just drawn, one thing to take back.)
            if ed.history.undo_depth() > before {
                ed.history.squash_last(2, "Import 3D model views");
            }
            summary.push_str(&sights_said(&sighted.unwrap_or_default()));
        }
        if let Some(id) = sheet {
            let scale = drift_core::sheets::scale_label(added.scale, self.imperial());
            summary.push_str(&format!(" at {scale}"));
            self.show_sheet(Some(id));
            self.drawing.view.sheet_view = 0;
        } else {
            self.show_sheet(None);
        }
        // (After the sheet is shown: leaving a view that was entered puts back what the model
        // showed before.)
        self.drawing.view.fit_target = Some(self.fit_bounds());
        if !added.report.notes.is_empty() || !added.report.skipped.is_empty() || !far.is_empty() {
            let skipped = added.report.skipped.iter();
            self.drawing.import_report = Some(ImportSummary {
                title: name,
                summary: summary.clone(),
                skipped: skipped.map(|(kind, n)| format!("{n} × {kind}")).collect(),
                notes: added.report.notes.clone(),
                far,
            });
        }
        self.set_status(summary, false, now);
    }
}

/// What to add to a summary of what was drawn, for the views of cameras and over the plan.
pub(crate) fn sights_said(done: &drift_edit::model_sights::Sighted) -> String {
    let mut said = match done.new + done.again {
        0 => String::new(),
        1 => ", and what a camera sees or was added in the plan".to_owned(),
        n => format!(", and {n} views of cameras and of what was added in the plan"),
    };
    for note in &done.notes {
        said.push_str(&format!(". {note}"));
    }
    said
}

/// Under this width the options are in one column.
const TWO_COLUMNS: f32 = 620.0;
/// The width of the labels before the options' controls.
const LABEL: f32 = 72.0;

/// The model's size, as the drawing's units say it.
fn size_said(size: drift_core::DVec3, units: drift_core::Units) -> String {
    let [w, d, h] = size.to_array().map(|v| units.format_length(v));
    let unit = if units.length.is_metric() {
        format!(" {}", units.length.symbol())
    } else {
        String::new()
    };
    format!("{w} × {d} × {h}{unit} (wide × deep × high)")
}

/// A size that looks wrong for the file's unit, with what would put it right.
fn unit_guess(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units) {
    let Ok(set) = pending.views() else {
        return;
    };
    let size = set.size;
    let amber = theme::amber(ui.visuals().dark_mode);
    let imperial = !units.length.is_metric();
    let longest = size.max_element();
    let likelier = if pending.said {
        Vec::new()
    } else {
        likelier_units(longest, pending.options.unit_mm, imperial, pending.blender)
    };
    if !likelier.is_empty() {
        let names: Vec<&str> = likelier.iter().map(|(name, _)| *name).collect();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                amber,
                format!(
                    "That is {} across. Is the file in {}?",
                    rough_length(longest, imperial),
                    names.join(" or ")
                ),
            );
            for (name, mm) in &likelier {
                let size = rough_length(longest / pending.options.unit_mm * mm, imperial);
                let button = followed(ui.button(format!("Use {name} ({size})")));
                if button.clicked() {
                    pending.options.unit_mm = *mm;
                }
            }
        });
    }
}

/// What needs looking at before drawing, if anything does: what the views will lack.
fn notes(ui: &mut egui::Ui, pending: &mut PendingModel, off: &[String]) {
    let Ok(set) = pending.views() else {
        return;
    };
    let (notes, count) = (set.notes.clone(), set.curve_count());
    let amber = theme::amber(ui.visuals().dark_mode);
    for note in &notes {
        ui.colored_label(amber, note);
    }
    if count > MANY_CURVES {
        ui.colored_label(
            amber,
            "It has a great many edges: the drawing will be slow to work in",
        );
    }
    for name in off {
        ui.colored_label(amber, format!("The layer {name} is off or not printed"));
    }
}

/// The options, each group under the picture it is about where there is the width: the model's
/// own and the sheet's under the model, what is drawn under the sheet.
fn choices(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units, wide: bool) {
    ui.spacing_mut().item_spacing.y = 6.0;
    if !wide {
        model_choices(ui, pending, units);
        object_choices(ui, pending);
        view_choices(ui, pending, units);
        hatch_choices(ui, pending);
        sheet_choices(ui, pending);
        return;
    }
    // (As wide as the pictures above them.)
    let left = (ui.available_width() * 0.4).round();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let column = |ui: &mut egui::Ui, width: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(width, 0.0), layout, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui);
            });
        };
        column(ui, left - 12.0, &mut |ui| {
            // (The first in a column has a rule too, as the second column's does beside it.)
            ui.add_space(1.0);
            model_choices(ui, pending, units);
            object_choices(ui, pending);
            sheet_choices(ui, pending);
        });
        ui.add_space(20.0);
        let rest = ui.available_width();
        column(ui, rest, &mut |ui| {
            ui.add_space(1.0);
            view_choices(ui, pending, units);
            hatch_choices(ui, pending);
        });
    });
}

/// More objects or materials than this scroll in a list of their own.
const LISTED: usize = 6;

/// A list by rows, of which only those in sight are laid out: a file may have thousands.
fn listed(ui: &mut egui::Ui, id: &str, rows: usize, mut row: impl FnMut(&mut egui::Ui, usize)) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let tall = (theme::ROW_HEIGHT + 4.0) * (rows.min(LISTED) as f32 + 0.5);
    let area = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(tall)
        // (Half a row more shows there are others.)
        .min_scrolled_height(tall)
        .auto_shrink([false, true]);
    theme::scroll_rows(ui, area, theme::ROW_HEIGHT, rows, |ui, seen| {
        for i in seen {
            ui.horizontal(|ui| {
                ui.set_height(theme::ROW_HEIGHT);
                row(ui, i);
            });
        }
    });
}

/// A name from the file as a list has it: no longer than the list is wide.
fn name_said(name: &str, most: usize) -> String {
    match name {
        "" => "Unnamed".to_owned(),
        _ if name.chars().count() > most => {
            let start: String = name.chars().take(most - 1).collect();
            format!("{}…", start.trim_end())
        }
        _ => name.to_owned(),
    }
}

/// Which of the file's objects are drawn, where it has more than one.
fn object_choices(ui: &mut egui::Ui, pending: &mut PendingModel) {
    let parts = &pending.model.parts;
    if parts.len() < 2 {
        return;
    }
    theme::section(ui, "Objects");
    let left_out = &mut pending.options.left_out;
    listed(ui, "model_objects", parts.len(), |ui, i| {
        let name = &parts[i];
        let mut on = !left_out.contains(name);
        let tick = followed(theme::checkbox(ui, &mut on, name_said(name, 36)));
        if tick.changed() {
            if on {
                left_out.remove(name);
            } else {
                left_out.insert(name.clone());
            }
        }
        let why = "Left out, it isn't drawn, cut or hatched, and what it hid shows. The other \
                   objects stay where they are";
        tick.on_hover_text(match name_said(name, 36) == *name {
            true => why.to_owned(),
            false => format!("{}\n{why}", name_said(name, usize::MAX)),
        });
    });
    if parts.len() > LISTED {
        ui.horizontal(|ui| {
            if followed(theme::chip(ui, "Draw all")).clicked() {
                left_out.clear();
            }
            if followed(theme::chip(ui, "Draw none")).clicked() {
                left_out.extend(parts.iter().cloned());
            }
        });
    }
}

/// How sections hatch each of the file's materials, where it has any and there is a section.
fn hatch_choices(ui: &mut egui::Ui, pending: &mut PendingModel) {
    let materials = &pending.parts.materials;
    if materials.is_empty() || !pending.options.sides.iter().any(|s| s.is_section()) {
        return;
    }
    theme::section(ui, "Hatch by material");
    let (hatches, patterns) = (&mut pending.options.hatches, &pending.patterns);
    listed(ui, "model_materials", materials.len(), |ui, i| {
        let name = &materials[i];
        let size = egui::vec2(150.0, theme::ROW_HEIGHT);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_width(size.x);
            ui.add(egui::Label::new(name).truncate());
        });
        let was = hatches.get(name).cloned();
        let mut hatch = was.clone().unwrap_or_else(model::usual_hatch);
        let width = ui.available_width().min(220.0);
        ui.push_id(name, |ui| {
            let button =
                crate::app::pattern_browser::pattern_button(ui, &mut hatch, patterns, width);
            // (Which it is for would not be read out otherwise.)
            followed(button).widget_info(|| {
                let of = format!("Hatch of {name}");
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, of)
            });
        });
        if hatch == model::usual_hatch() {
            hatches.remove(name);
        } else if was.as_ref() != Some(&hatch) {
            hatches.insert(name.clone(), hatch);
        }
    });
}

/// A label and what it is for, the label in a column of its own.
fn labelled(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        let size = egui::vec2(LABEL, theme::ROW_HEIGHT);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_width(LABEL);
            let text = egui::RichText::new(label).color(ui.visuals().weak_text_color());
            ui.add(egui::Label::new(text).truncate());
        });
        add(ui);
    });
}

/// About the model itself: how large it is, in what unit, and which side is its front.
fn model_choices(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units) {
    theme::section(ui, "Model");
    if let Ok(set) = pending.views() {
        let size = size_said(set.size, units);
        ui.add(egui::Label::new(size).truncate());
    }
    let said = pending.said;
    labelled(ui, "File's unit", |ui| {
        if said {
            ui.label("Meters, as the file says");
            return;
        }
        let options = &mut pending.options;
        let named = |name: &str| format!("{}{}", name[..1].to_uppercase(), &name[1..]);
        let now = UNITS.iter().find(|(.., mm)| *mm == options.unit_mm);
        let menu = egui::ComboBox::from_id_salt("model_unit")
            .icon(theme::combo_icon)
            .selected_text(now.map_or_else(String::new, |(_, name, _)| named(name)))
            .show_ui(ui, |ui| {
                for (symbol, name, mm) in UNITS {
                    let label = format!("{} ({symbol})", named(name));
                    ui.selectable_value(&mut options.unit_mm, mm, label);
                }
            });
        followed(menu.response).on_hover_text("OBJ and STL files don't say what unit they are in");
    });
    unit_guess(ui, pending, units);
    labelled(ui, "Make front", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for side in [Side::Top, Side::Right, Side::Left, Side::Bottom, Side::Back] {
                let name = format!("Make {} the front", side_name(side));
                let button = followed(theme::chip(ui, side.label()));
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
                });
                if button.on_hover_text(&name).clicked() {
                    pending.turn_to(pending.options.turn.from_side(side));
                }
            }
        });
    });
}

/// About the sheet: whether there is one, and how the views are set out on it.
fn sheet_choices(ui: &mut egui::Ui, pending: &mut PendingModel) {
    theme::section(ui, "Sheet");
    let sheet = "Put the views on a new sheet";
    followed(theme::checkbox(ui, &mut pending.sheet, sheet));
    labelled(ui, "Into", |ui| {
        let into = [(true, "New drawing"), (false, "This drawing")];
        ui.allocate_ui(egui::vec2(220.0, theme::ROW_HEIGHT), |ui| {
            if let Some(new) = theme::segmented(ui, pending.new_drawing, &into) {
                pending.new_drawing = new;
                // (The page shown is that drawing's.)
                pending.page = None;
            }
        });
    });
    labelled(ui, "Layout", |ui| {
        let angles = [(Angle::Third, "Third angle"), (Angle::First, "First angle")];
        ui.allocate_ui(egui::vec2(220.0, theme::ROW_HEIGHT), |ui| {
            if let Some(angle) = theme::segmented(ui, pending.options.angle, &angles) {
                pending.options.angle = angle;
            }
        })
        .response
        .on_hover_text(
            "Third angle (ASME) puts the top view above the front one, first angle (ISO) \
             below. Kept for next time (also in Preferences → Experimental)",
        );
    });
}

/// What is drawn: the views, and the sections with where each cuts.
fn view_choices(ui: &mut egui::Ui, pending: &mut PendingModel, units: drift_core::Units) {
    theme::section(ui, "Views");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for side in Side::ALL.into_iter().filter(|s| !s.is_section()) {
            side_box(ui, &mut pending.options.sides, side, side.label());
        }
    });
    followed(theme::checkbox(
        ui,
        &mut pending.options.hidden,
        "Hidden lines",
    ))
    .on_hover_text("Dashed, in all but the sections and the isometric view");

    theme::section(ui, "Sections");
    let size = pending.views().as_ref().ok().map(|set| set.size);
    // (One column for the ticks, so the numbers line up.)
    let ticks = SECTIONS
        .iter()
        .map(|(_, label)| theme::button_width(ui, label) + 14.0)
        .fold(0.0, f32::max);
    for (side, label) in SECTIONS {
        ui.horizontal(|ui| {
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            let tick = ui
                .allocate_ui_with_layout(egui::vec2(ticks, theme::ROW_HEIGHT), layout, |ui| {
                    ui.set_min_width(ticks);
                    side_box(ui, &mut pending.options.sides, side, label)
                })
                .inner;
            if tick {
                pending.cut_on = Some(side);
            }
            if let Some(cut) = size.and_then(|size| Cut::new(side, size))
                && pending.options.sides.contains(&side)
            {
                cut_field(ui, pending, cut, units);
            }
        });
    }
}

/// Where a section cuts, as a length in the drawing's units: a level one by its height, the
/// others by how far in from the side they are seen from. The exact way to say what dragging
/// the cut in the pictures says roughly.
fn cut_field(ui: &mut egui::Ui, pending: &mut PendingModel, cut: Cut, units: drift_core::Units) {
    let side = cut.side;
    let mut at = cut.length(pending.through(side));
    let (name, hover) = match side {
        Side::SectionPlan => (
            "Height of the section from above",
            "How high it cuts, from the lowest point of the model",
        ),
        Side::SectionSide => (
            "Depth of the section from the right",
            "How far in it cuts, from the model's right side",
        ),
        _ => (
            "Depth of the section from the front",
            "How far in it cuts, from the model's front",
        ),
    };
    let value = egui::DragValue::new(&mut at)
        .range(0.0..=cut.depth)
        // (Also what ↑ and ↓ step by.)
        .speed(cut_step(cut.depth / 250.0, units))
        .custom_formatter(move |mm, _| units.format_length(mm))
        .custom_parser(move |text| {
            let none = |_: &str| None;
            drift_core::expr::evaluate_input(text, drift_core::Kind::Length, units.length, &none)
                .ok()
                .map(|r| r.value)
                .filter(|mm| mm.is_finite())
        });
    let field = followed(theme::drag_sized(ui, 80.0, value));
    // (Its value in millimetres would be read out otherwise, whatever the units.)
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, name);
        info.current_text_value = Some(units.format_length(at));
        info
    });
    // (Not for as long as it has the keyboard: the pointer may go on to another's handle.)
    if field.gained_focus() || field.hovered() || field.changed() {
        pending.cut_on = Some(side);
    }
    if field.has_focus() {
        pending.typing = Some(side);
    } else if pending.typing == Some(side) {
        pending.typing = None;
    }
    let levels = pending.levels(side);
    // Page Up and Page Down go to the next thing there is to cut at, that way.
    let pages = if field.has_focus() {
        ui.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            i.count_and_consume_key(none, egui::Key::PageUp) as i32
                - i.count_and_consume_key(none, egui::Key::PageDown) as i32
        })
    } else {
        0
    };
    let mut through = pending.through(side);
    for _ in 0..pages.abs() {
        if let Some(next) = cut.next_level(through, &levels, pages > 0) {
            through = levels[next].through;
        }
    }
    if through != pending.through(side) {
        pending.options.cuts.insert(side, through);
        pending.cut_on = Some(side);
        // (What was being typed is the old number.)
        ui.data_mut(|d| d.remove::<String>(field.id));
        ui.ctx().request_repaint();
    }
    let hover = format!(
        "{hover}. Page Up and Page Down go to the next face, corner or center of a hole. Or \
         drag the cut on the model or the sheet, where those catch it (not with Alt held)"
    );
    if field.on_hover_text(hover).changed() {
        // (A number that is a face's, a corner's or a centre's is on it exactly.)
        let typed = cut.through(at);
        let on = cut.caught(typed, &levels, cut.depth * 1e-9);
        pending
            .options
            .cuts
            .insert(side, on.map_or(typed, |level| levels[level].through));
    }
    ui.label(egui::RichText::new(cut_from(side)).weak());
}

/// Scrolled to when the keyboard gets to it.
fn followed(response: egui::Response) -> egui::Response {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

/// A tick for a view. Whether it was ticked on just now.
fn side_box(ui: &mut egui::Ui, sides: &mut BTreeSet<Side>, side: Side, label: &str) -> bool {
    let mut on = sides.contains(&side);
    if followed(theme::checkbox(ui, &mut on, label)).changed() {
        if on {
            sides.insert(side);
        } else {
            sides.remove(&side);
        }
        return on;
    }
    false
}

/// What a side of the model is called in a sentence.
fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "the top",
        Side::Bottom => "the bottom",
        Side::Left => "the left side",
        Side::Right => "the right side",
        Side::Back => "the back",
        _ => "this side",
    }
}

/// The sections that are on, as panes through the model.
fn planes(pending: &mut PendingModel) -> Vec<Plane> {
    let Ok(set) = pending.views() else {
        return Vec::new();
    };
    let framing = set.framing();
    let current = pending.current_cut();
    let sections: Vec<Side> = pending.sections().collect();
    let plane = |side: Side| {
        let cut = Cut::new(side, framing.size())?;
        let through = pending.through(side);
        Some(Plane {
            levels: pending.levels(side),
            // (Held on the sheet, or with the keyboard: what it is on shows here too.)
            marked: pending.typing == Some(side)
                || pending.held.is_some_and(|(held, _)| held == side),
            cut,
            through,
            // (A little past the model all round, so its rim shows clear of it.)
            pane: framing.pane(&cut, through, 1.14),
            // Each at a corner of its own, towards where the model is first looked at from.
            corner: match side {
                Side::SectionPlan => [1.0, -1.0],
                Side::SectionSide => [-1.0, 1.0],
                _ => [1.0, 1.0],
            },
            current: current == Some(side),
        })
    };
    sections.into_iter().filter_map(plane).collect()
}

/// The model in 3D and the views as they will be, side by side, and what turns it under them.
/// Whether there is anything to bring in.
fn previews(
    ui: &mut egui::Ui,
    pending: &mut PendingModel,
    height: f32,
    animate: bool,
    units: drift_core::Units,
) -> bool {
    let mut ready = false;
    let mut over = None;
    // The cut the pointer is over or has hold of, in either picture, and whether it can't be
    // moved as it is seen.
    let mut cut_over = None;
    let mut stuck = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let size = egui::vec2((ui.available_width() * 0.4).round(), height);
        // (Its size as it would be in the file's units; none if the views can't be drawn.)
        let unit = pending.options.unit_mm;
        let half = pending
            .views()
            .as_ref()
            .map_or(drift_core::DVec3::ZERO, |set| set.size * 0.5 / unit);
        let cuts = planes(pending);
        let subject = Subject {
            mesh: pending.parts.mesh.as_ref().unwrap_or(&pending.model.mesh),
            faces: &pending.faces,
            turn: pending.options.turn,
            half,
            lit: pending.over,
            animate,
            cuts: &cuts,
            units,
        };
        let pointed = pending.solid.show(ui, size, &subject);
        over = pointed.over;
        (cut_over, stuck) = (pointed.cut_over, pointed.cut_stuck);
        if let Some((side, through)) = pointed.cut_moved {
            pending.hold_cut(side, through);
            ui.ctx().request_repaint();
        }
        if pointed.cut_dropped {
            pending.drop_cut();
            ui.ctx().request_repaint();
        }
        let (on_sheet, cut_on_sheet);
        (ready, on_sheet, cut_on_sheet) = preview(ui, pending, height, units);
        cut_over = cut_over.or(cut_on_sheet);
        if pending.over != on_sheet {
            pending.over = on_sheet;
            ui.ctx().request_repaint();
        }
        if let Some(target) = pointed.over
            && pointed.clicked
        {
            pending.face(&target);
            ui.ctx().request_repaint();
        }
        over = over.or(on_sheet);
    });
    if let Some(side) = cut_over
        && pending.cut_on != Some(side)
    {
        pending.cut_on = Some(side);
        ui.ctx().request_repaint();
    }
    let size = pending.views().as_ref().ok().map(|set| set.size);
    let cut = |side: Side| size.and_then(|size| Cut::new(side, size));
    // The most particular thing first: a cut being dragged, one that could be, a face.
    let said = match (pending.held, cut_over, over.map(|target| target.side)) {
        (Some((side, through)), ..) => {
            let name = section_name(side).trim_start_matches("the ");
            let mut at = cut(side).map_or_else(String::new, |cut| cut_said(&cut, through, units));
            if let Some(level) = on_level(&pending.levels(side), through) {
                at.push_str(caught_said(level.kind));
            }
            format!("S{}: {at}", &name[1..])
        }
        (None, Some(_), _) if stuck => "Turn the model to move this cut".to_owned(),
        (None, Some(side), _) => format!("Drag to move {}", section_name(side)),
        (.., Some(Some(Side::Front))) => "This is the front".to_owned(),
        (.., Some(Some(side))) => format!("Click to make {} the front", side_name(side)),
        (.., Some(None)) => "Click to make this slanted face the front".to_owned(),
        (.., None) => "Click a face to make it the front".to_owned(),
    };
    ui.add_space(4.0);
    turning(ui, pending, &said, animate);
    ready
}

/// The cuts of the sections that are on, as lines across the views that see them edge-on: the
/// plain views, or for a cut none of those shows, the other sections.
fn sheet_cuts(pending: &mut PendingModel, shown: &Shown) -> Vec<SheetCut> {
    let sections: Vec<Side> = pending.sections().collect();
    let through: Vec<f64> = sections.iter().map(|s| pending.through(*s)).collect();
    let Ok(set) = pending.views() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (side, through) in sections.into_iter().zip(through) {
        let Some(cut) = Cut::new(side, set.size) else {
            continue;
        };
        for plain in [true, false] {
            let before = out.len();
            for view in set.views.iter().filter(|v| v.side.is_section() != plain) {
                let Some(line) = cut.line(through, view, 0.0) else {
                    continue;
                };
                let toward = line.toward * shown.px;
                let (a, b) = (shown.place(line.a), shown.place(line.b));
                // (Not to swamp a view that is shown small.)
                let size = (a.distance(b) / 70.0).clamp(0.3, 1.0);
                let over = (b - a).normalized() * LINE_OVER * size;
                out.push(SheetCut {
                    cut,
                    through,
                    view: view.side,
                    a: a - over,
                    b: b + over,
                    toward: egui::vec2(toward.x as f32, -toward.y as f32),
                    size,
                    marked: false,
                });
            }
            if out.len() > before {
                break;
            }
        }
    }
    out
}

/// A cut's line across a view: long dashes and short, as a cutting plane is drawn, with an
/// arrow at each end the way the section looks.
fn paint_cut(painter: &egui::Painter, line: &SheetCut, strong: bool, color: Color32) {
    let color = if strong {
        color
    } else {
        color.gamma_multiply(0.45)
    };
    let size = line.size;
    let stroke = egui::Stroke::new(if strong { 1.6 } else { 1.0 }, color);
    painter.extend(egui::Shape::dashed_line_with_offset(
        &[line.a, line.b],
        stroke,
        &[9.0 * size, 2.0],
        &[3.0 * size.max(0.6), 3.0 * size.max(0.6)],
        0.0,
    ));
    // (Too small for arrows to say anything.)
    if size < 0.5 {
        return;
    }
    // (The looker is on the side that is cut away, looking back at the rest.)
    let look = -line.toward.normalized();
    let along = (line.b - line.a).normalized();
    let long = if strong { 9.0 } else { 7.0 } * size;
    for end in [line.a, line.b] {
        let tip = end + look * long;
        painter.line_segment([end, tip], egui::Stroke::new(stroke.width + 0.6, color));
        let foot = tip - look * 4.5 * size;
        let head = vec![
            tip + look * 1.5,
            foot + along * 3.0 * size.max(0.75),
            foot - along * 3.0 * size.max(0.75),
        ];
        painter.add(egui::Shape::convex_polygon(head, color, egui::Stroke::NONE));
    }
}

/// The views as they will be: on their sheet, or as they lie in the drawing. A face clicked in
/// one becomes the front. Whether there is anything to bring in, and what the pointer is over.
/// A section's cut is dragged by its line across a view. Also the section whose cut the pointer
/// is over, or has hold of.
fn preview(
    ui: &mut egui::Ui,
    pending: &mut PendingModel,
    height: f32,
    units: drift_core::Units,
) -> (bool, Option<Target>, Option<Side>) {
    let size = egui::vec2(ui.available_width(), height);
    // (The keyboard has the buttons and the numbers for it: a stop here would do nothing. And
    // only clicked: a finger dragged over it scrolls the dialog, but on a cut's line, which
    // is something of its own on top of it.)
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::CLICK);
    let dark = ui.visuals().dark_mode;
    let ink = ui.visuals().text_color();
    let faint = ui.visuals().weak_text_color();
    let painter = ui.painter_at(rect);
    let back = if dark {
        ui.visuals().extreme_bg_color
    } else {
        ui.visuals().faint_bg_color
    };
    painter.rect_filled(rect, 4.0, back);
    let say = |text: &str, color| {
        let font = egui::FontId::proportional(13.0);
        let middle = egui::Align2::CENTER_CENTER;
        painter.text(rect.center(), middle, text, font, color);
    };
    let bare = pending.is_bare();
    let (ready, clickable) = match pending.views() {
        Ok(set) if set.views.is_empty() => {
            say("Tick a view to draw", faint);
            (false, false)
        }
        Ok(_) if bare => {
            say("Tick an object to draw", faint);
            (false, false)
        }
        Ok(set) => (true, set.views.iter().any(|v| !v.side.is_section())),
        Err(e) => {
            say(e, ui.visuals().error_fg_color);
            (false, false)
        }
    };
    let mut over = None;
    let mut cut_over = None;
    if ready {
        let middle = pending
            .views()
            .as_ref()
            .map_or(DVec2::ZERO, |set| set.bounds().center());
        let shown = if let Some((.., Some(page))) = &pending.page {
            page.paint(ui, &painter, rect, middle)
        } else if let Ok(set) = pending.views() {
            sketch(&painter, rect, set, ink, faint)
        } else {
            return (false, None, None);
        };
        #[cfg(test)]
        {
            pending.shown = Some(shown);
        }
        // (On the paper it is on white, whatever the theme.)
        let paper = matches!(&pending.page, Some((.., Some(page))) if page.paper);
        let accent = theme::accent(dark && !paper);
        // A drag that begins on a cut's line moves the cut.
        let marks = match &pending.page {
            Some((.., Some(page))) => page.marks.clone(),
            _ => Vec::new(),
        };
        let cuts = |pending: &mut PendingModel| {
            let mut lines = sheet_cuts(pending, &shown);
            for line in &mut lines {
                line.marked = marks.contains(&(line.cut.side, line.view));
            }
            lines
        };
        let mut lines = cuts(pending);
        // Each line is something to drag, as far round it as it can be reached from: the
        // current cut's last, so that where two cross it is the one had.
        let touch = ui.input(|i| i.has_touch_screen());
        let reach = if touch { LINE_REACH_TOUCH } else { LINE_REACH };
        let current = pending.current_cut();
        let mut order: Vec<usize> = (0..lines.len()).collect();
        order.sort_by_key(|i| current == Some(lines[*i].cut.side));
        let mut pointed = None;
        let mut held = None;
        for i in order {
            let line = lines[i];
            let key = (line.cut.side.label(), line.view.label());
            let around = egui::Rect::from_two_pos(line.a, line.b).expand(reach);
            let on = ui.interact(
                around.intersect(rect),
                response.id.with(key),
                egui::Sense::drag(),
            );
            if on.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin());
                pending.grab = origin
                    .or(on.interact_pointer_pos())
                    .map(|origin| Grab { line, origin });
            }
            let grabbed = pending
                .grab
                .is_some_and(|g| (g.line.cut.side, g.line.view) == (line.cut.side, line.view));
            if grabbed && on.dragged() {
                held = on.interact_pointer_pos();
            }
            if on.hovered() || on.contains_pointer() && pointed_at(&on).is_some() {
                pointed = Some((i, pointed_at(&on)));
            }
        }
        if let Some(Grab { line, origin }) = pending.grab {
            let on = pending.options.sides.contains(&line.cut.side);
            if let Some(p) = held.filter(|_| on) {
                let way = |v: egui::Vec2| DVec2::new(f64::from(v.x), f64::from(v.y));
                let per_point = 1.0 / f64::from(line.toward.length());
                let step = cut_step(per_point, units);
                let (toward, by) = (way(line.toward), way(p - origin));
                let cut = line.cut;
                if let Some(raw) = cut.moved(line.through, toward, by) {
                    // Caught by a face, a corner or a centre near where it has got to along
                    // its way. (Alt places it freely, as on the canvas.)
                    let free = ui.input(|i| i.modifiers.alt);
                    let reach = f64::from(SNAP_REACH) * per_point;
                    let levels = pending.levels(cut.side);
                    let through = settled(&cut, raw, &levels, (reach, step), free);
                    pending.hold_cut(cut.side, through);
                    // (Drawn where it has got to in this same frame.)
                    lines = cuts(pending);
                }
            } else {
                pending.drop_cut();
            }
            ui.ctx().request_repaint();
        }
        let hot = match pending.grab {
            Some(grab) => {
                let held =
                    |c: &&SheetCut| (c.cut.side, c.view) == (grab.line.cut.side, grab.line.view);
                lines.iter().find(held).copied()
            }
            None => pointed.and_then(|(i, _)| lines.get(i).copied()),
        };
        let pointer = held.or(pointed.and_then(|(_, p)| p));
        cut_over = hot.map(|c| c.cut.side);
        let current = cut_over.or(pending.current_cut());
        for line in &lines {
            // (Not over the section's own mark, which says the same: but for the one held,
            // and one whose mark is yet to catch up with it.)
            let held = hot.is_some_and(|h| (h.cut.side, h.view) == (line.cut.side, line.view));
            let behind = pending.options.cut(line.cut.side) != line.through;
            if !line.marked || held || behind {
                paint_cut(&painter, line, current == Some(line.cut.side), accent);
            }
        }
        // What a cut that is held, or has the keyboard, is on: its corners or centres marked
        // in the views its line is across, as a snap is on the canvas.
        for line in &lines {
            let side = line.cut.side;
            if cut_over != Some(side) && pending.typing != Some(side) {
                continue;
            }
            let levels = pending.levels(side);
            let Some(level) = on_level(&levels, line.through) else {
                continue;
            };
            let Ok(set) = pending.views() else {
                continue;
            };
            let Some(view) = set.views.iter().find(|v| v.side == line.view) else {
                continue;
            };
            let (framing, camera) = (set.framing(), view.side.camera());
            let color = crate::overlay::OverlayColors::new(dark && !paper).snap;
            for p in &level.points {
                let at = view.bounds.center() + camera.flat(framing.placed(*p));
                caught_mark(&painter, shown.place(at), level.kind, color);
            }
        }
        if let Some(line) = hot {
            ui.ctx().set_cursor_icon(resize_cursor(line.toward));
            let mut said = cut_said(&line.cut, line.through, units);
            let short = cut_length(&said, line.cut.side).to_owned();
            if let Some(level) = on_level(&pending.levels(line.cut.side), line.through) {
                said.push_str(caught_said(level.kind));
            }
            tag(
                &painter,
                rect,
                pointer.unwrap_or(line.b),
                (&said, &short),
                ui.visuals(),
            );
        }
        #[cfg(test)]
        {
            pending.lines.clone_from(&lines);
        }
        let clickable = clickable && hot.is_none();
        if let Some(p) = pointed_at(&response).filter(|_| clickable) {
            let step = 1.0 / (shown.px * f64::from(ui.ctx().pixels_per_point()));
            over = pending.pointed(shown.found(p), step);
        }
        if let Some((target, boxes)) = &over
            && target.side != Some(Side::Front)
        {
            painter.add(highlight(boxes, &shown, accent.gamma_multiply(0.35)));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                pending.face(target);
                ui.ctx().request_repaint();
            }
        }
    }
    // A new drawing comes up out of the paper as the model swings round to it.
    let shows = pending.solid.unveiled(ui.input(|i| i.time)) as f32;
    if shows < 1.0 {
        let paper = matches!(&pending.page, Some((.., Some(page))) if page.paper);
        let color = if paper { Color32::WHITE } else { back };
        let page = if paper {
            page_rect(pending, rect)
        } else {
            rect
        };
        painter.rect_filled(page, 0.0, color.gamma_multiply(1.0 - shows));
    }
    (ready, over.map(|(target, _)| target), cut_over)
}

/// Under the preview: what a click there does, and the buttons that turn the front upright and
/// take turns back.
fn turning(ui: &mut egui::Ui, pending: &mut PendingModel, said: &str, animate: bool) {
    let usual = Turn::usual(&pending.name);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 26.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // (From the right, so the last of them comes first.)
            let turn = pending.options.turn;
            let reset = ui.add_enabled(
                turn != usual || pending.solid.is_moved(),
                egui::Button::new("Reset"),
            );
            if followed(reset)
                .on_hover_text("Turn it back to how the file has it")
                .clicked()
            {
                pending.turn_to(usual);
                pending.solid.go_home(ui.input(|i| i.time), animate);
                ui.ctx().request_repaint();
            }
            let keys = if cfg!(target_os = "macos") {
                "⌘Z"
            } else {
                "Ctrl+Z"
            };
            let undo = ui.add_enabled(!pending.turns.is_empty(), egui::Button::new("Undo"));
            undo.widget_info(|| {
                let on = !pending.turns.is_empty();
                egui::WidgetInfo::labeled(egui::WidgetType::Button, on, "Undo turn or cut")
            });
            if followed(undo)
                .on_hover_text(format!("Take back the last turn or moved cut ({keys})"))
                .clicked()
            {
                pending.undo_turn();
            }
            for (label, glyph, clockwise) in [
                ("Turn clockwise", Glyph::TurnCw, true),
                ("Turn counterclockwise", Glyph::TurnCcw, false),
            ] {
                let button = icons::button(ui, 26.0, false, label, |p, r, c| {
                    icons::glyph(p, r, glyph, c);
                });
                if followed(button)
                    .on_hover_text(format!("{label}, a quarter, seen from the front"))
                    .clicked()
                {
                    pending.turn_to(turn.rolled(clockwise));
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(said).weak()).truncate());
            });
        },
    );
}

/// The place a face shows, tinted.
fn highlight(boxes: &[drift_core::Bounds], shown: &Shown, color: Color32) -> egui::Shape {
    let mut mesh = egui::Mesh::default();
    for b in boxes {
        let rect = egui::Rect::from_two_pos(shown.place(b.min), shown.place(b.max));
        mesh.add_colored_rect(rect, color);
    }
    egui::Shape::mesh(mesh)
}

/// Where the sheet's paper is in the preview.
fn page_rect(pending: &PendingModel, rect: egui::Rect) -> egui::Rect {
    match &pending.page {
        Some((.., Some(page))) => {
            let (px, size) = (page.px(rect), page.drawing.size);
            let size = egui::vec2(size.x as f32, size.y as f32) * px;
            egui::Rect::from_center_size(rect.center(), size)
        }
        _ => rect,
    }
}

impl Page {
    /// Pixels to a millimetre of it, shown in `rect`.
    fn px(&self, rect: egui::Rect) -> f32 {
        let (size, room) = (self.drawing.size, rect.shrink(10.0));
        (room.width() / size.x as f32).min(room.height() / size.y as f32)
    }

    /// Paint it, and say where that puts the views, whose middle is `middle`.
    fn paint(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: egui::Rect,
        middle: DVec2,
    ) -> Shown {
        let size = self.drawing.size;
        let px = self.px(rect);
        let at = |p: DVec2| {
            let d = p - size * 0.5;
            rect.center() + egui::vec2(d.x as f32, -d.y as f32) * px
        };
        if self.paper {
            let paper = egui::Rect::from_two_pos(at(DVec2::ZERO), at(size));
            let edge = ui.visuals().widgets.noninteractive.bg_stroke;
            painter.rect(paper, 0.0, Color32::WHITE, edge, egui::StrokeKind::Outside);
        }
        if self.paper {
            crate::output::paint_drawing(painter, &self.drawing, at, px);
        } else {
            // On the canvas: no white behind the views, and lines that show on it.
            let mut drawing = self.drawing.clone();
            drawing
                .items
                .retain(|i| !matches!(i.prim, drift_draft::page::Prim::Fill { mask: true, .. }));
            if ui.visuals().dark_mode {
                let [r, g, b, _] = ui.visuals().text_color().to_array();
                for i in &mut drawing.items {
                    if drift_core::sheets::luminance(i.pen.color) < 60 {
                        i.pen.color = drift_core::Rgb([r, g, b]);
                    }
                }
            }
            crate::output::paint_drawing(painter, &drawing, at, px);
        }
        for (p, name) in &self.names {
            let font = egui::FontId::proportional(11.0);
            let below = at(*p) + egui::vec2(0.0, 4.0);
            let color = ui.visuals().weak_text_color();
            painter.text(below, egui::Align2::CENTER_TOP, name, font, color);
        }
        Shown {
            middle,
            at: at(self.middle),
            px: f64::from(px) / self.scale,
        }
    }
}

/// The views' lines alone, for a model with too many to make its page at each change.
fn sketch(
    painter: &egui::Painter,
    rect: egui::Rect,
    set: &ViewSet,
    ink: Color32,
    faint: Color32,
) -> Shown {
    let all = set.bounds();
    let room = rect.shrink(14.0);
    let k = (f64::from(room.width()) / all.size().x.max(1e-9))
        .min(f64::from(room.height()) / all.size().y.max(1e-9));
    let shown = Shown {
        middle: all.center(),
        at: rect.center(),
        px: k,
    };
    let at = |p: DVec2| shown.place(p);
    for (shape, kind) in set.views.iter().flat_map(|v| &v.shapes) {
        let points: Vec<egui::Pos2> = match *shape {
            Shape::Line { a, b } => vec![at(a), at(b)],
            Shape::Circle { center, radius } => {
                let u = DVec2::new(radius, 0.0);
                round(center, u, radius, 0.0, std::f64::consts::TAU)
                    .map(at)
                    .collect()
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => round(center, DVec2::new(radius, 0.0), radius, start, sweep)
                .map(at)
                .collect(),
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => round(center, major, minor, start, sweep).map(at).collect(),
            Shape::Point(_) | Shape::Bezier { .. } => continue,
        };
        match kind {
            Ink::Hidden => {
                let stroke = egui::Stroke::new(0.8, faint);
                painter.extend(egui::Shape::dashed_line(&points, stroke, 3.0, 2.0));
            }
            Ink::Visible => {
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, ink)));
            }
            Ink::Cut => {
                painter.add(egui::Shape::line(points, egui::Stroke::new(2.0, ink)));
            }
        }
    }
    shown
}

/// Points along an ellipse.
fn round(
    center: DVec2,
    major: DVec2,
    minor: f64,
    start: f64,
    sweep: f64,
) -> impl Iterator<Item = DVec2> {
    let across = major.normalize_or_zero().perp() * minor;
    let steps = (sweep / 0.1).ceil().max(2.0) as u32;
    (0..=steps).map(move |i| {
        let t = start + sweep * f64::from(i) / f64::from(steps);
        center + major * t.cos() + across * t.sin()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlikely_size_asks_after_the_likelier_units() {
        let to = |longest: f64, unit: f64, imperial: bool| -> Vec<&str> {
            likelier_units(longest, unit, imperial, false)
                .iter()
                .map(|(name, _)| *name)
                .collect()
        };
        // A 120 mm part from Blender, in meters; it might be 3 mm in inches.
        assert_eq!(to(0.12, 1.0, false), ["meters", "inches"]);
        assert_eq!(to(0.05, 1.0, false), ["meters"]);
        // Parts of 2 and 5 inches read as millimeters.
        assert_eq!(to(2.0, 1.0, false), ["meters", "inches"]);
        assert_eq!(to(2.0, 1.0, true), ["inches", "meters"]);
        assert_eq!(to(5.0, 1.0, true), ["inches", "meters"]);
        assert!(to(5.0, 1.0, false).is_empty(), "a size a part has");
        // A 120 mm part read as meters.
        assert_eq!(to(120_000.0, 1000.0, false), ["millimeters"]);
        for (longest, unit) in [
            (120.0, 1.0),
            (3.0, 1.0),
            (60_000.0, 1000.0),
            (5e6, 1.0),
            (1.0, 25.4),
            // Unlikely whichever it is in.
            (1e-9, 1.0),
            (0.0, 1.0),
        ] {
            assert!(to(longest, unit, false).is_empty(), "{longest} {unit}");
        }
    }

    #[test]
    fn a_model_from_blender_starts_in_meters_unless_it_is_too_big() {
        // (The longest side in the file's units, from Blender or not, the unit last used.)
        for (longest, blender, last, unit) in [
            // A house, and a chair.
            (8.6, true, None, METRE),
            (0.5, true, None, METRE),
            // A part drawn with millimeter numbers.
            (120.0, true, None, 1.0),
            // A file that doesn't say where it is from.
            (8.6, false, None, 1.0),
            // The unit last used, where the size it gives is a likely one.
            (8.6, false, Some(METRE), METRE),
            (8.6, true, Some(1.0), METRE),
            (120.0, true, Some(1.0), 1.0),
            (120.0, true, Some(METRE), 1.0),
            (30.0, true, Some(INCH), INCH),
        ] {
            assert_eq!(
                starting_unit(longest, blender, last),
                unit,
                "{longest} {blender} {last:?}"
            );
        }
        assert!(from_blender("house.OBJ", b"# Blender 5.3.1\n"));
        assert!(!from_blender("house.obj", b"v 0 0 0\n"));
        assert!(!from_blender("house.stl", b"# Blender"));
        // A small part drawn with millimeter numbers reads as large in meters: asked.
        let asked = likelier_units(20_000.0, METRE, false, true);
        assert_eq!(asked.first().map(|u| u.0), Some("millimeters"));
        assert!(likelier_units(8_600.0, METRE, false, true).is_empty());
        assert!(likelier_units(20_000.0, METRE, false, false).is_empty());
    }

    #[test]
    fn rough_lengths_read_as_people_say_them() {
        for (mm, text, inches) in [
            (0.12, "0.12 mm", "0.00472 in"),
            (2.0, "2 mm", "0.0787 in"),
            (50.8, "50.8 mm", "2 in"),
            (120_000.0, "120 m", "394 ft"),
            (4_500_000.0, "4.5 km", "14764 ft"),
        ] {
            assert_eq!(rough_length(mm, false), text);
            assert_eq!(rough_length(mm, true), inches);
        }
    }
}
