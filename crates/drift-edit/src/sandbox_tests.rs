//! Walls and sketch geometry apart (#313).

use drift_core::{DVec2, EntityKind, Justify, Path, Wall, WallId};

use super::*;
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, ToolKind};
use drift_core::Document;
use drift_geom::{Snap, SnapKind};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A wall along a line from `a` to `b`, with its centreline curve.
fn wall(doc: &mut Document, a: EntityId, b: EntityId) -> (WallId, EntityId) {
    let c = doc.add_line(a, b).unwrap();
    let path = doc
        .add_path(Path {
            curves: vec![c],
            closed: false,
        })
        .unwrap();
    let mut w = Wall::new(path, 10.0, doc.current_layer());
    w.justify = Justify::Centre;
    (doc.add_wall(w).unwrap(), c)
}

/// A drawing as an older build saved it: a wall from (0, 0) to (100, 0) whose end a sketch
/// line goes on from, up to (100, 50).
struct Old {
    doc: Document,
    centre: EntityId,
    line: EntityId,
    shared: EntityId,
    top: EntityId,
}

fn old() -> Old {
    let mut doc = Document::default();
    let a = doc.add_point(v(0.0, 0.0));
    let shared = doc.add_point(v(100.0, 0.0));
    let top = doc.add_point(v(100.0, 50.0));
    let (_, centre) = wall(&mut doc, a, shared);
    let line = doc.add_line(shared, top).unwrap();
    Old {
        doc,
        centre,
        line,
        shared,
        top,
    }
}

fn ends(ed: &Editor, id: EntityId) -> [EntityId; 2] {
    ed.doc.get(id).unwrap().kind.ends().unwrap()
}

fn snapped(at: DVec2, id: EntityId, kind: SnapKind) -> Pointer {
    let mut p = Pointer::new(at, 1.0);
    p.snap = Some(Snap {
        at,
        kind,
        entity: Some(id),
    });
    p
}

/// No sketch curve uses a wall's point, and no driving relation names both sides.
fn assert_apart(ed: &Editor) {
    let owners = ed.doc.wall_owners();
    for (id, e) in ed.doc.iter() {
        if !e.kind.is_point() && !owners.build(id) {
            assert!(e.kind.points().all(|p| !owners.build(p)), "{id} shares");
        }
    }
    for (id, c) in ed.doc.constraints() {
        assert!(ed.doc.is_driven(id) || !crosses(&owners, c), "{c:?}");
    }
}

#[test]
fn opening_splits_a_shared_point_and_shares_out_its_relations() {
    let mut o = old();
    let doc = &mut o.doc;
    // The sketch's, the wall's, both's.
    let sketch = doc
        .add_constraint(Constraint::Distance {
            a: o.shared,
            b: o.top,
            value: 50.0,
        })
        .unwrap();
    let level = doc
        .add_constraint(Constraint::Horizontal { line: o.centre })
        .unwrap();
    doc.add_constraint(Constraint::Fix {
        point: o.shared,
        at: v(100.0, 0.0),
    })
    .unwrap();
    let ed = Editor::new(o.doc);
    assert_apart(&ed);
    let [twin, _] = ends(&ed, o.line);
    assert_ne!(twin, o.shared);
    assert_eq!(ends(&ed, o.centre)[1], o.shared, "the wall keeps its point");
    assert_eq!(ed.doc.point(twin).unwrap(), v(100.0, 0.0), "nothing moved");
    assert_eq!(ed.doc.point(o.shared).unwrap(), v(100.0, 0.0));
    assert!(matches!(
        ed.doc.constraint(sketch),
        Some(Constraint::Distance { a, .. }) if *a == twin
    ));
    assert!(!ed.doc.is_driven(sketch), "it still drives the sketch");
    assert!(ed.doc.constraint(level).is_some());
    let fixed: Vec<EntityId> = ed
        .doc
        .constraints()
        .filter_map(|(_, c)| match c {
            Constraint::Fix { point, .. } => Some(*point),
            _ => None,
        })
        .collect();
    assert_eq!(fixed.len(), 2);
    assert!(fixed.contains(&twin) && fixed.contains(&o.shared));
    let said = ed.out.info.clone().unwrap();
    assert!(said.contains("1 shared point split"), "{said}");
}

#[test]
fn opening_drops_relations_across_and_makes_dimensions_references() {
    let mut doc = Document::default();
    let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(100.0, 0.0)));
    let (_, centre) = wall(&mut doc, a, b);
    let (c, d) = (doc.add_point(v(0.0, 40.0)), doc.add_point(v(100.0, 40.0)));
    let line = doc.add_line(c, d).unwrap();
    let parallel = doc
        .add_constraint(Constraint::Parallel { a: centre, b: line })
        .unwrap();
    let gap = doc
        .add_constraint(Constraint::PointLineDistance {
            point: a,
            line,
            value: 40.0,
        })
        .unwrap();
    let mut ed = Editor::new(doc);
    assert_apart(&ed);
    assert!(ed.doc.constraint(parallel).is_none());
    assert!(ed.doc.is_driven(gap));
    let said = ed.out.info.clone().unwrap();
    assert!(
        said.contains("1 relation removed") && said.contains("1 dimension made a reference"),
        "{said}"
    );
    // The line moves without the wall, and the dimension follows.
    ed.doc.begin();
    assert!(ed.drag(&[c, d], v(0.0, 10.0), &[]));
    ed.commit("Drag");
    assert_eq!(ed.doc.point(a).unwrap(), v(0.0, 0.0));
    assert!((ed.dimension_value(gap).unwrap() - 50.0).abs() < 1e-6);
    // Opened again, there is nothing left to cut.
    let again = Editor::new(ed.doc.clone());
    assert_eq!(again.out.info, None);
}

#[test]
fn relations_across_are_refused_and_dimensions_only_measure() {
    let mut doc = Document::default();
    let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(100.0, 0.0)));
    let (w, centre) = wall(&mut doc, a, b);
    let (e, f) = (doc.add_point(v(0.0, 80.0)), doc.add_point(v(100.0, 81.0)));
    let (_, other) = wall(&mut doc, e, f);
    let (c, d) = (doc.add_point(v(0.0, 40.0)), doc.add_point(v(100.0, 42.0)));
    let line = doc.add_line(c, d).unwrap();
    let mut ed = Editor::new(doc);
    let face = *ed.doc.wall(w).unwrap().made.curves.values().next().unwrap();
    for (x, y) in [(centre, line), (face, line)] {
        let r = ed.add_constraints("Parallel", &[Constraint::Parallel { a: x, b: y }]);
        assert!(r.is_err_and(|e| e.to_string().contains(SANDBOX)));
    }
    let across = Constraint::Coincident { a: b, b: d };
    assert!(ed.add_constraints("Coincident", &[across]).is_err());
    let id = ed
        .add_dimension(
            Constraint::PointLineDistance {
                point: c,
                line: centre,
                value: 40.0,
            },
            None,
        )
        .unwrap();
    assert!(ed.doc.is_driven(id));
    assert!(
        ed.set_driven(id, false).is_err(),
        "it can't be made driving"
    );
    // Walls still relate to walls.
    ed.add_constraints(
        "Parallel",
        &[Constraint::Parallel {
            a: centre,
            b: other,
        }],
    )
    .unwrap();
    assert_apart(&ed);
}

#[test]
fn a_line_drawn_from_a_walls_end_has_a_point_of_its_own() {
    let mut doc = Document::default();
    let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(100.0, 0.0)));
    let (_, centre) = wall(&mut doc, a, b);
    let mut ed = Editor::new(doc);
    let mut tool = ToolKind::Line.create();
    let m = Modifiers::default();
    tool.handle(
        Input::Click(snapped(v(100.0, 0.0), b, SnapKind::Endpoint), m),
        &mut ed,
    );
    tool.handle(Input::Click(Pointer::new(v(100.0, 60.0), 1.0), m), &mut ed);
    tool.handle(Input::Click(Pointer::new(v(160.0, 60.0), 1.0), m), &mut ed);
    tool.handle(Input::Finish, &mut ed);
    assert_apart(&ed);
    let lines: Vec<EntityId> = ed
        .doc
        .iter()
        .filter(|(id, e)| matches!(e.kind, EntityKind::Line { .. }) && !ed.is_build(*id))
        .map(|(id, _)| id)
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        ends(&ed, lines[0])[1],
        ends(&ed, lines[1])[0],
        "the chain holds together"
    );
    assert_eq!(ends(&ed, centre)[1], b);
}

#[test]
fn a_wall_drawn_onto_a_sketch_point_has_its_own() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(0.0, 50.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let mut tool = ToolKind::Wall.create();
    let m = Modifiers::default();
    tool.handle(
        Input::Click(snapped(v(0.0, 0.0), a, SnapKind::Endpoint), m),
        &mut ed,
    );
    tool.handle(Input::Click(Pointer::new(v(80.0, 0.0), 1.0), m), &mut ed);
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(ed.doc.walls().count(), 1);
    assert!(!ed.is_build(a));
    assert_apart(&ed);
}

#[test]
fn walls_made_along_part_of_a_sketch_let_the_rest_go() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let p: Vec<EntityId> = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 60.0)]
        .into_iter()
        .map(|at| ed.doc.add_point(at))
        .collect();
    let base = ed.doc.add_line(p[0], p[1]).unwrap();
    let side = ed.doc.add_line(p[1], p[2]).unwrap();
    ed.doc
        .add_constraint(Constraint::Perpendicular { a: base, b: side })
        .unwrap();
    ed.doc
        .add_constraint(Constraint::Horizontal { line: base })
        .unwrap();
    ed.commit("Lines");
    ed.walls_from_curves(&[base]).unwrap();
    assert_apart(&ed);
    let said = ed.out.info.clone().unwrap_or_default();
    assert!(
        said.contains("1 shared point split") && said.contains("1 relation removed"),
        "{said}"
    );
    assert_eq!(ed.doc.constraint_count(), 1, "the wall stays level");
    // One undo step puts the corner and its relation back.
    assert!(ed.undo());
    assert_eq!(ends(&ed, base)[1], ends(&ed, side)[0]);
    assert_eq!(ed.doc.constraint_count(), 2);
}

#[test]
fn welding_a_wall_to_the_sketch_is_refused() {
    let o = old();
    let mut ed = Editor::new(o.doc);
    let [twin, _] = ends(&ed, o.line);
    ed.selection = [twin, o.shared].into();
    ed.set_active(Some(o.shared));
    assert_eq!(
        ed.weld_points(crate::weld::WeldAt::Active),
        Err(SANDBOX.to_owned())
    );
    assert_apart(&ed);
}

#[test]
fn a_wall_still_fillets_and_splits_as_one_wall() {
    // The new pieces of an edited centreline are the wall's, not sketch geometry.
    let mut ed = Editor::new(Document::default());
    let mut tool = ToolKind::Wall.create();
    for at in [v(0.0, 0.0), v(2000.0, 0.0), v(2000.0, 2000.0)] {
        tool.handle(
            Input::Click(Pointer::new(at, 1.0), Modifiers::default()),
            &mut ed,
        );
    }
    tool.handle(Input::Finish, &mut ed);
    let w = ed.doc.walls().next().unwrap().0;
    let corner = {
        let c = ed.wall_curves(w);
        ends(&ed, c[0])[1]
    };
    let relations = ed.doc.constraint_count();
    ed.fillet_corners(&[corner], 400.0).unwrap();
    assert_eq!(ed.doc.walls().count(), 1);
    assert_eq!(ed.wall_curves(w).len(), 3);
    assert!(ed.doc.constraint_count() > relations, "it stays tangent");
    assert_eq!(ed.out.info, None);
    assert_apart(&ed);
}

#[test]
fn a_wall_drawn_onto_a_sketch_point_at_a_walls_end_joins_the_wall() {
    // As opening an older drawing leaves them: the wall's point and the sketch's in one place.
    let o = old();
    let mut ed = Editor::new(o.doc);
    let [twin, _] = ends(&ed, o.line);
    let mut tool = ToolKind::Wall.create();
    let m = Modifiers::default();
    tool.handle(
        Input::Click(snapped(v(100.0, 0.0), twin, SnapKind::Endpoint), m),
        &mut ed,
    );
    tool.handle(Input::Click(Pointer::new(v(100.0, -80.0), 1.0), m), &mut ed);
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(ed.doc.walls().count(), 2);
    let new = ed.doc.walls().last().unwrap().0;
    let c = ed.wall_curves(new)[0];
    assert!(ends(&ed, c).contains(&o.shared), "it joined the wall's end");
    assert_apart(&ed);
}

/// Check sketch's Fix moves a line's end onto a wall without tying it there, and the wall
/// stays where it is.
#[test]
fn check_sketch_brings_a_line_to_a_wall_without_a_tie() {
    let mut doc = Document::default();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(100.0, 0.0));
    let (_, centre) = wall(&mut doc, a, b);
    let near = doc.add_point(v(50.0, 5.5));
    let far = doc.add_point(v(50.0, 60.0));
    let line = doc.add_line(near, far).unwrap();
    let mut ed = Editor::new(doc);
    let issues = ed.check_sketch(1.0);
    assert!(
        matches!(issues[..], [crate::checker::Issue::Short { point, .. }] if point == near),
        "{issues:?}"
    );
    let before = ends(&ed, centre).map(|p| ed.doc.point(p).unwrap());
    assert!(ed.fix_issue(&issues[0]));
    assert_eq!(ed.doc.point(near).unwrap(), v(50.0, 5.0), "on the face");
    assert_eq!(ed.doc.constraint_count(), 0, "no relation");
    assert_apart(&ed);
    assert!(ed.check_sketch(1.0).is_empty(), "nothing left to fix");
    // Moving the line afterwards leaves the wall.
    ed.doc.begin();
    for p in ends(&ed, line) {
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at + v(0.0, 30.0)).unwrap();
    }
    assert!(ed.commit("Move"));
    assert_eq!(ends(&ed, centre).map(|p| ed.doc.point(p).unwrap()), before);
    assert!(ed.undo() && ed.undo());
    assert_eq!(ed.doc.point(near).unwrap(), v(50.0, 5.5));
}

/// A reference dimension between the wall and the line reads the true distance straight after
/// that fix, one by one or all at once, and the old one after undo (#798).
#[test]
fn a_dimension_to_a_wall_follows_check_sketchs_fix() {
    for all in [false, true] {
        let mut doc = Document::default();
        let a = doc.add_point(v(0.0, 0.0));
        let b = doc.add_point(v(100.0, 0.0));
        wall(&mut doc, a, b);
        let near = doc.add_point(v(50.0, 5.5));
        let far = doc.add_point(v(50.0, 60.0));
        doc.add_line(near, far).unwrap();
        let mut ed = Editor::new(doc);
        let across = Constraint::Distance {
            a,
            b: near,
            value: 0.0,
        };
        let id = ed.add_dimension(across, None).unwrap();
        assert!(ed.doc.is_driven(id));
        let read = |ed: &Editor| ed.doc.constraint(id).unwrap().value().unwrap();
        let before = read(&ed);
        assert!((before - v(50.0, 5.5).length()).abs() < 1e-9, "{before}");
        let issues = ed.check_sketch(1.0);
        if all {
            assert_eq!(ed.fix_issues(&issues), (1, 0));
        } else {
            assert!(ed.fix_issue(&issues[0]));
        }
        let now = read(&ed);
        assert!((now - v(50.0, 5.0).length()).abs() < 1e-9, "{now}");
        assert!(ed.undo());
        assert_eq!(read(&ed), before);
    }
}

/// A reference dimension across the gap that fix closes reads 0, and can't be made to drive
/// (the length it keeps is the gap's, and would open it again).
#[test]
fn a_dimension_across_a_closed_gap_reads_nothing_and_stays_a_reference() {
    let mut doc = Document::default();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(100.0, 0.0));
    doc.add_line(a, b).unwrap();
    let (c, d) = (doc.add_point(v(0.0, 50.0)), doc.add_point(v(100.0, 50.0)));
    wall(&mut doc, c, d);
    let low = doc.add_point(v(50.0, 0.0));
    let near = doc.add_point(v(50.0, 44.5));
    doc.add_line(low, near).unwrap();
    let mut ed = Editor::new(doc);
    let issues = ed.check_sketch(1.0);
    let short = issues.iter().find_map(|i| match *i {
        crate::checker::Issue::Short { point, curve, .. } if point == near => Some((*i, curve)),
        _ => None,
    });
    let (issue, line) = short.expect("the end short of the wall");
    let value = 0.0;
    let across = Constraint::PointLineDistance {
        point: near,
        line,
        value,
    };
    let id = ed.add_dimension(across, None).unwrap();
    assert!(ed.doc.is_driven(id));
    assert!((ed.dimension_value(id).unwrap() - 0.5).abs() < 1e-9);
    assert!(ed.fix_issue(&issue));
    assert_eq!(ed.dimension_value(id), Some(0.0));
    let shown = ed.dimension_edit_text(id).unwrap();
    assert_eq!(shown, ed.doc.units().format_length(0.0));
    assert!(ed.set_driven(id, false).is_err());
    assert!(ed.undo());
    assert!((ed.dimension_value(id).unwrap() - 0.5).abs() < 1e-9);

    // Between two sketch points brought to one height, where nothing else stops it driving.
    let level = Constraint::VerticalDistance {
        a: low,
        b: near,
        value,
    };
    let id = ed.add_driven_dimension(level, None).unwrap();
    // (Off 0 by rounding is no different.)
    for off in [0.0, 1e-12] {
        ed.doc.begin();
        ed.doc.set_point(near, v(70.0, off)).unwrap();
        assert!(ed.commit("Move"));
        assert_eq!(ed.dimension_value(id), Some(off));
        assert!(ed.set_driven(id, false).is_err());
        assert!(ed.doc.is_driven(id));
        assert_eq!(ed.doc.point(near).unwrap(), v(70.0, off));
    }
}

/// Opening a drawing whose offset has to be repaired measures the references on it again.
#[test]
fn opening_brings_references_up_to_date() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [a, b] = [v(0.0, 0.0), v(100.0, 0.0)].map(|at| ed.doc.add_point(at));
    let source = ed.doc.add_line(a, b).unwrap();
    ed.commit("Setup");
    let x = ed.offset(source, 5.0, v(50.0, 20.0)).unwrap();
    let [near, _] = ends(&ed, ed.offset_curves(x)[0]);
    let across = Constraint::VerticalDistance {
        a,
        b: near,
        value: 0.0,
    };
    let id = ed.add_driven_dimension(across, None).unwrap();
    // As a build that left the offset behind saved it.
    let mut doc = ed.doc.clone();
    for p in [a, b] {
        let at = doc.point(p).unwrap();
        doc.set_point(p, at + v(0.0, 7.0)).unwrap();
    }
    doc.set_constraint(id, across.with_value(2.0)).unwrap();
    let ed = Editor::new(doc);
    let value = ed.doc.constraint(id).unwrap().value().unwrap();
    assert!((value - 5.0).abs() < 1e-9, "{value}");
}

/// A line held short of a wall by its dimension isn't pulled there.
#[test]
fn check_sketch_leaves_a_line_its_dimension_holds() {
    let mut doc = Document::default();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(100.0, 0.0));
    wall(&mut doc, a, b);
    let near = doc.add_point(v(50.0, 5.5));
    let far = doc.add_point(v(50.0, 60.0));
    doc.add_line(near, far).unwrap();
    for (point, at) in [(near, v(50.0, 5.5)), (far, v(50.0, 60.0))] {
        doc.add_constraint(Constraint::Fix { point, at }).unwrap();
    }
    let mut ed = Editor::new(doc);
    let issues = ed.check_sketch(1.0);
    assert_eq!(issues.len(), 1);
    assert!(!ed.fix_issue(&issues[0]));
    assert_eq!(ed.doc.point(near).unwrap(), v(50.0, 5.5));
}

/// Mirrored about a sketch line, a wall isn't held to it, and that is said; about a wall's
/// centreline it is.
#[test]
fn mirroring_a_wall_about_a_sketch_line_says_it_is_not_held() {
    let mut doc = Document::default();
    let p =
        [(0.0, 0.0), (100.0, 0.0), (0.0, 50.0), (100.0, 50.0)].map(|(x, y)| doc.add_point(v(x, y)));
    let (_, centre) = wall(&mut doc, p[0], p[1]);
    let axis = doc.add_line(p[2], p[3]).unwrap();
    let mut on_wall = doc.clone();
    let mut ed = Editor::new(doc);
    ed.mirror(&[centre], axis).unwrap();
    assert_eq!(ed.doc.walls().count(), 2);
    assert_eq!(ed.doc.constraint_count(), 0);
    let said = ed.out.info.clone().unwrap_or_default();
    assert!(said.contains(SANDBOX), "{said}");
    assert_apart(&ed);

    let path = on_wall
        .add_path(Path {
            curves: vec![axis],
            closed: false,
        })
        .unwrap();
    let layer = on_wall.current_layer();
    on_wall.add_wall(Wall::new(path, 10.0, layer)).unwrap();
    let mut ed = Editor::new(on_wall);
    ed.mirror(&[centre], axis).unwrap();
    let held = ed.doc.constraints();
    let held = held.filter(|(_, c)| matches!(c, Constraint::Symmetric { .. }));
    assert_eq!(held.count(), 2, "wall to wall");
    assert_eq!(
        ed.doc.walls().count(),
        3,
        "the axis wall isn't copied onto itself"
    );
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.out.info, None);
}

/// Ties a whole-sketch option holds are cut on opening too, so applying it gives what it
/// holds.
#[test]
fn opening_cuts_the_ties_in_saved_options() {
    let o = old();
    let mut doc = Editor::new(o.doc).doc;
    // The option has the walls' faces, as a file does, and the ties.
    let mut tied = doc.sketch_copy();
    let mut kind = tied.get(o.line).unwrap().kind;
    let [twin, _] = kind.ends().unwrap();
    kind.replace_point(twin, o.shared);
    tied.set_entity_kind_exact(o.line, kind).unwrap();
    tied.delete([twin]);
    tied.add_constraint(Constraint::Perpendicular {
        a: o.centre,
        b: o.line,
    })
    .unwrap();
    let option = doc.add_variant(drift_core::Variant::sketch("Old", &tied));
    let mut ed = Editor::new(doc);
    let said = ed.out.info.clone().unwrap_or_default();
    assert!(
        said.contains("In saved options") && said.contains("1 relation removed"),
        "{said}"
    );
    ed.out.info = None;
    ed.apply_variant(option).unwrap();
    assert_eq!(ed.out.info, None, "nothing left to cut");
    assert_eq!(ed.active_variant(), Some(option));
    assert_apart(&ed);
}

/// A value given to a dimension across is refused with the reason, not advice to make it
/// driving.
#[test]
fn a_value_for_a_dimension_across_says_why_not() {
    let o = old();
    let mut ed = Editor::new(o.doc);
    let a = ends(&ed, o.centre)[0];
    let c = Constraint::Distance {
        a,
        b: o.top,
        value: 1.0,
    };
    let id = ed.add_dimension(c, None).unwrap();
    for r in [ed.set_dimension(id, 80.0), ed.set_dimension_text(id, "80")] {
        let e = r.unwrap_err().to_string();
        assert!(e.contains(SANDBOX) && !e.contains("make it driving"), "{e}");
    }
}

/// A run of walls along lines through `at`, 10 thick.
fn run(at: &[(f64, f64)], closed: bool) -> (Editor, WallId, Vec<EntityId>) {
    let mut doc = Document::default();
    let p: Vec<EntityId> = at.iter().map(|(x, y)| doc.add_point(v(*x, *y))).collect();
    let n = if closed { p.len() } else { p.len() - 1 };
    let curves: Vec<EntityId> = (0..n)
        .map(|i| doc.add_line(p[i], p[(i + 1) % p.len()]).unwrap())
        .collect();
    let path = doc
        .add_path(Path {
            curves: curves.clone(),
            closed,
        })
        .unwrap();
    let id = doc
        .add_wall(Wall::new(path, 10.0, doc.current_layer()))
        .unwrap();
    (Editor::new(doc), id, curves)
}

/// Mirrored about one of its own segments, an L of walls or a room keeps that segment, and
/// the others are copied.
#[test]
fn a_wall_mirrored_about_its_own_segment_stays_whole() {
    let l = [(0.0, 0.0), (100.0, 0.0), (100.0, 80.0)];
    let room = [(0.0, 0.0), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)];
    for (at, closed) in [(&l[..], false), (&room[..], true)] {
        let (mut ed, id, curves) = run(at, closed);
        let segments = |ed: &Editor, w: WallId| {
            let path = ed.doc.wall(w).unwrap().centre;
            ed.doc.path(path).unwrap().curves.clone()
        };
        let made = ed.doc.wall(id).unwrap().made.curves.len();
        ed.mirror(&curves, curves[0]).unwrap();
        assert_eq!(segments(&ed, id), curves, "closed: {closed}");
        assert_eq!(ed.doc.wall(id).unwrap().made.curves.len(), made);
        let copies: Vec<WallId> = ed
            .doc
            .walls()
            .map(|(w, _)| w)
            .filter(|w| *w != id)
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(segments(&ed, copies[0]).len(), curves.len() - 1);
        assert_eq!((&ed.out.info, &ed.out.notice), (&None, &None));
        assert_apart(&ed);
    }
}

/// Fixing everything found, an end brought to a wall isn't pulled off it by a later fix:
/// that one is left.
#[test]
fn fixing_all_keeps_an_end_on_its_wall() {
    let mut doc = Document::default();
    let a = doc.add_point(v(0.0, 0.0));
    let b = doc.add_point(v(100.0, 0.0));
    wall(&mut doc, a, b);
    // 0.3 off the face at y = 5, and 0.4 short of a fixed line above.
    let low = doc.add_point(v(50.0, 5.3));
    let high = doc.add_point(v(50.0, 60.0));
    let line = doc.add_line(low, high).unwrap();
    doc.add_constraint(Constraint::Vertical { line }).unwrap();
    doc.add_constraint(Constraint::Distance {
        a: low,
        b: high,
        value: 54.7,
    })
    .unwrap();
    let ends = [(0.0, 60.4), (100.0, 60.4)].map(|(x, y)| (doc.add_point(v(x, y)), v(x, y)));
    doc.add_line(ends[0].0, ends[1].0).unwrap();
    for (point, at) in ends {
        doc.add_constraint(Constraint::Fix { point, at }).unwrap();
    }
    let mut ed = Editor::new(doc);
    let issues = ed.check_sketch(1.0);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert_eq!(ed.fix_issues(&issues), (1, 1));
    assert!(ed.doc.point(low).unwrap().distance(v(50.0, 5.0)) < 1e-6);
    assert!(ed.undo());
    assert_eq!(ed.doc.point(low).unwrap(), v(50.0, 5.3), "one step");
}

/// An angle about a point of what becomes a wall, or what an offset makes, goes in that step, and
/// an undo brings it back.
#[test]
fn an_angle_about_a_point_goes_when_a_wall_takes_the_point() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let [at, a, b] = [v(0.0, 0.0), v(100.0, 0.0), v(0.0, 80.0)].map(|p| ed.doc.add_point(p));
    let angle = Constraint::PointAngle {
        at,
        a,
        b,
        degrees: 90.0,
    };
    let id = ed.doc.add_constraint(angle).unwrap();
    let measured = ed.doc.add_measurement(angle).unwrap();
    ed.commit("Angle");
    ed.doc.begin();
    wall(&mut ed.doc, at, a);
    ed.commit("Wall");
    assert_eq!(ed.doc.constraint(id), None);
    assert!(ed.doc.measurements().all(|(m, _)| m != measured));
    assert_eq!(ed.out.info.as_deref(), Some(crate::sandbox::ANGLES_GONE));
    ed.undo();
    assert_eq!(ed.doc.constraint(id), Some(&angle));
    // One on nothing of a wall's stays by a wall drawn elsewhere.
    ed.doc.begin();
    let [p, q] = [v(0.0, 300.0), v(100.0, 300.0)].map(|p| ed.doc.add_point(p));
    wall(&mut ed.doc, p, q);
    ed.commit("Wall");
    assert_eq!(ed.doc.constraint(id), Some(&angle));
}

/// In a saved option too, and it is said.
#[test]
fn an_options_angle_on_a_walls_point_goes_on_opening() {
    let mut doc = Document::default();
    let [at, a, b] = [v(0.0, 0.0), v(100.0, 0.0), v(0.0, 80.0)].map(|p| doc.add_point(p));
    let mut held = doc.sketch_copy();
    wall(&mut held, at, a);
    let degrees = 90.0;
    let angle = Constraint::PointAngle { at, a, b, degrees };
    held.add_constraint(angle).unwrap();
    let option = doc.add_variant(drift_core::Variant::sketch("Other", &held));
    let ed = Editor::new(doc);
    let sketch = ed.doc.variant(option).unwrap().sketch.clone().unwrap();
    assert!(sketch.constraints().all(|(_, c)| !c.is_angle()));
    let said = ed.out.info.unwrap();
    assert!(said.contains(crate::sandbox::ANGLES_GONE), "{said}");
}
