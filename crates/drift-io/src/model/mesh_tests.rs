//! Reading OBJ and STL files.

use std::f64::consts::TAU;

use super::*;

#[test]
fn stl_text_and_binary_and_obj_read_the_same() {
    let m = plate();
    let mut binary = vec![0; 80];
    binary.extend((m.triangles.len() as u32).to_le_bytes());
    let mut text = String::from("solid plate\n");
    for t in &m.triangles {
        binary.extend([0; 12]);
        text.push_str("facet normal 0 0 0\nouter loop\n");
        for i in t {
            let v = m.vertices[*i as usize];
            text.push_str(&format!("vertex {} {} {}\n", v.x, v.y, v.z));
            for x in v.to_array() {
                binary.extend((x as f32).to_le_bytes());
            }
        }
        binary.extend([0; 2]);
        text.push_str("endloop\nendfacet\n");
    }
    let mut obj = String::new();
    for v in &m.vertices {
        obj.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
    }
    for [a, b, c] in &m.triangles {
        obj.push_str(&format!("f {}/1/1 {}//2 {}\n", a + 1, b + 1, c + 1));
    }
    for (name, bytes) in [
        ("a.stl", binary),
        ("a.STL", text.into_bytes()),
        ("a.obj", obj.into_bytes()),
    ] {
        let read = Mesh::read(name, &bytes).unwrap();
        assert_eq!(read.vertices.len(), m.vertices.len(), "{name}");
        assert_eq!(read.triangles.len(), m.triangles.len(), "{name}");
        assert_eq!(only(&read, Side::Top).shapes.len(), 5, "{name}");
    }
}

#[test]
fn a_hollow_obj_face_is_covered_no_further_than_it_goes() {
    // An L, its faces one polygon each, as modellers write them.
    let l = [(0, 0), (40, 0), (40, 10), (10, 10), (10, 30), (0, 30)];
    let mut obj = String::new();
    for z in [0, 5] {
        for (x, y) in l {
            obj.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    obj.push_str("f 6 5 4 3 2 1\nf 7 8 9 10 11 12\n");
    for i in 0..6 {
        let j = (i + 1) % 6;
        obj.push_str(&format!("f {} {} {} {}\n", i + 1, j + 1, j + 7, i + 7));
    }
    let m = Mesh::read("l.obj", obj.as_bytes()).unwrap();
    assert_eq!(m.triangles.len(), 4 + 4 + 12);
    let v = only(&m, Side::Top);
    assert_eq!(v.shapes.len(), 6, "{:?}", v.shapes);
    assert!((total(&of(&v, Ink::Visible)) - 140.0).abs() < 1e-9);
}

#[test]
fn files_that_are_not_models_are_refused() {
    for (name, bytes) in [
        ("a.stl", &b""[..]),
        ("a.stl", b"not a model"),
        ("a.stl", b"solid x\nfacet\nvertex 1 2\nendfacet\n"),
        ("a.stl", &[0xff; 90]),
        ("a.obj", b"v 0 0 0\nf 1 2 3\n"),
        ("a.obj", b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf -9 1 2\n"),
        ("a.obj", b"v nan 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"),
        ("a.obj", b"v 0 0\n"),
        ("a.obj", b""),
    ] {
        assert!(Mesh::read(name, bytes).is_err(), "{name} {bytes:?}");
    }
}

#[test]
fn stl_and_obj_read_whatever_their_writers_habits() {
    let text = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\n\
                vertex 0 1e1 0\nendloop\nendfacet\nendsolid x\n";
    let count = |name: &str, bytes: &[u8]| Mesh::read(name, bytes).map(|m| m.triangles.len());
    for t in [
        text.to_owned(),
        text.to_uppercase(),
        text.replace("solid x", "Solid x"),
        format!("\u{feff}{text}"),
        text.replace('\n', "\r\n"),
    ] {
        assert_eq!(count("a.stl", t.as_bytes()), Ok(1), "{t:?}");
    }
    // Cut off partway through a facet.
    let two = text.replace("endsolid x\n", "facet normal 0 0 1\nouter loop\nvertex 5 5");
    assert!(
        count("a.stl", two.as_bytes())
            .unwrap_err()
            .contains("cut short")
    );
    // Binary: with more after its triangles, whatever its header says; and cut short.
    let mut binary = b"solid made by a program".to_vec();
    binary.resize(80, b' ');
    binary.extend(1u32.to_le_bytes());
    binary.extend([0; 12]);
    for x in [0.0f32, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0] {
        binary.extend(x.to_le_bytes());
    }
    binary.extend([0; 2]);
    assert_eq!(count("a.stl", &binary), Ok(1));
    assert!(
        count("a.stl", &binary[..120])
            .unwrap_err()
            .contains("cut short")
    );
    binary.extend([0; 10]);
    assert_eq!(count("a.stl", &binary), Ok(1));
    let obj = "\u{feff}v 0 0 0\nv 10 0 0 # a corner\nv 0 10 0\nf 1 2 3 # the side\n";
    assert_eq!(count("a.obj", obj.as_bytes()), Ok(1));
}

#[test]
fn faces_of_many_sides_are_covered_exactly() {
    let area = |face: &[DVec2]| {
        let mut obj = String::new();
        let mut line = String::from("f");
        for (i, p) in face.iter().enumerate() {
            obj.push_str(&format!("v {} {} 0\n", p.x, p.y));
            line.push_str(&format!(" {}", i + 1));
        }
        let m = Mesh::read("a.obj", (obj + &line).as_bytes()).unwrap();
        let area = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.vertices[i as usize].truncate());
            (b - a).perp_dot(c - a) * 0.5
        };
        assert!(m.triangles.iter().all(|t| area(t) > -1e-9));
        m.triangles.iter().map(area).sum::<f64>()
    };
    for n in [4, 5, 7, 64, 255, 1000] {
        let ring =
            |r: f64| (0..n).map(move |i| DVec2::from_angle(TAU * f64::from(i) / f64::from(n)) * r);
        let whole = 50.0 * f64::from(n) * (TAU / f64::from(n)).sin();
        assert!(
            (area(&ring(10.0).collect::<Vec<_>>()) - whole).abs() < 1e-6,
            "{n}"
        );
    }
    // Points along straight sides, and a star.
    let mut square = Vec::new();
    for (a, b) in [
        ((0, 0), (9, 0)),
        ((9, 0), (9, 9)),
        ((9, 9), (0, 9)),
        ((0, 9), (0, 0)),
    ] {
        let at = |p: (i32, i32)| DVec2::new(p.0.into(), p.1.into());
        square.extend((0..9).map(|i| at(a).lerp(at(b), f64::from(i) / 9.0)));
    }
    assert!((area(&square) - 81.0).abs() < 1e-6);
    let star: Vec<DVec2> = (0..100)
        .map(|i| {
            DVec2::from_angle(TAU * f64::from(i) / 100.0) * if i % 2 == 0 { 10.0 } else { 6.0 }
        })
        .collect();
    let whole = 50.0 * 60.0 * (TAU / 100.0).sin();
    assert!((area(&star) - whole).abs() < 1e-6);
}
