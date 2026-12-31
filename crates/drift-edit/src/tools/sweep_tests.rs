//! The Sweep tool: trim drawn where there is nothing else (a baseboard, a rail, a crown), round
//! an opening, along a path that is there; its keys, its bar and undo per segment (#1013).

use drift_core::{EntityKind, LineKind, Side, SweepId, SweepPart};
use drift_geom::SnapOptions;

use super::*;
use crate::trim_profiles::{Starter, TrimProfile};

const TOL: f64 = 5.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn ptr(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.snap = ed.index.snap(
        at,
        SnapOptions {
            tolerance: TOL,
            grid: None,
            from: None,
        },
        |_| false,
    );
    p
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, at);
    tool.handle(Input::Hover(p), ed);
    let p = ptr(ed, at);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn drag(ed: &mut Editor, tool: &mut dyn Tool, from: DVec2, to: DVec2) {
    let p = ptr(ed, from);
    tool.handle(Input::DragStart(p, Modifiers::default()), ed);
    tool.handle(Input::Drag(Pointer::new(to, TOL)), ed);
    tool.handle(
        Input::DragEnd(Pointer::new(to, TOL), Modifiers::default()),
        ed,
    );
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed
}

/// Draw a run through `pts` and finish it: its sweep.
fn run(ed: &mut Editor, pts: &[DVec2]) -> SweepId {
    let mut tool = ToolKind::Sweep.create();
    for at in pts {
        click(ed, tool.as_mut(), *at);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.sweeps().last().unwrap().0
}

fn parts(ed: &Editor, id: SweepId) -> [usize; 3] {
    let made = &ed.doc.sweep(id).unwrap().made.curves;
    let n = |f: fn(&SweepPart) -> bool| made.keys().filter(|p| f(p)).count();
    [
        n(|p| matches!(p, SweepPart::Along { .. } | SweepPart::CarriedOn { .. })),
        n(|p| matches!(p, SweepPart::Mitre { .. })),
        n(|p| matches!(p, SweepPart::Cap { .. })),
    ]
}

fn bounds(ed: &Editor, id: SweepId) -> Bounds {
    let mut b = Bounds::EMPTY;
    for c in ed.sweep_curves(id) {
        let s = ed.doc.shape(c).unwrap().bounds();
        b.include(s.min);
        b.include(s.max);
    }
    b
}

/// The point a share `t` of the way along a line, arc or pen curve.
fn along(s: &Shape, t: f64) -> DVec2 {
    match *s {
        Shape::Line { a, b } => a.lerp(b, t),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => center + DVec2::from_angle(start + sweep * t) * radius,
        Shape::Bezier { p } => {
            let u = 1.0 - t;
            p[0] * u * u * u + p[1] * 3.0 * u * u * t + p[2] * 3.0 * u * t * t + p[3] * t * t * t
        }
        _ => panic!("{s:?}"),
    }
}

fn near(a: DVec2, b: DVec2) -> bool {
    a.distance(b) < 1e-6
}

/// Nothing is left to make, and nothing is out of place in the index.
fn whole(ed: &Editor) {
    let mut doc = ed.doc.clone();
    let r = drift_geom::sweeps::regenerate(&mut doc);
    assert!(!r.changed && r.notices.is_empty(), "{r:?}");
    for (c, e) in ed.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
        assert_eq!(ed.index.shape(c).copied(), ed.doc.shape(c), "{e:?}");
    }
}

#[test]
fn a_baseboard_is_drawn_in_an_empty_drawing() {
    let mut ed = editor();
    ed.trim_profile = Some(TrimProfile::Starter(Starter::Baseboard));
    let id = run(&mut ed, &[v(0., 0.), v(3000., 0.)]);
    // Four lines and two ends, up from the floor line.
    assert_eq!(parts(&ed, id), [4, 0, 2]);
    let b = bounds(&ed, id);
    assert!(
        near(b.min, v(0., 0.)) && near(b.max, v(3000., 120.)),
        "{b:?}"
    );
    let s = ed.doc.sweep(id).unwrap();
    assert!(s.own_path);
    assert_eq!(
        ed.doc.get(s.source[0]).unwrap().style,
        LineKind::Construction
    );
    // It is picked whole, and one undo takes it, its block and all.
    assert_eq!(ed.selection, ed.sweep_pick_set(id));
    whole(&ed);
    ed.undo();
    assert_eq!((ed.doc.iter().count(), ed.doc.blocks().count()), (0, 0));
}

#[test]
fn a_rail_steps_up_a_stair_and_a_crown_hangs_from_its_line() {
    let mut ed = editor();
    ed.trim_profile = Some(TrimProfile::Starter(Starter::ChairRail));
    let stair = [
        v(0., 900.),
        v(1000., 900.),
        v(2000., 1700.),
        v(3000., 1700.),
    ];
    let id = run(&mut ed, &stair);
    assert_eq!(parts(&ed, id)[1..], [2, 2]);
    whole(&ed);
    ed.choose_trim_profile(TrimProfile::Starter(Starter::Crown));
    let id = run(&mut ed, &[v(0., 2700.), v(3000., 2700.)]);
    let b = bounds(&ed, id);
    assert!(
        near(b.min, v(0., 2610.)) && near(b.max, v(3000., 2700.)),
        "{b:?}"
    );
    whole(&ed);
}

#[test]
fn every_starter_shows_its_edges_at_the_width_it_is_named_for() {
    for metric in [false, true] {
        for s in Starter::ALL {
            let block = s.block(metric);
            let lines = drift_geom::sweeps::block_lines(&block.items);
            assert!((4..=5).contains(&lines.len()), "{} {lines:?}", block.name);
            let width: f64 = match (s, metric) {
                (Starter::Casing | Starter::ChairRail, false) => 63.5,
                (Starter::Baseboard, false) => 133.35,
                (Starter::Crown, false) => 92.075,
                (Starter::Casing | Starter::ChairRail, true) => 70.0,
                (Starter::Baseboard, true) => 120.0,
                (Starter::Crown, true) => 90.0,
            };
            assert!((lines[lines.len() - 1] - lines[0] - width).abs() < 1e-9);
        }
    }
}

#[test]
fn casing_goes_round_an_opening_in_four_clicks_each_leg_an_undo_step() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    let at = [v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)];
    for p in at {
        click(&mut ed, tool.as_mut(), p);
    }
    let id = ed.doc.sweeps().next().unwrap().0;
    let lines = drift_geom::sweeps::block_lines(&Starter::Casing.block(true).items).len();
    assert_eq!(parts(&ed, id), [3 * lines, 2, 2]);
    let b = bounds(&ed, id);
    assert!(
        near(b.min, v(-70., 0.)) && near(b.max, v(870., 2070.)),
        "{b:?}"
    );
    whole(&ed);
    // Backspace takes a leg back, and the run goes on from there.
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(parts(&ed, id), [2 * lines, 1, 2]);
    whole(&ed);
    click(&mut ed, tool.as_mut(), at[3]);
    assert_eq!(parts(&ed, id), [3 * lines, 2, 2]);
    tool.handle(Input::Finish, &mut ed);
    for legs in [2, 1] {
        ed.undo();
        assert_eq!(ed.doc.sweep(id).unwrap().source.len(), legs);
        whole(&ed);
    }
    ed.undo();
    assert_eq!(ed.doc.iter().count(), 0);
    for _ in 0..3 {
        ed.redo();
    }
    assert_eq!(parts(&ed, id), [3 * lines, 2, 2]);
    whole(&ed);
}

#[test]
fn all_taken_back_the_run_starts_again_from_where_it_did() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(ed.doc.iter().count(), 0);
    click(&mut ed, tool.as_mut(), v(0., 900.));
    let (_, s) = ed.doc.sweeps().next().unwrap();
    let [a, b] = ed.doc.get(s.source[0]).unwrap().kind.ends().unwrap();
    assert!(near(ed.doc.point(a).unwrap(), v(0., 0.)));
    assert!(near(ed.doc.point(b).unwrap(), v(0., 900.)));
    whole(&ed);
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert!(!tool.is_busy());
}

#[test]
fn back_on_the_start_it_closes_with_a_mitre_in_every_corner() {
    let mut ed = editor();
    let id = run(
        &mut ed,
        &[
            v(0., 0.),
            v(0., 900.),
            v(700., 900.),
            v(700., 0.),
            v(1., 1.),
        ],
    );
    assert_eq!(ed.doc.sweeps().count(), 1);
    assert_eq!(parts(&ed, id)[1..], [4, 0]);
    assert!(ed.sweep_closes(id));
    let ends = ed.doc.sweep(id).unwrap().source.clone();
    assert_eq!(ends.len(), 4);
    whole(&ed);
}

#[test]
fn arcs_run_smoothly_from_a_jamb_and_are_mitred_where_they_turn() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(0., 2000.));
    // A round arch: smooth into both jambs.
    assert!(tool.key(ToolKey::ArcNext, None, &mut ed));
    click(&mut ed, tool.as_mut(), v(800., 2000.));
    click(&mut ed, tool.as_mut(), v(400., 2400.));
    assert!(tool.key(ToolKey::LineNext, None, &mut ed));
    click(&mut ed, tool.as_mut(), v(800., 0.));
    tool.handle(Input::Finish, &mut ed);
    let id = ed.doc.sweeps().next().unwrap().0;
    assert_eq!(parts(&ed, id)[1..], [0, 2]);
    let b = bounds(&ed, id);
    assert!(near(b.max, v(870., 2470.)), "{b:?}");
    whole(&ed);
    // A segmental one, flatter: a curved mitre at each jamb.
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(3000., 0.));
    click(&mut ed, tool.as_mut(), v(3000., 2000.));
    drag(&mut ed, tool.as_mut(), v(3800., 2000.), v(4200., 1800.));
    click(&mut ed, tool.as_mut(), v(3800., 0.));
    tool.handle(Input::Finish, &mut ed);
    let id = ed.doc.sweeps().last().unwrap().0;
    let made = &ed.doc.sweep(id).unwrap().made.curves;
    let corners: BTreeSet<_> = (made.keys())
        .filter_map(|p| match p {
            SweepPart::Mitre { after, .. } => Some(*after),
            _ => None,
        })
        .collect();
    assert_eq!(corners.len(), 2);
    whole(&ed);
}

/// An arc is stored counter-clockwise, and a path of one curve goes by how it is stored.
#[test]
fn a_run_that_starts_with_an_arc_stays_on_its_side_whichever_way_it_bends() {
    for (up, side) in [(1.0, Side::Left), (-1.0, Side::Left), (1.0, Side::Right)] {
        let mut ed = editor();
        ed.trim_side = Some(side);
        ed.prefs.sweep.caps = [true, false];
        ed.prefs.sweep.arc = true;
        let mut tool = ToolKind::Sweep.create();
        click(&mut ed, tool.as_mut(), v(0., 0.));
        click(&mut ed, tool.as_mut(), v(2000., 0.));
        tool.handle(
            Input::Hover(Pointer::new(v(1000., 400. * up), TOL)),
            &mut ed,
        );
        let shown: Vec<Shape> = (tool.editor_preview(&ed).iter()).map(|i| i.shape).collect();
        click(&mut ed, tool.as_mut(), v(1000., 400. * up));
        let id = ed.doc.sweeps().next().unwrap().0;
        whole(&ed);
        // As it was shown, and capped where it was started.
        for c in ed.sweep_curves(id) {
            let mid = along(&ed.doc.shape(c).unwrap(), 0.5);
            let on = |s: &Shape| drift_geom::distance(s, mid) < 1e-6;
            assert!(shown.iter().any(on), "{up} {side:?}");
        }
        assert_eq!(parts(&ed, id)[2], 1);
        let near_start = |ed: &Editor| {
            let caps = &ed.doc.sweep(id).unwrap().made.curves;
            let cap = caps
                .iter()
                .find(|(p, _)| matches!(p, SweepPart::Cap { .. }));
            let at = along(&ed.doc.shape(*cap.unwrap().1).unwrap(), 0.5);
            at.distance(v(0., 0.)) < 100.0
        };
        assert!(near_start(&ed));
        // The next segment doesn't turn it over.
        assert!(tool.key(ToolKey::LineNext, None, &mut ed));
        click(&mut ed, tool.as_mut(), v(3500., 0.));
        let box_ = bounds(&ed, id);
        let above = box_.max.x > 3400.0 && {
            let ends = &ed.doc.sweep(id).unwrap().made.curves;
            ends.values()
                .any(|c| drift_geom::distance(&ed.doc.shape(*c).unwrap(), v(3500., 70.)) < 1e-6)
        };
        assert_eq!(above, side == Side::Left, "{up} {side:?}");
        assert!(near_start(&ed));
        whole(&ed);
    }
}

#[test]
fn a_loop_of_an_arc_and_a_line_is_on_the_side_it_was_drawn() {
    for up in [1.0, -1.0] {
        let mut ed = editor();
        let mut tool = ToolKind::Sweep.create();
        ed.prefs.sweep.arc = true;
        click(&mut ed, tool.as_mut(), v(0., 0.));
        click(&mut ed, tool.as_mut(), v(2000., 0.));
        click(&mut ed, tool.as_mut(), v(1000., 1000. * up));
        assert!(tool.key(ToolKey::LineNext, None, &mut ed));
        click(&mut ed, tool.as_mut(), v(0., 0.));
        assert!(!tool.is_busy());
        let id = ed.doc.sweeps().next().unwrap().0;
        assert_eq!(parts(&ed, id)[2], 0);
        // Left of the way it was drawn: outside where it bows up, inside where it bows down.
        let b = bounds(&ed, id);
        let far = if up > 0.0 { b.max.y } else { -b.min.y };
        let outside = if up > 0.0 { 1070.0 } else { 1000.0 };
        assert!((far - outside).abs() < 1e-6, "{up} {b:?}");
        whole(&ed);
    }
}

#[test]
fn space_and_the_bar_change_the_run_being_drawn_in_its_last_step() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 1000.));
    let id = ed.doc.sweeps().next().unwrap().0;
    assert!(tool.key(ToolKey::Space, None, &mut ed));
    assert_eq!(ed.doc.sweep(id).unwrap().side, Side::Right);
    ed.prefs.sweep.reveal = 5.0;
    ed.prefs.sweep.caps = [false, true];
    ed.trim_profile = Some(TrimProfile::Starter(Starter::Baseboard));
    tool.handle(Input::Hover(Pointer::new(v(500., 500.), TOL)), &mut ed);
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!((s.reveal.value, s.caps), (5.0, [false, true]));
    assert_eq!(ed.doc.block(s.profile).unwrap().name, "Baseboard 120");
    whole(&ed);
    tool.handle(Input::Finish, &mut ed);
    // Still two steps.
    ed.undo();
    assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 1);
    ed.undo();
    assert_eq!(ed.doc.iter().count(), 0);
}

#[test]
fn what_does_not_fit_is_refused_and_the_run_goes_on() {
    let mut ed = editor();
    ed.trim_side = Some(Side::Right);
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(0., 1000.));
    // A bend of 40 to the right, inside which 70 doesn't fit.
    assert!(tool.key(ToolKey::ArcNext, None, &mut ed));
    click(&mut ed, tool.as_mut(), v(80., 1000.));
    click(&mut ed, tool.as_mut(), v(40., 1040.));
    let notice = ed.out.notice.take().unwrap();
    assert!(notice.starts_with("No sweep: the trim is"), "{notice}");
    let (id, s) = ed.doc.sweeps().next().unwrap();
    assert_eq!(s.source.len(), 1);
    whole(&ed);
    assert!(tool.is_busy());
    // Nor is a setting it can't have.
    assert!(tool.key(ToolKey::LineNext, None, &mut ed));
    click(&mut ed, tool.as_mut(), v(60., 1000.));
    click(&mut ed, tool.as_mut(), v(60., 0.));
    assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 1);
    ed.out.notice = None;
    assert!(tool.key(ToolKey::Space, None, &mut ed));
    assert_eq!(ed.doc.sweep(id).unwrap().side, Side::Left);
    click(&mut ed, tool.as_mut(), v(60., 1000.));
    click(&mut ed, tool.as_mut(), v(60., 0.));
    assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 3);
    assert!(tool.key(ToolKey::Space, None, &mut ed));
    assert!(ed.out.notice.take().unwrap().starts_with("Not changed"));
    assert_eq!(ed.trim_side_now(), Side::Left);
    assert_eq!(ed.doc.sweep(id).unwrap().side, Side::Left);
    whole(&ed);
}

#[test]
fn it_is_shown_as_it_will_be_made() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    let at = [
        v(0., 0.),
        v(0., 2000.),
        v(800., 2000.),
        v(800., 0.),
        v(0., 0.),
    ];
    click(&mut ed, tool.as_mut(), at[0]);
    for p in &at[1..] {
        let to = ptr(&ed, *p);
        tool.handle(Input::Hover(to), &mut ed);
        let (shown, hidden) = (tool.editor_preview(&ed), tool.preview_hides(&ed));
        // (The run so far is hidden, as its last end is another.)
        if let Some((id, _)) = ed.doc.sweeps().next() {
            assert_eq!(hidden, ed.sweep_curves(id));
        }
        click(&mut ed, tool.as_mut(), *p);
        let id = ed.doc.sweeps().next().unwrap().0;
        let solid = shown.iter().filter(|i| i.kind == LineKind::Solid);
        let shown: Vec<Shape> = solid.map(|i| i.shape).collect();
        for c in ed.sweep_curves(id) {
            let made = ed.doc.shape(c).unwrap();
            let same = |s: &Shape| {
                (0..=4).all(|k| {
                    let at = along(&made, f64::from(k) / 4.0);
                    drift_geom::distance(s, at) < 1e-6
                })
            };
            assert!(shown.iter().any(same), "{made:?}");
        }
    }
    assert!(!tool.is_busy());
}

/// An opening's three edges (and a line that goes elsewhere).
fn opening(ed: &mut Editor) -> Vec<EntityId> {
    ed.doc.begin();
    let p = [v(0., 0.), v(0., 2000.), v(800., 2000.), v(800., 0.)].map(|p| ed.doc.add_point(p));
    let edges = (0..3)
        .map(|k| ed.doc.add_line(p[k], p[k + 1]).unwrap())
        .collect();
    assert!(ed.commit("Opening"));
    edges
}

#[test]
fn a_path_that_is_there_is_picked_and_the_pointer_says_which_side() {
    for (at, out) in [(v(-300., 900.), true), (v(300., 900.), false)] {
        let mut ed = editor();
        let edges = opening(&mut ed);
        ed.doc.begin();
        let layer = ed.doc.add_layer(drift_core::Layer::new("Trim"));
        ed.doc.set_current_layer(layer).unwrap();
        ed.commit("Layer");
        ed.sweep_picks = true;
        let mut tool = ToolKind::Sweep.create();
        click(&mut ed, tool.as_mut(), v(1., 900.));
        assert!(tool.is_busy());
        assert_eq!(ed.highlight.len(), 3);
        tool.handle(Input::Hover(Pointer::new(at, TOL)), &mut ed);
        let shown = tool.editor_preview(&ed).len();
        click(&mut ed, tool.as_mut(), at);
        assert!(!tool.is_busy() && ed.highlight.is_empty());
        let (id, s) = ed.doc.sweeps().next().unwrap();
        assert_eq!((&s.source, s.own_path), (&edges, false));
        assert_eq!(ed.sweep_curves(id).len(), shown);
        let b = bounds(&ed, id);
        assert_eq!(b.max.y > 2001.0, out);
        // Drawn on the current layer, whatever the path is on; and it follows the path.
        for c in ed.sweep_curves(id) {
            assert_eq!(ed.doc.get(c).unwrap().layer, layer);
        }
        assert_eq!(ed.selection, ed.sweep_pick_set(id));
        whole(&ed);
        // Deleted, it leaves the path.
        ed.delete_selection();
        assert!(edges.iter().all(|e| ed.doc.contains(*e)));
        assert_eq!(ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count(), 3);
    }
}

#[test]
fn a_round_window_is_cased_outside_or_in() {
    for (at, r) in [(v(700., 0.), 570.0), (v(100., 0.), 500.0)] {
        let mut ed = editor();
        ed.doc.begin();
        let c = ed.doc.add_point(v(0., 0.));
        ed.doc.add_circle(c, 500.0).unwrap();
        ed.commit("Circle");
        ed.sweep_picks = true;
        let mut tool = ToolKind::Sweep.create();
        click(&mut ed, tool.as_mut(), v(500., 0.));
        click(&mut ed, tool.as_mut(), at);
        let id = ed.doc.sweeps().next().unwrap().0;
        assert!((bounds(&ed, id).max.x - r).abs() < 1e-6);
        whole(&ed);
    }
}

#[test]
fn trim_is_not_run_along_trim() {
    let mut ed = editor();
    let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
    ed.sweep_picks = true;
    let mut tool = ToolKind::Sweep.create();
    let far = bounds(&ed, id).max.y;
    click(&mut ed, tool.as_mut(), v(500., far));
    assert!(!tool.is_busy());
    assert!(ed.out.notice.take().is_some());
}

#[test]
fn the_keys_go_round_the_ways_of_drawing() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    let now = |ed: &Editor| (ed.prefs.sweep.arc, ed.sweep_picks);
    for want in [(true, false), (false, true), (false, false)] {
        assert!(tool.key(ToolKey::Again, None, &mut ed));
        assert_eq!(now(&ed), want);
        assert_eq!(tool.fields().is_empty(), want.1);
    }
    // Mid-run, only straight and arc.
    click(&mut ed, tool.as_mut(), v(0., 0.));
    for want in [(true, false), (false, false)] {
        assert!(tool.key(ToolKey::Again, None, &mut ed));
        assert_eq!(now(&ed), want);
    }
    assert!(tool.is_busy());
}

#[test]
fn typed_lengths_and_angles_draw_it_and_auto_relations_hold_it_level() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    let p = Pointer::new(v(10., 3.), TOL);
    tool.set_typed([Some(2400.0), Some(0.0)]);
    tool.commit_typed(&p, &mut ed);
    tool.set_typed([Some(900.0), Some(90.0)]);
    tool.commit_typed(&p, &mut ed);
    let (_, s) = ed.doc.sweeps().next().unwrap();
    let ends = ed.doc.get(s.source[1]).unwrap().kind.ends().unwrap();
    assert!(near(ed.doc.point(ends[1]).unwrap(), v(2400., 900.)));
    let kinds: Vec<_> = ed.doc.constraints().map(|(_, c)| c.type_name()).collect();
    assert_eq!(kinds, ["Horizontal", "Vertical"]);
    whole(&ed);
}

#[test]
fn a_run_from_a_point_of_the_drawing_keeps_to_its_own_path() {
    let mut ed = editor();
    let edges = opening(&mut ed);
    // From the foot of a jamb, where another curve ends.
    let id = run(&mut ed, &[v(800., 0.), v(2500., 0.)]);
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!(s.source.len(), 1);
    let [a, _] = ed.doc.get(s.source[0]).unwrap().kind.ends().unwrap();
    let EntityKind::Line { b, .. } = ed.doc.get(edges[2]).unwrap().kind else {
        panic!("a line");
    };
    assert_eq!(a, b, "joined to it, to move with it");
    let b = bounds(&ed, id);
    assert!(
        near(b.min, v(800., 0.)) && near(b.max, v(2500., 70.)),
        "{b:?}"
    );
    whole(&ed);
}

#[test]
fn the_current_layer_changed_in_mid_run_leaves_the_path_whole() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    ed.doc.begin();
    let layer = ed.doc.add_layer(drift_core::Layer::new("Other"));
    ed.doc.set_current_layer(layer).unwrap();
    ed.commit("Layer");
    click(&mut ed, tool.as_mut(), v(1000., 800.));
    let id = ed.doc.sweeps().next().unwrap().0;
    assert_eq!(parts(&ed, id)[1..], [1, 2]);
    whole(&ed);
}

// ----- Found by a review ------------------------------------------------------------------------

/// The layers panel in the middle of a run is a step of its own, which Backspace leaves.
#[test]
fn backspace_takes_the_segment_back_and_not_what_was_done_since() {
    let mut ed = editor();
    ed.doc.begin();
    let other = ed.doc.add_layer(drift_core::Layer::new("Other"));
    ed.commit("Layer");
    let before = ed.doc.iter().count();
    let mut tool = ToolKind::Sweep.create();
    for p in [v(0., 0.), v(1000., 0.), v(1000., 800.)] {
        click(&mut ed, tool.as_mut(), p);
    }
    let id = ed.doc.sweeps().next().unwrap().0;
    ed.set_current_layer(other);
    // (A setting then is a step of its own too.)
    ed.prefs.sweep.reveal = 3.0;
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(ed.doc.current_layer(), other);
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!((s.source.len(), s.reveal.value), (1, 3.0));
    assert_eq!(parts(&ed, id)[1..], [0, 2]);
    whole(&ed);
    // It goes on from there, and back to nothing.
    click(&mut ed, tool.as_mut(), v(2000., 0.));
    assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 2);
    whole(&ed);
    for _ in 0..2 {
        assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    }
    assert!(tool.is_busy());
    assert_eq!(
        (ed.doc.iter().count(), ed.doc.sweeps().count()),
        (before, 0)
    );
    assert_eq!(ed.doc.current_layer(), other);
}

#[test]
fn a_run_joined_to_both_ends_of_what_is_there_is_only_what_was_drawn() {
    let mut ed = editor();
    let edges = opening(&mut ed);
    // Across the foot of the opening, which closes it.
    let id = run(&mut ed, &[v(800., 0.), v(0., 0.)]);
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!(
        (s.source.len(), parts(&ed, id)[1..].to_vec()),
        (1, vec![0, 2])
    );
    let picked = ed.sweep_pick_set(id);
    assert!(edges.iter().all(|e| !picked.contains(e)));
    // And over a line that is there.
    let id = run(&mut ed, &[v(0., 0.), v(0., 2000.)]);
    assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 1);
    assert!(ed.out.notice.is_none());
    whole(&ed);
}

#[test]
fn a_typed_length_holds_when_the_click_slips() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    tool.set_typed([Some(100.0), Some(0.0)]);
    drag(&mut ed, tool.as_mut(), v(700., 0.), v(703., 2.));
    let (_, s) = ed.doc.sweeps().next().unwrap();
    let shape = ed.doc.shape(s.source[0]).unwrap();
    assert_eq!(
        shape,
        Shape::Line {
            a: v(0., 0.),
            b: v(100., 0.)
        }
    );
}

#[test]
fn an_arc_clicked_where_it_starts_waits_for_an_end() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    assert!(tool.key(ToolKey::ArcNext, None, &mut ed));
    for p in [v(1000., 0.), v(2000., 0.), v(1500., 300.)] {
        click(&mut ed, tool.as_mut(), p);
    }
    let (_, s) = ed.doc.sweeps().next().unwrap();
    assert_eq!(s.source.len(), 2);
}

#[test]
fn a_double_click_on_the_start_closes_it_and_leaves_it_picked() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    for p in [v(0., 0.), v(0., 900.), v(700., 900.), v(0., 0.), v(0., 0.)] {
        click(&mut ed, tool.as_mut(), p);
    }
    let p = ptr(&ed, v(0., 0.));
    tool.handle(Input::DoubleClick(p), &mut ed);
    let id = ed.doc.sweeps().next().unwrap().0;
    assert!(ed.sweep_closes(id) && !tool.is_busy());
    assert_eq!(ed.selection, ed.sweep_pick_set(id));
}

#[test]
fn taken_back_to_a_start_held_on_another_layer_it_is_held_again() {
    let mut ed = editor();
    ed.prefs.auto_relations = true;
    opening(&mut ed);
    ed.doc.begin();
    let layer = ed.doc.add_layer(drift_core::Layer::new("Trim"));
    ed.doc.set_current_layer(layer).unwrap();
    ed.commit("Layer");
    let mut tool = ToolKind::Sweep.create();
    let at = |ed: &Editor| {
        let mut p = ptr(ed, v(800., 0.));
        (p.relations, p.merge) = (true, true);
        p
    };
    let p = at(&ed);
    tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
    let held = |ed: &Editor| {
        let all = ed.doc.constraints();
        all.filter(|(_, c)| matches!(c, Constraint::Coincident { .. }))
            .count()
    };
    click(&mut ed, tool.as_mut(), v(2000., 0.));
    let first = held(&ed);
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(held(&ed), 0);
    click(&mut ed, tool.as_mut(), v(2500., 0.));
    assert_eq!(held(&ed), first);
}

#[test]
fn esc_leaves_the_run_as_the_bar_says() {
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    ed.prefs.sweep.caps = [false, false];
    assert!(tool.cancel(&mut ed));
    let id = ed.doc.sweeps().next().unwrap().0;
    assert_eq!(parts(&ed, id)[2], 0);
    ed.undo();
    assert_eq!(ed.doc.iter().count(), 0);
}

#[test]
fn each_starter_goes_to_its_own_side_whenever_it_is_chosen() {
    let mut ed = editor();
    let choose = |ed: &mut Editor, s: Starter| {
        let p = match ed.starter_block(s) {
            Some(id) => TrimProfile::Block(id, drift_core::blocks::AS_DRAWN),
            None => TrimProfile::Starter(s),
        };
        ed.choose_trim_profile(p);
    };
    for (s, side) in [
        (Starter::Baseboard, Side::Left),
        (Starter::Crown, Side::Right),
        (Starter::Baseboard, Side::Left),
        (Starter::Crown, Side::Right),
    ] {
        choose(&mut ed, s);
        let id = run(&mut ed, &[v(0., 0.), v(1000., 0.)]);
        assert_eq!(ed.doc.sweep(id).unwrap().side, side);
        ed.selection.clear();
    }
    assert_eq!(ed.doc.blocks().count(), 2);
    // Another drawing starts with a casing outside its opening.
    let mut next = editor();
    next.prefs = ed.prefs.clone();
    assert_eq!(next.trim_side_now(), Side::Left);
}

#[test]
fn a_starter_is_one_block_whatever_it_is_called() {
    let mut ed = editor();
    // Its name is taken by a block that shows no edges.
    ed.doc.begin();
    ed.doc.add_block(drift_core::Block {
        name: "casing 70".into(),
        ..Default::default()
    });
    ed.commit("Block");
    let mut tool = ToolKind::Sweep.create();
    ed.choose_trim_profile(TrimProfile::Starter(Starter::Casing));
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    for x in 0..5 {
        tool.handle(
            Input::Hover(Pointer::new(v(f64::from(x), 500.), TOL)),
            &mut ed,
        );
    }
    assert_eq!(ed.doc.blocks().count(), 2);
    // Renamed, and the drawing in inches: it is still the one drawn with.
    let (id, s) = ed.doc.sweeps().next().map(|(i, s)| (i, s.profile)).unwrap();
    ed.doc.begin();
    let mut b = ed.doc.block(s).unwrap().clone();
    b.name = "Oak".into();
    ed.doc.set_block(s, b);
    ed.commit("Rename");
    ed.set_units(drift_core::Units::architectural());
    tool.handle(Input::Hover(Pointer::new(v(9., 500.), TOL)), &mut ed);
    assert_eq!(ed.doc.sweep(id).unwrap().profile, s);
    assert_eq!(ed.trim_profile_now(), TrimProfile::Block(s, 0));
    tool.handle(Input::Finish, &mut ed);
    // Taken back with its block, the starter is still what was chosen.
    let mut ed = editor();
    let mut tool = ToolKind::Sweep.create();
    ed.choose_trim_profile(TrimProfile::Starter(Starter::Crown));
    click(&mut ed, tool.as_mut(), v(0., 0.));
    click(&mut ed, tool.as_mut(), v(1000., 0.));
    assert!(tool.key(ToolKey::Backspace, None, &mut ed));
    assert_eq!(ed.trim_profile_now(), TrimProfile::Starter(Starter::Crown));
}

#[test]
fn a_click_on_nothing_says_what_it_wants() {
    let mut ed = editor();
    ed.sweep_picks = true;
    let mut tool = ToolKind::Sweep.create();
    click(&mut ed, tool.as_mut(), v(0., 0.));
    assert!(ed.out.notice.take().is_some());
}

/// Closed trim stays closed as any of its corners is rounded, the one it starts at too, or any of
/// its sides is split.
#[test]
fn a_closed_run_stays_closed_wherever_it_is_broken() {
    let at = [v(0., 0.), v(0., 900.), v(700., 900.), v(700., 0.)];
    for k in 0..4 {
        let mut ed = editor();
        let id = run(&mut ed, &[at[0], at[1], at[2], at[3], at[0]]);
        let side = ed.doc.sweep(id).unwrap().source[k];
        let corner = ed.doc.get(side).unwrap().kind.ends().unwrap()[0];
        let was = ed.doc.clone();
        ed.fillet(corner, 100.0).unwrap();
        assert!(ed.sweep_closes(id), "corner {k}");
        assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 5);
        assert_eq!(parts(&ed, id)[1..], [3, 0]);
        whole(&ed);
        ed.undo();
        assert!(ed.doc == was);
        ed.split_at(side, (at[k] + at[(k + 1) % 4]) * 0.5).unwrap();
        assert!(ed.sweep_closes(id), "side {k}");
        assert_eq!(ed.doc.sweep(id).unwrap().source.len(), 5);
        assert_eq!(parts(&ed, id)[1..], [4, 0]);
        whole(&ed);
    }
}

#[test]
fn a_round_casing_goes_all_round_when_its_circle_or_ellipse_is_split() {
    for (ellipse, outside) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut ed = editor();
        ed.doc.begin();
        let c = ed.doc.add_point(v(0., 0.));
        let ring = if ellipse {
            let m = ed.doc.add_point(v(800., 0.));
            let n = ed.doc.add_point(v(0., 500.));
            ed.doc.add_ellipse(c, m, n).unwrap()
        } else {
            ed.doc.add_circle(c, 500.0).unwrap()
        };
        ed.commit("Ring");
        ed.sweep_picks = true;
        let mut tool = ToolKind::Sweep.create();
        click(&mut ed, tool.as_mut(), v(0., 500.));
        click(
            &mut ed,
            tool.as_mut(),
            v(0., if outside { 700. } else { 300. }),
        );
        let id = ed.doc.sweeps().next().unwrap().0;
        let was = bounds(&ed, id);
        assert_eq!(was.max.y > 501.0, outside);
        let same = |ed: &Editor| {
            let b = bounds(ed, id);
            assert!(
                b.min.distance(was.min) < 0.1 && b.max.distance(was.max) < 0.1,
                "{b:?}"
            );
        };
        ed.split_at(ring, v(0., -500.)).unwrap();
        assert!(ed.sweep_closes(id));
        same(&ed);
        whole(&ed);
        ed.undo();
        same(&ed);
        ed.redo();
        same(&ed);
        // With half of the ring deleted, half of the trim is left, ended, on its side.
        let half = ed.doc.sweep(id).unwrap().source[1];
        ed.selection = [half].into();
        ed.delete_selection();
        assert!(!ed.sweep_closes(id));
        assert_eq!(parts(&ed, id)[2], 2);
        let out = ed.sweep_curves(id).into_iter().any(|c| {
            let at =
                along(&ed.doc.shape(c).unwrap(), 0.5) / v(if ellipse { 800. } else { 500. }, 500.);
            at.length() > 1.01
        });
        assert_eq!(out, outside);
        whole(&ed);
    }
}
