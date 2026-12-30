//! Big imported drawings: where an edit's and a frame's time goes on tens of thousands of
//! curves. Opt-in (slow in debug builds):
//!
//! `cargo test --release -p drift-app perf_big -- --ignored --nocapture --test-threads=1`
//!
//! `perf_big` runs the whole app (with a GPU) on the
//! file `DRIFT_BIG` names, imported as `DRIFT_MODE` (`geometry`, the default, or
//! `underlay`); `DRIFT_BIG=synthetic:8000` imports [`big_drawing`] of 8,000 rooms instead.
//! `perf_big_drag` drags one curve, 1000 scattered curves, every curve and every point of
//! the `DRIFT_BIG` drawing (a file as geometry, or `synthetic:N`), calling `Editor::drag` and
//! then with the Select tool (`DRIFT_CASE` picks one by the start of its name), with the
//! frame after each step (`DRIFT_STEPS` of them with the tool, 5 by default).
//!
//! The ones without a window (`perf_big_synthetic`, `fixtures_save`) are drift-edit's
//! `perf_big`.

use std::collections::BTreeSet;
use std::time::Instant;

use drift_core::{DVec2, Document, EntityId};
use eframe::egui::Pos2;
use egui_kittest::Harness;

use crate::app::import_ui::ImportAs;
use drift_edit::editor::Editor;
use drift_edit::test_sketches::big_drawing;

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

/// The rooms of [`big_drawing`] a `DRIFT_BIG` of `synthetic` or `synthetic:N` asks for.
fn synthetic_cells(path: &str) -> Option<usize> {
    let n = path.strip_prefix("synthetic")?;
    Some(n.trim_start_matches(':').parse().unwrap_or(8_000))
}

fn phase(
    label: &str,
    h: &mut Harness<'_, crate::DriftApp>,
    n: usize,
    f: &mut dyn FnMut(&mut Harness<'_, crate::DriftApp>, usize),
) {
    let mut times = Vec::new();
    for k in 0..n {
        f(h, k);
        let t = Instant::now();
        h.step();
        times.push(ms(t));
    }
    let total: f64 = times.iter().sum();
    times.sort_by(f64::total_cmp);
    println!(
        "{label:<34} frame mean {:>7.2} p95 {:>7.2} worst {:>7.2} ms",
        total / n as f64,
        times[n * 95 / 100],
        times[n - 1]
    );
}

/// The whole app on a big drawing: import, frames at fit and zoomed in (idle, hover, pan),
/// with a curve picked, and (as geometry) edits and undo with the frame after each.
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big() {
    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let mode = match std::env::var("DRIFT_MODE").as_deref() {
        Ok("underlay") => ImportAs::Underlay,
        _ => ImportAs::Geometry,
    };
    let synthetic = synthetic_cells(&path);
    let mut h = Harness::builder()
        .with_size([1920.0, 1080.0])
        .wgpu()
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    println!();
    let t = Instant::now();
    if let Some(cells) = synthetic {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &big_drawing(cells));
        ed.commit_import("Import");
    } else {
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).unwrap();
        h.state_mut().begin_import(&name, bytes, Some(mode), 0.0);
        let mut pending = h.state_mut().pending_import.take().expect("pending");
        h.state_mut().finish_import(&mut pending, 0.0);
    }
    println!("import {:.0} ms", ms(t));
    {
        let ed = &h.state().drawing.editor;
        let curves = ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count();
        println!(
            "{curves} curves, {} fills, {} underlays",
            ed.doc.fills().count(),
            ed.doc.underlays().count()
        );
    }
    // DRIFT_BIG_DIM: one dimension on the first line (so per-frame work on dimensioned
    // drawings shows).
    if std::env::var("DRIFT_BIG_DIM").is_ok() {
        let ed = &mut h.state_mut().drawing.editor;
        let line = ed.doc.iter().find_map(|(_, e)| match e.kind {
            drift_core::EntityKind::Line { a, b } => Some((a, b)),
            _ => None,
        });
        if let Some((a, b)) = line {
            let value = ed.doc.point(a).unwrap().distance(ed.doc.point(b).unwrap());
            ed.doc.begin();
            ed.doc
                .add_constraint(drift_core::Constraint::Distance { a, b, value })
                .unwrap();
            ed.commit("Dimension");
            println!("(one dimension added)");
        }
    }
    let fit = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(fit);
    let t = Instant::now();
    h.step();
    println!("first frame after import {:.0} ms", ms(t));
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    let fitted = h.state().drawing.view.camera;

    let spot = |k: usize| {
        Pos2::new(
            500.0 + (k as f32 * 37.0) % 1100.0,
            200.0 + (k as f32 * 23.0) % 700.0,
        )
    };
    phase("idle, fit", &mut h, 30, &mut |_, _| {});
    phase("hover across, fit", &mut h, 40, &mut |h, k| {
        h.hover_at(spot(k))
    });
    phase("pan, fit", &mut h, 30, &mut |h, _| {
        h.state_mut().drawing.view.camera.pan(DVec2::new(4.0, 2.0));
    });
    {
        let c = &mut h.state_mut().drawing.view.camera;
        *c = fitted;
        c.center = fit.min + (fit.max - fit.min) * 0.15;
        c.scale = fitted.scale * 12.0;
    }
    h.step();
    phase("idle, zoomed x12", &mut h, 30, &mut |_, _| {});
    phase("hover, zoomed x12", &mut h, 40, &mut |h, k| {
        h.hover_at(spot(k))
    });
    phase("pan, zoomed x12", &mut h, 30, &mut |h, _| {
        h.state_mut().drawing.view.camera.pan(DVec2::new(6.0, 3.0));
    });
    h.state_mut().drawing.view.camera = fitted;
    h.step();
    let one = {
        let ed = &h.state().drawing.editor;
        ed.doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .nth(1000)
    };
    if let Some(one) = one {
        h.state_mut().drawing.editor.selection = [one].into_iter().collect();
        phase("one curve picked, hover, fit", &mut h, 20, &mut |h, k| {
            h.hover_at(Pos2::new(500.0 + (k as f32 * 37.0) % 1100.0, 300.0));
        });
        h.state_mut().drawing.editor.selection.clear();
        h.step();
    }
    if mode != ImportAs::Geometry {
        return;
    }
    let curves: Vec<EntityId> = h
        .state()
        .drawing
        .editor
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    let mid = curves[curves.len() / 2];
    let edit = |label: &str,
                h: &mut Harness<'_, crate::DriftApp>,
                f: &mut dyn FnMut(&mut crate::DriftApp)| {
        let t = Instant::now();
        f(h.state_mut());
        let e = ms(t);
        let t = Instant::now();
        h.step();
        let next = ms(t);
        // Frames until its fills have followed it (their areas found on a thread).
        let t = Instant::now();
        let mut frames = 0;
        while h.state().drawing.editor.areas_pending() && frames < 2000 {
            h.step();
            frames += 1;
        }
        let settled = ms(t);
        // Every fill's shape once its fills followed, to the folder `DRIFT_DIGEST_DIR` names
        // (to check against another build).
        if let Ok(dir) = std::env::var("DRIFT_DIGEST_DIR") {
            let ed = &mut h.state_mut().drawing.editor;
            let mut digest = String::new();
            for (id, s) in ed.fill_shapes().iter() {
                digest += &format!(
                    "{id:?} {:?} {:?} {} {}\n",
                    s.region, s.curves, s.lost, s.crossed
                );
            }
            let file = label.replace(' ', "_").replace(['(', ')'], "");
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{file}.txt")),
                digest,
            )
            .unwrap();
        }
        println!(
            "{label:<34} edit {e:>6.1} ms, next frame {next:>6.1} ms, fills followed \
             {settled:>6.1} ms later ({frames} frames)"
        );
        h.step();
    };
    edit("move one curve (nudge)", &mut h, &mut |app| {
        app.drawing.editor.selection = [mid].into_iter().collect();
        assert_eq!(app.drawing.editor.nudge(DVec2::new(1.0, 0.0)), Some(true));
    });
    edit("undo", &mut h, &mut |app| {
        assert!(app.drawing.editor.undo())
    });
    let hundred: BTreeSet<EntityId> = curves
        .iter()
        .step_by(curves.len() / 100)
        .take(100)
        .copied()
        .collect();
    edit("delete 100 curves", &mut h, &mut |app| {
        app.drawing.editor.selection = hundred.clone();
        app.drawing.editor.delete_selection();
    });
    edit("undo delete", &mut h, &mut |app| {
        assert!(app.drawing.editor.undo())
    });
    edit("redo delete", &mut h, &mut |app| {
        assert!(app.drawing.editor.redo())
    });
    // #306: a rectangle drawn with automatic relations on (its last side's relation is
    // checked against the drawing), and undone.
    let corner = h.state().drawing.editor.bounds().min;
    edit("draw a rectangle", &mut h, &mut |app| {
        use drift_edit::tools::{Input, Modifiers, RectangleTool, Tool};
        let ed = &mut app.drawing.editor;
        ed.prefs.auto_relations = true;
        let before = ed.doc.constraint_count();
        let mut tool = RectangleTool::default();
        for at in [corner, corner + DVec2::new(400.0, 300.0)] {
            let p = drift_edit::editor::Pointer::new(at, 0.01);
            tool.handle(Input::Click(p, Modifiers::default()), ed);
        }
        assert_eq!(
            ed.doc.constraint_count(),
            before + 4,
            "level and plumb sides"
        );
    });
    edit("undo rectangle", &mut h, &mut |app| {
        assert!(app.drawing.editor.undo())
    });
    // The crossed fills' areas as remembered are those a fresh look finds.
    let ed = &mut h.state_mut().drawing.editor;
    ed.settle_areas();
    let kept = ed.fill_shapes();
    let (fills, bytes) = ed.crossed_fill_memo();
    println!(
        "crossed-fill memo: {} fills, {:.2} MB",
        fills,
        bytes as f64 / 1e6
    );
    ed.forget_fill_shapes();
    let fresh = ed.fill_shapes();
    assert_eq!(kept.len(), fresh.len());
    for (id, k) in kept.iter() {
        let f = &fresh[id];
        assert_eq!(
            format!("{:?}", k.region),
            format!("{:?}", f.region),
            "fill {id:?}"
        );
        assert_eq!(
            (&k.curves, k.crossed, k.lost),
            (&f.curves, f.crossed, f.lost)
        );
    }
    println!("fill shapes as kept = found afresh: {} fills", kept.len());
}

/// #253 probe: what a drag of many curves solves, and the frame after it.
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big_drag() {
    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let mut h = Harness::builder()
        .with_size([1920.0, 1080.0])
        .wgpu()
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    if let Some(cells) = synthetic_cells(&path) {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &big_drawing(cells));
        ed.commit_import("Import");
    } else {
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).unwrap();
        h.state_mut()
            .begin_import(&name, bytes, Some(ImportAs::Geometry), 0.0);
        let mut pending = h.state_mut().pending_import.take().expect("pending");
        h.state_mut().finish_import(&mut pending, 0.0);
    }
    let fit = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(fit);
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    let (curves, points) = {
        let ed = &h.state().drawing.editor;
        let mut c = Vec::new();
        let mut p = Vec::new();
        for (id, e) in ed.doc.iter() {
            if e.kind.is_point() {
                p.push(id)
            } else {
                c.push(id)
            }
        }
        (c, p)
    };
    println!(
        "\n{} curves, {} points, {} fills, {} relations",
        curves.len(),
        points.len(),
        h.state().drawing.editor.doc.fills().count(),
        h.state().drawing.editor.doc.constraints().count()
    );
    let only = std::env::var("DRIFT_CASE").ok();
    let cases: Vec<(&str, Vec<EntityId>)> = vec![
        ("one curve", vec![curves[curves.len().min(1001) - 1]]),
        (
            "1000 scattered curves",
            curves
                .iter()
                .step_by(curves.len() / 1000)
                .take(1000)
                .copied()
                .collect(),
        ),
        ("all curves", curves.clone()),
        ("all points", points.clone()),
    ];
    for (label, ids) in cases {
        if only.as_deref().is_some_and(|o| !label.starts_with(o)) {
            continue;
        }
        {
            let ed = &mut h.state_mut().drawing.editor;
            ed.doc.begin();
            let scope = ed.scope_of_drag(&ids);
            let lowering = ed.lowering();
            let needs = drift_solver::needs_solve_with(&ed.doc, &scope, lowering.as_deref());
            let relations = ed
                .doc
                .constraints()
                .filter(|(_, c)| c.entities().any(|e| scope.contains(&e)))
                .count();
            let mut kinds = std::collections::BTreeMap::<&str, usize>::new();
            for &id in scope.iter() {
                let k = match ed.doc.get(id).map(|e| e.kind) {
                    Some(drift_core::EntityKind::Point(_)) => "point",
                    Some(drift_core::EntityKind::Line { .. }) => "line",
                    Some(drift_core::EntityKind::Arc { .. }) => "arc",
                    Some(drift_core::EntityKind::Circle { .. }) => "circle",
                    _ => "other",
                };
                *kinds.entry(k).or_default() += 1;
            }
            // Components: entities joined by shared points.
            let ids_in: Vec<EntityId> = scope.iter().copied().collect();
            let at: std::collections::HashMap<EntityId, usize> =
                ids_in.iter().enumerate().map(|(i, &id)| (id, i)).collect();
            let mut parent: Vec<usize> = (0..ids_in.len()).collect();
            fn find(p: &mut [usize], mut i: usize) -> usize {
                while p[i] != i {
                    p[i] = p[p[i]];
                    i = p[i];
                }
                i
            }
            for (i, &id) in ids_in.iter().enumerate() {
                if let Some(e) = ed.doc.get(id) {
                    for q in e.kind.points() {
                        if let Some(&j) = at.get(&q) {
                            let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                            parent[a] = b;
                        }
                    }
                }
            }
            let comps: BTreeSet<usize> = (0..ids_in.len()).map(|i| find(&mut parent, i)).collect();
            println!(
                "\n== {label}: {} ids; scope {} of {} entities, {} components; kinds {kinds:?}; \
                 needs_solve {needs}; relations in scope {relations}; locked {}",
                ids.len(),
                scope.len(),
                ed.doc.iter().count(),
                comps.len(),
                ed.doc.locked_entities().len()
            );
        }
        let dragged: Vec<drift_solver::Param> = h
            .state()
            .drawing
            .editor
            .doc
            .defining_points(ids.iter().copied())
            .iter()
            .copied()
            .flat_map(drift_solver::Param::point)
            .collect();
        for k in 0..3 {
            let t = Instant::now();
            let ok = h
                .state_mut()
                .drawing
                .editor
                .drag(&ids, DVec2::new(2.0, 1.0), &dragged);
            let call = ms(t);
            let solves = h.state().drawing.editor.drag_solves();
            let t = Instant::now();
            h.step();
            let frame = ms(t);
            println!(
                "  step {k}: ok {ok}, drag call {call:.1} ms, {solves} solves, frame {frame:.1} ms"
            );
        }
        {
            let ed = &mut h.state_mut().drawing.editor;
            ed.doc.rollback();
            ed.sync();
        }
        h.step();
        h.step();
        // The same with the Select tool: its move of the picked curves (G), a few pixels a
        // frame, then a click to finish (the same moves as a drag of them).
        if ids.len() > 1 && label.contains("curves") {
            let first = ids[0];
            let was = h
                .state()
                .drawing
                .editor
                .doc
                .shape(first)
                .map(|s| s.bounds().min);
            // (The import's report closes first: with a window open the canvas takes no keys.)
            for _ in 0..3 {
                h.key_press(eframe::egui::Key::Escape);
                h.step();
            }
            assert!(!h.state().any_dialog_open(), "a window is open");
            h.state_mut().drawing.editor.selection = ids.iter().copied().collect();
            let t = Instant::now();
            h.step();
            println!("  picked frame {:.1} ms", ms(t));
            h.step();
            let at = h.state().drawing.view.canvas_rect.center();
            let press = |h: &mut Harness<'_, crate::DriftApp>, pos: Pos2, pressed: bool| {
                h.event(eframe::egui::Event::PointerButton {
                    pos,
                    button: eframe::egui::PointerButton::Primary,
                    pressed,
                    modifiers: eframe::egui::Modifiers::NONE,
                });
            };
            h.hover_at(at);
            h.step();
            h.key_press(eframe::egui::Key::G);
            h.step();
            let steps: usize = std::env::var("DRIFT_STEPS").map_or(5, |n| n.parse().unwrap());
            for k in 1..=steps {
                h.hover_at(at + eframe::egui::vec2(4.0 * k as f32, 2.0 * k as f32));
                let t = Instant::now();
                h.step();
                let frame = ms(t);
                let now = h
                    .state()
                    .drawing
                    .editor
                    .doc
                    .shape(first)
                    .map(|s| s.bounds().min);
                println!(
                    "  select tool step {k}: frame {frame:.1} ms, {} solves, moved {:.1} mm",
                    h.state().drawing.editor.drag_solves(),
                    now.zip(was).map_or(0.0, |(a, b)| a.distance(b))
                );
            }
            press(&mut h, at + eframe::egui::vec2(20.0, 10.0), true);
            press(&mut h, at + eframe::egui::vec2(20.0, 10.0), false);
            let t = Instant::now();
            h.step();
            println!("  select tool release frame {:.1} ms", ms(t));
            let t = Instant::now();
            h.step();
            println!("  frame after {:.1} ms", ms(t));
            while h.state().drawing.editor.areas_pending() {
                h.step();
            }
            assert!(h.state_mut().drawing.editor.undo());
            h.state_mut().drawing.editor.selection.clear();
            h.step();
            h.step();
        }
    }
}

/// The median of `n` timed runs of `f`, in ms.
fn median(n: usize, mut f: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..n)
        .map(|_| {
            let t = Instant::now();
            f();
            ms(t)
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[n / 2]
}

/// Saving and opening a big drawing (#185): `DRIFT_BIG` as for [`perf_big`] (`synthetic:N`
/// too). Times a save, an open (which writes the drawing again to look for things from a
/// newer Drift), and the same with an unknown table and field in the file (opened, saved
/// unchanged, saved after an edit). `DRIFT_SAVE_OUT` names a file for the saved text, to
/// compare writers byte for byte.
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big_save() {
    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let mode = match std::env::var("DRIFT_MODE").as_deref() {
        Ok("underlay") => ImportAs::Underlay,
        _ => ImportAs::Geometry,
    };
    let reps: usize = std::env::var("DRIFT_REPS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(5);
    let synthetic = synthetic_cells(&path);
    let doc = if let Some(cells) = synthetic {
        let mut ed = Editor::new(Document::new());
        ed.doc.begin();
        drift_io::dxf::add_to_document(&mut ed.doc, &big_drawing(cells));
        ed.commit_import("Import");
        ed.doc
    } else {
        let mut h = Harness::builder()
            .with_size([1920.0, 1080.0])
            .wgpu()
            .build_eframe(|cc| crate::DriftApp::new(cc));
        h.run();
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).unwrap();
        h.state_mut().begin_import(&name, bytes, Some(mode), 0.0);
        let mut pending = h.state_mut().pending_import.take().expect("pending");
        h.state_mut().finish_import(&mut pending, 0.0);
        h.state().drawing.editor.doc.clone()
    };
    println!();
    println!(
        "{} curves, {} fills, {} underlays",
        doc.iter().filter(|(_, e)| !e.kind.is_point()).count(),
        doc.fills().count(),
        doc.underlays().count()
    );
    let meta = drift_io::Metadata {
        generator: Some("probe".into()),
        ..Default::default()
    };
    let mut text = String::new();
    let save = median(reps, || text = drift_io::save(&doc, &meta));
    let open = median(reps, || {
        let (_, m, _) = drift_io::load_with_notes(&text).unwrap();
        assert!(!m.carried.any());
    });
    println!(
        "save {save:.0} ms ({:.1} MB), open {open:.0} ms",
        text.len() as f64 / 1e6
    );
    // From a newer Drift: an unknown table (naming e1) and an unknown field on the first entity.
    let reader = format!("  \"reader\": {},\n", drift_io::READER_VERSION);
    let mut newer = text.replacen(
        &reader,
        &format!("{reader}  \"zz_newer\": {{\"a\":[1,2],\"on\":\"e1\"}},\n"),
        1,
    );
    newer = newer.replacen(
        "\"entities\": [\n    {",
        "\"entities\": [\n    {\"zz\":1,",
        1,
    );
    let mut opened = None;
    let open_newer = median(reps, || {
        opened = Some(drift_io::load_with_notes(&newer).unwrap())
    });
    let (mut again, again_meta, _) = opened.unwrap();
    assert!(again_meta.carried.any());
    let mut same = String::new();
    let unchanged = median(reps, || same = drift_io::save(&again, &again_meta));
    assert_eq!(same, newer, "an unchanged newer file saves as it was");
    // The same open again, and as a 42 file (no look for things from a newer Drift).
    let open2 = median(reps, || drop(drift_io::load_with_notes(&text).unwrap()));
    let old = text.replacen(
        &format!("\"version\": {},", drift_io::FORMAT_VERSION),
        "\"version\": 42,",
        1,
    );
    let old = old.replacen(
        &reader,
        "  \"reader\": 42,
",
        1,
    );
    let open42 = median(reps, || drop(drift_io::load_with_notes(&old).unwrap()));
    println!("open again {open2:.0} ms, open as 42 (no carry check) {open42:.0} ms");
    let point = again
        .iter()
        .find(|(_, e)| e.kind.is_point())
        .map(|(id, _)| id);
    if let Some(point) = point {
        let at = again.point(point).unwrap();
        again.begin();
        again.set_point(point, at + DVec2::new(1.0, 0.0)).unwrap();
        again.commit("Move");
    } else {
        again.begin();
        again.set_logo("<svg/>".into());
        again.commit("Logo");
    }
    let mut edited = drift_io::Saved {
        text: String::new(),
        loses_newer_data: true,
        carried: Default::default(),
    };
    let after_edit = median(reps, || {
        edited = drift_io::save_checked(&again, &again_meta)
    });
    assert!(!edited.loses_newer_data);
    assert!(edited.text.contains("\"zz_newer\""));
    assert_eq!(edited.text.contains("\"zz\":1"), newer.contains("\"zz\":1"));
    // Only an unknown field on the last entity: found only after looking through them all.
    let end = "}\n  ],\n  \"constraints\"";
    if text.contains(end) {
        let late = text.replacen(end, ",\"zz\":2}\n  ],\n  \"constraints\"", 1);
        let mut opened = None;
        let open_late = median(reps, || {
            opened = Some(drift_io::load_with_notes(&late).unwrap())
        });
        let (late_doc, late_meta, _) = opened.unwrap();
        assert!(late_meta.carried.any());
        let late_same = median(reps, || {
            assert_eq!(drift_io::save(&late_doc, &late_meta), late)
        });
        println!(
            "newer field on the last entity only: open {open_late:.0} ms, save unchanged \
             {late_same:.0} ms"
        );
    }
    // Whether the drawing read back writes the same again.
    let (read, read_meta, _) = drift_io::load_with_notes(&text).unwrap();
    let second = drift_io::save(&read, &read_meta);
    let differ = text
        .lines()
        .zip(second.lines())
        .filter(|(a, b)| a != b)
        .count();
    println!(
        "second save same: {} ({differ} lines differ, {} vs {} bytes)",
        second == text,
        text.len(),
        second.len()
    );
    println!(
        "newer file: open {open_newer:.0} ms, save unchanged {unchanged:.0} ms, \
         save after an edit {after_edit:.0} ms"
    );
    if let Ok(out) = std::env::var("DRIFT_SAVE_OUT") {
        std::fs::write(&out, &text).unwrap();
        std::fs::write(format!("{out}.edited"), &edited.text).unwrap();
        std::fs::write(format!("{out}.second"), &second).unwrap();
    }
}

/// The sheet preview of a big drawing (#301 strokes its fills' edges): the `DRIFT_BIG` file,
/// imported as geometry, in one view filling a sheet; one preview frame (`paint_drawing` of
/// the page, then tessellation) at fit to page and zoomed in 8× on the middle, where most
/// fills are off the page's clip.
///
/// `DRIFT_BIG=<file> cargo test --release -p drift-app perf_big_sheet_fills -- --ignored --nocapture`
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big_sheet_fills() {
    use drift_core::{Bounds, Sheet, View, Viewport};
    use drift_draft::page::Prim;
    use eframe::egui;

    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .wgpu()
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    let name = std::path::Path::new(&path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).unwrap();
    h.state_mut()
        .begin_import(&name, bytes, Some(ImportAs::Geometry), 0.0);
    let mut pending = h.state_mut().pending_import.take().expect("pending");
    h.state_mut().finish_import(&mut pending, 0.0);
    let model: Bounds = h.state().fit_bounds();
    let ed = &mut h.state_mut().drawing.editor;
    let mut sheet = Sheet::new("A-101");
    let size = sheet.size();
    let scale = (model.size().x / (size.x - 40.0)).max(model.size().y / (size.y - 40.0));
    let view = ed.doc.add_view(View::new("Plan", model, scale));
    sheet.viewports.push(Viewport::new(view, size * 0.5));
    ed.doc.add_sheet(sheet.clone());
    let views = ed.doc.placed_views(&sheet);
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let painter = egui::Painter::new(
        ctx.clone(),
        egui::LayerId::background(),
        egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1000.0)),
    );
    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
    let d = crate::output::sheet_drawing(
        ed,
        &drift_edit::fills::PatternLibrary::default(),
        &painter,
        &sheet,
        &views,
        (1, 1),
    );
    let exploded = d.exploded();
    let (mut rings, mut points, mut meshes) = (0, 0, 0);
    for it in drift_draft::page::without_hatches(&exploded.items) {
        if let Prim::Fill {
            rings: r,
            triangles,
            ..
        } = &it.prim
            && !triangles.is_empty()
        {
            meshes += 1;
            rings += r.len();
            points += r.iter().map(Vec::len).sum::<usize>();
        }
    }
    println!(
        "\nsheet: {} items; {meshes} fill meshes, {rings} rings, {points} ring points",
        d.items.len()
    );
    let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let fit =
        ((screen.width() - 48.0) / size.x as f32).min((screen.height() - 48.0) / size.y as f32);
    for (label, zoom) in [("fit to page", fit), ("zoomed in 8x", fit * 8.0)] {
        let centre = size * 0.5;
        let to_screen = |p: DVec2| {
            let v = (p - centre) * f64::from(zoom);
            Pos2::new(800.0 + v.x as f32, 500.0 - v.y as f32)
        };
        let page = egui::Rect::from_two_pos(to_screen(DVec2::ZERO), to_screen(size));
        let mut times = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let p = ui.painter().with_clip_rect(page.intersect(screen));
                    crate::output::paint_drawing(&p, &d, to_screen, zoom);
                },
            );
            out.textures_delta.clear();
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
            times.push(ms(t));
        }
        times.sort_by(f64::total_cmp);
        println!(
            "PERF sheet preview frame, {label}: median {:.2} ms, min {:.2}, max {:.2}",
            times[times.len() / 2],
            times[0],
            times[times.len() - 1]
        );
    }
}

/// A big drawing's sheet exported (#258): the `DRIFT_BIG` file, imported as geometry, in a
/// view of part of it (`DRIFT_PART`, below; by default the box from a tenth to
/// six tenths of the way across and up), where curves cross the
/// window's edges, and in a view of all of it (nothing to cut). For each: building the sheet (what the
/// preview rebuilds), writing the PDF and SVG (and their sizes), and a preview frame at fit to
/// page; medians of `DRIFT_REPS` (5) runs.
///
/// `DRIFT_BIG=<file> cargo test --release -p drift-app perf_big_sheet_export -- --ignored --nocapture`
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big_sheet_export() {
    use drift_core::{Bounds, Sheet, View, Viewport};
    use eframe::egui;

    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let reps: usize = std::env::var("DRIFT_REPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .wgpu()
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    let name = std::path::Path::new(&path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).unwrap();
    h.state_mut()
        .begin_import(&name, bytes, Some(ImportAs::Geometry), 0.0);
    let mut pending = h.state_mut().pending_import.take().expect("pending");
    h.state_mut().finish_import(&mut pending, 0.0);
    let model: Bounds = h.state().fit_bounds();
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1600.0, 1000.0));
    let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), screen);
    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
    let patterns = drift_edit::fills::PatternLibrary::default();
    let ed = &mut h.state_mut().drawing.editor;
    // The part's corners as fractions of the drawing's box (`DRIFT_PART`: "x0,y0,x1,y1").
    let f: Vec<f64> = std::env::var("DRIFT_PART")
        .unwrap_or_else(|_| "0.1,0.1,0.6,0.6".into())
        .split(',')
        .map(|v| v.trim().parse().unwrap())
        .collect();
    let at = |x: f64, y: f64| model.min + model.size() * DVec2::new(x, y);
    for (label, crop) in [
        (
            "part",
            Bounds {
                min: at(f[0], f[1]),
                max: at(f[2], f[3]),
            },
        ),
        ("all", model),
    ] {
        let mut sheet = Sheet::new(label);
        let size = sheet.size();
        let scale = (crop.size().x / (size.x - 40.0)).max(crop.size().y / (size.y - 40.0));
        let view = ed.doc.add_view(View::new(label, crop, scale));
        sheet.viewports.push(Viewport::new(view, size * 0.5));
        ed.doc.add_sheet(sheet.clone());
        let views = ed.doc.placed_views(&sheet);
        let mut build =
            || crate::output::sheet_drawing(ed, &patterns, &painter, &sheet, &views, (1, 1));
        let d = build();
        let built = median(reps, || {
            std::hint::black_box(build());
        });
        let (mut pdf, mut svg) = (Vec::new(), String::new());
        let pdf_ms = median(reps, || {
            pdf = drift_io::pdf::write(std::slice::from_ref(&d), label)
        });
        let svg_ms = median(reps, || svg = drift_io::svg::write(&d));
        let fit =
            ((screen.width() - 48.0) / size.x as f32).min((screen.height() - 48.0) / size.y as f32);
        let centre = size * 0.5;
        let to_screen = |p: DVec2| {
            let v = (p - centre) * f64::from(fit);
            Pos2::new(800.0 + v.x as f32, 500.0 - v.y as f32)
        };
        let page = egui::Rect::from_two_pos(to_screen(DVec2::ZERO), to_screen(size));
        let frame = median(reps, || {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    let p = ui.painter().with_clip_rect(page.intersect(screen));
                    crate::output::paint_drawing(&p, &d, to_screen, fit);
                },
            );
            out.textures_delta.clear();
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
        });
        println!(
            "PERF sheet export, {label}: {} items; sheet {built:.1} ms, PDF {pdf_ms:.1} ms \
             ({} bytes), SVG {svg_ms:.1} ms ({} bytes), preview frame {frame:.1} ms",
            d.items.len(),
            pdf.len(),
            svg.len()
        );
        if let Ok(dir) = std::env::var("DRIFT_EXPORT_OUT") {
            std::fs::write(format!("{dir}/{label}.pdf"), &pdf).unwrap();
            std::fs::write(format!("{dir}/{label}.svg"), &svg).unwrap();
        }
        // branch-only: the crop by itself
        let whole = crate::output::uncropped_sheet(ed, &patterns, &painter, &sheet, &views, (1, 1));
        let mut times: Vec<f64> = (0..reps)
            .map(|_| {
                let mut c = whole.clone();
                let t = Instant::now();
                c.crop_to_windows();
                let took = ms(t);
                std::hint::black_box(c);
                took
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!(
            "PERF sheet export, {label}: crop {:.1} ms ({} items before)",
            times[reps / 2],
            whole.items.len()
        );
        // end branch-only
    }
}

/// The scene index on a big drawing with every layer shown and with half its curves on a
/// hidden layer (#359 leaves out the points only hidden curves use): a full build, the
/// update after one curve moves (followed, not rebuilt), and a drag frame's update, medians
/// of `DRIFT_REPS` (9) runs. `DRIFT_BIG` as for [`perf_big`] (imported as geometry); every
/// other curve is put on the hidden layer in a copy of the drawing.
///
/// `DRIFT_BIG=<file> cargo test --release -p drift-app perf_big_index_hidden -- --ignored --nocapture`
#[test]
#[ignore = "big-drawing probe: needs DRIFT_BIG and a GPU"]
fn perf_big_index_hidden() {
    use drift_geom::SceneIndex;
    let Ok(path) = std::env::var("DRIFT_BIG") else {
        return;
    };
    let reps: usize = std::env::var("DRIFT_REPS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(9);
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu()
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    let name = std::path::Path::new(&path)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).unwrap();
    h.state_mut()
        .begin_import(&name, bytes, Some(ImportAs::Geometry), 0.0);
    let mut pending = h.state_mut().pending_import.take().expect("pending");
    h.state_mut().finish_import(&mut pending, 0.0);
    // (A copy: the app's drawing, and the file, are left as they are.)
    let mut doc = h.state().drawing.editor.doc.clone();
    let ids: Vec<EntityId> = doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .collect();
    let curves = ids.len();
    // Every other curve onto a layer of its own (the one hidden), its points staying
    // where they are (on layer 0, as the importer leaves them); a line left on its layer
    // to move.
    let biggest = doc.add_layer(drift_core::Layer::new("Probe hidden"));
    for id in ids.iter().step_by(2) {
        doc.set_entity_layer(*id, biggest).unwrap();
    }
    let on_it = ids.len().div_ceil(2);
    let (line, a) = doc
        .iter()
        .find_map(|(id, e)| match e.kind {
            drift_core::EntityKind::Line { a, .. } if e.layer != biggest => Some((id, a)),
            _ => None,
        })
        .expect("a line off the hidden layer");
    println!();
    println!("{curves} curves; {on_it} of them on the layer hidden");
    for hidden in [false, true] {
        let mut layer = doc.layer(biggest).unwrap().clone();
        layer.visible = !hidden;
        doc.set_layer(biggest, layer);
        let build = median(reps, || {
            std::hint::black_box(SceneIndex::build(&doc));
        });
        let mut index = SceneIndex::build(&doc);
        let at = doc.point(a).unwrap();
        let mut k = 0.0;
        let update = median(reps, || {
            k += 1.0;
            doc.begin();
            doc.set_point(a, at + DVec2::new(k * 0.01, 0.0)).unwrap();
            doc.commit("Nudge");
            let t = Instant::now();
            index.update(&doc);
            std::hint::black_box(t);
        });
        // The same edit timed alone (the median above includes the edit itself).
        let mut edit_only = Vec::new();
        for _ in 0..reps {
            k += 1.0;
            doc.begin();
            doc.set_point(a, at + DVec2::new(k * 0.01, 0.0)).unwrap();
            doc.commit("Nudge");
            let t = Instant::now();
            index.update(&doc);
            edit_only.push(ms(t));
        }
        edit_only.sort_by(f64::total_cmp);
        doc.begin();
        let drag = median(reps, || {
            k += 1.0;
            doc.set_point(a, at + DVec2::new(0.0, k * 0.01)).unwrap();
            index.update_moved_with_curves(&doc, [a, line]);
        });
        doc.rollback();
        println!(
            "index, {:<16} build {build:>8.2}  update after a move {:>7.3}  drag frame {drag:>7.3} ms (move+update {update:.3})",
            if hidden { "half hidden" } else { "all shown" },
            edit_only[reps / 2],
        );
    }
}
