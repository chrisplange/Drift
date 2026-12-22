//! #589 step 6: a wall's faces, jambs and corners snap and dimension as references in Line,
//! Move, Dimension and the Wall tool. A point snapped to one is a new point of its own, and
//! a relation the snap implies is kept only where the face can hold it.

use drift_core::{Constraint, EntityKind, WallId};
use drift_geom::{Snap, SnapKind};

use super::dimension::{DimBase, DimensionTool};
use super::picking::Target;
use super::*;
use crate::build::{BuildHit, OpeningPart};

const TOL: f64 = 5.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A pointer at `at` snapped as `kind` to `entity` (exactly, whatever else is near).
fn snapped(at: DVec2, kind: SnapKind, entity: EntityId) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.snap = Some(Snap {
        at,
        kind,
        entity: Some(entity),
    });
    p
}

fn click_with(ed: &mut Editor, tool: &mut dyn Tool, p: Pointer) {
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

/// A drawing with automatic relations on, walls 100 thick.
fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.prefs.wall_thickness = 100.0;
    ed
}

fn run(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        click_with(ed, tool.as_mut(), Pointer::new(*at, TOL));
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

/// An L wall along y = 0 then up x = 4000, with a door in its first segment.
fn l_wall_with_door() -> (Editor, WallId) {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let mut tool = ToolKind::Opening.create();
    click_with(&mut ed, tool.as_mut(), Pointer::new(v(2000.0, 0.0), TOL));
    assert_eq!(ed.doc.openings().count(), 1, "a door");
    (ed, w)
}

/// The made point nearest `at`.
fn made_point(ed: &Editor, at: DVec2) -> EntityId {
    ed.doc
        .iter()
        .filter(|(id, e)| e.kind.is_point() && ed.is_made(*id))
        .min_by(|a, b| {
            let d = |id| ed.doc.point(id).unwrap().distance(at);
            d(a.0).total_cmp(&d(b.0))
        })
        .map(|(id, _)| id)
        .expect("a made point")
}

fn line_ends(ed: &Editor, line: EntityId) -> (EntityId, EntityId) {
    match ed.doc.get(line).unwrap().kind {
        EntityKind::Line { a, b } => (a, b),
        k => panic!("not a line: {k:?}"),
    }
}

fn mid(ed: &Editor, line: EntityId) -> DVec2 {
    let (a, b) = line_ends(ed, line);
    (ed.doc.point(a).unwrap() + ed.doc.point(b).unwrap()) / 2.0
}

/// The face piece whose middle is nearest `near`.
fn face_near(ed: &Editor, near: DVec2) -> EntityId {
    ed.doc
        .iter()
        .filter(|(id, _)| ed.build_at(*id).is_some_and(BuildHit::is_face))
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .map(|(id, _)| id)
        .min_by(|a, b| {
            let d = |id| mid(ed, id).distance(near);
            d(*a).total_cmp(&d(*b))
        })
        .expect("a face")
}

/// The door's jambs.
fn jambs(ed: &Editor) -> Vec<EntityId> {
    ed.doc
        .iter()
        .map(|(id, _)| id)
        .filter(|id| {
            matches!(
                ed.build_at(*id),
                Some(BuildHit::Opening {
                    part: OpeningPart::Jamb,
                    ..
                })
            )
        })
        .collect()
}

/// Lines nothing makes.
fn own_lines(ed: &Editor) -> Vec<EntityId> {
    ed.doc
        .iter()
        .filter(|(id, e)| matches!(e.kind, EntityKind::Line { .. }) && ed.build_at(*id).is_none())
        .map(|(id, _)| id)
        .collect()
}

/// Every stored relation holds what it names: none is left inert on a wall.
fn assert_all_hold(ed: &Editor) {
    for (id, c) in ed.doc.constraints() {
        assert!(
            ed.refused_on_walls(c).is_none(),
            "{id:?} {c:?} can't hold on the wall"
        );
    }
}

#[test]
fn lines_snapped_to_a_wall_are_their_own_and_outlive_it() {
    let (mut ed, w) = l_wall_with_door();
    let corner = made_point(&ed, v(0.0, 50.0));
    let face = face_near(&ed, v(500.0, 50.0));
    let jamb = jambs(&ed)[0];
    let (jamb_end, _) = line_ends(&ed, jamb);
    assert!(ed.is_made(corner) && ed.is_made(face) && ed.is_made(jamb_end));
    let mut tool = LineTool::default();
    let at = ed.doc.point(corner).unwrap();
    click_with(&mut ed, &mut tool, snapped(at, SnapKind::Endpoint, corner));
    let at = mid(&ed, face);
    click_with(&mut ed, &mut tool, snapped(at, SnapKind::Midpoint, face));
    let at = ed.doc.point(jamb_end).unwrap();
    click_with(
        &mut ed,
        &mut tool,
        snapped(at, SnapKind::Endpoint, jamb_end),
    );
    // On a face away from it: only placed there (walls relate only to walls, #313).
    let along = face_near(&ed, v(3000.0, 50.0));
    let at = mid(&ed, along) + v(100.0, 0.0);
    click_with(&mut ed, &mut tool, snapped(at, SnapKind::OnCurve, along));
    tool.handle(Input::Finish, &mut ed);
    let lines = own_lines(&ed);
    assert_eq!(lines.len(), 3);
    for l in &lines {
        let (a, b) = line_ends(&ed, *l);
        assert!(!ed.is_made(a) && !ed.is_made(b), "its own points");
    }
    assert_all_hold(&ed);
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Midpoint { .. })),
        "no Midpoint on a face"
    );
    assert_eq!(ed.doc.constraints_on(along).count(), 0, "not held on it");
    // Deleting the wall keeps the lines drawn to it.
    let ends: Vec<_> = lines.iter().map(|l| line_ends(&ed, *l)).collect();
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.delete_selection();
    assert_eq!(ed.doc.walls().count(), 0);
    for (l, (a, b)) in lines.iter().zip(ends) {
        assert!(ed.doc.contains(*l) && ed.doc.contains(a) && ed.doc.contains(b));
    }
}

#[test]
fn a_point_dropped_on_a_wall_is_placed_not_joined() {
    let (mut ed, _) = l_wall_with_door();
    ed.doc.begin();
    let (pa, pb) = (
        ed.doc.add_point(v(5000.0, 500.0)),
        ed.doc.add_point(v(5000.0, 1000.0)),
    );
    let line = ed.doc.add_line(pa, pb).unwrap();
    ed.commit("Line");
    let corner = made_point(&ed, v(0.0, 50.0));
    let face = face_near(&ed, v(500.0, 50.0));
    let drag = |ed: &mut Editor, from: DVec2, to: Pointer| {
        let mut sel = SelectTool::default();
        let m = Modifiers::default();
        ed.selection.clear();
        sel.handle(Input::DragStart(Pointer::new(from, TOL), m), ed);
        sel.handle(Input::Drag(to), ed);
        sel.handle(Input::DragEnd(to, m), ed);
    };
    let at = ed.doc.point(corner).unwrap();
    drag(
        &mut ed,
        v(5000.0, 500.0),
        snapped(at, SnapKind::Endpoint, corner),
    );
    assert!(ed.doc.contains(pa) && ed.doc.contains(corner), "not merged");
    assert_eq!(line_ends(&ed, line), (pa, pb));
    assert!(
        ed.doc.point(pa).unwrap().distance(at) < 1e-6,
        "placed there"
    );
    assert_eq!(ed.doc.constraints_on(pa).count(), 0, "held by nothing");
    let at = mid(&ed, face);
    drag(
        &mut ed,
        v(5000.0, 1000.0),
        snapped(at, SnapKind::Midpoint, face),
    );
    assert!(
        ed.doc.point(pb).unwrap().distance(at) < 1e-6,
        "placed there"
    );
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Midpoint { .. })),
        "no Midpoint on a face"
    );
    assert_all_hold(&ed);
}

#[test]
fn faces_dimension_driving_and_jambs_as_references() {
    let mut ed = editor();
    let a = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    run(&mut ed, &[v(0.0, 3000.0), v(4000.0, 3000.0)]);
    let mut tool = ToolKind::Opening.create();
    click_with(&mut ed, tool.as_mut(), Pointer::new(v(2000.0, 0.0), TOL));
    // The first wall stays put.
    let pins: Vec<Constraint> = ed
        .wall_curves(a)
        .into_iter()
        .flat_map(|c| ed.doc.get(c).unwrap().kind.points().collect::<Vec<_>>())
        .map(|point| Constraint::Fix {
            point,
            at: ed.doc.point(point).unwrap(),
        })
        .collect();
    ed.add_constraints("Fix", &pins).unwrap();
    let fa = face_near(&ed, v(500.0, 50.0));
    let fb = face_near(&ed, v(500.0, 2950.0));
    let base = DimensionTool::pair(&ed, Target::Entity(fa), Target::Entity(fb));
    assert_eq!(
        base,
        Some(DimBase::PointLine(fa, fb)),
        "from the face itself"
    );
    let c = DimensionTool::dimension(&ed, base.unwrap(), v(500.0, 1500.0)).unwrap();
    let id = ed.add_dimension(c, None).expect("added");
    assert!(!ed.doc.is_driven(id), "driving: {:?}", ed.out.notice);
    ed.set_dimension_text(id, "3600").expect("typed");
    let c = ed.doc.constraint(id).unwrap();
    let m = drift_solver::measure(&ed.doc, c).unwrap();
    assert!((m - 3600.0).abs() < 1e-6, "holds: {m}");
    assert!(
        ed.doc
            .walls()
            .filter(|(w, _)| *w != a)
            .flat_map(|(w, _)| ed.wall_curves(w))
            .all(|c| mid(&ed, c).y > 3600.0),
        "the other wall moved"
    );
    // Two jambs of one door are its width: the dimension drives it (#777).
    let j = jambs(&ed);
    assert_eq!(j.len(), 2);
    let base = DimensionTool::pair(&ed, Target::Entity(j[0]), Target::Entity(j[1])).unwrap();
    let c = DimensionTool::dimension(&ed, base, v(2000.0, -200.0)).unwrap();
    let id = ed.add_dimension(c, None).expect("added");
    assert!(!ed.doc.is_driven(id), "{:?}", ed.out.info);
    let o = ed.doc.openings().next().unwrap().0;
    ed.set_dimension_text(id, "1 m").expect("typed");
    assert_eq!(ed.doc.opening(o).unwrap().width, 1000.0);
}

#[test]
fn a_wall_drawn_from_a_face_corner_does_not_take_it() {
    let mut ed = editor();
    ed.prefs.auto_relations = false;
    let first = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let corner = made_point(&ed, v(4000.0, 50.0));
    let at = ed.doc.point(corner).unwrap();
    let mut tool = ToolKind::Wall.create();
    click_with(
        &mut ed,
        tool.as_mut(),
        snapped(at, SnapKind::Endpoint, corner),
    );
    click_with(&mut ed, tool.as_mut(), Pointer::new(v(4000.0, 3000.0), TOL));
    tool.handle(Input::Finish, &mut ed);
    let centre: Vec<EntityId> = ed
        .doc
        .walls()
        .flat_map(|(w, _)| ed.wall_curves(w))
        .flat_map(|c| ed.doc.get(c).unwrap().kind.points().collect::<Vec<_>>())
        .collect();
    assert!(!centre.is_empty());
    for p in &centre {
        assert!(!ed.is_made(*p), "a centreline point, not a made one");
    }
    // Joined at the corner as walls join (an L), not on the face's point.
    assert!(ed.doc.wall(first).is_some());
    let near_end = centre
        .iter()
        .any(|p| ed.doc.point(*p).unwrap().distance(v(4000.0, 0.0)) < 1e-6);
    assert!(near_end, "the walls meet on the centreline");
}

/// The lines nothing makes that end (either way round) on `p`.
fn own_lines_at(ed: &Editor, p: EntityId) -> usize {
    own_lines(ed)
        .into_iter()
        .filter(|l| {
            let (a, b) = line_ends(ed, *l);
            a == p || b == p
        })
        .count()
}

#[test]
fn strokes_snapped_to_one_face_corner_meet_in_one_point() {
    let (mut ed, _) = l_wall_with_door();
    let corner = made_point(&ed, v(0.0, 50.0));
    let at = ed.doc.point(corner).unwrap();
    let on_corner = || snapped(at, SnapKind::Endpoint, corner);
    // Round and back to the corner: the outline closes on the point it started from.
    let mut tool = LineTool::default();
    click_with(&mut ed, &mut tool, on_corner());
    click_with(&mut ed, &mut tool, Pointer::new(v(-1000.0, 50.0), TOL));
    click_with(&mut ed, &mut tool, Pointer::new(v(-1000.0, 1000.0), TOL));
    click_with(&mut ed, &mut tool, on_corner());
    tool.handle(Input::Finish, &mut ed);
    let lines = own_lines(&ed);
    assert_eq!(lines.len(), 3);
    let (start, _) = line_ends(&ed, lines[0]);
    assert!(!ed.is_made(start));
    assert_eq!(own_lines_at(&ed, start), 2, "the loop closed on its start");
    // Another stroke from the corner starts from that point too.
    let mut tool = LineTool::default();
    click_with(&mut ed, &mut tool, on_corner());
    click_with(&mut ed, &mut tool, Pointer::new(v(-500.0, -1000.0), TOL));
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(own_lines_at(&ed, start), 3, "joined at the corner");
    // A point dropped there joins it as well.
    ed.doc.begin();
    let lone = ed.doc.add_point(v(-3000.0, -3000.0));
    ed.commit("Point");
    let mut sel = SelectTool::default();
    let m = Modifiers::default();
    ed.selection.clear();
    sel.handle(
        Input::DragStart(Pointer::new(v(-3000.0, -3000.0), TOL), m),
        &mut ed,
    );
    sel.handle(Input::Drag(on_corner()), &mut ed);
    sel.handle(Input::DragEnd(on_corner(), m), &mut ed);
    assert!(!ed.doc.contains(lone), "merged into the corner's point");
    assert!(ed.doc.contains(start) && ed.doc.contains(corner));
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| c.entities().any(|e| e == corner)),
        "nothing holds the made corner"
    );
    assert_all_hold(&ed);
}

#[test]
fn a_face_corner_on_another_layer_joins_the_point_already_there() {
    let mut ed = editor();
    let own = ed.doc.current_layer();
    let mut tool = LineTool::default();
    click_with(&mut ed, &mut tool, Pointer::new(v(4000.0, 1000.0), TOL));
    click_with(&mut ed, &mut tool, Pointer::new(v(4000.0, 50.0), TOL));
    tool.handle(Input::Finish, &mut ed);
    let (_, p) = line_ends(&ed, own_lines(&ed)[0]);
    let walls = ed.add_layer("Walls");
    ed.set_current_layer(walls);
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    ed.set_current_layer(own);
    let corner = made_point(&ed, v(4000.0, 50.0));
    assert!(ed.doc.point(corner).unwrap().distance(v(4000.0, 50.0)) < 1e-9);
    let mut tool = LineTool::default();
    click_with(
        &mut ed,
        &mut tool,
        snapped(v(4000.0, 50.0), SnapKind::Endpoint, corner),
    );
    click_with(&mut ed, &mut tool, Pointer::new(v(5000.0, 50.0), TOL));
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(
        own_lines_at(&ed, p),
        2,
        "the new line starts from the point there"
    );
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| c.entities().any(|e| e == corner)),
        "nothing holds the made corner"
    );
}

#[test]
fn arcs_through_or_tangent_to_a_wall_relate_to_nothing_it_makes() {
    let (mut ed, _) = l_wall_with_door();
    let arcs = |ed: &Editor| {
        ed.doc
            .iter()
            .filter(|(_, e)| matches!(e.kind, EntityKind::Arc { .. }))
            .count()
    };
    let before = arcs(&ed);
    let corner = made_point(&ed, v(0.0, 50.0));
    let at = ed.doc.point(corner).unwrap();
    // A 3-point arc through the corner: not held on it.
    let mut tool = ThreePointArcTool::default();
    click_with(&mut ed, &mut tool, Pointer::new(v(-1000.0, 1050.0), TOL));
    click_with(&mut ed, &mut tool, Pointer::new(v(1000.0, 1050.0), TOL));
    click_with(&mut ed, &mut tool, snapped(at, SnapKind::Endpoint, corner));
    assert_eq!(arcs(&ed), before + 1, "an arc");
    assert!(
        !ed.doc
            .constraints()
            .any(|(_, c)| c.entities().any(|e| e == corner)),
        "nothing holds the made corner"
    );
    // A tangent arc leaving the corner along a face: no Tangent the face can't hold.
    let mut tool = TangentArcTool::default();
    click_with(&mut ed, &mut tool, snapped(at, SnapKind::Endpoint, corner));
    assert!(tool.is_busy(), "started on the corner");
    click_with(&mut ed, &mut tool, Pointer::new(v(-1000.0, -950.0), TOL));
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(arcs(&ed), before + 2, "a tangent arc");
    assert_all_hold(&ed);
}

#[test]
fn an_offsets_midpoint_is_picked_where_there_are_no_walls() {
    let mut ed = editor();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(1000.0, 0.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let x = ed.offset(line, 100.0, v(500.0, 100.0)).expect("an offset");
    let piece = ed.offset_curves(x)[0];
    assert!(ed.is_made(piece) && !ed.doc.has_walls());
    let at = mid(&ed, piece);
    let hit = super::picking::pick_target_with(
        &ed,
        &Pointer::new(at, TOL),
        crate::editor::PickFilter::ALL,
    );
    assert_eq!(hit, Some(Target::Midpoint(piece)));
}
