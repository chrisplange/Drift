//! Grid lines: drawn and named by the tool, their bubbles dragged, made from drawn lines, and
//! a whole grid from its window.

use drift_core::{Annotation, AnnotationId, EntityId, LineKind};
use egui_kittest::kittest::NodeT;

use super::*;
use crate::commands::Command;
use crate::notes::Mark;

/// The grid lines, in the order made.
fn grids(h: &Harness<'_, DriftApp>) -> Vec<(AnnotationId, Annotation)> {
    let doc = &h.state().drawing.editor.doc;
    doc.annotations()
        .filter(|(_, a)| matches!(a, Annotation::Grid { .. }))
        .map(|(id, a)| (id, a.clone()))
        .collect()
}

fn names(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let name = |(_, a)| match a {
        Annotation::Grid { name, .. } => name,
        _ => panic!("grid lines alone"),
    };
    grids(h).into_iter().map(name).collect()
}

fn shift(h: &Harness<'_, DriftApp>, k: usize) -> [f64; 2] {
    match grids(h)[k].1 {
        Annotation::Grid { shift, .. } => shift,
        _ => panic!("grid lines alone"),
    }
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// The middle of a grid line's first bubble, on screen.
fn bubble(h: &Harness<'_, DriftApp>, id: AnnotationId) -> Pos2 {
    let painter = h.ctx.layer_painter(egui::LayerId::background());
    let layouts = h.state().layout_notes(&painter, &screen_map(h));
    let l = layouts.iter().find(|l| l.id == id).expect("laid out");
    let text = l.marks.iter().find_map(|m| match m {
        Mark::Text(t, _) => Some(t.rect.center()),
        _ => None,
    });
    text.expect("a name")
}

fn drag_by(h: &mut Harness<'_, DriftApp>, from: Pos2, by: egui::Vec2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(from + by * (k as f32 / 4.0));
        h.run();
    }
    button(h, from + by, false);
    h.run();
}

/// Two upright grid lines drawn with the tool, 40 apart.
fn two_drawn() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    h.state_mut().switch_tool(ToolKind::Grid);
    h.run();
    for x in [-20.0, 20.0] {
        click_world(&mut h, DVec2::new(x, -30.0));
        click_world(&mut h, DVec2::new(x, 30.0));
    }
    Some(h)
}

#[test]
fn the_grid_tool_names_the_second_line_b() {
    let Some(mut h) = two_drawn() else { return };
    assert_eq!(names(&h), ["A", "B"]);
    assert_eq!(depth(&h), 2, "an undo step each");
    let ed = &h.state().drawing.editor;
    let (id, second) = grids(&h).remove(1);
    let Annotation::Grid { line, heads, .. } = second else {
        panic!("grid lines alone")
    };
    assert_eq!(heads, [false, true], "a bubble where it was clicked last");
    assert_eq!(ed.doc.get(line).unwrap().style, LineKind::Center);
    assert_eq!(ed.selected_annotation, Some(id), "it is picked");
    // Across them, the other set starts.
    click_world(&mut h, DVec2::new(-40.0, 0.0));
    click_world(&mut h, DVec2::new(40.0, 0.0));
    assert_eq!(names(&h), ["A", "B", "1"]);
    // Its name is typed in the Inspector, and the next goes on from it.
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.accesskit_node().value().as_deref() == Some("1"))
        .expect("the name's field");
    field.focus();
    h.run();
    h.event(Event::Text("0".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    click_world(&mut h, DVec2::new(-40.0, 10.0));
    click_world(&mut h, DVec2::new(40.0, 10.0));
    assert_eq!(names(&h), ["A", "B", "10", "11"]);
}

#[test]
fn a_bubble_dragged_sideways_takes_an_elbow() {
    let Some(mut h) = two_drawn() else { return };
    h.state_mut().switch_tool(ToolKind::Select);
    h.run();
    let (id, _) = grids(&h).remove(0);
    let steps = depth(&h);
    let before = bubble(&h, id);
    drag_by(&mut h, before, egui::vec2(-40.0, 25.0));
    assert_eq!(depth(&h), steps + 1, "one undo step");
    let [start, end] = shift(&h, 0);
    assert_eq!(start, 0.0);
    assert!(end > 1.5, "to the left of a line going up: {end}");
    assert!(
        (end * 2.0).fract().abs() < 1e-9,
        "in half millimetres: {end}"
    );
    let after = bubble(&h, id);
    assert!(
        (after.x - before.x + 40.0).abs() < 2.0,
        "{before:?} {after:?}"
    );
    // Back near the line, it goes on it again.
    drag_by(&mut h, after, egui::vec2(39.0, 0.0));
    assert_eq!(shift(&h, 0), [0.0, 0.0]);
    // The line didn't move.
    h.state_mut().undo();
    h.state_mut().undo();
    assert_eq!(depth(&h), steps);
}

#[test]
fn picked_lines_are_made_grid_lines_and_back() {
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let lines: Vec<EntityId> = [20.0, -20.0]
        .map(|x| {
            let (p, q) = (
                ed.doc.add_point(DVec2::new(x, -30.0)),
                ed.doc.add_point(DVec2::new(x, 30.0)),
            );
            ed.doc.add_line(p, q).unwrap()
        })
        .into();
    ed.commit("Lines");
    ed.selection = lines.iter().copied().collect();
    h.run();
    assert!(
        h.query_by_label_contains("grid line").is_none(),
        "not on show for any line picked"
    );
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::MakeGridLines);
    h.run();
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(status.as_deref(), Some("Made 2 grid lines"));
    assert_eq!(names(&h), ["A", "B"]);
    assert!(
        matches!(grids(&h)[0].1, Annotation::Grid { line, .. } if line == lines[1]),
        "left to right"
    );
    // One line picked shows its grid line, and can be let go.
    h.state_mut().drawing.editor.selection = [lines[0]].into();
    h.run();
    h.get_by_label("Not a grid line").click();
    h.run();
    assert_eq!(names(&h), ["A"]);
    assert!(h.state().drawing.editor.doc.contains(lines[0]));
}

/// Annotate → Make grid lines, greyed until a line that could be one is picked.
#[test]
fn make_grid_lines_waits_for_a_plain_line() {
    use crate::commands::When;
    let Some(mut h) = two_drawn() else { return };
    h.state_mut().switch_tool(ToolKind::Select);
    let ed = &mut h.state_mut().drawing.editor;
    let grid = ed.doc.annotations().find_map(|(_, a)| match a {
        Annotation::Grid { line, .. } => Some(*line),
        _ => None,
    });
    ed.doc.begin();
    let [a, b, c] = [0.0, 10.0, 20.0].map(|x| ed.doc.add_point(DVec2::new(x, 0.0)));
    let line = ed.doc.add_line(a, b).unwrap();
    let circle = ed.doc.add_circle(c, 5.0).unwrap();
    ed.commit("Line and circle");
    let holds = |h: &mut Harness<'_, DriftApp>, picked: &[EntityId]| {
        h.state_mut().drawing.editor.selection = picked.iter().copied().collect();
        When::LinesForGrid.holds(h.state_mut())
    };
    assert!(!holds(&mut h, &[]));
    assert!(!holds(&mut h, &[circle]));
    assert!(!holds(&mut h, &[grid.expect("a grid line")]));
    assert!(holds(&mut h, &[line, circle]));
    // In the Annotate menu, for the line that could be one.
    h.run();
    h.get_by_label("Annotate").click();
    h.run();
    h.get_by_label("Make grid lines").click();
    h.run();
    assert_eq!(grids(&h).len(), 3);
    h.state_mut().undo();
    assert!(holds(&mut h, &[line]));
    h.state_mut().drawing.view.sheet_preview = true;
    assert!(!When::LinesForGrid.holds(h.state_mut()), "on a sheet");
}

#[test]
fn a_grid_system_is_drawn_from_its_window() {
    let Some(mut h) = harness() else { return };
    let run = |h: &mut Harness<'_, DriftApp>| {
        let ctx = h.ctx.clone();
        h.state_mut().run_command(&ctx, Command::GridSystem);
        h.run();
    };
    run(&mut h);
    let type_in = |h: &mut Harness<'_, DriftApp>, label: &str, text: &str| {
        h.get_by_label(label).focus();
        h.run();
        h.event(Event::Text(text.into()));
        h.run();
    };
    type_in(&mut h, "Spaces across", "3 @ 60, 45");
    type_in(&mut h, "Spaces up", "5o");
    assert!(names(&h).is_empty());
    h.key_press(Key::Enter);
    h.run();
    assert!(names(&h).is_empty(), "a space mistyped: the window stays");
    assert!(h.state().any_dialog_open());
    h.get_by_label("Spaces up").focus();
    h.run();
    h.key_press(Key::Backspace);
    h.event(Event::Text("0".into()));
    h.run();
    h.get_by_label("Draw grid").click();
    h.run();
    assert_eq!(names(&h), ["1", "2", "3", "4", "5", "A", "B"]);
    assert!(!h.state().any_dialog_open());
    assert_eq!(depth(&h), 1, "one undo step");
}

#[test]
fn the_grid_tool_on_a_sheet_stays_there() {
    let Some((mut h, _)) = super::sheet_annotations::on_sheet() else {
        return;
    };
    h.state_mut().switch_tool(ToolKind::Grid);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
}

/// Hold the first grid line's bubble part way through a drag.
fn bubble_held(h: &mut Harness<'_, DriftApp>) -> Pos2 {
    h.state_mut().switch_tool(ToolKind::Select);
    h.run();
    let (id, _) = grids(h).remove(0);
    let from = bubble(h, id);
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=3 {
        h.hover_at(from - egui::vec2(12.0 * k as f32, 0.0));
        h.run();
    }
    assert_ne!(shift(h, 0), [0.0, 0.0], "it follows the pointer");
    from - egui::vec2(36.0, 0.0)
}

#[test]
fn undo_and_escape_give_up_a_bubble_in_hand() {
    // Esc puts it back, with no undo step.
    let Some(mut h) = two_drawn() else { return };
    let steps = depth(&h);
    let at = bubble_held(&mut h);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(shift(&h, 0), [0.0, 0.0]);
    button(&h, at, false);
    h.run();
    assert_eq!((shift(&h, 0), depth(&h)), ([0.0, 0.0], steps));
    // Undo takes back the last step, not part of the drag: redo brings it all back, and the
    // drawing opens again.
    let at = bubble_held(&mut h);
    h.state_mut().undo();
    h.run();
    button(&h, at, false);
    h.run();
    assert_eq!((names(&h), depth(&h)), (vec!["A".into()], steps - 1));
    h.state_mut().redo();
    h.run();
    assert_eq!(names(&h), ["A", "B"]);
    let doc = &h.state().drawing.editor.doc;
    let saved = drift_io::save(doc, &Default::default());
    assert_eq!(drift_io::load(&saved).unwrap().0, *doc);
}

#[test]
fn a_grid_line_picked_by_its_bubble_moves_and_deletes_whole() {
    let Some(mut h) = two_drawn() else { return };
    h.state_mut().switch_tool(ToolKind::Select);
    h.run();
    let (id, a) = grids(&h).remove(0);
    let Annotation::Grid { line, .. } = a else {
        panic!("grid lines alone")
    };
    let at = bubble(&h, id);
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    button(&h, at, false);
    h.run();
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selected_annotation, Some(id));
    assert!(ed.selection.contains(&line), "its line with it");
    // The Inspector shows the grid line, not two things.
    h.get_by_label("Not a grid line");
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(names(&h), ["B"]);
    assert!(!h.state().drawing.editor.doc.contains(line));
}

/// Pictures of a grid on the canvas, with a bubble set aside and one picked, for review:
/// `target/tmp/drift_grid_{theme}.png`.
#[test]
#[ignore = "writes pictures to look at"]
fn grids_for_review() {
    for dark in [true, false] {
        let Some(mut h) = harness() else { return };
        h.ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let ed = &mut h.state_mut().drawing.editor;
        ed.draw_grid_system(&drift_edit::grids::GridSystem {
            at: DVec2::ZERO,
            across: vec![60.0, 60.0, 8.0, 45.0],
            up: vec![50.0, 40.0],
            first: ["1".into(), "A".into()],
        })
        .unwrap();
        let id = grids(&h)[3].0;
        let ed = &mut h.state_mut().drawing.editor;
        let mut set_aside = ed.doc.annotation(id).unwrap().clone();
        if let Annotation::Grid { shift, .. } = &mut set_aside {
            *shift = [0.0, -8.0];
        }
        ed.doc.begin();
        ed.doc.set_annotation(id, set_aside).unwrap();
        ed.commit("Aside");
        let picked = grids(&h)[1].0;
        let ed = &mut h.state_mut().drawing.editor;
        ed.selected_annotation = Some(picked);
        ed.pick_grid_line(picked, true);
        let fit = h.state().fit_bounds();
        h.state_mut().drawing.view.fit_target = Some(fit);
        h.run();
        h.run();
        let theme = if dark { "dark" } else { "light" };
        save_png(&format!("drift_grid_{theme}.png"), &mut h);
    }
}
