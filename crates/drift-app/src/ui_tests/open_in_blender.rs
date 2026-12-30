//! File → Export → Open in Blender: what it does with the drawing, and which Blender it starts
//! (tests start none: what would have been is kept).

use super::*;
use std::path::{Path, PathBuf};

/// A stand-in for the Blender program in the folder `name` of `dir`.
fn blender_in(dir: &Path, name: &str) -> PathBuf {
    let program = dir.join(name).join("blender");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(&program, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    program
}

#[test]
fn a_drawing_is_linked_and_opened_in_blender() {
    let Some(mut l) = Linked::new("open 'in' blender") else {
        return;
    };
    l.h.state_mut().toggle_blender_link();
    assert!(!l.link().exists());
    let found = blender_in(&l.dir, "found");
    l.h.state_mut().blender_app.places.programs = vec![found.clone()];
    l.h.state_mut().open_in_blender();
    let said = l.said();
    assert!(said.contains("Opening Plan.drift in Blender"), "{said}");
    assert!(l.h.state().drawing.is_blender_linked());
    assert_eq!(l.lines(), 1);
    let link = l.link();
    assert!(link.is_absolute());
    let launch = |blend: Option<PathBuf>, wants_model| crate::app::open_in_blender::Launch {
        link: link.clone(),
        blend,
        addon: None,
        wants_model,
        drift: None,
    };
    assert_eq!(
        l.h.state().blender_app.started,
        [(found, launch(None, false))]
    );
    // It follows as any linked drawing does.
    l.draw();
    l.live(1.0);
    assert_eq!(l.lines(), 2);
    // Linked already, it stays so, and the one chosen is started.
    let chosen = blender_in(&l.dir, "Blender 5.3");
    l.h.state_mut().choose_blender(&chosen);
    l.h.state_mut().open_in_blender();
    assert!(l.h.state().drawing.is_blender_linked() && link.exists());
    assert_eq!(
        l.h.state().blender_app.started[1..],
        [(chosen.clone(), launch(None, false))]
    );
    // Once a .blend follows the drawing (the add-on says so beside it when that is saved), it is
    // the one opened; and Blender is told where Drift draws views from the model it sends.
    let blend = l.dir.join("House.blend");
    std::fs::write(&blend, "").unwrap();
    let said =
        serde_json::json!({"format": "drift-blend", "blend": blend, "relative": "House.blend"});
    std::fs::write(l.dir.join("Plan.drift-blend.json"), said.to_string()).unwrap();
    l.h.state_mut().model_views = true;
    l.h.state_mut().open_in_blender();
    let said = l.said();
    assert!(
        said.contains("Opening House.blend in Blender, where Plan.drift was left"),
        "{said}"
    );
    assert_eq!(
        l.h.state().blender_app.started[2..],
        [(chosen.clone(), launch(Some(blend), true))]
    );
    // Drift's own add-on goes with it, as a file in Drift's folder.
    let kept = l.dir.join("drift's own");
    l.h.state_mut().blender_app.addon_dir = Some(kept.clone());
    l.h.state_mut().open_in_blender();
    let started = &l.h.state().blender_app.started[3].1;
    assert_eq!(started.addon, Some(kept.join("drift_profiles.zip")));
    assert!(kept.join("drift_profiles.zip").is_file());
    // While a Blender says it has that .blend open, none is started: the drawing is linked, and
    // followed there.
    let blend = l.dir.join("House.blend");
    let marker = l.dir.join("drift-blender-1.open");
    std::fs::write(&marker, blend.to_string_lossy().as_ref()).unwrap();
    let said = serde_json::json!({
        "format": "drift-blend", "blend": blend, "relative": "House.blend", "open": marker,
    });
    std::fs::write(l.dir.join("Plan.drift-blend.json"), said.to_string()).unwrap();
    l.h.state_mut().open_in_blender();
    let said = l.said();
    assert!(
        said.contains("House.blend is open in Blender already, and follows Plan.drift"),
        "{said}"
    );
    assert_eq!(l.h.state().blender_app.started.len(), 4);
    assert!(l.h.state().drawing.is_blender_linked());
    // It quits, and the next one is started.
    std::fs::remove_file(&marker).unwrap();
    l.h.state_mut().open_in_blender();
    assert_eq!(l.h.state().blender_app.started.len(), 5);
    l.done();
}

/// The status bar says a drawing is linked, and has what there is to do about it.
#[test]
fn the_status_bar_has_the_link_to_blender() {
    let Some(mut l) = Linked::new("blender pill") else {
        return;
    };
    l.h.run();
    let found = blender_in(&l.dir, "found");
    l.h.state_mut().blender_app.places.programs = vec![found];
    l.h.get_by_label("Linked to Blender").click();
    l.h.run();
    assert!(l.h.query_by_label("Update views").is_none());
    l.h.get_by_label("Open in Blender").click();
    l.h.run();
    assert_eq!(l.h.state().blender_app.started.len(), 1);
    l.h.get_by_label("Linked to Blender").click();
    l.h.run();
    l.h.get_by_label("Stop following").click();
    l.h.run();
    assert!(!l.h.state().drawing.is_blender_linked() && !l.link().exists());
    assert!(l.h.query_by_label("Linked to Blender").is_none());
    l.done();
}

#[test]
fn what_was_never_saved_goes_from_blender_when_the_drawing_is_closed() {
    let Some(mut l) = Linked::new("open-unsaved") else {
        return;
    };
    let found = blender_in(&l.dir, "found");
    l.h.state_mut().blender_app.places.programs = vec![found];
    l.h.state_mut().toggle_blender_link();
    l.draw();
    l.live(1.0);
    l.h.state_mut().open_in_blender();
    assert_eq!(l.lines(), 2);
    l.live(1.0);
    l.h.state_mut().leave_blender();
    assert_eq!(l.lines(), 1);
    l.done();
}

#[test]
fn a_blender_that_wont_start_leaves_the_link_as_it_was() {
    let Some(mut l) = Linked::new("wont-start") else {
        return;
    };
    let found = blender_in(&l.dir, "found");
    let app = l.h.state_mut();
    app.blender_app.places.programs = vec![found];
    app.blender_app.refused = true;
    // Linked before, it stays so.
    app.open_in_blender();
    let said = l.said();
    assert!(said.contains("Could not start"), "{said}");
    assert!(l.h.state().drawing.is_blender_linked() && l.link().exists());
    // Else it isn't linked for nothing.
    l.h.state_mut().toggle_blender_link();
    l.h.state_mut().open_in_blender();
    let said = l.said();
    assert!(said.contains("Could not start"), "{said}");
    assert!(!l.h.state().drawing.is_blender_linked() && !l.link().exists());
    l.done();
}

#[test]
fn with_no_blender_nothing_is_started_or_linked() {
    let Some(mut l) = Linked::new("no-blender") else {
        return;
    };
    l.h.state_mut().toggle_blender_link();
    l.h.run();
    l.h.state_mut().open_in_blender();
    let said = l.said();
    assert!(
        said.contains("not found") && said.contains("Preferences → General → Blender"),
        "{said}"
    );
    // One chosen that has gone isn't swapped for another.
    let chosen = blender_in(&l.dir, "Blender 5.3");
    let other = blender_in(&l.dir, "other");
    let app = l.h.state_mut();
    app.choose_blender(&chosen);
    app.blender_app.places.programs = vec![other];
    std::fs::remove_file(&chosen).unwrap();
    app.open_in_blender();
    let said = l.said();
    assert!(said.contains("any more: choose it again"), "{said}");
    // Nor is a drawing that isn't saved opened.
    let app = l.h.state_mut();
    app.blender_app.chosen = None;
    let path = app.drawing.file.path.take();
    app.open_in_blender();
    let said = l.said();
    assert!(said.contains("Save the drawing first"), "{said}");
    let app = l.h.state_mut();
    app.drawing.file.path = path;
    assert!(app.blender_app.started.is_empty());
    assert!(!app.drawing.is_blender_linked());
    assert!(!l.link().exists());
    l.done();
}

#[test]
fn blender_is_chosen_in_preferences_and_kept() {
    let Some(mut h) = harness() else { return };
    let dir = std::env::temp_dir().join(format!("drift-ui-choose-blender-{}", std::process::id()));
    let program = blender_in(&dir, "Blender 5.3");
    h.state_mut().show_settings = true;
    h.run_steps(3);
    assert!(
        h.query_by_label_contains("Not found: browse to Blender")
            .is_some()
    );
    assert!(h.query_by_label("Clear").is_none());
    // Something else picked by mistake isn't taken.
    let notes = dir.join("notes.txt");
    std::fs::write(&notes, "").unwrap();
    let pick = |h: &mut Harness<'_, DriftApp>, path: &Path| {
        h.state()
            .files
            .deliver(drift_platform::FileEvent::Program(path.to_owned()));
        h.run_steps(3);
    };
    pick(&mut h, &notes);
    assert_eq!(h.state().blender_app.chosen, None);
    assert!(
        h.state()
            .status
            .as_ref()
            .is_some_and(|s| s.text.contains("notes.txt isn't Blender"))
    );
    pick(&mut h, &program);
    assert_eq!(h.state().blender_app.chosen.as_ref(), Some(&program));
    assert!(
        h.query_by_label_contains(&program.to_string_lossy())
            .is_some()
    );
    save_png("drift_ui_prefs_blender.png", &mut h);
    // Kept for the next start.
    let mut storage = MemoryStorage::default();
    h.state().blender_app.save(&mut storage);
    let mut next = crate::app::open_in_blender::BlenderApp::new();
    next.load(&storage);
    assert_eq!(next.chosen.as_ref(), Some(&program));
    // Cleared, it goes back to the one found, for good.
    h.get_by_label("Clear").click();
    h.run_steps(3);
    assert_eq!(h.state().blender_app.chosen, None);
    h.state().blender_app.save(&mut storage);
    next.load(&storage);
    assert_eq!(next.chosen, None);
    std::fs::remove_dir_all(&dir).unwrap();
}
