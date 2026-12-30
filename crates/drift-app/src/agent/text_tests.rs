//! Text through the tools: its font, changing it, moving it with geometry, and its layer.

use serde_json::{Value, json};

use super::*;

/// A font that comes with Drift, so these read the same on every computer.
const FONT: &str = "Inter";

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

fn xy(v: &Value) -> (f64, f64) {
    (
        v[0].as_f64().unwrap_or(f64::NAN),
        v[1].as_f64().unwrap_or(f64::NAN),
    )
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn listed(s: &mut Session, id: &str) -> Value {
    ok(s, "list_texts", json!({ "ids": [id] }))["texts"][0].clone()
}

/// Eight centred texts in a font: a new height and a move keep the font, each in one step.
#[test]
fn lettering_keeps_its_font_through_a_new_height_and_a_move() {
    let mut s = Session::new();
    let mut ids = Vec::new();
    for k in 0..8 {
        let v = ok(
            &mut s,
            "add_text",
            json!({ "text": "MADE WITH LOVE", "at": [f64::from(k) * 400.0, 0.0], "height": 50.8,
                    "align": "center", "font": FONT.to_lowercase() }),
        );
        assert_eq!(v["font"], FONT, "the family's own spelling: {v}");
        assert!(v["font_missing"].is_null(), "{v}");
        assert!(v["bounds"].is_array(), "its letters' box: {v}");
        ids.push(v["id"].as_str().unwrap_or_default().to_owned());
    }
    let steps = s.editor.history.recorded();
    let v = ok(&mut s, "edit_text", json!({ "ids": ids, "height": 44.45 }));
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    for t in v["texts"].as_array().into_iter().flatten() {
        assert_eq!((&t["font"], &t["height"]), (&json!(FONT), &json!(44.45)));
        assert_eq!(t["align"], "center", "{t}");
    }
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": ids, "by": [0, 3.175] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 2, "one undo step");
    assert_eq!(v["texts"].as_array().map(Vec::len), Some(8), "{v}");
    let third = listed(&mut s, &ids[2]);
    assert_eq!(xy(&third["at"]), (800.0, 3.175), "{third}");
    assert_eq!(third["font"], FONT);
    // Bold and italic, and back.
    ok(
        &mut s,
        "edit_text",
        json!({ "ids": [ids[0]], "bold": true, "italic": true }),
    );
    let first = listed(&mut s, &ids[0]);
    assert_eq!(
        (&first["bold"], &first["italic"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(first["font"], FONT, "{first}");
    ok(&mut s, "undo", json!({}));
    assert_eq!(listed(&mut s, &ids[0])["bold"], false);
}

/// A font that isn't there is refused, not swapped for another, and nothing is made.
#[test]
fn a_font_that_is_not_there_is_refused() {
    let mut s = Session::new();
    let e = err(
        &mut s,
        "add_text",
        json!({ "text": "A", "at": [0, 0], "font": "Inter Of No Such Kind" }),
    );
    assert!(e.contains("isn't in this drawing or installed"), "{e}");
    assert!(e.contains("\"Inter\""), "the names near it: {e}");
    assert_eq!(s.editor.doc.texts().count(), 0);
    let made = ok(&mut s, "add_text", json!({ "text": "A", "at": [0, 0] }));
    assert_eq!(made["font"], "sans", "{made}");
    let e = err(
        &mut s,
        "edit_text",
        json!({ "ids": [made["id"]], "font": "Inter Of No Such Kind" }),
    );
    assert!(e.contains("nothing was changed"), "{e}");
    assert_eq!(listed(&mut s, "t1")["font"], "sans");
}

#[test]
fn edit_text_changes_only_what_is_named() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "add_text",
        json!({ "text": "One", "at": [10, 20], "height": 30, "angle": 15, "font": "mono" }),
    );
    let id = made["id"].clone();
    let v = ok(
        &mut s,
        "edit_text",
        json!({ "ids": [id], "text": "Two\nlines", "at": [50, 60], "line_spacing": 2, "wrap": 400 }),
    );
    let t = &v["texts"][0];
    assert_eq!(t["text"], "Two\nlines");
    assert_eq!(xy(&t["at"]), (50.0, 60.0));
    assert_eq!((&t["height"], &t["angle"]), (&json!(30.0), &json!(15.0)));
    assert_eq!(
        (&t["font"], &t["line_spacing"]),
        (&json!("mono"), &json!(2.0))
    );
    assert_eq!(t["wrap"], 400.0);
    let v = ok(&mut s, "edit_text", json!({ "ids": [id], "wrap": null }));
    assert!(v["texts"][0]["wrap"].is_null(), "{v}");
    // Nothing named, a height of nothing, or one place for two texts.
    let e = err(&mut s, "edit_text", json!({ "ids": [id] }));
    assert!(e.contains("nothing to change"), "{e}");
    let e = err(&mut s, "edit_text", json!({ "ids": [id], "height": 0 }));
    assert!(e.contains("more than 0"), "{e}");
    let other = ok(&mut s, "add_text", json!({ "text": "B", "at": [0, 0] }))["id"].clone();
    let e = err(
        &mut s,
        "edit_text",
        json!({ "ids": [id, other], "at": [1, 1] }),
    );
    assert!(e.contains("transform"), "{e}");
    let e = err(&mut s, "edit_text", json!({ "ids": ["e1"], "bold": true }));
    assert!(e.contains("text id"), "{e}");
}

/// Text turns, scales and mirrors as geometry does, alone or with it.
#[test]
fn transform_takes_texts_with_or_without_curves() {
    let mut s = Session::new();
    let line = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, 0], "to": [100, 0] }] }),
    )["created"][0]["id"]
        .clone();
    let t = ok(
        &mut s,
        "add_text",
        json!({ "text": "Shelf", "at": [100, 0], "height": 10 }),
    )["id"]
        .clone();
    // Together, by one move.
    ok(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": [line, t], "by": [0, 50] }),
    );
    assert_eq!(xy(&listed(&mut s, "t1")["at"]), (100.0, 50.0));
    let moved = ok(&mut s, "list_entities", json!({ "ids": [line] }));
    assert!(moved.to_string().contains("50"), "{moved}");
    // A quarter turn about the origin.
    ok(
        &mut s,
        "transform",
        json!({ "op": "rotate", "ids": [t], "angle": 90, "about": [0, 0] }),
    );
    let now = listed(&mut s, "t1");
    let (x, y) = xy(&now["at"]);
    assert!(near(x, -50.0) && near(y, 100.0), "{now}");
    assert_eq!(now["angle"], 90.0);
    // Twice the size about the origin: the height too.
    ok(
        &mut s,
        "transform",
        json!({ "op": "scale", "ids": [t], "factor": 2, "about": [0, 0] }),
    );
    let now = listed(&mut s, "t1");
    assert_eq!(xy(&now["at"]), (-100.0, 200.0));
    assert_eq!(now["height"], 20.0);
    let e = err(
        &mut s,
        "transform",
        json!({ "op": "scale", "ids": [t], "factor": [2, 1] }),
    );
    assert!(e.contains("one factor"), "{e}");
    // A copy, moved: the first stays.
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": [t], "by": [500, 0], "copy": true }),
    );
    assert_eq!(v["texts"], json!(["t2"]), "{v}");
    assert_eq!(xy(&listed(&mut s, "t1")["at"]), (-100.0, 200.0));
    assert_eq!(xy(&listed(&mut s, "t2")["at"]), (400.0, 200.0));
    // An array isn't for text.
    let e = err(
        &mut s,
        "transform",
        json!({ "op": "linear_array", "ids": [t], "count": 3, "by": [10, 0] }),
    );
    assert!(e.contains("can't be arrayed"), "{e}");
}

/// A mirrored text is a copy on the far side that still reads forwards.
#[test]
fn a_mirrored_text_reads_forwards_on_the_far_side() {
    let mut s = Session::new();
    let axis = ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "line", "from": [0, -100], "to": [0, 100] }] }),
    )["created"][0]["id"]
        .clone();
    ok(
        &mut s,
        "add_text",
        json!({ "text": "LEFT", "at": [-200, 0], "height": 20, "align": "center" }),
    );
    let was = listed(&mut s, "t1");
    let v = ok(
        &mut s,
        "transform",
        json!({ "op": "mirror", "ids": ["t1"], "axis": axis, "keep_original": false }),
    );
    assert_eq!(v["created_texts"], json!(["t2"]), "{v}");
    assert_eq!(s.editor.doc.texts().count(), 1, "the original went");
    let now = listed(&mut s, "t2");
    assert_eq!(now["angle"], was["angle"], "it isn't turned round");
    // The middle of its letters is where the mirror puts it.
    let mid = |t: &Value| {
        let b = |k: usize| t["bounds"][k].as_f64().unwrap_or(f64::NAN);
        ((b(0) + b(2)) / 2.0, (b(1) + b(3)) / 2.0)
    };
    let ((x0, y0), (x1, y1)) = (mid(&was), mid(&now));
    assert!(near(x1, -x0) && near(y1, y0), "{was} -> {now}");
}

/// A text goes onto another layer by its id, and a layer above or below another.
#[test]
fn texts_change_layer_and_layers_change_order() {
    let mut s = Session::new();
    let made = ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Lettering" }, { "name": "Lightbox" }] }),
    );
    let names = |v: &Value| -> Vec<String> {
        (v["layers"].as_array().into_iter().flatten())
            .map(|l| l["name"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let first = names(&made)[0].clone();
    assert_eq!(names(&made)[1..], ["Lettering", "Lightbox"], "{made}");
    let t = ok(&mut s, "add_text", json!({ "text": "SIGN", "at": [0, 0] }))["id"].clone();
    ok(
        &mut s,
        "layers",
        json!({ "assign": { "layer": "Lettering", "ids": [t] } }),
    );
    let on = listed(&mut s, "t1")["layer"].to_string();
    assert!(on.contains("Lettering"), "{on}");
    let only = ok(&mut s, "list_texts", json!({ "layer": "Lightbox" }));
    assert_eq!(only["count"], 0, "{only}");
    // The lettering over the lightbox.
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lettering", "above": "Lightbox" }] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    assert_eq!(names(&v), [first.as_str(), "Lightbox", "Lettering"], "{v}");
    let v = ok(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lettering", "below": "Lightbox" }] }),
    );
    assert_eq!(names(&v), [first.as_str(), "Lettering", "Lightbox"], "{v}");
    let v = ok(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lightbox", "to": "bottom" }] }),
    );
    assert_eq!(names(&v)[0], "Lightbox", "{v}");
    let e = err(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lightbox", "above": "Lightbox" }] }),
    );
    assert!(e.contains("itself"), "{e}");
    let e = err(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lightbox" }] }),
    );
    assert!(e.contains("above"), "{e}");
}

/// A text on a locked layer isn't changed or moved.
#[test]
fn a_text_on_a_locked_layer_stays() {
    let mut s = Session::new();
    ok(&mut s, "add_text", json!({ "text": "A", "at": [0, 0] }));
    let layer = s.editor.doc.current_layer().to_string();
    ok(
        &mut s,
        "layers",
        json!({ "update": [{ "layer": layer, "locked": true }] }),
    );
    let e = err(&mut s, "edit_text", json!({ "ids": ["t1"], "bold": true }));
    assert!(e.contains("locked"), "{e}");
    let e = err(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": ["t1"], "by": [1, 1] }),
    );
    assert!(e.contains("locked"), "{e}");
}

/// `within` finds texts by the box of their letters.
#[test]
fn list_texts_finds_texts_in_a_region() {
    let mut s = Session::new();
    ok(
        &mut s,
        "add_text",
        json!({ "text": "HERE", "at": [0, 0], "height": 10 }),
    );
    ok(
        &mut s,
        "add_text",
        json!({ "text": "THERE", "at": [1000, 0], "height": 10 }),
    );
    let v = ok(&mut s, "list_texts", json!({ "within": [-5, -5, 200, 50] }));
    assert_eq!(v["count"], 1, "{v}");
    let t = &v["texts"][0];
    assert_eq!(t["text"], "HERE");
    let (w, h) = xy(&t["size"]);
    assert!(w > 20.0 && w < 60.0 && h > 8.0 && h < 12.0, "{t}");
    assert_eq!(ok(&mut s, "list_texts", json!({}))["count"], 2);
}

/// A script's text takes a font, bold and italic, and says which texts it made.
#[test]
fn a_script_sets_text_in_a_font_and_returns_its_id() {
    let mut s = Session::new();
    let out = s.call(
        "run_script",
        &json!({ "script": "text \"OPEN\" at 0,0 height 50 align centre font \"Inter\" bold\ntext \"late\" at 0,-100 height 20 font mono italic" }),
    );
    assert!(!out.is_error, "{}", out.json);
    let texts = out.json["texts"].as_array().cloned().unwrap_or_default();
    assert_eq!(texts.len(), 2, "{}", out.json);
    assert_eq!(texts[0]["id"], "t1");
    assert!(texts[0]["bounds"].is_array(), "{}", out.json);
    let first = listed(&mut s, "t1");
    assert_eq!(
        (&first["font"], &first["bold"]),
        (&json!("Inter"), &json!(true))
    );
    let second = listed(&mut s, "t2");
    assert_eq!(
        (&second["font"], &second["italic"], &second["bold"]),
        (&json!("mono"), &json!(true), &json!(false))
    );
}

/// How many dark pixels a picture of `region` has.
fn dark_pixels(s: &mut Session, region: [f64; 4]) -> usize {
    let out = s.call(
        "render",
        &json!({ "region": region, "width": 400, "dimensions": false, "relations": false,
                 "labels": "none", "dof_colors": false, "points": false }),
    );
    assert!(!out.is_error, "{}", out.json);
    let img = tiny_skia::Pixmap::decode_png(&out.image.expect("an image")).expect("decodes");
    (img.pixels().iter())
        .filter(|p| u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue()) < 240)
        .count()
}

/// A fill on a layer above a text's covers the text in the picture, as it does in Drift;
/// with the layers the other way up the text shows.
#[test]
fn render_draws_a_fill_on_a_higher_layer_over_text() {
    let mut s = Session::new();
    assert!(s.editor.doc.rules().stacked_fills, "fills cover by default");
    ok(
        &mut s,
        "layers",
        json!({ "create": [{ "name": "Lettering" }, { "name": "Lightbox" }] }),
    );
    ok(
        &mut s,
        "add_text",
        json!({ "text": "SIGN", "at": [100, 40], "height": 40, "layer": "Lettering" }),
    );
    ok(
        &mut s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 400, "height": 120 }],
                "layer": "Lightbox" }),
    );
    ok(
        &mut s,
        "add_fill",
        json!({ "at": [10, 10], "kind": "solid", "color": "#ffd060", "opacity": 1, "layer": "Lightbox" }),
    );
    // Well inside the box, so its outline isn't in the picture.
    let inside = [80.0, 30.0, 320.0, 90.0];
    assert_eq!(dark_pixels(&mut s, inside), 0, "the fill covers the text");
    ok(
        &mut s,
        "layers",
        json!({ "reorder": [{ "layer": "Lettering", "above": "Lightbox" }] }),
    );
    assert!(
        dark_pixels(&mut s, inside) > 200,
        "the text is over the fill"
    );
}
