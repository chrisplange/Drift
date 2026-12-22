//! Distribute (#757): on the quick bar, in the canvas menu, the Object menu and the palette, and
//! the window that takes a gap.

use drift_core::{Bounds, Constraint, DVec2, EntityId, InstanceId, SketchText};
use drift_edit::distribute::Axis;

use super::*;
use crate::app::quick_bar;
use crate::commands::{Command, Even, When};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Three circles in a row, picked: at 0, 20 and 120, of radius 5.
fn circles(h: &mut Harness<'_, DriftApp>) -> [EntityId; 3] {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = [0.0, 20.0, 120.0].map(|x| {
        let c = ed.doc.add_point(v(x, x / 4.0));
        ed.doc.add_circle(c, 5.0).unwrap()
    });
    assert!(ed.commit("Circles"));
    ed.selection = ids.into();
    show(h);
    ids
}

fn show(h: &mut Harness<'_, DriftApp>) {
    h.state_mut().drawing.view.fit_target = Some(Bounds {
        min: v(-40.0, -60.0),
        max: v(160.0, 80.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
}

fn at(h: &Harness<'_, DriftApp>, circle: EntityId) -> DVec2 {
    let b = h.state().drawing.editor.doc.shape(circle).unwrap().bounds();
    b.center()
}

fn bar(h: &Harness<'_, DriftApp>) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(quick_bar::rect_id()))
}

fn status(h: &Harness<'_, DriftApp>) -> Option<String> {
    h.state().status.as_ref().map(|s| s.text.clone())
}

fn click(h: &mut Harness<'_, DriftApp>, label: &str) {
    h.get_by_label(label).click();
    h.run();
}

fn right_click(h: &mut Harness<'_, DriftApp>, pos: Pos2) {
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

/// Point at Distribute in the menu that is open, so its own opens. (A row that opens a menu has
/// its arrow in its name; the quick bar's button is just the word.)
fn open_submenu(h: &mut Harness<'_, DriftApp>) {
    let row = h
        .query_all_by(|n| {
            n.label()
                .is_some_and(|l| l.starts_with("Distribute") && l.trim() != "Distribute")
        })
        .map(|n| n.rect())
        .next()
        .expect("Distribute in the menu");
    h.hover_at(row.center());
    h.run();
    h.run();
}

#[test]
fn the_quick_bar_distributes_in_one_step() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let on = h.get_by_label("Distribute").rect();
    assert!(bar(&h).expect("the bar").contains_rect(on));
    let relations = h.state().drawing.editor.doc.constraints().count();
    click(&mut h, "Distribute");
    save_png("drift_distribute_menu.png", &mut h);
    click(&mut h, "Horizontal centers");
    assert!(at(&h, ids[1]).distance(v(60.0, 5.0)) < 1e-9);
    assert_eq!(at(&h, ids[0]), v(0.0, 0.0));
    assert_eq!(at(&h, ids[2]), v(120.0, 30.0));
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.doc.constraints().count(), relations);
    assert_eq!(ed.selection.len(), 3, "still picked");
    // Again, it says so.
    click(&mut h, "Distribute");
    click(&mut h, "Horizontal centers");
    assert_eq!(status(&h).as_deref(), Some("Already even"));
    h.state_mut().undo();
    h.run();
    assert_eq!(at(&h, ids[1]), v(20.0, 5.0));
    // Two are too few.
    h.state_mut().drawing.editor.selection = [ids[0], ids[1]].into();
    h.run();
    assert!(h.query_by_label("Distribute").is_none());
    assert!(bar(&h).is_some(), "the relations are still there");
}

/// Copies and texts, which nothing else on the bar fits, have Distribute alone.
/// Three closed shapes can be combined and distributed: the bar offers both, side by side.
#[test]
fn the_bar_has_combine_and_distribute_together() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let bar = bar(&h).expect("the bar shows");
    let combine = h.get_by_label("Combine: Divide shapes").rect();
    let distribute = h.get_by_label("Distribute").rect();
    assert!(bar.contains_rect(combine) && bar.contains_rect(distribute));
    assert!(
        combine.right() < distribute.left(),
        "{combine:?} {distribute:?}"
    );
    click(&mut h, "Distribute");
    click(&mut h, "Horizontal centers");
    assert!((at(&h, ids[1]).x - 60.0).abs() < 1e-6);
}

#[test]
fn copies_and_texts_alone_bring_the_bar() {
    for (w, height) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        let Some(mut h) = harness_sized(w, height) else {
            return;
        };
        let ids = circles(&mut h);
        let ed = &mut h.state_mut().drawing.editor;
        let copies: Vec<InstanceId> = ids
            .iter()
            .zip(1..)
            .map(|(id, n)| {
                ed.selection = [*id].into();
                ed.make_block(&format!("Bolt {n}")).unwrap()
            })
            .collect();
        ed.selection.clear();
        ed.selected_instances = copies.iter().copied().collect();
        h.run();
        let on = h.get_by_label("Distribute").rect();
        let whole = bar(&h).expect("the bar");
        assert!(
            whole.contains_rect(on) && whole.width() < 140.0,
            "{whole:?}"
        );
        assert!(h.query_by_label("More constraints").is_none());
        save_png(&format!("drift_distribute_copies_{w}.png"), &mut h);
        click(&mut h, "Distribute");
        save_png(&format!("drift_distribute_copies_menu_{w}.png"), &mut h);
        click(&mut h, "Horizontal gaps");
        let ed = &h.state().drawing.editor;
        let middle = ed.instance_bounds(copies[1]).center();
        assert!((middle.x - 60.0).abs() < 1e-9, "{middle:?}");

        let ed = &mut h.state_mut().drawing.editor;
        ed.selected_instances.clear();
        let texts =
            [0.0, 10.0, 90.0].map(|x| ed.add_text(SketchText::new("Note", v(x, -30.0), 4.0)));
        ed.selected_texts = texts.into();
        h.run();
        assert!(h.query_by_label("Distribute").is_some());
        // Their canvas menu has it too.
        let empty = screen(&h, v(60.0, -50.0));
        right_click(&mut h, empty);
        let ed = &h.state().drawing.editor;
        assert_eq!(ed.selected_texts.len(), 3);
        open_submenu(&mut h);
        click(&mut h, "Horizontal centers");
        let ed = &h.state().drawing.editor;
        let x = texts.map(|t| ed.text_outline(t).unwrap().bounds.center().x);
        assert!((x[1] * 2.0 - x[0] - x[2]).abs() < 1e-6, "{x:?}");
    }
}

#[test]
fn the_object_and_canvas_menus_have_it() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    click(&mut h, "Object");
    open_submenu(&mut h);
    save_png("drift_distribute_object_menu.png", &mut h);
    click(&mut h, "Vertical centers");
    assert!(at(&h, ids[1]).distance(v(20.0, 15.0)) < 1e-9);
    // On the canvas, over what is picked.
    let on = screen(&h, at(&h, ids[1]) + v(5.0, 0.0));
    right_click(&mut h, on);
    assert_eq!(h.state().drawing.editor.selection.len(), 3);
    open_submenu(&mut h);
    save_png("drift_distribute_canvas_menu.png", &mut h);
    click(&mut h, "Horizontal gaps");
    assert!((at(&h, ids[1]).x - 60.0).abs() < 1e-9);
}

#[test]
fn the_palette_finds_it_and_says_when_it_cannot() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let ways = [
        Command::Distribute(Axis::Horizontal, Even::Centers),
        Command::Distribute(Axis::Vertical, Even::Centers),
        Command::Distribute(Axis::Horizontal, Even::Gaps),
        Command::Distribute(Axis::Vertical, Even::Gaps),
        Command::DistributeGap,
    ];
    let found = h.state_mut().palette_matches("DISTRIBUTE");
    let first: Vec<Command> = found.iter().take(5).map(|e| e.command).collect();
    assert!(ways.iter().all(|w| first.contains(w)), "{first:?}");
    assert!(When::Distributable.holds(h.state_mut()));
    h.state_mut().drawing.editor.selection = [ids[0]].into();
    assert!(!When::Distributable.holds(h.state_mut()));
}

/// What can't move says why, and nothing does.
#[test]
fn a_held_object_is_refused_with_its_reason() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let Some(EntityKind::Circle { center, .. }) = ed.doc.get(ids[1]).map(|e| e.kind) else {
        panic!()
    };
    let fix = Constraint::Fix {
        point: center,
        at: v(20.0, 5.0),
    };
    ed.add_constraints("Fix", &[fix]).unwrap();
    h.run();
    click(&mut h, "Distribute");
    click(&mut h, "Horizontal gaps");
    assert_eq!(status(&h).as_deref(), Some("Can't distribute: held by Fix"));
    assert_eq!(at(&h, ids[1]), v(20.0, 5.0));
}

/// Dimensioned to each other, three picks are still offered it, and told what ties them.
#[test]
fn picks_tied_together_are_told_by_what() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let ed = &mut h.state_mut().drawing.editor;
    let [a, b] = [ids[0], ids[1]].map(|id| match ed.doc.get(id).map(|e| e.kind) {
        Some(EntityKind::Circle { center, .. }) => center,
        _ => panic!(),
    });
    let value = v(20.0, 5.0).length();
    ed.add_constraints("Dimension", &[Constraint::Distance { a, b, value }])
        .unwrap();
    h.run();
    assert!(When::Distributable.holds(h.state_mut()));
    click(&mut h, "Distribute");
    click(&mut h, "Horizontal centers");
    assert_eq!(
        status(&h).as_deref(),
        Some("Can't distribute: held by Distance")
    );
    assert_eq!(at(&h, ids[1]), v(20.0, 5.0));
}

/// While things move the bar can't show, and whether they can be distributed isn't found out
/// again on every frame.
#[test]
fn a_move_in_hand_does_not_look_for_it() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    let from = screen(&h, v(60.0, 0.0));
    h.hover_at(from);
    h.run();
    h.key_press(Key::G);
    h.run();
    assert!(h.state().tool.is_modal(), "a move began");
    let made = h.state().drawing.distribute.made;
    let revision = h.state().drawing.editor.doc.revision();
    for k in 1..6 {
        h.hover_at(from + egui::vec2(8.0 * k as f32, 0.0));
        h.run();
    }
    assert!(h.state().drawing.editor.doc.revision() >= revision + 5);
    assert_ne!(at(&h, ids[1]), v(20.0, 5.0));
    assert_eq!(h.state().drawing.distribute.made, made);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.query_by_label("Distribute").is_some(), "back once placed");
}

#[test]
fn a_gap_is_typed_in_the_window() {
    let Some(mut h) = harness() else { return };
    let ids = circles(&mut h);
    click(&mut h, "Distribute");
    click(&mut h, "Set gap…");
    h.run();
    assert!(h.state().any_dialog_open());
    // Not a length: refused, and the window stays.
    h.event(Event::Text("wide".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().any_dialog_open());
    assert_eq!(at(&h, ids[1]).x, 20.0);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.event(Event::Text("7.5 mm".into()));
    h.run();
    save_png("drift_distribute_window.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().any_dialog_open());
    let x = ids.map(|id| at(&h, id).x);
    assert!((x[1] - 17.5).abs() < 1e-9 && (x[2] - 35.0).abs() < 1e-9);
    h.state_mut().undo();
    h.run();
    assert_eq!(ids.map(|id| at(&h, id).x), [0.0, 20.0, 120.0]);
    // Down from the topmost, overlapping; what was typed is still there to change.
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::DistributeGap);
    h.run();
    click(&mut h, "Vertical");
    h.get_by_label("Gap").focus();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.event(Event::Text("-2 mm".into()));
    h.run();
    h.get_all_by_label("Distribute")
        .last()
        .expect("the button")
        .click();
    h.run();
    let y = ids.map(|id| at(&h, id).y);
    assert!(
        (y[1] - 22.0).abs() < 1e-9 && (y[0] - 14.0).abs() < 1e-9,
        "{y:?}"
    );
    assert_eq!(y[2], 30.0);
    // Esc closes it and leaves the picks.
    h.state_mut().run_command(&ctx, Command::DistributeGap);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().any_dialog_open());
}
