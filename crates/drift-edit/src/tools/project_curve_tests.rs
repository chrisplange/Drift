//! The Project tool on drawing curves (prototype): a line's or pen segment's two ends in one
//! pick, a circle's and an arc's silhouette edges as the view sees them, offsets' points by
//! lasting names, what breaks when a source is edited away, taken sources, the refusal of
//! sources drawn on the view's own guides, and the Inspector's words.

use drift_core::{Constraint, LayerId, LineKind, Path, Wall};

use super::*;
use crate::editor::{LinkFrame, LinkSource, ProjectStart, TIES_PLAN};

const TOL: f64 = 0.5;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn hover(ed: &mut Editor, tool: &mut ProjectTool, at: DVec2) {
    tool.handle(Input::Hover(Pointer::new(at, TOL)), ed);
}

fn hover_tol(ed: &mut Editor, tool: &mut ProjectTool, at: DVec2, tol: f64) {
    tool.handle(Input::Hover(Pointer::new(at, tol)), ed);
}

fn click(ed: &mut Editor, tool: &mut ProjectTool, at: DVec2) {
    let p = Pointer::new(at, TOL);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn at(ed: &Editor, id: EntityId) -> DVec2 {
    ed.doc.point(id).unwrap()
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 100.0;
    ed
}

/// The plan's frame: u along +x, looking up +y.
const START: ProjectStart = ProjectStart {
    s: DVec2::ZERO,
    u: DVec2::X,
    look: DVec2::Y,
};

/// A Project tool placed square 4 m below the plan, picking.
fn picking(ed: &mut Editor) -> ProjectTool {
    ed.project_from = Some(START);
    let mut tool = ProjectTool::default();
    click(ed, &mut tool, v(0.2, -4000.0));
    assert_eq!(tool.stage_name(), "pick");
    tool
}

fn frame(tool: &ProjectTool) -> LinkFrame {
    tool.frame().expect("picking")
}

fn live(ed: &Editor) -> usize {
    ed.live_links().count()
}

/// Each live guide's x (guides are square to +x here), in link order.
fn guide_xs(ed: &Editor) -> Vec<f64> {
    ed.live_links().map(|(_, l)| at(ed, l.guide.a).x).collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_xs(ed: &Editor, want: &[f64]) {
    let got = guide_xs(ed);
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(close(*g, *w), "{got:?} vs {want:?}");
    }
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> (EntityId, EntityId, EntityId) {
    ed.doc.begin();
    let pa = ed.doc.add_point(a);
    let pb = ed.doc.add_point(b);
    let l = ed.doc.add_line(pa, pb).unwrap();
    assert!(ed.commit("Line"));
    (l, pa, pb)
}

fn circle(ed: &mut Editor, c: DVec2, r: f64) -> (EntityId, EntityId) {
    ed.doc.begin();
    let pc = ed.doc.add_point(c);
    let id = ed.doc.add_circle(pc, r).unwrap();
    assert!(ed.commit("Circle"));
    (id, pc)
}

/// A counter-clockwise arc round `c` of radius `r` from angle `a0` to `a1` (degrees):
/// (arc, centre, start, end).
fn arc(ed: &mut Editor, c: DVec2, r: f64, a0: f64, a1: f64) -> [EntityId; 4] {
    let p = |a: f64| c + r * DVec2::from_angle(a.to_radians());
    ed.doc.begin();
    let pc = ed.doc.add_point(c);
    let ps = ed.doc.add_point(p(a0));
    let pe = ed.doc.add_point(p(a1));
    let id = ed.doc.add_arc(pc, ps, pe).unwrap();
    assert!(ed.commit("Arc"));
    [id, pc, ps, pe]
}

fn edge(curve: EntityId, toward: DVec2) -> LinkSource {
    LinkSource::Edge { curve, toward }
}

fn set_point(ed: &mut Editor, id: EntityId, p: DVec2) {
    ed.doc.begin();
    ed.doc.set_point(id, p).unwrap();
    assert!(ed.commit("Move"), "{:?}", ed.out.notice);
}

/// The one offset in the drawing.
fn the_offset(ed: &Editor) -> drift_core::OffsetId {
    ed.doc.offsets().next().expect("an offset").0
}

/// The offset's generated point nearest `p`.
fn offset_point_near(ed: &Editor, p: DVec2) -> EntityId {
    let o = ed.doc.offset(the_offset(ed)).unwrap();
    *o.made
        .points
        .values()
        .min_by(|a, b| {
            at(ed, **a)
                .distance(p)
                .partial_cmp(&at(ed, **b).distance(p))
                .unwrap()
        })
        .unwrap()
}

// ----- Lines and pen segments ---------------------------------------------------------------

/// A line's body offers both its ends; one click makes both guides as one undo step.
#[test]
fn a_line_body_offers_both_ends_in_one_step() {
    let mut ed = editor();
    let (l, a, b) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 200.0));
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(a), LinkSource::Point(b)]
    );
    assert_eq!(ed.hovered, Some(l), "the line is lit, not one end");
    click(&mut ed, &mut tool, v(500.0, 200.0));
    assert_xs(&ed, &[100.0, 900.0]);
    assert!(ed.undo());
    assert_eq!(live(&ed), 0, "one undo takes both");
}

/// A line seen end on gives one guide.
#[test]
fn a_line_seen_end_on_gives_one_guide() {
    let mut ed = editor();
    let (_, a, _) = line(&mut ed, v(500.0, 200.0), v(500.0, 800.0));
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 500.0));
    assert_eq!(tool.offered(), vec![LinkSource::Point(a)]);
    click(&mut ed, &mut tool, v(500.0, 500.0));
    assert_xs(&ed, &[500.0]);
}

/// A pen path's segment offers that segment's two nodes, not the whole path's ends.
#[test]
fn a_path_segment_offers_its_own_nodes() {
    let mut ed = editor();
    ed.doc.begin();
    let p: Vec<EntityId> = [
        v(0.0, 300.0),
        v(400.0, 300.0),
        v(600.0, 700.0),
        v(900.0, 700.0),
    ]
    .into_iter()
    .map(|q| ed.doc.add_point(q))
    .collect();
    let s0 = ed.doc.add_line(p[0], p[1]).unwrap();
    let c1 = ed.doc.add_point(v(500.0, 300.0));
    let c2 = ed.doc.add_point(v(600.0, 500.0));
    let s1 = ed.doc.add_bezier(p[1], c1, c2, p[2]).unwrap();
    let s2 = ed.doc.add_line(p[2], p[3]).unwrap();
    ed.doc
        .add_path(Path {
            curves: vec![s0, s1, s2],
            closed: false,
        })
        .unwrap();
    assert!(ed.commit("Pen"));
    let mut tool = picking(&mut ed);
    // The pen curve's body.
    let mid = ed.doc.shape(s1).unwrap().point_at(0.5);
    hover(&mut ed, &mut tool, mid);
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(p[1]), LinkSource::Point(p[2])],
        "the hovered segment's two nodes"
    );
    hover(&mut ed, &mut tool, v(750.0, 700.0));
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(p[2]), LinkSource::Point(p[3])]
    );
}

/// A wall face beats a sketch line beside it only where it is nearer the pointer.
#[test]
fn a_wall_face_beats_a_line_only_when_nearer() {
    let mut ed = editor();
    ed.doc.begin();
    let pa = ed.doc.add_point(v(0.0, 0.0));
    let pb = ed.doc.add_point(v(4000.0, 0.0));
    let c = ed.doc.add_line(pa, pb).unwrap();
    ed.doc.set_style(c, LineKind::Construction);
    let path = ed
        .doc
        .add_path(Path {
            curves: vec![c],
            closed: false,
        })
        .unwrap();
    ed.doc
        .add_wall(Wall::new(path, 100.0, LayerId::DEFAULT))
        .unwrap();
    assert!(ed.commit("Wall"));
    // The wall's faces are at y ±50; a line at y 60.
    let (_, la, lb) = line(&mut ed, v(1000.0, 60.0), v(2000.0, 60.0));
    let mut tool = picking(&mut ed);
    hover_tol(&mut ed, &mut tool, v(1500.0, 57.0), 20.0);
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(la), LinkSource::Point(lb)],
        "the line is nearer"
    );
    hover_tol(&mut ed, &mut tool, v(1500.0, 53.0), 20.0);
    let offered = tool.offered();
    assert_eq!(offered.len(), 2);
    assert!(
        offered.iter().all(|s| matches!(s, LinkSource::Corner(_))),
        "the face is nearer: its corners {offered:?}"
    );
}

// ----- Circles, arcs, ellipses ---------------------------------------------------------------

/// A circle offers its two silhouette edges (left, then right); they follow its radius and
/// its centre; undo puts them back.
#[test]
fn circle_edges_follow_radius_and_centre() {
    let mut ed = editor();
    let (c, centre) = circle(&mut ed, v(500.0, 500.0), 100.0);
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 600.0));
    assert_eq!(tool.offered(), vec![edge(c, -DVec2::X), edge(c, DVec2::X)]);
    assert_eq!(ed.hovered, Some(c));
    // Both edges' guides previewed (lines square to +x through each edge).
    let preview = tool.editor_preview(&ed);
    for x in [400.0, 600.0] {
        assert!(
            preview.iter().any(|i| matches!(i.shape,
                Shape::Line { a, b } if close(a.x, x) && close(b.x, x) && a.y < -1000.0)),
            "the edge at {x} previewed"
        );
    }
    click(&mut ed, &mut tool, v(500.0, 600.0));
    assert_xs(&ed, &[400.0, 600.0]);
    // The radius, as the Inspector sets it.
    ed.set_size(
        Constraint::Radius {
            curve: c,
            value: 0.0,
        },
        "150",
    )
    .expect("the radius");
    assert_xs(&ed, &[350.0, 650.0]);
    set_point(&mut ed, centre, v(700.0, 500.0));
    assert_xs(&ed, &[550.0, 850.0]);
    assert!(ed.undo());
    assert_xs(&ed, &[350.0, 650.0]);
    assert!(ed.undo());
    assert_xs(&ed, &[400.0, 600.0]);
    assert!(ed.broken_guides().is_empty());
}

/// A circle's centre is offered by hovering the centre itself.
#[test]
fn a_circle_centre_is_picked_at_the_centre() {
    let mut ed = editor();
    let (_, centre) = circle(&mut ed, v(500.0, 500.0), 100.0);
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 500.0));
    assert_eq!(tool.offered(), vec![LinkSource::Point(centre)]);
}

/// An arc offers an edge where its sweep reaches it, else the end furthest that way.
#[test]
fn arc_edges_inside_and_outside_the_sweep() {
    let mut ed = editor();
    // From -45° to 135°: the right edge (0°) is on it, the left (180°) isn't.
    let [a, _, _, end] = arc(&mut ed, v(1000.0, 1000.0), 100.0, -45.0, 135.0);
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(1000.0, 1100.0));
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(end), edge(a, DVec2::X)]
    );
    click(&mut ed, &mut tool, v(1000.0, 1100.0));
    let left = 1000.0 + 100.0 * 135f64.to_radians().cos();
    assert_xs(&ed, &[left, 1100.0]);
    // A half circle facing right, its ends straight above and below the centre: seen from
    // the left, its two ends are one guide.
    let [b, _, s, _] = arc(&mut ed, v(3000.0, 1000.0), 100.0, -90.0, 90.0);
    hover(&mut ed, &mut tool, v(3100.0, 1000.0));
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(s), edge(b, DVec2::X)]
    );
}

/// An edit of the sweep that takes the edge off the arc breaks its guide, which stays where
/// it was and is told; undo mends it.
#[test]
fn an_arc_sweep_edit_breaks_the_edge_and_undo_mends() {
    let mut ed = editor();
    let [a, _, s, _] = arc(&mut ed, v(1000.0, 1000.0), 100.0, -90.0, 90.0);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(1100.0, 1000.0));
    assert_eq!(live(&ed), 2);
    let i = ed
        .live_links()
        .find(|(_, l)| l.source == edge(a, DVec2::X))
        .map(|(i, _)| i)
        .expect("the right edge's guide");
    let g = ed.proof_links()[i].guide;
    ed.out.notice = None;
    // The start turned up to 30°: 0° leaves the sweep.
    let p30 = v(1000.0, 1000.0) + 100.0 * DVec2::from_angle(30f64.to_radians());
    set_point(&mut ed, s, p30);
    assert!(ed.proof_links()[i].broken, "broken, never moved");
    assert!(close(at(&ed, g.a).x, 1100.0), "left where it was");
    assert!(ed.broken_guides().contains(&i));
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("1 guide broken")),
        "{:?}",
        ed.out.notice
    );
    assert_eq!(
        ed.source_entity(edge(a, DVec2::X)),
        None,
        "nothing to light"
    );
    assert!(ed.undo());
    assert!(!ed.proof_links()[i].broken, "mended");
    assert!(close(at(&ed, g.a).x, 1100.0));
}

/// An ellipse's silhouette edges are where it reaches furthest each way, turned or not.
#[test]
fn ellipse_edges_are_its_extremes() {
    let mut ed = editor();
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 2000.0));
    let d = DVec2::from_angle(30f64.to_radians());
    let major = ed.doc.add_point(v(0.0, 2000.0) + 300.0 * d);
    let minor = ed.doc.add_point(v(0.0, 2000.0) + 100.0 * d.perp());
    let e = ed.doc.add_ellipse(c, major, minor).unwrap();
    assert!(ed.commit("Ellipse"));
    let mut tool = picking(&mut ed);
    let f = frame(&tool);
    let shape = ed.doc.shape(e).unwrap();
    let sampled = (0..20000)
        .map(|k| shape.point_at(std::f64::consts::TAU * k as f64 / 20000.0).x)
        .fold(f64::NEG_INFINITY, f64::max);
    let right = ed.source_pos(edge(e, DVec2::X)).unwrap();
    assert!((right.x - sampled).abs() < 1e-3, "{right} vs {sampled}");
    assert_eq!(ed.curve_sources(e, &f).len(), 2);
    let on = ed.doc.shape(e).unwrap().point_at(1.0);
    hover(&mut ed, &mut tool, on);
    assert_eq!(tool.offered(), vec![edge(e, -DVec2::X), edge(e, DVec2::X)]);
}

// ----- Offsets -------------------------------------------------------------------------------

/// An offset's end is a source, named by the offset: its guide follows the offset distance
/// and the source curve's edits.
#[test]
fn an_offset_end_follows_distance_and_source() {
    let mut ed = editor();
    let (l, _, b) = line(&mut ed, v(100.0, 200.0), v(900.0, 600.0));
    ed.offset(l, 100.0, v(100.0, 600.0)).expect("an offset");
    let x = the_offset(&ed);
    let end = offset_point_near(&ed, v(900.0, 600.0));
    let src = ed.point_source(end).expect("an offset's end is a source");
    assert!(
        matches!(src, LinkSource::OffsetVertex { offset, at, leaving: false } if offset == x && at == b),
        "{src:?}"
    );
    let mut tool = picking(&mut ed);
    let p = at(&ed, end);
    click(&mut ed, &mut tool, p);
    assert_eq!(live(&ed), 1, "{:?}", ed.out.notice);
    let follows = |ed: &Editor| {
        let now = ed.source_pos(src).unwrap();
        close(guide_xs(ed)[0], now.x)
    };
    assert!(follows(&ed));
    let was = guide_xs(&ed)[0];
    ed.set_offset_distance(&[x], "250").unwrap();
    assert!(follows(&ed));
    assert!(!close(guide_xs(&ed)[0], was), "it moved with the distance");
    let was = guide_xs(&ed)[0];
    set_point(&mut ed, b, v(1200.0, 600.0));
    assert!(follows(&ed));
    assert!(!close(guide_xs(&ed)[0], was), "it moved with the source");
    assert!(ed.broken_guides().is_empty());
}

/// An offset curve's body offers its two ends.
#[test]
fn an_offset_curve_body_offers_its_ends() {
    let mut ed = editor();
    let (l, a, b) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    ed.offset(l, 300.0, v(500.0, 600.0)).expect("an offset");
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(500.0, 500.0));
    let offered = tool.offered();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(matches!(offered[0], LinkSource::OffsetVertex { at, .. } if at == a));
    assert!(matches!(offered[1], LinkSource::OffsetVertex { at, .. } if at == b));
    click(&mut ed, &mut tool, v(500.0, 500.0));
    assert_xs(&ed, &[100.0, 900.0]);
}

/// An offset circle's edges follow the offset distance.
#[test]
fn an_offset_circles_edges_follow_the_distance() {
    let mut ed = editor();
    let (c, _) = circle(&mut ed, v(500.0, 500.0), 100.0);
    ed.offset(c, 50.0, v(500.0, 700.0)).expect("an offset");
    let x = the_offset(&ed);
    let outer = *ed
        .doc
        .offset(x)
        .unwrap()
        .made
        .curves
        .values()
        .next()
        .unwrap();
    let mut tool = picking(&mut ed);
    hover(&mut ed, &mut tool, v(650.0, 500.0));
    assert_eq!(
        tool.offered(),
        vec![edge(outer, -DVec2::X), edge(outer, DVec2::X)]
    );
    click(&mut ed, &mut tool, v(650.0, 500.0));
    assert_xs(&ed, &[350.0, 650.0]);
    ed.set_offset_distance(&[x], "80").unwrap();
    assert_xs(&ed, &[320.0, 680.0]);
}

/// Two lines offset as one chain: guides on the chain's start, its corner and its far end.
/// A cut of the first source line rebuilds the offset on three curves (the new piece is
/// between old ones): every guide follows its point.
/// A cut of the last source line leaves the far piece out of the offset (an offset never
/// adopts curves past its old last one), so the far end's name no longer names a point: that
/// guide breaks where it was, never jumps onto the offset's new end; undo mends it.
#[test]
fn a_rebuilt_offset_follows_or_breaks_never_jumps() {
    let mut ed = editor();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(1000.0, 0.0));
    let c = ed.doc.add_point(v(1000.0, 800.0));
    let l1 = ed.doc.add_line(a, b).unwrap();
    let l2 = ed.doc.add_line(b, c).unwrap();
    assert!(ed.commit("Lines"));
    // Inside the corner: the offset starts at (0, 100), turns at (900, 100) and ends at
    // (900, 800).
    ed.offset(l1, 100.0, v(500.0, 50.0)).expect("an offset");
    let start = offset_point_near(&ed, v(0.0, 100.0));
    let corner = offset_point_near(&ed, v(900.0, 100.0));
    let far = offset_point_near(&ed, v(900.0, 800.0));
    assert!(close(at(&ed, corner).x, 900.0) && close(at(&ed, corner).y, 100.0));
    assert!(close(at(&ed, far).y, 800.0));
    let names: Vec<LinkSource> = [start, corner, far]
        .into_iter()
        .map(|p| ed.point_source(p).expect("named"))
        .collect();
    assert!(matches!(names[0], LinkSource::OffsetVertex { at, leaving: true, .. } if at == a));
    assert!(matches!(names[1], LinkSource::OffsetVertex { at, .. } if at == b));
    assert!(matches!(names[2], LinkSource::OffsetVertex { at, leaving: false, .. } if at == c));
    // Two views: one looking up (u = +x) for the start and the corner, one looking along x
    // (u = -y) for the corner and the far end (seen from below they'd be one guide).
    let up = LinkFrame {
        s_origin: DVec2::ZERO,
        u: DVec2::X,
        t_origin: v(0.0, -4000.0),
        v: DVec2::X,
        reach: [-500.0, 500.0],
    };
    let side = LinkFrame {
        s_origin: DVec2::ZERO,
        u: -DVec2::Y,
        t_origin: v(-4000.0, 0.0),
        v: -DVec2::Y,
        reach: [-500.0, 500.0],
    };
    ed.add_proof_links(&[names[0], names[1]], up)
        .expect("guides");
    ed.add_proof_links(&[names[1], names[2]], side)
        .expect("guides");
    // Each guide's place along its view: x for the first two, y for the others.
    let places = |ed: &Editor| -> Vec<f64> {
        ed.live_links()
            .map(|(i, l)| {
                let p = at(ed, l.guide.a);
                if i < 2 { p.x } else { p.y }
            })
            .collect()
    };
    let want = [0.0, 900.0, 100.0, 800.0];
    let check = |ed: &Editor, why: &str| {
        let got = places(ed);
        assert!(
            got.iter().zip(want).all(|(g, w)| close(*g, w)),
            "{why}: {got:?}"
        );
    };
    check(&ed, "made");
    // Cut the first source line: rebuilt on three curves, all follow.
    ed.split_at(l1, v(500.0, 0.0)).expect("a cut");
    assert_eq!(ed.doc.offset(the_offset(&ed)).unwrap().source.len(), 3);
    assert!(ed.broken_guides().is_empty(), "{:?}", ed.broken_guides());
    check(&ed, "after the first cut");
    // Cut the last source line: the far piece is left out; the far end's guide breaks.
    ed.out.notice = None;
    ed.split_at(l2, v(1000.0, 400.0)).expect("a cut");
    assert!(close(
        at(&ed, offset_point_near(&ed, v(900.0, 400.0))).y,
        400.0
    ));
    let broken = ed.broken_guides();
    assert_eq!(broken, vec![3], "only the far end's");
    check(&ed, "left where it was, not on the new end");
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("1 guide broken")),
        "{:?}",
        ed.out.notice
    );
    assert!(ed.undo());
    assert!(ed.broken_guides().is_empty(), "mended");
    check(&ed, "after undo");
}

// ----- Deleting, taken, refusals, words --------------------------------------------------------

/// Deleting a circle breaks its edge guides and says so; undo mends them.
#[test]
fn deleting_a_circle_breaks_its_edges() {
    let mut ed = editor();
    let (c, centre) = circle(&mut ed, v(500.0, 500.0), 100.0);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(500.0, 600.0));
    assert_eq!(live(&ed), 2);
    ed.out.notice = None;
    ed.selection = [c, centre].into();
    ed.delete_selection();
    assert_eq!(ed.broken_guides().len(), 2);
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("2 guides broken")),
        "{:?}",
        ed.out.notice
    );
    assert_xs(&ed, &[400.0, 600.0]);
    assert!(ed.undo());
    assert!(ed.broken_guides().is_empty());
}

/// What has a guide in this view isn't offered again: a circle picked twice, a line whose end
/// was picked before.
#[test]
fn taken_sources_arent_offered_again() {
    let mut ed = editor();
    circle(&mut ed, v(500.0, 500.0), 100.0);
    let (_, a, b) = line(&mut ed, v(1000.0, 200.0), v(1800.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(500.0, 600.0));
    hover(&mut ed, &mut tool, v(1800.0, 200.0));
    click(&mut ed, &mut tool, v(1800.0, 200.0));
    assert_eq!(live(&ed), 3);
    hover(&mut ed, &mut tool, v(500.0, 400.0));
    assert!(tool.offered().is_empty());
    assert_eq!(tool.hint(), "These points already have guides in this view");
    hover(&mut ed, &mut tool, v(1400.0, 200.0));
    assert_eq!(tool.offered(), vec![LinkSource::Point(a)]);
    let _ = b;
}

/// A floor drawn on two guides and a ceiling offset up from it: the ceiling follows the
/// view's guides, so it isn't offered in that view (nor made by hand). It may be projected
/// into another view; but a relation that would make that view's guide hold the floor the
/// ceiling comes from is refused (a cycle through the offset).
#[test]
fn an_offset_of_guide_held_geometry_cant_feed_its_own_view() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(100.0, 200.0));
    click(&mut ed, &mut tool, v(900.0, 200.0));
    let f = frame(&tool);
    let (g0, g1) = (ed.proof_links()[0].guide, ed.proof_links()[1].guide);
    let floor = line(&mut ed, v(100.0, -4000.0), v(900.0, -4000.0));
    ed.add_constraints(
        "On curve",
        &[
            Constraint::PointOnCurve {
                point: floor.1,
                curve: g0.line,
            },
            Constraint::PointOnCurve {
                point: floor.2,
                curve: g1.line,
            },
        ],
    )
    .expect("the floor on its guides");
    ed.offset(floor.0, 300.0, v(500.0, -3600.0))
        .expect("the ceiling");
    let ceiling_end = offset_point_near(&ed, v(100.0, -3700.0));
    let src = ed.point_source(ceiling_end).expect("named");
    assert!(ed.follows_view(src, &f));
    // Hovered in its own view: refused, with a note.
    hover(&mut ed, &mut tool, v(500.0, -3700.0));
    assert!(tool.offered().is_empty());
    assert_eq!(
        tool.hint(),
        "This is drawn on this view's guides: it can't be projected into it"
    );
    hover(&mut ed, &mut tool, v(500.0, -4000.0));
    assert!(tool.offered().is_empty(), "nor the floor itself");
    assert!(ed.add_proof_links(&[src], f).is_err(), "nor by hand");
    // Another view, looking along x: allowed.
    let side = LinkFrame {
        s_origin: DVec2::ZERO,
        u: DVec2::Y,
        t_origin: v(-8000.0, 0.0),
        v: DVec2::Y,
        reach: [-500.0, 500.0],
    };
    let i = ed.add_proof_links(&[src], side).expect("another view")[0];
    let g2 = ed.proof_links()[i].guide;
    // A floor point on that new guide: the guide would hold what its own source comes from.
    ed.out.notice = None;
    let n = ed.doc.constraints().count();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::PointOnCurve {
            point: floor.1,
            curve: g2.line,
        })
        .unwrap();
    assert!(!ed.commit("On curve"), "refused");
    assert_eq!(ed.out.notice.as_deref(), Some(TIES_PLAN));
    assert_eq!(ed.doc.constraints().count(), n);
}

/// The Inspector's words for each kind, and the lighting between curves and their guides.
#[test]
fn inspector_words_and_lighting() {
    let mut ed = editor();
    let (l, _, _) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let (c, _) = circle(&mut ed, v(2000.0, 500.0), 100.0);
    let [a, _, _, _] = arc(&mut ed, v(3000.0, 500.0), 100.0, -45.0, 45.0);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(500.0, 200.0));
    click(&mut ed, &mut tool, v(2000.0, 600.0));
    click(&mut ed, &mut tool, v(2000.0, 500.0));
    // The arc's right edge (its left one is an end).
    let p0 = v(3100.0, 500.0);
    click(&mut ed, &mut tool, p0);
    let words: Vec<String> = (0..ed.proof_links().len())
        .map(|i| ed.link_source_label(i))
        .collect();
    assert_eq!(
        words,
        vec![
            format!("Line {l}, start"),
            format!("Line {l}, end"),
            format!("Circle {c}, left edge"),
            format!("Circle {c}, right edge"),
            format!("Circle {c}, centre"),
            format!("Arc {a}, start"),
            format!("Arc {a}, right edge"),
        ]
    );
    // Lighting: the circle lights its edge guides; an edge guide lights the circle; the line
    // lights its ends' guides.
    let lines: Vec<EntityId> = ed.proof_links().iter().map(|l| l.guide.line).collect();
    let lit = ed.link_partners([c]);
    assert!(
        lit.contains(&lines[2]) && lit.contains(&lines[3]),
        "{lit:?}"
    );
    assert!(ed.link_partners([lines[3]]).contains(&c));
    let lit = ed.link_partners([l]);
    assert!(lit.contains(&lines[0]) && lit.contains(&lines[1]));
    assert_eq!(ed.link_source_id(3), Some(c));
    // Backspace takes the last guide back.
    tool.key(ToolKey::Backspace, None, &mut ed);
    assert_eq!(live(&ed), 6);
}

/// Offsets' words: an end, a start, a corner.
#[test]
fn inspector_words_for_offsets() {
    let mut ed = editor();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(1000.0, 0.0));
    let c = ed.doc.add_point(v(1000.0, 800.0));
    let l1 = ed.doc.add_line(a, b).unwrap();
    let l2 = ed.doc.add_line(b, c).unwrap();
    assert!(ed.commit("Lines"));
    ed.offset(l1, 100.0, v(500.0, 50.0)).expect("an offset");
    let names: Vec<LinkSource> = [v(0.0, 100.0), v(900.0, 100.0), v(900.0, 800.0)]
        .into_iter()
        .map(|p| ed.point_source(offset_point_near(&ed, p)).unwrap())
        .collect();
    let words: Vec<String> = names
        .iter()
        .map(|s| ed.source_label(*s, DVec2::X))
        .collect();
    assert_eq!(
        words,
        vec![
            format!("Offset of {l1}, start"),
            format!("Offset of {l2}, corner"),
            format!("Offset of {l2}, end"),
        ]
    );
}

/// Hovering keeps no per-frame rebuild: the guide-held parts are made once per make-up.
#[test]
fn the_guide_held_parts_are_reused() {
    let mut ed = editor();
    line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    circle(&mut ed, v(2000.0, 500.0), 100.0);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(500.0, 200.0));
    hover(&mut ed, &mut tool, v(2000.0, 600.0));
    let first = ed
        .guide_held_cache
        .borrow()
        .as_ref()
        .map(|(k, r)| (*k, r.clone()));
    hover(&mut ed, &mut tool, v(2100.0, 500.0));
    let second = ed
        .guide_held_cache
        .borrow()
        .as_ref()
        .map(|(k, r)| (*k, r.clone()));
    let (Some((k1, r1)), Some((k2, r2))) = (first, second) else {
        panic!("made");
    };
    assert_eq!(k1, k2);
    assert!(std::rc::Rc::ptr_eq(&r1, &r2), "reused, not rebuilt");
}

// ----- Review findings -------------------------------------------------------------------------

/// An arc whose extreme is one of its ends (a quarter arc) offers that end, a point: turning
/// the end inwards a little keeps the guide on it, never breaks it. Picked by its point first,
/// the body doesn't offer the same spot again.
#[test]
fn an_arc_extreme_on_an_end_is_that_end() {
    let mut ed = editor();
    let c = v(1000.0, 1000.0);
    let [a, _, s, e] = arc(&mut ed, c, 100.0, 0.0, 90.0);
    let mut tool = picking(&mut ed);
    let mid = c + 100.0 * DVec2::from_angle(45f64.to_radians());
    hover(&mut ed, &mut tool, mid);
    assert_eq!(
        tool.offered(),
        vec![LinkSource::Point(e), LinkSource::Point(s)],
        "no edge on an end"
    );
    click(&mut ed, &mut tool, mid);
    assert_xs(&ed, &[1000.0, 1100.0]);
    ed.out.notice = None;
    // A nudge of 1e-5 mm, then 1° counter-clockwise: the start is still the rightmost point.
    set_point(&mut ed, s, v(1100.0, 1000.00001));
    assert!(ed.broken_guides().is_empty(), "{:?}", ed.out.notice);
    let p1 = c + 100.0 * DVec2::from_angle(1f64.to_radians());
    set_point(&mut ed, s, p1);
    assert!(ed.broken_guides().is_empty(), "{:?}", ed.out.notice);
    assert_eq!(ed.out.notice, None);
    assert_xs(&ed, &[1000.0, p1.x]);
    // Another quarter arc: its start picked as a point first, then its body.
    let [_, _, s2, e2] = arc(&mut ed, v(3000.0, 1000.0), 100.0, 0.0, 90.0);
    click(&mut ed, &mut tool, v(3100.0, 1000.0));
    let mid2 = v(3000.0, 1000.0) + 100.0 * DVec2::from_angle(45f64.to_radians());
    hover(&mut ed, &mut tool, mid2);
    assert_eq!(tool.offered(), vec![LinkSource::Point(e2)]);
    click(&mut ed, &mut tool, mid2);
    let xs = guide_xs(&ed);
    assert_eq!(
        xs.iter().filter(|x| close(**x, 3100.0)).count(),
        1,
        "one guide at the start: {xs:?}"
    );
    let _ = (a, s2);
}

/// An edge is judged taken by where it is: a circle's edge and a line's end that meet have
/// one guide, whichever is picked first.
#[test]
fn an_edge_and_a_point_in_one_place_are_guided_once() {
    let mut ed = editor();
    let (c, _) = circle(&mut ed, v(500.0, 500.0), 100.0);
    let (_, end, _) = line(&mut ed, v(600.0, 500.0), v(900.0, 800.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(500.0, 400.0));
    assert_xs(&ed, &[400.0, 600.0]);
    hover(&mut ed, &mut tool, v(600.0, 500.0));
    assert!(tool.offered().is_empty(), "{:?}", tool.offered());
    assert_eq!(tool.hint(), "This point already has a guide in this view");
    // The other way round: the line's end first, then the circle offers its left edge only.
    let mut ed = editor();
    let (c2, _) = circle(&mut ed, v(500.0, 500.0), 100.0);
    line(&mut ed, v(600.0, 500.0), v(900.0, 800.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(600.0, 500.0));
    hover(&mut ed, &mut tool, v(500.0, 400.0));
    assert_eq!(tool.offered(), vec![edge(c2, -DVec2::X)]);
    let _ = (c, end);
}

/// A guide can't be offset (its offset would land on the locked guides layer and follow the
/// guide), and nothing that comes from a guide of a view is offered in that view.
#[test]
fn a_guide_cant_be_offset_nor_fed_back_into_its_view() {
    let mut ed = editor();
    let (_, a, _) = line(&mut ed, v(100.0, 200.0), v(900.0, 200.0));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(100.0, 200.0));
    let f = frame(&tool);
    let g = ed.proof_links()[0].guide;
    let n = ed.doc.offsets().count();
    assert!(ed.offset(g.line, 100.0, v(300.0, -4000.0)).is_err());
    assert_eq!(ed.doc.offsets().count(), n, "nothing made");
    assert!(ed.follows_view(LinkSource::Point(g.a), &f));
    assert!(ed.add_proof_links(&[LinkSource::Point(g.a)], f).is_err());
    assert!(!ed.follows_view(LinkSource::Point(a), &f));
}

/// Zoomed out, a small circle's outline under the pointer beats its centre within reach: the
/// two edges are offered. A point lying on the hovered curve (a tee's end) still wins.
#[test]
fn a_small_circles_outline_beats_its_centre() {
    let mut ed = editor();
    let (c, centre) = circle(&mut ed, v(500.0, 500.0), 20.0);
    ed.doc.begin();
    let p0 = ed.doc.add_point(v(0.0, 300.0));
    let p1 = ed.doc.add_point(v(1000.0, 300.0));
    ed.doc.add_line(p0, p1).unwrap();
    let t = ed.doc.add_point(v(700.0, 300.0));
    let t2 = ed.doc.add_point(v(700.0, 0.0));
    ed.doc.add_line(t, t2).unwrap();
    assert!(ed.commit("Lines"));
    let mut tool = picking(&mut ed);
    hover_tol(&mut ed, &mut tool, v(500.0, 520.0), 25.0);
    assert_eq!(tool.offered(), vec![edge(c, -DVec2::X), edge(c, DVec2::X)]);
    hover_tol(&mut ed, &mut tool, v(500.0, 501.0), 25.0);
    assert_eq!(tool.offered(), vec![LinkSource::Point(centre)]);
    hover_tol(&mut ed, &mut tool, v(705.0, 301.0), 25.0);
    assert_eq!(tool.offered(), vec![LinkSource::Point(t)]);
}

/// A point two lines share is named by the line whose body was picked.
#[test]
fn a_shared_end_is_named_by_the_picked_line() {
    let mut ed = editor();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 300.0));
    let b = ed.doc.add_point(v(400.0, 300.0));
    let c = ed.doc.add_point(v(900.0, 600.0));
    let first = ed.doc.add_line(a, b).unwrap();
    let second = ed.doc.add_line(b, c).unwrap();
    assert!(ed.commit("Lines"));
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(650.0, 450.0));
    let words: Vec<String> = (0..ed.proof_links().len())
        .map(|i| ed.link_source_label(i))
        .collect();
    assert_eq!(
        words,
        vec![
            format!("Line {second}, start"),
            format!("Line {second}, end")
        ]
    );
    // The shared point picked alone is named by the first line, as before.
    click(&mut ed, &mut tool, v(0.0, 300.0));
    assert_eq!(ed.link_source_label(2), format!("Line {first}, start"));
}

/// The linked view's band reaches a circle's edges, not just its centre.
#[test]
fn the_band_reaches_a_circles_edges() {
    let mut ed = editor();
    circle(&mut ed, v(500.0, 500.0), 100.0);
    line(&mut ed, v(800.0, 200.0), v(900.0, 200.0));
    let x = ed.plan_extent(&START).expect("a plan");
    assert!(close(x.first.x, 400.0), "{:?}", x.first);
    assert!(close(x.last.x, 900.0), "{:?}", x.last);
    assert!(close(x.far, 600.0), "{}", x.far);
}

/// An edge whose arc no longer reaches it says so, not that its source is gone.
#[test]
fn an_arc_edge_off_its_sweep_says_so() {
    let mut ed = editor();
    let c = v(1000.0, 1000.0);
    let [a, _, _, e] = arc(&mut ed, c, 100.0, -90.0, 90.0);
    let mut tool = picking(&mut ed);
    click(&mut ed, &mut tool, v(1100.0, 1000.0));
    let i = ed
        .live_links()
        .find(|(_, l)| l.source == edge(a, DVec2::X))
        .map(|(i, _)| i)
        .expect("the right edge");
    ed.out.notice = None;
    set_point(
        &mut ed,
        e,
        c + 100.0 * DVec2::from_angle((-30f64).to_radians()),
    );
    assert!(ed.proof_links()[i].broken);
    assert_eq!(
        ed.out.notice.as_deref(),
        Some("1 guide broken: its arc no longer reaches that edge")
    );
    assert_eq!(ed.link_broken_why(i), "its arc no longer reaches this edge");
    // Gone with its arc: its source is gone.
    ed.selection = [a].into();
    ed.delete_selection();
    assert_eq!(ed.link_broken_why(i), "its source is gone");
}
