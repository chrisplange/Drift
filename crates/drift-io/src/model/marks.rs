//! Views of a model at the drawing's own section and elevation marks. The model is in the
//! drawing's coordinates (as the file the Blender add-on writes is), so a mark says all there is
//! to say: the model is cut straight up through the mark's line, or through the place an
//! elevation mark stands at, and what is on the side it looks to is drawn. Nothing behind the
//! mark is.
//!
//! - **A jogged line** is cut stretch by stretch, each at its own depth, and joined
//!   ([`Stretch`]). Its corners are to be square: a line that turns otherwise has no one way it
//!   looks, and one that goes back on itself would draw something twice. Neither is drawn.
//! - **Past its ends** a section draws nothing: what the line doesn't pass isn't in it. An elevation
//!   mark has no ends, and sees all there is on its side, unless it has a range
//!   ([`MarkCut::range`]): then it ends as a section does, and sees no further than that.
//! - **The views keep their middle**, the same point of the model in all of them and from one
//!   update to the next, so their floors line up, and a wall that moved is the only thing to move.

use drift_core::{Bounds, DVec2, DVec3, MARK_SIDE, MarkCut, ModelSource, ModelView};

use super::matching::{self, Parts};
use super::project::Stretch;
use super::update::{alone, as_curve, curves, renamed};
use super::{
    Camera, Model, ModelFile, Options, Placed, Redrawn, RedrawnView, Side, Turn, ViewNow, hatched,
};

/// A way of a mark to draw, and what to call it when there is something to say of it.
#[derive(Clone, Debug, PartialEq)]
pub struct AtMark {
    pub name: String,
    pub cut: MarkCut,
}

/// What of a drawing's marks is to be drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    /// Where each view of the record is to be cut now, or why it stays as it is.
    pub views: Vec<Result<AtMark, String>>,
    /// The marks' ways that have no view.
    pub new: Vec<AtMark>,
}

/// A corner's stretches are square to each other within this (0.006°, as a sine): a cut that
/// slants no more is as good as straight.
const SQUARE: f64 = 1e-4;

/// Two views that look ways further apart than this (15°, as a cosine) have nothing in common:
/// a line of the one that is where the other had one is another line.
const ANOTHER_WAY: f64 = 0.966;

impl Model {
    /// The record of the views at marks of this model, before there are any.
    pub fn record_at_marks(&self, file: &ModelFile, unit_mm: f64) -> ModelSource {
        let (lo, hi) = self.mesh.bounds();
        let relative = file.place(None);
        ModelSource {
            file: file.name.clone(),
            hash: file.hash,
            relative,
            camera: String::new(),
            in_place: false,
            unit_mm,
            turn: Turn::NONE.axes(),
            middle: (lo + hi) * 0.5,
            off: DVec3::ZERO,
            size: (hi - lo) * unit_mm,
            first_angle: false,
            hidden: false,
            parts: self.named_parts(),
            left_out: Default::default(),
            hatches: Default::default(),
            views: Vec::new(),
            undrawn: Vec::new(),
        }
    }

    /// Draw the views of `old` again where `wanted` has them cut now, and those that are new.
    pub fn redraw_at_marks(
        &self,
        old: &ModelSource,
        file: &ModelFile,
        wanted: &Wanted,
    ) -> Result<Redrawn, String> {
        let options = Options {
            unit_mm: old.unit_mm,
            turn: Turn::from_axes(old.turn),
            hidden: false,
            left_out: old.left_out.clone(),
            hatches: old.hatches.clone(),
            sides: [Side::SectionFront].into(),
            ..Options::new("")
        };
        let shown = self.without(&options.left_out);
        if shown.mesh.triangles.is_empty() {
            return Err("all there is in it was left out of the drawing".into());
        }
        let mut posed = self.posed(&shown, &options)?;
        // (Where the views have the middle, whatever the model's own is now.)
        let from_middle = (posed.frame.middle - old.middle) * old.unit_mm;
        let by = options.turn.apply(from_middle) + posed.frame.off - old.off;
        posed.mesh = std::mem::take(&mut posed.mesh).mapped(|v| v + by);
        let near = (old.size.length().max(posed.across) * super::update::SAME_PLACE).max(1e-9);
        let relative = file.place(Some(old));
        let mut source = ModelSource {
            file: file.name.clone(),
            hash: file.hash,
            relative,
            size: posed.size,
            parts: self.named_parts(),
            views: Vec::new(),
            undrawn: Vec::new(),
            ..old.clone()
        };
        let parts = Parts::new(&old.parts, &source.parts);
        let flat = shown.flat_parts();
        let mut notes = Vec::new();
        let mut draw = |at: &AtMark, was: &ModelView| -> Result<ViewNow, String> {
            let (camera, cut) = looked(&at.cut, old)?;
            let drawn = posed.drawn(&camera, &cut, false);
            let boxes = drawn.shapes.iter().map(|(s, _)| s.bounds());
            let bounds = boxes.fold(Bounds::EMPTY, |mut all, b| {
                all.include(b.min);
                all.include(b.max);
                all
            });
            if bounds.is_empty() {
                return Err("there is nothing of the model where it looks".into());
            }
            // (A floor without a thickness is a line where it is cut, not a gap.)
            if drawn.open_of.iter().any(|p| !flat.contains(p)) {
                notes.push(format!(
                    "{}: the model has gaps where it is cut, so its hatch may be missing",
                    at.name
                ));
            }
            let placed = Placed {
                // (Only for the name of a view that isn't kept.)
                side: Side::SectionFront,
                hatches: hatched(&drawn.cut_of, &self.materials, &options.hatches),
                shapes: drawn.shapes,
                origins: drawn.origins,
                cut: drawn.cut,
                bounds,
            };
            let (doc, mut view) = alone(placed, was, 1.0, posed.size);
            view.mark = Some(at.cut.clone());
            let ways = was.mark.as_ref().map(|m| m.look.dot(at.cut.look));
            let of = if ways.is_none_or(|cos| cos < ANOTHER_WAY) {
                vec![None; was.curves.len()]
            } else {
                let shapes: Vec<_> = was.curves.iter().map(|c| c.shape).collect();
                let new: Vec<_> = view.curves.iter().map(as_curve).collect();
                matching::matched(&curves(was, &shapes), &new, &parts, near)
            };
            Ok(ViewNow { doc, view, of })
        };
        let views = old.views.iter().zip(&wanted.views).map(|(v, at)| {
            let now = at.as_ref().map_err(Clone::clone);
            RedrawnView {
                stays: renamed(v, &old.parts, &source.parts),
                now: now.and_then(|at| draw(at, v)),
            }
        });
        let views: Vec<RedrawnView> = views.collect();
        let mut new = Vec::new();
        let mut undrawn = Vec::new();
        for at in &wanted.new {
            match draw(at, &blank(&at.cut)) {
                Ok(now) => new.push(now),
                Err(why) => {
                    undrawn.push(format!("{}: no view of it was drawn: {why}", at.name));
                    source.undrawn.push(at.cut.clone());
                }
            }
        }
        notes.extend(undrawn);
        for (v, at) in views.iter().zip(&wanted.views) {
            if let (Err(_), Ok(at)) = (&v.now, at) {
                source.undrawn.push(at.cut.clone());
            }
        }
        Ok(Redrawn {
            source,
            views,
            new,
            near,
            scale: 1.0,
            notes,
        })
    }
}

/// A view there is none of yet.
fn blank(cut: &MarkCut) -> ModelView {
    ModelView {
        side: MARK_SIDE.into(),
        mark: Some(cut.clone()),
        at: DVec2::ZERO,
        scale: 1.0,
        bounds: Bounds::from_point(DVec2::ZERO),
        cut: None,
        view: None,
        curves: Vec::new(),
        hatches: Vec::new(),
    }
}

/// Where a mark has a model looked at from, and cut, from the middle its record keeps.
fn looked(cut: &MarkCut, source: &ModelSource) -> Result<(Camera, Vec<Stretch>), String> {
    let toward = -cut.look.extend(0.0);
    let camera = Camera {
        right: DVec3::Z.cross(toward),
        up: DVec3::Z,
        toward,
    };
    // (The model turned and at its size is where the drawing has it, but for the middle.)
    let turn = Turn::from_axes(source.turn);
    let middle = turn.apply(source.middle * source.unit_mm) + source.off;
    let place = |p: &DVec2| {
        let p = p.extend(0.0) - middle;
        DVec2::new(p.dot(camera.right), p.dot(toward))
    };
    let mut points: Vec<DVec2> = cut.line.iter().map(place).collect();
    // (Left to right.)
    if points
        .first()
        .zip(points.last())
        .is_some_and(|(a, b)| a.x > b.x)
    {
        points.reverse();
    }
    let mut cuts: Vec<Stretch> = Vec::new();
    for w in points.windows(2) {
        let (d, length) = (w[1] - w[0], w[0].distance(w[1]));
        if d.x.abs() <= length * SQUARE {
            // (A jog: what is on each side of it says where.)
            continue;
        }
        if d.y.abs() > length * SQUARE {
            return Err("its line has a corner that isn't square".into());
        }
        if d.x < 0.0 {
            return Err("its line goes back on itself".into());
        }
        let depth = (w[0].y + w[1].y) * 0.5;
        match cuts.last_mut() {
            Some(last) if last.depth == depth => {}
            Some(last) => {
                last.to = w[0].x;
                cuts.push(Stretch {
                    from: w[0].x,
                    to: f64::INFINITY,
                    ..Stretch::whole(depth)
                });
            }
            None => cuts.push(Stretch::whole(depth)),
        }
    }
    if let (Some(first), Some(last)) = (points.first(), points.last())
        && !cuts.is_empty()
    {
        let (from, to) = (first.x, last.x);
        cuts.insert(0, Stretch::nothing(f64::NEG_INFINITY, from));
        cuts.push(Stretch::nothing(to, f64::INFINITY));
        let end = cuts.len() - 2;
        (cuts[1].from, cuts[end].to) = (from, to);
    }
    if cuts.is_empty() {
        let at = points.first().ok_or("it stands nowhere")?;
        match cut.range {
            // (An elevation with a range ends as a section does, and sees no further.)
            Some(range) => {
                let (from, to) = (at.x + range.left, at.x + range.right);
                cuts.push(Stretch::nothing(f64::NEG_INFINITY, from));
                cuts.push(Stretch {
                    from,
                    to,
                    depth: at.y,
                    reach: range.depth,
                });
                cuts.push(Stretch::nothing(to, f64::INFINITY));
            }
            None => cuts.push(Stretch::whole(at.y)),
        }
    }
    Ok((camera, cuts))
}
