//! File → Update 3D views…: a model's changed file read again, what it comes to said first, and
//! the views changed in place in one undo step.

use super::import::drop_file;
use super::{harness as plain_harness, harness_sized as plain_harness_sized, *};
use crate::app::document::Picking;
use crate::commands::{Command, spec};
use drift_core::{Constraint, ConstraintId};
use drift_io::model::Side;

const BRACKET: &[u8] = include_bytes!("../../../drift-io/src/testdata/bracket.stl");

fn harness() -> Option<Harness<'static, DriftApp>> {
    let mut h = plain_harness()?;
    h.state_mut().model_views = true;
    Some(h)
}

/// The bracket, all that is right of its middle `by` further right.
fn wider(by: f32) -> Vec<u8> {
    let mut stl = BRACKET.to_vec();
    for facet in stl[84..].as_chunks_mut::<50>().0 {
        for corner in facet[12..48].as_chunks_mut::<12>().0 {
            let x = f32::from_le_bytes([corner[0], corner[1], corner[2], corner[3]]);
            let x = if x > 32.0 { x + by } else { x };
            corner[..4].copy_from_slice(&x.to_le_bytes());
        }
    }
    stl
}

/// An OBJ file of one part made of boxes, each from its lowest corner to its highest: across,
/// up, and towards the front, as such files are.
fn boxes(boxes: &[([f64; 3], [f64; 3])]) -> String {
    let mut text = String::from("o Part\n");
    for (k, (lo, hi)) in boxes.iter().enumerate() {
        for i in 0..8 {
            let at = |n: usize| if i >> n & 1 == 0 { lo[n] } else { hi[n] };
            text.push_str(&format!("v {} {} {}\n", at(0), at(1), at(2)));
        }
        for face in [
            [1, 3, 4, 2],
            [5, 6, 8, 7],
            [1, 2, 6, 5],
            [3, 7, 8, 4],
            [1, 5, 7, 3],
            [2, 4, 8, 6],
        ] {
            let [a, b, c, d] = face.map(|v| v + 8 * k);
            text.push_str(&format!("f {a} {b} {c} {d}\n"));
        }
    }
    text
}

fn folder(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-ui-update-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The views of a file dropped on the window, drawn as the dialog offers.
fn import(h: &mut Harness<'_, DriftApp>, path: &std::path::Path) {
    drop_file(h, path);
    h.run_steps(8);
    h.get_by_label("Draw views").click();
    h.run_steps(5);
    assert_eq!(h.state().drawing.editor.doc.models().count(), 1);
}

/// Run the command, and wait for the file it reads.
fn update(h: &mut Harness<'_, DriftApp>) {
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    for _ in 0..500 {
        h.run_steps(1);
        if h.state().model_update.is_some() {
            h.run_steps(8);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("nothing was read");
}

/// The dimension between the leftmost and the rightmost line of the front view.
fn dimensioned(h: &mut Harness<'_, DriftApp>) -> ConstraintId {
    let ed = &mut h.state_mut().drawing.editor;
    let (_, source) = ed.doc.models().next().unwrap();
    let front = source.views.iter().find(|v| v.side == Side::Front.key());
    let mut upright: Vec<_> = front
        .unwrap()
        .curves
        .iter()
        .filter(|c| c.shape.bounds().size().x < 1e-6)
        .collect();
    upright.sort_by(|a, b| {
        let x = |c: &drift_core::ModelCurve| c.shape.bounds().min.x;
        x(a).total_cmp(&x(b))
    });
    let (first, last) = (upright[0].id.unwrap(), upright.last().unwrap().id.unwrap());
    let point = ed.doc.get(first).unwrap().kind.points().next().unwrap();
    let c = Constraint::PointLineDistance {
        point,
        line: last,
        value: 120.0,
    };
    ed.doc.begin();
    let id = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(id, true).unwrap();
    assert!(ed.commit("Dimension"));
    id
}

fn read(h: &Harness<'_, DriftApp>, id: ConstraintId) -> f64 {
    let read = h.state().drawing.editor.dimension_value(id);
    (read.unwrap() * 1e3).round() / 1e3
}

/// Import, dimension, change the file, update, undo.
#[test]
fn a_changed_file_updates_its_views_and_their_dimensions_in_one_step() {
    let Some(mut h) = harness() else { return };
    let dir = folder("flow");
    let path = dir.join("bracket.stl");
    std::fs::write(&path, BRACKET).unwrap();
    import(&mut h, &path);
    let long = dimensioned(&mut h);
    assert_eq!(read(&h, long), 120.0);
    let before = h.state().drawing.editor.doc.clone();
    std::fs::write(&path, wider(10.0)).unwrap();
    update(&mut h);
    save_png("drift_ui_model_update.png", &mut h);
    // It says what will be, and does nothing yet.
    assert!(h.query_by_label("From bracket.stl.").is_some());
    let said = "120 mm \u{2192} 130 mm in the Front view";
    assert!(h.query_by_label(said).is_some());
    assert!(h.query_by_label("Nothing on them is lost.").is_some());
    assert_eq!(h.state().drawing.editor.doc, before);
    h.get_by_label("Update views").click();
    h.run();
    assert!(h.state().model_update.is_none());
    assert_eq!(read(&h, long), 130.0);
    let status = h.state().status.as_ref().unwrap().text.clone();
    assert!(
        status.starts_with("Updated the views from bracket.stl: "),
        "{status}"
    );
    save_png("drift_ui_model_updated.png", &mut h);
    // The file is in no saved drawing's text, only its name.
    let text = drift_io::save(&h.state().drawing.editor.doc, &Default::default());
    assert!(text.contains("bracket.stl") && !text.contains("drift-ui-update"));
    // Run again, there is nothing to do.
    update(&mut h);
    assert!(h.query_by_label("The views are up to date.").is_some());
    h.get_by_label("Update views").click();
    h.run();
    assert!(
        h.state().model_update.is_some(),
        "there is nothing to click for"
    );
    h.get_by_label("Cancel").click();
    h.run();
    // One undo has it as it was.
    assert!(h.state_mut().drawing.editor.undo());
    assert_eq!(h.state().drawing.editor.doc, before);
    assert_eq!(read(&h, long), 120.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_cannot_be_kept_is_named_and_cancel_changes_nothing() {
    let Some(mut h) = harness() else { return };
    let dir = folder("lost");
    let path = dir.join("part.obj");
    let step = |high: bool| {
        let all = [
            ([0.0; 3], [100.0, 20.0, 40.0]),
            ([0.0, 20.0, 0.0], [30.0, 60.0, 40.0]),
        ];
        boxes(if high { &all } else { &all[..1] })
    };
    std::fs::write(&path, step(true)).unwrap();
    import(&mut h, &path);
    // From the tower's side to the end.
    let ed = &mut h.state_mut().drawing.editor;
    let (_, source) = ed.doc.models().next().unwrap();
    let front = source.views.iter().find(|v| v.side == "front").unwrap();
    let at = |x: f64| {
        let it = front.curves.iter().find(|c| {
            let b = c.shape.bounds();
            b.size().x < 1e-6 && (b.min.x - x).abs() < 1e-6
        });
        it.unwrap().id.unwrap()
    };
    let (tower, end) = (at(-20.0), at(50.0));
    let point = ed.doc.get(tower).unwrap().kind.points().next().unwrap();
    ed.doc.begin();
    let c = Constraint::PointLineDistance {
        point,
        line: end,
        value: 70.0,
    };
    let to_tower = ed.doc.add_constraint(c).unwrap();
    ed.doc.set_driven(to_tower, true).unwrap();
    assert!(ed.commit("Dimension"));
    let before = h.state().drawing.editor.doc.clone();
    std::fs::write(&path, step(false)).unwrap();
    update(&mut h);
    save_png("drift_ui_model_update_lost.png", &mut h);
    let said = "The dimension 70 mm in the Front view";
    assert!(h.query_by_label(said).is_some());
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().model_update.is_none());
    assert_eq!(h.state().drawing.editor.doc, before);
    // A file that isn't a model, or can't be read, changes nothing and says why.
    for (name, bytes, why) in [
        ("part.obj", &b"not a model"[..], "Could not use part.obj"),
        ("notes.txt", &b"v 0 0 0"[..], "isn't a 3D model"),
    ] {
        let of = h.state().drawing.id;
        h.state_mut().picking = Some(Picking::Model { of });
        h.state().files.deliver(drift_platform::FileEvent::Opened {
            name: name.into(),
            path: None,
            time: None,
            contents: bytes.to_vec(),
        });
        h.run_steps(3);
        assert!(h.state().model_update.is_none());
        let status = h.state().status.as_ref().unwrap().text.clone();
        assert!(status.contains(why), "{status}");
        assert_eq!(h.state().drawing.editor.doc, before);
    }
    // Moved elsewhere, it is asked for.
    std::fs::remove_file(&path).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().run_command(&ctx, Command::UpdateModelViews);
    let of = h.state().drawing.id;
    assert_eq!(h.state().picking, Some(Picking::Model { of }));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_in_another_unit_is_told_and_put_right() {
    let Some(mut h) = harness() else { return };
    let dir = folder("unit");
    let path = dir.join("part.obj");
    let block = |by: f64| boxes(&[([0.0; 3], [100.0 * by, 20.0 * by, 40.0 * by])]);
    std::fs::write(&path, block(1.0)).unwrap();
    import(&mut h, &path);
    std::fs::write(&path, block(0.1)).unwrap();
    update(&mut h);
    assert!(
        h.query_by_label_contains("0.1 times as large as it was")
            .is_some()
    );
    save_png("drift_ui_model_update_unit.png", &mut h);
    h.state_mut().model_update.as_mut().unwrap().unit_mm = 10.0;
    h.run();
    assert!(h.query_by_label("The views are up to date.").is_some());
    let report = h.state().model_update.as_ref().unwrap().report();
    assert!(report.unwrap().unwrap().is_nothing());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_command_is_there_with_the_experiment_and_a_model_only() {
    let Some(mut h) = plain_harness() else { return };
    let when = spec(Command::UpdateModelViews).unwrap().when;
    assert!(!when.holds(h.state_mut()));
    h.get_by_label("File").click();
    h.run();
    assert!(h.query_by_label("Update 3D views…").is_none());
    h.key_press(egui::Key::Escape);
    h.run();
    h.state_mut().model_views = true;
    assert!(!when.holds(h.state_mut()), "nothing to update");
    h.get_by_label("File").click();
    h.run();
    assert!(h.query_by_label("Update 3D views…").is_some());
    h.key_press(egui::Key::Escape);
    h.run();
    h.state_mut().begin_model("bracket.stl", BRACKET, None, 0.0);
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    assert!(when.holds(h.state_mut()));
    h.state_mut().model_views = false;
    assert!(!when.holds(h.state_mut()));
}

/// The buttons are in reach in a small window, however much there is to say.
#[test]
fn the_dialog_fits_a_small_window() {
    let Some(mut h) = plain_harness_sized(480.0, 360.0) else {
        return;
    };
    h.state_mut().model_views = true;
    let text = boxes(&[
        ([0.0; 3], [100.0, 20.0, 40.0]),
        ([0.0, 20.0, 0.0], [30.0, 60.0, 40.0]),
    ]);
    h.state_mut()
        .begin_model("part.obj", text.as_bytes(), None, 0.0);
    h.run();
    h.get_by_label("Draw views").click();
    h.run();
    // Thirty dimensions, all on what will be gone.
    let ed = &mut h.state_mut().drawing.editor;
    let (_, source) = ed.doc.models().next().unwrap();
    let ids: Vec<_> = source.views[0].curves.iter().filter_map(|c| c.id).collect();
    ed.doc.begin();
    for k in 0..30 {
        let line = ids[k % ids.len()];
        let p = ed.doc.get(line).unwrap().kind.points().next().unwrap();
        let q = ed.doc.add_point(DVec2::new(300.0 + k as f64, 40.0));
        let c = Constraint::Distance {
            a: p,
            b: q,
            value: 1.0,
        };
        let id = ed.doc.add_constraint(c).unwrap();
        ed.doc.set_driven(id, true).unwrap();
    }
    assert!(ed.commit("Dimensions"));
    let other = boxes(&[([-900.0; 3], [-870.0; 3])]);
    h.state_mut()
        .read_model_update("part.obj", None, other.as_bytes())
        .unwrap();
    h.run_steps(8);
    save_png("drift_ui_model_update_small.png", &mut h);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 360.0));
    for name in ["Update views", "Cancel", "Another file…", "Copy"] {
        let rect = h.get_by_label(name).rect();
        assert!(window.contains_rect(rect), "{name}: {rect:?}");
    }
    h.get_by_label("Update views").click();
    h.run();
    let status = h.state().status.as_ref().unwrap().text.clone();
    assert!(status.contains("couldn't be kept"), "{status}");
}

/// The drawing keeps where an imported model's file is: a changed file is seen, said, and read
/// from there without being asked for, also by a Drift that was started since.
#[test]
fn an_imported_models_file_is_kept_and_watched() {
    let Some(mut h) = harness() else {
        return;
    };
    let dir = folder("watched");
    let path = dir.join("part.obj");
    let narrow = boxes(&[([0.0; 3], [100.0, 20.0, 40.0])]);
    std::fs::write(&path, &narrow).unwrap();
    import(&mut h, &path);
    let (id, kept) = {
        let (id, m) = h.state().drawing.editor.doc.models().next().unwrap();
        (id, m.relative.clone())
    };
    let whole = std::path::absolute(&path).unwrap();
    // (The drawing was never saved: there is no folder to say it from. Where it was read is
    // known for as long as Drift runs.)
    assert_eq!(kept, "");
    assert_eq!(h.state().model_file(id), Some(whole.clone()));
    // Saved beside it, the drawing says where the file is from there, and never the folder.
    let drawing = dir.join("Part.drift");
    h.state_mut().drawing.file.path = Some(drawing.clone());
    // As it was drawn, nothing is said.
    h.state_mut().look_at_model_files_now();
    assert!(h.state().changed_model().is_none());
    h.run();
    assert!(h.query_by_label("Model changed").is_none());
    // Changed, it is said once, and the status bar has the update.
    let wide = boxes(&[([0.0; 3], [140.0, 20.0, 40.0])]);
    std::fs::write(&path, &wide).unwrap();
    h.state_mut().status_next = None;
    h.state_mut().look_at_model_files_now();
    assert_eq!(h.state().changed_model().map(|(id, _)| id), Some(id));
    let said = h.state().status_next.clone().unwrap_or_default();
    assert!(said.contains("part.obj has changed"), "{said}");
    h.state_mut().status_next = None;
    h.state_mut().look_at_model_files_now();
    assert_eq!(h.state().status_next, None);
    // A Drift started since has only what the drawing says: as of the last update, where the
    // file is from the drawing's folder.
    h.state_mut().model_paths = Default::default();
    assert_eq!(h.state().model_file(id), None, "not known yet");
    let again = h.state_mut().located(
        drift_io::model::ModelFile::new("part.obj", wide.as_bytes()),
        Some(&path),
    );
    assert_eq!(again.relative, "part.obj");
    {
        let ed = &mut h.state_mut().drawing.editor;
        let mut m = ed.doc.model(id).unwrap().clone();
        m.relative = again.relative;
        ed.doc.begin();
        ed.doc.set_model(id, m).unwrap();
        assert!(ed.commit("Where the model is"));
    }
    let text = drift_io::save(&h.state().drawing.editor.doc, &Default::default());
    assert!(text.contains(r#""relative":"part.obj""#) && !text.contains("drift-ui-update"));
    assert_eq!(h.state().model_file(id), Some(whole.clone()));
    h.state_mut().look_at_model_files_now();
    h.run();
    h.get_by_label("Model changed").click();
    h.run();
    h.get_by_label("Update views").click();
    for _ in 0..500 {
        h.run_steps(1);
        if h.state().model_update.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.state().model_update.is_some(), "the file was asked for");
    h.run_steps(8);
    h.get_by_label("Update views").click();
    h.run();
    let size = h.state().drawing.editor.doc.model(id).unwrap().size;
    assert!((size.x - 140.0).abs() < 1e-6, "{size:?}");
    h.state_mut().look_at_model_files_now();
    assert!(h.state().changed_model().is_none());
    h.run();
    assert!(h.query_by_label("Model changed").is_none());
    // A file that has gone is only not found: the views stay, and it is asked for as before.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(h.state().model_file(id), None);
    h.state_mut().look_at_model_files_now();
    assert!(h.state().changed_model().is_none());
    let _ = std::fs::remove_dir_all(dir);
}
