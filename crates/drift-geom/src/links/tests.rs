//! Sources named by what lasts, found again after edits, and the guides put where they are.

use drift_core::{Hand, Opening, OpeningAt, Path, SegEnd, Side, ViewPlace, ViewRange, Wall};
use proptest::prelude::*;

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A view from the origin looking up, its right along +x, drawn 4 m below at the same x.
fn below() -> LinkedView {
    LinkedView {
        from: ViewPlace::new(v(0.0, 0.0), DVec2::X).unwrap(),
        to: ViewPlace::new(v(0.0, -4000.0), DVec2::X).unwrap(),
        reach: [0.0, 3000.0],
        mark: None,
        range: ViewRange {
            near: 0.0,
            depth: 5000.0,
            crop: [-1000.0, 9000.0],
        },
        auto: false,
    }
}

/// Lines through `points` (closed back to the first when asked), and those points.
fn run(doc: &mut Document, points: &[DVec2], closed: bool) -> (Vec<EntityId>, Vec<EntityId>) {
    let ps: Vec<EntityId> = points.iter().map(|p| doc.add_point(*p)).collect();
    let ring = ps.iter().chain(closed.then_some(&ps[0]));
    let ring: Vec<EntityId> = ring.copied().collect();
    let lines = ring
        .windows(2)
        .map(|w| doc.add_line(w[0], w[1]).unwrap())
        .collect();
    (lines, ps)
}

fn wall(doc: &mut Document, points: &[DVec2], closed: bool, t: f64) -> (WallId, Vec<EntityId>) {
    let (curves, ps) = run(doc, points, closed);
    let path = doc.add_path(Path { curves, closed }).unwrap();
    (
        doc.add_wall(Wall::new(path, t, LayerId::DEFAULT)).unwrap(),
        ps,
    )
}

/// The made point nearest `at`, which must be there.
fn made_at(doc: &Document, at: DVec2) -> EntityId {
    let made = doc.generated_entities();
    made.into_iter()
        .find(|id| doc.point(*id).is_ok_and(|p| p.distance(at) < 1e-6))
        .unwrap_or_else(|| panic!("nothing made at {at}"))
}

fn source_at(doc: &Document, at: DVec2) -> LinkSource {
    point_source(doc, &Names::of(doc), made_at(doc, at)).expect("a source")
}

fn place(doc: &Document, s: &LinkSource) -> Result<DVec2, Broken> {
    source_place(doc, &Names::of(doc), &below(), s, None)
}

fn assert_at(doc: &Document, s: &LinkSource, at: DVec2) {
    let p = place(doc, s).expect("found");
    assert!(p.distance(at) < 1e-6, "{p} is not {at}: {s:?}");
}

/// An L with a T on it of another thickness, a wall crossing the T, a ring, and a curved wall.
fn net() -> Document {
    let mut doc = Document::new();
    let l = [v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)];
    let (l, _) = wall(&mut doc, &l, false, 200.0);
    let (t, _) = wall(&mut doc, &[v(2000.0, 2500.0), v(2000.0, 0.0)], false, 100.0);
    let mut stem = doc.wall(t).unwrap().clone();
    stem.ends[1].tee = Some((l, 0));
    doc.set_wall(t, stem).unwrap();
    wall(
        &mut doc,
        &[v(1000.0, 1500.0), v(3000.0, 1500.0)],
        false,
        100.0,
    );
    let ring = [
        v(6000.0, 0.0),
        v(8000.0, 0.0),
        v(8000.0, 2000.0),
        v(6000.0, 2000.0),
    ];
    wall(&mut doc, &ring, true, 100.0);
    let [c, a, b] = [v(10000.0, 0.0), v(11000.0, 0.0), v(9000.0, 0.0)].map(|p| doc.add_point(p));
    let arc = doc.add_arc(c, a, b).unwrap();
    let path = doc
        .add_path(Path {
            curves: vec![arc],
            closed: false,
        })
        .unwrap();
    doc.add_wall(Wall::new(path, 150.0, LayerId::DEFAULT))
        .unwrap();
    crate::walls::regenerate(&mut doc);
    doc
}

#[test]
fn every_corner_walls_make_has_a_name_that_gives_it_back() {
    let doc = net();
    let names = Names::of(&doc);
    let mut corners = 0;
    for (_, w) in doc.walls() {
        for (key, id) in &w.made.points {
            let s = point_source(&doc, &names, *id).unwrap_or_else(|| panic!("{key:?}"));
            if let CornerKey::Centre(..) = key {
                assert_eq!(place(&doc, &s), Ok(v(10000.0, 0.0)));
                continue;
            }
            corners += 1;
            assert_eq!(source_point(&doc, &names, &s, None), Some(*id), "{key:?}");
        }
    }
    assert!(corners > 20, "{corners}");
}

/// A free end's corner, once the end is joined to another wall, is where its face stops now;
/// let go again, it is the end's corner again.
#[test]
fn a_free_ends_corner_follows_its_face_into_a_join() {
    let mut doc = Document::new();
    let (_, ps) = wall(&mut doc, &[v(0.0, 0.0), v(4000.0, 0.0)], false, 100.0);
    crate::walls::regenerate(&mut doc);
    let (upper, lower) = (
        source_at(&doc, v(4000.0, 50.0)),
        source_at(&doc, v(4000.0, -50.0)),
    );
    let up = doc.add_point(v(4000.0, 3000.0));
    let line = doc.add_line(ps[1], up).unwrap();
    let path = doc
        .add_path(Path {
            curves: vec![line],
            closed: false,
        })
        .unwrap();
    let branch = doc
        .add_wall(Wall::new(path, 100.0, LayerId::DEFAULT))
        .unwrap();
    crate::walls::regenerate(&mut doc);
    assert_at(&doc, &upper, v(3950.0, 50.0));
    assert_at(&doc, &lower, v(4050.0, -50.0));
    let made = doc
        .wall(branch)
        .unwrap()
        .made
        .entities()
        .collect::<Vec<_>>();
    doc.delete([line].into_iter().chain(made));
    crate::walls::regenerate(&mut doc);
    assert_at(&doc, &upper, v(4000.0, 50.0));
    assert_at(&doc, &lower, v(4000.0, -50.0));
}

/// A name never gives another wall's corner that happens to be where its own was.
#[test]
fn a_corner_that_is_gone_is_not_another_walls() {
    let mut doc = Document::new();
    let (first, _) = wall(&mut doc, &[v(0.0, 0.0), v(4000.0, 0.0)], false, 100.0);
    crate::walls::regenerate(&mut doc);
    let s = source_at(&doc, v(4000.0, 50.0));
    let centre = doc.path(doc.wall(first).unwrap().centre).unwrap().curves[0];
    doc.delete([centre]);
    wall(&mut doc, &[v(0.0, 0.0), v(4000.0, 0.0)], false, 100.0);
    crate::walls::regenerate(&mut doc);
    made_at(&doc, v(4000.0, 50.0));
    assert_eq!(place(&doc, &s), Err(Broken::Gone));
}

#[test]
fn jambs_are_named_by_their_opening_and_follow_its_width() {
    let mut doc = Document::new();
    let (w, _) = wall(&mut doc, &[v(0.0, 0.0), v(4000.0, 0.0)], false, 100.0);
    let mut door = Opening::new(w, 0, 900.0);
    door.at = OpeningAt::From {
        end: SegEnd::Start,
        offset: 1000.0,
        expr: None,
    };
    door.hand = Hand::Left;
    let o = doc.add_opening(door.clone()).unwrap();
    crate::walls::regenerate(&mut doc);
    for (n, x) in [(0, 1000.0), (1, 1900.0)] {
        for (face, y) in [(WallFace::Left, 50.0), (WallFace::Right, -50.0)] {
            let want = LinkSource::Jamb {
                opening: o,
                n,
                face,
            };
            assert_eq!(source_at(&doc, v(x, y)), want);
        }
    }
    let s = source_at(&doc, v(1900.0, 50.0));
    door.width = 1200.0;
    doc.set_opening(o, door).unwrap();
    crate::walls::regenerate(&mut doc);
    assert_at(&doc, &s, v(2200.0, 50.0));
    doc.remove_opening(o);
    crate::walls::regenerate(&mut doc);
    assert_eq!(place(&doc, &s), Err(Broken::Gone));
}

#[test]
fn edges_are_the_furthest_points_the_curve_reaches() {
    let mut doc = Document::new();
    let edge = |curve, right| LinkSource::Edge { curve, right };
    let c = doc.add_point(v(10.0, 20.0));
    let circle = doc.add_circle(c, 5.0).unwrap();
    assert_at(&doc, &edge(circle, true), v(15.0, 20.0));
    assert_at(&doc, &edge(circle, false), v(5.0, 20.0));
    // An arc over the top right: its sweep has the right edge, not the left.
    let [s, e] = [v(13.0, 16.0), v(10.0, 25.0)].map(|p| doc.add_point(p));
    let arc = doc.add_arc(c, s, e).unwrap();
    assert_at(&doc, &edge(arc, true), v(15.0, 20.0));
    assert_eq!(place(&doc, &edge(arc, false)), Err(Broken::OffCurve));
    // Its start past the edge: it no longer reaches it.
    doc.set_point(s, v(13.0, 24.0)).unwrap();
    assert_eq!(place(&doc, &edge(arc, true)), Err(Broken::OffCurve));
    assert_eq!(place(&doc, &edge(c, true)), Err(Broken::Gone), "a point");
    doc.delete([arc]);
    assert_eq!(place(&doc, &edge(arc, true)), Err(Broken::Gone));
}

#[test]
fn a_turned_ellipses_edge_is_its_furthest_point() {
    for (angle, flip) in [(0.0, 1.0), (0.4, 1.0), (2.0, -1.0), (-2.9, 1.0)] {
        let mut doc = Document::new();
        let u = DVec2::from_angle(angle);
        let (a, b) = (u * 20.0, u.perp() * 8.0 * flip);
        let c = v(3.0, -4.0);
        let [centre, major, minor] = [c, c + a, c + b].map(|p| doc.add_point(p));
        let curve = doc.add_ellipse(centre, major, minor).unwrap();
        for (right, sign) in [(true, 1.0), (false, -1.0)] {
            let furthest = (0..100_000)
                .map(|k| {
                    let t = f64::from(k) * std::f64::consts::TAU / 100_000.0;
                    (c + a * t.cos() + b * t.sin()).x * sign
                })
                .fold(f64::NEG_INFINITY, f64::max);
            let p = place(&doc, &LinkSource::Edge { curve, right }).unwrap();
            assert!((p.x * sign - furthest).abs() < 1e-6, "{angle} {right}");
            // (And it is on the ellipse.)
            let d = p - c;
            let on = (d.dot(u) / 20.0).powi(2) + (d.dot(u.perp()) / 8.0).powi(2);
            assert!((on - 1.0).abs() < 1e-9);
        }
    }
}

/// An offset's corners are named by the source's points, round a closed chain and along an
/// open one, and follow the distance; cut the chain open and the names still hold.
#[test]
fn offset_corners_are_named_by_the_points_they_stand_opposite() {
    for closed in [true, false] {
        let mut doc = Document::new();
        let square = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 80.0), v(0.0, 80.0)];
        let (lines, ps) = run(&mut doc, &square, closed);
        let x = doc
            .add_offset(Offset::new(lines, Side::Left, 10.0))
            .unwrap();
        crate::offsets::regenerate(&mut doc);
        let names = Names::default();
        let made: Vec<EntityId> = doc
            .offset(x)
            .unwrap()
            .made
            .points
            .values()
            .copied()
            .collect();
        assert_eq!(made.len(), 4);
        for id in made {
            let s = point_source(&doc, &names, id).expect("a source");
            assert!(matches!(s, LinkSource::OffsetVertex { offset, .. } if offset == x));
        }
        let corner = LinkSource::OffsetVertex {
            offset: x,
            at: ps[1],
            leaving: true,
        };
        assert_at(&doc, &corner, v(90.0, 10.0));
        let mut o = doc.offset(x).unwrap().clone();
        o.distance = 20.0;
        doc.set_offset(x, o).unwrap();
        crate::offsets::regenerate(&mut doc);
        assert_at(&doc, &corner, v(80.0, 20.0));
        // Its open end is never taken for the chain's other end.
        let end = |leaving| LinkSource::OffsetVertex {
            offset: x,
            at: ps[0],
            leaving,
        };
        let at = if closed { v(20.0, 20.0) } else { v(0.0, 20.0) };
        assert_at(&doc, &end(true), at);
        assert_at(&doc, &end(false), at);
        doc.delete([ps[1]]);
        crate::offsets::regenerate(&mut doc);
        assert_eq!(place(&doc, &corner), Err(Broken::Gone));
    }
}

/// A view's guides are made on the first layer as construction, follow their sources, are
/// left alone when in place, and stay where they are, broken, when their source goes.
#[test]
fn guides_follow_their_sources_or_break_where_they_are() {
    let mut doc = Document::new();
    let p = doc.add_point(v(700.0, 300.0));
    let other = doc.add_layer(drift_core::Layer::new("Other"));
    doc.set_current_layer(other).unwrap();
    let view = doc.add_linked_view(below()).unwrap();
    let l = doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
    let report = regenerate(&mut doc);
    assert_eq!((report.created, report.moved), (1, 0));
    let made = doc.link(l).unwrap().made.unwrap();
    let ends = |doc: &Document| [made.a, made.b].map(|id| doc.point(id).unwrap());
    assert_eq!(ends(&doc), [v(700.0, -4000.0), v(700.0, -1000.0)]);
    let e = doc.get(made.line).unwrap();
    assert_eq!(
        (e.style, e.layer),
        (LineKind::Construction, LayerId::DEFAULT)
    );

    let revision = doc.revision();
    assert_eq!(regenerate(&mut doc), Report::default());
    assert_eq!(doc.revision(), revision, "nothing touched");

    doc.set_point(p, v(815.5, 900.0)).unwrap();
    assert_eq!(regenerate(&mut doc).moved, 1);
    let there = [v(815.5, -4000.0), v(815.5, -1000.0)];
    assert_eq!(ends(&doc), there);

    doc.delete([p]);
    let report = regenerate(&mut doc);
    assert_eq!(report.broken, [(l, Broken::Gone)]);
    assert!(!report.changed);
    assert_eq!(ends(&doc), there);
    assert_eq!(doc.link(l).unwrap().made, Some(made));

    // A link that never had a guide and can't have one isn't kept.
    let none = doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
    assert_eq!(regenerate(&mut doc).dropped, 1);
    assert_eq!(doc.link(none), None);
}

/// Where a guide would be too far out for its length to show, it stays where it was.
#[test]
fn a_guide_with_no_place_stays() {
    let mut doc = Document::new();
    let p = doc.add_point(v(1.0, 0.0));
    let view = doc.add_linked_view(below()).unwrap();
    let l = doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
    regenerate(&mut doc);
    let made = doc.link(l).unwrap().made.unwrap();
    doc.set_linked_view(
        view,
        LinkedView {
            to: ViewPlace::new(v(0.0, 1e300), DVec2::X).unwrap(),
            ..below()
        },
    )
    .unwrap();
    assert_eq!(regenerate(&mut doc).broken, [(l, Broken::NoPlace)]);
    assert_eq!(doc.point(made.a), Ok(v(1.0, -4000.0)));
}

/// A guide isn't a source: nothing in a view can be made to follow the view.
#[test]
fn a_guides_end_is_no_source() {
    let mut doc = Document::new();
    let p = doc.add_point(v(1.0, 0.0));
    let view = doc.add_linked_view(below()).unwrap();
    let l = doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
    regenerate(&mut doc);
    let made = doc.link(l).unwrap().made.unwrap();
    let names = Names::default();
    assert_eq!(point_source(&doc, &names, made.a), None);
    assert_eq!(
        point_source(&doc, &names, p),
        Some(LinkSource::Point(p)),
        "its source is one"
    );
}

/// What is on a locked layer isn't taken along: the guide stays, and says why. Its own layer
/// being locked is nothing to it.
#[test]
fn a_guide_joined_to_locked_geometry_stays() {
    let mut doc = Document::new();
    let p = doc.add_point(v(700.0, 300.0));
    let view = doc.add_linked_view(below()).unwrap();
    let l = doc.add_link(Link::new(view, LinkSource::Point(p))).unwrap();
    regenerate(&mut doc);
    let made = doc.link(l).unwrap().made.unwrap();
    let lock = |doc: &mut Document, id| {
        let mut layer = doc.layer(id).unwrap().clone();
        layer.locked = true;
        doc.set_layer(id, layer);
    };
    lock(&mut doc, LayerId::DEFAULT);
    doc.set_point(p, v(800.0, 300.0)).unwrap();
    assert_eq!(regenerate(&mut doc).moved, 1);

    let end = doc.add_point(v(0.0, -2000.0));
    let line = doc.add_line(made.b, end).unwrap();
    let other = doc.add_layer(drift_core::Layer::new("Other"));
    doc.set_entity_layer(line, other).unwrap();
    lock(&mut doc, other);
    doc.set_point(p, v(900.0, 300.0)).unwrap();
    let report = regenerate(&mut doc);
    assert_eq!(report.broken, [(l, Broken::Locked)]);
    assert!(!report.changed);
    assert_eq!(
        doc.point(made.a),
        Ok(v(800.0, -4000.0)),
        "neither end moved"
    );
}

/// A block copy's geometry has ids of its own only while something measures it.
#[test]
fn a_block_copys_point_is_no_source() {
    use drift_core::{Block, BlockRef, BlockSpot, Instance};
    let mut doc = Document::new();
    let block = doc.add_block(Block {
        name: "Chair".into(),
        ..Default::default()
    });
    let copy = doc.add_instance(Instance::new(block, v(5.0, 5.0))).unwrap();
    let id = doc
        .block_ref(BlockRef {
            copy,
            curve: BlockRef::BOX,
            spot: BlockSpot::Insert,
        })
        .unwrap();
    assert_eq!(doc.point(id), Ok(v(5.0, 5.0)));
    assert_eq!(point_source(&doc, &Names::default(), id), None);
    let view = doc.add_linked_view(below()).unwrap();
    assert!(
        doc.add_link(Link::new(view, LinkSource::Point(id)))
            .is_err()
    );
}

proptest! {
    /// At any plan angle and target rotation: a guide is square to the target's direction,
    /// as long as the view's reach, and as far along as its source is along the plan's.
    #[test]
    fn a_guide_is_as_far_along_as_its_source(
        (from, look, to, turn) in (-1e4..1e4f64, 0.0..6.3f64, -1e4..1e4f64, 0.0..6.3f64),
        (x, y) in (-1e4..1e4f64, -1e4..1e4f64),
    ) {
        let view = LinkedView {
            from: ViewPlace::new(v(from, -from), DVec2::from_angle(look)).unwrap(),
            to: ViewPlace::new(v(to, 2.0 * to), DVec2::from_angle(turn)).unwrap(),
            ..below()
        };
        let mut doc = Document::new();
        let p = doc.add_point(v(x, y));
        let z = doc.add_linked_view(view).unwrap();
        let l = doc.add_link(Link::new(z, LinkSource::Point(p))).unwrap();
        regenerate(&mut doc);
        let made = doc.link(l).unwrap().made.unwrap();
        let [a, b] = [made.a, made.b].map(|id| doc.point(id).unwrap());
        let s = (v(x, y) - view.from.at).dot(DVec2::from_angle(look));
        for q in [a, b] {
            prop_assert!(((q - view.to.at).dot(view.to.along) - s).abs() < 1e-7);
        }
        prop_assert!((a.distance(b) - 3000.0).abs() < 1e-7);
    }
}
