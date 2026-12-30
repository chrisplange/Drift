//! Drawing a model's views again from its changed file: where they were, and told curve by curve
//! what each has become. What the drawing keeps for that is a [`ModelSource`]; changing the
//! drawing is `drift_edit::model_views`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::FileCamera;

use drift_core::{
    BlockLink, Bounds, CurveOrigin, DVec2, DVec3, Document, EntityId, FillId, ModelCurve,
    ModelHatch, ModelId, ModelSource, ModelView, Shape,
};

use super::matching::{self, Curve, Parts};
use super::{
    Angle, Drawn, Model, Options, Placed, Placement, Posed, Side, Turn, ViewSet, add_to_document,
    gaps, hatched, shifted,
};

/// Which file a model was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// Its name, without its folder.
    pub name: String,
    pub hash: u64,
    /// Where it is from the drawing's folder ([`ModelSource::relative`]): "" where that isn't
    /// known.
    pub relative: String,
}

impl ModelFile {
    pub fn new(name: &str, bytes: &[u8]) -> Self {
        Self {
            name: name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned(),
            hash: BlockLink::sum_of(bytes),
            relative: String::new(),
        }
    }

    /// The same, read from a file that is `relative` from the drawing's folder.
    pub fn at(mut self, relative: &str) -> Self {
        self.relative = relative.to_owned();
        self
    }

    /// Where a record's file is from now on: here, or where `old` had it if this one doesn't say.
    pub(crate) fn place(&self, old: Option<&ModelSource>) -> String {
        match old {
            Some(old) if self.relative.is_empty() => old.relative.clone(),
            _ => self.relative.clone(),
        }
    }
}

/// How far apart what is in one place may be, as a share of the model's size: its file's
/// rounding, and what joining ends in the drawing moves them.
pub(super) const SAME_PLACE: f64 = 1e-5;

/// What a drawing's views of a model are now, to change them to.
pub struct Redrawn {
    /// The record as it will be. Its views have no curves yet: those are in [`Self::views`].
    pub source: ModelSource,
    /// The views the record had, in its order.
    pub views: Vec<RedrawnView>,
    /// Views there were none of, whose place and scale are still to be said. (Only
    /// [at marks](Model::redraw_at_marks).)
    pub new: Vec<ViewNow>,
    /// How far apart what is in one place may be (mm).
    pub near: f64,
    /// How many times as large the whole model is, if that is all that changed of its box.
    pub scale: f64,
    /// What there is to say of it all.
    pub notes: Vec<String>,
}

pub struct RedrawnView {
    /// The view as the drawing has it, as the new record says it where the view isn't changed.
    pub stays: ModelView,
    /// It drawn again, or why it can't be.
    pub now: Result<ViewNow, String>,
}

/// A view drawn again.
pub struct ViewNow {
    /// In a drawing of its own, its middle at the origin, with its points shared and its ends
    /// joined as an import does.
    pub doc: Document,
    /// Its record. The ids are that drawing's.
    pub view: ModelView,
    /// For each curve the view had, which of `view`'s it is now.
    pub of: Vec<Option<usize>>,
}

/// A camera's frame, in the file's unit and axes: its middle, and how wide and high it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framed {
    pub at: DVec3,
    pub width: f64,
    pub height: f64,
}

/// One view of a model that isn't of the views an import sets out: as a camera of its file has
/// it, or over the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    /// The camera's name in the file; "" for what is drawn over the plan.
    pub camera: String,
    pub in_place: bool,
    /// The views' axes in the file's, and which of the views it is.
    pub turn: Turn,
    pub side: Side,
    /// The parts that aren't drawn.
    pub left_out: BTreeSet<String>,
    /// What the view is cut off at: a camera sees what is in its frame.
    pub frame: Option<Framed>,
}

impl Sight {
    /// What a camera of the file sees: the front of the model turned to face it.
    pub fn of(camera: &FileCamera) -> Self {
        Self {
            camera: camera.name.clone(),
            in_place: false,
            turn: camera.turn(),
            side: Side::Front,
            left_out: BTreeSet::new(),
            frame: Some(Framed {
                at: camera.at,
                width: camera.width,
                height: camera.height,
            }),
        }
    }

    /// What the file has besides the drawing's `own`, from above, to go over the plan.
    pub fn over_plan(own: &[String]) -> Self {
        Self {
            camera: String::new(),
            in_place: true,
            turn: Turn::NONE,
            side: Side::Top,
            left_out: own.iter().cloned().collect(),
            frame: None,
        }
    }

    /// Whether a record is of this.
    pub fn is(&self, m: &ModelSource) -> bool {
        m.camera == self.camera
            && m.in_place == self.in_place
            && (m.in_place || !m.camera.is_empty())
    }

    /// The record as this has it now: turned as the camera is, with what is the drawing's own
    /// left out. `None` if it has it so already.
    pub fn changed(&self, m: &ModelSource) -> Option<ModelSource> {
        let turn = self.turn.axes();
        let same = (m.turn.iter().zip(&turn)).all(|(a, b)| a.distance(*b) <= 1e-9);
        (!same || m.left_out != self.left_out).then(|| ModelSource {
            turn,
            left_out: self.left_out.clone(),
            ..m.clone()
        })
    }
}

impl Model {
    /// The first view of this model as `sight` has it, where there is none yet: a record
    /// without views, and the one view new, its middle at the origin (the caller says where it
    /// goes). An error where nothing of the model is in it.
    pub fn first_sight(
        &self,
        file: &ModelFile,
        unit_mm: f64,
        sight: &Sight,
    ) -> Result<Redrawn, String> {
        let options = Options {
            unit_mm,
            turn: sight.turn,
            hidden: false,
            left_out: sight.left_out.clone(),
            sides: [sight.side].into(),
            ..Options::new("")
        };
        let shown = self.without(&options.left_out);
        if shown.mesh.triangles.is_empty() {
            return Err("there is nothing in it but what the drawing has already".into());
        }
        let mut posed = self.posed(&shown, &options)?;
        posed.framed(sight.frame.as_ref());
        let (_, drawn) = posed.view(sight.side, None, false);
        let boxes = drawn.shapes.iter().map(|(s, _)| s.bounds());
        let bounds = boxes.fold(Bounds::EMPTY, |mut all, b| {
            all.include(b.min);
            all.include(b.max);
            all
        });
        if bounds.is_empty() {
            return Err(match sight.frame {
                Some(_) => "there is nothing of the model in its frame".into(),
                None => "there is nothing of the model where it looks".into(),
            });
        }
        let placed = Placed {
            side: sight.side,
            hatches: Vec::new(),
            shapes: drawn.shapes,
            origins: drawn.origins,
            cut: drawn.cut,
            bounds,
        };
        let blank = ModelView {
            side: sight.side.key().into(),
            mark: None,
            at: DVec2::ZERO,
            scale: 1.0,
            bounds: Bounds::from_point(DVec2::ZERO),
            cut: None,
            view: None,
            curves: Vec::new(),
            hatches: Vec::new(),
        };
        let (doc, view) = alone(placed, &blank, 1.0, posed.size);
        let source = ModelSource {
            file: file.name.clone(),
            hash: file.hash,
            relative: file.place(None),
            camera: sight.camera.clone(),
            in_place: sight.in_place,
            unit_mm,
            turn: sight.turn.axes(),
            middle: posed.frame.middle,
            off: posed.frame.off,
            size: posed.size,
            first_angle: false,
            hidden: false,
            parts: self.named_parts(),
            left_out: sight.left_out.clone(),
            hatches: BTreeMap::new(),
            views: Vec::new(),
            undrawn: Vec::new(),
        };
        let near = (posed.size.length().max(posed.across) * SAME_PLACE).max(1e-9);
        Ok(Redrawn {
            source,
            views: Vec::new(),
            new: vec![ViewNow {
                doc,
                view,
                of: Vec::new(),
            }],
            near,
            scale: 1.0,
            notes: Vec::new(),
        })
    }

    /// Note in the drawing where the views just [added](add_to_document) came from, so they can
    /// be drawn again when the file changes. Inside the caller's transaction.
    pub fn remember(
        &self,
        doc: &mut Document,
        file: &ModelFile,
        options: &Options,
        set: &ViewSet,
        (placed, at): (&Placement, DVec2),
    ) -> Option<ModelId> {
        let mut pieces = placed.fills.iter();
        let views = set.views.iter().enumerate().map(|(k, v)| {
            let middle = v.bounds.center();
            let own = pieces.by_ref().take(v.cut.len()).copied().collect();
            let reach = set.size.max_element() * 1e-3;
            // (No two views of a set are over each other.)
            let within = |id: &EntityId| {
                doc.shape(*id).is_some_and(|s| {
                    let p = s.bounds().center() - at;
                    p.cmpge(v.bounds.min - reach).all() && p.cmple(v.bounds.max + reach).all()
                })
            };
            let curves = placed.curves.iter().copied().filter(within).collect();
            let (curves, hatches) = read_back(doc, v, at, middle, curves, own);
            let side = v.side;
            ModelView {
                side: side.key().to_owned(),
                mark: None,
                at: at + middle,
                scale: placed.scale,
                bounds: moved(v.bounds, -middle),
                cut: side.is_section().then(|| {
                    let depth = set.size.dot(side.camera().toward.abs());
                    depth * (0.5 - options.cut(side))
                }),
                view: placed.views.get(k).copied(),
                curves,
                hatches,
            }
        });
        let views = views.collect();
        let relative = file.place(None);
        let source = ModelSource {
            file: file.name.clone(),
            hash: file.hash,
            relative,
            camera: String::new(),
            in_place: false,
            unit_mm: options.unit_mm,
            turn: options.turn.axes(),
            middle: set.frame.middle,
            off: set.frame.off,
            size: set.size,
            first_angle: options.angle == Angle::First,
            hidden: options.hidden,
            parts: self.named_parts(),
            left_out: options.left_out.clone(),
            hatches: options.hatches.clone(),
            views,
            undrawn: Vec::new(),
        };
        doc.add_model(source).ok()
    }

    /// The names of its parts, or none for a model of one part, whose name says nothing.
    pub(super) fn named_parts(&self) -> Vec<String> {
        if self.parts.len() > 1 {
            self.parts.clone()
        } else {
            Vec::new()
        }
    }

    /// Draw the views of `old`, a drawing's record of this model as it was, again from the model
    /// as it is now, at `unit_mm` to its file's unit.
    ///
    /// They are drawn where they were. But a file may have the whole model elsewhere than
    /// before, or at another size: whichever of these leaves the most as it was is what was done.
    pub fn redraw(
        &self,
        old: &ModelSource,
        file: &ModelFile,
        unit_mm: f64,
    ) -> Result<Redrawn, String> {
        self.redraw_framed(old, file, unit_mm, None)
    }

    /// [`Self::redraw`], with the views cut off at `frame`: a camera's, as its file has it now.
    pub fn redraw_framed(
        &self,
        old: &ModelSource,
        file: &ModelFile,
        unit_mm: f64,
        frame: Option<&Framed>,
    ) -> Result<Redrawn, String> {
        let sides = old.views.iter().filter_map(|v| Side::named(&v.side));
        let options = Options {
            unit_mm,
            turn: Turn::from_axes(old.turn),
            angle: if old.first_angle {
                Angle::First
            } else {
                Angle::Third
            },
            sides: sides.collect(),
            hidden: old.hidden,
            cuts: BTreeMap::new(),
            left_out: old.left_out.clone(),
            hatches: old.hatches.clone(),
        };
        let shown = self.without(&options.left_out);
        if shown.mesh.triangles.is_empty() {
            return Err("all there is in it was left out of the drawing".into());
        }
        let mut posed = self.posed(&shown, &options)?;
        posed.framed(frame);
        // (A camera turned away from the model would leave its view with nothing in it: the
        // view stays as it was, and that is said.)
        if frame.is_some() && posed.view(Side::Front, None, false).1.shapes.is_empty() {
            return Err("there is nothing of the model in its frame".into());
        }
        let near = (old.size.length().max(posed.across) * SAME_PLACE).max(1e-9);
        let laid = self.laid(old, &posed, &options, near);
        let recentered = laid.recentered;
        let relative = file.place(Some(old));
        let mut source = ModelSource {
            file: file.name.clone(),
            hash: file.hash,
            relative,
            camera: old.camera.clone(),
            in_place: old.in_place,
            unit_mm,
            turn: old.turn,
            middle: old.middle * old.unit_mm / unit_mm,
            off: old.off,
            size: posed.size,
            first_angle: old.first_angle,
            hidden: old.hidden,
            parts: self.named_parts(),
            left_out: old.left_out.clone(),
            hatches: old.hatches.clone(),
            views: Vec::new(),
            undrawn: Vec::new(),
        };
        if recentered {
            source.middle = posed.frame.middle;
            source.off = posed.frame.off;
        }
        let parts = Parts::new(&old.parts, &source.parts);
        let mut notes = Vec::new();
        let mut views = Vec::with_capacity(old.views.len());
        for (v, drawn) in old.views.iter().zip(laid.drawn) {
            let by = laid.by;
            let mut stays = renamed(v, &old.parts, &source.parts);
            // (Its curves stay where they are in the drawing, whatever the middle is now.)
            if recentered
                && laid.scale == 1.0
                && let Some(side) = Side::named(&v.side)
            {
                let camera = side.camera();
                let by = camera.flat(laid.moved);
                stays.at += by;
                stays.bounds = moved(stays.bounds, -by);
                stays.cut = v.cut.map(|c| c - laid.moved.dot(camera.toward));
                for c in &mut stays.curves {
                    c.shape = rounded(&shifted(&c.shape, -by));
                }
            }
            let now = drawn.map(|(side, half, d)| {
                notes.extend(gaps(side, &d));
                let by = side.camera().flat(by);
                let hatches = hatched(&d.cut_of, &self.materials, &options.hatches);
                let placed = Placed::new(side, half, d, hatches, by);
                let (doc, view) = alone(placed, v, laid.scale, posed.size);
                let of = {
                    let old = scaled(v, laid.scale);
                    let new = view.curves.iter().map(as_curve).collect::<Vec<_>>();
                    matching::matched(&curves(v, &old), &new, &parts, near)
                };
                ViewNow { doc, view, of }
            });
            views.push(RedrawnView { stays, now });
        }
        Ok(Redrawn {
            source,
            views,
            new: Vec::new(),
            near,
            scale: laid.scale,
            notes,
        })
    }

    /// Lay the model over what it was.
    fn laid(&self, old: &ModelSource, posed: &Posed, options: &Options, near: f64) -> Laid {
        let middle = old.middle * old.unit_mm / options.unit_mm;
        // From the model's middle now to what was its middle.
        let gone = (posed.frame.middle - middle) * options.unit_mm;
        let mut moved = options.turn.apply(gone) + posed.frame.off - old.off;
        if moved.length() <= near * 1e-3 {
            moved = DVec3::ZERO;
        }
        // (Where it was, or its middle where the old one was, or that at another size.)
        let mut ways = vec![(moved, 1.0, false)];
        // (What is drawn over the plan is where the file has it, wherever it would fit better.)
        if moved != DVec3::ZERO && !old.in_place {
            ways.push((DVec3::ZERO, 1.0, true));
        }
        if let Some(scale) = grown(old.size, posed.size).filter(|_| !old.in_place) {
            ways.push((DVec3::ZERO, scale, true));
        }
        let parts = Parts::new(&old.parts, &self.named_parts());
        // (Whole views are drawn once: they only move.)
        let mut whole: BTreeMap<Side, (DVec2, Drawn)> = BTreeMap::new();
        let mut best: Option<(usize, Laid)> = None;
        for (by, scale, recentered) in ways.iter().copied() {
            let draw = |v: &ModelView, whole: &mut BTreeMap<Side, (DVec2, Drawn)>| {
                let side = Side::named(&v.side).ok_or("there is no such view")?;
                let toward = side.camera().toward;
                let Some(cut) = v.cut.filter(|_| side.is_section()) else {
                    let (half, d) = whole
                        .entry(side)
                        .or_insert_with(|| posed.view(side, None, options.hidden))
                        .clone();
                    return Ok((side, half, d));
                };
                let cut = cut * scale - by.dot(toward);
                if cut.abs() > posed.size.dot(toward.abs()) * 0.5 {
                    return Err("it is cut where the model no longer is".to_owned());
                }
                let (half, d) = posed.view(side, Some(cut), options.hidden);
                Ok((side, half, d))
            };
            let mut same = 0;
            let mut drawn = Vec::with_capacity(old.views.len());
            for v in &old.views {
                let now = draw(v, &mut whole);
                if let (Ok((side, _, d)), true) = (&now, ways.len() > 1) {
                    let at = side.camera().flat(by);
                    let shapes: Vec<Shape> = d.shapes.iter().map(|(s, _)| shifted(s, at)).collect();
                    let there: Vec<Curve> = shapes
                        .iter()
                        .zip(&d.shapes)
                        .zip(&d.origins)
                        .map(|((shape, (_, ink)), origin)| Curve {
                            shape: *shape,
                            ink: *ink,
                            origin,
                        })
                        .collect();
                    let was = scaled(v, scale);
                    same += matching::count_same(&curves(v, &was), &there, &parts, near);
                }
                drawn.push(now);
            }
            if best.as_ref().is_none_or(|(most, _)| same > *most) {
                let laid = Laid {
                    by,
                    scale,
                    recentered,
                    moved,
                    drawn,
                };
                best = Some((same, laid));
            }
        }
        best.map_or_else(
            || Laid {
                by: moved,
                scale: 1.0,
                recentered: false,
                moved,
                drawn: Vec::new(),
            },
            |(_, laid)| laid,
        )
    }
}

/// How a changed model is laid over what it was.
struct Laid {
    /// How far the model's middle is from the views'.
    by: DVec3,
    /// What it was times this is what it is.
    scale: f64,
    /// Its middle is the views' now.
    recentered: bool,
    /// How far its middle is from where it was.
    moved: DVec3,
    /// Each view, half its box and what it draws, about the model's middle.
    drawn: Vec<Result<(Side, DVec2, Drawn), String>>,
}

/// How many times as large a model's box is, if it is as much larger every way.
fn grown(old: DVec3, new: DVec3) -> Option<f64> {
    let scale = new.max_element() / old.max_element();
    let even = (new - old * scale).abs().max_element() <= new.max_element() * 1e-4;
    (scale.is_finite() && scale > 0.0 && (scale - 1.0).abs() > 1e-6 && even).then_some(scale)
}

impl Placed {
    /// A view drawn about the model's middle, which is at `by`.
    fn new(
        side: Side,
        half: DVec2,
        drawn: Drawn,
        hatches: Vec<drift_core::Hatch>,
        by: DVec2,
    ) -> Self {
        let there = |s: &Shape| shifted(s, by);
        Placed {
            side,
            shapes: drawn.shapes.iter().map(|(s, i)| (there(s), *i)).collect(),
            cut: drawn
                .cut
                .iter()
                .map(|piece| {
                    let loops = piece.iter();
                    loops.map(|l| l.iter().map(there).collect()).collect()
                })
                .collect(),
            origins: drawn.origins,
            hatches,
            bounds: Bounds {
                min: by - half,
                max: by + half,
            },
        }
    }
}

/// A view with its curves' parts by their places among the names as they are now. (One that is no
/// more says nothing.)
pub(super) fn renamed(v: &ModelView, was: &[String], is: &[String]) -> ModelView {
    let mut v = v.clone();
    if was != is {
        let place: HashMap<&String, u32> = is.iter().zip(0..).collect();
        let now = |p: &u32| place.get(was.get(*p as usize)?).copied();
        for c in &mut v.curves {
            c.origin.parts = c.origin.parts.iter().filter_map(now).collect();
            c.origin.parts.sort_unstable();
        }
    }
    v
}

/// A view in a drawing of its own, and its record: where `old` was, as `scale` has it.
pub(super) fn alone(
    placed: Placed,
    old: &ModelView,
    scale: f64,
    size: DVec3,
) -> (Document, ModelView) {
    let mut doc = Document::new();
    let set = ViewSet {
        views: vec![placed],
        size,
        ..Default::default()
    };
    let added = add_to_document(&mut doc, &set, DVec2::ZERO, 1.0);
    let v = &set.views[0];
    let (curves, hatches) = read_back(&doc, v, DVec2::ZERO, DVec2::ZERO, added.curves, added.fills);
    let view = ModelView {
        side: old.side.clone(),
        mark: old.mark.clone(),
        at: old.at,
        scale: old.scale,
        bounds: moved(v.bounds, DVec2::ZERO),
        cut: old.cut.map(|c| c * scale),
        view: old.view,
        curves,
        hatches,
    };
    (doc, view)
}

pub(super) fn as_curve(c: &ModelCurve) -> Curve<'_> {
    Curve {
        shape: c.shape,
        ink: c.ink,
        origin: &c.origin,
    }
}

/// The shapes of a view's curves, `scale` times as large.
fn scaled(v: &ModelView, scale: f64) -> Vec<Shape> {
    v.curves
        .iter()
        .map(|c| {
            if scale == 1.0 {
                c.shape
            } else {
                larger(&c.shape, scale)
            }
        })
        .collect()
}

pub(super) fn curves<'a>(v: &'a ModelView, shapes: &[Shape]) -> Vec<Curve<'a>> {
    let all = v.curves.iter().zip(shapes);
    all.map(|(c, shape)| Curve {
        shape: *shape,
        ..as_curve(c)
    })
    .collect()
}

fn larger(shape: &Shape, by: f64) -> Shape {
    let mut s = *shape;
    match &mut s {
        Shape::Point(p) => *p *= by,
        Shape::Line { a, b } => (*a, *b) = (*a * by, *b * by),
        Shape::Circle { center, radius } | Shape::Arc { center, radius, .. } => {
            (*center, *radius) = (*center * by, *radius * by);
        }
        Shape::Ellipse {
            center,
            major,
            minor,
            ..
        } => (*center, *major, *minor) = (*center * by, *major * by, *minor * by),
        Shape::Bezier { p } => *p = p.map(|p| p * by),
    }
    s
}

fn moved(b: Bounds, by: DVec2) -> Bounds {
    let there = |p: DVec2| (p + by).map(short);
    Bounds {
        min: there(b.min),
        max: there(b.max),
    }
}

/// A length to nine figures: to a hair of what was drawn, without a page of digits in the file.
fn short(v: f64) -> f64 {
    format!("{v:.8e}").parse().unwrap_or(v)
}

fn rounded(shape: &Shape) -> Shape {
    let mut s = *shape;
    let there = |p: DVec2| p.map(short);
    match &mut s {
        Shape::Point(p) => *p = there(*p),
        Shape::Line { a, b } => (*a, *b) = (there(*a), there(*b)),
        Shape::Circle { center, radius } => (*center, *radius) = (there(*center), short(*radius)),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            (*center, *radius) = (there(*center), short(*radius));
            (*start, *sweep) = (short(*start), short(*sweep));
        }
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            (*center, *major, *minor) = (there(*center), there(*major), short(*minor));
            (*start, *sweep) = (short(*start), short(*sweep));
        }
        Shape::Bezier { p } => *p = p.map(there),
    }
    s
}

/// The curves `ids` and hatches of a view as the drawing has them, for its record: as they are
/// once their points are shared and what overlapped is trimmed, not as they were to be drawn.
/// `at` is where the set the view is of was put, and `middle` where in the set the view is.
fn read_back(
    doc: &Document,
    v: &Placed,
    at: DVec2,
    middle: DVec2,
    mut ids: Vec<EntityId>,
    fills: Vec<Option<FillId>>,
) -> (Vec<ModelCurve>, Vec<ModelHatch>) {
    ids.sort_unstable();
    let layers: BTreeMap<_, _> = doc.layers().map(|(id, l)| (id, &*l.name)).collect();
    // What each is of the model, found by where it is.
    let cell = v.bounds.size().max_element().max(1e-6) * 1e-4;
    let at_cell = |p: DVec2| {
        let c = p / cell;
        (c.x.floor() as i64, c.y.floor() as i64)
    };
    let mut there: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, (s, _)) in v.shapes.iter().enumerate() {
        there
            .entry(at_cell(s.bounds().center()))
            .or_default()
            .push(k);
    }
    let origin = |shape: &Shape, ink: super::Ink| -> CurveOrigin {
        let c = shape.bounds().center();
        let (x, y) = at_cell(c);
        let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)));
        let near = around.filter_map(|c| there.get(&c)).flatten().copied();
        let near = near.filter(|k| {
            let (s, i) = &v.shapes[*k];
            *i == ink && std::mem::discriminant(s) == std::mem::discriminant(shape)
        });
        let off = |k: &usize| {
            let (b, own) = (v.shapes[*k].0.bounds(), shape.bounds());
            b.min.distance(own.min) + b.max.distance(own.max)
        };
        let Some(k) = near.min_by(|a, b| off(a).total_cmp(&off(b))) else {
            return CurveOrigin::default();
        };
        let mut of = v.origins[k].clone();
        if off(&k) > cell * 4.0 {
            return CurveOrigin::default();
        }
        if matching::turned(&v.shapes[k].0, shape) {
            of.beside = CurveOrigin::turned(of.beside);
        }
        of
    };
    let mut place: HashMap<EntityId, u32> = HashMap::new();
    let mut curves = Vec::with_capacity(ids.len());
    for id in ids {
        let (Some(shape), Some(e)) = (doc.shape(id), doc.get(id)) else {
            continue;
        };
        let ink = match layers.get(&e.layer).copied() {
            Some(super::VISIBLE_LAYER) => super::Ink::Visible,
            Some(super::HIDDEN_LAYER) => super::Ink::Hidden,
            _ => super::Ink::Cut,
        };
        let origin = origin(&shifted(&shape, -at), ink);
        place.insert(id, curves.len() as u32);
        curves.push(ModelCurve {
            id: Some(id),
            ink,
            shape: rounded(&shifted(&shape, -at - middle)),
            origin,
        });
    }
    let hatches = fills.into_iter().flatten().filter_map(|id| {
        let boundary = &doc.fill(id)?.boundary;
        Some(ModelHatch {
            fill: Some(id),
            boundary: boundary
                .iter()
                .filter_map(|e| place.get(e).copied())
                .collect(),
        })
    });
    let hatches = hatches.collect();
    (curves, hatches)
}
