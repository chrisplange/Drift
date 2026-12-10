//! The Opening tool and openings in the editor: placing, the swing, typed offset and
//! width, sliding along the wall, flipping, and what happens to openings when their wall
//! moves, splits, explodes or goes (docs/walls-design.md §6, §9.3).

use drift_core::{
    Constraint, Hand, OpeningAt, OpeningId, Owner, Part, SegEnd, Station, Symbol, WallFace, WallId,
};
use drift_geom::SnapOptions;

use super::*;

const TOL: f64 = 5.0;
const T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn ptr(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.snap = ed.index.snap(
        at,
        SnapOptions {
            tolerance: TOL,
            grid: None,
            from: None,
        },
        |_| false,
    );
    p
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

/// A metric drawing (the generic metric sizes), walls 100 mm thick.
fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed
}

fn run(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        click(ed, tool.as_mut(), *at);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

/// A door placed by the tool with the pointer at `at`.
fn place(ed: &mut Editor, at: DVec2) -> Option<OpeningId> {
    let before: Vec<OpeningId> = ed.doc.openings().map(|(id, _)| id).collect();
    let mut tool = ToolKind::Opening.create();
    click(ed, tool.as_mut(), at);
    ed.doc
        .openings()
        .map(|(id, _)| id)
        .find(|id| !before.contains(id))
}

fn poche_area(ed: &mut Editor) -> f64 {
    ed.fill_shapes().values().map(|s| s.region.area).sum()
}

fn symbol(ed: &Editor, o: OpeningId) -> Vec<EntityId> {
    ed.doc.opening(o).unwrap().made.entities().collect()
}

fn jambs(ed: &Editor, w: WallId) -> usize {
    ed.doc
        .wall(w)
        .unwrap()
        .made
        .curves
        .keys()
        .filter(|k| k.part == Part::Jamb)
        .count()
}

/// The span of an opening along its segment.
fn span(ed: &Editor, o: OpeningId) -> (f64, f64) {
    ed.opening_span(o).unwrap()
}

#[test]
fn a_door_cuts_its_wall_and_draws_its_symbol() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let whole = poche_area(&mut ed);
    let o = place(&mut ed, v(2000.0, 10.0)).expect("a door");
    let op = ed.doc.opening(o).unwrap().clone();
    // The generic metric set's usual door: a 900 leaf in a 970 opening, centred on the
    // pointer.
    assert_eq!((op.width, op.leaf), (970.0, 900.0));
    assert!(matches!(&op.symbol, Symbol::Library { family, .. } if family == "door.single"));
    let (u0, u1) = span(&ed, o);
    assert!((u0 - (2000.0 - 485.0)).abs() < 1e-6 && (u1 - (2000.0 + 485.0)).abs() < 1e-6);
    // Two jambs, a leaf and its swing, all the opening's (never solver unknowns).
    assert_eq!(jambs(&ed, w), 2);
    let made = symbol(&ed, o);
    assert!(!made.is_empty());
    let owners = ed.wall_owners();
    for e in &made {
        assert_eq!(owners.get(*e), Some(Owner::Opening(o, w)));
        assert!(owners.generated(*e));
    }
    assert!(
        made.iter()
            .any(|e| matches!(ed.doc.get(*e).unwrap().kind, EntityKind::Arc { .. })),
        "a swing"
    );
    // The poché opens.
    assert!((whole - poche_area(&mut ed) - 970.0 * T).abs() < 1e-6);
    // One undo takes it all back.
    ed.undo();
    assert_eq!(ed.doc.openings().count(), 0);
    assert_eq!(jambs(&ed, w), 0);
    assert!(made.iter().all(|e| !ed.doc.contains(*e)));
    assert!((poche_area(&mut ed) - whole).abs() < 1e-6);
    ed.redo();
    assert_eq!(symbol(&ed, o), made, "redo restores the same ids");
}

#[test]
fn space_steps_the_swing_and_typing_sets_offset_then_width() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let mut tool = ToolKind::Opening.create();
    let start = (ed.prefs.opening.hand, ed.prefs.opening.facing);
    let p = ptr(&ed, v(1000.0, 0.0));
    tool.handle(Input::Hover(p), &mut ed);
    for _ in 0..4 {
        assert!(tool.key(ToolKey::Space, Some(&p), &mut ed));
    }
    assert_eq!(
        (ed.prefs.opening.hand, ed.prefs.opening.facing),
        start,
        "four ways round"
    );
    tool.key(ToolKey::Space, Some(&p), &mut ed);
    assert_ne!((ed.prefs.opening.hand, ed.prefs.opening.facing), start);
    // Offset 300 from the nearer corner (the free end's cap at 0), width 800.
    assert_eq!(tool.fields(), &["Offset", "Width"]);
    tool.set_typed([Some(300.0), Some(800.0)]);
    tool.commit_typed(&p, &mut ed);
    let (o, op) = ed
        .doc
        .openings()
        .next()
        .map(|(id, o)| (id, o.clone()))
        .unwrap();
    assert_eq!(op.width, 800.0);
    assert_eq!(op.leaf, 730.0, "the leaf keeps its frame allowance");
    let (u0, _) = span(&ed, o);
    assert!(
        (u0 - (300.0 + crate::openings::CLEARANCE)).abs() < 1e-6,
        "{u0}"
    );
    assert_eq!(
        (op.hand, op.facing),
        (ed.prefs.opening.hand, ed.prefs.opening.facing)
    );
}

#[test]
fn an_opening_keeps_clear_of_corners_and_refuses_no_room() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(3000.0, 0.0), v(3000.0, 2000.0)]);
    // Hovered right at the corner: it slides back clear of the inside corner (at 2950).
    let o = place(&mut ed, v(2990.0, 0.0)).expect("placed");
    let (_, u1) = span(&ed, o);
    assert!(u1 <= 2950.0 - crate::openings::CLEARANCE + 1e-6, "{u1}");
    assert!(ed.doc.opening(o).is_some());
    assert_eq!(jambs(&ed, w), 2);
    // A wall too short for it: refused, with a notice.
    let short = run(&mut ed, &[v(0.0, 3000.0), v(500.0, 3000.0)]);
    ed.out.notice = None;
    assert!(place(&mut ed, v(250.0, 3000.0)).is_none());
    assert!(ed.out.notice.as_deref().unwrap_or("").contains("No room"));
    assert_eq!(jambs(&ed, short), 0);
}

#[test]
fn an_opening_follows_its_wall_keeping_its_ids() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let o = place(&mut ed, v(1500.0, 0.0)).unwrap();
    let made = ed.doc.opening(o).unwrap().made.clone();
    let faces = ed.doc.wall(w).unwrap().made.curves.clone();
    // Move the whole wall: everything rides along, no id changes.
    let curves = ed.wall_curves(w);
    ed.doc.begin();
    assert!(ed.drag(&curves, v(250.0, 400.0), &[]));
    ed.commit("Move");
    assert_eq!(ed.doc.opening(o).unwrap().made, made);
    assert_eq!(ed.doc.wall(w).unwrap().made.curves, faces);
    let jamb = faces
        .iter()
        .find(|(k, _)| k.part == Part::Jamb && k.from == Station::Jamb(o, 0))
        .map(|(_, id)| *id)
        .unwrap();
    let Some(Shape::Line { a, .. }) = ed.doc.shape(jamb) else {
        panic!("a jamb line");
    };
    assert!((a.y - (400.0 + T / 2.0)).abs() < 1e-6 || (a.y - (400.0 - T / 2.0)).abs() < 1e-6);
    // Lengthen the first segment from its start: the opening stays where it is on the
    // page, measured from the end that didn't move.
    let (u0, _) = span(&ed, o);
    let start = ed.doc.path(ed.doc.wall(w).unwrap().centre).unwrap().curves[0];
    let EntityKind::Line { a: p0, .. } = ed.doc.get(start).unwrap().kind else {
        panic!("a line");
    };
    ed.doc.begin();
    assert!(ed.drag(&[p0], v(-500.0, 0.0), &[]));
    ed.commit("Drag");
    assert!(
        matches!(
            ed.doc.opening(o).unwrap().at,
            OpeningAt::From {
                end: SegEnd::End,
                ..
            }
        ),
        "measured from the end that stayed"
    );
    let (u0b, _) = span(&ed, o);
    assert!((u0b - (u0 + 500.0)).abs() < 1e-6, "{u0} -> {u0b}");
    assert_eq!(ed.doc.opening(o).unwrap().made, made);
}

/// An opening a dimension measures keeps its measure from the end it is measured from when
/// that end moves; one with none stays put.
#[test]
fn a_dimensioned_opening_follows_its_end_and_others_stay_put() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    // Both nearer the wall's end, so both are measured from it.
    let near = place(&mut ed, v(2300.0, 0.0)).unwrap();
    let far = place(&mut ed, v(3300.0, 0.0)).unwrap();
    // A reference dimension from the far door's jamb corner to the wall's end.
    let line = ed.doc.path(ed.doc.wall(w).unwrap().centre).unwrap().curves[0];
    let EntityKind::Line { b: p1, .. } = ed.doc.get(line).unwrap().kind else {
        panic!("a line");
    };
    let jamb = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .points
        .iter()
        .find(
            |(k, _)| matches!(k, drift_core::CornerKey::Own(e, _) if e.at == Station::Jamb(far, 1)),
        )
        .map(|(_, id)| *id)
        .unwrap();
    let value = ed
        .doc
        .point(jamb)
        .unwrap()
        .distance(ed.doc.point(p1).unwrap());
    let c = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: jamb,
            b: p1,
            value,
        })
        .unwrap();
    ed.doc.set_driven(c, true).unwrap();
    let (near0, _) = span(&ed, near);
    let (far0, _) = span(&ed, far);
    // Shorten the wall from its end by 300.
    ed.doc.begin();
    assert!(ed.drag(&[p1], v(-300.0, 0.0), &[]));
    ed.commit("Drag");
    let (near1, _) = span(&ed, near);
    let (far1, _) = span(&ed, far);
    assert!((near1 - near0).abs() < 1e-6, "near {near0} -> {near1}");
    assert!((far1 - (far0 - 300.0)).abs() < 1e-6, "far {far0} -> {far1}");
}

#[test]
fn dragging_a_picked_opening_slides_it_along_its_wall() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let o = place(&mut ed, v(1500.0, 0.0)).unwrap();
    let made = ed.doc.opening(o).unwrap().made.clone();
    let face_ids: Vec<EntityId> = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .curves
        .values()
        .copied()
        .collect();
    // Pick it by its leaf, then drag it 1 m along (and a little off: it stays on the wall).
    let leaf = made.curves.values().copied().next().unwrap();
    ed.selection = ed.pick_set(leaf);
    assert_eq!(
        ed.selected_openings().into_iter().collect::<Vec<_>>(),
        vec![o]
    );
    assert!(ed.transform_box().is_none(), "no scale box on an opening");
    let at = ed.doc.shape(leaf).unwrap().bounds().center();
    let mut tool = ToolKind::Select.create();
    let press = Pointer::new(at, TOL);
    tool.handle(Input::DragStart(press, Modifiers::default()), &mut ed);
    let (u0, _) = span(&ed, o);
    for k in 1..=4 {
        let p = Pointer::new(at + v(250.0 * f64::from(k), 30.0), TOL);
        tool.handle(Input::Drag(p), &mut ed);
    }
    tool.handle(
        Input::DragEnd(
            Pointer::new(at + v(1000.0, 30.0), TOL),
            Modifiers::default(),
        ),
        &mut ed,
    );
    let (u0b, _) = span(&ed, o);
    assert!((u0b - u0 - 1000.0).abs() < 1e-6, "{u0} -> {u0b}");
    // Its symbol and the wall's pieces kept their ids; one undo step.
    assert_eq!(ed.doc.opening(o).unwrap().made, made);
    let now: Vec<EntityId> = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .curves
        .values()
        .copied()
        .collect();
    assert_eq!(now, face_ids);
    ed.undo();
    assert!((span(&ed, o).0 - u0).abs() < 1e-6);
}

#[test]
fn flipping_and_resizing_an_opening() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let o = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let before = ed.doc.opening(o).unwrap().clone();
    // The flip arrows of a picked opening.
    ed.selection = ed.opening_pick_set(o);
    let arrows = ed.opening_flip_arrows(o);
    assert_eq!(arrows.len(), 2);
    let (at, _, flip) = arrows[0];
    assert_eq!(ed.opening_arrow_at(at, TOL), Some((o, flip)));
    let mut tool = ToolKind::Select.create();
    tool.handle(
        Input::Click(Pointer::new(at, TOL), Modifiers::default()),
        &mut ed,
    );
    let flipped = ed.doc.opening(o).unwrap().clone();
    assert_eq!(flipped.facing, before.facing.flipped());
    assert_eq!(flipped.made.curves.len(), before.made.curves.len());
    assert!(ed.flip_openings(&[o], crate::openings::Flip::Hand));
    assert_eq!(ed.doc.opening(o).unwrap().hand, before.hand.flipped());
    // Typed into: the width grows about its middle (the leaf with it), the offset is from
    // the nearer corner.
    let mid = |ed: &Editor| {
        let (a, b) = span(ed, o);
        (a + b) / 2.0
    };
    let m = mid(&ed);
    ed.set_opening_width(o, "1200").unwrap();
    let op = ed.doc.opening(o).unwrap();
    assert_eq!((op.width, op.leaf), (1200.0, 1130.0));
    assert!((mid(&ed) - m).abs() < 1e-6);
    ed.set_opening_offset(o, "250").unwrap();
    let (u0, _) = span(&ed, o);
    assert!((u0 - 250.0).abs() < 1e-6, "{u0}");
    // An expression: kept and re-evaluated.
    let var = ed
        .add_variable("dw", "1000", drift_core::Kind::Length)
        .unwrap();
    ed.set_opening_width(o, "dw").unwrap();
    assert_eq!(ed.doc.opening(o).unwrap().width, 1000.0);
    assert!(ed.set_variable(var, "1100").is_ok());
    assert_eq!(ed.doc.opening(o).unwrap().width, 1100.0);
}

#[test]
fn deleting_a_picked_opening_closes_the_wall() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let whole = poche_area(&mut ed);
    let o = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let made = symbol(&ed, o);
    ed.selection = ed.opening_pick_set(o);
    ed.delete_selection();
    assert!(ed.doc.opening(o).is_none());
    assert!(ed.doc.wall(w).is_some(), "the wall stays");
    assert_eq!(jambs(&ed, w), 0);
    assert!(made.iter().all(|e| !ed.doc.contains(*e)));
    assert!((poche_area(&mut ed) - whole).abs() < 1e-6);
}

#[test]
fn an_opening_goes_with_its_wall_and_stays_when_exploded() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let o = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let made = symbol(&ed, o);
    // Deleting the wall (by its centreline) deletes the opening, and says so.
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.out.notice = None;
    ed.out.info = None;
    ed.delete_selection();
    assert_eq!(ed.doc.openings().count(), 0);
    assert!(made.iter().all(|e| !ed.doc.contains(*e)));
    // (#312: it says what was done, not an error.)
    assert!(ed.out.notice.is_none());
    assert!(
        ed.out
            .info
            .as_deref()
            .unwrap_or("")
            .contains("went with its wall")
    );
    ed.undo();
    assert_eq!(symbol(&ed, o), made);
    // Exploding it leaves the symbol as plain lines and arcs.
    assert!(ed.explode_walls(&[w]));
    assert_eq!(ed.doc.openings().count(), 0);
    assert!(made.iter().all(|e| ed.doc.contains(*e)));
    let owners = ed.wall_owners();
    assert!(made.iter().all(|e| owners.get(*e).is_none()));
}

#[test]
fn splitting_a_wall_takes_its_openings_along() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let a = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let b = place(&mut ed, v(4000.0, 1500.0)).unwrap();
    assert_eq!(ed.doc.opening(b).unwrap().seg, 1);
    let at_b = span(&ed, b);
    assert!(ed.split_wall(w, 0));
    let second = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|id| *id != w)
        .unwrap();
    assert_eq!(ed.doc.opening(a).unwrap().wall, w);
    let ob = ed.doc.opening(b).unwrap();
    assert_eq!((ob.wall, ob.seg), (second, 0), "re-seated on the new wall");
    assert!((span(&ed, b).0 - at_b.0).abs() < 1e-6);
    assert_eq!(jambs(&ed, w), 2);
    assert_eq!(jambs(&ed, second), 2);
}

/// #338 review: a run cut in two by a deleted middle segment (a trim with nothing across
/// it) takes the openings on its far piece to that piece's wall, where they were.
#[test]
fn a_run_cut_in_two_by_a_delete_takes_its_openings_along() {
    let mut ed = editor();
    let w = run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
        ],
    );
    let a = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let b = place(&mut ed, v(2000.0, 3000.0)).unwrap();
    assert_eq!(ed.doc.opening(b).unwrap().seg, 2);
    let (at_a, at_b) = (span(&ed, a), span(&ed, b));
    let middle = ed.wall_curves(w)[1];
    ed.doc.begin();
    ed.doc.delete([middle]);
    ed.commit("Delete");
    assert_eq!(ed.doc.walls().count(), 2);
    let second = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|id| *id != w)
        .unwrap();
    let oa = ed.doc.opening(a).unwrap();
    assert_eq!((oa.wall, oa.seg), (w, 0));
    let ob = ed.doc.opening(b).unwrap();
    assert_eq!((ob.wall, ob.seg), (second, 0), "re-seated on the new wall");
    assert_eq!(span(&ed, a), at_a);
    assert!((span(&ed, b).0 - at_b.0).abs() < 1e-6);
    assert!((span(&ed, b).1 - at_b.1).abs() < 1e-6);
    assert_eq!(jambs(&ed, w), 2);
    assert_eq!(jambs(&ed, second), 2);
    assert!(!symbol(&ed, b).is_empty());
}

#[test]
fn copying_a_wall_copies_its_openings() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    place(&mut ed, v(2000.0, 0.0)).unwrap();
    ed.selection = ed.wall_curves(w).into_iter().collect();
    assert!(ed.duplicate_selection() > 0);
    assert_eq!(ed.doc.walls().count(), 2);
    assert_eq!(ed.doc.openings().count(), 2);
    let copy = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .find(|id| *id != w)
        .unwrap();
    assert_eq!(jambs(&ed, copy), 2);
    let o2 = ed.doc.openings().find(|(_, o)| o.wall == copy).unwrap().0;
    assert!(!symbol(&ed, o2).is_empty());
}

#[test]
fn a_window_in_an_arc_wall_and_a_size_set_by_units() {
    let mut ed = editor();
    ed.prefs.wall_arc = true;
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    click(&mut ed, tool.as_mut(), v(4000.0, 0.0));
    click(&mut ed, tool.as_mut(), v(2000.0, 1000.0));
    tool.handle(Input::Finish, &mut ed);
    ed.prefs.wall_arc = false;
    let w = ed.doc.walls().next().unwrap().0;
    ed.set_opening_family("window.casement");
    assert_eq!(ed.size_set().id, "metric");
    let o = place(&mut ed, v(2000.0, 1000.0)).expect("a window");
    assert_eq!(jambs(&ed, w), 2);
    let op = ed.doc.opening(o).unwrap();
    assert!(matches!(&op.symbol, Symbol::Library { family, .. } if family == "window.casement"));
    // An imperial drawing gets US sizes.
    let mut us = editor();
    us.doc.set_units(drift_core::Units::architectural());
    assert_eq!(us.size_set().id, "us");
    let row = us.opening_type_now();
    assert_eq!(row.name, "3′0″ × 6′8″");
    assert_eq!(row.opening.0, 38.0 * 25.4);
}

#[test]
fn a_door_near_a_tee_and_one_through_it_is_not_cut() {
    let mut ed = editor();
    let host = run(&mut ed, &[v(0.0, 0.0), v(6000.0, 0.0)]);
    run(&mut ed, &[v(3000.0, 40.0), v(3000.0, 2000.0)]);
    // Beside the T: clamped clear of its corner.
    let o = place(&mut ed, v(2800.0, 0.0)).unwrap();
    let (_, u1) = span(&ed, o);
    assert!(
        u1 <= 3000.0 - T / 2.0 - crate::openings::CLEARANCE + 1e-6,
        "{u1}"
    );
    assert_eq!(jambs(&ed, host), 2);
    // Opposite hand and face, by the record: still cut.
    assert!(ed.edit_openings(&[o], "Swing", |x| {
        x.hand = Hand::Right;
        x.facing = WallFace::Left;
    }));
    assert_eq!(jambs(&ed, host), 2);
}

#[test]
fn a_drag_that_changes_a_join_keeps_the_openings_where_they_are() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    run(&mut ed, &[v(5000.0, -1500.0), v(5000.0, 1500.0)]);
    let o = place(&mut ed, v(1500.0, 0.0)).unwrap();
    let at = span(&ed, o);
    // Its free end dragged into the other wall: a T now (every wall is made again).
    let line = ed.wall_curves(w)[0];
    let EntityKind::Line { b: end, .. } = ed.doc.get(line).unwrap().kind else {
        panic!("a line");
    };
    ed.doc.begin();
    assert!(ed.drag(&[end], v(1000.0, 0.0), &[]));
    ed.commit("Drag");
    assert!(ed.doc.wall(w).unwrap().ends[1].tee.is_some(), "a T");
    let op = ed.doc.opening(o).expect("the door stays");
    assert_eq!((op.wall, op.seg), (w, 0));
    assert!((span(&ed, o).0 - at.0).abs() < 1e-6);
    assert_eq!(jambs(&ed, w), 2);
}

#[test]
fn resizing_an_opening_moves_no_other() {
    for auto in [false, true] {
        resizing_moves_no_other(auto);
    }
}

fn resizing_moves_no_other(auto: bool) {
    let mut ed = editor();
    ed.prefs.auto_relations = auto;
    run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(8000.0, 0.0),
            v(8000.0, 5000.0),
            v(0.0, 5000.0),
        ],
    );
    let a = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let b = place(&mut ed, v(5500.0, 0.0)).unwrap();
    let c = place(&mut ed, v(8000.0, 2500.0)).unwrap();
    let d = place(&mut ed, v(4000.0, 5000.0)).unwrap();
    let where_ = |ed: &Editor, o: OpeningId| {
        let mut pts: Vec<(EntityId, DVec2)> = ed
            .doc
            .opening(o)
            .unwrap()
            .made
            .points
            .values()
            .map(|id| (*id, ed.doc.point(*id).unwrap()))
            .collect();
        pts.sort_by_key(|(id, _)| *id);
        (ed.doc.opening(o).unwrap().at.clone(), span(ed, o), pts)
    };
    for edited in [a, b, c, d] {
        for text in ["1500", "600", "1200"] {
            let others: Vec<_> = [a, b, c, d]
                .into_iter()
                .filter(|o| *o != edited)
                .map(|o| (o, where_(&ed, o)))
                .collect();
            ed.set_opening_width(edited, text).unwrap();
            for (o, before) in others {
                let after = where_(&ed, o);
                assert_eq!(before.0, after.0, "{o} placement after {edited} -> {text}");
                assert!(
                    (before.1.0 - after.1.0).abs() < 1e-6 && (before.1.1 - after.1.1).abs() < 1e-6,
                    "{o} span {:?} -> {:?} after {edited} -> {text}",
                    before.1,
                    after.1
                );
                for ((_, p), (_, q)) in before.2.iter().zip(&after.2) {
                    assert!(
                        p.distance(*q) < 1e-6,
                        "{o} symbol moved after {edited} -> {text}"
                    );
                }
            }
        }
    }
}

/// Every opening but `edited`: where it is set, its span, and its symbol's points; and every
/// wall's centreline points.
fn placed_but(ed: &Editor, edited: OpeningId) -> Vec<String> {
    let mut out = Vec::new();
    for (o, op) in ed.doc.openings() {
        if o == edited {
            continue;
        }
        let (a, b) = span(ed, o);
        out.push(format!(
            "{o} {:?} w{} seg{} {a:.6}..{b:.6}",
            op.at, op.wall.0, op.seg
        ));
        for (k, p) in &op.made.points {
            let q = ed.doc.point(*p).unwrap();
            out.push(format!("{o} pt{k} {:.6},{:.6}", q.x, q.y));
        }
    }
    for (w, wall) in ed.doc.walls() {
        for c in &ed.doc.path(wall.centre).unwrap().curves {
            for p in ed.doc.get(*c).unwrap().kind.points() {
                let q = ed.doc.point(p).unwrap();
                out.push(format!("{w:?} centre {p:?} {:.6},{:.6}", q.x, q.y));
            }
        }
    }
    out
}

fn assert_resizes_move_no_other(ed: &mut Editor, what: &str) {
    let ids: Vec<OpeningId> = ed.doc.openings().map(|(id, _)| id).collect();
    assert!(ids.len() >= 2, "{what}: {} openings", ids.len());
    for &edited in &ids {
        for text in ["1500", "600", "1250", "900"] {
            let before = placed_but(ed, edited);
            let r = ed.set_opening_width(edited, text);
            let after = placed_but(ed, edited);
            let moved: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).collect();
            assert!(
                moved.is_empty() && before.len() == after.len(),
                "{what}: {edited} = {text} ({r:?}) moved others: {moved:#?}"
            );
        }
    }
}

#[test]
fn resizing_an_opening_in_a_closed_room_moves_no_other() {
    for auto in [false, true] {
        let mut ed = editor();
        ed.prefs.auto_relations = auto;
        let mut tool = ToolKind::Wall.create();
        for at in [
            v(0.0, 0.0),
            v(8000.0, 0.0),
            v(8000.0, 5000.0),
            v(0.0, 5000.0),
            v(0.0, 0.0),
        ] {
            click(&mut ed, tool.as_mut(), at);
        }
        // Two close together on the south, one each on the other sides (the west is the
        // closing segment).
        let s1 = place(&mut ed, v(1500.0, 0.0)).unwrap();
        let s2 = place(&mut ed, v(3000.0, 0.0)).unwrap();
        let e = place(&mut ed, v(8000.0, 2500.0)).unwrap();
        let n = place(&mut ed, v(6500.0, 5000.0)).unwrap();
        let w = place(&mut ed, v(0.0, 3500.0)).unwrap();
        // Some measured from their segment's far end, one centred.
        ed.set_opening_offset(n, "400").unwrap();
        ed.set_opening_offset(w, "700").unwrap();
        ed.centre_openings(&[e]);
        let _ = (s1, s2);
        assert_resizes_move_no_other(&mut ed, &format!("closed room, auto {auto}"));
    }
}

fn frame_at(ed: &Editor, o: OpeningId) -> (DVec2, f64) {
    let f = ed.opening_frame(o).unwrap();
    (f.point(DVec2::ZERO), f.width)
}

/// A wall teed into another by where its end is (on the host's face, not its centreline,
/// as a typed length or a paste leaves it): resizing an opening snaps no end, so neither
/// wall's openings move.
#[test]
fn resizing_an_opening_snaps_no_tee_end() {
    let mut ed = editor();
    let _host = run(&mut ed, &[v(0.0, 0.0), v(6000.0, 0.0)]);
    let w2 = run(&mut ed, &[v(3000.0, 4000.0), v(3000.0, 1000.0)]);
    let far = place(&mut ed, v(3000.0, 3300.0)).unwrap();
    let near = place(&mut ed, v(3000.0, 1700.0)).unwrap();
    let h = place(&mut ed, v(1500.0, 0.0)).unwrap();
    ed.centre_openings(&[near]);
    let wall = ed.doc.wall(w2).unwrap().clone();
    let (_, pts, _) = drift_geom::walls::regen::centreline(&ed.doc, &wall).unwrap();
    let end = *pts.last().unwrap();
    ed.doc.begin();
    ed.doc.set_point(end, v(3000.0, T / 2.0)).unwrap();
    assert!(ed.commit("Move end"));
    assert!(
        ed.doc.wall(w2).unwrap().ends[1].tee.is_some(),
        "teed by where it is"
    );
    let (f0, n0) = (frame_at(&ed, far), frame_at(&ed, near));
    ed.set_opening_width(h, "1200").unwrap();
    assert_eq!(
        ed.doc.point(end).unwrap(),
        v(3000.0, T / 2.0),
        "end snapped"
    );
    assert_eq!(frame_at(&ed, near), n0);
    assert_eq!(frame_at(&ed, far), f0);
    // A window on the teed wall itself: its neighbour on that wall stays put.
    ed.set_opening_width(far, "1200").unwrap();
    assert_eq!(
        ed.doc.point(end).unwrap(),
        v(3000.0, T / 2.0),
        "end snapped"
    );
    assert_eq!(frame_at(&ed, near), n0);
}

/// A wall with two doors whose length dimension an earlier edit left unmet: its end moved
/// after that edit's solve (as a join's shared corner once did, or a file saved so): the
/// doors, the one by that end first.
fn wall_left_unmet() -> (Editor, OpeningId, OpeningId) {
    let mut ed = editor();
    let w1 = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let near_end = place(&mut ed, v(3200.0, 0.0)).unwrap();
    let edited = place(&mut ed, v(1000.0, 0.0)).unwrap();
    let c = ed.doc.wall(w1).unwrap().centre;
    let line = ed.doc.path(c).unwrap().curves[0];
    let EntityKind::Line { a, b } = ed.doc.get(line).unwrap().kind else {
        panic!()
    };
    ed.add_dimension(
        Constraint::Distance {
            a,
            b,
            value: 4000.0,
        },
        None,
    )
    .unwrap();
    // The end moved and the walls followed, with no solve.
    ed.doc.begin();
    ed.doc.set_point(b, v(3960.0, 0.0)).unwrap();
    ed.follow_walls();
    let tx = ed.doc.commit("Move end unsolved");
    ed.history.push(tx);
    ed.sync();
    let len = ed.doc.point(a).unwrap().distance(ed.doc.point(b).unwrap());
    assert!((len - 3960.0).abs() < 1e-6, "the dimension is unmet: {len}");
    (ed, near_end, edited)
}

/// A dimension an earlier edit left unmet is not solved by an edit of openings alone (a
/// width, an offset, a delete): that would move the wall and the openings in it.
#[test]
fn an_opening_edit_solves_nothing_left_unmet() {
    type Edit = fn(&mut Editor, OpeningId);
    let edits: [(&str, Edit); 4] = [
        ("width", |ed, o| ed.set_opening_width(o, "1200").unwrap()),
        ("offset", |ed, o| ed.set_opening_offset(o, "500").unwrap()),
        ("flip", |ed, o| {
            assert!(ed.flip_openings(&[o], crate::openings::Flip::Hand));
        }),
        ("delete", |ed, o| assert!(ed.delete_openings(&[o]))),
    ];
    for (what, edit) in edits {
        let (mut ed, near_end, edited) = wall_left_unmet();
        let before = frame_at(&ed, near_end);
        edit(&mut ed, edited);
        assert_eq!(
            frame_at(&ed, near_end),
            before,
            "{what} moved the other door"
        );
    }
}

/// An opening grown past the stretch it is in is refused, not moved past its neighbour.
#[test]
fn a_widened_opening_never_jumps_past_its_neighbour() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(6000.0, 0.0)]);
    let a = place(&mut ed, v(1200.0, 0.0)).unwrap();
    let b = place(&mut ed, v(2600.0, 0.0)).unwrap();
    let sb = span(&ed, b);
    let r = ed.set_opening_width(a, "2400");
    assert!(r.is_err(), "{:?}", span(&ed, a));
    assert_eq!(span(&ed, b), sb);
}

/// An opening's offset is from the corner, not a neighbour's jamb: resizing the neighbour
/// changes nothing it shows.
#[test]
fn an_offset_stays_when_a_neighbour_is_resized() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(8000.0, 0.0)]);
    let a = place(&mut ed, v(1500.0, 0.0)).unwrap();
    let b = place(&mut ed, v(3500.0, 0.0)).unwrap();
    let readout = |ed: &Editor| {
        let (lo, hi, start) = ed.opening_offsets(b).unwrap();
        let (u0, u1) = span(ed, b);
        if start { u0 - lo } else { hi - u1 }
    };
    let before = readout(&ed);
    ed.set_opening_width(a, "1500").unwrap();
    assert!(
        (readout(&ed) - before).abs() < 1e-6,
        "{before} -> {}",
        readout(&ed)
    );
}

/// A typed offset that would put an opening onto or past its neighbour is refused; one
/// within its stretch reads back as typed.
#[test]
fn a_typed_offset_never_passes_a_neighbour() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(8000.0, 0.0)]);
    let a = place(&mut ed, v(1500.0, 0.0)).unwrap();
    let b = place(&mut ed, v(3500.0, 0.0)).unwrap();
    let (sa, sb) = (span(&ed, a), span(&ed, b));
    for text in ["600", "1200"] {
        assert!(ed.set_opening_offset(b, text).is_err(), "{text}");
        assert_eq!((span(&ed, a), span(&ed, b)), (sa, sb), "{text}");
    }
    ed.set_opening_offset(b, "2600").unwrap();
    let (lo, _, start) = ed.opening_offsets(b).unwrap();
    assert!(start && (span(&ed, b).0 - lo - 2600.0).abs() < 1e-6);
    assert_eq!(span(&ed, a), sa);
    // Short of a corner it stops at the corner's clearance, as before.
    assert!(ed.set_opening_offset(a, "0").is_ok());
}

/// A centred opening widened past what its stretch leaves either side of the middle goes as
/// near the middle as its stretch lets it, never onto its neighbour.
#[test]
fn a_widened_centred_opening_stays_off_its_neighbour() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(8000.0, 0.0)]);
    let a = place(&mut ed, v(4000.0, 0.0)).unwrap();
    let b = place(&mut ed, v(5600.0, 0.0)).unwrap();
    ed.centre_openings(&[a]);
    let sb = span(&ed, b);
    ed.set_opening_width(a, "3000").unwrap();
    let (a0, a1) = span(&ed, a);
    assert!(a1 <= sb.0, "{:?} onto {sb:?}", (a0, a1));
    assert!((a1 - a0 - 3000.0).abs() < 1e-6);
    assert_eq!(span(&ed, b), sb);
    // Narrowed again so it fits about the middle: centred once more when typed so.
    ed.set_opening_width(a, "900").unwrap();
    assert_eq!(span(&ed, b), sb);
}

/// Placing or deleting an opening snaps no tee end left off its host's centreline either, so
/// no other opening moves (#553).
#[test]
fn placing_or_deleting_an_opening_snaps_no_tee_end() {
    for what in ["delete", "place"] {
        let mut ed = editor();
        let _host = run(&mut ed, &[v(0.0, 0.0), v(6000.0, 0.0)]);
        let w2 = run(&mut ed, &[v(3000.0, 4000.0), v(3000.0, 1000.0)]);
        let far = place(&mut ed, v(3000.0, 3300.0)).unwrap();
        let near = place(&mut ed, v(3000.0, 1700.0)).unwrap();
        let h = place(&mut ed, v(1500.0, 0.0)).unwrap();
        ed.centre_openings(&[near]);
        let wall = ed.doc.wall(w2).unwrap().clone();
        let (_, pts, _) = drift_geom::walls::regen::centreline(&ed.doc, &wall).unwrap();
        let end = *pts.last().unwrap();
        ed.doc.begin();
        ed.doc.set_point(end, v(3000.0, T / 2.0)).unwrap();
        assert!(ed.commit("Move end"));
        assert!(ed.doc.wall(w2).unwrap().ends[1].tee.is_some());
        let (f0, n0) = (frame_at(&ed, far), frame_at(&ed, near));
        match what {
            "place" => {
                place(&mut ed, v(4800.0, 0.0)).unwrap();
            }
            _ => assert!(ed.delete_openings(&[h])),
        }
        assert_eq!(
            ed.doc.point(end).unwrap(),
            v(3000.0, T / 2.0),
            "{what}: end snapped"
        );
        assert_eq!(frame_at(&ed, near), n0, "{what}: near moved");
        assert_eq!(frame_at(&ed, far), f0, "{what}: far moved");
    }
}

/// The opening's lines as (a, b), from its symbol.
fn symbol_lines(ed: &Editor, o: OpeningId) -> Vec<(DVec2, DVec2)> {
    ed.doc
        .opening(o)
        .unwrap()
        .made
        .curves
        .values()
        .filter_map(|c| match ed.doc.get(*c).unwrap().kind {
            EntityKind::Line { a, b } => Some((ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap())),
            _ => None,
        })
        .collect()
}

/// A door's jambs' inner sides: lines across the wall at `x`, as long as `depth`.
fn jamb_sides(ed: &Editor, o: OpeningId, x: f64, depth: f64) -> usize {
    symbol_lines(ed, o)
        .iter()
        .filter(|(a, b)| {
            (a.x - x).abs() < 1e-6
                && (b.x - x).abs() < 1e-6
                && ((a.y - b.y).abs() - depth).abs() < 1e-6
        })
        .count()
}

#[test]
fn a_door_draws_its_jambs_and_they_follow_the_wall() {
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let o = place(&mut ed, v(2000.0, 10.0)).expect("a door");
    // A 900 leaf in a 970 cut (1515 to 2485): a 35 frame each side, across the wall.
    assert_eq!(jamb_sides(&ed, o, 1550.0, T), 1);
    assert_eq!(jamb_sides(&ed, o, 2450.0, T), 1);
    assert_eq!(ed.opening_jamb(o), Some(((35.0, false), (T, false))));
    // The frames' faces: along the wall from the cut to the frame's inner side.
    let faces = symbol_lines(&ed, o)
        .iter()
        .filter(|(a, b)| (a.y - b.y).abs() < 1e-9 && ((a.x - b.x).abs() - 35.0).abs() < 1e-6)
        .count();
    assert_eq!(faces, 4);
    // They are the opening's: generated, never solver unknowns, picked with it.
    let generated = ed.doc.generated_entities();
    assert!(symbol(&ed, o).iter().all(|e| generated.contains(e)));
    let picked = ed.opening_pick_set(o);
    assert!(
        ed.doc
            .opening(o)
            .unwrap()
            .made
            .curves
            .values()
            .all(|c| picked.contains(c))
    );
    // No jambs (a width of 0): the solver counts the same unknowns.
    let dof = drift_solver::analyze(&ed.doc).dof;
    ed.set_opening_jamb(o, false, "0").unwrap();
    assert_eq!(jamb_sides(&ed, o, 1550.0, T), 0, "no jambs at 0");
    assert_eq!(drift_solver::analyze(&ed.doc).dof, dof);
    ed.set_opening_jamb(o, false, "").unwrap();
    assert_eq!(jamb_sides(&ed, o, 1550.0, T), 1);
    // A thicker wall: the jambs follow it.
    ed.set_wall_thickness(&[w], "150").unwrap();
    assert_eq!(jamb_sides(&ed, o, 1550.0, 150.0), 1);
    assert_eq!(jamb_sides(&ed, o, 2450.0, 150.0), 1);
    // Set in the Inspector: a deeper, narrower frame, centred on the wall. Clearing them
    // gives the defaults back.
    ed.set_opening_jamb(o, false, "20").unwrap();
    ed.set_opening_jamb(o, true, "190").unwrap();
    assert_eq!(jamb_sides(&ed, o, 1535.0, 190.0), 1);
    assert_eq!(jamb_sides(&ed, o, 2465.0, 190.0), 1);
    assert_eq!(ed.opening_jamb(o), Some(((20.0, true), (190.0, true))));
    assert!(ed.set_opening_jamb(o, true, "-5").is_err());
    ed.set_opening_jamb(o, false, "").unwrap();
    ed.set_opening_jamb(o, true, " ").unwrap();
    assert_eq!(ed.opening_jamb(o), Some(((35.0, false), (150.0, false))));
    assert_eq!(jamb_sides(&ed, o, 1550.0, 150.0), 1);
}

#[test]
fn a_door_in_an_arc_wall_has_frames_that_meet_its_cut() {
    let mut ed = editor();
    ed.prefs.wall_arc = true;
    let mut tool = ToolKind::Wall.create();
    click(&mut ed, tool.as_mut(), v(0.0, 0.0));
    click(&mut ed, tool.as_mut(), v(4000.0, 0.0));
    click(&mut ed, tool.as_mut(), v(2000.0, 1000.0));
    tool.handle(Input::Finish, &mut ed);
    ed.prefs.wall_arc = false;
    let w = ed.doc.walls().next().unwrap().0;
    let o = place(&mut ed, v(2000.0, 1000.0)).expect("a door");
    assert_eq!(jambs(&ed, w), 2);
    let op = ed.doc.opening(o).unwrap().clone();
    let host = ed.opening_host(op.wall, op.seg).unwrap();
    let (u0, u1) = op.span_on(host.seg.length());
    let lines = symbol_lines(&ed, o);
    let ends: Vec<DVec2> = lines.iter().flat_map(|(a, b)| [*a, *b]).collect();
    let ((jw, _), (jd, _)) = ed.opening_jamb(o).unwrap();
    assert!(jw > 1.0 && (jd - T).abs() < 1e-9);
    let (l, r) = host.offsets;
    for u in [u0, u1] {
        // The wall's cut here is radial: from one face's corner to the other's.
        let n = host.seg.tangent(u).perp();
        let (p, q) = (host.seg.at(u) + n * l, host.seg.at(u) + n * r);
        for c in [p, q] {
            assert!(
                ends.iter().any(|e| e.distance(c) < 1e-6),
                "no frame corner at the cut's corner {c:?}"
            );
        }
        // The frame's inner side: as deep as the wall, parallel to the cut.
        let d = (q - p).normalize();
        assert!(
            lines.iter().any(|(a, b)| {
                (a.distance(*b) - T).abs() < 1e-6
                    && d.perp_dot(*b - *a).abs() < 1e-6
                    && (d.perp_dot(*a - p).abs() - jw).abs() < 1e-6
            }),
            "no inner side parallel to the cut at {u}"
        );
    }
}

/// A click in a room wall's poché picks the wall, and the segment clicked shows its
/// temporary dimensions: its length, and the distance to the opposite wall's centreline
/// (not to its own faces).
#[test]
fn a_wall_clicked_shows_temporary_dimensions_for_its_segment() {
    let mut ed = editor();
    let w = run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
            v(0.0, 0.0),
        ],
    );
    let curves = ed.wall_curves(w);
    assert!(curves.len() >= 4, "{curves:?}");
    let mut select = ToolKind::Select.create();
    // In the right wall's poché, between its centreline and its outer face.
    click(&mut ed, select.as_mut(), v(4000.0 + T * 0.3, 1500.0));
    assert_eq!(ed.selection, ed.wall_pick_set(w), "the wall is picked");
    let right = curves
        .iter()
        .copied()
        .find(|c| {
            let Some(Shape::Line { a, b }) = ed.doc.shape(*c) else {
                return false;
            };
            (a.x - 4000.0).abs() < 1e-6 && (b.x - 4000.0).abs() < 1e-6
        })
        .unwrap();
    assert_eq!(ed.temp_dims_subject().map(|s| s.curve), Some(right));
    let values: Vec<f64> = ed
        .temp_dims()
        .iter()
        .filter_map(|t| t.measured(&ed))
        .filter_map(|c| c.value())
        .collect();
    assert!(
        values.iter().any(|v| (v - 3000.0).abs() < 1e-6),
        "{values:?}"
    );
    assert!(
        values.iter().any(|v| (v - 4000.0).abs() < 1e-6),
        "{values:?}"
    );
    assert!(
        values.iter().all(|v| (v - T / 2.0).abs() > 1e-6),
        "not to its own faces: {values:?}"
    );
}

/// Moving a picked door, however it was picked (a click, or a box that takes its points and
/// the wall's jamb corners too), never moves its wall's faces: a nudge, a drag or a G move
/// across the wall leaves the wall as it was, and a slide moves the door along it.
#[test]
fn moving_a_picked_door_never_breaks_its_wall() {
    for way in ["nudge", "drag", "grab", "slide"] {
        let mut ed = editor();
        let w = run(
            &mut ed,
            &[
                v(0.0, 0.0),
                v(4000.0, 0.0),
                v(4000.0, 3000.0),
                v(0.0, 3000.0),
                v(0.0, 0.0),
            ],
        );
        let o = place(&mut ed, v(2000.0, 0.0)).unwrap();
        let faces = |ed: &Editor| {
            let wall = ed.doc.wall(w).unwrap();
            wall.made
                .curves
                .iter()
                .filter(|(k, _)| k.part != Part::Jamb)
                .filter_map(|(_, c)| ed.doc.shape(*c))
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>()
        };
        let before = faces(&ed);
        // As a box round the door picks it: its curves and points, and the jamb corners.
        let owners = ed.wall_owners();
        let jambs: Vec<EntityId> = ed
            .doc
            .wall(w)
            .unwrap()
            .made
            .points
            .iter()
            .filter(|(k, _)| {
                matches!(k, drift_core::CornerKey::Own(e, _) if matches!(e.at, Station::Jamb(..)))
            })
            .map(|(_, id)| *id)
            .collect();
        ed.selection = owners
            .of
            .iter()
            .filter(|(_, ow)| matches!(ow, Owner::Opening(x, _) if *x == o))
            .map(|(id, _)| *id)
            .chain(jambs)
            .collect();
        assert_eq!(ed.opening_moved_alone(), Some(o), "{way}");
        let (u0, _) = span(&ed, o);
        match way {
            "nudge" => {
                // Straight across its wall it can't slide: nothing changes.
                let before = drawn(&ed);
                assert_eq!(ed.nudge(v(0.0, -800.0)), Some(false));
                assert_eq!(drawn(&ed), before, "nothing nudged");
            }
            "drag" => {
                let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
                ed.doc.begin();
                ed.drag(&ids, v(0.0, -800.0), &[]);
                ed.commit("Drag");
            }
            "grab" => {
                let mut tool = ToolKind::Select.create();
                g_move(&mut ed, tool.as_mut(), v(2000.0, 0.0), v(2000.0, -800.0));
            }
            _ => {
                assert!(ed.slide_opening_by(o, v(300.0, -800.0)));
            }
        }
        if way == "slide" {
            // Its faces stop at its new jambs, still along the wall: none dragged off it.
            let wall = ed.doc.wall(w).unwrap();
            for c in wall.made.curves.values() {
                if let Some(Shape::Line { a, b }) = ed.doc.shape(*c) {
                    assert!(
                        (a.x - b.x).abs() < 1e-6 || (a.y - b.y).abs() < 1e-6,
                        "{way}: a face off its wall {a:?} {b:?}"
                    );
                }
            }
        } else {
            assert_eq!(faces(&ed), before, "{way}: the wall's faces stay");
        }
        let (u1, _) = span(&ed, o);
        let moved = if way == "slide" { 300.0 } else { 0.0 };
        assert!((u1 - u0 - moved).abs() < 1e-6, "{way}: {u0} -> {u1}");
    }
}

// ----- Moves, turns and copies with openings (#589 step 4a) ------------------------------

/// A room's wall (4 m by 3 m, its first segment along +x) with a door in that segment.
fn room_with_door() -> (Editor, WallId, OpeningId) {
    let mut ed = editor();
    let w = run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
            v(0.0, 0.0),
        ],
    );
    let o = place(&mut ed, v(2000.0, 0.0)).unwrap();
    (ed, w, o)
}

/// What a box round a door picks: its curves and points, and its wall's jamb corners.
fn box_picked_door(ed: &Editor, w: WallId, o: OpeningId) -> BTreeSet<EntityId> {
    let jambs = ed
        .doc
        .wall(w)
        .unwrap()
        .made
        .points
        .iter()
        .filter(|(k, _)| {
            matches!(k, drift_core::CornerKey::Own(e, _) if matches!(e.at, Station::Jamb(..)))
        })
        .map(|(_, id)| *id);
    ed.wall_owners()
        .of
        .iter()
        .filter(|(_, ow)| matches!(ow, Owner::Opening(x, _) if *x == o))
        .map(|(id, _)| *id)
        .chain(jambs)
        .collect()
}

/// Everything drawn and every opening, to tell whether anything changed.
fn drawn(ed: &Editor) -> String {
    let shapes: Vec<_> = ed
        .doc
        .iter()
        .map(|(id, _)| (id, ed.doc.shape(id)))
        .collect();
    let points: Vec<_> = ed.doc.iter().map(|(id, _)| ed.doc.point(id)).collect();
    let openings: Vec<_> = ed.doc.openings().collect();
    format!("{shapes:?} {points:?} {openings:?}")
}

/// The selection's points, by id.
fn points_of(ed: &Editor, ids: &[EntityId]) -> Vec<(EntityId, DVec2)> {
    ed.doc
        .defining_points(ids.iter().copied())
        .into_iter()
        .map(|p| (p, ed.doc.point(p).unwrap()))
        .collect()
}

/// An arrow nudge of a box-picked door slides it along its wall (by as much of the nudge as
/// runs along it), as one undo step. Straight across its wall it can't slide, and nothing
/// changes.
#[test]
fn nudging_a_box_picked_door_slides_it() {
    let (mut ed, w, o) = room_with_door();
    ed.selection = box_picked_door(&ed, w, o);
    let (u0, _) = span(&ed, o);
    assert_eq!(ed.nudge(v(300.0, 0.0)), Some(true));
    let (u1, _) = span(&ed, o);
    assert!((u1 - u0 - 300.0).abs() < 1e-6, "{u0} -> {u1}");
    assert_eq!(jambs(&ed, w), 2);
    assert_wall_whole(&ed, w, "nudged");
    assert_eq!(ed.history.undo_label(), Some("Nudge"));

    let before = drawn(&ed);
    assert_eq!(ed.nudge(v(0.0, -100.0)), Some(false));
    assert_eq!(drawn(&ed), before, "nothing nudged");
    assert_eq!(ed.history.undo_label(), Some("Nudge"));

    assert!(ed.undo());
    let (back, _) = span(&ed, o);
    assert!((back - u0).abs() < 1e-6, "{u0} -> {back}");
    assert_wall_whole(&ed, w, "undone");
}

/// Two doors picked, in segments at right angles: one nudge slides each along its own
/// segment.
#[test]
fn nudging_two_doors_slides_each_along_its_wall() {
    let (mut ed, w, o) = room_with_door();
    let o2 = place(&mut ed, v(4000.0, 1500.0)).unwrap();
    ed.selection = box_picked_door(&ed, w, o);
    ed.selection.extend(box_picked_door(&ed, w, o2));
    let (a0, _) = span(&ed, o);
    let (b0, _) = span(&ed, o2);
    assert_eq!(ed.nudge(v(300.0, 200.0)), Some(true));
    let (a1, _) = span(&ed, o);
    let (b1, _) = span(&ed, o2);
    assert!((a1 - a0 - 300.0).abs() < 1e-6, "{a0} -> {a1}");
    assert!((b1 - b0 - 200.0).abs() < 1e-6, "{b0} -> {b1}");
    assert_eq!(jambs(&ed, w), 4);
    assert_wall_whole(&ed, w, "nudged");
}

/// Two doors picked on one segment, close together: a nudge or a G move along it slides both
/// the whole way, keeping the gap between them, whichever way it goes and whichever door was
/// made first (the door ahead slides first, so the one behind never stops against it).
#[test]
fn nudging_two_doors_on_one_wall_slides_both() {
    for (made, along, way) in [[1000.0, 2200.0], [2200.0, 1000.0]]
        .into_iter()
        .flat_map(|m| [300.0_f64, -300.0].map(move |a| (m, a)))
        .flat_map(|(m, a)| ["nudge", "grab"].map(move |w| (m, a, w)))
    {
        let mut ed = editor();
        let w = run(
            &mut ed,
            &[
                v(0.0, 0.0),
                v(4000.0, 0.0),
                v(4000.0, 3000.0),
                v(0.0, 3000.0),
                v(0.0, 0.0),
            ],
        );
        let doors: Vec<OpeningId> = made
            .iter()
            .map(|x| place(&mut ed, v(*x, 0.0)).unwrap())
            .collect();
        let before: Vec<(f64, f64)> = doors.iter().map(|o| span(&ed, *o)).collect();
        let gap = |s: &[(f64, f64)]| (s[0].0 - s[1].1).max(s[1].0 - s[0].1);
        assert!(gap(&before) < along.abs(), "{before:?}");
        ed.selection.clear();
        for o in &doors {
            ed.selection.extend(box_picked_door(&ed, w, *o));
        }
        let what = format!("made at {made:?}, {way} by {along}");
        assert_eq!(ed.opening_moved_alone(), None, "{what}");
        assert!(ed.moves_only_openings(), "{what}");
        if way == "nudge" {
            assert_eq!(ed.nudge(v(along, 0.0)), Some(true), "{what}");
        } else {
            let from = v(made[0], 0.0);
            let mut tool = ToolKind::Select.create();
            g_move(&mut ed, tool.as_mut(), from, from + v(along, -800.0));
        }
        let after: Vec<(f64, f64)> = doors.iter().map(|o| span(&ed, *o)).collect();
        for (b, a) in before.iter().zip(&after) {
            assert!(
                (a.0 - b.0 - along).abs() < 1e-6,
                "{what}: {before:?} -> {after:?}"
            );
        }
        assert!((gap(&after) - gap(&before)).abs() < 1e-6, "{what}");
        assert_eq!(jambs(&ed, w), 4, "{what}");
        assert_wall_whole(&ed, w, &what);
    }
}

/// A door picked with a text: the selection is more than openings, and a nudge moves the
/// text by the whole of it and slides the door by as much as runs along its wall.
#[test]
fn nudging_a_door_with_a_text_moves_both() {
    let (mut ed, w, o) = room_with_door();
    let t = ed.add_text(drift_core::SketchText::new(
        "Hall",
        v(2000.0, 1500.0),
        100.0,
    ));
    ed.selected_texts.clear();
    ed.selection = box_picked_door(&ed, w, o);
    assert!(ed.moves_only_openings());
    ed.selected_texts.insert(t);
    assert!(!ed.moves_only_openings());
    let (u0, _) = span(&ed, o);
    let at = ed.doc.text(t).unwrap().at;
    assert_eq!(ed.nudge(v(300.0, -100.0)), Some(true));
    let (u1, _) = span(&ed, o);
    assert!((u1 - u0 - 300.0).abs() < 1e-6, "{u0} -> {u1}");
    let now = ed.doc.text(t).unwrap().at;
    assert!(
        now.distance(at + v(300.0, -100.0)) < 1e-6,
        "{at:?} -> {now:?}"
    );
    assert_wall_whole(&ed, w, "nudged");
}

/// A wall nudged with its door picked too carries the door where it is along it.
#[test]
fn nudging_a_wall_and_its_door_keeps_the_doors_place() {
    let (mut ed, w, o) = room_with_door();
    let at = ed.doc.opening(o).unwrap().at.clone();
    let (u0, _) = span(&ed, o);
    let jamb = ed.opening_host(w, 0).unwrap().seg.at(u0);
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.selection.extend(box_picked_door(&ed, w, o));
    assert_eq!(ed.nudge(v(500.0, 700.0)), Some(true));
    assert_eq!(
        ed.doc.opening(o).unwrap().at,
        at,
        "the door keeps its place"
    );
    let host = ed.opening_host(w, 0).unwrap();
    assert!(
        host.seg.at(u0).distance(jamb + v(500.0, 700.0)) < 1e-6,
        "the door went with its wall"
    );
    assert_eq!(jambs(&ed, w), 2);
    assert_wall_whole(&ed, w, "nudged");
}

/// A door nudged with a free line: the line moves by the whole nudge and the door slides by
/// as much as runs along its wall. Straight across the wall only the line moves.
#[test]
fn nudging_a_door_with_a_free_line_moves_both() {
    let (mut ed, w, o) = room_with_door();
    let line = square(&mut ed, v(0.0, -2000.0), 500.0)[0];
    ed.selection = box_picked_door(&ed, w, o);
    ed.selection.insert(line);
    let (u0, _) = span(&ed, o);
    let ends = points_of(&ed, &[line]);
    assert_eq!(ed.nudge(v(300.0, 0.0)), Some(true));
    let (u1, _) = span(&ed, o);
    assert!((u1 - u0 - 300.0).abs() < 1e-6, "{u0} -> {u1}");
    for (p, was) in &ends {
        let now = ed.doc.point(*p).unwrap();
        assert!(
            now.distance(*was + v(300.0, 0.0)) < 1e-6,
            "{was:?} -> {now:?}"
        );
    }
    assert_wall_whole(&ed, w, "nudged");

    let ends = points_of(&ed, &[line]);
    assert_eq!(ed.nudge(v(0.0, -100.0)), Some(true));
    let (u2, _) = span(&ed, o);
    assert!((u2 - u1).abs() < 1e-6, "{u1} -> {u2}");
    for (p, was) in &ends {
        let now = ed.doc.point(*p).unwrap();
        assert!(
            now.distance(*was + v(0.0, -100.0)) < 1e-6,
            "{was:?} -> {now:?}"
        );
    }
    assert_wall_whole(&ed, w, "nudged across");
}

/// Every face of a wall runs along its centreline segment, half its thickness off it, and
/// every jamb runs across it: nothing it makes was left behind or dragged off it.
fn assert_wall_whole(ed: &Editor, w: WallId, what: &str) {
    let wall = ed.doc.wall(w).unwrap();
    let (segs, ..) = drift_geom::walls::regen::centreline(&ed.doc, wall).unwrap();
    let mut faces = 0;
    for (k, c) in &wall.made.curves {
        let Some(Shape::Line { a, b }) = ed.doc.shape(*c) else {
            continue;
        };
        let Some(drift_geom::walls::Seg::Line { a: sa, b: sb }) = segs.get(usize::from(k.seg))
        else {
            panic!("{what}: no straight segment {} for {k:?}", k.seg);
        };
        let along = (*sb - *sa).normalize();
        let d = (b - a).normalize();
        match k.part {
            Part::Left | Part::Right => {
                faces += 1;
                assert!(
                    along.perp_dot(d).abs() < 1e-6,
                    "{what}: {k:?} not along its wall"
                );
                let off = along.perp_dot(a - *sa).abs();
                assert!(
                    (off - T / 2.0).abs() < 1e-6,
                    "{what}: {k:?} {off} off its wall"
                );
            }
            Part::Jamb => {
                assert!(
                    along.dot(d).abs() < 1e-6,
                    "{what}: {k:?} not across its wall"
                );
            }
            _ => {}
        }
    }
    assert!(faces > 0, "{what}: the wall has faces");
}

fn g_move(ed: &mut Editor, tool: &mut dyn Tool, from: DVec2, to: DVec2) {
    assert!(tool.key(ToolKey::G, Some(&Pointer::new(from, TOL)), ed));
    for k in 1..=4 {
        let at = from + (to - from) * f64::from(k) / 4.0;
        tool.handle(Input::Hover(Pointer::new(at, TOL)), ed);
    }
    tool.handle(
        Input::Click(Pointer::new(to, TOL), Modifiers::default()),
        ed,
    );
}

/// The 11-30 report: a door picked by a box and moved with G slides along its wall (by as
/// much of the move as runs along it), and the wall stays whole. One undo step.
#[test]
fn a_box_picked_door_moved_with_g_slides_along_its_wall() {
    let (mut ed, w, o) = room_with_door();
    ed.selection = box_picked_door(&ed, w, o);
    let (u0, _) = span(&ed, o);
    let mut tool = ToolKind::Select.create();
    g_move(&mut ed, tool.as_mut(), v(2000.0, 0.0), v(2300.0, -800.0));
    assert!(!tool.is_busy());
    let (u1, _) = span(&ed, o);
    assert!((u1 - u0 - 300.0).abs() < 1e-6, "{u0} -> {u1}");
    assert_eq!(jambs(&ed, w), 2);
    assert_wall_whole(&ed, w, "slid");
    assert_eq!(ed.history.undo_label(), Some("Move"));
    assert!(ed.undo());
    let (back, _) = span(&ed, o);
    assert!((back - u0).abs() < 1e-6, "{u0} -> {back}");
    assert_wall_whole(&ed, w, "undone");
}

/// A wall moved with G with its door picked too carries the door where it is along it.
#[test]
fn a_wall_and_its_door_moved_with_g_keep_the_doors_place() {
    let (mut ed, w, o) = room_with_door();
    let at = ed.doc.opening(o).unwrap().at.clone();
    let (u0, _) = span(&ed, o);
    let host = ed.opening_host(w, 0).unwrap();
    let jamb = host.seg.at(u0);
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.selection.extend(box_picked_door(&ed, w, o));
    let mut tool = ToolKind::Select.create();
    g_move(&mut ed, tool.as_mut(), v(2000.0, 0.0), v(2500.0, 700.0));
    assert_eq!(
        ed.doc.opening(o).unwrap().at,
        at,
        "the door keeps its place"
    );
    let host = ed.opening_host(w, 0).unwrap();
    assert!(
        host.seg.at(u0).distance(jamb + v(500.0, 700.0)) < 1e-6,
        "the door went with its wall"
    );
    assert_eq!(jambs(&ed, w), 2);
    assert_wall_whole(&ed, w, "moved");
}

/// R turns a group of walls (picked with a door in one) by their centrelines: the walls
/// make their faces again round the turned centrelines and the door keeps its place. A door
/// picked alone doesn't turn (it turns with its wall).
#[test]
fn r_turns_a_group_of_walls_with_its_door() {
    let (mut ed, w, o) = room_with_door();
    let other = run(&mut ed, &[v(6000.0, 0.0), v(6000.0, 3000.0)]);
    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.selection.extend(ed.wall_curves(other));
    assert!(ed.make_group().is_some());
    ed.selection = ed.pick_set(ed.wall_curves(w)[0]);
    assert!(
        ed.wall_picked(w) && ed.wall_picked(other),
        "the group is picked"
    );
    ed.selection.extend(box_picked_door(&ed, w, o));
    let at = ed.doc.opening(o).unwrap().at.clone();
    let mut tool = ToolKind::Select.create();
    let p = Pointer::new(v(3000.0, 1500.0), TOL);
    assert!(tool.key(ToolKey::R, Some(&p), &mut ed));
    tool.set_typed([Some(90.0), None]);
    tool.commit_typed(&p, &mut ed);
    assert!(!tool.is_busy());
    let host = ed.opening_host(w, 0).unwrap();
    assert!(
        host.seg.tangent(0.0).x.abs() < 1e-6,
        "its segment turned upright"
    );
    assert_eq!(
        ed.doc.opening(o).unwrap().at,
        at,
        "the door keeps its place"
    );
    assert_eq!(jambs(&ed, w), 2);
    assert_wall_whole(&ed, w, "turned");
    assert_wall_whole(&ed, other, "turned");

    // The door alone: a notice, and nothing turns.
    ed.selection = box_picked_door(&ed, w, o);
    let before = ed.doc.revision();
    assert!(tool.key(ToolKey::R, Some(&p), &mut ed));
    assert!(!tool.is_busy());
    assert!(
        ed.out
            .notice
            .take()
            .is_some_and(|n| n.contains("turns with its wall"))
    );
    assert_eq!(ed.doc.revision(), before);
}

/// The transform box round a wall and its door turns and scales the wall's centreline: its
/// faces and the door's jambs are made again round it, never turned or scaled themselves.
#[test]
fn the_transform_box_turns_and_scales_a_wall_and_door_by_its_centreline() {
    for (handle, with_wall) in [
        ("turn", true),
        ("scale", true),
        ("turn", false),
        ("scale", false),
    ] {
        let what = format!("{handle}, wall picked: {with_wall}");
        let (mut ed, w, o) = room_with_door();
        let before = span(&ed, o);
        let drawn = |ed: &Editor, o: OpeningId| -> Vec<String> {
            let shapes = symbol(ed, o).into_iter().filter_map(|c| ed.doc.shape(c));
            shapes.map(|s| format!("{s:?}")).collect()
        };
        let drawn_before = drawn(&ed, o);
        // (Its curves: a box isn't drawn round picked points.)
        ed.selection = ed.opening_pick_set(o);
        if with_wall {
            ed.selection.extend(ed.wall_curves(w));
        } else {
            // With a line of its own instead: the line turns or scales; the door stays.
            ed.doc.begin();
            let a = ed.doc.add_point(v(1000.0, -1500.0));
            let b = ed.doc.add_point(v(3000.0, -1000.0));
            let line = ed.doc.add_line(a, b).unwrap();
            ed.commit("Line");
            ed.selection.insert(line);
        }
        let frame = ed.transform_box().expect("a box round the wall");
        assert!(
            frame.ids.iter().all(|id| !ed
                .build_at(*id)
                .is_some_and(crate::build::BuildHit::generated)),
            "{what}: it moves only what moves itself"
        );
        let corner = frame.handle_at_side(1, 1, TOL);
        let (press, to) = match handle {
            // Just outside the corner: a turn, a quarter way round about the middle.
            "turn" => {
                let press = corner + v(4.0, 4.0);
                let mid = frame.bounds.center();
                let to = mid + DVec2::from_angle(30f64.to_radians()).rotate(press - mid);
                (press, to)
            }
            _ => (corner, corner + v(400.0, 300.0)),
        };
        let mut tool = ToolKind::Select.create();
        let m = Modifiers::default();
        tool.handle(Input::DragStart(Pointer::new(press, TOL), m), &mut ed);
        assert!(tool.is_busy(), "{what}: a handle drag");
        for k in 1..=4 {
            let at = press + (to - press) * f64::from(k) / 4.0;
            tool.handle(Input::Drag(Pointer::new(at, TOL)), &mut ed);
        }
        tool.handle(Input::DragEnd(Pointer::new(to, TOL), m), &mut ed);
        assert!(!tool.is_busy());
        let host = ed.opening_host(w, 0).unwrap();
        let moved = host.seg.start().distance(v(0.0, 0.0)) > 1.0
            || host.seg.end().distance(v(4000.0, 0.0)) > 1.0;
        assert_eq!(moved, with_wall, "{what}: the wall changed");
        if !with_wall {
            assert_eq!(span(&ed, o), before, "{what}: the door stays");
            assert_eq!(drawn(&ed, o), drawn_before, "{what}: its symbol stays");
        }
        assert_eq!(jambs(&ed, w), 2, "{what}");
        assert_wall_whole(&ed, w, &what);
    }
}

/// Duplicate of a door picked without its wall copies it in the same wall, at the nearest
/// place with room (as Revit copies a door along its host), and picks the copy, which G then
/// slides. Where the wall has no room, a notice and nothing copied.
#[test]
fn duplicating_a_lone_door_copies_it_alongside_in_its_wall() {
    let (mut ed, w, o) = room_with_door();
    ed.selection = box_picked_door(&ed, w, o);
    let (a0, a1) = span(&ed, o);
    assert_eq!(ed.duplicate_selection(), 1);
    assert_eq!(ed.history.undo_label(), Some("Duplicate"));
    let copy = ed
        .doc
        .openings()
        .map(|(id, _)| id)
        .find(|id| *id != o)
        .unwrap();
    let op = ed.doc.opening(copy).unwrap();
    assert_eq!((op.wall, op.seg), (w, 0));
    assert_eq!(op.width, ed.doc.opening(o).unwrap().width);
    let (c0, c1) = span(&ed, copy);
    assert!(c0 >= a1 || c1 <= a0, "beside it: {a0}..{a1} and {c0}..{c1}");
    assert!(
        (c0 - a1).abs() < 10.0 || (a0 - c1).abs() < 10.0,
        "right beside it"
    );
    assert_eq!(
        ed.selected_openings().into_iter().collect::<Vec<_>>(),
        [copy]
    );
    assert_eq!(jambs(&ed, w), 4);
    assert_wall_whole(&ed, w, "copied");
    // G slides the copy, not the original.
    let mut tool = ToolKind::Select.create();
    let from = ed.opening_host(w, 0).unwrap().seg.at((c0 + c1) / 2.0);
    let along = if c0 > a1 { 300.0 } else { -300.0 };
    g_move(&mut ed, tool.as_mut(), from, from + v(along, 0.0));
    assert_eq!(span(&ed, o), (a0, a1));
    let (d0, _) = span(&ed, copy);
    assert!((d0 - c0 - along).abs() < 1e-6, "{c0} -> {d0}");
    assert_wall_whole(&ed, w, "slid");

    // No room: nothing copied.
    let mut ed = editor();
    let w = run(&mut ed, &[v(0.0, 0.0), v(1200.0, 0.0)]);
    let o = place(&mut ed, v(600.0, 0.0)).unwrap();
    ed.selection = box_picked_door(&ed, w, o);
    let label = ed.history.undo_label().map(str::to_owned);
    assert_eq!(ed.duplicate_selection(), 0);
    assert!(ed.out.notice.take().is_some_and(|n| n.contains("No room")));
    assert_eq!(ed.doc.openings().count(), 1);
    assert_eq!(ed.history.undo_label().map(str::to_owned), label);
}

/// A closed square of lines, its corner at `at`, `size` across. Its four lines.
fn square(ed: &mut Editor, at: DVec2, size: f64) -> Vec<EntityId> {
    ed.doc.begin();
    let p: Vec<EntityId> = [v(0.0, 0.0), v(size, 0.0), v(size, size), v(0.0, size)]
        .into_iter()
        .map(|c| ed.doc.add_point(at + c))
        .collect();
    let lines = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    ed.commit("Square");
    lines
}

/// Copy and Cut of a door picked without its wall: it doesn't copy (its wall makes it), so
/// Copy has nothing and Cut refuses rather than delete it. With a line of its own Copy takes
/// the line, and Cut still refuses. With its wall picked too both copy, and Cut takes both.
#[test]
fn copy_and_cut_of_a_lone_door_keep_it() {
    let (mut ed, w, o) = room_with_door();
    ed.selection = box_picked_door(&ed, w, o);
    assert!(ed.openings_picked_alone());
    assert!(ed.copy_fragment().is_none());
    let before = ed.doc.revision();
    assert!(ed.cut_fragment().is_none());
    assert_eq!(ed.doc.revision(), before, "nothing cut");
    assert_eq!(ed.doc.openings().count(), 1);

    let line = square(&mut ed, v(0.0, -2000.0), 500.0)[0];
    ed.selection = box_picked_door(&ed, w, o);
    ed.selection.insert(line);
    let fragment = ed.copy_fragment().expect("the line copies");
    assert_eq!(fragment.openings().count(), 0);
    let before = ed.doc.revision();
    assert!(ed.cut_fragment().is_none());
    assert_eq!(ed.doc.revision(), before, "nothing cut");
    assert!(ed.doc.get(line).is_some());

    ed.selection = ed.wall_curves(w).into_iter().collect();
    ed.selection.extend(box_picked_door(&ed, w, o));
    assert!(!ed.openings_picked_alone());
    let fragment = ed.copy_fragment().expect("the wall copies");
    assert_eq!(fragment.walls().count(), 1);
    assert_eq!(fragment.openings().count(), 1);
    assert!(ed.cut_fragment().is_some());
    assert_eq!(ed.doc.walls().count(), 0);
    assert_eq!(ed.doc.openings().count(), 0);
}

/// The fills drawn, not those walls make.
fn own_fills(ed: &Editor) -> usize {
    let owners = ed.wall_owners();
    let fills = ed.doc.fills();
    fills
        .filter(|(id, _)| !owners.fills.contains_key(id))
        .count()
}

/// Duplicate of a lone door with other things picked (a square of lines and its fill)
/// copies the door alongside in its wall and the rest in place, as one undo step.
#[test]
fn duplicating_a_lone_door_with_other_things_copies_them_all() {
    let (mut ed, w, o) = room_with_door();
    let lines = square(&mut ed, v(0.0, -2000.0), 500.0);
    let fill = ed.add_fill_at(v(250.0, -1750.0)).expect("filled");
    ed.selection = box_picked_door(&ed, w, o);
    ed.selection.extend(lines.iter().copied());
    ed.selected_fills = [fill].into_iter().collect();
    let fills = own_fills(&ed);
    let curves = ed.doc.len();
    assert_eq!(ed.duplicate_selection(), 5, "the door and the four lines");
    assert_eq!(ed.history.undo_label(), Some("Duplicate"));
    assert_eq!(ed.doc.openings().count(), 2);
    assert_eq!(own_fills(&ed), fills + 1, "the fill too");
    assert!(ed.doc.len() > curves);
    assert_eq!(ed.selected_openings().len(), 1);
    assert!(
        lines.iter().all(|l| !ed.selection.contains(l)),
        "the copies are picked"
    );
    assert_eq!(ed.selected_fills.len(), 1);
    assert!(
        !ed.selected_fills.contains(&fill),
        "the fill's copy is picked"
    );
    assert_wall_whole(&ed, w, "copied");
    assert!(ed.undo());
    assert_eq!(ed.doc.openings().count(), 1);
    assert_eq!(own_fills(&ed), fills);
}

/// Duplicate of two lone doors, one in a wall with no room left: the other is copied, and a
/// notice says one had no room.
#[test]
fn duplicating_lone_doors_says_which_had_no_room() {
    let (mut ed, w, o) = room_with_door();
    let full = run(&mut ed, &[v(0.0, -3000.0), v(1200.0, -3000.0)]);
    let tight = place(&mut ed, v(600.0, -3000.0)).unwrap();
    ed.selection = box_picked_door(&ed, w, o);
    ed.selection.extend(box_picked_door(&ed, full, tight));
    assert_eq!(ed.duplicate_selection(), 1);
    let notice = ed.out.notice.take().unwrap_or_default();
    assert!(
        notice.contains("no room") && notice.contains("1 other"),
        "{notice}"
    );
    assert_eq!(ed.doc.openings().filter(|(_, op)| op.wall == w).count(), 2);
    assert_eq!(
        ed.doc.openings().filter(|(_, op)| op.wall == full).count(),
        1
    );
    assert_wall_whole(&ed, w, "copied");
    assert_wall_whole(&ed, full, "left");
}

/// R, G or a mouse drag on a fill inside a walled room: its outline is the walls' faces,
/// which follow their walls, so nothing moves and a notice says so.
#[test]
fn a_fill_bounded_by_walls_neither_turns_nor_moves() {
    let mut ed = editor();
    let w = run(
        &mut ed,
        &[
            v(0.0, 0.0),
            v(4000.0, 0.0),
            v(4000.0, 3000.0),
            v(0.0, 3000.0),
            v(0.0, 0.0),
        ],
    );
    let fill = ed.add_fill_at(v(2000.0, 1500.0)).expect("filled");
    ed.selection.clear();
    ed.selected_fills = [fill].into_iter().collect();
    let (outline, _) = ed.selected_fill_curves().expect("its outline");
    assert!(
        outline.iter().all(|id| ed
            .build_at(*id)
            .is_some_and(crate::build::BuildHit::generated)),
        "the fill is bounded by the walls' faces"
    );
    let before = ed.doc.revision();
    let p = Pointer::new(v(2000.0, 1500.0), TOL);
    for (key, what) in [(ToolKey::R, "turn"), (ToolKey::G, "move")] {
        let mut tool = ToolKind::Select.create();
        assert!(tool.key(key, Some(&p), &mut ed));
        assert!(!tool.is_busy(), "{what}");
        let notice = ed.out.notice.take().unwrap_or_default();
        assert!(notice.contains("follows its wall"), "{what}: {notice}");
        assert_eq!(ed.doc.revision(), before, "{what}");
    }
    // A mouse drag inside it says so too.
    let mut tool = ToolKind::Select.create();
    tool.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(Pointer::new(v(2500.0, 1500.0), TOL)), &mut ed);
    tool.handle(
        Input::DragEnd(Pointer::new(v(2500.0, 1500.0), TOL), Modifiers::default()),
        &mut ed,
    );
    let notice = ed.out.notice.take().unwrap_or_default();
    assert!(notice.contains("follows its wall"), "drag: {notice}");
    assert_eq!(ed.doc.revision(), before, "drag");
    assert_wall_whole(&ed, w, "left");
}

/// Two walls joined in an L, a door in each.
fn l_of_two_walls() -> (Editor, WallId, WallId, OpeningId, OpeningId) {
    let mut ed = editor();
    let a = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let b = run(&mut ed, &[v(4000.0, 0.0), v(4000.0, 3000.0)]);
    assert_ne!(a, b);
    let in_a = place(&mut ed, v(2000.0, 0.0)).unwrap();
    let in_b = place(&mut ed, v(4000.0, 1500.0)).unwrap();
    (ed, a, b, in_a, in_b)
}

/// One wall of an L picked with the door in the other: the picked wall moves, dragging the
/// corner, and the door, picked without its wall, slides along its own (stretched) wall by
/// as much of the move as runs along it, rather than keeping its place there. Both ways
/// round, by nudge and by G.
#[test]
fn a_door_picked_with_the_other_wall_of_an_l_slides() {
    for way in ["nudge", "grab"] {
        for moved_first in [true, false] {
            let what = format!(
                "{way}, moving the {} wall",
                if moved_first { "first" } else { "second" }
            );
            let (mut ed, a, b, in_a, in_b) = l_of_two_walls();
            // Moving the first wall up shortens the second; moving the second right
            // lengthens the first. Either way along the door's wall.
            let (wall, door, delta) = if moved_first {
                (a, in_b, v(0.0, 200.0))
            } else {
                (b, in_a, v(200.0, 0.0))
            };
            let door_wall = if moved_first { b } else { a };
            ed.selection = ed.wall_curves(wall).into_iter().collect();
            ed.selection.extend(box_picked_door(&ed, door_wall, door));
            let (at, _) = frame_at(&ed, door);
            match way {
                "nudge" => assert_eq!(ed.nudge(delta), Some(true), "{what}"),
                _ => {
                    let mut tool = ToolKind::Select.create();
                    let from = ed
                        .doc
                        .point(
                            ed.doc
                                .defining_points(ed.wall_curves(wall))
                                .into_iter()
                                .next()
                                .unwrap(),
                        )
                        .unwrap();
                    g_move(&mut ed, tool.as_mut(), from, from + delta);
                }
            }
            let (now, _) = frame_at(&ed, door);
            assert!(
                now.distance(at + delta) < 1e-6,
                "{what}: the door went from {at:?} to {now:?}"
            );
            assert_wall_whole(&ed, door_wall, &what);
            assert_wall_whole(&ed, wall, &what);
        }
    }
}

/// A wall of an L picked with the door in its own segment and the corner it shares: the
/// door goes with its wall, which moves as a whole.
#[test]
fn a_door_picked_with_its_own_wall_of_an_l_goes_with_it() {
    let (mut ed, a, _, in_a, _) = l_of_two_walls();
    let was = ed.doc.opening(in_a).unwrap().at.clone();
    let (at, _) = frame_at(&ed, in_a);
    ed.selection = ed.wall_curves(a).into_iter().collect();
    ed.selection.extend(box_picked_door(&ed, a, in_a));
    assert_eq!(ed.nudge(v(0.0, 200.0)), Some(true));
    let (now, _) = frame_at(&ed, in_a);
    assert!(now.distance(at + v(0.0, 200.0)) < 1e-6, "{at:?} -> {now:?}");
    assert_eq!(ed.doc.opening(in_a).unwrap().at, was);
}

/// An unpicked door stays where it is through one edit that first moves one end of its
/// wall out and back and then only the other end: which end stays changes within the edit,
/// and the door keeps its place from the end that stays each time (final-653's case). A door
/// kept from either end, the ends moved in either order.
#[test]
fn a_door_stays_when_the_end_that_stays_changes_within_an_edit() {
    for (near, kept) in [(3200.0, SegEnd::End), (800.0, SegEnd::Start)] {
        for b_first in [true, false] {
            let what = format!(
                "door kept from {kept:?}, {} end first",
                if b_first { "far" } else { "near" }
            );
            let mut ed = editor();
            let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
            let o = place(&mut ed, v(near, 0.0)).unwrap();
            assert!(
                matches!(ed.doc.opening(o).unwrap().at, OpeningAt::From { end, .. } if end == kept),
                "{what}: {:?}",
                ed.doc.opening(o).unwrap().at
            );
            let centre = ed.wall_curves(w)[0];
            let Some(EntityKind::Line { a, b }) = ed.doc.get(centre).map(|e| e.kind) else {
                panic!("a line");
            };
            let (first, out, then, by) = if b_first {
                (b, 300.0, a, -300.0)
            } else {
                (a, -300.0, b, 300.0)
            };
            let (at, _) = frame_at(&ed, o);
            ed.doc.begin();
            for (end, d) in [(first, out), (first, -out), (then, by)] {
                let _ = ed.drag(&[end], v(d, 0.0), &[]);
                ed.sync();
                let (now, _) = frame_at(&ed, o);
                assert!(now.distance(at) < 1e-6, "{what}: {at:?} -> {now:?}");
            }
            ed.commit("Drag");
            let (now, _) = frame_at(&ed, o);
            assert!(now.distance(at) < 1e-6, "{what}: {at:?} -> {now:?}");
        }
    }
}
