//! A model's mesh with what its file says of it: which part each triangle is of, and what it is
//! made of. A part is an OBJ file's object; an STL file is one part without a name.
//!
//! Parts go by name, which is all that lasts from one export of a file to the next. (A STEP
//! file's are to be named by their way down its assembly, `Pump/Bolt.2`.) Two of one name are
//! one part.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::mesh::{Mesh, WELD, read_obj, read_stl};

/// More parts or materials than this aren't told apart: those past it are one more, together.
const MOST_NAMES: usize = 5_000;
/// Names are cut to this many letters.
const LONGEST_NAME: usize = 200;
/// What those past [`MOST_NAMES`] are called.
const THE_REST: &str = "All the others";

/// What a triangle is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Of {
    /// Which of [`Model::parts`].
    pub part: u32,
    /// Which of [`Model::materials`], if the file says.
    pub material: Option<u32>,
}

/// A 3D model as its file has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub mesh: Mesh,
    /// The names of the parts that have faces, in the file's order. One without a name is "".
    pub parts: Vec<String>,
    /// And of the materials those faces are of.
    pub materials: Vec<String>,
    /// What each triangle of the mesh is of.
    of: Vec<Of>,
}

impl From<Mesh> for Model {
    /// A mesh that is one part, without a name.
    fn from(mesh: Mesh) -> Self {
        let none = Of {
            part: 0,
            material: None,
        };
        Model {
            of: vec![none; mesh.triangles.len()],
            parts: vec![String::new()],
            materials: Vec::new(),
            mesh,
        }
    }
}

impl Model {
    /// A model with its file's names. Those no triangle is of are left out.
    pub(super) fn new(mesh: Mesh, parts: Vec<String>, materials: Vec<String>, of: Vec<Of>) -> Self {
        let (parts, part) = only_used(parts, of.iter().map(|of| of.part));
        let (materials, material) = only_used(materials, of.iter().filter_map(|of| of.material));
        let of = of.iter().map(|of| Of {
            part: part[of.part as usize],
            material: of.material.map(|m| material[m as usize]),
        });
        Model {
            of: of.collect(),
            mesh,
            parts,
            materials,
        }
    }

    /// Read a model file by its name's extension.
    pub fn read(name: &str, bytes: &[u8]) -> Result<Model, String> {
        let model = if name.to_ascii_lowercase().ends_with(".obj") {
            read_obj(&String::from_utf8_lossy(bytes))?
        } else {
            read_stl(bytes)?.into()
        };
        if model.mesh.vertices.iter().any(|v| !v.is_finite()) {
            return Err("it has a vertex that isn't a number".into());
        }
        let (mesh, was) = model.mesh.welded_from(model.mesh.diagonal() * WELD);
        if mesh.triangles.is_empty() {
            return Err("it has no faces".into());
        }
        let of = was.iter().map(|t| model.of[*t as usize]).collect();
        // (Some parts may have had nothing but faces without area.)
        Ok(Model::new(mesh, model.parts, model.materials, of))
    }

    /// The model without the parts named. Its mesh keeps all its vertices.
    pub fn without(&self, left_out: &BTreeSet<String>) -> Cow<'_, Model> {
        let out: Vec<bool> = self.parts.iter().map(|p| left_out.contains(p)).collect();
        if !out.contains(&true) {
            return Cow::Borrowed(self);
        }
        let shown = |of: &Of| !out[of.part as usize];
        let triangles = self.mesh.triangles.iter().zip(&self.of);
        Cow::Owned(Model {
            mesh: Mesh {
                vertices: self.mesh.vertices.clone(),
                triangles: triangles
                    .filter(|(_, of)| shown(of))
                    .map(|t| *t.0)
                    .collect(),
            },
            parts: self.parts.clone(),
            materials: self.materials.clone(),
            of: self.of.iter().copied().filter(shown).collect(),
        })
    }

    /// The materials its faces are of, in the file's order: of what [`Self::without`] left, those
    /// a hatch is of use for.
    pub fn materials_shown(&self) -> impl Iterator<Item = &str> {
        let used: BTreeSet<u32> = self.of.iter().filter_map(|of| of.material).collect();
        used.into_iter()
            .map(|m| self.materials[m as usize].as_str())
    }

    /// Which part each triangle is of, or nothing for a model of one part, where that says
    /// nothing.
    pub(super) fn part_of(&self) -> Vec<u32> {
        match self.parts.len() {
            0 | 1 => Vec::new(),
            _ => self.of.iter().map(|of| of.part).collect(),
        }
    }

    /// The parts that are level sheets without a thickness, as a plan's floors are.
    pub(super) fn flat_parts(&self) -> BTreeSet<u32> {
        let mut heights: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
        for (t, of) in self.mesh.triangles.iter().zip(&self.of) {
            let (lo, hi) = heights.entry(of.part).or_insert((f64::MAX, f64::MIN));
            for z in t.map(|v| self.mesh.vertices[v as usize].z) {
                (*lo, *hi) = (lo.min(z), hi.max(z));
            }
        }
        let thin = self.mesh.diagonal() * WELD;
        let flat = heights.into_iter().filter(|(_, (lo, hi))| hi - lo <= thin);
        flat.map(|(part, _)| part).collect()
    }

    /// Its solids, to cut each by itself.
    pub(super) fn solids(&self) -> Solids {
        Solids {
            of: solids(&self.mesh, &self.of),
            material: self.of.iter().map(|of| of.material).collect(),
        }
    }
}

/// Which triangles make a solid together, and what each is made of. Nothing known: all one.
#[derive(Clone, Debug, Default)]
pub(super) struct Solids {
    of: Vec<u32>,
    material: Vec<Option<u32>>,
}

impl Solids {
    /// The solid a triangle is of.
    pub fn of(&self, triangle: usize) -> u32 {
        self.of.get(triangle).copied().unwrap_or(0)
    }

    pub fn material(&self, triangle: usize) -> Option<u32> {
        self.material.get(triangle).copied().flatten()
    }
}

/// A solid for each part. But parts may be only pieces of a surface (some programs name each
/// face of a solid a group): those that go on into each other over an open border are one.
fn solids(mesh: &Mesh, of: &[Of]) -> Vec<u32> {
    let mut sides: Vec<(u32, u32, u32)> = Vec::with_capacity(mesh.triangles.len() * 3);
    for (t, of) in mesh.triangles.iter().zip(of) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            sides.push((a.min(b), a.max(b), of.part));
        }
    }
    sides.sort_unstable();
    let parts = of.iter().map(|of| of.part + 1).max().unwrap_or(0);
    let mut one_with: Vec<u32> = (0..parts).collect();
    fn first(one_with: &mut [u32], mut i: u32) -> u32 {
        while one_with[i as usize] != i {
            one_with[i as usize] = one_with[one_with[i as usize] as usize];
            i = one_with[i as usize];
        }
        i
    }
    for edge in sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        // The parts this edge is an open border of: an odd number of their faces meet in it.
        let mut before = None;
        for own in edge.chunk_by(|a, b| a.2 == b.2) {
            if own.len() % 2 == 0 {
                continue;
            }
            if let Some(before) = before {
                let (a, b) = (first(&mut one_with, before), first(&mut one_with, own[0].2));
                one_with[a.max(b) as usize] = a.min(b);
            }
            before = Some(own[0].2);
        }
    }
    of.iter().map(|of| first(&mut one_with, of.part)).collect()
}

/// Names, each once, in the order they came.
#[derive(Default)]
pub(super) struct Names {
    pub names: Vec<String>,
    at: HashMap<String, u32>,
}

impl Names {
    /// Which one `name` is.
    pub fn named(&mut self, name: &str) -> u32 {
        let letters = name.chars().filter(|c| !c.is_control());
        let mut name: String = letters.take(LONGEST_NAME).collect();
        if let Some(i) = self.at.get(&name) {
            return *i;
        }
        if self.names.len() >= MOST_NAMES {
            name = THE_REST.to_owned();
            if let Some(i) = self.at.get(&name) {
                return *i;
            }
        }
        let i = self.names.len() as u32;
        self.names.push(name.clone());
        self.at.insert(name, i);
        i
    }
}

/// The names that are used, in their order, and which of them each one there was is now.
fn only_used(names: Vec<String>, used: impl Iterator<Item = u32>) -> (Vec<String>, Vec<u32>) {
    let mut is_used = vec![false; names.len()];
    for i in used {
        is_used[i as usize] = true;
    }
    let mut kept = Vec::new();
    let now = names
        .into_iter()
        .zip(is_used)
        .map(|(name, used)| {
            if used {
                kept.push(name);
            }
            // (One that isn't used is asked for by nobody.)
            (kept.len() as u32).saturating_sub(1)
        })
        .collect();
    (kept, now)
}
