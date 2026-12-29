//! Arrays along a path (#874): where the copies go, that they follow the path through edits,
//! and what happens where it runs out or goes away.

use std::collections::BTreeSet;

use drift_core::{ArrayId, ArrayLayout, DVec2, EntityId, EntityKind, Kind, PathSizing, Shape};

use crate::arrays::CanvasSet;
use crate::arrays_tests::{
    array, hole, lines, move_by, near, on_canvas, one_step, pointer, row, set_layout, square,
    turn_by, up_to_date, v,
};
use crate::editor::Editor;
use crate::tools::{Input, ToolKey};

fn every(count: f64, spacing: f64) -> PathSizing {
    PathSizing::Spacing {
        count: count.into(),
        spacing: spacing.into(),
    }
}

fn evenly(count: f64) -> PathSizing {
    PathSizing::Even {
        count: count.into(),
    }
}

fn along(path: &[EntityId], sizing: PathSizing) -> ArrayLayout {
    ArrayLayout::Path {
        path: path.to_vec(),
        reverse: false,
        sizing,
        align: true,
    }
}

/// Lines joined end to end through `at`.
fn polyline(ed: &mut Editor, at: &[DVec2]) -> (Vec<EntityId>, Vec<EntityId>) {
    ed.doc.begin();
    let points: Vec<_> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    let lines = (points.windows(2))
        .map(|w| ed.doc.add_line(w[0], w[1]).unwrap())
        .collect();
    ed.commit("Path");
    (lines, points)
}

/// Where the hole's copies are, in order.
pub(crate) fn centers(ed: &Editor, id: ArrayId) -> Vec<DVec2> {
    let a = ed.doc.array(id).unwrap();
    let mut out: Vec<_> = (a.made.curves.iter())
        .filter_map(|((k, _), c)| match ed.doc.shape(*c) {
            Some(Shape::Circle { center, .. }) => Some((*k, center)),
            _ => None,
        })
        .collect();
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, c)| c).collect()
}

fn set_sizing(ed: &mut Editor, id: ArrayId, to: PathSizing) {
    let mut layout = ed.doc.array(id).unwrap().layout.clone();
    if let ArrayLayout::Path { sizing, .. } = &mut layout {
        *sizing = to;
    }
    set_layout(ed, id, layout);
}

fn path_of(ed: &Editor, id: ArrayId) -> Vec<EntityId> {
    ed.doc.array(id).unwrap().layout.path().to_vec()
}

#[test]
fn it_is_sized_three_ways() {
    let mut ed = Editor::default();
    let (path, _) = polyline(&mut ed, &[v(0.0, 0.0), v(60.0, 0.0), v(60.0, 40.0)]);
    // Beside the path, 5 to its left: so are the copies, round the corner too.
    let (hole, _) = hole(&mut ed, v(0.0, 5.0));
    let mut id = None;
    one_step(&mut ed, |ed| {
        id = Some(array(ed, &[hole], along(&path, every(4.0, 25.0))))
    });
    let id = id.unwrap();
    assert!(near(
        &centers(&ed, id),
        &[v(25.0, 5.0), v(50.0, 5.0), v(55.0, 15.0)]
    ));
    // More than fit: those that do.
    one_step(&mut ed, |ed| set_sizing(ed, id, every(20.0, 25.0)));
    assert_eq!(centers(&ed, id).len(), 4);
    one_step(&mut ed, |ed| set_sizing(ed, id, evenly(5.0)));
    let want = [v(25.0, 5.0), v(50.0, 5.0), v(55.0, 15.0), v(55.0, 40.0)];
    assert!(near(&centers(&ed, id), &want), "{:?}", centers(&ed, id));
    // At most 30: four gaps of 25.
    one_step(&mut ed, |ed| {
        set_sizing(ed, id, PathSizing::Fill { most: 30.0.into() });
    });
    assert!(near(&centers(&ed, id), &want));
    // Not turned, they stay to the same side of the drawing.
    let mut layout = ed.doc.array(id).unwrap().layout.clone();
    if let ArrayLayout::Path { align, .. } = &mut layout {
        *align = false;
    }
    one_step(&mut ed, |ed| set_layout(ed, id, layout));
    assert_eq!(centers(&ed, id)[3], v(60.0, 45.0));
    let before = ed.doc.clone();
    for bad in [
        every(3.0, 0.0),
        every(0.0, 5.0),
        every(3.0, -5.0),
        evenly(5000.0),
    ] {
        let mut a = ed.doc.array(id).unwrap().layout.clone();
        if let ArrayLayout::Path { sizing, .. } = &mut a {
            *sizing = bad;
        }
        assert!(ed.edit_array(id, "Array", |x| x.layout = a).is_err());
    }
    assert!(ed.doc == before);
}

/// Turned with the path, a square lies to it everywhere as the first one does; from the middle
/// of the path on; round a closed one, back to where it began.
#[test]
fn copies_turn_with_the_path() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.doc.begin();
    let c = ed.doc.add_point(v(5.0, 45.0));
    let circle = ed.doc.add_circle(c, 40.0).unwrap();
    ed.commit("Circle");
    let id = array(&mut ed, &ids, along(&[circle], evenly(4.0)));
    // The square is round (5, 5), at the circle's foot.
    let a = ed.doc.array(id).unwrap();
    let steps = ed.array_steps(a).unwrap();
    let middles = [1, 2, 3].map(|k| steps.point(k, v(5.0, 5.0)));
    assert!(
        near(&middles, &[v(45.0, 45.0), v(5.0, 85.0), v(-35.0, 45.0)]),
        "{middles:?}"
    );
    let corner = [1, 2, 3].map(|k| steps.point(k, v(0.0, 0.0)));
    assert!(
        near(&corner, &[v(50.0, 40.0), v(10.0, 90.0), v(-40.0, 50.0)]),
        "{corner:?}"
    );
    assert!(up_to_date(&ed));
    // By a spacing, never round onto the first.
    let round = 80.0 * std::f64::consts::PI;
    set_sizing(&mut ed, id, every(100.0, round / 6.0));
    assert_eq!(ed.array_steps(ed.doc.array(id).unwrap()).unwrap().count, 6);
    // The circle made bigger, there is more of it.
    one_step(&mut ed, |ed| {
        ed.doc.begin();
        ed.doc.set_radius(circle, 80.0).unwrap();
        assert!(ed.commit("Radius"));
    });
    assert_eq!(ed.array_steps(ed.doc.array(id).unwrap()).unwrap().count, 12);
    assert!(up_to_date(&ed));
}

/// The path dragged, the copies follow every frame; too short for them all, the last go, and
/// come back, one left out staying out.
#[test]
fn copies_follow_the_path() {
    let mut ed = Editor::default();
    let (path, points) = polyline(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let (hole, c) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[hole], along(&path, every(5.0, 20.0)));
    ed.leave_out(id, &[2].into()).unwrap();
    assert!(near(
        &centers(&ed, id),
        &[v(20.0, 0.0), v(60.0, 0.0), v(80.0, 0.0)]
    ));
    one_step(&mut ed, |ed| {
        ed.selection = [points[1]].into();
        move_by(ed, &[v(-30.0, 0.0), v(-70.0, 0.0), v(-100.0, 90.0)]);
    });
    assert!(near(
        &centers(&ed, id),
        &[v(0.0, 20.0), v(0.0, 60.0), v(0.0, 80.0)]
    ));
    one_step(&mut ed, |ed| {
        ed.selection = [points[1]].into();
        move_by(ed, &[v(0.0, -50.0)]);
    });
    assert!(near(&centers(&ed, id), &[v(0.0, 20.0)]));
    one_step(&mut ed, |ed| {
        ed.selection = [points[1]].into();
        move_by(ed, &[v(0.0, 50.0)]);
    });
    assert_eq!(centers(&ed, id).len(), 3);
    // The source moved along the path, they go on from there.
    one_step(&mut ed, |ed| {
        ed.selection = [hole, c].into();
        move_by(ed, &[v(4.0, 10.0)]);
    });
    assert!(near(
        &centers(&ed, id),
        &[v(4.0, 30.0), v(4.0, 70.0), v(4.0, 90.0)]
    ));
    assert!(up_to_date(&ed));
}

/// Cut or rounded, the path is still all there; deleted, the copies stay as plain ones.
#[test]
fn it_keeps_its_path_through_edits() {
    let mut ed = Editor::default();
    let at = [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 60.0)];
    let (path, points) = polyline(&mut ed, &at);
    let (hole, _) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[hole], along(&path, evenly(4.0)));
    assert!(near(
        &centers(&ed, id),
        &[v(40.0, 0.0), v(60.0, 20.0), v(60.0, 60.0)]
    ));
    // The corner rounded: the arc is of it, and it is that much shorter.
    one_step(&mut ed, |ed| {
        ed.fillet(points[1], 20.0).unwrap();
    });
    assert_eq!(path_of(&ed, id).len(), 3);
    assert!(near(&centers(&ed, id)[2..], &[v(60.0, 60.0)]));
    assert!(up_to_date(&ed));
    // Its last line split: both halves.
    let last = *path_of(&ed, id).last().unwrap();
    one_step(&mut ed, |ed| {
        ed.split_at(last, v(60.0, 45.0)).unwrap();
    });
    assert_eq!(path_of(&ed, id).len(), 4);
    assert!(near(&centers(&ed, id)[2..], &[v(60.0, 60.0)]));
    // Gone, the copies are plain, where they were.
    let was = centers(&ed, id);
    let n = ed.doc.iter().count();
    let gone = path_of(&ed, id);
    one_step(&mut ed, |ed| {
        ed.selection = gone.iter().copied().collect();
        ed.delete_selection();
    });
    assert!(!ed.doc.has_arrays());
    let circles: Vec<DVec2> = (ed.doc.iter())
        .filter_map(|(c, _)| match ed.doc.shape(c) {
            Some(Shape::Circle { center, .. }) => Some(center),
            _ => None,
        })
        .collect();
    assert!(
        was.iter()
            .all(|c| circles.iter().any(|d| d.distance(*c) < 1e-9))
    );
    assert!(ed.doc.iter().count() < n);
    ed.undo();
    assert_eq!(path_of(&ed, id), gone);
}

/// Picked on the canvas: the curve clicked with those joined to it, the way there is more of
/// it. Not its own source, nor what an array makes; and a click on nothing asks again.
#[test]
fn a_path_is_picked_on_the_canvas() {
    let mut ed = Editor::default();
    let at = [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 40.0)];
    let (path, _) = polyline(&mut ed, &at);
    let (hole, _) = hole(&mut ed, v(60.0, 35.0));
    let id = array(&mut ed, &[hole], row(3.0, 10.0));
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Path, false);
    let before = ed.doc.clone();
    for nothing in [v(300.0, 300.0), v(62.0, 35.0), v(72.0, 35.0)] {
        tool.handle(Input::Hover(pointer(nothing)), &mut ed);
        tool.handle(Input::Click(pointer(nothing), Default::default()), &mut ed);
        assert!(
            ed.doc == before && ed.array_on_canvas.is_some(),
            "{nothing}"
        );
        assert!(ed.out.notice.take().is_some());
    }
    tool.handle(Input::Hover(pointer(v(30.0, 0.0))), &mut ed);
    assert_eq!(
        tool.editor_preview(&ed).len(),
        2,
        "{:?}",
        tool.measurement(&pointer(v(0.0, 0.0)))
    );
    one_step(&mut ed, |ed| {
        tool.handle(Input::Click(pointer(v(30.0, 0.0)), Default::default()), ed);
    });
    assert_eq!(path_of(&ed, id), path);
    // Back towards the start, as far apart as the row's were.
    assert!(near(&centers(&ed, id), &[v(60.0, 25.0), v(60.0, 15.0)]));
    // Its first copy's handle, dragged along the path, round the corner.
    let (_, handles) = ed.array_handles().expect("handles");
    assert_eq!(handles, [(v(60.0, 25.0), CanvasSet::Spacing)]);
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, true);
    assert!(!tool.key(ToolKey::Next, None, &mut ed));
    let to = pointer(v(45.0, 6.0));
    one_step(&mut ed, |ed| {
        tool.handle(Input::Drag(to), ed);
        tool.handle(Input::DragEnd(to, Default::default()), ed);
    });
    assert!(
        near(&centers(&ed, id), &[v(45.0, 0.0)]),
        "{:?}",
        centers(&ed, id)
    );
}

/// Moved, turned or scaled whole with its path it goes along; expressions drive it, and it is
/// saved.
#[test]
fn it_goes_whole_and_is_saved() {
    let mut ed = Editor::default();
    let gap = ed.add_variable("Gap", "20", Kind::Length).unwrap();
    let (path, points) = polyline(&mut ed, &[v(0.0, 0.0), v(70.0, 0.0), v(70.0, 50.0)]);
    let (hole, c) = hole(&mut ed, v(0.0, 5.0));
    let mut layout = along(&path, every(9.0, 20.0));
    if let ArrayLayout::Path { sizing, .. } = &mut layout {
        *sizing.spacing_mut().unwrap() = ed.array_amount("Gap", Kind::Length).unwrap();
    }
    let id = array(&mut ed, &[hole], layout);
    assert_eq!(centers(&ed, id).len(), 6);
    one_step(&mut ed, |ed| ed.set_variable(gap, "30").unwrap());
    assert_eq!(centers(&ed, id).len(), 4);
    one_step(&mut ed, |ed| {
        assert!(ed.scrub_variable(gap, 50.0));
        assert_eq!(centers(ed, id).len(), 2);
        assert!(ed.scrub_variable(gap, 25.0));
        ed.end_scrub();
    });
    assert_eq!(centers(&ed, id).len(), 4);
    let was = centers(&ed, id);
    let pick = |ed: &mut Editor| {
        ed.selection = ed.array_pick_set(id);
        ed.selection.extend(&path);
        ed.selection.insert(hole);
    };
    one_step(&mut ed, |ed| {
        pick(ed);
        move_by(ed, &[v(5.0, 5.0), v(30.0, -10.0)]);
    });
    let moved: Vec<_> = was.iter().map(|p| *p + v(30.0, -10.0)).collect();
    assert!(near(&centers(&ed, id), &moved));
    one_step(&mut ed, |ed| {
        pick(ed);
        turn_by(ed, v(30.0, -10.0), 90.0);
    });
    let turned: Vec<_> = was.iter().map(|p| p.perp() + v(30.0, -10.0)).collect();
    assert!(near(&centers(&ed, id), &turned), "{:?}", centers(&ed, id));
    // Scaled, a plain spacing is too.
    set_sizing(&mut ed, id, every(9.0, 25.0));
    let was = centers(&ed, id);
    one_step(&mut ed, |ed| {
        pick(ed);
        let ids: Vec<EntityId> = path.iter().copied().chain([hole]).collect();
        let mut all: BTreeSet<EntityId> = points.iter().copied().collect();
        all.insert(c);
        let arrays = ed.arrays_moving(&ids, &[]);
        assert_eq!(arrays.len(), 1);
        ed.doc.begin();
        assert!(ed.scale_geometry(&ids, &all, v(0.0, 0.0), v(2.0, 2.0), false, &arrays));
        assert!(ed.commit("Scale"));
    });
    let twice: Vec<_> = was.iter().map(|p| *p * 2.0).collect();
    assert!(
        near(&centers(&ed, id), &twice),
        "{:?} {twice:?}",
        centers(&ed, id)
    );
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert!(doc == ed.doc);
    assert!(up_to_date(&ed));
}

/// What can't be a path: part of the source, or something an array made; and block copies go
/// along one turned.
#[test]
fn what_a_path_may_be() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let copy = *ed
        .doc
        .array(id)
        .unwrap()
        .made
        .curves
        .values()
        .next()
        .unwrap();
    let (hole, _) = hole(&mut ed, v(0.0, 50.0));
    for (source, path) in [(hole, copy), (ids[0], ids[0])] {
        let draft = ed.array_draft(
            &[source],
            &[],
            along(&[path], evenly(3.0)),
            Default::default(),
        );
        assert!(ed.make_array(draft).is_err());
    }
    let n = lines(&ed);
    let (path, _) = polyline(&mut ed, &[v(200.0, 0.0), v(200.0, 100.0), v(100.0, 100.0)]);
    let (h, _) = crate::arrays_tests::hole(&mut ed, v(200.0, 0.0));
    ed.selection = [h].into();
    let block = ed.make_block("Bolt").unwrap();
    let draft = ed.array_draft(&[], &[block], along(&path, evenly(3.0)), Default::default());
    let id = ed.make_array(draft).unwrap();
    let last = *ed
        .doc
        .array(id)
        .unwrap()
        .made
        .blocks
        .values()
        .last()
        .unwrap();
    let last = ed.doc.instance(last).unwrap();
    assert!(near(&[last.at], &[v(100.0, 100.0)]), "{}", last.at);
    assert!((last.angle - 90.0).abs() < 1e-9);
    assert_eq!(lines(&ed), n + 2);
    assert!(matches!(
        ed.doc.get(path[0]).unwrap().kind,
        EntityKind::Line { .. }
    ));
}

/// Saved, opened and repaired, nothing about the array changes; nor does making it again.
fn opens_as_it_is(ed: &Editor) {
    assert!(up_to_date(ed));
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, notes) = drift_io::load(&text).unwrap();
    assert!(doc == ed.doc, "{notes:?}");
    let opened = Editor::new(doc);
    assert!(opened.doc == ed.doc, "repaired on opening");
}

fn line(ed: &mut Editor, a: EntityId, b: EntityId) -> EntityId {
    ed.doc.begin();
    let line = ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Line"));
    line
}

/// What is drawn from the path, or closes it, isn't of it. (The review of #954.)
#[test]
fn what_joins_the_path_later_is_not_of_it() {
    let mut ed = Editor::default();
    let at = [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 60.0), v(120.0, 60.0)];
    let (path, points) = polyline(&mut ed, &at);
    let (dot, c) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[dot], along(&path, evenly(4.0)));
    let was = centers(&ed, id);
    ed.doc.begin();
    let far = ed.doc.add_point(v(90.0, -40.0));
    ed.doc.add_line(points[1], far).unwrap();
    ed.commit("Branch");
    line(&mut ed, points[3], points[0]);
    opens_as_it_is(&ed);
    // And after an edit that has it made again.
    ed.selection = [dot, c].into();
    move_by(&mut ed, &[v(0.0, 1.0)]);
    move_by(&mut ed, &[v(0.0, -1.0)]);
    assert_eq!(path_of(&ed, id), path);
    assert!(near(&centers(&ed, id), &was));
    // A path of one line, made a triangle.
    let (path, ends) = polyline(&mut ed, &[v(0.0, 200.0), v(60.0, 200.0)]);
    let (dot, _) = hole(&mut ed, v(0.0, 200.0));
    let id = array(&mut ed, &[dot], along(&path, evenly(3.0)));
    ed.doc.begin();
    let top = ed.doc.add_point(v(30.0, 260.0));
    ed.doc.add_line(ends[1], top).unwrap();
    ed.doc.add_line(top, ends[0]).unwrap();
    ed.commit("Triangle");
    opens_as_it_is(&ed);
    assert!(near(&centers(&ed, id), &[v(30.0, 200.0), v(60.0, 200.0)]));
}

/// Two lines drawn outwards from one corner are one path, whichever is clicked.
#[test]
fn lines_drawn_from_one_corner_are_one_path() {
    for first in [0, 1] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let [corner, a, b] = [v(0.0, 0.0), v(80.0, 0.0), v(0.0, 80.0)].map(|p| ed.doc.add_point(p));
        let lines = [a, b].map(|p| ed.doc.add_line(corner, p).unwrap());
        ed.commit("Lines");
        let (dot, _) = hole(&mut ed, v(80.0, 0.0));
        let id = array(&mut ed, &[dot], row(3.0, 40.0));
        let a = ed.doc.array(id).unwrap().clone();
        let layout = ed.array_along(&a, lines[first], false).unwrap();
        assert_eq!(layout.path().len(), 2);
        set_layout(&mut ed, id, layout);
        assert_eq!(path_of(&ed, id).len(), 2);
        assert!(near(&centers(&ed, id), &[v(40.0, 0.0), v(0.0, 0.0)]));
        opens_as_it_is(&ed);
    }
}

/// With part of the path deleted, the array goes on along the part its source is on, the way
/// it went.
#[test]
fn part_of_a_path_deleted_leaves_the_part_at_the_source() {
    let at = [v(0.0, 0.0), v(60.0, 0.0), v(60.0, 60.0), v(120.0, 60.0)];
    for outwards in [false, true] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let p: Vec<_> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
        let path: Vec<_> = (0..3)
            .map(|k| {
                let (a, b) = if outwards {
                    (p[k], p[k + 1])
                } else {
                    (p[k + 1], p[k])
                };
                ed.doc.add_line(a, b).unwrap()
            })
            .collect();
        ed.commit("Path");
        let (dot, _) = hole(&mut ed, v(120.0, 60.0));
        let id = array(&mut ed, &[dot], row(5.0, 25.0));
        let a = ed.doc.array(id).unwrap().clone();
        let layout = ed.array_along(&a, path[1], false).unwrap();
        set_layout(&mut ed, id, layout);
        let was = centers(&ed, id);
        assert!(near(&was[..2], &[v(95.0, 60.0), v(70.0, 60.0)]));
        one_step(&mut ed, |ed| {
            ed.selection = [path[1]].into();
            ed.delete_selection();
        });
        assert_eq!(path_of(&ed, id), [path[2]]);
        assert!(near(&centers(&ed, id), &was[..2]), "{:?}", centers(&ed, id));
        opens_as_it_is(&ed);
    }
}

/// A source joined to the path's end can go along it, and one that closes it isn't of it.
#[test]
fn a_source_joined_to_the_path_goes_along_it() {
    let mut ed = Editor::default();
    let at = [v(0.0, 0.0), v(80.0, 0.0), v(80.0, 40.0)];
    let (path, points) = polyline(&mut ed, &at);
    ed.doc.begin();
    let tip = ed.doc.add_point(v(0.0, 10.0));
    let post = ed.doc.add_line(points[0], tip).unwrap();
    ed.commit("Post");
    let id = array(&mut ed, &[post], row(3.0, 40.0));
    let a = ed.doc.array(id).unwrap().clone();
    let layout = ed.array_along(&a, path[0], false).unwrap();
    assert_eq!(layout.path(), path);
    set_layout(&mut ed, id, layout);
    opens_as_it_is(&ed);
    // The post's tip put on the path's far end: they close, and the path is what it was.
    one_step(&mut ed, |ed| {
        ed.doc.begin();
        ed.doc.merge_points(tip, points[2]).unwrap();
        assert!(ed.commit("Join"));
    });
    assert_eq!(path_of(&ed, id), path);
    opens_as_it_is(&ed);
}

/// Simplify leaves an array's path; and the array's own copies are no hindrance to picking it.
#[test]
fn a_path_is_kept_and_found() {
    let mut ed = Editor::default();
    let (path, _) = polyline(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    polyline(&mut ed, &[v(0.0, 0.0), v(100.0, 0.0)]);
    let (dot, _) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[dot], along(&path, evenly(3.0)));
    let (curves, _) = ed.simplify_curves(None);
    let held = |c: &EntityId| curves.iter().any(|x| x.id == *c && x.held);
    assert!(held(&path[0]) && held(&dot));

    // A row of holes with a line just under them: the pointer is nearer a hole.
    let (under, _) = polyline(&mut ed, &[v(0.0, 197.0), v(100.0, 197.0)]);
    let (dot, _) = hole(&mut ed, v(0.0, 200.0));
    let row = array(&mut ed, &[dot], row(3.0, 40.0));
    let mut tool = on_canvas(&mut ed, row, CanvasSet::Path, false);
    let mut at = pointer(v(40.0, 197.8));
    at.tolerance = 2.0;
    tool.handle(Input::Hover(at), &mut ed);
    tool.handle(Input::Click(at, Default::default()), &mut ed);
    assert_eq!(path_of(&ed, row), under);
    assert_eq!(path_of(&ed, id), path);
}

/// The place on a pen curve that crosses itself, or on an ellipse, is the nearest there is.
#[test]
fn copies_start_from_the_nearest_place() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let p = [
        v(0.0, 0.0),
        v(200.0, 100.0),
        v(-100.0, 100.0),
        v(100.0, 0.0),
    ]
    .map(|p| ed.doc.add_point(p));
    let pen = ed.doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
    let [c, major, minor] =
        [v(400.0, 0.0), v(500.0, 0.0), v(400.0, 8.0)].map(|p| ed.doc.add_point(p));
    let ellipse = ed.doc.add_ellipse(c, major, minor).unwrap();
    ed.commit("Curves");
    for curve in [pen, ellipse] {
        let shape = ed.doc.shape(curve).unwrap();
        let points = shape.flatten(1e-4);
        for k in 0..100 {
            let from = points[k * (points.len() - 1) / 100] + v(0.3, -0.2);
            let walk = drift_geom::walk::Walk::new(&ed.doc, &[(curve, true)], false).unwrap();
            let on = walk.at(walk.nearest(from)).0.distance(from);
            let least = (points.iter())
                .map(|p| p.distance(from))
                .fold(f64::INFINITY, f64::min);
            assert!(on <= least + 1e-6, "{k}: {on} {least}");
        }
    }
}

/// A path that is also a wall's line goes the way it went when the line beside it is deleted,
/// however each was drawn: the wall may turn the one left round. (The review of #960.)
#[test]
fn a_wall_on_the_path_does_not_turn_it() {
    for case in 0..16 {
        let mut ed = Editor::default();
        ed.doc.begin();
        let at = [v(0.0, 0.0), v(1000.0, 0.0), v(1000.0, 1000.0)];
        let p = at.map(|p| ed.doc.add_point(p));
        let lines = [0, 1].map(|k| {
            let back = case >> k & 1 == 1;
            let (a, b) = if back { (k + 1, k) } else { (k, k + 1) };
            ed.doc.add_line(p[a], p[b]).unwrap()
        });
        ed.commit("Path");
        let far = case & 4 != 0;
        let (dot, _) = hole(&mut ed, if far { at[2] } else { at[0] });
        let mut draft = ed.array_draft(
            &[dot],
            &[],
            along(&lines, every(9.0, 200.0)),
            Default::default(),
        );
        draft.layout = ed.array_along(&draft, lines[0], false).unwrap();
        let id = ed.make_array(draft).unwrap();
        let mut picks = lines;
        if case & 8 != 0 {
            picks.reverse();
        }
        ed.walls_from_curves(&picks).unwrap();
        let was = centers(&ed, id);
        assert_eq!(was.len(), 8);
        one_step(&mut ed, |ed| {
            ed.selection = [lines[usize::from(!far)]].into();
            ed.delete_selection();
        });
        assert!(
            near(&centers(&ed, id), &was[..5]),
            "{case}: {:?}",
            centers(&ed, id)
        );
        opens_as_it_is(&ed);
    }
}

/// An end of the path welded onto one of its own corners: it is all still there.
#[test]
fn a_path_may_meet_itself() {
    let at = [
        v(0.0, 0.0),
        v(60.0, 0.0),
        v(60.0, 60.0),
        v(0.0, 60.0),
        v(0.0, 160.0),
    ];
    for (from, to) in [(0, 2), (0, 3), (4, 1)] {
        for back in [false, true] {
            let mut ed = Editor::default();
            ed.doc.begin();
            let p = at.map(|p| ed.doc.add_point(p));
            let path: Vec<_> = (0..4)
                .map(|k| {
                    let (a, b) = if back { (k + 1, k) } else { (k, k + 1) };
                    ed.doc.add_line(p[a], p[b]).unwrap()
                })
                .collect();
            ed.commit("Path");
            let (dot, _) = hole(&mut ed, at[4]);
            let mut layout = along(&path, every(5.0, 20.0));
            if let ArrayLayout::Path { reverse, .. } = &mut layout {
                *reverse = true;
            }
            let id = array(&mut ed, &[dot], layout);
            let was = centers(&ed, id);
            one_step(&mut ed, |ed| {
                ed.doc.begin();
                ed.doc.merge_points(p[from], p[to]).unwrap();
                assert!(ed.commit("Weld"));
            });
            assert_eq!(path_of(&ed, id), path, "{from} on {to}, back {back}");
            if from == 0 {
                assert!(near(&centers(&ed, id), &was));
            }
            opens_as_it_is(&ed);
        }
    }
}
