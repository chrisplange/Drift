//! CAD files Drift can't read (#886): each dropped, opened or picked says what to export
//! instead and changes nothing, and what is dropped with it still opens.

use super::import::{asked, drop_file, drop_files, line_dxf};
use super::*;
use crate::app::import_ui::{ImportAs, import_file, open_file};
use crate::app::other_cad::refusal;

/// Every type listed, whose files it is said to be, and where to export from.
const LISTED: [(&str, &str, &str); 24] = [
    ("step", "STEP", ANY),
    ("stp", "STEP", ANY),
    ("p21", "STEP", ANY),
    ("stpz", "compressed STEP", ANY),
    ("igs", "IGES", ANY),
    ("iges", "IGES", ANY),
    ("x_t", "Parasolid", ANY),
    ("x_b", "Parasolid", ANY),
    ("sat", "ACIS", ANY),
    ("sab", "ACIS", ANY),
    ("jt", "JT", ANY),
    ("ifc", "IFC", ANY),
    ("glb", "glTF", ANY),
    ("gltf", "glTF", ANY),
    ("3mf", "3MF", ANY),
    ("sldprt", "SolidWorks", "SolidWorks"),
    ("sldasm", "SolidWorks", "SolidWorks"),
    ("f3d", "Autodesk Fusion", "Autodesk Fusion"),
    ("ipt", "Autodesk Inventor", "Autodesk Inventor"),
    ("iam", "Autodesk Inventor", "Autodesk Inventor"),
    ("skp", "SketchUp", "SketchUp"),
    ("plasticity", "Plasticity", "Plasticity"),
    ("3dm", "Rhino", "Rhino"),
    ("fcstd", "FreeCAD", "FreeCAD"),
];
/// Where to export a format many programs write from.
const ANY: &str = "a program that opens it";
const TICK: &str = ", and tick Draw views from 3D models in Preferences → Experimental";

fn message(name: &str, what: &str, from: &str, models: bool) -> String {
    let tick = if models { "" } else { TICK };
    format!(
        "Could not open {name}: Drift can't read {what} files. Export it as OBJ or STL from \
         {from}{tick}"
    )
}

/// What is said of a 3D model dropped with other files while those are off.
fn not_on(name: &str) -> String {
    format!("{name} wasn't opened: {}", crate::app::model_ui::OFF)
}

/// Write `contents` to a file of its own for this test, and return its path.
fn file(test: &str, name: &str, contents: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-ui-cad-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

fn sketch() -> String {
    let mut doc = drift_core::Document::new();
    doc.begin();
    let a = doc.add_point(DVec2::ZERO);
    let b = doc.add_point(DVec2::new(40.0, 0.0));
    doc.add_line(a, b).unwrap();
    doc.commit("Line");
    drift_io::save(&doc, &drift_io::Metadata::default())
}

/// What the status bar says, which must be an error.
#[track_caller]
fn error(h: &Harness<'_, DriftApp>) -> String {
    let status = h.state().status.as_ref().expect("a message");
    assert!(status.error, "{}", status.text);
    status.text.clone()
}

/// Every listed type, dropped, opened by its path and picked in File → Open or Import, says
/// what it is and what to export; the drawing, its name and the recent files stay.
#[test]
fn every_listed_type_says_what_to_export_and_changes_nothing() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .import_now("mine.dxf", line_dxf(30.0).into_bytes(), 0.0);
    h.run();
    let doc = h.state().drawing.editor.doc.clone();
    let undo = h.state().drawing.editor.history.recorded();
    let name = h.state().drawing.file.name.clone();
    let recent = h.state().recent.clone();
    for models in [false, true] {
        h.state_mut().model_views = models;
        for (ext, what, from) in LISTED {
            for ext in [ext.to_owned(), ext.to_uppercase()] {
                let part = format!("my part.v2.{ext}");
                let path = file("listed", &part, b"not for Drift");
                let said = message(&part, what, from, models);
                for way in ["dropped", "opened", "picked to open", "picked to import"] {
                    h.state_mut().status = None;
                    match way {
                        "dropped" => drop_file(&mut h, &path),
                        "opened" => h.state_mut().open_file(path.clone()),
                        _ => {
                            h.state_mut().import_as =
                                (way == "picked to import").then_some(ImportAs::Geometry);
                            h.state().files.open_path(&path);
                        }
                    }
                    h.run_steps(2);
                    assert_eq!(error(&h), said, "{way}");
                    let app = h.state();
                    assert!(app.dropped.is_none() && app.pending_import.is_none());
                    assert!(app.pending_model.is_none() && app.import_as.is_none());
                    assert_eq!(app.drawing.editor.doc, doc, "{part} {way}");
                    assert_eq!(app.drawing.editor.history.recorded(), undo);
                    assert_eq!(app.drawing_count(), 1);
                    assert_eq!(app.drawing.file.name, name);
                    assert_eq!(app.recent, recent);
                }
                let _ = std::fs::remove_file(&path);
            }
        }
        if !models {
            save_png("drift_ui_other_cad.png", &mut h);
        }
    }
}

/// A picture of a kind Drift can't place says what to do instead, and a file of no kind Drift knows what it does open:
/// neither is read as a drawing and said to be a bad one.
#[test]
fn a_picture_and_an_unknown_file_say_what_to_do() {
    let Some(mut h) = harness() else { return };
    let photo = file("pictures", "Site photo.WebP", b"RIFF");
    let notes = file("pictures", "notes.txt", b"not a drawing");
    let bak = file("pictures", "Plan.drift.bak", b"{ broken");
    drop_file(&mut h, &photo);
    h.run_steps(2);
    let picture = "Could not open Site photo.WebP: Drift places PNG and JPEG pictures. Save it as \
                   one of those";
    assert_eq!(error(&h), picture);
    drop_file(&mut h, &notes);
    h.run_steps(2);
    let unknown = "Could not open notes.txt: Drift opens Drift, DWG, DXF, SVG, PDF and \
                   Illustrator files";
    assert_eq!(error(&h), unknown);
    // A copy of a drawing that is damaged says what is wrong with it.
    drop_file(&mut h, &bak);
    h.run_steps(2);
    let said = error(&h);
    assert!(
        said.starts_with("Could not open Plan.drift.bak: "),
        "{said}"
    );
    assert!(!said.contains("Illustrator"), "{said}");
    assert!(h.state().drawing.editor.doc.is_empty());
    for p in [photo, notes, bak] {
        let _ = std::fs::remove_file(p);
    }
}

/// None of them is offered in a file picker, and no file Drift reads is refused.
#[test]
fn listed_types_are_not_offered_and_what_drift_reads_is_not_refused() {
    let fonts = ["ttf", "otf", "pat"];
    for models in [false, true] {
        let block = crate::app::block_files_ui::BLOCK_FILE;
        for picker in [import_file(models), open_file(models), block] {
            for (ext, ..) in LISTED {
                assert!(!picker.extensions.contains(&ext), "{ext}");
            }
            for ext in picker.extensions.iter().chain(&fonts) {
                assert_eq!(refusal(&format!("a.{ext}"), models), None);
            }
        }
        for ext in drift_io::model::EXTENSIONS {
            assert_eq!(refusal(&format!("a.{ext}"), models), None);
        }
        for ext in crate::app::underlays_ui::PICTURE_FILE.extensions {
            assert_eq!(refusal(&format!("a.{ext}"), models), None);
        }
        // By the whole of the last extension only.
        for name in ["step", "a.step.dxf", "a.steps", "a.xstp", "a.", "a"] {
            assert_eq!(refusal(name, models), None, "{name}");
        }
    }
}

#[test]
fn a_drawing_dropped_with_one_drift_cant_read_still_asks_how_it_comes_in() {
    let Some(mut h) = harness() else { return };
    let step = file("mixed", "part.step", b"ISO-10303-21;");
    let rhino = file("mixed", "part.3dm", b"3D Geometry File Format");
    let stl = file("mixed", "part.stl", b"solid part");
    let one = file("mixed", "one.dxf", line_dxf(10.0).as_bytes());
    let two = file("mixed", "two.dxf", line_dxf(20.0).as_bytes());
    let refused = message("part.step", "STEP", ANY, false);

    // Whichever comes first.
    for files in [[&step, &one], [&one, &step]] {
        drop_files(&mut h, &files.map(std::path::PathBuf::as_path));
        assert_eq!(asked(&h).name, "one.dxf");
        assert_eq!(error(&h), refused);
        h.get_by_label("Cancel").click();
        h.run_steps(2);
    }
    // Two that can be read: the first of them, and the other said to be left.
    drop_files(&mut h, &[&step, &one, &rhino, &two]);
    assert_eq!(asked(&h).name, "one.dxf");
    assert_eq!(
        error(&h),
        format!(
            "Several files were dropped: only one.dxf is opened · {refused}; 1 more file \
             wasn't opened either"
        )
    );
    h.get_by_label("Editable geometry").click();
    h.run();
    h.get_by_label("Import").click();
    h.run_steps(3);
    assert_eq!(h.state().drawing.editor.doc.iter().count(), 3, "its line");
    // What came in later is said by itself.
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert!(
        said.as_ref().is_some_and(|s| !s.contains("part")),
        "{said:?}"
    );

    // A 3D model while they are off is passed over too, with no error in it.
    drop_files(&mut h, &[&stl, &one]);
    assert_eq!(asked(&h).name, "one.dxf");
    let status = h.state().status.as_ref().expect("a message");
    assert_eq!(status.text, not_on("part.stl"));
    assert!(!status.error);
    h.get_by_label("Cancel").click();
    h.run_steps(2);

    // None that can be read: the CAD file's message, whichever comes first.
    let doc = h.state().drawing.editor.doc.clone();
    for files in [[&stl, &step], [&step, &stl]] {
        drop_files(&mut h, &files.map(std::path::PathBuf::as_path));
        assert_eq!(
            error(&h),
            format!("{refused}; 1 more file wasn't opened either")
        );
        assert!(h.state().pending_import.is_none());
    }
    // The model alone says what it always has.
    drop_file(&mut h, &stl);
    let status = h.state().status.as_ref().expect("a message");
    assert_eq!(status.text, crate::app::model_ui::OFF);
    assert!(!status.error);
    drop_files(&mut h, &[&step, &rhino, &stl]);
    assert_eq!(
        error(&h),
        format!("{refused}; 2 more files weren't opened either")
    );
    assert!(h.state().pending_import.is_none());
    assert_eq!(h.state().drawing.editor.doc, doc);
    for p in [step, rhino, stl, one, two] {
        let _ = std::fs::remove_file(p);
    }
}

/// A sketch opens in the next frame and says so: what couldn't be read is said after it.
#[test]
fn a_sketch_dropped_with_one_drift_cant_read_opens_and_both_are_said() {
    let Some(mut h) = harness() else { return };
    h.state_mut().model_views = true;
    let part = file("sketch", "part.SLDPRT", b"\xd0\xcf\x11\xe0");
    let house = file("sketch", "house.drift", sketch().as_bytes());
    drop_files(&mut h, &[&part, &house]);
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.name, "house.drift");
    let refused = message("part.SLDPRT", "SolidWorks", "SolidWorks", true);
    assert_eq!(error(&h), format!("Opened house.drift · {refused}"));
    // Only once: the next thing said is said by itself.
    drop_file(&mut h, &house);
    h.get_by_label("Open").click();
    h.run_steps(3);
    let said = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(said.as_deref(), Some("house.drift is already open"));
    for p in [part, house] {
        let _ = std::fs::remove_file(p);
    }
}

/// A 3D model passed over while those are off is no error beside a sketch either.
#[test]
fn a_sketch_dropped_with_a_model_while_those_are_off_opens_with_no_error() {
    let Some(mut h) = harness() else { return };
    let part = file("off", "part.stl", b"solid part");
    let house = file("off", "house.drift", sketch().as_bytes());
    drop_files(&mut h, &[&part, &house]);
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.name, "house.drift");
    let status = h.state().status.as_ref().expect("a message");
    let said = not_on("part.stl");
    assert_eq!(status.text, format!("Opened house.drift · {said}"));
    assert!(!status.error);
    for p in [part, house] {
        let _ = std::fs::remove_file(p);
    }
}

/// A file Drift doesn't know, dropped ahead of one it reads, doesn't keep that from opening;
/// with none it reads, the first is tried as if dropped alone.
#[test]
fn a_file_drift_doesnt_know_gives_way_to_one_it_reads() {
    let Some(mut h) = harness() else { return };
    let notes = file("unknown", "notes.txt", b"not a drawing");
    let step = file("unknown", "part.step", b"ISO-10303-21;");
    let one = file("unknown", "one.DXF", line_dxf(10.0).as_bytes());
    let house = file("unknown", "house.drift", sketch().as_bytes());
    let refused = message("part.step", "STEP", ANY, false);

    drop_files(&mut h, &[&notes, &step, &one]);
    assert_eq!(asked(&h).name, "one.DXF");
    assert_eq!(
        error(&h),
        format!("Several files were dropped: only one.DXF is opened · {refused}")
    );
    h.get_by_label("Cancel").click();
    h.run_steps(2);

    drop_files(&mut h, &[&notes, &step]);
    h.run_steps(2);
    let said = error(&h);
    assert!(said.starts_with("Could not open notes.txt: "), "{said}");
    assert!(said.ends_with(&refused), "{said}");

    drop_files(&mut h, &[&notes, &house]);
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.name, "house.drift");
    for p in [notes, step, one, house] {
        let _ = std::fs::remove_file(p);
    }
}
