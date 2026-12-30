//! Simplify: the picked curves or the whole drawing, with a line saying what was done.

use std::f64::consts::TAU;

use drift_core::{DVec2, EntityId};

use drift_geom::simplify::Pass;

use super::*;
use crate::commands::Command;

fn run(h: &mut Harness<'_, DriftApp>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, command);
    h.run();
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref();
    status.map(|s| s.text.clone()).unwrap_or_default()
}

fn curves(h: &Harness<'_, DriftApp>) -> usize {
    let doc = &h.state().drawing.editor.doc;
    doc.iter().filter(|(_, e)| !e.kind.is_point()).count()
}

/// Two circles of radius 10 drawn as 32 lines each, at x = 0 and x = 50: the first's lines.
fn two_segmented_circles(h: &mut Harness<'_, DriftApp>) -> Vec<EntityId> {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let mut first = Vec::new();
    for x in [0.0, 50.0] {
        let points: Vec<EntityId> = (0..32)
            .map(|k| {
                let at = DVec2::new(x, 0.0) + DVec2::from_angle(TAU * k as f64 / 32.0) * 10.0;
                ed.doc.add_point(at)
            })
            .collect();
        for k in 0..32 {
            let line = ed.doc.add_line(points[k], points[(k + 1) % 32]).unwrap();
            if x == 0.0 {
                first.push(line);
            }
        }
    }
    assert!(ed.commit_import("Import"));
    first
}

#[test]
fn simplify_cleans_what_is_picked_then_everything_and_undoes_in_one_step() {
    let Some(mut h) = harness() else { return };
    let first = two_segmented_circles(&mut h);
    assert_eq!(curves(&h), 64);
    // Picked: only that circle.
    h.state_mut().drawing.editor.selection = first.into_iter().collect();
    run(&mut h, Command::Simplify);
    assert_eq!(curves(&h), 1 + 32);
    assert!(
        status(&h).starts_with("Simplified: 1 arc made from 32 segments."),
        "{}",
        status(&h)
    );
    // Nothing picked: the rest of the drawing.
    h.state_mut().drawing.editor.selection.clear();
    run(&mut h, Command::Simplify);
    assert_eq!(curves(&h), 2);
    // What changed is kept as it was, to show over the drawing: the 32 segments.
    let from = h.state().simplified_from().expect("the original is shown");
    assert_eq!((from.before.len(), from.hidden), (32, false));
    run(&mut h, Command::SimplifyOriginal);
    assert!(h.state().simplified_from().is_some_and(|s| s.hidden));
    assert_eq!(status(&h), "Original geometry hidden");
    run(&mut h, Command::SimplifyOriginal);
    assert!(h.state().simplified_from().is_some_and(|s| !s.hidden));
    // Nothing left to do, and no undo step for saying so.
    let depth = h.state().drawing.editor.history.undo_depth();
    run(&mut h, Command::Simplify);
    assert_eq!(status(&h), "Nothing to simplify");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), 1 + 32);
    // The drawing changed: the original is no longer shown, and there is none to show.
    assert!(h.state().simplified_from().is_none());
    run(&mut h, Command::SimplifyOriginal);
    assert!(status(&h).starts_with("Nothing to show"), "{}", status(&h));
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), 64);
}

/// A circle of radius 10 in 32 lines whose corners are written to three decimals, and a
/// line in three pieces.
fn rounded_circle_and_pieces(h: &mut Harness<'_, DriftApp>) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let points: Vec<EntityId> = (0..32)
        .map(|k| {
            let p = DVec2::from_angle(TAU * k as f64 / 32.0) * 10.0;
            let round = |v: f64| (v * 1e3).round() / 1e3;
            ed.doc.add_point(DVec2::new(round(p.x), round(p.y)))
        })
        .collect();
    for k in 0..32 {
        ed.doc.add_line(points[k], points[(k + 1) % 32]).unwrap();
    }
    let ends: Vec<EntityId> = [-30.0, -10.0, 5.0, 30.0]
        .iter()
        .map(|x| ed.doc.add_point(DVec2::new(*x, -20.0)))
        .collect();
    for k in 0..3 {
        ed.doc.add_line(ends[k], ends[k + 1]).unwrap();
    }
    assert!(ed.commit_import("Import"));
}

/// The review panel: each pass switched off and on, and the tolerance raised, with the
/// drawing following; Use as drawn puts everything back.
#[test]
fn the_review_panel_changes_what_simplify_does() {
    let Some(mut h) = harness() else { return };
    rounded_circle_and_pieces(&mut h);
    run(&mut h, Command::ZoomToFit);
    let depth = h.state().drawing.editor.history.undo_depth();
    run(&mut h, Command::Simplify);
    // At the tolerance chosen (a ten-thousandth here) the line's pieces are joined; the
    // circle's corners, rounded ten times coarser, are on no one circle.
    assert_eq!(curves(&h), 32 + 1);
    let review = h.state().simplify_review().expect("the panel is open");
    assert_eq!(review.plan.removed(Pass::Join), 2);
    assert_eq!(review.plan.made(Pass::Arcs), 0);
    // Pieces end to end switched off: nothing is left to do, and the step is gone.
    h.get_by_label("Pieces end to end").click();
    h.run();
    assert_eq!(curves(&h), 32 + 3);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
    assert!(
        h.state()
            .simplify_review()
            .is_some_and(|r| r.plan.is_empty())
    );
    assert!(h.state().simplified_from().is_none());
    h.get_by_label("Pieces end to end").click();
    h.run();
    assert_eq!(curves(&h), 32 + 1);
    // A tolerance that covers the rounding: the circle is a circle. One step still.
    let mut options = h.state().simplify_review().unwrap().options;
    options.tolerance = 2e-3;
    h.state_mut().resimplify(options, 0.0);
    h.run();
    assert_eq!(curves(&h), 1 + 1);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    assert_eq!(
        h.state().simplified_from().map(|s| s.before.len()),
        Some(32 + 3)
    );
    save_png("drift_ui_simplify_review.png", &mut h);
    // The original out of sight and back, from the panel.
    h.get_by_label("Show original").click();
    h.run();
    assert!(h.state().simplified_from().is_some_and(|s| s.hidden));
    h.get_by_label("Show original").click();
    h.run();
    // As drawn: every line back, no step, and no panel.
    h.get_by_label("Use as drawn").click();
    h.run();
    assert_eq!(curves(&h), 32 + 3);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
    assert!(h.state().simplify_review().is_none());
    // Keep closes the panel and leaves the drawing simplified; an edit closes it too.
    run(&mut h, Command::Simplify);
    h.get_by_label("Keep").click();
    h.run();
    assert!(h.state().simplify_review().is_none());
    assert_eq!(curves(&h), 32 + 1);
    run(&mut h, Command::Undo);
    run(&mut h, Command::Simplify);
    assert!(h.state().simplify_review().is_some());
    run(&mut h, Command::Undo);
    assert!(h.state().simplify_review().is_none());
    assert_eq!(curves(&h), 32 + 3);
}

/// With the undo history full (each new step forgets the oldest, so it gets no longer), the
/// panel still opens, its switches still work and Use as drawn still puts the drawing back.
#[test]
fn the_review_panel_works_when_the_history_is_full() {
    let Some(mut h) = harness() else { return };
    rounded_circle_and_pieces(&mut h);
    {
        let ed = &mut h.state_mut().drawing.editor;
        for k in 0..drift_core::History::MAX_STEPS + 3 {
            ed.doc.begin();
            ed.doc.add_point(DVec2::new(500.0 + k as f64, 500.0));
            assert!(ed.commit("Point"));
        }
        assert_eq!(ed.history.undo_depth(), drift_core::History::MAX_STEPS);
    }
    run(&mut h, Command::Simplify);
    h.run();
    assert!(h.state().simplify_review().is_some(), "the panel is open");
    assert!(h.state().simplified_from().is_some(), "the original shows");
    assert_eq!(curves(&h), 32 + 1);
    h.get_by_label("Pieces end to end").click();
    h.run();
    assert_eq!(curves(&h), 32 + 3);
    assert!(h.state().simplify_review().is_some());
    h.get_by_label("Pieces end to end").click();
    h.run();
    assert_eq!(curves(&h), 32 + 1);
    // (A Simplify taken back is not there to redo: another took its place.)
    assert!(!h.state().drawing.editor.history.can_redo());
    h.get_by_label("Use as drawn").click();
    h.run();
    assert_eq!(curves(&h), 32 + 3);
    assert!(!h.state().drawing.editor.history.can_redo());
}

/// Simplify with a group open is of that group's curves. Once the group is closed the panel
/// goes: its switches would simplify the whole drawing instead.
#[test]
fn the_review_panel_closes_when_another_group_is_open() {
    let Some(mut h) = harness() else { return };
    rounded_circle_and_pieces(&mut h);
    let group = {
        let ed = &mut h.state_mut().drawing.editor;
        // The line's three pieces as a group; the circle's segments outside it.
        let pieces: Vec<EntityId> = ed
            .doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .skip(32)
            .collect();
        ed.doc.begin();
        let group = ed
            .doc
            .add_group(drift_core::Group {
                name: "Pieces".into(),
                members: pieces.into_iter().collect(),
            })
            .unwrap();
        assert!(ed.commit("Group"));
        ed.open_group = Some(group);
        group
    };
    run(&mut h, Command::Simplify);
    h.run();
    assert_eq!(curves(&h), 32 + 1);
    assert!(h.state().simplify_review().is_some());
    assert_eq!(h.state().drawing.editor.edit_group(), Some(group));
    h.state_mut().drawing.editor.open_group = None;
    h.run();
    assert!(h.state().simplify_review().is_none());
    // The group's Simplify stands, as a step to undo.
    assert_eq!(curves(&h), 32 + 1);
}

/// A DXF in millimetres: a circle of radius 10 as 32 lines, and a line in three pieces.
fn faulty_dxf() -> String {
    let mut entities = String::new();
    let mut line = |a: DVec2, b: DVec2| {
        entities.push_str(&format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.x, a.y, b.x, b.y
        ));
    };
    let at = |k: usize| DVec2::from_angle(TAU * (k % 32) as f64 / 32.0) * 10.0;
    for k in 0..32 {
        line(at(k), at(k + 1));
    }
    for x in [-30.0, -10.0, 5.0] {
        let to = if x == 5.0 {
            30.0
        } else {
            x + if x == -30.0 { 20.0 } else { 15.0 }
        };
        line(DVec2::new(x, -20.0), DVec2::new(to, -20.0));
    }
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// Bring a DXF into the drawing through the drop and import dialogs.
fn import_dxf(h: &mut Harness<'_, DriftApp>, test: &str, text: &str) {
    let dir = std::env::temp_dir().join(format!("drift-ui-simplify-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("file.dxf");
    std::fs::write(&path, text).unwrap();
    super::import::drop_file(h, &path);
    h.get_by_label("Editable geometry").click();
    h.run();
    h.get_by_label("Import").click();
    // (A frame at a time: while the passes land the canvas keeps repainting.)
    for _ in 0..4 {
        h.step();
        if h.state().pending_import.is_none() {
            break;
        }
    }
    assert!(h.state().pending_import.is_none(), "it was imported");
    let _ = std::fs::remove_dir_all(dir);
}

/// A faulty file is cleaned up as it comes in, as a step of its own after the import's: the
/// passes land one after the other, the panel opens, and Undo gives the file as drawn.
#[test]
fn an_imported_file_is_simplified_as_it_arrives() {
    let Some(mut h) = harness() else { return };
    let depth = h.state().drawing.editor.history.undo_depth();
    import_dxf(&mut h, "faulty", &faulty_dxf());
    assert_eq!(curves(&h), 1 + 1, "a circle and a line");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 2);
    let review = h.state().simplify_review().expect("the panel is open");
    assert_eq!(review.plan.removed(Pass::Join), 2);
    assert_eq!(
        (
            review.plan.made(Pass::Arcs),
            review.plan.removed(Pass::Arcs)
        ),
        (1, 31)
    );
    // The originals by pass, in the order they land: the pieces, then the segments.
    let from = h.state().simplified_from().expect("the original is kept");
    let stages: Vec<(Pass, usize)> = from.stages.iter().map(|(p, s)| (*p, s.len())).collect();
    assert_eq!(stages, [(Pass::Join, 3), (Pass::Arcs, 32)]);
    // They are landing now, the first pass first; some frames on, all have landed.
    // The import's own message, then what was done to it.
    assert!(
        status(&h).starts_with("Imported 35 curves")
            && status(&h).contains(" from file.dxf. Simplified: 2 pieces joined"),
        "{}",
        status(&h)
    );
    // The passes wait until the canvas has shown them, then land from that frame on: the
    // clock is not the import's, which may have been at work for seconds.
    assert!(h.state().simplify_landing_waits());
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::ZoomToFit);
    h.step();
    assert!(!h.state().simplify_landing_waits());
    let now = h.ctx.input(|i| i.time);
    assert_eq!(
        h.state().simplify_landing(now).map(|(stage, _)| stage),
        Some(0)
    );
    save_png("drift_ui_simplify_landing.png", &mut h);
    h.run_steps(12);
    let now = h.ctx.input(|i| i.time);
    assert_eq!(h.state().simplify_landing(now), None);
    assert!(h.state().simplify_review().is_some(), "the panel stays");
    // Undo: the file as drawn, and no panel. Undo again: nothing.
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), 32 + 3);
    assert!(h.state().simplify_review().is_none());
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), 0);
}

/// A file with nothing wrong comes in as it always did: one step, no panel, and the
/// import's own message. With the preference off, a faulty one comes in as drawn too.
#[test]
fn a_clean_import_shows_nothing_and_the_preference_turns_it_off() {
    let Some(mut h) = harness() else { return };
    let depth = h.state().drawing.editor.history.undo_depth();
    import_dxf(&mut h, "clean", &super::import::line_dxf(100.0));
    assert_eq!(curves(&h), 1);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    assert!(h.state().simplify_review().is_none());
    assert!(h.state().simplified_from().is_none());
    assert!(!status(&h).contains("implif"), "{}", status(&h));
    run(&mut h, Command::Undo);
    h.state_mut().simplify_imports = false;
    import_dxf(&mut h, "off", &faulty_dxf());
    assert_eq!(curves(&h), 32 + 3);
    assert!(h.state().simplify_review().is_none());
}

/// Repair, in the review panel: the tolerance that mends a drawing made in another program,
/// every kind of fault, and points on their own. Reset goes back; one undo step throughout.
#[test]
fn repair_mends_what_the_chosen_tolerance_leaves() {
    let Some(mut h) = harness() else { return };
    rounded_circle_and_pieces(&mut h);
    // A point on its own.
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(DVec2::new(80.0, 80.0));
    assert!(ed.commit("Point"));
    run(&mut h, Command::ZoomToFit);
    let depth = h.state().drawing.editor.history.undo_depth();
    let lone_points = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.iter()
            .filter(|(id, e)| e.kind.is_point() && doc.users_of(*id).next().is_none())
            .count()
    };
    run(&mut h, Command::Simplify);
    // As chosen: the line's pieces joined, the circle's rounded corners on no one circle,
    // the point left. The panel says Repair would do more.
    assert_eq!((curves(&h), lone_points(&h)), (32 + 1, 1));
    let review = h.state().simplify_review().expect("the panel is open");
    assert!(!review.options.strays);
    assert!(
        h.query_by_label("Repair would make 2 curves of these 35.")
            .is_some()
    );
    h.get_by_label("Repair").click();
    h.run();
    assert_eq!((curves(&h), lone_points(&h)), (1 + 1, 0));
    let review = h.state().simplify_review().expect("the panel stays");
    assert!(review.options.strays);
    assert_eq!(review.strays, 1);
    assert!(
        (review.options.tolerance - 0.06).abs() < 1e-9,
        "{}",
        review.options.tolerance
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    assert!(
        status(&h).contains("1 point on its own removed."),
        "{}",
        status(&h)
    );
    assert!(h.query_by_label("1 point on its own removed.").is_some());
    assert!(
        h.query_by_label("Repair would make 2 curves of these 35.")
            .is_none()
    );
    // Reset: as chosen again, and the point is back.
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!((curves(&h), lone_points(&h)), (32 + 1, 1));
    assert!(!h.state().simplify_review().unwrap().options.strays);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    // Repaired again, then as drawn: everything back, and no step.
    h.get_by_label("Repair").click();
    h.run();
    h.get_by_label("Use as drawn").click();
    h.run();
    assert_eq!((curves(&h), lone_points(&h)), (32 + 3, 1));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
}

/// A DXF in millimetres whose only fault is one Simplify leaves at the tolerance it
/// chooses: a circle of radius 10 as 32 lines, their ends written to three decimals.
fn rounded_circle_dxf() -> String {
    let mut entities = String::new();
    let at = |k: usize| DVec2::from_angle(TAU * (k % 32) as f64 / 32.0) * 10.0;
    for k in 0..32 {
        let (a, b) = (at(k), at(k + 1));
        entities.push_str(&format!(
            "0\nLINE\n8\n0\n10\n{:.3}\n20\n{:.3}\n11\n{:.3}\n21\n{:.3}\n",
            a.x, a.y, b.x, b.y
        ));
    }
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
         0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// A file that comes in made of pieces, with nothing Simplify mends on its own account, is
/// left as drawn (one step), and Repair is offered: the panel opens and the message says
/// what it would do.
#[test]
fn repair_is_offered_for_a_file_that_comes_in_in_pieces() {
    let Some(mut h) = harness() else { return };
    let depth = h.state().drawing.editor.history.undo_depth();
    import_dxf(&mut h, "pieces", &rounded_circle_dxf());
    assert_eq!(curves(&h), 32, "as drawn");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    let review = h.state().simplify_review().expect("the panel is open");
    assert!(review.plan.is_empty());
    assert!(
        status(&h).contains("Repair (in the Simplify panel) would make 1 curve of its 32 curves"),
        "{}",
        status(&h)
    );
    h.run_steps(2);
    h.get_by_label("Repair").click();
    h.run();
    assert_eq!(curves(&h), 1, "a circle");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 2);
    // Undo: the file as drawn.
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), 32);
}

/// A shade of forty ribs on a body, and a square beside them: 200 wide, the square at
/// x = 300.
fn ribbed_shade(h: &mut Harness<'_, DriftApp>) -> Vec<EntityId> {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    fn line(doc: &mut drift_core::Document, a: (f64, f64), b: (f64, f64)) -> EntityId {
        let (a, b) = (
            doc.add_point(DVec2::new(a.0, a.1)),
            doc.add_point(DVec2::new(b.0, b.1)),
        );
        doc.add_line(a, b).unwrap()
    }
    let mut shade = Vec::new();
    for (x, y, w, t) in [(0.0, 0.0, 200.0, 100.0), (0.0, -60.0, 200.0, 60.0)] {
        let c = [(x, y), (x + w, y), (x + w, y + t), (x, y + t)];
        for k in 0..4 {
            shade.push(line(&mut ed.doc, c[k], c[(k + 1) % 4]));
        }
    }
    for k in 1..40 {
        let x = f64::from(k) * 5.0;
        shade.push(line(&mut ed.doc, (x, 0.0), (x, 100.0)));
    }
    // The square beside it, with a cross in it.
    for (a, b) in [
        ((300.0, 0.0), (340.0, 0.0)),
        ((340.0, 0.0), (340.0, 40.0)),
        ((340.0, 40.0), (300.0, 40.0)),
        ((300.0, 40.0), (300.0, 0.0)),
        ((300.0, 0.0), (340.0, 40.0)),
        ((340.0, 0.0), (300.0, 40.0)),
    ] {
        line(&mut ed.doc, a, b);
    }
    assert!(ed.commit_import("Import"));
    shade
}

#[test]
fn reduce_to_outline_leaves_the_large_parts_in_one_step() {
    let Some(mut h) = harness() else { return };
    let shade = ribbed_shade(&mut h);
    run(&mut h, Command::ZoomToFit);
    let all = curves(&h);
    assert_eq!(all, 8 + 39 + 6);
    let depth = h.state().drawing.editor.history.undo_depth();
    // What is picked alone: the shade's ribs go, the square's cross stays.
    h.state_mut().drawing.editor.selection = shade.iter().copied().collect();
    run(&mut h, Command::ReduceToOutline);
    assert_eq!(curves(&h), 5 + 6, "{}", status(&h));
    assert!(
        status(&h).contains("41 closed areas made 2"),
        "{}",
        status(&h)
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), all);
    // Nothing picked: everything. The cross's four small triangles are one square.
    h.state_mut().drawing.editor.selection.clear();
    run(&mut h, Command::ReduceToOutline);
    assert_eq!(curves(&h), 5 + 4, "{}", status(&h));
    // Again: nothing more to take.
    run(&mut h, Command::ReduceToOutline);
    assert!(
        status(&h).starts_with("Nothing to reduce"),
        "{}",
        status(&h)
    );
}

#[test]
fn the_simplify_panel_offers_reduce_to_outline_of_what_it_simplified() {
    let Some(mut h) = harness() else { return };
    let shade = ribbed_shade(&mut h);
    run(&mut h, Command::ZoomToFit);
    h.state_mut().drawing.editor.selection = shade.iter().copied().collect();
    // Simplify joins the body's and the shade's sides end to end; the panel's button keeps
    // that and reduces what it simplified, as a step of its own.
    run(&mut h, Command::Simplify);
    assert!(h.state().simplify_review().is_some());
    let simplified = curves(&h);
    let depth = h.state().drawing.editor.history.undo_depth();
    h.get_by_label("Reduce to outline").click();
    h.run();
    assert!(h.state().simplify_review().is_none());
    assert_eq!(curves(&h), 5 + 6, "{}", status(&h));
    assert!(
        status(&h).starts_with("Reduced to outline"),
        "{}",
        status(&h)
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    run(&mut h, Command::Undo);
    assert_eq!(curves(&h), simplified);
}

#[test]
fn the_outline_panel_says_how_much_detail_stays() {
    let Some(mut h) = harness() else { return };
    ribbed_shade(&mut h);
    run(&mut h, Command::ZoomToFit);
    let all = curves(&h);
    let depth = h.state().drawing.editor.history.undo_depth();
    run(&mut h, Command::ReduceToOutline);
    // The usual detail: the cross in the square goes with the ribs.
    assert_eq!(curves(&h), 5 + 4);
    let review = h.state().outline_review().expect("the panel is open");
    assert_eq!(review.detail, drift_edit::outline::DETAIL);
    assert!(h.query_by_label("45 closed areas made 3.").is_some());
    assert!(h.query_by_label("areas over 2%").is_some());
    // More detail kept: the cross's triangles are a hundredth of the whole each and stay;
    // the ribs are thin, and go whatever the detail. Still one step.
    let now = h.ctx.input(|i| i.time);
    h.state_mut().reduce_again(0.005, now);
    h.run();
    assert_eq!(curves(&h), 5 + 6);
    assert_eq!(h.state().outline_review().unwrap().detail, 0.005);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    assert!(h.query_by_label("areas over 0.5%").is_some());
    // Reset: the usual again.
    h.get_by_label("Reset").click();
    h.run();
    assert_eq!(curves(&h), 5 + 4);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    // As drawn: everything back, no step, the panel closed.
    h.get_by_label("Use as drawn").click();
    h.run();
    assert_eq!(curves(&h), all);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
    assert!(h.state().outline_review().is_none());
    // Anything else done to the drawing closes it.
    run(&mut h, Command::ReduceToOutline);
    assert!(h.state().outline_review().is_some());
    run(&mut h, Command::Undo);
    assert!(h.state().outline_review().is_none());
}
