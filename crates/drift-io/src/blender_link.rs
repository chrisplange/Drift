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
//!              "regions": [{"outer": …, "holes": […]}],
//!              "openings": [{"id": "o3", "wall": "w1", "kind": "door", "mark": "D01",
//!                            "width": 0.9, "height": 2.1, "sides": […, …]}]}]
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
//!   know it. Drift has no wall heights or sills: those are Blender's.
//!
//! A wall that can't be made as it stands is left out of `walls` and named in `held` (left out
//! when empty): it is to stay as it was.
//!
//! The file is kept up to date for as long as it is there ([`is_linked`]): starting the link
//! writes it, and deleting it stops the link. So nothing about it is kept in the drawing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use drift_core::blocks::AS_DRAWN;
use drift_core::openings::FamilyKind;
use drift_core::{
    BlockId, DVec2, Document, EntityId, FaceKey, LayerId, LineKind, OpeningId, Part, Shape,
    Station, WallId, arc_shape,
};
use drift_geom::regions::{Edge, Loop as EdgeLoop};
use drift_geom::walls::{self, Generated, Seg};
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
    /// Walls that can't be made as they are now (an arc tighter than its wall is thick, half-way
    /// through a drag): Drift goes on showing them as they were, and so should Blender.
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
    pub layer: String,
    pub regions: Vec<LinkRegion>,
    pub openings: Vec<LinkOpening>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkRegion {
    pub outer: Loop,
    pub holes: Vec<Loop>,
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
    /// The wall's faces across the gap (open loops): the first from one jamb to the other, the
    /// second back again.
    pub sides: [Loop; 2],
}

/// The drawing as a link file. `source` is its file's name.
pub fn link_file(doc: &Document, source: &str) -> LinkFile {
    let (walls, held) = wall_groups(doc);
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

/// The walls, each run of joined ones an entry, in the order of their first walls. And those that
/// can't be made.
fn wall_groups(doc: &Document) -> (Vec<LinkWalls>, Vec<String>) {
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
    // Every outer loop with its holes, and the walls round them.
    let mut found: Vec<(BTreeSet<WallId>, LinkRegion)> = Vec::new();
    for outer in g.loops.iter().filter(|l| l.key.hole == 0) {
        let holes: Vec<_> = g
            .loops
            .iter()
            .filter(|h| h.lead == outer.lead && h.key.outer == outer.key.outer && h.key.hole > 0)
            .collect();
        let Some(region) = g.loop_of(outer).map(|l| LinkRegion {
            outer: closed(&l),
            holes: holes
                .iter()
                .filter_map(|h| g.loop_of(h))
                .map(|l| closed(&l))
                .collect(),
        }) else {
            continue;
        };
        let round = std::iter::once(outer).chain(holes);
        let ids = round.flat_map(|l| l.edges.iter().map(|(w, _)| *w));
        found.push((ids.collect(), region));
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
    let segs: BTreeMap<WallId, &[Seg]> = inputs.iter().map(|w| (w.id, &w.segs[..])).collect();
    let groups = groups
        .into_iter()
        .map(|(ids, regions)| LinkWalls {
            layer: ids
                .first()
                .and_then(|w| doc.wall(*w))
                .map_or(LayerId::DEFAULT, |w| w.layer)
                .to_string(),
            regions,
            openings: doc
                .openings()
                .filter(|(id, o)| ids.contains(&o.wall) && !g.unfit.contains(id))
                .filter_map(|(id, o)| {
                    let seg = segs.get(&o.wall)?.get(usize::from(o.seg))?;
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
                        sides: sides(&g, id, o.wall, o.seg, seg)?,
                    })
                })
                .collect(),
            walls: ids.iter().map(WallId::to_string).collect(),
        })
        .collect();
    (groups, held)
}

fn metres(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e9
}

/// The two stretches of face an opening took out of its wall.
fn sides(g: &Generated, id: OpeningId, wall: WallId, seg: u16, along: &Seg) -> Option<[Loop; 2]> {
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
    let face = |a: DVec2, b: DVec2, forward: bool| {
        let chain: Chain = match *along {
            Seg::Line { .. } => cubics(&Shape::Line { a, b }),
            Seg::Arc { center, ccw, .. } if ccw == forward => cubics(&arc_shape(center, a, b)),
            Seg::Arc { center, .. } => reversed(&cubics(&arc_shape(center, b, a))),
        };
        knots_open(&chain)
    };
    Some([
        face(first.0, second.1, true),
        face(second.0, first.1, false),
    ])
}

/// A loop of lines and arcs, run the way it goes.
fn closed(l: &EdgeLoop) -> Loop {
    let chain: Chain = l
        .edges
        .iter()
        .flat_map(|e| match *e {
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
        })
        .collect();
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
        Appearance, Block, BlockItem, Instance, Layer, Opening, OpeningAt, Rgb, Symbol, ValueSet,
        Wall,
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

    /// A 5 × 4 m room with a door and a window, a wall across it, a curved wall apart with a
    /// window of no known height, a rug, a step outside, and three beds.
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
        opening(&mut doc, room, 0, "door.single", (800.0, 900.0, 2100.0));
        opening(&mut doc, across, 0, "door.single", (500.0, 800.0, 2100.0));
        opening(&mut doc, room, 2, "window.fixed", (600.0, 1200.0, 1200.0));
        opening(&mut doc, bow, 0, "window.fixed", (1000.0, 1000.0, 0.0));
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
        doc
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
        assert_eq!(ids, [vec!["w1", "w2"], vec!["w3"]]);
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

    #[test]
    fn a_wall_that_cannot_be_made_is_held() {
        let mut doc = plan();
        assert!(!write(&doc, "Plan.drift").contains("held"));
        // The bow pulled in until it is tighter than its wall is thick.
        let (id, bow) = doc.walls().last().map(|(id, w)| (id, w.clone())).unwrap();
        let curve = doc.path(bow.centre).unwrap().curves[0];
        let [a, b] = doc.get(curve).unwrap().kind.ends().unwrap();
        doc.set_point(a, v(7050.0, 0.0)).unwrap();
        doc.set_point(b, v(7000.0, 50.0)).unwrap();
        walls::regenerate(&mut doc);
        assert!(!doc.wall(id).unwrap().made.is_empty(), "still shown");
        let file = link_file(&doc, "Plan.drift");
        assert_eq!(file.held, [id.to_string()]);
        assert_eq!(file.walls.len(), 1);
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
        assert_eq!(step.loops.len(), 1);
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

    /// The add-on's tests read this file: it must be exactly what Drift writes.
    #[test]
    fn the_blender_add_on_fixture_is_what_drift_writes() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../integrations/blender/tests/fixtures/Plan.drift-link.json"
        );
        let text = write(&plan(), "Plan.drift");
        if std::env::var_os("DRIFT_BLESS").is_some() {
            std::fs::write(fixture, &text).unwrap();
        }
        let on_disk = std::fs::read_to_string(fixture)
            .expect("the fixture (run with DRIFT_BLESS=1 to write it)")
            .replace("\r\n", "\n");
        assert_eq!(on_disk, text);
    }
}
