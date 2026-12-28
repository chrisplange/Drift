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

use std::path::{Path, PathBuf};

use super::{Model, Turn};

/// How its first line starts, before the version.
const TAG: &str = "# Drift model ";
/// The version read.
const VERSION: u32 = 1;
/// What follows the drawing's name: `Plan.drift` → `Plan.drift-model.obj`.
const EXTENSION: &str = "drift-model.obj";
/// The header ends before this line.
const MOST_LINES: usize = 20;

/// Where the model file of the drawing at `drawing` is.
pub fn path_beside(drawing: &Path) -> PathBuf {
    drawing.with_extension(EXTENSION)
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
