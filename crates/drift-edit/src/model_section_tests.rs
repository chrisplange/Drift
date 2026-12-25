//! What sections of 3D models hatch, measured on the drawing they make: a hatch is of the area
//! its curves close, so only an editor can say how large it is.
//!
//! Those marked #884 are of solids that overlap or touch, which come out wrong today: a loop
//! within another is taken for a hole, two that share a corner are walked as one, and a line
//! with another loop's corner on it isn't broken there.

use std::f64::consts::PI;

use drift_core::{DVec2, DVec3, Document, Shape};
use drift_io::model::test_models::{boxed, placed_ok, plate, shaft, together};
use drift_io::model::{Ink, Mesh, Options, Side, ViewSet, add_to_document, views};

use crate::editor::Editor;

const V: fn(f64, f64, f64) -> DVec3 = DVec3::new;

fn cut(mesh: &Mesh, side: Side) -> ViewSet {
    let mut o = Options::new("m.stl");
    o.sides = [side].into();
    views(mesh, &o).unwrap()
}

/// How many curves of a kind it draws.
fn count(set: &ViewSet, ink: Ink) -> usize {
    let shapes = set.views.iter().flat_map(|v| &v.shapes);
    shapes.filter(|(_, i)| *i == ink).count()
}

/// The hatches cover these areas, the smallest first, one hatch each, and every curve of the
/// views is in the drawing once.
#[track_caller]
fn hatches(set: &ViewSet, areas: &[f64]) {
    let mut doc = Document::new();
    doc.begin();
    add_to_document(&mut doc, set, DVec2::ZERO, 1.0);
    doc.commit("Import");
    let shapes = Editor::new(doc).fill_shapes();
    assert!(shapes.values().all(|s| !s.lost));
    let mut found: Vec<f64> = shapes.values().map(|s| s.region.area).collect();
    found.sort_by(f64::total_cmp);
    let same = found.iter().zip(areas).all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(
        found.len() == areas.len() && same,
        "{found:?}, not {areas:?}"
    );
    placed_ok(set);
}

/// A rod up through the middle of [`plate`], as wide as its hole and in step with it.
fn rod() -> Mesh {
    shaft(&[(-10.0, 15.0)], 30.0, 64)
}

/// [`plate`] with all its faces wound the wrong way, as a mirrored part's are.
fn inside_out() -> Mesh {
    let mut m = plate();
    for t in &mut m.triangles {
        t.swap(1, 2);
    }
    m
}

#[test]
#[ignore = "#884: a rod through a plate with no hole comes out as a blank hole"]
fn a_rod_through_an_unbored_plate_is_hatched_and_so_is_the_plate() {
    let whole = boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    let m = together(&[whole, rod()]);
    let set = cut(&m, Side::SectionFront);
    assert_eq!(count(&set, Ink::Cut), 8);
    hatches(&set, &[1200.0, 2000.0]);
    let round = 225.0 * PI;
    hatches(&cut(&m, Side::SectionPlan), &[round, 6000.0 - round]);
}

#[test]
#[ignore = "#884: the loops of two boxes that share a corner are walked as one"]
fn boxes_flush_at_a_corner_are_each_hatched_whole() {
    // (As tall as each other, so the edge they share is one edge, and the cut has one point there.)
    let from_corner = |x: f64, y: f64| boxed(DVec3::ZERO, V(x, y, 10.0));
    let within = together(&[from_corner(20.0, 20.0), from_corner(10.0, 10.0)]);
    hatches(&cut(&within, Side::SectionPlan), &[100.0, 400.0]);
    let crossing = together(&[from_corner(30.0, 10.0), from_corner(5.0, 40.0)]);
    hatches(&cut(&crossing, Side::SectionPlan), &[200.0, 300.0]);
}

#[test]
#[ignore = "#884: the loops of two boxes that share a side are walked as one"]
fn equal_boxes_on_and_beside_each_other_are_two_pieces() {
    let first = boxed(DVec3::ZERO, DVec3::splat(20.0));
    for (by, side) in [
        (DVec3::Z, Side::SectionFront),
        (DVec3::X, Side::SectionFront),
        (DVec3::X, Side::SectionPlan),
    ] {
        let second = first.clone().mapped(|v| v + by * 20.0);
        let set = cut(&together(&[first.clone(), second]), side);
        hatches(&set, &[400.0, 400.0]);
    }
}

#[test]
#[ignore = "#884: the top of a box isn't broken where a smaller one stands on it"]
fn a_small_box_on_a_big_one_breaks_the_line_it_stands_on() {
    let big = boxed(DVec3::ZERO, DVec3::splat(20.0));
    let small = boxed(V(5.0, 5.0, 20.0), V(15.0, 15.0, 30.0));
    let set = cut(&together(&[big, small]), Side::SectionFront);
    // The big one's bottom and two sides; its top in three, the middle one the small one's
    // bottom as well; and the small one's other three sides.
    assert_eq!(count(&set, Ink::Cut), 9);
    hatches(&set, &[100.0, 400.0]);
}

#[test]
#[ignore = "#884: a rod in the hole of a plate wound inside out comes out as another hole"]
fn a_plate_wound_inside_out_with_a_rod_through_it_is_hatched_solid() {
    let set = cut(&together(&[inside_out(), rod()]), Side::SectionPlan);
    let round = 225.0 * PI;
    hatches(&set, &[round, 6000.0 - round]);
}

#[test]
#[ignore = "#884: the sides of a hole aren't broken where the peg in it comes out"]
fn a_peg_in_its_hole_breaks_the_lines_it_shares_with_the_plate() {
    for plate in [plate(), inside_out()] {
        let set = cut(&together(&[plate, rod()]), Side::SectionFront);
        // The peg's ends and its sides, each side in three, the middle one the hole's as well;
        // and the other three sides of the plate to each side of it.
        assert_eq!(count(&set, Ink::Cut), 14);
        hatches(&set, &[700.0, 700.0, 1200.0]);
    }
}

#[test]
fn a_plate_wound_inside_out_keeps_its_hole_blank() {
    let set = cut(&inside_out(), Side::SectionPlan);
    hatches(&set, &[6000.0 - 225.0 * PI]);
    hatches(&cut(&inside_out(), Side::SectionFront), &[700.0, 700.0]);
}

#[test]
fn a_peg_in_step_with_its_hole_is_one_circle() {
    let set = cut(&together(&[plate(), rod()]), Side::SectionPlan);
    let round = |(s, _): &&(Shape, Ink)| matches!(s, Shape::Circle { radius, .. } if (radius - 15.0).abs() < 1e-6);
    let shapes = &set.views[0].shapes;
    assert_eq!(shapes.iter().filter(round).count(), 1, "{shapes:?}");
    assert_eq!(shapes.len(), 5, "{shapes:?}");
    placed_ok(&set);
}

#[test]
fn a_face_wound_the_wrong_way_hides_nothing_beside_it() {
    for x in [0.0, 20.0] {
        let mut m = boxed(DVec3::ZERO, DVec3::splat(20.0));
        let at = m.vertices.clone();
        let mut turned = 0;
        for t in &mut m.triangles {
            if t.iter().all(|i| at[*i as usize].x == x) {
                t.swap(1, 2);
                turned += 1;
            }
        }
        assert_eq!(turned, 2);
        // Behind the cut, off to the left.
        let beside = boxed(V(-40.0, 15.0, 5.0), V(-30.0, 20.0, 15.0));
        let set = cut(&together(&[m, beside]), Side::SectionFront);
        assert_eq!(count(&set, Ink::Cut), 4, "the side at {x}");
        assert_eq!(count(&set, Ink::Visible), 4, "the side at {x}");
        placed_ok(&set);
    }
}
