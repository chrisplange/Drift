//! Trim, Extend, Split, Fillet and Chamfer on a wall pick (#589 step 5).

use super::*;

/// A pointer at `at` that snaps as the canvas does.
fn snapped(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, 5.0);
    let options = drift_geom::SnapOptions {
        tolerance: 5.0,
        grid: None,
        from: None,
    };
    p.snap = ed.index.snap(at, options, |_| false);
    p
}

/// One click of a fresh `kind` tool at `at`; the tool, to go on with.
fn tool_click(ed: &mut Editor, kind: ToolKind, at: DVec2) -> Box<dyn crate::tools::Tool> {
    ed.sync();
    let mut tool = kind.create();
    let p = snapped(ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
    ed.sync();
    tool
}

/// A wall's centreline points, start to end.
fn run_points(ed: &Editor, w: WallId) -> Vec<DVec2> {
    let wall = ed.doc.wall(w).unwrap();
    let (_, points, _) = drift_geom::walls::regen::centreline(&ed.doc, wall).unwrap();
    points.iter().map(|p| ed.doc.point(*p).unwrap()).collect()
}

fn assert_near(got: DVec2, want: DVec2) {
    assert!(got.distance(want) < 1e-6, "{got:?} isn't {want:?}");
}

/// No relation holds anything a wall makes, and a full rebuild changes nothing.
fn assert_clean(ed: &mut Editor) {
    for (c, k) in ed.doc.constraints() {
        for e in k.entities() {
            let hit = ed.build_at(e);
            assert!(
                !hit.is_some_and(|h| h.generated()),
                "{c} holds {e}: {hit:?}"
            );
        }
    }
    let before = ed.doc.len();
    drift_geom::walls::regenerate(&mut ed.doc);
    assert_eq!(ed.doc.len(), before, "a rebuild changed the drawing");
}

/// Where a door's jambs are on its wall's centreline.
fn door_at(ed: &Editor, o: OpeningId) -> (DVec2, DVec2) {
    let op = ed.doc.opening(o).unwrap();
    let host = ed.opening_host(op.wall, op.seg).unwrap();
    let (u0, u1) = ed.opening_span(o).unwrap();
    (host.seg.at(u0), host.seg.at(u1))
}

/// Two walls in an X: a long one and one across its middle.
fn x_walls() -> (Editor, WallId, WallId) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = run(&mut ed, &[v(0.0, 0.0), v(4000.0, 0.0)]);
    let b = run(&mut ed, &[v(2000.0, -2000.0), v(2000.0, 2000.0)]);
    assert_eq!(ed.doc.walls().count(), 2);
    (ed, a, b)
}

#[test]
fn a_trim_click_on_a_face_beyond_a_crossing_trims_the_centreline_to_a_tee() {
    let (mut ed, a, b) = x_walls();
    tool_click(&mut ed, ToolKind::Trim, v(3000.0, T / 2.0));
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, a);
    assert_eq!(got.len(), 2);
    assert_near(got[0], v(0.0, 0.0));
    assert_near(got[1], v(2000.0, 0.0));
    assert_eq!(ed.doc.wall(a).unwrap().ends[1].tee.map(|t| t.0), Some(b));
    assert_clean(&mut ed);
    ed.undo();
    assert_eq!(run_points(&ed, a), vec![v(0.0, 0.0), v(4000.0, 0.0)]);
}

#[test]
fn an_extend_click_on_a_face_extends_the_centreline_to_a_tee() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = run(&mut ed, &[v(0.0, 0.0), v(1500.0, 0.0)]);
    let b = run(&mut ed, &[v(2000.0, -1000.0), v(2000.0, 1000.0)]);
    tool_click(&mut ed, ToolKind::Extend, v(1400.0, T / 2.0));
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, a);
    assert_near(got[1], v(2000.0, 0.0));
    assert_eq!(ed.doc.wall(a).unwrap().ends[1].tee.map(|t| t.0), Some(b));
    assert_clean(&mut ed);
}

#[test]
fn a_split_on_a_face_keeps_the_door_where_it_is() {
    let (mut ed, l, _, o) = l_and_t();
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1000.0));
    // Past the door: it stays on its segment.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 2500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 3);
    assert_eq!(ed.doc.opening(o).unwrap().seg, 1);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    // Before it: it moves on to the piece it is on, where it was.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 4);
    assert_eq!(ed.doc.opening(o).unwrap().seg, 2);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert!(ed.doc.opening(o).unwrap().made.entities().next().is_some());
    assert_clean(&mut ed);
}

#[test]
fn a_split_through_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let (len, recorded, was) = (ed.doc.len(), ed.history.recorded(), door_at(&ed, o));
    // (The door cuts the faces away: its centreline is what is there to click.)
    ed.show_centrelines = true;
    tool_click(&mut ed, ToolKind::Split, v(4000.0, 1400.0));
    assert_eq!(
        ed.out.notice.as_deref(),
        Some(&*format!(
            "Split: that cuts through opening {o}: move or delete it first"
        ))
    );
    assert_eq!((ed.doc.len(), ed.history.recorded()), (len, recorded));
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn a_trim_taking_the_doors_piece_takes_the_door() {
    let (mut ed, l, _, o) = l_and_t();
    tool_click(&mut ed, ToolKind::Trim, FACE);
    assert_eq!(ed.wall_curves(l).len(), 1);
    assert!(ed.doc.opening(o).is_none());
    let said = [&ed.out.notice, &ed.out.info];
    assert!(
        said.iter()
            .any(|s| s.as_deref() == Some("An opening was removed: no wall runs where it was")),
        "{said:?}"
    );
    assert_clean(&mut ed);
}

/// The outer corner of [`l_and_t`]'s L.
const OUTER: DVec2 = DVec2::new(4000.0 + T / 2.0, -T / 2.0);

/// Fillet (or chamfer) the corner at `at` by typing `size`.
fn round_corner(ed: &mut Editor, kind: ToolKind, at: DVec2, size: [Option<f64>; 2]) {
    let mut tool = tool_click(ed, kind, at);
    tool.set_typed(size);
    let p = snapped(ed, at);
    tool.commit_typed(&p, ed);
    ed.sync();
}

/// The radii of the arcs a wall made, smallest first.
fn face_radii(ed: &Editor, w: WallId) -> Vec<f64> {
    let mut radii: Vec<f64> = made(ed, w, |_| true)
        .into_iter()
        .filter_map(|(_, id)| match ed.doc.shape(id)? {
            Shape::Arc { radius, .. } => Some(radius),
            _ => None,
        })
        .collect();
    radii.sort_by(f64::total_cmp);
    radii
}

#[test]
fn a_fillet_on_a_walls_corner_rounds_its_centreline() {
    let (mut ed, l, _, o) = l_and_t();
    let was = door_at(&ed, o);
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    let curves = ed.wall_curves(l);
    let shapes: Vec<Shape> = curves.iter().map(|c| ed.doc.shape(*c).unwrap()).collect();
    let [
        Shape::Line { .. },
        Shape::Arc { center, radius, .. },
        Shape::Line { .. },
    ] = shapes[..]
    else {
        panic!("a line, an arc and a line: {shapes:?}");
    };
    assert_near(center, v(3500.0, 500.0));
    assert!((radius - 500.0).abs() < 1e-6);
    let radii = face_radii(&ed, l);
    assert_eq!(radii.len(), 2, "{radii:?}");
    assert!((radii[0] - 450.0).abs() < 1e-6 && (radii[1] - 550.0).abs() < 1e-6);
    // The door stays where it was, on the segment after the round.
    assert_eq!(ed.doc.opening(o).unwrap().seg, 2);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert_clean(&mut ed);
}

#[test]
fn a_walls_fillet_no_wider_than_half_its_thickness_is_refused() {
    let (mut ed, l, ..) = l_and_t();
    let len = ed.doc.len();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(40.0), None]);
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(notice.contains("its inner face would vanish"), "{notice}");
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(ed.doc.len(), len);
}

#[test]
fn a_walls_fillet_into_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let len = ed.doc.len();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(1200.0), None]);
    let notice = ed.out.notice.clone().unwrap_or_default();
    assert!(
        notice.contains(&format!("cuts through opening {o}")),
        "{notice}"
    );
    assert_eq!(ed.wall_curves(l).len(), 2);
    assert_eq!(ed.doc.len(), len);
}

#[test]
fn a_chamfer_on_a_walls_corner_cuts_its_centreline() {
    let (mut ed, l, ..) = l_and_t();
    round_corner(
        &mut ed,
        ToolKind::Chamfer,
        OUTER,
        [Some(500.0), Some(500.0)],
    );
    assert_eq!(ed.out.notice, None);
    let got = run_points(&ed, l);
    assert_eq!(got.len(), 4, "{got:?}");
    assert_near(got[1], v(3500.0, 0.0));
    assert_near(got[2], v(4000.0, 500.0));
    assert_clean(&mut ed);
}

/// Give opening `o` the measure `at` (one undo step).
fn place_at(ed: &mut Editor, o: OpeningId, at: OpeningAt) {
    let mut op = ed.doc.opening(o).unwrap().clone();
    op.at = at;
    ed.doc.begin();
    ed.doc.set_opening(o, op).unwrap();
    ed.commit("Opening");
    ed.sync();
}

#[test]
fn a_chamfer_into_a_door_is_refused() {
    let (mut ed, l, _, o) = l_and_t();
    let (len, recorded, was) = (ed.doc.len(), ed.history.recorded(), door_at(&ed, o));
    for d in [1200.0, 1500.0, 1600.0] {
        round_corner(&mut ed, ToolKind::Chamfer, OUTER, [Some(d), Some(d)]);
        let notice = ed.out.notice.clone().unwrap_or_default();
        assert!(
            notice.contains(&format!("cuts through opening {o}")),
            "{d}: {notice}"
        );
        assert_eq!(ed.wall_curves(l).len(), 2);
        assert_eq!((ed.doc.len(), ed.history.recorded()), (len, recorded));
        assert_eq!(door_at(&ed, o), was);
    }
}

#[test]
fn a_walls_fillet_resized_keeps_to_the_same_rules() {
    let (mut ed, l, _, o) = l_and_t();
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    let arc = ed.wall_curves(l)[1];
    assert!(ed.fillet_at(arc).is_some());
    let (len, was) = (ed.doc.len(), door_at(&ed, o));
    let err = ed.refillet(arc, 40.0).unwrap_err().to_string();
    assert!(err.contains("its inner face would vanish"), "{err}");
    let err = ed.refillet(arc, 1200.0).unwrap_err().to_string();
    assert!(err.contains(&format!("cuts through opening {o}")), "{err}");
    // A drag of the arc stops short of both.
    ed.doc.begin();
    assert!(!ed.drag_fillet(arc, 40.0));
    assert!(!ed.drag_fillet(arc, 1200.0));
    ed.doc.rollback();
    ed.sync();
    assert_eq!(ed.doc.len(), len);
    assert_eq!(door_at(&ed, o), was);
    // One that fits is fine.
    ed.refillet(arc, 600.0).unwrap();
    assert_eq!(ed.out.notice, None);
    assert_eq!(face_radii(&ed, l), vec![550.0, 650.0]);
    assert_clean(&mut ed);
}

#[test]
fn a_cut_away_from_a_door_keeps_its_measure() {
    let (mut ed, _, _, o) = l_and_t();
    // An offset by expression, from the segment's start.
    let from_start = OpeningAt::From {
        end: SegEnd::Start,
        offset: 1000.0,
        expr: Some("500*2".into()),
    };
    place_at(&mut ed, o, from_start.clone());
    let was = door_at(&ed, o);
    // Split past the door: its start stays, and so does its measure.
    tool_click(&mut ed, ToolKind::Split, v(4000.0 + T / 2.0, 2500.0));
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.doc.opening(o).unwrap().at, from_start);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn a_cut_at_a_doors_far_end_keeps_it_centred() {
    let (mut ed, _, _, o) = l_and_t();
    place_at(&mut ed, o, OpeningAt::Centred);
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1050.0));
    // The round moves the segment's start, not its end: the door, measured from the end
    // that stayed, stays where it was.
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    let now = door_at(&ed, o);
    assert_near(now.0, was.0);
    assert_near(now.1, was.1);
    assert!(matches!(
        ed.doc.opening(o).unwrap().at,
        OpeningAt::From {
            end: SegEnd::End,
            expr: None,
            ..
        }
    ));
}

#[test]
fn a_door_measured_from_the_end_that_stays_keeps_its_measure() {
    let (mut ed, _, _, o) = l_and_t();
    // 3000 long, 900 wide, its first jamb at 1000: 1100 from the end.
    let from_end = OpeningAt::From {
        end: SegEnd::End,
        offset: 1100.0,
        expr: Some("1100".into()),
    };
    place_at(&mut ed, o, from_end.clone());
    let was = door_at(&ed, o);
    assert_near(was.0, v(4000.0, 1000.0));
    round_corner(&mut ed, ToolKind::Fillet, OUTER, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.doc.opening(o).unwrap().at, from_end);
    assert_eq!(door_at(&ed, o), was);
}

#[test]
fn an_inner_corner_rounds_the_same_centreline_corner() {
    let (mut ed, l, ..) = l_and_t();
    let inner = v(4000.0 - T / 2.0, T / 2.0);
    round_corner(&mut ed, ToolKind::Fillet, inner, [Some(500.0), None]);
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.wall_curves(l).len(), 3);
}

#[test]
fn a_walls_free_end_has_no_corner_to_round() {
    let (mut ed, l, ..) = l_and_t();
    // The L's start, capped.
    tool_click(&mut ed, ToolKind::Fillet, v(0.0, -T / 2.0));
    assert_eq!(
        ed.out.notice.as_deref(),
        Some("Fillet: a wall's free end has no corner")
    );
    assert_eq!(ed.wall_curves(l).len(), 2);
}
