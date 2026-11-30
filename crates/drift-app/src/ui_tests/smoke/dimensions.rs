//! Dimensions and the solver: dimension a line and change its value; a drag repeated ends
//! where it ended before; a drag of an under-constrained chain leaves what it doesn't hold
//! where it was (#143); Fix on a partly defined line pins only what is still free (#203).

use drift_core::{Constraint, ConstraintId};

use super::*;

fn length(h: &Harness<'_, DriftApp>, line: EntityId) -> f64 {
    let (a, b) = ends(h, line);
    at(h, a).distance(at(h, b))
}

/// Lines through `points` with the Line tool, one chain; back to Select. Returns them.
fn chain(h: &mut Harness<'_, DriftApp>, points: &[DVec2]) -> Vec<EntityId> {
    let before = ids(h);
    h.key_press(Key::L);
    h.run();
    for p in points {
        click_world(h, *p);
    }
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let new = curves(h, &added(h, &before));
    assert_eq!(new.len(), points.len() - 1, "the chain drawn");
    h.state_mut().drawing.editor.selection.clear();
    new
}

#[test]
fn smoke_dimensions_dimension_a_line_and_change_its_value() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-40.0, -30.0), DVec2::new(60.0, 40.0));
    let line = chain(&mut h, &[DVec2::new(-20.0, 0.0), DVec2::new(20.0, 0.0)])[0];
    // D, the line, a place above it, a typed value.
    h.key_press(Key::D);
    h.run();
    click_world(&mut h, DVec2::new(-10.0, 0.0));
    click_world(&mut h, DVec2::new(5.0, 15.0));
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value to type"
    );
    type_text(&mut h, "30");
    h.key_press(Key::Enter);
    h.run();
    assert!(
        (length(&h, line) - 30.0).abs() < 1e-9,
        "{}",
        length(&h, line)
    );
    save_png("drift_smoke_dimension.png", &mut h);
    // A double-click on its text with the select tool, a new value.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::S);
    h.run();
    let label = first_dimension(&h).text_rect.center();
    double_click(&mut h, label);
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "editing it again"
    );
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "45");
    h.key_press(Key::Enter);
    h.run();
    assert!(
        (length(&h, line) - 45.0).abs() < 1e-9,
        "{}",
        length(&h, line)
    );
    h.state_mut().undo();
    assert!((length(&h, line) - 30.0).abs() < 1e-9, "one undo step");
}

/// The same drag twice from the same drawing ends in the same place to the last bit, and a
/// drag of one line of a chain moves only that line's ends: the next line's far end, and a
/// line nothing links to, stay where they were (#143).
#[test]
fn smoke_dimensions_drags_are_repeatable_and_leave_the_rest() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -40.0), v(120.0, 70.0));
    let lines = chain(
        &mut h,
        &[v(0.0, 0.0), v(30.0, 12.0), v(45.0, 42.0), v(80.0, 55.0)],
    );
    let apart = chain(&mut h, &[v(90.0, -20.0), v(110.0, -5.0)])[0];
    let start = positions(&h);
    let (_, c) = ends(&h, lines[1]);
    let (_, d) = ends(&h, lines[2]);
    let (fa, fb) = ends(&h, apart);
    let kept = [c, d, fa, fb].map(|p| at(&h, p));
    let pull = |h: &mut Harness<'_, DriftApp>| {
        drag(h, v(10.0, 4.0), v(10.0, -16.0), 6);
        h.key_press(Key::Escape);
        h.run();
        positions(h)
    };
    let first = pull(&mut h);
    assert_ne!(first, start, "the drag moved something");
    assert_eq!(
        [c, d, fa, fb].map(|p| at(&h, p)),
        kept,
        "the next line's far end, the rest of the chain and the line apart stayed"
    );
    h.state_mut().undo();
    h.run();
    assert_eq!(positions(&h), start, "undone");
    let again = pull(&mut h);
    assert_eq!(again, first, "the same drag, the same result");
}

/// Fix on a level line whose length is dimensioned: accepted (it used to be refused as
/// "already implied"), it pins only the freedom left (one end; the length and the Horizontal
/// hold the other), the drawing is then fully defined, and a drag doesn't move it. Fix again
/// says it is already fully defined (#203).
#[test]
fn smoke_dimensions_fix_pins_what_is_still_free() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-40.0, -30.0), v(60.0, 40.0));
    let line = chain(&mut h, &[v(-20.0, 0.0), v(20.0, 0.0)])[0];
    let (a, b) = ends(&h, line);
    let ed = &mut h.state_mut().drawing.editor;
    assert!(
        ed.doc
            .constraints()
            .any(|(_, c)| matches!(c, Constraint::Horizontal { .. })),
        "drawn level"
    );
    ed.add_constraints("Length", &[Constraint::Distance { a, b, value: 40.0 }])
        .unwrap();
    // Pick the line, Fix.
    h.key_press(Key::S);
    h.run();
    click_world(&mut h, v(-10.0, 0.0));
    assert_eq!(
        h.state().drawing.editor.selection.len(),
        1,
        "the line picked"
    );
    let fix = h
        .state()
        .drawing
        .editor
        .relation_options()
        .into_iter()
        .find(|o| o.label == "Fix")
        .expect("Fix offered");
    h.state_mut().apply_constraint_option(&fix, false, 0.0);
    h.run();
    let ed = &h.state().drawing.editor;
    let pins: Vec<Constraint> = ed
        .doc
        .constraints()
        .filter(|(_, c)| c.is_point_fix())
        .map(|(_, c)| *c)
        .collect();
    assert!(
        matches!(pins.as_slice(), [Constraint::Fix { point, .. }] if *point == a),
        "one end pinned, nothing more: {pins:?}"
    );
    assert_eq!(ed.analysis().dof, Some(0), "fully defined");
    let before = positions(&h);
    drag(&mut h, v(-10.0, 0.0), v(0.0, 15.0), 5);
    h.key_press(Key::Escape);
    h.run();
    for ((_, was), (_, now)) in before.iter().zip(positions(&h)) {
        assert!(
            was.distance(now) < 1e-9,
            "a drag doesn't move it: {was} {now}"
        );
    }
    // Fix again: nothing left to pin.
    h.state_mut().drawing.editor.selection = [line].into();
    let err = h
        .state_mut()
        .drawing
        .editor
        .add_constraints("Fix", &fix.constraints);
    assert_eq!(
        err.unwrap_err().to_string(),
        "this line is already fully defined"
    );
    // The relations pie shows Fix on (one end pinned, the other held by the rest), and
    // choosing it takes the pin off.
    let slices = h.state().pie_slices();
    let place = slices
        .iter()
        .position(|s| s.label == "Fix")
        .expect("Fix in the pie");
    assert!(slices[place].on, "Fix shows as on");
    h.state_mut().pie_choose(place, 0.0);
    h.run();
    let ed = &h.state().drawing.editor;
    assert!(
        !ed.doc.constraints().any(|(_, c)| c.is_point_fix()),
        "the pin is off"
    );
    assert_eq!(ed.analysis().dof, Some(2), "free to move again");
}

/// #235, #247: an offset of a rectangle is one offset with one distance dimension on the
/// canvas; a new value typed into it (double-click its text) moves every side, as does a
/// drag of any side; one undo puts it back.
#[test]
fn smoke_dimensions_an_offset_has_one_dimension_for_all_its_sides() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(60.0, 50.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let before = ids(&h);
    // O, a side, the outside, 2, Enter.
    palette(&mut h, "Offset");
    assert_eq!(h.state().tool.kind(), ToolKind::Offset);
    click_world(&mut h, DVec2::new(20.0, 0.0));
    h.hover_at(screen(&h, DVec2::new(20.0, -5.0)));
    h.run();
    type_text(&mut h, "2");
    h.key_press(Key::Enter);
    h.run();
    let offsets = curves(&h, &added(&h, &before));
    assert_eq!(offsets.len(), 4, "the offset rectangle");
    // Each offset side's distance from its original (from its middle).
    let gaps = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        let doc = &h.state().drawing.editor.doc;
        offsets
            .iter()
            .map(|o| {
                let (a, b) = ends(h, *o);
                let middle = (at(h, a) + at(h, b)) * 0.5;
                sides
                    .iter()
                    .filter_map(|s| doc.shape(*s))
                    .map(|s| drift_geom::distance(&s, middle))
                    .fold(f64::INFINITY, f64::min)
            })
            .collect()
    };
    assert!(
        gaps(&h).iter().all(|g| (g - 2.0).abs() < 1e-9),
        "{:?}",
        gaps(&h)
    );
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        h.state().drawing.view.canvas_rect,
    );
    let shown = h.state().layout_dimensions(&painter, &screen_map(&h));
    assert_eq!(shown.len(), 1, "one offset dimension on the canvas");
    // A new value in it moves all four sides.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::S);
    h.run();
    assert_eq!(
        h.state().drawing.editor.doc.offsets().count(),
        1,
        "one offset"
    );
    double_click(&mut h, shown[0].text_rect.center());
    assert!(
        h.state().drawing.property_edit.is_some(),
        "editing the offset's distance"
    );
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "3");
    h.key_press(Key::Enter);
    h.run();
    assert!(
        gaps(&h).iter().all(|g| (g - 3.0).abs() < 1e-9),
        "{:?}",
        gaps(&h)
    );
    undo(&mut h);
    assert!(
        gaps(&h).iter().all(|g| (g - 2.0).abs() < 1e-9),
        "{:?}",
        gaps(&h)
    );
    // A drag of a side changes the offset, in round steps for the zoom: let go 6.3 out, it
    // lands on a whole step; every side follows and the rectangle stays; one undo puts it
    // back. With Alt, freely: every side at 6.3.
    let corner = at(&h, ends(&h, sides[0]).0);
    h.key_press(Key::Escape);
    h.run();
    let from = screen(&h, DVec2::new(20.0, -2.0));
    let to = screen(&h, DVec2::new(20.0, -6.3));
    h.event(Event::ModifiersChanged(EguiModifiers::ALT));
    drag_steps(&mut h, from, to, 6, None);
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    assert!(
        gaps(&h).iter().all(|g| (g - 6.3).abs() < 1e-9),
        "freely: {:?}",
        gaps(&h)
    );
    assert_eq!(at(&h, ends(&h, sides[0]).0), corner, "the rectangle stays");
    undo(&mut h);
    drag_steps(&mut h, from, to, 6, None);
    let tolerance = h
        .state()
        .drawing
        .view
        .last_pointer
        .as_ref()
        .unwrap()
        .tolerance;
    let step = drift_edit::tools::corners::round_step(tolerance * 1.5, true);
    let expected = (6.3 / step).round() * step;
    assert!(step >= 0.1, "a step to see at this zoom: {step}");
    assert!(
        gaps(&h).iter().all(|g| (g - expected).abs() < 1e-9),
        "{:?}, step {step}",
        gaps(&h)
    );
    assert_eq!(at(&h, ends(&h, sides[0]).0), corner, "the rectangle stays");
    undo(&mut h);
    assert!(
        gaps(&h).iter().all(|g| (g - 2.0).abs() < 1e-9),
        "{:?}",
        gaps(&h)
    );
}

/// A bare number added to a length variable is in the drawing's unit (#241): `spacing + 60`
/// typed into a dimension is 120 mm in a millimetre drawing, and `W + 2` is W plus two
/// inches in a feet-and-inches drawing. The stored expression carries the unit.
#[test]
fn smoke_dimensions_bare_numbers_in_expressions_follow_the_drawing_unit() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-40.0, -30.0), DVec2::new(60.0, 40.0));
    let line = chain(&mut h, &[DVec2::new(-20.0, 0.0), DVec2::new(20.0, 0.0)])[0];
    h.state_mut()
        .drawing
        .editor
        .add_variable("spacing", "60", drift_core::Kind::Length)
        .unwrap();
    // D, the line, a place above it, an expression typed.
    h.key_press(Key::D);
    h.run();
    click_world(&mut h, DVec2::new(-10.0, 0.0));
    click_world(&mut h, DVec2::new(5.0, 15.0));
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value to type"
    );
    type_text(&mut h, "spacing + 60");
    h.key_press(Key::Enter);
    h.run();
    assert!(
        // (Within the solver's bar: a billionth of a quarter of the sketch's size.)
        (length(&h, line) - 120.0).abs() < 1e-7,
        "{}",
        length(&h, line)
    );
    let d = first_dimension(&h).id.expect("the dimension");
    assert_eq!(
        h.state().drawing.editor.doc.expression(d),
        Some("spacing + 60 mm"),
        "unit made explicit"
    );
    h.key_press(Key::Escape);
    h.run();
    // Feet and inches: a bare number is inches.
    let ed = &mut h.state_mut().drawing.editor;
    ed.set_units(drift_core::Units::architectural());
    ed.add_variable("W", "4", drift_core::Kind::Length).unwrap();
    ed.set_dimension_text(d, "W + 2").unwrap();
    assert_eq!(ed.doc.expression(d), Some("W + 2 in"));
    h.run();
    assert!(
        (length(&h, line) - 6.0 * 25.4).abs() < 1e-7,
        "{}",
        length(&h, line)
    );
}

/// The issue's flow (#348): click a point, Shift+click another, D, click them again and a
/// place for the label, type a new value: the point picked last stays where it is, the other
/// moves the whole change. Double-clicking the label afterwards and typing again: that picks
/// the dimension, not its points, so nothing is active and its first point stays.
#[test]
fn smoke_dimensions_a_typed_distance_keeps_the_last_picked_point() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    view(&mut h, v(-20.0, -30.0), v(60.0, 30.0));
    let (p, q) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let p = ed.doc.add_point(v(0.0, 0.0));
        let q = ed.doc.add_point(v(30.0, 0.0));
        ed.commit("Points");
        (p, q)
    };
    h.run();
    let (sp, sq) = (screen(&h, v(0.0, 0.0)), screen(&h, v(30.0, 0.0)));
    click_with(&mut h, sp, EguiModifiers::NONE);
    click_with(&mut h, sq, EguiModifiers::SHIFT);
    assert_eq!(h.state().drawing.editor.active(), Some(q));
    h.key_press(Key::D);
    h.run();
    click_world(&mut h, v(0.0, 0.0));
    click_world(&mut h, v(30.0, 0.0));
    click_world(&mut h, v(15.0, 12.0));
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "its value to type"
    );
    assert_eq!(
        h.state().drawing.editor.active(),
        Some(q),
        "still active as the value is typed"
    );
    type_text(&mut h, "45");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(at(&h, q), v(30.0, 0.0), "the point picked last stays");
    assert!((at(&h, p).distance(at(&h, q)) - 45.0).abs() < 1e-9);
    assert!(
        at(&h, p).distance(v(-15.0, 0.0)) < 1e-9,
        "the other moves the whole change: {}",
        at(&h, p)
    );
    // Back to Select, a double-click on the label, a new value.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::S);
    h.run();
    let label = first_dimension(&h).text_rect.center();
    double_click(&mut h, label);
    assert!(
        h.state().drawing.dimension_edit.is_some(),
        "editing it again"
    );
    // The double-click picked the dimension, not its points: nothing is active.
    assert_eq!(h.state().drawing.editor.active(), None);
    assert!(h.state().drawing.editor.selection.is_empty());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "60");
    h.key_press(Key::Enter);
    h.run();
    // So its first point (the one the Dimension tool was clicked on first) stays.
    let p1 = v(-15.0, 0.0);
    assert!(at(&h, p).distance(p1) < 1e-9, "{}", at(&h, p));
    assert!(at(&h, q).distance(v(45.0, 0.0)) < 1e-9, "{}", at(&h, q));
}

/// A typed value eases into place, undo and redo too, and the canvas is idle once each has
/// landed; with Preferences → Animate solves off, a typed value lands in one frame (#514).
#[test]
fn smoke_dimensions_a_typed_value_eases_into_place() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-40.0, -30.0), DVec2::new(60.0, 40.0));
    let line = chain(&mut h, &[DVec2::new(-20.0, 0.0), DVec2::new(20.0, 0.0)])[0];
    h.key_press(Key::D);
    h.run();
    click_world(&mut h, DVec2::new(-10.0, 0.0));
    click_world(&mut h, DVec2::new(5.0, 15.0));
    type_text(&mut h, "30");
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::S);
    h.run();
    let before = h.state().solve_motion.started;
    // A double-click on its text, a new value: the document has it at once, the canvas
    // eases it in.
    let label = first_dimension(&h).text_rect.center();
    double_click(&mut h, label);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "45");
    h.key_press(Key::Enter);
    h.step();
    assert!((length(&h, line) - 45.0).abs() < 1e-9);
    h.run();
    assert_eq!(h.state().solve_motion.started, before + 1, "eased in");
    assert!(!h.state().solve_motion.animating(), "and over");
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert!((length(&h, line) - 30.0).abs() < 1e-9);
    assert_eq!(h.state().solve_motion.started, before + 2, "undo eases too");
    // Off: no frames between.
    h.state_mut().animate_solves = false;
    h.run();
    let label = first_dimension(&h).text_rect.center();
    double_click(&mut h, label);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "50");
    h.key_press(Key::Enter);
    h.step();
    assert!(!h.state().solve_motion.animating());
    h.run();
    assert!((length(&h, line) - 50.0).abs() < 1e-9);
    assert_eq!(h.state().solve_motion.started, before + 2);
}

/// A plate 120 x 50 drawn with the Rectangle tool, its corner at the origin fixed, its width
/// `spacing + 60` (spacing 60) and its height 50: fully defined. Returns the width and the top
/// side's ends.
fn plate(h: &mut Harness<'_, DriftApp>) -> (ConstraintId, EntityId, EntityId) {
    use drift_core::EntityKind;
    view(h, DVec2::new(-20.0, -20.0), DVec2::new(160.0, 80.0));
    let (sides, _) = rectangle(h, DVec2::new(0.0, 0.0), DVec2::new(130.0, 50.0), Fill::No);
    let ed = &mut h.state_mut().drawing.editor;
    ed.add_variable("spacing", "60", drift_core::Kind::Length)
        .unwrap();
    // The bottom and left sides, by their ends.
    let side = |ed: &drift_edit::editor::Editor, f: &dyn Fn(DVec2, DVec2) -> bool| {
        sides
            .iter()
            .find_map(|s| match ed.doc.get(*s).map(|e| e.kind) {
                Some(EntityKind::Line { a, b })
                    if f(ed.doc.point(a).unwrap(), ed.doc.point(b).unwrap()) =>
                {
                    Some((a, b))
                }
                _ => None,
            })
            .unwrap()
    };
    let (ba, bb) = side(ed, &|p, q| p.y.abs() < 0.5 && q.y.abs() < 0.5);
    let (la, lb) = side(ed, &|p, q| p.x.abs() < 0.5 && q.x.abs() < 0.5);
    let (ta, tb) = side(ed, &|p, q| {
        (p.y - 50.0).abs() < 0.5 && (q.y - 50.0).abs() < 0.5
    });
    let origin = if ed.doc.point(ba).unwrap().x.abs() < 0.5 {
        ba
    } else {
        bb
    };
    ed.add_constraints(
        "Fix",
        &[Constraint::Fix {
            point: origin,
            at: DVec2::ZERO,
        }],
    )
    .unwrap();
    let width = ed
        .add_dimension(
            Constraint::Distance {
                a: ba,
                b: bb,
                value: 130.0,
            },
            None,
        )
        .unwrap();
    ed.set_dimension_text(width, "spacing + 60").unwrap();
    ed.add_dimension(
        Constraint::Distance {
            a: la,
            b: lb,
            value: 50.0,
        },
        None,
    )
    .unwrap();
    assert_eq!(ed.analysis().dof, Some(0), "the plate is fully defined");
    h.run();
    (width, ta, tb)
}

/// A dimension that conflicts on a fully defined plate offers to swap (#244): the new one
/// drives, the one in its way turns driven and shows what it measures, the plate stays fully
/// defined, and one undo puts it all back.
#[test]
fn smoke_dimensions_conflicting_dimension_swaps_with_the_driver() {
    use eframe::egui::accesskit::Role;
    let Some(mut h) = harness() else { return };
    let (width, ..) = plate(&mut h);
    let ed = &h.state().drawing.editor;
    let depth = ed.history.undo_depth();
    let dims_before = ed
        .doc
        .constraints()
        .filter(|(_, c)| c.is_dimension())
        .count();
    // D on the top edge (off its midpoint), a place above it: the length would over-define.
    h.key_press(Key::D);
    h.run();
    click_world(&mut h, DVec2::new(30.0, 50.0));
    click_world(&mut h, DVec2::new(30.0, 65.0));
    h.run();
    assert!(
        h.state().drawing.editor.out.pending_driven.is_some(),
        "the prompt"
    );
    for label in ["Swap", "Add as reference", "Cancel"] {
        assert!(
            h.query_by_label(label).is_some(),
            "the prompt offers {label}"
        );
    }
    save_png("drift_smoke_swap_prompt.png", &mut h);
    h.get_by_role_and_label(Role::Button, "Swap").click();
    h.run();
    h.run();
    type_text(&mut h, "140");
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let ed = &h.state().drawing.editor;
    let new: Vec<_> = ed
        .doc
        .constraints()
        .filter(|(id, c)| c.is_dimension() && *id != width && !ed.doc.is_driven(*id))
        .filter(|(_, c)| matches!(c, Constraint::HorizontalDistance { .. }))
        .map(|(id, c)| (id, *c))
        .collect();
    assert_eq!(new.len(), 1, "the new length drives: {new:?}");
    assert_eq!(new[0].1.value(), Some(140.0));
    assert!(ed.doc.is_driven(width), "the width is driven now");
    assert_eq!(ed.doc.expression(width), None);
    assert!((ed.dimension_value(width).unwrap() - 140.0).abs() < 1e-6);
    assert_eq!(ed.analysis().dof, Some(0), "still fully defined");
    assert!(ed.analysis().conflicts.is_empty());
    assert_eq!(ed.history.undo_depth(), depth + 1, "one step");
    let painter = painter(&h);
    let shown = h.state().layout_dimensions(&painter, &screen_map(&h));
    let driven: Vec<_> = shown.iter().filter(|d| d.driven).collect();
    assert_eq!(driven.len(), 1);
    assert_eq!(driven[0].label.plain(), "(140)");
    // One undo: as it was.
    undo(&mut h);
    let ed = &h.state().drawing.editor;
    assert_eq!(
        ed.doc
            .constraints()
            .filter(|(_, c)| c.is_dimension())
            .count(),
        dims_before
    );
    assert!(!ed.doc.is_driven(width));
    assert_eq!(ed.doc.expression(width), Some("spacing + 60 mm"));
    assert!((ed.dimension_value(width).unwrap() - 120.0).abs() < 1e-6);
    assert_eq!(ed.analysis().dof, Some(0));
}

/// A reference dimension made driving where it would over-define offers the same swap
/// (#244): by the Ref toggle in the Relations list, and by the Driven (reference) box in the
/// inspector. It drives, the width becomes the reference, in one step.
#[test]
fn smoke_dimensions_a_reference_made_driving_swaps_with_the_driver() {
    use eframe::egui::accesskit::Role;
    let Some(mut h) = harness() else { return };
    let (width, ta, tb) = plate(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let top = ed
        .add_driven_dimension(
            Constraint::HorizontalDistance {
                a: ta,
                b: tb,
                value: 120.0,
            },
            None,
        )
        .unwrap();
    let depth = ed.history.undo_depth();
    // The top edge's ends picked: the Relations list shows the dimensions on them. The top
    // length's Ref is the one on (it is a reference).
    h.state_mut().drawing.editor.selection = [ta, tb].into_iter().collect();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let on: Vec<_> = h
        .query_all_by_role_and_label(Role::Button, "Ref")
        .filter(|n| {
            use egui_kittest::kittest::NodeT;
            n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
        })
        .collect();
    assert_eq!(on.len(), 1, "the top length's Ref is on");
    on[0].click();
    h.run();
    h.run();
    assert!(h.query_by_label("Make this dimension driving?").is_some());
    assert!(
        h.query_by_label("Add as reference").is_none(),
        "it is one already"
    );
    h.get_by_role_and_label(Role::Button, "Swap").click();
    h.run();
    h.run();
    // The value editor opens on it; left as it is, the swap is a step of its own.
    h.key_press(Key::Escape);
    h.run();
    let ed = &h.state().drawing.editor;
    assert!(!ed.doc.is_driven(top), "the top length drives");
    assert!(ed.doc.is_driven(width), "the width reports");
    assert_eq!(ed.analysis().dof, Some(0));
    assert_eq!(ed.history.undo_depth(), depth + 1);
    undo(&mut h);
    let ed = &h.state().drawing.editor;
    assert!(ed.doc.is_driven(top));
    assert!(!ed.doc.is_driven(width));
    assert_eq!(ed.doc.expression(width), Some("spacing + 60 mm"));

    // The inspector's box, with the top length picked: the same prompt.
    h.state_mut().drawing.editor.selection.clear();
    h.state_mut().drawing.selected_constraint = Some(top);
    h.run();
    h.get_by_label("Driven (reference)").click();
    h.run();
    h.run();
    assert!(h.query_by_label("Make this dimension driving?").is_some());
    h.get_by_role_and_label(Role::Button, "Swap").click();
    h.run();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let ed = &h.state().drawing.editor;
    assert!(!ed.doc.is_driven(top), "the top length drives");
    assert!(ed.doc.is_driven(width), "the width reports");
    assert_eq!(ed.analysis().dof, Some(0));
    assert_eq!(ed.history.undo_depth(), depth + 1);
}
