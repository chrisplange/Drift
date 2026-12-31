//! `trace_image` (#983): an assistant reviewing Drift's trace of a picture, and handing
//! back line work of its own.

use drift_core::{DVec2, EntityKind, UnderlayId};
use drift_edit::trace::TraceOrigin;
use serde_json::{Value, json};

use super::*;

fn ok(s: &mut Session, args: Value) -> (Value, Option<Vec<u8>>) {
    let out = s.call("trace_image", &args);
    assert!(!out.is_error, "trace_image failed: {}", out.json);
    (out.json, out.image)
}

fn err(s: &mut Session, args: Value) -> String {
    let out = s.call("trace_image", &args);
    assert!(out.is_error, "trace_image should have failed: {}", out.json);
    out.json["error"].as_str().unwrap_or_default().to_owned()
}

/// A drawing of a box, 320 × 220 pixels, as it might be scanned: the box (its top edge
/// broken by a gap), a dimension line under it with a tick at each end, and a mark beside
/// it standing for lettering.
fn scan() -> Vec<u8> {
    let (w, h) = (320u32, 220u32);
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    let mut ink = |x: std::ops::RangeInclusive<u32>, y: std::ops::RangeInclusive<u32>| {
        for py in y {
            for px in x.clone() {
                let i = ((py * w + px) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
    };
    // The box, from (40, 30) to (240, 130); its top edge in two parts.
    ink(40..=120, 29..=31);
    ink(160..=240, 29..=31);
    ink(40..=240, 129..=131);
    ink(39..=41, 30..=130);
    ink(239..=241, 30..=130);
    // The dimension line, with its ticks.
    ink(40..=240, 169..=171);
    ink(39..=41, 155..=185);
    ink(239..=241, 155..=185);
    // The mark standing for lettering: an L.
    ink(279..=281, 40..=90);
    ink(280..=310, 89..=91);
    drift_io::picture::png_file(w, h, &rgba, None)
}

/// A session with the scan placed 160 mm wide (half a millimetre a pixel).
fn with_scan() -> (Session, UnderlayId) {
    let mut s = Session::new();
    let picture = drift_io::picture::read_picture(&scan()).unwrap();
    let id = (s.editor)
        .place_picture("scan.png", picture, DVec2::new(0.0, 0.0), 160.0)
        .unwrap();
    (s, id)
}

/// The ids of the curves an answer lists whose ends both lie where `inside` says.
fn ids(curves: &Value, inside: impl Fn(f64, f64) -> bool) -> Vec<u64> {
    let at = |v: &Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());
    (curves.as_array().unwrap().iter())
        .filter(|c| {
            let (from, to) = (at(&c["from"]), at(&c["to"]));
            inside(from.0, from.1) && inside(to.0, to.1)
        })
        .map(|c| c["id"].as_u64().unwrap())
        .collect()
}

fn lines(s: &Session) -> usize {
    let all = s.editor.doc.iter();
    all.filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }))
        .count()
}

/// The issue's own test: the assistant is shown Drift's trace of a scan with a dimension
/// line and lettering in it, says which curves go and which two are one, and the preview
/// is that; an id that isn't there changes nothing; kept, it is one undo step.
#[test]
fn a_review_deletes_and_joins_by_id() {
    let (mut s, id) = with_scan();
    let (seen, image) = ok(&mut s, json!({ "action": "review" }));
    assert_eq!(seen["picture"], id.to_string());
    assert_eq!(seen["size"], json!([320, 220]));
    // One image: the picture, and beside it the trace over the picture.
    let image = drift_io::picture::read_picture(&image.expect("an image")).unwrap();
    assert_eq!((image.width, image.height), (656, 220));
    let curves = &seen["curves"];
    let all = curves.as_array().unwrap().len();
    // The dimension line and its ticks (each in two, where it crosses the line) are under
    // the box; the lettering is right of it.
    let dimension = ids(curves, |_, y| y > 145.0);
    let lettering = ids(curves, |x, _| x > 260.0);
    let top = ids(curves, |_, y| y < 40.0);
    assert_eq!(
        (all, dimension.len(), lettering.len(), top.len()),
        (12, 5, 2, 2),
        "{curves}"
    );
    // Nothing of it is in the drawing.
    assert_eq!(lines(&s), 0);

    // An id that isn't in the trace: refused, and nothing is changed.
    let why = err(
        &mut s,
        json!({ "action": "apply", "delete": [dimension[0], 99] }),
    );
    assert!(why.contains("no curve 99"), "{why}");
    assert_eq!(s.editor.tracing.preview.as_ref().unwrap().shapes.len(), all);
    assert_eq!(
        s.editor.tracing.preview.as_ref().unwrap().origin,
        TraceOrigin::Traced
    );

    let gone: Vec<u64> = dimension.iter().chain(&lettering).copied().collect();
    let (done, _) = ok(
        &mut s,
        json!({ "action": "apply", "delete": gone, "join": [top] }),
    );
    assert_eq!(done["deleted"], 7, "{done}");
    assert_eq!(done["joined"], json!([1]), "{done}");
    let after = &done["curves"];
    // The box alone: its top edge one line, 200 pixels long.
    assert_eq!(after.as_array().unwrap().len(), 4, "{after}");
    assert!(ids(after, |_, y| y > 145.0).is_empty() && ids(after, |x, _| x > 260.0).is_empty());
    let top = ids(after, |_, y| y < 40.0);
    assert_eq!(top.len(), 1, "{after}");
    let edge = (after.as_array().unwrap().iter())
        .find(|c| c["id"] == top[0])
        .unwrap();
    assert_eq!(edge["kind"], "line");
    assert!(
        (edge["length"].as_f64().unwrap() - 200.0).abs() < 3.0,
        "{edge}"
    );
    let preview = s.editor.tracing.preview.as_ref().unwrap();
    assert_eq!(
        (preview.shapes.len(), preview.origin),
        (4, TraceOrigin::Reviewed)
    );

    // Kept (here, where no user is looking: the assistant's own drawing), one undo step.
    let steps = s.editor.history.recorded();
    let (kept, _) = ok(&mut s, json!({ "action": "keep" }));
    assert_eq!(kept["curves"].as_array().unwrap().len(), 4, "{kept}");
    assert_eq!((lines(&s), s.editor.history.recorded()), (4, steps + 1));
    assert!(s.editor.tracing.preview.is_none());
    assert!(s.editor.undo());
    assert_eq!(lines(&s), 0);
}

/// Two curves are made mirror images of each other about a line the assistant gives; two
/// that aren't are refused.
#[test]
fn a_review_makes_a_pair_symmetric() {
    let (mut s, _) = with_scan();
    let (seen, _) = ok(&mut s, json!({ "action": "review" }));
    let curves = &seen["curves"];
    let left = ids(curves, |x, y| x < 50.0 && y < 140.0);
    let right = ids(curves, |x, y| (230.0..250.0).contains(&x) && y < 140.0);
    let bottom = ids(curves, |_, y| (120.0..140.0).contains(&y));
    assert_eq!(
        (left.len(), right.len(), bottom.len()),
        (1, 1, 1),
        "{curves}"
    );
    let about = json!([[140, 0], [140, 220]]);
    let why = err(
        &mut s,
        json!({ "action": "apply", "size": [320, 220],
                "symmetric": [{ "line": about, "pairs": [[left[0], bottom[0]]] }] }),
    );
    assert!(why.contains("aren't mirror images"), "{why}");
    let (done, _) = ok(
        &mut s,
        json!({ "action": "apply", "size": [320, 220],
                "symmetric": [{ "line": about, "pairs": [[left[0], right[0]]] }] }),
    );
    assert_eq!(done["mirrored"], 1, "{done}");
    let at = |id: u64| {
        let all = done["curves"].as_array().unwrap();
        let c = all.iter().find(|c| c["id"] == id).unwrap();
        (c["from"][0].as_f64().unwrap() + c["to"][0].as_f64().unwrap()) / 2.0
    };
    assert!((at(left[0]) + at(right[0]) - 280.0).abs() < 1e-6);
}

/// A photo's way: the picture is given as a PNG; a line image handed back is traced, paths
/// are tidied and said to be a redraw; either is the preview, kept as one undo step.
#[test]
fn a_picture_is_given_and_line_work_taken_back() {
    let (mut s, id) = with_scan();
    let (got, image) = ok(&mut s, json!({ "action": "get", "longest": 160 }));
    assert_eq!(
        (&got["size"], &got["pixels"]),
        (&json!([160, 110]), &json!([320, 220]))
    );
    let image = drift_io::picture::read_picture(&image.expect("the picture")).unwrap();
    assert_eq!((image.width, image.height), (160, 110));
    assert_eq!(lines(&s), 0);

    // A line image (here the scan itself): traced whole, lettering and all.
    let png = link::base64_encode(&scan());
    let (put, _) = ok(&mut s, json!({ "action": "put", "lines_png": png }));
    let preview = s.editor.tracing.preview.clone().unwrap();
    assert_eq!((preview.picture, preview.origin), (id, TraceOrigin::Lines));
    assert_eq!(put["curves"], preview.shapes.len());
    assert!(preview.shapes.len() >= 10, "{}", preview.shapes.len());
    assert_eq!(s.editor.selected_underlay, Some(id));

    // Paths, in the pixels of the size given: a box drawn a little off square comes out
    // square, where the picture is (half a millimetre a pixel, y up from its foot).
    let (put, _) = ok(
        &mut s,
        json!({ "action": "put", "size": [160, 110],
                "paths": ["M20 15 L120 15.6 L120.4 65 L20 65 Z"] }),
    );
    assert_eq!(put["curves"], 4, "{put}");
    assert!(
        put["notes"][0].as_str().unwrap().contains("redraw"),
        "{put}"
    );
    let preview = s.editor.tracing.preview.clone().unwrap();
    assert_eq!(preview.origin, TraceOrigin::Redraw);
    for shape in &preview.shapes {
        let drift_core::Shape::Line { a, b } = shape else {
            panic!("{shape:?}");
        };
        assert!(
            (a.x - b.x).abs() < 1e-9 || (a.y - b.y).abs() < 1e-9,
            "{a} {b}"
        );
    }
    let mut bounds = drift_core::Bounds::EMPTY;
    for shape in &preview.shapes {
        bounds.include(shape.bounds().min);
        bounds.include(shape.bounds().max);
    }
    assert!(
        (bounds.max.x - bounds.min.x - 100.0).abs() < 1.0,
        "{bounds:?}"
    );
    assert!(
        (bounds.min.y - 45.0).abs() < 1.0 && (bounds.max.y - 95.0).abs() < 1.0,
        "{bounds:?}"
    );

    // Neither `lines_png` nor `paths`, or paths of another shape of picture: refused.
    assert!(err(&mut s, json!({ "action": "put" })).contains("lines_png"));
    let why = err(
        &mut s,
        json!({ "action": "put", "size": [100, 100], "paths": ["M0 0 L5 5"] }),
    );
    assert!(why.contains("proportions"), "{why}");
    assert_eq!(
        s.editor.tracing.preview.as_ref().unwrap().origin,
        TraceOrigin::Redraw
    );

    let steps = s.editor.history.recorded();
    let (kept, _) = ok(
        &mut s,
        json!({ "action": "keep", "as": "block", "name": "Box" }),
    );
    assert_eq!(kept["kept"], "block", "{kept}");
    assert_eq!(s.editor.history.recorded(), steps + 1);
    assert_eq!(
        (
            s.editor.doc.blocks().count(),
            s.editor.doc.instances().count()
        ),
        (1, 1)
    );
    assert!(s.editor.undo());
    assert_eq!((s.editor.doc.blocks().count(), lines(&s)), (0, 0));
}

/// Working live, a drawing's pictures only go to an assistant once the user has allowed it;
/// what the user asked for is said with every answer until it is answered; and the trace
/// is the user's to keep.
#[test]
fn live_a_picture_waits_for_the_user_and_a_request_stays_pending() {
    let (s, id) = with_scan();
    let mut ed = s.editor;
    let live = |ed: &mut drift_edit::editor::Editor, tool: &str, args: Value| {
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
    // Not allowed yet: neither the picture nor a review of it is given, and nothing changes.
    for action in ["get", "review"] {
        let out = live(&mut ed, "trace_image", json!({ "action": action }));
        assert!(out.is_error && out.image.is_none(), "{}", out.json);
        let why = out.json["error"].as_str().unwrap();
        assert!(
            why.contains("hasn't allowed") && why.contains("Ask the assistant"),
            "{why}"
        );
    }
    assert!(ed.tracing.preview.is_none() && ed.history.recorded() == 1);

    // The user asks (Trace…, Ask the assistant): allowed for this drawing, and pending.
    ed.tracing.shared = true;
    ed.tracing.asked = Some(id);
    let pending = json!(format!("trace image {id}"));
    let info = live(&mut ed, "drawing_info", json!({}));
    assert_eq!(info.json["pending"], pending, "{}", info.json);
    let seen = live(&mut ed, "trace_image", json!({ "action": "review" }));
    assert!(!seen.is_error && seen.image.is_some(), "{}", seen.json);
    assert_eq!(seen.json["pending"], pending);
    // Even a call that fails says so.
    let failed = live(&mut ed, "delete", json!({ "ids": ["e999"] }));
    assert!(failed.is_error);
    assert_eq!(failed.json["pending"], pending, "{}", failed.json);

    // Answered: it is the preview in Drift, and no longer pending.
    let done = live(
        &mut ed,
        "trace_image",
        json!({ "action": "apply", "delete": [1] }),
    );
    assert!(!done.is_error, "{}", done.json);
    assert!(done.json.get("pending").is_none(), "{}", done.json);
    assert!(
        done.json["preview"]
            .as_str()
            .unwrap()
            .contains("for the user to keep")
    );
    assert!(
        live(&mut ed, "drawing_info", json!({}))
            .json
            .get("pending")
            .is_none()
    );
    assert_eq!(
        ed.tracing.preview.as_ref().unwrap().origin,
        TraceOrigin::Reviewed
    );
    assert_eq!(ed.selected_underlay, Some(id));

    // The assistant can't keep it: that is the user's, in Drift.
    let steps = ed.history.recorded();
    let kept = live(&mut ed, "trace_image", json!({ "action": "keep" }));
    assert!(kept.is_error, "{}", kept.json);
    assert!(
        kept.json["error"]
            .as_str()
            .unwrap()
            .contains("the user's to keep")
    );
    assert_eq!(ed.history.recorded(), steps);
    assert!(ed.tracing.preview.is_some());
}

/// The tool is listed for assistants, with its actions.
#[test]
fn trace_image_is_listed() {
    let spec = tools()
        .into_iter()
        .find(|t| t.name == "trace_image")
        .expect("listed");
    assert!(!spec.read_only);
    let actions = &spec.schema["properties"]["action"]["enum"];
    assert_eq!(actions, &json!(["get", "put", "review", "apply", "keep"]));
}
