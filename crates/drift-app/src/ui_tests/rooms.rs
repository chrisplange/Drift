//! Rooms: the tool, a room's label and Inspector, its tag and the area schedule.

use drift_core::{Bounds, Document, LayerId, LineKind, Path, Room, SheetAnnotation, TagHost, Wall};

use super::sheet_annotations::{V, click, depth};
use super::*;

/// A room 4800 × 2800 inside its walls.
fn walled() -> Document {
    let mut doc = Document::new();
    let at = [(0.0, 0.0), (5000.0, 0.0), (5000.0, 3000.0), (0.0, 3000.0)];
    let p = at.map(|(x, y)| doc.add_point(V(x, y)));
    let curves = (0..4).map(|k| {
        let l = doc.add_line(p[k], p[(k + 1) % 4]).unwrap();
        doc.set_style(l, LineKind::Construction);
        l
    });
    let curves = curves.collect();
    let path = Path {
        curves,
        closed: true,
    };
    let path = doc.add_path(path).unwrap();
    doc.add_wall(Wall::new(path, 200.0, LayerId::DEFAULT))
        .unwrap();
    drift_geom::walls::regenerate(&mut doc);
    doc
}

fn open() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(walled());
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(Bounds {
        min: V(-1000.0, -1000.0),
        max: V(6000.0, 4000.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    Some(h)
}

fn rooms(h: &Harness<'_, DriftApp>) -> Vec<Room> {
    let doc = &h.state().drawing.editor.doc;
    doc.rooms().map(|(_, r)| r.clone()).collect()
}

#[test]
fn the_room_tool_names_an_area_and_its_tag_reads_the_area() {
    let Some(mut h) = open() else { return };
    let steps = depth(&h);
    h.state_mut().switch_tool(drift_edit::tools::ToolKind::Room);
    h.run();
    let at = screen(&h, V(1500.0, 1500.0));
    click(&mut h, at);
    h.run();
    assert_eq!(depth(&h), steps + 1);
    let [room] = &rooms(&h)[..] else {
        panic!("a room")
    };
    assert_eq!((room.title().as_str(), room.lines), ("1 Room", false));
    // Its name, typed in the Inspector, is a step of its own.
    h.state_mut().drawing.room_naming = true;
    h.run();
    h.run();
    for c in ["Living", " ", "room"] {
        h.event(egui::Event::Text(c.into()));
        h.run();
    }
    assert_eq!(rooms(&h)[0].name, "Living room");
    assert_eq!(depth(&h), steps + 2);
    // Its tag on a sheet reads it, and follows the walls.
    let app = h.state_mut();
    app.switch_tool(drift_edit::tools::ToolKind::Select);
    let crop = Bounds {
        min: V(-500.0, -500.0),
        max: V(5500.0, 3500.0),
    };
    let doc = &mut app.drawing.editor.doc;
    let view = doc.add_view(drift_core::View::new("Plan", crop, 50.0));
    let mut s = drift_core::Sheet::new("A-101");
    s.viewports
        .push(drift_core::Viewport::new(view, V(150.0, 150.0)));
    let sheet = doc.add_sheet(s);
    app.show_sheet(Some(sheet));
    h.run();
    h.run();
    let app = h.state_mut();
    app.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .tag_all(&ctx, drift_edit::tags::TagKind::Rooms, 0.0);
    h.run();
    h.run();
    let said = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        let page = &h.state().drawing.preview_cache.as_ref().unwrap().2;
        let texts = page.items.iter().filter_map(|i| match &i.prim {
            drift_draft::page::Prim::Text { text, .. } => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    };
    let page = said(&h);
    assert!(page.iter().any(|t| t == "1 Living room"), "{page:?}");
    assert!(page.iter().any(|t| t == "13.44 m²"), "{page:?}");
    let ed = &mut h.state_mut().drawing.editor;
    let centre = ed.doc.walls().next().unwrap().1.centre;
    let path = ed.doc.path(centre).unwrap().clone();
    let right: std::collections::BTreeSet<_> = path
        .curves
        .iter()
        .flat_map(|c| ed.doc.get(*c).unwrap().kind.points())
        .filter(|p| ed.doc.point(*p).unwrap().x > 4000.0)
        .collect();
    ed.doc.begin();
    for p in right {
        let at = ed.doc.point(p).unwrap();
        ed.doc.set_point(p, at + V(1000.0, 0.0)).unwrap();
    }
    ed.commit("Move");
    h.run();
    h.run();
    let page = said(&h);
    assert!(page.iter().any(|t| t == "16.24 m²"), "{page:?}");
    let doc = &h.state().drawing.editor.doc;
    let notes = doc.sheet(sheet).unwrap().annotations.values();
    let hosts: Vec<TagHost> = notes.flat_map(SheetAnnotation::hosts).collect();
    assert!(matches!(hosts[..], [TagHost::Room(_)]));
    // A note pointed at the bare floor reads the room as soon as its field is typed.
    let ed = &mut h.state_mut().drawing.editor;
    let port = ed.doc.sheet(sheet).unwrap().viewports[0].id.unwrap();
    let mut note = SheetAnnotation::note("", V(40.0, 40.0));
    if let SheetAnnotation::Note { leaders, .. } = &mut note {
        let to = drift_core::Anchor::Free(V(600.0, 600.0));
        leaders.push(drift_core::SheetLeader::through(port, to));
    }
    ed.doc.begin();
    let id = ed.doc.add_sheet_annotation(sheet, note.clone()).unwrap();
    ed.commit("Note");
    let offered = h.state().host_fields(sheet, &note);
    assert!(offered.iter().any(|(key, _)| *key == "room"));
    if let SheetAnnotation::Note { text, .. } = &mut note {
        *text = "SEE {room}".into();
    }
    h.state_mut().update_sheet_annotation(sheet, id, note, true);
    h.run();
    h.run();
    let page = said(&h);
    assert!(page.iter().any(|t| t == "SEE Living room"), "{page:?}");
    // A room picked in the model isn't deleted from a sheet.
    let (room, _) = h.state().drawing.editor.doc.rooms().next().unwrap();
    let app = h.state_mut();
    app.pick_sheet_annotations(Default::default());
    app.drawing.editor.selected_room = Some(room);
    assert!(!crate::commands::When::Deletable.holds(app));
}

#[test]
fn a_rooms_label_picks_it_and_delete_takes_only_what_is_picked() {
    let Some(mut h) = open() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let id = ed.add_room_at(V(1500.0, 1500.0), false).unwrap();
    ed.doc.begin();
    let ends = [V(3000.0, 1000.0), V(4000.0, 1000.0)].map(|p| ed.doc.add_point(p));
    let line = ed.doc.add_line(ends[0], ends[1]).unwrap();
    ed.commit("Line");
    h.run();
    let on = screen(&h, V(1500.0, 1500.0));
    click(&mut h, on);
    assert_eq!(h.state().picked_room(), Some(id));
    // Something else picked: the room is let go, and Delete leaves it.
    let at = screen(&h, V(3700.0, 1000.0));
    click(&mut h, at);
    h.run();
    assert_eq!(h.state().drawing.editor.selected_room, None);
    h.key_press(Key::Delete);
    h.run();
    assert!(h.state().drawing.editor.doc.get(line).is_none());
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(rooms(&h).len(), 1);
    click(&mut h, on);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().picked_room(), None);
    h.run();
    click(&mut h, on);
    h.run();
    h.key_press(Key::Delete);
    h.run();
    assert!(rooms(&h).is_empty());
}

#[test]
fn a_repick_given_up_is_over_and_a_second_click_goes_past_a_label() {
    let Some(mut h) = open() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let id = ed.add_room_at(V(1500.0, 1500.0), false).unwrap();
    // A rug under the label, picked by a click inside it.
    ed.doc.begin();
    let p = [(500., 500.), (2500., 500.), (2500., 2500.), (500., 2500.)];
    let p = p.map(|(x, y)| ed.doc.add_point(V(x, y)));
    let rug: Vec<_> = (0..4)
        .map(|k| ed.doc.add_line(p[k], p[(k + 1) % 4]).unwrap())
        .collect();
    ed.commit("Rug");
    ed.add_fill_at(V(700.0, 700.0)).unwrap();
    ed.selected_fills.clear();
    h.run();
    let on = screen(&h, V(1500.0, 1500.0));
    click(&mut h, on);
    assert_eq!(h.state().picked_room(), Some(id));
    let steps = 60;
    for _ in 0..steps {
        h.step();
    }
    click(&mut h, on);
    h.run();
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selected_room, None);
    assert!(!ed.selected_fills.is_empty() || rug.iter().any(|l| ed.selection.contains(l)));
    // Delete is offered for a room in the menus too.
    h.state_mut().pick_room(id);
    assert!(crate::commands::When::Deletable.holds(h.state_mut()));
    // Re-pick, then another tool: the Room tool names a new area again.
    let app = h.state_mut();
    app.switch_tool(drift_edit::tools::ToolKind::Room);
    app.drawing.editor.repick_room = Some(id);
    app.switch_tool(drift_edit::tools::ToolKind::Line);
    assert_eq!(app.drawing.editor.repick_room, None);
}

#[test]
fn a_space_typed_in_one_rooms_name_leaves_anothers_step_alone() {
    let Some(mut h) = open() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let id = ed.add_room_at(V(1500.0, 1500.0), false).unwrap();
    let other = ed.doc.add_room(Room {
        name: "Store".into(),
        at: V(9000.0, 9000.0),
        ..Default::default()
    });
    let named = Room {
        name: "Attic".into(),
        ..ed.doc.room(other).unwrap().clone()
    };
    ed.change_room(other, named, "Room name");
    let steps = depth(&h);
    h.state_mut().pick_room(id);
    h.state_mut().drawing.room_naming = true;
    h.run();
    h.run();
    for c in [" ", "A"] {
        h.event(egui::Event::Text(c.into()));
        h.run();
    }
    assert_eq!(rooms(&h)[0].name, "A");
    assert_eq!(depth(&h), steps + 1);
    h.state_mut().undo();
    h.run();
    let names: Vec<_> = rooms(&h).into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["Room", "Attic"]);
}
