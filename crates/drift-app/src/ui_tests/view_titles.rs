//! A placed view's title on its sheet: dragged on its own, typed, and set up in the Inspector.

use drift_core::{Caption, PlacedView};
use drift_draft::sheet::view_title_bounds;

use super::sheet_annotations::{V, click, depth, drag, on_paper, on_sheet};
use super::*;
use crate::sheet_notes::tests::Plan;

/// The plan on its sheet, its view titled and set up as `set`.
fn titled(set: Caption) -> Option<(Harness<'static, DriftApp>, Plan)> {
    let (mut h, p) = on_sheet()?;
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut sheet = doc.sheet(p.sheet).unwrap().clone();
    sheet.viewports[0].title = true;
    sheet.viewports[0].caption = set;
    doc.begin();
    doc.set_sheet(p.sheet, sheet);
    h.state_mut().drawing.editor.commit("Title");
    h.run();
    h.run();
    Some((h, p))
}

fn view(h: &Harness<'_, DriftApp>, p: &Plan) -> PlacedView {
    placed(h, p.sheet).remove(0)
}

/// A place on the title clear of its words: just under its rule, at its far end.
fn on_title(h: &Harness<'_, DriftApp>, p: &Plan) -> Pos2 {
    let doc = &h.state().drawing.editor.doc;
    let sheet = doc.sheet(p.sheet).unwrap();
    let b = view_title_bounds(sheet, &doc.placed_views(sheet), 0).expect("a title");
    on_paper(h, V(b.max.x - 1.0, b.max.y - 2.0))
}

#[test]
fn dragging_a_view_title_moves_it_and_the_frame_stays() {
    let Some((mut h, p)) = titled(Caption::default()) else {
        return;
    };
    let (was, steps) = (view(&h, &p), depth(&h));
    let zoom = h.state().drawing.view.preview.zoom;
    let from = on_title(&h, &p);
    let by = egui::vec2(30.0, 14.0) * zoom;
    drag(&mut h, from, from + by);
    let now = view(&h, &p);
    assert_eq!(now.frame, was.frame, "the frame stays");
    assert_eq!(depth(&h), steps + 1, "one undo step");
    assert!(
        now.caption.offset.distance(V(30.0, -14.0)) < 0.5,
        "{:?}",
        now.caption.offset
    );
    // Nearly back in line below where it was, it is exactly.
    let from = on_title(&h, &p);
    drag(&mut h, from, from + egui::vec2(-29.0, 6.0) * zoom);
    let offset = view(&h, &p).caption.offset;
    assert!(offset.x == 0.0 && offset.y < -15.0, "{offset:?}");
    // Moving the view takes it along.
    let at = on_paper(&h, V(200.0, 175.0));
    drag(&mut h, at, at + egui::vec2(20.0, 0.0) * zoom);
    let moved = view(&h, &p);
    assert!(moved.frame.at.x > was.frame.at.x + 10.0);
    assert_eq!(moved.caption.offset, offset);
    // And back to its usual place from the Inspector.
    h.get_by_label("Move title back").scroll_to_me();
    h.run();
    h.get_by_label("Move title back").click();
    h.run();
    assert_eq!(view(&h, &p).caption, Caption::default());
}

#[test]
fn a_title_in_hand_is_given_up_by_esc_and_undo() {
    let Some((mut h, p)) = titled(Caption::default()) else {
        return;
    };
    let (steps, frame) = (depth(&h), view(&h, &p).frame.at);
    let hold = |h: &mut Harness<'_, DriftApp>| {
        let from = on_title(h, &p);
        h.hover_at(from);
        h.run();
        button(h, from, true);
        h.run();
        for k in 1..=3 {
            h.hover_at(from + egui::vec2(25.0 * k as f32, 0.0));
            h.run();
        }
        assert!(view(h, &p).caption.offset.x > 2.0, "it follows the pointer");
        from + egui::vec2(75.0, 0.0)
    };
    let at = hold(&mut h);
    h.key_press(Key::Escape);
    h.run();
    button(&h, at, false);
    h.run();
    assert_eq!(view(&h, &p).caption.offset, V(0.0, 0.0));
    assert_eq!(depth(&h), steps);
    // Keys that change the sheet wait, and another sheet shown gives it up.
    let at = hold(&mut h);
    for key in [Key::ArrowRight, Key::Delete] {
        h.key_press(key);
        h.run();
    }
    assert_eq!(depth(&h), steps);
    assert_eq!(view(&h, &p).frame.at, frame);
    h.state_mut().show_sheet(None);
    h.run();
    button(&h, at, false);
    h.run();
    assert_eq!(view(&h, &p).caption.offset, V(0.0, 0.0));
    assert_eq!(depth(&h), steps);
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    let at = hold(&mut h);
    h.state_mut().undo();
    h.run();
    button(&h, at, false);
    h.run();
    assert!(
        !view(&h, &p).title,
        "the step before is undone, and no part of the drag"
    );
    assert_eq!(depth(&h), steps - 1);
}

#[test]
fn a_title_with_its_own_text_is_typed_and_the_view_keeps_its_name() {
    let set = Caption {
        text: "Level 0".into(),
        ..Default::default()
    };
    let Some((mut h, p)) = titled(set) else {
        return;
    };
    let name = view(&h, &p).name;
    let spot = {
        let doc = &h.state().drawing.editor.doc;
        let sheet = doc.sheet(p.sheet).unwrap();
        let views = doc.placed_views(sheet);
        drift_draft::sheet::field_spots(sheet, doc.project(), &views, false, None)
            .into_iter()
            .find(|s| s.field == drift_draft::sheet::SheetField::ViewName(0))
            .expect("the title")
    };
    let at = on_paper(&h, (spot.area.min + spot.area.max) * 0.5);
    click(&mut h, at);
    h.event(Event::Text("Ground floor".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let now = view(&h, &p);
    assert_eq!(
        (now.caption.text.as_str(), now.name),
        ("Ground floor", name.clone())
    );
    // Emptied and typed again, or emptied and given up, the view still keeps its name.
    click(&mut h, at);
    h.key_press(Key::Backspace);
    h.run();
    h.run();
    assert_eq!(view(&h, &p).caption.text, "");
    h.event(Event::Text("Level 1".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let now = view(&h, &p);
    assert_eq!((now.caption.text.as_str(), &now.name), ("Level 1", &name));
    click(&mut h, at);
    h.key_press(Key::Backspace);
    h.run();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let now = view(&h, &p);
    assert_eq!((now.caption.text.as_str(), &now.name), ("Level 1", &name));
    // Another view shown there says its own name.
    let other = {
        let ed = &mut h.state_mut().drawing.editor;
        let crop = drift_core::Bounds {
            min: V(0.0, 0.0),
            max: V(500.0, 500.0),
        };
        ed.doc.begin();
        let id = ed.doc.add_view(drift_core::View::new("Roof", crop, 10.0));
        ed.commit("View");
        id
    };
    h.state_mut().swap_placed_view(p.sheet, 0, other);
    h.run();
    assert_eq!(view(&h, &p).caption_text(), "Roof");
}

#[test]
fn the_inspector_sets_a_title_up() {
    let Some((mut h, p)) = titled(Caption::default()) else {
        return;
    };
    let at = on_paper(&h, V(200.0, 175.0));
    click(&mut h, at);
    h.run();
    for tick in ["Scale bar", "Referenced on"] {
        let role = egui::accesskit::Role::CheckBox;
        // (They may be below what shows of the Inspector.)
        h.get_by_role_and_label(role, tick).scroll_to_me();
        h.run();
        h.get_by_role_and_label(role, tick).click();
        h.run();
    }
    let set = view(&h, &p).caption;
    assert!(set.bar && set.references, "{set:?}");
    save_png("drift_ui_view_title.png", &mut h);
}

#[test]
fn a_title_moved_into_its_view_is_still_typed_and_dragged_there() {
    let set = Caption {
        offset: V(10.0, 40.0),
        ..Default::default()
    };
    let Some((mut h, p)) = titled(set) else {
        return;
    };
    let was = view(&h, &p);
    let b = {
        let doc = &h.state().drawing.editor.doc;
        let sheet = doc.sheet(p.sheet).unwrap();
        view_title_bounds(sheet, &doc.placed_views(sheet), 0).unwrap()
    };
    assert!(b.min.y > was.frame.bounds().min.y, "inside the frame");
    let from = on_title(&h, &p);
    let zoom = h.state().drawing.view.preview.zoom;
    drag(&mut h, from, from + egui::vec2(12.0, 0.0) * zoom);
    let now = view(&h, &p);
    assert_eq!(now.frame, was.frame);
    assert!(
        (now.caption.offset.x - 22.0).abs() < 0.5,
        "{:?}",
        now.caption.offset
    );
    let at = on_paper(&h, V(b.min.x + 14.0, b.max.y - 3.0));
    click(&mut h, at);
    h.event(Event::Text("Hall".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(view(&h, &p).name, "Hall");
}

#[test]
fn a_view_over_another_ones_title_is_what_a_drag_there_moves() {
    let Some((mut h, p)) = titled(Caption::default()) else {
        return;
    };
    // A second view whose frame reaches over the first one's title.
    let title = {
        let app = h.state_mut();
        let crop = drift_core::Bounds {
            min: V(5000.0, 0.0),
            max: V(6000.0, 400.0),
        };
        let doc = &mut app.drawing.editor.doc;
        doc.begin();
        let id = doc.add_view(drift_core::View::new("Low", crop, 10.0));
        let mut sheet = doc.sheet(p.sheet).unwrap().clone();
        let b = view_title_bounds(&sheet, &doc.placed_views(&sheet), 0).unwrap();
        let at = V(b.min.x + 50.0, b.max.y - 21.0);
        sheet.viewports.push(drift_core::Viewport::new(id, at));
        doc.set_sheet(p.sheet, sheet);
        app.drawing.editor.commit("View");
        b
    };
    h.run();
    h.run();
    let was = placed(&h, p.sheet);
    let from = on_paper(&h, V(title.min.x + 20.0, title.max.y - 7.0));
    let zoom = h.state().drawing.view.preview.zoom;
    drag(&mut h, from, from + egui::vec2(15.0, 10.0) * zoom);
    let now = placed(&h, p.sheet);
    assert_eq!(now[0], was[0], "the title under it stays");
    assert!(now[1].frame.at.distance(was[1].frame.at) > 5.0);
}
