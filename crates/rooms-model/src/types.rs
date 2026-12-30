//! The model: one building interior as data. Everything on screen and on paper is drawn from
//! this and nothing else. Lengths are inches; plan x is to the right, y up the page (north);
//! z is height above the finished floor.

use std::collections::BTreeMap;

use glam::DVec2;
use serde::{Deserialize, Serialize};

macro_rules! id {
    ($name:ident, $letter:literal) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(pub u32);
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, concat!($letter, "{}"), self.0)
            }
        }
    };
}
id!(NodeId, "n");
id!(WallId, "w");
id!(RoomId, "r");
id!(OpeningId, "o");
id!(ItemId, "i");
id!(SheetId, "s");

/// A point of the plan, saved as `[x, y]`.
pub mod v2 {
    use glam::DVec2;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(v: &DVec2, s: S) -> Result<S::Ok, S::Error> {
        [v.x, v.y].serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DVec2, D::Error> {
        let [x, y] = <[f64; 2]>::deserialize(d)?;
        Ok(DVec2::new(x, y))
    }
}

/// Which face of a wall, looking along it from its node `a` to its node `b`: `Left` is the
/// face on the side of `dir` turned 90° counter-clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// A face of a wall: what a room sees of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FaceId {
    pub wall: WallId,
    pub side: Side,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(with = "v2")]
    pub at: DVec2,
}

/// A straight wall between two nodes, centred on the line between them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wall {
    pub a: NodeId,
    pub b: NodeId,
    pub thickness: f64,
    /// Its own height (a low wall, a pony wall). None: as high as the rooms beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// A finish on a band of a wall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    /// The top of the band above the floor (a crown's: its own height, hung from the ceiling).
    pub height: f64,
    /// A code of [`Project::finishes`].
    pub finish: String,
}

/// How a wall face is finished, from the floor up: a base, a wainscot to a height with an
/// optional cap trim, the field above, and a crown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WallScheme {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Band>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wainscot: Option<Band>,
    /// The trim that caps the wainscot (a finish code), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<String>,
    /// The finish of the rest of the wall.
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crown: Option<Band>,
}

/// A room: the space the walls round its `seed` enclose. Which walls those are is found from
/// the walls ([`crate::derive`]), never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub name: String,
    #[serde(default)]
    pub number: String,
    #[serde(with = "v2")]
    pub seed: DVec2,
    pub ceiling: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_finish: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling_finish: Option<String>,
    /// How its walls are finished, but for those in `faces`.
    pub walls: WallScheme,
    /// Faces finished otherwise.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub faces: BTreeMap<String, WallScheme>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningKind {
    Door,
    Window,
    /// A cased opening: no leaf.
    Cased,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Head {
    Flat,
    /// A half-round head: `height` is to its crown.
    Arch,
}

/// A door, window or cased opening through a wall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub wall: WallId,
    /// Its middle, along the wall's centreline from node `a`.
    pub center: f64,
    pub width: f64,
    /// From its sill to its head (to the crown of an arch).
    pub height: f64,
    /// Its sill above the floor: 0 for a door.
    pub sill: f64,
    pub kind: OpeningKind,
    pub head: Head,
    /// A door's hinge is at the end nearer node `a`.
    #[serde(default)]
    pub hinge_at_a: bool,
    /// The side a door swings to.
    pub swing: Side,
    /// The casing's face width (0: none).
    #[serde(default)]
    pub casing: f64,
    /// The finish code of the door and its casing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// What it is called on drawings (`101`), if anything.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
}

/// Where an item is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Host {
    /// On a wall face: `along` the wall's centreline from node `a` to the item's middle, and
    /// `z` the height of the item's reference line (its catalog entry says which line that is).
    Wall { face: FaceId, along: f64, z: f64 },
    /// Standing free: at a place, turned `angle` degrees counter-clockwise, its base at `z`.
    Floor {
        #[serde(with = "v2")]
        at: DVec2,
        angle: f64,
        z: f64,
    },
}

/// Something from the catalog, placed: a fixture, an accessory, a light, a cabinet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// The catalog entry's key (`grab_bar`, `toilet`, `mirror`).
    pub kind: String,
    pub host: Host,
    /// The entry's sizes, by name, where they aren't its defaults (inches).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sizes: BTreeMap<String, f64>,
    /// Its code on drawings and in schedules (`HW-4`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Its finish code, if it has one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinishKind {
    Tile,
    Paint,
    Wallcovering,
    Wood,
    Stone,
    Metal,
    Glass,
    Carpet,
    Trim,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TilePattern {
    /// Joints in line both ways.
    Stack,
    /// Each course half a tile along from the last.
    Brick,
    /// A third along.
    Third,
    Herringbone,
}

/// How a tile is laid: its module as it sits on the wall (`w` along, `h` up), the joint, and
/// the pattern.
///
/// `w` and `h` are the module, joint included: the distance from one joint's centre line to
/// the next, which is what a tile is sold and set out by (a 3 x 6 tile courses at 3", eleven
/// courses to 33"). The tile's own face is `w - joint` by `h - joint`. Joint lines are drawn
/// `w` and `h` apart (`rooms_draw::pattern::tile_joints`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tile {
    /// The module along the wall, joint included.
    pub w: f64,
    /// The module up the wall, joint included.
    pub h: f64,
    /// The joint's width (within the module; not added to it).
    pub joint: f64,
    pub pattern: TilePattern,
}

/// A row of the finish schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finish {
    pub kind: FinishKind,
    pub description: String,
    #[serde(default)]
    pub location: String,
    /// Its colour in 3D, `#rrggbb`.
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<Tile>,
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub color_name: String,
    #[serde(default)]
    pub sheen: String,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub sku: String,
}

/// A view of the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ViewRef {
    Plan,
    /// A room seen looking `dir` degrees (counter-clockwise from +x; 90 looks north).
    Elevation { room: RoomId, dir: i32 },
    FinishSchedule,
}

/// A view on a sheet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub view: ViewRef,
    /// Model inches to one inch of paper: 24 is 1/2" = 1'-0".
    pub scale: f64,
    /// Where the view's lower-left corner is on the paper (inches from the sheet's lower left).
    #[serde(with = "v2")]
    pub at: DVec2,
    pub number: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub number: String,
    pub title: String,
    /// Paper size in inches.
    #[serde(with = "v2")]
    pub size: DVec2,
    pub views: Vec<Placed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub project: String,
    #[serde(default)]
    pub office: String,
    #[serde(default)]
    pub drawn_by: String,
    pub wall_thickness: f64,
    pub ceiling: f64,
    /// Lengths on drawings are rounded to one of this many to the inch (16).
    pub fraction: u32,
    /// The scale views are drawn at, and annotations sized for, until a sheet says otherwise.
    pub scale: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            project: "Untitled".into(),
            office: String::new(),
            drawn_by: String::new(),
            wall_thickness: 4.875,
            ceiling: 108.0,
            fraction: 16,
            scale: 24.0,
        }
    }
}

/// What the user set aside of what is drawn by itself in a view: tags and dimensions hidden,
/// or moved (paper inches from where they would be).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewNotes {
    #[serde(default)]
    pub hidden: Vec<String>,
    #[serde(default)]
    pub moved: BTreeMap<String, [f64; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub settings: Settings,
    pub nodes: BTreeMap<NodeId, Node>,
    pub walls: BTreeMap<WallId, Wall>,
    pub rooms: BTreeMap<RoomId, Room>,
    pub openings: BTreeMap<OpeningId, Opening>,
    pub items: BTreeMap<ItemId, Item>,
    /// The finish schedule, by code (`T-11`).
    pub finishes: BTreeMap<String, Finish>,
    pub sheets: BTreeMap<SheetId, Sheet>,
    /// By view, as [`crate::view_key`] names it.
    #[serde(default)]
    pub notes: BTreeMap<String, ViewNotes>,
    /// The next id to give out (one counter for all kinds).
    pub next: u32,
}

impl Project {
    pub fn next_id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
}

/// Anything of the model that can be pointed at.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ref {
    Node(NodeId),
    Wall(WallId),
    Face(FaceId),
    Room(RoomId),
    Opening(OpeningId),
    Item(ItemId),
    /// A band of a face's finish: "base", "wainscot", "field", "crown".
    Band(FaceId, &'static str),
}

/// The key [`Project::notes`] and [`Room::faces`] go by.
pub fn face_key(f: FaceId) -> String {
    format!("{}{}", f.wall, if f.side == Side::Left { "L" } else { "R" })
}

pub fn view_key(v: &ViewRef) -> String {
    match v {
        ViewRef::Plan => "plan".into(),
        ViewRef::Elevation { room, dir } => format!("{room}@{dir}"),
        ViewRef::FinishSchedule => "finishes".into(),
    }
}
