//! Locking and grouping what is on a sheet.

use std::collections::BTreeSet;

use drift_core::{Sheet, SheetAnnotation, SheetAnnotationId};

use super::sheet_annotations::{V, click, depth, drag, on_paper, on_sheet};
use super::*;
use crate::app::palette::Command;
use crate::sheet_notes::tests::Plan;

fn sheet<'a>(h: &'a Harness<'_, DriftApp>, p: &Plan) -> &'a Sheet {
    h.state().drawing.editor.doc.sheet(p.sheet).unwrap()
}

fn run(h: &mut Harness<'_, DriftApp>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, command);
    h.run();
    h.run();
}

/// A note on the paper at each of `at`, below the view.
fn notes<const N: usize>(
    h: &mut Harness<'_, DriftApp>,
    p: &Plan,
    at: [DVec2; N],
) -> [SheetAnnotationId; N] {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let ids = at.map(|at| {
        let note = SheetAnnotation::note("NOTE", at);
        ed.doc.add_sheet_annotation(p.sheet, note).unwrap()
    });
    ed.commit("Notes");
    h.run();
    h.run();
    ids
}

fn place(h: &Harness<'_, DriftApp>, p: &Plan, id: SheetAnnotationId) -> DVec2 {
    match &sheet(h, p).annotations[&id] {
        SheetAnnotation::Note { at, .. } => *at,
        other => panic!("{other:?}"),
    }
}

/// Where the view can be taken hold of: in its frame, off its line.
const ON_VIEW: DVec2 = DVec2::new(200.0, 175.0);

#[test]
fn a_locked_view_does_not_move_nudge_or_delete() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, ON_VIEW);
    click(&mut h, at);
    h.run();
    run(&mut h, Command::LockOnSheet(true));
    let was = placed(&h, p.sheet);
    let steps = depth(&h);
    let same = |h: &Harness<'_, DriftApp>, what: &str| {
        assert_eq!(placed(h, p.sheet), was, "{what}");
        assert_eq!(depth(h), steps, "{what}");
    };
    // Dragged, by its middle and by its edge.
    for (from, what) in [
        (ON_VIEW, "dragged"),
        (
            was[0].frame.at + V(was[0].frame.size.x * 0.5, 0.0),
            "resized",
        ),
    ] {
        let (a, b) = (on_paper(&h, from), on_paper(&h, from + V(-20.0, -15.0)));
        drag(&mut h, a, b);
        h.run();
        same(&h, what);
    }
    save_png("drift_ui_locked_view.png", &mut h);
    click(&mut h, at);
    h.run();
    h.key_press(egui::Key::ArrowRight);
    h.run();
    same(&h, "nudged");
    h.key_press(egui::Key::Delete);
    h.run();
    same(&h, "deleted");
    run(&mut h, Command::Cut);
    same(&h, "cut");
    run(&mut h, Command::RemoveFromSheet);
    same(&h, "taken off");
    h.state_mut().move_view_to_sheet(p.sheet, 0, p.other);
    h.run();
    same(&h, "moved to another sheet");
    h.state_mut().frame_picked_view(p.sheet, true);
    h.run();
    same(&h, "made to fill the sheet");
    // Its scale can still be set. Unlocked, it moves and goes.
    let mut view = was[0].clone();
    view.scale = 20.0;
    view.frame.size *= 0.5;
    let on = sheet(&h, &p).clone();
    h.state_mut()
        .update_sheet(p.sheet, on, Some((0, view)), false);
    h.run();
    assert_eq!(placed(&h, p.sheet)[0].scale, 20.0);
    click(&mut h, at);
    h.run();
    run(&mut h, Command::LockOnSheet(false));
    h.key_press(egui::Key::ArrowRight);
    h.run();
    assert_eq!(
        placed(&h, p.sheet)[0].frame.at,
        was[0].frame.at + V(1.0, 0.0)
    );
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(placed(&h, p.sheet).is_empty());
}

#[test]
fn a_click_on_one_of_a_group_moves_the_note_and_the_view_together() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let [note, other] = notes(&mut h, &p, [V(90.0, 60.0), V(250.0, 60.0)]);
    let both: (BTreeSet<usize>, BTreeSet<_>) = ([0].into(), [note].into());
    let pick = |h: &mut Harness<'_, DriftApp>, at: DVec2| {
        let at = on_paper(h, at);
        click(h, at);
        h.run();
    };
    pick(&mut h, ON_VIEW);
    h.state_mut().pick_sheet_annotations([note].into());
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::G);
    h.run();
    assert_eq!(sheet(&h, &p).groups.len(), 1);
    let was = (placed(&h, p.sheet)[0].frame.at, place(&h, &p, note));
    // A click on either picks both; on the paper, neither.
    pick(&mut h, V(20.0, 20.0));
    assert_eq!(h.state().sheet_picks(), Default::default());
    pick(&mut h, V(250.0, 60.0));
    assert_eq!(h.state().sheet_picks(), (BTreeSet::new(), [other].into()));
    for at in [V(90.0, 60.0), ON_VIEW] {
        pick(&mut h, V(20.0, 20.0));
        pick(&mut h, at);
        assert_eq!(h.state().sheet_picks(), both, "{at:?}");
    }
    // Dragged by either, unpicked at first, both go; and nudged.
    let mut gone = DVec2::ZERO;
    for from in [V(90.0, 60.0), ON_VIEW] {
        pick(&mut h, V(20.0, 20.0));
        let steps = depth(&h);
        let (a, b) = (
            on_paper(&h, from + gone),
            on_paper(&h, from + gone + V(17.0, -13.0)),
        );
        drag(&mut h, a, b);
        h.run();
        h.run();
        let now = (placed(&h, p.sheet)[0].frame.at, place(&h, &p, note));
        let by = now.0 - was.0;
        assert!((by - gone).length() > 5.0, "{from:?}: {by:?}");
        assert!((now.1 - was.1).distance(by) < 1e-6, "{from:?}: {now:?}");
        assert_eq!(depth(&h), steps + 1);
        gone = by;
    }
    h.key_press(egui::Key::ArrowUp);
    h.run();
    let now = (placed(&h, p.sheet)[0].frame.at, place(&h, &p, note));
    assert!((now.0 - was.0).distance(gone + V(0.0, 1.0)) < 1e-6);
    assert!((now.1 - was.1).distance(gone + V(0.0, 1.0)) < 1e-6);
    assert_eq!(place(&h, &p, other), V(250.0, 60.0));
    save_png("drift_ui_sheet_group.png", &mut h);
    // Ctrl takes both out of the pick, and puts both in.
    let toggle = |h: &mut Harness<'_, DriftApp>, at: DVec2| {
        let at = on_paper(h, at);
        super::layer_panel::click(h, at, EguiModifiers::COMMAND);
        h.run();
    };
    toggle(&mut h, now.1);
    assert_eq!(h.state().sheet_picks(), Default::default());
    toggle(&mut h, now.1);
    assert_eq!(h.state().sheet_picks(), both);
    // One of them locked, neither moves; and unlocked, they go together.
    let mut s = sheet(&h, &p).clone();
    s.locked.insert(drift_core::SheetItem::Annotation(note));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_sheet(p.sheet, s);
    ed.commit("Lock");
    h.run();
    h.key_press(egui::Key::ArrowUp);
    h.run();
    assert_eq!(placed(&h, p.sheet)[0].frame.at, now.0);
    h.key_press(egui::Key::Delete);
    h.run();
    assert_eq!(placed(&h, p.sheet).len(), 1);
    pick(&mut h, now.1);
    run(&mut h, Command::LockOnSheet(false));
    h.key_press(egui::Key::Delete);
    h.run();
    assert!(placed(&h, p.sheet).is_empty());
    assert_eq!(
        sheet(&h, &p).annotations.keys().collect::<Vec<_>>(),
        [&other]
    );
    assert!(sheet(&h, &p).groups.is_empty());
}

/// Notes grouped are picked by a box round one of them, copied as a group, and apart again
/// once ungrouped; a locked note keeps its place while its text is changed.
#[test]
fn grouped_notes_are_boxed_copied_and_ungrouped() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let [one, two] = notes(&mut h, &p, [V(90.0, 60.0), V(250.0, 60.0)]);
    h.state_mut().pick_sheet_annotations([one, two].into());
    h.run();
    run(&mut h, Command::Group);
    let (a, b) = (on_paper(&h, V(60.0, 75.0)), on_paper(&h, V(130.0, 45.0)));
    drag(&mut h, a, b);
    h.run();
    assert_eq!(h.state().sheet_picks().1, [one, two].into());
    run(&mut h, Command::Copy);
    run(&mut h, Command::PasteInPlace);
    let s = sheet(&h, &p);
    assert_eq!((s.annotations.len(), s.groups.len()), (4, 2));
    let at = on_paper(&h, V(20.0, 20.0));
    click(&mut h, at);
    h.state_mut().pick_sheet_annotations([one, two].into());
    h.run();
    run(&mut h, Command::Ungroup);
    assert_eq!(sheet(&h, &p).groups.len(), 1, "the copies' own");
    h.state_mut().pick_sheet_annotation(Some(one));
    h.run();
    run(&mut h, Command::LockOnSheet(true));
    assert_eq!(sheet(&h, &p).locked.len(), 1);
    let was = sheet(&h, &p).annotations[&one].clone();
    let mut to = SheetAnnotation::note("MOVED", V(10.0, 10.0));
    to = h.state_mut().kept_in_place(p.sheet, one, to);
    let (SheetAnnotation::Note { at, text, .. }, SheetAnnotation::Note { at: before, .. }) =
        (to, was)
    else {
        panic!("notes");
    };
    assert_eq!((at, text.as_str()), (before, "MOVED"));
}
