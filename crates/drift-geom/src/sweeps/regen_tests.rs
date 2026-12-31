//! Sweeps written into a drawing: what they make, and what keeps its name.

use drift_core::{Block, BlockItem, Side};

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A block of a section through `edges`: a step up at each, back to the wall at the last.
fn profile(edges: &[f64]) -> Block {
    let line = |a, b| BlockItem {
        shape: Shape::Line { a, b },
        style: LineKind::Solid,
        appearance: Default::default(),
        under: false,
        hidden: false,
    };
    let steps = edges.windows(2).enumerate().map(|(k, w)| {
        let y = 5.0 + k as f64;
        line(v(w[0], y), v(w[1], y))
    });
    Block {
        name: "Casing".into(),
        items: steps.collect(),
        profile: true,
        ..Block::default()
    }
}

const EDGES: [f64; 4] = [0.0, 8.0, 45.0, 60.0];

/// Jambs and a head, 800 by 2000, as construction lines, with a casing round them.
fn cased(edges: &[f64]) -> (Document, SweepId) {
    let mut doc = Document::new();
    let p = [v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)].map(|p| doc.add_point(p));
    let path: Vec<EntityId> = (0..3)
        .map(|k| doc.add_line(p[k], p[k + 1]).unwrap())
        .collect();
    for c in &path {
        doc.set_style(*c, LineKind::Construction);
    }
    let block = doc.add_block(profile(edges));
    let id = doc.add_sweep(Sweep::new(path, Side::Left, block)).unwrap();
    (doc, id)
}

fn again_changes_nothing(doc: &mut Document) {
    let before = doc.clone();
    let r = regenerate(doc);
    assert!(!r.changed && r.notices.is_empty(), "{r:?}");
    assert!(*doc == before);
}

#[test]
fn a_casing_is_made_of_lines_that_share_their_corners() {
    let (mut doc, id) = cased(&EDGES);
    let r = regenerate(&mut doc);
    assert!(r.changed && r.notices.is_empty() && r.deleted == 0);
    let s = doc.sweep(id).unwrap().clone();
    // Four lines round three sides, two mitres and two caps, on 16 points.
    assert_eq!(s.made.curves.len(), 16);
    assert_eq!(s.made.points.len(), 16);
    assert_eq!(s.lines.values().copied().collect::<Vec<_>>(), EDGES);
    for c in s.made.curves.values() {
        assert_eq!(doc.get(*c).unwrap().style, LineKind::Solid);
    }
    let owners = doc.wall_owners();
    assert!(s.made.entities().all(|e| owners.sweep(e) == Some(id)));
    assert!(s.made.entities().all(|e| doc.generated().contains(&e)));
    again_changes_nothing(&mut doc);
}

#[test]
fn moving_the_path_moves_the_same_curves() {
    let (mut doc, id) = cased(&EDGES);
    regenerate(&mut doc);
    let made = doc.sweep(id).unwrap().made.clone();
    let head = doc.sweep(id).unwrap().source[1];
    let Some([_, right]) = doc.get(head).unwrap().kind.ends() else {
        panic!("a head without ends");
    };
    doc.set_point(right, v(900., 2100.)).unwrap();
    let r = regenerate(&mut doc);
    assert!(r.rebuilt > 0 && r.created == 0 && r.deleted == 0, "{r:?}");
    assert_eq!(doc.sweep(id).unwrap().made, made);
    again_changes_nothing(&mut doc);
}

#[test]
fn a_line_put_into_the_profile_leaves_the_rest_their_curves() {
    let (mut doc, id) = cased(&EDGES);
    regenerate(&mut doc);
    let was = doc.sweep(id).unwrap().clone();
    let block = was.profile;
    doc.set_block(block, profile(&[0.0, 8.0, 20.0, 45.0, 60.0]));
    regenerate(&mut doc);
    let now = doc.sweep(id).unwrap().clone();
    for (part, c) in &was.made.curves {
        assert_eq!(now.made.curves.get(part), Some(c), "{part:?}");
    }
    assert_eq!(now.lines.get(&4), Some(&20.0));
    assert_eq!(now.made.curves.len(), was.made.curves.len() + 3);
    again_changes_nothing(&mut doc);
    // Taken out again, only its own go.
    doc.set_block(block, profile(&EDGES));
    let r = regenerate(&mut doc);
    assert_eq!(doc.sweep(id).unwrap().made, was.made);
    assert!(r.deleted > 0 && r.created == 0, "{r:?}");
    // A wider one of as many lines is the same lines.
    doc.set_block(block, profile(&[0.0, 10.0, 60.0, 80.0]));
    regenerate(&mut doc);
    assert_eq!(doc.sweep(id).unwrap().made.curves, was.made.curves);
}

#[test]
fn lines_keep_their_numbers() {
    let was = BTreeMap::from([(0, 0.0), (1, 8.0), (2, 45.0), (3, 60.0)]);
    assert_eq!(numbered(&BTreeMap::new(), &[0.0, 5.0]), [0, 1]);
    assert_eq!(
        numbered(&was, &[0.0, 8.0, 30.0, 45.0, 60.0]),
        [0, 1, 4, 2, 3]
    );
    assert_eq!(numbered(&was, &[0.0, 45.0, 60.0]), [0, 2, 3]);
    assert_eq!(numbered(&was, &[0.0, 60.0]), [0, 3]);
    // Wider, with one more: the outer two are the outer two.
    assert_eq!(
        numbered(&was, &[0.0, 10.0, 50.0, 60.0, 80.0]),
        [0, 1, 2, 4, 3]
    );
}

#[test]
fn one_too_wide_keeps_what_it_had_and_says_so() {
    let (mut doc, id) = cased(&EDGES);
    let mut s = doc.sweep(id).unwrap().clone();
    s.side = Side::Right;
    doc.set_sweep(id, s).unwrap();
    regenerate(&mut doc);
    let was = doc.sweep(id).unwrap().clone();
    let shapes = |doc: &Document| -> Vec<Option<Shape>> {
        let made = &doc.sweep(id).unwrap().made;
        made.curves.values().map(|c| doc.shape(*c)).collect()
    };
    let had = shapes(&doc);
    doc.set_block(was.profile, profile(&[0.0, 200.0, 500.0]));
    let r = regenerate(&mut doc);
    assert_eq!(r.notices.len(), 1);
    assert!(r.notices[0].contains("too wide"), "{:?}", r.notices);
    assert_eq!(doc.sweep(id).unwrap(), &was);
    assert_eq!(shapes(&doc), had);
}

#[test]
fn paths_of_every_kind_of_curve_are_written_and_stay_put() {
    for back in [false, true] {
        for side in [Side::Left, Side::Right] {
            let mut doc = Document::new();
            let p = [
                v(0., 0.),
                v(0., 1000.),
                v(1000., 1000.),
                v(1300., 900.),
                v(1500., 1300.),
                v(1900., 1100.),
                v(2500., 1100.),
            ]
            .map(|p| doc.add_point(p));
            let round = doc.add_point(v(500., 800.));
            let (o, major, minor) = (
                doc.add_point(v(2200., 1100.)),
                doc.add_point(v(2500., 1100.)),
                doc.add_point(v(2200., 1300.)),
            );
            let (a, b) = if back { (p[1], p[0]) } else { (p[0], p[1]) };
            let jamb = doc.add_line(a, b).unwrap();
            let arc = doc.add_arc(round, p[2], p[1]).unwrap();
            let pen = if back {
                doc.add_bezier(p[5], p[4], p[3], p[2])
            } else {
                doc.add_bezier(p[2], p[3], p[4], p[5])
            }
            .unwrap();
            let ellipse = doc.add_ellipse_arc(o, major, minor, p[6], p[5]).unwrap();
            let block = doc.add_block(profile(&[0.0, 12.0, 30.0]));
            let path = vec![jamb, arc, pen, ellipse];
            let id = doc.add_sweep(Sweep::new(path, side, block)).unwrap();
            let r = regenerate(&mut doc);
            assert!(r.notices.is_empty(), "{:?}", r.notices);
            // The first line of the profile lies on the path itself.
            let s = doc.sweep(id).unwrap().clone();
            for (part, c) in &s.made.curves {
                if let SweepPart::Along { line: 0, of, .. } = part {
                    let (made, of) = (doc.shape(*c).unwrap(), doc.shape(*of).unwrap());
                    for q in made.flatten(0.01) {
                        assert!(crate::distance(&of, q) < 0.02, "{part:?} at {q}");
                    }
                }
            }
            again_changes_nothing(&mut doc);
        }
    }
}

#[test]
fn a_round_window_and_a_frame_are_written_closed() {
    let mut doc = Document::new();
    let c = doc.add_point(v(0., 0.));
    let ring = doc.add_circle(c, 300.0).unwrap();
    let block = doc.add_block(profile(&EDGES));
    let round = doc
        .add_sweep(Sweep::new(vec![ring], Side::Left, block))
        .unwrap();
    let p = [v(1000., 0.), v(1000., 300.), v(1400., 300.), v(1400., 0.)].map(|p| doc.add_point(p));
    let sides: Vec<EntityId> = (0..4)
        .map(|k| doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    let frame = doc.add_sweep(Sweep::new(sides, Side::Left, block)).unwrap();
    regenerate(&mut doc);
    let made = |id| &doc.sweep(id).unwrap().made;
    // (A centre of its own, not the path's.)
    assert_eq!((made(round).curves.len(), made(round).points.len()), (4, 1));
    assert_eq!(
        (made(frame).curves.len(), made(frame).points.len()),
        (20, 16)
    );
    again_changes_nothing(&mut doc);
}

#[test]
fn new_lines_look_as_the_trim_does() {
    let (mut doc, id) = cased(&EDGES);
    regenerate(&mut doc);
    let layer = doc.add_layer(drift_core::Layer::new("Trim"));
    let made: Vec<EntityId> = doc
        .sweep(id)
        .unwrap()
        .made
        .curves
        .values()
        .copied()
        .collect();
    for c in &made {
        doc.set_entity_layer(*c, layer).unwrap();
    }
    let block = doc.sweep(id).unwrap().profile;
    doc.set_block(block, profile(&[0.0, 8.0, 20.0, 45.0, 60.0]));
    regenerate(&mut doc);
    for c in doc.sweep(id).unwrap().made.curves.values() {
        assert_eq!(doc.get(*c).unwrap().layer, layer);
    }
}

#[test]
fn a_line_drawn_from_a_corner_of_the_path_changes_nothing() {
    let (mut doc, id) = cased(&EDGES);
    regenerate(&mut doc);
    let was = doc.sweep(id).unwrap().clone();
    let corner = doc.get(was.source[0]).unwrap().kind.ends().unwrap()[1];
    let off = doc.add_point(v(300., 1500.));
    doc.add_line(corner, off).unwrap();
    again_changes_nothing(&mut doc);
    assert_eq!(doc.sweep(id).unwrap(), &was);
}

#[test]
fn the_path_is_its_own_curves_however_they_are_stored() {
    let v = [v(0., 0.), v(0., 10.), v(10., 10.), v(10., 0.)];
    for bits in 0..16_u32 {
        let mut doc = Document::new();
        let p = v.map(|p| doc.add_point(p));
        let mut side = |k: usize| {
            let (a, b) = (p[k], p[(k + 1) % 4]);
            let forward = bits >> k & 1 == 0;
            let (a, b) = if forward { (a, b) } else { (b, a) };
            (doc.add_line(a, b).unwrap(), forward)
        };
        let sides = [0, 1, 2, 3].map(&mut side);
        let ids = sides.map(|s| s.0);
        assert_eq!(path_now(&doc, &ids), Some((sides.to_vec(), true)));
        assert_eq!(
            path_now(&doc, &ids[..3]),
            Some((sides[..3].to_vec(), false))
        );
        assert_eq!(
            path_now(&doc, &ids[..2]),
            Some((sides[..2].to_vec(), false))
        );
    }
}

#[test]
fn a_line_too_short_to_be_one_goes() {
    // Trim inside an opening that narrows until its innermost line has all but no head.
    let (mut doc, id) = cased(&[0.0, 60.0]);
    let mut s = doc.sweep(id).unwrap().clone();
    s.side = Side::Right;
    let head = s.source[1];
    doc.set_sweep(id, s).unwrap();
    regenerate(&mut doc);
    let made = doc.sweep(id).unwrap().made.clone();
    let ends = doc.get(head).unwrap().kind.ends().unwrap();
    let foot = doc.get(doc.sweep(id).unwrap().source[2]).unwrap().kind;
    let foot = foot.ends().unwrap()[1];
    doc.set_point(ends[1], v(120.0 + 5e-7, 2000.)).unwrap();
    doc.set_point(foot, v(120.0 + 5e-7, 0.)).unwrap();
    regenerate(&mut doc);
    let now = doc.sweep(id).unwrap().made.clone();
    assert_eq!(now.curves.len(), made.curves.len() - 1);
    let gone = made
        .curves
        .iter()
        .find(|(k, _)| !now.curves.contains_key(k));
    assert!(!doc.contains(*gone.unwrap().1));
    again_changes_nothing(&mut doc);
}

#[test]
fn a_guide_from_the_trim_goes_by_the_path() {
    let (mut doc, id) = cased(&EDGES);
    regenerate(&mut doc);
    let s = doc.sweep(id).unwrap();
    let point = *s.made.points.values().next().unwrap();
    let roots = crate::links::source_roots(&doc, &drift_core::LinkSource::Point(point));
    assert!(s.source.iter().all(|c| roots.contains(c)));
}

/// Joined to both ends of what is there, one curve is still the whole path; and two between the
/// same points close, whatever else ends there.
#[test]
fn a_path_of_one_curve_takes_in_nothing_it_is_joined_to() {
    let mut doc = Document::new();
    let p = [(0., 0.), (0., 900.), (700., 900.), (700., 0.)].map(|p| doc.add_point(p.into()));
    let u: Vec<_> = (0..3)
        .map(|k| doc.add_line(p[k], p[k + 1]).unwrap())
        .collect();
    let foot = doc.add_line(p[3], p[0]).unwrap();
    assert_eq!(path_now(&doc, &[foot]), Some((vec![(foot, true)], false)));
    let over = doc.add_line(p[1], p[0]).unwrap();
    assert_eq!(path_now(&doc, &[over]), Some((vec![(over, true)], false)));
    let bow = doc.add_point((300.0, 450.0).into());
    let arc = doc.add_arc(bow, p[0], p[1]).unwrap();
    assert_eq!(
        path_now(&doc, &[arc, u[0]]),
        Some((vec![(arc, true), (u[0], false)], true))
    );
}

/// A ring trimmed to an arc while its trim doesn't fit is on its side still once it does.
#[test]
fn a_ring_made_an_arc_keeps_its_side_through_a_time_it_cannot_be_made() {
    let mut doc = Document::new();
    let slim = doc.add_block(profile(&[0.0, 60.0]));
    let c = doc.add_point((0.0, 0.0).into());
    let ring = doc.add_circle(c, 500.0).unwrap();
    // Inside it.
    let id = doc
        .add_sweep(Sweep::new(vec![ring], Side::Right, slim))
        .unwrap();
    regenerate(&mut doc);
    let far = |doc: &Document| {
        let curves = doc.sweep(id).unwrap().made.curves.values();
        let shapes = curves.filter_map(|c| doc.shape(*c));
        shapes.map(|s| s.bounds().max.y).fold(0.0, f64::max)
    };
    assert!((far(&doc) - 500.0).abs() < 1e-9);
    let ends = [(500.0, 0.0), (-500.0, 0.0)].map(|p| doc.add_point(p.into()));
    let arc = EntityKind::Arc {
        center: c,
        start: ends[0],
        end: ends[1],
    };
    doc.set_entity_kind(ring, arc).unwrap();
    let mut s = doc.sweep(id).unwrap().clone();
    s.reveal = drift_core::Amount::new(600.0);
    doc.set_sweep(id, s).unwrap();
    for _ in 0..3 {
        assert_eq!(regenerate(&mut doc).notices.len(), 1);
    }
    let mut s = doc.sweep(id).unwrap().clone();
    s.reveal = drift_core::Amount::new(0.0);
    doc.set_sweep(id, s).unwrap();
    assert!(regenerate(&mut doc).notices.is_empty());
    assert!((far(&doc) - 500.0).abs() < 1e-9);
    assert!(!regenerate(&mut doc).changed);
}
