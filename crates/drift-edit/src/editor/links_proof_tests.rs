//! Slice 0 of projected guides (docs/linked-views-design.md §8): the proof's tests. The demo
//! is a plan wall with a door, a guide projected from one of its jambs into an elevation
//! area below the plan, and elevation lines drawn against the guide.

use std::collections::BTreeMap;

use drift_core::{CornerKey, LayerId, OpeningId, Path, Wall, WallFace, WallId};
use proptest::prelude::*;

use super::*;

const T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A metric drawing, walls 100 mm thick, no automatic relations, doors 970 wide.
fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    door_prefs(&mut ed, 970.0);
    ed
}

fn door_prefs(ed: &mut Editor, width: f64) {
    ed.prefs.opening.family = "door.single".into();
    ed.prefs.opening.width = width;
    ed.prefs.opening.leaf = width - 70.0;
}

/// A straight wall along `pts` (one undo step), made by its centreline.
fn wall(ed: &mut Editor, pts: &[DVec2]) -> WallId {
    ed.doc.begin();
    let ids: Vec<EntityId> = pts.iter().map(|p| ed.doc.add_point(*p)).collect();
    let curves: Vec<EntityId> = ids
        .windows(2)
        .map(|w| {
            let l = ed.doc.add_line(w[0], w[1]).unwrap();
            ed.doc.set_style(l, LineKind::Construction);
            l
        })
        .collect();
    let path = ed
        .doc
        .add_path(Path {
            curves,
            closed: false,
        })
        .unwrap();
    let w = ed
        .doc
        .add_wall(Wall::new(path, T, LayerId::DEFAULT))
        .unwrap();
    assert!(ed.commit("Wall"));
    w
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> (EntityId, EntityId, EntityId) {
    ed.doc.begin();
    let pa = ed.doc.add_point(a);
    let pb = ed.doc.add_point(b);
    let l = ed.doc.add_line(pa, pb).unwrap();
    assert!(ed.commit("Line"));
    (l, pa, pb)
}

/// The source frame of the demo: the plan's x axis.
const S: (DVec2, DVec2) = (DVec2::ZERO, DVec2::X);
/// The target frame: an elevation 4 m below the plan, at the same x.
const TF: (DVec2, DVec2) = (DVec2::new(0.0, -4000.0), DVec2::X);
const REACH: [f64; 2] = [0.0, 3000.0];

/// The demo's plan: a 4 m wall and a 970 door centred on it (jambs at x 1515 and 2485).
fn plan() -> (Editor, WallId, OpeningId) {
    let mut ed = editor();
    let w = wall(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let o = ed.place_opening(w, 0, 1515.0).expect("a door");
    (ed, w, o)
}

/// The demo's link: jamb 1 at the left face (x 2485, y 50) projected to x 2485 in the
/// elevation.
fn jamb_link(ed: &mut Editor, o: OpeningId) -> GuideMade {
    ed.add_proof_link(
        LinkSource::Jamb {
            opening: o,
            n: 1,
            face: WallFace::Left,
        },
        S,
        TF,
        REACH,
    )
    .unwrap()
}

/// The demo: plan, link, and in the elevation a line `l` on the guide (Collinear) and a
/// line whose start is held 50 from it (`PointLineDistance`).
struct Demo {
    ed: Editor,
    w: WallId,
    o: OpeningId,
    guide: GuideMade,
    l: (EntityId, EntityId, EntityId),
    l2: (EntityId, EntityId, EntityId),
}

fn demo() -> Demo {
    let (mut ed, w, o) = plan();
    let guide = jamb_link(&mut ed, o);
    let l = line(&mut ed, v(2485.0, -3500.0), v(2485.0, -1500.0));
    let l2 = line(&mut ed, v(2535.0, -3000.0), v(3000.0, -3000.0));
    ed.add_constraints(
        "Collinear",
        &[Constraint::Collinear {
            a: guide.line,
            b: l.0,
        }],
    )
    .unwrap();
    ed.add_dimension(
        Constraint::PointLineDistance {
            point: l2.1,
            line: guide.line,
            value: 50.0,
        },
        None,
    )
    .unwrap();
    Demo {
        ed,
        w,
        o,
        guide,
        l,
        l2,
    }
}

/// Every point, by id, to the bit.
fn bits(ed: &Editor) -> BTreeMap<EntityId, (u64, u64)> {
    ed.doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Point(p) => Some((id, (p.x.to_bits(), p.y.to_bits()))),
            _ => None,
        })
        .collect()
}

/// Add a dimension at its current measurement.
fn dim(ed: &mut Editor, c: Constraint) -> ConstraintId {
    let value = drift_solver::measure(&ed.doc, &c).expect("a measurement");
    ed.add_dimension(c.with_value(value), None).unwrap()
}

/// Add a dimension at its current measurement past the editor's checks, as a file or a
/// script could hold it (the editor refuses one that ties a target to the plan, §5.3).
fn dim_unchecked(ed: &mut Editor, c: Constraint) -> ConstraintId {
    let value = drift_solver::measure(&ed.doc, &c).expect("a measurement");
    assert_eq!(
        ed.add_dimension(c.with_value(value), None)
            .unwrap_err()
            .to_string(),
        super::links::TIES_PLAN,
        "the editor refuses it"
    );
    ed.doc.begin();
    let id = ed.doc.add_constraint(c.with_value(value)).unwrap();
    let tx = ed.doc.commit("Dimension");
    ed.history.push(tx);
    ed.sync();
    id
}

fn at(ed: &Editor, id: EntityId) -> DVec2 {
    ed.doc.point(id).unwrap()
}

fn same_bits(a: DVec2, b: DVec2) -> bool {
    a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
}

/// Every guide is at its formula to the bit, or its link is broken.
fn guides_at_formula(ed: &Editor) -> Result<(), String> {
    for (i, l) in ed.proof_links().iter().enumerate() {
        if !l.guide.ids().iter().all(|id| ed.doc.contains(*id)) {
            continue;
        }
        match ed.link_source_at(l) {
            None => {
                if !l.broken {
                    return Err(format!("link {i}: its source is gone but it isn't broken"));
                }
            }
            Some(p) => {
                let (ea, eb) = l.guide_ends(p);
                if l.broken {
                    return Err(format!("link {i}: broken with its source at {p}"));
                }
                if !same_bits(at(ed, l.guide.a), ea) || !same_bits(at(ed, l.guide.b), eb) {
                    return Err(format!(
                        "link {i}: guide at {} {}, its formula {ea} {eb}",
                        at(ed, l.guide.a),
                        at(ed, l.guide.b)
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Test 1: After a width edit the guide is at its formula to the bit, with the same ids.
#[test]
fn guide_sits_at_its_formula_after_a_width_edit() {
    let (mut ed, _, o) = plan();
    let g = jamb_link(&mut ed, o);
    let jamb = ed.link_source_at(&ed.proof_links()[0]).unwrap();
    assert!((jamb - v(2485.0, 50.0)).length() < 1e-9, "{jamb}");
    assert!((at(&ed, g.a) - v(2485.0, -4000.0)).length() < 1e-9);
    ed.set_opening_width(o, "1200").unwrap();
    let jamb = ed.link_source_at(&ed.proof_links()[0]).unwrap();
    assert!((jamb - v(2600.0, 50.0)).length() < 1e-9, "{jamb}");
    guides_at_formula(&ed).unwrap();
    assert_eq!(ed.proof_links()[0].guide, g, "the guide keeps its ids");
    assert!(ed.doc.contains(g.line));
    assert!((at(&ed, g.a).x - 2600.0).abs() < 1e-9);
}

/// Test 2: The demo: typing an opening's width in plan moves the elevation line drawn against
/// the jamb's guide, in one undo step; undo restores every bit, redo every bit after.
#[test]
fn typing_a_width_moves_the_elevation_line_in_one_undo_step() {
    let Demo {
        mut ed,
        o,
        l,
        l2,
        guide,
        ..
    } = demo();
    let before = bits(&ed);
    let depth = ed.history.undo_depth();
    let (la, lb) = (at(&ed, l.1), at(&ed, l.2));
    ed.set_opening_width(o, "1200").unwrap();
    assert_eq!(ed.doc.opening(o).unwrap().width, 1200.0);
    assert_eq!(ed.history.undo_depth(), depth + 1, "one undo step");
    // The line on the guide moved 115 across, not along.
    for (now, was) in [(at(&ed, l.1), la), (at(&ed, l.2), lb)] {
        assert!((now.x - (was.x + 115.0)).abs() < 1e-6, "{now} from {was}");
        assert!((now.y - was.y).abs() < 1e-6, "{now} from {was}");
    }
    // The other line is still 50 from the guide.
    let d = drift_solver::measure(
        &ed.doc,
        &Constraint::PointLineDistance {
            point: l2.1,
            line: guide.line,
            value: 0.0,
        },
    )
    .unwrap();
    assert!((d - 50.0).abs() < 1e-6, "{d}");
    assert!(ed.links_unmet().is_empty());
    guides_at_formula(&ed).unwrap();
    let after = bits(&ed);
    assert!(ed.undo());
    assert_eq!(bits(&ed), before, "undo restores every bit");
    assert!(ed.redo());
    assert_eq!(bits(&ed), after, "redo restores every bit");
}

/// The near door's corners and symbol points, to the bit, by key.
fn opening_points(ed: &Editor, w: WallId, o: OpeningId) -> Vec<(u64, u64)> {
    let wall = ed.doc.wall(w).unwrap();
    let mut out: Vec<(u64, u64)> = wall
        .made
        .points
        .iter()
        .filter(|(k, _)| {
            matches!(k, CornerKey::Own(e, _) if matches!(e.at, drift_core::Station::Jamb(x, _) if x == o))
        })
        .map(|(_, id)| at(ed, *id))
        .map(|p| (p.x.to_bits(), p.y.to_bits()))
        .collect();
    out.extend(
        ed.doc
            .opening(o)
            .unwrap()
            .made
            .entities()
            .filter_map(|id| ed.doc.point(id).ok())
            .map(|p| (p.x.to_bits(), p.y.to_bits())),
    );
    out
}

/// Test 3: An edit of openings alone still skips the first solve (a dimension an earlier edit
/// left unmet stays unmet, the other door stays put) and still solves the target.
#[test]
fn openings_only_edit_still_skips_stage_one() {
    let mut ed = editor();
    let w = wall(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let near_end = ed.place_opening(w, 0, 2715.0).unwrap();
    let edited = ed.place_opening(w, 0, 515.0).unwrap();
    let g = jamb_link(&mut ed, edited);
    let jx = at(&ed, g.a).x;
    let l = line(&mut ed, v(jx, -3500.0), v(jx, -1500.0));
    ed.add_constraints("Collinear", &[Constraint::Collinear { a: g.line, b: l.0 }])
        .unwrap();
    let c = ed.doc.wall(w).unwrap().centre;
    let centre = ed.doc.path(c).unwrap().curves[0];
    let EntityKind::Line { a, b } = ed.doc.get(centre).unwrap().kind else {
        panic!()
    };
    ed.add_dimension(
        Constraint::Distance {
            a,
            b,
            value: 4000.0,
        },
        None,
    )
    .unwrap();
    // The end moved and the walls followed, with no solve.
    ed.doc.begin();
    ed.doc.set_point(b, v(3960.0, 0.0)).unwrap();
    ed.follow_walls();
    let tx = ed.doc.commit("Move end unsolved");
    ed.history.push(tx);
    ed.sync();
    guides_at_formula(&ed).unwrap();
    let other = opening_points(&ed, w, near_end);
    let end = at(&ed, b);
    let lx = at(&ed, l.1).x;
    ed.set_opening_width(edited, "1200").unwrap();
    assert!(same_bits(at(&ed, b), end), "the unmet dimension was solved");
    assert_eq!(
        opening_points(&ed, w, near_end),
        other,
        "the other door moved"
    );
    guides_at_formula(&ed).unwrap();
    assert!(
        (at(&ed, l.1).x - (lx + 115.0)).abs() < 1e-6,
        "the target didn't follow: {} from {lx}",
        at(&ed, l.1).x
    );
}

/// Test 4: The solver never moves a guide: not in the stage that solves the target, nor when a
/// dimension from the guide to the target is typed.
#[test]
fn the_solver_never_moves_a_guide() {
    let Demo {
        mut ed,
        o,
        guide,
        l2,
        ..
    } = demo();
    ed.set_opening_width(o, "1200").unwrap();
    guides_at_formula(&ed).unwrap();
    let held = (at(&ed, guide.a), at(&ed, guide.b));
    let d = dim(
        &mut ed,
        Constraint::Distance {
            a: guide.a,
            b: l2.2,
            value: 0.0,
        },
    );
    ed.set_dimension(d, 1500.0).unwrap();
    assert!(same_bits(at(&ed, guide.a), held.0) && same_bits(at(&ed, guide.b), held.1));
    let now = at(&ed, l2.2).distance(at(&ed, guide.a));
    assert!(
        (now - 1500.0).abs() < 1e-6,
        "the target took the dimension: {now}"
    );
    guides_at_formula(&ed).unwrap();
}

/// Test 4b: Known gap, until slice 1: a merge relation on a guide (Vertical merges its points'
/// x into one parameter) lets the solver move it. The solver fixes a merged group at its
/// first pin and skips later pins with constraint id 0 (a locked layer's) silently
/// (system.rs, the cid-0 group skip), so a guide the formula puts a hair off vertical is
/// moved. The editor refuses a relation on a guide alone as redundant (a guide is fully
/// pinned), so the Vertical goes in as a file or a script could have it.
#[test]
#[ignore = "known gap until slice 1: the cid-0 group skip lets a merge move a guide"]
fn a_vertical_on_a_guide_never_moves_it() {
    let (mut ed, _, o) = plan();
    let tilt = 1e-9f64;
    let g = ed
        .add_proof_link(
            LinkSource::Jamb {
                opening: o,
                n: 1,
                face: WallFace::Left,
            },
            S,
            (TF.0, DVec2::new(tilt.cos(), tilt.sin())),
            REACH,
        )
        .unwrap();
    let (ga, gb) = (at(&ed, g.a), at(&ed, g.b));
    let l = line(&mut ed, ga + v(0.0, 500.0), ga + (gb - ga) * 0.8);
    ed.add_constraints("Collinear", &[Constraint::Collinear { a: g.line, b: l.0 }])
        .unwrap();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Vertical { line: g.line })
        .unwrap();
    assert!(ed.commit("Vertical"));
    ed.set_opening_width(o, "1200").unwrap();
    guides_at_formula(&ed).unwrap();
    assert_eq!(ed.links_guides_moved, 0, "a solve moved the guide");
    // The target is on the guide.
    let (ga, gb) = (at(&ed, g.a), at(&ed, g.b));
    let off = |p: DVec2| (p - ga).perp_dot((gb - ga).normalize()).abs();
    assert!(off(at(&ed, l.1)) < 1e-6 && off(at(&ed, l.2)) < 1e-6);
}

/// The plan's state by key, to the bit: every wall's corners and centreline points and
/// every opening's record.
fn plan_state(ed: &Editor) -> (Vec<String>, Vec<(u64, u64)>) {
    let mut keys = Vec::new();
    let mut pts = Vec::new();
    for (w, wall) in ed.doc.walls() {
        for (k, id) in &wall.made.points {
            let p = at(ed, *id);
            keys.push(format!("{w:?} {k:?}"));
            pts.push((p.x.to_bits(), p.y.to_bits()));
        }
        let curves = ed.doc.path(wall.centre).unwrap().curves.clone();
        for id in ed.doc.defining_points(curves) {
            let p = at(ed, id);
            keys.push(format!("{w:?} centre {id:?}"));
            pts.push((p.x.to_bits(), p.y.to_bits()));
        }
    }
    for (o, op) in ed.doc.openings() {
        keys.push(format!("{o:?} {:?} {:?} {:?}", op.width, op.at, op.seg));
        for id in op.made.entities() {
            if let Ok(p) = ed.doc.point(id) {
                pts.push((p.x.to_bits(), p.y.to_bits()));
            }
        }
    }
    (keys, pts)
}

/// Test 5: No plan coordinate changes because of a link: the same edits on the plan without the
/// link and target give the plan to the bit.
#[test]
fn no_plan_coordinate_changes_because_of_a_link() {
    let Demo { mut ed, o, .. } = demo();
    let (mut bare, _, o2) = plan();
    assert_eq!(plan_state(&ed), plan_state(&bare));
    for text in ["1200", "800", "1500"] {
        ed.set_opening_width(o, text).unwrap();
        bare.set_opening_width(o2, text).unwrap();
        assert_eq!(plan_state(&ed), plan_state(&bare), "after {text}");
    }
    let (u0, _) = ed.opening_span(o).unwrap();
    for (ed, o) in [(&mut ed, o), (&mut bare, o2)] {
        ed.doc.begin();
        ed.slide_opening(o, u0 - 333.0);
        assert!(ed.commit("Move opening"));
    }
    assert_eq!(plan_state(&ed), plan_state(&bare), "after a slide");
    guides_at_formula(&ed).unwrap();
}

/// The demo, with the line on the guide also held by a horizontal distance from a fixed
/// point: when the guide moves, the target can't follow. (The editor refuses that distance
/// as redundant while the guide is where it is, so it goes in as a file or a script could
/// have it: consistent now, over-defining the target once the guide moves.)
fn held_demo() -> (Demo, ConstraintId) {
    let mut d = demo();
    d.ed.doc.begin();
    let fixed = d.ed.doc.add_point(v(1000.0, -3500.0));
    d.ed.doc
        .add_constraint(Constraint::Fix {
            point: fixed,
            at: v(1000.0, -3500.0),
        })
        .unwrap();
    let hd =
        d.ed.doc
            .add_constraint(Constraint::HorizontalDistance {
                a: fixed,
                b: d.l.1,
                value: 1485.0,
            })
            .unwrap();
    assert!(d.ed.commit("Over-define the target"));
    assert!(d.ed.analysis().conflicts.is_empty());
    (d, hd)
}

/// Test 6: Decision 1: a source edit its target can't follow stands; the guide moves; the target
/// keeps its last shape to the bit; the unmet relations are reported; one undo step, and
/// undo restores every bit.
#[test]
fn a_target_that_cannot_follow_keeps_its_shape() {
    let (
        Demo {
            mut ed,
            o,
            l,
            guide,
            ..
        },
        _,
    ) = held_demo();
    let before = bits(&ed);
    let depth = ed.history.undo_depth();
    let target = (at(&ed, l.1), at(&ed, l.2));
    ed.out.notice = None;
    ed.set_opening_width(o, "1200").unwrap();
    assert_eq!(
        ed.doc.opening(o).unwrap().width,
        1200.0,
        "the plan edit stands"
    );
    assert_eq!(ed.history.undo_depth(), depth + 1, "one undo step");
    guides_at_formula(&ed).unwrap();
    assert!(
        (at(&ed, guide.a).x - 2600.0).abs() < 1e-9,
        "the guide moved"
    );
    assert!(
        same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1),
        "the target kept its shape"
    );
    assert!(!ed.links_unmet().is_empty(), "unmet relations reported");
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("can't follow")),
        "{:?}",
        ed.out.notice
    );
    // What the drawing's analysis says too: the target's relations conflict.
    assert!(
        ed.links_unmet()
            .iter()
            .any(|c| ed.analysis().conflicts.contains(c)),
        "{:?} {:?}",
        ed.links_unmet(),
        ed.analysis().conflicts
    );
    assert!(ed.undo());
    assert_eq!(bits(&ed), before, "undo restores every bit");
}

/// Test 7: After decision 1, a later edit elsewhere leaves the held target alone (fix E: the
/// whole-drawing solve leaves out the held parts), and an undo of it all gives the drawing
/// back.
#[test]
fn a_later_edit_leaves_a_held_target_alone() {
    let (Demo { mut ed, o, l, .. }, _) = held_demo();
    let start = bits(&ed);
    let depth = ed.history.undo_depth();
    ed.set_opening_width(o, "1200").unwrap();
    let target = (at(&ed, l.1), at(&ed, l.2));
    assert!(!ed.links_unmet().is_empty());
    let m = line(&mut ed, v(6000.0, 0.0), v(7000.0, 30.0));
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: m.0 }])
        .unwrap();
    let (ma, mb) = (at(&ed, m.1), at(&ed, m.2));
    assert!((ma.y - mb.y).abs() < 1e-9, "the later edit was made");
    assert!(
        same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1),
        "the held target moved: {} {} from {} {}",
        at(&ed, l.1),
        at(&ed, l.2),
        target.0,
        target.1
    );
    assert!(!ed.links_unmet().is_empty(), "still held");
    // Back to a width the target can follow: it follows, and is no longer held.
    ed.set_opening_width(o, "970").unwrap();
    guides_at_formula(&ed).unwrap();
    assert!(ed.links_unmet().is_empty(), "{:?}", ed.links_unmet());
    while ed.history.undo_depth() > depth {
        ed.undo();
    }
    assert_eq!(bits(&ed), start);
}

/// Whether `p` is on the guide's line (to 1e-6).
fn on_guide(ed: &Editor, g: GuideMade, p: DVec2) -> bool {
    let (ga, gb) = (at(ed, g.a), at(ed, g.b));
    (p - ga).perp_dot((gb - ga).normalize()).abs() < 1e-6
}

/// Test 7b: After decision 1, deleting the relation in the way frees the target: it follows
/// its guide in that step, is no longer held, and nothing conflicts. Undo holds it again.
#[test]
fn deleting_the_relation_in_the_way_frees_the_target() {
    let (
        Demo {
            mut ed,
            o,
            l,
            guide,
            ..
        },
        hd,
    ) = held_demo();
    ed.set_opening_width(o, "1200").unwrap();
    assert!(!ed.links_unmet().is_empty());
    let held = bits(&ed);
    ed.remove_constraint(hd);
    assert!(ed.doc.constraint(hd).is_none());
    assert!(
        on_guide(&ed, guide, at(&ed, l.1)) && on_guide(&ed, guide, at(&ed, l.2)),
        "the target didn't follow: {} {}",
        at(&ed, l.1),
        at(&ed, l.2)
    );
    assert!((at(&ed, l.1).x - 2600.0).abs() < 1e-6);
    assert!(ed.links_unmet().is_empty(), "{:?}", ed.links_unmet());
    assert!(
        ed.analysis().conflicts.is_empty(),
        "{:?}",
        ed.analysis().conflicts
    );
    guides_at_formula(&ed).unwrap();
    assert!(ed.undo());
    assert_eq!(bits(&ed), held, "undo restores every bit");
    assert!(!ed.links_unmet().is_empty(), "undo holds the target again");
}

/// Test 7c: After decision 1, typing a value into the held target's own dimension that it can
/// meet moves it onto its guide (not an Ok that moves nothing).
#[test]
fn typing_a_value_the_held_target_can_meet_moves_it() {
    let (
        Demo {
            mut ed,
            o,
            l,
            guide,
            ..
        },
        hd,
    ) = held_demo();
    ed.set_opening_width(o, "1200").unwrap();
    assert!(!ed.links_unmet().is_empty());
    ed.set_dimension(hd, 1600.0).unwrap();
    assert_eq!(ed.doc.constraint(hd).and_then(|c| c.value()), Some(1600.0));
    assert!(
        (at(&ed, l.1).x - 2600.0).abs() < 1e-6 && on_guide(&ed, guide, at(&ed, l.2)),
        "the target didn't take the value: {} {}",
        at(&ed, l.1),
        at(&ed, l.2)
    );
    assert!(ed.links_unmet().is_empty(), "{:?}", ed.links_unmet());
    assert!(ed.analysis().conflicts.is_empty());
}

/// The demo with its decision-1 hold made by a point on a locked layer instead of a fixed
/// one: moving that point (an entity edit, no relation touched) can free the target.
fn pinned_held_demo() -> (Demo, EntityId) {
    let mut d = demo();
    d.ed.doc.begin();
    let pins = d.ed.doc.add_layer(drift_core::Layer {
        locked: true,
        ..drift_core::Layer::new("Pins")
    });
    let q = d.ed.doc.add_point(v(1000.0, -3500.0));
    d.ed.doc.set_entity_layer(q, pins).unwrap();
    d.ed.doc
        .add_constraint(Constraint::HorizontalDistance {
            a: q,
            b: d.l.1,
            value: 1485.0,
        })
        .unwrap();
    assert!(d.ed.commit("Over-define the target"));
    assert!(d.ed.analysis().conflicts.is_empty());
    (d, q)
}

/// Test 7d: A held part the edit touched (here a point of it moved, no relation touched) is
/// solved again: the target follows its guide.
#[test]
fn moving_a_point_of_the_held_part_solves_it_again() {
    let (
        Demo {
            mut ed,
            o,
            l,
            guide,
            ..
        },
        q,
    ) = pinned_held_demo();
    ed.set_opening_width(o, "1200").unwrap();
    assert!(!ed.links_unmet().is_empty(), "held");
    assert!((at(&ed, l.1).x - 2485.0).abs() < 1e-9);
    ed.doc.begin();
    ed.doc.set_point(q, v(1115.0, -3500.0)).unwrap();
    assert!(ed.commit("Move the pin"));
    assert!(
        (at(&ed, l.1).x - 2600.0).abs() < 1e-6 && on_guide(&ed, guide, at(&ed, l.2)),
        "the held target wasn't solved: {} {}",
        at(&ed, l.1),
        at(&ed, l.2)
    );
    assert!(ed.links_unmet().is_empty(), "{:?}", ed.links_unmet());
}

/// Test 7e: While a target is held, an edit elsewhere that runs the editor's whole-drawing
/// solve (resizing a circle) leaves it alone too.
#[test]
fn resizing_a_circle_leaves_a_held_target_alone() {
    let (Demo { mut ed, o, l, .. }, _) = held_demo();
    ed.set_opening_width(o, "1200").unwrap();
    assert!(!ed.links_unmet().is_empty());
    ed.doc.begin();
    let c0 = ed.doc.add_point(v(8000.0, -2000.0));
    let circle = ed.doc.add_circle(c0, 100.0).unwrap();
    assert!(ed.commit("Circle"));
    let target = (at(&ed, l.1), at(&ed, l.2));
    ed.doc.begin();
    assert!(ed.drag_radius(circle, 300.0));
    assert!(ed.commit("Resize"));
    assert!(
        same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1),
        "the held target moved: {} {} from {} {}",
        at(&ed, l.1),
        at(&ed, l.2),
        target.0,
        target.1
    );
    assert!(!ed.links_unmet().is_empty(), "still held");
}

/// Test 7f: Undo and redo give the links' state back with the drawing: a redo of the edit that
/// held a target holds it again, an undo of it frees it.
#[test]
fn undo_and_redo_give_back_the_hold() {
    let (Demo { mut ed, o, l, .. }, _) = held_demo();
    ed.set_opening_width(o, "1200").unwrap();
    assert!(!ed.links_unmet().is_empty());
    assert!(ed.undo());
    assert!(ed.links_unmet().is_empty(), "{:?}", ed.links_unmet());
    assert!(ed.redo());
    assert!(!ed.links_unmet().is_empty(), "redo holds it again");
    // And held, it stays put through an edit elsewhere.
    let target = (at(&ed, l.1), at(&ed, l.2));
    let m = line(&mut ed, v(6000.0, 0.0), v(7000.0, 30.0));
    ed.add_constraints("Horizontal", &[Constraint::Horizontal { line: m.0 }])
        .unwrap();
    assert!(same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1));
}

/// Test 8b: Undo and redo give `broken` back with the drawing: undoing the mend leaves the
/// guide broken again, redoing it mends it.
#[test]
fn undo_gives_back_a_broken_guide() {
    let Demo { mut ed, o, .. } = demo();
    let var = ed
        .add_variable("dw", "970", drift_core::Kind::Length)
        .unwrap();
    ed.set_opening_width(o, "dw").unwrap();
    ed.set_variable(var, "5000").unwrap();
    assert!(ed.proof_links()[0].broken);
    ed.set_variable(var, "1200").unwrap();
    assert!(!ed.proof_links()[0].broken);
    assert!(ed.undo());
    assert!(ed.link_source_at(&ed.proof_links()[0]).is_none());
    assert!(ed.proof_links()[0].broken, "undo breaks it again");
    guides_at_formula(&ed).unwrap();
    assert!(ed.undo());
    assert!(!ed.proof_links()[0].broken, "undo of the break mends it");
    guides_at_formula(&ed).unwrap();
    assert!(ed.redo());
    assert!(ed.proof_links()[0].broken);
    guides_at_formula(&ed).unwrap();
    assert!(ed.redo());
    assert!(!ed.proof_links()[0].broken);
    guides_at_formula(&ed).unwrap();
}

/// Test 9b: A chained link (§5.2 stage 5): a guide projected from a point of the first target
/// follows it in the next round, and the second target follows that guide; nothing is refused.
#[test]
fn a_chained_link_follows_in_the_next_round() {
    let Demo { mut ed, o, l, .. } = demo();
    let g2 = ed
        .add_proof_link(
            LinkSource::Point(l.1),
            S,
            (DVec2::new(0.0, -8000.0), DVec2::X),
            REACH,
        )
        .unwrap();
    let x = at(&ed, g2.a).x;
    let m = line(&mut ed, v(x, -7500.0), v(x, -5500.0));
    ed.add_constraints("Collinear", &[Constraint::Collinear { a: g2.line, b: m.0 }])
        .unwrap();
    let before = bits(&ed);
    ed.out.notice = None;
    ed.set_opening_width(o, "1200").unwrap();
    assert_eq!(ed.links_refused, 0, "{:?}", ed.out.notice);
    assert!(ed.out.notice.is_none(), "{:?}", ed.out.notice);
    guides_at_formula(&ed).unwrap();
    assert!((at(&ed, l.1).x - 2600.0).abs() < 1e-6, "{}", at(&ed, l.1));
    assert!((at(&ed, g2.a).x - 2600.0).abs() < 1e-6, "{}", at(&ed, g2.a));
    for p in [m.1, m.2] {
        assert!(
            on_guide(&ed, g2, at(&ed, p)),
            "the chained target didn't follow: {}",
            at(&ed, p)
        );
    }
    assert!(ed.links_unmet().is_empty());
    assert!(ed.undo());
    assert_eq!(bits(&ed), before);
}

/// Test 9c: A refusal and a failure in one commit are both told: one part's notice doesn't
/// hide the other's.
#[test]
fn a_refusal_and_a_failure_are_both_told() {
    let (Demo { mut ed, w, o, .. }, _) = held_demo();
    let g2 = ed
        .add_proof_link(
            LinkSource::Jamb {
                opening: o,
                n: 0,
                face: WallFace::Left,
            },
            S,
            (DVec2::new(0.0, -8000.0), DVec2::X),
            REACH,
        )
        .unwrap();
    let x = at(&ed, g2.a).x;
    let m = line(&mut ed, v(x, -7500.0), v(x, -5500.0));
    ed.add_constraints("Collinear", &[Constraint::Collinear { a: g2.line, b: m.0 }])
        .unwrap();
    let c = ed.doc.wall(w).unwrap().centre;
    let centre = ed.doc.path(c).unwrap().curves[0];
    let EntityKind::Line { a, .. } = ed.doc.get(centre).unwrap().kind else {
        panic!()
    };
    dim_unchecked(
        &mut ed,
        Constraint::Distance {
            a,
            b: m.2,
            value: 0.0,
        },
    );
    ed.out.notice = None;
    ed.set_opening_width(o, "1200").unwrap();
    assert!(ed.links_refused > 0);
    assert!(!ed.links_unmet().is_empty());
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(
        notice.contains("can't follow") && notice.contains("tied to the plan"),
        "{notice}"
    );
}

/// Test 4c: The guard for the cid-0 gap: when a target's solve moves a guide (a merge relation
/// on it, test 4b), the part is put back as it was and reported as unmet, not left solved
/// against a moved guide.
#[test]
fn a_solve_that_moves_a_guide_is_put_back() {
    let (mut ed, _, o) = plan();
    let tilt = 1e-9f64;
    let g = ed
        .add_proof_link(
            LinkSource::Jamb {
                opening: o,
                n: 1,
                face: WallFace::Left,
            },
            S,
            (TF.0, DVec2::new(tilt.cos(), tilt.sin())),
            REACH,
        )
        .unwrap();
    let (ga, gb) = (at(&ed, g.a), at(&ed, g.b));
    let l = line(&mut ed, ga + v(0.0, 500.0), ga + (gb - ga) * 0.8);
    ed.add_constraints("Collinear", &[Constraint::Collinear { a: g.line, b: l.0 }])
        .unwrap();
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Vertical { line: g.line })
        .unwrap();
    assert!(ed.commit("Vertical"));
    let moved_before = ed.links_guides_moved;
    let target = (at(&ed, l.1), at(&ed, l.2));
    ed.out.notice = None;
    ed.set_opening_width(o, "1200").unwrap();
    assert!(
        ed.links_guides_moved > moved_before,
        "the case wasn't reached"
    );
    guides_at_formula(&ed).unwrap();
    assert!(
        same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1),
        "the target was left solved against a moved guide: {} {} from {} {}",
        at(&ed, l.1),
        at(&ed, l.2),
        target.0,
        target.1
    );
    assert!(!ed.links_unmet().is_empty());
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(
        notice.contains("can't follow") && !notice.contains("cycle"),
        "{notice}"
    );
}

/// Test 8: An opening driven past its wall's room (a variable, which doesn't check room) has no
/// jamb: its guide stays where it was and is marked broken; a width that fits mends it.
#[test]
fn an_opening_that_no_longer_fits_breaks_its_guide() {
    let Demo {
        mut ed, o, guide, ..
    } = demo();
    let var = ed
        .add_variable("dw", "970", drift_core::Kind::Length)
        .unwrap();
    ed.set_opening_width(o, "dw").unwrap();
    guides_at_formula(&ed).unwrap();
    let held = (at(&ed, guide.a), at(&ed, guide.b));
    let r = ed.set_variable(var, "5000");
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(ed.doc.opening(o).unwrap().width, 5000.0);
    assert!(
        ed.link_source_at(&ed.proof_links()[0]).is_none(),
        "the jamb is gone"
    );
    assert!(ed.proof_links()[0].broken, "the guide is broken");
    assert!(same_bits(at(&ed, guide.a), held.0) && same_bits(at(&ed, guide.b), held.1));
    guides_at_formula(&ed).unwrap();
    ed.set_variable(var, "1200").unwrap();
    assert!(!ed.proof_links()[0].broken, "mended");
    guides_at_formula(&ed).unwrap();
    // (A width from a variable keeps the opening's offset: jamb 1 at 1515 + 1200.)
    assert!((at(&ed, guide.a).x - 2715.0).abs() < 1e-9);
}

/// Test 9: A target joined to the plan (a dimension from a target line to the wall's centreline)
/// is refused, never solved: plan and target stay as they were; the guide still follows.
#[test]
fn a_target_joined_to_the_plan_is_refused() {
    let Demo {
        mut ed, w, o, l, ..
    } = demo();
    let c = ed.doc.wall(w).unwrap().centre;
    let centre = ed.doc.path(c).unwrap().curves[0];
    let EntityKind::Line { a, .. } = ed.doc.get(centre).unwrap().kind else {
        panic!()
    };
    dim_unchecked(
        &mut ed,
        Constraint::Distance {
            a,
            b: l.2,
            value: 0.0,
        },
    );
    let plan_before = at(&ed, a);
    let target = (at(&ed, l.1), at(&ed, l.2));
    ed.set_opening_width(o, "1200").unwrap();
    assert!(ed.links_refused > 0, "refused");
    assert!(
        ed.out
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("tied to the plan")),
        "{:?}",
        ed.out.notice
    );
    assert!(same_bits(at(&ed, a), plan_before), "the plan moved");
    assert!(
        same_bits(at(&ed, l.1), target.0) && same_bits(at(&ed, l.2), target.1),
        "the target was solved"
    );
    guides_at_formula(&ed).unwrap();
}

// ----- 10. Property: random edits to random plans with linked targets -----

const LIGHT: u32 = 16;
const HEAVY: u32 = 300;

/// A link to try: (door, jamb, face, whether its target also gets a dimensioned line).
type LinkTry = (usize, u8, bool, bool);

/// An edit: (kind, which, amount).
type Edit = (u8, usize, f64);

/// A case: a network, doors to place, links to make, edits.
type Case = (
    crate::walls_props::Network,
    Vec<(usize, usize, f64)>,
    Vec<LinkTry>,
    Vec<Edit>,
);

/// How many links the cases made (so a run that makes none shows up).
static LINKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// How many broken links the edits left, summed over edits (so a run that never breaks one
/// shows up).
static BROKE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A target in the property: its guide, the line on it and their Collinear, and a point held
/// 50 from the guide with its distance.
struct Target {
    guide: GuideMade,
    l: (EntityId, EntityId, EntityId),
    collinear: ConstraintId,
    held: Option<(EntityId, ConstraintId)>,
}

/// Every target follows its guide (its line on it, its held point 50 from it), or its
/// relations are reported unmet (decision 1).
fn targets_follow(ed: &Editor, targets: &[Target]) -> Result<(), String> {
    for (i, t) in targets.iter().enumerate() {
        if !t.guide.ids().iter().all(|id| ed.doc.contains(*id)) {
            continue;
        }
        let unmet = |c: ConstraintId| ed.links_unmet().contains(&c);
        if !unmet(t.collinear) {
            for p in [t.l.1, t.l.2] {
                if !on_guide(ed, t.guide, at(ed, p)) {
                    return Err(format!("target {i}: {} is off its guide", at(ed, p)));
                }
            }
        }
        if let Some((p, d)) = t.held
            && !unmet(d)
        {
            let now = drift_solver::measure(
                &ed.doc,
                &Constraint::PointLineDistance {
                    point: p,
                    line: t.guide.line,
                    value: 0.0,
                },
            )
            .unwrap_or(f64::NAN);
            if (now - 50.0).abs() >= 1e-6 {
                return Err(format!("target {i}: held {now} from its guide, not 50"));
            }
        }
    }
    Ok(())
}

/// A fixed case: two walls in an L, a door on each, links from both, every kind of edit.
#[test]
fn links_props_link_some() {
    let net = crate::walls_props::Network {
        n: 2,
        runs: vec![(vec![(0, 0), (1, 0), (1, 1)], 0, 0)],
        jitter: vec![(0.0, 0.0); 4],
    };
    links_follow_edits(
        net,
        vec![(0, 0, 0.5), (0, 1, 0.5)],
        vec![(0, 1, true, true), (1, 0, false, false)],
        vec![
            (0, 0, 200.0),
            (1, 1, -120.0),
            (2, 2, 150.0),
            (0, 1, -50.0),
            (3, 0, 300.0),
            (0, 0, 100.0),
        ],
    )
    .unwrap();
    assert!(LINKED.load(std::sync::atomic::Ordering::Relaxed) >= 2);
    assert!(
        BROKE.load(std::sync::atomic::Ordering::Relaxed) >= 1,
        "the case broke no link"
    );
}

/// Place `tries` doors on the network, the same way in a linked and a bare editor.
fn place_doors(ed: &mut Editor, tries: &[(usize, usize, f64)]) -> Vec<OpeningId> {
    let walls: Vec<WallId> = ed.doc.walls().map(|(id, _)| id).collect();
    let mut out = Vec::new();
    for &(w, k, along) in tries {
        if walls.is_empty() {
            break;
        }
        let w = walls[w % walls.len()];
        let Some(segs) = ed
            .doc
            .wall(w)
            .and_then(|x| drift_geom::walls::regen::centreline(&ed.doc, x).ok())
            .map(|(s, ..)| s)
        else {
            continue;
        };
        let k = (k % segs.len()) as u16;
        let len = segs[usize::from(k)].length();
        door_prefs(ed, 700.0);
        if let Some(o) = ed.place_opening(w, k, len * along - 350.0) {
            out.push(o);
        }
    }
    out
}

/// Random edits to a random plan, the same on a linked editor and a bare one: after each,
/// every guide is at its formula or broken, the plan is the bare one's to the bit, and at
/// the end undo restores every bit.
fn links_follow_edits(
    net: crate::walls_props::Network,
    doors: Vec<(usize, usize, f64)>,
    links: Vec<LinkTry>,
    edits: Vec<Edit>,
) -> Result<(), TestCaseError> {
    let doc = crate::walls_props::drawing(&net);
    let mut ed = Editor::new(doc.clone());
    ed.prefs.auto_relations = false;
    let mut bare = Editor::new(doc);
    bare.prefs.auto_relations = false;
    let placed = place_doors(&mut ed, &doors);
    let placed_bare = place_doors(&mut bare, &doors);
    prop_assert_eq!(&placed, &placed_bare);
    if placed.is_empty() {
        return Ok(());
    }
    // Targets in an elevation below the plan (the grid is within 0..4 m and ±60 mm).
    let below = DVec2::new(0.0, -10_000.0);
    // Each target: its guide, its line and Collinear, and its held line and distance.
    let mut targets: Vec<Target> = Vec::new();
    for (i, &(door, n, left, dimensioned)) in links.iter().enumerate() {
        let o = placed[door % placed.len()];
        let face = if left {
            WallFace::Left
        } else {
            WallFace::Right
        };
        let source = LinkSource::Jamb {
            opening: o,
            n: n % 2,
            face,
        };
        let Ok(g) = ed.add_proof_link(source, S, (below, DVec2::X), REACH) else {
            continue;
        };
        LINKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let x = at(&ed, g.a).x;
        let y = below.y + 200.0 * i as f64;
        let l = line(&mut ed, v(x, y + 500.0), v(x, y + 2500.0));
        let collinear = ed
            .add_constraints("Collinear", &[Constraint::Collinear { a: g.line, b: l.0 }])
            .map_err(|e| TestCaseError::fail(format!("collinear: {e}")))?[0];
        let mut held = None;
        if dimensioned {
            let l2 = line(&mut ed, v(x + 50.0, y + 1000.0), v(x + 400.0, y + 1000.0));
            let d = ed
                .add_dimension(
                    Constraint::PointLineDistance {
                        point: l2.1,
                        line: g.line,
                        value: 50.0,
                    },
                    None,
                )
                .map_err(|e| TestCaseError::fail(format!("distance: {e}")))?;
            held = Some((l2.1, d));
        }
        targets.push(Target {
            guide: g,
            l,
            collinear,
            held,
        });
    }
    prop_assert_eq!(plan_state(&ed), plan_state(&bare), "after linking");
    let start = bits(&ed);
    let depth = ed.history.undo_depth();
    let centre_points: Vec<EntityId> = {
        let curves: Vec<EntityId> = ed
            .doc
            .walls()
            .flat_map(|(_, w)| ed.doc.path(w.centre).unwrap().curves.clone())
            .collect();
        ed.doc.defining_points(curves).into_iter().collect()
    };
    for (k, &(kind, which, amount)) in edits.iter().enumerate() {
        let o = placed[which % placed.len()];
        let what = format!("edit {k} ({kind}, {which}, {amount})");
        match kind % 4 {
            3 => {
                // A width through a variable, which doesn't check room: wide enough, the
                // jamb is gone and its guide breaks.
                // (Made at the width it has, then widened: an opening's width is checked
                // for room when it is set, not when its variable changes.)
                let name = format!("w{k}");
                let Some(now) = bare.doc.opening(o).map(|x| x.width) else {
                    continue;
                };
                let text = format!("{}", 300.0 + amount.abs() * 20.0);
                let mut done = Vec::new();
                for e in [&mut ed, &mut bare] {
                    let var = e
                        .add_variable(&name, &format!("{now}"), drift_core::Kind::Length)
                        .map_err(|x| TestCaseError::fail(format!("{what}: {x}")))?;
                    // (An earlier drag may have left it without room as it is.)
                    let set = e.set_opening_width(o, &name).is_ok();
                    let widened = set && e.set_variable(var, &text).is_ok();
                    done.push((set, widened));
                }
                prop_assert_eq!(done[0], done[1], "{}", what);
            }
            0 => {
                let text = format!("{}", 300.0 + amount.abs() * 3.0);
                let a = ed.set_opening_width(o, &text);
                let b = bare.set_opening_width(o, &text);
                prop_assert_eq!(a.is_ok(), b.is_ok(), "{}: {:?} {:?}", what, a, b);
            }
            1 => {
                let Some((u0, _)) = bare.opening_span(o) else {
                    continue;
                };
                for e in [&mut ed, &mut bare] {
                    e.doc.begin();
                    e.slide_opening(o, u0 + amount);
                    e.commit("Move opening");
                }
            }
            _ => {
                let p = centre_points[which % centre_points.len()];
                for e in [&mut ed, &mut bare] {
                    e.doc.begin();
                    let _ = e.drag(&[p], DVec2::new(amount, amount / 2.0) / 4.0, &[]);
                    e.commit("Drag");
                }
            }
        }
        guides_at_formula(&ed).map_err(|e| TestCaseError::fail(format!("{what}: {e}")))?;
        targets_follow(&ed, &targets).map_err(|e| TestCaseError::fail(format!("{what}: {e}")))?;
        BROKE.fetch_add(
            ed.proof_links().iter().filter(|l| l.broken).count(),
            std::sync::atomic::Ordering::Relaxed,
        );
        prop_assert_eq!(
            plan_state(&ed),
            plan_state(&bare),
            "{}: the plan differs",
            what
        );
    }
    while ed.history.undo_depth() > depth {
        ed.undo();
    }
    prop_assert_eq!(bits(&ed), start, "undo restores every bit");
    Ok(())
}

fn net_doors_links_edits() -> impl Strategy<Value = Case> {
    (
        crate::walls_props::network(),
        prop::collection::vec((0usize..8, 0usize..6, 0.3f64..0.7), 1..4),
        prop::collection::vec((0usize..4, 0u8..2, any::<bool>(), any::<bool>()), 1..4),
        prop::collection::vec((0u8..4, 0usize..16, -300.0f64..300.0), 1..6),
    )
}

proptest! {
    // A fixed seed, so a rare failure can't make CI flaky (the heavy run explores).
    #![proptest_config(ProptestConfig {
        cases: LIGHT,
        rng_seed: proptest::test_runner::RngSeed::Fixed(0x0d21f7),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn links_props_follow_edits((net, doors, links, edits) in net_doors_links_edits()) {
        links_follow_edits(net, doors, links, edits)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: HEAVY,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    #[ignore = "heavy: run with --ignored"]
    fn links_props_follow_edits_heavy((net, doors, links, edits) in net_doors_links_edits()) {
        links_follow_edits(net, doors, links, edits)?;
    }
}

// ----- 11. Perf baseline -----

/// A 100-guide link set in a big drawing (`perf_walls_openings`' floor with 1,000 doors):
/// the cost of a width commit with links and without.
#[test]
#[ignore = "torture test: run with --release --ignored --nocapture"]
fn perf_links_100_guides() {
    use drift_core::{Opening, Symbol};
    use std::time::Instant;
    let floor = || {
        let (mut doc, _) = crate::perf_tests::wall_floor();
        let rows: Vec<WallId> = doc.walls().map(|(id, _)| id).take(25).collect();
        for w in rows {
            for k in 0..40u16 {
                let mut o = Opening::new(w, k, 970.0);
                o.leaf = 900.0;
                o.symbol = Symbol::Library {
                    family: "door.single".into(),
                    type_name: "900 × 2040".into(),
                };
                doc.add_opening(o).unwrap();
            }
        }
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        ed
    };
    let time = |ed: &mut Editor, o: OpeningId, n: usize| {
        let mut each = Vec::new();
        for k in 0..n {
            let t = Instant::now();
            ed.set_opening_width(o, if k % 2 == 0 { "1100" } else { "970" })
                .unwrap();
            each.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let mean = each.iter().sum::<f64>() / n as f64;
        each.sort_by(f64::total_cmp);
        (mean, each[n / 2], each[n - 1])
    };
    let report = |label: &str, (mean, median, worst): (f64, f64, f64)| {
        println!(
            "{label:<46} mean {mean:>9.2} ms   median {median:>9.2} ms   worst {worst:>9.2} ms"
        );
    };
    println!();
    let mut bare = floor();
    let openings: Vec<OpeningId> = bare.doc.openings().map(|(id, _)| id).collect();
    let linked_door = openings[10];
    let other_door = openings[900];
    report("width commit, no links", time(&mut bare, linked_door, 10));
    let mut ed = floor();
    let t = Instant::now();
    let below = DVec2::new(0.0, -20_000.0);
    for (i, &o) in openings.iter().take(100).enumerate() {
        let g = ed
            .add_proof_link(
                LinkSource::Jamb {
                    opening: o,
                    n: (i % 2) as u8,
                    face: WallFace::Left,
                },
                S,
                (below, DVec2::X),
                REACH,
            )
            .unwrap();
        let x = at(&ed, g.a).x;
        let l = line(&mut ed, v(x, below.y + 500.0), v(x, below.y + 2500.0));
        ed.add_constraints("Collinear", &[Constraint::Collinear { a: g.line, b: l.0 }])
            .unwrap();
    }
    println!(
        "  made 100 links with targets in {:.0} ms ({} entities)",
        t.elapsed().as_secs_f64() * 1e3,
        ed.doc.len()
    );
    report(
        "width commit of a linked door, 100 links",
        time(&mut ed, linked_door, 10),
    );
    report(
        "width commit of an unlinked door, 100 links",
        time(&mut ed, other_door, 10),
    );
    report(
        "width commit of the same door, no links",
        time(&mut bare, other_door, 10),
    );
    guides_at_formula(&ed).unwrap();
}

/// Review: a guide of a view that can't follow keeps its own look (a continuous teal line),
/// not the conflict red that would make it look like a broken guide; the toast counts the
/// held relations as the status bar's pill does; and the generic conflicts are all the held
/// view's (so the status bar shows one pill for them).
#[test]
fn a_held_guide_keeps_its_look_and_one_count() {
    let (
        Demo {
            mut ed, o, guide, ..
        },
        _,
    ) = held_demo();
    ed.out.notice = None;
    ed.set_opening_width(o, "1200").unwrap();
    let unmet = ed.links_unmet().len();
    assert!(unmet > 0);
    let notice = ed.out.notice.clone().unwrap_or_default();
    let want = if unmet == 1 {
        "1 relation unmet".to_owned()
    } else {
        format!("{unmet} relations unmet")
    };
    assert!(notice.contains(&want), "{notice} / {unmet}");
    let conflicts = ed.analysis().conflicts.clone();
    assert!(ed.conflicts_all_held(&conflicts), "{conflicts:?}");
    for status_colors in [true, false] {
        let item = ed
            .items_tagged(status_colors, true)
            .into_iter()
            .find(|t| t.entity == Some(guide.line))
            .expect("the guide is drawn")
            .item;
        assert_eq!(item.kind, LineKind::Solid);
        assert_ne!(item.dof, drift_core::DofState::Over, "not in conflict red");
        assert_eq!(item.color, Some(guide_rgb(true)));
        assert_eq!(item.line_type, drift_core::LineType::Continuous);
    }
}
