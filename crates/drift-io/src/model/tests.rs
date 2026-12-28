//! Views of models whose drawings are known, and of heaps of boxes against rays cast one by one.
//! By topic, each in a file of its own; here is what more than one of them uses.

#[path = "cut_tests.rs"]
mod cut;
#[path = "hiding_tests.rs"]
mod hiding;
#[path = "linework_tests.rs"]
mod linework;
#[path = "mesh_tests.rs"]
mod mesh;
#[path = "parts_tests.rs"]
mod parts;
#[path = "placing_tests.rs"]
mod placing;
#[path = "section_tests.rs"]
mod section;
#[path = "snap_tests.rs"]
mod snap;
#[path = "solid_tests.rs"]
mod solid;
#[path = "turn_tests.rs"]
mod turn;
#[path = "update_tests.rs"]
mod update;

use super::test_models::{boxed, holed, placed_ok, plate, shaft};
use super::*;

fn only(mesh: &Mesh, side: Side) -> Placed {
    let mut o = Options::new("m.stl");
    o.sides = BTreeSet::from([side]);
    let set = views(mesh, &o).unwrap();
    let mut v = set.views.into_iter().next().unwrap();
    // (Alone, a view is at its own cell: back to its middle.)
    let c = v.bounds.center();
    for (s, _) in &mut v.shapes {
        *s = shifted(s, -c);
    }
    v
}

fn of(v: &Placed, ink: Ink) -> Vec<Shape> {
    let of = |(s, i): &(Shape, Ink)| (*i == ink).then_some(*s);
    v.shapes.iter().filter_map(of).collect()
}

fn total(shapes: &[Shape]) -> f64 {
    shapes
        .iter()
        .map(|s| match s {
            Shape::Line { a, b } => a.distance(*b),
            _ => 0.0,
        })
        .sum()
}

fn part(bytes: &[u8]) -> Mesh {
    Mesh::read("part.stl", bytes).unwrap()
}

fn all_square() -> Options {
    let mut o = Options::new("m.stl");
    o.sides = Side::ALL.into_iter().filter(|s| !s.is_section()).collect();
    o
}
