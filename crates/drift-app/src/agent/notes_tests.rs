//! Notes through the tools: in the model and on a sheet.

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

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// A 400 × 200 box. Returns its bottom side and its bottom left corner.
fn boxed(s: &mut Session) -> (Value, Value) {
    let made = ok(
        s,
        "add_geometry",
        json!({ "items": [{ "type": "rectangle", "corner": [0, 0], "width": 400, "height": 200 }] }),
    );
    let part = &made["created"][0];
    (
        part["sides"]["bottom"].clone(),
        part["corners"]["bottom_left"].clone(),
    )
}

/// A note with a leader to a curve is a real note: its text where it was put, its tip on
/// the curve, following it when the curve moves; one undo step.
#[test]
fn a_model_note_with_a_leader_follows_what_it_points_at() {
    let mut s = Session::new();
    let (bottom, corner) = boxed(&mut s);
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "LIGHTBOX, TYP.", "at": [-300, 100],
                "leaders": [bottom, { "to": corner, "end": "dot" }], "frame": "box", "bold": true }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let note = &v["note"];
    let id = note["id"].clone();
    assert!(id.as_str().is_some_and(|i| i.starts_with('n')), "{note}");
    assert_eq!(
        (&note["text"], &note["at"]),
        (&json!("LIGHTBOX, TYP."), &json!([-300.0, 100.0]))
    );
    assert_eq!(
        (&note["frame"], &note["bold"]),
        (&json!("box"), &json!(true))
    );
    let leaders = note["leaders"].as_array().cloned().unwrap_or_default();
    assert_eq!(leaders.len(), 2, "{note}");
    // The spot on the bottom side nearest the text is its left end.
    assert_eq!(leaders[0]["tip"], json!([0.0, 0.0]), "{note}");
    assert_eq!(
        (&leaders[0]["end"], &leaders[1]["end"]),
        (&json!("arrow"), &json!("dot"))
    );
    assert_eq!(s.editor.doc.annotations().count(), 1);
    assert_eq!(s.editor.doc.texts().count(), 0, "a note, not lettering");
    // The box moves: the tips go with it.
    let all: Vec<String> = (s.editor.doc.iter())
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| id.to_string())
        .collect();
    ok(
        &mut s,
        "transform",
        json!({ "op": "move", "ids": all, "by": [0, 50] }),
    );
    let listed = ok(&mut s, "notes", json!({ "op": "list" }));
    assert_eq!(
        listed["notes"][0]["leaders"][0]["tip"],
        json!([0.0, 50.0]),
        "{listed}"
    );
    // Changed: only what is named.
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "update", "id": id, "text": "LIGHTBOX", "at": [-250, 300], "frame": "none" }),
    );
    let note = &v["note"];
    assert_eq!(
        (&note["text"], &note["at"]),
        (&json!("LIGHTBOX"), &json!([-250.0, 300.0]))
    );
    assert!(note["frame"].is_null() && note["bold"] == true, "{note}");
    assert_eq!(
        note["leaders"].as_array().map(Vec::len),
        Some(2),
        "its leaders stay"
    );
    ok(&mut s, "notes", json!({ "op": "delete", "ids": [id] }));
    assert_eq!(s.editor.doc.annotations().count(), 0);
}

/// A note without a leader stands where it is put; one to a place that isn't a note's, or
/// with an end no leader has, is refused and nothing is made.
#[test]
fn a_plain_note_and_what_is_refused() {
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "VERIFY IN FIELD", "at": [10, 20], "height": 3.5, "wrap": 40 }),
    );
    let note = &v["note"];
    assert_eq!(note["at"], json!([10.0, 20.0]));
    assert_eq!(
        (&note["height"], &note["wrap"]),
        (&json!(3.5), &json!(40.0))
    );
    assert_eq!(note["leaders"], json!([]));
    let e = err(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "A", "at": [0, 0], "leaders": [{ "to": [5, 5], "end": "spear" }] }),
    );
    assert!(e.contains("unknown leader end"), "{e}");
    let e = err(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "A", "at": [0, 0], "leaders": ["e999"] }),
    );
    assert!(e.contains("does not exist"), "{e}");
    let e = err(
        &mut s,
        "notes",
        json!({ "op": "update", "id": "n999", "text": "B" }),
    );
    assert!(e.contains("does not exist"), "{e}");
    assert_eq!(s.editor.doc.annotations().count(), 1);
}

/// On a sheet a note is the sheet's own: placed on the paper, its leader through a view to
/// the model, or to a place on the paper.
#[test]
fn a_sheet_note_points_through_a_view_or_at_the_paper() {
    let mut s = Session::new();
    let (_, corner) = boxed(&mut s);
    ok(
        &mut s,
        "sheets",
        json!({ "op": "create", "name": "Sheet 1", "paper": "A3" }),
    );
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -100, 500, 300], "scale": "1:10" }),
    );
    ok(
        &mut s,
        "sheets",
        json!({ "op": "place", "sheet": "Sheet 1", "view": "Front", "at": [200, 150] }),
    );
    let steps = s.editor.history.recorded();
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "sheet": "Sheet 1", "view": "Front", "text": "SCRIBE TO WALL",
                "at": [120, 200], "leaders": [corner] }),
    );
    assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
    let note = &v["notes"][0];
    let id = note["id"].clone();
    assert_eq!(
        (&note["text"], &note["at"]),
        (&json!("SCRIBE TO WALL"), &json!([120.0, 200.0]))
    );
    // The corner (0, 0) through the view: 200 - 200/10, 150 - 100/10.
    let tip = &note["leaders"][0]["tip"];
    assert!(
        (num(&tip[0]) - 180.0).abs() < 1e-6 && (num(&tip[1]) - 140.0).abs() < 1e-6,
        "{note}"
    );
    assert_eq!(note["leaders"][0]["through_view"], 0);
    assert_eq!(s.editor.doc.annotations().count(), 0, "not the model's");
    // To the paper.
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "sheet": "Sheet 1", "text": "SEE SPEC", "at": [300, 60],
                "leaders": [{ "to": [340, 40], "end": "none" }] }),
    );
    assert_eq!(v["notes"][0]["leaders"][0]["on"], "paper", "{v}");
    assert_eq!(v["notes"][0]["leaders"][0]["end"], "none");
    // Into the model with no view to see it through.
    let e = err(
        &mut s,
        "notes",
        json!({ "op": "add", "sheet": "Sheet 1", "text": "A", "at": [0, 0], "leaders": [corner] }),
    );
    assert!(e.contains("which view"), "{e}");
    let listed = ok(&mut s, "notes", json!({ "op": "list", "sheet": "Sheet 1" }));
    assert_eq!(
        listed["notes"].as_array().map(Vec::len),
        Some(2),
        "{listed}"
    );
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "update", "sheet": "Sheet 1", "id": id, "text": "SCRIBE", "at": [110, 210], "mask": true }),
    );
    let note = &v["notes"][0];
    assert_eq!(
        (&note["text"], &note["at"], &note["mask"]),
        (&json!("SCRIBE"), &json!([110.0, 210.0]), &json!(true))
    );
    ok(
        &mut s,
        "notes",
        json!({ "op": "delete", "sheet": "Sheet 1", "ids": [id] }),
    );
    let listed = ok(&mut s, "notes", json!({ "op": "list", "sheet": "Sheet 1" }));
    assert_eq!(listed["notes"].as_array().map(Vec::len), Some(1));
    // The picture of the sheet has the note in it.
    let out = s.call("render", &json!({ "sheet": "Sheet 1" }));
    assert!(!out.is_error && out.image.is_some(), "{}", out.json);
}
