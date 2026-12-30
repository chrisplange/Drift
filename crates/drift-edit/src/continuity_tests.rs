use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Numbers from 0 to 1, the same every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// A curve to draw, by its points.
#[derive(Clone, Copy, Debug)]
enum Draw {
    Pen([DVec2; 4]),
    Line(DVec2, DVec2),
    /// Counterclockwise about the first.
    Arc(DVec2, DVec2, DVec2),
}

impl Draw {
    /// The same curve run the other way (an arc only runs one way).
    fn reversed(self) -> Self {
        match self {
            Draw::Pen([a, b, c, d]) => Draw::Pen([d, c, b, a]),
            Draw::Line(a, b) => Draw::Line(b, a),
            arc => arc,
        }
    }

    fn map(self, f: impl Fn(DVec2) -> DVec2, flips: bool) -> Self {
        match self {
            Draw::Pen(p) => Draw::Pen(p.map(f)),
            Draw::Line(a, b) => Draw::Line(f(a), f(b)),
            Draw::Arc(c, a, b) if flips => Draw::Arc(f(c), f(b), f(a)),
            Draw::Arc(c, a, b) => Draw::Arc(f(c), f(a), f(b)),
        }
    }
}

/// Draw curves in one step, points at one place shared.
fn draw(ed: &mut Editor, curves: &[Draw]) -> Vec<EntityId> {
    let mut points: Vec<(DVec2, EntityId)> = Vec::new();
    ed.doc.begin();
    let mut out = Vec::new();
    for c in curves {
        let mut end = |ed: &mut Editor, at: DVec2| {
            if let Some((_, id)) = points.iter().find(|(p, _)| p.distance(at) < 1e-9) {
                return *id;
            }
            let id = ed.doc.add_point(at);
            points.push((at, id));
            id
        };
        out.push(match *c {
            Draw::Pen([a, b, c, d]) => {
                let (a, d) = (end(ed, a), end(ed, d));
                let (b, c) = (ed.doc.add_point(b), ed.doc.add_point(c));
                ed.doc.add_bezier(a, b, c, d).unwrap()
            }
            Draw::Line(a, b) => {
                let (a, b) = (end(ed, a), end(ed, b));
                ed.doc.add_line(a, b).unwrap()
            }
            Draw::Arc(c, a, b) => {
                let (a, b) = (end(ed, a), end(ed, b));
                let c = ed.doc.add_point(c);
                ed.doc.add_arc(c, a, b).unwrap()
            }
        });
    }
    ed.commit("Curves");
    out
}

/// The point two curves share.
fn shared(ed: &Editor, a: EntityId, b: EntityId) -> EntityId {
    let kind = |id| ed.doc.get(id).unwrap().kind;
    kind(a).shared_end(&kind(b)).unwrap()
}

/// The points of a pen curve.
fn points(ed: &Editor, id: EntityId) -> [DVec2; 4] {
    let Some(Shape::Bezier { p }) = ed.doc.shape(id) else {
        panic!("a pen curve")
    };
    p
}

fn everything(ed: &Editor) -> Vec<EntityKind> {
    ed.doc.iter().map(|(_, e)| e.kind).collect()
}

/// A cubic cut at `t`.
fn cut(p: [DVec2; 4], t: f64) -> [[DVec2; 4]; 2] {
    let [ab, bc, cd] = [0, 1, 2].map(|i| p[i].lerp(p[i + 1], t));
    let (abc, bcd) = (ab.lerp(bc, t), bc.lerp(cd, t));
    let mid = abc.lerp(bcd, t);
    [[p[0], ab, abc, mid], [mid, bcd, cd, p[3]]]
}

/// The curvature of `p` at an end, worked out from points on the curve near it (the circle
/// through three, extrapolated), by nothing the code under test uses.
fn measured_bend(p: [DVec2; 4], last: bool) -> f64 {
    let circle = |h: f64| {
        let q = [0.0, h, 2.0 * h]
            .map(|t| drift_core::shape::bezier_point(&p, if last { 1.0 - t } else { t }));
        let (a, b, c) = (q[1] - q[0], q[2] - q[1], q[2] - q[0]);
        2.0 * a.perp_dot(b) / (a.length() * b.length() * c.length())
    };
    // (First order in h: two of them cancel it.)
    let k = 2.0 * circle(1e-4) - circle(2e-4);
    if last { -k } else { k }
}

const GRADES: [Continuity; 4] = [
    Continuity::G0,
    Continuity::G1,
    Continuity::G2,
    Continuity::G3,
];

/// Joints with their grades.
fn graded() -> Vec<(&'static str, [Draw; 2], Continuity)> {
    let [g0, g1, g2, g3] = GRADES;
    let wave = [v(0.0, 0.0), v(10.0, 60.0), v(70.0, -50.0), v(100.0, 10.0)];
    let split = |t| cut(wave, t).map(Draw::Pen);
    // Where the wave has no curvature, on its way from one hand to the other.
    let flex = {
        let k = |t: f64| drift_core::shape::bezier_curvature(&wave, t);
        let (mut lo, mut hi) = (0.2, 0.8);
        for _ in 0..80 {
            let mid = (lo + hi) / 2.0;
            if k(mid) * k(lo) > 0.0 {
                lo = mid
            } else {
                hi = mid
            }
        }
        lo
    };
    let into = [v(-60.0, 20.0), v(-40.0, 0.0), v(-10.0, 0.0), v(0.0, 0.0)];
    let on = |b: f64, d: f64| Draw::Pen([v(0.0, 0.0), v(b, 0.0), v(30.0, d), v(60.0, 40.0)]);
    let arc = Draw::Arc(v(0.0, 50.0), v(0.0, 0.0), v(50.0, 50.0));
    vec![
        ("one curve cut in two", split(0.3), g3),
        ("cut at its inflection", split(flex), g3),
        (
            "a line into its arc",
            [Draw::Line(v(-40.0, 0.0), v(0.0, 0.0)), arc],
            g1,
        ),
        (
            "a line and a line on from it",
            [
                Draw::Line(v(-40.0, 0.0), v(0.0, 0.0)),
                Draw::Line(v(0.0, 0.0), v(9.0, 0.0)),
            ],
            g3,
        ),
        (
            "two arcs of one circle",
            [arc, Draw::Arc(v(0.0, 50.0), v(50.0, 50.0), v(0.0, 100.0))],
            g3,
        ),
        // (The near handle ends 10 back and its next stands -40 along on the line: straight.)
        (
            "handles in line, no more",
            [Draw::Pen(into), on(20.0, 25.0)],
            g1,
        ),
        (
            "handles that match",
            // 5 / 10² against 20 / 20².
            [
                Draw::Pen([v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)]),
                on(20.0, 20.0),
            ],
            g2,
        ),
        (
            "bent the opposite ways as much",
            [
                Draw::Pen([v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)]),
                on(20.0, -20.0),
            ],
            g1,
        ),
        (
            "a corner",
            [Draw::Pen(into), Draw::Line(v(0.0, 0.0), v(30.0, 30.0))],
            g0,
        ),
        (
            "a cusp",
            [Draw::Pen(into), Draw::Line(v(0.0, 0.0), v(-30.0, 0.0))],
            g0,
        ),
        (
            "a handle on its anchor",
            [
                Draw::Pen([v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)]),
                Draw::Pen([v(0.0, 0.0), v(0.0, 0.0), v(30.0, 0.0), v(60.0, 40.0)]),
            ],
            g1,
        ),
    ]
}

#[test]
fn joints_are_graded_whichever_way_the_curves_run_and_at_any_size() {
    let turn = DVec2::from_angle(0.7);
    for (what, curves, grade) in graded() {
        for size in [0.001, 1.0, 1000.0] {
            for flip in [false, true] {
                for (ra, rb) in [(false, false), (true, false), (false, true), (true, true)] {
                    let place = |q: DVec2| {
                        let q = if flip { v(-q.x, q.y) } else { q };
                        turn.rotate(q) * size
                    };
                    let [mut a, mut b] = curves.map(|c| c.map(place, flip));
                    if ra {
                        a = a.reversed();
                    }
                    if rb {
                        b = b.reversed();
                    }
                    let mut ed = Editor::default();
                    // (Arcs drawn at a thousandth are still far over the 1e-9 for one point.)
                    let ids = draw(&mut ed, &[a, b]);
                    let found = ed.meetings(&ids[..1]);
                    assert_eq!(found.len(), 1, "{what}: {found:?}");
                    let j = ed.joint(&found[0]).unwrap();
                    let case = format!("{what}, x{size}, flip {flip}, {ra} {rb}");
                    assert_eq!(j.grade, grade, "{case}: {j:?}");
                    let p = shared(&ed, ids[0], ids[1]);
                    assert!(
                        j.at.distance(ed.doc.point(p).unwrap()) < 1e-12 * size.max(1.0) * 100.0
                    );
                    assert!((j.inside.length() - 1.0).abs() < 1e-9);
                }
            }
        }
    }
}

#[test]
fn a_joints_curvatures_are_those_of_the_curves_as_drawn() {
    let mut rng = Rng(7);
    for _ in 0..300 {
        let mut q = || v(rng.within(-50.0, 50.0), rng.within(-50.0, 50.0));
        let (a, b) = ([q(), q(), q(), q()], [q(), q(), q()]);
        let b = [a[3], b[0], b[1], b[2]];
        // (Handles long enough to measure close to.)
        if a[2].distance(a[3]) < 10.0 || b[1].distance(b[0]) < 10.0 {
            continue;
        }
        for (ra, rb) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut ed = Editor::default();
            let one = |c: [DVec2; 4], r: bool| {
                let c = Draw::Pen(c);
                if r { c.reversed() } else { c }
            };
            let ids = draw(&mut ed, &[one(a, ra), one(b, rb)]);
            let j = ed.joint(&ed.meetings(&ids)[0]).unwrap();
            let want = [measured_bend(a, true), measured_bend(b, false)];
            for (k, want) in j.bends.iter().zip(want) {
                assert!(
                    (k - want).abs() < 1e-4 * want.abs().max(0.01),
                    "{k}, {want}"
                );
            }
        }
    }
}

#[test]
fn only_two_curves_ends_make_a_joint_and_coincident_points_are_one() {
    let into = Draw::Pen([v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)]);
    let (up, down) = (
        Draw::Line(v(0.0, 0.0), v(30.0, 30.0)),
        Draw::Line(v(0.0, 0.0), v(30.0, -30.0)),
    );
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[into, up, down]);
    assert!(ed.meetings(&ids).is_empty(), "three meet");
    // A construction line there is no curve of the outline.
    ed.selection = [ids[2]].into();
    ed.toggle_construction();
    assert_eq!(ed.meetings(&ids[..1]).len(), 1);
    let p = shared(&ed, ids[0], ids[1]);
    assert!(ed.joint_at(p).is_some());
    // Two points at one place, joined.
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[into, Draw::Line(v(1.0, 0.0), v(30.0, 0.0))]);
    assert!(ed.meetings(&ids).is_empty(), "apart");
    let ends = ids.iter().map(|id| ed.doc.get(*id).unwrap().kind.ends());
    let ends: Vec<_> = ends.map(Option::unwrap).collect();
    let (a, b) = (ends[0][1], ends[1][0]);
    ed.add_constraints("Coincident", &[Constraint::Coincident { a, b }])
        .unwrap();
    assert_eq!(ed.meetings(&ids).len(), 1);
    assert_eq!(ed.joint_at(a), ed.joint_at(b));
    // Two lines' corner is no joint to read.
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[up, down]);
    assert!(ed.joint_at(shared(&ed, ids[0], ids[1])).is_none());
}

/// The joint at the point two curves share is picked and evened.
fn even(ed: &mut Editor, a: EntityId, b: EntityId) -> Result<Aligned, String> {
    let p = shared(ed, a, b);
    ed.selection = [p].into();
    ed.set_active(None);
    ed.even_curvature()
}

/// How far apart the curvatures of pen curves `a` and `b` are at the origin, as a share.
fn apart(ed: &Editor, a: EntityId, b: EntityId) -> f64 {
    let m = ed.meetings(&[a, b])[0];
    let [x, y] = m.ends.map(|end| ed.leaving(end).unwrap());
    unevenness(&x, &y)
}

#[test]
fn evening_moves_the_two_handles_alone_and_the_curvature_is_one() {
    let mut rng = Rng(11);
    let (mut evened, mut both_ways) = (0, 0);
    for n in 0..400 {
        // Curves on either side of the origin, near enough in line there.
        let t = DVec2::from_angle(rng.within(-3.0, 3.0));
        let mut to =
            |lo: f64, hi: f64, off: f64| t * rng.within(lo, hi) + t.perp() * rng.within(-off, off);
        let a = [
            to(-90.0, -70.0, 60.0),
            to(-60.0, -30.0, 40.0),
            to(-25.0, -8.0, 6.0),
            v(0.0, 0.0),
        ];
        let b = [
            v(0.0, 0.0),
            to(8.0, 25.0, 6.0),
            to(30.0, 60.0, 40.0),
            to(70.0, 90.0, 60.0),
        ];
        let mut ed = Editor::default();
        let (mut da, mut db) = (Draw::Pen(a), Draw::Pen(b));
        if n % 2 == 1 {
            da = da.reversed();
        }
        if n % 3 == 1 {
            db = db.reversed();
        }
        let ids = draw(&mut ed, &[da, db]);
        let before = everything(&ed);
        let relations = ed.doc.constraints().count();
        let opposite = a[1].perp_dot(t) * b[2].perp_dot(t) < 0.0;
        match even(&mut ed, ids[0], ids[1]) {
            Ok(done) => {
                assert_eq!(done, Aligned::Moved);
                evened += 1;
                both_ways += usize::from(opposite);
                assert!(
                    apart(&ed, ids[0], ids[1]) < 1e-9,
                    "{n}: {}",
                    apart(&ed, ids[0], ids[1])
                );
                // The curves as drawn, not the formula: the same circle on both sides.
                let turned =
                    |p: [DVec2; 4], back: bool| if back { [p[3], p[2], p[1], p[0]] } else { p };
                let a1 = turned(points(&ed, ids[0]), n % 2 == 1);
                let b1 = turned(points(&ed, ids[1]), n % 3 == 1);
                let (ka, kb) = (measured_bend(a1, true), measured_bend(b1, false));
                assert!(
                    (ka - kb).abs() < 1e-3 * ka.abs().max(1e-3),
                    "{n}: {ka} {kb}"
                );
                // Nothing but the two handles moved, neither past three times its length.
                assert_eq!([a1[0], a1[1], a1[3]], [a[0], a[1], a[3]]);
                assert_eq!([b1[0], b1[2], b1[3]], [b[0], b[2], b[3]]);
                for (now, was) in [(a1[2], a[2]), (b1[1], b[1])] {
                    let s = now.length() / was.length();
                    assert!((0.33..3.01).contains(&s), "{n}: {s}");
                    assert!(now.dot(was) > 0.0, "{n}: never to the other side");
                }
                // One step, nothing stored, and undo puts it back to the bit.
                assert_eq!(ed.doc.constraints().count(), relations);
                assert_eq!(ed.even_curvature(), Ok(Aligned::Already), "{n}");
                assert!(ed.undo());
            }
            Err(why) => assert_eq!(why, OPPOSITE, "{n}"),
        }
        assert_eq!(everything(&ed), before, "{n}");
    }
    assert!(evened > 330, "{evened} evened");
    assert!(both_ways > 100, "{both_ways} of them S-curves");
}

#[test]
fn handles_already_in_line_only_change_length() {
    // 5 / 10² against 60 / 20²: both give a little.
    let mut ed = Editor::default();
    let a = [v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)];
    let b = [v(0.0, 0.0), v(20.0, 0.0), v(30.0, 60.0), v(60.0, 90.0)];
    let ids = draw(&mut ed, &[Draw::Pen(a), Draw::Pen(b)]);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    let (ha, hb) = (points(&ed, ids[0])[2], points(&ed, ids[1])[1]);
    assert!(ha.y.abs() < 1e-12 && hb.y.abs() < 1e-12, "{ha} {hb}");
    // One is scaled up as much as the other is down.
    assert!((ha.x.abs() / 10.0 * (hb.x / 20.0) - 1.0).abs() < 1e-9);
    assert!((5.0 / (ha.x * ha.x) - 60.0 / (hb.x * hb.x)).abs() < 1e-12);
}

#[test]
fn an_s_curve_is_straight_where_it_changes_hands() {
    // The same on both sides, turned half round: only no curvature at all is the same.
    let mut ed = Editor::default();
    let a = [v(-60.0, 0.0), v(-40.0, 30.0), v(-10.0, 0.0), v(0.0, 0.0)];
    let b = a.map(|q| -q);
    let ids = draw(
        &mut ed,
        &[Draw::Pen(a), Draw::Pen([b[3], b[2], b[1], b[0]])],
    );
    assert_eq!(
        ed.joint(&ed.meetings(&ids)[0]).unwrap().grade,
        Continuity::G1
    );
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    let j = ed.joint(&ed.meetings(&ids)[0]).unwrap();
    assert!(j.bends.iter().all(|k| k.abs() < 1e-9), "{j:?}");
    // In line with the control points on either side.
    assert!(points(&ed, ids[1])[1].perp_dot(v(40.0, -30.0)).abs() < 1e-9);
}

#[test]
fn a_pen_curve_takes_an_arcs_curvature_and_the_arc_stays() {
    // Mirrored and run both ways; the arc's end or its start at the joint.
    for flip in [false, true] {
        for back in [false, true] {
            let at = |q: DVec2| if flip { v(q.x, -q.y) } else { q };
            let arc = Draw::Arc(v(0.0, 50.0), v(-50.0, 50.0), v(0.0, 0.0)).map(at, flip);
            let b = [v(0.0, 0.0), v(12.0, 3.0), v(40.0, 20.0), v(60.0, 60.0)].map(at);
            let pen = if back {
                Draw::Pen(b).reversed()
            } else {
                Draw::Pen(b)
            };
            let mut ed = Editor::default();
            let ids = draw(&mut ed, &[arc, pen]);
            let was = ed.doc.shape(ids[0]);
            assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
            assert_eq!(ed.doc.shape(ids[0]), was, "the arc stays");
            let mut now = points(&ed, ids[1]);
            if back {
                now.reverse();
            }
            let k = measured_bend(now, false);
            assert!((k.abs() - 1.0 / 50.0).abs() < 1e-7, "{k}");
            assert_eq!(k > 0.0, !flip, "towards the arc's center");
            assert_eq!([now[0], now[2], now[3]], [b[0], b[2], b[3]]);
            // √(2·20·50/3).
            assert!((now[1].length() - (2000.0f64 / 3.0).sqrt()).abs() < 1e-9);
            // Bending away from it, it is refused.
            let away = b.map(|q| v(q.x, -q.y));
            let mut ed = Editor::default();
            let ids = draw(&mut ed, &[arc, Draw::Pen(away)]);
            let before = everything(&ed);
            assert_eq!(even(&mut ed, ids[0], ids[1]), Err(OPPOSITE.into()));
            assert_eq!(everything(&ed), before);
        }
    }
}

#[test]
fn a_pen_curve_leaves_a_line_straight() {
    let line = Draw::Line(v(-50.0, 0.0), v(0.0, 0.0));
    let pen = [v(0.0, 0.0), v(15.0, 4.0), v(40.0, 12.0), v(60.0, 60.0)];
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[line, Draw::Pen(pen)]);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    let now = points(&ed, ids[1]);
    assert!(now[1].y.abs() < 1e-12 && now[2].y.abs() < 1e-12, "{now:?}");
    assert!((now[2].x - 40.0).abs() < 1e-12, "straight down onto it");
    assert!(ed.joint(&ed.meetings(&ids)[0]).unwrap().bends[1].abs() < 1e-12);
    // Where the curve runs on smoothly at its other end, its handle there isn't moved.
    let on = [
        pen[3],
        pen[3] * 2.0 - pen[2],
        v(100.0, 150.0),
        v(150.0, 150.0),
    ];
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[line, Draw::Pen(pen), Draw::Pen(on)]);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Err(LINE_FAR.into()));
}

#[test]
fn arcs_and_lines_alone_are_refused_and_held_handles_stay() {
    let arc = Draw::Arc(v(0.0, 50.0), v(-50.0, 50.0), v(0.0, 0.0));
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[arc, Draw::Line(v(0.0, 0.0), v(30.0, 0.0))]);
    assert!(even(&mut ed, ids[0], ids[1]).is_err());
    // A fixed handle: the other does it all.
    let a = [v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)];
    let b = [v(0.0, 0.0), v(20.0, 4.0), v(30.0, 60.0), v(60.0, 90.0)];
    let fresh = || {
        let mut ed = Editor::default();
        let ids = draw(&mut ed, &[Draw::Pen(a), Draw::Pen(b)]);
        (ed, ids)
    };
    let handle = |ed: &Editor, id| match ed.doc.get(id).unwrap().kind {
        EntityKind::Bezier { c1, c2, .. } => [c1, c2],
        _ => panic!("a pen curve"),
    };
    let (mut ed, ids) = fresh();
    let h = handle(&ed, ids[0])[1];
    ed.add_constraints("Fix", &[Constraint::Fix { point: h, at: a[2] }])
        .unwrap();
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    assert_eq!(ed.doc.point(h).unwrap(), a[2]);
    assert!(apart(&ed, ids[0], ids[1]) < 1e-9);
    // Both fixed: refused, all as it was.
    let h = handle(&ed, ids[1])[0];
    ed.undo();
    ed.add_constraints("Fix", &[Constraint::Fix { point: h, at: b[1] }])
        .unwrap();
    let before = everything(&ed);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Err(HELD.into()));
    assert_eq!(everything(&ed), before);
    // Two curves picked, one last: that one stays as it is.
    let (mut ed, ids) = fresh();
    ed.selection = [ids[0], ids[1]].into();
    ed.set_active(Some(ids[1]));
    assert_eq!(ed.even_curvature(), Ok(Aligned::Moved));
    assert_eq!(points(&ed, ids[1]), b);
    assert!(apart(&ed, ids[0], ids[1]) < 1e-9);
    // With a relation that keeps the handles in line, and one that keeps one level.
    let (mut ed, ids) = fresh();
    let p = shared(&ed, ids[0], ids[1]);
    assert_eq!(ed.toggle_smooth(p), Ok(true));
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    assert!(apart(&ed, ids[0], ids[1]) < 1e-9);
    assert!(ed.smooth_at(p).is_some());
}

#[test]
fn a_run_of_joints_is_evened_together_and_one_alone_says_what_it_put_off() {
    // Four arches in a row, all bending one way, picked.
    let q = [
        v(0.0, 0.0),
        v(4.0, 20.0),
        v(14.0, 38.0),
        v(30.0, 50.0),
        v(48.0, 63.0),
        v(70.0, 68.0),
        v(90.0, 64.0),
        v(118.0, 58.0),
        v(140.0, 45.0),
        v(150.0, 24.0),
        v(156.0, 10.0),
        v(158.0, -10.0),
        v(150.0, -30.0),
    ];
    let run: Vec<Draw> = [0, 3, 6, 9]
        .map(|i| Draw::Pen([q[i], q[i + 1], q[i + 2], q[i + 3]]))
        .into();
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &run);
    ed.selection = ids.iter().copied().collect();
    assert_eq!(ed.joints_picked().len(), 3);
    assert_eq!(ed.even_curvature(), Ok(Aligned::Moved));
    for pair in ids.windows(2) {
        let off = apart(&ed, pair[0], pair[1]);
        assert!(off < 1e-6, "{off}");
    }
    // The middle one of them bent out of shape and evened alone: its neighbours are off.
    let EntityKind::Bezier { c1, .. } = ed.doc.get(ids[2]).unwrap().kind else {
        panic!("a pen curve")
    };
    let at = ed.doc.point(c1).unwrap();
    ed.doc.begin();
    let _ = ed.doc.set_point(c1, at + v(3.0, 9.0));
    ed.commit("Move");
    ed.out = Default::default();
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Already));
    assert_eq!(even(&mut ed, ids[1], ids[2]), Ok(Aligned::Moved));
    assert!(ed.out.info.is_some(), "the joint before is no longer even");
}

#[test]
fn smooth_is_offered_where_curves_meet_and_never_makes_a_cusp() {
    let labels = |ed: &Editor| -> Vec<&str> {
        let options = ed.relation_options();
        options
            .iter()
            .map(|o| o.label)
            .filter(|l| *l != "Fix")
            .collect()
    };
    // A corner so sharp that the nearest way into line is both handles on one side.
    let a = [v(-60.0, 20.0), v(-40.0, 5.0), v(-10.0, 0.0), v(0.0, 0.0)];
    let b = [v(0.0, 0.0), v(-12.0, 9.0), v(-20.0, 40.0), v(10.0, 80.0)];
    for by_curves in [false, true] {
        let mut ed = Editor::default();
        let ids = draw(&mut ed, &[Draw::Pen(a), Draw::Pen(b)]);
        let p = shared(&ed, ids[0], ids[1]);
        ed.selection = if by_curves {
            [ids[0], ids[1]].into()
        } else {
            [p].into()
        };
        assert_eq!(labels(&ed), ["Smooth"]);
        let option = ed.relation_options().remove(0);
        assert!(!ed.has_relations(&option));
        ed.add_picked_constraints("Smooth", &option.constraints)
            .unwrap();
        let (ha, hb) = (points(&ed, ids[0])[2], points(&ed, ids[1])[1]);
        assert!(
            ha.perp_dot(hb).abs() < 1e-6 && ha.dot(hb) < 0.0,
            "{ha} {hb}"
        );
        assert!((ha.length() - 10.0).abs() < 1e-6 && (hb.length() - 15.0).abs() < 1e-6);
        assert!(
            ed.has_relations(&ed.relation_options()[0]),
            "it shows as on"
        );
    }
    // Into a line: the tangency that does the same, from the Pen too.
    for sharp in [v(-12.0, 9.0), v(12.0, 9.0)] {
        let mut ed = Editor::default();
        let ids = draw(
            &mut ed,
            &[
                Draw::Line(v(-50.0, 0.0), v(0.0, 0.0)),
                Draw::Pen([b[0], sharp, b[2], b[3]]),
            ],
        );
        let p = shared(&ed, ids[0], ids[1]);
        ed.selection = [p].into();
        assert_eq!(labels(&ed), ["Tangent"]);
        assert_eq!(ed.toggle_smooth(p), Ok(true));
        assert!(ed.joint_at(p).unwrap().grade >= Continuity::G1);
        assert_eq!(ed.toggle_smooth(p), Ok(false));
        assert_eq!(ed.doc.constraints().count(), 0);
        // An end alone, and a corner of lines, have none.
        let end = ed.doc.get(ids[0]).unwrap().kind.ends().unwrap()[0];
        ed.selection = [end].into();
        assert!(labels(&ed).is_empty());
    }
}

/// The four points of a pen curve.
fn point_ids(ed: &Editor, id: EntityId) -> [EntityId; 4] {
    match ed.doc.get(id).unwrap().kind {
        EntityKind::Bezier { a, c1, c2, b } => [a, c1, c2, b],
        kind => panic!("a pen curve, not {kind:?}"),
    }
}

/// Two pen curves in line at the origin, one a good deal tighter there.
const UNEVEN: [[DVec2; 4]; 2] = [
    [
        DVec2::new(-60.0, 20.0),
        DVec2::new(-40.0, 5.0),
        DVec2::new(-10.0, 0.0),
        DVec2::ZERO,
    ],
    [
        DVec2::ZERO,
        DVec2::new(20.0, 0.0),
        DVec2::new(30.0, 60.0),
        DVec2::new(60.0, 90.0),
    ],
];

#[test]
fn a_dimensioned_handle_keeps_its_length_and_the_other_evens() {
    let [a, b] = UNEVEN;
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[Draw::Pen(a), Draw::Pen(b)]);
    let sized = |ed: &mut Editor, curve: EntityId, [h, p]: [usize; 2], value| {
        let at = point_ids(ed, curve);
        let (a, b) = (at[h], at[p]);
        ed.add_constraints("Distance", &[Constraint::Distance { a, b, value }])
            .unwrap();
    };
    sized(&mut ed, ids[0], [2, 3], 10.0);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    assert!(apart(&ed, ids[0], ids[1]) < 1e-9);
    for (now, was) in points(&ed, ids[0]).iter().zip(a) {
        assert!(now.distance(was) < 1e-9, "{now} {was}");
    }
    // Both set: nothing left to give.
    ed.undo();
    sized(&mut ed, ids[1], [1, 0], 20.0);
    let before = everything(&ed);
    assert_eq!(even(&mut ed, ids[0], ids[1]), Err(HELD.into()));
    assert_eq!(everything(&ed), before);
}

#[test]
fn a_mirrored_outline_is_evened_on_both_sides() {
    // The solve shares a move between a handle and its mirror image, so once isn't enough.
    let m = |q: DVec2| v(q.x, -40.0 - q.y);
    let [a, b] = UNEVEN;
    let mut ed = Editor::default();
    let ids = draw(
        &mut ed,
        &[
            Draw::Pen(a),
            Draw::Pen(b),
            Draw::Pen(a.map(m)),
            Draw::Pen(b.map(m)),
            Draw::Line(v(-80.0, -20.0), v(80.0, -20.0)),
        ],
    );
    let mut mirrored = Vec::new();
    for (x, y, from) in [(0, 2, 0), (1, 3, 1)] {
        let (p, q) = (point_ids(&ed, ids[x]), point_ids(&ed, ids[y]));
        mirrored.extend((from..4).map(|k| Constraint::Symmetric {
            a: p[k],
            b: q[k],
            axis: ids[4],
        }));
    }
    ed.add_constraints("Symmetric", &mirrored).unwrap();
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    for (x, y) in [(0, 1), (2, 3)] {
        assert!(apart(&ed, ids[x], ids[y]) < 1e-5);
    }
    for (id, was) in ids[..4].iter().zip([a, b, a.map(m), b.map(m)]) {
        let now = points(&ed, *id);
        assert!(now[0].distance(was[0]) < 1e-7 && now[3].distance(was[3]) < 1e-7);
    }
}

#[test]
fn an_arrays_copy_is_evened_at_its_source() {
    let [a, b] = UNEVEN;
    let mut ed = Editor::default();
    let ids = draw(&mut ed, &[Draw::Pen(a), Draw::Pen(b)]);
    let row = crate::arrays_tests::row(2.0, 200.0);
    let array = crate::arrays_tests::array(&mut ed, &ids, row);
    let copies: Vec<EntityId> = ed
        .doc
        .array(array)
        .unwrap()
        .made
        .curves
        .values()
        .copied()
        .collect();
    let steps = ed.history.undo_depth();
    assert_eq!(even(&mut ed, copies[0], copies[1]), Err(FOLLOWS.into()));
    assert_eq!(ed.history.undo_depth(), steps, "no step that does nothing");
    assert_eq!(even(&mut ed, ids[0], ids[1]), Ok(Aligned::Moved));
    assert!(apart(&ed, copies[0], copies[1]) < 1e-9, "it follows");
}

#[test]
fn smoothing_a_point_leaves_it_and_the_line_where_they_are() {
    let line = [v(-50.0, 0.0), v(0.0, 0.0)];
    // From a little off in line to doubling back, either side.
    for step in -17..=17 {
        let way = DVec2::from_angle(f64::from(step) * 0.18);
        let pen = [v(0.0, 0.0), way * 20.0, v(40.0, 30.0), v(60.0, 60.0)];
        for by_pen in [false, true] {
            let mut ed = Editor::default();
            let ids = draw(&mut ed, &[Draw::Line(line[0], line[1]), Draw::Pen(pen)]);
            let p = shared(&ed, ids[0], ids[1]);
            ed.selection = [p].into();
            if by_pen {
                assert_eq!(ed.toggle_smooth(p), Ok(true));
            } else {
                let option = ed.relation_options().remove(0);
                assert_eq!(option.label, "Tangent");
                ed.add_picked_constraints("Tangent", &option.constraints)
                    .unwrap();
            }
            let Some(Shape::Line { a, b }) = ed.doc.shape(ids[0]) else {
                panic!("a line")
            };
            assert!(
                a.distance(line[0]) < 1e-9 && b.distance(line[1]) < 1e-9,
                "{step}: {a} {b}"
            );
            let now = points(&ed, ids[1]);
            assert!(now[1].distance(v(20.0, 0.0)) < 1e-6, "{step}: {}", now[1]);
            assert_eq!(now[2..], pen[2..]);
        }
    }
}
