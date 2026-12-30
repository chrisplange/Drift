//! What the 3D view draws: parts of flat-shaded triangles with the edges to ink over them.
//!
//! Everything is in model inches, z up. A [`Scene`] is plain data: the app builds one from the
//! model and the catalog, [`super::renderer::Renderer`] draws it, and [`Scene::pick`] finds
//! what is under the pointer.

use glam::DVec3;
use rooms_model::Ref;

/// Triangles with a normal at each vertex. Flat shading wants vertices that aren't shared
/// between faces, as the catalog's meshes are made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl From<rooms_catalog::mesh::Mesh> for Mesh {
    fn from(m: rooms_catalog::mesh::Mesh) -> Self {
        Self {
            positions: m.positions,
            normals: m.normals,
            indices: m.indices,
        }
    }
}

impl From<&rooms_catalog::mesh::Mesh> for Mesh {
    fn from(m: &rooms_catalog::mesh::Mesh) -> Self {
        Self {
            positions: m.positions.clone(),
            normals: m.normals.clone(),
            indices: m.indices.clone(),
        }
    }
}

impl Mesh {
    /// A box between two opposite corners, with outward normals.
    pub fn cuboid(a: DVec3, b: DVec3) -> Self {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut mesh = Self::default();
        // Each face: its normal axis and sign, then the two axes spanning it so that
        // (u × v) points outward.
        for (axis, sign) in [
            (0, -1.0),
            (0, 1.0),
            (1, -1.0),
            (1, 1.0),
            (2, -1.0),
            (2, 1.0),
        ] {
            let (u, v) = match (axis, sign > 0.0) {
                (0, true) => (1, 2),
                (0, false) => (2, 1),
                (1, true) => (2, 0),
                (1, false) => (0, 2),
                (_, true) => (0, 1),
                (_, false) => (1, 0),
            };
            let mut normal = [0.0f32; 3];
            normal[axis] = sign as f32;
            let base = mesh.positions.len() as u32;
            for (su, sv) in [(false, false), (true, false), (true, true), (false, true)] {
                let mut p = [0.0f64; 3];
                p[axis] = if sign > 0.0 { hi[axis] } else { lo[axis] };
                p[u] = if su { hi[u] } else { lo[u] };
                p[v] = if sv { hi[v] } else { lo[v] };
                mesh.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
                mesh.normals.push(normal);
            }
            mesh.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        mesh
    }

    /// The twelve edges of the box [`Mesh::cuboid`] makes.
    pub fn cuboid_edges(a: DVec3, b: DVec3) -> Vec<[[f32; 3]; 2]> {
        let (lo, hi) = (a.min(b), a.max(b));
        let corner = |i: usize| {
            let pick = |bit: usize, axis: usize| {
                if i >> bit & 1 == 1 {
                    hi[axis]
                } else {
                    lo[axis]
                }
            };
            [pick(0, 0) as f32, pick(1, 1) as f32, pick(2, 2) as f32]
        };
        let mut edges = Vec::with_capacity(12);
        for i in 0..8usize {
            for bit in 0..3 {
                if i >> bit & 1 == 0 {
                    edges.push([corner(i), corner(i | 1 << bit)]);
                }
            }
        }
        edges
    }

    /// The mesh with every point taken through `f` (a rigid motion: normals turn with it).
    pub fn moved(&self, f: impl Fn(DVec3) -> DVec3) -> Self {
        let origin = f(DVec3::ZERO);
        Self {
            positions: self
                .positions
                .iter()
                .map(|p| to_f32(f(to_dvec(*p))))
                .collect(),
            normals: self
                .normals
                .iter()
                .map(|n| to_f32((f(to_dvec(*n)) - origin).normalize_or_zero()))
                .collect(),
            indices: self.indices.clone(),
        }
    }

    /// The corners of triangle `i`, or `None` when its indices don't name vertices.
    fn triangle(&self, i: usize) -> Option<[DVec3; 3]> {
        let at = |k: usize| {
            let index = *self.indices.get(i * 3 + k)? as usize;
            self.positions.get(index).copied().map(to_dvec)
        };
        Some([at(0)?, at(1)?, at(2)?])
    }
}

fn to_dvec(p: [f32; 3]) -> DVec3 {
    DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
}

fn to_f32(p: DVec3) -> [f32; 3] {
    [p.x as f32, p.y as f32, p.z as f32]
}

/// One thing in the scene: a wall, a floor, a solid of an item.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub mesh: Mesh,
    /// Its colour as sRGB (0 to 1) with straight alpha: glass is an alpha below 1.
    pub color: [f32; 4],
    /// The sharp edges inked over it.
    pub edges: Vec<[[f32; 3]; 2]>,
    /// What of the model it is, for picking. A part of nothing is seen through by
    /// [`Scene::pick`].
    pub of: Option<Ref>,
    /// 1 solid, 0 gone: a wall between the camera and its room fades out (see
    /// [`super::camera::Camera::see_through`]). Below [`PICK_FADE`] it can't be picked.
    pub fade: f32,
}

/// A part fainter than this is clicked through.
pub const PICK_FADE: f32 = 0.35;

/// A half-line from `origin` along the unit vector `dir`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: DVec3,
    pub dir: DVec3,
}

impl Ray {
    pub fn at(&self, t: f64) -> DVec3 {
        self.origin + self.dir * t
    }

    /// Where the ray meets the horizontal plane at height `z`, if it does going forward.
    pub fn at_height(&self, z: f64) -> Option<DVec3> {
        if self.dir.z.abs() < 1e-12 {
            return None;
        }
        let t = (z - self.origin.z) / self.dir.z;
        (t >= 0.0).then(|| self.at(t))
    }
}

/// What a ray hit: the part, where, and the face's normal turned towards the ray's origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub part: usize,
    pub distance: f64,
    pub point: DVec3,
    pub normal: DVec3,
}

/// The parts to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub parts: Vec<Part>,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.parts.clear();
    }

    /// Add a part, solid (fade 1). Returns its index in [`Scene::parts`].
    pub fn add(
        &mut self,
        mesh: impl Into<Mesh>,
        edges: Vec<[[f32; 3]; 2]>,
        color: [f32; 4],
        of: Option<Ref>,
    ) -> usize {
        self.parts.push(Part {
            mesh: mesh.into(),
            color,
            edges,
            of,
            fade: 1.0,
        });
        self.parts.len() - 1
    }

    /// Add a catalog solid's mesh and edges, placed by `place`: the rigid motion from the
    /// item's frame to the model (see `rooms_model::derive::item_frame`).
    pub fn add_mesh(
        &mut self,
        mesh: &rooms_catalog::mesh::Mesh,
        edges: &[[[f32; 3]; 2]],
        place: impl Fn(DVec3) -> DVec3,
        color: [f32; 4],
        of: Option<Ref>,
    ) -> usize {
        let mesh = Mesh::from(mesh).moved(&place);
        let edges = edges
            .iter()
            .map(|[a, b]| [to_f32(place(to_dvec(*a))), to_f32(place(to_dvec(*b)))])
            .collect();
        self.add(mesh, edges, color, of)
    }

    /// Add a box between two opposite corners, with its twelve edges.
    pub fn add_box(&mut self, a: DVec3, b: DVec3, color: [f32; 4], of: Option<Ref>) -> usize {
        self.add(Mesh::cuboid(a, b), Mesh::cuboid_edges(a, b), color, of)
    }

    /// The box round everything, or `None` for an empty scene.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut points = self
            .parts
            .iter()
            .flat_map(|p| p.mesh.positions.iter().copied().map(to_dvec))
            .filter(|p| p.is_finite());
        let first = points.next()?;
        Some(points.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p))))
    }

    /// The nearest thing of the model the ray meets: what it is, where, and the face's
    /// normal there (towards the ray's origin). Faded parts and parts of nothing are seen
    /// through.
    pub fn pick(&self, ray: &Ray) -> Option<(Ref, DVec3, DVec3)> {
        let hit = self.hit(ray, |p| p.of.is_some() && p.fade >= PICK_FADE)?;
        let of = self.parts.get(hit.part)?.of.clone()?;
        Some((of, hit.point, hit.normal))
    }

    /// The nearest hit among the parts `want` allows.
    pub fn hit(&self, ray: &Ray, want: impl Fn(&Part) -> bool) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (index, part) in self.parts.iter().enumerate() {
            if !want(part) {
                continue;
            }
            for i in 0..part.mesh.indices.len() / 3 {
                let Some(tri) = part.mesh.triangle(i) else {
                    continue;
                };
                let Some((t, normal)) = ray_triangle(ray, tri) else {
                    continue;
                };
                if best.as_ref().is_none_or(|b| t < b.distance) {
                    best = Some(Hit {
                        part: index,
                        distance: t,
                        point: ray.at(t),
                        normal,
                    });
                }
            }
        }
        best
    }
}

/// Where a ray crosses a triangle (either side): the distance along it and the triangle's
/// normal turned to face the ray's origin.
fn ray_triangle(ray: &Ray, [a, b, c]: [DVec3; 3]) -> Option<(f64, DVec3)> {
    let (e1, e2) = (b - a, c - a);
    let p = ray.dir.cross(e2);
    let det = e1.dot(p);
    let scale = e1.length() * e2.length();
    if det.is_nan() || det.abs() <= 1e-12 * scale.max(1e-300) {
        return None;
    }
    let inv = 1.0 / det;
    let s = ray.origin - a;
    let u = s.dot(p) * inv;
    let q = s.cross(e1);
    let v = ray.dir.dot(q) * inv;
    // (A hair of slack so a ray down a shared edge doesn't slip between two triangles.)
    const SLACK: f64 = 1e-9;
    if u < -SLACK || v < -SLACK || u + v > 1.0 + SLACK {
        return None;
    }
    let t = e2.dot(q) * inv;
    if t.is_nan() || t <= 1e-9 {
        return None;
    }
    let mut normal = e1.cross(e2).normalize_or_zero();
    if normal.dot(ray.dir) > 0.0 {
        normal = -normal;
    }
    Some((t, normal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rooms_model::{RoomId, WallId};

    fn down(x: f64, y: f64) -> Ray {
        Ray {
            origin: DVec3::new(x, y, 500.0),
            dir: DVec3::NEG_Z,
        }
    }

    #[test]
    fn a_cuboid_has_outward_normals_and_outward_winding() {
        let mesh = Mesh::cuboid(DVec3::new(4.0, 5.0, 6.0), DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(mesh.positions.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
        let centre = DVec3::new(2.5, 3.5, 4.5);
        for i in 0..12 {
            let [a, b, c] = mesh.triangle(i).unwrap();
            let wound = (b - a).cross(c - a).normalize();
            let stored = to_dvec(mesh.normals[mesh.indices[i * 3] as usize]);
            assert!(
                wound.dot(stored) > 0.999,
                "triangle {i} winds against its normal"
            );
            assert!(stored.dot(a - centre) > 0.0, "triangle {i} faces inward");
        }
    }

    #[test]
    fn a_cuboid_has_twelve_edges_each_along_one_axis() {
        let edges = Mesh::cuboid_edges(DVec3::ZERO, DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(edges.len(), 12);
        let mut by_axis = [0; 3];
        for [a, b] in edges {
            let d = to_dvec(b) - to_dvec(a);
            let axes: Vec<usize> = (0..3).filter(|&i| d[i].abs() > 1e-6).collect();
            assert_eq!(axes.len(), 1);
            assert!((d[axes[0]] - [1.0, 2.0, 3.0][axes[0]]).abs() < 1e-6);
            by_axis[axes[0]] += 1;
        }
        assert_eq!(by_axis, [4, 4, 4]);
    }

    #[test]
    fn pick_takes_the_nearest_part_and_gives_point_and_normal() {
        let mut scene = Scene::new();
        scene.add_box(
            DVec3::new(0.0, 0.0, -1.0),
            DVec3::new(100.0, 100.0, 0.0),
            [1.0; 4],
            Some(Ref::Room(RoomId(1))),
        );
        scene.add_box(
            DVec3::new(40.0, 40.0, 0.0),
            DVec3::new(60.0, 60.0, 30.0),
            [1.0; 4],
            Some(Ref::Wall(WallId(7))),
        );
        let (of, point, normal) = scene.pick(&down(50.0, 50.0)).unwrap();
        assert_eq!(of, Ref::Wall(WallId(7)));
        assert!((point - DVec3::new(50.0, 50.0, 30.0)).length() < 1e-6);
        assert!((normal - DVec3::Z).length() < 1e-9);

        let (of, point, _) = scene.pick(&down(10.0, 10.0)).unwrap();
        assert_eq!(of, Ref::Room(RoomId(1)));
        assert!(point.z.abs() < 1e-6);

        assert_eq!(scene.pick(&down(150.0, 50.0)), None);
        // Nothing behind the ray's origin counts.
        let up = Ray {
            origin: DVec3::new(50.0, 50.0, 500.0),
            dir: DVec3::Z,
        };
        assert_eq!(scene.pick(&up), None);
    }

    #[test]
    fn pick_from_the_side_gives_the_side_normal() {
        let mut scene = Scene::new();
        scene.add_box(
            DVec3::ZERO,
            DVec3::new(10.0, 10.0, 10.0),
            [1.0; 4],
            Some(Ref::Wall(WallId(1))),
        );
        let ray = Ray {
            origin: DVec3::new(-50.0, 5.0, 5.0),
            dir: DVec3::X,
        };
        let (_, point, normal) = scene.pick(&ray).unwrap();
        assert!((point - DVec3::new(0.0, 5.0, 5.0)).length() < 1e-9);
        assert!((normal - DVec3::NEG_X).length() < 1e-9);
        // From inside, the normal still faces the eye.
        let inside = Ray {
            origin: DVec3::new(5.0, 5.0, 5.0),
            dir: DVec3::X,
        };
        let (_, point, normal) = scene.pick(&inside).unwrap();
        assert!((point.x - 10.0).abs() < 1e-9);
        assert!((normal - DVec3::NEG_X).length() < 1e-9);
    }

    #[test]
    fn faded_and_untagged_parts_are_picked_through() {
        let mut scene = Scene::new();
        scene.add_box(
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(10.0, 10.0, 1.0),
            [1.0; 4],
            Some(Ref::Room(RoomId(1))),
        );
        let ceiling = scene.add_box(
            DVec3::new(0.0, 0.0, 90.0),
            DVec3::new(10.0, 10.0, 91.0),
            [1.0; 4],
            Some(Ref::Wall(WallId(2))),
        );
        scene.add_box(
            DVec3::new(0.0, 0.0, 95.0),
            DVec3::new(10.0, 10.0, 96.0),
            [1.0; 4],
            None,
        );
        assert_eq!(scene.pick(&down(5.0, 5.0)).unwrap().0, Ref::Wall(WallId(2)));
        scene.parts[ceiling].fade = 0.1;
        assert_eq!(scene.pick(&down(5.0, 5.0)).unwrap().0, Ref::Room(RoomId(1)));
    }

    #[test]
    fn bad_meshes_are_ignored_not_panicked_on() {
        let mut scene = Scene::new();
        scene.add(
            Mesh {
                positions: vec![[0.0; 3], [1.0, 0.0, 0.0]],
                normals: vec![],
                indices: vec![0, 1, 9, 0, 1],
            },
            vec![],
            [1.0; 4],
            Some(Ref::Wall(WallId(1))),
        );
        // A triangle squashed to a line.
        scene.add(
            Mesh {
                positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                indices: vec![0, 1, 2],
            },
            vec![],
            [1.0; 4],
            Some(Ref::Wall(WallId(2))),
        );
        assert_eq!(scene.pick(&down(0.5, 0.0)), None);
        assert!(Scene::new().bounds().is_none());
    }

    #[test]
    fn moved_turns_normals_with_the_points() {
        let mesh = Mesh::cuboid(DVec3::ZERO, DVec3::ONE);
        // A quarter turn about z, then a shift.
        let moved = mesh.moved(|p| DVec3::new(-p.y, p.x, p.z) + DVec3::new(10.0, 0.0, 0.0));
        for (n, m) in mesh.normals.iter().zip(&moved.normals) {
            let n = to_dvec(*n);
            assert!((to_dvec(*m) - DVec3::new(-n.y, n.x, n.z)).length() < 1e-6);
        }
        assert!(
            moved
                .positions
                .iter()
                .all(|p| p[0] >= 9.0 - 1e-6 && p[0] <= 10.0 + 1e-6)
        );
    }

    #[test]
    fn a_ray_meets_the_floor_plane() {
        let ray = Ray {
            origin: DVec3::new(0.0, 0.0, 10.0),
            dir: DVec3::new(1.0, 0.0, -1.0).normalize(),
        };
        assert!((ray.at_height(0.0).unwrap() - DVec3::new(10.0, 0.0, 0.0)).length() < 1e-9);
        assert_eq!(ray.at_height(20.0), None);
    }
}
