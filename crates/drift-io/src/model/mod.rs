//! Drawing views from a 3D model (drift-releases#35, a prototype): a mesh file read, seen from
//! the sides asked for, and laid out as a drawing, with hidden lines and hatched sections.
//!
//! Drift doesn't model in 3D and doesn't keep the model: what comes in is ordinary curves, on
//! layers of their own, with a view of each to put on a sheet, and a note of where they came
//! from ([`drift_core::ModelSource`]), to draw them again when the file has changed.

mod arcs;
mod beside;
pub mod cad;
mod crop;
mod cut;
mod edges;
mod faces;
mod holes;
mod lines;
mod marks;
mod matching;
mod mesh;
#[cfg(test)]
mod outline_tests;
mod parts;
mod project;
mod snap;
mod solid;
mod solids;
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    reason = "test-only fixtures (also built for drift-edit's tests): a bad one should fail loudly"
)]
pub mod test_models;
#[cfg(test)]
mod tests;
mod turn;
mod update;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use drift_core::{
    Bounds, CurveOrigin, DVec2, DVec3, Document, EntityId, FillId, FillKind, Hatch, Layer, LayerId,
    LineType, LineWeight, Shape, View, ViewId,
};

pub use beside::{Beside, Extras, FileCamera, cameras_beside, path_beside};
pub use cut::{Cut, CutLine, Framing, Pane};
pub use faces::{Faces, Seen, Target};
pub use lines::Ink;
pub use marks::{AtMark, Wanted};
pub use matching::{same_curve, turned};
pub use mesh::{MAX_TRIANGLES, Mesh};
pub use parts::{Model, Of};
pub use project::{Camera, Drawn};
pub use snap::{Caught, Features, Level};
pub use solid::{Lens, Shot, Solid, Veil};
pub use turn::Turn;
pub use update::{Framed, ModelFile, Redrawn, RedrawnView, Sight, ViewNow};

use crate::dxf::{DxfEntity, DxfHatch, DxfImport, DxfLayer, ImportReport};
use project::Stretch;
use solids::Solids;

/// The model file types that can be read.
pub const EXTENSIONS: [&str; 2] = ["obj", "stl"];

/// Whether a file name is a model's.
pub fn is_model(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// How the views are set round the front one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Angle {
    /// ISO: the view from the left goes on the right, and the one from above goes below.
    First,
    /// ASME: each view goes on the side it is seen from.
    #[default]
    Third,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Front,
    Top,
    Right,
    Left,
    Bottom,
    Back,
    Isometric,
    /// Cut from top to bottom, across the front, and seen from the right.
    SectionSide,
    /// Cut from top to bottom, along the front, and seen from the front.
    SectionFront,
    /// Cut level, and seen from above.
    SectionPlan,
}

impl Side {
    pub const ALL: [Side; 10] = [
        Side::Front,
        Side::Top,
        Side::Right,
        Side::Left,
        Side::Bottom,
        Side::Back,
        Side::Isometric,
        Side::SectionFront,
        Side::SectionSide,
        Side::SectionPlan,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Side::Front => "Front",
            Side::Top => "Top",
            Side::Right => "Right",
            Side::Left => "Left",
            Side::Bottom => "Bottom",
            Side::Back => "Back",
            Side::Isometric => "Isometric",
            Side::SectionFront => "Section, from the front",
            Side::SectionSide => "Section, from the right",
            Side::SectionPlan => "Section, from above",
        }
    }

    /// How a drawing's record of a model spells it ([`drift_core::ModelView::side`]).
    pub fn key(self) -> &'static str {
        match self {
            Side::Front => "front",
            Side::Top => "top",
            Side::Right => "right",
            Side::Left => "left",
            Side::Bottom => "bottom",
            Side::Back => "back",
            Side::Isometric => "isometric",
            Side::SectionFront => "section_front",
            Side::SectionSide => "section_side",
            Side::SectionPlan => "section_plan",
        }
    }

    /// The one spelled so.
    pub fn named(key: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn is_section(self) -> bool {
        matches!(
            self,
            Side::SectionFront | Side::SectionSide | Side::SectionPlan
        )
    }

    /// Where it is seen from, in a model with Z up and its front towards −Y.
    pub fn camera(self) -> Camera {
        let (toward, up) = match self {
            Side::Front | Side::SectionFront => (DVec3::NEG_Y, DVec3::Z),
            Side::Back => (DVec3::Y, DVec3::Z),
            Side::Right | Side::SectionSide => (DVec3::X, DVec3::Z),
            Side::Left => (DVec3::NEG_X, DVec3::Z),
            Side::Top | Side::SectionPlan => (DVec3::Z, DVec3::Y),
            Side::Bottom => (DVec3::NEG_Z, DVec3::NEG_Y),
            Side::Isometric => {
                let toward = DVec3::new(1.0, -1.0, 1.0).normalize();
                (toward, toward.cross(DVec3::new(1.0, 1.0, 0.0).normalize()))
            }
        };
        Camera {
            right: up.cross(toward),
            up,
            toward,
        }
    }

    /// Its column and row, the front view at the middle, or `None` for one that goes after
    /// the others.
    pub fn cell(self, angle: Angle) -> Option<(i32, i32)> {
        let side = if angle == Angle::Third { 1 } else { -1 };
        match self {
            Side::Front => Some((0, 0)),
            Side::Top => Some((0, side)),
            Side::Bottom => Some((0, -side)),
            Side::Right => Some((side, 0)),
            Side::Left => Some((-side, 0)),
            Side::Back => Some((2, 0)),
            Side::Isometric => Some((1, side)),
            Side::SectionFront | Side::SectionSide | Side::SectionPlan => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Millimetres to one unit of the file.
    pub unit_mm: f64,
    /// Which way round the model is.
    pub turn: Turn,
    pub angle: Angle,
    pub sides: BTreeSet<Side>,
    /// Draw what is behind the model as hidden lines (never in sections or the isometric view,
    /// as is usual).
    pub hidden: bool,
    /// Where each section cuts: 0 to 1 through the model, away from the looker. One that isn't
    /// here cuts through the middle.
    pub cuts: BTreeMap<Side, f64>,
    /// The parts that aren't drawn, by name ([`Model::parts`]). They hide nothing and aren't
    /// cut, but the model is no smaller for it: the views and the cuts stay where they are.
    pub left_out: BTreeSet<String>,
    /// How sections hatch what is made of each material, by its name ([`Model::materials`]).
    /// One that isn't here has the usual hatch.
    pub hatches: BTreeMap<String, Hatch>,
}

/// The hatch of what no other was chosen for.
pub fn usual_hatch() -> Hatch {
    Hatch::new("ANSI31")
}

impl Options {
    pub fn new(name: &str) -> Self {
        Self {
            unit_mm: 1.0,
            turn: Turn::usual(name),
            angle: Angle::default(),
            sides: BTreeSet::from([Side::Front, Side::Top, Side::Right, Side::Isometric]),
            hidden: true,
            cuts: BTreeMap::new(),
            left_out: BTreeSet::new(),
            hatches: BTreeMap::new(),
        }
    }

    /// Where the section `side` cuts: 0 to 1 through the model, away from the looker.
    pub fn cut(&self, side: Side) -> f64 {
        self.cuts
            .get(&side)
            .map_or(0.5, |through| through.clamp(0.0, 1.0))
    }
}

/// A view, laid out: where its middle is in the drawing, and what it draws there.
#[derive(Clone, Debug)]
pub struct Placed {
    pub side: Side,
    pub shapes: Vec<(Shape, Ink)>,
    /// What each of the shapes is of the model.
    pub origins: Vec<CurveOrigin>,
    pub cut: Vec<Vec<Vec<Shape>>>,
    /// How each piece of the cut is hatched.
    pub hatches: Vec<Hatch>,
    pub bounds: Bounds,
}

impl PartialEq for Placed {
    /// Whether they draw the same, whatever of the model that is.
    fn eq(&self, o: &Self) -> bool {
        self.side == o.side
            && self.shapes == o.shapes
            && self.cut == o.cut
            && self.hatches == o.hatches
            && self.bounds == o.bounds
    }
}

/// The views asked for, laid out in millimetres with the front view's middle at the origin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSet {
    pub views: Vec<Placed>,
    pub size: DVec3,
    pub notes: Vec<String>,
    frame: Frame,
}

impl ViewSet {
    pub fn bounds(&self) -> Bounds {
        let mut all = Bounds::EMPTY;
        for v in &self.views {
            all.include(v.bounds.min);
            all.include(v.bounds.max);
        }
        all
    }

    pub fn curve_count(&self) -> usize {
        self.views.iter().map(|v| v.shapes.len()).sum()
    }
}

/// From the file's coordinates to the views': the middle of the model's box at the
/// origin, turned and at its size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    turn: Turn,
    unit_mm: f64,
    /// The middle in the file, and how far that is from the middle once turned.
    middle: DVec3,
    off: DVec3,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            turn: Turn::NONE,
            unit_mm: 1.0,
            middle: DVec3::ZERO,
            off: DVec3::ZERO,
        }
    }
}

impl Frame {
    fn new(mesh: &Mesh, options: &Options) -> Self {
        let (lo, hi) = mesh.bounds();
        let mut frame = Frame {
            turn: options.turn,
            unit_mm: options.unit_mm,
            middle: (lo + hi) * 0.5,
            off: DVec3::ZERO,
        };
        // (A box turned by quarters keeps its middle.)
        if !frame.turn.is_square() {
            let (lo, hi) = mesh.clone().mapped(|v| frame.place(v)).bounds();
            frame.off = (lo + hi) * 0.5;
        }
        frame
    }

    fn place(&self, v: DVec3) -> DVec3 {
        self.turn.apply((v - self.middle) * self.unit_mm) - self.off
    }
}

/// Draw the views `options` asks for, of a mesh that is all one part.
pub fn views(mesh: &Mesh, options: &Options) -> Result<ViewSet, String> {
    let mut posed = Posed::new(mesh, mesh, options)?;
    if options.sides.iter().any(|s| s.is_section()) {
        posed.solids = Solids::new(mesh, &[]).into();
    }
    Ok(posed.views(&[], options))
}

impl Model {
    /// Draw the views `options` asks for.
    pub fn views(&self, options: &Options) -> Result<ViewSet, String> {
        let shown = self.without(&options.left_out);
        Ok(self.posed(&shown, options)?.views(&self.materials, options))
    }

    /// Ready to draw `shown`, which is it without the parts `options` leaves out.
    fn posed(&self, shown: &Model, options: &Options) -> Result<Posed, String> {
        let mut posed = Posed::new(&self.mesh, &shown.mesh, options)?;
        posed.parts = shown.part_of();
        if options.sides.iter().any(|s| s.is_section()) {
            posed.solids = self.solids(shown, &options.left_out);
        }
        Ok(posed)
    }
}

/// A model turned and at its size, ready to draw views of.
struct Posed {
    /// What is drawn.
    mesh: Mesh,
    /// How it is cut, and which part each triangle is of.
    solids: Arc<Solids>,
    parts: Vec<u32>,
    /// The size of the whole model, whatever is left out, and where it is from.
    size: DVec3,
    across: f64,
    frame: Frame,
    /// What its views are cut off at, in the view's own millimeters: a camera's frame.
    crop: Option<Bounds>,
}

impl Posed {
    /// Cut the views off at the frame of a camera of the file.
    fn framed(&mut self, frame: Option<&Framed>) {
        self.crop = frame.map(|f| {
            let middle = Side::Front.camera().flat(self.frame.place(f.at));
            let half = DVec2::new(f.width, f.height) * (0.5 * self.frame.unit_mm);
            Bounds {
                min: middle - half,
                max: middle + half,
            }
        });
    }

    /// Of `shown`, which is all of the model `whole` or some of its parts: its size and its place
    /// are the whole's.
    fn new(whole: &Mesh, shown: &Mesh, options: &Options) -> Result<Self, String> {
        if !(options.unit_mm.is_finite() && options.unit_mm > 0.0) {
            return Err("the file's unit has no size".into());
        }
        let frame = Frame::new(whole, options);
        let placed = |mesh: &Mesh| mesh.clone().mapped(|v| frame.place(v));
        let mesh = placed(shown);
        let (lo, hi) = if whole.triangles.len() == shown.triangles.len() {
            mesh.bounds()
        } else {
            placed(whole).bounds()
        };
        let across = lo.distance(hi);
        if across > drift_core::FAR_MM {
            return Err("it is too large to draw in this unit".into());
        }
        Ok(Self {
            mesh,
            solids: Arc::default(),
            parts: Vec::new(),
            size: hi - lo,
            across,
            frame,
            crop: None,
        })
    }

    /// A view of it, its middle at the origin, and half its box there. A section is cut at
    /// `cut`, towards the looker from the middle.
    fn view(&self, side: Side, cut: Option<f64>, hidden: bool) -> (DVec2, Drawn) {
        let camera = side.camera();
        let hidden = hidden && !side.is_section() && side != Side::Isometric;
        let cut: Vec<Stretch> = cut.map(Stretch::whole).into_iter().collect();
        let drawn = self.drawn(&camera, &cut, hidden);
        let drawn = match self.crop {
            Some(frame) => crop::cropped(drawn, frame),
            None => drawn,
        };
        // Its box on the view, whatever is drawn: views of one model line up by it.
        let half = if side == Side::Isometric {
            let corner = |s: DVec3| camera.flat(self.size * 0.5 * s).abs();
            corner(DVec3::ONE)
                .max(corner(DVec3::new(-1.0, 1.0, 1.0)))
                .max(corner(DVec3::new(1.0, -1.0, 1.0)))
                .max(corner(DVec3::new(1.0, 1.0, -1.0)))
        } else {
            camera.flat(self.size * 0.5).abs()
        };
        (half, drawn)
    }

    fn drawn(&self, camera: &Camera, cut: &[Stretch], hidden: bool) -> Drawn {
        let (mesh, solids) = (&self.mesh, &self.solids);
        project::draw_solids(mesh, solids, &self.parts, self.across, camera, cut, hidden)
    }

    fn views(&self, materials: &[String], options: &Options) -> ViewSet {
        let mut set = ViewSet {
            size: self.size,
            frame: self.frame,
            ..Default::default()
        };
        let mut drawn = Vec::new();
        let mut cut_of = Vec::new();
        for &side in &options.sides {
            let depth = self.size.dot(side.camera().toward.abs());
            let cut = side.is_section().then(|| depth * (0.5 - options.cut(side)));
            let (half, mut d) = self.view(side, cut, options.hidden);
            set.notes.extend(gaps(side, &d));
            cut_of.push(std::mem::take(&mut d.cut_of));
            drawn.push((side, half, d));
        }
        lay_out(&mut set, drawn, options.angle, self.size.max_element());
        for (v, cut_of) in set.views.iter_mut().zip(cut_of) {
            v.hatches = hatched(&cut_of, materials, &options.hatches);
        }
        set
    }
}

/// What is said of a section that isn't hatched whole.
fn gaps(side: Side, drawn: &Drawn) -> Option<String> {
    drawn.open_cut.then(|| {
        format!(
            "{}: the model has gaps where it is cut, so its hatch may be missing",
            side.label()
        )
    })
}

/// The hatch of each piece of a cut, by what it is made of.
fn hatched(
    cut_of: &[Option<u32>],
    materials: &[String],
    hatches: &BTreeMap<String, Hatch>,
) -> Vec<Hatch> {
    let hatch = |material: Option<u32>| {
        let name = materials.get(material? as usize)?;
        hatches.get(name).cloned()
    };
    let cut_of = cut_of.iter();
    cut_of
        .map(|m| hatch(*m).unwrap_or_else(usual_hatch))
        .collect()
}

/// The room between two views laid out side by side, of the model's longest side.
pub const VIEW_GAP: f64 = 0.35;

fn lay_out(set: &mut ViewSet, drawn: Vec<(Side, DVec2, Drawn)>, angle: Angle, longest: f64) {
    // Room for dimensions between the views.
    let gap = longest * VIEW_GAP;
    // The others after the last column, in the front view's row.
    let mut last = drawn
        .iter()
        .filter_map(|(s, ..)| s.cell(angle))
        .map(|c| c.0)
        .max()
        .unwrap_or(-1);
    let cells: Vec<(i32, i32)> = drawn
        .iter()
        .map(|(s, ..)| {
            s.cell(angle).unwrap_or_else(|| {
                last += 1;
                (last, 0)
            })
        })
        .collect();
    // The half width of a column, or height of a row, and where its middle is.
    let half = |across: bool, n: i32| {
        cells
            .iter()
            .zip(&drawn)
            .filter(|(c, _)| if across { c.0 == n } else { c.1 == n })
            .map(|(_, (_, h, _))| if across { h.x } else { h.y })
            .fold(None, |most: Option<f64>, h| {
                Some(most.map_or(h, |m| m.max(h)))
            })
    };
    let middle = |across: bool, n: i32| {
        let mut at = 0.0;
        let mut edge = half(across, 0).unwrap_or(0.0);
        for k in 1..=n.abs() {
            if let Some(h) = half(across, k * n.signum()) {
                at = edge + gap + h;
                edge = at + h;
            }
        }
        at * f64::from(n.signum())
    };
    set.views = cells
        .iter()
        .zip(&drawn)
        .map(|(c, (side, half, d))| {
            let at = DVec2::new(middle(true, c.0), middle(false, c.1));
            let moved = |s: &Shape| shifted(s, at);
            Placed {
                side: *side,
                shapes: d.shapes.iter().map(|(s, ink)| (moved(s), *ink)).collect(),
                origins: d.origins.clone(),
                cut: d
                    .cut
                    .iter()
                    .map(|piece| {
                        piece
                            .iter()
                            .map(|l| l.iter().map(moved).collect())
                            .collect()
                    })
                    .collect(),
                hatches: Vec::new(),
                bounds: Bounds {
                    min: at - *half,
                    max: at + *half,
                },
            }
        })
        .collect();
}

fn shifted(shape: &Shape, by: DVec2) -> Shape {
    let mut s = *shape;
    match &mut s {
        Shape::Point(p) => *p += by,
        Shape::Line { a, b } => {
            *a += by;
            *b += by;
        }
        Shape::Circle { center, .. }
        | Shape::Arc { center, .. }
        | Shape::Ellipse { center, .. } => {
            *center += by;
        }
        Shape::Bezier { p } => {
            for p in p {
                *p += by;
            }
        }
    }
    s
}

/// The layers the views are drawn on.
pub const VISIBLE_LAYER: &str = "Model edges";
pub const HIDDEN_LAYER: &str = "Model hidden";
pub const CUT_LAYER: &str = "Model cut";
pub const HATCH_LAYER: &str = "Model hatch";
pub const LAYERS: [&str; 4] = [VISIBLE_LAYER, HIDDEN_LAYER, CUT_LAYER, HATCH_LAYER];

/// The one lines of an ink are drawn on.
pub fn ink_layer(ink: Ink) -> &'static str {
    match ink {
        Ink::Cut => CUT_LAYER,
        Ink::Visible => VISIBLE_LAYER,
        Ink::Hidden => HIDDEN_LAYER,
    }
}

/// How each looks when it is made.
fn own_layers() -> [DxfLayer; 4] {
    let layer = |name: &str, line_type, weight| DxfLayer {
        name: name.into(),
        color: None,
        line_type,
        weight: Some(LineWeight::nearest(weight)),
        visible: true,
        locked: false,
        printable: true,
    };
    [
        layer(VISIBLE_LAYER, LineType::Continuous, 0.35),
        layer(HIDDEN_LAYER, LineType::Hidden, 0.18),
        layer(CUT_LAYER, LineType::Continuous, 0.5),
        layer(HATCH_LAYER, LineType::Continuous, 0.13),
    ]
}

/// The drawing's layer called `name`, one of [`LAYERS`]: made as an import makes it if there is
/// none (it may have been renamed or deleted since).
pub fn layer_named(doc: &mut Document, name: &str) -> LayerId {
    if let Some((id, _)) = doc
        .layers()
        .find(|(_, l)| l.name.eq_ignore_ascii_case(name))
    {
        return id;
    }
    let mut layer = Layer::new(name);
    if let Some(own) = own_layers().into_iter().find(|l| l.name == name) {
        layer.line_type = own.line_type;
        layer.weight = own.weight.unwrap_or_default();
    }
    doc.add_layer(layer)
}

/// How much room a view has round what it draws, of the model's longest side: what is further
/// out isn't in it.
pub const VIEW_MARGIN: f64 = 0.16;

/// What [`add_to_document`] added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placement {
    pub report: ImportReport,
    /// A view round each, in the set's order, and the scale they are at (1 : `scale`).
    pub views: Vec<ViewId>,
    pub scale: f64,
    /// The curves, and the hatch of each piece cut (none for one without an area).
    pub curves: Vec<EntityId>,
    pub fills: Vec<Option<FillId>>,
}

/// Curves drawn from a model (all that is seen of it, no hidden lines or sections), each
/// moved by its own `DVec2`, as a drawing to import: on the layer [`add_to_document`] puts
/// them on.
pub fn edges(shapes: impl IntoIterator<Item = (Shape, DVec2)>) -> DxfImport {
    let [visible, ..] = own_layers();
    let on = |(shape, by): (Shape, DVec2)| DxfEntity {
        layer: VISIBLE_LAYER.into(),
        shape: shifted(&shape, by),
        line_type: None,
        color: None,
        weight: None,
    };
    DxfImport {
        entities: shapes.into_iter().map(on).collect(),
        layers: vec![visible],
        says_unit: true,
        ..Default::default()
    }
}

/// Add the views to a document, moved by `at`, inside the caller's transaction: curves, a hatch
/// in what sections cut, and a view round each at 1 : `scale`.
pub fn add_to_document(doc: &mut Document, set: &ViewSet, at: DVec2, scale: f64) -> Placement {
    let mut import = DxfImport {
        layers: own_layers().into(),
        notes: set.notes.clone(),
        ..Default::default()
    };
    for v in &set.views {
        import
            .entities
            .extend(v.shapes.iter().map(|(shape, ink)| DxfEntity {
                layer: ink_layer(*ink).into(),
                shape: shifted(shape, at),
                line_type: None,
                color: None,
                weight: None,
            }));
        import.hatches.extend(v.cut.iter().map(|piece| {
            DxfHatch {
                layer: HATCH_LAYER.into(),
                loops: piece
                    .iter()
                    .map(|l| l.iter().map(|s| shifted(s, at)).collect())
                    .collect(),
                // (Made a hatch below: a DXF one carries its lines at real size, and this is to be
                // at paper size, as Drift's own are.)
                solid: true,
                swatch: None,
                pattern: String::new(),
                scale: 1.0,
                angle: 0.0,
                definition: Vec::new(),
                origin: DVec2::ZERO,
                color: None,
                opacity: None,
                seeds: Vec::new(),
            }
        }));
    }
    // (Which fill each becomes is told by the seed.)
    for hatch in &mut import.hatches {
        let seed = crate::dxf_import::interior(hatch).map(|(seed, _)| seed);
        hatch.seeds.extend(seed);
    }
    let before: BTreeSet<FillId> = doc.fills().map(|(id, _)| id).collect();
    let last = doc.iter().map(|(id, _)| id).max();
    let mut report = crate::dxf::add_to_document(doc, &import);
    // (Ends it joined and the like are the mesh's rounding, nothing the user drew.)
    report.notes.clone_from(&set.notes);
    let made: Vec<FillId> = doc
        .fills()
        .map(|(id, _)| id)
        .filter(|id| !before.contains(id))
        .collect();
    // (Ids are never given twice, so what it made has those after the last there was.)
    let new = doc.iter().filter(|(id, _)| Some(*id) > last);
    let curves: Vec<EntityId> = new
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    // (In the pieces' order, but for those with no area, which made none.)
    let hatches = set.views.iter().flat_map(|v| &v.hatches);
    let mut pieces = import.hatches.iter().zip(hatches).enumerate();
    let mut fills = vec![None; import.hatches.len()];
    for id in made {
        if let Some(mut fill) = doc.fill(id).cloned() {
            let own = pieces.find(|(_, (piece, _))| piece.seeds.first() == Some(&fill.seed));
            let hatch = own.map_or_else(usual_hatch, |(_, (_, hatch))| hatch.clone());
            if let Some((k, _)) = own {
                fills[k] = Some(id);
            }
            fill.kind = FillKind::Hatch(hatch);
            doc.set_fill(id, fill);
        }
    }
    // Room round each for its dimensions, short of the next one's.
    let margin = set.size.max_element() * VIEW_MARGIN;
    let views = set
        .views
        .iter()
        .map(|v| {
            let crop = Bounds {
                min: v.bounds.min + at - margin,
                max: v.bounds.max + at + margin,
            };
            doc.add_view(View::new(v.side.label(), crop, scale))
        })
        .collect();
    Placement {
        report,
        views,
        scale,
        curves,
        fills,
    }
}
