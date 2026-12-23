//! Marks in the model that came with format 53 (#805): grid lines, levels,
//! coordinates and slopes, jogged sections and elevations that look several ways.

use drift_core::{
    Anchor, Annotation, AnnotationId, Arm, Bounds, DVec2, Document, LineKind, SlopeFormat,
    SpotKind, View,
};
use drift_io::{FORMAT_VERSION, LoadError, Metadata, READER_VERSION, load, load_with_notes, save};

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

/// A section jogged once and an elevation that looks three ways, two of them linked to views.
fn jogged_and_many_ways() -> Document {
    let mut doc = Document::new();
    let crop = Bounds {
        min: V(0.0, 0.0),
        max: V(100.0, 100.0),
    };
    let views = ["North", "East"].map(|n| doc.add_view(View::new(n, crop, 10.0)));
    doc.add_annotation(Annotation::Section {
        a: V(0.0, 0.0),
        b: V(100.0, 25.5),
        via: vec![V(50.0, 0.0), V(50.0, 25.5)],
        label: "A".into(),
        sheet: String::new(),
        flip: true,
        view: None,
    })
    .unwrap();
    let arm = |angle, label: &str, sheet: &str, view| Arm {
        angle,
        label: label.into(),
        sheet: sheet.into(),
        view,
    };
    doc.add_annotation(Annotation::Elevation {
        at: V(10.0, 10.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: Some(views[0]),
        more: vec![
            arm(180.0, "2", "A-201", None),
            arm(0.0, "3", "", Some(views[1])),
        ],
    })
    .unwrap();
    doc
}

#[test]
fn jogged_sections_and_many_way_elevations_round_trip() {
    let doc = jogged_and_many_ways();
    let text = save(&doc, &Metadata::default());
    assert!(
        text.contains(r#""flip":true,"via":[[50.0,0.0],[50.0,25.5]]}"#),
        "{text}"
    );
    assert!(
        text.contains(r#""more":[{"angle":180.0,"label":"2","sheet":"A-201"},{"angle":0.0,"label":"3","view":"w"#),
        "{text}"
    );
    let (back, _, notes) = load_with_notes(&text).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
}

#[test]
fn a_link_to_no_view_is_let_go_and_too_many_ways_are_refused() {
    let doc = jogged_and_many_ways();
    let text = save(&doc, &Metadata::default());
    let east = doc.views().last().unwrap().0;
    let link = format!(r#""label":"3","view":"{east}""#);
    let (back, _) = load(&changed(&text, &link, r#""label":"3","view":"w99""#)).unwrap();
    let mark = back.annotations().last().unwrap().1.arms();
    let linked: Vec<bool> = mark.iter().map(|arm| arm.view.is_some()).collect();
    assert_eq!(linked, [true, false, false]);
    // Five ways, a corner that is nowhere, and more corners than a line has.
    let way = r#"{"angle":0.0,"label":"9"}"#;
    let ways = changed(&text, r#""more":["#, &format!(r#""more":[{way},{way},"#));
    assert!(load(&ways).is_err());
    let nowhere = changed(&text, "[[50.0,0.0],", "[[50.0,1e999],");
    assert!(load(&nowhere).is_err());
    let many = format!("[[50.0,0.0],{}", "[1.0,2.0],".repeat(60));
    assert!(load(&changed(&text, "[[50.0,0.0],", &many)).is_err());
}

/// Marks written before either (52) are straight and look one way, and save as they were.
#[test]
fn an_older_mark_is_straight_and_looks_one_way() {
    let mut doc = Document::new();
    doc.add_annotation(Annotation::Section {
        a: V(0.0, 0.0),
        b: V(100.0, 0.0),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: None,
    })
    .unwrap();
    doc.add_annotation(Annotation::Elevation {
        at: V(10.0, 10.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: Vec::new(),
    })
    .unwrap();
    let text = save(&doc, &Metadata::default());
    assert!(
        !text.contains("\"via\"") && !text.contains("\"more\""),
        "{text}"
    );
    let old = text
        .replace(&format!("\"version\": {FORMAT_VERSION}"), "\"version\": 52")
        .replace(&format!("\"reader\": {READER_VERSION}"), "\"reader\": 52");
    assert_ne!(old, text);
    let (back, _, notes) = load_with_notes(&old).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
}
