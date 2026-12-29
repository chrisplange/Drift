//! Local coordinates as a user gets at them: every way of setting the coordinate base, every way
//! of moving with it, and a move's base point picked on a line.

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Along the rectangle's long sides, and its short ones.
const ALONG: DVec2 = DVec2::new(0.8, 0.6);
const ACROSS: DVec2 = DVec2::new(-0.6, 0.8);
/// On the level line, clear of its middle.
const ON_LINE: DVec2 = DVec2::new(75.0, -20.0);

/// A 60 × 30 rectangle on a slant from the origin, and a level line below it: the line.
fn slanted() -> Option<(Harness<'static, DriftApp>, EntityId)> {
    let mut h = harness()?;
    view(&mut h, v(-40.0, -40.0), v(120.0, 90.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p = [
        v(0.0, 0.0),
        ALONG * 60.0,
        ALONG * 60.0 + ACROSS * 30.0,
        ACROSS * 30.0,
    ]
    .map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
    }
    ed.commit("Rectangle");
    ed.doc.begin();
    let q = [v(60.0, -20.0), v(80.0, -20.0)].map(|p| ed.doc.add_point(p));
    let line = ed.doc.add_line(q[0], q[1]).unwrap();
    ed.commit("Line");
    h.run();
    Some((h, line))
}

fn right_click(h: &mut Harness<'_, DriftApp>, at: DVec2, modifiers: EguiModifiers) {
    let pos = screen(h, at);
    h.hover_at(pos);
    h.run();
    h.event(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers,
        });
    }
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
}

/// The direction the move or segment under way is locked to after `key`.
fn locked(h: &mut Harness<'_, DriftApp>, key: Key) -> Option<DVec2> {
    h.key_press(key);
    h.run();
    let tool = &h.state().tool;
    let (_, axis) = tool.axis_lock()?;
    Some(tool.axis_dirs()[usize::from(axis == drift_edit::tools::Axis::Y)])
}

/// X and Y go along the slanted side and square to it, and the same key again lets go.
fn follows(h: &mut Harness<'_, DriftApp>, what: &str) {
    for (key, dir) in [(Key::X, ALONG), (Key::Y, ACROSS)] {
        let now = locked(h, key).unwrap_or_else(|| panic!("{what}: not locked"));
        assert!(now.distance(dir) < 1e-9, "{what}: {now}");
        // (Perhaps along a line rested on next: the original, under its copy.)
        if locked(h, key).is_some() {
            assert_eq!(locked(h, key), None, "{what}");
        }
    }
}

#[test]
fn smoke_coordinate_base_from_a_side_however_it_is_picked() {
    for chains in [false, true] {
        for how in ["Shift+B", "menu", "Shift+right-click"] {
            let Some((mut h, _)) = slanted() else { return };
            h.state_mut().drawing.editor.prefs.pick_chains = chains;
            let side = ALONG * 15.0;
            match how {
                "Shift+B" => {
                    click_world(&mut h, side);
                    h.key_press_modifiers(EguiModifiers::SHIFT, Key::B);
                }
                "menu" => {
                    right_click(&mut h, side, EguiModifiers::NONE);
                    h.get_by_label_contains("Set as coordinate base").click();
                }
                _ => right_click(&mut h, side, EguiModifiers::SHIFT),
            }
            h.run();
            h.key_press(Key::Escape);
            h.run();
            click_world(&mut h, ON_LINE);
            h.key_press(Key::G);
            h.run();
            follows(&mut h, &format!("{how}, chains {chains}"));
        }
    }
}

#[test]
fn smoke_coordinate_base_is_followed_by_every_way_of_moving() {
    let Some((mut h, line)) = slanted() else {
        return;
    };
    right_click(&mut h, ALONG * 15.0, EguiModifiers::SHIFT);
    let pick = |h: &mut Harness<'_, DriftApp>| {
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().drawing.editor.selection = [line].into();
        h.hover_at(screen(h, ON_LINE));
        h.run();
    };
    pick(&mut h);
    h.get_by_label("Move").click();
    h.run();
    follows(&mut h, "the rail's Move");
    pick(&mut h);
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::D);
    h.run();
    follows(&mut h, "Duplicate");
    pick(&mut h);
    h.event(Event::Copy);
    h.run();
    h.state_mut().paste_copied(false, 0.0);
    h.run();
    follows(&mut h, "Paste");
    pick(&mut h);
    let at = screen(&h, ON_LINE);
    button(&h, at, true);
    h.run();
    for x in [20.0, 40.0] {
        h.hover_at(at + egui::vec2(x, -5.0));
        h.run();
    }
    follows(&mut h, "a drag");
}

/// G, B (or the preference that picks a base point first), the base point clicked on the slanted
/// side or its corner: X again goes along it, with no coordinate base set and nothing rested on.
#[test]
fn smoke_a_base_point_on_a_slanted_side_gives_x_its_direction() {
    for (first, base) in [
        (false, ALONG * 41.0),
        (true, ALONG * 41.0),
        (false, ALONG * 60.0),
    ] {
        let Some((mut h, line)) = slanted() else {
            return;
        };
        h.state_mut().g_base_point = first;
        click_world(&mut h, ON_LINE);
        h.key_press(Key::G);
        h.run();
        if !first {
            h.key_press(Key::B);
            h.run();
        }
        click_world(&mut h, base);
        h.hover_at(screen(&h, base + v(16.0, 1.0)));
        h.run();
        assert_eq!(locked(&mut h, Key::X), Some(DVec2::X), "global first");
        let again = locked(&mut h, Key::X).expect("along the side");
        assert!(again.distance(ALONG) < 1e-9, "{again}");
        type_text(&mut h, "10");
        h.key_press(Key::Enter);
        h.run();
        let Some(drift_core::Shape::Line { a, .. }) = h.state().drawing.editor.doc.shape(line)
        else {
            panic!("the line")
        };
        assert!(a.distance(v(68.0, -14.0)) < 1e-9, "{a}");
    }
}
