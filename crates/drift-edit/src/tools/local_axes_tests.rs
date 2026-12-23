//! Moves along a line rested on, and square to it.

use super::select::SelectTool;
use super::*;
use crate::guides::LineSource;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A slanted line rested on: up 3 for 4 across.
const WALL: LineSource = LineSource {
    a: DVec2::new(100.0, 100.0),
    b: DVec2::new(140.0, 130.0),
    entity: None,
};
/// Another, up 4 for 3 across.
const OTHER: LineSource = LineSource {
    a: DVec2::new(0.0, 50.0),
    b: DVec2::new(30.0, 90.0),
    entity: None,
};
const ALONG: DVec2 = DVec2::new(0.8, 0.6);
const ACROSS: DVec2 = DVec2::new(-0.6, 0.8);

/// A level line 10 long from the origin, picked.
fn drawn() -> (Editor, [EntityId; 2]) {
    let mut ed = Editor::default();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 0.0));
    let b = ed.doc.add_point(v(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.selection = [line].into();
    (ed, [a, b])
}

fn pointer(tool: &SelectTool, ed: &Editor, at: DVec2, line: Option<LineSource>) -> Pointer {
    let mut p = Pointer::new(at, 0.5);
    p.lines[0] = line;
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

fn hover(tool: &mut SelectTool, ed: &mut Editor, at: DVec2, line: Option<LineSource>) {
    let p = pointer(tool, ed, at, line);
    tool.handle(Input::Hover(p), ed);
}

/// G, moved a little, with the slanted line rested on.
fn moving() -> (Editor, [EntityId; 2], SelectTool) {
    let (mut ed, pts) = drawn();
    let mut tool = SelectTool::default();
    let p = pointer(&tool, &ed, v(0.0, 0.0), None);
    assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(WALL));
    (ed, pts, tool)
}

/// The same key twice: past the first direction, to the line's.
fn twice(tool: &mut SelectTool, key: ToolKey, ed: &mut Editor) {
    assert!(tool.key(key, None, ed));
    assert!(tool.key(key, None, ed));
}

fn place(tool: &mut SelectTool, ed: &mut Editor, typed: [Option<f64>; 2]) {
    tool.set_typed(typed);
    let p = pointer(tool, ed, v(7.0, 1.0), Some(WALL));
    tool.commit_typed(&p, ed);
}

fn near(ed: &Editor, pts: [EntityId; 2], by: DVec2) {
    for (id, was) in pts.into_iter().zip([v(0.0, 0.0), v(10.0, 0.0)]) {
        let now = ed.doc.point(id).unwrap();
        assert!(now.distance(was + by) < 1e-9, "{now} for {}", was + by);
    }
}

#[test]
fn x_again_goes_along_a_line_rested_on_and_takes_a_typed_distance() {
    let (mut ed, pts, mut tool) = moving();
    assert!(tool.key(ToolKey::X, None, &mut ed));
    near(&ed, pts, v(7.0, 0.0));
    let offered = "X locked · X again: along the line";
    assert!(tool.hint().contains(offered), "{}", tool.hint());
    assert!(tool.key(ToolKey::X, None, &mut ed));
    assert!(
        tool.hint().contains("X locked along the line"),
        "{}",
        tool.hint()
    );
    assert_eq!(tool.fields(), ["Distance"]);
    // By eye: the pointer's motion along it.
    near(&ed, pts, ALONG * v(7.0, 1.0).dot(ALONG));
    place(&mut tool, &mut ed, [Some(25.0), None]);
    near(&ed, pts, v(20.0, 15.0));
    assert_eq!(ed.doc.constraints().count(), 0, "no relation");
    assert!(ed.undo());
    near(&ed, pts, DVec2::ZERO);
}

#[test]
fn y_again_goes_square_to_it() {
    let (mut ed, pts, mut tool) = moving();
    twice(&mut tool, ToolKey::Y, &mut ed);
    place(&mut tool, &mut ed, [Some(-5.0), None]);
    near(&ed, pts, v(3.0, -4.0));
}

#[test]
fn the_same_key_goes_global_then_along_the_line_then_off() {
    let (mut ed, pts, mut tool) = moving();
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_dirs(), local_axes::GLOBAL);
    assert_eq!(tool.local_axes(), None);
    near(&ed, pts, v(7.0, 0.0));
    tool.key(ToolKey::X, None, &mut ed);
    near(&ed, pts, ALONG * v(7.0, 1.0).dot(ALONG));
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_lock(), None);
    near(&ed, pts, v(7.0, 1.0));
}

#[test]
fn the_axes_show_once_locked_to_the_line_and_go_with_what_moves() {
    let (mut ed, _, mut tool) = moving();
    assert_eq!(tool.local_axes(), None, "rested on, it steers nothing");
    assert!(tool.hint().contains("X / Y: lock"), "{}", tool.hint());
    twice(&mut tool, ToolKey::X, &mut ed);
    // Which way is positive matters most when a distance is typed.
    hover(&mut tool, &mut ed, v(9.0, 4.0), Some(WALL));
    let on = v(5.0, 0.0) + ALONG * v(9.0, 4.0).dot(ALONG);
    assert!(tool.local_axes().is_some_and(|at| at.distance(on) < 1e-9));
    // An ordinary lock shows none.
    tool.cancel(&mut ed);
    let p = pointer(&tool, &ed, v(0.0, 0.0), None);
    tool.key(ToolKey::G, Some(&p), &mut ed);
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.local_axes(), None);
}

#[test]
fn a_level_line_adds_no_second_press() {
    let level = LineSource {
        a: v(60.0, 40.0),
        b: v(30.0, 40.0),
        entity: None,
    };
    let (mut ed, pts, mut tool) = moving();
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(level));
    tool.key(ToolKey::X, None, &mut ed);
    near(&ed, pts, v(7.0, 0.0));
    assert!(!tool.hint().contains("again"), "{}", tool.hint());
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_lock(), None, "global already: off at once");
}

#[test]
fn where_a_move_a_turn_and_a_scale_began_is_known() {
    let start = [Shape::Line {
        a: v(0.0, 0.0),
        b: v(10.0, 0.0),
    }];
    for key in [ToolKey::G, ToolKey::R, ToolKey::Scale] {
        let (mut ed, _) = drawn();
        let mut tool = SelectTool::default();
        let p = pointer(&tool, &ed, v(9.0, 0.0), None);
        assert!(tool.key(key, Some(&p), &mut ed), "{key:?}");
        assert!(tool.began_at().is_empty(), "{key:?}: there still");
        hover(&mut tool, &mut ed, v(20.0, 9.0), None);
        assert_eq!(tool.began_at(), start, "{key:?}");
        tool.cancel(&mut ed);
        assert!(tool.began_at().is_empty(), "{key:?}: over");
    }
}

#[test]
fn typed_without_a_lock_ignores_a_line_passed_over() {
    let (mut ed, pts, mut tool) = moving();
    assert_eq!(tool.fields(), ["dX", "dY"]);
    place(&mut tool, &mut ed, [Some(10.0), Some(5.0)]);
    near(&ed, pts, v(10.0, 5.0));
    // Nor does one take over from a coordinate base.
    let (mut ed, pts) = drawn();
    let mut tool = SelectTool::default();
    tool.set_base_axes(local_axes::along_line(&WALL));
    let p = pointer(&tool, &ed, v(0.0, 0.0), None);
    tool.key(ToolKey::G, Some(&p), &mut ed);
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(OTHER));
    assert_eq!(tool.fields(), ["Along", "Across"]);
    place(&mut tool, &mut ed, [Some(10.0), Some(5.0)]);
    near(&ed, pts, ALONG * 10.0 + ACROSS * 5.0);
}

#[test]
fn a_lock_keeps_its_line_until_let_go() {
    let (mut ed, pts, mut tool) = moving();
    twice(&mut tool, ToolKey::X, &mut ed);
    hover(&mut tool, &mut ed, v(8.0, 2.0), Some(OTHER));
    near(&ed, pts, ALONG * v(8.0, 2.0).dot(ALONG));
    tool.set_typed([Some(10.0), None]);
    hover(&mut tool, &mut ed, v(8.0, 2.0), Some(OTHER));
    near(&ed, pts, ALONG * 10.0);
    tool.set_typed([None; 2]);
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_lock(), None);
    // Asked for afresh, the other line's.
    twice(&mut tool, ToolKey::X, &mut ed);
    assert!(tool.axis_dirs()[0].distance(v(0.6, 0.8)) < 1e-12);
}

#[test]
fn along_a_line_the_base_stops_level_with_a_source() {
    let (mut ed, pts, mut tool) = moving();
    twice(&mut tool, ToolKey::X, &mut ed);
    let mut p = Pointer::new(v(16.2, 12.0), 0.5);
    p.lines[0] = Some(WALL);
    p.sources[0] = Some(v(60.0, 12.0));
    crate::guides::decide(&mut p, &tool, &ed, None);
    tool.handle(Input::Hover(p), &mut ed);
    near(&ed, pts, v(16.0, 12.0));
    assert!(p.guide.is_some_and(|g| tool.reached_guide(&ed, &g)));
}

#[test]
fn a_mouse_drag_follows_the_line_too() {
    let (mut ed, pts) = drawn();
    let mut tool = SelectTool::default();
    let p = pointer(&tool, &ed, v(3.0, 0.0), None);
    tool.handle(Input::DragStart(p, Modifiers::default()), &mut ed);
    let to = v(10.0, 1.0);
    let p = pointer(&tool, &ed, to, Some(WALL));
    tool.handle(Input::Drag(p), &mut ed);
    tool.key(ToolKey::X, Some(&p), &mut ed);
    near(&ed, pts, v(7.0, 0.0));
    tool.key(ToolKey::X, Some(&p), &mut ed);
    tool.set_typed([Some(25.0), None]);
    let p = pointer(&tool, &ed, to, Some(WALL));
    tool.handle(Input::DragEnd(p, Modifiers::default()), &mut ed);
    near(&ed, pts, v(20.0, 15.0));
}

#[test]
fn a_coordinate_base_comes_first_then_a_line_rested_on() {
    let (mut ed, pts) = drawn();
    let mut tool = SelectTool::default();
    tool.set_base_axes(local_axes::along_line(&WALL));
    let p = pointer(&tool, &ed, v(0.0, 0.0), None);
    tool.key(ToolKey::G, Some(&p), &mut ed);
    assert_eq!(tool.fields(), ["Along", "Across"]);
    // As it was when the move began, whatever becomes of it meanwhile.
    tool.set_base_axes(None);
    hover(&mut tool, &mut ed, v(7.0, 1.0), None);
    tool.key(ToolKey::X, None, &mut ed);
    near(&ed, pts, ALONG * v(7.0, 1.0).dot(ALONG));
    assert_eq!(tool.local_axes(), None, "the base's stay on it");
    // With no line rested on, or the base's own, the next press lets go.
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(WALL));
    assert!(!tool.hint().contains("again"), "{}", tool.hint());
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_lock(), None);
    // Another line rested on doesn't take over: it is the second press.
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(OTHER));
    assert!(tool.axis_dirs()[0].distance(ALONG) < 1e-12);
    tool.key(ToolKey::X, None, &mut ed);
    near(&ed, pts, ALONG * v(7.0, 1.0).dot(ALONG));
    let offered = "X locked along the base · X again: along the line";
    assert!(tool.hint().contains(offered), "{}", tool.hint());
    tool.key(ToolKey::X, None, &mut ed);
    assert!(tool.axis_dirs()[0].distance(v(0.6, 0.8)) < 1e-12);
    assert!(tool.local_axes().is_some(), "that line's ride along");
    tool.key(ToolKey::X, None, &mut ed);
    assert_eq!(tool.axis_lock(), None);
}

#[test]
fn a_base_is_one_line_and_follows_it() {
    let (mut ed, [_, b]) = drawn();
    let kept = CoordinateBase::picked(&ed).unwrap();
    assert_eq!(kept.axes(&ed), Some(local_axes::GLOBAL));
    ed.doc.begin();
    ed.doc.set_point(b, v(8.0, 6.0)).unwrap();
    ed.commit("Turn");
    let x = kept.axes(&ed).unwrap()[0];
    assert!(x.distance(ALONG) < 1e-12);
    assert_eq!(kept.at(&ed), Some(v(0.0, 0.0)));
    // Deleted, it counts for nothing; undone, it is back.
    ed.delete_selection();
    assert_eq!(kept.axes(&ed), None);
    assert!(ed.undo());
    assert!(kept.axes(&ed).is_some());
    ed.selection.clear();
    assert_eq!(CoordinateBase::picked(&ed), None);
}
