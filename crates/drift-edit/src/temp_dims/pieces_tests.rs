//! Walls read as split by their openings (#777).

use drift_core::{AnnotationRef, Constraint, DVec2, OpeningId, WallId};

use super::{TempDim, TempMove};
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
        let row = ed.wall_row(w, 0, v(0.0, y), None);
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
    let dims = ed.wall_row(w, 0, v(0.0, -500.0), None);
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
    let dims = ed.wall_row(w, 0, v(2000.0, 0.0), Some(100.0));
    let is_along = |c: &Constraint| matches!(c, Constraint::Distance { .. });
    assert!(dims.iter().all(|(c, _)| is_along(c)));
    ed.add_wall_row(&dims).unwrap();
    assert_eq!(row(&ed), [1000.0, 900.0, 3100.0, 5000.0]);
    // The segment under the pointer, not the wall's box.
    assert_eq!(ed.wall_seg_at(v(1500.0, 2000.0), 5.0), Some((w, 0)));
    assert_eq!(ed.wall_seg_at(v(2500.0, 1000.0), 5.0), None);
}
