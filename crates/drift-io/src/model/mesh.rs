//! Reading OBJ and STL meshes, as triangles on shared vertices.

use std::collections::HashMap;

use drift_core::{DVec2, DVec3};

use super::parts::{Model, Names, Of};

/// More triangles than this are refused: the prototype projects on the UI thread.
pub const MAX_TRIANGLES: usize = 2_000_000;

/// Vertices closer than this fraction of the model's size are one (an STL repeats each
/// vertex in every triangle that has it).
pub(super) const WELD: f64 = 1e-6;

/// A triangle mesh. Closed where the model is a solid; nothing here needs it to be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<DVec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// Read a mesh file by its name's extension, without what it says its parts are
    /// ([`Model::read`] keeps that).
    pub fn read(name: &str, bytes: &[u8]) -> Result<Mesh, String> {
        Model::read(name, bytes).map(|m| m.mesh)
    }

    /// The corners of its box.
    pub fn bounds(&self) -> (DVec3, DVec3) {
        let mut used = self
            .triangles
            .iter()
            .flatten()
            .filter_map(|i| self.vertices.get(*i as usize));
        let Some(first) = used.next() else {
            return (DVec3::ZERO, DVec3::ZERO);
        };
        used.fold((*first, *first), |(lo, hi), v| (lo.min(*v), hi.max(*v)))
    }

    /// The length of its box's diagonal, which every tolerance is a fraction of.
    pub fn diagonal(&self) -> f64 {
        let (lo, hi) = self.bounds();
        lo.distance(hi)
    }

    /// Every vertex through `f`.
    #[must_use]
    pub fn mapped(mut self, f: impl Fn(DVec3) -> DVec3) -> Mesh {
        for v in &mut self.vertices {
            *v = f(*v);
        }
        self
    }

    /// With vertices at the same place made one, and triangles without area on them dropped.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn welded(&self) -> Mesh {
        self.welded_within(self.diagonal() * WELD)
    }

    /// [`welded`](Self::welded), vertices within `tol` of each other being at the same
    /// place.
    pub(super) fn welded_within(&self, tol: f64) -> Mesh {
        self.welded_from(tol).0
    }

    /// [`welded_within`](Self::welded_within), and which of its triangles each one left was.
    pub(super) fn welded_from(&self, tol: f64) -> (Mesh, Vec<u32>) {
        let (lo, _) = self.bounds();
        let mut joiner = Joiner::new(lo, tol);
        let mut to: Vec<Option<u32>> = vec![None; self.vertices.len()];
        let mut triangles = Vec::with_capacity(self.triangles.len());
        let mut was = Vec::with_capacity(self.triangles.len());
        for (t, k) in self.triangles.iter().zip(0..) {
            let t = t.map(|i| {
                let i = i as usize;
                *to[i].get_or_insert_with(|| joiner.join(self.vertices[i]))
            });
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                triangles.push(t);
                was.push(k);
            }
        }
        let mesh = Mesh {
            vertices: joiner.points,
            triangles,
        };
        (mesh, was)
    }
}

/// Makes points at the same place one.
pub(super) struct Joiner {
    /// How far apart points at the same place may be.
    tol: f64,
    lo: DVec3,
    cells: HashMap<[i64; 3], Vec<u32>>,
    /// The points there are, in the order they came.
    pub points: Vec<DVec3>,
}

impl Joiner {
    /// For points from `lo` up: those within `tol` of one there already are taken for it.
    pub fn new(lo: DVec3, tol: f64) -> Self {
        Self {
            tol: tol.max(f64::MIN_POSITIVE),
            lo,
            cells: HashMap::new(),
            points: Vec::new(),
        }
    }

    /// Which point `v` is: one there already, or a new one.
    pub fn join(&mut self, v: DVec3) -> u32 {
        let c = ((v - self.lo) / (self.tol * 2.0)).floor();
        let key = |c: DVec3| [c.x as i64, c.y as i64, c.z as i64];
        let near = (0..27).find_map(|n| {
            let step = DVec3::new(
                f64::from(n % 3 - 1),
                f64::from(n / 3 % 3 - 1),
                f64::from(n / 9 - 1),
            );
            self.cells
                .get(&key(c + step))?
                .iter()
                .copied()
                .find(|k| self.points[*k as usize].distance(v) <= self.tol)
        });
        near.unwrap_or_else(|| {
            self.points.push(v);
            let at = (self.points.len() - 1) as u32;
            self.cells.entry(key(c)).or_default().push(at);
            at
        })
    }
}

/// Without the byte-order mark some editors start a text file with.
fn unmarked(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn too_many() -> String {
    format!("it has over {MAX_TRIANGLES} triangles: export it with a coarser mesh")
}

/// Wavefront OBJ: its vertices and faces, and which object and material each face is in.
/// Everything else (normals, lines, curves, what the materials look like) is passed over.
///
/// A file that names no objects may have groups, which say the same. (Where it has both, the
/// groups are parts of its objects.)
pub(super) fn read_obj(text: &str) -> Result<Model, String> {
    let mut mesh = Mesh::default();
    let mut objects = Names::default();
    let mut groups = Names::default();
    let mut materials = Names::default();
    // The ones a face is in now. (Before the first name, a part without one.)
    let (mut object, mut group) = (objects.named(""), groups.named(""));
    let mut material = None;
    let mut of: Vec<(u32, u32, Option<u32>)> = Vec::new();
    // (Blender writes each object's own material after its name, and nothing for one without
    // any: that one isn't made of what the last one was. In others, Drift's add-on's too, a material
    // goes on.)
    let own_materials = unmarked(text).starts_with("# Blender");
    // (A long face may be carried over lines with a backslash.)
    let text = unmarked(text).replace("\\\r\n", " ").replace("\\\n", " ");
    for (n, whole) in text.lines().enumerate() {
        let line = whole.split('#').next().unwrap_or_default();
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => {
                let mut next = || words.next().and_then(|w| w.parse::<f64>().ok());
                let (Some(x), Some(y), Some(z)) = (next(), next(), next()) else {
                    return Err(format!("line {}: a vertex needs three numbers", n + 1));
                };
                mesh.vertices.push(DVec3::new(x, y, z));
            }
            Some("f") => {
                let count = mesh.vertices.len();
                let face: Option<Vec<u32>> = words
                    .map(|w| {
                        let i: i64 = w.split('/').next()?.parse().ok()?;
                        // From 1, or back from the last vertex so far.
                        let i = if i < 0 { count as i64 + i } else { i - 1 };
                        u32::try_from(i).ok().filter(|i| (*i as usize) < count)
                    })
                    .collect();
                let Some(face) = face else {
                    return Err(format!(
                        "line {}: a face names a vertex that isn't there",
                        n + 1
                    ));
                };
                triangulate(&face, &mesh.vertices, &mut mesh.triangles);
                if mesh.triangles.len() > MAX_TRIANGLES {
                    return Err(too_many());
                }
                of.resize(mesh.triangles.len(), (object, group, material));
            }
            Some("o") => {
                object = objects.named(name_of(whole));
                if own_materials {
                    material = None;
                }
            }
            Some("g") => group = groups.named(name_of(whole)),
            Some("usemtl") => {
                let name = name_of(whole);
                material = (!name.is_empty()).then(|| materials.named(name));
            }
            _ => {}
        }
    }
    let grouped = objects.names.len() == 1;
    let of = of.into_iter().map(|(object, group, material)| Of {
        part: if grouped { group } else { object },
        material,
    });
    let of = of.collect();
    let parts = if grouped { groups } else { objects };
    Ok(Model::new(mesh, parts.names, materials.names, of))
}

/// The name a line gives after its first word. It may have spaces in it, and a `#` that is no
/// comment's: only one that stands alone starts one.
fn name_of(line: &str) -> &str {
    let line = line.trim();
    let name = line.split_once(char::is_whitespace).map_or("", |(_, n)| n);
    let name = name.split_once(" # ").map_or(name, |(n, _)| n);
    name.trim()
}

/// Split a flat polygon into triangles by cutting its ears (modellers write faces of any
/// number of sides, and a fan from one corner of a hollow one covers what isn't the face).
fn triangulate(face: &[u32], vertices: &[DVec3], out: &mut Vec<[u32; 3]>) {
    if face.len() <= 3 {
        if let [a, b, c] = *face {
            out.push([a, b, c]);
        }
        return;
    }
    let at = |i: u32| vertices[i as usize];
    // Newell's normal: right for a hollow polygon too.
    let normal: DVec3 = (0..face.len())
        .map(|i| at(face[i]).cross(at(face[(i + 1) % face.len()])))
        .sum::<DVec3>()
        .normalize_or_zero();
    if normal == DVec3::ZERO {
        return;
    }
    let (u, v) = normal.any_orthonormal_pair();
    // `any_orthonormal_pair` may be either way round: keep the polygon's own turn.
    let v = if u.cross(v).dot(normal) < 0.0 { -v } else { v };
    let flat = |i: u32| DVec2::new(at(i).dot(u), at(i).dot(v));
    let mut left: Vec<(u32, DVec2)> = face.iter().map(|i| (*i, flat(*i))).collect();
    if round_about(&left) {
        // Every other corner, again and again: a fan from one corner would do too, but its
        // triangles are thinner. (Trying each corner as an ear takes far longer, and most
        // faces of many sides are the ends of round parts.)
        while left.len() > 3 {
            let (n, mut k) = (left.len(), 0);
            let mut kept = Vec::with_capacity(n / 2 + 1);
            while k < n {
                let (a, b, c) = (left[k], left[(k + 1) % n], left[(k + 2) % n]);
                kept.push(a);
                if k + 1 < n && n - (k + 1 - kept.len()) > 3 && turn(a.1, b.1, c.1) > 1e-9 {
                    out.push([a.0, b.0, c.0]);
                    k += 2;
                } else {
                    k += 1;
                }
            }
            if kept.len() == n {
                break;
            }
            left = kept;
        }
    }
    while left.len() > 3 {
        let n = left.len();
        let corner = |i: usize| (left[(i + n - 1) % n].1, left[i].1, left[(i + 1) % n].1);
        let ear = |i: usize| {
            let (a, b, c) = corner(i);
            (b - a).perp_dot(c - b) > 0.0
                && !left.iter().any(|(_, p)| {
                    *p != a
                        && *p != b
                        && *p != c
                        && (b - a).perp_dot(*p - a) >= 0.0
                        && (c - b).perp_dot(*p - b) >= 0.0
                        && (a - c).perp_dot(*p - c) >= 0.0
                })
        };
        // The roundest ear, so points along a straight side don't make slivers. (None: the
        // polygon crosses itself; take a corner, to finish.)
        let shape = |i: usize| {
            let (a, b, c) = corner(i);
            let long = a.distance(b).max(b.distance(c)).max(c.distance(a));
            (b - a).perp_dot(c - b) / (long * long).max(f64::MIN_POSITIVE)
        };
        // (On a polygon of very many sides, the first good one: looking at them all for each
        // ear takes the cube of the sides.)
        let i = if n > 64 {
            (0..n).find(|i| shape(*i) > 1e-9 && ear(*i))
        } else {
            (0..n)
                .filter(|i| ear(*i))
                .max_by(|a, b| shape(*a).total_cmp(&shape(*b)))
        }
        .unwrap_or(0);
        out.push([left[(i + n - 1) % n].0, left[i].0, left[(i + 1) % n].0]);
        left.remove(i);
    }
    out.push([left[0].0, left[1].0, left[2].0]);
}

/// How far the way turns left at `b`, against the size of the triangle there.
fn turn(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    let long = a.distance(b).max(b.distance(c)).max(c.distance(a));
    (b - a).perp_dot(c - b) / (long * long).max(f64::MIN_POSITIVE)
}

/// Whether a polygon has no hollows: it turns left all the way, and once round.
fn round_about(polygon: &[(u32, DVec2)]) -> bool {
    let n = polygon.len();
    let at = |i: usize| polygon[i % n].1;
    let mut turned = 0.0;
    (0..n).all(|i| {
        let (a, b, c) = (at(i), at(i + 1), at(i + 2));
        turned += (b - a).angle_to(c - b);
        turn(a, b, c) >= -1e-9
    }) && turned < 1.5 * std::f64::consts::TAU
}

/// STL, binary or text.
pub(super) fn read_stl(bytes: &[u8]) -> Result<Mesh, String> {
    // A binary file's length follows from its triangle count. (Its header may say "solid",
    // so that doesn't tell them apart.)
    let count = bytes
        .get(80..84)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize);
    let length = |count: usize| count.checked_mul(50).and_then(|n| n.checked_add(84));
    let over = count.and_then(|c| bytes.len().checked_sub(length(c)?));
    if let (Some(count), Some(0..=2)) = (count, over) {
        return read_binary_stl(bytes, count);
    }
    let text = String::from_utf8_lossy(bytes);
    let text = unmarked(&text);
    let mut words = text.split_whitespace();
    let is = |word: Option<&str>, what: &str| word.is_some_and(|w| w.eq_ignore_ascii_case(what));
    if is(words.next(), "solid") && words.any(|w| w.eq_ignore_ascii_case("facet")) {
        return read_text_stl(text);
    }
    match (count, over) {
        // Some programs write more after the triangles.
        (Some(count), Some(_)) if count > 0 => read_binary_stl(bytes, count),
        _ => Err("it isn't an STL file, or it is cut short".into()),
    }
}

fn read_binary_stl(bytes: &[u8], count: usize) -> Result<Mesh, String> {
    if count > MAX_TRIANGLES {
        return Err(too_many());
    }
    let mut mesh = Mesh::default();
    for facet in bytes[84..].as_chunks::<50>().0.iter().take(count) {
        // Past the facet's own normal, which files often leave zero.
        let numbers: Vec<f64> = facet[12..48]
            .as_chunks()
            .0
            .iter()
            .map(|b| f64::from(f32::from_le_bytes(*b)))
            .collect();
        push_facet(&mut mesh, &numbers);
    }
    Ok(mesh)
}

fn read_text_stl(text: &str) -> Result<Mesh, String> {
    let mut mesh = Mesh::default();
    let mut numbers = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(word) = words.next().map(str::to_ascii_lowercase) else {
            continue;
        };
        match word.as_str() {
            "facet" => open = true,
            "vertex" => numbers.extend(words.filter_map(|w| w.parse::<f64>().ok())),
            "endfacet" => {
                if numbers.len() != 9 {
                    return Err("a facet isn't three vertices".into());
                }
                push_facet(&mut mesh, &numbers);
                numbers.clear();
                open = false;
                if mesh.triangles.len() > MAX_TRIANGLES {
                    return Err(too_many());
                }
            }
            _ => {}
        }
    }
    if open {
        return Err("it is cut short: its last facet isn't whole".into());
    }
    Ok(mesh)
}

fn push_facet(mesh: &mut Mesh, numbers: &[f64]) {
    let at = mesh.vertices.len() as u32;
    mesh.vertices
        .extend(numbers.as_chunks().0.iter().map(|c| DVec3::from_array(*c)));
    mesh.triangles.push([at, at + 1, at + 2]);
}
