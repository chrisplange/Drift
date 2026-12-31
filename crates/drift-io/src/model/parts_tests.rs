//! Models of several parts and materials: what an OBJ file says of them, leaving some out, and
//! what each is hatched with.

use std::f64::consts::PI;

use super::super::test_models::obj;
use super::*;

const V: fn(f64, f64, f64) -> DVec3 = DVec3::new;

/// A house without its end walls: a slab, two walls standing on it and a flat roof over them.
fn house() -> Model {
    let wall = |x: f64| boxed(V(x, 0.0, 10.0), V(x + 10.0, 40.0, 40.0));
    obj(&[
        ("Slab", "Concrete", boxed(DVec3::ZERO, V(100.0, 40.0, 10.0))),
        ("Wall left", "Brick", wall(5.0)),
        ("Wall right", "Brick", wall(85.0)),
        (
            "Roof",
            "Tile",
            boxed(V(-10.0, -5.0, 40.0), V(110.0, 45.0, 50.0)),
        ),
    ])
}

fn with(sides: &[Side]) -> Options {
    let mut o = Options::new("m.obj");
    o.turn = Turn::NONE;
    o.sides = sides.iter().copied().collect();
    o
}

fn view(set: &ViewSet, side: Side) -> &Placed {
    set.views.iter().find(|v| v.side == side).unwrap()
}

#[test]
fn an_obj_files_objects_and_materials_are_kept() {
    let m = house();
    assert_eq!(m.parts, ["Slab", "Wall left", "Wall right", "Roof"]);
    assert_eq!(m.materials, ["Concrete", "Brick", "Tile"]);
    assert_eq!(m.mesh.triangles.len(), 48);
    // Names as other programs may write them, and parts with nothing in them.
    let read = |text: &str| {
        let corners = "v 0 0 0\nv 9 0 0\nv 0 9 0\nv 0 0 9\n";
        let m = Model::read("a.obj", format!("{corners}{text}").as_bytes()).unwrap();
        (
            m.parts.join("|"),
            m.materials.join("|"),
            m.mesh.triangles.len(),
        )
    };
    let f = "f 1 2 3\n";
    let named = |parts: &str, materials: &str, n: usize| (parts.into(), materials.into(), n);
    assert_eq!(read(f), named("", "", 1));
    assert_eq!(
        read(&format!(
            "o  Bolt #3 M8 # a comment\r\nusemtl Steel\tA2\r\n{f}"
        )),
        named("Bolt #3 M8", "Steel\tA2".replace('\t', "").as_str(), 1)
    );
    // Faces before the first name are a part without one; one of nothing isn't a part.
    assert_eq!(
        read(&format!(
            "{f}o Empty\no Lid\nf 1 2 4\nf 1 1 2\no Flat\nf 1 1 2\n"
        )),
        named("|Lid", "", 2)
    );
    // Two of one name are one, and a material goes on from object to object.
    assert_eq!(
        read(&format!("usemtl A\no X\n{f}o Y\nf 1 2 4\no X\nf 1 3 4\n")),
        named("X|Y", "A", 3)
    );
    // But not in a file from Blender, which names each object's own, and nothing for the roof.
    let blender = |head: &str| {
        let corners = "v 0 0 0\nv 9 0 0\nv 0 9 0\nv 0 0 9\n";
        let text = format!("{head}{corners}o Wall\ns 0\nusemtl Brick\n{f}o Roof\ns 0\nf 1 2 4\n");
        let m = Model::read("a.obj", text.as_bytes()).unwrap();
        let roof = m.without(&BTreeSet::from(["Wall".to_owned()]));
        roof.materials_shown().count()
    };
    assert_eq!((blender("# Blender 5.3.1\n"), blender("# Other\n")), (0, 1));
    // Groups, where there are no objects; where there are, they are parts of those.
    assert_eq!(
        read(&format!("g X\n{f}g Y Z\nf 1 2 4\n")),
        named("X|Y Z", "", 2)
    );
    assert_eq!(
        read(&format!("o M\ng X\n{f}g Y\nf 1 2 4\n")),
        named("M", "", 2)
    );
}

#[test]
fn hostile_names_are_cut_short_and_gathered() {
    let mut text = String::from("v 0 0 0\nv 9 0 0\nv 0 9 0\n");
    for i in 0..20_000 {
        text.push_str(&format!("o part {i}\nusemtl m{i}\nf 1 2 3\n"));
    }
    let long = "x".repeat(1 << 20);
    text.push_str(&format!("o {long}\u{7}\nf 1 2 3\n"));
    let m = Model::read("a.obj", text.as_bytes()).unwrap();
    assert_eq!((m.parts.len(), m.materials.len()), (5_000, 5_001));
    assert_eq!(m.parts[4_998], "part 4998");
    let m = Model::read(
        "a.obj",
        format!("v 0 0 0\nv 9 0 0\nv 0 9 0\no {long}\nf 1 2 3").as_bytes(),
    );
    assert_eq!(m.unwrap().parts[0].len(), 200);
    let bytes = b"v 0 0 0\nv 9 0 0\nv 0 9 0\no \xff\xfe\x01\nusemtl\ng\nf 1 2 3\no";
    assert!(Model::read("a.obj", bytes).unwrap().materials.is_empty());
}

#[test]
fn a_part_left_out_takes_its_lines_and_shows_what_it_hid() {
    let m = house();
    let mut o = with(&[Side::Top, Side::Front, Side::SectionFront]);
    let all = m.views(&o).unwrap();
    placed_ok(&all);
    // From above the roof is all there is to see.
    assert_eq!(of(view(&all, Side::Top), Ink::Visible).len(), 4);
    assert_eq!(view(&all, Side::SectionFront).cut.len(), 4);
    o.left_out.insert("Roof".into());
    let open = m.views(&o).unwrap();
    placed_ok(&open);
    let top = of(view(&open, Side::Top), Ink::Visible);
    // The slab's outline (in 3 along each wall end), and both walls.
    assert!((total(&top) - 2.0 * (100.0 + 40.0) - 4.0 * 40.0).abs() < 1e-9);
    assert_eq!(view(&open, Side::SectionFront).cut.len(), 3);
    // Nothing moves, and the model is no smaller.
    assert_eq!(open.size, all.size);
    for (a, b) in all.views.iter().zip(&open.views) {
        assert_eq!(a.bounds, b.bounds);
    }
    let slab = |set: &ViewSet| {
        let front = view(set, Side::Front);
        let at = front.bounds.min + DVec2::new(10.0, 0.0);
        let foot = |s: &Shape| matches!(s, Shape::Line { a, b } if a.distance(at) < 1e-9 || b.distance(at) < 1e-9);
        of(front, Ink::Visible).iter().any(foot)
    };
    assert!(slab(&all) && slab(&open), "the slab is where it was");
    // One the file hasn't changes nothing, and all of them leaves nothing.
    o.left_out = BTreeSet::from(["Chimney".to_owned()]);
    assert_eq!(m.views(&o).unwrap(), all);
    o.left_out = m.parts.iter().cloned().collect();
    let none = m.views(&o).unwrap();
    assert_eq!((none.curve_count(), none.size), (0, all.size));
}

/// The solids it is cut as are found once, wherever it is cut, and again when others are shown.
#[test]
fn solids_are_kept_while_the_same_parts_are_shown() {
    let m = house();
    let mut o = with(&[Side::SectionFront, Side::SectionPlan]);
    let solids = |o: &Options| m.solids(&m.without(&o.left_out), &o.left_out);
    m.views(&o).unwrap();
    let all = solids(&o);
    for (cut, left_out) in [
        (0.3, None),
        (0.3, Some("Slab")),
        (0.6, Some("Slab")),
        (0.6, None),
    ] {
        o.cuts = o.sides.iter().map(|side| (*side, cut)).collect();
        o.left_out = left_out.map(str::to_owned).into_iter().collect();
        // As a model just read draws it.
        assert_eq!(m.views(&o).unwrap(), house().views(&o).unwrap());
        assert!(std::sync::Arc::ptr_eq(&solids(&o), &solids(&o)));
        if cut == 0.3 && left_out.is_none() {
            assert!(std::sync::Arc::ptr_eq(&solids(&o), &all));
        }
    }
}

#[test]
fn each_part_is_hatched_as_its_material() {
    let m = house();
    let mut o = with(&[Side::SectionFront]);
    let named = |set: &ViewSet| -> Vec<String> {
        let hatches = view(set, Side::SectionFront).hatches.iter();
        hatches.map(|h| h.pattern.clone()).collect()
    };
    assert_eq!(named(&m.views(&o).unwrap()), ["ANSI31"; 4]);
    o.hatches.insert("Brick".into(), Hatch::new("BRICK"));
    let earth = Hatch {
        angle: 30.0,
        ..Hatch::new("EARTH")
    };
    o.hatches.insert("Concrete".into(), earth.clone());
    // (Of a material this model hasn't.)
    o.hatches.insert("Steel".into(), Hatch::new("ANSI32"));
    let set = m.views(&o).unwrap();
    assert_eq!(named(&set), ["EARTH", "BRICK", "BRICK", "ANSI31"]);
    // And so they are in the drawing.
    let doc = placed_ok(&set);
    let kinds: Vec<FillKind> = doc.fills().map(|(_, f)| f.kind.clone()).collect();
    assert_eq!(kinds[0], FillKind::Hatch(earth));
    assert_eq!(kinds[1], kinds[2]);
    assert_eq!(kinds[3], FillKind::Hatch(usual_hatch()));
    // The slab and the roof, each with the side the walls are on in five, and the walls' own
    // sides.
    let cut = of(view(&set, Side::SectionFront), Ink::Cut);
    assert_eq!(cut.len(), 8 + 8 + 4, "{cut:?}");
}

#[test]
fn a_painted_solid_is_hatched_as_most_of_its_outline() {
    // One object, its top of another material.
    let mut text = String::new();
    let b = boxed(DVec3::ZERO, V(40.0, 40.0, 10.0));
    for v in &b.vertices {
        text.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
    }
    for t in &b.triangles {
        let top = t.iter().all(|i| b.vertices[*i as usize].z == 10.0);
        let [x, y, z] = t.map(|i| i + 1);
        let paint = if top { "Paint" } else { "Wood" };
        text.push_str(&format!("usemtl {paint}\nf {x} {y} {z}\n"));
    }
    let m = Model::read("a.obj", text.as_bytes()).unwrap();
    let mut o = with(&[Side::SectionFront]);
    o.hatches.insert("Wood".into(), Hatch::new("WOOD"));
    o.hatches.insert("Paint".into(), Hatch::new("DOTS"));
    let set = m.views(&o).unwrap();
    let cut = view(&set, Side::SectionFront);
    assert_eq!(
        (cut.cut.len(), cut.hatches[0].pattern.as_str()),
        (1, "WOOD")
    );
}

/// Some programs name each face of a solid a group.
#[test]
fn a_solid_in_groups_is_cut_whole() {
    let b = plate();
    let mut text = String::new();
    for v in &b.vertices {
        text.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
    }
    for (i, t) in b.triangles.iter().enumerate() {
        let [x, y, z] = t.map(|i| i + 1);
        text.push_str(&format!("g side {}\nf {x} {y} {z}\n", i % 7));
    }
    let m = Model::read("a.obj", text.as_bytes()).unwrap();
    assert_eq!(m.parts.len(), 7);
    let o = with(&Side::ALL);
    assert_eq!(m.views(&o).unwrap(), views(&m.mesh, &o).unwrap());
}

#[test]
fn a_file_of_one_part_draws_as_its_mesh_does() {
    let m = obj(&[("Plate", "Steel", plate())]);
    let o = with(&Side::ALL);
    assert_eq!(m.views(&o).unwrap(), views(&m.mesh, &o).unwrap());
    let bracket = include_bytes!("../testdata/bracket.stl");
    let m = Model::read("bracket.stl", bracket).unwrap();
    assert_eq!((m.parts.len(), m.materials.len()), (1, 0));
    assert_eq!(m.views(&o).unwrap(), views(&m.mesh, &o).unwrap());
}

#[test]
fn round_sides_two_parts_share_are_broken_where_one_ends() {
    // A half ring round a rod: from above, half the rod's circle is the ring's as well.
    let rod = shaft(&[(0.0, 10.0)], 20.0, 64);
    let turn = |i: u32| DVec2::from_angle(PI * f64::from(i) / 32.0);
    let mut outline: Vec<DVec2> = (0..=32).map(|i| turn(i) * 20.0).collect();
    outline.extend((0..=32).rev().map(|i| turn(i) * 10.0));
    let mut ring = String::new();
    let n = outline.len();
    for z in [0.0, 20.0] {
        for p in &outline {
            ring.push_str(&format!("v {} {} {z}\n", p.x, p.y));
        }
    }
    let list = |from: &mut dyn Iterator<Item = usize>| {
        from.map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    ring.push_str(&format!(
        "f {}\nf {}\n",
        list(&mut (0..n).rev()),
        list(&mut (n..2 * n))
    ));
    for i in 0..n {
        let j = (i + 1) % n;
        ring.push_str(&format!(
            "f {}\n",
            list(&mut [i, j, j + n, i + n].into_iter())
        ));
    }
    let ring = Mesh::read("ring.obj", ring.as_bytes()).unwrap();
    let m = obj(&[("Rod", "Steel", rod), ("Ring", "Brass", ring)]);
    let set = m.views(&with(&[Side::SectionPlan])).unwrap();
    placed_ok(&set);
    let v = view(&set, Side::SectionPlan);
    assert_eq!(v.cut.len(), 2);
    // Both halves of the rod, the ring's outside and its two ends.
    let cut = of(v, Ink::Cut);
    assert_eq!(cut.len(), 5, "{cut:?}");
}
