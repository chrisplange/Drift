//! Linked views, prototype: Draw linked view on an elevation mark, a jamb projected, a line
//! drawn on its guide following a door's new width; Project from the palette by two points;
//! a guide hovered, picked, lit with its source and removed; a broken guide's pill; a held
//! linked drawing's notice and pill.

use drift_core::{Constraint, LineKind, OpeningId, Shape};

use super::*;

/// What the demo's view shows: the room, the mark below it, the linked drawing above it.
const MIN: DVec2 = DVec2::new(-30.0, -60.0);
const MAX: DVec2 = DVec2::new(160.0, 180.0);

/// The size the big screenshots are taken at (an ultrawide monitor).
const BIG: egui::Vec2 = egui::vec2(3440.0, 1440.0);
const NORMAL: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// A screenshot at [`BIG`], the view fitted to `min`..`max` there and the pointer at `hover`
/// (world), then back to the normal size, fitted and hovered again.
fn big_png(h: &mut Harness<'_, DriftApp>, name: &str, view_of: (DVec2, DVec2), hover: DVec2) {
    for (size, shot) in [(BIG, true), (NORMAL, false)] {
        h.set_size(size);
        h.run();
        view(h, view_of.0, view_of.1);
        let at = screen(h, hover);
        h.hover_at(at);
        h.run();
        if shot {
            save_png(name, h);
        }
    }
}

/// A ring of walls round a 100 × 60 room, 10 thick, drawn with the Wall tool; back to Select.
fn room(h: &mut Harness<'_, DriftApp>) {
    h.state_mut().drawing.editor.prefs.wall_thickness = 10.0;
    h.state_mut().drawing.editor.prefs.wall_justify = drift_core::Justify::Centre;
    h.state_mut().drawing.editor.prefs.wall_arc = false;
    h.key_press(Key::W);
    h.run();
    for p in [
        DVec2::new(0.0, 0.0),
        DVec2::new(100.0, 0.0),
        DVec2::new(100.0, 60.0),
        DVec2::new(0.0, 60.0),
        DVec2::new(0.0, 0.0),
    ] {
        click_world(h, p);
    }
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
}

/// A ring of walls round a 100 × 60 room, 10 thick, and a door 30 wide in its bottom wall
/// (centred at x 50); back to Select.
fn room_with_door(h: &mut Harness<'_, DriftApp>) -> OpeningId {
    room(h);
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::O);
    h.run();
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.set_opening_family("door.single");
        ed.prefs.opening.width = 30.0;
        ed.prefs.opening.leaf = 28.0;
    }
    let at = screen(h, DVec2::new(50.0, 1.0));
    h.hover_at(at);
    h.run();
    h.key_press(Key::Space);
    h.run();
    click_world(h, DVec2::new(50.0, 1.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.doc.openings().count(), 1, "a door");
    ed.doc.openings().next().unwrap().0
}

fn live(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.live_links().count()
}

fn guide(h: &Harness<'_, DriftApp>, i: usize) -> drift_edit::editor::GuideMade {
    h.state().drawing.editor.proof_links()[i].guide
}

/// The PointOnCurve relations on `curve`: (point, relation).
fn on_curve(h: &Harness<'_, DriftApp>, curve: EntityId) -> Vec<EntityId> {
    h.state()
        .drawing
        .editor
        .doc
        .constraints()
        .filter_map(|(_, c)| match *c {
            Constraint::PointOnCurve { point, curve: on } if on == curve => Some(point),
            _ => None,
        })
        .collect()
}

/// Whether `p` lies on guide `g` (to a hair).
fn on_guide(h: &Harness<'_, DriftApp>, g: drift_edit::editor::GuideMade, p: DVec2) -> bool {
    let (a, b) = (at(h, g.a), at(h, g.b));
    ((p - a).perp_dot((b - a).normalize())).abs() < 1e-6
}

/// A. The demo, end to end as a user clicks it: a room with a door, an elevation mark, Draw
/// linked view on it, placed, a jamb picked, a line drawn on its guide, the door widened:
/// guide and line move together; one undo puts every coordinate back to the bit.
#[test]
fn smoke_project_mark_jamb_demo() {
    let Some(mut h) = harness() else { return };
    view(&mut h, MIN, MAX);
    let o = room_with_door(&mut h);
    // An elevation mark below the room, looking up at it.
    h.state_mut().switch_tool(ToolKind::Elevation);
    h.run();
    click_world(&mut h, DVec2::new(50.0, -40.0));
    click_world(&mut h, DVec2::new(50.0, -10.0));
    assert_eq!(h.state().drawing.editor.doc.annotations().count(), 1);
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    // Its menu: Draw linked view.
    let flag = screen(&h, DVec2::new(50.0, -40.0));
    right_click(&mut h, flag);
    // (These pick by hand: the view's automatic guides off.)
    h.state_mut().drawing.editor.view_auto_off = true;
    h.get_by_label("Draw linked view").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    // Placed above the room, square to it (within the snap).
    let place = DVec2::new(50.3, 130.0);
    let at_place = screen(&h, place);
    h.hover_at(at_place);
    h.run();
    assert!(
        !h.state()
            .tool
            .editor_preview(&h.state().drawing.editor)
            .is_empty(),
        "placing previews the baseline and band"
    );
    big_png(
        &mut h,
        "drift_smoke_project_big_1_place.png",
        (MIN, MAX),
        place,
    );
    save_png("drift_smoke_project_place.png", &mut h);
    click_world(&mut h, place);
    // The door's jamb on the face the mark sees (y -5), at x 65.
    let jamb = DVec2::new(65.0, -5.0);
    let at_jamb = screen(&h, jamb);
    h.hover_at(at_jamb);
    h.run();
    assert!(
        !h.state()
            .tool
            .editor_preview(&h.state().drawing.editor)
            .is_empty(),
        "the jamb's guide previewed"
    );
    click_world(&mut h, jamb);
    assert_eq!(live(&h), 1, "{}", status(&h));
    let g = guide(&h, 0);
    assert!((at(&h, g.a).x - 65.0).abs() < 1e-6, "{}", at(&h, g.a));
    big_png(
        &mut h,
        "drift_smoke_project_big_2_picked.png",
        (MIN, MAX),
        jamb,
    );
    // Esc: back to Select.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    // A line from the guide to a free point.
    h.key_press(Key::L);
    h.run();
    let gy = (at(&h, g.a).y + at(&h, g.b).y) / 2.0;
    click_world(&mut h, DVec2::new(65.0, gy + 3.0));
    click_world(&mut h, DVec2::new(90.0, gy + 20.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let held = on_curve(&h, g.line);
    assert_eq!(held.len(), 1, "the line's end is on the guide");
    let end = held[0];
    h.state_mut().status = None;
    // The door widened, 30 to 40: its jamb at 65 goes to 70.
    let before = points_by_id(&h);
    let (g0, e0) = (at(&h, g.a), at(&h, end));
    h.state_mut()
        .drawing
        .editor
        .set_opening_width(o, "40")
        .unwrap();
    h.run();
    let (g1, e1) = (at(&h, g.a), at(&h, end));
    assert!(
        (g1.x - g0.x - 5.0).abs() < 1e-6,
        "the guide moved: {g0} {g1}"
    );
    assert!(
        (e1.x - e0.x - 5.0).abs() < 1e-6,
        "the line's end moved: {e0} {e1}"
    );
    assert!(on_guide(&h, g, e1), "and is on the guide");
    big_png(
        &mut h,
        "drift_smoke_project_big_3_width.png",
        (MIN, MAX),
        DVec2::new(120.0, 170.0),
    );
    save_png("drift_smoke_project.png", &mut h);
    undo(&mut h);
    assert_eq!(
        points_by_id(&h),
        before,
        "one undo, every coordinate to the bit"
    );
}

/// Every point's position to the bit, by id.
fn points_by_id(h: &Harness<'_, DriftApp>) -> Vec<(EntityId, u64, u64)> {
    h.state()
        .drawing
        .editor
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Point(p) => Some((id, p.x.to_bits(), p.y.to_bits())),
            _ => None,
        })
        .collect()
}

const SKETCH_MIN: DVec2 = DVec2::new(-20.0, -80.0);
const SKETCH_MAX: DVec2 = DVec2::new(80.0, 40.0);

/// A line from (10, 10) to (40, 10) and a guide from its end at (40, 10), projected with the
/// palette's Project by two points along +x and placed 60 below; back to Select. Returns the
/// line and its end.
fn sketch_and_guide(h: &mut Harness<'_, DriftApp>) -> (EntityId, EntityId) {
    view(h, SKETCH_MIN, SKETCH_MAX);
    let before = ids(h);
    h.key_press(Key::L);
    h.run();
    click_world(h, DVec2::new(10.0, 10.0));
    click_world(h, DVec2::new(40.0, 10.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let line = curves(h, &added(h, &before))[0];
    let (_, end) = ends(h, line);
    palette(h, "Project");
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    click_world(h, DVec2::new(0.0, -10.0));
    click_world(h, DVec2::new(50.0, -10.0));
    click_world(h, DVec2::new(0.1, -50.0));
    click_world(h, DVec2::new(40.0, 10.0));
    assert_eq!(live(h), 1, "{}", status(h));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    h.state_mut().status = None;
    (line, end)
}

/// B. Project from the palette: two points aim, a click places, a line end is picked; a drag
/// of that end in Select moves the guide with it.
#[test]
fn smoke_project_command_two_point() {
    let Some(mut h) = harness() else { return };
    let (_, end) = sketch_and_guide(&mut h);
    let g = guide(&h, 0);
    assert!((at(&h, g.a).x - 40.0).abs() < 1e-6);
    save_png("drift_smoke_project_two_point.png", &mut h);
    drag(&mut h, DVec2::new(40.0, 10.0), DVec2::new(46.0, 10.0), 6);
    assert!(
        (at(&h, end).x - 46.0).abs() < 0.5,
        "dragged: {}",
        at(&h, end)
    );
    assert!(
        (at(&h, g.a).x - at(&h, end).x).abs() < 1e-6,
        "the guide follows: {} {}",
        at(&h, g.a),
        at(&h, end)
    );
}

/// C. A guide hovered in Select lights its source; a click picks it; its source hovered
/// lights it; its menu removes it (and its relations); undo brings it back, live.
#[test]
fn smoke_guide_light_pick_remove() {
    let Some(mut h) = harness() else { return };
    let (_, end) = sketch_and_guide(&mut h);
    let g = guide(&h, 0);
    let mid = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let at_mid = screen(&h, mid);
    h.hover_at(at_mid);
    h.run();
    assert_eq!(h.state().drawing.editor.hovered, Some(g.line), "hovered");
    assert!(
        h.state().drawing.editor.highlight.contains(&end),
        "its source lit"
    );
    click_world(&mut h, mid);
    assert_eq!(h.state().drawing.picked_guides, [0].into(), "picked");
    save_png("drift_smoke_guide_picked.png", &mut h);
    let at_end = screen(&h, DVec2::new(40.0, 10.0));
    h.hover_at(at_end);
    h.run();
    assert!(
        h.state().drawing.editor.highlight.contains(&g.line),
        "the source lights its guide"
    );
    right_click(&mut h, at_mid);
    // (The Inspector has a Remove guide too: the menu's is the one in the popup, last.)
    let n = h.query_all_by_label("Remove guide").count();
    assert_eq!(n, 2, "the menu's and the Inspector's");
    h.query_all_by_label("Remove guide").last().unwrap().click();
    h.run();
    assert_eq!(live(&h), 0, "removed");
    assert_eq!(status(&h), "Removed guide");
    undo(&mut h);
    assert_eq!(live(&h), 1, "back, live");
}

/// D. Deleting a source: the guide breaks, an error says so, a pill counts it and picks it;
/// undo mends it and the pill goes.
#[test]
fn smoke_broken_guide_pill() {
    let Some(mut h) = harness() else { return };
    let (line, end) = sketch_and_guide(&mut h);
    h.state_mut().drawing.editor.selection = [line, end].into();
    h.run();
    h.key_press(Key::Delete);
    h.run();
    assert!(status_is_error(&h), "{}", status(&h));
    assert!(status(&h).contains("broken"), "{}", status(&h));
    assert!(h.query_by_label("1 guide broken").is_some(), "the pill");
    save_png("drift_smoke_guide_broken.png", &mut h);
    h.state_mut().status = None;
    h.get_by_label("1 guide broken").click();
    h.run();
    assert!(
        !h.state().drawing.picked_guides.is_empty(),
        "picked by the pill"
    );
    h.key_press(Key::Escape);
    h.run();
    undo(&mut h);
    h.run();
    assert!(h.query_by_label("1 guide broken").is_none(), "mended");
}

/// E. A linked drawing that can't follow: a slanted line between two guides held at its
/// length;
/// a source moved apart: the notice says it can't follow and a pill counts what is unmet.
#[test]
fn smoke_project_unmet_notice() {
    let Some(mut h) = harness() else { return };
    let (_, end) = sketch_and_guide(&mut h);
    // A second guide, from the line's start, with Add guides from the first guide's menu.
    let g = guide(&h, 0);
    let mid = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let at_mid = screen(&h, mid);
    right_click(&mut h, at_mid);
    h.get_by_label("Add guides").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    click_world(&mut h, DVec2::new(10.0, 10.0));
    assert_eq!(live(&h), 2, "{}", status(&h));
    h.key_press(Key::Escape);
    h.run();
    let g2 = guide(&h, 1);
    // A line across the two guides, held at its length.
    let y = mid.y + 4.0;
    let before = ids(&h);
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, DVec2::new(10.0, y));
    click_world(&mut h, DVec2::new(40.0, y + 8.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let target = curves(&h, &added(&h, &before))[0];
    assert_eq!(on_curve(&h, g.line).len(), 1);
    assert_eq!(on_curve(&h, g2.line).len(), 1);
    let (a, b) = ends(&h, target);
    let length = at(&h, a).distance(at(&h, b));
    h.state_mut()
        .drawing
        .editor
        .add_dimension(
            Constraint::Distance {
                a,
                b,
                value: length,
            },
            None,
        )
        .unwrap();
    h.run();
    h.state_mut().status = None;
    // The source end moved 10 on: the guide goes, the line can't stretch.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.set_point(end, DVec2::new(50.0, 10.0)).unwrap();
        assert!(ed.commit("Move"));
    }
    h.run();
    assert!((at(&h, g.a).x - 50.0).abs() < 1e-6, "the guide moved");
    assert!(status(&h).contains("can't follow"), "{}", status(&h));
    assert!(
        h.query_by_label_contains("Linked view held").is_some(),
        "the unmet pill"
    );
    save_png("drift_smoke_project_unmet.png", &mut h);
}

/// F. Backspace while picking takes back the last guide and nothing else: geometry picked
/// before the tool was started isn't deleted with it (review). One Backspace, one undo step.
#[test]
fn smoke_backspace_in_pick_keeps_the_picked_geometry() {
    let Some(mut h) = harness() else { return };
    view(&mut h, SKETCH_MIN, SKETCH_MAX);
    let before = ids(&h);
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, DVec2::new(10.0, 10.0));
    click_world(&mut h, DVec2::new(40.0, 10.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let line = curves(&h, &added(&h, &before))[0];
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    assert!(h.state().drawing.editor.selection.contains(&line), "picked");
    palette(&mut h, "Project");
    click_world(&mut h, DVec2::new(0.0, -10.0));
    click_world(&mut h, DVec2::new(50.0, -10.0));
    click_world(&mut h, DVec2::new(0.1, -50.0));
    click_world(&mut h, DVec2::new(40.0, 10.0));
    assert_eq!(live(&h), 1, "{}", status(&h));
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(live(&h), 0, "the guide taken back");
    assert!(
        h.state().drawing.editor.doc.contains(line),
        "the picked line wasn't deleted too"
    );
    undo(&mut h);
    assert_eq!(live(&h), 1, "one undo brings the guide back");
    assert!(h.state().drawing.editor.doc.contains(line));
}

/// G. Right-click and Enter never throw the frame away (review): placing from two points, a
/// right-click steps back to aiming, the tool still in hand; Enter while picking aims anew;
/// Add guides then Finish on the bar goes back to Select. The bar's buttons act only in
/// their stage.
#[test]
fn smoke_project_right_click_and_finish() {
    use egui_kittest::kittest::NodeT as _;
    let Some(mut h) = harness() else { return };
    let (_, _) = sketch_and_guide(&mut h);
    palette(&mut h, "Project");
    click_world(&mut h, DVec2::new(0.0, -10.0));
    click_world(&mut h, DVec2::new(50.0, -10.0));
    assert_eq!(h.state().tool.stage(), Some("place"));
    let rotate = h.get_by_label("Rotate 90°");
    assert!(
        !rotate.accesskit_node().is_disabled(),
        "Rotate acts placing"
    );
    assert!(
        h.get_by_label("Finish").accesskit_node().is_disabled(),
        "Finish doesn't act placing"
    );
    let at_place = screen(&h, DVec2::new(0.1, -60.0));
    right_click(&mut h, at_place);
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    assert_eq!(h.state().tool.stage(), Some("aim"), "a step back");
    click_world(&mut h, DVec2::new(50.0, -10.0));
    click_world(&mut h, DVec2::new(0.1, -60.0));
    assert_eq!(h.state().tool.stage(), Some("pick"));
    assert!(h.get_by_label("Rotate 90°").accesskit_node().is_disabled());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    assert_eq!(h.state().tool.stage(), Some("aim"));
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    // Add guides from a guide's menu, then Finish: back to Select.
    let g = guide(&h, 0);
    let world = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let mid = screen(&h, world);
    h.hover_at(mid);
    h.run();
    click_world(&mut h, world);
    right_click(&mut h, mid);
    h.get_by_label("Add guides").click();
    h.run();
    assert_eq!(h.state().tool.stage(), Some("pick"));
    h.get_by_label("Finish").click();
    h.run();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select, "done");
}

/// H. A picked guide shows in the Inspector (what it is projected from, its status, Zoom to
/// source and Remove guide), and Delete removes it as Remove guide does (review).
#[test]
fn smoke_picked_guide_inspector_and_delete() {
    let Some(mut h) = harness() else { return };
    let (line, _) = sketch_and_guide(&mut h);
    let g = guide(&h, 0);
    let mid = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let at_mid = screen(&h, mid);
    h.hover_at(at_mid);
    h.run();
    click_world(&mut h, mid);
    assert_eq!(h.state().drawing.picked_guides, [0].into(), "picked");
    assert!(
        h.query_by_label("Projected from").is_some(),
        "the Inspector"
    );
    assert!(h.query_by_label("Following its source").is_some());
    assert!(h.query_by_label("Zoom to source").is_some());
    assert!(h.query_by_label("Nothing selected").is_none());
    save_png("drift_smoke_guide_inspector.png", &mut h);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(live(&h), 0, "removed");
    assert!(
        h.state().drawing.editor.doc.contains(line),
        "its source stays"
    );
    undo(&mut h);
    assert_eq!(live(&h), 1, "back");
}

/// The greenest pixel on screen within 2 pixels of the segment `a`..`b` (world): the
/// brightest of the teal guide-and-frame lines there.
fn peak_along(h: &mut Harness<'_, DriftApp>, a: DVec2, b: DVec2) -> [u8; 3] {
    let image = h.render().expect("render");
    let ppp = h.ctx.pixels_per_point();
    let (pa, pb) = (screen(h, a), screen(h, b));
    let mut peak = [0u8; 3];
    for k in 0..=200 {
        let p = pa + (pb - pa) * (k as f32 / 200.0);
        let (cx, cy) = ((p.x * ppp) as i64, (p.y * ppp) as i64);
        for dx in -2..=2 {
            for dy in -2..=2 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= i64::from(image.width()) || y >= i64::from(image.height())
                {
                    continue;
                }
                let px = image.get_pixel(x as u32, y as u32).0;
                if px[1] > peak[1] {
                    peak = [px[0], px[1], px[2]];
                }
            }
        }
    }
    peak
}

/// I. Wall faces and corners as sources: a room, an elevation mark below it, Draw linked
/// view, placed; the bottom wall's outer face hovered previews its two corners' guides; the
/// click makes both (one undo step); the walls made thicker, the guides follow the corners;
/// a picked guide's Inspector names the wall corner.
#[test]
fn smoke_project_wall_face() {
    let Some(mut h) = harness() else { return };
    view(&mut h, MIN, MAX);
    room(&mut h);
    assert!(h.state().drawing.editor.doc.walls().count() >= 1, "walls");
    h.state_mut().switch_tool(ToolKind::Elevation);
    h.run();
    click_world(&mut h, DVec2::new(50.0, -40.0));
    click_world(&mut h, DVec2::new(50.0, -10.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let flag = screen(&h, DVec2::new(50.0, -40.0));
    right_click(&mut h, flag);
    // (These pick by hand: the view's automatic guides off.)
    h.state_mut().drawing.editor.view_auto_off = true;
    h.get_by_label("Draw linked view").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    let place = DVec2::new(50.3, 130.0);
    click_world(&mut h, place);
    assert_eq!(h.state().tool.stage(), Some("pick"));
    // The bottom wall's outer face (y -5), between its corners at x -5 and 105.
    let face = DVec2::new(30.0, -5.0);
    let at_face = screen(&h, face);
    h.hover_at(at_face);
    h.run();
    let previewed: Vec<(DVec2, DVec2)> = h
        .state()
        .tool
        .editor_preview(&h.state().drawing.editor)
        .iter()
        .filter(|i| i.emphasis == drift_core::Emphasis::Preview && i.kind == LineKind::Solid)
        .filter_map(|i| match i.shape {
            Shape::Line { a, b } => Some((a, b)),
            _ => None,
        })
        .collect();
    assert_eq!(
        previewed.len(),
        2,
        "the face's two corners' guides previewed"
    );
    // The left corner's guide lies on the frame's left edge (the plan's end): it must
    // show there, in the guide colour over the faint frame, and not before the hover.
    let (ga, gb) = *previewed
        .iter()
        .find(|(a, _)| (a.x + 5.0).abs() < 1e-6)
        .expect("the left corner's guide");
    // (The middle half of the guide: its ends sit on the band's corners.)
    let (qa, qb) = (ga + (gb - ga) * 0.25, ga + (gb - ga) * 0.75);
    let dark = h.ctx.theme() == egui::Theme::Dark;
    let guide_rgb = drift_edit::editor::guide_rgb(dark);
    let frame_rgb = drift_edit::editor::frame_rgb(dark);
    let empty = screen(&h, DVec2::new(50.0, 30.0));
    h.hover_at(empty);
    h.run();
    let before = peak_along(&mut h, qa, qb);
    assert!(
        before[1] > 40 && before[1] <= frame_rgb[1] + 6,
        "the frame's edge alone, faint: {before:?}"
    );
    h.hover_at(at_face);
    h.run();
    let shown = peak_along(&mut h, qa, qb);
    assert!(
        shown[1] + 6 >= guide_rgb[1],
        "the guide shows over the frame's edge: {shown:?}"
    );
    big_png(
        &mut h,
        "drift_smoke_project_wall_1_hover.png",
        (MIN, MAX),
        face,
    );
    click_world(&mut h, face);
    assert_eq!(live(&h), 2, "{}", status(&h));
    let xs = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        let mut xs: Vec<f64> = (0..2).map(|i| at(h, guide(h, i).a).x).collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    let before = xs(&h);
    assert!(
        (before[0] + 5.0).abs() < 1e-6 && (before[1] - 105.0).abs() < 1e-6,
        "{before:?}"
    );
    big_png(
        &mut h,
        "drift_smoke_project_wall_2_picked.png",
        (MIN, MAX),
        face,
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    // Thicker walls, 10 to 20: the outer corners go out by 5.
    let walls: Vec<drift_core::WallId> = h
        .state()
        .drawing
        .editor
        .doc
        .walls()
        .map(|(id, _)| id)
        .collect();
    h.state_mut()
        .drawing
        .editor
        .set_wall_thickness(&walls, "20")
        .unwrap();
    h.run();
    let after = xs(&h);
    assert!(
        (after[0] + 10.0).abs() < 1e-6 && (after[1] - 110.0).abs() < 1e-6,
        "{after:?}"
    );
    assert!(h.state().drawing.editor.broken_guides().is_empty());
    big_png(
        &mut h,
        "drift_smoke_project_wall_3_thick.png",
        (MIN, MAX),
        DVec2::new(120.0, 170.0),
    );
    save_png("drift_smoke_project_wall.png", &mut h);
    // A guide picked: the Inspector says it comes from a wall corner.
    let g = guide(&h, 0);
    let mid = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let at_mid = screen(&h, mid);
    h.hover_at(at_mid);
    h.run();
    click_world(&mut h, mid);
    assert_eq!(h.state().drawing.picked_guides, [0].into(), "picked");
    assert!(
        h.query_by_label_contains(", corner").is_some(),
        "the Inspector names the wall corner"
    );
    assert!(h.query_by_label("Following its source").is_some());
    save_png("drift_smoke_project_wall_inspector.png", &mut h);
}

/// J. Drawing curves as sources: a circle and a line in plan, an elevation mark below them,
/// Draw linked view, placed; the circle hovered previews its two silhouette edges' guides;
/// the click makes both; the line's body gives both its ends; the radius changed as the
/// Inspector changes it, the edge guides move with it; a picked edge guide's Inspector says
/// which edge of which circle.
#[test]
fn smoke_project_curve() {
    let Some(mut h) = harness() else { return };
    view(&mut h, MIN, MAX);
    let c = circle(&mut h, DVec2::new(30.0, 20.0), 12.0);
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, DVec2::new(60.0, 10.0));
    click_world(&mut h, DVec2::new(90.0, 30.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    h.state_mut().switch_tool(ToolKind::Elevation);
    h.run();
    click_world(&mut h, DVec2::new(50.0, -40.0));
    click_world(&mut h, DVec2::new(50.0, -10.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    let flag = screen(&h, DVec2::new(50.0, -40.0));
    right_click(&mut h, flag);
    // (These pick by hand: the view's automatic guides off.)
    h.state_mut().drawing.editor.view_auto_off = true;
    h.get_by_label("Draw linked view").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    click_world(&mut h, DVec2::new(50.3, 130.0));
    assert_eq!(h.state().tool.stage(), Some("pick"));
    // The circle's body, at its top.
    let top = DVec2::new(30.0, 32.0);
    let at_top = screen(&h, top);
    h.hover_at(at_top);
    h.run();
    let previewed: Vec<f64> = h
        .state()
        .tool
        .editor_preview(&h.state().drawing.editor)
        .iter()
        .filter(|i| i.emphasis == drift_core::Emphasis::Preview && i.kind == LineKind::Solid)
        .filter_map(|i| match i.shape {
            Shape::Line { a, b } if (a.x - b.x).abs() < 1e-9 => Some(a.x),
            _ => None,
        })
        .collect();
    // (Where the Circle tool put it, to the bit: its centre and radius as drawn.)
    let (cx, r) = {
        let ed = &h.state().drawing.editor;
        match ed.doc.get(c).map(|e| e.kind) {
            Some(EntityKind::Circle { center, radius }) => {
                (ed.doc.point(center).unwrap().x, radius)
            }
            _ => panic!("a circle"),
        }
    };
    assert!((r - 12.0).abs() < 1e-3 && (cx - 30.0).abs() < 1e-3);
    assert_eq!(
        previewed.len(),
        2,
        "two edge guides previewed: {previewed:?}"
    );
    assert!(
        previewed.iter().any(|x| (x - (cx - r)).abs() < 1e-6),
        "{previewed:?}"
    );
    assert!(
        previewed.iter().any(|x| (x - (cx + r)).abs() < 1e-6),
        "{previewed:?}"
    );
    big_png(
        &mut h,
        "drift_smoke_project_curve_1_hover.png",
        (MIN, MAX),
        top,
    );
    click_world(&mut h, top);
    assert_eq!(live(&h), 2, "{}", status(&h));
    big_png(
        &mut h,
        "drift_smoke_project_curve_2_picked.png",
        (MIN, MAX),
        top,
    );
    // The line's body: both its ends.
    click_world(&mut h, DVec2::new(75.0, 20.0));
    assert_eq!(live(&h), 4, "{}", status(&h));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    let xs = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        (0..4).map(|i| at(h, guide(h, i).a).x).collect()
    };
    let before = xs(&h);
    assert!(
        (before[0] - (cx - r)).abs() < 1e-6 && (before[1] - (cx + r)).abs() < 1e-6,
        "{before:?}"
    );
    assert!((before[2] - 60.0).abs() < 1e-3 && (before[3] - 90.0).abs() < 1e-3);
    // The radius, 12 to 15, as the Inspector's radius field sets it.
    h.state_mut()
        .drawing
        .editor
        .set_size(
            Constraint::Radius {
                curve: c,
                value: 0.0,
            },
            "15",
        )
        .unwrap();
    h.run();
    let after = xs(&h);
    assert!(
        (after[0] - (cx - 15.0)).abs() < 1e-6 && (after[1] - (cx + 15.0)).abs() < 1e-6,
        "{after:?}"
    );
    assert_eq!(after[2..], before[2..], "the line's guides stay");
    assert!(h.state().drawing.editor.broken_guides().is_empty());
    big_png(
        &mut h,
        "drift_smoke_project_curve_3_radius.png",
        (MIN, MAX),
        DVec2::new(120.0, 170.0),
    );
    save_png("drift_smoke_project_curve.png", &mut h);
    // The left edge's guide picked: the Inspector names the circle's edge.
    let g = guide(&h, 0);
    let mid = (at(&h, g.a) + at(&h, g.b)) / 2.0;
    let at_mid = screen(&h, mid);
    h.hover_at(at_mid);
    h.run();
    click_world(&mut h, mid);
    assert_eq!(h.state().drawing.picked_guides, [0].into(), "picked");
    assert!(
        h.query_by_label(&format!("Circle {c}, left edge"))
            .is_some(),
        "the Inspector names the edge"
    );
    assert!(
        h.state().drawing.editor.highlight.contains(&c),
        "the circle is lit with its guide"
    );
    save_png("drift_smoke_project_curve_inspector.png", &mut h);
}

/// A chain of walls through `pts` drawn with the Wall tool, 2 thick; back to Select.
fn walls_through(h: &mut Harness<'_, DriftApp>, pts: &[DVec2]) {
    h.state_mut().drawing.editor.prefs.wall_thickness = 2.0;
    h.state_mut().drawing.editor.prefs.wall_justify = drift_core::Justify::Centre;
    h.state_mut().drawing.editor.prefs.wall_arc = false;
    h.key_press(Key::W);
    h.run();
    for p in pts {
        click_world(h, *p);
    }
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
}

/// Each live guide's x (square to x here), sorted; and those not broken.
fn guide_xs(h: &Harness<'_, DriftApp>) -> Vec<f64> {
    let ed = &h.state().drawing.editor;
    let mut out: Vec<f64> = ed
        .live_links()
        .map(|(_, l)| ed.doc.point(l.guide.a).unwrap().x)
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

fn assert_guides_at(h: &Harness<'_, DriftApp>, want: &[f64]) {
    let got = guide_xs(h);
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}: {}", status(h));
    // (Clicked points land within a hair of where they were aimed.)
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-3, "{got:?} vs {want:?}");
    }
}

/// The view range with automatic guides, as the owner sketched it: an L of walls in front
/// partly hiding a room behind, an elevation mark looking up at them, Draw linked view,
/// placed: guides at the L's free end (seen end on), its leg's two sides, and the room's
/// right corner, none at the room's hidden corners. The mark picked shows the range with
/// handles; the far handle dragged in past the L drops the room's guide, one undo step.
#[test]
fn smoke_view_range_auto_guides() {
    let Some(mut h) = harness() else { return };
    let (min, max) = (DVec2::new(-70.0, -90.0), DVec2::new(80.0, 115.0));
    view(&mut h, min, max);
    // The L: a run along x from -40 to 10 at y 30, its leg back down to y 15.
    walls_through(
        &mut h,
        &[
            DVec2::new(-40.0, 30.0),
            DVec2::new(10.0, 30.0),
            DVec2::new(10.0, 15.0),
        ],
    );
    // The room behind: -30 to 50 along x, 60 to 100 along y.
    walls_through(
        &mut h,
        &[
            DVec2::new(-30.0, 60.0),
            DVec2::new(50.0, 60.0),
            DVec2::new(50.0, 100.0),
            DVec2::new(-30.0, 100.0),
            DVec2::new(-30.0, 60.0),
        ],
    );
    assert!(h.state().drawing.editor.doc.walls().count() >= 2, "walls");
    // An elevation mark below, looking up.
    h.state_mut().switch_tool(ToolKind::Elevation);
    h.run();
    click_world(&mut h, DVec2::new(0.0, -10.0));
    click_world(&mut h, DVec2::new(0.0, 10.0));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run();
    }
    let mark = h.state().drawing.editor.doc.annotations().next().unwrap().0;
    let flag = screen(&h, DVec2::new(0.0, -10.0));
    right_click(&mut h, flag);
    h.get_by_label("Draw linked view").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Project);
    // Placed below the mark, square to it.
    click_world(&mut h, DVec2::new(0.3, -45.0));
    assert_eq!(h.state().tool.stage(), Some("pick"));
    // The L's free end (one guide, seen end on), its leg's sides at 9 and 11 (where the
    // room's face starts to show), the room's right corner at 51; not its left corner (-31,
    // behind the L) nor its inner ones.
    assert_guides_at(&h, &[-40.0, 9.0, 11.0, 51.0]);
    {
        let ed = &h.state().drawing.editor;
        let v = ed
            .view_of_mark(mark)
            .expect("the view is recorded with its mark");
        assert!(v.auto);
        assert!(ed.live_links().all(|(_, l)| l.auto));
    }
    big_png(
        &mut h,
        "drift_smoke_view_range_1_auto.png",
        (min, max),
        DVec2::new(60.0, -80.0),
    );
    // Back to Select, the mark picked: its range shows, with handles.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    click_world(&mut h, DVec2::new(0.0, -10.0));
    assert_eq!(
        h.state().drawing.editor.selected_annotation,
        Some(mark),
        "the mark picked"
    );
    let v = h
        .state()
        .drawing
        .editor
        .active_view()
        .expect("its view active");
    let far = v
        .handles(&v.range)
        .into_iter()
        .find(|(k, _)| *k == drift_edit::editor::RangeHandle::Depth)
        .unwrap()
        .1;
    big_png(
        &mut h,
        "drift_smoke_view_range_2_handles.png",
        (min, max),
        far,
    );
    // (The pointer on the far handle: it lights, and the cursor says it can be dragged.)
    assert_eq!(
        h.state().range_handle_under_pointer(),
        Some(drift_edit::editor::RangeHandle::Depth)
    );
    assert_eq!(
        h.state().range_handle_cursor(),
        Some(egui::CursorIcon::Grab)
    );
    // The far handle dragged in to y 45, between the L and the room: the room drops out.
    let steps = h.state().drawing.editor.history.undo_depth();
    drag(&mut h, far, DVec2::new(far.x, 45.0), 6);
    let v = h
        .state()
        .drawing
        .editor
        .active_view()
        .expect("still active");
    assert!(
        (v.range.far() - 55.0).abs() < 0.5,
        "the far plane at y 45: {:?} {}",
        v.range,
        status(&h)
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), steps + 1);
    assert_guides_at(&h, &[-40.0, 9.0, 11.0]);
    big_png(
        &mut h,
        "drift_smoke_view_range_3_depth.png",
        (min, max),
        DVec2::new(far.x, 45.0),
    );
    save_png("drift_smoke_view_range.png", &mut h);
    undo(&mut h);
    assert_guides_at(&h, &[-40.0, 9.0, 11.0, 51.0]);
}
