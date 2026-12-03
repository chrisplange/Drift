//! [`Editor::build_at`] on each part of walls and openings, and the rule that nothing else
//! decides what a pick of one means.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use drift_core::{EntityKind, Station};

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
