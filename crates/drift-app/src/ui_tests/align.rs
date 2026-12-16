//! The Align tool on the canvas (docs/quick-align-design.md, slice 2).

use drift_core::{Bounds, Constraint, DVec2, EntityId, Shape};

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A slanted wall line from (0, 0) to (200, 50), and boxes 20 × 12 round `at`, each turned by
/// its angle in degrees, related level and plumb where it is level.
fn room(h: &mut Harness<'_, DriftApp>, at: &[(DVec2, f64)]) -> (EntityId, Vec<Vec<EntityId>>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(200.0, 50.0)),
    );
    let wall = ed.doc.add_line(a, b).unwrap();
    let boxes = at
        .iter()
        .map(|&(c, degrees)| {
            let turn = DVec2::from_angle(degrees.to_radians());
            let corners = [v(-10.0, -6.0), v(10.0, -6.0), v(10.0, 6.0), v(-10.0, 6.0)]
                .map(|p| ed.doc.add_point(c + turn.rotate(p)));
            (0..4)
                .map(|i| {
                    let line = ed.doc.add_line(corners[i], corners[(i + 1) % 4]).unwrap();
                    if degrees == 0.0 {
                        let c = if i % 2 == 0 {
                            Constraint::Horizontal { line }
                        } else {
                            Constraint::Vertical { line }
                        };
                        ed.doc.add_constraint(c).unwrap();
                    }
                    line
                })
                .collect()
        })
        .collect();
    assert!(ed.commit("Room"));
    h.state_mut().drawing.view.fit_target = Some(Bounds {
        min: v(-20.0, -20.0),
        max: v(220.0, 130.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    (wall, boxes)
}

fn ends(h: &Harness<'_, DriftApp>, id: EntityId) -> [DVec2; 2] {
    match h.state().drawing.editor.doc.shape(id) {
        Some(Shape::Line { a, b }) => [a, b],
        _ => panic!("{id:?} is no line"),
    }
}

/// A place along a line, away from its middle and ends.
fn along(h: &Harness<'_, DriftApp>, id: EntityId) -> DVec2 {
    let [a, b] = ends(h, id);
    a + (b - a) * 0.3
}

fn off_wall(h: &Harness<'_, DriftApp>, id: EntityId) -> f64 {
    let u = v(200.0, 50.0).normalize();
    ends(h, id)
        .iter()
        .map(|p| u.perp_dot(*p).abs())
        .fold(0.0, f64::max)
}

fn start(h: &mut Harness<'_, DriftApp>) {
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::A);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Align);
}

fn click_line(h: &mut Harness<'_, DriftApp>, id: EntityId) {
    let at = along(h, id);
    click_world(h, at);
}

fn hover(h: &mut Harness<'_, DriftApp>, at: DVec2) {
    let at = screen(h, at);
    h.hover_at(at);
    h.run();
}

fn label(h: &Harness<'_, DriftApp>) -> Option<String> {
    let p = h.state().drawing.view.pointer?;
    h.state().tool.measurement(&p)
}

fn reference(h: &Harness<'_, DriftApp>) -> Option<[DVec2; 2]> {
    match h.state().tool.overlay() {
        Some(drift_edit::tools::Overlay::Stays { edge }) => Some(edge),
        _ => None,
    }
}

/// The note's test: a key and five clicks put three chairs and a table flush with a wall, none
/// of them in it, each still its shape; one undo takes one back.
#[test]
fn a_key_and_five_clicks_put_four_things_flush_with_a_wall() {
    let Some(mut h) = harness() else { return };
    let places = [
        (v(25.0, 60.0), 35.0),
        (v(70.0, 85.0), 0.0),
        (v(120.0, 80.0), -50.0),
        (v(170.0, 100.0), 100.0),
    ];
    let (wall, boxes) = room(&mut h, &places);
    start(&mut h);
    click_line(&mut h, wall);
    assert_eq!(reference(&h), Some([v(0.0, 0.0), v(200.0, 50.0)]));
    for sides in &boxes {
        click_line(&mut h, sides[0]);
    }
    assert_eq!(ends(&h, wall), [v(0.0, 0.0), v(200.0, 50.0)]);
    for sides in &boxes {
        assert!(off_wall(&h, sides[0]) < 1e-9);
        let far = ends(&h, sides[2])[0];
        assert!(v(200.0, 50.0).perp_dot(far) > 0.0, "not in the wall");
        let lengths = sides.iter().map(|s| {
            let [a, b] = ends(&h, *s);
            a.distance(b)
        });
        for (l, want) in lengths.zip([20.0, 12.0, 20.0, 12.0]) {
            assert!((l - want).abs() < 1e-9);
        }
    }
    save_png("drift_align_four.png", &mut h);
    let last = ends(&h, boxes[3][0]);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_ne!(ends(&h, boxes[3][0]), last);
    assert!(off_wall(&h, boxes[2][0]) < 1e-9, "the others stay");
}

#[test]
fn undo_keeps_the_reference() {
    let Some(mut h) = harness() else { return };
    let (wall, boxes) = room(&mut h, &[(v(70.0, 85.0), 20.0), (v(140.0, 90.0), 20.0)]);
    let was = ends(&h, boxes[0][0]);
    start(&mut h);
    click_line(&mut h, wall);
    click_line(&mut h, boxes[0][0]);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Align);
    assert_eq!(ends(&h, boxes[0][0]), was);
    assert!(reference(&h).is_some());
    click_line(&mut h, boxes[1][0]);
    assert!(off_wall(&h, boxes[1][0]) < 1e-9, "goes on from there");
    // The reference itself undone away goes with it.
    for _ in 0..2 {
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        h.run();
    }
    hover(&mut h, v(100.0, 110.0));
    assert_eq!(reference(&h), None);
}

/// A chair's back on the wall's line lies on it: Tab steps between the two, and stays in Align.
#[test]
fn tab_stays_in_align() {
    let Some(mut h) = harness() else { return };
    let (wall, boxes) = room(&mut h, &[(v(90.0, 85.0), 20.0)]);
    start(&mut h);
    click_line(&mut h, wall);
    click_line(&mut h, boxes[0][0]);
    h.key_press(Key::Escape);
    h.run();
    let on_both = along(&h, boxes[0][0]);
    hover(&mut h, on_both);
    let first = label(&h).expect("a label");
    assert!(
        first.starts_with("Stays") && first.contains("1 of 2"),
        "{first}"
    );
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Align);
    assert!(h.state().drawing.editor.selection.is_empty(), "no chain");
    let second = label(&h).expect("a label");
    assert!(second.contains("2 of 2"), "{second}");
    click_world(&mut h, on_both);
    let edge = reference(&h).expect("picked");
    let of = [wall, boxes[0][0]].map(|id| ends(&h, id) == edge);
    assert!(of[0] != of[1], "one or the other");
    // What it belongs to isn't offered now.
    hover(&mut h, on_both);
    assert!(!label(&h).expect("the other").contains("of 2"));
}

#[test]
fn right_click_and_esc_let_go_then_leave() {
    let Some(mut h) = harness() else { return };
    let (wall, _) = room(&mut h, &[]);
    for esc in [false, true] {
        start(&mut h);
        click_line(&mut h, wall);
        let away = |h: &mut Harness<'_, DriftApp>| {
            if esc {
                h.key_press(Key::Escape);
            } else {
                let at = screen(h, v(100.0, 100.0));
                h.hover_at(at);
                h.run();
                for pressed in [true, false] {
                    h.event(Event::PointerButton {
                        pos: at,
                        button: PointerButton::Secondary,
                        pressed,
                        modifiers: EguiModifiers::NONE,
                    });
                    h.run();
                }
            }
            h.run();
        };
        away(&mut h);
        assert_eq!(h.state().tool.kind(), ToolKind::Align);
        assert_eq!(reference(&h), None);
        away(&mut h);
        assert_eq!(h.state().tool.kind(), ToolKind::Select, "esc: {esc}");
    }
    // Enter leaves at once.
    start(&mut h);
    click_line(&mut h, wall);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
}

/// What was picked stays lit in the tool, the whole of what a click would move lights up, and
/// so does the whole of what it lines up with, as the one that stays.
#[test]
fn what_moves_and_what_stays_are_lit() {
    use drift_core::Emphasis;
    let Some(mut h) = harness() else { return };
    let places = [(v(60.0, 85.0), 20.0), (v(150.0, 95.0), -15.0)];
    let (_, boxes) = room(&mut h, &places);
    let lit = |h: &Harness<'_, DriftApp>, how: Emphasis, ids: &[EntityId]| {
        let ed = &h.state().drawing.editor;
        let items = h.state().tool.editor_preview(ed);
        ids.iter().all(|id| {
            let shape = ed.doc.shape(*id).unwrap();
            items.iter().any(|i| i.emphasis == how && i.shape == shape)
        })
    };
    let (chair, table) = (&boxes[0], &boxes[1]);
    h.state_mut().drawing.editor.selection = chair.iter().copied().collect();
    h.run();
    start(&mut h);
    hover(&mut h, v(110.0, 120.0));
    assert!(lit(&h, Emphasis::Selected, chair), "still lit");
    save_png("drift_align_lit_picked.png", &mut h);
    let at = along(&h, table[0]);
    hover(&mut h, at);
    assert!(lit(&h, Emphasis::Hovered, table), "what would stay");
    assert!(lit(&h, Emphasis::Active, &table[..1]), "by this edge");
    click_line(&mut h, table[0]);
    hover(&mut h, v(110.0, 120.0));
    assert!(lit(&h, Emphasis::Hovered, table) && lit(&h, Emphasis::Selected, chair));
    save_png("drift_align_lit_stays.png", &mut h);
    let at = along(&h, chair[2]);
    hover(&mut h, at);
    save_png("drift_align_lit_both.png", &mut h);
    click_line(&mut h, chair[2]);
    assert!(lit(&h, Emphasis::Selected, chair), "where it went");
    // One that wasn't picked lights up as it is pointed at.
    h.key_press(Key::Escape);
    h.run();
    click_line(&mut h, chair[0]);
    let at = along(&h, table[1]);
    hover(&mut h, at);
    assert!(lit(&h, Emphasis::Selected, table) && lit(&h, Emphasis::Hovered, chair));
}

#[test]
fn starting_clears_the_pick() {
    let Some(mut h) = harness() else { return };
    let (wall, boxes) = room(&mut h, &[(v(70.0, 85.0), 20.0), (v(140.0, 90.0), 20.0)]);
    h.state_mut().drawing.editor.selection = boxes.concat().into_iter().collect();
    h.run();
    let other = ends(&h, boxes[1][0]);
    start(&mut h);
    click_line(&mut h, wall);
    click_line(&mut h, boxes[0][0]);
    assert!(off_wall(&h, boxes[0][0]) < 1e-9);
    assert_eq!(ends(&h, boxes[1][0]), other, "only the one clicked");
}

/// The label says what would happen; P and Space change it, and a click does just that.
#[test]
fn the_label_and_the_ghost_say_what_a_click_does() {
    let Some(mut h) = harness() else { return };
    let (wall, boxes) = room(&mut h, &[(v(90.0, 85.0), 20.0)]);
    start(&mut h);
    let on_wall = along(&h, wall);
    hover(&mut h, on_wall);
    assert_eq!(label(&h).as_deref(), Some("Stays"));
    click_line(&mut h, wall);
    let side = boxes[0][0];
    let at = along(&h, side);
    hover(&mut h, at);
    assert_eq!(label(&h).as_deref(), Some("Shape moves · Flush"));
    let ghost = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        h.state()
            .tool
            .editor_preview(ed)
            .iter()
            .filter(|i| i.emphasis == drift_core::Emphasis::Preview)
            .fold(Bounds::EMPTY, |b, i| b.union(i.shape.bounds()))
    };
    let body = |h: &Harness<'_, DriftApp>| {
        boxes[0]
            .iter()
            .map(|s| h.state().drawing.editor.doc.shape(*s).unwrap().bounds())
            .reduce(Bounds::union)
            .unwrap()
    };
    save_png("drift_align_ghost.png", &mut h);
    for (key, parallel, above) in [(None, false, true), (Some(Key::Space), false, false)] {
        hover(&mut h, at);
        if let Some(key) = key {
            h.key_press(key);
            h.run();
        }
        let shown = ghost(&h);
        click_world(&mut h, at);
        let now = body(&h);
        assert!(shown.min.distance(now.min) < 1e-9 && shown.max.distance(now.max) < 1e-9);
        assert_eq!(v(200.0, 50.0).perp_dot(now.center()) > 0.0, above);
        assert!(parallel || off_wall(&h, side) < 1e-9);
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        h.run();
    }
    h.key_press(Key::P);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Align, "not the pen");
    hover(&mut h, at);
    assert_eq!(label(&h).as_deref(), Some("Shape moves · Parallel"));
    let was = body(&h).center();
    click_world(&mut h, at);
    assert!(body(&h).center().distance(was) < 1e-9);
    let [a, b] = ends(&h, side);
    assert!((b - a).perp_dot(v(200.0, 50.0)).abs() < 1e-6);
}

/// A refused target says why, in the label before the click and the status bar after it.
#[test]
fn a_refused_target_says_why_and_stays() {
    let Some(mut h) = harness() else { return };
    let (wall, boxes) = room(&mut h, &[(v(90.0, 85.0), 0.0)]);
    let side = boxes[0][0];
    let was = ends(&h, side);
    let ed = &mut h.state_mut().drawing.editor;
    let Some(drift_core::EntityKind::Line { a, .. }) = ed.doc.get(side).map(|e| e.kind) else {
        panic!()
    };
    ed.add_constraints(
        "Fix",
        &[Constraint::Fix {
            point: a,
            at: was[0],
        }],
    )
    .unwrap();
    h.run();
    start(&mut h);
    click_line(&mut h, wall);
    click_line(&mut h, side);
    assert_eq!(ends(&h, side), was);
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(status.as_deref(), Some("Can't align: held by Fix"));
    // One side alone can't turn: said on hovering.
    h.state_mut().tool.align_ask().unwrap().side = true;
    let at = along(&h, side);
    hover(&mut h, at);
    assert_eq!(label(&h).as_deref(), Some("Not parallel: use Whole"));
}
