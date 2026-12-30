//! What sections of 3D models hatch, measured on the drawing they make: a hatch is of the area
//! its curves close, so only an editor can say how large it is.
//!
//! Most are of solids that overlap or touch in a file that says nothing of its parts (#884): each
//! is cut by itself, and hatched whole.

use std::f64::consts::PI;

use drift_core::{DVec2, DVec3, Document, Hatch, Shape, polygon};
use drift_io::model::test_models::{boxed, holed, obj, placed_ok, plate, shaft, together};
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
    turned(plate())
}

/// `m` with every triangle the other way round.
fn turned(mut m: Mesh) -> Mesh {
    for t in &mut m.triangles {
        t.swap(1, 2);
    }
    m
}

/// Made-up numbers below the one asked for, the same ones each time.
fn random(mut seed: u64) -> impl FnMut(u64) -> u64 {
    move |n| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    }
}

/// A pipe on end, 20 long.
fn pipe(outer: f64, inner: f64) -> Mesh {
    let ring = |r: f64| -> Vec<DVec2> {
        let turn = |i: u32| DVec2::from_angle(2.0 * PI * f64::from(i) / 64.0);
        (0..64).map(|i| turn(i) * r).collect()
    };
    holed(&ring(outer), &ring(inner), 20.0)
}

#[test]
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
fn boxes_flush_at_a_corner_are_each_hatched_whole() {
    // (As tall as each other, so the edge they share is one edge, and the cut has one point there.)
    let from_corner = |x: f64, y: f64| boxed(DVec3::ZERO, V(x, y, 10.0));
    let within = together(&[from_corner(20.0, 20.0), from_corner(10.0, 10.0)]);
    hatches(&cut(&within, Side::SectionPlan), &[100.0, 400.0]);
    let crossing = together(&[from_corner(30.0, 10.0), from_corner(5.0, 40.0)]);
    hatches(&cut(&crossing, Side::SectionPlan), &[200.0, 300.0]);
}

#[test]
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
fn a_plate_wound_inside_out_with_a_rod_through_it_is_hatched_solid() {
    let set = cut(&together(&[inside_out(), rod()]), Side::SectionPlan);
    let round = 225.0 * PI;
    hatches(&set, &[round, 6000.0 - round]);
}

#[test]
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

#[test]
fn a_void_stays_blank_and_what_is_in_it_does_not() {
    let cube = |from: f64, to: f64| boxed(DVec3::splat(from), DVec3::splat(to));
    let hollow = together(&[cube(0.0, 30.0), turned(cube(10.0, 20.0))]);
    let filled = together(&[hollow.clone(), cube(12.0, 16.0), cube(14.0, 18.0)]);
    for side in [Side::SectionFront, Side::SectionPlan] {
        for m in [hollow.clone(), turned(hollow.clone())] {
            hatches(&cut(&m, side), &[800.0]);
        }
        // Two that overlap, in the void.
        hatches(&cut(&filled, side), &[16.0, 16.0, 800.0]);
        // Wound the same way, the inner one is another solid.
        let core = together(&[cube(0.0, 30.0), cube(10.0, 20.0)]);
        hatches(&cut(&core, side), &[100.0, 800.0]);
    }
}

#[test]
fn a_hole_that_a_peg_is_too_thick_for_is_hatched_as_the_peg() {
    let area = |r: f64| r * r * PI;
    // A peg thicker than its hole: whole, in two (the hole's circle is between them).
    let thick = shaft(&[(-10.0, 16.0)], 30.0, 64);
    let set = cut(&together(&[plate(), thick]), Side::SectionPlan);
    let ring = area(16.0) - area(15.0);
    hatches(&set, &[ring, area(15.0), 6000.0 - area(16.0)]);
}

/// What a solid is cast into, with no opening drawn for it, isn't in its bore.
#[test]
fn the_bore_of_a_pipe_cast_into_a_slab_stays_blank() {
    // A short one, with a square bore.
    let ring = |r: f64| [(-r, -r), (r, -r), (r, r), (-r, r)].map(|(x, y)| DVec2::new(x, y));
    let pipe = holed(&ring(10.0), &ring(5.0), 10.0).mapped(|v| v + DVec3::Z * 5.0);
    let slab = boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    let set = cut(&together(&[slab.clone(), pipe.clone()]), Side::SectionPlan);
    hatches(&set, &[300.0, 5600.0]);
    let named = [
        ("Slab", "Stone", slab.clone()),
        ("Pipe", "Steel", pipe.clone()),
    ];
    let mut o = Options::new("m.stl");
    o.sides = [Side::SectionPlan].into();
    hatches(&obj(&named).views(&o).unwrap(), &[300.0, 5600.0]);
    // Flush with the slab's side.
    let flush = pipe.mapped(|v| v + DVec3::Y * 20.0);
    let set = cut(&together(&[slab, flush]), Side::SectionPlan);
    assert_eq!(set.views[0].cut.len(), 2);
}

/// What fills a hole of another solid is hatched there, not the solid that both are in.
#[test]
fn a_hole_that_is_filled_is_hatched_once() {
    let ring = |outer: f64, inner: f64| (outer * outer - inner * inner) * PI;
    let slab = || boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    let around = 6000.0 - ring(20.0, 0.0);
    let sleeve = || pipe(20.0, 15.0);
    // In a sleeve cast into a slab: a pipe that fits it, a rod that does and one a hair too thick
    // (whole, in two), and a square bar with its corners on it.
    let bar = {
        let r = 15.0 * 0.5f64.sqrt();
        boxed(V(-r, -r, 0.0), V(r, r, 20.0))
    };
    let cases: [(Mesh, Vec<f64>); 4] = [
        (
            pipe(15.0, 12.0),
            vec![ring(15.0, 12.0), ring(20.0, 15.0), around],
        ),
        (rod(), vec![ring(20.0, 15.0), ring(15.0, 0.0), around]),
        (
            shaft(&[(-10.0, 16.0)], 30.0, 64),
            vec![ring(16.0, 15.0), ring(20.0, 16.0), ring(15.0, 0.0), around],
        ),
        (bar, vec![450.0, ring(20.0, 15.0), around]),
    ];
    for (inmost, areas) in cases {
        let mut parts = [
            ("Slab", "Stone", slab()),
            ("Sleeve", "Brass", sleeve()),
            ("Inmost", "Steel", inmost),
        ];
        for _ in 0..2 {
            let meshes = parts.clone().map(|(.., mesh)| mesh);
            hatches(&cut(&together(&meshes), Side::SectionPlan), &areas);
            let mut o = Options::new("m.stl");
            o.sides = [Side::SectionPlan].into();
            hatches(&obj(&parts).views(&o).unwrap(), &areas);
            parts.reverse();
        }
    }
    // Two plates in one place with the same hole, and a peg too thick for it: hatched there once.
    let peg = shaft(&[(-10.0, 16.0)], 30.0, 64);
    let twice = together(&[plate(), pipe(25.0, 15.0), peg]);
    let set = cut(&twice, Side::SectionPlan);
    assert_eq!(set.views[0].cut.len(), 4);
}

/// Solids side by side in a file that has their triangles in any order.
#[test]
fn boxes_side_by_side_are_told_apart_in_any_order() {
    let row = |n: u32| {
        let cube = |i: u32| {
            let cube = boxed(DVec3::ZERO, DVec3::splat(20.0));
            cube.mapped(|v| v + DVec3::X * 20.0 * f64::from(i))
        };
        together(&(0..n).map(cube).collect::<Vec<_>>())
    };
    let mut random = random(1);
    for (n, times) in [(2, 60), (6, 30)] {
        let mut m = row(n);
        for _ in 0..times {
            for i in (1..m.triangles.len()).rev() {
                m.triangles.swap(i, random(i as u64 + 1) as usize);
            }
            let set = cut(&m, Side::SectionPlan);
            hatches(&set, &vec![400.0; n as usize]);
            assert!(set.notes.is_empty());
        }
    }
    // By the way they face.
    let mut m = row(2);
    let at = m.vertices.clone();
    m.triangles.sort_by_key(|t| {
        let [a, b, c] = t.map(|i| at[i as usize]);
        let n = (b - a).cross(c - a).normalize();
        [n.x, n.y, n.z].map(|x| x.round() as i64)
    });
    for side in [Side::SectionPlan, Side::SectionFront] {
        let set = cut(&m, side);
        hatches(&set, &[400.0, 400.0]);
        assert!(set.notes.is_empty());
    }
}

/// A void is one still where the solid round it has a gap somewhere.
#[test]
fn a_void_in_a_solid_with_a_gap_stays_blank() {
    let cube = |from: f64, to: f64| boxed(DVec3::splat(from), DVec3::splat(to));
    let mut body = cube(0.0, 30.0);
    // Its sides in squares of 10, so that a gap is a small one.
    let from = std::mem::take(&mut body);
    for t in &from.triangles {
        let [a, b, c] = t.map(|i| from.vertices[i as usize]);
        let at = |i: u32, j: u32| a + (b - a) * f64::from(i) / 10.0 + (c - a) * f64::from(j) / 10.0;
        for i in 0..10 {
            for j in 0..10 - i {
                let mut add = |t: [DVec3; 3]| {
                    let first = body.vertices.len() as u32;
                    body.vertices.extend(t);
                    body.triangles.push([first, first + 1, first + 2]);
                };
                add([at(i, j), at(i + 1, j), at(i, j + 1)]);
                if i + j < 9 {
                    add([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
        }
    }
    assert_eq!(body.triangles.len(), 1200);
    let void = turned(cube(10.0, 20.0));
    let ends =
        |t: &[u32; 3]| [0.0, 30.0].map(|x| t.iter().all(|i| body.vertices[*i as usize].x == x));
    let gaps = (0..1200).filter(|gap| ends(&body.triangles[*gap]).contains(&true));
    for gap in gaps {
        let mut body = body.clone();
        body.triangles.remove(gap);
        let set = cut(&together(&[body, void.clone()]), Side::SectionPlan);
        // (Where the gap is cut there is a note of it.)
        if set.notes.is_empty() {
            assert_eq!(set.views[0].cut.len(), 1, "without {gap}");
        }
    }
}

#[test]
fn a_peg_flush_with_its_plate_is_a_piece_of_it() {
    let flush = shaft(&[(0.0, 15.0)], 20.0, 64);
    let set = cut(&together(&[plate(), flush]), Side::SectionFront);
    // The peg's two sides, and the top and bottom of all three.
    assert_eq!(count(&set, Ink::Cut), 10);
    hatches(&set, &[600.0, 700.0, 700.0]);
}

#[test]
fn a_file_with_both_sides_of_each_triangle_is_hatched() {
    let mut m = boxed(DVec3::ZERO, DVec3::splat(20.0));
    let both = m.triangles.iter().flat_map(|t| [*t, [t[0], t[2], t[1]]]);
    m.triangles = both.collect();
    let set = cut(&m, Side::SectionFront);
    assert_eq!(count(&set, Ink::Cut), 4);
    hatches(&set, &[400.0]);
}

/// A solid that is there twice is hatched once, however each is made.
#[test]
fn a_solid_that_is_there_twice_is_hatched_once() {
    let mut other = turned(plate());
    other.triangles.reverse();
    let apart = |by: f64| plate().mapped(move |v| v + DVec3::X * by);
    let bored = 6000.0 - 225.0 * PI;
    for twin in [plate(), other, apart(1e-6)] {
        let set = cut(&together(&[plate(), twin.clone()]), Side::SectionPlan);
        hatches(&set, &[bored]);
        // Hatched as the first of them, and with what else is there as it was.
        let parts = [
            ("One", "Steel", plate()),
            ("Two", "Brass", twin.clone()),
            ("Rod", "Steel", rod()),
        ];
        let mut o = Options::new("m.stl");
        o.sides = [Side::SectionPlan].into();
        for (material, first) in [("Steel", "BRICK"), ("Brass", "EARTH")] {
            let mut parts = parts.clone();
            if material == "Brass" {
                parts.swap(0, 1);
            }
            o.hatches = [("Steel", "BRICK"), ("Brass", "EARTH")]
                .map(|(m, pattern)| (m.to_owned(), Hatch::new(pattern)))
                .into();
            let set = obj(&parts).views(&o).unwrap();
            hatches(&set, &[225.0 * PI, bored]);
            let named: Vec<&str> = set.views[0].hatches.iter().map(|h| &*h.pattern).collect();
            assert_eq!(named, [first, "BRICK"]);
        }
        let set = cut(&together(&[plate(), twin, rod()]), Side::SectionFront);
        hatches(&set, &[700.0, 700.0, 1200.0]);
    }
    // One that only nearly is stays.
    let set = cut(&together(&[plate(), apart(0.5)]), Side::SectionPlan);
    assert_eq!(set.views[0].cut.len(), 2);
    let whole = boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    let set = cut(&together(&[plate(), whole]), Side::SectionPlan);
    assert!(set.views[0].cut.len() >= 2);
}

#[test]
fn what_two_solids_overlap_before_does_not_show_through() {
    let front = boxed(DVec3::ZERO, V(20.0, 10.0, 20.0));
    let over = boxed(V(10.0, 0.0, 5.0), V(30.0, 10.0, 15.0));
    let behind = boxed(V(12.0, 15.0, 7.0), V(18.0, 20.0, 13.0));
    let set = cut(&together(&[front, over, behind]), Side::SectionFront);
    assert_eq!(count(&set, Ink::Visible), 0);
}

/// Random heaps of boxes on a grid, so their faces, edges and corners coincide, some wound inside
/// out: each box cut is hatched once, and out to its own outline. (Those with one outline between
/// them there are hatched once together.)
#[test]
fn every_box_of_a_heap_is_hatched_whole() {
    let mut random = random(5);
    let mut cuts = 0;
    for _ in 0..40 {
        let mut boxes: Vec<(DVec3, DVec3, bool)> = Vec::new();
        for _ in 0..5 {
            let mut side = || {
                let from = random(4);
                (from as f64, (from + 1 + random(4 - from)) as f64)
            };
            let (x, y, z) = (side(), side(), side());
            let (lo, hi) = (V(x.0, y.0, z.0) * 10.0, V(x.1, y.1, z.1) * 10.0);
            let wrong = random(3) == 0;
            // (Not one twice, nor one that is a void in another.)
            let void =
                |a: DVec3, b: DVec3, c: DVec3, d: DVec3| a.cmpgt(c).all() && b.cmplt(d).all();
            let clash = |(l, h, w): &(DVec3, DVec3, bool)| {
                (*l, *h) == (lo, hi)
                    || (*w != wrong && (void(lo, hi, *l, *h) || void(*l, *h, lo, hi)))
            };
            if !boxes.iter().any(clash) {
                boxes.push((lo, hi, wrong));
            }
        }
        let made = |(lo, hi, wrong): &(DVec3, DVec3, bool)| {
            let b = boxed(*lo, *hi);
            if *wrong { turned(b) } else { b }
        };
        let heap = together(&boxes.iter().map(made).collect::<Vec<_>>());
        let (low, high) = heap.bounds();
        // Halfway in (between two of the grid's planes, or on one: then what goes on to the looker
        // from there is cut).
        for (side, k, toward) in [
            (Side::SectionPlan, 2, 1.0),
            (Side::SectionFront, 1, -1.0),
            (Side::SectionSide, 0, 1.0),
        ] {
            let at = (low[k] + high[k]) * 0.5 + toward * 1e-3;
            let through = boxes.iter().filter(|(lo, hi, _)| lo[k] < at && at < hi[k]);
            let mut outlines: Vec<[[f64; 3]; 2]> = through
                .map(|(lo, hi, _)| {
                    let (mut lo, mut hi) = (*lo, *hi);
                    (lo[k], hi[k]) = (0.0, 1.0);
                    [lo.to_array(), hi.to_array()]
                })
                .collect();
            outlines.sort_by(|a, b| a.partial_cmp(b).unwrap());
            outlines.dedup();
            let area = |[lo, hi]: &[[f64; 3]; 2]| (0..3).map(|i| hi[i] - lo[i]).product::<f64>();
            let mut areas: Vec<f64> = outlines.iter().map(area).collect();
            areas.sort_by(f64::total_cmp);
            let set = cut(&heap, side);
            let shapes = Editor::new(placed_ok(&set)).fill_shapes();
            let whole = |s: &crate::fills::FillShape| polygon::area(&s.region.outer.polygon(0.01));
            let mut found: Vec<f64> = shapes.values().map(|s| whole(s).abs()).collect();
            found.sort_by(f64::total_cmp);
            let same = found.iter().zip(&areas).all(|(a, b)| (a - b).abs() < 1e-3);
            assert!(
                found.len() == areas.len() && same,
                "{found:?}, not {areas:?}: {side:?} of {boxes:?}"
            );
            cuts += areas.len();
        }
    }
    assert!(cuts > 200, "{cuts}");
}

/// Two parts of a file that pass through or touch each other are each hatched whole, as they are
/// where a file says nothing of its parts.
#[test]
fn parts_that_overlap_or_touch_are_each_hatched_whole() {
    let front = |parts: &[(&str, &str, Mesh)], areas: &[f64]| {
        let mut o = Options::new("m.stl");
        o.sides = [Side::SectionFront].into();
        o.hatches
            .insert("Steel".into(), drift_core::Hatch::new("STEEL"));
        let set = obj(parts).views(&o).unwrap();
        hatches(&set, areas);
        set
    };
    let slab = || boxed(V(-50.0, -30.0, 0.0), V(50.0, 30.0, 20.0));
    // A rod through a slab without a hole.
    let set = front(
        &[("Slab", "Stone", slab()), ("Rod", "Steel", rod())],
        &[1200.0, 2000.0],
    );
    assert_eq!(count(&set, Ink::Cut), 8);
    let of: Vec<&str> = set.views[0].hatches.iter().map(|h| &*h.pattern).collect();
    assert_eq!(of, ["ANSI31", "STEEL"]);
    // A wall let into a floor, one standing on it, and one flush with its end.
    for x in [0.0, 40.0] {
        for z in [10.0, 20.0] {
            let wall = boxed(V(x, -30.0, z), V(x + 10.0, 30.0, 50.0));
            let areas = [(50.0 - z) * 10.0, 2000.0];
            front(
                &[("Slab", "Stone", slab()), ("Wall", "Steel", wall)],
                &areas,
            );
        }
    }
    // A core cast into it, showing nowhere.
    let core = boxed(V(-20.0, -10.0, 5.0), V(20.0, 10.0, 15.0));
    front(
        &[("Slab", "Stone", slab()), ("Core", "Steel", core)],
        &[400.0, 1600.0],
    );
}

/// The hatch of each material lands on its own pieces.
#[test]
fn each_parts_hatch_is_on_its_own_area() {
    let wall = |x: f64| boxed(V(x, 0.0, 10.0), V(x + 8.0, 40.0, 40.0));
    let house = obj(&[
        ("Slab", "Stone", boxed(DVec3::ZERO, V(100.0, 40.0, 10.0))),
        ("Left", "Brick", wall(0.0)),
        ("Right", "Brick", wall(92.0)),
    ]);
    let mut o = Options::new("m.stl");
    o.sides = [Side::SectionFront].into();
    o.hatches
        .insert("Brick".into(), drift_core::Hatch::new("BRICK"));
    let mut doc = Document::new();
    doc.begin();
    add_to_document(&mut doc, &house.views(&o).unwrap(), DVec2::ZERO, 1.0);
    doc.commit("Import");
    let mut ed = Editor::new(doc);
    let shapes = ed.fill_shapes();
    let mut found: Vec<(String, f64)> = ed
        .doc
        .fills()
        .map(|(id, f)| match &f.kind {
            drift_core::FillKind::Hatch(h) => (h.pattern.clone(), shapes[&id].region.area.round()),
            other => panic!("{other:?}"),
        })
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let found: Vec<(&str, f64)> = found.iter().map(|(p, a)| (p.as_str(), *a)).collect();
    assert_eq!(
        found,
        [("BRICK", 240.0), ("BRICK", 240.0), ("ANSI31", 1000.0)]
    );
}
