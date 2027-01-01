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

/// A note's `[min_x, min_y, max_x, max_y]`.
fn bounds(note: &Value) -> [f64; 4] {
    let b = &note["bounds"];
    [num(&b[0]), num(&b[1]), num(&b[2]), num(&b[3])]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// A sheet with a view of the box at 1:10, its middle at (200, 150).
fn sheet(s: &mut Session) {
    ok(s, "set_scale", json!({ "scale": "1:10" }));
    ok(
        s,
        "sheets",
        json!({ "op": "create", "name": "Sheet 1", "paper": "A3" }),
    );
    ok(
        s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-300, -100, 700, 300], "scale": "1:10",
                "place": { "sheet": "Sheet 1", "at": [200, 150] } }),
    );
}

/// A note added by hand, on a sheet or in the model, is found: counted in the summary, listed
/// with the box it takes up, and by the view it shows in or points through.
#[test]
fn notes_added_by_hand_are_found() {
    let mut s = Session::new();
    let (_, corner) = boxed(&mut s);
    sheet(&mut s);
    // By hand: straight into the document.
    let note = drift_core::Annotation::Note {
        text: "EXTENDED END PANEL".into(),
        at: drift_core::DVec2::new(200.0, 100.0),
        leaders: Vec::new(),
        style: drift_core::NoteStyle::default(),
    };
    s.editor.doc.begin();
    s.editor.doc.add_annotation(note).expect("a note");
    s.editor.commit("Note");
    ok(
        &mut s,
        "notes",
        json!({ "op": "add", "sheet": "Sheet 1", "text": "FREE", "at": [300, 60] }),
    );
    ok(
        &mut s,
        "notes",
        json!({ "op": "add", "sheet": "Sheet 1", "view": "Front", "text": "THROUGH", "at": [120, 200], "leaders": [corner] }),
    );
    let info = ok(&mut s, "drawing_info", json!({}));
    assert_eq!(info["notes"]["in_model"], 1, "{info}");
    assert_eq!(info["notes"]["on_sheets"][0]["notes"], 2, "{info}");
    let sheets = ok(&mut s, "sheets", json!({ "op": "list" }));
    assert_eq!(sheets["sheets"][0]["notes"], 2, "{sheets}");
    let model = ok(&mut s, "notes", json!({ "op": "list" }));
    assert_eq!(model["notes"][0]["text"], "EXTENDED END PANEL", "{model}");
    assert_eq!(model["on_sheets"][0]["notes"], 2, "{model}");
    let b = bounds(&model["notes"][0]);
    // (Round its middle, longer than it is high, a few mm of paper high at 1:10.)
    assert!(
        near((b[0] + b[2]) / 2.0, 200.0) && near((b[1] + b[3]) / 2.0, 100.0),
        "{b:?}"
    );
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    assert!(w > 4.0 * h && (15.0..100.0).contains(&h), "{b:?}");
    // By view.
    let seen = |s: &mut Session, view: &str| {
        let v = ok(s, "notes", json!({ "op": "list", "view": view }));
        v["notes"].as_array().map(Vec::len)
    };
    assert_eq!(seen(&mut s, "Front"), Some(1));
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Away", "region": [5000, 0, 6000, 500] }),
    );
    assert_eq!(seen(&mut s, "Away"), Some(0));
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "list", "sheet": "Sheet 1", "view": "Front" }),
    );
    let texts: Vec<&Value> = (v["notes"].as_array().into_iter().flatten())
        .map(|n| &n["text"])
        .collect();
    assert_eq!(texts, [&json!("THROUGH")], "{v}");
}

/// Six callouts go in one left-aligned column, evenly spaced, in one undo step; one that is
/// then shortened keeps its left edge and its first line where they were.
#[test]
fn a_column_of_notes_stays_one_when_a_note_is_shortened() {
    for on_sheet in [false, true] {
        let mut s = Session::new();
        let (bottom, _) = boxed(&mut s);
        sheet(&mut s);
        let with = |mut v: Value| {
            if on_sheet {
                v["sheet"] = json!("Sheet 1");
            }
            v
        };
        // Paper mm to the notes' own: the model is at 1:10.
        let k = if on_sheet { 1.0 } else { 10.0 };
        let texts = [
            "PANEL",
            "ADJUSTABLE SHELF, TYPICAL",
            "BASE",
            "SCRIBE TO WALL\nBOTH SIDES",
            "BACK",
            "TOE KICK",
        ];
        let mut ids = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            let at = [(30.0 + 3.0 * i as f64) * k, (120.0 - 11.0 * i as f64) * k];
            let mut a = with(json!({ "op": "add", "text": text, "at": at, "leaders": [bottom] }));
            if on_sheet {
                a["view"] = json!("Front");
            }
            let v = ok(&mut s, "notes", a);
            let note = if on_sheet { &v["notes"][0] } else { &v["note"] };
            ids.push(note["id"].clone());
        }
        let steps = s.editor.history.recorded();
        let v = ok(
            &mut s,
            "notes",
            with(json!({ "op": "align", "ids": ids, "edge": "left", "x": 20.0 * k, "spacing": 5 })),
        );
        assert_eq!(s.editor.history.recorded(), steps + 1, "one undo step");
        let boxes: Vec<[f64; 4]> = (v["notes"].as_array().into_iter().flatten())
            .map(bounds)
            .collect();
        assert_eq!(boxes.len(), 6, "{v}");
        for (i, b) in boxes.iter().enumerate() {
            assert!(near(b[0], 20.0 * k), "{i}: {b:?}");
            if let Some(next) = boxes.get(i + 1) {
                assert!(near(b[1] - next[3], 5.0 * k), "{i}: {b:?} {next:?}");
            }
        }
        // The leaders still point at the bottom side.
        let tip = &v["notes"][1]["leaders"][0]["tip"];
        assert!(tip.is_array(), "{v}");
        // Shortened: the left edge and the top stay.
        let v = ok(
            &mut s,
            "notes",
            with(json!({ "op": "update", "id": ids[1], "text": "SHELF" })),
        );
        let note = if on_sheet { &v["notes"][0] } else { &v["note"] };
        let (was, now) = (boxes[1], bounds(note));
        assert!(
            near(now[0], was[0]) && near(now[3], was[3]),
            "{was:?} {now:?}"
        );
        assert!(now[2] < was[2] - k, "it is shorter: {was:?} {now:?}");
        // Held by its right edge when that is asked for.
        let v = ok(
            &mut s,
            "notes",
            with(json!({ "op": "update", "id": ids[1], "text": "ADJUSTABLE", "edge": "right" })),
        );
        let note = if on_sheet { &v["notes"][0] } else { &v["note"] };
        assert!(near(bounds(note)[2], now[2]), "{note}");
        // Two lined up by their right edges, on the first; evenly spaced they keep the outer
        // two where they are.
        let v = ok(
            &mut s,
            "notes",
            with(
                json!({ "op": "align", "ids": [ids[0], ids[2], ids[5]], "edge": "right", "spacing": "even" }),
            ),
        );
        let b: Vec<[f64; 4]> = (v["notes"].as_array().into_iter().flatten())
            .map(bounds)
            .collect();
        assert!(
            near(b[0][2], boxes[0][2]) && near(b[1][2], boxes[0][2]),
            "{b:?}"
        );
        assert!(near(b[0][1] - b[1][3], b[1][1] - b[2][3]), "{b:?}");
        let e = err(
            &mut s,
            "notes",
            with(json!({ "op": "align", "ids": [ids[0], ids[0]] })),
        );
        assert!(e.contains("twice"), "{e}");
    }
}

/// `at` places an edge of the text when one is named.
#[test]
fn a_note_is_placed_by_its_edge() {
    let mut s = Session::new();
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "VERIFY IN FIELD", "at": [10, 20], "edge": "left" }),
    );
    let b = bounds(&v["note"]);
    assert!(near(b[0], 10.0) && near((b[1] + b[3]) / 2.0, 20.0), "{v}");
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "update", "id": v["note"]["id"], "at": [10, 20], "edge": "right" }),
    );
    assert!(near(bounds(&v["note"])[2], 10.0), "{v}");
    // Turned a quarter, its left end is the lower one.
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "update", "id": v["note"]["id"], "at": [0, 0], "edge": "left", "angle": 90 }),
    );
    let b = bounds(&v["note"]);
    assert!(near(b[1], 0.0) && b[3] > 4.0 * b[2], "{v}");
}

/// A dimension or a note that every view showing what it is on cuts off says so, with the
/// view and the region that would hold it; one that a view shows whole doesn't.
#[test]
fn what_a_views_crop_cuts_off_is_said() {
    let mut s = Session::new();
    let (bottom, corner) = boxed(&mut s);
    ok(&mut s, "set_scale", json!({ "scale": "1:10" }));
    let dim = |s: &mut Session, off: f64| {
        ok(
            s,
            "add_dimensions",
            json!({ "dimensions": [{ "type": "length", "line": bottom, "driven": true, "label_offset": [0, off] }] }),
        )
    };
    // No views: nothing to say.
    assert!(dim(&mut s, -500.0)["cut_off"].is_null());
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "Front", "region": [-100, -200, 500, 300], "scale": "1:10" }),
    );
    let v = dim(&mut s, -100.0);
    assert!(v["cut_off"].is_null(), "it is all in the crop: {v}");
    let v = dim(&mut s, -400.0);
    let cut = &v["cut_off"][0];
    assert_eq!(cut["id"], v["added"][0]["id"], "{v}");
    assert_eq!(cut["views"][0]["name"], "Front", "{v}");
    assert!(
        cut["warning"].as_str().is_some_and(|w| w.contains("Front")),
        "{v}"
    );
    // The region it names holds it.
    ok(
        &mut s,
        "views",
        json!({ "op": "update", "view": "Front", "region": cut["views"][0]["region_that_holds_it"] }),
    );
    let id = cut["id"].clone();
    let v = ok(
        &mut s,
        "set_dimension",
        json!({ "id": id, "label_offset": [0, -400] }),
    );
    assert!(v["cut_off"].is_null(), "{v}");
    let v = ok(
        &mut s,
        "set_dimension",
        json!({ "id": id, "label_offset": [0, -900] }),
    );
    assert_eq!(v["cut_off"][0]["views"][0]["name"], "Front", "{v}");
    // A note, by what it points at.
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "add", "text": "SCRIBE", "at": [-2000, 100], "leaders": [corner] }),
    );
    assert_eq!(v["cut_off"][0]["id"], v["note"]["id"], "{v}");
    // A second view that shows it whole: nothing is lost.
    ok(
        &mut s,
        "views",
        json!({ "op": "create", "name": "All", "region": [-3000, -1500, 1000, 1000], "scale": "1:10" }),
    );
    let v = ok(
        &mut s,
        "notes",
        json!({ "op": "update", "id": v["note"]["id"], "text": "SCRIBE TO WALL" }),
    );
    assert!(v["cut_off"].is_null(), "{v}");
}
