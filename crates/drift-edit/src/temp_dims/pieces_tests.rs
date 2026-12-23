//! Walls read as split by their openings (#777).

use drift_core::{AnnotationRef, Constraint, DVec2, OpeningId, WallId};

use super::{LeftOut, TempDim, TempMove, WallRows};
use crate::editor::{DimMode, Editor, Pointer};
use crate::tools::{Input, Modifiers, Tool, ToolKind};

/// The walls' thickness.
const T: f64 = 100.0;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn draw(ed: &mut Editor, pts: &[(f64, f64)]) -> WallId {
    let mut tool = ToolKind::Wall.create();
    for (x, y) in pts {
        let p = Pointer::new(v(*x, *y), 5.0);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, Modifiers::default()), ed);
    }
    tool.handle(Input::Finish, ed);
    ed.doc.walls().map(|(id, _)| id).max().expect("a wall")
}

/// A room 4000 by 3000 between centrelines, with 900 wide openings in its bottom wall from
/// 1000 and from 2500.
fn room() -> (Editor, WallId, [OpeningId; 2]) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 900.0;
    let corners = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)];
    let w = draw(&mut ed, &[&corners[..], &corners[..1]].concat());
    let a = ed.place_opening(w, 0, 1000.0).unwrap();
    let b = ed.place_opening(w, 0, 2500.0).unwrap();
    (ed, w, [a, b])
}

fn use_tool(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = Pointer::new(at, 5.0);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn click(ed: &mut Editor, at: DVec2) {
    use_tool(ed, &mut *ToolKind::Select.create(), at);
}

fn hover(ed: &mut Editor, at: DVec2) -> Option<f64> {
    let mut tool = ToolKind::Select.create();
    tool.handle(Input::Hover(Pointer::new(at, 5.0)), ed);
    let t = ed.hovered_piece_dim(at)?;
    Some(round(t.value(ed).unwrap()))
}

fn round(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

/// The picked piece's dimension.
fn piece(ed: &Editor) -> Option<TempDim> {
    ed.temp_dims().into_iter().find(|t| t.face.is_some())
}

fn piece_value(ed: &Editor) -> Option<f64> {
    piece(ed).map(|t| round(t.value(ed).unwrap()))
}

/// What the dimensions a row added show, in order.
/// A curved wall: the upper half of a circle.
fn arc_wall(ed: &mut Editor, centre: DVec2, radius: f64) -> WallId {
    ed.doc.begin();
    let c = ed.doc.add_point(centre);
    let a = ed.doc.add_point(centre + v(radius, 0.0));
    let b = ed.doc.add_point(centre - v(radius, 0.0));
    let arc = ed.doc.add_arc(c, a, b).unwrap();
    ed.commit("Arc");
    let w = ed.walls_from_curves(&[arc]).unwrap()[0];
    ed.sync();
    w
}

/// One wall's row through every jamb on the side of `at`, with an overall `overall` further
/// out: what Along wall makes of one wall as it comes.
fn wall_row(ed: &Editor, w: WallId, at: DVec2, overall: Option<f64>) -> Vec<(Constraint, DVec2)> {
    let which = WallRows::default();
    assert!(which.openings && !which.faces);
    let step = overall.unwrap_or(0.0);
    let set = ed.wall_rows(&[(w, 0)], at, which, overall.is_some(), step);
    assert_eq!(set.left_out, LeftOut::default());
    set.dims
}

fn row(ed: &Editor) -> Vec<f64> {
    let dims = ed.doc.constraints().filter(|(_, c)| c.is_dimension());
    dims.map(|(id, _)| round(ed.dimension_value(id).unwrap()))
        .collect()
}

#[test]
fn each_piece_between_openings_shows_its_length_on_the_face_pointed_at() {
    let (mut ed, ..) = room();
    // Inside the room, corner to jamb to jamb to corner; outside, to the outer corners.
    for (y, want) in [
        (50.0, [950.0, 600.0, 550.0]),
        (-50.0, [1050.0, 600.0, 650.0]),
    ] {
        for (x, want) in [500.0, 2100.0, 3700.0].into_iter().zip(want) {
            assert_eq!(hover(&mut ed, v(x, y)), Some(want), "hover {x} {y}");
            click(&mut ed, v(x, y));
            assert_eq!(piece_value(&ed), Some(want), "pick {x} {y}");
            // (Shown as picked: not again under the pointer.)
            assert_eq!(hover(&mut ed, v(x, y)), None);
        }
    }
    // With one piece picked, the others still show under the pointer.
    assert_eq!(hover(&mut ed, v(500.0, 50.0)), Some(950.0));
    // The wall is still picked whole along that side, and shows its own length.
    assert_eq!(ed.picked_seg().map(|p| p.1), Some(0));
    let whole = ed.temp_dims()[0].value(&ed).unwrap();
    assert_eq!(round(whole), 3900.0);
    // A wall without openings has no pieces.
    assert_eq!(hover(&mut ed, v(3950.0, 1500.0)), None);
    click(&mut ed, v(3950.0, 1500.0));
    assert!(piece(&ed).is_none());
}

#[test]
fn typing_a_pieces_length_slides_the_opening_it_stops_at() {
    let (mut ed, _, [a, b]) = room();
    let start = |ed: &Editor, o| round(ed.opening_span(o).unwrap().0);
    click(&mut ed, v(500.0, -50.0));
    let t = piece(&ed).unwrap();
    ed.set_temp_dim(&t, 850.0).unwrap();
    assert_eq!((start(&ed, a), start(&ed, b)), (800.0, 2500.0));
    assert_eq!(piece_value(&ed), Some(850.0), "still picked");
    ed.undo();
    assert_eq!(start(&ed, a), 1000.0, "one step");
    // Between two openings, the one nearer the click.
    click(&mut ed, v(2000.0, 50.0));
    let t = piece(&ed).unwrap();
    assert!(matches!(t.moves, TempMove::Slide { opening, .. } if opening == a));
    ed.set_temp_dim(&t, 700.0).unwrap();
    assert_eq!((start(&ed, a), start(&ed, b)), (900.0, 2500.0));
    click(&mut ed, v(2400.0, 50.0));
    let t = piece(&ed).unwrap();
    assert!(matches!(t.moves, TempMove::Slide { opening, .. } if opening == b));
    ed.set_temp_dim(&t, 600.0).unwrap();
    assert_eq!((start(&ed, a), start(&ed, b)), (900.0, 2400.0));
    // Never past the next opening: refused, nothing moved.
    click(&mut ed, v(500.0, 50.0));
    let t = piece(&ed).unwrap();
    assert!(ed.set_temp_dim(&t, 3000.0).is_err());
    assert_eq!((start(&ed, a), start(&ed, b)), (900.0, 2400.0));
}

#[test]
fn a_piece_kept_measures_and_no_longer_shows() {
    let (mut ed, ..) = room();
    click(&mut ed, v(2100.0, -50.0));
    let t = piece(&ed).unwrap();
    assert!(t.can_keep(&ed));
    let (id, driven) = ed.keep_temp_dim(&t, 200.0).unwrap();
    assert!(driven);
    assert_eq!(
        round(ed.doc.constraint(id.unwrap()).unwrap().value().unwrap()),
        600.0
    );
    // On the face it was picked on: below the wall.
    assert!(ed.doc.placement(id.unwrap()).unwrap().y < 0.0);
    click(&mut ed, v(2100.0, -50.0));
    assert!(piece(&ed).is_none(), "a dimension shows it");
}

#[test]
fn a_wall_that_meets_the_face_splits_it_too() {
    let (mut ed, w, _) = room();
    // A partition up from the bottom wall, between the first opening and the corner.
    draw(&mut ed, &[(500.0, 0.0), (500.0, 1500.0)]);
    assert_eq!(hover(&mut ed, v(800.0, 50.0)), Some(450.0));
    assert_eq!(hover(&mut ed, v(800.0, -50.0)), Some(1050.0));
    // Corner to partition stops at no opening: it isn't one of the pieces that show.
    assert_eq!(hover(&mut ed, v(200.0, 50.0)), None);
    let values = |ed: &Editor, y: f64| -> Vec<f64> {
        let row = wall_row(ed, w, v(0.0, y), None);
        row.iter().map(|(c, _)| round(c.value().unwrap())).collect()
    };
    assert_eq!(
        values(&ed, 400.0),
        [400.0, 100.0, 450.0, 900.0, 600.0, 900.0, 550.0]
    );
    assert_eq!(values(&ed, -400.0), [1050.0, 900.0, 600.0, 900.0, 650.0]);
}

#[test]
fn wall_mode_dimensions_a_wall_through_every_jamb_in_one_step() {
    let (mut ed, ..) = room();
    ed.prefs.dim_mode = DimMode::Wall;
    ed.prefs.dim_overall = false;
    let mut tool = ToolKind::Dimension.create();
    // Off any wall: nothing is taken.
    use_tool(&mut ed, &mut *tool, v(2000.0, 1500.0));
    assert!(!tool.is_busy());
    let depth = ed.history.undo_depth();
    // Inside an opening is the wall too.
    use_tool(&mut ed, &mut *tool, v(1400.0, 0.0));
    assert!(tool.is_busy());
    // Again on the wall (a double-click): there is no side to place it on yet.
    let on = Pointer::new(v(1400.0, 0.0), 5.0);
    assert!(tool.pending_dimensions(&ed, Some(&on)).is_empty());
    use_tool(&mut ed, &mut *tool, on.raw);
    assert!(tool.is_busy() && row(&ed).is_empty());
    let below = Pointer::new(v(2000.0, -500.0), 5.0);
    assert_eq!(
        tool.pending_dimensions(&ed, Some(&below)).len(),
        5,
        "a preview"
    );
    assert_eq!(ed.history.undo_depth(), depth, "nothing placed yet");
    use_tool(&mut ed, &mut *tool, v(2000.0, -500.0));
    assert_eq!(row(&ed), [1050.0, 900.0, 600.0, 900.0, 650.0]);
    assert!(!tool.is_busy());
    // References, on one line where it was clicked, and picked to move together.
    let ids: Vec<_> = ed.doc.constraints().map(|(id, _)| id).collect();
    for id in &ids {
        assert!(ed.doc.is_driven(*id));
        let c = *ed.doc.constraint(*id).unwrap();
        let anchor = crate::labels::dimension_anchor(&ed.doc, &c).unwrap();
        let scale = ed.doc.draft_style().scale;
        let y = anchor.y + ed.doc.placement(*id).unwrap().y * scale;
        assert!((y + 500.0).abs() < 1e-6, "{y}");
    }
    let picked: Vec<_> = ids.into_iter().map(AnnotationRef::Dimension).collect();
    assert_eq!(ed.annotation_picks, picked);
    ed.undo();
    assert!(row(&ed).is_empty(), "one step");
    // Above it: the inside face, with the overall outside the row.
    ed.prefs.dim_overall = true;
    use_tool(&mut ed, &mut *tool, v(300.0, 0.0));
    use_tool(&mut ed, &mut *tool, v(300.0, 400.0));
    assert_eq!(row(&ed), [950.0, 900.0, 600.0, 900.0, 550.0, 3900.0]);
    let ids: Vec<_> = ed.doc.constraints().map(|(id, _)| id).collect();
    let y = |k: usize| ed.doc.placement(ids[k]).unwrap().y;
    assert!(y(5) > y(0));
}

#[test]
fn a_row_follows_the_openings_and_the_wall() {
    let (mut ed, w, [a, _]) = room();
    let dims = wall_row(&ed, w, v(0.0, -500.0), None);
    ed.add_wall_row(&dims).unwrap();
    ed.slide_opening_typed(a, 700.0).unwrap();
    assert_eq!(row(&ed), [750.0, 900.0, 900.0, 900.0, 650.0]);
    // Thicker: the outer corners are further out.
    ed.set_wall_thickness(&[w], "200 mm").unwrap();
    assert_eq!(row(&ed), [800.0, 900.0, 900.0, 900.0, 700.0]);
}

#[test]
fn a_slanted_wall_is_dimensioned_along_itself_and_a_curved_one_not() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 900.0;
    let w = draw(&mut ed, &[(0.0, 0.0), (3000.0, 4000.0)]);
    ed.place_opening(w, 0, 1000.0).unwrap();
    let dims = wall_row(&ed, w, v(2000.0, 0.0), Some(100.0));
    let is_along = |c: &Constraint| matches!(c, Constraint::Distance { .. });
    assert!(dims.iter().all(|(c, _)| is_along(c)));
    ed.add_wall_row(&dims).unwrap();
    assert_eq!(row(&ed), [1000.0, 900.0, 3100.0, 5000.0]);
    // The segment under the pointer, not the wall's box.
    assert_eq!(ed.wall_seg_at(v(1500.0, 2000.0), 5.0), Some((w, 0)));
    assert_eq!(ed.wall_seg_at(v(2500.0, 1000.0), 5.0), None);
}

/// Two walls in line, end to end, from 0 to 2000 and on to 5000, an opening 900 wide in
/// each: from 500 in the first and from 1000 in the second.
fn two_in_line() -> (Editor, [WallId; 2]) {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 900.0;
    let a = draw(&mut ed, &[(0.0, 0.0), (2000.0, 0.0)]);
    let b = draw(&mut ed, &[(2000.0, 0.0), (5000.0, 0.0)]);
    assert_ne!(a, b);
    ed.place_opening(a, 0, 500.0).unwrap();
    ed.place_opening(b, 0, 1000.0).unwrap();
    (ed, [a, b])
}

/// Every row on.
const ALL: WallRows = WallRows {
    openings: true,
    faces: true,
};

/// What a set of rows reads, and how far down each label's line is.
fn read(ed: &Editor, set: &super::WallRowSet) -> Vec<(f64, f64)> {
    let dims = set.dims.iter().map(|(c, offset)| {
        let anchor = crate::labels::dimension_anchor(&ed.doc, c).unwrap();
        let value = drift_solver::measure(&ed.doc, c).unwrap();
        assert!((value - c.value().unwrap()).abs() < 1e-6, "{c:?}");
        (round(value), round(-(anchor + *offset).y))
    });
    dims.collect()
}

#[test]
fn three_rows_along_two_walls_in_line_share_their_end_stations() {
    let (mut ed, [a, b]) = two_in_line();
    let segs = [(a, 0), (b, 0)];
    let at = v(100.0, -500.0);
    let set = ed.wall_rows(&segs, at, ALL, true, 100.0);
    assert_eq!((set.rows, set.left_out.total()), (3, 0));
    // Every jamb, with the station the walls share once; then the walls; then the overall.
    let jambs = [500.0, 900.0, 600.0, 1000.0, 900.0, 1100.0].map(|x| (x, 500.0));
    let faces = [(2000.0, 600.0), (3000.0, 600.0)];
    let want = [&jambs[..], &faces[..], &[(5000.0, 700.0)]].concat();
    assert_eq!(read(&ed, &set), want);
    // Each row shares its ends with the next, the two walls' rows the corner between them.
    let ends = |c: &Constraint| match *c {
        Constraint::Distance { a, b, .. } => [a, b],
        _ => panic!("{c:?}"),
    };
    let c: Vec<_> = set.dims.iter().map(|(c, _)| ends(c)).collect();
    assert_eq!(c[2][1], c[3][0]);
    assert_eq!((c[6][0], c[6][1], c[7][1]), (c[0][0], c[2][1], c[5][1]));
    assert_eq!(c[8], [c[0][0], c[5][1]]);
    // Whichever is first, and picked twice.
    let back = ed.wall_rows(&[(b, 0), (a, 0), (b, 0)], at, ALL, true, 100.0);
    assert_eq!(back.left_out.total(), 0);
    assert_eq!(read(&ed, &back), want);
    // Only the rows asked for, the first in line with the click.
    let faces_only = WallRows {
        openings: false,
        faces: true,
    };
    let set = ed.wall_rows(&segs, at, faces_only, true, 100.0);
    assert_eq!(
        read(&ed, &set),
        [(2000.0, 500.0), (3000.0, 500.0), (5000.0, 600.0)]
    );
    let none = WallRows {
        openings: false,
        faces: false,
    };
    assert_eq!(ed.wall_rows(&segs, at, none, false, 100.0).rows, 0);
    assert_eq!(
        read(&ed, &ed.wall_rows(&segs, at, none, true, 100.0)),
        [(5000.0, 500.0)]
    );
    // A wall across them isn't in the rows, and is counted.
    let across = draw(&mut ed, &[(6000.0, 500.0), (6000.0, 2000.0)]);
    let set = ed.wall_rows(&[(a, 0), (across, 0), (b, 0)], at, ALL, true, 100.0);
    assert_eq!((set.rows, set.left_out.across), (3, 1));
    assert_eq!(set.left_out.total(), 1);
    assert_eq!(read(&ed, &set), want);
    // In the model they are one undo step.
    let depth = ed.history.undo_depth();
    ed.add_wall_row(&set.dims).unwrap();
    assert_eq!(ed.history.undo_depth(), depth + 1);
    assert_eq!(row(&ed).len(), 9);
    ed.undo();
    assert!(row(&ed).is_empty());
}

#[test]
fn a_row_that_would_repeat_the_one_before_is_left_out() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = draw(&mut ed, &[(0.0, 0.0), (2000.0, 0.0)]);
    let at = v(0.0, 400.0);
    // No openings: the walls' row is the jambs' row, and one wall's is its overall.
    let set = ed.wall_rows(&[(a, 0)], at, ALL, true, 100.0);
    assert_eq!((set.rows, set.dims.len()), (1, 1));
    let b = draw(&mut ed, &[(2500.0, 0.0), (4000.0, 0.0)]);
    let set = ed.wall_rows(&[(a, 0), (b, 0)], at, ALL, true, 100.0);
    assert_eq!(set.rows, 2);
    // (Across the gap between them too.)
    let values: Vec<f64> = read(&ed, &set).iter().map(|r| r.0).collect();
    assert_eq!(values, [2000.0, 500.0, 1500.0, 4000.0]);
}

#[test]
fn walls_of_other_thicknesses_share_a_level_row_and_not_a_slanted_one() {
    let (mut ed, [a, b]) = two_in_line();
    ed.set_wall_thickness(&[b], "300 mm").unwrap();
    let segs = [(a, 0), (b, 0)];
    let set = ed.wall_rows(&segs, v(100.0, -500.0), ALL, true, 100.0);
    assert_eq!((set.rows, set.left_out.total()), (3, 0));
    let values: Vec<f64> = read(&ed, &set).iter().map(|r| r.0).collect();
    assert_eq!(values[6..], [2000.0, 3000.0, 5000.0]);
    // Between the faces, which are not in line, the dimensions are horizontal ones; and
    // each row's labels are still on one line.
    let level = |c: &Constraint| matches!(c, Constraint::HorizontalDistance { .. });
    assert!(set.dims.iter().any(|(c, _)| level(c)));
    assert!(read(&ed, &set)[..6].iter().all(|r| r.1 == 500.0));
    // A wall beside them, parallel, is in a level row too.
    let beside = draw(&mut ed, &[(5500.0, 1000.0), (7000.0, 1000.0)]);
    let with = [(a, 0), (b, 0), (beside, 0)];
    let set = ed.wall_rows(&with, v(100.0, -500.0), ALL, true, 100.0);
    assert_eq!(set.left_out.total(), 0);
    assert_eq!(read(&ed, &set).last(), Some(&(7000.0, 700.0)));
    // Level only as nearly as walls are solved or brought in, they are level still.
    let mut tilted = Editor::default();
    tilted.prefs.auto_relations = false;
    tilted.prefs.wall_thickness = T;
    let a = draw(&mut tilted, &[(0.0, 0.0), (2000.0, 2e-5)]);
    let b = draw(&mut tilted, &[(2000.0, 2e-5), (5000.0, 5e-5)]);
    tilted.set_wall_thickness(&[b], "300 mm").unwrap();
    let set = tilted.wall_rows(&[(a, 0), (b, 0)], v(100.0, -500.0), ALL, true, 100.0);
    assert_eq!(set.left_out.total(), 0);
    assert!(set.dims.iter().any(|(c, _)| level(c)));

    // On a slant only walls whose faces are in line measure true.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    let a = draw(&mut ed, &[(0.0, 0.0), (3000.0, 4000.0)]);
    let b = draw(&mut ed, &[(3600.0, 4800.0), (6000.0, 8000.0)]);
    let at = v(4000.0, 0.0);
    let set = ed.wall_rows(&[(a, 0), (b, 0)], at, ALL, true, 100.0);
    assert_eq!((set.rows, set.left_out.total()), (2, 0));
    let along = |c: &Constraint| matches!(c, Constraint::Distance { .. });
    assert!(set.dims.iter().all(|(c, _)| along(c)));
    let values: Vec<f64> = (set.dims.iter())
        .map(|(c, _)| round(drift_solver::measure(&ed.doc, c).unwrap()))
        .collect();
    assert_eq!(values, [5000.0, 1000.0, 4000.0, 10000.0]);
    ed.set_wall_thickness(&[b], "300 mm").unwrap();
    let set = ed.wall_rows(&[(a, 0), (b, 0)], at, ALL, true, 100.0);
    assert_eq!((set.rows, set.dims.len()), (1, 1));
    let off_line = LeftOut {
        off_line: 1,
        ..LeftOut::default()
    };
    assert_eq!(set.left_out, off_line);
    let why = set.left_out.describe().unwrap();
    assert_eq!(
        why,
        "left out 1 wall segment: 1 with a face out of line on a slanted row"
    );
}

#[test]
fn a_wall_alongside_the_row_is_left_out_of_it_and_each_reason_is_counted() {
    // A room 4000 by 3000 drawn as one wall, an opening in the south side and the north.
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = T;
    ed.prefs.opening.width = 900.0;
    ed.prefs.opening.leaf = 900.0;
    let pts = [
        (0.0, 0.0),
        (4000.0, 0.0),
        (4000.0, 3000.0),
        (0.0, 3000.0),
        (0.0, 0.0),
    ];
    let w = draw(&mut ed, &pts);
    ed.place_opening(w, 0, 1000.0).unwrap();
    ed.place_opening(w, 2, 500.0).unwrap();
    let at = v(100.0, -500.0);
    let alone = ed.wall_rows(&[(w, 0)], at, ALL, true, 100.0);
    assert_eq!(alone.left_out.total(), 0);
    // All four sides: the row is the south side's, with none of the north side's jambs.
    let all: Vec<_> = (0..4).map(|seg| (w, seg)).collect();
    let set = ed.wall_rows(&all, at, ALL, true, 100.0);
    assert_eq!(set.dims, alone.dims);
    let want = LeftOut {
        across: 2,
        beside: 1,
        ..LeftOut::default()
    };
    assert_eq!(set.left_out, want);
    assert_eq!(
        set.left_out.describe().unwrap(),
        "left out 3 wall segments: 2 not parallel to the first, 1 alongside another, off its \
         line"
    );
    assert_eq!(alone.left_out.describe(), None);
    // A wall that goes on from the row past a step is in it still, lapping it by no more
    // than a thickness; so is one further off, clear of it.
    let stepped = draw(&mut ed, &[(4000.0, -600.0), (6000.0, -600.0)]);
    let set = ed.wall_rows(&[(w, 0), (stepped, 0)], at, ALL, true, 100.0);
    assert_eq!(set.left_out.total(), 0);
    let last = set.dims.last().unwrap().0;
    assert!(matches!(last, Constraint::HorizontalDistance { .. }));
    assert_eq!(round(last.value().unwrap()), 6050.0);
    // Curved, a segment is counted as that; and one that is gone is not counted at all.
    let curved = arc_wall(&mut ed, v(10000.0, 0.0), 2000.0);
    assert!(!ed.is_straight_seg(curved, 0));
    let set = ed.wall_rows(&[(w, 0), (curved, 0), (w, 9)], at, ALL, true, 100.0);
    assert_eq!(set.dims, alone.dims);
    let want = LeftOut {
        curved: 1,
        ..LeftOut::default()
    };
    assert_eq!(set.left_out, want);
}

#[test]
fn along_wall_takes_more_walls_by_shift_click_and_those_picked_first() {
    let (mut ed, [a, b]) = two_in_line();
    ed.prefs.dim_mode = DimMode::Wall;
    ed.prefs.dim_wall_rows = ALL;
    ed.prefs.dim_overall = true;
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let shift_click = |ed: &mut Editor, tool: &mut dyn Tool, at: DVec2| {
        let p = Pointer::new(at, 5.0);
        tool.handle(Input::Hover(p), ed);
        tool.handle(Input::Click(p, shift), ed);
    };
    let mut tool = ToolKind::Dimension.create();
    let depth = ed.history.undo_depth();
    use_tool(&mut ed, &mut *tool, v(300.0, 0.0));
    shift_click(&mut ed, &mut *tool, v(3000.0, 0.0));
    let curves = [a, b].map(|w| ed.seg_curve(w, 0).unwrap());
    assert_eq!(ed.highlight, curves.into());
    // Shift+click on one taken lets it go, and again takes it back.
    shift_click(&mut ed, &mut *tool, v(3000.0, 0.0));
    assert_eq!(ed.highlight, [curves[0]].into());
    shift_click(&mut ed, &mut *tool, v(3000.0, 0.0));
    let below = Pointer::new(v(2000.0, -500.0), 5.0);
    assert_eq!(tool.pending_dimensions(&ed, Some(&below)).len(), 9);
    // On either of them there is no side yet.
    let on = Pointer::new(v(3000.0, 0.0), 5.0);
    assert!(tool.pending_dimensions(&ed, Some(&on)).is_empty());
    use_tool(&mut ed, &mut *tool, on.raw);
    assert_eq!(ed.history.undo_depth(), depth, "nothing placed yet");
    use_tool(&mut ed, &mut *tool, below.raw);
    let want = [
        500.0, 900.0, 600.0, 1000.0, 900.0, 1100.0, 2000.0, 3000.0, 5000.0,
    ];
    assert_eq!(row(&ed), want);
    assert_eq!(ed.history.undo_depth(), depth + 1, "one step");
    assert_eq!(ed.annotation_picks.len(), 9);
    assert!(!tool.is_busy() && ed.highlight.is_empty());
    assert_eq!(ed.out.notice, None);
    ed.undo();
    assert!(row(&ed).is_empty());
    assert_eq!(ed.history.undo_depth(), depth);

    // Walls picked before the tool is taken up are taken with it: one click places.
    click(&mut ed, v(300.0, 20.0));
    let mut select = ToolKind::Select.create();
    shift_click(&mut ed, &mut *select, v(2500.0, 20.0));
    assert_eq!(ed.selected_walls(), [a, b].into());
    let mut tool = ToolKind::Dimension.create();
    tool.handle(Input::Hover(below), &mut ed);
    assert!(tool.is_busy());
    assert_eq!(tool.pending_dimensions(&ed, Some(&below)).len(), 9);
    use_tool(&mut ed, &mut *tool, below.raw);
    assert_eq!(row(&ed), want);
    assert_eq!(ed.history.undo_depth(), depth + 1);
    // Once: the next click beside them starts afresh.
    use_tool(&mut ed, &mut *tool, below.raw);
    assert_eq!(row(&ed).len(), 9);
    ed.undo();
    // One wall picked alone is not taken: the click says which wall, as it always did.
    click(&mut ed, v(300.0, 20.0));
    let mut tool = ToolKind::Dimension.create();
    tool.handle(Input::Hover(below), &mut ed);
    assert!(!tool.is_busy());
    use_tool(&mut ed, &mut *tool, v(2500.0, 0.0));
    assert_eq!(ed.highlight, [curves[1]].into());
    assert!(tool.hint().contains("beside the wall to place its row"));
    use_tool(&mut ed, &mut *tool, below.raw);
    assert_eq!(row(&ed), [1000.0, 900.0, 1100.0, 3000.0]);
    ed.undo();
    // A click on a wall, one of those found picked or not, takes it alone in their place:
    // walls left picked by something earlier don't get rows the user didn't ask for.
    for (at, k) in [(300.0, 0), (2500.0, 1)] {
        click(&mut ed, v(300.0, 20.0));
        shift_click(&mut ed, &mut *select, v(2500.0, 20.0));
        let mut tool = ToolKind::Dimension.create();
        tool.handle(Input::Hover(below), &mut ed);
        assert!(tool.is_busy());
        assert!(tool.hint().contains("that were picked"), "{}", tool.hint());
        use_tool(&mut ed, &mut *tool, v(at, 0.0));
        assert_eq!(ed.highlight, [curves[k]].into());
        assert_eq!(ed.history.undo_depth(), depth, "taken, nothing placed");
        use_tool(&mut ed, &mut *tool, below.raw);
        assert_eq!(row(&ed).len(), 4, "that wall's rows only");
        ed.undo();
    }
    // A curved wall picked with them is left out, and the status bar says so.
    let curved = arc_wall(&mut ed, v(10000.0, 0.0), 2000.0);
    let depth = ed.history.undo_depth();
    click(&mut ed, v(300.0, 20.0));
    shift_click(&mut ed, &mut *select, v(2500.0, 20.0));
    shift_click(&mut ed, &mut *select, v(10000.0, 2000.0));
    assert_eq!(ed.selected_walls(), [a, b, curved].into());
    let mut tool = ToolKind::Dimension.create();
    tool.handle(Input::Hover(below), &mut ed);
    assert_eq!(
        ed.highlight,
        curves.into(),
        "the straight ones show as taken"
    );
    // Shift+click on it, or off every wall, takes nothing more and places nothing.
    for at in [v(10000.0, 2000.0), v(2000.0, -500.0)] {
        shift_click(&mut ed, &mut *tool, at);
        assert!(tool.is_busy() && row(&ed).is_empty());
        assert_eq!(ed.history.undo_depth(), depth);
        assert_eq!(ed.highlight, curves.into());
        let notice = ed.out.notice.take().unwrap();
        assert!(notice.contains("no straight wall there"), "{notice}");
    }
    use_tool(&mut ed, &mut *tool, below.raw);
    assert_eq!(row(&ed), want);
    assert_eq!(
        ed.out.notice.take().unwrap(),
        "Dimension: left out 1 wall segment: 1 curved"
    );
    ed.undo();
    click(&mut ed, v(300.0, 20.0));
    let mut tool = ToolKind::Dimension.create();

    // With no row ticked nothing is placed, and the walls stay taken.
    ed.prefs.dim_wall_rows = WallRows {
        openings: false,
        faces: false,
    };
    ed.prefs.dim_overall = false;
    use_tool(&mut ed, &mut *tool, v(300.0, 0.0));
    use_tool(&mut ed, &mut *tool, below.raw);
    assert!(tool.is_busy() && row(&ed).is_empty());
    assert!(ed.out.notice.take().is_some_and(|n| n.contains("tick")));
    // A wall across the first is left out, and the status bar says so.
    ed.prefs.dim_wall_rows = ALL;
    let across = draw(&mut ed, &[(6000.0, 500.0), (6000.0, 2000.0)]);
    let depth = ed.history.undo_depth();
    shift_click(&mut ed, &mut *tool, v(6000.0, 1000.0));
    assert!(ed.highlight.contains(&ed.seg_curve(across, 0).unwrap()));
    use_tool(&mut ed, &mut *tool, below.raw);
    assert_eq!(row(&ed), [500.0, 900.0, 600.0, 2000.0]);
    assert_eq!(ed.history.undo_depth(), depth + 1);
    let notice = ed.out.notice.take().unwrap();
    assert_eq!(
        notice,
        "Dimension: left out 1 wall segment: 1 not parallel to the first"
    );
}
