//! What a section's cut snaps to, and that it lands there for the slicer.

use super::*;

/// A shaft on end, 40 high: radius 10 up to 20, then 6.
fn stepped() -> Mesh {
    shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96)
}

/// A prism along Y from 0 to 20, its section in X and Z the corners given, all of which are
/// seen from the first.
fn prism(section: &[(f64, f64)]) -> Mesh {
    let n = section.len() as u32;
    let mut m = Mesh::default();
    for y in [0.0, 20.0] {
        m.vertices
            .extend(section.iter().map(|(x, z)| DVec3::new(*x, y, *z)));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        m.triangles.extend([[i, j, n + j], [i, n + j, n + i]]);
        if i > 0 && j > 0 {
            m.triangles.extend([[0, j, i], [n, n + i, n + j]]);
        }
    }
    m
}

/// A house: walls to 20, a ridge at 35.
fn house() -> Mesh {
    prism(&[
        (20.0, 0.0),
        (40.0, 0.0),
        (40.0, 20.0),
        (20.0, 35.0),
        (0.0, 20.0),
        (0.0, 0.0),
    ])
}

/// A tower 20 wide and 30 high on the left of a base 40 wide and 10 high.
fn tower_on_base() -> Mesh {
    prism(&[
        (20.0, 10.0),
        (20.0, 30.0),
        (0.0, 30.0),
        (0.0, 0.0),
        (40.0, 0.0),
        (40.0, 10.0),
    ])
}

/// A slab 40 wide, from 20 up to 30, on a tower 20 wide on the left.
fn slab_on_tower() -> Mesh {
    prism(&[
        (20.0, 20.0),
        (40.0, 20.0),
        (40.0, 30.0),
        (0.0, 30.0),
        (0.0, 0.0),
        (20.0, 0.0),
    ])
}

fn levels(mesh: &Mesh, o: &Options, side: Side) -> (Cut, Vec<Level>) {
    let set = views(mesh, o).unwrap();
    let cut = Cut::new(side, set.size).unwrap();
    let features = Features::new(mesh, &Faces::new(mesh));
    let levels = features.levels(&set.framing(), &cut);
    (cut, levels)
}

fn bare() -> Options {
    let mut o = Options::new("m.stl");
    o.sides.clear();
    o
}

/// The lengths of a cut's levels, with what each is, by length.
fn said(mesh: &Mesh, side: Side) -> Vec<(f64, Caught, usize)> {
    let (cut, levels) = levels(mesh, &bare(), side);
    let mut said: Vec<(f64, Caught, usize)> = levels
        .iter()
        .map(|l| {
            let length = (cut.length(l.through) * 1e9).round() / 1e9;
            (length, l.kind, l.points.len())
        })
        .collect();
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    said
}

#[test]
fn a_cut_is_caught_by_faces_corners_and_centers_and_not_along_curves() {
    use Caught::{Center, Corner, Face};
    // A turned shaft has 96 points round each rim, and none of them is a corner: level, only
    // its ends and its shoulder; upright, only the middle its circles go round.
    assert_eq!(
        said(&stepped(), Side::SectionPlan),
        [(0.0, Face, 0), (20.0, Face, 0), (40.0, Face, 0)]
    );
    assert_eq!(said(&stepped(), Side::SectionFront), [(10.0, Center, 3)]);
    assert_eq!(said(&stepped(), Side::SectionSide), [(10.0, Center, 3)]);
    // A plate with a hole: its sides, and through the middle of the hole. Its corners are in
    // its sides; the points along its straight sides are nothing.
    assert_eq!(
        said(&plate(), Side::SectionFront),
        [(0.0, Face, 0), (30.0, Center, 2), (60.0, Face, 0)]
    );
    assert_eq!(
        said(&plate(), Side::SectionSide),
        [(0.0, Face, 0), (50.0, Center, 2), (100.0, Face, 0)]
    );
    assert_eq!(
        said(&plate(), Side::SectionPlan),
        [(0.0, Face, 0), (20.0, Face, 0)]
    );
    // A house: the ground, the eaves (four corners, on no level face) and the ridge (two).
    assert_eq!(
        said(&house(), Side::SectionPlan),
        [(0.0, Face, 0), (20.0, Corner, 4), (35.0, Corner, 2)]
    );
    // From the right: its walls, and the ridge half way in.
    assert_eq!(
        said(&house(), Side::SectionSide),
        [(0.0, Face, 0), (20.0, Corner, 2), (40.0, Face, 0)]
    );
}

#[test]
fn the_nearest_level_in_reach_catches_and_the_keyboard_steps_through_them() {
    let (cut, levels) = levels(&house(), &bare(), Side::SectionPlan);
    let at = |length: f64, reach: f64| {
        let caught = cut.caught(cut.through(length), &levels, reach)?;
        Some((cut.length(levels[caught].through) * 1e9).round() / 1e9)
    };
    assert_eq!(at(21.5, 2.0), Some(20.0));
    assert_eq!(at(18.2, 2.0), Some(20.0));
    assert_eq!(at(23.0, 2.0), None);
    assert_eq!(at(27.6, 20.0), Some(35.0), "the nearer of two in reach");
    assert_eq!(at(27.4, 20.0), Some(20.0));
    assert_eq!(at(20.0, 1e-9), Some(20.0), "on it already");
    // Up and down from anywhere, and nothing past the ends.
    let step = |length: f64, up: bool| {
        let next = cut.next_level(cut.through(length), &levels, up)?;
        Some((cut.length(levels[next].through) * 1e9).round() / 1e9)
    };
    assert_eq!(step(12.0, true), Some(20.0));
    assert_eq!(step(20.0, true), Some(35.0));
    assert_eq!(step(35.0, true), None);
    assert_eq!(step(12.0, false), Some(0.0));
    assert_eq!(step(20.0, false), Some(0.0));
    assert_eq!(step(0.0, false), None);
}

/// The whole point of catching: what the slicer is then given is on the feature to within what
/// it takes for on (a billionth of the model's size), after going by way of the 0 to 1 the
/// options keep. Whichever way the model is turned, wherever it is in its file, in any unit.
#[test]
fn a_caught_cut_is_on_its_feature_for_the_slicer() {
    let roof = DVec3::new(15.0, 0.0, 20.0).normalize();
    let turns = [
        Turn::NONE,
        Turn::Y_UP,
        Turn::NONE.rolled(true),
        Turn::Y_UP.from_side(Side::Left).rolled(false),
        // Askew: the roof's slope made the front, and something of no face at all.
        Turn::NONE.facing(roof),
        Turn::NONE.facing(DVec3::new(0.3, -0.8, 0.52).normalize()),
    ];
    let far = DVec3::new(1.25e6, -3.5e5, 7.75e5);
    let mut checked = 0;
    for mesh in [stepped(), plate(), house(), tower_on_base()] {
        for (turn, away, unit) in turns.iter().flat_map(|t| {
            [
                (t, DVec3::ZERO, 1.0),
                (t, far, 25.4),
                (t, far * 1e-3, 1000.0),
            ]
        }) {
            let mesh = mesh.clone().mapped(|v| v + away);
            let mut o = bare();
            (o.turn, o.unit_mm) = (*turn, unit);
            let frame = Frame::new(&mesh, &o);
            let placed = mesh.clone().mapped(|v| frame.place(v));
            let on = placed.diagonal() * 1e-9;
            for side in [Side::SectionFront, Side::SectionSide, Side::SectionPlan] {
                let (cut, levels) = levels(&mesh, &o, side);
                let toward = side.camera().toward;
                assert!(!levels.is_empty(), "{side:?} {turn:?}");
                for level in &levels {
                    // As `views` hands it to the slicer.
                    o.cuts.insert(side, level.through);
                    let depth = cut.depth * (0.5 - o.cut(side));
                    let off = |v: DVec3| (v.dot(toward) - depth).abs();
                    for p in &level.points {
                        assert!(off(frame.place(*p)) <= on, "{:?} {side:?}", level.kind);
                        checked += 1;
                    }
                    if level.kind == Caught::Face {
                        let lie = placed.vertices.iter().filter(|v| off(**v) <= on).count();
                        assert!(lie >= 3, "a face's corners are in the cut: {lie}");
                        // And nothing is beside it by a hair, to be cut into slivers.
                        let near = |v: &&DVec3| off(**v) > on && off(**v) < on * 1e3;
                        assert_eq!(placed.vertices.iter().filter(near).count(), 0);
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 500, "{checked}");
}

/// What a section draws when it is exactly on a face, the face towards the looker: the tower
/// that stood on it is cut, and the rest of the face is seen.
#[test]
fn a_section_on_a_face_towards_the_looker_cuts_what_stands_on_it() {
    let mesh = tower_on_base();
    let mut o = bare();
    o.sides = BTreeSet::from([Side::SectionPlan]);
    let (cut, levels) = levels(&mesh, &o, Side::SectionPlan);
    let step = levels
        .iter()
        .find(|l| (cut.length(l.through) - 10.0).abs() < 1e-9);
    let step = step.expect("the top of the base");
    assert_eq!(step.kind, Caught::Face);
    o.cuts.insert(Side::SectionPlan, step.through);
    let set = views(&mesh, &o).unwrap();
    assert!(set.notes.is_empty(), "{:?}", set.notes);
    placed_ok(&set);
    let v = &set.views[0];
    // One piece, the tower's foot, 20 × 20, its four sides drawn once each.
    assert_eq!(v.cut.len(), 1);
    assert_eq!(v.cut[0].len(), 1, "no holes");
    let cut_lines = of(v, Ink::Cut);
    assert_eq!(cut_lines.len(), 4, "{cut_lines:?}");
    assert!((total(&cut_lines) - 80.0).abs() < 1e-9);
    // The step beside it: its three other sides, and nothing under the cut's own lines.
    let seen = of(v, Ink::Visible);
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!((total(&seen) - 60.0).abs() < 1e-9);
    assert_eq!(v.shapes.len(), 7);
    // A hair either side of the face, the drawing is the same but for where it is.
    for by in [-1e-6, 1e-6] {
        let mut near = o.clone();
        near.cuts.insert(Side::SectionPlan, cut.through(10.0 + by));
        let near = views(&mesh, &near).unwrap();
        // (Just above, the cut is through the tower alone and the base is seen whole below it;
        // just below, it is through the base.)
        let pieces = &near.views[0].cut;
        assert_eq!(pieces.len(), 1);
        let around = total(&of(&near.views[0], Ink::Cut));
        let whole = if by > 0.0 { 80.0 } else { 120.0 };
        assert!((around - whole).abs() < 1e-3, "{by}: {around}");
    }
}

/// And the face away from the looker: it is the slab over it that is cut, whole, as it is a
/// hair nearer the looker. One outline, closed, no lines doubled.
#[test]
fn a_section_on_a_face_away_from_the_looker_cuts_what_it_is_under() {
    let mesh = slab_on_tower();
    let mut o = bare();
    o.sides = BTreeSet::from([Side::SectionPlan]);
    let (cut, levels) = levels(&mesh, &o, Side::SectionPlan);
    let under = levels
        .iter()
        .find(|l| (cut.length(l.through) - 20.0).abs() < 1e-9);
    let under = under.expect("the underside of the slab");
    assert_eq!(under.kind, Caught::Face);
    o.cuts.insert(Side::SectionPlan, under.through);
    let set = views(&mesh, &o).unwrap();
    assert!(set.notes.is_empty(), "{:?}", set.notes);
    placed_ok(&set);
    let v = &set.views[0];
    assert_eq!(v.cut.len(), 1);
    assert_eq!(v.cut[0].len(), 1);
    let cut_lines = of(v, Ink::Cut);
    assert_eq!(cut_lines.len(), 4, "{cut_lines:?}");
    assert!((total(&cut_lines) - 120.0).abs() < 1e-9);
    assert_eq!(v.shapes.len(), 4, "nothing else shows: {:?}", v.shapes);
    // The same as a hair nearer the looker.
    let mut near = o.clone();
    near.cuts
        .insert(Side::SectionPlan, cut.through(20.0 + 1e-6));
    let near = views(&mesh, &near).unwrap();
    assert_eq!(near.views[0].shapes.len(), 4);
    assert!((total(&of(&near.views[0], Ink::Cut)) - 120.0).abs() < 1e-3);
}

/// Round ones too: a cut on a shoulder, facing the looker and facing away, and on the ends.
#[test]
fn a_section_on_a_shoulder_or_an_end_draws_whole_circles_once() {
    let radii = |mesh: &Mesh, length: f64| {
        let mut o = bare();
        o.sides = BTreeSet::from([Side::SectionPlan]);
        let (cut, levels) = levels(mesh, &o, Side::SectionPlan);
        let level = levels
            .iter()
            .find(|l| (cut.length(l.through) - length).abs() < 1e-9);
        o.cuts
            .insert(Side::SectionPlan, level.expect("a face").through);
        let set = views(mesh, &o).unwrap();
        assert!(set.notes.is_empty(), "{:?}", set.notes);
        placed_ok(&set);
        let v = &set.views[0];
        let mut radii: Vec<(f64, Ink)> = v
            .shapes
            .iter()
            .map(|(s, ink)| match s {
                Shape::Circle { radius, .. } => ((radius * 1e6).round() / 1e6, *ink),
                other => panic!("{other:?}"),
            })
            .collect();
        radii.sort_by(|a, b| a.0.total_cmp(&b.0));
        (radii, v.cut.len())
    };
    // Narrow on wide: the narrow part is cut, the shoulder seen round it.
    let up = stepped();
    assert_eq!(
        radii(&up, 20.0),
        (vec![(6.0, Ink::Cut), (10.0, Ink::Visible)], 1)
    );
    // Wide on narrow: the wide part is cut, and hides what is under it.
    let down = shaft(&[(0.0, 6.0), (20.0, 10.0)], 40.0, 96);
    assert_eq!(radii(&down, 20.0), (vec![(10.0, Ink::Cut)], 1));
    // On its foot all of it is cut away but the foot, which is cut; on its top, nothing is.
    assert_eq!(radii(&up, 0.0).1, 1);
    assert_eq!(
        radii(&up, 40.0),
        (vec![(6.0, Ink::Visible), (10.0, Ink::Visible)], 0)
    );
}

/// A real part, as its file has it: 32-bit numbers, so the middles of a hole's two rims come
/// out a millionth of a millimetre apart. They are one place to cut at.
#[test]
fn a_files_rounding_does_not_split_a_holes_middle() {
    use Caught::{Center, Corner, Face};
    let bracket = Mesh::read("b.stl", include_bytes!("../testdata/bracket.stl")).unwrap();
    let said = |side: Side| -> Vec<(f64, Caught)> {
        let said = said(&bracket, side).into_iter();
        said.map(|(length, kind, _)| ((length * 1e4).round() / 1e4, kind))
            .collect()
    };
    // Level: the foot, the counterbores' floors, the top of the base, where the rib meets the
    // upright, and the middle of the bore.
    assert_eq!(
        said(Side::SectionPlan),
        [
            (0.0, Face),
            (9.0, Face),
            (14.0, Face),
            (46.0, Corner),
            (75.0, Center)
        ]
    );
    // From the front: through the middles of the two rows of holes, among the rest.
    let front = said(Side::SectionFront);
    assert_eq!(front.len(), 11, "{front:?}");
    assert!(front.contains(&(15.0, Center)) && front.contains(&(65.0, Center)));
    let side = said(Side::SectionSide);
    assert_eq!(side.len(), 11, "{side:?}");
    for through in [15.0, 60.0, 105.0] {
        assert!(side.contains(&(through, Center)), "{through}");
    }
}

/// A turned part of many steps, each a different radius: `steps` of them, `n` points round.
/// Over 100,000 triangles at 40 by 1536, all of it curved.
pub(super) fn heavy(steps: u32, n: u32) -> Mesh {
    let profile: Vec<(f64, f64)> = (0..steps)
        .map(|k| (f64::from(k) * 5.0, 30.0 + 12.0 * (f64::from(k) * 0.9).sin()))
        .collect();
    shaft(&profile, f64::from(steps) * 5.0, n)
}

/// How long a heavy model takes to draw again when its section's cut moves: what decides
/// whether a dragged cut is followed at each move or only when let go of. Printed, not held to
/// (`cargo test -p drift-io --release -- --ignored heavy_model --nocapture`).
#[test]
#[ignore = "a perf baseline: prints times"]
fn heavy_model_redraw_times() {
    for (steps, n) in [(8, 96), (20, 512), (40, 1536), (60, 2048)] {
        let mesh = heavy(steps, n);
        let model = Model::from(mesh.clone());
        let mut o = Options::new("m.stl");
        o.sides.insert(Side::SectionPlan);
        let from = std::time::Instant::now();
        let set = model.views(&o).unwrap();
        let first = from.elapsed();
        o.cuts.insert(Side::SectionPlan, 0.37);
        let from = std::time::Instant::now();
        let again = model.views(&o).unwrap();
        let moved = from.elapsed();
        let from = std::time::Instant::now();
        let faces = Faces::new(&mesh);
        let features = Features::new(&mesh, &faces);
        let cut = Cut::new(Side::SectionPlan, set.size).unwrap();
        let levels = features.levels(&set.framing(), &cut);
        let found = from.elapsed();
        eprintln!(
            "{:>7} triangles: 5 views {first:.2?}, again with the cut moved {moved:.2?} \
             ({} curves), faces and features {found:.2?} ({} levels)",
            mesh.triangles.len(),
            again.curve_count(),
            levels.len(),
        );
    }
}
