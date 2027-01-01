//! The annotation kinds other than notes, through the tools.

use serde_json::{Value, json};

use super::*;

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

/// A plate 200 × 100 with two 10 mm holes and a sloping line beside it. Returns the ids by
/// name.
fn plate(s: &mut Session) -> Value {
    let made = ok(
        s,
        "add_geometry",
        json!({ "items": [
            { "type": "rectangle", "corner": [0, 0], "width": 200, "height": 100 },
            { "type": "circle", "center": [50, 50], "radius": 5 },
            { "type": "circle", "center": [150, 50], "radius": 5 },
            { "type": "line", "from": [300, 0], "to": [420, 10] },
            { "type": "line", "from": [500, -100], "to": [500, 300] }
        ]}),
    );
    let c = &made["created"];
    json!({
        "bottom": c[0]["sides"]["bottom"], "top": c[0]["sides"]["top"],
        "left": c[0]["sides"]["left"],
        "origin": c[0]["corners"]["bottom_left"], "far": c[0]["corners"]["top_right"],
        "hole": c[1]["id"], "other": c[2]["id"], "ramp": c[3]["id"], "axis": c[4]["id"],
    })
}

/// Every kind is made in one call, as one undo step, and comes back as what it is.
#[test]
fn each_kind_is_added_and_listed() {
    let mut s = Session::new();
    let p = plate(&mut s);
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "annotations",
        json!({ "op": "add", "items": [
            { "type": "centre_mark", "curve": p["hole"] },
            { "type": "centreline", "a": p["bottom"], "b": p["top"] },
            { "type": "hole_callout", "curve": p["hole"], "label_at": [80, 130] },
            { "type": "chamfer_callout", "line": p["left"] },
            { "type": "ordinate", "origin": p["origin"], "point": p["far"], "axis": "x" },
            { "type": "section", "from": [-50, 50], "to": [250, 50] },
            { "type": "section", "from": [100, -50], "to": [100, 150], "flip": true },
            { "type": "elevation", "at": [100, -200], "angle": 90 },
            { "type": "grid", "line": p["axis"] },
            { "type": "level", "at": p["far"], "datum": p["origin"], "prefix": "T.O. " },
            { "type": "coordinates", "at": [10, 20] },
            { "type": "slope", "line": p["ramp"], "show": "percent" }
        ]}),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let made = v["annotations"].as_array().cloned().unwrap_or_default();
    let types: Vec<&str> = made.iter().filter_map(|a| a["type"].as_str()).collect();
    assert_eq!(
        types,
        [
            "centre_mark",
            "centreline",
            "hole_callout",
            "chamfer_callout",
            "ordinate",
            "section",
            "section",
            "elevation",
            "grid",
            "level",
            "coordinates",
            "slope"
        ],
        "{v}"
    );
    // The callout's text where it was put, and the hole's own suffix.
    assert_eq!(made[2]["label_at"], json!([80.0, 130.0]), "{}", made[2]);
    assert_eq!(made[2]["suffix"], "THRU");
    // The far corner is 200 along from the origin.
    assert_eq!(made[4]["value"], 200.0, "{}", made[4]);
    // Sections take the next letters, the elevation the first number, the grid a name.
    assert_eq!(
        (&made[5]["label"], &made[6]["label"]),
        (&json!("A"), &json!("B"))
    );
    assert_eq!(
        (&made[6]["flip"], &made[7]["label"]),
        (&json!(true), &json!("1"))
    );
    assert!(
        made[8]["name"].as_str().is_some_and(|n| !n.is_empty()),
        "{}",
        made[8]
    );
    // The far corner stands 100 above the origin; the free point is where it is.
    assert_eq!(
        (&made[9]["value"], &made[9]["prefix"]),
        (&json!(100.0), &json!("T.O. "))
    );
    assert_eq!(
        made[9]["label_offset"][1], 0.0,
        "a level's text is at its own height"
    );
    assert_eq!(made[10]["value"], json!([10.0, 20.0]));
    // 10 up in 120 along.
    let rise = made[11]["rise_over_run"].as_f64().unwrap_or(f64::NAN);
    assert!((rise - 10.0 / 120.0).abs() < 1e-6, "{}", made[11]);
    assert_eq!(made[11]["show"], "percent");
    // All there, none of them a note, and listed again the same.
    assert_eq!(s.editor.doc.annotations().count(), 12);
    let listed = ok(&mut s, "annotations", json!({ "op": "list" }));
    assert_eq!(listed["annotations"], v["annotations"]);
    assert_eq!(
        ok(&mut s, "notes", json!({ "op": "list" }))["notes"],
        json!([])
    );
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.editor.doc.annotations().count(), 0);
}

/// One is changed by what its kind has, moved by its text, and deleted; what a kind has no
/// use for is refused.
#[test]
fn annotations_are_changed_and_deleted() {
    let mut s = Session::new();
    let p = plate(&mut s);
    let v = ok(
        &mut s,
        "annotations",
        json!({ "op": "add", "items": [
            { "type": "hole_callout", "curve": p["hole"] },
            { "type": "section", "from": [-50, 50], "to": [250, 50] },
            { "type": "grid", "line": p["axis"], "name": "C", "bubbles": "end" }
        ]}),
    );
    let id = |k: usize| v["annotations"][k]["id"].clone();
    assert_eq!(v["annotations"][2]["bubbles"], "end");
    let c = ok(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": id(0), "suffix": "", "label_at": [20, 90] }),
    );
    let hole = &c["annotations"][0];
    assert_eq!(
        (&hole["suffix"], &hole["label_at"]),
        (&json!(""), &json!([20.0, 90.0]))
    );
    let c = ok(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": id(1), "label": "AA", "sheet": "A-301", "flip": true }),
    );
    let mark = &c["annotations"][0];
    assert_eq!(
        (&mark["label"], &mark["sheet"], &mark["flip"]),
        (&json!("AA"), &json!("A-301"), &json!(true))
    );
    assert_eq!(mark["from"], json!([-50.0, 50.0]), "the rest stays");
    let c = ok(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": id(2), "name": "D", "bubbles": "both" }),
    );
    assert_eq!(c["annotations"][0]["name"], "D");
    let e = err(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": id(2), "flip": true }),
    );
    assert!(e.contains("no `flip`"), "{e}");
    let e = err(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": id(1), "label_at": [0, 0] }),
    );
    assert!(e.contains("no text to place"), "{e}");
    ok(
        &mut s,
        "annotations",
        json!({ "op": "delete", "ids": [id(0), id(1)] }),
    );
    assert_eq!(s.editor.doc.annotations().count(), 1);
}

/// What can't be is refused, with which item, and nothing of the call is kept.
#[test]
fn a_bad_item_fails_the_whole_call() {
    let mut s = Session::new();
    let p = plate(&mut s);
    for (item, said) in [
        (
            json!({ "type": "centre_mark", "curve": p["bottom"] }),
            "isn't a circle",
        ),
        (json!({ "type": "slope", "line": p["hole"] }), "a line"),
        (
            json!({ "type": "ordinate", "origin": p["origin"], "point": p["far"], "axis": "z" }),
            "x or y",
        ),
        (json!({ "type": "grid", "line": p["hole"] }), "isn't a line"),
        (json!({ "type": "cloud" }), "unknown type"),
        (json!({ "type": "note" }), "notes tool"),
    ] {
        let e = err(
            &mut s,
            "annotations",
            json!({ "op": "add", "items": [{ "type": "centre_mark", "curve": p["hole"] }, item] }),
        );
        assert!(e.contains("items[1]") && e.contains(said), "{said}: {e}");
        assert_eq!(s.editor.doc.annotations().count(), 0, "{said}");
    }
    // A note isn't this tool's to change.
    let note = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "A", "at": [0, 0] }),
    );
    let e = err(
        &mut s,
        "annotations",
        json!({ "op": "delete", "ids": [note["note"]["id"]] }),
    );
    assert!(e.contains("notes tool"), "{e}");
}

/// A mark linked to a view says what its flag reads: the view's number and its sheet's.
#[test]
fn a_linked_mark_says_what_its_flag_reads() {
    let mut s = Session::new();
    plate(&mut s);
    for number in ["A-101", "A-103"] {
        ok(
            &mut s,
            "sheets",
            json!({ "op": "create", "name": number, "fields": { "number": number } }),
        );
    }
    for name in ["Plan", "Side Section"] {
        ok(
            &mut s,
            "views",
            json!({ "op": "create", "name": name, "region": [0, 0, 200, 100], "place": { "sheet": "A-103" } }),
        );
    }
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Loose", "region": [0, 0, 200, 100] }),
    );
    let v = ok(
        &mut s,
        "annotations",
        json!({ "op": "add", "items": [
            { "type": "section", "from": [100, -20], "to": [100, 120], "view": "Side Section" },
            { "type": "elevation", "at": [-50, 50], "angle": 0, "view": "Plan" },
            { "type": "section", "from": [50, -20], "to": [50, 120], "label": "B", "sheet": "7" },
            { "type": "elevation", "at": [-50, 80], "angle": 0, "label": "4" }
        ] }),
    );
    let reads: Vec<&Value> = (v["annotations"].as_array().into_iter().flatten())
        .map(|a| &a["reads"])
        .collect();
    assert_eq!(
        reads,
        [
            &json!("2 / A-103"),
            &json!("1 / A-103"),
            &json!("B / 7"),
            &json!("4")
        ],
        "{v}"
    );
    assert!(v["note"].is_null(), "{v}");
    // To a view that is on no sheet, there is nothing for it to read, and it says so.
    let v = ok(
        &mut s,
        "annotations",
        json!({ "op": "update", "id": v["annotations"][0]["id"], "view": "Loose" }),
    );
    assert!(
        v["note"].as_str().is_some_and(|n| n.contains("no sheet")),
        "{v}"
    );
}
