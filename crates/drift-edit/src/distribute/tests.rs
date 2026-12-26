use super::*;
use crate::tools::{Input, Modifiers, Tool, WallTool};

const AXES: [Axis; 2] = [Axis::Horizontal, Axis::Vertical];

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Along the axis and across it, as a place: the first object is at the left or the top.
fn at(axis: Axis, along: f64, across: f64) -> DVec2 {
    match axis {
        Axis::Horizontal => v(along, across),
        _ => v(across, -along),
    }
}

fn line(ed: &mut Editor, a: DVec2, b: DVec2) -> EntityId {
    ed.doc.begin();
    let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let id = ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Line"));
    id
}

fn circle(ed: &mut Editor, at: DVec2, radius: f64) -> EntityId {
    ed.doc.begin();
    let c = ed.doc.add_point(at);
    let id = ed.doc.add_circle(c, radius).unwrap();
    assert!(ed.commit("Circle"));
    id
}

fn centre(ed: &Editor, circle: EntityId) -> EntityId {
    match ed.doc.get(circle).unwrap().kind {
        EntityKind::Circle { center, .. } => center,
        _ => panic!("{circle:?} is no circle"),
    }
}

fn ends(ed: &Editor, id: EntityId) -> [EntityId; 2] {
    match ed.doc.get(id).unwrap().kind {
        EntityKind::Line { a, b } => [a, b],
        _ => panic!("{id:?} is no line"),
    }
}

/// A rectangle round `c`, its sides related level and plumb as a drawn one's are.
fn rect(ed: &mut Editor, c: DVec2, size: DVec2) -> Vec<EntityId> {
    let h = size * 0.5;
    ed.doc.begin();
    let p =
        [v(-h.x, -h.y), v(h.x, -h.y), v(h.x, h.y), v(-h.x, h.y)].map(|d| ed.doc.add_point(c + d));
    let sides: Vec<EntityId> = (0..4)
        .map(|i| {
            let line = ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap();
            let c = if i % 2 == 0 {
                Constraint::Horizontal { line }
            } else {
                Constraint::Vertical { line }
            };
            ed.doc.add_constraint(c).unwrap();
            line
        })
        .collect();
    assert!(ed.commit("Rectangle"));
    sides
}

fn pick(ed: &mut Editor, ids: &[EntityId]) {
    ed.selection = ids.iter().copied().collect();
}

fn relate(ed: &mut Editor, c: Constraint) -> ConstraintId {
    ed.add_constraints("Relate", &[c]).unwrap()[0]
}

fn box_of(ed: &Editor, ids: &[EntityId]) -> Bounds {
    let shapes = ids.iter().filter_map(|id| ed.doc.shape(*id));
    shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()))
}

/// Everything of the drawing that distributing could change.
type State = (
    Vec<(EntityId, DVec2)>,
    Vec<(InstanceId, Instance)>,
    Vec<(TextId, SketchText)>,
    usize,
);

fn state(ed: &Editor) -> State {
    let points = ed.doc.iter();
    (
        points
            .filter_map(|(id, _)| Some((id, ed.doc.point(id).ok()?)))
            .collect(),
        ed.doc.instances().map(|(id, i)| (id, *i)).collect(),
        ed.doc.texts().map(|(id, t)| (id, t.clone())).collect(),
        ed.doc.constraints().count(),
    )
}

/// The objects' boxes, as they are now.
type Boxes = Box<dyn Fn(&Editor) -> Vec<Bounds>>;

/// Four of a kind (one of each for `mixed`) in no order, of different sizes, picked.
fn picked(kind: &str, axis: Axis) -> (Editor, Boxes) {
    let mut ed = Editor::default();
    let places = [(130.0, 9.0), (0.0, 0.0), (31.0, -14.0), (52.0, 3.0)]
        .map(|(along, across)| at(axis, along, across));
    let sizes = [v(12.0, 9.0), v(8.0, 20.0), v(17.0, 6.0), v(5.0, 11.0)];
    let mut shapes: Vec<Vec<EntityId>> = Vec::new();
    let mut copies: Vec<InstanceId> = Vec::new();
    let mut texts: Vec<TextId> = Vec::new();
    for (k, (p, size)) in places.into_iter().zip(sizes).enumerate() {
        let kind = match kind {
            "mixed" => ["copies", "texts", "groups", "shapes"][k],
            kind => kind,
        };
        ed.selection.clear();
        match kind {
            "copies" => {
                let sides = rect(&mut ed, p, size);
                pick(&mut ed, &sides);
                let id = ed.make_block(&format!("Block {k}")).unwrap();
                // Turned, so its box isn't its block's.
                ed.doc.begin();
                let turned = Instance {
                    angle: 20.0 * k as f64,
                    ..*ed.doc.instance(id).unwrap()
                };
                ed.doc.set_instance(id, turned).unwrap();
                assert!(ed.commit("Turn"));
                copies.push(id);
            }
            "texts" => {
                let mut text = SketchText::new("Drift ".repeat(k + 1), p, 4.0);
                text.angle = 30.0 * k as f64;
                texts.push(ed.add_text(text));
            }
            "groups" => {
                // Two shapes apart from each other: only the group makes them one.
                let mut ids = rect(&mut ed, p, size);
                ids.push(circle(&mut ed, p + v(9.0, 9.0), 1.5));
                pick(&mut ed, &ids);
                ed.make_group().unwrap();
                shapes.push(ids);
            }
            _ => shapes.push(rect(&mut ed, p, size)),
        }
    }
    ed.sync();
    pick(&mut ed, &shapes.concat());
    ed.selected_instances = copies.iter().copied().collect();
    ed.selected_texts = texts.iter().copied().collect();
    let boxes = move |ed: &Editor| {
        let shapes = shapes.iter().map(|ids| box_of(ed, ids));
        let copies = copies.iter().map(|id| ed.instance_bounds(*id));
        let texts = texts.iter().map(|id| ed.text_outline(*id).unwrap().bounds);
        shapes.chain(copies).chain(texts).collect()
    };
    (ed, Box::new(boxes))
}

/// The boxes' spans along the axis, in order.
fn spans(boxes: &[Bounds], axis: Axis) -> Vec<Span> {
    let mut spans: Vec<Span> = boxes.iter().map(|b| Span::of(b, axis)).collect();
    spans.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    spans
}

fn gaps(spans: &[Span]) -> Vec<f64> {
    spans.windows(2).map(|w| w[1].lo - w[0].hi).collect()
}

fn even(steps: &[f64]) -> bool {
    steps.iter().all(|s| (s - steps[0]).abs() < 1e-6)
}

#[test]
fn every_kind_is_spaced_by_centers_gaps_and_a_typed_gap_both_ways() {
    for kind in ["copies", "groups", "texts", "shapes", "mixed"] {
        for axis in AXES {
            for spacing in [Spacing::Centers, Spacing::Gaps, Spacing::Gap(7.25)] {
                let what = format!("{kind} {axis:?} {spacing:?}");
                let (mut ed, boxes) = picked(kind, axis);
                assert!(ed.can_distribute(), "{what}");
                let (before, was) = (state(&ed), boxes(&ed));
                assert_eq!(
                    ed.distribute(axis, spacing),
                    Ok(Distributed::Moved),
                    "{what}"
                );
                let now = boxes(&ed);
                let (from, to) = (spans(&was, axis), spans(&now, axis));
                match spacing {
                    Spacing::Centers => {
                        let middles: Vec<f64> = to
                            .windows(2)
                            .map(|w| w[1].middle() - w[0].middle())
                            .collect();
                        assert!(even(&middles), "{what}: {middles:?}");
                    }
                    Spacing::Gaps => assert!(even(&gaps(&to)), "{what}: {:?}", gaps(&to)),
                    Spacing::Gap(gap) => assert!(
                        gaps(&to).iter().all(|g| (g - gap).abs() < 1e-6),
                        "{what}: {:?}",
                        gaps(&to)
                    ),
                }
                // The first stays, and the last does but for a typed gap.
                assert!((to[0].lo - from[0].lo).abs() < 1e-9, "{what}");
                if !matches!(spacing, Spacing::Gap(_)) {
                    assert!((to[3].hi - from[3].hi).abs() < 1e-9, "{what}");
                }
                // None turns, changes size or moves across.
                let across = 1 - axis.slot();
                for (a, b) in was.iter().zip(&now) {
                    assert!(a.size().distance(b.size()) < 1e-6, "{what}");
                    assert!((a.min[across] - b.min[across]).abs() < 1e-6, "{what}");
                }
                assert_eq!(state(&ed).3, before.3, "{what}: no relation");
                // There already, and that is no step.
                assert_eq!(
                    ed.distribute(axis, spacing),
                    Ok(Distributed::Already),
                    "{what}"
                );
                assert!(ed.undo());
                assert_eq!(state(&ed), before, "{what}: one step");
            }
        }
    }
}

#[test]
fn one_that_is_held_is_refused_and_nothing_moves() {
    for axis in AXES {
        for spacing in [Spacing::Centers, Spacing::Gaps, Spacing::Gap(3.0)] {
            let mut ed = Editor::default();
            let ids = [0.0, 10.0, 50.0, 100.0].map(|x| circle(&mut ed, at(axis, x, 0.0), 2.0));
            pick(&mut ed, &ids);
            let point = centre(&ed, ids[2]);
            let fix = relate(
                &mut ed,
                Constraint::Fix {
                    point,
                    at: at(axis, 50.0, 0.0),
                },
            );
            let (before, steps) = (state(&ed), ed.history.undo_depth());
            let refused = ed.distribute(axis, spacing).unwrap_err();
            assert_eq!(refused.why, "Can't distribute: held by Fix");
            assert_eq!(refused.held_by, [fix]);
            assert_eq!(state(&ed), before);
            assert_eq!(ed.history.undo_depth(), steps);
            // Held only across, it goes.
            ed.remove_relations(&[fix]);
            relate(
                &mut ed,
                match axis {
                    Axis::Horizontal => Constraint::FixY { point, y: 0.0 },
                    _ => Constraint::FixX { point, x: 0.0 },
                },
            );
            assert_eq!(ed.distribute(axis, spacing), Ok(Distributed::Moved));
        }
    }
}

/// Dimensioned to something that can't move, it is held by the dimension; to something that
/// can, it takes it along.
#[test]
fn a_dimension_to_what_is_not_picked_holds_or_pulls() {
    let mut ed = Editor::default();
    let ids = [0.0, 10.0, 100.0].map(|x| circle(&mut ed, v(x, 0.0), 2.0));
    let other = circle(&mut ed, v(10.0, 40.0), 2.0);
    let [a, b] = [ids[1], other].map(|c| centre(&ed, c));
    pick(&mut ed, &ids);
    let dimension = relate(&mut ed, Constraint::Distance { a, b, value: 40.0 });
    assert_eq!(
        ed.distribute(Axis::Horizontal, Spacing::Centers),
        Ok(Distributed::Moved)
    );
    assert!(ed.doc.point(a).unwrap().distance(v(50.0, 0.0)) < 1e-9);
    assert!(ed.undo());
    relate(
        &mut ed,
        Constraint::Fix {
            point: b,
            at: v(10.0, 40.0),
        },
    );
    let before = state(&ed);
    let refused = ed
        .distribute(Axis::Horizontal, Spacing::Centers)
        .unwrap_err();
    assert_eq!(refused.why, "Can't distribute: held by Distance");
    assert_eq!(refused.held_by, [dimension]);
    assert_eq!(state(&ed), before);
}

#[test]
fn overlapping_objects_overlap_evenly() {
    let mut ed = Editor::default();
    let ids = [0.0, 6.0, 8.0, 30.0].map(|x| rect(&mut ed, v(x, 0.0), v(20.0, 10.0)));
    pick(&mut ed, &ids.concat());
    let boxes = |ed: &Editor| ids.iter().map(|r| box_of(ed, r)).collect::<Vec<_>>();
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    let now = gaps(&spans(&boxes(&ed), Axis::Horizontal));
    assert!(now.iter().all(|g| (g + 10.0).abs() < 1e-9), "{now:?}");
    // And by as much as is typed.
    ed.distribute(Axis::Horizontal, Spacing::Gap(-4.0)).unwrap();
    let now = gaps(&spans(&boxes(&ed), Axis::Horizontal));
    assert!(now.iter().all(|g| (g + 4.0).abs() < 1e-9), "{now:?}");
    let before = state(&ed);
    assert!(
        ed.distribute(Axis::Horizontal, Spacing::Gap(f64::NAN))
            .is_err()
    );
    assert_eq!(state(&ed), before);
}

/// By gaps, what reaches furthest either way stays, though its center isn't the outermost.
#[test]
fn the_run_keeps_its_ends() {
    let boxes: Vec<Bounds> = [(0.0, 100.0), (30.0, 34.0), (120.0, 124.0), (60.0, 160.0)]
        .map(|(a, b)| Bounds {
            min: v(a, 0.0),
            max: v(b, 1.0),
        })
        .into();
    let by_gaps = shifts(&boxes, Axis::Horizontal, Spacing::Gaps);
    assert_eq!((by_gaps[0], by_gaps[3]), (0.0, 0.0));
    let by_centers = shifts(&boxes, Axis::Horizontal, Spacing::Centers);
    assert_eq!((by_centers[1], by_centers[2]), (0.0, 0.0));
}

/// In one place along the axis, they go in the order read across it, the same each time.
#[test]
fn ties_go_in_reading_order() {
    let mut ed = Editor::default();
    let ids =
        [v(0.0, 0.0), v(5.0, -20.0), v(5.0, 20.0), v(90.0, 0.0)].map(|c| circle(&mut ed, c, 1.0));
    pick(&mut ed, &ids);
    ed.distribute(Axis::Horizontal, Spacing::Centers).unwrap();
    let x = ids.map(|c| ed.doc.point(centre(&ed, c)).unwrap().x);
    assert!((x[2] - 30.0).abs() < 1e-9 && (x[1] - 60.0).abs() < 1e-9);
    // All in one place: nothing between them to share out, but a gap spreads them.
    let mut ed = Editor::default();
    let ids = [0.0; 3].map(|x| circle(&mut ed, v(x, 0.0), 1.0));
    pick(&mut ed, &ids);
    assert_eq!(
        ed.distribute(Axis::Horizontal, Spacing::Centers),
        Ok(Distributed::Already)
    );
    ed.distribute(Axis::Horizontal, Spacing::Gap(1.0)).unwrap();
    let x = ids.map(|c| ed.doc.point(centre(&ed, c)).unwrap().x);
    assert_eq!(x.map(|x| x.round()), [0.0, 3.0, 6.0]);
}

#[test]
fn what_is_joined_or_tied_is_one_object() {
    let mut ed = Editor::default();
    // An open run of two lines, and two circles.
    ed.doc.begin();
    let p = [v(0.0, 0.0), v(10.0, 5.0), v(20.0, 0.0)].map(|p| ed.doc.add_point(p));
    let run = [(0, 1), (1, 2)].map(|(a, b)| ed.doc.add_line(p[a], p[b]).unwrap());
    ed.commit("Run");
    let far = circle(&mut ed, v(100.0, 0.0), 2.0);
    pick(&mut ed, &[run[0], run[1], far]);
    assert!(!ed.can_distribute());
    assert!(ed.distribute(Axis::Horizontal, Spacing::Gaps).is_err());
    let near = circle(&mut ed, v(30.0, 0.0), 2.0);
    pick(&mut ed, &[run[0], run[1], near, far]);
    assert!(ed.can_distribute());
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    assert!(box_of(&ed, &run).min.distance(v(0.0, 0.0)) < 1e-9);
    assert!((ed.doc.point(centre(&ed, near)).unwrap().x - 59.0).abs() < 1e-9);

    // Dimensioned apart sideways, two go as one that way, and each by itself up and down.
    let mut ed = Editor::default();
    let ids = [v(0.0, 0.0), v(10.0, 30.0), v(20.0, 40.0), v(100.0, 100.0)]
        .map(|c| circle(&mut ed, c, 1.0));
    let [a, b] = [ids[1], ids[2]].map(|c| centre(&ed, c));
    relate(
        &mut ed,
        Constraint::HorizontalDistance { a, b, value: 10.0 },
    );
    pick(&mut ed, &ids);
    assert_eq!(
        ed.objects_picked(Axis::Horizontal).unwrap().objects.len(),
        3
    );
    assert_eq!(ed.objects_picked(Axis::Vertical).unwrap().objects.len(), 4);
    ed.distribute(Axis::Horizontal, Spacing::Centers).unwrap();
    let x = ids.map(|c| ed.doc.point(centre(&ed, c)).unwrap().x);
    assert!((x[1] - 45.0).abs() < 1e-9 && (x[2] - 55.0).abs() < 1e-9);
}

/// The same size and level with each other, as circles in a row are: they still spread.
#[test]
fn relations_that_let_them_slide_do_not_tie_them() {
    let mut ed = Editor::default();
    let ids = [0.0, 10.0, 25.0, 90.0].map(|x| circle(&mut ed, v(x, 0.0), 2.0));
    let c = ids.map(|c| centre(&ed, c));
    for i in 1..4 {
        relate(
            &mut ed,
            Constraint::Equal {
                a: ids[0],
                b: ids[i],
            },
        );
        relate(&mut ed, Constraint::HorizontalPoints { a: c[0], b: c[i] });
    }
    pick(&mut ed, &ids);
    let relations = ed.doc.constraints().count();
    ed.distribute(Axis::Horizontal, Spacing::Centers).unwrap();
    let x = c.map(|p| ed.doc.point(p).unwrap().x);
    assert!((x[1] - 30.0).abs() < 1e-7 && (x[2] - 60.0).abs() < 1e-7);
    assert_eq!(ed.doc.constraints().count(), relations);
    // Up and down they are one.
    assert_eq!(ed.objects_picked(Axis::Vertical).unwrap().objects.len(), 1);
}

#[test]
fn a_side_stands_for_its_closed_shape_and_a_grip_for_nothing() {
    let mut ed = Editor::default();
    let shapes = [0.0, 30.0, 100.0].map(|x| rect(&mut ed, v(x, 0.0), v(10.0, 10.0)));
    let [corner, _] = ends(&ed, shapes[1][0]);
    pick(&mut ed, &[shapes[0][0], shapes[1][1], shapes[2][2], corner]);
    ed.distribute(Axis::Horizontal, Spacing::Centers).unwrap();
    let b = box_of(&ed, &shapes[1]);
    assert!(b.center().distance(v(50.0, 0.0)) < 1e-7);
    assert!(b.size().distance(v(10.0, 10.0)) < 1e-7);
    // Points of their own are objects.
    ed.doc.begin();
    let points = [0.0, 1.0, 10.0].map(|x| ed.doc.add_point(v(x, -50.0)));
    ed.commit("Points");
    pick(&mut ed, &points);
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    assert!(ed.doc.point(points[1]).unwrap().distance(v(5.0, -50.0)) < 1e-9);
}

#[test]
fn a_locked_layer_holds_what_would_move() {
    let mut ed = Editor::default();
    let layer = ed.add_layer("Fixtures");
    let ids = [0.0, 10.0, 100.0].map(|x| circle(&mut ed, v(x, 0.0), 2.0));
    let text = ed.add_text(SketchText::new("Note", v(40.0, 0.0), 3.0));
    ed.doc.begin();
    let mut t = ed.doc.text(text).unwrap().clone();
    t.layer = layer;
    ed.doc.set_text(text, t);
    let locked = Layer {
        locked: true,
        ..ed.doc.layer(layer).unwrap().clone()
    };
    ed.doc.set_layer(layer, locked);
    ed.commit("Lock");
    pick(&mut ed, &ids);
    ed.selected_texts = [text].into();
    let before = state(&ed);
    let refused = ed
        .distribute(Axis::Horizontal, Spacing::Centers)
        .unwrap_err();
    assert_eq!(refused.why, "The layer Fixtures is locked");
    assert_eq!(state(&ed), before);
}

fn wall(ed: &mut Editor, at: &[DVec2]) -> WallId {
    let mut tool = WallTool::default();
    for p in at {
        let p = crate::editor::Pointer::new(*p, 10.0);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.sync();
    ed.doc.walls().map(|(id, _)| id).max().unwrap()
}

/// Partitions between two walls that aren't picked: they slide along them, staying joined, and
/// the gaps are between faces.
#[test]
fn walls_slide_along_the_walls_they_join() {
    let mut ed = Editor::default();
    let hosts = [0.0, 3000.0].map(|y| wall(&mut ed, &[v(0.0, y), v(9000.0, y)]));
    let partitions = [1000.0, 2000.0, 8000.0].map(|x| wall(&mut ed, &[v(x, 0.0), v(x, 3000.0)]));
    let tees = |ed: &Editor| {
        let ends = partitions.map(|w| ed.doc.wall(w).unwrap().ends.clone());
        ends.iter().flatten().filter(|e| e.tee.is_some()).count()
    };
    assert_eq!(tees(&ed), 6, "joined at both ends");
    let picks = partitions.map(|w| ed.wall_curves(w)).concat();
    pick(&mut ed, &picks);
    assert!(ed.can_distribute());
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    let middle = box_of(&ed, &ed.wall_curves(partitions[1]));
    assert!((middle.center().x - 4500.0).abs() < 1e-6, "{middle:?}");
    assert_eq!(tees(&ed), 6);
    for (host, y) in hosts.into_iter().zip([0.0, 3000.0]) {
        let b = box_of(&ed, &ed.wall_curves(host));
        assert_eq!((b.min, b.max), (v(0.0, y), v(9000.0, y)));
    }
    let faces = ed.wall_boxes();
    let row = partitions.map(|w| faces[&w]);
    assert!(even(&gaps(&spans(&row, Axis::Horizontal))));
    // A typed gap is from face to face.
    ed.distribute(Axis::Horizontal, Spacing::Gap(500.0))
        .unwrap();
    let faces = ed.wall_boxes();
    let row = partitions.map(|w| faces[&w]);
    let now = gaps(&spans(&row, Axis::Horizontal));
    assert!(now.iter().all(|g| (g - 500.0).abs() < 1e-6), "{now:?}");
}

/// Walls joined at a corner are one; an opening or an offset picked without what it follows
/// is refused.
#[test]
fn joined_walls_openings_and_offsets() {
    let mut ed = Editor::default();
    wall(&mut ed, &[v(0.0, 0.0), v(2000.0, 0.0)]);
    wall(&mut ed, &[v(2000.0, 0.0), v(2000.0, 2000.0)]);
    let host = wall(&mut ed, &[v(5000.0, 0.0), v(8000.0, 0.0)]);
    let last = wall(&mut ed, &[v(20000.0, 0.0), v(21000.0, 0.0)]);
    let all: Vec<EntityId> = ed
        .doc
        .walls()
        .map(|(id, _)| id)
        .collect::<Vec<_>>()
        .into_iter()
        .flat_map(|w| ed.wall_curves(w))
        .collect();
    pick(&mut ed, &all);
    assert_eq!(
        ed.objects_picked(Axis::Horizontal).unwrap().objects.len(),
        3
    );
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    let door = ed.place_opening(host, 0, 1500.0).expect("a door");
    let door: Vec<EntityId> = ed
        .build_picks(crate::build::BuildObject::Opening(door))
        .into_iter()
        .collect();
    let lines = [30000.0, 40000.0].map(|x| line(&mut ed, v(x, 0.0), v(x, 50.0)));
    let last = ed.wall_curves(last);
    let picks = [&door[..], &last, &lines].concat();
    pick(&mut ed, &picks);
    let refused = ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap_err();
    assert_eq!(
        refused.why,
        "A door or window slides along its wall: pick the wall"
    );

    let mut ed = Editor::default();
    let ids = [0.0, 20.0, 100.0].map(|x| circle(&mut ed, v(x, 0.0), 4.0));
    let ring = ed.offset(ids[1], 2.0, v(30.0, 0.0)).unwrap();
    let ring = ed.offset_curves(ring);
    pick(&mut ed, &[ids[0], ids[2], ring[0]]);
    let refused = ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap_err();
    assert_eq!(
        refused.why,
        "An offset's curves follow its source: pick the source"
    );
    // With its source it is part of it, and goes along.
    pick(&mut ed, &[ids[0], ids[1], ids[2], ring[0]]);
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
    let ring = box_of(&ed, &ring);
    assert!(ring.center().distance(v(50.0, 0.0)) < 1e-7);
    assert!(ring.size().distance(v(12.0, 12.0)) < 1e-7);
}

/// A wall that ends on one that isn't picked isn't pulled off it: refused, all of it.
#[test]
fn a_wall_is_not_pulled_off_the_one_it_ends_on() {
    for spacing in [Spacing::Centers, Spacing::Gaps, Spacing::Gap(100.0)] {
        let mut ed = Editor::default();
        wall(&mut ed, &[v(0.0, 0.0), v(0.0, 9000.0)]);
        let teed = wall(&mut ed, &[v(0.0, 3000.0), v(3000.0, 3000.0)]);
        let uprights = [-9000.0, 9000.0].map(|x| wall(&mut ed, &[v(x, 0.0), v(x, 3000.0)]));
        let tees = |ed: &Editor| {
            let ends = &ed.doc.wall(teed).unwrap().ends;
            ends.iter().filter(|e| e.tee.is_some()).count()
        };
        assert_eq!(tees(&ed), 1);
        let picks = [uprights[0], teed, uprights[1]].map(|w| ed.wall_curves(w));
        pick(&mut ed, &picks.concat());
        let (before, steps) = (state(&ed), ed.history.undo_depth());
        let refused = ed.distribute(Axis::Horizontal, spacing).unwrap_err();
        assert_eq!(refused.why, "Can't distribute: held by the walls it joins");
        assert_eq!(state(&ed), before);
        assert_eq!(ed.history.undo_depth(), steps);
        assert_eq!((tees(&ed), ed.out.notice.take()), (1, None));
    }
}

/// A wall that shares a corner with one that isn't picked takes the corner along; its mitre
/// changes with the other's direction, and the faces come out even all the same.
#[test]
fn walls_are_even_as_their_corners_are_made_again() {
    let mut ed = Editor::default();
    let left = wall(&mut ed, &[v(-9000.0, 0.0), v(-9000.0, 3000.0)]);
    let right = wall(&mut ed, &[v(9000.0, 0.0), v(9000.0, 3000.0)]);
    let middle = wall(&mut ed, &[v(-6000.0, 0.0), v(-3000.0, 0.0)]);
    let slanted = wall(&mut ed, &[v(-3000.0, 0.0), v(-2000.0, 3000.0)]);
    let shared = |ed: &Editor| {
        let of = |w| ed.doc.defining_points(ed.wall_curves(w));
        of(middle).intersection(&of(slanted)).count()
    };
    assert_eq!(shared(&ed), 1, "joined at the corner");
    let row = [left, middle, right];
    let picks = row.map(|w| ed.wall_curves(w)).concat();
    pick(&mut ed, &picks);
    let before = state(&ed);
    let went = ed.distribute(Axis::Horizontal, Spacing::Gaps);
    assert_eq!(went, Ok(Distributed::Moved));
    let faces = ed.wall_boxes();
    let now = gaps(&spans(&row.map(|w| faces[&w]), Axis::Horizontal));
    assert!((now[0] - now[1]).abs() < 1e-4, "{now:?}");
    assert_eq!(shared(&ed), 1);
    assert_eq!(
        ed.distribute(Axis::Horizontal, Spacing::Gaps),
        Ok(Distributed::Already)
    );
    assert!(ed.undo());
    assert_eq!(state(&ed), before, "one step");
}

/// Picks that relations tie into fewer than three are refused by the name of what ties them.
#[test]
fn too_few_for_the_relations_between_them_says_which() {
    let mut ed = Editor::default();
    let ids = [0.0, 10.0, 100.0].map(|x| circle(&mut ed, v(x, 0.0), 2.0));
    let c = ids.map(|c| centre(&ed, c));
    pick(&mut ed, &ids);
    let sideways = Constraint::HorizontalDistance {
        a: c[0],
        b: c[1],
        value: 10.0,
    };
    let sideways = relate(&mut ed, sideways);
    let refused = ed
        .distribute(Axis::Horizontal, Spacing::Centers)
        .unwrap_err();
    assert_eq!(
        refused.why,
        format!(
            "Can't distribute: held by {}",
            ed.doc.constraint(sideways).unwrap().type_name()
        )
    );
    assert_eq!(refused.held_by, [sideways]);
    // Tied both ways, it is still offered, to say so.
    let apart = Constraint::Distance {
        a: c[1],
        b: c[2],
        value: 90.0,
    };
    let apart = relate(&mut ed, apart);
    assert!(ed.can_distribute());
    let refused = ed
        .distribute(Axis::Horizontal, Spacing::Centers)
        .unwrap_err();
    assert_eq!(
        refused.why,
        "Can't distribute: held by the relations between them"
    );
    assert_eq!(refused.held_by, [sideways, apart]);
}

/// A relation that holds where they end up doesn't stop them on the way there.
#[test]
fn one_pulled_along_by_another_ends_in_its_place() {
    let mut ed = Editor::default();
    let ids = [0.0, 10.0, 20.0, 90.0].map(|x| circle(&mut ed, v(x, 0.0), 2.0));
    let c = ids.map(|c| centre(&ed, c));
    let equal = Constraint::EqualDistance {
        a: c[0],
        b: c[1],
        c: c[1],
        d: c[2],
    };
    relate(&mut ed, equal);
    pick(&mut ed, &ids);
    assert_eq!(
        ed.distribute(Axis::Horizontal, Spacing::Centers),
        Ok(Distributed::Moved)
    );
    for (p, x) in c.into_iter().zip([0.0, 30.0, 60.0, 90.0]) {
        let now = ed.doc.point(p).unwrap();
        assert!(now.distance(v(x, 0.0)) < 1e-6, "{now:?}");
    }
}

/// Inside a frame picked with them, equal gaps would turn the others' order round.
#[test]
fn gaps_that_would_turn_the_order_round_are_refused() {
    let mut ed = Editor::default();
    let frame = rect(&mut ed, v(50.0, 0.0), v(100.0, 100.0));
    let ids = [11.0, 41.0, 92.0].map(|x| circle(&mut ed, v(x, 0.0), 1.0));
    pick(&mut ed, &[&frame[..], &ids].concat());
    let before = state(&ed);
    let refused = ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap_err();
    assert_eq!(
        refused.why,
        "Can't distribute: with equal gaps the objects would pass each other. Space their centers instead"
    );
    pick(&mut ed, &ids);
    let refused = ed
        .distribute(Axis::Horizontal, Spacing::Gap(-5.0))
        .unwrap_err();
    assert_eq!(
        refused.why,
        "Can't distribute: with that gap the objects would pass each other"
    );
    assert_eq!(state(&ed), before);
    // Without the frame they are spaced.
    ed.distribute(Axis::Horizontal, Spacing::Gaps).unwrap();
}

#[test]
fn an_axis_seen_through_a_turned_view_runs_as_it_does_on_the_screen() {
    use drift_core::QuarterTurn;
    let boxes: Vec<Bounds> = [0.0, 30.0, 100.0]
        .map(|x| Bounds::from_center_half_size(DVec2::new(x, 0.0), DVec2::splat(5.0)))
        .to_vec();
    for turn in QuarterTurn::ALL {
        // The same row as it lies on the screen, in the model.
        let model: Vec<Bounds> = boxes
            .iter()
            .map(|b| Bounds::from_center_half_size(turn.undo(b.center()), DVec2::splat(5.0)))
            .collect();
        let axis = Axis::Horizontal.seen(turn);
        let by = spaced_boxes(&model, axis, Spacing::Gap(10.0)).unwrap();
        let by: Vec<DVec2> = by.into_iter().map(|v| turn.apply(v)).collect();
        let want = [0.0, -10.0, -60.0].map(|x| DVec2::new(x, 0.0));
        for (a, b) in by.iter().zip(want) {
            assert!(a.distance(b) < 1e-9, "{turn:?}: the leftmost stays: {by:?}");
        }
        // Those level with each other go as they are read: from the top, and from the left.
        for (axis, way) in [(Axis::Horizontal, DVec2::NEG_Y), (Axis::Vertical, DVec2::X)] {
            let level = [0.0, 30.0, 60.0]
                .map(|d| Bounds::from_center_half_size(turn.undo(way * d), DVec2::splat(5.0)));
            let by = spaced_boxes(&level, axis.seen(turn), Spacing::Gap(10.0)).unwrap();
            let along = |v: DVec2| turn.apply(v).dot(axis.way());
            let by: Vec<f64> = by.into_iter().map(along).collect();
            for (a, b) in by.iter().zip([0.0, 20.0, 40.0]) {
                assert!((a - b).abs() < 1e-9, "{turn:?} {axis:?}: {by:?}");
            }
        }
    }
}
