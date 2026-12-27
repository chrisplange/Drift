//! Combine (#754): Add, Subtract, Intersect and Divide from the quick bar, the Modify menu and
//! the palette.

use drift_core::{Constraint, EntityId, LineWeight};
use drift_edit::combine::Op;

use super::*;
use crate::app::quick_bar;
use crate::commands::Command;

/// A rectangle as the Rectangle tool draws one, and a circle on its corner, both picked and
/// in view.
fn two_shapes(h: &mut Harness<'_, DriftApp>) -> [Vec<EntityId>; 2] {
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p =
        [v(-20.0, 0.0), v(20.0, 0.0), v(20.0, 25.0), v(-20.0, 25.0)].map(|p| ed.doc.add_point(p));
    let lines: Vec<EntityId> = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    for (i, line) in lines.iter().copied().enumerate() {
        let c = if i % 2 == 0 {
            Constraint::Horizontal { line }
        } else {
            Constraint::Vertical { line }
        };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.add_shape(&lines).unwrap();
    let c = ed.doc.add_point(v(20.0, 25.0));
    let circle = ed.doc.add_circle(c, 10.0).unwrap();
    ed.add_shape(&[circle]).unwrap();
    assert!(ed.commit("Shapes"));
    ed.selection = lines.iter().copied().chain([circle]).collect();
    h.run();
    h.run();
    [lines, vec![circle]]
}

fn curves(h: &Harness<'_, DriftApp>) -> usize {
    let doc = &h.state().drawing.editor.doc;
    doc.iter().filter(|(_, e)| !e.kind.is_point()).count()
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    h.state()
        .status
        .as_ref()
        .map(|s| s.text.clone())
        .unwrap_or_default()
}

#[test]
fn the_quick_bar_combines_two_picked_shapes() {
    let Some(mut h) = harness() else { return };
    let [lines, circle] = two_shapes(&mut h);
    let bar: egui::Rect = h
        .ctx
        .data(|d| d.get_temp(quick_bar::rect_id()))
        .expect("the bar shows");
    for name in ["Add", "Subtract", "Intersect", "Divide"] {
        let tile = h.get_by_label(&format!("Combine: {name} shapes")).rect();
        assert!(bar.contains_rect(tile), "{name}: {tile:?} in {bar:?}");
    }
    h.get_by_label("Combine: Subtract shapes").click();
    h.run();
    assert_eq!(curves(&h), 5, "four sides and an arc");
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selection.len(), 5, "the result is picked");
    assert!(!ed.doc.contains(circle[0]) && ed.doc.contains(lines[0]));
    assert_eq!(
        status(&h),
        "Subtracted 1 shape from the bottom one; dropped 2 relations on replaced curves"
    );
    h.run();
    assert!(
        h.query_by_label("Combine: Add shapes").is_none(),
        "one shape is picked now"
    );
    // One undo step.
    h.state_mut().drawing.editor.undo();
    h.run();
    let ed = &h.state().drawing.editor;
    assert!(ed.doc.contains(circle[0]) && ed.doc.constraints().count() == 4);
}

#[test]
fn it_is_not_offered_for_one_shape_or_loose_sides() {
    let Some(mut h) = harness() else { return };
    let [lines, circle] = two_shapes(&mut h);
    let shown = |h: &Harness<'_, DriftApp>| h.query_by_label("Combine: Add shapes").is_some();
    assert!(shown(&h));
    for picks in [&lines[..], &lines[..2], &[lines[0], circle[0]]] {
        h.state_mut().drawing.editor.selection = picks.iter().copied().collect();
        h.run();
        h.run();
        assert!(!shown(&h), "{picks:?}");
    }
}

/// Areas filled on their own (the rectangle less the circle's corner, and that corner) are
/// picked by their fills alone, with no curve: the bar is there for them too.
#[test]
fn the_quick_bar_shows_for_two_picked_fills() {
    let Some(mut h) = harness() else { return };
    two_shapes(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let one = ed.add_fill_at(DVec2::new(0.0, 10.0)).unwrap();
    let two = ed.add_fill_at(DVec2::new(17.0, 22.0)).unwrap();
    ed.selection.clear();
    ed.selected_fills = [one, two].into();
    h.run();
    h.run();
    h.get_by_label("Combine: Add shapes").click();
    h.run();
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.doc.fills().count(), 1);
    assert_eq!(ed.selected_fills.len(), 1);
}

/// A rectangle with a line right across it, all picked: two areas that share that line.
#[test]
fn the_quick_bar_shows_for_areas_picked_by_their_curves() {
    let Some(mut h) = harness() else { return };
    let [lines, circle] = two_shapes(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.delete(circle);
    let ends = [DVec2::new(0.0, 0.0), DVec2::new(0.0, 25.0)].map(|p| ed.doc.add_point(p));
    let across = ed.doc.add_line(ends[0], ends[1]).unwrap();
    assert!(ed.commit("Line"));
    ed.selection = lines.iter().copied().chain([across]).collect();
    h.run();
    h.run();
    h.get_by_label("Combine: Add shapes").click();
    h.run();
    assert_eq!(curves(&h), 4, "the line between them went");
    assert!(status(&h).starts_with("Added 2 shapes"), "{}", status(&h));
}

#[test]
fn the_palette_and_the_modify_menu_have_them() {
    let Some(mut h) = harness() else { return };
    for (q, op) in [
        ("UNION", Op::Add),
        ("UNI", Op::Add),
        ("SUBTRACT", Op::Subtract),
        ("SU", Op::Subtract),
        ("INTERSECT", Op::Intersect),
        ("IN", Op::Intersect),
        ("divide", Op::Divide),
    ] {
        let best = h.state_mut().palette_matches(q).first().map(|e| e.command);
        assert_eq!(best, Some(Command::Combine(op)), "{q}");
    }
    two_shapes(&mut h);
    h.get_by_label("Modify").click();
    h.run();
    h.run();
    h.get_by(|n| {
        n.label()
            .is_some_and(|l| l.trim_end_matches('⏵').trim() == "Combine")
    })
    .hover();
    h.run();
    h.run();
    for name in ["Subtract", "Intersect", "Divide"] {
        h.get_by_label(name);
    }
    h.get_by_label("Add").click();
    h.run();
    assert_eq!(curves(&h), 5);
}

/// What can't be combined says why, and nothing changes.
#[test]
fn a_block_copy_says_why_not() {
    let Some(mut h) = harness() else { return };
    let [lines, circle] = two_shapes(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = circle.iter().copied().collect();
    ed.make_block("Part").unwrap();
    ed.selection = lines.iter().copied().collect();
    h.run();
    assert!(h.query_by_label("Combine: Add shapes").is_none());
    let before = h.state().drawing.editor.doc.clone();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::Combine(Op::Add));
    h.run();
    assert_eq!(h.state().drawing.editor.doc, before);
    assert!(
        status(&h).contains("explode it into curves first"),
        "{}",
        status(&h)
    );
}

/// Every curve's shape, whatever its id, in an order of their own.
fn outline(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    let mut all: Vec<String> = doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| format!("{:?}", doc.shape(id).unwrap()))
        .collect();
    all.sort();
    all
}

/// Pick up what is picked with G and carry it some way off.
fn pick_up_and_move(h: &mut Harness<'_, DriftApp>) -> Pos2 {
    let from = screen(h, DVec2::new(0.0, 10.0));
    h.hover_at(from);
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal(), "a move began");
    let was = outline(h);
    let to = from + egui::vec2(60.0, 30.0);
    h.hover_at(to);
    h.run();
    assert_ne!(outline(h), was, "it moves");
    to
}

/// Combined in the middle of a move, the shapes go back where they were first: the result is
/// what it would have been without the move, nothing is left in hand, and one undo has the
/// drawing as it was.
#[test]
fn combining_during_a_move_gives_the_move_up() {
    let Some(mut plain) = harness() else { return };
    two_shapes(&mut plain);
    let ctx = plain.ctx.clone();
    let subtract = Command::Combine(Op::Subtract);
    plain.state_mut().run_command(&ctx, subtract);
    plain.run();
    let expected = outline(&plain);

    for by_palette in [true, false] {
        let mut h = harness().unwrap();
        two_shapes(&mut h);
        let before = h.state().drawing.editor.doc.clone();
        let steps = h
            .state()
            .drawing
            .editor
            .history
            .undo_label()
            .map(str::to_owned);
        let to = pick_up_and_move(&mut h);
        if by_palette {
            h.key_press_modifiers(EguiModifiers::COMMAND, Key::K);
            h.run();
            h.run();
            type_text(&mut h, "SUBTRACT");
            h.key_press(Key::Enter);
        } else {
            let ctx = h.ctx.clone();
            h.state_mut().run_command(&ctx, subtract);
        }
        h.run();
        assert!(!h.state().tool.is_busy(), "palette {by_palette}: idle");
        assert_eq!(outline(&h), expected, "palette {by_palette}");
        assert!(
            status(&h).starts_with("Subtracted 1 shape"),
            "{}",
            status(&h)
        );
        // Nothing follows the pointer any more, nor is placed by a click.
        let empty = to + egui::vec2(150.0, 90.0);
        h.hover_at(empty);
        h.run();
        button(&h, empty, true);
        h.run();
        button(&h, empty, false);
        h.run();
        assert!(!h.state().tool.is_busy());
        assert_eq!(outline(&h), expected, "palette {by_palette}: after a click");
        h.state_mut().undo();
        h.run();
        let ed = &h.state().drawing.editor;
        assert_eq!(ed.doc, before, "palette {by_palette}: one undo");
        assert_eq!(ed.history.undo_label().map(str::to_owned), steps);
    }
}

/// Whether the picks can be combined is found out once, not on every frame, and not at all
/// while they move.
#[test]
fn an_idle_frame_does_not_look_for_it_again() {
    let Some(mut h) = harness() else { return };
    let [lines, _] = two_shapes(&mut h);
    let made = |h: &Harness<'_, DriftApp>| h.state().drawing.combine_memo.made;
    assert!(h.query_by_label("Combine: Add shapes").is_some());
    let was = made(&h);
    assert!(was > 0);
    let at = screen(&h, DVec2::new(0.0, 10.0));
    for k in 0..6 {
        h.hover_at(at + egui::vec2(8.0 * k as f32, 0.0));
        h.run();
    }
    assert_eq!(made(&h), was, "the same picks");
    let revision = h.state().drawing.editor.doc.revision();
    pick_up_and_move(&mut h);
    assert!(h.state().drawing.editor.doc.revision() > revision);
    assert_eq!(made(&h), was, "a move in hand");
    h.key_press(Key::Escape);
    h.run();
    // Other picks are looked at once.
    let was = made(&h);
    h.state_mut().drawing.editor.selection = lines.into_iter().collect();
    h.run();
    h.run();
    assert_eq!(made(&h), was + 1);
}

/// On a canvas too narrow for all of it, the bar leaves off Distribute, then Combine, and
/// stays inside; what is on it is all there.
#[test]
fn a_narrow_canvas_drops_the_bars_extras() {
    // (How many circles are picked, the window's width, and what the bar has. Two have more
    // relations between them than three. The switch between Keep and Once, #925, is 30 wider
    // than the caption it took the place of, and never left off: 610 has the room for Combine
    // that 580 had.)
    for (circles, width, combine, distribute) in [
        (3, 1280.0, true, true),
        (3, 610.0, true, false),
        (2, 1280.0, true, false),
        (2, 556.0, false, false),
    ] {
        let Some(mut h) = harness_sized(width, 800.0) else {
            return;
        };
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.selection = (0..circles)
            .map(|i| {
                let c = ed.doc.add_point(DVec2::new(f64::from(i) * 12.0, 0.0));
                ed.doc.add_circle(c, 5.0).unwrap()
            })
            .collect();
        assert!(ed.commit("Circles"));
        h.run();
        h.run();
        let what = format!("{circles} circles, {width} wide");
        assert!(h.state_mut().can_combine().is_ok(), "{what}");
        let canvas = h.state().drawing.view.canvas_rect;
        let bar: egui::Rect = h
            .ctx
            .data(|d| d.get_temp(quick_bar::rect_id()))
            .unwrap_or_else(|| panic!("{what}: the bar shows"));
        let room = canvas.shrink2(egui::vec2(quick_bar::MARGIN, 0.0));
        assert!(
            room.expand(0.5).contains_rect(bar),
            "{what}: {bar:?} in {room:?}"
        );
        for (label, on) in [
            ("Constrain: Equal", true),
            ("Combine: Add shapes", combine),
            ("Combine: Divide shapes", combine),
            ("Distribute", distribute),
        ] {
            let at = h.query_by_label(label).map(|n| n.rect());
            assert_eq!(at.is_some(), on, "{what}: {label}");
            assert!(at.is_none_or(|r| bar.contains_rect(r)), "{what}: {label}");
        }
    }
}

/// Renders for review (#754), into `target/tmp/combine/`: the bar, a tile's tooltip, the menu,
/// and what each operation makes, at 1920 × 1080 and 2560 × 1440. Ignored: it sets the look,
/// which every test shares.
#[test]
#[ignore]
fn combine_review_renders() {
    use crate::theme::Look;
    if !crate::test_gpu::available() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/combine");
    std::fs::create_dir_all(&dir).unwrap();
    for (look, look_name) in [(Look::Midnight, "midnight"), (Look::Light, "light")] {
        for (w, height) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut h = harness_sized(w, height).unwrap();
            crate::theme::set_look(&h.ctx, look);
            h.run();
            let shot = |h: &mut Harness<'_, DriftApp>, scene: &str| {
                h.run();
                h.render()
                    .expect("render")
                    .save(dir.join(format!("{scene}_{height}_{look_name}.png")))
                    .unwrap();
            };
            two_shapes(&mut h);
            let ed = &mut h.state_mut().drawing.editor;
            ed.doc.begin();
            for id in ed.selection.clone() {
                let look = drift_core::Appearance {
                    weight: Some(LineWeight(50)),
                    ..Default::default()
                };
                ed.doc.set_appearance(id, look).unwrap();
            }
            ed.commit("Weight");
            shot(&mut h, "a_bar");
            let tile = h.get_by_label("Combine: Subtract shapes").rect();
            h.hover_at(tile.center());
            h.run_steps(30);
            shot(&mut h, "b_tip");
            h.get_by_label("Modify").click();
            h.run();
            h.run();
            h.get_by(|n| {
                n.label()
                    .is_some_and(|l| l.trim_end_matches('⏵').trim() == "Combine")
            })
            .hover();
            h.run();
            shot(&mut h, "c_menu");
            h.key_press(Key::Escape);
            h.run();
            h.key_press(Key::Escape);
            h.run();
            for (op, name) in [
                (Op::Add, "add"),
                (Op::Subtract, "subtract"),
                (Op::Intersect, "intersect"),
                (Op::Divide, "divide"),
            ] {
                let ed = &mut h.state_mut().drawing.editor;
                ed.selection = ed
                    .doc
                    .iter()
                    .filter(|(_, e)| !e.kind.is_point())
                    .map(|(id, _)| id)
                    .collect();
                let ctx = h.ctx.clone();
                h.state_mut().run_command(&ctx, Command::Combine(op));
                h.run();
                shot(&mut h, &format!("d_{name}"));
                h.state_mut().drawing.editor.undo();
                h.run();
            }
        }
    }
}
