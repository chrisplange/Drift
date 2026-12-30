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
        set: Default::default(),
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
        port: None,
        range: None,
        angle,
        label: label.into(),
        sheet: sheet.into(),
        view,
    };
    doc.add_annotation(Annotation::Elevation {
        set: Default::default(),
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
        set: Default::default(),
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
        set: Default::default(),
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

/// A plan and its detail on one sheet, the detail twice; a section, a way of an elevation, the
/// callout and a note that all name the second.
fn naming() -> (Document, drift_core::PortId) {
    use drift_core::{Detail, MarkSet, Sheet, SheetAnnotation, ViewRef, Viewport};
    let mut doc = Document::new();
    let crop = Bounds {
        min: V(0.0, 0.0),
        max: V(1000.0, 1000.0),
    };
    let plan = doc.add_view(View::new("Plan", crop, 10.0));
    let mut view = View::new("Detail A", crop, 5.0);
    view.detail = Some(Detail::new(plan, "A"));
    let detail = doc.add_view(view);
    let mut sheet = Sheet::new("A-101");
    for (v, x) in [(plan, 60.0), (detail, 160.0), (detail, 260.0)] {
        sheet.viewports.push(Viewport::new(v, V(x, 100.0)));
    }
    let sheet = doc.add_sheet(sheet);
    let port = doc.tie_viewport(sheet, 2).unwrap();
    let set = MarkSet {
        port: Some(port),
        coarsest: Some(50.0),
        note: "SIM".into(),
        range: None,
    };
    let mut view = doc.view(detail).unwrap().clone();
    let d = view.detail.as_mut().unwrap();
    (d.bubble, d.set) = (Some(12.5), set.clone());
    doc.set_view(detail, view);
    doc.add_annotation(Annotation::Section {
        a: V(0.0, 0.0),
        b: V(100.0, 0.0),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: Some(detail),
        set,
    })
    .unwrap();
    doc.add_annotation(Annotation::Elevation {
        at: V(10.0, 10.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: vec![Arm {
            angle: 0.0,
            label: "2".into(),
            sheet: String::new(),
            view: Some(detail),
            port: Some(port),
            range: None,
        }],
        set: MarkSet {
            note: "TYP".into(),
            range: None,
            ..Default::default()
        },
    })
    .unwrap();
    let mut note = SheetAnnotation::note("{view_sheet}", V(30.0, 30.0));
    if let SheetAnnotation::Note { reads, .. } = &mut note {
        *reads = Some(ViewRef {
            view: detail,
            port: Some(port),
        });
    }
    doc.add_sheet_annotation(sheet, note).unwrap();
    (doc, port)
}

#[test]
fn marks_that_say_more_round_trip() {
    let (doc, port) = naming();
    let text = save(&doc, &Metadata::default());
    let all = format!(r#""port":"{port}","coarsest":50.0,"note":"SIM""#);
    assert_eq!(text.matches(&all).count(), 2, "{text}");
    assert!(text.contains(r#""bubble":12.5"#) && text.contains(r#""note":"TYP""#));
    let (back, meta, notes) = load_with_notes(&text).unwrap();
    assert!(notes.is_empty() && !meta.carried.any(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &meta), text);
    // What can't be isn't read.
    for (from, to) in [
        (r#""bubble":12.5"#, r#""bubble":-1.0"#),
        (r#""bubble":12.5"#, r#""bubble":501.0"#),
    ] {
        assert!(load(&changed(&text, from, to)).is_err(), "{to}");
    }
    for to in ["0.0", "-5.0", "1e99"] {
        let bad = text.replace(r#""coarsest":50.0"#, &format!(r#""coarsest":{to}"#));
        assert!(load(&bad).is_err(), "{to}");
    }
}

#[test]
fn a_mark_naming_a_placement_that_is_gone_reads_the_first() {
    let (doc, port) = naming();
    let text = save(&doc, &Metadata::default());
    let named = format!(r#""port":"{port}""#);
    assert_eq!(text.matches(&named).count(), 4);
    let mut other = doc.clone();
    let on = other.sheets().next().unwrap().0;
    let shown = other.tie_viewport(on, 0).unwrap();
    let other = save(&other, &Metadata::default());
    for text in [
        // One that isn't there, and one that shows the plan.
        text.replace(&named, r#""port":"r999""#),
        other.replace(&named, &format!(r#""port":"{shown}""#)),
    ] {
        let (back, meta, notes) = load_with_notes(&text).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert!(!meta.carried.any(), "nothing of a newer Drift's");
        assert_eq!(back.loose_ports(), Default::default());
        let again = save(&back, &meta);
        assert!(!again.contains("\"port\""), "{again}");
        // The rest is kept, and it reads the first.
        assert_eq!(again.matches(r#""note":"SIM""#).count(), 2);
        let mark = back.annotations().next().unwrap().1;
        let (view, port) = mark.links()[0];
        let read = back.view_reference_at(view.unwrap(), port).unwrap();
        assert_eq!(read.0, "2");
    }
    // The view gone, a mark points at nothing and a note reads its leader's.
    let detail = doc.views().last().unwrap().0;
    let link = format!(r#""view":"{detail}","port""#);
    let gone = text.replace(&link, r#""view":"w99","port""#);
    assert_ne!(gone, text);
    let (back, meta, _) = load_with_notes(&gone).unwrap();
    assert!(!meta.carried.any());
    assert!(!save(&back, &meta).contains("w99"));
}

/// An elevation that looks two ways, each with a range of its own (54.30).
fn ranged() -> Document {
    let mut doc = Document::new();
    let range = |left, right, depth| Some(drift_core::MarkRange { left, right, depth });
    let mark = Annotation::Elevation {
        at: V(1000.0, 500.0),
        angle: 90.0,
        label: "1".into(),
        sheet: String::new(),
        view: None,
        more: vec![Arm {
            angle: 0.0,
            label: "2".into(),
            sheet: String::new(),
            view: None,
            port: None,
            range: range(-750.0, 1250.5, 3000.0),
        }],
        set: drift_core::MarkSet {
            range: range(200.0, 4000.0, 6000.0),
            ..Default::default()
        },
    };
    doc.add_annotation(mark).unwrap();
    doc
}

#[test]
fn what_an_elevation_sees_round_trips() {
    let doc = ranged();
    let text = save(&doc, &Metadata::default());
    assert!(
        text.contains(
            r#""more":[{"angle":0.0,"label":"2","range":{"left":-750.0,"right":1250.5,"depth":3000.0}}],"range":{"left":200.0,"right":4000.0,"depth":6000.0}}"#
        ),
        "{text}"
    );
    let (back, _, notes) = load_with_notes(&text).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(back, doc);
    assert_eq!(save(&back, &Metadata::default()), text);
    // Without one it is written as it always was, and sees all there is.
    let mut plain = doc.clone();
    let (id, mut a) = plain
        .annotations()
        .map(|(id, a)| (id, a.clone()))
        .next()
        .unwrap();
    a.set_range(0, None);
    a.set_range(1, None);
    plain.set_annotation(id, a).unwrap();
    assert!(!save(&plain, &Metadata::default()).contains("range"));
}

#[test]
fn a_range_no_drawing_can_keep_is_refused_and_a_sections_is_let_go() {
    let text = save(&ranged(), &Metadata::default());
    // Its right no further than its left, no depth, and a number that is none.
    for (from, to) in [
        (
            r#""left":200.0,"right":4000.0"#,
            r#""left":4000.0,"right":4000.0"#,
        ),
        (r#""depth":6000.0"#, r#""depth":0.0"#),
        (r#""depth":3000.0"#, r#""depth":-3000.0"#),
        (r#""left":-750.0"#, r#""left":-1e300"#),
        (r#""right":1250.5,"#, ""),
    ] {
        let bad = load(&changed(&text, from, to));
        assert!(bad.is_err(), "{to}");
    }
    let flat = changed(&text, r#""depth":6000.0"#, r#""depth":0.0"#);
    assert!(matches!(
        load(&flat),
        Err(LoadError::InvalidField { field: "range", .. })
    ));
    // A section has no range: one written on it is passed over.
    let mut doc = Document::new();
    let section = Annotation::Section {
        a: V(0.0, 0.0),
        b: V(1000.0, 0.0),
        via: Vec::new(),
        label: "A".into(),
        sheet: String::new(),
        flip: false,
        view: None,
        set: Default::default(),
    };
    doc.add_annotation(section).unwrap();
    let text = save(&doc, &Metadata::default());
    let with = changed(
        &text,
        r#""label":"A"}"#,
        r#""label":"A","range":{"left":0.0,"right":10.0,"depth":10.0}}"#,
    );
    assert_eq!(load(&with).unwrap().0, doc);
}
