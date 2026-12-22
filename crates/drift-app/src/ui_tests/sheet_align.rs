//! Views and sheet notes lined up and spaced evenly on a sheet, together: from the palette's
//! commands, the Inspector's buttons and the right-click menu.

use drift_core::{Bounds, Document, Sheet, SheetAnnotation, SheetAnnotationId, SheetId};
use drift_edit::distribute::Axis;

use super::*;
use crate::app::sheet_editor::SheetPick;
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
    rows[1].click();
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
