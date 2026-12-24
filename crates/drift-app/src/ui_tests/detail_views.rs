//! Detail views called out on a sheet: placing one, and its callout following it.

use drift_core::ViewId;

use super::*;
use crate::sheet_notes::tests::{Plan, plan};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The plan's sheet: a 1000 mm line in a 1:10 view, from (150, 150) to (250, 150) on paper.
fn on_sheet() -> Option<(Harness<'static, DriftApp>, Plan)> {
    let mut h = harness()?;
    let p = plan();
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    Some((h, p))
}

fn on_paper(h: &Harness<'_, DriftApp>, p: DVec2) -> Pos2 {
    h.state()
        .paper_map(h.state().drawing.view.canvas_rect)
        .to_screen(p)
}

fn click(h: &mut Harness<'_, DriftApp>, p: DVec2) {
    let at = on_paper(h, p);
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

fn drag(h: &mut Harness<'_, DriftApp>, from: DVec2, to: DVec2) {
    let (from, to) = (on_paper(h, from), on_paper(h, to));
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.run();
    }
    button(h, to, false);
    h.run();
}

fn details(h: &Harness<'_, DriftApp>) -> Vec<(ViewId, drift_core::View)> {
    let doc = &h.state().drawing.editor.doc;
    doc.views()
        .filter(|(_, v)| v.detail.is_some())
        .map(|(id, v)| (id, v.clone()))
        .collect()
}

/// Detail A at the line's end (250, 150), 10 mm round it, placed at (330, 60).
fn detail(h: &mut Harness<'_, DriftApp>) -> ViewId {
    h.get_by_label("Detail view").click();
    h.run();
    click(h, V(250.4, 150.3));
    click(h, V(260.0, 150.0));
    click(h, V(330.0, 60.0));
    let made = details(h);
    assert_eq!(made.len(), 1, "{made:?}");
    made[0].0
}

#[test]
fn a_detail_is_called_out_and_placed_in_one_step() {
    let Some((mut h, p)) = on_sheet() else { return };
    let depth = h.state().drawing.editor.history.undo_depth();
    let id = detail(&mut h);
    let doc = &h.state().drawing.editor.doc;
    let v = doc.view(id).unwrap().clone();
    // Its middle snapped to the line's end; twice the parent's scale.
    assert!(v.center.distance(V(1000.0, 0.0)) < 1e-6, "{v:?}");
    assert!(
        (v.size.x - 200.0).abs() < 6.0 && v.size.x == v.size.y,
        "{v:?}"
    );
    assert_eq!((v.scale, v.name.as_str()), (5.0, "Detail A"));
    let d = v.detail.as_ref().unwrap();
    assert_eq!((d.parent, d.label.as_str()), (Some(p.view), "A"));
    let sheet = doc.sheet(p.sheet).unwrap();
    assert_eq!(sheet.viewports.len(), 2);
    assert!(sheet.viewports[1].at.distance(V(330.0, 60.0)) < 1.0);
    let parent = &doc.placed_views(sheet)[0];
    assert_eq!(doc.detail_callouts(sheet, parent).len(), 1);
    assert_eq!(h.state().drawing.picked_view, Some(id));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    h.state_mut().drawing.editor.undo();
    h.run();
    assert!(details(&h).is_empty());
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet(p.sheet).unwrap().viewports.len(), 1);
}

#[test]
fn a_detail_can_be_dragged_out_and_escape_gives_it_up() {
    let Some((mut h, p)) = on_sheet() else { return };
    let sheet = p.sheet;
    h.state_mut().start_detail(sheet);
    h.run();
    drag(&mut h, V(200.0, 130.0), V(215.0, 130.0));
    assert!(details(&h).is_empty(), "not placed yet");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.detail_draft.is_none());
    h.state_mut().start_detail(sheet);
    h.run();
    drag(&mut h, V(200.0, 130.0), V(215.0, 130.0));
    click(&mut h, V(330.0, 60.0));
    let made = details(&h);
    assert_eq!(made.len(), 1);
    assert!((made[0].1.size.x - 300.0).abs() < 8.0, "{made:?}");
}

#[test]
fn dragging_a_callout_moves_and_resizes_its_detail() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = detail(&mut h);
    let before = h.state().drawing.editor.doc.view(id).unwrap().clone();
    let port = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .doc
            .sheet(p.sheet)
            .unwrap()
            .viewports[1]
            .at
    };
    let at = port(&h);
    let r = before.size.x / 2.0 / 10.0;
    // Its edge: bigger, about the same middle, in the same place on the paper.
    drag(&mut h, V(250.0, 150.0 - r), V(250.0, 150.0 - r - 5.0));
    let big = h.state().drawing.editor.doc.view(id).unwrap().clone();
    assert!((big.size.x - before.size.x - 100.0).abs() < 8.0, "{big:?}");
    assert_eq!((big.center, port(&h)), (before.center, at));
    // Its middle.
    drag(&mut h, V(250.0, 150.0), V(230.0, 140.0));
    let moved = h.state().drawing.editor.doc.view(id).unwrap().clone();
    let by = moved.center - big.center;
    assert!(by.distance(V(-200.0, -100.0)) < 8.0, "{by:?}");
    assert_eq!(moved.size, big.size);
    // The parent stayed put.
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    assert_eq!(sheet.viewports[0].at, V(200.0, 150.0));
    // Off the sheet, the callout goes with it; its parent deleted, the detail stays.
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut off = sheet.clone();
    off.viewports.truncate(1);
    doc.begin();
    doc.set_sheet(p.sheet, off);
    let parent = &doc.placed_views(&sheet)[0];
    assert!(doc.detail_callouts(&sheet, parent).is_empty());
    doc.set_sheet(p.sheet, sheet);
    doc.remove_view(p.view);
    assert_eq!(doc.view(id).unwrap().detail.as_ref().unwrap().parent, None);
    doc.rollback();
}

#[test]
fn a_detail_prints_round_with_its_circle_on_the_parent() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = detail(&mut h);
    let painter = egui::Painter::new(
        h.ctx.clone(),
        egui::LayerId::background(),
        h.state().drawing.view.canvas_rect,
    );
    let size = h.state().drawing.editor.doc.view(id).unwrap().size.x;
    let sheet = h.state().drawing.editor.doc.sheet(p.sheet).unwrap().clone();
    let views = h.state().drawing.editor.doc.placed_views(&sheet);
    let patterns = drift_edit::fills::PatternLibrary::default();
    let d = crate::output::sheet_drawing(
        &mut h.state_mut().drawing.editor,
        &patterns,
        &painter,
        &sheet,
        &views,
        (1, 1),
    );
    use drift_draft::page::Prim;
    let circles: Vec<(DVec2, f64)> = d
        .items
        .iter()
        .filter_map(|i| match i.prim {
            Prim::Circle { center, radius } => Some((center, radius)),
            _ => None,
        })
        .collect();
    let has = |at: DVec2, r: f64| {
        circles
            .iter()
            .any(|(c, q)| c.distance(at) < 1.0 && (q - r).abs() < 1e-6)
    };
    assert!(
        has(V(250.0, 150.0), size / 20.0),
        "on the parent: {circles:?}"
    );
    assert!(
        has(V(330.0, 60.0), size / 10.0),
        "round the detail: {circles:?}"
    );
    assert!(
        d.items
            .iter()
            .any(|i| matches!(&i.prim, Prim::Fill { rings, mask: true, .. } if rings.len() == 2)),
        "its corners are covered"
    );
    assert!(
        d.items
            .iter()
            .any(|i| matches!(&i.prim, Prim::Text { text, .. } if text == "A")),
    );
}

#[test]
fn a_rectangular_detail_is_drawn_resized_by_a_side_and_made_round() {
    use drift_core::DetailShape;
    let Some((mut h, p)) = on_sheet() else { return };
    let sheet = p.sheet;
    h.state_mut().start_detail(sheet);
    h.run();
    // Shift+V again switches the shape, and back.
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::V);
    h.run();
    assert_eq!(h.state().drawing.view.detail_shape, DetailShape::Rectangle);
    // (The Inspector's, not the rail's Circle tool.)
    assert_eq!(h.query_all_by_label("Circle").count(), 2);
    drag(&mut h, V(190.0, 140.0), V(230.0, 160.0));
    click(&mut h, V(330.0, 60.0));
    let (id, v) = details(&h).remove(0);
    let shape = v.detail.as_ref().unwrap().shape;
    assert_eq!(shape, DetailShape::Rectangle);
    assert!(v.size.distance(V(400.0, 200.0)) < 12.0, "{v:?}");
    // Its right side on the parent.
    drag(&mut h, V(230.0, 150.0), V(240.0, 150.0));
    let wide = h.state().drawing.editor.doc.view(id).unwrap().clone();
    assert!((wide.size.x - v.size.x - 100.0).abs() < 12.0, "{wide:?}");
    assert_eq!(wide.size.y, v.size.y);
    assert!((wide.crop().min.x - v.crop().min.x).abs() < 1e-6);
    // Round, from the Inspector: as wide as it was long.
    let canvas = h.state().drawing.view.canvas_rect;
    h.query_all_by_label("Circle")
        .find(|n| n.rect().left() > canvas.right())
        .expect("the Inspector's Circle")
        .click();
    h.run();
    let round = h.state().drawing.editor.doc.view(id).unwrap().clone();
    assert!(round.is_round());
    assert!((round.size.x - wide.size.x).abs() < 1e-6 && round.size.x == round.size.y);
}

#[test]
fn a_round_details_diameter_is_typed_in_the_inspector() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = detail(&mut h);
    // Picked on its sheet, with the Inspector showing it.
    let app = h.state_mut();
    let doc = &app.drawing.editor.doc;
    let views = doc.placed_views(doc.sheet(p.sheet).expect("the sheet"));
    let index = views.iter().position(|v| v.id == id).expect("placed");
    app.pick_views(p.sheet, &views, [index].into(), index);
    app.show_panel(Panel::Inspector);
    h.run();
    h.run();
    let was = views[index].clone();
    assert!(was.is_round());
    let before = h.state().drawing.editor.history.undo_depth();
    // In the model's units: 150 mm across, round still, about the same middle.
    super::sheet_align::type_on_row(&mut h, "Diameter", "150");
    let doc = &h.state().drawing.editor.doc;
    let now = doc.placed_views(doc.sheet(p.sheet).unwrap())[index].clone();
    assert!(now.is_round());
    assert!(
        (now.frame.size * now.scale - V(150.0, 150.0)).length() < 1e-9,
        "{now:?}"
    );
    assert_eq!((now.frame.at, now.center), (was.frame.at, was.center));
    let history = &h.state().drawing.editor.history;
    assert_eq!(history.undo_depth(), before + 1);
    assert_eq!(history.undo_label(), Some("Resize view"));
}

/// Each step of a detail view being drawn is what the status bar says, in place of the
/// line about dragging views.
#[test]
fn the_status_bar_gives_each_step_of_a_detail_view() {
    let Some((mut h, _)) = on_sheet() else { return };
    let resting = "Drag a view to move it";
    assert!(h.query_by_label_contains(resting).is_some());
    h.get_by_label("Detail view").click();
    h.run();
    h.run();
    let says = |h: &Harness<'_, DriftApp>, step: &str| {
        assert!(h.query_by_label_contains(step).is_some(), "{step}");
        assert!(h.query_by_label_contains(resting).is_none(), "{step}");
    };
    says(
        &h,
        "Detail view: click the middle of the detail inside a view",
    );
    click(&mut h, V(250.4, 150.3));
    h.run();
    says(&h, "Click how far out the detail reaches · Esc cancels");
    click(&mut h, V(260.0, 150.0));
    h.run();
    says(&h, "Click where the detail goes · Esc cancels");
    click(&mut h, V(330.0, 60.0));
    h.run();
    assert_eq!(details(&h).len(), 1);
    assert_eq!(h.state().sheet_step_hint(), None);
    assert!(h.query_by_label_contains(resting).is_some());
    // A rectangle's steps are its own.
    h.state_mut()
        .set_detail_shape(drift_core::DetailShape::Rectangle);
    h.get_by_label("Detail view").click();
    h.run();
    h.run();
    says(
        &h,
        "Detail view: click a corner of the detail inside a view",
    );
    click(&mut h, V(250.4, 150.3));
    h.run();
    says(&h, "Click the opposite corner · Esc cancels");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.query_by_label_contains(resting).is_some());
}

#[test]
fn a_callout_under_a_moved_title_is_still_what_a_drag_takes() {
    let Some((mut h, p)) = on_sheet() else { return };
    let id = detail(&mut h);
    // The plan's title, put over the lower edge of the callout.
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut sheet = ed.doc.sheet(p.sheet).unwrap().clone();
        sheet.viewports[0].title = true;
        sheet.viewports[0].caption.offset = V(140.0, 50.0);
        ed.doc.begin();
        ed.doc.set_sheet(p.sheet, sheet);
        ed.commit("Title");
    }
    h.run();
    let before = h.state().drawing.editor.doc.view(id).unwrap().clone();
    let edge = V(250.0, 150.0 - before.size.x / 2.0 / 10.0);
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(p.sheet).unwrap();
    let title = drift_draft::sheet::view_title_bounds(sheet, &doc.placed_views(sheet), 0).unwrap();
    assert!(
        edge.cmpge(title.min).all() && edge.cmple(title.max).all(),
        "{title:?}"
    );
    drag(&mut h, edge, edge - V(0.0, 5.0));
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.view(id).unwrap().size.x > before.size.x + 80.0);
    let now = doc.sheet(p.sheet).unwrap().viewports[0].caption.offset;
    assert_eq!(now, V(140.0, 50.0), "the title stays");
}
