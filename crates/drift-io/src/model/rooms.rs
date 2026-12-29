//! Elevations of a room drawn from the plan itself (a prototype). The caller makes the room out
//! of flat faces standing up in the drawing's coordinates, each named for the thing it is of
//! ([`Face::part`]: `o3`, `o3/sash`, `i7/door 1`), and says where it is looked at from. The faces
//! are a 3D model, drawn with the same hidden lines as one from a file; it is never kept.
//!
//! What is different from a file's model is that every name lasts. So which line is which after the
//! plan has changed is told by whose edge it is and which side of that, never by where it is
//! ([`matched`]): three alike windows moved by just their spacing stay three windows.

use std::collections::{BTreeMap, HashMap};

use drift_core::{
    Bounds, CurveOrigin, DVec2, DVec3, MARK_SIDE, ModelCurve, ModelSource, ModelView, Shape,
};

use super::marks::AtMark;
use super::mesh::Mesh;
use super::parts::Names;
use super::project::draw_solids;
use super::update::{SAME_PLACE, alone, renamed};
use super::{Camera, Ink, Model, Of, Placed, Redrawn, RedrawnView, Side, Turn, ViewNow};

/// [`ModelSource::file`] of a record of a room's elevations: no file has this name.
pub const ROOM_FILE: &str = "<plan>";

/// Whether a record is of a room's elevations, and not of a model from a file.
pub fn is_room(source: &ModelSource) -> bool {
    source.file == ROOM_FILE
}

/// The thing a part's name says it is of: `i7` for `i7/door 1`.
pub fn thing_of(part: &str) -> &str {
    part.split('/').next().unwrap_or(part)
}

/// What the lines round the room are of.
const FLOOR: &str = "room/floor";
const CEILING: &str = "room/ceiling";
const LEFT: &str = "room/left";
const RIGHT: &str = "room/right";

/// A flat, four-sided face standing in the room, in the drawing's coordinates and z up.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub part: String,
    /// Round it.
    pub corners: [DVec3; 4],
    /// Faces of one lot that meet are one surface: where they go on flat there is no line
    /// between them. Those of others are apart, however close they are.
    pub lot: String,
}

/// One way a room is looked at.
#[derive(Clone, Debug, PartialEq)]
pub struct Elevation {
    pub at: AtMark,
    /// What is seen from there: only faces that look at the looker.
    pub faces: Vec<Face>,
    /// The points of the plan furthest to each side.
    pub reach: Vec<DVec2>,
    /// How high the ceiling is.
    pub height: f64,
}

/// Draw a room's elevations: those of its record again, or why one stays, and `new` ones. With no
/// record, `middle` is the place in the plan they are drawn about.
pub fn draw_room(
    old: Option<&ModelSource>,
    middle: DVec2,
    views: &[Result<Elevation, String>],
    new: &[Elevation],
) -> Result<Redrawn, String> {
    let blank = blank(middle);
    let old = old.unwrap_or(&blank);
    let all = || views.iter().flatten().chain(new);
    let size = all().map(Elevation::size).fold(DVec3::ZERO, DVec3::max);
    if size.min_element() <= 0.0 {
        return Err("the room has no size".into());
    }
    let mut out = drawn(old, old.middle, size, views, new)?;
    // The whole plan may have been moved: the elevations then are what they were.
    if let Some(by) = moved_whole(old, &out) {
        out = drawn(old, old.middle + by.extend(0.0), size, views, new)?;
    }
    Ok(out)
}

fn blank(middle: DVec2) -> ModelSource {
    ModelSource {
        file: ROOM_FILE.into(),
        hash: 0,
        relative: String::new(),
        unit_mm: 1.0,
        turn: Turn::NONE.axes(),
        middle: middle.extend(0.0),
        off: DVec3::ZERO,
        size: DVec3::ONE,
        first_angle: false,
        hidden: false,
        parts: Vec::new(),
        left_out: Default::default(),
        hatches: Default::default(),
        views: Vec::new(),
        undrawn: Vec::new(),
    }
}

fn drawn(
    old: &ModelSource,
    middle: DVec3,
    size: DVec3,
    views: &[Result<Elevation, String>],
    new: &[Elevation],
) -> Result<Redrawn, String> {
    let mut names = Names::default();
    let across = size.length();
    let near = old.size.length().max(across) * SAME_PLACE;
    let mut draw = |e: &Elevation, was: Option<&ModelView>| -> Result<ViewNow, String> {
        let (placed, camera_side) = e.placed(middle, across, &mut names)?;
        debug_assert_eq!(camera_side, e.at.cut.look);
        let empty = none(e);
        let (doc, mut view) = alone(placed, was.unwrap_or(&empty), 1.0, size);
        view.mark = Some(e.at.cut.clone());
        let of = match was {
            Some(was) => matched(&was.curves, &old.parts, &view.curves, &names.names, near),
            None => Vec::new(),
        };
        Ok(ViewNow { doc, view, of })
    };
    let now: Vec<Result<ViewNow, String>> = views
        .iter()
        .zip(&old.views)
        .map(|(e, was)| draw(e.as_ref().map_err(Clone::clone)?, Some(was)))
        .collect();
    let new: Vec<ViewNow> = new
        .iter()
        .map(|e| draw(e, None))
        .collect::<Result<_, _>>()?;
    let parts = names.names;
    let views = old.views.iter().zip(now).map(|(was, now)| RedrawnView {
        stays: renamed(was, &old.parts, &parts),
        now,
    });
    let views = views.collect();
    Ok(Redrawn {
        source: ModelSource {
            middle,
            size,
            parts,
            views: Vec::new(),
            undrawn: Vec::new(),
            ..old.clone()
        },
        views,
        new,
        near,
        scale: 1.0,
        notes: Vec::new(),
    })
}

/// A view there is none of yet.
fn none(e: &Elevation) -> ModelView {
    ModelView {
        side: MARK_SIDE.into(),
        mark: Some(e.at.cut.clone()),
        at: DVec2::ZERO,
        scale: 1.0,
        bounds: Bounds::from_point(DVec2::ZERO),
        cut: None,
        view: None,
        curves: Vec::new(),
        hatches: Vec::new(),
    }
}

impl Elevation {
    /// Where on the elevation each thing is, whatever stands before it, drawn about `middle`.
    pub fn things(&self, middle: DVec2) -> BTreeMap<String, Bounds> {
        let camera = self.camera();
        let mut out: BTreeMap<String, Bounds> = BTreeMap::new();
        for f in &self.faces {
            let own = out
                .entry(thing_of(&f.part).to_owned())
                .or_insert(Bounds::EMPTY);
            for p in f.corners {
                own.include(camera.flat(p - middle.extend(0.0)));
            }
        }
        out
    }

    fn camera(&self) -> Camera {
        let toward = -self.at.cut.look.extend(0.0);
        Camera {
            right: DVec3::Z.cross(toward),
            up: DVec3::Z,
            toward,
        }
    }

    /// How far across, deep and high it is.
    fn size(&self) -> DVec3 {
        let camera = self.camera();
        let span = |way: DVec3| {
            let all = self.reach.iter().map(|p| p.extend(0.0).dot(way));
            let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
            (hi - lo).max(0.0)
        };
        DVec3::new(span(camera.right), span(camera.toward), self.height)
    }

    /// Its lines, and the way it looks.
    fn placed(
        &self,
        middle: DVec3,
        across: f64,
        names: &mut Names,
    ) -> Result<(Placed, DVec2), String> {
        let camera = self.camera();
        let flat = |p: &DVec2| camera.flat(p.extend(0.0) - middle).x;
        let left = self.reach.iter().map(flat).fold(f64::INFINITY, f64::min);
        let right = self
            .reach
            .iter()
            .map(flat)
            .fold(f64::NEG_INFINITY, f64::max);
        let room = Bounds {
            min: DVec2::new(left, 0.0),
            max: DVec2::new(right, self.height),
        };
        if !(room.size().cmpgt(DVec2::ZERO).all() && room.min.is_finite() && room.max.is_finite()) {
            return Err("there is nothing of the room where it looks".into());
        }
        let near = across * SAME_PLACE;
        let model = self.model(middle, near);
        let of: Vec<u32> = model.parts.iter().map(|p| names.named(p)).collect();
        let parts = match model.part_of() {
            one if one.is_empty() => vec![0; model.mesh.triangles.len()],
            many => many,
        };
        let drawn = draw_solids(
            &model.mesh,
            &model.solids(),
            &parts,
            across,
            &camera,
            &[],
            false,
        );
        // The room's own outline is drawn round it all, whole, whatever stands against it.
        let on_edge = |s: &Shape| match *s {
            Shape::Line { a, b } => {
                let both = |v: fn(&DVec2) -> f64, at: f64| {
                    (v(&a) - at).abs() <= near && (v(&b) - at).abs() <= near
                };
                both(|p| p.x, room.min.x)
                    || both(|p| p.x, room.max.x)
                    || both(|p| p.y, room.min.y)
                    || both(|p| p.y, room.max.y)
            }
            _ => false,
        };
        let mut shapes = Vec::new();
        let mut origins = Vec::new();
        for ((shape, ink), origin) in drawn.shapes.into_iter().zip(drawn.origins) {
            if on_edge(&shape) {
                continue;
            }
            shapes.push((shape, ink));
            origins.push(CurveOrigin {
                parts: {
                    let mut parts: Vec<u32> =
                        origin.parts.iter().map(|p| of[*p as usize]).collect();
                    parts.sort_unstable();
                    parts
                },
                ..origin
            });
        }
        let corner = |x: f64, y: f64| DVec2::new(x, y);
        let (lo, hi) = (room.min, room.max);
        for (part, a, b) in [
            (FLOOR, corner(lo.x, lo.y), corner(hi.x, lo.y)),
            (RIGHT, corner(hi.x, lo.y), corner(hi.x, hi.y)),
            (CEILING, corner(hi.x, hi.y), corner(lo.x, hi.y)),
            (LEFT, corner(lo.x, hi.y), corner(lo.x, lo.y)),
        ] {
            shapes.push((Shape::Line { a, b }, Ink::Cut));
            origins.push(CurveOrigin {
                beside: CurveOrigin::LEFT,
                parts: vec![names.named(part)],
            });
        }
        let placed = Placed {
            // (Only for the name of a view that isn't kept.)
            side: Side::SectionFront,
            shapes,
            origins,
            cut: Vec::new(),
            hatches: Vec::new(),
            bounds: room,
        };
        Ok((placed, self.at.cut.look))
    }

    /// The faces as a mesh about `middle`.
    fn model(&self, middle: DVec3, near: f64) -> Model {
        let mut names = Names::default();
        let mut mesh = Mesh::default();
        let mut of = Vec::new();
        let mut there: HashMap<(&str, [i64; 3]), u32> = HashMap::new();
        for face in &self.faces {
            let part = names.named(&face.part);
            let corners = face.corners.map(|p| {
                let p = p - middle;
                let cell = (p / near).round();
                let cell = [cell.x as i64, cell.y as i64, cell.z as i64];
                *there.entry((&face.lot, cell)).or_insert_with(|| {
                    mesh.vertices.push(p);
                    mesh.vertices.len() as u32 - 1
                })
            });
            let [a, b, c, d] = corners;
            for t in [[a, b, c], [a, c, d]] {
                if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                    mesh.triangles.push(t);
                    of.push(Of {
                        part,
                        material: None,
                    });
                }
            }
        }
        Model::new(mesh, names.names, Vec::new(), of)
    }
}

/// Which way a straight line runs, and which side of it what it is an edge of is on, whichever
/// end it starts at. (Quarter degrees: lines that run otherwise are others.)
fn way(c: &ModelCurve) -> Option<(i32, u8)> {
    let Shape::Line { a, b } = c.shape else {
        return None;
    };
    let mut angle = (b - a).to_angle().to_degrees();
    let mut beside = c.origin.beside;
    // (From left to right, or up.)
    if !(-89.0..=91.0).contains(&angle) {
        angle -= 180.0 * angle.signum();
        beside = CurveOrigin::turned(beside);
    }
    Some(((angle * 4.0).round() as i32, beside))
}

fn middle_of(c: &ModelCurve) -> DVec2 {
    c.shape.bounds().center()
}

/// For each of `old`, which of `new` it is now: an edge of the same thing, on the same side of it.
/// Of several (a line parted by what stands before it), the ones that lie most alike on the thing.
pub(super) fn matched(
    old: &[ModelCurve],
    old_names: &[String],
    new: &[ModelCurve],
    new_names: &[String],
    near: f64,
) -> Vec<Option<usize>> {
    fn named<'a>(c: &'a ModelCurve, names: &'a [String]) -> impl Iterator<Item = &'a str> {
        let parts = c.origin.parts.iter();
        parts.filter_map(|p| names.get(*p as usize).map(String::as_str))
    }
    // Where each part is, by what is seen of it.
    fn places<'a>(all: &'a [ModelCurve], names: &'a [String]) -> BTreeMap<&'a str, Bounds> {
        let mut out: BTreeMap<&str, Bounds> = BTreeMap::new();
        for c in all {
            let b = c.shape.bounds();
            for part in named(c, names) {
                let own = out.entry(part).or_insert(Bounds::EMPTY);
                own.include(b.min);
                own.include(b.max);
            }
        }
        out
    }
    let (was, is) = (places(old, old_names), places(new, new_names));
    let went = |part: &str| -> DVec2 {
        match (was.get(part), is.get(part)) {
            (Some(a), Some(b)) => b.center() - a.center(),
            _ => DVec2::ZERO,
        }
    };
    let mut on: HashMap<&str, Vec<usize>> = HashMap::new();
    for (j, c) in new.iter().enumerate() {
        for part in named(c, new_names) {
            on.entry(part).or_default().push(j);
        }
    }
    let mut pairs: Vec<(usize, usize, bool, f64, usize, usize)> = Vec::new();
    for (i, a) in old.iter().enumerate() {
        let mut shared: BTreeMap<usize, (usize, f64)> = BTreeMap::new();
        for part in named(a, old_names) {
            for j in on.get(part).into_iter().flatten() {
                let off = (middle_of(&new[*j]) - middle_of(a) - went(part)).length();
                let s = shared.entry(*j).or_insert((0, f64::INFINITY));
                s.0 += 1;
                s.1 = s.1.min(off);
            }
        }
        for (j, (n, off)) in shared {
            let b = &new[j];
            let (Some((p, l)), Some((q, r))) = (way(a), way(b)) else {
                continue;
            };
            if p != q || a.ink != b.ink || (l & r == 0 && l != 0 && r != 0) {
                continue;
            }
            // (What one has that the other hasn't: a neighbour come or gone.)
            let apart = a.origin.parts.len() + b.origin.parts.len() - 2 * n;
            let off = if off <= near { 0.0 } else { off };
            pairs.push((usize::MAX - n, apart, l != r, off, i, j));
        }
    }
    pairs.sort_by(|a, b| {
        (a.0, a.1, a.2)
            .cmp(&(b.0, b.1, b.2))
            .then(a.3.total_cmp(&b.3))
            .then((a.4, a.5).cmp(&(b.4, b.5)))
    });
    let mut of = vec![None; old.len()];
    let mut taken = vec![false; new.len()];
    for (.., i, j) in pairs {
        if of[i].is_none() && !taken[j] {
            of[i] = Some(j);
            taken[j] = true;
        }
    }
    of
}

/// How far the room went, if all of it that is seen went that far: nothing if anything didn't.
fn moved_whole(old: &ModelSource, now: &Redrawn) -> Option<DVec2> {
    // By how much each view's upright lines went to the right: all alike, or none.
    let (mut xx, mut xy, mut yy, mut to) = (0.0, 0.0, 0.0, DVec2::ZERO);
    let mut any = false;
    for (was, v) in old.views.iter().zip(&now.views) {
        let Ok(v) = &v.now else { continue };
        let mut went = Vec::new();
        for (a, j) in was.curves.iter().zip(&v.of) {
            let Some(b) = j.map(|j| &v.view.curves[j]) else {
                continue;
            };
            let upright = way(a).is_some_and(|(angle, _)| angle == 360);
            if upright {
                went.push(middle_of(b).x - middle_of(a).x);
            }
        }
        went.sort_by(f64::total_cmp);
        let by = *went.get(went.len() / 2)?;
        let with = went.iter().filter(|d| (*d - by).abs() <= now.near);
        if with.count() * 10 < went.len() * 9 {
            return None;
        }
        any |= by.abs() > now.near;
        let look = v.view.mark.as_ref()?.look;
        let right = DVec2::new(look.y, -look.x);
        xx += right.x * right.x;
        xy += right.x * right.y;
        yy += right.y * right.y;
        to += right * by;
    }
    let size = xx * yy - xy * xy;
    // (All looking one way, or opposite ones: what is known is only how far to the side.)
    let by = if size > 1e-6 {
        DVec2::new(yy * to.x - xy * to.y, xx * to.y - xy * to.x) / size
    } else {
        to / (xx + yy).max(1.0)
    };
    (any && by.is_finite()).then_some(by)
}
