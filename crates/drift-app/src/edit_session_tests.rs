//! Tests of editing that need the assistant's session (scripts, import and export through
//! it) or the app's output, which are still in drift-app: they move to drift-edit with
//! `agent` and `output` (R3 S5, docs/editor-split-design.md). Copied helpers are marked with
//! where they came from.

use std::time::Instant;

use drift_core::{DVec2, Document, EntityId, EntityKind, LayerId, LineKind, Path, Wall};
use drift_edit::editor::{Editor, Pointer};
use drift_edit::tools::{Input, Modifiers, Tool, ToolKind};
use drift_geom::SnapOptions;
use serde_json::json;

use crate::agent::Session;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

// ---------------------------------------------------------------------------------------------
// Walls from lines (drift-edit's walls_from_lines/tests.rs)

const T: f64 = 114.3;

fn curves(doc: &Document) -> Vec<EntityId> {
    doc.iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. } | EntityKind::Arc { .. }))
        .map(|(id, _)| id)
        .collect()
}

/// A grid of `rows` × `cols` rooms 4 m × 3 m, as walls (L, T and X joins), exploded into
/// plain lines: what an imported plan's walls look like.
fn exploded_grid(rows: usize, cols: usize) -> (Editor, f64) {
    let mut doc = Document::new();
    // A US plan: 4½″ is one of its presets.
    doc.set_units(drift_core::Units::architectural());
    let (w, h) = (4000.0, 3000.0);
    let run = |doc: &mut Document, a: DVec2, b: DVec2| {
        let (pa, pb) = (doc.add_point(a), doc.add_point(b));
        let c = doc.add_line(pa, pb).unwrap();
        doc.set_style(c, LineKind::Construction);
        let p = doc
            .add_path(Path {
                curves: vec![c],
                closed: false,
            })
            .unwrap();
        doc.add_wall(Wall::new(p, T, LayerId::DEFAULT)).unwrap();
    };
    for j in 0..=rows {
        let y = j as f64 * h;
        run(&mut doc, v(0.0, y), v(cols as f64 * w, y));
    }
    for i in 0..=cols {
        let x = i as f64 * w;
        run(&mut doc, v(x, 0.0), v(x, rows as f64 * h));
    }
    drift_geom::walls::regenerate(&mut doc);
    let area = poche_area(&doc);
    let mut ed = Editor::new(doc);
    let walls: Vec<_> = ed.doc.walls().map(|(id, _)| id).collect();
    assert!(ed.explode_walls(&walls));
    (ed, area)
}

fn poche_area(doc: &Document) -> f64 {
    let (inputs, _) = drift_geom::walls::regen::wall_inputs(doc);
    let g = drift_geom::walls::generate(&inputs, drift_geom::walls::regen::snap(doc));
    g.regions().iter().map(|(_, _, r)| r.area).sum()
}

#[test]
fn old_script_walls_become_walls() {
    // As scripts drew a wall before #314: a centre line, a face each side held to it by a
    // relation and a distance, and a cap across each end.
    let mut s = Session::new();
    for (a, b, out) in [
        ([0, 0], [6000, 0], [0, 100]),
        ([3000, 0], [3000, 4000], [100, 0]),
    ] {
        let side = |p: [i32; 2], k: i32| json!([p[0] + k * out[0], p[1] + k * out[1]]);
        let line = |a, b| json!({ "type": "line", "from": a, "to": b });
        let mut call = |tool: &str, args: serde_json::Value| {
            let out = s.call(tool, &args);
            assert!(!out.is_error, "{tool}: {}", out.json);
            out.json
        };
        let v = call(
            "add_geometry",
            json!({ "join": false, "items": [
                line(json!(a), json!(b)),
                line(side(a, 1), side(b, 1)), line(side(a, -1), side(b, -1)),
                line(side(a, 1), side(a, -1)), line(side(b, 1), side(b, -1))
            ] }),
        );
        let made = &v["created"];
        let axis = &made[0]["id"];
        call(
            "set_construction",
            json!({ "ids": [axis], "style": "centre_line" }),
        );
        for face in [&made[1], &made[2]] {
            call(
                "add_dimensions",
                json!({ "dimensions": [{
                    "type": "point_line", "point": face["a"], "line": axis, "value": 100
                }] }),
            );
        }
    }
    let all = curves(&s.editor.doc);
    let r = s.editor.walls_from_lines(&all).unwrap();
    assert_eq!(r.walls.len(), 2, "{}", r.summary());
    assert!(
        s.editor
            .doc
            .walls()
            .all(|(_, w)| (w.thickness - 200.0).abs() < 1e-9)
    );
    // Nothing of the old walls is left loose: faces, caps and centrelines all went.
    let loose: Vec<_> = curves(&s.editor.doc)
        .into_iter()
        .filter(|id| s.editor.wall_of(*id).is_none())
        .collect();
    assert!(loose.is_empty(), "{loose:?}");
}

#[test]
fn an_imported_dxf_plan_becomes_walls() {
    // The exploded grid exported to DXF and imported again, as a plan from elsewhere comes.
    let dir = std::env::temp_dir().join(format!("drift-walls-lines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (ed, area) = exploded_grid(2, 2);
    let mut s = Session::new().with_root(dir.clone());
    s.editor = ed;
    s.editor.sync();
    let out = s.call("export", &json!({ "path": "plan.dxf" }));
    assert!(!out.is_error, "{}", out.json);
    let mut t = Session::new().with_root(dir.clone());
    t.editor.doc.set_units(drift_core::Units::architectural());
    let out = t.call("import_file", &json!({ "path": "plan.dxf" }));
    assert!(!out.is_error, "{}", out.json);
    let all = curves(&t.editor.doc);
    let r = t.editor.walls_from_lines(&all).unwrap();
    if r.walls.len() != 3 {
        // What came in, to see why.
        let dump: Vec<String> = t
            .editor
            .doc
            .iter()
            .filter_map(|(id, e)| {
                let s = t.editor.doc.shape(id)?;
                Some(format!("{id} {:?} {:?} {s:?}", e.layer, e.style))
            })
            .collect();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/walls-from-lines-dxf.txt");
        let _ = std::fs::write(out, dump.join("\n"));
    }
    assert_eq!(r.walls.len(), 3, "{}", r.summary());
    let got = poche_area(&t.editor.doc);
    assert!((got - area).abs() < 1e-3 * area, "{got} vs {area}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The private sample plans (DWG, DXF), if `DRIFT_PRIVATE_SAMPLES` names their folder: what
/// Walls from lines makes of each and how long it takes. Prints counts only, never names.
#[test]
#[ignore = "needs the private sample files"]
fn walls_from_lines_private_samples() {
    let Ok(dir) = std::env::var("DRIFT_PRIVATE_SAMPLES") else {
        return;
    };
    let mut n = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext.to_ascii_lowercase().as_str(), "dwg" | "dxf" | "pdf") {
            continue;
        }
        n += 1;
        let mut s = Session::new().with_root(path.parent().unwrap().to_path_buf());
        let name = path.file_name().unwrap().to_str().unwrap();
        let out = s.call("import_file", &json!({ "path": name }));
        if out.is_error {
            println!("sample {n} ({ext}): import failed");
            continue;
        }
        let all = curves(&s.editor.doc);
        let lines: Vec<drift_geom::walls::from_lines::LineIn> = all
            .iter()
            .filter_map(|id| {
                let e = s.editor.doc.get(*id)?;
                let EntityKind::Line { a, b } = e.kind else {
                    return None;
                };
                Some(drift_geom::walls::from_lines::LineIn {
                    id: *id,
                    group: e.layer.0,
                    seg: drift_geom::walls::Seg::Line {
                        a: s.editor.doc.point(a).ok()?,
                        b: s.editor.doc.point(b).ok()?,
                    },
                    guide: e.style == LineKind::Construction,
                })
            })
            .collect();
        let settings = drift_geom::walls::from_lines::Settings::new(0.5, vec![T], 1.0);
        let t = Instant::now();
        let found = drift_geom::walls::from_lines::find(&lines, &settings);
        let most = found.walls.iter().map(|w| w.lines.len()).max().unwrap_or(0);
        println!(
            "  finding: {:.0} ms; most lines in one wall {most}",
            t.elapsed().as_secs_f64() * 1e3
        );
        let t = Instant::now();
        let r = s.editor.walls_from_lines(&all);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        match r {
            Ok(r) => println!(
                "sample {n} ({ext}): {} curves; {}; {} kept in part; {ms:.0} ms",
                all.len(),
                r.summary(),
                r.partly.len()
            ),
            Err(e) => println!("sample {n} ({ext}): {} curves; {e}; {ms:.0} ms", all.len()),
        }
        if let Some(notice) = &s.editor.out.notice {
            println!("  notice: {notice}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The Wall tool (drift-edit's tools/wall_tests.rs)

const TOL: f64 = 0.5;

fn ptr(ed: &Editor, at: DVec2) -> Pointer {
    let mut p = Pointer::new(at, TOL);
    p.snap = ed.index.snap(
        at,
        SnapOptions {
            tolerance: TOL,
            grid: None,
            from: None,
        },
        |_| false,
    );
    p
}

fn click(ed: &mut Editor, tool: &mut dyn Tool, at: DVec2) {
    let p = ptr(ed, at);
    tool.handle(Input::Hover(p), ed);
    tool.handle(Input::Click(p, Modifiers::default()), ed);
}

fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0;
    ed.show_centrelines = true;
    ed
}

/// Draw a run through `pts` and finish it.
fn run(ed: &mut Editor, pts: &[DVec2]) {
    let mut tool = ToolKind::Wall.create();
    for at in pts {
        click(ed, tool.as_mut(), *at);
    }
    tool.handle(Input::Finish, ed);
}

#[test]
fn walls_print_their_faces_not_their_centrelines_or_butts() {
    let mut ed = editor();
    run(&mut ed, &[v(0.0, 0.0), v(200.0, 0.0)]);
    // A thinner wall of another poché teed into it: it butts against the host's face.
    // (Another material: faces only, no poché.)
    ed.prefs.wall_thickness = 6.0;
    ed.prefs.wall_poche.on = false;
    run(&mut ed, &[v(100.0, 80.0), v(100.0, 5.0)]);
    assert_eq!(ed.doc.fills().count(), 1, "the poché of the host");
    let ctx = eframe::egui::Context::default();
    let painter = eframe::egui::Painter::new(
        ctx,
        eframe::egui::LayerId::background(),
        eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(800.0, 800.0),
        ),
    );
    let d = crate::output::model_drawing(
        &mut ed,
        &drift_edit::fills::PatternLibrary::default(),
        &painter,
    );
    let lines = d
        .items
        .iter()
        .filter(|i| matches!(i.prim, drift_draft::page::Prim::Line(..)))
        .count();
    // The host's two faces and caps, the branch's two faces and its far cap: not the
    // centrelines (construction) nor the butt edge along the host's face.
    assert_eq!(lines, 7);
}

/// A new drawing made through the live link keeps Drift's tool preferences, as one made in
/// Drift does; the server's own next drawing starts from its defaults, with any area
/// pickable.
#[test]
fn the_assistant_keeps_drifts_tool_preferences_on_a_new_drawing() {
    use crate::agent::{LiveChange, LiveDoc, call_live};
    use drift_edit::editor::EditPrefs;
    let mut ed = Editor::new(Document::new());
    ed.prefs.wall_thickness = 115.5;
    ed.prefs.polygon_sides = 7;
    ed.prefs.fill_new_shapes = true;
    ed.prefs.auto_relations = false;
    let before = ed.prefs.clone();
    let live = LiveDoc {
        editor: &mut ed,
        version: Default::default(),
        path: None,
        meta: Default::default(),
        ctx: eframe::egui::Context::default(),
        new_rules: Default::default(),
    };
    // (The new drawing is handed over for a tab of its own, which takes its preferences from
    // the drawing in front: this one, given back as it was.)
    let (out, change) = call_live(live, "new_drawing", &json!({}), None);
    assert!(
        matches!(change, Some(LiveChange::Opened { .. })),
        "{}",
        out.json
    );
    assert_eq!(ed.prefs, before);

    let mut s = Session::new();
    s.editor.prefs.wall_thickness = 115.5;
    let out = s.call("new_drawing", &json!({}));
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(
        s.editor.prefs,
        EditPrefs {
            auto_relations: true,
            pick_any_area: true,
            ..Default::default()
        }
    );
}

// ---------------------------------------------------------------------------------------------
// Output during a block edit

/// A block of a 20 × 10 rectangle, its copy where it was made and a second 100 to the right,
/// the first copy edited in place with a line drawn in it.
fn block_being_edited() -> Editor {
    let mut ed = Editor::new(Document::new());
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let p = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)]
        .map(|(x, y)| ed.doc.add_point(v(x, y)));
    ed.selection = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Rectangle");
    let copy = ed.make_block("Box").unwrap();
    let i = *ed.doc.instance(copy).unwrap();
    ed.place_instance(i.block, i.at + v(100.0, 0.0), 0.0, false);
    ed.edit_block(copy);
    ed.doc.begin();
    let (a, b) = (ed.doc.add_point(v(2.0, 2.0)), ed.doc.add_point(v(8.0, 2.0)));
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed
}

fn output_painter() -> eframe::egui::Painter {
    eframe::egui::Painter::new(
        eframe::egui::Context::default(),
        eframe::egui::LayerId::background(),
        eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(800.0, 800.0),
        ),
    )
}

/// Export and print made during a block edit draw the drawing as finishing would: the block
/// once, as it now stands, in every copy; and the edit goes on.
#[test]
fn output_during_a_block_edit_is_the_finished_drawing() {
    use crate::output::{
        CadFormat, PdfPlacement, as_finished, cad_file, model_drawing, sheet_pages,
    };
    let painter = output_painter();
    let mut patterns = drift_edit::fills::PatternLibrary::default();
    let mut editing = block_being_edited();
    let mut finished = block_being_edited();
    finished.finish_block_edit();
    let undo = editing.history.undo_label().map(str::to_owned);
    // The model (DXF R12's drawing), the DXF itself, and the sheets (print and PDF).
    let model = as_finished(&mut editing, |ed| model_drawing(ed, &patterns, &painter));
    assert_eq!(model, model_drawing(&mut finished, &patterns, &painter));
    // (The drawing as it is here draws the copy and the edit's curves both.)
    assert_ne!(model, model_drawing(&mut editing, &patterns, &painter));
    let dxf = as_finished(&mut editing, |ed| {
        cad_file(ed, &patterns, &painter, CadFormat::DxfR12)
    })
    .unwrap();
    assert_eq!(
        dxf,
        cad_file(&mut finished, &patterns, &painter, CadFormat::DxfR12).unwrap()
    );
    let pages = as_finished(&mut editing, |ed| {
        sheet_pages(ed, &mut patterns, &painter, "Box", PdfPlacement::Fit)
    });
    assert_eq!(
        pages,
        sheet_pages(
            &mut finished,
            &mut patterns,
            &painter,
            "Box",
            PdfPlacement::Fit
        )
    );
    // Still editing, nothing undone or added.
    assert!(editing.block_edit.is_some());
    assert_eq!(editing.history.undo_label().map(str::to_owned), undo);
    assert_eq!(editing.doc.groups().count(), 1);
}

/// The selection exported during a block edit: what is picked inside it, the copy being
/// edited not drawn as well.
#[test]
fn the_selection_exported_during_a_block_edit_is_drawn_once() {
    let painter = output_painter();
    let patterns = drift_edit::fills::PatternLibrary::default();
    let mut ed = block_being_edited();
    let g = ed.edit_group().unwrap();
    let line = ed.doc.group(g).unwrap().members.iter().copied().find(|id| {
        matches!(ed.doc.shape(*id), Some(drift_core::Shape::Line { a, .. }) if a == v(2.0, 2.0))
    });
    ed.selection = line.into_iter().collect();
    let only = crate::output::Scope::of_selection(&ed, None);
    let d = crate::output::model_page(&mut ed, &patterns, &painter, only.as_ref(), false);
    assert_eq!(d.items.len(), 1, "{:?}", d.items);
}

/// Every DXF and DWG export has a layer 0, as those formats need; a new drawing has none of
/// its own, so its export's layer 0 is empty and what was drawn is on the drawing's layer
/// (#423).
#[cfg(feature = "dwg")]
#[test]
fn every_dxf_and_dwg_export_contains_a_layer_0_empty_when_the_drawing_has_none() {
    use crate::output::{CadFormat, cad_file};
    let painter = output_painter();
    let patterns = drift_edit::fills::PatternLibrary::default();
    let mut ed = Editor::default();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(100.0, 0.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    assert!(ed.doc.layers().all(|(_, l)| l.name != "0"));
    for format in CadFormat::ALL {
        let bytes = cad_file(&mut ed, &patterns, &painter, format).unwrap();
        let back = match format {
            CadFormat::Dwg => drift_io::dwg_import::read(&bytes, 1.0),
            CadFormat::Dxf | CadFormat::DxfR12 => {
                drift_io::dxf::read(&String::from_utf8(bytes).unwrap(), 1.0)
            }
        }
        .unwrap();
        let name = format.label();
        assert!(back.layers.iter().any(|l| l.name == "0"), "{name}");
        assert_eq!(back.entities.len(), 1, "{name}");
        assert_ne!(back.entities[0].layer, "0", "{name}");
    }
}
