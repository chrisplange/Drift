//! Angles about a point (#805) in the editor: a value typed or worked out turns a side, a drag
//! swings them both, and what is copied, mirrored or joined keeps them.

use drift_core::{Constraint, DVec2};

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A corner at (100, 50), a side point 40 to the right, one 30 out at `degrees`, and the angle.
/// With `lines`, a line along each side.
fn hinge(degrees: f64, lines: bool) -> (Editor, [EntityId; 3], ConstraintId) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let at = ed.doc.add_point(v(100.0, 50.0));
    let a = ed.doc.add_point(v(140.0, 50.0));
    let b = v(100.0, 50.0) + DVec2::from_angle(degrees.to_radians()) * 30.0;
    let b = ed.doc.add_point(b);
    if lines {
        ed.doc.add_line(at, a).unwrap();
        ed.doc.add_line(at, b).unwrap();
    }
    let c = Constraint::PointAngle { at, a, b, degrees };
    let id = ed.doc.add_constraint(c).unwrap();
    assert!(ed.commit("Angle"));
    (ed, [at, a, b], id)
}

fn at(ed: &Editor, p: EntityId) -> DVec2 {
    ed.doc.point(p).unwrap()
}

/// That the angle reads `degrees`, and is what it reads.
fn reads(ed: &Editor, id: ConstraintId, degrees: f64) {
    let c = ed.doc.constraint(id).unwrap();
    assert!((c.value().unwrap() - degrees).abs() < 1e-9, "{c:?}");
    let now = drift_solver::measure(&ed.doc, c).unwrap();
    let off = (now - degrees).rem_euclid(360.0);
    assert!(off.min(360.0 - off) < 1e-6, "{now} for {degrees}");
}

/// One frame of a drag of `p`, on to `to`.
fn drag_to(ed: &mut Editor, p: EntityId, to: DVec2) {
    let from = at(ed, p);
    ed.drag(&[p], to - from, &Param::point(p));
}

fn fix(ed: &mut Editor, p: EntityId) {
    let to = at(ed, p);
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Fix { point: p, at: to })
        .unwrap();
    ed.commit("Fix");
}

#[test]
fn a_point_angle_typed_turns_the_second_side() {
    for lines in [false, true] {
        for from in [30.0, 180.0, 300.0] {
            for to in ["210", "0", "90", "180", "359", "30"] {
                let (mut ed, [c, a, b], id) = hinge(from, lines);
                let was = [c, a].map(|p| at(&ed, p));
                let before = at(&ed, b);
                ed.set_dimension_text(id, to).unwrap();
                let what = format!("{from} to {to}, lines: {lines}");
                reads(&ed, id, to.parse().unwrap());
                assert_eq!([c, a].map(|p| at(&ed, p)), was, "{what}");
                let out = at(&ed, b).distance(at(&ed, c));
                assert!((out - 30.0).abs() < 1e-6, "{what}: {out}");
                // (One it had already is no step.)
                if at(&ed, b) != before {
                    ed.undo();
                    reads(&ed, id, from);
                }
            }
        }
    }
}

#[test]
fn a_point_angle_turns_the_first_side_when_the_second_is_fixed() {
    let (mut ed, [c, a, b], id) = hinge(30.0, false);
    fix(&mut ed, b);
    let was = [c, b].map(|p| at(&ed, p));
    ed.set_dimension_text(id, "210").unwrap();
    reads(&ed, id, 210.0);
    for (p, was) in [c, b].into_iter().zip(was) {
        assert!(at(&ed, p).distance(was) < 1e-9);
    }
    assert!((at(&ed, a).distance(at(&ed, c)) - 40.0).abs() < 1e-6);
    // With both held there is nothing to turn.
    fix(&mut ed, a);
    fix(&mut ed, c);
    assert!(ed.set_dimension_text(id, "90").is_err());
    reads(&ed, id, 210.0);
}

#[test]
fn a_formula_past_180_turns_the_side() {
    let (mut ed, [c, _, b], id) = hinge(30.0, false);
    let swing = ed
        .add_variable("swing", "30", drift_core::Kind::Angle)
        .unwrap();
    ed.set_dimension_text(id, "swing").unwrap();
    // (Round the circle: a formula may give any number, and never stops another edit.)
    for (to, want) in [("210", 210.0), ("360", 0.0), ("-10", 350.0), ("100", 100.0)] {
        ed.set_variable(swing, to).unwrap();
        reads(&ed, id, want);
        assert!(
            (at(&ed, b).distance(at(&ed, c)) - 30.0).abs() < 1e-6,
            "{to}"
        );
    }
}

/// The issue's: at 60°, 180° and 210°, a side swung right round in one drag, the corner held and
/// free, and however many frames the pointer takes. Nothing is refused or flips.
#[test]
fn a_side_dragged_round_its_corner_takes_the_other_with_it() {
    for degrees in [60.0, 180.0, 210.0] {
        for (lines, fixed) in [(false, true), (true, true), (false, false)] {
            for frames in [1, 40] {
                for swing in [90.0, 179.0, 180.0, 181.0, 300.0] {
                    let (mut ed, [c, a, b], id) = hinge(degrees, lines);
                    if fixed {
                        fix(&mut ed, c);
                    }
                    let (corner, from) = (at(&ed, c), at(&ed, a));
                    ed.doc.begin();
                    for k in 1..=frames {
                        let turn = f64::to_radians(swing * f64::from(k) / f64::from(frames));
                        let to = corner + DVec2::from_angle(turn).rotate(from - corner);
                        drag_to(&mut ed, a, to);
                    }
                    assert!(ed.commit("Drag"));
                    let what = format!("{degrees}, lines {lines}, fixed {fixed}: {swing}/{frames}");
                    reads(&ed, id, degrees);
                    let to = corner + DVec2::from_angle(swing.to_radians()).rotate(from - corner);
                    assert!(at(&ed, a).distance(to) < 1e-6, "{what}: {}", at(&ed, a));
                    if fixed {
                        let out = at(&ed, b).distance(corner);
                        assert!((out - 30.0).abs() < 1e-3, "{what}: {out}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_drag_of_the_corner_keeps_a_point_angle() {
    for lines in [false, true] {
        let (mut ed, [c, a, _], id) = hinge(210.0, lines);
        fix(&mut ed, a);
        ed.doc.begin();
        for k in 1..=10 {
            drag_to(&mut ed, c, v(100.0, 50.0) + v(-2.0, 1.5) * f64::from(k));
        }
        assert!(ed.commit("Drag"));
        assert!(at(&ed, c).distance(v(80.0, 65.0)) < 1e-6);
        reads(&ed, id, 210.0);
    }
}

/// A bar on the side point, itself held at its length: the drag goes through what is joined.
#[test]
fn a_linkage_on_a_point_angle_holds_through_a_drag() {
    let (mut ed, [c, a, b], id) = hinge(120.0, true);
    fix(&mut ed, c);
    ed.doc.begin();
    let end = ed.doc.add_point(v(60.0, 100.0));
    ed.doc.add_line(b, end).unwrap();
    let value = at(&ed, b).distance(at(&ed, end));
    let bar = Constraint::Distance {
        a: b,
        b: end,
        value,
    };
    ed.doc.add_constraint(bar).unwrap();
    ed.commit("Bar");
    ed.doc.begin();
    let from = at(&ed, a);
    for k in 1..=30 {
        let turn = DVec2::from_angle((3.0 * f64::from(k)).to_radians());
        let to = v(100.0, 50.0) + turn.rotate(from - v(100.0, 50.0));
        drag_to(&mut ed, a, to);
    }
    assert!(ed.commit("Drag"));
    reads(&ed, id, 120.0);
    assert!((at(&ed, b).distance(at(&ed, end)) - value).abs() < 1e-6);
    assert!(at(&ed, a).distance(v(100.0, 90.0)) < 1e-6);
}

#[test]
fn a_new_point_angle_with_another_value_turns_to_it() {
    let (mut ed, [c, a, b], id) = hinge(30.0, false);
    ed.remove_constraint(id);
    let angle = Constraint::PointAngle {
        at: c,
        a,
        b,
        degrees: 250.0,
    };
    let was = [c, a].map(|p| at(&ed, p));
    let id = ed.add_constraints("Angle", &[angle]).unwrap()[0];
    reads(&ed, id, 250.0);
    assert_eq!([c, a].map(|p| at(&ed, p)), was);
    // One that is there already in other words adds nothing.
    let same = Constraint::PointAngle {
        at: c,
        a: b,
        b: a,
        degrees: 110.0,
    };
    assert!(ed.add_constraints("Angle", &[same]).is_err());
}

#[test]
fn a_point_angle_goes_with_its_points_and_comes_back() {
    for k in 0..3 {
        let (mut ed, points, id) = hinge(60.0, false);
        ed.doc.begin();
        ed.doc.delete([points[k]]);
        ed.commit("Delete");
        assert_eq!(ed.doc.constraint(id), None);
        ed.undo();
        reads(&ed, id, 60.0);
    }
    // The corner made one with a side: no angle is left.
    let (mut ed, [c, a, _], id) = hinge(60.0, false);
    ed.doc.begin();
    ed.doc.merge_points(a, c).unwrap();
    ed.commit("Merge");
    assert_eq!(ed.doc.constraint(id), None);
}

#[test]
fn a_scaled_point_angle_keeps_its_value() {
    let (mut ed, points, id) = hinge(210.0, true);
    let ids: Vec<EntityId> = ed.doc.iter().map(|(id, _)| id).collect();
    let points = points.into_iter().collect();
    ed.doc.begin();
    ed.scale_geometry(&ids, &points, v(100.0, 50.0), v(2.0, 2.0), true, &[]);
    assert!(ed.commit("Scale"));
    reads(&ed, id, 210.0);
    assert_eq!(ed.doc.constraint(id).unwrap().value(), Some(210.0));
}

/// A bar held at its length on the side that turns: it follows, and the other side stays.
#[test]
fn a_typed_point_angle_takes_what_is_on_the_side_along() {
    for to in ["200", "30", "121"] {
        let (mut ed, [c, a, b], id) = hinge(120.0, false);
        ed.doc.begin();
        let end = ed.doc.add_point(v(60.0, 100.0));
        ed.doc.add_line(b, end).unwrap();
        let value = at(&ed, b).distance(at(&ed, end));
        let bar = Constraint::Distance {
            a: b,
            b: end,
            value,
        };
        ed.doc.add_constraint(bar).unwrap();
        ed.commit("Bar");
        let was = [c, a].map(|p| at(&ed, p));
        ed.set_dimension_text(id, to).unwrap();
        reads(&ed, id, to.parse().unwrap());
        assert_eq!([c, a].map(|p| at(&ed, p)), was, "{to}");
        assert!((at(&ed, b).distance(at(&ed, end)) - value).abs() < 1e-6);
        assert!(
            (at(&ed, b).distance(at(&ed, c)) - 30.0).abs() < 1e-3,
            "{to}"
        );
    }
}

/// The angle by a variable, which every value goes through.
fn swung(ed: &mut Editor, id: ConstraintId, from: &str) -> drift_core::VariableId {
    let swing = ed.add_variable("swing", from, drift_core::Kind::Angle);
    ed.set_dimension_text(id, "swing").unwrap();
    swing.unwrap()
}

/// A line elsewhere as long as a side, or parallel to it, isn't on it: it doesn't go round the
/// corner with it.
#[test]
fn a_line_only_equal_to_a_side_stays_where_it_is() {
    for parallel in [false, true] {
        let (mut ed, [c, _, b], id) = hinge(270.0, true);
        ed.doc.begin();
        let [p, q] = [v(200.0, 0.0), v(200.0, -30.0)].map(|p| ed.doc.add_point(p));
        let far = ed.doc.add_line(p, q).unwrap();
        let side = ed.doc.users_of(b).next().unwrap();
        let tie = if parallel {
            Constraint::Parallel { a: side, b: far }
        } else {
            Constraint::Equal { a: side, b: far }
        };
        ed.doc.add_constraint(tie).unwrap();
        ed.commit("Far");
        let middle = |ed: &Editor| (at(ed, p) + at(ed, q)) / 2.0;
        let was = [p, q].map(|p| at(&ed, p));
        ed.set_dimension_text(id, "330").unwrap();
        reads(&ed, id, 330.0);
        if !parallel {
            assert_eq!([p, q].map(|p| at(&ed, p)), was);
        }
        assert!(
            middle(&ed).distance((was[0] + was[1]) / 2.0) < 40.0,
            "{}",
            middle(&ed)
        );
        assert!((at(&ed, b).distance(at(&ed, c)) - 30.0).abs() < 0.3);
    }
}

/// With the second side level, the first goes round: nothing is stretched or turned over.
#[test]
fn a_side_held_level_stays_and_the_other_turns() {
    for by_formula in [false, true] {
        for to in ["20", "340", "180", "95"] {
            let (mut ed, [c, a, b], id) = hinge(270.0, true);
            // (The second side level: the figure a quarter turn round.)
            ed.doc.begin();
            for (p, to) in [(a, v(100.0, 90.0)), (b, v(130.0, 50.0))] {
                ed.doc.set_point(p, to).unwrap();
            }
            let side = ed.doc.users_of(b).next().unwrap();
            ed.doc
                .add_constraint(Constraint::Horizontal { line: side })
                .unwrap();
            ed.commit("Level");
            let was = [c, b].map(|p| at(&ed, p));
            if by_formula {
                let swing = swung(&mut ed, id, "270");
                ed.set_variable(swing, to).unwrap();
            } else {
                ed.set_dimension_text(id, to).unwrap();
            }
            reads(&ed, id, to.parse().unwrap());
            for (p, was) in [c, b].into_iter().zip(was) {
                assert!(at(&ed, p).distance(was) < 1e-6, "{to}: {}", at(&ed, p));
            }
            assert!((at(&ed, a).distance(at(&ed, c)) - 40.0).abs() < 1e-6);
        }
    }
}

/// The second side braced by bars to fixed points, and an angle beside it that can only turn by
/// its first side for another reason: one variable drives both, typed, slid and added with a value.
#[test]
fn a_braced_side_stays_and_the_other_turns() {
    let brace = |ed: &mut Editor, b: EntityId| {
        ed.doc.begin();
        for foot in [v(100.0, -100.0), v(260.0, 30.0)] {
            let foot = ed.doc.add_point(foot);
            let to = at(ed, foot);
            ed.doc
                .add_constraint(Constraint::Fix {
                    point: foot,
                    at: to,
                })
                .unwrap();
            let value = at(ed, b).distance(to);
            let bar = Constraint::Distance {
                a: b,
                b: foot,
                value,
            };
            ed.doc.add_constraint(bar).unwrap();
        }
        ed.commit("Brace");
    };
    let (mut ed, [c, _, b], id) = hinge(30.0, false);
    fix(&mut ed, c);
    brace(&mut ed, b);
    ed.doc.begin();
    let [p, q] = [v(170.0, 50.0), v(100.0, 50.0)].map(|p| ed.doc.add_point(p));
    ed.doc
        .add_constraint(Constraint::Fix {
            point: q,
            at: v(100.0, 50.0),
        })
        .unwrap();
    let held = ed
        .doc
        .add_point(v(100.0, 50.0) + DVec2::from_angle(30f64.to_radians()) * 20.0);
    let to = at(&ed, held);
    ed.doc
        .add_constraint(Constraint::Fix {
            point: held,
            at: to,
        })
        .unwrap();
    let second = Constraint::PointAngle {
        at: q,
        a: p,
        b: held,
        degrees: 30.0,
    };
    let second = ed.doc.add_constraint(second).unwrap();
    ed.commit("Second");
    let swing = swung(&mut ed, id, "30");
    ed.set_dimension_text(second, "swing").unwrap();
    let was = at(&ed, b);
    ed.set_variable(swing, "210").unwrap();
    for id in [id, second] {
        reads(&ed, id, 210.0);
    }
    assert!(at(&ed, b).distance(was) < 1e-6);
    assert!(ed.scrub_variable(swing, 40.0) && ed.scrub_variable(swing, 230.0));
    ed.end_scrub();
    reads(&ed, id, 230.0);
    reads(&ed, second, 230.0);
    // One added with a value other than it is drawn at.
    let (mut ed, [c, a, b], id) = hinge(30.0, false);
    ed.remove_constraint(id);
    fix(&mut ed, c);
    brace(&mut ed, b);
    let angle = Constraint::PointAngle {
        at: c,
        a,
        b,
        degrees: 210.0,
    };
    let id = ed.add_constraints("Angle", &[angle]).unwrap()[0];
    reads(&ed, id, 210.0);
    assert!(at(&ed, b).distance(was) < 1e-6);
}

/// Nothing on a locked layer goes round, whatever a file says the value is by now.
#[test]
fn a_point_angle_on_a_locked_layer_moves_nothing() {
    let (mut ed, points, id) = hinge(270.0, true);
    ed.doc.set_expression(id, Some("20".into()));
    let layer = ed.doc.current_layer();
    let mut look = ed.doc.layer(layer).unwrap().clone();
    look.locked = true;
    ed.doc.set_layer(layer, look);
    let was = points.map(|p| at(&ed, p));
    let opened = Editor::new(ed.doc.clone());
    assert_eq!(points.map(|p| at(&opened, p)), was);
}

/// An arc's end dragged resizes the arc, its centre free, with the angle its ends are apart held
/// just as without it.
#[test]
fn an_arcs_end_drags_as_it_does_without_the_angle() {
    let drag = |angle: bool| {
        let mut ed = Editor::default();
        ed.doc.begin();
        let [c, a, b] = [v(0.0, 0.0), v(10.0, 0.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
        ed.doc.add_arc(c, a, b).unwrap();
        if angle {
            let degrees = 90.0;
            let angle = Constraint::PointAngle {
                at: c,
                a,
                b,
                degrees,
            };
            ed.doc.add_constraint(angle).unwrap();
        }
        ed.commit("Arc");
        ed.doc.begin();
        drag_to(&mut ed, a, v(20.0, 0.0));
        assert!(ed.commit("Drag"));
        (at(&ed, a), at(&ed, a).distance(at(&ed, c)))
    };
    let (to, radius) = drag(true);
    assert!(to.distance(v(20.0, 0.0)) < 1e-6);
    assert!(
        radius > 12.0 && drag(false).1 > 12.0,
        "{radius}, not kept at 10"
    );
}

#[test]
fn a_reference_angle_of_none_reads_0() {
    for k in 0..200 {
        let mut doc = drift_core::Document::new();
        let corner = v(1000.0 + f64::from(k), 6789.0);
        let way = DVec2::from_angle(f64::from(k).to_radians());
        let [at, a, b] = [0.0, 40.0, 60.0].map(|out| doc.add_point(corner + way * out));
        let degrees = 0.0;
        let angle = Constraint::PointAngle { at, a, b, degrees };
        let reads = drift_solver::measure(&doc, &angle).unwrap();
        assert!(reads < 1e-6, "{k}: {reads}");
    }
}

#[test]
fn a_typed_point_angle_is_from_0_to_360() {
    let (mut ed, _, id) = hinge(30.0, false);
    for text in ["-10", "360.5", "200 * 2"] {
        let why = ed.set_dimension_text(id, text).unwrap_err().to_string();
        assert!(why.contains("from 0° to 360°"), "{text}: {why}");
        reads(&ed, id, 30.0);
    }
    ed.set_dimension_text(id, "360").unwrap();
    reads(&ed, id, 0.0);
}

/// The rest of the turn: nothing moves, the label goes to the other side with it, and what differs
/// from end to end or up to down stays with its end and its way.
#[test]
fn the_other_angle_moves_nothing() {
    use drift_core::{AnnotationRef, ArrowStyle, DimNote, ExtensionLines, Tolerance};
    for driven in [false, true] {
        let (mut ed, points, id) = hinge(60.0, true);
        ed.doc.begin();
        ed.doc.set_placement(id, v(12.0, 7.0)).unwrap();
        let tolerance = Tolerance::Deviation {
            upper: 2.0,
            lower: 1.0,
        };
        let note = DimNote {
            tolerance,
            prefix: "~".into(),
            ..Default::default()
        };
        ed.doc.set_dim_note(id, Some(note.clone()));
        let of = AnnotationRef::Dimension(id);
        let look = drift_core::StyleOverride {
            arrow: Some(ArrowStyle::Tick),
            arrow_far: Some(ArrowStyle::Open),
            extensions: Some(ExtensionLines::Start),
            ..Default::default()
        };
        ed.doc.set_style_override(of, look);
        ed.doc.set_driven(id, driven).unwrap();
        ed.commit("Set up");
        let was = (points.map(|p| at(&ed, p)), *ed.doc.constraint(id).unwrap());
        let steps = ed.history.undo_depth();
        assert!(ed.has_other_angle(id));
        ed.other_angle(id).unwrap();
        assert_eq!(ed.history.undo_depth(), steps + 1);
        assert_eq!(points.map(|p| at(&ed, p)), was.0);
        reads(&ed, id, 300.0);
        assert_eq!(ed.doc.is_driven(id), driven);
        assert_eq!(ed.doc.placement(id), Some(v(-12.0, -7.0)));
        let swapped = Tolerance::Deviation {
            upper: 1.0,
            lower: 2.0,
        };
        let now = ed.doc.dim_note(id).unwrap();
        assert_eq!((&now.tolerance, now.prefix.as_str()), (&swapped, "~"));
        let now = ed.doc.style_override(of);
        assert_eq!(now.arrow, Some(ArrowStyle::Open));
        assert_eq!(now.arrow_far, Some(ArrowStyle::Tick));
        assert_eq!(now.extensions, Some(ExtensionLines::End));
        // And back again.
        ed.other_angle(id).unwrap();
        assert_eq!(ed.doc.constraint(id), Some(&was.1));
        assert_eq!(ed.doc.style_override(of), look);
        assert_eq!(ed.doc.dim_note(id), Some(&note));
    }
    // One a formula sets, or with its sides one way, has none.
    let (mut ed, _, id) = hinge(60.0, false);
    ed.set_dimension_text(id, "30 * 2").unwrap();
    assert!(ed.has_other_angle(id), "a sum is a value");
    swung(&mut ed, id, "60");
    assert!(!ed.has_other_angle(id) && ed.other_angle(id).is_err());
    let (mut ed, _, id) = hinge(0.0, false);
    assert!(ed.other_angle(id).is_err());
    reads(&ed, id, 0.0);
}
