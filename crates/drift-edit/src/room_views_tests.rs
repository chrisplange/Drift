//! Tests of the elevations drawn from a room's plan, and of what was drawn on them, as the plan
//! changes.

use drift_core::{
    Annotation, Constraint, DVec2, Document, EntityId, LayerId, LineKind, ModelSource, Path, Shape,
    Wall, WallId,
};

use crate::editor::Editor;
use crate::room_views::{Missing, Thing};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

fn wall(doc: &mut Document, a: EntityId, b: EntityId) -> WallId {
    let l = doc.add_line(a, b).unwrap();
    doc.set_style(l, LineKind::Construction);
    let path = Path {
        curves: vec![l],
        closed: false,
    };
    let path = doc.add_path(path).unwrap();
    doc.add_wall(Wall::new(path, 200.0, LayerId::DEFAULT))
        .unwrap()
}

/// A room with its corners (of the walls' centrelines) at `corners`, and its walls in order.
fn room(corners: &[DVec2]) -> (Editor, Vec<EntityId>, Vec<WallId>) {
    let mut doc = Document::new();
    let p: Vec<EntityId> = corners.iter().map(|c| doc.add_point(*c)).collect();
    let walls = (0..p.len()).map(|k| wall(&mut doc, p[k], p[(k + 1) % p.len()]));
    let walls = walls.collect::<Vec<_>>();
    drift_geom::walls::regenerate(&mut doc);
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    ed.set_drawing_wall_height("2400").unwrap();
    (ed, p, walls)
}

/// 8 m by 3 m inside its walls, its far wall (the third) with three alike windows 2 m apart.
fn long_room() -> (Editor, Vec<EntityId>, Vec<drift_core::OpeningId>) {
    let (mut ed, p, walls) = room(&[
        V(-100.0, -100.0),
        V(8100.0, -100.0),
        V(8100.0, 3100.0),
        V(-100.0, 3100.0),
    ]);
    ed.set_opening_family("window.fixed");
    // (The wall runs from right to left.)
    let windows: Vec<_> = [700.0, 2700.0, 4700.0]
        .iter()
        .map(|u| ed.place_opening(walls[2], 0, *u).unwrap())
        .collect();
    ed.edit_openings(&windows, "Size", |o| {
        o.height = 1000.0;
        o.sill = Some(drift_core::Amount::from(900.0));
    });
    (ed, p, windows)
}

const MIDDLE: DVec2 = DVec2::new(4000.0, 1500.0);

fn record(ed: &Editor) -> &ModelSource {
    ed.doc.models().next().unwrap().1
}

/// The upright lines of a view that are drawn from `thing`, from left to right, where they are.
fn uprights(ed: &Editor, view: usize, thing: Thing) -> Vec<(EntityId, f64)> {
    let mut out: Vec<(EntityId, f64)> = record(ed).views[view]
        .curves
        .iter()
        .filter_map(|c| c.id)
        .filter(|id| ed.drawn_from(*id) == Some(thing))
        .filter_map(|id| match ed.doc.shape(id)? {
            Shape::Line { a, b } if (a.x - b.x).abs() < 1e-6 => Some((id, a.x)),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

fn slide(ed: &mut Editor, windows: &[drift_core::OpeningId], by: f64) {
    ed.doc.begin();
    let mut starts: Vec<_> = windows
        .iter()
        .map(|o| (ed.opening_span(*o).unwrap().0, *o))
        .collect();
    // (The one ahead first, so that they don't run into each other.)
    starts.sort_by(|a, b| (b.0 * by.signum()).total_cmp(&(a.0 * by.signum())));
    for (u, o) in starts {
        assert!(ed.slide_opening(o, u + by));
    }
    assert!(ed.commit("Slide"));
}

fn draw(ed: &mut Editor, points: &[DVec2]) -> Vec<EntityId> {
    ed.doc.begin();
    let p: Vec<EntityId> = points.iter().map(|p| ed.doc.add_point(*p)).collect();
    let lines = p.windows(2).map(|w| ed.doc.add_line(w[0], w[1]).unwrap());
    let lines = lines.collect();
    assert!(ed.commit("Draw"));
    lines
}

fn ends(ed: &Editor, id: EntityId) -> [DVec2; 2] {
    let [a, b] = ed.doc.get(id).unwrap().kind.ends().unwrap();
    [a, b].map(|p| ed.doc.point(p).unwrap())
}

#[test]
fn a_rooms_elevations_are_its_own_walls_and_no_more() {
    // Two rooms: the other, to the right, isn't in the first one's elevations.
    let (mut ed, p, _) = room(&[
        V(0.0, 0.0),
        V(4000.0, 0.0),
        V(4000.0, 3000.0),
        V(0.0, 3000.0),
    ]);
    ed.doc.begin();
    let q = [V(9000.0, 0.0), V(9000.0, 3000.0)].map(|at| ed.doc.add_point(at));
    wall(&mut ed.doc, p[1], q[0]);
    wall(&mut ed.doc, q[0], q[1]);
    wall(&mut ed.doc, q[1], p[2]);
    assert!(ed.commit("Another room"));
    let made = ed.make_room_views(V(2000.0, 1500.0), None).unwrap();
    assert_eq!(made.lines, 16, "{made:?}");
    let sizes: Vec<_> = record(&ed).views.iter().map(|v| v.bounds.size()).collect();
    let (long, short) = (V(3800.0, 2400.0), V(2800.0, 2400.0));
    for (size, want) in sizes.iter().zip([long, short, long, short]) {
        assert!(size.distance(want) < 1e-6, "{sizes:?}");
    }
    // The mark points at a view for each way it looks, and it is all one step.
    let (_, mark) = ed.doc.annotations().next().unwrap();
    assert!(mark.links().iter().all(|(v, _)| v.is_some()));
    assert_eq!(ed.doc.views().count(), 4);
    ed.undo();
    assert_eq!(ed.doc.annotations().count(), 0);
    assert_eq!(ed.doc.views().count(), 0);
}

#[test]
fn a_height_the_plan_doesnt_say_is_asked_for() {
    let (mut ed, _, windows) = long_room();
    ed.edit_openings(&windows[..1], "Sill", |o| o.sill = None);
    ed.set_drawing_wall_height("").unwrap();
    let missing = ed.room_heights_missing(MIDDLE).unwrap();
    assert_eq!(missing, [Missing::Walls, Missing::Sill(windows[0])]);
    let before = ed.doc.clone();
    assert!(ed.make_room_views(MIDDLE, None).is_err());
    assert_eq!(ed.doc, before, "refused, nothing is left behind");
    assert!(!ed.history.can_redo());
    assert!(ed.say_room_heights(&[(missing[0], 2400.0), (missing[1], 900.0)]));
    assert_eq!(ed.room_heights_missing(MIDDLE).unwrap(), []);
    assert!(ed.make_room_views(MIDDLE, None).is_ok());
    assert!(ed.room_heights_missing(V(-5000.0, 0.0)).is_err());
}

/// Matched by where they are, the lines of two would be taken for their neighbours'.
#[test]
fn alike_windows_moved_by_their_spacing_stay_themselves() {
    let (mut ed, _, windows) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let was: Vec<_> = windows
        .iter()
        .map(|w| uprights(&ed, 0, Thing::Opening(*w)))
        .collect();
    // A dimension from the room's side to each window's.
    let left = record(&ed).views[0].bounds.min.x + record(&ed).views[0].at.x;
    let side = record(&ed).views[0].curves.iter().filter_map(|c| c.id);
    let side = side.into_iter().find(|id| {
        let [a, b] = ends(&ed, *id);
        (a.x - left).abs() < 1e-6 && (b.x - left).abs() < 1e-6
    });
    let side = side.unwrap();
    ed.doc.begin();
    let mut dims = Vec::new();
    for w in &was {
        let c = Constraint::PointLineDistance {
            point: ed.doc.get(w[0].0).unwrap().kind.ends().unwrap()[0],
            line: side,
            value: w[0].1 - left,
        };
        let id = ed.doc.add_constraint(c).unwrap();
        ed.doc.set_driven(id, true).unwrap();
        dims.push(id);
    }
    assert!(ed.commit("Dimensions"));
    let read = |ed: &Editor| -> Vec<f64> {
        let of = |id: &drift_core::ConstraintId| {
            drift_solver::measure(&ed.doc, ed.doc.constraint(*id).unwrap()).unwrap()
        };
        dims.iter().map(of).collect()
    };
    let before = read(&ed);
    slide(&mut ed, &windows, 2000.0);
    let report = ed.follow_room_views().unwrap();
    assert!(report.lost.is_empty(), "{report:?}");
    // (The wall runs the other way than its elevation: to the left.)
    for (now, was) in read(&ed).iter().zip(&before) {
        assert!((now - was + 2000.0).abs() < 1e-6, "{before:?}");
    }
    for (w, was) in windows.iter().zip(&was) {
        let now = uprights(&ed, 0, Thing::Opening(*w));
        assert_eq!(now.len(), was.len());
        for (now, was) in now.iter().zip(was) {
            assert_eq!(now.0, was.0, "the same line");
            assert!((now.1 - was.1 + 2000.0).abs() < 1e-6);
        }
    }
}

#[test]
fn what_is_drawn_on_a_window_goes_with_it_and_the_rest_stays() {
    let (mut ed, _, windows) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let w = uprights(&ed, 0, Thing::Opening(windows[1]));
    let (x0, x1) = (w[0].1, w[w.len() - 1].1);
    let floor = record(&ed).views[0].at.y;
    let at = |x: f64, z: f64| V(x, floor + z);
    let casing = draw(
        &mut ed,
        &[
            at(x0 - 90.0, 900.0),
            at(x0 - 90.0, 1990.0),
            at(x1 + 90.0, 1990.0),
            at(x1 + 90.0, 900.0),
        ],
    );
    let blind = draw(&mut ed, &[at(x0 + 10.0, 1500.0), at(x1 - 10.0, 1500.0)]);
    let rail = draw(&mut ed, &[at(x0 - 900.0, 800.0), at(x1 + 900.0, 800.0)]);
    let curtain = draw(&mut ed, &[at(x0 - 40.0, 100.0), at(x0 - 40.0, 2100.0)]);
    assert_eq!(ed.follow_room_views(), None, "nothing in the plan changed");
    let drawn = |ed: &Editor| [casing[0], blind[0], rail[0], curtain[0]].map(|id| ends(ed, id)[0]);
    let was = drawn(&ed);
    let before = ed.doc.clone();
    let steps = ed.history.undo_depth();
    slide(&mut ed, &windows[1..2], 300.0);
    let report = ed.follow_room_views().unwrap();
    let now = drawn(&ed);
    let gone = |k: usize| (now[k] - was[k]).x;
    assert!((gone(0) + 300.0).abs() < 1e-6, "the casing round it");
    assert!((gone(1) + 300.0).abs() < 1e-6, "the blind on it");
    assert_eq!((gone(2), gone(3)), (0.0, 0.0), "what is on the wall");
    assert_eq!(report.carried, 2);
    // The curtain beside it is neither: it is said, not guessed.
    assert_eq!(report.look_at.into_iter().collect::<Vec<_>>(), curtain);
    // One step with the edit, back and forth, and nothing to do after either.
    assert_eq!(ed.history.undo_depth(), steps + 1);
    let after = ed.doc.clone();
    ed.undo();
    assert_eq!(ed.doc, before);
    assert_eq!(ed.follow_room_views(), None);
    ed.redo();
    assert_eq!(ed.doc, after);
    assert_eq!(ed.follow_room_views(), None);
}

#[test]
fn a_plan_moved_whole_leaves_its_elevations_where_they_are() {
    let (mut ed, p, windows) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let was = uprights(&ed, 0, Thing::Opening(windows[0]));
    let loose = draw(
        &mut ed,
        &[V(was[0].1 - 700.0, 0.0), V(was[0].1 - 700.0, 90.0)],
    );
    ed.follow_room_views();
    let at = ends(&ed, loose[0]);
    let by = V(1234.0, -777.0);
    ed.doc.begin();
    for p in &p {
        let to = ed.doc.point(*p).unwrap() + by;
        ed.doc.set_point(*p, to).unwrap();
    }
    let (id, mut mark) = ed
        .doc
        .annotations()
        .map(|(id, a)| (id, a.clone()))
        .next()
        .unwrap();
    if let Annotation::Elevation { at, .. } = &mut mark {
        *at += by;
    }
    ed.doc.set_annotation(id, mark).unwrap();
    assert!(ed.commit("Move the plan"));
    ed.follow_room_views();
    for (now, was) in uprights(&ed, 0, Thing::Opening(windows[0]))
        .iter()
        .zip(&was)
    {
        assert_eq!(now.0, was.0);
        assert!((now.1 - was.1).abs() < 1e-3, "{now:?} {was:?}");
    }
    assert_eq!(ends(&ed, loose[0]), at);
    // And it goes on following from there.
    slide(&mut ed, &windows[..1], 100.0);
    ed.follow_room_views().unwrap();
    let now = uprights(&ed, 0, Thing::Opening(windows[0]));
    assert!((now[0].1 - was[0].1 + 100.0).abs() < 1e-3);
}

#[test]
fn a_line_of_an_elevation_moved_by_hand_is_put_back() {
    let (mut ed, _, windows) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let was = uprights(&ed, 0, Thing::Opening(windows[0]));
    let [p, _] = ed.doc.get(was[0].0).unwrap().kind.ends().unwrap();
    ed.doc.begin();
    let at = ed.doc.point(p).unwrap();
    ed.doc.set_point(p, at + V(55.0, 20.0)).unwrap();
    assert!(ed.commit("Drag"));
    let report = ed.follow_room_views().unwrap();
    assert!(report.put_back > 0);
    assert_eq!(uprights(&ed, 0, Thing::Opening(windows[0])), was);
}

#[test]
fn a_nearer_wall_of_a_room_in_an_l_hides_what_is_behind_it() {
    // 6 by 5 m with its upper right corner taken out.
    let (mut ed, _, _) = room(&[
        V(-100.0, -100.0),
        V(6100.0, -100.0),
        V(6100.0, 2100.0),
        V(3100.0, 2100.0),
        V(3100.0, 5100.0),
        V(-100.0, 5100.0),
    ]);
    ed.make_room_views(V(1500.0, 1000.0), None).unwrap();
    let up = &record(&ed).views[0];
    assert!((up.bounds.size() - V(6000.0, 2400.0)).length() < 1e-6);
    // Looking up the page: the room's outline, and the corner where the nearer wall starts.
    let inner: Vec<_> = up
        .curves
        .iter()
        .filter(|c| c.ink != drift_core::ModelInk::Cut)
        .map(|c| c.shape)
        .collect();
    let [Shape::Line { a, b }] = inner[..] else {
        panic!("{inner:?}");
    };
    let step = up.bounds.min.x + 3000.0;
    assert!(
        (a.x - step).abs() < 1e-6 && (b.x - step).abs() < 1e-6,
        "{inner:?}"
    );
}

#[test]
fn a_cabinet_is_as_high_as_it_says_and_follows_its_values() {
    let (mut ed, _, _) = long_room();
    let all = crate::library::cabinets::entries();
    let entry = all
        .iter()
        .find(|e| e.block.name.starts_with("Wall Cabinet"))
        .unwrap();
    let (block, set) = ed.library_type(entry);
    ed.place_copy(block, set, V(1000.0, 3000.0), 0.0, false);
    let (copy, _) = ed.doc.instances().next().unwrap();
    ed.make_room_views(MIDDLE, None).unwrap();
    let tops = |ed: &Editor| -> f64 {
        let v = &record(ed).views[0];
        let own = v.curves.iter().filter(|c| {
            c.id.is_some_and(|id| ed.drawn_from(id) == Some(Thing::Copy(copy)))
        });
        own.map(|c| c.shape.bounds().max.y).fold(0.0, f64::max)
    };
    assert!((tops(&ed) - 84.0 * 25.4).abs() < 1e-6, "{}", tops(&ed));
    let height = ed.doc.block(block).unwrap().sketch.as_ref().unwrap();
    let height = height.variable_named(crate::room_views::HEIGHT).unwrap();
    ed.selected_instances = [copy].into();
    ed.set_copy_value(height, "36 in").unwrap();
    ed.follow_room_views().unwrap();
    assert!((tops(&ed) - 90.0 * 25.4).abs() < 1e-6, "{}", tops(&ed));
    // Taken out of the plan, it is gone from its elevations.
    ed.selected_instances = [copy].into();
    ed.delete_selection();
    ed.follow_room_views().unwrap();
    assert_eq!(tops(&ed), 0.0);
}

#[test]
fn elevations_go_on_following_after_the_drawing_is_opened_again() {
    let (mut ed, _, windows) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let text = drift_io::save(&ed.doc, &Default::default());
    let mut ed = Editor::new(drift_io::load(&text).unwrap().0);
    assert_eq!(ed.follow_room_views(), None, "as it was left");
    let was = uprights(&ed, 0, Thing::Opening(windows[2]));
    slide(&mut ed, &windows[2..], 150.0);
    ed.follow_room_views().unwrap();
    let now = uprights(&ed, 0, Thing::Opening(windows[2]));
    assert_eq!(now.len(), was.len());
    for (now, was) in now.iter().zip(&was) {
        assert_eq!(now.0, was.0);
        assert!((now.1 - was.1 + 150.0).abs() < 1e-3);
    }
}

#[test]
fn what_hangs_from_the_ceiling_goes_with_it_and_a_full_line_is_said_to_fall_short() {
    let (mut ed, p, _) = long_room();
    ed.make_room_views(MIDDLE, None).unwrap();
    let v = &record(&ed).views[0];
    let (lo, hi) = (v.bounds.min + v.at, v.bounds.max + v.at);
    let lamp = draw(
        &mut ed,
        &[V(lo.x + 400.0, hi.y), V(lo.x + 400.0, hi.y - 300.0)],
    );
    let tile = draw(
        &mut ed,
        &[V(lo.x + 10.0, lo.y + 850.0), V(hi.x - 10.0, lo.y + 850.0)],
    );
    let end = draw(
        &mut ed,
        &[V(hi.x, lo.y + 200.0), V(hi.x - 90.0, lo.y + 200.0)],
    );
    ed.follow_room_views();
    let at = |ed: &Editor, l: &[EntityId]| ends(ed, l[0])[0];
    let was = [&lamp, &tile, &end].map(|l| at(&ed, l));
    ed.set_drawing_wall_height("2700").unwrap();
    let report = ed.follow_room_views().unwrap();
    assert_eq!((report.carried, report.to_look_at), (1, 0));
    assert!((at(&ed, &lamp) - was[0] - V(0.0, 300.0)).length() < 1e-6);
    assert_eq!([at(&ed, &tile), at(&ed, &end)], [was[1], was[2]]);
    // The room longer to the right by 500: the tile no longer reaches.
    ed.doc.begin();
    for p in &p[1..3] {
        let to = ed.doc.point(*p).unwrap() + V(500.0, 0.0);
        ed.doc.set_point(*p, to).unwrap();
    }
    assert!(ed.commit("Longer"));
    let report = ed.follow_room_views().unwrap();
    assert!((at(&ed, &end) - was[2] - V(500.0, 0.0)).length() < 1e-6);
    assert_eq!(report.look_at.into_iter().collect::<Vec<_>>(), tile);
}

#[test]
fn a_casing_carried_over_the_next_cabinet_is_said_though_it_touched_it_before() {
    let (mut ed, _, windows) = long_room();
    let all = crate::library::cabinets::entries();
    let of = |name: &str| all.iter().find(|e| e.block.name.starts_with(name)).unwrap();
    let (block, set) = ed.library_type(of("Tall Cabinet"));
    // (The last window is the furthest left: a tall cabinet stands just right of it.)
    let w = ed.opening_span(windows[2]).unwrap();
    let right = 8100.0 - w.0;
    ed.place_copy(block, set, V(right + 80.0, 3000.0), 0.0, false);
    ed.make_room_views(MIDDLE, None).unwrap();
    let w = uprights(&ed, 0, Thing::Opening(windows[2]));
    let (x0, x1) = (w[0].1, w[w.len() - 1].1);
    let floor = record(&ed).views[0].at.y;
    let at = |x: f64, z: f64| V(x, floor + z);
    let casing = [
        at(x0 - 90.0, 810.0),
        at(x1 + 90.0, 810.0),
        at(x1 + 90.0, 1990.0),
        at(x0 - 90.0, 1990.0),
    ];
    let casing = draw(&mut ed, &casing);
    let blind = draw(&mut ed, &[at(x0 + 10.0, 1500.0), at(x1 - 10.0, 1500.0)]);
    ed.follow_room_views();
    // Away from it, all is well.
    slide(&mut ed, &windows[2..], 50.0);
    let report = ed.follow_room_views().unwrap();
    assert_eq!((report.carried, report.to_look_at), (2, 0), "{report:?}");
    slide(&mut ed, &windows[2..], -300.0);
    let report = ed.follow_room_views().unwrap();
    assert_eq!(report.carried, 2);
    for line in [casing[0], blind[0]] {
        assert!(report.look_at.contains(&line), "{report:?}");
    }
}
