//! Viewport torture tests: the 10,000-curve sketch through the app's frames and the GPU frame
//! build. Opt-in (they're slow in debug builds):
//!
//! `cargo test --release -p drift-app perf -- --ignored --nocapture --test-threads=1`
//!
//! The editing ones (`perf_editor_pipeline` and the rest) are drift-edit's `perf_tests`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use drift_core::{Bounds, DVec2, Document, EntityId};
use drift_render::{Camera, Palette, Viewport, build_frame};

use drift_edit::editor::Editor;
use drift_edit::test_sketches::torture_sketch;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// Run `f` `n` times; mean, worst and median, in milliseconds. (The median is what one
/// call costs when the machine doesn't get in the way: a single descheduled call moves the
/// mean of a few, not it.)
fn time(n: usize, mut f: impl FnMut(usize)) -> (f64, f64, f64) {
    let mut each = Vec::with_capacity(n);
    let start = Instant::now();
    for i in 0..n {
        let t = Instant::now();
        f(i);
        each.push(t.elapsed());
    }
    each.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    (
        start.elapsed().as_secs_f64() * 1e3 / n as f64,
        each.last().map_or(0.0, |d| ms(*d)),
        each.get(n / 2).map_or(0.0, |d| ms(*d)),
    )
}

fn report(label: &str, (mean, worst, median): (f64, f64, f64)) {
    let flag = if worst > 16.7 {
        "  ⚠ over a 60 fps frame"
    } else {
        ""
    };
    println!(
        "{label:<46} mean {mean:>9.2} ms   median {median:>9.2} ms   worst {worst:>9.2} ms{flag}"
    );
}

#[test]
#[ignore = "torture test: run with --release --ignored --nocapture"]
fn perf_editor_pipeline_frames() {
    println!();
    let (doc, _) = torture_sketch();
    let ed = Editor::new(doc);
    let items = ed.items_styled(true, true);
    // The GPU frame at three zooms (the rest of the pipeline is drift-edit's
    // `perf_editor_pipeline`).
    let viewport = Viewport {
        size_px: v(2560.0, 1440.0),
        pixels_per_point: 2.0,
        srgb_target: false,
        imperial_grid: false,
        grid: drift_render::GridSpec::Auto,
        thin_lines: false,
        show_grid: true,
        show_axes: true,
        dash_world: None,
    };
    let palette = Palette::dark();
    let bounds = ed.bounds();
    for (label, zoom) in [
        ("fit", 1.0),
        ("zoomed in ×10", 10.0),
        ("zoomed in ×100", 100.0),
    ] {
        let mut camera = Camera::default();
        camera.fit(bounds, viewport.size_px / viewport.pixels_per_point, 20.0);
        camera.zoom_at(DVec2::ZERO, zoom);
        let mut instances = 0;
        let r = time(20, |k| {
            camera.pan(v(f64::from(k as u32 % 5), 1.0));
            let f = build_frame(&items, &camera, viewport, &palette);
            instances = f.segments.len() + f.arcs.len();
        });
        report(
            &format!("GPU frame build, {label} ({instances} instances)"),
            r,
        );
    }
}

#[test]
#[ignore = "torture test: run with --release --ignored --nocapture"]
fn perf_app_frames() {
    use eframe::egui::{self, Pos2};
    use egui_kittest::Harness;

    if !crate::test_gpu::available() {
        return;
    }
    let mut h = Harness::builder()
        .with_size([1920.0, 1080.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    let (doc, curves) = torture_sketch();
    h.state_mut().drawing.editor = Editor::new(perf_scale(doc));
    let fit = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(fit);
    h.run();
    // Fitted; let the camera moves below stick (as a mouse pan or zoom would).
    h.state_mut().drawing.view.fit_target = None;
    println!("\n{curves} curves in the full app at 1920 × 1080:");

    let frame = |h: &mut Harness<'_, crate::DriftApp>| {
        let t = Instant::now();
        h.step();
        t.elapsed()
    };
    let phase = |label: &str,
                 h: &mut Harness<'_, crate::DriftApp>,
                 f: &mut dyn FnMut(&mut Harness<'_, crate::DriftApp>, usize)| {
        let mut times = Vec::new();
        for k in 0..60 {
            f(h, k);
            times.push(frame(h));
        }
        times.sort();
        let mean = times.iter().sum::<Duration>().as_secs_f64() * 1e3 / times.len() as f64;
        let p95 = times[times.len() * 95 / 100].as_secs_f64() * 1e3;
        let worst = times.last().unwrap().as_secs_f64() * 1e3;
        let flag = if p95 > 16.7 {
            "  ⚠ p95 over a 60 fps frame"
        } else {
            ""
        };
        println!(
            "{label:<40} mean {mean:>7.2} ms   p95 {p95:>7.2} ms   worst {worst:>7.2} ms{flag}"
        );
    };
    let centre = Pos2::new(1000.0, 540.0);
    phase("idle, whole sketch in view", &mut h, &mut |_, _| {});
    phase("hovering across the sketch", &mut h, &mut |h, k| {
        h.hover_at(Pos2::new(
            300.0 + (k as f32 * 23.0) % 1300.0,
            200.0 + (k as f32 * 17.0) % 700.0,
        ));
    });
    phase("panning, whole sketch", &mut h, &mut |h, _| {
        h.state_mut()
            .drawing
            .view
            .camera
            .pan(egui::emath::Vec2::new(4.0, 2.0).into_dvec());
    });
    phase("zooming in", &mut h, &mut |h, _| {
        let c = h.state().drawing.view.camera;
        let _ = c;
        h.state_mut().drawing.view.camera.zoom_at(DVec2::ZERO, 1.05);
    });
    println!(
        "  scale after zooming in: {}",
        h.state().drawing.view.camera.scale
    );
    phase("panning, zoomed in", &mut h, &mut |h, _| {
        h.state_mut().drawing.view.camera.pan(v(6.0, 3.0));
    });
    phase("zooming out past everything", &mut h, &mut |h, _| {
        h.state_mut()
            .drawing
            .view
            .camera
            .zoom_at(DVec2::ZERO, 1.0 / 1.12);
    });
    // A thousand curves picked: emphasis, handles, combs, inspector.
    let some: BTreeSet<EntityId> = h
        .state()
        .drawing
        .editor
        .doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id)
        .take(1000)
        .collect();
    let fit = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(fit);
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.state_mut().drawing.editor.selection = some;
    phase("1,000 picked, hovering", &mut h, &mut |h, k| {
        h.hover_at(Pos2::new(400.0 + (k as f32 * 31.0) % 1200.0, centre.y));
    });
    let mut gpu = Vec::new();
    for _ in 0..3 {
        let t = Instant::now();
        let _ = h.render();
        gpu.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!(
        "{:<40} {:.1} / {:.1} / {:.1} ms (incl. reading the image back)",
        "full GPU render", gpu[0], gpu[1], gpu[2]
    );
}

trait IntoDVec {
    fn into_dvec(self) -> DVec2;
}

impl IntoDVec for eframe::egui::emath::Vec2 {
    fn into_dvec(self) -> DVec2 {
        DVec2::new(f64::from(self.x), f64::from(self.y))
    }
}

/// The drawing of issue #150 (49 solid fills, 39 block copies, notes in an embedded font, a
/// view's crop), from `DRIFT_ZOOM_FIXTURE` or `tests/fixtures`; without it, a stand-in with
/// what made zooming in slow: fills, a group and a view's dashed crop.
fn zoom_drawing() -> (Document, drift_io::Metadata) {
    let path = std::env::var("DRIFT_ZOOM_FIXTURE").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/athenian_bar_shelves.drift"
        )
        .into()
    });
    if let Ok(text) = std::fs::read_to_string(&path) {
        println!("zoom drawing: {path}");
        return drift_io::load(&text).expect("the zoom drawing loads");
    }
    println!("zoom drawing: a stand-in ({path} isn't there)");
    let mut doc = Document::new();
    doc.begin();
    let mut first = Vec::new();
    for k in 0..40 {
        let o = v(f64::from(k % 8) * 300.0, f64::from(k / 8) * 200.0);
        let p = [(0.0, 0.0), (250.0, 0.0), (250.0, 150.0), (0.0, 150.0)]
            .map(|(x, y)| doc.add_point(o + v(x, y)));
        let lines: Vec<EntityId> = (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let fill = drift_core::Fill::new(
            lines.clone(),
            o + v(125.0, 75.0),
            drift_core::FillKind::Solid,
        );
        doc.add_fill(fill);
        if k == 0 {
            first = lines;
        }
    }
    doc.add_group(drift_core::Group {
        name: "Group".into(),
        members: first.into_iter().collect(),
    })
    .unwrap();
    doc.add_view(drift_core::View::new(
        "Plan",
        Bounds {
            min: v(-50.0, -50.0),
            max: v(2450.0, 1050.0),
        },
        50.0,
    ));
    doc.commit("Zoom drawing");
    (doc, drift_io::Metadata::default())
}

/// Issue #150: zoomed in on the same spot, a frame must cost about what it does at 100%
/// (it was 2 ms at 100% and 60 ms at 10,000%: dashed frames were cut into dashes across
/// their whole length on screen, not just the part that shows).
#[test]
#[ignore = "torture test: run with --release --ignored --nocapture"]
fn perf_zoom_frame_cost() {
    use egui_kittest::Harness;

    if !crate::test_gpu::available() {
        return;
    }
    let (doc, meta) = zoom_drawing();
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    h.state_mut()
        .replace_document(perf_scale(doc), "zoom".into(), None, meta, true);
    h.state_mut().show_view_crops = true;
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    let fitted = h.state().drawing.view.camera;
    // About the middle, and about a fill's seed (something is on screen at every zoom).
    let seeds: Vec<DVec2> = h
        .state()
        .drawing
        .editor
        .doc
        .fills()
        .map(|(_, f)| f.seed)
        .collect();
    let anchors = [fitted.center, seeds[seeds.len() / 2]];
    for anchor in anchors {
        println!("\nzoomed in about {:.1}, {:.1}:", anchor.x, anchor.y);
        let mut at_100 = 0.0;
        for percent in [100.0, 1000.0, 3000.0, 10000.0] {
            h.state_mut().drawing.view.camera = drift_render::Camera {
                turn: Default::default(),
                center: anchor,
                // Zoom as the status bar shows it: real size on a 96 dpi screen.
                scale: percent / 100.0 * 96.0 / 25.4,
            };
            h.step();
            let (step, worst, _) = time(20, |_| h.step());
            let (render, _, _) = time(3, |_| {
                let _ = h.render();
            });
            println!(
                "{percent:>7}%   frame {step:>7.2} ms (worst {worst:>6.2})   GPU render and read back {render:>7.2} ms"
            );
            if percent == 100.0 {
                at_100 = step;
            } else {
                assert!(
                    step < (at_100 * 3.0).max(at_100 + 3.0),
                    "a frame at {percent}% took {step:.2} ms, {at_100:.2} ms at 100%"
                );
            }
        }
    }
}

/// Annotations at print size: frame cost through a zoom sweep (20 steps from a tenth of fit
/// to ten times it) of a drawing with 600 dimensions and 100 notes, at 1:1
/// (most labels bars when fitted) and at 1:20 (labels about 8–20 points high
/// when fitted). The ladder keeps text from being laid out anew at every step.
#[test]
#[ignore = "torture test: run with --release --ignored --nocapture"]
fn perf_annotation_zoom_sweep() {
    use drift_core::{Anchor, Annotation, Constraint, DraftStyle, Leader, LeaderEnd, LeaderShape};
    use egui_kittest::Harness;

    if !crate::test_gpu::available() {
        return;
    }
    // A 20 × 30 grid of 400 mm bars, each dimensioned, and a note on every sixth.
    let annotated = |n: f64| {
        let mut doc = Document::new();
        doc.set_draft_style(DraftStyle {
            scale: n,
            ..doc.draft_style()
        });
        for row in 0..30 {
            for col in 0..20 {
                let (x, y) = (f64::from(col) * 600.0, f64::from(row) * 300.0);
                let a = doc.add_point(DVec2::new(x, y));
                let b = doc.add_point(DVec2::new(x + 400.0, y));
                doc.add_line(a, b).unwrap();
                let id = doc
                    .add_constraint(Constraint::Distance { a, b, value: 400.0 })
                    .unwrap();
                doc.set_placement(id, DVec2::new(0.0, 4.0)).unwrap();
                if (row * 20 + col) % 6 == 0 {
                    doc.add_annotation(Annotation::Note {
                        text: format!("BAR {row}-{col}"),
                        at: DVec2::new(x + 200.0, y + 150.0),
                        leaders: vec![Leader {
                            to: Anchor::Free(DVec2::new(x + 200.0, y)),
                            end: LeaderEnd::Arrow,
                            shape: LeaderShape::Straight,
                            shoulder: true,
                            shoulder_len: Leader::SHOULDER,
                            size: None,
                            attach: drift_core::Attach::Top,
                        }],
                        style: Default::default(),
                    })
                    .unwrap();
                }
            }
        }
        doc
    };
    let mut h = Harness::builder()
        .with_size([1920.0, 1080.0])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| crate::DriftApp::new(cc));
    h.run();
    println!("\n600 dimensions, 100 notes at 1920 × 1080: frame ms through a zoom sweep");
    for n in [1.0, 20.0] {
        h.state_mut().replace_document(
            annotated(n),
            "annotated".into(),
            None,
            Default::default(),
            true,
        );
        h.run();
        let fit = h.state().fit_bounds();
        h.state_mut().drawing.view.fit_target = Some(fit);
        h.run();
        h.state_mut().drawing.view.fit_target = None;
        let fitted = h.state().drawing.view.camera;
        let mut steps = Vec::new();
        let start = Instant::now();
        for k in 0..20 {
            let zoom = 0.1 * 100f64.powf(f64::from(k) / 19.0);
            h.state_mut().drawing.view.camera.scale = fitted.scale * zoom;
            let t = Instant::now();
            h.step();
            steps.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let total = start.elapsed().as_secs_f64() * 1e3;
        let mut sorted = steps.clone();
        sorted.sort_by(f64::total_cmp);
        let line: Vec<String> = steps.iter().map(|s| format!("{s:.1}")).collect();
        println!(
            "1:{n:<3}  mean {:>6.2}  median {:>6.2}  worst {:>6.2}  [{}]",
            total / 20.0,
            sorted[10],
            sorted[19],
            line.join(" ")
        );
    }
}

/// `doc` at the drawing scale `DRIFT_PERF_SCALE` names (1 : n), if set: the frame tests run
/// with annotations at print size, legible or greeked as the scale makes them.
fn perf_scale(mut doc: Document) -> Document {
    if let Some(n) = std::env::var("DRIFT_PERF_SCALE")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| *n > 0.0)
    {
        doc.set_draft_style(drift_core::DraftStyle {
            scale: n,
            ..doc.draft_style()
        });
        println!("(drawing scale 1:{n})");
    }
    doc
}

/// A sheet's list of 1,000 keynotes, each of two or three lines: what working it out takes after
/// an edit, and asking for it again as every frame does.
#[test]
#[ignore = "perf baseline: run with --release --ignored --nocapture"]
fn perf_keynote_legend() {
    use drift_core::{DVec2, PaperTable, Shows, TableSource};
    let mut p = crate::sheet_notes::tests::plan();
    let text = "Two layers of 5/8\" type X gypsum board, joints staggered, taped and finished to \
                level 4, to the underside of the deck above";
    let rows: Vec<_> = (0..990)
        .map(|n| {
            let group = format!("Division {}", n / 50);
            (format!("A{n}"), text.to_owned(), Some(group))
        })
        .collect();
    p.ed.doc.put_keynotes(&rows).unwrap();
    let mut t = PaperTable::new(TableSource::Keynotes, DVec2::new(20.0, 280.0));
    t.shows = Shows::All;
    let sheet = p.ed.doc.sheet(p.sheet).unwrap();
    let on = crate::sheet_notes::SheetFields::at(&p.ed.doc, sheet, p.sheet);
    let start = Instant::now();
    let rows = crate::sheet_tables::boxes(&on, &t).cells.len();
    let first = start.elapsed().as_secs_f64() * 1e3;
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(crate::sheet_tables::boxes(&on, &t).cells.len(), rows);
    }
    let again = start.elapsed().as_secs_f64() * 10.0;
    println!("{rows} rows: {first:.1} ms after an edit, {again:.3} ms again");
}

/// Legends of all sheets, 20 of them, of a drawing with 20,000 lines, 2,000 hatches and 2,000
/// copies of a block: what finding their rows takes after an edit, and asking again.
#[test]
#[ignore = "perf baseline: run with --release --ignored --nocapture"]
fn perf_legends() {
    use drift_core::{
        Block, BlockItem, Bounds, DVec2, Document, Fill, FillKind, Hatch, Instance, LineKind,
        Shape, Sheet, Shows, TableSource, View, Viewport,
    };
    let mut doc = Document::new();
    let block = doc.add_block(Block {
        name: "Chair".into(),
        items: vec![BlockItem {
            shape: Shape::Circle {
                center: DVec2::ZERO,
                radius: 20.0,
            },
            style: LineKind::Solid,
            appearance: Default::default(),
            under: false,
            hidden: false,
        }],
        ..Block::default()
    });
    for k in 0..5_000 {
        let at = DVec2::new(f64::from(k % 100), f64::from(k / 100)) * 300.0;
        let c = [(0.0, 0.0), (200.0, 0.0), (200.0, 200.0), (0.0, 200.0)];
        let c = c.map(|(x, y)| doc.add_point(at + DVec2::new(x, y)));
        let sides = (0..4).map(|k| doc.add_line(c[k], c[(k + 1) % 4]).unwrap());
        let sides: Vec<_> = sides.collect();
        if k < 2_000 {
            let kind = FillKind::Hatch(Hatch::new("ANSI31"));
            doc.add_fill(Fill::new(sides, at + 20.0, kind));
            doc.add_instance(Instance::new(block, at + 100.0)).unwrap();
        }
    }
    // (One layer no view draws anything of, so that all of it is gone through for it.)
    doc.add_layer(drift_core::Layer::new("Empty"));
    let mut first = None;
    for k in 0..20 {
        let min = DVec2::new(1500.0 * f64::from(k), 0.0);
        let max = min + DVec2::new(3000.0, 15_000.0);
        let v = doc.add_view(View::new("Plan", Bounds { min, max }, 100.0));
        let mut s = Sheet::new("Plan");
        s.viewports.push(Viewport::new(v, DVec2::new(200.0, 150.0)));
        first = Some(doc.add_sheet(s));
    }
    let on = first.unwrap();
    let mut ed = Editor::new(doc);
    let sheet = ed.doc.sheet(on).unwrap().clone();
    ed.fill_shapes();
    ed.copy_fills();
    let legends = TableSource::ALL.into_iter().filter(|s| s.is_legend());
    for source in legends {
        let start = Instant::now();
        let rows = ed.legend_rows(on, &sheet, source, Shows::Sheets).len();
        let found = start.elapsed().as_secs_f64() * 1e3;
        let start = Instant::now();
        for _ in 0..100 {
            assert_eq!(
                ed.legend_rows(on, &sheet, source, Shows::Sheets).len(),
                rows
            );
        }
        let again = start.elapsed().as_secs_f64() * 10.0;
        println!(
            "{}: {rows} rows, {found:.1} ms, {again:.3} ms again",
            source.label()
        );
    }
}
