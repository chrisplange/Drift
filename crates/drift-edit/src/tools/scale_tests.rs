//! The Scale command (the rail's Scale, SC): a modal scale of the selection about a base
//! point, by the pointer, a typed factor, or by reference.

use super::*;
use drift_core::Constraint;

const TOL: f64 = 0.5;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn at(p: DVec2) -> Pointer {
    Pointer::new(p, TOL)
}

/// A 10 × 6 rectangle from the origin with horizontal and vertical sides, picked: its corner
/// points and sides.
fn rectangle(ed: &mut Editor) -> ([EntityId; 4], [EntityId; 4]) {
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 6.0), v(0.0, 6.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    for (i, line) in l.iter().enumerate() {
        let c = if i % 2 == 0 {
            Constraint::Horizontal { line: *line }
        } else {
            Constraint::Vertical { line: *line }
        };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.commit("Setup");
    ed.selection = l.iter().copied().collect();
    (c, l)
}

/// Where the rectangle's corners are now: its lower left and its size.
fn placed(ed: &Editor, c: &[EntityId; 4]) -> (DVec2, DVec2) {
    let lo = ed.doc.point(c[0]).unwrap();
    (lo, ed.doc.point(c[2]).unwrap() - lo)
}

fn close(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

/// Start the Scale command with the pointer at `from`.
fn start(ed: &mut Editor, from: DVec2) -> SelectTool {
    let mut sel = SelectTool::default();
    assert!(sel.key(ToolKey::Scale, Some(&at(from)), ed), "scale began");
    assert!(sel.is_modal() && sel.is_busy());
    sel
}

/// Type `value` into the scale's field and press Enter.
fn typed(sel: &mut SelectTool, ed: &mut Editor, value: f64) {
    sel.set_typed([Some(value), None]);
    sel.commit_typed(&at(v(100.0, 100.0)), ed);
}

#[test]
fn a_typed_factor_scales_about_the_middle_in_one_step() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    assert_eq!(sel.fields(), &["Factor"]);
    assert!(sel.hint().starts_with("Scale"), "{}", sel.hint());
    typed(&mut sel, &mut ed, 2.0);
    assert!(!sel.is_busy(), "Enter places it");
    // About the middle (5, 3): twice the size.
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0) - v(5.0, 3.0)), "{lo:?}");
    assert!(close(size, v(20.0, 12.0)), "{size:?}");
    // One undo step.
    ed.undo();
    assert!(close(placed(&ed, &c).1, v(10.0, 6.0)));
}

#[test]
fn where_the_pointer_starts_is_100_percent_and_a_click_places_it() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let base = v(5.0, 3.0);
    // The pointer 10 from the middle when S is pressed: that is 100%.
    let from = base + v(10.0, 0.0);
    let mut sel = start(&mut ed, from);
    let Some(Overlay::Scale {
        base: shown,
        reference: None,
        factor,
        ..
    }) = sel.overlay()
    else {
        panic!("a scale overlay: {:?}", sel.overlay());
    };
    assert!(close(shown, base));
    assert_eq!(factor, Some(1.0));
    // Moving round at that distance (or not at all) scales nothing: no jump either way.
    for p in [from, base + v(0.0, 10.0), base + v(-7.0, 7.0)] {
        sel.handle(Input::Hover(at(p)), &mut ed);
        assert!(
            close(placed(&ed, &c).1, v(10.0, 6.0)),
            "still 100% at {p:?}"
        );
    }
    // Out to 15.1 (a little off: quarter steps stick): 150%.
    let out = base + v(15.1, 0.0);
    sel.handle(Input::Hover(at(out)), &mut ed);
    assert!(close(placed(&ed, &c).1, v(15.0, 9.0)), "live, at 150%");
    let shown = sel.measurement(&at(out)).unwrap();
    assert!(shown.contains("150%"), "{shown}");
    // In to 5: 50%.
    sel.handle(Input::Hover(at(base + v(0.0, 5.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(5.0, 3.0)), "in shrinks");
    sel.handle(Input::Hover(at(out)), &mut ed);
    sel.handle(Input::Click(at(out), Modifiers::default()), &mut ed);
    assert!(!sel.is_busy());
    assert!(close(placed(&ed, &c).1, v(15.0, 9.0)));
    assert!(close(placed(&ed, &c).0, v(5.0 - 7.5, 3.0 - 4.5)));
}

#[test]
fn from_on_the_base_or_off_the_canvas_100_percent_is_where_the_pointer_first_goes() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let base = v(5.0, 3.0);
    for from in [Some(base), None] {
        let mut sel = SelectTool::default();
        assert!(sel.key(ToolKey::Scale, from.map(at).as_ref(), &mut ed));
        // A little way off the base, and then 8 out: still 100%, measured from there.
        for p in [base + v(1.0, 0.0), base + v(8.0, 0.0)] {
            sel.handle(Input::Hover(at(p)), &mut ed);
            assert!(close(placed(&ed, &c).1, v(10.0, 6.0)), "no jump at {p:?}");
        }
        // Twice as far: 200%.
        sel.handle(Input::Hover(at(base + v(16.0, 0.0))), &mut ed);
        assert!(close(placed(&ed, &c).1, v(20.0, 12.0)));
        assert!(sel.cancel(&mut ed));
    }
}

#[test]
fn a_new_base_starts_again_from_100_percent() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(15.0, 3.0));
    sel.handle(Input::Hover(at(v(25.0, 3.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(20.0, 12.0)), "200%");
    sel.key(ToolKey::B, None, &mut ed);
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    // From the new base: 100% where the pointer first goes, so nothing jumps.
    sel.handle(Input::Hover(at(v(30.0, 0.0))), &mut ed);
    assert!(
        close(placed(&ed, &c).1, v(10.0, 6.0)),
        "{:?}",
        placed(&ed, &c)
    );
    sel.handle(Input::Hover(at(v(15.0, 0.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(5.0, 3.0)), "half way in: 50%");
}

#[test]
fn b_picks_the_base_point_that_stays_put() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    assert!(sel.key(ToolKey::B, None, &mut ed));
    assert!(sel.hint().contains("base point"), "{}", sel.hint());
    assert_eq!(
        sel.fields(),
        &[] as &[&str],
        "no typing while a point is picked"
    );
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    assert!(sel.is_busy(), "still scaling, from the new base");
    typed(&mut sel, &mut ed, 0.5);
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0)), "the base stays put: {lo:?}");
    assert!(close(size, v(5.0, 3.0)), "{size:?}");
}

#[test]
fn r_scales_by_reference_to_a_new_length() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    assert!(sel.key(ToolKey::B, None, &mut ed));
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    // R: the bottom side's ends, a known 10.
    assert!(sel.key(ToolKey::R, None, &mut ed));
    assert!(sel.hint().contains("first end"), "{}", sel.hint());
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    sel.handle(Input::Hover(at(v(10.0, 0.0))), &mut ed);
    assert!(
        matches!(sel.overlay(), Some(Overlay::Scale { reference: Some((a, b)), factor: None, .. })
            if close(a, v(0.0, 0.0)) && close(b, v(10.0, 0.0))),
        "the reference follows the pointer while its second end is picked"
    );
    sel.handle(
        Input::Click(at(v(10.0, 0.0)), Modifiers::default()),
        &mut ed,
    );
    assert_eq!(sel.fields(), &["Length"]);
    // The pointer: the new length is its distance from the reference's first point.
    sel.handle(Input::Hover(at(v(0.0, 15.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(15.0, 9.0)));
    // Typed: the bottom becomes 25.
    typed(&mut sel, &mut ed, 25.0);
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0)));
    assert!(close(size, v(25.0, 15.0)), "{size:?}");
}

#[test]
fn esc_puts_it_back() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(10.0, 3.0));
    sel.handle(Input::Hover(at(v(20.0, 3.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(30.0, 18.0)), "scaled live");
    assert!(sel.cancel(&mut ed));
    assert!(!sel.is_busy());
    assert!(close(placed(&ed, &c).1, v(10.0, 6.0)));
    assert!(close(placed(&ed, &c).0, v(0.0, 0.0)));
    assert!(sel.overlay().is_none());
}

#[test]
fn dimensions_hold_their_sizes_unless_alt_scales_them_too() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    ed.doc.begin();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: c[0],
            b: c[1],
            value: 10.0,
        })
        .unwrap();
    ed.commit("Width");
    let from = v(10.0, 3.0);
    let out = v(15.0, 3.0);
    // Plain: the width holds at 10, the height doubles.
    let mut sel = start(&mut ed, from);
    sel.handle(Input::Hover(at(out)), &mut ed);
    sel.handle(Input::Click(at(out), Modifiers::default()), &mut ed);
    assert!(close(placed(&ed, &c).1, v(10.0, 12.0)));
    assert_eq!(ed.doc.constraint(width).unwrap().value(), Some(10.0));
    ed.undo();
    // Alt held: the dimension doubles with it.
    let mut sel = start(&mut ed, from);
    let mut alt = at(out);
    alt.alt = true;
    sel.handle(Input::Hover(alt), &mut ed);
    assert!(sel.measurement(&alt).unwrap().contains("dimensions too"));
    sel.handle(Input::Click(alt, Modifiers::default()), &mut ed);
    assert!(close(placed(&ed, &c).1, v(20.0, 12.0)));
    assert_eq!(ed.doc.constraint(width).unwrap().value(), Some(20.0));
}

#[test]
fn nothing_picked_says_so_and_nothing_starts() {
    let mut ed = Editor::default();
    rectangle(&mut ed);
    ed.selection.clear();
    let mut sel = SelectTool::default();
    sel.key(ToolKey::Scale, Some(&at(v(0.0, 0.0))), &mut ed);
    assert!(!sel.is_busy());
    assert!(ed.out.notice.take().unwrap().contains("Pick"));
}

#[test]
fn r_and_g_dont_start_a_turn_or_a_move_mid_scale() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(5.0, 3.0));
    assert!(sel.key(ToolKey::G, Some(&at(v(5.0, 3.0))), &mut ed));
    assert!(sel.spin.is_none() && sel.grab.is_none());
    typed(&mut sel, &mut ed, 3.0);
    assert!(close(placed(&ed, &c).1, v(30.0, 18.0)));
}

#[test]
fn a_lone_line_and_standalone_points_scale_too() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    let lone = ed.doc.add_point(v(5.0, 4.0));
    ed.commit("Line and point");
    // The line alone: it doubles about its middle.
    ed.selection = [line].into();
    let mut sel = start(&mut ed, v(5.0, 0.0));
    typed(&mut sel, &mut ed, 2.0);
    assert!(close(ed.doc.point(a).unwrap(), v(-5.0, 0.0)));
    assert!(close(ed.doc.point(b).unwrap(), v(15.0, 0.0)));
    ed.undo();
    // With a standalone point: it goes with it (about the middle of both, (5, 2)).
    ed.selection = [line, lone].into();
    let mut sel = start(&mut ed, v(5.0, 0.0));
    typed(&mut sel, &mut ed, 2.0);
    assert!(close(ed.doc.point(lone).unwrap(), v(5.0, 6.0)));
    assert!(close(ed.doc.point(a).unwrap(), v(-5.0, -2.0)));
    // A point alone has no size: refused, saying why.
    ed.selection = [lone].into();
    let mut sel = SelectTool::default();
    sel.key(ToolKey::Scale, None, &mut ed);
    assert!(!sel.is_busy());
    assert!(ed.out.notice.take().unwrap().contains("point"));
}

#[test]
fn locked_geometry_is_refused_saying_so() {
    let mut ed = Editor::default();
    let (_, l) = rectangle(&mut ed);
    let layer = ed.add_layer("Locked");
    ed.doc.begin();
    for id in l {
        ed.doc.set_entity_layer(id, layer).unwrap();
    }
    let mut locked = ed.doc.layer(layer).unwrap().clone();
    locked.locked = true;
    ed.doc.set_layer(layer, locked);
    ed.commit("Lock");
    ed.sync();
    ed.selection = l.into_iter().collect();
    let mut sel = SelectTool::default();
    sel.key(ToolKey::Scale, None, &mut ed);
    assert!(!sel.is_busy());
    assert!(ed.out.notice.take().unwrap().contains("locked"));
}

#[test]
fn b_after_a_reference_keeps_it() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.key(ToolKey::R, None, &mut ed);
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    sel.handle(
        Input::Click(at(v(10.0, 0.0)), Modifiers::default()),
        &mut ed,
    );
    // B, then the lower left corner as the base: still by reference, a length of 25.
    sel.key(ToolKey::B, None, &mut ed);
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    assert_eq!(sel.fields(), &["Length"]);
    typed(&mut sel, &mut ed, 25.0);
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0)));
    assert!(close(size, v(25.0, 15.0)), "{size:?}");
}

#[test]
fn a_typed_zero_or_less_is_refused_and_the_scale_goes_on() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    for bad in [0.0, -2.0] {
        typed(&mut sel, &mut ed, bad);
        assert!(sel.is_busy(), "still scaling after {bad}");
        assert!(ed.out.notice.take().unwrap().contains("above 0"));
        assert!(close(placed(&ed, &c).1, v(10.0, 6.0)));
    }
    typed(&mut sel, &mut ed, 3.0);
    assert!(!sel.is_busy());
    assert!(close(placed(&ed, &c).1, v(30.0, 18.0)));
}

#[test]
fn alt_with_a_typed_factor_scales_the_dimensions_too() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    ed.doc.begin();
    let width = ed
        .doc
        .add_constraint(Constraint::Distance {
            a: c[0],
            b: c[1],
            value: 10.0,
        })
        .unwrap();
    ed.commit("Width");
    // No pointer move with Alt: Enter with Alt held.
    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.set_typed([Some(2.0), None]);
    let mut alt = at(v(30.0, 30.0));
    alt.alt = true;
    sel.commit_typed(&alt, &mut ed);
    assert!(close(placed(&ed, &c).1, v(20.0, 12.0)));
    assert_eq!(ed.doc.constraint(width).unwrap().value(), Some(20.0));
}

/// The rectangle with its width linked to the variable `W` (10 mm) and its height to `H`
/// (6 mm), and an unrelated variable: the corners, and the two dimensions.
fn linked_rectangle(ed: &mut Editor) -> ([EntityId; 4], [drift_core::ConstraintId; 2]) {
    let (c, _) = rectangle(ed);
    for (name, value) in [("W", "10"), ("H", "6"), ("Other", "3")] {
        ed.add_variable(name, value, drift_core::Kind::Length)
            .unwrap();
    }
    ed.doc.begin();
    let dims = [(c[0], c[1], 10.0), (c[1], c[2], 6.0)]
        .map(|(a, b, value)| Constraint::Distance { a, b, value })
        .map(|d| ed.doc.add_constraint(d).unwrap());
    ed.commit("Dimensions");
    for (d, name) in dims.iter().zip(["W", "H"]) {
        ed.set_dimension_text(*d, name).unwrap();
    }
    (c, dims)
}

/// Every dimension linked to an expression has the value it works out to.
fn expressions_agree(ed: &Editor) -> bool {
    let eval = drift_core::params::evaluate(&ed.doc);
    eval.dimensions
        .iter()
        .all(|(id, v)| ed.doc.constraint(*id).unwrap().value() == v.clone().ok())
}

/// A dimension that Alt scales is no longer what its expression says: it becomes a plain
/// value, in the scale's own undo step, so nothing puts the old size back later.
#[test]
fn a_dimension_alt_scales_lets_go_of_its_expression() {
    let mut ed = Editor::default();
    let (c, dims) = linked_rectangle(&mut ed);
    let read = |ed: &Editor| {
        dims.map(|d| {
            let value = ed.doc.constraint(d).unwrap().value().unwrap();
            (value, ed.doc.expression(d).map(str::to_owned))
        })
    };
    let linked = [(10.0, Some("W".into())), (6.0, Some("H".into()))];
    assert_eq!(read(&ed), linked);
    let before = placed(&ed, &c);

    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.set_typed([Some(2.0), None]);
    let mut alt = at(v(30.0, 30.0));
    alt.alt = true;
    sel.commit_typed(&alt, &mut ed);
    let scaled = [(20.0, None), (12.0, None)];
    assert_eq!(read(&ed), scaled);
    assert!(expressions_agree(&ed));
    let after = placed(&ed, &c);
    assert!(close(after.1, v(20.0, 12.0)));

    // One undo gives both back, and redo takes both again.
    ed.undo();
    assert_eq!(read(&ed), linked);
    assert_eq!(placed(&ed, &c), before);
    ed.redo();
    assert_eq!(read(&ed), scaled);

    // Saved and opened again, it is the same.
    let text = drift_io::save(&ed.doc, &Default::default());
    let mut again = Editor::new(drift_io::load(&text).unwrap().0);
    assert_eq!(drift_io::save(&again.doc, &Default::default()), text);
    assert_eq!(read(&again), scaled);
    assert_eq!(placed(&again, &c), after);

    // Another variable, or the one it was linked to, moves nothing now.
    for ed in [&mut ed, &mut again] {
        for name in ["Other", "W"] {
            let id = ed.doc.variable_named(name).unwrap();
            ed.set_variable(id, "7").unwrap();
            assert_eq!(read(ed), scaled, "{name}");
            let (lo, size) = placed(ed, &c);
            assert!(close(lo, after.0) && close(size, after.1), "{name}");
        }
    }
}

/// Stretched one way with its dimensions, only the ones that way change: the rest keep
/// their expressions, and still follow them.
#[test]
fn a_dimension_the_stretch_leaves_alone_keeps_its_expression() {
    let mut ed = Editor::default();
    let (c, [width, height]) = linked_rectangle(&mut ed);
    let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
    ed.doc.begin();
    let by = v(1.7, 1.0);
    assert!(ed.scale_geometry(&ids, &c.into(), v(0.3, 0.7), by, true, &[]));
    ed.commit("Scale");
    assert_eq!(ed.doc.expression(width), None);
    assert_eq!(ed.doc.expression(height), Some("H"));
    assert_eq!(ed.doc.constraint(height).unwrap().value(), Some(6.0));
    assert!(expressions_agree(&ed));
    assert!(close(placed(&ed, &c).1, v(17.0, 6.0)));

    let h = ed.doc.variable_named("H").unwrap();
    ed.set_variable(h, "8").unwrap();
    assert!(close(placed(&ed, &c).1, v(17.0, 8.0)));
}

#[test]
fn what_is_placed_is_what_was_shown_when_constraints_stop_it() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    // The width and the height driven, so nothing can scale: it stays at 100%.
    ed.doc.begin();
    for (a, b, value) in [(c[0], c[1], 10.0), (c[1], c[2], 6.0)] {
        ed.doc
            .add_constraint(Constraint::Distance { a, b, value })
            .unwrap();
    }
    ed.commit("Sizes");
    let mut sel = start(&mut ed, v(30.0, 30.0));
    typed(&mut sel, &mut ed, 2.0);
    assert!(!sel.is_busy());
    assert!(
        close(placed(&ed, &c).1, v(10.0, 6.0)),
        "{:?}",
        placed(&ed, &c)
    );
    assert!(ed.out.notice.is_some(), "it says why");
}

/// By reference the end picked second is the grip: picking it changes nothing (100%), and the
/// pointer then drags it out from the base, as a handle is dragged, however short the
/// reference is (#719).
#[test]
fn by_reference_the_end_picked_is_dragged_from_100_percent() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let base = v(5.0, 3.0);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    assert!(sel.key(ToolKey::R, None, &mut ed));
    // A short reference: 1 long, its second end at the box's lower right corner.
    let (a, b) = (v(9.0, 0.0), v(10.0, 0.0));
    sel.handle(Input::Click(at(a), Modifiers::default()), &mut ed);
    sel.handle(Input::Hover(at(b)), &mut ed);
    sel.handle(Input::Click(at(b), Modifiers::default()), &mut ed);
    assert!(
        close(placed(&ed, &c).1, v(10.0, 6.0)) && close(placed(&ed, &c).0, v(0.0, 0.0)),
        "no jump when the second end is picked: {:?}",
        placed(&ed, &c)
    );
    // Not moving, or moving a hair: still 100%.
    for p in [b, b + v(0.05, 0.0)] {
        sel.handle(Input::Hover(at(p)), &mut ed);
        assert!(
            close(placed(&ed, &c).1, v(10.0, 6.0)),
            "still 100% at {p:?}"
        );
    }
    assert!(sel.hint().contains("Drag the end"), "{}", sel.hint());
    // Dragged out half as far again from the base: 150% (not 15 times the short reference).
    let out = base + (b - base) * 1.5;
    sel.handle(Input::Hover(at(out)), &mut ed);
    assert!(
        close(placed(&ed, &c).1, v(15.0, 9.0)),
        "{:?}",
        placed(&ed, &c)
    );
    assert!(
        close(placed(&ed, &c).0, base - v(7.5, 4.5)),
        "the base stays put: {:?}",
        placed(&ed, &c)
    );
    let shown = sel.measurement(&at(out)).unwrap();
    assert!(shown.contains("150%") && shown.contains('→'), "{shown}");
    // The reference shown at the length it comes to (1.5), where it goes.
    assert!(
        matches!(sel.overlay(), Some(Overlay::Scale { reference: Some((from, to)), .. })
            if close(from, base + (a - base) * 1.5) && close(to, out)),
        "{:?}",
        sel.overlay()
    );
    // In towards the base shrinks: half way, 50%.
    sel.handle(Input::Hover(at(base + (b - base) * 0.5)), &mut ed);
    assert!(close(placed(&ed, &c).1, v(5.0, 3.0)), "half: 50%");
    // A click places it.
    sel.handle(Input::Hover(at(out)), &mut ed);
    sel.handle(Input::Click(at(out), Modifiers::default()), &mut ed);
    assert!(!sel.is_busy());
    assert!(close(placed(&ed, &c).1, v(15.0, 9.0)));
}

#[test]
fn by_reference_a_typed_length_is_over_the_known_one_about_the_base() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.key(ToolKey::R, None, &mut ed);
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    sel.handle(
        Input::Click(at(v(10.0, 0.0)), Modifiers::default()),
        &mut ed,
    );
    // The pointer somewhere else meanwhile: what is typed is what counts.
    sel.handle(Input::Hover(at(v(3.0, 4.0))), &mut ed);
    typed(&mut sel, &mut ed, 25.0);
    assert!(!sel.is_busy());
    let (lo, size) = placed(&ed, &c);
    assert!(close(size, v(25.0, 15.0)), "{size:?}");
    assert!(
        close(lo, v(5.0 - 12.5, 3.0 - 7.5)),
        "about the middle: {lo:?}"
    );
}

/// B after a reference: the new base stays put; from it, 100% is where the pointer first
/// moves out to (no jump), and a typed length is still the reference's new length.
#[test]
fn a_new_base_after_a_reference_starts_again_from_100_percent() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.key(ToolKey::R, None, &mut ed);
    // The right side, a known 6.
    sel.handle(
        Input::Click(at(v(10.0, 0.0)), Modifiers::default()),
        &mut ed,
    );
    sel.handle(
        Input::Click(at(v(10.0, 6.0)), Modifiers::default()),
        &mut ed,
    );
    sel.key(ToolKey::B, None, &mut ed);
    assert!(
        matches!(sel.overlay(), Some(Overlay::Scale { reference: Some((a, b)), factor: None, .. })
            if close(a, v(10.0, 0.0)) && close(b, v(10.0, 6.0))),
        "the reference shows while the base is picked: {:?}",
        sel.overlay()
    );
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    // Out to (10, 9): 100% there, nothing jumps; twice as far, 200%.
    sel.handle(Input::Hover(at(v(10.0, 9.0))), &mut ed);
    assert!(
        close(placed(&ed, &c).1, v(10.0, 6.0)),
        "{:?}",
        placed(&ed, &c)
    );
    sel.handle(Input::Hover(at(v(20.0, 18.0))), &mut ed);
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0)), "{lo:?}");
    assert!(close(size, v(20.0, 12.0)), "{size:?}");
    // Typed: the side becomes 9 (150%), about the new base.
    typed(&mut sel, &mut ed, 9.0);
    assert!(!sel.is_busy());
    let (lo, size) = placed(&ed, &c);
    assert!(
        close(lo, v(0.0, 0.0)) && close(size, v(15.0, 9.0)),
        "{size:?}"
    );
}

/// After B, the pointer is on the new base: small moves round it don't make the 100% distance
/// (every later move would then be a big step); it is set once the pointer is a quarter of the
/// part's size out, and the scale grows smoothly from there.
#[test]
fn after_b_scale_grows_smoothly_not_from_a_hair_off_the_base() {
    let mut ed = Editor::default();
    let (c, _) = rectangle(&mut ed);
    let mut sel = start(&mut ed, v(30.0, 30.0));
    sel.key(ToolKey::B, None, &mut ed);
    sel.handle(Input::Click(at(v(0.0, 0.0)), Modifiers::default()), &mut ed);
    // A hair off the base, then a little more: nothing scales yet.
    for p in [v(1.0, 0.0), v(2.2, 0.0)] {
        sel.handle(Input::Hover(at(p)), &mut ed);
        assert!(
            close(placed(&ed, &c).1, v(10.0, 6.0)),
            "nothing yet at {p:?}"
        );
    }
    // A quarter of the part's width and more out (10 wide: past 2.5): that is 100%.
    sel.handle(Input::Hover(at(v(4.0, 0.0))), &mut ed);
    assert!(close(placed(&ed, &c).1, v(10.0, 6.0)));
    // Twice as far: 200%, not the 400% a 2.2 start would have given.
    sel.handle(Input::Hover(at(v(8.0, 0.0))), &mut ed);
    let (lo, size) = placed(&ed, &c);
    assert!(close(lo, v(0.0, 0.0)), "the base stays put: {lo:?}");
    assert!(close(size, v(20.0, 12.0)), "{size:?}");
}

/// An array scaled whole whose source is held by its dimensions says so, and is no step.
#[test]
fn a_held_array_says_so() {
    let mut ed = Editor::default();
    let (c, l) = rectangle(&mut ed);
    let layout = drift_core::ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: drift_core::Sizing::Spacing {
            count: 3.0.into(),
            spacing: 40.0.into(),
        },
        clear: false,
        across: None,
    };
    let draft = ed.array_draft(&l, &[], layout, Default::default());
    ed.make_array(draft).unwrap();
    ed.doc.begin();
    for (a, b, value) in [(c[0], c[1], 10.0), (c[1], c[2], 6.0)] {
        let length = Constraint::Distance { a, b, value };
        ed.doc.add_constraint(length).unwrap();
    }
    ed.commit("Dimensions");
    ed.selection.extend(l);
    let (before, depth) = (ed.doc.clone(), ed.history.undo_depth());
    let mut sel = start(&mut ed, v(30.0, 30.0));
    typed(&mut sel, &mut ed, 2.0);
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(notice.contains("held by a dimension"), "{notice}");
    assert!(ed.doc == before);
    assert_eq!(ed.history.undo_depth(), depth);
}
