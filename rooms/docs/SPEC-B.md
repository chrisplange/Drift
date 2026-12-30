# Drift Rooms: wave B and C (drawings from the model, and the app)

Read `SPEC.md` first. Wave A built: `rooms_model::{units, graph, derive}`,
`rooms_catalog::{entries, mesh, project}`, `rooms_draw::{style, pattern, sheet (output)}`,
`rooms_app::{canvas, three}`. Read the code you build on: its doc comments are the truth where
this file and the code differ.

## Wave B: rooms-model

`sample.rs`: `pub fn restroom() -> Project`: an accessible single-user toilet room about 7'-6" x
8'-0" inside, 9'-0" ceiling, off a short corridor (a second room, so a door is shared and a plan has
something to show): arched 36" door with 2" casing; base tile course 12", 3x6 brick-bond tile
wainscot to 45" with a trim cap, wallcovering above; toilet with 42" and 36" grab bars and an 18"
vertical one, paper holder; wall-hung lavatory, faucet, soap dispenser, mirror with a vanity light
over it at a junction-box height; hook; hand dryer. Finish schedule with generic rows
(`T-8` 12x24 black porcelain floor and base, `T-11` 3x6 white glossy ceramic, `TR-2` metal tile
edge trim, `WC-4` wallcovering, `PT-9` paint walls, `PT-10` semi-gloss paint doors and casings,
`PT-1-F` flat ceiling paint, `GL-3` mirror). Heights and offsets from
`rooms/docs/reference/room-elevations.md`. Also `pub fn empty() -> Project` (finishes only) and
`pub fn studio() -> Project` (one 12' x 14' room, a door, a window, a run of base and wall
cabinets with a counter, a table and chairs: something to orbit on first run).
Tests: each sample passes `graph`'s well-formedness, every finish code used exists, every item is on
a wall of its room, nothing overlaps an opening.

`edit.rs`: the edits the app makes, each a small total function on `&mut Project` that leaves the
model valid (clamped, never panicking), returning whether anything changed:
```rust
pub fn set_band_height(p, room: RoomId, band: &str, height: f64) -> bool;   // "base" | "wainscot" | "crown"; kept in order, 0 removes
pub fn set_band_finish(p, room: RoomId, face: Option<FaceId>, band: &str, code: &str) -> bool; // "field" too; a face of its own if Some
pub fn set_ceiling(p, room, height) -> bool;
pub fn set_room_span(p, d: &Derived, room, fixed: WallId, moves: WallId, span: f64) -> bool; // face to face
pub fn move_opening(p, d, o: OpeningId, center: f64) -> bool;                // clamped to its wall, clear of other openings
pub fn resize_opening(p, d, o, width: Option<f64>, height: Option<f64>, sill: Option<f64>) -> bool;
pub fn move_item(p, d, i: ItemId, along: f64, z: f64) -> bool;               // clamped to its wall and between floor and ceiling
pub fn rehost_item(p, d, i, face: FaceId, along: f64) -> bool;               // to another wall face
pub fn move_floor_item(p, i, at: DVec2, angle: f64) -> bool;
pub fn set_item_size(p, i, name: &str, value: f64) -> bool;
pub fn place_item(p, d, kind: &str, face: FaceId, along: f64, z: Option<f64>) -> Option<ItemId>; // z None: the entry's usual height; code given as the next free of its prefix
pub fn place_opening(p, d, kind: OpeningKind, head: Head, wall: WallId, center: f64) -> Option<OpeningId>;
pub fn duplicate(p, what: &Ref, by: f64) -> Option<Ref>;
/// The usual sizes of a new door, window and cased opening.
pub fn opening_defaults(kind: OpeningKind, head: Head) -> Opening;
```
(`rooms-model` may depend on `rooms-catalog`? No: `place_item` takes the usual height and code
prefix as arguments instead, and the app looks them up.)

## Wave B: rooms-draw

`elevation.rs`: `pub fn elevation(p: &Project, d: &Derived, e: &Elevation, style: &Style) -> Drawing`
(shapes only). As the office draws them (`reference/room-elevations.md`): no poché; a frame
rectangle `width x height` in the `Cut` pen is the heaviest line. Far to near:
1. Each `ViewFace`: its bands from the floor up (base, wainscot, field, crown) as paper-filled
   areas with a `Fine` line between bands, each `of: Ref::Band(face, name)`; the band's finish
   look over it (`style::finish_fill`, `pattern`): tile joints at true size, starting with a full
   tile at the face's left end on the band's bottom; wallcovering stipple; boards. Openings in the
   face are holes in the bands.
2. Openings in those faces: the hole shows paper; a door is its leaf (a rectangle to the spring
   line, a half-round head above for `Head::Arch`), a casing of its width round it, a lever at 39";
   a window is frame, glass (diagonal strokes) and sill; a cased opening is the casing alone.
   `of: Ref::Opening`.
3. Every item in the room, by depth, far to near: its solids' outlines seen along `look`
   (`rooms_catalog::project::outlines`, composing `derive::item_frame` with the elevation's frame),
   paper-filled so they mask what is behind, `Object` pen for outlines and `Fine` for inner edges,
   glass strokes for `Look::Glass`. Items on the walls to the left and right show in side
   profile; items on the wall behind the viewer are left out. `of: Ref::Item`.
4. Where a nearer face of the room hides part of a farther one (an L-shaped room), the nearer one
   is simply drawn later.
5. The frame.
`min`/`max` are the frame. Nothing here writes text.

`plan.rs`: `pub fn plan(p, d, style) -> Drawing`: wall poché (the reference's grey, `Cut` outline)
from `Derived::poche` with openings cut out; door leaves and swing arcs (`Fine`), window lines;
each item seen from above (`outlines` looking down), `Object` pen; room polygons as unfilled
areas `of: Ref::Room` under everything (so a click on the floor finds the room); wall faces as
`of: Ref::Wall` areas. A floor finish's pattern (tile joints) is drawn faintly if
`PlanOptions::finishes` is set.

`annotate.rs`: the notes, with stable keys, honouring `Project::notes` (hidden, moved):
```rust
pub fn annotate_elevation(p, d, e: &Elevation, drawing: &mut Drawing, style: &Style, scale: f64);
pub fn annotate_plan(p, d, drawing: &mut Drawing, style: &Style, scale: f64);
```
Elevations, as the office does it (`reference/room-elevations.md`): one bare-code tag in each
visible region of each band (repeated where a door splits a band), placed in clear space, never
over an item or a joint line's text; an item with a code gets a tag with a straight arrow leader;
a mounting-height dimension from the floor to each wall-hung item's reference line, beside it
(`Drives::ItemHeight`), with the entry's `dim_note` as second line; the wainscot's and the base's
height once per view at the left (`Drives::BandHeight`); one overall width string under the frame
(`Drives::RoomSpan`) and the ceiling height at the right (`Drives::Ceiling`); a door's width.
Notes must not collide: lay them out greedily, keeping every text box clear of every other and of
item outlines, moving along the dimension's own line first. Keys: `tag:<ref>:<n>`, `dim:<what>:<ref>`.
Plans: room name and number at the seed; inside dimensions of each room (`Drives::RoomSpan`); an
elevation `Note::Key` in each room that has a sheet.

`sheet.rs` (layout half): `pub fn auto_sheet(p: &mut Project, d, room: RoomId) -> SheetId` makes or
refreshes "the room's sheet": its elevations left to right on one floor line in view order, at the
settings' scale if they fit the paper (else the next smaller standard scale), numbered, titled
`<Room name> - View <n>`, and, if there is room, the plan of the room with its key at upper
right and the finish schedule of the codes used. `pub fn sheet_pages(p, d, sheet: SheetId, style) -> Vec<page::Drawing>`:
the sheet as a page: border, a title strip on the right as the reference measures it (office
name, project, sheet title, scale, big sheet number, drawn by: from `Settings`; no client's
names), each placed view drawn through `to_page` with its title, and
`pub fn schedule(p, codes) -> Drawing` as a ruled table with the reference's columns.
An example, `cargo run -p rooms-draw --example sheet -- out.pdf`, writes the sample restroom's sheet.

`drive.rs`: `pub fn drive(p: &mut Project, d: &Derived, what: &Drives, value: f64) -> bool` by `rooms_model::edit`.

## Wave C: rooms-app

- `doc.rs`: the open project: `project`, `derived` (recomputed after every change), undo and redo
  as whole-project snapshots, `edit(label, f)`, and a gesture: `begin()`, `during(f)` any number
  of times (each from the state at `begin`), `end(label)` making one undo step, `cancel()`.
  Save and open as JSON; autosave to the app's data folder.
- `build3d.rs`: `Project + Derived -> three::Scene`: walls as solids with their openings cut
  (arched heads too), split by band so each band shows its finish's colour, a floor per room in its
  finish's colour, door leaves, every item's solids (`mesh_of`, `edges_of`) placed by `item_frame`.
  Each part `of` what a click on it means (`Ref::Face` for a wall face, `Ref::Item`...).
- `app.rs`: the modes (`Plan`, `Three`, `Elevation { room, dir }`, `Sheet`) and the one camera;
  what INTERACTION.md's "Navigation and camera" says. In a flat mode once the camera has
  arrived, the 2D drawing (canvas) is shown over the 3D picture, cross-faded in 150 ms; the 3D
  picture carries every move between modes.
- `tools.rs`: what the pointer does, by what is under it (INTERACTION.md), in plan and in
  elevation alike, through `rooms_model::edit` and `Doc`'s gestures; snapping; the dimension pill
  and typing.
- `ui.rs`: the chrome: tabs, finish strip, object tray, key plan, hint line, `Saved` and `PDF`.
