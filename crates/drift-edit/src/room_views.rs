//! Elevations of a room drawn from the plan, that follow it (a prototype).
//!
//! An elevation mark in a room is looked at each way it looks: the walls round it stood up to
//! their height, their doors and windows at their sills and heads, and whatever block in the room
//! says how high it is (a variable [`HEIGHT`], and [`ABOVE_FLOOR`] for one hung on the wall).
//! `drift_io::model::rooms` draws that as a 3D model, with hidden lines, and knows each line again
//! by the thing it is of. The views are kept as those of a model from a file are
//! ([`crate::model_views`]), so what is related to them, or measures them, follows.
//!
//! What was drawn on an elevation with no tie to it follows too
//! ([`Editor::follow_room_views`]): what is on a window or a cabinet, or close round it, goes with
//! it; the rest is on the wall and stays. What neither is sure of is left where it is and named.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use drift_core::openings::FamilyKind;
use drift_core::{
    Amount, Annotation, AnnotationId, Bounds, DVec2, Document, EntityId, EntityKind, Instance,
    InstanceId, MarkCut, ModelId, ModelSource, ModelView, OpeningId, Part, Shape, TextId, WallId,
};
use drift_geom::regions::Edge;
use drift_geom::rooms::{RoomEdge, RoomWalls};
use drift_geom::walls::{self, WallIn};
use drift_io::model::rooms::{Elevation, Face, draw_room, is_room, thing_of};
use drift_io::model::{AtMark, Redrawn, same_curve};

use crate::build::BuildObject;
use crate::editor::Editor;
use crate::library::cabinets;
use crate::model_marks::{mark_name, mark_of};
use crate::model_views::offset;

/// The block variables that say how high a copy stands, and how far over the floor it starts.
pub const HEIGHT: &str = "Height";
pub const ABOVE_FLOOR: &str = "AboveFloor";

/// How far one face is before another drawn on it (mm): a door before its cabinet.
const LAYER: f64 = 2.0;
/// Faces seen at less than this (the sine of about 1°) are edge-on.
const EDGE_ON: f64 = 0.02;
/// How far a counter stands out over its cabinet, and how thick it is.
const OVERHANG: f64 = 25.4;
const COUNTER: f64 = 38.1;
const TOE: f64 = 101.6;
/// How close round a window something is to be to be its own (a casing, a blind).
const ROUND: f64 = 250.0;
/// How close to a window that moved something is to be to need a look.
const BY: f64 = 50.0;
/// Ends this close are joined, to the eye.
const JOINED: f64 = 0.5;

/// What a line of an elevation is drawn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thing {
    Opening(OpeningId),
    Copy(InstanceId),
    Wall(WallId),
}

impl Thing {
    fn named(part: &str) -> Option<Thing> {
        let name = thing_of(part);
        let number = || name.get(1..)?.parse().ok();
        match name.chars().next()? {
            'o' => Some(Thing::Opening(OpeningId(number()?))),
            'i' => Some(Thing::Copy(InstanceId(number()?))),
            'w' => Some(Thing::Wall(WallId(number()?))),
            _ => None,
        }
    }
}

/// A height the plan doesn't say, that an elevation needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// How high the drawing's walls are.
    Walls,
    /// How far over the floor a window starts.
    Sill(OpeningId),
    /// How high an opening is.
    Opening(OpeningId),
}

/// What following an edit did to the elevations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomReport {
    /// Lines of the elevations that changed, came or went.
    pub lines: usize,
    /// Pieces of loose linework, text and the like that went along with what they are on.
    pub carried: usize,
    /// The curves of those left where they were that may want a look.
    pub look_at: BTreeSet<EntityId>,
    /// How many pieces those are, with texts and copies.
    pub to_look_at: usize,
    /// Lines of an elevation changed by hand that were put back.
    pub put_back: usize,
    /// What a dimension or a relation lost, and whatever else there is to say.
    pub lost: Vec<String>,
    pub notes: Vec<String>,
}

/// Where each thing is on each of a record's views, as they were last drawn.
pub(crate) type Places = BTreeMap<ModelId, Vec<BTreeMap<String, Bounds>>>;

// ----- The room, read out of the plan --------------------------------------------------------

/// The walls' faces round a room, ready to be looked at.
struct Plan<'a> {
    doc: &'a Document,
    walls: RoomWalls,
    made: Vec<WallIn>,
}

/// A piece of the room's outline: the room is on the side `into` points to.
struct Side {
    a: DVec2,
    b: DVec2,
    into: DVec2,
    of: Option<(WallId, u16, Part)>,
}

impl<'a> Plan<'a> {
    fn of(doc: &'a Document) -> Self {
        Self {
            doc,
            walls: RoomWalls::of(doc),
            made: walls::wall_inputs(doc).0,
        }
    }

    /// The outline of the room round `at`, in straight pieces, and whether a point is in it.
    fn sides(&self, at: DVec2) -> Option<(Vec<Side>, impl Fn(DVec2) -> bool + '_)> {
        let (region, of) = self.walls.outline_at(at)?;
        let loops = std::iter::once(&region.outer).chain(&region.holes);
        let mut out = Vec::new();
        for (l, of) in loops.zip(of) {
            for (edge, of) in l.edges.iter().zip(of) {
                let of = match of {
                    RoomEdge::Face(w, seg, part) => Some((w, seg, part)),
                    RoomEdge::Curve(_) => None,
                };
                for (a, b) in straight(edge) {
                    // (The room is on the left of its outline, and of its holes'.)
                    let Some(along) = (b - a).try_normalize() else {
                        continue;
                    };
                    let into = along.perp();
                    out.push(Side { a, b, into, of });
                }
            }
        }
        Some((out, move |p| region.contains(p)))
    }

    /// What is seen from a mark one way: the faces that look at it, before it.
    fn elevation(&self, at: AtMark) -> Result<Elevation, String> {
        let [from] = at.cut.line[..] else {
            return Err("it isn\u{2019}t an elevation".into());
        };
        let look = at.cut.look;
        let (sides, within) = self
            .sides(from)
            .ok_or("there are no walls all round its mark")?;
        let ahead = |p: DVec2| (p - from).dot(look);
        // The part of a straight piece that is before the mark.
        let before = |a: DVec2, b: DVec2| -> Option<(DVec2, DVec2)> {
            let (p, q) = (ahead(a), ahead(b));
            let at = |t: f64| a.lerp(b, t);
            match (p >= 0.0, q >= 0.0) {
                (true, true) => Some((a, b)),
                (false, false) => None,
                (true, false) => Some((a, at(p / (p - q)))),
                (false, true) => Some((at(p / (p - q)), b)),
            }
        };
        let faces_us = |normal: DVec2| normal.dot(look) < -EDGE_ON;
        let mut faces: Vec<Face> = Vec::new();
        let mut reach: Vec<DVec2> = Vec::new();
        let mut ceiling: f64 = 0.0;
        let mut upright = |part: String, lot: &str, a: DVec2, b: DVec2, (z0, z1): (f64, f64)| {
            if let Some((a, b)) = before(a, b).filter(|_| z1 > z0) {
                faces.push(Face {
                    part,
                    corners: [a.extend(z0), b.extend(z0), b.extend(z1), a.extend(z1)],
                    lot: lot.to_owned(),
                });
            }
        };
        for s in &sides {
            let Some((a, b)) = before(s.a, s.b) else {
                continue;
            };
            reach.extend([a, b]);
            let own = s.of.and_then(|(w, ..)| self.doc.wall(w));
            let height = own.map_or_else(
                || self.doc.wall_height().map(|h| h.value),
                |w| self.doc.height_of(w),
            );
            let height = height.ok_or("how high the walls are isn\u{2019}t said")?;
            ceiling = ceiling.max(height);
            if !faces_us(s.into) {
                continue;
            }
            let part = match s.of {
                Some((w, seg, part)) => {
                    let side = if part == Part::Left { "left" } else { "right" };
                    format!("{w}/{seg} {side}")
                }
                None => "room/line".into(),
            };
            upright(part, "walls", s.a, s.b, (0.0, height));
        }
        for (id, o) in self.doc.openings() {
            let Some(wall) = self.made.iter().find(|w| w.id == o.wall) else {
                continue;
            };
            let Some(seg) = wall.segs.get(usize::from(o.seg)) else {
                continue;
            };
            let (u0, u1) = o.span_on(seg.length());
            for (part, off) in [(Part::Left, wall.offsets.0), (Part::Right, wall.offsets.1)] {
                let on = |u: f64| seg.at(u) + seg.tangent(u).perp() * off;
                let (a, b) = (on(u0), on(u1));
                let middle = a.midpoint(b);
                // The piece of the room's outline it is in.
                let Some(side) = sides.iter().find(|s| {
                    let along = (s.b - s.a).normalize_or_zero();
                    let t = (middle - s.a).dot(along);
                    s.of == Some((o.wall, o.seg, part)) && (0.0..=s.a.distance(s.b)).contains(&t)
                }) else {
                    continue;
                };
                if !faces_us(side.into) || before(a, b).is_none() {
                    continue;
                }
                let sill = o
                    .sill_height()
                    .ok_or("a window\u{2019}s sill height isn\u{2019}t said")?;
                let head = o
                    .head_height()
                    .ok_or("an opening\u{2019}s height isn\u{2019}t said")?;
                for f in opening_fronts(id, o.kind(), o.family().map_or("", |f| f.id)) {
                    let by = side.into * LAYER * f64::from(f.layer);
                    let (width, height) = (a.distance(b), head - sill);
                    let along = (b - a) / width;
                    let [x0, x1, z0, z1] = f.within(width, height);
                    upright(
                        f.part.clone(),
                        &f.part,
                        a + along * x0 + by,
                        a + along * x1 + by,
                        (sill + z0, sill + z1),
                    );
                }
            }
        }
        for (id, i) in self.doc.instances() {
            let Some(s) = Standing::of(self.doc, i) else {
                continue;
            };
            if !within(i.apply(s.body.center())) {
                continue;
            }
            for f in s.fronts(id) {
                let (a, b) = (i.apply(f.a), i.apply(f.b));
                // (Which way it looks: a mirrored copy's run the other way round.)
                let out = (i.apply(f.a + f.out) - a).normalize_or_zero();
                if faces_us(out) {
                    upright(f.part, &f.lot, a, b, f.z);
                }
            }
        }
        if ceiling <= 0.0 {
            return Err("there is nothing of the room where it looks".into());
        }
        Ok(Elevation {
            at,
            faces,
            reach,
            height: ceiling,
        })
    }
}

/// An edge in straight pieces, an arc's no more than 7.5° each.
fn straight(edge: &Edge) -> Vec<(DVec2, DVec2)> {
    match *edge {
        Edge::Line { a, b } => vec![(a, b)],
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let n = (sweep.abs().to_degrees() / 7.5).ceil().max(1.0) as usize;
            let at =
                |k: usize| center + DVec2::from_angle(start + sweep * k as f64 / n as f64) * radius;
            (0..n).map(|k| (at(k), at(k + 1))).collect()
        }
    }
}

/// Something drawn on the front of an opening: how much of each side of it is left free (mm; as
/// a share of its width or height, past 1).
struct Front {
    part: String,
    layer: u8,
    /// Across, from one side to the other, as shares of it; and up.
    x: [f64; 2],
    z: [f64; 2],
    /// What is left free round it.
    inset: f64,
    /// Down to the floor.
    foot: bool,
}

impl Front {
    fn within(&self, width: f64, height: f64) -> [f64; 4] {
        let inset = self.inset.min(width / 8.0).min(height / 8.0);
        let low = if self.foot { 0.0 } else { inset };
        [
            self.x[0] * width + inset,
            self.x[1] * width - inset,
            self.z[0] * height + low,
            self.z[1] * height - inset,
        ]
    }
}

fn opening_fronts(id: OpeningId, kind: FamilyKind, family: &str) -> Vec<Front> {
    let whole = Front {
        part: id.to_string(),
        layer: 1,
        x: [0.0, 1.0],
        z: [0.0, 1.0],
        inset: 0.0,
        foot: false,
    };
    let leaves = |what: &str, across: usize, up: usize, inset: f64, foot: bool| {
        let share = |k: usize, n: usize| [k as f64 / n as f64, (k + 1) as f64 / n as f64];
        (0..up)
            .flat_map(|j| (0..across).map(move |k| (j, k)))
            .map(|(j, k)| Front {
                part: format!("{id}/{what} {}", j * across + k + 1),
                layer: 2,
                x: share(k, across),
                z: share(j, up),
                inset,
                foot,
            })
            .collect::<Vec<_>>()
    };
    let two = ["double", "french", "bypass", "bifold", "pair", "slider"]
        .iter()
        .any(|w| family.contains(w) && !family.contains("hung"));
    let across = if two { 2 } else { 1 };
    let mut out = vec![whole];
    match kind {
        FamilyKind::Door => out.extend(leaves("leaf", across, 1, 20.0, true)),
        FamilyKind::Window if family.contains("hung") => {
            out.extend(leaves("sash", 1, 2, 45.0, false));
        }
        FamilyKind::Window => out.extend(leaves("sash", across, 1, 45.0, false)),
        FamilyKind::Opening => {}
    }
    out
}

// ----- What stands in a room -----------------------------------------------------------------

/// A copy of a block that says how high it stands.
struct Standing<'a> {
    name: &'a str,
    /// In the block's own coordinates: its back is at the top, its front at the bottom.
    body: Bounds,
    foot: f64,
    height: f64,
}

/// An upright face of what a copy stands for, in its block's coordinates.
struct Upright {
    part: String,
    lot: String,
    a: DVec2,
    b: DVec2,
    out: DVec2,
    z: (f64, f64),
}

impl<'a> Standing<'a> {
    fn of(doc: &'a Document, i: &Instance) -> Option<Self> {
        let block = doc.block(i.block)?;
        let mut sketch = block.sketch.as_ref()?.sketch_copy();
        let height = sketch.variable_named(HEIGHT)?;
        let foot = sketch.variable_named(ABOVE_FLOOR);
        for (id, text) in block.values_of(i.set) {
            let _ = sketch.set_variable_expr(id, &text);
        }
        let eval = drift_core::params::evaluate(&sketch);
        let value = |id| eval.value(&sketch, id)?.ok();
        let height = value(height).filter(|h| *h > 0.0)?;
        let foot = foot.and_then(value).unwrap_or(0.0).max(0.0);
        let body = cabinets::body(block, i.set);
        (!body.is_empty()).then_some(Self {
            name: &block.name,
            body,
            foot,
            height,
        })
    }

    fn fronts(&self, id: InstanceId) -> Vec<Upright> {
        let Bounds { min: lo, max: hi } = self.body;
        let (bottom, top) = (self.foot, self.foot + self.height);
        let is = |family: &str| self.name.starts_with(family);
        let counter = is("Base Cabinet") || is("Sink Base") || is("Dishwasher");
        let body_top = if counter { top - COUNTER } else { top };
        let mut out = Vec::new();
        let mut boxed = |part: &str, lot: String, lo: DVec2, hi: DVec2, z: (f64, f64)| {
            let v = DVec2::new;
            for (a, b, way) in [
                (v(lo.x, lo.y), v(hi.x, lo.y), v(0.0, -1.0)),
                (v(hi.x, lo.y), v(hi.x, hi.y), v(1.0, 0.0)),
                (v(hi.x, hi.y), v(lo.x, hi.y), v(0.0, 1.0)),
                (v(lo.x, hi.y), v(lo.x, lo.y), v(-1.0, 0.0)),
            ] {
                out.push(Upright {
                    part: format!("{id}{part}"),
                    lot: lot.clone(),
                    a,
                    b,
                    out: way,
                    z,
                });
            }
        };
        boxed("", id.to_string(), lo, hi, (bottom, body_top));
        if counter {
            // (Counters side by side are one.)
            let front = DVec2::new(lo.x, lo.y - OVERHANG);
            boxed("/counter", "counter".into(), front, hi, (body_top, top));
        }
        // What is drawn on its front: from side to side and from foot to top, as shares.
        let two = self.name.contains("Double") || self.name.contains("French");
        let leaves: &[f64] = if two { &[0.0, 0.5, 1.0] } else { &[0.0, 1.0] };
        let mut panels: Vec<(String, [f64; 2], [f64; 2])> = Vec::new();
        let mut doors = |z: [f64; 2]| {
            for (k, w) in leaves.windows(2).enumerate() {
                panels.push((format!("door {}", k + 1), [w[0], w[1]], z));
            }
        };
        let tall = body_top - bottom;
        let toe = (TOE / tall).min(0.5);
        if is("Base Cabinet") || is("Sink Base") || is("Tall Cabinet") {
            doors([toe, 1.0]);
        } else if is("Wall Cabinet") {
            doors([0.0, 1.0]);
        } else if is("Refrigerator") {
            doors(if two { [0.36, 1.0] } else { [0.0, 0.68] });
            let rest = if two { [0.0, 0.36] } else { [0.68, 1.0] };
            panels.push(("freezer".into(), [0.0, 1.0], rest));
        } else if is("Dishwasher") {
            panels.push(("door".into(), [0.0, 1.0], [toe, 0.86]));
            panels.push(("controls".into(), [0.0, 1.0], [0.86, 1.0]));
        } else if is("Range") {
            panels.push(("drawer".into(), [0.0, 1.0], [0.0, 0.2]));
            panels.push(("oven".into(), [0.0, 1.0], [0.2, 0.86]));
            panels.push(("window".into(), [0.18, 0.82], [0.38, 0.68]));
            panels.push(("controls".into(), [0.0, 1.0], [0.86, 1.0]));
        }
        let front = lo.y - LAYER;
        for (what, x, z) in panels {
            let x = x.map(|t| lo.x + t * (hi.x - lo.x));
            let z = z.map(|t| bottom + t * tall);
            out.push(Upright {
                part: format!("{id}/{what}"),
                lot: format!("{id}/{what}"),
                a: DVec2::new(x[0], front),
                b: DVec2::new(x[1], front),
                out: DVec2::new(0.0, -1.0),
                z: (z[0], z[1]),
            });
        }
        out
    }
}

// ----- Making them, and following the plan ---------------------------------------------------

impl Editor {
    /// The records of rooms' elevations.
    fn room_records(&self) -> Vec<ModelId> {
        let rooms = self.doc.models().filter(|(_, m)| is_room(m));
        rooms.map(|(id, _)| id).collect()
    }

    /// Whether the drawing has elevations drawn from its plan.
    pub fn has_room_views(&self) -> bool {
        self.doc.models().any(|(_, m)| is_room(m))
    }

    /// The heights the room round `at` needs for its elevations that the plan doesn't say; an
    /// error if there is no room there.
    pub fn room_heights_missing(&self, at: DVec2) -> Result<Vec<Missing>, String> {
        let plan = Plan::of(&self.doc);
        let (sides, _) = plan.sides(at).ok_or(NO_ROOM)?;
        let mut out = Vec::new();
        let walls: BTreeSet<WallId> = sides.iter().filter_map(|s| Some(s.of?.0)).collect();
        let unsaid = |w: &WallId| {
            let wall = self.doc.wall(*w);
            wall.is_some_and(|w| self.doc.height_of(w).is_none())
        };
        if walls.iter().any(unsaid) {
            out.push(Missing::Walls);
        }
        for (id, o) in self.doc.openings() {
            let on = |s: &Side| matches!(s.of, Some((w, seg, _)) if (w, seg) == (o.wall, o.seg));
            if !sides.iter().any(on) {
                continue;
            }
            if o.sill_height().is_none() {
                out.push(Missing::Sill(id));
            }
            if o.height <= 0.0 {
                out.push(Missing::Opening(id));
            }
        }
        Ok(out)
    }

    /// Say the heights asked for by [`room_heights_missing`](Self::room_heights_missing), in one
    /// step.
    pub fn say_room_heights(&mut self, said: &[(Missing, f64)]) -> bool {
        self.doc.begin();
        for (what, value) in said {
            let done = match what {
                Missing::Walls => self.doc.set_wall_height(Some(Amount::from(*value))),
                Missing::Sill(id) | Missing::Opening(id) => {
                    let Some(mut o) = self.doc.opening(*id).cloned() else {
                        continue;
                    };
                    match what {
                        Missing::Sill(_) => o.sill = Some(Amount::from(*value)),
                        _ => o.height = *value,
                    }
                    self.doc.set_opening(*id, o)
                }
            };
            if done.is_err() {
                self.doc.rollback();
                self.sync();
                return false;
            }
        }
        self.commit("Heights")
    }

    /// Draw the elevations of the room round `at`, all four ways: puts a mark there, unless
    /// `mark` is one that stands in it. One step.
    pub fn make_room_views(
        &mut self,
        at: DVec2,
        mark: Option<AnnotationId>,
    ) -> Result<RoomReport, String> {
        let recorded = self.history.recorded();
        let mark = match mark {
            Some(id) => id,
            None => {
                let mut labels: Vec<String> = Vec::new();
                let mut trial = self.doc.clone();
                let mut arms = Vec::new();
                let ways = [90.0, 0.0, 270.0, 180.0];
                for angle in ways {
                    // (Each label the next one free, with those before it taken.)
                    let label = crate::labels::next_mark_label(&trial, false);
                    let one = elevation_mark(at, angle, label.clone(), Vec::new());
                    trial.begin();
                    let _ = trial.add_annotation(one);
                    trial.commit("");
                    labels.push(label.clone());
                    arms.push(drift_core::Arm {
                        angle,
                        label,
                        sheet: String::new(),
                        view: None,
                        port: None,
                    });
                }
                arms.remove(0);
                self.doc.begin();
                let mark = elevation_mark(at, ways[0], labels.swap_remove(0), arms);
                let made = self.doc.add_annotation(mark).map_err(|e| e.to_string());
                match made {
                    Ok(id) => {
                        self.commit("Room elevations");
                        id
                    }
                    Err(e) => {
                        self.doc.rollback();
                        self.sync();
                        return Err(e);
                    }
                }
            }
        };
        let done = self.draw_new_room_views(mark, at);
        match &done {
            Ok(_) => self.join_steps(recorded, false),
            Err(_) => {
                // (Nor is the mark kept.)
                if self.history.recorded() > recorded {
                    self.history.undo(&mut self.doc);
                    self.history.forget_redo();
                    self.sync();
                }
            }
        }
        done
    }

    fn draw_new_room_views(&mut self, mark: AnnotationId, at: DVec2) -> Result<RoomReport, String> {
        let a = self.doc.annotation(mark).ok_or("the mark is gone")?.clone();
        let free: Vec<bool> = a
            .links()
            .iter()
            .map(|(v, _)| v.is_none_or(|v| self.doc.view(v).is_none()))
            .collect();
        let ways = MarkCut::of(mark, &a).into_iter().enumerate();
        let ways: Vec<AtMark> = ways
            .filter(|(k, _)| free.get(*k).copied().unwrap_or(false))
            .map(|(k, cut)| AtMark {
                name: mark_name(&a, k),
                cut,
            })
            .collect();
        if ways.is_empty() {
            return Err("each way the mark looks has a view already".into());
        }
        let plan = Plan::of(&self.doc);
        let mut new = Vec::new();
        for way in ways {
            new.push(plan.elevation(way)?);
        }
        let mut to = draw_room(None, at, &[], &new)?;
        let source = to.source.clone();
        self.set_out(&source, &mut to.new);
        let done = self.put_model_views(None, &to)?;
        let mut report = RoomReport {
            lines: done.added,
            notes: done.notes,
            ..Default::default()
        };
        let unsaid = self.without_height(at);
        if unsaid > 0 {
            report.notes.push(format!(
                "{unsaid} in the room not drawn: {} no height (a block value called {HEIGHT})",
                if unsaid == 1 { "it says" } else { "they say" }
            ));
        }
        // (What is where, for the next edit to go by.)
        self.follow_room_views();
        Ok(report)
    }

    /// How many copies are in the room that don't say how high they stand.
    fn without_height(&self, at: DVec2) -> usize {
        let plan = Plan::of(&self.doc);
        let Some((_, within)) = plan.sides(at) else {
            return 0;
        };
        let all = self.doc.instances();
        all.filter(|(_, i)| {
            let own = self.doc.block(i.block).map(|b| cabinets::body(b, i.set));
            own.is_some_and(|b| within(i.apply(b.center()))) && Standing::of(&self.doc, i).is_none()
        })
        .count()
    }

    /// Make the steps recorded since there were `recorded` one, or with `into_last` part of the
    /// step before them.
    fn join_steps(&mut self, recorded: u64, into_last: bool) {
        let n = self.history.recorded().saturating_sub(recorded) as usize;
        let mut steps: Vec<_> = (0..n).filter_map(|_| self.history.take_last()).collect();
        if !into_last && let Some(first) = steps.pop() {
            self.history.put_back(first);
        }
        for tx in steps.into_iter().rev() {
            self.history.merge_into_last(tx);
        }
    }

    /// Draw the rooms' elevations again where the plan has changed, as part of the last step (the
    /// edit that changed it), and take along what was drawn on them. None if they are as the plan
    /// has them.
    pub fn follow_room_views(&mut self) -> Option<RoomReport> {
        if self.doc.in_transaction() || self.areas.pending.is_some() {
            return None;
        }
        let ids = self.room_records();
        if ids.is_empty() {
            self.room_places.clear();
            return None;
        }
        self.room_places.retain(|id, _| ids.contains(id));
        let recorded = self.history.recorded();
        let mut report = RoomReport::default();
        for id in ids {
            self.follow_room(id, &mut report);
        }
        let changed = self.history.recorded() > recorded;
        if changed {
            self.join_steps(recorded, true);
        }
        (changed || !report.notes.is_empty()).then_some(report)
    }

    fn follow_room(&mut self, id: ModelId, report: &mut RoomReport) {
        let Some(source) = self.doc.model(id).cloned() else {
            return;
        };
        let views: Vec<Result<Elevation, String>> = {
            let plan = Plan::of(&self.doc);
            let view = |v: &ModelView| -> Result<Elevation, String> {
                let (mark, arm) = mark_of(&self.doc, v)?;
                let a = self.doc.annotation(mark).ok_or("its mark is gone")?;
                let cut = MarkCut::of(mark, a).into_iter().nth(arm);
                plan.elevation(AtMark {
                    name: mark_name(a, arm),
                    cut: cut.ok_or("its mark is gone")?,
                })
            };
            source.views.iter().map(view).collect()
        };
        if views.iter().all(Result::is_err) {
            return;
        }
        let middle = source.middle.truncate();
        let to = match draw_room(Some(&source), middle, &views, &[]) {
            Ok(to) => to,
            Err(why) => {
                report.notes.push(why);
                return;
            }
        };
        let now = to.source.middle.truncate();
        let places: Vec<BTreeMap<String, Bounds>> = views
            .iter()
            .map(|v| {
                v.as_ref()
                    .map_or_else(|_| BTreeMap::new(), |e| e.things(now))
            })
            .collect();
        let was = self
            .room_places
            .insert(id, places.clone())
            .filter(|w| w.len() == places.len());
        report.put_back += self.put_back_by_hand(&source, to.near);
        if is_as_drawn(&self.doc, &source, &to) {
            return;
        }
        // (Nothing here is the user's to undo by itself: undone, the plan and these go together.)
        let loose = match &was {
            Some(was) => self.loose_on(&source, was, &places, &to),
            None => Vec::new(),
        };
        match self.put_model_views(Some(id), &to) {
            Ok(done) => {
                report.lines += done.changed + done.added + done.gone;
                report.lost.extend(done.lost);
                report.notes.extend(done.notes);
                self.carry(loose, report);
            }
            Err(why) => report
                .notes
                .push(format!("The elevations stay as they were: {why}")),
        }
    }

    /// Put the lines of the elevations that were changed by hand back: they are the plan's.
    /// Returns how many.
    fn put_back_by_hand(&mut self, source: &ModelSource, near: f64) -> usize {
        let mut wrong: Vec<([EntityId; 2], DVec2, DVec2)> = Vec::new();
        for v in &source.views {
            let Ok(by) = offset(&self.doc, v, near) else {
                continue;
            };
            let at = v.at + by;
            for c in &v.curves {
                let (Some(id), Shape::Line { a, b }) = (c.id, c.shape) else {
                    continue;
                };
                let Some(shape) = self.doc.shape(id) else {
                    continue;
                };
                let own = Shape::Line {
                    a: a + at,
                    b: b + at,
                };
                if same_curve(&own, &shape, near) {
                    continue;
                }
                if let Some(ends) = self.doc.get(id).and_then(|e| e.kind.ends()) {
                    let turned = matches!(shape, Shape::Line { a: p, b: q }
                        if (q - p).dot(b - a) < 0.0);
                    let (a, b) = if turned { (b, a) } else { (a, b) };
                    wrong.push((ends, a + at, b + at));
                }
            }
        }
        if wrong.is_empty() {
            return 0;
        }
        self.doc.begin();
        for ([p, q], a, b) in &wrong {
            let _ = self.doc.set_point(*p, *a);
            let _ = self.doc.set_point(*q, *b);
        }
        if self.commit("Elevations") {
            wrong.len()
        } else {
            0
        }
    }

    /// What a curve of an elevation is drawn from.
    pub fn drawn_from(&self, id: EntityId) -> Option<Thing> {
        for (_, m) in self.doc.models().filter(|(_, m)| is_room(m)) {
            let Some(c) = m.curves().find(|c| c.id == Some(id)) else {
                continue;
            };
            let names = c.origin.parts.iter();
            let things = names.filter_map(|p| Thing::named(m.parts.get(*p as usize)?));
            // (Of a window's sash and the wall it is in, the window; of two cabinets, the first.)
            return things.min();
        }
        None
    }

    /// The thing of the plan seen at `p` on one of its elevations, if `p` is on one.
    pub fn plan_thing_at(&self, p: DVec2) -> Option<Thing> {
        for (id, m) in self.doc.models().filter(|(_, m)| is_room(m)) {
            for (v, places) in m.views.iter().zip(self.room_places.get(&id)?) {
                let p = p - v.at;
                let on = places
                    .iter()
                    .filter(|(name, b)| is_in(b, p) && !name.starts_with('w'))
                    .min_by(|(_, a), (_, b)| {
                        let area = |b: &Bounds| b.size().element_product();
                        area(a).total_cmp(&area(b))
                    });
                if let Some(thing) = on.and_then(|(name, _)| Thing::named(name)) {
                    return Some(thing);
                }
            }
        }
        None
    }

    /// Pick what an elevation's line is drawn from, in the plan.
    pub fn pick_thing(&mut self, thing: Thing) {
        self.selection.clear();
        self.selected_midpoints.clear();
        self.selected_fills.clear();
        self.selected_instances.clear();
        self.selected_texts.clear();
        self.annotation_picks.clear();
        self.selected_annotation = None;
        self.selected_room = None;
        match thing {
            Thing::Opening(o) => self.selection = self.build_picks(BuildObject::Opening(o)),
            Thing::Copy(i) => {
                self.selected_instances.insert(i);
            }
            Thing::Wall(w) => self.selection = self.build_picks(BuildObject::Wall(w)),
        }
    }
}

const NO_ROOM: &str = "There are no walls all round it: elevations are of a closed room";

fn elevation_mark(at: DVec2, angle: f64, label: String, more: Vec<drift_core::Arm>) -> Annotation {
    Annotation::Elevation {
        set: Default::default(),
        at,
        angle,
        label,
        sheet: String::new(),
        view: None,
        more,
    }
}

/// Whether the views are already as the plan has them.
fn is_as_drawn(doc: &Document, was: &ModelSource, to: &Redrawn) -> bool {
    was.middle.distance(to.source.middle) <= to.near
        && was.views.iter().zip(&to.views).all(|(v, now)| {
            let Ok(now) = &now.now else { return true };
            let same = v.curves.iter().zip(&now.of).all(|(c, j)| {
                let gone = c.id.is_none_or(|id| !doc.contains(id));
                j.is_some_and(|j| {
                    let n = &now.view.curves[j];
                    same_curve(&c.shape, &n.shape, to.near) && c.ink == n.ink
                }) || (gone && j.is_none())
            });
            same && now.of.iter().flatten().count() == now.view.curves.len()
        })
}

// ----- What was drawn on them ----------------------------------------------------------------

/// Something drawn on an elevation with no tie to it: curves joined to each other, a text, a
/// note or a copy of a block.
#[derive(Clone, Debug)]
struct Loose {
    curves: Vec<EntityId>,
    text: Option<TextId>,
    note: Option<AnnotationId>,
    copy: Option<InstanceId>,
    /// Where it is on the elevation.
    bounds: Bounds,
    /// How far it is to go, if what it is on went anywhere.
    by: Option<DVec2>,
    /// It is left as it is, and may be wrong.
    look: bool,
}

impl Loose {
    fn new(bounds: Bounds) -> Self {
        Self {
            curves: Vec::new(),
            text: None,
            note: None,
            copy: None,
            bounds,
            by: None,
            look: false,
        }
    }
}

fn is_in(b: &Bounds, p: DVec2) -> bool {
    p.cmpge(b.min).all() && p.cmple(b.max).all()
}

impl Editor {
    /// What is loose on a record's views, and what is to become of it where each thing `was`
    /// there and `is` here.
    fn loose_on(
        &self,
        source: &ModelSource,
        was: &[BTreeMap<String, Bounds>],
        is: &[BTreeMap<String, Bounds>],
        to: &Redrawn,
    ) -> Vec<Loose> {
        let (doc, near) = (&self.doc, to.near);
        let pieces = self.loose_pieces();
        let mut out = Vec::new();
        for (k, v) in source.views.iter().enumerate() {
            let Some(Ok(now)) = to.views.get(k).map(|v| &v.now) else {
                continue;
            };
            let went = Went {
                was: (&was[k], v.bounds),
                is: (&is[k], now.view.bounds),
                near,
            };
            let at = v.at + offset(doc, v, near).unwrap_or(DVec2::ZERO);
            let room = v.bounds.size().max_element() * drift_io::model::VIEW_MARGIN;
            let around = Bounds {
                min: v.bounds.min - room,
                max: v.bounds.max + room,
            };
            for piece in &pieces {
                let mut piece = piece.clone();
                piece.bounds.min -= at;
                piece.bounds.max -= at;
                if is_in(&around, piece.bounds.center()) {
                    went.settle(&mut piece);
                    out.push(piece);
                }
            }
        }
        out
    }

    /// Everything in the model that is tied to no elevation and no wall, piece by piece.
    fn loose_pieces(&self) -> Vec<Loose> {
        let doc = &self.doc;
        let owners = doc.wall_owners();
        let records = doc.models().flat_map(|(_, m)| m.curves());
        let model: BTreeSet<EntityId> = records.filter_map(|c| c.id).collect();
        let mut one_with: HashMap<EntityId, EntityId> = HashMap::new();
        fn first(one_with: &HashMap<EntityId, EntityId>, mut e: EntityId) -> EntityId {
            while let Some(up) = one_with.get(&e).filter(|up| **up != e) {
                e = *up;
            }
            e
        }
        let mut join = |a: EntityId, b: EntityId| {
            let (a, b) = (first(&one_with, a), first(&one_with, b));
            one_with.insert(a.max(b), a.min(b));
        };
        let curves: Vec<EntityId> = doc
            .iter()
            .filter(|(id, e)| !e.kind.is_point() && owners.get(*id).is_none())
            .map(|(id, _)| id)
            .collect();
        // Joined by the points they share, by what relates them, and by ends that meet.
        for id in &curves {
            for p in doc.defining_points([*id]) {
                join(*id, p);
            }
        }
        for (id, c) in doc.constraints() {
            if doc.is_driven(id) {
                continue;
            }
            let all: Vec<EntityId> = c.entities().collect();
            for w in all.windows(2) {
                join(w[0], w[1]);
            }
        }
        let cell = |p: DVec2| {
            let c = (p / JOINED).floor();
            (c.x as i64, c.y as i64)
        };
        let mut ends: HashMap<(i64, i64), Vec<(DVec2, EntityId)>> = HashMap::new();
        for id in curves.iter().filter(|id| !model.contains(id)) {
            let kind = doc.get(*id).map(|e| &e.kind);
            for p in kind.and_then(EntityKind::ends).into_iter().flatten() {
                let Ok(at) = doc.point(p) else { continue };
                let (x, y) = cell(at);
                for near in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j))) {
                    for (q, other) in ends.get(&near).into_iter().flatten() {
                        if q.distance(at) <= JOINED {
                            join(*id, *other);
                        }
                    }
                }
                ends.entry((x, y)).or_default().push((at, *id));
            }
        }
        // (Tied to the elevation, a relation or a shared corner takes it along.)
        let tied: BTreeSet<EntityId> = model.iter().map(|id| first(&one_with, *id)).collect();
        let mut pieces: BTreeMap<EntityId, Loose> = BTreeMap::new();
        for id in curves.iter().filter(|id| !model.contains(id)) {
            let lead = first(&one_with, *id);
            let Some(shape) = doc.shape(*id).filter(|_| !tied.contains(&lead)) else {
                continue;
            };
            let own = pieces
                .entry(lead)
                .or_insert_with(|| Loose::new(Bounds::EMPTY));
            own.curves.push(*id);
            let b = shape.bounds();
            own.bounds.include(b.min);
            own.bounds.include(b.max);
        }
        let mut out: Vec<Loose> = pieces.into_values().collect();
        out.extend(doc.texts().map(|(id, t)| Loose {
            text: Some(id),
            ..Loose::new(Bounds::from_point(t.at))
        }));
        out.extend(doc.annotations().filter_map(|(id, a)| match a {
            Annotation::Note { at, leaders, .. } if leaders.is_empty() => Some(Loose {
                note: Some(id),
                ..Loose::new(Bounds::from_point(*at))
            }),
            _ => None,
        }));
        out.extend(doc.instances().map(|(id, _)| Loose {
            copy: Some(id),
            ..Loose::new(self.instance_bounds(id))
        }));
        out
    }

    /// Take what goes along where it goes, and note what may want a look.
    fn carry(&mut self, pieces: Vec<Loose>, report: &mut RoomReport) {
        let moving = |p: &&Loose| p.by.is_some_and(|by| by.length() > 1e-9);
        for p in pieces.iter().filter(|p| p.look) {
            report.to_look_at += 1;
            report.look_at.extend(&p.curves);
        }
        if !pieces.iter().any(|p| moving(&p)) {
            return;
        }
        self.doc.begin();
        for p in pieces.iter().filter(moving) {
            let by = p.by.unwrap_or_default();
            for point in self.doc.defining_points(p.curves.iter().copied()) {
                if let Ok(at) = self.doc.point(point) {
                    let _ = self.doc.set_point(point, at + by);
                }
            }
            if let Some((id, mut t)) = p.text.and_then(|id| Some((id, self.doc.text(id)?.clone())))
            {
                t.at += by;
                self.doc.set_text(id, t);
            }
            if let Some((id, mut a)) = p
                .note
                .and_then(|id| Some((id, self.doc.annotation(id)?.clone())))
            {
                if let Annotation::Note { at, .. } = &mut a {
                    *at += by;
                }
                let _ = self.doc.set_annotation(id, a);
            }
            if let Some((id, mut i)) = p.copy.and_then(|id| Some((id, *self.doc.instance(id)?))) {
                i.at += by;
                let _ = self.doc.set_instance(id, i);
            }
        }
        if self.commit("Elevations") {
            report.carried += pieces.iter().filter(moving).count();
        }
    }
}

/// Where the things of one elevation, and its room, were and are.
struct Went<'a> {
    was: (&'a BTreeMap<String, Bounds>, Bounds),
    is: (&'a BTreeMap<String, Bounds>, Bounds),
    near: f64,
}

/// Whether a thing is one, and not a stretch of wall.
fn stands(name: &str) -> bool {
    !name.starts_with('w') && !name.starts_with("room")
}

impl Went<'_> {
    fn same(&self, a: &Bounds, b: &Bounds) -> bool {
        a.min.distance(b.min) <= self.near && a.max.distance(b.max) <= self.near
    }

    /// How much of something at `b` is over other things than the one it is on (mm²; for a
    /// line, as if it were a hair wide).
    fn over_others(&self, b: &Bounds, on: &str, all: &BTreeMap<String, Bounds>) -> f64 {
        let others = all.iter().filter(|(n, _)| *n != on && stands(n));
        let shared = others.map(|(_, o)| {
            let (lo, hi) = (b.min.max(o.min), b.max.min(o.max));
            let size = hi - lo + JOINED;
            if (hi - lo).cmpge(DVec2::ZERO).all() {
                size.element_product()
            } else {
                0.0
            }
        });
        shared.sum()
    }

    /// The thing a piece is on, or close round.
    fn host(&self, own: &Bounds) -> Option<(&String, &Bounds)> {
        let within = |outer: &Bounds, inner: &Bounds| {
            inner.min.cmpge(outer.min - 1.0).all() && inner.max.cmple(outer.max + 1.0).all()
        };
        let close = |b: &Bounds| {
            (b.min - own.min).cmple(DVec2::splat(ROUND)).all()
                && (own.max - b.max).cmple(DVec2::splat(ROUND)).all()
        };
        let things = || self.was.0.iter().filter(|(name, _)| stands(name));
        let area = |b: &Bounds| b.size().element_product();
        let on = things()
            .filter(|(_, b)| within(b, own))
            .min_by(|a, b| area(a.1).total_cmp(&area(b.1)));
        on.or_else(|| {
            // (Round one, and only that one: a line round the whole room is nobody's.)
            let mut round = things().filter(|(_, b)| within(own, b));
            let one = round.next()?;
            (round.next().is_none() && close(one.1)).then_some(one)
        })
    }

    /// Say what becomes of a piece: it goes with what it is on, or hangs from.
    fn settle(&self, piece: &mut Loose) {
        let own = piece.bounds;
        if let Some((name, was)) = self.host(&own) {
            match self.is.0.get(name) {
                Some(is) if self.same(was, is) => {}
                Some(is) => {
                    let by = is.center() - was.center();
                    piece.by = Some(by);
                    // (Another size, it may no longer fit; and what it came up against, a
                    // cabinet that now hides part of its window, doesn't hide it.)
                    let resized = (is.size() - was.size()).abs().max_element() > self.near;
                    let there = Bounds {
                        min: own.min + by,
                        max: own.max + by,
                    };
                    // (By more than it was already: a casing may well touch the next cabinet.)
                    let over = self.over_others(&there, name, self.is.0);
                    let was_over = self.over_others(&own, name, self.was.0);
                    piece.look = resized || over > was_over + 5.0 * JOINED;
                }
                None => piece.look = true,
            }
            return;
        }
        // On the wall. What is at one end of it (a lamp from the ceiling, a skirting on the
        // floor) goes with that end; what goes from one to the other no longer does.
        let (was, is) = (self.was.1, self.is.1);
        let end = |own: [f64; 2], was: [f64; 2], is: [f64; 2]| -> (f64, bool) {
            let at = [0, 1].map(|k| (own[k] - was[k]).abs() <= BY);
            let by = [0, 1].map(|k| is[k] - was[k]);
            let resized = ((is[1] - is[0]) - (was[1] - was[0])).abs() > self.near;
            match at {
                [true, true] => (by[0], resized),
                [true, false] => (by[0], false),
                [false, true] => (by[1], false),
                [false, false] => (0.0, false),
            }
        };
        let (x, wide) = end(
            [own.min.x, own.max.x],
            [was.min.x, was.max.x],
            [is.min.x, is.max.x],
        );
        let (y, high) = end(
            [own.min.y, own.max.y],
            [was.min.y, was.max.y],
            [is.min.y, is.max.y],
        );
        let by = DVec2::new(x, y);
        piece.by = (by.length() > self.near).then_some(by);
        // And not without a word if something came to it, or left it.
        let touches =
            |b: &Bounds| own.min.cmple(b.max + BY).all() && own.max.cmpge(b.min - BY).all();
        let things = |all: &'_ BTreeMap<String, Bounds>| -> Vec<(String, Bounds)> {
            let own = all.iter().filter(|(n, _)| stands(n));
            own.map(|(n, b)| (n.clone(), *b)).collect()
        };
        let changed = things(self.was.0)
            .iter()
            .any(|(name, was)| match self.is.0.get(name) {
                Some(is) => !self.same(was, is) && (touches(was) || touches(is)),
                None => touches(was),
            });
        let came = things(self.is.0)
            .iter()
            .any(|(name, b)| !self.was.0.contains_key(name) && touches(b));
        piece.look = wide || high || changed || came;
    }
}
