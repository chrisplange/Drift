//! Running a script: each statement lowered to tool calls, run in order, with the ids they
//! return bound to the script's names.

use std::collections::{BTreeSet, HashMap};

use drift_core::{DVec2, Document, EntityId, EntityKind, Kind as VKind};
use serde_json::{Map, Value, json};

use super::errors::ScriptError;
use super::names::is_entity_id;
use super::parse::{
    Along, ArrayKind, Axis, DimKind, Dir, Expr, OpeningKind, Part, Path, Place, Pos, Rel, Side,
    Spacing, Spot, Statement, Stmt, TypeWord, VarKind, WallSide, What,
};
use crate::agent::Session;

type R<T> = Result<T, String>;

mod dims;
mod label;
mod place;
mod plan_layers;
mod walls;
use place::Look;
use walls::{Ring, WallFace};

/// One side of a room or face of a wall: the line pieces it is in, between its two ends. (A
/// wall's face is read afresh: see [`Runner::face_now`].)
#[derive(Clone, Debug)]
struct Face {
    pieces: Vec<EntityId>,
    start: EntityId,
    end: EntityId,
    /// The wall's other face.
    partner: Option<usize>,
    /// The wall it is a face of.
    wall: Option<WallFace>,
}

/// What a name stands for. Faces are indices into [`Runner::faces`].
#[derive(Clone, Debug)]
enum Obj {
    Point(EntityId),
    Line(EntityId, EntityId, EntityId),
    Poly {
        lines: Vec<EntityId>,
        points: Vec<EntityId>,
    },
    /// A rectangle or a room: sides south, east, north, west; corners sw, se, ne, nw.
    Rect {
        faces: [usize; 4],
        corners: [EntityId; 4],
        outer: Option<([usize; 4], [EntityId; 4])>,
        /// Its walls (its corners are then read afresh: [`Runner::ring_corners`]).
        ring: Option<Ring>,
    },
    Wall {
        faces: [usize; 2],
        wall: drift_core::WallId,
    },
    Opening(drift_core::OpeningId),
    Grid(Vec<(String, EntityId)>),
    Circle(EntityId, EntityId),
    Arc {
        id: EntityId,
        center: EntityId,
        start: EntityId,
        end: EntityId,
    },
    /// Each copy's curves; the first is the original.
    Array(Vec<Vec<EntityId>>),
    Used(Vec<EntityId>),
    /// A block (`b1`) and the copy that took its shapes' place (`i3`), until that copy is
    /// exploded.
    Block {
        id: String,
        copy: Option<String>,
    },
    /// A copy of a block (`i5`).
    Copy(String),
}

/// What a name with its parts refers to.
#[derive(Clone, Debug)]
enum Target {
    Point(EntityId),
    Line(EntityId, EntityId, EntityId),
    Face(usize),
    /// A circle or arc and its centre.
    Curve(EntityId, EntityId),
    /// A room's or rectangle's inside, by its corners.
    Area(Vec<DVec2>),
    /// Walls (a room's, or one by itself).
    Band(Vec<drift_core::WallId>),
    Group(Vec<EntityId>),
}

pub(super) struct Runner<'s> {
    s: &'s mut Session,
    objs: HashMap<String, Obj>,
    faces: Vec<Face>,
    /// Where each name was made.
    lines_of: HashMap<String, usize>,
    /// The tool calls made, as a batch takes them.
    pub calls: Vec<Value>,
    pub did: Vec<Value>,
    /// The texts made (labels too), with their ids.
    pub texts: Vec<Value>,
    pub skipped: Vec<Value>,
    /// Things that ran but look like mistakes (a door a few millimetres wide).
    pub warnings: Vec<Value>,
    /// The arrays made, by name, with their ids.
    arrays: Vec<(String, drift_core::ArrayId)>,
    /// What each line refers to (and whether it uses it up), for the arrays before it.
    pub uses: Vec<(usize, usize, Path, bool)>,
    /// Which statement is being run, from 0.
    pub step: usize,
    /// What each array in the script is of, by name.
    array_of: HashMap<String, Path>,
    /// What is as asked now but won't stay so (a door set out from a grid line).
    pub notes: Vec<Value>,
    /// The library's name for each piece placed from it.
    pub placed: std::collections::BTreeMap<String, String>,
    rooms: Vec<String>,
    /// The rooms' labels, which go in last.
    labels: Vec<label::Waiting>,
    /// What trims took off whole shapes, in order.
    trims: Vec<label::Trimmed>,
    /// The walls that were there before it.
    walls_before: BTreeSet<drift_core::WallId>,
    /// The room or wall being drawn, whose sizes are its own.
    sizing: Option<String>,
    own_sizes: Vec<dims::OwnSize>,
    /// The plan's dimensions, which go in once all is drawn, before the labels.
    dims_later: dims::WaitingDims,
    /// What the rooms' dimensions take of them, for the labels.
    dim_bands: Vec<Vec<DVec2>>,
    image: Option<Vec<u8>>,
    /// Each statement's source, by line, for errors that involve earlier lines.
    pub sources: Vec<(usize, String)>,
    /// Which statement made each name.
    steps_of: HashMap<String, usize>,
    /// The inside of each name as it was before a `trim` first cut it, so that a shape
    /// trimmed open (the first half of a union) can still be trimmed by.
    trim_areas: HashMap<String, Value>,
    /// The curves trims cut off a name's curves: they are that name's too.
    trimmed_into: HashMap<String, Vec<EntityId>>,
    /// Copies exploded by name: their curves are listed `name[1]` … even when there is one.
    exploded: BTreeSet<String>,
    /// A layer was said for what is made now (`on`), so openings go on it, not their wall's.
    layer_said: bool,
    /// The plan's layers, once `layers plan` has been said.
    plan: Option<plan_layers::PlanLayers>,
    /// The statement being run goes on one of them.
    sorting: bool,
    /// What it filled or hatched: the line, the shape's name and the fill.
    filled: Vec<(usize, String, drift_core::FillId)>,
    /// Its line.
    line: usize,
}

fn eid(v: &Value) -> R<EntityId> {
    v.as_str()
        .and_then(|s| s.strip_prefix('e'))
        .and_then(|n| n.parse().ok())
        .map(EntityId)
        .ok_or_else(|| format!("expected an id, got {v}"))
}

fn ids(v: &Value) -> R<Vec<EntityId>> {
    v.as_array()
        .ok_or_else(|| format!("expected ids, got {v}"))?
        .iter()
        .map(eid)
        .collect()
}

fn s(id: EntityId) -> Value {
    json!(id.to_string())
}

fn xy(p: DVec2) -> Value {
    json!([p.x, p.y])
}

/// Every name a statement refers to.
fn paths_of(st: &Stmt) -> Vec<&Path> {
    fn pos(p: &Pos) -> Option<&Path> {
        match p {
            Pos::Ref(path) => Some(path),
            Pos::At(..) => None,
        }
    }
    let mut out: Vec<&Path> = Vec::new();
    match st {
        Stmt::Point { at, .. } => out.extend(pos(at)),
        Stmt::Line { from, to, .. } | Stmt::Wall { from, to, .. } => {
            out.extend(pos(from));
            out.extend(pos(to));
        }
        Stmt::Polyline { points, .. } => out.extend(points.iter().filter_map(pos)),
        Stmt::Rect { at, .. } | Stmt::Circle { at, .. } | Stmt::Text { at, .. } => {
            out.extend(pos(at))
        }
        Stmt::Arc {
            centre, from, to, ..
        } => out.extend([centre, from, to].into_iter().filter_map(pos)),
        Stmt::Room { place, .. } => match place {
            Place::At(p) => out.extend(pos(p)),
            Place::Beside(_, o) => out.push(o),
        },
        Stmt::Opening { host, along, .. } => {
            out.push(host);
            if let Along::Offset(_, from) = along {
                out.push(from);
            }
        }
        Stmt::Grid { at, .. } => out.extend(at.as_ref().and_then(pos)),
        Stmt::Array { of, kind, .. } => {
            out.push(of);
            match kind {
                ArrayKind::Along { path, .. } => out.push(path),
                ArrayKind::By(_, p) | ArrayKind::Around(_, p, _) => out.extend(pos(p)),
                ArrayKind::Grid { .. } => {}
            }
        }
        Stmt::Relation { args, .. } => out.extend(args),
        Stmt::Dim { a, b, at, .. } => {
            out.push(a);
            out.extend(b);
            out.extend(at);
        }
        Stmt::Label { of, .. }
        | Stmt::Hatch { of, .. }
        | Stmt::Fill { of, .. }
        | Stmt::DimRoom { of } => out.push(of),
        Stmt::DimPlan { .. } => {}
        Stmt::Use { ids, .. } => out.extend(ids),
        Stmt::Trim { what, by, .. } => {
            out.push(what);
            out.push(by);
        }
        Stmt::Block { of, base, .. } => {
            out.extend(of);
            out.extend(base.as_ref().and_then(pos));
        }
        Stmt::Place { what, spot, .. } => {
            if let What::Block(block) = what {
                out.push(block);
            }
            match spot {
                Spot::At(p) => out.extend(pos(p)),
                Spot::Against(wall, along) => {
                    out.push(wall);
                    if let Along::Offset(_, from) = along {
                        out.push(from);
                    }
                }
                Spot::Beside { of, .. } => out.push(of),
                Spot::In(room) => out.push(room),
            }
        }
        Stmt::Explode { copy, .. } | Stmt::Values { copy, .. } | Stmt::Type { copy, .. } => {
            out.push(copy);
        }
        Stmt::Save { block, .. } => out.push(block),
        Stmt::Let { .. }
        | Stmt::Scale { .. }
        | Stmt::Layer { .. }
        | Stmt::PlanLayers { .. }
        | Stmt::On(_)
        | Stmt::Insert { .. } => {}
    }
    out
}

/// Why `chair.copy` names nothing.
fn no_copy(copy: &Path) -> String {
    format!(
        "there is no {copy}: it was exploded, or the block came from a file (`place` a copy of it)"
    )
}

/// `Width = 900 mm, Depth = 450`.
fn values_text(values: &[(String, Expr)]) -> String {
    values
        .iter()
        .map(|(name, e)| format!("{name} = {}", e.text))
        .collect::<Vec<_>>()
        .join(", ")
}

fn pos_text(p: &Pos) -> String {
    match p {
        Pos::At(x, y) => format!("({}, {})", x.text, y.text),
        Pos::Ref(path) => path.to_string(),
    }
}

/// How a statement reads, in plain words.
pub(super) fn meant(st: &Stmt) -> String {
    let opt = |e: &Option<Expr>, what: &str| {
        e.as_ref()
            .map(|e| format!(", {what} {}", e.text))
            .unwrap_or_default()
    };
    match st {
        Stmt::Let { name, value, .. } => format!("set the variable {name} to {}", value.text),
        Stmt::Scale { text, .. } => format!("draw for a scale of {text}"),
        Stmt::Layer { name, .. } => format!("make or change the layer {name}"),
        Stmt::PlanLayers { .. } => "sort what follows onto a floor plan's layers".to_owned(),
        Stmt::On(l) => format!("put new geometry on the layer {l}"),
        Stmt::Point { name, at, fixed } => format!(
            "a point {name} at {}{}",
            pos_text(at),
            if *fixed { ", fixed" } else { "" }
        ),
        Stmt::Line {
            name,
            from,
            to,
            length,
            ..
        } => format!(
            "a line {name} from {} to {}{}",
            pos_text(from),
            pos_text(to),
            opt(length, "length")
        ),
        Stmt::Polyline {
            name,
            points,
            closed,
            ..
        } => format!(
            "a{} polyline {name} through {} points",
            if *closed { " closed" } else { "n open" },
            points.len()
        ),
        Stmt::Rect {
            name,
            w,
            h,
            at,
            centred,
            about,
            ..
        } => format!(
            "a rectangle {name}, {}{} wide and {} high, with its {} at {}",
            if *about { "about " } else { "" },
            w.text,
            h.text,
            if *centred {
                "centre"
            } else {
                "lower-left corner"
            },
            pos_text(at)
        ),
        Stmt::Circle {
            name,
            size,
            diameter,
            at,
            ..
        } => format!(
            "a circle {name} of {} {} centred at {}",
            if *diameter { "diameter" } else { "radius" },
            size.text,
            pos_text(at)
        ),
        Stmt::Arc {
            name,
            centre,
            from,
            to,
            ..
        } => format!(
            "an arc {name} about {} from {} to {}, counter-clockwise",
            pos_text(centre),
            pos_text(from),
            pos_text(to)
        ),
        Stmt::Room {
            name,
            w,
            h,
            place,
            walls,
            ..
        } => {
            let place = match place {
                Place::At(p) => format!("with its inside lower-left corner at {}", pos_text(p)),
                Place::Beside(side, o) => format!(
                    "{} {o}, sharing the wall between them",
                    match side {
                        Side::Right => "right of",
                        Side::Left => "left of",
                        Side::Above => "above",
                        Side::Below => "below",
                    }
                ),
            };
            let walls = match walls {
                Some((t, side)) => format!(
                    ", walls {} thick {}",
                    t.text,
                    match side {
                        WallSide::Inside => "inside its outline",
                        WallSide::Centre => "centred on its outline",
                        _ => "outside it",
                    }
                ),
                None => String::new(),
            };
            format!(
                "a room {name}, {} × {} inside, {place}{walls}",
                w.text, h.text
            )
        }
        Stmt::Wall {
            name,
            from,
            to,
            thick,
            side,
            ..
        } => format!(
            "a wall {name}, {} thick, from {} to {}, {}",
            thick.text,
            pos_text(from),
            pos_text(to),
            match side {
                WallSide::Left => "on the left of that line",
                WallSide::Right => "on the right of that line",
                _ => "centred on that line",
            }
        ),
        Stmt::Opening {
            kind,
            name,
            width,
            host,
            along,
            hinge_left,
            swing_in,
        } => format!(
            "a {} {name} {} wide in {host}, {}{}{}",
            match kind {
                OpeningKind::Door => "door",
                OpeningKind::Window => "window",
                OpeningKind::Opening => "opening",
            },
            width.text,
            match along {
                Along::Centred => "centred".to_owned(),
                Along::Offset(by, from) => format!("{} from {from}", by.text),
            },
            match hinge_left {
                Some(true) => ", hinged on its left",
                Some(false) => ", hinged on its right",
                None => "",
            },
            match swing_in {
                Some(true) => ", swinging in",
                Some(false) => ", swinging out",
                None => "",
            }
        ),
        Stmt::Grid {
            name, axis, labels, ..
        } => format!(
            "{} grid lines {} of grid {name}",
            if *axis == Axis::Cols {
                "vertical"
            } else {
                "horizontal"
            },
            labels.join(", ")
        ),
        Stmt::Array {
            name,
            of,
            kind,
            plain,
        } => {
            let mut t = match kind {
                ArrayKind::Grid { first, second, up } => {
                    let mut t = format!(
                        "copies {name} of {of}: {} at {} {}",
                        first.0.text,
                        first.1.text,
                        if *up { "upwards" } else { "along x" }
                    );
                    if let Some((c, sp)) = second {
                        t.push_str(&format!(", in {} rows {} apart", c.text, sp.text));
                    }
                    t
                }
                ArrayKind::By(c, by) => format!(
                    "copies {name} of {of}: {} in all, each moved by {}",
                    c.text,
                    pos_text(by)
                ),
                ArrayKind::Along {
                    count,
                    spacing,
                    path,
                    level,
                } => {
                    let mut t = match spacing {
                        Some(x) => format!(
                            "copies {name} of {of}: up to {} along {path}, {} apart",
                            count.text, x.text
                        ),
                        None => format!(
                            "copies {name} of {of}: {} in all, evenly along {path}",
                            count.text
                        ),
                    };
                    if *level {
                        t.push_str(", not turned with it");
                    }
                    t
                }
                ArrayKind::Around(c, about, _) => format!(
                    "copies {name} of {of}: {} in all around {}",
                    c.text,
                    pos_text(about)
                ),
            };
            if *plain {
                t.push_str(" (separate copies)");
            }
            t
        }
        Stmt::Relation { rel, args, .. } => {
            let names: Vec<String> = args.iter().map(ToString::to_string).collect();
            match rel {
                Rel::Symmetric => format!(
                    "make {} and {} symmetric about {}",
                    names[0], names[1], names[2]
                ),
                Rel::Midpoint => format!("put {} at the middle of {}", names[0], names[1]),
                Rel::On => format!("put {} on {}", names[0], names[1]),
                Rel::Fix => format!("pin {} in place", names[0]),
                _ => format!(
                    "make {} {}",
                    names.join(" and "),
                    format!("{rel:?}").to_lowercase()
                ),
            }
        }
        Stmt::Dim {
            kind,
            a,
            b,
            at,
            dir,
            value,
            reference,
        } => {
            let what = match (kind, b) {
                (DimKind::Radius, _) => format!("the radius of {a}"),
                (DimKind::Diameter, _) => format!("the diameter of {a}"),
                (DimKind::Angle, Some(b)) => match at {
                    Some(at) => format!("the angle from {a} to {b} about {at}"),
                    None => format!("the angle from {a} to {b}"),
                },
                (_, Some(b)) => format!(
                    "the {}distance from {a} to {b}",
                    match dir {
                        Some(Dir::Horizontal) => "horizontal ",
                        Some(Dir::Vertical) => "vertical ",
                        None => "",
                    }
                ),
                (_, None) => format!("the length of {a}"),
            };
            match (value, reference) {
                (_, true) => format!("show {what} (a reference dimension)"),
                (Some(v), false) => format!("make {what} {}", v.text),
                (None, false) => what,
            }
        }
        Stmt::DimPlan { sides } if sides.len() < 4 => {
            let sides: Vec<&str> = sides.iter().map(|s| s.name()).collect();
            format!("dimension the plan's {} side", sides.join(" and "))
        }
        Stmt::DimPlan { .. } => "dimension the plan on every side".to_owned(),
        Stmt::DimRoom { of } => format!("dimension the width and depth of {of}"),
        Stmt::Label { of, text, .. } => format!("label {of} \"{text}\""),
        Stmt::Text { text, at, .. } => format!("the text \"{text}\" at {}", pos_text(at)),
        Stmt::Hatch { of, pattern, .. } => {
            format!("hatch {of} with {}", pattern.as_deref().unwrap_or("ANSI31"))
        }
        Stmt::Fill { of, .. } => format!("fill {of} solid"),
        Stmt::Trim { what, inside, by } => format!(
            "remove what of {what} lies {} {by}",
            if *inside { "inside" } else { "outside" }
        ),
        Stmt::Use { ids, name } => format!(
            "call {} `{name}`",
            ids.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Stmt::Block { name, of, base } => format!(
            "make a block {name} of {}{}, and put a copy of it in their place",
            of.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            base.as_ref()
                .map(|b| format!(" with its base point at {}", pos_text(b)))
                .unwrap_or_default()
        ),
        Stmt::Place {
            name,
            what,
            spot,
            angle,
            mirror,
            scale,
            ty,
            values,
        } => format!(
            "a copy {name} of {}{}{}{}{}{}{}",
            match what {
                What::Block(block) => format!("block {block}"),
                What::Library(text) => format!("the library's {text}"),
            },
            match spot {
                Spot::At(p) => format!(" with its base point at {}", pos_text(p)),
                Spot::Against(wall, Along::Centred) => {
                    format!(" with its back to {wall}, centred")
                }
                Spot::Against(wall, Along::Offset(by, from)) =>
                    format!(" with its back to {wall}, {} from {from}", by.text),
                Spot::Beside { right, of, gap } => format!(
                    " to the {} of {of}{}",
                    if *right { "right" } else { "left" },
                    opt(gap, "with a gap of")
                ),
                Spot::In(room) => format!(" in the middle of {room}"),
            },
            opt(angle, "turned"),
            if *mirror { ", mirrored" } else { "" },
            opt(scale, "scale"),
            ty.as_ref()
                .map(|t| format!(", of type {t}"))
                .unwrap_or_default(),
            if values.is_empty() {
                String::new()
            } else {
                format!(", drawn with {}", values_text(values))
            },
        ),
        Stmt::Type { copy, ty } => match ty {
            TypeWord::Is(name) => format!("make {copy} of type {name}"),
            TypeWord::None => format!("make {copy} of no type"),
            TypeWord::Save(name) => format!("save {copy}'s values as type {name}"),
        },
        Stmt::Values { copy, values } if values.is_empty() => {
            format!("draw {copy} with its block's own values again")
        }
        Stmt::Values { copy, values } => format!("draw {copy} with {}", values_text(values)),
        Stmt::Insert {
            name,
            path,
            block,
            linked,
        } => {
            let follows = if *linked {
                ", which follows the file"
            } else {
                ""
            };
            match block {
                Some(b) => {
                    format!("put the block {b} of {path} in the drawing, as {name}{follows}")
                }
                None => format!("put {path} in the drawing as a block, {name}{follows}"),
            }
        }
        Stmt::Save { block, path, ty } => format!(
            "save block {block} to {path}{}, once every line has run",
            ty.as_ref()
                .map(|t| format!(", showing its type {t}"))
                .unwrap_or_default()
        ),
        Stmt::Explode { copy, to_group } => format!(
            "explode {copy} into {}",
            if *to_group {
                "a group of curves"
            } else {
                "curves"
            }
        ),
    }
}

/// A copy's values for the `blocks` tool: a plain number as a number (the tool reads it by
/// the variable's kind), anything else as written (it is the block's variables it may name,
/// not the drawing's).
fn values_arg(values: &[(String, Expr)]) -> Value {
    Value::Object(
        values
            .iter()
            .map(|(name, e)| {
                (
                    name.clone(),
                    e.plain().map_or_else(|| json!(e.text), |x| json!(x)),
                )
            })
            .collect(),
    )
}

impl<'s> Runner<'s> {
    pub fn new(s: &'s mut Session) -> Self {
        let walls_before = s.editor.doc.walls().map(|(id, _)| id).collect();
        Self {
            s,
            objs: HashMap::new(),
            faces: Vec::new(),
            lines_of: HashMap::new(),
            calls: Vec::new(),
            did: Vec::new(),
            texts: Vec::new(),
            skipped: Vec::new(),
            warnings: Vec::new(),
            notes: Vec::new(),
            placed: Default::default(),
            rooms: Vec::new(),
            labels: Vec::new(),
            trims: Vec::new(),
            walls_before,
            sizing: None,
            own_sizes: Vec::new(),
            dims_later: Default::default(),
            dim_bands: Vec::new(),
            image: None,
            sources: Vec::new(),
            steps_of: HashMap::new(),
            trim_areas: HashMap::new(),
            trimmed_into: HashMap::new(),
            exploded: BTreeSet::new(),
            layer_said: false,
            plan: None,
            sorting: false,
            filled: Vec::new(),
            line: 0,
            uses: Vec::new(),
            step: 0,
            array_of: HashMap::new(),
            arrays: Vec::new(),
        }
    }

    /// The arrays made that are still there, by name.
    pub fn arrays(&self) -> Value {
        let there = (self.arrays.iter()).filter(|(_, id)| self.doc().array(*id).is_some());
        Value::Object((there.map(|(n, id)| (n.clone(), json!(id.to_string())))).collect())
    }

    fn doc(&self) -> &Document {
        &self.s.editor.doc
    }

    /// The extent of what is drawn.
    pub fn size(&self) -> drift_core::Bounds {
        let mut b = self.s.editor.bounds();
        for (_, t) in self.doc().texts() {
            b.include(t.at);
        }
        b
    }

    /// The drawing's scale as it is written.
    pub fn scale_label(&self) -> String {
        let doc = self.doc();
        drift_core::sheets::scale_label(doc.draft_style().scale, !doc.units().length.is_metric())
    }

    /// The scale that would suit the drawing, where its own leaves text too small to read.
    pub fn too_small(&self) -> Option<String> {
        let doc = self.doc();
        let n = super::suiting(self.size(), false, doc);
        (n >= 2.0 * doc.draft_style().scale)
            .then(|| drift_core::sheets::scale_label(n, !doc.units().length.is_metric()))
    }

    fn at(&self, id: EntityId) -> DVec2 {
        self.doc().point(id).unwrap_or_default()
    }

    fn ends(&self, line: EntityId) -> R<(EntityId, EntityId)> {
        match self.doc().get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Ok((a, b)),
            _ => Err(format!("{line} isn't a line")),
        }
    }

    /// Run one tool, as part of the script.
    fn exec(&mut self, tool: &str, args: Value) -> R<Value> {
        self.calls.push(json!({ "tool": tool, "args": args }));
        let out = self.s.run_call(tool, &args, &mut self.image);
        if tool == "add_text"
            && let Ok(v) = &out
        {
            self.texts.push(json!({
                "id": v["id"], "text": v["text"], "at": v["at"], "bounds": v["bounds"],
            }));
        }
        out.map_err(|e| e.trim_end_matches(" (nothing was changed)").to_owned())
    }

    fn relations(&mut self, line: usize, rels: Vec<Value>) -> R<()> {
        if rels.is_empty() {
            return Ok(());
        }
        let v = self.exec("add_relations", json!({ "relations": rels }))?;
        if let Some(sk) = v.get("skipped").and_then(Value::as_array)
            && !sk.is_empty()
        {
            self.skipped.push(
                json!({ "line": line, "why": format!("{} relation(s) already implied", sk.len()) }),
            );
        }
        Ok(())
    }

    fn dims(&mut self, dims: Vec<Value>) -> R<Value> {
        let v = self.exec("add_dimensions", json!({ "dimensions": dims }))?;
        self.note_sizes(&v);
        Ok(v)
    }

    /// A value's text as written or, when that doesn't evaluate, with plain numbers that are
    /// added to or taken from something read as millimetres (`2400 + T`).
    fn text_of(&self, e: &Expr) -> String {
        let ok = |t: &str| {
            [VKind::Length, VKind::Angle, VKind::Number]
                .into_iter()
                .any(|k| self.s.editor.evaluate_text(t, k).is_ok())
        };
        if ok(&e.text) {
            return e.text.clone();
        }
        match super::lex::with_unit(&e.text, self.unit().symbol()) {
            Some(t) if ok(&t) => t,
            _ => e.text.clone(),
        }
    }

    /// The drawing's unit of length: bare numbers are in it, as when typed into Drift.
    pub(super) fn unit(&self) -> drift_core::LengthFormat {
        self.doc().units().length
    }

    fn eval(&self, e: &Expr, kind: VKind) -> R<f64> {
        if let Some(x) = e.plain() {
            return Ok(if kind == VKind::Length {
                x * self.unit().mm_per_unit()
            } else {
                x
            });
        }
        self.s
            .editor
            .evaluate_text(&self.text_of(e), kind)
            .map(|v| v.value)
            .map_err(|err| format!("`{}`: {err}", e.text))
    }

    fn len(&self, e: &Expr) -> R<f64> {
        self.eval(e, VKind::Length)
    }

    fn count(&self, e: &Expr) -> R<usize> {
        let n = match e.plain() {
            Some(n) => n,
            None => self
                .eval(e, VKind::Number)
                .or_else(|_| self.eval(e, VKind::Length))?,
        };
        if (1.0..=10_000.0).contains(&n) && (n - n.round()).abs() < 1e-9 {
            Ok(n.round() as usize)
        } else {
            Err(format!(
                "`{}` isn't a count (a whole number from 1)",
                e.text
            ))
        }
    }

    /// A value for a dimension: a number in mm, or the text as typed (so it stays linked).
    fn val(&self, e: &Expr) -> Value {
        self.val_as(e, VKind::Length)
    }

    /// A value for a tool: a bare number in mm (lengths, from the drawing's unit) or degrees,
    /// or else the text as typed.
    fn val_as(&self, e: &Expr, kind: VKind) -> Value {
        match e.plain() {
            Some(x) if kind == VKind::Length => json!(x * self.unit().mm_per_unit()),
            Some(x) => json!(x),
            None => json!(self.text_of(e)),
        }
    }

    fn xy(&self, p: &Pos) -> R<DVec2> {
        match p {
            Pos::At(x, y) => Ok(DVec2::new(self.len(x)?, self.len(y)?)),
            Pos::Ref(path) => Ok(self.at(self.point(path)?)),
        }
    }

    /// A position for a tool: coordinates, or a point's id (so shapes join).
    fn pos_arg(&self, p: &Pos) -> R<Value> {
        match p {
            Pos::At(..) => Ok(xy(self.xy(p)?)),
            Pos::Ref(path) => Ok(s(self.point(path)?)),
        }
    }

    fn face_part(&self, f: usize, rest: &[Part], path: &Path) -> R<Target> {
        let face = self.face_now(f);
        let piece = |k: usize| -> R<EntityId> {
            face.pieces.get(k - 1).copied().ok_or_else(|| {
                format!(
                    "{path}: that face is in {} piece(s), so [{k}] is past its end",
                    face.pieces.len()
                )
            })
        };
        let line = |id: EntityId| -> R<Target> {
            let (a, b) = self.ends(id)?;
            Ok(Target::Line(id, a, b))
        };
        match rest {
            [] => Ok(Target::Face(f)),
            [Part::Index(k)] => line(piece(*k)?),
            [Part::Field(e)] => Ok(Target::Point(if e == "start" {
                face.start
            } else {
                face.end
            })),
            [Part::Index(k), Part::Field(e)] => {
                let (a, b) = self.ends(piece(*k)?)?;
                Ok(Target::Point(if e == "start" { a } else { b }))
            }
            _ => Err(format!("{path}: can't find that part")),
        }
    }

    fn side_index(f: &str) -> Option<usize> {
        match f {
            "south" | "bottom" | "width" => Some(0),
            "east" | "right" => Some(1),
            "north" | "top" => Some(2),
            "west" | "left" | "depth" | "height" => Some(3),
            _ => None,
        }
    }

    fn corner_index(f: &str) -> Option<usize> {
        ["sw", "se", "ne", "nw"].iter().position(|c| *c == f)
    }

    fn entity_target(&self, id: EntityId) -> R<Target> {
        Ok(match self.doc().get(id).map(|e| e.kind) {
            Some(EntityKind::Point(_)) => Target::Point(id),
            Some(EntityKind::Line { a, b }) => Target::Line(id, a, b),
            Some(EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. }) => {
                Target::Curve(id, center)
            }
            Some(_) => Target::Group(vec![id]),
            None => return Err(format!("{id} doesn't exist")),
        })
    }

    /// An entity known by its id, or its `.start`, `.end` or `.center`.
    fn entity_or_part(&self, id: EntityId, parts: &[Part], path: &Path) -> R<Target> {
        match parts {
            _ if !self.doc().contains(id) => Err(format!(
                "{id} isn't there any more: an earlier line used it up (in a block, a trim …)"
            )),
            [] => self.entity_target(id),
            [Part::Field(f)] => (self.doc().get(id))
                .and_then(|e| super::names::entity_part(&e.kind, f))
                .map(Target::Point)
                .ok_or_else(|| format!("{path}: {id} has no part `{f}`")),
            _ => Err(format!("{path}: no such part")),
        }
    }

    fn obj_curves(&self, obj: &Obj) -> Vec<EntityId> {
        let face = |f: usize| self.faces[f].pieces.clone();
        // (Walls by their centrelines: what a wall makes goes with it.)
        let walls = self.walls_of(obj);
        if !walls.is_empty() {
            let ed = &self.s.editor;
            return walls.iter().flat_map(|w| ed.wall_curves(*w)).collect();
        }
        match obj {
            Obj::Point(p) => vec![*p],
            Obj::Line(id, ..) | Obj::Circle(id, _) | Obj::Arc { id, .. } => vec![*id],
            Obj::Poly { lines, .. } => lines.clone(),
            Obj::Rect { faces, outer, .. } => {
                let mut v: Vec<EntityId> = faces.iter().flat_map(|f| face(*f)).collect();
                if let Some((o, _)) = outer {
                    v.extend(o.iter().flat_map(|f| face(*f)));
                }
                let set: BTreeSet<EntityId> = v.into_iter().collect();
                set.into_iter().collect()
            }
            Obj::Wall { .. } => Vec::new(),
            Obj::Opening(o) => self.jambs(*o).map(|j| j.to_vec()).unwrap_or_default(),
            Obj::Grid(axes) => axes.iter().map(|(_, l)| *l).collect(),
            Obj::Array(copies) => copies.concat(),
            Obj::Used(ids) => ids.clone(),
            Obj::Block { .. } | Obj::Copy(_) => Vec::new(),
        }
    }

    fn resolve(&self, path: &Path) -> R<Target> {
        let Some(obj) = self.objs.get(&path.root) else {
            if is_entity_id(&path.root) {
                let id = EntityId(
                    path.root[1..]
                        .parse()
                        .map_err(|_| format!("bad id {}", path.root))?,
                );
                return self.entity_or_part(id, &path.parts, path);
            }
            return Err(format!("`{}` isn't defined", path.root));
        };
        if let Some(m) = Self::not_geometry(path, obj) {
            return Err(m);
        }
        let parts = path.parts.as_slice();
        fn field(p: Option<&Part>) -> Option<&str> {
            match p {
                Some(Part::Field(f)) => Some(f.as_str()),
                _ => None,
            }
        }
        let bad = || format!("{path}: no such part");
        Ok(match (obj, parts) {
            (Obj::Point(p), []) => Target::Point(*p),
            (Obj::Line(id, a, b), []) => Target::Line(*id, *a, *b),
            (Obj::Line(_, a, b), [Part::Field(f)]) => {
                Target::Point(if f == "start" { *a } else { *b })
            }
            (Obj::Poly { points, .. }, [Part::Field(f)]) if f == "inside" => {
                Target::Area(points.iter().map(|p| self.at(*p)).collect())
            }
            (Obj::Poly { points, .. }, [Part::Field(f)]) => Target::Point(if f == "start" {
                points[0]
            } else {
                *points.last().unwrap_or(&points[0])
            }),
            (Obj::Poly { lines, .. }, [Part::Index(k)]) => {
                let id = *lines.get(k - 1).ok_or_else(bad)?;
                let (a, b) = self.ends(id)?;
                Target::Line(id, a, b)
            }
            (Obj::Rect { .. }, []) => Target::Area(self.inside_of(obj)),
            (
                Obj::Rect {
                    faces, outer, ring, ..
                },
                [first, rest @ ..],
            ) => {
                let corners = self.corners_of(obj);
                let f = field(Some(first)).ok_or_else(bad)?;
                if let Some(i) = Self::side_index(f) {
                    return self.face_part(faces[i], rest, path);
                }
                if let Some(i) = Self::corner_index(f) {
                    return Ok(Target::Point(corners[i]));
                }
                match (f, outer) {
                    ("inside", _) => Target::Area(self.inside_of(obj)),
                    ("walls", Some(_)) => Target::Band(self.walls_of(obj)),
                    ("outer", Some((of, oc))) => {
                        let oc = ring.as_ref().map_or(*oc, |r| self.ring_corners(of, r));
                        let g = field(rest.first()).ok_or_else(bad)?;
                        if let Some(i) = Self::side_index(g) {
                            return self.face_part(of[i], &rest[1..], path);
                        }
                        Target::Point(oc[Self::corner_index(g).ok_or_else(bad)?])
                    }
                    _ => return Err(bad()),
                }
            }
            (Obj::Wall { wall, .. }, []) => Target::Band(vec![*wall]),
            (Obj::Wall { faces, wall }, [first, rest @ ..]) => {
                match field(Some(first)).ok_or_else(bad)? {
                    "left" => return self.face_part(faces[0], rest, path),
                    "right" => return self.face_part(faces[1], rest, path),
                    "start" => Target::Point(self.wall_end(*wall, 0)?),
                    "end" => Target::Point(self.wall_end(*wall, 1)?),
                    "axis" => return self.entity_target(self.axis(*wall).ok_or_else(bad)?),
                    _ => return Err(bad()),
                }
            }
            (Obj::Opening(o), [Part::Field(f)]) => {
                let j = self.jambs(*o)?;
                return self.entity_target(if f == "start" { j[0] } else { j[1] });
            }
            (Obj::Opening(o), []) => Target::Group(self.jambs(*o)?.to_vec()),
            (Obj::Grid(axes), [Part::Field(f)]) => {
                let id = axes
                    .iter()
                    .find(|(l, _)| l == f)
                    .map(|(_, id)| *id)
                    .ok_or_else(bad)?;
                return self.entity_target(id);
            }
            (Obj::Grid(axes), []) => Target::Group(axes.iter().map(|(_, l)| *l).collect()),
            (Obj::Circle(id, c), []) => Target::Curve(*id, *c),
            (Obj::Circle(_, c), [_]) => Target::Point(*c),
            (Obj::Arc { id, center, .. }, []) => Target::Curve(*id, *center),
            (
                Obj::Arc {
                    center, start, end, ..
                },
                [Part::Field(f)],
            ) => Target::Point(match f.as_str() {
                "start" => *start,
                "end" => *end,
                _ => *center,
            }),
            (Obj::Array(copies), []) => Target::Group(copies.concat()),
            (Obj::Array(copies), [Part::Index(k), rest @ ..]) => {
                let copy = copies
                    .get(k - 1)
                    .ok_or_else(|| format!("{path}: {} has {} copies", path.root, copies.len()))?;
                match (copy.as_slice(), rest) {
                    ([one], []) => return self.entity_target(*one),
                    ([one], [Part::Field(f)]) => match (self.entity_target(*one)?, f.as_str()) {
                        (Target::Curve(_, c), "center" | "centre") => Target::Point(c),
                        (Target::Line(_, a, b), "start" | "end") => {
                            Target::Point(if f == "start" { a } else { b })
                        }
                        _ => return Err(format!("{path}: that copy has no part `{f}`")),
                    },
                    (many, []) => Target::Group(many.to_vec()),
                    _ => return Err(format!("{path}: copies of several curves have no parts")),
                }
            }
            (Obj::Used(ids), []) if ids.len() == 1 => return self.entity_target(ids[0]),
            (Obj::Used(ids), []) => Target::Group(ids.clone()),
            (Obj::Used(ids), [Part::Index(k), rest @ ..]) => {
                return self.entity_or_part(*ids.get(k - 1).ok_or_else(bad)?, rest, path);
            }
            (Obj::Used(ids), rest) if ids.len() == 1 => {
                return self.entity_or_part(ids[0], rest, path);
            }
            _ => return Err(bad()),
        })
    }

    /// Why a block or a copy can't stand where geometry is wanted.
    fn not_geometry(path: &Path, obj: &Obj) -> Option<String> {
        let name = &path.root;
        match obj {
            Obj::Block { .. } if !path.parts.is_empty() => Some(format!(
                "`{path}` is a block copy: copies take no relations or dimensions, so explode it \
                 first (`explode {path}`) to work with its curves"
            )),
            Obj::Block { .. } => Some(format!(
                "`{name}` is a block, not geometry: place a copy of it, or explode one"
            )),
            Obj::Copy(_) => Some(format!(
                "`{name}` is a block copy: copies take no relations or dimensions, so explode it \
                 first (`explode {name}`) to work with its curves"
            )),
            _ => None,
        }
    }

    fn kind_words(t: &Target) -> &'static str {
        match t {
            Target::Point(_) => "a point",
            Target::Line(..) | Target::Face(_) => "a line",
            Target::Curve(..) => "a circle or arc",
            Target::Area(_) => "an area",
            Target::Band(_) => "a set of walls",
            Target::Group(_) => "a group of curves",
        }
    }

    fn point(&self, path: &Path) -> R<EntityId> {
        match self.resolve(path)? {
            Target::Point(p) => Ok(p),
            t => Err(format!(
                "{path} is {}, not a point{}",
                Self::kind_words(&t),
                match t {
                    Target::Line(..) | Target::Face(_) =>
                        format!(" (try {path}.start or {path}.end)"),
                    Target::Curve(..) => format!(" (try {path}.center)"),
                    _ => String::new(),
                }
            )),
        }
    }

    /// A line: its id and its ends (a face: its first piece, between the face's ends).
    fn line(&self, path: &Path) -> R<(EntityId, EntityId, EntityId)> {
        match self.resolve(path)? {
            Target::Line(id, a, b) => Ok((id, a, b)),
            Target::Face(f) => {
                let face = self.face_now(f);
                Ok((face.pieces[0], face.start, face.end))
            }
            t => Err(format!("{path} is {}, not a line", Self::kind_words(&t))),
        }
    }

    /// A single entity: a point, line or curve.
    fn entity(&self, path: &Path) -> R<EntityId> {
        match self.resolve(path)? {
            Target::Point(id) | Target::Line(id, ..) | Target::Curve(id, _) => Ok(id),
            Target::Face(f) => Ok(self.face_now(f).pieces[0]),
            Target::Group(g) if g.len() == 1 => Ok(g[0]),
            t => Err(format!(
                "{path} is {}; name one of its parts",
                Self::kind_words(&t)
            )),
        }
    }

    fn curves(&self, path: &Path) -> R<Vec<EntityId>> {
        if path.parts.is_empty()
            && let Some(obj) = self.objs.get(&path.root)
        {
            if let Some(m) = Self::not_geometry(path, obj) {
                return Err(m);
            }
            return Ok(self.obj_curves(obj));
        }
        Ok(match self.resolve(path)? {
            Target::Point(id) | Target::Line(id, ..) | Target::Curve(id, _) => vec![id],
            Target::Face(f) => self.face_now(f).pieces,
            Target::Group(g) => g,
            t => {
                return Err(format!(
                    "{path} is {}; name its curves",
                    Self::kind_words(&t)
                ));
            }
        })
    }

    /// A rectangle's or room's corners now.
    fn corners_of(&self, obj: &Obj) -> [EntityId; 4] {
        match obj {
            Obj::Rect {
                faces,
                ring: Some(ring),
                ..
            } => self.ring_corners(faces, ring),
            Obj::Rect { corners, .. } => *corners,
            _ => [EntityId(0); 4],
        }
    }

    /// The corners of a rectangle's or room's inside, as they are.
    fn inside_of(&self, obj: &Obj) -> Vec<DVec2> {
        match obj {
            Obj::Rect {
                faces,
                ring: Some(_),
                ..
            } => (0..4).map(|i| self.corner_at(faces, i)).collect(),
            _ => self.corners_of(obj).iter().map(|c| self.at(*c)).collect(),
        }
    }

    fn define(&mut self, name: &str, line: usize, obj: Obj) {
        self.objs.insert(name.to_owned(), obj);
        self.lines_of.insert(name.to_owned(), line);
        self.steps_of.insert(name.to_owned(), self.step);
    }

    fn face(&mut self, line: EntityId, start: EntityId, end: EntityId) -> usize {
        self.faces.push(Face {
            pieces: vec![line],
            start,
            end,
            partner: None,
            wall: None,
        });
        self.faces.len() - 1
    }

    fn pair(&mut self, a: usize, b: usize) {
        self.faces[a].partner = Some(b);
        self.faces[b].partner = Some(a);
    }

    fn fix(&mut self, line: usize, p: EntityId) -> R<()> {
        self.relations(line, vec![json!({ "type": "fix", "point": s(p) })])
    }

    /// Draw dimensions and notes by architectural practice, at the scale the drawing is at.
    pub fn architectural(&mut self) -> R<()> {
        let style = self.doc().draft_style();
        // (Not over a style the user has given it.)
        let given = drift_core::DraftStyle {
            scale: 1.0,
            ..style
        } != drift_core::DraftStyle::default();
        if !given {
            self.exec(
                "set_scale",
                json!({ "scale": style.scale, "style": "architectural" }),
            )?;
        }
        Ok(())
    }

    /// The drawing's scale, saying what it does to what was drawn before.
    pub fn scale(&mut self, ln: usize, n: f64, text: &str) -> R<()> {
        let doc = self.doc();
        let was = doc.draft_style().scale;
        let drawn = doc.texts().next().is_some()
            || doc.constraints().any(|(_, c)| c.is_dimension())
            || doc.sheets().next().is_some();
        self.exec("set_scale", json!({ "scale": n }))?;
        if drawn && was != n {
            self.note(
                ln,
                format!(
                    "the whole drawing is now at {text}: dimensions already there change size \
                     with it, text already there doesn't"
                ),
            );
        }
        Ok(())
    }

    /// Run a statement. Errors are plain messages; the caller adds the line.
    pub fn statement(&mut self, st: &Statement) -> R<()> {
        self.line = st.line;
        self.sizing = match &st.stmt {
            Stmt::Room { name, .. } | Stmt::Wall { name, .. } => Some(name.clone()),
            _ => None,
        };
        if matches!(st.stmt, Stmt::Grid { .. }) && st.layer.is_none() && !self.layer_said {
            self.plan_grid(st.line)?;
        }
        let sorted = (st.layer.is_none() && !self.layer_said)
            .then(|| self.plan_layer(&st.stmt))
            .flatten();
        self.sorting = sorted.is_some();
        if let Some(on) = sorted {
            self.plan_refuses(&st.stmt, on)?;
        }
        let layer = st.layer.clone().or(sorted.map(|l| self.layer_arg(l)));
        let previous = if let Some(l) = &layer {
            let current = self.doc().current_layer();
            self.exec("layers", json!({ "current": l }))?;
            Some(current)
        } else {
            None
        };
        let said = self.layer_said;
        self.layer_said |= previous.is_some();
        self.lower(st)?;
        if previous.is_some() {
            self.layer_said = said;
        }
        if let Some(prev) = previous {
            self.exec("layers", json!({ "current": self.layer_arg(prev) }))?;
        }
        Ok(())
    }

    fn lower(&mut self, st: &Statement) -> R<()> {
        let ln = st.line;
        match &st.stmt {
            Stmt::Let { name, value, kind } => {
                let existing = self
                    .doc()
                    .variable_named(name)
                    .and_then(|id| self.doc().variable(id))
                    .map(|v| v.kind);
                let kind = match kind {
                    Some(k) => Some(*k),
                    None if existing.is_some() => None,
                    None => Some(self.infer_kind(value)),
                };
                let as_kind = match kind.or(match existing {
                    Some(VKind::Angle) => Some(VarKind::Angle),
                    Some(VKind::Number) => Some(VarKind::Number),
                    _ => None,
                }) {
                    Some(VarKind::Angle) => VKind::Angle,
                    Some(VarKind::Number) => VKind::Number,
                    _ => VKind::Length,
                };
                let mut item = json!({ "name": name, "value": self.val_as(value, as_kind) });
                if let Some(k) = kind {
                    item["kind"] = json!(match k {
                        VarKind::Length => "length",
                        VarKind::Angle => "angle",
                        VarKind::Number => "number",
                    });
                }
                self.exec("set_variables", json!({ "set": [item] }))?;
            }
            Stmt::Layer {
                name,
                color,
                weight,
                line,
                hidden,
                locked,
            } => {
                let mut props = json!({ "name": name, "visible": !hidden, "locked": locked });
                if let Some(c) = color {
                    props["color"] = json!(c);
                }
                if let Some(w) = weight {
                    props["weight_mm"] = json!(self.eval(w, VKind::Number)?);
                }
                if let Some(t) = line {
                    let t = match t.to_lowercase().as_str() {
                        "centre" | "center" => "center".to_owned(),
                        "solid" => "continuous".to_owned(),
                        other => other.to_owned(),
                    };
                    props["line_type"] = json!(t);
                }
                let exists = self
                    .doc()
                    .layers()
                    .any(|(_, l)| l.name.eq_ignore_ascii_case(name));
                if exists {
                    props["layer"] = json!(name);
                    self.exec("layers", json!({ "update": [props] }))?;
                } else {
                    self.exec("layers", json!({ "create": [props] }))?;
                }
            }
            Stmt::Scale { n, text } => self.scale(ln, *n, text)?,
            Stmt::PlanLayers { aia } => self.plan_layers(ln, *aia)?,
            Stmt::On(l) => {
                self.layer_said = true;
                self.exec("layers", json!({ "current": l }))?;
            }
            Stmt::Point { name, at, fixed } => {
                let v = self.exec(
                    "add_geometry",
                    json!({ "items": [{ "type": "point", "at": self.pos_arg(at)? }] }),
                )?;
                let id = eid(&v["created"][0]["id"])?;
                if *fixed {
                    self.fix(ln, id)?;
                }
                self.define(name, ln, Obj::Point(id));
            }
            Stmt::Line {
                name,
                from,
                to,
                length,
                fixed,
                construction,
            } => {
                let v = self.exec(
                    "add_geometry",
                    json!({ "items": [{ "type": "line", "from": self.pos_arg(from)?, "to": self.pos_arg(to)? }], "construction": construction }),
                )?;
                let c = &v["created"][0];
                let (id, a, b) = (eid(&c["id"])?, eid(&c["a"])?, eid(&c["b"])?);
                if let Some(l) = length {
                    self.dims(vec![
                        json!({ "type": "length", "line": s(id), "value": self.val(l) }),
                    ])?;
                }
                if *fixed {
                    self.fix(ln, a)?;
                }
                self.define(name, ln, Obj::Line(id, a, b));
            }
            Stmt::Polyline {
                name,
                points,
                closed,
                construction,
            } => {
                let pts: Vec<Value> = points.iter().map(|p| self.pos_arg(p)).collect::<R<_>>()?;
                let v = self.exec(
                    "add_geometry",
                    json!({ "items": [{ "type": "polyline", "points": pts, "closed": closed }], "construction": construction }),
                )?;
                let c = &v["created"][0];
                self.define(
                    name,
                    ln,
                    Obj::Poly {
                        lines: ids(&c["lines"])?,
                        points: ids(&c["points"])?,
                    },
                );
            }
            Stmt::Rect {
                name,
                w,
                h,
                at,
                centred,
                about,
                fixed,
                construction,
            } => {
                let (wv, hv) = (self.len(w)?, self.len(h)?);
                let mut corner = self.xy(at)?;
                if *centred {
                    corner -= DVec2::new(wv, hv) / 2.0;
                }
                let (faces, corners) = self.rectangle(corner, wv, hv, *construction, true)?;
                if !about {
                    self.size_dims(&faces, w, h)?;
                }
                if *fixed {
                    self.fix(ln, corners[0])?;
                }
                self.define(
                    name,
                    ln,
                    Obj::Rect {
                        faces,
                        corners,
                        ring: None,
                        outer: None,
                    },
                );
            }
            Stmt::Circle {
                name,
                size,
                diameter,
                at,
                fixed,
                construction,
            } => {
                let mut r = self.len(size)?;
                if *diameter {
                    r /= 2.0;
                }
                let v = self.exec(
                    "add_geometry",
                    json!({ "items": [{ "type": "circle", "center": self.pos_arg(at)?, "radius": r }], "construction": construction }),
                )?;
                let c = &v["created"][0];
                let (id, center) = (eid(&c["id"])?, eid(&c["center"])?);
                self.dims(vec![json!({ "type": if *diameter { "diameter" } else { "radius" }, "curve": s(id), "value": self.val(size) })])?;
                if *fixed {
                    self.fix(ln, center)?;
                }
                self.define(name, ln, Obj::Circle(id, center));
            }
            Stmt::Arc {
                name,
                centre,
                from,
                to,
                construction,
            } => {
                let v = self.exec(
                    "add_geometry",
                    json!({ "items": [{ "type": "arc", "center": self.pos_arg(centre)?, "start": self.pos_arg(from)?, "end": self.pos_arg(to)? }], "construction": construction }),
                )?;
                let c = &v["created"][0];
                self.define(
                    name,
                    ln,
                    Obj::Arc {
                        id: eid(&c["id"])?,
                        center: eid(&c["center"])?,
                        start: eid(&c["start"])?,
                        end: eid(&c["end"])?,
                    },
                );
            }
            Stmt::Room {
                name,
                w,
                h,
                place,
                walls,
                fixed,
            } => self.room(ln, name, w, h, place, walls, *fixed)?,
            Stmt::Wall {
                name,
                from,
                to,
                thick,
                side,
                length,
                fixed,
            } => {
                self.wall(ln, name, from, to, thick, *side, length.as_ref(), *fixed)?;
            }
            Stmt::Opening {
                kind,
                name,
                width,
                host,
                along,
                hinge_left,
                swing_in,
            } => self.opening(
                ln,
                *kind,
                name,
                width,
                host,
                along,
                (*hinge_left, *swing_in),
            )?,
            Stmt::Grid {
                name,
                axis,
                labels,
                spacing,
                length,
                at,
                fixed,
            } => {
                self.grid(
                    ln,
                    name,
                    *axis,
                    labels,
                    spacing,
                    length,
                    at.as_ref(),
                    *fixed,
                )?;
            }
            Stmt::Array {
                name,
                of,
                kind,
                plain,
            } => self.array(ln, name, of, kind, *plain)?,
            Stmt::Relation { rel, args, at } => self.relation(ln, *rel, args, at.as_ref())?,
            Stmt::Dim {
                kind,
                a,
                b,
                at,
                dir,
                value,
                reference,
            } => {
                let to = [b.as_ref(), at.as_ref()];
                self.dimension(*kind, a, to, *dir, value.as_ref(), *reference)?;
            }
            Stmt::DimPlan { sides } => self.dim_plan(ln, sides)?,
            Stmt::DimRoom { of } => self.dim_room(ln, of)?,
            Stmt::Label {
                of,
                text,
                height,
                centred,
            } => self.label(ln, of, text, height.as_ref(), *centred)?,
            Stmt::Text {
                text,
                at,
                height,
                align,
                angle,
                font,
                bold,
                italic,
            } => {
                let mut args = json!({ "text": text, "at": xy(self.xy(at)?) });
                if let Some(f) = font {
                    args["font"] = json!(f);
                }
                if *bold {
                    args["bold"] = json!(true);
                }
                if *italic {
                    args["italic"] = json!(true);
                }
                if let Some(h) = height {
                    args["height"] = json!(self.len(h)?);
                }
                if let Some(a) = align {
                    args["align"] = json!(a.to_lowercase());
                }
                if let Some(a) = angle {
                    args["angle"] = json!(self.eval(a, VKind::Angle)?);
                }
                self.exec("add_text", args)?;
            }
            Stmt::Hatch {
                of,
                pattern,
                scale,
                angle,
                color,
            } => {
                let mut base =
                    json!({ "kind": "hatch", "pattern": pattern.as_deref().unwrap_or("ANSI31") });
                if let Some(sc) = scale {
                    base["scale"] = json!(self.eval(sc, VKind::Number)?);
                }
                if let Some(a) = angle {
                    base["angle"] = json!(self.eval(a, VKind::Angle)?);
                }
                if let Some(c) = color {
                    base["color"] = json!(c);
                }
                self.fill_at(of, base)?;
            }
            Stmt::Fill { of, color, opacity } => {
                let mut base = json!({ "kind": "solid" });
                if let Some(c) = color {
                    base["color"] = json!(c);
                }
                if let Some(o) = opacity {
                    base["opacity"] = json!(self.eval(o, VKind::Number)?);
                }
                self.fill_at(of, base)?;
            }
            Stmt::Trim { what, inside, by } => self.trim(ln, what, *inside, by)?,
            Stmt::Use { ids: list, name } => {
                let found: Vec<EntityId> = list
                    .iter()
                    .map(|p| self.entity_or_any(p))
                    .collect::<R<_>>()?;
                self.define(name, ln, Obj::Used(found));
            }
            Stmt::Block { name, of, base } => self.block(ln, name, of, base.as_ref())?,
            Stmt::Place {
                name,
                what,
                spot,
                angle,
                mirror,
                scale,
                ty,
                values,
            } => self.place(
                ln,
                name,
                what,
                spot,
                &Look {
                    angle: angle.as_ref(),
                    mirror: *mirror,
                    scale: scale.as_ref(),
                    ty: ty.as_deref(),
                    values,
                },
            )?,
            Stmt::Insert {
                name,
                path,
                block,
                linked,
            } => {
                let mut args = json!({ "op": "insert_file", "path": path });
                if *linked {
                    args["link"] = json!(true);
                }
                if let Some(b) = block {
                    args["name"] = json!(b);
                }
                let v = self.exec("blocks", args)?;
                let id = v["block"]
                    .as_str()
                    .ok_or("the block could not be added")?
                    .to_owned();
                self.define(name, ln, Obj::Block { id, copy: None });
            }
            Stmt::Save { block, path, ty } => {
                let id = match self.objs.get(&block.root) {
                    Some(Obj::Block { id, .. }) => id.clone(),
                    _ => block.root.clone(),
                };
                let mut args = json!({ "op": "save_file", "block": id, "path": path });
                if let Some(ty) = ty {
                    args["type"] = json!(ty);
                }
                self.exec("blocks", args)?;
            }
            Stmt::Type { copy, ty } => {
                let id = match (self.objs.get(&copy.root), copy.parts.as_slice()) {
                    (Some(Obj::Copy(id)), []) => id.clone(),
                    (Some(Obj::Block { copy: c, .. }), [Part::Field(f)]) if f == "copy" => {
                        c.clone().ok_or_else(|| no_copy(copy))?
                    }
                    (Some(_), _) => return Err(format!("`{copy}` isn't a block copy")),
                    (None, _) => copy.root.clone(),
                };
                let args = match ty {
                    TypeWord::Is(name) => {
                        json!({ "op": "set_type", "copies": [id], "type": name })
                    }
                    TypeWord::None => {
                        json!({ "op": "set_type", "copies": [id], "type": null })
                    }
                    TypeWord::Save(name) => {
                        json!({ "op": "save_type", "copies": [id], "name": name })
                    }
                };
                self.exec("blocks", args)?;
            }
            Stmt::Values { copy, values } => {
                let id = match (self.objs.get(&copy.root), copy.parts.as_slice()) {
                    (Some(Obj::Copy(id)), []) => id.clone(),
                    (Some(Obj::Block { copy: c, .. }), [Part::Field(f)]) if f == "copy" => {
                        c.clone().ok_or_else(|| no_copy(copy))?
                    }
                    (Some(_), _) => return Err(format!("`{copy}` isn't a block copy")),
                    (None, _) => copy.root.clone(),
                };
                let args = if values.is_empty() {
                    json!({ "op": "reset_values", "copies": [id] })
                } else {
                    json!({
                        "op": "set_values",
                        "copies": [id],
                        "values": values_arg(values),
                        "plain_lengths_mm": self.unit().mm_per_unit(),
                    })
                };
                self.exec("blocks", args)?;
            }
            Stmt::Explode { copy, to_group } => {
                let (id, name) = match (self.objs.get(&copy.root), copy.parts.as_slice()) {
                    (Some(Obj::Copy(id)), []) => (id.clone(), Some(copy.root.clone())),
                    (Some(Obj::Block { copy: c, .. }), [Part::Field(f)]) if f == "copy" => {
                        (c.clone().ok_or_else(|| no_copy(copy))?, None)
                    }
                    (Some(_), _) => return Err(format!("`{copy}` isn't a block copy")),
                    (None, _) => (copy.root.clone(), None),
                };
                let v = self.exec(
                    "blocks",
                    json!({ "op": "explode", "copies": [id], "to_group": to_group }),
                )?;
                let created = ids(&v["created"])?;
                if let Some(Obj::Block { copy: c, .. }) = self.objs.get_mut(&copy.root) {
                    *c = None;
                }
                if let Some(name) = name {
                    self.define(&name, ln, Obj::Used(created));
                    self.exploded.insert(name);
                }
            }
        }
        Ok(())
    }

    /// `block name of shapes [base p]`: Make block, by the `blocks` tool.
    fn block(&mut self, ln: usize, name: &str, of: &[Path], base: Option<&Pos>) -> R<()> {
        let mut curves = Vec::new();
        for p in of {
            curves.extend(self.curves_now(p)?);
        }
        curves.sort_unstable();
        curves.dedup();
        if curves.is_empty() {
            return Err(format!(
                "{} has no curves to make a block of",
                of.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let mut args = json!({
            "op": "make",
            "ids": curves.iter().map(|c| s(*c)).collect::<Vec<_>>(),
            "name": name,
        });
        if let Some(b) = base {
            args["base"] = xy(self.xy(b)?);
        }
        let v = self.exec("blocks", args)?;
        let id = v["block"]
            .as_str()
            .ok_or("the block could not be made")?
            .to_owned();
        let copy = v["copy"]["id"].as_str().map(str::to_owned);
        // (Its shapes are gone: a block's curves aren't the drawing's.)
        for p in of {
            if p.parts.is_empty() {
                self.objs.remove(&p.root);
                self.trimmed_into.remove(&p.root);
            }
        }
        self.define(name, ln, Obj::Block { id, copy });
        Ok(())
    }

    /// A name's curves as they are now: the ones left of it, and the pieces trims cut off them.
    fn curves_now(&self, p: &Path) -> R<Vec<EntityId>> {
        let mut out = self.curves(p)?;
        if p.parts.is_empty()
            && let Some(more) = self.trimmed_into.get(&p.root)
        {
            out.extend(more);
        }
        let doc = self.doc();
        out.retain(|c| doc.get(*c).is_some_and(|e| !e.kind.is_point()));
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// The inside of a shape's curves, as `trim_extend_split` takes it (`inside_of`).
    fn area_json(&self, curves: &[EntityId]) -> Option<Value> {
        let area = self.s.editor.closed_area(curves)?;
        Some(json!(
            area.loops
                .iter()
                .map(|lp| lp.iter().map(|p| json!([p.x, p.y])).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        ))
    }

    /// `trim what inside by`: every piece of `what` on that side of `by`, cut by `by` alone.
    fn trim(&mut self, ln: usize, what: &Path, inside: bool, by: &Path) -> R<()> {
        let (a, b) = (self.curves_now(what)?, self.curves_now(by)?);
        let Some(&first) = a.first() else {
            return Err(format!("{what} has no curves left to trim"));
        };
        if b.is_empty() {
            return Err(format!("{by} has no curves left to trim by"));
        }
        // `by`'s inside as it was before this script first trimmed it, else as it is.
        let area = match self
            .trim_areas
            .get(&by.root)
            .filter(|_| by.parts.is_empty())
        {
            Some(a) => a.clone(),
            None => self.area_json(&b).ok_or(format!(
                "{by} isn't closed: trim … inside needs a closed shape"
            ))?,
        };
        // And `what`'s, before it is cut, for a later line that trims by it.
        if what.parts.is_empty()
            && !self.trim_areas.contains_key(&what.root)
            && let Some(own) = self.area_json(&a)
        {
            self.trim_areas.insert(what.root.clone(), own);
        }
        if by.parts.is_empty() {
            self.trim_areas
                .entry(by.root.clone())
                .or_insert(area.clone());
        }
        let cut_by = area.clone();
        let ids: Vec<Value> = a[1..].iter().map(|c| s(*c)).collect();
        let by_ids: Vec<Value> = b.iter().map(|c| s(*c)).collect();
        let v = self.exec(
            "trim_extend_split",
            json!({
                "id": s(first),
                "ids": ids,
                "remove": if inside { "inside" } else { "outside" },
                "by": by_ids,
                "inside_of": area,
            }),
        )?;
        let made: Vec<EntityId> = v["made"]
            .as_array()
            .into_iter()
            .flatten()
            .map(eid)
            .collect::<R<_>>()?;
        if what.parts.is_empty() {
            let cut = label::Trimmed::new(&what.root, inside, &cut_by);
            self.trims.push(cut);
            self.trimmed_into
                .entry(what.root.clone())
                .or_default()
                .extend(made);
        }
        if v["trimmed"].as_u64() == Some(0) {
            let side = if inside { "inside" } else { "outside" };
            self.warnings.push(json!({
                "line": ln,
                "warning": format!("{what} has nothing {side} {by}: nothing was trimmed"),
            }));
        }
        for why in v["skipped"].as_array().into_iter().flatten() {
            self.warnings.push(json!({
                "line": ln,
                "warning": format!("a piece of {what} wasn't trimmed: {}", why.as_str().unwrap_or("")),
            }));
        }
        Ok(())
    }

    fn entity_or_any(&self, p: &Path) -> R<EntityId> {
        match self.resolve(p)? {
            Target::Point(id) | Target::Line(id, ..) | Target::Curve(id, _) => Ok(id),
            Target::Group(g) if g.len() == 1 => Ok(g[0]),
            _ => Err(format!("{p} isn't one entity")),
        }
    }

    fn infer_kind(&self, value: &Expr) -> VarKind {
        let t = &self.text_of(value);
        if t.contains('°') || t.contains("deg") || t.contains("rad") {
            return VarKind::Angle;
        }
        if value.plain().is_some() || self.s.editor.evaluate_text(t, VKind::Length).is_ok() {
            return VarKind::Length;
        }
        if self.s.editor.evaluate_text(t, VKind::Angle).is_ok() {
            VarKind::Angle
        } else {
            VarKind::Number
        }
    }

    /// A rectangle's faces (south, east, north, west) and corners (sw, se, ne, nw).
    fn rectangle(
        &mut self,
        corner: DVec2,
        w: f64,
        h: f64,
        construction: bool,
        join: bool,
    ) -> R<([usize; 4], [EntityId; 4])> {
        let v = self.exec(
            "add_geometry",
            json!({ "items": [{ "type": "rectangle", "corner": xy(corner), "width": w, "height": h }], "construction": construction, "join": join }),
        )?;
        let c = &v["created"][0];
        let side = |k: &str| eid(&c["sides"][k]);
        let corner = |k: &str| eid(&c["corners"][k]);
        let corners = [
            corner("bottom_left")?,
            corner("bottom_right")?,
            corner("top_right")?,
            corner("top_left")?,
        ];
        let sides = [side("bottom")?, side("right")?, side("top")?, side("left")?];
        let faces = [0, 1, 2, 3].map(|i| self.face(sides[i], corners[i], corners[(i + 1) % 4]));
        Ok((faces, corners))
    }

    fn size_dims(&mut self, faces: &[usize; 4], w: &Expr, h: &Expr) -> R<()> {
        let (s0, s3) = (&self.faces[faces[0]], &self.faces[faces[3]]);
        let dims = vec![
            json!({ "type": "distance", "a": s(s0.start), "b": s(s0.end), "value": self.val(w) }),
            json!({ "type": "distance", "a": s(s3.end), "b": s(s3.start), "value": self.val(h) }),
        ];
        self.dims(dims)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn room(
        &mut self,
        ln: usize,
        name: &str,
        w: &Expr,
        h: &Expr,
        place: &Place,
        walls: &Option<(Expr, WallSide)>,
        fixed: bool,
    ) -> R<()> {
        if let Some((t, side)) = walls {
            return self.walled_room(ln, name, w, h, place, (t, *side), fixed);
        }
        let (wv, hv) = (self.len(w)?, self.len(h)?);
        // Beside another room: (shared side here, the face it's on, the other room's sw corner, side).
        let mut beside = None;
        let corner = match place {
            Place::At(p) => self.xy(p)?,
            Place::Beside(side, other) => {
                let Some(Obj::Rect {
                    faces,
                    corners,
                    outer,
                    ..
                }) = self.objs.get(&other.root).cloned()
                else {
                    return Err(format!("{other} isn't a room"));
                };
                let (k, here) = match side {
                    Side::Right => (1, 3),
                    Side::Left => (3, 1),
                    Side::Above => (2, 0),
                    Side::Below => (0, 2),
                };
                let base = match outer {
                    Some((of, _)) => of[k],
                    None => faces[k],
                };
                let b = self.at(self.face_now(base).start);
                let sw = self.at(corners[0]);
                if self.faces[base].wall.is_some() {
                    self.notes.push(json!({ "line": ln, "note": format!(
                        "{name} is placed against {other} but won't follow it: {name} has no walls, \
                         and walls relate only to other walls"
                    ) }));
                } else {
                    beside = Some((here, base, corners[0], *side));
                }
                match side {
                    Side::Right => DVec2::new(b.x, sw.y),
                    Side::Left => DVec2::new(b.x - wv, sw.y),
                    Side::Above => DVec2::new(sw.x, b.y),
                    Side::Below => DVec2::new(sw.x, b.y - hv),
                }
            }
        };
        let (mut faces, corners) = self.rectangle(corner, wv, hv, false, false)?;
        self.size_dims(&faces, w, h)?;
        if let Place::At(Pos::Ref(p)) = place {
            let at = self.point(p)?;
            if self.s.editor.is_build(at) {
                self.notes.push(json!({ "line": ln, "note": format!(
                    "{name} is placed at {p} but won't follow it: walls relate only to other walls"
                ) }));
            } else {
                self.relations(
                    ln,
                    vec![json!({ "type": "coincident", "a": s(at), "b": s(corners[0]) })],
                )?;
            }
        }
        if let Some((here, base, other_sw, side)) = beside {
            let base_line = self.faces[base].pieces[0];
            let align = if matches!(side, Side::Right | Side::Left) {
                "horizontal"
            } else {
                "vertical"
            };
            let gone = vec![s(self.faces[faces[here]].pieces[0])];
            self.exec("delete", json!({ "ids": gone }))?;
            let mut rels = vec![json!({ "type": align, "a": s(corners[0]), "b": s(other_sw) })];
            rels.extend(
                [corners[here], corners[(here + 1) % 4]]
                    .iter()
                    .map(|p| json!({ "type": "on_curve", "point": s(*p), "curve": s(base_line) })),
            );
            self.relations(ln, rels)?;
            // That side is now the other room's.
            faces[here] = base;
        } else if fixed {
            self.fix(ln, corners[0])?;
        }
        self.rooms.push(name.to_owned());
        self.define(
            name,
            ln,
            Obj::Rect {
                faces,
                corners,
                outer: None,
                ring: None,
            },
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn grid(
        &mut self,
        ln: usize,
        name: &str,
        axis: Axis,
        labels: &[String],
        spacing: &Spacing,
        length: &Expr,
        at: Option<&Pos>,
        fixed: bool,
    ) -> R<()> {
        let origin = match at {
            Some(p) => self.xy(p)?,
            None => DVec2::ZERO,
        };
        let len = self.len(length)?;
        let gaps: Vec<&Expr> = match spacing {
            Spacing::Every(e) => vec![e; labels.len().saturating_sub(1)],
            Spacing::List(l) => l.iter().collect(),
        };
        let mut offsets = vec![0.0];
        for g in &gaps {
            let last = *offsets.last().unwrap_or(&0.0);
            offsets.push(last + self.len(g)?);
        }
        let cols = axis == Axis::Cols;
        let items: Vec<Value> = offsets
            .iter()
            .map(|o| {
                let (a, b) = if cols {
                    (origin + DVec2::new(*o, 0.0), origin + DVec2::new(*o, len))
                } else {
                    (origin + DVec2::new(0.0, *o), origin + DVec2::new(len, *o))
                };
                json!({ "type": "line", "from": xy(a), "to": xy(b) })
            })
            .collect();
        let v = self.exec("add_geometry", json!({ "items": items, "join": false }))?;
        let made: Vec<(EntityId, EntityId)> = v["created"]
            .as_array()
            .ok_or("no grid lines")?
            .iter()
            .map(|c| Ok((eid(&c["id"])?, eid(&c["a"])?)))
            .collect::<R<_>>()?;
        self.exec(
            "set_construction",
            json!({ "ids": made.iter().map(|(l, _)| s(*l)).collect::<Vec<_>>(), "style": "centre_line" }),
        )?;
        let (first, start) = made[0];
        let mut dims =
            vec![json!({ "type": "length", "line": s(first), "value": self.val(length) })];
        let mut rels = Vec::new();
        for (k, (l, a)) in made.iter().enumerate().skip(1) {
            rels.push(json!({ "type": "equal", "a": s(first), "b": s(*l) }));
            rels.push(json!({ "type": if cols { "horizontal" } else { "vertical" }, "a": s(start), "b": s(*a) }));
            dims.push(json!({ "type": if cols { "horizontal" } else { "vertical" }, "a": s(made[k - 1].1), "b": s(*a), "value": self.val(gaps[k - 1]) }));
        }
        self.relations(ln, rels)?;
        self.dims(dims)?;
        if fixed {
            self.fix(ln, start)?;
        }
        // Labels just past the lines' far (or near) ends.
        let h = self.doc().draft_style().text_world_height();
        for (o, label) in offsets.iter().zip(labels) {
            let (at, align) = if cols {
                (origin + DVec2::new(*o, len + h), "center")
            } else {
                (origin + DVec2::new(-h, *o - h / 2.0), "right")
            };
            self.exec(
                "add_text",
                json!({ "text": label, "at": xy(at), "align": align }),
            )?;
        }
        let axes: Vec<(String, EntityId)> = labels
            .iter()
            .cloned()
            .zip(made.iter().map(|(l, _)| *l))
            .collect();
        match self.objs.get_mut(name) {
            Some(Obj::Grid(have)) => have.extend(axes),
            _ => self.define(name, ln, Obj::Grid(axes)),
        }
        Ok(())
    }

    /// The point that places a single circle or point (its centre), for keeping copies in line.
    fn anchor(&self, curves: &[EntityId]) -> Option<EntityId> {
        match curves {
            [one] => match self.doc().get(*one).map(|e| e.kind) {
                Some(EntityKind::Circle { center, .. }) => Some(center),
                Some(EntityKind::Point(_)) => Some(*one),
                _ => None,
            },
            _ => None,
        }
    }

    /// The names every line refers to, for [`array`](Self::array).
    pub fn note_uses(&mut self, statements: &[Statement]) {
        for (step, st) in statements.iter().enumerate() {
            if let Stmt::Array { name, of, .. } = &st.stmt {
                self.array_of.insert(name.clone(), of.clone());
            }
            let up = matches!(
                st.stmt,
                Stmt::Block { .. } | Stmt::Explode { .. } | Stmt::Trim { .. }
            );
            let of = paths_of(&st.stmt).into_iter();
            self.uses.extend(of.map(|p| (step, st.line, p.clone(), up)));
        }
    }

    /// The line after `ln` that needs array `name`'s copies to be geometry of their own, or
    /// uses up what it copies, `src`; and which of the two it does.
    fn needs_plain(&self, name: &str, of: &Path, src: &[EntityId]) -> Option<(usize, bool)> {
        // (`[1]` of an array is what it is of.)
        let original = |p: &Path| p.parts.first() == Some(&Part::Index(1));
        let drawn = |p: &Path| (self.curves(p)).is_ok_and(|c| c.iter().any(|c| src.contains(c)));
        let takes = |p: &Path| {
            // (Also by the name of an array yet to be made of it.)
            let mut p = p;
            for _ in 0..=self.array_of.len() {
                if p.root == of.root || (p.root == name && original(p)) || drawn(p) {
                    return true;
                }
                match self.array_of.get(&p.root) {
                    Some(of) if p.root != name && (p.parts.is_empty() || original(p)) => p = of,
                    _ => return false,
                }
            }
            false
        };
        (self.uses.iter())
            .filter(|(step, ..)| *step > self.step)
            .find_map(|(_, line, p, up)| {
                if p.root == name && !original(p) {
                    return Some((*line, false));
                }
                (*up && takes(p)).then_some((*line, true))
            })
    }

    /// `name` as an array that follows `src`, by what `args` say; None if it can't be one, or
    /// a later line changes a copy of it (which is noted).
    fn live_array(
        &mut self,
        ln: usize,
        name: &str,
        of: &Path,
        src: &[EntityId],
        args: Value,
    ) -> R<Option<Vec<EntityId>>> {
        if let Some((line, up)) = self.needs_plain(name, of, src) {
            let does = if up {
                format!("uses up {of}")
            } else {
                "works on them".into()
            };
            self.notes.push(json!({ "line": ln, "note": format!(
                "{name} is plain copies, which don't follow {of}: line {line} {does}"
            ) }));
            return Ok(None);
        }
        if let Some(why) = super::super::arrays::why_plain(&self.s.editor, src) {
            self.notes.push(json!({ "line": ln, "note": format!(
                "{name} is plain copies: an array {why} doesn't follow its source"
            ) }));
            return Ok(None);
        }
        let v = self.exec("transform", args)?;
        if let Some(note) = v.get("note").filter(|_| v.get("array").is_none()) {
            self.notes.push(json!({ "line": ln, "note": note }));
        }
        if let Some(id) = v.get("array") {
            let id = super::super::arrays::array_id(self.doc(), id)?;
            self.arrays.push((name.to_owned(), id));
        }
        Ok(Some(ids(&v["created"])?))
    }

    /// A count for an array: as typed where it uses variables and is a number.
    fn array_count(&self, e: &Expr) -> R<Value> {
        let n = self.count(e)?;
        let text = e.plain().is_none() && self.eval(e, VKind::Number).is_ok();
        Ok(if text {
            json!(self.text_of(e))
        } else {
            json!(n)
        })
    }

    fn array(&mut self, ln: usize, name: &str, of: &Path, kind: &ArrayKind, plain: bool) -> R<()> {
        let plain = plain || self.s.plain_arrays;
        let src = self.curves(of)?;
        let n = src.len();
        let chunk = |made: &[EntityId]| -> Vec<Vec<EntityId>> {
            made.chunks(n.max(1)).map(<[EntityId]>::to_vec).collect()
        };
        let list = |v: &[EntityId]| v.iter().map(|i| s(*i)).collect::<Vec<_>>();
        // (One by itself is nothing to array; two directions the same way are no grid.)
        let live = match kind {
            ArrayKind::Grid { first, second, up } => {
                let across = second.as_ref().filter(|(c, _)| self.count(c).is_ok_and(|c| c > 1));
                let one = self.count(&first.0)? < 2 && across.is_none();
                (!one && !(*up && across.is_some())).then(|| -> R<Value> {
                    let mut args = json!({
                        "op": "linear_array", "ids": list(&src),
                        "count": self.array_count(&first.0)?, "spacing": self.val(&first.1),
                        "direction": if *up { 90.0 } else { 0.0 },
                        // (Columns are dimensioned, as grid lines are.)
                        "dimension": self.anchor(&src).is_some(),
                    });
                    if let Some((c, d)) = across {
                        args["rows"] = json!({ "count": self.array_count(c)?, "spacing": self.val(d) });
                    }
                    Ok(args)
                })
            }
            ArrayKind::By(c, by) => (self.count(c)? > 1).then(|| {
                let by = xy(self.xy(by)?);
                Ok(json!({ "op": "linear_array", "ids": list(&src), "by": by, "count": self.array_count(c)? }))
            }),
            ArrayKind::Around(c, about, angle) => (self.count(c)? > 1).then(|| {
                let mut args = json!({ "op": "circular_array", "ids": list(&src),
                    "about": xy(self.xy(about)?), "count": self.array_count(c)? });
                if let Some(a) = angle {
                    args["angle"] = self.val_as(a, VKind::Angle);
                }
                Ok(args)
            }),
            // (Always: plain copies are set out the same.)
            ArrayKind::Along {
                count,
                spacing,
                path,
                level,
            } => {
                let on = *(self.curves(path)?.first()).ok_or(format!("{path} has no curve"))?;
                let mut args = json!({ "op": "path_array", "ids": list(&src), "along": s(on),
                    "count": self.array_count(count)?, "align": !level });
                if let Some(x) = spacing {
                    args["spacing"] = self.val(x);
                }
                Some(Ok(args))
            }
        };
        // (More than an array may have are plain copies.)
        let places = match kind {
            ArrayKind::Grid { first, second, .. } => {
                let rows = second.as_ref().map_or(Ok(1), |(c, _)| self.count(c))?;
                self.count(&first.0)? * rows
            }
            ArrayKind::By(c, _) | ArrayKind::Around(c, ..) => self.count(c)?,
            ArrayKind::Along { .. } => 0,
        };
        let many = places > drift_core::arrays::MOST_PLACES as usize;
        if many && !plain {
            self.notes.push(json!({ "line": ln, "note": format!(
                "{name} is plain copies: {places} are more than an array may have ({})",
                drift_core::arrays::MOST_PLACES
            ) }));
        }
        if let Some(args) = live.filter(|_| !many) {
            let args = args?;
            let mut made = if plain {
                None
            } else {
                self.live_array(ln, name, of, &src, args.clone())?
            };
            if made.is_none() && matches!(kind, ArrayKind::Along { .. }) {
                let mut args = args;
                args["plain"] = json!(true);
                made = Some(ids(&self.exec("transform", args)?["created"])?);
            }
            if let Some(made) = made {
                let mut copies = vec![src.clone()];
                copies.extend(chunk(&made));
                self.define(name, ln, Obj::Array(copies));
                return Ok(());
            }
        }
        let copies = match kind {
            ArrayKind::Along { .. } => vec![src.clone()],
            ArrayKind::Grid { first, second, up } => {
                let (c1, d1) = (self.count(&first.0)?, self.len(&first.1)?);
                let step = if *up {
                    DVec2::new(0.0, d1)
                } else {
                    DVec2::new(d1, 0.0)
                };
                let mut copies = vec![src.clone()];
                if c1 > 1 {
                    let v = self.exec("transform", json!({ "op": "linear_array", "plain": true, "ids": list(&src), "by": xy(step), "count": c1 }))?;
                    copies.extend(chunk(&ids(&v["created"])?));
                }
                // Keep single circles in line and at their spacing.
                let anchors: Option<Vec<EntityId>> =
                    copies.iter().map(|c| self.anchor(c)).collect();
                if let Some(anchors) = &anchors {
                    let along = if *up { "vertical" } else { "horizontal" };
                    let mut rels = Vec::new();
                    let mut dims = Vec::new();
                    for w in anchors.windows(2) {
                        rels.push(json!({ "type": along, "a": s(w[0]), "b": s(w[1]) }));
                        dims.push(json!({ "type": if *up { "vertical" } else { "horizontal" }, "a": s(w[0]), "b": s(w[1]), "value": self.val(&first.1) }));
                    }
                    self.relations(ln, rels)?;
                    if !dims.is_empty() {
                        self.dims(dims)?;
                    }
                }
                if let Some((c2e, d2e)) = second {
                    let (c2, d2) = (self.count(c2e)?, self.len(d2e)?);
                    if c2 > 1 {
                        let row = copies.concat();
                        let v = self.exec("transform", json!({ "op": "linear_array", "plain": true, "ids": list(&row), "by": xy(DVec2::new(0.0, d2)), "count": c2 }))?;
                        let made = ids(&v["created"])?;
                        let per_row = copies.len();
                        let rows: Vec<Vec<EntityId>> = made
                            .chunks(row.len().max(1))
                            .map(<[EntityId]>::to_vec)
                            .collect();
                        for r in rows {
                            copies.extend(chunk(&r));
                        }
                        if let Some(anchors) = anchors {
                            let all: Option<Vec<EntityId>> =
                                copies.iter().map(|c| self.anchor(c)).collect();
                            if let Some(all) = all {
                                let mut rels = Vec::new();
                                let mut dims = Vec::new();
                                // Each row copies the one before with its spacing; its first
                                // copy is tied to the one below.
                                for k in (per_row..all.len()).step_by(per_row) {
                                    let below = all[k - per_row];
                                    rels.push(json!({ "type": "vertical", "a": s(below), "b": s(all[k]) }));
                                    dims.push(json!({ "type": "vertical", "a": s(below), "b": s(all[k]), "value": self.val(d2e) }));
                                }
                                let _ = anchors;
                                self.relations(ln, rels)?;
                                self.dims(dims)?;
                            }
                        }
                    }
                }
                copies
            }
            ArrayKind::By(c, by) => {
                let count = self.count(c)?;
                let step = self.xy(by)?;
                let v = self.exec("transform", json!({ "op": "linear_array", "plain": true, "ids": list(&src), "by": xy(step), "count": count }))?;
                let mut copies = vec![src.clone()];
                copies.extend(chunk(&ids(&v["created"])?));
                copies
            }
            ArrayKind::Around(c, about, angle) => {
                let count = self.count(c)?;
                let mut args = json!({ "op": "circular_array", "plain": true, "ids": list(&src), "about": xy(self.xy(about)?), "count": count });
                if let Some(a) = angle {
                    args["angle"] = json!(self.eval(a, VKind::Angle)?);
                }
                let v = self.exec("transform", args)?;
                let mut copies = vec![src.clone()];
                copies.extend(chunk(&ids(&v["created"])?));
                copies
            }
        };
        self.define(name, ln, Obj::Array(copies));
        Ok(())
    }

    fn relation(&mut self, ln: usize, rel: Rel, args: &[Path], at: Option<&Pos>) -> R<()> {
        let pairs = |r: &Self, t: &str| -> R<Vec<Value>> {
            let es: Vec<EntityId> = args.iter().map(|p| r.entity(p)).collect::<R<_>>()?;
            Ok(es
                .windows(2)
                .map(|w| json!({ "type": t, "a": s(w[0]), "b": s(w[1]) }))
                .collect())
        };
        let rels = match rel {
            Rel::Parallel => pairs(self, "parallel")?,
            Rel::Perpendicular => pairs(self, "perpendicular")?,
            Rel::Equal => pairs(self, "equal")?,
            Rel::Collinear => pairs(self, "collinear")?,
            Rel::Tangent => pairs(self, "tangent")?,
            Rel::Concentric => pairs(self, "concentric")?,
            Rel::Coincident => vec![
                json!({ "type": "coincident", "a": s(self.point(&args[0])?), "b": s(self.point(&args[1])?) }),
            ],
            Rel::Horizontal | Rel::Vertical => {
                let t = if rel == Rel::Horizontal {
                    "horizontal"
                } else {
                    "vertical"
                };
                if args.len() == 2 {
                    vec![
                        json!({ "type": t, "a": s(self.point(&args[0])?), "b": s(self.point(&args[1])?) }),
                    ]
                } else {
                    vec![json!({ "type": t, "line": s(self.line(&args[0])?.0) })]
                }
            }
            Rel::Symmetric => vec![json!({
                "type": "symmetric", "a": s(self.point(&args[0])?), "b": s(self.point(&args[1])?), "axis": s(self.line(&args[2])?.0)
            })],
            Rel::Midpoint => vec![
                json!({ "type": "midpoint", "point": s(self.point(&args[0])?), "line": s(self.line(&args[1])?.0) }),
            ],
            Rel::On => vec![
                json!({ "type": "on_curve", "point": s(self.point(&args[0])?), "curve": s(self.entity(&args[1])?) }),
            ],
            Rel::Fix => {
                let mut r = json!({ "type": "fix", "point": s(self.point(&args[0])?) });
                if let Some(at) = at {
                    r["at"] = xy(self.xy(at)?);
                }
                vec![r]
            }
        };
        self.relations(ln, rels)
    }

    fn dimension(
        &mut self,
        kind: DimKind,
        a: &Path,
        // (And the corner, of an angle about a point.)
        [b, at]: [Option<&Path>; 2],
        dir: Option<Dir>,
        value: Option<&Expr>,
        reference: bool,
    ) -> R<()> {
        let mut d = match (kind, b) {
            (DimKind::Radius | DimKind::Diameter, _) => {
                let curve = match self.resolve(a)? {
                    Target::Curve(id, _) => id,
                    t => {
                        return Err(format!(
                            "{a} is {}, not a circle or arc",
                            Self::kind_words(&t)
                        ));
                    }
                };
                json!({ "type": if kind == DimKind::Radius { "radius" } else { "diameter" }, "curve": s(curve) })
            }
            (DimKind::Angle, Some(b)) if at.is_some() => {
                let corner = self.point(at.unwrap_or(a))?;
                let (a, b) = (self.point(a)?, self.point(b)?);
                json!({ "type": "angle", "at": s(corner), "a": s(a), "b": s(b) })
            }
            (DimKind::Angle, Some(b)) => {
                let points = [a, b]
                    .iter()
                    .all(|p| matches!(self.resolve(p), Ok(Target::Point(_))));
                if points {
                    return Err(format!(
                        "an angle between points needs its corner: dim angle {a} to {b} at p = 60°"
                    ));
                }
                json!({ "type": "angle", "a": s(self.line(a)?.0), "b": s(self.line(b)?.0) })
            }
            (DimKind::Angle, None) => {
                return Err(
                    "an angle is between two lines, or about a point: dim angle a b = 30°, or \
                            dim angle a to b at p = 60°"
                        .into(),
                );
            }
            (DimKind::Auto, None) => match self.resolve(a)? {
                Target::Curve(id, _) => json!({ "type": "radius", "curve": s(id) }),
                Target::Line(..) | Target::Face(_) => {
                    let (_, mut p, mut q) = self.line(a)?;
                    if let Some((ends, held)) = self.side_span(a) {
                        [p, q] = if reference || dir.is_some() {
                            ends
                        } else {
                            held
                        };
                    }
                    let t = match dir {
                        Some(Dir::Horizontal) => "horizontal",
                        Some(Dir::Vertical) => "vertical",
                        None => "distance",
                    };
                    json!({ "type": t, "a": s(p), "b": s(q) })
                }
                t => {
                    return Err(format!(
                        "{a} is {}; dimension a line or a circle, or write `dim {a} to <something> = …`",
                        Self::kind_words(&t)
                    ));
                }
            },
            (DimKind::Auto, Some(b)) => {
                let operand = |r: &Self, p: &Path| -> R<(EntityId, bool)> {
                    match r.resolve(p)? {
                        Target::Point(id) => Ok((id, false)),
                        Target::Line(id, ..) => Ok((id, true)),
                        Target::Face(f) => Ok((r.face_now(f).pieces[0], true)),
                        Target::Curve(_, c) => Ok((c, false)),
                        t => Err(format!(
                            "{p} is {}; measure between points or lines",
                            Self::kind_words(&t)
                        )),
                    }
                };
                let (x, xl) = operand(self, a)?;
                let (y, yl) = operand(self, b)?;
                match dir {
                    Some(Dir::Horizontal) => json!({ "type": "horizontal", "a": s(x), "b": s(y) }),
                    Some(Dir::Vertical) => json!({ "type": "vertical", "a": s(x), "b": s(y) }),
                    // (A wall's face by itself: its corners only follow its joins.)
                    None if xl && yl && !(self.s.editor.is_made(x) || self.s.editor.is_made(y)) => {
                        let (p, _) = self.ends(x)?;
                        json!({ "type": "point_line", "point": s(p), "line": s(y) })
                    }
                    None => json!({ "type": "distance", "a": s(x), "b": s(y) }),
                }
            }
        };
        if reference {
            d["driven"] = json!(true);
        } else if let Some(v) = value {
            let k = if kind == DimKind::Angle {
                VKind::Angle
            } else {
                VKind::Length
            };
            d["value"] = self.val_as(v, k);
        }
        self.dims(vec![d])?;
        Ok(())
    }

    /// Where a label goes: the middle of a room or rectangle, a circle's centre.
    fn centre_of(&self, of: &Path) -> R<DVec2> {
        Ok(match self.resolve(of)? {
            Target::Area(pts) => pts.iter().copied().sum::<DVec2>() / pts.len() as f64,
            Target::Curve(_, c) | Target::Point(c) => self.at(c),
            Target::Line(_, a, b) => (self.at(a) + self.at(b)) / 2.0,
            Target::Face(f) => {
                let face = self.face_now(f);
                (self.at(face.start) + self.at(face.end)) / 2.0
            }
            Target::Band(walls) => {
                let doc = self.doc();
                let ed = &self.s.editor;
                walls
                    .iter()
                    .flat_map(|w| ed.wall_curves(*w))
                    .filter_map(|id| doc.shape(id).map(|sh| sh.bounds()))
                    .reduce(drift_core::Bounds::union)
                    .ok_or_else(|| format!("{of} has nothing to measure"))?
                    .center()
            }
            Target::Group(_) => {
                let doc = self.doc();
                self.curves(of)?
                    .into_iter()
                    .filter_map(|id| doc.shape(id).map(|sh| sh.bounds()))
                    .reduce(drift_core::Bounds::union)
                    .ok_or_else(|| format!("{of} has nothing to measure"))?
                    .center()
            }
        })
    }

    /// Fill or hatch an area, or set the fill walls are drawn with.
    fn fill_at(&mut self, of: &Path, base: Value) -> R<()> {
        if let Target::Band(walls) = self.resolve(of)? {
            let ids: Vec<Value> = walls.iter().map(|w| json!(w.to_string())).collect();
            self.exec("set_walls", json!({ "ids": ids, "fill": base }))?;
            return Ok(());
        }
        // A shape is filled whole: every closed area inside its outline, so one with a
        // shape drawn inside it (a door with a panel) isn't filled in its middle alone.
        let mut spots = match self.resolve(of)? {
            Target::Area(outline) if outline.len() >= 3 => {
                let regions = self.s.editor.regions();
                let mut inside: Vec<(f64, DVec2)> = regions
                    .iter()
                    .map(|r| (r.area, crate::agent::regions::inside(r)))
                    .filter(|(_, at)| in_polygon(&outline, *at))
                    .collect();
                inside.sort_by(|a, b| b.0.total_cmp(&a.0));
                inside.into_iter().map(|(_, at)| at).collect()
            }
            _ => Vec::new(),
        };
        if spots.is_empty() {
            spots.push(self.centre_of(of)?);
        }
        for at in spots {
            let mut one = base.clone();
            one["at"] = xy(at);
            let v = self.exec("add_fill", one)?;
            let id = v["id"]
                .as_str()
                .and_then(|v| v.strip_prefix('f')?.parse().ok());
            // (An area filled already keeps its fill, with the new style: said once.)
            if let Some(id) = id.map(drift_core::FillId)
                && !self.filled.iter().any(|(_, _, f)| *f == id)
            {
                self.filled.push((self.line, of.to_string(), id));
            }
        }
        Ok(())
    }

    /// Every name with its parts, as ids.
    pub fn names(&self) -> Map<String, Value> {
        let mut out = Map::new();
        // (Ids a `block` took into a block, through a part or a shared curve, are gone.)
        let doc = self.doc();
        let mut put = |k: String, id: EntityId| {
            if doc.contains(id) {
                out.insert(k, s(id));
            }
        };
        let mut names: Vec<(&String, &Obj)> = self.objs.iter().collect();
        names.sort_by_key(|(n, _)| self.lines_of.get(*n).copied().unwrap_or(0));
        for (name, obj) in names {
            match obj {
                Obj::Point(p) => put(name.clone(), *p),
                Obj::Line(id, a, b) => {
                    put(name.clone(), *id);
                    put(format!("{name}.start"), *a);
                    put(format!("{name}.end"), *b);
                }
                Obj::Poly { lines, .. } => {
                    for (k, l) in lines.iter().enumerate() {
                        put(format!("{name}[{}]", k + 1), *l);
                    }
                }
                Obj::Rect { .. } | Obj::Wall { .. } => self.put_walls(name, obj, &mut put),
                Obj::Opening(o) => {
                    if let Ok(j) = self.jambs(*o) {
                        put(format!("{name}.start"), j[0]);
                        put(format!("{name}.end"), j[1]);
                    }
                }
                Obj::Grid(axes) => {
                    for (l, id) in axes {
                        put(format!("{name}.{l}"), *id);
                    }
                }
                Obj::Circle(id, c) => {
                    put(name.clone(), *id);
                    put(format!("{name}.center"), *c);
                }
                Obj::Arc {
                    id,
                    center,
                    start,
                    end,
                } => {
                    put(name.clone(), *id);
                    put(format!("{name}.center"), *center);
                    put(format!("{name}.start"), *start);
                    put(format!("{name}.end"), *end);
                }
                Obj::Array(copies) => {
                    for (k, c) in copies.iter().enumerate() {
                        if let [one] = c.as_slice() {
                            put(format!("{name}[{}]", k + 1), *one);
                        }
                    }
                }
                Obj::Used(ids) => {
                    if let [one] = ids.as_slice()
                        && !self.exploded.contains(name)
                    {
                        put(name.clone(), *one);
                    } else {
                        for (k, id) in ids.iter().enumerate() {
                            put(format!("{name}[{}]", k + 1), *id);
                        }
                    }
                }
                Obj::Block { .. } | Obj::Copy(_) => {}
            }
        }
        for (name, obj) in &self.objs {
            match obj {
                Obj::Block { id, copy } => {
                    out.insert(name.clone(), json!(id));
                    if let Some(c) = copy {
                        out.insert(format!("{name}.copy"), json!(c));
                    }
                }
                Obj::Copy(id) => {
                    out.insert(name.clone(), json!(id));
                }
                Obj::Rect { ring: Some(_), .. } => {
                    let walls: Vec<String> =
                        self.walls_of(obj).iter().map(|w| w.to_string()).collect();
                    let walls = match walls.as_slice() {
                        [one] => json!(one),
                        _ => json!(walls),
                    };
                    out.insert(format!("{name}.walls"), walls);
                }
                Obj::Wall { wall, .. } => {
                    out.insert(name.clone(), json!(wall.to_string()));
                }
                Obj::Opening(o) => {
                    out.insert(name.clone(), json!(o.to_string()));
                }
                _ => {}
            }
        }
        out
    }

    /// Each room's inside area.
    pub fn rooms(&self) -> Vec<Value> {
        self.rooms
            .iter()
            .filter_map(|name| match self.objs.get(name) {
                Some(obj @ Obj::Rect { .. }) => {
                    let pts = self.inside_of(obj);
                    let area = drift_core::polygon::area(&pts).abs();
                    Some(json!({ "room": name, "area_m2": crate::agent::args::num(area / 1e6) }))
                }
                _ => None,
            })
            .collect()
    }

    /// An error on statement `st`, with what it meant and the lines it involves.
    pub fn error(&self, st: &Statement, message: String) -> ScriptError {
        let mut e = ScriptError::new(st.line, &st.source, message.clone())
            .meant(Some(meant(&st.stmt)))
            .within(st.within.clone());
        let mut related: Vec<(usize, String)> = paths_of(&st.stmt)
            .iter()
            .filter_map(|p| self.sources.get(*self.steps_of.get(&p.root)?).cloned())
            .filter(|(line, _)| *line != st.line)
            .collect();
        related.sort();
        related.dedup();
        e.related = related;
        let lower = message.to_lowercase();
        if matches!(st.stmt, Stmt::Dim { .. })
            && (lower.contains("already defined")
                || lower.contains("conflict")
                || lower.contains("redundant"))
        {
            e = e.hint("something earlier already sets this size: change that dimension or its variable instead, or add `ref` to show this one only");
        } else if lower.contains("conflict") {
            e = e.hint("an earlier relation or dimension already holds this; remove one of them");
        }
        e
    }
}

/// Whether `p` is inside the polygon `ring` (even-odd).
fn in_polygon(ring: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}
