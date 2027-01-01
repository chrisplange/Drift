use serde_json::{Value, json};

use super::*;

/// Call a tool that must succeed.
fn ok(s: &mut Session, name: &str, args: Value) -> Value {
    let out = s.call(name, &args);
    assert!(!out.is_error, "{name} failed: {}", out.json);
    out.json
}

fn err(s: &mut Session, name: &str, args: Value) -> String {
    let out = s.call(name, &args);
    assert!(out.is_error, "{name} should have failed: {}", out.json);
    out.json["error"].as_str().unwrap_or_default().to_owned()
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut v = v;
    for k in path {
        v = &v[*k];
    }
    v.as_str().unwrap_or_else(|| panic!("no {path:?} in {v}"))
}

/// A rough 3600 × 3000 room, as a model might sketch it.
fn rough_room(s: &mut Session) -> Value {
    ok(
        s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 3550, "height": 3080 }] }),
    )
}

#[test]
fn a_room_is_drawn_constrained_and_measured() {
    let mut s = Session::new();
    let made = rough_room(&mut s);
    let room = &made["created"][0];
    assert_eq!(made["relations_added"], 4, "{made}");
    let bottom = str_at(room, &["sides", "bottom"]).to_owned();
    let left = str_at(room, &["sides", "left"]).to_owned();
    let corner = str_at(room, &["corners", "bottom_left"]).to_owned();
    let v = ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [
            { "type": "length", "line": bottom, "value": 3600 },
            { "type": "length", "line": left, "value": "3 m" }
        ]}),
    );
    assert_eq!(v["added"].as_array().map(Vec::len), Some(2), "{v}");
    ok(
        &mut s,
        "add_relations",
        json!({ "relations": [{ "type": "fix", "point": corner, "at": [0, 0] }] }),
    );
    let a = ok(&mut s, "analyze", json!({}));
    assert_eq!(a["dof"], 0, "{a}");
    assert_eq!(a["fully_defined"], true);
    let regions = a["regions"].as_array().expect("regions");
    assert_eq!(regions.len(), 1, "{a}");
    let area = regions[0]["area_m2"].as_f64().expect("area");
    assert!((area - 10.8).abs() < 1e-6, "area {area}");
    assert!(a["open_ends"].as_array().is_some_and(Vec::is_empty));
    // Each change was one step: undo the fix, the dimensions, the rectangle.
    assert_eq!(s.editor.history.undo_depth(), 3);
    let m = ok(&mut s, "measure", json!({ "a": bottom }));
    assert!(
        (m["length"]["mm"].as_f64().unwrap() - 3600.0).abs() < 1e-6,
        "{m}"
    );
    ok(
        &mut s,
        "add_fill",
        json!({ "at": [1800, 1500], "kind": "hatch", "pattern": "ANSI31", "scale": 20 }),
    );
    ok(
        &mut s,
        "add_text",
        json!({ "text": "LIVING", "at": [1800, 1500], "align": "center", "height": 150 }),
    );
    let out = s.call("render", &json!({ "width": 800 }));
    save_png("agent_render_room_defined.png", out.image.as_deref());
}

/// Keep a render to look at (in target/tmp).
fn save_png(name: &str, png: Option<&[u8]>) {
    let tmp = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    let _ = std::fs::create_dir_all(&tmp);
    if let Some(png) = png {
        let _ = std::fs::write(tmp.join(name), png);
    }
}

#[test]
fn a_failed_change_leaves_the_drawing_as_it_was() {
    let mut s = Session::new();
    let made = rough_room(&mut s);
    let bottom = str_at(&made["created"][0], &["sides", "bottom"]).to_owned();
    let top = str_at(&made["created"][0], &["sides", "top"]).to_owned();
    let before = s.editor.doc.clone();
    let depth = s.editor.history.undo_depth();
    // The second dimension conflicts with the first (opposite sides of a rectangle).
    let e = err(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [
            { "type": "length", "line": bottom, "value": 3600 },
            { "type": "length", "line": top, "value": 4000 }
        ]}),
    );
    assert!(e.contains("dimensions[1]"), "{e}");
    assert_eq!(s.editor.history.undo_depth(), depth);
    assert_eq!(s.editor.doc.constraint_count(), before.constraint_count());
    let a = ok(&mut s, "analyze", json!({}));
    assert!(a["conflicts"].as_array().is_some_and(Vec::is_empty));
}

#[test]
fn relations_and_variables_drive_the_sketch() {
    let mut s = Session::new();
    // Two lines, roughly perpendicular and sharing a point.
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "auto_relations": false, "items": [
            { "type": "line", "from": [0, 0], "to": [1000, 30] },
            { "type": "line", "from": [0, 0], "to": [-20, 800] }
        ]}),
    );
    let a = str_at(&made["created"][0], &["id"]).to_owned();
    let b = str_at(&made["created"][1], &["id"]).to_owned();
    assert_eq!(
        made["created"][0]["a"], made["created"][1]["a"],
        "lines share their start"
    );
    ok(
        &mut s,
        "add_relations",
        json!({ "relations": [{ "type": "horizontal", "line": a }, { "type": "perpendicular", "a": a, "b": b }] }),
    );
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": 2400 }] }),
    );
    let d = ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "length", "line": a, "value": "W" }, { "type": "length", "line": b, "value": "W/2" }] }),
    );
    assert_eq!(d["added"][0]["expression"], "W", "{d}");
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": "3 m" }] }),
    );
    let m = ok(&mut s, "measure", json!({ "a": b }));
    assert!(
        (m["length"]["mm"].as_f64().unwrap() - 1500.0).abs() < 1e-6,
        "{m}"
    );
    let m = ok(&mut s, "measure", json!({ "a": a, "b": b }));
    assert!((m["angle"].as_f64().unwrap() - 90.0).abs() < 1e-6, "{m}");
    // A relation that is already true is skipped, not refused.
    let r = ok(
        &mut s,
        "add_relations",
        json!({ "relations": [{ "type": "horizontal", "line": a }] }),
    );
    assert_eq!(r["skipped"].as_array().map(Vec::len), Some(1), "{r}");
}

#[test]
fn render_returns_a_png_with_ink_where_the_drawing_is() {
    let mut s = Session::new();
    rough_room(&mut s);
    let out = s.call("render", &json!({ "width": 400 }));
    assert!(!out.is_error, "{}", out.json);
    let png = out.image.expect("an image");
    save_png("agent_render_room.png", Some(&png));
    assert_eq!(&png[1..4], b"PNG");
    let img = tiny_skia::Pixmap::decode_png(&png).expect("decodes");
    assert_eq!(img.width().max(img.height()), 400);
    let px = |x: u32, y: u32| img.pixel(x, y).expect("in the picture");
    // The room's outline is drawn (blue: it can still move) and its middle is blank.
    let mpp = out.json["mm_per_pixel"].as_f64().unwrap();
    let r = &out.json["region"];
    let to_px = |x: f64, y: f64| {
        (
            ((x - r[0].as_f64().unwrap()) / mpp) as u32,
            ((r[3].as_f64().unwrap() - y) / mpp) as u32,
        )
    };
    let (cx, cy) = to_px(1775.0, 1540.0);
    let mid = px(cx, cy);
    assert!(mid.red() > 240 && mid.green() > 240, "middle is paper");
    let (lx, ly) = to_px(0.0, 1000.0);
    let ink = (lx.saturating_sub(2)..=lx + 2).any(|x| {
        let p = px(x, ly);
        i32::from(p.blue()) > i32::from(p.red()) + 60
    });
    assert!(ink, "the left wall is drawn in blue");
}

#[test]
fn modify_tools_work_through_the_session() {
    let mut s = Session::new();
    let made = rough_room(&mut s);
    let room = &made["created"][0];
    let right = str_at(room, &["sides", "right"]).to_owned();
    let corner = str_at(room, &["corners", "top_right"]).to_owned();
    ok(
        &mut s,
        "fillet_chamfer",
        json!({ "corner": corner, "radius": 300 }),
    );
    let arcs = ok(&mut s, "list_entities", json!({ "kind": "arc" }));
    assert_eq!(arcs["count"], 1, "{arcs}");
    let off = ok(
        &mut s,
        "offset",
        json!({ "id": right, "distance": 200, "side": [5000, 1500] }),
    );
    assert!(
        off["created"].as_array().is_some_and(|c| c.len() >= 4),
        "{off}"
    );
    let a = ok(&mut s, "analyze", json!({}));
    assert_eq!(
        a["regions"].as_array().map(Vec::len),
        Some(2),
        "a wall: the room and its ring"
    );
    ok(&mut s, "undo", json!({ "steps": 2 }));
    let arcs = ok(&mut s, "list_entities", json!({ "kind": "arc" }));
    assert_eq!(arcs["count"], 0);
    ok(&mut s, "redo", json!({}));
    let arcs = ok(&mut s, "list_entities", json!({ "kind": "arc" }));
    assert_eq!(arcs["count"], 1);
}

/// Assigning a filled shape's outline to a layer takes its fill along (#266).
#[test]
fn layers_assign_takes_a_shapes_fill() {
    let mut s = Session::new();
    // A filled rectangle, as the drawing tools make one.
    let ed = &mut s.editor;
    ed.prefs.fill_new_shapes = true;
    ed.doc.begin();
    let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];
    let p: Vec<_> = corners
        .iter()
        .map(|(x, y)| ed.doc.add_point(drift_core::DVec2::new(*x, *y)))
        .collect();
    let sides: Vec<_> = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    let fill = ed.fill_new_shape(&sides).expect("a shape's fill");
    ed.commit("Rectangle");
    let ids: Vec<Value> = sides.iter().map(|c| json!(c.to_string())).collect();
    let l = ok(&mut s, "layers", json!({ "create": [{ "name": "Walls" }] }));
    let walls = l["created"][0].as_str().unwrap().to_owned();
    ok(
        &mut s,
        "layers",
        json!({ "assign": { "layer": "Walls", "ids": ids } }),
    );
    let fill = s.editor.doc.fill(fill).unwrap();
    assert_eq!(fill.layer.to_string(), walls);
}

#[test]
fn layers_fills_and_text() {
    let mut s = Session::new();
    rough_room(&mut s);
    let l = ok(
        &mut s,
        "layers",
        json!({ "create": [
            { "name": "Walls", "color": "#aa0000", "weight_mm": 0.5 },
            { "name": "Fine", "weight_mm": 0.09 }
        ] }),
    );
    let walls = l["created"][0].as_str().unwrap().to_owned();
    let lines = ok(&mut s, "list_entities", json!({ "kind": "line" }));
    let ids: Vec<Value> = lines["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].clone())
        .collect();
    ok(
        &mut s,
        "layers",
        json!({ "assign": { "layer": "Walls", "ids": ids } }),
    );
    let lines = ok(&mut s, "list_entities", json!({ "layer": walls }));
    assert_eq!(lines["count"], 4);
    let f = ok(
        &mut s,
        "add_fill",
        json!({ "at": [1000, 1000], "kind": "hatch", "pattern": "ANSI31" }),
    );
    assert!(
        (f["area_mm2"].as_f64().unwrap() - 3550.0 * 3080.0).abs() < 1e-3,
        "{f}"
    );
    err(&mut s, "add_fill", json!({ "at": [9000, 9000] }));
    let t = ok(
        &mut s,
        "add_text",
        json!({ "text": "LIVING", "at": [1500, 1500], "height": 200 }),
    );
    assert!(t["id"].as_str().unwrap().starts_with('t'));
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["fills"], 1);
    assert_eq!(info["texts"], 1);
    // A weight on AutoCAD's list stays as given, as from an imported file (#255).
    let fine = info["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "Fine")
        .unwrap();
    assert_eq!(fine["weight_mm"], 0.09);
}

#[test]
fn batch_is_one_step_and_all_or_nothing() {
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "add_geometry", "args": { "items": [{ "type": "circle", "center": [0, 0], "radius": 500 }] } },
            { "tool": "add_geometry", "args": { "items": [{ "type": "circle", "center": [0, 0], "radius": 800 }] } }
        ]}),
    );
    assert_eq!(v["results"].as_array().map(Vec::len), Some(2));
    assert_eq!(s.editor.history.undo_depth(), 1);
    let e = err(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "add_geometry", "args": { "items": [{ "type": "line", "from": [0, 0], "to": [10, 10] }] } },
            { "tool": "delete", "args": { "ids": ["e999"] } }
        ]}),
    );
    assert!(e.contains("calls[1]"), "{e}");
    assert_eq!(s.editor.history.undo_depth(), 1);
    let lines = ok(&mut s, "list_entities", json!({ "kind": "line" }));
    assert_eq!(lines["count"], 0);
}

/// #602: an argument a tool doesn't take is refused with where it is and the name likely
/// meant: at the top level, in a list's items and inside a batch. Nothing is made.
#[test]
fn misspelled_arguments_are_refused() {
    let mut s = Session::new();
    let line = json!({ "type": "line", "from": [0, 0], "to": [10, 0] });
    let e = err(
        &mut s,
        "add_geometry",
        json!({ "items": [line], "constructoin": true }),
    );
    assert!(
        e.contains("`constructoin`") && e.contains("did you mean `construction`"),
        "{e}"
    );
    let mut typo = line.clone();
    typo["radius_mm"] = json!(5);
    let e = err(&mut s, "add_geometry", json!({ "items": [line, typo] }));
    assert!(
        e.contains("`items[1].radius_mm`") && e.contains("`radius`"),
        "{e}"
    );
    let e = err(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "add_geometry", "args": { "items": [line] } },
            { "tool": "add_geometry", "args": { "items": [line], "layr": "0" } }
        ]}),
    );
    assert!(
        e.contains("calls[1]") && e.contains("`layr`") && e.contains("`layer`"),
        "{e}"
    );
    let e = err(
        &mut s,
        "batch",
        json!({ "calls": [{ "tool": "drawing_info", "arg": {} }] }),
    );
    assert!(e.contains("`calls[0].arg`") && e.contains("`args`"), "{e}");
    let e = err(&mut s, "run_script", json!({ "scirpt": "" }));
    assert!(e.contains("`scirpt`"), "{e}");
    assert_eq!(s.editor.doc.iter().count(), 0, "nothing was made");
    // Spelled right, the same calls go through.
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [line], "construction": true }),
    );
}

/// #602: every tool's published schema says it takes no arguments it doesn't name.
#[test]
fn schemas_take_no_unnamed_arguments() {
    fn walk(tool: &str, at: &str, v: &Value) {
        if let Some(o) = v.as_object() {
            if o.contains_key("properties") {
                assert!(
                    o.contains_key("additionalProperties"),
                    "{tool}: {at} doesn't say"
                );
            }
            for (k, x) in o {
                walk(tool, &format!("{at}/{k}"), x);
            }
        } else if let Some(a) = v.as_array() {
            for (i, x) in a.iter().enumerate() {
                walk(tool, &format!("{at}/{i}"), x);
            }
        }
    }
    for t in tools() {
        assert_eq!(t.schema["additionalProperties"], json!(false), "{}", t.name);
        walk(t.name, "", &t.schema);
    }
}

/// #596: a batch can't save, so a batch that fails leaves no file behind with what it
/// undid, and the session's file stays as it was. Either order is refused.
#[test]
fn a_batch_cannot_save() {
    let dir = std::env::temp_dir().join(format!("drift-agent-596-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let line = json!({ "tool": "add_geometry", "args": { "items": [{ "type": "line", "from": [0, 0], "to": [10, 10] }] } });
    let save = json!({ "tool": "save_drawing", "args": { "path": "b.drift" } });
    let fail = json!({ "tool": "delete", "args": { "ids": ["e9999"] } });
    for calls in [
        json!([line, save, fail]),
        json!([save, line]),
        json!([line, save]),
    ] {
        let e = err(&mut s, "batch", json!({ "calls": calls }));
        assert!(e.contains("save_drawing"), "{e}");
        assert!(!dir.join("b.drift").exists());
        assert!(s.path.is_none());
        assert_eq!(s.editor.doc.iter().count(), 0, "nothing was changed");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #596: a save through the live link reports the revision it saved, taken when it saved,
/// so Drift marks exactly that as clean, and a later change reads as unsaved.
#[test]
fn a_live_save_reports_the_revision_it_saved() {
    let dir = std::env::temp_dir().join(format!("drift-agent-596l-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = Editor::new(drift_core::Document::new());
    let call = |ed: &mut Editor, tool: &str, args: Value| {
        let doc = LiveDoc {
            editor: ed,
            version: Default::default(),
            path: None,
            meta: Default::default(),
            ctx: eframe::egui::Context::default(),
            new_rules: Default::default(),
        };
        call_live(doc, tool, &args, Some(dir.clone()))
    };
    let line = |to: [f64; 2]| json!({ "items": [{ "type": "line", "from": [0, 0], "to": to }] });
    let (out, _) = call(&mut ed, "add_geometry", line([10.0, 10.0]));
    assert!(!out.is_error, "{}", out.json);
    let (out, change) = call(&mut ed, "save_drawing", json!({ "path": "live.drift" }));
    let Some(LiveChange::Saved { revision, .. }) = change else {
        panic!("saved: {}", out.json);
    };
    assert_eq!(revision, ed.doc.revision());
    let (out, _) = call(&mut ed, "add_geometry", line([20.0, 0.0]));
    assert!(!out.is_error, "{}", out.json);
    assert!(
        ed.doc.revision() > revision,
        "a later change reads as unsaved"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_things_from_a_newer_drift_needs_anyway() {
    let dir = std::env::temp_dir().join(format!("drift-agent-newer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    // A newer Drift's file, with a field this build doesn't know on the point e1.
    let plain = drift_io::save(&drift_core::demo::mounting_plate(), &Default::default());
    let text = plain.replacen(
        r#"{"type":"point","id":"e1","#,
        r#"{"type":"point","id":"e1","weld":"fillet","#,
        1,
    );
    assert_ne!(text, plain);
    let path = dir.join("newer.drift");
    std::fs::write(&path, &text).unwrap();
    ok(&mut s, "open_drawing", json!({ "path": "newer.drift" }));
    // Kept through an edit elsewhere and a save.
    ok(&mut s, "save_drawing", json!({}));
    assert!(std::fs::read_to_string(&path).unwrap().contains("weld"));
    // Deleting the point would lose it: refused, the file untouched.
    ok(&mut s, "delete", json!({ "ids": ["e1"] }));
    let before = std::fs::read_to_string(&path).unwrap();
    let e = err(&mut s, "save_drawing", json!({}));
    assert!(e.contains("newer Drift") && e.contains("anyway"), "{e}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    ok(&mut s, "save_drawing", json!({ "anyway": true }));
    assert!(!std::fs::read_to_string(&path).unwrap().contains("weld"));
    // Nothing more to lose: saved without asking.
    ok(&mut s, "save_drawing", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What something else has written to the drawing's file since is saved over only with
/// `anyway`; another file, and the drawing's own once saved, need nothing.
#[test]
fn saving_over_a_file_changed_elsewhere_needs_anyway() {
    let dir = std::env::temp_dir().join(format!("drift-agent-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    ok(&mut s, "save_drawing", json!({ "path": "plan.drift" }));
    ok(&mut s, "save_drawing", json!({}));
    let path = dir.join("plan.drift");
    std::fs::write(&path, "theirs").unwrap();
    let f = std::fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    for args in [json!({}), json!({ "path": "plan.drift" })] {
        let e = err(&mut s, "save_drawing", args);
        assert!(
            e.contains("Something else has changed") && e.contains("anyway"),
            "{e}"
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs");
    ok(&mut s, "save_drawing", json!({ "path": "other.drift" }));
    ok(&mut s, "open_drawing", json!({ "path": "other.drift" }));
    std::fs::write(dir.join("other.drift"), "theirs").unwrap();
    let f = std::fs::File::options()
        .write(true)
        .open(dir.join("other.drift"))
        .unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    err(&mut s, "save_drawing", json!({}));
    ok(&mut s, "save_drawing", json!({ "anyway": true }));
    ok(&mut s, "save_drawing", json!({}));
    let _ = std::fs::remove_dir_all(&dir);
}

/// #805: a DWG or DXF has the sheets with In exports on as layouts when asked, and only then.
#[cfg(feature = "dwg")]
#[test]
fn an_export_has_the_sheets_as_layouts_when_asked() {
    let dir = std::env::temp_dir().join(format!("drift-agent-layouts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    let e = err(
        &mut s,
        "export",
        json!({ "path": "none.dxf", "sheets": true }),
    );
    assert!(e.contains("In exports"), "{e}");
    for (name, exported) in [("Plan", true), ("Draft", false)] {
        let mut sheet = drift_core::Sheet::new(name);
        sheet.exported = exported;
        s.editor.doc.add_sheet(sheet);
    }
    let layouts = |s: &mut Session, args: Value| {
        ok(s, "export", args);
        let text = std::fs::read_to_string(dir.join("a.dxf")).unwrap();
        let tab = |n: &str| text.lines().any(|l| l == n);
        [tab("Plan"), tab("Draft"), tab("VIEWPORTS")]
    };
    let with = json!({ "path": "a.dxf", "sheets": true });
    assert_eq!(layouts(&mut s, with), [true, false, true]);
    assert_eq!(layouts(&mut s, json!({ "path": "a.dxf" })), [false; 3]);
    for args in [
        json!({ "path": "a.pdf", "sheets": true }),
        json!({ "path": "b.dxf", "format": "dxf-r12", "sheets": true }),
    ] {
        let e = err(&mut s, "export", args);
        assert!(e.contains("sheets is for dwg and dxf"), "{e}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #595: an export never replaces a drawing, never writes a format its name disagrees
/// with, and keeps a backup of a file it didn't make unless told to overwrite it.
#[test]
fn exports_keep_drawings_and_other_files_safe() {
    let dir = std::env::temp_dir().join(format!("drift-agent-595-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    ok(&mut s, "save_drawing", json!({ "path": "house.drift" }));
    let drawing = std::fs::read(dir.join("house.drift")).unwrap();

    // A .drift target, with or without a format: refused, the drawing as it was.
    for args in [
        json!({ "path": "house.drift", "format": "pdf" }),
        json!({ "path": "house.drift" }),
    ] {
        let e = err(&mut s, "export", args);
        assert!(e.contains("drawing"), "{e}");
    }
    assert_eq!(std::fs::read(dir.join("house.drift")).unwrap(), drawing);
    assert!(!dir.join("house.drift.bak").exists());

    // A format its extension disagrees with: refused, nothing written.
    let e = err(
        &mut s,
        "export",
        json!({ "path": "plan.dxf", "format": "pdf" }),
    );
    assert!(e.contains(".dxf") && e.contains("pdf"), "{e}");
    assert!(!dir.join("plan.dxf").exists());
    // dxf-r12 goes with .dxf; no extension gets the format's.
    ok(
        &mut s,
        "export",
        json!({ "path": "r12.dxf", "format": "dxf-r12" }),
    );
    let v = ok(&mut s, "export", json!({ "path": "bare", "format": "svg" }));
    assert!(v["exported"].as_str().unwrap().ends_with("bare.svg"), "{v}");

    // Someone else's file: replaced, with its last version kept beside it.
    std::fs::write(dir.join("client.dxf"), b"the client's plan").unwrap();
    let v = ok(&mut s, "export", json!({ "path": "client.dxf" }));
    assert!(v["backup"].as_str().is_some(), "{v}");
    assert_eq!(
        std::fs::read(dir.join("client.dxf.bak")).unwrap(),
        b"the client's plan"
    );
    // Exported here: written again with no new backup.
    std::fs::remove_file(dir.join("client.dxf.bak")).unwrap();
    let v = ok(&mut s, "export", json!({ "path": "client.dxf" }));
    assert!(v.get("backup").is_none(), "{v}");
    assert!(!dir.join("client.dxf.bak").exists());
    // `overwrite`: replaced outright.
    std::fs::write(dir.join("other.pdf"), b"theirs").unwrap();
    let v = ok(
        &mut s,
        "export",
        json!({ "path": "other.pdf", "overwrite": true }),
    );
    assert!(v.get("backup").is_none(), "{v}");
    assert!(!dir.join("other.pdf.bak").exists());
    assert!(
        std::fs::read(dir.join("other.pdf"))
            .unwrap()
            .starts_with(b"%PDF")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// #599: the AI link reads a DXF with a UTF-8 byte order mark as the same file without.
#[test]
fn a_dxf_with_a_byte_order_mark_imports() {
    let dir = std::env::temp_dir().join(format!("drift-agent-599-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dxf =
        "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n100\n21\n0\n0\nENDSEC\n0\nEOF\n";
    std::fs::write(dir.join("plain.dxf"), dxf).unwrap();
    std::fs::write(dir.join("marked.dxf"), format!("\u{feff}{dxf}")).unwrap();
    let curves = |file: &str, underlay: bool| {
        let mut s = Session::new().with_root(dir.clone());
        let mut args = json!({ "path": file });
        if underlay {
            args["as"] = json!("underlay");
        }
        ok(&mut s, "import_file", args)["curves"].clone()
    };
    for underlay in [false, true] {
        assert_eq!(
            curves("marked.dxf", underlay),
            json!(1),
            "underlay {underlay}"
        );
        assert_eq!(
            curves("marked.dxf", underlay),
            curves("plain.dxf", underlay)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_round_trip_and_stay_in_the_root() {
    let dir = std::env::temp_dir().join(format!("drift-agent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    ok(&mut s, "save_drawing", json!({ "path": "room.drift" }));
    assert!(dir.join("room.drift").exists());
    let e = err(
        &mut s,
        "save_drawing",
        json!({ "path": "../outside.drift" }),
    );
    assert!(e.contains("outside"), "{e}");
    for (file, magic) in [
        ("room.pdf", &b"%PDF"[..]),
        ("room.svg", b"<?xm"),
        ("room.png", b"\x89PNG"),
    ] {
        ok(&mut s, "export", json!({ "path": file }));
        let bytes = std::fs::read(dir.join(file)).unwrap();
        assert!(bytes.starts_with(magic), "{file}");
    }
    ok(&mut s, "export", json!({ "path": "room.dxf" }));
    ok(&mut s, "export", json!({ "path": "room.dwg" }));
    ok(
        &mut s,
        "export",
        json!({ "path": "room-r12.dxf", "format": "dxf-r12" }),
    );
    assert!(
        std::fs::read(dir.join("room.dwg"))
            .unwrap()
            .starts_with(b"AC1032")
    );
    let text = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    assert!(text("room.dxf").contains("AC1032") && text("room-r12.dxf").contains("AC1009"));
    let mut t = Session::new().with_root(dir.clone());
    let info = ok(&mut t, "open_drawing", json!({ "path": "room.drift" }));
    assert_eq!(info["entities"]["line"], 4, "{info}");
    // The SVG we exported comes back in as geometry.
    let imp = ok(
        &mut t,
        "import_file",
        json!({ "path": "room.svg", "scale": "1:1", "offset": [10000, 0] }),
    );
    assert!(imp["curves"].as_u64().unwrap() >= 4, "{imp}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An Illustrator file is exported with the drawing's layers as its layers and at true size,
/// and comes back in the same: layers, lines and the circle a circle.
#[test]
fn an_illustrator_file_goes_out_and_comes_back_with_its_layers() {
    let dir = std::env::temp_dir().join(format!("drift-agent-ai-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Furniture" }], "current": "Furniture" }),
    );
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "circle", "center": [1000, 1000], "radius": 400 }] }),
    );
    ok(&mut s, "export", json!({ "path": "room.ai" }));
    let bytes = std::fs::read(dir.join("room.ai")).unwrap();
    assert!(bytes.starts_with(b"%!PS-Adobe-3.0 \r\n%%Creator: Adobe Illustrator"));
    let art = drift_io::ai::read(&bytes, "room").unwrap();
    assert!(
        art.layers.iter().any(|l| l == "Furniture"),
        "{:?}",
        art.layers
    );
    assert!(art.layers.len() >= 2, "{:?}", art.layers);
    // True size: the circle is 800 mm across on the page.
    let circle = art.paths.iter().find(|p| p.layer == "Furniture").unwrap();
    match drift_io::vector::shapes_of(&circle.subpaths[0])[..] {
        [drift_core::Shape::Circle { radius, .. }] => assert!((radius - 400.0).abs() < 0.01),
        ref other => panic!("{other:?}"),
    }
    // And through the import tool, onto layers of the same names.
    let mut t = Session::new().with_root(dir.clone());
    let imp = ok(&mut t, "import_file", json!({ "path": "room.ai" }));
    assert!(imp["curves"].as_u64().unwrap() >= 5, "{imp}");
    let info = ok(&mut t, "drawing_info", json!({}));
    assert!(info.to_string().contains("Furniture"), "{info}");
    // As an underlay too.
    let under = ok(
        &mut t,
        "import_file",
        json!({ "path": "room.ai", "as": "underlay" }),
    );
    assert!(under["curves"].as_u64().unwrap() >= 5, "{under}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hatch goes into an Illustrator file as one shape filled with its pattern's swatch, and
/// comes back that hatch; or as lines, when asked for.
#[test]
fn a_hatch_is_a_swatch_in_an_illustrator_file_or_lines() {
    let dir = std::env::temp_dir().join(format!("drift-agent-ai-hatch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    let fill = json!({ "at": [1000, 1000], "kind": "hatch", "pattern": "ANSI37", "scale": 20,
        "angle": 15 });
    ok(&mut s, "add_fill", fill);
    ok(&mut s, "export", json!({ "path": "room.ai" }));
    let lines = json!({ "path": "lines.ai", "hatches": "lines" });
    ok(&mut s, "export", lines);
    let text =
        |name: &str| String::from_utf8_lossy(&std::fs::read(dir.join(name)).unwrap()).into_owned();
    assert_eq!(text("room.ai").matches("%AI3_BeginPattern").count(), 1);
    assert!(text("room.ai").contains("(ANSI37) 0 0 1 1 0 0 0 0 0 ["));
    assert_eq!(text("lines.ai").matches("%AI3_BeginPattern").count(), 0);
    assert!(text("lines.ai").matches("S\r\n").count() > 50);

    let mut t = Session::new().with_root(dir.clone());
    ok(&mut t, "import_file", json!({ "path": "room.ai" }));
    let kinds: Vec<_> = t.editor.doc.fills().map(|(_, f)| f.kind.clone()).collect();
    let was = s.editor.doc.fills().next().unwrap().1.kind.clone();
    let (drift_core::FillKind::Hatch(was), [drift_core::FillKind::Hatch(now)]) = (&was, &kinds[..])
    else {
        panic!("{kinds:?}");
    };
    let n = if was.model {
        1.0
    } else {
        s.editor.doc.draft_style().scale
    };
    assert_eq!((&now.pattern, now.angle), (&was.pattern, was.angle));
    assert!((now.scale - was.scale * n).abs() < 1e-3 * now.scale);

    let e = err(
        &mut s,
        "export",
        json!({ "path": "a.svg", "hatches": "lines" }),
    );
    assert!(e.contains("Illustrator"), "{e}");
    let e = err(
        &mut s,
        "export",
        json!({ "path": "a.ai", "hatches": "solid" }),
    );
    assert!(e.contains("patterns or lines"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In an Illustrator file each copy of a block is a group, and so is each group of the drawing
/// (at every place of an array of it), with its fill and under its name. What is loose isn't.
#[test]
fn block_copies_and_groups_are_groups_in_an_illustrator_file() {
    let dir = std::env::temp_dir().join(format!("drift-agent-ai-groups-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let sides = desk(&mut s);
    ok(
        &mut s,
        "add_fill",
        json!({ "at": [50, 25], "kind": "solid", "color": "#ccaa88" }),
    );
    ok(
        &mut s,
        "blocks",
        json!({ "op": "make", "ids": sides, "name": "Desk 100", "base": [0, 0] }),
    );
    let place = |s: &mut Session, at: [i32; 2], angle: i32| {
        let v = ok(
            s,
            "blocks",
            json!({ "op": "place", "block": "Desk 100", "at": at, "angle": angle }),
        );
        str_at(&v, &["copy", "id"]).to_owned()
    };
    place(&mut s, [100, 0], 0);
    place(&mut s, [300, 0], 30);
    // One desk loose again, as a group, in an array of three; and a loose line.
    let copy = place(&mut s, [0, 200], 0);
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "explode", "copies": [copy], "to_group": true }),
    );
    let members = v["groups"][0]["members"].clone();
    let group = v["groups"][0]["id"].as_str().unwrap().to_owned();
    let id = drift_core::GroupId(group.trim_start_matches('g').parse().unwrap());
    s.editor.doc.rename_group(id, "Bench");
    ok(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": members, "count": 3, "by": [150, 0] }),
    );
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, 400], "to": [500, 400] }] }),
    );
    ok(&mut s, "export", json!({ "path": "desks.ai" }));
    let bytes = std::fs::read(dir.join("desks.ai")).unwrap();
    let ai = String::from_utf8(bytes.clone()).unwrap();
    let named = |name: &str| ai.matches(&format!("({name}) ; (AI10_ArtUID)")).count();
    assert_eq!((named("Desk_100"), named("Bench")), (3, 3), "{ai}");
    let groups: Vec<&str> = ai
        .split("\r\nu\r\n")
        .skip(1)
        .filter_map(|g| Some(g.split_once("\r\nU\r\n")?.0))
        .collect();
    assert_eq!(groups.len(), 6);
    for g in &groups {
        // Its fill and its outline are one path, filled and stroked.
        let ends = |op: &str| {
            g.matches(&format!("\r\n{op}\r\n")).count()
                + usize::from(g.ends_with(&format!("\r\n{op}")))
        };
        assert_eq!((ends("b"), ends("f"), ends("s")), (1, 0, 0), "{g}");
    }
    let art = drift_io::ai::read(&bytes, "desks").unwrap();
    // Six desks, each one path with its fill and its stroke, and the line.
    assert_eq!(art.paths.len(), 7);
    let shapes = art
        .paths
        .iter()
        .filter(|p| p.fill.is_some() && p.stroke.is_some());
    assert_eq!(shapes.count(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #245: the export tool's `placement` for a PDF with no sheets: `fit` (the default, as before)
/// fits the drawing to an A3 sheet; `true-scale` prints it at 1 : 1 on a page of its size.
#[test]
fn a_pdf_with_no_sheets_is_placed_as_asked() {
    let dir = std::env::temp_dir().join(format!("drift-agent-245-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 120, "height": 80 }] }),
    );
    let read =
        |f: &str| crate::output::pdf_page_and_longest_line(&std::fs::read(dir.join(f)).unwrap());
    ok(
        &mut s,
        "export",
        json!({ "path": "plate.pdf", "placement": "true-scale" }),
    );
    let (page, longest) = read("plate.pdf");
    assert!(
        (longest - 120.0).abs() < 0.01,
        "the 120 mm side: {longest} mm"
    );
    assert!(
        (page.x - 130.0).abs() < 1.0 && (page.y - 90.0).abs() < 1.0,
        "{page}"
    );
    // Fit, by default or by name: today's A3 sheet, the same file either way.
    ok(&mut s, "export", json!({ "path": "default.pdf" }));
    ok(
        &mut s,
        "export",
        json!({ "path": "fit.pdf", "placement": "fit" }),
    );
    let (page, _) = read("default.pdf");
    assert!(
        (page.x - 420.0).abs() < 0.1 && (page.y - 297.0).abs() < 0.1,
        "A3: {page}"
    );
    let bytes = |f: &str| std::fs::read(dir.join(f)).unwrap();
    assert_eq!(bytes("default.pdf"), bytes("fit.pdf"));
    // A drawing set to 1:50: at 1:1 its dimension text is paper size, as a drawing set to 1:1
    // prints it, not 50 times that.
    let mut text_at = |n: u32| {
        ok(&mut s, "new_drawing", json!({ "scale": n }));
        let made = ok(
            &mut s,
            "add_geometry",
            json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 120, "height": 80 }] }),
        );
        let bottom = str_at(&made["created"][0], &["sides", "bottom"]).to_owned();
        ok(
            &mut s,
            "add_dimensions",
            json!({ "dimensions": [{ "type": "length", "line": bottom, "value": 120 }] }),
        );
        let file = format!("plate{n}.pdf");
        ok(
            &mut s,
            "export",
            json!({ "path": file, "placement": "true-scale" }),
        );
        let pdf = std::fs::read(dir.join(&file)).unwrap();
        let (_, longest) = crate::output::pdf_page_and_longest_line(&pdf);
        assert!((longest - 120.0).abs() < 0.01, "1:{n}: {longest}");
        let art = drift_io::pdf_import::read_artwork(&pdf, 1, "page").unwrap();
        let sizes: Vec<f64> = art.texts.iter().map(|t| t.size).collect();
        assert_eq!(sizes.len(), 1, "the dimension's text: {sizes:?}");
        (sizes[0], s.editor.doc.draft_style().text_height)
    };
    let (at_1, paper) = text_at(1);
    let (at_50, _) = text_at(50);
    assert!(
        (at_50 - at_1).abs() < 0.01,
        "1:50 prints its text as 1:1 does ({at_1} mm), not at {at_50} mm"
    );
    // (The reader gives the font's em, a little more than the style's cap height.)
    assert!(
        at_1 > paper && at_1 < 2.0 * paper,
        "{at_1} mm for {paper} mm text"
    );
    // Only a PDF takes it.
    let e = err(
        &mut s,
        "export",
        json!({ "path": "plate.svg", "placement": "true-scale" }),
    );
    assert!(e.contains("placement is for a PDF"), "{e}");
    let e = err(
        &mut s,
        "export",
        json!({ "path": "x.pdf", "placement": "1:1" }),
    );
    assert!(e.contains("fit or true-scale"), "{e}");
    let e = err(
        &mut s,
        "export",
        json!({ "path": "x.pdf", "placement": "huge" }),
    );
    assert!(e.contains("fit or true-scale"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_drawings_rules_travel_with_it_and_the_assistants_picking_does_not() {
    let dir = std::env::temp_dir().join(format!("drift-agent-rules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    rough_room(&mut s);
    // The assistant picks empty areas, but that isn't the drawing's rule.
    assert!(!s.editor.regions_need_fill());
    assert!(s.editor.doc.rules().regions_need_fill);
    s.editor.change_rules(|r| {
        r.stacked_fills = false;
        r.gap_tolerance = 2.0;
    });
    ok(&mut s, "save_drawing", json!({ "path": "rules.drift" }));
    let text = std::fs::read_to_string(dir.join("rules.drift")).unwrap();
    assert!(!text.contains("pick_filled_only"), "{text}");
    let mut t = Session::new().with_root(dir.clone());
    ok(&mut t, "open_drawing", json!({ "path": "rules.drift" }));
    let rules = t.editor.doc.rules();
    assert!(!rules.stacked_fills && rules.regions_need_fill);
    assert_eq!(rules.gap_tolerance, 2.0);
    assert!(!t.editor.regions_need_fill(), "still picks empty areas");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_drawings_and_older_files_get_the_rules_drift_gives_them() {
    let dir = std::env::temp_dir().join(format!("drift-agent-new-rules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mine = drift_core::DrawingRules {
        regions_by_layer: true,
        gap_tolerance: 1.25,
        ..Default::default()
    };
    let mut s = Session::new().with_root(dir.clone()).with_new_rules(mine);
    ok(&mut s, "new_drawing", json!({}));
    assert_eq!(s.editor.doc.rules(), mine);
    // A file from before drawings kept their rules gets them too, and the notes say so.
    let plate = drift_core::demo::mounting_plate();
    let current = drift_io::save(&plate, &drift_io::Metadata::default());
    let older = current.replace(
        &format!(r#""version": {}"#, drift_io::FORMAT_VERSION),
        r#""version": 38"#,
    );
    assert_ne!(older, current);
    std::fs::write(dir.join("old.drift"), older).unwrap();
    let v = ok(&mut s, "open_drawing", json!({ "path": "old.drift" }));
    assert_eq!(s.editor.doc.rules(), mine);
    assert!(v["notes"].to_string().contains("save to keep them"), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_tool_has_an_object_schema_and_is_dispatched() {
    let mut s = Session::new();
    for t in tools() {
        assert_eq!(t.schema["type"], "object", "{}", t.name);
        let out = s.call(t.name, &json!({ "__probe": true }));
        let msg = out.json["error"].as_str().unwrap_or_default();
        assert!(
            !msg.starts_with("unknown tool"),
            "{} isn't dispatched",
            t.name
        );
    }
}

#[test]
fn a_walled_room_can_be_fully_defined() {
    let mut s = Session::new();
    ok(&mut s, "new_drawing", json!({ "scale": 50 }));
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 4100, "height": 3700 }] }),
    );
    let room = &made["created"][0];
    let bottom = str_at(room, &["sides", "bottom"]).to_owned();
    let left = str_at(room, &["sides", "left"]).to_owned();
    let corner = str_at(room, &["corners", "bottom_left"]).to_owned();
    let off = ok(
        &mut s,
        "offset",
        json!({ "id": bottom, "distance": 200, "side": [-1000, -1000] }),
    );
    assert_eq!(
        off["created"].as_array().map(Vec::len),
        Some(4),
        "the whole outline: {off}"
    );
    ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [
            { "type": "length", "line": bottom, "value": 4200 },
            { "type": "length", "line": left, "value": 3600 }
        ]}),
    );
    ok(
        &mut s,
        "add_relations",
        json!({ "relations": [{ "type": "fix", "point": corner, "at": [0, 0] }] }),
    );
    let a = ok(&mut s, "analyze", json!({}));
    assert_eq!(
        a["fully_defined"], true,
        "the offset holds the walls 200 off: {a}"
    );
    let areas: Vec<f64> = a["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["area_m2"].as_f64().unwrap())
        .collect();
    assert_eq!(areas.len(), 2, "the room and its walls");
    assert!(
        (areas[0] - 15.12).abs() < 1e-6 && (areas[1] - 3.28).abs() < 1e-6,
        "{areas:?}"
    );
    let out = s.call("render", &json!({ "width": 900 }));
    save_png("agent_render_walls.png", out.image.as_deref());
}

#[test]
fn a_batch_after_other_changes_is_its_own_undo_step() {
    // Tools that record several steps inside a batch once made it count them twice: undoing
    // the batch took the change before it too, and a failing batch undid it.
    let mut s = Session::new();
    rough_room(&mut s);
    let made = ok(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "add_geometry", "args": { "items": [{ "type": "line", "from": [0, 5000], "to": [3000, 5000] }] } },
            { "tool": "add_dimensions", "args": { "dimensions": [{ "type": "length", "line": "e11", "value": "3 m" }] } }
        ]}),
    );
    assert_eq!(made["sketch"]["undo_steps"], 2, "{made}");
    let before = s.editor.doc.clone();
    err(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "add_dimensions", "args": { "dimensions": [{ "type": "length", "line": "e5", "value": "3.6 m" }] } },
            { "tool": "delete", "args": { "ids": ["e999"] } }
        ]}),
    );
    assert_eq!(
        s.editor.doc, before,
        "a failed batch leaves the earlier steps alone"
    );
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.history.undo_depth(), 1, "the room is still there");
    assert!(!s.editor.doc.is_empty());
}

#[test]
fn split_returns_both_pieces() {
    let mut s = Session::new();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, 0], "to": [1000, 0] }] }),
    );
    let v = ok(
        &mut s,
        "trim_extend_split",
        json!({ "id": "e3", "at": [400, 0], "mode": "split" }),
    );
    // The second piece is the new line (not the point at the cut).
    let rest = v["pieces"][1].as_str().expect("two pieces").to_owned();
    let lines = ok(&mut s, "list_entities", json!({ "ids": [rest] }));
    assert_eq!(lines["entities"][0]["kind"], "line", "{v} {lines}");
    assert_eq!(lines["entities"][0]["from"], json!([400.0, 0.0]), "{lines}");
    assert!(v["point"].is_string(), "{v}");
}

#[test]
fn a_curve_ending_on_an_arc_closes_an_area() {
    // The lower half of a circle, its diameter, and a Bézier from the arc's end back onto
    // its interior at (60, -80): the lock between them and the half disc are both areas,
    // without splitting the arc by hand (#100).
    let mut s = Session::new();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "arc", "center": [0, 0], "start": [-100, 0], "end": [100, 0] },
            { "type": "line", "from": [-100, 0], "to": [100, 0] },
            { "type": "bezier", "from": [100, 0], "c1": [160, -20], "c2": [150, -70], "to": [60, -80] },
        ] }),
    );
    let lock = ok(&mut s, "measure", json!({ "inside": [120, -40] }));
    let area = lock["area_mm2"].as_f64().expect("area");
    assert!((area - 2715.9).abs() < 0.1, "{lock}");
    let disc = ok(&mut s, "measure", json!({ "inside": [0, -50] }));
    let area = disc["area_mm2"].as_f64().expect("area");
    assert!((area - 15707.96).abs() < 0.01, "{disc}");
}

#[test]
fn add_fill_in_a_filled_area_says_it_restyled_the_fill() {
    let mut s = Session::new();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 100, "height": 50 }] }),
    );
    let first = ok(&mut s, "add_fill", json!({ "at": [10, 10] }));
    assert_eq!(first.get("restyled"), None, "{first}");
    let again = ok(
        &mut s,
        "add_fill",
        json!({ "at": [90, 40], "kind": "solid", "color": "#336699" }),
    );
    assert_eq!(again["id"], first["id"], "{again}");
    assert_eq!(again["restyled"], true, "{again}");
    assert!(again["note"].is_string(), "{again}");
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["fills"], 1);
}

#[test]
fn a_line_drawn_across_a_fill_is_reported() {
    let mut s = Session::new();
    ok(
        &mut s,
        "add_geometry",
        // Lines running past the corners: an area fill, not a shape (#202).
        json!({ "items": [
            { "type": "line", "from": [-5, 0], "to": [105, 0] },
            { "type": "line", "from": [-5, 50], "to": [105, 50] },
            { "type": "line", "from": [0, -5], "to": [0, 55] },
            { "type": "line", "from": [100, -5], "to": [100, 55] },
        ] }),
    );
    let fill = ok(&mut s, "add_fill", json!({ "at": [10, 10] }));
    let v = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [40, -10], "to": [40, 60] }] }),
    );
    let fills = v["fills"].as_array().expect("fill changes");
    assert_eq!(fills.len(), 1, "{v}");
    assert_eq!(fills[0]["id"], fill["id"], "{v}");
    assert_eq!(fills[0]["change"], "divided", "{v}");
    assert_eq!(fills[0]["areas"], 2, "{v}");
    // A step that changes no fill says nothing about fills.
    let v = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "point", "at": [500, 500] }] }),
    );
    assert!(v.get("fills").is_none(), "{v}");
}

#[test]
fn underlays_are_drawn_at_the_scale_given_whatever_the_format() {
    let dir = std::env::temp_dir().join(format!("drift-agent-scale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A 50 mm line on a 100 mm page, and a DXF in millimetres with a 100 mm line.
    std::fs::write(
        dir.join("plan.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm"
 viewBox="0 0 100 100"><path d="M10 50 L60 50" stroke="black" fill="none"/></svg>"#,
    )
    .unwrap();
    let dxf = [
        "0",
        "SECTION",
        "2",
        "HEADER",
        "9",
        "$INSUNITS",
        "70",
        "4",
        "0",
        "ENDSEC",
        "0",
        "SECTION",
        "2",
        "ENTITIES",
        "0",
        "LINE",
        "8",
        "0",
        "10",
        "0",
        "20",
        "0",
        "11",
        "100",
        "21",
        "0",
        "0",
        "ENDSEC",
        "0",
        "EOF",
    ]
    .join("\n");
    std::fs::write(dir.join("plan.dxf"), dxf).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let underlay_width = |s: &Session, id: &str| {
        let (_, u) = s
            .editor
            .doc
            .underlays()
            .find(|(i, _)| i.to_string() == id)
            .expect("the underlay");
        (u.scale, u.bounds().size().x)
    };
    for (file, scale, n, width) in [
        ("plan.svg", json!("1:50"), 50.0, 2500.0),
        ("plan.dxf", json!("1:50"), 50.0, 5000.0),
        ("plan.dxf", json!(20), 20.0, 2000.0),
    ] {
        let got = ok(
            &mut s,
            "import_file",
            json!({ "path": file, "as": "underlay", "scale": scale }),
        );
        let id = str_at(&got, &["underlay"]).to_owned();
        let (got_n, w) = underlay_width(&s, &id);
        assert!(
            (w - width).abs() < 1e-6 && (got_n - n).abs() < 1e-9,
            "{file} at {scale}: scale {got_n}, {w} wide"
        );
    }
    // As geometry, a DXF drawn at 1 : 50 comes in 50 times larger.
    let got = ok(
        &mut s,
        "import_file",
        json!({ "path": "plan.dxf", "scale": "1:50" }),
    );
    assert_eq!(got["curves"], 1, "{got}");
    let long = s
        .editor
        .doc
        .iter()
        .filter_map(|(id, _)| match s.editor.doc.shape(id) {
            Some(drift_core::Shape::Line { a, b }) => Some(a.distance(b)),
            _ => None,
        })
        .fold(0.0, f64::max);
    assert!((long - 5000.0).abs() < 1e-6, "{long}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trimming_against_given_curves_only() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "line", "from": [0, 0], "to": [40, 0] },
            { "type": "line", "from": [10, -5], "to": [10, 5] },
            { "type": "line", "from": [20, -5], "to": [20, 5] },
        ] }),
    );
    let ids: Vec<String> = made["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| str_at(c, &["id"]).to_owned())
        .collect();
    // Cut by the second upright only: the bar loses all of its first 20 mm.
    ok(
        &mut s,
        "trim_extend_split",
        json!({ "id": ids[0], "at": [15, 0], "against": [ids[2]] }),
    );
    let bar = ok(&mut s, "list_entities", json!({ "ids": [ids[0]] }));
    assert_eq!(bar["entities"][0]["from"], json!([20.0, 0.0]), "{bar}");
    assert!(
        err(
            &mut s,
            "trim_extend_split",
            json!({ "id": ids[1], "at": [10, 3], "against": [] })
        )
        .contains("against")
    );
}

#[test]
fn a_union_by_trimming_is_one_call_and_one_step() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "rectangle", "corner": [0, 0], "width": 60, "height": 40 },
            { "type": "circle", "center": [60, 20], "radius": 12 },
        ] }),
    );
    let right = str_at(&made["created"][0], &["sides", "right"]).to_owned();
    let circle = str_at(&made["created"][1], &["id"]).to_owned();
    let regions = |s: &mut Session| {
        ok(s, "analyze", json!({}))["regions"]
            .as_array()
            .map(Vec::len)
    };
    assert_eq!(regions(&mut s), Some(3));
    let v = ok(
        &mut s,
        "trim_extend_split",
        json!({ "id": right, "remove": "inside", "by": [circle], "and_remove": "inside" }),
    );
    assert_eq!(v["trimmed"], 2, "{v}");
    assert_eq!(regions(&mut s), Some(1), "one outline: {v}");
    ok(&mut s, "undo", json!({}));
    assert_eq!(regions(&mut s), Some(3), "one step");
    // A side of the rectangle stands for all of it, but a lone line bounds nothing.
    let line = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [-10, -10], "to": [80, -10] }] }),
    );
    let line = str_at(&line["created"][0], &["id"]).to_owned();
    let e = err(
        &mut s,
        "trim_extend_split",
        json!({ "id": circle, "remove": "inside", "by": [line] }),
    );
    assert!(e.contains("closed"), "{e}");
}

/// A tool that panics part way through an edit: the session survives, the edit is undone,
/// and the undo history is as it was (#216).
#[test]
fn a_panicking_tool_is_undone_and_reported() {
    let mut s = Session::new();
    rough_room(&mut s);
    let before = s.editor.doc.clone();
    let revision = s.editor.doc.revision();
    let e = err(&mut s, "__panic", json!({}));
    assert!(e.contains("bug in Drift"), "{e}");
    assert!(!s.editor.doc.in_transaction());
    assert_eq!(s.editor.doc.iter().count(), before.iter().count());
    assert!(s.editor.doc.revision() >= revision);
    // The room is still one undo step away.
    ok(&mut s, "undo", json!({}));
    assert!(s.editor.doc.is_empty());
    ok(&mut s, "redo", json!({}));
    assert_eq!(s.editor.doc.iter().count(), before.iter().count());
}

/// #238 over the AI link: a fully defined plate whose width follows a variable, with a point
/// at the middle of its bottom side, filleted at two corners in one call.
#[test]
fn a_fillet_keeps_the_plate_parametric_over_the_link() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "run_script",
        json!({ "script": "let S = 40 mm\nrect plate about 100 x 50 at 0,0 fixed\n\
            dim plate.sw to plate.se = S + 60 mm\ndim plate.west = 50\n\
            point m at 50,0\nmidpoint m of plate.south" }),
    );
    let name = |n: &str| str_at(&made, &["names", n]).to_owned();
    let (se, ne, m) = (name("plate.se"), name("plate.ne"), name("m"));
    let before = ok(&mut s, "list_constraints", json!({}));
    let ids = |v: &Value| -> Vec<String> {
        v["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let undo_steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "fillet_chamfer",
        json!({ "corner": [se, ne], "radius": 8 }),
    );
    assert_eq!(v["created"].as_array().map(Vec::len), Some(2), "{v}");
    assert_eq!(v["sketch"]["dof"], 0, "{v}");
    assert_eq!(s.editor.history.recorded(), undo_steps + 1, "one undo step");
    // Every constraint there was is still there: the width on the kept corner, the
    // midpoint from corner to corner.
    let after = ok(&mut s, "list_constraints", json!({}));
    let kept = ids(&after);
    for id in ids(&before) {
        assert!(kept.contains(&id), "{id} went: {after}");
    }
    let types: Vec<&str> = after["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert!(
        types.contains(&"corner") && types.contains(&"midpoint_of"),
        "{after}"
    );
    // The plate follows S.
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "S", "value": "50 mm" }] }),
    );
    let at = |s: &Session, id: &str| {
        let id = drift_core::EntityId(id[1..].parse().unwrap());
        s.editor.doc.point(id).unwrap()
    };
    assert!(at(&s, &se).distance(glam::DVec2::new(110.0, 0.0)) < 1e-6);
    assert!((at(&s, &m).x - 55.0).abs() < 1e-6);
    // A list with a corner that isn't one changes nothing.
    let count = s.editor.doc.len();
    let e = err(
        &mut s,
        "fillet_chamfer",
        json!({ "corner": [name("plate.nw"), se], "chamfer": 2 }),
    );
    assert!(e.contains(&se), "{e}");
    assert_eq!(s.editor.doc.len(), count);
}

/// What an edit takes off comes back as its `notice`.
#[test]
fn a_relation_a_trim_takes_off_is_reported() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "run_script",
        json!({ "script": "line a from 0,0 to 30,0\nline b from 0,10 to 30,10\n\
            line c from 10,-5 to 10,15\nequal a b" }),
    );
    let a = str_at(&made, &["names", "a"]).to_owned();
    let v = ok(
        &mut s,
        "trim_extend_split",
        json!({ "id": a, "at": [5, 0] }),
    );
    let notice = v["notice"].as_str().unwrap_or_default();
    assert!(notice.contains("Equal"), "{v}");
}

/// A 100 × 50 rectangle with its lower-left corner at the origin; its four sides.
fn desk(s: &mut Session) -> Vec<String> {
    let made = ok(
        s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 100, "height": 50 }] }),
    );
    ["bottom", "right", "top", "left"]
        .iter()
        .map(|side| str_at(&made["created"][0], &["sides", side]).to_owned())
        .collect()
}

/// The desk as a block called Desk with its base point at the origin: (block, copy).
fn desk_block(s: &mut Session) -> (String, String) {
    let sides = desk(s);
    let v = ok(
        s,
        "blocks",
        json!({ "op": "make", "ids": sides, "name": "Desk", "base": [0, 0] }),
    );
    (
        str_at(&v, &["block"]).to_owned(),
        str_at(&v, &["copy", "id"]).to_owned(),
    )
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap_or_else(|| panic!("not a list: {v}"))
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

/// #231: curves become a named block with a base point, in one undo step.
#[test]
fn blocks_make_turns_curves_into_a_named_block_and_a_copy() {
    let mut s = Session::new();
    let sides = desk(&mut s);
    let steps = s.editor.history.undo_depth();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "make", "ids": sides, "name": "Desk", "base": [0, 0] }),
    );
    assert_eq!(v["name"], "Desk", "{v}");
    assert_eq!(v["curves"], 4, "{v}");
    assert_eq!(numbers(&v["copy"]["at"]), [0.0, 0.0], "{v}");
    assert_eq!(numbers(&v["copy"]["bounds"]), [0.0, 0.0, 100.0, 50.0]);
    // The curves went into the block: one copy stands where they were.
    assert_eq!(s.editor.doc.iter().count(), 0);
    assert_eq!(s.editor.history.undo_depth(), steps + 1);
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["blocks"][0]["name"], "Desk", "{info}");
    assert_eq!(info["blocks"][0]["id"], v["block"]);
    assert_eq!(info["blocks"][0]["copies"], 1);
    assert_eq!(info["block_copies"], 1);
    assert_eq!(info["undo"], "Assistant: make block");
    // A name that is taken fails, and changes nothing.
    let more = desk(&mut s);
    let before = s.editor.doc.clone();
    let steps = s.editor.history.undo_depth();
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "make", "ids": more, "name": "Desk" }),
    );
    assert!(e.contains("already a block called Desk"), "{e}");
    assert!(e.contains("nothing was changed"), "{e}");
    assert_eq!(s.editor.doc, before);
    assert_eq!(s.editor.history.undo_depth(), steps);
    // Undo (the second desk, then the block) brings the first desk's lines back.
    ok(&mut s, "undo", json!({ "steps": 2 }));
    assert_eq!(s.editor.doc.blocks().count(), 0);
    assert_eq!(s.editor.doc.instances().count(), 0);
    let lines = ok(&mut s, "list_entities", json!({ "kind": "line" }));
    assert_eq!(lines["count"], 4, "{lines}");
}

/// #231: a copy is placed by its base point, turned, mirrored and scaled, in one undo step.
#[test]
fn blocks_place_puts_a_copy_turned_mirrored_and_scaled() {
    let mut s = Session::new();
    let (block, _) = desk_block(&mut s);
    let steps = s.editor.history.undo_depth();
    // By id: turned a quarter and twice the size.
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [1000, 0], "angle": 90, "scale": 2 }),
    );
    let copy = &v["copy"];
    assert_eq!(copy["block"], block, "{v}");
    assert_eq!(copy["angle"], 90.0);
    assert_eq!(copy["scale"], 2.0);
    assert_eq!(copy["mirror"], false);
    assert_eq!(numbers(&copy["bounds"]), [900.0, 0.0, 1000.0, 200.0], "{v}");
    assert_eq!(s.editor.history.undo_depth(), steps + 1, "one step");
    // By name, on a layer: mirrored left to right, then turned.
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Furniture" }] }),
    );
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": "Desk", "at": [2000, 0], "angle": 90, "mirror": true,
                "scale": 2, "layer": "Furniture" }),
    );
    assert_eq!(v["copy"]["mirror"], true, "{v}");
    assert_eq!(
        numbers(&v["copy"]["bounds"]),
        [1900.0, -200.0, 2000.0, 0.0],
        "{v}"
    );
    assert!(str_at(&v, &["copy", "layer"]).contains("Furniture"), "{v}");
    assert_eq!(s.editor.doc.instances().count(), 3);
    // Undo takes the whole copy away (placing and sizing it were one step).
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.doc.instances().count(), 2);
    // Bad calls change nothing.
    let before = s.editor.doc.clone();
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": "Chair", "at": [0, 0] }),
    );
    assert!(e.contains("no block"), "{e}");
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": "Desk", "at": [0, 0], "scale": 0 }),
    );
    assert!(e.contains("`scale` must be positive"), "{e}");
    // In a batch, a copy placed before a call that fails is not kept.
    let e = err(
        &mut s,
        "batch",
        json!({ "calls": [
            { "tool": "blocks", "args": { "op": "place", "block": "Desk", "at": [5000, 0] } },
            { "tool": "blocks", "args": { "op": "place", "block": "Chair", "at": [0, 0] } }
        ]}),
    );
    assert!(e.contains("calls[1]"), "{e}");
    assert_eq!(s.editor.doc, before);
}

/// #231: blocks show in drawing_info, their copies in list_entities.
#[test]
fn blocks_and_their_copies_are_listed() {
    let mut s = Session::new();
    let (block, first) = desk_block(&mut s);
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Furniture" }] }),
    );
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": "Desk", "at": [1000, 0], "layer": "Furniture" }),
    );
    let second = str_at(&v, &["copy", "id"]).to_owned();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, 500], "to": [300, 500] }] }),
    );
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(
        info["blocks"],
        json!([{ "id": block, "name": "Desk", "curves": 4, "fills": 0, "copies": 2 }]),
        "{info}"
    );
    let all = ok(&mut s, "list_entities", json!({}));
    assert_eq!(all["count"], 1, "the line: {all}");
    assert_eq!(all["block_copy_count"], 2, "{all}");
    let copy = &all["block_copies"][1];
    assert_eq!(copy["id"], second, "{all}");
    assert_eq!(copy["block"], block);
    assert_eq!(copy["name"], "Desk");
    assert_eq!(numbers(&copy["at"]), [1000.0, 0.0]);
    assert_eq!(numbers(&copy["bounds"]), [1000.0, 0.0, 1100.0, 50.0]);
    // They follow the layer and the region, and stay out of a list of curves.
    let on = ok(&mut s, "list_entities", json!({ "layer": "Furniture" }));
    assert_eq!(on["block_copy_count"], 1, "{on}");
    assert_eq!(on["block_copies"][0]["id"], second);
    let within = ok(
        &mut s,
        "list_entities",
        json!({ "within": [-10, -10, 200, 100] }),
    );
    assert_eq!(within["block_copy_count"], 1, "{within}");
    assert_eq!(within["block_copies"][0]["id"], first);
    let lines = ok(&mut s, "list_entities", json!({ "kind": "line" }));
    assert!(lines.get("block_copies").is_none(), "{lines}");
    let only = ok(&mut s, "list_entities", json!({ "kind": "block_copy" }));
    assert_eq!(only["count"], 0, "{only}");
    assert_eq!(only["block_copy_count"], 2);
    // A copy is deleted by its id, in one step.
    ok(&mut s, "delete", json!({ "ids": [second] }));
    assert_eq!(s.editor.doc.instances().count(), 1);
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.doc.instances().count(), 2);
}

/// #231: a copy explodes into plain curves where it stood, in one undo step.
#[test]
fn blocks_explode_turns_a_copy_back_into_curves() {
    let mut s = Session::new();
    let (block, first) = desk_block(&mut s);
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [1000, 0], "angle": 90, "scale": 2 }),
    );
    let second = str_at(&v, &["copy", "id"]).to_owned();
    let steps = s.editor.history.undo_depth();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "explode", "copies": [second] }),
    );
    let created = v["created"].as_array().expect("created").clone();
    assert_eq!(created.len(), 4, "{v}");
    assert_eq!(s.editor.history.undo_depth(), steps + 1);
    // The other copy and the block are still there.
    assert_eq!(s.editor.doc.instances().count(), 1);
    assert_eq!(s.editor.doc.blocks().count(), 1);
    // The curves are where the copy was, turned and scaled.
    let listed = ok(&mut s, "list_entities", json!({ "ids": created }));
    assert_eq!(listed["count"], 4, "{listed}");
    let curves: Vec<_> = created
        .iter()
        .map(|id| args::entity(&s.editor.doc, id).unwrap())
        .collect();
    let b = s.editor.bounds_of(&curves).expect("bounds");
    assert!((b.min - drift_core::DVec2::new(900.0, 0.0)).length() < 1e-9);
    assert!((b.max - drift_core::DVec2::new(1000.0, 200.0)).length() < 1e-9);
    // An id that names no copy fails and changes nothing.
    let before = s.editor.doc.clone();
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "explode", "copies": [first, "i999"] }),
    );
    assert!(e.contains("i999 does not exist"), "{e}");
    assert_eq!(s.editor.doc, before);
    // Undo puts the copy back.
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.doc.instances().count(), 2);
    assert_eq!(s.editor.doc.iter().count(), 0);
}

/// #231: a copy becomes a group named after its block, and a group becomes a block.
#[test]
fn a_block_copy_becomes_a_group_and_a_group_a_block() {
    let mut s = Session::new();
    let (_, copy) = desk_block(&mut s);
    let steps = s.editor.history.undo_depth();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "explode", "copies": [copy], "to_group": true }),
    );
    assert_eq!(s.editor.history.undo_depth(), steps + 1);
    let group = v["groups"][0]["id"].as_str().expect("a group").to_owned();
    assert_eq!(v["groups"][0]["name"], "Desk", "{v}");
    assert_eq!(
        v["groups"][0]["members"].as_array().map(Vec::len),
        Some(4),
        "{v}"
    );
    assert_eq!(s.editor.doc.instances().count(), 0);
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(
        info["groups"],
        json!([{ "id": group, "name": "Desk", "members": 4 }]),
        "{info}"
    );
    let lines = ok(&mut s, "list_entities", json!({ "kind": "line" }));
    assert_eq!(lines["entities"][0]["group"], group, "{lines}");
    // The group back into a block: the block Desk is still there, so it takes a free name.
    let steps = s.editor.history.undo_depth();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "from_group", "group": group }),
    );
    assert_eq!(v["name"], "Desk 2", "{v}");
    assert_eq!(v["curves"], 4);
    assert_eq!(
        numbers(&v["copy"]["bounds"]),
        [0.0, 0.0, 100.0, 50.0],
        "{v}"
    );
    assert_eq!(s.editor.history.undo_depth(), steps + 1);
    assert_eq!(s.editor.doc.groups().count(), 0);
    assert_eq!(s.editor.doc.iter().count(), 0);
    // A group that is gone fails and changes nothing.
    let before = s.editor.doc.clone();
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "from_group", "group": group }),
    );
    assert!(e.contains("no group"), "{e}");
    assert_eq!(s.editor.doc, before);
    // Undo: the group and its lines are back.
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.doc.groups().count(), 1);
    assert_eq!(s.editor.doc.instances().count(), 0);
}

/// #231, on the drawing open in Drift: a block made through the link is one step in Drift's
/// own history with its copy picked, and nothing is done to blocks while the user is
/// editing one in place.
#[test]
fn blocks_work_over_the_link_and_wait_for_a_block_edit() {
    let mut ed = Editor::new(drift_core::Document::new());
    let live = |ed: &mut Editor, tool: &str, args: Value| {
        let doc = LiveDoc {
            editor: ed,
            version: Default::default(),
            path: None,
            meta: Default::default(),
            ctx: eframe::egui::Context::default(),
            new_rules: Default::default(),
        };
        call_live(doc, tool, &args, None).0
    };
    let made = live(
        &mut ed,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 100, "height": 50 }] }),
    );
    assert!(!made.is_error, "{}", made.json);
    let sides: Vec<&str> = ["bottom", "right", "top", "left"]
        .iter()
        .map(|side| str_at(&made.json["created"][0], &["sides", side]))
        .collect();
    let steps = ed.history.undo_depth();
    let out = live(
        &mut ed,
        "blocks",
        json!({ "op": "make", "ids": sides, "name": "Desk" }),
    );
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(ed.history.undo_depth(), steps + 1);
    assert_eq!(ed.history.undo_label(), Some("Assistant: make block"));
    let copy = *ed.selected_instances.first().expect("the copy is picked");
    assert_eq!(out.json["copy"]["id"], copy.to_string());
    // The user opens the block to edit it in place: the assistant's block calls wait.
    ed.edit_block(copy);
    let before = ed.doc.clone();
    for args in [
        json!({ "op": "place", "block": "Desk", "at": [500, 0] }),
        json!({ "op": "explode", "copies": [copy.to_string()] }),
    ] {
        let out = live(&mut ed, "blocks", args);
        assert!(out.is_error, "{}", out.json);
        let e = out.json["error"].as_str().unwrap_or_default();
        assert!(e.contains("being edited in place"), "{e}");
    }
    assert_eq!(ed.doc, before);
    assert!(ed.block_edit.is_some(), "the edit goes on");
}

fn eid_of(id: &str) -> drift_core::EntityId {
    drift_core::EntityId(id[1..].parse().expect("an entity id"))
}

fn eids(v: &Value) -> Vec<drift_core::EntityId> {
    v.as_array()
        .unwrap_or_else(|| panic!("no list in {v}"))
        .iter()
        .map(|id| eid_of(id.as_str().expect("an id")))
        .collect()
}

/// #476: two rectangles one script draws side by side, sharing two corners, are two
/// figures: Tab on a side of either picks that rectangle's four sides.
#[test]
fn rectangles_a_script_draws_sharing_corners_chain_apart() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "run_script",
        json!({ "script": "rect a about 100 x 50 at 0,0\nrect b about 100 x 50 at 100,0" }),
    );
    let sides = |r: &str| -> std::collections::BTreeSet<drift_core::EntityId> {
        ["south", "east", "north", "west"]
            .iter()
            .map(|k| eid_of(str_at(&made, &["names", &format!("{r}.{k}")])))
            .collect()
    };
    let (a, b) = (sides("a"), sides("b"));
    assert_eq!(
        eid_of(str_at(&made, &["names", "a.se"])),
        eid_of(str_at(&made, &["names", "b.sw"])),
        "the corners are shared: {made}"
    );
    for r in [&a, &b] {
        for side in r {
            assert_eq!(&s.editor.chain_of(*side), r, "{made}");
        }
    }
}

/// #476: one `add_geometry` call with two closed polylines sharing a corner makes each
/// its own figure.
#[test]
fn closed_polylines_one_call_draws_sharing_a_corner_are_separate_figures() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "polyline", "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true },
            { "type": "polyline", "points": [[10, 10], [20, 10], [20, 20], [10, 20]], "closed": true }
        ]}),
    );
    let (p, q) = (
        eids(&made["created"][0]["lines"]),
        eids(&made["created"][1]["lines"]),
    );
    let doc = &s.editor.doc;
    let figure = |lines: &[drift_core::EntityId]| {
        let f = doc.figure_of(lines[0]);
        assert!(f.is_some());
        assert!(lines.iter().all(|l| doc.figure_of(*l) == f), "{made}");
        f
    };
    assert_ne!(figure(&p), figure(&q), "{made}");
    assert_eq!(s.editor.chain_of(p[0]), p.iter().copied().collect());
    assert_eq!(s.editor.chain_of(q[0]), q.iter().copied().collect());
}

/// #476: a polyline, open or closed, is one figure; one a script starts on an open end of
/// an existing path joins that path, as drawing on from a path's end does. One started
/// on a closed shape's corner stays apart.
#[test]
fn a_polyline_is_one_figure_and_continues_a_path_from_its_open_end() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "polyline", "points": [[0, 0], [10, 0], [10, 10]] },
            { "type": "polyline", "points": [[50, 0], [60, 0], [60, 10]], "closed": true }
        ]}),
    );
    let (open, closed) = (
        eids(&made["created"][0]["lines"]),
        eids(&made["created"][1]["lines"]),
    );
    {
        let doc = &s.editor.doc;
        for lines in [&open, &closed] {
            let f = doc.figure_of(lines[0]);
            assert!(f.is_some());
            assert!(lines.iter().all(|l| doc.figure_of(*l) == f), "{made}");
        }
        assert_ne!(doc.figure_of(open[0]), doc.figure_of(closed[0]));
    }
    let more = ok(
        &mut s,
        "run_script",
        json!({ "script": "polyline on (10,10) (0,10) (0,5)\npolyline off (60,10) (70,10)" }),
    );
    let names = |n: &str| -> Vec<drift_core::EntityId> {
        (1..)
            .map_while(|k| more["names"].get(format!("{n}[{k}]")))
            .map(|v| eid_of(v.as_str().unwrap()))
            .collect()
    };
    let (on, off) = (names("on"), names("off"));
    assert_eq!(on.len(), 2, "{more}");
    assert_eq!(off.len(), 1, "{more}");
    let doc = &s.editor.doc;
    let path = doc.figure_of(open[0]);
    assert!(on.iter().all(|l| doc.figure_of(*l) == path), "{more}");
    assert_ne!(doc.figure_of(off[0]), doc.figure_of(closed[0]), "{more}");
    let whole: std::collections::BTreeSet<_> = open.iter().chain(&on).copied().collect();
    assert_eq!(s.editor.chain_of(open[0]), whole);
    assert_eq!(
        s.editor.chain_of(closed[0]),
        closed.iter().copied().collect()
    );
}

/// #476 review: items of one call that continue each other from open ends are one figure,
/// as the faces and end caps of a wall a script draws are.
#[test]
fn items_of_one_call_that_continue_a_path_are_one_figure() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "line", "from": [0, 0], "to": [10, 0] },
            { "type": "line", "from": [10, 0], "to": [10, 10] },
            { "type": "line", "from": [10, 10], "to": [0, 0] }
        ]}),
    );
    let lines: std::collections::BTreeSet<_> = (0..3)
        .map(|i| eid_of(str_at(&made["created"][i], &["id"])))
        .collect();
    for l in &lines {
        assert_eq!(&s.editor.chain_of(*l), &lines, "{made}");
    }
    let wall = ok(
        &mut s,
        "run_script",
        json!({ "script": "wall w from 100,0 to 1100,0 thick 200 centre" }),
    );
    let (left, right) = (
        eid_of(str_at(&wall, &["names", "w.left"])),
        eid_of(str_at(&wall, &["names", "w.right"])),
    );
    let chain = s.editor.chain_of(left);
    assert!(chain.contains(&right), "{wall}");
    assert_eq!(chain.len(), 4, "faces and caps: {wall}");
}

#[test]
fn finishes_with_curves_are_hatched_at_real_size() {
    let mut s = Session::new();
    // Three 600 mm panels, the last with a round hole.
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "rectangle", "corner": [0, 0], "width": 600, "height": 600 },
            { "type": "rectangle", "corner": [700, 0], "width": 600, "height": 600 },
            { "type": "rectangle", "corner": [1400, 0], "width": 600, "height": 600 },
            { "type": "circle", "center": [1700, 300], "radius": 150 }
        ] }),
    );
    for (x, pattern) in [(300, "PENNY"), (1000, "FISHSCALE"), (1500, "SOFTSQUARE")] {
        ok(
            &mut s,
            "add_fill",
            json!({ "at": [x, 100], "kind": "hatch", "pattern": pattern }),
        );
    }
    // Real size: a model pattern, whatever the drawing scale.
    let doc = &s.editor.doc;
    let hatches: Vec<_> = doc
        .fills()
        .filter_map(|(_, f)| match &f.kind {
            drift_core::FillKind::Hatch(h) => Some(h.clone()),
            drift_core::FillKind::Solid | drift_core::FillKind::Paper => None,
        })
        .collect();
    assert_eq!(hatches.len(), 3);
    assert!(hatches.iter().all(|h| h.model), "{hatches:?}");
    let out = s.call("render", &json!({ "width": 1600 }));
    assert!(!out.is_error, "{}", out.json);
    save_png("agent_render_curved_finishes.png", out.image.as_deref());
    // The pennies are round: ink on a round (9.525 mm from a centre, at 45 degrees), none at
    // its centre.
    let img = tiny_skia::Pixmap::decode_png(&out.image.expect("an image")).expect("decodes");
    let mpp = out.json["mm_per_pixel"].as_f64().unwrap();
    let r = &out.json["region"];
    let inked = |x: f64, y: f64| {
        let px = ((x - r[0].as_f64().unwrap()) / mpp) as u32;
        let py = ((r[3].as_f64().unwrap() - y) / mpp) as u32;
        // (A pixel either side: the line is thin.)
        (px.saturating_sub(1)..=px + 1).any(|i| {
            (py.saturating_sub(1)..=py + 1).any(|j| img.pixel(i, j).is_some_and(|p| p.red() < 200))
        })
    };
    let center = (20.6375 * 10.0, 17.872599 * 10.0 * 2.0);
    let on = 9.525 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(inked(center.0 + on, center.1 + on));
    assert!(!inked(center.0, center.1));
}

/// A sheet of panels to look at, one for each built-in pattern of a section, each scaled so
/// about `repeats` of its rows fit (the picture checks the shapes, not the sizes).
fn pattern_sheet(file: &str, section: &str, skip: usize, repeats: f64) {
    const PANEL: f64 = 1000.0;
    const COLUMNS: usize = 6;
    let mut s = Session::new();
    let patterns: Vec<_> = drift_draft::builtin()
        .iter()
        .filter(|p| p.section() == section)
        .skip(skip)
        .take(18)
        .collect();
    let corner = |i: usize| {
        let (column, row) = ((i % COLUMNS) as f64, (i / COLUMNS) as f64);
        (column * PANEL * 1.2, -row * PANEL * 1.3)
    };
    let items: Vec<Value> = (0..patterns.len())
        .map(|i| {
            let (x, y) = corner(i);
            json!({ "type": "rectangle", "corner": [x, y], "width": PANEL, "height": PANEL })
        })
        .collect();
    ok(&mut s, "add_geometry", json!({ "items": items }));
    for (i, p) in patterns.iter().enumerate() {
        let (x, y) = corner(i);
        ok(
            &mut s,
            "add_text",
            json!({ "text": p.name, "at": [x, y + PANEL + 40.0], "height": 90 }),
        );
    }
    // The picture's scale (4 pixels to a millimetre of its page), before the hatches go in.
    let look = json!({ "width": 2000, "relations": false, "labels": "none", "points": false, "dof_colors": false });
    let view = ok(&mut s, "render", look.clone())["mm_per_pixel"]
        .as_f64()
        .unwrap()
        * 4.0;
    for (i, p) in patterns.iter().enumerate() {
        let (x, y) = corner(i);
        // (A pattern sized for paper is drawn at the picture's scale.)
        let paper = if p.model { 1.0 } else { view };
        let scale = PANEL / (repeats * p.min_spacing() * paper);
        let f = ok(
            &mut s,
            "add_fill",
            json!({ "at": [x + 500.0, y + 500.0], "kind": "hatch", "pattern": p.name, "scale": scale }),
        );
        assert!(f["area_mm2"].as_f64().is_some(), "{}: {f}", p.name);
    }
    let out = s.call("render", &look);
    assert!(!out.is_error, "{}", out.json);
    save_png(file, out.image.as_deref());
}

#[test]
fn every_built_in_pattern_hatches_a_panel() {
    pattern_sheet("patterns_ansi.png", "ANSI", 0, 14.0);
    pattern_sheet("patterns_iso.png", "ISO", 0, 14.0);
    pattern_sheet("patterns_materials.png", "Materials", 0, 14.0);
    pattern_sheet("patterns_finishes_1.png", "Finishes", 0, 8.0);
    pattern_sheet("patterns_finishes_2.png", "Finishes", 18, 8.0);
    pattern_sheet("patterns_finishes_3.png", "Finishes", 36, 8.0);
    pattern_sheet("patterns_site.png", "Site", 0, 10.0);
    pattern_sheet("patterns_decorative.png", "Decorative", 0, 12.0);
}

/// #243: a `distance` between two parallel lines is the gap between them, as the
/// Dimension tool makes it; lines at an angle are told to use `angle`.
#[test]
fn smoke_distance_between_parallel_lines() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "line", "from": [0, 0], "to": [100, 0] },
            { "type": "line", "from": [0, 30], "to": [100, 30] },
            { "type": "line", "from": [0, 60], "to": [100, 110] }
        ]}),
    );
    let id = |i: usize| str_at(&made["created"][i], &["id"]).to_owned();
    let (bottom, top, slant) = (id(0), id(1), id(2));
    let v = ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "distance", "a": bottom, "b": top, "value": 40 }] }),
    );
    assert_eq!(v["added"].as_array().map(Vec::len), Some(1), "{v}");
    // Both lines stay level (their auto relations), so the gap is the difference in y.
    let ys: Vec<f64> = s
        .editor
        .doc
        .iter()
        .filter_map(|(id, _)| match s.editor.doc.shape(id) {
            Some(drift_core::Shape::Line { a, b }) if (a.y - b.y).abs() < 1e-9 => Some(a.y),
            _ => None,
        })
        .collect();
    assert_eq!(ys.len(), 2, "{ys:?}");
    assert!(((ys[0] - ys[1]).abs() - 40.0).abs() < 1e-6, "{ys:?}");
    let e = err(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "distance", "a": bottom, "b": slant, "value": 10 }] }),
    );
    assert!(e.contains("angle"), "{e}");
}

/// #589: the distance between two walls' faces is held by the first face itself, and setting
/// it moves a wall to give that clear width.
#[test]
fn a_distance_between_wall_faces_drives_the_clear_width() {
    let mut s = Session::new();
    let ed = &mut s.editor;
    ed.doc.begin();
    let layer = ed.doc.current_layer();
    let walls = [0.0, 3300.0].map(|x| {
        let a = ed.doc.add_point(drift_core::DVec2::new(x, 0.0));
        let b = ed.doc.add_point(drift_core::DVec2::new(x, 4000.0));
        let line = ed.doc.add_line(a, b).unwrap();
        let centre = ed.doc.add_path(drift_core::Path {
            curves: vec![line],
            closed: false,
        });
        let wall = drift_core::Wall::new(centre.unwrap(), 100.0, layer);
        ed.doc.add_wall(wall).unwrap()
    });
    assert!(ed.commit("Walls"));
    // The faces toward each other, at x = 50 and x = 3250.
    let face = |s: &Session, k: usize| {
        let doc = &s.editor.doc;
        let made = doc.wall(walls[k]).unwrap().made.curves.values().copied();
        let mut upright: Vec<(f64, drift_core::EntityId)> = made
            .filter_map(|id| match doc.shape(id)? {
                drift_core::Shape::Line { a, b } if (a.x - b.x).abs() < 1e-6 => Some((a.x, id)),
                _ => None,
            })
            .collect();
        upright.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(upright.len(), 2);
        upright[1 - k]
    };
    let ((x0, first), (x1, second)) = (face(&s, 0), face(&s, 1));
    assert!((x1 - x0 - 3200.0).abs() < 1e-6, "{x0} {x1}");
    ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{
            "type": "distance", "a": first.to_string(), "b": second.to_string(), "value": 3000
        }] }),
    );
    let held = s.editor.doc.constraints().any(|(_, c)| {
        matches!(*c, drift_core::Constraint::PointLineDistance { point, line, .. }
            if (point, line) == (first, second))
    });
    assert!(held, "from the face itself");
    // (Met to the solver's bar, a billionth of the drawing's size: 4 m here.)
    let gap = face(&s, 1).0 - face(&s, 0).0;
    assert!((gap - 3000.0).abs() < drift_solver::BAR * 4000.0, "{gap}");
}

/// Blocks to files and back (#775): `blocks` save_file and insert_file.
#[test]
fn a_block_is_saved_to_a_file_and_inserted_from_it() {
    let dir = std::env::temp_dir().join(format!("drift-agent-775-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": "600 mm" }] }),
    );
    let script = "rect r W x 400 at 0,0\nblock top of r";
    ok(&mut s, "run_script", json!({ "script": script }));
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "save_file", "block": "top", "path": "top" }),
    );
    assert!(str_at(&v, &["saved"]).ends_with("top.drift"), "{v}");
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "save_file", "block": "top", "path": "top.dxf" }),
    );
    assert!(
        str_at(&v, &["note"]).contains("only the block's shape"),
        "{v}"
    );
    // Over a drawing that is there: it is kept.
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "save_file", "block": "top", "path": "top.drift" }),
    );
    assert!(str_at(&v, &["backup"]).ends_with("top.drift.bak"), "{v}");
    for (path, why) in [
        ("../top.drift", "outside the folder"),
        ("top.pdf", ".drift, .dwg or .dxf"),
    ] {
        let e = err(
            &mut s,
            "blocks",
            json!({ "op": "save_file", "block": "top", "path": path }),
        );
        assert!(e.contains(why), "{e}");
    }
    // Never over the drawing itself.
    ok(&mut s, "save_drawing", json!({ "path": "plan.drift" }));
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "save_file", "block": "top", "path": "plan.drift" }),
    );
    assert!(e.contains("is open"), "{e}");

    let mut other = Session::new().with_root(dir.clone());
    let v = ok(
        &mut other,
        "blocks",
        json!({ "op": "insert_file", "path": "top.drift" }),
    );
    assert_eq!(v["name"], "top", "{v}");
    assert_eq!(v["parametric"], true, "{v}");
    assert_eq!(v["variables"]["W"], "600 mm", "{v}");
    assert_eq!(other.editor.history.undo_depth(), 1);
    ok(
        &mut other,
        "blocks",
        json!({ "op": "place", "block": v["block"], "at": [0, 0], "values": { "W": 900 } }),
    );
    // The drawing it came from, whole, and the block in it by name.
    let v = ok(
        &mut other,
        "blocks",
        json!({ "op": "insert_file", "path": "plan.drift" }),
    );
    assert_eq!(v["name"], "plan", "{v}");
    assert_eq!(v["whole_drawing"], true, "{v}");
    assert_eq!(v["blocks_in_it"], json!(["top"]), "{v}");
    let v = ok(
        &mut other,
        "blocks",
        json!({ "op": "insert_file", "path": "plan.drift", "name": "top" }),
    );
    assert_eq!(v["name"], "top", "the one it has already: {v}");
    let e = err(
        &mut other,
        "blocks",
        json!({ "op": "insert_file", "path": "plan.drift", "name": "leg" }),
    );
    assert!(e.contains("it has: "), "{e}");

    // In a batch that fails, no file is written; in one that succeeds, it is.
    let save = json!({ "tool": "blocks", "args": { "op": "save_file", "block": "top", "path": "late.drift" } });
    let bad = json!({ "tool": "delete", "args": { "ids": ["e9999"] } });
    err(&mut s, "batch", json!({ "calls": [save, bad] }));
    assert!(!dir.join("late.drift").exists());
    ok(&mut s, "batch", json!({ "calls": [save] }));
    assert!(dir.join("late.drift").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drawing with a wall from (0, 0) to (1000, 0) and, joined to its end, a line up to
/// (1000, 500), as an older build saved it. Also the wall's end.
fn tied_drawing() -> (drift_core::Document, drift_core::EntityId) {
    let mut doc = drift_core::Document::default();
    let [a, b, c] = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0)]
        .map(|(x, y)| doc.add_point(drift_core::DVec2::new(x, y)));
    let line = doc.add_line(a, b).unwrap();
    let centre = doc.add_path(drift_core::Path {
        curves: vec![line],
        closed: false,
    });
    let wall = drift_core::Wall::new(centre.unwrap(), 100.0, doc.current_layer());
    doc.add_wall(wall).unwrap();
    doc.add_line(b, c).unwrap();
    (doc, b)
}

/// #313: a line drawn from a wall's end, by place or by the point's id, has a point of its
/// own there, and the reply names that one.
#[test]
fn a_line_from_a_walls_end_reports_its_own_point() {
    let (doc, end) = tied_drawing();
    for from in [json!([1000, 0]), json!(end.to_string())] {
        let mut s = Session::new();
        s.editor = drift_edit::editor::Editor::new(doc.clone());
        let v = ok(
            &mut s,
            "add_geometry",
            json!({ "join": false, "items": [{ "type": "line", "from": from, "to": [1500, 300] }] }),
        );
        let made = &v["created"][0];
        assert_ne!(made["a"], json!(end.to_string()), "{v}");
        let line = super::args::entity(&s.editor.doc, &made["id"]).unwrap();
        let ends = s.editor.doc.get(line).unwrap().kind.ends().unwrap();
        assert_eq!(made["a"], json!(ends[0].to_string()), "{v}");
    }
}

/// #313: a dimension with a value between a wall and the sketch is refused with the reason;
/// without one it is a reference.
#[test]
fn a_valued_dimension_from_a_wall_to_the_sketch_says_why_not() {
    let (doc, end) = tied_drawing();
    let mut s = Session::new();
    s.editor = drift_edit::editor::Editor::new(doc);
    let v = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [2200, 0], "to": [2200, 900] }] }),
    );
    let dim = |value: serde_json::Value| {
        json!({ "dimensions": [{
            "type": "distance", "a": end.to_string(), "b": v["created"][0]["a"], "value": value
        }] })
    };
    let e = err(&mut s, "add_dimensions", dim(json!(1500)));
    assert!(e.contains("Walls and openings relate only"), "{e}");
    assert!(!e.contains("make it driving"), "{e}");
    ok(&mut s, "add_dimensions", dim(serde_json::Value::Null));
}

/// #313: opening a drawing whose ties are cut says so in the reply.
#[test]
fn open_drawing_tells_what_was_cut() {
    let dir = std::env::temp_dir().join(format!("drift-agent-ties-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = drift_io::save(&tied_drawing().0, &drift_io::Metadata::default());
    std::fs::write(dir.join("old.drift"), text).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(&mut s, "open_drawing", json!({ "path": "old.drift" }));
    assert!(
        v["notes"].to_string().contains("1 shared point split"),
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sample floor plans drawn by script, rendered to look at (target/tmp/plan_*.png).
#[test]
fn script_floor_plans_render() {
    for (name, units, script) in [
        ("cottage", "mm", include_str!("script/plans/cottage.txt")),
        ("office", "mm", include_str!("script/plans/office.txt")),
        (
            "apartment",
            "ft-in",
            include_str!("script/plans/apartment.txt"),
        ),
    ] {
        let mut s = Session::new();
        ok(&mut s, "new_drawing", json!({ "units": units }));
        let out = s.call("run_script", &json!({ "script": script }));
        assert!(!out.is_error, "{name}: {}", out.json["error"]);
        println!(
            "{name}: {} {} {}",
            out.json["sketch"], out.json["notes"], out.json["warnings"]
        );
        let out = s.call("render", &json!({ "width": 1600, "labels": "none", "relations": false, "dimensions": false, "dof_colors": false, "points": false }));
        assert!(!out.is_error, "{}", out.json);
        save_png(&format!("plan_{name}.png"), out.image.as_deref());
        let out = s.call("render", &json!({ "width": 1600, "labels": "none", "relations": false, "dof_colors": false, "points": false }));
        assert!(!out.is_error, "{}", out.json);
        save_png(&format!("plan_{name}_dims.png"), out.image.as_deref());
    }
}

/// The wall tools by themselves: walls, openings, their changes and deletion.
#[test]
fn walls_and_openings_by_their_tools() {
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "add_walls",
        json!({ "walls": [
            { "points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true, "thickness": 200, "side": "right" },
            { "points": [[2000, 0], [2000, 3000]], "thickness": "100 mm" }
        ] }),
    );
    assert_eq!(v["walls"][0]["id"], "w1");
    assert_eq!(v["relations_added"], 5, "{v}");
    let v = ok(
        &mut s,
        "add_openings",
        json!({ "openings": [
            { "kind": "door", "wall": "w2", "width": 800, "at": { "from": "end", "offset": 300 } },
            { "kind": "window", "wall": "w1", "segment": 1, "width": 1200, "family": "window.fixed" }
        ] }),
    );
    assert_eq!(
        v["openings"][0]["jambs"].as_array().unwrap().len(),
        2,
        "{v}"
    );
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["walls"].as_array().unwrap().len(), 2, "{info}");
    assert_eq!(info["openings"][0]["wall"], "w2");
    ok(
        &mut s,
        "set_walls",
        json!({ "ids": ["w1", "w2"], "thickness": 150, "fill": { "kind": "none" } }),
    );
    assert!(
        s.editor
            .doc
            .walls()
            .all(|(_, w)| w.thickness == 150.0 && w.poche.is_none())
    );
    // How high they are, by a formula too; null leaves one to the drawing's.
    let v2 = ok(
        &mut s,
        "add_openings",
        json!({ "openings": [{ "kind": "window", "wall": "w1", "segment": 3, "width": 900, "sill": "900 mm" }] }),
    );
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "H", "value": "2700 mm" }] }),
    );
    ok(
        &mut s,
        "set_walls",
        json!({ "ids": ["w1", "w2"], "height": "H - 100 mm" }),
    );
    ok(
        &mut s,
        "set_walls",
        json!({ "ids": ["w2"], "height": null }),
    );
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["walls"][0]["height_mm"], 2600.0, "{info}");
    assert!(info["walls"][1].get("height_mm").is_none(), "{info}");
    assert_eq!(info["openings"][2]["sill_mm"], 900.0, "{info}");
    let low = json!({ "ids": ["w1"], "height": 0 });
    assert!(err(&mut s, "set_walls", low).contains("more than 0"));
    ok(
        &mut s,
        "delete",
        json!({ "ids": [v2["openings"][0]["id"]] }),
    );
    let door = v["openings"][0]["id"].clone();
    ok(&mut s, "delete", json!({ "ids": [door] }));
    assert_eq!(s.editor.doc.openings().count(), 1);
    ok(&mut s, "delete", json!({ "ids": ["w1"] }));
    assert_eq!(
        (
            s.editor.doc.walls().count(),
            s.editor.doc.openings().count()
        ),
        (1, 0)
    );
    let before = s.editor.doc.clone();
    for (tool, args, why) in [
        (
            "add_walls",
            json!({ "walls": [{ "points": [[0, 0], [0, 0]], "thickness": 100 }] }),
            "same place",
        ),
        (
            "add_walls",
            json!({ "walls": [{ "points": [[0, 0], [9, 0]], "thickness": 0 }] }),
            "more than 0",
        ),
        (
            "add_walls",
            json!({ "walls": [{ "points": [[0, 0], [900, 0]], "thickness": 10 }, { "points": [] , "thickness": 10 }] }),
            "walls[1]",
        ),
        (
            "add_openings",
            json!({ "openings": [{ "kind": "door", "wall": "w9", "width": 800 }] }),
            "w9",
        ),
        (
            "add_openings",
            json!({ "openings": [{ "kind": "door", "wall": "w2", "segment": 4, "width": 800 }] }),
            "no segment 4",
        ),
        (
            "add_openings",
            json!({ "openings": [{ "kind": "door", "wall": "w2", "width": 9000 }] }),
            "doesn't fit",
        ),
        ("set_walls", json!({ "ids": ["w2"] }), "thickness"),
    ] {
        let e = err(&mut s, tool, args);
        assert!(e.contains(why), "{tool}: {e}");
        assert_eq!(s.editor.doc, before, "{tool} changed something");
    }
}

/// The library is listed by search, in the drawing's sizes, and placed by its names.
#[test]
fn the_library_is_listed_and_placed_from() {
    let mut s = Session::new();
    let all = ok(&mut s, "library", json!({}));
    let names = |v: &Value| -> Vec<String> {
        let families = v["families"].as_array().unwrap().iter();
        families
            .flat_map(|f| f["sizes"].as_array().unwrap().clone())
            .map(|z| z["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let everything = names(&all);
    assert!(everything.len() > 100, "{}", everything.len());
    assert!(
        !everything
            .iter()
            .any(|n| n.starts_with("Door") || n.starts_with("Window"))
    );
    assert!(everything.contains(&"Bed – 160 × 200 cm".to_owned()));
    assert!(!everything.contains(&"Bed – Queen".to_owned()), "a US size");
    let bath = ok(&mut s, "library", json!({ "search": "bath" }));
    let wc = &bath["families"][0];
    assert_eq!(
        (&wc["family"], &wc["stands"]),
        (&json!("Toilet"), &json!("against a wall"))
    );
    // A cabinet says what it takes to be another size, and its size without its open door.
    let base = ok(
        &mut s,
        "library",
        json!({ "search": "base cabinet single" }),
    );
    let base = &base["families"][0]["sizes"][0];
    assert_eq!(base["name"], "Base Cabinet – Single Door");
    assert_eq!(base["size_mm"], json!([609.6, 647.7]));
    assert_eq!(base["values"][0], json!({ "name": "Width", "is": "24 in" }));
    assert_eq!(base["values"][3], json!({ "name": "Open", "is": true }));
    let none = ok(&mut s, "library", json!({ "search": "spaceship" }));
    assert!(none["note"].is_string());
    assert_eq!(s.editor.history.undo_depth(), 0, "looking changes nothing");

    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "library": "Toilet", "at": [0, 0] }),
    );
    assert_eq!(v["library"], "Toilet – Elongated");
    assert!(v.get("warnings").is_none(), "{v}");
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "library": "Vanity 24", "at": [100, 0] }),
    );
    assert!(
        v["warnings"][0].as_str().unwrap().contains("overlaps i"),
        "{v}"
    );
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "place", "library": "sink", "at": [0, 0] }),
    );
    assert!(e.contains("several things"), "{e}");
    let e = err(&mut s, "blocks", json!({ "op": "place", "at": [0, 0] }));
    assert!(e.contains("`library`"), "{e}");
}

/// A picture shows a dimension's label where the drawing has it, whatever the picture's
/// size and the drawing's scale.
#[test]
fn a_render_has_labels_where_they_are() {
    for n in [1, 50] {
        let mut s = Session::new();
        ok(&mut s, "new_drawing", json!({ "scale": n }));
        let made = ok(
            &mut s,
            "add_geometry",
            json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 9000, "height": 6000 }] }),
        );
        let bottom = str_at(&made["created"][0], &["sides", "bottom"]).to_owned();
        ok(
            &mut s,
            "add_dimensions",
            json!({ "dimensions": [{ "type": "length", "line": bottom, "driven": true, "label_offset": [0, -1000] }] }),
        );
        let painter = s.painter();
        for picture in [20.0, 51.0, 130.0] {
            let own = f64::from(n);
            let d = crate::output::view_drawing(
                &mut s.editor,
                &s.patterns,
                &painter,
                drift_core::DVec2::new(4500.0, 3000.0),
                picture,
                super::render::sized_for(own, picture),
                drift_core::DVec2::splat(1000.0),
                true,
            );
            // The dimension line, 1 m below the rectangle.
            let want = 500.0 - 4000.0 / picture;
            let line = d.items.iter().any(|i| match &i.prim {
                drift_draft::page::Prim::Line(p, q) if i.layer == "ANNOTATIONS" => {
                    (p.y - want).abs() < 0.5 && (q.y - want).abs() < 0.5 && (p.x - q.x).abs() > 5.0
                }
                _ => false,
            });
            assert!(line, "1:{n} in a picture at 1:{picture}");
        }
    }
}

/// A dimension can be hidden and shown; hidden, it still drives.
#[test]
fn a_dimension_can_be_hidden() {
    let mut s = Session::new();
    let made = rough_room(&mut s);
    let bottom = str_at(&made["created"][0], &["sides", "bottom"]).to_owned();
    let v = ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "length", "line": bottom, "value": 3600, "hidden": true }] }),
    );
    let c = v["added"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["added"][0]["hidden"], true, "{v}");
    let r = drift_core::AnnotationRef::Dimension(drift_core::ConstraintId(c[1..].parse().unwrap()));
    assert!(!s.editor.doc.shown(r).canvas && !s.editor.doc.shown(r).sheets);
    ok(&mut s, "set_dimension", json!({ "id": c, "value": 4000 }));
    let m = ok(&mut s, "measure", json!({ "a": bottom }));
    assert!(
        (m["length"]["mm"].as_f64().unwrap() - 4000.0).abs() < 1e-6,
        "{m}"
    );
    assert!(!s.editor.doc.shown(r).canvas, "a new value doesn't show it");
    let v = ok(&mut s, "set_dimension", json!({ "id": c, "hidden": false }));
    assert!(v["dimension"].get("hidden").is_none(), "{v}");
    assert!(s.editor.doc.shown(r).is_default());
}

/// One whose label was never placed stays where it is too, as the picture closes in on it.
#[test]
fn a_render_has_unplaced_labels_where_they_are() {
    let mut s = Session::new();
    ok(&mut s, "new_drawing", json!({ "scale": 50 }));
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "circle", "center": [0, 0], "radius": 1000 }] }),
    );
    let circle = str_at(&made["created"][0], &["id"]).to_owned();
    ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [{ "type": "radius", "curve": circle, "driven": true }] }),
    );
    let painter = s.painter();
    // How far from the centre the label is, in the model: the middle of the paper behind it. (Not
    // how far its leader goes: that stops at the text, and all of a short one can be under it, as
    // on Windows, whose font has taller lines.)
    let mut reach = |picture: f64| {
        let d = crate::output::view_drawing(
            &mut s.editor,
            &s.patterns,
            &painter,
            drift_core::DVec2::ZERO,
            picture,
            super::render::sized_for(50.0, picture),
            drift_core::DVec2::splat(2000.0),
            true,
        );
        let middle = drift_core::DVec2::splat(1000.0);
        d.items
            .iter()
            .filter(|i| i.layer == "ANNOTATIONS")
            .filter_map(|i| match &i.prim {
                drift_draft::page::Prim::Fill {
                    rings, mask: true, ..
                } => {
                    let ring = &rings[0];
                    let at = ring.iter().copied().sum::<drift_core::DVec2>() / ring.len() as f64;
                    Some((at - middle).length() * picture)
                }
                _ => None,
            })
            .fold(0.0, f64::max)
    };
    let whole = reach(50.0);
    assert!(whole > 1000.0, "{whole}");
    for picture in [5.0, 10.0, 20.0] {
        let near = reach(picture);
        assert!(
            (near - 1000.0) > 0.5 * (whole - 1000.0),
            "1:{picture}: {near}, not {whole}"
        );
    }
}

/// Deleting a layer takes the walls, openings and underlays on it to the first layer, as it
/// does all else, so the drawing opens again; and a file saved by a build that left them
/// behind opens too, and says what it did.
#[test]
fn a_layer_deleted_from_under_walls_leaves_a_drawing_that_opens() {
    use drift_core::LayerId;
    let mut s = Session::new();
    let out = s.call(
        "run_script",
        &json!({ "script": "layer Walls\nlayer Doors\non Walls\n\
            room den 5 m x 4 m at 0,0 walls 200 fixed\ndoor d 900 in den.east centred" }),
    );
    assert!(!out.is_error, "{}", out.json);
    let named = |s: &Session, n: &str| {
        let mut layers = s.editor.doc.layers();
        layers.find(|(_, l)| l.name == n).map(|(id, _)| id)
    };
    let doors = named(&s, "Doors").unwrap();
    let (id, mut door) = {
        let (id, o) = s.editor.doc.openings().next().unwrap();
        (id, o.clone())
    };
    door.layer = Some(doors);
    let mut picture = drift_core::Underlay::new("p", "p.png", Vec::new());
    picture.layer = Some(doors);
    s.editor.doc.begin();
    s.editor.doc.set_opening(id, door).unwrap();
    s.editor.doc.add_underlay(picture);
    s.editor.commit("Set up");
    let before = s.editor.doc.clone();
    ok(&mut s, "layers", json!({ "delete": ["Doors", "Walls"] }));
    let on_first = |doc: &drift_core::Document| {
        doc.walls().all(|(_, w)| w.layer == LayerId::DEFAULT)
            && doc
                .openings()
                .all(|(_, o)| o.layer == Some(LayerId::DEFAULT))
            && doc.iter().all(|(_, e)| e.layer == LayerId::DEFAULT)
            && doc.fills().all(|(_, f)| f.layer == LayerId::DEFAULT)
    };
    let doc = &s.editor.doc;
    assert!(on_first(doc));
    assert!(
        doc.underlays()
            .all(|(_, u)| u.layer == Some(LayerId::DEFAULT))
    );
    let text = drift_io::save(doc, &drift_io::Metadata::default());
    let (read, _, notes) = drift_io::load_with_notes(&text).unwrap();
    assert!(on_first(&read) && notes.is_empty(), "{notes:?}");
    assert_eq!((read.walls().count(), read.openings().count()), (1, 1));

    // As such a build saved it: the walls and openings still name the layers that are gone,
    // and so does the walls' fill once walls were made again.
    let mut file: Value = serde_json::from_str(&text).unwrap();
    let lists = [
        ("walls", "l98"),
        ("openings", "l99"),
        ("fills", "l98"),
        ("underlays", "l99"),
    ];
    for (list, layer) in lists {
        file[list][0]["layer"] = json!(layer);
    }
    for newer in [false, true] {
        if newer {
            // With something a newer build wrote, which is kept word for word on saving.
            file["wall_types"] = json!({ "brick": { "width": 215.0 } });
        }
        let (mut read, meta, notes) = drift_io::load_with_notes(&file.to_string()).unwrap();
        assert!(on_first(&read));
        assert!(
            read.underlays()
                .all(|(_, u)| u.layer == Some(LayerId::DEFAULT))
        );
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("1 wall, 1 opening, 1 fill, 1 underlay"),
            "{notes:?}"
        );
        // A new layer isn't one of those, and the repair is saved.
        read.begin();
        let new = read.add_layer(drift_core::Layer::new("Furniture"));
        read.commit("Layer");
        assert!(new.0 > 99, "{new}");
        let saved = drift_io::save(&read, &meta);
        assert_eq!(saved.contains("wall_types"), newer);
        assert!(!saved.contains("l98") && !saved.contains("l99"));
        let (again, _, notes) = drift_io::load_with_notes(&saved).unwrap();
        assert!(on_first(&again) && notes.is_empty(), "{notes:?}");
    }

    // What no build left so is still refused, and so is what isn't a layer.
    for (list, layer) in [("entities", "l98"), ("walls", "Walls"), ("fills", "f1")] {
        let mut file: Value = serde_json::from_str(&text).unwrap();
        file[list][0]["layer"] = json!(layer);
        assert!(drift_io::load(&file.to_string()).is_err(), "{list} {layer}");
    }

    // One undo step back.
    s.editor.undo();
    assert_eq!(s.editor.doc.walls().next(), before.walls().next());
    assert_eq!(s.editor.doc.openings().next(), before.openings().next());
    assert_eq!(s.editor.doc.underlays().next(), before.underlays().next());
}

/// The render tool sizes dimensions for the drawing's scale, within what can be read, and
/// makes no room for one that is hidden.
#[test]
fn the_render_tool_goes_by_the_drawings_scale() {
    let picture = |scale: u32, hidden: bool, region: Value| {
        let mut s = Session::new();
        ok(&mut s, "new_drawing", json!({ "scale": scale }));
        let made = ok(
            &mut s,
            "add_geometry",
            json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 9000, "height": 6000 }] }),
        );
        let bottom = str_at(&made["created"][0], &["sides", "bottom"]).to_owned();
        ok(
            &mut s,
            "add_dimensions",
            json!({ "dimensions": [{ "type": "length", "line": bottom, "driven": true,
                "label_offset": [0, -9000], "hidden": hidden }] }),
        );
        let args = json!({ "width": 800, "labels": "none", "relations": false, "region": region });
        let out = s.call("render", &args);
        assert!(!out.is_error, "{}", out.json);
        (out.json, out.image.unwrap())
    };
    // About 1:100 in the picture: 1:100 and 1:200 are as they are, those far off are held to
    // what can be read and what leaves the drawing to be seen.
    let region = json!([-5000, -11000, 14000, 8000]);
    let at = |scale| picture(scale, false, region.clone()).1;
    assert_ne!(at(100), at(200));
    assert_eq!(at(1), at(2));
    assert_eq!(at(5000), at(10000));
    assert_ne!(at(1), at(5000));
    // The label, 9 m below, is what makes the picture tall.
    let shown = picture(100, false, Value::Null).0;
    let hidden = picture(100, true, Value::Null).0;
    assert_ne!(shown["region"], hidden["region"], "{shown} {hidden}");
}

/// A reference dimension that has come to measure 0 says so, not the last length it kept.
#[test]
fn a_reference_reads_what_it_measures() {
    use drift_core::{Constraint, DVec2};
    let mut s = Session::new();
    let ed = &mut s.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(DVec2::ZERO);
    let b = ed.doc.add_point(DVec2::new(100.0, 30.0));
    ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Line"));
    let value = 0.0;
    let c = Constraint::VerticalDistance { a, b, value };
    ed.add_driven_dimension(c, None).unwrap();
    ed.doc.begin();
    ed.doc.set_point(b, DVec2::new(100.0, 0.0)).unwrap();
    assert!(ed.commit("Move"));
    let v = ok(&mut s, "list_constraints", json!({}));
    let dimension = &v["constraints"][0];
    assert_eq!(dimension["driven"], true, "{v}");
    assert_eq!(dimension["value"].as_f64(), Some(0.0), "{v}");
}

/// #874: some of an array's copies aren't deleted or moved by themselves, and it is said;
/// all of them are, and the array moves with its source.
#[test]
fn an_arrays_copies_are_not_changed_alone() {
    let mut s = Session::default();
    let ed = &mut s.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(drift_core::DVec2::new(0.0, 0.0));
    let b = ed.doc.add_point(drift_core::DVec2::new(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let layout = drift_core::ArrayLayout::Circular {
        center: [50.0.into(), 0.0.into()],
        count: 3.0.into(),
        angle: 360.0.into(),
    };
    let draft = ed.array_draft(&[line], &[], layout, Default::default());
    let id = ed.make_array(draft).unwrap();
    let copies: Vec<String> = (ed.array_pick_set(id).iter())
        .map(|c| c.to_string())
        .collect();
    let before = s.editor.doc.clone();
    let one = json!({ "ids": [copies[0]] });
    assert!(err(&mut s, "delete", one).contains("follow their source"));
    let moved = json!({ "op": "move", "ids": copies, "by": [5, 0] });
    assert!(err(&mut s, "transform", moved).contains("follow their source"));
    assert!(s.editor.doc == before);
    let mut all = copies.clone();
    all.push(line.to_string());
    ok(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": all, "by": [5, 0] }),
    );
    let center = match &s.editor.doc.array(id).unwrap().layout {
        drift_core::ArrayLayout::Circular { center, .. } => center[0].value,
        l => panic!("{l:?}"),
    };
    assert_eq!(center, 55.0);
    // With something else, that goes, and the copies are said to stay.
    let ed = &mut s.editor;
    ed.doc.begin();
    let c = ed.doc.add_point(drift_core::DVec2::new(0.0, 90.0));
    let d = ed.doc.add_point(drift_core::DVec2::new(10.0, 90.0));
    let other = ed.doc.add_line(c, d).unwrap().to_string();
    ed.commit("Line");
    let mixed = json!({ "op": "move", "ids": [other, copies[0]], "by": [0, 5] });
    let out = ok(&mut s, "transform", mixed);
    assert_eq!(
        (&out["ids"], &out["left"]),
        (&json!([other]), &json!([copies[0]]))
    );
    // A source goes with its copies, however many are named.
    let ids = json!({ "ids": [line.to_string(), copies[0]] });
    ok(&mut s, "delete", ids);
    assert!(!s.editor.doc.has_arrays());
    s.editor.undo();
    ok(&mut s, "delete", json!({ "ids": copies }));
    assert!(!s.editor.doc.has_arrays());
}

/// #874: an array scales whole when the ids given are its source and its copies, whatever is
/// picked in the app; its source alone leaves its spacing.
#[test]
fn an_array_scales_by_the_ids_given() {
    let mut s = Session::default();
    let ed = &mut s.editor;
    ed.doc.begin();
    let a = ed.doc.add_point(drift_core::DVec2::new(0.0, 0.0));
    let b = ed.doc.add_point(drift_core::DVec2::new(10.0, 0.0));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let layout = drift_core::ArrayLayout::Linear {
        direction: 90.0.into(),
        sizing: drift_core::Sizing::Spacing {
            count: 3.0.into(),
            spacing: 40.0.into(),
        },
        clear: false,
        across: None,
    };
    let draft = ed.array_draft(&[line], &[], layout, Default::default());
    let id = ed.make_array(draft).unwrap();
    let step = |s: &Session| {
        let a = s.editor.doc.array(id).unwrap();
        s.editor
            .array_steps(a)
            .unwrap()
            .point(1, drift_core::DVec2::ZERO)
            .y
    };
    let scale = |ids: &[String]| json!({ "op": "scale", "ids": ids, "factor": 2, "about": [0, 0] });
    // (The array is picked, as it is once made.)
    ok(&mut s, "transform", scale(&[line.to_string()]));
    assert!((step(&s) - 40.0).abs() < 1e-9);
    let mut all: Vec<String> = (s.editor.array_pick_set(id).iter())
        .map(|c| c.to_string())
        .collect();
    all.push(line.to_string());
    s.editor.selection.clear();
    ok(&mut s, "transform", scale(&all));
    assert!((step(&s) - 80.0).abs() < 1e-9);
}

/// A block that follows a file: insert_file with `link`, update_link, unlink.
#[test]
fn a_linked_block_is_updated_from_its_file_and_unlinked() {
    let dir = std::env::temp_dir().join(format!("drift-agent-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let part = |w: f64| {
        let mut s = Session::new();
        let script = format!("rect r {w} x 400 at 0,0");
        ok(&mut s, "run_script", json!({ "script": script }));
        drift_io::save(&s.editor.doc, &Default::default())
    };
    std::fs::write(dir.join("part.drift"), part(600.0)).unwrap();

    let mut s = Session::new().with_root(dir.clone());
    ok(&mut s, "save_drawing", json!({ "path": "house.drift" }));
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "part.drift", "link": true }),
    );
    assert!(str_at(&v, &["follows"]).ends_with("part.drift"), "{v}");
    let block = str_at(&v, &["block"]).to_owned();
    ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [1000, 0] }),
    );
    let width = |s: &Session| {
        let (id, _) = s.editor.doc.instances().next().unwrap();
        let b = s.editor.instance_bounds(id);
        (b.max.x - b.min.x).round()
    };
    assert_eq!(width(&s), 600.0);
    let link = {
        let mut blocks = s.editor.doc.blocks();
        blocks.find_map(|(_, b)| b.link.clone()).unwrap()
    };
    assert_eq!(link.relative, "part.drift", "from the drawing's folder");
    let info = ok(&mut s, "drawing_info", json!({}));
    assert!(info["blocks"][0]["follows"].is_string(), "{info}");

    // As the file is, nothing changes; saved again, the copy follows where it is.
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "update_link", "block": block }),
    );
    assert_eq!(v["updated"], json!(false), "{v}");
    std::fs::write(dir.join("part.drift"), part(900.0)).unwrap();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "update_link", "block": block }),
    );
    assert_eq!(v["updated"], json!(true), "{v}");
    assert_eq!(width(&s), 900.0);
    let (_, copy) = s.editor.doc.instances().next().unwrap();
    assert_eq!(copy.at, drift_core::DVec2::new(1000.0, 0.0));

    // It can't follow itself; unlinked, it has nothing to update from.
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "house.drift", "link": true }),
    );
    assert!(e.contains("can't follow itself"), "{e}");
    ok(&mut s, "blocks", json!({ "op": "unlink", "block": block }));
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "update_link", "block": block }),
    );
    assert!(e.contains("follows no file"), "{e}");
    assert_eq!(width(&s), 900.0);
    let _ = std::fs::remove_dir_all(dir);
}

/// A corner, a point 1000 to its right and one 800 up, drawn as two lines.
fn a_corner(s: &mut Session) -> [String; 3] {
    let made = ok(
        s,
        "add_geometry",
        json!({ "auto_relations": false, "items": [
            { "type": "line", "from": [0, 0], "to": [1000, 0] },
            { "type": "line", "from": [0, 0], "to": [0, 800] }
        ]}),
    );
    let at = |k: usize, end: &str| str_at(&made["created"][k], &[end]).to_owned();
    [at(0, "a"), at(0, "b"), at(1, "b")]
}

#[test]
fn an_angle_by_three_points_is_added_and_read_back() {
    let mut s = Session::new();
    let [at, a, b] = a_corner(&mut s);
    let dim = |a: &str, b: &str, value: Value| json!({ "dimensions": [{ "type": "angle", "at": at, "a": a, "b": b, "value": value }] });
    let d = ok(&mut s, "add_dimensions", dim(&a, &b, json!(60)));
    let added = &d["added"][0];
    assert_eq!(
        (&added["type"], &added["at"]),
        (&json!("angle"), &json!(at))
    );
    assert_eq!(added["value"], json!(60.0), "{d}");
    let id = str_at(added, &["id"]).to_owned();
    // Counterclockwise from a to b: the other way round it is the rest of the turn.
    let mut other = dim(&b, &a, Value::Null);
    other["dimensions"][0]["driven"] = json!(true);
    let d = ok(&mut s, "add_dimensions", other);
    let reads = d["added"][0]["value"].as_f64().unwrap();
    assert!((reads - 300.0).abs() < 1e-6, "{d}");
    let list = ok(&mut s, "list_constraints", json!({ "type": "angle" }));
    assert_eq!(list["constraints"].as_array().unwrap().len(), 2, "{list}");
    ok(&mut s, "set_dimension", json!({ "id": id, "value": 210 }));
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "A", "value": "45°", "kind": "angle" }] }),
    );
    let d = ok(
        &mut s,
        "set_dimension",
        json!({ "id": id, "value": "A * 2" }),
    );
    assert!(d.to_string().contains("A * 2"), "{d}");
    // A number out of the turn is refused as typed text is.
    for value in [json!(400), json!(-30), json!("400°")] {
        let e = err(&mut s, "set_dimension", json!({ "id": id, "value": value }));
        assert!(e.contains("0° to 360°"), "{e}");
    }
}

#[test]
fn an_angle_by_three_points_says_what_it_cannot_be_of() {
    let mut s = Session::new();
    let [at, a, b] = a_corner(&mut s);
    let walls = ok(
        &mut s,
        "run_script",
        json!({ "script": "room bed 3 m x 4 m at 5 m,0 walls 200" }),
    );
    let on_wall = str_at(&walls["names"], &["bed.sw"]).to_owned();
    let count = s.editor.doc.constraint_count();
    let steps = s.editor.history.undo_depth();
    let line = s
        .editor
        .doc
        .users_of(parsed(&a))
        .next()
        .unwrap()
        .to_string();
    for (dim, why) in [
        (
            json!({ "type": "angle", "at": at, "a": line, "b": b }),
            "is not a point",
        ),
        (
            json!({ "type": "angle", "at": at, "a": at, "b": b }),
            "at the corner",
        ),
        (
            json!({ "type": "angle", "a": a, "b": b }),
            "needs its corner",
        ),
        (
            json!({ "type": "distance", "at": at, "a": a, "b": b }),
            "an angle's corner",
        ),
        (
            json!({ "type": "angle", "at": at, "a": a, "b": on_wall }),
            "a wall's points",
        ),
        (
            json!({ "type": "angle", "at": at, "a": a, "b": on_wall, "driven": true }),
            "a wall's points",
        ),
    ] {
        let e = err(&mut s, "add_dimensions", json!({ "dimensions": [dim] }));
        assert!(e.contains(why), "{why}: {e}");
        assert_eq!(s.editor.doc.constraint_count(), count);
        assert_eq!(s.editor.history.undo_depth(), steps);
    }
}

fn parsed(id: &str) -> drift_core::EntityId {
    drift_core::EntityId(id[1..].parse().unwrap())
}

/// #874: arrays made by `transform` follow their original, take variables, and are changed,
/// thinned out and detached by `edit_array`.
#[test]
fn arrays_by_the_tools_follow_their_original() {
    let mut s = Session::new();
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "N", "value": "4", "kind": "number" }, { "name": "Gap", "value": "500 mm" }] }),
    );
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "circle", "center": [0, 0], "radius": 50 }] }),
    );
    let dot = made["created"][0]["id"].as_str().unwrap().to_owned();
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": [dot], "count": "N", "spacing": "Gap",
                "rows": { "count": 2, "spacing": 800 }, "dimension": true }),
    );
    let id = v["array"].as_str().expect("an array").to_owned();
    assert_eq!(v["created"].as_array().unwrap().len(), 7, "{v}");
    assert_eq!(s.editor.doc.property_dims().count(), 2);
    assert!(s.editor.selection.is_empty(), "the window's picks stay");
    let center = |s: &mut Session, id: &Value| {
        let v = ok(s, "list_entities", json!({ "ids": [id] }));
        let e = &v["entities"][0];
        assert!(
            e["copy_of_array"].is_string() || e["id"] == json!(dot),
            "{e}"
        );
        [
            e["center_at"][0].as_f64().unwrap(),
            e["center_at"][1].as_f64().unwrap(),
        ]
    };
    // Row by row, each from the original's side.
    assert_eq!(center(&mut s, &v["created"][2]), [1500.0, 0.0]);
    assert_eq!(center(&mut s, &v["created"][3]), [0.0, 800.0]);
    let info = |s: &mut Session| ok(s, "drawing_info", json!({}))["arrays"][0].clone();
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "N", "value": "3" }] }),
    );
    let a = info(&mut s);
    assert_eq!((&a["id"], &a["places"]), (&json!(id), &json!(6)), "{a}");
    assert_eq!(a["count"], json!({ "value": 3.0, "expression": "N" }));
    // The original changed, its copies are; a copy by itself isn't, and it says how.
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": id, "spacing": 600, "leave_out": [[2, 2]], "rows": { "spacing": "Gap * 2" } }),
    );
    let a = &v["array"];
    assert_eq!(
        (&a["spacing"], &a["left_out"]),
        (&json!(600.0), &json!([[2, 2]])),
        "{a}"
    );
    assert_eq!(a["rows"]["spacing"]["value"], json!(1000.0));
    assert_eq!(
        a["count"]["expression"],
        json!("N"),
        "what isn't given stays"
    );
    assert_eq!(a["copies"].as_array().unwrap().len(), 4);
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": id, "rows": false, "length": 3000 }),
    );
    let a = &v["array"];
    assert!(a.get("rows").is_none() && a.get("spacing").is_none(), "{a}");
    assert_eq!(a["length"], json!(3000.0));
    for (bad, says) in [
        (json!({ "id": id, "about": [0, 0] }), "has no `about`"),
        (json!({ "id": id, "leave_out": [9] }), "has no place 9"),
        (json!({ "id": id, "leave_out": [1] }), "the original is 1"),
        (json!({ "id": id, "count": 0 }), "at least 1"),
        (json!({ "id": "A99" }), "not an array"),
    ] {
        let before = s.editor.doc.clone();
        let out = s.call("edit_array", &bad);
        assert!(
            out.is_error && out.json.to_string().contains(says),
            "{bad}: {}",
            out.json
        );
        assert!(s.editor.doc == before);
    }
    let v = ok(&mut s, "edit_array", json!({ "id": id, "detach": true }));
    assert_eq!(v["copies"].as_array().unwrap().len(), 2);
    assert!(!s.editor.doc.has_arrays());
    ok(&mut s, "undo", json!({}));
    assert!(s.editor.doc.has_arrays());
}

/// Round a center and along a path; `plain` for copies of their own; and what can't follow is
/// plain, and says so.
#[test]
fn rings_and_paths_by_the_tools() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "circle", "center": [0, 0], "radius": 50 },
            { "type": "line", "from": [0, 0], "to": [3000, 0] },
            { "type": "point", "at": [0, 500] } ] }),
    );
    let ids: Vec<String> = (made["created"].as_array().unwrap().iter())
        .map(|c| c["id"].as_str().unwrap().to_owned())
        .collect();
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "path_array", "ids": [ids[0]], "along": ids[1], "count": 5 }),
    );
    let id = v["array"].as_str().unwrap().to_owned();
    assert_eq!(v["created"].as_array().unwrap().len(), 4);
    // By a spacing, as many as fit; then by the most it may be.
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": id, "count": 50, "spacing": 1000 }),
    );
    assert_eq!(v["array"]["places"], json!(4), "{v}");
    assert_eq!(v["array"]["along"], json!([ids[1]]));
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "circular_array", "ids": [ids[0]], "about": [0, 1000], "count": 6 }),
    );
    let ring = v["array"].as_str().unwrap().to_owned();
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": ring, "angle": "90°", "about": [0, 2000] }),
    );
    assert_eq!(v["array"]["angle"], json!(90.0));
    assert_eq!(v["array"]["about"], json!([0.0, 2000.0]));
    let n = s.editor.doc.arrays().count();
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": [ids[0]], "by": [0, -400], "count": 3, "plain": true }),
    );
    assert!(v.get("array").is_none() && v.get("note").is_none(), "{v}");
    assert_eq!(v["created"].as_array().unwrap().len(), 2);
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": [ids[2]], "by": [100, 0], "count": 3 }),
    );
    assert!(v["note"].as_str().unwrap().contains("plain copies"), "{v}");
    let at = |x: f64| {
        let at = drift_core::DVec2::new(x, 500.0);
        (s.editor.doc.iter()).any(|(_, e)| e.kind == drift_core::EntityKind::Point(at))
    };
    assert!(at(100.0) && at(200.0));
    // More than an array may have, plain as before.
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": [ids[0]], "by": [100, 0], "count": 2500 }),
    );
    assert_eq!(v["created"].as_array().unwrap().len(), 2499);
    assert_eq!(s.editor.doc.arrays().count(), n);
}

/// What an array has no use for is refused, not passed over; nothing is changed (#977).
#[test]
fn an_arrays_arguments_are_used_or_refused() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "circle", "center": [0, 0], "radius": 50 },
            { "type": "line", "from": [0, 0], "to": [3000, 0] },
            { "type": "point", "at": [0, 0] } ] }),
    );
    let ids: Vec<&str> = (made["created"].as_array().unwrap().iter())
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    let row = json!({ "op": "linear_array", "ids": [ids[0]], "count": 3 });
    let ring = json!({ "op": "circular_array", "ids": [ids[0]], "about": [0, 900], "count": 4 });
    let path = json!({ "op": "path_array", "ids": [ids[0]], "along": ids[1], "count": 4 });
    let with = |v: &Value, more: Value| {
        let mut v = v.clone();
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    };
    let before = s.editor.doc.clone();
    for (call, says) in [
        (
            with(&row, json!({ "spacing": 500, "angle": 30 })),
            "`angle`",
        ),
        (
            with(&row, json!({ "by": [100, 0], "spacing": 500 })),
            "`spacing`",
        ),
        (
            with(&row, json!({ "by": [100, 0], "direction": 30 })),
            "`direction`",
        ),
        (
            with(&row, json!({ "length": 500, "clear": true })),
            "`clear`",
        ),
        (with(&ring, json!({ "spacing": 500 })), "`spacing`"),
        (
            with(&ring, json!({ "rows": { "count": 2, "spacing": 5 } })),
            "`rows`",
        ),
        (with(&path, json!({ "length": 500 })), "`length`"),
        (with(&path, json!({ "dimension": true })), "`dimension`"),
        (with(&path, json!({ "count": 1 })), "at least 2"),
        (
            with(&row, json!({ "by": [100, 0], "count": 1e12 })),
            "smaller count",
        ),
    ] {
        let e = err(&mut s, "transform", call.clone());
        assert!(e.contains(says), "{call}: {e}");
        assert!(s.editor.doc == before);
    }
    // The same id twice is one.
    let v = ok(
        &mut s,
        "transform",
        with(
            &row,
            json!({ "ids": [ids[0], ids[0]], "by": [500, 0], "rows": { "count": 2, "spacing": 900 } }),
        ),
    );
    let id = v["array"].as_str().unwrap().to_owned();
    assert_eq!(v["created"].as_array().unwrap().len(), 5);
    let before = s.editor.doc.clone();
    for (call, says) in [
        (json!({ "rows": { "cuont": 5 } }), "cuont"),
        (json!({ "detach": true, "count": 9 }), "by itself"),
        (json!({ "length": 900, "clear": true }), "`clear`"),
    ] {
        let e = err(&mut s, "edit_array", with(&call, json!({ "id": id })));
        assert!(e.contains(says), "{call}: {e}");
        assert!(s.editor.doc == before);
    }
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": id, "rows": { "clear": true } }),
    );
    assert_eq!(v["array"]["rows"]["clear"], json!(true));
    // `reverse` turns a path's round, each time; points go along one, plain.
    let v = ok(&mut s, "transform", with(&path, json!({ "count": 3 })));
    let on = v["array"].as_str().unwrap().to_owned();
    let v = ok(
        &mut s,
        "edit_array",
        json!({ "id": on, "count": 20, "spacing": 1000 }),
    );
    assert_eq!(
        (&v["array"]["from"], &v["array"]["next"]),
        (&json!([0.0, 0.0]), &json!([1000.0, 0.0]))
    );
    let out = s.call("edit_array", &json!({ "id": on, "reverse": true }));
    assert!(
        out.is_error || out.json["array"]["next"] != json!([1000.0, 0.0]),
        "{}",
        out.json
    );
    let v = ok(&mut s, "transform", with(&path, json!({ "ids": [ids[2]] })));
    assert!(v["note"].as_str().unwrap().contains("plain copies"), "{v}");
    // On a locked layer it stays as it is.
    ok(
        &mut s,
        "transform",
        json!({ "op": "rotate", "ids": [ids[0]], "angle": "30°", "about": [0, 0] }),
    );
    let layer = s.editor.doc.current_layer();
    s.editor.doc.begin();
    let mut l = s.editor.doc.layer(layer).unwrap().clone();
    l.locked = true;
    s.editor.doc.set_layer(layer, l);
    s.editor.commit("Lock");
    assert!(err(&mut s, "edit_array", json!({ "id": id, "count": 4 })).contains("locked"));
}

/// Over the live link, making and changing an array leaves what is picked picked: an array
/// whole, with its new copies, one that is open open, and fills.
#[test]
fn arrays_by_the_tools_leave_the_picks() {
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 100, "height": 100 },
                          { "type": "circle", "center": [0, 900], "radius": 50 }] }),
    );
    ok(&mut s, "add_fill", json!({ "at": [50, 50] }));
    let dot = v["created"][1]["id"].as_str().unwrap().to_owned();
    let row = json!({ "op": "linear_array", "ids": [dot], "count": 3, "spacing": 200 });
    let v = ok(&mut s, "transform", row.clone());
    let id = v["array"].as_str().unwrap().to_owned();
    let array = arrays::array_id(&s.editor.doc, &v["array"]).unwrap();
    let ed = &mut s.editor;
    ed.selection = ed.array_pick_set(array);
    ed.selected_fills = ed.doc.fills().map(|(f, _)| f).collect();
    assert_eq!(ed.selected_fills.len(), 1);
    ok(&mut s, "edit_array", json!({ "id": id, "count": 6 }));
    assert_eq!(s.editor.selected_arrays(), [array].into());
    assert_eq!(s.editor.selection, s.editor.array_pick_set(array));
    ok(&mut s, "transform", row);
    assert_eq!(s.editor.selected_arrays(), [array].into());
    assert_eq!(s.editor.selected_fills.len(), 1);
    s.editor.open_array_at(array, 1);
    ok(&mut s, "edit_array", json!({ "id": id, "spacing": 300 }));
    assert_eq!(s.editor.open_array(), Some(array));
}

/// A seat as another program might write it, as a DXF: its front edge and a round hole
/// chopped into short lines (coordinates to three decimals), its back in three pieces, a
/// side drawn twice, a corner that misses by a hair, a rib that stops just short of the
/// front edge, a line with no length and a point on its own.
fn faulty_seat_dxf() -> String {
    use std::f64::consts::{PI, TAU};
    use std::fmt::Write as _;
    let mut dxf = String::from("0\nSECTION\n2\nENTITIES\n");
    let mut line = |a: (f64, f64), b: (f64, f64)| {
        let _ = write!(
            dxf,
            "0\nLINE\n8\n0\n10\n{:.3}\n20\n{:.3}\n11\n{:.3}\n21\n{:.3}\n",
            a.0, a.1, b.0, b.1
        );
    };
    // The front edge, bulging forward (down), from the left side to the right.
    let front = |k: usize| {
        let t = k as f64 / 80.0;
        (400.0 * t, -70.0 * (PI * t).sin().powf(1.5))
    };
    for k in 0..80 {
        line(front(k), front(k + 1));
    }
    // The right side, drawn twice; the back, in three pieces; the left side, which misses
    // the front edge's start by a hair.
    line((400.0, 0.0), (400.0, 300.0));
    line((400.0, 300.0), (400.0, 0.0));
    line((400.0, 300.0), (250.0, 300.0));
    line((250.0, 300.0), (120.0, 300.0));
    line((120.0, 300.0), (0.0, 300.0));
    line((0.0, 300.0), (0.05, 0.08));
    // A rib from the back to the front edge, stopping short of it.
    line((200.0, 300.0), (200.0, -69.8));
    // A hole.
    let round = |k: usize| {
        let t = TAU * (k % 48) as f64 / 48.0;
        (100.0 + 30.0 * t.cos(), 150.0 + 30.0 * t.sin())
    };
    for k in 0..48 {
        line(round(k), round(k + 1));
    }
    line((300.0, 150.0), (300.0, 150.0));
    dxf.push_str("0\nPOINT\n8\n0\n10\n520.0\n20\n40.0\n0\nENDSEC\n0\nEOF\n");
    dxf
}

/// A faulty block from another program comes in mended, with closed areas to fill, and is
/// made a block: the workflow the `simplify` tool is for.
#[test]
fn a_faulty_cad_block_is_imported_mended_and_made_a_block() {
    let dir = std::env::temp_dir().join(format!("drift-agent-simplify-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("seat.dxf"), faulty_seat_dxf()).unwrap();
    // As drawn: well over a hundred curves, and the outline is open.
    let mut raw = Session::new().with_root(dir.clone());
    let as_drawn = ok(&mut raw, "import_file", json!({ "path": "seat.dxf" }));
    assert!(as_drawn["curves"].as_u64().unwrap() > 130, "{as_drawn}");
    assert!(as_drawn["simplified"].is_null());
    // The simplify tool on it, as one undo step.
    let steps = raw.editor.history.recorded();
    let mended = ok(&mut raw, "simplify", json!({}));
    assert_eq!(raw.editor.history.recorded(), steps + 1);
    assert_eq!(mended["before"]["regions"], 1, "{mended}");
    assert!(
        mended["before"]["open_ends"].as_u64().unwrap() >= 2,
        "{mended}"
    );
    // The same in one call.
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "import_file",
        json!({ "path": "seat.dxf", "simplify": true }),
    );
    let done = &v["simplified"];
    assert_eq!(done["tolerance"], 0.4, "{v}");
    assert_eq!(done["curves_made"]["arcs"], 1, "{v}");
    assert!(done["curves_made"]["smooth"].as_u64().unwrap() <= 4, "{v}");
    assert_eq!(done["curves_made"]["from_segments"], 128, "{v}");
    assert_eq!(done["removed"]["stray_points"], 1, "{v}");
    assert!(done["moved"].as_f64().unwrap() <= 0.4, "{v}");
    let ids = v["ids"].as_array().unwrap().clone();
    // The front edge, three sides (the back cut by the rib or not), the rib and the hole.
    assert!((6..=10).contains(&ids.len()), "{v}");
    // Both ways give the same drawing: two halves of the seat and the hole, all closed.
    for session in [&mut raw, &mut s] {
        let a = ok(session, "analyze", json!({}));
        assert_eq!(a["regions"].as_array().map(Vec::len), Some(3), "{a}");
        assert_eq!(a["overlapping"], json!([]), "{a}");
        let again = ok(session, "simplify", json!({}));
        assert_eq!(again["after"]["open_ends"], 0, "{again}");
        assert_eq!(again["summary"], "Nothing to simplify", "{again}");
        let stray = session.editor.doc.iter().filter(|(id, e)| {
            e.kind.is_point() && session.editor.doc.users_of(*id).next().is_none()
        });
        assert_eq!(stray.count(), 0);
    }
    // And a block is made of it.
    let block = ok(
        &mut s,
        "blocks",
        json!({ "op": "make", "ids": ids, "name": "Seat" }),
    );
    assert_eq!(block["name"], "Seat", "{block}");
    assert_eq!(block["curves"].as_u64(), Some(ids.len() as u64), "{block}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simplify_refuses_what_it_cannot_use() {
    let mut s = Session::new();
    rough_room(&mut s);
    assert!(err(&mut s, "simplify", json!({ "tolerance": 0 })).contains("more than 0"));
    assert!(err(&mut s, "simplify", json!({ "ids": [] })).contains("empty"));
    assert!(err(&mut s, "simplify", json!({ "tol": 1 })).contains("tol"));
    // Nothing wrong: nothing done, no undo step.
    let steps = s.editor.history.recorded();
    let v = ok(&mut s, "simplify", json!({}));
    assert_eq!(v["summary"], "Nothing to simplify");
    assert_eq!(s.editor.history.recorded(), steps);
}

/// One call takes a faulty CAD file to a clean block to place, and shows what it did.
#[test]
fn a_faulty_cad_file_becomes_a_clean_block_in_one_call() {
    let dir = std::env::temp_dir().join(format!("drift-agent-mend-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("seat.dxf"), faulty_seat_dxf()).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let steps = s.editor.history.recorded();
    let out = s.call(
        "blocks",
        &json!({ "op": "insert_file", "path": "seat.dxf", "simplify": true }),
    );
    assert!(!out.is_error, "{}", out.json);
    let v = out.json;
    assert_eq!(s.editor.history.recorded(), steps + 1);
    assert_eq!(v["name"], "seat", "{v}");
    assert!((6..=10).contains(&v["curves"].as_u64().unwrap()), "{v}");
    let done = &v["simplified"];
    assert!(done["before"]["curves"].as_u64().unwrap() > 130, "{v}");
    assert_eq!(done["before"]["regions"], 1, "{v}");
    assert_eq!(done["after"]["regions"], 3, "{v}");
    assert_eq!(done["after"]["open_ends"], 0, "{v}");
    assert_eq!(done["after"]["curves"], v["curves"], "{v}");
    // The size it came in at, in words.
    let notes = v["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.as_str().unwrap().contains("400 × 3")),
        "{v}"
    );
    // A picture of what changed comes with it: a PNG.
    let png = out.image.expect("a picture");
    assert_eq!(&png[1..4], b"PNG");
    assert!(v["picture"].as_str().unwrap().contains("amber"));
    // Its closed areas come numbered, none filled.
    assert_eq!(v["regions"].as_array().map(Vec::len), Some(3), "{v}");
    assert_eq!(v["fills"], 0, "{v}");
    // The drawing itself has only the block, and copies of it are placed as of any other.
    assert_eq!(s.editor.doc.iter().count(), 0);
    let placed = ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": "seat", "at": [1000, 0] }),
    );
    let b = placed["copy"]["bounds"].as_array().unwrap();
    assert!(
        (b[2].as_f64().unwrap() - b[0].as_f64().unwrap() - 400.0).abs() < 1.0,
        "{placed}"
    );
    // As drawn, the same file is a block of every piece.
    let raw = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "seat.dxf" }),
    );
    assert!(raw["curves"].as_u64().unwrap() > 130, "{raw}");
    assert!(raw["simplified"].is_null());
    // Without the picture, and what doesn't go together.
    let quiet = s.call(
        "blocks",
        &json!({ "op": "insert_file", "path": "seat.dxf", "simplify": true, "picture": false }),
    );
    assert!(!quiet.is_error && quiet.image.is_none(), "{}", quiet.json);
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "seat.dxf", "simplify": true, "link": true }),
    );
    assert!(e.contains("don't go together"), "{e}");
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "seat.dxf", "simplify": true, "name": "x" }),
    );
    assert!(e.contains("leave out `name`"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A DXF of one line 10 long, with `header` (group codes of its HEADER section).
fn ten_long_dxf(header: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n{header}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n\
         20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n"
    )
}

/// A file that says no unit is read in the unit given, or in inches where it is set up
/// for imperial drawing; the result says which, and how big it came in.
#[test]
fn a_file_that_says_no_unit_is_read_in_the_one_given_or_the_one_it_hints_at() {
    let dir = std::env::temp_dir().join(format!("drift-agent-unit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bare.dxf"), ten_long_dxf("")).unwrap();
    std::fs::write(
        dir.join("imperial.dxf"),
        ten_long_dxf("9\n$MEASUREMENT\n70\n0\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("metres.dxf"),
        ten_long_dxf("9\n$INSUNITS\n70\n6\n"),
    )
    .unwrap();
    let import = |file: &str, unit: Option<&str>| {
        let mut s = Session::new().with_root(dir.clone());
        let mut a = json!({ "path": file });
        if let Some(unit) = unit {
            a["unit"] = json!(unit);
        }
        let v = ok(&mut s, "import_file", a);
        let b = v["bounds"].as_array().unwrap();
        let width = b[2].as_f64().unwrap() - b[0].as_f64().unwrap();
        let notes: Vec<String> = v["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_owned())
            .collect();
        (
            width,
            notes.join("; "),
            v["size"].as_str().unwrap().to_owned(),
        )
    };
    // Nothing to go by: the drawing's unit, and it says so.
    let (width, notes, size) = import("bare.dxf", None);
    assert_eq!(width, 10.0);
    assert!(notes.contains("says no unit: read in mm"), "{notes}");
    assert!(size.starts_with("10 × 0 mm"), "{size}");
    // Told.
    let (width, notes, _) = import("bare.dxf", Some("in"));
    assert!(
        (width - 254.0).abs() < 1e-9 && notes.is_empty(),
        "{width} {notes}"
    );
    assert!((import("bare.dxf", Some("ft")).0 - 3048.0).abs() < 1e-9);
    // Set up for imperial drawing: inches, and it says so; told otherwise, as told.
    let (width, notes, _) = import("imperial.dxf", None);
    assert!((width - 254.0).abs() < 1e-9, "{width}");
    assert!(notes.contains("read in inches"), "{notes}");
    assert_eq!(import("imperial.dxf", Some("mm")).0, 10.0);
    // A file that says its unit is read in it, whatever is given.
    let (width, notes, _) = import("metres.dxf", Some("in"));
    assert!((width - 10_000.0).abs() < 1e-6, "{width}");
    assert!(notes.contains("says its own unit"), "{notes}");
    // The same for a block from a file.
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "bare.dxf", "unit": "in" }),
    );
    assert!(v["notes"][0].as_str().unwrap().contains("254"), "{v}");
    let mut s = Session::new().with_root(dir.clone());
    let e = err(
        &mut s,
        "import_file",
        json!({ "path": "bare.dxf", "unit": "yd" }),
    );
    assert!(e.contains("mm, cm, m, in or ft"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Simplify comes with a picture of what it changed, unless told not to.
#[test]
fn simplify_shows_what_it_changed() {
    let dir = std::env::temp_dir().join(format!("drift-agent-shown-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("seat.dxf"), faulty_seat_dxf()).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    ok(&mut s, "import_file", json!({ "path": "seat.dxf" }));
    let quiet = s.call("simplify", &json!({ "picture": false }));
    assert!(!quiet.is_error && quiet.image.is_none(), "{}", quiet.json);
    ok(&mut s, "undo", json!({}));
    let shown = s.call("simplify", &json!({}));
    assert!(!shown.is_error, "{}", shown.json);
    assert_eq!(&shown.image.expect("a picture")[1..4], b"PNG");
    // Nothing to do: nothing to show.
    let again = s.call("simplify", &json!({}));
    assert!(again.image.is_none() && again.json["picture"].is_null());
    // And as a file comes in.
    let mut s = Session::new().with_root(dir.clone());
    let v = s.call(
        "import_file",
        &json!({ "path": "seat.dxf", "simplify": true }),
    );
    assert!(!v.is_error && v.image.is_some(), "{}", v.json);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `transform` by a quarter turn leaves a dimension on its variable, and one that only
/// measures as it was (#950).
#[test]
fn a_quarter_turn_keeps_a_dimensions_variable() {
    use drift_core::{Constraint, DVec2};
    for degrees in [90, 180, 270] {
        let mut s = Session::new();
        let doc = &mut s.editor.doc;
        doc.begin();
        let (a, b) = (
            doc.add_point(DVec2::new(0.0, 0.0)),
            doc.add_point(DVec2::new(10.0, 4.0)),
        );
        let line = doc.add_line(a, b).unwrap();
        let wide = Constraint::HorizontalDistance { a, b, value: 10.0 };
        let tall = Constraint::VerticalDistance { a, b, value: 4.0 };
        let [width, height] = [wide, tall].map(|c| doc.add_constraint(c).unwrap());
        doc.set_driven(height, true).unwrap();
        let note = drift_core::DimNote {
            suffix: "TYP".into(),
            ..Default::default()
        };
        let label = DVec2::new(2.0, -6.0);
        doc.set_dim_note(width, Some(note.clone()));
        doc.set_placement(width, label).unwrap();
        doc.set_extension_start(width, 1, Some(2.5)).unwrap();
        assert!(s.editor.commit("Draw"));
        s.editor.sync();
        let w = s
            .editor
            .add_variable("w", "10 mm", drift_core::Kind::Length)
            .unwrap();
        s.editor.set_dimension_text(width, "w").unwrap();
        let turn = json!({ "op": "rotate", "ids": [line.to_string()], "angle": degrees });
        ok(&mut s, "transform", turn);
        let doc = &s.editor.doc;
        assert_eq!(doc.expression(width), Some("w"), "{degrees}");
        assert!(doc.is_driven(height) && !doc.is_driven(width), "{degrees}");
        assert_eq!(doc.constraints().count(), 2, "{degrees}");
        assert_eq!(doc.dim_note(width), Some(&note), "{degrees}");
        assert_eq!(doc.extension_starts(width), [None, Some(2.5)], "{degrees}");
        let turned = drift_core::blocks::exact_rotor(f64::from(degrees)).rotate(label);
        let now = doc.placement(width).unwrap();
        assert!(now.distance(turned) < 1e-9, "{degrees}: {now}");
        // The variable goes on sizing it.
        s.editor.set_variable(w, "12 mm").unwrap();
        let at = |p| s.editor.doc.point(p).unwrap();
        let across = (at(b) - at(a)).abs();
        let along = if degrees == 180 { across.x } else { across.y };
        assert!((along - 12.0).abs() < 1e-7, "{degrees}: {across}");
    }
}

/// A block for placing is its outlines alone: with `flatten`, what a file has on several
/// layers is one layer's, so that what was drawn twice on two of them is one curve, and
/// its text is gone.
#[test]
fn a_file_is_flattened_before_it_is_mended() {
    let dir = std::env::temp_dir().join(format!("drift-agent-flat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |layer: &str, a: (f64, f64), b: (f64, f64)| {
        format!(
            "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        )
    };
    let c = [(0.0, 0.0), (400.0, 0.0), (400.0, 300.0), (0.0, 300.0)];
    let mut entities = String::new();
    for k in 0..4 {
        entities += &line("OUTLINE", c[k], c[(k + 1) % 4]);
    }
    // One side again, on another layer; and a label.
    entities += &line("HIDDEN", c[0], c[1]);
    entities += "0\nTEXT\n8\nNOTES\n10\n100\n20\n100\n40\n30\n1\nSEAT\n";
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("panel.dxf"), dxf).unwrap();
    let insert = |flatten: bool| {
        let mut s = Session::new().with_root(dir.clone());
        let v = ok(
            &mut s,
            "blocks",
            json!({ "op": "insert_file", "path": "panel.dxf", "simplify": true,
                    "flatten": flatten, "picture": false }),
        );
        let texts = s
            .editor
            .doc
            .blocks()
            .next()
            .map_or(0, |(_, b)| b.texts.len());
        (v, texts)
    };
    // As the file has it: the side drawn twice stays two, and the label comes along.
    let (v, texts) = insert(false);
    assert_eq!((v["curves"].as_u64(), texts), (Some(5), 1), "{v}");
    assert!(v["simplified"]["flattened"].is_null());
    // Flattened: four sides, no label.
    let (v, texts) = insert(true);
    assert_eq!((v["curves"].as_u64(), texts), (Some(4), 0), "{v}");
    let flat = &v["simplified"]["flattened"];
    assert_eq!(flat["texts_removed"], 1, "{v}");
    assert!(flat["layers"].as_u64().unwrap() >= 2, "{v}");
    assert_eq!(v["simplified"]["removed"]["drawn_twice"], 1, "{v}");
    assert_eq!(v["simplified"]["after"]["regions"], 1, "{v}");
    // Only with `simplify`.
    let mut s = Session::new().with_root(dir.clone());
    let e = err(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "panel.dxf", "flatten": true }),
    );
    assert!(e.contains("goes with `simplify`"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A panel 300 × 200 about the origin, as a DXF: two uprights 50 either side of the
/// middle, and a rail across between them 50 below the top. Four closed areas, the same
/// left and right of the middle (and not above and below): the two sides (the largest,
/// twins), the middle below the rail, the middle above it.
fn panel_dxf() -> String {
    let line = |a: (f64, f64), b: (f64, f64)| {
        format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        )
    };
    let c = [
        (-150.0, -100.0),
        (150.0, -100.0),
        (150.0, 100.0),
        (-150.0, 100.0),
    ];
    let mut entities = String::new();
    for k in 0..4 {
        entities += &line(c[k], c[(k + 1) % 4]);
    }
    entities += &line((-50.0, -100.0), (-50.0, 100.0));
    entities += &line((50.0, -100.0), (50.0, 100.0));
    entities += &line((-50.0, 50.0), (50.0, 50.0));
    format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n")
}

/// A block's closed areas are numbered, the largest first, and filled by number; an
/// area's twin across the block's mirror line gets the same fill.
#[test]
fn a_blocks_areas_are_numbered_and_filled_by_number() {
    let dir = std::env::temp_dir().join(format!("drift-agent-fills-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("panel.dxf"), panel_dxf()).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let steps = s.editor.history.recorded();
    // In one call with the file: the left side hatched, and so its twin.
    let out = s.call(
        "blocks",
        &json!({ "op": "insert_file", "path": "panel.dxf",
                 "fills": { "1": { "kind": "hatch", "pattern": "ANSI31" } } }),
    );
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(s.editor.history.recorded(), steps + 1);
    assert_eq!(&out.image.expect("a picture")[1..4], b"PNG");
    let v = out.json;
    let kind = |v: &Value, n: usize| v["regions"][n - 1]["fill"]["kind"].clone();
    let areas = v["regions"].as_array().unwrap();
    assert_eq!(areas.len(), 4, "{v}");
    let sizes: Vec<f64> = areas
        .iter()
        .map(|a| a["area_mm2"].as_f64().unwrap())
        .collect();
    assert_eq!(sizes, [20_000.0, 20_000.0, 15_000.0, 5_000.0], "{v}");
    // The sides are each other's twin (left first); the middle ones lie across the line.
    assert!(areas[0]["at"][0].as_f64().unwrap() < 0.0, "{v}");
    assert_eq!(
        (&areas[0]["twin"], &areas[1]["twin"]),
        (&json!(2), &json!(1)),
        "{v}"
    );
    assert_eq!(
        (&areas[2]["twin"], &areas[3]["twin"]),
        (&json!("itself"), &json!("itself"))
    );
    assert_eq!(
        [kind(&v, 1), kind(&v, 2)],
        [json!("hatch"), json!("hatch")],
        "{v}"
    );
    assert!(kind(&v, 3).is_null() && kind(&v, 4).is_null(), "{v}");
    assert_eq!(v["fills"], 2, "{v}");
    let block = v["block"].as_str().unwrap().to_owned();
    // A silhouette, but for the middle below the rail: every other area paper, in one step.
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "fill", "block": block, "fill": "silhouette", "fills": { "3": "none" } }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 2);
    let kinds: Vec<Value> = (1..=4).map(|n| kind(&v, n)).collect();
    assert_eq!(
        kinds,
        [json!("paper"), json!("paper"), Value::Null, json!("paper")],
        "{v}"
    );
    assert_eq!(
        (&v["fills"], &v["areas_changed"]),
        (&json!(3), &json!(3)),
        "{v}"
    );
    // One side alone, its twin left as it is.
    let red = json!({ "kind": "solid", "color": "#ff0000", "opacity": 1 });
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "fill", "block": block, "fills": { "1": red }, "twins": false,
                "picture": false }),
    );
    assert_eq!(
        [kind(&v, 1), kind(&v, 2)],
        [json!("solid"), json!("paper")],
        "{v}"
    );
    assert_eq!(v["regions"][0]["fill"]["color"], "#ff0000", "{v}");
    // The areas again, as they are now; and a copy is placed with its fills.
    let out = s.call("blocks", &json!({ "op": "regions", "block": block }));
    assert!(!out.is_error && out.image.is_some(), "{}", out.json);
    assert_eq!(out.json["regions"], v["regions"]);
    ok(
        &mut s,
        "blocks",
        json!({ "op": "place", "block": block, "at": [0, 0] }),
    );
    let doc = &s.editor.doc;
    assert_eq!(doc.blocks().next().map(|(_, b)| b.fills.len()), Some(3));
    // What it can't do says why, and changes nothing.
    let fill = |s: &mut Session, extra: Value| {
        let mut a = json!({ "op": "fill", "block": block });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        err(s, "blocks", a)
    };
    assert!(fill(&mut s, json!({ "fills": { "9": "paper" } })).contains("areas 1 to 4"));
    assert!(fill(&mut s, json!({ "fill": "stripes" })).contains("silhouette or none"));
    assert!(fill(&mut s, json!({})).contains("give `fill`"));
    assert!(
        fill(
            &mut s,
            json!({ "fills": { "1": { "kind": "hatch", "colour": "#000" } } })
        )
        .contains("unknown fill setting `colour`")
    );
    assert!(fill(&mut s, json!({ "fills": { "1": "blue" } })).contains("\"paper\", \"none\""));
    assert_eq!(
        s.editor.doc.blocks().next().map(|(_, b)| b.fills.len()),
        Some(3)
    );
    // Undo takes the last fill back.
    ok(&mut s, "undo", json!({}));
    ok(&mut s, "undo", json!({}));
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "regions", "block": block, "picture": false }),
    );
    assert_eq!(
        [kind(&v, 1), kind(&v, 2)],
        [json!("paper"), json!("paper")],
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Simplify numbers the closed areas it leaves, each with a point inside it that add_fill
/// fills at.
#[test]
fn simplify_numbers_the_areas_it_leaves() {
    let dir = std::env::temp_dir().join(format!("drift-agent-areas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("seat.dxf"), faulty_seat_dxf()).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "import_file",
        json!({ "path": "seat.dxf", "simplify": true, "picture": false }),
    );
    let areas = v["regions"].as_array().unwrap().clone();
    assert_eq!(areas.len(), 3, "{v}");
    // The largest first; the hole is inside one of the halves.
    let size = |k: usize| areas[k]["area_mm2"].as_f64().unwrap();
    assert!(size(0) >= size(1) && size(1) > size(2), "{v}");
    assert_eq!(areas[2]["inside"], 1, "{v}");
    for a in &areas {
        let filled = ok(
            &mut s,
            "add_fill",
            json!({ "at": a["at"], "kind": "paper" }),
        );
        let got = filled["area_mm2"].as_f64().unwrap();
        let want = a["area_mm2"].as_f64().unwrap();
        assert!((got - want).abs() < 1e-3 * want, "{filled} {a}");
        assert!(filled["restyled"].is_null(), "{filled}");
    }
    // The simplify tool lists them too.
    ok(&mut s, "undo", json!({}));
    ok(&mut s, "undo", json!({}));
    ok(&mut s, "undo", json!({}));
    ok(&mut s, "undo", json!({}));
    let mut raw = Session::new().with_root(dir.clone());
    ok(&mut raw, "import_file", json!({ "path": "seat.dxf" }));
    let v = ok(&mut raw, "simplify", json!({ "picture": false }));
    assert_eq!(v["regions"].as_array().map(Vec::len), Some(3), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hatch hides nothing, so a part that is hatched lets what the block is placed over
/// show through: `opaque` puts paper under it. The gaps between parts are left open.
#[test]
fn a_hatched_part_of_a_block_can_be_opaque() {
    let dir = std::env::temp_dir().join(format!("drift-agent-opaque-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("panel.dxf"), panel_dxf()).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "panel.dxf", "picture": false, "fills": {
            "1": { "kind": "hatch", "pattern": "ANSI31", "opaque": true },
            "3": { "kind": "hatch", "pattern": "ANSI31" },
            "4": "none",
        } }),
    );
    let fill = |n: usize| &v["regions"][n - 1]["fill"];
    // The sides (twins): a hatch over paper each. The middle: a hatch alone. The top: open.
    assert_eq!(
        (&fill(1)["kind"], &fill(1)["opaque"]),
        (&json!("hatch"), &json!(true)),
        "{v}"
    );
    assert_eq!(
        (&fill(2)["kind"], &fill(2)["opaque"]),
        (&json!("hatch"), &json!(true)),
        "{v}"
    );
    assert_eq!(
        (&fill(3)["kind"], &fill(3)["opaque"]),
        (&json!("hatch"), &Value::Null),
        "{v}"
    );
    assert!(fill(4).is_null(), "{v}");
    let block = s
        .editor
        .doc
        .blocks()
        .next()
        .map(|(_, b)| b.clone())
        .unwrap();
    let kinds: Vec<bool> = block
        .fills
        .iter()
        .map(|f| f.kind == drift_core::FillKind::Paper)
        .collect();
    // (Bottom first: each side's paper is under its hatch.)
    assert_eq!(
        kinds,
        [true, false, true, false, false],
        "{:?}",
        block.fills
    );
    // Filled again, an area loses both.
    let id = v["block"].as_str().unwrap();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "fill", "block": id, "fills": { "1": "none" }, "picture": false }),
    );
    assert_eq!(v["fills"], 1, "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A block that was meant to be symmetric and was drawn a little differently on each side
/// comes in exactly symmetric, unless told to leave it.
#[test]
fn a_nearly_symmetric_file_becomes_an_exactly_symmetric_block() {
    let dir = std::env::temp_dir().join(format!("drift-agent-sym-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // An outline about y = 0: its upper half's left edge in two lines, its lower half's in
    // three, corners a millimetre or so from their twins; a rail in each half.
    let upper = [
        (100.0, 50.0),
        (60.0, 52.0),
        (0.0, 51.0),
        (-6.0, 20.0),
        (0.0, 0.3),
    ];
    let lower = [
        (100.4, -50.2),
        (61.0, -52.2),
        (0.0, -51.2),
        (-5.0, -21.0),
        (-6.5, -14.0),
        (0.0, 0.3),
    ];
    let mut entities = String::new();
    let mut line = |a: (f64, f64), b: (f64, f64)| {
        entities += &format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        );
    };
    for half in [&upper[..], &lower[..]] {
        for pair in half.windows(2) {
            line(pair[0], pair[1]);
        }
    }
    line(upper[0], lower[0]);
    line((20.0, 30.0), (40.0, 30.0));
    line((20.0, -30.1), (40.6, -30.0));
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("part.dxf"), dxf).unwrap();
    let insert = |extra: Value| {
        let mut s = Session::new().with_root(dir.clone());
        let mut a = json!({ "op": "insert_file", "path": "part.dxf", "simplify": true,
                            "picture": false });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let out = s.call("blocks", &a);
        let shapes: Vec<drift_core::Shape> = s
            .editor
            .doc
            .blocks()
            .next()
            .map(|(_, b)| b.items.iter().map(|i| i.shape).collect())
            .unwrap_or_default();
        (out, shapes)
    };
    // The same above and below, to the last place: every line's twin is there.
    let ends = |s: &drift_core::Shape| match *s {
        drift_core::Shape::Line { a, b } => [a, b],
        _ => panic!("a line: {s:?}"),
    };
    let twinned = |shapes: &[drift_core::Shape]| {
        shapes.iter().all(|s| {
            let [a, b] = ends(s).map(|p| drift_core::DVec2::new(p.x, -p.y));
            shapes.iter().any(|t| {
                let [c, d] = ends(t);
                (a.distance(c) < 1e-9 && b.distance(d) < 1e-9)
                    || (a.distance(d) < 1e-9 && b.distance(c) < 1e-9)
            })
        })
    };
    let (out, shapes) = insert(json!({}));
    assert!(!out.is_error, "{}", out.json);
    let made = &out.json["simplified"]["made_symmetric"];
    assert_eq!(
        (&made["about"]["y"], &made["kept"]),
        (&json!(0.0), &json!("top")),
        "{made}"
    );
    assert!(made["differed"].as_f64().unwrap() > 0.5, "{made}");
    assert_eq!(shapes.len(), 11, "{shapes:?}");
    assert!(twinned(&shapes), "{shapes:?}");
    assert_eq!(out.json["simplified"]["after"]["regions"], 1);
    // Told which half: the lower one, drawn in more lines.
    let (out, shapes) = insert(json!({ "keep": "bottom" }));
    assert_eq!(
        out.json["simplified"]["made_symmetric"]["kept"], "bottom",
        "{}",
        out.json
    );
    assert_eq!(shapes.len(), 13);
    assert!(twinned(&shapes));
    // Told to leave it: as drawn.
    let (out, shapes) = insert(json!({ "symmetric": false }));
    assert!(
        out.json["simplified"]["made_symmetric"].is_null(),
        "{}",
        out.json
    );
    assert_eq!(shapes.len(), 12);
    assert!(!twinned(&shapes));
    // A half it hasn't.
    let (out, _) = insert(json!({ "keep": "left" }));
    assert!(out.is_error, "{}", out.json);
    assert!(
        out.json["error"]
            .as_str()
            .unwrap()
            .contains("top or bottom"),
        "{}",
        out.json
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `set_scale` takes what the drawing is drawn by too, and keeps the drawing's own settings.
#[test]
fn set_scale_takes_a_style() {
    use drift_core::Standard;
    let mut s = Session::new();
    ok(
        &mut s,
        "set_scale",
        json!({ "scale": "1:50", "style": "architectural" }),
    );
    let style = s.editor.doc.draft_style();
    assert_eq!(
        (style.standard, style.scale),
        (Standard::Architectural, 50.0)
    );
    assert!(!style.brackets);
    ok(&mut s, "set_scale", json!({ "scale": 100 }));
    assert_eq!(s.editor.doc.draft_style().standard, Standard::Architectural);
    ok(&mut s, "set_scale", json!({ "scale": 100, "style": "iso" }));
    assert!(s.editor.doc.draft_style().brackets);
    let e = err(&mut s, "set_scale", json!({ "scale": 1, "style": "din" }));
    assert!(e.contains("architectural"), "{e}");
}

/// A sheet of several views lists them, and a block is made of the one asked for, about
/// its own middle.
#[test]
fn a_sheet_of_views_gives_a_block_of_the_one_asked_for() {
    let dir = std::env::temp_dir().join(format!("drift-agent-views-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        let side = |k: usize| {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            format!(
                "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
                a.0, a.1, b.0, b.1
            )
        };
        (0..4).map(side).collect::<String>()
    };
    // A front (top left), a side (top right, with a rail across it) and a plan (below).
    let mut entities = rect(1000.0, 500.0, 200.0, 100.0);
    entities += &rect(1400.0, 500.0, 80.0, 100.0);
    entities += "0\nLINE\n8\n0\n10\n1400\n20\n550\n11\n1480\n21\n550\n";
    entities += &rect(1000.0, 200.0, 200.0, 80.0);
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("sheet.dxf"), dxf).unwrap();
    let insert = |extra: Value| {
        let mut s = Session::new().with_root(dir.clone());
        let mut a = json!({ "op": "insert_file", "path": "sheet.dxf", "picture": false });
        a.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let out = s.call("blocks", &a);
        let block = s.editor.doc.blocks().next().map(|(_, b)| b.clone());
        (out, block)
    };
    // All of it: one block, and the views it holds, in reading order.
    let (out, block) = insert(json!({ "simplify": true }));
    assert!(!out.is_error, "{}", out.json);
    assert_eq!(block.unwrap().items.len(), 13);
    let views = out.json["views"].as_array().unwrap().clone();
    let curves: Vec<u64> = views
        .iter()
        .map(|v| v["curves"].as_u64().unwrap())
        .collect();
    assert_eq!(curves, [4, 5, 4], "{views:?}");
    assert!(
        views[0]["size"].as_str().unwrap().starts_with("200 × 100"),
        "{views:?}"
    );
    // The side: that view alone, named for it, its middle at the base point.
    let (out, block) = insert(json!({ "simplify": true, "view": 2 }));
    assert!(!out.is_error, "{}", out.json);
    let block = block.unwrap();
    assert_eq!(
        (block.name.as_str(), block.items.len()),
        ("sheet (view 2)", 5)
    );
    let mut b = drift_core::Bounds::EMPTY;
    for item in &block.items {
        let bounds = item.shape.bounds();
        b.include(bounds.min);
        b.include(bounds.max);
    }
    assert!((b.min + b.max).length() < 1e-9, "{b:?}");
    assert!(((b.max - b.min) - drift_core::DVec2::new(80.0, 100.0)).length() < 1e-9);
    // A view it hasn't, and a view without mending.
    let (out, _) = insert(json!({ "simplify": true, "view": 4 }));
    assert!(
        out.json["error"].as_str().unwrap().contains("3 view(s)"),
        "{}",
        out.json
    );
    let (out, _) = insert(json!({ "view": 1 }));
    assert!(
        out.json["error"]
            .as_str()
            .unwrap()
            .contains("goes with `simplify`"),
        "{}",
        out.json
    );
    // One view drawn far from the origin is a block about its own middle too.
    let far = format!(
        "0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
        rect(7000.0, 1700.0, 60.0, 30.0)
    );
    std::fs::write(dir.join("far.dxf"), far).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "far.dxf", "simplify": true, "picture": false }),
    );
    assert!(v["views"].is_null(), "{v}");
    let notes = v["notes"].as_array().unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.as_str().unwrap().contains("far from the origin")),
        "{v}"
    );
    let block = s.editor.doc.blocks().next().unwrap().1.clone();
    assert!(
        block
            .items
            .iter()
            .all(|i| i.shape.bounds().max.length() <= 40.0)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `outline` reduces a finely drawn file to its large parts as it comes in as a block.
#[test]
fn a_finely_drawn_file_comes_in_as_its_outline() {
    let dir = std::env::temp_dir().join(format!("drift-agent-outline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |a: (f64, f64), b: (f64, f64)| {
        format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        )
    };
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        (0..4)
            .map(|k| line(c[k], c[(k + 1) % 4]))
            .collect::<String>()
    };
    // A shade of forty ribs on a body.
    let mut entities = rect(0.0, 0.0, 200.0, 100.0) + &rect(0.0, -60.0, 200.0, 60.0);
    for k in 1..40 {
        let x = f64::from(k) * 5.0;
        entities += &line((x, 0.0), (x, 100.0));
    }
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("shade.dxf"), dxf).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "shade.dxf", "simplify": true, "outline": true, "symmetric": false, "picture": false }),
    );
    let done = &v["simplified"];
    assert_eq!(done["outlined"]["areas"], 41, "{v}");
    assert_eq!(done["outlined"]["areas_kept"], 2, "{v}");
    assert_eq!(done["after"]["regions"], 2, "{v}");
    // (Its four sides and the line between the shade and the body.)
    assert_eq!(s.editor.doc.blocks().next().unwrap().1.items.len(), 5);
    // It goes with mending, and `detail` is a part of the whole.
    let mut s = Session::new().with_root(dir.clone());
    let out = s.call(
        "blocks",
        &json!({ "op": "insert_file", "path": "shade.dxf", "outline": true }),
    );
    assert!(
        out.json["error"]
            .as_str()
            .unwrap()
            .contains("goes with `simplify`"),
        "{}",
        out.json
    );
    let out = s.call(
        "blocks",
        &json!({ "op": "insert_file", "path": "shade.dxf", "simplify": true, "outline": true, "detail": 0.9 }),
    );
    assert!(
        out.json["error"].as_str().unwrap().contains("`detail`"),
        "{}",
        out.json
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two edges drawn nearly along each other (a millimetre apart at most, over a long run)
/// close a strip between them that is no part of the thing: it is not numbered, listed or
/// filled, and the tool says there is one (#1002).
#[test]
fn a_sliver_between_two_edges_is_no_area() {
    let dir = std::env::temp_dir().join(format!("drift-agent-sliver-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |a: (f64, f64), b: (f64, f64)| {
        format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        )
    };
    // A plate 200 × 100, and a second top edge that leaves the first at its left end and is
    // a millimetre under it at its right.
    let c = [(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)];
    let mut entities: String = (0..4).map(|k| line(c[k], c[(k + 1) % 4])).collect();
    entities += &line((0.0, 100.0), (200.0, 99.0));
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("plate.dxf"), dxf).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    // (A tolerance under the strip's width: the two edges stay two.)
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "plate.dxf", "simplify": true, "tolerance": 0.01,
                "symmetric": false, "picture": false }),
    );
    assert_eq!(v["simplified"]["after"]["regions"], 2, "{v}");
    let listed = v["regions"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{v}");
    assert!(
        (listed[0]["area_mm2"].as_f64().unwrap() - 19900.0).abs() < 1.0,
        "{v}"
    );
    assert_eq!(v["slivers"]["count"], 1, "{v}");
    // Filled: the plate alone.
    let block = v["block"].as_str().unwrap().to_owned();
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "fill", "block": block, "fill": "silhouette", "picture": false }),
    );
    assert_eq!(v["fills"], 1, "{v}");
    // A thin part that is a part (a rail a fortieth of the plate's width) is an area.
    let mut entities: String = (0..4).map(|k| line(c[k], c[(k + 1) % 4])).collect();
    entities += &line((0.0, 95.0), (200.0, 95.0));
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n");
    std::fs::write(dir.join("rail.dxf"), dxf).unwrap();
    let mut s = Session::new().with_root(dir.clone());
    let v = ok(
        &mut s,
        "blocks",
        json!({ "op": "insert_file", "path": "rail.dxf", "simplify": true, "symmetric": false,
                "picture": false }),
    );
    assert_eq!(v["regions"].as_array().unwrap().len(), 2, "{v}");
    assert!(v["slivers"].is_null(), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Which half of a nearly symmetric file is kept, where none is asked for: the one that
/// leaves more closed areas, whichever was drawn in fewer curves (#1002).
#[test]
fn the_half_kept_is_the_one_that_leaves_more() {
    let dir = std::env::temp_dir().join(format!("drift-agent-half-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |a: (f64, f64), b: (f64, f64)| {
        format!(
            "0\nLINE\n8\n0\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a.0, a.1, b.0, b.1
        )
    };
    let rect = |x: f64, y: f64, w: f64, h: f64| {
        let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        (0..4)
            .map(|k| line(c[k], c[(k + 1) % 4]))
            .collect::<String>()
    };
    // A body about the x axis with a pad on each side. `open` is the side whose pad was
    // left open (three sides drawn): that half has fewer curves, and one area fewer.
    let file = |open: f64| {
        let mut e = rect(0.0, -50.0, 200.0, 100.0);
        for side in [1.0, -1.0] {
            let (near, far) = (side * 60.0, side * 80.0);
            e += &line((40.0, near), (40.0, far));
            e += &line((40.0, far), (160.0, far));
            e += &line((160.0, far), (160.0, near));
            if side != open {
                e += &line((160.0, near), (40.0, near));
            }
        }
        format!("0\nSECTION\n2\nENTITIES\n{e}0\nENDSEC\n0\nEOF\n")
    };
    for (name, open, kept) in [("a.dxf", 1.0, "bottom"), ("b.dxf", -1.0, "top")] {
        std::fs::write(dir.join(name), file(open)).unwrap();
        let mut s = Session::new().with_root(dir.clone());
        let v = ok(
            &mut s,
            "blocks",
            json!({ "op": "insert_file", "path": name, "simplify": true, "picture": false }),
        );
        assert_eq!(
            v["simplified"]["made_symmetric"]["kept"], kept,
            "{name}: {v}"
        );
        // Either way, both pads are closed.
        assert_eq!(v["regions"].as_array().unwrap().len(), 3, "{name}: {v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `list_constraints` takes a group of types, `distance` for every straight size however it is
/// stored, and refuses a name there isn't with the ones there are.
#[test]
fn constraints_are_listed_by_group_or_refused_by_name() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [
            { "type": "rectangle", "corner": [0, 0], "width": 900, "height": 400 },
            { "type": "circle", "center": [200, 200], "radius": 50 },
            { "type": "line", "from": [1000, 0], "to": [1300, 250] }
        ] }),
    );
    let made = &made["created"];
    let corner = |k: &str| made[0]["corners"][k].clone();
    let (sw, se, nw) = (
        corner("bottom_left"),
        corner("bottom_right"),
        corner("top_left"),
    );
    ok(
        &mut s,
        "add_dimensions",
        json!({ "dimensions": [
            { "type": "horizontal", "a": sw, "b": se },
            { "type": "vertical", "a": sw, "b": nw },
            { "type": "length", "line": made[2]["id"] },
            { "type": "radius", "curve": made[1]["id"] }
        ] }),
    );
    let mut count = |t: &str| {
        let v = ok(&mut s, "list_constraints", json!({ "type": t }));
        v["count"].as_u64().unwrap_or(0)
    };
    assert_eq!(count("horizontal_distance"), 1);
    assert_eq!(count("vertical_distance"), 1);
    assert_eq!(count("distance"), 3, "however each is stored");
    assert_eq!(count("dimension"), 4);
    assert!(count("relation") > 0 && count("horizontal") > 0);
    let e = err(&mut s, "list_constraints", json!({ "type": "distnace" }));
    assert!(
        e.contains("horizontal_distance") && e.contains("relation"),
        "{e}"
    );
    // Every type a drawing can have is one the filter knows.
    let all = ok(&mut s, "list_constraints", json!({}));
    for c in all["constraints"].as_array().into_iter().flatten() {
        let v = ok(&mut s, "list_constraints", json!({ "type": c["type"] }));
        assert!(v["count"].as_u64() > Some(0), "{c}");
    }
}

/// A line on a layer with a dashed line type is dashed in the picture of the model, under the
/// colours that say how well defined it is as without them.
#[test]
fn a_picture_shows_line_types() {
    let mut s = Session::new();
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Hidden", "line_type": "hidden" }] }),
    );
    for (layer, y) in [("Hidden", 0), ("Layer 1", 100)] {
        ok(
            &mut s,
            "add_geometry",
            json!({ "layer": layer, "items": [{ "type": "line", "from": [0, y], "to": [1000, y] }] }),
        );
    }
    for colours in [true, false] {
        let out = s.call(
            "render",
            &json!({ "region": [0, -50, 1000, 150], "width": 1000, "dof_colors": colours,
                     "labels": "none", "relations": false, "points": false }),
        );
        let png = out.image.expect("a picture");
        let map = tiny_skia::Pixmap::decode_png(&png).expect("a PNG");
        // How much of a line's length is paper.
        let paper = |y: u32| {
            let clear = |x: &u32| {
                map.pixel(*x, y)
                    .is_some_and(|p| p.red() > 200 && p.green() > 200)
            };
            (50..950).filter(clear).count()
        };
        // (Two of dash to one of gap, and the round ends of the dashes take some of that.)
        assert!((90..400).contains(&paper(150)), "{colours}: {}", paper(150));
        assert_eq!(paper(50), 0, "{colours}: the other line is unbroken");
    }
}

/// Changing one variable or layer returns that and what followed it, and how many others there
/// are; all of them on request, or when nothing is changed.
#[test]
fn a_change_returns_what_changed() {
    let mut s = Session::new();
    let names = |v: &Value, key: &str| -> Vec<String> {
        (v[key].as_array().into_iter().flatten())
            .filter_map(|x| x["name"].as_str().map(str::to_owned))
            .collect()
    };
    ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": 900 }, { "name": "H", "value": 2000 }, { "name": "Half", "value": "W/2" }] }),
    );
    let v = ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": 1000 }] }),
    );
    assert_eq!(names(&v, "variables"), ["W", "Half"], "{v}");
    assert_eq!(v["unchanged"], 1);
    let v = ok(&mut s, "set_variables", json!({}));
    assert_eq!(names(&v, "variables").len(), 3, "{v}");
    let v = ok(
        &mut s,
        "set_variables",
        json!({ "set": [{ "name": "W", "value": 1000 }], "all": true }),
    );
    assert_eq!(names(&v, "variables").len(), 3, "{v}");
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "A" }, { "name": "B" }, { "name": "C" }] }),
    );
    let v = ok(
        &mut s,
        "layers",
        json!({ "update": [{ "layer": "B", "name": "Bases" }] }),
    );
    assert_eq!(names(&v, "layers"), ["Bases"], "{v}");
    assert_eq!(v["unchanged"], 3, "{v}");
    let v = ok(&mut s, "layers", json!({ "current": "C" }));
    assert_eq!(
        names(&v, "layers").len(),
        2,
        "the new current layer and the last: {v}"
    );
    assert_eq!(names(&ok(&mut s, "layers", json!({})), "layers").len(), 4);
    let v = ok(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "A", "to": "top" }] }),
    );
    assert_eq!(
        names(&v, "layers").last().map(String::as_str),
        Some("A"),
        "{v}"
    );
}

/// An area whose fourth side is two lines end to end on another layer fills; in a drawing that
/// finds areas layer by layer it is refused, and the refusal says how to have it.
#[test]
fn an_area_closed_by_two_layers_fills_or_says_how() {
    let mut s = Session::new();
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Existing" }, { "name": "New" }] }),
    );
    let (left, right) = (15811.4, 16195.575);
    ok(
        &mut s,
        "add_geometry",
        json!({ "layer": "Existing", "items": [
            { "type": "line", "from": [left, 0], "to": [left, 2533.65] },
            { "type": "line", "from": [left, 2533.65], "to": [left, 2552.7] },
            { "type": "line", "from": [left, 2533.65], "to": [15000, 2533.65] }
        ] }),
    );
    ok(
        &mut s,
        "add_geometry",
        json!({ "layer": "New", "items": [
            { "type": "polyline", "points": [[left, 2552.7], [right, 2552.7], [right, 0], [left, 0]] }
        ] }),
    );
    let fill = json!({ "at": [16000, 1000], "kind": "solid" });
    ok(&mut s, "set_rules", json!({ "areas_by_layer": true }));
    let e = err(&mut s, "add_fill", fill.clone());
    assert!(e.contains("areas_by_layer"), "{e}");
    ok(&mut s, "set_rules", json!({ "areas_by_layer": false }));
    let v = ok(&mut s, "add_fill", fill);
    let area = v["area_mm2"].as_f64().unwrap_or(0.0);
    assert!((area - (right - left) * 2552.7).abs() < 1.0, "{v}");
}

/// Geometry drawn from a corner that an offset made gets a point of its own there, as it does
/// from a wall's: the offset's follow its source.
#[test]
fn geometry_never_shares_a_point_something_else_makes() {
    let mut s = Session::new();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, 0], "to": [0, 1000] }] }),
    );
    let ed = &mut s.editor;
    let line = ed.doc.iter().find(|(_, e)| !e.kind.is_point()).unwrap().0;
    ed.offset(line, 100.0, drift_core::DVec2::new(500.0, 500.0))
        .unwrap();
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [100, 0], "to": [600, 0] }] }),
    );
    let doc = &s.editor.doc;
    for p in doc.generated_entities() {
        assert!(doc.users_of(p).all(|c| doc.generated().contains(&c)));
    }
}
