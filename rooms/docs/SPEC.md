# Drift Rooms: build specification

A new desktop app for interior designers, in Rust (eframe/egui + wgpu), on branch
`claude/room-model`. It shares the Drift repository and borrows Drift's output crates, and
nothing else: Drift's canvas, file format and rules (CLAUDE.md's tiers, FEATURES.md) don't apply
here. Nothing on this branch is for merging into `main`.

## The idea

One model of rooms. The plan, the 3D view, each wall's elevation and the printed sheets are all
views of it, and every view is editable: drag a door in an elevation and the plan has changed.
No families, view templates or setup.

The people: an interior design office (hospitality, residential). They draft every elevation by
hand in Illustrator. The principal will never learn Revit. Their sheets are full of finish codes
(`T-11` tile, `WC-4` wallcovering, `PT-9` paint, `HW-4` hardware) tagged on plans and elevations
and listed in a finish schedule. `rooms/docs/reference/*.md` describes their drawings, measured.
The target is their sheet of room elevations: a small room's four walls side by side, tile
wainscot to a height, base course, wallcovering above, an arched door, fixtures, grab bars, a
mirror and a light, each tagged and dimensioned above the floor.

## Crates

| Crate | What | Depends on |
|---|---|---|
| `crates/rooms-model` | The model (`types.rs`), lengths (`units.rs`), wall edits (`graph.rs`), geometry found from the model (`derive.rs`) | glam, serde |
| `crates/rooms-catalog` | Things placed in rooms as solids (`solid.rs`, `entries.rs`), their triangles (`mesh.rs`) and outlines seen from a side (`project.rs`) | rooms-model |
| `crates/rooms-draw` | Drawings generated from the model: the format (`ir.rs`), plans, elevations, patterns, notes, sheets, and PDF/SVG through `drift-draft` and `drift-io` | the two above, drift-draft, drift-io |
| `crates/rooms-app` | The app: 2D views on egui's painter, the 3D view on wgpu, tools, panels | all |
| `apps/rooms` | The binary `drift-rooms` | rooms-app |

`types.rs`, `solid.rs` and `ir.rs` are the contracts: written first, changed only by agreement
(say so in your report if you had to).

## Conventions

- **Inches** everywhere in the model, as `f64`. Plan: x right, y up (north). z up from the
  finished floor. Angles in degrees counter-clockwise from +x unless a name says radians.
- **A wall** runs from node `a` to node `b`, centred on that line. Its `Left` face is on the side
  of `(b - a)` turned 90° counter-clockwise.
- **A room** is the area the walls round its `seed` point enclose. Which walls is derived, never
  stored. Its outline runs counter-clockwise along the wall *faces* (mitred at corners).
- **An elevation** of a room looks along `look = (cos dir, sin dir)`. Its `right` is
  `(look.y, -look.x)` (looking north, right is east). A point `p` at height `z` is drawn at
  `u = (p - origin) · right`, `z`; it is `depth = (p - origin) · look` from the viewer.
  `origin` is chosen so the room spans `u` from 0 to `width`, and `depth` from 0.
  The view shows the faces of the room whose inward normal `n` has `n · look < -0.01`.
- **An item's frame**: see `rooms-catalog/src/solid.rs`. On a wall face: origin on the face at
  `along`, `z`; x to the right as you face the wall from the room; y out into the room.
- **Drawings** (`ir.rs`): shapes far to near; paper fills hide what is behind. Notes are sized
  on paper. Every shape and note says what of the model it is `of`, so a click picks it.
- No `unsafe`. No panics in library code on bad input: return `Option`/`Result` or do nothing.
  Tests may unwrap. Doc comments say what a thing is, briefly.
- **Privacy**: the office's set is a real client project. No project name, address, firm name,
  initials, signage or brand names from it anywhere in the repository. Samples are generic.

## rooms-model API (wave A)

`units.rs`
```rust
/// "4' 6 1/2\"", "54", "54.5", "4'6", "4' - 6 1/2\"", "1/2", "3 5/8", "9 ft", "108 in", "2.5'" → inches.
/// A bare number is inches. None if it can't be read. Also simple sums: "48 + 3 1/2".
pub fn parse_length(text: &str) -> Option<f64>;
/// 34.5 → `34 1/2"`, 108.0 → `108"`: inches with a fraction, to the nearest 1/`fraction`.
pub fn inches(v: f64, fraction: u32) -> String;
/// 54.5 → `4'-6 1/2"`.
pub fn feet_inches(v: f64, fraction: u32) -> String;
/// 24.0 → `1/2" = 1'-0"`; 32 → `3/8" = 1'-0"`; 1 → `FULL SIZE`; otherwise `1 : n`.
pub fn scale_name(scale: f64) -> String;
```

`graph.rs`: edits, each leaving the model well formed: no two nodes within `EPS` (0.01), no
zero-length walls, no wall crossing another except at a shared node (a wall landing on another
splits it there), openings and items carried to the right piece when a wall is split or merged,
rooms reconciled (below). All take `&mut Project`.
```rust
pub const EPS: f64 = 0.01;
/// A room of walls round the rectangle from `a` to `b` (its inside faces there). Walls that
/// would lie along existing ones share them. Returns the room made.
pub fn add_room_rect(p: &mut Project, a: DVec2, b: DVec2) -> Option<RoomId>;
/// Walls along `points` (centrelines), joined to what they meet. Returns them.
pub fn add_walls(p: &mut Project, points: &[DVec2], thickness: f64) -> Vec<WallId>;
/// Move a wall square to itself by `by` inches (positive: to its left). Its neighbours stretch.
/// What is on it goes with it. Refused (false) if a room would close up.
pub fn move_wall(p: &mut Project, wall: WallId, by: f64) -> bool;
pub fn move_node(p: &mut Project, node: NodeId, to: DVec2) -> bool;
pub fn delete_wall(p: &mut Project, wall: WallId);
pub fn add_opening(p: &mut Project, o: Opening) -> Option<OpeningId>;   // kept inside its wall
pub fn add_item(p: &mut Project, i: Item) -> ItemId;
pub fn delete(p: &mut Project, what: &Ref);
/// Give every enclosed area a room and drop rooms whose area is gone: a room keeps its record
/// while its seed is inside an area (the seed is moved inside if a wall moved over it and one
/// area is clearly its own); a new area gets a room named "Room n" with the settings' ceiling
/// and a plain scheme (field "PT-1"). Called by every edit above.
pub fn reconcile_rooms(p: &mut Project);
/// Keep an opening or a wall-hosted item on its wall: `center`/`along` clamped so it stays
/// between the wall's ends, clear of corners.
pub fn clamp_to_wall(p: &Project, wall: WallId, center: f64, width: f64) -> f64;
```

`derive.rs`: geometry found from the model. Pure; cheap enough to call on every frame of a
drag for a house-sized model (cache inside `Derived` if needed).
```rust
pub struct WallGeom {
    pub a: DVec2, pub b: DVec2,          // centreline ends
    pub dir: DVec2, pub length: f64,     // unit direction a→b
    pub left: [DVec2; 2], pub right: [DVec2; 2],  // each face's ends as mitred, in a→b order
    pub outline: Vec<DVec2>,             // its plan footprint, counter-clockwise
}
pub struct Edge {                        // a piece of a room's outline
    pub face: FaceId,
    pub from: DVec2, pub to: DVec2,      // along the face, the room on the left
    pub inward: DVec2,                   // unit normal into the room
}
pub struct RoomGeom { pub outline: Vec<Edge>, pub polygon: Vec<DVec2>, pub area: f64, pub centroid: DVec2 }
pub struct Derived {
    pub walls: BTreeMap<WallId, WallGeom>,
    pub rooms: BTreeMap<RoomId, RoomGeom>,
    pub room_of: BTreeMap<FaceId, RoomId>,
    /// All walls as one area for poché: outer rings each followed by its holes.
    pub poche: Vec<Vec<Vec<DVec2>>>,
}
pub fn derive(p: &Project) -> Derived;
/// The room `at` is in.
pub fn room_at(d: &Derived, at: DVec2) -> Option<RoomId>;

pub struct ViewFace { pub edge: Edge, pub u0: f64, pub u1: f64, pub depth: f64 }
pub struct Elevation {
    pub room: RoomId, pub dir: i32,
    pub look: DVec2, pub right: DVec2, pub origin: DVec2,
    pub width: f64, pub height: f64,     // the room's extent across the view, and its ceiling
    pub depth: f64,                      // how deep the room is along `look`
    pub faces: Vec<ViewFace>,            // the faces seen, far to near
}
impl Elevation {
    pub fn to_view(&self, p: DVec2) -> (f64, f64);       // (u, depth)
    pub fn to_plan(&self, u: f64, depth: f64) -> DVec2;
}
/// The ways a room is looked at: one for each direction its walls face, to the nearest
/// degree, starting with the one looking most nearly north and going round clockwise
/// (north, east, south, west for a square room: views 1 to 4).
pub fn elevations(p: &Project, d: &Derived, room: RoomId) -> Vec<Elevation>;
pub fn elevation(p: &Project, d: &Derived, room: RoomId, dir: i32) -> Option<Elevation>;

/// Where a wall-hosted thing is: the point on the face, and its frame's x (right, facing the
/// wall from the room) and y (out of the wall) in plan.
pub struct Frame { pub origin: DVec2, pub x: DVec2, pub y: DVec2, pub z: f64 }
pub fn item_frame(p: &Project, d: &Derived, item: &Item) -> Option<Frame>;
/// An opening's ends on a face of its wall, in plan, left to right as seen from that side.
pub fn opening_span(p: &Project, d: &Derived, o: &Opening, side: Side) -> Option<[DVec2; 2]>;
/// The scheme a face has in its room (the room's, or the face's own), and the room.
pub fn face_scheme<'a>(p: &'a Project, d: &Derived, face: FaceId) -> Option<(RoomId, &'a WallScheme)>;
/// How high a wall stands: its own height, else the higher ceiling of the rooms beside it,
/// else the settings' ceiling.
pub fn wall_height(p: &Project, d: &Derived, wall: WallId) -> f64;
```

## rooms-catalog API (wave A)

`entries.rs`: `pub fn entries() -> &'static [Entry]`, `pub fn entry(key: &str) -> Option<&'static Entry>`,
`pub fn sizes_of(e: &Entry, item_sizes: &BTreeMap<String, f64>) -> impl Fn(&str) -> f64` (defaults
with the item's own over them, clamped), `pub fn solids_of(item: &rooms_model::Item) -> Vec<Solid>`.
First entries (all sizes editable; ADA-typical defaults; dimensions from
`rooms/docs/reference/room-elevations.md`): `toilet` (floor, wall behind), `lavatory` (wall-hung
basin with faucet), `urinal`, `grab_bar` (length 42/36/18, horizontal; `vertical` size 0/1),
`mirror` (framed, glass look), `vanity_light` (bar with round lamps), `sconce`, `pendant` (hung from
the ceiling: reference Top), `towel_bar`, `paper_holder`, `soap_dispenser`, `hand_dryer`, `hook`,
`changing_station`, `shelf`, `base_cabinet` (doors, toe kick, counter), `wall_cabinet`,
`tall_cabinet`, `counter`, `banquette` (seat and back), `table`, `chair`.
Make them look like what they are from the front, the side and above with a handful of solids
each: outlines (`Extrude`) for a toilet's bowl and tank seen from the side and from above, etc.

`mesh.rs`: `pub struct Mesh { pub positions: Vec<[f32; 3]>, pub normals: Vec<[f32; 3]>, pub indices: Vec<u32> }`,
`pub fn mesh_of(solid: &Solid) -> Mesh` (flat-shaded: vertices not shared across faces; cylinders 24 sides),
`pub fn edges_of(solid: &Solid) -> Vec<[[f32; 3]; 2]>` (the sharp edges to draw over it in 3D).

`project.rs`: outlines of solids seen along an axis of the world, for line drawings.
```rust
/// A solid's outline seen from a side, as closed polygons in (across, up) with how far it is.
pub struct Outline { pub ring: Vec<DVec2>, pub near: f64, pub far: f64, pub look: Look, pub part: &'static str,
                     pub inner: Vec<[DVec2; 2]> /* edges inside the outline worth drawing */ }
/// `to_view` maps a point of the thing's frame to (across, up, depth) of the view. It is a
/// rigid motion taking each frame axis to a view axis or its opposite (views look square on).
pub fn outlines(solids: &[Solid], to_view: &dyn Fn(DVec3) -> DVec3) -> Vec<Outline>;
```
A box is a rectangle; a cylinder a rectangle or a circle (as a 48-gon); an extrusion its
outline seen end on, or a rectangle with an inner edge at each corner of the outline sharper
than 30° seen from the side.

## rooms-draw API

`style.rs` (wave A): `pub struct Style` with the pen widths (points on paper) by `Pen`, text
heights by `TextLook`, tag box padding, dimension tick size, fonts, as measured in
`rooms/docs/reference/`. `Style::office()` is those; nothing else in the crate has a size in it.

`pattern.rs` (wave A): `pub fn tile_joints(area: &[DVec2] /* a rectangle or polygon in view inches */, holes: &[Vec<DVec2>], tile: &Tile, origin: DVec2) -> Vec<[DVec2; 2]>`
(joint lines clipped to the area, the pattern starting with a full tile at `origin`),
`pub fn hatch(area, holes, spacing, angle_deg) -> Vec<[DVec2; 2]>`, and `pub fn clip_segments(...)`.

`sheet.rs` (wave A, output half): `pub fn to_page(d: &Drawing, scale: f64, at_mm: DVec2, style: &Style, out: &mut drift_draft::page::Drawing)`
turns a drawing into `drift-draft` page items (mm) at a place on a page: shapes with their pens
and fills, every kind of `Note` drawn (tag boxes, dimension lines with ticks and text, titles
with their number bubble and rule, elevation keys). `pub fn pdf(pages: &[drift_draft::page::Drawing], title: &str) -> Vec<u8>`
and `pub fn svg(page: &drift_draft::page::Drawing) -> String` call `drift_io::pdf::write` and `drift_io::svg::write`.
`pub fn png(page, px_per_inch) -> Vec<u8>` if a raster is cheap to get (see how `drift-app/src/agent/raster.rs`
does it; else leave it out and say so).

Wave B: `plan.rs` (`pub fn plan(p, d, style) -> Drawing`), `elevation.rs`
(`pub fn elevation(p, d, e: &Elevation, style) -> Drawing`), `annotate.rs` (tags, dimensions,
titles, keys for both), `sheet.rs` (laying views out on a sheet, the title block, the schedule).

## rooms-app (wave A parts)

- `canvas.rs`: draws a `Drawing` with egui's painter in a rect, through a `View2d { center, px_per_inch }`:
  fills (concave, with holes: tessellate with lyon), pens at their paper width for the view's
  scale, dashed hidden lines, text and every `Note`, and the hit test: what `Ref`/note key is
  under a point, nearest first (lines within 4 px, then areas front to back).
- `three/`: the 3D view. `scene.rs` holds meshes (triangles + colour) and edge lines; `renderer.rs`
  draws them with wgpu into an offscreen colour + depth texture (4× MSAA, lit, soft ambient, edges
  over) shown in egui as an image; `camera.rs` a camera that is either free (orbit about a
  target, z up) or moving between poses, where a pose can be square-on and flat (a plan or an
  elevation, matching a `View2d` exactly) or perspective. Moving between a flat pose and a
  perspective one changes the field of view and the distance together so the target stays the
  same size on screen.
