//! Linked views in the editor: guides brought up to date on opening, held by every edit, and
//! sources found again through the edits that change what their walls are.

use drift_core::{
    Constraint, DVec2, Document, EntityId, LayerId, Link, LinkId, LinkSource, LinkedView, Path,
    ViewPlace, ViewRange, Wall, WallId,
};
use drift_geom::links::{Broken, Names, point_source, regenerate, source_place};

use crate::editor::Editor;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Drawn 4 m below what it looks up at, at the same x.
fn view() -> LinkedView {
    LinkedView {
        from: ViewPlace::new(v(0.0, 0.0), DVec2::X).unwrap(),
        to: ViewPlace::new(v(0.0, -4000.0), DVec2::X).unwrap(),
        reach: [0.0, 3000.0],
        mark: None,
        range: ViewRange {
            near: 0.0,
            depth: 5000.0,
            crop: [-1000.0, 5000.0],
        },
        auto: false,
    }
}

/// A 100 mm wall along `points`, as one step.
fn wall(ed: &mut Editor, points: &[DVec2], closed: bool) -> WallId {
    ed.doc.begin();
    let ps: Vec<EntityId> = points.iter().map(|p| ed.doc.add_point(*p)).collect();
    let ring: Vec<EntityId> = ps.iter().chain(closed.then_some(&ps[0])).copied().collect();
    let curves = ring
        .windows(2)
        .map(|w| ed.doc.add_line(w[0], w[1]).unwrap())
        .collect();
    let path = ed.doc.add_path(Path { curves, closed }).unwrap();
    let wall = Wall::new(path, 100.0, LayerId::DEFAULT);
    let id = ed.doc.add_wall(wall).unwrap();
    assert!(ed.commit("Wall"));
    id
}

/// The sources at the corners walls made at `places`.
fn sources(ed: &Editor, places: &[DVec2]) -> Vec<LinkSource> {
    let names = Names::of(&ed.doc);
    let made = ed.doc.generated_entities();
    let source = |at: &DVec2| {
        let mut here = made
            .iter()
            .filter(|id| ed.doc.point(**id).is_ok_and(|p| p.distance(*at) < 1e-6));
        here.find_map(|id| point_source(&ed.doc, &names, *id))
            .unwrap_or_else(|| panic!("no source at {at}"))
    };
    places.iter().map(source).collect()
}

/// Where `sources` are now, as links made when `since` was the drawing's last id find them.
fn found(ed: &Editor, sources: &[LinkSource], since: EntityId) -> Vec<Result<DVec2, Broken>> {
    let names = Names::of(&ed.doc);
    sources
        .iter()
        .map(|s| source_place(&ed.doc, &names, &view(), s, Some(since)))
        .collect()
}

fn last_id(ed: &Editor) -> EntityId {
    ed.doc.iter().map(|(id, _)| id).max().unwrap()
}

fn assert_found(ed: &Editor, sources: &[LinkSource], since: EntityId, places: &[DVec2]) {
    for (got, want) in found(ed, sources, since).into_iter().zip(places) {
        assert!(
            got.is_ok_and(|p| p.distance(*want) < 1e-6),
            "{got:?}, not {want}"
        );
    }
}

/// Splitting a run at its corner makes two walls; opening a ring numbers its segments anew.
/// Every corner keeps its name, and goes on following.
#[test]
fn corners_keep_their_names_when_walls_are_split() {
    for (closed, at) in [
        (false, [v(0.0, -50.0), v(4050.0, -50.0), v(4050.0, 3000.0)]),
        (true, [v(50.0, 50.0), v(4050.0, -50.0), v(4050.0, 3050.0)]),
    ] {
        let mut ed = Editor::default();
        let mut points = vec![v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)];
        if closed {
            points.push(v(0.0, 3000.0));
        }
        let w = wall(&mut ed, &points, closed);
        let (s, since) = (sources(&ed, &at), last_id(&ed));
        assert!(ed.split_wall(w, 0));
        assert_found(&ed, &s, since, &at);
        let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
        ed.set_wall_thickness(&walls, "200").unwrap();
        // (50 further out from the centreline, each way it was.)
        let out = |p: DVec2| {
            let off = |x: f64, on: [f64; 2]| {
                on.into_iter()
                    .find(|c| ((x - c).abs() - 50.0).abs() < 1e-6)
                    .map_or(x, |c| 2.0 * x - c)
            };
            v(off(p.x, [0.0, 4000.0]), off(p.y, [0.0, 3000.0]))
        };
        assert_found(&ed, &s, since, &at.map(out));
        assert!(ed.undo() && ed.undo());
        assert_found(&ed, &s, since, &at);
    }
}

/// A cut in a wall's centreline moves the far end, a T and a crossing onto a new curve.
#[test]
fn corners_keep_their_names_when_the_centreline_is_cut() {
    let mut ed = Editor::default();
    let host = wall(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)], false);
    wall(&mut ed, &[v(3000.0, 2000.0), v(3000.0, 0.0)], false);
    wall(&mut ed, &[v(1000.0, -2000.0), v(1000.0, 2000.0)], false);
    let at = [
        v(2950.0, 50.0),
        v(1050.0, -50.0),
        v(950.0, 50.0),
        v(4000.0, 50.0),
        v(0.0, -50.0),
    ];
    let (s, since) = (sources(&ed, &at), last_id(&ed));
    for cut in [2000.0, 500.0] {
        let curve = ed.wall_curves(host)[0];
        ed.split_at(curve, v(cut, 0.0)).expect("cut");
        assert_found(&ed, &s, since, &at);
        assert!(ed.undo());
        assert_found(&ed, &s, since, &at);
    }
}

/// A T whose stem gets another poché butts instead of joining, at the same corners.
#[test]
fn a_tees_corners_keep_their_names_when_it_butts() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)], false);
    let stem = wall(&mut ed, &[v(2000.0, 2000.0), v(2000.0, 0.0)], false);
    let at = [v(1950.0, 50.0), v(2050.0, 50.0)];
    let (s, since) = (sources(&ed, &at), last_id(&ed));
    assert!(ed.set_wall_poche(&[stem], None));
    assert_found(&ed, &s, since, &at);
    assert!(ed.set_wall_poche(&[stem], Some(drift_core::FillStyle::solid())));
    assert_found(&ed, &s, since, &at);
}

/// An arc wall crossed twice, cut between the crossings: each is the first on its piece now,
/// and each corner is found where it was.
#[test]
fn crossings_cut_apart_keep_their_names() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [c, a, b] = [v(0.0, 0.0), v(2000.0, 0.0), v(-2000.0, 0.0)].map(|p| ed.doc.add_point(p));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    let curves = vec![arc];
    let path = Path {
        curves,
        closed: false,
    };
    let path = ed.doc.add_path(path).unwrap();
    let w = Wall::new(path, 100.0, LayerId::DEFAULT);
    ed.doc.add_wall(w).unwrap();
    assert!(ed.commit("Wall"));
    wall(&mut ed, &[v(-3000.0, 1000.0), v(3000.0, 1000.0)], false);
    // Every corner at the crossings: four at each.
    let names = Names::of(&ed.doc);
    let corners: Vec<(LinkSource, DVec2)> = (ed.doc.generated_entities().into_iter())
        .filter_map(|id| {
            let at = ed.doc.point(id).ok()?;
            let near = at.y > 900.0 && at.y < 1100.0 && at.x.abs() < 2000.0;
            Some((point_source(&ed.doc, &names, id).filter(|_| near)?, at))
        })
        .filter(|(s, _)| matches!(s, LinkSource::Corner(_)))
        .collect();
    assert_eq!(corners.len(), 8);
    let (s, at): (Vec<_>, Vec<_>) = corners.into_iter().unzip();
    let since = last_id(&ed);
    ed.split_at(arc, v(0.0, 2000.0)).expect("cut");
    assert_found(&ed, &s, since, &at);
}

/// A crossing that is gone isn't the same two walls' crossing somewhere else.
#[test]
fn a_crossing_that_is_gone_is_not_another() {
    let mut ed = Editor::default();
    let legs = [
        v(0.0, -500.0),
        v(0.0, 3000.0),
        v(4000.0, 3000.0),
        v(4000.0, -500.0),
    ];
    let u = wall(&mut ed, &legs, false);
    wall(&mut ed, &[v(-1000.0, 1000.0), v(5000.0, 1000.0)], false);
    let (s, since) = (sources(&ed, &[v(50.0, 1050.0)]), last_id(&ed));
    // The first leg is drawn up past the other wall; the second still crosses it.
    let leg = ed.wall_curves(u)[0];
    let end = ed.doc.get(leg).unwrap().kind.ends().unwrap()[0];
    ed.doc.begin();
    ed.doc.set_point(end, v(0.0, 2000.0)).unwrap();
    assert!(ed.commit("Move"));
    assert_eq!(found(&ed, &s, since), [Err(Broken::Gone)]);
}

/// A line drawn from a guide's end and made a wall takes the point, and the guide gets one of
/// its own: the drawing still saves, opens and follows.
#[test]
fn a_wall_made_from_a_guides_end_leaves_a_drawing_that_opens() {
    let (doc, p, y, _) = drawing(700.0);
    let guide = doc.link(y).unwrap().made.unwrap();
    let mut ed = Editor::new(doc);
    ed.doc.begin();
    let far = ed.doc.add_point(v(3000.0, -4000.0));
    let line = ed.doc.add_line(guide.a, far).unwrap();
    assert!(ed.commit("Line"));
    ed.walls_from_curves(&[line]).unwrap();
    let now = ed.doc.link(y).unwrap().made.unwrap();
    assert_ne!(now.a, guide.a, "the wall has the point");
    ed.doc.set_point(p, v(800.0, 300.0)).unwrap();
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).expect("opens");
    let ed = Editor::new(doc);
    assert_eq!(ed.doc.point(now.a), Ok(v(800.0, -4000.0)));
    assert_eq!(ed.doc.point(guide.a), Ok(v(700.0, -4000.0)));
}

/// Opening a drawing brings along what is drawn on a guide that moved, and what the next view
/// makes of that.
#[test]
fn opening_brings_what_is_drawn_on_guides_along() {
    let (mut doc, p, y, own) = drawing(700.0);
    let first = doc.link(y).unwrap().made.unwrap();
    let mut next = view();
    next.to = ViewPlace::new(v(0.0, -9000.0), DVec2::X).unwrap();
    let z = doc.add_linked_view(next).unwrap();
    let y2 = doc
        .add_link(Link::new(z, LinkSource::Point(own[1])))
        .unwrap();
    regenerate(&mut doc);
    let second = doc.link(y2).unwrap().made.unwrap();
    doc.set_point(p, v(800.0, 300.0)).unwrap();
    let ed = Editor::new(doc);
    for id in [first.a, first.b, own[1], own[2], second.a, second.b] {
        let x = ed.doc.point(id).unwrap().x;
        assert!((x - 800.0).abs() < 1e-6, "{id} at {x}");
    }
}

/// A drawing with a point at (`x`, 300), a guide for it, and a line held on the guide.
fn drawing(x: f64) -> (Document, EntityId, LinkId, [EntityId; 3]) {
    let mut doc = Document::new();
    let p = doc.add_point(v(x, 300.0));
    let z = doc.add_linked_view(view()).unwrap();
    let y = doc.add_link(Link::new(z, LinkSource::Point(p))).unwrap();
    regenerate(&mut doc);
    let guide = doc.link(y).unwrap().made.unwrap();
    let a = doc.add_point(v(x, -3500.0));
    let b = doc.add_point(v(x, -2000.0));
    let l = doc.add_line(a, b).unwrap();
    doc.add_constraint(Constraint::Collinear {
        a: guide.line,
        b: l,
    })
    .unwrap();
    (doc, p, y, [l, a, b])
}

/// A guide edited outside its link is put back on opening, and it is said; one in place is
/// left alone and nothing is said; one whose source is gone stays, and it is said.
#[test]
fn opening_brings_guides_up_to_date() {
    let (doc, p, y, _) = drawing(700.0);
    let guide = doc.link(y).unwrap().made.unwrap();
    let ed = Editor::new(doc.clone());
    assert_eq!(ed.doc, doc);
    assert_eq!(ed.out.info, None);

    let mut moved = doc.clone();
    moved.set_point(guide.a, v(650.0, -4000.0)).unwrap();
    let ed = Editor::new(moved);
    assert_eq!(ed.doc.point(guide.a), Ok(v(700.0, -4000.0)));
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Linked views were brought up to date: 1 guide")
    );

    let mut gone = doc.clone();
    gone.delete([p]);
    let ed = Editor::new(gone);
    assert_eq!(ed.doc.point(guide.a), Ok(v(700.0, -4000.0)));
    let said = ed.out.info.unwrap_or_default();
    assert!(said.starts_with("1 guide of linked views can't"), "{said}");
}

/// With nothing told to the solver or the editor, a link's guide is held: a typed distance
/// moves what is drawn against it, an edit of the guide is undone, and a range changed in one
/// step comes back in one.
#[test]
fn a_links_guide_is_held_and_its_view_undoes_alone() {
    let (doc, _, y, own) = drawing(700.0);
    let mut ed = Editor::new(doc);
    let guide = ed.doc.link(y).unwrap().made.unwrap();
    let ends = |ed: &Editor| [guide.a, guide.b].map(|id| ed.doc.point(id).unwrap());
    let was = ends(&ed);
    let far = ed.doc.add_point(v(900.0, -3000.0));
    ed.add_constraints(
        "Distance",
        &[Constraint::PointLineDistance {
            point: far,
            line: guide.line,
            value: 250.0,
        }],
    )
    .unwrap();
    assert!((ed.doc.point(far).unwrap().x - 950.0).abs() < 1e-6);
    assert_eq!(ends(&ed), was);

    ed.doc.begin();
    ed.doc.set_point(guide.a, v(0.0, 0.0)).unwrap();
    ed.commit("Move");
    assert_eq!(ends(&ed), was, "undone");
    assert!((ed.doc.point(own[1]).unwrap().x - 700.0).abs() < 1e-6);

    let z = ed.doc.link(y).unwrap().view;
    let before = ed.doc.clone();
    let mut wider = view();
    wider.range.crop[1] = 9000.0;
    ed.doc.begin();
    ed.doc.set_linked_view(z, wider).unwrap();
    assert!(ed.commit("Change view range"));
    assert_eq!(ed.doc.linked_view(z), Some(&wider));
    assert!(ed.undo());
    assert!(ed.doc == before);
    assert!(ed.redo());
    assert_eq!(ed.doc.linked_view(z), Some(&wider));
}
