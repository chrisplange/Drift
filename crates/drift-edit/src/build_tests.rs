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
