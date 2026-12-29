//! Turning one of two T-joined walls (#985): what is turned stays where the turn puts it, at its
//! lengths, whatever relations are on either.

use drift_core::{LayerId, LineKind, Path, Wall, WallId};

use super::*;

const THICK: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A run of wall, and a second wall that starts on it: a T.
struct Tee {
    ed: Editor,
    walls: [WallId; 2],
    points: [Vec<EntityId>; 2],
    lines: [Vec<EntityId>; 2],
}

/// `run`, and a wall along `second` teed on the run's piece `on`.
fn tee(run: &[DVec2], on: u16, second: [DVec2; 2]) -> Tee {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let mut wall = |at: &[DVec2], tee| {
        let points: Vec<EntityId> = at.iter().map(|at| ed.doc.add_point(*at)).collect();
        let curves: Vec<EntityId> = points
            .windows(2)
            .map(|p| ed.doc.add_line(p[0], p[1]).unwrap())
            .collect();
        for &line in &curves {
            ed.doc.set_style(line, LineKind::Construction);
        }
        let path = Path {
            curves: curves.clone(),
            closed: false,
        };
        let mut wall = Wall::new(ed.doc.add_path(path).unwrap(), THICK, LayerId::DEFAULT);
        wall.ends[0].tee = tee;
        (ed.doc.add_wall(wall).unwrap(), points, curves)
    };
    let (host, p, l) = wall(run, None);
    let (branch, q, m) = wall(&second, Some((host, on)));
    assert!(ed.commit("Walls"));
    let t = Tee {
        ed,
        walls: [host, branch],
        points: [p, q],
        lines: [l, m],
    };
    assert!(t.teed());
    t
}

impl Tee {
    fn teed(&self) -> bool {
        let second = self.ed.doc.wall(self.walls[1]).unwrap();
        second.ends[0].tee.is_some_and(|(h, _)| h == self.walls[0])
    }

    /// Where a wall's points are. (The second's joined end goes where it comes to the run's own
    /// end: they are one point then.)
    fn at(&self, wall: usize) -> Vec<DVec2> {
        let at = self.points[wall].iter();
        at.filter_map(|p| self.ed.doc.point(*p).ok()).collect()
    }

    /// Whether the second wall's joined end is on the run.
    fn meets(&self) -> bool {
        let joined = self.ed.doc.point(self.points[1][0]);
        joined.map_or(true, |at| off(&self.at(0), at) < 1e-6)
    }

    fn relate(&mut self, c: Constraint) {
        // (One the others already say is refused.)
        let _ = self.ed.add_constraints("Relate", &[c]);
    }

    /// Turn a wall alone, as the Rotate tool does with R, a pivot picked with B, and the angle
    /// typed. Whether it did.
    fn turn(&mut self, wall: usize, pivot: DVec2, degrees: f64) -> bool {
        let ed = &mut self.ed;
        ed.out.notice = None;
        ed.selection = self.lines[wall].iter().copied().collect();
        let mut tool = SelectTool::default();
        let p = Pointer::new(pivot, 0.5);
        assert!(tool.key(ToolKey::R, Some(&p), ed));
        assert!(tool.key(ToolKey::B, None, ed));
        tool.handle(Input::Click(p, Modifiers::default()), ed);
        tool.set_typed([Some(degrees), None]);
        tool.commit_typed(&p, ed);
        let refused = ed.out.notice.as_deref().unwrap_or_default();
        !(refused.contains("Can't") || refused.contains("undone"))
    }

    /// The most any point moves when the drawing is saved and opened again.
    fn moves_when_opened(&self) -> f64 {
        let text = drift_io::save(&self.ed.doc, &Default::default());
        let again = Editor::new(drift_io::load(&text).unwrap().0);
        let points = self.points.iter().flatten();
        points
            .filter_map(|p| Some((self.ed.doc.point(*p).ok()?, again.doc.point(*p).ok()?)))
            .map(|(was, now)| was.distance(now))
            .fold(0.0, f64::max)
    }
}

/// How far a place is from a wall's centreline.
fn off(wall: &[DVec2], at: DVec2) -> f64 {
    wall.windows(2)
        .map(|p| drift_geom::distance(&drift_core::Shape::Line { a: p[0], b: p[1] }, at))
        .fold(f64::INFINITY, f64::min)
}

/// Whether an end of a run or of a wall `second` just happens to be in or by the other of the
/// two, which joins it there: anywhere, or (`teed`) but for the end the second starts from.
fn joined_by_chance(run: &[DVec2], second: &[DVec2], teed: bool) -> bool {
    let near = |wall: &[DVec2], at: DVec2| off(wall, at) < 3.0 * THICK;
    let ends = [run[0], run[run.len() - 1]];
    near(run, second[1])
        || !teed && near(run, second[0])
        || (ends.iter()).any(|e| near(second, *e) && !(teed && e.distance(second[0]) < 1.0))
}

fn turned(at: &[DVec2], pivot: DVec2, degrees: f64) -> Vec<DVec2> {
    let rotor = drift_core::blocks::exact_rotor(degrees);
    at.iter()
        .map(|p| pivot + rotor.rotate(*p - pivot))
        .collect()
}

fn apart(a: &[DVec2], b: &[DVec2]) -> f64 {
    assert_eq!(a.len(), b.len());
    let pairs = a.iter().zip(b);
    pairs.map(|(a, b)| a.distance(*b)).fold(0.0, f64::max)
}

/// The issue's two examples: a run with one dimension up between its ends, turned half round,
/// and a second wall that isn't turned.
fn turn_the_run_half_round(up: f64, pivot: DVec2, end: DVec2) {
    let run = [v(0.0, 0.0), v(3500.0, 0.0), v(3500.0, up)];
    let mut t = tee(&run, 0, [v(500.0, 0.0), v(500.0, -2000.0)]);
    let dim = Constraint::VerticalDistance {
        a: t.points[0][0],
        b: t.points[0][2],
        value: up,
    };
    t.ed.add_constraints("Relate", &[dim]).unwrap();
    assert!(t.turn(0, pivot, 180.0));

    let there = turned(&run, pivot, 180.0);
    assert!(apart(&t.at(0), &there) < 1e-6, "{:?}", t.at(0));
    assert!(t.ed.analysis().conflicts.is_empty());
    assert!(t.meets());
    // The second wall stretches: its other end stays.
    let second = t.at(1);
    assert!(second.last().unwrap().distance(v(500.0, -2000.0)) < 1e-6);
    assert!(there[2].distance(end) < 1e-9);
    if let [joined, _] = second[..] {
        assert!(joined.distance(end) < 1e-6, "{second:?}");
    }
    assert!(t.moves_when_opened() < 1e-6);
}

#[test]
fn a_turned_run_with_a_dimension_shows_no_conflict_where_a_wall_ends_on_it() {
    turn_the_run_half_round(3500.0, v(2000.0, 4500.0), v(500.0, 5500.0));
}

#[test]
fn a_turned_run_with_a_dimension_keeps_its_lengths_where_a_wall_ends_on_it() {
    turn_the_run_half_round(1000.0, v(4500.0, 3500.0), v(5500.0, 6000.0));
}

/// The second wall turned away from the run lets go of it, and the run stays as it is.
#[test]
fn a_wall_turned_away_from_the_run_it_ends_on_leaves_the_run_alone() {
    let run = [v(0.0, 0.0), v(3500.0, 0.0), v(3500.0, 2500.0)];
    let second = [v(1500.0, 0.0), v(1500.0, -2000.0)];
    let mut t = tee(&run, 0, second);
    let level = Constraint::Vertical {
        line: t.lines[1][0],
    };
    let dim = Constraint::VerticalDistance {
        a: t.points[0][0],
        b: t.points[0][2],
        value: 2500.0,
    };
    t.ed.add_constraints("Relate", &[level]).unwrap();
    t.ed.add_constraints("Relate", &[dim]).unwrap();
    let pivot = v(1500.0, -2000.0);
    assert!(t.turn(1, pivot, 90.0));
    assert!(apart(&t.at(1), &turned(&second, pivot, 90.0)) < 1e-6);
    assert!(apart(&t.at(0), &run) < 1e-6, "{:?}", t.at(0));
    assert!(!t.teed());
    assert!(t.ed.analysis().conflicts.is_empty());
}

/// A second wall kept square to the piece of the run it ends on can't stay so and reach it where
/// that turns alone, about where its other end is: the turn isn't refused, and the run stays put.
#[test]
fn a_run_with_a_wall_kept_square_to_it_still_turns() {
    let run = [v(0.0, 0.0), v(3200.0, 0.0), v(3200.0, 1150.0)];
    let mut t = tee(&run, 1, [v(3200.0, 800.0), v(1150.0, 800.0)]);
    let square = Constraint::Perpendicular {
        a: t.lines[0][1],
        b: t.lines[1][0],
    };
    t.ed.add_constraints("Relate", &[square]).unwrap();
    let pivot = v(2200.0, 2500.0);
    assert!(t.turn(0, pivot, 90.0), "{:?}", t.ed.out.notice);
    assert!(apart(&t.at(0), &turned(&run, pivot, 90.0)) < 1e-6);
    assert!(t.ed.analysis().conflicts.is_empty());
}

/// Runs at random with relations at random, and a second wall that nothing holds, that is held
/// level or plumb, or whose far end is fixed: either wall turned alone stays where the turn puts
/// it, with no conflict, and a second wall that stays meets the run it ends on.
#[test]
fn random_turns_of_one_of_two_t_joined_walls_leave_it_where_it_was_turned() {
    let mut seed = 985u64;
    let mut random = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let mut done = [0, 0];
    for case in 0..240 {
        let round = |x: f64| (x / 50.0).round() * 50.0;
        let square = random() < 0.7;
        let lean = if square { 0.0 } else { 900.0 };
        let mut run = vec![
            v(0.0, 0.0),
            v(
                round(1500.0 + 3500.0 * random()),
                round(lean * (random() - 0.5)),
            ),
        ];
        for k in 0..(1 + usize::from(random() < 0.3)) {
            let step = round(1000.0 + 3000.0 * random()) * if random() < 0.5 { 1.0 } else { -1.0 };
            let step = if k == 0 { v(0.0, step) } else { v(step, 0.0) };
            let off = v(random() - 0.5, random() - 0.5) * lean;
            run.push(run[run.len() - 1] + step + off);
        }
        let on = (random() * (run.len() - 1) as f64) as usize;
        let along = run[on + 1] - run[on];
        let from = run[on] + along * (0.2 + 0.6 * random());
        let out = along.normalize().perp() * if random() < 0.5 { 1.0 } else { -1.0 };
        let second = [from, from + out * round(800.0 + 2200.0 * random())];
        let mut t = tee(&run, on as u16, second);
        if joined_by_chance(&run, &second, true) {
            continue;
        }
        let points = t.points[0].clone();
        for _ in 0..(random() * 4.0) as usize {
            let [i, j] = [0; 2].map(|_| (random() * run.len() as f64) as usize);
            let (a, b, off) = (points[i], points[j], (run[j] - run[i]).abs());
            let k = i.min(run.len() - 2);
            let line = t.lines[0][k];
            match (random() * 4.0) as usize {
                0 if off.x > 0.0 => t.relate(Constraint::HorizontalDistance { a, b, value: off.x }),
                1 if off.y > 0.0 => t.relate(Constraint::VerticalDistance { a, b, value: off.y }),
                2 if i != j => {
                    let value = off.length();
                    t.relate(Constraint::Distance { a, b, value });
                }
                3 if square && k != 1 => t.relate(Constraint::Horizontal { line }),
                3 if square => t.relate(Constraint::Vertical { line }),
                _ => {}
            }
        }
        let line = t.lines[1][0];
        match (random() * 3.0) as usize {
            0 if square && on != 1 => t.relate(Constraint::Vertical { line }),
            0 if square => t.relate(Constraint::Horizontal { line }),
            1 => t.relate(Constraint::Fix {
                point: t.points[1][1],
                at: second[1],
            }),
            _ => {}
        }
        let wall = usize::from(random() < 0.3);
        let pivot = v(9000.0 * random() - 4000.0, 9000.0 * random() - 4000.0).round();
        let degrees = if random() < 0.7 {
            [90.0, 180.0, 270.0][(random() * 3.0) as usize]
        } else {
            5.0 + (70.0 * random()).floor() * 5.0
        };
        let was = [run, second.to_vec()];
        let there = turned(&was[wall], pivot, degrees);
        if wall == 1 && joined_by_chance(&was[0], &there, false) {
            continue;
        }
        let told = format!("{case}: {was:?} wall {wall} about {pivot} by {degrees}");
        let went = t.turn(wall, pivot, degrees);
        // (Stretched, the second wall may pass by an end of the run.)
        let now = t.at(1);
        if wall == 0 && joined_by_chance(&there, &[now[0], now[now.len() - 1]], true) {
            continue;
        }
        assert!(went, "{told}: {:?}", t.ed.out.notice);
        assert!(
            apart(&t.at(wall), &there) < 1e-3,
            "{told}: {:?}",
            t.at(wall)
        );
        assert!(t.ed.analysis().conflicts.is_empty(), "{told}");
        assert!(t.moves_when_opened() < 1e-3, "{told}");
        if wall == 0 {
            assert!(t.meets(), "{told}: {:?}", t.at(1));
        } else {
            assert!(apart(&t.at(0), &was[0]) < 1e-3, "{told}: {:?}", t.at(0));
        }
        done[wall] += 1;
    }
    assert!(done[0] > 100 && done[1] > 40, "{done:?}");
}
