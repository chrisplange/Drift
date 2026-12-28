//! The link file: the whole drawing for the Drift add-on in Blender, as `<name>.drift-link.json`
//! beside it. Where a [profiles](crate::profiles) file holds only the blocks marked as
//! profiles, this has the drawing's curves by layer, its block copies in place, and its walls
//! with their openings, to be raised there. It has its own schema, versioned apart from
//! `.drift`:
//!
//! ```json
//! {
//!   "format": "drift-link", "version": 1, "units": "m", "source": "Plan.drift",
//!   "layers": [{"id": "l0", "name": "Walls", "color": [0, 0, 0], "visible": true}],
//!   "curves": [{"layer": "l0", "loops": […]}],
//!   "blocks": [{"id": "b2", "name": "Bed", "sets": [{"id": "3", "name": "Queen", "loops": […]}]}],
//!   "copies": [{"id": "i4", "block": "b2", "set": "3", "at": [1.0, 2.0], "angle": 90.0,
//!               "scale": 1.0, "mirror": false, "layer": "l0"}],
//!   "walls": [{"walls": ["w1", "w2"], "layer": "l0",
//!              "fill": [90, 90, 90],
//!              "regions": [{"outer": …, "holes": […], "faces": ["oooi", …]}],
//!              "openings": [{"id": "o3", "wall": "w1", "kind": "door", "mark": "D01",
//!                            "width": 0.9, "height": 2.1, "sides": […, …],
//!                            "faces": "oi",
//!                            "rooms": ["h1", "h2"],
//!                            "symbol": {"family": "door.single", "name": "Door – Single Swing",
//!                                       "type": "3′0″ × 6′8″", "layer": "l0",
//!                                       "leaf": 0.86, "jamb": [0.02, 0.1],
//!                                       "hand": "left", "facing": "right",
//!                                       "at": [1.0, 0.1], "angle": 0.0, "mirror": false,
//!                                       "width": 0.9, "thickness": 0.1}}]}],
//!   "rooms": [{"id": "h1", "name": "Kitchen", "number": "101",
//!              "outline": {"outer": …, "holes": […]}}],
//!   "marks": [{"id": "n1", "kind": "section",
//!              "points": [[-1.0, 1.0], [2.0, 1.0], [2.0, 3.0], [6.0, 3.0]],
//!              "looks": [{"angle": 90.0, "label": "A", "sheet": "A-301", "view": "w2"}]}]
//! }
//! ```
//!
//! Lengths are metres and y is up, in the drawing's own coordinates; loops are as a profiles
//! file has them. Everything goes by its lasting id, so Blender can change what it made in
//! place.
//!
//! - **Curves** are the solid ones, joined end to end, layer by layer. Construction and centre
//!   lines and walls' own faces are left out; what an opening draws (a door's leaf and swing)
//!   is in.
//! - **Blocks** are those with copies, each drawn as its copies show it: a `set` is the block
//!   as drawn (`"0"`), a type, or one copy's own values (no name; `base` is what they change,
//!   which is in too where it is a type).
//!   A copy is mirrored across its block's y axis, scaled, turned (degrees, counter-clockwise)
//!   and moved, in that order.
//! - **Walls** joined to each other are one entry. Its `regions` are the walls' outline with
//!   every opening cut right through, the wall on the left of each loop (so an outer loop runs
//!   counter-clockwise and a hole clockwise). Each opening's `sides` are the two stretches of
//!   face it took out, which with the jambs between them go round the gap counter-clockwise,
//!   for the wall over (and under) it. An opening's `height` is left out where Drift doesn't
//!   know it, and its `sill` (how far over the floor it starts) where none was set. Its `rooms`
//!   (left out when empty) are those on either side of it. The walls' `fill` is the color of a
//!   solid fill that has one of its own (left out for one in its layer's color, a hatch or
//!   none).
//! - How high walls are is `wall_height`, and by wall in `heights` for those of an entry with a
//!   height of their own; each of that entry's regions then says which `walls` are round it, and
//!   `of` which of them each piece of its outline is (as `faces` goes, a list for each loop), so
//!   that joined walls of different heights can be parted. What the drawing doesn't say is left
//!   out, and is Blender's.
//! - **Inside and outside**: a wall face is inside where it bounds a room or an area the walls
//!   close round (openings and all, a courtyard too), and outside anywhere else. `faces` says
//!   which, a letter for each piece of an outline (from a knot to the next one), `i` or `o`: a
//!   text for the outer loop and one for each hole, and for an opening's `sides` one letter each.
//!   A jamb is in the wall, so an `o`.
//! - **What is in an opening**: its `symbol` (none for a plain cut). Its family as Drift's
//!   library has it, its type if it was placed as one, its leaf (a window's nominal width), and a
//!   door's jamb, its face along the wall and its depth across it. It stands as a copy does (`at`,
//!   `angle`, `mirror`), so that x runs along the wall from the hinge jamb to the other one,
//!   `width` away, and y into the wall from the face it swings to (a window's room side), which is
//!   `thickness` thick. In a curved wall x is along the chord.
//! - **Rooms** have their outline to the wall faces (or drawn lines), with a hole for each column
//!   or wall standing free in it, run round as a wall's regions are. The outline has a knot
//!   wherever the wall along it does, so the two cut into the same straight pieces. A room
//!   that shares another's area (the wall between them was deleted) is left out: that one has it.
//!
//! - **Marks** are the section and elevation marks in the drawing, for the model to be cut and
//!   looked at where they are. A section's `points` are its cutting line, end to end, with the
//!   corners it is jogged through; an elevation's is the one place it stands at. Each way it
//!   `looks` (a section has one, square to the first stretch of its line; an elevation up to four)
//!   has its angle (degrees, counter-clockwise from +x) and the number it is drawn with: with a
//!   `view` it points at, that view's number and sheet, once it is on one. `label`, `sheet` and
//!   `view` are left out where there is none. (A view's id starts with a `w` as a wall's does.)
//!   Drift's marks have no depth: a section sees as far as there is anything to see.
//!
//! A wall that can't be made as it stands is left out of `walls` and named in `held` (left out
//! when empty): it is to stay as it was. So is a room with no closed area round its point.
//!
//! The file is kept up to date for as long as it is there ([`is_linked`]): starting the link
//! writes it, and deleting it stops the link. So nothing about it is kept in the drawing.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};

use drift_core::blocks::AS_DRAWN;
use drift_core::openings::FamilyKind;
use drift_core::{
    Annotation, BlockId, DVec2, Document, EntityId, FaceKey, FillKind, Hand, LayerId, LineKind,
    Opening, OpeningId, Part, Shape, Station, Symbol, WallFace, WallId, arc_shape,
};
use drift_geom::regions::{Edge, Loop as EdgeLoop, Region};
use drift_geom::rooms::{RoomEdge, RoomShapes, RoomWalls, room_shapes_of};
use drift_geom::walls::{self, Frame, Generated, Seg, WallIn};
use serde::{Deserialize, Serialize};

use crate::profiles::{self, Chain, Loop, close, cubics, item_loops, join, knots_open, reversed};

/// The file's format tag.
pub const FORMAT_TAG: &str = "drift-link";
/// The schema version written. Readers accept this and older.
pub const VERSION: u32 = 1;
/// What follows the drawing's name: `Plan.drift` → `Plan.drift-link.json`.
pub const EXTENSION: &str = "drift-link.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkFile {
    pub format: String,
    pub version: u32,
    pub units: String,
    /// The drawing's file name.
    pub source: String,
    pub layers: Vec<LinkLayer>,
    pub curves: Vec<LinkCurves>,
    pub blocks: Vec<LinkBlock>,
    pub copies: Vec<LinkCopy>,
    pub walls: Vec<LinkWalls>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<LinkRoom>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<LinkMark>,
    /// How high they are, but for those with a height of their own. None: not said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_height: Option<f64>,
    /// Walls that can't be made as they are now (an arc tighter than its wall is thick, half-way
    /// through a drag): Drift goes on showing them as they were, and so should Blender. And rooms
    /// with no closed area now (a wall round one deleted, to be drawn again).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkLayer {
    pub id: String,
    pub name: String,
    /// Its stroke colour (sRGB); none is the theme's own black or white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    pub visible: bool,
}

/// A layer's curves (only layers that have any).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkCurves {
    pub layer: String,
    pub loops: Vec<Loop>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkBlock {
    pub id: String,
    pub name: String,
    /// How its copies show it: each way that one does, and the types their own values change.
    pub sets: Vec<LinkSet>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkSet {
    /// `"0"` for the block as drawn.
    pub id: String,
    /// A type's name; none for the block as drawn and for a copy's own values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A copy's own values: the set they change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub loops: Vec<Loop>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkCopy {
    pub id: String,
    pub block: String,
    pub set: String,
    /// Where the block's base point is.
    pub at: [f64; 2],
    /// Degrees, counter-clockwise.
    pub angle: f64,
    pub scale: f64,
    pub mirror: bool,
    pub layer: String,
}

/// Walls joined to each other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkWalls {
    /// Which walls, in id order.
    pub walls: Vec<String>,
    /// The heights of those with one of their own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub heights: BTreeMap<String, f64>,
    pub layer: String,
    /// The color of their solid fill, if it has its own (sRGB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 3]>,
    pub regions: Vec<LinkRegion>,
    pub openings: Vec<LinkOpening>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkRegion {
    /// The walls round it, in id order, where one of the entry's has a height of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walls: Vec<String>,
    pub outer: Loop,
    pub holes: Vec<Loop>,
    /// Of walls: which of each loop's pieces are inside faces (`i`), and which outside (`o`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<String>,
    /// Along with `walls`: which of them each of each loop's pieces is a face of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub of: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkOpening {
    pub id: String,
    pub wall: String,
    /// `door`, `window` or `opening`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// The cut in the wall, along its centreline.
    pub width: f64,
    /// None where Drift doesn't know it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// How far over the floor it starts. None where that isn't set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sill: Option<f64>,
    /// The wall's faces across the gap (open loops): the first from one jamb to the other, the
    /// second back again.
    pub sides: [Loop; 2],
    /// Whether each of those is an inside face (`i`) or an outside one (`o`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub faces: String,
    /// The rooms on either side of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<String>,
    /// None for a plain cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<LinkSymbol>,
}

/// What is in an opening, and its frame there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkSymbol {
    /// The library's id: `door.single`.
    pub family: String,
    /// What the library calls it.
    pub name: String,
    /// None if it was placed as no type.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// Its own, or its wall's.
    pub layer: String,
    pub leaf: f64,
    /// A door's: the face width along the wall, and the depth across it.
    pub jamb: [f64; 2],
    /// The hinge side, standing on the face it swings to: `left` or `right`.
    pub hand: String,
    /// The face it swings to, looking along the wall's centreline.
    pub facing: String,
    /// The hinge jamb, on the face it swings to.
    pub at: [f64; 2],
    /// Degrees, counter-clockwise.
    pub angle: f64,
    pub mirror: bool,
    pub width: f64,
    pub thickness: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkRoom {
    pub id: String,
    pub name: String,
    /// Empty for none.
    pub number: String,
    pub outline: LinkRegion,
}

/// A section or elevation mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkMark {
    pub id: String,
    /// `section` or `elevation`.
    pub kind: String,
    /// A section's cutting line, end to end; where an elevation stands.
    pub points: Vec<[f64; 2]>,
    pub looks: Vec<LinkLook>,
}

/// A way a mark looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkLook {
    /// Degrees, counter-clockwise from +x.
    pub angle: f64,
    /// Its letter or number, as it is drawn. Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The sheet's number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sheet: String,
    /// The view it points at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

/// The drawing as a link file. `source` is its file's name.
pub fn link_file(doc: &Document, source: &str) -> LinkFile {
    let enclosed = RoomWalls::of(doc);
    let shapes = room_shapes_of(doc, &enclosed);
    let (walls, mut held, arcs) = wall_groups(doc, &shapes, &Indoors::of(&enclosed, &shapes));
    let lost = shapes.iter().filter(|(_, s)| s.area.is_none());
    held.extend(lost.map(|(id, _)| id.to_string()));
    LinkFile {
        format: FORMAT_TAG.into(),
        version: VERSION,
        units: "m".into(),
        source: source.into(),
        layers: doc
            .layers()
            .map(|(id, l)| LinkLayer {
                id: id.to_string(),
                name: l.name.clone(),
                color: l.color.map(|c| c.0),
                visible: l.visible,
            })
            .collect(),
        curves: curves(doc),
        blocks: blocks(doc),
        copies: doc
            .instances()
            .map(|(id, i)| LinkCopy {
                id: id.to_string(),
                block: i.block.to_string(),
                set: shown_set(doc, i.block, i.set).to_string(),
                at: profiles::m(i.at),
                angle: i.angle,
                scale: i.scale,
                mirror: i.mirror,
                layer: i.layer.to_string(),
            })
            .collect(),
        walls,
        rooms: rooms(doc, &shapes, &arcs),
        marks: marks(doc),
        wall_height: doc.wall_height().map(|h| metres(h.value)),
        held,
    }
}

/// The link file's text for a drawing: a record to a line.
pub fn write(doc: &Document, source: &str) -> String {
    crate::layout::to_file(&link_file(doc, source))
}

/// Read a link file (of this version or older).
pub fn parse(text: &str) -> Result<LinkFile, String> {
    let file: LinkFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.format != FORMAT_TAG {
        return Err(format!("not a Drift link file ({:?})", file.format));
    }
    if file.version == 0 || file.version > VERSION {
        return Err(format!(
            "link file version {} is not supported",
            file.version
        ));
    }
    Ok(file)
}

/// Where a drawing's link file goes: beside it, `Plan.drift` → `Plan.drift-link.json`.
pub fn path_beside(drawing: &Path) -> PathBuf {
    drawing.with_extension(EXTENSION)
}

/// Whether the drawing at `drawing` is linked: its link file is there.
pub fn is_linked(drawing: &Path) -> bool {
    path_beside(drawing).is_file()
}

/// Write the link file beside the drawing at `drawing`, starting the link if there was none.
/// (Native only: the web has no paths.)
pub fn write_beside(drawing: &Path, doc: &Document) -> std::io::Result<()> {
    let text = write(doc, &profiles::source_name(drawing));
    profiles::replace(&path_beside(drawing), &text).map(|_| ())
}

/// [`write_beside`], if the drawing is linked. Returns whether it is.
pub fn update_beside(drawing: &Path, doc: &Document) -> std::io::Result<bool> {
    if !is_linked(drawing) {
        return Ok(false);
    }
    write_beside(drawing, doc).map(|()| true)
}

/// Stop the link: delete the file. What Blender made from it stays there.
pub fn unlink(drawing: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path_beside(drawing)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Each layer's solid curves, without the faces and centrelines of walls.
fn curves(doc: &Document) -> Vec<LinkCurves> {
    // (A jamb is the wall's edge too, though it picks its opening.)
    let walls: BTreeSet<EntityId> = doc
        .walls()
        .flat_map(|(_, w)| {
            let centre = doc.path(w.centre).map(|p| p.curves.as_slice());
            w.made
                .curves
                .values()
                .chain(centre.unwrap_or_default())
                .copied()
        })
        .collect();
    let mut by_layer: BTreeMap<LayerId, Vec<Shape>> = BTreeMap::new();
    for (id, e) in doc.iter() {
        if e.style != LineKind::Solid || e.kind.is_point() || walls.contains(&id) {
            continue;
        }
        if let Some(shape) = doc.shape(id) {
            by_layer.entry(e.layer).or_default().push(shape);
        }
    }
    by_layer
        .into_iter()
        .map(|(layer, shapes)| LinkCurves {
            layer: layer.to_string(),
            loops: join(shapes),
        })
        .collect()
}

/// The set a copy is drawn with: its own, or the block as drawn where that has gone.
fn shown_set(doc: &Document, block: BlockId, set: u32) -> u32 {
    let there = doc.block(block).is_some_and(|b| b.sets.contains_key(&set));
    if there { set } else { AS_DRAWN }
}

fn blocks(doc: &Document) -> Vec<LinkBlock> {
    let mut shown: BTreeMap<BlockId, BTreeSet<u32>> = BTreeMap::new();
    for (_, i) in doc.instances() {
        let set = shown_set(doc, i.block, i.set);
        let sets = shown.entry(i.block).or_default();
        sets.insert(set);
        // (And the type that own values change, whose name and model they go by.)
        if let Some(of) = doc.block(i.block).and_then(|b| b.type_of(set)) {
            sets.insert(of);
        }
    }
    shown
        .into_iter()
        .filter_map(|(id, sets)| {
            let b = doc.block(id)?;
            Some(LinkBlock {
                id: id.to_string(),
                name: b.name.clone(),
                sets: sets
                    .into_iter()
                    .map(|set| {
                        let s = b.sets.get(&set);
                        LinkSet {
                            id: set.to_string(),
                            name: s.filter(|s| s.is_type()).map(|s| s.name.clone()),
                            base: s
                                .filter(|s| !s.is_type())
                                .map(|_| b.type_of(set).unwrap_or(AS_DRAWN).to_string()),
                            loops: item_loops(b.drawn(set).0),
                        }
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Where inside faces look out on: the areas walls close round, and the rooms that drawn lines
/// close.
struct Indoors<'a> {
    walls: &'a RoomWalls,
    lined: Vec<&'a Region>,
}

impl<'a> Indoors<'a> {
    fn of(walls: &'a RoomWalls, rooms: &'a RoomShapes) -> Self {
        let own = rooms.values().filter_map(|s| s.own_area());
        let lined = own.filter(|a| a.edges.iter().any(|e| matches!(e, RoomEdge::Curve(_))));
        Self {
            walls,
            lined: lined.map(|a| &a.region).collect(),
        }
    }

    fn at(&self, p: DVec2) -> bool {
        self.walls.enclose(p) || self.lined.iter().any(|r| r.contains(p))
    }

    /// The letter of a face, which runs with its wall on its left.
    fn face(&self, face: &Chain) -> char {
        const OFF: f64 = 1.0;
        // (Not the middle alone: a wall may stand against it there, or a line part a room off.)
        let beside = |[a, b, c, d]: &[DVec2; 4], t: f64| {
            let (ab, bc, cd) = (a.lerp(*b, t), b.lerp(*c, t), c.lerp(*d, t));
            let (from, to) = (ab.lerp(bc, t), bc.lerp(cd, t));
            from.lerp(to, t) - (to - from).normalize_or_zero().perp() * OFF
        };
        let mut off = face
            .iter()
            .flat_map(|c| [0.5, 0.05, 0.95].map(|t| beside(c, t)));
        if off.any(|p| self.at(p)) { 'i' } else { 'o' }
    }

    /// The letters of a loop's pieces.
    fn faces(&self, l: &EdgeLoop) -> String {
        l.edges
            .iter()
            .map(chain_of)
            .flat_map(|c| std::iter::repeat_n(self.face(&c), c.len()))
            .collect()
    }
}

/// The walls, each run of joined ones an entry, in the order of their first walls. Those that
/// can't be made. And the arcs their outlines run along.
fn wall_groups(
    doc: &Document,
    rooms: &RoomShapes,
    indoors: &Indoors,
) -> (Vec<LinkWalls>, Vec<String>, Vec<Edge>) {
    if !doc.has_walls() {
        return Default::default();
    }
    let (inputs, _) = walls::wall_inputs(doc);
    let cuts = walls::opening_inputs(doc, &inputs);
    let g = walls::generate_cut(&inputs, &cuts, walls::regen::snap(doc));
    let made: BTreeSet<WallId> = g.curves.keys().map(|(w, _)| *w).collect();
    let held = doc
        .walls()
        .filter(|(id, w)| !made.contains(id) && !w.made.is_empty())
        .map(|(id, _)| id.to_string())
        .collect();
    let arcs = g
        .loops
        .iter()
        .filter_map(|l| g.loop_of(l))
        .flat_map(|l| l.edges)
        .filter(|e| matches!(e, Edge::Arc { .. }))
        .collect();
    // Every outer loop with its holes, and the walls round them.
    let mut found: Vec<(BTreeSet<WallId>, LinkRegion)> = Vec::new();
    for outer in g.loops.iter().filter(|l| l.key.hole == 0) {
        let holes: Vec<_> = g
            .loops
            .iter()
            .filter(|h| h.lead == outer.lead && h.key.outer == outer.key.outer && h.key.hole > 0)
            .collect();
        let Some(l) = g.loop_of(outer) else {
            continue;
        };
        let inner: Vec<_> = holes.iter().filter_map(|h| g.loop_of(h)).collect();
        let mut region = LinkRegion {
            walls: Vec::new(),
            outer: closed(&l),
            holes: inner.iter().map(closed).collect(),
            faces: std::iter::once(&l)
                .chain(&inner)
                .map(|l| indoors.faces(l))
                .collect(),
            of: Vec::new(),
        };
        let round = || std::iter::once(outer).chain(holes.iter().copied());
        let ids = round().flat_map(|l| l.edges.iter().map(|(w, _)| *w));
        let ids: BTreeSet<WallId> = ids.collect();
        region.of = round()
            .zip(std::iter::once(&l).chain(&inner))
            .map(|(out, l)| {
                let pieces = out.edges.iter().zip(&l.edges);
                pieces
                    .flat_map(|((w, _), e)| std::iter::repeat_n(w.to_string(), chain_of(e).len()))
                    .collect()
            })
            .collect();
        region.walls = ids.iter().map(WallId::to_string).collect();
        found.push((ids, region));
    }
    // An opening parts a wall into regions of their own: those sharing a wall go together.
    let mut groups: Vec<(BTreeSet<WallId>, Vec<LinkRegion>)> = Vec::new();
    for (ids, region) in found {
        let mut all = (ids, vec![region]);
        let mut apart = Vec::new();
        for group in groups {
            if group.0.is_disjoint(&all.0) {
                apart.push(group);
            } else {
                all.0.extend(group.0);
                let mut regions = group.1;
                regions.append(&mut all.1);
                all.1 = regions;
            }
        }
        apart.push(all);
        groups = apart;
    }
    groups.sort_by_key(|(ids, _)| ids.first().copied());
    let by_id: BTreeMap<WallId, &WallIn> = inputs.iter().map(|w| (w.id, w)).collect();
    let first = |ids: &BTreeSet<WallId>| ids.first().and_then(|w| doc.wall(*w));
    let groups = groups
        .into_iter()
        .map(|(ids, mut regions)| {
            let own = |id: &WallId| {
                let height = doc.wall(*id)?.height.as_ref()?;
                Some((id.to_string(), metres(height.value)))
            };
            let heights: BTreeMap<String, f64> = ids.iter().filter_map(own).collect();
            if heights.is_empty() {
                for r in &mut regions {
                    r.walls.clear();
                    r.of.clear();
                }
            }
            LinkWalls {
                layer: first(&ids)
                    .map_or(LayerId::DEFAULT, |w| w.layer)
                    .to_string(),
                // (The same for all of them: others don't join.)
                fill: first(&ids).and_then(|w| {
                    let solid = w.poche.as_ref().filter(|f| f.kind == FillKind::Solid);
                    Some(solid?.color?.0)
                }),
                regions,
                openings: doc
                    .openings()
                    .filter(|(id, o)| ids.contains(&o.wall) && !g.unfit.contains(id))
                    .filter_map(|(id, o)| {
                        let wall = by_id.get(&o.wall)?;
                        let seg = wall.segs.get(usize::from(o.seg))?;
                        let sides = sides(&g, id, o.wall, o.seg, seg)?;
                        Some(LinkOpening {
                            id: id.to_string(),
                            wall: o.wall.to_string(),
                            kind: match o.kind() {
                                FamilyKind::Door => "door",
                                FamilyKind::Window => "window",
                                FamilyKind::Opening => "opening",
                            }
                            .into(),
                            mark: o.mark.clone(),
                            width: metres(o.width),
                            height: (o.height > 0.0).then(|| metres(o.height)),
                            sill: o.sill.as_ref().map(|s| metres(s.value)),
                            faces: sides.iter().map(|s| indoors.face(s)).collect(),
                            sides: sides.map(|s| knots_open(&s)),
                            rooms: beside(rooms, seg, wall.offsets, o.span_on(seg.length())),
                            symbol: symbol(doc, o, seg, wall.offsets),
                        })
                    })
                    .collect(),
                walls: ids.iter().map(WallId::to_string).collect(),
                heights,
            }
        })
        .collect();
    (groups, held, arcs)
}

/// What is in an opening on `seg` of a wall whose faces lie `offsets` to the left of it.
fn symbol(doc: &Document, o: &Opening, seg: &Seg, offsets: (f64, f64)) -> Option<LinkSymbol> {
    let Symbol::Library { family, type_name } = &o.symbol else {
        return None;
    };
    let span = o.span_on(seg.length());
    let frame = Frame::of(seg, offsets, span, o.hand, o.facing)?;
    let (face, depth) = o.jamb_on(frame.width, frame.thickness);
    let type_name = type_name.trim();
    let layer = o.layer.or_else(|| doc.wall(o.wall).map(|w| w.layer));
    Some(LinkSymbol {
        family: family.clone(),
        name: o.family().map_or(family.as_str(), |f| f.name).into(),
        type_name: (!type_name.is_empty()).then(|| type_name.to_owned()),
        layer: layer.unwrap_or(LayerId::DEFAULT).to_string(),
        leaf: metres(o.leaf.clamp(0.0, frame.width)),
        jamb: [metres(face), metres(depth)],
        hand: match o.hand {
            Hand::Left => "left",
            Hand::Right => "right",
        }
        .into(),
        facing: match o.facing {
            WallFace::Left => "left",
            WallFace::Right => "right",
        }
        .into(),
        at: profiles::m(frame.place.at),
        angle: (frame.place.angle * 1e9).round() / 1e9 + 0.0,
        mirror: frame.place.mirror,
        width: metres(frame.width),
        thickness: metres(frame.thickness),
    })
}

/// The rooms an opening from `u0` to `u1` along `seg` is between: those just off its wall's
/// faces, at its middle.
fn beside(
    rooms: &RoomShapes,
    seg: &Seg,
    (left, right): (f64, f64),
    (u0, u1): (f64, f64),
) -> Vec<String> {
    const OFF: f64 = 1.0;
    let u = (u0 + u1) / 2.0;
    let (at, across) = (seg.at(u), seg.tangent(u).perp());
    let there = |p: DVec2| {
        let within = |a: &&drift_geom::rooms::RoomArea| a.region.contains(p);
        let mut found = rooms.iter().filter_map(|(id, s)| Some((id, s.own_area()?)));
        found.find(|(_, a)| within(a)).map(|(id, _)| *id)
    };
    let sides = [left.max(right) + OFF, left.min(right) - OFF];
    let on: BTreeSet<_> = sides
        .iter()
        .filter_map(|d| there(at + across * *d))
        .collect();
    on.iter().map(ToString::to_string).collect()
}

/// The rooms that have an area of their own. `arcs` are those the walls' outlines run along.
fn rooms(doc: &Document, shapes: &RoomShapes, arcs: &[Edge]) -> Vec<LinkRoom> {
    let outline = |l: &EdgeLoop| {
        closed(&EdgeLoop {
            edges: l.edges.iter().flat_map(|e| cut_as(e, arcs)).collect(),
            sources: Vec::new(),
        })
    };
    doc.rooms()
        .filter_map(|(id, r)| {
            let region = &shapes.get(&id)?.own_area()?.region;
            Some(LinkRoom {
                id: id.to_string(),
                name: r.name.clone(),
                number: r.number.clone(),
                outline: LinkRegion {
                    walls: Vec::new(),
                    outer: outline(&region.outer),
                    holes: region.holes.iter().map(outline).collect(),
                    faces: Vec::new(),
                    of: Vec::new(),
                },
            })
        })
        .collect()
}

/// `edge` in the pieces the `arcs` of walls along it are in. An arc is cut into straight pieces
/// from its ends, so a room's would otherwise part from its wall's, which stops at each door.
fn cut_as(edge: &Edge, arcs: &[Edge]) -> Vec<Edge> {
    let Edge::Arc {
        center,
        radius,
        start,
        sweep,
    } = *edge
    else {
        return vec![*edge];
    };
    let near = drift_core::tolerance::IMPORT_JOIN_CAD_MM;
    let way = sweep.signum();
    let mut cuts: Vec<f64> = arcs
        .iter()
        .filter_map(|a| match *a {
            Edge::Arc {
                center: c,
                radius: r,
                start: s,
                sweep: w,
            } if c.distance(center) < near && (r - radius).abs() < near => Some([s, s + w]),
            _ => None,
        })
        .flatten()
        .map(|t| ((t - start) * way).rem_euclid(TAU))
        .filter(|t| t * radius > near && (sweep.abs() - t) * radius > near)
        .collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b) * radius < near);
    let from = std::iter::once(0.0).chain(cuts.iter().copied());
    let to = cuts.iter().copied().chain([sweep.abs()]);
    from.zip(to)
        .map(|(a, b)| Edge::Arc {
            center,
            radius,
            start: start + a * way,
            sweep: (b - a) * way,
        })
        .collect()
}

/// The section and elevation marks. A cutting line with no length cuts nothing, so it is left out.
fn marks(doc: &Document) -> Vec<LinkMark> {
    let look = |angle: f64, label: &str, sheet: &str, view, port| {
        let (label, sheet) = match view {
            None => (label.trim().to_owned(), sheet.trim().to_owned()),
            Some(v) => doc.view_reference_at(v, port).unwrap_or_default(),
        };
        // (A sheet with no number reads as a dash.)
        let sheet = if sheet == "–" { String::new() } else { sheet };
        LinkLook {
            angle: degrees(angle),
            label,
            sheet,
            view: view.map(|v| v.to_string()),
        }
    };
    doc.annotations()
        .filter_map(|(id, a)| {
            let (kind, points, looks) = match a {
                Annotation::Section {
                    label,
                    sheet,
                    flip,
                    view,
                    set,
                    ..
                } => {
                    let line = a.cutting_line();
                    let [first, second, ..] = line[..] else {
                        return None;
                    };
                    let left = (second - first).perp();
                    let way = if *flip { -left } else { left };
                    let angle = way.to_angle().to_degrees();
                    let looks = vec![look(angle, label, sheet, *view, set.port)];
                    ("section", line, looks)
                }
                Annotation::Elevation { at, .. } => {
                    let arms = a.arms();
                    let looks = arms
                        .iter()
                        .map(|w| look(w.angle, &w.label, &w.sheet, w.view, w.port));
                    ("elevation", vec![*at], looks.collect())
                }
                _ => return None,
            };
            Some(LinkMark {
                id: id.to_string(),
                kind: kind.into(),
                points: points.into_iter().map(profiles::m).collect(),
                looks,
            })
        })
        .collect()
}

/// An angle in degrees as the file has it: from 0 up to 360.
fn degrees(angle: f64) -> f64 {
    ((angle.rem_euclid(360.0) * 1e9).round() / 1e9).rem_euclid(360.0) + 0.0
}

fn metres(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e9
}

/// The two stretches of face an opening took out of its wall.
fn sides(g: &Generated, id: OpeningId, wall: WallId, seg: u16, along: &Seg) -> Option<[Chain; 2]> {
    // Each jamb runs with the wall on its left, so with the gap on its right: round the gap
    // counter-clockwise, a side starts where one jamb starts and stops where the other ends.
    let jamb = |n: u8| {
        let key = FaceKey {
            seg,
            part: Part::Jamb,
            from: Station::Jamb(id, n),
        };
        let piece = g.curves.get(&(wall, key))?;
        Some((g.point(piece.from)?, g.point(piece.to)?))
    };
    let (first, second) = (jamb(0)?, jamb(1)?);
    let face = |a: DVec2, b: DVec2, forward: bool| -> Chain {
        match *along {
            Seg::Line { .. } => cubics(&Shape::Line { a, b }),
            Seg::Arc { center, ccw, .. } if ccw == forward => cubics(&arc_shape(center, a, b)),
            Seg::Arc { center, .. } => reversed(&cubics(&arc_shape(center, b, a))),
        }
    };
    Some([
        face(first.0, second.1, true),
        face(second.0, first.1, false),
    ])
}

/// A line or an arc, run the way it goes.
fn chain_of(e: &Edge) -> Chain {
    match *e {
        Edge::Line { a, b } => cubics(&Shape::Line { a, b }),
        Edge::Arc {
            center,
            radius,
            start,
            sweep,
        } => {
            let shape = Shape::Arc {
                center,
                radius,
                start: start.min(start + sweep),
                sweep: sweep.abs(),
            };
            if sweep < 0.0 {
                reversed(&cubics(&shape))
            } else {
                cubics(&shape)
            }
        }
    }
}

/// A loop of lines and arcs.
fn closed(l: &EdgeLoop) -> Loop {
    let chain: Chain = l.edges.iter().flat_map(chain_of).collect();
    if chain.is_empty() {
        return Loop {
            closed: true,
            knots: Vec::new(),
        };
    }
    close(chain)
}

#[cfg(test)]
mod tests {
    use drift_core::{
        Appearance, Block, BlockItem, FillStyle, Instance, Layer, MarkSet, OpeningAt, Rgb, Room,
        RoomId, Sheet, ValueSet, View, Viewport, Wall,
    };

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn rectangle(w: f64, h: f64) -> Vec<BlockItem> {
        let c = [v(0.0, 0.0), v(w, 0.0), v(w, h), v(0.0, h)];
        (0..4)
            .map(|k| BlockItem {
                shape: Shape::Line {
                    a: c[k],
                    b: c[(k + 1) % 4],
                },
                style: LineKind::Solid,
                appearance: Appearance::default(),
                under: false,
                hidden: false,
            })
            .collect()
    }

    /// A run of wall along `points`, `t` thick; `arc` makes its one segment an arc about that
    /// centre.
    fn wall(
        doc: &mut Document,
        points: &[DVec2],
        shut: bool,
        arc: Option<DVec2>,
        t: f64,
        layer: LayerId,
    ) -> WallId {
        let ids: Vec<_> = points.iter().map(|p| doc.add_point(*p)).collect();
        let n = if shut { ids.len() } else { ids.len() - 1 };
        let curves: Vec<_> = (0..n)
            .map(|k| {
                let (a, b) = (ids[k], ids[(k + 1) % ids.len()]);
                match arc {
                    Some(c) => {
                        let c = doc.add_point(c);
                        doc.add_arc(c, a, b).unwrap()
                    }
                    None => doc.add_line(a, b).unwrap(),
                }
            })
            .collect();
        let path = doc
            .add_path(drift_core::Path {
                curves,
                closed: shut,
            })
            .unwrap();
        doc.add_wall(Wall::new(path, t, layer)).unwrap()
    }

    fn opening(
        doc: &mut Document,
        wall: WallId,
        seg: u16,
        family: &str,
        (from, width, height): (f64, f64, f64),
    ) -> OpeningId {
        doc.add_opening(Opening {
            at: OpeningAt::from_start(from),
            height,
            symbol: Symbol::Library {
                family: family.into(),
                type_name: String::new(),
            },
            ..Opening::new(wall, seg, width)
        })
        .unwrap()
    }

    fn change(doc: &mut Document, id: OpeningId, by: impl FnOnce(&mut Opening)) {
        let mut o = doc.opening(id).unwrap().clone();
        by(&mut o);
        doc.set_opening(id, o).unwrap();
    }

    /// A 5 × 4 m room with a door and a window, a wall across it, a curved wall apart with a
    /// window of no known height, a rug, a step outside, and three beds. And a studio apart, a
    /// column in it, divided by a drawn line. Each part of either is a room.
    fn plan() -> Document {
        let mut doc = Document::new();
        let furniture = doc.add_layer(Layer {
            color: Some(Rgb([200, 80, 20])),
            ..Layer::new("Furniture")
        });
        let c = [
            v(0.0, 0.0),
            v(5000.0, 0.0),
            v(5000.0, 4000.0),
            v(0.0, 4000.0),
        ];
        let room = wall(&mut doc, &c, true, None, 200.0, LayerId::DEFAULT);
        let across = [v(3000.0, 0.0), v(3000.0, 4000.0)];
        let across = wall(&mut doc, &across, false, None, 100.0, LayerId::DEFAULT);
        let bow = [v(9000.0, 0.0), v(7000.0, 2000.0)];
        let bow = wall(
            &mut doc,
            &bow,
            false,
            Some(v(7000.0, 0.0)),
            150.0,
            LayerId::DEFAULT,
        );
        let front = opening(&mut doc, room, 0, "door.single", (800.0, 900.0, 2100.0));
        change(&mut doc, front, |o| o.leaf = 840.0);
        let inner = opening(&mut doc, across, 0, "door.single", (500.0, 800.0, 2100.0));
        opening(&mut doc, room, 2, "window.fixed", (600.0, 1200.0, 1200.0));
        opening(&mut doc, bow, 0, "window.fixed", (1000.0, 1000.0, 0.0));
        change(&mut doc, inner, |o| {
            o.hand = Hand::Right;
            o.facing = WallFace::Right;
            o.leaf = 760.0;
            o.symbol = Symbol::Library {
                family: "door.single".into(),
                type_name: "760 × 2080".into(),
            };
        });
        walls::regenerate(&mut doc);

        let middle = doc.add_point(v(1500.0, 2000.0));
        let rug = doc.add_circle(middle, 600.0).unwrap();
        doc.set_entity_layer(rug, furniture).unwrap();

        let ends = [v(0.0, -500.0), v(2000.0, -500.0)].map(|p| doc.add_point(p));
        doc.add_line(ends[0], ends[1]).unwrap();

        let mut bed = Block {
            name: "Bed".into(),
            items: rectangle(1000.0, 2000.0),
            ..Default::default()
        };
        let set = |name: &str, base, w| ValueSet {
            name: name.into(),
            base,
            items: rectangle(w, 2000.0),
            ..Default::default()
        };
        bed.sets.insert(1, set("Queen", None, 1500.0));
        bed.sets.insert(2, set("", Some(1), 1550.0));
        bed.sets.insert(3, set("King", None, 1900.0));
        let bed = doc.add_block(bed);
        for (at, angle, mirror, set) in [
            (v(200.0, 1000.0), 0.0, false, 1),
            (v(4500.0, 500.0), 90.0, false, 2),
            (v(4800.0, 3500.0), 180.0, true, AS_DRAWN),
        ] {
            doc.add_instance(Instance {
                angle,
                mirror,
                set,
                ..Instance::new(bed, at)
            })
            .unwrap();
        }

        let c = [
            v(0.0, -9000.0),
            v(8000.0, -9000.0),
            v(8000.0, -4000.0),
            v(0.0, -4000.0),
        ];
        // (Its faces are where Blender's single precision has them exactly.)
        let studio = wall(&mut doc, &c, true, None, 250.0, LayerId::DEFAULT);
        let mut filled = doc.wall(studio).unwrap().clone();
        filled.poche = Some(FillStyle {
            color: Some(Rgb([90, 90, 90])),
            ..FillStyle::solid()
        });
        doc.set_wall(studio, filled).unwrap();
        let column = [v(2000.0, -7000.0), v(2500.0, -7000.0)];
        wall(&mut doc, &column, false, None, 250.0, LayerId::DEFAULT);
        let double = opening(&mut doc, studio, 0, "door.double", (1000.0, 1600.0, 2100.0));
        change(&mut doc, double, |o| {
            o.leaf = 1500.0;
            o.jamb_depth = Some(150.0);
        });
        doc.add_opening(Opening {
            at: OpeningAt::from_start(1000.0),
            height: 2100.0,
            ..Opening::new(studio, 1, 1200.0)
        })
        .unwrap();
        walls::regenerate(&mut doc);
        let ends = [v(5000.0, -8875.0), v(5000.0, -4125.0)].map(|p| doc.add_point(p));
        doc.add_line(ends[0], ends[1]).unwrap();
        for (number, name, at, lines) in [
            ("101", "Kitchen", v(1500.0, 2000.0), false),
            ("102", "Bedroom", v(4000.0, 2000.0), false),
            ("103", "Studio", v(1000.0, -5000.0), true),
            ("", "Store", v(6000.0, -6000.0), false),
        ] {
            doc.add_room(Room {
                name: name.into(),
                number: number.into(),
                at,
                lines,
            });
        }
        marked(&mut doc);
        doc
    }

    /// Walls of other heights joined to a 5 × 4 m house 2.7 m high: one across it as high as a
    /// counter, a garden wall that goes on lower round a corner, and a curved one. And two that
    /// cross, one of them low. A door has a step, and a window its sill.
    fn heights() -> Document {
        let mut doc = Document::new();
        doc.set_wall_height(Some(2700.0.into())).unwrap();
        let c = [
            v(0.0, 0.0),
            v(5000.0, 0.0),
            v(5000.0, 4000.0),
            v(0.0, 4000.0),
        ];
        let house = wall(&mut doc, &c, true, None, 200.0, LayerId::DEFAULT);
        let low = |doc: &mut Document, a, b, arc, t, height: f64| {
            let id = wall(doc, &[a, b], false, arc, t, LayerId::DEFAULT);
            let own = Wall {
                height: Some(height.into()),
                ..doc.wall(id).unwrap().clone()
            };
            doc.set_wall(id, own).unwrap();
            id
        };
        let (a, b) = (v(3000.0, 0.0), v(3000.0, 4000.0));
        let counter = low(&mut doc, a, b, None, 100.0, 1100.0);
        let corner = v(8000.0, 2000.0);
        low(&mut doc, v(5000.0, 2000.0), corner, None, 150.0, 1800.0);
        low(&mut doc, corner, v(8000.0, -1000.0), None, 150.0, 900.0);
        let (a, b) = (v(-2000.0, 4000.0), v(0.0, 2000.0));
        low(&mut doc, a, b, Some(v(0.0, 4000.0)), 120.0, 600.0);
        let c = [v(10_000.0, 0.0), v(14_000.0, 0.0)];
        wall(&mut doc, &c, false, None, 200.0, LayerId::DEFAULT);
        let (a, b) = (v(12_000.0, -2000.0), v(12_000.0, 2000.0));
        low(&mut doc, a, b, None, 100.0, 1000.0);

        let door = opening(&mut doc, house, 0, "door.single", (800.0, 900.0, 2100.0));
        change(&mut doc, door, |o| o.sill = Some(150.0.into()));
        opening(&mut doc, counter, 0, "door.single", (1500.0, 800.0, 2100.0));
        let window = opening(&mut doc, house, 2, "window.fixed", (600.0, 1200.0, 1200.0));
        change(&mut doc, window, |o| o.sill = Some(1000.0.into()));
        walls::regenerate(&mut doc);
        for (name, x) in [("Hall", 1500.0), ("Kitchen", 4000.0)] {
            doc.add_room(Room {
                name: name.into(),
                number: String::new(),
                at: v(x, 1000.0),
                lines: false,
            });
        }
        doc
    }

    /// A section straight through the house, one jogged through house and studio that points at
    /// a view on a sheet, and an elevation mark looking two ways.
    fn marked(doc: &mut Document) {
        let crop = drift_core::Bounds {
            min: v(20_000.0, 0.0),
            max: v(30_000.0, 4000.0),
        };
        let view = doc.add_view(View::new("Section B", crop, 50.0));
        let mut sheet = Sheet::new("Sections");
        sheet.fields.number = "A-301".into();
        sheet.viewports.push(Viewport::new(view, v(150.0, 100.0)));
        doc.add_sheet(sheet);
        let section = |a, b, via, label: &str, flip, view| Annotation::Section {
            a,
            b,
            via,
            label: label.into(),
            sheet: String::new(),
            flip,
            view,
            set: MarkSet::default(),
        };
        let (a, b) = (v(-1000.0, 1000.0), v(6000.0, 1000.0));
        doc.add_annotation(section(a, b, vec![], "A", false, None))
            .unwrap();
        let (a, b) = (v(1500.0, 5000.0), v(3500.0, -10_000.0));
        let via = vec![v(1500.0, -2000.0), v(3500.0, -2000.0)];
        doc.add_annotation(section(a, b, via, "", true, Some(view)))
            .unwrap();
        doc.add_annotation(Annotation::Elevation {
            at: v(2500.0, -2000.0),
            angle: 90.0,
            label: "1".into(),
            sheet: "A-201".into(),
            view: None,
            more: vec![drift_core::Arm {
                angle: -90.0,
                label: "2".into(),
                sheet: String::new(),
                view: Some(view),
                port: None,
            }],
            set: MarkSet::default(),
        })
        .unwrap();
    }

    #[test]
    fn section_and_elevation_marks_are_where_they_cut_and_look() {
        let mut doc = plan();
        let file = link_file(&doc, "Plan.drift");
        let view = doc.views().next().unwrap().0.to_string();
        let look = |angle: f64, label: &str, sheet: &str, view: Option<&str>| LinkLook {
            angle,
            label: label.into(),
            sheet: sheet.into(),
            view: view.map(Into::into),
        };
        let ids: Vec<String> = doc.annotations().map(|(id, _)| id.to_string()).collect();
        let [straight, jogged, elevation] = &file.marks[..] else {
            panic!("{:?}", file.marks);
        };
        assert_eq!(
            [&straight.id, &jogged.id, &elevation.id],
            [&ids[0], &ids[1], &ids[2]]
        );
        // Left to right, it looks up the page.
        assert_eq!(straight.kind, "section");
        assert_eq!(straight.points, [[-1.0, 1.0], [6.0, 1.0]]);
        assert_eq!(straight.looks, [look(90.0, "A", "", None)]);
        // Down the page and flipped, it looks to the left of the page, square to its first
        // stretch; and it reads its view's number.
        assert_eq!(
            jogged.points,
            [[1.5, 5.0], [1.5, -2.0], [3.5, -2.0], [3.5, -10.0]]
        );
        assert_eq!(jogged.looks, [look(180.0, "1", "A-301", Some(&view))]);
        assert_eq!(elevation.kind, "elevation");
        assert_eq!(elevation.points, [[2.5, -2.0]]);
        assert_eq!(
            elevation.looks,
            [
                look(90.0, "1", "A-201", None),
                look(270.0, "1", "A-301", Some(&view)),
            ]
        );
        // Taken off the sheet, the view has no number to read. And a line with no length is no cut.
        let sheet = doc.sheets().next().unwrap().0;
        doc.remove_sheet(sheet);
        doc.add_annotation(Annotation::Section {
            a: v(1.0, 1.0),
            b: v(1.0, 1.0),
            via: vec![],
            label: "C".into(),
            sheet: String::new(),
            flip: false,
            view: None,
            set: MarkSet::default(),
        })
        .unwrap();
        let file = link_file(&doc, "Plan.drift");
        assert_eq!(file.marks.len(), 3);
        assert_eq!(file.marks[1].looks, [look(180.0, "", "", Some(&view))]);
        assert_eq!(parse(&write(&doc, "Plan.drift")).unwrap(), file);
        assert_eq!(
            [degrees(-1e-12), degrees(360.0), degrees(-45.0)],
            [0.0, 0.0, 315.0]
        );
    }

    /// How far a loop's `i` pieces go and how far its `o` ones do, in m (straight ones).
    fn lengths(l: &Loop, faces: &str) -> [f64; 2] {
        assert_eq!(l.knots.len(), faces.len());
        let mut out = [0.0; 2];
        for (k, c) in faces.chars().enumerate() {
            let (a, b) = (l.knots[k].co, l.knots[(k + 1) % l.knots.len()].co);
            out[usize::from(c == 'o')] += (a[0] - b[0]).hypot(a[1] - b[1]);
        }
        out.map(|x| (x * 1e6).round() / 1e6)
    }

    #[test]
    fn faces_that_bound_a_room_or_what_walls_enclose_are_inside() {
        let mut doc = plan();
        let of = |file: &LinkFile, w: usize| {
            let mut sum = [0.0; 2];
            for r in &file.walls[w].regions {
                for (l, faces) in std::iter::once(&r.outer).chain(&r.holes).zip(&r.faces) {
                    let [i, o] = lengths(l, faces);
                    sum = [sum[0] + i, sum[1] + o];
                }
            }
            sum.map(|x| (x * 1e6).round() / 1e6)
        };
        let file = link_file(&doc, "Plan.drift");
        // Round both rooms inside, less the front door, the window, and the door between
        // (which has a room on each face); all round outside less two, and every jamb.
        let round = 2.0 * (2.85 + 3.8) + 2.0 * (1.85 + 3.8) - 0.9 - 1.2 - 2.0 * 0.8;
        let out = 2.0 * (5.2 + 4.2) - 0.9 - 1.2 + 4.0 * 0.2 + 2.0 * 0.1;
        let near = |got: [f64; 2], want: [f64; 2]| {
            let off = (got[0] - want[0]).abs() + (got[1] - want[1]).abs();
            assert!(off < 1e-6, "{got:?} for {want:?}");
        };
        near(of(&file, 0), [round, out]);
        let on = |w: usize| file.walls[w].openings.iter().map(|o| o.faces.clone());
        let doors: Vec<String> = on(0).collect();
        assert!(
            ["io", "oi"].contains(&doors[0].as_str()) && doors[1] == "ii",
            "{doors:?}"
        );
        // The curved wall stands free, and the column in a room.
        assert_eq!(of(&file, 1)[0], 0.0);
        assert_eq!(on(1).collect::<Vec<_>>(), ["oo"]);
        near(of(&file, 3), [1.5, 0.0]);
        // With no rooms placed, what the walls enclose is inside all the same.
        let rooms: Vec<RoomId> = doc.rooms().map(|(id, _)| id).collect();
        for id in rooms {
            doc.remove_room(id);
        }
        let bare = link_file(&doc, "Plan.drift");
        assert_eq!(bare.walls, {
            let mut walls = file.walls.clone();
            for o in walls.iter_mut().flat_map(|w| &mut w.openings) {
                o.rooms.clear();
            }
            walls
        });
        // Three walls and a drawn line: inside once that is a room.
        let mut doc = Document::new();
        let c = [
            v(4000.0, 0.0),
            v(0.0, 0.0),
            v(0.0, 3000.0),
            v(4000.0, 3000.0),
        ];
        wall(&mut doc, &c, false, None, 200.0, LayerId::DEFAULT);
        walls::regenerate(&mut doc);
        let ends = [v(4000.0, 100.0), v(4000.0, 2900.0)].map(|p| doc.add_point(p));
        doc.add_line(ends[0], ends[1]).unwrap();
        assert_eq!(of(&link_file(&doc, "Plan.drift"), 0)[0], 0.0);
        doc.add_room(Room {
            at: v(2000.0, 1500.0),
            lines: true,
            ..Room::default()
        });
        assert_eq!(of(&link_file(&doc, "Plan.drift"), 0)[0], 2.0 * 3.9 + 2.8);
    }

    #[test]
    fn walls_have_the_color_of_a_solid_fill_of_their_own() {
        let mut doc = plan();
        let ids: Vec<WallId> = doc.walls().map(|(id, _)| id).collect();
        let grey = Some(Rgb([90, 90, 90]));
        let hatch = FillStyle::default();
        for (id, fill) in [
            (
                ids[2],
                Some(FillStyle {
                    color: grey,
                    ..FillStyle::solid()
                }),
            ),
            (
                ids[3],
                Some(FillStyle {
                    color: grey,
                    ..hatch
                }),
            ),
            (ids[4], None),
        ] {
            let mut w = doc.wall(id).unwrap().clone();
            w.poche = fill;
            doc.set_wall(id, w).unwrap();
        }
        walls::regenerate(&mut doc);
        let fills: Vec<_> = link_file(&doc, "Plan.drift")
            .walls
            .iter()
            .map(|w| w.fill)
            .collect();
        assert_eq!(fills, [None, Some([90, 90, 90]), None, None]);
    }

    /// The area a loop goes round, in m² (its straight pieces only, from knot to knot).
    fn area(knots: &[profiles::Knot]) -> f64 {
        let n = knots.len();
        (0..n)
            .map(|i| {
                let (a, b) = (knots[i].co, knots[(i + 1) % n].co);
                (a[0] * b[1] - a[1] * b[0]) / 2.0
            })
            .sum()
    }

    fn gap(o: &LinkOpening) -> f64 {
        area(&[&o.sides[0].knots[..], &o.sides[1].knots[..]].concat())
    }

    #[test]
    fn a_link_file_round_trips_through_its_text() {
        let file = link_file(&plan(), "Plan.drift");
        let text = write(&plan(), "Plan.drift");
        assert_eq!(parse(&text).unwrap(), file);
        assert!(parse(&text.replace("\"version\": 1", "\"version\": 2")).is_err());
        assert!(parse(&text.replace("drift-link", "other")).is_err());
    }

    #[test]
    fn joined_walls_are_one_entry_with_their_openings_cut() {
        let file = link_file(&plan(), "Plan.drift");
        let ids: Vec<Vec<&str>> = file
            .walls
            .iter()
            .map(|w| w.walls.iter().map(String::as_str).collect())
            .collect();
        assert_eq!(ids, [vec!["w1", "w2"], vec!["w3"], vec!["w8"], vec!["w9"]]);
        let house = &file.walls[0];
        assert_eq!(house.openings.len(), 3);
        // The room's outline (18 m × 0.2) and the wall across it (3.8 m × 0.1), less the
        // openings.
        let solid: f64 = house
            .regions
            .iter()
            .map(|r| {
                let holes: f64 = r.holes.iter().map(|h| area(&h.knots)).sum();
                assert!(area(&r.outer.knots) > 0.0 && holes <= 0.0);
                area(&r.outer.knots) + holes
            })
            .sum();
        let cut = 0.9 * 0.2 + 1.2 * 0.2 + 0.8 * 0.1;
        assert!(
            (solid - (18.0 * 0.2 + 3.8 * 0.1 - cut)).abs() < 1e-6,
            "{solid}"
        );
        // The sides go round each gap counter-clockwise.
        let gaps: Vec<(&str, f64, Option<f64>)> = house
            .openings
            .iter()
            .map(|o| (o.kind.as_str(), (gap(o) * 1e6).round() / 1e6, o.height))
            .collect();
        assert_eq!(
            gaps,
            [
                ("door", 0.18, Some(2.1)),
                ("door", 0.08, Some(2.1)),
                ("window", 0.24, Some(1.2)),
            ]
        );
        assert_eq!(house.openings[0].mark.as_deref(), Some("D01"));
    }

    fn region_area(r: &LinkRegion) -> f64 {
        area(&r.outer.knots) + r.holes.iter().map(|h| area(&h.knots)).sum::<f64>()
    }

    #[test]
    fn rooms_have_their_outlines_and_the_doors_between_them() {
        let doc = plan();
        let file = link_file(&doc, "Plan.drift");
        let ids: Vec<String> = doc.rooms().map(|(id, _)| id.to_string()).collect();
        let had: Vec<&str> = file.rooms.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(had, ids);
        let shapes = room_shapes_of(&doc, &RoomWalls::of(&doc));
        let sizes = [
            2.85 * 3.8,
            1.85 * 3.8,
            4.875 * 4.75 - 0.5 * 0.25,
            2.875 * 4.75,
        ];
        for ((r, size), shape) in file.rooms.iter().zip(sizes).zip(shapes.values()) {
            let made = region_area(&r.outline);
            let own = shape.own().unwrap() / 1e6;
            assert!((made - own).abs() < 1e-9, "{}: {made} for {own}", r.name);
            assert!((made - size).abs() < 1e-9, "{}: {made} for {size}", r.name);
            assert!(r.outline.holes.iter().all(|h| area(&h.knots) < 0.0));
        }
        let holes: Vec<usize> = file.rooms.iter().map(|r| r.outline.holes.len()).collect();
        assert_eq!(holes, [0, 0, 1, 0]);
        let title = |r: &LinkRoom| (r.number.clone(), r.name.clone());
        assert_eq!(title(&file.rooms[0]), ("101".into(), "Kitchen".into()));
        assert_eq!(title(&file.rooms[3]), (String::new(), "Store".into()));
        // The front door, the door between, the window; the double door and the way out.
        let on = |w: usize| file.walls[w].openings.iter().map(|o| o.rooms.clone());
        let [k, b, s, t] = [0, 1, 2, 3].map(|i| ids[i].clone());
        let between = vec![k.clone(), b.clone()];
        assert_eq!(on(0).collect::<Vec<_>>(), [vec![k], between, vec![b]]);
        assert_eq!(on(2).collect::<Vec<_>>(), [vec![s], vec![t]]);
    }

    #[test]
    fn a_room_with_no_area_is_held_and_one_that_shares_is_left_out() {
        let mut doc = plan();
        let id = |doc: &Document, n: usize| doc.rooms().nth(n).unwrap().0;
        let (kitchen, bedroom) = (id(&doc, 0), id(&doc, 1));
        // The wall between them deleted: the first has it all.
        let across = doc.walls().nth(1).unwrap().0;
        let one: Vec<OpeningId> = doc
            .openings()
            .filter(|(_, o)| o.wall == across)
            .map(|(id, _)| id)
            .collect();
        for o in one {
            doc.remove_opening(o);
        }
        doc.remove_wall(across);
        walls::regenerate(&mut doc);
        let file = link_file(&doc, "Plan.drift");
        let has = |f: &LinkFile, r: RoomId| f.rooms.iter().any(|x| x.id == r.to_string());
        assert!(has(&file, kitchen) && !has(&file, bedroom));
        assert!(file.held.is_empty(), "{:?}", file.held);
        // Out in the open, there is nothing round it.
        let room = doc.room(kitchen).unwrap().clone();
        doc.set_room(
            kitchen,
            Room {
                at: v(-5000.0, 0.0),
                ..room
            },
        );
        let file = link_file(&doc, "Plan.drift");
        assert!(!has(&file, kitchen) && has(&file, bedroom));
        assert_eq!(file.held, [kitchen.to_string()]);
    }

    /// A round room with a door: its outline is in the same pieces as its wall's, so the two
    /// meet however they are cut into straight ones.
    #[test]
    fn a_round_rooms_outline_has_the_knots_of_its_wall() {
        let mut doc = Document::new();
        let c = [v(3000.0, 0.0), v(-3000.0, 0.0)];
        let drum = wall(
            &mut doc,
            &c,
            true,
            Some(DVec2::ZERO),
            200.0,
            LayerId::DEFAULT,
        );
        opening(&mut doc, drum, 0, "door.single", (1234.0, 900.0, 2100.0));
        walls::regenerate(&mut doc);
        doc.add_room(Room {
            at: v(100.0, 100.0),
            ..Room::default()
        });
        let file = link_file(&doc, "Plan.drift");
        let near = |a: &[f64; 2], b: &[f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8;
        let room = &file.rooms[0].outline.outer.knots;
        let inside = |k: &&profiles::Knot| (k.co[0].hypot(k.co[1]) - 2.9).abs() < 1e-6;
        let w = &file.walls[0];
        let regions = w.regions.iter();
        let loops = regions.flat_map(|r| std::iter::once(&r.outer).chain(&r.holes));
        let along: Vec<&profiles::Knot> = loops
            .chain(&w.openings[0].sides)
            .flat_map(|l| l.knots.iter().filter(inside))
            .collect();
        assert!(along.len() > 8 && room.len() > 8);
        for k in &along {
            assert!(room.iter().any(|r| near(&r.co, &k.co)), "{:?}", k.co);
        }
        for r in room {
            assert!(along.iter().any(|k| near(&r.co, &k.co)), "{:?}", r.co);
        }
        // Each piece of the arcs says which side it is on.
        for (l, faces) in (w.regions.iter()).flat_map(|r| {
            let loops = std::iter::once(&r.outer).chain(&r.holes);
            loops.zip(&r.faces)
        }) {
            assert!(l.knots.len() == faces.len() && faces.len() > 8, "{faces}");
            let next = l.knots.iter().cycle().skip(1);
            for ((a, b), face) in l.knots.iter().zip(next).zip(faces.chars()) {
                assert_eq!(face == 'i', inside(&a) && inside(&b), "{:?}", a.co);
            }
        }
    }

    #[test]
    fn a_gap_in_a_curved_wall_follows_its_faces() {
        let file = link_file(&plan(), "Plan.drift");
        let o = &file.walls[1].openings[0];
        assert_eq!(o.height, None, "not known");
        let radii: Vec<Vec<f64>> = o
            .sides
            .iter()
            .map(|s| {
                let r = |k: &profiles::Knot| (k.co[0] - 7.0).hypot(k.co[1]);
                s.knots.iter().map(r).collect()
            })
            .collect();
        let on = |rs: &[f64], r: f64| rs.iter().all(|x| (x - r).abs() < 1e-6);
        assert!(
            (on(&radii[0], 1.925) && on(&radii[1], 2.075))
                || (on(&radii[0], 2.075) && on(&radii[1], 1.925)),
            "{radii:?}"
        );
        assert!(gap(o) > 0.14, "counter-clockwise: {}", gap(o));
        // Its ends are corners of what is left of the wall.
        let corners: Vec<[f64; 2]> = file.walls[1]
            .regions
            .iter()
            .flat_map(|r| r.outer.knots.iter().map(|k| k.co))
            .collect();
        for s in &o.sides {
            for end in [s.knots.first().unwrap().co, s.knots.last().unwrap().co] {
                let near = |c: &[f64; 2]| (c[0] - end[0]).hypot(c[1] - end[1]) < 1e-8;
                assert!(corners.iter().any(near), "{end:?}");
            }
        }
    }

    /// Each opening's symbol, by its mark.
    fn symbols(file: &LinkFile) -> BTreeMap<String, Option<LinkSymbol>> {
        let all = file.walls.iter().flat_map(|w| &w.openings);
        all.map(|o| (o.mark.clone().unwrap(), o.symbol.clone()))
            .collect()
    }

    #[test]
    fn an_opening_says_what_is_in_it_and_where_it_stands() {
        let all = symbols(&link_file(&plan(), "Plan.drift"));
        let of = |mark: &str| all[mark].clone().unwrap();
        // The front door: from the left face of the wall along y = 0, hinged on the left of
        // someone in the room, so at its far jamb and running back along the wall.
        let front = of("D01");
        assert_eq!(front.name, "Door – Single Swing");
        assert_eq!(front.type_name, None);
        assert_eq!(
            (front.hand.as_str(), front.facing.as_str()),
            ("left", "left")
        );
        assert_eq!(
            (front.at, front.angle, front.mirror),
            ([1.7, 0.1], 180.0, false)
        );
        assert_eq!((front.width, front.thickness), (0.9, 0.2));
        assert_eq!((front.leaf, front.jamb), (0.84, [0.03, 0.2]));
        // The one between the rooms: up the wall along x = 3, from its right face, hinged on
        // the right.
        let inner = of("D02");
        assert_eq!(inner.type_name.as_deref(), Some("760 × 2080"));
        assert_eq!(
            (inner.hand.as_str(), inner.facing.as_str()),
            ("right", "right")
        );
        assert_eq!((inner.at, inner.mirror), ([3.05, 1.3], true));
        assert_eq!((inner.leaf, inner.jamb), (0.76, [0.02, 0.1]));
        // Mirrored, its x runs the other way from its angle: down the wall.
        assert_eq!(inner.angle.rem_euclid(360.0), 90.0);
        assert_eq!(of("D03").jamb, [0.05, 0.15]);
        assert_eq!(of("D03").layer, "l0");
        assert_eq!(all["O01"], None, "a plain cut");
        // Curved: along the chord, on the face.
        let bow = of("W02");
        assert!((bow.width - 2.0 * 1.925 * 0.25f64.sin()).abs() < 1e-6);
        let r = (bow.at[0] - 7.0).hypot(bow.at[1]);
        assert!((r - 1.925).abs() < 1e-6, "{r}");
    }

    #[test]
    fn a_wall_that_cannot_be_made_is_held() {
        let mut doc = plan();
        assert!(!write(&doc, "Plan.drift").contains("held"));
        // The bow pulled in until it is tighter than its wall is thick.
        let (id, bow) = doc.walls().nth(2).map(|(id, w)| (id, w.clone())).unwrap();
        let curve = doc.path(bow.centre).unwrap().curves[0];
        let [a, b] = doc.get(curve).unwrap().kind.ends().unwrap();
        doc.set_point(a, v(7050.0, 0.0)).unwrap();
        doc.set_point(b, v(7000.0, 50.0)).unwrap();
        walls::regenerate(&mut doc);
        assert!(!doc.wall(id).unwrap().made.is_empty(), "still shown");
        let file = link_file(&doc, "Plan.drift");
        assert_eq!(file.held, [id.to_string()]);
        assert_eq!(file.walls.len(), 3);
        assert_eq!(parse(&write(&doc, "Plan.drift")).unwrap(), file);
    }

    #[test]
    fn copies_are_placed_and_each_way_a_block_is_shown_is_in() {
        let file = link_file(&plan(), "Plan.drift");
        let bed = &file.blocks[0];
        let sets: Vec<(&str, Option<&str>, Option<&str>)> = bed
            .sets
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_deref(), s.base.as_deref()))
            .collect();
        // King has no copies, so it isn't here.
        assert_eq!(
            sets,
            [
                ("0", None, None),
                ("1", Some("Queen"), None),
                ("2", None, Some("1")),
            ]
        );
        // A type is there for a copy that changes it, with no copy of its own.
        let mut doc = plan();
        let queen = doc.instances().find(|(_, i)| i.set == 1).unwrap().0;
        doc.remove_instance(queen);
        let sets = &link_file(&doc, "Plan.drift").blocks[0].sets;
        assert_eq!(sets.len(), 3);
        assert_eq!(sets[1].name.as_deref(), Some("Queen"));
        let c = &file.copies[2];
        assert_eq!((c.at, c.angle, c.mirror), ([4.8, 3.5], 180.0, true));
        assert_eq!(c.set, "0");
    }

    #[test]
    fn curves_go_by_layer_without_the_walls() {
        let doc = plan();
        let file = link_file(&doc, "Plan.drift");
        let rug = file
            .curves
            .iter()
            .find(|c| c.layer != LayerId::DEFAULT.to_string())
            .unwrap();
        assert_eq!(rug.loops.len(), 1);
        assert!(rug.loops[0].closed);
        let layer = file.layers.iter().find(|l| l.id == rug.layer).unwrap();
        assert_eq!(
            (layer.name.as_str(), layer.color),
            ("Furniture", Some([200, 80, 20]))
        );
        // On the walls' own layer, the step outside and nothing of theirs, jambs included.
        assert_eq!(file.curves.len(), 2);
        let step = file.curves.iter().find(|c| c.layer != rug.layer).unwrap();
        // (And the line across the studio.)
        assert_eq!(step.loops.len(), 2);
        assert_eq!(step.loops[0].knots[1].co, [2.0, -0.5]);
    }

    #[test]
    fn the_file_beside_a_drawing_is_the_link() {
        let dir = std::env::temp_dir().join(format!("drift-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let drawing = dir.join("Plan.drift");
        let doc = plan();
        // Not linked: nothing is written.
        assert!(!update_beside(&drawing, &doc).unwrap());
        assert!(!path_beside(&drawing).exists());
        write_beside(&drawing, &doc).unwrap();
        assert!(is_linked(&drawing));
        assert!(update_beside(&drawing, &Document::new()).unwrap());
        let text = std::fs::read_to_string(path_beside(&drawing)).unwrap();
        let file = parse(&text).unwrap();
        assert_eq!(file.source, "Plan.drift");
        assert!(file.walls.is_empty());
        unlink(&drawing).unwrap();
        unlink(&drawing).unwrap();
        assert!(!is_linked(&drawing));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn heights_and_sills_go_along_where_they_are_set() {
        let mut doc = plan();
        let plain = write(&doc, "Plan.drift");
        assert!(!plain.contains("sill") && !plain.contains("\"wall_height\""));
        assert!(!plain.contains("\"heights\""));
        doc.set_wall_height(Some(2700.0.into())).unwrap();
        // The wall across the room has another door, and is lower; the curved one is as high as the drawing says.
        let across = doc.walls().nth(1).map(|(id, w)| (id, w.clone())).unwrap();
        let lower = drift_core::Wall {
            height: Some(1100.0.into()),
            ..across.1
        };
        doc.set_wall(across.0, lower).unwrap();
        opening(
            &mut doc,
            across.0,
            0,
            "door.single",
            (2500.0, 800.0, 2100.0),
        );
        walls::regenerate(&mut doc);
        let window = (doc.openings())
            .find(|(_, o)| o.kind() == FamilyKind::Window)
            .map(|(id, o)| (id, o.clone()))
            .unwrap();
        let raised = Opening {
            sill: Some(900.0.into()),
            ..window.1
        };
        doc.set_opening(window.0, raised).unwrap();

        let text = write(&doc, "Plan.drift");
        let file = parse(&text).unwrap();
        assert_eq!(file, link_file(&doc, "Plan.drift"));
        assert_eq!(file.wall_height, Some(2.7));
        let across = across.0.to_string();
        let house = &file.walls[0];
        assert_eq!(house.heights, BTreeMap::from([(across.clone(), 1.1)]));
        // What is between the wall's two doors is its own alone.
        let alone = |r: &&LinkRegion| r.walls == [across.as_str()];
        assert_eq!(house.regions.iter().filter(alone).count(), 1);
        assert!(house.regions.iter().all(|r| !r.walls.is_empty()));
        // Each piece of an outline says whose face it is: here, by where it is.
        for r in &house.regions {
            let loops: Vec<_> = std::iter::once(&r.outer).chain(&r.holes).collect();
            assert_eq!(r.of.len(), loops.len());
            for (l, of) in loops.iter().zip(&r.of) {
                assert_eq!(of.len(), l.knots.len());
                for (i, wall) in of.iter().enumerate() {
                    let (a, b) = (l.knots[i].co, l.knots[(i + 1) % l.knots.len()].co);
                    let within = |p: [f64; 2]| (p[0] - 3.0).abs() < 0.051;
                    let whole = (a[1] - b[1]).abs() > 3.9;
                    let its = within(a) && within(b) && !whole;
                    assert_eq!(*wall == across, its, "{a:?} {b:?}");
                }
            }
        }
        assert!(file.walls[1].heights.is_empty());
        let bare = |r: &LinkRegion| r.walls.is_empty() && r.of.is_empty();
        assert!(file.walls[1].regions.iter().all(bare));
        for o in file.walls.iter().flat_map(|w| &w.openings) {
            let set = (o.id == window.0.to_string()).then_some(0.9);
            assert_eq!(o.sill, set, "{}", o.id);
        }
    }

    /// The add-on's tests read these files: they must be exactly what Drift writes.
    #[test]
    fn the_blender_add_on_fixture_is_what_drift_writes() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/blender/tests/fixtures");
        for (doc, name) in [(plan(), "Plan"), (heights(), "Heights")] {
            let fixture = fixtures.join(format!("{name}.{EXTENSION}"));
            let text = write(&doc, &format!("{name}.drift"));
            if std::env::var_os("DRIFT_BLESS").is_some() {
                std::fs::write(&fixture, &text).unwrap();
            }
            let on_disk = std::fs::read_to_string(&fixture)
                .expect("the fixture (run with DRIFT_BLESS=1 to write it)")
                .replace("\r\n", "\n");
            assert_eq!(on_disk, text);
        }
    }
}
