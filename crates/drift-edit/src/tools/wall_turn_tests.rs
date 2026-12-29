//! Turning one of two T-joined walls (#985): what is turned stays where the turn puts it, at its
//! lengths, whatever relations are on either.

use drift_core::{LayerId, LineKind, Part, Path, Wall, WallId};

use super::*;

const THICK: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A run of wall, and a second wall that starts on it: a T. (And any [more](Tee::and).)
struct Tee {
    ed: Editor,
    walls: Vec<WallId>,
    points: Vec<Vec<EntityId>>,
    lines: Vec<Vec<EntityId>>,
}

/// `run`, and a wall along `second` teed on the run's piece `on`.
fn tee(run: &[DVec2], on: u16, second: [DVec2; 2]) -> Tee {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    let t = Tee {
        ed,
        walls: Vec::new(),
        points: Vec::new(),
        lines: Vec::new(),
    };
    let t = t.wall(run, None).and(second, 0, on);
    assert!(t.teed());
    t
}

impl Tee {
    fn wall(mut self, at: &[DVec2], tee: Option<(WallId, u16)>) -> Self {
        let doc = &mut self.ed.doc;
        doc.begin();
        let points: Vec<EntityId> = at.iter().map(|at| doc.add_point(*at)).collect();
        let curves: Vec<EntityId> = points
            .windows(2)
            .map(|p| doc.add_line(p[0], p[1]).unwrap())
            .collect();
        for &line in &curves {
            doc.set_style(line, LineKind::Construction);
        }
        let path = Path {
            curves: curves.clone(),
            closed: false,
        };
        let mut wall = Wall::new(doc.add_path(path).unwrap(), THICK, LayerId::DEFAULT);
        wall.ends[0].tee = tee;
        self.walls.push(doc.add_wall(wall).unwrap());
        self.points.push(points);
        self.lines.push(curves);
        assert!(self.ed.commit("Wall"));
        self
    }

    /// With another wall along `at` too, teed on the piece `on` of wall `host`.
    fn and(self, at: [DVec2; 2], host: usize, on: u16) -> Self {
        let host = self.walls[host];
        self.wall(&at, Some((host, on)))
    }

    /// The left face of a wall's first piece.
    fn face(&self, wall: usize) -> EntityId {
        let made = &self.ed.doc.wall(self.walls[wall]).unwrap().made;
        let mut faces = made.curves.iter();
        let left = faces.find(|(k, _)| k.part == Part::Left && k.seg == 0);
        *left.unwrap().1
    }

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
        self.gap(1, 0) < 1e-6
    }

    /// How far a wall's joined end is from wall `host`. (None at all where the two are one point.)
    fn gap(&self, wall: usize, host: usize) -> f64 {
        let joined = self.ed.doc.point(self.points[wall][0]);
        joined.map_or(0.0, |at| off(&self.at(host), at))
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

/// A second wall kept square to its run takes the run with it when it turns: the join isn't let
/// go of on the way, to be made again, unmet, where the run ends up.
#[test]
fn a_wall_kept_square_to_the_run_it_ends_on_turns_the_run_and_stays_on_it() {
    let second = [v(1500.0, 0.0), v(1500.0, -2500.0)];
    let mut t = tee(&[v(0.0, 0.0), v(5000.0, 0.0)], 0, second);
    let square = Constraint::Perpendicular {
        a: t.lines[0][0],
        b: t.lines[1][0],
    };
    t.ed.add_constraints("Relate", &[square]).unwrap();
    let pivot = v(4624.0, -3080.0);
    assert!(t.turn(1, pivot, 1.0));
    assert!(apart(&t.at(1), &turned(&second, pivot, 1.0)) < 1e-6);
    assert!(t.ed.analysis().conflicts.is_empty());
    assert!(t.teed() && t.meets());
    assert!(t.moves_when_opened() < 1e-6);
}

/// Where a wall whose joined end is fixed holds the run back, the others on it still follow it.
#[test]
fn a_wall_whose_joined_end_is_fixed_takes_no_other_off_the_run() {
    for (pivot, degrees) in [(v(3990.0, 971.0), 6.0), (v(3622.0, 71.0), 90.0)] {
        let second = [v(1500.0, 0.0), v(1500.0, -2500.0)];
        let mut t = tee(&[v(0.0, 0.0), v(5000.0, 0.0)], 0, second).and(
            [v(3500.0, 0.0), v(3500.0, -2500.0)],
            0,
            0,
        );
        let fix = Constraint::Fix {
            point: t.points[1][0],
            at: second[0],
        };
        t.ed.add_constraints("Relate", &[fix]).unwrap();
        assert!(t.turn(0, pivot, degrees));
        assert!(t.gap(2, 0) < 1e-6, "{degrees}: {:?} {:?}", t.at(0), t.at(2));
        assert!(t.ed.analysis().conflicts.is_empty());
    }
}

/// A third wall, on the second and kept square to the run, can't turn with the run and stay on
/// the second: the turn is refused, as it was, not made with that wall flung off its join.
#[test]
fn a_turn_that_would_take_a_wall_off_its_join_is_refused() {
    let run = [v(0.0, 0.0), v(3300.0, 0.0), v(3300.0, -2650.0)];
    let mut t = tee(&run, 0, [v(1900.0, 0.0), v(1900.0, 3500.0)]).and(
        [v(1900.0, 1750.0), v(3700.0, 1750.0)],
        1,
        0,
    );
    let square = Constraint::Perpendicular {
        a: t.lines[0][1],
        b: t.lines[2][0],
    };
    t.ed.add_constraints("Relate", &[square]).unwrap();
    let was: Vec<_> = (0..3).map(|k| t.at(k)).collect();
    assert!(!t.turn(0, v(3778.0, -809.0), 90.0));
    assert_eq!(was, (0..3).map(|k| t.at(k)).collect::<Vec<_>>());
}

/// The second wall turned so little that it still reaches the run stays on it: its end goes onto
/// the run's line, as with no relations, and the run stays as it is.
#[test]
fn a_wall_turned_a_little_leaves_the_run_it_ends_on_alone() {
    let run = [v(0.0, 0.0), v(3700.0, 0.0), v(3700.0, 2450.0)];
    let second = [v(1500.0, 0.0), v(1500.0, -3250.0)];
    let mut t = tee(&run, 0, second);
    let fix = Constraint::Fix {
        point: t.points[1][1],
        at: second[1],
    };
    t.ed.add_constraints("Relate", &[fix]).unwrap();
    let pivot = v(-102.0, -7.0);
    assert!(t.turn(1, pivot, 1.5));
    assert!(apart(&t.at(0), &run) < 1e-6, "{:?}", t.at(0));
    assert!(t.teed() && t.meets());
    let there = turned(&second, pivot, 1.5);
    assert!(t.at(1)[1].distance(there[1]) < 1e-6);
    assert!(t.at(1)[0].distance(there[0]) < THICK / 2.0);
    assert!(t.moves_when_opened() < 1e-6);
}

/// A wall that ends on a curved run comes to it where it is turned.
#[test]
fn a_wall_that_ends_on_a_curved_run_follows_it() {
    let mid = v(1.0, 1.0).normalize();
    let mut t = tee(
        &[v(9000.0, 0.0), v(9000.0, 3000.0)],
        0,
        [v(9000.0, 1500.0), v(7000.0, 1500.0)],
    );
    let doc = &mut t.ed.doc;
    doc.begin();
    let at = [v(0.0, 0.0), v(3000.0, 0.0), v(0.0, 3000.0)];
    let p = at.map(|at| doc.add_point(at));
    let arc = doc.add_arc(p[0], p[1], p[2]).unwrap();
    let path = Path {
        curves: vec![arc],
        closed: false,
    };
    let wall = Wall::new(doc.add_path(path).unwrap(), THICK, LayerId::DEFAULT);
    let host = doc.add_wall(wall).unwrap();
    t.walls.push(host);
    t.points.push(p.to_vec());
    t.lines.push(vec![arc]);
    assert!(t.ed.commit("Curved"));
    let mut t = t.and([mid * 3000.0, mid * 5000.0], 2, 0);
    let fix = Constraint::Fix {
        point: t.points[3][1],
        at: mid * 5000.0,
    };
    t.ed.add_constraints("Relate", &[fix]).unwrap();
    let pivot = v(0.0, -2000.0);
    assert!(t.turn(2, pivot, 20.0));
    let there = turned(&at, pivot, 20.0);
    assert!(apart(&t.at(2), &there) < 1e-6, "{:?}", t.at(2));
    let end = t.at(3)[0];
    assert!((end.distance(there[0]) - 3000.0).abs() < 1e-6, "{end}");
    assert!(t.at(3)[1].distance(mid * 5000.0) < 1e-6);
    assert!(t.ed.analysis().conflicts.is_empty());
    assert!(t.moves_when_opened() < 1e-6);
}

/// Small turns at random of a run or of one of two walls on it, the walls related to one another:
/// all stay joined, with no conflict.
#[test]
fn random_small_turns_of_related_t_joined_walls_leave_them_joined() {
    let mut random = randoms(986);
    for case in 0..120 {
        let run = [v(0.0, 0.0), v(5000.0, 0.0)];
        let x = 1000.0 + (20.0 * random()).round() * 50.0;
        let second = [v(x, 0.0), v(x, -2500.0)];
        let third = [v(x + 2000.0, 0.0), v(x + 2000.0, -2500.0)];
        let mut t = tee(&run, 0, second).and(third, 0, 0);
        let square = Constraint::Perpendicular {
            a: t.lines[0][0],
            b: t.lines[1][0],
        };
        let between = Constraint::PointLineDistance {
            point: t.face(1),
            line: t.face(2),
            value: 2000.0,
        };
        let along = Constraint::HorizontalDistance {
            a: t.points[0][0],
            b: t.points[1][0],
            value: x,
        };
        let fix = Constraint::Fix {
            point: t.points[1][0],
            at: second[0],
        };
        let relations: &[Constraint] = match case % 6 {
            0 => &[square],
            1 => &[square, between],
            2 => &[square, along],
            3 => &[between],
            4 => &[fix],
            _ => &[square, fix],
        };
        t.ed.add_constraints("Relate", relations).unwrap();
        let wall = (3.0 * random()) as usize;
        let pivot = v(9000.0 * random() - 3000.0, 9000.0 * random() - 4500.0).round();
        let degrees = 0.5 + (12.0 * random()).floor() * 0.5;
        let told = format!("{case}: {x} wall {wall} about {pivot} by {degrees}");
        assert!(t.turn(wall, pivot, degrees), "{told}");
        assert!(t.ed.analysis().conflicts.is_empty(), "{told}");
        for k in [1, 2] {
            assert!(k == wall || t.gap(k, 0) < 1e-3, "{told}: {:?}", t.at(k));
        }
        assert!(t.moves_when_opened() < 1e-3, "{told}");
    }
}

/// Numbers at random from 0 to 1.
fn randoms(mut seed: u64) -> impl FnMut() -> f64 {
    move || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    }
}

/// Runs at random with relations at random, and a second wall that nothing holds, that is held
/// level or plumb, or whose far end is fixed: either wall turned alone stays where the turn puts
/// it, with no conflict, and a second wall that stays meets the run it ends on.
#[test]
fn random_turns_of_one_of_two_t_joined_walls_leave_it_where_it_was_turned() {
    let mut random = randoms(985);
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
