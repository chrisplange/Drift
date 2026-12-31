//! The model file the Drift add-on for Blender writes beside a drawing, `<name>.drift-model.obj`:
//! the plan's objects and what was built round them. An OBJ file whose first lines say what no
//! other says, so nothing about it has to be guessed or asked:
//!
//! ```text
//! # Drift model 1
//! # source: Plan.drift
//! # unit: m
//! # up: Z
//! ```
//!
//! Its coordinates are the drawing's own: x and y as in the plan, z up from its floor.

//!
//! After those lines the add-on may say more, in lines that are comments to anything else
//! ([`Extras`]): the orthographic cameras sent as views, and the names of the objects that are
//! the drawing's own, which the plan has lines for already.
//!
//! ```text
//! # camera: {"at": [4, -9, 1.5], "far": 100, "height": 5.625, "name": "South", "near": 0.1,
//!            "right": [1, 0, 0], "toward": [0, -1, 0], "up": [0, 0, 1], "width": 10}
//! # own: ["D01", "Walls"]
//! ```
//!
//! (Each on one line.) A camera's `at` is the middle of its frame; `right` and `up` are the
//! frame's own and `toward` points from what is seen to the looker, each 1 long; `width`,
//! `height`, `near` and `far` are its frame and how far it sees, in the file's unit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use drift_core::{BlockLink, DVec3};

use super::{Model, Turn};

/// How its first line starts, before the version.
const TAG: &str = "# Drift model ";
/// The version read.
const VERSION: u32 = 1;
/// What follows the drawing's name: `Plan.drift` → `Plan.drift-model.obj`.
const EXTENSION: &str = "drift-model.obj";
/// How the first line of the file of moved cameras starts, before the version.
const LIVE_TAG: &str = "# Drift cameras ";
/// What follows the drawing's name: `Plan.drift` → `Plan.drift-cameras`.
const LIVE_EXTENSION: &str = "drift-cameras";
/// The header ends before this line.
const MOST_LINES: usize = 20;

/// Where the model file of the drawing at `drawing` is.
pub fn path_beside(drawing: &Path) -> PathBuf {
    drawing.with_extension(EXTENSION)
}

/// Where the add-on says how the cameras stand while they are moved, between one sending of the
/// model and the next: the model file's `# camera:` lines, and nothing else. It goes for the
/// model file as long as it was written after that.
pub fn cameras_beside(drawing: &Path) -> PathBuf {
    drawing.with_extension(LIVE_EXTENSION)
}

/// What such a file says of itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    /// Millimeters to one unit of the file.
    pub unit_mm: f64,
    /// Which way round it is.
    pub turn: Turn,
}

impl Beside {
    /// What the file says, `None` if it isn't one of these. An error if it is, but says
    /// something this version of Drift doesn't know.
    pub fn said(bytes: &[u8]) -> Option<Result<Beside, String>> {
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        if !bytes.starts_with(TAG.as_bytes()) {
            return None;
        }
        let mut lines = bytes
            .split(|b| *b == b'\n')
            .map(|l| String::from_utf8_lossy(l).trim().to_owned())
            .take(MOST_LINES)
            .take_while(|l| l.starts_with('#'));
        let first = lines.next().unwrap_or_default();
        let version = first.strip_prefix(TAG).and_then(|v| v.trim().parse().ok());
        let (mut unit, mut up) = (None, None);
        for line in lines {
            let said = line.trim_start_matches('#').split_once(':');
            match said.map(|(what, v)| (what.trim().to_owned(), v.trim().to_owned())) {
                Some((what, v)) if what == "unit" => unit = Some(v),
                Some((what, v)) if what == "up" => up = Some(v),
                _ => {}
            }
        }
        Some(match (version, unit.as_deref(), up.as_deref()) {
            (Some(VERSION), Some("m"), Some("Z")) => Ok(Beside {
                unit_mm: 1000.0,
                turn: Turn::NONE,
            }),
            (Some(v), ..) if v > VERSION => {
                Err("a newer version of the Blender add-on wrote it: update Drift".into())
            }
            _ => Err("its first lines don't say its unit and which way is up".into()),
        })
    }
}

/// How a camera's line and the line of the drawing's own objects start.
const CAMERA: &str = "# camera:";
const OWN: &str = "# own:";
const SOURCE: &str = "# source:";
/// No more cameras than this are taken from a file, nor lines looked at for them.
const MOST_CAMERAS: usize = 64;
const MOST_COMMENTS: usize = 4096;
/// A camera's axes are 1 long and square to each other within this.
const SQUARE: f64 = 1e-4;

/// An orthographic camera a model file has, as a view of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct FileCamera {
    pub name: String,
    /// The middle of its frame, in the file's unit and axes.
    pub at: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    /// From what is seen to whoever looks.
    pub toward: DVec3,
    /// Its frame, and how far in front of it it starts and stops seeing, in the file's unit.
    pub width: f64,
    pub height: f64,
    pub near: f64,
    pub far: f64,
}

impl FileCamera {
    /// The turn that has the camera's view as the model's front: across is its right, up is
    /// its up, and the front is towards it.
    pub fn turn(&self) -> Turn {
        Turn::from_axes([self.right, -self.toward, self.up])
    }

    /// A sum of where it stands and what it frames. It is kept in drawings.
    fn sum(&self) -> u64 {
        let ways = [self.at, self.right, self.up, self.toward];
        let sizes = [self.width, self.height, self.near, self.far];
        let all = ways.iter().flat_map(|v| v.to_array()).chain(sizes);
        // (Never -0, which would be another sum than 0.)
        let bytes: Vec<u8> = all.flat_map(|n| (n + 0.0).to_le_bytes()).collect();
        BlockLink::sum_of(&bytes)
    }

    fn read(line: &str) -> Option<FileCamera> {
        let said: serde_json::Value = serde_json::from_str(line).ok()?;
        let number = |key: &str| said.get(key)?.as_f64().filter(|n| n.is_finite());
        let three = |key: &str| {
            let v = said.get(key)?.as_array().filter(|v| v.len() == 3)?;
            let n = |i: usize| v[i].as_f64().filter(|n| n.is_finite());
            Some(DVec3::new(n(0)?, n(1)?, n(2)?))
        };
        let name: String = (said.get("name")?.as_str()?.chars())
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let camera = FileCamera {
            name: name.trim().to_owned(),
            at: three("at")?,
            right: three("right")?,
            up: three("up")?,
            toward: three("toward")?,
            width: number("width")?,
            height: number("height")?,
            near: number("near")?,
            far: number("far")?,
        };
        let (r, u, t) = (camera.right, camera.up, camera.toward);
        let unit = [r, u, t].iter().all(|v| (v.length() - 1.0).abs() <= SQUARE);
        // (Right-handed: a mirrored one would draw the model inside out.)
        let square = r.cross(u).distance(t) <= SQUARE * 2.0;
        let sized = camera.width > 0.0 && camera.height > 0.0 && camera.far > camera.near;
        (unit && square && sized && !camera.name.is_empty()).then_some(camera)
    }
}

/// What the add-on says of a model besides what it is: see the top of this file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// The cameras sent as views, each of another name.
    pub cameras: Vec<FileCamera>,
    /// The names of the objects that are the drawing's own.
    pub own: Vec<String>,
    /// It is a plan's model, in the drawing's own coordinates (its `source` is a drawing, and it
    /// says which objects are the drawing's own, if only that none is), and not a scene that
    /// has nothing of Drift's.
    pub plan: bool,
    /// The cameras that stand otherwise than the model's file has them, by name, each with a sum
    /// of how it does ([`Extras::with_moved`]).
    pub moved: BTreeMap<String, u64>,
    /// Those of them that the model's file doesn't have at all: sent as views since.
    pub added: BTreeSet<String>,
}

impl Extras {
    /// What the file says. Nothing if it isn't the add-on's; a line that can't be read says
    /// nothing either, as one from a newer add-on may.
    pub fn said(bytes: &[u8]) -> Extras {
        let mut extras = Extras::default();
        if !matches!(Beside::said(bytes), Some(Ok(_))) {
            return extras;
        }
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let lines = bytes
            .split(|b| *b == b'\n')
            .take(MOST_COMMENTS)
            .take_while(|l| l.starts_with(b"#"));
        // (A plan's model from before the add-on said which objects are the drawing's own has
        // nothing to tell them by: all of it is taken for the drawing's.)
        let (mut of_drawing, mut says_own) = (false, false);
        for line in lines {
            let line = String::from_utf8_lossy(line);
            let line = line.trim();
            if let Some(said) = line.strip_prefix(SOURCE) {
                of_drawing = said.trim().to_ascii_lowercase().ends_with(".drift");
            } else if let Some(said) = line.strip_prefix(CAMERA) {
                extras.take_camera(said);
            } else if let Some(said) = line.strip_prefix(OWN) {
                extras.own = serde_json::from_str(said).unwrap_or_default();
                says_own = true;
            }
        }
        extras.plan = of_drawing && says_own;
        extras
    }

    fn take_camera(&mut self, said: &str) {
        let camera = FileCamera::read(said);
        let new = camera.filter(|c| self.cameras.iter().all(|o| o.name != c.name));
        if self.cameras.len() < MOST_CAMERAS {
            self.cameras.extend(new);
        }
    }

    /// The same with the cameras as the file of moved ones ([`cameras_beside`]) has them. One it
    /// doesn't have isn't sent as a view any more. `None` if it isn't such a file.
    pub fn with_moved(&self, bytes: &[u8]) -> Option<Extras> {
        let text = String::from_utf8_lossy(bytes);
        let mut lines = text.lines();
        let version = lines.next()?.trim().strip_prefix(LIVE_TAG)?;
        if version.trim().parse() != Ok(VERSION) {
            return None;
        }
        let mut now = Extras {
            own: self.own.clone(),
            plan: self.plan,
            ..Default::default()
        };
        for line in lines.take(MOST_COMMENTS) {
            if let Some(said) = line.trim().strip_prefix(CAMERA) {
                now.take_camera(said);
            }
        }
        let moved = now.cameras.iter().filter(|c| !self.cameras.contains(c));
        now.moved = moved.map(|c| (c.name.clone(), c.sum())).collect();
        let new = |c: &&FileCamera| self.cameras.iter().all(|o| o.name != c.name);
        now.added = (now.cameras.iter().filter(new))
            .map(|c| c.name.clone())
            .collect();
        Some(now)
    }

    pub fn is_empty(&self) -> bool {
        self.cameras.is_empty() && self.own.is_empty() && !self.plan
    }
}

impl Model {
    /// Read the model file beside a drawing: one that doesn't say it is that is refused.
    pub fn read_beside(name: &str, bytes: &[u8]) -> Result<Model, String> {
        Beside::said(bytes).ok_or("the Drift add-on for Blender didn't write it")??;
        Model::read(name, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_known_by_its_first_lines() {
        let path = path_beside(Path::new("/jobs/House 2.drift"));
        assert_eq!(path, Path::new("/jobs/House 2.drift-model.obj"));
        let good = "# Drift model 1\r\n# source: Plan.drift\r\n# unit: m\r\n# up: Z\r\no Wall\r\n";
        let said = Beside {
            unit_mm: 1000.0,
            turn: Turn::NONE,
        };
        assert_eq!(Beside::said(good.as_bytes()), Some(Ok(said)));
        assert_eq!(Beside::said(b"# Blender 5.0\n# unit: m\n# up: Z\n"), None);
        assert_eq!(Beside::said(b""), None);
        for (from, to, why) in [
            ("model 1", "model 2", "newer"),
            ("model 1", "model one", "first lines"),
            ("unit: m", "unit: ft", "first lines"),
            ("up: Z", "up: Y", "first lines"),
            ("# unit: m\r\n", "", "first lines"),
            // (What comes after the header says nothing.)
            ("# up: Z\r\no Wall", "o Wall\r\n# up: Z", "first lines"),
        ] {
            let bad = good.replace(from, to);
            let said = Beside::said(bad.as_bytes()).unwrap();
            assert!(said.is_err_and(|e| e.contains(why)), "{to}");
            assert!(Model::read_beside("a.obj", bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn a_file_cut_short_or_empty_is_refused() {
        let head = "# Drift model 1\n# source: Plan.drift\n# unit: m\n# up: Z\n";
        let read = |rest: &str| Model::read_beside("a.obj", format!("{head}{rest}").as_bytes());
        assert!(read("o Wall\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").is_ok());
        assert!(read("").is_err());
        assert!(read("o Wall\nv 0 0 0\nv 1 0 0\nv 0 1").is_err());
        assert!(read("o Wall\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 33\n").is_err());
        assert!(read("o Wall\nv 0 0 0\nv nan 0 0\nv 0 1 0\nf 1 2 3\n").is_err());
    }

    /// The add-on names a material where it changes: a name goes on to the next object, and one
    /// that is empty is none.
    #[test]
    fn a_material_goes_on_until_another_is_said() {
        let text = "# Drift model 1\n# unit: m\n# up: Z\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\n\
                    o Wall\nusemtl Brick\nf 1 2 3\no Post\nf 1 3 4\no Door\nusemtl\nf 1 2 4\n";
        let model = Model::read_beside("a.obj", text.as_bytes()).unwrap();
        assert_eq!(model.parts, ["Wall", "Post", "Door"]);
        assert_eq!(model.materials, ["Brick"]);
        let door = model.without(&["Wall".to_owned(), "Post".to_owned()].into());
        assert_eq!(door.materials_shown().count(), 0);
        let post = model.without(&["Wall".to_owned(), "Door".to_owned()].into());
        assert_eq!(post.materials_shown().count(), 1);
    }
}
