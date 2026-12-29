//! Made-up models whose drawings are known, and a check that a set of views comes into a drawing
//! whole. Test-only: compiled for drift-io's tests and, through the `test-support` feature, for
//! drift-edit's (which measure what sections hatch).

use std::f64::consts::TAU;

use drift_core::{DVec2, DVec3, Document};

use super::{
    CUT_LAYER, HATCH_LAYER, HIDDEN_LAYER, Ink, Mesh, Model, VISIBLE_LAYER, ViewSet, add_to_document,
};

/// `set` in a drawing of its own, which has it as it is: as many curves as the set draws in each
/// ink, on the layer of that ink, and no curves besides. (The points curves end on and turn
/// about are entities too, and don't count.) The hatch layer holds the hatches, one to each piece
/// a section cuts, and nothing else: a curve there is a side of a piece that isn't one of the
/// cut's own lines, so the importer drew it again.
#[track_caller]
pub fn placed_ok(set: &ViewSet) -> Document {
    let mut doc = Document::new();
    doc.begin();
    let added = add_to_document(&mut doc, set, DVec2::ZERO, 1.0);
    doc.commit("Import");
    let layer = |name: &str| doc.layers().find(|(_, l)| l.name == name).map(|(id, _)| id);
    let hatch = layer(HATCH_LAYER);
    let on_hatch = doc.iter().filter(|(_, e)| Some(e.layer) == hatch).count();
    assert_eq!(on_hatch, 0, "curves on the hatch layer");
    let curves = || doc.iter().filter(|(_, e)| !e.kind.is_point());
    for (ink, name) in [
        (Ink::Visible, VISIBLE_LAYER),
        (Ink::Hidden, HIDDEN_LAYER),
        (Ink::Cut, CUT_LAYER),
    ] {
        let drawn = set.views.iter().flat_map(|v| &v.shapes);
        let drawn = drawn.filter(|(_, i)| *i == ink).count();
        let on = layer(name);
        let placed = curves().filter(|(_, e)| Some(e.layer) == on).count();
        assert_eq!(placed, drawn, "curves on {name}");
    }
    assert_eq!(added.report.curves, set.curve_count());
    assert_eq!(curves().count(), set.curve_count());
    assert_eq!(added.report.skipped.len(), 0, "{:?}", added.report.skipped);
    let hatches = doc.fills().filter(|(_, f)| Some(f.layer) == hatch).count();
    let pieces: usize = set.views.iter().map(|v| v.cut.len()).sum();
    assert_eq!((hatches, doc.fills().count()), (pieces, pieces));
    doc
}

/// A closed prism: `outer` round a hole `inner` (as many points, facing), from z 0 to `t`.
pub fn holed(outer: &[DVec2], inner: &[DVec2], t: f64) -> Mesh {
    let n = outer.len() as u32;
    let mut mesh = Mesh::default();
    for z in [0.0, t] {
        for ring in [outer, inner] {
            mesh.vertices.extend(ring.iter().map(|p| p.extend(z)));
        }
    }
    let mut quad = |a: u32, b: u32, c: u32, d: u32| {
        mesh.triangles.extend([[a, b, c], [a, c, d]]);
    };
    for i in 0..n {
        let j = (i + 1) % n;
        let (o, h, up) = (0, n, 2 * n);
        quad(o + i, h + i, h + j, o + j);
        quad(up + o + i, up + o + j, up + h + j, up + h + i);
        quad(o + i, o + j, up + o + j, up + o + i);
        quad(h + j, h + i, up + h + i, up + h + j);
    }
    mesh
}

/// A 100 × 60 × 20 plate with a hole of radius 15 through its middle.
pub fn plate() -> Mesh {
    let n = 64;
    let turn = |i: usize| DVec2::from_angle(TAU * i as f64 / n as f64);
    let mut outer: Vec<DVec2> = (0..n)
        .map(|i| {
            let d = turn(i);
            d * (50.0 / d.x.abs().max(1e-9)).min(30.0 / d.y.abs().max(1e-9))
        })
        .collect();
    for corner in [(1, 1), (-1, 1), (-1, -1), (1, -1)] {
        let c = DVec2::new(50.0 * f64::from(corner.0), 30.0 * f64::from(corner.1));
        let near = (0..n)
            .min_by(|a, b| outer[*a].distance(c).total_cmp(&outer[*b].distance(c)))
            .unwrap();
        outer[near] = c;
    }
    let inner: Vec<DVec2> = (0..n).map(|i| turn(i) * 15.0).collect();
    holed(&outer, &inner, 20.0)
}

/// A closed box, the corners `lo` and `hi`.
pub fn boxed(lo: DVec3, hi: DVec3) -> Mesh {
    let mut m = Mesh::default();
    for i in 0..8 {
        let pick = |bit: i32, a: f64, b: f64| if i & bit == 0 { a } else { b };
        m.vertices.push(DVec3::new(
            pick(1, lo.x, hi.x),
            pick(2, lo.y, hi.y),
            pick(4, lo.z, hi.z),
        ));
    }
    for [a, b, c, d] in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        m.triangles.extend([[a, b, c], [a, c, d]]);
    }
    m
}

/// A turned shaft: each radius from its height up to the next one's, the last to the top.
pub fn shaft(steps: &[(f64, f64)], top: f64, n: u32) -> Mesh {
    let mut rings = vec![(0.0, steps[0].1)];
    for (i, (from, r)) in steps.iter().enumerate() {
        rings.push((*from, *r));
        rings.push((steps.get(i + 1).map_or(top, |s| s.0), *r));
    }
    rings.push((0.0, top));
    let mut m = Mesh::default();
    for (i, ring) in rings.iter().enumerate() {
        let (z, r) = match i {
            0 => (steps[0].0, 0.0),
            _ if i + 1 == rings.len() => (top, 0.0),
            _ => *ring,
        };
        for k in 0..n {
            let p = DVec2::from_angle(TAU * f64::from(k) / f64::from(n)) * r;
            m.vertices.push(p.extend(z));
        }
    }
    for i in 0..rings.len() as u32 - 1 {
        for k in 0..n {
            let j = (k + 1) % n;
            let (a, b, c, d) = (i * n + k, i * n + j, i * n + n + j, i * n + n + k);
            m.triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    m.welded()
}

/// Parts in one mesh as a file would have them: where they share a corner, one vertex.
pub fn together(parts: &[Mesh]) -> Mesh {
    let mut all = Mesh::default();
    for part in parts {
        let first = all.vertices.len() as u32;
        all.vertices.extend(&part.vertices);
        all.triangles
            .extend(part.triangles.iter().map(|t| t.map(|i| i + first)));
    }
    all.welded()
}

/// Parts, each with its name and its material's, by way of an OBJ file of them.
pub fn obj(parts: &[(&str, &str, Mesh)]) -> Model {
    Model::read("parts.obj", obj_text(parts).as_bytes()).unwrap()
}

/// The OBJ file of them, as Blender writes it.
pub fn obj_text(parts: &[(&str, &str, Mesh)]) -> String {
    let mut text = String::new();
    let mut first = 1;
    for (name, material, mesh) in parts {
        text.push_str(&format!("o {name}\n"));
        for v in &mesh.vertices {
            text.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
        }
        text.push_str(&format!("usemtl {material}\n"));
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| i + first);
            text.push_str(&format!("f {a} {b} {c}\n"));
        }
        first += mesh.vertices.len() as u32;
    }
    text
}
