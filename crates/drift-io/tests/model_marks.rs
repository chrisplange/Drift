//! Marks in the model that came with format 53 (#805): grid lines, levels,
//! coordinates and slopes.

use drift_core::{
    Anchor, Annotation, AnnotationId, DVec2, Document, LineKind, SlopeFormat, SpotKind,
};
use drift_io::{LoadError, Metadata, READER_VERSION, load, load_with_notes, save};

const V: fn(f64, f64) -> DVec2 = DVec2::new;

/// Two centre lines, one named "A" with a bubble at its far end, one "B'" with both and the
/// first set aside.
fn grids() -> (Document, [AnnotationId; 2]) {
    let mut doc = Document::new();
    let line = |doc: &mut Document, x: f64| {
        let (p, q) = (doc.add_point(V(x, 0.0)), doc.add_point(V(x, 9000.0)));
        let line = doc.add_line(p, q).unwrap();
        doc.set_style(line, LineKind::Center);
        line
    };
    let (a, b) = (line(&mut doc, 0.0), line(&mut doc, 6000.0));
    let ids = [
        Annotation::Grid {
            line: a,
            name: "A".into(),
            heads: [false, true],
            shift: [0.0; 2],
        },
        Annotation::Grid {
            line: b,
            name: "B'".into(),
            heads: [true, true],
            shift: [-7.5, 0.0],
        },
    ]
    .map(|g| doc.add_annotation(g).unwrap());
    (doc, ids)
}

/// `text` with `from` once made `to`.
fn changed(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
    text.replace(from, to)
}

#[test]
fn grid_lines_round_trip() {
    let (doc, _) = grids();
    let text = save(&doc, &Metadata::default());
    assert!(
        text.contains(r#"{"type":"grid","id":"n1","line":"e3","name":"A","heads":[false,true]}"#),
        "{text}"
    );
    assert!(text.contains(r#""heads":[true,true],"shift":[-7.5,0.0]}"#));
    let (back, _, notes) = load_with_notes(&text).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
}

#[test]
fn a_grid_line_that_cant_be_drawn_is_refused() {
    let (doc, _) = grids();
    let text = save(&doc, &Metadata::default());
    // On a point, on nothing, set further aside than any paper, and with one end's bubble.
    for (from, to) in [
        (r#""line":"e3","name":"A""#, r#""line":"e1","name":"A""#),
        (r#""line":"e3","name":"A""#, r#""line":"e99","name":"A""#),
        (r#""shift":[-7.5,0.0]"#, r#""shift":[-7500.0,0.0]"#),
        (r#""heads":[false,true]"#, r#""heads":[true]"#),
    ] {
        assert!(load(&changed(&text, from, to)).is_err(), "{to}");
    }
    let far = changed(&text, "[-7.5,0.0]", "[-7500.0,0.0]");
    assert!(matches!(
        load(&far),
        Err(LoadError::InvalidField { field: "shift", .. })
    ));
}

/// A file from before marks of these kinds (52) opens with nothing converted: its lines are
/// plain ones. Given a grid line and a level it is a file a 52 build refuses, and it opens
/// again.
#[test]
fn a_52_file_takes_a_grid_line_and_a_level() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v52.drift");
    let old = std::fs::read_to_string(path).unwrap();
    let (mut doc, meta, notes) = load_with_notes(&old).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let grid =
        |(_, a): &(_, &Annotation)| matches!(a, Annotation::Grid { .. } | Annotation::Spot { .. });
    assert!(!doc.annotations().any(|a| grid(&a)));
    let (p, q) = (doc.add_point(V(0.0, -900.0)), doc.add_point(V(0.0, 900.0)));
    let line = doc.add_line(p, q).unwrap();
    doc.add_annotation(Annotation::Grid {
        line,
        name: "1".into(),
        heads: [true, false],
        shift: [0.0; 2],
    })
    .unwrap();
    doc.add_annotation(Annotation::Spot {
        at: Anchor::Point(q),
        what: SpotKind::Level { datum: Some(p) },
        label: V(20.0, 0.0),
        prefix: String::new(),
        suffix: String::new(),
        text: String::new(),
    })
    .unwrap();
    let saved = save(&doc, &meta);
    assert!(saved.contains(&format!("\n  \"reader\": {READER_VERSION},")));
    assert_eq!(load(&saved).unwrap().0, doc);
}

/// A slope up of 1 in 12 with every kind of spot marker on it, each written every way.
fn spots() -> Document {
    let mut doc = Document::new();
    let (a, b) = (doc.add_point(V(0.0, 0.0)), doc.add_point(V(1200.0, 100.0)));
    let line = doc.add_line(a, b).unwrap();
    let on = Anchor::Curve {
        curve: line,
        t: 0.5,
    };
    let slope = |show| SpotKind::Slope { show };
    for (at, what, label, prefix, suffix, text) in [
        (
            Anchor::Point(b),
            SpotKind::Level { datum: Some(a) },
            V(25.0, 0.0),
            "FFL",
            "",
            "",
        ),
        (
            on,
            SpotKind::Level { datum: None },
            V(0.0, 0.0),
            "",
            "TYP",
            "",
        ),
        (
            Anchor::Free(V(3.5, -8.0)),
            SpotKind::Coordinates { base: Some(b) },
            V(-10.25, 14.0),
            "",
            "",
            "SEE PLAN",
        ),
        (on, slope(SlopeFormat::Ratio), V(0.0, 4.0), "", "", ""),
        (on, slope(SlopeFormat::Percent), V(0.0, 4.0), "", "", ""),
        (on, slope(SlopeFormat::Degrees), V(0.0, 4.0), "", "", ""),
    ] {
        doc.add_annotation(Annotation::Spot {
            at,
            what,
            label,
            prefix: prefix.into(),
            suffix: suffix.into(),
            text: text.into(),
        })
        .unwrap();
    }
    doc
}

#[test]
fn levels_coordinates_and_slopes_round_trip() {
    let doc = spots();
    let text = save(&doc, &Metadata::default());
    for line in [
        r#""at":{"point":"e2"},"reads":"level","from":"e1","label":[25.0,0.0],"prefix":"FFL"}"#,
        r#""at":{"curve":"e3","t":0.5},"reads":"level","suffix":"TYP"}"#,
        r#""reads":"coordinates","from":"e2","label":[-10.25,14.0],"text":"SEE PLAN"}"#,
        r#""reads":"slope","label":[0.0,4.0]}"#,
        r#""reads":"slope","show":"percent","label":[0.0,4.0]}"#,
        r#""reads":"slope","show":"degrees","label":[0.0,4.0]}"#,
    ] {
        assert_eq!(text.matches(line).count(), 1, "{line} in {text}");
    }
    let (back, _, notes) = load_with_notes(&text).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
}

#[test]
fn a_spot_marker_that_cant_be_read_is_refused() {
    let text = save(&spots(), &Metadata::default());
    for (from, to) in [
        // A kind or a way of writing it doesn't know.
        (r#""reads":"coordinates""#, r#""reads":"northing""#),
        (r#""show":"percent""#, r#""show":"permille""#),
        // Measured from a line, or from nothing there; a slope of a point.
        (r#""from":"e1""#, r#""from":"e3""#),
        (r#""from":"e1""#, r#""from":"e99""#),
        (
            r#"{"curve":"e3","t":0.5},"reads":"slope","show":"percent""#,
            r#"{"point":"e1"},"reads":"slope","show":"percent""#,
        ),
        // A label far off any paper, and a place that is two.
        ("[-10.25,14.0]", "[-10.25,14000.0]"),
        (r#"{"at":[3.5,-8.0]}"#, r#"{"at":[3.5,-8.0],"point":"e1"}"#),
    ] {
        assert!(load(&changed(&text, from, to)).is_err(), "{to}");
    }
}
