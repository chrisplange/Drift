//! Linked views in the editor: guides brought up to date on opening, held by every edit, and
//! sources found again through the edits that change what their walls are.

use drift_core::{
    ArrayBase, ArrayId, ArrayLayout, ArrayTies, Constraint, DVec2, Document, EntityId, EntityKind,
    LayerId, Link, LinkId, LinkSource, LinkedView, Path, PathSizing, Sizing, ViewPlace, ViewRange,
    Wall, WallId,
};
use drift_geom::links::{Broken, Names, point_source, regenerate, source_place};

use crate::editor::{EditError, Editor};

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

// ----- Following an edit (design note §6.1 and §5.3) ---------------------------------------------

/// Every guide is at its source to the bit, or its source can't be found, and it is broken for
/// that. (Whether one is broken for anything else, a test asks for itself.)
fn guides_follow(ed: &Editor) {
    let names = Names::of(&ed.doc);
    for (id, l) in ed.doc.links() {
        let made = l.made.expect("a guide");
        let why = ed.broken_links().get(&id);
        match drift_geom::links::wanted(&ed.doc, &names, l) {
            Ok(ends) => {
                assert_eq!(why, None, "{id}");
                assert!(
                    drift_geom::links::in_place(&ed.doc, made, ends, true),
                    "{id} isn't at its source"
                );
            }
            Err(e) => assert_eq!(why, Some(&e), "{id}"),
        }
    }
}

/// Every point and radius, to the bit.
fn bits(ed: &Editor) -> std::collections::BTreeMap<EntityId, [u64; 2]> {
    let of = |(id, e): (EntityId, &drift_core::Entity)| match e.kind {
        EntityKind::Point(p) => Some((id, [p.x.to_bits(), p.y.to_bits()])),
        EntityKind::Circle { radius, .. } => Some((id, [radius.to_bits(), 0])),
        _ => None,
    };
    ed.doc.iter().filter_map(of).collect()
}

/// Do `edit`, one undo step: guides follow, and undo and redo give both drawings to the bit.
fn step(ed: &mut Editor, edit: impl FnOnce(&mut Editor)) {
    let (was, was_bits, depth) = (ed.doc.clone(), bits(ed), ed.history.undo_depth());
    edit(ed);
    assert_eq!(ed.history.undo_depth(), depth + 1, "{:?}", ed.out.notice);
    guides_follow(ed);
    let (now, now_bits) = (ed.doc.clone(), bits(ed));
    let broken = ed.broken_links().clone();
    assert!(ed.undo());
    assert!(ed.doc == was && bits(ed) == was_bits, "undo");
    guides_follow(ed);
    assert!(ed.redo());
    assert!(ed.doc == now && bits(ed) == now_bits, "redo");
    assert_eq!(*ed.broken_links(), broken);
}

fn x(ed: &Editor, id: EntityId) -> f64 {
    ed.doc.point(id).unwrap().x
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn set_point(ed: &mut Editor, id: EntityId, to: DVec2) {
    ed.doc.begin();
    ed.doc.set_point(id, to).unwrap();
    assert!(ed.commit("Move"), "{:?}", ed.out.notice);
}

/// A linked view of `sources`, made in one step: their guides' lines.
fn link(ed: &mut Editor, view: LinkedView, sources: &[LinkSource]) -> Vec<EntityId> {
    ed.doc.begin();
    let z = ed.doc.add_linked_view(view).unwrap();
    let ids: Vec<LinkId> = sources
        .iter()
        .map(|s| ed.doc.add_link(Link::new(z, *s)).unwrap())
        .collect();
    assert!(ed.commit("Project"), "{:?}", ed.out.notice);
    ids.iter()
        .map(|id| ed.doc.link(*id).unwrap().made.unwrap().line)
        .collect()
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> [EntityId; 3] {
    ed.doc.begin();
    let (pa, pb) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let l = ed.doc.add_line(pa, pb).unwrap();
    assert!(ed.commit("Line"));
    [l, pa, pb]
}

fn on(point: EntityId, curve: EntityId) -> Constraint {
    Constraint::PointOnCurve { point, curve }
}

/// A plan line 500 to 1500 with a guide from each end, and a level line drawn across them.
struct Span {
    ed: Editor,
    plan: [EntityId; 3],
    guides: Vec<EntityId>,
    sill: [EntityId; 3],
}

fn span() -> Span {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let plan = line(&mut ed, v(500.0, 300.0), v(1500.0, 300.0));
    let ends = [plan[1], plan[2]].map(LinkSource::Point);
    let guides = link(&mut ed, view(), &ends);
    let sill = line(&mut ed, v(500.0, -2000.0), v(1500.0, -2000.0));
    let held = [
        on(sill[1], guides[0]),
        on(sill[2], guides[1]),
        Constraint::Horizontal { line: sill[0] },
    ];
    for c in held {
        ed.add_constraints("On", &[c]).unwrap();
    }
    Span {
        ed,
        plan,
        guides,
        sill,
    }
}

/// A size on the sill that only the plan's 1000 allows. (Not through the dimension tool: here
/// it says nothing new, and would be refused.)
fn hold_sill(s: &mut Span) {
    s.ed.doc.begin();
    let size = Constraint::Distance {
        a: s.sill[1],
        b: s.sill[2],
        value: 1000.0,
    };
    s.ed.doc.add_constraint(size).unwrap();
    assert!(s.ed.commit("Size"));
    assert!(s.ed.analysis().conflicts.is_empty());
}

fn size_by(ed: &mut Editor, c: Constraint, expr: &str) {
    let id = ed.add_dimension(c, None).unwrap();
    ed.doc.begin();
    ed.doc.set_expression(id, Some(expr.into()));
    assert!(ed.commit("Link"));
}

/// A source moved, by each way of moving one: its guide and what is drawn on it follow.
#[test]
fn a_moved_source_takes_its_view_along() {
    type Edit = fn(&mut Editor, EntityId);
    let edits: [Edit; 3] = [
        |ed, p| assert!(ed.move_point_to(p, v(1800.0, 350.0))),
        |ed, p| {
            ed.doc.begin();
            for k in 1..=6 {
                ed.drag(&[p], v(50.0, 0.0), &[]);
                assert!(near(
                    ed.doc.point(p).unwrap().x,
                    1500.0 + 50.0 * f64::from(k)
                ));
            }
            assert!(ed.commit("Move"));
        },
        |ed, p| set_point(ed, p, v(1800.0, 300.0)),
    ];
    for edit in edits {
        let mut s = span();
        let (p, sill) = (s.plan[2], s.sill);
        step(&mut s.ed, |ed| edit(ed, p));
        assert!(near(x(&s.ed, sill[2]), 1800.0) && near(x(&s.ed, sill[1]), 500.0));
        assert_eq!(s.ed.out.notice, None);
    }
}

/// Trimmed, a source end that stays goes on; the end cut off breaks its guide where it was, and
/// undo mends it.
#[test]
fn a_deleted_source_breaks_its_guide_where_it_was() {
    let mut s = span();
    let was = s.ed.doc.shape(s.guides[1]);
    let (line, end) = (s.plan[0], s.plan[2]);
    step(&mut s.ed, |ed| {
        ed.doc.begin();
        let new = ed.doc.add_point(v(1200.0, 300.0));
        let kind = EntityKind::Line {
            a: s.plan[1],
            b: new,
        };
        ed.doc.set_entity_kind(line, kind).unwrap();
        ed.doc.delete([end]);
        assert!(ed.commit("Trim"));
        let said = ed.out.notice.take().unwrap_or_default();
        assert_eq!(said, "1 guide of a linked view broken: its source is gone");
    });
    assert_eq!(s.ed.doc.shape(s.guides[1]), was);
    assert_eq!(s.ed.broken_links().len(), 1);
    // It is said once, and the end that stayed still leads.
    let start = s.plan[1];
    step(&mut s.ed, |ed| set_point(ed, start, v(400.0, 300.0)));
    assert_eq!(s.ed.out.notice, None);
    assert!(near(x(&s.ed, s.sill[1]), 400.0) && near(x(&s.ed, s.sill[2]), 1500.0));
    assert!(s.ed.undo() && s.ed.undo());
    assert!(s.ed.broken_links().is_empty());
}

/// A split leaves the ends their ids; a weld makes the source the point kept.
#[test]
fn a_split_or_welded_source_goes_on() {
    let mut s = span();
    let line0 = s.plan[0];
    step(&mut s.ed, |ed| {
        ed.split_at(line0, v(900.0, 300.0)).expect("cut");
    });
    assert!(s.ed.broken_links().is_empty());
    let other = line(&mut s.ed, v(1500.0, 300.0), v(1500.0, 900.0));
    let end = s.plan[2];
    step(&mut s.ed, |ed| {
        ed.doc.begin();
        ed.doc.merge_points(end, other[1]).unwrap();
        assert!(ed.commit("Weld"));
    });
    step(&mut s.ed, |ed| set_point(ed, other[1], v(1700.0, 300.0)));
    assert!(near(x(&s.ed, s.sill[2]), 1700.0));
}

/// Walls as sources through a thickness, a split and a door's width, with something drawn on
/// each guide.
#[test]
fn a_view_follows_walls_and_openings() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let w = wall(
        &mut ed,
        &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)],
        false,
    );
    let o = ed.place_opening(w, 0, 1500.0).expect("a door");
    let width = ed.doc.opening(o).unwrap().width;
    let mut from = sources(&ed, &[v(4050.0, -50.0)]);
    from.push(LinkSource::Jamb {
        opening: o,
        n: 1,
        face: drift_core::WallFace::Right,
    });
    let guides = link(&mut ed, view(), &from);
    let jamb = x(
        &ed,
        ed.doc
            .defining_points([guides[1]])
            .into_iter()
            .next()
            .unwrap(),
    );
    let post = line(&mut ed, v(4050.0, -3000.0), v(4300.0, -2000.0));
    ed.add_constraints("On", &[on(post[1], guides[0])]).unwrap();
    let trim = line(&mut ed, v(jamb, -3000.0), v(jamb + 200.0, -2000.0));
    ed.add_constraints("On", &[on(trim[1], guides[1])]).unwrap();
    step(&mut ed, |ed| {
        ed.set_wall_thickness(&[w], "200").unwrap();
    });
    assert!(near(x(&ed, post[1]), 4100.0));
    step(&mut ed, |ed| assert!(ed.split_wall(w, 0)));
    assert!(ed.broken_links().is_empty());
    assert!(near(x(&ed, post[1]), 4100.0));
    step(&mut ed, |ed| {
        ed.doc.begin();
        let mut door = ed.doc.opening(o).unwrap().clone();
        door.width = width + 100.0;
        ed.doc.set_opening(o, door).unwrap();
        assert!(ed.commit("Width"));
    });
    assert!(!near(x(&ed, trim[1]), jamb), "the jamb moved");
    step(&mut ed, |ed| {
        ed.doc.begin();
        ed.doc.remove_opening(o);
        assert!(ed.commit("Delete"));
    });
    assert_eq!(ed.broken_links().len(), 1);
}

/// An arc's edge, off its sweep and on it again; an offset's corner, with its distance.
#[test]
fn a_view_follows_edges_and_offsets() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let [c, s, e] =
        [v(0.0, 300.0), v(100.0, 200.0), v(0.0, 441.4213562373095)].map(|p| ed.doc.add_point(p));
    let arc = ed.doc.add_arc(c, s, e).unwrap();
    assert!(ed.commit("Arc"));
    let base = line(&mut ed, v(1000.0, 0.0), v(2000.0, 0.0));
    ed.offset(base[0], 100.0, v(1500.0, 100.0)).expect("offset");
    let x1 = ed.doc.offsets().next().unwrap().0;
    let from = [
        LinkSource::Edge {
            curve: arc,
            right: true,
        },
        LinkSource::OffsetVertex {
            offset: x1,
            at: base[2],
            leaving: true,
        },
    ];
    let guides = link(&mut ed, view(), &from);
    let post = line(&mut ed, v(2000.0, -3000.0), v(2300.0, -2000.0));
    ed.add_constraints("On", &[on(post[1], guides[1])]).unwrap();
    step(&mut ed, |ed| set_point(ed, base[2], v(2200.0, 0.0)));
    assert!(near(x(&ed, post[1]), 2200.0));
    // The arc starts past its edge.
    step(&mut ed, |ed| set_point(ed, s, v(100.0, 400.0)));
    let why: Vec<Broken> = ed.broken_links().values().copied().collect();
    assert_eq!(why, [Broken::OffCurve]);
    assert!(ed.undo());
    assert!(ed.broken_links().is_empty());
}

/// Moving a view's end moves its guides, and what is drawn on them.
#[test]
fn a_moved_view_takes_its_guides_along() {
    let mut s = span();
    let (z, was) =
        s.ed.doc
            .linked_views()
            .next()
            .map(|(z, v)| (z, *v))
            .unwrap();
    step(&mut s.ed, |ed| {
        ed.doc.begin();
        let to = ViewPlace::new(v(100.0, -4500.0), DVec2::X).unwrap();
        ed.doc.set_linked_view(z, LinkedView { to, ..was }).unwrap();
        assert!(ed.commit("Move view"), "{:?}", ed.out.notice);
    });
    assert!(near(x(&s.ed, s.sill[1]), 600.0) && near(x(&s.ed, s.sill[2]), 1600.0));
}

/// Decision 1: what can't follow keeps its shape to the bit, whatever else is edited, and is
/// said once; freed, or its guides back, it follows again.
#[test]
fn a_target_that_cant_follow_keeps_its_shape() {
    let mut s = span();
    hold_sill(&mut s);
    // Another target on the same guide, and a line on nothing.
    let post = line(&mut s.ed, v(1500.0, -3000.0), v(1700.0, -3000.0));
    s.ed.add_constraints("On", &[on(post[1], s.guides[1])])
        .unwrap();
    let free = line(&mut s.ed, v(9000.0, 0.0), v(9100.0, 0.0));
    let shape = |ed: &Editor| [s.sill[1], s.sill[2]].map(|p| bits(ed)[&p]);
    let was = shape(&s.ed);
    let end = s.plan[2];
    step(&mut s.ed, |ed| {
        set_point(ed, end, v(1800.0, 300.0));
        let said = ed.out.notice.take().unwrap_or_default();
        assert!(said.contains("can't follow"), "{said}");
    });
    assert_eq!(shape(&s.ed), was);
    assert!(near(x(&s.ed, post[1]), 1800.0), "its neighbour follows");
    assert!(!s.ed.analysis().conflicts.is_empty());

    // Edits elsewhere, on the same guide, and a relation on the held line itself.
    type Edit<'a> = &'a dyn Fn(&mut Editor);
    let edits: [Edit; 5] = [
        &|ed| set_point(ed, free[1], v(9000.0, 50.0)),
        &|ed| {
            ed.add_constraints("Level", &[Constraint::Horizontal { line: free[0] }])
                .unwrap();
        },
        &|ed| {
            ed.doc.begin();
            ed.drag(&[post[2]], v(30.0, 40.0), &[]);
            assert!(ed.commit("Drag"));
        },
        &|ed| {
            let c = Constraint::Distance {
                a: post[1],
                b: post[2],
                value: 250.0,
            };
            ed.add_dimension(c, None).unwrap();
        },
        &|ed| {
            ed.add_variable("w", "120", drift_core::units::Kind::Length)
                .unwrap();
        },
    ];
    for (k, edit) in edits.into_iter().enumerate() {
        step(&mut s.ed, edit);
        assert_eq!(shape(&s.ed), was, "edit {k}");
        assert_eq!(s.ed.out.notice, None, "edit {k}");
    }
    // Saved and opened.
    let text = drift_io::save(&s.ed.doc, &Default::default());
    let again = Editor::new(drift_io::load(&text).unwrap().0);
    assert_eq!(shape(&again), was);
    guides_follow(&again);

    // Its size let go, it follows.
    let size = s.ed.doc.constraints();
    let size = size
        .filter(|(_, c)| matches!(c, Constraint::Distance { value, .. } if *value == 1000.0))
        .map(|(id, _)| id)
        .next()
        .unwrap();
    let mut freed = Editor::new(s.ed.doc.clone());
    freed.doc.begin();
    freed.doc.remove_constraint(size);
    assert!(freed.commit("Delete"));
    assert!(near(x(&freed, s.sill[2]), 1800.0));
    // Or the plan back where it was: it meets its relations where it is.
    step(&mut s.ed, |ed| set_point(ed, end, v(1500.0, 300.0)));
    assert_eq!(shape(&s.ed), was);
    assert!(s.ed.analysis().conflicts.is_empty());
}

/// A variable that sizes the plan and the elevation both: the new size is only possible once
/// the guides have moved, either way, typed or slid.
#[test]
fn a_variable_of_the_plan_and_its_view_changes_both() {
    use drift_core::units::Kind;
    for (size, slid) in [
        (500.0, false),
        (2000.0, false),
        (500.0, true),
        (2000.0, true),
    ] {
        let mut s = span();
        let w = s.ed.add_variable("w", "1000", Kind::Length).unwrap();
        // The plan 1000 long from a fixed end; a brace 1.25 as long across the guides.
        let start = s.ed.doc.point(s.plan[1]).unwrap();
        let fix = Constraint::Fix {
            point: s.plan[1],
            at: start,
        };
        s.ed.add_constraints("Fix", &[fix]).unwrap();
        s.ed.add_constraints("Level", &[Constraint::Horizontal { line: s.plan[0] }])
            .unwrap();
        let long = Constraint::Distance {
            a: s.plan[1],
            b: s.plan[2],
            value: 1000.0,
        };
        size_by(&mut s.ed, long, "w");
        let brace = line(&mut s.ed, v(500.0, -3000.0), v(1500.0, -2250.0));
        s.ed.add_constraints("On", &[on(brace[1], s.guides[0])])
            .unwrap();
        s.ed.add_constraints("On", &[on(brace[2], s.guides[1])])
            .unwrap();
        let across = Constraint::Distance {
            a: brace[1],
            b: brace[2],
            value: 1250.0,
        };
        size_by(&mut s.ed, across, "w*1.25");
        step(&mut s.ed, |ed| {
            if slid {
                assert!(ed.scrub_variable(w, 1200.0));
                assert!(ed.scrub_variable(w, size));
                ed.end_scrub();
            } else {
                ed.set_variable(w, &size.to_string()).unwrap();
            }
        });
        let [a, b] = [brace[1], brace[2]].map(|p| s.ed.doc.point(p).unwrap());
        assert!(near(b.x - a.x, size), "{size}: {a} {b}");
        assert!(near(a.distance(b), 1.25 * size), "{size}: {a} {b}");
        assert!(s.ed.analysis().conflicts.is_empty());
    }
}

/// A size a target can't take, its guides staying, is refused as anywhere.
#[test]
fn a_size_a_target_cant_take_is_refused() {
    let mut s = span();
    let was = bits(&s.ed);
    let c = Constraint::Distance {
        a: s.sill[1],
        b: s.sill[2],
        value: 1200.0,
    };
    assert!(s.ed.add_dimension(c, None).is_err());
    assert_eq!(bits(&s.ed), was);
}

/// Decision 11: what would make a view follow what is drawn on its guides is refused, however
/// it is made; what only looks like it isn't.
#[test]
fn ties_are_refused() {
    let mut s = span();
    let was = bits(&s.ed);
    let depth = s.ed.history.undo_depth();
    let across = Constraint::Distance {
        a: s.plan[1],
        b: s.sill[1],
        value: 2300.0,
    };
    let refused = s.ed.add_dimension(across, None).unwrap_err();
    assert!(refused.to_string().contains("tie the plan"), "{refused}");
    s.ed.doc.begin();
    let p = s.plan[1];
    s.ed.doc.add_line(p, s.sill[1]).unwrap();
    assert!(!s.ed.commit("Line"));
    let said = s.ed.out.notice.take().unwrap_or_default();
    assert!(said.contains("tie the plan"), "{said}");
    assert_eq!(s.ed.history.undo_depth(), depth);
    assert_eq!(bits(&s.ed), was);

    // A second view, of the sill, whose guide the plan would be put on.
    let mut second = view();
    second.to = ViewPlace::new(v(0.0, 2000.0), DVec2::X).unwrap();
    let up = link(&mut s.ed, second, &[LinkSource::Point(s.sill[2])]);
    let round = s.ed.add_constraints("On", &[on(s.plan[2], up[0])]);
    assert!(round.is_err(), "through another view");

    // Measured only, or to a grid line both are measured from: no tie.
    s.ed.doc.begin();
    let reference = s.ed.doc.add_constraint(across).unwrap();
    s.ed.doc.set_driven(reference, true).unwrap();
    assert!(s.ed.commit("Reference"), "{:?}", s.ed.out.notice);
    let grid = line(&mut s.ed, v(0.0, -5000.0), v(0.0, 5000.0));
    s.ed.doc.begin();
    let locked = s.ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Grid")
    });
    s.ed.doc.set_entity_layer(grid[0], locked).unwrap();
    assert!(s.ed.commit("Lock"));
    for (point, y) in [(s.plan[1], 500.0), (s.sill[1], 500.0)] {
        let c = Constraint::PointLineDistance {
            point,
            line: grid[0],
            value: y,
        };
        let done = s.ed.add_dimension(c, None);
        let tie = matches!(&done, Err(e) if e.to_string().contains("tie the plan"));
        assert!(!tie, "{done:?}");
    }
}

/// A view of a view, and an offset between them: each follows the one before in one step.
#[test]
fn views_follow_views() {
    let mut s = span();
    s.ed.offset(s.sill[0], 200.0, v(1000.0, -1800.0))
        .expect("offset");
    let head = s.ed.doc.offsets().next().unwrap().0;
    let mut second = view();
    second.to = ViewPlace::new(v(0.0, -9000.0), DVec2::X).unwrap();
    let source = LinkSource::OffsetVertex {
        offset: head,
        at: s.sill[2],
        leaving: true,
    };
    let guides = link(&mut s.ed, second, &[source]);
    let post = line(&mut s.ed, v(1500.0, -8000.0), v(1900.0, -7000.0));
    s.ed.add_constraints("On", &[on(post[1], guides[0])])
        .unwrap();
    let end = s.plan[2];
    step(&mut s.ed, |ed| set_point(ed, end, v(2100.0, 300.0)));
    assert!(near(x(&s.ed, post[1]), 2100.0));
}

/// A saved option brings back what couldn't follow as it was saved.
#[test]
fn an_option_with_a_held_target_applies() {
    let mut s = span();
    hold_sill(&mut s);
    let end = s.plan[2];
    set_point(&mut s.ed, end, v(1800.0, 300.0));
    let held = bits(&s.ed);
    let option = s.ed.save_option("Held", true);
    s.ed.out.notice = None;
    set_point(&mut s.ed, end, v(1500.0, 300.0));
    assert!(s.ed.analysis().conflicts.is_empty());
    s.ed.apply_variant(option).unwrap();
    assert_eq!(bits(&s.ed), held);
}

/// Nothing on a locked layer is taken along, through an offset of what is drawn on a guide.
#[test]
fn an_edit_that_would_take_locked_geometry_along_is_undone() {
    let mut s = span();
    s.ed.offset(s.sill[0], 200.0, v(1000.0, -1800.0))
        .expect("offset");
    let (_, o) = s.ed.doc.offsets().next().unwrap();
    let corner = o
        .made
        .points
        .values()
        .copied()
        .find(|p| near(x(&s.ed, *p), 1500.0))
        .unwrap();
    s.ed.doc.begin();
    let far = s.ed.doc.add_point(v(3000.0, -1000.0));
    let l = s.ed.doc.add_line(corner, far).unwrap();
    let locked = s.ed.doc.add_layer(drift_core::Layer::new("Fixed"));
    s.ed.doc.set_entity_layer(l, locked).unwrap();
    assert!(s.ed.commit("Line"));
    s.ed.doc.begin();
    let mut layer = s.ed.doc.layer(locked).unwrap().clone();
    layer.locked = true;
    s.ed.doc.set_layer(locked, layer);
    assert!(s.ed.commit("Lock"));
    let was = bits(&s.ed);
    s.ed.doc.begin();
    s.ed.doc.set_point(s.plan[2], v(1900.0, 300.0)).unwrap();
    assert!(!s.ed.commit("Move"));
    assert_eq!(bits(&s.ed), was);
}

/// Two plan sources on walls' corners, an offset's corners or a chain: a variable that sizes
/// them and what is drawn on their guides is solved only when those have moved.
#[test]
fn a_variable_of_what_is_generated_and_its_view_changes_both() {
    use drift_core::units::Kind;
    for walls in [true, false] {
        let mut ed = Editor::default();
        ed.prefs.auto_relations = false;
        let w = ed.add_variable("w", "1000", Kind::Length).unwrap();
        let ends = if walls {
            let id = wall(&mut ed, &[v(0.0, 0.0), v(1000.0, 0.0)], false);
            let curve = ed.wall_curves(id)[0];
            let [a, b] = ed.doc.get(curve).unwrap().kind.ends().unwrap();
            [curve, a, b]
        } else {
            line(&mut ed, v(0.0, 0.0), v(1000.0, 0.0))
        };
        let at = v(0.0, 0.0);
        ed.add_constraints("Fix", &[Constraint::Fix { point: ends[1], at }])
            .unwrap();
        ed.add_constraints("Level", &[Constraint::Horizontal { line: ends[0] }])
            .unwrap();
        let [_, a, b] = ends;
        size_by(
            &mut ed,
            Constraint::Distance {
                a,
                b,
                value: 1000.0,
            },
            "w",
        );
        let from = if walls {
            sources(&ed, &[v(0.0, -50.0), v(1000.0, -50.0)])
        } else {
            ed.offset(ends[0], 200.0, v(500.0, 200.0)).unwrap();
            let offset = ed.doc.offsets().next().unwrap().0;
            [a, b]
                .map(|at| LinkSource::OffsetVertex {
                    offset,
                    at,
                    leaving: true,
                })
                .to_vec()
        };
        let guides = link(&mut ed, view(), &from);
        let brace = line(&mut ed, v(0.0, -3000.0), v(1000.0, -2250.0));
        for (p, g) in [(brace[1], guides[0]), (brace[2], guides[1])] {
            ed.add_constraints("On", &[on(p, g)]).unwrap();
        }
        let long = Constraint::Distance {
            a: brace[1],
            b: brace[2],
            value: 1250.0,
        };
        size_by(&mut ed, long, "w*1.25");
        for size in [500.0, 2000.0] {
            step(&mut ed, |ed| {
                ed.set_variable(w, &size.to_string())
                    .unwrap_or_else(|e| panic!("walls {walls}, {size}: {e}"));
            });
            let [a, b] = [brace[1], brace[2]].map(|p| ed.doc.point(p).unwrap());
            assert!(near(b.x - a.x, size) && near(a.distance(b), 1.25 * size));
        }
    }
}

/// The same through a chain: what the second view follows is itself solved in this edit.
#[test]
fn a_variable_of_two_views_in_a_chain_changes_both() {
    let mut s = span();
    let w =
        s.ed.add_variable("w", "1000", drift_core::units::Kind::Length)
            .unwrap();
    // On the first guide alone, with a length of its own; and across the guides of that.
    let first = line(&mut s.ed, v(500.0, -2500.0), v(1500.0, -2500.0));
    s.ed.add_constraints("On", &[on(first[1], s.guides[0])])
        .unwrap();
    s.ed.add_constraints("Level", &[Constraint::Horizontal { line: first[0] }])
        .unwrap();
    let size = |l: [EntityId; 3]| Constraint::Distance {
        a: l[1],
        b: l[2],
        value: 1000.0,
    };
    size_by(&mut s.ed, size(first), "w");
    let mut second = view();
    second.to = ViewPlace::new(v(0.0, -9000.0), DVec2::X).unwrap();
    let ends = [first[1], first[2]].map(LinkSource::Point);
    let guides = link(&mut s.ed, second, &ends);
    let brace = line(&mut s.ed, v(500.0, -8000.0), v(1500.0, -7250.0));
    s.ed.add_constraints("On", &[on(brace[1], guides[0])])
        .unwrap();
    s.ed.add_constraints("On", &[on(brace[2], guides[1])])
        .unwrap();
    let across = Constraint::Distance {
        a: brace[1],
        b: brace[2],
        value: 1250.0,
    };
    size_by(&mut s.ed, across, "w*1.25");
    step(&mut s.ed, |ed| ed.set_variable(w, "700").unwrap());
    let [a, b] = [brace[1], brace[2]].map(|p| s.ed.doc.point(p).unwrap());
    assert!(near(b.x - a.x, 700.0) && near(a.distance(b), 875.0));
}

/// What can't follow takes no edit that would do nothing: a size it can't have is refused, by
/// whatever sets it; one it can have frees it.
#[test]
fn a_held_target_refuses_a_size_it_cant_take() {
    use drift_core::units::Kind;
    let mut s = span();
    hold_sill(&mut s);
    let size = s.ed.doc.constraints();
    let size = size
        .filter(|(_, c)| matches!(c, Constraint::Distance { .. }))
        .map(|(id, _)| id)
        .next()
        .unwrap();
    let w = s.ed.add_variable("w", "1000", Kind::Length).unwrap();
    s.ed.doc.begin();
    s.ed.doc.set_expression(size, Some("w".into()));
    assert!(s.ed.commit("Link"));
    let end = s.plan[2];
    set_point(&mut s.ed, end, v(1800.0, 300.0));
    let was = bits(&s.ed);
    assert_eq!(s.ed.set_variable(w, "1100"), Err(EditError::Conflict));
    assert_eq!(bits(&s.ed), was);
    let depth = s.ed.history.undo_depth();
    let post = Constraint::VerticalDistance {
        a: s.sill[1],
        b: s.sill[2],
        value: 70.0,
    };
    assert!(s.ed.add_dimension(post, None).is_err());
    assert_eq!(bits(&s.ed), was);
    assert_eq!(s.ed.history.undo_depth(), depth);
    step(&mut s.ed, |ed| ed.set_variable(w, "1300").unwrap());
    assert!(near(x(&s.ed, s.sill[2]), 1800.0));
}

/// Something locked on a guide stays when it moves; what is joined to that still follows, if
/// it can.
#[test]
fn a_locked_neighbour_on_a_guide_stops_nothing() {
    let mut s = span();
    let ground = line(&mut s.ed, v(1500.0, -3500.0), v(3000.0, -3500.0));
    s.ed.add_constraints("On", &[on(ground[1], s.guides[1])])
        .unwrap();
    s.ed.doc.begin();
    let top = s.ed.doc.add_point(v(1500.0, -2800.0));
    s.ed.doc.add_line(ground[1], top).unwrap();
    s.ed.doc.add_constraint(on(top, s.guides[1])).unwrap();
    let locked = s.ed.doc.add_layer(drift_core::Layer::new("Ground"));
    s.ed.doc.set_entity_layer(ground[0], locked).unwrap();
    assert!(s.ed.commit("Post"));
    s.ed.doc.begin();
    let mut layer = s.ed.doc.layer(locked).unwrap().clone();
    layer.locked = true;
    s.ed.doc.set_layer(locked, layer);
    assert!(s.ed.commit("Lock"));
    let end = s.plan[2];
    for to in [1800.0, 1650.0] {
        step(&mut s.ed, |ed| set_point(ed, end, v(to, 300.0)));
        assert_eq!(s.ed.out.notice, None);
        assert!(near(x(&s.ed, top), to) && near(x(&s.ed, s.sill[2]), to));
        assert!(near(x(&s.ed, ground[1]), 1500.0));
    }
}

/// An array of what is drawn on guides follows it, though it moves after the arrays were made.
#[test]
fn an_array_of_a_target_follows_with_its_view() {
    use drift_core::{ArrayBase, ArrayLayout, Sizing};
    let mut s = span();
    let layout = ArrayLayout::Linear {
        direction: 90.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 100.0.into(),
        },
        clear: false,
        across: None,
    };
    let draft =
        s.ed.array_draft(&s.sill[..1], &[], layout, ArrayBase::default());
    let id = s.ed.make_array(draft).unwrap();
    let end = s.ed.doc.array(id).unwrap().made.points[&(2, s.sill[2])];
    let p = s.plan[2];
    step(&mut s.ed, |ed| {
        assert!(ed.move_point_to(p, v(1800.0, 300.0)));
    });
    assert!(near(x(&s.ed, s.sill[2]), 1800.0));
    assert!(near(x(&s.ed, end), 1800.0));
}

/// A source joined to its own offset is no tie: no guide is in it.
#[test]
fn a_source_joined_to_its_own_offset_is_no_tie() {
    let mut s = span();
    s.ed.offset(s.plan[0], 200.0, v(1000.0, 500.0))
        .expect("offset");
    let (_, o) = s.ed.doc.offsets().next().unwrap();
    let mut made = o.made.points.values().copied();
    let corner = made.find(|p| near(x(&s.ed, *p), 500.0)).unwrap();
    s.ed.doc.begin();
    let start = s.plan[1];
    s.ed.doc.add_line(start, corner).unwrap();
    assert!(s.ed.commit("Cap"), "{:?}", s.ed.out.notice);
    let end = s.plan[2];
    step(&mut s.ed, |ed| set_point(ed, end, v(1900.0, 300.0)));
    assert!(near(x(&s.ed, s.sill[2]), 1900.0));
}

/// What is drawn on a guide from an offset arc's end, the arc's own centre held by something
/// locked.
#[test]
fn a_target_joined_to_an_offset_arc_is_solved_apart() {
    let mut s = span();
    s.ed.doc.begin();
    let [c, a, b] =
        [v(3000.0, -2000.0), v(3300.0, -2000.0), v(3000.0, -1700.0)].map(|p| s.ed.doc.add_point(p));
    let arc = s.ed.doc.add_arc(c, a, b).unwrap();
    assert!(s.ed.commit("Arc"));
    s.ed.offset(arc, 100.0, v(3400.0, -2000.0)).expect("offset");
    let (_, o) = s.ed.doc.offsets().next().unwrap();
    let mut made = o.made.points.values().copied();
    let corner = made.find(|p| near(x(&s.ed, *p), 3400.0)).unwrap();
    s.ed.doc.begin();
    let far = s.ed.doc.add_point(v(2900.0, -2600.0));
    let axis = s.ed.doc.add_line(c, far).unwrap();
    let locked = s.ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Axes")
    });
    s.ed.doc.set_entity_layer(axis, locked).unwrap();
    let end = s.ed.doc.add_point(v(1500.0, -2400.0));
    s.ed.doc.add_line(corner, end).unwrap();
    s.ed.doc.add_constraint(on(end, s.guides[1])).unwrap();
    assert!(s.ed.commit("Line"), "{:?}", s.ed.out.notice);
    let p = s.plan[2];
    step(&mut s.ed, |ed| set_point(ed, p, v(1800.0, 300.0)));
    assert!(near(x(&s.ed, end), 1800.0) && near(x(&s.ed, corner), 3400.0));
}

/// The two halves of the tie rule nothing else shows: a view can't follow what is drawn in it,
/// though it be on another of its guides; and what no view follows may be joined to a target.
#[test]
fn ties_are_judged_by_view() {
    let mut s = span();
    let (z, _) = s.ed.doc.linked_views().next().unwrap();
    s.ed.doc.begin();
    let into_itself = Link::new(z, LinkSource::Point(s.sill[2]));
    s.ed.doc.add_link(into_itself).unwrap();
    assert!(!s.ed.commit("Project"));
    let said = s.ed.out.notice.take().unwrap_or_default();
    assert!(said.contains("tie the plan"), "{said}");
    let free = line(&mut s.ed, v(1500.0, -900.0), v(2500.0, -900.0));
    let above = Constraint::HorizontalDistance {
        a: s.sill[2],
        b: free[2],
        value: 1000.0,
    };
    s.ed.add_dimension(above, None).unwrap();
    let end = s.plan[2];
    step(&mut s.ed, |ed| set_point(ed, end, v(1800.0, 300.0)));
    assert!(near(x(&s.ed, free[2]), 2800.0));
}

/// A tie already in a file: that view's guides stay, broken, and everything else goes on,
/// what is on its guides and a sound view's too.
#[test]
fn a_tie_in_a_file_breaks_its_view_alone() {
    let s = span();
    let mut doc = s.ed.doc.clone();
    let mut second = view();
    second.to = ViewPlace::new(v(0.0, -9000.0), DVec2::X).unwrap();
    let z = doc.add_linked_view(second).unwrap();
    let y = doc
        .add_link(Link::new(z, LinkSource::Point(s.sill[1])))
        .unwrap();
    regenerate(&mut doc);
    let guide = doc.link(y).unwrap().made.unwrap();
    // The sill's post stands on the guide that follows the sill.
    let (foot, top) = (doc.add_point(v(500.0, -7000.0)), s.sill[1]);
    doc.add_line(foot, top).unwrap();
    doc.add_constraint(on(foot, guide.line)).unwrap();
    let text = drift_io::save(&doc, &Default::default());
    let mut ed = Editor::new(drift_io::load(&text).unwrap().0);
    let tied = |ed: &Editor| ed.broken_links().get(&y) == Some(&Broken::Tied);
    assert!(tied(&ed) && ed.broken_links().len() == 1);
    let stays = ed.doc.shape(guide.line);
    set_point(&mut ed, s.plan[2], v(1800.0, 300.0));
    assert!(near(x(&ed, s.sill[2]), 1800.0), "the sound view's guide");
    assert_eq!(ed.doc.shape(guide.line), stays);
    // A view that only follows the tied one is no new tie.
    let free = line(&mut ed, v(500.0, -8000.0), v(700.0, -8000.0));
    let mut third = view();
    third.to = ViewPlace::new(v(0.0, -20000.0), DVec2::X).unwrap();
    link(&mut ed, third, &[LinkSource::Point(free[1])]);
    ed.add_constraints("On", &[on(free[1], guide.line)])
        .unwrap();
    assert!(tied(&ed));
}

/// A corner filleted away is kept where its sides cross for the guide that follows it, as for
/// a dimension; a trim leaves the other end its guide.
#[test]
fn a_filleted_or_trimmed_source_goes_on() {
    let mut s = span();
    let up = {
        s.ed.doc.begin();
        let top = s.ed.doc.add_point(v(1500.0, 1300.0));
        let l = s.ed.doc.add_line(s.plan[2], top).unwrap();
        assert!(s.ed.commit("Side"));
        l
    };
    let (corner, base) = (s.plan[2], s.plan[0]);
    step(&mut s.ed, |ed| {
        ed.fillet(corner, 200.0).expect("a round");
    });
    assert!(s.ed.broken_links().is_empty());
    assert!(near(x(&s.ed, s.sill[2]), 1500.0));
    let _ = (up, base);
}

/// Refused for what is on a locked layer, a variable's edit says so.
#[test]
fn a_refused_variable_says_why() {
    let mut s = span();
    let w =
        s.ed.add_variable("w", "1000", drift_core::units::Kind::Length)
            .unwrap();
    let [_, a, b] = s.plan;
    let at = s.ed.doc.point(a).unwrap();
    s.ed.add_constraints("Fix", &[Constraint::Fix { point: a, at }])
        .unwrap();
    size_by(
        &mut s.ed,
        Constraint::Distance {
            a,
            b,
            value: 1000.0,
        },
        "w",
    );
    s.ed.offset(s.sill[0], 200.0, v(1000.0, -1800.0))
        .expect("offset");
    let (_, o) = s.ed.doc.offsets().next().unwrap();
    let mut made = o.made.points.values().copied();
    let corner = made.find(|p| near(x(&s.ed, *p), 1500.0)).unwrap();
    s.ed.doc.begin();
    let far = s.ed.doc.add_point(v(3000.0, -1000.0));
    let l = s.ed.doc.add_line(corner, far).unwrap();
    let locked = s.ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Fixed")
    });
    s.ed.doc.set_entity_layer(l, locked).unwrap();
    assert!(s.ed.commit("Line"));
    let why = s.ed.set_variable(w, "1200").unwrap_err().to_string();
    assert!(why.contains("locked layer"), "{why}");
}

/// Sources that change sides: what is drawn across their guides goes over with them, level or
/// not, and no further.
#[test]
fn what_is_across_two_guides_turns_over_with_them() {
    for level in [true, false] {
        let mut s = span();
        if !level {
            let flat = Constraint::Horizontal { line: s.sill[0] };
            let ids = s.ed.doc.constraints().filter(|(_, c)| **c == flat);
            let id = ids.map(|(id, _)| id).next().unwrap();
            s.ed.doc.begin();
            s.ed.doc.remove_constraint(id);
            assert!(s.ed.commit("Delete"));
        }
        let end = s.plan[2];
        step(&mut s.ed, |ed| set_point(ed, end, v(-1000.0, 300.0)));
        let [a, b] = [s.sill[1], s.sill[2]].map(|p| s.ed.doc.point(p).unwrap());
        assert!(a.distance(v(500.0, -2000.0)) < 1e-6 && b.distance(v(-1000.0, -2000.0)) < 1e-6);
    }
}

/// What hangs from a line across two guides keeps its shape, whatever the line's slope, and
/// when the guides change sides.
#[test]
fn what_hangs_from_a_target_keeps_its_shape() {
    for to in [1800.0, 1100.0, -300.0] {
        let mut s = span();
        let roof = line(&mut s.ed, v(500.0, -3000.0), v(1500.0, -2600.0));
        s.ed.doc.begin();
        let top = s.ed.doc.add_point(v(1500.0, -2100.0));
        s.ed.doc.add_line(roof[2], top).unwrap();
        assert!(s.ed.commit("Post"));
        for (p, g) in [(roof[1], s.guides[0]), (roof[2], s.guides[1])] {
            s.ed.add_constraints("On", &[on(p, g)]).unwrap();
        }
        let end = s.plan[2];
        step(&mut s.ed, |ed| set_point(ed, end, v(to, 300.0)));
        let [foot, top] = [roof[2], top].map(|p| s.ed.doc.point(p).unwrap());
        assert!(near(foot.x, to));
        assert!(
            (top - foot).distance(v(0.0, 500.0)) < 1e-3,
            "{to}: {foot} {top}"
        );
    }
}

/// Reached only through something locked, a guide ties nothing.
#[test]
fn a_guide_behind_locked_geometry_ties_nothing() {
    let mut s = span();
    let (_, l) = s.ed.doc.links().next().unwrap();
    let q = l.made.unwrap().b;
    s.ed.doc.begin();
    let p = s.ed.doc.add_point(v(300.0, -500.0));
    let axis = s.ed.doc.add_line(q, p).unwrap();
    let locked = s.ed.doc.add_layer(drift_core::Layer::new("Axes"));
    s.ed.doc.set_entity_layer(axis, locked).unwrap();
    assert!(s.ed.commit("Axis"));
    s.ed.doc.begin();
    let mut layer = s.ed.doc.layer(locked).unwrap().clone();
    layer.locked = true;
    s.ed.doc.set_layer(locked, layer);
    assert!(s.ed.commit("Lock"));
    s.ed.doc.begin();
    let corner = s.plan[1];
    s.ed.doc.add_line(p, corner).unwrap();
    assert!(s.ed.commit("Line"), "{:?}", s.ed.out.notice);
}

/// Two sizes in the way of one target are put right one at a time, the first with word that it
/// still can't follow.
#[test]
fn two_sizes_in_the_way_are_put_right_in_turn() {
    use drift_core::units::Kind;
    let mut s = span();
    let head = line(&mut s.ed, v(500.0, -1200.0), v(1500.0, -1200.0));
    for (p, g) in [(head[1], s.guides[0]), (head[2], s.guides[1])] {
        s.ed.add_constraints("On", &[on(p, g)]).unwrap();
    }
    s.ed.add_constraints("Level", &[Constraint::Horizontal { line: head[0] }])
        .unwrap();
    let high = Constraint::VerticalDistance {
        a: s.sill[1],
        b: head[1],
        value: 800.0,
    };
    s.ed.add_dimension(high, None).unwrap();
    let names = ["one", "two"];
    let vars = names.map(|n| s.ed.add_variable(n, "1000", Kind::Length).unwrap());
    s.ed.doc.begin();
    for (l, name) in [s.sill, head].into_iter().zip(names) {
        let size = Constraint::Distance {
            a: l[1],
            b: l[2],
            value: 1000.0,
        };
        let id = s.ed.doc.add_constraint(size).unwrap();
        s.ed.doc.set_expression(id, Some(name.into()));
    }
    assert!(s.ed.commit("Sizes"));
    let end = s.plan[2];
    set_point(&mut s.ed, end, v(1800.0, 300.0));
    s.ed.out.notice = None;
    assert!(
        s.ed.set_variable(vars[0], "1200").is_err(),
        "not what it needs"
    );
    step(&mut s.ed, |ed| {
        ed.set_variable(vars[0], "1300").unwrap();
        let said = ed.out.notice.take().unwrap_or_default();
        assert!(said.contains("can't follow"), "{said}");
    });
    assert!(near(x(&s.ed, s.sill[2]), 1500.0));
    step(&mut s.ed, |ed| ed.set_variable(vars[1], "1300").unwrap());
    assert_eq!(s.ed.out.notice, None);
    assert!(near(x(&s.ed, s.sill[2]), 1800.0) && near(x(&s.ed, head[2]), 1800.0));
}

/// A saved option with something locked left off a guide applies as it was saved.
#[test]
fn an_option_with_something_locked_off_its_guide_applies() {
    let mut s = span();
    let ground = line(&mut s.ed, v(1500.0, -3500.0), v(3000.0, -3500.0));
    s.ed.add_constraints("On", &[on(ground[1], s.guides[1])])
        .unwrap();
    s.ed.doc.begin();
    let locked = s.ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Ground")
    });
    s.ed.doc.set_entity_layer(ground[0], locked).unwrap();
    assert!(s.ed.commit("Lock"));
    let end = s.plan[2];
    set_point(&mut s.ed, end, v(1800.0, 300.0));
    let was = bits(&s.ed);
    let option = s.ed.save_option("Moved", true);
    set_point(&mut s.ed, end, v(1500.0, 300.0));
    assert!(s.ed.analysis().conflicts.is_empty());
    s.ed.apply_variant(option).unwrap();
    assert_eq!(bits(&s.ed), was);
}

/// Slid past what a target on a wall's guides can take, a variable stops at the last value it
/// could: the walls stay, so it is solved as it goes.
#[test]
fn a_slider_stops_where_a_target_on_walls_does() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    wall(&mut ed, &[v(0.0, 0.0), v(1000.0, 0.0)], false);
    let from = sources(&ed, &[v(0.0, -50.0), v(1000.0, -50.0)]);
    let guides = link(&mut ed, view(), &from);
    let brace = line(&mut ed, v(0.0, -3000.0), v(1000.0, -2250.0));
    for (p, g) in [(brace[1], guides[0]), (brace[2], guides[1])] {
        ed.add_constraints("On", &[on(p, g)]).unwrap();
    }
    let w = ed
        .add_variable("w", "1250", drift_core::units::Kind::Length)
        .unwrap();
    let long = Constraint::Distance {
        a: brace[1],
        b: brace[2],
        value: 1250.0,
    };
    size_by(&mut ed, long, "w");
    assert!(ed.scrub_variable(w, 1100.0));
    assert!(!ed.scrub_variable(w, 900.0));
    ed.end_scrub();
    let [a, b] = [brace[1], brace[2]].map(|p| ed.doc.point(p).unwrap());
    assert!(near(a.distance(b), 1100.0), "{a} {b}");
}

// ----- Held targets beside other edits ------------------------------------------------------------

/// A target held because its guides came to one place, where a solve makes nothing of it, stands
/// in the way of no other edit, and stays as it is.
#[test]
fn a_target_held_by_guides_in_one_place_stops_no_other_edit() {
    let mut s = span();
    let loose = line(&mut s.ed, v(3000.0, 300.0), v(3900.0, 500.0));
    let other = line(&mut s.ed, v(3000.0, 1300.0), v(3700.0, 1900.0));
    s.ed.doc.begin();
    s.ed.doc.set_point(s.plan[2], v(1500.0, 800.0)).unwrap();
    assert!(s.ed.commit("Slope"));
    let upright = Constraint::Vertical { line: s.plan[0] };
    s.ed.add_constraints("Upright", &[upright]).unwrap();
    let said = s.ed.out.notice.take().unwrap_or_default();
    assert!(said.contains("can't follow"), "{said}");
    let shape = |ed: &Editor| [s.sill[1], s.sill[2]].map(|p| bits(ed)[&p]);
    let was = shape(&s.ed);
    assert!(near(x(&s.ed, s.sill[2]) - x(&s.ed, s.sill[1]), 1000.0));

    let relations = [
        Constraint::Horizontal { line: loose[0] },
        Constraint::Parallel {
            a: loose[0],
            b: other[0],
        },
        Constraint::Equal {
            a: s.plan[0],
            b: loose[0],
        },
    ];
    for c in relations {
        step(&mut s.ed, |ed| {
            ed.add_constraints("Relate", &[c])
                .unwrap_or_else(|e| panic!("{c:?}: {e}"));
        });
        assert_eq!(shape(&s.ed), was, "{c:?}");
    }
    let [a, b] = [other[1], other[2]];
    let long = s.ed.doc.point(a).unwrap();
    let value = long.distance(s.ed.doc.point(b).unwrap());
    let mut size = None;
    step(&mut s.ed, |ed| {
        let c = Constraint::Distance { a, b, value };
        size = Some(ed.add_dimension(c, None).expect("a size"));
    });
    step(&mut s.ed, |ed| {
        ed.set_dimension(size.unwrap(), 700.0).expect("another");
    });
    step(&mut s.ed, |ed| {
        let at = ed.doc.point(loose[1]).unwrap();
        let c = Constraint::Fix {
            point: loose[1],
            at,
        };
        ed.add_constraints("Fix", &[c]).expect("fixed");
    });
    assert_eq!(shape(&s.ed), was);
    assert_eq!(s.ed.out.notice, None);
    // One on the held line itself is judged by what it could be, not by its collapse.
    let post = line(&mut s.ed, v(6000.0, -2500.0), v(6500.0, -2700.0));
    let level = Constraint::HorizontalPoints {
        a: s.sill[1],
        b: post[1],
    };
    step(&mut s.ed, |ed| {
        ed.add_constraints("Level", &[level])
            .expect("level with it");
    });
    assert_eq!(shape(&s.ed), was);
}

/// A relation on a plan line, one of whose guides a held target is on, is the plan's own: the
/// target's unmet relations aren't its conflict.
#[test]
fn a_relation_on_a_source_of_a_held_target_is_taken() {
    let build = || {
        let mut ed = Editor::default();
        ed.prefs.auto_relations = false;
        ed.doc.begin();
        let [a, b] = [v(-389.0, 545.0), v(3672.0, 1686.0)].map(|p| ed.doc.add_point(p));
        assert!(ed.commit("Points"));
        let plan = line(&mut ed, v(2500.0, 204.5), v(2984.0, 1521.9));
        let mut below = view();
        below.to = ViewPlace::new(v(0.0, -6000.0), DVec2::X).unwrap();
        let g = link(&mut ed, below, &[a, b, plan[1]].map(LinkSource::Point));
        let s = line(&mut ed, v(3672.0, -3429.0), v(-389.0, -2529.0));
        for c in [on(s[1], g[1]), on(s[2], g[0])] {
            ed.add_constraints("On", &[c]).unwrap();
        }
        let [p, q] = [s[1], s[2]].map(|p| ed.doc.point(p).unwrap());
        ed.doc.begin();
        let long = Constraint::Distance {
            a: s[1],
            b: s[2],
            value: p.distance(q),
        };
        ed.doc.add_constraint(long).unwrap();
        assert!(ed.commit("Size"));
        let t = line(&mut ed, v(2500.0, -4308.0), v(3600.0, -3500.0));
        ed.add_constraints("On", &[on(t[1], g[2])]).unwrap();
        ed.add_constraints("Join", &[Constraint::Coincident { a: t[2], b: s[1] }])
            .unwrap();
        assert!(ed.move_point_to(a, v(-1200.0, 545.0)));
        let said = ed.out.notice.take().unwrap_or_default();
        assert!(said.contains("can't follow"), "{said}");
        (ed, plan, [s[1], s[2], t[1], t[2]])
    };
    for level in [true, false] {
        let (mut ed, plan, held) = build();
        let c = match level {
            true => Constraint::Horizontal { line: plan[0] },
            false => Constraint::Vertical { line: plan[0] },
        };
        let was = held.map(|p| bits(&ed)[&p]);
        step(&mut ed, |ed| {
            ed.add_constraints("Relate", &[c])
                .unwrap_or_else(|e| panic!("{c:?}: {e}"));
        });
        assert_eq!(held.map(|p| bits(&ed)[&p]), was, "{c:?}");
        assert!(drift_solver::measure(&ed.doc, &c).is_none_or(|d| near(d, 0.0)));
        let [p, q] = [plan[1], plan[2]].map(|p| ed.doc.point(p).unwrap());
        assert!(near(if level { p.y - q.y } else { p.x - q.x }, 0.0));
    }
}

/// What can't follow its guides can't be dragged off them either: it goes back where it was, and
/// it is said why. What is dragged with it goes, and it goes where it fits.
#[test]
fn a_held_target_dragged_stays_where_it_was() {
    for wait in [false, true] {
        let mut s = span();
        hold_sill(&mut s);
        let free = line(&mut s.ed, v(9000.0, 0.0), v(9100.0, 0.0));
        s.ed.areas.defer = Some(wait);
        set_point(&mut s.ed, s.plan[2], v(1900.0, 300.0));
        s.ed.settle_areas();
        let was = bits(&s.ed);
        let depth = s.ed.history.undo_depth();
        let drag = |ed: &mut Editor, ids: &[EntityId]| {
            ed.out.notice = None;
            ed.doc.begin();
            ed.drag(ids, v(0.0, 77.0), &[]);
            let done = ed.commit("Drag");
            ed.settle_areas();
            done
        };
        for ids in [vec![s.sill[0]], vec![s.sill[2]]] {
            assert!(!drag(&mut s.ed, &ids), "nothing was done");
            assert_eq!(bits(&s.ed), was);
            assert_eq!(s.ed.history.undo_depth(), depth);
            let said = s.ed.out.notice.take().unwrap_or_default();
            assert!(said.contains("stays where it was"), "{said}");
        }
        assert!(drag(&mut s.ed, &[s.sill[0], free[0]]));
        let now = bits(&s.ed);
        for p in &s.sill[1..] {
            assert_eq!(now[p], was[p]);
        }
        assert!(near(s.ed.doc.point(free[1]).unwrap().y, 77.0));
        assert_eq!(s.ed.history.undo_depth(), depth + 1);
        // Its guides back, it moves.
        set_point(&mut s.ed, s.plan[2], v(1500.0, 300.0));
        assert!(drag(&mut s.ed, &[s.sill[0]]));
        assert!(near(s.ed.doc.point(s.sill[1]).unwrap().y, -1923.0));
    }
}

// ----- Arrays ------------------------------------------------------------------------------------

fn row(count: f64, spacing: f64, direction: f64) -> ArrayLayout {
    ArrayLayout::Linear {
        direction: direction.into(),
        sizing: Sizing::Spacing {
            count: count.into(),
            spacing: spacing.into(),
        },
        clear: false,
        across: None,
    }
}

fn array(ed: &mut Editor, of: EntityId, layout: ArrayLayout, ties: ArrayTies) -> ArrayId {
    let mut draft = ed.array_draft(&[of], &[], layout, ArrayBase::default());
    draft.ties = ties;
    ed.make_array(draft).expect("an array")
}

fn copy(ed: &Editor, id: ArrayId, place: u32, of: EntityId) -> EntityId {
    ed.doc.array(id).unwrap().made.points[&(place, of)]
}

/// An array placed by what is drawn on a view's guides: about it, up to it, and along it. The
/// copy of a loose post's end in its second place.
fn placed_by_the_sill(s: &mut Span, how: usize) -> EntityId {
    let post = line(&mut s.ed, v(1200.0, -2300.0), v(1250.0, -2300.0));
    let end = s.sill[2];
    let (layout, ties) = match how {
        0 => (
            ArrayLayout::Circular {
                center: [1500.0.into(), (-2000.0).into()],
                count: 4.0.into(),
                angle: 360.0.into(),
            },
            ArrayTies {
                center: Some(end),
                ..Default::default()
            },
        ),
        1 => (
            ArrayLayout::Linear {
                direction: 0.0.into(),
                sizing: Sizing::Length {
                    count: 3.0.into(),
                    length: 100.0.into(),
                },
                clear: false,
                across: None,
            },
            ArrayTies {
                end: Some(end),
                ..Default::default()
            },
        ),
        _ => (
            ArrayLayout::Path {
                path: vec![s.sill[0]],
                reverse: false,
                sizing: PathSizing::Even { count: 3.0.into() },
                align: false,
            },
            ArrayTies::default(),
        ),
    };
    let id = array(&mut s.ed, post[0], layout, ties);
    copy(&s.ed, id, 1, post[1])
}

/// What is joined to an array's copy waits for all that puts the copy where it is: joining the
/// plan to a copy that what is drawn on its own guides moves is a tie, as it is for an offset.
#[test]
fn the_plan_joined_to_an_arrays_copy_is_a_tie() {
    for how in 0..5 {
        let mut s = span();
        let corner = match how {
            0..3 => placed_by_the_sill(&mut s, how),
            // The sill itself copied, and its offset.
            3 => {
                let id = array(
                    &mut s.ed,
                    s.sill[0],
                    row(3.0, 100.0, 90.0),
                    Default::default(),
                );
                copy(&s.ed, id, 2, s.sill[2])
            }
            _ => {
                s.ed.offset(s.sill[0], 200.0, v(1000.0, -1800.0)).unwrap();
                let (_, o) = s.ed.doc.offsets().next().unwrap();
                let (curve, points) = (
                    *o.made.curves.values().next().unwrap(),
                    o.made.points.values().copied().collect::<Vec<_>>(),
                );
                let id = array(&mut s.ed, curve, row(3.0, 100.0, 90.0), Default::default());
                copy(&s.ed, id, 2, points[0])
            }
        };
        s.ed.out.notice = None;
        let was = bits(&s.ed);
        s.ed.doc.begin();
        s.ed.doc.add_line(corner, s.plan[2]).unwrap();
        assert!(!s.ed.commit("Line"), "{how}");
        let said = s.ed.out.notice.take().unwrap_or_default();
        assert!(said.contains("tie the plan"), "{how}: {said}");
        assert_eq!(bits(&s.ed), was, "{how}");
        // To anything no view follows, it may be joined.
        step(&mut s.ed, |ed| {
            ed.doc.begin();
            let far = ed.doc.add_point(v(4000.0, -500.0));
            ed.doc.add_line(corner, far).unwrap();
            assert!(ed.commit("Line"), "{how}: {:?}", ed.out.notice);
        });
        let end = s.plan[2];
        step(&mut s.ed, |ed| set_point(ed, end, v(1800.0, 300.0)));
        assert!(near(x(&s.ed, s.sill[2]), 1800.0));
    }
}

/// An array's copy is no source: its count down and up again, it is another. Its original is.
/// A link that comes to follow one all the same (a file's) is broken, and says so.
#[test]
fn a_view_follows_no_arrays_copy() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let post = line(&mut ed, v(0.0, 0.0), v(0.0, 500.0));
    let id = array(&mut ed, post[0], row(3.0, 1000.0, 0.0), Default::default());
    let copied = copy(&ed, id, 2, post[1]);
    let curve = ed.doc.array(id).unwrap().made.curves[&(2, post[0])];
    assert_eq!(point_source(&ed.doc, &Names::of(&ed.doc), copied), None);
    let own = link(&mut ed, view(), &[LinkSource::Point(post[1])]);
    let (y, l) = ed.doc.links().map(|(y, l)| (y, *l)).next().unwrap();
    for source in [
        LinkSource::Point(copied),
        LinkSource::Edge { curve, right: true },
    ] {
        ed.doc.begin();
        assert!(ed.doc.add_link(Link::new(l.view, source)).is_err());
        assert!(ed.doc.set_link(y, Link { source, ..l }).is_err());
        ed.doc.rollback();
    }
    set_point(&mut ed, post[1], v(200.0, 0.0));
    guides_follow(&ed);

    let mut doc = ed.doc.clone();
    let source = LinkSource::Point(copied);
    doc.insert_link(y, Link { source, ..l }).unwrap();
    let text = drift_io::save(&doc, &Default::default());
    let mut ed = Editor::new(drift_io::load(&text).expect("opens").0);
    let stays = ed.doc.shape(own[0]);
    assert_eq!(ed.broken_links().get(&y), Some(&Broken::Copied));
    set_point(&mut ed, post[1], v(300.0, 0.0));
    assert_eq!(ed.doc.shape(own[0]), stays);
    assert_eq!(ed.broken_links().get(&y), Some(&Broken::Copied));
}

// ----- Whatever is edited ------------------------------------------------------------------------

mod props {
    use proptest::prelude::*;

    use super::*;

    /// A plan: level lines of given lengths one above another, each from a fixed end, a circle
    /// and an offset. The points an edit moves.
    fn plan(ed: &mut Editor, lengths: &[f64]) -> (Vec<[EntityId; 3]>, EntityId) {
        ed.prefs.auto_relations = false;
        let mut lines = Vec::new();
        for (k, len) in lengths.iter().enumerate() {
            let y = 200.0 * k as f64;
            let l = line(ed, v(100.0 * k as f64, y), v(100.0 * k as f64 + len, y));
            ed.add_constraints("Level", &[Constraint::Horizontal { line: l[0] }])
                .unwrap();
            lines.push(l);
        }
        ed.doc.begin();
        let c = ed.doc.add_point(v(5000.0, 500.0));
        let circle = ed.doc.add_circle(c, 80.0).unwrap();
        assert!(ed.commit("Circle"));
        ed.offset(lines[0][0], 50.0, v(100.0, -50.0)).unwrap();
        (lines, circle)
    }

    #[derive(Clone, Debug)]
    enum Edit {
        /// Plan line `.0`'s far end (or its near one) to another place.
        End(usize, bool, f64, f64),
        Radius(f64),
        /// The end of target `.0` pulled about.
        Target(usize, f64, f64),
        /// A size on target `.0`: it may be one it can't take.
        Size(usize, f64),
        Delete(usize),
        Undo,
    }

    fn edit() -> impl Strategy<Value = Edit> {
        let at = -900.0..900.0f64;
        prop_oneof![
            6 => (0..4usize, any::<bool>(), at.clone(), at.clone())
                .prop_map(|(k, far, x, y)| Edit::End(k, far, x, y)),
            1 => (20.0..300.0f64).prop_map(Edit::Radius),
            2 => (0..4usize, at.clone(), at).prop_map(|(k, x, y)| Edit::Target(k, x, y)),
            3 => (0..4usize, 300.0..1500.0f64).prop_map(|(k, d)| Edit::Size(k, d)),
            1 => (0..4usize).prop_map(Edit::Delete),
            2 => Just(Edit::Undo),
        ]
    }

    /// Plan edits made to a drawing with a linked view and to the same plan alone: the plans
    /// are the same to the bit after each; every guide is at its source or broken; each target
    /// meets its relations, or has the shape it had; and undone, it is all as it began.
    fn follows(lengths: &[f64], edits: &[Edit]) -> Result<(), TestCaseError> {
        let mut bare = Editor::default();
        plan(&mut bare, lengths);
        let plan_ids: Vec<EntityId> = bare.doc.iter().map(|(id, _)| id).collect();
        let mut ed = Editor::default();
        let (lines, circle) = plan(&mut ed, lengths);
        let offset = ed.doc.offsets().next().unwrap().0;
        let mut from: Vec<LinkSource> = lines
            .iter()
            .flat_map(|l| [l[1], l[2]].map(LinkSource::Point))
            .collect();
        from.push(LinkSource::Edge {
            curve: circle,
            right: true,
        });
        from.push(LinkSource::OffsetVertex {
            offset,
            at: lines[0][2],
            leaving: true,
        });
        let guides = link(&mut ed, view(), &from);
        // One sill to a plan line, across its two guides.
        let mut sills = Vec::new();
        for k in 0..lines.len() {
            let y = -2000.0 - 100.0 * k as f64;
            let ends = [2 * k, 2 * k + 1].map(|g| {
                let a = ed.doc.defining_points([guides[g]]).into_iter().next();
                v(x(&ed, a.unwrap()), y)
            });
            let s = line(&mut ed, ends[0], ends[1]);
            for (p, g) in [(s[1], 2 * k), (s[2], 2 * k + 1)] {
                ed.add_constraints("On", &[on(p, guides[g])]).unwrap();
            }
            sills.push(s);
        }
        // Where a guide is.
        let guide = |ed: &Editor, g: usize| {
            let ends = ed.doc.defining_points([guides[g]]);
            x(ed, ends.into_iter().next().unwrap())
        };
        let mut states = vec![(ed.doc.clone(), bits(&ed))];
        let mut bare_depth = Vec::new();
        for e in edits {
            let n = lines.len();
            let shapes: Vec<_> = sills
                .iter()
                .map(|s| [s[1], s[2]].map(|p| bits(&ed).get(&p).copied()))
                .collect();
            let guides_were: Vec<f64> = (0..guides.len()).map(|g| guide(&ed, g)).collect();
            let depth = ed.history.undo_depth();
            let both = |ed: &mut Editor, bare: &mut Editor, f: &dyn Fn(&mut Editor)| {
                f(ed);
                f(bare);
                true
            };
            let on_plan = match *e {
                Edit::End(k, far, dx, dy) => {
                    let p = lines[k % n][1 + usize::from(far)];
                    let Ok(at) = ed.doc.point(p) else { continue };
                    both(&mut ed, &mut bare, &|ed| {
                        ed.doc.begin();
                        ed.doc.set_point(p, at + v(dx, dy)).unwrap();
                        ed.commit("Move");
                    })
                }
                Edit::Radius(r) => both(&mut ed, &mut bare, &|ed| {
                    ed.doc.begin();
                    ed.doc.set_radius(circle, r).unwrap();
                    ed.commit("Radius");
                }),
                Edit::Delete(k) => {
                    let p = lines[k % n][2];
                    if !ed.doc.contains(p) || k % n == 0 {
                        continue;
                    }
                    both(&mut ed, &mut bare, &|ed| {
                        ed.doc.begin();
                        ed.doc.delete([p]);
                        ed.commit("Delete");
                    })
                }
                Edit::Target(k, dx, dy) => {
                    let p = sills[k % n][2];
                    ed.doc.begin();
                    ed.drag(&[p], v(dx, dy), &[]);
                    ed.commit("Drag");
                    false
                }
                Edit::Size(k, value) => {
                    let s = sills[k % n];
                    let (a, b) = (s[1], s[2]);
                    let _ = ed.add_dimension(Constraint::Distance { a, b, value }, None);
                    false
                }
                Edit::Undo => {
                    if states.len() > 1 {
                        states.pop();
                        prop_assert!(ed.undo());
                        if bare_depth.pop() == Some(true) {
                            prop_assert!(bare.undo());
                        }
                        let (doc, was) = states.last().unwrap();
                        prop_assert!(ed.doc == *doc && bits(&ed) == *was, "undo");
                    }
                    continue;
                }
            };
            if ed.history.undo_depth() > depth {
                states.push((ed.doc.clone(), bits(&ed)));
                bare_depth.push(on_plan);
            }
            let (now, plain) = (bits(&ed), bits(&bare));
            for id in &plan_ids {
                prop_assert_eq!(now.get(id), plain.get(id), "{} after {:?}", id, e);
            }
            guides_follow(&ed);
            for (k, s) in sills.iter().enumerate() {
                let shape = [s[1], s[2]].map(|p| now.get(&p).copied());
                let at = [s[1], s[2]].map(|p| ed.doc.point(p).unwrap());
                let (from, to) = (guide(&ed, 2 * k), guide(&ed, 2 * k + 1));
                // (As near as a solve comes.)
                let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
                let size = ed
                    .doc
                    .constraints_on(s[1])
                    .find_map(|c| match ed.doc.constraint(c) {
                        Some(Constraint::Distance { value, .. }) => Some(*value),
                        _ => None,
                    });
                let met = near(at[0].x, from)
                    && near(at[1].x, to)
                    && size.is_none_or(|d| near(at[0].distance(at[1]), d));
                // (Its ends are free to go up and down: only a size under the span is one it
                // can't have.)
                let can = size.is_none_or(|d| d > (to - from).abs() + 1e-3);
                if size.is_none() && on_plan {
                    let far = [0, 1].map(|i| {
                        let was = shapes[k][i].unwrap();
                        at[i].distance(v(f64::from_bits(was[0]), f64::from_bits(was[1])))
                    });
                    let went = far[0].max(far[1]);
                    let shift = |g: usize| (guide(&ed, g) - guides_were[g]).abs();
                    let shift = shift(2 * k).max(shift(2 * k + 1));
                    // (Kept at the slope it had, it goes up or down its guides too.)
                    let was = [0, 1].map(|i| shapes[k][i].unwrap().map(f64::from_bits));
                    let slope = (was[1][1] - was[0][1]) / (was[1][0] - was[0][0]);
                    let shift = 2.0 * shift * slope.hypot(1.0);
                    prop_assert!(
                        went <= shift + 1e-3,
                        "sill {} went {}, its guides {}, after {:?}",
                        k,
                        went,
                        shift,
                        e
                    );
                }
                let dragged = matches!(e, Edit::Target(j, ..) if j % n == k);
                let kept = shape == shapes[k] || dragged;
                prop_assert!(
                    met || (kept && !can),
                    "sill {} {:?} across {} to {}, size {:?}, after {:?}",
                    k,
                    at,
                    from,
                    to,
                    size,
                    e
                );
            }
        }
        while states.len() > 1 {
            states.pop();
            prop_assert!(ed.undo());
            let (doc, was) = states.last().unwrap();
            prop_assert!(ed.doc == *doc && bits(&ed) == *was, "undo");
        }
        Ok(())
    }

    /// A line grown steep across its guides, which a solve that keeps its slope gives up on,
    /// follows them all the same.
    #[test]
    fn a_steep_line_across_two_guides_follows() {
        let end = |far, x, y| Edit::End(0, far, x, y);
        let edits = [
            end(false, 0.0, -408.8277573312277),
            Edit::Target(0, 0.0, 897.1998242676483),
            end(false, 740.7493009553427, 0.0),
            end(false, 186.79848017938937, 382.3118205409916),
            end(true, -225.96864333907038, 0.0),
        ];
        follows(&[589.0219530288852, 200.0, 200.0, 200.0], &edits).unwrap();
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        #[test]
        fn a_view_follows_whatever_is_edited(
            lengths in prop::collection::vec(200.0..1500.0f64, 2..5),
            edits in prop::collection::vec(edit(), 1..10),
        ) {
            follows(&lengths, &edits)?;
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]
        #[test]
        #[ignore = "heavy: run in release with --ignored"]
        fn a_view_follows_whatever_is_edited_heavy(
            lengths in prop::collection::vec(200.0..1500.0f64, 2..7),
            edits in prop::collection::vec(edit(), 1..30),
        ) {
            follows(&lengths, &edits)?;
        }
    }
}
