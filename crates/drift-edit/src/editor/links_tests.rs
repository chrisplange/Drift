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

fn found(ed: &Editor, sources: &[LinkSource]) -> Vec<Result<DVec2, Broken>> {
    let names = Names::of(&ed.doc);
    sources
        .iter()
        .map(|s| source_place(&ed.doc, &names, &view(), s))
        .collect()
}

fn assert_found(ed: &Editor, sources: &[LinkSource], places: &[DVec2]) {
    for (got, want) in found(ed, sources).into_iter().zip(places) {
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
        let s = sources(&ed, &at);
        assert!(ed.split_wall(w, 0));
        assert_found(&ed, &s, &at);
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
        assert_found(&ed, &s, &at.map(out));
        assert!(ed.undo() && ed.undo());
        assert_found(&ed, &s, &at);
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
    let s = sources(&ed, &at);
    for cut in [2000.0, 500.0] {
        let curve = ed.wall_curves(host)[0];
        ed.split_at(curve, v(cut, 0.0)).expect("cut");
        assert_found(&ed, &s, &at);
        assert!(ed.undo());
        assert_found(&ed, &s, &at);
    }
}

/// A T whose stem gets another poché butts instead of joining, at the same corners.
#[test]
fn a_tees_corners_keep_their_names_when_it_butts() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)], false);
    let stem = wall(&mut ed, &[v(2000.0, 2000.0), v(2000.0, 0.0)], false);
    let at = [v(1950.0, 50.0), v(2050.0, 50.0)];
    let s = sources(&ed, &at);
    assert!(ed.set_wall_poche(&[stem], None));
    assert_found(&ed, &s, &at);
    assert!(ed.set_wall_poche(&[stem], Some(drift_core::FillStyle::solid())));
    assert_found(&ed, &s, &at);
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
