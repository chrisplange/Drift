//! Moves along a line rested on, and square to it.

use super::select::SelectTool;
use super::*;
use crate::guides::LineSource;
use drift_geom::{Snap, SnapKind};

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

/// `line` as the coordinate base, as a tool gets it.
fn based(line: &LineSource) -> BaseAxes {
    BaseAxes {
        dirs: local_axes::along_line(line).unwrap(),
        line: line.entity.map(|_| *line),
        of_wall: false,
    }
}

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
    tool.set_base_axes(Some(based(&WALL)));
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
    tool.set_base_axes(Some(based(&WALL)));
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

/// Of a chain picked by a click, the side clicked; not of a box of lines, or part of a chain.
#[test]
fn a_picked_chain_gives_the_side_clicked() {
    let mut ed = Editor::default();
    ed.prefs.pick_chains = true;
    ed.doc.begin();
    let [a, b, c] = [v(0.0, 0.0), v(40.0, 30.0), v(20.0, 60.0)].map(|p| ed.doc.add_point(p));
    let sides = [(a, b), (b, c), (c, a)].map(|(a, b)| ed.doc.add_line(a, b).unwrap());
    let d = ed.doc.add_point(v(200.0, 0.0));
    let e = ed.doc.add_point(v(200.0, 50.0));
    let apart = ed.doc.add_line(d, e).unwrap();
    ed.commit("Lines");
    let mut tool = SelectTool::default();
    let mut click = |ed: &mut Editor, at: DVec2| {
        let p = Pointer::new(at, 0.5);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    };
    click(&mut ed, v(16.0, 12.0));
    assert_eq!(ed.selection, sides.into(), "the whole chain");
    assert_eq!(
        CoordinateBase::picked(&ed),
        Some(CoordinateBase::Line(sides[0]))
    );
    click(&mut ed, v(30.0, 45.0));
    assert_eq!(
        CoordinateBase::picked(&ed),
        Some(CoordinateBase::Line(sides[1]))
    );
    ed.selection.insert(apart);
    assert_eq!(CoordinateBase::picked(&ed), None, "more than the chain");
    ed.selection = [sides[0], sides[1]].into();
    ed.set_active(Some(sides[0]));
    assert_eq!(CoordinateBase::picked(&ed), None, "part of it");
}

// ---------------------------------------------------------------------------------------------
// Drawing along the coordinate base

/// A slanted line from the origin's right (up 3 for 4 across), which is the base; automatic
/// relations on.
fn with_base() -> (Editor, EntityId, Option<BaseAxes>) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let (a, b) = (ed.doc.add_point(WALL.a), ed.doc.add_point(WALL.b));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let base = CoordinateBase::Line(line).base_axes(&ed);
    (ed, line, base)
}

fn steered(tool: &dyn Tool, ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, 0.5);
    p.relations = ed.prefs.auto_relations;
    let options = drift_geom::SnapOptions {
        tolerance: 0.5,
        grid: None,
        from: None,
    };
    p.snap = ed.snap(at, options, |_| false);
    crate::guides::decide(&mut p, tool, ed, None);
    p
}

fn click(tool: &mut dyn Tool, ed: &mut Editor, at: DVec2) {
    let p = steered(tool, ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

/// The last line drawn, from and to.
fn last_line(ed: &Editor) -> [DVec2; 2] {
    let lines = ed.doc.iter().filter_map(|(_, e)| match e.kind {
        EntityKind::Line { a, b } => Some([a, b].map(|p| ed.doc.point(p).unwrap())),
        _ => None,
    });
    lines.last().unwrap()
}

fn relations(ed: &Editor) -> Vec<Constraint> {
    ed.doc.constraints().map(|(_, c)| *c).collect()
}

#[test]
fn drawing_x_goes_along_the_base_and_y_square_to_it() {
    use super::annotate::{ElevationTool, GridTool, SectionTool};
    let tools: [Box<dyn Tool>; 5] = [
        Box::<LineTool>::default(),
        Box::<WallTool>::default(),
        Box::<SectionTool>::default(),
        Box::<ElevationTool>::default(),
        Box::<GridTool>::default(),
    ];
    for mut tool in tools {
        let (mut ed, _, base) = with_base();
        let what = tool.kind();
        tool.set_base_axes(base);
        assert!(tool.follows_base(), "{what:?}");
        assert!(!tool.key(ToolKey::X, None, &mut ed), "{what:?}: too soon");
        click(tool.as_mut(), &mut ed, v(0.0, 0.0));
        assert!(tool.hint().contains("X: along the base"), "{what:?}");
        let lands = |tool: &dyn Tool, ed: &Editor| steered(tool, ed, v(20.0, 2.0)).pos();
        for (key, dir, says) in [
            (ToolKey::X, ALONG, "Locked along the base (X again"),
            (ToolKey::Y, ACROSS, "Locked square to the base (Y again"),
        ] {
            assert!(tool.key(key, None, &mut ed));
            let there = dir * v(20.0, 2.0).dot(dir);
            let at = lands(tool.as_ref(), &ed);
            assert!(at.distance(there) < 1e-9, "{what:?} {key:?}: {at}");
            assert!(tool.hint().contains(says), "{what:?}: {}", tool.hint());
            assert!(tool.follows_base(), "{what:?}");
        }
        // The same key again lets go: there is no line to go along next.
        assert!(tool.key(ToolKey::Y, None, &mut ed));
        assert_eq!(tool.axis_lock(), None, "{what:?}");
        assert_eq!(lands(tool.as_ref(), &ed), v(20.0, 2.0), "{what:?}");
        // With no base, global as ever.
        tool.set_base_axes(None);
        tool.key(ToolKey::X, None, &mut ed);
        assert_eq!(lands(tool.as_ref(), &ed), v(20.0, 0.0), "{what:?}");
        // One set with that lock on is for the next: until then its axes are dim.
        tool.set_base_axes(base);
        assert!(!tool.follows_base(), "{what:?}");
        assert_eq!(tool.axis_dirs(), local_axes::GLOBAL, "{what:?}");
    }
}

#[test]
fn a_line_drawn_along_the_base_is_parallel_to_it_and_as_long_as_typed() {
    let (mut ed, base_line, base) = with_base();
    let mut tool = LineTool::default();
    tool.set_base_axes(base);
    click(&mut tool, &mut ed, v(0.0, 0.0));
    tool.key(ToolKey::X, None, &mut ed);
    tool.set_typed([Some(25.0), None]);
    let p = steered(&tool, &ed, v(20.0, 2.0));
    tool.commit_typed(&p, &mut ed);
    assert!(last_line(&ed)[1].distance(v(20.0, 15.0)) < 1e-9);
    assert!(matches!(
        relations(&ed)[..],
        [Constraint::Parallel { b, .. }, Constraint::Distance { .. }] if b == base_line
    ));
    // The next one square to it, to a point off the way it goes: in line with that.
    tool.key(ToolKey::Y, None, &mut ed);
    click(&mut tool, &mut ed, WALL.a);
    let [from, to] = last_line(&ed);
    assert!((to - from).normalize().distance(ACROSS) < 1e-9);
    assert!((to - WALL.a).dot(ACROSS).abs() < 1e-9);
    assert!(matches!(
        relations(&ed).last(),
        Some(Constraint::Perpendicular { b, .. }) if *b == base_line
    ));
    // A typed angle is global, and lets the lock go.
    let from = to;
    tool.key(ToolKey::X, None, &mut ed);
    tool.set_typed([Some(10.0), Some(90.0)]);
    tool.commit_typed(&p, &mut ed);
    assert!(last_line(&ed)[1].distance(from + v(0.0, 10.0)) < 1e-9);
    assert_eq!(ed.out.notice, None);
}

#[test]
fn a_locked_line_ends_on_a_point_right_on_its_way() {
    let from = v(3.1, 7.2);
    // (Worked out along the base, some come out a last digit off.)
    for along in [11.1, 17.3, 23.7, 29.9, 33.3] {
        let (mut ed, _, base) = with_base();
        ed.doc.begin();
        let there = ed.doc.add_point(from + ALONG * along);
        ed.commit("Point");
        let mut tool = LineTool::default();
        tool.set_base_axes(base);
        click(&mut tool, &mut ed, from);
        tool.key(ToolKey::X, None, &mut ed);
        let p = steered(&tool, &ed, from + ALONG * along);
        assert_eq!(p.snapped_point(), Some(there), "{along}");
    }
}

/// No relation where there is no line to have one with: from a block copy's turn, or drawn on
/// from the base line itself, which it would only lie along.
#[test]
fn drawing_along_the_base_relates_only_to_another_line() {
    let (mut ed, _, base) = with_base();
    let turn = base.map(|b| BaseAxes { line: None, ..b });
    for (base, from) in [(turn, v(0.0, 0.0)), (base, WALL.b)] {
        let mut tool = LineTool::default();
        tool.set_base_axes(base);
        click(&mut tool, &mut ed, from);
        let before = relations(&ed).len();
        tool.key(ToolKey::X, None, &mut ed);
        click(&mut tool, &mut ed, from + v(20.0, 2.0));
        let [a, b] = last_line(&ed);
        assert!((b - a).normalize().distance(ALONG) < 1e-9);
        assert_eq!(relations(&ed).len(), before, "{from}");
    }
    // Deleted with a segment locked to it: the lock holds, with nothing to be parallel to.
    let mut tool = LineTool::default();
    tool.set_base_axes(base);
    click(&mut tool, &mut ed, v(0.0, -50.0));
    tool.key(ToolKey::X, None, &mut ed);
    let line = base.unwrap().line.unwrap().entity.unwrap();
    ed.selection = [line].into();
    ed.delete_selection();
    tool.set_base_axes(None);
    click(&mut tool, &mut ed, v(20.0, -48.0));
    let [a, b] = last_line(&ed);
    assert!((b - a).normalize().distance(ALONG) < 1e-9);
    assert!(relations(&ed).is_empty());
}

/// A plumb base swaps the two, and says so as Vertical and Horizontal.
#[test]
fn along_a_plumb_base_x_is_vertical() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = true;
    ed.doc.begin();
    let a = ed.doc.add_point(v(100.0, 0.0));
    let b = ed.doc.add_point(v(100.0, 50.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let mut tool = LineTool::default();
    tool.set_base_axes(CoordinateBase::Line(line).base_axes(&ed));
    click(&mut tool, &mut ed, v(0.0, 0.0));
    tool.key(ToolKey::X, None, &mut ed);
    click(&mut tool, &mut ed, v(5.0, 20.0));
    tool.key(ToolKey::Y, None, &mut ed);
    click(&mut tool, &mut ed, v(30.0, 25.0));
    assert_eq!(last_line(&ed), [v(0.0, 20.0), v(30.0, 20.0)]);
    assert!(matches!(
        relations(&ed)[..],
        [Constraint::Vertical { .. }, Constraint::Horizontal { .. }]
    ));
}

/// Walls relate only to walls, and the sketch to the sketch (#313): along one of the other kind,
/// the direction alone.
#[test]
fn walls_and_lines_go_along_each_other_without_a_relation() {
    let (mut ed, line, base) = with_base();
    let mut walls = WallTool::default();
    walls.set_base_axes(base);
    click(&mut walls, &mut ed, v(0.0, -200.0));
    walls.key(ToolKey::X, None, &mut ed);
    click(&mut walls, &mut ed, v(300.0, 0.0));
    walls.handle(Input::Finish, &mut ed);
    assert!(relations(&ed).is_empty());
    let centre = ed.doc.walls().next().unwrap().1.centre;
    let centre = ed.doc.path(centre).unwrap().curves[0];
    assert_ne!(centre, line);
    let Some(Shape::Line { a, b }) = ed.doc.shape(centre) else {
        panic!("not a line")
    };
    assert!((b - a).normalize().distance(ALONG) < 1e-9);
    let base = CoordinateBase::Line(centre).base_axes(&ed);
    assert!(base.unwrap().of_wall);
    let mut lines = LineTool::default();
    lines.set_base_axes(base);
    click(&mut lines, &mut ed, v(0.0, 300.0));
    lines.key(ToolKey::X, None, &mut ed);
    click(&mut lines, &mut ed, v(20.0, 302.0));
    assert!(relations(&ed).is_empty());
    walls.set_base_axes(base);
    click(&mut walls, &mut ed, v(0.0, -600.0));
    walls.key(ToolKey::Y, None, &mut ed);
    click(&mut walls, &mut ed, v(-300.0, -200.0));
    assert!(matches!(
        relations(&ed)[..],
        [Constraint::Perpendicular { b, .. }] if b == centre
    ));
}

/// The base's own axes are lit while a move goes their way, not while it goes along a line
/// rested on or began before there was one.
#[test]
fn a_move_says_whether_it_follows_the_base() {
    let (mut ed, _) = drawn();
    let mut tool = SelectTool::default();
    let p = pointer(&tool, &ed, v(0.0, 0.0), None);
    tool.key(ToolKey::G, Some(&p), &mut ed);
    tool.set_base_axes(Some(based(&WALL)));
    assert!(!tool.follows_base(), "it began without one");
    tool.cancel(&mut ed);
    assert!(tool.follows_base(), "the next will");
    tool.key(ToolKey::G, Some(&p), &mut ed);
    hover(&mut tool, &mut ed, v(7.0, 1.0), Some(OTHER));
    tool.key(ToolKey::X, None, &mut ed);
    assert!(tool.follows_base());
    tool.key(ToolKey::X, None, &mut ed);
    assert!(tool.local_axes().is_some() && !tool.follows_base());
}

/// B, and the new base point clicked on a line: the line counts as rested on, until another is.
#[test]
fn a_base_point_on_a_line_gives_its_direction() {
    let (mut ed, _) = drawn();
    ed.doc.begin();
    // A slanted line, with a level and a steeper one from its lower end.
    let [low, high, right, up] = [
        v(100.0, 100.0),
        v(140.0, 130.0),
        v(150.0, 100.0),
        v(70.0, 140.0),
    ]
    .map(|p| ed.doc.add_point(p));
    let slanted = ed.doc.add_line(low, high).unwrap();
    ed.doc.add_line(low, right).unwrap();
    ed.doc.add_line(low, up).unwrap();
    ed.commit("Lines");
    let snap = |at: DVec2, kind, entity| Snap {
        at,
        kind,
        entity: Some(entity),
    };
    let on = snap(v(116.0, 112.0), SnapKind::OnCurve, slanted);
    let middle = snap(v(120.0, 115.0), SnapKind::Midpoint, slanted);
    let corner = snap(v(100.0, 100.0), SnapKind::Endpoint, low);
    let elsewhere = snap(v(150.0, 100.0), SnapKind::Endpoint, right);
    for (base, along) in [
        (Some(on), Some(ALONG)),
        (Some(middle), Some(ALONG)),
        (Some(corner), Some(ALONG)),
        // (Level: the first press goes that way.)
        (Some(elsewhere), None),
        (None, None),
    ] {
        let mut tool = SelectTool::default();
        let p = pointer(&tool, &ed, v(0.0, 0.0), None);
        assert!(tool.key(ToolKey::G, Some(&p), &mut ed));
        assert!(tool.key(ToolKey::B, None, &mut ed));
        let mut p = Pointer::new(base.map_or(v(50.0, 50.0), |s| s.at), 0.5);
        p.snap = base;
        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
        // Moving on, the first press is global all the same.
        hover(&mut tool, &mut ed, v(117.0, 119.0), None);
        tool.key(ToolKey::X, None, &mut ed);
        assert_eq!(tool.axis_dirs(), local_axes::GLOBAL, "{base:?}");
        tool.key(ToolKey::X, None, &mut ed);
        let now = tool.axis_lock().map(|_| tool.axis_dirs()[0]);
        assert_eq!(now.is_some(), along.is_some(), "{base:?}: {now:?}");
        if let (Some(now), Some(along)) = (now, along) {
            assert!(now.distance(along) < 1e-9, "{base:?}: {now}");
            // A line rested on since comes before it.
            tool.key(ToolKey::X, None, &mut ed);
            hover(&mut tool, &mut ed, v(118.0, 119.0), Some(OTHER));
            twice(&mut tool, ToolKey::X, &mut ed);
            let now = tool.axis_dirs()[0];
            assert!(now.distance(v(0.6, 0.8)) < 1e-9, "{now}");
        }
        tool.cancel(&mut ed);
    }
}
