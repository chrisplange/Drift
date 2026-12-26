//! The 3D model a DXF drawing holds (a DWG is read as DXF text first): its faces as a mesh,
//! to draw views of as of an OBJ or STL file.
//!
//! Read: `3DFACE`s, polyface meshes and polygon meshes (`POLYLINE` with flag 64 or 16) and
//! `MESH` entities, in model space and in the blocks inserted there, however deep, each
//! `INSERT` at its place, scale, turn and extrusion. Not read, and counted so the caller can
//! say so: solids and surfaces kept as ACIS data (`3DSOLID`, `BODY`, `REGION`, `SURFACE` and
//! its kinds), which only the program that wrote them can turn into faces. Flat entities
//! given a thickness aren't made into walls either.
// Reads files from anywhere: bad input is skipped, never a panic.

use std::collections::{BTreeMap, HashMap};

use drift_core::DVec3;

use super::{MAX_TRIANGLES, Mesh};

/// A drawing's 3D faces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CadModel {
    pub mesh: Mesh,
    /// Millimetres to one of the drawing's units, where it says its unit (`$INSUNITS`).
    pub unit_mm: Option<f64>,
    /// What is 3D but couldn't be read, by kind, with how many.
    pub unread: BTreeMap<String, usize>,
}

/// How deep blocks inside blocks are followed.
const DEPTH: usize = 16;

/// The entity kinds that hold their shape as ACIS data.
const ACIS: [&str; 10] = [
    "3DSOLID",
    "BODY",
    "REGION",
    "SURFACE",
    "EXTRUDEDSURFACE",
    "LOFTEDSURFACE",
    "REVOLVEDSURFACE",
    "SWEPTSURFACE",
    "PLANESURFACE",
    "NURBSSURFACE",
];

/// One record: its kind and its group codes, up to the next record.
struct Record<'a> {
    kind: &'a str,
    g: &'a [(i32, &'a str)],
}

impl<'a> Record<'a> {
    fn f(&self, code: i32) -> Option<f64> {
        let v = self.g.iter().find(|(c, _)| *c == code)?.1;
        v.parse::<f64>().ok().filter(|v| v.is_finite())
    }

    fn int(&self, code: i32) -> Option<i64> {
        let v = self.g.iter().find(|(c, _)| *c == code)?.1;
        v.parse::<i64>().ok()
    }

    fn s(&self, code: i32) -> Option<&'a str> {
        self.g.iter().find(|(c, _)| *c == code).map(|(_, v)| *v)
    }

    /// The point whose x is at `code` (y and z ten and twenty on); z is 0 where not said.
    fn p(&self, code: i32) -> Option<DVec3> {
        Some(DVec3::new(
            self.f(code)?,
            self.f(code + 10)?,
            self.f(code + 20).unwrap_or(0.0),
        ))
    }
}

/// A place, scale and turn: `x`, `y` and `z` are where the axes go, `t` where the origin does.
#[derive(Clone, Copy)]
struct Xf {
    x: DVec3,
    y: DVec3,
    z: DVec3,
    t: DVec3,
}

impl Xf {
    const SAME: Xf = Xf {
        x: DVec3::X,
        y: DVec3::Y,
        z: DVec3::Z,
        t: DVec3::ZERO,
    };

    fn dir(&self, v: DVec3) -> DVec3 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }

    fn point(&self, p: DVec3) -> DVec3 {
        self.dir(p) + self.t
    }

    /// `inner` first, then this.
    fn then(&self, inner: &Xf) -> Xf {
        Xf {
            x: self.dir(inner.x),
            y: self.dir(inner.y),
            z: self.dir(inner.z),
            t: self.point(inner.t),
        }
    }

    /// Whether it turns things inside out (a mirror).
    fn mirrors(&self) -> bool {
        self.x.cross(self.y).dot(self.z) < 0.0
    }

    /// Where an `INSERT` puts its block's points, the block's base point being `base`.
    fn of_insert(r: &Record, base: DVec3) -> Xf {
        let scale = DVec3::new(
            r.f(41).unwrap_or(1.0),
            r.f(42).unwrap_or(1.0),
            r.f(43).unwrap_or(1.0),
        );
        let (sin, cos) = r.f(50).unwrap_or(0.0).to_radians().sin_cos();
        // The plane it was drawn in, by AutoCAD's arbitrary axis rule from its normal.
        let n = DVec3::new(
            r.f(210).unwrap_or(0.0),
            r.f(220).unwrap_or(0.0),
            r.f(230).unwrap_or(1.0),
        )
        .try_normalize()
        .unwrap_or(DVec3::Z);
        let ax = if n.x.abs() < 1.0 / 64.0 && n.y.abs() < 1.0 / 64.0 {
            DVec3::Y.cross(n)
        } else {
            DVec3::Z.cross(n)
        }
        .try_normalize()
        .unwrap_or(DVec3::X);
        let ay = n.cross(ax);
        let plane = Xf {
            x: ax,
            y: ay,
            z: n,
            t: DVec3::ZERO,
        };
        let at = r.p(10).unwrap_or(DVec3::ZERO);
        let placed = Xf {
            x: DVec3::new(cos, sin, 0.0) * scale.x,
            y: DVec3::new(-sin, cos, 0.0) * scale.y,
            z: DVec3::Z * scale.z,
            t: at,
        };
        let from_base = Xf {
            t: -base,
            ..Xf::SAME
        };
        plane.then(&placed).then(&from_base)
    }
}

struct Reader<'a> {
    /// Each block's base point and records, by name.
    blocks: HashMap<&'a str, (DVec3, Vec<Record<'a>>)>,
    vertices: Vec<DVec3>,
    triangles: Vec<[u32; 3]>,
    unread: BTreeMap<String, usize>,
}

impl<'a> Reader<'a> {
    fn face(&mut self, xf: &Xf, corners: &[DVec3]) {
        if self.triangles.len() >= MAX_TRIANGLES {
            return;
        }
        // (A 3DFACE with its last two corners the same is a triangle.)
        let mut ring: Vec<DVec3> = Vec::with_capacity(corners.len());
        for &c in corners {
            if c.is_finite() && ring.last() != Some(&c) {
                ring.push(c);
            }
        }
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        if ring.len() < 3 {
            return;
        }
        let Ok(first) = u32::try_from(self.vertices.len()) else {
            return;
        };
        self.vertices.extend(ring.iter().map(|p| xf.point(*p)));
        for k in 1..ring.len() as u32 - 1 {
            let (b, c) = (first + k, first + k + 1);
            // (Seen through a mirror, a face goes round the other way.)
            self.triangles.push(if xf.mirrors() {
                [first, c, b]
            } else {
                [first, b, c]
            });
        }
    }

    /// A `POLYLINE` that is a mesh: a polyface mesh (its faces name its vertices) or a
    /// polygon mesh (its vertices are a grid).
    fn polyline(&mut self, xf: &Xf, head: &Record, vertices: &[Record]) {
        let flags = head.int(70).unwrap_or(0);
        if flags & 64 != 0 {
            // Vertices with a place, then faces naming them from 1 (negative: an edge not
            // to be shown, the same corner).
            let places: Vec<DVec3> = vertices
                .iter()
                .filter(|v| v.int(70).unwrap_or(0) & 64 != 0)
                .filter_map(|v| v.p(10))
                .collect();
            for v in vertices {
                let f = v.int(70).unwrap_or(0);
                if f & 128 == 0 || f & 64 != 0 {
                    continue;
                }
                let corners: Vec<DVec3> = [71, 72, 73, 74]
                    .iter()
                    .filter_map(|c| v.int(*c))
                    .filter(|i| *i != 0)
                    .filter_map(|i| places.get(usize::try_from(i.unsigned_abs() - 1).ok()?))
                    .copied()
                    .collect();
                self.face(xf, &corners);
            }
        } else if flags & 16 != 0 {
            let (m, n) = (
                usize::try_from(head.int(71).unwrap_or(0)).unwrap_or(0),
                usize::try_from(head.int(72).unwrap_or(0)).unwrap_or(0),
            );
            let grid: Vec<DVec3> = vertices.iter().filter_map(|v| v.p(10)).collect();
            if m < 2 || n < 2 || m.checked_mul(n) != Some(grid.len()) {
                return;
            }
            // (Closed round: the last row or column joins the first.)
            let (rows, cols) = (
                if flags & 1 != 0 { m } else { m - 1 },
                if flags & 32 != 0 { n } else { n - 1 },
            );
            let at = |i: usize, j: usize| grid[(i % m) * n + j % n];
            for i in 0..rows {
                for j in 0..cols {
                    let quad = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                    self.face(xf, &quad);
                }
            }
        }
    }

    /// A `MESH`: how many vertices (92) and their places, then how long the list of faces is
    /// (93) and the list (90s): for each face, how many corners and which vertices, from 0.
    fn mesh(&mut self, xf: &Xf, r: &Record) {
        let mut places: Vec<DVec3> = Vec::new();
        let mut list: Vec<i64> = Vec::new();
        let (mut want, mut listed) = (0usize, 0usize);
        let mut i = 0;
        while i < r.g.len() {
            let (code, v) = r.g[i];
            match code {
                92 if places.is_empty() => {
                    want = v.parse::<usize>().unwrap_or(0).min(MAX_TRIANGLES);
                }
                10 if places.len() < want => {
                    let num = |k: usize, code: i32| {
                        let (c, v) = r.g.get(i + k)?;
                        (*c == code).then(|| v.parse::<f64>().ok()).flatten()
                    };
                    if let (Ok(x), Some(y), Some(z)) = (v.parse::<f64>(), num(1, 20), num(2, 30)) {
                        places.push(DVec3::new(x, y, z));
                        i += 2;
                    }
                }
                93 if listed == 0 => {
                    listed = v.parse::<usize>().unwrap_or(0).min(4 * MAX_TRIANGLES);
                }
                90 if list.len() < listed => list.push(v.parse::<i64>().unwrap_or(-1)),
                _ => {}
            }
            i += 1;
        }
        let mut k = 0;
        while k < list.len() {
            let Ok(n) = usize::try_from(list[k]) else {
                break;
            };
            let Some(of) = list.get(k + 1..k + 1 + n) else {
                break;
            };
            let corners: Vec<DVec3> = of
                .iter()
                .filter_map(|v| places.get(usize::try_from(*v).ok()?))
                .copied()
                .collect();
            if corners.len() == n {
                self.face(xf, &corners);
            }
            k += n + 1;
        }
    }

    fn entities(&mut self, records: &[Record<'a>], xf: &Xf, depth: usize) {
        let mut i = 0;
        while i < records.len() {
            let r = &records[i];
            i += 1;
            // (Paper space is a sheet, not the model.)
            if depth == 0 && r.int(67) == Some(1) {
                continue;
            }
            match r.kind {
                "3DFACE" => {
                    let corners: Vec<DVec3> =
                        [10, 11, 12, 13].iter().filter_map(|c| r.p(*c)).collect();
                    self.face(xf, &corners);
                }
                "POLYLINE" => {
                    let from = i;
                    while i < records.len() && records[i].kind == "VERTEX" {
                        i += 1;
                    }
                    self.polyline(xf, r, &records[from..i]);
                }
                "MESH" => self.mesh(xf, r),
                "INSERT" if depth < DEPTH => {
                    let Some(name) = r.s(2) else { continue };
                    // (Taken out while it is read, so a block that holds itself ends.)
                    let Some((base, inside)) = self.blocks.remove(name) else {
                        continue;
                    };
                    let placed = xf.then(&Xf::of_insert(r, base));
                    self.entities(&inside, &placed, depth + 1);
                    self.blocks.insert(name, (base, inside));
                }
                kind if ACIS.contains(&kind) => {
                    *self.unread.entry(kind.to_owned()).or_default() += 1;
                }
                _ => {}
            }
        }
    }
}

/// The records of `pairs` from `from` up to the record called `stop`, and where that is.
fn records<'a>(pairs: &'a [(i32, &'a str)], from: usize, stop: &str) -> (Vec<Record<'a>>, usize) {
    let mut out = Vec::new();
    let mut i = from;
    while i < pairs.len() {
        let (code, kind) = pairs[i];
        if code != 0 {
            i += 1;
            continue;
        }
        if kind == stop {
            break;
        }
        let end = (i + 1..pairs.len())
            .find(|k| pairs[*k].0 == 0)
            .unwrap_or(pairs.len());
        out.push(Record {
            kind,
            g: &pairs[i + 1..end],
        });
        i = end;
    }
    (out, i)
}

/// Where the section called `name` starts (after its name), if the file has it.
fn section(pairs: &[(i32, &str)], name: &str) -> Option<usize> {
    (0..pairs.len().saturating_sub(1))
        .find(|i| pairs[*i] == (0, "SECTION") && pairs[i + 1] == (2, name))
        .map(|i| i + 2)
}

/// The 3D faces of an ASCII DXF drawing, as a mesh in the drawing's units; none where it has
/// none (a drawing of flat curves). What is 3D and can't be read is counted either way.
pub fn model(text: &str) -> CadModel {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let pairs: Vec<(i32, &str)> = lines
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|p| Some((p[0].parse::<i32>().ok()?, p[1])))
        .collect();
    let unit_mm = section(&pairs, "HEADER").and_then(|from| {
        let end = (from..pairs.len())
            .find(|i| pairs[*i] == (0, "ENDSEC"))
            .unwrap_or(pairs.len());
        let at = (from..end).find(|i| pairs[*i] == (9, "$INSUNITS"))?;
        let (code, v) = pairs.get(at + 1)?;
        (*code == 70).then(|| crate::dxf::unit_scale(v.parse().ok()?))?
    });
    let mut reader = Reader {
        blocks: HashMap::new(),
        vertices: Vec::new(),
        triangles: Vec::new(),
        unread: BTreeMap::new(),
    };
    if let Some(mut at) = section(&pairs, "BLOCKS") {
        while at < pairs.len() && pairs[at] != (0, "ENDSEC") {
            if pairs[at] != (0, "BLOCK") {
                at += 1;
                continue;
            }
            let (mut inside, end) = records(&pairs, at, "ENDBLK");
            at = end + 1;
            if inside.is_empty() {
                continue;
            }
            let head = inside.remove(0);
            if let Some(name) = head.s(2) {
                let base = head.p(10).unwrap_or(DVec3::ZERO);
                reader.blocks.insert(name, (base, inside));
            }
        }
    }
    if let Some(from) = section(&pairs, "ENTITIES") {
        let (entities, _) = records(&pairs, from, "ENDSEC");
        reader.entities(&entities, &Xf::SAME, 0);
    }
    let mesh = Mesh {
        vertices: reader.vertices,
        triangles: reader.triangles,
    };
    CadModel {
        mesh: if mesh.triangles.is_empty() {
            mesh
        } else {
            mesh.welded()
        },
        unit_mm,
        unread: reader.unread,
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    fn dxf(header: &str, blocks: &str, entities: &str) -> String {
        format!(
            "0\nSECTION\n2\nHEADER\n{header}0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        )
    }

    fn face(corners: [[f64; 3]; 4]) -> String {
        let mut s = String::from("0\n3DFACE\n8\n0\n");
        for (k, [x, y, z]) in corners.into_iter().enumerate() {
            let _ = write!(s, "{}\n{x}\n{}\n{y}\n{}\n{z}\n", 10 + k, 20 + k, 30 + k);
        }
        s
    }

    /// The six faces of a box from the origin to `[w, d, h]`.
    fn box_faces([w, d, h]: [f64; 3]) -> String {
        let p = |i: usize| {
            [
                if i & 1 == 0 { 0.0 } else { w },
                if i & 2 == 0 { 0.0 } else { d },
                if i & 4 == 0 { 0.0 } else { h },
            ]
        };
        [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ]
        .into_iter()
        .map(|[a, b, c, d]| face([p(a), p(b), p(c), p(d)]))
        .collect()
    }

    fn size(mesh: &Mesh) -> DVec3 {
        let (lo, hi) = mesh.bounds();
        hi - lo
    }

    #[test]
    fn faces_in_model_space_make_a_mesh_and_flat_drawings_none() {
        let m = model(&dxf(
            "9\n$INSUNITS\n70\n4\n",
            "",
            &box_faces([40.0, 30.0, 20.0]),
        ));
        assert_eq!(m.mesh.vertices.len(), 8);
        assert_eq!(m.mesh.triangles.len(), 12);
        assert_eq!(size(&m.mesh), DVec3::new(40.0, 30.0, 20.0));
        assert_eq!(m.unit_mm, Some(1.0));
        assert!(m.unread.is_empty());
        // A flat drawing: no mesh. A solid is counted as what couldn't be read.
        let flat = "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n0\n3DSOLID\n8\n0\n1\nacis\n";
        let m = model(&dxf("", "", flat));
        assert!(m.mesh.triangles.is_empty());
        assert_eq!(m.unit_mm, None);
        assert_eq!(m.unread, BTreeMap::from([("3DSOLID".to_owned(), 1)]));
        // Paper space isn't the model.
        let paper = box_faces([1.0, 1.0, 1.0]).replace("3DFACE\n8\n0\n", "3DFACE\n8\n0\n67\n1\n");
        assert!(model(&dxf("", "", &paper)).mesh.triangles.is_empty());
        // Nonsense is no model, and no panic.
        assert!(
            model("0\nSECTION\n2\nENTITIES\n0\n3DFACE\n10\nx\n")
                .mesh
                .triangles
                .is_empty()
        );
        assert!(model("").mesh.triangles.is_empty());
    }

    #[test]
    fn a_block_of_faces_is_read_where_each_insert_puts_it() {
        // A box 40 × 30 × 20 as a block with its base at (10, 0, 0), put in twice: as it
        // is at (100, 0, 0), and turned a quarter, twice as tall, at (0, 200, 50).
        let block = format!(
            "0\nBLOCK\n2\nBox\n10\n10\n20\n0\n30\n0\n{}0\nENDBLK\n",
            box_faces([40.0, 30.0, 20.0])
        );
        let insert = |extra: &str, [x, y, z]: [f64; 3]| {
            format!("0\nINSERT\n8\n0\n2\nBox\n10\n{x}\n20\n{y}\n30\n{z}\n{extra}")
        };
        let m = model(&dxf("", &block, &insert("", [100.0, 0.0, 0.0])));
        let (lo, hi) = m.mesh.bounds();
        assert!(lo.distance(DVec3::new(90.0, 0.0, 0.0)) < 1e-9, "{lo}");
        assert!(hi.distance(DVec3::new(130.0, 30.0, 20.0)) < 1e-9, "{hi}");
        let m = model(&dxf(
            "",
            &block,
            &insert("43\n2\n50\n90\n", [0.0, 200.0, 50.0]),
        ));
        let (lo, hi) = m.mesh.bounds();
        assert!(lo.distance(DVec3::new(-30.0, 190.0, 50.0)) < 1e-9, "{lo}");
        assert!(hi.distance(DVec3::new(0.0, 230.0, 90.0)) < 1e-9, "{hi}");
        // Both at once: two boxes. A block not in the file is passed over, and one that
        // holds itself ends.
        let both = insert("", [100.0, 0.0, 0.0]) + &insert("43\n2\n50\n90\n", [0.0, 200.0, 50.0]);
        assert_eq!(model(&dxf("", &block, &both)).mesh.triangles.len(), 24);
        let missing = "0\nINSERT\n8\n0\n2\nGone\n10\n0\n20\n0\n30\n0\n";
        assert!(model(&dxf("", &block, missing)).mesh.triangles.is_empty());
        let own = "0\nBLOCK\n2\nSelf\n10\n0\n20\n0\n0\nINSERT\n2\nSelf\n10\n1\n20\n0\n0\nENDBLK\n";
        let m = model(&dxf("", own, "0\nINSERT\n2\nSelf\n10\n0\n20\n0\n"));
        assert!(m.mesh.triangles.is_empty());
    }

    #[test]
    fn polyface_polygon_and_subdivision_meshes_are_read() {
        // A polyface mesh: a square pyramid, four places for its base and one for its top.
        let v =
            |[x, y, z]: [f64; 3]| format!("0\nVERTEX\n8\n0\n10\n{x}\n20\n{y}\n30\n{z}\n70\n192\n");
        let f = |c: [i32; 4]| {
            format!(
                "0\nVERTEX\n8\n0\n10\n0\n20\n0\n30\n0\n70\n128\n71\n{}\n72\n{}\n73\n{}\n74\n{}\n",
                c[0], c[1], c[2], c[3]
            )
        };
        let places = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
            [5.0, 5.0, 8.0],
        ];
        let faces = [
            [1, 4, 3, 2],
            [1, 2, 5, 0],
            [2, 3, -5, 0],
            [3, 4, 5, 0],
            [4, 1, 5, 0],
        ];
        let poly = format!(
            "0\nPOLYLINE\n8\n0\n66\n1\n70\n64\n71\n5\n72\n5\n{}{}0\nSEQEND\n",
            places.map(v).concat(),
            faces.map(f).concat()
        );
        let m = model(&dxf("", "", &poly));
        assert_eq!((m.mesh.vertices.len(), m.mesh.triangles.len()), (5, 6));
        assert_eq!(size(&m.mesh), DVec3::new(10.0, 10.0, 8.0));
        // A polygon mesh: a 3 by 2 grid is two quads.
        let g =
            |[x, y, z]: [f64; 3]| format!("0\nVERTEX\n8\n0\n10\n{x}\n20\n{y}\n30\n{z}\n70\n64\n");
        let grid: String = (0..3)
            .flat_map(|i| (0..2).map(move |j| [f64::from(i), f64::from(j), f64::from(i * j)]))
            .map(g)
            .collect();
        let poly = format!("0\nPOLYLINE\n8\n0\n66\n1\n70\n16\n71\n3\n72\n2\n{grid}0\nSEQEND\n");
        let m = model(&dxf("", "", &poly));
        assert_eq!((m.mesh.vertices.len(), m.mesh.triangles.len()), (6, 4));
        // A MESH: a tetrahedron, four vertices and four faces of three.
        let mut mesh = String::from("0\nMESH\n8\n0\n71\n2\n72\n0\n91\n0\n92\n4\n");
        for [x, y, z] in [[0, 0, 0], [9, 0, 0], [0, 9, 0], [0, 0, 9]] {
            let _ = write!(mesh, "10\n{x}\n20\n{y}\n30\n{z}\n");
        }
        mesh.push_str("93\n16\n");
        for face in [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]] {
            let _ = write!(
                mesh,
                "90\n3\n90\n{}\n90\n{}\n90\n{}\n",
                face[0], face[1], face[2]
            );
        }
        mesh.push_str("94\n1\n90\n0\n90\n1\n");
        let m = model(&dxf("", "", &mesh));
        assert_eq!((m.mesh.vertices.len(), m.mesh.triangles.len()), (4, 4));
        assert_eq!(size(&m.mesh), DVec3::new(9.0, 9.0, 9.0));
    }
}
