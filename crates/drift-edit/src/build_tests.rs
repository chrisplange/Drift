//! [`Editor::build_at`] on each part of walls and openings, and the rule that nothing else
//! decides what a pick of one means.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use drift_core::{EntityKind, OpeningAt, SegEnd, Station};

use super::*;
use crate::editor::Pointer;
use crate::tools::{Input, Modifiers, ToolKind};

const T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn run(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        let mut p = Pointer::new(*at, 5.0);
        let options = drift_geom::SnapOptions {
            tolerance: 5.0,
            grid: None,
            from: None,
        };
        p.snap = ed.index.snap(*at, options, |_| false);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

/// An L (two segments) with a door in its second, and a wall meeting its first in a T.
fn l_and_t() -> (Editor, WallId, WallId, OpeningId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let l = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let t = run(&mut ed, &[v(2000.0, 0.0), v(2000.0, -2000.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 800.0;
    let o = ed.place_opening(l, 1, 1000.0).expect("a door");
    (ed, l, t, o)
}

/// The made curves of a wall that `part` takes, with their segments.
fn made(ed: &Editor, w: WallId, part: impl Fn(Part) -> bool) -> Vec<(u16, EntityId)> {
    let w = ed.doc.wall(w).unwrap();
    let curves = w.made.curves.iter().filter(|(k, _)| part(k.part));
    curves.map(|(k, id)| (k.seg, *id)).collect()
}

fn wall(wall: WallId, seg: u16, part: WallPart) -> Option<BuildHit> {
    Some(BuildHit::Wall { wall, seg, part })
}

#[test]
fn a_centreline_is_its_walls_by_segment() {
    let (ed, l, t, _) = l_and_t();
    for (w, segs) in [(l, 2), (t, 1)] {
        let curves = ed.wall_curves(w);
        assert_eq!(curves.len(), segs);
        for (c, seg) in curves.iter().zip(0..) {
            let hit = ed.build_at(*c);
            assert_eq!(hit, wall(w, seg, WallPart::Centre));
            assert_eq!(hit.unwrap().centre(), Some(w));
            assert!(!hit.unwrap().generated(), "sketch geometry");
        }
    }
    // The corner's point is both segments': the earlier one's. The far end is the second's.
    let Some(EntityKind::Line { a, b }) = ed.doc.get(ed.wall_curves(l)[1]).map(|e| e.kind) else {
        panic!("a line");
    };
    assert_eq!(ed.build_at(a), wall(l, 0, WallPart::Centre));
    assert_eq!(ed.build_at(b), wall(l, 1, WallPart::Centre));
}

#[test]
fn each_face_is_its_segments() {
    let (ed, l, t, _) = l_and_t();
    for side in [Part::Left, Part::Right] {
        for (w, segs) in [(l, 2u16), (t, 1)] {
            let faces = made(&ed, w, |p| p == side);
            for seg in 0..segs {
                assert!(
                    faces.iter().any(|(s, _)| *s == seg),
                    "{side:?} of {w} {seg}"
                );
            }
            for (seg, id) in faces {
                let hit = ed.build_at(id);
                assert_eq!(hit, wall(w, seg, WallPart::Face), "{side:?}");
                assert!(hit.unwrap().generated());
                assert_eq!(hit.unwrap().object(), BuildObject::Wall(w));
                assert_eq!(ed.pick_set(id), ed.wall_pick_set(w));
            }
        }
    }
}

#[test]
fn each_end_is_its_segments() {
    let (ed, l, t, _) = l_and_t();
    let end = |p: Part| !matches!(p, Part::Left | Part::Right | Part::Jamb);
    let ends = made(&ed, l, end);
    // A cap at each end of the L: on its first segment, and on its second.
    for seg in 0..2 {
        assert!(ends.iter().any(|(s, _)| *s == seg), "no end on {seg}");
    }
    for (w, ends) in [(l, ends), (t, made(&ed, t, end))] {
        assert!(!ends.is_empty());
        for (seg, id) in ends {
            assert_eq!(ed.build_at(id), wall(w, seg, WallPart::End));
            assert_eq!(ed.pick_set(id), ed.wall_pick_set(w));
        }
    }
}

#[test]
fn each_corner_is_on_a_segment_it_touches() {
    let (ed, l, t, _) = l_and_t();
    for w in [l, t] {
        let points = ed.doc.wall(w).unwrap().made.points.clone();
        assert!(!points.is_empty());
        for (k, id) in points {
            let Some(BuildHit::Wall {
                wall: of,
                seg,
                part: WallPart::Corner,
            }) = ed.build_at(id)
            else {
                panic!("{k:?} is {:?}", ed.build_at(id));
            };
            assert_eq!(of, w);
            let centre = ed.doc.shape(ed.wall_curves(w)[usize::from(seg)]).unwrap();
            let away = drift_geom::distance(&centre, ed.doc.point(id).unwrap());
            assert!(away <= T, "{k:?} is {away} from segment {seg}");
            assert_eq!(ed.pick_set(id), ed.wall_pick_set(w));
        }
    }
}

#[test]
fn a_corner_between_other_walls_is_on_the_nearest_segment() {
    // Three walls from one point: the lowest makes the corners between the other two.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let w = run(&mut ed, &[v(-4000.0, 0.0), v(-2000.0, 0.0), v(0.0, 0.0)]);
    run(&mut ed, &[v(0.0, 0.0), v(2000.0, 3000.0)]);
    run(&mut ed, &[v(0.0, 0.0), v(2000.0, -3000.0)]);
    let points = ed.doc.wall(w).unwrap().made.points.clone();
    let others: Vec<EntityId> = points
        .iter()
        .filter(|(k, _)| matches!(k, CornerKey::Pair(a, b) if a.wall != w && b.wall != w))
        .map(|(_, id)| *id)
        .collect();
    assert!(!others.is_empty(), "{:?}", points.keys());
    for id in others {
        assert_eq!(ed.build_at(id), wall(w, 1, WallPart::Corner));
    }
}

#[test]
fn a_poche_is_the_nearest_walls_nearest_segment() {
    let (mut ed, l, t, _) = l_and_t();
    ed.sync();
    for (at, w, seg) in [
        (v(1000.0, 30.0), l, 0),
        (v(3970.0, 2500.0), l, 1),
        (v(2030.0, -1000.0), t, 0),
        // Where they merge, as near to one as the other: the first.
        (v(2000.0, 0.0), l, 0),
    ] {
        let f = ed.fill_at(at).expect("a poché");
        let hit = ed.build_in_fill(f, at);
        assert_eq!(hit, wall(w, seg, WallPart::Poche), "at {at}");
        assert!(hit.unwrap().generated());
    }
}

#[test]
fn a_fill_that_is_no_poche_is_no_wall() {
    let (mut ed, ..) = l_and_t();
    ed.doc.begin();
    let p: Vec<EntityId> = [v(6e3, 0.0), v(7e3, 0.0), v(7e3, 1e3), v(6e3, 1e3)]
        .into_iter()
        .map(|at| ed.doc.add_point(at))
        .collect();
    let lines: Vec<EntityId> = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    ed.commit("Square");
    for id in lines.iter().chain(&p) {
        assert_eq!(ed.build_at(*id), None, "plain sketch geometry");
    }
    let inside = v(6500.0, 500.0);
    ed.doc.begin();
    let style = drift_core::FillKind::Solid;
    let fill = ed.doc.add_fill(drift_core::Fill::new(lines, inside, style));
    ed.commit("Fill");
    assert_eq!(ed.fill_at(inside), Some(fill));
    assert_eq!(ed.build_in_fill(fill, inside), None);
}

#[test]
fn a_doors_symbol_and_jambs_are_the_doors() {
    let (ed, l, _, o) = l_and_t();
    let hit = |part| {
        Some(BuildHit::Opening {
            opening: o,
            wall: l,
            part,
        })
    };
    let symbol: Vec<EntityId> = ed.doc.opening(o).unwrap().made.entities().collect();
    assert!(symbol.len() > 2);
    for id in symbol {
        assert_eq!(ed.build_at(id), hit(OpeningPart::Symbol));
        assert_eq!(ed.pick_set(id), ed.opening_pick_set(o));
    }
    let jambs = made(&ed, l, |p| p == Part::Jamb);
    assert_eq!(jambs.len(), 2);
    for (_, id) in jambs {
        assert_eq!(ed.build_at(id), hit(OpeningPart::Jamb));
        assert_eq!(ed.pick_set(id), ed.opening_pick_set(o));
    }
    // A jamb's corners are the wall's (they bound its faces), on the door's segment.
    let wall_now = ed.doc.wall(l).unwrap();
    let corners: Vec<EntityId> = wall_now
        .made
        .points
        .iter()
        .filter(|(k, _)| {
            matches!(k, CornerKey::Own(e, _) if matches!(e.at, Station::Jamb(x, _) if x == o))
        })
        .map(|(_, id)| *id)
        .collect();
    assert_eq!(corners.len(), 4);
    for id in corners {
        assert_eq!(ed.build_at(id), wall(l, 1, WallPart::Corner));
    }
}

#[test]
fn the_parts_are_exactly_what_the_owners_say() {
    let (mut ed, ..) = l_and_t();
    let check = |ed: &Editor, after: &str| {
        let owners = ed.wall_owners();
        for (id, owner) in &owners.of {
            let hit = ed.build_at(*id);
            assert_eq!(hit.map(BuildHit::wall), owner.wall(), "{id} {after}");
            let generated = hit.is_some_and(BuildHit::generated);
            assert_eq!(generated, owners.by_wall(*id), "{id} {after}");
            let door = match hit.map(BuildHit::object) {
                Some(BuildObject::Opening(o)) => Some(o),
                _ => None,
            };
            assert_eq!(door, owners.opening(*id), "{id} {after}");
        }
        assert_eq!(ed.builds().of.len(), owners.of.len(), "{after}");
    };
    check(&ed, "as drawn");
    ed.undo();
    check(&ed, "with the door undone");
    ed.redo();
    check(&ed, "with it back");
}

// ----- The segment clicked --------------------------------------------------------------

const PLAIN: Modifiers = Modifiers {
    shift: false,
    command: false,
    alt: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..PLAIN
};
const CTRL: Modifiers = Modifiers {
    command: true,
    ..PLAIN
};

/// On the second segment of [`l_and_t`]'s L, clear of its middle and its door: on its outer
/// face, in its poché, and on its centreline.
const FACE: DVec2 = DVec2::new(4050.0, 2400.0);
const POCHE: DVec2 = DVec2::new(4025.0, 2400.0);
const CENTRE: DVec2 = DVec2::new(4000.0, 2400.0);
const EMPTY: DVec2 = DVec2::new(9000.0, 9000.0);

fn click(ed: &mut Editor, at: DVec2, mods: Modifiers) {
    ed.sync();
    let mut tool = ToolKind::Select.create();
    let p = Pointer::new(at, 5.0);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, mods), ed);
    ed.sync();
}

#[test]
fn face_poche_and_centreline_clicks_pick_the_same() {
    for at in [FACE, POCHE, CENTRE] {
        let (mut ed, l, ..) = l_and_t();
        // From nothing picked, and with the wall picked (its centreline showing).
        for _ in 0..2 {
            click(&mut ed, at, PLAIN);
            assert_eq!(ed.selection, ed.wall_pick_set(l), "{at}");
            assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}");
        }
        // And from the first segment, by its own face.
        click(&mut ed, v(1000.0, 50.0), PLAIN);
        assert_eq!(ed.picked_seg(), Some((l, 0)));
        click(&mut ed, at, PLAIN);
        assert_eq!(ed.selection, ed.wall_pick_set(l), "{at}");
        assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}");
    }
}

/// #614: a Ctrl box that lets go of the clicked segment's wall forgets the segment for good; one
/// over another wall, and a Shift box, keep it.
#[test]
fn a_ctrl_box_that_unpicks_the_wall_forgets_its_segment() {
    let boxed = |ed: &mut Editor, from: DVec2, to: DVec2, mods: Modifiers| {
        let mut tool = ToolKind::Select.create();
        let (from, to) = (Pointer::new(from, 5.0), Pointer::new(to, 5.0));
        tool.handle(Input::DragStart(from, mods), ed);
        tool.handle(Input::Drag(to), ed);
        tool.handle(Input::DragEnd(to, mods), ed);
        ed.sync();
    };
    // Crossing, from outside over part of the L's second segment.
    let (from, to) = (v(4600.0, 2600.0), v(3700.0, 2200.0));
    for at in [FACE, POCHE, CENTRE] {
        let (mut ed, l, ..) = l_and_t();
        click(&mut ed, at, PLAIN);
        assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}");
        boxed(&mut ed, EMPTY, EMPTY + v(500.0, 500.0), CTRL);
        assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}: a box elsewhere");
        boxed(&mut ed, from, to, SHIFT);
        assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}: Shift keeps it");
        boxed(&mut ed, from, to, CTRL);
        assert!(!ed.selected_walls().contains(&l), "{at}");
        assert_eq!(ed.picked_seg(), None, "{at}");
        boxed(&mut ed, from, to, CTRL);
        assert!(ed.selected_walls().contains(&l), "{at}: picked again");
        assert_eq!(ed.picked_seg(), None, "{at}: with no segment");
        // A plain box forgets it too.
        click(&mut ed, at, PLAIN);
        boxed(&mut ed, from, to, PLAIN);
        assert_eq!(ed.picked_seg(), None, "{at}");
    }
}

#[test]
fn an_end_picks_its_segment() {
    let (mut ed, l, ..) = l_and_t();
    // The cap at the far end, off its corners and centreline.
    click(&mut ed, v(4025.0, 3000.0), PLAIN);
    assert_eq!(ed.selection, ed.wall_pick_set(l));
    assert_eq!(ed.picked_seg(), Some((l, 1)));
}

#[test]
fn a_shown_centrelines_curve_is_still_picked_alone() {
    let (mut ed, l, ..) = l_and_t();
    ed.show_centrelines = true;
    click(&mut ed, CENTRE, PLAIN);
    assert_eq!(ed.selection, [ed.wall_curves(l)[1]].into());
    assert_eq!(ed.picked_seg(), None, "the wall isn't picked");
}

#[test]
fn a_centrelines_points_are_picked_as_points() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, POCHE, PLAIN);
    click(&mut ed, v(4000.0, 3000.0), PLAIN);
    let Some(EntityKind::Line { b, .. }) = ed.doc.get(ed.wall_curves(l)[1]).map(|e| e.kind) else {
        panic!("a line");
    };
    assert_eq!(ed.selection, [b].into());
    assert_eq!(ed.picked_seg(), None);
}

#[test]
fn shift_adds_keep_the_segment_or_take_the_next_walls() {
    let (mut ed, l, t, o) = l_and_t();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 6000.0));
    let b = ed.doc.add_point(v(1000.0, 6000.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    click(&mut ed, FACE, PLAIN);
    click(&mut ed, v(300.0, 6000.0), SHIFT);
    assert!(ed.selection.contains(&line));
    assert_eq!(ed.picked_seg(), Some((l, 1)), "kept");
    // A jamb of the door (its opening isn't a wall's segment).
    let jamb = made(&ed, l, |p| p == Part::Jamb)[0].1;
    let Some(drift_core::Shape::Line { a, b }) = ed.doc.shape(jamb) else {
        panic!("a line");
    };
    click(&mut ed, a.lerp(b, 0.3), SHIFT);
    assert!(ed.selected_openings().contains(&o));
    assert_eq!(ed.picked_seg(), Some((l, 1)), "kept");
    for (at, seg) in [(v(2050.0, -1500.0), (t, 0)), (v(1000.0, 50.0), (l, 0))] {
        click(&mut ed, at, SHIFT);
        assert_eq!(ed.picked_seg(), Some(seg), "the last clicked");
    }
    // Taking another wall away keeps it; taking its own clears it.
    click(&mut ed, v(2050.0, -1500.0), CTRL);
    assert_eq!(ed.selected_walls(), [l].into());
    assert_eq!(ed.picked_seg(), Some((l, 0)));
    for at in [FACE, POCHE, CENTRE] {
        click(&mut ed, at, PLAIN);
        click(&mut ed, at, CTRL);
        assert!(ed.selected_walls().is_empty(), "{at}");
        assert_eq!(ed.picked_seg(), None, "{at}");
    }
}

#[test]
fn the_segment_goes_when_its_wall_isnt_picked() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, FACE, PLAIN);
    click(&mut ed, EMPTY, PLAIN);
    assert_eq!(ed.picked_seg(), None);
    // Picked again by other means: no segment was clicked.
    click(&mut ed, FACE, PLAIN);
    ed.selection.clear();
    ed.sync();
    ed.selection = ed.wall_pick_set(l);
    ed.sync();
    assert_eq!(ed.picked_seg(), None);
    // A box round it picks it afresh.
    click(&mut ed, FACE, PLAIN);
    let mut tool = ToolKind::Select.create();
    let corners = [v(-500.0, 3500.0), v(4500.0, -2500.0)].map(|at| Pointer::new(at, 5.0));
    tool.handle(Input::DragStart(corners[0], PLAIN), &mut ed);
    tool.handle(Input::Drag(corners[1]), &mut ed);
    tool.handle(Input::DragEnd(corners[1], PLAIN), &mut ed);
    assert!(ed.selected_walls().contains(&l));
    assert_eq!(ed.picked_seg(), None);
}

#[test]
fn moving_a_wall_keeps_its_segment() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, FACE, PLAIN);
    let points = ed.doc.defining_points(ed.wall_curves(l));
    ed.doc.begin();
    ed.doc.translate(points, v(300.0, 200.0));
    ed.commit("Move");
    ed.sync();
    assert_eq!(ed.picked_seg(), Some((l, 1)));
    ed.undo();
    ed.sync();
    assert_eq!(ed.picked_seg(), Some((l, 1)));
}

#[test]
fn splitting_or_trimming_the_centreline_clears_the_segment() {
    for kind in [ToolKind::Split, ToolKind::Trim] {
        let (mut ed, l, ..) = l_and_t();
        click(&mut ed, FACE, PLAIN);
        assert_eq!(ed.picked_seg(), Some((l, 1)));
        ed.show_centrelines = true;
        let before = ed.centre_chain(l);
        let mut tool = kind.create();
        // On the first segment, clear of the T: its numbers change or its ends do.
        let p = Pointer::new(v(1000.0, 0.0), 5.0);
        tool.handle(Input::Hover(p), &mut ed);
        tool.handle(Input::Click(p, PLAIN), &mut ed);
        assert_ne!(ed.centre_chain(l), before, "{kind:?}");
        ed.sync();
        assert_eq!(ed.picked_seg(), None, "{kind:?}");
        // Undone, it isn't picked up again.
        ed.undo();
        ed.sync();
        ed.selection = ed.wall_pick_set(l);
        assert_eq!(ed.picked_seg(), None, "{kind:?}");
    }
}

#[test]
fn undoing_the_wall_drops_its_segment() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let w = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    click(&mut ed, v(1000.0, 50.0), PLAIN);
    assert_eq!(ed.picked_seg(), Some((w, 0)));
    ed.undo();
    assert_eq!(ed.doc.walls().count(), 0);
    assert_eq!(ed.picked_seg(), None);
    ed.redo();
    ed.sync();
    ed.selection = ed.wall_pick_set(w);
    assert_eq!(ed.picked_seg(), None);
}

#[test]
fn flipping_an_opening_by_its_arrow_keeps_the_segment() {
    let (mut ed, l, _, o) = l_and_t();
    click(&mut ed, FACE, PLAIN);
    ed.selection.extend(ed.opening_pick_set(o));
    ed.sync();
    let before = ed.doc.opening(o).unwrap().clone();
    let at = ed.opening_flip_arrows(o)[0].0;
    click(&mut ed, at, PLAIN);
    assert_ne!(*ed.doc.opening(o).unwrap(), before, "flipped");
    assert_eq!(ed.picked_seg(), Some((l, 1)));
}

#[test]
fn a_wall_or_opening_partly_on_a_locked_layer_picks_and_unpicks() {
    let (mut ed, l, _, o) = l_and_t();
    let jamb = made(&ed, l, |p| p == Part::Jamb)[0].1;
    let Some(drift_core::Shape::Line { a, b }) = ed.doc.shape(jamb) else {
        panic!("a line");
    };
    let locked = ed.add_layer("Locked");
    let symbol = ed.doc.opening(o).unwrap().made.entities().next().unwrap();
    let first = ed.wall_curves(l)[0];
    ed.doc.begin();
    for id in [first, symbol] {
        ed.doc.set_entity_layer(id, locked).unwrap();
    }
    ed.commit("Layer");
    ed.doc.begin();
    let mut layer = ed.doc.layer(locked).unwrap().clone();
    layer.locked = true;
    ed.doc.set_layer(locked, layer);
    ed.commit("Lock");
    ed.sync();
    for at in [FACE, POCHE] {
        click(&mut ed, at, PLAIN);
        assert!(!ed.selection.contains(&first), "{at}");
        assert_eq!(ed.picked_seg(), Some((l, 1)), "{at}");
        click(&mut ed, at, CTRL);
        assert!(ed.selection.is_empty(), "{at}");
        assert_eq!(ed.picked_seg(), None, "{at}");
        // A Ctrl box lets it go as well (#614).
        click(&mut ed, at, PLAIN);
        let (from, to) = (v(4600.0, 2600.0), v(3700.0, 2200.0));
        let (from, to) = (Pointer::new(from, 5.0), Pointer::new(to, 5.0));
        let mut tool = ToolKind::Select.create();
        tool.handle(Input::DragStart(from, CTRL), &mut ed);
        tool.handle(Input::DragEnd(to, CTRL), &mut ed);
        ed.sync();
        assert!(ed.selection.is_empty(), "{at}: {:?}", ed.selection);
    }
    let at = a.lerp(b, 0.3);
    click(&mut ed, at, PLAIN);
    assert!(ed.selection.contains(&jamb));
    click(&mut ed, at, CTRL);
    assert!(!ed.selection.contains(&jamb));
}

#[test]
fn a_centreline_partly_in_a_group_is_picked_as_the_group_is() {
    let (mut ed, l, ..) = l_and_t();
    ed.doc.begin();
    let a = ed.doc.add_point(v(0.0, 6000.0));
    let b = ed.doc.add_point(v(1000.0, 6000.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let second = ed.wall_curves(l)[1];
    ed.selection = [second, line].into();
    let g = ed.make_group().unwrap();
    let group = std::collections::BTreeSet::from([second, line]);
    ed.selection = group.clone();
    click(&mut ed, CENTRE, PLAIN);
    assert_eq!(ed.selection, group, "the group whole");
    ed.open_group = Some(g);
    ed.selection = [second].into();
    click(&mut ed, CENTRE, PLAIN);
    assert_eq!(ed.selection, [second].into(), "inside it, the curve");
}

// ----- Temporary dimensions -------------------------------------------------------------

use drift_core::{Constraint, PropertyRef, Shape};

use crate::temp_dims::{TempDim, TempMove, TempSubject};

/// The temporary dimensions showing, as (value, the dimension).
fn temps(ed: &Editor) -> Vec<(f64, TempDim)> {
    let value = |t: &TempDim| t.measured(ed).unwrap().value().unwrap();
    ed.temp_dims().iter().map(|t| (value(t), *t)).collect()
}

fn temp_values(ed: &Editor) -> Vec<f64> {
    temps(ed).iter().map(|t| t.0.round()).collect()
}

/// The shown temporary dimension of this value.
fn temp(ed: &Editor, value: f64) -> TempDim {
    let all = temps(ed);
    let found = all.iter().find(|t| (t.0 - value).abs() < 1e-6);
    found.unwrap_or_else(|| panic!("{value} of {all:?}")).1
}

fn ends(ed: &Editor, line: EntityId) -> [DVec2; 2] {
    match ed.doc.shape(line) {
        Some(Shape::Line { a, b }) => [a, b],
        s => panic!("a line: {s:?}"),
    }
}

/// [`l_and_t`], with a wall 1500 to the right of the L's second segment.
fn l_t_and_neighbour() -> (Editor, WallId, WallId) {
    let (mut ed, l, _, _) = l_and_t();
    let n = run(&mut ed, &[v(5500.0, 500.0), v(5500.0, 2500.0)]);
    (ed, l, n)
}

#[test]
fn face_and_poche_clicks_show_their_segments_temporary_dimensions() {
    for at in [FACE, POCHE, CENTRE] {
        let (mut ed, l, n) = l_t_and_neighbour();
        click(&mut ed, at, PLAIN);
        let second = ed.wall_curves(l)[1];
        let subject = TempSubject {
            curve: second,
            seg: Some((l, 1)),
        };
        assert_eq!(ed.temp_dims_subject(), Some(subject), "{at}");
        // Its length, the neighbour's centreline (the T isn't alongside it) and its thickness:
        // never its own faces, 50 away, or the neighbour's, at 1450.
        assert_eq!(temp_values(&ed), [3000.0, 1500.0, T], "{at}");
        let neighbour = temp(&ed, 1500.0);
        assert_eq!(neighbour.reference, Some(ed.wall_curves(n)[0]));
        for (_, t) in temps(&ed) {
            let thickness = matches!(t.moves, TempMove::Thickness { .. });
            let made = |id| ed.build_at(id).is_some_and(BuildHit::generated);
            assert_eq!(t.constraint.entities().any(made), thickness, "{t:?}");
        }
        // A line between them isn't a wall; where there is no wall, it shows.
        ed.doc.begin();
        for x in [4700.0, 3000.0] {
            let a = ed.doc.add_point(v(x, 1000.0));
            let b = ed.doc.add_point(v(x, 2000.0));
            ed.doc.add_line(a, b).unwrap();
        }
        ed.commit("Lines");
        assert_eq!(temp_values(&ed), [3000.0, 1000.0, 1500.0, T], "{at}");
    }
}

#[test]
fn each_segment_clicked_shows_its_own() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    // A U, its sides 4000 apart.
    let pts = [(0.0, 2000.0), (0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)];
    let w = run(&mut ed, &pts.map(|(x, y)| v(x, y)));
    let clicks = [
        (v(-50.0, 900.0), 0, vec![2000.0, 4000.0, T]),
        (v(1500.0, 25.0), 1, vec![4000.0, T]),
        (v(4025.0, 900.0), 2, vec![3000.0, 4000.0, T]),
        (v(-25.0, 900.0), 0, vec![2000.0, 4000.0, T]),
    ];
    for (at, seg, values) in clicks {
        click(&mut ed, at, PLAIN);
        assert_eq!(ed.picked_seg(), Some((w, seg)), "{at}");
        assert_eq!(temp_values(&ed), values, "{at}");
    }
}

#[test]
fn typing_a_segments_length_moves_its_free_end() {
    // (first segment: its start is the free end; the second: its far end)
    for (at, seg, was, free, fixed) in [
        (v(1000.0, -50.0), 0, 4000.0, v(-500.0, 0.0), v(4000.0, 0.0)),
        (FACE, 1, 3000.0, v(4000.0, 3500.0), v(4000.0, 0.0)),
    ] {
        let (mut ed, l, ..) = l_and_t();
        let other = ed.wall_curves(l)[1 - seg];
        let before = ends(&ed, other);
        click(&mut ed, at, PLAIN);
        ed.set_temp_dim(&temp(&ed, was), was + 500.0).unwrap();
        let now = ends(&ed, ed.wall_curves(l)[seg]);
        assert!(now.iter().any(|p| p.distance(free) < 1e-6), "{now:?}");
        assert!(now.iter().any(|p| p.distance(fixed) < 1e-6), "{now:?}");
        assert_eq!(ends(&ed, other), before, "the other segment stays");
        assert_eq!(ed.picked_seg(), Some((l, seg as u16)));
        ed.undo();
        assert_eq!(ends(&ed, other), before);
    }
    // Both ends joined: the one the wall runs to.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let pts = [(0.0, 2000.0), (0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)];
    let w = run(&mut ed, &pts.map(|(x, y)| v(x, y)));
    click(&mut ed, v(1500.0, 25.0), PLAIN);
    ed.set_temp_dim(&temp(&ed, 4000.0), 4500.0).unwrap();
    let now = ends(&ed, ed.wall_curves(w)[1]);
    assert!(now[0].distance(v(0.0, 0.0)) < 1e-6, "{now:?}");
    assert!(now[1].distance(v(4500.0, 0.0)) < 1e-6, "{now:?}");
}

#[test]
fn a_held_end_stays_and_the_other_moves() {
    let (mut ed, l, ..) = l_and_t();
    let first = ed.wall_curves(l)[0];
    let Some(EntityKind::Line { a, .. }) = ed.doc.get(first).map(|e| e.kind) else {
        panic!("a line");
    };
    ed.doc.begin();
    let at = ed.doc.point(a).unwrap();
    ed.doc
        .add_constraint(Constraint::Fix { point: a, at })
        .unwrap();
    ed.commit("Fix");
    click(&mut ed, v(1000.0, -50.0), PLAIN);
    ed.set_temp_dim(&temp(&ed, 4000.0), 4500.0).unwrap();
    let now = ends(&ed, first);
    assert!(now[0].distance(v(0.0, 0.0)) < 1e-6, "{now:?}");
    assert!(now[1].distance(v(4500.0, 0.0)) < 1e-6, "{now:?}");
}

#[test]
fn length_and_thickness_labels_keep_clear_of_the_faces() {
    let (mut ed, ..) = l_and_t();
    click(&mut ed, FACE, PLAIN);
    let spot = |value| crate::temp_dims::label_spot(&ed, &temp(&ed, value), 10.0).unwrap();
    let (length, thickness) = (spot(3000.0), spot(T));
    assert!((length.x - 3940.0).abs() < 1e-6, "{length}");
    assert!((thickness.x - 4060.0).abs() < 1e-6, "{thickness}");
}

#[test]
fn an_end_teed_into_a_wall_is_not_free() {
    let (mut ed, _, t, _) = l_and_t();
    click(&mut ed, v(2050.0, -1500.0), PLAIN);
    assert_eq!(ed.picked_seg(), Some((t, 0)));
    ed.set_temp_dim(&temp(&ed, 2000.0), 2500.0).unwrap();
    let now = ends(&ed, ed.wall_curves(t)[0]);
    assert!(
        now.iter().any(|p| p.distance(v(2000.0, 0.0)) < 1e-6),
        "{now:?}"
    );
    assert!(
        now.iter().any(|p| p.distance(v(2000.0, -2500.0)) < 1e-6),
        "{now:?}"
    );
}

#[test]
fn typing_a_distance_moves_the_segment_and_not_the_neighbour() {
    let (mut ed, l, n) = l_t_and_neighbour();
    click(&mut ed, POCHE, PLAIN);
    let neighbour = ends(&ed, ed.wall_curves(n)[0]);
    ed.set_temp_dim(&temp(&ed, 1500.0), 1200.0).unwrap();
    for p in ends(&ed, ed.wall_curves(l)[1]) {
        assert!((p.x - 4300.0).abs() < 1e-6, "{p}");
    }
    assert_eq!(ends(&ed, ed.wall_curves(n)[0]), neighbour);
    let first = ends(&ed, ed.wall_curves(l)[0]);
    assert_eq!(first[0], v(0.0, 0.0), "its far end stays");
    assert!(ed.doc.constraints().next().is_none(), "nothing is kept");
}

#[test]
fn a_walls_thickness_is_its_setting() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, POCHE, PLAIN);
    let t = temp(&ed, T);
    assert_eq!(t.moves, TempMove::Thickness { wall: l, seg: 1 });
    assert_eq!(t.reference_point(&ed), None, "nothing else to measure to");
    ed.set_temp_dim(&t, 150.0).unwrap();
    assert_eq!(ed.doc.wall(l).unwrap().thickness, 150.0);
    assert_eq!(t.measured(&ed).unwrap().value(), Some(150.0));
    // The faces are that far apart.
    let measured = drift_solver::measure(&ed.doc, &t.measured(&ed).unwrap()).unwrap();
    assert!((measured - 150.0).abs() < 1e-6, "{measured}");
    assert!(ed.set_temp_dim(&t, 0.0).is_err());
    assert!(ed.type_temp_dim(&t, "nonsense +").is_err());
    ed.undo();
    assert_eq!(ed.doc.wall(l).unwrap().thickness, T, "one undo step");
    // A variable's name is kept, and typed over.
    ed.add_variable("t_ext", "120 mm", drift_core::Kind::Length)
        .unwrap();
    ed.type_temp_dim(&t, "t_ext").unwrap();
    assert_eq!(ed.doc.wall(l).unwrap().thickness, 120.0);
    assert_eq!(ed.temp_dim_text(&t).as_deref(), Some("t_ext"));
}

#[test]
fn a_thickness_shows_once() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, POCHE, PLAIN);
    let t = temp(&ed, T);
    let (id, driven) = ed.make_temp_dim_permanent(&t, None).unwrap();
    assert_eq!((id, driven), (None, false));
    let dims: Vec<_> = ed.doc.property_dims().map(|(_, d)| *d).collect();
    assert_eq!(dims.len(), 1);
    assert_eq!(dims[0].target, PropertyRef::WallThickness(l));
    assert_eq!(dims[0].seg, 1, "where it showed");
    assert!((dims[0].along - 0.25).abs() < 1e-6, "{dims:?}");
    // Not as a temporary one any more: kept ones too, and on the other segment.
    assert_eq!(t.measured(&ed), None);
    assert_eq!(temp_values(&ed), [3000.0]);
    click(&mut ed, v(1000.0, -25.0), PLAIN);
    assert_eq!(temp_values(&ed), [4000.0]);
    ed.undo();
    assert_eq!(temp_values(&ed), [4000.0, T]);
    // Nor with the Inspector's dimension of it.
    assert!(ed.show_wall_thickness(l));
    assert_eq!(temp_values(&ed), [4000.0]);
}

#[test]
fn a_curved_segment_shows_its_radius_and_thickness() {
    let (mut ed, w) = curved();
    click(&mut ed, v(0.0, 2025.0), PLAIN);
    assert_eq!(ed.picked_seg(), Some((w, 0)));
    assert_eq!(temp_values(&ed), [2000.0, T]);
    let t = temp(&ed, T);
    assert!(matches!(t.constraint, Constraint::RadialGap { .. }));
    assert!(!t.can_keep());
    assert!(ed.make_temp_dim_permanent(&t, None).is_err());
    assert!(crate::temp_dims::label_spot(&ed, &t, 10.0).is_some());
    ed.set_temp_dim(&t, 200.0).unwrap();
    assert_eq!(temp_values(&ed), [2000.0, 200.0]);
    ed.set_temp_dim(&temp(&ed, 2000.0), 2500.0).unwrap();
    assert_eq!(temp_values(&ed), [2500.0, 200.0], "its faces follow");
    assert_eq!(ed.picked_seg(), Some((w, 0)));
}

/// A half-circle of wall, radius 2000, about the origin.
fn curved() -> (Editor, WallId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.doc.begin();
    let c = ed.doc.add_point(v(0.0, 0.0));
    let a = ed.doc.add_point(v(2000.0, 0.0));
    let b = ed.doc.add_point(v(-2000.0, 0.0));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    let w = ed.walls_from_curves(&[arc]).unwrap()[0];
    ed.sync();
    (ed, w)
}

#[test]
fn a_wall_picked_with_no_segment_clicked_shows_none_unless_it_has_one() {
    let boxed = |ed: &mut Editor, from: DVec2, to: DVec2| {
        let mut tool = ToolKind::Select.create();
        let [from, to] = [from, to].map(|at| Pointer::new(at, 5.0));
        tool.handle(Input::DragStart(from, PLAIN), ed);
        tool.handle(Input::Drag(to), ed);
        tool.handle(Input::DragEnd(to, PLAIN), ed);
        ed.sync();
    };
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let l = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0), v(4000.0, 3000.0)]);
    let n = run(&mut ed, &[v(6000.0, 0.0), v(6000.0, 2500.0)]);
    // (After a click on it too: a box picks it afresh.)
    for first in [EMPTY, FACE] {
        click(&mut ed, first, PLAIN);
        boxed(&mut ed, v(-500.0, -500.0), v(5000.0, 3500.0));
        assert_eq!(ed.selected_walls(), [l].into());
        assert_eq!(ed.temp_dims_subject(), None);
        assert!(ed.temp_dims().is_empty());
    }
    boxed(&mut ed, v(5500.0, -500.0), v(6500.0, 3500.0));
    assert_eq!(ed.selected_walls(), [n].into());
    assert_eq!(ed.temp_dims_subject().unwrap().seg, Some((n, 0)));
    assert_eq!(temp_values(&ed), [2500.0, 2000.0, T]);
}

#[test]
fn a_centreline_curve_picked_alone_shows_the_curves() {
    let (mut ed, l, n) = l_t_and_neighbour();
    ed.show_centrelines = true;
    click(&mut ed, CENTRE, PLAIN);
    let second = ed.wall_curves(l)[1];
    assert_eq!(ed.selection, [second].into());
    assert_eq!(ed.temp_dims_subject(), Some(second.into()));
    assert_eq!(temp_values(&ed), [3000.0, 1500.0], "the wall isn't picked");
    let neighbour = temp(&ed, 1500.0);
    assert_eq!(neighbour.reference, Some(ed.wall_curves(n)[0]));
}

#[test]
fn a_walls_temporary_dimensions_need_it_alone_picked() {
    let (mut ed, ..) = l_t_and_neighbour();
    click(&mut ed, FACE, PLAIN);
    assert!(!ed.temp_dims().is_empty());
    click(&mut ed, v(5525.0, 900.0), SHIFT);
    assert!(ed.temp_dims().is_empty(), "two walls");
}

#[test]
fn a_distance_moves_to_other_geometry_but_not_the_segments_own() {
    let (mut ed, l, n) = l_t_and_neighbour();
    click(&mut ed, FACE, PLAIN);
    let t = temp(&ed, 1500.0);
    let value = |t: TempDim| t.measured(&ed).unwrap().value().unwrap();
    // A face of the neighbour's.
    let faces = made(&ed, n, |p| p == Part::Left);
    let to_face = ed.retarget_temp_dim(&t, faces[0].1).unwrap();
    assert!((value(to_face) - 1450.0).abs() < 1e-6 || (value(to_face) - 1550.0).abs() < 1e-6);
    for (seg, id) in made(&ed, l, |_| true) {
        if seg != 1 {
            continue;
        }
        assert!(ed.retarget_temp_dim(&t, id).is_none(), "{id}");
        for p in ed.doc.get(id).unwrap().kind.points() {
            assert!(ed.retarget_temp_dim(&t, p).is_none(), "{id}'s {p}");
        }
    }
}

#[test]
fn a_plain_line_still_measures_to_a_walls_face() {
    let (mut ed, ..) = l_and_t();
    ed.doc.begin();
    let a = ed.doc.add_point(v(4500.0, 2300.0));
    let b = ed.doc.add_point(v(4500.0, 2900.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.selection = [line].into();
    assert_eq!(ed.temp_dims_subject(), Some(line.into()));
    assert_eq!(temp_values(&ed), [600.0, 450.0]);
}

// ----- Moves ----------------------------------------------------------------------------

#[test]
fn moves_take_centrelines_and_slide_openings_picked_alone() {
    let (mut ed, l, t, o) = l_and_t();
    let o2 = ed.place_opening(t, 0, 600.0).expect("a door in the T");
    let centre = ed.wall_curves(l);
    let tee = ed.wall_curves(t);
    let faces: Vec<EntityId> = made(&ed, l, |p| matches!(p, Part::Left | Part::Right))
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    let corners: Vec<EntityId> = ed
        .doc
        .wall(l)
        .unwrap()
        .made
        .points
        .values()
        .copied()
        .collect();
    let door: Vec<EntityId> = ed
        .build_picks(BuildObject::Opening(o))
        .into_iter()
        .collect();
    let door2: Vec<EntityId> = ed
        .build_picks(BuildObject::Opening(o2))
        .into_iter()
        .collect();
    let slides = |ids: Vec<EntityId>, slides: Vec<OpeningId>| Movable { ids, slides };
    // What the wall makes follows its centreline: alone, nothing moves.
    assert_eq!(
        ed.movable_ids(&[&faces[..], &corners].concat()),
        Movable::default()
    );
    assert_eq!(
        ed.movable_ids(&[&centre[..], &faces].concat()),
        slides(centre.clone(), vec![])
    );
    // A door alone slides; with its wall it goes with the wall.
    assert_eq!(ed.movable_ids(&door), slides(vec![], vec![o]));
    assert_eq!(
        ed.movable_ids(&[&centre[..], &door].concat()),
        slides(centre.clone(), vec![])
    );
    // Doors in two walls both slide; one whose wall moves goes with it.
    assert_eq!(
        ed.movable_ids(&[&door[..], &door2].concat()),
        slides(vec![], vec![o, o2])
    );
    assert_eq!(
        ed.movable_ids(&[&door[..], &door2, &tee].concat()),
        slides(tee.clone(), vec![o])
    );
    // A point of its centreline moves the wall too.
    let Some(EntityKind::Line { a, .. }) = ed.doc.get(centre[1]).map(|e| e.kind) else {
        panic!("a line");
    };
    assert_eq!(
        ed.movable_ids(&[&[a][..], &door].concat()),
        slides(vec![a], vec![])
    );
}

// ----- Modify tools on a wall pick (#589 step 5) ---------------------------------------------

/// A pointer at `at` that snaps as the canvas does.
fn snapped(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, 5.0);
    let options = drift_geom::SnapOptions {
        tolerance: 5.0,
        grid: None,
        from: None,
    };
    p.snap = ed.index.snap(at, options, |_| false);
    p
}

/// One click of a fresh `kind` tool at `at`; the tool, to go on with.
fn tool_click(ed: &mut Editor, kind: ToolKind, at: DVec2) -> Box<dyn crate::tools::Tool> {
    ed.sync();
    let mut tool = kind.create();
    let p = snapped(ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
    ed.sync();
    tool
}

/// A wall's centreline points, start to end.
fn run_points(ed: &Editor, w: WallId) -> Vec<DVec2> {
    let wall = ed.doc.wall(w).unwrap();
    let (_, points, _) = drift_geom::walls::regen::centreline(&ed.doc, wall).unwrap();
    points.iter().map(|p| ed.doc.point(*p).unwrap()).collect()
}

fn assert_near(got: DVec2, want: DVec2) {
    assert!(got.distance(want) < 1e-6, "{got:?} isn't {want:?}");
}

/// No relation holds anything a wall makes, and a full rebuild changes nothing.
fn assert_clean(ed: &mut Editor) {
    for (c, k) in ed.doc.constraints() {
        for e in k.entities() {
            let hit = ed.build_at(e);
            assert!(
                !hit.is_some_and(|h| h.generated()),
                "{c} holds {e}: {hit:?}"
            );
        }
    }
    let before = ed.doc.len();
    drift_geom::walls::regenerate(&mut ed.doc);
    assert_eq!(ed.doc.len(), before, "a rebuild changed the drawing");
}

/// Where a door's jambs are on its wall's centreline.
fn door_at(ed: &Editor, o: OpeningId) -> (DVec2, DVec2) {
    let op = ed.doc.opening(o).unwrap();
    let host = ed.opening_host(op.wall, op.seg).unwrap();
    let (u0, u1) = ed.opening_span(o).unwrap();
    (host.seg.at(u0), host.seg.at(u1))
}

/// Two walls in an X: a long one and one across its middle.
fn x_walls() -> (Editor, WallId, WallId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let b = run(&mut ed, &[v(2000.0, -2000.0), v(2000.0, 2000.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    (ed, a, b)
}

#[test]
fn a_trim_click_on_a_face_beyond_a_crossing_trims_the_centreline_to_a_tee() {
    let (mut ed, a, b) = x_walls();
    tool_click(&mut ed, ToolKind::Trim, v(3000.0, T / 2.0));
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, a);
    assert_eq!(got.len(), 2);
    assert_near(got[0], v(0.0, 0.0));
    assert_near(got[1], v(2000.0, 0.0));
    assert_eq!(ed.doc.wall(a).unwrap().ends[1].tee.map(|t| t.0), Some(b));
    assert_clean(&mut ed);
    ed.undo();
    assert_eq!(run_points(&ed, a), vec![v(0.0, 0.0), v(4000.0, 0.0)]);
}

#[test]
fn an_extend_click_on_a_face_extends_the_centreline_to_a_tee() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = run(&mut ed, &[v(0.0, 0.0), v(1500.0, 0.0)]);
    let b = run(&mut ed, &[v(2000.0, -1000.0), v(2000.0, 1000.0)]);
    tool_click(&mut ed, ToolKind::Extend, v(1400.0, T / 2.0));
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, a);
    assert_near(got[1], v(2000.0, 0.0));
    assert_eq!(ed.doc.wall(a).unwrap().ends[1].tee.map(|t| t.0), Some(b));
    assert_clean(&mut ed);
}

#[test]
fn a_split_on_a_face_keeps_the_door_where_it_is() {
    let (mut ed, l, _, o) = l_and_t();
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1000.0));
    // Past the door: it stays on its segment.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 2500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 3);
    assert_eq!(ed.doc.opening(o).unwrap().seg, 1);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    // Before it: it moves on to the piece it is on, where it was.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 4);
    assert_eq!(ed.doc.opening(o).unwrap().seg, 2);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert!(ed.doc.opening(o).unwrap().made.entities().next().is_some());
    assert_clean(&mut ed);
}

#[test]
fn a_split_through_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let (len, recorded, was) = (ed.doc.len(), ed.history.recorded(), door_at(&ed, o));
    // (The door cuts the faces away: its centreline is what is there to click.)
    ed.show_centrelines = true;
    tool_click(&mut ed, ToolKind::Split, v(4000.0, 1400.0));
    assert_eq!(
        ed.out.notice.as_deref(),
        Some(&*format!(
            "Split: that cuts through opening {o}: move or delete it first"
        ))
    );
    assert_eq!((ed.doc.len(), ed.history.recorded()), (len, recorded));
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn a_trim_taking_the_doors_piece_takes_the_door() {
    let (mut ed, l, _, o) = l_and_t();
    tool_click(&mut ed, ToolKind::Trim, FACE);
    assert_eq!(ed.wall_curves(l).len(), 1);
    assert!(ed.doc.opening(o).is_none());
    let said = [&ed.out.notice, &ed.out.info];
    assert!(
        said.iter()
            .any(|s| s.as_deref() == Some("An opening was removed: no wall runs where it was")),
        "{said:?}"
    );
    assert_clean(&mut ed);
}

/// The outer corner of [`l_and_t`]'s L.
const OUTER: DVec2 = DVec2::new(4000.0 + T / 2.0, -T / 2.0);

/// Fillet (or chamfer) the corner at `at` by typing `size`.
fn round_corner(ed: &mut Editor, kind: ToolKind, at: DVec2, size: [Option<f64>; 2]) {
    let mut tool = tool_click(ed, kind, at);
    tool.set_typed(size);
    let p = snapped(ed, at);
    tool.commit_typed(&p, ed);
    ed.sync();
}

/// The radii of the arcs a wall made, smallest first.
fn face_radii(ed: &Editor, w: WallId) -> Vec<f64> {
    let mut radii: Vec<f64> = made(ed, w, |_| true)
        .into_iter()
        .filter_map(|(_, id)| match ed.doc.shape(id)? {
            Shape::Arc { radius, .. } => Some(radius),
            _ => None,
        })
        .collect();
    radii.sort_by(f64::total_cmp);
    radii
}

#[test]
fn a_fillet_on_a_walls_corner_rounds_its_centreline() {
    let (mut ed, l, _, o) = l_and_t();
    let was = door_at(&ed, o);
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    let curves = ed.wall_curves(l);
    let shapes: Vec<Shape> = curves.iter().map(|c| ed.doc.shape(*c).unwrap()).collect();
    let [
        Shape::Line { .. },
        Shape::Arc { center, radius, .. },
        Shape::Line { .. },
    ] = shapes[..]
    else {
        panic!("a line, an arc and a line: {shapes:?}");
    };
    assert_near(center, v(3500.0, 500.0));
    assert!((radius - 500.0).abs() < 1e-6);
    let radii = face_radii(&ed, l);
    assert_eq!(radii.len(), 2, "{radii:?}");
    assert!((radii[0] - 450.0).abs() < 1e-6 && (radii[1] - 550.0).abs() < 1e-6);
    // The door stays where it was, on the segment after the round.
    assert_eq!(ed.doc.opening(o).unwrap().seg, 2);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert_clean(&mut ed);
}

#[test]
fn a_walls_fillet_no_wider_than_half_its_thickness_is_refused() {
    let (mut ed, l, ..) = l_and_t();
    let len = ed.doc.len();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(40.0), None]);
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(notice.contains("its inner face would vanish"), "{notice}");
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(ed.doc.len(), len);
}

#[test]
fn a_walls_fillet_into_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let len = ed.doc.len();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(1200.0), None]);
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(
        notice.contains(&format!("cuts through opening {o}")),
        "{notice}"
    );
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(ed.doc.len(), len);
}

#[test]
fn a_chamfer_on_a_walls_corner_cuts_its_centreline() {
    let (mut ed, l, ..) = l_and_t();
    round_corner(
        &mut ed,
        ToolKind::Chamfer,
        OUTER,
        [Some(500.0), Some(500.0)],
    );
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, l);
    assert_eq!(got.len(), 4, "{got:?}");
    assert_near(got[1], v(3500.0, 0.0));
    assert_near(got[2], v(4000.0, 500.0));
    assert_clean(&mut ed);
}

/// Give opening `o` the measure `at` (one undo step).
fn place_at(ed: &mut Editor, o: OpeningId, at: OpeningAt) {
    let mut op = ed.doc.opening(o).unwrap().clone();
    op.at = at;
    ed.doc.begin();
    ed.doc.set_opening(o, op).unwrap();
    ed.commit("Opening");
    ed.sync();
}

#[test]
fn a_chamfer_into_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let (len, recorded, was) = (ed.doc.len(), ed.history.recorded(), door_at(&ed, o));
    for d in [1200.0, 1500.0, 1600.0] {
        round_corner(&mut ed, ToolKind::Chamfer, OUTER, [Some(d), Some(d)]);
        let notice = ed.out.notice.clone().unwrap_or_default();
        assert!(
            notice.contains(&format!("cuts through opening {o}")),
            "{d}: {notice}"
        );
        assert_eq!(ed.wall_curves(l).len(), 2);
        assert_eq!((ed.doc.len(), ed.history.recorded()), (len, recorded));
        assert_eq!(door_at(&ed, o), was);
    }
}

#[test]
fn a_walls_fillet_resized_keeps_to_the_same_rules() {
    let (mut ed, l, _, o) = l_and_t();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    let arc = ed.wall_curves(l)[1];
    assert!(ed.fillet_at(arc).is_some());
    let (len, was) = (ed.doc.len(), door_at(&ed, o));
    let err = ed.refillet(arc, 40.0).unwrap_err().to_string();
    assert!(err.contains("its inner face would vanish"), "{err}");
    let err = ed.refillet(arc, 1200.0).unwrap_err().to_string();
    assert!(err.contains(&format!("cuts through opening {o}")), "{err}");
    // A drag of the arc stops short of both.
    ed.doc.begin();
    assert!(!ed.drag_fillet(arc, 40.0));
    assert!(!ed.drag_fillet(arc, 1200.0));
    ed.doc.rollback();
    ed.sync();
    assert_eq!(ed.doc.len(), len);
    assert_eq!(door_at(&ed, o), was);
    // One that fits is fine.
    ed.refillet(arc, 600.0).unwrap();
    assert_eq!(ed.out.notice, None);
    assert_eq!(face_radii(&ed, l), vec![550.0, 650.0]);
    assert_clean(&mut ed);
}

#[test]
fn a_cut_away_from_a_door_keeps_its_measure() {
    let (mut ed, _, _, o) = l_and_t();
    // An offset by expression, from the segment's start.
    let from_start = OpeningAt::From {
        end: SegEnd::Start,
        offset: 1000.0,
        expr: Some("500*2".into()),
    };
    place_at(&mut ed, o, from_start.clone());
    let was = door_at(&ed, o);
    // Split past the door: its start stays, and so does its measure.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 2500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.doc.opening(o).unwrap().at, from_start);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn a_cut_at_a_doors_far_end_keeps_it_centred() {
    let (mut ed, _, _, o) = l_and_t();
    place_at(&mut ed, o, OpeningAt::Centred);
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1050.0));
    // The round moves the segment's start, not its end: the door, measured from the end
    // that stayed, stays where it was.
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert!(matches!(
        ed.doc.opening(o).unwrap().at,
        OpeningAt::From {
            end: SegEnd::End,
            expr: None,
            ..
        }
    ));
}

#[test]
fn a_door_measured_from_the_end_that_stays_keeps_its_measure() {
    let (mut ed, _, _, o) = l_and_t();
    // 3000 long, 900 wide, its first jamb at 1000: 1100 from the end.
    let from_end = OpeningAt::From {
        end: SegEnd::End,
        offset: 1100.0,
        expr: Some("1100".into()),
    };
    place_at(&mut ed, o, from_end.clone());
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1000.0));
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.doc.opening(o).unwrap().at, from_end);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn an_inner_corner_rounds_the_same_centreline_corner() {
    let (mut ed, l, ..) = l_and_t();
    let inner = v(4000.0 - T / 2.0, T / 2.0);
    round_corner(&mut ed, ToolKind::Fillet, inner, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 3);
}

#[test]
fn a_walls_free_end_has_no_corner_to_round() {
    let (mut ed, l, ..) = l_and_t();
    // The L's start, capped.
    tool_click(&mut ed, ToolKind::Fillet, v(0.0, -T / 2.0));
    assert_eq!(
        ed.out.notice.as_deref(),
        Some("Fillet: a wall's free end has no corner")
    );
    assert_eq!(ed.wall_curves(l).len(), 2);
}

// ----- Who may decide -------------------------------------------------------------------

/// What only these may decide by: who owns an entity, and what a pick of a wall or an opening
/// selects.
const DECIDES: [&str; 6] = [
    "Owner::Centre",
    "Owner::Wall",
    "Owner::Opening",
    ".by_wall(",
    "wall_pick_set(",
    "opening_pick_set(",
];

/// The files that may, and why. Anything else asks [`Editor::build_at`] (#589).
const MAY: [(&str, &str); 6] = [
    ("drift-edit/src/build.rs", "the query itself"),
    ("drift-edit/src/walls.rs", "what a wall is"),
    ("drift-edit/src/openings.rs", "what an opening is"),
    ("drift-edit/src/editor/items.rs", "rendering"),
    ("drift-edit/src/frame_items.rs", "rendering"),
    ("drift-app/src/app/view.rs", "rendering: relation glyphs"),
];

/// Whether a file holds only tests.
fn only_tests(path: &str) -> bool {
    let stem = path.rsplit('/').next().unwrap_or(path);
    path.contains("tests/")
        || path.contains("_props/")
        || stem.ends_with("tests.rs")
        || stem.ends_with("_props.rs")
        || stem.starts_with("perf_")
}

/// The lines of a file that aren't its test module or comments, numbered from 1.
fn code(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let end = (1..lines.len())
        .find(|k| {
            lines[k - 1] == "#[cfg(test)]"
                && lines[*k].starts_with("mod ")
                && lines[*k].ends_with('{')
        })
        .unwrap_or(lines.len());
    (1..).zip(lines).take(end).filter_map(|(n, l)| {
        let l = l.split("//").next().unwrap_or(l);
        (!l.trim().is_empty()).then_some((n, l))
    })
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn tools_and_edits_ask_build_at_rather_than_owners() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for c in ["drift-edit/src", "drift-app/src"] {
        sources(&crates.join(c), &mut files);
    }
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in &files {
        let name = f.strip_prefix(crates).unwrap();
        let name = name.to_string_lossy().replace('\\', "/");
        if only_tests(&name) {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        for (n, line) in code(&text) {
            if DECIDES.iter().any(|d| line.contains(d)) {
                let at = format!("{name}:{n}: {}", line.trim());
                found.entry(name.clone()).or_default().push(at);
            }
        }
    }
    // (A file that no longer needs to comes off the list.)
    for (name, why) in MAY {
        assert!(
            found.remove(name).is_some(),
            "{name} ({why}) doesn't: take it off"
        );
    }
    let others: Vec<String> = found.into_values().flatten().collect();
    assert!(
        others.is_empty(),
        "ask Editor::build_at (see build.rs) instead:\n{}",
        others.join("\n")
    );
}

#[test]
fn the_rule_reads_code_and_not_tests_or_comments() {
    let text = "// Owner::Wall\nlet a = 1; // .by_wall(\nb.by_wall(id);\n#[cfg(test)]\nmod t {\n\
                Owner::Wall\n}";
    let hits: Vec<usize> = code(text)
        .filter(|(_, l)| DECIDES.iter().any(|d| l.contains(d)))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(hits, [3]);
    assert!(only_tests("drift-edit/src/tools/wall_tests.rs"));
    assert!(only_tests("drift-app/src/ui_tests/smoke/walls.rs"));
    assert!(!only_tests("drift-edit/src/tools/wall.rs"));
}

/// The relation offered as `label`, as it would be applied.
fn relation(ed: &Editor, label: &str) -> Option<Vec<Constraint>> {
    let options = ed.relation_options();
    options
        .into_iter()
        .find(|o| o.label == label)
        .map(|o| o.constraints)
}

/// The curves the drawing's relations are on.
fn related(ed: &Editor) -> BTreeSet<EntityId> {
    let all = ed.doc.constraints().flat_map(|(_, c)| c.entities());
    all.filter(|e| ed.doc.get(*e).is_some_and(|e| !e.kind.is_point()))
        .collect()
}

/// #589: a relation on a wall picked by a click is on the segment clicked, not every
/// segment of its run.
#[test]
fn a_clicked_walls_relations_are_its_segments() {
    for at in [FACE, POCHE, CENTRE] {
        let (mut ed, l, ..) = l_and_t();
        click(&mut ed, at, PLAIN);
        assert_eq!(
            ed.selection,
            ed.wall_pick_set(l),
            "{at}: the wall is picked whole"
        );
        let seg = ed.wall_curves(l)[1];
        assert_eq!(*ed.constraint_picks(), [seg].into(), "{at}");
        let labels: Vec<_> = ed.relation_options().iter().map(|o| o.label).collect();
        for two in ["Parallel", "Perpendicular", "Collinear", "Equal"] {
            assert!(
                !labels.contains(&two),
                "{at}: {two} offered for one segment"
            );
        }
        let vertical = relation(&ed, "Vertical").expect("Vertical offered");
        assert_eq!(vertical, vec![Constraint::Vertical { line: seg }], "{at}");
        ed.add_picked_constraints("Vertical", &vertical)
            .unwrap_or_else(|e| panic!("{at}: {e:?}"));
        assert_eq!(related(&ed), [seg].into(), "{at}");
        // Fix pins that segment's points only.
        let fix = relation(&ed, "Fix").expect("Fix offered");
        let pinned: BTreeSet<_> = fix.iter().flat_map(|c| c.entities()).collect();
        let points: BTreeSet<_> = ed.doc.defining_points([seg]).into_iter().collect();
        assert_eq!(pinned, points, "{at}");
        // Its temporary dimensions' segment is the same one, and so is its Length.
        assert_eq!(ed.picked_seg(), Some((l, 1)));
        let dims: Vec<_> = ed.dimension_options().iter().map(|o| o.label).collect();
        assert_eq!(dims, ["Length"], "{at}");
    }
}

/// A wall picked whole by a box keeps today's relations: on every segment.
#[test]
fn a_boxed_walls_relations_are_on_its_run() {
    let (mut ed, l, ..) = l_and_t();
    let mut tool = ToolKind::Select.create();
    let corners = [v(-500.0, 3500.0), v(4500.0, -2500.0)].map(|at| Pointer::new(at, 5.0));
    tool.handle(Input::DragStart(corners[0], PLAIN), &mut ed);
    tool.handle(Input::Drag(corners[1]), &mut ed);
    tool.handle(Input::DragEnd(corners[1], PLAIN), &mut ed);
    ed.sync();
    assert!(ed.selected_walls().contains(&l));
    assert!(ed.picked_segs().is_empty());
    assert_eq!(*ed.constraint_picks(), ed.selection);
    // Fix pins every segment's points.
    let fix = relation(&ed, "Fix").expect("Fix offered");
    let pinned: BTreeSet<_> = fix.iter().flat_map(|c| c.entities()).collect();
    for point in ed.doc.defining_points(ed.wall_curves(l)) {
        assert!(pinned.contains(&point));
    }
}

/// Segments of two walls, clicked and Shift-clicked: a relation between them is between
/// those two segments.
#[test]
fn a_relation_between_two_clicked_walls_is_between_their_segments() {
    for (first, second) in [(FACE, v(2050.0, -1500.0)), (POCHE, v(2025.0, -1500.0))] {
        let (mut ed, l, t, _) = l_and_t();
        click(&mut ed, first, PLAIN);
        click(&mut ed, second, SHIFT);
        assert_eq!(ed.picked_segs(), [(l, 1), (t, 0)], "{first}");
        assert_eq!(ed.picked_seg(), Some((t, 0)), "the last clicked");
        let (a, b) = (ed.wall_curves(l)[1], ed.wall_curves(t)[0]);
        assert_eq!(*ed.constraint_picks(), [a, b].into(), "{first}");
        let parallel = relation(&ed, "Parallel").expect("Parallel offered");
        let on: BTreeSet<_> = parallel.iter().flat_map(|c| c.entities()).collect();
        assert_eq!(on, [a, b].into(), "{first}");
        ed.add_picked_constraints("Parallel", &parallel)
            .unwrap_or_else(|e| panic!("{first}: {e:?}"));
        assert_eq!(related(&ed), [a, b].into(), "{first}");
        // Ctrl-click the second wall away: the first's segment stays.
        click(&mut ed, second, CTRL);
        assert_eq!(ed.picked_segs(), [(l, 1)]);
        assert_eq!(*ed.constraint_picks(), [a].into());
        // Shift-click the first wall's other segment: it takes the place of the first.
        click(&mut ed, v(1000.0, 50.0), SHIFT);
        assert_eq!(ed.picked_segs(), [(l, 0)]);
    }
}

/// Shown centrelines: a click on one still picks and relates that curve alone.
#[test]
fn a_shown_centrelines_relations_are_its_own() {
    let (mut ed, l, ..) = l_and_t();
    ed.show_centrelines = true;
    click(&mut ed, CENTRE, PLAIN);
    let seg = ed.wall_curves(l)[1];
    assert_eq!(*ed.constraint_picks(), [seg].into());
    let vertical = relation(&ed, "Vertical").expect("Vertical offered");
    assert_eq!(vertical, vec![Constraint::Vertical { line: seg }]);
}

/// Select All, Select Layer and Tab pick walls with no segment clicked: they stay whole.
#[test]
fn select_all_layer_and_chain_forget_the_segments_clicked() {
    for how in ["all", "layer", "chain"] {
        let (mut ed, l, ..) = l_and_t();
        click(&mut ed, FACE, PLAIN);
        assert_eq!(ed.picked_segs(), [(l, 1)], "{how}");
        match how {
            "all" => ed.select_all(),
            "layer" => {
                let layer = ed.doc.get(ed.wall_curves(l)[0]).unwrap().layer;
                ed.select_layer(layer);
            }
            _ => {
                ed.hovered = None;
                ed.select_chain();
            }
        }
        ed.sync();
        assert!(ed.picked_segs().is_empty(), "{how}");
        for c in ed.wall_curves(l) {
            assert!(ed.constraint_picks().contains(&c), "{how}");
        }
    }
}

/// The relations listed (and cleared) on a clicked wall are its clicked segment's.
#[test]
fn a_clicked_walls_listed_relations_are_its_segments() {
    let (mut ed, l, ..) = l_and_t();
    let [first, second] = [0, 1].map(|k| ed.wall_curves(l)[k]);
    ed.doc.begin();
    let h = ed
        .doc
        .add_constraint(Constraint::Horizontal { line: first })
        .unwrap();
    let vc = ed
        .doc
        .add_constraint(Constraint::Vertical { line: second })
        .unwrap();
    ed.commit("Relations");
    click(&mut ed, FACE, PLAIN);
    let (relations, _) = ed.selection_constraints();
    assert!(relations.contains(&vc));
    assert!(!relations.contains(&h), "the other segment's");
}

/// Shift in the poché on another segment of the active wall makes that segment active.
#[test]
fn shift_in_the_poche_moves_the_active_segment() {
    let (mut ed, l, ..) = l_and_t();
    click(&mut ed, POCHE, PLAIN);
    assert_eq!(ed.active(), Some(ed.wall_curves(l)[1]));
    click(&mut ed, v(1000.0, 25.0), SHIFT);
    assert_eq!(ed.picked_segs(), [(l, 0)]);
    assert_eq!(ed.active(), Some(ed.wall_curves(l)[0]));
    // A plain face click makes its segment active too.
    click(&mut ed, FACE, PLAIN);
    assert_eq!(ed.active(), Some(ed.wall_curves(l)[1]));
}
