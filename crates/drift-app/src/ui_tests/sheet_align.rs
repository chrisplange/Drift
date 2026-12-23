//! Views and sheet notes lined up and spaced evenly on a sheet, together: from the palette's
//! commands, the Inspector's buttons and the right-click menu.

use drift_core::{Bounds, Document, Sheet, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::distribute::Axis;

use super::*;
use crate::app::sheet_editor::SheetPick;
use crate::app::sheets_ui::ViewAction;
use crate::app::view_align::AlignTo;
use crate::commands::{Command, Even, When};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// The app showing a sheet with three views at 1:10, their frames 60 × 40, 40 × 30 and
/// 80 × 20 mm with their middles at (80, 200), (170, 150) and (300, 90) on the paper.
fn three_views() -> Option<(Harness<'static, DriftApp>, SheetId)> {
    let mut h = harness()?;
    let mut doc = Document::new();
    let a = doc.add_point(V(0.0, 0.0));
    let b = doc.add_point(V(1000.0, 0.0));
    doc.add_line(a, b).unwrap();
    let mut s = Sheet::new("A-101");
    s.title_block = drift_core::TitleBlock::None;
    for (name, size, at) in [
        ("One", V(600.0, 400.0), V(80.0, 200.0)),
        ("Two", V(400.0, 300.0), V(170.0, 150.0)),
        ("Three", V(800.0, 200.0), V(300.0, 90.0)),
    ] {
        let crop = Bounds {
            min: V(0.0, 0.0),
            max: size,
        };
        let view = doc.add_view(drift_core::View::new(name, crop, 10.0));
        s.viewports.push(drift_core::Viewport::new(view, at));
    }
    let sheet = doc.add_sheet(s);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(doc);
    h.state_mut().show_sheet(Some(sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    Some((h, sheet))
}

/// The views' frames on the paper, in their order on the sheet.
fn frames(h: &Harness<'_, DriftApp>, sheet: SheetId) -> Vec<Bounds> {
    let doc = &h.state().drawing.editor.doc;
    doc.placed_views(doc.sheet(sheet).expect("the sheet"))
        .iter()
        .map(|v| v.frame.bounds())
        .collect()
}

/// Pick views `set` of the sheet, `current` the one clicked last.
fn pick(h: &mut Harness<'_, DriftApp>, sheet: SheetId, set: &[usize], current: usize) {
    let app = h.state_mut();
    let doc = &app.drawing.editor.doc;
    let views = doc.placed_views(doc.sheet(sheet).expect("the sheet"));
    app.pick_views(sheet, &views, set.iter().copied().collect(), current);
    h.run();
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn run(h: &mut Harness<'_, DriftApp>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, command);
    h.run();
}

fn add_note(
    h: &mut Harness<'_, DriftApp>,
    sheet: SheetId,
    text: &str,
    at: DVec2,
) -> SheetAnnotationId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed
        .doc
        .add_sheet_annotation(sheet, SheetAnnotation::note(text, at))
        .unwrap();
    ed.commit("Note");
    h.run();
    h.run();
    id
}

fn note_at(h: &Harness<'_, DriftApp>, sheet: SheetId, id: SheetAnnotationId) -> DVec2 {
    match h.state().drawing.editor.doc.sheet_annotation(sheet, id) {
        Some(SheetAnnotation::Note { at, .. }) => *at,
        other => panic!("not a note: {other:?}"),
    }
}

/// A note's text on the paper, as it is laid out on the sheet shown.
fn note_box(h: &Harness<'_, DriftApp>, sheet: SheetId, id: SheetAnnotationId) -> Bounds {
    let app = h.state();
    let doc = &app.drawing.editor.doc;
    let layouts = app.sheet_layouts(&h.ctx, doc.sheet(sheet).expect("the sheet"));
    let rect = layouts
        .iter()
        .find(|l| l.id == id)
        .and_then(|l| l.text_rect())
        .expect("laid out");
    let map = app.paper_map(app.drawing.view.canvas_rect);
    let mut b = Bounds::from_point(map.to_world(rect.min));
    b.include(map.to_world(rect.max));
    b
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

fn secondary_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
}

#[test]
fn three_views_picked_align_left_in_one_undo_step() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let was = frames(&h, sheet);
    assert_eq!(was[1].min.x, 150.0);
    // One view picked: nothing to line it up with, and the command says so, changing nothing.
    pick(&mut h, sheet, &[1], 1);
    assert_eq!(h.state().can_align_on_sheet(), (false, false));
    assert!(!When::AlignableOnSheet.holds(h.state_mut()));
    let before = depth(&h);
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    assert_eq!((frames(&h, sheet), depth(&h)), (was.clone(), before));
    // All three, the second clicked last: it stays, and the others' left edges go to its.
    pick(&mut h, sheet, &[0, 1, 2], 1);
    assert_eq!(h.state().can_align_on_sheet(), (true, true));
    assert!(When::AlignableOnSheet.holds(h.state_mut()));
    // The Inspector's button does it.
    h.get_by_label("Left").click();
    h.run();
    h.run();
    let now = frames(&h, sheet);
    for (k, (b, w)) in now.iter().zip(&was).enumerate() {
        assert!((b.min.x - 150.0).abs() < 1e-9, "view {k}: {b:?}");
        assert_eq!((b.min.y, b.size()), (w.min.y, w.size()), "view {k}");
    }
    assert_eq!(now[1], was[1], "the one clicked last stays");
    assert_eq!(depth(&h), before + 1, "one undo step");
    assert_eq!(
        h.state()
            .picked_views(h.state().drawing.editor.doc.sheet(sheet).unwrap())
            .len(),
        3
    );
    // Again: in line already, and no step is made for it.
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    assert_eq!((frames(&h, sheet), depth(&h)), (now, before + 1));
    // One undo puts all of them back.
    h.state_mut().undo();
    h.run();
    assert_eq!((frames(&h, sheet), depth(&h)), (was.clone(), before));
    // Level by their tops with the third, from the command.
    pick(&mut h, sheet, &[0, 1, 2], 2);
    run(&mut h, Command::AlignOnSheet(AlignTo::Top));
    let now = frames(&h, sheet);
    for (k, (b, w)) in now.iter().zip(&was).enumerate() {
        assert!((b.max.y - 100.0).abs() < 1e-9, "view {k}: {b:?}");
        assert_eq!(b.min.x, w.min.x, "view {k}");
    }
    assert_eq!(depth(&h), before + 1);
    // Right-click on one of them: both submenus are there.
    let app = h.state();
    let rect = app.drawing.view.canvas_rect;
    let at = app.paper_to_preview(rect, now[2].center());
    secondary_click(&mut h, at);
    assert!(h.query_by_label_contains("Align on sheet").is_some());
    assert!(h.query_by_label_contains("Space on sheet").is_some());
    assert_eq!(
        h.state()
            .picked_views(h.state().drawing.editor.doc.sheet(sheet).unwrap())
            .len(),
        3,
        "the right-click keeps them picked"
    );
}

#[test]
fn three_views_space_evenly_by_gaps() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let was = frames(&h, sheet);
    // Two picked: they can be lined up, but there is nothing between them to space.
    pick(&mut h, sheet, &[0, 2], 0);
    assert_eq!(h.state().can_align_on_sheet(), (true, false));
    assert!(!When::SpaceableOnSheet.holds(h.state_mut()));
    let before = depth(&h);
    run(&mut h, Command::SpaceOnSheet(Axis::Horizontal, Even::Gaps));
    assert_eq!((frames(&h, sheet), depth(&h)), (was.clone(), before));
    pick(&mut h, sheet, &[0, 1, 2], 0);
    assert!(When::SpaceableOnSheet.holds(h.state_mut()));
    // Across: 50 to 110, 150 to 190 and 260 to 340. 110 mm of room, so gaps of 55.
    run(&mut h, Command::SpaceOnSheet(Axis::Horizontal, Even::Gaps));
    let now = frames(&h, sheet);
    assert_eq!((now[0], now[2]), (was[0], was[2]), "the outermost stay");
    let gaps = [now[1].min.x - now[0].max.x, now[2].min.x - now[1].max.x];
    assert!(
        (gaps[0] - 55.0).abs() < 1e-9 && (gaps[1] - 55.0).abs() < 1e-9,
        "{gaps:?}"
    );
    assert_eq!((now[1].min.y, now[1].size()), (was[1].min.y, was[1].size()));
    assert_eq!(depth(&h), before + 1, "one undo step");
    // Even already: no step.
    run(&mut h, Command::SpaceOnSheet(Axis::Horizontal, Even::Gaps));
    assert_eq!((frames(&h, sheet), depth(&h)), (now, before + 1));
    h.state_mut().undo();
    h.run();
    assert_eq!((frames(&h, sheet), depth(&h)), (was.clone(), before));
    // Down the page, from the Inspector: 220 to 180, 165 to 135 and 100 to 80, gaps of 25.
    h.get_by_label("Gaps down").click();
    h.run();
    h.run();
    let now = frames(&h, sheet);
    assert_eq!((now[0], now[2]), (was[0], was[2]));
    let gaps = [now[0].min.y - now[1].max.y, now[1].min.y - now[2].max.y];
    assert!(
        (gaps[0] - 25.0).abs() < 1e-9 && (gaps[1] - 25.0).abs() < 1e-9,
        "{gaps:?}"
    );
    assert_eq!(depth(&h), before + 1);
    h.state_mut().undo();
    h.run();
    // By their middles: 80, 170 and 300 across, so the second goes to 190.
    run(
        &mut h,
        Command::SpaceOnSheet(Axis::Horizontal, Even::Centers),
    );
    let now = frames(&h, sheet);
    assert!((now[1].center().x - 190.0).abs() < 1e-9, "{:?}", now[1]);
    assert_eq!(depth(&h), before + 1);
    // On the model the sheet's commands are off, and the model's Distribute is off here.
    assert!(!When::Distributable.holds(h.state_mut()));
    h.state_mut().show_sheet(None);
    h.run();
    assert!(!When::SpaceableOnSheet.holds(h.state_mut()));
    assert!(!When::AlignableOnSheet.holds(h.state_mut()));
}

#[test]
fn two_sheet_notes_align_with_a_view_edge() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let one = add_note(&mut h, sheet, "SEE A", V(60.0, 60.0));
    let two = add_note(&mut h, sheet, "CHECK ON SITE", V(100.0, 40.0));
    // A note that isn't picked stays, whatever else moves.
    let other = add_note(&mut h, sheet, "NTS", V(30.0, 250.0));
    let views = frames(&h, sheet);
    // The second view, and both notes with it.
    pick(&mut h, sheet, &[1], 1);
    h.state_mut().pick_sheet_annotations([one, two].into());
    h.run();
    assert_eq!(h.state().drawing.view.sheet_pick, SheetPick::View);
    assert_eq!(h.state().can_align_on_sheet(), (true, true));
    let (was_one, was_two) = (note_at(&h, sheet, one), note_at(&h, sheet, two));
    let (box_one, box_two) = (note_box(&h, sheet, one), note_box(&h, sheet, two));
    assert!((box_one.min.x - 150.0).abs() > 1.0 && (box_two.min.x - 150.0).abs() > 1.0);
    let before = depth(&h);
    // One view and notes: its Inspector has the rows too (after its own Align with row,
    // which lines it up with another view), and the button does it.
    let rows: Vec<_> = h.query_all_by_label("Left").collect();
    assert_eq!(rows.len(), 2);
    // (Below the fold of the Inspector, under the view's own rows.)
    rows[1].scroll_to_me();
    h.run();
    h.query_all_by_label("Left").nth(1).unwrap().click();
    h.run();
    h.run();
    // The view stays; each note's text starts at its left edge (as near as the screen
    // says where the text is), and neither moved up or down.
    assert_eq!(frames(&h, sheet), views);
    assert_eq!(status(&h), "Lined up with the view \u{201c}Two\u{201d}");
    for (id, was, was_box) in [(one, was_one, box_one), (two, was_two, box_two)] {
        let (at, b) = (note_at(&h, sheet, id), note_box(&h, sheet, id));
        assert!((b.min.x - 150.0).abs() < 0.01, "{b:?}");
        assert!(((at.x - was.x) - (150.0 - was_box.min.x)).abs() < 0.01);
        assert_eq!(at.y, was.y);
    }
    assert_eq!(note_at(&h, sheet, other), V(30.0, 250.0));
    assert_eq!(depth(&h), before + 1, "one undo step");
    // Again, and again: a note's box is read back from the screen, and what that leaves
    // it out by is no move. No step, and the notes don't creep.
    let placed = (note_at(&h, sheet, one), note_at(&h, sheet, two));
    for _ in 0..3 {
        run(&mut h, Command::AlignOnSheet(AlignTo::Left));
        assert_eq!((note_at(&h, sheet, one), note_at(&h, sheet, two)), placed);
        assert_eq!(depth(&h), before + 1, "no step for what is in line");
        assert_eq!(
            status(&h),
            "Already in line with the view \u{201c}Two\u{201d}"
        );
    }
    // Spaced down the page between the outermost, then again: one step, not two.
    run(&mut h, Command::SpaceOnSheet(Axis::Vertical, Even::Centers));
    assert_eq!(depth(&h), before + 2);
    let spaced = (note_at(&h, sheet, one), note_at(&h, sheet, two));
    run(&mut h, Command::SpaceOnSheet(Axis::Vertical, Even::Centers));
    assert_eq!((note_at(&h, sheet, one), note_at(&h, sheet, two)), spaced);
    assert_eq!(
        (depth(&h), status(&h).as_str()),
        (before + 2, "Already even")
    );
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert_eq!(note_at(&h, sheet, one), was_one);
    assert_eq!(note_at(&h, sheet, two), was_two);
    assert_eq!(depth(&h), before);
    // The notes alone: the one the Inspector shows stays, and the other's top goes level
    // with its.
    h.state_mut().pick_sheet_annotation(Some(two));
    h.state_mut().pick_sheet_annotations([one, two].into());
    h.run();
    assert_eq!(h.state().picked_sheet_annotation(), Some((sheet, two)));
    assert_eq!(h.state().can_align_on_sheet(), (true, false));
    run(&mut h, Command::AlignOnSheet(AlignTo::Top));
    assert_eq!(note_at(&h, sheet, two), was_two, "the main pick stays");
    assert_eq!(
        status(&h),
        "Lined up with the note \u{201c}CHECK ON SITE\u{201d}"
    );
    run(&mut h, Command::AlignOnSheet(AlignTo::Top));
    assert_eq!(depth(&h), before + 1, "level already: no step");
    let (a, b) = (note_box(&h, sheet, one), note_box(&h, sheet, two));
    assert!((a.max.y - b.max.y).abs() < 0.01, "{a:?} {b:?}");
    assert_eq!(note_at(&h, sheet, one).x, was_one.x);
    assert_eq!(depth(&h), before + 1);
    // Right-click on one of them offers both submenus.
    let app = h.state();
    let at = app.paper_to_preview(app.drawing.view.canvas_rect, b.center());
    secondary_click(&mut h, at);
    assert!(h.query_by_label_contains("Align on sheet").is_some());
    assert!(h.query_by_label_contains("Space on sheet").is_some());
}

/// A note whose leader points into a view belongs to it: it goes where the view goes when
/// the view is lined up, as when the view is dragged.
#[test]
fn a_views_own_note_follows_it_when_views_are_aligned() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let line = {
        let doc = &h.state().drawing.editor.doc;
        doc.iter()
            .find(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
            .map(|(id, _)| id)
            .expect("the line")
    };
    let tied = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let port = ed.doc.tie_viewport(sheet, 0).unwrap();
        let mut note = SheetAnnotation::note("EDGE", V(60.0, 240.0));
        if let SheetAnnotation::Note { leaders, .. } = &mut note {
            leaders.push(drift_core::SheetLeader::through(
                port,
                drift_core::Anchor::Curve {
                    curve: line,
                    t: 0.5,
                },
            ));
        }
        let id = ed.doc.add_sheet_annotation(sheet, note).unwrap();
        ed.commit("Note");
        id
    };
    // One with a leader into each of the first two views: theirs both.
    let shared = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut note = SheetAnnotation::note("BOTH", V(120.0, 260.0));
        for index in [0, 1] {
            let port = ed.doc.tie_viewport(sheet, index).unwrap();
            if let SheetAnnotation::Note { leaders, .. } = &mut note {
                leaders.push(drift_core::SheetLeader::through(
                    port,
                    drift_core::Anchor::Curve {
                        curve: line,
                        t: 0.25,
                    },
                ));
            }
        }
        let id = ed.doc.add_sheet_annotation(sheet, note).unwrap();
        ed.commit("Note");
        id
    };
    let free = add_note(&mut h, sheet, "NTS", V(30.0, 250.0));
    let was = frames(&h, sheet);
    let before = depth(&h);
    pick(&mut h, sheet, &[0, 2], 2);
    run(&mut h, Command::AlignOnSheet(AlignTo::Right));
    let moved = frames(&h, sheet)[0].min - was[0].min;
    assert_eq!(moved, V(230.0, 0.0));
    assert_eq!(note_at(&h, sheet, tied), V(60.0, 240.0) + moved);
    assert_eq!(note_at(&h, sheet, free), V(30.0, 250.0));
    assert_eq!(depth(&h), before + 1);
    h.state_mut().undo();
    h.run();
    assert_eq!(note_at(&h, sheet, tied), V(60.0, 240.0));
    assert_eq!(frames(&h, sheet), was); // The note of two views stays while only one of them moves (above, and here: the
    // first goes to the second's left edge)...
    assert_eq!(note_at(&h, sheet, shared), V(120.0, 260.0));
    pick(&mut h, sheet, &[0, 1], 1);
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    assert_eq!(frames(&h, sheet)[0].min.x, 150.0);
    assert_eq!(note_at(&h, sheet, shared), V(120.0, 260.0));
    assert_eq!(note_at(&h, sheet, tied), V(160.0, 240.0));
    // ...and goes with them when both go the same way, as when both are dragged.
    pick(&mut h, sheet, &[0, 1, 2], 2);
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    let now = frames(&h, sheet);
    assert_eq!((now[0].min.x, now[1].min.x), (260.0, 260.0));
    assert_eq!(note_at(&h, sheet, shared), V(230.0, 260.0));
    assert_eq!(note_at(&h, sheet, tied), V(270.0, 240.0));
    assert_eq!(note_at(&h, sheet, free), V(30.0, 250.0));
}

/// A view goes no further than a drag would take it: it stops at the sheet's border, and
/// one that fills the drawing area stays where it is.
#[test]
fn aligned_views_stop_at_the_border_and_one_that_fills_the_sheet_stays() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    // A fourth view, over the whole drawing area; and the second one near the right border.
    let area = {
        let ed = &mut h.state_mut().drawing.editor;
        let mut s = ed.doc.sheet(sheet).expect("the sheet").clone();
        let area = drift_draft::sheet::drawing_area(&s);
        ed.doc.begin();
        let crop = Bounds {
            min: V(0.0, 0.0),
            max: area.size() * 10.0,
        };
        let view = ed.doc.add_view(drift_core::View::new("Whole", crop, 10.0));
        s.viewports
            .push(drift_core::Viewport::new(view, area.center()));
        s.viewports[1].at.x = area.max.x - 25.0;
        ed.doc.set_sheet(sheet, s);
        ed.commit("Views");
        area
    };
    h.run();
    let was = frames(&h, sheet);
    assert!(drift_draft::sheet::fills_drawing_area(
        h.state().drawing.editor.doc.sheet(sheet).unwrap(),
        was[3]
    ));
    assert!((was[1].max.x - (area.max.x - 5.0)).abs() < 1e-9);
    // All four, the narrow second one clicked last: the others' left edges go to its, as
    // far as they may. The wider ones stop with their right edges on the border.
    let before = depth(&h);
    pick(&mut h, sheet, &[0, 1, 2, 3], 1);
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    let now = frames(&h, sheet);
    assert_eq!(
        (now[1], now[3]),
        (was[1], was[3]),
        "the anchor, and the whole-sheet view"
    );
    for k in [0, 2] {
        assert!(
            (now[k].max.x - area.max.x).abs() < 1e-9,
            "view {k}: {:?}",
            now[k]
        );
        assert_eq!((now[k].min.y, now[k].size()), (was[k].min.y, was[k].size()));
    }
    assert_eq!(depth(&h), before + 1);
    assert!(
        status(&h).ends_with("as far as the sheet's border allows"),
        "{}",
        status(&h)
    );
    // Again: they can go no further, which is said, and no step is made.
    run(&mut h, Command::AlignOnSheet(AlignTo::Left));
    assert_eq!((frames(&h, sheet), depth(&h)), (now, before + 1));
    assert!(
        status(&h).starts_with("Can't line them up"),
        "{}",
        status(&h)
    );
    // Lined up with the whole-sheet view, the others go to its edge: inside, so all the way.
    pick(&mut h, sheet, &[0, 2, 3], 3);
    run(&mut h, Command::AlignOnSheet(AlignTo::Bottom));
    let now = frames(&h, sheet);
    assert_eq!(now[3], was[3]);
    assert!((now[0].min.y - area.min.y).abs() < 1e-9 && (now[2].min.y - area.min.y).abs() < 1e-9);
}

/// The note picked first is the one the others line up with, whichever is older, and a
/// view held in a drag is let go of before anything is lined up.
#[test]
fn the_first_note_picked_leads_and_a_drag_in_hand_is_left_alone() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let older = add_note(&mut h, sheet, "OLDER", V(60.0, 60.0));
    let newer = add_note(&mut h, sheet, "NEWER", V(100.0, 40.0));
    assert!(older < newer);
    // With a view picked nothing of the notes is shown: Shift-click the newer, then the older.
    pick(&mut h, sheet, &[1], 1);
    h.state_mut().toggle_sheet_annotation(newer);
    h.state_mut().toggle_sheet_annotation(older);
    assert_eq!(h.state().first_picked_note(), Some(newer));
    // Left out again, the other one is first.
    h.state_mut().toggle_sheet_annotation(newer);
    assert_eq!(h.state().first_picked_note(), Some(older));
    h.state_mut().toggle_sheet_annotation(newer);
    assert_eq!(h.state().first_picked_note(), Some(older));
    h.run();
    // A view held by the pointer, part-way through a move: the command waits for it.
    pick(&mut h, sheet, &[0, 1, 2], 1);
    let was = frames(&h, sheet);
    let before = depth(&h);
    let app = h.state();
    let from = app.paper_to_preview(app.drawing.view.canvas_rect, was[1].center());
    h.hover_at(from);
    h.run_steps(2);
    button(&h, from, true);
    h.run_steps(2);
    h.hover_at(from + egui::vec2(30.0, 0.0));
    h.run_steps(2);
    assert!(h.state().drawing.view.view_drag.is_some(), "a drag in hand");
    let held = frames(&h, sheet);
    assert_ne!(held, was);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, Command::AlignOnSheet(AlignTo::Left));
    assert_eq!(frames(&h, sheet), held, "nothing lined up under the drag");
    assert_eq!(status(&h), "Let go of the view first");
    assert!(
        h.state().drawing.editor.doc.in_transaction(),
        "the drag's step is still open"
    );
    button(&h, from + egui::vec2(30.0, 0.0), false);
    h.run_steps(4);
    assert_eq!(depth(&h), before + 1, "the move alone is the step");
    h.state_mut().undo();
    h.run();
    assert_eq!(frames(&h, sheet), was);
}

fn undo_label(h: &Harness<'_, DriftApp>) -> Option<String> {
    let history = &h.state().drawing.editor.history;
    history.undo_label().map(str::to_owned)
}

fn click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        button(h, at, pressed);
        h.run();
    }
}

/// Type `text` into the number field on the Inspector row named `row`, and press Enter.
pub(super) fn type_on_row(h: &mut Harness<'_, DriftApp>, row: &str, text: &str) {
    h.get_by_label(row).scroll_to_me();
    h.run();
    let label = h.get_by_label(row).rect();
    let field = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::SpinButton))
        .map(|n| n.rect())
        .find(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
        .unwrap_or_else(|| panic!("the {row} number"));
    click(h, field.center());
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::COMMAND,
    });
    h.event(Event::Text(text.into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

#[test]
fn typing_x_moves_a_view_on_the_sheet() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    pick(&mut h, sheet, &[1], 1);
    let was = frames(&h, sheet);
    let area = {
        let doc = &h.state().drawing.editor.doc;
        drift_draft::sheet::drawing_area(doc.sheet(sheet).expect("the sheet"))
    };
    let before = depth(&h);
    // X is its frame's middle from the drawing area's lower left: 100 mm puts it there, and
    // nothing else of it changes.
    type_on_row(&mut h, "X", "100");
    let now = frames(&h, sheet);
    assert!(
        (now[1].center().x - (area.min.x + 100.0)).abs() < 1e-9,
        "{:?}",
        now[1]
    );
    assert_eq!(
        (now[1].center().y, now[1].size()),
        (was[1].center().y, was[1].size())
    );
    assert_eq!((now[0], now[2]), (was[0], was[2]), "the others stay");
    assert_eq!(depth(&h), before + 1, "one undo step");
    // Named for what it did, as a drag is.
    assert_eq!(undo_label(&h).as_deref(), Some("Move view on sheet"));
    // Y, a step of its own.
    type_on_row(&mut h, "Y", "62.5");
    let now = frames(&h, sheet);
    assert!((now[1].center().y - (area.min.y + 62.5)).abs() < 1e-9);
    assert!((now[1].center().x - (area.min.x + 100.0)).abs() < 1e-9);
    assert_eq!(depth(&h), before + 2);
    // The crop's width, in the model's units: 500 mm at 1:10 is 50 mm of paper, about its
    // middle; the view itself changes, so its crop in the model does.
    type_on_row(&mut h, "Width", "500");
    let now = frames(&h, sheet);
    assert!((now[1].size().x - 50.0).abs() < 1e-9, "{:?}", now[1]);
    assert!((now[1].size().y - was[1].size().y).abs() < 1e-9);
    assert!((now[1].center().x - (area.min.x + 100.0)).abs() < 1e-9);
    let doc = &h.state().drawing.editor.doc;
    let view = doc.sheet(sheet).unwrap().viewports[1].view;
    assert!((doc.view(view).unwrap().crop().size().x - 500.0).abs() < 1e-9);
    assert_eq!(depth(&h), before + 3);
    assert_eq!(undo_label(&h).as_deref(), Some("Resize view"));
    // Each undo takes one field back.
    h.state_mut().undo();
    h.run();
    assert!((frames(&h, sheet)[1].size().x - was[1].size().x).abs() < 1e-9);
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert_eq!((frames(&h, sheet), depth(&h)), (was, before));
}

#[test]
fn typing_x_moves_a_sheet_note() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let note = add_note(&mut h, sheet, "SEE A", V(60.0, 60.0));
    h.state_mut().pick_sheet_annotations([note].into());
    h.run();
    h.run();
    let area = {
        let doc = &h.state().drawing.editor.doc;
        drift_draft::sheet::drawing_area(doc.sheet(sheet).expect("the sheet"))
    };
    let before = depth(&h);
    type_on_row(&mut h, "X", "120");
    let at = note_at(&h, sheet, note);
    assert!((at.x - (area.min.x + 120.0)).abs() < 1e-9, "{at:?}");
    assert_eq!(at.y, 60.0);
    assert_eq!(depth(&h), before + 1, "one undo step");
    h.state_mut().undo();
    h.run();
    assert_eq!(note_at(&h, sheet, note), V(60.0, 60.0));
}

/// The app showing a sheet with one view at 1:10, its middle at (200, 150) on the paper,
/// of a 1000 × 500 rectangle through `crop`; with `dimension`, the rectangle's width is
/// dimensioned 15 mm of paper under it. The view is picked.
fn rectangle_view(
    crop: Bounds,
    dimension: bool,
) -> Option<(Harness<'static, DriftApp>, SheetId, drift_core::ViewId)> {
    let mut h = harness()?;
    let mut doc = Document::new();
    let corners = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0), (0.0, 500.0)];
    let points: Vec<_> = corners
        .iter()
        .map(|(x, y)| doc.add_point(V(*x, *y)))
        .collect();
    for k in 0..4 {
        doc.add_line(points[k], points[(k + 1) % 4]).unwrap();
    }
    if dimension {
        let (a, b) = (points[0], points[1]);
        let id = doc
            .add_constraint(drift_core::Constraint::HorizontalDistance {
                a,
                b,
                value: 1000.0,
            })
            .unwrap();
        doc.set_placement(id, V(0.0, -15.0)).unwrap();
    }
    let view = doc.add_view(drift_core::View::new("Plan", crop, 10.0));
    let mut s = Sheet::new("A-101");
    s.title_block = drift_core::TitleBlock::None;
    s.viewports
        .push(drift_core::Viewport::new(view, V(200.0, 150.0)));
    let sheet = doc.add_sheet(s);
    h.state_mut().drawing.editor = drift_edit::editor::Editor::new(doc);
    h.state_mut().show_sheet(Some(sheet));
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    pick(&mut h, sheet, &[0], 0);
    Some((h, sheet, view))
}

/// Choose Fit frame to drawing for `view`, picked on `sheet`.
fn fit_frame(h: &mut Harness<'_, DriftApp>, sheet: SheetId, view: drift_core::ViewId) {
    h.state_mut()
        .run_view_action(view, Some(sheet), ViewAction::FitFrame);
    h.run();
    h.run();
}

#[test]
fn fit_frame_to_drawing_shrinks_the_crop_to_the_geometry() {
    // A view whose crop has room around the rectangle, more on the right than on the left.
    let crop = Bounds {
        min: V(-300.0, -500.0),
        max: V(1500.0, 1000.0),
    };
    let Some((mut h, sheet, view)) = rectangle_view(crop, false) else {
        return;
    };
    let placed = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.placed_views(doc.sheet(sheet).expect("the sheet"))[0].clone()
    };
    // Where the model's origin is on the paper.
    let origin = |v: &drift_core::PlacedView| v.frame.at - v.center / v.scale;
    let was = placed(&h);
    assert_eq!(was.frame.size, V(180.0, 150.0));
    let before = depth(&h);
    // From the view's menu in the Inspector.
    h.get_by_label("View actions").click();
    h.run();
    h.get_by_label("Fit frame to drawing").click();
    h.run();
    h.run();
    let now = placed(&h);
    // The rectangle with 5 mm of paper around it: 110 × 60 mm, and in the model the crop is
    // the rectangle and 50 mm each way.
    assert!((now.frame.size - V(110.0, 60.0)).length() < 1e-9, "{now:?}");
    let crop = h.state().drawing.editor.doc.view(view).unwrap().crop();
    assert!((crop.min - V(-50.0, -50.0)).length() < 1e-9, "{crop:?}");
    assert!((crop.max - V(1050.0, 550.0)).length() < 1e-9, "{crop:?}");
    // The drawing hasn't moved on the paper, nor changed scale: the frame closed in on it.
    assert!((origin(&now) - origin(&was)).length() < 1e-9);
    assert_eq!(now.scale, was.scale);
    assert!((now.frame.at - V(190.0, 150.0)).length() < 1e-9, "{now:?}");
    assert_eq!(depth(&h), before + 1, "one undo step");
    // Again: it fits already, and no step is made for it.
    assert_eq!(undo_label(&h).as_deref(), Some("Fit frame to drawing"));
    fit_frame(&mut h, sheet, view);
    assert_eq!((placed(&h), depth(&h)), (now.clone(), before + 1));
    assert!(
        status(&h).contains("fits the drawing already"),
        "{}",
        status(&h)
    );
    // With its only layer left out, there is nothing to fit to: it says so and stays.
    let layer = h.state().drawing.editor.doc.layers().next().unwrap().0;
    let mut hides = now.clone();
    hides.hidden_layers.insert(layer);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_placed_view(sheet, 0, &hides);
    ed.commit("Hide layer");
    h.run();
    fit_frame(&mut h, sheet, view);
    assert_eq!((placed(&h), depth(&h)), (hides, before + 2));
    assert!(status(&h).contains("Nothing is drawn"), "{}", status(&h));
    // Undo, twice: the crop it had.
    h.state_mut().undo();
    h.state_mut().undo();
    h.run();
    assert_eq!((placed(&h), depth(&h)), (was, before));
}

#[test]
fn fit_frame_to_drawing_keeps_the_views_dimensions_in() {
    let crop = Bounds {
        min: V(-300.0, -500.0),
        max: V(1500.0, 1000.0),
    };
    let Some((mut h, sheet, view)) = rectangle_view(crop, true) else {
        return;
    };
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.view(view).unwrap().dimensions, "it prints dimensions");
    fit_frame(&mut h, sheet, view);
    // The dimension line is 15 mm of paper (150 in the model) under the rectangle, with its
    // text on it: the frame takes it in with the 5 mm around, and still closes in from the
    // 50 mm it had there. The other sides close in on the rectangle.
    let now = h.state().drawing.editor.doc.view(view).unwrap().crop();
    assert!(now.min.y <= -200.0 + 1e-6 && now.min.y > -400.0, "{now:?}");
    // (Its extension lines are laid out in screen points: to a hundredth of a mm.)
    assert!((now.min.x + 50.0).abs() < 0.01, "{now:?}");
    assert!((now.max - V(1050.0, 550.0)).length() < 0.01, "{now:?}");
    // With Dimensions off for the view, they aren't drawn: it closes in on the rectangle.
    let doc = &h.state().drawing.editor.doc;
    let mut off = doc.placed_views(doc.sheet(sheet).unwrap())[0].clone();
    off.dimensions = false;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_placed_view(sheet, 0, &off);
    ed.commit("Dimensions off");
    h.run();
    fit_frame(&mut h, sheet, view);
    let now = h.state().drawing.editor.doc.view(view).unwrap().crop();
    assert!((now.min - V(-50.0, -50.0)).length() < 1e-6, "{now:?}");
}

#[test]
fn fit_frame_to_drawing_never_opens_a_crop_out() {
    // A crop over the rectangle's right half, cutting through its long sides: 500 of room
    // on the right, 200 above and below.
    let crop = Bounds {
        min: V(500.0, -200.0),
        max: V(1500.0, 700.0),
    };
    let Some((mut h, sheet, view)) = rectangle_view(crop, false) else {
        return;
    };
    // The view is on a second sheet too.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut s = Sheet::new("A-102");
    s.title_block = drift_core::TitleBlock::None;
    s.viewports
        .push(drift_core::Viewport::new(view, V(150.0, 100.0)));
    let other = ed.doc.add_sheet(s);
    ed.commit("Add sheet");
    h.run();
    let placed = |h: &Harness<'_, DriftApp>, sheet: SheetId| {
        let doc = &h.state().drawing.editor.doc;
        doc.placed_views(doc.sheet(sheet).expect("the sheet"))[0].clone()
    };
    let origin = |v: &drift_core::PlacedView| v.frame.at - v.center / v.scale;
    let (was, was_other) = (placed(&h, sheet), placed(&h, other));
    let before = depth(&h);
    fit_frame(&mut h, sheet, view);
    // The cut side stays where it was (the sides it cuts through don't come back whole);
    // the others close in to 5 mm of paper from the rectangle.
    let now = h.state().drawing.editor.doc.view(view).unwrap().crop();
    assert!((now.min - V(500.0, -50.0)).length() < 1e-6, "{now:?}");
    assert!((now.max - V(1050.0, 550.0)).length() < 1e-6, "{now:?}");
    let on = placed(&h, sheet);
    assert!(was.frame.bounds().contains(&on.frame.bounds()), "{on:?}");
    assert!((origin(&on) - origin(&was)).length() < 1e-9, "it stays put");
    // The crop is the view's: the other sheet shows the same, about its frame's middle
    // there, as when a handle is dragged.
    let there = placed(&h, other);
    assert!((there.frame.size - on.frame.size).length() < 1e-9);
    assert_eq!(there.frame.at, was_other.frame.at);
    assert_eq!(depth(&h), before + 1, "one undo step for both");
    h.state_mut().undo();
    h.run();
    assert_eq!((placed(&h, sheet), placed(&h, other)), (was, was_other));
}

#[test]
fn a_typed_place_or_size_stops_at_the_border() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    pick(&mut h, sheet, &[1], 1);
    let area = {
        let doc = &h.state().drawing.editor.doc;
        drift_draft::sheet::drawing_area(doc.sheet(sheet).expect("the sheet"))
    };
    let was = frames(&h, sheet)[1];
    // A slip of the keys: it goes as far as the border, as a dragged view does.
    type_on_row(&mut h, "X", "100000");
    let now = frames(&h, sheet)[1];
    assert!((now.max.x - area.max.x).abs() < 1e-9, "{now:?} {area:?}");
    assert!((now.size() - was.size()).length() < 1e-9);
    type_on_row(&mut h, "Y", "-5");
    let now = frames(&h, sheet)[1];
    assert!((now.min.y - area.min.y).abs() < 1e-9, "{now:?} {area:?}");
    // In the corner there is no room to grow about its middle; moved in, it grows as far
    // as the nearer edge.
    type_on_row(&mut h, "Height", "900000");
    assert!((frames(&h, sheet)[1].size() - was.size()).length() < 1e-9);
    type_on_row(&mut h, "Y", "40");
    type_on_row(&mut h, "Height", "900000");
    let now = frames(&h, sheet)[1];
    assert!((now.min.y - area.min.y).abs() < 1e-9, "{now:?} {area:?}");
    assert!((now.size().y - 80.0).abs() < 1e-9, "{now:?}");
    assert!(area.contains(&now));
}

/// Press on `from` and drag by `by` in six steps, the button still down at the end.
fn drag_out(h: &mut Harness<'_, DriftApp>, from: Pos2, by: egui::Vec2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + by * (k as f32 / 6.0));
        h.run();
    }
}

#[test]
fn a_view_dragged_beside_two_others_stops_where_the_gaps_are_even() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    // In a row, their middles level: the first two 43 mm apart, the third 9 mm too far.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let views = ed.doc.placed_views(ed.doc.sheet(sheet).unwrap());
    for (k, x) in [(0, 60.0), (1, 153.0), (2, 265.0)] {
        let mut v = views[k].clone();
        v.frame.at = V(x, 200.0);
        ed.doc.set_placed_view(sheet, k, &v);
    }
    ed.commit("Row");
    h.run();
    h.run();
    let was = frames(&h, sheet);
    let gap = was[1].min.x - was[0].max.x;
    assert!((gap - 43.0).abs() < 1e-9 && was[2].min.x - was[1].max.x > gap + 5.0);
    let zoom = h.state().drawing.view.preview.zoom;
    let rect = h.state().drawing.view.canvas_rect;
    let from = h.state().paper_to_preview(rect, was[2].center());
    // Dragged left to within two points of the spot.
    let to = was[1].max.x + gap;
    let by = egui::vec2(((to - was[2].min.x) as f32) * zoom + 2.0, 0.0);
    drag_out(&mut h, from, by);
    let guides = h.state().drawing.view.view_guides.clone();
    let g = guides
        .iter()
        .find(|g| g.gaps.is_some())
        .expect("a gap guide");
    // The marks span the two gaps, along the row.
    let marks = g.gap_marks().unwrap();
    assert!((marks[0].0.x - was[0].max.x).abs() < 1e-6, "{marks:?}");
    assert!((marks[0].1.x - was[1].min.x).abs() < 1e-6, "{marks:?}");
    assert!((marks[1].0.x - was[1].max.x).abs() < 1e-6, "{marks:?}");
    assert!((marks[1].1.x - to).abs() < 1e-6, "{marks:?}");
    assert!(marks.iter().all(|(a, b)| a.y == b.y), "{marks:?}");
    button(&h, from + by, false);
    h.run();
    h.run();
    let now = frames(&h, sheet);
    assert!((now[2].min.x - to).abs() < 1e-6, "{:?}", now[2]);
    assert!(h.state().drawing.view.view_guides.is_empty());
}

#[test]
fn escape_gives_up_a_note_drag_with_its_guides_and_ctrl_frees_it() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    let first = add_note(&mut h, sheet, "SEE A", V(180.0, 60.0));
    let second = add_note(&mut h, sheet, "CHECK ALL SIZES ON SITE", V(215.0, 40.0));
    let (a, b) = (note_box(&h, sheet, first), note_box(&h, sheet, second));
    let zoom = h.state().drawing.view.preview.zoom;
    let rect = h.state().drawing.view.canvas_rect;
    let from = h.state().paper_to_preview(rect, b.center());
    let before = depth(&h);
    let by = egui::vec2(-((b.min.x - a.min.x) as f32) * zoom + 2.0, 9.0);
    // Snapped, a guide shows; Esc puts the note back and takes the guide away.
    drag_out(&mut h, from, by);
    assert!(!h.state().drawing.view.view_guides.is_empty());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().drawing.view.view_guides.is_empty());
    assert_eq!(note_at(&h, sheet, second), V(215.0, 40.0));
    button(&h, from + by, false);
    h.run();
    h.run();
    assert!(h.state().drawing.view.view_guides.is_empty());
    assert_eq!(
        (note_at(&h, sheet, second), depth(&h)),
        (V(215.0, 40.0), before)
    );
    // With Ctrl held it goes where it is dragged: no guide, and two points off the edge.
    drag_out(&mut h, from, by * 0.5);
    h.event(Event::ModifiersChanged(EguiModifiers::COMMAND));
    h.hover_at(from + by);
    h.run();
    h.run();
    assert!(h.state().drawing.view.view_guides.is_empty());
    button(&h, from + by, false);
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
    let now = note_box(&h, sheet, second);
    let off = now.min.x - a.min.x;
    assert!((off - f64::from(2.0 / zoom)).abs() < 0.05, "{off} {zoom}");
    assert_eq!(depth(&h), before + 1);
}

#[test]
fn a_dragged_sheet_note_snaps_to_another_notes_left_edge() {
    let Some((mut h, sheet)) = three_views() else {
        return;
    };
    // Two notes clear of the views, the second (the longer) under the first and starting
    // some way to its right.
    let first = add_note(&mut h, sheet, "SEE A", V(180.0, 60.0));
    let second = add_note(&mut h, sheet, "CHECK ALL SIZES ON SITE", V(215.0, 40.0));
    let (a, b) = (note_box(&h, sheet, first), note_box(&h, sheet, second));
    let apart = b.min.x - a.min.x;
    assert!(apart > 5.0, "{a:?} {b:?}");
    let zoom = h.state().drawing.view.preview.zoom;
    let rect = h.state().drawing.view.canvas_rect;
    let from = h.state().paper_to_preview(rect, b.center());
    let before = depth(&h);
    // Dragged left to within two points of the first's left edge, and down a little.
    let by = egui::vec2(-(apart as f32) * zoom + 2.0, 9.0);
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(from + by * (k as f32 / 6.0));
        h.run();
    }
    // Its left edge is on the first's, and a guide shows it.
    let guides = h.state().drawing.view.view_guides.clone();
    assert!(
        guides
            .iter()
            .any(|g| g.vertical && g.gaps.is_none() && (g.at - a.min.x).abs() < 0.05),
        "{guides:?}"
    );
    button(&h, from + by, false);
    h.run();
    h.run();
    let now = note_box(&h, sheet, second);
    assert!((now.min.x - a.min.x).abs() < 0.05, "{now:?} {a:?}");
    // (Unsnapped, it would be two points off: far more than that.)
    assert!(f64::from(2.0 / zoom) > 0.2);
    let moved = note_at(&h, sheet, second);
    assert!(
        (moved.y - (40.0 - 9.0 / f64::from(zoom))).abs() < 1e-6,
        "{moved:?}"
    );
    assert_eq!(note_at(&h, sheet, first), V(180.0, 60.0), "the other stays");
    assert_eq!(depth(&h), before + 1, "one undo step");
    assert!(h.state().drawing.view.view_guides.is_empty());
    h.state_mut().undo();
    h.run();
    assert_eq!(
        (note_at(&h, sheet, second), depth(&h)),
        (V(215.0, 40.0), before)
    );
}
