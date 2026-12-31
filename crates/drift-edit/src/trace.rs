//! Trace on a placed picture (#982): its strokes as curves where the picture is, to look at
//! first and then keep, as a group or as a block. The tracing itself is `drift-trace`'s; this
//! puts what it finds where the picture lies and into the drawing.
//!
//! A trace is a starting point, to be cleaned up with the drawing's own tools once kept
//! (Delete, Join, Simplify, Mirror): it is kept as a group, picked, for that.

use std::collections::HashMap;

use drift_core::{DVec2, EntityId, LineKind, Shape, UnderlayId};

use crate::editor::Editor;

/// The tracer itself, for tracing something other than a placed picture (a line image
/// an assistant made of one).
pub use drift_trace as tracer;
pub use drift_trace::Options as TraceOptions;

/// Where a trace being looked at came from: said beside it, since they aren't to be trusted
/// alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TraceOrigin {
    /// Drift traced the picture.
    #[default]
    Traced,
    /// Drift traced a line image an assistant made of the picture.
    Lines,
    /// An assistant drew it over the picture: a redraw, whose proportions are approximate.
    Redraw,
    /// A trace an assistant then edited (curves deleted, joined, mirrored).
    Reviewed,
}

/// A trace being looked at over its picture, before it is kept or let go. Not part of the
/// drawing: nothing of it is saved or undone.
#[derive(Clone, Debug)]
pub struct TracePreview {
    pub picture: UnderlayId,
    /// Its curves, in the sketch.
    pub shapes: Vec<Shape>,
    pub origin: TraceOrigin,
    /// Drift's own trace of it is still under way: the curves aren't all there yet.
    pub tracing: bool,
    /// A number that changes whenever the curves do: what an assistant was shown is what
    /// it edits, or its edit is refused.
    pub revision: u64,
}

/// Tracing in one drawing: the trace being looked at, and what the AI link may do with its
/// pictures. Kept with the editor so that Drift and an assistant on the link see the same.
#[derive(Clone, Debug, Default)]
pub struct Tracing {
    pub preview: Option<TracePreview>,
    /// The user has let this drawing's pictures go to an assistant (they leave the
    /// computer). For this drawing, until it is closed.
    pub shared: bool,
    /// The picture the user asked an assistant to trace, until the assistant answers.
    pub asked: Option<UnderlayId>,
    /// The last [`TracePreview::revision`] given out.
    revisions: u64,
}

impl Tracing {
    /// Put `shapes` in the trace being looked at (if there is one): they are other curves
    /// from here on, by another revision.
    pub fn set_shapes(&mut self, shapes: Vec<Shape>) {
        if let Some(preview) = &mut self.preview {
            self.revisions += 1;
            preview.shapes = shapes;
            preview.revision = self.revisions;
        }
    }

    /// The picture's request was answered (an answer about another picture leaves it).
    pub fn answered(&mut self, picture: UnderlayId) {
        if self.asked == Some(picture) {
            self.asked = None;
        }
    }
}

/// Where a placed picture lies: between its own pixels (x right, y up from its lower-left
/// corner, as `drift-trace` has them) and the sketch.
#[derive(Clone, Debug)]
pub struct PicturePlace {
    underlay: drift_core::Underlay,
    /// The lower-left corner and a pixel's step right and up, in the underlay's own
    /// coordinates.
    corner: DVec2,
    across: DVec2,
    up: DVec2,
    /// The picture's size in pixels.
    pub pixels: [u32; 2],
}

/// `shape` as `to` (a move, turn, even scale or flip of the plane, scaling lengths by
/// `scale`) takes it.
pub fn mapped(shape: &Shape, to: impl Fn(DVec2) -> DVec2, scale: f64) -> Shape {
    let o = to(DVec2::ZERO);
    let flipped = (to(DVec2::X) - o).perp_dot(to(DVec2::Y) - o) < 0.0;
    let turn =
        |center: DVec2, angle: f64| (to(center + DVec2::from_angle(angle)) - to(center)).to_angle();
    match *shape {
        Shape::Line { a, b } => Shape::Line { a: to(a), b: to(b) },
        Shape::Circle { center, radius } => Shape::Circle {
            center: to(center),
            radius: radius * scale,
        },
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Shape::Arc {
            center: to(center),
            radius: radius * scale,
            // (Flipped, it runs the other way: from what was its end.)
            start: turn(center, if flipped { start + sweep } else { start }),
            sweep,
        },
        Shape::Bezier { p } => Shape::Bezier { p: p.map(to) },
        other => other,
    }
}

impl PicturePlace {
    /// How long a pixel's side is in the sketch.
    pub fn pixel(&self) -> f64 {
        self.across.length() * self.underlay.scale
    }

    /// A point of the picture's pixels, in the sketch.
    pub fn to_world(&self, p: DVec2) -> DVec2 {
        (self.underlay).to_world(self.corner + self.across * p.x + self.up * p.y)
    }

    /// A point of the sketch, in the picture's pixels.
    pub fn to_pixels(&self, p: DVec2) -> DVec2 {
        let local = self.underlay.to_local(p) - self.corner;
        DVec2::new(
            local.dot(self.across) / self.across.length_squared(),
            local.dot(self.up) / self.up.length_squared(),
        )
    }

    /// Whether the picture shows at a point of its pixels (its crop hides the rest).
    pub fn shows(&self, p: DVec2) -> bool {
        self.underlay.crop.is_none_or(|[a, b]| {
            let q = self.corner + self.across * p.x + self.up * p.y;
            q.cmpge(a.min(b)).all() && q.cmple(a.max(b)).all()
        })
    }

    /// Curves in the picture's pixels, put in the sketch; what the picture's crop hides is
    /// left out.
    pub fn place(&self, shapes: &[Shape]) -> Vec<Shape> {
        let u = &self.underlay;
        let scale = self.pixel();
        let window = u.crop.map(|[a, b]| (a.min(b), a.max(b)));
        let shown = |shape: &Shape| {
            window.is_none_or(|(min, max)| {
                shape.flatten(scale.max(1e-9)).iter().all(|p| {
                    let q = u.to_local(*p);
                    q.cmpge(min - DVec2::splat(1e-9)).all()
                        && q.cmple(max + DVec2::splat(1e-9)).all()
                })
            })
        };
        shapes
            .iter()
            .map(|shape| mapped(shape, |p| self.to_world(p), scale))
            .filter(shown)
            .collect()
    }

    /// Curves of the sketch, in the picture's pixels.
    pub fn in_pixels(&self, shapes: &[Shape]) -> Vec<Shape> {
        let scale = 1.0 / self.pixel();
        shapes
            .iter()
            .map(|shape| mapped(shape, |p| self.to_pixels(p), scale))
            .collect()
    }
}

/// A picture ready to be traced: its pixels, where it lies and how. Made on the drawing's
/// thread ([`Editor::trace_job`]) and run on any (it holds nothing of the drawing but
/// shared pixels), so that tracing a big picture doesn't hold the app up.
pub struct TraceJob {
    place: PicturePlace,
    image: drift_core::UnderlayImage,
    options: TraceOptions,
}

impl TraceJob {
    /// Trace it: the curves of its strokes, in the sketch, where the picture lies (moved,
    /// turned and scaled as it is; what its crop hides left out).
    pub fn run(&self) -> Vec<Shape> {
        let image = &self.image;
        let luma = drift_trace::luma_of_rgba(&image.rgba);
        let traced = drift_trace::trace(
            drift_trace::Image {
                width: image.width,
                height: image.height,
                luma: &luma,
            },
            &self.options,
        );
        self.place.place(&traced)
    }
}

/// A mirror line (two points of the sketch) and the pairs of curves, by their place in the
/// preview, to make mirror images about it.
pub type MirrorPairs = ([DVec2; 2], Vec<(usize, usize)>);

/// What an assistant asks of a trace it was shown ([`Editor::edit_trace`]): which curves,
/// by their place in the preview, never where a curve is to go.
#[derive(Clone, Debug, Default)]
pub struct TraceEdit {
    pub delete: Vec<usize>,
    /// Only these stay.
    pub keep_only: Option<Vec<usize>>,
    /// Sets of curves to make one of.
    pub join: Vec<Vec<usize>>,
    /// Pairs to make mirror images of each other (the second becomes the first's image)
    /// about a line through two points of the sketch.
    pub symmetric: Vec<MirrorPairs>,
}

/// What an edit of a trace did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraceEdited {
    pub deleted: usize,
    /// For each set joined, how many curves it is now (one, for lines in a row).
    pub joined: Vec<usize>,
    pub mirrored: usize,
}

/// The most curves one join takes (every end is tried against every other).
const JOIN_MOST: usize = 50;

fn ends(shape: &Shape) -> Option<[DVec2; 2]> {
    match *shape {
        Shape::Line { a, b } => Some([a, b]),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Some([
            center + DVec2::from_angle(start) * radius,
            center + DVec2::from_angle(start + sweep) * radius,
        ]),
        Shape::Bezier { p } => Some([p[0], p[3]]),
        _ => None,
    }
}

/// Move end `which` (0 or 1) of a line or pen curve to `to` (a pen curve's handle goes
/// with it). An arc's ends stay: others are brought to it.
fn move_end(shape: &mut Shape, which: usize, to: DVec2) {
    match shape {
        Shape::Line { a, b } => *[a, b][which] = to,
        Shape::Bezier { p } => {
            let (end, handle) = if which == 0 { (0, 1) } else { (3, 2) };
            p[handle] += to - p[end];
            p[end] = to;
        }
        _ => {}
    }
}

/// Make one of a set of curves. Lines in a row (their ends within `near` of one line)
/// become one line, end to end; anything else has its ends that nearly meet (within the
/// set's own gaps) made to meet, so that it is one run once kept.
fn joined(set: &[Shape], near: f64) -> Result<Vec<Shape>, String> {
    if set.len() > JOIN_MOST {
        return Err(format!("a join takes at most {JOIN_MOST} curves"));
    }
    let all: Option<Vec<[DVec2; 2]>> = set.iter().map(ends).collect();
    let Some(all) = all else {
        return Err("a circle has no ends to join".into());
    };
    let length = |shape: &Shape| -> f64 {
        let pts = shape.flatten(near.max(1e-9) / 4.0);
        pts.windows(2).map(|w| w[0].distance(w[1])).sum()
    };
    let lengths: Vec<f64> = set.iter().map(length).collect();
    if set.iter().all(|s| matches!(s, Shape::Line { .. })) {
        // The two ends furthest apart, and every other end near the line between them.
        let points: Vec<DVec2> = all.iter().flatten().copied().collect();
        let mut far = (points[0], points[0]);
        for a in &points {
            for b in &points {
                if a.distance(*b) > far.0.distance(far.1) {
                    far = (*a, *b);
                }
            }
        }
        let along = (far.1 - far.0).normalize_or_zero();
        if along != DVec2::ZERO
            && (points.iter()).all(|p| (*p - far.0).perp_dot(along).abs() <= near)
        {
            return Ok(vec![Shape::Line { a: far.0, b: far.1 }]);
        }
    }
    // Each end, with the nearest end of another curve of the set: the two meet half way (or
    // at the arc's end, which can't move), each end used once, nearest pairs first.
    let mut out = set.to_vec();
    let mut pairs = Vec::new();
    for i in 0..set.len() {
        for j in i + 1..set.len() {
            for (wi, p) in all[i].iter().enumerate() {
                for (wj, q) in all[j].iter().enumerate() {
                    pairs.push((p.distance(*q), (i, wi), (j, wj)));
                }
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = std::collections::BTreeSet::new();
    let mut met = 0;
    for (gap, a, b) in pairs {
        // (A run of n curves has n - 1 joints, or n if it closes: no more are made.)
        if met + 1 >= set.len().max(2) || used.contains(&a) || used.contains(&b) {
            continue;
        }
        // Ends that are nowhere near each other aren't one edge broken: moving them to
        // meet would bend both curves. (A few pixels, or a small part of the shorter.)
        if gap > (4.0 * near).max(0.15 * lengths[a.0].min(lengths[b.0])) {
            break;
        }
        let (p, q) = (all[a.0][a.1], all[b.0][b.1]);
        let arc = |i: usize| matches!(set[i], Shape::Arc { .. });
        let at = match (arc(a.0), arc(b.0)) {
            // (Neither can move: they meet only if they do already.)
            (true, true) if gap > near / 3.0 => continue,
            (true, true) | (true, false) => p,
            (false, true) => q,
            (false, false) => (p + q) / 2.0,
        };
        move_end(&mut out[a.0], a.1, at);
        move_end(&mut out[b.0], b.1, at);
        used.insert(a);
        used.insert(b);
        met += 1;
    }
    if met + 1 < set.len() {
        return Err(
            "those curves' ends are too far apart to join (or are two arcs, whose ends \
             can't be moved): only curves that nearly meet, or lines in a row, are joined"
                .into(),
        );
    }
    Ok(out)
}

impl Editor {
    /// Where placed picture `id` (its first picture) lies, or why it can't be traced.
    pub fn picture_place(&self, id: UnderlayId) -> Result<PicturePlace, String> {
        let u = self.doc.underlay(id).ok_or("That picture is gone")?;
        let image = u.images.first().ok_or("There is no picture to trace")?;
        let (w, h) = (f64::from(image.width), f64::from(image.height));
        // A pixel must be square where it lies: an arc stays an arc then.
        let (across, down) = (image.across / w, image.down / h);
        let square = (across.length() - down.length()).abs() <= 1e-6 * across.length().max(1e-12)
            && across.dot(down).abs() <= 1e-6 * across.length_squared();
        if !square || across.length() < 1e-12 {
            return Err("The picture is stretched or skewed: it can't be traced".into());
        }
        Ok(PicturePlace {
            underlay: u.clone(),
            corner: image.at + image.down,
            across,
            up: -down,
            pixels: [image.width, image.height],
        })
    }

    /// Get a picture ready to trace (its first picture), or say why it can't be.
    pub fn trace_job(&self, id: UnderlayId, options: &TraceOptions) -> Result<TraceJob, String> {
        let place = self.picture_place(id)?;
        let image = (self.doc.underlay(id)).and_then(|u| u.images.first().cloned());
        Ok(TraceJob {
            place,
            image: image.ok_or("There is no picture to trace")?,
            options: *options,
        })
    }

    /// Trace a picture, here and now (see [`TraceJob::run`]).
    pub fn trace_picture(
        &self,
        id: UnderlayId,
        options: &TraceOptions,
    ) -> Result<Vec<Shape>, String> {
        Ok(self.trace_job(id, options)?.run())
    }

    /// Show `shapes` (in the sketch) as the trace of picture `id` being looked at, the
    /// picture picked so that its Inspector shows it.
    pub fn show_trace(&mut self, id: UnderlayId, shapes: Vec<Shape>, origin: TraceOrigin) {
        self.tracing.preview = Some(TracePreview {
            picture: id,
            shapes: Vec::new(),
            origin,
            tracing: false,
            revision: 0,
        });
        self.tracing.set_shapes(shapes);
        self.selection.clear();
        self.selected_instances.clear();
        self.selected_underlay = Some(id);
    }

    /// Edit the trace being looked at as an assistant asks: all of it or, if any of it
    /// can't be done (a curve that isn't there, a pair that aren't mirror images), none.
    pub fn edit_trace(&mut self, edit: &TraceEdit) -> Result<TraceEdited, String> {
        let preview = (self.tracing.preview.as_ref()).ok_or("There is no trace to edit")?;
        let near = 3.0 * self.picture_place(preview.picture)?.pixel();
        let mut shapes: Vec<Option<Shape>> = preview.shapes.iter().copied().map(Some).collect();
        let n = shapes.len();
        let known = |i: usize| -> Result<usize, String> {
            if i < n {
                Ok(i)
            } else {
                Err(format!(
                    "there is no curve {} in the trace (it has {n})",
                    i + 1
                ))
            }
        };
        let mut done = TraceEdited::default();
        // Mirror images first (of the curves as they are), then joins, then what goes.
        for (line, pairs) in &edit.symmetric {
            let along = (line[1] - line[0]).normalize_or_zero();
            if along == DVec2::ZERO {
                return Err("the mirror line needs two different points".into());
            }
            let mirror = |p: DVec2| {
                let d = p - line[0];
                line[0] + along * d.dot(along) * 2.0 - d
            };
            for &(a, b) in pairs {
                let (a, b) = (known(a)?, known(b)?);
                let (Some(from), Some(was)) = (shapes[a], shapes[b]) else {
                    continue;
                };
                let image = mapped(&from, mirror, 1.0);
                // (Mirror images already, nearly: their ends, or centres, lie together.)
                let size = from.bounds();
                let slack = (0.2 * (size.max - size.min).length()).max(2.0 * near);
                let together = match (ends(&image), ends(&was)) {
                    (Some([p, q]), Some([r, t])) => {
                        (p.distance(r).max(q.distance(t))).min(p.distance(t).max(q.distance(r)))
                    }
                    (None, None) => image.bounds().center().distance(was.bounds().center()),
                    _ => f64::INFINITY,
                };
                if a == b || together > slack {
                    return Err(format!(
                        "curves {} and {} aren't mirror images of each other about that line",
                        a + 1,
                        b + 1
                    ));
                }
                shapes[b] = Some(image);
                done.mirrored += 1;
            }
        }
        // Curves that a join made one of, by the place the one took: to keep any of them is
        // to keep it.
        let mut became: HashMap<usize, usize> = HashMap::new();
        let mut in_join = std::collections::BTreeSet::new();
        for set in &edit.join {
            let ids: Vec<usize> = set.iter().map(|i| known(*i)).collect::<Result<_, _>>()?;
            if ids.iter().any(|i| !in_join.insert(*i)) {
                return Err("a curve can be in one join".into());
            }
            let unique: std::collections::BTreeSet<usize> = ids.iter().copied().collect();
            if unique.len() < 2 || unique.len() != ids.len() {
                return Err("a join takes two or more different curves".into());
            }
            let Some(of) = ids
                .iter()
                .map(|i| shapes[*i])
                .collect::<Option<Vec<Shape>>>()
            else {
                return Err("a curve can be joined once".into());
            };
            let made = joined(&of, near)?;
            done.joined.push(made.len());
            if made.len() == of.len() {
                for (i, shape) in ids.iter().zip(made) {
                    shapes[*i] = Some(shape);
                }
            } else {
                // (One line of several: where the first was; the rest go.)
                for i in &ids {
                    shapes[*i] = None;
                    became.insert(*i, ids[0]);
                }
                shapes[ids[0]] = made.first().copied();
            }
        }
        let before = shapes.iter().flatten().count();
        for i in &edit.delete {
            let i = known(*i)?;
            if in_join.contains(&i) {
                return Err(format!(
                    "curve {} is both joined and deleted: do one, then the other in a call \
                     of its own",
                    i + 1
                ));
            }
            shapes[i] = None;
        }
        if let Some(only) = &edit.keep_only {
            let keep: std::collections::BTreeSet<usize> = (only.iter())
                .map(|i| known(*i).map(|i| became.get(&i).copied().unwrap_or(i)))
                .collect::<Result<_, _>>()?;
            for (i, shape) in shapes.iter_mut().enumerate() {
                if !keep.contains(&i) {
                    *shape = None;
                }
            }
        }
        done.deleted = before - shapes.iter().flatten().count();
        self.tracing
            .set_shapes(shapes.into_iter().flatten().collect());
        if let Some(preview) = &mut self.tracing.preview {
            preview.origin = TraceOrigin::Reviewed;
            preview.tracing = false;
        }
        Ok(done)
    }

    /// Keep a trace: its curves on the current layer, as a group called `name`, picked (to
    /// clean up: Delete, Join, Simplify, Mirror). Curves that end at the same place share a
    /// point. One undo step. Returns the curves.
    pub fn keep_trace(&mut self, name: &str, shapes: &[Shape]) -> Result<Vec<EntityId>, String> {
        if shapes.is_empty() {
            return Err("The trace found nothing to keep".into());
        }
        self.doc.begin();
        // Ends within a thousandth of a millimetre are one point.
        let mut points: HashMap<(i64, i64), EntityId> = HashMap::new();
        let mut shared = |doc: &mut drift_core::Document, p: DVec2| -> EntityId {
            let key = ((p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64);
            *points.entry(key).or_insert_with(|| doc.add_point(p))
        };
        let mut curves = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let made = match *shape {
                Shape::Line { a, b } => {
                    let (a, b) = (shared(&mut self.doc, a), shared(&mut self.doc, b));
                    (a != b).then(|| self.doc.add_line(a, b).ok()).flatten()
                }
                Shape::Circle { center, radius } => {
                    let c = self.doc.add_point(center);
                    self.doc.add_circle(c, radius).ok()
                }
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let c = self.doc.add_point(center);
                    let from = shared(&mut self.doc, center + DVec2::from_angle(start) * radius);
                    let to = shared(
                        &mut self.doc,
                        center + DVec2::from_angle(start + sweep) * radius,
                    );
                    self.doc.add_arc(c, from, to).ok()
                }
                Shape::Bezier { p } => {
                    let (a, b) = (shared(&mut self.doc, p[0]), shared(&mut self.doc, p[3]));
                    let (c1, c2) = (self.doc.add_point(p[1]), self.doc.add_point(p[2]));
                    self.doc.add_bezier(a, c1, c2, b).ok()
                }
                _ => None,
            };
            if let Some(id) = made {
                self.doc.set_style(id, LineKind::Solid);
                curves.push(id);
            }
        }
        if curves.is_empty() {
            self.doc.rollback();
            return Err("The trace found nothing to keep".into());
        }
        let group = drift_core::Group {
            name: name.to_owned(),
            members: curves.iter().copied().collect(),
        };
        let _ = self.doc.add_group(group);
        if !self.commit_import("Trace picture") {
            let why = self.out.notice.take();
            return Err(why.unwrap_or_else(|| "The trace couldn't be kept".into()));
        }
        self.selected_underlay = None;
        self.selection = curves.iter().copied().collect();
        Ok(curves)
    }

    /// Keep a trace as a block called `name`, one copy of it where the picture is, picked.
    /// One undo step.
    pub fn keep_trace_as_block(
        &mut self,
        name: &str,
        shapes: &[Shape],
    ) -> Result<drift_core::InstanceId, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the block a name".into());
        }
        if self.doc.blocks().any(|(_, b)| b.name == name) {
            return Err(format!("There is already a block called {name}"));
        }
        self.keep_trace(name, shapes)?;
        match self.make_block_at(name, None) {
            Ok(copy) => {
                self.history.squash_last(2, "Trace picture as a block");
                Ok(copy)
            }
            Err(e) => {
                // (The curves alone are not what was asked for: none of it stays.)
                self.undo();
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Document, EntityKind};

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// A white picture `w` × `h` with a black rectangle's outline (3 pixels wide) from
    /// (`x0`, `y0`) to (`x1`, `y1`), counted from the top-left as pixels are.
    fn boxed(w: u32, h: u32, [x0, y0, x1, y1]: [u32; 4]) -> Vec<u8> {
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let on_x = x + 1 >= x0 && x <= x1 + 1;
                let on_y = y + 1 >= y0 && y <= y1 + 1;
                let edge = (on_x && (y.abs_diff(y0) <= 1 || y.abs_diff(y1) <= 1))
                    || (on_y && (x.abs_diff(x0) <= 1 || x.abs_diff(x1) <= 1));
                if edge {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        rgba
    }

    fn placed(ed: &mut Editor, at: DVec2, width: f64) -> UnderlayId {
        // 200 × 100 pixels; the box from (40, 20) to (160, 80).
        let file = drift_io::picture::png_file(200, 100, &boxed(200, 100, [40, 20, 160, 80]), None);
        let picture = drift_io::picture::read_picture(&file).unwrap();
        ed.place_picture("box.png", picture, at, width).unwrap()
    }

    fn lines(shapes: &[Shape]) -> Vec<[DVec2; 2]> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Line { a, b } => Some([*a, *b]),
                _ => None,
            })
            .collect()
    }

    /// #982: a picture's trace lies where the picture is, at its size and turn.
    #[test]
    fn a_trace_lies_where_the_picture_is() {
        let mut ed = Editor::new(Document::new());
        // 400 wide, so 2 a pixel, its lower-left corner at (1000, 500).
        let id = placed(&mut ed, v(1000.0, 500.0), 400.0);
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let sides = lines(&shapes);
        assert_eq!((sides.len(), shapes.len()), (4, 4), "{shapes:?}");
        // The box's corners: pixels (40, 20) and (160, 80) from the top-left.
        for corner in [
            v(1080.0, 660.0),
            v(1320.0, 660.0),
            v(1320.0, 540.0),
            v(1080.0, 540.0),
        ] {
            let at = sides
                .iter()
                .flatten()
                .filter(|p| p.distance(corner) < 3.0)
                .count();
            assert_eq!(at, 2, "{corner}: {sides:?}");
        }
        // Turned a quarter about its corner and twice the size, the trace follows.
        ed.update_underlay(id, "test", |u| {
            u.angle = 90.0;
            u.scale = 2.0;
        });
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let sides = lines(&shapes);
        assert_eq!(sides.len(), 4, "{shapes:?}");
        // (A point (x, y) from the corner goes to (-2y, 2x).)
        for corner in [
            v(680.0, 660.0),
            v(680.0, 1140.0),
            v(920.0, 1140.0),
            v(920.0, 660.0),
        ] {
            let at = sides
                .iter()
                .flatten()
                .filter(|p| p.distance(corner) < 6.0)
                .count();
            assert_eq!(at, 2, "{corner}: {sides:?}");
        }
        // Cropped to its left half, the box's sides that reach into the hidden half are
        // left out.
        ed.update_underlay(id, "test", |u| {
            u.angle = 0.0;
            u.scale = 1.0;
        });
        ed.crop_underlay(id, Some((v(1000.0, 500.0), v(1200.0, 700.0))))
            .unwrap();
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        assert_eq!(lines(&shapes).len(), 1, "{shapes:?}");
    }

    /// #982: Keep adds the curves as a group, picked, in one undo step; kept as a block it
    /// is one copy of a block, in one undo step too.
    #[test]
    fn a_trace_is_kept_as_a_group_or_a_block_in_one_step() {
        let mut ed = Editor::new(Document::new());
        let id = placed(&mut ed, v(0.0, 0.0), 200.0);
        let shapes = ed.trace_picture(id, &TraceOptions::default()).unwrap();
        let before = ed.doc.iter().count();
        let curves = ed.keep_trace("box", &shapes).unwrap();
        assert_eq!(curves.len(), 4);
        // Four lines on four shared corners.
        let points = ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count();
        let lines = (ed.doc.iter())
            .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .count();
        assert_eq!((points, lines), (4, 4));
        assert_eq!(ed.selection.len(), 4);
        assert!(
            curves.iter().all(|c| ed.doc.group_of(*c).is_some()),
            "grouped"
        );
        assert!(ed.doc.underlay(id).is_some(), "the picture stays");
        assert!(ed.undo());
        assert_eq!(ed.doc.iter().count(), before);

        let copy = ed.keep_trace_as_block("Box", &shapes).unwrap();
        assert!(ed.doc.instance(copy).is_some());
        assert_eq!(ed.doc.blocks().count(), 1);
        assert!(ed.undo());
        assert_eq!(ed.doc.iter().count(), before);
        assert_eq!(ed.doc.blocks().count(), 0);
        // Nothing traced, nothing kept, and nothing changes.
        assert!(ed.keep_trace("none", &[]).is_err());
        assert_eq!(ed.doc.iter().count(), before);
    }
}
