use super::*;
use crate::tools::{Input, Modifiers, Tool, WallTool};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

const FLUSH: Ask = Ask {
    parallel: false,
    side: false,
    flip: false,
};
const PARALLEL: Ask = Ask {
    parallel: true,
    ..FLUSH
};

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> EntityId {
    ed.doc.begin();
    let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let id = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.sync();
    id
}

/// A ring of lines through `at`, the first from `at[0]` to `at[1]`; `level` relates its sides
/// level and plumb in turn, as a drawn rectangle's are.
fn ring(ed: &mut Editor, at: &[DVec2], level: bool) -> Vec<EntityId> {
    ed.doc.begin();
    let c: Vec<EntityId> = at.iter().map(|p| ed.doc.add_point(*p)).collect();
    let sides: Vec<EntityId> = (0..c.len())
        .map(|i| ed.doc.add_line(c[i], c[(i + 1) % c.len()]).unwrap())
        .collect();
    if level {
        for (i, &line) in sides.iter().enumerate() {
            let c = if i % 2 == 0 {
                Constraint::Horizontal { line }
            } else {
                Constraint::Vertical { line }
            };
            ed.doc.add_constraint(c).unwrap();
        }
    }
    ed.commit("Ring");
    ed.sync();
    sides
}

fn rect(ed: &mut Editor, lo: DVec2, hi: DVec2, level: bool) -> Vec<EntityId> {
    ring(ed, &[lo, v(hi.x, lo.y), hi, v(lo.x, hi.y)], level)
}

fn edge(ed: &Editor, id: EntityId) -> Edge {
    let Some(Shape::Line { a, b }) = ed.doc.shape(id) else {
        panic!("{id:?} is no line");
    };
    Edge {
        a,
        b,
        of: Source::Entity(id),
    }
}

fn ends(ed: &Editor, id: EntityId) -> [EntityId; 2] {
    match ed.doc.get(id).unwrap().kind {
        EntityKind::Line { a, b } => [a, b],
        _ => panic!(),
    }
}

/// How far off the line of `on` the edge `e` is, at its worse end.
fn off(on: &Edge, e: &Edge) -> f64 {
    let u = on.direction();
    let d = |p: DVec2| u.perp_dot(p - on.a).abs();
    d(e.a).max(d(e.b))
}

fn turned(on: &Edge, e: &Edge) -> f64 {
    on.direction().perp_dot(e.direction()).abs()
}

/// Everything of the drawing that an alignment could change.
type State = (Vec<(EntityId, DVec2)>, Vec<(InstanceId, Instance)>, usize);

fn state(ed: &Editor) -> State {
    (
        ed.doc
            .iter()
            .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
            .collect(),
        ed.doc.instances().map(|(id, i)| (id, *i)).collect(),
        ed.doc.constraints().count(),
    )
}

/// Lengths between a shape's corners: the same while it keeps its shape.
fn lengths(ed: &Editor, sides: &[EntityId]) -> Vec<f64> {
    let at: Vec<DVec2> = sides.iter().map(|s| edge(ed, *s).a).collect();
    at.iter()
        .flat_map(|p| at.iter().map(|q| p.distance(*q)))
        .collect()
}

fn near(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-7)
}

/// A slanted line to line things up with.
fn slanted(ed: &mut Editor) -> EntityId {
    line(ed, v(0.0, 0.0), v(100.0, 35.0))
}

#[test]
fn flush_is_exact_for_each_kind() {
    for kind in ["line", "rectangle", "related", "hexagon", "group"] {
        let mut ed = Editor::default();
        let wall = slanted(&mut ed);
        let sides = match kind {
            "line" => vec![line(&mut ed, v(20.0, 60.0), v(45.0, 52.0))],
            "hexagon" => {
                let at: Vec<DVec2> = (0..6)
                    .map(|k| {
                        v(40.0, 90.0)
                            + DVec2::from_angle(f64::from(k) * std::f64::consts::FRAC_PI_3) * 12.0
                    })
                    .collect();
                ring(&mut ed, &at, false)
            }
            _ => rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), kind == "related"),
        };
        if kind == "group" {
            ed.selection = sides.iter().copied().collect();
            ed.make_group().unwrap();
        }
        let on = edge(&ed, wall);
        let (shape, relations) = (lengths(&ed, &sides), ed.doc.constraints().count());
        let target = edge(&ed, sides[0]);
        assert_eq!(ed.align(&on, &target, FLUSH), Ok(Aligned::Moved), "{kind}");
        assert!(off(&on, &edge(&ed, sides[0])) < 1e-9, "{kind}");
        assert_eq!(edge(&ed, wall), on, "{kind}: the reference stays");
        assert!(
            near(&shape, &lengths(&ed, &sides)),
            "{kind}: keeps its shape"
        );
        // Nothing reaches from the one to the other.
        let points = ed.doc.defining_points([wall]);
        let tied = ed
            .doc
            .constraints()
            .any(|(_, c)| c.entities().any(|e| e == wall || points.contains(&e)));
        assert!(!tied, "{kind}");
        assert!(ed.doc.constraints().count() <= relations, "{kind}");
        // One step back.
        assert!(ed.undo());
        assert_eq!(edge(&ed, sides[0]), target, "{kind}");
        // Again, it is there already.
        assert!(ed.redo());
        let now = edge(&ed, sides[0]);
        assert_eq!(ed.align(&on, &now, FLUSH), Ok(Aligned::Already), "{kind}");
    }
}

#[test]
fn the_body_stays_on_its_side() {
    // A box all the way round, above the line and below it, clicked by its first side.
    for above in [true, false] {
        for k in 0..24 {
            let mut ed = Editor::default();
            let wall = slanted(&mut ed);
            let on = edge(&ed, wall);
            let c = v(50.0, if above { 70.0 } else { -40.0 });
            let turn = DVec2::from_angle(f64::from(k) * 0.261_8 + 0.1);
            let at = [v(-8.0, -5.0), v(8.0, -5.0), v(8.0, 5.0), v(-8.0, 5.0)]
                .map(|p| c + turn.rotate(p));
            let sides = ring(&mut ed, &at, false);
            let middle = |ed: &Editor| (edge(ed, sides[0]).a + edge(ed, sides[2]).a) * 0.5;
            let side = |p: DVec2| on.direction().perp_dot(p - on.a);
            for flip in [false, true] {
                let target = edge(&ed, sides[0]);
                let ask = Ask { flip, ..FLUSH };
                assert_eq!(ed.align(&on, &target, ask), Ok(Aligned::Moved));
                assert!(off(&on, &edge(&ed, sides[0])) < 1e-9);
                assert_eq!(side(middle(&ed)) > 0.0, above != flip, "{above} {k} {flip}");
                assert!((side(middle(&ed)).abs() - 5.0).abs() < 1e-9);
                ed.undo();
            }
        }
    }
}

#[test]
fn a_turned_rectangle_stays_square() {
    let mut ed = Editor::default();
    let wall = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    // Its width and height, one tied to a variable's expression.
    let [a, b] = ends(&ed, sides[0]);
    let [_, c] = ends(&ed, sides[1]);
    let width = ed
        .add_constraints(
            "Width",
            &[Constraint::HorizontalDistance { a, b, value: 30.0 }],
        )
        .unwrap()[0];
    ed.add_variable("w", "10 mm", drift_core::Kind::Length)
        .unwrap();
    ed.set_dimension_text(width, "w * 3").unwrap();
    ed.place_dimension(width, v(0.0, -6.0));
    // (Up from the far corner: not straight across.)
    ed.add_constraints(
        "Height",
        &[Constraint::VerticalDistance {
            a,
            b: c,
            value: 15.0,
        }],
    )
    .unwrap();
    let (on, target) = (edge(&ed, wall), edge(&ed, sides[0]));
    assert_eq!(ed.align(&on, &target, FLUSH), Ok(Aligned::Moved));
    assert!(off(&on, &edge(&ed, sides[0])) < 1e-9);
    let all: Vec<Constraint> = ed.doc.constraints().map(|(_, c)| *c).collect();
    assert!(
        !all.iter().any(|c| matches!(
            c,
            Constraint::Horizontal { .. }
                | Constraint::Vertical { .. }
                | Constraint::HorizontalDistance { .. }
                | Constraint::VerticalDistance { .. }
        )),
        "{all:?}"
    );
    assert_eq!(all.len(), 5, "square, and both sizes: {all:?}");
    let (kept, says) = ed
        .doc
        .expressions()
        .next()
        .expect("still from the variable");
    assert_eq!(says, "w * 3");
    let label = ed.doc.placement(kept).expect("still where it was put");
    assert!((label.length() - 6.0).abs() < 1e-9 && label.dot(on.direction()).abs() < 1e-9);
    assert!(ed.analysis().redundant.is_empty());
    assert_eq!(
        ed.out.info.as_deref(),
        Some("Turned: its level and plumb relations now hold it square")
    );
    // Its sizes hold it: a corner pulled about takes the whole along, still square.
    ed.doc.begin();
    let corner: Vec<Param> = Param::point(c).into_iter().collect();
    ed.drag(&[c], v(9.0, -4.0), &corner);
    ed.commit("Pull");
    let (s, t) = (edge(&ed, sides[0]), edge(&ed, sides[1]));
    assert!(s.direction().dot(t.direction()).abs() < 1e-7, "square");
    assert!((s.a.distance(s.b) - 30.0).abs() < 1e-6);
    assert!((t.a.distance(t.b) - 15.0).abs() < 1e-6);
}

#[test]
fn parallel_turns_it_where_it_is() {
    let mut ed = Editor::default();
    let wall = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let (on, target) = (edge(&ed, wall), edge(&ed, sides[0]));
    assert_eq!(ed.align(&on, &target, PARALLEL), Ok(Aligned::Moved));
    assert!(turned(&on, &edge(&ed, sides[0])) < 1e-12);
    let middle = (edge(&ed, sides[0]).a + edge(&ed, sides[2]).a) * 0.5;
    assert!(middle.distance(v(35.0, 67.5)) < 1e-9, "{middle:?}");
    assert_eq!(edge(&ed, wall), on);
}

#[test]
fn a_side_alone_stretches_its_shape_and_never_turns() {
    let side = Ask {
        side: true,
        ..FLUSH
    };
    let mut ed = Editor::default();
    let level = line(&mut ed, v(0.0, 50.0), v(10.0, 50.0));
    let slant = slanted(&mut ed);
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let (on, target) = (edge(&ed, level), edge(&ed, sides[0]));
    assert_eq!(ed.align(&on, &target, side), Ok(Aligned::Moved));
    assert!(off(&on, &edge(&ed, sides[0])) < 1e-9);
    assert_eq!(edge(&ed, sides[2]).a, v(50.0, 75.0), "the far side stays");
    let before = state(&ed);
    let (on, target) = (edge(&ed, slant), edge(&ed, sides[0]));
    let refused = ed.align(&on, &target, side).unwrap_err();
    assert_eq!(refused.why, "Not parallel: use Whole");
    assert_eq!(state(&ed), before);
}

#[test]
fn a_block_copy_goes_flush_turned_and_mirrored_or_not() {
    for mirror in [false, true] {
        let mut ed = Editor::default();
        let wall = slanted(&mut ed);
        let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
        ed.selection = sides.iter().copied().collect();
        let id = ed.make_block("Table").unwrap();
        ed.doc.begin();
        let copy = Instance {
            mirror,
            angle: 33.0,
            scale: 1.5,
            ..*ed.doc.instance(id).unwrap()
        };
        ed.doc.set_instance(id, copy).unwrap();
        ed.commit("Turn");
        ed.sync();
        let on = edge(&ed, wall);
        let first = |ed: &Editor| {
            let items = ed.doc.instance_items(id);
            let Shape::Line { a, b } = items[0].shape else {
                panic!()
            };
            Edge {
                a,
                b,
                of: Source::Copy(id),
            }
        };
        let side = |ed: &Editor| {
            on.direction()
                .perp_dot(ed.instance_bounds(id).center() - on.a)
        };
        let (target, was) = (first(&ed), side(&ed));
        let plan = ed.plan_align(&on, &target, FLUSH).unwrap();
        assert_eq!(plan.name, "Table");
        let ghost = plan.ghost(&ed);
        assert_eq!(ed.align(&on, &target, FLUSH), Ok(Aligned::Moved));
        assert!(off(&on, &first(&ed)) < 1e-9);
        assert!(side(&ed) * was > 0.0, "its side");
        // Where the ghost was.
        for (g, item) in ghost.iter().zip(ed.doc.instance_items(id)) {
            let (g, now) = (g.bounds(), item.shape.bounds());
            assert!(g.min.distance(now.min) < 1e-9 && g.max.distance(now.max) < 1e-9);
        }
        ed.undo();
        assert_eq!(first(&ed), target);
        assert!(ed.same_thing(&first(&ed), &target));
    }
}

#[test]
fn a_refusal_changes_nothing() {
    let mut ed = Editor::default();
    let wall = slanted(&mut ed);
    let level = line(&mut ed, v(0.0, 120.0), v(50.0, 120.0));
    let sides = rect(&mut ed, v(20.0, 60.0), v(50.0, 75.0), true);
    let [a, _] = ends(&ed, sides[0]);
    // Fixed: neither along nor round.
    let fix = ed
        .add_constraints(
            "Fix",
            &[Constraint::Fix {
                point: a,
                at: v(20.0, 60.0),
            }],
        )
        .unwrap();
    for on in [wall, level] {
        let before = state(&ed);
        let (on, target) = (edge(&ed, on), edge(&ed, sides[0]));
        let refused = ed.align(&on, &target, FLUSH).unwrap_err();
        assert_eq!(refused.why, "Can't align: held by Fix");
        assert_eq!(refused.held_by, fix);
        assert_eq!(state(&ed), before);
    }
    ed.remove_relations(&fix);
    // Dimensioned 45 below the line it is to go to: that would come along.
    let [p, _] = ends(&ed, level);
    ed.add_constraints(
        "Gap",
        &[Constraint::VerticalDistance {
            a,
            b: p,
            value: 60.0,
        }],
    )
    .unwrap();
    let before = state(&ed);
    let (on, target) = (edge(&ed, level), edge(&ed, sides[0]));
    let refused = ed.align(&on, &target, FLUSH).unwrap_err();
    assert!(
        [
            "Can't align: the reference would move",
            "Can't align: held by Vertical distance"
        ]
        .contains(&refused.why.as_str()),
        "{refused:?}"
    );
    assert_eq!(refused.held_by.len(), 1);
    assert_eq!(state(&ed), before);
}

fn wall(ed: &mut Editor, at: &[DVec2]) {
    let mut tool = WallTool::default();
    for p in at {
        let p = crate::editor::Pointer::new(*p, 10.0);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.sync();
}

/// The wall face nearest `p`.
fn face(ed: &Editor, p: DVec2) -> Edge {
    ed.edges_at(p, 120.0)
        .into_iter()
        .find(|e| matches!(e.of, Source::Entity(id) if ed.is_made(id)))
        .expect("a face")
}

#[test]
fn walls_go_flush_by_their_faces() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(3000.0, 0.0)]);
    wall(&mut ed, &[v(4000.0, 400.0), v(7000.0, 400.0)]);
    let on = face(&ed, v(1500.0, 60.0));
    let target = face(&ed, v(5500.0, 460.0));
    let plan = ed.plan_align(&on, &target, FLUSH).unwrap();
    assert_eq!(plan.name, "Wall");
    assert!(!plan.ghost(&ed).is_empty());
    assert_eq!(ed.align(&on, &target, FLUSH), Ok(Aligned::Moved));
    let now = face(&ed, v(5500.0, 60.0));
    assert!(off(&on, &now) < 1e-9, "{now:?}");
    assert_eq!(face(&ed, v(1500.0, 60.0)), on);
    // One alone turns to a slanted line.
    let slant = line(&mut ed, v(0.0, 3000.0), v(4000.0, 4000.0));
    let on = edge(&ed, slant);
    assert_eq!(ed.align(&on, &now, FLUSH), Ok(Aligned::Moved));
    assert_eq!(edge(&ed, slant), on);
    let foot = on.a + on.direction() * (v(5500.0, 60.0) - on.a).dot(on.direction());
    assert!(off(&on, &face(&ed, foot)) < 1e-6);
}

#[test]
fn a_joined_wall_moves_with_its_joins_but_does_not_turn() {
    // A corner of two walls, drawn apart: the second starts on the first's end.
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(3000.0, 0.0)]);
    wall(&mut ed, &[v(3000.0, 0.0), v(3000.0, 2500.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    let level = line(&mut ed, v(0.0, -800.0), v(1000.0, -800.0));
    let slant = line(&mut ed, v(0.0, -2000.0), v(1000.0, -1800.0));
    let target = face(&ed, v(1500.0, -60.0));
    let before = state(&ed);
    let refused = ed.align(&edge(&ed, slant), &target, FLUSH).unwrap_err();
    assert_eq!(refused.why, "Other walls join it: turn it with Rotate");
    assert_eq!(state(&ed), before);
    assert_eq!(
        ed.align(&edge(&ed, level), &target, FLUSH),
        Ok(Aligned::Moved)
    );
    let now = face(&ed, v(1500.0, -810.0));
    assert!((now.a.y + 800.0).abs() < 1e-9, "{now:?}");
    // The other still stands on its corner, its far end where it was.
    let far = ed.doc.iter().any(|(id, _)| {
        ed.doc
            .point(id)
            .is_ok_and(|p| p.distance(v(3000.0, 2500.0)) < 1e-9)
    });
    assert!(far);
}

#[test]
fn what_cannot_be_aligned_says_why() {
    let mut ed = Editor::default();
    let wall = slanted(&mut ed);
    let on = edge(&ed, wall);
    let one = line(&mut ed, v(20.0, 60.0), v(45.0, 52.0));
    let target = edge(&ed, one);
    assert!(ed.same_thing(&target, &target) && !ed.same_thing(&on, &target));
    let itself = ed.align(&target, &target, FLUSH).unwrap_err();
    assert_eq!(itself.why, "That is part of what stays");
    let underlay = Edge {
        of: Source::Underlay,
        ..target
    };
    assert!(ed.align(&on, &underlay, FLUSH).is_err());
    assert_eq!(ed.align(&underlay, &target, FLUSH), Ok(Aligned::Already));
    let layer = ed.doc.layer_of(one).clone();
    ed.doc.begin();
    ed.doc.set_layer(
        drift_core::LayerId::DEFAULT,
        Layer {
            locked: true,
            ..layer
        },
    );
    ed.commit("Lock");
    let refused = ed.align(&on, &target, FLUSH).unwrap_err();
    assert!(refused.why.ends_with("is locked"), "{refused:?}");
}

#[test]
fn edges_under_the_pointer_come_nearest_first() {
    let mut ed = Editor::default();
    let far = line(&mut ed, v(0.0, 1.0), v(50.0, 1.0));
    let close = line(&mut ed, v(0.0, 0.0), v(50.0, 0.0));
    let found = ed.edges_at(v(20.0, 0.2), 2.0);
    assert_eq!(
        found.iter().map(|e| e.of).collect::<Vec<_>>(),
        [Source::Entity(close), Source::Entity(far)]
    );
    assert!(ed.edges_at(v(20.0, 30.0), 2.0).is_empty());
}

/// What is picked goes to the line picked last, all in one step; if one can't, none moves.
#[test]
fn what_is_picked_lines_up_with_the_last_in_one_step() {
    let mut ed = Editor::default();
    let wall = slanted(&mut ed);
    let one = rect(&mut ed, v(20.0, 60.0), v(40.0, 75.0), true);
    let two = rect(&mut ed, v(60.0, 70.0), v(80.0, 90.0), false);
    // Of the second, two sides are picked: the one nearest to lying along the line counts.
    ed.selection = [one[0], two[0], two[1], wall].into();
    assert_eq!(ed.picked_to_align(), None, "none picked last");
    ed.set_active(Some(wall));
    let (reference, targets) = ed.picked_to_align().unwrap();
    assert_eq!(reference, edge(&ed, wall));
    assert_eq!(targets, [edge(&ed, one[0]), edge(&ed, two[0])]);
    let before = state(&ed);
    assert_eq!(
        ed.align_all(&reference, &targets, FLUSH),
        Ok(Aligned::Moved)
    );
    for side in [one[0], two[0]] {
        assert!(off(&reference, &edge(&ed, side)) < 1e-9);
    }
    assert!(ed.undo());
    assert_eq!(state(&ed), before, "one step");
    let [a, _] = ends(&ed, two[0]);
    ed.add_constraints(
        "Fix",
        &[Constraint::Fix {
            point: a,
            at: v(60.0, 70.0),
        }],
    )
    .unwrap();
    let before = state(&ed);
    assert!(ed.align_all(&reference, &targets, FLUSH).is_err());
    assert_eq!(state(&ed), before, "all or none");
    // Sides of one shape have nothing to line up with each other.
    ed.selection = [one[0], one[1]].into();
    ed.set_active(Some(one[1]));
    assert_eq!(ed.picked_to_align(), None);
}

/// A group of an array's source and copies goes whole, turned as well as moved: the row's
/// direction and the ring's center with it (#874).
#[test]
fn a_grouped_array_aligns_whole() {
    use drift_core::{ArrayBase, ArrayLayout, Sizing};
    let row = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 50.0.into(),
        },
        clear: false,
        across: None,
    };
    let round = ArrayLayout::Circular {
        center: [5.0.into(), 60.0.into()],
        count: 4.0.into(),
        angle: 360.0.into(),
    };
    for layout in [row, round] {
        let mut ed = Editor::default();
        let stays = line(&mut ed, v(300.0, 200.0), v(400.0, 300.0));
        let sides = rect(&mut ed, v(0.0, 0.0), v(10.0, 10.0), false);
        let draft = ed.array_draft(&sides, &[], layout, ArrayBase::default());
        let id = ed.make_array(draft).unwrap();
        ed.selection.extend(sides.iter().copied());
        ed.make_group().unwrap();
        let place = |ed: &Editor| {
            let a = ed.doc.array(id).unwrap();
            let far = a.made.points[&(2, ends(ed, sides[0])[0])];
            let at = |p| ed.doc.point(p).unwrap();
            let [p, q] = ends(ed, sides[0]).map(at);
            // Where a copy is, as the source's own side sees it.
            let u = (q - p).normalize();
            let d = at(far) - p;
            v(u.dot(d), u.perp_dot(d))
        };
        let before = place(&ed);
        let (on, target) = (edge(&ed, stays), edge(&ed, sides[0]));
        ed.align(&on, &target, FLUSH).unwrap();
        assert!(off(&on, &edge(&ed, sides[0])) < 1e-6);
        assert!(
            place(&ed).distance(before) < 1e-6,
            "{} {before}",
            place(&ed)
        );
    }
}

/// A block copy arrayed is aligned by itself: that its copies happen to be picked says
/// nothing (#874).
#[test]
fn an_arrayed_block_copy_aligns_alone() {
    use drift_core::{ArrayBase, ArrayLayout};
    let mut ed = Editor::default();
    let stays = line(&mut ed, v(0.0, 200.0), v(100.0, 200.0));
    ed.selection = rect(&mut ed, v(0.0, 0.0), v(10.0, 10.0), false)
        .into_iter()
        .collect();
    let desk = ed.make_block("Desk").unwrap();
    ed.selection.clear();
    let ring = ArrayLayout::Circular {
        center: [50.0.into(), 0.0.into()],
        count: 4.0.into(),
        angle: 360.0.into(),
    };
    let draft = ed.array_draft(&[], &[desk], ring.clone(), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    assert_eq!(ed.selected_instances.len(), 3);
    let Some(Shape::Line { a, b }) = ed.doc.instance_items(desk).first().map(|i| i.shape) else {
        panic!("a side")
    };
    let of = Source::Copy(desk);
    let on = edge(&ed, stays);
    ed.align(&on, &Edge { a, b, of }, FLUSH).unwrap();
    assert!(ed.doc.instance(desk).unwrap().at.y > 100.0);
    assert_eq!(ed.doc.array(id).unwrap().layout, ring);
}
